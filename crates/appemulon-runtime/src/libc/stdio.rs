use super::printf;
use crate::abi::VaList;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use super::set_errno;

const FILE_STRUCT_SIZE: u32 = 88;

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Stream {
    Disk(#[serde(with = "crate::savestate::file")] File),
    Stdout,
    Stderr,
    Stdin,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct GuestFile {
    pub stream: Stream,
    pub eof: bool,
    pub error: bool,
    pub unget: Vec<u8>,
    pub fd: i32,
    #[serde(default)]
    pub orientation: i32,
}

fn attach_fd(m: &mut Machine, f: GuestPtr, file: &File) -> i32 {
    let fd = match file.try_clone() {
        Ok(c) => super::posix::alloc_fd(m, super::posix::Fd::File(c)),
        Err(e) => m.crash(&format!("could not give a file descriptor to FILE* {f:#x}: {e}")),
    };
    m.mem_mut().write_u16(f + 14, fd as u16);
    fd
}

fn detach_fd(m: &mut Machine, fd: i32) {
    if fd >= 3 {
        m.fw.libc.fds.remove(&fd);
    }
}

fn insert_disk_file(m: &mut Machine, f: GuestPtr, file: File) {
    let fd = attach_fd(m, f, &file);
    m.fw.libc.files.insert(f, GuestFile { stream: Stream::Disk(file), eof: false, error: false, unget: Vec::new(), fd, orientation: 0 });
}

pub fn ensure_std_files(m: &mut Machine) {
    if m.fw.libc.stdio_ptrs != 0 {
        return;
    }
    let ptrs = m.alloc_static(12);
    let make = |m: &mut Machine, stream: Stream| {
        let f = m.alloc_static(FILE_STRUCT_SIZE);
        let fd = match stream {
            Stream::Stdin => 0,
            Stream::Stdout => 1,
            _ => 2,
        };
        m.mem_mut().write_u16(f + 14, fd as u16);
        m.fw.libc.files.insert(
            f,
            GuestFile {
                stream,
                eof: false,
                error: false,
                unget: Vec::new(),
                fd,
                orientation: 0,
            },
        );
        f
    };
    let stdin = make(m, Stream::Stdin);
    let stdout = make(m, Stream::Stdout);
    let stderr = make(m, Stream::Stderr);
    m.mem_mut().write_u32(ptrs, stdin);
    m.mem_mut().write_u32(ptrs + 4, stdout);
    m.mem_mut().write_u32(ptrs + 8, stderr);
    m.fw.libc.stdin_file = stdin;
    m.fw.libc.stdout_file = stdout;
    m.fw.libc.stderr_file = stderr;
    m.fw.libc.stdio_ptrs = ptrs;
}

pub fn write_stderr(bytes: &[u8]) {
    let mut e = std::io::stderr().lock();
    let _ = e.write_all(bytes);
    let _ = e.flush();
}

pub fn flush_all(m: &mut Machine) {
    for f in m.fw.libc.files.values_mut() {
        if let Stream::Disk(file) = &mut f.stream {
            let _ = file.flush();
        }
    }
    let _ = std::io::stdout().flush();
}

pub struct OpenFlags {
    pub read: bool,
    pub write: bool,
    pub append: bool,
    pub create: bool,
    pub truncate: bool,
    pub exclusive: bool,
}

pub fn open_host(m: &mut Machine, path: &str, f: &OpenFlags) -> Result<File, i32> {
    let Some(hp) = m.fs.resolve(path) else {
        return Err(if f.write { 13 } else { 2 });
    };
    if (f.write || f.create || f.truncate || f.append) && !hp.writable {
        return Err(if hp.host.exists() { 13 } else { 30 });
    }
    if hp.host.is_dir() && f.write {
        return Err(21);
    }
    let mut o = OpenOptions::new();
    o.read(f.read || !f.write);
    o.write(f.write && !f.append);
    o.append(f.append);
    if f.exclusive && f.create {
        o.create_new(true);
    } else {
        o.create(f.create);
    }
    o.truncate(f.truncate && !f.append);
    o.open(&hp.host).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => 2,
        std::io::ErrorKind::PermissionDenied => 13,
        std::io::ErrorKind::AlreadyExists => 17,
        _ => 5,
    })
}

pub fn replace_stream(m: &mut Machine, f: GuestPtr, file: File) {
    let old = file_entry(m, f).fd;
    detach_fd(m, old);
    let fd = attach_fd(m, f, &file);
    let g = file_entry(m, f);
    g.fd = fd;
    g.stream = Stream::Disk(file);
    g.eof = false;
    g.error = false;
    g.unget.clear();
    g.orientation = 0;
}

pub fn parse_mode(mode: &str) -> Option<OpenFlags> {
    let plus = mode.contains('+');
    let f = match mode.chars().next()? {
        'r' => OpenFlags {
            read: true,
            write: plus,
            append: false,
            create: false,
            truncate: false,
            exclusive: false,
        },
        'w' => OpenFlags {
            read: plus,
            write: true,
            append: false,
            create: true,
            truncate: true,
            exclusive: mode.contains('x'),
        },
        'a' => OpenFlags {
            read: plus,
            write: true,
            append: true,
            create: true,
            truncate: false,
            exclusive: false,
        },
        _ => return None,
    };
    Some(f)
}

fn fopen(m: &mut Machine) {
    let (path, mode): (GuestPtr, GuestPtr) = m.args();
    let Some(path) = super::user_path(m, path) else {
        m.ret_u32(0);
        return;
    };
    let mode = m.mem().cstr(mode);
    if m.options.trace {
        super::write_stderr(format!("[trace]   fopen {path} {mode}
").as_bytes());
    }
    let Some(flags) = parse_mode(&mode) else {
        super::set_errno(m, 22);
        m.ret_u32(0);
        return;
    };
    match open_host(m, &path, &flags) {
        Ok(file) => {
            let f = alloc_file_struct(m);
            insert_disk_file(m, f, file);
            m.ret_u32(f);
        }
        Err(e) => {
            super::set_errno(m, e);
            m.ret_u32(0);
        }
    }
}

fn fdopen(m: &mut Machine) {
    let (fd, mode): (i32, GuestPtr) = m.args();
    let mode = m.mem().cstr(mode);
    if parse_mode(&mode).is_none() {
        super::set_errno(m, 22);
        m.ret_u32(0);
        return;
    }
    let stream = match fd {
        0 => Stream::Stdin,
        1 => Stream::Stdout,
        2 => Stream::Stderr,
        _ => match m.fw.libc.fds.get(&fd) {
            Some(super::posix::Fd::File(file)) => match file.try_clone() {
                Ok(c) => Stream::Disk(c),
                Err(_) => {
                    super::set_errno(m, 24);
                    m.ret_u32(0);
                    return;
                }
            },
            Some(_) => {
                super::set_errno(m, 22);
                m.ret_u32(0);
                return;
            }
            None => {
                super::set_errno(m, 9);
                m.ret_u32(0);
                return;
            }
        },
    };
    let f = alloc_file_struct(m);
    m.mem_mut().write_u16(f + 14, fd as u16);
    m.fw.libc.files.insert(f, GuestFile { stream, eof: false, error: false, unget: Vec::new(), fd, orientation: 0 });
    m.ret_u32(f);
}

pub fn write_to_file(m: &mut Machine, f: GuestPtr, data: &[u8]) {
    stream_write(file(m, f), data);
}

pub fn open_temp_file(m: &mut Machine, path: &str) -> GuestPtr {
    let Some(hp) = m.fs.resolve(path) else { return 0 };
    let Ok(file) = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&hp.host) else { return 0 };
    let f = alloc_file_struct(m);
    insert_disk_file(m, f, file);
    f
}

fn file_entry<'a>(m: &'a mut Machine, f: GuestPtr) -> &'a mut GuestFile {
    file(m, f)
}

fn file<'a>(m: &'a mut Machine, f: GuestPtr) -> &'a mut GuestFile {
    ensure_std_files(m);
    if !m.fw.libc.files.contains_key(&f) {
        m.crash(&format!("stdio call on invalid FILE* {f:#x}"));
    }
    m.fw.libc.files.get_mut(&f).expect("file")
}

pub fn alloc_file_struct(m: &mut Machine) -> GuestPtr {
    let f = match m.fw.libc.file_pool.pop() {
        Some(f) => f,
        None => m.heap.alloc(FILE_STRUCT_SIZE),
    };
    m.mem_mut().fill(f, 0, FILE_STRUCT_SIZE);
    m.mem_mut().write_u16(f + 12, 0x0010);
    f
}

fn fclose(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    ensure_std_files(m);
    if f == 0 {
        super::set_errno(m, 14);
        m.ret_i32(-1);
        return;
    }
    match m.fw.libc.files.remove(&f) {
        Some(mut gf) => {
            if let Stream::Disk(file) = &mut gf.stream {
                let _ = file.flush();
            }
            detach_fd(m, gf.fd);
            if m.heap.is_live(f) {
                m.mem_mut().fill(f, 0, FILE_STRUCT_SIZE);
                m.fw.libc.file_pool.push(f);
            }
            m.ret_i32(0);
        }
        None if m.fw.libc.file_pool.contains(&f) => {
            super::set_errno(m, 9);
            m.ret_i32(-1);
        }
        None => m.crash(&format!("fclose on invalid FILE* {f:#x}")),
    }
}

pub fn stream_write(gf: &mut GuestFile, data: &[u8]) -> usize {
    orient(gf, -1);
    match &mut gf.stream {
        Stream::Disk(file) => match file.write_all(data) {
            Ok(()) => data.len(),
            Err(_) => {
                gf.error = true;
                0
            }
        },
        Stream::Stdout => {
            let mut o = std::io::stdout().lock();
            let _ = o.write_all(data);
            data.len()
        }
        Stream::Stderr => {
            write_stderr(data);
            data.len()
        }
        Stream::Stdin => {
            gf.error = true;
            0
        }
    }
}

fn orient(gf: &mut GuestFile, o: i32) {
    if gf.orientation == 0 {
        gf.orientation = o;
    }
}

fn fwide(m: &mut Machine) {
    let (f, mode): (GuestPtr, i32) = m.args();
    let gf = file(m, f);
    if mode != 0 {
        orient(gf, mode.signum());
    }
    let r = gf.orientation;
    m.ret_i32(r);
}

fn stream_read(gf: &mut GuestFile, buf: &mut [u8]) -> usize {
    orient(gf, -1);
    let mut n = 0;
    while n < buf.len() {
        if let Some(b) = gf.unget.pop() {
            buf[n] = b;
            n += 1;
        } else {
            break;
        }
    }
    let rest = &mut buf[n..];
    let got = match &mut gf.stream {
        Stream::Disk(file) => {
            let mut total = 0;
            while total < rest.len() {
                match file.read(&mut rest[total..]) {
                    Ok(0) => break,
                    Ok(k) => total += k,
                    Err(_) => {
                        gf.error = true;
                        break;
                    }
                }
            }
            total
        }
        Stream::Stdin | Stream::Stdout | Stream::Stderr => 0,
    };
    let total = n + got;
    if total < buf.len() {
        gf.eof = true;
    }
    total
}

fn fread(m: &mut Machine) {
    let (ptr, size, n, f): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let total = size.saturating_mul(n);
    if total == 0 {
        m.ret_u32(0);
        return;
    }
    let mut buf = vec![0u8; total as usize];
    let got = stream_read(file(m, f), &mut buf);
    m.mem_mut().write_bytes(ptr, &buf[..got]);
    m.ret_u32(got as u32 / size);
}

fn fwrite(m: &mut Machine) {
    let (ptr, size, n, f): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let total = size.saturating_mul(n);
    if total == 0 {
        m.ret_u32(0);
        return;
    }
    let data = m.mem().bytes(ptr, total).to_vec();
    let w = stream_write(file(m, f), &data);
    m.ret_u32(w as u32 / size);
}

fn fputs(m: &mut Machine) {
    let (s, f): (GuestPtr, GuestPtr) = m.args();
    let data = m.mem().cstr_bytes(s).to_vec();
    stream_write(file(m, f), &data);
    m.ret_i32(1);
}

fn fputc(m: &mut Machine) {
    let (c, f): (i32, GuestPtr) = m.args();
    stream_write(file(m, f), &[c as u8]);
    m.ret_i32(c & 0xff);
}

fn puts(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let mut data = m.mem().cstr_bytes(s).to_vec();
    data.push(b'\n');
    ensure_std_files(m);
    let f = m.fw.libc.stdout_file;
    stream_write(file(m, f), &data);
    m.ret_i32(1);
}

fn putchar(m: &mut Machine) {
    let (c,): (i32,) = m.args();
    ensure_std_files(m);
    let f = m.fw.libc.stdout_file;
    stream_write(file(m, f), &[c as u8]);
    m.ret_i32(c & 0xff);
}

fn fgets(m: &mut Machine) {
    let (buf, n, f): (GuestPtr, i32, GuestPtr) = m.args();
    if n <= 0 {
        m.ret_u32(0);
        return;
    }
    let mut out = Vec::new();
    let gf = file(m, f);
    while out.len() < (n - 1) as usize {
        let mut b = [0u8; 1];
        if stream_read(gf, &mut b) == 0 {
            break;
        }
        out.push(b[0]);
        if b[0] == b'\n' {
            break;
        }
    }
    if out.is_empty() {
        m.ret_u32(0);
        return;
    }
    m.mem_mut().write_cstr(buf, &out);
    m.ret_u32(buf);
}

fn read_delimited(m: &mut Machine, line: GuestPtr, cap: GuestPtr, delim: u8, f: GuestPtr) -> i32 {
    if line == 0 || cap == 0 {
        set_errno(m, 22);
        return -1;
    }
    let mut out = Vec::new();
    let gf = file(m, f);
    loop {
        let mut b = [0u8; 1];
        if stream_read(gf, &mut b) == 0 {
            break;
        }
        out.push(b[0]);
        if b[0] == delim {
            break;
        }
    }
    if out.is_empty() {
        return -1;
    }
    let need = out.len() as u32 + 1;
    let mut buf = m.mem().read_u32(line);
    let have = m.mem().read_u32(cap);
    if buf == 0 || have < need {
        let size = need.next_power_of_two().max(have);
        buf = super::stdlib::realloc_ptr(m, buf, size);
        m.mem_mut().write_u32(line, buf);
        m.mem_mut().write_u32(cap, size);
    }
    m.mem_mut().write_cstr(buf, &out);
    out.len() as i32
}

fn getdelim(m: &mut Machine) {
    let (line, cap, delim, f): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let r = read_delimited(m, line, cap, delim as u8, f);
    m.ret_i32(r);
}

fn getline(m: &mut Machine) {
    let (line, cap, f): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let r = read_delimited(m, line, cap, b'\n', f);
    m.ret_i32(r);
}

fn fgetc(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let mut b = [0u8; 1];
    let r = if stream_read(file(m, f), &mut b) == 1 {
        b[0] as i32
    } else {
        -1
    };
    m.ret_i32(r);
}

fn srget(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    m.mem_mut().write_u32(f + 4, 0);
    let mut b = [0u8; 1];
    let r = if stream_read(file(m, f), &mut b) == 1 {
        b[0] as i32
    } else {
        let flags = m.mem().read_u16(f + 12) | 0x0020;
        m.mem_mut().write_u16(f + 12, flags);
        -1
    };
    m.ret_i32(r);
}

fn swbuf(m: &mut Machine) {
    let (c, f): (i32, GuestPtr) = m.args();
    m.mem_mut().write_u32(f + 8, 0);
    stream_write(file(m, f), &[c as u8]);
    m.ret_i32(c & 0xff);
}

fn ungetc(m: &mut Machine) {
    let (c, f): (i32, GuestPtr) = m.args();
    if c < 0 {
        m.ret_i32(-1);
        return;
    }
    let gf = file(m, f);
    gf.unget.push(c as u8);
    gf.eof = false;
    m.ret_i32(c);
}

fn seek_file(gf: &mut GuestFile, off: i64, whence: i32) -> Result<u64, i32> {
    let pos = match whence {
        0 => SeekFrom::Start(off.max(0) as u64),
        1 => SeekFrom::Current(off - gf.unget.len() as i64),
        2 => SeekFrom::End(off),
        _ => return Err(22),
    };
    match &mut gf.stream {
        Stream::Disk(file) => {
            gf.unget.clear();
            gf.eof = false;
            file.seek(pos).map_err(|_| 22)
        }
        _ => Err(29),
    }
}

fn fseek(m: &mut Machine) {
    let (f, off, whence): (GuestPtr, i32, i32) = m.args();
    match seek_file(file(m, f), off as i64, whence) {
        Ok(_) => m.ret_i32(0),
        Err(e) => {
            super::set_errno(m, e);
            m.ret_i32(-1);
        }
    }
}

fn fseeko(m: &mut Machine) {
    let (f, off, whence): (GuestPtr, i64, i32) = m.args();
    match seek_file(file(m, f), off, whence) {
        Ok(_) => m.ret_i32(0),
        Err(e) => {
            super::set_errno(m, e);
            m.ret_i32(-1);
        }
    }
}

fn tell(gf: &mut GuestFile) -> i64 {
    let unget = gf.unget.len() as i64;
    match &mut gf.stream {
        Stream::Disk(file) => file.stream_position().map(|p| p as i64 - unget).unwrap_or(-1),
        _ => -1,
    }
}

fn ftell(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let r = tell(file(m, f));
    m.ret_i32(r as i32);
}

fn ftello(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let r = tell(file(m, f));
    m.ret_u64(r as u64);
}

fn rewind(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let gf = file(m, f);
    let _ = seek_file(gf, 0, 0);
    gf.error = false;
}

fn fgetpos(m: &mut Machine) {
    let (f, pos): (GuestPtr, GuestPtr) = m.args();
    let r = tell(file(m, f));
    m.mem_mut().write_u64(pos, r as u64);
    m.ret_i32(if r < 0 { -1 } else { 0 });
}

fn fsetpos(m: &mut Machine) {
    let (f, pos): (GuestPtr, GuestPtr) = m.args();
    let off = m.mem().read_u64(pos) as i64;
    let r = seek_file(file(m, f), off, 0);
    m.ret_i32(if r.is_ok() { 0 } else { -1 });
}

fn feof(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let r = file(m, f).eof;
    m.ret_bool(r);
}

fn ferror(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let r = file(m, f).error;
    m.ret_bool(r);
}

fn clearerr(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let gf = file(m, f);
    gf.error = false;
    gf.eof = false;
}

fn fflush(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    if f == 0 {
        flush_all(m);
    } else if let Stream::Disk(file) = &mut file(m, f).stream {
        let _ = file.flush();
    }
    m.ret_i32(0);
}

fn fileno(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let r = file(m, f).fd;
    m.ret_i32(r);
}

fn fprintf(m: &mut Machine) {
    let (f, fmt, mut va): (GuestPtr, GuestPtr, VaList) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let out = printf::format(m, &fmt, &mut va, false);
    stream_write(file(m, f), &out);
    m.ret_i32(out.len() as i32);
}

fn vfprintf(m: &mut Machine) {
    let (f, fmt, ap): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let mut va = VaList::from_pointer(ap);
    let out = printf::format(m, &fmt, &mut va, false);
    stream_write(file(m, f), &out);
    m.ret_i32(out.len() as i32);
}

fn printf_fn(m: &mut Machine) {
    let (fmt, mut va): (GuestPtr, VaList) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let out = printf::format(m, &fmt, &mut va, false);
    ensure_std_files(m);
    let f = m.fw.libc.stdout_file;
    stream_write(file(m, f), &out);
    m.ret_i32(out.len() as i32);
}

fn wprintf(m: &mut Machine) {
    let (fmt, mut va): (GuestPtr, VaList) = m.args();
    let mut f = String::new();
    let mut q = fmt;
    loop {
        let u = m.mem().read_u32(q);
        if u == 0 {
            break;
        }
        f.push(char::from_u32(u).unwrap_or('\u{fffd}'));
        q += 4;
    }
    let out = printf::format(m, f.as_bytes(), &mut va, false);
    ensure_std_files(m);
    let sf = m.fw.libc.stdout_file;
    let gf = file(m, sf);
    orient(gf, 1);
    stream_write(gf, &out);
    let n = String::from_utf8_lossy(&out).chars().count();
    m.ret_i32(n as i32);
}

fn vprintf(m: &mut Machine) {
    let (fmt, ap): (GuestPtr, GuestPtr) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let mut va = VaList::from_pointer(ap);
    let out = printf::format(m, &fmt, &mut va, false);
    ensure_std_files(m);
    let f = m.fw.libc.stdout_file;
    stream_write(file(m, f), &out);
    m.ret_i32(out.len() as i32);
}

fn write_bounded(m: &mut Machine, dst: GuestPtr, size: u32, out: &[u8]) {
    if size == 0 {
        return;
    }
    let n = (out.len() as u32).min(size - 1);
    m.mem_mut().write_bytes(dst, &out[..n as usize]);
    m.mem_mut().write_u8(dst + n, 0);
}

fn sprintf(m: &mut Machine) {
    let (dst, fmt, mut va): (GuestPtr, GuestPtr, VaList) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let out = printf::format(m, &fmt, &mut va, false);
    m.mem_mut().write_cstr(dst, &out);
    m.ret_i32(out.len() as i32);
}

fn sprintf_chk(m: &mut Machine) {
    let (dst, _flag, size, fmt, mut va): (GuestPtr, i32, u32, GuestPtr, VaList) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let out = printf::format(m, &fmt, &mut va, false);
    if out.len() as u32 >= size {
        m.crash("__sprintf_chk: buffer overflow");
    }
    m.mem_mut().write_cstr(dst, &out);
    m.ret_i32(out.len() as i32);
}

fn vsprintf_chk(m: &mut Machine) {
    let (dst, _flag, size, fmt, ap): (GuestPtr, i32, u32, GuestPtr, GuestPtr) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let mut va = VaList::from_pointer(ap);
    let out = printf::format(m, &fmt, &mut va, false);
    if out.len() as u32 >= size {
        m.crash("__vsprintf_chk: buffer overflow");
    }
    m.mem_mut().write_cstr(dst, &out);
    m.ret_i32(out.len() as i32);
}

fn snprintf(m: &mut Machine) {
    let (dst, size, fmt, mut va): (GuestPtr, u32, GuestPtr, VaList) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let out = printf::format(m, &fmt, &mut va, false);
    write_bounded(m, dst, size, &out);
    m.ret_i32(out.len() as i32);
}

fn snprintf_l(m: &mut Machine) {
    let (dst, size, _loc, fmt, mut va): (GuestPtr, u32, GuestPtr, GuestPtr, VaList) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let out = printf::format(m, &fmt, &mut va, false);
    write_bounded(m, dst, size, &out);
    m.ret_i32(out.len() as i32);
}

fn snprintf_chk(m: &mut Machine) {
    let (dst, size, _flag, _slen, fmt, mut va): (GuestPtr, u32, i32, u32, GuestPtr, VaList) =
        m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let out = printf::format(m, &fmt, &mut va, false);
    write_bounded(m, dst, size, &out);
    m.ret_i32(out.len() as i32);
}

fn vsprintf(m: &mut Machine) {
    let (dst, fmt, ap): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let mut va = VaList::from_pointer(ap);
    let out = printf::format(m, &fmt, &mut va, false);
    m.mem_mut().write_cstr(dst, &out);
    m.ret_i32(out.len() as i32);
}

fn vsnprintf(m: &mut Machine) {
    let (dst, size, fmt, ap): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let mut va = VaList::from_pointer(ap);
    let out = printf::format(m, &fmt, &mut va, false);
    write_bounded(m, dst, size, &out);
    m.ret_i32(out.len() as i32);
}

fn fscanf(m: &mut Machine) {
    let (f, fmt, mut va): (GuestPtr, GuestPtr, VaList) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let (mut input, pushed, pos) = {
        let gf = file(m, f);
        let mut input: Vec<u8> = gf.unget.iter().rev().copied().collect();
        let pushed = input.len();
        gf.unget.clear();
        let pos = match &mut gf.stream {
            Stream::Disk(file) => {
                let pos = file.stream_position().unwrap_or(0);
                if file.read_to_end(&mut input).is_err() {
                    gf.error = true;
                }
                Some(pos)
            }
            _ => None,
        };
        (input, pushed, pos)
    };
    let Some(pos) = pos else {
        m.crash("fscanf on a non-disk FILE (stdin/stdout/stderr) is not implemented");
    };
    let (r, used) = printf::scan_counted(m, &input, &fmt, &mut va);
    let gf = file(m, f);
    if used < pushed {
        gf.unget = input[used..pushed].iter().rev().copied().collect();
        if let Stream::Disk(file) = &mut gf.stream {
            let _ = file.seek(SeekFrom::Start(pos));
        }
    } else if let Stream::Disk(file) = &mut gf.stream {
        let _ = file.seek(SeekFrom::Start(pos + (used - pushed) as u64));
    }
    if used >= input.len() {
        gf.eof = true;
    }
    input.clear();
    m.ret_i32(r);
}

fn sscanf(m: &mut Machine) {
    let (s, fmt, mut va): (GuestPtr, GuestPtr, VaList) = m.args();
    let input = m.mem().cstr_bytes(s).to_vec();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let r = printf::scan(m, &input, &fmt, &mut va);
    m.ret_i32(r);
}

fn remove(m: &mut Machine) {
    let (path,): (GuestPtr,) = m.args();
    let Some(path) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let r = match m.fs.resolve(&path) {
        Some(hp) if hp.writable => {
            let res = if hp.host.is_dir() {
                std::fs::remove_dir(&hp.host)
            } else {
                std::fs::remove_file(&hp.host)
            };
            match res {
                Ok(()) => {
                    super::dispatch::vnode_event(m, &hp.host, super::dispatch::VNODE_DELETE, None);
                    0
                }
                Err(_) => {
                    super::set_errno(m, 2);
                    -1
                }
            }
        }
        Some(_) => {
            super::set_errno(m, 13);
            -1
        }
        None => {
            super::set_errno(m, 2);
            -1
        }
    };
    m.ret_i32(r);
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path, recursive: bool) -> std::io::Result<()> {
    if from.is_dir() {
        if !recursive {
            return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
        }
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()), true)?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

fn fcopyfile(m: &mut Machine) {
    let (from, to, _state, flags): (i32, i32, GuestPtr, u32) = m.args();
    if flags & 8 == 0 {
        m.ret_i32(0);
        return;
    }
    let mut data = Vec::new();
    let read = match m.fw.libc.fds.get_mut(&from) {
        Some(super::posix::Fd::File(f)) => f.read_to_end(&mut data).is_ok(),
        _ => false,
    };
    if !read {
        super::set_errno(m, 9);
        m.ret_i32(-1);
        return;
    }
    let wrote = match m.fw.libc.fds.get_mut(&to) {
        Some(super::posix::Fd::File(f)) => f.write_all(&data).is_ok(),
        _ => false,
    };
    if !wrote {
        super::set_errno(m, 9);
        m.ret_i32(-1);
        return;
    }
    m.ret_i32(0);
}

fn copyfile(m: &mut Machine) {
    let (a, b, _state, flags): (GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    let (Some(a), Some(b)) = (super::user_path(m, a), super::user_path(m, b)) else {
        super::set_errno(m, 14);
        m.ret_i32(-1);
        return;
    };
    let (Some(x), Some(y)) = (m.fs.resolve(&a), m.fs.resolve(&b)) else {
        super::set_errno(m, 2);
        m.ret_i32(-1);
        return;
    };
    if !y.writable || (flags & (1 << 20) != 0 && !x.writable) {
        super::set_errno(m, 13);
        m.ret_i32(-1);
        return;
    }
    if !x.host.exists() {
        super::set_errno(m, 2);
        m.ret_i32(-1);
        return;
    }
    if flags & (1 << 17) != 0 && y.host.exists() {
        super::set_errno(m, 17);
        m.ret_i32(-1);
        return;
    }
    if flags & (1 << 21) != 0 && y.host.is_file() {
        let _ = std::fs::remove_file(&y.host);
    }
    if flags & 8 == 0 && flags & (1 << 15) == 0 {
        m.ret_i32(0);
        return;
    }
    let r = copy_tree(&x.host, &y.host, flags & (1 << 15) != 0);
    if r.is_ok() && flags & (1 << 20) != 0 {
        let _ = if x.host.is_dir() { std::fs::remove_dir_all(&x.host) } else { std::fs::remove_file(&x.host) };
    }
    match r {
        Ok(()) => m.ret_i32(0),
        Err(e) => {
            super::set_errno(m, if e.kind() == std::io::ErrorKind::InvalidInput { 21 } else { 5 });
            m.ret_i32(-1);
        }
    }
}

fn rename(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    let (Some(a), Some(b)) = (super::user_path(m, a), super::user_path(m, b)) else {
        m.ret_i32(-1);
        return;
    };
    let r = match (m.fs.resolve(&a), m.fs.resolve(&b)) {
        (Some(x), Some(y)) if x.writable && y.writable => {
            let replaced = y.host.exists();
            if std::fs::rename(&x.host, &y.host).is_ok() {
                if replaced {
                    super::dispatch::vnode_event(m, &y.host, super::dispatch::VNODE_DELETE, None);
                }
                super::dispatch::vnode_event(m, &x.host, super::dispatch::VNODE_RENAME, Some(&y.host));
                0
            } else {
                super::set_errno(m, 2);
                -1
            }
        }
        _ => {
            super::set_errno(m, 13);
            -1
        }
    };
    m.ret_i32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_fopen", fopen),
    ("_fopen$DARWIN_EXTSN", fopen),
    ("_fdopen", fdopen),
    ("_fclose", fclose),
    ("_fread", fread),
    ("_fwrite", fwrite),
    ("_fputs", fputs),
    ("_fwide", fwide),
    ("_fputc", fputc),
    ("_putc", fputc),
    ("_puts", puts),
    ("_putchar", putchar),
    ("_fgets", fgets),
    ("_getline", getline),
    ("_getdelim", getdelim),
    ("_fgetc", fgetc),
    ("___srget", srget),
    ("___swbuf", swbuf),
    ("_getc", fgetc),
    ("_ungetc", ungetc),
    ("_fseek", fseek),
    ("_fseeko", fseeko),
    ("_ftell", ftell),
    ("_ftello", ftello),
    ("_rewind", rewind),
    ("_fgetpos", fgetpos),
    ("_fsetpos", fsetpos),
    ("_feof", feof),
    ("_ferror", ferror),
    ("_clearerr", clearerr),
    ("_fflush", fflush),
    ("_fileno", fileno),
    ("_fprintf", fprintf),
    ("_vfprintf", vfprintf),
    ("_printf", printf_fn),
    ("_wprintf", wprintf),
    ("_vprintf", vprintf),
    ("_sprintf", sprintf),
    ("___sprintf_chk", sprintf_chk),
    ("_snprintf", snprintf),
    ("_snprintf_l", snprintf_l),
    ("___snprintf_chk", snprintf_chk),
    ("_vsprintf", vsprintf),
    ("___vsprintf_chk", vsprintf_chk),
    ("_vsnprintf", vsnprintf),
    ("_sscanf", sscanf),
    ("_vsscanf", vsscanf),
    ("_fscanf", fscanf),
    ("_remove", remove),
    ("_unlink", remove),
    ("_rename", rename),
    ("_copyfile", copyfile),
    ("_fcopyfile", fcopyfile),
    ("_tmpnam", tmpnam),
    ("_perror", perror),
    ("_freopen", freopen),
    ("_asprintf", asprintf),
    ("_tmpfile", tmpfile),
    ("___vsnprintf_chk", vsnprintf_chk),
    ("_setvbuf", setvbuf),
    ("_flockfile", flockfile),
    ("_ftrylockfile", ftrylockfile),
    ("_funlockfile", funlockfile),
    ("_vasprintf", vasprintf),
];

fn vsscanf(m: &mut Machine) {
    let (s, fmt, ap): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let input = m.mem().cstr_bytes(s).to_vec();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let mut va = VaList::from_pointer(ap);
    let r = printf::scan(m, &input, &fmt, &mut va);
    m.ret_i32(r);
}


#[cfg(test)]
mod wprintf_tests {
    use crate::testbench::Bench;

    #[test]
    fn wprintf_formats_a_wide_format() {
        let mut b = Bench::new();
        let fmt: Vec<u8> = "\u{e9}=%d\n".chars().chain(std::iter::once('\0')).flat_map(|c| (c as u32).to_le_bytes()).collect();
        let f = b.bytes(&fmt);
        assert_eq!(b.call_u32("_wprintf", &[f, 42]), 5);
    }

    #[test]
    fn fwide_reports_and_locks_orientation() {
        let mut b = Bench::new();
        let p = format!("{}/tmp/fwide.txt", b.m.fs.guest_home());
        let path = b.cstr(&p);
        let w = b.cstr("w");
        let f = b.call_u32("_fopen", &[path, w]);
        assert_ne!(f, 0);
        assert_eq!(b.call_u32("_fwide", &[f, 0]), 0);
        assert_eq!(b.call_u32("_fwide", &[f, 5]), 1);
        assert_eq!(b.call_u32("_fwide", &[f, (-1i32) as u32]), 1);
        assert_eq!(b.call_u32("_fclose", &[f]), 0);
        let g = b.call_u32("_fopen", &[path, w]);
        let text = b.cstr("x");
        b.call_u32("_fputs", &[text, g]);
        assert_eq!(b.call_u32("_fwide", &[g, 1]) as i32, -1);
        assert_eq!(b.call_u32("_fclose", &[g]), 0);
    }
}

const EINVAL: i32 = 22;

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

fn perror(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let e = super::errno(m);
    let text = super::string::strerror_text(e);
    let prefix = if s == 0 { String::new() } else { m.mem().cstr(s) };
    let line = if prefix.is_empty() { format!("{text}\n") } else { format!("{prefix}: {text}\n") };
    super::write_stderr(line.as_bytes());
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

fn tmpfile(m: &mut Machine) {
    let home = m.fs.guest_home().to_string();
    let n = (m.now_seconds() * 1e6) as u64;
    let path = format!("{home}/tmp/tmpfile.{n}");
    let r = super::stdio::open_temp_file(m, &path);
    m.ret_u32(r);
}

fn vsnprintf_chk(m: &mut Machine) {
    let (dst, size, _flags, _objsize, fmt, ap): (GuestPtr, u32, i32, u32, GuestPtr, GuestPtr) = m.args();
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let mut va = VaList::from_pointer(ap);
    let out = super::printf::format(m, &f, &mut va, false);
    if size > 0 {
        let n = out.len().min(size as usize - 1);
        m.mem_mut().write_cstr(dst, &out[..n]);
    }
    m.ret_i32(out.len() as i32);
}

fn setvbuf(m: &mut Machine) {
    let (_f, _buf, mode, _size): (GuestPtr, GuestPtr, i32, u32) = m.args();
    if !(0..=2).contains(&mode) {
        super::set_errno(m, 22);
        m.ret_i32(-1);
        return;
    }
    m.ret_i32(0);
}

fn file_lock_free(m: &Machine, f: GuestPtr, me: u32) -> bool {
    m.fw.libc.file_locks.get(&f).is_none_or(|(o, _)| *o == me)
}

fn take_file_lock(m: &mut Machine, f: GuestPtr, me: u32) {
    let e = m.fw.libc.file_locks.entry(f).or_insert((me, 0));
    e.1 += 1;
}

fn flockfile(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let me = crate::thread::current_id(m);
    if !crate::thread::wait_until(m, "a FILE lock", move |m| file_lock_free(m, f, me)) {
        return;
    }
    take_file_lock(m, f, me);
}

fn ftrylockfile(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let me = crate::thread::current_id(m);
    if file_lock_free(m, f, me) {
        take_file_lock(m, f, me);
        m.ret_i32(0);
    } else {
        m.ret_i32(-1);
    }
}

fn funlockfile(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let me = crate::thread::current_id(m);
    let done = match m.fw.libc.file_locks.get_mut(&f) {
        Some((o, d)) if *o == me => {
            *d -= 1;
            *d == 0
        }
        _ => false,
    };
    if done {
        m.fw.libc.file_locks.remove(&f);
    }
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

#[cfg(test)]
mod tests {
    #[test]
    fn fdopen_wraps_an_open_descriptor() {
        let mut b = crate::testbench::Bench::new();
        let p = format!("{}/tmp/fdopen.txt", b.m.fs.guest_home());
        let path = b.cstr(&p);
        let fd = b.call_u32("_open", &[path, 0x602, 0o644]);
        assert!((fd as i32) >= 3);
        let w = b.cstr("w");
        let f = b.call_u32("_fdopen", &[fd, w]);
        assert_ne!(f, 0);
        let text = b.cstr("hello");
        b.call_u32("_fputs", &[text, f]);
        assert_eq!(b.call_u32("_fclose", &[f]), 0);
        let r = b.cstr("r");
        let g = b.call_u32("_fopen$DARWIN_EXTSN", &[path, r]);
        assert_ne!(g, 0);
        let buf = b.alloc(16);
        b.call_u32("_fgets", &[buf, 16, g]);
        assert_eq!(b.read_cstr(buf), "hello");
        b.call_u32("_fclose", &[g]);
        assert_eq!(b.call_u32("_fdopen", &[999, w]), 0);
    }

    #[test]
    fn getline_grows_the_callers_buffer_and_reports_eof() {
        let mut b = crate::testbench::Bench::new();
        let p = format!("{}/tmp/getline.txt", b.m.fs.guest_home());
        let path = b.cstr(&p);
        let w = b.cstr("w");
        let f = b.call_u32("_fopen", &[path, w]);
        let text = b.cstr("first line of text\nb,c\nlast");
        b.call_u32("_fputs", &[text, f]);
        b.call_u32("_fclose", &[f]);
        let r = b.cstr("r");
        let g = b.call_u32("_fopen", &[path, r]);
        let line = b.alloc(4);
        let cap = b.alloc(4);
        b.m.mem_mut().write_u32(line, 0);
        b.m.mem_mut().write_u32(cap, 0);
        assert_eq!(b.call_u32("_getline", &[line, cap, g]), 19);
        assert_eq!(b.read_cstr(b.read_u32(line)), "first line of text\n");
        assert!(b.read_u32(cap) >= 20);
        assert_eq!(b.call_u32("_getdelim", &[line, cap, b',' as u32, g]), 2);
        assert_eq!(b.read_cstr(b.read_u32(line)), "b,");
        assert_eq!(b.call_u32("_getline", &[line, cap, g]), 2);
        assert_eq!(b.call_u32("_getline", &[line, cap, g]), 4);
        assert_eq!(b.read_cstr(b.read_u32(line)), "last");
        assert_eq!(b.call_u32("_getline", &[line, cap, g]) as i32, -1);
        assert_eq!(b.call_u32("_feof", &[g]), 1);
        assert_eq!(b.call_u32("_getline", &[0, cap, g]) as i32, -1);
        let buf = b.read_u32(line);
        b.call_u32("_free", &[buf]);
        b.call_u32("_fclose", &[g]);
    }

    #[test]
    fn snprintf_l_formats_with_the_c_locale() {
        let mut b = crate::testbench::Bench::new();
        let buf = b.alloc(16);
        let fmt = b.cstr("%d-%s");
        let arg = b.cstr("abcdef");
        assert_eq!(b.call_u32("_snprintf_l", &[buf, 8, 0, fmt, 42, arg]), 9);
        assert_eq!(b.read_cstr(buf), "42-abcd");
    }
}
