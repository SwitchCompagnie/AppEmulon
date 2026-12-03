use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use super::iconv::Conv;

const ERANGE: i32 = 34;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub(crate) priority: i32,
    pub(crate) langinfo: HashMap<i32, GuestPtr>,
    pub(crate) protocols: HashMap<String, GuestPtr>,
    pub(crate) convs: HashMap<GuestPtr, Conv>,
    pub(crate) passwd: GuestPtr,
    pub(crate) atfork: Vec<(GuestPtr, GuestPtr, GuestPtr)>,
    #[serde(default)]
    pub(crate) group: GuestPtr,
    #[serde(default)]
    pub(crate) shells: Vec<GuestPtr>,
    #[serde(default)]
    pub(crate) next_shell: usize,
}

struct Account {
    name: &'static str,
    id: u32,
}

const MOBILE: Account = Account { name: "mobile", id: 501 };

fn pack_strings(m: &mut Machine, buf: GuestPtr, len: u32, strings: &[&str]) -> Option<Vec<GuestPtr>> {
    let need: u32 = strings.iter().map(|s| s.len() as u32 + 1).sum();
    if need > len {
        return None;
    }
    let mut out = Vec::new();
    let mut p = buf;
    for s in strings {
        m.mem_mut().write_cstr(p, s.as_bytes());
        out.push(p);
        p += s.len() as u32 + 1;
    }
    Some(out)
}

fn fill_passwd(m: &mut Machine, pwd: GuestPtr, buf: GuestPtr, len: u32, result: GuestPtr) {
    let home = m.fs.guest_home().to_string();
    let Some(p) = pack_strings(m, buf, len, &[MOBILE.name, "*", "", "Mobile User", &home, "/bin/sh"]) else {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(ERANGE);
        return;
    };
    let mem = m.mem_mut();
    mem.write_u32(pwd, p[0]);
    mem.write_u32(pwd + 4, p[1]);
    mem.write_u32(pwd + 8, MOBILE.id);
    mem.write_u32(pwd + 12, MOBILE.id);
    mem.write_u32(pwd + 16, 0);
    mem.write_u32(pwd + 20, p[2]);
    mem.write_u32(pwd + 24, p[3]);
    mem.write_u32(pwd + 28, p[4]);
    mem.write_u32(pwd + 32, p[5]);
    mem.write_u32(pwd + 36, 0);
    mem.write_u32(result, pwd);
    m.ret_i32(0);
}

fn static_passwd(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.posix2.passwd != 0 {
        return m.fw.libc.posix2.passwd;
    }
    let len = 64 + m.fs.guest_home().len() as u32;
    let pwd = m.alloc_static(40 + len);
    let result = m.alloc_static(4);
    fill_passwd(m, pwd, pwd + 40, len, result);
    m.fw.libc.posix2.passwd = pwd;
    pwd
}

fn getpwuid(m: &mut Machine) {
    let (uid,): (u32,) = m.args();
    let r = if uid == MOBILE.id { static_passwd(m) } else { 0 };
    m.ret_u32(r);
}

fn getpwnam(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let r = if name != 0 && m.mem().cstr(name) == MOBILE.name { static_passwd(m) } else { 0 };
    m.ret_u32(r);
}

fn fill_group(m: &mut Machine, grp: GuestPtr, buf: GuestPtr, len: u32, result: GuestPtr) {
    if len < 4 {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(ERANGE);
        return;
    }
    let Some(p) = pack_strings(m, buf + 4, len - 4, &[MOBILE.name, "*"]) else {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(ERANGE);
        return;
    };
    let mem = m.mem_mut();
    mem.write_u32(buf, 0);
    mem.write_u32(grp, p[0]);
    mem.write_u32(grp + 4, p[1]);
    mem.write_u32(grp + 8, MOBILE.id);
    mem.write_u32(grp + 12, buf);
    mem.write_u32(result, grp);
    m.ret_i32(0);
}

fn static_group(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.posix2.group != 0 {
        return m.fw.libc.posix2.group;
    }
    let len = 32;
    let grp = m.alloc_static(16 + len);
    let result = m.alloc_static(4);
    fill_group(m, grp, grp + 16, len, result);
    m.fw.libc.posix2.group = grp;
    grp
}

fn getgrgid(m: &mut Machine) {
    let (gid,): (u32,) = m.args();
    let r = if gid == MOBILE.id { static_group(m) } else { 0 };
    m.ret_u32(r);
}

const SHELLS: [&str; 6] = ["/bin/bash", "/bin/csh", "/bin/ksh", "/bin/sh", "/bin/tcsh", "/bin/zsh"];

fn getusershell(m: &mut Machine) {
    if m.fw.libc.posix2.shells.is_empty() {
        let list: Vec<GuestPtr> = SHELLS.iter().map(|s| m.alloc_static_cstr(s)).collect();
        m.fw.libc.posix2.shells = list;
    }
    let i = m.fw.libc.posix2.next_shell;
    let r = m.fw.libc.posix2.shells.get(i).copied().unwrap_or(0);
    if r != 0 {
        m.fw.libc.posix2.next_shell = i + 1;
    }
    m.ret_u32(r);
}

fn setusershell(m: &mut Machine) {
    m.fw.libc.posix2.next_shell = 0;
}

fn getpwuid_r(m: &mut Machine) {
    let (uid, pwd, buf, len, result): (u32, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if uid != MOBILE.id {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(0);
        return;
    }
    fill_passwd(m, pwd, buf, len, result);
}

fn getpwnam_r(m: &mut Machine) {
    let (name, pwd, buf, len, result): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if m.mem().cstr(name) != MOBILE.name {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(0);
        return;
    }
    fill_passwd(m, pwd, buf, len, result);
}

fn getgrgid_r(m: &mut Machine) {
    let (gid, grp, buf, len, result): (u32, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if gid != MOBILE.id {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(0);
        return;
    }
    fill_group(m, grp, buf, len, result);
}

fn getgrnam_r(m: &mut Machine) {
    let (name, grp, buf, len, result): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if m.mem().cstr(name) != MOBILE.name {
        m.mem_mut().write_u32(result, 0);
        m.ret_i32(0);
        return;
    }
    fill_group(m, grp, buf, len, result);
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn getpwuid_and_getpwnam_describe_the_mobile_user() {
        let mut b = Bench::new();
        let home = b.fs.guest_home().to_string();
        let pw = b.call_u32("_getpwuid", &[501]);
        assert_ne!(pw, 0);
        assert_eq!(b.read_cstr(b.read_u32(pw)), "mobile");
        assert_eq!(b.read_u32(pw + 8), 501);
        assert_eq!(b.read_u32(pw + 12), 501);
        assert_eq!(b.read_cstr(b.read_u32(pw + 28)), home);
        assert_eq!(b.read_cstr(b.read_u32(pw + 32)), "/bin/sh");
        assert_eq!(b.call_u32("_getpwuid", &[0]), 0);
        let name = b.cstr("mobile");
        assert_eq!(b.call_u32("_getpwnam", &[name]), pw);
        let other = b.cstr("root");
        assert_eq!(b.call_u32("_getpwnam", &[other]), 0);
        let uid = b.call_u32("_getuid", &[]);
        assert_eq!(b.call_u32("_getpwuid", &[uid]), pw);
    }

    #[test]
    fn getgrgid_and_getusershell() {
        let mut b = Bench::new();
        let gr = b.call_u32("_getgrgid", &[501]);
        assert_ne!(gr, 0);
        assert_eq!(b.read_cstr(b.read_u32(gr)), "mobile");
        assert_eq!(b.read_u32(gr + 8), 501);
        assert_eq!(b.read_u32(b.read_u32(gr + 12)), 0);
        assert_eq!(b.call_u32("_getgrgid", &[501]), gr);
        assert_eq!(b.call_u32("_getgrgid", &[0]), 0);
        let mut shells = Vec::new();
        loop {
            let s = b.call_u32("_getusershell", &[]);
            if s == 0 {
                break;
            }
            shells.push(b.read_cstr(s));
        }
        assert!(shells.contains(&"/bin/sh".to_string()));
        b.call_u32("_endusershell", &[]);
        let again = b.call_u32("_getusershell", &[]);
        assert_eq!(b.read_cstr(again), shells[0]);
    }

    #[test]
    fn truncate_and_valloc() {
        let mut b = Bench::new();
        let home = b.fs.guest_home().to_string();
        let path = b.cstr(&format!("{home}/Documents/t.bin"));
        let mode = b.cstr("w");
        let f = b.call_u32("_fopen", &[path, mode]);
        assert_ne!(f, 0);
        let data = b.bytes(&[7u8; 100]);
        b.call_u32("_fwrite", &[data, 1, 100, f]);
        b.call_u32("_fclose", &[f]);
        assert_eq!(b.call_u32("_truncate", &[path, 10, 0]), 0);
        let host = b.fs.resolve(&format!("{home}/Documents/t.bin")).expect("resolved").host;
        assert_eq!(std::fs::metadata(&host).expect("file").len(), 10);
        let missing = b.cstr(&format!("{home}/Documents/none.bin"));
        assert_eq!(b.call_u32("_truncate", &[missing, 0, 0]) as i32, -1);
        for size in [1, 100, 5000, 70000] {
            let p = b.call_u32("_valloc", &[size]);
            assert_eq!(p % 4096, 0);
            assert!(b.call_u32("_malloc_size", &[p]) >= size);
            b.call_u32("_free", &[p]);
        }
        let mask = crate::dyld::resolve_symbol(&mut b.m, "_vm_page_mask").expect("vm_page_mask");
        assert_eq!(b.read_u32(mask), 4095);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_getpwuid", getpwuid),
    ("_getpwnam", getpwnam),
    ("_getpwuid_r", getpwuid_r),
    ("_getpwnam_r", getpwnam_r),
    ("_getgrgid_r", getgrgid_r),
    ("_getgrnam_r", getgrnam_r),
    ("_getgrgid", getgrgid),
    ("_getusershell", getusershell),
    ("_setusershell", setusershell),
    ("_endusershell", setusershell),
];
