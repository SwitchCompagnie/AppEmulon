use super::set_errno;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::user_path;

const ENOENT: i32 = 2;

const CMN_NAME: u32 = 0x1;
const CMN_DEVID: u32 = 0x2;
const CMN_FSID: u32 = 0x4;
const CMN_OBJTYPE: u32 = 0x8;
const CMN_OBJTAG: u32 = 0x10;
const CMN_OBJID: u32 = 0x20;
const CMN_OBJPERMANENTID: u32 = 0x40;
const CMN_PAROBJID: u32 = 0x80;
const CMN_SCRIPT: u32 = 0x100;
const CMN_CRTIME: u32 = 0x200;
const CMN_MODTIME: u32 = 0x400;
const CMN_CHGTIME: u32 = 0x800;
const CMN_ACCTIME: u32 = 0x1000;
const CMN_BKUPTIME: u32 = 0x2000;
const CMN_FNDRINFO: u32 = 0x4000;
const CMN_OWNERID: u32 = 0x8000;
const CMN_GRPID: u32 = 0x10000;
const CMN_ACCESSMASK: u32 = 0x20000;
const CMN_FLAGS: u32 = 0x40000;
const CMN_SUPPORTED: u32 = 0x7ffff;
const DIR_LINKCOUNT: u32 = 0x1;
const DIR_ENTRYCOUNT: u32 = 0x2;
const FILE_TOTALSIZE: u32 = 0x2;
const FILE_ALLOCSIZE: u32 = 0x4;
const FILE_IOBLOCKSIZE: u32 = 0x8;
const FILE_DATALENGTH: u32 = 0x200;
const FILE_DATAALLOCSIZE: u32 = 0x400;

fn getattrlist(m: &mut Machine) {
    let (path, list, buf, size, _options): (GuestPtr, GuestPtr, GuestPtr, u32, u32) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    let Some((meta, id)) = m.fs.resolve(&p).and_then(|h| super::posix::path_stat(&h.host)) else {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    };
    let common = m.mem().read_u32(list + 4);
    let vol = m.mem().read_u32(list + 8);
    let dir = m.mem().read_u32(list + 12);
    let file = m.mem().read_u32(list + 16);
    let fork = m.mem().read_u32(list + 20);
    if common & !CMN_SUPPORTED != 0 || vol != 0 || fork != 0 || dir & !(DIR_LINKCOUNT | DIR_ENTRYCOUNT) != 0 || file & !(FILE_TOTALSIZE | FILE_ALLOCSIZE | FILE_IOBLOCKSIZE | FILE_DATALENGTH | FILE_DATAALLOCSIZE) != 0 {
        m.crash(&format!("getattrlist with attributes common={common:#x} vol={vol:#x} dir={dir:#x} file={file:#x} fork={fork:#x} is not implemented yet"));
    }
    let (dev, ino) = id.unwrap_or((1, 1));
    let secs = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as u32).unwrap_or(0);
    let mtime = secs(meta.modified());
    let crtime = secs(meta.created());
    let atime = secs(meta.accessed());
    let name = p.rsplit('/').find(|s| !s.is_empty()).unwrap_or("/").as_bytes().to_vec();
    let is_dir = meta.is_dir();
    let mut fixed: Vec<u8> = Vec::new();
    let mut name_ref = None;
    let w32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    let w64 = |v: &mut Vec<u8>, x: u64| v.extend_from_slice(&x.to_le_bytes());
    for bit in 0..19 {
        let a = 1u32 << bit;
        if common & a == 0 {
            continue;
        }
        match a {
            CMN_NAME => {
                name_ref = Some(fixed.len());
                w32(&mut fixed, 0);
                w32(&mut fixed, name.len() as u32 + 1);
            }
            CMN_DEVID => w32(&mut fixed, dev),
            CMN_FSID => {
                w32(&mut fixed, dev);
                w32(&mut fixed, 0x11);
            }
            CMN_OBJTYPE => w32(&mut fixed, if is_dir { 2 } else { 1 }),
            CMN_OBJTAG => w32(&mut fixed, 16),
            CMN_OBJID | CMN_OBJPERMANENTID => {
                w32(&mut fixed, ino as u32);
                w32(&mut fixed, 0);
            }
            CMN_PAROBJID => {
                w32(&mut fixed, 2);
                w32(&mut fixed, 0);
            }
            CMN_SCRIPT => w32(&mut fixed, 0),
            CMN_CRTIME | CMN_MODTIME | CMN_CHGTIME | CMN_ACCTIME | CMN_BKUPTIME => {
                let t = match a {
                    CMN_CRTIME => crtime,
                    CMN_ACCTIME => atime,
                    CMN_BKUPTIME => 0,
                    _ => mtime,
                };
                w32(&mut fixed, t);
                w32(&mut fixed, 0);
            }
            CMN_FNDRINFO => fixed.extend_from_slice(&[0; 32]),
            CMN_OWNERID | CMN_GRPID => w32(&mut fixed, 501),
            CMN_ACCESSMASK => w32(&mut fixed, if is_dir { 0o40755 } else { 0o100644 }),
            CMN_FLAGS => w32(&mut fixed, 0),
            _ => {}
        }
    }
    if dir & DIR_LINKCOUNT != 0 {
        w32(&mut fixed, 1);
    }
    if dir & DIR_ENTRYCOUNT != 0 {
        let n = m.fs.resolve(&p).and_then(|h| crate::payload::read_dir(&h.host).ok()).map(|d| d.count()).unwrap_or(0);
        w32(&mut fixed, n as u32);
    }
    let len = meta.len();
    for a in [FILE_TOTALSIZE, FILE_ALLOCSIZE, FILE_IOBLOCKSIZE, FILE_DATALENGTH, FILE_DATAALLOCSIZE] {
        if file & a == 0 {
            continue;
        }
        match a {
            FILE_IOBLOCKSIZE => w32(&mut fixed, 4096),
            FILE_ALLOCSIZE | FILE_DATAALLOCSIZE => w64(&mut fixed, len.div_ceil(4096) * 4096),
            _ => w64(&mut fixed, len),
        }
    }
    let mut out = Vec::new();
    w32(&mut out, 0);
    let base = out.len();
    out.extend_from_slice(&fixed);
    if let Some(r) = name_ref {
        let off = (out.len() - (base + r)) as u32;
        out[base + r..base + r + 4].copy_from_slice(&off.to_le_bytes());
        out.extend_from_slice(&name);
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    let total = out.len() as u32;
    out[0..4].copy_from_slice(&total.to_le_bytes());
    let n = total.min(size) as usize;
    m.mem_mut().write_bytes(buf, &out[..n]);
    m.ret_i32(0);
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

fn fstatfs(m: &mut Machine) {
    let (fd, buf): (i32, GuestPtr) = m.args();
    if fd < 0 {
        set_errno(m, 9);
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

const ENOTTY: i32 = 25;
const FSIOC_SYNC_VOLUME: u32 = 0x8004_4101;

fn fsctl(m: &mut Machine) {
    let (path, request, _data, _options): (GuestPtr, u32, GuestPtr, u32) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_i32(-1);
        return;
    };
    if !m.fs.is_dir(&p) && !m.fs.resolve(&p).is_some_and(|h| h.host.exists()) {
        set_errno(m, ENOENT);
        m.ret_i32(-1);
        return;
    }
    let group = (request >> 8) & 0xff;
    if request == FSIOC_SYNC_VOLUME {
        m.ret_i32(0);
    } else if group == b'h' as u32 || group == b'A' as u32 {
        m.crash(&format!("fsctl request {request:#x} on {p} is not implemented yet"));
    } else {
        set_errno(m, ENOTTY);
        m.ret_i32(-1);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_statfs", statfs),
    ("_fsctl", fsctl),
    ("_getattrlist", getattrlist),
    ("_fstatfs", fstatfs),
    ("_getfsstat", getfsstat),
    ("_setxattr", setxattr),
    ("_getxattr", getxattr),
    ("_removexattr", removexattr),
    ("_statvfs", statvfs),
];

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

#[cfg(test)]
mod tests {
    #[test]
    fn getattrlist_reports_name_type_and_size() {
        let mut b = crate::testbench::Bench::new();
        let p = format!("{}/tmp/attrs.bin", b.m.fs.guest_home());
        let path = b.cstr(&p);
        let fd = b.call_u32("_open", &[path, 0x602, 0o644]);
        let data = b.alloc(10);
        b.call_u32("_write", &[fd, data, 10]);
        b.call_u32("_close", &[fd]);
        let list = b.alloc(24);
        b.write(list, &[5, 0, 0, 0]);
        for (i, v) in [0x9u32, 0, 0, 0x2, 0].iter().enumerate() {
            b.write(list + 4 + i as u32 * 4, &v.to_le_bytes());
        }
        let buf = b.alloc(64);
        assert_eq!(b.call_u32("_getattrlist", &[path, list, buf, 64, 0]), 0);
        let total = b.read_u32(buf);
        let name_off = b.read_u32(buf + 4);
        assert_eq!(b.read_cstr(buf + 4 + name_off), "attrs.bin");
        assert_eq!(b.read_u32(buf + 12), 1);
        assert_eq!(u64::from_le_bytes(b.read(buf + 16, 8).try_into().unwrap()), 10);
        assert_eq!(total, 24 + 12);
    }
}
