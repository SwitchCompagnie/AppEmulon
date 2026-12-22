use super::set_errno;
use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use crate::frameworks::DataFn;

const EINVAL: i32 = 22;
const SIGALRM: i32 = 14;
const ITIMER_REAL: i32 = 0;
const ITIMER_VIRTUAL: i32 = 1;
const ITIMER_PROF: i32 = 2;
const IGNORED_BY_DEFAULT: [i32; 6] = [16, 18, 20, 23, 28, 29];

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct RealTimer {
    deadline: f64,
    interval: f64,
    tid: u32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    real: Option<RealTimer>,
    pending: Vec<(u32, i32)>,
}

pub fn bit(sig: i32) -> u32 {
    1u32 << ((sig - 1) as u32 & 31)
}

fn remaining(m: &Machine) -> (f64, f64) {
    match m.fw.libc.signals.real {
        Some(t) => ((t.deadline - m.now_seconds()).max(0.0), t.interval),
        None => (0.0, 0.0),
    }
}

fn arm_real(m: &mut Machine, value: f64, interval: f64) {
    let tid = thread::current_id(m);
    let now = m.now_seconds();
    m.fw.libc.signals.real = if value > 0.0 { Some(RealTimer { deadline: now + value, interval: interval.max(0.0), tid }) } else { None };
}

fn read_timeval(m: &Machine, p: GuestPtr) -> Option<f64> {
    let secs = m.mem().read_u32(p) as i32;
    let usecs = m.mem().read_u32(p + 4) as i32;
    if secs < 0 || !(0..1_000_000).contains(&usecs) {
        return None;
    }
    Some(secs as f64 + usecs as f64 / 1e6)
}

fn write_timeval(m: &mut Machine, p: GuestPtr, v: f64) {
    let micros = (v * 1e6).ceil() as u64;
    m.mem_mut().write_u32(p, (micros / 1_000_000) as u32);
    m.mem_mut().write_u32(p + 4, (micros % 1_000_000) as u32);
}

fn alarm(m: &mut Machine) {
    let (secs,): (u32,) = m.args();
    let (left, _) = remaining(m);
    arm_real(m, secs as f64, 0.0);
    m.ret_u32(left.ceil() as u32);
}

fn ualarm(m: &mut Machine) {
    let (usecs, interval): (u32, u32) = m.args();
    let (left, _) = remaining(m);
    arm_real(m, usecs as f64 / 1e6, interval as f64 / 1e6);
    m.ret_u32((left * 1e6).ceil().min(u32::MAX as f64) as u32);
}

fn setitimer(m: &mut Machine) {
    let (which, new, old): (i32, GuestPtr, GuestPtr) = m.args();
    if !(ITIMER_REAL..=ITIMER_PROF).contains(&which) {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    let parsed = if new != 0 {
        match (read_timeval(m, new), read_timeval(m, new + 8)) {
            (Some(i), Some(v)) => Some((i, v)),
            _ => {
                set_errno(m, EINVAL);
                m.ret_i32(-1);
                return;
            }
        }
    } else {
        None
    };
    if which != ITIMER_REAL && parsed.is_some_and(|(_, v)| v > 0.0) {
        let name = if which == ITIMER_VIRTUAL { "ITIMER_VIRTUAL" } else { "ITIMER_PROF" };
        m.crash(&format!("setitimer({name}) with a running timer is not implemented yet (CPU-time timers are not emulated)"));
    }
    if old != 0 {
        let (left, interval) = if which == ITIMER_REAL { remaining(m) } else { (0.0, 0.0) };
        write_timeval(m, old, interval);
        write_timeval(m, old + 8, left);
    }
    if let Some((interval, value)) = parsed {
        if which == ITIMER_REAL {
            arm_real(m, value, interval);
        }
    }
    m.ret_i32(0);
}

fn getitimer(m: &mut Machine) {
    let (which, value): (i32, GuestPtr) = m.args();
    if !(ITIMER_REAL..=ITIMER_PROF).contains(&which) || value == 0 {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    let (left, interval) = if which == ITIMER_REAL { remaining(m) } else { (0.0, 0.0) };
    write_timeval(m, value, interval);
    write_timeval(m, value + 8, left);
    m.ret_i32(0);
}

fn expire_timers(m: &mut Machine) {
    let Some(t) = m.fw.libc.signals.real else { return };
    let now = m.now_seconds();
    if now < t.deadline {
        return;
    }
    let st = &mut m.fw.libc.signals;
    if !st.pending.iter().any(|&(_, s)| s == SIGALRM) {
        st.pending.push((t.tid, SIGALRM));
    }
    st.real = if t.interval > 0.0 {
        let skipped = ((now - t.deadline) / t.interval).floor() + 1.0;
        Some(RealTimer { deadline: t.deadline + skipped * t.interval, ..t })
    } else {
        None
    };
}

fn thread_alive(m: &Machine, tid: u32) -> bool {
    tid == 0 || m.threads.list.iter().any(|t| t.id == tid && !t.finished)
}

pub fn default_ignored(sig: i32) -> bool {
    IGNORED_BY_DEFAULT.contains(&sig)
}

pub fn deliver_pending(m: &mut Machine) -> bool {
    if m.fw.libc.signals.real.is_none() && m.fw.libc.signals.pending.is_empty() {
        return false;
    }
    expire_timers(m);
    if m.fw.libc.signals.pending.is_empty() || super::fast::in_atomic(m, m.cpu.pc()) {
        return false;
    }
    let tid = thread::current_id(m);
    let mask = super::signals::sig_mask(m);
    let Some(i) = m.fw.libc.signals.pending.iter().position(|&(t, s)| (t == tid || !thread_alive(m, t)) && mask & bit(s) == 0) else {
        return false;
    };
    let (_, sig) = m.fw.libc.signals.pending.remove(i);
    let [handler, act_mask, flags] = super::signals::signal_action(m, sig);
    match handler {
        0 if default_ignored(sig) => false,
        0 => m.crash(&format!("the process was terminated by signal {sig} (no handler installed)")),
        1 => false,
        h => {
            super::signals::push_signal_frame(m, sig, h, act_mask, flags, 0, None);
            true
        }
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[("_alarm", alarm), ("_ualarm", ualarm), ("_setitimer", setitimer), ("_getitimer", getitimer),
    ("_sigaction", sigaction),
    ("_raise", raise),
    ("_sigaltstack", sigaltstack),
    ("_sigprocmask", sigprocmask),
    ("_pthread_sigmask", pthread_sigmask),
];

fn sigaction(m: &mut Machine) {
    let (sig, act, old): (i32, GuestPtr, GuestPtr) = m.args();
    if !(1..32).contains(&sig) || ((sig == 9 || sig == 17) && act != 0) {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    let prev = m.fw.libc.extra2.handlers.get(&sig).copied().unwrap_or([0; 3]);
    if old != 0 {
        for (i, w) in prev.iter().enumerate() {
            m.mem_mut().write_u32(old + i as u32 * 4, *w);
        }
    }
    if act != 0 {
        let v = [m.mem().read_u32(act), m.mem().read_u32(act + 4), m.mem().read_u32(act + 8)];
        m.fw.libc.extra2.handlers.insert(sig, v);
    }
    m.ret_i32(0);
}

pub fn signal_handler(m: &Machine, sig: i32) -> Option<(u32, bool)> {
    m.fw.libc.extra2.handlers.get(&sig).map(|h| (h[0], h[2] & 0x40 != 0))
}

pub fn signal_action(m: &Machine, sig: i32) -> [u32; 3] {
    m.fw.libc.extra2.handlers.get(&sig).copied().unwrap_or([0; 3])
}

pub fn set_action(m: &mut Machine, sig: i32, action: [u32; 3]) -> [u32; 3] {
    m.fw.libc.extra2.handlers.insert(sig, action).unwrap_or([0; 3])
}

pub fn reset_handler(m: &mut Machine, sig: i32) {
    m.fw.libc.extra2.handlers.remove(&sig);
}

const SIGBUS: i32 = 10;

const SIGSEGV: i32 = 11;

const SIGINFO_SIZE: u32 = 64;

const UCONTEXT_SIZE: u32 = 32;

const MCONTEXT_SIZE: u32 = 340;

const MC_SS: u32 = 12;

const MC_FS: u32 = 80;

const FAULT_STREAK_LIMIT: u32 = 64;

const SA_RESETHAND: u32 = 0x4;

const SA_NODEFER: u32 = 0x10;

const UNBLOCKABLE: u32 = (1 << 8) | (1 << 16);

fn raise(m: &mut Machine) {
    let (sig,): (i32,) = m.args();
    if !(1..32).contains(&sig) {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    super::kqueue::note_signal(m, sig);
    let handler = super::signals::signal_handler(m, sig);
    match handler {
        Some((h, siginfo)) if h > 1 => {
            if siginfo {
                m.call_guest(h, &[sig as u32, 0, 0]);
            } else {
                m.call_guest(h, &[sig as u32]);
            }
            m.ret_i32(0);
        }
        Some((1, _)) => m.ret_i32(0),
        _ => {
            if matches!(sig, 16 | 18 | 20 | 23 | 28 | 29) {
                m.ret_i32(0);
            } else {
                m.crash(&format!("raise({sig}): the process was terminated by signal {sig}"));
            }
        }
    }
}

fn sigaltstack(m: &mut Machine) {
    let (ss, old): (GuestPtr, GuestPtr) = m.args();
    if old != 0 {
        let v = m.fw.libc.extra3.alt_stack;
        for (i, w) in v.iter().enumerate() {
            m.mem_mut().write_u32(old + i as u32 * 4, *w);
        }
    }
    if ss != 0 {
        let v = [m.mem().read_u32(ss), m.mem().read_u32(ss + 4), m.mem().read_u32(ss + 8)];
        m.fw.libc.extra3.alt_stack = v;
    }
    m.ret_i32(0);
}

fn change_sig_mask(m: &mut Machine, how: i32, set: GuestPtr, old: GuestPtr) -> bool {
    let cur = m.fw.libc.extra3.sig_mask;
    if set != 0 && !(1..=3).contains(&how) {
        return false;
    }
    if old != 0 {
        m.mem_mut().write_u32(old, cur);
    }
    if set != 0 {
        let s = m.mem().read_u32(set);
        let next = match how {
            1 => cur | s,
            2 => cur & !s,
            _ => s,
        };
        set_sig_mask(m, next);
    }
    true
}

fn sigprocmask(m: &mut Machine) {
    let (how, set, old): (i32, GuestPtr, GuestPtr) = m.args();
    if change_sig_mask(m, how, set, old) {
        m.ret_i32(0);
    } else {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
    }
}

fn pthread_sigmask(m: &mut Machine) {
    let (how, set, old): (i32, GuestPtr, GuestPtr) = m.args();
    let r = if change_sig_mask(m, how, set, old) { 0 } else { EINVAL };
    m.ret_i32(r);
}

const SIGNAMES: [&str; 32] = [
    "", "hup", "int", "quit", "ill", "trap", "abrt", "emt", "fpe", "kill", "bus", "segv", "sys", "pipe", "alrm", "term", "urg", "stop", "tstp", "cont", "chld", "ttin", "ttou", "io", "xcpu", "xfsz", "vtalrm", "prof", "winch", "info", "usr1", "usr2",
];

fn sys_signame(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.extra3.signames == 0 {
        let arr = m.alloc_static(32 * 4);
        for (i, n) in SIGNAMES.iter().enumerate() {
            let s = m.alloc_static_cstr(n);
            m.mem_mut().write_u32(arr + i as u32 * 4, s);
        }
        m.fw.libc.extra3.signames = arr;
    }
    m.fw.libc.extra3.signames
}

pub fn sig_mask(m: &Machine) -> u32 {
    m.fw.libc.extra3.sig_mask
}

pub fn set_sig_mask(m: &mut Machine, mask: u32) {
    m.fw.libc.extra3.sig_mask = mask & !UNBLOCKABLE;
}

pub fn deliver_fault(m: &mut Machine, message: &str) -> bool {
    let Some((write, addr)) = m.cpu.take_fault() else { return false };
    let pc = m.cpu.pc();
    let streak = &mut m.fw.libc.extra2.fault_streak;
    if streak.0 == pc {
        streak.1 += 1;
        if streak.1 > FAULT_STREAK_LIMIT {
            return false;
        }
    } else {
        *streak = (pc, 1);
    }
    super::mach::raise_bad_access(m, write, addr as u32, message) || deliver_fault_signal(m, write, addr as u32)
}

pub fn deliver_fault_signal(m: &mut Machine, write: bool, addr: u32) -> bool {
    let found = [SIGSEGV, SIGBUS].iter().find_map(|s| {
        let [h, mask, flags] = super::signals::signal_action(m, *s);
        (h > 1 && flags & 0x40 != 0).then_some((*s, h, mask, flags))
    });
    let Some((sig, handler, mask, flags)) = found else { return false };
    push_signal_frame(m, sig, handler, mask, flags, if sig == SIGSEGV { 1 } else { 2 }, Some((write, addr)));
    true
}

pub fn push_signal_frame(m: &mut Machine, sig: i32, handler: GuestPtr, act_mask: u32, flags: u32, code: u32, fault: Option<(bool, u32)>) {
    let st = m.cpu.save();
    let total = SIGINFO_SIZE + UCONTEXT_SIZE + MCONTEXT_SIZE;
    let frame = (st.regs[13].wrapping_sub(512 + total)) & !15;
    let info = frame;
    let uctx = info + SIGINFO_SIZE;
    let mctx = uctx + UCONTEXT_SIZE;
    let old_mask = sig_mask(m);
    let mem = m.mem_mut();
    mem.fill(frame, 0, total);
    mem.write_u32(info, sig as u32);
    mem.write_u32(info + 8, code);
    mem.write_u32(uctx + 4, old_mask);
    mem.write_u32(uctx + 24, MCONTEXT_SIZE);
    mem.write_u32(uctx + 28, mctx);
    if let Some((write, addr)) = fault {
        mem.write_u32(info + 24, addr);
        mem.write_u32(mctx + 4, if write { 0x800 } else { 0 });
        mem.write_u32(mctx + 8, addr);
    }
    for (i, r) in st.regs.iter().enumerate() {
        mem.write_u32(mctx + MC_SS + i as u32 * 4, *r);
    }
    mem.write_u32(mctx + MC_SS + 64, st.cpsr);
    for (i, d) in st.d.iter().enumerate() {
        mem.write_u64(mctx + MC_FS + i as u32 * 8, *d);
    }
    mem.write_u32(mctx + MC_FS + 256, st.fpscr);
    if m.fw.libc.extra2.sigreturn == 0 {
        m.fw.libc.extra2.sigreturn = crate::dyld::host_fn_trampoline(m, "_sigreturn", sigreturn);
    }
    let tid = crate::thread::current_id(m);
    let sp = st.regs[13];
    m.fw.libc.extra2.signal_frames.retain(|&(t, f)| t != tid || f > sp);
    m.fw.libc.extra2.signal_frames.push((tid, mctx));
    let deferred = if flags & SA_NODEFER != 0 { 0 } else { super::signals::bit(sig) };
    set_sig_mask(m, old_mask | act_mask | deferred);
    if flags & SA_RESETHAND != 0 {
        super::signals::reset_handler(m, sig);
    }
    let ret = m.fw.libc.extra2.sigreturn;
    m.cpu.set_reg(0, sig as u32);
    m.cpu.set_reg(1, info);
    m.cpu.set_reg(2, uctx);
    m.cpu.set_reg(13, frame);
    m.cpu.set_reg(14, ret);
    m.cpu.set_pc_with_thumb(handler);
}

fn sigreturn(m: &mut Machine) {
    let tid = crate::thread::current_id(m);
    let Some(i) = m.fw.libc.extra2.signal_frames.iter().rposition(|(t, _)| *t == tid) else {
        m.crash("a signal handler returned without a pending signal frame");
    };
    let (_, mctx) = m.fw.libc.extra2.signal_frames.remove(i);
    let mem = m.mem();
    let mask = mem.read_u32(mctx - UCONTEXT_SIZE + 4);
    let mut s = m.cpu.save();
    for (i, r) in s.regs.iter_mut().enumerate().take(16) {
        *r = mem.read_u32(mctx + MC_SS + i as u32 * 4);
    }
    s.cpsr = mem.read_u32(mctx + MC_SS + 64);
    for (i, d) in s.d.iter_mut().enumerate().take(32) {
        *d = mem.read_u64(mctx + MC_FS + i as u32 * 8);
    }
    s.fpscr = mem.read_u32(mctx + MC_FS + 256);
    if s.regs[15] & 1 != 0 {
        s.cpsr |= 0x20;
        s.regs[15] &= !1;
    }
    m.cpu.restore(&s);
    set_sig_mask(m, mask);
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_sys_signame", sys_signame),
];
