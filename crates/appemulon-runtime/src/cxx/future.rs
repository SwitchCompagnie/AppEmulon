use super::except::{assign_exception_ptr, make_exception_ptr, release_exception_ptr, rethrow_then, std_vtable, type_info};
use super::system_error::{category, construct_future_error, throw_future_error, Category, ERROR_SIZE, TI_FUTURE_ERROR};
use crate::dyld::host_fn_trampoline;
use crate::frameworks::DataFn;
use crate::libc::sync;
use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const OWNERS: u32 = 4;
const EXCEPTION: u32 = 8;
const MUTEX: u32 = 12;
const COND: u32 = 56;
const STATE: u32 = 84;
const STATE_SIZE: u32 = 88;
const MUTEX_SIG_STATIC: u32 = 0x32AA_ABA7;
const COND_SIG_STATIC: u32 = 0x3CB0_B1BB;

const CONSTRUCTED: u32 = 1;
const FUTURE_ATTACHED: u32 = 2;
const READY: u32 = 4;
const DEFERRED: u32 = 8;

const SLOT_D0: u32 = 1;
const SLOT_ON_ZERO_SHARED: u32 = 2;
const SLOT_EXECUTE: u32 = 3;

const ERRC_ALREADY_RETRIEVED: i32 = 1;
const ERRC_ALREADY_SATISFIED: i32 = 2;
const ERRC_NO_STATE: i32 = 3;
const ERRC_BROKEN_PROMISE: i32 = 4;

const TI_SHARED_COUNT: &str = "NSt3__114__shared_countE";
const TI_ASSOC_SUB_STATE: &str = "NSt3__117__assoc_sub_stateE";

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    vtable: GuestPtr,
    waits: HashMap<u32, (GuestPtr, u32)>,
}

pub fn type_info_shape(key: &str) -> Option<(&'static str, Vec<(&'static str, i32)>, u32)> {
    match key {
        TI_ASSOC_SUB_STATE => Some(("si", vec![(TI_SHARED_COUNT, 0)], 0)),
        _ => None,
    }
}

fn vcall(m: &mut Machine, obj: GuestPtr, slot: u32) {
    let vptr = m.mem().read_u32(obj);
    let f = m.mem().read_u32(vptr + slot * 4);
    m.call_guest(f, &[obj]);
}

fn sub_state_vtable(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.future.vtable != 0 {
        return m.fw.cxx.future.vtable;
    }
    let ti = type_info(m, TI_ASSOC_SUB_STATE);
    let slots: [(&str, HostFn); 4] = [
        ("std::__1::__assoc_sub_state::~__assoc_sub_state()", state_d1),
        ("std::__1::__assoc_sub_state::~__assoc_sub_state() deleting", state_d0),
        ("std::__1::__assoc_sub_state::__on_zero_shared()", state_on_zero_shared),
        ("__ZNSt3__117__assoc_sub_state9__executeEv", state_execute),
    ];
    let vt = m.alloc_static(8 + slots.len() as u32 * 4);
    m.mem_mut().write_u32(vt, 0);
    m.mem_mut().write_u32(vt + 4, ti);
    for (i, (n, f)) in slots.iter().enumerate() {
        let t = host_fn_trampoline(m, n, *f);
        m.mem_mut().write_u32(vt + 8 + i as u32 * 4, t);
    }
    m.fw.cxx.future.vtable = vt;
    vt
}

fn vt_sub_state(m: &mut Machine) -> GuestPtr {
    sub_state_vtable(m)
}

fn state_word(m: &Machine, st: GuestPtr) -> u32 {
    m.mem().read_u32(st + STATE)
}

fn set_state_word(m: &mut Machine, st: GuestPtr, v: u32) {
    m.mem_mut().write_u32(st + STATE, v);
}

fn has_value(m: &Machine, st: GuestPtr) -> bool {
    state_word(m, st) & CONSTRUCTED != 0 || m.mem().read_u32(st + EXCEPTION) != 0
}

fn destroy_members(m: &mut Machine, st: GuestPtr) {
    sync::forget_cond(m, st + COND);
    sync::forget_mutex(m, st + MUTEX);
    release_exception_ptr(m, st + EXCEPTION);
}

fn state_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    destroy_members(m, this);
    m.ret_u32(this);
}

fn state_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    destroy_members(m, this);
    crate::libc::stdlib::release_block(m, this, "operator delete");
}

fn state_on_zero_shared(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    vcall(m, this, SLOT_D0);
}

fn state_execute(m: &mut Machine) {
    let (_this,): (GuestPtr,) = m.args();
    throw_future_error(m, ERRC_NO_STATE);
}

fn add_shared(m: &mut Machine, st: GuestPtr) {
    let v = m.mem().read_i32(st + OWNERS).wrapping_add(1);
    m.mem_mut().write_u32(st + OWNERS, v as u32);
}

fn release_shared(m: &mut Machine, st: GuestPtr) {
    let v = m.mem().read_i32(st + OWNERS).wrapping_sub(1);
    m.mem_mut().write_u32(st + OWNERS, v as u32);
    if v == -1 {
        vcall(m, st, SLOT_ON_ZERO_SHARED);
    }
}

fn lock_free(m: &mut Machine, st: GuestPtr, what: &str) -> bool {
    let mx = st + MUTEX;
    thread::wait_until_held(m, what, move |m| sync::mutex_is_free(m, mx), move |m| sync::mutex_holder_thread(m, mx))
}

fn make_ready(m: &mut Machine, st: GuestPtr, bits: u32) {
    let v = state_word(m, st) | bits;
    set_state_word(m, st, v);
    sync::broadcast(m, st + COND);
}

fn run_deferred(m: &mut Machine, st: GuestPtr) {
    let v = state_word(m, st) & !DEFERRED;
    set_state_word(m, st, v);
    vcall(m, st, SLOT_EXECUTE);
}

fn state_wait(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let mx = this + MUTEX;
    let ready = move |m: &Machine| sync::mutex_is_free(m, mx) && state_word(m, this) & (READY | DEFERRED) != 0;
    if !thread::wait_until_held(m, "a std::future result", ready, move |m| sync::mutex_holder_thread(m, mx)) {
        return;
    }
    if state_word(m, this) & READY == 0 {
        run_deferred(m, this);
    }
}

fn state_sub_wait(m: &mut Machine) {
    let (this, lock): (GuestPtr, GuestPtr) = m.args();
    let mx = this + MUTEX;
    let me = thread::current_id(m);
    let registered = m.fw.cxx.future.waits.get(&me).is_some_and(|w| w.0 == this);
    if !registered {
        let st = state_word(m, this);
        if st & READY != 0 {
            return;
        }
        if st & DEFERRED != 0 {
            sync::release_for_wait(m, mx);
            m.mem_mut().write_u8(lock + 4, 0);
            run_deferred(m, this);
            return;
        }
        let depth = sync::release_for_wait(m, mx);
        m.fw.cxx.future.waits.insert(me, (this, depth));
    }
    let ready = move |m: &Machine| sync::mutex_is_free(m, mx) && state_word(m, this) & READY != 0;
    if !thread::wait_until(m, "a std::future result", ready) {
        return;
    }
    let depth = m.fw.cxx.future.waits.remove(&me).map(|w| w.1).unwrap_or(1);
    sync::retake_after_wait(m, mx, depth);
}

fn init_state(m: &mut Machine, st: GuestPtr) {
    let vt = sub_state_vtable(m);
    let mem = m.mem_mut();
    mem.fill(st, 0, STATE_SIZE);
    mem.write_u32(st, vt + 8);
    mem.write_u32(st + MUTEX, MUTEX_SIG_STATIC);
    mem.write_u32(st + COND, COND_SIG_STATIC);
}

fn promise_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let st = crate::libc::stdlib::guest_alloc(m, STATE_SIZE);
    init_state(m, st);
    m.mem_mut().write_u32(this, st);
    m.ret_u32(this);
}

fn state_of(m: &mut Machine, promise: GuestPtr) -> GuestPtr {
    let st = m.mem().read_u32(promise);
    if st == 0 {
        throw_future_error(m, ERRC_NO_STATE);
    }
    st
}

fn promise_get_future(m: &mut Machine) {
    let (dest, this): (GuestPtr, GuestPtr) = m.args();
    let st = state_of(m, this);
    if !lock_free(m, st, "the mutex of a std::promise") {
        return;
    }
    if state_word(m, st) & FUTURE_ATTACHED != 0 {
        throw_future_error(m, ERRC_ALREADY_RETRIEVED);
    }
    add_shared(m, st);
    let v = state_word(m, st) | FUTURE_ATTACHED;
    set_state_word(m, st, v);
    m.mem_mut().write_u32(dest, st);
}

fn promise_set_value(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let st = state_of(m, this);
    if !lock_free(m, st, "the mutex of a std::promise") {
        return;
    }
    if has_value(m, st) {
        throw_future_error(m, ERRC_ALREADY_SATISFIED);
    }
    make_ready(m, st, CONSTRUCTED | READY);
}

fn state_set_exception(m: &mut Machine) {
    let (this, p): (GuestPtr, GuestPtr) = m.args();
    if !lock_free(m, this, "the mutex of a std::__assoc_sub_state") {
        return;
    }
    if has_value(m, this) {
        throw_future_error(m, ERRC_ALREADY_SATISFIED);
    }
    assign_exception_ptr(m, this + EXCEPTION, p);
    make_ready(m, this, READY);
}

fn broken_promise(m: &mut Machine) -> GuestPtr {
    let cat = category(m, Category::Future);
    let obj = m.heap.alloc(ERROR_SIZE);
    m.mem_mut().fill(obj, 0, ERROR_SIZE);
    construct_future_error(m, obj, ERRC_BROKEN_PROMISE, cat);
    let ti = type_info(m, TI_FUTURE_ERROR);
    let vt = std_vtable(m, TI_FUTURE_ERROR);
    let d1 = m.mem().read_u32(vt + 8);
    make_exception_ptr(m, obj, ti, d1)
}

fn promise_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let st = m.mem().read_u32(this);
    if st != 0 {
        let shared = m.mem().read_i32(st + OWNERS) > 0;
        if !has_value(m, st) && shared {
            if !lock_free(m, st, "the mutex of a std::promise") {
                return;
            }
            let e = broken_promise(m);
            m.mem_mut().write_u32(st + EXCEPTION, e);
            make_ready(m, st, READY);
        }
        release_shared(m, st);
    }
    m.ret_u32(this);
}

fn future_get(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let st = m.mem().read_u32(this);
    if st == 0 {
        throw_future_error(m, ERRC_NO_STATE);
    }
    let mx = st + MUTEX;
    let ready = move |m: &Machine| sync::mutex_is_free(m, mx) && state_word(m, st) & (READY | DEFERRED) != 0;
    if !thread::wait_until_held(m, "a std::future result", ready, move |m| sync::mutex_holder_thread(m, mx)) {
        return;
    }
    if state_word(m, st) & READY == 0 {
        run_deferred(m, st);
    }
    m.mem_mut().write_u32(this, 0);
    if m.mem().read_u32(st + EXCEPTION) != 0 {
        rethrow_then(m, st + EXCEPTION, move |m| release_shared(m, st));
    }
    release_shared(m, st);
}

fn future_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let st = m.mem().read_u32(this);
    if st != 0 {
        release_shared(m, st);
    }
    m.ret_u32(this);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNSt3__117__assoc_sub_state4waitEv", state_wait),
    ("__ZNSt3__117__assoc_sub_state10__sub_waitERNS_11unique_lockINS_5mutexEEE", state_sub_wait),
    ("__ZNSt3__117__assoc_sub_state9__executeEv", state_execute),
    ("__ZNSt3__117__assoc_sub_state13set_exceptionESt13exception_ptr", state_set_exception),
    ("__ZNSt3__117promiseIvEC1Ev", promise_ctor),
    ("__ZNSt3__117promiseIvEC2Ev", promise_ctor),
    ("__ZNSt3__117promiseIvED1Ev", promise_dtor),
    ("__ZNSt3__117promiseIvED2Ev", promise_dtor),
    ("__ZNSt3__17promiseIvEC1Ev", promise_ctor),
    ("__ZNSt3__17promiseIvEC2Ev", promise_ctor),
    ("__ZNSt3__17promiseIvED1Ev", promise_dtor),
    ("__ZNSt3__17promiseIvED2Ev", promise_dtor),
    ("__ZNSt3__17promiseIvE10get_futureEv", promise_get_future),
    ("__ZNSt3__17promiseIvE9set_valueEv", promise_set_value),
    ("__ZNSt3__16futureIvE3getEv", future_get),
    ("__ZNSt3__16futureIvED1Ev", future_dtor),
    ("__ZNSt3__16futureIvED2Ev", future_dtor),
];

pub const DATA: &[(&str, DataFn)] = &[("__ZTVNSt3__117__assoc_sub_stateE", vt_sub_state)];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn promise_future_handshake() {
        let mut b = Bench::new();
        let p = b.alloc(4);
        b.call_u32("__ZNSt3__17promiseIvEC1Ev", &[p]);
        let st = b.read_u32(p);
        assert_eq!(b.read_u32(st + STATE), 0);
        let f = b.alloc(4);
        b.call_u32("__ZNSt3__17promiseIvE10get_futureEv", &[f, p]);
        assert_eq!(b.read_u32(f), st);
        assert_eq!(b.read_u32(st + OWNERS), 1);
        assert_eq!(b.read_u32(st + STATE), FUTURE_ATTACHED);
        b.call_u32("__ZNSt3__17promiseIvE9set_valueEv", &[p]);
        assert_eq!(b.read_u32(st + STATE), FUTURE_ATTACHED | CONSTRUCTED | READY);
        b.call_u32("__ZNSt3__117__assoc_sub_state4waitEv", &[st]);
        b.call_u32("__ZNSt3__16futureIvED1Ev", &[f]);
        assert_eq!(b.read_u32(st + OWNERS), 0);
        b.call_u32("__ZNSt3__17promiseIvED1Ev", &[p]);
    }

    #[test]
    fn future_get_consumes_the_state_and_set_exception_stores_a_copy() {
        let mut b = Bench::new();
        let p = b.alloc(4);
        b.call_u32("__ZNSt3__17promiseIvEC1Ev", &[p]);
        let st = b.read_u32(p);
        let f = b.alloc(4);
        b.call_u32("__ZNSt3__17promiseIvE10get_futureEv", &[f, p]);
        b.call_u32("__ZNSt3__17promiseIvE9set_valueEv", &[p]);
        b.call_u32("__ZNSt3__16futureIvE3getEv", &[f]);
        assert_eq!(b.read_u32(f), 0);
        assert_eq!(b.read_u32(st + OWNERS), 0);
        b.call_u32("__ZNSt3__16futureIvED1Ev", &[f]);
        assert_eq!(b.read_u32(st + OWNERS), 0);
        b.call_u32("__ZNSt3__17promiseIvED1Ev", &[p]);

        let p = b.alloc(4);
        b.call_u32("__ZNSt3__17promiseIvEC1Ev", &[p]);
        let st = b.read_u32(p);
        let obj = b.alloc(8);
        super::super::except::construct_with_message(&mut b.m, obj, "St13runtime_error", b"boom");
        let ti = type_info(&mut b.m, "St13runtime_error");
        let vt = std_vtable(&mut b.m, "St13runtime_error");
        let d1 = b.read_u32(vt + 8);
        let e = make_exception_ptr(&mut b.m, obj, ti, d1);
        let ep = b.alloc(4);
        b.m.mem_mut().write_u32(ep, e);
        b.call_u32("__ZNSt3__117__assoc_sub_state13set_exceptionESt13exception_ptr", &[st, ep]);
        assert_eq!(b.read_u32(st + EXCEPTION), obj);
        assert_eq!(b.read_u32(st + STATE), READY);
        b.call_u32("__ZNSt13exception_ptrD1Ev", &[ep]);
        assert_eq!(b.read_u32(ep), 0);
        assert_eq!(b.read_u32(st + EXCEPTION), obj);
        let what = b.read_u32(obj + 4);
        assert_eq!(b.read_cstr(what), "boom");
        b.call_u32("__ZNSt3__17promiseIvED1Ev", &[p]);
    }
}
