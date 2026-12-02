use super::posix::Fd;
use super::{set_errno, user_path};
use crate::abi::VaList;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const EPERM: i32 = 1;
const ENOENT: i32 = 2;
const ESRCH: i32 = 3;
const E2BIG: i32 = 7;
const EBADF: i32 = 9;
const ECHILD: i32 = 10;
const EINVAL: i32 = 22;
const EACCES: i32 = 13;
const EISDIR: i32 = 21;
const ENOTTY: i32 = 25;
const ERANGE: i32 = 34;
const EAGAIN: i32 = 35;
const ENOTSOCK: i32 = 38;
const EAFNOSUPPORT: i32 = 47;
const ENETUNREACH: i32 = 51;
const EILSEQ: i32 = 92;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    priority: i32,
    langinfo: HashMap<i32, GuestPtr>,
    protocols: HashMap<String, GuestPtr>,
    convs: HashMap<GuestPtr, Conv>,
    passwd: GuestPtr,
    atfork: Vec<(GuestPtr, GuestPtr, GuestPtr)>,
}

fn vasprintf(m: &mut Machine) {
    let (ret, fmt, ap): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let mut va = VaList::from_pointer(ap);
    let out = super::printf::format(m, &f, &mut va, false);
    let p = m.heap.alloc(out.len() as u32 + 1);
    m.mem_mut().write_bytes(p, &out);
    m.mem_mut().write_u8(p + out.len() as u32, 0);
    m.mem_mut().write_u32(ret, p);
    m.ret_i32(out.len() as i32);
}

fn bcopy(m: &mut Machine) {
    let (src, dst, n): (GuestPtr, GuestPtr, u32) = m.args();
    if n > 0 {
        m.mem_mut().copy_within(src, dst, n);
    }
}

fn chmod(m: &mut Machine) {
    let (path, mode): (GuestPtr, u32) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let Some(hp) = m.fs.resolve(&p).filter(|h| h.host.exists()) else {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    };
    if !hp.writable {
        set_errno(m, EPERM);
        m.ret_i32(-1);
        return;
    }
    let ok = std::fs::metadata(&hp.host).and_then(|md| {
        let mut perms = md.permissions();
        perms.set_readonly(mode & 0o222 == 0);
        std::fs::set_permissions(&hp.host, perms)
    });
    match ok {
        Ok(()) => m.ret_i32(0),
        Err(_) => {
            set_errno(m, EPERM);
            m.ret_i32(-1);
        }
    }
}

fn dup2(m: &mut Machine) {
    let (old, new): (i32, i32) = m.args();
    if old == new {
        let r = if m.fw.libc.fds.contains_key(&old) || (0..3).contains(&old) { old } else { -1 };
        if r < 0 {
            set_errno(m, EBADF);
        }
        m.ret_i32(r);
        return;
    }
    let copy = match m.fw.libc.fds.get(&old) {
        Some(Fd::File(f)) => match f.try_clone() {
            Ok(c) => Fd::File(c),
            Err(_) => {
                set_errno(m, EBADF);
                m.ret_i32(-1);
                return;
            }
        },
        Some(Fd::Random) => Fd::Random,
        Some(Fd::Pipe { rx, tx, nonblocking, socket }) => Fd::Pipe { rx: *rx, tx: *tx, nonblocking: *nonblocking, socket: *socket },
        Some(Fd::Socket(_)) => m.crash("dup2 of a socket is not implemented yet"),
        None if (0..3).contains(&old) => m.crash("dup2 of a standard stream is not implemented yet"),
        None => {
            set_errno(m, EBADF);
            m.ret_i32(-1);
            return;
        }
    };
    super::posix::pipe_ref(m, &copy, 1);
    if let Some(old_fd) = m.fw.libc.fds.insert(new, copy) {
        super::posix::pipe_ref(m, &old_fd, -1);
    }
    m.ret_i32(new);
}

fn denied(m: &mut Machine) {
    set_errno(m, EPERM);
    m.ret_i32(-1);
}

fn waitpid(m: &mut Machine) {
    set_errno(m, ECHILD);
    m.ret_i32(-1);
}

fn flock(m: &mut Machine) {
    let (fd, _op): (i32, i32) = m.args();
    if m.fw.libc.fds.contains_key(&fd) {
        m.ret_i32(0);
    } else {
        set_errno(m, EBADF);
        m.ret_i32(-1);
    }
}

fn getdtablesize(m: &mut Machine) {
    m.ret_i32(256);
}

struct Account {
    name: &'static str,
    id: u32,
}

const MOBILE: Account = Account { name: "mobile", id: 501 };

fn pack_strings(m: &mut Machine, buf: GuestPtr, len: u32, strings: &[&str]) -> Option<Vec<GuestPtr>> {
    let need: u32 = strings.iter().map(|s| s.len() as u32 + 1).sum();
    if need > len {
        return None;
    }
    let mut out = Vec::new();
    let mut p = buf;
    for s in strings {
        m.mem_mut().write_cstr(p, s.as_bytes());
        out.push(p);
        p += s.len() as u32 + 1;
    }
    Some(out)
}

fn fill_passwd(m: &mut Machine, pwd: GuestPtr, buf: GuestPtr, len: u32, result: GuestPtr) {
    let home = m.fs.guest_home().to_string();
    let Some(p) = pack_strings(m, buf, len, &[MOBILE.name, "*", "", "Mobile User", &home, "/bin/sh"]) else {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(ERANGE);
        return;
    };
    let mem = m.mem_mut();
    mem.write_u32(pwd, p[0]);
    mem.write_u32(pwd + 4, p[1]);
    mem.write_u32(pwd + 8, MOBILE.id);
    mem.write_u32(pwd + 12, MOBILE.id);
    mem.write_u32(pwd + 16, 0);
    mem.write_u32(pwd + 20, p[2]);
    mem.write_u32(pwd + 24, p[3]);
    mem.write_u32(pwd + 28, p[4]);
    mem.write_u32(pwd + 32, p[5]);
    mem.write_u32(pwd + 36, 0);
    mem.write_u32(result, pwd);
    m.ret_i32(0);
}

fn static_passwd(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.posix2.passwd != 0 {
        return m.fw.libc.posix2.passwd;
    }
    let len = 64 + m.fs.guest_home().len() as u32;
    let pwd = m.alloc_static(40 + len);
    let result = m.alloc_static(4);
    fill_passwd(m, pwd, pwd + 40, len, result);
    m.fw.libc.posix2.passwd = pwd;
    pwd
}

fn getpwuid(m: &mut Machine) {
    let (uid,): (u32,) = m.args();
    let r = if uid == MOBILE.id { static_passwd(m) } else { 0 };
    m.ret_u32(r);
}

fn getpwnam(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let r = if name != 0 && m.mem().cstr(name) == MOBILE.name { static_passwd(m) } else { 0 };
    m.ret_u32(r);
}

fn truncate(m: &mut Machine) {
    let (path, len): (GuestPtr, i64) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    if len < 0 {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    let Some(hp) = m.fs.resolve(&p).filter(|h| h.host.is_file()) else {
        set_errno(m, if m.fs.is_dir(&p) { EISDIR } else { ENOENT });
        m.ret_i32(-1);
        return;
    };
    if !hp.writable {
        set_errno(m, EPERM);
        m.ret_i32(-1);
        return;
    }
    match std::fs::OpenOptions::new().write(true).open(&hp.host).and_then(|f| f.set_len(len as u64)) {
        Ok(()) => m.ret_i32(0),
        Err(_) => {
            set_errno(m, EACCES);
            m.ret_i32(-1);
        }
    }
}

fn pthread_atfork(m: &mut Machine) {
    let (prepare, parent, child): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.fw.libc.posix2.atfork.push((prepare, parent, child));
    m.ret_i32(0);
}

fn fill_group(m: &mut Machine, grp: GuestPtr, buf: GuestPtr, len: u32, result: GuestPtr) {
    if len < 4 {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(ERANGE);
        return;
    }
    let Some(p) = pack_strings(m, buf + 4, len - 4, &[MOBILE.name, "*"]) else {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(ERANGE);
        return;
    };
    let mem = m.mem_mut();
    mem.write_u32(buf, 0);
    mem.write_u32(grp, p[0]);
    mem.write_u32(grp + 4, p[1]);
    mem.write_u32(grp + 8, MOBILE.id);
    mem.write_u32(grp + 12, buf);
    mem.write_u32(result, grp);
    m.ret_i32(0);
}

fn getpwuid_r(m: &mut Machine) {
    let (uid, pwd, buf, len, result): (u32, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if uid != MOBILE.id {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(0);
        return;
    }
    fill_passwd(m, pwd, buf, len, result);
}

fn getpwnam_r(m: &mut Machine) {
    let (name, pwd, buf, len, result): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if m.mem().cstr(name) != MOBILE.name {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(0);
        return;
    }
    fill_passwd(m, pwd, buf, len, result);
}

fn getgrgid_r(m: &mut Machine) {
    let (gid, grp, buf, len, result): (u32, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if gid != MOBILE.id {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(0);
        return;
    }
    fill_group(m, grp, buf, len, result);
}

fn getgrnam_r(m: &mut Machine) {
    let (name, grp, buf, len, result): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if m.mem().cstr(name) != MOBILE.name {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(0);
        return;
    }
    fill_group(m, grp, buf, len, result);
}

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

fn getpriority(m: &mut Machine) {
    let (which, who): (i32, u32) = m.args();
    if which != 0 || (who != 0 && who != 4242) {
        set_errno(m, ESRCH);
        m.ret_i32(-1);
        return;
    }
    set_errno(m, 0);
    let r = m.fw.libc.posix2.priority;
    m.ret_i32(r);
}

fn setpriority(m: &mut Machine) {
    let (which, who, prio): (i32, u32, i32) = m.args();
    if which != 0 || (who != 0 && who != 4242) {
        set_errno(m, ESRCH);
        m.ret_i32(-1);
        return;
    }
    m.fw.libc.posix2.priority = prio.clamp(-20, 20);
    m.ret_i32(0);
}

fn getrusage(m: &mut Machine) {
    let (_who, out): (i32, GuestPtr) = m.args();
    m.mem_mut().fill(out, 0, 72);
    let t = m.now_seconds();
    m.mem_mut().write_u32(out, t as u32);
    m.mem_mut().write_u32(out + 4, (t.fract() * 1e6) as u32);
    m.ret_i32(0);
}

fn getsectbynamefromheader(m: &mut Machine) {
    let (mh, seg, sect): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let r = find_section(m, mh, seg, sect).unwrap_or(0);
    m.ret_u32(r);
}

fn getsectdatafromheader(m: &mut Machine) {
    let (mh, seg, sect, size): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    match find_section(m, mh, seg, sect) {
        Some(s) => {
            let addr = m.mem().read_u32(s + 32);
            let len = m.mem().read_u32(s + 36);
            if size != 0 {
                m.mem_mut().write_u32(size, len);
            }
            m.ret_u32(addr);
        }
        None => {
            if size != 0 {
                m.mem_mut().write_u32(size, 0);
            }
            m.ret_u32(0);
        }
    }
}

fn find_section(m: &Machine, mh: GuestPtr, seg: GuestPtr, sect: GuestPtr) -> Option<GuestPtr> {
    let segname = m.mem().cstr(seg);
    let sectname = m.mem().cstr(sect);
    let name16 = |m: &Machine, p: GuestPtr| -> String {
        let b = m.mem().bytes(p, 16);
        String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(16)]).into_owned()
    };
    let ncmds = m.mem().read_u32(mh + 16);
    let mut p = mh + 28;
    for _ in 0..ncmds {
        let cmd = m.mem().read_u32(p);
        let size = m.mem().read_u32(p + 4);
        if cmd == 1 {
            let nsects = m.mem().read_u32(p + 48);
            for i in 0..nsects {
                let s = p + 56 + i * 68;
                if name16(m, s) == sectname && name16(m, s + 16) == segname {
                    return Some(s);
                }
            }
        }
        if size == 0 {
            break;
        }
        p += size;
    }
    None
}

fn dyld_vmaddr_slide(m: &mut Machine) {
    let (_i,): (u32,) = m.args();
    m.ret_u32(0);
}

fn inet_pton(m: &mut Machine) {
    let (af, src, dst): (i32, GuestPtr, GuestPtr) = m.args();
    let text = m.mem().cstr(src);
    match af {
        2 => match text.parse::<std::net::Ipv4Addr>() {
            Ok(a) => {
                m.mem_mut().write_bytes(dst, &a.octets());
                m.ret_i32(1);
            }
            Err(_) => m.ret_i32(0),
        },
        30 => match text.parse::<std::net::Ipv6Addr>() {
            Ok(a) => {
                m.mem_mut().write_bytes(dst, &a.octets());
                m.ret_i32(1);
            }
            Err(_) => m.ret_i32(0),
        },
        _ => {
            set_errno(m, EAFNOSUPPORT);
            m.ret_i32(-1);
        }
    }
}

fn isatty(m: &mut Machine) {
    let (fd,): (i32,) = m.args();
    set_errno(m, if m.fw.libc.fds.contains_key(&fd) || (0..3).contains(&fd) { ENOTTY } else { EBADF });
    m.ret_i32(0);
}

fn not_a_tty(m: &mut Machine) {
    let (fd,): (i32,) = m.args();
    set_errno(m, if m.fw.libc.fds.contains_key(&fd) || (0..3).contains(&fd) { ENOTTY } else { EBADF });
    m.ret_i32(-1);
}

fn madvise(m: &mut Machine) {
    m.ret_i32(0);
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn langinfo_text(item: i32) -> Option<String> {
    Some(match item {
        0 => "US-ASCII".into(),
        1 => "%a %b %e %H:%M:%S %Y".into(),
        2 => "%m/%d/%y".into(),
        3 => "%H:%M:%S".into(),
        4 => "%I:%M:%S %p".into(),
        5 => "AM".into(),
        6 => "PM".into(),
        7..=13 => DAYS[(item - 7) as usize].into(),
        14..=20 => DAYS[(item - 14) as usize][..3].into(),
        21..=32 => MONTHS[(item - 21) as usize].into(),
        33..=44 => MONTHS[(item - 33) as usize][..3].into(),
        45..=49 => String::new(),
        50 => ".".into(),
        51 => String::new(),
        52 => "^[yY]".into(),
        53 => "^[nN]".into(),
        54 => "yes".into(),
        55 => "no".into(),
        56 => String::new(),
        57 => "md".into(),
        _ => return None,
    })
}

fn nl_langinfo(m: &mut Machine) {
    let (item,): (i32,) = m.args();
    if let Some(p) = m.fw.libc.posix2.langinfo.get(&item) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    let text = langinfo_text(item).unwrap_or_default();
    let p = m.alloc_static_cstr(&text);
    m.fw.libc.posix2.langinfo.insert(item, p);
    m.ret_u32(p);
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

fn sys_icache_invalidate(m: &mut Machine) {
    let (addr, len): (GuestPtr, u32) = m.args();
    if let Err(e) = m.cpu.invalidate_code(addr, len) {
        m.crash(&format!("sys_icache_invalidate failed: {e}"));
    }
}

fn sysconf(m: &mut Machine) {
    let (name,): (i32,) = m.args();
    let v: i64 = match name {
        1 => 262144,
        2 => 266,
        3 => 100,
        4 => 16,
        5 => 256,
        6 | 7 => 1,
        8 => 200112,
        15 => 2048,
        29 => 4096,
        57 | 58 => 1,
        70 | 71 => 4096,
        200 => 512 * 1024 * 1024 / 4096,
        other => m.crash(&format!("sysconf({other}) is not implemented yet")),
    };
    m.ret_i32(v as i32);
}

fn unsetenv(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let key = m.mem().cstr(name);
    if key.is_empty() || key.contains('=') {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    m.fw.libc.env.remove(&key);
    let base = m.fw.libc.environ;
    if base != 0 {
        let mut entries = Vec::new();
        let mut p = base;
        loop {
            let e = m.mem().read_u32(p);
            if e == 0 {
                break;
            }
            entries.push(e);
            p += 4;
        }
        let prefix = format!("{key}=");
        let kept: Vec<u32> = entries.iter().copied().filter(|e| !m.mem().cstr(*e).starts_with(&prefix)).collect();
        for (i, e) in kept.iter().chain(std::iter::once(&0)).enumerate() {
            m.mem_mut().write_u32(base + i as u32 * 4, *e);
        }
    }
    m.ret_i32(0);
}

fn utime(m: &mut Machine) {
    let (path, times): (GuestPtr, GuestPtr) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let Some(hp) = m.fs.resolve(&p).filter(|h| h.host.exists()) else {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    };
    let when = if times == 0 {
        std::time::SystemTime::now()
    } else {
        let secs = m.mem().read_i32(times + 4) as i64;
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs.max(0) as u64)
    };
    match std::fs::OpenOptions::new().write(true).open(&hp.host).and_then(|f| f.set_modified(when)) {
        Ok(()) => m.ret_i32(0),
        Err(_) => {
            set_errno(m, EPERM);
            m.ret_i32(-1);
        }
    }
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Enc {
    Utf8,
    Utf16 { big: bool, bom: bool },
    Utf32 { big: bool, bom: bool },
    Ucs2 { big: bool },
    Latin1,
    Ascii,
    Cp1252,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Conv {
    from: Enc,
    to: Enc,
    ignore: bool,
    translit: bool,
    wrote_bom: bool,
    read_bom: Option<bool>,
}

fn parse_enc(name: &str) -> Option<(Enc, bool, bool)> {
    let upper = name.to_ascii_uppercase();
    let (base, flags) = match upper.split_once("//") {
        Some((b, f)) => (b.to_string(), f.to_string()),
        None => (upper.clone(), String::new()),
    };
    let ignore = flags.contains("IGNORE");
    let translit = flags.contains("TRANSLIT");
    let enc = match base.as_str() {
        "UTF-8" | "UTF8" => Enc::Utf8,
        "UTF-16" | "UTF16" => Enc::Utf16 { big: true, bom: true },
        "UTF-16BE" | "UTF16BE" => Enc::Utf16 { big: true, bom: false },
        "UTF-16LE" | "UTF16LE" => Enc::Utf16 { big: false, bom: false },
        "UTF-32" | "UTF32" | "UCS-4" | "UCS4" => Enc::Utf32 { big: true, bom: true },
        "UTF-32BE" | "UTF32BE" | "UCS-4BE" => Enc::Utf32 { big: true, bom: false },
        "UTF-32LE" | "UTF32LE" | "UCS-4LE" | "WCHAR_T" | "UCS-4-INTERNAL" => Enc::Utf32 { big: false, bom: false },
        "UCS-2" | "UCS2" | "UCS-2BE" => Enc::Ucs2 { big: true },
        "UCS-2LE" | "UCS-2-INTERNAL" => Enc::Ucs2 { big: false },
        "ISO-8859-1" | "ISO8859-1" | "ISO_8859-1" | "LATIN1" | "L1" | "CP819" => Enc::Latin1,
        "ASCII" | "US-ASCII" | "ANSI_X3.4-1968" | "646" => Enc::Ascii,
        "CP1252" | "WINDOWS-1252" | "MS-ANSI" => Enc::Cp1252,
        _ => return None,
    };
    Some((enc, ignore, translit))
}

const CP1252_HIGH: [u32; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
    0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

enum Decoded {
    Char(u32, usize),
    Incomplete,
    Invalid,
    Bom(bool, usize),
}

fn decode(c: &Conv, b: &[u8]) -> Decoded {
    let rd16 = |i: usize, big: bool| if big { u16::from_be_bytes([b[i], b[i + 1]]) } else { u16::from_le_bytes([b[i], b[i + 1]]) } as u32;
    match c.from {
        Enc::Utf8 => {
            let n = match b[0] {
                0x00..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return Decoded::Invalid,
            };
            if b.len() < n {
                return Decoded::Incomplete;
            }
            match std::str::from_utf8(&b[..n]) {
                Ok(s) => Decoded::Char(s.chars().next().map(|ch| ch as u32).unwrap_or(0), n),
                Err(_) => Decoded::Invalid,
            }
        }
        Enc::Utf16 { big, bom } => {
            if b.len() < 2 {
                return Decoded::Incomplete;
            }
            let big = c.read_bom.unwrap_or(big);
            if bom && c.read_bom.is_none() {
                match (b[0], b[1]) {
                    (0xfe, 0xff) => return Decoded::Bom(true, 2),
                    (0xff, 0xfe) => return Decoded::Bom(false, 2),
                    _ => {}
                }
            }
            let u = rd16(0, big);
            if (0xd800..0xdc00).contains(&u) {
                if b.len() < 4 {
                    return Decoded::Incomplete;
                }
                let l = rd16(2, big);
                if !(0xdc00..0xe000).contains(&l) {
                    return Decoded::Invalid;
                }
                return Decoded::Char(0x10000 + ((u - 0xd800) << 10) + (l - 0xdc00), 4);
            }
            if (0xdc00..0xe000).contains(&u) {
                return Decoded::Invalid;
            }
            Decoded::Char(u, 2)
        }
        Enc::Utf32 { big, bom } => {
            if b.len() < 4 {
                return Decoded::Incomplete;
            }
            let big = c.read_bom.unwrap_or(big);
            let v = if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) };
            if bom && c.read_bom.is_none() {
                if v == 0xfeff {
                    return Decoded::Bom(big, 4);
                }
                if v == 0xfffe0000 {
                    return Decoded::Bom(!big, 4);
                }
            }
            if char::from_u32(v).is_none() {
                return Decoded::Invalid;
            }
            Decoded::Char(v, 4)
        }
        Enc::Ucs2 { big } => {
            if b.len() < 2 {
                return Decoded::Incomplete;
            }
            let u = rd16(0, big);
            if (0xd800..0xe000).contains(&u) {
                return Decoded::Invalid;
            }
            Decoded::Char(u, 2)
        }
        Enc::Latin1 => Decoded::Char(b[0] as u32, 1),
        Enc::Ascii => {
            if b[0] < 0x80 {
                Decoded::Char(b[0] as u32, 1)
            } else {
                Decoded::Invalid
            }
        }
        Enc::Cp1252 => match b[0] {
            0x80..=0x9f => match CP1252_HIGH[(b[0] - 0x80) as usize] {
                0 => Decoded::Invalid,
                v => Decoded::Char(v, 1),
            },
            x => Decoded::Char(x as u32, 1),
        },
    }
}

fn encode(enc: Enc, ch: u32, bom_needed: bool) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    match enc {
        Enc::Utf8 => out.extend_from_slice(char::from_u32(ch)?.to_string().as_bytes()),
        Enc::Utf16 { big, .. } => {
            if bom_needed {
                out.extend_from_slice(&[0xfe, 0xff]);
            }
            let mut buf = [0u16; 2];
            for u in char::from_u32(ch)?.encode_utf16(&mut buf) {
                out.extend_from_slice(&if big { u.to_be_bytes() } else { u.to_le_bytes() });
            }
        }
        Enc::Utf32 { big, .. } => {
            if bom_needed {
                out.extend_from_slice(&0xfeffu32.to_be_bytes());
            }
            out.extend_from_slice(&if big { ch.to_be_bytes() } else { ch.to_le_bytes() });
        }
        Enc::Ucs2 { big } => {
            if ch > 0xffff {
                return None;
            }
            out.extend_from_slice(&if big { (ch as u16).to_be_bytes() } else { (ch as u16).to_le_bytes() });
        }
        Enc::Latin1 => out.push(u8::try_from(ch).ok()?),
        Enc::Ascii => out.push(u8::try_from(ch).ok().filter(|b| *b < 0x80)?),
        Enc::Cp1252 => {
            if ch < 0x80 || (0xa0..0x100).contains(&ch) {
                out.push(ch as u8);
            } else {
                let i = CP1252_HIGH.iter().position(|v| *v == ch && ch != 0)?;
                out.push(0x80 + i as u8);
            }
        }
    }
    Some(out)
}

fn iconv_open(m: &mut Machine) {
    let (to, from): (GuestPtr, GuestPtr) = m.args();
    let to_name = m.mem().cstr(to);
    let from_name = m.mem().cstr(from);
    let (Some((t, ignore, translit)), Some((f, _, _))) = (parse_enc(&to_name), parse_enc(&from_name)) else {
        set_errno(m, EINVAL);
        m.ret_u32(u32::MAX);
        return;
    };
    let h = m.heap.alloc(4);
    m.fw.libc.posix2.convs.insert(h, Conv { from: f, to: t, ignore, translit, wrote_bom: false, read_bom: None });
    m.ret_u32(h);
}

fn iconv_close(m: &mut Machine) {
    let (cd,): (GuestPtr,) = m.args();
    if m.fw.libc.posix2.convs.remove(&cd).is_some() {
        m.heap.free(cd);
        m.ret_i32(0);
    } else {
        set_errno(m, EBADF);
        m.ret_i32(-1);
    }
}

fn iconv(m: &mut Machine) {
    let (cd, inbuf, inleft, outbuf, outleft): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if !m.fw.libc.posix2.convs.contains_key(&cd) {
        set_errno(m, EBADF);
        m.ret_u32(u32::MAX);
        return;
    }
    if inbuf == 0 || m.mem().read_u32(inbuf) == 0 {
        let conv = m.fw.libc.posix2.convs.get_mut(&cd).expect("conv");
        conv.wrote_bom = false;
        conv.read_bom = None;
        m.ret_u32(0);
        return;
    }
    let mut inp = m.mem().read_u32(inbuf);
    let mut ileft = m.mem().read_u32(inleft);
    let mut outp = if outbuf == 0 { 0 } else { m.mem().read_u32(outbuf) };
    let mut oleft = if outleft == 0 { 0 } else { m.mem().read_u32(outleft) };
    let mut irreversible = 0u32;
    let mut error = 0;
    while ileft > 0 {
        let avail = m.mem().bytes(inp, ileft.min(8)).to_vec();
        let conv = m.fw.libc.posix2.convs.get_mut(&cd).expect("conv");
        let (ch, used) = match decode(conv, &avail) {
            Decoded::Bom(big, n) => {
                conv.read_bom = Some(big);
                inp += n as u32;
                ileft -= n as u32;
                continue;
            }
            Decoded::Char(ch, n) => (ch, n),
            Decoded::Incomplete => {
                error = EINVAL;
                break;
            }
            Decoded::Invalid => {
                if conv.ignore {
                    inp += 1;
                    ileft -= 1;
                    irreversible += 1;
                    continue;
                }
                error = EILSEQ;
                break;
            }
        };
        let bom_needed = matches!(conv.to, Enc::Utf16 { bom: true, .. } | Enc::Utf32 { bom: true, .. }) && !conv.wrote_bom;
        let bytes = match encode(conv.to, ch, bom_needed) {
            Some(b) => b,
            None if conv.translit => {
                irreversible += 1;
                encode(conv.to, '?' as u32, bom_needed).unwrap_or_default()
            }
            None if conv.ignore => {
                irreversible += 1;
                inp += used as u32;
                ileft -= used as u32;
                continue;
            }
            None => {
                error = EILSEQ;
                break;
            }
        };
        if bytes.len() as u32 > oleft {
            error = E2BIG;
            break;
        }
        if bom_needed {
            m.fw.libc.posix2.convs.get_mut(&cd).expect("conv").wrote_bom = true;
        }
        m.mem_mut().write_bytes(outp, &bytes);
        outp += bytes.len() as u32;
        oleft -= bytes.len() as u32;
        inp += used as u32;
        ileft -= used as u32;
    }
    m.mem_mut().write_u32(inbuf, inp);
    m.mem_mut().write_u32(inleft, ileft);
    if outbuf != 0 {
        m.mem_mut().write_u32(outbuf, outp);
    }
    if outleft != 0 {
        m.mem_mut().write_u32(outleft, oleft);
    }
    if error != 0 {
        set_errno(m, error);
        m.ret_u32(u32::MAX);
    } else {
        m.ret_u32(irreversible);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_vasprintf", vasprintf),
    ("_bcopy", bcopy),
    ("_chmod", chmod),
    ("_dup2", dup2),
    ("_execv", denied),
    ("_execve", denied),
    ("_fork", denied),
    ("_waitpid", waitpid),
    ("_flock", flock),
    ("_getdtablesize", getdtablesize),
    ("_getpwuid", getpwuid),
    ("_getpwnam", getpwnam),
    ("_truncate", truncate),
    ("_pthread_atfork", pthread_atfork),
    ("_execl", denied),
    ("_execlp", denied),
    ("_execvp", denied),
    ("_getpwuid_r", getpwuid_r),
    ("_getpwnam_r", getpwnam_r),
    ("_getgrgid_r", getgrgid_r),
    ("_getgrnam_r", getgrnam_r),
    ("_getnameinfo", getnameinfo),
    ("_getprotobyname", getprotobyname),
    ("_getpriority", getpriority),
    ("_setpriority", setpriority),
    ("_getrusage", getrusage),
    ("_getsectbynamefromheader", getsectbynamefromheader),
    ("_getsectdatafromheader", getsectdatafromheader),
    ("__dyld_get_image_vmaddr_slide", dyld_vmaddr_slide),
    ("_inet_pton", inet_pton),
    ("_isatty", isatty),
    ("_tcgetattr", not_a_tty),
    ("_tcsetattr", not_a_tty),
    ("_tcflush", not_a_tty),
    ("_madvise", madvise),
    ("_nl_langinfo", nl_langinfo),
    ("_pthread_kill", pthread_kill),
    ("_sendmsg", sendmsg),
    ("_recvmsg", recvmsg),
    ("_sys_icache_invalidate", sys_icache_invalidate),
    ("_sysconf", sysconf),
    ("_unsetenv", unsetenv),
    ("_utime", utime),
    ("_iconv_open", iconv_open),
    ("_iconv", iconv),
    ("_iconv_close", iconv_close),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn getpwuid_and_getpwnam_describe_the_mobile_user() {
        let mut b = Bench::new();
        let home = b.fs.guest_home().to_string();
        let pw = b.call_u32("_getpwuid", &[501]);
        assert_ne!(pw, 0);
        assert_eq!(b.read_cstr(b.read_u32(pw)), "mobile");
        assert_eq!(b.read_u32(pw + 8), 501);
        assert_eq!(b.read_u32(pw + 12), 501);
        assert_eq!(b.read_cstr(b.read_u32(pw + 28)), home);
        assert_eq!(b.read_cstr(b.read_u32(pw + 32)), "/bin/sh");
        assert_eq!(b.call_u32("_getpwuid", &[0]), 0);
        let name = b.cstr("mobile");
        assert_eq!(b.call_u32("_getpwnam", &[name]), pw);
        let other = b.cstr("root");
        assert_eq!(b.call_u32("_getpwnam", &[other]), 0);
        let uid = b.call_u32("_getuid", &[]);
        assert_eq!(b.call_u32("_getpwuid", &[uid]), pw);
    }

    #[test]
    fn truncate_and_valloc() {
        let mut b = Bench::new();
        let home = b.fs.guest_home().to_string();
        let path = b.cstr(&format!("{home}/Documents/t.bin"));
        let mode = b.cstr("w");
        let f = b.call_u32("_fopen", &[path, mode]);
        assert_ne!(f, 0);
        let data = b.bytes(&[7u8; 100]);
        b.call_u32("_fwrite", &[data, 1, 100, f]);
        b.call_u32("_fclose", &[f]);
        assert_eq!(b.call_u32("_truncate", &[path, 10, 0]), 0);
        let host = b.fs.resolve(&format!("{home}/Documents/t.bin")).expect("resolved").host;
        assert_eq!(std::fs::metadata(&host).expect("file").len(), 10);
        let missing = b.cstr(&format!("{home}/Documents/none.bin"));
        assert_eq!(b.call_u32("_truncate", &[missing, 0, 0]) as i32, -1);
        for size in [1, 100, 5000, 70000] {
            let p = b.call_u32("_valloc", &[size]);
            assert_eq!(p % 4096, 0);
            assert!(b.call_u32("_malloc_size", &[p]) >= size);
            b.call_u32("_free", &[p]);
        }
        let mask = crate::dyld::resolve_symbol(&mut b.m, "_vm_page_mask").expect("vm_page_mask");
        assert_eq!(b.read_u32(mask), 4095);
    }
}
