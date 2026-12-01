use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, autorelease, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ScannerData {
    text: Vec<u16>,
    string: Id,
    pos: usize,
    skip: Id,
    skip_default: bool,
    case_sensitive: bool,
}

fn data(m: &mut Machine, this: Id) -> &mut ScannerData {
    if m.objc.host::<ScannerData>(this).is_none() {
        m.crash("NSScanner method on an uninitialised scanner");
    }
    m.objc.host_mut::<ScannerData>(this).expect("scanner")
}

fn init_scanner(m: &mut Machine, this: Id, s: Id) {
    let text: Vec<u16> = to_rust(m, s).encode_utf16().collect();
    let s = objc::msg(m, s, "copy", &[]);
    m.objc.set_host(this, ScannerData { text, string: s, pos: 0, skip: NIL, skip_default: true, case_sensitive: false });
}

fn scanner_with_string(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    init_scanner(m, o, s);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    init_scanner(m, this, s);
    m.ret_u32(this);
}

fn skips(m: &mut Machine, this: Id, c: u16) -> bool {
    let (skip, default) = {
        let d = data(m, this);
        (d.skip, d.skip_default)
    };
    if default {
        char::from_u32(c as u32).is_some_and(|x| x.is_whitespace())
    } else if skip == NIL {
        false
    } else {
        super::charset::contains(m, skip, c as u32)
    }
}

fn skip_ignored(m: &mut Machine, this: Id) {
    loop {
        let (pos, len) = {
            let d = data(m, this);
            (d.pos, d.text.len())
        };
        if pos >= len {
            return;
        }
        let c = data(m, this).text[pos];
        if !skips(m, this, c) {
            return;
        }
        data(m, this).pos += 1;
    }
}

fn rest(m: &mut Machine, this: Id) -> String {
    let d = data(m, this);
    String::from_utf16_lossy(&d.text[d.pos..])
}

fn advance_chars(m: &mut Machine, this: Id, s: &str) {
    data(m, this).pos += s.encode_utf16().count();
}

fn scan_number_text(m: &mut Machine, this: Id, float: bool) -> Option<String> {
    skip_ignored(m, this);
    let r = rest(m, this);
    let b = r.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let ds = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - ds;
    if float {
        if i < b.len() && b[i] == b'.' {
            let f = i + 1;
            let mut j = f;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            digits += j - f;
            if j > f || digits > 0 {
                i = j;
            }
        }
        if digits > 0 && i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            let mut j = i + 1;
            if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
                j += 1;
            }
            let es = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > es {
                i = j;
            }
        }
    }
    if digits == 0 {
        return None;
    }
    let t = r[..i].to_string();
    advance_chars(m, this, &t);
    Some(t)
}

fn scan_int_generic(m: &mut Machine, this: Id, out: GuestPtr, size: u32) {
    let r = match scan_number_text(m, this, false) {
        Some(t) => {
            let v: i128 = t.parse().unwrap_or(if t.starts_with('-') { i128::MIN } else { i128::MAX });
            if out != 0 {
                if size == 8 {
                    let c = v.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
                    m.mem_mut().write_u64(out, c as u64);
                } else {
                    let c = v.clamp(i32::MIN as i128, i32::MAX as i128) as i32;
                    m.mem_mut().write_u32(out, c as u32);
                }
            }
            true
        }
        None => false,
    };
    m.ret_bool(r);
}

fn scan_int(m: &mut Machine) {
    let (this, _sel, out): (Id, Sel, GuestPtr) = m.args();
    scan_int_generic(m, this, out, 4);
}

fn scan_long_long(m: &mut Machine) {
    let (this, _sel, out): (Id, Sel, GuestPtr) = m.args();
    scan_int_generic(m, this, out, 8);
}

fn scan_float_generic(m: &mut Machine, this: Id, out: GuestPtr, double: bool) {
    let r = match scan_number_text(m, this, true) {
        Some(t) => {
            let v: f64 = t.parse().unwrap_or(0.0);
            if out != 0 {
                if double {
                    m.mem_mut().write_f64(out, v);
                } else {
                    m.mem_mut().write_f32(out, v as f32);
                }
            }
            true
        }
        None => false,
    };
    m.ret_bool(r);
}

fn scan_float(m: &mut Machine) {
    let (this, _sel, out): (Id, Sel, GuestPtr) = m.args();
    scan_float_generic(m, this, out, false);
}

fn scan_double(m: &mut Machine) {
    let (this, _sel, out): (Id, Sel, GuestPtr) = m.args();
    scan_float_generic(m, this, out, true);
}

fn scan_hex(m: &mut Machine, this: Id, out: GuestPtr, size: u32) {
    skip_ignored(m, this);
    let r = rest(m, this);
    let mut start = 0;
    if r.starts_with("0x") || r.starts_with("0X") {
        start = 2;
    }
    let digits: String = r[start..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    if digits.is_empty() {
        m.ret_bool(false);
        return;
    }
    let consumed = r[..start + digits.len()].to_string();
    advance_chars(m, this, &consumed);
    let v = u128::from_str_radix(&digits, 16).unwrap_or(u128::MAX);
    if out != 0 {
        if size == 8 {
            m.mem_mut().write_u64(out, v.min(u64::MAX as u128) as u64);
        } else {
            m.mem_mut().write_u32(out, v.min(u32::MAX as u128) as u32);
        }
    }
    m.ret_bool(true);
}

fn scan_hex_int(m: &mut Machine) {
    let (this, _sel, out): (Id, Sel, GuestPtr) = m.args();
    scan_hex(m, this, out, 4);
}

fn scan_hex_long_long(m: &mut Machine) {
    let (this, _sel, out): (Id, Sel, GuestPtr) = m.args();
    scan_hex(m, this, out, 8);
}

fn store_string(m: &mut Machine, out: GuestPtr, s: &str) {
    if out != 0 {
        let o = new_autoreleased(m, s);
        m.mem_mut().write_u32(out, o);
    }
}

fn units_eq(a: &[u16], b: &[u16], case_sensitive: bool) -> bool {
    if case_sensitive {
        return a == b;
    }
    String::from_utf16_lossy(a).to_lowercase() == String::from_utf16_lossy(b).to_lowercase()
}

fn scan_string(m: &mut Machine) {
    let (this, _sel, s, out): (Id, Sel, Id, GuestPtr) = m.args();
    skip_ignored(m, this);
    let needle: Vec<u16> = to_rust(m, s).encode_utf16().collect();
    let d = data(m, this);
    let end = d.pos + needle.len();
    let ok = !needle.is_empty() && end <= d.text.len() && units_eq(&d.text[d.pos..end], &needle, d.case_sensitive);
    if ok {
        let found = String::from_utf16_lossy(&d.text[d.pos..end]);
        d.pos = end;
        store_string(m, out, &found);
    }
    m.ret_bool(ok);
}

fn scan_up_to_string(m: &mut Machine) {
    let (this, _sel, s, out): (Id, Sel, Id, GuestPtr) = m.args();
    skip_ignored(m, this);
    let needle: Vec<u16> = to_rust(m, s).encode_utf16().collect();
    let d = data(m, this);
    let start = d.pos;
    let mut i = start;
    while i < d.text.len() {
        if !needle.is_empty() && i + needle.len() <= d.text.len() && units_eq(&d.text[i..i + needle.len()], &needle, d.case_sensitive) {
            break;
        }
        i += 1;
    }
    let ok = i > start;
    if ok {
        let found = String::from_utf16_lossy(&d.text[start..i]);
        d.pos = i;
        store_string(m, out, &found);
    }
    m.ret_bool(ok);
}

fn scan_set(m: &mut Machine, this: Id, set: Id, out: GuestPtr, inside: bool) {
    skip_ignored(m, this);
    let start = data(m, this).pos;
    loop {
        let (pos, len) = {
            let d = data(m, this);
            (d.pos, d.text.len())
        };
        if pos >= len {
            break;
        }
        let c = data(m, this).text[pos];
        if super::charset::contains(m, set, c as u32) != inside {
            break;
        }
        data(m, this).pos += 1;
    }
    let d = data(m, this);
    let ok = d.pos > start;
    if ok {
        let found = String::from_utf16_lossy(&d.text[start..d.pos]);
        store_string(m, out, &found);
    }
    m.ret_bool(ok);
}

fn scan_characters(m: &mut Machine) {
    let (this, _sel, set, out): (Id, Sel, Id, GuestPtr) = m.args();
    scan_set(m, this, set, out, true);
}

fn scan_up_to_characters(m: &mut Machine) {
    let (this, _sel, set, out): (Id, Sel, Id, GuestPtr) = m.args();
    scan_set(m, this, set, out, false);
}

fn is_at_end(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    skip_ignored_peek(m, this);
}

fn skip_ignored_peek(m: &mut Machine, this: Id) {
    let mut p = data(m, this).pos;
    loop {
        let len = data(m, this).text.len();
        if p >= len {
            m.ret_bool(true);
            return;
        }
        let c = data(m, this).text[p];
        if !skips(m, this, c) {
            m.ret_bool(false);
            return;
        }
        p += 1;
    }
}

fn scan_location(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).pos as u32;
    m.ret_u32(r);
}

fn set_scan_location(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, u32) = m.args();
    let len = data(m, this).text.len();
    if p as usize > len {
        objc::raise_exception(m, "NSRangeException", "-[NSScanner setScanLocation:]: Index out of bounds");
    }
    data(m, this).pos = p as usize;
}

fn string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).string;
    m.ret_u32(r);
}

fn skipped(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data(m, this);
    let (default, skip) = (d.skip_default, d.skip);
    let r = if default { objc::msg_class(m, "NSCharacterSet", "whitespaceAndNewlineCharacterSet", &[]) } else { skip };
    m.ret_u32(r);
}

fn set_skipped(m: &mut Machine) {
    let (this, _sel, set): (Id, Sel, Id) = m.args();
    let set = objc::retain(m, set);
    let d = data(m, this);
    let old = std::mem::replace(&mut d.skip, set);
    d.skip_default = false;
    objc::release(m, old);
}

fn case_sensitive(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).case_sensitive;
    m.ret_bool(r);
}

fn set_case_sensitive(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).case_sensitive = v;
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((s, k)) = m.objc.host::<ScannerData>(this).map(|d| (d.string, d.skip)) {
        objc::release(m, s);
        objc::release(m, k);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSScanner",
    superclass: Some("NSObject"),
    class_methods: &[("scannerWithString:", scanner_with_string), ("localizedScannerWithString:", scanner_with_string)],
    instance_methods: &[
        ("initWithString:", init_with_string),
        ("string", string),
        ("scanLocation", scan_location),
        ("setScanLocation:", set_scan_location),
        ("charactersToBeSkipped", skipped),
        ("setCharactersToBeSkipped:", set_skipped),
        ("caseSensitive", case_sensitive),
        ("setCaseSensitive:", set_case_sensitive),
        ("isAtEnd", is_at_end),
        ("scanInt:", scan_int),
        ("scanInteger:", scan_int),
        ("scanLongLong:", scan_long_long),
        ("scanFloat:", scan_float),
        ("scanDouble:", scan_double),
        ("scanHexInt:", scan_hex_int),
        ("scanHexLongLong:", scan_hex_long_long),
        ("scanString:intoString:", scan_string),
        ("scanUpToString:intoString:", scan_up_to_string),
        ("scanCharactersFromSet:intoString:", scan_characters),
        ("scanUpToCharactersFromSet:intoString:", scan_up_to_characters),
        ("dealloc", dealloc),
    ],
}];
