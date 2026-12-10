use super::parse_float_prefix;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use super::posix::Fd;
use super::set_errno;
use super::posix::alloc_fd;
use super::wchar::read_wide;
use super::wchar::wide_to_string;
use super::libgen::basename_of;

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

fn default_zone(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.default_zone == 0 {
        let z = build_zone(m, "DefaultMallocZone");
        m.fw.libc.default_zone = z;
    }
    m.fw.libc.default_zone
}

fn malloc_default_zone(m: &mut Machine) {
    let r = default_zone(m);
    m.ret_u32(r);
}

fn ns_zone_malloc(m: &mut Machine) {
    let (_zone, size): (GuestPtr, u32) = m.args();
    crate::dyld::tail_call(m, "_malloc", &[size]);
}

fn malloc_zone_from_ptr(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let owner = m.fw.libc.zones.iter().find(|(_, set)| set.contains(&p)).map(|(z, _)| *z);
    let r = match owner {
        Some(z) => z,
        None if p != 0 && m.heap.is_live(p) => default_zone(m),
        None => 0,
    };
    m.ret_u32(r);
}

fn malloc_zone_statistics(m: &mut Machine) {
    let (zone, stats): (GuestPtr, GuestPtr) = m.args();
    let (blocks, used, allocated) = match m.fw.libc.zones.get(&zone) {
        Some(set) => {
            let used: u64 = set.iter().map(|p| m.heap.capacity_of(*p).unwrap_or(0) as u64).sum();
            (set.len() as u64, used, used)
        }
        None => (m.heap.used_blocks(), m.heap.used_bytes(), m.heap.issued_bytes()),
    };
    let mem = m.mem_mut();
    mem.write_u32(stats, blocks as u32);
    mem.write_u32(stats + 4, used as u32);
    mem.write_u32(stats + 8, allocated.max(used) as u32);
    mem.write_u32(stats + 12, allocated.max(used) as u32);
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

fn gcvt(m: &mut Machine) {
    let (v, digits, buf): (f64, i32, GuestPtr) = m.args();
    let s = crate::foundation::number::format_g(v, digits.clamp(1, 17) as usize);
    m.mem_mut().write_cstr(buf, s.as_bytes());
    m.ret_u32(buf);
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

struct BlockSort<'a> {
    m: &'a mut Machine,
    block: GuestPtr,
    invoke: GuestPtr,
}

impl SortAccess for BlockSort<'_> {
    fn compare(&mut self, a: GuestPtr, b: GuestPtr) -> i32 {
        self.m.call_guest(self.invoke, &[self.block, a, b]).0 as i32
    }

    fn copy(&mut self, src: GuestPtr, dst: GuestPtr, n: u32) {
        self.m.mem_mut().copy_within(src, dst, n);
    }
}

fn qsort_b(m: &mut Machine) {
    let (base, n, size, block): (GuestPtr, u32, u32, GuestPtr) = m.args();
    if n < 2 || size == 0 {
        return;
    }
    let invoke = m.mem().read_u32(block + 12);
    let tmp = m.heap.alloc(size);
    let pivot = m.heap.alloc(size);
    sort_range(&mut BlockSort { m: &mut *m, block, invoke }, base, 0, n as i64 - 1, size, tmp, pivot);
    m.heap.free(tmp);
    m.heap.free(pivot);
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
            while i < hi && s.compare(base + i as u32 * size, pivot) < 0 {
                i += 1;
            }
            while j > lo && s.compare(base + j as u32 * size, pivot) > 0 {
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

pub fn environ_cell(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.environ_cell == 0 {
        m.fw.libc.environ_cell = m.alloc_static(4);
        publish_environ(m);
    }
    m.fw.libc.environ_cell
}

pub fn publish_environ(m: &mut Machine) {
    let cell = m.fw.libc.environ_cell;
    if cell != 0 {
        let v = m.fw.libc.environ;
        m.mem_mut().write_u32(cell, v);
    }
}

fn current_environ(m: &mut Machine) -> GuestPtr {
    let cell = m.fw.libc.environ_cell;
    if cell != 0 {
        m.fw.libc.environ = m.mem().read_u32(cell);
    }
    m.fw.libc.environ
}

fn environ_entries(m: &mut Machine) -> Vec<GuestPtr> {
    let mut p = current_environ(m);
    let mut entries = Vec::new();
    while p != 0 {
        let e = m.mem().read_u32(p);
        if e == 0 {
            break;
        }
        entries.push(e);
        p += 4;
    }
    entries
}

fn getenv(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let key = m.mem().cstr(name);
    let mut p = current_environ(m);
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

fn install_entry(m: &mut Machine, key: String, entry: GuestPtr) {
    let prefix = format!("{key}=");
    let entries = environ_entries(m);
    let mut kept: Vec<GuestPtr> = entries.into_iter().filter(|e| !m.mem().cstr(*e).starts_with(&prefix)).collect();
    kept.push(entry);
    kept.push(0);
    let array = m.heap.alloc(kept.len() as u32 * 4);
    for (i, e) in kept.iter().enumerate() {
        m.mem_mut().write_u32(array + i as u32 * 4, *e);
    }
    m.fw.libc.environ = array;
    publish_environ(m);
    m.fw.libc.env.insert(key, entry + prefix.len() as u32);
}

fn putenv(m: &mut Machine) {
    let (string,): (GuestPtr,) = m.args();
    let line = if string == 0 { String::new() } else { m.mem().cstr(string) };
    let Some((key, _)) = line.split_once('=').filter(|(k, _)| !k.is_empty()) else {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    };
    install_entry(m, key.to_string(), string);
    m.ret_i32(0);
}

fn setenv(m: &mut Machine) {
    let (name, value, overwrite): (GuestPtr, GuestPtr, i32) = m.args();
    let key = if name == 0 { String::new() } else { m.mem().cstr(name) };
    if key.is_empty() || key.contains('=') {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    let val = if value == 0 { String::new() } else { m.mem().cstr(value) };
    let prefix = format!("{key}=");
    let entries = environ_entries(m);
    let exists = entries.iter().any(|e| m.mem().cstr(*e).starts_with(&prefix));
    if exists && overwrite == 0 {
        m.ret_i32(0);
        return;
    }
    let line = format!("{prefix}{val}");
    let entry = m.heap.alloc(line.len() as u32 + 1);
    m.mem_mut().write_cstr(entry, line.as_bytes());
    install_entry(m, key, entry);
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
    ("_NSDefaultMallocZone", malloc_default_zone),
    ("_NSZoneMalloc", ns_zone_malloc),
    ("_malloc_create_zone", malloc_create_zone),
    ("_malloc_zone_malloc", zone_call_malloc),
    ("_malloc_zone_calloc", zone_call_calloc),
    ("_malloc_zone_valloc", zone_call_valloc),
    ("_malloc_zone_free", zone_call_free),
    ("_malloc_zone_realloc", zone_call_realloc),
    ("_malloc_zone_memalign", zone_call_memalign),
    ("_malloc_destroy_zone", zone_call_destroy),
    ("_malloc_zone_from_ptr", malloc_zone_from_ptr),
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
    ("_strtof_l", strtof),
    ("_strtold", strtod),
    ("_strtold_l", strtod),
    ("_strtol", strtol),
    ("_strtoul", strtoul),
    ("_gcvt", gcvt),
    ("_strtoll", strtoll),
    ("_strtoull", strtoull),
    ("_strtoq", strtoll),
    ("_strtouq", strtoull),
    ("_qsort", qsort),
    ("_qsort_b", qsort_b),
    ("_malloc_zone_statistics", malloc_zone_statistics),
    ("_putenv", putenv),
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
    ("_system", system),
    ("_srandomdev", srandomdev),
    ("_mkstemps", mkstemps),
    ("_mkstemp", mkstemp),
    ("_mkdtemp", mkdtemp),
    ("_objc_terminate", objc_terminate),
    ("_atexit", atexit),
    ("_drand48", drand48),
    ("_lrand48", lrand48),
    ("_srand48", srand48),
    ("_mbstowcs", mbstowcs),
    ("_wcstombs", wcstombs),
    ("_div", div),
    ("_ecvt", ecvt),
    ("_fcvt", fcvt),
    ("_arc4random_buf", arc4random_buf),
    ("_getprogname", getprogname),
    ("_reallocf", reallocf),
    ("_unsetenv", unsetenv),
];

const EPERM: i32 = 1;

fn system(m: &mut Machine) {
    let (cmd,): (GuestPtr,) = m.args();
    if cmd == 0 {
        m.ret_i32(0);
        return;
    }
    set_errno(m, EPERM);
    m.ret_i32(-1);
}

fn srandomdev(m: &mut Machine) {
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() ^ d.as_secs() as u32).unwrap_or(1);
    super::set_rand_seed(m, seed | 1);
}

const ENOENT: i32 = 2;

const EACCES: i32 = 13;

const EEXIST: i32 = 17;

const EINVAL: i32 = 22;

fn mkstemp(m: &mut Machine) {
    m.cpu.set_reg(1, 0);
    mkstemps(m);
}

fn mkstemps(m: &mut Machine) {
    let (template, suffix): (GuestPtr, i32) = m.args();
    let r = make_temp(m, template, suffix.max(0) as usize, false);
    m.ret_i32(r);
}

fn mkdtemp(m: &mut Machine) {
    let (template,): (GuestPtr,) = m.args();
    let r = make_temp(m, template, 0, true);
    m.ret_u32(if r < 0 { 0 } else { template });
}

fn make_temp(m: &mut Machine, template: GuestPtr, suffix: usize, dir: bool) -> i32 {
    let t = m.mem().cstr(template);
    let bytes = t.as_bytes();
    if bytes.len() < suffix + 6 {
        set_errno(m, EINVAL);
        return -1;
    }
    let end = bytes.len() - suffix;
    let mut start = end;
    while start > 0 && bytes[start - 1] == b'X' {
        start -= 1;
    }
    if end - start < 6 {
        set_errno(m, EINVAL);
        return -1;
    }
    let alphabet = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    for attempt in 0..100u32 {
        let mut name = bytes.to_vec();
        let mut seed = (m.now_seconds() * 1e9) as u64 ^ ((attempt as u64) << 32) ^ template as u64;
        for c in name.iter_mut().take(end).skip(start) {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *c = alphabet[(seed >> 33) as usize % alphabet.len()];
        }
        let path = String::from_utf8_lossy(&name).into_owned();
        let Some(hp) = m.fs.resolve(&path) else {
            set_errno(m, ENOENT);
            return -1;
        };
        if !hp.writable {
            set_errno(m, EACCES);
            return -1;
        }
        if dir {
            match std::fs::create_dir(&hp.host) {
                Ok(()) => {
                    m.mem_mut().write_bytes(template, &name);
                    return 0;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => {
                    set_errno(m, ENOENT);
                    return -1;
                }
            }
        }
        match std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&hp.host) {
            Ok(file) => {
                m.mem_mut().write_bytes(template, &name);
                return alloc_fd(m, Fd::File(file));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                set_errno(m, ENOENT);
                return -1;
            }
        }
    }
    set_errno(m, EEXIST);
    -1
}

fn objc_terminate(m: &mut Machine) {
    m.crash("objc_terminate: the app terminated because of an uncaught exception");
}

fn atexit(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    m.fw.libc.atexit.push((f, 0));
    m.ret_i32(0);
}

const RAND48_A: u64 = 0x5DEECE66D;

pub(crate) fn rand48_next(m: &mut Machine) -> u64 {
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

pub(crate) fn exe_name(m: &Machine) -> String {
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

fn reallocf(m: &mut Machine) {
    let (p, size): (GuestPtr, u32) = m.args();
    let r = super::stdlib::realloc_ptr(m, p, size);
    if r == 0 && size != 0 {
        super::stdlib::free_ptr(m, p);
    }
    m.ret_u32(r);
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

fn div(m: &mut Machine) {
    let (ret, a, b): (GuestPtr, i32, i32) = m.args();
    if b == 0 {
        m.crash("div: division by zero");
    }
    m.mem_mut().write_u32(ret, a.wrapping_div(b) as u32);
    m.mem_mut().write_u32(ret + 4, a.wrapping_rem(b) as u32);
}

fn unsetenv(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let key = m.mem().cstr(name);
    if key.is_empty() || key.contains('=') {
        set_errno(m, EINVAL);
        m.ret_i32(-1);
        return;
    }
    m.fw.libc.env.remove(&key);
    let entries = environ_entries(m);
    let base = m.fw.libc.environ;
    if base != 0 {
        let prefix = format!("{key}=");
        let kept: Vec<u32> = entries.iter().copied().filter(|e| !m.mem().cstr(*e).starts_with(&prefix)).collect();
        for (i, e) in kept.iter().chain(std::iter::once(&0)).enumerate() {
            m.mem_mut().write_u32(base + i as u32 * 4, *e);
        }
    }
    m.ret_i32(0);
}

#[cfg(test)]
mod tests {
    fn environ_lines(b: &mut crate::testbench::Bench) -> Vec<String> {
        let cell = super::environ_cell(&mut b.m);
        let mut p = b.read_u32(cell);
        let mut out = Vec::new();
        while p != 0 && b.read_u32(p) != 0 {
            let e = b.read_u32(p);
            out.push(b.read_cstr(e));
            p += 4;
        }
        out
    }

    #[test]
    fn putenv_shares_the_callers_string_with_environ() {
        let mut b = crate::testbench::Bench::new();
        let line = b.cstr("APPEMULON_P=first");
        assert_eq!(b.call_u32("_putenv", &[line]), 0);
        assert!(environ_lines(&mut b).contains(&"APPEMULON_P=first".to_string()));
        let name = b.cstr("APPEMULON_P");
        assert_eq!(b.call_u32("_getenv", &[name]), line + 12);
        b.m.mem_mut().write_cstr(line + 12, b"later");
        assert!(environ_lines(&mut b).contains(&"APPEMULON_P=later".to_string()));
        let bad = b.cstr("NOEQUALS");
        assert_eq!(b.call_u32("_putenv", &[bad]) as i32, -1);
    }

    #[test]
    fn qsort_b_sorts_with_a_block_comparator() {
        let mut b = crate::testbench::Bench::new();
        let words: Vec<u8> = [5u32, 3, 9, 1, 7, 2, 8, 6, 4, 0, 11, 10, 13, 12].iter().flat_map(|w| w.to_le_bytes()).collect();
        let base = b.bytes(&words);
        fn descending(m: &mut crate::Machine) {
            let (_block, a, c): (u32, u32, u32) = m.args();
            let (x, y) = (m.mem().read_u32(a) as i32, m.mem().read_u32(c) as i32);
            m.ret_i32(y - x);
        }
        let invoke = crate::dyld::host_fn_trampoline(&mut b.m, "test.descending", descending);
        let block = b.bytes(&[0u32, 0, 0, invoke, 0].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>());
        b.call_u32("_qsort_b", &[base, 14, 4, block]);
        let got: Vec<u32> = (0..14).map(|i| b.read_u32(base + i * 4)).collect();
        assert_eq!(got, vec![13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0]);
    }

    #[test]
    fn environ_follows_setenv_and_unsetenv() {
        let mut b = crate::testbench::Bench::new();
        let name = b.cstr("APPEMULON_K");
        let one = b.cstr("one");
        let two = b.cstr("two");
        assert_eq!(b.call_u32("_setenv", &[name, one, 0]), 0);
        assert!(environ_lines(&mut b).contains(&"APPEMULON_K=one".to_string()));
        b.call_u32("_setenv", &[name, two, 0]);
        let got = b.call_u32("_getenv", &[name]);
        assert_eq!(b.read_cstr(got), "one");
        b.call_u32("_setenv", &[name, two, 1]);
        let lines = environ_lines(&mut b);
        assert!(lines.contains(&"APPEMULON_K=two".to_string()) && !lines.contains(&"APPEMULON_K=one".to_string()));
        b.call_u32("_unsetenv", &[name]);
        assert!(!environ_lines(&mut b).iter().any(|l| l.starts_with("APPEMULON_K=")));
        assert_eq!(b.call_u32("_getenv", &[name]), 0);
    }

    #[test]
    fn locale_and_long_double_conversions_and_zone_lookup() {
        let mut b = crate::testbench::Bench::new();
        let text = b.cstr("  2.5e3xyz");
        let end = b.alloc(4);
        assert_eq!(f32::from_bits(b.call_u32("_strtof_l", &[text, end, 0])), 2500.0);
        assert_eq!(b.read_u32(end), text + 7);
        let (lo, hi) = b.call("_strtold_l", &[text, end, 0]);
        assert_eq!(f64::from_bits(lo as u64 | (hi as u64) << 32), 2500.0);
        let p = b.call_u32("_malloc", &[24]);
        let default = b.call_u32("_malloc_default_zone", &[]);
        assert_eq!(b.call_u32("_malloc_zone_from_ptr", &[p]), default);
        let zone = b.call_u32("_malloc_create_zone", &[0, 0]);
        let q = b.call_u32("_malloc_zone_malloc", &[zone, 40]);
        assert_eq!(b.call_u32("_malloc_zone_from_ptr", &[q]), zone);
        assert_eq!(b.call_u32("_malloc_zone_from_ptr", &[0]), 0);
        assert_eq!(b.call_u32("_malloc_zone_from_ptr", &[end + 1]), 0);
    }
}
