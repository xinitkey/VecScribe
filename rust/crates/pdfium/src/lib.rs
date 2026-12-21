//! The few calls of the pdfium library VecScribe makes, as pypdfium2 makes them.
//!
//! The library is not linked in: it is loaded at run time from `VECSCRIBE_PDFIUM`, from beside the program, or from the
//! program itself, which carries it when it was built for a release (`build.rs`). With the very library pypdfium2
//! ships, the points of a page come out as in Python to the last bit.
//!
//! pdfium keeps state of its own and must not be called from two threads at once: every call goes through the one
//! [`Pdfium`] that [`pdfium`] hands out under a lock.

use std::ffi::{c_char, c_double, c_float, c_int, c_uint, c_ulong, c_void};
use std::fmt;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// A path object: lines and curves.
pub const PAGEOBJ_PATH: i32 = 2;
/// A picture.
pub const PAGEOBJ_IMAGE: i32 = 3;
/// A form: objects of its own, under a matrix of its own.
pub const PAGEOBJ_FORM: i32 = 5;
/// A straight piece to its point.
pub const SEGMENT_LINETO: i32 = 0;
/// A control point or the end of a Bézier curve.
pub const SEGMENT_BEZIERTO: i32 = 1;
/// The start of a new piece of a path.
pub const SEGMENT_MOVETO: i32 = 2;

/// Why pdfium could not do what was asked; the text is pypdfium2's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfError(pub String);

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PdfError {}

type Handle = *mut c_void;

/// `FS_MATRIX`.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Matrix {
    a: c_float,
    b: c_float,
    c: c_float,
    d: c_float,
    e: c_float,
    f: c_float,
}

/// `FPDF_LIBRARY_CONFIG` of version 2, as pypdfium2 passes it.
#[repr(C)]
struct Config {
    version: c_int,
    user_font_paths: *const *const c_char,
    isolate: *mut c_void,
    v8_embedder_slot: c_uint,
}

macro_rules! functions {
    ($($name:ident: fn($($arg:ty),*) $(-> $out:ty)?;)*) => {
        /// The functions of the library that are called.
        #[allow(non_snake_case, reason = "the names of the C library")]
        struct Functions {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $out)?,)*
        }

        impl Functions {
            /// # Safety
            ///
            /// `library` must be pdfium, whose functions have these types.
            unsafe fn load(library: &libloading::Library) -> Result<Self, PdfError> {
                Ok(Self {
                    $($name: unsafe {
                        *library
                            .get::<unsafe extern "C" fn($($arg),*) $(-> $out)?>(concat!(stringify!($name), "\0").as_bytes())
                            .map_err(|e| PdfError(format!("pdfium has no {}: {e}", stringify!($name))))?
                    },)*
                })
            }
        }
    };
}

functions! {
    FPDF_InitLibraryWithConfig: fn(*const Config);
    FPDF_LoadMemDocument64: fn(*const c_void, usize, *const c_char) -> Handle;
    FPDF_GetLastError: fn() -> c_ulong;
    FPDF_CloseDocument: fn(Handle);
    FPDF_GetPageCount: fn(Handle) -> c_int;
    FPDF_LoadPage: fn(Handle, c_int) -> Handle;
    FPDF_ClosePage: fn(Handle);
    FPDF_GetPageWidthF: fn(Handle) -> c_float;
    FPDF_GetPageHeightF: fn(Handle) -> c_float;
    FPDFPage_GetRotation: fn(Handle) -> c_int;
    FPDFPage_CountObjects: fn(Handle) -> c_int;
    FPDFPage_GetObject: fn(Handle, c_int) -> Handle;
    FPDFPageObj_GetType: fn(Handle) -> c_int;
    FPDFPageObj_GetMatrix: fn(Handle, *mut Matrix) -> c_int;
    FPDFFormObj_CountObjects: fn(Handle) -> c_int;
    FPDFFormObj_GetObject: fn(Handle, c_ulong) -> Handle;
    FPDFPath_GetDrawMode: fn(Handle, *mut c_int, *mut c_int) -> c_int;
    FPDFPageObj_GetStrokeColor: fn(Handle, *mut c_uint, *mut c_uint, *mut c_uint, *mut c_uint) -> c_int;
    FPDFPageObj_GetFillColor: fn(Handle, *mut c_uint, *mut c_uint, *mut c_uint, *mut c_uint) -> c_int;
    FPDFPath_CountSegments: fn(Handle) -> c_int;
    FPDFPath_GetPathSegment: fn(Handle, c_int) -> Handle;
    FPDFPathSegment_GetPoint: fn(Handle, *mut c_float, *mut c_float) -> c_int;
    FPDFPathSegment_GetType: fn(Handle) -> c_int;
    FPDFPathSegment_GetClose: fn(Handle) -> c_int;
    FPDFPageObj_GetStrokeWidth: fn(Handle, *mut c_float) -> c_int;
    FPDFPageObj_GetDashPhase: fn(Handle, *mut c_float) -> c_int;
    FPDFPageObj_GetDashCount: fn(Handle) -> c_int;
    FPDFPageObj_GetDashArray: fn(Handle, *mut c_float, usize) -> c_int;
    FPDFText_LoadPage: fn(Handle) -> Handle;
    FPDFText_ClosePage: fn(Handle);
    FPDFText_CountChars: fn(Handle) -> c_int;
    FPDFText_GetTextIndexFromCharIndex: fn(Handle, c_int) -> c_int;
    FPDFText_GetText: fn(Handle, c_int, c_int, *mut u16) -> c_int;
    FPDFText_GetCharOrigin: fn(Handle, c_int, *mut c_double, *mut c_double) -> c_int;
    FPDFText_GetCharAngle: fn(Handle, c_int) -> c_float;
    FPDFText_GetCharBox: fn(Handle, c_int, *mut c_double, *mut c_double, *mut c_double, *mut c_double) -> c_int;
    FPDFText_GetFontSize: fn(Handle, c_int) -> c_double;
    FPDFPageObj_GetBounds: fn(Handle, *mut c_float, *mut c_float, *mut c_float, *mut c_float) -> c_int;
    FPDFPageObj_SetMatrix: fn(Handle, *const Matrix) -> c_int;
    FPDFImageObj_GetImagePixelSize: fn(Handle, *mut c_uint, *mut c_uint) -> c_int;
    FPDFImageObj_GetRenderedBitmap: fn(Handle, Handle, Handle) -> Handle;
    FPDFBitmap_GetWidth: fn(Handle) -> c_int;
    FPDFBitmap_GetHeight: fn(Handle) -> c_int;
    FPDFBitmap_GetStride: fn(Handle) -> c_int;
    FPDFBitmap_GetFormat: fn(Handle) -> c_int;
    FPDFBitmap_GetBuffer: fn(Handle) -> *mut c_void;
    FPDFBitmap_Destroy: fn(Handle);
    FPDFBitmap_CreateEx: fn(c_int, c_int, c_int, *mut c_void, c_int) -> Handle;
    FPDFBitmap_FillRect: fn(Handle, c_int, c_int, c_int, c_int, c_ulong) -> c_int;
    FPDF_RenderPageBitmap: fn(Handle, Handle, c_int, c_int, c_int, c_int, c_int, c_int);
}

/// `FPDF_ANNOT`: annotations are drawn too.
const RENDER_ANNOTATIONS: c_int = 0x01;
/// `FPDF_GRAYSCALE`.
const RENDER_GREY: c_int = 0x08;
/// `FPDFBitmap_Gray`.
const BITMAP_GREY: c_int = 1;

/// The library, loaded and set up.
pub struct Pdfium {
    f: Functions,
    _library: libloading::Library,
}

// SAFETY: pdfium has no ties to the thread that loaded it; it is only reached through the lock in `pdfium`.
#[allow(unsafe_code, reason = "the handles of a C library")]
unsafe impl Send for Pdfium {}

/// The library the program carries.
#[cfg(embedded_pdfium)]
const CARRIED: Option<&[u8]> = Some(include_bytes!(concat!(env!("OUT_DIR"), "/pdfium.bin")));
/// The library the program carries: none, as it was not built for a release.
#[cfg(not(embedded_pdfium))]
const CARRIED: Option<&[u8]> = None;

/// Where the carried library is put to be loaded from.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Says where the library that the program carries may be kept: a library can only be loaded from a file. To be called
/// before the first [`pdfium`]; the folder is made when it is needed. Without it, a folder for temporary files is used.
pub fn keep_in(folder: PathBuf) {
    let _ = FOLDER.set(folder);
}

/// Where the library is: `VECSCRIBE_PDFIUM`, else beside the program, else as the program carries it.
fn library_path() -> Result<PathBuf, PdfError> {
    if let Some(path) = std::env::var_os("VECSCRIBE_PDFIUM") {
        return Ok(PathBuf::from(path));
    }
    let name = libloading::library_filename("pdfium");
    if let Some(beside) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(name))).filter(|p| p.exists()) {
        return Ok(beside);
    }
    let carried = CARRIED.ok_or_else(|| PdfError("PDF needs the pdfium library: set VECSCRIBE_PDFIUM".to_owned()))?;
    let folder = FOLDER.get().cloned().unwrap_or_else(|| std::env::temp_dir().join("vecscribe"));
    unpacked(carried, &folder).map_err(|e| PdfError(format!("cannot put pdfium into {}: {e}", folder.display())))
}

/// The library as a file of `folder`, named after what is in it: another version of the program, perhaps running at
/// this moment, has its own. A file that is there is only taken when it is the very same.
fn unpacked(library: &[u8], folder: &Path) -> std::io::Result<PathBuf> {
    // FNV-1a: a name, not a safeguard; what the file holds is compared
    let sum = library.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let path = folder.join(format!("{}pdfium-{sum:016x}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX));
    let there = || std::fs::read(&path).is_ok_and(|found| found == library);
    if there() {
        return Ok(path);
    }
    std::fs::create_dir_all(folder)?;
    // written aside and moved, so that nobody loads a half of it
    let part = folder.join(format!(".pdfium-{}.part", std::process::id()));
    let moved = std::fs::write(&part, library).and_then(|()| std::fs::rename(&part, &path));
    if let Err(e) = moved {
        let _ = std::fs::remove_file(&part);
        // Windows does not let a library in use be replaced: another start of the program has just put it there
        return if there() { Ok(path) } else { Err(e) };
    }
    // those of earlier versions; one that is in use stays on Windows, and elsewhere lives on until it is let go
    for old in std::fs::read_dir(folder)?.flatten() {
        let name = old.file_name().to_string_lossy().into_owned();
        if old.path() != path && name.starts_with(&format!("{}pdfium-", std::env::consts::DLL_PREFIX)) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_carried_library_is_put_once_and_made_whole_again() {
        let folder = std::env::temp_dir().join(format!("vecscribe-pdfium-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let names = || {
            let mut names: Vec<_> = std::fs::read_dir(&folder)
                .expect("the folder")
                .flatten()
                .map(|f| f.file_name().into_string().expect("a name"))
                .collect();
            names.sort();
            names
        };
        let path = unpacked(b"the library", &folder).expect("it is put");
        assert_eq!(std::fs::read(&path).expect("a file"), b"the library");
        let written = std::fs::metadata(&path).and_then(|m| m.modified()).expect("a time");
        assert_eq!(unpacked(b"the library", &folder).expect("it is there"), path);
        assert_eq!(std::fs::metadata(&path).and_then(|m| m.modified()).expect("a time"), written, "not written again");

        std::fs::write(&path, b"half").expect("broken");
        assert_eq!(unpacked(b"the library", &folder).expect("it is put again"), path);
        assert_eq!(std::fs::read(&path).expect("a file"), b"the library");

        std::fs::write(folder.join("notes.txt"), "mine").expect("another file");
        let newer = unpacked(b"a newer library", &folder).expect("it is put");
        assert_ne!(newer, path);
        let mut left = [newer.file_name().and_then(|n| n.to_str()).expect("a name"), "notes.txt"];
        left.sort_unstable(); // the library is called otherwise on Windows
        assert_eq!(names(), left, "only the old one goes");
        let _ = std::fs::remove_dir_all(&folder);
    }
}

fn load() -> Result<Pdfium, PdfError> {
    let path = library_path()?;
    // SAFETY: loading pdfium runs no code of its own but its initialisers.
    #[allow(unsafe_code, reason = "loading a C library")]
    let library = unsafe { libloading::Library::new(&path) }
        .map_err(|e| PdfError(format!("cannot load pdfium from {}: {e}", path.display())))?;
    // SAFETY: the library is pdfium, and its functions have the types of `functions!`.
    #[allow(unsafe_code, reason = "the functions of a C library")]
    let f = unsafe { Functions::load(&library)? };
    let config = Config { version: 2, user_font_paths: std::ptr::null(), isolate: std::ptr::null_mut(), v8_embedder_slot: 0 };
    // SAFETY: called once, before any other function, with a configuration of version 2.
    #[allow(unsafe_code, reason = "a call of a C library")]
    unsafe {
        (f.FPDF_InitLibraryWithConfig)(&raw const config);
    }
    Ok(Pdfium { f, _library: library })
}

/// The library, to be used by one thread at a time.
///
/// # Errors
///
/// When it is not found or cannot be loaded.
pub fn pdfium() -> Result<MutexGuard<'static, Pdfium>, PdfError> {
    static LIBRARY: OnceLock<Result<Mutex<Pdfium>, PdfError>> = OnceLock::new();
    match LIBRARY.get_or_init(|| load().map(Mutex::new)) {
        Ok(lock) => Ok(lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner)),
        Err(e) => Err(e.clone()),
    }
}

/// Calls a function of the library.
macro_rules! call {
    ($pdfium:expr, $name:ident($($arg:expr),*)) => {{
        // SAFETY: the handles passed are alive (they are held by values that borrow what made them) and the pointers
        // point to values of the types pdfium writes.
        #[allow(unsafe_code, reason = "a call of a C library")]
        let out = unsafe { ($pdfium.f.$name)($($arg),*) };
        out
    }};
}

/// The words pypdfium2 gives to the errors of pdfium.
fn error_text(code: u64) -> String {
    match code {
        0 => "Success".to_owned(),
        1 => "Unknown error".to_owned(),
        2 => "File access error".to_owned(),
        3 => "Data format error".to_owned(),
        4 => "Incorrect password error".to_owned(),
        5 => "Unsupported security scheme error".to_owned(),
        6 => "Page not found or content error".to_owned(),
        other => format!("Unhandled error code {other}"),
    }
}

impl Pdfium {
    /// A document in memory; it borrows its bytes, which pdfium reads as it goes.
    ///
    /// # Errors
    ///
    /// As `PdfDocument` of pypdfium2: when it has no pages.
    pub fn open<'a>(&'a self, data: &'a [u8]) -> Result<Document<'a>, PdfError> {
        let handle = call!(self, FPDF_LoadMemDocument64(data.as_ptr().cast(), data.len(), std::ptr::null()));
        let document = Document { pdfium: self, handle, _data: PhantomData };
        if handle.is_null() || call!(self, FPDF_GetPageCount(handle)) < 1 {
            #[allow(clippy::useless_conversion, reason = "c_ulong is u32 on Windows")]
            let code = u64::from(call!(self, FPDF_GetLastError()));
            return Err(PdfError(format!("Failed to load document (PDFium: {}).", error_text(code))));
        }
        Ok(document)
    }
}

/// An open document.
pub struct Document<'a> {
    pdfium: &'a Pdfium,
    handle: Handle,
    _data: PhantomData<&'a [u8]>,
}

impl Drop for Document<'_> {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            call!(self.pdfium, FPDF_CloseDocument(self.handle));
        }
    }
}

impl Document<'_> {
    /// Pages.
    #[must_use]
    pub fn len(&self) -> usize {
        usize::try_from(call!(self.pdfium, FPDF_GetPageCount(self.handle))).unwrap_or(0)
    }

    /// Whether it has no pages (an open document always has some).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// A page, from nought.
    ///
    /// # Errors
    ///
    /// When pdfium cannot load it.
    pub fn page(&self, index: usize) -> Result<Page<'_>, PdfError> {
        let index = c_int::try_from(index).map_err(|_| PdfError("Failed to load page.".to_owned()))?;
        let handle = call!(self.pdfium, FPDF_LoadPage(self.handle, index));
        if handle.is_null() {
            return Err(PdfError("Failed to load page.".to_owned()));
        }
        Ok(Page { pdfium: self.pdfium, handle, document: self.handle, _document: PhantomData })
    }
}

/// A page.
pub struct Page<'a> {
    pdfium: &'a Pdfium,
    handle: Handle,
    /// Of its document, which pdfium needs to draw a picture of it.
    document: Handle,
    _document: PhantomData<&'a Document<'a>>,
}

impl Drop for Page<'_> {
    fn drop(&mut self) {
        call!(self.pdfium, FPDF_ClosePage(self.handle));
    }
}

impl Page<'_> {
    /// Points, as shown.
    #[must_use]
    pub fn width(&self) -> f32 {
        call!(self.pdfium, FPDF_GetPageWidthF(self.handle))
    }

    /// Points, as shown.
    #[must_use]
    pub fn height(&self) -> f32 {
        call!(self.pdfium, FPDF_GetPageHeightF(self.handle))
    }

    /// Degrees, clockwise.
    ///
    /// # Errors
    ///
    /// As pypdfium2, when pdfium does not know it.
    pub fn rotation(&self) -> Result<u32, PdfError> {
        match call!(self.pdfium, FPDFPage_GetRotation(self.handle)) {
            turn @ 0..=3 => Ok(turn as u32 * 90),
            _ => Err(PdfError("Failed to get page rotation.".to_owned())),
        }
    }

    /// Its objects, in the order they are painted.
    #[must_use]
    pub fn objects(&self) -> Vec<Object<'_>> {
        let count = call!(self.pdfium, FPDFPage_CountObjects(self.handle));
        (0..count)
            .map(|i| Object {
                pdfium: self.pdfium,
                handle: call!(self.pdfium, FPDFPage_GetObject(self.handle, i)),
                _page: PhantomData,
            })
            .collect()
    }

    /// Its text.
    ///
    /// # Errors
    ///
    /// When pdfium cannot read it.
    pub fn text(&self) -> Result<TextPage<'_>, PdfError> {
        let handle = call!(self.pdfium, FPDFText_LoadPage(self.handle));
        if handle.is_null() {
            return Err(PdfError("Failed to load text page.".to_owned()));
        }
        Ok(TextPage { pdfium: self.pdfium, handle, _page: PhantomData })
    }

    /// `render(scale, grayscale=True)` of pypdfium2: the page in grey on white, `scale` pixels a point, row after row.
    ///
    /// # Errors
    ///
    /// When the bitmap cannot be made.
    pub fn render_grey(&self, scale: f64) -> Result<Bitmap, PdfError> {
        let size = |points: f32| c_int::try_from((f64::from(points) * scale).ceil() as i64).ok().filter(|&n| n > 0);
        let (Some(width), Some(height)) = (size(self.width()), size(self.height())) else {
            return Err(PdfError("Failed to create bitmap.".to_owned()));
        };
        let (w, h) = (width as usize, height as usize);
        // a buffer of its own, packed, as `PdfBitmap.new_native` makes it
        let mut pixels = vec![0_u8; w * h];
        let bitmap = call!(self.pdfium, FPDFBitmap_CreateEx(width, height, BITMAP_GREY, pixels.as_mut_ptr().cast(), width));
        if bitmap.is_null() {
            return Err(PdfError("Failed to create bitmap.".to_owned()));
        }
        let filled = call!(self.pdfium, FPDFBitmap_FillRect(bitmap, 0, 0, width, height, 0xFFFF_FFFF));
        if filled != 0 {
            let flags = RENDER_GREY | RENDER_ANNOTATIONS;
            call!(self.pdfium, FPDF_RenderPageBitmap(bitmap, self.handle, 0, 0, width, height, 0, flags));
        }
        call!(self.pdfium, FPDFBitmap_Destroy(bitmap));
        if filled == 0 {
            return Err(PdfError("Failed to fill bitmap rectangle.".to_owned()));
        }
        Ok(Bitmap { width: w, height: h, depth: 1, format: 1, pixels })
    }

    /// `get_bitmap(render=True)` of a picture of the page, as pypdfium2 draws it: about as many pixels as its file
    /// has, turned and cut as it is placed.
    ///
    /// # Errors
    ///
    /// As pypdfium2: when pdfium does not tell its size or place, or cannot draw it.
    pub fn picture(&self, picture: &Object<'_>) -> Result<Bitmap, PdfError> {
        let (mut w, mut h) = picture.pixel_size()?;
        let (l, b, r, t) = picture.bounds()?;
        let (wide, tall) = ((f64::from(r) - f64::from(l)).abs(), (f64::from(t) - f64::from(b)).abs());
        if (w < h) != (wide < tall) {
            (w, h) = (h, w);
        }
        let (scale, other) = (f64::from(w) / wide, f64::from(h) / tall);
        let scale = if other > scale { other } else { scale };
        let was = picture.raw_matrix()?;
        let [a, b, c, d, e, f] = [was.a, was.b, was.c, was.d, was.e, was.f].map(f64::from);
        // `PdfMatrix.scale`: times (scale, 0, 0, scale, 0, 0), in doubles, stored as floats
        let scaled = Matrix {
            a: (a * scale + b * 0.0) as f32,
            b: (a * 0.0 + b * scale) as f32,
            c: (c * scale + d * 0.0) as f32,
            d: (c * 0.0 + d * scale) as f32,
            e: (e * scale + f * 0.0 + 0.0) as f32,
            f: (e * 0.0 + f * scale + 0.0) as f32,
        };
        picture.set_raw_matrix(&scaled)?;
        let raw = call!(self.pdfium, FPDFImageObj_GetRenderedBitmap(self.document, self.handle, picture.handle));
        let restored = picture.set_raw_matrix(&was);
        if raw.is_null() {
            return Err(PdfError("Failed to get bitmap of image.".to_owned()));
        }
        let bitmap = Bitmap::copied(self.pdfium, raw);
        call!(self.pdfium, FPDFBitmap_Destroy(raw));
        restored?;
        bitmap
    }
}

/// A picture pdfium drew, copied out of its memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    /// Pixels across.
    pub width: usize,
    /// Pixels down.
    pub height: usize,
    /// Bytes of a pixel: 1 grey, 3 blue, green, red, 4 blue, green, red and alpha (or nothing).
    pub depth: usize,
    /// `FPDFBitmap_*`: 1 grey, 2 BGR, 3 BGRx, 4 BGRA, 5 premultiplied BGRA.
    pub format: i32,
    /// Row after row, without what pads them.
    pub pixels: Vec<u8>,
}

impl Bitmap {
    fn copied(pdfium: &Pdfium, raw: Handle) -> Result<Self, PdfError> {
        let width = call!(pdfium, FPDFBitmap_GetWidth(raw));
        let height = call!(pdfium, FPDFBitmap_GetHeight(raw));
        let stride = call!(pdfium, FPDFBitmap_GetStride(raw));
        let format = call!(pdfium, FPDFBitmap_GetFormat(raw));
        let depth = match format {
            1 => 1,
            2 => 3,
            3..=5 => 4,
            // pypdfium2 has no name for it, and Pillow no way to read it
            other => return Err(PdfError(format!("{other}"))),
        };
        let (Ok(width), Ok(height), Ok(stride)) = (usize::try_from(width), usize::try_from(height), usize::try_from(stride))
        else {
            return Err(PdfError("Failed to get bitmap of image.".to_owned()));
        };
        let buffer = call!(pdfium, FPDFBitmap_GetBuffer(raw)).cast::<u8>().cast_const();
        if buffer.is_null() || stride < width * depth {
            return Err(PdfError("Failed to get bitmap of image.".to_owned()));
        }
        // SAFETY: pdfium keeps `height` rows of `stride` bytes there until the bitmap is destroyed, which is after this.
        #[allow(unsafe_code, reason = "the memory of a C library")]
        let all = unsafe { std::slice::from_raw_parts(buffer, stride * height) };
        let pixels = all.chunks_exact(stride.max(1)).take(height).flat_map(|row| &row[..width * depth]).copied().collect();
        Ok(Self { width, height, depth, format, pixels })
    }
}

/// An object of a page or of a form.
#[derive(Clone, Copy)]
pub struct Object<'a> {
    pdfium: &'a Pdfium,
    handle: Handle,
    _page: PhantomData<&'a Page<'a>>,
}

/// A piece of a path: its point, as pdfium keeps it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// Of the point; nought when pdfium does not give it.
    pub x: f32,
    /// Likewise.
    pub y: f32,
    /// [`SEGMENT_LINETO`], [`SEGMENT_BEZIERTO`], [`SEGMENT_MOVETO`], or -1.
    pub kind: i32,
    /// Whether the piece closes its figure.
    pub close: bool,
}

impl<'a> Object<'a> {
    /// [`PAGEOBJ_PATH`], [`PAGEOBJ_FORM`], or another.
    #[must_use]
    pub fn kind(&self) -> i32 {
        call!(self.pdfium, FPDFPageObj_GetType(self.handle))
    }

    /// a, b, c, d, e, f; noughts when pdfium does not give it.
    #[must_use]
    pub fn matrix(&self) -> [f32; 6] {
        let mut m = Matrix::default();
        call!(self.pdfium, FPDFPageObj_GetMatrix(self.handle, &raw mut m));
        [m.a, m.b, m.c, m.d, m.e, m.f]
    }

    fn raw_matrix(&self) -> Result<Matrix, PdfError> {
        let mut m = Matrix::default();
        if call!(self.pdfium, FPDFPageObj_GetMatrix(self.handle, &raw mut m)) == 0 {
            return Err(PdfError("Failed to get matrix of pageobject.".to_owned()));
        }
        Ok(m)
    }

    fn set_raw_matrix(&self, m: &Matrix) -> Result<(), PdfError> {
        if call!(self.pdfium, FPDFPageObj_SetMatrix(self.handle, m)) == 0 {
            return Err(PdfError("Failed to set matrix of pageobject.".to_owned()));
        }
        Ok(())
    }

    /// Left, bottom, right, top on the page (in its form, for an object of a form).
    ///
    /// # Errors
    ///
    /// As pypdfium2, when pdfium does not give them.
    pub fn bounds(&self) -> Result<(f32, f32, f32, f32), PdfError> {
        let (mut l, mut b, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
        if call!(self.pdfium, FPDFPageObj_GetBounds(self.handle, &raw mut l, &raw mut b, &raw mut r, &raw mut t)) == 0 {
            return Err(PdfError("Failed to locate pageobject.".to_owned()));
        }
        Ok((l, b, r, t))
    }

    /// Pixels of the file of a picture, across and down.
    ///
    /// # Errors
    ///
    /// As pypdfium2, when it is no picture or pdfium cannot read it.
    pub fn pixel_size(&self) -> Result<(u32, u32), PdfError> {
        let (mut w, mut h) = (0, 0);
        if call!(self.pdfium, FPDFImageObj_GetImagePixelSize(self.handle, &raw mut w, &raw mut h)) == 0 {
            return Err(PdfError("Failed to get image size.".to_owned()));
        }
        Ok((w, h))
    }

    /// The objects of a form.
    #[must_use]
    pub fn form_objects(&self) -> Vec<Object<'a>> {
        let count = call!(self.pdfium, FPDFFormObj_CountObjects(self.handle));
        (0..count.max(0))
            .map(|i| Object {
                pdfium: self.pdfium,
                handle: call!(self.pdfium, FPDFFormObj_GetObject(self.handle, i as c_ulong)),
                _page: PhantomData,
            })
            .collect()
    }

    /// How a path is painted: its fill mode (nought: not filled) and whether it is stroked.
    #[must_use]
    pub fn draw_mode(&self) -> (i32, bool) {
        let (mut fill, mut stroke) = (0, 0);
        call!(self.pdfium, FPDFPath_GetDrawMode(self.handle, &raw mut fill, &raw mut stroke));
        (fill, stroke != 0)
    }

    /// Red, green, blue, alpha of its lines; noughts when pdfium does not give them.
    #[must_use]
    pub fn stroke_color(&self) -> [u32; 4] {
        let [mut r, mut g, mut b, mut a] = [0; 4];
        call!(self.pdfium, FPDFPageObj_GetStrokeColor(self.handle, &raw mut r, &raw mut g, &raw mut b, &raw mut a));
        [r, g, b, a]
    }

    /// Likewise of its inside.
    #[must_use]
    pub fn fill_color(&self) -> [u32; 4] {
        let [mut r, mut g, mut b, mut a] = [0; 4];
        call!(self.pdfium, FPDFPageObj_GetFillColor(self.handle, &raw mut r, &raw mut g, &raw mut b, &raw mut a));
        [r, g, b, a]
    }

    /// The pieces of a path.
    #[must_use]
    pub fn segments(&self) -> Vec<Segment> {
        let count = call!(self.pdfium, FPDFPath_CountSegments(self.handle));
        (0..count.max(0))
            .map(|i| {
                let seg = call!(self.pdfium, FPDFPath_GetPathSegment(self.handle, i));
                let (mut x, mut y) = (0.0, 0.0);
                call!(self.pdfium, FPDFPathSegment_GetPoint(seg, &raw mut x, &raw mut y));
                Segment {
                    x,
                    y,
                    kind: call!(self.pdfium, FPDFPathSegment_GetType(seg)),
                    close: call!(self.pdfium, FPDFPathSegment_GetClose(seg)) != 0,
                }
            })
            .collect()
    }

    /// Width of its lines, in its own units; nought when pdfium does not give it.
    #[must_use]
    pub fn stroke_width(&self) -> f32 {
        let mut width = 0.0;
        call!(self.pdfium, FPDFPageObj_GetStrokeWidth(self.handle, &raw mut width));
        width
    }

    /// How far into its dashes its lines begin.
    #[must_use]
    pub fn dash_phase(&self) -> f32 {
        let mut phase = 0.0;
        call!(self.pdfium, FPDFPageObj_GetDashPhase(self.handle, &raw mut phase));
        phase
    }

    /// Its dashes: ink and gap in turn; none for solid lines.
    #[must_use]
    pub fn dash_array(&self) -> Vec<f32> {
        let count = call!(self.pdfium, FPDFPageObj_GetDashCount(self.handle));
        let Ok(count) = usize::try_from(count) else { return Vec::new() };
        if count == 0 {
            return Vec::new();
        }
        let mut array = vec![0.0; count];
        call!(self.pdfium, FPDFPageObj_GetDashArray(self.handle, array.as_mut_ptr(), count));
        array
    }
}

/// The text of a page.
pub struct TextPage<'a> {
    pdfium: &'a Pdfium,
    handle: Handle,
    _page: PhantomData<&'a Page<'a>>,
}

impl Drop for TextPage<'_> {
    fn drop(&mut self) {
        call!(self.pdfium, FPDFText_ClosePage(self.handle));
    }
}

impl TextPage<'_> {
    /// Characters.
    #[must_use]
    pub fn count_chars(&self) -> i32 {
        call!(self.pdfium, FPDFText_CountChars(self.handle))
    }

    /// `get_text_range(index, 1)` of pypdfium2: the character as UTF-16, empty when pdfium leaves it out of the text.
    #[must_use]
    pub fn char_text(&self, index: i32) -> Vec<u16> {
        let at = call!(self.pdfium, FPDFText_GetTextIndexFromCharIndex(self.handle, index));
        if at == -1 {
            return Vec::new();
        }
        let room = 2; // one unit and the nought after it
        let mut buffer = vec![0_u16; room];
        let out = call!(self.pdfium, FPDFText_GetText(self.handle, index, 1, buffer.as_mut_ptr()));
        buffer.truncate(usize::try_from(out - 1).unwrap_or(0).min(room));
        buffer
    }

    /// Where it stands, if pdfium knows.
    #[must_use]
    pub fn char_origin(&self, index: i32) -> Option<(f64, f64)> {
        let (mut x, mut y) = (0.0, 0.0);
        (call!(self.pdfium, FPDFText_GetCharOrigin(self.handle, index, &raw mut x, &raw mut y)) != 0).then_some((x, y))
    }

    /// Radians, as pdfium counts them (clockwise).
    #[must_use]
    pub fn char_angle(&self, index: i32) -> f32 {
        call!(self.pdfium, FPDFText_GetCharAngle(self.handle, index))
    }

    /// Left, bottom, right, top.
    ///
    /// # Errors
    ///
    /// As pypdfium2, when pdfium does not give it.
    pub fn char_box(&self, index: i32) -> Result<(f64, f64, f64, f64), PdfError> {
        let (mut l, mut r, mut b, mut t) = (0.0, 0.0, 0.0, 0.0);
        let ok = call!(self.pdfium, FPDFText_GetCharBox(self.handle, index, &raw mut l, &raw mut r, &raw mut b, &raw mut t));
        if ok == 0 {
            return Err(PdfError("Failed to get charbox.".to_owned()));
        }
        Ok((l, b, r, t))
    }

    /// The size of its font.
    #[must_use]
    pub fn font_size(&self, index: i32) -> f64 {
        call!(self.pdfium, FPDFText_GetFontSize(self.handle, index))
    }
}
