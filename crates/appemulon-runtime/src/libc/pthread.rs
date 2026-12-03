use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct PthreadState {
    pub handles: HashMap<u32, GuestPtr>,
    pub by_handle: HashMap<GuestPtr, u32>,
    pub keys: Vec<GuestPtr>,
    pub tsd: HashMap<u32, GuestPtr>,
    pub cancel: HashMap<u32, (i32, i32)>,
    pub cancel_pending: std::collections::HashSet<u32>,
}

pub fn handle_for(m: &mut Machine, tid: u32) -> GuestPtr {
    if let Some(h) = m.fw.libc.pthread.handles.get(&tid) {
        return *h;
    }
    let h = m.alloc_static(16);
    m.fw.libc.pthread.handles.insert(tid, h);
    m.fw.libc.pthread.by_handle.insert(h, tid);
    h
}

fn pthread_create(m: &mut Machine) {
    create_thread(m, false);
}

fn pthread_create_suspended_np(m: &mut Machine) {
    create_thread(m, true);
}

fn create_thread(m: &mut Machine, suspended: bool) {
    let (out, attr, start, arg): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let attrs = if attr == 0 { None } else { super::sync::attr_of(m, attr) };
    let custom = attrs.filter(|a| a.stack_top != 0).map(|a| (a.stack_top - a.stack_size, a.stack_size));
    let size = attrs.map(|a| a.stack_size).unwrap_or(crate::THREAD_STACK_SIZE);
    let tid = thread::spawn_with_stack(m, start, &[arg], 0, custom, size);
    if suspended {
        if let Some(t) = m.threads.list.iter_mut().find(|t| t.id == tid) {
            t.suspended = 1;
        }
    }
    if attr != 0 && super::sync::attr_of(m, attr).is_some_and(|a| a.detached) {
        if let Some(t) = m.threads.list.iter_mut().find(|t| t.id == tid) {
            t.detached = true;
        }
    }
    let h = handle_for(m, tid);
    if out != 0 {
        m.mem_mut().write_u32(out, h);
    }
    m.ret_i32(0);
}

fn pthread_detach(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let Some(tid) = m.fw.libc.pthread.by_handle.get(&h).copied() else {
        m.ret_i32(3);
        return;
    };
    let mut gone = false;
    if let Some(idx) = m.threads.list.iter().position(|t| t.id == tid) {
        m.threads.list[idx].detached = true;
        if m.threads.list[idx].finished {
            m.threads.list.remove(idx);
            gone = true;
        }
    }
    if gone {
        m.fw.libc.pthread.by_handle.remove(&h);
        m.fw.libc.pthread.handles.remove(&tid);
    }
    m.ret_i32(0);
}

fn pthread_equal(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    m.ret_bool(a == b);
}

fn run_cleanup_handlers(m: &mut Machine) {
    let tid = thread::current_id(m);
    if tid == 0 {
        return;
    }
    let h = handle_for(m, tid);
    loop {
        let rec = m.mem().read_u32(h + 4);
        if rec == 0 {
            break;
        }
        let routine = m.mem().read_u32(rec);
        let arg = m.mem().read_u32(rec + 4);
        let next = m.mem().read_u32(rec + 8);
        m.mem_mut().write_u32(h + 4, next);
        if routine != 0 {
            m.call_guest(routine, &[arg]);
        }
    }
}

pub fn cancel_requested(m: &Machine) -> bool {
    let tid = thread::current_id(m);
    tid != 0 && m.fw.libc.pthread.cancel_pending.contains(&tid) && cancel_settings(m).0 == CANCEL_ENABLE
}

pub fn act_on_cancel(m: &mut Machine) {
    let tid = thread::current_id(m);
    m.fw.libc.pthread.cancel_pending.remove(&tid);
    run_cleanup_handlers(m);
    thread::finish_current(m, 1);
}

fn pthread_exit(m: &mut Machine) {
    let (v,): (u32,) = m.args();
    run_cleanup_handlers(m);
    thread::finish_current(m, v);
}

fn pthread_cancel(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let Some(tid) = m.fw.libc.pthread.by_handle.get(&h).copied() else {
        m.ret_i32(3);
        return;
    };
    let now = m.now_seconds();
    let Some(t) = m.threads.list.iter_mut().find(|t| t.id == tid && !t.finished) else {
        m.ret_i32(3);
        return;
    };
    if t.wake_at.is_some() {
        t.wake_at = Some(now);
    }
    m.fw.libc.pthread.cancel_pending.insert(tid);
    m.ret_i32(0);
}

fn pthread_testcancel(m: &mut Machine) {
    if cancel_requested(m) {
        act_on_cancel(m);
    }
}

fn pthread_join(m: &mut Machine) {
    let (h, out): (GuestPtr, GuestPtr) = m.args();
    let Some(tid) = m.fw.libc.pthread.by_handle.get(&h).copied() else {
        m.ret_i32(3);
        return;
    };
    let Some(idx) = m.threads.list.iter().position(|t| t.id == tid) else {
        m.ret_i32(3);
        return;
    };
    if m.threads.list[idx].finished {
        let v = m.threads.list[idx].exit_value;
        m.threads.list.remove(idx);
        if out != 0 {
            m.mem_mut().write_u32(out, v);
        }
        m.ret_i32(0);
        return;
    }
    if thread::is_main(m) {
        while m.threads.list.iter().any(|t| t.id == tid && !t.finished) {
            thread::run_ready_threads(m);
            crate::clock::sleep(std::time::Duration::from_millis(1));
        }
        pthread_join(m);
        return;
    }
    let ended = move |m: &Machine| !m.threads.list.iter().any(|t| t.id == tid && !t.finished);
    if thread::wait_until_held(m, "pthread_join", ended, move |_| Some(tid)) {
        pthread_join(m);
    }
    thread::restore_svc_args(m);
}

pub const FIRST_KEY: u32 = 256;
const TSD_SLOTS: u32 = 768;

pub fn tsd_base(m: &mut Machine, tid: u32) -> GuestPtr {
    if let Some(p) = m.fw.libc.pthread.tsd.get(&tid) {
        return *p;
    }
    let p = m.heap.alloc(TSD_SLOTS * 4);
    m.mem_mut().fill(p, 0, TSD_SLOTS * 4);
    let h = handle_for(m, tid);
    m.mem_mut().write_u32(p, h);
    m.fw.libc.pthread.tsd.insert(tid, p);
    p
}

pub fn install_thread_register(m: &mut Machine, tid: u32) {
    let p = tsd_base(m, tid);
    m.cpu.set_thread_register(p);
}

pub fn key_valid(m: &Machine, k: u32) -> bool {
    k >= FIRST_KEY && k < FIRST_KEY + m.fw.libc.pthread.keys.len() as u32
}

pub(crate) fn new_key(m: &mut Machine, dtor: GuestPtr) -> Option<u32> {
    let k = FIRST_KEY + m.fw.libc.pthread.keys.len() as u32;
    if k >= TSD_SLOTS {
        return None;
    }
    m.fw.libc.pthread.keys.push(dtor);
    let tid = thread::current_id(m);
    install_thread_register(m, tid);
    Some(k)
}

fn pthread_key_create(m: &mut Machine) {
    let (out, dtor): (GuestPtr, GuestPtr) = m.args();
    let Some(k) = new_key(m, dtor) else {
        m.ret_i32(35);
        return;
    };
    m.mem_mut().write_u32(out, k);
    m.ret_i32(0);
}

fn pthread_getspecific(m: &mut Machine) {
    let (k,): (u32,) = m.args();
    if k >= TSD_SLOTS {
        m.ret_u32(0);
        return;
    }
    let tid = thread::current_id(m);
    let base = tsd_base(m, tid);
    let r = m.mem().read_u32(base + k * 4);
    m.ret_u32(r);
}

fn pthread_setspecific(m: &mut Machine) {
    let (k, v): (u32, GuestPtr) = m.args();
    if k >= TSD_SLOTS {
        m.ret_i32(22);
        return;
    }
    let tid = thread::current_id(m);
    let base = tsd_base(m, tid);
    m.mem_mut().write_u32(base + k * 4, v);
    m.ret_i32(0);
}

pub const GETSPECIFIC: [u32; 8] = [0xEE1D1F70, 0xE3510000, 0x059FF00C, 0xE3500C03, 0x259FF004, 0xE7910100, 0xE12FFF1E, 0];
pub const SETSPECIFIC: [u32; 9] = [0xEE1D3F70, 0xE3530000, 0x059FF010, 0xE3500C03, 0x259FF008, 0xE7831100, 0xE3A00000, 0xE12FFF1E, 0];

pub const GUEST_CODE: &[(&str, &[u32], bool)] = &[("_pthread_getspecific", &GETSPECIFIC, true), ("_pthread_setspecific", &SETSPECIFIC, true)];

fn sched_yield(m: &mut Machine) {
    m.ret_i32(0);
    thread::yield_now(m);
}

const CANCEL_ENABLE: i32 = 1;
const CANCEL_DISABLE: i32 = 0;
const CANCEL_DEFERRED: i32 = 2;
const CANCEL_ASYNCHRONOUS: i32 = 0;

fn cancel_settings(m: &Machine) -> (i32, i32) {
    let tid = crate::thread::current_id(m);
    m.fw.libc.pthread.cancel.get(&tid).copied().unwrap_or((CANCEL_ENABLE, CANCEL_DEFERRED))
}

fn pthread_setcancelstate(m: &mut Machine) {
    let (state, old): (i32, GuestPtr) = m.args();
    if state != CANCEL_ENABLE && state != CANCEL_DISABLE {
        m.ret_i32(22);
        return;
    }
    let (cur_state, cur_type) = cancel_settings(m);
    if old != 0 {
        m.mem_mut().write_u32(old, cur_state as u32);
    }
    let tid = crate::thread::current_id(m);
    m.fw.libc.pthread.cancel.insert(tid, (state, cur_type));
    m.ret_i32(0);
}

fn pthread_setcanceltype(m: &mut Machine) {
    let (ty, old): (i32, GuestPtr) = m.args();
    if ty != CANCEL_DEFERRED && ty != CANCEL_ASYNCHRONOUS {
        m.ret_i32(22);
        return;
    }
    let (cur_state, cur_type) = cancel_settings(m);
    if old != 0 {
        m.mem_mut().write_u32(old, cur_type as u32);
    }
    let tid = crate::thread::current_id(m);
    m.fw.libc.pthread.cancel.insert(tid, (cur_state, ty));
    m.ret_i32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_pthread_setcancelstate", pthread_setcancelstate),
    ("_pthread_cancel", pthread_cancel),
    ("_pthread_testcancel", pthread_testcancel),
    ("_pthread_setcanceltype", pthread_setcanceltype),
    ("_pthread_create", pthread_create),
    ("_pthread_create_suspended_np", pthread_create_suspended_np),
    ("_pthread_detach", pthread_detach),
    ("_pthread_equal", pthread_equal),
    ("_pthread_exit", pthread_exit),
    ("_pthread_join", pthread_join),
    ("_pthread_key_create", pthread_key_create),
    ("_pthread_getspecific", pthread_getspecific),
    ("_pthread_setspecific", pthread_setspecific),
    ("_sched_yield", sched_yield),
    ("_sched_get_priority_max", sched_priority_max),
    ("_sched_get_priority_min", sched_priority_min),
    ("_pthread_get_stackaddr_np", stackaddr_np),
    ("_pthread_get_stacksize_np", stacksize_np),
    ("_pthread_key_delete", key_delete),
    ("_pthread_mutexattr_setpshared", mutexattr_setpshared),
    ("_pthread_mutexattr_setprotocol", mutexattr_setprotocol),
    ("_pthread_attr_setinheritsched", attr_set_inherit),
    ("_pthread_attr_getinheritsched", attr_get_inherit),
    ("_pthread_setname_np", pthread_setname),
    ("_pthread_getname_np", pthread_getname),
    ("_pthread_setschedparam", pthread_setschedparam),
    ("_pthread_getschedparam", pthread_getschedparam),
    ("_pthread_atfork", pthread_atfork),
    ("_pthread_kill", pthread_kill),
];

const EINVAL: i32 = 22;

fn sched_priority_max(m: &mut Machine) {
    let (_policy,): (i32,) = m.args();
    m.ret_i32(47);
}

fn sched_priority_min(m: &mut Machine) {
    let (_policy,): (i32,) = m.args();
    m.ret_i32(15);
}

fn thread_of_handle(m: &Machine, h: GuestPtr) -> Option<u32> {
    m.fw.libc.pthread.by_handle.get(&h).copied()
}

fn stackaddr_np(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = thread_of_handle(m, h).and_then(|t| thread::stack_bounds(m, t)).map(|b| b.0).unwrap_or(0);
    m.ret_u32(r);
}

fn stacksize_np(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = thread_of_handle(m, h).and_then(|t| thread::stack_bounds(m, t)).map(|b| b.1).unwrap_or(0);
    m.ret_u32(r);
}

fn key_delete(m: &mut Machine) {
    let (k,): (u32,) = m.args();
    if !super::pthread::key_valid(m, k) {
        m.ret_i32(EINVAL);
        return;
    }
    let bases: Vec<GuestPtr> = m.fw.libc.pthread.tsd.values().copied().collect();
    for b in bases {
        m.mem_mut().write_u32(b + k * 4, 0);
    }
    m.ret_i32(0);
}

fn mutexattr_setpshared(m: &mut Machine) {
    let (_a, v): (GuestPtr, i32) = m.args();
    m.ret_i32(if v == 1 || v == 2 { 0 } else { EINVAL });
}

fn mutexattr_setprotocol(m: &mut Machine) {
    let (_a, v): (GuestPtr, i32) = m.args();
    m.ret_i32(if (0..=2).contains(&v) { 0 } else { EINVAL });
}

fn attr_set_inherit(m: &mut Machine) {
    let (a, v): (GuestPtr, i32) = m.args();
    if v != 1 && v != 2 {
        m.ret_i32(EINVAL);
        return;
    }
    m.fw.libc.extra3.inherit_sched.insert(a, v);
    m.ret_i32(0);
}

fn attr_get_inherit(m: &mut Machine) {
    let (a, out): (GuestPtr, GuestPtr) = m.args();
    let v = m.fw.libc.extra3.inherit_sched.get(&a).copied().unwrap_or(1);
    m.mem_mut().write_u32(out, v as u32);
    m.ret_i32(0);
}

fn pthread_setname(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let tid = thread::current_id(m);
    m.fw.libc.extra3.thread_names.insert(tid, n);
    m.ret_i32(0);
}

fn pthread_getname(m: &mut Machine) {
    let (h, buf, len): (GuestPtr, GuestPtr, u32) = m.args();
    let tid = m.fw.libc.pthread.by_handle.get(&h).copied().unwrap_or(0);
    let n = m.fw.libc.extra3.thread_names.get(&tid).cloned().unwrap_or_default();
    if len == 0 {
        m.ret_i32(EINVAL);
        return;
    }
    let b = n.as_bytes();
    let k = b.len().min(len as usize - 1);
    m.mem_mut().write_bytes(buf, &b[..k]);
    m.mem_mut().write_u8(buf + k as u32, 0);
    m.ret_i32(0);
}

fn pthread_setschedparam(m: &mut Machine) {
    let (h, policy, param): (GuestPtr, i32, GuestPtr) = m.args();
    if !(1..=4).contains(&policy) || param == 0 {
        m.ret_i32(EINVAL);
        return;
    }
    let prio = m.mem().read_i32(param);
    m.fw.libc.extra3.sched_params.insert(h, (policy, prio));
    m.ret_i32(0);
}

fn pthread_getschedparam(m: &mut Machine) {
    let (h, policy, param): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let (p, prio) = m.fw.libc.extra3.sched_params.get(&h).copied().unwrap_or((1, 31));
    if policy != 0 {
        m.mem_mut().write_u32(policy, p as u32);
    }
    if param != 0 {
        m.mem_mut().write_u32(param, prio as u32);
    }
    m.ret_i32(0);
}

const ESRCH: i32 = 3;

fn pthread_atfork(m: &mut Machine) {
    let (prepare, parent, child): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.fw.libc.posix2.atfork.push((prepare, parent, child));
    m.ret_i32(0);
}

fn pthread_kill(m: &mut Machine) {
    let (h, sig): (GuestPtr, i32) = m.args();
    let tid = m.fw.libc.pthread.by_handle.get(&h).copied();
    let alive = tid.is_some_and(|t| m.threads.list.iter().any(|x| x.id == t && !x.finished));
    if !alive {
        m.ret_i32(ESRCH);
        return;
    }
    if sig == 0 {
        m.ret_i32(0);
        return;
    }
    if !(1..32).contains(&sig) {
        m.ret_i32(EINVAL);
        return;
    }
    m.crash(&format!("pthread_kill with signal {sig} is not implemented yet (only signal 0 is)"));
}
