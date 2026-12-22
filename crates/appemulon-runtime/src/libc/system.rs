use super::set_errno;
use crate::abi::VaList;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};

const ENOENT: i32 = 2;
const ESRCH: i32 = 3;
const ENOMEM: i32 = 12;
const EINVAL: i32 = 22;
const PHYSMEM: u64 = 512 * 1024 * 1024;
const SA_RESTART: u32 = 0x2;
const SA_SIGINFO: u32 = 0x40;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub mappings: HashMap<GuestPtr, Mapping>,
    pub raw_allocs: HashMap<GuestPtr, GuestPtr>,
    pub exe_name: GuestPtr,
    pub all_image_infos: GuestPtr,
    #[serde(default)]
    pub library_names: Vec<GuestPtr>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Mapping {
    len: u32,
    #[serde(with = "crate::savestate::mapped_file")]
    file: Option<(std::fs::File, u64)>,
    shared: bool,
    unmapped: Vec<bool>,
}

const PAGE: u32 = 4096;

fn mapping_containing(m: &Machine, addr: GuestPtr, len: u32) -> Option<GuestPtr> {
    m.fw.libc.system.mappings.iter().find(|(start, map)| addr >= **start && addr as u64 + len as u64 <= **start as u64 + map.len.div_ceil(PAGE) as u64 * PAGE as u64).map(|(s, _)| *s)
}

fn mmap_fixed(m: &mut Machine, addr: GuestPtr, len: u32, anon: bool, prot: u32) {
    if !addr.is_multiple_of(PAGE) {
        set_errno(m, EINVAL);
        m.ret_u32(u32::MAX);
        return;
    }
    if !anon {
        m.crash("mmap of a file with MAP_FIXED is not implemented yet");
    }
    let Some(start) = mapping_containing(m, addr, len) else {
        m.crash(&format!("mmap with MAP_FIXED at {addr:#x} (+{len:#x}) outside a region obtained from mmap is not implemented yet"));
    };
    let size = len.div_ceil(PAGE) * PAGE;
    super::mach::unprotect(m, addr, size);
    m.mem_mut().fill(addr, 0, size);
    apply_protection(m, addr, size, prot);
    if let Some(map) = m.fw.libc.system.mappings.get_mut(&start) {
        let first = ((addr - start) / PAGE) as usize;
        for page in map.unmapped.iter_mut().skip(first).take((size / PAGE) as usize) {
            *page = false;
        }
    }
    m.ret_u32(addr);
}

enum Value {
    Str(String),
    Int(i32),
    Long(u64),
    Bytes(Vec<u8>),
}

fn boottime_bytes(m: &Machine) -> Vec<u8> {
    let boot = crate::libc::time::unix_now() - m.now_seconds() - 3600.0;
    let mut v = (boot as i32).to_le_bytes().to_vec();
    v.extend_from_slice(&0i32.to_le_bytes());
    v
}

fn by_name(m: &Machine, name: &str) -> Option<Value> {
    Some(match name {
        "hw.machine" => Value::Str(crate::uikit::machine_id().into()),
        "hw.model" => Value::Str(crate::uikit::hardware_model().into()),
        "hw.ncpu" | "hw.physicalcpu" | "hw.logicalcpu" | "hw.activecpu" | "hw.physicalcpu_max" | "hw.logicalcpu_max" => Value::Int(1),
        "hw.byteorder" => Value::Int(1234),
        "hw.physmem" | "hw.usermem" => Value::Int(PHYSMEM as i32),
        "hw.memsize" => Value::Long(PHYSMEM),
        "hw.pagesize" => Value::Int(4096),
        "hw.cpufrequency" | "hw.cpufrequency_max" => Value::Int(1_000_000_000),
        "hw.busfrequency" | "hw.busfrequency_max" => Value::Int(100_000_000),
        "hw.tbfrequency" => Value::Int(24_000_000),
        "hw.cputype" => Value::Int(12),
        "hw.cpusubtype" => Value::Int(9),
        "hw.cachelinesize" => Value::Int(64),
        "hw.l1icachesize" | "hw.l1dcachesize" => Value::Int(32 * 1024),
        "hw.l2cachesize" => Value::Int(512 * 1024),
        "kern.ostype" => Value::Str("Darwin".into()),
        "kern.osrelease" => Value::Str(crate::uikit::device::os_release(m).darwin.into()),
        "kern.osversion" => Value::Str(crate::uikit::device::os_release(m).build.into()),
        "kern.version" => Value::Str("Darwin Kernel Version 11.0.0: Sun Apr  8 21:52:26 PDT 2012; root:xnu-1878.11.10~1/RELEASE_ARM_S5L8930X".into()),
        "kern.hostname" => Value::Str(crate::uikit::device_model().into()),
        "kern.boottime" => Value::Bytes(boottime_bytes(m)),
        "kern.maxproc" => Value::Int(512),
        "kern.maxfiles" => Value::Int(12288),
        "kern.argmax" => Value::Int(262144),
        _ => return None,
    })
}

const MIB_NAMES: &[([i32; 2], &str)] = &[
    ([6, 1], "hw.machine"),
    ([6, 2], "hw.model"),
    ([6, 3], "hw.ncpu"),
    ([6, 4], "hw.byteorder"),
    ([6, 5], "hw.physmem"),
    ([6, 6], "hw.usermem"),
    ([6, 7], "hw.pagesize"),
    ([6, 14], "hw.busfrequency"),
    ([6, 15], "hw.cpufrequency"),
    ([6, 24], "hw.memsize"),
    ([6, 25], "hw.availcpu"),
    ([1, 1], "kern.ostype"),
    ([1, 2], "kern.osrelease"),
    ([1, 4], "kern.version"),
    ([1, 6], "kern.maxproc"),
    ([1, 7], "kern.maxfiles"),
    ([1, 8], "kern.argmax"),
    ([1, 10], "kern.hostname"),
    ([1, 21], "kern.boottime"),
    ([1, 65], "kern.osversion"),
];

fn sysctlnametomib(m: &mut Machine) {
    let (name, mibp, sizep): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let n = m.mem().cstr(name);
    let Some((mib, _)) = MIB_NAMES.iter().find(|(_, s)| *s == n) else {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    };
    let room = if sizep == 0 { 0 } else { m.mem().read_u32(sizep) };
    if room < mib.len() as u32 {
        set_errno(m, 12);
        m.ret_i32(-1);
        return;
    }
    for (i, v) in mib.iter().enumerate() {
        m.mem_mut().write_u32(mibp + i as u32 * 4, *v as u32);
    }
    m.mem_mut().write_u32(sizep, mib.len() as u32);
    m.ret_i32(0);
}

fn by_mib(m: &Machine, mib: &[i32]) -> Option<Value> {
    let name = match mib {
        [1, 14, 1, _] => return Some(Value::Bytes(vec![0; 492])),
        [4, 17, 0, 18, 3, idx] => return net_iflist(*idx),
        [a, b] => match MIB_NAMES.iter().find(|(k, _)| k == &[*a, *b]) {
            Some((_, n)) => *n,
            None => return None,
        },
        _ => return None,
    };
    if name == "hw.availcpu" {
        return Some(Value::Int(1));
    }
    by_name(m, name)
}

const MAC: [u8; 6] = [0x02, 0x1a, 0x7d, 0x5c, 0x3e, 0x91];

fn net_iflist(idx: i32) -> Option<Value> {
    let (name, mac): (&str, &[u8]) = match idx {
        1 => ("lo0", &[]),
        2 => ("en0", &MAC),
        3 => ("pdp_ip0", &[]),
        _ => return None,
    };
    let mut sdl = vec![0u8; 8];
    sdl[1] = 18;
    sdl[2..4].copy_from_slice(&(idx as u16).to_le_bytes());
    sdl[4] = if idx == 2 { 6 } else if idx == 1 { 24 } else { 255 };
    sdl[5] = name.len() as u8;
    sdl[6] = mac.len() as u8;
    sdl.extend_from_slice(name.as_bytes());
    sdl.extend_from_slice(mac);
    while sdl.len() < 20 || !sdl.len().is_multiple_of(4) {
        sdl.push(0);
    }
    sdl[0] = sdl.len() as u8;
    let mut hdr = vec![0u8; 112];
    let total = (hdr.len() + sdl.len()) as u16;
    hdr[0..2].copy_from_slice(&total.to_le_bytes());
    hdr[2] = 5;
    hdr[3] = 14;
    hdr[4..8].copy_from_slice(&0x10i32.to_le_bytes());
    let flags: i32 = if idx == 1 { 0x8049 } else { 0x8863 };
    hdr[8..12].copy_from_slice(&flags.to_le_bytes());
    hdr[12..14].copy_from_slice(&(idx as u16).to_le_bytes());
    hdr[16] = sdl[4];
    hdr[19] = mac.len() as u8;
    hdr[24..28].copy_from_slice(&(if idx == 1 { 16384u32 } else { 1500u32 }).to_le_bytes());
    hdr.extend_from_slice(&sdl);
    Some(Value::Bytes(hdr))
}

fn bytes_of(v: Value) -> Vec<u8> {
    match v {
        Value::Str(s) => {
            let mut b = s.into_bytes();
            b.push(0);
            b
        }
        Value::Int(i) => i.to_le_bytes().to_vec(),
        Value::Long(l) => l.to_le_bytes().to_vec(),
        Value::Bytes(b) => b,
    }
}

fn answer(m: &mut Machine, v: Option<Value>, oldp: GuestPtr, oldlenp: GuestPtr, newp: GuestPtr) {
    let Some(v) = v else {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    };
    if newp != 0 {
        set_errno(m, 1);
        m.ret_i32(-1);
        return;
    }
    let bytes = bytes_of(v);
    if oldlenp == 0 {
        m.ret_i32(0);
        return;
    }
    if oldp == 0 {
        m.mem_mut().write_u32(oldlenp, bytes.len() as u32);
        m.ret_i32(0);
        return;
    }
    let cap = m.mem().read_u32(oldlenp) as usize;
    if cap < bytes.len() {
        m.mem_mut().write_bytes(oldp, &bytes[..cap]);
        m.mem_mut().write_u32(oldlenp, cap as u32);
        set_errno(m, ENOMEM);
        m.ret_i32(-1);
        return;
    }
    m.mem_mut().write_bytes(oldp, &bytes);
    m.mem_mut().write_u32(oldlenp, bytes.len() as u32);
    m.ret_i32(0);
}

fn sysctl(m: &mut Machine) {
    let (name, namelen, oldp, oldlenp, newp, _newlen): (GuestPtr, u32, GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    let mib: Vec<i32> = (0..namelen.min(12)).map(|i| m.mem().read_i32(name + i * 4)).collect();
    let v = by_mib(m, &mib);
    answer(m, v, oldp, oldlenp, newp);
}

fn sysctlbyname(m: &mut Machine) {
    let (name, oldp, oldlenp, newp, _newlen): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    let n = m.mem().cstr(name);
    let v = by_name(m, &n);
    answer(m, v, oldp, oldlenp, newp);
}

fn uname(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    let fields = [
        "Darwin",
        crate::uikit::device_model(),
        crate::uikit::device::os_release(m).darwin,
        "Darwin Kernel Version 11.0.0: Sun Apr  8 21:52:26 PDT 2012; root:xnu-1878.11.10~1/RELEASE_ARM_S5L8930X",
        crate::uikit::machine_id(),
    ];
    m.mem_mut().fill(buf, 0, 256 * 5);
    for (i, f) in fields.iter().enumerate() {
        m.mem_mut().write_cstr(buf + i as u32 * 256, f.as_bytes());
    }
    m.ret_i32(0);
}

fn mach_host_self(m: &mut Machine) {
    m.ret_u32(0x103);
}

const KERN_INVALID_NAME: i32 = 15;
const KERN_NO_SPACE: i32 = 3;
const KERN_INVALID_VALUE: i32 = 18;

fn mach_port_mod_refs(m: &mut Machine) {
    let (_task, name, right, _delta): (u32, u32, u32, i32) = m.args();
    if name != 0x103 {
        m.ret_i32(KERN_INVALID_NAME);
        return;
    }
    m.ret_i32(if right > 4 { KERN_INVALID_VALUE } else { 0 });
}

fn mach_make_memory_entry_64(m: &mut Machine) {
    let (_task, _size, _offset_lo, _offset_hi, _perm, out, _parent): (u32, GuestPtr, u32, u32, u32, GuestPtr, u32) = m.args();
    if out != 0 {
        m.mem_mut().write_u32(out, 0);
    }
    m.ret_i32(KERN_NO_SPACE);
}

fn mach_port_deallocate(m: &mut Machine) {
    let (_task, name): (u32, u32) = m.args();
    let known = matches!(name, 0x103 | super::mach::SYSTEM_CLOCK_PORT | super::mach::CALENDAR_CLOCK_PORT)
        || m.fw.libc.sync.thread_ports.values().any(|p| *p == name)
        || super::mach::is_queue(m, name)
        || super::sync::is_semaphore(m, name);
    m.ret_i32(if known { 0 } else { KERN_INVALID_NAME });
}

fn host_info(m: &mut Machine) {
    let (_host, flavor, info, count): (u32, i32, GuestPtr, GuestPtr) = m.args();
    if flavor != 1 {
        m.crash(&format!("host_info: flavor {flavor} is not implemented yet (only HOST_BASIC_INFO)"));
    }
    let words: [u32; 12] = [1, 1, PHYSMEM as u32, 12, 9, 0, 1, 1, 1, 1, PHYSMEM as u32, (PHYSMEM >> 32) as u32];
    let cap = m.mem().read_u32(count).min(words.len() as u32);
    for (i, v) in words.iter().take(cap as usize).enumerate() {
        m.mem_mut().write_u32(info + i as u32 * 4, *v);
    }
    m.mem_mut().write_u32(count, cap);
    m.ret_i32(0);
}

fn host_statistics(m: &mut Machine) {
    let (_host, flavor, info, count): (u32, i32, GuestPtr, GuestPtr) = m.args();
    if flavor != 2 {
        m.ret_i32(4);
        return;
    }
    let pages = (PHYSMEM / 4096) as u32;
    let stats = [pages / 5, pages / 4, pages / 6, pages / 8, 1_200_000, 600_000, 300_000, 20_000, 9_000, 400, 120_000, 90_000, 0, 0, 0];
    let cap = m.mem().read_u32(count).min(stats.len() as u32);
    for (i, v) in stats.iter().take(cap as usize).enumerate() {
        m.mem_mut().write_u32(info + i as u32 * 4, *v);
    }
    m.mem_mut().write_u32(count, cap);
    m.ret_i32(0);
}

fn signal(m: &mut Machine) {
    let (sig, handler): (i32, u32) = m.args();
    if !(1..32).contains(&sig) || sig == 9 || sig == 17 {
        set_errno(m, EINVAL);
        m.ret_u32(u32::MAX);
        return;
    }
    let old = super::signals::set_action(m, sig, [handler, 0, SA_RESTART]);
    m.ret_u32(old[0]);
}

pub fn deliver_signal(m: &mut Machine, sig: i32) {
    super::kqueue::note_signal(m, sig);
    let [handler, _, flags] = super::signals::signal_action(m, sig);
    match handler {
        1 => {}
        0 => {
            if super::signals::default_ignored(sig) {
                return;
            }
            super::exit_process(m, 128 + sig);
        }
        h if flags & SA_SIGINFO != 0 => {
            m.call_guest(h, &[sig as u32, 0, 0]);
        }
        h => {
            m.call_guest(h, &[sig as u32]);
        }
    }
}

fn kill(m: &mut Machine) {
    let (pid, sig): (i32, i32) = m.args();
    if pid != 4242 && pid != 0 && pid != -1 {
        set_errno(m, ESRCH);
        m.ret_i32(-1);
        return;
    }
    if !(0..32).contains(&sig) {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    m.ret_i32(0);
    if sig != 0 {
        if sig == 9 {
            super::exit_process(m, 128 + 9);
        }
        deliver_signal(m, sig);
    }
}

fn mmap(m: &mut Machine) {
    let (addr, len, prot, flags, fd, offset): (u32, u32, u32, i32, i32, i64) = m.args();
    if len == 0 {
        set_errno(m, EINVAL);
        m.ret_u32(u32::MAX);
        return;
    }
    let anon = flags & 0x1000 != 0;
    if flags & 0x10 != 0 {
        mmap_fixed(m, addr, len, anon, prot);
        return;
    }
    let shared = flags & 1 != 0;
    let file = if anon {
        None
    } else {
        match m.fw.libc.fds.get(&fd) {
            Some(super::posix::Fd::File(f)) => match f.try_clone() {
                Ok(c) => Some(c),
                Err(_) => {
                    set_errno(m, 9);
                    m.ret_u32(u32::MAX);
                    return;
                }
            },
            _ => {
                set_errno(m, 9);
                m.ret_u32(u32::MAX);
                return;
            }
        }
    };
    let size = len.div_ceil(4096) * 4096;
    let p = m.heap.alloc(size + 4096);
    let aligned = p.div_ceil(4096) * 4096;
    m.mem_mut().fill(aligned, 0, size);
    let mut kept = None;
    if let Some(mut f) = file {
        let mut buf = Vec::with_capacity(len as usize);
        let _ = f.seek(SeekFrom::Start(offset as u64)).and_then(|_| (&mut f).take(len as u64).read_to_end(&mut buf));
        m.mem_mut().write_bytes(aligned, &buf);
        kept = Some((f, offset as u64));
    }
    apply_protection(m, aligned, size, prot);
    m.fw.libc.system.raw_allocs.insert(aligned, p);
    m.fw.libc.system.mappings.insert(aligned, Mapping { len, file: kept, shared, unmapped: vec![false; (size / PAGE) as usize] });
    m.ret_u32(aligned);
}

fn apply_protection(m: &mut Machine, addr: GuestPtr, size: u32, prot: u32) {
    if prot & 3 != 3 {
        super::mach::set_protection(m, addr, size, prot);
    }
}

fn munmap(m: &mut Machine) {
    let (addr, len): (GuestPtr, u32) = m.args();
    if addr % PAGE != 0 || len == 0 {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    let Some(start) = mapping_containing(m, addr, 1) else {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    };
    let (map_len, shared, file) = {
        let map = &m.fw.libc.system.mappings[&start];
        (map.len, map.shared, map.file.as_ref().and_then(|(f, off)| f.try_clone().ok().map(|c| (c, *off))))
    };
    let end = (addr as u64 + len as u64).min(start as u64 + map_len.div_ceil(PAGE) as u64 * PAGE as u64) as u32;
    if let (true, Some((mut f, off))) = (shared, file) {
        let data_end = end.min(start + map_len);
        if data_end > addr {
            let bytes = m.mem().bytes(addr, data_end - addr).to_vec();
            let _ = f.seek(SeekFrom::Start(off + (addr - start) as u64)).and_then(|_| f.write_all(&bytes));
        }
    }
    let all_gone = {
        let map = m.fw.libc.system.mappings.get_mut(&start).expect("mapping");
        let first = ((addr - start) / PAGE) as usize;
        let count = (end - addr).div_ceil(PAGE) as usize;
        for page in map.unmapped.iter_mut().skip(first).take(count) {
            *page = true;
        }
        map.unmapped.iter().all(|u| *u)
    };
    if all_gone {
        super::mach::restore_protection(m, start, map_len.div_ceil(PAGE) * PAGE);
        m.fw.libc.system.mappings.remove(&start);
        if let Some(raw) = m.fw.libc.system.raw_allocs.remove(&start) {
            m.heap.free(raw);
        }
    }
    m.ret_i32(0);
}

fn msync(m: &mut Machine) {
    let (addr, len, _flags): (GuestPtr, u32, i32) = m.args();
    let found = m.fw.libc.system.mappings.iter().find(|(start, map)| addr >= **start && addr < **start + map.len.max(1)).map(|(start, _)| *start);
    let Some(start) = found else {
        set_errno(m, 12);
        m.ret_i32(-1);
        return;
    };
    let (shared, file, map_len) = {
        let map = &m.fw.libc.system.mappings[&start];
        (map.shared, map.file.as_ref().and_then(|(f, off)| f.try_clone().ok().map(|c| (c, *off))), map.len)
    };
    if let (true, Some((mut f, off))) = (shared, file) {
        let end = (addr + len).min(start + map_len);
        if end > addr {
            let bytes = m.mem().bytes(addr, end - addr).to_vec();
            let _ = f.seek(SeekFrom::Start(off + (addr - start) as u64)).and_then(|_| f.write_all(&bytes));
        }
    }
    m.ret_i32(0);
}

fn futimes(m: &mut Machine) {
    let (fd, times): (i32, GuestPtr) = m.args();
    let when = if times == 0 {
        std::time::SystemTime::now()
    } else {
        let secs = m.mem().read_i32(times + 8) as i64;
        let us = m.mem().read_i32(times + 12) as u64;
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs.max(0) as u64) + std::time::Duration::from_micros(us)
    };
    let r = match m.fw.libc.fds.get_mut(&fd) {
        Some(super::posix::Fd::File(f)) => f.set_modified(when).map_err(|_| 1),
        Some(_) => Err(45),
        None => Err(9),
    };
    match r {
        Ok(()) => m.ret_i32(0),
        Err(e) => {
            set_errno(m, e);
            m.ret_i32(-1);
        }
    }
}

fn utimes(m: &mut Machine) {
    let (path, times): (GuestPtr, GuestPtr) = m.args();
    let Some(p) = super::user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let Some(hp) = m.fs.resolve(&p) else {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    };
    let when = if times == 0 {
        std::time::SystemTime::now()
    } else {
        let secs = m.mem().read_i32(times + 8) as i64;
        let us = m.mem().read_i32(times + 12) as u64;
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs.max(0) as u64) + std::time::Duration::from_micros(us)
    };
    match std::fs::OpenOptions::new().write(true).open(&hp.host).and_then(|f| f.set_modified(when)) {
        Ok(()) => m.ret_i32(0),
        Err(_) => {
            set_errno(m, ENOENT);
            m.ret_i32(-1);
        }
    }
}

fn if_nametoindex(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let r = match m.mem().cstr(name).as_str() {
        "lo0" => 1,
        "en0" => 2,
        "pdp_ip0" => 3,
        _ => 0,
    };
    m.ret_u32(r);
}

fn if_indextoname(m: &mut Machine) {
    let (index, buf): (u32, GuestPtr) = m.args();
    let name = match index {
        1 => "lo0",
        2 => "en0",
        3 => "pdp_ip0",
        _ => {
            super::set_errno(m, 6);
            m.ret_u32(0);
            return;
        }
    };
    m.mem_mut().write_cstr(buf, name.as_bytes());
    m.ret_u32(buf);
}

fn frames(m: &Machine, max: usize) -> Vec<u32> {
    let mut out = vec![m.cpu.lr()];
    let mut fp = m.cpu.reg(7);
    while out.len() < max && fp != 0 && fp.is_multiple_of(4) && (crate::STACK_REGION_BASE..crate::STACK_REGION_END).contains(&fp) {
        let next = m.mem().read_u32(fp);
        let lr = m.mem().read_u32(fp + 4);
        if lr == 0 {
            break;
        }
        out.push(lr);
        if next <= fp {
            break;
        }
        fp = next;
    }
    out.truncate(max);
    out
}

fn backtrace(m: &mut Machine) {
    let (buf, size): (GuestPtr, i32) = m.args();
    let f = frames(m, size.max(0) as usize);
    for (i, a) in f.iter().enumerate() {
        m.mem_mut().write_u32(buf + i as u32 * 4, *a);
    }
    m.ret_i32(f.len() as i32);
}

fn symbol_lines(m: &Machine, buf: GuestPtr, size: i32) -> Vec<String> {
    let exe = m.bundle.executable_name().to_string();
    (0..size.max(0) as u32)
        .map(|i| {
            let a = m.mem().read_u32(buf + i * 4);
            let sym = match m.dyld.symbol_at(a) {
                Some((base, name)) => format!("{} + {}", name.trim_start_matches('_'), (a & !1) - base),
                None => format!("{a:#x}"),
            };
            format!("{i:<4}{exe:<35} {a:#010x} {sym}")
        })
        .collect()
}

fn backtrace_symbols_fd(m: &mut Machine) {
    let (buf, size, fd): (GuestPtr, i32, i32) = m.args();
    for l in symbol_lines(m, buf, size) {
        super::posix::write_fd(m, fd, format!("{l}\n").as_bytes());
    }
}

fn backtrace_symbols(m: &mut Machine) {
    let (buf, size): (GuestPtr, i32) = m.args();
    let lines = symbol_lines(m, buf, size);
    let table = size.max(0) as u32 * 4;
    let total: u32 = table + lines.iter().map(|l| l.len() as u32 + 1).sum::<u32>();
    let p = m.heap.alloc(total.max(4));
    let mut cur = p + table;
    for (i, l) in lines.iter().enumerate() {
        m.mem_mut().write_u32(p + i as u32 * 4, cur);
        m.mem_mut().write_cstr(cur, l.as_bytes());
        cur += l.len() as u32 + 1;
    }
    m.ret_u32(p);
}

fn image_base(m: &Machine) -> u32 {
    crate::dyld::text_base(&m.dyld.image)
}

fn image_path(m: &Machine, library: Option<usize>) -> String {
    match library {
        None => m.fs.guest_executable_path(),
        Some(i) => format!("{}/{}", m.fs.guest_bundle_path().trim_end_matches('/'), m.dyld.libraries[i].path),
    }
}

fn image_name_ptr(m: &mut Machine, i: u32) -> GuestPtr {
    if i == 0 {
        return exe_name_ptr(m);
    }
    let idx = i as usize - 1;
    if idx >= m.dyld.libraries.len() {
        return 0;
    }
    while m.fw.libc.system.library_names.len() <= idx {
        let n = m.fw.libc.system.library_names.len();
        let p = image_path(m, Some(n));
        let ptr = m.alloc_static_cstr(&p);
        m.fw.libc.system.library_names.push(ptr);
    }
    m.fw.libc.system.library_names[idx]
}

fn dladdr(m: &mut Machine) {
    let (addr, info): (GuestPtr, GuestPtr) = m.args();
    let Some(which) = crate::dyld::image_containing(m, addr) else {
        m.ret_i32(0);
        return;
    };
    let base = match which {
        None => image_base(m),
        Some(i) => crate::dyld::text_base(&m.dyld.libraries[i].image),
    };
    let fname = image_name_ptr(m, which.map(|i| i as u32 + 1).unwrap_or(0));
    let (sname, saddr) = match m.dyld.symbol_at(addr) {
        Some((a, n)) => {
            let s = m.alloc_static_cstr(n.trim_start_matches('_'));
            (s, a)
        }
        None => (0, 0),
    };
    let mem = m.mem_mut();
    mem.write_u32(info, fname);
    mem.write_u32(info + 4, base);
    mem.write_u32(info + 8, sname);
    mem.write_u32(info + 12, saddr);
    m.ret_i32(1);
}

fn exe_name_ptr(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.system.exe_name == 0 {
        let p = m.fs.guest_executable_path();
        m.fw.libc.system.exe_name = m.alloc_static_cstr(&p);
    }
    m.fw.libc.system.exe_name
}

pub const ALL_IMAGE_INFOS_SIZE: u32 = 20;

pub fn all_image_infos(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.system.all_image_infos != 0 {
        return m.fw.libc.system.all_image_infos;
    }
    let headers = crate::dyld::image_headers(m);
    let count = headers.len() as u32;
    let images = m.alloc_static(12 * count);
    for (i, (base, _, _)) in headers.into_iter().enumerate() {
        let name = image_name_ptr(m, i as u32);
        let e = images + i as u32 * 12;
        let mem = m.mem_mut();
        mem.write_u32(e, base);
        mem.write_u32(e + 4, name);
        mem.write_u32(e + 8, 0);
    }
    let infos = m.alloc_static(ALL_IMAGE_INFOS_SIZE);
    let mem = m.mem_mut();
    mem.fill(infos, 0, ALL_IMAGE_INFOS_SIZE);
    mem.write_u32(infos, 1);
    mem.write_u32(infos + 4, count);
    mem.write_u32(infos + 8, images);
    m.fw.libc.system.all_image_infos = infos;
    infos
}

fn dyld_image_count(m: &mut Machine) {
    let r = 1 + m.dyld.libraries.len() as u32;
    m.ret_u32(r);
}

fn dyld_image_header(m: &mut Machine) {
    let (i,): (u32,) = m.args();
    let r = crate::dyld::image_headers(m).get(i as usize).map(|h| h.0).unwrap_or(0);
    m.ret_u32(r);
}

fn dyld_image_name(m: &mut Machine) {
    let (i,): (u32,) = m.args();
    let r = image_name_ptr(m, i);
    m.ret_u32(r);
}

fn wcslen(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let mut n = 0;
    while m.mem().read_u32(p + n * 4) != 0 {
        n += 1;
    }
    m.ret_u32(n);
}

fn swprintf(m: &mut Machine) {
    let (out, n, fmt, mut va): (GuestPtr, u32, GuestPtr, VaList) = m.args();
    let mut f = String::new();
    let mut q = fmt;
    loop {
        let u = m.mem().read_u32(q);
        if u == 0 {
            break;
        }
        f.push(char::from_u32(u).unwrap_or('?'));
        q += 4;
    }
    let bytes = super::printf::format(m, f.as_bytes(), &mut va, false);
    let s: Vec<char> = String::from_utf8_lossy(&bytes).chars().collect();
    if n == 0 {
        m.ret_i32(-1);
        return;
    }
    let take = s.len().min(n as usize - 1);
    for (i, c) in s.iter().take(take).enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *c as u32);
    }
    m.mem_mut().write_u32(out + take as u32 * 4, 0);
    m.ret_i32(if s.len() >= n as usize { -1 } else { s.len() as i32 });
}

fn cxa_pure_virtual(m: &mut Machine) {
    m.crash("pure virtual method called (__cxa_pure_virtual)");
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_sysctl", sysctl),
    ("_sysctlbyname", sysctlbyname),
    ("_sysctlnametomib", sysctlnametomib),
    ("_uname", uname),
    ("_mach_host_self", mach_host_self),
    ("_host_statistics", host_statistics),
    ("_host_info", host_info),
    ("_mach_port_mod_refs", mach_port_mod_refs),
    ("_mach_make_memory_entry_64", mach_make_memory_entry_64),
    ("_mach_port_deallocate", mach_port_deallocate),
    ("_signal", signal),
    ("_kill", kill),
    ("_mmap", mmap),
    ("_munmap", munmap),
    ("_msync", msync),
    ("_utimes", utimes),
    ("_futimes", futimes),
    ("_if_nametoindex", if_nametoindex),
    ("_if_indextoname", if_indextoname),
    ("_backtrace", backtrace),
    ("_backtrace_symbols", backtrace_symbols),
    ("_backtrace_symbols_fd", backtrace_symbols_fd),
    ("_dladdr", dladdr),
    ("__dyld_image_count", dyld_image_count),
    ("__dyld_get_image_header", dyld_image_header),
    ("__dyld_get_image_name", dyld_image_name),
    ("_wcslen", wcslen),
    ("_swprintf", swprintf),
    ("___cxa_pure_virtual", cxa_pure_virtual),
];

#[cfg(test)]
mod if_tests {
    use crate::testbench::Bench;

    #[test]
    fn interface_index_round_trip() {
        let mut b = Bench::new();
        let buf = b.alloc(16);
        for name in ["lo0", "en0", "pdp_ip0"] {
            let n = b.cstr(name);
            let i = b.call_u32("_if_nametoindex", &[n]);
            assert_eq!(b.call_u32("_if_indextoname", &[i, buf]), buf);
            assert_eq!(b.read_cstr(buf), name);
        }
        assert_eq!(b.call_u32("_if_indextoname", &[99, buf]), 0);
    }
}
