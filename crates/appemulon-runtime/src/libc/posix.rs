use super::set_errno;
use super::stdio::{open_host, OpenFlags};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use super::user_path;

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Fd {
    File(#[serde(with = "crate::savestate::file")] File),
    Socket(SocketState),
    Random,
    Pipe { rx: Option<u32>, tx: Option<u32>, nonblocking: bool, socket: bool },
    Kqueue(u32),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct PipeBuf {
    pub data: std::collections::VecDeque<u8>,
    pub readers: u32,
    pub writers: u32,
}

pub const PIPE_CAPACITY: usize = 16384;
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

fn always_ready(m: &Machine, fd: i32) -> bool {
    matches!(m.fw.libc.fds.get(&fd), Some(Fd::File(_) | Fd::Random))
}

fn select_readable(m: &Machine, fd: i32) -> bool {
    always_ready(m, fd) || super::loopback::readable(m, fd) || pipe_readable(m, fd)
}

fn select_writable(m: &Machine, fd: i32) -> bool {
    always_ready(m, fd) || super::loopback::is_udp4_fd(m, fd) || pipe_writable(m, fd)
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

pub fn new_pipe_fds(m: &mut Machine) -> (i32, i32) {
    let id = new_pipe(m);
    let r = alloc_fd(m, Fd::Pipe { rx: Some(id), tx: None, nonblocking: false, socket: false });
    let w = alloc_fd(m, Fd::Pipe { rx: None, tx: Some(id), nonblocking: false, socket: false });
    (r, w)
}

pub fn pipe_has(m: &Machine, fd: i32, need: usize) -> bool {
    match pipe_of(m, fd) {
        Some((Some(id), _, _)) => m.fw.libc.pipes.get(&id).is_none_or(|p| p.writers == 0 || p.data.len() >= need),
        _ => true,
    }
}

pub fn read_fd_now(m: &mut Machine, fd: i32, limit: Option<usize>) -> Result<Vec<u8>, i32> {
    if matches!(m.fw.libc.fds.get(&fd), Some(Fd::Random)) {
        let n = limit.unwrap_or(0);
        return Ok((0..n.div_ceil(4)).flat_map(|_| super::stdlib::arc4_next(m).to_le_bytes()).take(n).collect());
    }
    match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::Pipe { rx: Some(id), .. }) => {
            let id = *id;
            Ok(match m.fw.libc.pipes.get_mut(&id) {
                Some(p) => {
                    let k = limit.unwrap_or(usize::MAX).min(p.data.len());
                    p.data.drain(..k).collect()
                }
                None => Vec::new(),
            })
        }
        Some(Fd::File(f)) => {
            let mut out = Vec::new();
            match limit {
                Some(n) => {
                    out.resize(n, 0);
                    let mut got = 0;
                    while got < n {
                        match f.read(&mut out[got..]) {
                            Ok(0) => break,
                            Ok(k) => got += k,
                            Err(_) => return Err(5),
                        }
                    }
                    out.truncate(got);
                }
                None => {
                    f.read_to_end(&mut out).map_err(|_| 5)?;
                }
            }
            Ok(out)
        }
        Some(Fd::Pipe { .. } | Fd::Random | Fd::Socket(_) | Fd::Kqueue(_)) | None => Err(9),
    }
}

pub fn seek_fd(m: &mut Machine, fd: i32, to: SeekFrom) -> Result<u64, i32> {
    match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::File(f)) => f.seek(to).map_err(|_| 22),
        Some(_) => Err(29),
        None => Err(9),
    }
}

pub fn close_fd(m: &mut Machine, fd: i32) -> bool {
    let Some(f) = m.fw.libc.fds.remove(&fd) else { return false };
    m.fw.libc.fd_paths.remove(&fd);
    m.fw.libc.fd_guest_paths.remove(&fd);
    if let Fd::Socket(SocketState { host: Some(h), .. }) = &f {
        crate::net::sock::close(h);
    }
    pipe_ref(m, &f, -1);
    super::kqueue::fd_closed(m, fd, &f);
    true
}

fn pipe(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    let (r, w) = new_pipe_fds(m);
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

fn creat(m: &mut Machine) {
    let (path, _mode): (GuestPtr, u32) = m.args();
    let r = open_path(m, path, O_WRONLY | O_CREAT | O_TRUNC);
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

const AT_FDCWD: i32 = -2;

fn openat(m: &mut Machine) {
    let (dirfd, path, flags, _mode): (i32, GuestPtr, i32, u32) = m.args();
    let Some(path) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let r = match at_path(m, dirfd, &path) {
        Ok(full) => open_guest(m, &full, flags),
        Err(e) => {
            set_errno(m, e);
            -1
        }
    };
    m.ret_i32(r);
}

fn at_path(m: &Machine, dirfd: i32, path: &str) -> Result<String, i32> {
    if path.starts_with('/') || dirfd == AT_FDCWD {
        return Ok(path.to_string());
    }
    if path.is_empty() {
        return Err(ENOENT);
    }
    match m.fw.libc.fd_guest_paths.get(&dirfd) {
        Some(dir) if m.fs.is_dir(dir) => Ok(format!("{}/{path}", dir.trim_end_matches('/'))),
        Some(_) => Err(ENOTDIR),
        None if m.fw.libc.fds.contains_key(&dirfd) || (0..3).contains(&dirfd) => Err(ENOTDIR),
        None => Err(EBADF),
    }
}

fn open_path(m: &mut Machine, path: GuestPtr, flags: i32) -> i32 {
    let Some(path) = super::user_path(m, path) else {
        return -1;
    };
    open_guest(m, &path, flags)
}

fn remember_path(m: &mut Machine, fd: i32, guest: &str, host: std::path::PathBuf) {
    let norm = m.fs.normalize(guest);
    m.fw.libc.fd_guest_paths.insert(fd, norm);
    m.fw.libc.fd_paths.insert(fd, host);
}

fn open_guest(m: &mut Machine, path: &str, flags: i32) -> i32 {
    let path = path.to_string();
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
            if let Ok(file) = open_host_dir(&hp.host) {
                let fd = alloc_fd(m, Fd::File(file));
                remember_path(m, fd, &path, hp.host);
                return fd;
            }
        }
    }
    match open_host(m, &path, &f) {
        Ok(file) => {
            let fd = alloc_fd(m, Fd::File(file));
            if let Some(hp) = m.fs.resolve(&path) {
                remember_path(m, fd, &path, hp.host);
            }
            fd
        }
        Err(e) => {
            set_errno(m, e);
            -1
        }
    }
}

fn close(m: &mut Machine) {
    let (fd,): (i32,) = m.args();
    if close_fd(m, fd) {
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
        Some(Fd::Socket(_) | Fd::Random | Fd::Pipe { .. } | Fd::Kqueue(_)) => return Err(29),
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
        Some(Fd::Kqueue(_)) => {
            set_errno(m, 6);
            -1
        }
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

pub fn read_file_range(m: &mut Machine, fd: i32, off: u64, len: Option<u64>) -> Result<Vec<u8>, i32> {
    match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::File(f)) => {
            let result = (|| -> std::io::Result<Vec<u8>> {
                let saved = f.stream_position()?;
                f.seek(SeekFrom::Start(off))?;
                let mut out = Vec::new();
                match len {
                    Some(n) => {
                        Read::by_ref(f).take(n).read_to_end(&mut out)?;
                    }
                    None => {
                        f.read_to_end(&mut out)?;
                    }
                }
                f.seek(SeekFrom::Start(saved))?;
                Ok(out)
            })();
            result.map_err(|_| 5)
        }
        Some(_) => Err(45),
        None => Err(9),
    }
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
        Some(Fd::Socket(_) | Fd::Random | Fd::Pipe { .. } | Fd::Kqueue(_)) => {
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
        Some(Fd::Socket(_) | Fd::Random | Fd::Pipe { .. } | Fd::Kqueue(_)) => {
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
            Some(Fd::Kqueue(_)) => {
                set_errno(m, 6);
                -1
            }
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
pub(crate) fn path_stat(path: &Path) -> Option<(std::fs::Metadata, Option<(u32, u64)>)> {
    use std::os::windows::fs::OpenOptionsExt;
    let opened = std::fs::OpenOptions::new().access_mode(0).custom_flags(0x0200_0000).open(path);
    match opened.as_ref().map(|f| f.metadata()) {
        Ok(Ok(meta)) => Some((meta, opened.ok().and_then(|f| file_identity(&f)))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        _ => std::fs::metadata(path).ok().map(|meta| (meta, None)),
    }
}

#[cfg(windows)]
fn open_host_dir(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).custom_flags(0x0200_0000).open(path)
}

#[cfg(unix)]
fn open_host_dir(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

#[cfg(unix)]
fn file_identity(f: &File) -> Option<(u32, u64)> {
    use std::os::unix::fs::MetadataExt;
    f.metadata().ok().map(|m| (m.dev() as u32, m.ino()))
}

#[cfg(unix)]
pub(crate) fn path_stat(path: &Path) -> Option<(std::fs::Metadata, Option<(u32, u64)>)> {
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

const S_IFIFO: u16 = 0o010000;
const S_IFCHR: u16 = 0o020000;
const S_IFSOCK: u16 = 0o140000;
const DEVFS_DEV: u32 = 0x0300_0000;
const RANDOM_MAJOR: u32 = 14;

fn random_minor(path: &str) -> Option<u32> {
    match path {
        "/dev/random" => Some(0),
        "/dev/urandom" => Some(1),
        _ => None,
    }
}

fn write_node_stat(m: &mut Machine, out: GuestPtr, dev: u32, mode: u16, ino: u64, rdev: u32, blksize: u32) {
    let now = crate::clock::unix_now() as u32;
    let mem = m.mem_mut();
    mem.fill(out, 0, 108);
    mem.write_u32(out, dev);
    mem.write_u16(out + 4, mode);
    mem.write_u16(out + 6, 1);
    mem.write_u64(out + 8, ino);
    mem.write_u32(out + 16, 501);
    mem.write_u32(out + 20, 501);
    mem.write_u32(out + 24, rdev);
    for ts in [28, 36, 44, 52] {
        mem.write_u32(out + ts, now);
    }
    mem.write_u32(out + 76, blksize);
}

fn write_random_stat(m: &mut Machine, out: GuestPtr, minor: u32) {
    write_node_stat(m, out, DEVFS_DEV, S_IFCHR | 0o666, 300 + minor as u64, RANDOM_MAJOR << 24 | minor, 4096);
}

fn stat_path(m: &mut Machine, path: &str, out: GuestPtr) -> i32 {
    if let Some(minor) = random_minor(path) {
        write_random_stat(m, out, minor);
        return 0;
    }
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
        Some(Fd::Random) => {
            write_random_stat(m, out, 1);
            m.ret_i32(0);
            return;
        }
        Some(Fd::Pipe { socket, .. }) => {
            let mode = if *socket { S_IFSOCK | 0o666 } else { S_IFIFO | 0o600 };
            write_node_stat(m, out, 0, mode, 0, 0, PIPE_CAPACITY as u32);
            m.ret_i32(0);
            return;
        }
        Some(Fd::Socket(_)) => {
            write_node_stat(m, out, 0, S_IFSOCK | 0o666, 0, 0, 131072);
            m.ret_i32(0);
            return;
        }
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

fn syscall(m: &mut Machine) {
    let (number, a, b, c, d): (u32, u32, u32, u32, u32) = m.args();
    let forward = match number {
        3 => Some("_read"),
        4 => Some("_write"),
        5 => Some("_open"),
        6 => Some("_close"),
        10 => Some("_unlink"),
        26 => Some("_ptrace"),
        33 => Some("_access"),
        128 => Some("_rename"),
        136 => Some("_mkdir"),
        137 => Some("_rmdir"),
        188 => Some("_stat"),
        189 => Some("_fstat"),
        190 => Some("_lstat"),
        _ => None,
    };
    if let Some(symbol) = forward {
        crate::dyld::tail_call(m, symbol, &[a, b, c, d]);
        return;
    }
    match number {
        2 => {
            super::set_errno(m, 1);
            m.ret_i32(-1);
        }
        20 => m.ret_i32(4242),
        39 => m.ret_i32(1),
        24 | 25 | 43 | 47 => m.ret_u32(501),
        372 => {
            let tid = crate::thread::current_id(m);
            m.ret_u64(0x1_0000 + tid as u64);
        }
        _ => m.crash(&format!("syscall({number}) is not implemented")),
    }
}

fn getuid(m: &mut Machine) {
    m.ret_u32(501);
}

fn setuid(m: &mut Machine) {
    let (uid,): (u32,) = m.args();
    if uid == 501 {
        m.ret_i32(0);
    } else {
        super::set_errno(m, 1);
        m.ret_i32(-1);
    }
}

fn confstr(m: &mut Machine) {
    let (name, buf, len): (i32, GuestPtr, u32) = m.args();
    let home = m.fs.guest_home().to_string();
    let value = match name {
        1 => "/usr/bin:/bin:/usr/sbin:/sbin".to_string(),
        65536 => format!("{home}/"),
        65537 => format!("{home}/tmp/"),
        65538 => format!("{home}/Library/Caches/"),
        _ => {
            super::set_errno(m, 22);
            m.ret_u32(0);
            return;
        }
    };
    let bytes = value.as_bytes();
    if buf != 0 && len > 0 {
        let n = (bytes.len() as u32).min(len - 1) as usize;
        m.mem_mut().write_bytes(buf, &bytes[..n]);
        m.mem_mut().write_u8(buf + n as u32, 0);
    }
    m.ret_u32(bytes.len() as u32 + 1);
}

fn memory_notification_level(m: &mut Machine) {
    m.ret_u32(0);
}

fn pid_for_task(m: &mut Machine) {
    let (_task, out): (u32, GuestPtr) = m.args();
    if out != 0 {
        m.mem_mut().write_u32(out, 4242);
    }
    m.ret_i32(0);
}

fn setiopolicy_np(m: &mut Machine) {
    let (iotype, scope, _policy): (i32, i32, i32) = m.args();
    if iotype != 0 || !(0..=2).contains(&scope) {
        super::set_errno(m, 22);
        m.ret_i32(-1);
        return;
    }
    m.ret_i32(0);
}

fn mlock(m: &mut Machine) {
    let (_addr, _len): (GuestPtr, u32) = m.args();
    m.ret_i32(0);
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
    let ready_r: Vec<i32> = want_r.iter().copied().filter(|fd| select_readable(m, *fd)).collect();
    let ready_w: Vec<i32> = want_w.iter().copied().filter(|fd| select_writable(m, *fd)).collect();
    if ready_r.is_empty() && ready_w.is_empty() && timeout == 0 && !want_r.is_empty() {
        let watched = want_r.clone();
        if !crate::thread::wait_until(m, "select() on sockets", move |m| watched.iter().any(|fd| select_readable(m, *fd))) {
            return;
        }
        let ready: Vec<i32> = want_r.iter().copied().filter(|fd| select_readable(m, *fd)).collect();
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
        None => select_readable(m, fd),
    }
}

fn fd_writable(m: &Machine, fd: i32) -> bool {
    match crate::net::sock::readiness(m, fd) {
        Some((_, w)) => w,
        None => select_writable(m, fd),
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
        set_h_errno(m, 1);
        m.ret_u32(0);
        return;
    };
    let h = fill_hostent(m, n, addr);
    m.ret_u32(h);
}

fn getipnodebyname(m: &mut Machine) {
    let (name, af, flags, err): (GuestPtr, i32, i32, GuestPtr) = m.args();
    let n = if name == 0 { String::new() } else { m.mem().cstr(name) };
    let set_err = |m: &mut Machine, code: i32| {
        if err != 0 {
            m.mem_mut().write_u32(err, code as u32);
        }
    };
    if af != 2 && af != 30 {
        set_err(m, 3);
        m.ret_u32(0);
        return;
    }
    let found = if n.eq_ignore_ascii_case("localhost") || n.eq_ignore_ascii_case(crate::uikit::device_model()) {
        Ok(vec![std::net::IpAddr::from([127, 0, 0, 1])])
    } else if let Some(ip) = crate::net::dns::literal(&n) {
        Ok(vec![ip])
    } else if crate::net::enabled(m) {
        match crate::net::dns::lookup(m, &n) {
            Some(r) => r,
            None => return,
        }
    } else {
        Err(0)
    };
    let list = match &found {
        Ok(l) => l.clone(),
        Err(_) => Vec::new(),
    };
    let v6: Vec<[u8; 16]> = list.iter().filter_map(|ip| match ip {
        std::net::IpAddr::V6(a) => Some(a.octets()),
        _ => None,
    }).collect();
    let v4: Vec<[u8; 4]> = list.iter().filter_map(|ip| match ip {
        std::net::IpAddr::V4(a) => Some(a.octets()),
        _ => None,
    }).collect();
    let mapped = flags & 0x800 != 0;
    let addrs: Vec<Vec<u8>> = if af == 2 {
        v4.iter().map(|a| a.to_vec()).collect()
    } else {
        let mut out: Vec<Vec<u8>> = v6.iter().map(|a| a.to_vec()).collect();
        if mapped && (out.is_empty() || flags & 0x100 != 0) {
            out.extend(v4.iter().map(|a| std::net::Ipv4Addr::from(*a).to_ipv6_mapped().octets().to_vec()));
        }
        out
    };
    if addrs.is_empty() {
        let code = match found {
            Ok(_) => 4,
            Err(e) if e == crate::net::dns::EAI_AGAIN => 2,
            Err(_) => 1,
        };
        set_err(m, code);
        m.ret_u32(0);
        return;
    }
    let len = if af == 2 { 4u32 } else { 16 };
    let count = addrs.len() as u32;
    let mut name_bytes = n.into_bytes();
    name_bytes.truncate(255);
    let size = 20 + 4 + (count + 1) * 4 + count * len + name_bytes.len() as u32 + 1;
    let h = m.heap.alloc(size);
    let aliases = h + 20;
    let ptrs = aliases + 4;
    let bytes = ptrs + (count + 1) * 4;
    let name_buf = bytes + count * len;
    let mem = m.mem_mut();
    mem.write_u32(aliases, 0);
    for (i, a) in addrs.iter().enumerate() {
        let at = bytes + i as u32 * len;
        mem.write_bytes(at, a);
        mem.write_u32(ptrs + i as u32 * 4, at);
    }
    mem.write_u32(ptrs + count * 4, 0);
    mem.write_cstr(name_buf, &name_bytes);
    mem.write_u32(h, name_buf);
    mem.write_u32(h + 4, aliases);
    mem.write_u32(h + 8, af as u32);
    mem.write_u32(h + 12, len);
    mem.write_u32(h + 16, ptrs);
    set_err(m, 0);
    m.ret_u32(h);
}

fn freehostent(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    if h != 0 {
        m.heap.free(h);
    }
}

fn gethostbyaddr(m: &mut Machine) {
    let (addr, len, family): (GuestPtr, u32, i32) = m.args();
    if family == 2 && len == 4 && addr != 0 {
        let b = m.mem().bytes(addr, 4).to_vec();
        let ip = std::net::Ipv4Addr::new(b[0], b[1], b[2], b[3]);
        if ip.is_loopback() {
            let h = fill_hostent(m, "localhost".to_string(), ip);
            m.ret_u32(h);
            return;
        }
    }
    set_h_errno(m, 1);
    m.ret_u32(0);
}

fn fill_hostent(m: &mut Machine, n: String, addr: std::net::Ipv4Addr) -> GuestPtr {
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
    h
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
    ("_creat", creat),
    ("_openat", openat),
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
    ("_syscall", syscall),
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
    ("_gethostbyaddr", gethostbyaddr),
    ("_getipnodebyname", getipnodebyname),
    ("_freehostent", freehostent),
    ("_herror", herror),
    ("_hstrerror", hstrerror),
    ("_getservbyname", getservbyname),
    ("_rmdir", rmdir),
    ("_symlink", symlink),
    ("_fsync", fsync),
    ("_ftruncate", ftruncate),
    ("_getpagesize", getpagesize),
    ("_getgid", getgid),
    ("_getegid", getgid),
    ("_realpath", realpath),
    ("_realpath$DARWIN_EXTSN", realpath),
    ("_shm_open", shm_open),
    ("_shm_unlink", shm_unlink),
    ("_ptrace", ptrace),
    ("_aio_read", aio_read),
    ("_aio_error", aio_error),
    ("_aio_return", aio_return),
    ("_getppid", getppid),
    ("_mprotect", mprotect),
    ("_mlock", mlock),
    ("_pid_for_task", pid_for_task),
    ("_setiopolicy_np", setiopolicy_np),
    ("_confstr", confstr),
    ("_OSMemoryNotificationCurrentLevel", memory_notification_level),
    ("_munlock", mlock),
    ("_setuid", setuid),
    ("_readlink", readlink),
    ("_gethostname", gethostname),
    ("_getdomainname", getdomainname),
    ("_writev", writev),
    ("_chmod", chmod),
    ("_dup2", dup2),
    ("_dup", dup),
    ("_umask", umask),
    ("_fchmod", fchmod),
    ("_chown", chown),
    ("_link", link),
    ("_setsid", setsid),
    ("_getloadavg", getloadavg),
    ("_execv", denied),
    ("_execve", denied),
    ("_fork", denied),
    ("_waitpid", waitpid),
    ("_flock", flock),
    ("_getdtablesize", getdtablesize),
    ("_truncate", truncate),
    ("_execl", denied),
    ("_execlp", denied),
    ("_execvp", denied),
    ("_getpriority", getpriority),
    ("_setpriority", setpriority),
    ("_getrusage", getrusage),
    ("_isatty", isatty),
    ("_tcgetattr", not_a_tty),
    ("_tcsetattr", not_a_tty),
    ("_tcflush", not_a_tty),
    ("_madvise", madvise),
    ("_sys_icache_invalidate", sys_icache_invalidate),
    ("_sysconf", sysconf),
    ("_utime", utime),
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
    let code = h_errno(m);
    let text = h_error_text(code);
    let prefix = if s == 0 { String::new() } else { m.mem().cstr(s) };
    let line = if prefix.is_empty() { format!("{text}\n") } else { format!("{prefix}: {text}\n") };
    super::write_stderr(line.as_bytes());
}

fn hstrerror(m: &mut Machine) {
    let (e,): (i32,) = m.args();
    let p = m.alloc_static_cstr(h_error_text(e));
    m.ret_u32(p);
}

const ENOENT: i32 = 2;

const EBADF: i32 = 9;

const EACCES: i32 = 13;

const EEXIST: i32 = 17;

const ENOTDIR: i32 = 20;

const EINVAL: i32 = 22;

const ENOTEMPTY: i32 = 66;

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
            if crate::payload::read_dir(&hp.host).map(|mut d| d.next().is_some()).unwrap_or(false) {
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

fn getpagesize(m: &mut Machine) {
    m.ret_u32(4096);
}

fn getgid(m: &mut Machine) {
    m.ret_u32(501);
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

fn ptrace(m: &mut Machine) {
    let (request, _pid, _addr, _data): (i32, i32, GuestPtr, i32) = m.args();
    if request != 31 {
        m.crash(&format!("ptrace request {request} is not implemented yet"));
    }
    m.ret_i32(0);
}

const EINPROGRESS: i32 = 36;

fn aio_read(m: &mut Machine) {
    let (cb,): (GuestPtr,) = m.args();
    let fd = m.mem().read_u32(cb) as i32;
    let off = m.mem().read_u64(cb + 4) as i64;
    let buf = m.mem().read_u32(cb + 12);
    let n = m.mem().read_u32(cb + 16);
    let r = super::posix::pread_fd(m, fd, buf, n, off);
    let result = match r {
        Ok(k) => (k as i32, 0),
        Err(e) => (-1, e),
    };
    m.fw.libc.extra3.aio.insert(cb, result);
    m.ret_i32(0);
}

fn aio_error(m: &mut Machine) {
    let (cb,): (GuestPtr,) = m.args();
    let r = match m.fw.libc.extra3.aio.get(&cb) {
        Some((_, e)) => *e,
        None => EINPROGRESS,
    };
    m.ret_i32(r);
}

fn aio_return(m: &mut Machine) {
    let (cb,): (GuestPtr,) = m.args();
    match m.fw.libc.extra3.aio.remove(&cb) {
        Some((r, e)) => {
            if r < 0 {
                set_errno(m, e);
            }
            m.ret_i32(r);
        }
        None => {
            set_errno(m, EINVAL);
            m.ret_i32(-1);
        }
    }
}

fn getppid(m: &mut Machine) {
    m.ret_i32(1);
}

fn mprotect(m: &mut Machine) {
    let (addr, len, prot): (GuestPtr, u32, u32) = m.args();
    if addr & 0xfff != 0 {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    if len == 0 {
        m.ret_i32(0);
        return;
    }
    if !m.mem().is_valid(addr, len) {
        set_errno(m, 12);
        m.ret_i32(-1);
        return;
    }
    super::mach::set_protection(m, addr, len, prot);
    m.ret_i32(0);
}

fn readlink(m: &mut Machine) {
    let (path, buf, size): (GuestPtr, GuestPtr, u32) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    match m.fs.link_target(&p) {
        Some(t) => {
            let b = t.as_bytes();
            let k = b.len().min(size as usize);
            m.mem_mut().write_bytes(buf, &b[..k]);
            m.ret_i32(k as i32);
        }
        None => {
            let exists = m.fs.is_dir(&p) || m.fs.resolve(&p).is_some_and(|h| h.host.exists());
            set_errno(m, if exists { EINVAL } else { ENOENT });
            m.ret_i32(-1);
        }
    }
}

fn getdomainname(m: &mut Machine) {
    let (buf, len): (GuestPtr, i32) = m.args();
    let host = crate::uikit::device_model();
    let domain = host.split_once('.').map(|(_, d)| d).unwrap_or("").as_bytes();
    if len < 0 || (len as usize) <= domain.len() {
        super::set_errno(m, 22);
        m.ret_i32(-1);
        return;
    }
    m.mem_mut().write_cstr(buf, domain);
    m.ret_i32(0);
}

fn gethostname(m: &mut Machine) {
    let (buf, len): (GuestPtr, u32) = m.args();
    let name = crate::uikit::device_model().as_bytes();
    if (len as usize) <= name.len() {
        super::set_errno(m, 63);
        m.ret_i32(-1);
        return;
    }
    m.mem_mut().write_cstr(buf, name);
    m.ret_i32(0);
}

fn writev(m: &mut Machine) {
    let (fd, iov, count): (i32, GuestPtr, i32) = m.args();
    if !(0..=1024).contains(&count) {
        super::set_errno(m, 22);
        m.ret_i32(-1);
        return;
    }
    let mut all = Vec::new();
    for i in 0..count as u32 {
        let base = m.mem().read_u32(iov + i * 8);
        let len = m.mem().read_u32(iov + i * 8 + 4);
        all.extend_from_slice(m.mem().bytes(base, len));
    }
    let r = super::posix::write_fd(m, fd, &all);
    m.ret_i32(r);
}

const EPERM: i32 = 1;

const ESRCH: i32 = 3;

const ECHILD: i32 = 10;

const EISDIR: i32 = 21;

const ENOTTY: i32 = 25;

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

fn duplicate(m: &mut Machine, old: i32) -> Option<Fd> {
    let copy = match m.fw.libc.fds.get(&old) {
        Some(Fd::File(f)) => match f.try_clone() {
            Ok(c) => Fd::File(c),
            Err(_) => {
                set_errno(m, EBADF);
                return None;
            }
        },
        Some(Fd::Random) => Fd::Random,
        Some(Fd::Pipe { rx, tx, nonblocking, socket }) => Fd::Pipe { rx: *rx, tx: *tx, nonblocking: *nonblocking, socket: *socket },
        Some(Fd::Kqueue(id)) => Fd::Kqueue(*id),
        Some(Fd::Socket(_)) => m.crash("dup of a socket is not implemented yet"),
        None if (0..3).contains(&old) => m.crash("dup of a standard stream is not implemented yet"),
        None => {
            set_errno(m, EBADF);
            return None;
        }
    };
    pipe_ref(m, &copy, 1);
    Some(copy)
}

fn copy_paths(m: &mut Machine, old: i32, new: i32) {
    match m.fw.libc.fd_guest_paths.get(&old).cloned() {
        Some(p) => m.fw.libc.fd_guest_paths.insert(new, p),
        None => m.fw.libc.fd_guest_paths.remove(&new),
    };
    match m.fw.libc.fd_paths.get(&old).cloned() {
        Some(p) => m.fw.libc.fd_paths.insert(new, p),
        None => m.fw.libc.fd_paths.remove(&new),
    };
}

fn dup(m: &mut Machine) {
    let (old,): (i32,) = m.args();
    let r = match duplicate(m, old) {
        Some(copy) => {
            let fd = alloc_fd(m, copy);
            copy_paths(m, old, fd);
            fd
        }
        None => -1,
    };
    m.ret_i32(r);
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
    let Some(copy) = duplicate(m, old) else {
        m.ret_i32(-1);
        return;
    };
    if let Some(old_fd) = m.fw.libc.fds.insert(new, copy) {
        pipe_ref(m, &old_fd, -1);
        super::kqueue::fd_closed(m, new, &old_fd);
    }
    copy_paths(m, old, new);
    m.ret_i32(new);
}

const DEFAULT_UMASK: u32 = 0o022;

fn umask(m: &mut Machine) {
    let (mask,): (u32,) = m.args();
    let old = m.fw.libc.umask.replace(mask & 0o777).unwrap_or(DEFAULT_UMASK);
    m.ret_u32(old);
}

fn apply_mode(file: &File, mode: u32) -> std::io::Result<()> {
    let mut perms = file.metadata()?.permissions();
    perms.set_readonly(mode & 0o222 == 0);
    file.set_permissions(perms)
}

fn fchmod(m: &mut Machine) {
    let (fd, mode): (i32, u32) = m.args();
    let r = match m.fw.libc.fds.get(&fd) {
        Some(Fd::File(f)) => apply_mode(f, mode).map_err(|_| EPERM),
        Some(_) => Err(EINVAL),
        None => Err(EBADF),
    };
    match r {
        Ok(()) => m.ret_i32(0),
        Err(e) => {
            set_errno(m, e);
            m.ret_i32(-1);
        }
    }
}

fn chown(m: &mut Machine) {
    let (path, uid, gid): (GuestPtr, u32, u32) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    if m.fs.resolve(&p).filter(|h| h.host.exists()).is_none() && !m.fs.is_virtual_dir(&p) {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    }
    let own = |id: u32| id == 501 || id == u32::MAX;
    if own(uid) && own(gid) {
        m.ret_i32(0);
    } else {
        set_errno(m, EPERM);
        m.ret_i32(-1);
    }
}

fn link(m: &mut Machine) {
    let (from, to): (GuestPtr, GuestPtr) = m.args();
    let (Some(src), Some(dst)) = (user_path(m, from), user_path(m, to)) else {
        m.ret_i32(-1);
        return;
    };
    let r = match (m.fs.resolve(&src), m.fs.resolve(&dst)) {
        (Some(s), _) if !s.host.exists() => Err(ENOENT),
        (Some(s), _) if s.host.is_dir() => Err(EPERM),
        (Some(_), Some(d)) if d.host.exists() => Err(EEXIST),
        (Some(_), Some(d)) if !d.writable => Err(EACCES),
        (Some(s), Some(d)) => std::fs::hard_link(&s.host, &d.host).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ENOENT,
            std::io::ErrorKind::AlreadyExists => EEXIST,
            _ => EACCES,
        }),
        _ => Err(ENOENT),
    };
    match r {
        Ok(()) => m.ret_i32(0),
        Err(e) => {
            set_errno(m, e);
            m.ret_i32(-1);
        }
    }
}

fn setsid(m: &mut Machine) {
    set_errno(m, EPERM);
    m.ret_i32(-1);
}

fn getloadavg(m: &mut Machine) {
    let (out, n): (GuestPtr, i32) = m.args();
    if n < 0 {
        m.ret_i32(-1);
        return;
    }
    let count = n.min(3);
    let load = m.threads.list.len() as f64;
    for i in 0..count as u32 {
        m.mem_mut().write_u64(out + i * 8, load.to_bits());
    }
    m.ret_i32(count);
}

pub fn h_errno_cell(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.h_errno_cell == 0 {
        let cell = m.alloc_static(4);
        let v = m.fw.libc.h_errno;
        m.mem_mut().write_u32(cell, v as u32);
        m.fw.libc.h_errno_cell = cell;
    }
    m.fw.libc.h_errno_cell
}

pub fn set_h_errno(m: &mut Machine, v: i32) {
    m.fw.libc.h_errno = v;
    let cell = m.fw.libc.h_errno_cell;
    if cell != 0 {
        m.mem_mut().write_u32(cell, v as u32);
    }
}

pub fn h_errno(m: &mut Machine) -> i32 {
    let cell = m.fw.libc.h_errno_cell;
    if cell != 0 {
        m.fw.libc.h_errno = m.mem().read_i32(cell);
    }
    m.fw.libc.h_errno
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

fn sys_icache_invalidate(m: &mut Machine) {
    let (addr, len): (GuestPtr, u32) = m.args();
    m.cpu.invalidate_code(addr, len);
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

#[cfg(test)]
mod tests {
    #[test]
    fn creat_truncates_and_opens_for_writing_only() {
        let mut b = crate::testbench::Bench::new();
        let p = format!("{}/tmp/creat.bin", b.m.fs.guest_home());
        let path = b.cstr(&p);
        let data = b.alloc(8);
        b.write(data, b"abcdefgh");
        let fd = b.call_u32("_creat", &[path, 0o644]);
        assert!(fd as i32 >= 3);
        assert_eq!(b.call_u32("_write", &[fd, data, 8]), 8);
        assert_eq!(b.call_u32("_read", &[fd, data, 8]) as i32, -1);
        assert_eq!(b.call_u32("_close", &[fd]), 0);
        let fd = b.call_u32("_creat", &[path, 0o644]);
        assert_eq!(b.call_u32("_write", &[fd, data, 3]), 3);
        b.call_u32("_close", &[fd]);
        let st = b.alloc(108);
        assert_eq!(b.call_u32("_stat", &[path, st]), 0);
        assert_eq!(b.read_u32(st + 60), 3);
    }

    #[test]
    fn random_devices_stat_as_character_devices() {
        let mut b = crate::testbench::Bench::new();
        let path = b.cstr("/dev/urandom");
        let fd = b.call_u32("_open", &[path, 0x4]);
        assert!(fd as i32 >= 3);
        let st = b.alloc(108);
        assert_eq!(b.call_u32("_fstat", &[fd, st]), 0);
        let mode = b.read_u32(st + 4) & 0xffff;
        assert_eq!(mode & 0o170000, 0o020000);
        assert_eq!(b.read_u32(st + 24), 14 << 24 | 1);
        let random = b.cstr("/dev/random");
        let st2 = b.alloc(108);
        assert_eq!(b.call_u32("_stat", &[random, st2]), 0);
        assert_eq!(b.read_u32(st2 + 24), 14 << 24);
        assert_ne!(b.read_u32(st + 8), b.read_u32(st2 + 8));
        let buf = b.alloc(32);
        assert_eq!(b.call_u32("_read", &[fd, buf, 32]), 32);
        assert_eq!(b.call_u32("_close", &[fd]), 0);
    }

    #[test]
    fn select_reports_random_device_readable() {
        let mut b = crate::testbench::Bench::new();
        let path = b.cstr("/dev/urandom");
        let fd = b.call_u32("_open", &[path, 0x4]);
        let set = b.alloc(128);
        b.write(set + (fd / 32) * 4, &(1u32 << (fd % 32)).to_le_bytes());
        let tv = b.alloc(8);
        b.write(tv, &[0, 0, 0, 0, 0x10, 0x27, 0, 0]);
        assert_eq!(b.call_u32("_select", &[fd + 1, set, 0, 0, tv]), 1);
        assert_ne!(b.read_u32(set + (fd / 32) * 4) & (1 << (fd % 32)), 0);
    }

    #[test]
    fn pipes_stat_as_fifos() {
        let mut b = crate::testbench::Bench::new();
        let fds = b.alloc(8);
        assert_eq!(b.call_u32("_pipe", &[fds]), 0);
        let rd = b.read_u32(fds);
        let st = b.alloc(108);
        assert_eq!(b.call_u32("_fstat", &[rd, st]), 0);
        assert_eq!(b.read_u32(st + 4) & 0o170000, 0o010000);
    }

    #[test]
    fn reverse_lookup_and_domain_name() {
        let mut b = crate::testbench::Bench::new();
        let lo = b.bytes(&[127, 0, 0, 1]);
        let h = b.call_u32("_gethostbyaddr", &[lo, 4, 2]);
        assert_ne!(h, 0);
        let name = b.read_u32(h);
        assert_eq!(b.read_cstr(name), "localhost");
        let other = b.bytes(&[192, 0, 2, 1]);
        assert_eq!(b.call_u32("_gethostbyaddr", &[other, 4, 2]), 0);
        assert_eq!(super::h_errno(&mut b.m), 1);
        let cell = super::h_errno_cell(&mut b.m);
        assert_eq!(b.read_u32(cell), 1);
        let buf = b.alloc(64);
        assert_eq!(b.call_u32("_getdomainname", &[buf, 64]), 0);
        let host = crate::uikit::device_model();
        assert_eq!(b.read_cstr(buf), host.split_once('.').map(|(_, d)| d).unwrap_or(""));
    }

    #[test]
    fn openat_resolves_relative_paths_against_a_directory_descriptor() {
        let mut b = crate::testbench::Bench::new();
        let home = b.m.fs.guest_home().to_string();
        let dir = b.cstr(&format!("{home}/tmp/at"));
        assert_eq!(b.call_u32("_mkdir", &[dir, 0o755]), 0);
        let dirfd = b.call_u32("_open", &[dir, 0]);
        assert!(dirfd as i32 >= 3);
        let name = b.cstr("inner.txt");
        let fd = b.call_u32("_openat", &[dirfd, name, 0x601, 0o644]);
        assert!(fd as i32 >= 3);
        let data = b.cstr("at!");
        assert_eq!(b.call_u32("_write", &[fd, data, 3]), 3);
        b.call_u32("_close", &[fd]);
        let full = b.cstr(&format!("{home}/tmp/at/inner.txt"));
        let again = b.call_u32("_openat", &[-2i32 as u32, full, 0, 0]);
        let buf = b.alloc(8);
        assert_eq!(b.call_u32("_read", &[again, buf, 8]), 3);
        assert_eq!(b.read(buf, 3), b"at!".to_vec());
        let dup = b.call_u32("_dup", &[dirfd]);
        let viadup = b.call_u32("_openat", &[dup, name, 0, 0]);
        assert!(viadup as i32 >= 3);
        let missing = b.cstr("x");
        assert_eq!(b.call_u32("_openat", &[again, missing, 0, 0]) as i32, -1);
        let errno = b.call_u32("___error", &[]);
        assert_eq!(b.read_u32(errno), 20);
        assert_eq!(b.call_u32("_openat", &[999, missing, 0, 0]) as i32, -1);
        assert_eq!(b.read_u32(errno), 9);
        for f in [again, viadup, dup, dirfd] {
            b.call_u32("_close", &[f]);
        }
    }
}
