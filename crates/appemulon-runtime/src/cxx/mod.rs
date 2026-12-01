pub mod except;
pub mod libcxx;
pub mod libcxx_io;
pub mod stream;
pub mod string;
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

fn find_base(
    m: &mut Machine,
    ti: GuestPtr,
    obj: GuestPtr,
    target: GuestPtr,
    out: &mut Vec<GuestPtr>,
    depth: u32,
) {
    if depth > 64 {
        return;
    }
    if same_type(m, ti, target) {
        if !out.contains(&obj) {
            out.push(obj);
        }
        return;
    }
    let vp = m.mem().read_u32(ti);
    let si = ti_vtable(m, 1);
    let vmi = ti_vtable(m, 2);
    if vp == si + 8 {
        let base = m.mem().read_u32(ti + 8);
        find_base(m, base, obj, target, out, depth + 1);
    } else if vp == vmi + 8 {
        let count = m.mem().read_u32(ti + 12);
        for i in 0..count {
            let base = m.mem().read_u32(ti + 16 + i * 8);
            let off_flags = m.mem().read_i32(ti + 20 + i * 8);
            let is_virtual = off_flags & 1 != 0;
            let is_public = off_flags & 2 != 0;
            if !is_public {
                continue;
            }
            let off = off_flags >> 8;
            let sub = if is_virtual {
                let vptr = m.mem().read_u32(obj);
                let vbo = m.mem().read_i32((vptr as i32 + off) as u32);
                (obj as i32 + vbo) as u32
            } else {
                (obj as i32 + off) as u32
            };
            find_base(m, base, sub, target, out, depth + 1);
        }
    }
}

fn dynamic_cast(m: &mut Machine) {
    let (src, _src_ti, dst_ti, _hint): (GuestPtr, GuestPtr, GuestPtr, i32) = m.args();
    if src == 0 {
        m.ret_u32(0);
        return;
    }
    let vptr = m.mem().read_u32(src);
    let top = m.mem().read_i32(vptr - 8);
    let whole_ti = m.mem().read_u32(vptr - 4);
    let whole = (src as i32 + top) as u32;
    let mut found = Vec::new();
    find_base(m, whole_ti, whole, dst_ti, &mut found, 0);
    let r = if found.len() == 1 { found[0] } else { 0 };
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
