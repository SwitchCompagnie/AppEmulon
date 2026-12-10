use super::except::{construct_with_message, std_vtable, throw_object, type_info};
use super::libcxx;
use crate::dyld::host_fn_trampoline;
use crate::frameworks::DataFn;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const ELAST: i32 = 106;
const SLOT_DEFAULT_CONDITION: u32 = 3;
const SLOT_MESSAGE: u32 = 6;
pub const ERROR_SIZE: u32 = 16;

const TI_CATEGORY: &str = "NSt3__114error_categoryE";
const TI_DO_MESSAGE: &str = "NSt3__112__do_messageE";
const TI_GENERIC: &str = "NSt3__124__generic_error_categoryE";
const TI_SYSTEM: &str = "NSt3__123__system_error_categoryE";
const TI_FUTURE: &str = "NSt3__123__future_error_categoryE";
const TI_IOSTREAM: &str = "NSt3__119__iostream_categoryE";
pub const TI_SYSTEM_ERROR: &str = "NSt3__112system_errorE";
pub const TI_FUTURE_ERROR: &str = "NSt3__112future_errorE";
pub const TI_IOS_FAILURE: &str = "NSt3__18ios_base7failureE";
const IO_ERRC_STREAM: i32 = 1;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    generic: GuestPtr,
    system: GuestPtr,
    future: GuestPtr,
    #[serde(default)]
    iostream: GuestPtr,
    names: HashMap<String, GuestPtr>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Generic,
    System,
    Future,
    Iostream,
}

pub fn type_info_shape(key: &str) -> Option<(&'static str, Vec<(&'static str, i32)>, u32)> {
    let r = match key {
        TI_CATEGORY => ("class", vec![], 0),
        TI_DO_MESSAGE => ("si", vec![(TI_CATEGORY, 0)], 0),
        TI_GENERIC | TI_SYSTEM => ("si", vec![(TI_DO_MESSAGE, 0)], 0),
        TI_FUTURE => ("si", vec![(TI_CATEGORY, 0)], 0),
        TI_IOSTREAM => ("si", vec![(TI_DO_MESSAGE, 0)], 0),
        TI_SYSTEM_ERROR => ("si", vec![("St13runtime_error", 0)], 0),
        TI_FUTURE_ERROR => ("si", vec![("St11logic_error", 0)], 0),
        TI_IOS_FAILURE => ("si", vec![(TI_SYSTEM_ERROR, 0)], 0),
        _ => return None,
    };
    Some(r)
}

fn static_name(m: &mut Machine, s: &str) -> GuestPtr {
    if let Some(p) = m.fw.cxx.system_error.names.get(s) {
        return *p;
    }
    let p = m.alloc_static_cstr(s);
    m.fw.cxx.system_error.names.insert(s.to_string(), p);
    p
}

fn stored(m: &mut Machine, c: Category) -> &mut GuestPtr {
    let s = &mut m.fw.cxx.system_error;
    match c {
        Category::Generic => &mut s.generic,
        Category::System => &mut s.system,
        Category::Future => &mut s.future,
        Category::Iostream => &mut s.iostream,
    }
}

pub fn category(m: &mut Machine, c: Category) -> GuestPtr {
    let cur = *stored(m, c);
    if cur != 0 {
        return cur;
    }
    let (ti_key, name, condition, message): (&'static str, (&'static str, HostFn), (&'static str, HostFn), (&'static str, HostFn)) = match c {
        Category::Generic => (
            TI_GENERIC,
            ("std::__1::__generic_error_category::name()", generic_name),
            ("std::__1::error_category::default_error_condition(int)", base_default_condition),
            ("std::__1::__generic_error_category::message(int)", generic_message),
        ),
        Category::System => (
            TI_SYSTEM,
            ("std::__1::__system_error_category::name()", system_name),
            ("std::__1::__system_error_category::default_error_condition(int)", system_default_condition),
            ("std::__1::__system_error_category::message(int)", system_message),
        ),
        Category::Future => (
            TI_FUTURE,
            ("std::__1::__future_error_category::name()", future_name),
            ("std::__1::error_category::default_error_condition(int)", base_default_condition),
            ("std::__1::__future_error_category::message(int)", future_message),
        ),
        Category::Iostream => (
            TI_IOSTREAM,
            ("std::__1::__iostream_category::name()", iostream_name),
            ("std::__1::error_category::default_error_condition(int)", base_default_condition),
            ("std::__1::__iostream_category::message(int)", iostream_message),
        ),
    };
    let ti = type_info(m, ti_key);
    let slots: [(&'static str, HostFn); 7] = [
        ("std::__1::error_category::~error_category()", category_dtor),
        ("std::__1::error_category::~error_category() deleting", category_deleted),
        name,
        condition,
        ("std::__1::error_category::equivalent(int, const error_condition&)", equivalent_condition),
        ("std::__1::error_category::equivalent(const error_code&, int)", equivalent_code),
        message,
    ];
    let vt = m.alloc_static(8 + slots.len() as u32 * 4);
    m.mem_mut().write_u32(vt, 0);
    m.mem_mut().write_u32(vt + 4, ti);
    for (i, (n, f)) in slots.iter().enumerate() {
        let t = host_fn_trampoline(m, n, *f);
        m.mem_mut().write_u32(vt + 8 + i as u32 * 4, t);
    }
    let obj = m.alloc_static(4);
    m.mem_mut().write_u32(obj, vt + 8);
    *stored(m, c) = obj;
    obj
}

fn vfunc(m: &Machine, obj: GuestPtr, slot: u32) -> GuestPtr {
    let vptr = m.mem().read_u32(obj);
    m.mem().read_u32(vptr + slot * 4)
}

fn category_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn category_deleted(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.crash(&format!("a standard std::__1::error_category ({this:#x}) was deleted; these singletons are never destroyed"));
}

fn generic_name(m: &mut Machine) {
    let p = static_name(m, "generic");
    m.ret_u32(p);
}

fn system_name(m: &mut Machine) {
    let p = static_name(m, "system");
    m.ret_u32(p);
}

fn future_name(m: &mut Machine) {
    let p = static_name(m, "future");
    m.ret_u32(p);
}

fn iostream_name(m: &mut Machine) {
    let p = static_name(m, "iostream");
    m.ret_u32(p);
}

pub fn errno_message(e: i32) -> String {
    let t = crate::libc::string::strerror_text(e);
    if t == "Unknown error" {
        format!("Unknown error: {e}")
    } else {
        t.to_string()
    }
}

fn generic_message(m: &mut Machine) {
    let (dest, _this, ev): (GuestPtr, GuestPtr, i32) = m.args();
    let text = if ev > ELAST { "unspecified generic_category error".to_string() } else { errno_message(ev) };
    libcxx::construct(m, dest, text.as_bytes());
}

fn system_message(m: &mut Machine) {
    let (dest, _this, ev): (GuestPtr, GuestPtr, i32) = m.args();
    let text = if ev > ELAST { "unspecified system_category error".to_string() } else { errno_message(ev) };
    libcxx::construct(m, dest, text.as_bytes());
}

pub fn future_text(ev: i32) -> &'static str {
    match ev {
        0 | 4 => "The associated promise has been destructed prior to the associated state becoming ready.",
        1 => "The future has already been retrieved from the promise or packaged_task.",
        2 => "The state of the promise has already been set.",
        3 => "Operation not permitted on an object without an associated state.",
        _ => "unspecified future_errc value\n",
    }
}

fn future_message(m: &mut Machine) {
    let (dest, _this, ev): (GuestPtr, GuestPtr, i32) = m.args();
    libcxx::construct(m, dest, future_text(ev).as_bytes());
}

fn iostream_message(m: &mut Machine) {
    let (dest, _this, ev): (GuestPtr, GuestPtr, i32) = m.args();
    let text = if ev != IO_ERRC_STREAM && ev <= ELAST { errno_message(ev) } else { "unspecified iostream_category error".to_string() };
    libcxx::construct(m, dest, text.as_bytes());
}

fn write_condition(m: &mut Machine, dest: GuestPtr, ev: i32, cat: GuestPtr) {
    m.mem_mut().write_u32(dest, ev as u32);
    m.mem_mut().write_u32(dest + 4, cat);
}

fn base_default_condition(m: &mut Machine) {
    let (dest, this, ev): (GuestPtr, GuestPtr, i32) = m.args();
    write_condition(m, dest, ev, this);
}

fn system_default_condition(m: &mut Machine) {
    let (dest, this, ev): (GuestPtr, GuestPtr, i32) = m.args();
    let cat = if ev > ELAST { this } else { category(m, Category::Generic) };
    write_condition(m, dest, ev, cat);
}

fn equivalent_condition(m: &mut Machine) {
    let (this, code, cond): (GuestPtr, i32, GuestPtr) = m.args();
    let tmp = m.heap.alloc(8);
    let f = vfunc(m, this, SLOT_DEFAULT_CONDITION);
    m.call_guest(f, &[tmp, this, code as u32]);
    let same = m.mem().read_u32(tmp) == m.mem().read_u32(cond) && m.mem().read_u32(tmp + 4) == m.mem().read_u32(cond + 4);
    m.heap.free(tmp);
    m.ret_bool(same);
}

fn equivalent_code(m: &mut Machine) {
    let (this, code, cond): (GuestPtr, GuestPtr, i32) = m.args();
    let same = m.mem().read_u32(code + 4) == this && m.mem().read_i32(code) == cond;
    m.ret_bool(same);
}

pub fn code_message(m: &mut Machine, value: i32, cat: GuestPtr) -> Vec<u8> {
    if cat == 0 {
        m.crash("std::__1::error_code::message() on an error_code without a category");
    }
    let tmp = m.heap.alloc(12);
    m.mem_mut().fill(tmp, 0, 12);
    let f = vfunc(m, cat, SLOT_MESSAGE);
    m.call_guest(f, &[tmp, cat, value as u32]);
    let text = libcxx::contents(m, tmp);
    libcxx::destroy(m, tmp);
    m.heap.free(tmp);
    text
}

fn error_code_message(m: &mut Machine) {
    let (dest, this): (GuestPtr, GuestPtr) = m.args();
    let value = m.mem().read_i32(this);
    let cat = m.mem().read_u32(this + 4);
    let f = vfunc(m, cat, SLOT_MESSAGE);
    m.call_guest(f, &[dest, cat, value as u32]);
}

fn system_category(m: &mut Machine) {
    let r = category(m, Category::System);
    m.ret_u32(r);
}

fn generic_category(m: &mut Machine) {
    let r = category(m, Category::Generic);
    m.ret_u32(r);
}

fn future_category(m: &mut Machine) {
    let r = category(m, Category::Future);
    m.ret_u32(r);
}

fn construct_error(m: &mut Machine, this: GuestPtr, ti_key: &'static str, value: i32, cat: GuestPtr, what: &[u8]) {
    construct_with_message(m, this, ti_key, what);
    m.mem_mut().write_u32(this + 8, value as u32);
    m.mem_mut().write_u32(this + 12, cat);
}

fn system_error_what(m: &mut Machine, value: i32, cat: GuestPtr, what_arg: &[u8]) -> Vec<u8> {
    let mut what = what_arg.to_vec();
    if value != 0 {
        if !what.is_empty() {
            what.extend_from_slice(b": ");
        }
        what.extend_from_slice(&code_message(m, value, cat));
    }
    what
}

pub fn construct_system_error(m: &mut Machine, this: GuestPtr, value: i32, cat: GuestPtr, what_arg: &[u8]) {
    let what = system_error_what(m, value, cat, what_arg);
    construct_error(m, this, TI_SYSTEM_ERROR, value, cat, &what);
}

fn system_error_ctor_code(m: &mut Machine) {
    let (this, value, cat): (GuestPtr, i32, GuestPtr) = m.args();
    construct_system_error(m, this, value, cat, b"");
    m.ret_u32(this);
}

fn system_error_ctor_code_cstr(m: &mut Machine) {
    let (this, value, cat, what): (GuestPtr, i32, GuestPtr, GuestPtr) = m.args();
    let w = m.mem().cstr_bytes(what).to_vec();
    construct_system_error(m, this, value, cat, &w);
    m.ret_u32(this);
}

fn error_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    super::string::destroy(m, this + 4);
    m.ret_u32(this);
}

fn throw_error(m: &mut Machine, ti_key: &'static str, build: impl FnOnce(&mut Machine, GuestPtr)) -> ! {
    let obj = m.heap.alloc(ERROR_SIZE);
    m.mem_mut().fill(obj, 0, ERROR_SIZE);
    build(m, obj);
    let ti = type_info(m, ti_key);
    let vt = std_vtable(m, ti_key);
    let d1 = m.mem().read_u32(vt + 8);
    throw_object(m, obj, ti, d1)
}

fn throw_system_error(m: &mut Machine) {
    let (ev, what): (i32, GuestPtr) = m.args();
    let w = if what == 0 { Vec::new() } else { m.mem().cstr_bytes(what).to_vec() };
    let cat = category(m, Category::System);
    throw_error(m, TI_SYSTEM_ERROR, |m, obj| construct_system_error(m, obj, ev, cat, &w));
}

pub fn construct_future_error(m: &mut Machine, this: GuestPtr, value: i32, cat: GuestPtr) {
    let what = code_message(m, value, cat);
    construct_error(m, this, TI_FUTURE_ERROR, value, cat, &what);
}

pub fn throw_future_error(m: &mut Machine, errc: i32) -> ! {
    let cat = category(m, Category::Future);
    throw_error(m, TI_FUTURE_ERROR, |m, obj| construct_future_error(m, obj, errc, cat))
}

pub fn throw_ios_failure(m: &mut Machine, what_arg: &[u8]) -> ! {
    let cat = category(m, Category::Iostream);
    throw_error(m, TI_IOS_FAILURE, |m, obj| {
        let what = system_error_what(m, IO_ERRC_STREAM, cat, what_arg);
        construct_error(m, obj, TI_IOS_FAILURE, IO_ERRC_STREAM, cat, &what);
    })
}

fn future_error_ctor(m: &mut Machine) {
    let (this, value, cat): (GuestPtr, i32, GuestPtr) = m.args();
    construct_future_error(m, this, value, cat);
    m.ret_u32(this);
}

fn ti_category(m: &mut Machine) -> GuestPtr {
    type_info(m, TI_CATEGORY)
}

fn ti_system_error(m: &mut Machine) -> GuestPtr {
    type_info(m, TI_SYSTEM_ERROR)
}

fn ti_future_error(m: &mut Machine) -> GuestPtr {
    type_info(m, TI_FUTURE_ERROR)
}

fn ti_ios_failure(m: &mut Machine) -> GuestPtr {
    type_info(m, TI_IOS_FAILURE)
}

fn vt_system_error(m: &mut Machine) -> GuestPtr {
    std_vtable(m, TI_SYSTEM_ERROR)
}

fn vt_future_error(m: &mut Machine) -> GuestPtr {
    std_vtable(m, TI_FUTURE_ERROR)
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNKSt3__110error_code7messageEv", error_code_message),
    ("__ZNKSt3__114error_category10equivalentERKNS_10error_codeEi", equivalent_code),
    ("__ZNKSt3__114error_category10equivalentEiRKNS_15error_conditionE", equivalent_condition),
    ("__ZNKSt3__114error_category23default_error_conditionEi", base_default_condition),
    ("__ZNSt3__114error_categoryD1Ev", category_dtor),
    ("__ZNSt3__114error_categoryD2Ev", category_dtor),
    ("__ZNSt3__115system_categoryEv", system_category),
    ("__ZNSt3__116generic_categoryEv", generic_category),
    ("__ZNSt3__115future_categoryEv", future_category),
    ("__ZNSt3__112system_errorC1ENS_10error_codeE", system_error_ctor_code),
    ("__ZNSt3__112system_errorC2ENS_10error_codeE", system_error_ctor_code),
    ("__ZNSt3__112system_errorC1ENS_10error_codeEPKc", system_error_ctor_code_cstr),
    ("__ZNSt3__112system_errorC2ENS_10error_codeEPKc", system_error_ctor_code_cstr),
    ("__ZNSt3__112system_errorD1Ev", error_dtor),
    ("__ZNSt3__112system_errorD2Ev", error_dtor),
    ("__ZNSt3__120__throw_system_errorEiPKc", throw_system_error),
    ("__ZNSt3__112future_errorC1ENS_10error_codeE", future_error_ctor),
    ("__ZNSt3__112future_errorC2ENS_10error_codeE", future_error_ctor),
    ("__ZNSt3__112future_errorD1Ev", error_dtor),
    ("__ZNSt3__112future_errorD2Ev", error_dtor),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("__ZTINSt3__114error_categoryE", ti_category),
    ("__ZTINSt3__112system_errorE", ti_system_error),
    ("__ZTINSt3__112future_errorE", ti_future_error),
    ("__ZTINSt3__18ios_base7failureE", ti_ios_failure),
    ("__ZTVNSt3__112system_errorE", vt_system_error),
    ("__ZTVNSt3__112future_errorE", vt_future_error),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn system_category_messages_and_conditions() {
        let mut b = Bench::new();
        let sys = b.call_u32("__ZNSt3__115system_categoryEv", &[]);
        let gen = b.call_u32("__ZNSt3__116generic_categoryEv", &[]);
        assert_ne!(sys, gen);
        let code = b.alloc(8);
        b.m.mem_mut().write_u32(code, 2);
        b.m.mem_mut().write_u32(code + 4, sys);
        let s = b.alloc(12);
        b.call_u32("__ZNKSt3__110error_code7messageEv", &[s, code]);
        assert_eq!(super::libcxx::contents(&b.m, s), b"No such file or directory".to_vec());
        let cond = b.alloc(8);
        b.m.mem_mut().write_u32(cond, 2);
        b.m.mem_mut().write_u32(cond + 4, gen);
        assert_eq!(b.call_u32("__ZNKSt3__114error_category10equivalentEiRKNS_15error_conditionE", &[sys, 2, cond]) & 0xff, 1);
        b.m.mem_mut().write_u32(cond + 4, sys);
        assert_eq!(b.call_u32("__ZNKSt3__114error_category10equivalentEiRKNS_15error_conditionE", &[sys, 2, cond]) & 0xff, 0);
        assert_eq!(b.call_u32("__ZNKSt3__114error_category10equivalentERKNS_10error_codeEi", &[sys, code, 2]) & 0xff, 1);
        assert_eq!(b.call_u32("__ZNKSt3__114error_category10equivalentERKNS_10error_codeEi", &[gen, code, 2]) & 0xff, 0);
    }

    #[test]
    fn system_error_what_joins_argument_and_message() {
        let mut b = Bench::new();
        let sys = b.call_u32("__ZNSt3__115system_categoryEv", &[]);
        let e = b.alloc(super::ERROR_SIZE);
        let arg = b.cstr("open");
        b.call_u32("__ZNSt3__112system_errorC1ENS_10error_codeEPKc", &[e, 13, sys, arg]);
        let what_fn = b.read_u32(b.read_u32(e) + 8);
        let what = b.m.call_guest(what_fn, &[e]).0;
        assert_eq!(b.read_cstr(what), "open: Permission denied");
        assert_eq!(b.read_u32(e + 8), 13);
        assert_eq!(b.read_u32(e + 12), sys);
        let fut = b.call_u32("__ZNSt3__115future_categoryEv", &[]);
        let f = b.alloc(super::ERROR_SIZE);
        b.call_u32("__ZNSt3__112future_errorC1ENS_10error_codeE", &[f, 3, fut]);
        let what_fn = b.read_u32(b.read_u32(f) + 8);
        let what = b.m.call_guest(what_fn, &[f]).0;
        assert_eq!(b.read_cstr(what), super::future_text(3));
    }
}
