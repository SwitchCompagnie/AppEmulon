use super::parse_float_prefix;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const LARGE_THRESHOLD: u32 = 15 * 1024;

pub fn guest_alloc(m: &mut Machine, size: u32) -> GuestPtr {
    let p = m.heap.alloc(size);
    if size > LARGE_THRESHOLD {
        let cap = m.heap.capacity_of(p).unwrap_or(size);
        m.mem_mut().fill(p, 0, cap);
    }
    p
}

fn malloc(m: &mut Machine) {
    let (size,): (u32,) = m.args();
    let p = guest_alloc(m, size);
    m.ret_u32(p);
}

fn calloc(m: &mut Machine) {
    let (n, size): (u32, u32) = m.args();
    let total = n
        .checked_mul(size)
        .unwrap_or_else(|| m.crash("calloc size overflow"));
    let p = m.heap.alloc(total);
    m.mem_mut().fill(p, 0, total.max(1));
    m.ret_u32(p);
}

pub fn realloc_ptr(m: &mut Machine, p: GuestPtr, size: u32) -> GuestPtr {
    if p == 0 {
        return guest_alloc(m, size);
    }
    let cap = m
        .heap
        .capacity_of(p)
        .unwrap_or_else(|| m.crash(&format!("realloc of invalid pointer {p:#x}")));
    if size <= cap {
        return p;
    }
    let np = guest_alloc(m, size);
    m.mem_mut().copy_within(p, np, cap);
    m.heap.free(p);
    np
}

fn realloc(m: &mut Machine) {
    let (p, size): (GuestPtr, u32) = m.args();
    let r = realloc_ptr(m, p, size);
    m.ret_u32(r);
}

pub fn free_ptr(m: &mut Machine, p: GuestPtr) {
    release_block(m, p, "free");
}

pub fn release_block(m: &mut Machine, p: GuestPtr, what: &str) {
    if p != 0 && !m.fw.libc.mach.protected.is_empty() {
        let n = m.heap.capacity_of(p).unwrap_or(0);
        super::mach::restore_protection(m, p, n);
    }
    if p == 0 || m.heap.free(p) {
        return;
    }
    if m.heap.was_issued(p) {
        let name = crate::uikit::app::display_name(m);
        crate::libc::write_stderr(format!("{name}({}) malloc: *** error for object {p:#x}: pointer being freed was not allocated
", std::process::id()).as_bytes());
        return;
    }
    m.crash(&format!("{what} of invalid pointer {p:#x}"));
}

fn free(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    free_ptr(m, p);
}

fn malloc_size(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let r = m.heap.capacity_of(p).unwrap_or(0);
    m.ret_u32(r);
}

fn zone_size(m: &mut Machine) {
    let (_zone, p): (GuestPtr, GuestPtr) = m.args();
    let r = m.heap.capacity_of(p).unwrap_or(0);
    m.ret_u32(r);
}

fn zone_record(m: &mut Machine, zone: GuestPtr, p: GuestPtr) -> GuestPtr {
    if p != 0 {
        if let Some(set) = m.fw.libc.zones.get_mut(&zone) {
            set.insert(p);
        }
    }
    p
}

fn zone_forget(m: &mut Machine, zone: GuestPtr, p: GuestPtr) {
    if let Some(set) = m.fw.libc.zones.get_mut(&zone) {
        set.remove(&p);
    }
}

fn zone_malloc(m: &mut Machine) {
    let (zone, size): (GuestPtr, u32) = m.args();
    let p = guest_alloc(m, size);
    let p = zone_record(m, zone, p);
    m.ret_u32(p);
}

fn zone_calloc(m: &mut Machine) {
    let (zone, n, size): (GuestPtr, u32, u32) = m.args();
    let total = n.checked_mul(size).unwrap_or_else(|| m.crash("malloc_zone_calloc size overflow"));
    let p = m.heap.alloc(total);
    m.mem_mut().fill(p, 0, total.max(1));
    let p = zone_record(m, zone, p);
    m.ret_u32(p);
}

fn zone_valloc(m: &mut Machine) {
    let (zone, size): (GuestPtr, u32) = m.args();
    let p = guest_alloc(m, size.max(1).div_ceil(0x1000) * 0x1000);
    let p = zone_record(m, zone, p);
    m.ret_u32(p);
}

fn zone_free(m: &mut Machine) {
    let (zone, p): (GuestPtr, GuestPtr) = m.args();
    zone_forget(m, zone, p);
    free_ptr(m, p);
}

fn zone_realloc(m: &mut Machine) {
    let (zone, p, size): (GuestPtr, GuestPtr, u32) = m.args();
    zone_forget(m, zone, p);
    let r = realloc_ptr(m, p, size);
    let r = zone_record(m, zone, r);
    m.ret_u32(r);
}

fn zone_destroy(m: &mut Machine) {
    let (zone,): (GuestPtr,) = m.args();
    let Some(ptrs) = m.fw.libc.zones.remove(&zone) else {
        m.crash("malloc_destroy_zone on the default malloc zone");
    };
    for p in ptrs {
        free_ptr(m, p);
    }
}

fn zone_memalign(m: &mut Machine) {
    let (zone, align, size): (GuestPtr, u32, u32) = m.args();
    let p = if align > 16 { guest_alloc(m, size.max(align).next_power_of_two().max(0x1000)) } else { guest_alloc(m, size) };
    let p = zone_record(m, zone, p);
    m.ret_u32(p);
}

fn zone_free_definite(m: &mut Machine) {
    let (zone, p, _size): (GuestPtr, GuestPtr, u32) = m.args();
    zone_forget(m, zone, p);
    free_ptr(m, p);
}

fn build_zone(m: &mut Machine, name: &str) -> GuestPtr {
    let z = m.alloc_static(64);
    m.mem_mut().fill(z, 0, 64);
    let t = crate::dyld::host_fn_trampoline;
    let fns: [(u32, GuestPtr); 9] = [
        (8, t(m, "<malloc zone size>", zone_size)),
        (12, t(m, "<malloc zone malloc>", zone_malloc)),
        (16, t(m, "<malloc zone calloc>", zone_calloc)),
        (20, t(m, "<malloc zone valloc>", zone_valloc)),
        (24, t(m, "<malloc zone free>", zone_free)),
        (28, t(m, "<malloc zone realloc>", zone_realloc)),
        (32, t(m, "<malloc zone destroy>", zone_destroy)),
        (56, t(m, "<malloc zone memalign>", zone_memalign)),
        (60, t(m, "<malloc zone free definite size>", zone_free_definite)),
    ];
    for (off, f) in fns {
        m.mem_mut().write_u32(z + off, f);
    }
    let name = m.alloc_static_cstr(name);
    m.mem_mut().write_u32(z + 36, name);
    m.mem_mut().write_u32(z + 52, 6);
    z
}

fn malloc_default_zone(m: &mut Machine) {
    if m.fw.libc.default_zone == 0 {
        let z = build_zone(m, "DefaultMallocZone");
        m.fw.libc.default_zone = z;
    }
    let r = m.fw.libc.default_zone;
    m.ret_u32(r);
}

fn malloc_create_zone(m: &mut Machine) {
    let (_start, _flags): (u32, u32) = m.args();
    let z = build_zone(m, "");
    m.mem_mut().write_u32(z + 36, 0);
    m.fw.libc.zones.insert(z, std::collections::HashSet::new());
    m.ret_u32(z);
}

fn jump_to_zone_fn(m: &mut Machine, offset: u32, what: &str) {
    let zone = m.cpu.reg(0);
    if zone == 0 {
        m.crash(&format!("{what} on a NULL malloc zone"));
    }
    let f = m.mem().read_u32(zone + offset);
    if f == 0 {
        m.crash(&format!("{what} on a malloc zone without that function"));
    }
    m.cpu.set_pc_with_thumb(f);
}

macro_rules! zone_call {
    ($name:ident, $off:expr, $what:expr) => {
        fn $name(m: &mut Machine) {
            jump_to_zone_fn(m, $off, $what);
        }
    };
}

zone_call!(zone_call_malloc, 12, "malloc_zone_malloc");
zone_call!(zone_call_calloc, 16, "malloc_zone_calloc");
zone_call!(zone_call_valloc, 20, "malloc_zone_valloc");
zone_call!(zone_call_free, 24, "malloc_zone_free");
zone_call!(zone_call_realloc, 28, "malloc_zone_realloc");
zone_call!(zone_call_destroy, 32, "malloc_destroy_zone");
zone_call!(zone_call_memalign, 56, "malloc_zone_memalign");

fn keymgr_lock(m: &mut Machine, key: u32) -> bool {
    let me = crate::thread::current_id(m);
    let owner = m.fw.libc.keymgr.get(&key).and_then(|e| e.1);
    if owner.is_some_and(|o| o != me) && !crate::thread::wait_until(m, "a keymgr process-wide pointer lock", move |m| m.fw.libc.keymgr.get(&key).and_then(|e| e.1).is_none()) {
        return false;
    }
    m.fw.libc.keymgr.entry(key).or_insert((0, None)).1 = Some(me);
    true
}

fn keymgr_get_and_lock(m: &mut Machine) {
    let (key,): (u32,) = m.args();
    if !keymgr_lock(m, key) {
        return;
    }
    let r = m.fw.libc.keymgr.get(&key).map(|e| e.0).unwrap_or(0);
    m.ret_u32(r);
}

fn keymgr_get_and_lock_2(m: &mut Machine) {
    let (key, out): (u32, GuestPtr) = m.args();
    if !keymgr_lock(m, key) {
        return;
    }
    let r = m.fw.libc.keymgr.get(&key).map(|e| e.0).unwrap_or(0);
    if out != 0 {
        m.mem_mut().write_u32(out, r);
    }
    m.ret_i32(0);
}

fn keymgr_set_and_unlock(m: &mut Machine) {
    let (key, ptr): (u32, GuestPtr) = m.args();
    m.fw.libc.keymgr.insert(key, (ptr, None));
    m.ret_i32(0);
}

fn keymgr_unlock(m: &mut Machine) {
    let (key,): (u32,) = m.args();
    if let Some(e) = m.fw.libc.keymgr.get_mut(&key) {
        e.1 = None;
    }
    m.ret_i32(0);
}

fn valloc(m: &mut Machine) {
    let (size,): (u32,) = m.args();
    let p = guest_alloc(m, size.max(1).next_multiple_of(0x1000));
    m.ret_u32(p);
}

fn posix_memalign(m: &mut Machine) {
    let (out, align, size): (GuestPtr, u32, u32) = m.args();
    if align > 16 {
        let p = guest_alloc(m, size.max(align).next_power_of_two().max(0x1000));
        m.mem_mut().write_u32(out, p);
    } else {
        let p = guest_alloc(m, size);
        m.mem_mut().write_u32(out, p);
    }
    m.ret_i32(0);
}

fn parse_int_prefix(s: &[u8], base: u32) -> (i128, usize, bool) {
    let mut i = 0;
    while i < s.len() && s[i].is_ascii_whitespace() {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let mut base = base;
    if (base == 0 || base == 16)
        && i + 1 < s.len()
        && s[i] == b'0'
        && (s[i + 1] == b'x' || s[i + 1] == b'X')
        && i + 2 < s.len()
        && (s[i + 2] as char).is_ascii_hexdigit()
    {
        i += 2;
        base = 16;
    } else if base == 0 {
        base = if i < s.len() && s[i] == b'0' { 8 } else { 10 };
    }
    let start = i;
    let mut v: i128 = 0;
    let mut overflow = false;
    while i < s.len() {
        let Some(d) = (s[i] as char).to_digit(base) else {
            break;
        };
        v = v * base as i128 + d as i128;
        if v > u64::MAX as i128 {
            overflow = true;
            v = u64::MAX as i128;
        }
        i += 1;
    }
    if i == start {
        return (0, 0, false);
    }
    (if neg { -v } else { v }, i, overflow)
}

fn string_at(m: &Machine, p: GuestPtr) -> Vec<u8> {
    m.mem().cstr_bytes(p).to_vec()
}

fn store_end(m: &mut Machine, endptr: GuestPtr, s: GuestPtr, n: usize) {
    if endptr != 0 {
        m.mem_mut().write_u32(endptr, s + n as u32);
    }
}

fn atoi(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let (v, _, _) = parse_int_prefix(&string_at(m, s), 10);
    m.ret_i32(v as i64 as i32);
}

fn atoll(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let (v, _, _) = parse_int_prefix(&string_at(m, s), 10);
    m.ret_u64(v as i64 as u64);
}

fn atof(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let (v, _) = parse_float_prefix(&string_at(m, s));
    m.ret_f64(v);
}

fn strtod(m: &mut Machine) {
    let (s, end): (GuestPtr, GuestPtr) = m.args();
    let (v, n) = parse_float_prefix(&string_at(m, s));
    store_end(m, end, s, n);
    m.ret_f64(v);
}

fn strtof(m: &mut Machine) {
    let (s, end): (GuestPtr, GuestPtr) = m.args();
    let (v, n) = parse_float_prefix(&string_at(m, s));
    store_end(m, end, s, n);
    m.ret_f32(v as f32);
}

fn strtol(m: &mut Machine) {
    let (s, end, base): (GuestPtr, GuestPtr, u32) = m.args();
    let (v, n, _) = parse_int_prefix(&string_at(m, s), base);
    store_end(m, end, s, n);
    let clamped = v.clamp(i32::MIN as i128, i32::MAX as i128);
    if clamped != v {
        super::set_errno(m, 34);
    }
    m.ret_i32(clamped as i32);
}

fn strtoul(m: &mut Machine) {
    let (s, end, base): (GuestPtr, GuestPtr, u32) = m.args();
    let (v, n, _) = parse_int_prefix(&string_at(m, s), base);
    store_end(m, end, s, n);
    let r = if v > u32::MAX as i128 {
        super::set_errno(m, 34);
        u32::MAX
    } else {
        v as i64 as u32
    };
    m.ret_u32(r);
}

fn strtoll(m: &mut Machine) {
    let (s, end, base): (GuestPtr, GuestPtr, u32) = m.args();
    let (v, n, _) = parse_int_prefix(&string_at(m, s), base);
    store_end(m, end, s, n);
    m.ret_u64(v.clamp(i64::MIN as i128, i64::MAX as i128) as i64 as u64);
}

fn strtoull(m: &mut Machine) {
    let (s, end, base): (GuestPtr, GuestPtr, u32) = m.args();
    let (v, n, _) = parse_int_prefix(&string_at(m, s), base);
    store_end(m, end, s, n);
    m.ret_u64(v as i64 as u64);
}

pub trait SortAccess {
    fn compare(&mut self, a: GuestPtr, b: GuestPtr) -> i32;
    fn copy(&mut self, src: GuestPtr, dst: GuestPtr, n: u32);
}

struct GuestSort<'a> {
    m: &'a mut Machine,
    cmp: GuestPtr,
}

impl SortAccess for GuestSort<'_> {
    fn compare(&mut self, a: GuestPtr, b: GuestPtr) -> i32 {
        self.m.call_guest(self.cmp, &[a, b]).0 as i32
    }

    fn copy(&mut self, src: GuestPtr, dst: GuestPtr, n: u32) {
        self.m.mem_mut().copy_within(src, dst, n);
    }
}

fn qsort(m: &mut Machine) {
    let (base, n, size, cmp): (GuestPtr, u32, u32, GuestPtr) = m.args();
    if n < 2 || size == 0 {
        return;
    }
    let tmp = m.heap.alloc(size);
    let pivot = m.heap.alloc(size);
    sort_range(&mut GuestSort { m: &mut *m, cmp }, base, 0, n as i64 - 1, size, tmp, pivot);
    m.heap.free(tmp);
    m.heap.free(pivot);
}

pub fn sort_range<S: SortAccess>(s: &mut S, base: GuestPtr, lo: i64, hi: i64, size: u32, tmp: GuestPtr, pivot: GuestPtr) {
    let mut lo = lo;
    let mut hi = hi;
    while lo < hi {
        if hi - lo < 12 {
            for i in (lo + 1)..=hi {
                let mut j = i;
                while j > lo {
                    let a = base + (j as u32 - 1) * size;
                    let b = base + j as u32 * size;
                    if s.compare(a, b) <= 0 {
                        break;
                    }
                    s.copy(a, tmp, size);
                    s.copy(b, a, size);
                    s.copy(tmp, b, size);
                    j -= 1;
                }
            }
            return;
        }
        let mid = lo + (hi - lo) / 2;
        s.copy(base + mid as u32 * size, pivot, size);
        let mut i = lo;
        let mut j = hi;
        while i <= j {
            while s.compare(base + i as u32 * size, pivot) < 0 {
                i += 1;
            }
            while s.compare(base + j as u32 * size, pivot) > 0 {
                j -= 1;
            }
            if i <= j {
                let a = base + i as u32 * size;
                let b = base + j as u32 * size;
                if a != b {
                    s.copy(a, tmp, size);
                    s.copy(b, a, size);
                    s.copy(tmp, b, size);
                }
                i += 1;
                j -= 1;
            }
        }
        if j - lo < hi - i {
            sort_range(s, base, lo, j, size, tmp, pivot);
            lo = i;
        } else {
            sort_range(s, base, i, hi, size, tmp, pivot);
            hi = j;
        }
    }
}

fn bsearch(m: &mut Machine) {
    let (key, base, n, size, cmp): (GuestPtr, GuestPtr, u32, u32, GuestPtr) = m.args();
    let mut lo = 0u32;
    let mut hi = n;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let p = base + mid * size;
        let c = m.call_guest(cmp, &[key, p]).0 as i32;
        if c == 0 {
            m.ret_u32(p);
            return;
        }
        if c < 0 {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    m.ret_u32(0);
}

fn rand_r(m: &mut Machine) {
    let (ctx,): (GuestPtr,) = m.args();
    let mut v = m.mem().read_u32(ctx) as i64;
    if v == 0 {
        v = 123459876;
    }
    let hi = v / 127773;
    let lo = v % 127773;
    let mut x = 16807 * lo - 2836 * hi;
    if x < 0 {
        x += 0x7fff_ffff;
    }
    m.mem_mut().write_u32(ctx, x as u32);
    m.ret_u32((x % 0x8000_0000) as u32);
}

fn srand(m: &mut Machine) {
    let (seed,): (u32,) = m.args();
    super::set_rand_seed(m, seed);
}

pub fn arc4_next(m: &mut Machine) -> u32 {
    let s = &mut m.fw.libc.arc4_state;
    if *s == 0 {
        *s = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15)
            | 1;
    }
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    (*s >> 16) as u32
}

fn arc4random(m: &mut Machine) {
    let r = arc4_next(m);
    m.ret_u32(r);
}

fn arc4random_uniform(m: &mut Machine) {
    let (bound,): (u32,) = m.args();
    if bound < 2 {
        m.ret_u32(0);
        return;
    }
    let min = bound.wrapping_neg() % bound;
    loop {
        let r = arc4_next(m);
        if r >= min {
            m.ret_u32(r % bound);
            return;
        }
    }
}

fn getenv(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let key = m.mem().cstr(name);
    let mut p = m.fw.libc.environ;
    while p != 0 {
        let entry = m.mem().read_u32(p);
        if entry == 0 {
            break;
        }
        let s = m.mem().cstr(entry);
        if let Some(v) = s.strip_prefix(&format!("{key}=")) {
            let off = entry + (s.len() - v.len()) as u32;
            m.ret_u32(off);
            return;
        }
        p += 4;
    }
    if let Some(v) = m.fw.libc.env.get(&key) {
        let v = *v;
        m.ret_u32(v);
        return;
    }
    m.ret_u32(0);
}

fn setenv(m: &mut Machine) {
    let (name, value, _overwrite): (GuestPtr, GuestPtr, i32) = m.args();
    let key = m.mem().cstr(name);
    let val = m.mem().cstr(value);
    let p = m.heap.alloc(val.len() as u32 + 1);
    m.mem_mut().write_cstr(p, val.as_bytes());
    m.fw.libc.env.insert(key, p);
    m.ret_i32(0);
}

fn abs(m: &mut Machine) {
    let (v,): (i32,) = m.args();
    m.ret_i32(v.wrapping_abs());
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_malloc", malloc),
    ("_calloc", calloc),
    ("_realloc", realloc),
    ("_free", free),
    ("_malloc_size", malloc_size),
    ("_malloc_default_zone", malloc_default_zone),
    ("_malloc_create_zone", malloc_create_zone),
    ("_malloc_zone_malloc", zone_call_malloc),
    ("_malloc_zone_calloc", zone_call_calloc),
    ("_malloc_zone_valloc", zone_call_valloc),
    ("_malloc_zone_free", zone_call_free),
    ("_malloc_zone_realloc", zone_call_realloc),
    ("_malloc_zone_memalign", zone_call_memalign),
    ("_malloc_destroy_zone", zone_call_destroy),
    ("__keymgr_get_and_lock_processwide_ptr", keymgr_get_and_lock),
    ("__keymgr_get_and_lock_processwide_ptr_2", keymgr_get_and_lock_2),
    ("__keymgr_set_and_unlock_processwide_ptr", keymgr_set_and_unlock),
    ("__keymgr_unlock_processwide_ptr", keymgr_unlock),
    ("_posix_memalign", posix_memalign),
    ("_valloc", valloc),
    ("_atoi", atoi),
    ("_atol", atoi),
    ("_atoll", atoll),
    ("_atof", atof),
    ("_strtod", strtod),
    ("_strtod_l", strtod),
    ("_strtof", strtof),
    ("_strtol", strtol),
    ("_strtoul", strtoul),
    ("_strtoll", strtoll),
    ("_strtoull", strtoull),
    ("_strtoq", strtoll),
    ("_strtouq", strtoull),
    ("_qsort", qsort),
    ("_bsearch", bsearch),
    ("_srand", srand),
    ("_rand_r", rand_r),
    ("_srandom", srand),
    ("_arc4random", arc4random),
    ("_arc4random_uniform", arc4random_uniform),
    ("_getenv", getenv),
    ("_setenv", setenv),
    ("_abs", abs),
    ("_labs", abs),
];
