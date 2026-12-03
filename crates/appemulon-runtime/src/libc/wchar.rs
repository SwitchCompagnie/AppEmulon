use crate::abi::VaList;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn wcscmp(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    let mut i = 0;
    loop {
        let x = m.mem().read_u32(a + i * 4) as i32;
        let y = m.mem().read_u32(b + i * 4) as i32;
        if x != y {
            m.ret_i32(if x < y { -1 } else { 1 });
            return;
        }
        if x == 0 {
            m.ret_i32(0);
            return;
        }
        i += 1;
    }
}

fn wcscat(m: &mut Machine) {
    let (dst, src): (GuestPtr, GuestPtr) = m.args();
    let mut end = dst;
    while m.mem().read_u32(end) != 0 {
        end += 4;
    }
    let mut i = 0;
    loop {
        let c = m.mem().read_u32(src + i * 4);
        m.mem_mut().write_u32(end + i * 4, c);
        if c == 0 {
            break;
        }
        i += 1;
    }
    m.ret_u32(dst);
}

fn wcscpy(m: &mut Machine) {
    let (dst, src): (GuestPtr, GuestPtr) = m.args();
    let mut i = 0;
    loop {
        let c = m.mem().read_u32(src + i * 4);
        m.mem_mut().write_u32(dst + i * 4, c);
        if c == 0 {
            break;
        }
        i += 1;
    }
    m.ret_u32(dst);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_wcscmp", wcscmp),
    ("_wcscpy", wcscpy),
    ("_wcscat", wcscat),
    ("_fputws", fputws),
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
    ("_wcstoul", wcstoul),
    ("_swscanf", swscanf),
    ("_wcschr", wcschr),
    ("_wcsrchr", wcsrchr),
    ("_wcsstr", wcsstr),
];

pub(crate) fn read_wide(m: &Machine, p: GuestPtr, max: Option<usize>) -> Vec<u32> {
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

pub(crate) fn wide_to_string(v: &[u32]) -> String {
    v.iter().map(|c| char::from_u32(*c).unwrap_or('\u{fffd}')).collect()
}

fn fputws(m: &mut Machine) {
    let (ws, f): (GuestPtr, GuestPtr) = m.args();
    let s = wide_to_string(&read_wide(m, ws, None));
    super::stdio::write_to_file(m, f, s.as_bytes());
    m.ret_i32(0);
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
    let (neg, v) = wide_integer(m, p, end, base);
    let v = if neg { -v } else { v };
    m.ret_i32(v.clamp(i32::MIN as i64, i32::MAX as i64) as i32);
}

fn wcstoul(m: &mut Machine) {
    let (p, end, base): (GuestPtr, GuestPtr, i32) = m.args();
    let (neg, v) = wide_integer(m, p, end, base);
    let r = if v > u32::MAX as i64 {
        super::set_errno(m, 34);
        u32::MAX
    } else if neg {
        (v as u32).wrapping_neg()
    } else {
        v as u32
    };
    m.ret_u32(r);
}

fn wide_integer(m: &mut Machine, p: GuestPtr, end: GuestPtr, base: i32) -> (bool, i64) {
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
    (neg, v)
}

fn wchars(m: &Machine, p: GuestPtr) -> Vec<u32> {
    let mut out = Vec::new();
    let mut o = p;
    loop {
        let c = m.mem().read_u32(o);
        if c == 0 || out.len() > 1 << 24 {
            break;
        }
        out.push(c);
        o += 4;
    }
    out
}

fn wcschr(m: &mut Machine) {
    let (s, c): (GuestPtr, u32) = m.args();
    let chars = wchars(m, s);
    let r = if c == 0 {
        s + chars.len() as u32 * 4
    } else {
        chars.iter().position(|x| *x == c).map(|i| s + i as u32 * 4).unwrap_or(0)
    };
    m.ret_u32(r);
}

fn wcsrchr(m: &mut Machine) {
    let (s, c): (GuestPtr, u32) = m.args();
    let chars = wchars(m, s);
    let r = if c == 0 {
        s + chars.len() as u32 * 4
    } else {
        chars.iter().rposition(|x| *x == c).map(|i| s + i as u32 * 4).unwrap_or(0)
    };
    m.ret_u32(r);
}

fn wcsstr(m: &mut Machine) {
    let (h, n): (GuestPtr, GuestPtr) = m.args();
    let hay = wchars(m, h);
    let nd = wchars(m, n);
    let r = if nd.is_empty() { h } else { hay.windows(nd.len()).position(|w| w == nd.as_slice()).map(|i| h + i as u32 * 4).unwrap_or(0) };
    m.ret_u32(r);
}

fn wide_utf8(m: &Machine, p: GuestPtr) -> Vec<u8> {
    let mut out = String::new();
    let mut q = p;
    loop {
        let c = m.mem().read_u32(q);
        if c == 0 {
            break;
        }
        out.push(char::from_u32(c).unwrap_or(char::REPLACEMENT_CHARACTER));
        q += 4;
    }
    out.into_bytes()
}

fn swscanf(m: &mut Machine) {
    let (s, fmt, mut va): (GuestPtr, GuestPtr, crate::abi::VaList) = m.args();
    let input = wide_utf8(m, s);
    let fmt = wide_utf8(m, fmt);
    let mut i = 0;
    while i < fmt.len() {
        if fmt[i] == b'%' {
            i += 1;
            while i < fmt.len() && (fmt[i].is_ascii_digit() || b"*hlqLjzt".contains(&fmt[i])) {
                i += 1;
            }
            if let Some(&c) = fmt.get(i) {
                if b"scn[SC".contains(&c) {
                    m.crash(&format!("swscanf: the %{} conversion (wide character output) is not implemented yet", c as char));
                }
            }
        }
        i += 1;
    }
    let r = super::printf::scan(m, &input, &fmt, &mut va);
    m.ret_i32(r);
}
