use super::set_errno;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::user_path;

const ENOENT: i32 = 2;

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

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_statfs", statfs),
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
