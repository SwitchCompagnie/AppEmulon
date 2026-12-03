use super::number::NumberData;
use super::string::{hash_str, StringData};
use crate::objc::{self, isa, msg, Id, NIL};
use crate::Machine;
use super::string::new_autoreleased;
use super::string::to_rust;
use crate::objc::Class;
use crate::objc::Sel;
use appemulon_cpu::GuestPtr;
use std::collections::BTreeSet;
use super::indexset::IndexSet;

pub fn obj_hash(m: &mut Machine, a: Id) -> u32 {
    if a == NIL {
        return 0;
    }
    if let Some(s) = m.objc.host::<StringData>(a) {
        return hash_str(&s.s);
    }
    if let Some(n) = m.objc.host::<NumberData>(a) {
        return n.hash();
    }
    if isa(m, a) == super::string::constant_string_class(m) {
        let s = super::string::to_rust(m, a);
        return hash_str(&s);
    }
    msg(m, a, "hash", &[])
}

pub fn obj_equal(m: &mut Machine, a: Id, b: Id) -> bool {
    if a == b {
        return true;
    }
    if a == NIL || b == NIL {
        return false;
    }
    let a_str = m.objc.host::<StringData>(a).map(|s| s.s.clone());
    let b_str = m.objc.host::<StringData>(b).map(|s| s.s.clone());
    if let (Some(x), Some(y)) = (&a_str, &b_str) {
        return x == y;
    }
    let cs = super::string::constant_string_class(m);
    let a_is_str = a_str.is_some() || isa(m, a) == cs;
    let b_is_str = b_str.is_some() || isa(m, b) == cs;
    if a_is_str && b_is_str {
        let x = super::string::to_rust(m, a);
        let y = super::string::to_rust(m, b);
        return x == y;
    }
    if let (Some(x), Some(y)) = (
        m.objc.host::<NumberData>(a).copied(),
        m.objc.host::<NumberData>(b).copied(),
    ) {
        return x.equals(&y);
    }
    msg(m, a, "isEqual:", &[b]) & 0xff != 0
}

pub fn describe(m: &mut Machine, a: Id) -> String {
    if a == NIL {
        return "(null)".into();
    }
    let d = msg(m, a, "description", &[]);
    super::string::to_rust(m, d)
}

pub fn retain_all(m: &mut Machine, items: &[Id]) {
    for &i in items {
        objc::retain(m, i);
    }
}

pub fn release_all(m: &mut Machine, items: &[Id]) {
    for &i in items {
        objc::release(m, i);
    }
}

pub fn quote_if_needed(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

pub(crate) fn indexes(m: &Machine, o: Id) -> BTreeSet<u32> {
    m.objc.host::<IndexSet>(o).map(|d| d.0.clone()).unwrap_or_default()
}

pub(crate) fn copied_items(m: &mut Machine, items: &[Id]) -> Vec<Id> {
    items.iter().map(|it| msg(m, *it, "copy", &[])).collect()
}

pub(crate) fn description_locale_indent(m: &mut Machine) {
    let (this, _sel, _locale, _indent): (Id, Sel, Id, u32) = m.args();
    let r = msg(m, this, "description", &[]);
    m.ret_u32(r);
}

pub(crate) fn description_with_locale(m: &mut Machine) {
    let (this, _sel, _locale): (Id, Sel, Id) = m.args();
    let r = msg(m, this, "description", &[]);
    m.ret_u32(r);
}

pub(crate) fn file_path(m: &mut Machine, url: Id, what: &str) -> Id {
    if url == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("{what}: nil URL"));
    }
    if msg(m, url, "isFileURL", &[]) & 0xff == 0 {
        let s = msg(m, url, "absoluteString", &[]);
        let t = to_rust(m, s);
        m.crash(&format!("{what} with the non-file URL {t} is not implemented"));
    }
    msg(m, url, "path", &[])
}

pub(crate) fn data_write_url(m: &mut Machine) {
    let (this, _sel, url, atomic): (Id, Sel, Id, u32) = m.args();
    let p = file_path(m, url, "writeToURL:atomically:");
    let r = msg(m, this, "writeToFile:atomically:", &[p, atomic & 0xff]);
    m.ret_bool(r & 0xff != 0);
}

pub(crate) fn array_subscript(m: &mut Machine) {
    let (this, _sel, idx): (Id, Sel, u32) = m.args();
    let r = msg(m, this, "objectAtIndex:", &[idx]);
    m.ret_u32(r);
}

pub(crate) const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn new_stop(m: &mut Machine) -> GuestPtr {
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    stop
}

pub(crate) fn call_block(m: &mut Machine, block: GuestPtr, args: &[u32]) -> u32 {
    let invoke = m.mem().read_u32(block + 12);
    let mut all = vec![block];
    all.extend_from_slice(args);
    m.call_guest(invoke, &all).0
}

pub(crate) fn set_error(m: &mut Machine, err: GuestPtr, code: i32, desc: &str) {
    if err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", code, desc);
        m.mem_mut().write_u32(err, e);
    }
}

pub(crate) fn string_with_fs_representation(m: &mut Machine) {
    let (_cls, _sel, p, len): (Class, Sel, GuestPtr, u32) = m.args();
    let bytes = m.mem().bytes(p, len).to_vec();
    let s = String::from_utf8_lossy(&bytes).into_owned();
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

pub(crate) fn url_path_on_disk(m: &mut Machine, url: Id) -> Option<std::path::PathBuf> {
    if url == NIL || msg(m, url, "isFileURL", &[]) & 0xff == 0 {
        return None;
    }
    let p = msg(m, url, "path", &[]);
    let p = to_rust(m, p);
    m.fs.resolve(&p).map(|h| h.host)
}
