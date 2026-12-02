use super::set_errno;
use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;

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
    let mask = super::extra3::sig_mask(m);
    let Some(i) = m.fw.libc.signals.pending.iter().position(|&(t, s)| (t == tid || !thread_alive(m, t)) && mask & bit(s) == 0) else {
        return false;
    };
    let (_, sig) = m.fw.libc.signals.pending.remove(i);
    let [handler, act_mask, flags] = super::extra2::signal_action(m, sig);
    match handler {
        0 if default_ignored(sig) => false,
        0 => m.crash(&format!("the process was terminated by signal {sig} (no handler installed)")),
        1 => false,
        h => {
            super::extra3::push_signal_frame(m, sig, h, act_mask, flags, 0, None);
            true
        }
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[("_alarm", alarm), ("_ualarm", ualarm), ("_setitimer", setitimer), ("_getitimer", getitimer)];
