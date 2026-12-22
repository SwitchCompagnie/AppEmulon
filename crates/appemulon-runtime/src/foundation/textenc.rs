const MAC_ROMAN_HIGH: [u16; 128] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1, 0x00E0, 0x00E2, 0x00E4, 0x00E3, 0x00E5, 0x00E7, 0x00E9, 0x00E8, 0x00EA, 0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF,
    0x00F1, 0x00F3, 0x00F2, 0x00F4, 0x00F6, 0x00F5, 0x00FA, 0x00F9, 0x00FB, 0x00FC, 0x2020, 0x00B0, 0x00A2, 0x00A3, 0x00A7, 0x2022, 0x00B6, 0x00DF, 0x00AE, 0x00A9, 0x2122, 0x00B4,
    0x00A8, 0x2260, 0x00C6, 0x00D8, 0x221E, 0x00B1, 0x2264, 0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211, 0x220F, 0x03C0, 0x222B, 0x00AA, 0x00BA, 0x03A9, 0x00E6, 0x00F8, 0x00BF, 0x00A1,
    0x00AC, 0x221A, 0x0192, 0x2248, 0x2206, 0x00AB, 0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201C, 0x201D, 0x2018, 0x2019, 0x00F7, 0x25CA,
    0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02, 0x2021, 0x00B7, 0x201A, 0x201E, 0x2030, 0x00C2, 0x00CA, 0x00C1, 0x00CB, 0x00C8, 0x00CD, 0x00CE, 0x00CF, 0x00CC,
    0x00D3, 0x00D4, 0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6, 0x02DC, 0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD, 0x02DB, 0x02C7,
];

const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
    0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
];

pub fn decode_cp1252(b: u8) -> char {
    if (0x80..0xA0).contains(&b) {
        char::from_u32(CP1252_HIGH[(b - 0x80) as usize] as u32).unwrap_or('?')
    } else {
        b as char
    }
}

pub fn encode_cp1252(c: char) -> Option<u8> {
    let u = c as u32;
    if u < 0x80 || (0xA0..0x100).contains(&u) {
        return Some(u as u8);
    }
    CP1252_HIGH.iter().position(|x| *x as u32 == u).map(|i| 0x80 + i as u8)
}

pub const UTF32: u32 = 0x8C00_0100;
pub const UTF32_BE: u32 = 0x9800_0100;
pub const UTF32_LE: u32 = 0x9C00_0100;

pub fn is_utf32(enc: u32) -> bool {
    matches!(enc, UTF32 | UTF32_BE | UTF32_LE)
}

pub fn encode_utf32(s: &str, enc: u32) -> Vec<u8> {
    let bom = if enc == UTF32 { Some(0xFEFF) } else { None };
    bom.into_iter()
        .chain(s.chars().map(u32::from))
        .flat_map(|c| if enc == UTF32_BE { c.to_be_bytes() } else { c.to_le_bytes() })
        .collect()
}

pub fn decode_utf32(bytes: &[u8], enc: u32) -> Option<String> {
    let (be, body) = match enc {
        UTF32 if bytes.starts_with(&[0, 0, 0xFE, 0xFF]) => (true, &bytes[4..]),
        UTF32 if bytes.starts_with(&[0xFF, 0xFE, 0, 0]) => (false, &bytes[4..]),
        _ => (enc == UTF32_BE, bytes),
    };
    body.as_chunks::<4>()
        .0
        .iter()
        .map(|c| char::from_u32(if be { u32::from_be_bytes(*c) } else { u32::from_le_bytes(*c) }))
        .collect()
}

pub fn encode_bytes(s: &str, enc: u32) -> Option<Vec<u8>> {
    match enc {
        e if is_utf32(e) => Some(encode_utf32(s, e)),
        4 => Some(s.as_bytes().to_vec()),
        1 => s.is_ascii().then(|| s.as_bytes().to_vec()),
        5 => s.chars().map(|c| u8::try_from(c as u32).ok()).collect(),
        12 => s.chars().map(encode_cp1252).collect(),
        30 => s.chars().map(encode_mac_roman).collect(),
        10 => Some([0xFF, 0xFE].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect()),
        0x9400_0100 => Some(s.encode_utf16().flat_map(u16::to_le_bytes).collect()),
        0x9000_0100 => Some(s.encode_utf16().flat_map(u16::to_be_bytes).collect()),
        _ => None,
    }
}

pub fn decode_bytes(bytes: &[u8], enc: u32) -> Option<String> {
    match enc {
        e if is_utf32(e) => decode_utf32(bytes, e),
        4 => String::from_utf8(bytes.to_vec()).ok(),
        1 => bytes.iter().all(|b| *b < 0x80).then(|| bytes.iter().map(|b| *b as char).collect()),
        5 => Some(bytes.iter().map(|b| *b as char).collect()),
        12 => Some(bytes.iter().map(|b| decode_cp1252(*b)).collect()),
        30 => Some(bytes.iter().map(|b| if *b < 0x80 { *b as char } else { char::from_u32(MAC_ROMAN_HIGH[(*b - 0x80) as usize] as u32).unwrap_or('?') }).collect()),
        10 | 0x9400_0100 | 0x9000_0100 => {
            let be = enc == 0x9000_0100 || (enc == 10 && bytes.starts_with(&[0xFE, 0xFF]));
            let body = if enc == 10 && (bytes.starts_with(&[0xFE, 0xFF]) || bytes.starts_with(&[0xFF, 0xFE])) { &bytes[2..] } else { bytes };
            let units: Vec<u16> = body.as_chunks::<2>().0.iter().map(|c| if be { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) }).collect();
            String::from_utf16(&units).ok()
        }
        _ => None,
    }
}

pub fn encode_mac_roman(c: char) -> Option<u8> {
    if (c as u32) < 0x80 {
        return Some(c as u8);
    }
    MAC_ROMAN_HIGH.iter().position(|x| *x as u32 == c as u32).map(|i| 0x80 + i as u8)
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_latin_round_trips_its_high_range() {
        let text = "\u{20AC} caf\u{E9} \u{201C}q\u{201D}";
        let bytes = super::encode_bytes(text, 12).unwrap();
        assert_eq!(bytes[0], 0x80);
        assert_eq!(super::decode_bytes(&bytes, 12).as_deref(), Some(text));
        assert!(super::encode_bytes("\u{20AC}", 5).is_none());
        assert!(super::encode_bytes("\u{E9}", 1).is_none());
        assert_eq!(super::decode_bytes(&super::encode_bytes("\u{E9}t\u{E9}", 10).unwrap(), 10).as_deref(), Some("\u{E9}t\u{E9}"));
    }

    #[test]
    fn utf32_reads_both_byte_orders_and_its_byte_order_mark() {
        let text = "Ok \u{1F600}";
        for enc in [super::UTF32, super::UTF32_BE, super::UTF32_LE] {
            let bytes = super::encode_bytes(text, enc).unwrap();
            assert_eq!(super::decode_bytes(&bytes, enc).as_deref(), Some(text));
        }
        let le = super::encode_bytes("Hi", super::UTF32_LE).unwrap();
        assert_eq!(le, [b'H', 0, 0, 0, b'i', 0, 0, 0]);
        let be_marked = [0, 0, 0xFE, 0xFF, 0, 0, 0, b'A'];
        assert_eq!(super::decode_bytes(&be_marked, super::UTF32).as_deref(), Some("A"));
        assert_eq!(super::decode_bytes(&[0, 0, 0x11, 0], super::UTF32_LE), None);
    }
}
