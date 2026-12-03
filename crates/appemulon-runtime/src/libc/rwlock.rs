use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const EINVAL: i32 = 22;
const EBUSY: i32 = 16;
const EDEADLK: i32 = 11;
const EPERM: i32 = 1;
const RWLOCK_SIG: u32 = 0x2DA8_B3B4;
const RWLOCKATTR_SIG: u32 = 0x5257_4C41;
const PROCESS_PRIVATE: u32 = 2;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Lock {
    readers: Vec<u32>,
    writer: Option<u32>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    locks: HashMap<GuestPtr, Lock>,
}

fn me(m: &Machine) -> u32 {
    thread::current_id(m)
}

fn valid(m: &Machine, rw: GuestPtr) -> bool {
    rw != 0 && m.mem().is_valid(rw, 4) && (m.mem().read_u32(rw) == RWLOCK_SIG || m.fw.libc.rwlock.locks.contains_key(&rw))
}

fn lock(m: &mut Machine, rw: GuestPtr) -> &mut Lock {
    m.fw.libc.rwlock.locks.entry(rw).or_default()
}

fn attr_init(m: &mut Machine) {
    let (attr,): (GuestPtr,) = m.args();
    if attr == 0 {
        m.ret_i32(EINVAL);
        return;
    }
    m.mem_mut().write_u32(attr, RWLOCKATTR_SIG);
    m.mem_mut().write_u32(attr + 4, PROCESS_PRIVATE);
    m.ret_i32(0);
}

fn attr_destroy(m: &mut Machine) {
    let (attr,): (GuestPtr,) = m.args();
    if attr == 0 || m.mem().read_u32(attr) != RWLOCKATTR_SIG {
        m.ret_i32(EINVAL);
        return;
    }
    m.mem_mut().write_u32(attr, 0);
    m.ret_i32(0);
}

fn attr_getpshared(m: &mut Machine) {
    let (attr, out): (GuestPtr, GuestPtr) = m.args();
    if attr == 0 || out == 0 || m.mem().read_u32(attr) != RWLOCKATTR_SIG {
        m.ret_i32(EINVAL);
        return;
    }
    let v = m.mem().read_u32(attr + 4);
    m.mem_mut().write_u32(out, v);
    m.ret_i32(0);
}

fn attr_setpshared(m: &mut Machine) {
    let (attr, v): (GuestPtr, u32) = m.args();
    if attr == 0 || m.mem().read_u32(attr) != RWLOCKATTR_SIG || (v != 1 && v != PROCESS_PRIVATE) {
        m.ret_i32(EINVAL);
        return;
    }
    m.mem_mut().write_u32(attr + 4, v);
    m.ret_i32(0);
}

fn init(m: &mut Machine) {
    let (rw, _attr): (GuestPtr, GuestPtr) = m.args();
    if rw == 0 {
        m.ret_i32(EINVAL);
        return;
    }
    m.mem_mut().write_u32(rw, RWLOCK_SIG);
    m.fw.libc.rwlock.locks.insert(rw, Lock::default());
    m.ret_i32(0);
}

fn destroy(m: &mut Machine) {
    let (rw,): (GuestPtr,) = m.args();
    if !valid(m, rw) {
        m.ret_i32(EINVAL);
        return;
    }
    let busy = m.fw.libc.rwlock.locks.get(&rw).is_some_and(|l| l.writer.is_some() || !l.readers.is_empty());
    if busy {
        m.ret_i32(EBUSY);
        return;
    }
    m.fw.libc.rwlock.locks.remove(&rw);
    m.mem_mut().write_u32(rw, 0);
    m.ret_i32(0);
}

fn read_free(m: &Machine, rw: GuestPtr) -> bool {
    m.fw.libc.rwlock.locks.get(&rw).is_none_or(|l| l.writer.is_none())
}

fn write_free(m: &Machine, rw: GuestPtr) -> bool {
    m.fw.libc.rwlock.locks.get(&rw).is_none_or(|l| l.writer.is_none() && l.readers.is_empty())
}

fn rdlock(m: &mut Machine) {
    let (rw,): (GuestPtr,) = m.args();
    if !valid(m, rw) {
        m.ret_i32(EINVAL);
        return;
    }
    let tid = me(m);
    if lock(m, rw).writer == Some(tid) {
        m.ret_i32(EDEADLK);
        return;
    }
    if !thread::wait_until(m, "a pthread read-write lock (read)", move |m| read_free(m, rw)) {
        return;
    }
    lock(m, rw).readers.push(tid);
    m.ret_i32(0);
}

fn tryrdlock(m: &mut Machine) {
    let (rw,): (GuestPtr,) = m.args();
    if !valid(m, rw) {
        m.ret_i32(EINVAL);
        return;
    }
    if !read_free(m, rw) {
        m.ret_i32(EBUSY);
        return;
    }
    let tid = me(m);
    lock(m, rw).readers.push(tid);
    m.ret_i32(0);
}

fn wrlock(m: &mut Machine) {
    let (rw,): (GuestPtr,) = m.args();
    if !valid(m, rw) {
        m.ret_i32(EINVAL);
        return;
    }
    let tid = me(m);
    let l = lock(m, rw);
    if l.writer == Some(tid) || l.readers.contains(&tid) {
        m.ret_i32(EDEADLK);
        return;
    }
    if !thread::wait_until(m, "a pthread read-write lock (write)", move |m| write_free(m, rw)) {
        return;
    }
    lock(m, rw).writer = Some(tid);
    m.ret_i32(0);
}

fn trywrlock(m: &mut Machine) {
    let (rw,): (GuestPtr,) = m.args();
    if !valid(m, rw) {
        m.ret_i32(EINVAL);
        return;
    }
    if !write_free(m, rw) {
        m.ret_i32(EBUSY);
        return;
    }
    let tid = me(m);
    lock(m, rw).writer = Some(tid);
    m.ret_i32(0);
}

fn unlock(m: &mut Machine) {
    let (rw,): (GuestPtr,) = m.args();
    if !valid(m, rw) {
        m.ret_i32(EINVAL);
        return;
    }
    let tid = me(m);
    let l = lock(m, rw);
    if l.writer == Some(tid) {
        l.writer = None;
        m.ret_i32(0);
        return;
    }
    match l.readers.iter().position(|r| *r == tid) {
        Some(i) => {
            l.readers.remove(i);
            m.ret_i32(0);
        }
        None => m.ret_i32(EPERM),
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_pthread_rwlockattr_init", attr_init),
    ("_pthread_rwlockattr_destroy", attr_destroy),
    ("_pthread_rwlockattr_getpshared", attr_getpshared),
    ("_pthread_rwlockattr_setpshared", attr_setpshared),
    ("_pthread_rwlock_init", init),
    ("_pthread_rwlock_destroy", destroy),
    ("_pthread_rwlock_rdlock", rdlock),
    ("_pthread_rwlock_tryrdlock", tryrdlock),
    ("_pthread_rwlock_wrlock", wrlock),
    ("_pthread_rwlock_trywrlock", trywrlock),
    ("_pthread_rwlock_unlock", unlock),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn rwlock_readers_share_and_writer_excludes() {
        let mut b = Bench::new();
        let rw = b.alloc(64);
        assert_eq!(b.call_u32("_pthread_rwlock_init", &[rw, 0]), 0);
        assert_eq!(b.call_u32("_pthread_rwlock_tryrdlock", &[rw]), 0);
        assert_eq!(b.call_u32("_pthread_rwlock_trywrlock", &[rw]), 16);
        assert_eq!(b.call_u32("_pthread_rwlock_unlock", &[rw]), 0);
        assert_eq!(b.call_u32("_pthread_rwlock_trywrlock", &[rw]), 0);
        assert_eq!(b.call_u32("_pthread_rwlock_tryrdlock", &[rw]), 16);
        assert_eq!(b.call_u32("_pthread_rwlock_unlock", &[rw]), 0);
        assert_eq!(b.call_u32("_pthread_rwlock_destroy", &[rw]), 0);
        let attr = b.alloc(16);
        assert_eq!(b.call_u32("_pthread_rwlockattr_init", &[attr]), 0);
        assert_eq!(b.call_u32("_pthread_rwlockattr_destroy", &[attr]), 0);
    }
}
