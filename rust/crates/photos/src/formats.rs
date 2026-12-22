//! The kinds of photos other than PNG, each made grey as Pillow makes it: GIF, BMP, TIFF, WebP and JPEG.

use std::io::Cursor;

use vecscribe_imaging::{grey_of_rgb, grey_of_rgba_on_white};

use crate::open::{Decoded, PhotoError, orientation, size_checked, unpacked, unreadable};

fn rgb_entry(palette: &[u8], i: usize) -> [u8; 3] {
    palette.get(i * 3..i * 3 + 3).map_or([0, 0, 0], |p| [p[0], p[1], p[2]])
}

/// GIF: the first frame on its screen; where there is no frame, the transparent index, else 0.
pub(crate) fn gif(data: &[u8]) -> Result<Decoded, PhotoError> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::Indexed);
    let mut decoder = options.read_info(Cursor::new(data)).map_err(|e| unreadable(&e.to_string()))?;
    let (screen_w, screen_h) = (usize::from(decoder.width()), usize::from(decoder.height()));
    size_checked(screen_w, screen_h)?;
    let global = decoder.global_palette().map(<[u8]>::to_vec);
    let frame = decoder
        .read_next_frame()
        .map_err(|e| unreadable(&e.to_string()))?
        .ok_or_else(|| unreadable("image not found in GIF frame"))?;
    let (left, top, fw, fh) =
        (usize::from(frame.left), usize::from(frame.top), usize::from(frame.width), usize::from(frame.height));
    let (width, height) = (screen_w.max(left + fw), screen_h.max(top + fh));
    size_checked(width, height)?;
    let transparent = frame.transparent;
    let mut index = vec![transparent.unwrap_or(0); width * height];
    for y in 0..fh {
        for x in 0..fw {
            index[(top + y) * width + left + x] = frame.buffer[y * fw + x];
        }
    }
    // a palette of greys in their order is no palette: the indices are the tones
    let needed =
        |p: &[u8]| p.as_chunks::<3>().0.iter().enumerate().any(|(i, &[r, g, b])| !(i == usize::from(r) && r == g && g == b));
    let palette = frame.palette.clone().filter(|p| needed(p)).or(global.filter(|p| needed(p)));
    let grey = index
        .iter()
        .map(|&i| {
            if transparent == Some(i) {
                255
            } else {
                palette.as_ref().map_or(i, |p| grey_of_rgb(&rgb_entry(p, usize::from(i)))[0])
            }
        })
        .collect();
    Ok(Decoded { width, height, grey, orientation: 1 })
}

fn le16(d: &[u8], k: usize) -> Option<u32> {
    d.get(k..k + 2).map(|b| u32::from(u16::from_le_bytes([b[0], b[1]])))
}

fn le32(d: &[u8], k: usize) -> Option<u32> {
    d.get(k..k + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// How Pillow keeps the pixels of a BMP of 8 bits or fewer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Indexed {
    /// Two entries, black and white: mode "1".
    Bilevel,
    /// Every entry the grey of its number: mode "L", the numbers are the tones.
    Grey,
    /// Mode "P".
    Palette,
}

/// The layouts of 16, 24 and 32 bits Pillow reads, by bits and masks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Bgr15,
    Bgr16,
    Bgr,
    Bgrx,
    Xbgr,
    Bgxr,
    Abgr,
    Rgba,
    Bgra,
    Bgar,
}

impl Layout {
    fn has_alpha(self) -> bool {
        matches!(self, Self::Abgr | Self::Rgba | Self::Bgra | Self::Bgar)
    }

    /// Red, green, blue and alpha of one pixel.
    fn rgba(self, p: &[u8]) -> [u8; 4] {
        let five = |v: u32| (v * 255 / 31) as u8;
        let word = || u32::from(u16::from_le_bytes([p[0], p[1]]));
        match self {
            Self::Bgr15 => {
                let v = word();
                [five((v >> 10) & 31), five((v >> 5) & 31), five(v & 31), 255]
            }
            Self::Bgr16 => {
                let v = word();
                [five((v >> 11) & 31), (((v >> 5) & 63) * 255 / 63) as u8, five(v & 31), 255]
            }
            Self::Bgr | Self::Bgrx => [p[2], p[1], p[0], 255],
            Self::Xbgr => [p[3], p[2], p[1], 255],
            Self::Bgxr => [p[3], p[1], p[0], 255],
            Self::Abgr => [p[3], p[2], p[1], p[0]],
            Self::Rgba => [p[0], p[1], p[2], p[3]],
            Self::Bgra => [p[2], p[1], p[0], p[3]],
            Self::Bgar => [p[3], p[1], p[0], p[2]],
        }
    }
}

/// What Pillow says when a file ends before its pixels do: its raw decoder takes rows of `bytes`, `skip` bytes
/// apart, while there are enough, and names what is left.
fn truncated(available: usize, bytes: usize, skip: usize) -> PhotoError {
    let mut used = 0;
    if bytes > 0 && available >= bytes {
        let lines = 1 + (available - bytes) / (bytes + skip);
        used = lines * bytes + (lines - 1) * skip;
        if available - used >= skip {
            used += skip;
        }
    }
    unreadable(&format!("image file is truncated ({} bytes not processed)", available - used))
}

/// Pillow's raw decoder: `height` rows of `bytes`, `stride` apart from `offset`; the rows from the top.
fn raw_rows(
    data: &[u8],
    offset: usize,
    (bytes, stride): (usize, usize),
    height: usize,
    top_down: bool,
) -> Result<Vec<&[u8]>, PhotoError> {
    let available = data.len().saturating_sub(offset);
    if available == 0 {
        return Err(truncated(0, bytes, 0));
    }
    let skip = stride.checked_sub(bytes).ok_or_else(|| unreadable("codec configuration error when reading image file"))?;
    if available < height * bytes + (height - 1) * skip {
        return Err(truncated(available, bytes, skip));
    }
    let mut rows: Vec<&[u8]> = (0..height).map(|r| &data[offset + r * stride..offset + r * stride + bytes]).collect();
    if !top_down {
        rows.reverse();
    }
    Ok(rows)
}

/// Pillow's `BmpRleDecoder`: one index a byte, in the order of the file, as many as the runs give, at most
/// `width * height`; `four` for 4 bits a pixel.
fn rle_indices(data: &[u8], offset: usize, width: usize, height: usize, four: bool) -> Vec<u8> {
    let total = width * height;
    let mut out: Vec<u8> = Vec::new();
    let read = |at: &mut usize, n: usize| {
        let got = data.get(*at..).map_or(&[][..], |rest| &rest[..n.min(rest.len())]);
        *at += got.len();
        got
    };
    let (mut at, mut x) = (offset, 0_usize);
    while out.len() < total {
        let &[count, byte] = read(&mut at, 2) else { break };
        let (count, byte) = (usize::from(count), byte);
        if count > 0 {
            // a run of one byte: too long for its row, it is cut at the row's end
            let count = if x + count > width { width.saturating_sub(x) } else { count };
            if four {
                out.extend((0..count).map(|i| if i % 2 == 0 { byte >> 4 } else { byte & 0x0f }));
            } else {
                out.extend(std::iter::repeat_n(byte, count));
            }
            x += count;
            continue;
        }
        match byte {
            0 => {
                while !out.len().is_multiple_of(width) {
                    out.push(0);
                }
                x = 0;
            }
            1 => break,
            2 => {
                let &[right, up] = read(&mut at, 2) else { break };
                let gap = (total - out.len()).min(usize::from(right) + usize::from(up) * width);
                out.resize(out.len() + gap, 0);
                x = out.len() % width;
            }
            _ => {
                // so many indices as they are, the run padded to whole 16-bit words of the file
                let wanted = (total - out.len()).min(usize::from(byte));
                let bytes = if four { wanted.div_ceil(2) } else { wanted };
                let got = read(&mut at, bytes);
                if four {
                    for (i, &b) in got.iter().enumerate() {
                        out.push(b >> 4);
                        if i * 2 + 1 < wanted {
                            out.push(b & 0x0f);
                        }
                    }
                } else {
                    out.extend_from_slice(got);
                }
                if got.len() < bytes || out.len() == total {
                    break;
                }
                x += usize::from(byte);
                if !at.is_multiple_of(2) {
                    at += 1;
                }
            }
        }
    }
    out
}

/// BMP as Pillow's `BmpImagePlugin` reads it: palettes of 1, 4 and 8 bits, raw or in runs of 4 and 8 bits; 16, 24 and
/// 32 bits with the bit fields Pillow knows. Its errors in the same order.
pub(crate) fn bmp(data: &[u8]) -> Result<Decoded, PhotoError> {
    let unknown = || unreadable("cannot identify image file <_io.BytesIO object>");
    let mut offset = le32(data, 10).ok_or_else(unknown)? as usize;
    let header = le32(data, 14).ok_or_else(unknown)? as usize;
    if header > 4 && data.len() < 14 + header {
        return Err(unreadable("Truncated File Read"));
    }
    let h = data.get(18..14 + header.max(4)).unwrap_or_default();
    let (width, height, top_down, bits, compression, mut colors, padding) = if header == 12 {
        (le16(h, 0).ok_or_else(unknown)? as usize, le16(h, 2).ok_or_else(unknown)? as usize, false, le16(h, 6), 0, 0, 3)
    } else if [40, 52, 56, 64, 108, 124].contains(&header) {
        let raw_h = le32(h, 4).ok_or_else(unknown)?;
        let top_down = h[7] == 0xff;
        let height = if top_down { (u64::from(u32::MAX) + 1 - u64::from(raw_h)) as usize } else { raw_h as usize };
        (
            le32(h, 0).ok_or_else(unknown)? as usize,
            height,
            top_down,
            le16(h, 10),
            le32(h, 12).ok_or_else(unknown)?,
            le32(h, 28).ok_or_else(unknown)?,
            4,
        )
    } else {
        return Err(unreadable(&format!("Unsupported BMP header type ({header})")));
    };
    let bits = bits.ok_or_else(unknown)? as usize;
    let small = bits <= 8;
    if colors == 0 && small {
        colors = 1 << bits;
    }
    if offset == 14 + header && small {
        offset += padding * colors as usize;
    }
    if ![1, 4, 8, 16, 24, 32].contains(&bits) {
        return Err(unreadable(&format!("Unsupported BMP pixel depth ({bits})")));
    }
    let mut position = 14 + header;
    let mut layout = match bits {
        16 => Layout::Bgr15,
        24 => Layout::Bgr,
        _ => Layout::Bgrx,
    };
    match compression {
        3 => {
            let at = |k: usize| if header >= 52 { le32(h, 36 + 4 * k) } else { le32(data, 14 + header + 4 * k) };
            if header < 52 {
                [0, 1, 2].iter().try_for_each(|&k| at(k).map(drop)).ok_or_else(unknown)?;
                position += 12;
            }
            let alpha = if header >= 56 { le32(h, 48).unwrap_or(0) } else { 0 };
            let masks = [at(0).unwrap_or(0), at(1).unwrap_or(0), at(2).unwrap_or(0)];
            layout = match (bits, masks, alpha) {
                (16, [0x7c00, 0x3e0, 0x1f], _) => Layout::Bgr15,
                (16, [0xf800, 0x7e0, 0x1f], _) => Layout::Bgr16,
                (24, [0xff_0000, 0xff00, 0xff], _) => Layout::Bgr,
                (32, [0xff_0000, 0xff00, 0xff], 0) => Layout::Bgrx,
                (32, [0xff00_0000, 0xff_0000, 0xff00], 0) => Layout::Xbgr,
                (32, [0xff00_0000, 0xff00, 0xff], 0) => Layout::Bgxr,
                (32, [0xff00_0000, 0xff_0000, 0xff00], 0xff) => Layout::Abgr,
                (32, [0xff, 0xff00, 0xff_0000], 0xff00_0000) => Layout::Rgba,
                (32, [0xff_0000, 0xff00, 0xff], 0xff00_0000) | (32, [0, 0, 0], 0) => Layout::Bgra,
                (32, [0xff00_0000, 0xff00, 0xff], 0xff_0000) => Layout::Bgar,
                _ => return Err(unreadable("Unsupported BMP bitfields layout")),
            };
        }
        0..=2 => {}
        _ => return Err(unreadable(&format!("Unsupported BMP compression ({compression})"))),
    }
    let mut kind = Indexed::Palette;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    if small {
        if !(1..=65536).contains(&colors) {
            return Err(unreadable(&format!("Unsupported BMP Palette size ({colors})")));
        }
        let read = data.get(position..).map_or(&[][..], |rest| &rest[..(padding * colors as usize).min(rest.len())]);
        position += read.len();
        let entry = |i: usize| read.get(i * padding..i * padding + 3);
        let grey = if colors == 2 {
            entry(0) == Some(&[0, 0, 0]) && entry(1) == Some(&[255, 255, 255])
        } else {
            (0..colors as usize).all(|i| entry(i) == Some(&[i as u8; 3]))
        };
        kind = match (grey, colors) {
            (true, ..=2) => Indexed::Bilevel,
            (true, _) => Indexed::Grey,
            (false, _) => Indexed::Palette,
        };
        palette = (0..colors as usize).map(|i| entry(i).map_or([0, 0, 0], |b| [b[2], b[1], b[0]])).collect();
    }
    if offset == 0 {
        offset = position;
    }
    if width == 0 || height == 0 {
        return Err(unknown());
    }
    size_checked(width, height)?;
    if kind == Indexed::Palette && colors > 256 {
        return Err(unreadable("invalid palette size"));
    }
    let tone = |i: u8| match kind {
        Indexed::Bilevel => {
            if i == 0 {
                0
            } else {
                255
            }
        }
        Indexed::Grey => i,
        Indexed::Palette => grey_of_rgb(&palette.get(usize::from(i)).copied().unwrap_or([0, 0, 0]))[0],
    };
    if compression == 1 || compression == 2 {
        if !small {
            return Err(unreadable("unknown raw mode for given image mode"));
        }
        let indices = rle_indices(data, offset, width, height, compression == 2);
        if indices.len() < width * height {
            return Err(unreadable("not enough image data"));
        }
        let mut rows: Vec<&[u8]> = indices.chunks(width).collect();
        if !top_down {
            rows.reverse();
        }
        let grey = rows.iter().flat_map(|r| r.iter().map(|&i| tone(i))).collect();
        return Ok(Decoded { width, height, grey, orientation: 1 });
    }
    let stride = (width * bits).div_ceil(32) * 4;
    let grey = if small {
        // Pillow reads a grey palette as one bit or eight bits a pixel, whatever the file's depth
        let per_pixel = match kind {
            Indexed::Bilevel => 1,
            Indexed::Grey => 8,
            Indexed::Palette => bits,
        };
        let rows = raw_rows(data, offset, ((width * per_pixel).div_ceil(8), stride), height, top_down)?;
        let mask = ((1_u16 << per_pixel) - 1) as u8;
        rows.iter()
            .flat_map(|r| {
                (0..width).map(move |x| {
                    let bit = x * per_pixel;
                    (r[bit / 8] >> (8 - per_pixel - bit % 8)) & mask
                })
            })
            .map(tone)
            .collect()
    } else {
        let size = bits / 8;
        let rows = raw_rows(data, offset, (width * size, stride), height, top_down)?;
        let rgba: Vec<u8> = rows.iter().flat_map(|r| r.chunks_exact(size).flat_map(|p| layout.rgba(p))).collect();
        if layout.has_alpha() {
            grey_of_rgba_on_white(&rgba)
        } else {
            grey_of_rgb(&rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect::<Vec<_>>())
        }
    };
    Ok(Decoded { width, height, grey, orientation: 1 })
}

/// TIFF, its first page: grey (black or white as nought) of 1 to 16 bits, with or without transparency, RGB, RGBA,
/// palette, CMYK.
pub(crate) fn tiff(data: &[u8]) -> Result<Decoded, PhotoError> {
    use tiff::ColorType;
    use tiff::decoder::{Decoder, DecodingResult};
    use tiff::tags::Tag;
    let fail = |e: tiff::TiffError| unreadable(&e.to_string());
    let not_ported =
        |what: String| PhotoError::new(Some("not_ported"), format!("TIFF photos of {what} are not opened by this version yet"));
    let mut decoder = Decoder::new(Cursor::new(data)).map_err(fail)?;
    let (w, h) = decoder.dimensions().map_err(fail)?;
    let (width, height) = (w as usize, h as usize);
    size_checked(width, height)?;
    let orientation = decoder.get_tag_u32(Tag::Orientation).map_or(1, |v| v as u16);
    // a sample a byte, whatever its depth: the crate packs those of fewer than 8 bits
    let samples = |bits: u8, v: Vec<u8>| if bits < 8 { unpacked(&v, bits, width, height) } else { v };
    if decoder.get_tag_u32(Tag::PhotometricInterpretation).ok() == Some(3) {
        // the crate does not read palettes: the indices are read as grey, then looked up as Pillow does
        let map = decoder.get_tag_u16_vec(Tag::ColorMap).map_err(fail)?;
        let mut grey_file = data.to_vec();
        photometric_as_grey(&mut grey_file).ok_or_else(|| unreadable("a TIFF without a photometric tag"))?;
        let mut decoder = Decoder::new(Cursor::new(&grey_file)).map_err(fail)?;
        let colour = decoder.colortype().map_err(fail)?;
        let (ColorType::Gray(bits @ (1 | 2 | 4 | 8)), DecodingResult::U8(index)) = (colour, decoder.read_image().map_err(fail)?)
        else {
            return Err(not_ported(format!("a palette and {colour:?}")));
        };
        let n = map.len() / 3;
        let palette: Vec<u8> = (0..n).flat_map(|i| [map[i], map[n + i], map[2 * n + i]].map(|c| (c >> 8) as u8)).collect();
        let grey = samples(bits, index).iter().map(|&i| grey_of_rgb(&rgb_entry(&palette, usize::from(i)))[0]).collect();
        return Ok(Decoded { width, height, grey, orientation });
    }
    let colour = decoder.colortype().map_err(fail)?;
    // 1 and 2: how opaque the pixel is, with and without its tone already lessened by it
    let extra = decoder.get_tag_u16_vec(Tag::ExtraSamples).ok().and_then(|kinds| kinds.first().copied()).unwrap_or(0);
    let grey = match (colour, decoder.read_image().map_err(fail)?) {
        // the crate has already turned the tones over where white is nought
        (ColorType::Gray(bits @ (1 | 2 | 4 | 8)), DecodingResult::U8(v)) => {
            let scale = (255 / ((1_u16 << bits) - 1)) as u8;
            samples(bits, v).iter().map(|&p| p * scale).collect()
        }
        (ColorType::Gray(16), DecodingResult::U16(v)) => {
            v.iter().map(|&p| ((f64::from(p) / 65535.0).clamp(0.0, 1.0) * 255.0).round_ties_even() as u8).collect()
        }
        (ColorType::GrayA(8) | ColorType::Multiband { bit_depth: 8, num_samples: 2 }, DecodingResult::U8(v)) => {
            let pixels = v.as_chunks::<2>().0.iter();
            match extra {
                1 => pixels.map(|&[tone, opaque]| tone.saturating_add(255 - opaque)).collect(),
                2 => grey_of_rgba_on_white(&pixels.flat_map(|&[tone, opaque]| [tone, tone, tone, opaque]).collect::<Vec<_>>()),
                _ => pixels.map(|&[tone, _]| tone).collect(),
            }
        }
        (ColorType::RGB(8), DecodingResult::U8(v)) => grey_of_rgb(&v),
        (ColorType::RGBA(8), DecodingResult::U8(v)) => grey_of_rgba_on_white(&v),
        (ColorType::CMYK(8), DecodingResult::U8(v)) => grey_of_cmyk(&v),
        (other, _) => return Err(not_ported(format!("{other:?}"))),
    };
    Ok(Decoded { width, height, grey, orientation })
}

/// Sets the photometric interpretation of the first page to 1 (black is nought), in place.
fn photometric_as_grey(file: &mut [u8]) -> Option<()> {
    let big = file.get(..2)? == b"MM";
    let u16_at = |f: &[u8], k: usize| {
        f.get(k..k + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) })
    };
    let ifd = file
        .get(4..8)
        .map(|b| if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) })?
        as usize;
    let count = usize::from(u16_at(file, ifd)?);
    for n in 0..count {
        let entry = ifd + 2 + 12 * n;
        if u16_at(file, entry)? == 262 {
            let one = if big { [0, 1] } else { [1, 0] };
            file.get_mut(entry + 8..entry + 10)?.copy_from_slice(&one);
            return Some(());
        }
    }
    None
}

/// WebP: RGB, or RGBA laid on white paper.
pub(crate) fn webp(data: &[u8]) -> Result<Decoded, PhotoError> {
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(data)).map_err(|e| unreadable(&e.to_string()))?;
    let (w, h) = decoder.dimensions();
    size_checked(w as usize, h as usize)?;
    let orientation = decoder.exif_metadata().ok().flatten().map_or(1, |exif| orientation(&exif));
    let alpha = decoder.has_alpha();
    let mut buf = vec![0; decoder.output_buffer_size().ok_or_else(|| unreadable("too large"))?];
    decoder.read_image(&mut buf).map_err(|e| unreadable(&e.to_string()))?;
    let grey = if alpha { grey_of_rgba_on_white(&buf) } else { grey_of_rgb(&buf) };
    Ok(Decoded { width: w as usize, height: h as usize, grey, orientation })
}

/// The EXIF block of a JPEG (APP1, "Exif"), if it has one.
fn jpeg_exif(data: &[u8]) -> Option<&[u8]> {
    let mut k = 2;
    while k + 4 <= data.len() && data[k] == 0xff {
        let marker = data[k + 1];
        if marker == 0xd9 || marker == 0xda {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([data[k + 2], data[k + 3]]));
        let body = data.get(k + 4..k + 2 + length)?;
        if marker == 0xe1 && body.starts_with(b"Exif\0\0") {
            return Some(body);
        }
        k += 2 + length;
    }
    None
}

/// The JPEG without the stray bytes between its marks, and whether it is all there: its end follows its last scan.
struct Tidied {
    data: Vec<u8>,
    whole: bool,
}

/// Some cameras and scanners leave a few bytes too many between the marks. libjpeg only warns of them, but the crate
/// takes a warning for a failure.
fn tidied(data: &[u8]) -> Tidied {
    let last = |mark: [u8; 2]| data.windows(2).rposition(|w| w == mark);
    let whole = last([0xff, 0xd9]) > last([0xff, 0xda]);
    let mut out = data.get(..2).unwrap_or(data).to_vec();
    let mut k = 2;
    while let Some(rest) = data.get(k..) {
        // a mark: 0xff, as many more of them as there are, and what it is
        let Some(at) = rest.windows(2).position(|w| w[0] == 0xff && !matches!(w[1], 0 | 0xff)) else { break };
        k += at;
        let Some(&[_, kind, high, low]) = data.get(k..k + 4) else { break };
        if kind == 0xda {
            break;
        }
        let end = (k + 2 + usize::from(u16::from_be_bytes([high, low]))).min(data.len());
        out.extend_from_slice(&data[k..end]);
        k = end;
    }
    out.extend_from_slice(data.get(k..).unwrap_or_default());
    Tidied { data: out, whole }
}

/// What libjpeg only warns of, and Pillow draws: the picture is all there, with at most a flaw in it. A picture cut
/// short is none of these, whatever the words.
fn is_flaw(e: &turbojpeg::Error, whole: bool) -> bool {
    let turbojpeg::Error::TurboJpegError(words) = e else { return false };
    const FLAWS: [&str; 5] = [
        "Corrupt JPEG data",
        "Inconsistent progression sequence",
        "Invalid SOS parameters for sequential JPEG",
        "Unknown Adobe color transform",
        "Warning: unknown JFIF revision",
    ];
    whole && FLAWS.iter().any(|flaw| words.starts_with(flaw))
}

/// Pillow's "CMYK;I": the inks inverted, as Adobe writes them.
fn grey_of_adobe_cmyk(raw: &[u8]) -> Vec<u8> {
    grey_of_cmyk(&raw.iter().map(|&ink| 255 - ink).collect::<Vec<_>>())
}

/// CMYK made RGB by Pillow's `cmyk2rgb`, then grey.
fn grey_of_cmyk(raw: &[u8]) -> Vec<u8> {
    let muldiv255 = |a: u32, b: u32| {
        let t = a * b + 128;
        ((t >> 8) + t) >> 8
    };
    let rgb: Vec<u8> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|ink| {
            let [c, m, y, k] = ink.map(u32::from);
            let paper = 255 - k;
            [c, m, y].map(|v| paper.saturating_sub(muldiv255(v, paper)) as u8)
        })
        .collect();
    grey_of_rgb(&rgb)
}

/// JPEG by libjpeg-turbo, as Pillow decodes it (slow exact DCT, fancy upsampling): grey, RGB, or CMYK and YCCK as
/// Adobe's inverted inks, made grey; turned as its EXIF says.
pub(crate) fn jpeg(data: &[u8]) -> Result<Decoded, PhotoError> {
    use turbojpeg::{Colorspace, PixelFormat};
    let mut decompressor = turbojpeg::Decompressor::new().map_err(|e| unreadable(&e.to_string()))?;
    let tidy = tidied(data);
    let data = tidy.data.as_slice();
    let header = decompressor.read_header(data).map_err(|e| unreadable(&e.to_string()))?;
    let (width, height) = (header.width, header.height);
    let format = match header.colorspace {
        Colorspace::Gray => PixelFormat::GRAY,
        Colorspace::CMYK | Colorspace::YCCK => PixelFormat::CMYK,
        _ => PixelFormat::RGB,
    };
    size_checked(width, height)?;
    let mut image = turbojpeg::Image {
        pixels: vec![0_u8; width * height * format.size()],
        width,
        pitch: width * format.size(),
        height,
        format,
    };
    // a flaw is told of once the whole picture is there
    decompressor
        .decompress(data, image.as_deref_mut())
        .or_else(|e| if is_flaw(&e, tidy.whole) { Ok(()) } else { Err(unreadable(&e.to_string())) })?;
    let grey = match format {
        PixelFormat::GRAY => image.pixels,
        PixelFormat::CMYK => grey_of_adobe_cmyk(&image.pixels),
        _ => grey_of_rgb(&image.pixels),
    };
    let orientation = jpeg_exif(data).map_or(1, orientation);
    Ok(Decoded { width, height, grey, orientation })
}

#[cfg(test)]
mod tests {
    use crate::open::open_photo;

    /// Tones that differ everywhere, so that a turned or shifted picture is noticed.
    fn tones(width: usize, height: usize) -> Vec<u8> {
        (0..width * height).map(|i| (i % width * 5 + i / width * 9) as u8).collect()
    }

    /// A TIFF of one strip, by hand; `palette` makes it one of indices.
    fn tiff_of(
        bits: usize,
        photometric: u16,
        (width, height): (usize, usize),
        pixels: &[u8],
        palette: Option<&[u16]>,
    ) -> Vec<u8> {
        let mut rows = Vec::new();
        for row in pixels.chunks(width) {
            let mut packed = vec![0_u8; (width * bits).div_ceil(8)];
            for (x, &p) in row.iter().enumerate() {
                packed[x * bits / 8] |= p << (8 - bits - x * bits % 8);
            }
            rows.extend(packed);
        }
        rows.resize(rows.len().next_multiple_of(2), 0);
        let mut entries: Vec<(u16, u16, u32, u32)> = vec![
            (256, 3, 1, width as u32),
            (257, 3, 1, height as u32),
            (258, 3, 1, bits as u32),
            (259, 3, 1, 1),
            (262, 3, 1, u32::from(photometric)),
            (273, 4, 1, 8),
            (277, 3, 1, 1),
            (278, 3, 1, height as u32),
            (279, 4, 1, rows.len() as u32),
        ];
        if let Some(map) = palette {
            entries.push((320, 3, map.len() as u32, 8 + rows.len() as u32));
            rows.extend(map.iter().flat_map(|v| v.to_le_bytes()));
        }
        let mut file = b"II*\0".to_vec();
        file.extend((8 + rows.len() as u32).to_le_bytes());
        file.extend(rows);
        file.extend((entries.len() as u16).to_le_bytes());
        for (tag, kind, count, value) in entries {
            file.extend([tag.to_le_bytes(), kind.to_le_bytes()].concat());
            file.extend([count.to_le_bytes(), value.to_le_bytes()].concat());
        }
        file.extend([0; 4]);
        file
    }

    #[test]
    fn tiffs_of_few_bits_are_read_whichever_end_is_black() {
        for bits in [1, 2, 4, 8] {
            let last = ((1_u16 << bits) - 1) as u8;
            let pixels: Vec<u8> = tones(13, 7).iter().map(|t| t & last).collect();
            let light: Vec<u8> = pixels.iter().map(|p| p * (255 / last)).collect();
            let read = open_photo(&tiff_of(bits, 1, (13, 7), &pixels, None)).expect("black is nought");
            assert_eq!((read.width(), read.height(), read.pixels()), (13, 7, light.as_slice()), "{bits} bits");
            let read = open_photo(&tiff_of(bits, 0, (13, 7), &pixels, None)).expect("white is nought");
            assert_eq!(read.pixels(), light.iter().map(|t| 255 - t).collect::<Vec<_>>(), "{bits} bits, no negative");
            // a palette from white to black, all three colours alike
            let one: Vec<u16> = (0..=u16::from(last)).map(|i| (255 - i * u16::from(255 / last)) << 8).collect();
            let read = open_photo(&tiff_of(bits, 3, (13, 7), &pixels, Some(&one.repeat(3)))).expect("a palette");
            assert_eq!(read.pixels(), light.iter().map(|t| 255 - t).collect::<Vec<_>>(), "{bits} bits of a palette");
        }
    }

    fn jpeg_of(width: usize, height: usize) -> Vec<u8> {
        let pixels = tones(width, height);
        let image =
            turbojpeg::Image { pixels: pixels.as_slice(), width, pitch: width, height, format: turbojpeg::PixelFormat::GRAY };
        turbojpeg::compress(image, 90, turbojpeg::Subsamp::Gray).expect("a JPEG").to_vec()
    }

    #[test]
    fn a_jpeg_with_stray_bytes_is_read_and_one_cut_short_is_not() {
        let whole = jpeg_of(40, 24);
        let expected = open_photo(&whole).expect("a photo");
        let scan = whole.windows(2).rposition(|w| w == [0xff, 0xda]).expect("a scan");
        for (at, stray) in [(whole.len() - 2, &[0x55, 0x12][..]), (scan, &[0, 0x11, 0x22]), (scan, &[0xff, 0xff]), (20, &[7])] {
            let mut file = whole.clone();
            file.splice(at..at, stray.iter().copied());
            let read = open_photo(&file).unwrap_or_else(|e| panic!("{stray:?} at {at}: {}", e.message));
            assert_eq!(read.pixels(), expected.pixels(), "{stray:?} at {at}");
        }
        for cut in [whole.len() - 2, usize::midpoint(scan, whole.len()), scan, 100, 3] {
            assert!(open_photo(&whole[..cut]).is_err(), "cut at {cut} of {}", whole.len());
        }
    }

    #[test]
    fn a_webp_is_turned_as_its_exif_says() {
        let pixels: Vec<u8> = tones(6, 4).iter().flat_map(|&t| [t, t, t]).collect();
        let file = |orientation: u8| {
            let exif = [&b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0"[..], &[orientation, 0, 0, 0, 0, 0, 0]].concat();
            let mut out = Vec::new();
            let mut encoder = image_webp::WebPEncoder::new(&mut out);
            encoder.set_exif_metadata(exif);
            encoder.encode(&pixels, 6, 4, image_webp::ColorType::Rgb8).expect("a WebP");
            out
        };
        let (straight, turned) = (open_photo(&file(1)).expect("a photo"), open_photo(&file(6)).expect("a photo"));
        assert_eq!((straight.width(), straight.height()), (6, 4));
        assert_eq!((turned.width(), turned.height()), (4, 6));
        assert_eq!(turned.pixels()[3], straight.pixels()[0], "its first corner is now at the right");
    }

    #[test]
    fn a_png_with_a_wrong_checksum_is_read() {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, 9, 5);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.write_header().and_then(|mut w| w.write_image_data(&tones(9, 5))).expect("a PNG");
        let end = file.windows(4).position(|w| w == b"IEND").expect("an end") - 4;
        file[end - 1] ^= 1;
        assert_eq!(open_photo(&file).expect("a photo").pixels(), tones(9, 5));
    }

    #[test]
    fn a_small_gif_of_a_huge_screen_is_refused_before_it_is_drawn() {
        for side in [20_000_u16, u16::MAX] {
            let mut file = b"GIF89a".to_vec();
            file.extend([side.to_le_bytes(), side.to_le_bytes()].concat());
            file.extend(*b"\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;");
            assert!(open_photo(&file).is_err(), "{side}");
        }
    }
}
