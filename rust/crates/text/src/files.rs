//! Bytes of a file as text, as the Python version decodes them.

/// The upper half of Windows-1251; U+FFFD where it has no character.
const CP1251: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{fffd}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя";

/// UTF-8 (with or without BOM), UTF-16 with BOM, else Windows-1251: `decode_text`.
pub fn decode_text(data: &[u8]) -> String {
    let big = data.starts_with(b"\xFE\xFF");
    if big || data.starts_with(b"\xFF\xFE") {
        let body = &data[2..];
        let units: Vec<u16> = body
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| if big { u16::from_be_bytes(pair) } else { u16::from_le_bytes(pair) })
            .collect();
        let mut text = String::from_utf16_lossy(&units);
        if body.len() % 2 == 1 {
            // a high surrogate cut off with the last byte is one bad piece, as Python counts it
            if !units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
                text.push('\u{fffd}');
            }
        }
        return text;
    }
    let body = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    match std::str::from_utf8(body) {
        Ok(text) => text.to_owned(),
        Err(_) => data
            .iter()
            .map(|&b| if b < 0x80 { char::from(b) } else { CP1251.chars().nth(usize::from(b - 0x80)).unwrap_or('\u{fffd}') })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_decoded_as_python_decodes_them() {
        assert_eq!(decode_text("ёлка".as_bytes()), "ёлка");
        assert_eq!(decode_text(b"\xEF\xBB\xBFa"), "a");
        assert_eq!(decode_text(b"\xFF\xFEa\x00\x16\x04"), "aЖ");
        assert_eq!(decode_text(b"\xFE\xFF\x00a\x04"), "a\u{fffd}");
        assert_eq!(decode_text(b"\xB8\xEB\xEA\xE0\x98"), "ёлка\u{fffd}");
        assert_eq!(CP1251.chars().count(), 128);
    }
}
