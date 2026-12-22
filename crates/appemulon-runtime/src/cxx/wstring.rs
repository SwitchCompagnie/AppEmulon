use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const NPOS: u32 = u32::MAX;
const REP: u32 = 12;
const W: u32 = 4;

pub fn empty_rep(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.empty_wrep == 0 {
        let p = m.alloc_static(16);
        m.mem_mut().fill(p, 0, 16);
        m.fw.cxx.empty_wrep = p;
    }
    m.fw.cxx.empty_wrep
}

fn data_ptr(m: &Machine, s: GuestPtr) -> GuestPtr {
    m.mem().read_u32(s)
}

fn rep_of(m: &Machine, s: GuestPtr) -> GuestPtr {
    data_ptr(m, s) - REP
}

fn length(m: &Machine, s: GuestPtr) -> u32 {
    m.mem().read_u32(rep_of(m, s))
}

fn capacity(m: &Machine, s: GuestPtr) -> u32 {
    m.mem().read_u32(rep_of(m, s) + 4)
}

fn refcount(m: &Machine, rep: GuestPtr) -> i32 {
    m.mem().read_i32(rep + 8)
}

fn read_chars(m: &Machine, p: GuestPtr, n: u32) -> Vec<u32> {
    (0..n).map(|i| m.mem().read_u32(p + i * W)).collect()
}

fn cstr_chars(m: &Machine, p: GuestPtr) -> Vec<u32> {
    let mut out = Vec::new();
    let mut o = p;
    loop {
        let c = m.mem().read_u32(o);
        if c == 0 || out.len() > 1 << 24 {
            break;
        }
        out.push(c);
        o += W;
    }
    out
}

fn contents(m: &Machine, s: GuestPtr) -> Vec<u32> {
    read_chars(m, data_ptr(m, s), length(m, s))
}

fn write_chars(m: &mut Machine, p: GuestPtr, chars: &[u32]) {
    for (i, c) in chars.iter().enumerate() {
        m.mem_mut().write_u32(p + i as u32 * W, *c);
    }
}

fn create_rep(m: &mut Machine, len: u32, old_cap: u32) -> GuestPtr {
    let mut cap = len;
    if cap > old_cap && cap < old_cap.saturating_mul(2) {
        cap = old_cap.saturating_mul(2);
    }
    let page = 4096u32;
    let size = (cap.saturating_add(1)).saturating_mul(W).saturating_add(REP + 16);
    if size > page && cap > old_cap {
        cap = cap.saturating_add((page - size % page) / W);
    }
    if cap > 0x0fff_fff0 {
        super::except::throw_std(m, "St12length_error", "basic_string::_S_create");
    }
    let rep = m.heap.alloc(REP + (cap + 1) * W);
    m.mem_mut().write_u32(rep, 0);
    m.mem_mut().write_u32(rep + 4, cap);
    m.mem_mut().write_u32(rep + 8, 0);
    rep
}

fn set_length(m: &mut Machine, rep: GuestPtr, len: u32) {
    let er = empty_rep(m);
    if rep == er {
        return;
    }
    m.mem_mut().write_u32(rep + 8, 0);
    m.mem_mut().write_u32(rep, len);
    m.mem_mut().write_u32(rep + REP + len * W, 0);
}

fn dispose(m: &mut Machine, rep: GuestPtr) {
    let er = empty_rep(m);
    if rep == er {
        return;
    }
    let rc = refcount(m, rep);
    if rc <= 0 {
        m.heap.free(rep);
    } else {
        m.mem_mut().write_u32(rep + 8, (rc - 1) as u32);
    }
}

fn make_rep_from(m: &mut Machine, chars: &[u32]) -> GuestPtr {
    if chars.is_empty() {
        return empty_rep(m);
    }
    let rep = create_rep(m, chars.len() as u32, 0);
    write_chars(m, rep + REP, chars);
    set_length(m, rep, chars.len() as u32);
    rep
}

fn ctor_default(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let er = empty_rep(m);
    m.mem_mut().write_u32(s, er + REP);
    m.ret_u32(s);
}

pub fn construct(m: &mut Machine, s: GuestPtr, chars: &[u32]) {
    let rep = make_rep_from(m, chars);
    m.mem_mut().write_u32(s, rep + REP);
}

pub fn construct_str(m: &mut Machine, s: GuestPtr, text: &str) {
    let chars: Vec<u32> = text.chars().map(|c| c as u32).collect();
    construct(m, s, &chars);
}

fn grab(m: &mut Machine, src: GuestPtr) -> GuestPtr {
    let rep = rep_of(m, src);
    let er = empty_rep(m);
    if rep == er {
        return er;
    }
    let rc = refcount(m, rep);
    if rc < 0 {
        let chars = contents(m, src);
        make_rep_from(m, &chars)
    } else {
        m.mem_mut().write_u32(rep + 8, (rc + 1) as u32);
        rep
    }
}

pub fn assign_chars(m: &mut Machine, s: GuestPtr, chars: &[u32]) {
    let old = rep_of(m, s);
    let rep = make_rep_from(m, chars);
    m.mem_mut().write_u32(s, rep + REP);
    dispose(m, old);
}

fn mutate(m: &mut Machine, s: GuestPtr, pos: u32, len1: u32, len2: u32) {
    let old_size = length(m, s);
    let new_size = old_size + len2 - len1;
    let how_much = old_size - pos - len1;
    let rep = rep_of(m, s);
    let cap = capacity(m, s);
    if new_size > cap || refcount(m, rep) > 0 {
        let r = create_rep(m, new_size, cap);
        let src = data_ptr(m, s);
        if pos > 0 {
            m.mem_mut().copy_within(src, r + REP, pos * W);
        }
        if how_much > 0 {
            m.mem_mut().copy_within(src + (pos + len1) * W, r + REP + (pos + len2) * W, how_much * W);
        }
        dispose(m, rep);
        m.mem_mut().write_u32(s, r + REP);
    } else if how_much > 0 && len1 != len2 {
        let p = data_ptr(m, s);
        m.mem_mut().copy_within(p + (pos + len1) * W, p + (pos + len2) * W, how_much * W);
    }
    let rep = rep_of(m, s);
    set_length(m, rep, new_size);
}

fn replace_chars(m: &mut Machine, s: GuestPtr, pos: u32, n1: u32, chars: &[u32]) {
    let size = length(m, s);
    if pos > size {
        super::except::throw_std(m, "St12out_of_range", "basic_string::replace");
    }
    let n1 = n1.min(size - pos);
    mutate(m, s, pos, n1, chars.len() as u32);
    if !chars.is_empty() {
        let p = data_ptr(m, s);
        write_chars(m, p + pos * W, chars);
    }
}

fn append_chars(m: &mut Machine, s: GuestPtr, chars: &[u32]) {
    let len = length(m, s);
    replace_chars(m, s, len, 0, chars);
}

fn cmp(a: &[u32], b: &[u32]) -> i32 {
    for (x, y) in a.iter().zip(b.iter()) {
        if x != y {
            return if (*x as i32) < (*y as i32) { -1 } else { 1 };
        }
    }
    (a.len() as i32 - b.len() as i32).signum()
}

fn find_chars(hay: &[u32], nd: &[u32], pos: u32) -> u32 {
    if pos as usize > hay.len() {
        return NPOS;
    }
    if nd.is_empty() {
        return pos;
    }
    hay[pos as usize..].windows(nd.len()).position(|w| w == nd).map(|i| i as u32 + pos).unwrap_or(NPOS)
}

fn find_ptr_n(m: &mut Machine) {
    let (s, p, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let nd = read_chars(m, p, n);
    m.ret_u32(find_chars(&hay, &nd, pos));
}

fn find_char(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let r = (pos as usize..hay.len()).find(|&i| hay[i] == c).map(|i| i as u32).unwrap_or(NPOS);
    m.ret_u32(r);
}

fn rfind_char(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let r = if hay.is_empty() {
        NPOS
    } else {
        let start = (pos as usize).min(hay.len() - 1);
        (0..=start).rev().find(|&i| hay[i] == c).map(|i| i as u32).unwrap_or(NPOS)
    };
    m.ret_u32(r);
}

fn find_of(hay: &[u32], set: &[u32], pos: u32, member: bool, last: bool) -> u32 {
    if hay.is_empty() {
        return NPOS;
    }
    let hit = |c: &u32| set.contains(c) == member;
    let r = if last {
        let start = (pos as usize).min(hay.len() - 1);
        (0..=start).rev().find(|&i| hit(&hay[i]))
    } else {
        (pos as usize..hay.len()).find(|&i| hit(&hay[i]))
    };
    r.map(|i| i as u32).unwrap_or(NPOS)
}

fn find_first_of_char(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    m.ret_u32(find_of(&hay, &[c], pos, true, false));
}

fn find_last_of_char(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    m.ret_u32(find_of(&hay, &[c], pos, true, true));
}

fn find_first_not_of_cstr(m: &mut Machine) {
    let (s, p, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let set = cstr_chars(m, p);
    m.ret_u32(find_of(&hay, &set, pos, false, false));
}

fn find_last_not_of_cstr(m: &mut Machine) {
    let (s, p, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let set = cstr_chars(m, p);
    m.ret_u32(find_of(&hay, &set, pos, false, true));
}

fn find_first_not_of_ptr_n(m: &mut Machine) {
    let (s, p, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let set = read_chars(m, p, n);
    m.ret_u32(find_of(&hay, &set, pos, false, false));
}

fn find_last_not_of_ptr_n(m: &mut Machine) {
    let (s, p, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let set = read_chars(m, p, n);
    m.ret_u32(find_of(&hay, &set, pos, false, true));
}

fn find_cstr(m: &mut Machine) {
    let (s, p, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let nd = cstr_chars(m, p);
    m.ret_u32(find_chars(&hay, &nd, pos));
}

fn find_str(m: &mut Machine) {
    let (s, o, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let nd = contents(m, o);
    m.ret_u32(find_chars(&hay, &nd, pos));
}

fn size(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = length(m, s);
    m.ret_u32(r);
}

fn empty(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = length(m, s) == 0;
    m.ret_bool(r);
}

fn const_index(m: &mut Machine) {
    let (s, i): (GuestPtr, u32) = m.args();
    let r = data_ptr(m, s) + i * W;
    m.ret_u32(r);
}

fn mut_index(m: &mut Machine) {
    let (s, i): (GuestPtr, u32) = m.args();
    leak(m, s);
    let r = data_ptr(m, s) + i * W;
    m.ret_u32(r);
}

fn append_cstr(m: &mut Machine) {
    let (s, p): (GuestPtr, GuestPtr) = m.args();
    let chars = cstr_chars(m, p);
    append_chars(m, s, &chars);
    m.ret_u32(s);
}

fn append_fill(m: &mut Machine) {
    let (s, n, c): (GuestPtr, u32, u32) = m.args();
    append_chars(m, s, &vec![c; n as usize]);
    m.ret_u32(s);
}

fn append_one(m: &mut Machine) {
    let (s, c): (GuestPtr, u32) = m.args();
    append_chars(m, s, &[c]);
    m.ret_u32(s);
}

fn insert_iter_fill(m: &mut Machine) {
    let (s, it, n, c): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let pos = (it - data_ptr(m, s)) / W;
    replace_chars(m, s, pos, 0, &vec![c; n as usize]);
}

fn insert_substr(m: &mut Machine) {
    let (s, pos, o, pos2, n): (GuestPtr, u32, GuestPtr, u32, u32) = m.args();
    let src = contents(m, o);
    if pos2 as usize > src.len() {
        super::except::throw_std(m, "St12out_of_range", "basic_string::insert");
    }
    let end = (pos2 as usize).saturating_add(n as usize).min(src.len());
    let part = src[pos2 as usize..end].to_vec();
    replace_chars(m, s, pos, 0, &part);
    m.ret_u32(s);
}

fn replace_cstr(m: &mut Machine) {
    let (s, pos, n1, p): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let chars = cstr_chars(m, p);
    replace_chars(m, s, pos, n1, &chars);
    m.ret_u32(s);
}

fn replace_buf(m: &mut Machine) {
    let (s, pos, n1, p, n2): (GuestPtr, u32, u32, GuestPtr, u32) = m.args();
    let chars = read_chars(m, p, n2);
    replace_chars(m, s, pos, n1, &chars);
    m.ret_u32(s);
}

fn compare_ptr(m: &mut Machine) {
    let (s, p): (GuestPtr, GuestPtr) = m.args();
    let a = contents(m, s);
    let b = cstr_chars(m, p);
    m.ret_i32(cmp(&a, &b));
}

fn const_begin(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = data_ptr(m, s);
    m.ret_u32(r);
}

fn const_end(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = data_ptr(m, s) + length(m, s) * W;
    m.ret_u32(r);
}

fn push_back(m: &mut Machine) {
    let (s, c): (GuestPtr, u32) = m.args();
    append_chars(m, s, &[c]);
}

fn erase_iter_range(m: &mut Machine) {
    let (s, first, last): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let pos = first.wrapping_sub(data_ptr(m, s)) / W;
    let n = last.saturating_sub(first) / W;
    replace_chars(m, s, pos, n, &[]);
    let r = data_ptr(m, s) + pos * W;
    m.ret_u32(r);
}

fn erase_iter(m: &mut Machine) {
    let (s, at): (GuestPtr, GuestPtr) = m.args();
    let pos = at.wrapping_sub(data_ptr(m, s)) / W;
    replace_chars(m, s, pos, 1, &[]);
    let r = data_ptr(m, s) + pos * W;
    m.ret_u32(r);
}

fn erase_range(m: &mut Machine) {
    let (s, pos, n): (GuestPtr, u32, u32) = m.args();
    if pos > length(m, s) {
        super::except::throw_std(m, "St12out_of_range", "basic_string::erase");
    }
    replace_chars(m, s, pos, n, &[]);
    m.ret_u32(s);
}

fn clear(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let len = length(m, s);
    replace_chars(m, s, 0, len, &[]);
}

fn compare_str(m: &mut Machine) {
    let (s, o): (GuestPtr, GuestPtr) = m.args();
    let a = contents(m, s);
    let b = contents(m, o);
    m.ret_i32(cmp(&a, &b));
}

fn allocator_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn mut_begin(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    leak(m, s);
    let r = data_ptr(m, s);
    m.ret_u32(r);
}

fn mut_end(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    leak(m, s);
    let r = data_ptr(m, s) + length(m, s) * W;
    m.ret_u32(r);
}

fn leak(m: &mut Machine, s: GuestPtr) {
    let rep = rep_of(m, s);
    if refcount(m, rep) < 0 {
        return;
    }
    leak_rep(m, s);
}

fn leak_hard(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    leak_rep(m, s);
}

fn leak_rep(m: &mut Machine, s: GuestPtr) {
    let rep = rep_of(m, s);
    let er = empty_rep(m);
    if rep == er {
        return;
    }
    if refcount(m, rep) > 0 {
        mutate(m, s, 0, 0, 0);
    }
    let rep = rep_of(m, s);
    m.mem_mut().write_u32(rep + 8, u32::MAX);
}

fn rep_s_create(m: &mut Machine) {
    let (cap, old, _alloc): (u32, u32, GuestPtr) = m.args();
    let r = create_rep(m, cap, old);
    m.ret_u32(r);
}

fn rep_destroy(m: &mut Machine) {
    let (rep, _alloc): (GuestPtr, GuestPtr) = m.args();
    let er = empty_rep(m);
    if rep != er && !m.heap.free(rep) {
        m.crash(&format!("std::wstring::_Rep::_M_destroy of invalid rep {rep:#x}"));
    }
}

fn swap(m: &mut Machine) {
    let (s, o): (GuestPtr, GuestPtr) = m.args();
    let er = empty_rep(m);
    for x in [s, o] {
        let rep = rep_of(m, x);
        if rep != er && refcount(m, rep) < 0 {
            m.mem_mut().write_u32(rep + 8, 0);
        }
    }
    let a = m.mem().read_u32(s);
    let b = m.mem().read_u32(o);
    m.mem_mut().write_u32(s, b);
    m.mem_mut().write_u32(o, a);
}

fn append_ptr_n(m: &mut Machine) {
    let (s, p, n): (GuestPtr, GuestPtr, u32) = m.args();
    let chars = read_chars(m, p, n);
    append_chars(m, s, &chars);
    m.ret_u32(s);
}

fn append_str(m: &mut Machine) {
    let (s, o): (GuestPtr, GuestPtr) = m.args();
    let chars = contents(m, o);
    append_chars(m, s, &chars);
    m.ret_u32(s);
}

fn assign_cstr(m: &mut Machine) {
    let (s, p): (GuestPtr, GuestPtr) = m.args();
    let chars = cstr_chars(m, p);
    assign_chars(m, s, &chars);
    m.ret_u32(s);
}

fn assign_ptr_n(m: &mut Machine) {
    let (s, p, n): (GuestPtr, GuestPtr, u32) = m.args();
    let chars = read_chars(m, p, n);
    assign_chars(m, s, &chars);
    m.ret_u32(s);
}

fn assign_str(m: &mut Machine) {
    let (s, o): (GuestPtr, GuestPtr) = m.args();
    if rep_of(m, s) != rep_of(m, o) {
        let old = rep_of(m, s);
        let rep = grab(m, o);
        m.mem_mut().write_u32(s, rep + REP);
        dispose(m, old);
    }
    m.ret_u32(s);
}

fn reserve(m: &mut Machine) {
    let (s, res): (GuestPtr, u32) = m.args();
    let cap = capacity(m, s);
    let rep = rep_of(m, s);
    if res != cap || refcount(m, rep) > 0 {
        let len = length(m, s);
        let want = res.max(len);
        let r = create_rep(m, want, cap);
        let p = data_ptr(m, s);
        m.mem_mut().copy_within(p, r + REP, len * W);
        set_length(m, r, len);
        dispose(m, rep);
        m.mem_mut().write_u32(s, r + REP);
    }
}

fn mutate_fn(m: &mut Machine) {
    let (s, pos, len1, len2): (GuestPtr, u32, u32, u32) = m.args();
    mutate(m, s, pos, len1, len2);
}

fn ctor_ptr(m: &mut Machine) {
    let (s, p, _alloc): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if p == 0 {
        super::except::throw_std(m, "St11logic_error", "basic_string::_S_construct NULL not valid");
    }
    let chars = cstr_chars(m, p);
    construct(m, s, &chars);
    m.ret_u32(s);
}

fn ctor_ptr_n(m: &mut Machine) {
    let (s, p, n, _alloc): (GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let chars = read_chars(m, p, n);
    construct(m, s, &chars);
    m.ret_u32(s);
}

fn ctor_copy(m: &mut Machine) {
    let (s, o): (GuestPtr, GuestPtr) = m.args();
    let rep = grab(m, o);
    m.mem_mut().write_u32(s, rep + REP);
    m.ret_u32(s);
}

fn ctor_substr(m: &mut Machine) {
    let (s, o, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let all = contents(m, o);
    if pos as usize > all.len() {
        super::except::throw_std(m, "St12out_of_range", "basic_string::basic_string");
    }
    let end = (pos as usize).saturating_add(n as usize).min(all.len());
    let part = all[pos as usize..end].to_vec();
    construct(m, s, &part);
    m.ret_u32(s);
}

fn substr(m: &mut Machine) {
    let (dest, o, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let all = contents(m, o);
    if pos as usize > all.len() {
        super::except::throw_std(m, "St12out_of_range", "basic_string::substr");
    }
    let end = (pos as usize).saturating_add(n as usize).min(all.len());
    let part = all[pos as usize..end].to_vec();
    construct(m, dest, &part);
    m.ret_u32(dest);
}

fn ctor_fill(m: &mut Machine) {
    let (s, n, c, _alloc): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let chars = vec![c; n as usize];
    construct(m, s, &chars);
    m.ret_u32(s);
}

fn dtor(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let rep = rep_of(m, s);
    dispose(m, rep);
    m.ret_u32(s);
}

fn empty_rep_data(m: &mut Machine) -> GuestPtr {
    empty_rep(m)
}

fn s_terminal(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().fill(p, 0, 4);
    p
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNKSbIwSt11char_traitsIwESaIwEE5c_strEv", const_begin),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE4findEPKwmm", find_ptr_n),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE4findEwm", find_char),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE5rfindEwm", rfind_char),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE7compareEPKw", compare_ptr),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE7compareERKS2_", compare_str),
    ("__ZNSbIwSt11char_traitsIwESaIwEE5eraseEmm", erase_range),
    ("__ZNSbIwSt11char_traitsIwESaIwEE5clearEv", clear),
    ("__ZNSbIwSt11char_traitsIwESaIwEE5eraseEN9__gnu_cxx17__normal_iteratorIPwS2_EES6_", erase_iter_range),
    ("__ZNSbIwSt11char_traitsIwESaIwEE5eraseEN9__gnu_cxx17__normal_iteratorIPwS2_EE", erase_iter),
    ("__ZNSbIwSt11char_traitsIwESaIwEE9push_backEw", push_back),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE5beginEv", const_begin),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE3endEv", const_end),
    ("__ZNSbIwSt11char_traitsIwESaIwEE5beginEv", mut_begin),
    ("__ZNSbIwSt11char_traitsIwESaIwEE3endEv", mut_end),
    ("__ZNSaIwEC1Ev", allocator_ctor),
    ("__ZNSaIwEC2Ev", allocator_ctor),
    ("__ZNSaIwED1Ev", allocator_ctor),
    ("__ZNSaIwED2Ev", allocator_ctor),
    ("__ZNSbIwSt11char_traitsIwESaIwEE12_M_leak_hardEv", leak_hard),
    ("__ZNSbIwSt11char_traitsIwESaIwEE4_Rep10_M_destroyERKS1_", rep_destroy),
    ("__ZNSbIwSt11char_traitsIwESaIwEE4_Rep9_S_createEmmRKS1_", rep_s_create),
    ("__ZNSbIwSt11char_traitsIwESaIwEE4swapERS2_", swap),
    ("__ZNSbIwSt11char_traitsIwESaIwEE6appendEPKwm", append_ptr_n),
    ("__ZNSbIwSt11char_traitsIwESaIwEE6appendERKS2_", append_str),
    ("__ZNSbIwSt11char_traitsIwESaIwEE6assignEPKwm", assign_ptr_n),
    ("__ZNSbIwSt11char_traitsIwESaIwEE6assignEPKw", assign_cstr),
    ("__ZNSbIwSt11char_traitsIwESaIwEEaSEPKw", assign_cstr),
    ("__ZNSbIwSt11char_traitsIwESaIwEE6assignERKS2_", assign_str),
    ("__ZNSbIwSt11char_traitsIwESaIwEE7reserveEm", reserve),
    ("__ZNSbIwSt11char_traitsIwESaIwEE9_M_mutateEmmm", mutate_fn),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC1Ev", ctor_default),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC2Ev", ctor_default),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC1EPKwRKS1_", ctor_ptr),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC2EPKwRKS1_", ctor_ptr),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC1EPKwmRKS1_", ctor_ptr_n),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC2EPKwmRKS1_", ctor_ptr_n),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC1ERKS2_", ctor_copy),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC2ERKS2_", ctor_copy),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC1ERKS2_mm", ctor_substr),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE6substrEmm", substr),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC2ERKS2_mm", ctor_substr),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC1EmwRKS1_", ctor_fill),
    ("__ZNSbIwSt11char_traitsIwESaIwEEC2EmwRKS1_", ctor_fill),
    ("__ZNSbIwSt11char_traitsIwESaIwEED1Ev", dtor),
    ("__ZNSbIwSt11char_traitsIwESaIwEED2Ev", dtor),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE12find_last_ofEwm", find_last_of_char),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE13find_first_ofEwm", find_first_of_char),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE16find_last_not_ofEPKwm", find_last_not_of_cstr),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE17find_first_not_ofEPKwm", find_first_not_of_cstr),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE16find_last_not_ofEPKwmm", find_last_not_of_ptr_n),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE17find_first_not_ofEPKwmm", find_first_not_of_ptr_n),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE4findEPKwm", find_cstr),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE4findERKS2_m", find_str),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE4sizeEv", size),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE6lengthEv", size),
    ("__ZNKSbIwSt11char_traitsIwESaIwEE5emptyEv", empty),
    ("__ZNKSbIwSt11char_traitsIwESaIwEEixEm", const_index),
    ("__ZNSbIwSt11char_traitsIwESaIwEEixEm", mut_index),
    ("__ZNSbIwSt11char_traitsIwESaIwEE6appendEPKw", append_cstr),
    ("__ZNSbIwSt11char_traitsIwESaIwEEpLEPKw", append_cstr),
    ("__ZNSbIwSt11char_traitsIwESaIwEE6appendEmw", append_fill),
    ("__ZNSbIwSt11char_traitsIwESaIwEEpLEw", append_one),
    ("__ZNSbIwSt11char_traitsIwESaIwEEpLERKS2_", append_str),
    ("__ZNSbIwSt11char_traitsIwESaIwEEaSERKS2_", assign_str),
    ("__ZNSbIwSt11char_traitsIwESaIwEE6insertEN9__gnu_cxx17__normal_iteratorIPwS2_EEmw", insert_iter_fill),
    ("__ZNSbIwSt11char_traitsIwESaIwEE6insertEmRKS2_mm", insert_substr),
    ("__ZNSbIwSt11char_traitsIwESaIwEE7replaceEmmPKw", replace_cstr),
    ("__ZNSbIwSt11char_traitsIwESaIwEE7replaceEmmPKwm", replace_buf),
];

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[
    ("__ZNSbIwSt11char_traitsIwESaIwEE4_Rep20_S_empty_rep_storageE", empty_rep_data),
    ("__ZNSbIwSt11char_traitsIwESaIwEE4_Rep11_S_terminalE", s_terminal),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    const P: &str = "__ZNSbIwSt11char_traitsIwESaIwEE";
    const K: &str = "__ZNKSbIwSt11char_traitsIwESaIwEE";

    fn wide(b: &mut Bench, s: &str) -> u32 {
        let p = b.alloc((s.len() as u32 + 1) * 4);
        for (i, c) in s.chars().enumerate() {
            b.m.mem_mut().write_u32(p + i as u32 * 4, c as u32);
        }
        p
    }

    fn text(b: &mut Bench, w: u32) -> String {
        let p = b.call_u32(&format!("{K}5c_strEv"), &[w]);
        let n = b.call_u32(&format!("{K}4sizeEv"), &[w]);
        (0..n).map(|i| char::from_u32(b.read_u32(p + i * 4)).unwrap()).collect()
    }

    #[test]
    fn gnu_wstring_append_insert_replace_and_search() {
        let mut b = Bench::new();
        let w = b.alloc(16);
        let s = wide(&mut b, "hello");
        b.call_u32(&format!("{P}C1EPKwRKS1_"), &[w, s, 0]);
        let tail = wide(&mut b, " world");
        b.call_u32(&format!("{P}pLEPKw"), &[w, tail]);
        b.call_u32(&format!("{P}pLEw"), &[w, '!' as u32]);
        b.call_u32(&format!("{P}6appendEmw"), &[w, 2, '?' as u32]);
        assert_eq!(text(&mut b, w), "hello world!??");
        let world = wide(&mut b, "world");
        assert_eq!(b.call_u32(&format!("{K}4findEPKwm"), &[w, world, 0]), 6);
        let lo = wide(&mut b, "hel");
        assert_eq!(b.call_u32(&format!("{K}17find_first_not_ofEPKwm"), &[w, lo, 0]), 4);
        assert_eq!(b.call_u32(&format!("{K}12find_last_ofEwm"), &[w, 'o' as u32, u32::MAX]), 7);
        let big = wide(&mut b, "WORLD");
        b.call_u32(&format!("{P}7replaceEmmPKw"), &[w, 6, 5, big]);
        b.call_u32(&format!("{P}7replaceEmmPKwm"), &[w, 0, 1, big, 1]);
        let begin = b.call_u32(&format!("{P}5beginEv"), &[w]);
        b.call_u32(&format!("{P}6insertEN9__gnu_cxx17__normal_iteratorIPwS2_EEmw"), &[w, begin, 2, '>' as u32]);
        assert_eq!(text(&mut b, w), ">>Wello WORLD!??");
        assert_eq!(b.call_u32(&format!("{K}5emptyEv"), &[w]) & 0xff, 0);
    }
}
