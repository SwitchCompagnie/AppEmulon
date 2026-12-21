use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

const EPERM: i32 = 1;
const EINVAL: i32 = 22;
const EBUSY: i32 = 16;
const EDEADLK: i32 = 11;
const ETIMEDOUT: i32 = 60;
const MUTEX_NORMAL: u32 = 0;
const MUTEX_ERRORCHECK: u32 = 1;
const MUTEX_RECURSIVE: u32 = 2;
const MUTEX_SIG_STATIC: u32 = 0x32AA_ABA7;
const RECURSIVE_SIG_STATIC: u32 = 0x32AA_ABA1;
const ERRORCHECK_SIG_STATIC: u32 = 0x32AA_ABA2;

#[derive(Clone, Copy)]
struct Mutex {
    kind: u32,
    owner: Option<u32>,
    depth: u32,
}

pub const MUTEX_SIG: u32 = 0x4D55_5458;
const OWNER: u32 = 4;
const DEPTH: u32 = 8;
const KIND: u32 = 12;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Cond {
    next_ticket: u64,
    waiting: HashMap<u32, (u64, GuestPtr, u32)>,
    signaled: HashSet<u32>,
}

#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Attr {
    pub detached: bool,
    pub stack_top: GuestPtr,
    pub stack_size: u32,
    pub policy: i32,
    pub priority: i32,
    #[serde(default = "default_guard_size")]
    pub guard_size: u32,
}

fn default_guard_size() -> u32 {
    0x1000
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    mutex_attrs: HashMap<GuestPtr, u32>,
    conds: HashMap<GuestPtr, Cond>,
    attrs: HashMap<GuestPtr, Attr>,
    once_done: HashSet<GuestPtr>,
    semaphores: HashMap<u32, i64>,
    pub timed_waits: HashMap<(u32, u32), f64>,
    next_port: u32,
    pub thread_ports: HashMap<u32, u32>,
    #[serde(skip)]
    last_busy: Option<(u32, GuestPtr, Instant)>,
}

const SPIN_WINDOW: std::time::Duration = std::time::Duration::from_micros(500);

fn self_handle(m: &mut Machine) -> u32 {
    let cell = super::self_cell(m);
    m.mem().read_u32(cell)
}

fn write_mutex(m: &mut Machine, mx: GuestPtr, kind: u32) {
    let mem = m.mem_mut();
    mem.write_u32(mx, MUTEX_SIG);
    mem.write_u32(mx + OWNER, 0);
    mem.write_u32(mx + DEPTH, 0);
    mem.write_u32(mx + KIND, kind);
}

fn mutex_state(m: &mut Machine, mx: GuestPtr) -> Mutex {
    let sig = m.mem().read_u32(mx);
    if sig != MUTEX_SIG {
        let kind = match sig {
            RECURSIVE_SIG_STATIC => MUTEX_RECURSIVE,
            ERRORCHECK_SIG_STATIC => MUTEX_ERRORCHECK,
            _ => MUTEX_NORMAL,
        };
        write_mutex(m, mx, kind);
    }
    let mem = m.mem();
    let owner = mem.read_u32(mx + OWNER);
    Mutex { kind: mem.read_u32(mx + KIND), owner: (owner != 0).then_some(owner), depth: mem.read_u32(mx + DEPTH) }
}

fn set_owner(m: &mut Machine, mx: GuestPtr, owner: Option<u32>, depth: u32) {
    let mem = m.mem_mut();
    mem.write_u32(mx + OWNER, owner.unwrap_or(0));
    mem.write_u32(mx + DEPTH, depth);
}

fn mutex_free(m: &Machine, mx: GuestPtr) -> bool {
    let mem = m.mem();
    mem.read_u32(mx) != MUTEX_SIG || mem.read_u32(mx + OWNER) == 0
}

fn mutex_holder(m: &Machine, mx: GuestPtr) -> Option<u32> {
    let mem = m.mem();
    if mem.read_u32(mx) != MUTEX_SIG {
        return None;
    }
    let h = mem.read_u32(mx + OWNER);
    if h == 0 {
        return None;
    }
    m.fw.libc.pthread.by_handle.get(&h).copied()
}

fn retire_mutex(m: &mut Machine, mx: GuestPtr) {
    if m.mem().read_u32(mx) != MUTEX_SIG {
        return;
    }
    let sig = match m.mem().read_u32(mx + KIND) {
        MUTEX_RECURSIVE => RECURSIVE_SIG_STATIC,
        MUTEX_ERRORCHECK => ERRORCHECK_SIG_STATIC,
        _ => MUTEX_SIG_STATIC,
    };
    m.mem_mut().write_u32(mx, sig);
}

pub fn forget_mutex(m: &mut Machine, mx: GuestPtr) {
    if mutex_free(m, mx) {
        retire_mutex(m, mx);
    }
}

pub fn mutex_is_free(m: &Machine, mx: GuestPtr) -> bool {
    mutex_free(m, mx)
}

pub fn mutex_holder_thread(m: &Machine, mx: GuestPtr) -> Option<u32> {
    mutex_holder(m, mx)
}

pub fn release_for_wait(m: &mut Machine, mx: GuestPtr) -> u32 {
    let s = mutex_state(m, mx);
    s_release(m, mx);
    s.depth
}

pub fn retake_after_wait(m: &mut Machine, mx: GuestPtr, depth: u32) {
    mutex_take(m, mx, depth.max(1));
}

pub fn broadcast(m: &mut Machine, c: GuestPtr) {
    if let Some(cond) = m.fw.libc.sync.conds.get_mut(&c) {
        let all: Vec<u32> = cond.waiting.keys().copied().collect();
        cond.signaled.extend(all);
    }
}

pub fn forget_cond(m: &mut Machine, c: GuestPtr) {
    if m.fw.libc.sync.conds.get(&c).is_none_or(|x| x.waiting.is_empty()) {
        m.fw.libc.sync.conds.remove(&c);
    }
}

fn mutex_take(m: &mut Machine, mx: GuestPtr, depth: u32) {
    let me = self_handle(m);
    mutex_state(m, mx);
    set_owner(m, mx, Some(me), depth);
}

fn mutex_init(m: &mut Machine) {
    let (mx, attr): (GuestPtr, GuestPtr) = m.args();
    let kind = if attr == 0 { MUTEX_NORMAL } else { m.fw.libc.sync.mutex_attrs.get(&attr).copied().unwrap_or(MUTEX_NORMAL) };
    write_mutex(m, mx, kind);
    m.ret_i32(0);
}

fn mutex_destroy(m: &mut Machine) {
    let (mx,): (GuestPtr,) = m.args();
    if !mutex_free(m, mx) {
        m.ret_i32(EBUSY);
        return;
    }
    retire_mutex(m, mx);
    m.ret_i32(0);
}

fn valid_mutex(m: &Machine, mx: GuestPtr) -> bool {
    let sig = m.mem().read_u32(mx);
    sig == MUTEX_SIG || sig & 0xffff_fff0 == 0x32AA_ABA0
}

fn mutex_lock(m: &mut Machine) {
    let (mx,): (GuestPtr,) = m.args();
    if !valid_mutex(m, mx) {
        m.ret_i32(EINVAL);
        return;
    }
    let me = self_handle(m);
    let s = mutex_state(m, mx);
    if s.owner == Some(me) {
        match s.kind {
            MUTEX_RECURSIVE => {
                set_owner(m, mx, Some(me), s.depth + 1);
                m.ret_i32(0);
            }
            MUTEX_ERRORCHECK => m.ret_i32(EDEADLK),
            _ => {
                if !thread::wait_until(m, "a pthread mutex it already holds, until another thread unlocks it", |m| mutex_free(m, mx)) {
                    return;
                }
                mutex_take(m, mx, 1);
                m.ret_i32(0);
            }
        }
        return;
    }
    if !thread::wait_until_held(m, "a pthread mutex", |m| mutex_free(m, mx), |m| mutex_holder(m, mx)) {
        return;
    }
    mutex_take(m, mx, 1);
    m.ret_i32(0);
}

pub fn trylock_now(m: &mut Machine, mx: GuestPtr) -> i32 {
    let me = self_handle(m);
    let s = mutex_state(m, mx);
    if s.owner == Some(me) && s.kind == MUTEX_RECURSIVE {
        set_owner(m, mx, Some(me), s.depth + 1);
        0
    } else if s.owner.is_some() {
        EBUSY
    } else {
        set_owner(m, mx, Some(me), 1);
        0
    }
}

fn mutex_trylock(m: &mut Machine) {
    let (mx,): (GuestPtr,) = m.args();
    if !valid_mutex(m, mx) {
        m.ret_i32(EINVAL);
        return;
    }
    let r = trylock_now(m, mx);
    m.ret_i32(r);
    if r == EBUSY {
        let me = self_handle(m);
        let now = Instant::now();
        let spinning = m.fw.libc.sync.last_busy.is_some_and(|(h, p, at)| h == me && p == mx && now.duration_since(at) < SPIN_WINDOW);
        m.fw.libc.sync.last_busy = Some((me, mx, now));
        if spinning {
            thread::yield_now(m);
        }
    }
}

pub fn init_mutex(m: &mut Machine, mx: GuestPtr, recursive: bool) {
    let kind = if recursive { MUTEX_RECURSIVE } else { MUTEX_NORMAL };
    write_mutex(m, mx, kind);
}

fn mutex_unlock(m: &mut Machine) {
    let (mx,): (GuestPtr,) = m.args();
    if !valid_mutex(m, mx) {
        m.ret_i32(EINVAL);
        return;
    }
    let me = self_handle(m);
    let s = mutex_state(m, mx);
    if s.owner != Some(me) {
        if s.kind == MUTEX_NORMAL {
            s_release(m, mx);
            m.ret_i32(0);
        } else {
            m.ret_i32(EPERM);
        }
        return;
    }
    let depth = s.depth.saturating_sub(1);
    set_owner(m, mx, (depth > 0).then_some(me), depth);
    m.ret_i32(0);
}

fn s_release(m: &mut Machine, mx: GuestPtr) {
    mutex_state(m, mx);
    set_owner(m, mx, None, 0);
}

fn mutexattr_init(m: &mut Machine) {
    let (a,): (GuestPtr,) = m.args();
    m.fw.libc.sync.mutex_attrs.insert(a, MUTEX_NORMAL);
    m.ret_i32(0);
}

fn mutexattr_destroy(m: &mut Machine) {
    let (a,): (GuestPtr,) = m.args();
    m.fw.libc.sync.mutex_attrs.remove(&a);
    m.ret_i32(0);
}

fn mutexattr_settype(m: &mut Machine) {
    let (a, t): (GuestPtr, u32) = m.args();
    if t > MUTEX_RECURSIVE {
        m.ret_i32(EINVAL);
        return;
    }
    m.fw.libc.sync.mutex_attrs.insert(a, t);
    m.ret_i32(0);
}

fn mutexattr_gettype(m: &mut Machine) {
    let (a, out): (GuestPtr, GuestPtr) = m.args();
    let t = m.fw.libc.sync.mutex_attrs.get(&a).copied().unwrap_or(MUTEX_NORMAL);
    m.mem_mut().write_u32(out, t);
    m.ret_i32(0);
}

fn cond_init(m: &mut Machine) {
    let (c, _attr): (GuestPtr, GuestPtr) = m.args();
    m.fw.libc.sync.conds.insert(c, Cond::default());
    m.ret_i32(0);
}

fn cond_destroy(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    let busy = m.fw.libc.sync.conds.get(&c).is_some_and(|x| !x.waiting.is_empty());
    if busy {
        m.ret_i32(EBUSY);
        return;
    }
    m.fw.libc.sync.conds.remove(&c);
    m.ret_i32(0);
}

fn cond_wait_common(m: &mut Machine, c: GuestPtr, mx: GuestPtr, deadline: Option<f64>) {
    let me = thread::current_id(m);
    let registered = m.fw.libc.sync.conds.get(&c).is_some_and(|x| x.waiting.contains_key(&me));
    if !registered {
        let s = mutex_state(m, mx);
        let unlocked_normal = s.kind == MUTEX_NORMAL && s.owner.is_none();
        if s.owner != Some(self_handle(m)) && !unlocked_normal {
            m.ret_i32(EPERM);
            return;
        }
        let cond = m.fw.libc.sync.conds.entry(c).or_default();
        cond.next_ticket += 1;
        let t = cond.next_ticket;
        cond.waiting.insert(me, (t, mx, s.depth));
        s_release(m, mx);
    }
    let ready = move |m: &Machine| {
        let sig = m.fw.libc.sync.conds.get(&c).is_some_and(|x| x.signaled.contains(&me));
        (sig || deadline.is_some_and(|d| m.now_seconds() >= d) || super::pthread::cancel_requested(m)) && mutex_free(m, mx)
    };
    if !thread::wait_until_deadline(m, "a pthread condition variable", ready, deadline) {
        return;
    }
    let (depth, signaled) = match m.fw.libc.sync.conds.get_mut(&c) {
        Some(cond) => {
            let d = cond.waiting.remove(&me).map(|w| w.2).unwrap_or(1);
            (d, cond.signaled.remove(&me))
        }
        None => (1, true),
    };
    mutex_take(m, mx, depth.max(1));
    if !signaled && super::pthread::cancel_requested(m) {
        super::pthread::act_on_cancel(m);
        return;
    }
    m.ret_i32(if signaled { 0 } else { ETIMEDOUT });
}

fn cond_wait(m: &mut Machine) {
    let (c, mx): (GuestPtr, GuestPtr) = m.args();
    cond_wait_common(m, c, mx, None);
}

fn cond_timedwait(m: &mut Machine) {
    let (c, mx, ts): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let secs = m.mem().read_u32(ts) as f64 + m.mem().read_u32(ts + 4) as f64 / 1e9;
    let deadline = m.now_seconds() + (secs - crate::clock::unix_now());
    cond_wait_common(m, c, mx, Some(deadline));
}

pub(crate) fn cond_wait_until_unix(m: &mut Machine, c: GuestPtr, mx: GuestPtr, unix_secs: f64) {
    let deadline = m.now_seconds() + (unix_secs - crate::clock::unix_now());
    cond_wait_common(m, c, mx, Some(deadline));
}

fn cond_timedwait_relative(m: &mut Machine) {
    let (c, mx, ts): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let secs = m.mem().read_u32(ts) as f64 + m.mem().read_u32(ts + 4) as f64 / 1e9;
    let deadline = m.now_seconds() + secs;
    cond_wait_common(m, c, mx, Some(deadline));
}

fn cond_signal(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    if let Some(cond) = m.fw.libc.sync.conds.get_mut(&c) {
        let next = cond.waiting.iter().filter(|(t, _)| !cond.signaled.contains(t)).min_by_key(|(_, w)| w.0).map(|(t, _)| *t);
        if let Some(t) = next {
            cond.signaled.insert(t);
        }
    }
    m.ret_i32(0);
}

fn cond_broadcast(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    broadcast(m, c);
    m.ret_i32(0);
}

fn condattr_setpshared(m: &mut Machine) {
    let (_a, shared): (GuestPtr, i32) = m.args();
    m.ret_i32(match shared {
        2 => 0,
        1 => 45,
        _ => EINVAL,
    });
}

fn condattr_noop(m: &mut Machine) {
    let (_a,): (GuestPtr,) = m.args();
    m.ret_i32(0);
}

fn once(m: &mut Machine) {
    let (ctl, f): (GuestPtr, GuestPtr) = m.args();
    if m.fw.libc.sync.once_done.insert(ctl) {
        m.call_guest(f, &[]);
    }
    m.ret_i32(0);
}

fn attr(m: &mut Machine, a: GuestPtr) -> &mut Attr {
    m.fw.libc.sync.attrs.entry(a).or_insert(Attr { detached: false, stack_top: 0, stack_size: crate::THREAD_STACK_SIZE, policy: 1, priority: 31, guard_size: default_guard_size() })
}

pub fn attr_of(m: &Machine, a: GuestPtr) -> Option<Attr> {
    m.fw.libc.sync.attrs.get(&a).copied()
}

fn attr_init(m: &mut Machine) {
    let (a,): (GuestPtr,) = m.args();
    m.fw.libc.sync.attrs.remove(&a);
    attr(m, a);
    m.ret_i32(0);
}

fn attr_destroy(m: &mut Machine) {
    let (a,): (GuestPtr,) = m.args();
    m.fw.libc.sync.attrs.remove(&a);
    m.ret_i32(0);
}

fn attr_setdetachstate(m: &mut Machine) {
    let (a, s): (GuestPtr, u32) = m.args();
    if s != 1 && s != 2 {
        m.ret_i32(EINVAL);
        return;
    }
    attr(m, a).detached = s == 2;
    m.ret_i32(0);
}

fn attr_getdetachstate(m: &mut Machine) {
    let (a, out): (GuestPtr, GuestPtr) = m.args();
    let d = attr(m, a).detached;
    m.mem_mut().write_u32(out, if d { 2 } else { 1 });
    m.ret_i32(0);
}

fn attr_setscope(m: &mut Machine) {
    let (_a, scope): (GuestPtr, i32) = m.args();
    m.ret_i32(match scope {
        1 => 0,
        2 => 45,
        _ => EINVAL,
    });
}

fn attr_setstacksize(m: &mut Machine) {
    let (a, n): (GuestPtr, u32) = m.args();
    if n < 0x4000 || n % 0x1000 != 0 {
        m.ret_i32(EINVAL);
        return;
    }
    if n > 0x0400_0000 {
        m.crash(&format!("pthread_attr_setstacksize: stacks larger than 64 MB are not implemented yet (asked {n:#x})"));
    }
    attr(m, a).stack_size = n;
    m.ret_i32(0);
}

fn attr_setstack(m: &mut Machine) {
    let (a, addr, n): (GuestPtr, GuestPtr, u32) = m.args();
    if n < 0x4000 || addr & 0xfff != 0 {
        m.ret_i32(EINVAL);
        return;
    }
    let at = attr(m, a);
    at.stack_top = addr + n;
    at.stack_size = n;
    m.ret_i32(0);
}

fn attr_setstackaddr(m: &mut Machine) {
    let (a, top): (GuestPtr, GuestPtr) = m.args();
    if top & 0xfff != 0 {
        m.ret_i32(EINVAL);
        return;
    }
    attr(m, a).stack_top = top;
    m.ret_i32(0);
}

fn attr_getstackaddr(m: &mut Machine) {
    let (a, out): (GuestPtr, GuestPtr) = m.args();
    let top = attr(m, a).stack_top;
    m.mem_mut().write_u32(out, top);
    m.ret_i32(0);
}

fn attr_getstack(m: &mut Machine) {
    let (a, addr_out, size_out): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let at = *attr(m, a);
    m.mem_mut().write_u32(addr_out, if at.stack_top == 0 { 0 } else { at.stack_top - at.stack_size });
    m.mem_mut().write_u32(size_out, at.stack_size);
    m.ret_i32(0);
}

fn attr_setguardsize(m: &mut Machine) {
    let (a, n): (GuestPtr, u32) = m.args();
    if n % 0x1000 != 0 {
        m.ret_i32(EINVAL);
        return;
    }
    attr(m, a).guard_size = n;
    m.ret_i32(0);
}

fn attr_getguardsize(m: &mut Machine) {
    let (a, out): (GuestPtr, GuestPtr) = m.args();
    let n = attr(m, a).guard_size;
    m.mem_mut().write_u32(out, n);
    m.ret_i32(0);
}

fn attr_getstacksize(m: &mut Machine) {
    let (a, out): (GuestPtr, GuestPtr) = m.args();
    let n = attr(m, a).stack_size;
    m.mem_mut().write_u32(out, n);
    m.ret_i32(0);
}

fn attr_setschedpolicy(m: &mut Machine) {
    let (a, p): (GuestPtr, i32) = m.args();
    attr(m, a).policy = p;
    m.ret_i32(0);
}

fn attr_setschedparam(m: &mut Machine) {
    let (a, p): (GuestPtr, GuestPtr) = m.args();
    let prio = m.mem().read_i32(p);
    attr(m, a).priority = prio;
    m.ret_i32(0);
}

fn attr_getschedparam(m: &mut Machine) {
    let (a, p): (GuestPtr, GuestPtr) = m.args();
    let prio = attr(m, a).priority;
    m.mem_mut().write_u32(p, prio as u32);
    m.ret_i32(0);
}

fn yield_np(m: &mut Machine) {
    thread::yield_now(m);
}

pub fn new_port(m: &mut Machine) -> u32 {
    if m.fw.libc.sync.next_port == 0 {
        m.fw.libc.sync.next_port = 0x1003;
    }
    m.fw.libc.sync.next_port += 4;
    m.fw.libc.sync.next_port
}

fn thread_port(m: &mut Machine, tid: u32) -> u32 {
    if let Some(p) = m.fw.libc.sync.thread_ports.get(&tid) {
        return *p;
    }
    let p = new_port(m);
    m.fw.libc.sync.thread_ports.insert(tid, p);
    p
}

pub fn is_semaphore(m: &Machine, port: u32) -> bool {
    m.fw.libc.sync.semaphores.contains_key(&port)
}

pub fn thread_port_of(m: &mut Machine, tid: u32) -> u32 {
    thread_port(m, tid)
}

fn mach_thread_self(m: &mut Machine) {
    let tid = thread::current_id(m);
    let p = thread_port(m, tid);
    m.ret_u32(p);
}

fn pthread_mach_thread_np(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let tid = m.fw.libc.pthread.by_handle.get(&h).copied().unwrap_or(0);
    let p = thread_port(m, tid);
    m.ret_u32(p);
}

fn mach_task_self_data(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, 0x103);
    p
}

fn semaphore_create(m: &mut Machine) {
    let (_task, out, _policy, value): (u32, GuestPtr, i32, i32) = m.args();
    let p = new_port(m);
    m.fw.libc.sync.semaphores.insert(p, value as i64);
    m.mem_mut().write_u32(out, p);
    m.ret_i32(0);
}

fn semaphore_destroy(m: &mut Machine) {
    let (_task, s): (u32, u32) = m.args();
    let r = if m.fw.libc.sync.semaphores.remove(&s).is_some() { 0 } else { 4 };
    m.ret_i32(r);
}

fn semaphore_signal(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    match m.fw.libc.sync.semaphores.get_mut(&s) {
        Some(v) => {
            *v += 1;
            m.ret_i32(0);
        }
        None => m.ret_i32(4),
    }
}

fn semaphore_signal_all(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    match m.fw.libc.sync.semaphores.get_mut(&s) {
        Some(v) => {
            if *v < 0 {
                *v = 0;
            }
            m.ret_i32(0);
        }
        None => m.ret_i32(4),
    }
}

pub fn semaphore_exists(m: &Machine, s: u32) -> bool {
    m.fw.libc.sync.semaphores.contains_key(&s)
}

pub fn semaphore_value(m: &Machine, s: u32) -> Option<i64> {
    m.fw.libc.sync.semaphores.get(&s).copied()
}

pub fn semaphore_take(m: &mut Machine, s: u32) {
    if let Some(v) = m.fw.libc.sync.semaphores.get_mut(&s) {
        *v -= 1;
    }
}

fn semaphore_wait(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    if !m.fw.libc.sync.semaphores.contains_key(&s) {
        m.ret_i32(4);
        return;
    }
    if !thread::wait_until(m, "a mach semaphore", |m| m.fw.libc.sync.semaphores.get(&s).is_none_or(|v| *v > 0)) {
        return;
    }
    if let Some(v) = m.fw.libc.sync.semaphores.get_mut(&s) {
        *v -= 1;
    }
    m.ret_i32(0);
}

fn atomic_add32(m: &mut Machine) {
    let (amount, p): (i32, GuestPtr) = m.args();
    let v = m.mem().read_i32(p).wrapping_add(amount);
    m.mem_mut().write_u32(p, v as u32);
    m.ret_i32(v);
}

fn atomic_add64(m: &mut Machine) {
    let (amount, p): (i64, GuestPtr) = m.args();
    let v = (m.mem().read_u64(p) as i64).wrapping_add(amount);
    m.mem_mut().write_u64(p, v as u64);
    m.ret_u64(v as u64);
}

fn atomic_inc32(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v = m.mem().read_i32(p).wrapping_add(1);
    m.mem_mut().write_u32(p, v as u32);
    m.ret_i32(v);
}

fn atomic_dec32(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v = m.mem().read_i32(p).wrapping_sub(1);
    m.mem_mut().write_u32(p, v as u32);
    m.ret_i32(v);
}

fn atomic_cas32(m: &mut Machine) {
    let (old, new, p): (u32, u32, GuestPtr) = m.args();
    let ok = m.mem().read_u32(p) == old;
    if ok {
        m.mem_mut().write_u32(p, new);
    }
    m.ret_bool(ok);
}

fn atomic_enqueue(m: &mut Machine) {
    let (head, item, offset): (GuestPtr, GuestPtr, u32) = m.args();
    let first = m.mem().read_u32(head);
    m.mem_mut().write_u32(item + offset, first);
    m.mem_mut().write_u32(head, item);
}

fn atomic_dequeue(m: &mut Machine) {
    let (head, offset): (GuestPtr, u32) = m.args();
    let item = m.mem().read_u32(head);
    if item != 0 {
        let next = m.mem().read_u32(item + offset);
        m.mem_mut().write_u32(head, next);
    }
    m.ret_u32(item);
}

fn atomic_or32(m: &mut Machine) {
    let (mask, p): (u32, GuestPtr) = m.args();
    let v = m.mem().read_u32(p) | mask;
    m.mem_mut().write_u32(p, v);
    m.ret_u32(v);
}

fn atomic_or32_orig(m: &mut Machine) {
    let (mask, p): (u32, GuestPtr) = m.args();
    let old = m.mem().read_u32(p);
    m.mem_mut().write_u32(p, old | mask);
    m.ret_u32(old);
}

fn atomic_and32(m: &mut Machine) {
    let (mask, p): (u32, GuestPtr) = m.args();
    let v = m.mem().read_u32(p) & mask;
    m.mem_mut().write_u32(p, v);
    m.ret_u32(v);
}

fn memory_barrier(_m: &mut Machine) {}

fn thread_policy_set(m: &mut Machine) {
    let (_thread, _flavor, _info, _count): (u32, u32, GuestPtr, u32) = m.args();
    m.ret_i32(0);
}

fn thread_info(m: &mut Machine) {
    let (port, flavor, out, count): (u32, u32, GuestPtr, GuestPtr) = m.args();
    if flavor != 3 && flavor != 4 {
        m.crash(&format!("thread_info: flavor {flavor} is not implemented yet"));
    }
    let Some(tid) = m.fw.libc.sync.thread_ports.iter().find(|(_, p)| **p == port).map(|(t, _)| *t) else {
        m.ret_i32(4);
        return;
    };
    if flavor == 4 {
        if m.mem().read_u32(count) < 6 {
            m.ret_i32(4);
            return;
        }
        let handle = m.fw.libc.pthread.by_handle.iter().find(|(_, t)| **t == tid).map(|(h, _)| *h).unwrap_or(0);
        m.mem_mut().write_u64(out, 0x1_0000 + tid as u64);
        m.mem_mut().write_u64(out + 8, handle as u64);
        m.mem_mut().write_u64(out + 16, 0);
        m.mem_mut().write_u32(count, 6);
        m.ret_i32(0);
        return;
    }
    let suspended = if tid == 0 { m.threads.main_suspended } else { m.threads.list.iter().find(|t| t.id == tid).map(|t| t.suspended).unwrap_or(0) };
    let n = m.mem().read_u32(count).min(10);
    m.mem_mut().fill(out, 0, n * 4);
    if n >= 10 {
        m.mem_mut().write_u32(out + 16, 1);
        m.mem_mut().write_u32(out + 20, 1);
        m.mem_mut().write_u32(out + 24, if suspended > 0 { 2 } else { 1 });
        m.mem_mut().write_u32(out + 32, suspended);
    }
    m.mem_mut().write_u32(count, n);
    m.ret_i32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_pthread_mutex_init", mutex_init),
    ("_pthread_mutex_destroy", mutex_destroy),
    ("_pthread_mutex_lock", mutex_lock),
    ("_pthread_mutex_trylock", mutex_trylock),
    ("_pthread_mutex_unlock", mutex_unlock),
    ("_pthread_mutexattr_init", mutexattr_init),
    ("_pthread_mutexattr_destroy", mutexattr_destroy),
    ("_pthread_mutexattr_settype", mutexattr_settype),
    ("_pthread_mutexattr_gettype", mutexattr_gettype),
    ("_pthread_cond_init", cond_init),
    ("_pthread_cond_destroy", cond_destroy),
    ("_pthread_cond_wait", cond_wait),
    ("_pthread_cond_timedwait", cond_timedwait),
    ("_pthread_cond_timedwait_relative_np", cond_timedwait_relative),
    ("_pthread_cond_signal", cond_signal),
    ("_pthread_cond_broadcast", cond_broadcast),
    ("_pthread_condattr_init", condattr_noop),
    ("_pthread_condattr_setpshared", condattr_setpshared),
    ("_pthread_condattr_destroy", condattr_noop),
    ("_pthread_once", once),
    ("_pthread_attr_init", attr_init),
    ("_pthread_attr_destroy", attr_destroy),
    ("_pthread_attr_setdetachstate", attr_setdetachstate),
    ("_pthread_attr_getdetachstate", attr_getdetachstate),
    ("_pthread_attr_setstacksize", attr_setstacksize),
    ("_pthread_attr_setscope", attr_setscope),
    ("_pthread_attr_setstackaddr", attr_setstackaddr),
    ("_pthread_attr_getstackaddr", attr_getstackaddr),
    ("_pthread_attr_getstacksize", attr_getstacksize),
    ("_pthread_attr_setguardsize", attr_setguardsize),
    ("_pthread_attr_getguardsize", attr_getguardsize),
    ("_pthread_attr_setstack", attr_setstack),
    ("_pthread_attr_getstack", attr_getstack),
    ("_pthread_attr_setschedpolicy", attr_setschedpolicy),
    ("_pthread_attr_setschedparam", attr_setschedparam),
    ("_pthread_attr_getschedparam", attr_getschedparam),
    ("_pthread_yield_np", yield_np),
    ("_pthread_mach_thread_np", pthread_mach_thread_np),
    ("_mach_thread_self", mach_thread_self),
    ("_semaphore_create", semaphore_create),
    ("_semaphore_destroy", semaphore_destroy),
    ("_semaphore_signal", semaphore_signal),
    ("_semaphore_signal_all", semaphore_signal_all),
    ("_semaphore_wait", semaphore_wait),
    ("_OSAtomicAdd32", atomic_add32),
    ("_OSAtomicAdd32Barrier", atomic_add32),
    ("_OSAtomicAdd64", atomic_add64),
    ("_OSAtomicAdd64Barrier", atomic_add64),
    ("_OSAtomicIncrement32", atomic_inc32),
    ("_OSAtomicIncrement32Barrier", atomic_inc32),
    ("_OSAtomicDecrement32", atomic_dec32),
    ("_OSAtomicDecrement32Barrier", atomic_dec32),
    ("_OSAtomicCompareAndSwap32", atomic_cas32),
    ("_OSAtomicEnqueue", atomic_enqueue),
    ("_OSAtomicDequeue", atomic_dequeue),
    ("_OSAtomicCompareAndSwap32Barrier", atomic_cas32),
    ("_OSAtomicCompareAndSwapInt", atomic_cas32),
    ("_OSAtomicCompareAndSwapIntBarrier", atomic_cas32),
    ("_OSAtomicCompareAndSwapPtr", atomic_cas32),
    ("_OSAtomicCompareAndSwapPtrBarrier", atomic_cas32),
    ("_OSAtomicOr32", atomic_or32),
    ("_OSAtomicOr32Barrier", atomic_or32),
    ("_OSAtomicOr32Orig", atomic_or32_orig),
    ("_OSAtomicOr32OrigBarrier", atomic_or32_orig),
    ("_OSAtomicAnd32", atomic_and32),
    ("_OSAtomicAnd32Barrier", atomic_and32),
    ("_OSMemoryBarrier", memory_barrier),
    ("_thread_policy_set", thread_policy_set),
    ("_thread_info", thread_info),
    ("_OSAtomicCompareAndSwap64", atomic_cas64),
    ("_OSAtomicCompareAndSwap64Barrier", atomic_cas64),
    ("_OSAtomicTestAndSet", test_and_set),
    ("_OSAtomicTestAndSetBarrier", test_and_set),
    ("_OSAtomicTestAndClear", test_and_clear),
    ("_OSAtomicTestAndClearBarrier", test_and_clear),
    ("_OSSpinLockTry", spin_try),
    ("_OSSpinLockLock", spin_lock),
    ("_OSSpinLockUnlock", spin_unlock),
];

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[("_mach_task_self_", mach_task_self_data)];

fn atomic_cas64(m: &mut Machine) {
    let (old, new, p): (i64, i64, GuestPtr) = m.args();
    let cur = m.mem().read_u64(p) as i64;
    if cur == old {
        m.mem_mut().write_u64(p, new as u64);
        m.ret_bool(true);
    } else {
        m.ret_bool(false);
    }
}

fn spin_try(m: &mut Machine) {
    let (lock,): (GuestPtr,) = m.args();
    let free = m.mem().read_i32(lock) == 0;
    if free {
        m.mem_mut().write_u32(lock, 1);
    }
    m.ret_bool(free);
}

fn spin_lock(m: &mut Machine) {
    let (lock,): (GuestPtr,) = m.args();
    if !crate::thread::wait_until(m, "an OSSpinLock", move |m| m.mem().read_i32(lock) == 0) {
        return;
    }
    m.mem_mut().write_u32(lock, 1);
}

fn spin_unlock(m: &mut Machine) {
    let (lock,): (GuestPtr,) = m.args();
    m.mem_mut().write_u32(lock, 0);
}

fn test_and_change(m: &mut Machine, set: bool) {
    let (n, addr): (u32, GuestPtr) = m.args();
    let byte = addr + (n >> 3);
    let mask = 0x80u8 >> (n & 7);
    let old = m.mem().read_u8(byte);
    let new = if set { old | mask } else { old & !mask };
    m.mem_mut().write_u8(byte, new);
    m.ret_bool(old & mask != 0);
}

fn test_and_set(m: &mut Machine) {
    test_and_change(m, true);
}

fn test_and_clear(m: &mut Machine) {
    test_and_change(m, false);
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn atomic_queues_are_last_in_first_out_through_the_link_offset() {
        let mut b = Bench::new();
        let head = b.alloc(8);
        let items: Vec<u32> = (0..3).map(|_| b.alloc(12)).collect();
        for &it in &items {
            b.call("_OSAtomicEnqueue", &[head, it, 4]);
        }
        assert_eq!(b.read_u32(items[2] + 4), items[1]);
        for &it in items.iter().rev() {
            assert_eq!(b.call_u32("_OSAtomicDequeue", &[head, 4]), it);
        }
        assert_eq!(b.call_u32("_OSAtomicDequeue", &[head, 4]), 0);
    }
}
