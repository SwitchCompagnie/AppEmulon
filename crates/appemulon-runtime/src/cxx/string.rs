use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

pub const NPOS: u32 = u32::MAX;
const REP: u32 = 12;

pub fn empty_rep(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.empty_rep == 0 {
        let p = m.alloc_static(16);
        m.mem_mut().fill(p, 0, 16);
        m.fw.cxx.empty_rep = p;
    }
    m.fw.cxx.empty_rep
}

fn empty_rep_data(m: &mut Machine) -> GuestPtr {
    empty_rep(m)
}

fn data_ptr(m: &Machine, s: GuestPtr) -> GuestPtr {
    m.mem().read_u32(s)
}

fn rep_of(m: &Machine, s: GuestPtr) -> GuestPtr {
    data_ptr(m, s) - REP
}

pub fn length(m: &Machine, s: GuestPtr) -> u32 {
    m.mem().read_u32(rep_of(m, s))
}

fn capacity(m: &Machine, s: GuestPtr) -> u32 {
    m.mem().read_u32(rep_of(m, s) + 4)
}

fn refcount(m: &Machine, rep: GuestPtr) -> i32 {
    m.mem().read_i32(rep + 8)
}

pub fn contents(m: &Machine, s: GuestPtr) -> Vec<u8> {
    let p = data_ptr(m, s);
    let n = m.mem().read_u32(p - REP);
    m.mem().bytes(p, n).to_vec()
}

fn create_rep(m: &mut Machine, len: u32, old_cap: u32) -> GuestPtr {
    let mut cap = len;
    if cap > old_cap && cap < 2 * old_cap {
        cap = 2 * old_cap;
    }
    let page = 4096u32;
    let overhead = REP + 1 + 16;
    if cap + overhead > page && cap > old_cap {
        let extra = page - ((cap + overhead) % page);
        cap += extra;
    }
    if cap > 0x3fff_fffc {
        super::except::throw_std(m, "St12length_error", "basic_string::_S_create");
    }
    let rep = m.heap.alloc(cap + REP + 1);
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
    m.mem_mut().write_u8(rep + REP + len, 0);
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

pub fn destroy(m: &mut Machine, s: GuestPtr) {
    let rep = rep_of(m, s);
    dispose(m, rep);
}

fn rep_destroy(m: &mut Machine) {
    let (rep, _alloc): (GuestPtr, GuestPtr) = m.args();
    let er = empty_rep(m);
    if rep != er && !m.heap.free(rep) {
        m.crash(&format!("std::string::_Rep::_M_destroy of invalid rep {rep:#x}"));
    }
}

fn make_rep_from(m: &mut Machine, bytes: &[u8]) -> GuestPtr {
    if bytes.is_empty() {
        return empty_rep(m);
    }
    let rep = create_rep(m, bytes.len() as u32, 0);
    m.mem_mut().write_bytes(rep + REP, bytes);
    set_length(m, rep, bytes.len() as u32);
    rep
}

pub fn construct(m: &mut Machine, s: GuestPtr, bytes: &[u8]) {
    let rep = make_rep_from(m, bytes);
    m.mem_mut().write_u32(s, rep + REP);
}

fn grab(m: &mut Machine, src: GuestPtr) -> GuestPtr {
    let rep = rep_of(m, src);
    let er = empty_rep(m);
    if rep == er {
        return er;
    }
    let rc = refcount(m, rep);
    if rc < 0 {
        let bytes = contents(m, src);
        make_rep_from(m, &bytes)
    } else {
        m.mem_mut().write_u32(rep + 8, (rc + 1) as u32);
        rep
    }
}

pub fn assign_bytes(m: &mut Machine, s: GuestPtr, bytes: &[u8]) {
    let old = rep_of(m, s);
    let rep = make_rep_from(m, bytes);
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
            m.mem_mut().copy_within(src, r + REP, pos);
        }
        if how_much > 0 {
            m.mem_mut().copy_within(src + pos + len1, r + REP + pos + len2, how_much);
        }
        dispose(m, rep);
        m.mem_mut().write_u32(s, r + REP);
    } else if how_much > 0 && len1 != len2 {
        let p = data_ptr(m, s);
        m.mem_mut().copy_within(p + pos + len1, p + pos + len2, how_much);
    }
    let rep = rep_of(m, s);
    set_length(m, rep, new_size);
}

fn replace_bytes(m: &mut Machine, s: GuestPtr, pos: u32, n1: u32, bytes: &[u8]) {
    let size = length(m, s);
    if pos > size {
        super::except::throw_std(m, "St12out_of_range", "basic_string::replace");
    }
    let n1 = n1.min(size - pos);
    mutate(m, s, pos, n1, bytes.len() as u32);
    if !bytes.is_empty() {
        let p = data_ptr(m, s);
        m.mem_mut().write_bytes(p + pos, bytes);
    }
}

pub fn append_bytes(m: &mut Machine, s: GuestPtr, bytes: &[u8]) {
    let len = length(m, s);
    replace_bytes(m, s, len, 0, bytes);
}

fn find(m: &mut Machine) {
    let (s, needle, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let nd = m.mem().bytes(needle, n).to_vec();
    let r = if pos as usize > hay.len() {
        NPOS
    } else if nd.is_empty() {
        pos
    } else {
        hay[pos as usize..]
            .windows(nd.len())
            .position(|w| w == nd.as_slice())
            .map(|i| i as u32 + pos)
            .unwrap_or(NPOS)
    };
    m.ret_u32(r);
}

fn find_char(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, u8, u32) = m.args();
    let hay = contents(m, s);
    let r = hay
        .iter()
        .enumerate()
        .skip(pos as usize)
        .find(|(_, b)| **b == c)
        .map(|(i, _)| i as u32)
        .unwrap_or(NPOS);
    m.ret_u32(r);
}

fn rfind_char(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, u8, u32) = m.args();
    let hay = contents(m, s);
    let r = if hay.is_empty() {
        NPOS
    } else {
        let start = (pos as usize).min(hay.len() - 1);
        (0..=start).rev().find(|&i| hay[i] == c).map(|i| i as u32).unwrap_or(NPOS)
    };
    m.ret_u32(r);
}

fn substr(m: &mut Machine) {
    let (dest, s, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    if pos as usize > hay.len() {
        super::except::throw_std(m, "St12out_of_range", "basic_string::substr");
    }
    let end = (pos as usize).saturating_add(n as usize).min(hay.len());
    let part = hay[pos as usize..end].to_vec();
    construct(m, dest, &part);
    m.ret_u32(dest);
}

fn cmp(a: &[u8], b: &[u8]) -> i32 {
    let n = a.len().min(b.len());
    for i in 0..n {
        if a[i] != b[i] {
            return a[i] as i32 - b[i] as i32;
        }
    }
    a.len() as i32 - b.len() as i32
}

fn compare_cstr(m: &mut Machine) {
    let (s, c): (GuestPtr, GuestPtr) = m.args();
    let a = contents(m, s);
    let b = m.mem().cstr_bytes(c).to_vec();
    m.ret_i32(cmp(&a, &b));
}

fn compare_str(m: &mut Machine) {
    let (s, o): (GuestPtr, GuestPtr) = m.args();
    let a = contents(m, s);
    let b = contents(m, o);
    m.ret_i32(cmp(&a, &b));
}

fn leak_hard(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    leak_now(m, s);
}

pub fn leak(m: &mut Machine, s: GuestPtr) {
    if refcount(m, rep_of(m, s)) >= 0 {
        leak_now(m, s);
    }
}

fn leak_now(m: &mut Machine, s: GuestPtr) {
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

fn erase(m: &mut Machine) {
    let (s, pos, n): (GuestPtr, u32, u32) = m.args();
    let size = length(m, s);
    if pos > size {
        super::except::throw_std(m, "St12out_of_range", "basic_string::erase");
    }
    let n = n.min(size - pos);
    mutate(m, s, pos, n, 0);
    m.ret_u32(s);
}

fn erase_at(m: &mut Machine) {
    let (s, at): (GuestPtr, GuestPtr) = m.args();
    let pos = at.wrapping_sub(data_ptr(m, s));
    if pos >= length(m, s) {
        m.crash(&format!("std::string::erase(iterator) with an iterator {at:#x} outside the string"));
    }
    mutate(m, s, pos, 1, 0);
    leak_now(m, s);
    let r = data_ptr(m, s) + pos;
    m.ret_u32(r);
}

fn erase_range(m: &mut Machine) {
    let (s, first, last): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let pos = first.wrapping_sub(data_ptr(m, s));
    let len = length(m, s);
    if pos > len || last < first || last.wrapping_sub(data_ptr(m, s)) > len {
        m.crash(&format!("std::string::erase(first, last) with iterators {first:#x}..{last:#x} outside the string"));
    }
    mutate(m, s, pos, last - first, 0);
    leak_now(m, s);
    let r = data_ptr(m, s) + pos;
    m.ret_u32(r);
}

fn append_cstr_n(m: &mut Machine) {
    let (s, p, n): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = m.mem().bytes(p, n).to_vec();
    append_bytes(m, s, &bytes);
    m.ret_u32(s);
}

fn append_str(m: &mut Machine) {
    let (s, o): (GuestPtr, GuestPtr) = m.args();
    let bytes = contents(m, o);
    append_bytes(m, s, &bytes);
    m.ret_u32(s);
}

fn append_str_range(m: &mut Machine) {
    let (s, o, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let bytes = contents(m, o);
    if pos as usize > bytes.len() {
        super::except::throw_std(m, "St12out_of_range", "basic_string::append");
    }
    let end = (pos as usize).saturating_add(n as usize).min(bytes.len());
    let part = bytes[pos as usize..end].to_vec();
    append_bytes(m, s, &part);
    m.ret_u32(s);
}

fn assign_cstr_n(m: &mut Machine) {
    let (s, p, n): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = m.mem().bytes(p, n).to_vec();
    assign_bytes(m, s, &bytes);
    m.ret_u32(s);
}

fn internal_begin(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = data_ptr(m, s);
    m.ret_u32(r);
}

fn internal_end(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = data_ptr(m, s) + length(m, s);
    m.ret_u32(r);
}

fn copy_out(m: &mut Machine) {
    let (s, dest, n, pos): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let data = contents(m, s);
    if pos as usize > data.len() {
        super::except::throw_std(m, "St12out_of_range", "basic_string::copy");
    }
    let count = (n as usize).min(data.len() - pos as usize);
    m.mem_mut().write_bytes(dest, &data[pos as usize..pos as usize + count]);
    m.ret_u32(count as u32);
}

fn assign_str_range(m: &mut Machine) {
    let (s, o, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let part = sub_range(m, o, pos, n, "basic_string::assign");
    let len = length(m, s);
    replace_bytes(m, s, 0, len, &part);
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
        m.mem_mut().copy_within(p, r + REP, len);
        set_length(m, r, len);
        dispose(m, rep);
        m.mem_mut().write_u32(s, r + REP);
    }
}

fn mutate_fn(m: &mut Machine) {
    let (s, pos, len1, len2): (GuestPtr, u32, u32, u32) = m.args();
    mutate(m, s, pos, len1, len2);
}

fn ctor_cstr(m: &mut Machine) {
    let (s, p, _alloc): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if p == 0 {
        super::except::throw_std(m, "St11logic_error", "basic_string::_S_construct NULL not valid");
    }
    let bytes = m.mem().cstr_bytes(p).to_vec();
    construct(m, s, &bytes);
    m.ret_u32(s);
}

fn ctor_cstr_n(m: &mut Machine) {
    let (s, p, n, _alloc): (GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let bytes = m.mem().bytes(p, n).to_vec();
    construct(m, s, &bytes);
    m.ret_u32(s);
}

fn ctor_copy(m: &mut Machine) {
    let (s, o): (GuestPtr, GuestPtr) = m.args();
    let rep = grab(m, o);
    m.mem_mut().write_u32(s, rep + REP);
    m.ret_u32(s);
}

fn dtor(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let rep = rep_of(m, s);
    dispose(m, rep);
    m.ret_u32(s);
}

fn find_bytes(hay: &[u8], nd: &[u8], pos: u32) -> u32 {
    if pos as usize > hay.len() {
        return NPOS;
    }
    if nd.is_empty() {
        return pos;
    }
    hay[pos as usize..].windows(nd.len()).position(|w| w == nd).map(|i| i as u32 + pos).unwrap_or(NPOS)
}

fn rfind_bytes(hay: &[u8], nd: &[u8], pos: u32) -> u32 {
    if nd.len() > hay.len() {
        return NPOS;
    }
    let start = (pos as usize).min(hay.len() - nd.len());
    (0..=start).rev().find(|&i| &hay[i..i + nd.len()] == nd).map(|i| i as u32).unwrap_or(NPOS)
}

fn find_cstr(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let nd = m.mem().cstr_bytes(c).to_vec();
    m.ret_u32(find_bytes(&hay, &nd, pos));
}

fn find_string(m: &mut Machine) {
    let (s, o, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let nd = contents(m, o);
    m.ret_u32(find_bytes(&hay, &nd, pos));
}

fn rfind_cstr(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let nd = m.mem().cstr_bytes(c).to_vec();
    m.ret_u32(rfind_bytes(&hay, &nd, pos));
}

fn rfind_n(m: &mut Machine) {
    let (s, c, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let nd = m.mem().bytes(c, n).to_vec();
    m.ret_u32(rfind_bytes(&hay, &nd, pos));
}

fn replace_aux(m: &mut Machine) {
    let (s, pos, n1, n2, c): (GuestPtr, u32, u32, u32, u32) = m.args();
    let bytes = vec![c as u8; n2 as usize];
    replace_bytes(m, s, pos, n1, &bytes);
    m.ret_u32(s);
}

fn find_last_of_cstr(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let set = m.mem().cstr_bytes(c).to_vec();
    let r = if hay.is_empty() || set.is_empty() {
        NPOS
    } else {
        let start = (pos as usize).min(hay.len() - 1);
        (0..=start).rev().find(|&i| set.contains(&hay[i])).map(|i| i as u32).unwrap_or(NPOS)
    };
    m.ret_u32(r);
}

fn c_str(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = data_ptr(m, s);
    m.ret_u32(r);
}

fn const_end(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = data_ptr(m, s) + length(m, s);
    m.ret_u32(r);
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
    let r = data_ptr(m, s) + i;
    m.ret_u32(r);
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
    let r = data_ptr(m, s) + length(m, s);
    m.ret_u32(r);
}

fn checked_index(m: &mut Machine, s: GuestPtr, i: u32) {
    if i >= length(m, s) {
        super::except::throw_std(m, "St12out_of_range", "basic_string::at");
    }
}

fn mut_at(m: &mut Machine) {
    let (s, i): (GuestPtr, u32) = m.args();
    checked_index(m, s, i);
    leak(m, s);
    let r = data_ptr(m, s) + i;
    m.ret_u32(r);
}

fn const_at(m: &mut Machine) {
    let (s, i): (GuestPtr, u32) = m.args();
    checked_index(m, s, i);
    let r = data_ptr(m, s) + i;
    m.ret_u32(r);
}

fn mut_index(m: &mut Machine) {
    let (s, i): (GuestPtr, u32) = m.args();
    leak(m, s);
    let r = data_ptr(m, s) + i;
    m.ret_u32(r);
}

fn allocator_noop(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn allocator_copy(m: &mut Machine) {
    let (this, _o): (GuestPtr, GuestPtr) = m.args();
    m.ret_u32(this);
}

fn alloc_hider_ctor(m: &mut Machine) {
    let (this, p, _a): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.mem_mut().write_u32(this, p);
    m.ret_u32(this);
}

fn s_empty_rep(m: &mut Machine) {
    let r = empty_rep(m);
    m.ret_u32(r);
}

fn s_copy_chars(m: &mut Machine) {
    let (p, k1, k2): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if k2 > k1 {
        m.mem_mut().copy_within(k1, p, k2 - k1);
    }
}

fn rep_refdata(m: &mut Machine) {
    let (rep,): (GuestPtr,) = m.args();
    m.ret_u32(rep + REP);
}

fn rep_set_length_and_sharable(m: &mut Machine) {
    let (rep, n): (GuestPtr, u32) = m.args();
    set_length(m, rep, n);
}

fn rep_s_create(m: &mut Machine) {
    let (cap, old, _a): (u32, u32, GuestPtr) = m.args();
    let r = create_rep(m, cap, old);
    m.ret_u32(r);
}

fn clear(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let len = length(m, s);
    mutate(m, s, 0, len, 0);
}

fn append_cstr(m: &mut Machine) {
    let (s, p): (GuestPtr, GuestPtr) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    append_bytes(m, s, &bytes);
    m.ret_u32(s);
}

fn append_char(m: &mut Machine) {
    let (s, c): (GuestPtr, u8) = m.args();
    append_bytes(m, s, &[c]);
    m.ret_u32(s);
}

fn assign_cstr(m: &mut Machine) {
    let (s, p): (GuestPtr, GuestPtr) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    assign_bytes(m, s, &bytes);
    m.ret_u32(s);
}

fn rbegin(m: &mut Machine) {
    let (dest, (s,)): (GuestPtr, (GuestPtr,)) = m.args_stret();
    leak(m, s);
    let r = data_ptr(m, s) + length(m, s);
    m.mem_mut().write_u32(dest, r);
}

fn rend(m: &mut Machine) {
    let (dest, (s,)): (GuestPtr, (GuestPtr,)) = m.args_stret();
    leak(m, s);
    let r = data_ptr(m, s);
    m.mem_mut().write_u32(dest, r);
}

fn resize_to(m: &mut Machine, s: GuestPtr, n: u32, c: u8) {
    let len = length(m, s);
    if n > len {
        append_bytes(m, s, &vec![c; (n - len) as usize]);
    } else if n < len {
        mutate(m, s, n, len - n, 0);
    }
}

fn resize(m: &mut Machine) {
    let (s, n): (GuestPtr, u32) = m.args();
    resize_to(m, s, n, 0);
}

fn resize_char(m: &mut Machine) {
    let (s, n, c): (GuestPtr, u32, u8) = m.args();
    resize_to(m, s, n, c);
}

fn replace_cstr(m: &mut Machine) {
    let (s, pos, n1, p): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    replace_bytes(m, s, pos, n1, &bytes);
    m.ret_u32(s);
}

fn replace_str(m: &mut Machine) {
    let (s, pos, n1, o): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let bytes = contents(m, o);
    replace_bytes(m, s, pos, n1, &bytes);
    m.ret_u32(s);
}

fn scan_set(hay: &[u8], set: &[u8], pos: u32, member: bool, last: bool) -> u32 {
    if hay.is_empty() {
        return NPOS;
    }
    let hit = |c: &u8| set.contains(c) == member;
    let r = if last {
        let start = (pos as usize).min(hay.len() - 1);
        (0..=start).rev().find(|&i| hit(&hay[i]))
    } else {
        (pos as usize..hay.len()).find(|&i| hit(&hay[i]))
    };
    r.map(|i| i as u32).unwrap_or(NPOS)
}

fn find_first_of_cstr(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let set = m.mem().cstr_bytes(c).to_vec();
    m.ret_u32(scan_set(&hay, &set, pos, true, false));
}

fn find_first_not_of_cstr(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let set = m.mem().cstr_bytes(c).to_vec();
    m.ret_u32(scan_set(&hay, &set, pos, false, false));
}

fn find_last_not_of_cstr(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let set = m.mem().cstr_bytes(c).to_vec();
    m.ret_u32(scan_set(&hay, &set, pos, false, true));
}

fn find_last_not_of_str(m: &mut Machine) {
    let (s, o, pos): (GuestPtr, GuestPtr, u32) = m.args();
    let hay = contents(m, s);
    let set = contents(m, o);
    m.ret_u32(scan_set(&hay, &set, pos, false, true));
}

fn insert_str(m: &mut Machine) {
    let (s, pos, o): (GuestPtr, u32, GuestPtr) = m.args();
    if pos > length(m, s) {
        super::except::throw_std(m, "St12out_of_range", "basic_string::insert");
    }
    let bytes = contents(m, o);
    replace_bytes(m, s, pos, 0, &bytes);
    m.ret_u32(s);
}

fn set_bytes(m: &Machine, p: GuestPtr, n: u32) -> Vec<u8> {
    m.mem().bytes(p, n).to_vec()
}

fn find_last_of_n(m: &mut Machine) {
    let (s, c, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let set = set_bytes(m, c, n);
    let r = if hay.is_empty() || set.is_empty() {
        NPOS
    } else {
        let start = (pos as usize).min(hay.len() - 1);
        (0..=start).rev().find(|&i| set.contains(&hay[i])).map(|i| i as u32).unwrap_or(NPOS)
    };
    m.ret_u32(r);
}

fn find_first_of_n(m: &mut Machine) {
    let (s, c, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let set = set_bytes(m, c, n);
    let r = (pos as usize..hay.len()).find(|&i| set.contains(&hay[i])).map(|i| i as u32).unwrap_or(NPOS);
    m.ret_u32(r);
}

fn find_first_not_of_n(m: &mut Machine) {
    let (s, c, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let hay = contents(m, s);
    let set = set_bytes(m, c, n);
    let r = (pos as usize..hay.len()).find(|&i| !set.contains(&hay[i])).map(|i| i as u32).unwrap_or(NPOS);
    m.ret_u32(r);
}

fn rep_dispose(m: &mut Machine) {
    let (rep, _alloc): (GuestPtr, GuestPtr) = m.args();
    dispose(m, rep);
}

fn replace_safe(m: &mut Machine) {
    let (s, pos, n1, p, n2): (GuestPtr, u32, u32, GuestPtr, u32) = m.args();
    let bytes = if n2 == 0 { Vec::new() } else { m.mem().bytes(p, n2).to_vec() };
    replace_bytes(m, s, pos, n1, &bytes);
    m.ret_u32(s);
}

fn insert_cstr(m: &mut Machine) {
    let (s, pos, p): (GuestPtr, u32, GuestPtr) = m.args();
    if pos > length(m, s) {
        super::except::throw_std(m, "St12out_of_range", "basic_string::insert");
    }
    let bytes = m.mem().cstr_bytes(p).to_vec();
    replace_bytes(m, s, pos, 0, &bytes);
    m.ret_u32(s);
}

fn insert_cstr_n(m: &mut Machine) {
    let (s, pos, p, n): (GuestPtr, u32, GuestPtr, u32) = m.args();
    if pos > length(m, s) {
        super::except::throw_std(m, "St12out_of_range", "basic_string::insert");
    }
    let bytes = m.mem().bytes(p, n).to_vec();
    replace_bytes(m, s, pos, 0, &bytes);
    m.ret_u32(s);
}

fn insert_str_range(m: &mut Machine) {
    let (s, pos1, o, pos2, n): (GuestPtr, u32, GuestPtr, u32, u32) = m.args();
    if pos1 > length(m, s) {
        super::except::throw_std(m, "St12out_of_range", "basic_string::insert");
    }
    let bytes = sub_range(m, o, pos2, n, "basic_string::insert");
    replace_bytes(m, s, pos1, 0, &bytes);
    m.ret_u32(s);
}

fn replace_iter_chars(m: &mut Machine) {
    let (s, i1, i2, k1, k2): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let base = data_ptr(m, s);
    let bytes = if k2 > k1 { m.mem().bytes(k1, k2 - k1).to_vec() } else { Vec::new() };
    replace_bytes(m, s, i1.wrapping_sub(base), i2.saturating_sub(i1), &bytes);
    m.ret_u32(s);
}

fn push_back(m: &mut Machine) {
    let (s, c): (GuestPtr, u8) = m.args();
    append_bytes(m, s, &[c]);
}

fn throw_runtime_error(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let text = if p == 0 { String::new() } else { m.mem().cstr(p) };
    super::except::throw_std(m, "St13runtime_error", &text);
}

fn find_first_not_of_char(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, u8, u32) = m.args();
    let hay = contents(m, s);
    let r = (pos as usize..hay.len()).find(|&i| hay[i] != c).map(|i| i as u32).unwrap_or(NPOS);
    m.ret_u32(r);
}

fn find_last_not_of_char(m: &mut Machine) {
    let (s, c, pos): (GuestPtr, u8, u32) = m.args();
    let hay = contents(m, s);
    let r = if hay.is_empty() {
        NPOS
    } else {
        let start = (pos as usize).min(hay.len() - 1);
        (0..=start).rev().find(|&i| hay[i] != c).map(|i| i as u32).unwrap_or(NPOS)
    };
    m.ret_u32(r);
}

fn sub_range(m: &mut Machine, s: GuestPtr, pos: u32, n: u32, what: &str) -> Vec<u8> {
    let hay = contents(m, s);
    if pos as usize > hay.len() {
        super::except::throw_std(m, "St12out_of_range", what);
    }
    let end = (pos as usize).saturating_add(n as usize).min(hay.len());
    hay[pos as usize..end].to_vec()
}

fn compare_range_cstr(m: &mut Machine) {
    let (s, pos, n, c): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let a = sub_range(m, s, pos, n, "basic_string::compare");
    let b = m.mem().cstr_bytes(c).to_vec();
    m.ret_i32(cmp(&a, &b));
}

fn compare_range_cstr_n(m: &mut Machine) {
    let (s, pos, n, c, n2): (GuestPtr, u32, u32, GuestPtr, u32) = m.args();
    let a = sub_range(m, s, pos, n, "basic_string::compare");
    let b = m.mem().bytes(c, n2).to_vec();
    m.ret_i32(cmp(&a, &b));
}

fn insert_fill(m: &mut Machine) {
    let (s, pos, n, c): (GuestPtr, u32, u32, u32) = m.args();
    if pos > length(m, s) {
        super::except::throw_std(m, "St12out_of_range", "basic_string::insert");
    }
    replace_bytes(m, s, pos, 0, &vec![c as u8; n as usize]);
    m.ret_u32(s);
}

fn compare_range_str(m: &mut Machine) {
    let (s, pos, n, o): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let a = sub_range(m, s, pos, n, "basic_string::compare");
    let b = contents(m, o);
    m.ret_i32(cmp(&a, &b));
}

fn unshare_leaked(m: &mut Machine, s: GuestPtr) {
    let rep = rep_of(m, s);
    let er = empty_rep(m);
    if rep != er && refcount(m, rep) < 0 {
        m.mem_mut().write_u32(rep + 8, 0);
    }
}

fn swap(m: &mut Machine) {
    let (s, o): (GuestPtr, GuestPtr) = m.args();
    unshare_leaked(m, s);
    unshare_leaked(m, o);
    let a = m.mem().read_u32(s);
    let b = m.mem().read_u32(o);
    m.mem_mut().write_u32(s, b);
    m.mem_mut().write_u32(o, a);
}

fn append_fill(m: &mut Machine) {
    let (s, n, c): (GuestPtr, u32, u32) = m.args();
    let bytes = vec![c as u8; n as usize];
    append_bytes(m, s, &bytes);
    m.ret_u32(s);
}

fn replace_cstr_n(m: &mut Machine) {
    let (s, pos, n1, p, n2): (GuestPtr, u32, u32, GuestPtr, u32) = m.args();
    let bytes = m.mem().bytes(p, n2).to_vec();
    replace_bytes(m, s, pos, n1, &bytes);
    m.ret_u32(s);
}

fn ctor_substr(m: &mut Machine) {
    let (s, o, pos, n): (GuestPtr, GuestPtr, u32, u32) = m.args();
    let part = sub_range(m, o, pos, n, "basic_string::basic_string");
    construct(m, s, &part);
    m.ret_u32(s);
}

fn ctor_fill(m: &mut Machine) {
    let (s, n, c, _alloc): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let bytes = vec![c as u8; n as usize];
    construct(m, s, &bytes);
    m.ret_u32(s);
}

fn s_max_size(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, (u32::MAX - 12 - 1) / 4);
    p
}

fn s_terminal(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().fill(p, 0, 4);
    p
}

fn ctor_default(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let er = empty_rep(m);
    m.mem_mut().write_u32(s, er + REP);
    m.ret_u32(s);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNKSs12find_last_ofEPKcm", find_last_of_cstr),
    ("__ZNKSs13find_first_ofEPKcm", find_first_of_cstr),
    ("__ZNKSs17find_first_not_ofEPKcm", find_first_not_of_cstr),
    ("__ZNKSs16find_last_not_ofEPKcm", find_last_not_of_cstr),
    ("__ZNKSs16find_last_not_ofERKSsm", find_last_not_of_str),
    ("__ZNSs6insertEmRKSs", insert_str),
    ("__ZNKSs12find_last_ofEPKcmm", find_last_of_n),
    ("__ZNKSs13find_first_ofEPKcmm", find_first_of_n),
    ("__ZNKSs17find_first_not_ofEPKcmm", find_first_not_of_n),
    ("__ZNKSs17find_first_not_ofEcm", find_first_not_of_char),
    ("__ZNSs4_Rep10_M_disposeERKSaIcE", rep_dispose),
    ("__ZNSs15_M_replace_safeEmmPKcm", replace_safe),
    ("__ZNSs6insertEmPKc", insert_cstr),
    ("__ZNSs6insertEmPKcm", insert_cstr_n),
    ("__ZNSs6insertEmRKSsmm", insert_str_range),
    ("__ZNSs7replaceEN9__gnu_cxx17__normal_iteratorIPcSsEES2_NS0_IPKcSsEES5_", replace_iter_chars),
    ("__ZNSs7replaceEN9__gnu_cxx17__normal_iteratorIPcSsEES2_PKcS4_", replace_iter_chars),
    ("__ZNSs7replaceEN9__gnu_cxx17__normal_iteratorIPcSsEES2_S1_S1_", replace_iter_chars),
    ("__ZNSs9push_backEc", push_back),
    ("__ZSt21__throw_runtime_errorPKc", throw_runtime_error),
    ("__ZNKSs16find_last_not_ofEcm", find_last_not_of_char),
    ("__ZNKSs7compareEmmPKc", compare_range_cstr),
    ("__ZNKSs7compareEmmPKcm", compare_range_cstr_n),
    ("__ZNSs6insertEmmc", insert_fill),
    ("__ZNKSs7compareEmmRKSs", compare_range_str),
    ("__ZNSs4swapERSs", swap),
    ("__ZNSs6appendEmc", append_fill),
    ("__ZNSs7replaceEmmPKcm", replace_cstr_n),
    ("__ZNSsC1ERKSsmm", ctor_substr),
    ("__ZNSsC2ERKSsmm", ctor_substr),
    ("__ZNSsC1EmcRKSaIcE", ctor_fill),
    ("__ZNSsC2EmcRKSaIcE", ctor_fill),
    ("__ZNKSs3endEv", const_end),
    ("__ZNKSs4dataEv", c_str),
    ("__ZNKSs4findEPKcm", find_cstr),
    ("__ZNKSs4findERKSsm", find_string),
    ("__ZNKSs4sizeEv", size),
    ("__ZNKSs6lengthEv", size),
    ("__ZNKSs5beginEv", c_str),
    ("__ZNKSs5c_strEv", c_str),
    ("__ZNKSs5emptyEv", empty),
    ("__ZNKSs5rfindEPKcm", rfind_cstr),
    ("__ZNKSs5rfindEPKcmm", rfind_n),
    ("__ZNSs14_M_replace_auxEmmmc", replace_aux),
    ("__ZNKSsixEm", const_index),
    ("__ZNSaIcEC1Ev", allocator_noop),
    ("__ZNSaIcEC2Ev", allocator_noop),
    ("__ZNSaIcEC1ERKS_", allocator_copy),
    ("__ZNSaIcEC2ERKS_", allocator_copy),
    ("__ZNSaIcED1Ev", allocator_noop),
    ("__ZNSaIcED2Ev", allocator_noop),
    ("__ZNSs12_Alloc_hiderC1EPcRKSaIcE", alloc_hider_ctor),
    ("__ZNSs12_Alloc_hiderC2EPcRKSaIcE", alloc_hider_ctor),
    ("__ZNSs12_S_empty_repEv", s_empty_rep),
    ("__ZNSs13_S_copy_charsEPcPKcS1_", s_copy_chars),
    ("__ZNSs3endEv", mut_end),
    ("__ZNSs5beginEv", mut_begin),
    ("__ZNSsixEm", mut_index),
    ("__ZNSs2atEm", mut_at),
    ("__ZNKSs2atEm", const_at),
    ("__ZNSs4_Rep10_M_refdataEv", rep_refdata),
    ("__ZNSs4_Rep26_M_set_length_and_sharableEm", rep_set_length_and_sharable),
    ("__ZNSs4_Rep9_S_createEmmRKSaIcE", rep_s_create),
    ("__ZNSs5clearEv", clear),
    ("__ZNSs6appendEPKc", append_cstr),
    ("__ZNSs6assignEPKc", assign_cstr),
    ("__ZNSs6rbeginEv", rbegin),
    ("__ZNSs4rendEv", rend),
    ("__ZNSs6resizeEm", resize),
    ("__ZNSs6resizeEmc", resize_char),
    ("__ZNSs7replaceEmmPKc", replace_cstr),
    ("__ZNSs7replaceEmmRKSs", replace_str),
    ("__ZNSsC1Ev", ctor_default),
    ("__ZNSsC1ERKSaIcE", ctor_default),
    ("__ZNSsC2ERKSaIcE", ctor_default),
    ("__ZNSsC2Ev", ctor_default),
    ("__ZNSsaSEPKc", assign_cstr),
    ("__ZNSsaSERKSs", assign_str),
    ("__ZNSspLEPKc", append_cstr),
    ("__ZNSspLERKSs", append_str),
    ("__ZNSspLEc", append_char),
    ("__ZNSs4_Rep10_M_destroyERKSaIcE", rep_destroy),
    ("__ZNKSs4findEPKcmm", find),
    ("__ZNKSs4findEcm", find_char),
    ("__ZNKSs5rfindEcm", rfind_char),
    ("__ZNKSs6substrEmm", substr),
    ("__ZNKSs7compareEPKc", compare_cstr),
    ("__ZNKSs7compareERKSs", compare_str),
    ("__ZNSs12_M_leak_hardEv", leak_hard),
    ("__ZNSs5eraseEmm", erase),
    ("__ZNSs5eraseEN9__gnu_cxx17__normal_iteratorIPcSsEE", erase_at),
    ("__ZNSs5eraseEN9__gnu_cxx17__normal_iteratorIPcSsEES2_", erase_range),
    ("__ZNSs6appendEPKcm", append_cstr_n),
    ("__ZNSs6appendERKSs", append_str),
    ("__ZNSs6appendERKSsmm", append_str_range),
    ("__ZNSs6assignEPKcm", assign_cstr_n),
    ("__ZNSs6assignERKSs", assign_str),
    ("__ZNSs6assignERKSsmm", assign_str_range),
    ("__ZNKSs4copyEPcmm", copy_out),
    ("__ZNKSs9_M_ibeginEv", internal_begin),
    ("__ZNKSs7_M_iendEv", internal_end),
    ("__ZNSs7reserveEm", reserve),
    ("__ZNSs9_M_mutateEmmm", mutate_fn),
    ("__ZNSsC1EPKcRKSaIcE", ctor_cstr),
    ("__ZNSsC2EPKcRKSaIcE", ctor_cstr),
    ("__ZNSsC1EPKcmRKSaIcE", ctor_cstr_n),
    ("__ZNSsC2EPKcmRKSaIcE", ctor_cstr_n),
    ("__ZNSsC1ERKSs", ctor_copy),
    ("__ZNSsC2ERKSs", ctor_copy),
    ("__ZNSsD1Ev", dtor),
    ("__ZNSsD2Ev", dtor),
];

pub const DATA: &[(&str, crate::frameworks::DataFn)] =
    &[("__ZNSs4_Rep20_S_empty_rep_storageE", empty_rep_data), ("__ZNSs4_Rep11_S_terminalE", s_terminal), ("__ZNSs4_Rep11_S_max_sizeE", s_max_size)];

pub fn assign_reserving(m: &mut Machine, s: GuestPtr, bytes: &[u8], reserve: u32) {
    let old = rep_of(m, s);
    let rep = create_rep(m, reserve.max(bytes.len() as u32), 0);
    m.mem_mut().write_bytes(rep + REP, bytes);
    set_length(m, rep, bytes.len() as u32);
    m.mem_mut().write_u32(s, rep + REP);
    dispose(m, old);
}
