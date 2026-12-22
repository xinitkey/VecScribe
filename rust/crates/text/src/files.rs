//! Bytes of a file as text, as the Python version decodes them.

/// The upper half of Windows-1251; U+FFFD where it has no character.
const CP1251: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{fffd}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя";

/// The upper halves of the other code pages that Russian and Western programs name in a file.
const CP1252: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}Ž\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}žŸ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const KOI8_R: &str = "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷═║╒ё╓╔╕╖╗╘╙╚╛╜╝╞╟╠╡Ё╢╣╤╥╦╧╨╩╪╫╬©юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ";
const CP866: &str = "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■\u{a0}";

/// The characters of a file in the code page it names, of one byte each: Latin-1, Windows-1251 and -1252, KOI8-R,
/// CP866. None for a page that is not known here, and for UTF-8, which is not of one byte.
pub fn decode_page(data: &[u8], page: &str) -> Option<String> {
    let high = match page.to_ascii_lowercase().as_str() {
        "iso-8859-1" | "iso_8859-1" | "latin-1" | "latin1" => return Some(data.iter().map(|&b| char::from(b)).collect()),
        "windows-1251" | "cp1251" => CP1251,
        "windows-1252" | "cp1252" => CP1252,
        "koi8-r" | "koi8_r" => KOI8_R,
        "cp866" | "ibm866" | "866" => CP866,
        _ => return None,
    };
    let high: Vec<char> = high.chars().collect();
    Some(data.iter().map(|&b| if b < 0x80 { char::from(b) } else { high[usize::from(b - 0x80)] }).collect())
}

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
        Err(_) => decode_page(data, "windows-1251").unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_a_file_names_is_used() {
        for (page, bytes) in
            [("Windows-1251", b"\xCF\xF0\xE8\xB8\xEC"), ("koi8-r", b"\xF0\xD2\xC9\xA3\xCD"), ("CP866", b"\x8F\xE0\xA8\xF1\xAC")]
        {
            assert_eq!(decode_page(bytes, page).as_deref(), Some("Приём"), "{page}");
        }
        assert_eq!(decode_page(b"\x80 \xE9", "cp1252").as_deref(), Some("€ é"));
        assert_eq!(decode_page(b"\xE9", "ISO-8859-1").as_deref(), Some("é"));
        assert_eq!((decode_page(b"a", "utf-8"), decode_page(b"a", "big5")), (None, None));
        for page in [CP1251, CP1252, KOI8_R, CP866] {
            assert_eq!(page.chars().count(), 128);
        }
    }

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
