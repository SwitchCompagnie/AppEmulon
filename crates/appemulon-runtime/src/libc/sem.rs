use super::set_errno;
use crate::thread;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

const ENOENT: i32 = 2;

const EEXIST: i32 = 17;

const EINVAL: i32 = 22;

const EAGAIN: i32 = 35;

fn new_sem(m: &mut Machine, value: i64) -> GuestPtr {
    let p = m.heap.alloc(4);
    m.fw.libc.extra2.sem_values.insert(p, value);
    p
}

fn sem_init(m: &mut Machine) {
    let (_sem, _shared, _value): (GuestPtr, i32, u32) = m.args();
    set_errno(m, 78);
    m.ret_i32(-1);
}

fn sem_destroy(m: &mut Machine) {
    let (_sem,): (GuestPtr,) = m.args();
    set_errno(m, 78);
    m.ret_i32(-1);
}

fn sem_open(m: &mut Machine) {
    let (name, oflag, _mode, value): (GuestPtr, i32, u32, u32) = m.args();
    let n = m.mem().cstr(name);
    if let Some(s) = m.fw.libc.extra2.named_sems.get(&n).copied() {
        if oflag & 0x0a00 == 0x0a00 {
            set_errno(m, EEXIST);
            m.ret_u32(u32::MAX);
            return;
        }
        m.ret_u32(s);
        return;
    }
    if oflag & 0x0200 == 0 {
        set_errno(m, ENOENT);
        m.ret_u32(u32::MAX);
        return;
    }
    let s = new_sem(m, value as i64);
    m.fw.libc.extra2.named_sems.insert(n, s);
    m.ret_u32(s);
}

fn sem_close(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let ok = m.fw.libc.extra2.sem_values.contains_key(&s);
    if !ok {
        set_errno(m, EINVAL);
    }
    m.ret_i32(if ok { 0 } else { -1 });
}

fn sem_unlink(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let ok = m.fw.libc.extra2.named_sems.remove(&n).is_some();
    if !ok {
        set_errno(m, ENOENT);
    }
    m.ret_i32(if ok { 0 } else { -1 });
}

fn sem_post(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    match m.fw.libc.extra2.sem_values.get_mut(&s) {
        Some(v) => {
            *v += 1;
            m.ret_i32(0);
        }
        None => {
            set_errno(m, EINVAL);
            m.ret_i32(-1);
        }
    }
}

fn sem_wait(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    if !m.fw.libc.extra2.sem_values.contains_key(&s) {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    if !thread::wait_until(m, "a POSIX semaphore", |m| m.fw.libc.extra2.sem_values.get(&s).is_none_or(|v| *v > 0)) {
        return;
    }
    if let Some(v) = m.fw.libc.extra2.sem_values.get_mut(&s) {
        *v -= 1;
    }
    m.ret_i32(0);
}

fn sem_trywait(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    match m.fw.libc.extra2.sem_values.get_mut(&s) {
        Some(v) if *v > 0 => {
            *v -= 1;
            m.ret_i32(0);
        }
        Some(_) => {
            set_errno(m, EAGAIN);
            m.ret_i32(-1);
        }
        None => {
            set_errno(m, EINVAL);
            m.ret_i32(-1);
        }
    }
}

fn semaphore_timedwait(m: &mut Machine) {
    let (s, secs, nsecs): (u32, u32, i32) = m.args();
    if !super::sync::semaphore_exists(m, s) {
        m.ret_i32(4);
        return;
    }
    let tid = thread::current_id(m);
    let now = m.now_seconds();
    let deadline = *m.fw.libc.sync.timed_waits.entry((tid, s)).or_insert(now + secs as f64 + nsecs.max(0) as f64 / 1e9);
    let ready = move |m: &Machine| super::sync::semaphore_value(m, s).is_none_or(|v| v > 0) || m.now_seconds() >= deadline;
    if !thread::wait_until(m, "a mach semaphore with timeout", ready) {
        return;
    }
    m.fw.libc.sync.timed_waits.remove(&(tid, s));
    if super::sync::semaphore_value(m, s).is_some_and(|v| v > 0) {
        super::sync::semaphore_take(m, s);
        m.ret_i32(0);
    } else {
        m.ret_i32(49);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_sem_open", sem_open),
    ("_sem_init", sem_init),
    ("_sem_destroy", sem_destroy),
    ("_sem_close", sem_close),
    ("_sem_unlink", sem_unlink),
    ("_sem_post", sem_post),
    ("_sem_wait", sem_wait),
    ("_sem_trywait", sem_trywait),
    ("_semaphore_timedwait", semaphore_timedwait),
];
