use super::posix::{Fd, SocketState};
use super::set_errno;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const ENOENT: i32 = 2;
const EPERM: i32 = 1;
const EINVAL: i32 = 22;
const ENOTSOCK: i32 = 38;
const ENOTCONN: i32 = 57;
const EAGAIN: i32 = 35;

fn overflow(m: &mut Machine, what: &str) -> ! {
    m.crash(&format!("{what}: buffer overflow detected (__chk failure)"))
}

fn strcpy_chk(m: &mut Machine) {
    let (dst, src, size): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = m.mem().cstr_bytes(src).to_vec();
    if bytes.len() as u32 + 1 > size {
        overflow(m, "__strcpy_chk");
    }
    m.mem_mut().write_cstr(dst, &bytes);
    m.ret_u32(dst);
}

fn strncpy_chk(m: &mut Machine) {
    let (dst, src, n, size): (GuestPtr, GuestPtr, u32, u32) = m.args();
    if n > size {
        overflow(m, "__strncpy_chk");
    }
    let bytes = m.mem().cstr_bytes(src).to_vec();
    let k = (bytes.len() as u32).min(n);
    m.mem_mut().write_bytes(dst, &bytes[..k as usize]);
    if k < n {
        m.mem_mut().fill(dst + k, 0, n - k);
    }
    m.ret_u32(dst);
}

fn strncat_chk(m: &mut Machine) {
    let (dst, src, n, size): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let cur = m.mem().cstr_len(dst);
    let bytes = m.mem().cstr_bytes(src).to_vec();
    let k = (bytes.len() as u32).min(n);
    if cur + k + 1 > size {
        overflow(m, "__strncat_chk");
    }
    m.mem_mut().write_bytes(dst + cur, &bytes[..k as usize]);
    m.mem_mut().write_u8(dst + cur + k, 0);
    m.ret_u32(dst);
}

fn strcoll(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    let x = m.mem().cstr_bytes(a).to_vec();
    let y = m.mem().cstr_bytes(b).to_vec();
    let r = match x.cmp(&y) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    m.ret_i32(r);
}

fn difftime(m: &mut Machine) {
    let (a, b): (i32, i32) = m.args();
    m.ret_f64(a as f64 - b as f64);
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn strftime_into(f: &[i32; 9], fmt: &[u8], zone: &str) -> Vec<u8> {
    let (sec, min, hour, mday, mon, year, wday, yday) = (f[0], f[1], f[2], f[3], f[4], f[5] + 1900, f[6], f[7]);
    let wd = DAYS[wday.rem_euclid(7) as usize];
    let mn = MONTHS[mon.rem_euclid(12) as usize];
    let h12 = if hour % 12 == 0 { 12 } else { hour % 12 };
    let mut out = String::new();
    let mut i = 0;
    while i < fmt.len() {
        let c = fmt[i];
        i += 1;
        if c != b'%' || i >= fmt.len() {
            out.push(c as char);
            continue;
        }
        let mut k = fmt[i];
        i += 1;
        if (k == b'E' || k == b'O') && i < fmt.len() {
            k = fmt[i];
            i += 1;
        }
        let piece = match k {
            b'a' => wd[..3].to_string(),
            b'A' => wd.to_string(),
            b'b' | b'h' => mn[..3].to_string(),
            b'B' => mn.to_string(),
            b'c' => format!("{} {} {:2} {:02}:{:02}:{:02} {}", &wd[..3], &mn[..3], mday, hour, min, sec, year),
            b'C' => format!("{:02}", year / 100),
            b'd' => format!("{mday:02}"),
            b'D' => format!("{:02}/{:02}/{:02}", mon + 1, mday, year % 100),
            b'e' => format!("{mday:2}"),
            b'F' => format!("{year}-{:02}-{mday:02}", mon + 1),
            b'H' => format!("{hour:02}"),
            b'I' => format!("{h12:02}"),
            b'j' => format!("{:03}", yday + 1),
            b'k' => format!("{hour:2}"),
            b'l' => format!("{h12:2}"),
            b'm' => format!("{:02}", mon + 1),
            b'M' => format!("{min:02}"),
            b'n' => "\n".to_string(),
            b'p' => (if hour < 12 { "AM" } else { "PM" }).to_string(),
            b'r' => format!("{h12:02}:{min:02}:{sec:02} {}", if hour < 12 { "AM" } else { "PM" }),
            b'R' => format!("{hour:02}:{min:02}"),
            b'S' => format!("{sec:02}"),
            b't' => "\t".to_string(),
            b'T' | b'X' => format!("{hour:02}:{min:02}:{sec:02}"),
            b'u' => format!("{}", if wday == 0 { 7 } else { wday }),
            b'w' => format!("{wday}"),
            b'x' => format!("{:02}/{:02}/{:02}", mon + 1, mday, year % 100),
            b'y' => format!("{:02}", year % 100),
            b'Y' => format!("{year}"),
            b'z' => "+0000".to_string(),
            b'Z' => zone.to_string(),
            b'U' => format!("{:02}", (yday + 7 - wday) / 7),
            b'W' => format!("{:02}", (yday + 7 - (wday + 6) % 7) / 7),
            b'G' => format!("{year}"),
            b'g' => format!("{:02}", year % 100),
            b'V' => {
                let wdm = (wday + 6) % 7;
                let w = (yday - wdm + 10) / 7;
                format!("{:02}", w.max(1))
            }
            b's' => {
                let days = crate::libc::time::days_from_civil(year as i64, mon as i64 + 1, mday as i64);
                format!("{}", days * 86400 + hour as i64 * 3600 + min as i64 * 60 + sec as i64)
            }
            b'%' => "%".to_string(),
            other => format!("%{}", other as char),
        };
        out.push_str(&piece);
    }
    out.into_bytes()
}

fn strftime(m: &mut Machine) {
    let (buf, max, fmt, tm): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let mut f = [0i32; 9];
    for (i, v) in f.iter_mut().enumerate() {
        *v = m.mem().read_i32(tm + i as u32 * 4);
    }
    let zp = m.mem().read_u32(tm + 40);
    let zone = if zp == 0 { "UTC".to_string() } else { m.mem().cstr(zp) };
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let out = strftime_into(&f, &fmt, &zone);
    if out.len() as u32 + 1 > max {
        m.ret_u32(0);
        return;
    }
    m.mem_mut().write_cstr(buf, &out);
    m.ret_u32(out.len() as u32);
}

fn tmpnam(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    m.fw.libc.extra_tmp_counter += 1;
    let name = format!("{}/tmp/tmp.{:06}.{}", m.fs.guest_home(), m.fw.libc.extra_tmp_counter, std::process::id() % 100000);
    let out = if buf != 0 {
        buf
    } else {
        if m.fw.libc.extra_tmp_buf == 0 {
            m.fw.libc.extra_tmp_buf = m.alloc_static(1024);
        }
        m.fw.libc.extra_tmp_buf
    };
    m.mem_mut().write_cstr(out, name.as_bytes());
    m.ret_u32(out);
}

fn statfs(m: &mut Machine) {
    let (path, buf): (GuestPtr, GuestPtr) = m.args();
    let Some(p) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    if !m.fs.resolve(&p).is_some_and(|h| h.host.exists()) {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    }
    write_statfs(m, buf, "hfs", "/private/var", "/dev/disk0s2s1", 0x0000_1000);
    m.ret_i32(0);
}

const STATFS_SIZE: u32 = 2168;

fn write_statfs(m: &mut Machine, buf: GuestPtr, kind: &str, on: &str, from: &str, flags: u32) {
    let block = 4096u32;
    let (total_bytes, free_bytes) = crate::foundation::fileman::filesystem_sizes();
    let total = total_bytes / block as u64;
    let free = free_bytes / block as u64;
    let mem = m.mem_mut();
    mem.fill(buf, 0, STATFS_SIZE);
    mem.write_u32(buf, block);
    mem.write_u32(buf + 4, 1 << 20);
    mem.write_u64(buf + 8, total);
    mem.write_u64(buf + 16, free);
    mem.write_u64(buf + 24, free);
    mem.write_u64(buf + 32, 1 << 22);
    mem.write_u64(buf + 40, 1 << 21);
    mem.write_u32(buf + 48, 0x0100_0004);
    mem.write_u32(buf + 52, 17);
    mem.write_u32(buf + 56, 501);
    mem.write_u32(buf + 60, 17);
    mem.write_u32(buf + 64, flags);
    mem.write_cstr(buf + 72, kind.as_bytes());
    mem.write_cstr(buf + 88, on.as_bytes());
    mem.write_cstr(buf + 1112, from.as_bytes());
}

const MOUNTS: [(&str, &str, &str, u32); 3] = [("hfs", "/", "/dev/disk0s1s1", 0x0000_5001), ("devfs", "/dev", "devfs", 0x0000_1010), ("hfs", "/private/var", "/dev/disk0s2s1", 0x0000_1000)];

fn getfsstat(m: &mut Machine) {
    let (buf, size, _mode): (GuestPtr, i32, i32) = m.args();
    if buf == 0 {
        m.ret_i32(MOUNTS.len() as i32);
        return;
    }
    let n = ((size.max(0) as u32 / STATFS_SIZE) as usize).min(MOUNTS.len());
    for (i, (kind, on, from, flags)) in MOUNTS.iter().take(n).enumerate() {
        write_statfs(m, buf + i as u32 * STATFS_SIZE, kind, on, from, *flags);
    }
    m.ret_i32(n as i32);
}

fn setxattr(m: &mut Machine) {
    let (path, name, value, size, _pos, _opts): (GuestPtr, GuestPtr, GuestPtr, u32, u32, i32) = m.args();
    let Some(p) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    if !m.fs.resolve(&p).is_some_and(|h| h.host.exists()) {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    }
    let n = m.mem().cstr(name);
    let v = m.mem().bytes(value, size).to_vec();
    m.fw.libc.xattrs.insert((p, n), v);
    m.ret_i32(0);
}

fn getxattr(m: &mut Machine) {
    let (path, name, value, size, _pos, _opts): (GuestPtr, GuestPtr, GuestPtr, u32, u32, i32) = m.args();
    let Some(p) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let n = m.mem().cstr(name);
    let Some(v) = m.fw.libc.xattrs.get(&(p, n)).cloned() else {
        set_errno(m, 93);
        m.ret_i32(-1);
        return;
    };
    if value != 0 {
        if (size as usize) < v.len() {
            set_errno(m, 34);
            m.ret_i32(-1);
            return;
        }
        m.mem_mut().write_bytes(value, &v);
    }
    m.ret_i32(v.len() as i32);
}

fn removexattr(m: &mut Machine) {
    let (path, name, _opts): (GuestPtr, GuestPtr, i32) = m.args();
    let Some(p) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let n = m.mem().cstr(name);
    if m.fw.libc.xattrs.remove(&(p, n)).is_some() {
        m.ret_i32(0);
    } else {
        set_errno(m, 93);
        m.ret_i32(-1);
    }
}

fn perror(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let e = super::errno(m);
    let text = super::string::strerror_text(e);
    let prefix = if s == 0 { String::new() } else { m.mem().cstr(s) };
    let line = if prefix.is_empty() { format!("{text}\n") } else { format!("{prefix}: {text}\n") };
    super::write_stderr(line.as_bytes());
}

fn system(m: &mut Machine) {
    let (cmd,): (GuestPtr,) = m.args();
    if cmd == 0 {
        m.ret_i32(0);
        return;
    }
    set_errno(m, EPERM);
    m.ret_i32(-1);
}

fn srandomdev(m: &mut Machine) {
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() ^ d.as_secs() as u32).unwrap_or(1);
    super::set_rand_seed(m, seed | 1);
}

fn lrintf(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    let r = v.round_ties_even();
    m.ret_i32(r as i32);
}

fn lrint(m: &mut Machine) {
    let (v,): (f64,) = m.args();
    m.ret_i32(v.round_ties_even() as i32);
}

fn sinhf(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    m.ret_f32(v.sinh());
}

fn coshf(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    m.ret_f32(v.cosh());
}

fn tanhf(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    m.ret_f32(v.tanh());
}

fn parse_ipv4(s: &str) -> Option<u32> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut nums = Vec::new();
    for p in &parts {
        let v = if let Some(h) = p.strip_prefix("0x").or_else(|| p.strip_prefix("0X")) {
            u32::from_str_radix(h, 16).ok()?
        } else if p.len() > 1 && p.starts_with('0') {
            u32::from_str_radix(&p[1..], 8).ok()?
        } else {
            p.parse::<u32>().ok()?
        };
        nums.push(v);
    }
    let r = match nums.len() {
        1 => nums[0],
        2 if nums[0] < 256 && nums[1] < (1 << 24) => (nums[0] << 24) | nums[1],
        3 if nums[0] < 256 && nums[1] < 256 && nums[2] < (1 << 16) => (nums[0] << 24) | (nums[1] << 16) | nums[2],
        4 if nums.iter().all(|v| *v < 256) => (nums[0] << 24) | (nums[1] << 16) | (nums[2] << 8) | nums[3],
        _ => return None,
    };
    Some(r)
}

fn inet_addr(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let t = m.mem().cstr(s);
    let r = parse_ipv4(t.trim()).map(|v| v.to_be()).unwrap_or(u32::MAX);
    m.ret_u32(r);
}

fn inet_aton(m: &mut Machine) {
    let (s, out): (GuestPtr, GuestPtr) = m.args();
    let t = m.mem().cstr(s);
    match parse_ipv4(t.trim()) {
        Some(v) => {
            if out != 0 {
                m.mem_mut().write_u32(out, v.to_be());
            }
            m.ret_i32(1);
        }
        None => m.ret_i32(0),
    }
}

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

fn freopen(m: &mut Machine) {
    let (path, mode, f): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if path == 0 {
        m.crash("freopen with a NULL path (mode change) is not implemented yet");
    }
    let Some(p) = super::user_path(m, path) else {
        m.ret_u32(0);
        return;
    };
    let mode = m.mem().cstr(mode);
    let Some(flags) = super::stdio::parse_mode(&mode) else {
        set_errno(m, EINVAL);
        m.ret_u32(0);
        return;
    };
    match super::stdio::open_host(m, &p, &flags) {
        Ok(file) => {
            super::stdio::replace_stream(m, f, file);
            m.ret_u32(f);
        }
        Err(e) => {
            set_errno(m, e);
            m.ret_u32(0);
        }
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("___strcpy_chk", strcpy_chk),
    ("___strncpy_chk", strncpy_chk),
    ("___strncat_chk", strncat_chk),
    ("_strcoll", strcoll),
    ("_difftime", difftime),
    ("_strftime", strftime),
    ("_tmpnam", tmpnam),
    ("_statfs", statfs),
    ("_getfsstat", getfsstat),
    ("_setxattr", setxattr),
    ("_getxattr", getxattr),
    ("_removexattr", removexattr),
    ("_perror", perror),
    ("_system", system),
    ("_srandomdev", srandomdev),
    ("_lrintf", lrintf),
    ("_lrint", lrint),
    ("_sinhf", sinhf),
    ("_coshf", coshf),
    ("_tanhf", tanhf),
    ("_inet_addr", inet_addr),
    ("_inet_aton", inet_aton),
    ("_getifaddrs", getifaddrs),
    ("_freeifaddrs", freeifaddrs),
    ("_bind", bind),
    ("_listen", listen),
    ("_accept", accept),
    ("_send", send),
    ("_recv", recv),
    ("_freopen", freopen),
];
