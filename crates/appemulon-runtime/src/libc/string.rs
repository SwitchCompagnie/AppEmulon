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

fn stpcpy_chk(m: &mut Machine) {
    let (dst, src, size): (GuestPtr, GuestPtr, u32) = m.args();
    let n = m.mem().cstr_len(src);
    if n >= size {
        m.crash("__stpcpy_chk: buffer overflow");
    }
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
        3 => "No such process",
        4 => "Interrupted system call",
        5 => "Input/output error",
        6 => "Device not configured",
        7 => "Argument list too long",
        8 => "Exec format error",
        9 => "Bad file descriptor",
        10 => "No child processes",
        11 => "Resource deadlock avoided",
        12 => "Cannot allocate memory",
        13 => "Permission denied",
        14 => "Bad address",
        15 => "Block device required",
        16 => "Resource busy",
        17 => "File exists",
        18 => "Cross-device link",
        19 => "Operation not supported by device",
        20 => "Not a directory",
        21 => "Is a directory",
        22 => "Invalid argument",
        23 => "Too many open files in system",
        24 => "Too many open files",
        25 => "Inappropriate ioctl for device",
        26 => "Text file busy",
        27 => "File too large",
        28 => "No space left on device",
        29 => "Illegal seek",
        30 => "Read-only file system",
        31 => "Too many links",
        32 => "Broken pipe",
        33 => "Numerical argument out of domain",
        34 => "Result too large",
        35 => "Resource temporarily unavailable",
        36 => "Operation now in progress",
        37 => "Operation already in progress",
        38 => "Socket operation on non-socket",
        39 => "Destination address required",
        40 => "Message too long",
        41 => "Protocol wrong type for socket",
        42 => "Protocol not available",
        43 => "Protocol not supported",
        44 => "Socket type not supported",
        45 => "Operation not supported",
        46 => "Protocol family not supported",
        47 => "Address family not supported by protocol family",
        48 => "Address already in use",
        49 => "Can't assign requested address",
        50 => "Network is down",
        51 => "Network is unreachable",
        52 => "Network dropped connection on reset",
        53 => "Software caused connection abort",
        54 => "Connection reset by peer",
        55 => "No buffer space available",
        56 => "Socket is already connected",
        57 => "Socket is not connected",
        58 => "Can't send after socket shutdown",
        59 => "Too many references: can't splice",
        60 => "Operation timed out",
        61 => "Connection refused",
        62 => "Too many levels of symbolic links",
        63 => "File name too long",
        64 => "Host is down",
        65 => "No route to host",
        66 => "Directory not empty",
        67 => "Too many processes",
        68 => "Too many users",
        69 => "Disc quota exceeded",
        70 => "Stale NFS file handle",
        71 => "Too many levels of remote in path",
        72 => "RPC struct is bad",
        73 => "RPC version wrong",
        74 => "RPC prog. not avail",
        75 => "Program version wrong",
        76 => "Bad procedure for program",
        77 => "No locks available",
        78 => "Function not implemented",
        79 => "Inappropriate file type or format",
        80 => "Authentication error",
        81 => "Need authenticator",
        82 => "Device power is off",
        83 => "Device error",
        84 => "Value too large to be stored in data type",
        85 => "Bad executable (or shared library)",
        86 => "Bad CPU type in executable",
        87 => "Shared library version mismatch",
        88 => "Malformed Mach-o file",
        89 => "Operation canceled",
        90 => "Identifier removed",
        91 => "No message of desired type",
        92 => "Illegal byte sequence",
        93 => "Attribute not found",
        94 => "Bad message",
        95 => "EMULTIHOP (Reserved)",
        96 => "No message available on STREAM",
        97 => "ENOLINK (Reserved)",
        98 => "No STREAM resources",
        99 => "Not a STREAM",
        100 => "Protocol error",
        101 => "STREAM ioctl timeout",
        102 => "Operation not supported on socket",
        103 => "Policy not found",
        104 => "State not recoverable",
        105 => "Previous owner died",
        106 => "Interface output queue is full",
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
    ("___stpcpy_chk", stpcpy_chk),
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
    ("___strcpy_chk", strcpy_chk),
    ("___strncpy_chk", strncpy_chk),
    ("___strncat_chk", strncat_chk),
    ("_strcoll", strcoll),
    ("_memset_pattern16", memset_pattern16),
    ("_fnmatch", fnmatch),
    ("_strcasestr", strcasestr),
    ("_strnstr", strnstr),
    ("_strtok_r", strtok_r),
    ("_strerror_r", strerror_r),
    ("_bcopy", bcopy),
];

fn overflow(m: &mut Machine, what: &str) -> ! {
    m.crash(&format!("{what}: buffer overflow detected (__chk failure)"))
}

fn strcpy_chk(m: &mut Machine) {
    let (dst, src, size): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = m.mem().cstr_bytes(src).to_vec();
    if bytes.len() as u32 + 1 > size {
        overflow(m, "__strcpy_chk");
    }
    m.mem_mut().write_cstr(dst, &bytes);
    m.ret_u32(dst);
}

fn strncpy_chk(m: &mut Machine) {
    let (dst, src, n, size): (GuestPtr, GuestPtr, u32, u32) = m.args();
    if n > size {
        overflow(m, "__strncpy_chk");
    }
    let bytes = m.mem().cstr_bytes(src).to_vec();
    let k = (bytes.len() as u32).min(n);
    m.mem_mut().write_bytes(dst, &bytes[..k as usize]);
    if k < n {
        m.mem_mut().fill(dst + k, 0, n - k);
    }
    m.ret_u32(dst);
}

fn strncat_chk(m: &mut Machine) {
    let (dst, src, n, size): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let cur = m.mem().cstr_len(dst);
    let bytes = m.mem().cstr_bytes(src).to_vec();
    let k = (bytes.len() as u32).min(n);
    if cur + k + 1 > size {
        overflow(m, "__strncat_chk");
    }
    m.mem_mut().write_bytes(dst + cur, &bytes[..k as usize]);
    m.mem_mut().write_u8(dst + cur + k, 0);
    m.ret_u32(dst);
}

fn strcoll(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    let x = m.mem().cstr_bytes(a).to_vec();
    let y = m.mem().cstr_bytes(b).to_vec();
    let r = match x.cmp(&y) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    m.ret_i32(r);
}

fn memset_pattern16(m: &mut Machine) {
    let (dst, pat, len): (GuestPtr, GuestPtr, u32) = m.args();
    let p = m.mem().bytes(pat, 16).to_vec();
    let out: Vec<u8> = (0..len as usize).map(|i| p[i % 16]).collect();
    m.mem_mut().write_bytes(dst, &out);
}

pub(crate) fn fnmatch_impl(p: &[u8], s: &[u8], flags: i32, start: bool) -> bool {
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

fn find_ci(h: &[u8], n: &[u8]) -> Option<usize> {
    if n.is_empty() {
        return Some(0);
    }
    h.windows(n.len()).position(|w| w.eq_ignore_ascii_case(n))
}

fn strcasestr(m: &mut Machine) {
    let (hay, needle): (GuestPtr, GuestPtr) = m.args();
    let h = m.mem().cstr_bytes(hay).to_vec();
    let n = m.mem().cstr_bytes(needle).to_vec();
    let r = find_ci(&h, &n).map(|i| hay + i as u32).unwrap_or(0);
    m.ret_u32(r);
}

fn strnstr(m: &mut Machine) {
    let (hay, needle, len): (GuestPtr, GuestPtr, u32) = m.args();
    let mut h = Vec::new();
    for i in 0..len {
        let c = m.mem().read_u8(hay + i);
        if c == 0 {
            break;
        }
        h.push(c);
    }
    let n = m.mem().cstr_bytes(needle).to_vec();
    let r = if n.is_empty() { hay } else { h.windows(n.len()).position(|w| w == n.as_slice()).map(|i| hay + i as u32).unwrap_or(0) };
    m.ret_u32(r);
}

fn in_set(set: &[u8], c: u8) -> bool {
    set.contains(&c)
}

fn strtok_r(m: &mut Machine) {
    let (s, delim, save): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let set = m.mem().cstr_bytes(delim).to_vec();
    let mut p = if s != 0 { s } else { m.mem().read_u32(save) };
    if p == 0 {
        m.ret_u32(0);
        return;
    }
    while m.mem().read_u8(p) != 0 && in_set(&set, m.mem().read_u8(p)) {
        p += 1;
    }
    if m.mem().read_u8(p) == 0 {
        m.mem_mut().write_u32(save, 0);
        m.ret_u32(0);
        return;
    }
    let mut end = p;
    while m.mem().read_u8(end) != 0 && !in_set(&set, m.mem().read_u8(end)) {
        end += 1;
    }
    if m.mem().read_u8(end) == 0 {
        m.mem_mut().write_u32(save, 0);
    } else {
        m.mem_mut().write_u8(end, 0);
        m.mem_mut().write_u32(save, end + 1);
    }
    m.ret_u32(p);
}

fn strerror_r(m: &mut Machine) {
    let (e, buf, len): (i32, GuestPtr, u32) = m.args();
    let known = super::string::strerror_text(e);
    let text = if known == "Unknown error" { format!("Unknown error: {e}") } else { known.to_string() };
    if len == 0 {
        m.ret_i32(34);
        return;
    }
    let n = text.len().min(len as usize - 1);
    m.mem_mut().write_cstr(buf, &text.as_bytes()[..n]);
    m.ret_i32(if n < text.len() { 34 } else if known == "Unknown error" { 22 } else { 0 });
}

fn bcopy(m: &mut Machine) {
    let (src, dst, n): (GuestPtr, GuestPtr, u32) = m.args();
    if n > 0 {
        m.mem_mut().copy_within(src, dst, n);
    }
}
