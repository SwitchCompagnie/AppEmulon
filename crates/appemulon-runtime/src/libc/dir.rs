use super::set_errno;
use super::user_path;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const ENOENT: i32 = 2;

const EBADF: i32 = 9;

const ENOTDIR: i32 = 20;

const DIRENT_SIZE: u32 = 1048;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DirStream {
    names: Vec<(String, u8)>,
    pos: usize,
    entry: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub(crate) dirs: HashMap<GuestPtr, DirStream>,
    pub(crate) named_sems: HashMap<String, GuestPtr>,
    pub(crate) sem_values: HashMap<GuestPtr, i64>,
    pub(crate) handlers: HashMap<i32, [u32; 3]>,
    pub fault_streak: (u32, u32),
    pub sigreturn: GuestPtr,
    pub signal_frames: Vec<(u32, GuestPtr)>,
    pub addrinfos: HashMap<GuestPtr, Vec<GuestPtr>>,
    pub(crate) arch_info: GuestPtr,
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

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_opendir", opendir),
    ("_readdir", readdir),
    ("_readdir_r", readdir_r),
    ("_rewinddir", rewinddir),
    ("_closedir", closedir),
];
