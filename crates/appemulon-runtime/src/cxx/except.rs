use super::string as cxxstr;
use crate::dyld::host_fn_trampoline;
use crate::frameworks::DataFn;
use crate::objc::exceptions::{make_exception_object, Thrown};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

pub type TypeInfoShape = (&'static str, Vec<(&'static str, i32)>, u32);

pub const BLOCK_TYPE: u32 = 36;
pub const BLOCK_DTOR: u32 = 40;
pub const BLOCK_ADJUSTED: u32 = 44;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(with = "crate::savestate::static_keys")]
    pub vtables: HashMap<&'static str, GuestPtr>,
    #[serde(with = "crate::savestate::static_keys")]
    infos: HashMap<&'static str, GuestPtr>,
    nothrow: GuestPtr,
    new_handler: GuestPtr,
    #[serde(default)]
    held: HashMap<GuestPtr, Held>,
}

fn cstr_static(m: &mut Machine, s: &str) -> GuestPtr {
    m.alloc_static_cstr(s)
}

fn abi_vtable(m: &mut Machine, key: &'static str) -> GuestPtr {
    if let Some(v) = m.fw.cxx.except.vtables.get(key) {
        return *v;
    }
    let p = match key {
        "class" => super::class_ti_vtable(m),
        "si" => super::si_ti_vtable(m),
        "vmi" => super::vmi_ti_vtable(m),
        _ => {
            let p = m.alloc_static(32);
            m.mem_mut().fill(p, 0, 32);
            p
        }
    };
    m.fw.cxx.except.vtables.insert(key, p);
    p
}

pub fn type_info(m: &mut Machine, key: &'static str) -> GuestPtr {
    if let Some(p) = m.fw.cxx.except.infos.get(key) {
        return *p;
    }
    let (kind, extra): (&'static str, Vec<u32>) = match key {
        "St9exception" | "St8bad_cast" | "St10bad_typeid" | "St9bad_alloc" | "St13bad_exception" => {
            if key == "St9exception" {
                ("class", vec![])
            } else {
                let b = type_info(m, "St9exception");
                ("si", vec![b])
            }
        }
        "St11logic_error" | "St13runtime_error" | "NSt8ios_base7failureE" => {
            let b = type_info(m, "St9exception");
            ("si", vec![b])
        }
        "St12out_of_range" | "St12length_error" | "St16invalid_argument" | "St12domain_error" => {
            let b = type_info(m, "St11logic_error");
            ("si", vec![b])
        }
        "St11range_error" | "NSt3__111regex_errorE" => {
            let b = type_info(m, "St13runtime_error");
            ("si", vec![b])
        }
        "PKc" => {
            let b = type_info(m, "c");
            ("pointer", vec![1, b])
        }
        "Pc" => {
            let b = type_info(m, "c");
            ("pointer", vec![0, b])
        }
        "PKv" => {
            let b = type_info(m, "v");
            ("pointer", vec![1, b])
        }
        "Pv" => {
            let b = type_info(m, "v");
            ("pointer", vec![0, b])
        }
        _ => match super::libcxx_io::type_info_shape(key).or_else(|| super::system_error::type_info_shape(key)).or_else(|| super::future::type_info_shape(key)) {
            Some((kind, bases, flags)) => {
                let mut extra = Vec::new();
                if kind == "vmi" {
                    extra.push(flags);
                    extra.push(bases.len() as u32);
                }
                for (b, off) in bases {
                    let bt = type_info(m, b);
                    extra.push(bt);
                    if kind == "vmi" {
                        extra.push(off as u32);
                    }
                }
                (kind, extra)
            }
            None => ("fundamental", vec![]),
        },
    };
    let vt = abi_vtable(m, kind);
    let name = cstr_static(m, key);
    let p = m.alloc_static(8 + extra.len() as u32 * 4);
    m.mem_mut().write_u32(p, vt + 8);
    m.mem_mut().write_u32(p + 4, name);
    for (i, w) in extra.iter().enumerate() {
        m.mem_mut().write_u32(p + 8 + i as u32 * 4, *w);
    }
    m.fw.cxx.except.infos.insert(key, p);
    p
}

fn is_kind(m: &Machine, ti: GuestPtr, kind: &str) -> bool {
    let vp = m.mem().read_u32(ti);
    m.fw.cxx.except.vtables.get(kind).is_some_and(|v| *v + 8 == vp)
        || match kind {
            "si" => m.fw.cxx.si_ti_vt != 0 && m.fw.cxx.si_ti_vt + 8 == vp,
            "vmi" => m.fw.cxx.vmi_ti_vt != 0 && m.fw.cxx.vmi_ti_vt + 8 == vp,
            _ => false,
        }
}

fn type_name(m: &Machine, ti: GuestPtr) -> Vec<u8> {
    let n = m.mem().read_u32(ti + 4);
    let b = m.mem().cstr_bytes(n);
    b.strip_prefix(b"*").unwrap_or(b).to_vec()
}

fn same_type(m: &Machine, a: GuestPtr, b: GuestPtr) -> bool {
    a == b || type_name(m, a) == type_name(m, b)
}

fn base_of(m: &Machine, ti: GuestPtr, obj: GuestPtr, target: GuestPtr, depth: u32) -> Option<GuestPtr> {
    if depth > 64 {
        return None;
    }
    if same_type(m, ti, target) {
        return Some(obj);
    }
    if is_kind(m, ti, "si") {
        let base = m.mem().read_u32(ti + 8);
        return base_of(m, base, obj, target, depth + 1);
    }
    if is_kind(m, ti, "vmi") {
        let count = m.mem().read_u32(ti + 12);
        for i in 0..count {
            let base = m.mem().read_u32(ti + 16 + i * 8);
            let off_flags = m.mem().read_i32(ti + 20 + i * 8);
            if off_flags & 2 == 0 {
                continue;
            }
            let off = off_flags >> 8;
            let sub = if obj == 0 {
                0
            } else if off_flags & 1 != 0 {
                let vptr = m.mem().read_u32(obj);
                let vbo = m.mem().read_i32((vptr as i32 + off) as u32);
                (obj as i32 + vbo) as u32
            } else {
                (obj as i32 + off) as u32
            };
            if let Some(r) = base_of(m, base, sub, target, depth + 1) {
                return Some(r);
            }
        }
    }
    None
}

pub fn catch_adjust(m: &Machine, block: GuestPtr, catch_ti: GuestPtr) -> Option<GuestPtr> {
    let obj = m.mem().read_u32(block + 32);
    if catch_ti == 0 {
        return Some(obj);
    }
    let thrown_ti = m.mem().read_u32(block + BLOCK_TYPE);
    if thrown_ti == 0 {
        return None;
    }
    if same_type(m, thrown_ti, catch_ti) {
        return Some(obj);
    }
    let pointer = |ti: GuestPtr| is_kind(m, ti, "pointer");
    if pointer(thrown_ti) && pointer(catch_ti) {
        let value = m.mem().read_u32(obj);
        let tp = m.mem().read_u32(thrown_ti + 12);
        let cp = m.mem().read_u32(catch_ti + 12);
        let cflags = m.mem().read_u32(catch_ti + 8);
        let tflags = m.mem().read_u32(thrown_ti + 8);
        if tflags & !cflags & 1 != 0 {
            return None;
        }
        if same_type(m, tp, cp) || type_name(m, cp) == b"v" {
            return Some(value);
        }
        return base_of(m, tp, value, cp, 0);
    }
    if pointer(thrown_ti) || pointer(catch_ti) {
        return None;
    }
    base_of(m, thrown_ti, obj, catch_ti, 0)
}

pub fn describe(m: &Machine, block: GuestPtr) -> String {
    let ti = m.mem().read_u32(block + BLOCK_TYPE);
    if ti == 0 {
        return "unknown C++ exception".into();
    }
    let raw = String::from_utf8_lossy(&type_name(m, ti)).to_string();
    let name = cpp_demangle::Symbol::new(format!("_Z{raw}").as_bytes())
        .ok()
        .and_then(|s| s.demangle(&cpp_demangle::DemangleOptions::default()).ok())
        .unwrap_or(raw.clone());
    let exc = m.fw.cxx.except.infos.get("St9exception").copied().unwrap_or(0);
    let obj = m.mem().read_u32(block + 32);
    if exc != 0 && base_of(m, ti, obj, exc, 0).is_some() {
        if let Some(s) = std_what(m, obj) {
            return format!("an instance of '{name}': {s}");
        }
    }
    format!("an instance of '{name}'")
}

fn std_what(m: &Machine, obj: GuestPtr) -> Option<String> {
    let vptr = m.mem().read_u32(obj);
    let what = m.mem().read_u32(vptr + 8);
    let ours = m.fw.cxx.except.vtables.get("what").copied()?;
    if what != ours {
        return None;
    }
    let s = m.mem().read_u32(obj + 4);
    Some(m.mem().cstr(s))
}

fn allocate_exception(m: &mut Machine) {
    let (size,): (u32,) = m.args();
    let p = m.heap.alloc(size.max(4));
    m.mem_mut().fill(p, 0, size.max(4));
    m.ret_u32(p);
}

fn free_exception(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    m.heap.free(p);
}

pub fn throw_object(m: &mut Machine, obj: GuestPtr, ti: GuestPtr, dtor: GuestPtr) -> ! {
    super::class_ti_vtable(m);
    super::si_ti_vtable(m);
    super::vmi_ti_vtable(m);
    abi_vtable(m, "pointer");
    let block = make_exception_object(m, Thrown::Cxx(obj));
    m.mem_mut().write_u32(block + BLOCK_TYPE, ti);
    m.mem_mut().write_u32(block + BLOCK_DTOR, dtor);
    m.mem_mut().write_u32(block + BLOCK_ADJUSTED, obj);
    crate::objc::unwind_exception(m, block)
}

fn cxa_throw(m: &mut Machine) {
    let (obj, ti, dtor): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    throw_object(m, obj, ti, dtor);
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Held {
    block: GuestPtr,
    refs: u32,
    finished: bool,
}

fn hold(m: &mut Machine, obj: GuestPtr) {
    if let Some(h) = m.fw.cxx.except.held.get_mut(&obj) {
        h.refs += 1;
    }
}

fn in_flight(m: &Machine, block: GuestPtr) -> bool {
    m.fw.libc.unwinding == block || m.fw.libc.caught.iter().any(|c| c.block == block)
}

fn unhold(m: &mut Machine, obj: GuestPtr) {
    let Some(h) = m.fw.cxx.except.held.get_mut(&obj) else { return };
    h.refs = h.refs.saturating_sub(1);
    let h = *h;
    if h.refs == 0 {
        m.fw.cxx.except.held.remove(&obj);
        if h.finished && !in_flight(m, h.block) {
            free_block(m, h.block);
        }
    }
}

fn current_exception(m: &mut Machine) {
    let (dest,): (GuestPtr,) = m.args();
    let obj = match m.fw.libc.caught.last().map(|c| c.block) {
        Some(block) => match crate::objc::exceptions::thrown_of(m, block) {
            Thrown::Cxx(obj) => {
                let h = m.fw.cxx.except.held.entry(obj).or_insert(Held { block, refs: 0, finished: false });
                h.refs += 1;
                obj
            }
            Thrown::Objc(_) => 0,
        },
        None => 0,
    };
    m.mem_mut().write_u32(dest, obj);
    m.ret_u32(dest);
}

fn exception_ptr_copy(m: &mut Machine) {
    let (this, other): (GuestPtr, GuestPtr) = m.args();
    let obj = m.mem().read_u32(other);
    hold(m, obj);
    m.mem_mut().write_u32(this, obj);
    m.ret_u32(this);
}

pub fn assign_exception_ptr(m: &mut Machine, this: GuestPtr, other: GuestPtr) {
    let new = m.mem().read_u32(other);
    let old = m.mem().read_u32(this);
    if new != old {
        hold(m, new);
        m.mem_mut().write_u32(this, new);
        unhold(m, old);
    }
}

fn exception_ptr_assign(m: &mut Machine) {
    let (this, other): (GuestPtr, GuestPtr) = m.args();
    assign_exception_ptr(m, this, other);
    m.ret_u32(this);
}

pub fn make_exception_ptr(m: &mut Machine, obj: GuestPtr, ti: GuestPtr, dtor: GuestPtr) -> GuestPtr {
    let block = make_exception_object(m, Thrown::Cxx(obj));
    m.mem_mut().write_u32(block + BLOCK_TYPE, ti);
    m.mem_mut().write_u32(block + BLOCK_DTOR, dtor);
    m.mem_mut().write_u32(block + BLOCK_ADJUSTED, obj);
    m.fw.cxx.except.held.insert(obj, Held { block, refs: 1, finished: true });
    obj
}

pub fn release_exception_ptr(m: &mut Machine, p: GuestPtr) {
    let obj = m.mem().read_u32(p);
    m.mem_mut().write_u32(p, 0);
    unhold(m, obj);
}

fn exception_ptr_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let obj = m.mem().read_u32(this);
    m.mem_mut().write_u32(this, 0);
    unhold(m, obj);
    m.ret_u32(this);
}

pub fn rethrow_then(m: &mut Machine, p: GuestPtr, before_unwind: impl FnOnce(&mut Machine)) -> ! {
    let obj = m.mem().read_u32(p);
    let Some(h) = m.fw.cxx.except.held.get_mut(&obj) else {
        m.crash("std::rethrow_exception called with a null exception_ptr (std::terminate)");
    };
    h.finished = false;
    let block = h.block;
    before_unwind(m);
    m.mem_mut().write_u32(block + BLOCK_ADJUSTED, obj);
    crate::objc::exceptions::unwind(m, block)
}

fn rethrow_exception(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    rethrow_then(m, p, |_| {});
}

pub fn destroy(m: &mut Machine, block: GuestPtr) {
    let obj = m.mem().read_u32(block + 32);
    if let Some(h) = m.fw.cxx.except.held.get_mut(&obj) {
        h.finished = true;
        return;
    }
    free_block(m, block);
}

fn free_block(m: &mut Machine, block: GuestPtr) {
    let obj = m.mem().read_u32(block + 32);
    let dtor = m.mem().read_u32(block + BLOCK_DTOR);
    if dtor != 0 {
        m.call_guest(dtor, &[obj]);
    }
    m.heap.free(obj);
    m.heap.free(block);
}

fn guard_owner(m: &Machine, g: GuestPtr) -> Option<u32> {
    if m.mem().read_u8(g + 1) == 0 {
        return None;
    }
    Some(u32::from(m.mem().read_u16(g + 2)).wrapping_sub(1))
}

fn guard_acquire(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    if m.mem().read_u8(g) & 1 != 0 {
        m.ret_u32(0);
        return;
    }
    let me = crate::thread::current_id(m);
    if let Some(owner) = guard_owner(m, g) {
        if owner == me {
            m.crash("__cxa_guard_acquire: recursive initialization of a function-local static");
        }
        if !crate::thread::wait_until_held(m, "a function-local static that another thread is initializing", move |m| guard_owner(m, g).is_none(), move |m| guard_owner(m, g)) {
            return;
        }
        if m.mem().read_u8(g) & 1 != 0 {
            m.ret_u32(0);
            return;
        }
    }
    m.mem_mut().write_u8(g + 1, 1);
    m.mem_mut().write_u16(g + 2, (me as u16).wrapping_add(1));
    m.ret_u32(1);
}

fn guard_release(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    m.mem_mut().write_u8(g, 1);
    m.mem_mut().write_u8(g + 1, 0);
    m.mem_mut().write_u16(g + 2, 0);
}

fn guard_abort(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    m.mem_mut().write_u8(g + 1, 0);
    m.mem_mut().write_u16(g + 2, 0);
}

fn call_unexpected(m: &mut Machine) {
    let (block,): (GuestPtr,) = m.args();
    let d = describe(m, block);
    m.crash(&format!("std::unexpected() called after throwing {d}"));
}

fn demangle(m: &mut Machine) {
    let (name, buf, len, status): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let set_status = |m: &mut Machine, v: i32| {
        if status != 0 {
            m.mem_mut().write_u32(status, v as u32);
        }
    };
    if name == 0 || (buf != 0 && len == 0) {
        set_status(m, -3);
        m.ret_u32(0);
        return;
    }
    let raw = m.mem().cstr_bytes(name).to_vec();
    let text = match cpp_demangle::Symbol::new(&raw[..]).ok().and_then(|s| s.demangle(&cpp_demangle::DemangleOptions::default()).ok()) {
        Some(t) => t,
        None => {
            set_status(m, -2);
            m.ret_u32(0);
            return;
        }
    };
    let need = text.len() as u32 + 1;
    let have = if buf != 0 { m.mem().read_u32(len) } else { 0 };
    let out = if buf != 0 && have >= need {
        buf
    } else {
        if buf != 0 {
            m.heap.free(buf);
        }
        m.heap.alloc(need)
    };
    m.mem_mut().write_cstr(out, text.as_bytes());
    if len != 0 {
        m.mem_mut().write_u32(len, need.max(have));
    }
    set_status(m, 0);
    m.ret_u32(out);
}

pub(crate) fn std_vtable(m: &mut Machine, ti_key: &'static str) -> GuestPtr {
    let key: &'static str = match ti_key {
        "St9exception" => "vt.exception",
        "St8bad_cast" => "vt.bad_cast",
        "St10bad_typeid" => "vt.bad_typeid",
        "St9bad_alloc" => "vt.bad_alloc",
        "St13bad_exception" => "vt.bad_exception",
        "NSt8ios_base7failureE" => "vt.ios_base_failure",
        "St11logic_error" => "vt.logic_error",
        "St13runtime_error" => "vt.runtime_error",
        "St12out_of_range" => "vt.out_of_range",
        "St12length_error" => "vt.length_error",
        "St16invalid_argument" => "vt.invalid_argument",
        "St14overflow_error" => "vt.overflow_error",
        "St11range_error" => "vt.range_error",
        "NSt3__111regex_errorE" => "vt.regex_error",
        "NSt3__112system_errorE" => "vt.system_error",
        "NSt3__112future_errorE" => "vt.future_error",
        "NSt3__18ios_base7failureE" => "vt.ios_failure",
        _ => "vt.domain_error",
    };
    if let Some(v) = m.fw.cxx.except.vtables.get(key) {
        return *v;
    }
    let ti = type_info(m, ti_key);
    let carries = !matches!(ti_key, "St9exception" | "St8bad_cast" | "St10bad_typeid" | "St9bad_alloc" | "St13bad_exception");
    let (d1, d0, what) = if carries {
        let w = match m.fw.cxx.except.vtables.get("what") {
            Some(w) => *w,
            None => {
                let w = host_fn_trampoline(m, "std::logic_error::what()", message_what);
                m.fw.cxx.except.vtables.insert("what", w);
                w
            }
        };
        (host_fn_trampoline(m, "std::logic_error::~logic_error()", message_error_dtor), host_fn_trampoline(m, "std::logic_error::~logic_error() deleting", msg_dtor_deleting), w)
    } else {
        (host_fn_trampoline(m, "std::exception::~exception()", plain_dtor), host_fn_trampoline(m, "std::exception::~exception() deleting", plain_dtor_deleting), host_fn_trampoline(m, "std::exception::what()", plain_what))
    };
    let p = m.alloc_static(20);
    let mem = m.mem_mut();
    mem.write_u32(p, 0);
    mem.write_u32(p + 4, ti);
    mem.write_u32(p + 8, d1);
    mem.write_u32(p + 12, d0);
    mem.write_u32(p + 16, what);
    m.fw.cxx.except.vtables.insert(key, p);
    p
}

fn msg_dtor_deleting(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    cxxstr::destroy(m, this + 4);
    m.heap.free(this);
}

fn plain_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn plain_dtor_deleting(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.heap.free(this);
}

fn plain_what(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let vptr = m.mem().read_u32(this);
    let ti = m.mem().read_u32(vptr - 4);
    let name = String::from_utf8_lossy(&type_name(m, ti)).to_string();
    let text = cpp_demangle::Symbol::new(format!("_Z{name}").as_bytes()).ok().and_then(|s| s.demangle(&cpp_demangle::DemangleOptions::default()).ok()).unwrap_or(name);
    let p = m.alloc_static_cstr(&text);
    m.ret_u32(p);
}

pub fn construct_with_message(m: &mut Machine, this: GuestPtr, ti_key: &'static str, text: &[u8]) {
    let vt = std_vtable(m, ti_key);
    m.mem_mut().write_u32(this, vt + 8);
    cxxstr::construct(m, this + 4, text);
}

pub fn throw_std(m: &mut Machine, ti_key: &'static str, text: &str) -> ! {
    let obj = m.heap.alloc(8);
    construct_with_message(m, obj, ti_key, text.as_bytes());
    let ti = type_info(m, ti_key);
    let vt = std_vtable(m, ti_key);
    let d1 = m.mem().read_u32(vt + 8);
    throw_object(m, obj, ti, d1)
}

macro_rules! ctor_from_string {
    ($name:ident, $key:expr) => {
        fn $name(m: &mut Machine) {
            let (this, s): (GuestPtr, GuestPtr) = m.args();
            let text = cxxstr::contents(m, s);
            construct_with_message(m, this, $key, &text);
            m.ret_u32(this);
        }
    };
}

ctor_from_string!(runtime_error_ctor, "St13runtime_error");
ctor_from_string!(length_error_ctor, "St12length_error");
ctor_from_string!(invalid_argument_ctor, "St16invalid_argument");
ctor_from_string!(logic_error_ctor, "St11logic_error");
ctor_from_string!(out_of_range_ctor, "St12out_of_range");
ctor_from_string!(ios_base_failure_ctor, "NSt8ios_base7failureE");

fn message_error_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    cxxstr::destroy(m, this + 4);
    m.ret_u32(this);
}

fn message_what(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let r = m.mem().read_u32(this + 4);
    m.ret_u32(r);
}

fn exception_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn fixed_text(m: &mut Machine, text: &'static str) -> GuestPtr {
    if let Some(p) = m.fw.cxx.except.infos.get(text) {
        return *p;
    }
    let p = m.alloc_static_cstr(text);
    m.fw.cxx.except.infos.insert(text, p);
    p
}

macro_rules! fixed_what {
    ($name:ident, $text:expr) => {
        fn $name(m: &mut Machine) {
            let (_this,): (GuestPtr,) = m.args();
            let p = fixed_text(m, $text);
            m.ret_u32(p);
        }
    };
}

fixed_what!(exception_what, "std::exception");
fixed_what!(bad_alloc_what, "std::bad_alloc");
fixed_what!(bad_exception_what, "std::bad_exception");
fixed_what!(bad_cast_what, "std::bad_cast");
fixed_what!(bad_typeid_what, "std::bad_typeid");

fn throw_logic_error(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let text = m.mem().cstr(s);
    throw_std(m, "St11logic_error", &text);
}

macro_rules! ctor_from_cstr {
    ($name:ident, $key:expr) => {
        fn $name(m: &mut Machine) {
            let (this, s): (GuestPtr, GuestPtr) = m.args();
            let text = m.mem().cstr_bytes(s).to_vec();
            construct_with_message(m, this, $key, &text);
            m.ret_u32(this);
        }
    };
}

macro_rules! copy_ctor {
    ($name:ident, $key:expr) => {
        fn $name(m: &mut Machine) {
            let (this, other): (GuestPtr, GuestPtr) = m.args();
            let text = cxxstr::contents(m, other + 4);
            construct_with_message(m, this, $key, &text);
            m.ret_u32(this);
        }
    };
}

ctor_from_cstr!(logic_error_ctor_cstr, "St11logic_error");

fn logic_error_ctor_libcxx(m: &mut Machine) {
    let (this, s): (GuestPtr, GuestPtr) = m.args();
    let text = super::libcxx::contents(m, s);
    construct_with_message(m, this, "St11logic_error", &text);
    m.ret_u32(this);
}
ctor_from_cstr!(runtime_error_ctor_cstr, "St13runtime_error");
copy_ctor!(logic_error_copy, "St11logic_error");
copy_ctor!(runtime_error_copy, "St13runtime_error");

fn bad_cast_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let vt = std_vtable(m, "St8bad_cast");
    m.mem_mut().write_u32(this, vt + 8);
    m.ret_u32(this);
}

fn throw_out_of_range(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let text = m.mem().cstr(s);
    throw_std(m, "St12out_of_range", &text);
}

fn throw_length_error(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let text = m.mem().cstr(s);
    throw_std(m, "St12length_error", &text);
}

fn throw_invalid_argument(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let text = m.mem().cstr(s);
    throw_std(m, "St16invalid_argument", &text);
}

fn throw_bad_alloc(m: &mut Machine) {
    let obj = m.heap.alloc(4);
    let vt = std_vtable(m, "St9bad_alloc");
    m.mem_mut().write_u32(obj, vt + 8);
    let ti = type_info(m, "St9bad_alloc");
    throw_object(m, obj, ti, 0);
}

fn bad_alloc_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let vt = std_vtable(m, "St9bad_alloc");
    m.mem_mut().write_u32(this, vt + 8);
    m.ret_u32(this);
}

fn vt_bad_alloc(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St9bad_alloc")
}

fn ti_bad_alloc(m: &mut Machine) -> GuestPtr {
    type_info(m, "St9bad_alloc")
}

fn set_new_handler(m: &mut Machine) {
    let (handler,): (GuestPtr,) = m.args();
    let old = std::mem::replace(&mut m.fw.cxx.except.new_handler, handler);
    m.ret_u32(old);
}

pub fn bad_cast_vtable(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St8bad_cast")
}

fn throw_bad_cast(m: &mut Machine) {
    let obj = m.heap.alloc(4);
    let vt = std_vtable(m, "St8bad_cast");
    m.mem_mut().write_u32(obj, vt + 8);
    let ti = type_info(m, "St8bad_cast");
    throw_object(m, obj, ti, 0);
}

fn throw_bad_typeid(m: &mut Machine) {
    let obj = m.heap.alloc(4);
    let vt = std_vtable(m, "St10bad_typeid");
    m.mem_mut().write_u32(obj, vt + 8);
    let ti = type_info(m, "St10bad_typeid");
    throw_object(m, obj, ti, 0);
}

fn new_nothrow(m: &mut Machine) {
    let (size, _nt): (u32, GuestPtr) = m.args();
    let p = crate::libc::stdlib::guest_alloc(m, size.max(1));
    m.ret_u32(p);
}

fn delete_nothrow(m: &mut Machine) {
    let (p, _nt): (GuestPtr, GuestPtr) = m.args();
    crate::libc::stdlib::release_block(m, p, "operator delete");
}

macro_rules! ti_data {
    ($name:ident, $key:expr) => {
        fn $name(m: &mut Machine) -> GuestPtr {
            type_info(m, $key)
        }
    };
}

ti_data!(ti_exception, "St9exception");
ti_data!(ti_logic_error, "St11logic_error");
ti_data!(ti_runtime_error, "St13runtime_error");
ti_data!(ti_regex_error, "NSt3__111regex_errorE");

fn regex_error_text(code: u32) -> &'static str {
    match code {
        1 => "The expression contained an invalid collating element name.",
        2 => "The expression contained an invalid character class name.",
        3 => "The expression contained an invalid escaped character, or a trailing escape.",
        4 => "The expression contained an invalid back reference.",
        5 => "The expression contained mismatched [ and ].",
        6 => "The expression contained mismatched ( and ).",
        7 => "The expression contained mismatched { and }.",
        8 => "The expression contained an invalid range in a {} expression.",
        9 => "The expression contained an invalid character range, such as [b-a] in most encodings.",
        10 => "There was insufficient memory to convert the expression into a finite state machine.",
        11 => "One of *?+{ was not preceded by a valid regular expression.",
        12 => "The complexity of an attempted match against a regular expression exceeded a pre-set level.",
        13 => "There was insufficient memory to determine whether the regular expression could match the specified character sequence.",
        14 => "An invalid regex grammar has been requested.",
        15 => "An empty regex is not allowed in the POSIX grammar.",
        _ => "Unknown error type",
    }
}

fn regex_error_ctor(m: &mut Machine) {
    let (this, code): (GuestPtr, u32) = m.args();
    construct_with_message(m, this, "NSt3__111regex_errorE", regex_error_text(code).as_bytes());
    m.mem_mut().write_u32(this + 8, code);
    m.ret_u32(this);
}
ti_data!(ti_bad_cast, "St8bad_cast");
ti_data!(ti_bad_typeid, "St10bad_typeid");
ti_data!(ti_pkc, "PKc");
ti_data!(ti_pc, "Pc");
ti_data!(ti_pkv, "PKv");
ti_data!(ti_pv, "Pv");
ti_data!(ti_h, "h");
ti_data!(ti_ostream, "So");
ti_data!(ti_b, "b");
ti_data!(ti_a, "a");
ti_data!(ti_c, "c");
ti_data!(ti_d, "d");
ti_data!(ti_e, "e");
ti_data!(ti_bad_exception, "St13bad_exception");
ti_data!(ti_f, "f");
ti_data!(ti_i, "i");
ti_data!(ti_j, "j");
ti_data!(ti_l, "l");
ti_data!(ti_m, "m");
ti_data!(ti_s, "s");
ti_data!(ti_t, "t");
ti_data!(ti_v, "v");
ti_data!(ti_x, "x");
ti_data!(ti_y, "y");

fn vt_pointer(m: &mut Machine) -> GuestPtr {
    abi_vtable(m, "pointer")
}

fn vt_enum(m: &mut Machine) -> GuestPtr {
    abi_vtable(m, "enum")
}

fn vt_function(m: &mut Machine) -> GuestPtr {
    abi_vtable(m, "function")
}

fn vt_fundamental(m: &mut Machine) -> GuestPtr {
    abi_vtable(m, "fundamental")
}

fn vt_logic_error(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St11logic_error")
}

fn vt_runtime_error(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St13runtime_error")
}

fn vt_out_of_range(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St12out_of_range")
}

fn vt_invalid_argument(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St16invalid_argument")
}

fn vt_length_error(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St12length_error")
}

fn vt_range_error(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St11range_error")
}

ti_data!(ti_out_of_range, "St12out_of_range");
ti_data!(ti_invalid_argument, "St16invalid_argument");
ti_data!(ti_length_error, "St12length_error");
ti_data!(ti_range_error, "St11range_error");

fn vt_exception(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St9exception")
}

fn vt_bad_cast(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St8bad_cast")
}

fn vt_bad_typeid(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St10bad_typeid")
}

fn vt_bad_exception(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "St13bad_exception")
}

fn vt_ios_base_failure(m: &mut Machine) -> GuestPtr {
    std_vtable(m, "NSt8ios_base7failureE")
}

ti_data!(ti_ios_base_failure, "NSt8ios_base7failureE");

fn nothrow_tag(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.except.nothrow == 0 {
        m.fw.cxx.except.nothrow = m.alloc_static(4);
    }
    m.fw.cxx.except.nothrow
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("___cxa_allocate_exception", allocate_exception),
    ("___cxa_free_exception", free_exception),
    ("___cxa_throw", cxa_throw),
    ("__ZNSt3__111regex_errorC1ENS_15regex_constants10error_typeE", regex_error_ctor),
    ("__ZNSt3__111regex_errorC2ENS_15regex_constants10error_typeE", regex_error_ctor),
    ("__ZNSt3__111regex_errorD1Ev", message_error_dtor),
    ("__ZNSt3__111regex_errorD2Ev", message_error_dtor),
    ("__ZSt17current_exceptionv", current_exception),
    ("__ZSt17rethrow_exceptionSt13exception_ptr", rethrow_exception),
    ("__ZNSt13exception_ptrC1ERKS_", exception_ptr_copy),
    ("__ZNSt13exception_ptrC2ERKS_", exception_ptr_copy),
    ("__ZNSt13exception_ptraSERKS_", exception_ptr_assign),
    ("__ZNSt13exception_ptrD1Ev", exception_ptr_dtor),
    ("__ZNSt13exception_ptrD2Ev", exception_ptr_dtor),
    ("___cxa_guard_acquire", guard_acquire),
    ("___cxa_guard_release", guard_release),
    ("___cxa_guard_abort", guard_abort),
    ("___cxa_call_unexpected", call_unexpected),
    ("___cxa_demangle", demangle),
    ("__ZNSt13runtime_errorC1ERKSs", runtime_error_ctor),
    ("__ZNSt13runtime_errorC2ERKSs", runtime_error_ctor),
    ("__ZNSt11logic_errorC1ERKSs", logic_error_ctor),
    ("__ZNSt11logic_errorC2ERKSs", logic_error_ctor),
    ("__ZNSt12length_errorC1ERKSs", length_error_ctor),
    ("__ZNSt12length_errorC2ERKSs", length_error_ctor),
    ("__ZNSt16invalid_argumentC1ERKSs", invalid_argument_ctor),
    ("__ZNSt16invalid_argumentC2ERKSs", invalid_argument_ctor),
    ("__ZNSt12out_of_rangeC1ERKSs", out_of_range_ctor),
    ("__ZNSt12out_of_rangeC2ERKSs", out_of_range_ctor),
    ("__ZNSt13runtime_errorD1Ev", message_error_dtor),
    ("__ZNSt13runtime_errorD2Ev", message_error_dtor),
    ("__ZNSt11logic_errorD1Ev", message_error_dtor),
    ("__ZNSt11logic_errorD2Ev", message_error_dtor),
    ("__ZNKSt13runtime_error4whatEv", message_what),
    ("__ZNKSt11logic_error4whatEv", message_what),
    ("__ZNSt11logic_errorC1EPKc", logic_error_ctor_cstr),
    ("__ZNSt11logic_errorC2ERKNSt3__112basic_stringIcNS0_11char_traitsIcEENS0_9allocatorIcEEEE", logic_error_ctor_libcxx),
    ("__ZNSt11logic_errorC1ERKNSt3__112basic_stringIcNS0_11char_traitsIcEENS0_9allocatorIcEEEE", logic_error_ctor_libcxx),
    ("__ZNSt11logic_errorC2EPKc", logic_error_ctor_cstr),
    ("__ZNSt11logic_errorC1ERKS_", logic_error_copy),
    ("__ZNSt11logic_errorC2ERKS_", logic_error_copy),
    ("__ZNSt13runtime_errorC1EPKc", runtime_error_ctor_cstr),
    ("__ZNSt13runtime_errorC2EPKc", runtime_error_ctor_cstr),
    ("__ZNSt13runtime_errorC1ERKS_", runtime_error_copy),
    ("__ZNSt13runtime_errorC2ERKS_", runtime_error_copy),
    ("__ZNSt12out_of_rangeD1Ev", message_error_dtor),
    ("__ZNSt12out_of_rangeD2Ev", message_error_dtor),
    ("__ZNSt16invalid_argumentD1Ev", message_error_dtor),
    ("__ZNSt16invalid_argumentD2Ev", message_error_dtor),
    ("__ZNSt12length_errorD1Ev", message_error_dtor),
    ("__ZNSt12length_errorD2Ev", message_error_dtor),
    ("__ZNSt11range_errorD1Ev", message_error_dtor),
    ("__ZNSt11range_errorD2Ev", message_error_dtor),
    ("__ZNSt8bad_castC1Ev", bad_cast_ctor),
    ("__ZNSt8bad_castC2Ev", bad_cast_ctor),
    ("__ZNSt9exceptionD1Ev", exception_dtor),
    ("__ZNSt9exceptionD2Ev", exception_dtor),
    ("__ZNSt13bad_exceptionD2Ev", exception_dtor),
    ("__ZNSt13bad_exceptionD1Ev", exception_dtor),
    ("__ZNKSt9exception4whatEv", exception_what),
    ("__ZNKSt9bad_alloc4whatEv", bad_alloc_what),
    ("__ZNKSt13bad_exception4whatEv", bad_exception_what),
    ("__ZNSt8bad_castD1Ev", exception_dtor),
    ("__ZNSt9bad_allocC1Ev", bad_alloc_ctor),
    ("__ZNSt9bad_allocC2Ev", bad_alloc_ctor),
    ("__ZNSt9bad_allocD1Ev", exception_dtor),
    ("__ZNSt9bad_allocD2Ev", exception_dtor),
    ("__ZSt15set_new_handlerPFvvE", set_new_handler),
    ("__ZNSt8bad_castD2Ev", exception_dtor),
    ("__ZNSt8bad_castD0Ev", plain_dtor_deleting),
    ("__ZNKSt8bad_cast4whatEv", bad_cast_what),
    ("__ZNSt10bad_typeidD1Ev", exception_dtor),
    ("__ZNSt10bad_typeidD2Ev", exception_dtor),
    ("__ZNSt10bad_typeidD0Ev", plain_dtor_deleting),
    ("__ZNKSt10bad_typeid4whatEv", bad_typeid_what),
    ("__ZNSt13bad_exceptionD0Ev", plain_dtor_deleting),
    ("__ZNSt8ios_base7failureC1ERKSs", ios_base_failure_ctor),
    ("__ZNSt8ios_base7failureC2ERKSs", ios_base_failure_ctor),
    ("__ZNSt8ios_base7failureD1Ev", message_error_dtor),
    ("__ZNSt8ios_base7failureD2Ev", message_error_dtor),
    ("__ZNSt8ios_base7failureD0Ev", msg_dtor_deleting),
    ("__ZNKSt8ios_base7failure4whatEv", message_what),
    ("__ZSt19__throw_logic_errorPKc", throw_logic_error),
    ("__ZSt20__throw_out_of_rangePKc", throw_out_of_range),
    ("__ZSt20__throw_length_errorPKc", throw_length_error),
    ("__ZSt24__throw_invalid_argumentPKc", throw_invalid_argument),
    ("__ZSt17__throw_bad_allocv", throw_bad_alloc),
    ("__ZSt16__throw_bad_castv", throw_bad_cast),
    ("___cxa_bad_cast", throw_bad_cast),
    ("___cxa_bad_typeid", throw_bad_typeid),
    ("__ZnwmRKSt9nothrow_t", new_nothrow),
    ("__ZnamRKSt9nothrow_t", new_nothrow),
    ("__ZdlPvRKSt9nothrow_t", delete_nothrow),
    ("__ZdaPvRKSt9nothrow_t", delete_nothrow),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("__ZTISt9exception", ti_exception),
    ("__ZTISt11logic_error", ti_logic_error),
    ("__ZTISt13runtime_error", ti_runtime_error),
    ("__ZTINSt3__111regex_errorE", ti_regex_error),
    ("__ZTISt8bad_cast", ti_bad_cast),
    ("__ZTISt10bad_typeid", ti_bad_typeid),
    ("__ZTISt9bad_alloc", ti_bad_alloc),
    ("__ZTVSt9bad_alloc", vt_bad_alloc),
    ("__ZTIPKc", ti_pkc),
    ("__ZTIPKv", ti_pkv),
    ("__ZTIPv", ti_pv),
    ("__ZTIh", ti_h),
    ("__ZTISo", ti_ostream),
    ("__ZTIPc", ti_pc),
    ("__ZTIb", ti_b),
    ("__ZTIa", ti_a),
    ("__ZTIc", ti_c),
    ("__ZTId", ti_d),
    ("__ZTIe", ti_e),
    ("__ZTISt13bad_exception", ti_bad_exception),
    ("__ZTIf", ti_f),
    ("__ZTIi", ti_i),
    ("__ZTIj", ti_j),
    ("__ZTIl", ti_l),
    ("__ZTIm", ti_m),
    ("__ZTIs", ti_s),
    ("__ZTIt", ti_t),
    ("__ZTIv", ti_v),
    ("__ZTIx", ti_x),
    ("__ZTIy", ti_y),
    ("__ZTVN10__cxxabiv119__pointer_type_infoE", vt_pointer),
    ("__ZTVN10__cxxabiv120__function_type_infoE", vt_function),
    ("__ZTVN10__cxxabiv116__enum_type_infoE", vt_enum),
    ("__ZTVN10__cxxabiv123__fundamental_type_infoE", vt_fundamental),
    ("__ZTVSt11logic_error", vt_logic_error),
    ("__ZTVSt13runtime_error", vt_runtime_error),
    ("__ZTVSt9exception", vt_exception),
    ("__ZTVSt8bad_cast", vt_bad_cast),
    ("__ZTVSt10bad_typeid", vt_bad_typeid),
    ("__ZTVSt13bad_exception", vt_bad_exception),
    ("__ZTVNSt8ios_base7failureE", vt_ios_base_failure),
    ("__ZTINSt8ios_base7failureE", ti_ios_base_failure),
    ("__ZTVSt12out_of_range", vt_out_of_range),
    ("__ZTVSt16invalid_argument", vt_invalid_argument),
    ("__ZTVSt12length_error", vt_length_error),
    ("__ZTISt12out_of_range", ti_out_of_range),
    ("__ZTISt16invalid_argument", ti_invalid_argument),
    ("__ZTISt12length_error", ti_length_error),
    ("__ZTISt11range_error", ti_range_error),
    ("__ZTVSt11range_error", vt_range_error),
    ("__ZSt7nothrow", nothrow_tag),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;
    use appemulon_cpu::GuestPtr;

    fn symbol(b: &mut Bench, name: &str) -> GuestPtr {
        crate::dyld::resolve_symbol(&mut b.m, name).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn standard_exceptions_name_themselves_through_their_vtables() {
        let mut b = Bench::new();
        for (vt, what, text) in [
            ("__ZTVSt8bad_cast", "__ZNKSt8bad_cast4whatEv", "std::bad_cast"),
            ("__ZTVSt10bad_typeid", "__ZNKSt10bad_typeid4whatEv", "std::bad_typeid"),
            ("__ZTVSt13bad_exception", "__ZNKSt13bad_exception4whatEv", "std::bad_exception"),
        ] {
            let v = symbol(&mut b, vt);
            let obj = b.alloc(4);
            b.m.mem_mut().write_u32(obj, v + 8);
            let slot = b.read_u32(v + 16);
            let r = b.m.call_guest(slot, &[obj]).0;
            assert_eq!(b.read_cstr(r), text);
            let direct = b.call_u32(what, &[obj]);
            assert_eq!(b.read_cstr(direct), text);
            assert_eq!(b.call_u32(what, &[obj]), direct);
        }
    }

    #[test]
    fn ios_base_failure_carries_its_message() {
        let mut b = Bench::new();
        let msg = b.alloc(4);
        super::cxxstr::construct(&mut b.m, msg, b"basic_ios::clear");
        let obj = b.alloc(8);
        assert_eq!(b.call_u32("__ZNSt8ios_base7failureC1ERKSs", &[obj, msg]), obj);
        let vt = symbol(&mut b, "__ZTVNSt8ios_base7failureE");
        assert_eq!(b.read_u32(obj), vt + 8);
        let ti = symbol(&mut b, "__ZTINSt8ios_base7failureE");
        assert_eq!(b.read_u32(vt + 4), ti);
        assert_eq!(b.read_u32(ti + 8), symbol(&mut b, "__ZTISt9exception"));
        let r = b.call_u32("__ZNKSt8ios_base7failure4whatEv", &[obj]);
        assert_eq!(b.read_cstr(r), "basic_ios::clear");
        assert_eq!(b.call_u32("__ZNSt8ios_base7failureD2Ev", &[obj]), obj);
    }
}
