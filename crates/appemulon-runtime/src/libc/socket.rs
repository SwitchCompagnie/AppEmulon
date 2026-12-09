use super::posix::Fd;
use super::posix::SocketState;
use super::set_errno;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::thread;
use crate::frameworks::DataFn;

const ENOTSOCK: i32 = 38;

const ENOTCONN: i32 = 57;

const EAGAIN: i32 = 35;
const EINVAL: i32 = 22;

fn sockaddr_in(m: &mut Machine, ip: [u8; 4]) -> GuestPtr {
    let p = m.heap.alloc(16);
    let mem = m.mem_mut();
    mem.fill(p, 0, 16);
    mem.write_u8(p, 16);
    mem.write_u8(p + 1, 2);
    mem.write_bytes(p + 4, &ip);
    p
}

fn getifaddrs(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    let lo_name = m.heap.alloc(4);
    m.mem_mut().write_cstr(lo_name, b"lo0");
    let en_name = m.heap.alloc(4);
    m.mem_mut().write_cstr(en_name, b"en0");
    let lo_addr = sockaddr_in(m, [127, 0, 0, 1]);
    let lo_mask = sockaddr_in(m, [255, 0, 0, 0]);
    let link = m.heap.alloc(20);
    {
        let mem = m.mem_mut();
        mem.fill(link, 0, 20);
        mem.write_u8(link, 20);
        mem.write_u8(link + 1, 18);
        mem.write_u16(link + 2, 1);
        mem.write_u8(link + 4, 6);
        mem.write_u8(link + 5, 3);
        mem.write_u8(link + 6, 6);
        mem.write_bytes(link + 8, b"en0");
        mem.write_bytes(link + 11, &[0x02, 0x1a, 0x7d, 0x5c, 0x3e, 0x91]);
    }
    let a = m.heap.alloc(28);
    let b = m.heap.alloc(28);
    let mem = m.mem_mut();
    mem.fill(a, 0, 28);
    mem.fill(b, 0, 28);
    mem.write_u32(a, b);
    mem.write_u32(a + 4, lo_name);
    mem.write_u32(a + 8, 0x1 | 0x8 | 0x40 | 0x8000);
    mem.write_u32(a + 12, lo_addr);
    mem.write_u32(a + 16, lo_mask);
    mem.write_u32(b + 4, en_name);
    mem.write_u32(b + 8, 0x2 | 0x8000 | 0x800);
    mem.write_u32(b + 12, link);
    mem.write_u32(out, a);
    m.fw.libc.ifaddrs.insert(a, vec![a, b, lo_name, en_name, lo_addr, lo_mask, link]);
    m.ret_i32(0);
}

fn freeifaddrs(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    if let Some(list) = m.fw.libc.ifaddrs.remove(&p) {
        for x in list {
            m.heap.free(x);
        }
    }
}

fn socket_of(m: &mut Machine, fd: i32) -> Option<&mut SocketState> {
    match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::Socket(s)) => Some(s),
        _ => None,
    }
}

fn bind(m: &mut Machine) {
    let (fd, addr, len): (i32, GuestPtr, u32) = m.args();
    if crate::net::sock::is_host(m, fd) {
        crate::net::sock::bind(m, fd, addr, len);
        return;
    }
    let bytes = m.mem().bytes(addr, len).to_vec();
    if super::loopback::is_udp4_fd(m, fd) {
        match super::loopback::bind(m, fd, bytes) {
            Ok(()) => m.ret_i32(0),
            Err(e) => {
                set_errno(m, e);
                m.ret_i32(-1);
            }
        }
        return;
    }
    match socket_of(m, fd) {
        Some(s) => {
            s.options.push((-1, -1, bytes));
            m.ret_i32(0);
        }
        None => {
            set_errno(m, ENOTSOCK);
            m.ret_i32(-1);
        }
    }
}

fn listen(m: &mut Machine) {
    let (fd, backlog): (i32, i32) = m.args();
    if crate::net::sock::is_host(m, fd) {
        crate::net::sock::listen(m, fd, backlog);
        return;
    }
    if socket_of(m, fd).is_none() {
        set_errno(m, ENOTSOCK);
        m.ret_i32(-1);
        return;
    }
    m.ret_i32(0);
}

fn accept(m: &mut Machine) {
    let (fd, addr, len): (i32, GuestPtr, GuestPtr) = m.args();
    if crate::net::sock::is_host(m, fd) {
        crate::net::sock::accept(m, fd, addr, len);
        return;
    }
    let Some(nonblocking) = socket_of(m, fd).map(|s| s.nonblocking) else {
        set_errno(m, ENOTSOCK);
        m.ret_i32(-1);
        return;
    };
    if nonblocking {
        set_errno(m, EAGAIN);
        m.ret_i32(-1);
        return;
    }
    crate::thread::wait_until(m, "accept() on a socket that can never receive a connection (the device is offline)", |_| false);
}

const MSG_DONTWAIT: i32 = 0x80;

fn send(m: &mut Machine) {
    let (fd, buf, len, flags): (i32, GuestPtr, u32, i32) = m.args();
    if crate::net::sock::is_host(m, fd) {
        let data = m.mem().bytes(buf, len).to_vec();
        crate::net::sock::send(m, fd, &data, flags, None);
        return;
    }
    if super::posix::is_socket_pair(m, fd) {
        let data = m.mem().bytes(buf, len).to_vec();
        let r = super::posix::write_fd(m, fd, &data);
        m.ret_i32(r);
        return;
    }
    let e = if socket_of(m, fd).is_some() { ENOTCONN } else { ENOTSOCK };
    set_errno(m, e);
    m.ret_i32(-1);
}

fn iovec_bytes(m: &Machine, iov: GuestPtr, count: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..count {
        let base = m.mem().read_u32(iov + i * 8);
        let len = m.mem().read_u32(iov + i * 8 + 4);
        out.extend_from_slice(m.mem().bytes(base, len));
    }
    out
}

fn sendfile(m: &mut Machine) {
    let (fd, s, offset, len_ptr, hdtr, _flags): (i32, i32, i64, GuestPtr, GuestPtr, i32) = m.args();
    let fail = |m: &mut Machine, e: i32| {
        set_errno(m, e);
        m.ret_i32(-1);
    };
    if len_ptr == 0 || offset < 0 {
        fail(m, EINVAL);
        return;
    }
    let host = crate::net::sock::is_host(m, s);
    let pair = super::posix::is_socket_pair(m, s);
    if !host && !pair {
        let e = if socket_of(m, s).is_some() { ENOTCONN } else { ENOTSOCK };
        fail(m, e);
        return;
    }
    let want = m.mem().read_u64(len_ptr);
    let body = match super::posix::read_file_range(m, fd, offset as u64, (want != 0).then_some(want)) {
        Ok(b) => b,
        Err(e) => {
            m.mem_mut().write_u64(len_ptr, 0);
            fail(m, e);
            return;
        }
    };
    let mut data = Vec::new();
    if hdtr != 0 {
        let (h, hc) = (m.mem().read_u32(hdtr), m.mem().read_u32(hdtr + 4));
        data.extend(iovec_bytes(m, h, hc));
    }
    data.extend_from_slice(&body);
    if hdtr != 0 {
        let (t, tc) = (m.mem().read_u32(hdtr + 8), m.mem().read_u32(hdtr + 12));
        data.extend(iovec_bytes(m, t, tc));
    }
    if pair {
        let r = super::posix::write_fd(m, s, &data);
        m.mem_mut().write_u64(len_ptr, r.max(0) as u64);
        m.ret_i32(if r < 0 { -1 } else { 0 });
        return;
    }
    let mut sent = 0usize;
    while sent < data.len() {
        let flags = if sent > 0 { MSG_DONTWAIT } else { 0 };
        match crate::net::sock::send_result(m, s, &data[sent..], flags, None) {
            Some(Ok(n)) => sent += n,
            Some(Err(e)) => {
                m.mem_mut().write_u64(len_ptr, sent as u64);
                fail(m, e);
                return;
            }
            None => return,
        }
    }
    m.mem_mut().write_u64(len_ptr, sent as u64);
    m.ret_i32(0);
}

fn recv(m: &mut Machine) {
    let (fd, buf, len, flags): (i32, GuestPtr, u32, i32) = m.args();
    if crate::net::sock::is_host(m, fd) {
        if let Some(r) = crate::net::sock::recv(m, fd, len, flags) {
            crate::net::sock::deliver_recv(m, buf, 0, 0, r);
        }
        return;
    }
    if let (true, Some((Some(id), _, nonblocking))) = (super::posix::is_socket_pair(m, fd), super::posix::pipe_of(m, fd)) {
        super::posix::pipe_read(m, fd, buf, len, id, nonblocking || flags & MSG_DONTWAIT != 0);
        return;
    }
    let e = if socket_of(m, fd).is_some() { ENOTCONN } else { ENOTSOCK };
    set_errno(m, e);
    m.ret_i32(-1);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_sendfile", sendfile),
    ("_getifaddrs", getifaddrs),
    ("_freeifaddrs", freeifaddrs),
    ("_bind", bind),
    ("_listen", listen),
    ("_accept", accept),
    ("_send", send),
    ("_recv", recv),
    ("_getaddrinfo", getaddrinfo),
    ("_freeaddrinfo", freeaddrinfo),
    ("_gai_strerror", gai_strerror),
    ("_poll", poll),
    ("_sendto", sendto),
    ("_recvfrom", recvfrom),
    ("_getpeername", getpeername),
    ("_getsockname", getsockname),
    ("_res_9_init", res_init),
    ("_getnameinfo", getnameinfo),
    ("_getprotobyname", getprotobyname),
    ("_sendmsg", sendmsg),
    ("_recvmsg", recvmsg),
];

const ENETUNREACH: i32 = 51;

const EAI_NONAME: i32 = 8;

fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut out = [0u8; 4];
    for (i, p) in parts.iter().enumerate() {
        out[i] = p.parse().ok()?;
    }
    Some(out)
}

fn getaddrinfo(m: &mut Machine) {
    let (node, service, hints, res): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if crate::net::enabled(m) {
        crate::net::resolve::getaddrinfo(m, node, service, hints, res);
        return;
    }
    let host = if node == 0 { String::new() } else { m.mem().cstr(node) };
    let port: u16 = if service == 0 {
        0
    } else {
        let s = m.mem().cstr(service);
        match s.parse() {
            Ok(p) => p,
            Err(_) => match s.as_str() {
                "http" => 80,
                "https" => 443,
                "ftp" => 21,
                _ => {
                    m.ret_i32(EAI_NONAME);
                    return;
                }
            },
        }
    };
    let (flags, family, socktype, protocol) = if hints == 0 {
        (0, 0, 0, 0)
    } else {
        (m.mem().read_u32(hints), m.mem().read_u32(hints + 4), m.mem().read_u32(hints + 8), m.mem().read_u32(hints + 12))
    };
    let addr = if host.is_empty() {
        if flags & 1 != 0 { [0, 0, 0, 0] } else { [127, 0, 0, 1] }
    } else if host == "localhost" {
        [127, 0, 0, 1]
    } else {
        match parse_ipv4(&host) {
            Some(a) => a,
            None => {
                m.ret_i32(EAI_NONAME);
                return;
            }
        }
    };
    if family != 0 && family != 2 {
        m.ret_i32(EAI_NONAME);
        return;
    }
    let kinds: Vec<(u32, u32)> = if socktype != 0 { vec![(socktype, protocol)] } else { vec![(1, 6), (2, 17)] };
    let mut nodes = Vec::new();
    for (st, pr) in kinds {
        let ai = m.heap.alloc(32);
        let sa = m.heap.alloc(16);
        m.mem_mut().fill(sa, 0, 16);
        m.mem_mut().write_u8(sa, 16);
        m.mem_mut().write_u8(sa + 1, 2);
        m.mem_mut().write_bytes(sa + 2, &port.to_be_bytes());
        m.mem_mut().write_bytes(sa + 4, &addr);
        let words = [flags, 2, st, if pr != 0 { pr } else if st == 2 { 17 } else { 6 }, 16, 0, sa, 0];
        for (i, w) in words.iter().enumerate() {
            m.mem_mut().write_u32(ai + i as u32 * 4, *w);
        }
        if let Some(prev) = nodes.last() {
            m.mem_mut().write_u32(prev + 28, ai);
        }
        nodes.push(ai);
    }
    let head = nodes[0];
    m.fw.libc.extra2.addrinfos.insert(head, nodes);
    m.mem_mut().write_u32(res, head);
    m.ret_i32(0);
}

fn freeaddrinfo(m: &mut Machine) {
    let (ai,): (GuestPtr,) = m.args();
    let Some(nodes) = m.fw.libc.extra2.addrinfos.remove(&ai) else {
        m.crash(&format!("freeaddrinfo on a list not returned by getaddrinfo ({ai:#x})"));
    };
    for n in nodes {
        let sa = m.mem().read_u32(n + 24);
        let canon = m.mem().read_u32(n + 20);
        if canon != 0 {
            m.heap.free(canon);
        }
        m.heap.free(sa);
        m.heap.free(n);
    }
}

fn gai_strerror(m: &mut Machine) {
    let (e,): (i32,) = m.args();
    let s = match e {
        2 => "temporary failure in name resolution",
        3 => "invalid value for ai_flags",
        4 => "non-recoverable failure in name resolution",
        5 => "ai_family not supported",
        8 => "nodename nor servname provided, or not known",
        9 => "servname not supported for ai_socktype",
        10 => "ai_socktype not supported",
        _ => "Unknown error",
    };
    let p = m.alloc_static_cstr(s);
    m.ret_u32(p);
}

fn socket_nonblocking(m: &mut Machine, fd: i32) -> Option<bool> {
    match m.fw.libc.fds.get(&fd) {
        Some(Fd::Socket(s)) => Some(s.nonblocking),
        _ => None,
    }
}

pub(crate) fn poll_revents(m: &Machine, fd: i32, events: u16) -> u16 {
    match m.fw.libc.fds.get(&fd) {
        Some(Fd::Socket(s)) if s.host.is_some() => match crate::net::sock::readiness(m, fd) {
            Some((r, w)) => (if r { events & 0x0041 } else { 0 }) | (if w { events & 0x0004 } else { 0 }),
            None => 0x0020,
        },
        Some(Fd::File(_) | Fd::Random) => events & 0x0005,
        Some(Fd::Socket(s)) if super::loopback::is_udp4(s) => {
            let r = if s.queue.is_empty() { 0 } else { events & 0x0041 };
            r | (events & 0x0004)
        }
        Some(Fd::Pipe { .. }) => {
            let w = if super::posix::pipe_writable(m, fd) { events & 0x0004 } else { 0 };
            super::posix::pipe_poll_read(m, fd, events) | w
        }
        Some(Fd::Kqueue(_)) => if super::kqueue::readable(m, fd) { events & 0x0041 } else { 0 },
        Some(Fd::Socket(_)) => 0,
        None if fd < 0 => 0,
        None => 0x0020,
    }
}

fn poll_entries(m: &Machine, fds: GuestPtr, n: u32) -> Vec<(i32, u16)> {
    (0..n).map(|i| (m.mem().read_u32(fds + i * 8) as i32, m.mem().read_u16(fds + i * 8 + 4))).collect()
}

fn poll_fill(m: &mut Machine, fds: GuestPtr, n: u32) -> i32 {
    let mut ready = 0;
    for (i, (fd, events)) in poll_entries(m, fds, n).into_iter().enumerate() {
        let revents = poll_revents(m, fd, events);
        m.mem_mut().write_u16(fds + i as u32 * 8 + 6, revents);
        if revents != 0 {
            ready += 1;
        }
    }
    ready
}

fn poll(m: &mut Machine) {
    let (fds, n, timeout): (GuestPtr, u32, i32) = m.args();
    let entries = poll_entries(m, fds, n);
    if entries.iter().any(|(fd, _)| crate::net::sock::is_host(m, *fd)) {
        let limit = if timeout < 0 { None } else { Some(std::time::Duration::from_millis(timeout as u64)) };
        let watched = entries.clone();
        let ready = move |m: &Machine| watched.iter().any(|(fd, ev)| poll_revents(m, *fd, *ev) != 0);
        if timeout != 0 && matches!(crate::net::wait(m, "poll()", limit, ready), crate::net::Wait::Blocked) {
            return;
        }
        let r = poll_fill(m, fds, n);
        m.ret_i32(r);
        return;
    }
    let ready = poll_fill(m, fds, n);
    if ready > 0 || timeout == 0 {
        m.ret_i32(ready);
        return;
    }
    if timeout < 0 {
        thread::wait_until(m, "poll() on sockets that can never become ready (the device is offline)", |_| false);
        return;
    }
    super::time::sleep_for(m, std::time::Duration::from_millis(timeout as u64));
    m.ret_i32(0);
}

fn sendto(m: &mut Machine) {
    let (fd, buf, len, flags, to, tolen): (i32, GuestPtr, u32, i32, GuestPtr, u32) = m.args();
    if crate::net::sock::is_host(m, fd) {
        let data = m.mem().bytes(buf, len).to_vec();
        let dest = if to != 0 && tolen >= 8 { crate::net::sock::decode_addr(m.mem().bytes(to, tolen)) } else { None };
        crate::net::sock::send(m, fd, &data, flags, dest);
        return;
    }
    if super::loopback::is_udp4_fd(m, fd) {
        let data = m.mem().bytes(buf, len).to_vec();
        match super::loopback::sendto(m, fd, data, to, tolen) {
            Ok(n) => m.ret_i32(n as i32),
            Err(e) => {
                set_errno(m, e);
                m.ret_i32(-1);
            }
        }
        return;
    }
    let e = if socket_nonblocking(m, fd).is_some() { ENETUNREACH } else { ENOTSOCK };
    set_errno(m, e);
    m.ret_i32(-1);
}

fn recvfrom(m: &mut Machine) {
    let (fd, buf, len, flags, from, fromlen): (i32, GuestPtr, u32, i32, GuestPtr, GuestPtr) = m.args();
    if crate::net::sock::is_host(m, fd) {
        if let Some(r) = crate::net::sock::recv(m, fd, len, flags) {
            crate::net::sock::deliver_recv(m, buf, from, fromlen, r);
        }
        return;
    }
    if super::loopback::is_udp4_fd(m, fd) {
        if !super::loopback::readable(m, fd) {
            if socket_nonblocking(m, fd) == Some(true) {
                set_errno(m, EAGAIN);
                m.ret_i32(-1);
                return;
            }
            if !thread::wait_until(m, "recvfrom() on a UDP socket", move |m| super::loopback::readable(m, fd)) {
                return;
            }
        }
        let Some(d) = super::loopback::take(m, fd, flags & 2 != 0) else {
            set_errno(m, EAGAIN);
            m.ret_i32(-1);
            return;
        };
        let n = d.data.len().min(len as usize);
        m.mem_mut().write_bytes(buf, &d.data[..n]);
        super::loopback::write_from(m, from, fromlen, d.from_port);
        m.ret_i32(n as i32);
        return;
    }
    match socket_nonblocking(m, fd) {
        None => {
            set_errno(m, ENOTSOCK);
            m.ret_i32(-1);
        }
        Some(true) => {
            set_errno(m, EAGAIN);
            m.ret_i32(-1);
        }
        Some(false) => {
            thread::wait_until(m, "recvfrom() on a socket that can never receive data (the device is offline)", |_| false);
        }
    }
}

fn getpeername(m: &mut Machine) {
    let (fd, addr, len): (i32, GuestPtr, GuestPtr) = m.args();
    if crate::net::sock::is_host(m, fd) {
        crate::net::sock::peer_name(m, fd, addr, len);
        return;
    }
    let e = if socket_nonblocking(m, fd).is_some() { ENOTCONN } else { ENOTSOCK };
    set_errno(m, e);
    m.ret_i32(-1);
}

fn getsockname(m: &mut Machine) {
    let (fd, addr, len_ptr): (i32, GuestPtr, GuestPtr) = m.args();
    if crate::net::sock::is_host(m, fd) {
        crate::net::sock::local_name(m, fd, addr, len_ptr);
        return;
    }
    let bound = match m.fw.libc.fds.get(&fd) {
        Some(Fd::Socket(s)) => Some(s.options.iter().rev().find(|o| o.0 == -1 && o.1 == -1).map(|o| o.2.clone()).unwrap_or_else(|| {
            let mut v = vec![0u8; 16];
            v[0] = 16;
            v[1] = s.domain as u8;
            v
        })),
        _ => None,
    };
    let Some(bytes) = bound else {
        set_errno(m, ENOTSOCK);
        m.ret_i32(-1);
        return;
    };
    let cap = m.mem().read_u32(len_ptr) as usize;
    let n = bytes.len().min(cap);
    m.mem_mut().write_bytes(addr, &bytes[..n]);
    m.mem_mut().write_u32(len_ptr, bytes.len() as u32);
    m.ret_i32(0);
}

const RES_STATE_SIZE: u32 = 1024;

fn res_state(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.res_state == 0 {
        let p = m.alloc_static(RES_STATE_SIZE);
        m.mem_mut().fill(p, 0, RES_STATE_SIZE);
        m.fw.libc.res_state = p;
    }
    m.fw.libc.res_state
}

fn res_state_data(m: &mut Machine) -> GuestPtr {
    res_state(m)
}

fn res_init(m: &mut Machine) {
    let p = res_state(m);
    let mem = m.mem_mut();
    mem.fill(p, 0, RES_STATE_SIZE);
    mem.write_u32(p, 5);
    mem.write_u32(p + 4, 4);
    mem.write_u32(p + 8, 0x2c1);
    mem.write_u32(p + 12, 0);
    m.ret_i32(0);
}

pub const DATA: &[(&str, DataFn)] = &[
    ("__res", res_state_data)
];

fn sockaddr_text(m: &Machine, sa: GuestPtr, len: u32) -> Option<(String, u16, bool)> {
    if len < 2 {
        return None;
    }
    match m.mem().read_u8(sa + 1) {
        2 if len >= 8 => {
            let port = u16::from_be_bytes([m.mem().read_u8(sa + 2), m.mem().read_u8(sa + 3)]);
            let b = m.mem().bytes(sa + 4, 4).to_vec();
            Some((format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]), port, b[0] == 127))
        }
        30 if len >= 24 => {
            let port = u16::from_be_bytes([m.mem().read_u8(sa + 2), m.mem().read_u8(sa + 3)]);
            let mut b = [0u8; 16];
            b.copy_from_slice(m.mem().bytes(sa + 8, 16));
            let a = std::net::Ipv6Addr::from(b);
            Some((a.to_string(), port, a.is_loopback()))
        }
        _ => None,
    }
}

fn getnameinfo(m: &mut Machine) {
    let (sa, salen, host, hostlen, serv, servlen, flags): (GuestPtr, u32, GuestPtr, u32, GuestPtr, u32, i32) = m.args();
    let Some((addr, port, loopback)) = sockaddr_text(m, sa, salen) else {
        m.ret_i32(5);
        return;
    };
    if host != 0 && hostlen > 0 {
        let name = if flags & 2 == 0 && loopback {
            "localhost".to_string()
        } else if flags & 4 != 0 && flags & 2 == 0 {
            m.ret_i32(8);
            return;
        } else {
            addr
        };
        if name.len() as u32 + 1 > hostlen {
            m.ret_i32(14);
            return;
        }
        m.mem_mut().write_cstr(host, name.as_bytes());
    }
    if serv != 0 && servlen > 0 {
        let text = port.to_string();
        if text.len() as u32 + 1 > servlen {
            m.ret_i32(14);
            return;
        }
        m.mem_mut().write_cstr(serv, text.as_bytes());
    }
    m.ret_i32(0);
}

fn getprotobyname(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let proto = match n.as_str() {
        "ip" => 0,
        "icmp" => 1,
        "igmp" => 2,
        "tcp" => 6,
        "udp" => 17,
        "ipv6" => 41,
        "icmp6" | "ipv6-icmp" => 58,
        _ => {
            m.ret_u32(0);
            return;
        }
    };
    if let Some(p) = m.fw.libc.posix2.protocols.get(&n) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    let s = m.alloc_static_cstr(&n);
    let aliases = m.alloc_static(4);
    m.mem_mut().write_u32(aliases, 0);
    let p = m.alloc_static(12);
    m.mem_mut().write_u32(p, s);
    m.mem_mut().write_u32(p + 4, aliases);
    m.mem_mut().write_u32(p + 8, proto);
    m.fw.libc.posix2.protocols.insert(n, p);
    m.ret_u32(p);
}

fn iov_bytes(m: &Machine, iov: GuestPtr, n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..n {
        let base = m.mem().read_u32(iov + i * 8);
        let len = m.mem().read_u32(iov + i * 8 + 4);
        if len > 0 {
            out.extend_from_slice(m.mem().bytes(base, len));
        }
    }
    out
}

fn sendmsg(m: &mut Machine) {
    let (fd, msg, flags): (i32, GuestPtr, i32) = m.args();
    let name = m.mem().read_u32(msg);
    let namelen = m.mem().read_u32(msg + 4);
    let iov = m.mem().read_u32(msg + 8);
    let n = m.mem().read_u32(msg + 12);
    if crate::net::sock::is_host(m, fd) {
        let data = iov_bytes(m, iov, n);
        let dest = if name != 0 && namelen >= 8 { crate::net::sock::decode_addr(m.mem().bytes(name, namelen)) } else { None };
        crate::net::sock::send(m, fd, &data, flags, dest);
        return;
    }
    if super::loopback::is_udp4_fd(m, fd) {
        let data = iov_bytes(m, iov, n);
        match super::loopback::sendto(m, fd, data, name, namelen) {
            Ok(k) => m.ret_i32(k as i32),
            Err(e) => {
                set_errno(m, e);
                m.ret_i32(-1);
            }
        }
        return;
    }
    let e = if matches!(m.fw.libc.fds.get(&fd), Some(Fd::Socket(_))) { ENETUNREACH } else { ENOTSOCK };
    set_errno(m, e);
    m.ret_i32(-1);
}

fn recvmsg(m: &mut Machine) {
    let (fd, msg, flags): (i32, GuestPtr, i32) = m.args();
    if crate::net::sock::is_host(m, fd) {
        crate::net::sock::recvmsg(m, fd, msg, flags);
        return;
    }
    let nonblocking = match m.fw.libc.fds.get(&fd) {
        Some(Fd::Socket(s)) => s.nonblocking || flags & 0x80 != 0,
        _ => {
            set_errno(m, ENOTSOCK);
            m.ret_i32(-1);
            return;
        }
    };
    if !super::loopback::is_udp4_fd(m, fd) {
        if nonblocking {
            set_errno(m, EAGAIN);
            m.ret_i32(-1);
        } else {
            crate::thread::wait_until(m, "recvmsg() on a socket that can never receive data (the device is offline)", |_| false);
        }
        return;
    }
    if !super::loopback::readable(m, fd) {
        if nonblocking {
            set_errno(m, EAGAIN);
            m.ret_i32(-1);
            return;
        }
        if !crate::thread::wait_until(m, "recvmsg() on a UDP socket", move |m| super::loopback::readable(m, fd)) {
            return;
        }
    }
    let Some(d) = super::loopback::take(m, fd, flags & 2 != 0) else {
        set_errno(m, EAGAIN);
        m.ret_i32(-1);
        return;
    };
    let iov = m.mem().read_u32(msg + 8);
    let n = m.mem().read_u32(msg + 12);
    let mut off = 0usize;
    for i in 0..n {
        let base = m.mem().read_u32(iov + i * 8);
        let len = m.mem().read_u32(iov + i * 8 + 4) as usize;
        let take = len.min(d.data.len() - off);
        if take > 0 {
            m.mem_mut().write_bytes(base, &d.data[off..off + take]);
        }
        off += take;
    }
    let name = m.mem().read_u32(msg);
    if name != 0 {
        super::loopback::write_from(m, name, msg + 4, d.from_port);
    }
    m.mem_mut().write_u32(msg + 20, 0);
    m.mem_mut().write_u32(msg + 24, if off < d.data.len() { 0x10 } else { 0 });
    m.ret_i32(off as i32);
}
