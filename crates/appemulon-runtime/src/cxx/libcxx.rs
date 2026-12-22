use super::except::{construct_with_message, throw_std};
use crate::frameworks::DataFn;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const NPOS: u32 = u32::MAX;

fn min_cap(w: u32) -> u32 {
    if w == 1 { 11 } else { 2 }
}

fn max_size(w: u32) -> u32 {
    0x7fff_ffef / w
}

fn short_data(s: GuestPtr, w: u32) -> GuestPtr {
    s + if w == 1 { 1 } else { 4 }
}

fn recommend(w: u32, n: u32) -> u32 {
    if n < min_cap(w) {
        return min_cap(w) - 1;
    }
    let a = if w == 1 { 16 } else { 4 };
    ((n + 1 + a - 1) & !(a - 1)) - 1
}

#[derive(Clone, Copy)]
struct Info {
    long: bool,
    size: u32,
    cap: u32,
    data: GuestPtr,
}

fn info(m: &Machine, s: GuestPtr, w: u32) -> Info {
    let b0 = m.mem().read_u8(s);
    if b0 & 1 == 0 {
        Info { long: false, size: (b0 >> 1) as u32, cap: min_cap(w) - 1, data: short_data(s, w) }
    } else {
        Info { long: true, size: m.mem().read_u32(s + 4), cap: (m.mem().read_u32(s) & !1) - 1, data: m.mem().read_u32(s + 8) }
    }
}

fn put_unit(m: &mut Machine, p: GuestPtr, w: u32, v: u32) {
    if w == 1 {
        m.mem_mut().write_u8(p, v as u8);
    } else {
        m.mem_mut().write_u32(p, v);
    }
}

fn get_unit(m: &Machine, p: GuestPtr, w: u32) -> u32 {
    if w == 1 { m.mem().read_u8(p) as u32 } else { m.mem().read_u32(p) }
}

fn set_size(m: &mut Machine, s: GuestPtr, w: u32, n: u32) {
    let i = info(m, s, w);
    if i.long {
        m.mem_mut().write_u32(s + 4, n);
    } else {
        m.mem_mut().write_u8(s, (n << 1) as u8);
    }
    put_unit(m, i.data + n * w, w, 0);
}

fn raw(m: &Machine, p: GuestPtr, n: u32, w: u32) -> Vec<u8> {
    if n == 0 {
        return Vec::new();
    }
    m.mem().bytes(p, n * w).to_vec()
}

fn unit_len(m: &Machine, p: GuestPtr, w: u32) -> u32 {
    if w == 1 {
        return m.mem().cstr_len(p);
    }
    let mut n = 0;
    while m.mem().read_u32(p + n * 4) != 0 {
        n += 1;
    }
    n
}

fn realloc(m: &mut Machine, s: GuestPtr, w: u32, new_cap: u32, keep: u32) {
    let i = info(m, s, w);
    let kept = raw(m, i.data, keep.min(i.size), w);
    if new_cap == min_cap(w) - 1 {
        if !i.long {
            return;
        }
        m.mem_mut().write_bytes(short_data(s, w), &kept);
        m.heap.free(i.data);
        m.mem_mut().write_u8(s, 0);
        return;
    }
    let p = m.heap.alloc((new_cap + 1) * w);
    m.mem_mut().write_bytes(p, &kept);
    if i.long {
        m.heap.free(i.data);
    }
    let mem = m.mem_mut();
    mem.write_u32(s, (new_cap + 1) | 1);
    mem.write_u32(s + 4, 0);
    mem.write_u32(s + 8, p);
}

fn length_error(m: &mut Machine) -> ! {
    throw_std(m, "St12length_error", "basic_string")
}

fn out_of_range(m: &mut Machine) -> ! {
    throw_std(m, "St12out_of_range", "basic_string")
}

fn to_string_i32(m: &mut Machine) {
    let (dest, v): (GuestPtr, i32) = m.args();
    construct(m, dest, v.to_string().as_bytes());
}

fn to_string_u32(m: &mut Machine) {
    let (dest, v): (GuestPtr, u32) = m.args();
    construct(m, dest, v.to_string().as_bytes());
}

fn to_string_i64(m: &mut Machine) {
    let (dest, v): (GuestPtr, i64) = m.args();
    construct(m, dest, v.to_string().as_bytes());
}

fn to_string_u64(m: &mut Machine) {
    let (dest, v): (GuestPtr, u64) = m.args();
    construct(m, dest, v.to_string().as_bytes());
}

fn to_string_f32(m: &mut Machine) {
    let (dest, v): (GuestPtr, f32) = m.args();
    construct(m, dest, format!("{:.6}", v as f64).as_bytes());
}

fn to_string_f64(m: &mut Machine) {
    let (dest, v): (GuestPtr, f64) = m.args();
    construct(m, dest, format!("{v:.6}").as_bytes());
}

fn construct_wide_text(m: &mut Machine, dest: GuestPtr, text: &str) {
    let units: Vec<u32> = text.chars().map(|c| c as u32).collect();
    construct_wide(m, dest, &units);
}

fn to_wstring_i32(m: &mut Machine) {
    let (dest, v): (GuestPtr, i32) = m.args();
    construct_wide_text(m, dest, &v.to_string());
}

fn to_wstring_u32(m: &mut Machine) {
    let (dest, v): (GuestPtr, u32) = m.args();
    construct_wide_text(m, dest, &v.to_string());
}

fn to_wstring_i64(m: &mut Machine) {
    let (dest, v): (GuestPtr, i64) = m.args();
    construct_wide_text(m, dest, &v.to_string());
}

fn to_wstring_u64(m: &mut Machine) {
    let (dest, v): (GuestPtr, u64) = m.args();
    construct_wide_text(m, dest, &v.to_string());
}

fn parse_unsigned(m: &mut Machine, s: GuestPtr, idx: GuestPtr, base: i32, max: u64, func: &str) -> u64 {
    let text = String::from_utf8_lossy(&contents(m, s)).into_owned();
    let trimmed = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let lead = text.len() - trimmed.len();
    let (neg, body) = match trimmed.as_bytes().first() {
        Some(b'-') => (true, &trimmed[1..]),
        Some(b'+') => (false, &trimmed[1..]),
        _ => (false, trimmed),
    };
    let sign_len = trimmed.len() - body.len();
    let lower = body.to_ascii_lowercase();
    let (radix, prefix) = match base {
        0 if lower.starts_with("0x") && lower[2..].chars().next().is_some_and(|c| c.is_ascii_hexdigit()) => (16, 2),
        0 if lower.starts_with('0') => (8, 0),
        0 => (10, 0),
        16 if lower.starts_with("0x") && lower[2..].chars().next().is_some_and(|c| c.is_ascii_hexdigit()) => (16, 2),
        b if (2..=36).contains(&b) => (b as u32, 0),
        _ => throw_std(m, "St16invalid_argument", func),
    };
    let digits: String = body[prefix..].chars().take_while(|c| c.is_digit(radix)).collect();
    if digits.is_empty() {
        throw_std(m, "St16invalid_argument", func);
    }
    let Some(v) = u64::from_str_radix(&digits, radix).ok().filter(|v| *v <= max) else {
        throw_std(m, "St12out_of_range", func);
    };
    if idx != 0 {
        m.mem_mut().write_u32(idx, (lead + sign_len + prefix + digits.len()) as u32);
    }
    if neg {
        v.wrapping_neg() & max
    } else {
        v
    }
}

fn stoul(m: &mut Machine) {
    let (s, idx, base): (GuestPtr, GuestPtr, i32) = m.args();
    let v = parse_unsigned(m, s, idx, base, u32::MAX as u64, "stoul");
    m.ret_u32(v as u32);
}

fn stoull(m: &mut Machine) {
    let (s, idx, base): (GuestPtr, GuestPtr, i32) = m.args();
    let v = parse_unsigned(m, s, idx, base, u64::MAX, "stoull");
    m.ret_u64(v);
}

fn replace_raw(m: &mut Machine, s: GuestPtr, w: u32, pos: u32, n1: u32, src: &[u8]) {
    let i = info(m, s, w);
    let n1 = n1.min(i.size - pos);
    let n2 = src.len() as u32 / w;
    let tail_start = pos + n1;
    let tail = raw(m, i.data + tail_start * w, i.size - tail_start, w);
    let new_size = i.size - n1 + n2;
    if new_size > max_size(w) {
        length_error(m);
    }
    if new_size > i.cap {
        let nc = recommend(w, new_size.max(i.cap.saturating_mul(2)).min(max_size(w)));
        realloc(m, s, w, nc, pos);
    }
    let d = info(m, s, w).data;
    m.mem_mut().write_bytes(d + pos * w, src);
    m.mem_mut().write_bytes(d + (pos + n2) * w, &tail);
    set_size(m, s, w, new_size);
}

fn init_raw(m: &mut Machine, s: GuestPtr, w: u32, src: &[u8], reserve: u32) {
    let n = src.len() as u32 / w;
    if n > max_size(w) || reserve > max_size(w) {
        length_error(m);
    }
    let cap = recommend(w, n.max(reserve));
    if cap == min_cap(w) - 1 {
        m.mem_mut().write_u8(s, 0);
    } else {
        let p = m.heap.alloc((cap + 1) * w);
        let mem = m.mem_mut();
        mem.write_u32(s, (cap + 1) | 1);
        mem.write_u32(s + 8, p);
    }
    let d = info(m, s, w).data;
    m.mem_mut().write_bytes(d, src);
    set_size(m, s, w, n);
}

fn repeat(w: u32, n: u32, c: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((n * w) as usize);
    for _ in 0..n {
        if w == 1 {
            v.push(c as u8);
        } else {
            v.extend_from_slice(&c.to_le_bytes());
        }
    }
    v
}

pub fn contents(m: &Machine, s: GuestPtr) -> Vec<u8> {
    let i = info(m, s, 1);
    raw(m, i.data, i.size, 1)
}

pub fn construct(m: &mut Machine, s: GuestPtr, bytes: &[u8]) {
    init_raw(m, s, 1, bytes, 0);
}

pub fn construct_wide(m: &mut Machine, s: GuestPtr, units: &[u32]) {
    let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
    init_raw(m, s, 4, &bytes, 0);
}

pub fn destroy(m: &mut Machine, s: GuestPtr) {
    let i = info(m, s, 1);
    if i.long {
        m.heap.free(i.data);
    }
}

fn concat_cstr_string(m: &mut Machine) {
    let (dest, lhs, rhs): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut bytes = m.mem().cstr_bytes(lhs).to_vec();
    bytes.extend_from_slice(&contents(m, rhs));
    construct(m, dest, &bytes);
}

fn s_find(m: &mut Machine, w: u32) {
    let (s, c, pos): (GuestPtr, u32, u32) = m.args();
    let i = info(m, s, w);
    let c = if w == 1 { c & 0xff } else { c };
    let mut r = NPOS;
    let mut k = pos;
    while k < i.size {
        if get_unit(m, i.data + k * w, w) == c {
            r = k;
            break;
        }
        k += 1;
    }
    m.ret_u32(r);
}

fn c_find_n(m: &mut Machine) {
    let (s, p, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let nd = m.mem().bytes(p, n).to_vec();
    let r = if pos as usize > hay.len() {
        NPOS
    } else if nd.is_empty() {
        pos
    } else {
        hay[pos as usize..].windows(nd.len()).position(|w| w == nd.as_slice()).map(|i| i as u32 + pos).unwrap_or(NPOS)
    };
    m.ret_u32(r);
}

fn c_rfind_n(m: &mut Machine) {
    let (s, p, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let nd = m.mem().bytes(p, n).to_vec();
    let r = if nd.len() > hay.len() {
        NPOS
    } else {
        let start = (pos as usize).min(hay.len() - nd.len());
        (0..=start).rev().find(|&i| hay[i..i + nd.len()] == nd[..]).map(|i| i as u32).unwrap_or(NPOS)
    };
    m.ret_u32(r);
}

fn c_find_first_of_n(m: &mut Machine) {
    let (s, p, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let set = m.mem().bytes(p, n).to_vec();
    let r = (pos as usize..hay.len()).find(|&i| set.contains(&hay[i])).map(|i| i as u32).unwrap_or(NPOS);
    m.ret_u32(r);
}

fn rs_get(m: &mut Machine) {
    let (_ret,): (GuestPtr,) = m.args();
}

fn rs_default_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn rs_default_call(m: &mut Machine) {
    let (_this,): (GuestPtr,) = m.args();
    let st = &mut m.fw.libc.arc4_state;
    *st = st.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *st;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    m.ret_u32(z as u32);
}

fn s_rfind(m: &mut Machine, w: u32) {
    let (s, c, pos): (GuestPtr, u32, u32) = m.args();
    let i = info(m, s, w);
    let c = if w == 1 { c & 0xff } else { c };
    let mut r = NPOS;
    if i.size > 0 {
        let mut k = if pos < i.size { pos + 1 } else { i.size };
        while k > 0 {
            k -= 1;
            if get_unit(m, i.data + k * w, w) == c {
                r = k;
                break;
            }
        }
    }
    m.ret_u32(r);
}

fn compare_units(m: &Machine, a: GuestPtr, an: u32, b: GuestPtr, bn: u32, w: u32) -> i32 {
    for k in 0..an.min(bn) {
        let x = get_unit(m, a + k * w, w);
        let y = get_unit(m, b + k * w, w);
        if x != y {
            return if (w == 4 && (x as i32) < (y as i32)) || (w == 1 && x < y) { -1 } else { 1 };
        }
    }
    match an.cmp(&bn) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

fn s_compare_cstr(m: &mut Machine, w: u32) {
    let (s, p): (GuestPtr, GuestPtr) = m.args();
    let i = info(m, s, w);
    let n = unit_len(m, p, w);
    let r = compare_units(m, i.data, i.size, p, n, w);
    m.ret_i32(r);
}

fn s_compare_sub_cstr(m: &mut Machine, w: u32) {
    let (s, pos, n1, p): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let i = info(m, s, w);
    if pos > i.size {
        out_of_range(m);
    }
    let n1 = n1.min(i.size - pos);
    let n = unit_len(m, p, w);
    let r = compare_units(m, i.data + pos * w, n1, p, n, w);
    m.ret_i32(r);
}

fn s_compare_sub_buf(m: &mut Machine, w: u32) {
    let (s, pos, n1, p, n2): (GuestPtr, u32, u32, GuestPtr, u32) = m.args();
    let i = info(m, s, w);
    if pos > i.size {
        out_of_range(m);
    }
    let n1 = n1.min(i.size - pos);
    let r = compare_units(m, i.data + pos * w, n1, p, n2, w);
    m.ret_i32(r);
}

fn s_copy(m: &mut Machine, w: u32) {
    let (s, dest, n, pos): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let i = info(m, s, w);
    if pos > i.size {
        out_of_range(m);
    }
    let len = n.min(i.size - pos);
    let units = raw(m, i.data + pos * w, len, w);
    m.mem_mut().write_bytes(dest, &units);
    m.ret_u32(len);
}

fn c_at(m: &mut Machine) {
    let (s, n): (GuestPtr, u32) = m.args();
    let i = info(m, s, 1);
    if n >= i.size {
        out_of_range(m);
    }
    m.ret_u32(i.data + n);
}

fn c_compare_sub_sub(m: &mut Machine) {
    let (s, pos, n1, o, pos2, n2): (GuestPtr, u32, u32, GuestPtr, u32, u32) = m.args();
    let a = info(m, s, 1);
    let b = info(m, o, 1);
    if pos > a.size || pos2 > b.size {
        out_of_range(m);
    }
    let n1 = n1.min(a.size - pos);
    let n2 = n2.min(b.size - pos2);
    let r = compare_units(m, a.data + pos, n1, b.data + pos2, n2, 1);
    m.ret_i32(r);
}

fn s_erase(m: &mut Machine, w: u32) {
    let (s, pos, n): (GuestPtr, u32, u32) = m.args();
    let i = info(m, s, w);
    if pos > i.size {
        out_of_range(m);
    }
    replace_raw(m, s, w, pos, n, &[]);
    m.ret_u32(s);
}

fn s_init_ptr_len(m: &mut Machine, w: u32) {
    let (s, p, n): (GuestPtr, GuestPtr, u32) = m.args();
    if n > max_size(w) {
        length_error(m);
    }
    let src = raw(m, p, n, w);
    init_raw(m, s, w, &src, 0);
}

fn s_init_ptr_len_reserve(m: &mut Machine, w: u32) {
    let (s, p, n, res): (GuestPtr, GuestPtr, u32, u32) = m.args();
    if res > max_size(w) {
        length_error(m);
    }
    let src = raw(m, p, n, w);
    init_raw(m, s, w, &src, res);
}

fn s_init_fill(m: &mut Machine, w: u32) {
    let (s, n, c): (GuestPtr, u32, u32) = m.args();
    if n > max_size(w) {
        length_error(m);
    }
    let src = repeat(w, n, c);
    init_raw(m, s, w, &src, 0);
}

fn s_append_cstr(m: &mut Machine, w: u32) {
    let (s, p): (GuestPtr, GuestPtr) = m.args();
    let n = unit_len(m, p, w);
    let src = raw(m, p, n, w);
    let size = info(m, s, w).size;
    replace_raw(m, s, w, size, 0, &src);
    m.ret_u32(s);
}

fn s_append_ptr_len(m: &mut Machine, w: u32) {
    let (s, p, n): (GuestPtr, GuestPtr, u32) = m.args();
    let src = raw(m, p, n, w);
    let size = info(m, s, w).size;
    replace_raw(m, s, w, size, 0, &src);
    m.ret_u32(s);
}

fn s_append_fill(m: &mut Machine, w: u32) {
    let (s, n, c): (GuestPtr, u32, u32) = m.args();
    let src = repeat(w, n, c);
    let size = info(m, s, w).size;
    replace_raw(m, s, w, size, 0, &src);
    m.ret_u32(s);
}

fn s_assign_cstr(m: &mut Machine, w: u32) {
    let (s, p): (GuestPtr, GuestPtr) = m.args();
    let n = unit_len(m, p, w);
    let src = raw(m, p, n, w);
    replace_raw(m, s, w, 0, NPOS, &src);
    m.ret_u32(s);
}

fn s_assign_ptr_len(m: &mut Machine, w: u32) {
    let (s, p, n): (GuestPtr, GuestPtr, u32) = m.args();
    let src = raw(m, p, n, w);
    replace_raw(m, s, w, 0, NPOS, &src);
    m.ret_u32(s);
}

fn s_assign_sub(m: &mut Machine, w: u32) {
    let (s, other, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let o = info(m, other, w);
    if pos > o.size {
        out_of_range(m);
    }
    let src = raw(m, o.data + pos * w, n.min(o.size - pos), w);
    replace_raw(m, s, w, 0, NPOS, &src);
    m.ret_u32(s);
}

fn s_append_sub(m: &mut Machine, w: u32) {
    let (s, other, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let o = info(m, other, w);
    if pos > o.size {
        out_of_range(m);
    }
    let src = raw(m, o.data + pos * w, n.min(o.size - pos), w);
    let size = info(m, s, w).size;
    replace_raw(m, s, w, size, 0, &src);
    m.ret_u32(s);
}

fn s_assign_fill(m: &mut Machine, w: u32) {
    let (s, n, c): (GuestPtr, u32, u32) = m.args();
    let src = repeat(w, n, c);
    replace_raw(m, s, w, 0, NPOS, &src);
    m.ret_u32(s);
}

fn s_insert_iter(m: &mut Machine, w: u32) {
    let (s, it, c): (GuestPtr, GuestPtr, u32) = m.args();
    let i = info(m, s, w);
    let pos = (it - i.data) / w;
    let src = repeat(w, 1, c);
    replace_raw(m, s, w, pos, 0, &src);
    let d = info(m, s, w).data;
    m.ret_u32(d + pos * w);
}

fn s_insert_cstr(m: &mut Machine, w: u32) {
    let (s, pos, p): (GuestPtr, u32, GuestPtr) = m.args();
    if pos > info(m, s, w).size {
        out_of_range(m);
    }
    let n = unit_len(m, p, w);
    let src = raw(m, p, n, w);
    replace_raw(m, s, w, pos, 0, &src);
    m.ret_u32(s);
}

fn s_insert_ptr_len(m: &mut Machine, w: u32) {
    let (s, pos, p, n): (GuestPtr, u32, GuestPtr, u32) = m.args();
    if pos > info(m, s, w).size {
        out_of_range(m);
    }
    let src = raw(m, p, n, w);
    replace_raw(m, s, w, pos, 0, &src);
    m.ret_u32(s);
}

fn s_insert_fill(m: &mut Machine, w: u32) {
    let (s, pos, n, c): (GuestPtr, u32, u32, u32) = m.args();
    if pos > info(m, s, w).size {
        out_of_range(m);
    }
    let src = repeat(w, n, c);
    replace_raw(m, s, w, pos, 0, &src);
    m.ret_u32(s);
}

fn s_resize(m: &mut Machine, w: u32) {
    let (s, n, c): (GuestPtr, u32, u32) = m.args();
    let size = info(m, s, w).size;
    if n > size {
        let src = repeat(w, n - size, c);
        replace_raw(m, s, w, size, 0, &src);
    } else {
        set_size(m, s, w, n);
    }
}

fn s_replace_cstr(m: &mut Machine, w: u32) {
    let (s, pos, n1, p): (GuestPtr, u32, u32, GuestPtr) = m.args();
    if pos > info(m, s, w).size {
        out_of_range(m);
    }
    let n = unit_len(m, p, w);
    let src = raw(m, p, n, w);
    replace_raw(m, s, w, pos, n1, &src);
    m.ret_u32(s);
}

fn s_replace_ptr_len(m: &mut Machine, w: u32) {
    let (s, pos, n1, p, n2): (GuestPtr, u32, u32, GuestPtr, u32) = m.args();
    if pos > info(m, s, w).size {
        out_of_range(m);
    }
    let src = raw(m, p, n2, w);
    replace_raw(m, s, w, pos, n1, &src);
    m.ret_u32(s);
}

fn s_reserve(m: &mut Machine, w: u32) {
    let (s, n): (GuestPtr, u32) = m.args();
    if n > max_size(w) {
        length_error(m);
    }
    let i = info(m, s, w);
    let target = recommend(w, n.max(i.size));
    if target != i.cap {
        realloc(m, s, w, target, i.size);
        set_size(m, s, w, i.size);
    }
}

fn s_grow_by(m: &mut Machine, w: u32) {
    let (s, old_cap, delta, old_sz, n_copy, n_del, n_add): (GuestPtr, u32, u32, u32, u32, u32, u32) = m.args();
    let ms = max_size(w);
    if delta > ms - old_cap - 1 {
        length_error(m);
    }
    let i = info(m, s, w);
    let cap = if old_cap < ms / 2 - 16 { recommend(w, (old_cap + delta).max(2 * old_cap)) } else { ms - 1 };
    let p = m.heap.alloc((cap + 1) * w);
    let head = raw(m, i.data, n_copy, w);
    m.mem_mut().write_bytes(p, &head);
    let sec = old_sz - n_del - n_copy;
    let tail = raw(m, i.data + (n_copy + n_del) * w, sec, w);
    m.mem_mut().write_bytes(p + (n_copy + n_add) * w, &tail);
    if old_cap + 1 != min_cap(w) {
        m.heap.free(i.data);
    }
    let mem = m.mem_mut();
    mem.write_u32(s, (cap + 1) | 1);
    mem.write_u32(s + 8, p);
}

fn s_push_back(m: &mut Machine, w: u32) {
    let (s, c): (GuestPtr, u32) = m.args();
    let i = info(m, s, w);
    if i.size < i.cap {
        put_unit(m, i.data + i.size * w, w, c);
        set_size(m, s, w, i.size + 1);
    } else {
        let src = repeat(w, 1, c);
        replace_raw(m, s, w, i.size, 0, &src);
    }
}

fn s_copy_ctor(m: &mut Machine, w: u32) {
    let (s, other): (GuestPtr, GuestPtr) = m.args();
    let o = info(m, other, w);
    if o.long {
        let src = raw(m, o.data, o.size, w);
        init_raw(m, s, w, &src, 0);
    } else {
        let b = m.mem().bytes(other, 12).to_vec();
        m.mem_mut().write_bytes(s, &b);
    }
    m.ret_u32(s);
}

fn s_sub_ctor(m: &mut Machine, w: u32) {
    let (s, other, pos, n, _alloc): (GuestPtr, GuestPtr, u32, u32, GuestPtr) = m.args();
    let o = info(m, other, w);
    if pos > o.size {
        out_of_range(m);
    }
    let src = raw(m, o.data + pos * w, n.min(o.size - pos), w);
    init_raw(m, s, w, &src, 0);
    m.ret_u32(s);
}

fn s_dtor(m: &mut Machine, w: u32) {
    let (s,): (GuestPtr,) = m.args();
    let i = info(m, s, w);
    if i.long {
        m.heap.free(i.data);
    }
    m.ret_u32(s);
}

fn s_assign_op(m: &mut Machine, w: u32) {
    let (s, other): (GuestPtr, GuestPtr) = m.args();
    if s != other {
        let o = info(m, other, w);
        let src = raw(m, o.data, o.size, w);
        replace_raw(m, s, w, 0, NPOS, &src);
    }
    m.ret_u32(s);
}

fn s_assign_char_op(m: &mut Machine, w: u32) {
    let (s, c): (GuestPtr, u32) = m.args();
    let src = repeat(w, 1, c);
    replace_raw(m, s, w, 0, NPOS, &src);
    m.ret_u32(s);
}

macro_rules! narrow {
    ($c:ident, $f:ident) => {
        fn $c(m: &mut Machine) {
            $f(m, 1)
        }
    };
}

macro_rules! both {
    ($c:ident, $w:ident, $f:ident) => {
        fn $c(m: &mut Machine) {
            $f(m, 1)
        }
        fn $w(m: &mut Machine) {
            $f(m, 4)
        }
    };
}

both!(c_find, w_find, s_find);
both!(c_rfind, w_rfind, s_rfind);
both!(c_compare_cstr, w_compare_cstr, s_compare_cstr);
narrow!(c_compare_sub_cstr, s_compare_sub_cstr);
both!(c_compare_sub_buf, w_compare_sub_buf, s_compare_sub_buf);
narrow!(c_copy, s_copy);
both!(c_erase, w_erase, s_erase);
both!(c_init_ptr_len, w_init_ptr_len, s_init_ptr_len);
both!(c_init_ptr_len_reserve, w_init_ptr_len_reserve, s_init_ptr_len_reserve);
both!(c_init_fill, w_init_fill, s_init_fill);
both!(c_append_cstr, w_append_cstr, s_append_cstr);
both!(c_append_ptr_len, w_append_ptr_len, s_append_ptr_len);
narrow!(c_append_fill, s_append_fill);
both!(c_assign_cstr, w_assign_cstr, s_assign_cstr);
narrow!(c_assign_ptr_len, s_assign_ptr_len);
narrow!(c_assign_sub, s_assign_sub);
narrow!(c_append_sub, s_append_sub);
narrow!(c_assign_fill, s_assign_fill);
narrow!(c_insert_iter, s_insert_iter);
both!(c_insert_cstr, w_insert_cstr, s_insert_cstr);
narrow!(c_insert_ptr_len, s_insert_ptr_len);
narrow!(c_insert_fill, s_insert_fill);
both!(c_resize, w_resize, s_resize);
both!(c_replace_cstr, w_replace_cstr, s_replace_cstr);
narrow!(c_replace_ptr_len, s_replace_ptr_len);
both!(c_reserve, w_reserve, s_reserve);
narrow!(c_grow_by, s_grow_by);
both!(c_push_back, w_push_back, s_push_back);
both!(c_copy_ctor, w_copy_ctor, s_copy_ctor);
both!(c_sub_ctor, w_sub_ctor, s_sub_ctor);
both!(c_dtor, w_dtor, s_dtor);
both!(c_assign_op, w_assign_op, s_assign_op);
narrow!(c_assign_char_op, s_assign_char_op);

fn vector_throw_length(m: &mut Machine) {
    throw_std(m, "St12length_error", "vector")
}

fn vector_throw_range(m: &mut Machine) {
    throw_std(m, "St12out_of_range", "vector")
}

fn string_throw_out_of_range(m: &mut Machine) {
    out_of_range(m)
}

fn string_throw_length(m: &mut Machine) {
    length_error(m)
}

fn runtime_error_from_string(m: &mut Machine) {
    let (this, s): (GuestPtr, GuestPtr) = m.args();
    let text = contents(m, s);
    construct_with_message(m, this, "St13runtime_error", &text);
    m.ret_u32(this);
}

fn next_prime(m: &mut Machine) {
    let (n,): (u32,) = m.args();
    if n > 0xffff_fffb {
        throw_std(m, "St14overflow_error", "__next_prime overflow");
    }
    let is_prime = |v: u32| {
        if v < 2 {
            return false;
        }
        if v < 4 {
            return true;
        }
        if v.is_multiple_of(2) {
            return false;
        }
        let mut d = 3u64;
        while d * d <= v as u64 {
            if (v as u64).is_multiple_of(d) {
                return false;
            }
            d += 2;
        }
        true
    };
    let mut v = n.max(2);
    while !is_prime(v) {
        v += 1;
    }
    m.ret_u32(v);
}

fn random_device_ctor(m: &mut Machine) {
    let (this, token): (GuestPtr, GuestPtr) = m.args();
    let name = String::from_utf8_lossy(&contents(m, token)).to_string();
    if name != "/dev/urandom" && name != "/dev/random" {
        m.crash(&format!("std::random_device with token \"{name}\" is not implemented (only /dev/urandom and /dev/random)"));
    }
    m.mem_mut().write_u32(this, 0);
    m.ret_u32(this);
}

fn random_device_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn random_device_call(m: &mut Machine) {
    let r = crate::libc::stdlib::arc4_next(m);
    m.ret_u32(r);
}

const SW_SHARED: u32 = 4;
const SW_WEAK: u32 = 8;

fn sw_vcall(m: &mut Machine, this: GuestPtr, slot: u32) {
    let vptr = m.mem().read_u32(this);
    let f = m.mem().read_u32(vptr + slot * 4);
    m.call_guest(f, &[this]);
}

fn sw_add_shared(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let v = m.mem().read_i32(this + SW_SHARED);
    m.mem_mut().write_u32(this + SW_SHARED, v.wrapping_add(1) as u32);
}

fn sw_add_weak(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let v = m.mem().read_i32(this + SW_WEAK);
    m.mem_mut().write_u32(this + SW_WEAK, v.wrapping_add(1) as u32);
}

fn release_weak(m: &mut Machine, this: GuestPtr) {
    let v = m.mem().read_i32(this + SW_WEAK).wrapping_sub(1);
    m.mem_mut().write_u32(this + SW_WEAK, v as u32);
    if v == -1 {
        sw_vcall(m, this, 4);
    }
}

fn sw_release_weak(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    release_weak(m, this);
}

fn sw_release_shared(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let v = m.mem().read_i32(this + SW_SHARED).wrapping_sub(1);
    m.mem_mut().write_u32(this + SW_SHARED, v as u32);
    if v == -1 {
        sw_vcall(m, this, 2);
        release_weak(m, this);
    }
}

fn sc_release_shared(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let v = m.mem().read_i32(this + SW_SHARED).wrapping_sub(1);
    m.mem_mut().write_u32(this + SW_SHARED, v as u32);
    if v == -1 {
        sw_vcall(m, this, 2);
    }
    m.ret_bool(v == -1);
}

fn call_once(m: &mut Machine) {
    let (flag, arg, func): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if m.mem().read_u32(flag) == u32::MAX {
        return;
    }
    if m.mem().read_u32(flag) == 1 {
        if !crate::thread::wait_until(m, "a std::call_once that another thread is running", move |m| m.mem().read_u32(flag) != 1) {
            return;
        }
        if m.mem().read_u32(flag) == u32::MAX {
            return;
        }
    }
    m.mem_mut().write_u32(flag, 1);
    m.call_guest(func, &[arg]);
    m.mem_mut().write_u32(flag, u32::MAX);
}

fn sw_lock(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let v = m.mem().read_i32(this + SW_SHARED);
    if v == -1 {
        m.ret_u32(0);
        return;
    }
    m.mem_mut().write_u32(this + SW_SHARED, (v + 1) as u32);
    m.ret_u32(this);
}

fn sw_get_deleter(m: &mut Machine) {
    m.ret_u32(0);
}

fn align(m: &mut Machine) {
    let (alignment, size, ptr_ref, space_ref): (u32, u32, GuestPtr, GuestPtr) = m.args();
    let space = m.mem().read_u32(space_ref);
    let mut r = 0;
    if size <= space {
        let p = m.mem().read_u32(ptr_ref);
        let aligned = p.wrapping_add(alignment.wrapping_sub(1)) & alignment.wrapping_neg();
        let d = aligned.wrapping_sub(p);
        if d <= space - size {
            r = aligned;
            m.mem_mut().write_u32(ptr_ref, aligned);
            m.mem_mut().write_u32(space_ref, space - d);
        }
    }
    m.ret_u32(r);
}

fn sw_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn ti_shared_weak_count(m: &mut Machine) -> GuestPtr {
    super::except::type_info(m, "NSt3__119__shared_weak_countE")
}

fn ti_bad_weak_ptr(m: &mut Machine) -> GuestPtr {
    super::except::type_info(m, "NSt3__112bad_weak_ptrE")
}

fn bad_weak_ptr_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn bad_weak_ptr_dtor_deleting(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.heap.free(this);
}

fn bad_weak_ptr_what(m: &mut Machine) {
    let p = m.alloc_static_cstr("bad_weak_ptr");
    m.ret_u32(p);
}

fn vt_bad_weak_ptr(m: &mut Machine) -> GuestPtr {
    if let Some(v) = m.fw.cxx.except.vtables.get("vt.bad_weak_ptr") {
        return *v;
    }
    let ti = ti_bad_weak_ptr(m);
    let d1 = crate::dyld::host_fn_trampoline(m, "std::bad_weak_ptr::~bad_weak_ptr()", bad_weak_ptr_dtor);
    let d0 = crate::dyld::host_fn_trampoline(m, "std::bad_weak_ptr::~bad_weak_ptr() deleting", bad_weak_ptr_dtor_deleting);
    let what = crate::dyld::host_fn_trampoline(m, "std::bad_weak_ptr::what()", bad_weak_ptr_what);
    let p = m.alloc_static(20);
    let mem = m.mem_mut();
    mem.write_u32(p, 0);
    mem.write_u32(p + 4, ti);
    mem.write_u32(p + 8, d1);
    mem.write_u32(p + 12, d0);
    mem.write_u32(p + 16, what);
    m.fw.cxx.except.vtables.insert("vt.bad_weak_ptr", p);
    p
}

fn mutex_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    crate::libc::sync::forget_mutex(m, this);
    m.ret_u32(this);
}

fn mutex_lock(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    crate::dyld::tail_call(m, "_pthread_mutex_lock", &[this]);
}

fn mutex_unlock(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    crate::dyld::tail_call(m, "_pthread_mutex_unlock", &[this]);
}

fn recursive_mutex_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    crate::libc::sync::init_mutex(m, this, true);
    m.ret_u32(this);
}

fn mutex_try_lock(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let r = crate::libc::sync::trylock_now(m, this) == 0;
    m.ret_bool(r);
}

fn cond_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    crate::libc::sync::forget_cond(m, this);
    m.ret_u32(this);
}

fn cond_notify_one(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    crate::dyld::tail_call(m, "_pthread_cond_signal", &[this]);
}

fn cond_notify_all(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    crate::dyld::tail_call(m, "_pthread_cond_broadcast", &[this]);
}

fn cond_wait(m: &mut Machine) {
    let (this, lock): (GuestPtr, GuestPtr) = m.args();
    let mutex = m.mem().read_u32(lock);
    if mutex == 0 || m.mem().read_u8(lock + 4) == 0 {
        m.crash("std::condition_variable::wait with a unique_lock that does not own its mutex");
    }
    crate::dyld::tail_call(m, "_pthread_cond_wait", &[this, mutex]);
}

fn cond_do_timed_wait(m: &mut Machine) {
    let (this, lock, nanos): (GuestPtr, GuestPtr, i64) = m.args();
    let mutex = m.mem().read_u32(lock);
    if mutex == 0 || m.mem().read_u8(lock + 4) == 0 {
        m.crash("std::condition_variable::wait_until with a unique_lock that does not own its mutex");
    }
    crate::libc::sync::cond_wait_until_unix(m, this, mutex, nanos as f64 / 1e9);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNSt3__15mutexD1Ev", mutex_dtor),
    ("__ZNSt3__15mutexD2Ev", mutex_dtor),
    ("__ZNSt3__15mutex4lockEv", mutex_lock),
    ("__ZNSt3__15mutex6unlockEv", mutex_unlock),
    ("__ZNSt3__15mutex8try_lockEv", mutex_try_lock),
    ("__ZNSt3__115recursive_mutexC1Ev", recursive_mutex_ctor),
    ("__ZNSt3__115recursive_mutexC2Ev", recursive_mutex_ctor),
    ("__ZNSt3__115recursive_mutexD1Ev", mutex_dtor),
    ("__ZNSt3__115recursive_mutexD2Ev", mutex_dtor),
    ("__ZNSt3__115recursive_mutex4lockEv", mutex_lock),
    ("__ZNSt3__115recursive_mutex6unlockEv", mutex_unlock),
    ("__ZNSt3__115recursive_mutex8try_lockEv", mutex_try_lock),
    ("__ZNSt3__118condition_variableD1Ev", cond_dtor),
    ("__ZNSt3__118condition_variableD2Ev", cond_dtor),
    ("__ZNSt3__118condition_variable10notify_oneEv", cond_notify_one),
    ("__ZNSt3__118condition_variable10notify_allEv", cond_notify_all),
    ("__ZNSt3__118condition_variable4waitERNS_11unique_lockINS_5mutexEEE", cond_wait),
    ("__ZNSt3__118condition_variable15__do_timed_waitERNS_11unique_lockINS_5mutexEEENS_6chrono10time_pointINS5_12system_clockENS5_8durationIxNS_5ratioILx1ELx1000000000EEEEEEE", cond_do_timed_wait),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE4findEcm", c_find),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE4findEPKcmm", c_find_n),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE13find_first_ofEPKcmm", c_find_first_of_n),
    ("__ZNSt3__18__rs_getEv", rs_get),
    ("__ZNSt3__112__rs_defaultD1Ev", rs_default_dtor),
    ("__ZNSt3__112__rs_defaultclEv", rs_default_call),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE5rfindEcm", c_rfind),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE5rfindEPKcmm", c_rfind_n),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE7compareEPKc", c_compare_cstr),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE7compareEmmPKc", c_compare_sub_cstr),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE7compareEmmPKcm", c_compare_sub_buf),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE7compareEmmRKS5_mm", c_compare_sub_sub),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE2atEm", c_at),
    ("__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE4copyEPcmm", c_copy),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE5eraseEmm", c_erase),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6__initEPKcm", c_init_ptr_len),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6__initEPKcmm", c_init_ptr_len_reserve),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6__initEmc", c_init_fill),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6appendEPKc", c_append_cstr),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6appendEPKcm", c_append_ptr_len),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6appendEmc", c_append_fill),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6assignEPKc", c_assign_cstr),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6assignEPKcm", c_assign_ptr_len),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6assignERKS5_mm", c_assign_sub),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6appendERKS5_mm", c_append_sub),
    ("__ZNSt3__19to_stringEi", to_string_i32),
    ("__ZNSt3__19to_stringEl", to_string_i32),
    ("__ZNSt3__19to_stringEj", to_string_u32),
    ("__ZNSt3__19to_stringEm", to_string_u32),
    ("__ZNSt3__19to_stringEx", to_string_i64),
    ("__ZNSt3__19to_stringEy", to_string_u64),
    ("__ZNSt3__19to_stringEf", to_string_f32),
    ("__ZNSt3__19to_stringEd", to_string_f64),
    ("__ZNSt3__19to_stringEe", to_string_f64),
    ("__ZNSt3__110to_wstringEi", to_wstring_i32),
    ("__ZNSt3__110to_wstringEl", to_wstring_i32),
    ("__ZNSt3__110to_wstringEj", to_wstring_u32),
    ("__ZNSt3__110to_wstringEm", to_wstring_u32),
    ("__ZNSt3__110to_wstringEx", to_wstring_i64),
    ("__ZNSt3__110to_wstringEy", to_wstring_u64),
    ("__ZNSt3__15stoulERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEEPmi", stoul),
    ("__ZNSt3__16stoullERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEEPmi", stoull),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6assignEmc", c_assign_fill),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6insertENS_11__wrap_iterIPKcEEc", c_insert_iter),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6insertEmPKc", c_insert_cstr),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6insertEmPKcm", c_insert_ptr_len),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6insertEmmc", c_insert_fill),
    ("__ZNSt3__16chrono12system_clock3nowEv", system_clock_now),
    ("__ZNSt3__16chrono12system_clock11from_time_tEl", system_clock_from_time_t),
    ("__ZNSt3__16chrono12system_clock9to_time_tERKNS0_10time_pointIS1_NS0_8durationIxNS_5ratioILx1ELx1000000EEEEEEE", system_clock_to_time_t),
    ("__ZNSt3__16chrono12steady_clock3nowEv", steady_clock_now),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE6resizeEmc", c_resize),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE7replaceEmmPKc", c_replace_cstr),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE7replaceEmmPKcm", c_replace_ptr_len),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE7reserveEm", c_reserve),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE9__grow_byEmmmmmm", c_grow_by),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE9push_backEc", c_push_back),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEC1ERKS5_", c_copy_ctor),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEC2ERKS5_", c_copy_ctor),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEC1ERKS5_mmRKS4_", c_sub_ctor),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEC2ERKS5_mmRKS4_", c_sub_ctor),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEED1Ev", c_dtor),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEED2Ev", c_dtor),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEaSERKS5_", c_assign_op),
    ("__ZNSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEaSEc", c_assign_char_op),
    ("__ZNKSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE4findEwm", w_find),
    ("__ZNKSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE5rfindEwm", w_rfind),
    ("__ZNKSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE7compareEPKw", w_compare_cstr),
    ("__ZNKSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE7compareEmmPKwm", w_compare_sub_buf),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE5eraseEmm", w_erase),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE6__initEPKwm", w_init_ptr_len),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE6__initEPKwmm", w_init_ptr_len_reserve),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE6__initEmw", w_init_fill),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE6appendEPKw", w_append_cstr),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE6appendEPKwm", w_append_ptr_len),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE6assignEPKw", w_assign_cstr),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE6insertEmPKw", w_insert_cstr),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE7replaceEmmPKw", w_replace_cstr),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE6resizeEmw", w_resize),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE7reserveEm", w_reserve),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE9push_backEw", w_push_back),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEC1ERKS5_", w_copy_ctor),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEC2ERKS5_", w_copy_ctor),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEC1ERKS5_mmRKS4_", w_sub_ctor),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEC2ERKS5_mmRKS4_", w_sub_ctor),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEED1Ev", w_dtor),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEED2Ev", w_dtor),
    ("__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEaSERKS5_", w_assign_op),
    ("__ZNKSt3__120__vector_base_commonILb1EE20__throw_length_errorEv", vector_throw_length),
    ("__ZNKSt3__120__vector_base_commonILb1EE20__throw_out_of_rangeEv", vector_throw_range),
    ("__ZNKSt3__121__basic_string_commonILb1EE20__throw_length_errorEv", string_throw_length),
    ("__ZNKSt3__121__basic_string_commonILb1EE20__throw_out_of_rangeEv", string_throw_out_of_range),
    ("__ZNSt13runtime_errorC1ERKNSt3__112basic_stringIcNS0_11char_traitsIcEENS0_9allocatorIcEEEE", runtime_error_from_string),
    ("__ZNSt13runtime_errorC2ERKNSt3__112basic_stringIcNS0_11char_traitsIcEENS0_9allocatorIcEEEE", runtime_error_from_string),
    ("__ZNSt3__112__next_primeEm", next_prime),
    ("__ZNSt3__113random_deviceC1ERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE", random_device_ctor),
    ("__ZNSt3__113random_deviceD1Ev", random_device_dtor),
    ("__ZNSt3__113random_deviceclEv", random_device_call),
    ("__ZNSt3__119__shared_weak_count10__add_weakEv", sw_add_weak),
    ("__ZNSt3__119__shared_weak_count12__add_sharedEv", sw_add_shared),
    ("__ZNSt3__119__shared_weak_count14__release_weakEv", sw_release_weak),
    ("__ZNSt3__119__shared_weak_count16__release_sharedEv", sw_release_shared),
    ("__ZNSt3__119__shared_weak_count4lockEv", sw_lock),
    ("__ZNSt3__119__shared_weak_countD2Ev", sw_dtor),
    ("__ZNSt3__114__shared_count12__add_sharedEv", sw_add_shared),
    ("__ZNSt3__114__shared_count16__release_sharedEv", sc_release_shared),
    ("__ZNSt3__114__shared_countD2Ev", sw_dtor),
    ("__ZNSt3__15alignEmmRPvRm", align),
    ("__ZNSt3__111__call_onceERVmPvPFvS2_E", call_once),
    ("__ZNKSt3__119__shared_weak_count13__get_deleterERKSt9type_info", sw_get_deleter),
    ("__ZNSt3__112bad_weak_ptrD1Ev", bad_weak_ptr_dtor),
    ("__ZNSt3__112bad_weak_ptrD2Ev", bad_weak_ptr_dtor),
    ("__ZNSt3__1plIcNS_11char_traitsIcEENS_9allocatorIcEEEENS_12basic_stringIT_T0_T1_EEPKS6_RKS9_", concat_cstr_string),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("__ZTINSt3__119__shared_weak_countE", ti_shared_weak_count),
    ("__ZTINSt3__112bad_weak_ptrE", ti_bad_weak_ptr),
    ("__ZTVNSt3__112bad_weak_ptrE", vt_bad_weak_ptr),
];

fn system_clock_now(m: &mut Machine) {
    let (dest,): (GuestPtr,) = m.args();
    let micros = (crate::clock::unix_now() * 1e6) as i64;
    m.mem_mut().write_u64(dest, micros as u64);
}

fn system_clock_from_time_t(m: &mut Machine) {
    let (dest, t): (GuestPtr, i32) = m.args();
    m.mem_mut().write_u64(dest, (t as i64 * 1_000_000) as u64);
}

fn system_clock_to_time_t(m: &mut Machine) {
    let (tp,): (GuestPtr,) = m.args();
    let micros = m.mem().read_u64(tp) as i64;
    m.ret_i32(micros.div_euclid(1_000_000) as i32);
}

fn steady_clock_now(m: &mut Machine) {
    let (dest,): (GuestPtr,) = m.args();
    let nanos = (m.now_seconds() * 1e9) as i64;
    m.mem_mut().write_u64(dest, nanos as u64);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    const NARROW: &str = "__ZNKSt3__112basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEE";
    const WIDE: &str = "__ZNSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE";
    const WIDE_CONST: &str = "__ZNKSt3__112basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEE";

    fn wide_units(text: &str) -> Vec<u32> {
        text.chars().map(|c| c as u32).collect()
    }

    fn wide_text(b: &Bench, s: GuestPtr) -> String {
        let i = info(&b.m, s, 4);
        raw(&b.m, i.data, i.size, 4).chunks(4).map(|c| char::from_u32(u32::from_le_bytes([c[0], c[1], c[2], c[3]])).unwrap_or('?')).collect()
    }

    #[test]
    fn string_copy_and_wide_compare_resize_to_wstring() {
        let mut b = Bench::new();
        let s = b.alloc(12);
        construct(&mut b.m, s, b"hello world");
        let buf = b.alloc(16);
        b.m.mem_mut().fill(buf, 0, 16);
        let copy = format!("{NARROW}4copyEPcmm");
        assert_eq!(b.call_u32(&copy, &[s, buf, 5, 6]), 5);
        assert_eq!(b.read(buf, 6), b"world\0".to_vec());
        assert_eq!(b.call_u32(&copy, &[s, buf, 100, 9]), 2);
        assert_eq!(b.read(buf, 2), b"ld".to_vec());
        assert_eq!(b.call_u32(&copy, &[s, buf, 4, 11]), 0);
        let w = b.alloc(12);
        construct_wide(&mut b.m, w, &wide_units("abcdef"));
        let needle: Vec<u8> = wide_units("cdx").iter().flat_map(|u| u.to_le_bytes()).collect();
        let needle = b.bytes(&needle);
        let compare = format!("{WIDE_CONST}7compareEmmPKwm");
        assert_eq!(b.call_u32(&compare, &[w, 2, 2, needle, 2]) as i32, 0);
        assert_eq!(b.call_u32(&compare, &[w, 2, 3, needle, 3]) as i32, -1);
        assert_eq!(b.call_u32(&compare, &[w, 4, 10, needle, 1]) as i32, 1);
        assert_eq!(b.call_u32(&compare, &[w, 1, 10, needle, 0]) as i32, 1);
        let resize = format!("{WIDE}6resizeEmw");
        b.call_u32(&resize, &[w, 14, 'z' as u32]);
        assert_eq!(wide_text(&b, w), "abcdefzzzzzzzz");
        b.call_u32(&resize, &[w, 3, 0]);
        assert_eq!(wide_text(&b, w), "abc");
        let t = b.alloc(12);
        b.call_u32("__ZNSt3__110to_wstringEj", &[t, 4_000_000_000]);
        assert_eq!(wide_text(&b, t), "4000000000");
        b.call_u32("__ZNSt3__110to_wstringEi", &[t, (-7i32) as u32]);
        assert_eq!(wide_text(&b, t), "-7");
    }

    #[test]
    fn align_moves_pointer_forward_within_space() {
        let mut b = Bench::new();
        let ptr = b.alloc(4);
        let space = b.alloc(4);
        b.m.mem_mut().write_u32(ptr, 0x1001);
        b.m.mem_mut().write_u32(space, 64);
        assert_eq!(b.call_u32("__ZNSt3__15alignEmmRPvRm", &[16, 8, ptr, space]), 0x1010);
        assert_eq!(b.read_u32(ptr), 0x1010);
        assert_eq!(b.read_u32(space), 49);
        assert_eq!(b.call_u32("__ZNSt3__15alignEmmRPvRm", &[16, 60, ptr, space]), 0);
        assert_eq!(b.call_u32("__ZNSt3__15alignEmmRPvRm", &[64, 40, ptr, space]), 0);
        assert_eq!(b.read_u32(ptr), 0x1010);
        assert_eq!(b.read_u32(space), 49);
        assert_eq!(b.call_u32("__ZNSt3__15alignEmmRPvRm", &[8, 49, ptr, space]), 0x1010);
        assert_eq!(b.read_u32(space), 49);
    }
}
