use crate::abi::VaList;
use crate::foundation::string::get_or_constant;
use crate::foundation::string::new_mutable_string;
use crate::foundation::string::new_string;
use crate::foundation::string::to_rust;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn string_append(m: &mut Machine) {
    let (s, add): (Id, Id) = m.args();
    msg(m, s, "appendString:", &[add]);
}

fn string_append_cstring(m: &mut Machine) {
    let (s, p, enc): (Id, GuestPtr, u32) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    let ns = super::cfstring::ns_encoding_of_cf(enc);
    let Some(text) = crate::foundation::string::decode_bytes(&bytes, ns) else {
        m.crash(&format!("CFStringAppendCString with CF encoding {enc:#x} is not implemented"));
    };
    let add = crate::foundation::string::new_autoreleased(m, &text);
    msg(m, s, "appendString:", &[add]);
}

fn string_append_format(m: &mut Machine) {
    let (s, _opts, fmt, mut va): (Id, Id, Id, VaList) = m.args();
    let text = crate::foundation::string::format_objc(m, fmt, &mut va);
    let add = new_string(m, &text);
    msg(m, s, "appendString:", &[add]);
    objc::release(m, add);
}

fn string_create_with_format(m: &mut Machine) {
    let (_alloc, _opts, fmt, mut va): (GuestPtr, Id, Id, VaList) = m.args();
    let text = crate::foundation::string::format_objc(m, fmt, &mut va);
    let r = new_string(m, &text);
    m.ret_u32(r);
}

fn string_compare(m: &mut Machine) {
    let (a, b, opts): (Id, Id, u32) = m.args();
    let r = msg(m, a, "compare:options:", &[b, opts]);
    m.ret_u32(r);
}

fn string_get_int_value(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = msg(m, s, "intValue", &[]);
    m.ret_u32(r);
}

fn string_get_character_at_index(m: &mut Machine) {
    let (s, idx): (Id, u32) = m.args();
    let r = msg(m, s, "characterAtIndex:", &[idx]);
    m.ret_u32(r & 0xffff);
}

fn string_compare_with_options(m: &mut Machine) {
    let (a, b, loc, len, opts): (Id, Id, u32, u32, u32) = m.args();
    let r = msg(m, a, "compare:options:range:", &[b, opts, loc, len]);
    m.ret_u32(r);
}

fn string_find(m: &mut Machine) {
    let (dest, s, find, opts): (GuestPtr, Id, Id, u32) = m.args();
    let sel = objc::sel(m, "rangeOfString:options:");
    objc::msg_send_stret(m, dest, s, sel, &[find, opts]);
    if m.mem().read_u32(dest) == i32::MAX as u32 {
        m.mem_mut().write_u32(dest, (-1i32) as u32);
        m.mem_mut().write_u32(dest + 4, 0);
    }
}

fn string_find_with_options(m: &mut Machine) {
    let (s, find, loc, len, opts, result): (Id, Id, u32, u32, u32, GuestPtr) = m.args();
    let found = m.heap.alloc(8);
    let sel = objc::sel(m, "rangeOfString:options:range:");
    objc::msg_send_stret(m, found, s, sel, &[find, opts, loc, len]);
    let at = m.mem().read_u32(found);
    let n = m.mem().read_u32(found + 4);
    m.heap.free(found);
    let hit = at != i32::MAX as u32;
    if hit && result != 0 {
        m.mem_mut().write_u32(result, at);
        m.mem_mut().write_u32(result + 4, n);
    }
    m.ret_bool(hit);
}

fn string_find_and_replace(m: &mut Machine) {
    let (s, find, replacement, loc, len, opts): (Id, Id, Id, u32, u32, u32) = m.args();
    let r = msg(m, s, "replaceOccurrencesOfString:withString:options:range:", &[find, replacement, opts, loc, len]);
    m.ret_u32(r);
}

fn string_create_array_by_separating(m: &mut Machine) {
    let (_alloc, s, sep): (GuestPtr, Id, Id) = m.args();
    let a = msg(m, s, "componentsSeparatedByString:", &[sep]);
    let r = objc::retain(m, a);
    m.ret_u32(r);
}

fn string_create_copy(m: &mut Machine) {
    let (_alloc, s): (GuestPtr, Id) = m.args();
    let r = msg(m, s, "copy", &[]);
    m.ret_u32(r);
}

fn string_create_mutable_copy(m: &mut Machine) {
    let (_alloc, _max, s): (GuestPtr, i32, Id) = m.args();
    let text = if s == NIL { String::new() } else { to_rust(m, s) };
    let r = new_mutable_string(m, &text);
    m.ret_u32(r);
}

fn string_create_with_substring(m: &mut Machine) {
    let (_alloc, s, loc, len): (GuestPtr, Id, u32, u32) = m.args();
    let sub = msg(m, s, "substringWithRange:", &[loc, len]);
    let r = objc::retain(m, sub);
    m.ret_u32(r);
}

fn encode(s: &str, enc: u32) -> Option<Vec<u8>> {
    match enc {
        0x0800_0100 => Some(s.as_bytes().to_vec()),
        0x0600 | 0x0000_0001 => s.chars().map(|c| if (c as u32) < 0x80 { Some(c as u8) } else { None }).collect(),
        0 | 0x0201 | 0x0500 => s.chars().map(|c| if (c as u32) < 0x100 { Some(c as u8) } else { None }).collect(),
        _ => None,
    }
}

fn string_get_cstring(m: &mut Machine) {
    let (s, buf, size, enc): (Id, GuestPtr, i32, u32) = m.args();
    let text = to_rust(m, s);
    let Some(bytes) = encode(&text, enc) else {
        m.ret_bool(false);
        return;
    };
    if size <= 0 || bytes.len() + 1 > size as usize {
        m.ret_bool(false);
        return;
    }
    m.mem_mut().write_cstr(buf, &bytes);
    m.ret_bool(true);
}

fn string_get_cstring_ptr(m: &mut Machine) {
    let (s, enc): (Id, u32) = m.args();
    let text = to_rust(m, s);
    let ascii = text.is_ascii();
    let r = if ascii && matches!(enc, 0x0800_0100 | 0x0600 | 0 | 0x0201 | 0x0500) { msg(m, s, "UTF8String", &[]) } else { 0 };
    m.ret_u32(r);
}

fn string_max_size(m: &mut Machine) {
    let (len, enc): (i32, u32) = m.args();
    let per = match enc {
        0x0800_0100 => 3,
        0x0100 | 0x1000_0100 | 0x1400_0100 => 2,
        0x0c00_0100 | 0x1800_0100 | 0x1c00_0100 => 4,
        _ => 1,
    };
    m.ret_i32(len.saturating_mul(per));
}

fn string_has_prefix(m: &mut Machine) {
    let (s, p): (Id, Id) = m.args();
    let a = to_rust(m, s);
    let b = to_rust(m, p);
    m.ret_bool(a.starts_with(&b));
}

fn string_has_suffix(m: &mut Machine) {
    let (s, p): (Id, Id) = m.args();
    let a = to_rust(m, s);
    let b = to_rust(m, p);
    m.ret_bool(a.ends_with(&b));
}

fn string_create_with_format_and_arguments(m: &mut Machine) {
    let (_alloc, _opts, fmt, ap): (GuestPtr, Id, Id, GuestPtr) = m.args();
    let mut va = VaList::from_pointer(ap);
    let text = crate::foundation::string::format_objc(m, fmt, &mut va);
    let r = new_string(m, &text);
    m.ret_u32(r);
}

fn string_delete(m: &mut Machine) {
    let (s, loc, len): (Id, u32, u32) = m.args();
    msg(m, s, "deleteCharactersInRange:", &[loc, len]);
}

fn character_set_get_predefined(m: &mut Machine) {
    use crate::foundation::charset::CharSet;
    let (which,): (u32,) = m.args();
    if let Some(&o) = m.fw.foundation.predefined_charsets.get(&which) {
        m.ret_u32(o);
        return;
    }
    let set = match which {
        1 => CharSet::Explicit((0..0x20).chain(0x7f..0xa0).collect()),
        2 => CharSet::Whitespace,
        3 => CharSet::WhitespaceNewline,
        4 => CharSet::Decimal,
        5 => CharSet::Letters,
        6 => CharSet::Lowercase,
        7 => CharSet::Uppercase,
        10 => CharSet::Alphanumeric,
        11 => CharSet::Punctuation,
        14 => CharSet::Symbol,
        15 => CharSet::Newline,
        _ => m.crash(&format!("CFCharacterSetGetPredefined: unsupported predefined set {which}")),
    };
    let cls = objc::class_named(m, "NSCharacterSet");
    let o = objc::alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    m.objc.set_host(o, set);
    m.fw.foundation.predefined_charsets.insert(which, o);
    m.ret_u32(o);
}

fn character_set_is_character_member(m: &mut Machine) {
    let (set, c): (Id, u32) = m.args();
    let r = crate::foundation::charset::contains(m, set, c & 0xffff);
    m.ret_bool(r);
}

fn string_insert(m: &mut Machine) {
    let (s, idx, add): (Id, u32, Id) = m.args();
    msg(m, s, "insertString:atIndex:", &[add, idx]);
}

fn string_normalize(m: &mut Machine) {
    use unicode_normalization::UnicodeNormalization;
    let (s, form): (Id, u32) = m.args();
    let text = to_rust(m, s);
    let out: String = match form {
        0 => text.nfd().collect(),
        1 => text.nfkd().collect(),
        2 => text.nfc().collect(),
        3 => text.nfkc().collect(),
        _ => m.crash(&format!("CFStringNormalize: unknown normalization form {form}")),
    };
    let n = new_string(m, &out);
    msg(m, s, "setString:", &[n]);
    objc::release(m, n);
}

fn string_create_by_combining(m: &mut Machine) {
    let (_alloc, array, sep): (u32, Id, Id) = m.args();
    let r = msg(m, array, "componentsJoinedByString:", &[sep]);
    let r = objc::retain(m, r);
    m.ret_u32(r);
}

const WINDOWS_CODEPAGES: &[(u32, u32)] = &[
    (0x0000_0000, 10000),
    (0x0000_0600, 20127),
    (0x0000_0201, 28591),
    (0x0000_0202, 28592),
    (0x0000_0500, 1252),
    (0x0000_0501, 1250),
    (0x0000_0502, 1251),
    (0x0000_0503, 1253),
    (0x0000_0504, 1254),
    (0x0000_0505, 1255),
    (0x0000_0506, 1256),
    (0x0000_0507, 1257),
    (0x0000_0508, 1258),
    (0x0000_0A01, 932),
    (0x0000_0A03, 950),
    (0x0000_0422, 936),
    (0x0000_0632, 54936),
    (0x0000_0940, 51949),
    (0x0800_0100, 65001),
    (0x1400_0100, 1200),
    (0x1000_0100, 1201),
];

fn encoding_to_windows_codepage(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    let r = WINDOWS_CODEPAGES.iter().find(|(enc, _)| *enc == e).map(|(_, cp)| *cp).unwrap_or(u32::MAX);
    m.ret_u32(r);
}

fn windows_codepage_to_encoding(m: &mut Machine) {
    let (cp,): (u32,) = m.args();
    let r = WINDOWS_CODEPAGES.iter().find(|(_, c)| *c == cp).map(|(enc, _)| *enc).unwrap_or(u32::MAX);
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFStringConvertEncodingToWindowsCodepage", encoding_to_windows_codepage),
    ("_CFStringConvertWindowsCodepageToEncoding", windows_codepage_to_encoding),
    ("_CFStringCreateByCombiningStrings", string_create_by_combining),
    ("_CFStringAppend", string_append),
    ("_CFStringAppendCString", string_append_cstring),
    ("_CFStringAppendFormat", string_append_format),
    ("_CFStringCreateWithFormat", string_create_with_format),
    ("_CFStringCreateWithFormatAndArguments", string_create_with_format_and_arguments),
    ("_CFStringDelete", string_delete),
    ("_CFStringInsert", string_insert),
    ("_CFStringNormalize", string_normalize),
    ("_CFCharacterSetGetPredefined", character_set_get_predefined),
    ("_CFCharacterSetIsCharacterMember", character_set_is_character_member),
    ("_CFStringCompare", string_compare),
    ("_CFStringCompareWithOptions", string_compare_with_options),
    ("_CFStringCompareWithOptionsAndLocale", string_compare_with_options),
    ("_CFStringGetCharacterAtIndex", string_get_character_at_index),
    ("_CFStringGetIntValue", string_get_int_value),
    ("_CFStringFind", string_find),
    ("_CFStringFindWithOptions", string_find_with_options),
    ("_CFStringFindAndReplace", string_find_and_replace),
    ("_CFStringCreateArrayBySeparatingStrings", string_create_array_by_separating),
    ("_CFStringCreateCopy", string_create_copy),
    ("_CFStringCreateMutableCopy", string_create_mutable_copy),
    ("_CFStringCreateWithSubstring", string_create_with_substring),
    ("_CFStringGetCString", string_get_cstring),
    ("_CFStringGetCStringPtr", string_get_cstring_ptr),
    ("_CFStringGetMaximumSizeForEncoding", string_max_size),
    ("_CFStringHasPrefix", string_has_prefix),
    ("_CFStringHasSuffix", string_has_suffix),
    ("_CFStringConvertEncodingToNSStringEncoding", cf_to_ns),
    ("_CFStringConvertNSStringEncodingToEncoding", ns_to_cf),
    ("_CFStringConvertEncodingToIANACharSetName", cf_to_iana),
    ("_CFStringConvertIANACharSetNameToEncoding", iana_to_cf),
    ("_CFStringCreateWithCharacters", string_with_characters),
    ("___CFStringMakeConstantString", make_constant_string),
    ("_CFStringCreateWithBytesNoCopy", string_create_with_bytes_no_copy),
    ("_CFStringCreateMutableWithExternalCharactersNoCopy", string_create_mutable_external),
    ("_CFStringSetExternalCharactersNoCopy", string_set_external_chars),
    ("_CFStringCreateExternalRepresentation", string_create_external),
    ("_CFStringCreateFromExternalRepresentation", string_create_from_external),
    ("_CFStringCreateWithBytes", string_create_with_bytes),
    ("_CFStringCreateWithCStringNoCopy", string_create_cstring_no_copy),
    ("_CFStringGetBytes", string_get_bytes),
    ("_CFStringGetCharacters", string_get_characters),
    ("_CFStringGetCharactersPtr", string_get_characters_ptr),
    ("_CFStringGetFastestEncoding", string_get_fastest_encoding),
    ("_CFStringGetSystemEncoding", get_system_encoding),
    ("_CFStringLowercase", string_lowercase),
    ("_CFStringUppercase", string_uppercase),
    ("_CFStringTrimWhitespace", string_trim_whitespace),
];

const ENCODINGS: &[(u32, u32, &str)] = &[
    (4, 0x0800_0100, "utf-8"),
    (1, 0x0600, "us-ascii"),
    (5, 0x0201, "iso-8859-1"),
    (30, 0, "macintosh"),
    (10, 0x0100, "utf-16"),
    (12, 0x0500, "windows-1252"),
    (7, 0x0BFF, "x-nonlossyascii"),
    (3, 0x0920, "euc-jp"),
    (8, 0x0A01, "shift_jis"),
    (9, 0x0202, "iso-8859-2"),
    (11, 0x0501, "windows-1250"),
    (13, 0x0503, "windows-1253"),
    (14, 0x0504, "windows-1254"),
    (15, 0x0502, "windows-1251"),
    (21, 0x0821, "iso-2022-jp"),
    (0x9000_0100, 0x1000_0100, "utf-16be"),
    (0x9400_0100, 0x1400_0100, "utf-16le"),
    (0x8c00_0100, 0x0c00_0100, "utf-32"),
    (0x9800_0100, 0x1800_0100, "utf-32be"),
    (0x9c00_0100, 0x1c00_0100, "utf-32le"),
];

pub fn ns_encoding_of_cf(e: u32) -> u32 {
    ENCODINGS.iter().find(|x| x.1 == e).map(|x| x.0).unwrap_or(0x8000_0000 | e)
}

fn cf_to_ns(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    m.ret_u32(ns_encoding_of_cf(e));
}

fn ns_to_cf(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    let r = ENCODINGS.iter().find(|x| x.0 == e).map(|x| x.1).unwrap_or(if e & 0x8000_0000 != 0 { e & 0x7fff_ffff } else { 0xffff_ffff });
    m.ret_u32(r);
}

fn cf_to_iana(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    let r = match ENCODINGS.iter().find(|x| x.1 == e) {
        Some(x) => get_or_constant(m, x.2),
        None => NIL,
    };
    m.ret_u32(r);
}

fn iana_to_cf(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let name = to_rust(m, s).to_ascii_lowercase();
    let alias = match name.as_str() {
        "utf8" => "utf-8",
        "ascii" => "us-ascii",
        "latin1" | "iso_8859-1" => "iso-8859-1",
        "sjis" | "x-sjis" => "shift_jis",
        "cp1252" => "windows-1252",
        other => other,
    };
    let r = ENCODINGS.iter().find(|x| x.2 == alias).map(|x| x.1).unwrap_or(0xffff_ffff);
    m.ret_u32(r);
}

fn string_with_characters(m: &mut Machine) {
    let (_alloc, chars, n): (GuestPtr, GuestPtr, i32) = m.args();
    let units: Vec<u16> = (0..n.max(0) as u32).map(|i| m.mem().read_u16(chars + i * 2)).collect();
    let s = String::from_utf16_lossy(&units);
    let r = new_string(m, &s);
    m.ret_u32(r);
}

fn make_constant_string(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let s = m.mem().cstr(p);
    let r = get_or_constant(m, &s);
    m.ret_u32(r);
}

const MAC_ROMAN_HIGH: [u16; 128] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1, 0x00E0, 0x00E2, 0x00E4, 0x00E3, 0x00E5, 0x00E7, 0x00E9, 0x00E8, 0x00EA, 0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF, 0x00F1, 0x00F3, 0x00F2, 0x00F4, 0x00F6, 0x00F5, 0x00FA, 0x00F9, 0x00FB, 0x00FC, 0x2020, 0x00B0, 0x00A2, 0x00A3, 0x00A7, 0x2022, 0x00B6, 0x00DF, 0x00AE, 0x00A9, 0x2122, 0x00B4, 0x00A8, 0x2260, 0x00C6, 0x00D8, 0x221E, 0x00B1, 0x2264, 0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211, 0x220F, 0x03C0, 0x222B, 0x00AA, 0x00BA, 0x03A9, 0x00E6, 0x00F8, 0x00BF, 0x00A1, 0x00AC, 0x221A, 0x0192, 0x2248, 0x2206, 0x00AB, 0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201C, 0x201D, 0x2018, 0x2019, 0x00F7, 0x25CA, 0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02, 0x2021, 0x00B7, 0x201A, 0x201E, 0x2030, 0x00C2, 0x00CA, 0x00C1, 0x00CB, 0x00C8, 0x00CD, 0x00CE, 0x00CF, 0x00CC, 0x00D3, 0x00D4, 0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6, 0x02DC, 0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD, 0x02DB, 0x02C7,
];

const ENC_MAC_ROMAN: u32 = 0;

const ENC_UNICODE: u32 = 0x0100;

const ENC_LATIN1: u32 = 0x0201;

const ENC_WIN_LATIN1: u32 = 0x0500;

const ENC_ASCII: u32 = 0x0600;

const ENC_UTF8: u32 = 0x0800_0100;

const ENC_UTF16BE: u32 = 0x1000_0100;

const ENC_UTF16LE: u32 = 0x1400_0100;

const ENC_UTF32: u32 = 0x0c00_0100;

const ENC_UTF32BE: u32 = 0x1800_0100;

const ENC_UTF32LE: u32 = 0x1c00_0100;

fn encode_char(c: char, enc: u32) -> Option<Vec<u8>> {
    let u = c as u32;
    match enc {
        ENC_UTF8 => Some(c.to_string().into_bytes()),
        ENC_ASCII => (u < 0x80).then(|| vec![u as u8]),
        ENC_LATIN1 | ENC_WIN_LATIN1 => (u < 0x100).then(|| vec![u as u8]),
        ENC_MAC_ROMAN => {
            if u < 0x80 {
                Some(vec![u as u8])
            } else {
                MAC_ROMAN_HIGH.iter().position(|x| *x as u32 == u).map(|i| vec![0x80 + i as u8])
            }
        }
        ENC_UNICODE | ENC_UTF16LE | ENC_UTF16BE => {
            let mut buf = [0u16; 2];
            let units = c.encode_utf16(&mut buf);
            Some(units.iter().flat_map(|w| if enc == ENC_UTF16BE { w.to_be_bytes() } else { w.to_le_bytes() }).collect())
        }
        ENC_UTF32 | ENC_UTF32LE => Some(u.to_le_bytes().to_vec()),
        ENC_UTF32BE => Some(u.to_be_bytes().to_vec()),
        _ => None,
    }
}

fn known_encoding(enc: u32) -> bool {
    matches!(enc, ENC_MAC_ROMAN | ENC_UNICODE | ENC_LATIN1 | ENC_WIN_LATIN1 | ENC_ASCII | ENC_UTF8 | ENC_UTF16BE | ENC_UTF16LE | ENC_UTF32 | ENC_UTF32BE | ENC_UTF32LE)
}

fn decode(bytes: &[u8], enc: u32, external: bool) -> Option<String> {
    match enc {
        ENC_UTF8 => {
            let b = if external && bytes.starts_with(&[0xef, 0xbb, 0xbf]) { &bytes[3..] } else { bytes };
            String::from_utf8(b.to_vec()).ok()
        }
        ENC_ASCII => bytes.iter().map(|b| (*b < 0x80).then_some(*b as char)).collect(),
        ENC_LATIN1 | ENC_WIN_LATIN1 => Some(bytes.iter().map(|b| *b as char).collect()),
        ENC_MAC_ROMAN => bytes.iter().map(|b| if *b < 0x80 { Some(*b as char) } else { char::from_u32(MAC_ROMAN_HIGH[(*b - 0x80) as usize] as u32) }).collect(),
        ENC_UNICODE | ENC_UTF16LE | ENC_UTF16BE => {
            let mut big = enc == ENC_UTF16BE;
            let mut b = bytes;
            if enc == ENC_UNICODE && b.len() >= 2 {
                if b[0] == 0xfe && b[1] == 0xff {
                    big = true;
                    b = &b[2..];
                } else if b[0] == 0xff && b[1] == 0xfe {
                    b = &b[2..];
                }
            }
            if !b.len().is_multiple_of(2) {
                return None;
            }
            let units: Vec<u16> = b.chunks(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
            String::from_utf16(&units).ok()
        }
        ENC_UTF32 | ENC_UTF32LE | ENC_UTF32BE => {
            let mut big = enc == ENC_UTF32BE;
            let mut b = bytes;
            if enc == ENC_UTF32 && b.len() >= 4 {
                if b[..4] == [0, 0, 0xfe, 0xff] {
                    big = true;
                    b = &b[4..];
                } else if b[..4] == [0xff, 0xfe, 0, 0] {
                    b = &b[4..];
                }
            }
            if !b.len().is_multiple_of(4) {
                return None;
            }
            b.chunks(4).map(|c| char::from_u32(if big { u32::from_be_bytes([c[0], c[1], c[2], c[3]]) } else { u32::from_le_bytes([c[0], c[1], c[2], c[3]]) })).collect()
        }
        _ => None,
    }
}

fn require_encoding(m: &mut Machine, enc: u32, what: &str) {
    if !known_encoding(enc) {
        m.crash(&format!("{what} with CFStringEncoding {enc:#x} is not implemented"));
    }
}

fn bom(enc: u32) -> &'static [u8] {
    match enc {
        ENC_UNICODE => &[0xff, 0xfe],
        ENC_UTF32 => &[0xff, 0xfe, 0, 0],
        _ => &[],
    }
}

fn string_create_external(m: &mut Machine) {
    let (_alloc, s, enc, loss): (GuestPtr, Id, u32, u8) = m.args();
    require_encoding(m, enc, "CFStringCreateExternalRepresentation");
    let text = to_rust(m, s);
    let mut out = bom(enc).to_vec();
    for c in text.chars() {
        match encode_char(c, enc) {
            Some(b) => out.extend(b),
            None if loss != 0 => out.push(loss),
            None => {
                m.ret_u32(NIL);
                return;
            }
        }
    }
    let r = crate::foundation::data::new_data(m, &out);
    m.ret_u32(r);
}

fn string_from_bytes(m: &mut Machine, bytes: &[u8], enc: u32, external: bool, what: &str) -> Id {
    require_encoding(m, enc, what);
    match decode(bytes, enc, external) {
        Some(s) => new_string(m, &s),
        None => NIL,
    }
}

fn string_create_from_external(m: &mut Machine) {
    let (_alloc, d, enc): (GuestPtr, Id, u32) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, d);
    let r = string_from_bytes(m, &bytes, enc, true, "CFStringCreateFromExternalRepresentation");
    m.ret_u32(r);
}

fn string_create_with_bytes(m: &mut Machine) {
    let (_alloc, p, n, enc, external): (GuestPtr, GuestPtr, u32, u32, u8) = m.args();
    let bytes = if n > 0 { m.mem().bytes(p, n).to_vec() } else { Vec::new() };
    let r = string_from_bytes(m, &bytes, enc, external != 0, "CFStringCreateWithBytes");
    m.ret_u32(r);
}

fn string_create_cstring_no_copy(m: &mut Machine) {
    let (_alloc, p, enc, dealloc): (GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    let r = string_from_bytes(m, &bytes, enc, false, "CFStringCreateWithCStringNoCopy");
    let null = null_allocator_value(m);
    if dealloc != null && !crate::frameworks::cfattributed::custom_deallocate(m, dealloc, p) && m.heap.is_live(p) {
        m.heap.free(p);
    }
    m.ret_u32(r);
}

fn utf16_range(m: &mut Machine, s: Id, loc: u32, len: u32, what: &str) -> Vec<u16> {
    let text = to_rust(m, s);
    let units: Vec<u16> = text.encode_utf16().collect();
    let end = loc as usize + len as usize;
    if end > units.len() {
        m.crash(&format!("{what}: range {{{loc}, {len}}} beyond string length {}", units.len()));
    }
    units[loc as usize..end].to_vec()
}

fn string_get_bytes(m: &mut Machine) {
    let (s, loc, len, enc, loss, external, buf, max, used): (Id, u32, u32, u32, u8, u8, GuestPtr, i32, GuestPtr) = m.args();
    require_encoding(m, enc, "CFStringGetBytes");
    let units = utf16_range(m, s, loc, len, "CFStringGetBytes");
    let mut out: Vec<u8> = if external != 0 { bom(enc).to_vec() } else { Vec::new() };
    let mut converted = 0usize;
    let mut i = 0usize;
    while i < units.len() {
        let (c, step) = match char::decode_utf16(units[i..].iter().copied()).next() {
            Some(Ok(c)) => (Some(c), c.len_utf16()),
            _ => (None, 1),
        };
        let bytes = match c.and_then(|c| encode_char(c, enc)) {
            Some(b) => b,
            None if loss != 0 => vec![loss],
            None => break,
        };
        if buf != 0 && out.len() + bytes.len() > max.max(0) as usize {
            break;
        }
        out.extend(bytes);
        converted += step;
        i += step;
    }
    if buf != 0 {
        m.mem_mut().write_bytes(buf, &out);
    }
    if used != 0 {
        m.mem_mut().write_u32(used, out.len() as u32);
    }
    m.ret_u32(converted as u32);
}

fn string_get_characters(m: &mut Machine) {
    let (s, loc, len, buf): (Id, u32, u32, GuestPtr) = m.args();
    let units = utf16_range(m, s, loc, len, "CFStringGetCharacters");
    for (i, u) in units.iter().enumerate() {
        m.mem_mut().write_u16(buf + i as u32 * 2, *u);
    }
}

fn string_get_characters_ptr(m: &mut Machine) {
    m.ret_u32(0);
}

fn get_system_encoding(m: &mut Machine) {
    m.ret_u32(0);
}

fn string_get_fastest_encoding(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let ascii = to_rust(m, s).is_ascii();
    m.ret_u32(if ascii { 0 } else { ENC_UNICODE });
}

fn string_lowercase(m: &mut Machine) {
    let (s, _locale): (Id, Id) = m.args();
    let text = to_rust(m, s).to_lowercase();
    let n = new_string(m, &text);
    msg(m, s, "setString:", &[n]);
    objc::release(m, n);
}

fn string_uppercase(m: &mut Machine) {
    let (s, _locale): (Id, Id) = m.args();
    let text = to_rust(m, s).to_uppercase();
    let n = new_string(m, &text);
    msg(m, s, "setString:", &[n]);
    objc::release(m, n);
}

fn string_trim_whitespace(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let text = to_rust(m, s);
    let trimmed = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{85}' || c == '\u{a0}');
    if trimmed.len() != text.len() {
        let n = new_string(m, trimmed);
        msg(m, s, "setString:", &[n]);
        objc::release(m, n);
    }
}

pub(crate) fn null_allocator_value(m: &mut Machine) -> GuestPtr {
    if m.fw.cf5.null_allocator == 0 {
        let p = m.alloc_static(16);
        m.mem_mut().fill(p, 0, 16);
        m.fw.cf5.null_allocator = p;
    }
    m.fw.cf5.null_allocator
}

fn string_create_with_bytes_no_copy(m: &mut Machine) {
    let (_alloc, p, n, enc, external, dealloc): (GuestPtr, GuestPtr, u32, u32, u8, GuestPtr) = m.args();
    let bytes = if n > 0 { m.mem().bytes(p, n).to_vec() } else { Vec::new() };
    let r = string_from_bytes(m, &bytes, enc, external != 0, "CFStringCreateWithBytesNoCopy");
    let null = null_allocator_value(m);
    if dealloc != null && p != 0 && !crate::frameworks::cfattributed::custom_deallocate(m, dealloc, p) && m.heap.is_live(p) {
        m.heap.free(p);
    }
    m.ret_u32(r);
}

fn utf16_at(m: &Machine, p: GuestPtr, n: u32) -> String {
    let units: Vec<u16> = (0..n).map(|i| m.mem().read_u16(p + i * 2)).collect();
    String::from_utf16_lossy(&units)
}

fn string_create_mutable_external(m: &mut Machine) {
    let (_alloc, chars, n, _cap, _dealloc): (GuestPtr, GuestPtr, u32, u32, GuestPtr) = m.args();
    let text = if chars == 0 { String::new() } else { utf16_at(m, chars, n) };
    let r = crate::foundation::string::new_mutable_string(m, &text);
    m.ret_u32(r);
}

fn string_set_external_chars(m: &mut Machine) {
    let (s, chars, n, _cap): (Id, GuestPtr, u32, u32) = m.args();
    let text = if chars == 0 { String::new() } else { utf16_at(m, chars, n) };
    let t = new_string(m, &text);
    msg(m, s, "setString:", &[t]);
    objc::release(m, t);
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn find_with_options_searches_inside_the_range() {
        let mut b = Bench::new();
        let s = b.string("Hello hello HELLO");
        let find = b.string("hello");
        let result = b.alloc(8);
        b.m.mem_mut().write_u32(result, 77);
        b.m.mem_mut().write_u32(result + 4, 77);
        let f = "_CFStringFindWithOptions";
        assert_eq!(b.call_u32(f, &[s, find, 0, 17, 0, result]) & 0xff, 1);
        assert_eq!((b.read_u32(result), b.read_u32(result + 4)), (6, 5));
        assert_eq!(b.call_u32(f, &[s, find, 7, 10, 0, result]) & 0xff, 0);
        assert_eq!((b.read_u32(result), b.read_u32(result + 4)), (6, 5));
        assert_eq!(b.call_u32(f, &[s, find, 7, 10, 1, result]) & 0xff, 1);
        assert_eq!(b.read_u32(result), 12);
        assert_eq!(b.call_u32(f, &[s, find, 0, 17, 1 | 4, result]) & 0xff, 1);
        assert_eq!(b.read_u32(result), 12);
        assert_eq!(b.call_u32(f, &[s, find, 1, 16, 1 | 8, result]) & 0xff, 0);
        assert_eq!(b.call_u32(f, &[s, find, 0, 17, 1 | 8, 0]) & 0xff, 1);
    }
}
