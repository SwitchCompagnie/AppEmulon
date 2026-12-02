use super::posix::{alloc_fd, Fd};
use super::{set_errno, user_path};
use crate::abi::VaList;
use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const ENOENT: i32 = 2;
const EBADF: i32 = 9;
const EACCES: i32 = 13;
const EEXIST: i32 = 17;
const ENOTDIR: i32 = 20;
const EINVAL: i32 = 22;
const EAGAIN: i32 = 35;
const ENOTSOCK: i32 = 38;
const ENETUNREACH: i32 = 51;
const ENOTCONN: i32 = 57;
const ENOTEMPTY: i32 = 66;
const EAI_NONAME: i32 = 8;
const DIRENT_SIZE: u32 = 1048;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DirStream {
    names: Vec<(String, u8)>,
    pos: usize,
    entry: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    dirs: HashMap<GuestPtr, DirStream>,
    named_sems: HashMap<String, GuestPtr>,
    sem_values: HashMap<GuestPtr, i64>,
    handlers: HashMap<i32, [u32; 3]>,
    pub fault_streak: (u32, u32),
    pub sigreturn: GuestPtr,
    pub signal_frames: Vec<(u32, GuestPtr)>,
    pub addrinfos: HashMap<GuestPtr, Vec<GuestPtr>>,
    arch_info: GuestPtr,
}

fn opendir(m: &mut Machine) {
    let (path,): (GuestPtr,) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_u32(0);
        return;
    };
    if !m.fs.is_dir(&p) {
        let exists = m.fs.resolve(&p).is_some_and(|h| h.host.exists());
        set_errno(m, if exists { ENOTDIR } else { ENOENT });
        m.ret_u32(0);
        return;
    }
    let mut names: Vec<(String, u8)> = vec![(".".into(), 4), ("..".into(), 4)];
    if let Some(hp) = m.fs.resolve(&p) {
        if let Ok(rd) = std::fs::read_dir(&hp.host) {
            let mut v: Vec<(String, u8)> = rd.flatten().map(|e| (crate::fs::guest_name(&e.file_name().to_string_lossy()), if e.path().is_dir() { 4 } else { 8 })).collect();
            v.sort();
            names.extend(v);
        }
    }
    if let Some(b) = m.fs.bundle_in(&p) {
        if !names.iter().any(|(n, _)| *n == b) {
            names.push((b, 4));
        }
    }
    for l in m.fs.links_in(&p) {
        names.push((l, 10));
    }
    let d = m.heap.alloc(16);
    let entry = m.heap.alloc(DIRENT_SIZE);
    m.fw.libc.extra2.dirs.insert(d, DirStream { names, pos: 0, entry });
    m.ret_u32(d);
}

fn fill_dirent(m: &mut Machine, out: GuestPtr, name: &str, kind: u8, index: usize) {
    m.mem_mut().fill(out, 0, DIRENT_SIZE);
    let bytes = name.as_bytes();
    let n = bytes.len().min(1023);
    let mem = m.mem_mut();
    mem.write_u64(out, index as u64 + 2);
    mem.write_u64(out + 8, index as u64 + 1);
    mem.write_u16(out + 16, DIRENT_SIZE as u16);
    mem.write_u16(out + 18, n as u16);
    mem.write_u8(out + 20, kind);
    mem.write_bytes(out + 21, &bytes[..n]);
}

fn next_entry(m: &mut Machine, d: GuestPtr) -> Option<Option<(String, u8, usize)>> {
    let s = m.fw.libc.extra2.dirs.get_mut(&d)?;
    let r = s.names.get(s.pos).cloned().map(|(n, k)| (n, k, s.pos));
    if r.is_some() {
        s.pos += 1;
    }
    Some(r)
}

fn readdir(m: &mut Machine) {
    let (d,): (GuestPtr,) = m.args();
    match next_entry(m, d) {
        None => {
            set_errno(m, EBADF);
            m.ret_u32(0);
        }
        Some(None) => m.ret_u32(0),
        Some(Some((name, kind, i))) => {
            let out = m.fw.libc.extra2.dirs[&d].entry;
            fill_dirent(m, out, &name, kind, i);
            m.ret_u32(out);
        }
    }
}

fn readdir_r(m: &mut Machine) {
    let (d, entry, result): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    match next_entry(m, d) {
        None => m.ret_i32(EBADF),
        Some(None) => {
            m.mem_mut().write_u32(result, 0);
            m.ret_i32(0);
        }
        Some(Some((name, kind, i))) => {
            fill_dirent(m, entry, &name, kind, i);
            m.mem_mut().write_u32(result, entry);
            m.ret_i32(0);
        }
    }
}

fn rewinddir(m: &mut Machine) {
    let (d,): (GuestPtr,) = m.args();
    if let Some(s) = m.fw.libc.extra2.dirs.get_mut(&d) {
        s.pos = 0;
    }
}

fn closedir(m: &mut Machine) {
    let (d,): (GuestPtr,) = m.args();
    match m.fw.libc.extra2.dirs.remove(&d) {
        Some(s) => {
            m.heap.free(s.entry);
            m.heap.free(d);
            m.ret_i32(0);
        }
        None => {
            set_errno(m, EBADF);
            m.ret_i32(-1);
        }
    }
}

fn rmdir(m: &mut Machine) {
    let (path,): (GuestPtr,) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let r = match m.fs.resolve(&p) {
        Some(hp) if !hp.writable => Err(EACCES),
        Some(hp) if !hp.host.exists() => Err(ENOENT),
        Some(hp) if !hp.host.is_dir() => Err(ENOTDIR),
        Some(hp) => {
            if std::fs::read_dir(&hp.host).map(|mut d| d.next().is_some()).unwrap_or(false) {
                Err(ENOTEMPTY)
            } else {
                std::fs::remove_dir(&hp.host).map_err(|_| EACCES)
            }
        }
        None => Err(ENOENT),
    };
    match r {
        Ok(()) => m.ret_i32(0),
        Err(e) => {
            set_errno(m, e);
            m.ret_i32(-1);
        }
    }
}

fn symlink(m: &mut Machine) {
    let (target, path): (GuestPtr, GuestPtr) = m.args();
    let t = m.mem().cstr(target);
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    if m.fs.add_link(&p, &t) {
        m.ret_i32(0);
    } else {
        let exists = m.fs.link_target(&p).is_some() || m.fs.resolve(&p).is_some_and(|h| h.host.exists());
        set_errno(m, if exists { EEXIST } else { EACCES });
        m.ret_i32(-1);
    }
}

fn file_of(m: &mut Machine, fd: i32) -> Option<&mut std::fs::File> {
    match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::File(f)) => Some(f),
        _ => None,
    }
}

fn fsync(m: &mut Machine) {
    let (fd,): (i32,) = m.args();
    match file_of(m, fd) {
        Some(f) => {
            let ok = f.sync_all().is_ok();
            m.ret_i32(if ok { 0 } else { -1 });
        }
        None => {
            set_errno(m, EBADF);
            m.ret_i32(-1);
        }
    }
}

fn ftruncate(m: &mut Machine) {
    let (fd, len): (i32, i64) = m.args();
    if len < 0 {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    match file_of(m, fd) {
        Some(f) => {
            let ok = f.set_len(len as u64).is_ok();
            if !ok {
                set_errno(m, EINVAL);
            }
            m.ret_i32(if ok { 0 } else { -1 });
        }
        None => {
            set_errno(m, EBADF);
            m.ret_i32(-1);
        }
    }
}

fn mkstemp(m: &mut Machine) {
    m.cpu.set_reg(1, 0);
    mkstemps(m);
}

fn mkstemps(m: &mut Machine) {
    let (template, suffix): (GuestPtr, i32) = m.args();
    let t = m.mem().cstr(template);
    let suffix = suffix.max(0) as usize;
    let bytes = t.as_bytes();
    if bytes.len() < suffix + 6 {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    let end = bytes.len() - suffix;
    let mut start = end;
    while start > 0 && bytes[start - 1] == b'X' {
        start -= 1;
    }
    if end - start < 6 {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    let alphabet = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    for attempt in 0..100u32 {
        let mut name = bytes.to_vec();
        let mut seed = (m.now_seconds() * 1e9) as u64 ^ ((attempt as u64) << 32) ^ template as u64;
        for c in name.iter_mut().take(end).skip(start) {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *c = alphabet[(seed >> 33) as usize % alphabet.len()];
        }
        let path = String::from_utf8_lossy(&name).into_owned();
        let Some(hp) = m.fs.resolve(&path) else {
            set_errno(m, ENOENT);
            m.ret_i32(-1);
            return;
        };
        if !hp.writable {
            set_errno(m, EACCES);
            m.ret_i32(-1);
            return;
        }
        match std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&hp.host) {
            Ok(file) => {
                m.mem_mut().write_bytes(template, &name);
                let fd = alloc_fd(m, Fd::File(file));
                m.ret_i32(fd);
                return;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                set_errno(m, ENOENT);
                m.ret_i32(-1);
                return;
            }
        }
    }
    set_errno(m, EEXIST);
    m.ret_i32(-1);
}

fn statvfs(m: &mut Machine) {
    let (path, out): (GuestPtr, GuestPtr) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    if !m.fs.is_dir(&p) && !m.fs.resolve(&p).is_some_and(|h| h.host.exists()) {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    }
    let (total, free) = crate::foundation::fileman::filesystem_sizes();
    let words = [4096u32, 4096, (total / 4096) as u32, (free / 4096) as u32, (free / 4096) as u32, 1_000_000, 900_000, 900_000, 0x0100_0004, 0, 255];
    for (i, w) in words.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *w);
    }
    m.ret_i32(0);
}

fn asprintf(m: &mut Machine) {
    let (ret, fmt, mut va): (GuestPtr, GuestPtr, VaList) = m.args();
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let out = super::printf::format(m, &f, &mut va, false);
    let p = m.heap.alloc(out.len() as u32 + 1);
    m.mem_mut().write_bytes(p, &out);
    m.mem_mut().write_u8(p + out.len() as u32, 0);
    m.mem_mut().write_u32(ret, p);
    m.ret_i32(out.len() as i32);
}

fn getpagesize(m: &mut Machine) {
    m.ret_u32(4096);
}

fn getgid(m: &mut Machine) {
    m.ret_u32(501);
}

fn sched_priority_max(m: &mut Machine) {
    let (_policy,): (i32,) = m.args();
    m.ret_i32(47);
}

fn sched_priority_min(m: &mut Machine) {
    let (_policy,): (i32,) = m.args();
    m.ret_i32(15);
}

fn thread_of_handle(m: &Machine, h: GuestPtr) -> Option<u32> {
    m.fw.libc.pthread.by_handle.get(&h).copied()
}

fn stackaddr_np(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = thread_of_handle(m, h).and_then(|t| thread::stack_bounds(m, t)).map(|b| b.0).unwrap_or(0);
    m.ret_u32(r);
}

fn stacksize_np(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = thread_of_handle(m, h).and_then(|t| thread::stack_bounds(m, t)).map(|b| b.1).unwrap_or(0);
    m.ret_u32(r);
}

fn key_delete(m: &mut Machine) {
    let (k,): (u32,) = m.args();
    if !super::pthread::key_valid(m, k) {
        m.ret_i32(EINVAL);
        return;
    }
    let bases: Vec<GuestPtr> = m.fw.libc.pthread.tsd.values().copied().collect();
    for b in bases {
        m.mem_mut().write_u32(b + k * 4, 0);
    }
    m.ret_i32(0);
}

fn mutexattr_setpshared(m: &mut Machine) {
    let (_a, v): (GuestPtr, i32) = m.args();
    m.ret_i32(if v == 1 || v == 2 { 0 } else { EINVAL });
}

fn mutexattr_setprotocol(m: &mut Machine) {
    let (_a, v): (GuestPtr, i32) = m.args();
    m.ret_i32(if (0..=2).contains(&v) { 0 } else { EINVAL });
}

fn new_sem(m: &mut Machine, value: i64) -> GuestPtr {
    let p = m.heap.alloc(4);
    m.fw.libc.extra2.sem_values.insert(p, value);
    p
}

fn sem_init(m: &mut Machine) {
    let (_sem, _shared, _value): (GuestPtr, i32, u32) = m.args();
    set_errno(m, 78);
    m.ret_i32(-1);
}

fn sem_destroy(m: &mut Machine) {
    let (_sem,): (GuestPtr,) = m.args();
    set_errno(m, 78);
    m.ret_i32(-1);
}

fn sem_open(m: &mut Machine) {
    let (name, oflag, _mode, value): (GuestPtr, i32, u32, u32) = m.args();
    let n = m.mem().cstr(name);
    if let Some(s) = m.fw.libc.extra2.named_sems.get(&n).copied() {
        if oflag & 0x0a00 == 0x0a00 {
            set_errno(m, EEXIST);
            m.ret_u32(u32::MAX);
            return;
        }
        m.ret_u32(s);
        return;
    }
    if oflag & 0x0200 == 0 {
        set_errno(m, ENOENT);
        m.ret_u32(u32::MAX);
        return;
    }
    let s = new_sem(m, value as i64);
    m.fw.libc.extra2.named_sems.insert(n, s);
    m.ret_u32(s);
}

fn sem_close(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let ok = m.fw.libc.extra2.sem_values.contains_key(&s);
    if !ok {
        set_errno(m, EINVAL);
    }
    m.ret_i32(if ok { 0 } else { -1 });
}

fn sem_unlink(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let ok = m.fw.libc.extra2.named_sems.remove(&n).is_some();
    if !ok {
        set_errno(m, ENOENT);
    }
    m.ret_i32(if ok { 0 } else { -1 });
}

fn sem_post(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    match m.fw.libc.extra2.sem_values.get_mut(&s) {
        Some(v) => {
            *v += 1;
            m.ret_i32(0);
        }
        None => {
            set_errno(m, EINVAL);
            m.ret_i32(-1);
        }
    }
}

fn sem_wait(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    if !m.fw.libc.extra2.sem_values.contains_key(&s) {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    if !thread::wait_until(m, "a POSIX semaphore", |m| m.fw.libc.extra2.sem_values.get(&s).is_none_or(|v| *v > 0)) {
        return;
    }
    if let Some(v) = m.fw.libc.extra2.sem_values.get_mut(&s) {
        *v -= 1;
    }
    m.ret_i32(0);
}

fn sem_trywait(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    match m.fw.libc.extra2.sem_values.get_mut(&s) {
        Some(v) if *v > 0 => {
            *v -= 1;
            m.ret_i32(0);
        }
        Some(_) => {
            set_errno(m, EAGAIN);
            m.ret_i32(-1);
        }
        None => {
            set_errno(m, EINVAL);
            m.ret_i32(-1);
        }
    }
}

fn semaphore_timedwait(m: &mut Machine) {
    let (s, secs, nsecs): (u32, u32, i32) = m.args();
    if !super::sync::semaphore_exists(m, s) {
        m.ret_i32(4);
        return;
    }
    let tid = thread::current_id(m);
    let now = m.now_seconds();
    let deadline = *m.fw.libc.sync.timed_waits.entry((tid, s)).or_insert(now + secs as f64 + nsecs.max(0) as f64 / 1e9);
    let ready = move |m: &Machine| super::sync::semaphore_value(m, s).is_none_or(|v| v > 0) || m.now_seconds() >= deadline;
    if !thread::wait_until(m, "a mach semaphore with timeout", ready) {
        return;
    }
    m.fw.libc.sync.timed_waits.remove(&(tid, s));
    if super::sync::semaphore_value(m, s).is_some_and(|v| v > 0) {
        super::sync::semaphore_take(m, s);
        m.ret_i32(0);
    } else {
        m.ret_i32(49);
    }
}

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

fn memset_pattern16(m: &mut Machine) {
    let (dst, pat, len): (GuestPtr, GuestPtr, u32) = m.args();
    let p = m.mem().bytes(pat, 16).to_vec();
    let out: Vec<u8> = (0..len as usize).map(|i| p[i % 16]).collect();
    m.mem_mut().write_bytes(dst, &out);
}

fn wcscmp(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    let mut i = 0;
    loop {
        let x = m.mem().read_u32(a + i * 4) as i32;
        let y = m.mem().read_u32(b + i * 4) as i32;
        if x != y {
            m.ret_i32(if x < y { -1 } else { 1 });
            return;
        }
        if x == 0 {
            m.ret_i32(0);
            return;
        }
        i += 1;
    }
}

fn realpath(m: &mut Machine) {
    let (path, resolved): (GuestPtr, GuestPtr) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_u32(0);
        return;
    };
    let norm = m.fs.normalize(&p);
    let exists = m.fs.is_dir(&norm) || m.fs.resolve(&norm).is_some_and(|h| h.host.exists());
    if !exists {
        set_errno(m, ENOENT);
        m.ret_u32(0);
        return;
    }
    if norm.len() >= 1024 {
        set_errno(m, 63);
        m.ret_u32(0);
        return;
    }
    let out = if resolved == 0 { super::stdlib::guest_alloc(m, norm.len() as u32 + 1) } else { resolved };
    m.mem_mut().write_cstr(out, norm.as_bytes());
    m.ret_u32(out);
}

fn shm_open(m: &mut Machine) {
    let (_name, _flags, _mode): (GuestPtr, i32, u32) = m.args();
    set_errno(m, 1);
    m.ret_i32(-1);
}

fn shm_unlink(m: &mut Machine) {
    let (_name,): (GuestPtr,) = m.args();
    set_errno(m, 1);
    m.ret_i32(-1);
}

fn wcscat(m: &mut Machine) {
    let (dst, src): (GuestPtr, GuestPtr) = m.args();
    let mut end = dst;
    while m.mem().read_u32(end) != 0 {
        end += 4;
    }
    let mut i = 0;
    loop {
        let c = m.mem().read_u32(src + i * 4);
        m.mem_mut().write_u32(end + i * 4, c);
        if c == 0 {
            break;
        }
        i += 1;
    }
    m.ret_u32(dst);
}

fn wcscpy(m: &mut Machine) {
    let (dst, src): (GuestPtr, GuestPtr) = m.args();
    let mut i = 0;
    loop {
        let c = m.mem().read_u32(src + i * 4);
        m.mem_mut().write_u32(dst + i * 4, c);
        if c == 0 {
            break;
        }
        i += 1;
    }
    m.ret_u32(dst);
}

fn dlsym(m: &mut Machine) {
    let (_handle, name): (GuestPtr, GuestPtr) = m.args();
    let n = m.mem().cstr(name);
    let r = crate::dyld::lookup_existing(m, &format!("_{n}")).unwrap_or(0);
    m.ret_u32(r);
}

fn ptrace(m: &mut Machine) {
    let (request, _pid, _addr, _data): (i32, i32, GuestPtr, i32) = m.args();
    if request != 31 {
        m.crash(&format!("ptrace request {request} is not implemented yet"));
    }
    m.ret_i32(0);
}

fn objc_terminate(m: &mut Machine) {
    m.crash("objc_terminate: the app terminated because of an uncaught exception");
}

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

fn poll_revents(m: &Machine, fd: i32, events: u16) -> u16 {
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

fn nx_local_arch_info(m: &mut Machine) {
    if m.fw.libc.extra2.arch_info == 0 {
        let name = m.alloc_static_cstr("armv7");
        let desc = m.alloc_static_cstr("arm v7");
        let p = m.alloc_static(20);
        for (i, w) in [name, 12, 9, 1, desc].iter().enumerate() {
            m.mem_mut().write_u32(p + i as u32 * 4, *w);
        }
        m.fw.libc.extra2.arch_info = p;
    }
    let r = m.fw.libc.extra2.arch_info;
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_opendir", opendir),
    ("_readdir", readdir),
    ("_readdir_r", readdir_r),
    ("_rewinddir", rewinddir),
    ("_closedir", closedir),
    ("_rmdir", rmdir),
    ("_symlink", symlink),
    ("_fsync", fsync),
    ("_ftruncate", ftruncate),
    ("_mkstemps", mkstemps),
    ("_mkstemp", mkstemp),
    ("_statvfs", statvfs),
    ("_asprintf", asprintf),
    ("_getpagesize", getpagesize),
    ("_getgid", getgid),
    ("_getegid", getgid),
    ("_sched_get_priority_max", sched_priority_max),
    ("_sched_get_priority_min", sched_priority_min),
    ("_pthread_get_stackaddr_np", stackaddr_np),
    ("_pthread_get_stacksize_np", stacksize_np),
    ("_pthread_key_delete", key_delete),
    ("_pthread_mutexattr_setpshared", mutexattr_setpshared),
    ("_pthread_mutexattr_setprotocol", mutexattr_setprotocol),
    ("_sem_open", sem_open),
    ("_sem_init", sem_init),
    ("_sem_destroy", sem_destroy),
    ("_sem_close", sem_close),
    ("_sem_unlink", sem_unlink),
    ("_sem_post", sem_post),
    ("_sem_wait", sem_wait),
    ("_sem_trywait", sem_trywait),
    ("_semaphore_timedwait", semaphore_timedwait),
    ("_sigaction", sigaction),
    ("_memset_pattern16", memset_pattern16),
    ("_wcscmp", wcscmp),
    ("_wcscpy", wcscpy),
    ("_wcscat", wcscat),
    ("_realpath", realpath),
    ("_realpath$DARWIN_EXTSN", realpath),
    ("_shm_open", shm_open),
    ("_shm_unlink", shm_unlink),
    ("_dlsym", dlsym),
    ("_ptrace", ptrace),
    ("_objc_terminate", objc_terminate),
    ("_getaddrinfo", getaddrinfo),
    ("_freeaddrinfo", freeaddrinfo),
    ("_gai_strerror", gai_strerror),
    ("_poll", poll),
    ("_sendto", sendto),
    ("_recvfrom", recvfrom),
    ("_getpeername", getpeername),
    ("_getsockname", getsockname),
    ("_OSAtomicCompareAndSwap64", atomic_cas64),
    ("_OSAtomicCompareAndSwap64Barrier", atomic_cas64),
    ("_NXGetLocalArchInfo", nx_local_arch_info),
];
