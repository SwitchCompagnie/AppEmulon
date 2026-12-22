use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, CategoryTemplate, ClassTemplate, Class, Id, Sel, NIL};
use crate::{thread, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};

const ST_NOT_OPEN: u32 = 0;
const ST_OPEN: u32 = 2;
const ST_AT_END: u32 = 5;
const ST_CLOSED: u32 = 6;
const ST_ERROR: u32 = 7;
const EV_OPEN: u32 = 1;
const EV_BYTES: u32 = 2;
const EV_SPACE: u32 = 4;
const EV_ERROR: u32 = 8;
const EV_END: u32 = 16;

#[derive(serde::Serialize, serde::Deserialize)]
enum Source {
    Bytes { data: Vec<u8>, pos: usize },
    File {
        path: String,
        #[serde(with = "crate::savestate::opt_file")]
        file: Option<std::fs::File>,
        append: bool,
        out: bool,
    },
    Memory(Vec<u8>),
    Buffer { ptr: GuestPtr, cap: u32, used: u32 },
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct StreamData {
    source: Source,
    status: u32,
    delegate: Id,
    error: Id,
    scheduled: bool,
    pending: u32,
    props: Vec<(Id, Id)>,
    input: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    scheduled: Vec<Id>,
    process_info: Id,
    unique: u64,
    ports: Vec<Id>,
    process_name: Option<String>,
}

fn stream(m: &mut Machine, this: Id) -> Option<&mut StreamData> {
    m.objc.host_mut::<StreamData>(this)
}

fn set_stream(m: &mut Machine, this: Id, source: Source, input: bool) {
    m.objc.set_host(this, StreamData { source, status: ST_NOT_OPEN, delegate: NIL, error: NIL, scheduled: false, pending: 0, props: Vec::new(), input });
}

fn guest_path(m: &mut Machine, p: Id) -> String {
    if p == NIL {
        String::new()
    } else {
        to_rust(m, p)
    }
}

fn url_path(m: &mut Machine, url: Id) -> Option<String> {
    if url == NIL || msg(m, url, "isFileURL", &[]) & 0xff == 0 {
        return None;
    }
    let p = msg(m, url, "path", &[]);
    Some(guest_path(m, p))
}

fn in_with_data(m: &mut Machine) {
    let (cls, _sel, d): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let data = super::data::bytes_of(m, d);
    set_stream(m, o, Source::Bytes { data, pos: 0 }, true);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn in_init_data(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    let data = super::data::bytes_of(m, d);
    set_stream(m, this, Source::Bytes { data, pos: 0 }, true);
    m.ret_u32(this);
}

fn file_source(path: String, out: bool, append: bool) -> Source {
    Source::File { path, file: None, append, out }
}

fn in_with_file(m: &mut Machine) {
    let (cls, _sel, p): (Class, Sel, Id) = m.args();
    let path = guest_path(m, p);
    let o = alloc_object(m, cls);
    set_stream(m, o, file_source(path, false, false), true);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn in_init_file(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let path = guest_path(m, p);
    set_stream(m, this, file_source(path, false, false), true);
    m.ret_u32(this);
}

fn in_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let Some(path) = url_path(m, url) else {
        m.ret_u32(NIL);
        return;
    };
    let o = alloc_object(m, cls);
    set_stream(m, o, file_source(path, false, false), true);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn in_init_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let Some(path) = url_path(m, url) else {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    };
    set_stream(m, this, file_source(path, false, false), true);
    m.ret_u32(this);
}

fn out_to_memory(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    set_stream(m, o, Source::Memory(Vec::new()), false);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn out_init_memory(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    set_stream(m, this, Source::Memory(Vec::new()), false);
    m.ret_u32(this);
}

fn out_to_file(m: &mut Machine) {
    let (cls, _sel, p, append): (Class, Sel, Id, bool) = m.args();
    let path = guest_path(m, p);
    let o = alloc_object(m, cls);
    set_stream(m, o, file_source(path, true, append), false);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn out_init_file(m: &mut Machine) {
    let (this, _sel, p, append): (Id, Sel, Id, bool) = m.args();
    let path = guest_path(m, p);
    set_stream(m, this, file_source(path, true, append), false);
    m.ret_u32(this);
}

fn out_with_url(m: &mut Machine) {
    let (cls, _sel, url, append): (Class, Sel, Id, bool) = m.args();
    let Some(path) = url_path(m, url) else {
        m.ret_u32(NIL);
        return;
    };
    let o = alloc_object(m, cls);
    set_stream(m, o, file_source(path, true, append), false);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn out_init_url(m: &mut Machine) {
    let (this, _sel, url, append): (Id, Sel, Id, bool) = m.args();
    let Some(path) = url_path(m, url) else {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    };
    set_stream(m, this, file_source(path, true, append), false);
    m.ret_u32(this);
}

fn out_to_buffer(m: &mut Machine) {
    let (cls, _sel, ptr, cap): (Class, Sel, GuestPtr, u32) = m.args();
    let o = alloc_object(m, cls);
    set_stream(m, o, Source::Buffer { ptr, cap, used: 0 }, false);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn out_init_buffer(m: &mut Machine) {
    let (this, _sel, ptr, cap): (Id, Sel, GuestPtr, u32) = m.args();
    set_stream(m, this, Source::Buffer { ptr, cap, used: 0 }, false);
    m.ret_u32(this);
}

fn fail(m: &mut Machine, this: Id, code: i32, desc: &str) {
    let e = crate::foundation::error::new_error(m, "NSPOSIXErrorDomain", code, desc);
    let e = objc::retain(m, e);
    if let Some(s) = stream(m, this) {
        s.status = ST_ERROR;
        s.error = e;
        s.pending |= EV_ERROR;
    }
}

fn s_open(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some((path, out, append)) = stream(m, this).and_then(|s| match &s.source {
        Source::File { path, out, append, .. } => Some((path.clone(), *out, *append)),
        _ => None,
    }) else {
        if let Some(s) = stream(m, this) {
            if s.status == ST_NOT_OPEN {
                s.status = ST_OPEN;
                s.pending |= EV_OPEN | if s.input { EV_BYTES } else { EV_SPACE };
            }
        }
        return;
    };
    let host = m.fs.resolve(&path);
    let opened = match host {
        Some(h) if !out => std::fs::File::open(&h.host).ok(),
        Some(h) if h.writable => std::fs::OpenOptions::new().write(true).create(true).append(append).truncate(!append).open(&h.host).ok(),
        _ => None,
    };
    match opened {
        Some(f) => {
            if let Some(s) = stream(m, this) {
                if let Source::File { file, .. } = &mut s.source {
                    *file = Some(f);
                }
                s.status = ST_OPEN;
                s.pending |= EV_OPEN | if s.input { EV_BYTES } else { EV_SPACE };
            }
        }
        None => fail(m, this, 2, "The operation couldn’t be completed. No such file or directory"),
    }
}

fn s_close(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = stream(m, this) {
        if let Source::File { file, .. } = &mut s.source {
            *file = None;
        }
        s.status = ST_CLOSED;
        s.pending = 0;
    }
}

fn s_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = stream(m, this).map(|s| s.status).unwrap_or(ST_NOT_OPEN);
    m.ret_u32(r);
}

fn s_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = stream(m, this).map(|s| s.error).unwrap_or(NIL);
    m.ret_u32(r);
}

fn s_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = stream(m, this).map(|s| if s.delegate == NIL { this } else { s.delegate }).unwrap_or(NIL);
    m.ret_u32(r);
}

fn s_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    if let Some(s) = stream(m, this) {
        s.delegate = if d == this { NIL } else { d };
    }
}

fn s_schedule(m: &mut Machine) {
    let (this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
    let newly = stream(m, this).is_some_and(|s| !std::mem::replace(&mut s.scheduled, true));
    if newly {
        let o = objc::retain(m, this);
        m.fw.foundation.io.scheduled.push(o);
    }
}

fn s_unschedule(m: &mut Machine) {
    let (this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
    let was = stream(m, this).is_some_and(|s| std::mem::replace(&mut s.scheduled, false));
    if was {
        m.fw.foundation.io.scheduled.retain(|x| *x != this);
        objc::release(m, this);
    }
}

fn s_property(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    if k == "kCFStreamPropertyDataWritten" {
        let bytes = match stream(m, this).map(|s| &s.source) {
            Some(Source::Memory(v)) => Some(v.clone()),
            _ => None,
        };
        let r = match bytes {
            Some(b) => super::data::new_data_autoreleased(m, &b),
            None => NIL,
        };
        m.ret_u32(r);
        return;
    }
    if k == "kCFStreamPropertyFileCurrentOffset" {
        let off = match stream(m, this).map(|s| &mut s.source) {
            Some(Source::File { file: Some(f), .. }) => f.stream_position().ok(),
            Some(Source::Bytes { pos, .. }) => Some(*pos as u64),
            _ => None,
        };
        let r = match off {
            Some(o) => super::number::new_number_autoreleased(m, super::number::NumberData::UInt(o)),
            None => NIL,
        };
        m.ret_u32(r);
        return;
    }
    let props = stream(m, this).map(|s| s.props.clone()).unwrap_or_default();
    for (pk, pv) in props {
        if super::util::obj_equal(m, pk, key) {
            m.ret_u32(pv);
            return;
        }
    }
    m.ret_u32(NIL);
}

fn s_set_property(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    if k == "kCFStreamPropertyFileCurrentOffset" {
        let n = super::number::number_of(m, value).map(|n| n.as_i64()).unwrap_or(0).max(0) as u64;
        let ok = match stream(m, this).map(|s| &mut s.source) {
            Some(Source::File { file: Some(f), .. }) => f.seek(SeekFrom::Start(n)).is_ok(),
            Some(Source::Bytes { pos, data }) => {
                *pos = (n as usize).min(data.len());
                true
            }
            _ => false,
        };
        m.ret_bool(ok);
        return;
    }
    let key = msg(m, key, "copy", &[]);
    let value = objc::retain(m, value);
    if let Some(s) = stream(m, this) {
        s.props.push((key, value));
    }
    m.ret_bool(true);
}

fn in_read(m: &mut Machine) {
    let (this, _sel, buf, max): (Id, Sel, GuestPtr, u32) = m.args();
    let status = stream(m, this).map(|s| s.status).unwrap_or(ST_NOT_OPEN);
    if status != ST_OPEN && status != ST_AT_END {
        m.ret_i32(-1);
        return;
    }
    let chunk: Option<Vec<u8>> = match stream(m, this).map(|s| &mut s.source) {
        Some(Source::Bytes { data, pos }) => {
            let n = (max as usize).min(data.len() - *pos);
            let c = data[*pos..*pos + n].to_vec();
            *pos += n;
            Some(c)
        }
        Some(Source::File { file: Some(f), .. }) => {
            let mut v = vec![0u8; max as usize];
            f.read(&mut v).ok().map(|n| {
                v.truncate(n);
                v
            })
        }
        _ => None,
    };
    let Some(chunk) = chunk else {
        fail(m, this, 5, "Input/output error");
        m.ret_i32(-1);
        return;
    };
    m.mem_mut().write_bytes(buf, &chunk);
    let at_end = match stream(m, this).map(|s| &mut s.source) {
        Some(Source::Bytes { data, pos }) => *pos >= data.len(),
        Some(Source::File { file: Some(f), .. }) => {
            let cur = f.stream_position().unwrap_or(0);
            let len = f.metadata().map(|md| md.len()).unwrap_or(0);
            cur >= len
        }
        _ => true,
    };
    if let Some(s) = stream(m, this) {
        if at_end {
            if s.status != ST_AT_END {
                s.status = ST_AT_END;
                s.pending |= EV_END;
            }
        } else {
            s.pending |= EV_BYTES;
        }
    }
    m.ret_i32(chunk.len() as i32);
}

fn in_has_bytes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = stream(m, this).is_some_and(|s| s.status == ST_OPEN || s.status == ST_NOT_OPEN);
    m.ret_bool(r);
}

fn in_get_buffer(m: &mut Machine) {
    let (_this, _sel, _buf, _len): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    m.ret_bool(false);
}

fn out_write(m: &mut Machine) {
    let (this, _sel, buf, len): (Id, Sel, GuestPtr, u32) = m.args();
    if stream(m, this).map(|s| s.status) != Some(ST_OPEN) {
        m.ret_i32(-1);
        return;
    }
    let bytes = m.mem().bytes(buf, len).to_vec();
    let mut buffer_write: Option<(GuestPtr, u32)> = None;
    let n: Option<usize> = match stream(m, this).map(|s| &mut s.source) {
        Some(Source::Memory(v)) => {
            v.extend_from_slice(&bytes);
            Some(bytes.len())
        }
        Some(Source::File { file: Some(f), .. }) => f.write_all(&bytes).ok().map(|_| bytes.len()),
        Some(Source::Buffer { ptr, cap, used }) => {
            let k = (*cap - *used).min(len);
            buffer_write = Some((*ptr + *used, k));
            *used += k;
            Some(k as usize)
        }
        _ => None,
    };
    if let Some((at, k)) = buffer_write {
        m.mem_mut().write_bytes(at, &bytes[..k as usize]);
    }
    let Some(n) = n else {
        fail(m, this, 5, "Input/output error");
        m.ret_i32(-1);
        return;
    };
    let full = matches!(stream(m, this).map(|s| &s.source), Some(Source::Buffer { cap, used, .. }) if used >= cap);
    if let Some(s) = stream(m, this) {
        if full {
            s.status = ST_AT_END;
            s.pending |= EV_END;
        } else {
            s.pending |= EV_SPACE;
        }
    }
    m.ret_i32(n as i32);
}

fn out_has_space(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = stream(m, this).is_some_and(|s| s.status == ST_OPEN);
    m.ret_bool(r);
}

fn s_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = m.objc.host::<StreamData>(this) {
        let mut objs = vec![s.error];
        for (k, v) in &s.props {
            objs.push(*k);
            objs.push(*v);
        }
        super::util::release_all(m, &objs);
    }
    free_object(m, this);
}

pub fn pump(m: &mut Machine) {
    let list = m.fw.foundation.io.scheduled.clone();
    for st in list {
        let Some((pending, delegate)) = stream(m, st).map(|s| (std::mem::replace(&mut s.pending, 0), if s.delegate == NIL { st } else { s.delegate })) else {
            continue;
        };
        for ev in [EV_OPEN, EV_BYTES, EV_SPACE, EV_ERROR, EV_END] {
            if pending & ev != 0 && objc::responds_to(m, delegate, "stream:handleEvent:") {
                msg(m, delegate, "stream:handleEvent:", &[st, ev]);
            }
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct FileHandleData {
    #[serde(with = "crate::savestate::opt_file")]
    file: Option<std::fs::File>,
    std: i32,
    fd: i32,
    #[serde(default)]
    owns: bool,
}

const LIBC_FD: i32 = -2;

fn libc_handle(m: &mut Machine, this: Id, fd: i32, owns: bool) {
    m.objc.set_host(this, FileHandleData { file: None, std: LIBC_FD, fd, owns });
}

fn new_handle(m: &mut Machine, cls: Class, file: Option<std::fs::File>, std: i32) -> Id {
    let o = alloc_object(m, cls);
    m.fw.foundation.io.unique += 1;
    let fd = if std >= 0 { std } else { 100 + m.fw.foundation.io.unique as i32 };
    m.objc.set_host(o, FileHandleData { file, std, fd, owns: false });
    autorelease(m, o)
}

fn open_handle(m: &mut Machine, path: &str, read: bool, write: bool) -> Option<std::fs::File> {
    let h = m.fs.resolve(path)?;
    if !h.host.exists() {
        return None;
    }
    if write && !h.writable {
        return None;
    }
    std::fs::OpenOptions::new().read(read).write(write).open(&h.host).ok()
}

fn fh_for(m: &mut Machine, read: bool, write: bool) {
    let (cls, _sel, p): (Class, Sel, Id) = m.args();
    let path = guest_path(m, p);
    let r = match open_handle(m, &path, read, write) {
        Some(f) => new_handle(m, cls, Some(f), -1),
        None => NIL,
    };
    m.ret_u32(r);
}

fn fh_reading(m: &mut Machine) {
    fh_for(m, true, false);
}

fn fh_writing(m: &mut Machine) {
    fh_for(m, false, true);
}

fn fh_updating(m: &mut Machine) {
    fh_for(m, true, true);
}

fn fh_url(m: &mut Machine, read: bool, write: bool) {
    let (cls, _sel, url, err): (Class, Sel, Id, GuestPtr) = m.args();
    let path = url_path(m, url).unwrap_or_default();
    let r = match open_handle(m, &path, read, write) {
        Some(f) => new_handle(m, cls, Some(f), -1),
        None => {
            if err != 0 {
                let e = crate::foundation::error::new_error(m, "NSCocoaErrorDomain", 4, "The file doesn’t exist.");
                m.mem_mut().write_u32(err, e);
            }
            NIL
        }
    };
    m.ret_u32(r);
}

fn fh_reading_url(m: &mut Machine) {
    fh_url(m, true, false);
}

fn fh_writing_url(m: &mut Machine) {
    fh_url(m, false, true);
}

fn fh_updating_url(m: &mut Machine) {
    fh_url(m, true, true);
}

fn fh_std(m: &mut Machine, which: i32) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = new_handle(m, cls, None, which);
    m.ret_u32(r);
}

fn fh_stdin(m: &mut Machine) {
    fh_std(m, 0);
}

fn fh_stdout(m: &mut Machine) {
    fh_std(m, 1);
}

fn fh_stderr(m: &mut Machine) {
    fh_std(m, 2);
}

fn fh_null(m: &mut Machine) {
    fh_std(m, 3);
}

fn fh_data(m: &mut Machine, this: Id) -> &mut FileHandleData {
    if m.objc.host::<FileHandleData>(this).is_none() {
        m.objc.set_host(this, FileHandleData { file: None, std: 3, fd: -1, owns: false });
    }
    m.objc.host_mut::<FileHandleData>(this).expect("file handle")
}

fn closed(m: &mut Machine) -> ! {
    objc::raise_exception(m, "NSFileHandleOperationException", "*** -[NSConcreteFileHandle readDataOfLength:]: Bad file descriptor")
}

#[derive(Clone, Copy)]
enum Want {
    End,
    Length(usize),
    Available,
}

fn fh_read_fd(m: &mut Machine, fd: i32, want: Want, what: &str) -> Option<Vec<u8>> {
    let need = match want {
        Want::End => usize::MAX,
        Want::Length(n) => n,
        Want::Available => 1,
    };
    if !thread::wait_until(m, "a file handle read", move |m| crate::libc::posix::pipe_has(m, fd, need)) {
        return None;
    }
    let limit = match want {
        Want::Length(n) => Some(n),
        Want::End | Want::Available => None,
    };
    match crate::libc::posix::read_fd_now(m, fd, limit) {
        Ok(v) => Some(v),
        Err(_) => objc::raise_exception(m, "NSFileHandleOperationException", &format!("*** -[NSConcreteFileHandle {what}]: Bad file descriptor")),
    }
}

fn fh_read_want(m: &mut Machine, this: Id, want: Want, what: &str) -> Option<Vec<u8>> {
    let (std, fd) = {
        let d = fh_data(m, this);
        (d.std, d.fd)
    };
    if std == LIBC_FD {
        return fh_read_fd(m, fd, want, what);
    }
    let limit = match want {
        Want::Length(n) => Some(n),
        Want::End | Want::Available => None,
    };
    Some(fh_read(m, this, limit))
}

fn fh_read(m: &mut Machine, this: Id, limit: Option<usize>) -> Vec<u8> {
    let d = fh_data(m, this);
    if d.std >= 0 {
        return Vec::new();
    }
    let Some(f) = d.file.as_mut() else { closed(m) };
    let mut out = Vec::new();
    match limit {
        Some(n) => {
            let mut buf = vec![0u8; n];
            let mut got = 0;
            while got < n {
                match f.read(&mut buf[got..]) {
                    Ok(0) | Err(_) => break,
                    Ok(k) => got += k,
                }
            }
            buf.truncate(got);
            out = buf;
        }
        None => {
            let _ = f.read_to_end(&mut out);
        }
    }
    out
}

fn fh_read_to_end(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some(v) = fh_read_want(m, this, Want::End, "readDataToEndOfFile") else { return };
    let r = super::data::new_data_autoreleased(m, &v);
    m.ret_u32(r);
}

fn fh_read_length(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, u32) = m.args();
    let Some(v) = fh_read_want(m, this, Want::Length(n as usize), "readDataOfLength:") else { return };
    let r = super::data::new_data_autoreleased(m, &v);
    m.ret_u32(r);
}

fn fh_write(m: &mut Machine) {
    let (this, _sel, data): (Id, Sel, Id) = m.args();
    let bytes = super::data::bytes_of(m, data);
    let (std, fd) = {
        let d = fh_data(m, this);
        (d.std, d.fd)
    };
    if std == LIBC_FD {
        if crate::libc::posix::write_fd(m, fd, &bytes) < 0 {
            objc::raise_exception(m, "NSFileHandleOperationException", "*** -[NSConcreteFileHandle writeData:]: Bad file descriptor");
        }
        return;
    }
    let d = fh_data(m, this);
    match d.std {
        1 => {
            let _ = std::io::stdout().write_all(&bytes);
        }
        2 => crate::libc::write_stderr(&bytes),
        0 | 3 => {}
        _ => {
            let ok = d.file.as_mut().is_some_and(|f| f.write_all(&bytes).is_ok());
            if !ok {
                objc::raise_exception(m, "NSFileHandleOperationException", "*** -[NSConcreteFileHandle writeData:]: Bad file descriptor");
            }
        }
    }
}

fn fh_seek(m: &mut Machine, this: Id, to: SeekFrom) -> u64 {
    let (std, fd) = {
        let d = fh_data(m, this);
        (d.std, d.fd)
    };
    if std == LIBC_FD {
        return match crate::libc::posix::seek_fd(m, fd, to) {
            Ok(p) => p,
            Err(29) => objc::raise_exception(m, "NSFileHandleOperationException", "*** -[NSConcreteFileHandle seekToFileOffset:]: Illegal seek"),
            Err(_) => objc::raise_exception(m, "NSFileHandleOperationException", "*** -[NSConcreteFileHandle seekToFileOffset:]: Bad file descriptor"),
        };
    }
    let d = fh_data(m, this);
    if d.std >= 0 {
        return 0;
    }
    let Some(f) = d.file.as_mut() else { closed(m) };
    f.seek(to).unwrap_or(0)
}

fn fh_offset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fh_seek(m, this, SeekFrom::Current(0));
    m.ret_u64(r);
}

fn fh_seek_end(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fh_seek(m, this, SeekFrom::End(0));
    m.ret_u64(r);
}

fn fh_seek_to(m: &mut Machine) {
    let (this, _sel, off): (Id, Sel, u64) = m.args();
    fh_seek(m, this, SeekFrom::Start(off));
}

fn fh_truncate(m: &mut Machine) {
    let (this, _sel, off): (Id, Sel, u64) = m.args();
    let d = fh_data(m, this);
    if let Some(f) = d.file.as_mut() {
        let _ = f.set_len(off);
        let _ = f.seek(SeekFrom::Start(off));
    }
}

fn fh_sync(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(f) = fh_data(m, this).file.as_mut() {
        let _ = f.sync_all();
    }
}

fn fh_close(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = fh_data(m, this);
    d.file = None;
    if d.std == LIBC_FD {
        d.std = -1;
        d.owns = false;
        let fd = d.fd;
        crate::libc::posix::close_fd(m, fd);
    }
}

fn fh_available(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some(v) = fh_read_want(m, this, Want::Available, "availableData") else { return };
    let r = super::data::new_data_autoreleased(m, &v);
    m.ret_u32(r);
}

fn fh_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let owned = m.objc.host::<FileHandleData>(this).filter(|d| d.std == LIBC_FD && d.owns).map(|d| d.fd);
    if let Some(fd) = owned {
        crate::libc::posix::close_fd(m, fd);
    }
    free_object(m, this);
}

const ENOTSOCK: i64 = 38;

fn fh_open_or_raise(m: &mut Machine, this: Id, what: &str) {
    let d = fh_data(m, this);
    if d.std < 0 && d.file.is_none() {
        objc::raise_exception(m, "NSFileHandleOperationException", &format!("*** -[NSConcreteFileHandle {what}]: Bad file descriptor"));
    }
}

fn fh_wait_for_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    fh_open_or_raise(m, this, "waitForDataInBackgroundAndNotify");
    let s = objc::sel(m, "_appemulonDataAvailable");
    super::runloop::schedule_perform_current(m, this, s, NIL, 0.0);
}

fn fh_read_in_background(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    fh_open_or_raise(m, this, "readInBackgroundAndNotify");
    let s = objc::sel(m, "_appemulonReadAvailable");
    super::runloop::schedule_perform_current(m, this, s, NIL, 0.0);
}

fn fh_accept_connection(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    fh_open_or_raise(m, this, "acceptConnectionInBackgroundAndNotify");
    let s = objc::sel(m, "_appemulonAcceptFailed");
    super::runloop::schedule_perform_current(m, this, s, NIL, 0.0);
}

fn fh_post(m: &mut Machine, this: Id, name: &str, info: Id) {
    let center = objc::msg_class(m, "NSNotificationCenter", "defaultCenter", &[]);
    let n = new_autoreleased(m, name);
    msg(m, center, "postNotificationName:object:userInfo:", &[n, this, info]);
}

fn fh_data_available(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    if fh_waiting(m, this, "_appemulonDataAvailable") {
        return;
    }
    fh_post(m, this, "NSFileHandleDataAvailableNotification", NIL);
}

fn fh_waiting(m: &mut Machine, this: Id, again: &str) -> bool {
    let pending = match m.objc.host::<FileHandleData>(this) {
        Some(d) if d.std == LIBC_FD => !crate::libc::posix::pipe_has(m, d.fd, 1),
        _ => false,
    };
    if pending {
        let s = objc::sel(m, again);
        super::runloop::schedule_perform_current(m, this, s, NIL, 0.01);
    }
    pending
}

fn fh_read_available(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    if fh_waiting(m, this, "_appemulonReadAvailable") {
        return;
    }
    let data = msg(m, this, "availableData", &[]);
    let key = new_autoreleased(m, "NSFileHandleNotificationDataItem");
    let info = super::dictionary::new_dict(m, &[(key, data)]);
    let info = autorelease(m, info);
    fh_post(m, this, "NSFileHandleReadCompletionNotification", info);
}

fn fh_accept_failed(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let key = new_autoreleased(m, "NSFileHandleError");
    let code = super::number::new_number_autoreleased(m, super::number::NumberData::Int(ENOTSOCK));
    let info = super::dictionary::new_dict(m, &[(key, code)]);
    let info = autorelease(m, info);
    fh_post(m, this, "NSFileHandleConnectionAcceptedNotification", info);
}

fn fh_fd(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fh_data(m, this).fd;
    m.ret_i32(r);
}

fn fh_init_fd(m: &mut Machine) {
    let (this, _sel, fd): (Id, Sel, i32) = m.args();
    if (0..=2).contains(&fd) && !m.fw.libc.fds.contains_key(&fd) {
        m.objc.set_host(this, FileHandleData { file: None, std: fd, fd, owns: false });
        m.ret_u32(this);
        return;
    }
    libc_handle(m, this, fd, false);
    m.ret_u32(this);
}

fn fh_init_fd_close(m: &mut Machine) {
    let (this, _sel, fd, close): (Id, Sel, i32, bool) = m.args();
    if (0..=2).contains(&fd) && !m.fw.libc.fds.contains_key(&fd) {
        m.objc.set_host(this, FileHandleData { file: None, std: fd, fd, owns: false });
        m.ret_u32(this);
        return;
    }
    libc_handle(m, this, fd, close);
    m.ret_u32(this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PipeData {
    read: Id,
    write: Id,
}

fn pipe_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (r, w) = crate::libc::posix::new_pipe_fds(m);
    let cls = objc::class_named(m, "NSFileHandle");
    let read = alloc_object(m, cls);
    libc_handle(m, read, r, true);
    let write = alloc_object(m, cls);
    libc_handle(m, write, w, true);
    m.objc.set_host(this, PipeData { read, write });
    m.ret_u32(this);
}

fn pipe_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    let o = msg(m, o, "init", &[]);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn pipe_reading(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PipeData>(this).map_or(NIL, |p| p.read);
    m.ret_u32(r);
}

fn pipe_writing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PipeData>(this).map_or(NIL, |p| p.write);
    m.ret_u32(r);
}

fn pipe_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<PipeData>(this).map(|p| (p.read, p.write)) {
        objc::release(m, p.0);
        objc::release(m, p.1);
    }
    free_object(m, this);
}

fn pi_low_power(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn pi_shared(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.io.process_info == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.io.process_info = o;
    }
    let r = m.fw.foundation.io.process_info;
    m.ret_u32(r);
}

fn pi_name(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let n = m.fw.foundation.io.process_name.clone().unwrap_or_else(|| m.bundle.executable_name().to_string());
    let r = new_autoreleased(m, &n);
    m.ret_u32(r);
}

fn pi_set_name(m: &mut Machine) {
    let (_this, _sel, n): (Id, Sel, Id) = m.args();
    let s = guest_path(m, n);
    m.fw.foundation.io.process_name = Some(s);
}

fn pi_pid(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(4242);
}

fn pi_environment(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let mut pairs = Vec::new();
    let mut p = m.fw.libc.environ;
    while p != 0 {
        let e = m.mem().read_u32(p);
        if e == 0 {
            break;
        }
        let s = m.mem().cstr(e);
        if let Some((k, v)) = s.split_once('=') {
            let k = new_autoreleased(m, k);
            let v = new_autoreleased(m, v);
            pairs.push((k, v));
        }
        p += 4;
    }
    let d = super::dictionary::new_dict(m, &pairs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn pi_arguments(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let exe = m.fs.guest_executable_path();
    let a = new_autoreleased(m, &exe);
    let r = super::array::new_array_autoreleased(m, &[a]);
    m.ret_u32(r);
}

fn pi_unique(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.fw.foundation.io.unique += 1;
    let n = m.fw.foundation.io.unique;
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let s = format!("{:08X}-{:04X}-{:04X}-{:04X}-{:012X}-4242-{:016X}", (t >> 32) as u32, (t >> 16) as u16, t as u16, n as u16, n.wrapping_mul(0x9E37_79B9) & 0xffff_ffff_ffff, t as u64 ^ n);
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn pi_host(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = new_autoreleased(m, crate::uikit::device_model());
    m.ret_u32(r);
}

fn pi_os_string(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let os = crate::uikit::device::os_release(m);
    let r = new_autoreleased(m, &format!("Version {} (Build {})", os.version, os.build));
    m.ret_u32(r);
}

fn pi_os(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(5);
}

fn pi_os_name(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = new_autoreleased(m, "NSMACHOperatingSystem");
    m.ret_u32(r);
}

fn pi_memory(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u64(512 << 20);
}

fn pi_cpus(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(1);
}

fn pi_uptime(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.now_seconds();
    m.ret_f64(r);
}

fn os_version(m: &Machine) -> [u32; 3] {
    crate::uikit::device::version_parts(crate::uikit::device::os_release(m).version).unwrap_or_default()
}

fn pi_os_version(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    for (i, x) in os_version(m).iter().enumerate() {
        m.mem_mut().write_u32(dest + i as u32 * 4, *x);
    }
}

fn pi_at_least(m: &mut Machine) {
    let (_this, _sel, major, minor, patch): (Id, Sel, i32, i32, i32) = m.args();
    let v = os_version(m).map(|x| x as i32);
    m.ret_bool(v >= [major, minor, patch]);
}

fn pi_begin_activity(m: &mut Machine) {
    let (_this, _sel, _options_lo, _options_hi, reason): (Id, Sel, u32, u32, Id) = m.args();
    if reason == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSProcessInfo beginActivityWithOptions:reason:] The reason string is required");
    }
    let cls = objc::class_named(m, "_NSActivityAssertion");
    let o = alloc_object(m, cls);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn pi_end_activity(m: &mut Machine) {
    let (_this, _sel, activity): (Id, Sel, Id) = m.args();
    if activity != NIL && !objc::is_kind_of(m, activity, "_NSActivityAssertion") {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSProcessInfo endActivity:] The activity object was not created by beginActivityWithOptions:reason:");
    }
}

fn pi_perform_activity(m: &mut Machine) {
    let (_this, _sel, _options_lo, _options_hi, reason, block): (Id, Sel, u32, u32, Id, GuestPtr) = m.args();
    if reason == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSProcessInfo performActivityWithOptions:reason:usingBlock:] The reason string is required");
    }
    if block != 0 {
        super::util::call_block(m, block, &[]);
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct CondData {
    owner: Option<u32>,
    waiting: HashMap<u32, u64>,
    signaled: HashSet<u32>,
    next: u64,
    name: Id,
}

fn cond(m: &mut Machine, this: Id) -> &mut CondData {
    if m.objc.host::<CondData>(this).is_none() {
        m.objc.set_host(this, CondData::default());
    }
    m.objc.host_mut::<CondData>(this).expect("condition")
}

fn cond_free(m: &Machine, this: Id) -> bool {
    m.objc.host::<CondData>(this).is_none_or(|c| c.owner.is_none())
}

fn c_lock(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let me = thread::current_id(m);
    if cond(m, this).owner == Some(me) {
        m.crash("-[NSCondition lock]: deadlock (the condition's lock is already held by this thread)");
    }
    if !thread::wait_until(m, "an NSCondition", move |m| cond_free(m, this)) {
        return;
    }
    cond(m, this).owner = Some(me);
}

fn c_try_lock(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let me = thread::current_id(m);
    let ok = cond(m, this).owner.is_none();
    if ok {
        cond(m, this).owner = Some(me);
    }
    m.ret_bool(ok);
}

fn c_unlock(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    cond(m, this).owner = None;
}

fn c_wait_common(m: &mut Machine, this: Id, deadline: Option<f64>) -> Option<bool> {
    let me = thread::current_id(m);
    if !cond(m, this).waiting.contains_key(&me) {
        let c = cond(m, this);
        c.next += 1;
        let t = c.next;
        c.waiting.insert(me, t);
        c.owner = None;
    }
    let ready = move |m: &Machine| {
        let sig = m.objc.host::<CondData>(this).is_some_and(|c| c.signaled.contains(&me));
        (sig || deadline.is_some_and(|d| m.now_seconds() >= d)) && cond_free(m, this)
    };
    if !thread::wait_until_deadline(m, "an NSCondition", ready, deadline) {
        return None;
    }
    let c = cond(m, this);
    c.waiting.remove(&me);
    let signaled = c.signaled.remove(&me);
    c.owner = Some(me);
    Some(signaled)
}

fn c_wait(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    c_wait_common(m, this, None);
}

fn c_wait_until(m: &mut Machine) {
    let (this, _sel, date): (Id, Sel, Id) = m.args();
    let abs = super::date::interval_of(m, date);
    let deadline = m.now_seconds() + (abs - super::date::now_reference());
    if let Some(r) = c_wait_common(m, this, Some(deadline)) {
        m.ret_bool(r);
    }
}

fn c_signal(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = cond(m, this);
    let next = c.waiting.iter().filter(|(t, _)| !c.signaled.contains(t)).min_by_key(|(_, k)| **k).map(|(t, _)| *t);
    if let Some(t) = next {
        c.signaled.insert(t);
    }
}

fn c_broadcast(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = cond(m, this);
    let all: Vec<u32> = c.waiting.keys().copied().collect();
    c.signaled.extend(all);
}

fn c_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cond(m, this).name;
    m.ret_u32(r);
}

fn c_set_name(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    let n = msg(m, n, "copy", &[]);
    let old = std::mem::replace(&mut cond(m, this).name, n);
    objc::release(m, old);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PortData {
    port: u32,
    delegate: Id,
    valid: bool,
}

fn port_new(m: &mut Machine, this: Id) {
    m.fw.foundation.io.unique += 1;
    let port = 0x2000 + m.fw.foundation.io.unique as u32 * 4;
    m.objc.set_host(this, PortData { port, delegate: NIL, valid: true });
}

fn port_class_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    port_new(m, o);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn port_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    port_new(m, this);
    m.ret_u32(this);
}

fn port_number(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PortData>(this).map(|p| p.port).unwrap_or(0);
    m.ret_u32(r);
}

fn port_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PortData>(this).map(|p| p.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn port_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    if let Some(p) = m.objc.host_mut::<PortData>(this) {
        p.delegate = d;
    }
}

fn port_valid(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PortData>(this).is_some_and(|p| p.valid);
    m.ret_bool(r);
}

fn port_invalidate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host_mut::<PortData>(this) {
        p.valid = false;
    }
    m.fw.foundation.io.ports.retain(|x| *x != this);
}

fn port_schedule(m: &mut Machine) {
    let (this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
    if !m.fw.foundation.io.ports.contains(&this) {
        m.fw.foundation.io.ports.push(this);
    }
}

fn port_unschedule(m: &mut Machine) {
    let (this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
    m.fw.foundation.io.ports.retain(|x| *x != this);
}

fn port_send(m: &mut Machine) {
    let (_this, _sel, _date, _components, _from, _reserved): (Id, Sel, Id, Id, Id, u32) = m.args();
    m.crash("-[NSMachPort sendBeforeDate:components:from:reserved:] (port messaging) is not implemented yet");
}

fn rl_add_port(m: &mut Machine) {
    let (_this, _sel, port, _mode): (Id, Sel, Id, Id) = m.args();
    if !m.fw.foundation.io.ports.contains(&port) {
        let p = objc::retain(m, port);
        m.fw.foundation.io.ports.push(p);
    }
}

fn rl_remove_port(m: &mut Machine) {
    let (_this, _sel, port, _mode): (Id, Sel, Id, Id) = m.args();
    if m.fw.foundation.io.ports.contains(&port) {
        m.fw.foundation.io.ports.retain(|x| *x != port);
        objc::release(m, port);
    }
}

const STREAM_METHODS: &[(&str, crate::HostFn)] = &[
    ("open", s_open),
    ("close", s_close),
    ("streamStatus", s_status),
    ("streamError", s_error),
    ("delegate", s_delegate),
    ("setDelegate:", s_set_delegate),
    ("scheduleInRunLoop:forMode:", s_schedule),
    ("removeFromRunLoop:forMode:", s_unschedule),
    ("propertyForKey:", s_property),
    ("setProperty:forKey:", s_set_property),
    ("dealloc", s_dealloc),
];

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "NSRunLoop",
    class_methods: &[],
    instance_methods: &[("addPort:forMode:", rl_add_port), ("removePort:forMode:", rl_remove_port)],
}];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSStream",
        superclass: Some("NSObject"),
        class_methods: &[("getStreamsToHostWithName:port:inputStream:outputStream:", crate::frameworks::cfstream::ns_get_streams_to_host)],
        instance_methods: STREAM_METHODS,
    },
    ClassTemplate {
        name: "NSInputStream",
        superclass: Some("NSStream"),
        class_methods: &[("inputStreamWithData:", in_with_data), ("inputStreamWithFileAtPath:", in_with_file), ("inputStreamWithURL:", in_with_url)],
        instance_methods: &[
            ("initWithData:", in_init_data),
            ("initWithFileAtPath:", in_init_file),
            ("initWithURL:", in_init_url),
            ("read:maxLength:", in_read),
            ("hasBytesAvailable", in_has_bytes),
            ("getBuffer:length:", in_get_buffer),
        ],
    },
    ClassTemplate {
        name: "NSOutputStream",
        superclass: Some("NSStream"),
        class_methods: &[
            ("outputStreamToMemory", out_to_memory),
            ("outputStreamToFileAtPath:append:", out_to_file),
            ("outputStreamToBuffer:capacity:", out_to_buffer),
            ("outputStreamWithURL:append:", out_with_url),
        ],
        instance_methods: &[
            ("initToMemory", out_init_memory),
            ("initToFileAtPath:append:", out_init_file),
            ("initWithURL:append:", out_init_url),
            ("initToBuffer:capacity:", out_init_buffer),
            ("write:maxLength:", out_write),
            ("hasSpaceAvailable", out_has_space),
        ],
    },
    ClassTemplate {
        name: "NSFileHandle",
        superclass: Some("NSObject"),
        class_methods: &[
            ("fileHandleForReadingAtPath:", fh_reading),
            ("fileHandleForWritingAtPath:", fh_writing),
            ("fileHandleForUpdatingAtPath:", fh_updating),
            ("fileHandleForReadingFromURL:error:", fh_reading_url),
            ("fileHandleForWritingToURL:error:", fh_writing_url),
            ("fileHandleForUpdatingURL:error:", fh_updating_url),
            ("fileHandleWithStandardInput", fh_stdin),
            ("fileHandleWithStandardOutput", fh_stdout),
            ("fileHandleWithStandardError", fh_stderr),
            ("fileHandleWithNullDevice", fh_null),
        ],
        instance_methods: &[
            ("initWithFileDescriptor:", fh_init_fd),
            ("initWithFileDescriptor:closeOnDealloc:", fh_init_fd_close),
            ("fileDescriptor", fh_fd),
            ("readDataToEndOfFile", fh_read_to_end),
            ("readDataOfLength:", fh_read_length),
            ("availableData", fh_available),
            ("writeData:", fh_write),
            ("offsetInFile", fh_offset),
            ("seekToEndOfFile", fh_seek_end),
            ("seekToFileOffset:", fh_seek_to),
            ("truncateFileAtOffset:", fh_truncate),
            ("synchronizeFile", fh_sync),
            ("closeFile", fh_close),
            ("waitForDataInBackgroundAndNotify", fh_wait_for_data),
            ("readInBackgroundAndNotify", fh_read_in_background),
            ("readInBackgroundAndNotifyForModes:", fh_read_in_background),
            ("acceptConnectionInBackgroundAndNotify", fh_accept_connection),
            ("_appemulonDataAvailable", fh_data_available),
            ("_appemulonReadAvailable", fh_read_available),
            ("_appemulonAcceptFailed", fh_accept_failed),
            ("dealloc", fh_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSPipe",
        superclass: Some("NSObject"),
        class_methods: &[("pipe", pipe_new)],
        instance_methods: &[
            ("init", pipe_init),
            ("fileHandleForReading", pipe_reading),
            ("fileHandleForWriting", pipe_writing),
            ("dealloc", pipe_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSProcessInfo",
        superclass: Some("NSObject"),
        class_methods: &[("processInfo", pi_shared)],
        instance_methods: &[
            ("processName", pi_name),
            ("setProcessName:", pi_set_name),
            ("processIdentifier", pi_pid),
            ("environment", pi_environment),
            ("arguments", pi_arguments),
            ("globallyUniqueString", pi_unique),
            ("hostName", pi_host),
            ("operatingSystemVersionString", pi_os_string),
            ("operatingSystem", pi_os),
            ("operatingSystemName", pi_os_name),
            ("physicalMemory", pi_memory),
            ("processorCount", pi_cpus),
            ("activeProcessorCount", pi_cpus),
            ("systemUptime", pi_uptime),
            ("operatingSystemVersion", pi_os_version),
            ("isOperatingSystemAtLeastVersion:", pi_at_least),
            ("beginActivityWithOptions:reason:", pi_begin_activity),
            ("endActivity:", pi_end_activity),
            ("performActivityWithOptions:reason:usingBlock:", pi_perform_activity),
            ("isLowPowerModeEnabled", pi_low_power),
        ],
    },
    ClassTemplate { name: "_NSActivityAssertion", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "NSCondition",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("lock", c_lock),
            ("tryLock", c_try_lock),
            ("unlock", c_unlock),
            ("wait", c_wait),
            ("waitUntilDate:", c_wait_until),
            ("signal", c_signal),
            ("broadcast", c_broadcast),
            ("name", c_name),
            ("setName:", c_set_name),
        ],
    },
    ClassTemplate {
        name: "NSPort",
        superclass: Some("NSObject"),
        class_methods: &[("port", port_class_new)],
        instance_methods: &[
            ("init", port_init),
            ("delegate", port_delegate),
            ("setDelegate:", port_set_delegate),
            ("isValid", port_valid),
            ("invalidate", port_invalidate),
            ("scheduleInRunLoop:forMode:", port_schedule),
            ("removeFromRunLoop:forMode:", port_unschedule),
            ("sendBeforeDate:components:from:reserved:", port_send),
        ],
    },
    ClassTemplate { name: "NSMachPort", superclass: Some("NSPort"), class_methods: &[], instance_methods: &[("machPort", port_number)] },
];

#[cfg(test)]
mod pipe_tests {
    use crate::testbench::Bench;

    #[test]
    fn pipes_carry_bytes_between_their_file_handles() {
        let mut b = Bench::new();
        let pipe = b.class_msg("NSPipe", "pipe", &[]);
        let r = b.msg(pipe, "fileHandleForReading", &[]);
        let w = b.msg(pipe, "fileHandleForWriting", &[]);
        let rfd = b.msg(r, "fileDescriptor", &[]);
        let wfd = b.msg(w, "fileDescriptor", &[]);
        assert!(rfd > 2 && wfd > 2 && rfd != wfd);
        let d = b.data(b"hello pipe");
        b.msg(w, "writeData:", &[d]);
        let part = b.msg(r, "readDataOfLength:", &[5]);
        assert_eq!(b.msg(part, "length", &[]), 5);
        let avail = b.msg(r, "availableData", &[]);
        assert_eq!(b.msg(avail, "length", &[]), 5);
        let d = b.data(b"!");
        b.msg(w, "writeData:", &[d]);
        b.msg(w, "closeFile", &[]);
        let rest = b.msg(r, "readDataToEndOfFile", &[]);
        assert_eq!(b.msg(rest, "length", &[]), 1);
        let end = b.msg(r, "readDataToEndOfFile", &[]);
        assert_eq!(b.msg(end, "length", &[]), 0);
    }
}

#[cfg(test)]
mod clock_tests {
    use crate::testbench::Bench;

    fn f64_of((lo, hi): (u32, u32)) -> f64 {
        f64::from_bits(((hi as u64) << 32) | lo as u64)
    }

    #[test]
    fn uptime_and_media_time_share_one_clock() {
        let mut b = Bench::new();
        let info = b.class_msg("NSProcessInfo", "processInfo", &[]);
        let s = crate::objc::sel(&mut b.m, "systemUptime");
        let uptime = f64_of(crate::objc::msg_send(&mut b.m, info, s, &[]));
        let media = f64_of(b.call("_CACurrentMediaTime", &[]));
        assert!((uptime - media).abs() < 1.0, "{uptime} vs {media}");
    }
}
