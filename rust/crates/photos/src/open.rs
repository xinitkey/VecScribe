//! `open_photo`: a file as the grey picture Pillow makes of it: PNG here, GIF, BMP, TIFF, WebP and JPEG in `formats`.

use std::fmt;
use std::io::Cursor;

use vecscribe_imaging::{Grey, Turn, grey_of_rgb, grey_of_rgba_on_white, rgba_on_white};

use crate::formats;

/// Pixels a photo may have.
const MAX_PIXELS: u64 = 80_000_000;
/// Pillow refuses to open what is larger than this: it could be a decompression bomb.
const BOMB: u64 = 2 * 89_478_485;

/// Why a photo is not drawn; `code` and `values` are for translations, as `DocumentError` of Python.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoError {
    /// The word the page finds its translation by; some errors have none.
    pub code: Option<String>,
    /// In English.
    pub message: String,
}

impl PhotoError {
    pub(crate) fn new(code: Option<&str>, message: impl Into<String>) -> Self {
        Self { code: code.map(str::to_owned), message: message.into() }
    }
}

impl fmt::Display for PhotoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PhotoError {}

pub(crate) fn unreadable(why: &str) -> PhotoError {
    PhotoError::new(Some("photo_unreadable"), format!("cannot read the photo: {why}"))
}

/// What Pillow and `open_photo` say of a picture this large before it is read: a possible decompression bomb, then
/// too many pixels to draw.
pub(crate) fn size_checked(width: usize, height: usize) -> Result<(), PhotoError> {
    let pixels = width as u64 * height as u64;
    if pixels > BOMB {
        return Err(unreadable(&format!(
            "Image size ({pixels} pixels) exceeds limit of {BOMB} pixels, could be decompression bomb DOS attack."
        )));
    }
    if pixels > MAX_PIXELS {
        return Err(PhotoError::new(Some("photo_large"), "the photo is too large"));
    }
    Ok(())
}

/// A photo decoded, before it is turned as its EXIF says.
pub(crate) struct Decoded {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) grey: Vec<u8>,
    /// The EXIF orientation, 1 to 8.
    pub(crate) orientation: u16,
}

/// `open_photo`: grey, turned as its EXIF says, transparent parts on white paper.
///
/// # Errors
/// A HEIC photo, one too large, one that cannot be read, and the kinds not opened yet.
pub fn open_photo(data: &[u8]) -> Result<Grey, PhotoError> {
    if data.len() >= 12 && [&b"ftypheic"[..], b"ftypheix", b"ftypmif1", b"ftypavif"].contains(&&data[4..12]) {
        return Err(PhotoError::new(Some("photo_heic"), "HEIC photos are not supported: save it as JPEG"));
    }
    let decoded = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(data)?
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        formats::gif(data)?
    } else if data.starts_with(b"BM") {
        formats::bmp(data)?
    } else if data.starts_with(b"II*\0") || data.starts_with(b"MM\0*") {
        formats::tiff(data)?
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        formats::webp(data)?
    } else if data.starts_with(b"\xff\xd8\xff") {
        formats::jpeg(data)?
    } else {
        return Err(unreadable("cannot identify image file <_io.BytesIO object>"));
    };
    size_checked(decoded.width, decoded.height)?;
    let image = Grey::new(decoded.width, decoded.height, decoded.grey);
    Ok(match decoded.orientation {
        2 => flipped(&image),
        3 => image.turned(Turn::Over),
        4 => flipped(&image.turned(Turn::Over)),
        5 => image.transposed(),
        6 => image.turned(Turn::Right),
        7 => image.turned(Turn::Over).transposed(),
        8 => image.turned(Turn::Left),
        _ => image,
    })
}

/// The most significant bytes of samples of 16 bits, as Pillow keeps them.
fn high_bytes(raw: &[u8]) -> Vec<u8> {
    raw.as_chunks::<2>().0.iter().map(|&[high, _]| high).collect()
}

/// Samples of fewer than 8 bits, one byte each, as they are (0..2^bits - 1).
pub(crate) fn unpacked(raw: &[u8], bits: u8, width: usize, height: usize) -> Vec<u8> {
    let per_row = (width * usize::from(bits)).div_ceil(8);
    let mask = (1_u16 << bits) - 1;
    let mut out = Vec::with_capacity(width * height);
    for row in raw.chunks(per_row).take(height) {
        for x in 0..width {
            let bit = x * usize::from(bits);
            let byte = u16::from(row[bit / 8]);
            out.push(((byte >> (8 - usize::from(bits) - bit % 8)) & mask) as u8);
        }
    }
    out
}

fn png(data: &[u8]) -> Result<Decoded, PhotoError> {
    use png::{BitDepth, ColorType, Decoder, Transformations};
    // a wrong checksum is no reason to refuse a picture that unpacks; Pillow does not look at those of the pixels either
    let mut options = png::DecodeOptions::default();
    options.set_ignore_crc(true);
    let mut decoder = Decoder::new_with_options(Cursor::new(data), options);
    decoder.set_transformations(Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| unreadable(&e.to_string()))?;
    let (width, height) = {
        let info = reader.info();
        (info.width as usize, info.height as usize)
    };
    size_checked(width, height)?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or_else(|| unreadable("too large"))?];
    let frame = reader.next_frame(&mut buf).map_err(|e| unreadable(&e.to_string()))?;
    let raw = &buf[..frame.buffer_size()];
    let info = reader.info();
    let (colour, depth) = (info.color_type, info.bit_depth);
    let trns = info.trns.as_deref().map(<[u8]>::to_vec);
    let palette = info.palette.as_deref().map(<[u8]>::to_vec);
    let exif = info.exif_metadata.as_deref().map(<[u8]>::to_vec);
    let sixteen = depth == BitDepth::Sixteen;
    let grey = match colour {
        ColorType::Grayscale if sixteen => {
            // "I;16": every tone over 65535, to the nearest of 0..255
            raw.as_chunks::<2>()
                .0
                .iter()
                .map(|&b| ((f64::from(u16::from_be_bytes(b)) / 65535.0).clamp(0.0, 1.0) * 255.0).round_ties_even() as u8)
                .collect()
        }
        ColorType::Grayscale => {
            let bits = depth as u8;
            let (values, scale): (Vec<u8>, u8) = if bits == 8 {
                (raw.to_vec(), 1)
            } else {
                (unpacked(raw, bits, width, height), (255 / ((1_u16 << bits) - 1)) as u8)
            };
            // below 16 bits the png crate keeps only the low byte of the key
            let key = trns.as_ref().and_then(|t| t.first()).map(|&k| u16::from(k));
            values.iter().map(|&v| if key == Some(u16::from(v * scale)) { 255 } else { v * scale }).collect()
        }
        ColorType::Rgb => {
            let rgb = if sixteen { high_bytes(raw) } else { raw.to_vec() };
            let key = trns.as_ref().and_then(|t| match t.len() {
                3 => Some([0, 1, 2].map(|k| u16::from(t[k]))),
                6.. => Some([0, 2, 4].map(|k| u16::from_be_bytes([t[k], t[k + 1]]))),
                _ => None,
            });
            match key {
                Some(key) => {
                    let rgba: Vec<u8> = rgb
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|&[r, g, b]| {
                            let clear = [r, g, b].map(u16::from) == key;
                            [r, g, b, if clear { 0 } else { 255 }]
                        })
                        .collect();
                    grey_of_rgba_on_white(&rgba)
                }
                None => grey_of_rgb(&rgb),
            }
        }
        ColorType::GrayscaleAlpha => {
            let la = if sixteen { high_bytes(raw) } else { raw.to_vec() };
            let rgba: Vec<u8> = la.as_chunks::<2>().0.iter().flat_map(|&[l, a]| [l, l, l, a]).collect();
            grey_of_rgba_on_white(&rgba)
        }
        ColorType::Rgba => grey_of_rgba_on_white(&if sixteen { high_bytes(raw) } else { raw.to_vec() }),
        ColorType::Indexed => {
            let palette = palette.ok_or_else(|| unreadable("a palette is missing"))?;
            let bits = depth as u8;
            let index = if bits == 8 { raw.to_vec() } else { unpacked(raw, bits, width, height) };
            let entry = |i: u8| {
                let k = usize::from(i) * 3;
                palette.get(k..k + 3).map_or([0, 0, 0], |p| [p[0], p[1], p[2]])
            };
            match trns {
                Some(alpha) => {
                    let rgba: Vec<u8> = index
                        .iter()
                        .flat_map(|&i| {
                            let [r, g, b] = entry(i);
                            [r, g, b, alpha.get(usize::from(i)).copied().unwrap_or(255)]
                        })
                        .collect();
                    let shown = rgba_on_white(&rgba);
                    grey_of_rgb(&shown.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect::<Vec<_>>())
                }
                None => grey_of_rgb(&index.iter().flat_map(|&i| entry(i)).collect::<Vec<_>>()),
            }
        }
    };
    Ok(Decoded { width, height, grey, orientation: exif.as_deref().map_or(1, orientation) })
}

/// Left to right.
fn flipped(g: &Grey) -> Grey {
    let pixels = (0..g.height()).flat_map(|y| g.row(y).iter().rev().copied()).collect();
    Grey::new(g.width(), g.height(), pixels)
}

/// The orientation tag 0x0112 of EXIF data (a TIFF structure), 1 if there is none.
pub(crate) fn orientation(exif: &[u8]) -> u16 {
    let exif = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
    let big = match exif.get(..2) {
        Some(b"MM") => true,
        Some(b"II") => false,
        _ => return 1,
    };
    let u16_at = |k: usize| {
        exif.get(k..k + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) })
    };
    let u32_at = |k: usize| {
        exif.get(k..k + 4).map(|b| {
            if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }
        })
    };
    let Some(ifd) = u32_at(4).map(|v| v as usize) else { return 1 };
    let Some(count) = u16_at(ifd) else { return 1 };
    for n in 0..usize::from(count) {
        let entry = ifd + 2 + 12 * n;
        if u16_at(entry) == Some(0x0112) && u16_at(entry + 2) == Some(3) {
            return u16_at(entry + 8).unwrap_or(1);
        }
    }
    1
}
