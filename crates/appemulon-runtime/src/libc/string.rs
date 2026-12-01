use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

fn memcpy(m: &mut Machine) {
    let (dst, src, n): (GuestPtr, GuestPtr, u32) = m.args();
    m.mem_mut().copy_within(src, dst, n);
    m.ret_u32(dst);
}

fn memcpy_chk(m: &mut Machine) {
    let (dst, src, n, dstlen): (GuestPtr, GuestPtr, u32, u32) = m.args();
    if n > dstlen {
        m.crash("__memcpy_chk: buffer overflow");
    }
    m.mem_mut().copy_within(src, dst, n);
    m.ret_u32(dst);
}

fn memset(m: &mut Machine) {
    let (dst, c, n): (GuestPtr, i32, u32) = m.args();
    m.mem_mut().fill(dst, c as u8, n);
    m.ret_u32(dst);
}

fn memset_chk(m: &mut Machine) {
    let (dst, c, n, dstlen): (GuestPtr, i32, u32, u32) = m.args();
    if n > dstlen {
        m.crash("__memset_chk: buffer overflow");
    }
    m.mem_mut().fill(dst, c as u8, n);
    m.ret_u32(dst);
}

fn bzero(m: &mut Machine) {
    let (dst, n): (GuestPtr, u32) = m.args();
    m.mem_mut().fill(dst, 0, n);
}

fn memcmp(m: &mut Machine) {
    let (a, b, n): (GuestPtr, GuestPtr, u32) = m.args();
    let r = {
        let x = m.mem().bytes(a, n);
        let y = m.mem().bytes(b, n);
        x.iter()
            .zip(y.iter())
            .find(|(p, q)| p != q)
            .map(|(p, q)| *p as i32 - *q as i32)
            .unwrap_or(0)
    };
    m.ret_i32(r);
}

fn memchr(m: &mut Machine) {
    let (s, c, n): (GuestPtr, i32, u32) = m.args();
    let r = m
        .mem()
        .bytes(s, n)
        .iter()
        .position(|&b| b == c as u8)
        .map(|i| s + i as u32)
        .unwrap_or(0);
    m.ret_u32(r);
}

fn memccpy(m: &mut Machine) {
    let (dst, src, c, n): (GuestPtr, GuestPtr, i32, u32) = m.args();
    let bytes = m.mem().bytes(src, n).to_vec();
    let (len, r) = match bytes.iter().position(|&b| b == c as u8) {
        Some(i) => (i + 1, dst + i as u32 + 1),
        None => (bytes.len(), 0),
    };
    m.mem_mut().write_bytes(dst, &bytes[..len]);
    m.ret_u32(r);
}

fn strlen(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let n = m.mem().cstr_len(s);
    m.ret_u32(n);
}

fn strnlen(m: &mut Machine) {
    let (s, max): (GuestPtr, u32) = m.args();
    let mut n = 0;
    while n < max && m.mem().read_u8(s + n) != 0 {
        n += 1;
    }
    m.ret_u32(n);
}

fn cmp_bytes(a: &[u8], b: &[u8]) -> i32 {
    for (x, y) in a.iter().zip(b.iter()) {
        if x != y {
            return *x as i32 - *y as i32;
        }
    }
    a.len() as i32 - b.len() as i32
}

fn strcmp(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    let r = cmp_bytes(m.mem().cstr_bytes(a), m.mem().cstr_bytes(b));
    m.ret_i32(r.signum());
}

fn bounded(m: &Machine, s: GuestPtr, n: u32) -> Vec<u8> {
    let mut v = Vec::new();
    for i in 0..n {
        let b = m.mem().read_u8(s + i);
        if b == 0 {
            break;
        }
        v.push(b);
    }
    v
}

fn strncmp(m: &mut Machine) {
    let (a, b, n): (GuestPtr, GuestPtr, u32) = m.args();
    let x = bounded(m, a, n);
    let y = bounded(m, b, n);
    m.ret_i32(cmp_bytes(&x, &y).signum());
}

fn lower(v: &[u8]) -> Vec<u8> {
    v.iter().map(|c| c.to_ascii_lowercase()).collect()
}

fn strcasecmp(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    let x = lower(m.mem().cstr_bytes(a));
    let y = lower(m.mem().cstr_bytes(b));
    m.ret_i32(cmp_bytes(&x, &y).signum());
}

fn strncasecmp(m: &mut Machine) {
    let (a, b, n): (GuestPtr, GuestPtr, u32) = m.args();
    let x = lower(&bounded(m, a, n));
    let y = lower(&bounded(m, b, n));
    m.ret_i32(cmp_bytes(&x, &y).signum());
}

fn strcpy(m: &mut Machine) {
    let (dst, src): (GuestPtr, GuestPtr) = m.args();
    let n = m.mem().cstr_len(src);
    m.mem_mut().copy_within(src, dst, n + 1);
    m.ret_u32(dst);
}

fn stpcpy(m: &mut Machine) {
    let (dst, src): (GuestPtr, GuestPtr) = m.args();
    let n = m.mem().cstr_len(src);
    m.mem_mut().copy_within(src, dst, n + 1);
    m.ret_u32(dst + n);
}

fn stpncpy(m: &mut Machine) {
    let (dst, src, n): (GuestPtr, GuestPtr, u32) = m.args();
    let s = bounded(m, src, n);
    let len = s.len() as u32;
    m.mem_mut().write_bytes(dst, &s);
    if len < n {
        m.mem_mut().fill(dst + len, 0, n - len);
    }
    m.ret_u32(dst + len);
}

const SIGNAL_NAMES: [&str; 32] = [
    "Signal 0", "Hangup", "Interrupt", "Quit", "Illegal instruction", "Trace/BPT trap", "Abort trap", "EMT trap",
    "Floating point exception", "Killed", "Bus error", "Segmentation fault", "Bad system call", "Broken pipe", "Alarm clock", "Terminated",
    "Urgent I/O condition", "Suspended (signal)", "Suspended", "Continued", "Child exited", "Stopped (tty input)", "Stopped (tty output)", "I/O possible",
    "Cputime limit exceeded", "Filesize limit exceeded", "Virtual timer expired", "Profiling timer expired", "Window size changes", "Information request", "User defined signal 1", "User defined signal 2",
];

fn strsignal(m: &mut Machine) {
    let (sig,): (i32,) = m.args();
    let text = match SIGNAL_NAMES.get(sig as usize) {
        Some(s) if sig > 0 => s.to_string(),
        _ => format!("Unknown signal: {sig}"),
    };
    let p = m.alloc_static_cstr(&text);
    m.ret_u32(p);
}

fn strncpy(m: &mut Machine) {
    let (dst, src, n): (GuestPtr, GuestPtr, u32) = m.args();
    let s = bounded(m, src, n);
    m.mem_mut().write_bytes(dst, &s);
    let rest = n - s.len() as u32;
    m.mem_mut().fill(dst + s.len() as u32, 0, rest);
    m.ret_u32(dst);
}

fn strlcpy(m: &mut Machine) {
    let (dst, src, size): (GuestPtr, GuestPtr, u32) = m.args();
    let s = m.mem().cstr_bytes(src).to_vec();
    if size > 0 {
        let n = (s.len() as u32).min(size - 1);
        m.mem_mut().write_bytes(dst, &s[..n as usize]);
        m.mem_mut().write_u8(dst + n, 0);
    }
    m.ret_u32(s.len() as u32);
}

fn strcat(m: &mut Machine) {
    let (dst, src): (GuestPtr, GuestPtr) = m.args();
    let dl = m.mem().cstr_len(dst);
    let sl = m.mem().cstr_len(src);
    m.mem_mut().copy_within(src, dst + dl, sl + 1);
    m.ret_u32(dst);
}

fn strcat_chk(m: &mut Machine) {
    let (dst, src, dstlen): (GuestPtr, GuestPtr, u32) = m.args();
    let dl = m.mem().cstr_len(dst);
    let sl = m.mem().cstr_len(src);
    if dl + sl + 1 > dstlen {
        m.crash("__strcat_chk: buffer overflow");
    }
    m.mem_mut().copy_within(src, dst + dl, sl + 1);
    m.ret_u32(dst);
}

fn strncat(m: &mut Machine) {
    let (dst, src, n): (GuestPtr, GuestPtr, u32) = m.args();
    let dl = m.mem().cstr_len(dst);
    let s = bounded(m, src, n);
    m.mem_mut().write_cstr(dst + dl, &s);
    m.ret_u32(dst);
}

fn strlcat(m: &mut Machine) {
    let (dst, src, size): (GuestPtr, GuestPtr, u32) = m.args();
    let dl = bounded(m, dst, size).len() as u32;
    let s = m.mem().cstr_bytes(src).to_vec();
    if dl < size {
        let room = size - dl - 1;
        let n = (s.len() as u32).min(room);
        m.mem_mut().write_bytes(dst + dl, &s[..n as usize]);
        m.mem_mut().write_u8(dst + dl + n, 0);
    }
    m.ret_u32(dl + s.len() as u32);
}

fn strchr(m: &mut Machine) {
    let (s, c): (GuestPtr, i32) = m.args();
    let bytes = m.mem().cstr_bytes(s);
    let c = c as u8;
    let r = if c == 0 {
        s + bytes.len() as u32
    } else {
        bytes
            .iter()
            .position(|&b| b == c)
            .map(|i| s + i as u32)
            .unwrap_or(0)
    };
    m.ret_u32(r);
}

fn strrchr(m: &mut Machine) {
    let (s, c): (GuestPtr, i32) = m.args();
    let bytes = m.mem().cstr_bytes(s);
    let c = c as u8;
    let r = if c == 0 {
        s + bytes.len() as u32
    } else {
        bytes
            .iter()
            .rposition(|&b| b == c)
            .map(|i| s + i as u32)
            .unwrap_or(0)
    };
    m.ret_u32(r);
}

fn strstr(m: &mut Machine) {
    let (hay, needle): (GuestPtr, GuestPtr) = m.args();
    let h = m.mem().cstr_bytes(hay);
    let n = m.mem().cstr_bytes(needle);
    let r = if n.is_empty() {
        hay
    } else {
        h.windows(n.len())
            .position(|w| w == n)
            .map(|i| hay + i as u32)
            .unwrap_or(0)
    };
    m.ret_u32(r);
}

fn strspn_impl(m: &Machine, s: GuestPtr, set: GuestPtr, accept: bool) -> u32 {
    let set = m.mem().cstr_bytes(set);
    m.mem()
        .cstr_bytes(s)
        .iter()
        .position(|b| set.contains(b) != accept)
        .unwrap_or(m.mem().cstr_len(s) as usize) as u32
}

fn strspn(m: &mut Machine) {
    let (s, set): (GuestPtr, GuestPtr) = m.args();
    let r = strspn_impl(m, s, set, true);
    m.ret_u32(r);
}

fn strcspn(m: &mut Machine) {
    let (s, set): (GuestPtr, GuestPtr) = m.args();
    let r = strspn_impl(m, s, set, false);
    m.ret_u32(r);
}

fn strpbrk(m: &mut Machine) {
    let (s, set): (GuestPtr, GuestPtr) = m.args();
    let n = strspn_impl(m, s, set, false);
    let r = if m.mem().read_u8(s + n) == 0 { 0 } else { s + n };
    m.ret_u32(r);
}

fn strtok(m: &mut Machine) {
    let (s, delim): (GuestPtr, GuestPtr) = m.args();
    let mut p = if s != 0 { s } else { m.fw.libc.strtok_save };
    if p == 0 {
        m.ret_u32(0);
        return;
    }
    p += strspn_impl(m, p, delim, true);
    if m.mem().read_u8(p) == 0 {
        m.fw.libc.strtok_save = 0;
        m.ret_u32(0);
        return;
    }
    let end = p + strspn_impl(m, p, delim, false);
    if m.mem().read_u8(end) == 0 {
        m.fw.libc.strtok_save = 0;
    } else {
        m.mem_mut().write_u8(end, 0);
        m.fw.libc.strtok_save = end + 1;
    }
    m.ret_u32(p);
}

fn strdup(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let bytes = m.mem().cstr_bytes(s).to_vec();
    let p = m.heap.alloc(bytes.len() as u32 + 1);
    m.mem_mut().write_cstr(p, &bytes);
    m.ret_u32(p);
}

fn strndup(m: &mut Machine) {
    let (s, n): (GuestPtr, u32) = m.args();
    let bytes = bounded(m, s, n);
    let p = m.heap.alloc(bytes.len() as u32 + 1);
    m.mem_mut().write_cstr(p, &bytes);
    m.ret_u32(p);
}

pub fn strerror_text(e: i32) -> &'static str {
    match e {
        0 => "Undefined error: 0",
        1 => "Operation not permitted",
        2 => "No such file or directory",
        5 => "Input/output error",
        9 => "Bad file descriptor",
        12 => "Cannot allocate memory",
        13 => "Permission denied",
        17 => "File exists",
        20 => "Not a directory",
        21 => "Is a directory",
        22 => "Invalid argument",
        24 => "Too many open files",
        28 => "No space left on device",
        35 => "Resource temporarily unavailable",
        36 => "Operation now in progress",
        38 => "Socket operation on non-socket",
        49 => "Can't assign requested address",
        50 => "Network is down",
        51 => "Network is unreachable",
        54 => "Connection reset by peer",
        57 => "Socket is not connected",
        60 => "Operation timed out",
        61 => "Connection refused",
        65 => "No route to host",
        _ => "Unknown error",
    }
}

fn strerror(m: &mut Machine) {
    let (e,): (i32,) = m.args();
    if m.fw.libc.strerror_buf == 0 {
        m.fw.libc.strerror_buf = m.alloc_static(128);
    }
    let text = if strerror_text(e) == "Unknown error" {
        format!("Unknown error: {e}")
    } else {
        strerror_text(e).to_string()
    };
    let buf = m.fw.libc.strerror_buf;
    m.mem_mut().write_cstr(buf, text.as_bytes());
    m.ret_u32(buf);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_memcpy", memcpy),
    ("_memmove", memcpy),
    ("___memcpy_chk", memcpy_chk),
    ("___memmove_chk", memcpy_chk),
    ("_memset", memset),
    ("___memset_chk", memset_chk),
    ("_bzero", bzero),
    ("_memcmp", memcmp),
    ("_bcmp", memcmp),
    ("_memchr", memchr),
    ("_memccpy", memccpy),
    ("_strlen", strlen),
    ("_strnlen", strnlen),
    ("_strcmp", strcmp),
    ("_strncmp", strncmp),
    ("_strcasecmp", strcasecmp),
    ("_strncasecmp", strncasecmp),
    ("_strcpy", strcpy),
    ("_stpcpy", stpcpy),
    ("_stpncpy", stpncpy),
    ("_strsignal", strsignal),
    ("_strncpy", strncpy),
    ("_strlcpy", strlcpy),
    ("_strcat", strcat),
    ("___strcat_chk", strcat_chk),
    ("_strncat", strncat),
    ("_strlcat", strlcat),
    ("_strchr", strchr),
    ("_strrchr", strrchr),
    ("_strstr", strstr),
    ("_strspn", strspn),
    ("_strcspn", strcspn),
    ("_strpbrk", strpbrk),
    ("_strtok", strtok),
    ("_strdup", strdup),
    ("_strndup", strndup),
    ("_strerror", strerror),
];
