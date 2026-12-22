use super::posix::{alloc_fd, Fd};
use super::set_errno;
use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::io::Seek;
use std::time::Duration;

const EVFILT_READ: i16 = -1;
const EVFILT_WRITE: i16 = -2;
const EVFILT_SIGNAL: i16 = -6;
const EVFILT_TIMER: i16 = -7;
const EVFILT_USER: i16 = -10;

const EV_ADD: u16 = 0x1;
const EV_DELETE: u16 = 0x2;
const EV_ENABLE: u16 = 0x4;
const EV_DISABLE: u16 = 0x8;
const EV_ONESHOT: u16 = 0x10;
const EV_CLEAR: u16 = 0x20;
const EV_RECEIPT: u16 = 0x40;
const EV_DISPATCH: u16 = 0x80;
const EV_ERROR: u16 = 0x4000;
const EV_EOF: u16 = 0x8000;
const STORED_FLAGS: u16 = EV_ONESHOT | EV_CLEAR | EV_DISPATCH;

const NOTE_FFLAGSMASK: u32 = 0x00ff_ffff;
const NOTE_TRIGGER: u32 = 0x0100_0000;
const NOTE_FFCTRLMASK: u32 = 0xc000_0000;
const NOTE_FFAND: u32 = 0x4000_0000;
const NOTE_FFOR: u32 = 0x8000_0000;
const NOTE_FFCOPY: u32 = 0xc000_0000;
const NOTE_SECONDS: u32 = 0x1;
const NOTE_USECONDS: u32 = 0x2;
const NOTE_NSECONDS: u32 = 0x4;
const NOTE_ABSOLUTE: u32 = 0x8;

const ENOENT: i32 = 2;
const EBADF: i32 = 9;
const EINVAL: i32 = 22;

const KEVENT_SIZE: u32 = 20;
const SOCKET_SEND_SPACE: i64 = 131072;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    queues: HashMap<u32, Kqueue>,
    next: u32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Kqueue {
    notes: Vec<Knote>,
    waiting: HashMap<u32, Option<f64>>,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Event {
    ident: u32,
    filter: i16,
    flags: u16,
    fflags: u32,
    data: i32,
    udata: u32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Knote {
    ev: Event,
    enabled: bool,
    triggered: bool,
    next: f64,
    period: f64,
    count: i64,
    cleared: Option<i64>,
}

struct Status {
    data: i64,
    flags: u16,
    fflags: u32,
}

fn read_event(m: &Machine, p: GuestPtr) -> Event {
    let mem = m.mem();
    Event {
        ident: mem.read_u32(p),
        filter: mem.read_u16(p + 4) as i16,
        flags: mem.read_u16(p + 6),
        fflags: mem.read_u32(p + 8),
        data: mem.read_u32(p + 12) as i32,
        udata: mem.read_u32(p + 16),
    }
}

fn write_event(m: &mut Machine, p: GuestPtr, e: Event) {
    let mem = m.mem_mut();
    mem.write_u32(p, e.ident);
    mem.write_u16(p + 4, e.filter as u16);
    mem.write_u16(p + 6, e.flags);
    mem.write_u32(p + 8, e.fflags);
    mem.write_u32(p + 12, e.data as u32);
    mem.write_u32(p + 16, e.udata);
}

fn kq_id(m: &Machine, fd: i32) -> Option<u32> {
    match m.fw.libc.fds.get(&fd) {
        Some(Fd::Kqueue(id)) => Some(*id),
        _ => None,
    }
}

fn kqueue(m: &mut Machine) {
    let st = &mut m.fw.libc.kqueues;
    st.next += 1;
    let id = st.next;
    st.queues.insert(id, Kqueue::default());
    let fd = alloc_fd(m, Fd::Kqueue(id));
    m.ret_i32(fd);
}

pub fn fd_closed(m: &mut Machine, fd: i32, f: &Fd) {
    if let Fd::Kqueue(id) = f {
        if !m.fw.libc.fds.values().any(|o| matches!(o, Fd::Kqueue(x) if x == id)) {
            m.fw.libc.kqueues.queues.remove(id);
        }
    }
    if m.fw.libc.fds.contains_key(&fd) {
        return;
    }
    for q in m.fw.libc.kqueues.queues.values_mut() {
        q.notes.retain(|n| !(matches!(n.ev.filter, EVFILT_READ | EVFILT_WRITE) && n.ev.ident as i32 == fd));
    }
}

pub fn note_signal(m: &mut Machine, sig: i32) {
    for q in m.fw.libc.kqueues.queues.values_mut() {
        for n in q.notes.iter_mut().filter(|n| n.ev.filter == EVFILT_SIGNAL && n.ev.ident as i32 == sig) {
            n.count += 1;
        }
    }
}

fn user_fflags(stored: u32, incoming: u32) -> u32 {
    let v = incoming & NOTE_FFLAGSMASK;
    match incoming & NOTE_FFCTRLMASK {
        NOTE_FFAND => stored & v,
        NOTE_FFOR => stored | v,
        NOTE_FFCOPY => v,
        _ => stored,
    }
}

fn timer_period(data: i32, fflags: u32) -> f64 {
    let v = data.max(0) as f64;
    if fflags & NOTE_SECONDS != 0 {
        v
    } else if fflags & NOTE_USECONDS != 0 {
        v / 1e6
    } else if fflags & NOTE_NSECONDS != 0 {
        v / 1e9
    } else {
        v / 1e3
    }
}

fn arm_timer(m: &Machine, n: &mut Knote) {
    let span = timer_period(n.ev.data, n.ev.fflags);
    let now = m.now_seconds();
    if n.ev.fflags & NOTE_ABSOLUTE != 0 {
        let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        n.next = now + (span - epoch).max(0.0);
        n.period = 0.0;
    } else {
        n.next = now + span;
        n.period = span;
    }
}

fn apply(m: &mut Machine, id: u32, ch: Event) -> Result<(), i32> {
    match ch.filter {
        EVFILT_READ | EVFILT_WRITE => {
            if ch.flags & EV_ADD != 0 && !m.fw.libc.fds.contains_key(&(ch.ident as i32)) {
                return Err(EBADF);
            }
        }
        EVFILT_SIGNAL => {
            if !(1..32).contains(&ch.ident) {
                return Err(EINVAL);
            }
        }
        EVFILT_TIMER | EVFILT_USER => {}
        _ => return Err(EINVAL),
    }
    let q = m.fw.libc.kqueues.queues.get_mut(&id).ok_or(EBADF)?;
    let pos = q.notes.iter().position(|n| n.ev.ident == ch.ident && n.ev.filter == ch.filter);
    if ch.flags & EV_DELETE != 0 {
        let i = pos.ok_or(ENOENT)?;
        q.notes.remove(i);
        return Ok(());
    }
    let i = match pos {
        Some(i) => i,
        None if ch.flags & EV_ADD != 0 => {
            let ev = Event { fflags: 0, data: 0, ..ch };
            q.notes.push(Knote { ev, enabled: true, triggered: false, next: 0.0, period: 0.0, count: 0, cleared: None });
            q.notes.len() - 1
        }
        None => return Err(ENOENT),
    };
    let mut n = q.notes[i].clone();
    if ch.flags & EV_ADD != 0 {
        n.ev.flags = ch.flags & STORED_FLAGS;
        n.ev.udata = ch.udata;
        n.enabled = true;
        n.cleared = None;
    }
    match ch.filter {
        EVFILT_USER => {
            n.ev.fflags = user_fflags(n.ev.fflags, ch.fflags);
            if ch.fflags & NOTE_TRIGGER != 0 {
                n.triggered = true;
            }
            if ch.flags & EV_ADD != 0 {
                n.ev.data = ch.data;
            }
        }
        EVFILT_TIMER if ch.flags & EV_ADD != 0 => {
            n.ev.fflags = ch.fflags;
            n.ev.data = ch.data;
            n.count = 0;
            arm_timer(m, &mut n);
        }
        EVFILT_READ | EVFILT_WRITE if ch.flags & EV_ADD != 0 => {
            n.ev.fflags = ch.fflags;
            n.ev.data = ch.data;
        }
        _ => {}
    }
    if ch.flags & EV_ENABLE != 0 {
        n.enabled = true;
    }
    if ch.flags & EV_DISABLE != 0 {
        n.enabled = false;
    }
    if let Some(q) = m.fw.libc.kqueues.queues.get_mut(&id) {
        q.notes[i] = n;
    }
    Ok(())
}

fn read_amount(m: &Machine, fd: i32) -> i64 {
    match m.fw.libc.fds.get(&fd) {
        Some(Fd::Pipe { rx: Some(id), .. }) => m.fw.libc.pipes.get(id).map_or(0, |p| p.data.len() as i64),
        Some(Fd::File(f)) => {
            let mut r = f;
            let pos = r.stream_position().unwrap_or(0) as i64;
            let len = f.metadata().map(|md| md.len() as i64).unwrap_or(0);
            (len - pos).max(0)
        }
        Some(Fd::Socket(s)) if s.host.is_some() => crate::net::sock::bytes_available(m, fd).map_or(0, i64::from),
        Some(Fd::Socket(s)) => s.queue.len() as i64,
        _ => 0,
    }
}

fn write_space(m: &Machine, fd: i32) -> i64 {
    match m.fw.libc.fds.get(&fd) {
        Some(Fd::Pipe { tx: Some(id), .. }) => m.fw.libc.pipes.get(id).map_or(0, |p| super::posix::PIPE_CAPACITY.saturating_sub(p.data.len()) as i64),
        _ => SOCKET_SEND_SPACE,
    }
}

fn status(m: &Machine, n: &Knote, now: f64) -> Option<Status> {
    if !n.enabled {
        return None;
    }
    let fd = n.ev.ident as i32;
    match n.ev.filter {
        EVFILT_READ | EVFILT_WRITE => {
            let read = n.ev.filter == EVFILT_READ;
            let want = if read { 0x0001 } else { 0x0004 };
            let r = super::socket::poll_revents(m, fd, want);
            if r & (want | 0x0010) == 0 {
                return None;
            }
            let data = if read { read_amount(m, fd) } else { write_space(m, fd) };
            if n.ev.flags & EV_CLEAR != 0 && n.cleared == Some(data) {
                return None;
            }
            let flags = if r & 0x0010 != 0 { EV_EOF } else { 0 };
            Some(Status { data, flags, fflags: 0 })
        }
        EVFILT_TIMER if now >= n.next => {
            let extra = if n.period > 0.0 && n.ev.flags & EV_ONESHOT == 0 { ((now - n.next) / n.period).floor() as i64 } else { 0 };
            Some(Status { data: n.count + 1 + extra, flags: 0, fflags: 0 })
        }
        EVFILT_USER if n.triggered => Some(Status { data: n.ev.data as i64, flags: 0, fflags: n.ev.fflags & NOTE_FFLAGSMASK }),
        EVFILT_SIGNAL if n.count > 0 => Some(Status { data: n.count, flags: 0, fflags: 0 }),
        _ => None,
    }
}

fn any_ready(m: &Machine, id: u32) -> bool {
    let now = m.now_seconds();
    m.fw.libc.kqueues.queues.get(&id).is_none_or(|q| q.notes.iter().any(|n| status(m, n, now).is_some()))
}

pub fn readable(m: &Machine, fd: i32) -> bool {
    kq_id(m, fd).is_some_and(|id| any_ready(m, id))
}

fn next_timer(m: &Machine, id: u32) -> Option<f64> {
    let q = m.fw.libc.kqueues.queues.get(&id)?;
    q.notes.iter().filter(|n| n.enabled && n.ev.filter == EVFILT_TIMER).map(|n| n.next).reduce(f64::min)
}

fn watches_host_socket(m: &Machine, id: u32) -> bool {
    m.fw.libc.kqueues.queues.get(&id).is_some_and(|q| q.notes.iter().any(|n| matches!(n.ev.filter, EVFILT_READ | EVFILT_WRITE) && crate::net::sock::is_host(m, n.ev.ident as i32)))
}

fn collect(m: &mut Machine, id: u32, max: usize) -> Vec<Event> {
    let now = m.now_seconds();
    let Some(notes) = m.fw.libc.kqueues.queues.get(&id).map(|q| q.notes.clone()) else { return Vec::new() };
    let mut out = Vec::new();
    let mut kept = Vec::with_capacity(notes.len());
    for mut n in notes {
        if out.len() >= max {
            kept.push(n);
            continue;
        }
        let Some(s) = status(m, &n, now) else {
            if matches!(n.ev.filter, EVFILT_READ | EVFILT_WRITE) && n.enabled {
                n.cleared = None;
            }
            kept.push(n);
            continue;
        };
        out.push(Event { ident: n.ev.ident, filter: n.ev.filter, flags: n.ev.flags | s.flags, fflags: s.fflags, data: s.data.clamp(i32::MIN as i64, i32::MAX as i64) as i32, udata: n.ev.udata });
        if n.ev.flags & EV_ONESHOT != 0 {
            continue;
        }
        if n.ev.flags & EV_DISPATCH != 0 {
            n.enabled = false;
        }
        match n.ev.filter {
            EVFILT_TIMER if n.period > 0.0 => {
                n.next += s.data as f64 * n.period;
                n.count = 0;
            }
            EVFILT_TIMER => n.enabled = false,
            EVFILT_USER if n.ev.flags & EV_CLEAR != 0 => {
                n.triggered = false;
                n.ev.fflags = 0;
            }
            EVFILT_SIGNAL => n.count = 0,
            EVFILT_READ | EVFILT_WRITE if n.ev.flags & EV_CLEAR != 0 => n.cleared = Some(s.data),
            _ => {}
        }
        kept.push(n);
    }
    if let Some(q) = m.fw.libc.kqueues.queues.get_mut(&id) {
        q.notes = kept;
    }
    out
}

fn fail(m: &mut Machine, e: i32) {
    set_errno(m, e);
    m.ret_i32(-1);
}

fn kevent(m: &mut Machine) {
    let (kq, changes, nchanges, events, nevents, timeout): (i32, GuestPtr, i32, GuestPtr, i32, GuestPtr) = m.args();
    let Some(id) = kq_id(m, kq) else { return fail(m, EBADF) };
    if nchanges < 0 || nevents < 0 {
        return fail(m, EINVAL);
    }
    let tid = thread::current_id(m);
    let resumed = m.fw.libc.kqueues.queues.get_mut(&id).and_then(|q| q.waiting.remove(&tid));
    let mut deadline = match resumed {
        Some(d) => d,
        None => {
            let mut out = 0;
            for i in 0..nchanges as u32 {
                let ch = read_event(m, changes + i * KEVENT_SIZE);
                let receipt = match apply(m, id, ch) {
                    Err(e) => Some(e),
                    Ok(()) if ch.flags & EV_RECEIPT != 0 => Some(0),
                    Ok(()) => None,
                };
                let Some(e) = receipt else { continue };
                if out < nevents {
                    write_event(m, events + out as u32 * KEVENT_SIZE, Event { flags: ch.flags | EV_ERROR, data: e, ..ch });
                    out += 1;
                } else if e != 0 {
                    return fail(m, e);
                }
            }
            if out > 0 {
                return m.ret_i32(out);
            }
            if timeout == 0 {
                None
            } else {
                let sec = m.mem().read_u32(timeout) as i32;
                let nsec = m.mem().read_u32(timeout + 4) as i32;
                if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
                    return fail(m, EINVAL);
                }
                Some(m.now_seconds() + sec as f64 + nsec as f64 / 1e9)
            }
        }
    };
    loop {
        if !m.fw.libc.kqueues.queues.contains_key(&id) {
            return fail(m, EBADF);
        }
        let got = collect(m, id, nevents as usize);
        if !got.is_empty() || nevents == 0 {
            for (i, e) in got.iter().enumerate() {
                write_event(m, events + i as u32 * KEVENT_SIZE, *e);
            }
            return m.ret_i32(got.len() as i32);
        }
        let now = m.now_seconds();
        if deadline.is_some_and(|d| now >= d) {
            return m.ret_i32(0);
        }
        if let Some(q) = m.fw.libc.kqueues.queues.get_mut(&id) {
            q.waiting.insert(tid, deadline);
        }
        let wake = [deadline, next_timer(m, id)].into_iter().flatten().reduce(f64::min);
        let ready = move |m: &Machine| wake.is_some_and(|w| m.now_seconds() >= w) || any_ready(m, id);
        let woke = if watches_host_socket(m, id) {
            let limit = wake.map(|w| Duration::from_secs_f64((w - now).max(0.0)));
            !matches!(crate::net::wait(m, "kevent()", limit, ready), crate::net::Wait::Blocked)
        } else {
            thread::wait_until_deadline(m, "kevent()", ready, wake)
        };
        if !woke {
            return;
        }
        deadline = m.fw.libc.kqueues.queues.get_mut(&id).and_then(|q| q.waiting.remove(&tid)).unwrap_or(deadline);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[("_kqueue", kqueue), ("_kevent", kevent)];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    type Kevent = (u32, i16, u16, u32, i32, u32);

    fn change(b: &mut Bench, p: u32, ev: Kevent) {
        let (ident, filter, flags, fflags, data, udata) = ev;
        let mut v = Vec::with_capacity(20);
        v.extend_from_slice(&ident.to_le_bytes());
        v.extend_from_slice(&filter.to_le_bytes());
        v.extend_from_slice(&flags.to_le_bytes());
        v.extend_from_slice(&fflags.to_le_bytes());
        v.extend_from_slice(&data.to_le_bytes());
        v.extend_from_slice(&udata.to_le_bytes());
        b.write(p, &v);
    }

    fn timespec(b: &mut Bench, sec: u32, nsec: u32) -> u32 {
        let p = b.alloc(8);
        b.write(p, &[sec.to_le_bytes(), nsec.to_le_bytes()].concat());
        p
    }

    fn kevent(b: &mut Bench, kq: u32, ch: u32, nch: u32, ev: u32, nev: u32, ts: u32) -> i32 {
        b.call_u32("_kevent", &[kq, ch, nch, ev, nev, ts]) as i32
    }

    #[test]
    fn user_event_trigger_wakes_and_clears() {
        let mut b = Bench::new();
        let kq = b.call_u32("_kqueue", &[]);
        assert!(kq as i32 >= 3);
        let ch = b.alloc(20);
        let ev = b.alloc(40);
        let zero = timespec(&mut b, 0, 0);
        change(&mut b, ch, (7, -10, 0x1 | 0x20, 0, 0, 0xabcd));
        assert_eq!(kevent(&mut b, kq, ch, 1, ev, 2, zero), 0);
        change(&mut b, ch, (7, -10, 0, 0x0100_0000 | 0x8000_0000 | 0x5, 0, 0));
        assert_eq!(kevent(&mut b, kq, ch, 1, ev, 2, 0), 1);
        assert_eq!(b.read_u32(ev), 7);
        assert_eq!(b.read_u32(ev + 4) & 0xffff, 0xfff6);
        assert_eq!(b.read_u32(ev + 8), 5);
        assert_eq!(b.read_u32(ev + 16), 0xabcd);
        assert_eq!(kevent(&mut b, kq, 0, 0, ev, 2, zero), 0);
        change(&mut b, ch, (7, -10, 0x2, 0, 0, 0));
        assert_eq!(kevent(&mut b, kq, ch, 1, ev, 2, zero), 0);
        change(&mut b, ch, (7, -10, 0x2, 0, 0, 0));
        assert_eq!(kevent(&mut b, kq, ch, 1, ev, 2, zero), 1);
        assert_eq!(b.read_u32(ev + 4) >> 16, 0x4002);
        assert_eq!(b.read_u32(ev + 12), 2);
        assert_eq!(b.call_u32("_close", &[kq]), 0);
        assert_eq!(kevent(&mut b, kq, 0, 0, ev, 2, zero), -1);
    }

    #[test]
    fn timer_fires_after_its_period() {
        let mut b = Bench::new();
        let kq = b.call_u32("_kqueue", &[]);
        let ch = b.alloc(20);
        let ev = b.alloc(20);
        let zero = timespec(&mut b, 0, 0);
        change(&mut b, ch, (1, -7, 0x1, 0x2, 30_000, 9));
        assert_eq!(kevent(&mut b, kq, ch, 1, ev, 1, zero), 0);
        let start = std::time::Instant::now();
        assert_eq!(kevent(&mut b, kq, 0, 0, ev, 1, 0), 1);
        assert!(start.elapsed() >= std::time::Duration::from_millis(20));
        assert_eq!(b.read_u32(ev), 1);
        assert!(b.read_u32(ev + 12) >= 1);
        assert_eq!(b.read_u32(ev + 16), 9);
        change(&mut b, ch, (1, -7, 0x2, 0, 0, 0));
        assert_eq!(kevent(&mut b, kq, ch, 1, 0, 0, 0), 0);
        change(&mut b, ch, (2, -7, 0x1 | 0x10, 0, 10, 0));
        let long = timespec(&mut b, 2, 0);
        assert_eq!(kevent(&mut b, kq, ch, 1, ev, 1, long), 1);
        assert_eq!(b.read_u32(ev), 2);
        let short = timespec(&mut b, 0, 5_000_000);
        assert_eq!(kevent(&mut b, kq, 0, 0, ev, 1, short), 0);
    }

    #[test]
    fn pipe_read_filter_reports_bytes_and_eof() {
        let mut b = Bench::new();
        let fds = b.alloc(8);
        assert_eq!(b.call_u32("_pipe", &[fds]), 0);
        let (r, w) = (b.read_u32(fds), b.read_u32(fds + 4));
        let kq = b.call_u32("_kqueue", &[]);
        let ch = b.alloc(20);
        let ev = b.alloc(20);
        let zero = timespec(&mut b, 0, 0);
        change(&mut b, ch, (r, -1, 0x1, 0, 0, 3));
        assert_eq!(kevent(&mut b, kq, ch, 1, ev, 1, zero), 0);
        let data = b.bytes(b"hello");
        assert_eq!(b.call_u32("_write", &[w, data, 5]), 5);
        assert_eq!(kevent(&mut b, kq, 0, 0, ev, 1, 0), 1);
        assert_eq!(b.read_u32(ev), r);
        assert_eq!(b.read_u32(ev + 12), 5);
        assert_eq!(b.read_u32(ev + 16), 3);
        let buf = b.alloc(8);
        assert_eq!(b.call_u32("_read", &[r, buf, 8]), 5);
        assert_eq!(kevent(&mut b, kq, 0, 0, ev, 1, zero), 0);
        assert_eq!(b.call_u32("_close", &[w]), 0);
        assert_eq!(kevent(&mut b, kq, 0, 0, ev, 1, zero), 1);
        assert_eq!(b.read_u32(ev + 4) >> 16, 0x8000);
        assert_eq!(b.call_u32("_close", &[r]), 0);
        assert_eq!(kevent(&mut b, kq, 0, 0, ev, 1, zero), 0);
    }
}
