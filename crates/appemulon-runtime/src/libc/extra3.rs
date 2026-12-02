use super::{set_errno, user_path};
use crate::abi::VaList;
use crate::frameworks::DataFn;
use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const EINVAL: i32 = 22;
const ENOENT: i32 = 2;
const EINPROGRESS: i32 = 36;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    aio: HashMap<GuestPtr, (i32, i32)>,
    dl_handles: HashMap<String, GuestPtr>,
    dl_error: Option<String>,
    dl_error_buf: GuestPtr,
    rand48: u64,
    rand48_seeded: bool,
    inherit_sched: HashMap<GuestPtr, i32>,
    sched_params: HashMap<GuestPtr, (i32, i32)>,
    thread_names: HashMap<u32, String>,
    sig_mask: u32,
    alt_stack: [u32; 3],
    inet_buf: GuestPtr,
    arch_infos: HashMap<(u32, u32), GuestPtr>,
    signames: GuestPtr,
}

fn divmodsi4(m: &mut Machine) {
    let (a, b, rem): (i32, i32, GuestPtr) = m.args();
    if b == 0 {
        m.crash("___divmodsi4: integer division by zero");
    }
    let q = a.wrapping_div(b);
    m.mem_mut().write_u32(rem, a.wrapping_rem(b) as u32);
    m.ret_i32(q);
}

fn udivmodsi4(m: &mut Machine) {
    let (a, b, rem): (u32, u32, GuestPtr) = m.args();
    if b == 0 {
        m.crash("___udivmodsi4: integer division by zero");
    }
    m.mem_mut().write_u32(rem, a % b);
    m.ret_u32(a / b);
}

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

fn atexit(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    m.fw.libc.atexit.push((f, 0));
    m.ret_i32(0);
}

const USR_LIBS: &[&str] = &[
    "libSystem.dylib", "libSystem.B.dylib", "libc.dylib", "libm.dylib", "libdl.dylib", "libpthread.dylib", "libinfo.dylib", "libobjc.dylib", "libobjc.A.dylib", "libz.dylib", "libz.1.dylib",
    "libz.1.2.5.dylib", "libsqlite3.dylib", "libsqlite3.0.dylib", "libxml2.dylib", "libxml2.2.dylib", "libstdc++.dylib", "libstdc++.6.dylib", "libc++.dylib", "libc++.1.dylib", "libc++abi.dylib",
    "libiconv.dylib", "libiconv.2.dylib", "libbz2.dylib", "libbz2.1.0.dylib", "libresolv.dylib", "libresolv.9.dylib", "libicucore.dylib", "libicucore.A.dylib",
];

pub const SYSTEM_FRAMEWORKS: &[&str] = &[
    "Accounts", "AddressBook", "AddressBookUI", "AdSupport", "AssetsLibrary", "AudioToolbox", "AudioUnit", "AVFoundation", "CFNetwork", "CoreAudio", "CoreBluetooth", "CoreData", "CoreFoundation", "CoreGraphics",
    "CoreImage", "CoreLocation", "CoreMedia", "CoreMIDI", "CoreMotion", "CoreTelephony", "CoreText", "CoreVideo", "EventKit", "EventKitUI", "ExternalAccessory", "Foundation", "GameKit", "GLKit",
    "iAd", "ImageIO", "MapKit", "MediaPlayer", "MessageUI", "MobileCoreServices", "NewsstandKit", "OpenAL", "OpenGLES", "QuartzCore", "QuickLook", "Security", "StoreKit", "SystemConfiguration",
    "Twitter", "UIKit",
];

fn dlopen(m: &mut Machine) {
    let (path, _mode): (GuestPtr, i32) = m.args();
    if path == 0 {
        m.ret_u32(u32::MAX - 1);
        return;
    }
    let p = m.mem().cstr(path);
    let p = if p.contains('/') { p } else { format!("/usr/lib/{p}") };
    let file = p.rsplit('/').next().unwrap_or("").to_string();
    let linked = m.dyld.image.dylibs.iter().any(|d| d.name == p);
    let known = linked
        || (p.starts_with("/usr/lib/") && USR_LIBS.contains(&file.as_str()))
        || (p.starts_with("/System/Library/Frameworks/") && SYSTEM_FRAMEWORKS.contains(&file.as_str()));
    if !known {
        m.fw.libc.extra3.dl_error = Some(format!("dlopen({p}, 1): image not found"));
        m.ret_u32(0);
        return;
    }
    if let Some(h) = m.fw.libc.extra3.dl_handles.get(&p) {
        let h = *h;
        m.ret_u32(h);
        return;
    }
    let h = m.alloc_static(4);
    m.fw.libc.extra3.dl_handles.insert(p, h);
    m.ret_u32(h);
}

fn dlerror(m: &mut Machine) {
    let Some(e) = m.fw.libc.extra3.dl_error.take() else {
        m.ret_u32(0);
        return;
    };
    if m.fw.libc.extra3.dl_error_buf == 0 {
        m.fw.libc.extra3.dl_error_buf = m.alloc_static(512);
    }
    let b = m.fw.libc.extra3.dl_error_buf;
    let bytes = e.as_bytes();
    let n = bytes.len().min(511);
    m.mem_mut().write_bytes(b, &bytes[..n]);
    m.mem_mut().write_u8(b + n as u32, 0);
    m.ret_u32(b);
}

fn dlclose(m: &mut Machine) {
    let (_h,): (GuestPtr,) = m.args();
    m.ret_i32(0);
}

const RAND48_A: u64 = 0x5DEECE66D;

fn rand48_next(m: &mut Machine) -> u64 {
    if !m.fw.libc.extra3.rand48_seeded {
        m.fw.libc.extra3.rand48 = 0x1234ABCD330E;
        m.fw.libc.extra3.rand48_seeded = true;
    }
    let x = (m.fw.libc.extra3.rand48.wrapping_mul(RAND48_A).wrapping_add(0xB)) & 0xFFFF_FFFF_FFFF;
    m.fw.libc.extra3.rand48 = x;
    x
}

fn drand48(m: &mut Machine) {
    let x = rand48_next(m);
    m.ret_f64(x as f64 / (1u64 << 48) as f64);
}

fn lrand48(m: &mut Machine) {
    let x = rand48_next(m);
    m.ret_u32((x >> 17) as u32 & 0x7fff_ffff);
}

fn srand48(m: &mut Machine) {
    let (seed,): (i32,) = m.args();
    m.fw.libc.extra3.rand48 = ((seed as u32 as u64) << 16) | 0x330E;
    m.fw.libc.extra3.rand48_seeded = true;
}

fn exp2f(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_f32(x.exp2());
}

fn fnmatch_impl(p: &[u8], s: &[u8], flags: i32, start: bool) -> bool {
    let noescape = flags & 1 != 0;
    let pathname = flags & 2 != 0;
    let period = flags & 4 != 0;
    if p.is_empty() {
        return s.is_empty();
    }
    let leading_period = period && start && s.first() == Some(&b'.');
    match p[0] {
        b'*' => {
            if leading_period {
                return false;
            }
            let rest = &p[1..];
            for i in 0..=s.len() {
                if i > 0 && pathname && s[i - 1] == b'/' {
                    break;
                }
                if fnmatch_impl(rest, &s[i..], flags, false) {
                    return true;
                }
            }
            false
        }
        b'?' => {
            !s.is_empty() && !(pathname && s[0] == b'/') && !leading_period && fnmatch_impl(&p[1..], &s[1..], flags, pathname && s[0] == b'/')
        }
        b'[' => {
            if s.is_empty() || (pathname && s[0] == b'/') || leading_period {
                return false;
            }
            let mut i = 1;
            let negate = p.get(1) == Some(&b'!') || p.get(1) == Some(&b'^');
            if negate {
                i += 1;
            }
            let mut matched = false;
            let mut first = true;
            while i < p.len() && (p[i] != b']' || first) {
                first = false;
                let lo = p[i];
                if i + 2 < p.len() && p[i + 1] == b'-' && p[i + 2] != b']' {
                    if s[0] >= lo && s[0] <= p[i + 2] {
                        matched = true;
                    }
                    i += 3;
                } else {
                    if s[0] == lo {
                        matched = true;
                    }
                    i += 1;
                }
            }
            if i >= p.len() {
                return s[0] == b'[' && fnmatch_impl(&p[1..], &s[1..], flags, false);
            }
            matched != negate && fnmatch_impl(&p[i + 1..], &s[1..], flags, false)
        }
        b'\\' if !noescape && p.len() > 1 => !s.is_empty() && s[0] == p[1] && fnmatch_impl(&p[2..], &s[1..], flags, false),
        c => !s.is_empty() && s[0] == c && fnmatch_impl(&p[1..], &s[1..], flags, pathname && c == b'/'),
    }
}

fn fnmatch(m: &mut Machine) {
    let (pat, s, flags): (GuestPtr, GuestPtr, i32) = m.args();
    let p = m.mem().cstr_bytes(pat).to_vec();
    let t = m.mem().cstr_bytes(s).to_vec();
    m.ret_i32(if fnmatch_impl(&p, &t, flags, true) { 0 } else { 1 });
}

fn read_wide(m: &Machine, p: GuestPtr, max: Option<usize>) -> Vec<u32> {
    let mut v = Vec::new();
    let mut q = p;
    loop {
        if max.is_some_and(|n| v.len() >= n) {
            break;
        }
        let c = m.mem().read_u32(q);
        if c == 0 {
            break;
        }
        v.push(c);
        q += 4;
    }
    v
}

fn wide_to_string(v: &[u32]) -> String {
    v.iter().map(|c| char::from_u32(*c).unwrap_or('\u{fffd}')).collect()
}

fn fputws(m: &mut Machine) {
    let (ws, f): (GuestPtr, GuestPtr) = m.args();
    let s = wide_to_string(&read_wide(m, ws, None));
    super::stdio::write_to_file(m, f, s.as_bytes());
    m.ret_i32(0);
}

fn getppid(m: &mut Machine) {
    m.ret_i32(1);
}

fn host_page_size(m: &mut Machine) {
    let (_host, out): (u32, GuestPtr) = m.args();
    m.mem_mut().write_u32(out, 4096);
    m.ret_i32(0);
}

fn inet_ntop(m: &mut Machine) {
    let (af, src, dst, size): (i32, GuestPtr, GuestPtr, u32) = m.args();
    let text = match af {
        2 => {
            let b = m.mem().bytes(src, 4).to_vec();
            format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
        }
        30 => {
            let mut b = [0u8; 16];
            b.copy_from_slice(m.mem().bytes(src, 16));
            std::net::Ipv6Addr::from(b).to_string()
        }
        _ => {
            set_errno(m, 47);
            m.ret_u32(0);
            return;
        }
    };
    if text.len() as u32 + 1 > size {
        set_errno(m, 28);
        m.ret_u32(0);
        return;
    }
    m.mem_mut().write_bytes(dst, text.as_bytes());
    m.mem_mut().write_u8(dst + text.len() as u32, 0);
    m.ret_u32(dst);
}

fn in6addr_any(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(16);
    m.mem_mut().fill(p, 0, 16);
    p
}

fn in6addr_loopback(m: &mut Machine) -> GuestPtr {
    let p = in6addr_any(m);
    m.mem_mut().write_u8(p + 15, 1);
    p
}

fn inet_ntoa(m: &mut Machine) {
    let (a,): (u32,) = m.args();
    if m.fw.libc.extra3.inet_buf == 0 {
        m.fw.libc.extra3.inet_buf = m.alloc_static(16);
    }
    let b = a.to_le_bytes();
    let s = format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]);
    let p = m.fw.libc.extra3.inet_buf;
    m.mem_mut().write_bytes(p, s.as_bytes());
    m.mem_mut().write_u8(p + s.len() as u32, 0);
    m.ret_u32(p);
}

fn mach_error_string(m: &mut Machine) {
    let (code,): (i32,) = m.args();
    let s = match code {
        0 => "(os/kern) successful",
        1 => "(os/kern) invalid address",
        2 => "(os/kern) protection failure",
        3 => "(os/kern) no space available",
        4 => "(os/kern) invalid argument",
        5 => "(os/kern) failure",
        14 => "(os/kern) object terminated",
        15 => "(os/kern) invalid name",
        16 => "(os/kern) invalid task",
        17 => "(os/kern) invalid right",
        46 => "(os/kern) not supported",
        49 => "(os/kern) operation timed out",
        _ => "unknown error code",
    };
    let p = m.alloc_static_cstr(s);
    m.ret_u32(p);
}

fn mbstowcs(m: &mut Machine) {
    let (dst, src, n): (GuestPtr, GuestPtr, u32) = m.args();
    let s = String::from_utf8_lossy(m.mem().cstr_bytes(src)).into_owned();
    let chars: Vec<char> = s.chars().collect();
    if dst == 0 {
        m.ret_u32(chars.len() as u32);
        return;
    }
    let k = chars.len().min(n as usize);
    for (i, c) in chars.iter().take(k).enumerate() {
        m.mem_mut().write_u32(dst + i as u32 * 4, *c as u32);
    }
    if k < n as usize {
        m.mem_mut().write_u32(dst + k as u32 * 4, 0);
    }
    m.ret_u32(k as u32);
}

fn wcstombs(m: &mut Machine) {
    let (dst, src, n): (GuestPtr, GuestPtr, u32) = m.args();
    let s = wide_to_string(&read_wide(m, src, None));
    let b = s.as_bytes();
    if dst == 0 {
        m.ret_u32(b.len() as u32);
        return;
    }
    let mut k = b.len().min(n as usize);
    while k > 0 && k < b.len() && (b[k] & 0xC0) == 0x80 {
        k -= 1;
    }
    m.mem_mut().write_bytes(dst, &b[..k]);
    if k < n as usize {
        m.mem_mut().write_u8(dst + k as u32, 0);
    }
    m.ret_u32(k as u32);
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

fn attr_set_inherit(m: &mut Machine) {
    let (a, v): (GuestPtr, i32) = m.args();
    if v != 1 && v != 2 {
        m.ret_i32(EINVAL);
        return;
    }
    m.fw.libc.extra3.inherit_sched.insert(a, v);
    m.ret_i32(0);
}

fn attr_get_inherit(m: &mut Machine) {
    let (a, out): (GuestPtr, GuestPtr) = m.args();
    let v = m.fw.libc.extra3.inherit_sched.get(&a).copied().unwrap_or(1);
    m.mem_mut().write_u32(out, v as u32);
    m.ret_i32(0);
}

fn pthread_from_mach_thread(m: &mut Machine) {
    let (port,): (u32,) = m.args();
    let tid = m.fw.libc.sync.thread_ports.iter().find(|(_, p)| **p == port).map(|(t, _)| *t);
    let r = match tid {
        Some(t) => super::pthread::handle_for(m, t),
        None => 0,
    };
    m.ret_u32(r);
}

fn pthread_setname(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let tid = thread::current_id(m);
    m.fw.libc.extra3.thread_names.insert(tid, n);
    m.ret_i32(0);
}

fn pthread_getname(m: &mut Machine) {
    let (h, buf, len): (GuestPtr, GuestPtr, u32) = m.args();
    let tid = m.fw.libc.pthread.by_handle.get(&h).copied().unwrap_or(0);
    let n = m.fw.libc.extra3.thread_names.get(&tid).cloned().unwrap_or_default();
    if len == 0 {
        m.ret_i32(EINVAL);
        return;
    }
    let b = n.as_bytes();
    let k = b.len().min(len as usize - 1);
    m.mem_mut().write_bytes(buf, &b[..k]);
    m.mem_mut().write_u8(buf + k as u32, 0);
    m.ret_i32(0);
}

fn pthread_setschedparam(m: &mut Machine) {
    let (h, policy, param): (GuestPtr, i32, GuestPtr) = m.args();
    if !(1..=4).contains(&policy) || param == 0 {
        m.ret_i32(EINVAL);
        return;
    }
    let prio = m.mem().read_i32(param);
    m.fw.libc.extra3.sched_params.insert(h, (policy, prio));
    m.ret_i32(0);
}

fn pthread_getschedparam(m: &mut Machine) {
    let (h, policy, param): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let (p, prio) = m.fw.libc.extra3.sched_params.get(&h).copied().unwrap_or((1, 31));
    if policy != 0 {
        m.mem_mut().write_u32(policy, p as u32);
    }
    if param != 0 {
        m.mem_mut().write_u32(param, prio as u32);
    }
    m.ret_i32(0);
}

fn raise(m: &mut Machine) {
    let (sig,): (i32,) = m.args();
    if !(1..32).contains(&sig) {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    let handler = super::extra2::signal_handler(m, sig);
    match handler {
        Some((h, siginfo)) if h > 1 => {
            if siginfo {
                m.call_guest(h, &[sig as u32, 0, 0]);
            } else {
                m.call_guest(h, &[sig as u32]);
            }
            m.ret_i32(0);
        }
        Some((1, _)) => m.ret_i32(0),
        _ => {
            if matches!(sig, 16 | 18 | 20 | 23 | 28 | 29) {
                m.ret_i32(0);
            } else {
                m.crash(&format!("raise({sig}): the process was terminated by signal {sig}"));
            }
        }
    }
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

fn sigaltstack(m: &mut Machine) {
    let (ss, old): (GuestPtr, GuestPtr) = m.args();
    if old != 0 {
        let v = m.fw.libc.extra3.alt_stack;
        for (i, w) in v.iter().enumerate() {
            m.mem_mut().write_u32(old + i as u32 * 4, *w);
        }
    }
    if ss != 0 {
        let v = [m.mem().read_u32(ss), m.mem().read_u32(ss + 4), m.mem().read_u32(ss + 8)];
        m.fw.libc.extra3.alt_stack = v;
    }
    m.ret_i32(0);
}

fn change_sig_mask(m: &mut Machine, how: i32, set: GuestPtr, old: GuestPtr) -> bool {
    let cur = m.fw.libc.extra3.sig_mask;
    if set != 0 && !(1..=3).contains(&how) {
        return false;
    }
    if old != 0 {
        m.mem_mut().write_u32(old, cur);
    }
    if set != 0 {
        let s = m.mem().read_u32(set);
        let next = match how {
            1 => cur | s,
            2 => cur & !s,
            _ => s,
        };
        set_sig_mask(m, next);
    }
    true
}

fn sigprocmask(m: &mut Machine) {
    let (how, set, old): (i32, GuestPtr, GuestPtr) = m.args();
    if change_sig_mask(m, how, set, old) {
        m.ret_i32(0);
    } else {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
    }
}

fn pthread_sigmask(m: &mut Machine) {
    let (how, set, old): (i32, GuestPtr, GuestPtr) = m.args();
    let r = if change_sig_mask(m, how, set, old) { 0 } else { EINVAL };
    m.ret_i32(r);
}

fn task_info(m: &mut Machine) {
    let (_task, flavor, info, count): (u32, u32, GuestPtr, GuestPtr) = m.args();
    let resident = (m.heap.used_bytes() as u64).max(8 << 20);
    let virt = 256u64 << 20;
    let cpu = m.now_seconds();
    let (secs, usecs) = (cpu.floor() as u32, ((cpu - cpu.floor()) * 1e6) as u32);
    let words: Vec<u32> = match flavor {
        4 => vec![0, virt as u32, resident as u32, secs, usecs, 0, 0, 1],
        18 => vec![0, virt as u32, (virt >> 32) as u32, resident as u32, (resident >> 32) as u32, secs, usecs, 0, 0, 1],
        20 => vec![virt as u32, (virt >> 32) as u32, resident as u32, (resident >> 32) as u32, resident as u32, (resident >> 32) as u32, secs, usecs, 0, 0, 1, 0],
        17 => {
            let p = super::system::all_image_infos(m);
            vec![p, 0, super::system::ALL_IMAGE_INFOS_SIZE, 0, 0]
        }
        _ => m.crash(&format!("task_info flavor {flavor} is not implemented yet")),
    };
    let avail = m.mem().read_u32(count) as usize;
    if avail < words.len() {
        m.ret_i32(4);
        return;
    }
    for (i, w) in words.iter().enumerate() {
        m.mem_mut().write_u32(info + i as u32 * 4, *w);
    }
    m.mem_mut().write_u32(count, words.len() as u32);
    m.ret_i32(0);
}

fn tmpfile(m: &mut Machine) {
    let home = m.fs.guest_home().to_string();
    let n = (m.now_seconds() * 1e6) as u64;
    let path = format!("{home}/tmp/tmpfile.{n}");
    let r = super::stdio::open_temp_file(m, &path);
    m.ret_u32(r);
}

fn uuid_generate(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    let mut b = [0u8; 16];
    for v in b.iter_mut() {
        *v = rand48_next(m) as u8 ^ ((m.now_seconds() * 1e9) as u64 >> 3) as u8;
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    m.mem_mut().write_bytes(out, &b);
}

fn uuid_unparse_lower(m: &mut Machine) {
    let (uu, out): (GuestPtr, GuestPtr) = m.args();
    let b = m.mem().bytes(uu, 16).to_vec();
    let s = format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    );
    m.mem_mut().write_bytes(out, s.as_bytes());
    m.mem_mut().write_u8(out + 36, 0);
}

fn vswprintf(m: &mut Machine) {
    let (out, n, fmt, va): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let f = wide_to_string(&read_wide(m, fmt, None));
    let mut va = VaList::from_pointer(va);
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

fn wcsncmp(m: &mut Machine) {
    let (a, b, n): (GuestPtr, GuestPtr, u32) = m.args();
    for i in 0..n {
        let x = m.mem().read_u32(a + i * 4) as i32;
        let y = m.mem().read_u32(b + i * 4) as i32;
        if x != y {
            m.ret_i32(if x < y { -1 } else { 1 });
            return;
        }
        if x == 0 {
            break;
        }
    }
    m.ret_i32(0);
}

fn wcsncpy(m: &mut Machine) {
    let (dst, src, n): (GuestPtr, GuestPtr, u32) = m.args();
    let mut ended = false;
    for i in 0..n {
        let c = if ended { 0 } else { m.mem().read_u32(src + i * 4) };
        if c == 0 {
            ended = true;
        }
        m.mem_mut().write_u32(dst + i * 4, c);
    }
    m.ret_u32(dst);
}

fn wmemcmp(m: &mut Machine) {
    let (a, b, n): (GuestPtr, GuestPtr, u32) = m.args();
    for i in 0..n {
        let x = m.mem().read_u32(a + i * 4) as i32;
        let y = m.mem().read_u32(b + i * 4) as i32;
        if x != y {
            m.ret_i32(if x < y { -1 } else { 1 });
            return;
        }
    }
    m.ret_i32(0);
}

fn wmemcpy(m: &mut Machine) {
    let (dst, src, n): (GuestPtr, GuestPtr, u32) = m.args();
    m.mem_mut().copy_within(src, dst, n * 4);
    m.ret_u32(dst);
}

fn wmemset(m: &mut Machine) {
    let (dst, c, n): (GuestPtr, u32, u32) = m.args();
    for i in 0..n {
        m.mem_mut().write_u32(dst + i * 4, c);
    }
    m.ret_u32(dst);
}

fn wmemchr(m: &mut Machine) {
    let (p, c, n): (GuestPtr, u32, u32) = m.args();
    let r = (0..n).map(|i| p + i * 4).find(|&a| m.mem().read_u32(a) == c).unwrap_or(0);
    m.ret_u32(r);
}

fn wide_number_prefix(m: &Machine, p: GuestPtr) -> (String, u32) {
    let v = read_wide(m, p, Some(256));
    let s = wide_to_string(&v);
    let lead = s.chars().take_while(|c| c.is_whitespace()).count();
    (s, lead as u32)
}

fn wcstof(m: &mut Machine) {
    let (p, end): (GuestPtr, GuestPtr) = m.args();
    let (s, lead) = wide_number_prefix(m, p);
    let rest: String = s.chars().skip(lead as usize).collect();
    let (v, n) = super::parse_float_prefix(rest.as_bytes());
    if end != 0 {
        let used = if n == 0 { 0 } else { lead + rest[..n].chars().count() as u32 };
        m.mem_mut().write_u32(end, p + used * 4);
    }
    m.ret_f32(v as f32);
}

fn wcstol(m: &mut Machine) {
    let (p, end, base): (GuestPtr, GuestPtr, i32) = m.args();
    let (s, lead) = wide_number_prefix(m, p);
    let chars: Vec<char> = s.chars().skip(lead as usize).collect();
    let mut i = 0;
    let neg = chars.first() == Some(&'-');
    if chars.first().is_some_and(|c| *c == '-' || *c == '+') {
        i += 1;
    }
    let mut radix = base as u32;
    if (radix == 0 || radix == 16) && chars.get(i) == Some(&'0') && matches!(chars.get(i + 1), Some('x') | Some('X')) && chars.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit()) {
        i += 2;
        radix = 16;
    } else if radix == 0 {
        radix = if chars.get(i) == Some(&'0') { 8 } else { 10 };
    }
    let start = i;
    let mut v: i64 = 0;
    while let Some(d) = chars.get(i).and_then(|c| c.to_digit(radix)) {
        v = v.saturating_mul(radix as i64).saturating_add(d as i64);
        i += 1;
    }
    if end != 0 {
        let used = if i == start { 0 } else { lead + i as u32 };
        m.mem_mut().write_u32(end, p + used * 4);
    }
    let v = if neg { -v } else { v };
    m.ret_i32(v.clamp(i32::MIN as i64, i32::MAX as i64) as i32);
}

fn ndr_record(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(8);
    m.mem_mut().write_bytes(p, &[0, 0, 0, 0, 1, 0, 0, 0]);
    p
}

const SIGNAMES: [&str; 32] = [
    "", "hup", "int", "quit", "ill", "trap", "abrt", "emt", "fpe", "kill", "bus", "segv", "sys", "pipe", "alrm", "term", "urg", "stop", "tstp", "cont", "chld", "ttin", "ttou", "io", "xcpu", "xfsz", "vtalrm", "prof", "winch", "info", "usr1", "usr2",
];

fn sys_signame(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.extra3.signames == 0 {
        let arr = m.alloc_static(32 * 4);
        for (i, n) in SIGNAMES.iter().enumerate() {
            let s = m.alloc_static_cstr(n);
            m.mem_mut().write_u32(arr + i as u32 * 4, s);
        }
        m.fw.libc.extra3.signames = arr;
    }
    m.fw.libc.extra3.signames
}

fn arch_info_from_cputype(m: &mut Machine) {
    let (ty, sub): (u32, u32) = m.args();
    let (name, desc, sub) = match (ty, sub) {
        (12, 9) => ("armv7", "arm v7", 9),
        (12, 11) => ("armv7s", "arm v7s", 11),
        (12, 6) => ("armv6", "arm v6", 6),
        (12, _) => ("arm", "ARM", 0),
        _ => {
            m.ret_u32(0);
            return;
        }
    };
    if let Some(p) = m.fw.libc.extra3.arch_infos.get(&(ty, sub)) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    let n = m.alloc_static_cstr(name);
    let d = m.alloc_static_cstr(desc);
    let p = m.alloc_static(20);
    for (i, w) in [n, 12, sub, 1, d].iter().enumerate() {
        m.mem_mut().write_u32(p + i as u32 * 4, *w);
    }
    m.fw.libc.extra3.arch_infos.insert((ty, sub), p);
    m.ret_u32(p);
}

fn version_of_link_time_library(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let r = m
        .dyld
        .image
        .dylibs
        .iter()
        .find(|d| {
            let base = d.name.rsplit('/').next().unwrap_or("");
            base == n || base.trim_end_matches(".dylib") == n || base.strip_prefix("lib").is_some_and(|b| b.trim_end_matches(".dylib").split('.').next() == Some(n.as_str()))
        })
        .map(|d| d.current_version as i32)
        .unwrap_or(-1);
    m.ret_i32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("___divmodsi4", divmodsi4),
    ("___udivmodsi4", udivmodsi4),
    ("_aio_read", aio_read),
    ("_aio_error", aio_error),
    ("_aio_return", aio_return),
    ("_atexit", atexit),
    ("_dlopen", dlopen),
    ("_dlerror", dlerror),
    ("_dlclose", dlclose),
    ("_drand48", drand48),
    ("_lrand48", lrand48),
    ("_srand48", srand48),
    ("_exp2f", exp2f),
    ("_fnmatch", fnmatch),
    ("_fputws", fputws),
    ("_getppid", getppid),
    ("_host_page_size", host_page_size),
    ("_inet_ntoa", inet_ntoa),
    ("_inet_ntop", inet_ntop),
    ("_mach_error_string", mach_error_string),
    ("_mbstowcs", mbstowcs),
    ("_wcstombs", wcstombs),
    ("_mprotect", mprotect),
    ("_pthread_attr_setinheritsched", attr_set_inherit),
    ("_pthread_attr_getinheritsched", attr_get_inherit),
    ("_pthread_from_mach_thread_np", pthread_from_mach_thread),
    ("_pthread_setname_np", pthread_setname),
    ("_pthread_getname_np", pthread_getname),
    ("_pthread_setschedparam", pthread_setschedparam),
    ("_pthread_getschedparam", pthread_getschedparam),
    ("_raise", raise),
    ("_readlink", readlink),
    ("_sigaltstack", sigaltstack),
    ("_sigprocmask", sigprocmask),
    ("_pthread_sigmask", pthread_sigmask),
    ("_task_info", task_info),
    ("_tmpfile", tmpfile),
    ("_uuid_generate", uuid_generate),
    ("_uuid_generate_random", uuid_generate),
    ("_uuid_unparse_lower", uuid_unparse_lower),
    ("_vswprintf", vswprintf),
    ("_wcsncmp", wcsncmp),
    ("_wcsncpy", wcsncpy),
    ("_wmemcmp", wmemcmp),
    ("_wmemcpy", wmemcpy),
    ("_wmemmove", wmemcpy),
    ("_wmemset", wmemset),
    ("_wmemchr", wmemchr),
    ("_wcstof", wcstof),
    ("_wcstol", wcstol),
    ("_NXGetArchInfoFromCpuType", arch_info_from_cputype),
    ("_NSVersionOfLinkTimeLibrary", version_of_link_time_library),
];

pub const DATA: &[(&str, DataFn)] = &[("_NDR_record", ndr_record), ("_sys_signame", sys_signame), ("_in6addr_any", in6addr_any), ("_in6addr_loopback", in6addr_loopback)];

const SIGBUS: i32 = 10;
const SIGSEGV: i32 = 11;
const SIGINFO_SIZE: u32 = 64;
const UCONTEXT_SIZE: u32 = 32;
const MCONTEXT_SIZE: u32 = 340;
const MC_SS: u32 = 12;
const MC_FS: u32 = 80;
const FAULT_STREAK_LIMIT: u32 = 64;

const SA_RESETHAND: u32 = 0x4;
const SA_NODEFER: u32 = 0x10;
const UNBLOCKABLE: u32 = (1 << 8) | (1 << 16);

pub fn sig_mask(m: &Machine) -> u32 {
    m.fw.libc.extra3.sig_mask
}

pub fn set_sig_mask(m: &mut Machine, mask: u32) {
    m.fw.libc.extra3.sig_mask = mask & !UNBLOCKABLE;
}

pub fn deliver_fault(m: &mut Machine) -> bool {
    let Some((write, addr)) = m.cpu.take_fault() else { return false };
    let found = [SIGSEGV, SIGBUS].iter().find_map(|s| {
        let [h, mask, flags] = super::extra2::signal_action(m, *s);
        (h > 1 && flags & 0x40 != 0).then_some((*s, h, mask, flags))
    });
    let Some((sig, handler, mask, flags)) = found else { return false };
    let pc = m.cpu.pc();
    let streak = &mut m.fw.libc.extra2.fault_streak;
    if streak.0 == pc {
        streak.1 += 1;
        if streak.1 > FAULT_STREAK_LIMIT {
            return false;
        }
    } else {
        *streak = (pc, 1);
    }
    push_signal_frame(m, sig, handler, mask, flags, if sig == SIGSEGV { 1 } else { 2 }, Some((write, addr as u32)));
    true
}

pub fn push_signal_frame(m: &mut Machine, sig: i32, handler: GuestPtr, act_mask: u32, flags: u32, code: u32, fault: Option<(bool, u32)>) {
    let st = m.cpu.save();
    let total = SIGINFO_SIZE + UCONTEXT_SIZE + MCONTEXT_SIZE;
    let frame = (st.regs[13].wrapping_sub(512 + total)) & !15;
    let info = frame;
    let uctx = info + SIGINFO_SIZE;
    let mctx = uctx + UCONTEXT_SIZE;
    let old_mask = sig_mask(m);
    let mem = m.mem_mut();
    mem.fill(frame, 0, total);
    mem.write_u32(info, sig as u32);
    mem.write_u32(info + 8, code);
    mem.write_u32(uctx + 4, old_mask);
    mem.write_u32(uctx + 24, MCONTEXT_SIZE);
    mem.write_u32(uctx + 28, mctx);
    if let Some((write, addr)) = fault {
        mem.write_u32(info + 24, addr);
        mem.write_u32(mctx + 4, if write { 0x800 } else { 0 });
        mem.write_u32(mctx + 8, addr);
    }
    for (i, r) in st.regs.iter().enumerate() {
        mem.write_u32(mctx + MC_SS + i as u32 * 4, *r);
    }
    mem.write_u32(mctx + MC_SS + 64, st.cpsr);
    for (i, d) in st.d.iter().enumerate() {
        mem.write_u64(mctx + MC_FS + i as u32 * 8, *d);
    }
    mem.write_u32(mctx + MC_FS + 256, st.fpscr);
    if m.fw.libc.extra2.sigreturn == 0 {
        m.fw.libc.extra2.sigreturn = crate::dyld::host_fn_trampoline(m, "_sigreturn", sigreturn);
    }
    let tid = crate::thread::current_id(m);
    let sp = st.regs[13];
    m.fw.libc.extra2.signal_frames.retain(|&(t, f)| t != tid || f > sp);
    m.fw.libc.extra2.signal_frames.push((tid, mctx));
    let deferred = if flags & SA_NODEFER != 0 { 0 } else { super::signals::bit(sig) };
    set_sig_mask(m, old_mask | act_mask | deferred);
    if flags & SA_RESETHAND != 0 {
        super::extra2::reset_handler(m, sig);
    }
    let ret = m.fw.libc.extra2.sigreturn;
    m.cpu.set_reg(0, sig as u32);
    m.cpu.set_reg(1, info);
    m.cpu.set_reg(2, uctx);
    m.cpu.set_reg(13, frame);
    m.cpu.set_reg(14, ret);
    m.cpu.set_pc_with_thumb(handler);
}

fn sigreturn(m: &mut Machine) {
    let tid = crate::thread::current_id(m);
    let Some(i) = m.fw.libc.extra2.signal_frames.iter().rposition(|(t, _)| *t == tid) else {
        m.crash("a signal handler returned without a pending signal frame");
    };
    let (_, mctx) = m.fw.libc.extra2.signal_frames.remove(i);
    let mem = m.mem();
    let mask = mem.read_u32(mctx - UCONTEXT_SIZE + 4);
    let mut s = m.cpu.save();
    for i in 0..16 {
        s.regs[i] = mem.read_u32(mctx + MC_SS + i as u32 * 4);
    }
    s.cpsr = mem.read_u32(mctx + MC_SS + 64);
    for i in 0..32 {
        s.d[i] = mem.read_u64(mctx + MC_FS + i as u32 * 8);
    }
    s.fpscr = mem.read_u32(mctx + MC_FS + 256);
    if s.regs[15] & 1 != 0 {
        s.cpsr |= 0x20;
        s.regs[15] &= !1;
    }
    m.cpu.restore(&s);
    set_sig_mask(m, mask);
}
