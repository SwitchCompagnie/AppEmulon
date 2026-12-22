use crate::abi::VaList;
use crate::libc::printf;
use crate::objc::{
    self, alloc_object, autorelease, free_object, isa, msg, ClassTemplate, Class, Id, Sel, NIL,
};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::CategoryTemplate;
use super::util::file_path;
use super::util::call_block;
use super::util::new_stop;
use super::util::string_with_fs_representation;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct StringData {
    pub s: String,
    pub cstr: Option<GuestPtr>,
}

pub const NS_UTF8: u32 = 4;
pub const NS_ASCII: u32 = 1;
pub const NS_UTF16: u32 = 10;
pub const NS_MACROMAN: u32 = 30;

const NS_CASE_INSENSITIVE: u32 = 1;
const NS_LITERAL: u32 = 2;
const NS_BACKWARDS: u32 = 4;
const NS_ANCHORED: u32 = 8;
const NS_NUMERIC: u32 = 64;
const NS_DIACRITIC_INSENSITIVE: u32 = 128;
const NS_WIDTH_INSENSITIVE: u32 = 256;

pub fn constant_string_class(m: &Machine) -> Class {
    objc::class_named(m, "__NSCFConstantString")
}

pub fn with_class(m: &mut Machine, class: &str, sel: &str, args: &[u32]) -> Id {
    let cls = objc::class_named(m, class);
    msg(m, cls, sel, args)
}

pub fn to_rust(m: &mut Machine, id: Id) -> String {
    if id == NIL {
        return String::new();
    }
    if let Some(d) = m.objc.host::<StringData>(id) {
        return d.s.clone();
    }
    let cls = isa(m, id);
    if cls == constant_string_class(m) {
        let flags = m.mem().read_u32(id + 4);
        let ptr = m.mem().read_u32(id + 8);
        let len = m.mem().read_u32(id + 12);
        if flags & 0x10 != 0 || flags == 0x7d0 {
            let units: Vec<u16> = (0..len).map(|i| m.mem().read_u16(ptr + i * 2)).collect();
            return String::from_utf16_lossy(&units);
        }
        let bytes = m.mem().bytes(ptr, len).to_vec();
        return match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
        };
    }
    if !objc::is_kind_of(m, id, "NSString") {
        m.crash(&format!(
            "expected an NSString, got an instance of {}",
            m.objc.class_name(cls)
        ));
    }
    let s = objc::sel(m, "UTF8String");
    let ours = objc::class_named(m, "NSString");
    if m.objc.lookup_imp(cls, s) == m.objc.lookup_imp(ours, s) {
        m.crash(&format!("{} instance {id:#x} has no string contents (it was freed or never initialized)", m.objc.class_name(cls)));
    }
    let p = msg(m, id, "UTF8String", &[]);
    if p == 0 {
        String::new()
    } else {
        m.mem().cstr(p)
    }
}

pub fn new_string_of_class(m: &mut Machine, cls: Class, s: &str) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(
        o,
        StringData {
            s: s.to_string(),
            cstr: None,
        },
    );
    o
}

pub fn new_string(m: &mut Machine, s: &str) -> Id {
    let cls = objc::class_named(m, "NSString");
    new_string_of_class(m, cls, s)
}

pub fn new_mutable_string(m: &mut Machine, s: &str) -> Id {
    let cls = objc::class_named(m, "NSMutableString");
    new_string_of_class(m, cls, s)
}

pub fn new_autoreleased(m: &mut Machine, s: &str) -> Id {
    let o = new_string(m, s);
    autorelease(m, o)
}

pub fn get_or_constant(m: &mut Machine, s: &str) -> Id {
    if let Some(o) = m.fw.foundation.interned.get(s) {
        return *o;
    }
    let o = new_string(m, s);
    m.objc.refcounts.remove(&o);
    m.fw.foundation.interned.insert(s.to_string(), o);
    o
}

fn set_contents(m: &mut Machine, this: Id, s: String) {
    let old_cstr = m.objc.host::<StringData>(this).and_then(|d| d.cstr);
    if let Some(p) = old_cstr {
        m.heap.free(p);
    }
    m.objc.set_host(this, StringData { s, cstr: None });
}

pub fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn from_utf16(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

pub fn format_objc(m: &mut Machine, fmt: Id, va: &mut VaList) -> String {
    let f = to_rust(m, fmt);
    let out = printf::format(m, f.as_bytes(), va, true);
    String::from_utf8_lossy(&out).into_owned()
}

pub fn decode_bytes(bytes: &[u8], encoding: u32) -> Option<String> {
    match encoding {
        e if super::textenc::is_utf32(e) => super::textenc::decode_utf32(bytes, e),
        NS_UTF8 => String::from_utf8(bytes.to_vec()).ok(),
        NS_UTF16 | 0x9400_0100 | 0x9000_0100 => {
            let mut start = 0;
            let mut be = encoding == 0x9000_0100;
            if bytes.len() >= 2 && encoding == NS_UTF16 {
                if bytes[0] == 0xff && bytes[1] == 0xfe {
                    start = 2;
                } else if bytes[0] == 0xfe && bytes[1] == 0xff {
                    start = 2;
                    be = true;
                }
            }
            let units: Vec<u16> = bytes[start..]
                .as_chunks::<2>().0.iter()
                .map(|c| {
                    if be {
                        u16::from_be_bytes([c[0], c[1]])
                    } else {
                        u16::from_le_bytes([c[0], c[1]])
                    }
                })
                .collect();
            Some(from_utf16(&units))
        }
        _ => Some(bytes.iter().map(|&b| b as char).collect()),
    }
}

fn encode(s: &str, encoding: u32) -> Option<Vec<u8>> {
    match encoding {
        e if super::textenc::is_utf32(e) => Some(super::textenc::encode_utf32(s, e)),
        NS_UTF8 => Some(s.as_bytes().to_vec()),
        NS_ASCII => {
            if s.is_ascii() {
                Some(s.as_bytes().to_vec())
            } else {
                None
            }
        }
        NS_UTF16 | 0x9400_0100 => Some(s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()),
        0x9000_0100 => Some(s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect()),
        _ => Some(
            s.chars()
                .map(|c| if (c as u32) < 256 { c as u8 } else { b'?' })
                .collect(),
        ),
    }
}

fn alloc_cstr_cache(m: &mut Machine, this: Id, bytes: &[u8]) -> GuestPtr {
    let p = m.heap.alloc(bytes.len() as u32 + 1);
    m.mem_mut().write_cstr(p, bytes);
    match m.objc.host_mut::<StringData>(this) {
        Some(d) => {
            if let Some(old) = d.cstr.replace(p) {
                m.fw.foundation.deferred_free.push(old);
            }
        }
        None => m.fw.foundation.deferred_free.push(p),
    }
    p
}

fn string_class_for(m: &Machine, recv: Id) -> Class {
    if m.objc.is_class(recv) {
        recv
    } else {
        isa(m, recv)
    }
}

fn is_mutable_class(m: &Machine, cls: Class) -> bool {
    m.objc
        .class_named("NSMutableString")
        .is_some_and(|ms| m.objc.is_subclass(cls, ms))
}

fn make_result(m: &mut Machine, recv: Id, s: &str) -> Id {
    let cls = string_class_for(m, recv);
    let cls = if m.objc.class_name(cls) == "__NSCFConstantString" {
        objc::class_named(m, "NSString")
    } else {
        cls
    };
    let o = new_string_of_class(m, cls, s);
    autorelease(m, o)
}

fn immutable_result(m: &mut Machine, s: &str) -> Id {
    new_autoreleased(m, s)
}

fn init_in_place(m: &mut Machine, this: Id, s: String) -> Id {
    set_contents(m, this, s);
    this
}

fn alloc(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(
        o,
        StringData {
            s: String::new(),
            cstr: None,
        },
    );
    m.ret_u32(o);
}

fn string(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = make_result(m, cls, "");
    m.ret_u32(r);
}

fn string_with_format(m: &mut Machine) {
    let (cls, _sel, fmt, mut va): (Class, Sel, Id, VaList) = m.args();
    let s = format_objc(m, fmt, &mut va);
    let r = make_result(m, cls, &s);
    m.ret_u32(r);
}

fn init_with_format(m: &mut Machine) {
    let (this, _sel, fmt, mut va): (Id, Sel, Id, VaList) = m.args();
    let s = format_objc(m, fmt, &mut va);
    let r = init_in_place(m, this, s);
    m.ret_u32(r);
}

fn init_with_format_arguments(m: &mut Machine) {
    let (this, _sel, fmt, ap): (Id, Sel, Id, GuestPtr) = m.args();
    let mut va = VaList::from_pointer(ap);
    let s = format_objc(m, fmt, &mut va);
    let r = init_in_place(m, this, s);
    m.ret_u32(r);
}

fn string_with_utf8(m: &mut Machine) {
    let (cls, _sel, p): (Class, Sel, GuestPtr) = m.args();
    if p == 0 {
        m.ret_u32(0);
        return;
    }
    let bytes = m.mem().cstr_bytes(p).to_vec();
    match String::from_utf8(bytes) {
        Ok(s) => {
            let r = make_result(m, cls, &s);
            m.ret_u32(r);
        }
        Err(_) => m.ret_u32(0),
    }
}

fn init_with_utf8(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, GuestPtr) = m.args();
    if p == 0 {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSString initWithUTF8String:]: NULL cString");
    }
    let bytes = m.mem().cstr_bytes(p).to_vec();
    match String::from_utf8(bytes) {
        Ok(s) => {
            let r = init_in_place(m, this, s);
            m.ret_u32(r);
        }
        Err(_) => {
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn string_with_cstring_encoding(m: &mut Machine) {
    let (cls, _sel, p, enc): (Class, Sel, GuestPtr, u32) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    match decode_bytes(&bytes, enc) {
        Some(s) => {
            let r = make_result(m, cls, &s);
            m.ret_u32(r);
        }
        None => m.ret_u32(0),
    }
}

fn string_with_cstring(m: &mut Machine) {
    let (cls, _sel, p): (Class, Sel, GuestPtr) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    let s = decode_bytes(&bytes, NS_MACROMAN).unwrap_or_default();
    let r = make_result(m, cls, &s);
    m.ret_u32(r);
}

fn string_with_cstring_length(m: &mut Machine) {
    let (cls, _sel, p, len): (Class, Sel, GuestPtr, u32) = m.args();
    let bytes = m.mem().bytes(p, len).to_vec();
    let s = decode_bytes(&bytes, NS_MACROMAN).unwrap_or_default();
    let r = make_result(m, cls, &s);
    m.ret_u32(r);
}

fn init_with_cstring_encoding(m: &mut Machine) {
    let (this, _sel, p, enc): (Id, Sel, GuestPtr, u32) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    match decode_bytes(&bytes, enc) {
        Some(s) => {
            let r = init_in_place(m, this, s);
            m.ret_u32(r);
        }
        None => {
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn init_with_bytes_length_encoding(m: &mut Machine) {
    let (this, _sel, p, len, enc): (Id, Sel, GuestPtr, u32, u32) = m.args();
    let bytes = m.mem().bytes(p, len).to_vec();
    match decode_bytes(&bytes, enc) {
        Some(s) => {
            let r = init_in_place(m, this, s);
            m.ret_u32(r);
        }
        None => {
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn init_with_data_encoding(m: &mut Machine) {
    let (this, _sel, data, enc): (Id, Sel, Id, u32) = m.args();
    let bytes = super::data::bytes_of(m, data);
    match decode_bytes(&bytes, enc) {
        Some(s) => {
            let r = init_in_place(m, this, s);
            m.ret_u32(r);
        }
        None => {
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn init_with_characters_length(m: &mut Machine) {
    let (this, _sel, p, len): (Id, Sel, GuestPtr, u32) = m.args();
    let units: Vec<u16> = (0..len).map(|i| m.mem().read_u16(p + i * 2)).collect();
    let r = init_in_place(m, this, from_utf16(&units));
    m.ret_u32(r);
}

fn string_with_characters_length(m: &mut Machine) {
    let (cls, _sel, p, len): (Class, Sel, GuestPtr, u32) = m.args();
    let units: Vec<u16> = (0..len).map(|i| m.mem().read_u16(p + i * 2)).collect();
    let r = make_result(m, cls, &from_utf16(&units));
    m.ret_u32(r);
}

fn shares_immutable(m: &Machine, cls: Class, other: Id) -> bool {
    if other == NIL || m.objc.class_named("NSString") != Some(cls) {
        return false;
    }
    let ocls = isa(m, other);
    ocls == constant_string_class(m) || (m.objc.host::<StringData>(other).is_some() && !is_mutable_class(m, ocls))
}

fn string_with_string(m: &mut Machine) {
    let (cls, _sel, other): (Class, Sel, Id) = m.args();
    if shares_immutable(m, cls, other) {
        objc::retain(m, other);
        let r = autorelease(m, other);
        m.ret_u32(r);
        return;
    }
    let s = to_rust(m, other);
    let r = make_result(m, cls, &s);
    m.ret_u32(r);
}

fn init_with_string(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let cls = isa(m, this);
    if shares_immutable(m, cls, other) {
        free_object(m, this);
        let r = objc::retain(m, other);
        m.ret_u32(r);
        return;
    }
    let s = to_rust(m, other);
    let r = init_in_place(m, this, s);
    m.ret_u32(r);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = init_in_place(m, this, String::new());
    m.ret_u32(r);
}

fn read_text_file(m: &mut Machine, path: Id) -> Option<Vec<u8>> {
    let p = to_rust(m, path);
    let hp = m.fs.resolve(&p)?;
    std::fs::read(hp.host).ok()
}

fn set_error_out(m: &mut Machine, err_out: GuestPtr, code: i32, desc: &str) {
    if err_out != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", code, desc);
        m.mem_mut().write_u32(err_out, e);
    }
}

fn string_with_contents_of_file_encoding(m: &mut Machine) {
    let (cls, _sel, path, enc, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    let r = match read_text_file(m, path).and_then(|b| decode_bytes(&b, enc)) {
        Some(s) => make_result(m, cls, &s),
        None => {
            set_error_out(m, err, 260, "The file couldn't be opened.");
            0
        }
    };
    m.ret_u32(r);
}

fn string_with_contents_of_file(m: &mut Machine) {
    let (cls, _sel, path): (Class, Sel, Id) = m.args();
    let r = match read_text_file(m, path).and_then(|b| decode_bytes(&b, NS_UTF8).or_else(|| decode_bytes(&b, NS_MACROMAN))) {
        Some(s) => make_result(m, cls, &s),
        None => 0,
    };
    m.ret_u32(r);
}

fn init_with_contents_of_file(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    match read_text_file(m, path).and_then(|b| decode_bytes(&b, NS_UTF8).or_else(|| decode_bytes(&b, NS_MACROMAN))) {
        Some(s) => {
            let r = init_in_place(m, this, s);
            m.ret_u32(r);
        }
        None => {
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn init_with_contents_of_file_encoding(m: &mut Machine) {
    let (this, _sel, path, enc, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    match read_text_file(m, path).and_then(|b| decode_bytes(&b, enc)) {
        Some(s) => {
            let r = init_in_place(m, this, s);
            m.ret_u32(r);
        }
        None => {
            set_error_out(m, err, 260, "The file couldn't be opened.");
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn write_to_file(m: &mut Machine) {
    let (this, _sel, path, _atomic, enc, err): (Id, Sel, Id, bool, u32, GuestPtr) = m.args();
    let s = to_rust(m, this);
    let p = to_rust(m, path);
    let ok = match (encode(&s, enc), m.fs.resolve(&p)) {
        (Some(bytes), Some(hp)) if hp.writable => std::fs::write(&hp.host, bytes).is_ok(),
        _ => false,
    };
    if !ok {
        set_error_out(m, err, 513, "The file couldn't be saved.");
    }
    m.ret_bool(ok);
}

fn length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    m.ret_u32(s.encode_utf16().count() as u32);
}

fn character_at_index(m: &mut Machine) {
    let (this, _sel, idx): (Id, Sel, u32) = m.args();
    let s = to_rust(m, this);
    let u = utf16(&s);
    match u.get(idx as usize) {
        Some(c) => m.ret_u32(*c as u32),
        None => objc::raise_exception(
            m,
            "NSRangeException",
            &format!("-[NSString characterAtIndex:]: Range or index out of bounds ({idx})"),
        ),
    }
}

fn get_characters_range(m: &mut Machine) {
    let (this, _sel, buf, loc, len): (Id, Sel, GuestPtr, u32, u32) = m.args();
    let s = to_rust(m, this);
    let u = utf16(&s);
    if (loc + len) as usize > u.len() {
        objc::raise_exception(m, "NSRangeException", "-[NSString getCharacters:range:]: Range out of bounds");
    }
    for (i, c) in u[loc as usize..(loc + len) as usize].iter().enumerate() {
        m.mem_mut().write_u16(buf + i as u32 * 2, *c);
    }
}

fn get_characters(m: &mut Machine) {
    let (this, _sel, buf): (Id, Sel, GuestPtr) = m.args();
    let s = to_rust(m, this);
    for (i, c) in utf16(&s).iter().enumerate() {
        m.mem_mut().write_u16(buf + i as u32 * 2, *c);
    }
}

fn utf8_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let p = alloc_cstr_cache(m, this, s.as_bytes());
    m.ret_u32(p);
}

fn cstring_using_encoding(m: &mut Machine) {
    let (this, _sel, enc): (Id, Sel, u32) = m.args();
    let s = to_rust(m, this);
    match encode(&s, enc) {
        Some(bytes) => {
            let p = alloc_cstr_cache(m, this, &bytes);
            m.ret_u32(p);
        }
        None => m.ret_u32(0),
    }
}

fn get_cstring_max_length_encoding(m: &mut Machine) {
    let (this, _sel, buf, max, enc): (Id, Sel, GuestPtr, u32, u32) = m.args();
    let s = to_rust(m, this);
    match encode(&s, enc) {
        Some(bytes) if (bytes.len() as u32) < max => {
            m.mem_mut().write_cstr(buf, &bytes);
            m.ret_bool(true);
        }
        _ => m.ret_bool(false),
    }
}

fn get_cstring(m: &mut Machine) {
    let (this, _sel, buf): (Id, Sel, GuestPtr) = m.args();
    let s = to_rust(m, this);
    match encode(&s, 30) {
        Some(bytes) => m.mem_mut().write_cstr(buf, &bytes),
        None => objc::raise_exception(m, "NSCharacterConversionException", "Conversion to encoding 30 failed"),
    }
}

fn length_of_bytes(m: &mut Machine) {
    let (this, _sel, enc): (Id, Sel, u32) = m.args();
    let s = to_rust(m, this);
    let r = encode(&s, enc).map(|b| b.len() as u32).unwrap_or(0);
    m.ret_u32(r);
}

fn maximum_length_of_bytes(m: &mut Machine) {
    let (this, _sel, enc): (Id, Sel, u32) = m.args();
    let per = match enc {
        4 => 3,
        10 | 0x9000_0100 | 0x9400_0100 => 2,
        0x8c00_0100 | 0x9800_0100 | 0x9c00_0100 => 4,
        7 => 6,
        3 | 8 => 3,
        1 | 2 | 5 | 6 | 9 | 11..=15 | 30 => 1,
        _ => m.crash(&format!("-[NSString maximumLengthOfBytesUsingEncoding:] with encoding {enc:#x} is not implemented yet")),
    };
    let s = to_rust(m, this);
    let units = s.encode_utf16().count() as u32;
    m.ret_u32(units * per);
}

fn data_using_encoding(m: &mut Machine) {
    let (this, _sel, enc): (Id, Sel, u32) = m.args();
    let s = to_rust(m, this);
    let r = match encode(&s, enc) {
        Some(b) => super::data::new_data_autoreleased(m, &b),
        None => 0,
    };
    m.ret_u32(r);
}

fn data_using_encoding_lossy(m: &mut Machine) {
    let (this, _sel, enc, _lossy): (Id, Sel, u32, bool) = m.args();
    let s = to_rust(m, this);
    let b = encode(&s, enc).unwrap_or_else(|| s.chars().map(|c| if c.is_ascii() { c as u8 } else { b'?' }).collect());
    let r = super::data::new_data_autoreleased(m, &b);
    m.ret_u32(r);
}

fn is_equal_to_string(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        m.ret_bool(false);
        return;
    }
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_bool(a == b);
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == this {
        m.ret_bool(true);
        return;
    }
    if other == NIL || !objc::is_kind_of(m, other, "NSString") {
        m.ret_bool(false);
        return;
    }
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_bool(a == b);
}

pub fn hash_str(s: &str) -> u32 {
    let mut h: u32 = s.encode_utf16().count() as u32;
    for u in s.encode_utf16() {
        h = h.wrapping_mul(257).wrapping_add(u as u32);
    }
    h.wrapping_add(h << (h & 31 & 7))
}

fn hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    m.ret_u32(hash_str(&s));
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                    na.push(c);
                    ai.next();
                }
                let mut nb = String::new();
                while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                    nb.push(c);
                    bi.next();
                }
                let va: u128 = na.parse().unwrap_or(0);
                let vb: u128 = nb.parse().unwrap_or(0);
                if va != vb {
                    return va.cmp(&vb);
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                ai.next();
                bi.next();
            }
        }
    }
}

pub fn compare_strings(a: &str, b: &str, options: u32) -> i32 {
    let (a, b) = if options & NS_CASE_INSENSITIVE != 0 {
        (a.to_lowercase(), b.to_lowercase())
    } else {
        (a.to_string(), b.to_string())
    };
    let ord = if options & NS_NUMERIC != 0 {
        natural_cmp(&a, &b)
    } else {
        utf16(&a).cmp(&utf16(&b))
    };
    match ord {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

fn compare(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_i32(compare_strings(&a, &b, 0));
}

fn compare_options(m: &mut Machine) {
    let (this, _sel, other, opts): (Id, Sel, Id, u32) = m.args();
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_i32(compare_strings(&a, &b, opts));
}

fn case_insensitive_compare(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_i32(compare_strings(&a, &b, NS_CASE_INSENSITIVE));
}

fn localized_standard_compare(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_i32(compare_strings(&a, &b, NS_CASE_INSENSITIVE | NS_NUMERIC));
}

fn has_prefix(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_bool(!b.is_empty() && a.starts_with(&b));
}

fn has_suffix(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_bool(!b.is_empty() && a.ends_with(&b));
}

pub fn find_range(hay: &[u16], needle: &[u16], options: u32, start: usize, end: usize) -> Option<usize> {
    if needle.is_empty() || end < start || end - start < needle.len() {
        return None;
    }
    let ci = options & NS_CASE_INSENSITIVE != 0;
    let fold = |u: u16| -> u16 {
        if ci && u < 128 {
            (u as u8).to_ascii_lowercase() as u16
        } else {
            u
        }
    };
    let matches = |i: usize| (0..needle.len()).all(|k| fold(hay[i + k]) == fold(needle[k]));
    let last = end - needle.len();
    if options & NS_BACKWARDS != 0 {
        if options & NS_ANCHORED != 0 {
            return matches(last).then_some(last);
        }
        (start..=last).rev().find(|&i| matches(i))
    } else {
        if options & NS_ANCHORED != 0 {
            return matches(start).then_some(start);
        }
        (start..=last).find(|&i| matches(i))
    }
}

const NS_NOT_FOUND: u32 = 0x7fff_ffff;

fn range_result(m: &mut Machine, dest: GuestPtr, found: Option<usize>, len: usize) {
    let (loc, l) = match found {
        Some(i) => (i as u32, len as u32),
        None => (NS_NOT_FOUND, 0),
    };
    m.mem_mut().write_u32(dest, loc);
    m.mem_mut().write_u32(dest + 4, l);
}

fn range_of_string(m: &mut Machine) {
    let (dest, (this, _sel, other)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let a = utf16(&to_rust(m, this));
    let b = utf16(&to_rust(m, other));
    let f = find_range(&a, &b, 0, 0, a.len());
    range_result(m, dest, f, b.len());
}

fn folded_search(m: &mut Machine, dest: GuestPtr, hay: &[u16], other: Id, opts: u32, start: usize, end: usize) -> bool {
    if opts & (NS_DIACRITIC_INSENSITIVE | NS_WIDTH_INSENSITIVE) == 0 {
        return false;
    }
    let needle = to_rust(m, other);
    let (loc, len) = match super::string_locale::search(hay, &needle, opts, "", start, end) {
        Some((a, b)) => (a as u32, (b - a) as u32),
        None => (NS_NOT_FOUND, 0),
    };
    m.mem_mut().write_u32(dest, loc);
    m.mem_mut().write_u32(dest + 4, len);
    true
}

fn range_of_string_options(m: &mut Machine) {
    let (dest, (this, _sel, other, opts)): (GuestPtr, (Id, Sel, Id, u32)) = m.args_stret();
    let a = utf16(&to_rust(m, this));
    if folded_search(m, dest, &a, other, opts, 0, a.len()) {
        return;
    }
    let b = utf16(&to_rust(m, other));
    let f = find_range(&a, &b, opts & !NS_LITERAL, 0, a.len());
    range_result(m, dest, f, b.len());
}

fn range_of_string_options_range(m: &mut Machine) {
    let (dest, (this, _sel, other, opts, loc, len)): (GuestPtr, (Id, Sel, Id, u32, u32, u32)) =
        m.args_stret();
    let a = utf16(&to_rust(m, this));
    let end = ((loc + len) as usize).min(a.len());
    if folded_search(m, dest, &a, other, opts, loc as usize, end) {
        return;
    }
    let b = utf16(&to_rust(m, other));
    let f = find_range(&a, &b, opts & !NS_LITERAL, loc as usize, end);
    range_result(m, dest, f, b.len());
}

fn range_of_character_from_set(m: &mut Machine) {
    let (dest, (this, _sel, set)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let a = utf16(&to_rust(m, this));
    let found = a
        .iter()
        .position(|&u| super::charset::contains(m, set, u as u32));
    range_result(m, dest, found, 1);
}

fn char_set_search(m: &mut Machine, this: Id, set: Id, opts: u32, range: Option<(u32, u32)>) -> Option<usize> {
    let a = utf16(&to_rust(m, this));
    let (start, end) = match range {
        Some((loc, len)) => {
            let end = loc as usize + len as usize;
            if end > a.len() {
                objc::raise_exception(m, "NSRangeException", &format!("range {{{loc}, {len}}} out of bounds; string length {}", a.len()));
            }
            (loc as usize, end)
        }
        None => (0, a.len()),
    };
    let backwards = opts & 4 != 0;
    let anchored = opts & 8 != 0;
    if anchored {
        let i = if backwards { end.checked_sub(1)? } else { start };
        return (i >= start && i < end && super::charset::contains(m, set, a[i] as u32)).then_some(i);
    }
    let order: Vec<usize> = if backwards { (start..end).rev().collect() } else { (start..end).collect() };
    order.into_iter().find(|&i| super::charset::contains(m, set, a[i] as u32))
}

fn range_of_character_from_set_options(m: &mut Machine) {
    let (dest, (this, _sel, set, opts)): (GuestPtr, (Id, Sel, Id, u32)) = m.args_stret();
    let found = char_set_search(m, this, set, opts, None);
    range_result(m, dest, found, 1);
}

fn range_of_character_from_set_options_range(m: &mut Machine) {
    let (dest, (this, _sel, set, opts, loc, len)): (GuestPtr, (Id, Sel, Id, u32, u32, u32)) = m.args_stret();
    let found = char_set_search(m, this, set, opts, Some((loc, len)));
    range_result(m, dest, found, 1);
}

fn substring(m: &mut Machine, this: Id, from: usize, to: usize) -> Id {
    let u = utf16(&to_rust(m, this));
    if from > to || to > u.len() {
        objc::raise_exception(
            m,
            "NSRangeException",
            &format!("substring range {{{from}, {}}} out of bounds; string length {}", to.saturating_sub(from), u.len()),
        );
    }
    let s = from_utf16(&u[from..to]);
    immutable_result(m, &s)
}

fn substring_from_index(m: &mut Machine) {
    let (this, _sel, idx): (Id, Sel, u32) = m.args();
    let len = to_rust(m, this).encode_utf16().count();
    let r = substring(m, this, idx as usize, len);
    m.ret_u32(r);
}

fn substring_to_index(m: &mut Machine) {
    let (this, _sel, idx): (Id, Sel, u32) = m.args();
    let r = substring(m, this, 0, idx as usize);
    m.ret_u32(r);
}

fn substring_with_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let r = substring(m, this, loc as usize, (loc + len) as usize);
    m.ret_u32(r);
}

fn string_by_appending_string(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSString stringByAppendingString:]: nil argument");
    }
    let s = to_rust(m, this) + &to_rust(m, other);
    let r = immutable_result(m, &s);
    m.ret_u32(r);
}

fn string_by_appending_format(m: &mut Machine) {
    let (this, _sel, fmt, mut va): (Id, Sel, Id, VaList) = m.args();
    let extra = format_objc(m, fmt, &mut va);
    let s = to_rust(m, this) + &extra;
    let r = immutable_result(m, &s);
    m.ret_u32(r);
}

pub fn path_append(base: &str, comp: &str) -> String {
    if base.is_empty() {
        return comp.to_string();
    }
    if comp.is_empty() {
        return base.to_string();
    }
    format!("{}/{}", base.trim_end_matches('/'), comp.trim_start_matches('/'))
}

pub fn last_component(s: &str) -> String {
    let t = s.trim_end_matches('/');
    if t.is_empty() {
        return if s.starts_with('/') { "/".into() } else { String::new() };
    }
    t.rsplit('/').next().unwrap_or("").to_string()
}

pub fn path_extension(s: &str) -> String {
    let last = last_component(s);
    match last.rfind('.') {
        Some(i) if i > 0 => last[i + 1..].to_string(),
        _ => String::new(),
    }
}

pub fn deleting_extension(s: &str) -> String {
    let t = s.trim_end_matches('/');
    let last = last_component(t);
    match last.rfind('.') {
        Some(i) if i > 0 => t[..t.len() - (last.len() - i)].to_string(),
        _ => t.to_string(),
    }
}

pub fn deleting_last_component(s: &str) -> String {
    let t = s.trim_end_matches('/');
    match t.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => t[..i].to_string(),
        None => if s.starts_with('/') { "/".into() } else { String::new() },
    }
}

fn path_op(m: &mut Machine, f: fn(&str) -> String) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let r = immutable_result(m, &f(&s));
    m.ret_u32(r);
}

fn last_path_component(m: &mut Machine) {
    path_op(m, last_component)
}

fn path_extension_m(m: &mut Machine) {
    path_op(m, path_extension)
}

fn deleting_path_extension(m: &mut Machine) {
    path_op(m, deleting_extension)
}

fn deleting_last_path_component(m: &mut Machine) {
    path_op(m, deleting_last_component)
}

pub fn expand_tilde(m: &Machine, s: &str) -> String {
    let Some(rest) = s.strip_prefix('~') else {
        return s.to_string();
    };
    let (user, tail) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    if user.is_empty() || user == "mobile" {
        format!("{}{tail}", m.fs.guest_home().trim_end_matches('/'))
    } else {
        s.to_string()
    }
}

fn abbreviate_tilde(m: &Machine, s: &str) -> String {
    let home = m.fs.guest_home().trim_end_matches('/').to_string();
    match s.strip_prefix(&home) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
        _ => s.to_string(),
    }
}

fn expanding_tilde(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let r = expand_tilde(m, &s);
    let r = immutable_result(m, &r);
    m.ret_u32(r);
}

fn abbreviating_tilde(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let r = abbreviate_tilde(m, &s);
    let r = immutable_result(m, &r);
    m.ret_u32(r);
}

fn standardizing_path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let s = expand_tilde(m, &s);
    let r = if s.starts_with('/') {
        m.fs.normalize(&s)
    } else {
        s
    };
    let r = immutable_result(m, &r);
    m.ret_u32(r);
}

fn appending_path_component(m: &mut Machine) {
    let (this, _sel, comp): (Id, Sel, Id) = m.args();
    let a = to_rust(m, this);
    let b = to_rust(m, comp);
    let r = immutable_result(m, &path_append(&a, &b));
    m.ret_u32(r);
}

fn appending_path_extension(m: &mut Machine) {
    let (this, _sel, ext): (Id, Sel, Id) = m.args();
    let a = to_rust(m, this);
    let b = to_rust(m, ext);
    let r = immutable_result(m, &format!("{}.{b}", a.trim_end_matches('/')));
    m.ret_u32(r);
}

fn is_absolute_path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    m.ret_bool(s.starts_with('/') || s.starts_with('~'));
}

fn path_components(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let mut parts: Vec<String> = Vec::new();
    if s.starts_with('/') {
        parts.push("/".into());
    }
    parts.extend(s.split('/').filter(|p| !p.is_empty()).map(|p| p.to_string()));
    if s.len() > 1 && s.ends_with('/') {
        parts.push("/".into());
    }
    let items: Vec<Id> = parts.iter().map(|p| new_autoreleased(m, p)).collect();
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn components_separated_by_string(m: &mut Machine) {
    let (this, _sel, sep): (Id, Sel, Id) = m.args();
    let s = to_rust(m, this);
    let sep = to_rust(m, sep);
    let parts: Vec<String> = if sep.is_empty() {
        vec![s]
    } else {
        s.split(sep.as_str()).map(|p| p.to_string()).collect()
    };
    let items: Vec<Id> = parts.iter().map(|p| new_autoreleased(m, p)).collect();
    let a = super::array::new_mutable_array(m, &items);
    let r = objc::autorelease(m, a);
    m.ret_u32(r);
}

fn components_separated_by_charset(m: &mut Machine) {
    let (this, _sel, set): (Id, Sel, Id) = m.args();
    let s = to_rust(m, this);
    let mut parts = Vec::new();
    let mut cur: Vec<u16> = Vec::new();
    for u in utf16(&s) {
        if super::charset::contains(m, set, u as u32) {
            parts.push(from_utf16(&cur));
            cur.clear();
        } else {
            cur.push(u);
        }
    }
    parts.push(from_utf16(&cur));
    let items: Vec<Id> = parts.iter().map(|p| new_autoreleased(m, p)).collect();
    let a = super::array::new_mutable_array(m, &items);
    let r = objc::autorelease(m, a);
    m.ret_u32(r);
}

fn trimming_characters_in_set(m: &mut Machine) {
    let (this, _sel, set): (Id, Sel, Id) = m.args();
    let u = utf16(&to_rust(m, this));
    let mut a = 0;
    let mut b = u.len();
    while a < b && super::charset::contains(m, set, u[a] as u32) {
        a += 1;
    }
    while b > a && super::charset::contains(m, set, u[b - 1] as u32) {
        b -= 1;
    }
    let r = immutable_result(m, &from_utf16(&u[a..b]));
    m.ret_u32(r);
}

fn replacing_occurrences(m: &mut Machine) {
    let (this, _sel, target, repl): (Id, Sel, Id, Id) = m.args();
    let s = to_rust(m, this);
    let t = to_rust(m, target);
    let r = to_rust(m, repl);
    let out = if t.is_empty() { s } else { s.replace(&t, &r) };
    let o = immutable_result(m, &out);
    m.ret_u32(o);
}

fn replacing_occurrences_options_range(m: &mut Machine) {
    let (this, _sel, target, repl, opts, loc, len): (Id, Sel, Id, Id, u32, u32, u32) = m.args();
    let u = utf16(&to_rust(m, this));
    let t = utf16(&to_rust(m, target));
    let r = utf16(&to_rust(m, repl));
    let end = ((loc + len) as usize).min(u.len());
    let mut out: Vec<u16> = u[..loc as usize].to_vec();
    let mut i = loc as usize;
    while i < end {
        match find_range(&u, &t, opts & (NS_CASE_INSENSITIVE), i, end) {
            Some(p) => {
                out.extend_from_slice(&u[i..p]);
                out.extend_from_slice(&r);
                i = p + t.len();
            }
            None => {
                out.extend_from_slice(&u[i..end]);
                i = end;
            }
        }
    }
    out.extend_from_slice(&u[end..]);
    let o = immutable_result(m, &from_utf16(&out));
    m.ret_u32(o);
}

fn replacing_characters_in_range(m: &mut Machine) {
    let (this, _sel, loc, len, repl): (Id, Sel, u32, u32, Id) = m.args();
    let mut u = utf16(&to_rust(m, this));
    let r = utf16(&to_rust(m, repl));
    let end = (loc + len) as usize;
    if end > u.len() {
        objc::raise_exception(m, "NSRangeException", "stringByReplacingCharactersInRange: out of bounds");
    }
    u.splice(loc as usize..end, r);
    let o = immutable_result(m, &from_utf16(&u));
    m.ret_u32(o);
}

fn lowercase(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this).to_lowercase();
    let r = immutable_result(m, &s);
    m.ret_u32(r);
}

fn uppercase(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this).to_uppercase();
    let r = immutable_result(m, &s);
    m.ret_u32(r);
}

fn capitalized(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let out = super::string_locale::capitalize(&s, "");
    let r = immutable_result(m, &out);
    m.ret_u32(r);
}

fn numeric_prefix(s: &str) -> &str {
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    &t[..i]
}

fn int_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let v: i64 = numeric_prefix(&s).parse().unwrap_or(0);
    m.ret_i32(v.clamp(i32::MIN as i64, i32::MAX as i64) as i32);
}

fn long_long_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let v: i64 = numeric_prefix(&s).parse().unwrap_or(0);
    m.ret_u64(v as u64);
}

fn double_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let (v, _) = crate::libc::parse_float_prefix(s.as_bytes());
    m.ret_f64(v);
}

fn float_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let (v, _) = crate::libc::parse_float_prefix(s.as_bytes());
    m.ret_f32(v as f32);
}

fn bool_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let t = s.trim_start().trim_start_matches(['+', '-']).trim_start_matches('0');
    let r = matches!(t.chars().next(), Some('Y' | 'y' | 'T' | 't' | '1'..='9'));
    m.ret_bool(r);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let cls = isa(m, this);
    if is_mutable_class(m, cls) {
        let s = to_rust(m, this);
        let r = new_string(m, &s);
        m.ret_u32(r);
    } else {
        let r = objc::retain(m, this);
        m.ret_u32(r);
    }
}

fn mutable_copy_with_zone(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let s = to_rust(m, this);
    let r = new_mutable_string(m, &s);
    m.ret_u32(r);
}

fn percent_escapes(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"!$&'()*+,-./:;=?@_~#".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn unescape_percent(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn adding_percent_escapes(m: &mut Machine) {
    let (this, _sel, _enc): (Id, Sel, u32) = m.args();
    let s = to_rust(m, this);
    let r = immutable_result(m, &percent_escapes(&s));
    m.ret_u32(r);
}

fn replacing_percent_escapes(m: &mut Machine) {
    let (this, _sel, _enc): (Id, Sel, u32) = m.args();
    let s = to_rust(m, this);
    let r = match unescape_percent(&s) {
        Some(u) => immutable_result(m, &u),
        None => 0,
    };
    m.ret_u32(r);
}

fn file_system_representation(m: &mut Machine) {
    utf8_string(m)
}

fn get_file_system_representation(m: &mut Machine) {
    let (this, _sel, buf, max): (Id, Sel, GuestPtr, u32) = m.args();
    let s = to_rust(m, this);
    let bytes = s.as_bytes();
    if s.is_empty() || bytes.contains(&0) || bytes.len() as u32 + 1 > max {
        m.ret_bool(false);
        return;
    }
    m.mem_mut().write_cstr(buf, bytes);
    m.ret_bool(true);
}

fn mutable_append_string(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let s = to_rust(m, this) + &to_rust(m, other);
    set_contents(m, this, s);
}

fn mutable_append_format(m: &mut Machine) {
    let (this, _sel, fmt, mut va): (Id, Sel, Id, VaList) = m.args();
    let extra = format_objc(m, fmt, &mut va);
    let s = to_rust(m, this) + &extra;
    set_contents(m, this, s);
}

fn mutable_set_string(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let s = to_rust(m, other);
    set_contents(m, this, s);
}

fn mutable_insert_string(m: &mut Machine) {
    let (this, _sel, other, idx): (Id, Sel, Id, u32) = m.args();
    let mut u = utf16(&to_rust(m, this));
    let o = utf16(&to_rust(m, other));
    if idx as usize > u.len() {
        objc::raise_exception(m, "NSRangeException", "-[NSMutableString insertString:atIndex:]: Range or index out of bounds");
    }
    u.splice(idx as usize..idx as usize, o);
    set_contents(m, this, from_utf16(&u));
}

fn mutable_delete_characters(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let mut u = utf16(&to_rust(m, this));
    if (loc + len) as usize > u.len() {
        objc::raise_exception(m, "NSRangeException", "-[NSMutableString deleteCharactersInRange:]: Range or index out of bounds");
    }
    u.drain(loc as usize..(loc + len) as usize);
    set_contents(m, this, from_utf16(&u));
}

fn mutable_replace_characters(m: &mut Machine) {
    let (this, _sel, loc, len, other): (Id, Sel, u32, u32, Id) = m.args();
    let mut u = utf16(&to_rust(m, this));
    let o = utf16(&to_rust(m, other));
    if (loc + len) as usize > u.len() {
        objc::raise_exception(m, "NSRangeException", "-[NSMutableString replaceCharactersInRange:withString:]: Range or index out of bounds");
    }
    u.splice(loc as usize..(loc + len) as usize, o);
    set_contents(m, this, from_utf16(&u));
}

fn mutable_replace_occurrences(m: &mut Machine) {
    let (this, _sel, target, repl, opts, loc, len): (Id, Sel, Id, Id, u32, u32, u32) = m.args();
    let u = utf16(&to_rust(m, this));
    let t = utf16(&to_rust(m, target));
    let r = utf16(&to_rust(m, repl));
    let end = ((loc + len) as usize).min(u.len());
    let mut out: Vec<u16> = u[..loc as usize].to_vec();
    let mut i = loc as usize;
    let mut count = 0;
    while i < end {
        match find_range(&u, &t, opts & NS_CASE_INSENSITIVE, i, end) {
            Some(p) => {
                out.extend_from_slice(&u[i..p]);
                out.extend_from_slice(&r);
                i = p + t.len();
                count += 1;
            }
            None => {
                out.extend_from_slice(&u[i..end]);
                i = end;
            }
        }
    }
    out.extend_from_slice(&u[end..]);
    set_contents(m, this, from_utf16(&out));
    m.ret_u32(count);
}

fn string_with_capacity(m: &mut Machine) {
    let (cls, _sel, _cap): (Class, Sel, u32) = m.args();
    let r = make_result(m, cls, "");
    m.ret_u32(r);
}

fn init_with_capacity(m: &mut Machine) {
    let (this, _sel, _cap): (Id, Sel, u32) = m.args();
    let r = init_in_place(m, this, String::new());
    m.ret_u32(r);
}

fn string_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<StringData>(this).and_then(|d| d.cstr) {
        m.heap.free(p);
    }
    free_object(m, this);
}

fn constant_retain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn constant_release(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn constant_retain_count(m: &mut Machine) {
    m.ret_u32(u32::MAX);
}

fn encode_char(c: char, enc: u32) -> Option<Vec<u8>> {
    let mut b = [0u16; 2];
    match enc {
        4 => Some(c.to_string().into_bytes()),
        1 | 7 => ((c as u32) < 0x80).then(|| vec![c as u8]),
        5 | 12 | 30 => ((c as u32) < 0x100).then(|| vec![c as u8]),
        10 | 0x9400_0100 => Some(c.encode_utf16(&mut b).iter().flat_map(|u| u.to_le_bytes()).collect()),
        0x9000_0100 => Some(c.encode_utf16(&mut b).iter().flat_map(|u| u.to_be_bytes()).collect()),
        0x8c00_0100 | 0x9c00_0100 => Some((c as u32).to_le_bytes().to_vec()),
        0x9800_0100 => Some((c as u32).to_be_bytes().to_vec()),
        _ => None,
    }
}

fn get_bytes_full(m: &mut Machine) {
    let (this, _sel, buf, max, used, enc, opts, loc, len, remaining): (Id, Sel, GuestPtr, u32, GuestPtr, u32, u32, u32, u32, GuestPtr) = m.args();
    let units = utf16(&to_rust(m, this));
    let end = (loc as usize + len as usize).min(units.len());
    let lossy = opts & 1 != 0;
    let mut out: Vec<u8> = Vec::new();
    let mut i = (loc as usize).min(units.len());
    let mut converted = 0;
    while i < end {
        let (c, step) = match char::decode_utf16(units[i..end].iter().copied()).next() {
            Some(Ok(c)) => (c, c.len_utf16()),
            _ => ('\u{fffd}', 1),
        };
        let bytes = match encode_char(c, enc) {
            Some(b) => b,
            None if lossy => vec![b'?'],
            None => break,
        };
        if buf != 0 && out.len() + bytes.len() > max as usize {
            break;
        }
        out.extend_from_slice(&bytes);
        i += step;
        converted += 1;
    }
    if buf != 0 {
        m.mem_mut().write_bytes(buf, &out);
    }
    if used != 0 {
        m.mem_mut().write_u32(used, out.len() as u32);
    }
    if remaining != 0 {
        m.mem_mut().write_u32(remaining, i as u32);
        m.mem_mut().write_u32(remaining + 4, (end - i) as u32);
    }
    m.ret_bool(converted > 0 || len == 0);
}

const STRING_INSTANCE_METHODS: &[(&str, crate::HostFn)] = &[
    ("getBytes:maxLength:usedLength:encoding:options:range:remainingRange:", get_bytes_full),
    ("initWithCoder:", super::coder::string_init_with_coder),
    ("init", init),
    ("dealloc", string_dealloc),
    ("initWithFormat:", init_with_format),
    ("initWithFormat:arguments:", init_with_format_arguments),
    ("initWithUTF8String:", init_with_utf8),
    ("initWithCString:encoding:", init_with_cstring_encoding),
    ("initWithBytes:length:encoding:", init_with_bytes_length_encoding),
    ("initWithData:encoding:", init_with_data_encoding),
    ("initWithCharacters:length:", init_with_characters_length),
    ("initWithString:", init_with_string),
    ("initWithContentsOfFile:encoding:error:", init_with_contents_of_file_encoding),
    ("initWithContentsOfFile:", init_with_contents_of_file),
    ("writeToFile:atomically:encoding:error:", write_to_file),
    ("length", length),
    ("characterAtIndex:", character_at_index),
    ("getCharacters:range:", get_characters_range),
    ("getCharacters:", get_characters),
    ("UTF8String", utf8_string),
    ("cStringUsingEncoding:", cstring_using_encoding),
    ("getCString:maxLength:encoding:", get_cstring_max_length_encoding),
    ("getCString:", get_cstring),
    ("lengthOfBytesUsingEncoding:", length_of_bytes),
    ("maximumLengthOfBytesUsingEncoding:", maximum_length_of_bytes),
    ("dataUsingEncoding:", data_using_encoding),
    ("dataUsingEncoding:allowLossyConversion:", data_using_encoding_lossy),
    ("isEqualToString:", is_equal_to_string),
    ("isEqual:", is_equal),
    ("hash", hash),
    ("compare:", compare),
    ("compare:options:", compare_options),
    ("caseInsensitiveCompare:", case_insensitive_compare),
    ("localizedCompare:", compare),
    ("localizedCaseInsensitiveCompare:", case_insensitive_compare),
    ("localizedStandardCompare:", localized_standard_compare),
    ("hasPrefix:", has_prefix),
    ("hasSuffix:", has_suffix),
    ("rangeOfString:", range_of_string),
    ("rangeOfString:options:", range_of_string_options),
    ("rangeOfString:options:range:", range_of_string_options_range),
    ("rangeOfCharacterFromSet:", range_of_character_from_set),
    ("rangeOfCharacterFromSet:options:", range_of_character_from_set_options),
    ("rangeOfCharacterFromSet:options:range:", range_of_character_from_set_options_range),
    ("substringFromIndex:", substring_from_index),
    ("substringToIndex:", substring_to_index),
    ("substringWithRange:", substring_with_range),
    ("stringByAppendingString:", string_by_appending_string),
    ("stringByAppendingFormat:", string_by_appending_format),
    ("stringByAppendingPathComponent:", appending_path_component),
    ("stringByAppendingPathExtension:", appending_path_extension),
    ("stringByDeletingLastPathComponent", deleting_last_path_component),
    ("stringByDeletingPathExtension", deleting_path_extension),
    ("stringByStandardizingPath", standardizing_path),
    ("stringByExpandingTildeInPath", expanding_tilde),
    ("stringByAbbreviatingWithTildeInPath", abbreviating_tilde),
    ("lastPathComponent", last_path_component),
    ("pathExtension", path_extension_m),
    ("pathComponents", path_components),
    ("isAbsolutePath", is_absolute_path),
    ("componentsSeparatedByString:", components_separated_by_string),
    ("componentsSeparatedByCharactersInSet:", components_separated_by_charset),
    ("stringByTrimmingCharactersInSet:", trimming_characters_in_set),
    ("stringByReplacingOccurrencesOfString:withString:", replacing_occurrences),
    (
        "stringByReplacingOccurrencesOfString:withString:options:range:",
        replacing_occurrences_options_range,
    ),
    ("stringByReplacingCharactersInRange:withString:", replacing_characters_in_range),
    ("lowercaseString", lowercase),
    ("uppercaseString", uppercase),
    ("capitalizedString", capitalized),
    ("intValue", int_value),
    ("integerValue", int_value),
    ("longLongValue", long_long_value),
    ("doubleValue", double_value),
    ("floatValue", float_value),
    ("boolValue", bool_value),
    ("description", description),
    ("copyWithZone:", copy_with_zone),
    ("mutableCopyWithZone:", mutable_copy_with_zone),
    ("stringByAddingPercentEscapesUsingEncoding:", adding_percent_escapes),
    ("stringByReplacingPercentEscapesUsingEncoding:", replacing_percent_escapes),
    ("fileSystemRepresentation", file_system_representation),
    ("getFileSystemRepresentation:maxLength:", get_file_system_representation),
    ("sizeWithFont:", crate::uikit::strings::size_with_font),
    ("sizeWithFont:constrainedToSize:", crate::uikit::strings::size_with_font_constrained),
    (
        "sizeWithFont:constrainedToSize:lineBreakMode:",
        crate::uikit::strings::size_with_font_constrained,
    ),
    ("sizeWithFont:forWidth:lineBreakMode:", crate::uikit::strings::size_with_font_for_width),
    (
        "sizeWithFont:minFontSize:actualFontSize:forWidth:lineBreakMode:",
        crate::uikit::strings::size_with_font_min_size,
    ),
    (
        "drawAtPoint:forWidth:withFont:minFontSize:actualFontSize:lineBreakMode:baselineAdjustment:",
        crate::uikit::strings::draw_at_point_for_width_min_size,
    ),
    ("drawAtPoint:withFont:", crate::uikit::strings::draw_at_point_with_font),
    ("drawAtPoint:forWidth:withFont:lineBreakMode:", crate::uikit::strings::draw_at_point_for_width),
    (
        "drawAtPoint:forWidth:withFont:fontSize:lineBreakMode:baselineAdjustment:",
        crate::uikit::strings::draw_at_point_for_width_font_size,
    ),
    ("sizeWithAttributes:", crate::uikit::strings::size_with_attributes),
    ("boundingRectWithSize:options:attributes:context:", crate::uikit::strings::bounding_rect_with_size),
    ("drawAtPoint:withAttributes:", crate::uikit::strings::draw_at_point_with_attributes),
    ("drawInRect:withAttributes:", crate::uikit::strings::draw_in_rect_with_attributes),
    ("drawInRect:withFont:", crate::uikit::strings::draw_in_rect_with_font),
    ("drawInRect:withFont:lineBreakMode:", crate::uikit::strings::draw_in_rect_with_font_mode),
    (
        "drawInRect:withFont:lineBreakMode:alignment:",
        crate::uikit::strings::draw_in_rect_with_font_aligned,
    ),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSString",
        superclass: Some("NSObject"),
        class_methods: &[
            ("alloc", alloc),
            ("allocWithZone:", alloc),
            ("string", string),
            ("stringWithFormat:", string_with_format),
            ("stringWithUTF8String:", string_with_utf8),
            ("stringWithCString:encoding:", string_with_cstring_encoding),
            ("stringWithCString:", string_with_cstring),
            ("stringWithCString:length:", string_with_cstring_length),
            ("stringWithCharacters:length:", string_with_characters_length),
            ("stringWithString:", string_with_string),
            ("stringWithContentsOfFile:encoding:error:", string_with_contents_of_file_encoding),
            ("stringWithContentsOfFile:", string_with_contents_of_file),
        ],
        instance_methods: STRING_INSTANCE_METHODS,
    },
    ClassTemplate {
        name: "NSMutableString",
        superclass: Some("NSString"),
        class_methods: &[("stringWithCapacity:", string_with_capacity)],
        instance_methods: &[
            ("initWithCapacity:", init_with_capacity),
            ("appendString:", mutable_append_string),
            ("appendFormat:", mutable_append_format),
            ("setString:", mutable_set_string),
            ("insertString:atIndex:", mutable_insert_string),
            ("deleteCharactersInRange:", mutable_delete_characters),
            ("replaceCharactersInRange:withString:", mutable_replace_characters),
            (
                "replaceOccurrencesOfString:withString:options:range:",
                mutable_replace_occurrences,
            ),
        ],
    },
    ClassTemplate {
        name: "NSLocalizableString",
        superclass: Some("NSString"),
        class_methods: &[],
        instance_methods: &[("initWithCoder:", super::coder::localizable_string_init_with_coder)],
    },
    ClassTemplate {
        name: "__NSCFConstantString",
        superclass: Some("NSString"),
        class_methods: &[],
        instance_methods: &[
            ("retain", constant_retain),
            ("release", constant_release),
            ("autorelease", constant_retain),
            ("retainCount", constant_retain_count),
            ("dealloc", constant_release),
        ],
    },
];

fn string_path_with_components(m: &mut Machine) {
    let (_cls, _sel, comps): (Class, Sel, Id) = m.args();
    let items = super::array::items_of(m, comps);
    let mut out = String::new();
    for it in items {
        let c = to_rust(m, it);
        if c.is_empty() {
            continue;
        }
        if c == "/" && out.is_empty() {
            out.push('/');
            continue;
        }
        out = if out.is_empty() { c.trim_end_matches('/').to_string() } else { path_append(&out, c.trim_matches('/')) };
    }
    let r = new_autoreleased(m, &out);
    m.ret_u32(r);
}

fn adding_percent_encoding_allowed(m: &mut Machine) {
    let (this, _sel, set): (Id, Sel, Id) = m.args();
    let s = to_rust(m, this);
    let mut out = String::new();
    for c in s.chars() {
        if super::charset::contains(m, set, c as u32) {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    let r = new_autoreleased(m, &out);
    m.ret_u32(r);
}

fn localized_string_with_format(m: &mut Machine) {
    let (cls, _sel, fmt, mut va): (Class, Sel, Id, VaList) = m.args();
    let s = format_objc(m, fmt, &mut va);
    let r = make_result(m, cls, &s);
    m.ret_u32(r);
}

pub fn text_block_bounds(u: &[u16], loc: usize, len: usize, paragraph: bool) -> (usize, usize, usize) {
    let n = u.len();
    let sep = |c: u16| c == 0x0a || c == 0x0d || c == 0x2029 || (!paragraph && (c == 0x85 || c == 0x2028));
    let mut s = loc.min(n);
    if s > 0 && s < n && u[s - 1] == 0x0d && u[s] == 0x0a {
        s -= 1;
    }
    while s > 0 && !sep(u[s - 1]) {
        s -= 1;
    }
    let mut k = if len > 0 { loc + len - 1 } else { loc }.min(n);
    while k < n && !sep(u[k]) {
        k += 1;
    }
    if k >= n {
        return (s, n, n);
    }
    let contents_end = if u[k] == 0x0a && k > 0 && u[k - 1] == 0x0d { k - 1 } else { k };
    let end = if u[k] == 0x0d && k + 1 < n && u[k + 1] == 0x0a { k + 2 } else { k + 1 };
    (s, end, contents_end)
}

fn block_bounds(m: &mut Machine, this: Id, loc: u32, len: u32, paragraph: bool, what: &str) -> (usize, usize, usize) {
    let u = utf16(&to_rust(m, this));
    if loc as u64 + len as u64 > u.len() as u64 {
        objc::raise_exception(m, "NSRangeException", &format!("-[NSString {what}]: Range {{{loc}, {len}}} out of bounds; string length {}", u.len()));
    }
    text_block_bounds(&u, loc as usize, len as usize, paragraph)
}

fn write_bounds(m: &mut Machine, ptrs: [GuestPtr; 3], b: (usize, usize, usize)) {
    for (p, v) in ptrs.into_iter().zip([b.0, b.1, b.2]) {
        if p != 0 {
            m.mem_mut().write_u32(p, v as u32);
        }
    }
}

fn get_line_start(m: &mut Machine) {
    let (this, _sel, start, end, contents_end, loc, len): (Id, Sel, GuestPtr, GuestPtr, GuestPtr, u32, u32) = m.args();
    let b = block_bounds(m, this, loc, len, false, "getLineStart:end:contentsEnd:forRange:");
    write_bounds(m, [start, end, contents_end], b);
}

fn get_paragraph_start(m: &mut Machine) {
    let (this, _sel, start, end, contents_end, loc, len): (Id, Sel, GuestPtr, GuestPtr, GuestPtr, u32, u32) = m.args();
    let b = block_bounds(m, this, loc, len, true, "getParagraphStart:end:contentsEnd:forRange:");
    write_bounds(m, [start, end, contents_end], b);
}

fn line_range_for_range(m: &mut Machine) {
    let (dest, (this, _sel, loc, len)): (GuestPtr, (Id, Sel, u32, u32)) = m.args_stret();
    let (s, e, _) = block_bounds(m, this, loc, len, false, "lineRangeForRange:");
    m.ret_words(dest, &[s as u32, (e - s) as u32]);
}

fn paragraph_range_for_range(m: &mut Machine) {
    let (dest, (this, _sel, loc, len)): (GuestPtr, (Id, Sel, u32, u32)) = m.args_stret();
    let (s, e, _) = block_bounds(m, this, loc, len, true, "paragraphRangeForRange:");
    m.ret_words(dest, &[s as u32, (e - s) as u32]);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSString",
        class_methods: &[("localizedStringWithFormat:", localized_string_with_format)],
        instance_methods: &[
            ("stringByAddingPercentEncodingWithAllowedCharacters:", adding_percent_encoding_allowed),
            ("propertyList", super::plist::string_property_list),
            ("propertyListFromStringsFileFormat", super::plist::string_property_list_from_strings),
            ("getLineStart:end:contentsEnd:forRange:", get_line_start),
            ("getParagraphStart:end:contentsEnd:forRange:", get_paragraph_start),
            ("lineRangeForRange:", line_range_for_range),
            ("paragraphRangeForRange:", paragraph_range_for_range),
        ],
    },
    CategoryTemplate { class: "NSString", class_methods: &[("pathWithComponents:", string_path_with_components)], instance_methods: &[] },
    CategoryTemplate {
        class: "NSString",
        class_methods: &[
            ("stringWithContentsOfURL:encoding:error:", string_with_url_encoding),
            ("stringWithContentsOfURL:usedEncoding:error:", string_with_url_used_encoding),
            ("stringWithContentsOfURL:", string_with_url),
            ("stringWithContentsOfFile:usedEncoding:error:", string_with_file_used_encoding),
        ],
        instance_methods: &[
            ("initWithContentsOfURL:", init_with_url),
            ("initWithContentsOfURL:usedEncoding:error:", init_with_url_used_encoding),
            ("stringsByAppendingPaths:", strings_by_appending_paths),
            ("completePathIntoString:caseSensitive:matchesIntoArray:filterTypes:", complete_path),
            ("precomposedStringWithCanonicalMapping", precomposed_canonical),
            ("decomposedStringWithCanonicalMapping", decomposed_canonical),
            ("precomposedStringWithCompatibilityMapping", precomposed_compatibility),
            ("decomposedStringWithCompatibilityMapping", decomposed_compatibility),
            ("cString", c_string),
            ("compare:options:range:", compare_options_range),
            ("compare:options:range:locale:", compare_options_range_locale),
            ("initWithContentsOfFile:usedEncoding:error:", init_with_file_used_encoding),
            ("initWithContentsOfURL:encoding:error:", init_with_url_encoding),
        ],
    },
    CategoryTemplate { class: "NSString", class_methods: &[], instance_methods: &[("canBeConvertedToEncoding:", string_can_convert), ("writeToURL:atomically:encoding:error:", string_write_url)] },
    CategoryTemplate {
        class: "NSString",
        class_methods: &[("stringWithFileSystemRepresentation:length:", string_with_fs_representation)],
        instance_methods: &[
            ("containsString:", string_contains),
            ("rangeOfComposedCharacterSequenceAtIndex:", composed_at_index),
            ("rangeOfComposedCharacterSequencesForRange:", composed_for_range),
            ("enumerateLinesUsingBlock:", string_enumerate_lines),
            ("enumerateSubstringsInRange:options:usingBlock:", string_enumerate_substrings),
            ("stringByRemovingPercentEncoding", string_removing_percent),
            ("stringByResolvingSymlinksInPath", string_resolving_symlinks),
            ("lowercaseStringWithLocale:", super::string_locale::lowercase_locale),
        ],
    },
    CategoryTemplate {
        class: "NSString",
        class_methods: &[("defaultCStringEncoding", default_cstring_encoding)],
        instance_methods: &[
            ("initWithCString:", init_with_cstring),
            ("initWithBytesNoCopy:length:encoding:freeWhenDone:", init_with_bytes_no_copy),
            ("initWithCharactersNoCopy:length:freeWhenDone:", init_with_characters_no_copy),
            ("stringByPaddingToLength:withString:startingAtIndex:", padding),
        ],
    },
];

fn c_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "UTF8String", &[]);
    m.ret_u32(r);
}

fn compare_options_range(m: &mut Machine) {
    let (this, _sel, other, opts, loc, len): (Id, Sel, Id, u32, u32, u32) = m.args();
    let sub = msg(m, this, "substringWithRange:", &[loc, len]);
    let r = msg(m, sub, "compare:options:", &[other, opts]);
    m.ret_u32(r);
}

fn compare_options_range_locale(m: &mut Machine) {
    let (this, _sel, other, opts, loc, len, _locale): (Id, Sel, Id, u32, u32, u32, Id) = m.args();
    let r = msg(m, this, "compare:options:range:", &[other, opts, loc, len]);
    m.ret_u32(r);
}

fn read_with_detected_encoding(m: &mut Machine, this: Id, path: Id, used: GuestPtr, err: GuestPtr) -> Id {
    let p = to_rust(m, path);
    let bytes = m.fs.resolve(&p).and_then(|h| std::fs::read(h.host).ok());
    let enc = match bytes.as_deref() {
        Some([0xff, 0xfe, ..]) | Some([0xfe, 0xff, ..]) => 10,
        Some(b) if std::str::from_utf8(b).is_ok() => 4,
        Some(_) => 5,
        None => 4,
    };
    let r = msg(m, this, "initWithContentsOfFile:encoding:error:", &[path, enc, err]);
    if r != NIL && used != 0 {
        m.mem_mut().write_u32(used, enc);
    }
    r
}

fn string_with_file_used_encoding(m: &mut Machine) {
    let (cls, _sel, path, used, err): (Class, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let r = read_with_detected_encoding(m, o, path, used, err);
    let r = if r == NIL { NIL } else { objc::autorelease(m, r) };
    m.ret_u32(r);
}

fn normalized(m: &mut Machine, form: fn(&str) -> String) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let r = new_autoreleased(m, &form(&s));
    m.ret_u32(r);
}

fn precomposed_canonical(m: &mut Machine) {
    normalized(m, |s| unicode_normalization::UnicodeNormalization::nfc(s).collect())
}

fn decomposed_canonical(m: &mut Machine) {
    normalized(m, |s| unicode_normalization::UnicodeNormalization::nfd(s).collect())
}

fn precomposed_compatibility(m: &mut Machine) {
    normalized(m, |s| unicode_normalization::UnicodeNormalization::nfkc(s).collect())
}

fn decomposed_compatibility(m: &mut Machine) {
    normalized(m, |s| unicode_normalization::UnicodeNormalization::nfkd(s).collect())
}

fn init_with_file_used_encoding(m: &mut Machine) {
    let (this, _sel, path, used, err): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let r = read_with_detected_encoding(m, this, path, used, err);
    m.ret_u32(r);
}

enum UrlSource {
    File(Id),
    Bytes(Vec<u8>),
    Failed,
    Blocked,
}

fn url_source(m: &mut Machine, url: Id, err: GuestPtr) -> UrlSource {
    match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => UrlSource::Blocked,
        crate::net::urlconn::Contents::Done(Ok(b)) => UrlSource::Bytes(b),
        crate::net::urlconn::Contents::Done(Err(f)) => {
            if err != 0 {
                let e = crate::net::urlconn::error_object(m, &f);
                m.mem_mut().write_u32(err, e);
            }
            UrlSource::Failed
        }
        crate::net::urlconn::Contents::NotRemote => match url_path_or_error(m, url, err) {
            Some(p) => UrlSource::File(p),
            None => UrlSource::Failed,
        },
    }
}

fn string_from_bytes(m: &mut Machine, this: Id, bytes: &[u8], enc: u32, err: GuestPtr) -> Id {
    let d = super::data::new_data_autoreleased(m, bytes);
    let r = msg(m, this, "initWithData:encoding:", &[d, enc]);
    if r == NIL && err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", 261, "The file couldn\u{2019}t be opened using the specified text encoding.");
        m.mem_mut().write_u32(err, e);
    }
    r
}

fn url_path_or_error(m: &mut Machine, url: Id, err: GuestPtr) -> Option<Id> {
    let s = super::url::url_string(m, url);
    if s.starts_with("file:") {
        return Some(msg(m, url, "path", &[]));
    }
    if err != 0 {
        let e = super::error::new_error(m, "NSURLErrorDomain", -1009, "The Internet connection appears to be offline.");
        m.mem_mut().write_u32(err, e);
    }
    None
}

fn string_with_url_encoding(m: &mut Machine) {
    let (cls, _sel, url, enc, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    let r = match url_source(m, url, err) {
        UrlSource::Blocked => return,
        UrlSource::File(p) => msg(m, cls, "stringWithContentsOfFile:encoding:error:", &[p, enc, err]),
        UrlSource::Bytes(b) => {
            let o = msg(m, cls, "alloc", &[]);
            let r = string_from_bytes(m, o, &b, enc, err);
            if r == NIL { NIL } else { objc::autorelease(m, r) }
        }
        UrlSource::Failed => NIL,
    };
    m.ret_u32(r);
}

fn string_with_url_used_encoding(m: &mut Machine) {
    let (cls, _sel, url, used, err): (Class, Sel, Id, GuestPtr, GuestPtr) = m.args();
    if let Some(r) = url_used_encoding(m, cls, url, used, err) {
        m.ret_u32(r);
    }
}

fn string_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    if let Some(r) = url_used_encoding(m, cls, url, 0, 0) {
        m.ret_u32(r);
    }
}

fn init_with_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let cls = objc::isa(m, this);
    let Some(r) = url_used_encoding(m, cls, url, 0, 0) else { return };
    objc::release(m, this);
    let r = objc::retain(m, r);
    m.ret_u32(r);
}

fn init_with_url_used_encoding(m: &mut Machine) {
    let (this, _sel, url, used, err): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let cls = objc::isa(m, this);
    let Some(r) = url_used_encoding(m, cls, url, used, err) else { return };
    objc::release(m, this);
    let r = objc::retain(m, r);
    m.ret_u32(r);
}

fn strings_by_appending_paths(m: &mut Machine) {
    let (this, _sel, paths): (Id, Sel, Id) = m.args();
    let base = to_rust(m, this);
    let items = super::array::items_of(m, paths);
    let mut out = Vec::new();
    for p in items {
        let comp = to_rust(m, p);
        let s = new_autoreleased(m, &path_append(&base, &comp));
        out.push(s);
    }
    let r = super::array::new_array_autoreleased(m, &out);
    m.ret_u32(r);
}

fn complete_path(m: &mut Machine) {
    let (this, _sel, out_name, case_sensitive, out_array, filter): (Id, Sel, GuestPtr, bool, GuestPtr, Id) = m.args();
    let expanded = msg(m, this, "stringByExpandingTildeInPath", &[]);
    let path = to_rust(m, expanded);
    let (dir, prefix) = match path.rfind('/') {
        Some(i) => (path[..=i].to_string(), path[i + 1..].to_string()),
        None => (String::new(), path.clone()),
    };
    let fm = objc::msg_class(m, "NSFileManager", "defaultManager", &[]);
    let listed = if dir.is_empty() { msg(m, fm, "currentDirectoryPath", &[]) } else { new_autoreleased(m, &dir) };
    let names = msg(m, fm, "contentsOfDirectoryAtPath:error:", &[listed, 0]);
    let types: Vec<String> = super::array::items_of(m, filter).into_iter().map(|t| to_rust(m, t)).collect();
    let fold = |s: &str| if case_sensitive { s.to_string() } else { s.to_lowercase() };
    let want = fold(&prefix);
    let mut found: Vec<String> = super::array::items_of(m, names)
        .into_iter()
        .map(|n| to_rust(m, n))
        .filter(|n| fold(n).starts_with(&want))
        .filter(|n| types.is_empty() || n.rsplit_once('.').is_some_and(|(_, ext)| types.iter().any(|t| t == ext)))
        .map(|n| format!("{dir}{n}"))
        .collect();
    found.sort();
    if let (Some(first), true) = (found.first(), out_name != 0) {
        let units = utf16(first);
        let opts = if case_sensitive { NS_LITERAL } else { NS_CASE_INSENSITIVE };
        let common = found.iter().skip(1).fold(units.len(), |n, other| n.min(super::string_locale::common_prefix_len(&units[..n], &utf16(other), opts)));
        let name = new_autoreleased(m, &from_utf16(&units[..common]));
        m.mem_mut().write_u32(out_name, name);
    }
    if out_array != 0 {
        let items: Vec<Id> = found.iter().map(|p| new_autoreleased(m, p)).collect();
        let a = super::array::new_array_autoreleased(m, &items);
        m.mem_mut().write_u32(out_array, a);
    }
    m.ret_u32(found.len() as u32);
}

fn url_used_encoding(m: &mut Machine, cls: Class, url: Id, used: GuestPtr, err: GuestPtr) -> Option<Id> {
    let source = match url_source(m, url, err) {
        UrlSource::Blocked => return None,
        UrlSource::File(p) => Some(p),
        UrlSource::Bytes(b) => {
            let enc = if std::str::from_utf8(&b).is_ok() { 4 } else { 5 };
            let o = msg(m, cls, "alloc", &[]);
            let r = string_from_bytes(m, o, &b, enc, err);
            if r != NIL && used != 0 {
                m.mem_mut().write_u32(used, enc);
            }
            return Some(if r == NIL { NIL } else { objc::autorelease(m, r) });
        }
        UrlSource::Failed => None,
    };
    Some(match source {
        Some(p) => {
            let o = msg(m, cls, "alloc", &[]);
            let r = read_with_detected_encoding(m, o, p, used, err);
            if r == NIL { NIL } else { objc::autorelease(m, r) }
        }
        None => NIL,
    })
}

fn init_with_url_encoding(m: &mut Machine) {
    let (this, _sel, url, enc, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let r = match url_source(m, url, err) {
        UrlSource::Blocked => return,
        UrlSource::File(p) => msg(m, this, "initWithContentsOfFile:encoding:error:", &[p, enc, err]),
        UrlSource::Bytes(b) => string_from_bytes(m, this, &b, enc, err),
        UrlSource::Failed => {
            objc::release(m, this);
            NIL
        }
    };
    m.ret_u32(r);
}

fn string_write_url(m: &mut Machine) {
    let (this, _sel, url, atomic, enc, err): (Id, Sel, Id, u32, u32, GuestPtr) = m.args();
    let p = file_path(m, url, "writeToURL:atomically:encoding:error:");
    let r = msg(m, this, "writeToFile:atomically:encoding:error:", &[p, atomic & 0xff, enc, err]);
    m.ret_bool(r & 0xff != 0);
}

fn string_can_convert(m: &mut Machine) {
    let (this, _sel, enc): (Id, Sel, u32) = m.args();
    let t = to_rust(m, this);
    let ok = match enc {
        1 => t.is_ascii(),
        5 | 12 => t.chars().all(|c| (c as u32) < 0x100),
        4 | 7 | 10 | 0x9000_0100 | 0x9400_0100 | 0x8c00_0100 | 0x9800_0100 | 0x9c00_0100 => true,
        30 => {
            let probe = new_autoreleased(m, &t);
            msg(m, probe, "cStringUsingEncoding:", &[enc]) != 0
        }
        _ => m.crash(&format!("-[NSString canBeConvertedToEncoding:] with NSStringEncoding {enc} is not implemented")),
    };
    m.ret_bool(ok);
}

fn string_contains(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSString containsString:]: nil argument");
    }
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_bool(a.contains(&b));
}

fn string_enumerate_lines(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let s = to_rust(m, this);
    let stop = new_stop(m);
    let lines: Vec<String> = s.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
    let count = if s.ends_with('\n') { lines.len() - 1 } else { lines.len() };
    for line in lines.into_iter().take(count) {
        objc::push_pool(m);
        let l = new_autoreleased(m, &line);
        call_block(m, block, &[l, stop]);
        objc::pop_pool(m);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

struct Piece {
    start: usize,
    end: usize,
    enclosing_start: usize,
    enclosing_end: usize,
}

fn terminated_pieces(s: &str, paragraphs: bool) -> Vec<Piece> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        let (pos, c) = chars[i];
        let is_term = match c {
            '\n' | '\r' | '\u{2029}' => true,
            '\u{2028}' | '\u{85}' => !paragraphs,
            _ => false,
        };
        if is_term {
            let mut end = pos + c.len_utf8();
            if c == '\r' && chars.get(i + 1).is_some_and(|(_, n)| *n == '\n') {
                end += 1;
                i += 1;
            }
            out.push(Piece { start, end: pos, enclosing_start: start, enclosing_end: end });
            start = end;
        }
        i += 1;
    }
    if start < s.len() {
        out.push(Piece { start, end: s.len(), enclosing_start: start, enclosing_end: s.len() });
    }
    out
}

fn word_pieces(s: &str) -> Vec<Piece> {
    use unicode_segmentation::UnicodeSegmentation;
    let words: Vec<(usize, &str)> = s.unicode_word_indices().collect();
    let mut out = Vec::new();
    for (i, (pos, w)) in words.iter().enumerate() {
        let enclosing_start = if i == 0 { 0 } else { *pos };
        let enclosing_end = words.get(i + 1).map(|(p, _)| *p).unwrap_or(s.len());
        out.push(Piece { start: *pos, end: pos + w.len(), enclosing_start, enclosing_end });
    }
    out
}

fn sentence_pieces(s: &str) -> Vec<Piece> {
    use unicode_segmentation::UnicodeSegmentation;
    s.split_sentence_bound_indices()
        .filter(|(_, t)| !t.trim().is_empty())
        .map(|(pos, t)| Piece { start: pos, end: pos + t.trim_end().len(), enclosing_start: pos, enclosing_end: pos + t.len() })
        .collect()
}

fn composed_pieces(s: &str) -> Vec<Piece> {
    use unicode_segmentation::UnicodeSegmentation;
    s.grapheme_indices(true).map(|(pos, g)| Piece { start: pos, end: pos + g.len(), enclosing_start: pos, enclosing_end: pos + g.len() }).collect()
}

fn string_enumerate_substrings(m: &mut Machine) {
    let (this, _sel, loc, len, options, block): (Id, Sel, u32, u32, u32, GuestPtr) = m.args();
    let all: Vec<u16> = to_rust(m, this).encode_utf16().collect();
    let (loc, len) = (loc as usize, len as usize);
    if loc.checked_add(len).is_none_or(|end| end > all.len()) {
        objc::raise_exception(m, "NSRangeException", &format!("-[NSString enumerateSubstringsInRange:options:usingBlock:]: Range {{{loc}, {len}}} out of bounds; string length {}", all.len()));
    }
    let text = String::from_utf16_lossy(&all[loc..loc + len]);
    let mut pieces = match options & 0xff {
        0 => terminated_pieces(&text, false),
        1 => terminated_pieces(&text, true),
        2 => composed_pieces(&text),
        3 => word_pieces(&text),
        4 => sentence_pieces(&text),
        other => m.crash(&format!("-[NSString enumerateSubstringsInRange:options:usingBlock:] enumeration kind {other} is not implemented yet")),
    };
    if options & (1 << 8) != 0 {
        pieces.reverse();
    }
    let unit = |byte: usize| loc + text[..byte].encode_utf16().count();
    let want_substring = options & (1 << 9) == 0;
    let stop = new_stop(m);
    for p in pieces {
        objc::push_pool(m);
        let sub = if want_substring { new_autoreleased(m, &text[p.start..p.end]) } else { NIL };
        let (s, e) = (unit(p.start), unit(p.end));
        let (es, ee) = (unit(p.enclosing_start), unit(p.enclosing_end));
        call_block(m, block, &[sub, s as u32, (e - s) as u32, es as u32, (ee - es) as u32, stop]);
        objc::pop_pool(m);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn string_removing_percent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let r = match percent_decode(&s) {
        Some(d) => new_autoreleased(m, &d),
        None => NIL,
    };
    m.ret_u32(r);
}

fn string_resolving_symlinks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let std = msg(m, this, "stringByStandardizingPath", &[]);
    let p = to_rust(m, std);
    let resolved = m.fs.resolve(&p).and_then(|h| std::fs::read_link(&h.host).ok());
    let r = match resolved {
        Some(_) => m.crash(&format!("-[NSString stringByResolvingSymlinksInPath] on the host symbolic link {s} is not implemented")),
        None => std,
    };
    m.ret_u32(r);
}

fn code_point_at(u: &[u16], i: usize) -> (u32, usize) {
    let a = u[i] as u32;
    if (0xD800..0xDC00).contains(&a) && i + 1 < u.len() && (0xDC00..0xE000).contains(&(u[i + 1] as u32)) {
        (0x10000 + ((a - 0xD800) << 10) + (u[i + 1] as u32 - 0xDC00), 2)
    } else {
        (a, 1)
    }
}

fn is_extender(c: u32) -> bool {
    matches!(c, 0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC
        | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF
        | 0x200C | 0x20D0..=0x20FF | 0x3099..=0x309A | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}

fn is_regional(c: u32) -> bool {
    (0x1F1E6..=0x1F1FF).contains(&c)
}

pub(super) fn cluster_bounds(u: &[u16]) -> Vec<usize> {
    let mut b = vec![0];
    let mut i = 0;
    while i < u.len() {
        let (c, n) = code_point_at(u, i);
        let mut j = i + n;
        let mut regional = if is_regional(c) { 1 } else { 0 };
        while j < u.len() {
            let (d, k) = code_point_at(u, j);
            if is_extender(d) {
                j += k;
            } else if d == 0x200D {
                j += k;
                if j < u.len() {
                    j += code_point_at(u, j).1;
                }
            } else if regional == 1 && is_regional(d) {
                regional = 2;
                j += k;
            } else {
                break;
            }
        }
        b.push(j);
        i = j;
    }
    b
}

fn cluster_containing(bounds: &[usize], i: usize) -> (usize, usize) {
    let k = bounds.partition_point(|&x| x <= i);
    (bounds[k - 1], bounds[k.min(bounds.len() - 1)])
}

fn composed_at_index(m: &mut Machine) {
    let (dest, (this, _sel, idx)): (GuestPtr, (Id, Sel, u32)) = m.args_stret();
    let u = super::string::utf16(&to_rust(m, this));
    if idx as usize >= u.len() {
        let reason = format!("-[NSString rangeOfComposedCharacterSequenceAtIndex:]: index {idx} out of bounds; string length {}", u.len());
        objc::raise_exception(m, "NSRangeException", &reason);
    }
    let (a, b) = cluster_containing(&cluster_bounds(&u), idx as usize);
    m.mem_mut().write_u32(dest, a as u32);
    m.mem_mut().write_u32(dest + 4, (b - a) as u32);
}

fn composed_for_range(m: &mut Machine) {
    let (dest, (this, _sel, loc, len)): (GuestPtr, (Id, Sel, u32, u32)) = m.args_stret();
    let u = super::string::utf16(&to_rust(m, this));
    let (loc, len) = (loc as usize, len as usize);
    if loc + len > u.len() {
        let reason = format!("-[NSString rangeOfComposedCharacterSequencesForRange:]: range {{{loc}, {len}}} out of bounds; string length {}", u.len());
        objc::raise_exception(m, "NSRangeException", &reason);
    }
    let bounds = cluster_bounds(&u);
    let (start, end) = if loc == u.len() {
        (loc, loc)
    } else {
        let start = cluster_containing(&bounds, loc).0;
        let last = if len == 0 { loc } else { loc + len - 1 };
        (start, cluster_containing(&bounds, last).1)
    };
    m.mem_mut().write_u32(dest, start as u32);
    m.mem_mut().write_u32(dest + 4, (end - start) as u32);
}

fn default_cstring_encoding(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_u32(30);
}

fn set_string(m: &mut Machine, this: Id, s: String) {
    m.objc.set_host(this, StringData { s, cstr: None });
}

fn init_with_cstring(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, GuestPtr) = m.args();
    if p == 0 {
        free_object(m, this);
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSString initWithCString:]: NULL cString");
    }
    let bytes = m.mem().cstr_bytes(p).to_vec();
    let s = super::textenc::decode_bytes(&bytes, 30).unwrap_or_default();
    set_string(m, this, s);
    m.ret_u32(this);
}

fn init_with_bytes_no_copy(m: &mut Machine) {
    let (this, _sel, p, len, enc, free_when_done): (Id, Sel, GuestPtr, u32, u32, bool) = m.args();
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(p, len).to_vec() };
    let decoded = super::textenc::decode_bytes(&bytes, enc);
    if free_when_done && p != 0 {
        m.heap.free(p);
    }
    match decoded {
        Some(s) => {
            set_string(m, this, s);
            m.ret_u32(this);
        }
        None => {
            free_object(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn init_with_characters_no_copy(m: &mut Machine) {
    let (this, _sel, p, len, free_when_done): (Id, Sel, GuestPtr, u32, bool) = m.args();
    let units: Vec<u16> = (0..len).map(|i| m.mem().read_u16(p + i * 2)).collect();
    if free_when_done && p != 0 {
        m.heap.free(p);
    }
    set_string(m, this, super::string::from_utf16(&units));
    m.ret_u32(this);
}

fn padding(m: &mut Machine) {
    let (this, _sel, len, pad, start): (Id, Sel, u32, Id, u32) = m.args();
    let units = super::string::utf16(&to_rust(m, this));
    let pad_units = super::string::utf16(&to_rust(m, pad));
    let len = len as usize;
    let out: Vec<u16> = if units.len() >= len {
        units[..len].to_vec()
    } else {
        if pad_units.is_empty() || start as usize >= pad_units.len() {
            objc::raise_exception(m, "NSRangeException", "-[NSString stringByPaddingToLength:withString:startingAtIndex:]: out of range padIndex");
        }
        let mut v = units.clone();
        let mut i = start as usize;
        while v.len() < len {
            v.push(pad_units[i % pad_units.len()]);
            i += 1;
        }
        v
    };
    let r = new_autoreleased(m, &String::from_utf16_lossy(&out));
    m.ret_u32(r);
}


#[cfg(test)]
mod tilde_tests {
    use crate::testbench::Bench;

    #[test]
    fn copies_of_immutable_strings_are_the_same_object() {
        let mut b = Bench::new();
        let s = b.string("com.example.app");
        let r = b.class_msg("NSString", "stringWithString:", &[s]);
        assert_eq!(r, s);
        let a = b.class_msg("NSString", "alloc", &[]);
        let r = b.msg(a, "initWithString:", &[s]);
        assert_eq!(r, s);
        let mutable = b.class_msg("NSMutableString", "stringWithString:", &[s]);
        assert_ne!(mutable, s);
        assert_eq!(b.string_of(mutable).unwrap(), "com.example.app");
        let copy = b.class_msg("NSString", "stringWithString:", &[mutable]);
        assert_ne!(copy, mutable);
        assert_eq!(b.string_of(copy).unwrap(), "com.example.app");
    }

    #[test]
    fn tilde_paths_use_the_sandbox_home() {
        let mut b = Bench::new();
        let home = b.m.fs.guest_home().trim_end_matches('/').to_string();
        for (input, expected) in [("~/Documents/a.db", format!("{home}/Documents/a.db")), ("~", home.clone()), ("~mobile/x", format!("{home}/x")), ("~other/x", "~other/x".to_string()), ("/tmp/~", "/tmp/~".to_string())] {
            let s = b.string(input);
            let r = b.msg(s, "stringByExpandingTildeInPath", &[]);
            assert_eq!(b.string_of(r).unwrap(), expected);
        }
        let s = b.string(&format!("{home}/Library/Caches"));
        let r = b.msg(s, "stringByAbbreviatingWithTildeInPath", &[]);
        assert_eq!(b.string_of(r).unwrap(), "~/Library/Caches");
        let s = b.string("~/Documents/../tmp");
        let r = b.msg(s, "stringByStandardizingPath", &[]);
        assert_eq!(b.string_of(r).unwrap(), format!("{home}/tmp"));
    }
}
