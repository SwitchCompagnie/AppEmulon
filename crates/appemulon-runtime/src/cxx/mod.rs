pub mod algorithm;
pub mod codecvt;
pub mod except;
pub mod future;
pub mod libcxx;
pub mod libcxx_io;
pub mod regex;
pub mod stream;
pub mod string;
pub mod system_error;
pub mod thread;
pub mod wstring;
pub(crate) mod tree;

use crate::frameworks::DataFn;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub empty_rep: GuestPtr,
    pub empty_wrep: GuestPtr,
    pub streams: stream::Streams,
    pub class_ti_vt: GuestPtr,
    pub si_ti_vt: GuestPtr,
    pub vmi_ti_vt: GuestPtr,
    pub except: except::State,
    pub libcxx_io: libcxx_io::State,
    pub terminate_handler: GuestPtr,
    pub default_terminate: GuestPtr,
    #[serde(default)]
    pub thread_local_data: GuestPtr,
    #[serde(default)]
    pub system_error: system_error::State,
    #[serde(default)]
    pub future: future::State,
}

fn op_new(m: &mut Machine) {
    let (size,): (u32,) = m.args();
    let p = crate::libc::stdlib::guest_alloc(m, size);
    m.ret_u32(p);
}

fn op_delete(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    crate::libc::stdlib::release_block(m, p, "operator delete");
}

fn cxa_begin_catch(m: &mut Machine) {
    let (block,): (GuestPtr,) = m.args();
    let r = crate::objc::exceptions::begin_catch(m, block);
    m.ret_u32(r);
}

fn cxa_get_exception_ptr(m: &mut Machine) {
    let (block,): (GuestPtr,) = m.args();
    let r = crate::objc::exceptions::thrown_ptr(m, block);
    m.ret_u32(r);
}

fn cxa_current_exception_type(m: &mut Machine) {
    let r = match m.fw.libc.caught.last().map(|c| c.block) {
        Some(block) if matches!(crate::objc::exceptions::thrown_of(m, block), crate::objc::exceptions::Thrown::Cxx(_)) => {
            m.mem().read_u32(block + except::BLOCK_TYPE)
        }
        _ => 0,
    };
    m.ret_u32(r);
}

fn uncaught_exception(m: &mut Machine) {
    let r = m.fw.libc.unwinding != 0;
    m.ret_u32(r as u32);
}

fn cxa_end_catch(m: &mut Machine) {
    crate::objc::exceptions::end_catch(m);
}

fn cxa_rethrow(m: &mut Machine) {
    crate::objc::exceptions::rethrow(m, "__cxa_rethrow");
}

fn default_terminate_handler(m: &mut Machine) {
    m.crash("std::terminate() called");
}

fn default_terminate(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.default_terminate == 0 {
        m.fw.cxx.default_terminate = crate::dyld::host_fn_trampoline(m, "<default terminate handler>", default_terminate_handler);
    }
    m.fw.cxx.default_terminate
}

fn current_terminate(m: &mut Machine) -> GuestPtr {
    match m.fw.cxx.terminate_handler {
        0 => default_terminate(m),
        h => h,
    }
}

fn set_terminate(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let old = current_terminate(m);
    m.fw.cxx.terminate_handler = f;
    m.ret_u32(old);
}

fn get_terminate(m: &mut Machine) {
    let r = current_terminate(m);
    m.ret_u32(r);
}

fn terminate(m: &mut Machine) {
    let h = current_terminate(m);
    if h != m.fw.cxx.default_terminate {
        m.call_guest(h, &[]);
        m.crash("std::terminate(): the terminate handler returned");
    }
    m.crash("std::terminate() called");
}

fn gxx_personality(m: &mut Machine) {
    m.crash("___gxx_personality_sj0 must only be driven by the SjLj unwinder");
}

fn ti_vtable(m: &mut Machine, which: u8) -> GuestPtr {
    let slot = match which {
        0 => m.fw.cxx.class_ti_vt,
        1 => m.fw.cxx.si_ti_vt,
        _ => m.fw.cxx.vmi_ti_vt,
    };
    if slot != 0 {
        return slot;
    }
    let p = m.alloc_static(32);
    m.mem_mut().fill(p, 0, 32);
    match which {
        0 => m.fw.cxx.class_ti_vt = p,
        1 => m.fw.cxx.si_ti_vt = p,
        _ => m.fw.cxx.vmi_ti_vt = p,
    }
    p
}

pub fn class_ti_vtable(m: &mut Machine) -> GuestPtr {
    ti_vtable(m, 0)
}

pub fn si_ti_vtable(m: &mut Machine) -> GuestPtr {
    ti_vtable(m, 1)
}

pub fn vmi_ti_vtable(m: &mut Machine) -> GuestPtr {
    ti_vtable(m, 2)
}

fn class_ti(m: &mut Machine) -> GuestPtr {
    ti_vtable(m, 0)
}

fn si_ti(m: &mut Machine) -> GuestPtr {
    ti_vtable(m, 1)
}

fn vmi_ti(m: &mut Machine) -> GuestPtr {
    ti_vtable(m, 2)
}

fn type_name(m: &Machine, ti: GuestPtr) -> Vec<u8> {
    let n = m.mem().read_u32(ti + 4);
    m.mem().cstr_bytes(n).to_vec()
}

fn same_type(m: &Machine, a: GuestPtr, b: GuestPtr) -> bool {
    a == b || type_name(m, a) == type_name(m, b)
}

struct Subobject {
    ti: GuestPtr,
    addr: GuestPtr,
    public: bool,
}

fn direct_bases(m: &mut Machine, ti: GuestPtr, addr: GuestPtr) -> Vec<(GuestPtr, GuestPtr, bool)> {
    let vp = m.mem().read_u32(ti);
    let si = ti_vtable(m, 1);
    let vmi = ti_vtable(m, 2);
    if vp == si + 8 {
        return vec![(m.mem().read_u32(ti + 8), addr, true)];
    }
    if vp != vmi + 8 {
        return Vec::new();
    }
    let count = m.mem().read_u32(ti + 12);
    let mut out = Vec::new();
    for i in 0..count {
        let base = m.mem().read_u32(ti + 16 + i * 8);
        let off_flags = m.mem().read_i32(ti + 20 + i * 8);
        let off = off_flags >> 8;
        let sub = if off_flags & 1 != 0 {
            let vptr = m.mem().read_u32(addr);
            let vbo = m.mem().read_i32(vptr.wrapping_add(off as u32));
            addr.wrapping_add(vbo as u32)
        } else {
            addr.wrapping_add(off as u32)
        };
        out.push((base, sub, off_flags & 2 != 0));
    }
    out
}

fn collect_subobjects(m: &mut Machine, ti: GuestPtr, addr: GuestPtr, public_only: bool) -> Vec<Subobject> {
    let mut out: Vec<Subobject> = Vec::new();
    let mut stack = vec![(ti, addr, true, 0u32)];
    while let Some((ti, addr, public, depth)) = stack.pop() {
        if let Some(seen) = out.iter_mut().find(|s| s.addr == addr && s.ti == ti) {
            if seen.public || !public {
                continue;
            }
            seen.public = true;
        } else {
            out.push(Subobject { ti, addr, public });
        }
        if depth >= 64 {
            continue;
        }
        for (base, sub, base_public) in direct_bases(m, ti, addr) {
            if public_only && !base_public {
                continue;
            }
            stack.push((base, sub, public && base_public, depth + 1));
        }
    }
    out
}

fn dynamic_cast_target(m: &mut Machine, src: GuestPtr, src_ti: GuestPtr, dst_ti: GuestPtr) -> GuestPtr {
    let vptr = m.mem().read_u32(src);
    let top = m.mem().read_i32(vptr.wrapping_sub(8));
    let whole_ti = m.mem().read_u32(vptr.wrapping_sub(4));
    let whole = src.wrapping_add(top as u32);
    let subs = collect_subobjects(m, whole_ti, whole, false);
    let mut dsts: Vec<(GuestPtr, bool)> = Vec::new();
    for s in &subs {
        if !same_type(m, s.ti, dst_ti) {
            continue;
        }
        match dsts.iter_mut().find(|d| d.0 == s.addr) {
            Some(d) => d.1 |= s.public,
            None => dsts.push((s.addr, s.public)),
        }
    }
    let mut down = Vec::new();
    for &(d, _) in &dsts {
        let inner = collect_subobjects(m, dst_ti, d, true);
        if inner.iter().any(|s| s.addr == src && same_type(m, s.ti, src_ti)) {
            down.push(d);
        }
    }
    if down.len() == 1 {
        return down[0];
    }
    let src_public = subs.iter().any(|s| s.public && s.addr == src && same_type(m, s.ti, src_ti));
    match dsts.as_slice() {
        [(d, true)] if src_public => *d,
        _ => 0,
    }
}

fn dynamic_cast(m: &mut Machine) {
    let (src, src_ti, dst_ti, _hint): (GuestPtr, GuestPtr, GuestPtr, i32) = m.args();
    let r = if src == 0 { 0 } else { dynamic_cast_target(m, src, src_ti, dst_ti) };
    m.ret_u32(r);
}

fn list_hook(m: &mut Machine) {
    let (this, pos): (GuestPtr, GuestPtr) = m.args();
    let prev = m.mem().read_u32(pos + 4);
    let mem = m.mem_mut();
    mem.write_u32(this, pos);
    mem.write_u32(this + 4, prev);
    mem.write_u32(prev, this);
    mem.write_u32(pos + 4, this);
}

fn list_unhook(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let next = m.mem().read_u32(this);
    let prev = m.mem().read_u32(this + 4);
    m.mem_mut().write_u32(prev, next);
    m.mem_mut().write_u32(next + 4, prev);
}

fn next_of(m: &Machine, n: GuestPtr) -> GuestPtr {
    m.mem().read_u32(n)
}

fn prev_of(m: &Machine, n: GuestPtr) -> GuestPtr {
    m.mem().read_u32(n + 4)
}

fn list_transfer(m: &mut Machine) {
    let (this, first, last): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if this == last {
        return;
    }
    let last_prev = prev_of(m, last);
    let first_prev = prev_of(m, first);
    let this_prev = prev_of(m, this);
    let mem = m.mem_mut();
    mem.write_u32(last_prev, this);
    mem.write_u32(first_prev, last);
    mem.write_u32(this_prev, first);
    mem.write_u32(this + 4, last_prev);
    mem.write_u32(last + 4, first_prev);
    mem.write_u32(first + 4, this_prev);
}

fn relink(m: &mut Machine, x: GuestPtr) {
    let n = next_of(m, x);
    let p = prev_of(m, x);
    m.mem_mut().write_u32(n + 4, x);
    m.mem_mut().write_u32(p, x);
}

fn list_swap(m: &mut Machine) {
    let (x, y): (GuestPtr, GuestPtr) = m.args();
    let x_empty = next_of(m, x) == x;
    let y_empty = next_of(m, y) == y;
    match (x_empty, y_empty) {
        (false, false) => {
            let (xn, xp, yn, yp) = (next_of(m, x), prev_of(m, x), next_of(m, y), prev_of(m, y));
            m.mem_mut().write_u32(x, yn);
            m.mem_mut().write_u32(x + 4, yp);
            m.mem_mut().write_u32(y, xn);
            m.mem_mut().write_u32(y + 4, xp);
            relink(m, x);
            relink(m, y);
        }
        (false, true) => {
            let (xn, xp) = (next_of(m, x), prev_of(m, x));
            m.mem_mut().write_u32(y, xn);
            m.mem_mut().write_u32(y + 4, xp);
            relink(m, y);
            m.mem_mut().write_u32(x, x);
            m.mem_mut().write_u32(x + 4, x);
        }
        (true, false) => {
            let (yn, yp) = (next_of(m, y), prev_of(m, y));
            m.mem_mut().write_u32(x, yn);
            m.mem_mut().write_u32(x + 4, yp);
            relink(m, x);
            m.mem_mut().write_u32(y, y);
            m.mem_mut().write_u32(y + 4, y);
        }
        (true, true) => {}
    }
}

fn list_reverse(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let mut t = this;
    for _ in 0..(1u32 << 26) {
        let n = next_of(m, t);
        let p = prev_of(m, t);
        m.mem_mut().write_u32(t, p);
        m.mem_mut().write_u32(t + 4, n);
        t = n;
        if t == this {
            return;
        }
    }
    m.crash("std::list::reverse on a corrupted list");
}

fn exchange_and_add(m: &mut Machine) {
    let (p, v): (GuestPtr, i32) = m.args();
    let old = m.mem().read_i32(p);
    m.mem_mut().write_u32(p, old.wrapping_add(v) as u32);
    m.ret_i32(old);
}

fn atomic_add(m: &mut Machine) {
    let (p, v): (GuestPtr, i32) = m.args();
    let old = m.mem().read_i32(p);
    m.mem_mut().write_u32(p, old.wrapping_add(v) as u32);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZN9__gnu_cxx18__exchange_and_addEPVii", exchange_and_add),
    ("__ZN9__gnu_cxx12__atomic_addEPVii", atomic_add),
    ("__ZNSt15_List_node_base8transferEPS_S0_", list_transfer),
    ("__ZNSt15_List_node_base4swapERS_S0_", list_swap),
    ("__ZNSt15_List_node_base7reverseEv", list_reverse),
    ("__Znwm", op_new),
    ("__Znam", op_new),
    ("__ZdlPv", op_delete),
    ("__ZdaPv", op_delete),
    ("___cxa_begin_catch", cxa_begin_catch),
    ("___cxa_get_exception_ptr", cxa_get_exception_ptr),
    ("___cxa_end_catch", cxa_end_catch),
    ("___cxa_current_exception_type", cxa_current_exception_type),
    ("__ZSt18uncaught_exceptionv", uncaught_exception),
    ("___cxa_rethrow", cxa_rethrow),
    ("__ZSt9terminatev", terminate),
    ("__ZSt13set_terminatePFvvE", set_terminate),
    ("__ZSt13get_terminatev", get_terminate),
    ("___gxx_personality_sj0", gxx_personality),
    ("___dynamic_cast", dynamic_cast),
    ("__ZNSt15_List_node_base4hookEPS_", list_hook),
    ("__ZNSt15_List_node_base6unhookEv", list_unhook),
    ("__ZSt18_Rb_tree_incrementPSt18_Rb_tree_node_base", tree::increment),
    ("__ZSt18_Rb_tree_incrementPKSt18_Rb_tree_node_base", tree::increment),
    ("__ZSt18_Rb_tree_decrementPSt18_Rb_tree_node_base", tree::decrement),
    ("__ZSt18_Rb_tree_decrementPKSt18_Rb_tree_node_base", tree::decrement),
    (
        "__ZSt29_Rb_tree_insert_and_rebalancebPSt18_Rb_tree_node_baseS0_RS_",
        tree::insert_and_rebalance,
    ),
    (
        "__ZSt28_Rb_tree_rebalance_for_erasePSt18_Rb_tree_node_baseRS_",
        tree::rebalance_for_erase,
    ),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("__ZTVN10__cxxabiv117__class_type_infoE", class_ti),
    ("__ZTVN10__cxxabiv120__si_class_type_infoE", si_ti),
    ("__ZTVN10__cxxabiv121__vmi_class_type_infoE", vmi_ti),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;
    use appemulon_cpu::GuestPtr;

    const PUBLIC: i32 = 2;
    const VIRTUAL: i32 = 1;

    fn words(b: &mut Bench, ws: &[i32]) -> GuestPtr {
        let bytes: Vec<u8> = ws.iter().flat_map(|w| w.to_le_bytes()).collect();
        b.bytes(&bytes)
    }

    fn class_ti(b: &mut Bench, name: &str) -> GuestPtr {
        let n = b.cstr(name);
        let vt = super::class_ti_vtable(&mut b.m) + 8;
        words(b, &[vt as i32, n as i32])
    }

    fn vmi_ti(b: &mut Bench, name: &str, bases: &[(GuestPtr, i32, i32)]) -> GuestPtr {
        let n = b.cstr(name);
        let vt = super::vmi_ti_vtable(&mut b.m) + 8;
        let mut ws = vec![vt as i32, n as i32, 0, bases.len() as i32];
        for &(ti, off, flags) in bases {
            ws.push(ti as i32);
            ws.push((off << 8) | flags);
        }
        words(b, &ws)
    }

    fn vtable(b: &mut Bench, vbase_offsets: &[i32], top: i32, ti: GuestPtr) -> GuestPtr {
        let mut ws: Vec<i32> = vbase_offsets.iter().rev().copied().collect();
        ws.push(top);
        ws.push(ti as i32);
        ws.push(0);
        let p = words(b, &ws);
        p + 4 * (vbase_offsets.len() as u32 + 2)
    }

    fn cast(b: &mut Bench, src: GuestPtr, src_ti: GuestPtr, dst_ti: GuestPtr) -> GuestPtr {
        b.call_u32("___dynamic_cast", &[src, src_ti, dst_ti, u32::MAX])
    }

    struct Diamond {
        object: GuestPtr,
        a: GuestPtr,
        b: GuestPtr,
        iface: GuestPtr,
        whole_ti: GuestPtr,
        whole: GuestPtr,
    }

    fn diamond(b: &mut Bench, iface_flags: i32) -> Diamond {
        let object = class_ti(b, "6Object");
        let a = vmi_ti(b, "1A", &[(object, -12, VIRTUAL | PUBLIC)]);
        let bb = vmi_ti(b, "1B", &[(object, -12, VIRTUAL | PUBLIC)]);
        let iface = vmi_ti(b, "5Iface", &[(object, -12, VIRTUAL | PUBLIC)]);
        let whole_ti = vmi_ti(b, "1D", &[(a, 0, PUBLIC), (bb, 4, PUBLIC), (iface, -16, iface_flags)]);
        let v0 = vtable(b, &[12, 8], 0, whole_ti);
        let v1 = vtable(b, &[8], -4, whole_ti);
        let v2 = vtable(b, &[4], -8, whole_ti);
        let v3 = vtable(b, &[], -12, whole_ti);
        let whole = words(b, &[v0 as i32, v1 as i32, v2 as i32, v3 as i32]);
        Diamond { object, a, b: bb, iface, whole_ti, whole }
    }

    #[test]
    fn dynamic_cast_crosscasts_from_a_virtual_base_to_an_interface() {
        let mut b = Bench::new();
        let d = diamond(&mut b, VIRTUAL | PUBLIC);
        let w = d.whole;
        assert_eq!(cast(&mut b, w + 12, d.object, d.iface), w + 8);
        assert_eq!(cast(&mut b, w + 12, d.object, d.whole_ti), w);
        assert_eq!(cast(&mut b, w + 12, d.object, d.a), w);
        assert_eq!(cast(&mut b, w + 12, d.object, d.b), w + 4);
        assert_eq!(cast(&mut b, w + 4, d.b, d.iface), w + 8);
        assert_eq!(cast(&mut b, w + 8, d.iface, d.object), w + 12);
        assert_eq!(cast(&mut b, w, d.a, d.b), w + 4);
        assert_eq!(cast(&mut b, 0, d.a, d.b), 0);
    }

    #[test]
    fn dynamic_cast_rejects_non_public_and_ambiguous_targets() {
        let mut b = Bench::new();
        let d = diamond(&mut b, VIRTUAL);
        let w = d.whole;
        assert_eq!(cast(&mut b, w + 12, d.object, d.iface), w + 8);
        assert_eq!(cast(&mut b, w, d.a, d.iface), 0);
        assert_eq!(cast(&mut b, w + 4, d.b, d.iface), 0);
        let x = class_ti(&mut b, "1X");
        let p = vmi_ti(&mut b, "1P", &[(x, 0, PUBLIC)]);
        let q = vmi_ti(&mut b, "1Q", &[(x, 0, PUBLIC)]);
        let r = vmi_ti(&mut b, "1R", &[(p, 0, PUBLIC), (q, 4, PUBLIC)]);
        let v0 = vtable(&mut b, &[], 0, r);
        let v1 = vtable(&mut b, &[], -4, r);
        let obj = words(&mut b, &[v0 as i32, v1 as i32]);
        assert_eq!(cast(&mut b, obj, p, x), 0);
        assert_eq!(cast(&mut b, obj + 4, x, p), obj);
        assert_eq!(cast(&mut b, obj + 4, x, q), obj + 4);
        assert_eq!(cast(&mut b, obj, p, q), obj + 4);
    }
}
