use crate::objc::msg;
use crate::foundation::string::get_or_constant;
use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::alloc_object;
use crate::objc::free_object;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfrunloop::SourceData;
use super::cfstream::bridge;
use super::cfnumber::cell;
use super::cfstream::ns_stream_close;
use super::cfstream::ns_stream_delegate;
use super::cfstream::ns_stream_error;
use super::cfstream::ns_stream_open;
use super::cfstream::ns_stream_property;
use super::cfstream::ns_stream_schedule;
use super::cfstream::ns_stream_set_delegate;
use super::cfstream::ns_stream_set_property;
use super::cfstream::ns_stream_status;
use super::cfstream::ns_stream_unschedule;
use super::cfstream::stream_dealloc;
use super::cfstream::stream_has_bytes;
use super::cfbase::int_cell;
use super::cfbase::string_cell;

const SOCK_READ: u32 = 1;

const SOCK_ACCEPT: u32 = 2;

const SOCK_DATA: u32 = 3;

const SOCK_CONNECT: u32 = 4;

const SOCK_CLOSE_ON_INVALIDATE: u32 = 128;

macro_rules! const_str {
    ($f:ident, $sym:expr, $val:expr) => {
        fn $f(m: &mut Machine) -> GuestPtr {
            let s = get_or_constant(m, $val);
            cell(m, $sym, s)
        }
    };
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CfSocket {
    pub(crate) fd: i32,
    pub(crate) valid: bool,
    pub(crate) callout: GuestPtr,
    pub(crate) types: u32,
    pub(crate) enabled: u32,
    pub(crate) info: GuestPtr,
    pub(crate) release: GuestPtr,
    pub(crate) flags: u32,
    pub(crate) source: Id,
    pub(crate) connect_error: Option<i32>,
    #[serde(default)]
    pub(crate) connecting: bool,
    #[serde(default)]
    pub(crate) waiting: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ReadStream {
    pub request: Id,
    pub status: u32,
    pub client: Option<(u32, GuestPtr, GuestPtr, GuestPtr)>,
    pub scheduled: bool,
    pub error: Id,
    pub(crate) pending_error: bool,
    pub props: Vec<(Id, Id)>,
    #[serde(default)]
    pub delegate: Id,
    #[serde(default)]
    pub tid: u32,
    #[serde(default)]
    pub net: Option<super::cfstream::NetStream>,
}

impl ReadStream {
    pub(crate) fn new(request: Id, net: Option<super::cfstream::NetStream>) -> ReadStream {
        ReadStream { request, status: 0, client: None, scheduled: false, error: NIL, pending_error: false, props: Vec::new(), delegate: NIL, tid: 0, net }
    }
}

fn socket_new(m: &mut Machine, fd: i32, types: u32, callout: GuestPtr, ctx: GuestPtr) -> Id {
    let (mut info, retain, release) = if ctx != 0 { (m.mem().read_u32(ctx + 4), m.mem().read_u32(ctx + 8), m.mem().read_u32(ctx + 12)) } else { (0, 0, 0) };
    if retain != 0 && info != 0 {
        info = m.call_guest(retain, &[info]).0;
    }
    let cls = objc::class_named(m, "__CFSocket");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CfSocket { fd, valid: true, callout, types, enabled: types, info, release, flags: SOCK_READ | SOCK_ACCEPT | SOCK_DATA | SOCK_CLOSE_ON_INVALIDATE, source: NIL, connect_error: None, connecting: false, waiting: false });
    m.fw.cf3.sockets.push(o);
    o
}

fn socket_create(m: &mut Machine) {
    let (_alloc, family, kind, proto, types, callout, ctx): (GuestPtr, i32, i32, i32, u32, GuestPtr, GuestPtr) = m.args();
    let proto = proto.max(0);
    let family = if family <= 0 { 2 } else { family };
    let kind = if kind <= 0 { 1 } else { kind };
    if family != 2 && family != 30 && family != 1 {
        m.ret_u32(0);
        return;
    }
    let host = if crate::net::enabled(m) && family != 1 {
        match crate::net::sock::create(family, kind, proto) {
            Ok(h) => Some(h),
            Err(_) => {
                m.ret_u32(0);
                return;
            }
        }
    } else {
        None
    };
    let fd = crate::libc::posix::alloc_fd(
        m,
        crate::libc::posix::Fd::Socket(crate::libc::posix::SocketState { domain: family, kind, options: Vec::new(), nonblocking: false, port: 0, queue: std::collections::VecDeque::new(), host }),
    );
    let o = socket_new(m, fd, types, callout, ctx);
    m.ret_u32(o);
}

fn socket_create_with_native(m: &mut Machine) {
    let (_alloc, fd, types, callout, ctx): (GuestPtr, i32, u32, GuestPtr, GuestPtr) = m.args();
    let existing = m.fw.cf3.sockets.iter().copied().find(|s| m.objc.host::<CfSocket>(*s).is_some_and(|d| d.fd == fd && d.valid));
    if let Some(s) = existing {
        let r = objc::retain(m, s);
        m.ret_u32(r);
        return;
    }
    let o = socket_new(m, fd, types, callout, ctx);
    m.ret_u32(o);
}

pub(crate) fn sock(m: &mut Machine, s: Id) -> &mut CfSocket {
    if m.objc.host::<CfSocket>(s).is_none() {
        m.crash(&format!("CFSocket function called on an invalid socket {s:#x}"));
    }
    m.objc.host_mut::<CfSocket>(s).expect("socket")
}

fn socket_get_native(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let d = sock(m, s);
    let r = if d.valid { d.fd } else { -1 };
    m.ret_i32(r);
}

fn socket_is_valid(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = sock(m, s).valid;
    m.ret_bool(r);
}

fn socket_set_flags(m: &mut Machine) {
    let (s, flags): (Id, u32) = m.args();
    sock(m, s).flags = flags;
}

fn socket_get_flags(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = sock(m, s).flags;
    m.ret_u32(r);
}

fn socket_enable(m: &mut Machine) {
    let (s, types): (Id, u32) = m.args();
    let d = sock(m, s);
    d.enabled |= types & d.types;
}

fn socket_disable(m: &mut Machine) {
    let (s, types): (Id, u32) = m.args();
    sock(m, s).enabled &= !types;
}

fn socket_invalidate(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let (was, fd, flags, info, release, source) = {
        let d = sock(m, s);
        let was = std::mem::replace(&mut d.valid, false);
        (was, d.fd, d.flags, std::mem::replace(&mut d.info, 0), d.release, d.source)
    };
    if !was {
        return;
    }
    if flags & SOCK_CLOSE_ON_INVALIDATE != 0 {
        m.fw.libc.fds.remove(&fd);
    }
    if source != NIL {
        if let Some(src) = m.objc.host_mut::<SourceData>(source) {
            src.valid = false;
            src.scheduled.clear();
        }
        if m.fw.cf3.sources.contains(&source) {
            m.fw.cf3.sources.retain(|x| *x != source);
            objc::release(m, source);
        }
    }
    m.fw.cf3.sockets.retain(|x| *x != s);
    if release != 0 && info != 0 {
        m.call_guest(release, &[info]);
    }
}

fn socket_set_address(m: &mut Machine) {
    let (s, address): (Id, Id) = m.args();
    let fd = sock(m, s).fd;
    if address == NIL {
        m.ret_i32(-1);
        return;
    }
    let bytes = crate::foundation::data::bytes_of(m, address);
    if let Some(h) = crate::net::sock::host(m, fd) {
        let r = match crate::net::sock::decode_addr(&bytes) {
            Some(a) => crate::net::sock::bind_host(&h, host_target(&h, a)).and_then(|_| if h.stream { crate::net::sock::listen_host(&h, 256) } else { Ok(()) }),
            None => Err(22),
        };
        m.ret_i32(if r.is_ok() { 0 } else { -1 });
        return;
    }
    let ok = if crate::libc::loopback::is_udp4_fd(m, fd) {
        crate::libc::loopback::bind(m, fd, bytes).is_ok()
    } else {
        match m.fw.libc.fds.get_mut(&fd) {
            Some(crate::libc::posix::Fd::Socket(st)) => {
                st.options.push((-1, -1, bytes));
                true
            }
            _ => false,
        }
    };
    m.ret_i32(if ok { 0 } else { -1 });
}

fn host_target(h: &crate::net::sock::HostSock, a: std::net::SocketAddr) -> std::net::SocketAddr {
    match (h.domain, a) {
        (crate::net::sock::AF_INET6, std::net::SocketAddr::V4(v)) => std::net::SocketAddr::V6(std::net::SocketAddrV6::new(v.ip().to_ipv6_mapped(), v.port(), 0, 0)),
        (_, a) => a,
    }
}

fn socket_copy_address(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let fd = sock(m, s).fd;
    if let Some(h) = crate::net::sock::host(m, fd) {
        let r = match crate::net::sock::addresses(&h).0 {
            Some(a) => crate::foundation::data::new_data(m, &crate::net::sock::encode_addr(&a)),
            None => NIL,
        };
        m.ret_u32(r);
        return;
    }
    let bytes = match m.fw.libc.fds.get(&fd) {
        Some(crate::libc::posix::Fd::Socket(st)) => {
            if crate::libc::loopback::is_udp4(st) {
                let mut v = vec![0u8; 16];
                v[0] = 16;
                v[1] = 2;
                v[2..4].copy_from_slice(&st.port.to_be_bytes());
                Some(v)
            } else {
                Some(st.options.iter().rev().find(|o| o.0 == -1 && o.1 == -1).map(|o| o.2.clone()).unwrap_or_else(|| {
                    let mut v = vec![0u8; 16];
                    v[0] = 16;
                    v[1] = st.domain as u8;
                    v
                }))
            }
        }
        _ => None,
    };
    let r = match bytes {
        Some(b) => crate::foundation::data::new_data(m, &b),
        None => NIL,
    };
    m.ret_u32(r);
}

fn socket_copy_peer_address(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let fd = sock(m, s).fd;
    let peer = crate::net::sock::host(m, fd).and_then(|h| crate::net::sock::addresses(&h).1);
    let r = match peer {
        Some(a) => crate::foundation::data::new_data(m, &crate::net::sock::encode_addr(&a)),
        None => NIL,
    };
    m.ret_u32(r);
}

fn socket_connect_host(m: &mut Machine, s: Id, h: crate::net::sock::HostSock, address: Id, timeout: f64) {
    let saved = crate::net::save_args(m);
    let (types, waiting) = {
        let d = sock(m, s);
        (d.types, d.waiting)
    };
    if !waiting {
        let bytes = crate::foundation::data::bytes_of(m, address);
        let Some(to) = crate::net::sock::decode_addr(&bytes) else {
            m.ret_i32(-1);
            return;
        };
        match crate::net::sock::start_connect(&h, host_target(&h, to)) {
            Err(_) => {
                m.ret_i32(-1);
                return;
            }
            Ok(false) => {
                if timeout < 0.0 && types & SOCK_CONNECT != 0 {
                    sock(m, s).connecting = true;
                }
                m.ret_i32(0);
                return;
            }
            Ok(true) => {
                if timeout < 0.0 {
                    sock(m, s).connecting = true;
                    m.ret_i32(0);
                    return;
                }
                sock(m, s).waiting = true;
            }
        }
    }
    let limit = if timeout > 0.0 { Some(std::time::Duration::from_secs_f64(timeout.min(3600.0))) } else { None };
    let slot = h.slot.clone();
    match crate::net::wait(m, "CFSocketConnectToAddress", limit, move |_| slot.lock().map(|x| !x.connecting()).unwrap_or(true)) {
        crate::net::Wait::Blocked => crate::net::restore_args(m, &saved),
        crate::net::Wait::TimedOut => {
            sock(m, s).waiting = false;
            m.ret_i32(-2);
        }
        crate::net::Wait::Ready => {
            sock(m, s).waiting = false;
            let err = crate::net::sock::finish_connect(&h).unwrap_or(0);
            m.ret_i32(if err == 0 { 0 } else { -1 });
        }
    }
}

fn socket_connect(m: &mut Machine) {
    let (s, address, timeout): (Id, Id, f64) = m.args();
    if address == NIL {
        m.ret_i32(-1);
        return;
    }
    let fd = sock(m, s).fd;
    if let Some(h) = crate::net::sock::host(m, fd) {
        if !sock(m, s).valid {
            m.ret_i32(-1);
            return;
        }
        socket_connect_host(m, s, h, address, timeout);
        return;
    }
    let d = sock(m, s);
    if !d.valid {
        m.ret_i32(-1);
        return;
    }
    if timeout < 0.0 {
        if d.types & SOCK_CONNECT != 0 {
            d.connect_error = Some(crate::libc::loopback::ENETUNREACH);
        }
        m.ret_i32(0);
        return;
    }
    m.ret_i32(-1);
}

fn socket_create_source(m: &mut Machine) {
    let (_alloc, s, _order): (GuestPtr, Id, i32) = m.args();
    let existing = sock(m, s).source;
    if existing != NIL {
        let r = objc::retain(m, existing);
        m.ret_u32(r);
        return;
    }
    let cls = objc::class_named(m, "__CFRunLoopSource");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, SourceData { info: 0, perform: 0, schedule: 0, cancel: 0, release: 0, signaled: false, valid: true, scheduled: Vec::new() });
    objc::retain(m, o);
    sock(m, s).source = o;
    m.ret_u32(o);
}

fn socket_send_data(m: &mut Machine) {
    let (s, address, data, timeout): (Id, Id, Id, f64) = m.args();
    let fd = sock(m, s).fd;
    if !sock(m, s).valid || data == NIL {
        m.ret_i32(-1);
        return;
    }
    let bytes = crate::foundation::data::bytes_of(m, data);
    let to = if address == NIL { None } else { Some(crate::foundation::data::bytes_of(m, address)) };
    if let Some(h) = crate::net::sock::host(m, fd) {
        let dest = match &to {
            Some(b) => match crate::net::sock::decode_addr(b) {
                Some(a) => Some(host_target(&h, a)),
                None => {
                    m.ret_i32(-1);
                    return;
                }
            },
            None => None,
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs_f64(if timeout > 0.0 { timeout.min(3600.0) } else { 0.0 });
        let mut off = 0;
        while off < bytes.len() {
            match crate::net::sock::try_send(&h, &bytes[off..], dest) {
                Ok(n) => off += n,
                Err(35) => {
                    if std::time::Instant::now() >= deadline {
                        m.ret_i32(-2);
                        return;
                    }
                    if !crate::thread::is_main(m) {
                        m.crash("CFSocketSendData waiting for socket buffer space on a secondary thread is not implemented yet");
                    }
                    crate::foundation::runloop::wait_host_real(m, std::time::Duration::from_millis(2));
                }
                Err(_) => {
                    m.ret_i32(-1);
                    return;
                }
            }
        }
        m.ret_i32(0);
        return;
    }
    if crate::libc::loopback::is_udp4_fd(m, fd) {
        let Some(addr) = to else {
            m.ret_i32(-1);
            return;
        };
        let p = m.heap.alloc(addr.len().max(1) as u32);
        m.mem_mut().write_bytes(p, &addr);
        let r = crate::libc::loopback::sendto(m, fd, bytes, p, addr.len() as u32);
        m.heap.free(p);
        m.ret_i32(if r.is_ok() { 0 } else { -1 });
        return;
    }
    m.ret_i32(-1);
}

fn socket_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let valid = m.objc.host::<CfSocket>(this).is_some_and(|d| d.valid);
    if valid {
        m.cpu.set_reg(0, this);
        socket_invalidate(m);
    }
    let source = m.objc.host::<CfSocket>(this).map(|d| d.source).unwrap_or(NIL);
    m.fw.cf3.sockets.retain(|x| *x != this);
    if source != NIL {
        objc::release(m, source);
    }
    free_object(m, this);
}

pub(crate) fn stream(m: &mut Machine, s: Id) -> Option<&mut ReadStream> {
    m.objc.host_mut::<ReadStream>(s)
}

pub(crate) fn new_socket_stream(m: &mut Machine, class: &str, net: Option<super::cfstream::NetStream>) -> Id {
    let cls = objc::class_named(m, class);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ReadStream::new(NIL, net));
    o
}

pub(crate) fn socket_pair(m: &mut Machine, read: GuestPtr, write: GuestPtr, target: Option<(crate::net::link::Target, Option<(i32, crate::net::sock::HostSock)>)>) -> (Id, Id) {
    let (link, fd) = match target {
        Some((t, fd)) => (Some(crate::net::link::Link::new(t)), fd),
        None => (None, None),
    };
    let mut out = (NIL, NIL);
    if read != 0 {
        let net = link.clone().map(|l| super::cfstream::socket_stream(l, false, fd.clone()));
        out.0 = new_socket_stream(m, "__CFSocketReadStream", net);
        m.mem_mut().write_u32(read, out.0);
    }
    if write != 0 {
        let net = link.map(|l| super::cfstream::socket_stream(l, true, fd));
        out.1 = new_socket_stream(m, "__CFSocketWriteStream", net);
        m.mem_mut().write_u32(write, out.1);
    }
    out
}

pub(crate) fn pair_target(m: &Machine, name: String, port: u32) -> Option<(crate::net::link::Target, Option<(i32, crate::net::sock::HostSock)>)> {
    if crate::net::enabled(m) {
        Some((crate::net::link::Target::Host(name, port as u16), None))
    } else {
        None
    }
}

fn stream_pair_to_cfhost(m: &mut Machine) {
    let (_alloc, host, port, read, write): (GuestPtr, Id, i32, GuestPtr, GuestPtr) = m.args();
    let target = if crate::net::enabled(m) {
        let Some(name) = super::cfhost::host_name(m, host) else {
            m.crash(&format!("CFStreamCreatePairWithSocketToCFHost with {host:#x}, which is not a CFHost created by CFHostCreateWithName"));
        };
        pair_target(m, name, port as u32)
    } else {
        None
    };
    socket_pair(m, read, write, target);
}

fn stream_pair_to_host(m: &mut Machine) {
    let (_alloc, host, port, read, write): (GuestPtr, Id, u32, GuestPtr, GuestPtr) = m.args();
    let name = if host == NIL { String::new() } else { to_rust(m, host) };
    let target = pair_target(m, name, port);
    socket_pair(m, read, write, target);
}

fn stream_pair_with_socket(m: &mut Machine) {
    let (_alloc, fd, read, write): (GuestPtr, i32, GuestPtr, GuestPtr) = m.args();
    let target = if crate::net::enabled(m) {
        match crate::net::sock::host(m, fd) {
            Some(h) if h.stream => Some((crate::net::link::Target::Sock(h.clone()), Some((fd, h)))),
            _ => m.crash(&format!("CFStreamCreatePairWithSocket on descriptor {fd}, which is not a TCP network socket, is not implemented yet")),
        }
    } else {
        None
    };
    socket_pair(m, read, write, target);
}

fn write_stream_can_accept(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        let r = super::cfstream::can_accept(m, s);
        m.ret_bool(r);
        return;
    }
    m.ret_u32(0);
}

fn write_stream_write(m: &mut Machine) {
    let saved = crate::net::save_args(m);
    let (s, buf, len): (Id, GuestPtr, i32) = m.args();
    if super::cfstream::is_net(m, s) {
        match super::cfstream::write(m, s, buf, len.max(0) as u32) {
            Some(n) => m.ret_i32(n),
            None => crate::net::restore_args(m, &saved),
        }
        return;
    }
    let st = stream(m, s).map(|x| x.status).unwrap_or(0);
    m.ret_i32(if st == 7 { -1 } else { 0 });
}

fn ns_stream_has_space(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if super::cfstream::is_net(m, this) {
        let r = super::cfstream::can_accept(m, this);
        m.ret_bool(r);
        return;
    }
    m.ret_u32(0);
}

fn ns_stream_write(m: &mut Machine) {
    let saved = crate::net::save_args(m);
    let (this, _sel, buf, len): (Id, Sel, GuestPtr, u32) = m.args();
    if super::cfstream::is_net(m, this) {
        match super::cfstream::write(m, this, buf, len) {
            Some(n) => m.ret_i32(n),
            None => crate::net::restore_args(m, &saved),
        }
        return;
    }
    bridge(m, write_stream_write, &[this, buf, len]);
}

fn stream_set_client(m: &mut Machine) {
    let (s, flags, cb, ctx): (Id, u32, GuestPtr, GuestPtr) = m.args();
    let (mut info, retain, release) = if ctx != 0 { (m.mem().read_u32(ctx + 4), m.mem().read_u32(ctx + 8), m.mem().read_u32(ctx + 12)) } else { (0, 0, 0) };
    if cb != 0 && retain != 0 {
        info = m.call_guest(retain, &[info]).0;
    }
    let mut old = None;
    let ok = match stream(m, s) {
        Some(st) => {
            old = st.client.take();
            st.client = if cb == 0 { None } else { Some((flags, cb, info, release)) };
            true
        }
        None => false,
    };
    if let Some((_, _, oi, orel)) = old {
        if orel != 0 {
            m.call_guest(orel, &[oi]);
        }
    }
    m.ret_u32(ok as u32);
}

pub(crate) fn stream_schedule(m: &mut Machine) {
    let (s, rl, _mode): (Id, Id, Id) = m.args();
    let tid = m.objc.host::<crate::foundation::runloop::RunLoopData>(rl).map(|d| d.thread).unwrap_or_else(|| crate::thread::current_id(m));
    if let Some(st) = stream(m, s) {
        st.scheduled = true;
        st.tid = tid;
    }
    if !m.fw.cf3.streams.contains(&s) {
        let o = objc::retain(m, s);
        m.fw.cf3.streams.push(o);
    }
}

pub(crate) fn stream_unschedule(m: &mut Machine) {
    let (s, _rl, _mode): (Id, Id, Id) = m.args();
    if let Some(st) = stream(m, s) {
        st.scheduled = false;
    }
    if m.fw.cf3.streams.contains(&s) {
        m.fw.cf3.streams.retain(|x| *x != s);
        objc::release(m, s);
    }
}

fn offline_error(m: &mut Machine) -> Id {
    crate::foundation::error::new_error(m, "kCFErrorDomainCFNetwork", 2, "The operation couldn’t be completed. (kCFErrorDomainCFNetwork error 2.)")
}

pub(crate) fn stream_open(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        let r = super::cfstream::open(m, s);
        m.ret_bool(r);
        return;
    }
    let e = offline_error(m);
    let e = objc::retain(m, e);
    let ok = match stream(m, s) {
        Some(st) => {
            st.status = 7;
            let old = std::mem::replace(&mut st.error, e);
            st.pending_error = true;
            Some(old)
        }
        None => None,
    };
    match ok {
        Some(old) => {
            objc::release(m, old);
            m.ret_u32(1);
        }
        None => {
            objc::release(m, e);
            m.ret_u32(0);
        }
    }
}

pub(crate) fn stream_close(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        super::cfstream::close(m, s);
        return;
    }
    if let Some(st) = stream(m, s) {
        st.status = 6;
        st.pending_error = false;
    }
}

pub(crate) fn stream_status(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        super::cfstream::refresh(m, s);
    }
    let r = stream(m, s).map(|st| st.status).unwrap_or(0);
    m.ret_u32(r);
}

fn stream_copy_error(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        super::cfstream::refresh(m, s);
    }
    let e = stream(m, s).map(|st| st.error).unwrap_or(NIL);
    let r = objc::retain(m, e);
    m.ret_u32(r);
}

fn stream_get_error(m: &mut Machine) {
    let (dest, s): (GuestPtr, Id) = m.args();
    if super::cfstream::is_net(m, s) {
        super::cfstream::refresh(m, s);
        let (domain, code) = super::cfstream::stream_error(m, s);
        m.mem_mut().write_u32(dest, domain as u32);
        m.mem_mut().write_u32(dest + 4, code as u32);
        return;
    }
    let has = stream(m, s).is_some_and(|st| st.error != NIL);
    m.mem_mut().write_u32(dest, if has { 4 } else { 0 });
    m.mem_mut().write_u32(dest + 4, if has { 2 } else { 0 });
}

pub(crate) fn stream_read(m: &mut Machine) {
    let saved = crate::net::save_args(m);
    let (s, buf, len): (Id, GuestPtr, i32) = m.args();
    if super::cfstream::is_net(m, s) {
        match super::cfstream::read(m, s, buf, len.max(0) as u32) {
            Some(n) => m.ret_i32(n),
            None => crate::net::restore_args(m, &saved),
        }
        return;
    }
    let st = stream(m, s).map(|x| x.status).unwrap_or(0);
    m.ret_i32(if st == 7 { -1 } else { 0 });
}

pub(crate) fn stream_set_property(m: &mut Machine) {
    let (s, k, v): (Id, Id, Id) = m.args();
    let k = objc::retain(m, k);
    let v = objc::retain(m, v);
    let ok = match stream(m, s) {
        Some(st) => {
            st.props.push((k, v));
            true
        }
        None => false,
    };
    if ok && k != NIL && super::cfstream::is_net(m, s) {
        let key = to_rust(m, k);
        super::cfstream::apply_property(m, s, &key, v);
    }
    m.ret_u32(ok as u32);
}

pub(crate) fn stream_copy_property(m: &mut Machine) {
    let (s, k): (Id, Id) = m.args();
    let props = stream(m, s).map(|st| st.props.clone()).unwrap_or_default();
    let key = to_rust(m, k);
    if super::cfstream::is_net(m, s) {
        super::cfstream::refresh(m, s);
        if let Some(r) = super::cfstream::copy_property(m, s, &key) {
            m.ret_u32(r);
            return;
        }
    }
    for (pk, pv) in props.into_iter().rev() {
        if to_rust(m, pk) == key {
            let r = objc::retain(m, pv);
            m.ret_u32(r);
            return;
        }
    }
    m.ret_u32(NIL);
}

const_str!(k_stream_socks, "kCFStreamPropertySOCKSProxy", "kCFStreamPropertySOCKSProxy");

const_str!(k_stream_socks_host, "kCFStreamPropertySOCKSProxyHost", "SOCKSProxy");

const_str!(k_stream_socks_port, "kCFStreamPropertySOCKSProxyPort", "SOCKSPort");

const_str!(k_stream_ssl, "kCFStreamPropertySSLSettings", "kCFStreamPropertySSLSettings");

const_str!(k_ssl_any_root, "kCFStreamSSLAllowsAnyRoot", "kCFStreamSSLAllowsAnyRoot");

const_str!(k_ssl_expired, "kCFStreamSSLAllowsExpiredCertificates", "kCFStreamSSLAllowsExpiredCertificates");

const_str!(k_ssl_certs, "kCFStreamSSLCertificates", "kCFStreamSSLCertificates");

const_str!(k_ssl_peer, "kCFStreamSSLPeerName", "kCFStreamSSLPeerName");

const_str!(k_ssl_validates, "kCFStreamSSLValidatesCertificateChain", "kCFStreamSSLValidatesCertificateChain");

const_str!(k_ssl_expired_roots, "kCFStreamSSLAllowsExpiredRoots", "kCFStreamSSLAllowsExpiredRoots");

const_str!(k_ssl_is_server, "kCFStreamSSLIsServer", "kCFStreamSSLIsServer");

const_str!(k_network_service_type, "kCFStreamNetworkServiceType", "kCFStreamNetworkServiceType");

const_str!(k_network_service_voip, "kCFStreamNetworkServiceTypeVoIP", "kCFStreamNetworkServiceTypeVoIP");

const_str!(k_stream_security_level, "kCFStreamPropertySocketSecurityLevel", "kCFStreamPropertySocketSecurityLevel");

const_str!(k_level_none, "kCFStreamSocketSecurityLevelNone", "kCFStreamSocketSecurityLevelNone");

const_str!(k_level_ssl2, "kCFStreamSocketSecurityLevelSSLv2", "kCFStreamSocketSecurityLevelSSLv2");

const_str!(k_level_ssl3, "kCFStreamSocketSecurityLevelSSLv3", "kCFStreamSocketSecurityLevelSSLv3");

const_str!(k_level_tls1, "kCFStreamSocketSecurityLevelTLSv1", "kCFStreamSocketSecurityLevelTLSv1");

const_str!(ns_security_level_key, "NSStreamSocketSecurityLevelKey", "kCFStreamPropertySocketSecurityLevel");

const_str!(ns_level_none, "NSStreamSocketSecurityLevelNone", "kCFStreamSocketSecurityLevelNone");

const_str!(ns_level_ssl2, "NSStreamSocketSecurityLevelSSLv2", "kCFStreamSocketSecurityLevelSSLv2");

const_str!(ns_level_ssl3, "NSStreamSocketSecurityLevelSSLv3", "kCFStreamSocketSecurityLevelSSLv3");

const_str!(ns_level_tls1, "NSStreamSocketSecurityLevelTLSv1", "kCFStreamSocketSecurityLevelTLSv1");

const_str!(ns_level_negotiated, "NSStreamSocketSecurityLevelNegotiatedSSL", "kCFStreamSocketSecurityLevelNegotiatedSSL");

const_str!(k_stream_data_written, "kCFStreamPropertyDataWritten", "kCFStreamPropertyDataWritten");

const_str!(ns_stream_data_written, "NSStreamDataWrittenToMemoryStreamKey", "kCFStreamPropertyDataWritten");

const_str!(k_stream_file_offset, "kCFStreamPropertyFileCurrentOffset", "kCFStreamPropertyFileCurrentOffset");

const_str!(ns_stream_file_offset, "NSStreamFileCurrentOffsetKey", "kCFStreamPropertyFileCurrentOffset");

fn k_stream_error_http(m: &mut Machine) -> GuestPtr {
    cell(m, "kCFStreamErrorDomainHTTP", 4)
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFReadStreamSetClient", stream_set_client),
    ("_CFReadStreamScheduleWithRunLoop", stream_schedule),
    ("_CFReadStreamUnscheduleFromRunLoop", stream_unschedule),
    ("_CFReadStreamOpen", stream_open),
    ("_CFReadStreamClose", stream_close),
    ("_CFReadStreamGetStatus", stream_status),
    ("_CFReadStreamCopyError", stream_copy_error),
    ("_CFReadStreamGetError", stream_get_error),
    ("_CFReadStreamHasBytesAvailable", stream_has_bytes),
    ("_CFReadStreamRead", stream_read),
    ("_CFReadStreamSetProperty", stream_set_property),
    ("_CFReadStreamCopyProperty", stream_copy_property),
    ("_CFStreamCreatePairWithSocketToCFHost", stream_pair_to_cfhost),
    ("_CFSocketCreate", socket_create),
    ("_CFSocketCreateWithNative", socket_create_with_native),
    ("_CFSocketGetNative", socket_get_native),
    ("_CFSocketIsValid", socket_is_valid),
    ("_CFSocketSetSocketFlags", socket_set_flags),
    ("_CFSocketGetSocketFlags", socket_get_flags),
    ("_CFSocketEnableCallBacks", socket_enable),
    ("_CFSocketDisableCallBacks", socket_disable),
    ("_CFSocketInvalidate", socket_invalidate),
    ("_CFSocketSetAddress", socket_set_address),
    ("_CFSocketCopyAddress", socket_copy_address),
    ("_CFSocketCopyPeerAddress", socket_copy_peer_address),
    ("_CFSocketConnectToAddress", socket_connect),
    ("_CFSocketCreateRunLoopSource", socket_create_source),
    ("_CFSocketSendData", socket_send_data),
    ("_CFStreamCreatePairWithSocketToHost", stream_pair_to_host),
    ("_CFStreamCreatePairWithSocket", stream_pair_with_socket),
    ("_CFStreamCreateBoundPair", super::cfstream::create_bound_pair),
    ("_CFWriteStreamSetClient", stream_set_client),
    ("_CFWriteStreamScheduleWithRunLoop", stream_schedule),
    ("_CFWriteStreamUnscheduleFromRunLoop", stream_unschedule),
    ("_CFWriteStreamOpen", stream_open),
    ("_CFWriteStreamClose", stream_close),
    ("_CFWriteStreamGetStatus", stream_status),
    ("_CFWriteStreamCopyError", stream_copy_error),
    ("_CFWriteStreamGetError", stream_get_error),
    ("_CFWriteStreamCanAcceptBytes", write_stream_can_accept),
    ("_CFWriteStreamWrite", write_stream_write),
    ("_CFWriteStreamSetProperty", stream_set_property),
    ("_CFWriteStreamCopyProperty", stream_copy_property),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFStreamErrorDomainHTTP", k_stream_error_http),
    ("_kCFStreamPropertySOCKSProxy", k_stream_socks),
    ("_kCFStreamPropertySOCKSProxyHost", k_stream_socks_host),
    ("_kCFStreamPropertySOCKSProxyPort", k_stream_socks_port),
    ("_kCFStreamPropertySSLSettings", k_stream_ssl),
    ("_kCFStreamSSLAllowsAnyRoot", k_ssl_any_root),
    ("_kCFStreamSSLAllowsExpiredCertificates", k_ssl_expired),
    ("_kCFStreamSSLAllowsExpiredRoots", k_ssl_expired_roots),
    ("_kCFStreamSSLIsServer", k_ssl_is_server),
    ("_kCFStreamNetworkServiceType", k_network_service_type),
    ("_kCFStreamNetworkServiceTypeVoIP", k_network_service_voip),
    ("_kCFStreamSSLCertificates", k_ssl_certs),
    ("_kCFStreamSSLPeerName", k_ssl_peer),
    ("_kCFStreamSSLValidatesCertificateChain", k_ssl_validates),
    ("_kCFStreamPropertySocketSecurityLevel", k_stream_security_level),
    ("_kCFStreamSocketSecurityLevelNone", k_level_none),
    ("_kCFStreamSocketSecurityLevelSSLv2", k_level_ssl2),
    ("_kCFStreamSocketSecurityLevelSSLv3", k_level_ssl3),
    ("_kCFStreamSocketSecurityLevelTLSv1", k_level_tls1),
    ("_NSStreamSocketSecurityLevelKey", ns_security_level_key),
    ("_NSStreamSocketSecurityLevelNone", ns_level_none),
    ("_NSStreamSocketSecurityLevelSSLv2", ns_level_ssl2),
    ("_NSStreamSocketSecurityLevelSSLv3", ns_level_ssl3),
    ("_NSStreamSocketSecurityLevelTLSv1", ns_level_tls1),
    ("_NSStreamSocketSecurityLevelNegotiatedSSL", ns_level_negotiated),
    ("_kCFStreamPropertyDataWritten", k_stream_data_written),
    ("_NSStreamDataWrittenToMemoryStreamKey", ns_stream_data_written),
    ("_kCFStreamPropertyFileCurrentOffset", k_stream_file_offset),
    ("_NSStreamFileCurrentOffsetKey", ns_stream_file_offset),
    ("_kCFStreamPropertyShouldCloseNativeSocket", s_stream_close_native),
    ("_kCFStreamPropertySocketNativeHandle", s_stream_native_handle),
    ("_kCFStreamSSLLevel", s_stream_ssl_level),
    ("_kCFStreamSocketSecurityLevelNegotiatedSSL", s_stream_level_negotiated),
    ("_kCFStreamErrorDomainSSL", d_stream_ssl),
    ("_kCFStreamErrorDomainSOCKS", d_stream_socks),
    ("_kCFStreamErrorDomainNetServices", d_stream_net_services),
    ("_kCFStreamErrorDomainMach", d_stream_mach),
    ("_kCFStreamErrorDomainNetDB", d_stream_net_db),
    ("_kCFStreamErrorDomainSystemConfiguration", d_stream_system_configuration),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "__CFSocket", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", socket_dealloc)] },
    ClassTemplate {
        name: "__CFSocketReadStream",
        superclass: Some("__CFHTTPReadStream"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "__CFSocketWriteStream",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("scheduleInRunLoop:forMode:", ns_stream_schedule),
            ("removeFromRunLoop:forMode:", ns_stream_unschedule),
            ("open", ns_stream_open),
            ("close", ns_stream_close),
            ("streamStatus", ns_stream_status),
            ("streamError", ns_stream_error),
            ("hasSpaceAvailable", ns_stream_has_space),
            ("write:maxLength:", ns_stream_write),
            ("propertyForKey:", ns_stream_property),
            ("setProperty:forKey:", ns_stream_set_property),
            ("setDelegate:", ns_stream_set_delegate),
            ("delegate", ns_stream_delegate),
            ("_appemulonStreamEvents:", super::cfstream::ns_stream_events),
            ("dealloc", stream_dealloc),
        ],
    },
];

fn s_stream_close_native(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFStreamPropertyShouldCloseNativeSocket")
}

fn s_stream_native_handle(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFStreamPropertySocketNativeHandle")
}

fn s_stream_ssl_level(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFStreamSSLLevel")
}

fn s_stream_level_negotiated(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFStreamSocketSecurityLevelNegotiatedSSL")
}

fn d_stream_ssl(m: &mut Machine) -> GuestPtr {
    int_cell(m, 3)
}

fn d_stream_socks(m: &mut Machine) -> GuestPtr {
    int_cell(m, 5)
}

fn d_stream_net_services(m: &mut Machine) -> GuestPtr {
    int_cell(m, 10)
}

fn d_stream_mach(m: &mut Machine) -> GuestPtr {
    int_cell(m, 11)
}

fn d_stream_net_db(m: &mut Machine) -> GuestPtr {
    int_cell(m, 12)
}

fn d_stream_system_configuration(m: &mut Machine) -> GuestPtr {
    int_cell(m, 13)
}

pub(crate) const SOCK_WRITE: u32 = 8;

pub(crate) fn socket_live(m: &Machine, s: Id) -> Option<u32> {
    m.objc.host::<CfSocket>(s).filter(|d| d.valid).map(|d| d.enabled)
}

pub(crate) fn socket_disable_bits(m: &mut Machine, s: Id, bits: u32) {
    if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
        d.enabled &= !bits;
    }
}

pub(crate) fn host_socket_events(m: &mut Machine, s: Id, h: &crate::net::sock::HostSock, callout: GuestPtr, info: GuestPtr, flags: u32) -> bool {
    let mut did = false;
    if m.objc.host::<CfSocket>(s).is_some_and(|d| d.connecting) {
        let Some(err) = crate::net::sock::finish_connect(h) else { return false };
        if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
            d.connecting = false;
        }
        if socket_live(m, s).is_some_and(|e| e & SOCK_CONNECT != 0) {
            socket_disable_bits(m, s, SOCK_CONNECT);
            if err != 0 {
                let cell = m.heap.alloc(4);
                m.mem_mut().write_u32(cell, err as u32);
                m.call_guest(callout, &[s, SOCK_CONNECT, 0, cell, info]);
                m.heap.free(cell);
            } else {
                m.call_guest(callout, &[s, SOCK_CONNECT, 0, 0, info]);
            }
            did = true;
        }
        if err != 0 {
            return did;
        }
    }
    let Some(enabled) = socket_live(m, s) else { return did };
    let kind = enabled & 3;
    let (readable, writable) = match h.slot.lock() {
        Ok(mut x) => (x.readable(), x.writable()),
        Err(_) => return did,
    };
    let listener = crate::net::sock::is_stream_listener(h);
    if kind == SOCK_ACCEPT && listener {
        while let Some((stream, peer)) = crate::net::sock::take_accepted(h) {
            let nfd = crate::net::sock::adopt_stream(m, h.domain, stream, peer);
            let addr = crate::foundation::data::new_data(m, &crate::net::sock::encode_addr(&peer));
            let cell = m.heap.alloc(4);
            m.mem_mut().write_u32(cell, nfd as u32);
            m.call_guest(callout, &[s, SOCK_ACCEPT, addr, cell, info]);
            m.heap.free(cell);
            objc::release(m, addr);
            did = true;
            if socket_live(m, s).is_none_or(|e| e & 3 != SOCK_ACCEPT) {
                break;
            }
        }
    } else if kind == SOCK_READ && readable && !listener {
        m.call_guest(callout, &[s, SOCK_READ, 0, 0, info]);
        if flags & SOCK_READ == 0 {
            socket_disable_bits(m, s, 3);
        }
        did = true;
    } else if kind == SOCK_DATA && readable && !listener {
        match crate::net::sock::try_recv(h, 65536) {
            Err(35) => {}
            got => {
                let (data, from) = match got {
                    Ok(r) => (r.data, r.from),
                    Err(_) => (Vec::new(), None),
                };
                let ended = data.is_empty() && h.stream;
                let from = from.or_else(|| crate::net::sock::addresses(h).1);
                let a = match from {
                    Some(f) => crate::foundation::data::new_data(m, &crate::net::sock::encode_addr(&f)),
                    None => NIL,
                };
                let d = crate::foundation::data::new_data(m, &data);
                m.call_guest(callout, &[s, SOCK_DATA, a, d, info]);
                objc::release(m, a);
                objc::release(m, d);
                if ended || flags & SOCK_DATA != SOCK_DATA {
                    socket_disable_bits(m, s, 3);
                }
                did = true;
            }
        }
    }
    let Some(enabled) = socket_live(m, s) else { return did };
    if enabled & SOCK_WRITE != 0 && writable && !listener {
        m.call_guest(callout, &[s, SOCK_WRITE, 0, 0, info]);
        if flags & SOCK_WRITE == 0 {
            socket_disable_bits(m, s, SOCK_WRITE);
        }
        did = true;
    }
    did
}

pub(crate) fn socket_events(m: &mut Machine) -> bool {
    let list = m.fw.cf3.sockets.clone();
    let mut did = false;
    for s in list {
        let Some((fd, valid, callout, enabled, info, flags, source, pending)) =
            m.objc.host_mut::<CfSocket>(s).map(|d| (d.fd, d.valid, d.callout, d.enabled, d.info, d.flags, d.source, d.connect_error.take()))
        else {
            continue;
        };
        let live = valid && source != NIL && m.objc.host::<SourceData>(source).is_some_and(|x| x.valid && !x.scheduled.is_empty());
        if !live || callout == 0 {
            if let Some(e) = pending {
                if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
                    d.connect_error = Some(e);
                }
            }
            continue;
        }
        if let Some(h) = crate::net::sock::host(m, fd) {
            if host_socket_events(m, s, &h, callout, info, flags) {
                did = true;
            }
            continue;
        }
        if let Some(err) = pending {
            if enabled & SOCK_CONNECT != 0 {
                let cell = m.heap.alloc(4);
                m.mem_mut().write_u32(cell, err as u32);
                m.call_guest(callout, &[s, SOCK_CONNECT, 0, cell, info]);
                m.heap.free(cell);
                if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
                    d.enabled &= !SOCK_CONNECT;
                }
                did = true;
            }
        }
        let kind = enabled & 3;
        if (kind == SOCK_READ || kind == SOCK_DATA) && crate::libc::loopback::readable(m, fd) {
            if kind == SOCK_READ {
                m.call_guest(callout, &[s, SOCK_READ, 0, 0, info]);
                if flags & SOCK_READ == 0 {
                    if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
                        d.enabled &= !3;
                    }
                }
            } else if let Some(dg) = crate::libc::loopback::take(m, fd, false) {
                let mut addr = vec![0u8; 16];
                addr[0] = 16;
                addr[1] = 2;
                addr[2..4].copy_from_slice(&dg.from_port.to_be_bytes());
                addr[4..8].copy_from_slice(&[127, 0, 0, 1]);
                let a = crate::foundation::data::new_data(m, &addr);
                let d = crate::foundation::data::new_data(m, &dg.data);
                m.call_guest(callout, &[s, SOCK_DATA, a, d, info]);
                objc::release(m, a);
                objc::release(m, d);
                if flags & SOCK_DATA != SOCK_DATA {
                    if let Some(x) = m.objc.host_mut::<CfSocket>(s) {
                        x.enabled &= !3;
                    }
                }
            }
            did = true;
        }
        if enabled & SOCK_WRITE != 0 && crate::libc::loopback::is_udp4_fd(m, fd) {
            m.call_guest(callout, &[s, SOCK_WRITE, 0, 0, info]);
            if flags & SOCK_WRITE == 0 {
                if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
                    d.enabled &= !SOCK_WRITE;
                }
            }
            did = true;
        }
    }
    did
}

pub fn pump(m: &mut Machine) -> bool {
    let list = m.fw.cf3.sources.clone();
    let mut did = socket_events(m);
    for src in list {
        let Some((perform, info)) = m.objc.host_mut::<SourceData>(src).and_then(|s| {
            if s.signaled && s.valid {
                s.signaled = false;
                Some((s.perform, s.info))
            } else {
                None
            }
        }) else {
            continue;
        };
        if perform != 0 {
            m.call_guest(perform, &[info]);
            did = true;
        }
    }
    let streams = m.fw.cf3.streams.clone();
    for st in streams {
        if super::cfstream::is_net(m, st) {
            if super::cfstream::pump_stream(m, st) {
                did = true;
            }
            continue;
        }
        let Some((client, err, delegate)) = m.objc.host_mut::<ReadStream>(st).map(|s| (s.client, std::mem::replace(&mut s.pending_error, false), s.delegate)) else {
            continue;
        };
        if !err {
            continue;
        }
        if let Some((flags, cb, info, _)) = client {
            if flags & 8 != 0 && cb != 0 {
                m.call_guest(cb, &[st, 8, info]);
                did = true;
            }
        }
        if delegate != NIL && objc::responds_to(m, delegate, "stream:handleEvent:") {
            msg(m, delegate, "stream:handleEvent:", &[st, 8]);
            did = true;
        }
    }
    did
}
