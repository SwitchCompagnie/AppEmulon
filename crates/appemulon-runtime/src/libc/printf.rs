use crate::abi::VaList;
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, Clone, Copy)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    alt: bool,
    zero: bool,
    width: Option<usize>,
    precision: Option<usize>,
}

fn pad(out: &mut Vec<u8>, body: &[u8], spec: &Spec, numeric: bool) {
    let width = spec.width.unwrap_or(0);
    if body.len() >= width {
        out.extend_from_slice(body);
        return;
    }
    let fill = width - body.len();
    if spec.left {
        out.extend_from_slice(body);
        out.extend(std::iter::repeat(b' ').take(fill));
    } else if spec.zero && numeric && spec.precision.is_none() {
        let sign_len = match body.first() {
            Some(b'-') | Some(b'+') | Some(b' ') => 1,
            _ => 0,
        };
        let prefix_len = if body.len() >= sign_len + 2
            && body[sign_len] == b'0'
            && matches!(body[sign_len + 1], b'x' | b'X')
        {
            sign_len + 2
        } else {
            sign_len
        };
        out.extend_from_slice(&body[..prefix_len]);
        out.extend(std::iter::repeat(b'0').take(fill));
        out.extend_from_slice(&body[prefix_len..]);
    } else {
        out.extend(std::iter::repeat(b' ').take(fill));
        out.extend_from_slice(body);
    }
}

fn format_int(v: u64, neg: bool, base: u32, upper: bool, spec: &Spec) -> Vec<u8> {
    let mut digits = if v == 0 && spec.precision == Some(0) {
        String::new()
    } else {
        match base {
            8 => format!("{v:o}"),
            16 if upper => format!("{v:X}"),
            16 => format!("{v:x}"),
            _ => format!("{v}"),
        }
    };
    if let Some(p) = spec.precision {
        while digits.len() < p {
            digits.insert(0, '0');
        }
    }
    if spec.alt && base == 8 && !digits.starts_with('0') {
        digits.insert(0, '0');
    }
    let mut s = String::new();
    if neg {
        s.push('-');
    } else if spec.plus {
        s.push('+');
    } else if spec.space {
        s.push(' ');
    }
    if spec.alt && base == 16 && v != 0 {
        s.push_str(if upper { "0X" } else { "0x" });
    }
    s.push_str(&digits);
    s.into_bytes()
}

fn trim_g(s: String) -> String {
    if !s.contains('.') {
        return s;
    }
    let (mant, exp) = match s.find(['e', 'E']) {
        Some(i) => (s[..i].to_string(), s[i..].to_string()),
        None => (s.clone(), String::new()),
    };
    let mant = mant.trim_end_matches('0').trim_end_matches('.').to_string();
    mant + &exp
}

fn c_exp(s: String, upper: bool) -> String {
    let Some(i) = s.find('e') else {
        return s;
    };
    let (mant, exp) = s.split_at(i);
    let exp = &exp[1..];
    let (sign, digits) = match exp.strip_prefix('-') {
        Some(d) => ('-', d),
        None => ('+', exp),
    };
    let digits = if digits.len() < 2 {
        format!("0{digits}")
    } else {
        digits.to_string()
    };
    format!("{mant}{}{sign}{digits}", if upper { 'E' } else { 'e' })
}

pub fn format_double(v: f64, conv: u8, precision: Option<usize>, alt: bool, plus: bool) -> Vec<u8> {
    format_float(v, conv, &Spec { plus, alt, precision, ..Spec::default() })
}

fn format_float(v: f64, conv: u8, spec: &Spec) -> Vec<u8> {
    let upper = conv.is_ascii_uppercase();
    let prec = spec.precision.unwrap_or(6);
    let body = if v.is_nan() {
        if upper { "NAN".to_string() } else { "nan".to_string() }
    } else if v.is_infinite() {
        if upper { "INF".to_string() } else { "inf".to_string() }
    } else {
        match conv.to_ascii_lowercase() {
            b'f' => format!("{:.*}", prec, v.abs()),
            b'e' => c_exp(format!("{:.*e}", prec, v.abs()), upper),
            b'g' => {
                let p = if prec == 0 { 1 } else { prec };
                let exp = if v == 0.0 {
                    0
                } else {
                    v.abs().log10().floor() as i32
                };
                let s = if exp < -4 || exp >= p as i32 {
                    c_exp(format!("{:.*e}", p - 1, v.abs()), upper)
                } else {
                    format!("{:.*}", (p as i32 - 1 - exp).max(0) as usize, v.abs())
                };
                if spec.alt {
                    s
                } else {
                    trim_g(s)
                }
            }
            _ => {
                let s = format!("{:e}", v.abs());
                c_exp(s, upper)
            }
        }
    };
    let mut s = String::new();
    if v.is_sign_negative() && !(v == 0.0 && !v.is_sign_negative()) && !v.is_nan() {
        s.push('-');
    } else if spec.plus {
        s.push('+');
    } else if spec.space {
        s.push(' ');
    }
    s.push_str(&body);
    s.into_bytes()
}

pub fn format(m: &mut Machine, fmt: &[u8], va: &mut VaList, objc: bool) -> Vec<u8> {
    format_in_locale(m, fmt, va, objc, 0)
}

pub fn format_in_locale(m: &mut Machine, fmt: &[u8], va: &mut VaList, objc: bool, locale: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < fmt.len() {
        let c = fmt[i];
        i += 1;
        if c != b'%' {
            out.push(c);
            continue;
        }
        let mut spec = Spec::default();
        while i < fmt.len() {
            match fmt[i] {
                b'-' => spec.left = true,
                b'+' => spec.plus = true,
                b' ' => spec.space = true,
                b'#' => spec.alt = true,
                b'0' => spec.zero = true,
                b'\'' => {}
                _ => break,
            }
            i += 1;
        }
        if i < fmt.len() && fmt[i] == b'*' {
            let w: i32 = va.next(m);
            if w < 0 {
                spec.left = true;
            }
            spec.width = Some(w.unsigned_abs() as usize);
            i += 1;
        } else {
            let mut w = 0usize;
            let mut any = false;
            while i < fmt.len() && fmt[i].is_ascii_digit() {
                w = w * 10 + (fmt[i] - b'0') as usize;
                i += 1;
                any = true;
            }
            if any {
                spec.width = Some(w);
            }
        }
        if i < fmt.len() && fmt[i] == b'.' {
            i += 1;
            if i < fmt.len() && fmt[i] == b'*' {
                let p: i32 = va.next(m);
                spec.precision = if p < 0 { None } else { Some(p as usize) };
                i += 1;
            } else {
                let mut p = 0usize;
                while i < fmt.len() && fmt[i].is_ascii_digit() {
                    p = p * 10 + (fmt[i] - b'0') as usize;
                    i += 1;
                }
                spec.precision = Some(p);
            }
        }
        let mut long_count = 0;
        let mut half_count = 0;
        let mut long_double = false;
        while i < fmt.len() {
            match fmt[i] {
                b'l' => long_count += 1,
                b'h' => half_count += 1,
                b'q' | b'j' => long_count = 2,
                b'z' | b't' => {}
                b'L' => long_double = true,
                _ => break,
            }
            i += 1;
        }
        if i >= fmt.len() {
            break;
        }
        let conv = fmt[i];
        i += 1;
        let wide = long_count >= 2;
        match conv {
            b'd' | b'i' => {
                let v: i64 = if wide {
                    va.next::<i64>(m)
                } else {
                    let raw: i32 = va.next(m);
                    match half_count {
                        1 => raw as i16 as i64,
                        2 => raw as i8 as i64,
                        _ => raw as i64,
                    }
                };
                let body = format_int(v.unsigned_abs(), v < 0, 10, false, &spec);
                pad(&mut out, &body, &spec, true);
            }
            b'u' | b'o' | b'x' | b'X' => {
                let v: u64 = if wide {
                    va.next::<u64>(m)
                } else {
                    let raw: u32 = va.next(m);
                    match half_count {
                        1 => raw as u16 as u64,
                        2 => raw as u8 as u64,
                        _ => raw as u64,
                    }
                };
                let base = match conv {
                    b'o' => 8,
                    b'u' => 10,
                    _ => 16,
                };
                let mut sp = spec;
                sp.plus = false;
                sp.space = false;
                let body = format_int(v, false, base, conv == b'X', &sp);
                pad(&mut out, &body, &spec, true);
            }
            b'p' => {
                let v: u32 = va.next(m);
                let body = format!("0x{v:x}").into_bytes();
                pad(&mut out, &body, &spec, false);
            }
            b'c' | b'C' => {
                let v: u32 = va.next(m);
                let body = if conv == b'C' || long_count > 0 {
                    char::from_u32(v).unwrap_or('?').to_string().into_bytes()
                } else {
                    vec![v as u8]
                };
                pad(&mut out, &body, &spec, false);
            }
            b's' | b'S' => {
                let p: GuestPtr = va.next(m);
                if p != 0 && !m.mem().is_valid(p, 1) {
                    let f = String::from_utf8_lossy(fmt).into_owned();
                    m.crash(&format!("printf %s argument {p:#x} is not a valid pointer (format \"{f}\")"));
                }
                let mut body = if p == 0 {
                    b"(null)".to_vec()
                } else if conv == b'S' || long_count > 0 {
                    if !objc {
                        let mut s = String::new();
                        let mut q = p;
                        loop {
                            let u = m.mem().read_u32(q);
                            if u == 0 {
                                break;
                            }
                            s.push(char::from_u32(u).unwrap_or('?'));
                            q += 4;
                        }
                        s.into_bytes()
                    } else {
                        let mut v = Vec::new();
                        let mut q = p;
                        loop {
                            let u = m.mem().read_u16(q);
                            if u == 0 {
                                break;
                            }
                            v.push(u);
                            q += 2;
                        }
                        String::from_utf16_lossy(&v).into_bytes()
                    }
                } else {
                    match spec.precision {
                        Some(n) => {
                            let mut v = Vec::new();
                            for k in 0..n as u32 {
                                let b = m.mem().read_u8(p + k);
                                if b == 0 {
                                    break;
                                }
                                v.push(b);
                            }
                            v
                        }
                        None => m.mem().cstr_bytes(p).to_vec(),
                    }
                };
                if let Some(n) = spec.precision {
                    body.truncate(n);
                }
                pad(&mut out, &body, &spec, false);
            }
            b'@' if objc => {
                let obj: u32 = va.next(m);
                let mut body = if obj == 0 {
                    b"(null)".to_vec()
                } else {
                    let d = if locale != 0 && crate::objc::responds_to(m, obj, "descriptionWithLocale:") {
                        crate::objc::msg(m, obj, "descriptionWithLocale:", &[locale])
                    } else {
                        crate::objc::msg(m, obj, "description", &[])
                    };
                    crate::foundation::string::to_rust(m, d).into_bytes()
                };
                if let Some(n) = spec.precision {
                    body.truncate(n);
                }
                pad(&mut out, &body, &spec, false);
            }
            b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' => {
                let v: f64 = va.next(m);
                let _ = long_double;
                let body = format_float(v, conv, &spec);
                pad(&mut out, &body, &spec, true);
            }
            b'n' => {
                let p: GuestPtr = va.next(m);
                let n = out.len() as u32;
                m.mem_mut().write_u32(p, n);
            }
            b'%' => out.push(b'%'),
            other => {
                out.push(b'%');
                out.push(other);
            }
        }
    }
    out
}

pub fn scan(m: &mut Machine, input: &[u8], fmt: &[u8], va: &mut VaList) -> i32 {
    scan_counted(m, input, fmt, va).0
}

pub fn scan_counted(m: &mut Machine, input: &[u8], fmt: &[u8], va: &mut VaList) -> (i32, usize) {
    let mut si = 0usize;
    let mut fi = 0usize;
    let mut assigned = 0i32;
    let skip_ws = |si: &mut usize| {
        while *si < input.len() && input[*si].is_ascii_whitespace() {
            *si += 1;
        }
    };
    while fi < fmt.len() {
        let c = fmt[fi];
        if c.is_ascii_whitespace() {
            skip_ws(&mut si);
            fi += 1;
            continue;
        }
        if c != b'%' {
            if si >= input.len() || input[si] != c {
                break;
            }
            si += 1;
            fi += 1;
            continue;
        }
        fi += 1;
        if fi < fmt.len() && fmt[fi] == b'%' {
            skip_ws(&mut si);
            if si < input.len() && input[si] == b'%' {
                si += 1;
                fi += 1;
                continue;
            }
            break;
        }
        let suppress = fi < fmt.len() && fmt[fi] == b'*';
        if suppress {
            fi += 1;
        }
        let mut width = 0usize;
        while fi < fmt.len() && fmt[fi].is_ascii_digit() {
            width = width * 10 + (fmt[fi] - b'0') as usize;
            fi += 1;
        }
        let max = if width == 0 { usize::MAX } else { width };
        let mut longs = 0;
        let mut halfs = 0;
        while fi < fmt.len() && matches!(fmt[fi], b'l' | b'h' | b'L' | b'q' | b'z' | b'j' | b't') {
            match fmt[fi] {
                b'l' => longs += 1,
                b'h' => halfs += 1,
                b'L' | b'q' | b'j' => longs = 2,
                _ => {}
            }
            fi += 1;
        }
        if fi >= fmt.len() {
            break;
        }
        let conv = fmt[fi];
        fi += 1;
        match conv {
            b'd' | b'i' | b'u' | b'x' | b'X' | b'o' => {
                skip_ws(&mut si);
                let start = si;
                let mut end = si;
                if end < input.len() && (input[end] == b'-' || input[end] == b'+') && end - start < max {
                    end += 1;
                }
                let mut base = match conv {
                    b'x' | b'X' => 16,
                    b'o' => 8,
                    b'i' => 0,
                    _ => 10,
                };
                if (base == 16 || base == 0)
                    && end + 1 < input.len()
                    && input[end] == b'0'
                    && (input[end + 1] == b'x' || input[end + 1] == b'X')
                    && end + 2 - start <= max
                {
                    end += 2;
                    base = 16;
                } else if base == 0 {
                    base = if end < input.len() && input[end] == b'0' { 8 } else { 10 };
                }
                let digits_start = end;
                while end < input.len() && end - start < max && (input[end] as char).is_digit(base) {
                    end += 1;
                }
                if end == digits_start {
                    break;
                }
                let neg = input[start] == b'-';
                let text = std::str::from_utf8(&input[digits_start..end]).unwrap_or("0");
                let mag = u64::from_str_radix(text, base).unwrap_or(u64::MAX);
                let v = if neg { (mag as i64).wrapping_neg() as u64 } else { mag };
                si = end;
                if !suppress {
                    let p: GuestPtr = va.next(m);
                    if longs >= 2 {
                        m.mem_mut().write_u64(p, v);
                    } else if halfs == 1 {
                        m.mem_mut().write_u16(p, v as u16);
                    } else if halfs >= 2 {
                        m.mem_mut().write_u8(p, v as u8);
                    } else {
                        m.mem_mut().write_u32(p, v as u32);
                    }
                    assigned += 1;
                }
            }
            b'f' | b'g' | b'e' | b'E' | b'G' | b'a' => {
                skip_ws(&mut si);
                let (v, n) = super::parse_float_prefix(&input[si..input.len().min(si.saturating_add(max))]);
                if n == 0 {
                    break;
                }
                si += n;
                if !suppress {
                    let p: GuestPtr = va.next(m);
                    if longs >= 1 {
                        m.mem_mut().write_f64(p, v);
                    } else {
                        m.mem_mut().write_f32(p, v as f32);
                    }
                    assigned += 1;
                }
            }
            b's' => {
                skip_ws(&mut si);
                let start = si;
                while si < input.len() && !input[si].is_ascii_whitespace() && si - start < max {
                    si += 1;
                }
                if si == start {
                    break;
                }
                if !suppress {
                    let p: GuestPtr = va.next(m);
                    let bytes = input[start..si].to_vec();
                    m.mem_mut().write_cstr(p, &bytes);
                    assigned += 1;
                }
            }
            b'c' => {
                let n = if width == 0 { 1 } else { width };
                if si + n > input.len() {
                    break;
                }
                if !suppress {
                    let p: GuestPtr = va.next(m);
                    let bytes = input[si..si + n].to_vec();
                    m.mem_mut().write_bytes(p, &bytes);
                    assigned += 1;
                }
                si += n;
            }
            b'[' => {
                let mut negate = false;
                if fi < fmt.len() && fmt[fi] == b'^' {
                    negate = true;
                    fi += 1;
                }
                let mut set = Vec::new();
                if fi < fmt.len() && fmt[fi] == b']' {
                    set.push(b']');
                    fi += 1;
                }
                while fi < fmt.len() && fmt[fi] != b']' {
                    if fi + 2 < fmt.len() && fmt[fi + 1] == b'-' && fmt[fi + 2] != b']' {
                        for ch in fmt[fi]..=fmt[fi + 2] {
                            set.push(ch);
                        }
                        fi += 3;
                    } else {
                        set.push(fmt[fi]);
                        fi += 1;
                    }
                }
                fi += 1;
                let start = si;
                while si < input.len() && si - start < max && (set.contains(&input[si]) != negate) {
                    si += 1;
                }
                if si == start {
                    break;
                }
                if !suppress {
                    let p: GuestPtr = va.next(m);
                    let bytes = input[start..si].to_vec();
                    m.mem_mut().write_cstr(p, &bytes);
                    assigned += 1;
                }
            }
            b'n' => {
                if !suppress {
                    let p: GuestPtr = va.next(m);
                    m.mem_mut().write_u32(p, si as u32);
                }
            }
            _ => break,
        }
    }
    if assigned == 0 && si >= input.len() && !input.is_empty() && fi < fmt.len() {
        return (-1, si);
    }
    if input.is_empty() && !fmt.is_empty() {
        return (-1, si);
    }
    (assigned, si)
}
