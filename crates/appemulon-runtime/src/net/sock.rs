use super::Wait;
use crate::libc::posix::Fd;
use crate::libc::set_errno;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use socket2::{Domain, Protocol, SockAddr, SockRef, Socket, Type};
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, SocketAddrV4, SocketAddrV6, TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const AF_INET: i32 = 2;
pub const AF_INET6: i32 = 30;
const SOCK_STREAM: i32 = 1;
const SOCK_DGRAM: i32 = 2;
const EAGAIN: i32 = 35;
const EINPROGRESS: i32 = 36;
const EALREADY: i32 = 37;
const ENOTSOCK: i32 = 38;
const EDESTADDRREQ: i32 = 39;
const EPROTONOSUPPORT: i32 = 43;
const EOPNOTSUPP: i32 = 45;
const EAFNOSUPPORT: i32 = 47;
const EISCONN: i32 = 56;
const ENOTCONN: i32 = 57;
const ETIMEDOUT: i32 = 60;
const EINVAL: i32 = 22;
const EBADF: i32 = 9;
const EPIPE: i32 = 32;
const MSG_PEEK: i32 = 0x2;
const MSG_WAITALL: i32 = 0x40;
const MSG_DONTWAIT: i32 = 0x80;
const CONNECT_LIMIT: Duration = Duration::from_secs(75);

pub enum Conn {
    Raw(Socket),
    Connecting,
    Tcp(TcpStream),
    Udp(UdpSocket),
    Listener(TcpListener),
    Failed,
    Closed,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Slot {
    pub conn: Conn,
    pub error: i32,
    #[serde(skip)]
    pub accepted: VecDeque<(TcpStream, SocketAddr)>,
    pub peer: Option<SocketAddr>,
    pub local: Option<SocketAddr>,
    pub read_shut: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct HostSock {
    pub slot: Arc<Mutex<Slot>>,
    pub domain: i32,
    pub stream: bool,
    pub waiting_connect: bool,
    pub rcv_timeout: Option<Duration>,
    pub snd_timeout: Option<Duration>,
}

pub fn errno_of(e: &io::Error) -> i32 {
    match e.raw_os_error() {
        Some(10004) => return 4,
        Some(10013) => return 13,
        Some(10022) => return EINVAL,
        Some(10035) => return EAGAIN,
        Some(10036) => return EINPROGRESS,
        Some(10037) => return EALREADY,
        Some(10040) => return 40,
        Some(10047) => return EAFNOSUPPORT,
        Some(10048) => return 48,
        Some(10049) => return 49,
        Some(10050) => return 50,
        Some(10051) => return 51,
        Some(10052) => return 52,
        Some(10053) => return 53,
        Some(10054) => return 54,
        Some(10055) => return 55,
        Some(10056) => return EISCONN,
        Some(10057) => return ENOTCONN,
        Some(10058) => return 58,
        Some(10060) => return ETIMEDOUT,
        Some(10061) => return 61,
        Some(10064) => return 64,
        Some(10065) => return 65,
        _ => {}
    }
    match e.kind() {
        ErrorKind::ConnectionRefused => 61,
        ErrorKind::ConnectionReset => 54,
        ErrorKind::ConnectionAborted => 53,
        ErrorKind::NotConnected => ENOTCONN,
        ErrorKind::AddrInUse => 48,
        ErrorKind::AddrNotAvailable => 49,
        ErrorKind::BrokenPipe => EPIPE,
        ErrorKind::WouldBlock => EAGAIN,
        ErrorKind::TimedOut => ETIMEDOUT,
        ErrorKind::InvalidInput => EINVAL,
        ErrorKind::PermissionDenied => 13,
        ErrorKind::HostUnreachable => 65,
        ErrorKind::NetworkUnreachable => 51,
        ErrorKind::NetworkDown => 50,
        ErrorKind::Interrupted => 4,
        _ => 5,
    }
}

pub fn decode_addr(b: &[u8]) -> Option<SocketAddr> {
    if b.len() < 2 {
        return None;
    }
    match b[1] as i32 {
        AF_INET if b.len() >= 8 => {
            let port = u16::from_be_bytes([b[2], b[3]]);
            Some(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(b[4], b[5], b[6], b[7]), port)))
        }
        AF_INET6 if b.len() >= 24 => {
            let port = u16::from_be_bytes([b[2], b[3]]);
            let flow = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);
            let mut ip = [0u8; 16];
            ip.copy_from_slice(&b[8..24]);
            let scope = if b.len() >= 28 { u32::from_le_bytes([b[24], b[25], b[26], b[27]]) } else { 0 };
            Some(SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::from(ip), port, flow, scope)))
        }
        _ => None,
    }
}

pub fn encode_addr(a: &SocketAddr) -> Vec<u8> {
    match a {
        SocketAddr::V4(v) => {
            let mut out = vec![0u8; 16];
            out[0] = 16;
            out[1] = AF_INET as u8;
            out[2..4].copy_from_slice(&v.port().to_be_bytes());
            out[4..8].copy_from_slice(&v.ip().octets());
            out
        }
        SocketAddr::V6(v) => {
            let mut out = vec![0u8; 28];
            out[0] = 28;
            out[1] = AF_INET6 as u8;
            out[2..4].copy_from_slice(&v.port().to_be_bytes());
            out[4..8].copy_from_slice(&v.flowinfo().to_be_bytes());
            out[8..24].copy_from_slice(&v.ip().octets());
            out[24..28].copy_from_slice(&v.scope_id().to_le_bytes());
            out
        }
    }
}

pub fn write_addr(m: &mut Machine, addr: GuestPtr, len_ptr: GuestPtr, a: &SocketAddr) {
    if addr == 0 || len_ptr == 0 {
        return;
    }
    let bytes = encode_addr(a);
    let cap = m.mem().read_u32(len_ptr) as usize;
    let n = bytes.len().min(cap);
    m.mem_mut().write_bytes(addr, &bytes[..n]);
    m.mem_mut().write_u32(len_ptr, bytes.len() as u32);
}

fn std_addr(a: &SockAddr) -> Option<SocketAddr> {
    a.as_socket()
}

pub fn create(domain: i32, kind: i32, proto: i32) -> Result<HostSock, i32> {
    let d = match domain {
        AF_INET => Domain::IPV4,
        AF_INET6 => Domain::IPV6,
        _ => return Err(EAFNOSUPPORT),
    };
    let base = kind & 0xffff;
    let (t, p) = match (base, proto) {
        (SOCK_STREAM, 0 | 6) => (Type::STREAM, Protocol::TCP),
        (SOCK_DGRAM, 0 | 17) => (Type::DGRAM, Protocol::UDP),
        (SOCK_STREAM | SOCK_DGRAM, _) => return Err(EPROTONOSUPPORT),
        _ => return Err(1),
    };
    let s = Socket::new(d, t, Some(p)).map_err(|e| errno_of(&e))?;
    s.set_nonblocking(true).map_err(|e| errno_of(&e))?;
    let conn = if base == SOCK_DGRAM { Conn::Udp(UdpSocket::from(s)) } else { Conn::Raw(s) };
    let slot = Slot { conn, error: 0, accepted: VecDeque::new(), peer: None, local: None, read_shut: false };
    Ok(HostSock { slot: Arc::new(Mutex::new(slot)), domain, stream: base == SOCK_STREAM, waiting_connect: false, rcv_timeout: None, snd_timeout: None })
}

pub fn host(m: &Machine, fd: i32) -> Option<HostSock> {
    match m.fw.libc.fds.get(&fd) {
        Some(Fd::Socket(s)) => s.host.clone(),
        _ => None,
    }
}

fn host_mut(m: &mut Machine, fd: i32) -> Option<&mut HostSock> {
    match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::Socket(s)) => s.host.as_mut(),
        _ => None,
    }
}

pub fn is_host(m: &Machine, fd: i32) -> bool {
    host(m, fd).is_some()
}

fn guest_nonblocking(m: &Machine, fd: i32) -> bool {
    matches!(m.fw.libc.fds.get(&fd), Some(Fd::Socket(s)) if s.nonblocking)
}

fn fail(m: &mut Machine, e: i32) {
    set_errno(m, e);
    m.ret_i32(-1);
}

impl Slot {
    pub fn readable(&mut self) -> bool {
        if self.error != 0 || self.read_shut {
            return true;
        }
        match &self.conn {
            Conn::Tcp(t) => {
                let mut b = [0u8; 1];
                match t.peek(&mut b) {
                    Ok(_) => true,
                    Err(e) => e.kind() != ErrorKind::WouldBlock,
                }
            }
            Conn::Udp(u) => {
                let mut b = [0u8; 1];
                match u.peek_from(&mut b) {
                    Ok(_) => true,
                    Err(e) => e.kind() != ErrorKind::WouldBlock,
                }
            }
            Conn::Listener(l) => {
                while let Ok((s, a)) = l.accept() {
                    self.accepted.push_back((s, a));
                }
                !self.accepted.is_empty()
            }
            Conn::Failed | Conn::Closed => true,
            Conn::Raw(_) | Conn::Connecting => false,
        }
    }

    pub fn writable(&self) -> bool {
        matches!(self.conn, Conn::Tcp(_) | Conn::Udp(_) | Conn::Failed | Conn::Closed) || self.error != 0
    }

    pub fn available(&self) -> usize {
        let mut buf = vec![0u8; 65536];
        match &self.conn {
            Conn::Tcp(t) => t.peek(&mut buf).unwrap_or(0),
            Conn::Udp(u) => u.peek_from(&mut buf).map(|(n, _)| n).unwrap_or(0),
            _ => 0,
        }
    }

    pub fn connected(&self) -> bool {
        matches!(self.conn, Conn::Tcp(_))
    }

    pub fn connecting(&self) -> bool {
        matches!(self.conn, Conn::Connecting)
    }

    fn sock_ref(&self) -> Option<SockRef<'_>> {
        match &self.conn {
            Conn::Raw(s) => Some(SockRef::from(s)),
            Conn::Tcp(t) => Some(SockRef::from(t)),
            Conn::Udp(u) => Some(SockRef::from(u)),
            Conn::Listener(l) => Some(SockRef::from(l)),
            _ => None,
        }
    }
}

pub fn start_connect(h: &HostSock, to: SocketAddr) -> Result<bool, i32> {
    let mut slot = h.slot.lock().map_err(|_| EBADF)?;
    match std::mem::replace(&mut slot.conn, Conn::Connecting) {
        Conn::Raw(s) => {
            let shared = h.slot.clone();
            let spawned = std::thread::Builder::new().name("appemulon-connect".into()).spawn(move || {
                let r = s.set_nonblocking(false).and_then(|_| s.connect_timeout(&SockAddr::from(to), CONNECT_LIMIT)).and_then(|_| s.set_nonblocking(true));
                let Ok(mut slot) = shared.lock() else { return };
                if matches!(slot.conn, Conn::Closed) {
                    return;
                }
                match r {
                    Ok(()) => {
                        slot.local = s.local_addr().ok().and_then(|a| std_addr(&a));
                        slot.peer = Some(to);
                        slot.conn = Conn::Tcp(TcpStream::from(s));
                    }
                    Err(e) => {
                        slot.error = errno_of(&e);
                        slot.conn = Conn::Failed;
                    }
                }
            });
            if spawned.is_err() {
                slot.conn = Conn::Failed;
                slot.error = 55;
            }
            Ok(true)
        }
        Conn::Udp(u) => {
            let r = u.connect(to);
            slot.conn = Conn::Udp(u);
            match r {
                Ok(()) => {
                    slot.peer = Some(to);
                    Ok(false)
                }
                Err(e) => Err(errno_of(&e)),
            }
        }
        Conn::Connecting => {
            slot.conn = Conn::Connecting;
            Err(EALREADY)
        }
        Conn::Tcp(t) => {
            slot.conn = Conn::Tcp(t);
            Err(EISCONN)
        }
        Conn::Listener(l) => {
            slot.conn = Conn::Listener(l);
            Err(EOPNOTSUPP)
        }
        Conn::Failed => {
            slot.conn = Conn::Failed;
            Err(EINVAL)
        }
        Conn::Closed => {
            slot.conn = Conn::Closed;
            Err(EBADF)
        }
    }
}

pub fn connect(m: &mut Machine, fd: i32, addr: GuestPtr, len: u32) {
    let Some(h) = host(m, fd) else {
        fail(m, ENOTSOCK);
        return;
    };
    let nonblocking = guest_nonblocking(m, fd);
    if h.waiting_connect {
        let slot = h.slot.clone();
        match super::wait(m, "connect()", None, move |_| slot.lock().map(|s| !s.connecting()).unwrap_or(true)) {
            Wait::Blocked => return,
            Wait::Ready | Wait::TimedOut => {}
        }
        if let Some(x) = host_mut(m, fd) {
            x.waiting_connect = false;
        }
        let err = h.slot.lock().map(|mut s| std::mem::take(&mut s.error)).unwrap_or(EBADF);
        if err != 0 {
            fail(m, err);
        } else {
            m.ret_i32(0);
        }
        return;
    }
    let bytes = if addr != 0 { m.mem().bytes(addr, len).to_vec() } else { Vec::new() };
    let Some(to) = decode_addr(&bytes) else {
        fail(m, if bytes.len() >= 2 { EAFNOSUPPORT } else { EINVAL });
        return;
    };
    let to = match (h.domain, to) {
        (AF_INET6, SocketAddr::V4(v)) => SocketAddr::V6(SocketAddrV6::new(v.ip().to_ipv6_mapped(), v.port(), 0, 0)),
        (_, a) => a,
    };
    let started = start_connect(&h, to);
    super::trace(m, || format!("connect {to} -> {started:?}"));
    match started {
        Err(e) => fail(m, e),
        Ok(false) => m.ret_i32(0),
        Ok(true) if nonblocking => fail(m, EINPROGRESS),
        Ok(true) => {
            if let Some(x) = host_mut(m, fd) {
                x.waiting_connect = true;
            }
            connect(m, fd, addr, len);
        }
    }
}

pub fn bind(m: &mut Machine, fd: i32, addr: GuestPtr, len: u32) {
    let Some(h) = host(m, fd) else {
        fail(m, ENOTSOCK);
        return;
    };
    let bytes = if addr != 0 { m.mem().bytes(addr, len).to_vec() } else { Vec::new() };
    let Some(a) = decode_addr(&bytes) else {
        fail(m, EINVAL);
        return;
    };
    match bind_host(&h, a) {
        Ok(()) => m.ret_i32(0),
        Err(e) => fail(m, e),
    }
}

pub fn bind_host(h: &HostSock, a: SocketAddr) -> Result<(), i32> {
    let Ok(mut slot) = h.slot.lock() else {
        return Err(EBADF);
    };
    let r = match slot.sock_ref() {
        Some(s) => {
            if a.port() != 0 {
                let _ = s.set_reuse_address(true);
            }
            s.bind(&SockAddr::from(a)).and_then(|_| s.local_addr())
        }
        None => Err(io::Error::from(ErrorKind::InvalidInput)),
    };
    match r {
        Ok(local) => {
            slot.local = std_addr(&local);
            Ok(())
        }
        Err(e) => Err(errno_of(&e)),
    }
}

pub fn listen(m: &mut Machine, fd: i32, backlog: i32) {
    let Some(h) = host(m, fd) else {
        fail(m, ENOTSOCK);
        return;
    };
    match listen_host(&h, backlog) {
        Ok(()) => m.ret_i32(0),
        Err(e) => fail(m, e),
    }
}

pub fn listen_host(h: &HostSock, backlog: i32) -> Result<(), i32> {
    let Ok(mut slot) = h.slot.lock() else {
        return Err(EBADF);
    };
    let r = match std::mem::replace(&mut slot.conn, Conn::Closed) {
        Conn::Raw(s) => {
            let r = s.listen(backlog.max(1));
            match r {
                Ok(()) => {
                    slot.local = s.local_addr().ok().and_then(|a| std_addr(&a));
                    slot.conn = Conn::Listener(TcpListener::from(s));
                    Ok(())
                }
                Err(e) => {
                    slot.conn = Conn::Raw(s);
                    Err(errno_of(&e))
                }
            }
        }
        Conn::Listener(l) => {
            slot.conn = Conn::Listener(l);
            Ok(())
        }
        other => {
            slot.conn = other;
            Err(EOPNOTSUPP)
        }
    };
    drop(slot);
    r
}

pub fn accept(m: &mut Machine, fd: i32, addr: GuestPtr, len_ptr: GuestPtr) {
    let Some(h) = host(m, fd) else {
        fail(m, ENOTSOCK);
        return;
    };
    let nonblocking = guest_nonblocking(m, fd);
    loop {
        let got = h.slot.lock().map(|mut s| {
            if !matches!(s.conn, Conn::Listener(_)) {
                return Err(EINVAL);
            }
            s.readable();
            Ok(s.accepted.pop_front())
        });
        match got {
            Ok(Ok(Some((stream, peer)))) => {
                let nfd = adopt_stream(m, h.domain, stream, peer);
                write_addr(m, addr, len_ptr, &peer);
                m.ret_i32(nfd);
                return;
            }
            Ok(Ok(None)) => {}
            Ok(Err(e)) => {
                fail(m, e);
                return;
            }
            Err(_) => {
                fail(m, EBADF);
                return;
            }
        }
        if nonblocking {
            fail(m, EAGAIN);
            return;
        }
        let slot = h.slot.clone();
        match super::wait(m, "accept()", None, move |_| slot.lock().map(|mut s| s.readable()).unwrap_or(true)) {
            Wait::Blocked => return,
            Wait::Ready | Wait::TimedOut => {}
        }
    }
}

pub fn adopt_stream(m: &mut Machine, domain: i32, stream: TcpStream, peer: SocketAddr) -> i32 {
    let _ = stream.set_nonblocking(true);
    let local = stream.local_addr().ok();
    let slot = Slot { conn: Conn::Tcp(stream), error: 0, accepted: VecDeque::new(), peer: Some(peer), local, read_shut: false };
    let hs = HostSock { slot: Arc::new(Mutex::new(slot)), domain, stream: true, waiting_connect: false, rcv_timeout: None, snd_timeout: None };
    let st = crate::libc::posix::SocketState { domain, kind: SOCK_STREAM, options: Vec::new(), nonblocking: false, port: 0, queue: VecDeque::new(), host: Some(hs) };
    crate::libc::posix::alloc_fd(m, Fd::Socket(st))
}

pub fn take_accepted(h: &HostSock) -> Option<(TcpStream, SocketAddr)> {
    let mut s = h.slot.lock().ok()?;
    s.readable();
    s.accepted.pop_front()
}

pub fn try_send(h: &HostSock, data: &[u8], to: Option<SocketAddr>) -> Result<usize, i32> {
    let mut s = h.slot.lock().map_err(|_| EBADF)?;
    if s.error != 0 && !matches!(s.conn, Conn::Tcp(_) | Conn::Udp(_)) {
        return Err(std::mem::take(&mut s.error));
    }
    send_now(&s, data, to).map_err(|e| errno_of(&e))
}

pub fn try_recv(h: &HostSock, cap: usize) -> Result<Received, i32> {
    let mut s = h.slot.lock().map_err(|_| EBADF)?;
    recv_now(&mut s, cap, false)
}

pub fn addresses(h: &HostSock) -> (Option<SocketAddr>, Option<SocketAddr>) {
    match h.slot.lock() {
        Ok(s) => {
            let local = s.sock_ref().and_then(|r| r.local_addr().ok()).and_then(|a| std_addr(&a)).or(s.local);
            let peer = if matches!(s.conn, Conn::Tcp(_) | Conn::Udp(_)) { s.peer } else { None };
            (local, peer)
        }
        Err(_) => (None, None),
    }
}

pub fn finish_connect(h: &HostSock) -> Option<i32> {
    let mut s = h.slot.lock().ok()?;
    if s.connecting() {
        return None;
    }
    Some(std::mem::take(&mut s.error))
}

pub fn is_stream_listener(h: &HostSock) -> bool {
    h.slot.lock().is_ok_and(|s| matches!(s.conn, Conn::Listener(_)))
}

fn send_now(slot: &Slot, data: &[u8], to: Option<SocketAddr>) -> io::Result<usize> {
    match (&slot.conn, to) {
        (Conn::Tcp(t), _) => {
            let mut w: &TcpStream = t;
            w.write(data)
        }
        (Conn::Udp(u), Some(a)) => u.send_to(data, a),
        (Conn::Udp(u), None) => u.send(data),
        (Conn::Failed, _) => Err(io::Error::from(ErrorKind::NotConnected)),
        (Conn::Closed, _) => Err(io::Error::from(ErrorKind::BrokenPipe)),
        _ => Err(io::Error::from(ErrorKind::NotConnected)),
    }
}

pub fn send(m: &mut Machine, fd: i32, data: &[u8], flags: i32, to: Option<SocketAddr>) {
    match send_result(m, fd, data, flags, to) {
        Some(Ok(n)) => m.ret_i32(n as i32),
        Some(Err(e)) => fail(m, e),
        None => {}
    }
}

pub fn send_result(m: &mut Machine, fd: i32, data: &[u8], flags: i32, to: Option<SocketAddr>) -> Option<Result<usize, i32>> {
    let Some(h) = host(m, fd) else {
        return Some(Err(ENOTSOCK));
    };
    let nonblocking = guest_nonblocking(m, fd) || flags & MSG_DONTWAIT != 0;
    loop {
        let r = match h.slot.lock() {
            Ok(mut s) => {
                if s.error != 0 && !matches!(s.conn, Conn::Tcp(_) | Conn::Udp(_)) {
                    Err(std::mem::take(&mut s.error))
                } else if matches!(s.conn, Conn::Udp(_)) && to.is_none() && s.peer.is_none() {
                    Err(EDESTADDRREQ)
                } else {
                    send_now(&s, data, to).map_err(|e| errno_of(&e))
                }
            }
            Err(_) => Err(EBADF),
        };
        match r {
            Ok(n) => return Some(Ok(n)),
            Err(EAGAIN) if !nonblocking => {
                if !super::retry_later(m, "send()") {
                    return None;
                }
            }
            Err(e) => return Some(Err(e)),
        }
    }
}

pub struct Received {
    pub data: Vec<u8>,
    pub from: Option<SocketAddr>,
    pub truncated: bool,
}

fn recv_now(slot: &mut Slot, cap: usize, peek: bool) -> Result<Received, i32> {
    if slot.read_shut {
        return Ok(Received { data: Vec::new(), from: None, truncated: false });
    }
    let mut buf = vec![0u8; cap.max(1)];
    let r = match &slot.conn {
        Conn::Tcp(t) => {
            let res = if peek {
                t.peek(&mut buf)
            } else {
                let mut r: &TcpStream = t;
                r.read(&mut buf)
            };
            res.map(|n| (n, slot.peer, false))
        }
        Conn::Udp(u) => {
            let res = if peek { u.peek_from(&mut buf) } else { u.recv_from(&mut buf) };
            match res {
                Ok((n, a)) => Ok((n, Some(a), false)),
                Err(e) if e.raw_os_error() == Some(10040) => Ok((cap, None, true)),
                Err(e) => Err(e),
            }
        }
        Conn::Failed => {
            let e = std::mem::take(&mut slot.error);
            return Err(if e == 0 { ENOTCONN } else { e });
        }
        Conn::Closed => return Ok(Received { data: Vec::new(), from: None, truncated: false }),
        _ => return Err(ENOTCONN),
    };
    match r {
        Ok((n, from, truncated)) => {
            buf.truncate(n.min(cap));
            Ok(Received { data: buf, from, truncated })
        }
        Err(e) => Err(errno_of(&e)),
    }
}

pub fn recv(m: &mut Machine, fd: i32, cap: u32, flags: i32) -> Option<Result<Received, i32>> {
    let Some(h) = host(m, fd) else {
        return Some(Err(ENOTSOCK));
    };
    let nonblocking = guest_nonblocking(m, fd) || flags & MSG_DONTWAIT != 0;
    let peek = flags & MSG_PEEK != 0;
    let _ = flags & MSG_WAITALL;
    loop {
        let r = match h.slot.lock() {
            Ok(mut s) => recv_now(&mut s, cap as usize, peek),
            Err(_) => Err(EBADF),
        };
        match r {
            Err(EAGAIN) if !nonblocking => {
                let slot = h.slot.clone();
                match super::wait(m, "recv()", h.rcv_timeout, move |_| slot.lock().map(|mut s| s.readable()).unwrap_or(true)) {
                    Wait::Blocked => return None,
                    Wait::TimedOut => return Some(Err(EAGAIN)),
                    Wait::Ready => {}
                }
            }
            other => return Some(other),
        }
    }
}

pub fn deliver_recv(m: &mut Machine, buf: GuestPtr, from: GuestPtr, fromlen: GuestPtr, r: Result<Received, i32>) {
    match r {
        Ok(got) => {
            if !got.data.is_empty() {
                m.mem_mut().write_bytes(buf, &got.data);
            }
            if let Some(a) = got.from {
                write_addr(m, from, fromlen, &a);
            } else if fromlen != 0 {
                m.mem_mut().write_u32(fromlen, 0);
            }
            m.ret_i32(got.data.len() as i32);
        }
        Err(e) => fail(m, e),
    }
}

pub fn recvmsg(m: &mut Machine, fd: i32, msg: GuestPtr, flags: i32) {
    let iov = m.mem().read_u32(msg + 8);
    let n = m.mem().read_u32(msg + 12);
    let cap: u32 = (0..n).map(|i| m.mem().read_u32(iov + i * 8 + 4)).sum();
    let Some(r) = recv(m, fd, cap, flags) else { return };
    match r {
        Ok(got) => {
            let mut off = 0usize;
            for i in 0..n {
                let base = m.mem().read_u32(iov + i * 8);
                let len = m.mem().read_u32(iov + i * 8 + 4) as usize;
                let take = len.min(got.data.len() - off);
                if take > 0 {
                    m.mem_mut().write_bytes(base, &got.data[off..off + take]);
                }
                off += take;
            }
            let name = m.mem().read_u32(msg);
            match got.from {
                Some(a) if name != 0 => write_addr(m, name, msg + 4, &a),
                _ => m.mem_mut().write_u32(msg + 4, 0),
            }
            m.mem_mut().write_u32(msg + 20, 0);
            m.mem_mut().write_u32(msg + 24, if got.truncated { 0x10 } else { 0 });
            m.ret_i32(off as i32);
        }
        Err(e) => fail(m, e),
    }
}

pub fn shutdown(m: &mut Machine, fd: i32, how: i32) {
    let Some(h) = host(m, fd) else {
        fail(m, ENOTSOCK);
        return;
    };
    let r = match h.slot.lock() {
        Ok(mut s) => {
            let how_h = match how {
                0 => Shutdown::Read,
                1 => Shutdown::Write,
                _ => Shutdown::Both,
            };
            if how != 1 {
                s.read_shut = true;
            }
            match &s.conn {
                Conn::Tcp(t) => t.shutdown(how_h).map_err(|e| errno_of(&e)),
                Conn::Udp(_) => Ok(()),
                _ => Err(ENOTCONN),
            }
        }
        Err(_) => Err(EBADF),
    };
    match r {
        Ok(()) => m.ret_i32(0),
        Err(e) => fail(m, e),
    }
}

pub fn close(h: &HostSock) {
    if let Ok(mut s) = h.slot.lock() {
        s.conn = Conn::Closed;
        s.accepted.clear();
    }
}

pub fn peer_name(m: &mut Machine, fd: i32, addr: GuestPtr, len_ptr: GuestPtr) {
    let Some(h) = host(m, fd) else {
        fail(m, ENOTSOCK);
        return;
    };
    let peer = h.slot.lock().ok().and_then(|s| if matches!(s.conn, Conn::Tcp(_) | Conn::Udp(_)) { s.peer } else { None });
    match peer {
        Some(a) => {
            write_addr(m, addr, len_ptr, &a);
            m.ret_i32(0);
        }
        None => fail(m, ENOTCONN),
    }
}

pub fn local_name(m: &mut Machine, fd: i32, addr: GuestPtr, len_ptr: GuestPtr) {
    let Some(h) = host(m, fd) else {
        fail(m, ENOTSOCK);
        return;
    };
    let local = h.slot.lock().ok().and_then(|s| s.sock_ref().and_then(|r| r.local_addr().ok()).and_then(|a| std_addr(&a)).or(s.local));
    let a = local.unwrap_or(if h.domain == AF_INET6 { SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)) } else { SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)) });
    write_addr(m, addr, len_ptr, &a);
    m.ret_i32(0);
}

fn timeval(data: &[u8]) -> Option<Duration> {
    if data.len() < 8 {
        return None;
    }
    let s = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as u64;
    let us = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as u64;
    let d = Duration::from_micros(s * 1_000_000 + us);
    if d.is_zero() {
        None
    } else {
        Some(d)
    }
}

fn int_of(data: &[u8]) -> i32 {
    if data.len() >= 4 {
        i32::from_le_bytes([data[0], data[1], data[2], data[3]])
    } else {
        data.first().copied().unwrap_or(0) as i32
    }
}

pub fn set_option(m: &mut Machine, fd: i32, level: i32, name: i32, data: &[u8]) -> Result<(), i32> {
    let Some(h) = host_mut(m, fd) else { return Err(ENOTSOCK) };
    match (level, name) {
        (0xffff, 0x1005) => {
            h.snd_timeout = timeval(data);
            return Ok(());
        }
        (0xffff, 0x1006) => {
            h.rcv_timeout = timeval(data);
            return Ok(());
        }
        _ => {}
    }
    let slot = h.slot.clone();
    let Ok(s) = slot.lock() else { return Err(EBADF) };
    let Some(r) = s.sock_ref() else { return Ok(()) };
    let v = int_of(data);
    let res = match (level, name) {
        (0xffff, 0x4) => r.set_reuse_address(v != 0),
        (0xffff, 0x8) => r.set_keepalive(v != 0),
        (0xffff, 0x20) => r.set_broadcast(v != 0),
        (0xffff, 0x80) | (0xffff, 0x1080) => {
            let on = int_of(data) != 0;
            let secs = if data.len() >= 8 { int_of(&data[4..]) } else { 0 };
            r.set_linger(if on { Some(Duration::from_secs(secs.max(0) as u64)) } else { None })
        }
        (0xffff, 0x100) => r.set_out_of_band_inline(v != 0),
        (0xffff, 0x1001) => r.set_send_buffer_size(v.max(1) as usize),
        (0xffff, 0x1002) => r.set_recv_buffer_size(v.max(1) as usize),
        (6, 0x1) => r.set_tcp_nodelay(v != 0),
        (0, 4) => r.set_ttl_v4(v.max(1) as u32),
        (0, 3) => r.set_tos_v4(v as u32),
        (0, 10) => r.set_multicast_ttl_v4(v.max(0) as u32),
        (0, 11) => r.set_multicast_loop_v4(v != 0),
        (0, 12) | (0, 13) if data.len() >= 8 => {
            let group = Ipv4Addr::new(data[0], data[1], data[2], data[3]);
            let iface = Ipv4Addr::new(data[4], data[5], data[6], data[7]);
            if name == 12 {
                r.join_multicast_v4(&group, &iface)
            } else {
                r.leave_multicast_v4(&group, &iface)
            }
        }
        (41, 27) => r.set_only_v6(v != 0),
        _ => Ok(()),
    };
    res.map_err(|e| errno_of(&e))
}

pub fn get_option(m: &mut Machine, fd: i32, level: i32, name: i32) -> Option<Result<Vec<u8>, i32>> {
    let h = host(m, fd)?;
    let int = |v: i32| v.to_le_bytes().to_vec();
    let mut s = match h.slot.lock() {
        Ok(s) => s,
        Err(_) => return Some(Err(EBADF)),
    };
    let r = s.sock_ref();
    let out = match (level, name) {
        (0xffff, 0x1007) => {
            drop(r);
            let e = std::mem::take(&mut s.error);
            let e = if e == 0 { s.sock_ref().and_then(|r| r.take_error().ok().flatten()).map(|e| errno_of(&e)).unwrap_or(0) } else { e };
            int(e)
        }
        (0xffff, 0x1008) => int(if h.stream { SOCK_STREAM } else { SOCK_DGRAM }),
        (0xffff, 0x1020) => {
            drop(r);
            int(s.available() as i32)
        }
        (0xffff, 0x1001) => int(r.and_then(|r| r.send_buffer_size().ok()).unwrap_or(131072) as i32),
        (0xffff, 0x1002) => int(r.and_then(|r| r.recv_buffer_size().ok()).unwrap_or(131072) as i32),
        (0xffff, 0x8) => int(r.and_then(|r| r.keepalive().ok()).unwrap_or(false) as i32),
        (0xffff, 0x4) => int(r.and_then(|r| r.reuse_address().ok()).unwrap_or(false) as i32),
        (0xffff, 0x20) => int(r.and_then(|r| r.broadcast().ok()).unwrap_or(false) as i32),
        (6, 0x1) => int(r.and_then(|r| r.tcp_nodelay().ok()).unwrap_or(false) as i32),
        (0, 4) => int(r.and_then(|r| r.ttl_v4().ok()).unwrap_or(64) as i32),
        (0xffff, 0x1005) | (0xffff, 0x1006) => {
            let d = if name == 0x1005 { h.snd_timeout } else { h.rcv_timeout }.unwrap_or_default();
            let mut v = (d.as_secs() as u32).to_le_bytes().to_vec();
            v.extend_from_slice(&d.subsec_micros().to_le_bytes());
            v
        }
        _ => return None,
    };
    Some(Ok(out))
}

pub fn readiness(m: &Machine, fd: i32) -> Option<(bool, bool)> {
    let h = host(m, fd)?;
    let mut s = h.slot.lock().ok()?;
    Some((s.readable(), s.writable()))
}

pub fn bytes_available(m: &Machine, fd: i32) -> Option<u32> {
    let h = host(m, fd)?;
    let s = h.slot.lock().ok()?;
    Some(s.available() as u32)
}

impl serde::Serialize for Conn {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bool(matches!(self, Conn::Failed))
    }
}

impl<'de> serde::Deserialize<'de> for Conn {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(if <bool as serde::Deserialize>::deserialize(d)? { Conn::Failed } else { Conn::Closed })
    }
}
