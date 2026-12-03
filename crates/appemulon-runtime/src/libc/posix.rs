use super::set_errno;
use super::stdio::{open_host, OpenFlags};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Fd {
    File(#[serde(with = "crate::savestate::file")] File),
    Socket(SocketState),
    Random,
    Pipe { rx: Option<u32>, tx: Option<u32>, nonblocking: bool, socket: bool },
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct PipeBuf {
    pub data: std::collections::VecDeque<u8>,
    pub readers: u32,
    pub writers: u32,
}

const PIPE_CAPACITY: usize = 16384;
const EAGAIN: i32 = 35;
const EPIPE: i32 = 32;

pub fn pipe_of(m: &Machine, fd: i32) -> Option<(Option<u32>, Option<u32>, bool)> {
    match m.fw.libc.fds.get(&fd) {
        Some(Fd::Pipe { rx, tx, nonblocking, .. }) => Some((*rx, *tx, *nonblocking)),
        _ => None,
    }
}

pub fn pipe_readable(m: &Machine, fd: i32) -> bool {
    match pipe_of(m, fd) {
        Some((Some(id), _, _)) => m.fw.libc.pipes.get(&id).is_none_or(|p| !p.data.is_empty() || p.writers == 0),
        _ => false,
    }
}

pub fn pipe_poll_read(m: &Machine, fd: i32, events: u16) -> u16 {
    let Some((Some(id), _, _)) = pipe_of(m, fd) else { return 0 };
    match m.fw.libc.pipes.get(&id) {
        Some(p) if p.writers == 0 => (events & 0x0001) | 0x0010,
        Some(p) if !p.data.is_empty() => events & 0x0001,
        Some(_) => 0,
        None => 0x0010,
    }
}

pub fn pipe_writable(m: &Machine, fd: i32) -> bool {
    match pipe_of(m, fd) {
        Some((_, Some(id), _)) => m.fw.libc.pipes.get(&id).is_none_or(|p| p.data.len() < PIPE_CAPACITY || p.readers == 0),
        _ => false,
    }
}

fn new_pipe(m: &mut Machine) -> u32 {
    m.fw.libc.next_pipe += 1;
    let id = m.fw.libc.next_pipe;
    m.fw.libc.pipes.insert(id, PipeBuf { data: std::collections::VecDeque::new(), readers: 1, writers: 1 });
    id
}

fn pipe(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    let id = new_pipe(m);
    let r = alloc_fd(m, Fd::Pipe { rx: Some(id), tx: None, nonblocking: false, socket: false });
    let w = alloc_fd(m, Fd::Pipe { rx: None, tx: Some(id), nonblocking: false, socket: false });
    m.mem_mut().write_u32(out, r as u32);
    m.mem_mut().write_u32(out + 4, w as u32);
    m.ret_i32(0);
}

fn socketpair(m: &mut Machine) {
    let (domain, kind, _proto, out): (i32, i32, i32, GuestPtr) = m.args();
    if domain != 1 {
        set_errno(m, 47);
        m.ret_i32(-1);
        return;
    }
    if kind != 1 {
        m.crash(&format!("socketpair of socket type {kind} is not implemented yet"));
    }
    let a = new_pipe(m);
    let b = new_pipe(m);
    let x = alloc_fd(m, Fd::Pipe { rx: Some(a), tx: Some(b), nonblocking: false, socket: true });
    let y = alloc_fd(m, Fd::Pipe { rx: Some(b), tx: Some(a), nonblocking: false, socket: true });
    m.mem_mut().write_u32(out, x as u32);
    m.mem_mut().write_u32(out + 4, y as u32);
    m.ret_i32(0);
}

pub fn is_socket_pair(m: &Machine, fd: i32) -> bool {
    matches!(m.fw.libc.fds.get(&fd), Some(Fd::Pipe { socket: true, .. }))
}

pub fn pipe_ref(m: &mut Machine, fd: &Fd, delta: i32) {
    if let Fd::Pipe { rx, tx, .. } = fd {
        for (id, write) in [(*rx, false), (*tx, true)] {
            let Some(id) = id else { continue };
            if let Some(p) = m.fw.libc.pipes.get_mut(&id) {
                let c = if write { &mut p.writers } else { &mut p.readers };
                *c = (*c as i32 + delta).max(0) as u32;
                if p.readers == 0 && p.writers == 0 {
                    m.fw.libc.pipes.remove(&id);
                }
            }
        }
    }
}

pub fn pipe_read(m: &mut Machine, fd: i32, buf: GuestPtr, n: u32, id: u32, nonblocking: bool) {
    let empty = m.fw.libc.pipes.get(&id).is_none_or(|p| p.data.is_empty());
    let open = m.fw.libc.pipes.get(&id).is_some_and(|p| p.writers > 0);
    if empty && open {
        if nonblocking {
            set_errno(m, EAGAIN);
            m.ret_i32(-1);
            return;
        }
        if !crate::thread::wait_until(m, "a pipe read", move |m| pipe_readable(m, fd)) {
            return;
        }
    }
    let bytes: Vec<u8> = match m.fw.libc.pipes.get_mut(&id) {
        Some(p) => {
            let k = (n as usize).min(p.data.len());
            p.data.drain(..k).collect()
        }
        None => Vec::new(),
    };
    m.mem_mut().write_bytes(buf, &bytes);
    m.ret_i32(bytes.len() as i32);
}

pub fn pipe_write(m: &mut Machine, data: &[u8], id: u32) -> i32 {
    match m.fw.libc.pipes.get_mut(&id) {
        Some(p) if p.readers > 0 => {
            p.data.extend(data.iter().copied());
            data.len() as i32
        }
        _ => {
            set_errno(m, EPIPE);
            -1
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SocketState {
    pub domain: i32,
    pub kind: i32,
    pub options: Vec<(i32, i32, Vec<u8>)>,
    pub nonblocking: bool,
    pub port: u16,
    pub queue: std::collections::VecDeque<super::loopback::Datagram>,
    pub host: Option<crate::net::sock::HostSock>,
}

const O_WRONLY: i32 = 1;
const O_RDWR: i32 = 2;
const O_APPEND: i32 = 0x8;
const O_CREAT: i32 = 0x200;
const O_TRUNC: i32 = 0x400;
const O_EXCL: i32 = 0x800;
const ENETUNREACH: i32 = 51;

pub fn alloc_fd(m: &mut Machine, fd: Fd) -> i32 {
    if m.fw.libc.next_fd < 3 {
        m.fw.libc.next_fd = 3;
    }
    let mut n = m.fw.libc.next_fd;
    while m.fw.libc.fds.contains_key(&n) {
        n += 1;
    }
    m.fw.libc.fds.insert(n, fd);
    n
}

fn open(m: &mut Machine) {
    let (path, flags, _mode): (GuestPtr, i32, u32) = m.args();
    let r = open_path(m, path, flags);
    m.ret_i32(r);
}

fn open_dprotected_np(m: &mut Machine) {
    let (path, flags, class, _dpflags, _mode): (GuestPtr, i32, i32, i32, u32) = m.args();
    if !(-1..=7).contains(&class) {
        set_errno(m, 22);
        m.ret_i32(-1);
        return;
    }
    let r = open_path(m, path, flags);
    m.ret_i32(r);
}

fn open_path(m: &mut Machine, path: GuestPtr, flags: i32) -> i32 {
    let Some(path) = super::user_path(m, path) else {
        return -1;
    };
    if path == "/dev/urandom" || path == "/dev/random" {
        return alloc_fd(m, Fd::Random);
    }
    let acc = flags & 3;
    let f = OpenFlags {
        read: acc != O_WRONLY,
        write: acc == O_WRONLY || acc == O_RDWR,
        append: flags & O_APPEND != 0,
        create: flags & O_CREAT != 0,
        truncate: flags & O_TRUNC != 0,
        exclusive: flags & O_EXCL != 0,
    };
    if m.fs.is_dir(&path) && !f.write {
        if let Some(hp) = m.fs.resolve(&path) {
            if let Ok(file) = File::open(&hp.host) {
                return alloc_fd(m, Fd::File(file));
            }
        }
    }
    match open_host(m, &path, &f) {
        Ok(file) => alloc_fd(m, Fd::File(file)),
        Err(e) => {
            set_errno(m, e);
            -1
        }
    }
}

fn close(m: &mut Machine) {
    let (fd,): (i32,) = m.args();
    if let Some(f) = m.fw.libc.fds.remove(&fd) {
        if let Fd::Socket(SocketState { host: Some(h), .. }) = &f {
            crate::net::sock::close(h);
        }
        pipe_ref(m, &f, -1);
        m.ret_i32(0);
    } else {
        set_errno(m, 9);
        m.ret_i32(-1);
    }
}

pub fn pread_fd(m: &mut Machine, fd: i32, buf: GuestPtr, n: u32, off: i64) -> Result<usize, i32> {
    let mut tmp = vec![0u8; n as usize];
    let r = match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::File(f)) => {
            let cur = f.stream_position().map_err(|_| 9)?;
            f.seek(std::io::SeekFrom::Start(off.max(0) as u64)).map_err(|_| 22)?;
            let k = f.read(&mut tmp).map_err(|_| 5)?;
            f.seek(std::io::SeekFrom::Start(cur)).map_err(|_| 22)?;
            k
        }
        Some(Fd::Socket(_) | Fd::Random | Fd::Pipe { .. }) => return Err(29),
        None => return Err(9),
    };
    m.mem_mut().write_bytes(buf, &tmp[..r]);
    Ok(r)
}

fn read(m: &mut Machine) {
    let (fd, buf, n): (i32, GuestPtr, u32) = m.args();
    match pipe_of(m, fd) {
        Some((Some(id), _, nonblocking)) => return pipe_read(m, fd, buf, n, id, nonblocking),
        Some(_) => {
            set_errno(m, 9);
            m.ret_i32(-1);
            return;
        }
        None => {}
    }
    if matches!(m.fw.libc.fds.get(&fd), Some(Fd::Random)) {
        let bytes: Vec<u8> = (0..n.div_ceil(4)).flat_map(|_| super::stdlib::arc4_next(m).to_le_bytes()).take(n as usize).collect();
        m.mem_mut().write_bytes(buf, &bytes);
        m.ret_i32(n as i32);
        return;
    }
    if crate::net::sock::is_host(m, fd) {
        if let Some(r) = crate::net::sock::recv(m, fd, n, 0) {
            crate::net::sock::deliver_recv(m, buf, 0, 0, r);
        }
        return;
    }
    let mut tmp = vec![0u8; n as usize];
    let r = match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::File(f)) => f.read(&mut tmp).map(|k| k as i32).unwrap_or(-1),
        Some(Fd::Random) => unreachable!("/dev/urandom reads are served before file reads"),
        Some(Fd::Pipe { .. }) => unreachable!("pipe reads are served before file reads"),
        Some(Fd::Socket(_)) => {
            set_errno(m, 57);
            -1
        }
        None if fd == 0 => 0,
        None => {
            set_errno(m, 9);
            -1
        }
    };
    if r > 0 {
        m.mem_mut().write_bytes(buf, &tmp[..r as usize]);
    }
    m.ret_i32(r);
}

fn pread(m: &mut Machine) {
    let (fd, buf, n, off): (i32, GuestPtr, u32, i64) = m.args();
    if off < 0 {
        set_errno(m, 22);
        m.ret_i32(-1);
        return;
    }
    let mut tmp = vec![0u8; n as usize];
    let r = match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::File(f)) => {
            let result = (|| -> std::io::Result<usize> {
                let saved = f.stream_position()?;
                f.seek(SeekFrom::Start(off as u64))?;
                let mut got = 0;
                while got < tmp.len() {
                    let k = f.read(&mut tmp[got..])?;
                    if k == 0 {
                        break;
                    }
                    got += k;
                }
                f.seek(SeekFrom::Start(saved))?;
                Ok(got)
            })();
            match result {
                Ok(k) => k as i32,
                Err(_) => {
                    set_errno(m, 5);
                    -1
                }
            }
        }
        Some(Fd::Socket(_) | Fd::Random | Fd::Pipe { .. }) => {
            set_errno(m, 29);
            -1
        }
        None => {
            set_errno(m, 9);
            -1
        }
    };
    if r > 0 {
        m.mem_mut().write_bytes(buf, &tmp[..r as usize]);
    }
    m.ret_i32(r);
}

fn pwrite(m: &mut Machine) {
    let (fd, buf, n, off): (i32, GuestPtr, u32, i64) = m.args();
    if off < 0 {
        set_errno(m, 22);
        m.ret_i32(-1);
        return;
    }
    let data = m.mem().bytes(buf, n).to_vec();
    let r = match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::File(f)) => {
            let result = (|| -> std::io::Result<usize> {
                let saved = f.stream_position()?;
                f.seek(SeekFrom::Start(off as u64))?;
                f.write_all(&data)?;
                f.seek(SeekFrom::Start(saved))?;
                Ok(data.len())
            })();
            match result {
                Ok(k) => k as i32,
                Err(_) => {
                    set_errno(m, 9);
                    -1
                }
            }
        }
        Some(Fd::Socket(_) | Fd::Random | Fd::Pipe { .. }) => {
            set_errno(m, 29);
            -1
        }
        None => {
            set_errno(m, 9);
            -1
        }
    };
    m.ret_i32(r);
}

fn write(m: &mut Machine) {
    let (fd, buf, n): (i32, GuestPtr, u32) = m.args();
    let data = m.mem().bytes(buf, n).to_vec();
    if crate::net::sock::is_host(m, fd) {
        crate::net::sock::send(m, fd, &data, 0, None);
        return;
    }
    let r = write_fd(m, fd, &data);
    m.ret_i32(r);
}

pub fn write_fd(m: &mut Machine, fd: i32, data: &[u8]) -> i32 {
    match pipe_of(m, fd) {
        Some((_, Some(id), _)) => return pipe_write(m, data, id),
        Some(_) => {
            set_errno(m, 9);
            return -1;
        }
        None => {}
    }
    let n = data.len() as u32;
    match fd {
        1 => {
            let _ = std::io::stdout().write_all(data);
            n as i32
        }
        2 => {
            super::write_stderr(data);
            n as i32
        }
        _ => match m.fw.libc.fds.get_mut(&fd) {
            Some(Fd::File(f)) => f.write(data).map(|k| k as i32).unwrap_or(-1),
            Some(Fd::Random) => n as i32,
            Some(Fd::Pipe { .. }) => unreachable!("pipe writes are served before file writes"),
            Some(Fd::Socket(_)) => {
                set_errno(m, 57);
                -1
            }
            None => {
                set_errno(m, 9);
                -1
            }
        },
    }
}

fn lseek(m: &mut Machine) {
    let (fd, off, whence): (i32, i64, i32) = m.args();
    let pos = match whence {
        0 => SeekFrom::Start(off.max(0) as u64),
        1 => SeekFrom::Current(off),
        _ => SeekFrom::End(off),
    };
    let r = match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::File(f)) => f.seek(pos).map(|p| p as i64).unwrap_or(-1),
        _ => {
            set_errno(m, 9);
            -1
        }
    };
    m.ret_u64(r as u64);
}

#[cfg(windows)]
fn file_identity(f: &File) -> Option<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }.ok()?;
    Some((info.dwVolumeSerialNumber, (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64))
}

#[cfg(windows)]
fn path_stat(path: &Path) -> Option<(std::fs::Metadata, Option<(u32, u64)>)> {
    use std::os::windows::fs::OpenOptionsExt;
    let opened = std::fs::OpenOptions::new().access_mode(0).custom_flags(0x0200_0000).open(path);
    match opened.as_ref().map(|f| f.metadata()) {
        Ok(Ok(meta)) => Some((meta, opened.ok().and_then(|f| file_identity(&f)))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        _ => std::fs::metadata(path).ok().map(|meta| (meta, None)),
    }
}

#[cfg(unix)]
fn file_identity(f: &File) -> Option<(u32, u64)> {
    use std::os::unix::fs::MetadataExt;
    f.metadata().ok().map(|m| (m.dev() as u32, m.ino()))
}

#[cfg(unix)]
fn path_stat(path: &Path) -> Option<(std::fs::Metadata, Option<(u32, u64)>)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|m| {
        let id = (m.dev() as u32, m.ino());
        (m, Some(id))
    })
}

fn write_stat(m: &mut Machine, out: GuestPtr, meta: &std::fs::Metadata, id: Option<(u32, u64)>) {
    m.mem_mut().fill(out, 0, 108);
    let mode: u16 = if meta.is_dir() { 0o040755 } else { 0o100644 };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    let (dev, ino) = id.unwrap_or((1, 1));
    let mem = m.mem_mut();
    mem.write_u32(out, dev);
    mem.write_u16(out + 4, mode);
    mem.write_u16(out + 6, 1);
    mem.write_u64(out + 8, ino);
    mem.write_u32(out + 16, 501);
    mem.write_u32(out + 20, 501);
    for ts in [28, 36, 44, 52] {
        mem.write_u32(out + ts, mtime);
    }
    mem.write_u64(out + 60, meta.len());
    mem.write_u64(out + 68, meta.len().div_ceil(512));
    mem.write_u32(out + 76, 4096);
}

fn stat_path(m: &mut Machine, path: &str, out: GuestPtr) -> i32 {
    if let Some(hp) = m.fs.resolve(path) {
        if let Some((meta, id)) = path_stat(&hp.host) {
            write_stat(m, out, &meta, id);
            return 0;
        }
    }
    if m.fs.is_virtual_dir(path) {
        let meta = std::fs::metadata(Path::new(".")).ok();
        if let Some(meta) = meta {
            write_stat(m, out, &meta, None);
            return 0;
        }
    }
    set_errno(m, 2);
    -1
}

fn stat(m: &mut Machine) {
    let (path, out): (GuestPtr, GuestPtr) = m.args();
    let Some(path) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let r = stat_path(m, &path, out);
    if m.options.trace {
        super::write_stderr(format!("[trace]   stat {path} -> {r}
").as_bytes());
    }
    m.ret_i32(r);
}

fn fstat(m: &mut Machine) {
    let (fd, out): (i32, GuestPtr) = m.args();
    let meta = match m.fw.libc.fds.get(&fd) {
        Some(Fd::File(f)) => f.metadata().ok().map(|meta| (meta, file_identity(f))),
        _ => None,
    };
    match meta {
        Some((meta, id)) => {
            write_stat(m, out, &meta, id);
            m.ret_i32(0);
        }
        None => {
            set_errno(m, 9);
            m.ret_i32(-1);
        }
    }
}

fn access(m: &mut Machine) {
    let (path, mode): (GuestPtr, i32) = m.args();
    let Some(path) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let r = match m.fs.resolve(&path) {
        Some(hp) if hp.host.exists() => {
            if mode & 2 != 0 && !hp.writable {
                set_errno(m, 13);
                -1
            } else {
                0
            }
        }
        _ if m.fs.is_dir(&path) => 0,
        _ => {
            set_errno(m, 2);
            -1
        }
    };
    m.ret_i32(r);
}

fn mkdir(m: &mut Machine) {
    let (path, _mode): (GuestPtr, u32) = m.args();
    let Some(path) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let r = match m.fs.resolve(&path) {
        Some(hp) if hp.writable => {
            if hp.host.exists() {
                set_errno(m, 17);
                -1
            } else if std::fs::create_dir(&hp.host).is_ok() {
                0
            } else {
                set_errno(m, 2);
                -1
            }
        }
        _ => {
            set_errno(m, 13);
            -1
        }
    };
    m.ret_i32(r);
}

fn getcwd(m: &mut Machine) {
    let (buf, size): (GuestPtr, u32) = m.args();
    let cwd = m.fs.cwd.clone();
    if buf == 0 {
        let need = (cwd.len() as u32 + 1).max(size);
        let p = crate::libc::stdlib::guest_alloc(m, need);
        m.mem_mut().write_cstr(p, cwd.as_bytes());
        m.ret_u32(p);
        return;
    }
    if cwd.len() as u32 + 1 > size {
        set_errno(m, 34);
        m.ret_u32(0);
        return;
    }
    m.mem_mut().write_cstr(buf, cwd.as_bytes());
    m.ret_u32(buf);
}

fn chdir(m: &mut Machine) {
    let (path,): (GuestPtr,) = m.args();
    let Some(path) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    if m.fs.is_dir(&path) {
        m.fs.cwd = m.fs.normalize(&path);
        m.ret_i32(0);
    } else {
        set_errno(m, 2);
        m.ret_i32(-1);
    }
}

fn getpid(m: &mut Machine) {
    m.ret_i32(4242);
}

fn getuid(m: &mut Machine) {
    m.ret_u32(501);
}

fn socket(m: &mut Machine) {
    let (domain, kind, proto): (i32, i32, i32) = m.args();
    if domain != 2 && domain != 30 && domain != 1 {
        set_errno(m, 47);
        m.ret_i32(-1);
        return;
    }
    let host = if crate::net::enabled(m) && domain != 1 {
        match crate::net::sock::create(domain, kind, proto) {
            Ok(h) => Some(h),
            Err(e) => {
                set_errno(m, e);
                m.ret_i32(-1);
                return;
            }
        }
    } else {
        None
    };
    let fd = alloc_fd(
        m,
        Fd::Socket(SocketState {
            domain,
            kind,
            options: Vec::new(),
            nonblocking: false,
            port: 0,
            queue: std::collections::VecDeque::new(),
            host,
        }),
    );
    m.ret_i32(fd);
}

fn with_socket(m: &mut Machine, fd: i32) -> Option<&mut SocketState> {
    match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::Socket(s)) => Some(s),
        _ => None,
    }
}

fn connect(m: &mut Machine) {
    let (fd, addr, len): (i32, GuestPtr, u32) = m.args();
    if crate::net::sock::is_host(m, fd) {
        crate::net::sock::connect(m, fd, addr, len);
        return;
    }
    if with_socket(m, fd).is_none() {
        set_errno(m, 38);
        m.ret_i32(-1);
        return;
    }
    set_errno(m, ENETUNREACH);
    m.ret_i32(-1);
}

fn setsockopt(m: &mut Machine) {
    let (fd, level, name, val, len): (i32, i32, i32, GuestPtr, u32) = m.args();
    let data = if val != 0 { m.mem().bytes(val, len).to_vec() } else { Vec::new() };
    if crate::net::sock::is_host(m, fd) {
        if let Err(e) = crate::net::sock::set_option(m, fd, level, name, &data) {
            set_errno(m, e);
            m.ret_i32(-1);
            return;
        }
    }
    match with_socket(m, fd) {
        Some(s) => {
            s.options.retain(|(l, n, _)| !(*l == level && *n == name));
            s.options.push((level, name, data));
            m.ret_i32(0);
        }
        None => {
            set_errno(m, 38);
            m.ret_i32(-1);
        }
    }
}

fn getsockopt(m: &mut Machine) {
    let (fd, level, name, val, lenp): (i32, i32, i32, GuestPtr, GuestPtr) = m.args();
    match crate::net::sock::get_option(m, fd, level, name) {
        Some(Ok(data)) => {
            let cap = m.mem().read_u32(lenp) as usize;
            let n = data.len().min(cap);
            m.mem_mut().write_bytes(val, &data[..n]);
            m.mem_mut().write_u32(lenp, n as u32);
            m.ret_i32(0);
            return;
        }
        Some(Err(e)) => {
            set_errno(m, e);
            m.ret_i32(-1);
            return;
        }
        None => {}
    }
    let Some(s) = with_socket(m, fd) else {
        set_errno(m, 38);
        m.ret_i32(-1);
        return;
    };
    let kind = s.kind;
    let stored = s
        .options
        .iter()
        .find(|(l, n, _)| *l == level && *n == name)
        .map(|(_, _, d)| d.clone());
    let data = match (level, name, stored) {
        (0xffff, 0x1007, _) => ENETUNREACH.to_le_bytes().to_vec(),
        (0xffff, 0x1008, _) => kind.to_le_bytes().to_vec(),
        (_, _, Some(d)) => d,
        _ => 0i32.to_le_bytes().to_vec(),
    };
    let cap = m.mem().read_u32(lenp) as usize;
    let n = data.len().min(cap);
    m.mem_mut().write_bytes(val, &data[..n]);
    m.mem_mut().write_u32(lenp, n as u32);
    m.ret_i32(0);
}

fn shutdown(m: &mut Machine) {
    let (fd, how): (i32, i32) = m.args();
    if crate::net::sock::is_host(m, fd) {
        crate::net::sock::shutdown(m, fd, how);
        return;
    }
    if with_socket(m, fd).is_some() {
        set_errno(m, 57);
    } else {
        set_errno(m, 38);
    }
    m.ret_i32(-1);
}

fn fcntl(m: &mut Machine) {
    let (fd, cmd, arg): (i32, i32, i32) = m.args();
    let nonblock = 0x4;
    match (cmd, m.fw.libc.fds.get_mut(&fd)) {
        (3, Some(Fd::Socket(s))) => {
            let r = if s.nonblocking { nonblock } else { 0 } | 2;
            m.ret_i32(r);
        }
        (4, Some(Fd::Socket(s))) => {
            s.nonblocking = arg & nonblock != 0;
            m.ret_i32(0);
        }
        (3, Some(Fd::File(_))) => m.ret_i32(2),
        (3, Some(Fd::Pipe { rx, tx, nonblocking, .. })) => {
            let r = if *nonblocking { nonblock } else { 0 } | if tx.is_none() { 0 } else if rx.is_none() { 1 } else { 2 };
            m.ret_i32(r);
        }
        (4, Some(Fd::Pipe { nonblocking, .. })) => {
            *nonblocking = arg & nonblock != 0;
            m.ret_i32(0);
        }
        (_, Some(_)) => m.ret_i32(0),
        (_, None) => {
            set_errno(m, 9);
            m.ret_i32(-1);
        }
    }
}

fn ioctl(m: &mut Machine) {
    let (fd, req, arg): (i32, u32, GuestPtr) = m.args();
    let argv = if arg != 0 && m.mem().is_valid(arg, 4) { m.mem().read_u32(arg) } else { 0 };
    match (req, m.fw.libc.fds.get_mut(&fd)) {
        (0x8004667e, Some(Fd::Socket(s))) => {
            s.nonblocking = argv != 0;
            m.ret_i32(0);
        }
        (0x4004667f, Some(Fd::Socket(_))) => {
            let n = crate::net::sock::bytes_available(m, fd).unwrap_or(0);
            m.mem_mut().write_u32(arg, n);
            m.ret_i32(0);
        }
        (_, Some(_)) => {
            set_errno(m, 25);
            m.ret_i32(-1);
        }
        (_, None) => {
            set_errno(m, 9);
            m.ret_i32(-1);
        }
    }
}

fn fd_set_clear(m: &mut Machine, set: GuestPtr, nfds: i32) {
    if set != 0 {
        let words = (nfds as u32).div_ceil(32);
        m.mem_mut().fill(set, 0, words * 4);
    }
}

fn fd_set_members(m: &Machine, set: GuestPtr, nfds: i32) -> Vec<i32> {
    if set == 0 {
        return Vec::new();
    }
    (0..nfds.max(0)).filter(|fd| m.mem().read_u32(set + (*fd as u32 / 32) * 4) & (1 << (*fd as u32 % 32)) != 0).collect()
}

fn fd_set_add(m: &mut Machine, set: GuestPtr, fd: i32) {
    let a = set + (fd as u32 / 32) * 4;
    let v = m.mem().read_u32(a) | (1 << (fd as u32 % 32));
    m.mem_mut().write_u32(a, v);
}

fn select(m: &mut Machine) {
    let (nfds, r, w, e, timeout): (i32, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let want_r = fd_set_members(m, r, nfds);
    let want_w = fd_set_members(m, w, nfds);
    if want_r.iter().chain(want_w.iter()).any(|fd| crate::net::sock::is_host(m, *fd)) {
        net_select(m, nfds, (r, w, e), want_r, want_w, timeout);
        return;
    }
    let ready_r: Vec<i32> = want_r.iter().copied().filter(|fd| super::loopback::readable(m, *fd) || pipe_readable(m, *fd)).collect();
    let ready_w: Vec<i32> = want_w.iter().copied().filter(|fd| super::loopback::is_udp4_fd(m, *fd) || pipe_writable(m, *fd)).collect();
    if ready_r.is_empty() && ready_w.is_empty() && timeout == 0 && !want_r.is_empty() {
        let watched = want_r.clone();
        if !crate::thread::wait_until(m, "select() on sockets", move |m| watched.iter().any(|fd| super::loopback::readable(m, *fd) || pipe_readable(m, *fd))) {
            return;
        }
        let ready: Vec<i32> = want_r.iter().copied().filter(|fd| super::loopback::readable(m, *fd) || pipe_readable(m, *fd)).collect();
        fd_set_clear(m, r, nfds);
        fd_set_clear(m, w, nfds);
        fd_set_clear(m, e, nfds);
        for fd in &ready {
            fd_set_add(m, r, *fd);
        }
        m.ret_i32(ready.len() as i32);
        return;
    }
    fd_set_clear(m, r, nfds);
    fd_set_clear(m, w, nfds);
    fd_set_clear(m, e, nfds);
    if !ready_r.is_empty() || !ready_w.is_empty() {
        for fd in &ready_r {
            fd_set_add(m, r, *fd);
        }
        for fd in &ready_w {
            fd_set_add(m, w, *fd);
        }
        m.ret_i32((ready_r.len() + ready_w.len()) as i32);
        return;
    }
    if timeout != 0 {
        let secs = m.mem().read_u32(timeout) as u64;
        let us = m.mem().read_u32(timeout + 4) as u64;
        super::time::sleep_for(m, std::time::Duration::from_micros(secs * 1_000_000 + us));
    }
    m.ret_i32(0);
}

fn fd_readable(m: &Machine, fd: i32) -> bool {
    match crate::net::sock::readiness(m, fd) {
        Some((r, _)) => r,
        None => super::loopback::readable(m, fd) || pipe_readable(m, fd),
    }
}

fn fd_writable(m: &Machine, fd: i32) -> bool {
    match crate::net::sock::readiness(m, fd) {
        Some((_, w)) => w,
        None => super::loopback::is_udp4_fd(m, fd) || pipe_writable(m, fd),
    }
}

fn net_select(m: &mut Machine, nfds: i32, sets: (GuestPtr, GuestPtr, GuestPtr), want_r: Vec<i32>, want_w: Vec<i32>, timeout: GuestPtr) {
    let (r, w, e) = sets;
    let limit = if timeout == 0 {
        None
    } else {
        let secs = m.mem().read_u32(timeout) as u64;
        let us = m.mem().read_u32(timeout + 4) as u64;
        Some(std::time::Duration::from_micros(secs * 1_000_000 + us))
    };
    let (wr, ww) = (want_r.clone(), want_w.clone());
    let ready = move |m: &Machine| wr.iter().any(|fd| fd_readable(m, *fd)) || ww.iter().any(|fd| fd_writable(m, *fd));
    if !limit.is_some_and(|d| d.is_zero()) && matches!(crate::net::wait(m, "select()", limit, ready), crate::net::Wait::Blocked) {
        return;
    }
    let ready_r: Vec<i32> = want_r.iter().copied().filter(|fd| fd_readable(m, *fd)).collect();
    let ready_w: Vec<i32> = want_w.iter().copied().filter(|fd| fd_writable(m, *fd)).collect();
    fd_set_clear(m, r, nfds);
    fd_set_clear(m, w, nfds);
    fd_set_clear(m, e, nfds);
    for fd in &ready_r {
        fd_set_add(m, r, *fd);
    }
    for fd in &ready_w {
        fd_set_add(m, w, *fd);
    }
    m.ret_i32((ready_r.len() + ready_w.len()) as i32);
}

fn gethostbyname(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = if name == 0 { String::new() } else { m.mem().cstr(name) };
    if crate::net::enabled(m) {
        crate::net::dns::gethostbyname(m, &n, 2);
        return;
    }
    let addr = if n.eq_ignore_ascii_case("localhost") || n.eq_ignore_ascii_case(crate::uikit::device_model()) {
        Some(std::net::Ipv4Addr::LOCALHOST)
    } else {
        n.parse::<std::net::Ipv4Addr>().ok()
    };
    let Some(addr) = addr else {
        m.fw.libc.h_errno = 1;
        m.ret_u32(0);
        return;
    };
    if m.fw.libc.hostent == 0 {
        m.fw.libc.hostent = m.alloc_static(20 + 4 + 8 + 4 + 256);
    }
    let h = m.fw.libc.hostent;
    let aliases = h + 20;
    let list = aliases + 4;
    let bytes = list + 8;
    let name_buf = bytes + 4;
    let mut name_bytes = n.into_bytes();
    name_bytes.truncate(255);
    let mem = m.mem_mut();
    mem.write_cstr(name_buf, &name_bytes);
    mem.write_u32(aliases, 0);
    mem.write_bytes(bytes, &addr.octets());
    mem.write_u32(list, bytes);
    mem.write_u32(list + 4, 0);
    mem.write_u32(h, name_buf);
    mem.write_u32(h + 4, aliases);
    mem.write_u32(h + 8, 2);
    mem.write_u32(h + 12, 4);
    mem.write_u32(h + 16, list);
    m.ret_u32(h);
}

fn getservbyname(m: &mut Machine) {
    let (name, _proto): (GuestPtr, GuestPtr) = m.args();
    let n = m.mem().cstr(name);
    let port: u16 = match n.as_str() {
        "http" => 80,
        "https" => 443,
        "ftp" => 21,
        _ => {
            m.ret_u32(0);
            return;
        }
    };
    let ent = m.alloc_static(16);
    let name_ptr = m.alloc_static_cstr(&n);
    let aliases = m.alloc_static(4);
    let proto_ptr = m.alloc_static_cstr("tcp");
    let mem = m.mem_mut();
    mem.write_u32(ent, name_ptr);
    mem.write_u32(ent + 4, aliases);
    mem.write_u32(ent + 8, port.to_be() as u32);
    mem.write_u32(ent + 12, proto_ptr);
    m.ret_u32(ent);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_open", open),
    ("_open_dprotected_np", open_dprotected_np),
    ("_close", close),
    ("_pipe", pipe),
    ("_socketpair", socketpair),
    ("_read", read),
    ("_pread", pread),
    ("_pwrite", pwrite),
    ("_write", write),
    ("_lseek", lseek),
    ("_stat", stat),
    ("_lstat", stat),
    ("_fstat", fstat),
    ("_access", access),
    ("_mkdir", mkdir),
    ("_getcwd", getcwd),
    ("_chdir", chdir),
    ("_getpid", getpid),
    ("_getuid", getuid),
    ("_geteuid", getuid),
    ("_socket", socket),
    ("_connect", connect),
    ("_setsockopt", setsockopt),
    ("_getsockopt", getsockopt),
    ("_shutdown", shutdown),
    ("_fcntl", fcntl),
    ("_ioctl", ioctl),
    ("_select", select),
    ("_select$DARWIN_EXTSN", select),
    ("_gethostbyname", gethostbyname),
    ("_herror", herror),
    ("_hstrerror", hstrerror),
    ("_getservbyname", getservbyname),
];

fn h_error_text(e: i32) -> &'static str {
    match e {
        0 => "Resolver Error 0 (no error)",
        1 => "Unknown host",
        2 => "Host name lookup failure",
        3 => "Unknown server error",
        4 => "No address associated with name",
        _ => "Unknown resolver error",
    }
}

fn herror(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let text = h_error_text(m.fw.libc.h_errno);
    let prefix = if s == 0 { String::new() } else { m.mem().cstr(s) };
    let line = if prefix.is_empty() { format!("{text}\n") } else { format!("{prefix}: {text}\n") };
    super::write_stderr(line.as_bytes());
}

fn hstrerror(m: &mut Machine) {
    let (e,): (i32,) = m.args();
    let p = m.alloc_static_cstr(h_error_text(e));
    m.ret_u32(p);
}
