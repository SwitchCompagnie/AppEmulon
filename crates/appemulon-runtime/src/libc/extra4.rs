use crate::abi::VaList;
use crate::frameworks::DataFn;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

fn arc4random_buf(m: &mut Machine) {
    let (buf, n): (GuestPtr, u32) = m.args();
    let mut i = 0;
    while i < n {
        let r = super::stdlib::arc4_next(m).to_le_bytes();
        for b in r {
            if i < n {
                m.mem_mut().write_u8(buf + i, b);
                i += 1;
            }
        }
    }
}

fn basename_of(path: &[u8]) -> Vec<u8> {
    if path.is_empty() {
        return b".".to_vec();
    }
    let trimmed: &[u8] = {
        let mut end = path.len();
        while end > 1 && path[end - 1] == b'/' {
            end -= 1;
        }
        &path[..end]
    };
    if trimmed == b"/" {
        return b"/".to_vec();
    }
    match trimmed.iter().rposition(|c| *c == b'/') {
        Some(i) => trimmed[i + 1..].to_vec(),
        None => trimmed.to_vec(),
    }
}

fn basename(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let src = if p == 0 { Vec::new() } else { m.mem().cstr_bytes(p).to_vec() };
    let out = basename_of(&src);
    if m.fw.libc.basename_buf == 0 {
        m.fw.libc.basename_buf = m.alloc_static(1024);
    }
    let buf = m.fw.libc.basename_buf;
    let n = out.len().min(1023);
    m.mem_mut().write_cstr(buf, &out[..n]);
    m.ret_u32(buf);
}

fn dirname_of(path: &[u8]) -> Vec<u8> {
    let mut end = path.len();
    while end > 1 && path[end - 1] == b'/' {
        end -= 1;
    }
    let trimmed = &path[..end];
    match trimmed.iter().rposition(|c| *c == b'/') {
        None => b".".to_vec(),
        Some(i) => {
            let mut j = i;
            while j > 0 && trimmed[j - 1] == b'/' {
                j -= 1;
            }
            if j == 0 { b"/".to_vec() } else { trimmed[..j].to_vec() }
        }
    }
}

fn dirname(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let src = if p == 0 { Vec::new() } else { m.mem().cstr_bytes(p).to_vec() };
    let out = dirname_of(&src);
    if m.fw.libc.dirname_buf == 0 {
        m.fw.libc.dirname_buf = m.alloc_static(1024);
    }
    let buf = m.fw.libc.dirname_buf;
    let n = out.len().min(1023);
    m.mem_mut().write_cstr(buf, &out[..n]);
    m.ret_u32(buf);
}

fn exe_name(m: &Machine) -> String {
    let p = m.fs.guest_executable_path();
    String::from_utf8_lossy(&basename_of(p.as_bytes())).into_owned()
}

fn getprogname(m: &mut Machine) {
    if m.fw.libc.progname == 0 {
        let n = exe_name(m);
        m.fw.libc.progname = m.alloc_static_cstr(&n);
    }
    let r = m.fw.libc.progname;
    m.ret_u32(r);
}

fn gethostname(m: &mut Machine) {
    let (buf, len): (GuestPtr, u32) = m.args();
    let name = crate::uikit::device_model().as_bytes();
    if (len as usize) <= name.len() {
        super::set_errno(m, 63);
        m.ret_i32(-1);
        return;
    }
    m.mem_mut().write_cstr(buf, name);
    m.ret_i32(0);
}

fn ns_get_executable_path(m: &mut Machine) {
    let (buf, size_p): (GuestPtr, GuestPtr) = m.args();
    let p = m.fs.guest_executable_path();
    let need = p.len() as u32 + 1;
    let have = m.mem().read_u32(size_p);
    if have < need {
        m.mem_mut().write_u32(size_p, need);
        m.ret_i32(-1);
        return;
    }
    m.mem_mut().write_cstr(buf, p.as_bytes());
    m.ret_i32(0);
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

fn reallocf(m: &mut Machine) {
    let (p, size): (GuestPtr, u32) = m.args();
    let r = super::stdlib::realloc_ptr(m, p, size);
    if r == 0 && size != 0 {
        super::stdlib::free_ptr(m, p);
    }
    m.ret_u32(r);
}

fn rint(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_f64(x.round_ties_even());
}

fn rintf(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_f32(x.round_ties_even());
}

fn exp10(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_f64(10f64.powf(x));
}

fn exp10f(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_f32(10f64.powf(x as f64) as f32);
}

fn isfinited(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_i32(x.is_finite() as i32);
}

fn isnand(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_i32(x.is_nan() as i32);
}

fn isinfd(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_i32(x.is_infinite() as i32);
}

fn isnanf(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_i32(x.is_nan() as i32);
}

fn isinff(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_i32(x.is_infinite() as i32);
}

fn isfinitef(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_i32(x.is_finite() as i32);
}

fn sincos_stret(m: &mut Machine) {
    let (dest, (x,)): (GuestPtr, (f64,)) = m.args_stret();
    let (s, c) = x.sin_cos();
    m.mem_mut().write_u64(dest, s.to_bits());
    m.mem_mut().write_u64(dest + 8, c.to_bits());
}

fn sincosf_stret(m: &mut Machine) {
    let (dest, (x,)): (GuestPtr, (f32,)) = m.args_stret();
    let (s, c) = x.sin_cos();
    m.mem_mut().write_u32(dest, s.to_bits());
    m.mem_mut().write_u32(dest + 4, c.to_bits());
}

fn vsnprintf_chk(m: &mut Machine) {
    let (dst, size, _flags, _objsize, fmt, ap): (GuestPtr, u32, i32, u32, GuestPtr, GuestPtr) = m.args();
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let mut va = VaList::from_pointer(ap);
    let out = super::printf::format(m, &f, &mut va, false);
    if size > 0 {
        let n = out.len().min(size as usize - 1);
        m.mem_mut().write_cstr(dst, &out[..n]);
    }
    m.ret_i32(out.len() as i32);
}

fn writev(m: &mut Machine) {
    let (fd, iov, count): (i32, GuestPtr, i32) = m.args();
    if !(0..=1024).contains(&count) {
        super::set_errno(m, 22);
        m.ret_i32(-1);
        return;
    }
    let mut all = Vec::new();
    for i in 0..count as u32 {
        let base = m.mem().read_u32(iov + i * 8);
        let len = m.mem().read_u32(iov + i * 8 + 4);
        all.extend_from_slice(m.mem().bytes(base, len));
    }
    let r = super::posix::write_fd(m, fd, &all);
    m.ret_i32(r);
}

fn setvbuf(m: &mut Machine) {
    let (_f, _buf, mode, _size): (GuestPtr, GuestPtr, i32, u32) = m.args();
    if !(0..=2).contains(&mode) {
        super::set_errno(m, 22);
        m.ret_i32(-1);
        return;
    }
    m.ret_i32(0);
}

fn syslog(m: &mut Machine) {
    let (_prio, fmt, mut va): (i32, GuestPtr, VaList) = m.args();
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let mut out = super::printf::format(m, &f, &mut va, false);
    let name = exe_name(m);
    let mut line = format!("{name}[4242] ").into_bytes();
    line.append(&mut out);
    if line.last() != Some(&b'\n') {
        line.push(b'\n');
    }
    super::write_stderr(&line);
}

fn vm_page_size(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, 4096);
    p
}

fn vm_page_mask(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, 4095);
    p
}

fn file_lock_free(m: &Machine, f: GuestPtr, me: u32) -> bool {
    m.fw.libc.file_locks.get(&f).is_none_or(|(o, _)| *o == me)
}

fn take_file_lock(m: &mut Machine, f: GuestPtr, me: u32) {
    let e = m.fw.libc.file_locks.entry(f).or_insert((me, 0));
    e.1 += 1;
}

fn flockfile(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let me = crate::thread::current_id(m);
    if !crate::thread::wait_until(m, "a FILE lock", move |m| file_lock_free(m, f, me)) {
        return;
    }
    take_file_lock(m, f, me);
}

fn ftrylockfile(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let me = crate::thread::current_id(m);
    if file_lock_free(m, f, me) {
        take_file_lock(m, f, me);
        m.ret_i32(0);
    } else {
        m.ret_i32(-1);
    }
}

fn funlockfile(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let me = crate::thread::current_id(m);
    let done = match m.fw.libc.file_locks.get_mut(&f) {
        Some((o, d)) if *o == me => {
            *d -= 1;
            *d == 0
        }
        _ => false,
    };
    if done {
        m.fw.libc.file_locks.remove(&f);
    }
}

fn cmpdi2(m: &mut Machine) {
    let (a, b): (i64, i64) = m.args();
    m.ret_i32(match a.cmp(&b) {
        std::cmp::Ordering::Less => 0,
        std::cmp::Ordering::Equal => 1,
        std::cmp::Ordering::Greater => 2,
    });
}

fn ucmpdi2(m: &mut Machine) {
    let (a, b): (u64, u64) = m.args();
    m.ret_i32(match a.cmp(&b) {
        std::cmp::Ordering::Less => 0,
        std::cmp::Ordering::Equal => 1,
        std::cmp::Ordering::Greater => 2,
    });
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

fn spin_try(m: &mut Machine) {
    let (lock,): (GuestPtr,) = m.args();
    let free = m.mem().read_i32(lock) == 0;
    if free {
        m.mem_mut().write_u32(lock, 1);
    }
    m.ret_bool(free);
}

fn spin_lock(m: &mut Machine) {
    let (lock,): (GuestPtr,) = m.args();
    if !crate::thread::wait_until(m, "an OSSpinLock", move |m| m.mem().read_i32(lock) == 0) {
        return;
    }
    m.mem_mut().write_u32(lock, 1);
}

fn spin_unlock(m: &mut Machine) {
    let (lock,): (GuestPtr,) = m.args();
    m.mem_mut().write_u32(lock, 0);
}

fn test_and_change(m: &mut Machine, set: bool) {
    let (n, addr): (u32, GuestPtr) = m.args();
    let byte = addr + (n >> 3);
    let mask = 0x80u8 >> (n & 7);
    let old = m.mem().read_u8(byte);
    let new = if set { old | mask } else { old & !mask };
    m.mem_mut().write_u8(byte, new);
    m.ret_bool(old & mask != 0);
}

fn test_and_set(m: &mut Machine) {
    test_and_change(m, true);
}

fn test_and_clear(m: &mut Machine) {
    test_and_change(m, false);
}

fn asctime(m: &mut Machine) {
    let (tm,): (GuestPtr,) = m.args();
    let r = asctime_at(m, tm);
    m.ret_u32(r);
}

fn ctime(m: &mut Machine) {
    let (tp,): (GuestPtr,) = m.args();
    let t = m.mem().read_i32(tp) as i64;
    if m.fw.libc.static_tm == 0 {
        m.fw.libc.static_tm = m.alloc_static(44);
    }
    let tm = m.fw.libc.static_tm;
    super::time::fill_tm(m, tm, t);
    let r = asctime_at(m, tm);
    m.ret_u32(r);
}

fn asctime_at(m: &mut Machine, tm: GuestPtr) -> GuestPtr {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let f = |i: u32| m.mem().read_i32(tm + i * 4);
    let (sec, min, hour, mday, mon, year, wday) = (f(0), f(1), f(2), f(3), f(4), f(5), f(6));
    let s = format!(
        "{} {} {:2} {:02}:{:02}:{:02} {}\n",
        DAYS.get(wday as usize).copied().unwrap_or("???"),
        MONTHS.get(mon as usize).copied().unwrap_or("???"),
        mday,
        hour,
        min,
        sec,
        year + 1900
    );
    if m.fw.libc.asctime_buf == 0 {
        m.fw.libc.asctime_buf = m.alloc_static(64);
    }
    let buf = m.fw.libc.asctime_buf;
    let mut bytes = s.into_bytes();
    bytes.truncate(63);
    bytes.push(0);
    m.mem_mut().write_bytes(buf, &bytes);
    buf
}

fn cvt_out(m: &mut Machine, digits: String, decpt: i32, neg: bool, decpt_p: GuestPtr, sign_p: GuestPtr) {
    if m.fw.libc.cvt_buf == 0 {
        m.fw.libc.cvt_buf = m.alloc_static(400);
    }
    let buf = m.fw.libc.cvt_buf;
    let mut bytes = digits.into_bytes();
    bytes.truncate(399);
    bytes.push(0);
    m.mem_mut().write_bytes(buf, &bytes);
    if decpt_p != 0 {
        m.mem_mut().write_u32(decpt_p, decpt as u32);
    }
    if sign_p != 0 {
        m.mem_mut().write_u32(sign_p, neg as u32);
    }
    m.ret_u32(buf);
}

fn ecvt(m: &mut Machine) {
    let (v, ndigit, decpt_p, sign_p): (f64, i32, GuestPtr, GuestPtr) = m.args();
    let neg = v.is_sign_negative() && v != 0.0;
    let a = v.abs();
    let n = ndigit.clamp(1, 17) as usize;
    if a == 0.0 {
        cvt_out(m, "0".repeat(n), 1, neg, decpt_p, sign_p);
        return;
    }
    let e = format!("{:.*e}", n - 1, a);
    let (mant, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let exp: i32 = exp.parse().unwrap_or(0);
    cvt_out(m, digits, exp + 1, neg, decpt_p, sign_p);
}

fn fcvt(m: &mut Machine) {
    let (v, ndigit, decpt_p, sign_p): (f64, i32, GuestPtr, GuestPtr) = m.args();
    let neg = v.is_sign_negative() && v != 0.0;
    let s = format!("{:.*}", ndigit.clamp(0, 300) as usize, v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let int = int.trim_start_matches('0');
    let (digits, decpt) = if int.is_empty() {
        let lead = frac.len() - frac.trim_start_matches('0').len();
        (frac.trim_start_matches('0').to_string(), -(lead as i32))
    } else {
        (format!("{int}{frac}"), int.len() as i32)
    };
    let decpt = if digits.is_empty() { 0 } else { decpt };
    cvt_out(m, digits, decpt, neg, decpt_p, sign_p);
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

fn modff(m: &mut Machine) {
    let (x, ip): (f32, GuestPtr) = m.args();
    let i = x.trunc();
    if ip != 0 {
        m.mem_mut().write_u32(ip, i.to_bits());
    }
    let f = if x.is_infinite() { 0.0f32.copysign(x) } else { x - i };
    m.ret_f32(f);
}

fn div(m: &mut Machine) {
    let (ret, a, b): (GuestPtr, i32, i32) = m.args();
    if b == 0 {
        m.crash("div: division by zero");
    }
    m.mem_mut().write_u32(ret, a.wrapping_div(b) as u32);
    m.mem_mut().write_u32(ret + 4, a.wrapping_rem(b) as u32);
}

fn strhash_index(m: &Machine, table: GuestPtr, key: GuestPtr) -> u32 {
    let size = m.mem().read_u32(table).max(1);
    let h = m.mem().cstr_bytes(key).iter().fold(0u32, |h, b| (h << 1) ^ (h ^ *b as u32));
    h % size
}

fn strhash_find(m: &Machine, table: GuestPtr, key: GuestPtr) -> (GuestPtr, GuestPtr, GuestPtr) {
    let slot = m.mem().read_u32(table + 4) + strhash_index(m, table, key) * 4;
    let want = m.mem().cstr_bytes(key).to_vec();
    let mut prev = 0;
    let mut node = m.mem().read_u32(slot);
    while node != 0 {
        if m.mem().cstr_bytes(m.mem().read_u32(node)) == want.as_slice() {
            return (slot, prev, node);
        }
        prev = node;
        node = m.mem().read_u32(node + 8);
    }
    (slot, prev, 0)
}

fn hash_create(m: &mut Machine) {
    let (size,): (i32,) = m.args();
    if size < 0 {
        m.ret_u32(0);
        return;
    }
    let n = if size == 0 { 97 } else { size as u32 };
    let table = super::stdlib::guest_alloc(m, 8);
    let buckets = super::stdlib::guest_alloc(m, n * 4);
    m.mem_mut().fill(buckets, 0, n * 4);
    m.mem_mut().write_u32(table, n);
    m.mem_mut().write_u32(table + 4, buckets);
    m.ret_u32(table);
}

fn hash_search(m: &mut Machine) {
    let (table, key, datum, replace): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let (slot, _, node) = strhash_find(m, table, key);
    if node != 0 {
        if replace != 0 {
            let old = m.mem().read_u32(node + 4);
            m.call_guest(replace, &[old]);
            m.mem_mut().write_u32(node + 4, datum);
            m.ret_u32(0);
        } else {
            let r = m.mem().read_u32(node + 4);
            m.ret_u32(r);
        }
        return;
    }
    if datum == 0 {
        m.ret_u32(0);
        return;
    }
    let text = m.mem().cstr_bytes(key).to_vec();
    let copy = super::stdlib::guest_alloc(m, text.len() as u32 + 1);
    m.mem_mut().write_cstr(copy, &text);
    let node = super::stdlib::guest_alloc(m, 12);
    let head = m.mem().read_u32(slot);
    m.mem_mut().write_u32(node, copy);
    m.mem_mut().write_u32(node + 4, datum);
    m.mem_mut().write_u32(node + 8, head);
    m.mem_mut().write_u32(slot, node);
    m.ret_u32(node);
}

fn hash_destroy(m: &mut Machine) {
    let (table, key, nuke): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let (slot, prev, node) = strhash_find(m, table, key);
    if node == 0 {
        return;
    }
    let next = m.mem().read_u32(node + 8);
    m.mem_mut().write_u32(if prev == 0 { slot } else { prev + 8 }, next);
    if nuke != 0 {
        let (k, d) = (m.mem().read_u32(node), m.mem().read_u32(node + 4));
        m.call_guest(nuke, &[k, d]);
    }
    super::stdlib::free_ptr(m, node);
}

fn hash_traverse(m: &mut Machine) {
    let (table, func, arg): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if func == 0 {
        return;
    }
    let (size, buckets) = (m.mem().read_u32(table), m.mem().read_u32(table + 4));
    for i in 0..size {
        let mut node = m.mem().read_u32(buckets + i * 4);
        while node != 0 {
            let (k, d, next) = (m.mem().read_u32(node), m.mem().read_u32(node + 4), m.mem().read_u32(node + 8));
            if m.call_guest(func, &[k, d, arg]).0 == 0 {
                return;
            }
            node = next;
        }
    }
}

fn hash_purge(m: &mut Machine) {
    let (table, purge): (GuestPtr, GuestPtr) = m.args();
    let (size, buckets) = (m.mem().read_u32(table), m.mem().read_u32(table + 4));
    for i in 0..size {
        let mut node = m.mem().read_u32(buckets + i * 4);
        while node != 0 {
            let (k, d, next) = (m.mem().read_u32(node), m.mem().read_u32(node + 4), m.mem().read_u32(node + 8));
            if purge != 0 {
                m.call_guest(purge, &[k, d]);
            }
            super::stdlib::free_ptr(m, node);
            node = next;
        }
        m.mem_mut().write_u32(buckets + i * 4, 0);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_modff", modff),
    ("_hash_create", hash_create),
    ("_hash_search", hash_search),
    ("_hash_destroy", hash_destroy),
    ("_hash_traverse", hash_traverse),
    ("_hash_purge", hash_purge),
    ("_div", div),
    ("_asctime", asctime),
    ("_ctime", ctime),
    ("_ecvt", ecvt),
    ("_fcvt", fcvt),
    ("_swscanf", swscanf),
    ("_OSAtomicTestAndSet", test_and_set),
    ("_OSAtomicTestAndSetBarrier", test_and_set),
    ("_OSAtomicTestAndClear", test_and_clear),
    ("_OSAtomicTestAndClearBarrier", test_and_clear),
    ("_OSSpinLockTry", spin_try),
    ("_OSSpinLockLock", spin_lock),
    ("_OSSpinLockUnlock", spin_unlock),
    ("_wcschr", wcschr),
    ("_wcsrchr", wcsrchr),
    ("_wcsstr", wcsstr),
    ("_arc4random_buf", arc4random_buf),
    ("_basename", basename),
    ("_dirname", dirname),
    ("_res_9_init", res_init),
    ("_getprogname", getprogname),
    ("_gethostname", gethostname),
    ("__NSGetExecutablePath", ns_get_executable_path),
    ("_strcasestr", strcasestr),
    ("_strnstr", strnstr),
    ("_strtok_r", strtok_r),
    ("_strerror_r", strerror_r),
    ("_reallocf", reallocf),
    ("_rint", rint),
    ("_rintf", rintf),
    ("___exp10", exp10),
    ("___exp10f", exp10f),
    ("___isfinited", isfinited),
    ("___isnand", isnand),
    ("___isinfd", isinfd),
    ("___isnanf", isnanf),
    ("___isinff", isinff),
    ("___isfinitef", isfinitef),
    ("___sincos_stret", sincos_stret),
    ("___sincosf_stret", sincosf_stret),
    ("___vsnprintf_chk", vsnprintf_chk),
    ("_writev", writev),
    ("_setvbuf", setvbuf),
    ("_syslog", syslog),
    ("_flockfile", flockfile),
    ("___cmpdi2", cmpdi2),
    ("___ucmpdi2", ucmpdi2),
    ("_ftrylockfile", ftrylockfile),
    ("_funlockfile", funlockfile),
];

pub const DATA: &[(&str, DataFn)] = &[("_vm_page_size", vm_page_size), ("_vm_page_mask", vm_page_mask), ("__res", res_state_data)];

const RES_STATE_SIZE: u32 = 1024;

fn res_state(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.res_state == 0 {
        let p = m.alloc_static(RES_STATE_SIZE);
        m.mem_mut().fill(p, 0, RES_STATE_SIZE);
        m.fw.libc.res_state = p;
    }
    m.fw.libc.res_state
}

fn res_state_data(m: &mut Machine) -> GuestPtr {
    res_state(m)
}

fn res_init(m: &mut Machine) {
    let p = res_state(m);
    let mem = m.mem_mut();
    mem.fill(p, 0, RES_STATE_SIZE);
    mem.write_u32(p, 5);
    mem.write_u32(p + 4, 4);
    mem.write_u32(p + 8, 0x2c1);
    mem.write_u32(p + 12, 0);
    m.ret_i32(0);
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn strhash_insert_find_replace_destroy() {
        let mut b = Bench::new();
        assert_eq!(b.call_u32("_hash_create", &[u32::MAX]), 0);
        let t = b.call_u32("_hash_create", &[0]);
        assert_eq!(b.read_u32(t), 97);
        let k1 = b.cstr("alpha");
        let k2 = b.cstr("beta");
        assert_eq!(b.call_u32("_hash_search", &[t, k1, 0, 0]), 0);
        let n1 = b.call_u32("_hash_search", &[t, k1, 0x1111, 0]);
        assert_ne!(n1, 0);
        assert_ne!(b.read_u32(n1), k1);
        assert_eq!(b.read_cstr(b.read_u32(n1)), "alpha");
        b.call_u32("_hash_search", &[t, k2, 0x2222, 0]);
        let again = b.cstr("alpha");
        assert_eq!(b.call_u32("_hash_search", &[t, again, 0x9999, 0]), 0x1111);
        assert_eq!(b.call_u32("_hash_search", &[t, k2, 0, 0]), 0x2222);
        b.call_u32("_hash_destroy", &[t, k1, 0]);
        assert_eq!(b.call_u32("_hash_search", &[t, again, 0, 0]), 0);
        assert_eq!(b.call_u32("_hash_search", &[t, k2, 0, 0]), 0x2222);
        let small = b.call_u32("_hash_create", &[1]);
        for (i, k) in ["a", "b", "c"].iter().enumerate() {
            let p = b.cstr(k);
            b.call_u32("_hash_search", &[small, p, 10 + i as u32, 0]);
        }
        let kb = b.cstr("b");
        b.call_u32("_hash_destroy", &[small, kb, 0]);
        for (k, v) in [("a", 10), ("c", 12)] {
            let p = b.cstr(k);
            assert_eq!(b.call_u32("_hash_search", &[small, p, 0, 0]), v);
        }
        b.call_u32("_hash_purge", &[small, 0]);
        let ka = b.cstr("a");
        assert_eq!(b.call_u32("_hash_search", &[small, ka, 0, 0]), 0);
    }
}
