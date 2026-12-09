use super::{is_kind_of, msg, Id};
use crate::{GuestUnwind, Machine};
use appemulon_cpu::GuestPtr;

const DW_EH_PE_OMIT: u8 = 0xff;

pub const EXC_CLASS_OBJC: u64 = 0x4f424a43_4f424a43;
pub const EXC_CLASS_CXX: u64 = 0x474e5543_432b2b00;

struct Lsda {
    ttype_base: Option<GuestPtr>,
    ttype_enc: u8,
    call_sites: GuestPtr,
    action_table: GuestPtr,
}

fn uleb(m: &Machine, p: &mut GuestPtr) -> u32 {
    let mut result = 0u32;
    let mut shift = 0;
    loop {
        let b = m.mem().read_u8(*p);
        *p += 1;
        result |= ((b & 0x7f) as u32) << shift;
        shift += 7;
        if b & 0x80 == 0 {
            return result;
        }
    }
}

fn sleb(m: &Machine, p: &mut GuestPtr) -> i32 {
    let mut result = 0i32;
    let mut shift = 0;
    loop {
        let b = m.mem().read_u8(*p);
        *p += 1;
        result |= ((b & 0x7f) as i32) << shift;
        shift += 7;
        if b & 0x80 == 0 {
            if shift < 32 && (b & 0x40) != 0 {
                result |= -1i32 << shift;
            }
            return result;
        }
    }
}

fn encoded_size(enc: u8) -> u32 {
    match enc & 0x0f {
        0x00 | 0x03 | 0x0b => 4,
        0x02 | 0x0a => 2,
        0x04 | 0x0c => 8,
        _ => 4,
    }
}

fn read_encoded(m: &Machine, p: &mut GuestPtr, enc: u8) -> GuestPtr {
    let start = *p;
    let raw = match enc & 0x0f {
        0x00 | 0x03 | 0x0b => {
            let v = m.mem().read_u32(*p);
            *p += 4;
            v
        }
        0x01 => uleb(m, p),
        0x09 => sleb(m, p) as u32,
        0x02 => {
            let v = m.mem().read_u16(*p) as u32;
            *p += 2;
            v
        }
        0x0a => {
            let v = m.mem().read_u16(*p) as i16 as i32 as u32;
            *p += 2;
            v
        }
        _ => m.crash(&format!("unsupported DWARF pointer encoding {enc:#x}")),
    };
    if raw == 0 {
        return 0;
    }
    let mut v = match enc & 0x70 {
        0x00 => raw,
        0x10 => start.wrapping_add(raw),
        _ => m.crash(&format!("unsupported DWARF pointer application {enc:#x}")),
    };
    if enc & 0x80 != 0 {
        v = m.mem().read_u32(v);
    }
    v
}

fn parse_lsda(m: &Machine, lsda: GuestPtr) -> Lsda {
    let mut p = lsda;
    let lp_enc = m.mem().read_u8(p);
    p += 1;
    if lp_enc != DW_EH_PE_OMIT {
        read_encoded(m, &mut p, lp_enc);
    }
    let ttype_enc = m.mem().read_u8(p);
    p += 1;
    let ttype_base = if ttype_enc != DW_EH_PE_OMIT {
        let off = uleb(m, &mut p);
        Some(p + off)
    } else {
        None
    };
    p += 1;
    let len = uleb(m, &mut p);
    Lsda {
        ttype_base,
        ttype_enc,
        call_sites: p,
        action_table: p + len,
    }
}

enum Action {
    None,
    Cleanup(u32),
    Handler(u32, i32, GuestPtr),
}

fn type_matches(m: &Machine, exc: &Thrown, block: GuestPtr, type_ptr: GuestPtr, objc_personality: bool) -> Option<GuestPtr> {
    match exc {
        Thrown::Objc(obj) => {
            if type_ptr == 0 {
                return Some(*obj);
            }
            if !objc_personality {
                return None;
            }
            let cls = m.mem().read_u32(type_ptr + 8);
            if cls == 0 {
                return Some(*obj);
            }
            let name = m.objc.class_name(cls).to_string();
            is_kind_of(m, *obj, &name).then_some(*obj)
        }
        Thrown::Cxx(_) => crate::cxx::except::catch_adjust(m, block, type_ptr),
    }
}

fn thrown_summary(m: &Machine, exc: &Thrown) -> String {
    let Thrown::Objc(obj) = exc else { return String::new() };
    let Some(d) = m.objc.host::<crate::foundation::exception::ExceptionData>(*obj) else { return String::new() };
    let text = |id: u32| m.objc.host::<crate::foundation::string::StringData>(id).map(|s| s.s.clone()).unwrap_or_default();
    format!(": '{}', reason: '{}'", text(d.name), text(d.reason))
}

fn frame_action(m: &Machine, fc: GuestPtr, exc: &Thrown, block: GuestPtr) -> Action {
    let call_site = m.mem().read_i32(fc + 4);
    if call_site < 0 {
        return Action::None;
    }
    if call_site == 0 {
        m.crash(&format!("exception reached a no-throw region (std::terminate){}", thrown_summary(m, exc)));
    }
    let lsda_ptr = m.mem().read_u32(fc + 28);
    if lsda_ptr == 0 {
        return Action::None;
    }
    let personality = m.mem().read_u32(fc + 24);
    let objc_personality = m
        .dyld
        .lookup_symbol("___objc_personality_v0")
        .is_some_and(|a| a == personality);
    let lsda = parse_lsda(m, lsda_ptr);
    let mut p = lsda.call_sites;
    let mut lp = 0;
    let mut action = 0;
    for _ in 0..call_site {
        lp = uleb(m, &mut p);
        action = uleb(m, &mut p);
    }
    if action == 0 {
        return Action::Cleanup(lp);
    }
    let mut ap = lsda.action_table + action - 1;
    let mut has_cleanup = false;
    loop {
        let filter = sleb(m, &mut ap);
        let disp_pos = ap;
        let disp = sleb(m, &mut ap);
        if filter > 0 {
            let base = lsda
                .ttype_base
                .unwrap_or_else(|| m.crash("LSDA catch clause without type table"));
            let mut tp = base - filter as u32 * encoded_size(lsda.ttype_enc);
            let ty = read_encoded(m, &mut tp, lsda.ttype_enc);
            if let Some(adjusted) = type_matches(m, exc, block, ty, objc_personality) {
                return Action::Handler(lp, filter, adjusted);
            }
        } else if filter == 0 {
            has_cleanup = true;
        }
        if disp == 0 {
            break;
        }
        ap = (disp_pos as i32 + disp) as u32;
    }
    if has_cleanup {
        Action::Cleanup(lp)
    } else {
        Action::None
    }
}

#[derive(Clone, Copy)]
pub enum Thrown {
    Objc(Id),
    Cxx(GuestPtr),
}

pub fn make_exception_object(m: &mut Machine, exc: Thrown) -> GuestPtr {
    let block = m.heap.alloc(48);
    m.mem_mut().fill(block, 0, 48);
    match exc {
        Thrown::Objc(obj) => {
            m.mem_mut().write_u64(block, EXC_CLASS_OBJC);
            m.mem_mut().write_u32(block + 32, obj);
        }
        Thrown::Cxx(p) => {
            m.mem_mut().write_u64(block, EXC_CLASS_CXX);
            m.mem_mut().write_u32(block + 32, p);
        }
    }
    block
}

pub fn thrown_of(m: &Machine, block: GuestPtr) -> Thrown {
    let obj = m.mem().read_u32(block + 32);
    if m.mem().read_u64(block) == EXC_CLASS_OBJC {
        Thrown::Objc(obj)
    } else {
        Thrown::Cxx(obj)
    }
}

fn uncaught(m: &mut Machine, exc: Thrown) -> ! {
    match exc {
        Thrown::Objc(obj) => {
            let handler = m.fw.foundation.uncaught_handler;
            if handler != 0 {
                m.call_guest(handler, &[obj]);
            }
            let name_obj = msg(m, obj, "name", &[]);
            let reason_obj = msg(m, obj, "reason", &[]);
            let name = crate::foundation::string::to_rust(m, name_obj);
            let reason = crate::foundation::string::to_rust(m, reason_obj);
            m.crash(&format!(
                "Terminating app due to uncaught exception '{name}', reason: '{reason}'"
            ))
        }
        Thrown::Cxx(_) => {
            let block = m.fw.libc.unwinding;
            let d = crate::cxx::except::describe(m, block);
            m.crash(&format!("terminate called after throwing {d}"))
        }
    }
}

pub fn unwind(m: &mut Machine, block: GuestPtr) -> ! {
    let exc = thrown_of(m, block);
    m.fw.libc.unwinding = block;
    let mut fc = crate::libc::sjlj_head(m);
    let mut found = false;
    while fc != 0 {
        if let Action::Handler(..) = frame_action(m, fc, &exc, block) {
            found = true;
            break;
        }
        fc = m.mem().read_u32(fc);
    }
    if !found {
        uncaught(m, exc);
    }
    let mut fc = crate::libc::sjlj_head(m);
    while fc != 0 {
        let (lp, selector) = match frame_action(m, fc, &exc, block) {
            Action::None => {
                fc = m.mem().read_u32(fc);
                continue;
            }
            Action::Cleanup(lp) => (lp, 0),
            Action::Handler(lp, f, adjusted) => {
                if let Thrown::Cxx(_) = exc {
                    m.mem_mut().write_u32(block + crate::cxx::except::BLOCK_ADJUSTED, adjusted);
                }
                (lp, f)
            }
        };
        crate::libc::set_sjlj_head(m, fc);
        let mem = m.mem_mut();
        mem.write_u32(fc + 8, block);
        mem.write_u32(fc + 12, selector as u32);
        mem.write_u32(fc + 4, lp);
        let fp = mem.read_u32(fc + 32);
        let resume = mem.read_u32(fc + 36);
        let sp = mem.read_u32(fc + 40);
        jump_to(m, fp, sp, resume);
    }
    uncaught(m, exc)
}

fn jump_to(m: &mut Machine, fp: u32, sp: u32, pc: u32) -> ! {
    m.cpu.set_reg(7, fp);
    m.cpu.set_reg(13, sp);
    m.cpu.set_pc_with_thumb(pc);
    std::panic::resume_unwind(Box::new(GuestUnwind { sp }))
}

pub fn thrown_ptr(m: &Machine, block: GuestPtr) -> GuestPtr {
    match thrown_of(m, block) {
        Thrown::Objc(o) => o,
        Thrown::Cxx(_) => m.mem().read_u32(block + crate::cxx::except::BLOCK_ADJUSTED),
    }
}

pub fn begin_catch(m: &mut Machine, block: GuestPtr) -> GuestPtr {
    match m.fw.libc.caught.last_mut() {
        Some(c) if c.block == block => {
            c.count += 1;
            c.rethrown = false;
        }
        _ => m.fw.libc.caught.push(crate::libc::Caught { block, count: 1, rethrown: false }),
    }
    if m.fw.libc.unwinding == block {
        m.fw.libc.unwinding = 0;
    }
    thrown_ptr(m, block)
}

pub fn end_catch(m: &mut Machine) {
    let Some(c) = m.fw.libc.caught.last_mut() else {
        m.crash("__cxa_end_catch with no exception being handled");
    };
    c.count = c.count.saturating_sub(1);
    if c.count > 0 {
        return;
    }
    let Some(done) = m.fw.libc.caught.pop() else { return };
    if !done.rethrown {
        if let Thrown::Cxx(_) = thrown_of(m, done.block) {
            crate::cxx::except::destroy(m, done.block);
        }
    }
}

pub fn rethrow(m: &mut Machine, what: &str) -> ! {
    let Some(c) = m.fw.libc.caught.last_mut() else {
        m.crash(&format!("{what} with no exception being handled (std::terminate)"));
    };
    c.rethrown = true;
    let block = c.block;
    unwind(m, block)
}

fn ehtype_noop(_m: &mut Machine) {}

fn ehtype_false(m: &mut Machine) {
    m.ret_bool(false);
}

fn ehtype_vtable_addr(m: &mut Machine) -> GuestPtr {
    match crate::dyld::resolve_symbol(m, "_objc_ehtype_vtable") {
        Ok(p) => p,
        Err(e) => m.crash(&format!("_objc_ehtype_vtable: {e}")),
    }
}

fn ehtype_do_catch(m: &mut Machine) {
    let (catch_ti, throw_ti, throw_obj_p, _outer): (GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    let vt = ehtype_vtable_addr(m);
    if throw_ti == 0 || m.mem().read_u32(throw_ti) != vt + 8 {
        m.ret_bool(false);
        return;
    }
    let obj = m.mem().read_u32(throw_obj_p);
    let cls = m.mem().read_u32(catch_ti + 8);
    let caught = cls == 0 || {
        let name = m.objc.class_name(cls).to_string();
        obj != 0 && is_kind_of(m, obj, &name)
    };
    m.ret_bool(caught);
}

pub fn ehtype_vtable(m: &mut Machine) -> GuestPtr {
    let noop = crate::dyld::host_fn_trampoline(m, "_objc_exception_noop", ehtype_noop);
    let no = crate::dyld::host_fn_trampoline(m, "_objc_exception_false", ehtype_false);
    let catch = crate::dyld::host_fn_trampoline(m, "_objc_exception_do_catch", ehtype_do_catch);
    let words = [0, 0, noop, noop, no, no, catch, no, no, no];
    let p = m.alloc_static(words.len() as u32 * 4);
    for (i, w) in words.iter().enumerate() {
        m.mem_mut().write_u32(p + i as u32 * 4, *w);
    }
    p
}

fn ehtype_for(m: &mut Machine, name: &str, cls: GuestPtr) -> GuestPtr {
    let vt = ehtype_vtable_addr(m);
    let p = m.alloc_static(12);
    let name = m.alloc_static_cstr(name);
    m.mem_mut().write_u32(p, vt + 8);
    m.mem_mut().write_u32(p + 4, name);
    m.mem_mut().write_u32(p + 8, cls);
    p
}

pub fn ehtype_id(m: &mut Machine) -> GuestPtr {
    ehtype_for(m, "id", 0)
}

pub fn ehtype_symbol(m: &mut Machine, class: &str) -> Option<GuestPtr> {
    let cls = m.objc.class_named(class)?;
    Some(ehtype_for(m, class, cls))
}

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[("_objc_ehtype_vtable", ehtype_vtable)];

pub fn throw_objc_exception(m: &mut Machine, obj: Id) -> ! {
    let data = m.objc.host::<crate::foundation::exception::ExceptionData>(obj).map(|d| (d.name, d.reason));
    if let Some((n, r)) = data {
        let n = if n == 0 { String::new() } else { crate::foundation::string::to_rust(m, n) };
        let r = if r == 0 { String::new() } else { crate::foundation::string::to_rust(m, r) };
        if m.options.trace {
            eprintln!("[trace] exception {n}: {r}");
        }
        m.fw.libc.last_exception = format!("{n}: {r}");
    }
    let block = make_exception_object(m, Thrown::Objc(obj));
    unwind(m, block)
}

pub fn raise_exception(m: &mut Machine, name: &str, reason: &str) -> ! {
    let exc = crate::foundation::exception::new_exception(m, name, reason);
    throw_objc_exception(m, exc)
}
