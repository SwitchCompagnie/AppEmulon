use super::except::{throw_std, type_info};
use super::libcxx;
use crate::frameworks::DataFn;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::io::Write;

const IOS_FLAGS: u32 = 4;
const IOS_PRECISION: u32 = 8;
const IOS_WIDTH: u32 = 12;
const IOS_STATE: u32 = 16;
const IOS_EXCEPTIONS: u32 = 20;
const IOS_RDBUF: u32 = 24;
const IOS_LOC: u32 = 28;
const IOS_FN: u32 = 32;
const IOS_INDEX: u32 = 36;
const IOS_IARRAY: u32 = 48;
const IOS_PARRAY: u32 = 60;
const IOS_TIE: u32 = 72;
const IOS_FILL: u32 = 76;
const IOS_SIZE: u32 = 80;

const SB_LOC: u32 = 4;
const SB_EBACK: u32 = 8;
const SB_GPTR: u32 = 12;
const SB_EGPTR: u32 = 16;
const SB_PPTR: u32 = 24;
const SB_EPPTR: u32 = 28;
const SB_SIZE: u32 = 32;

const SLOT_SYNC: u32 = 6;
const SLOT_XSGETN: u32 = 8;
const SLOT_UNDERFLOW: u32 = 9;
const SLOT_UFLOW: u32 = 10;
const SLOT_PBACKFAIL: u32 = 11;
const SLOT_XSPUTN: u32 = 12;
const SLOT_OVERFLOW: u32 = 13;

const BADBIT: u32 = 1;
const EOFBIT: u32 = 2;
const FAILBIT: u32 = 4;

const F_BOOLALPHA: u32 = 0x1;
const F_DEC: u32 = 0x2;
const F_FIXED: u32 = 0x4;
const F_HEX: u32 = 0x8;
const F_INTERNAL: u32 = 0x10;
const F_LEFT: u32 = 0x20;
const F_OCT: u32 = 0x40;
const F_RIGHT: u32 = 0x80;
const F_SCIENTIFIC: u32 = 0x100;
const F_SHOWBASE: u32 = 0x200;
const F_SHOWPOINT: u32 = 0x400;
const F_SHOWPOS: u32 = 0x800;
const F_SKIPWS: u32 = 0x1000;
const F_UNITBUF: u32 = 0x2000;
const F_UPPERCASE: u32 = 0x4000;

const EOF: u32 = 0xffff_ffff;

const TI_IOS_BASE: &str = "NSt3__18ios_baseE";
const TI_STREAMBUF: &str = "NSt3__115basic_streambufIcNS_11char_traitsIcEEEE";
const TI_ISTREAM: &str = "NSt3__113basic_istreamIcNS_11char_traitsIcEEEE";
const TI_OSTREAM: &str = "NSt3__113basic_ostreamIcNS_11char_traitsIcEEEE";
const TI_IOSTREAM: &str = "NSt3__114basic_iostreamIcNS_11char_traitsIcEEEE";
const TI_STDOUTBUF: &str = "NSt3__111__stdoutbufIcEE";
const TI_STDINBUF: &str = "NSt3__110__stdinbufIcEE";

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
enum Facet {
    CtypeChar,
    CtypeWchar,
    NumpunctChar,
    NumpunctWchar,
    CodecvtChar,
    CollateChar,
    NumGetChar,
    NumPutChar,
    TimePutChar,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Imp {
    refs: u32,
    facets: Vec<(u32, GuestPtr)>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(with = "crate::savestate::static_keys")]
    tramps: HashMap<&'static str, GuestPtr>,
    #[serde(with = "crate::savestate::static_keys")]
    vtables: HashMap<&'static str, GuestPtr>,
    ids: HashMap<GuestPtr, Facet>,
    id_of: HashMap<Facet, GuestPtr>,
    facets: HashMap<Facet, GuestPtr>,
    classic: GuestPtr,
    cout: GuestPtr,
    #[serde(default)]
    cerr: GuestPtr,
    #[serde(default)]
    cin: GuestPtr,
    #[serde(default)]
    imps: HashMap<GuestPtr, Imp>,
    #[serde(default)]
    next_id: u32,
}

fn tramp(m: &mut Machine, name: &'static str, f: HostFn) -> GuestPtr {
    if let Some(p) = m.fw.cxx.libcxx_io.tramps.get(name) {
        return *p;
    }
    let p = crate::dyld::host_fn_trampoline(m, name, f);
    m.fw.cxx.libcxx_io.tramps.insert(name, p);
    p
}

fn sign_char(c: u32) -> u32 {
    c as u8 as i8 as i32 as u32
}

fn classic(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.libcxx_io.classic == 0 {
        let p = m.alloc_static(12);
        let name = m.alloc_static_cstr("C");
        m.mem_mut().write_u32(p, 1);
        m.mem_mut().write_u32(p + 4, name);
        m.mem_mut().write_u32(p + 8, p);
        m.fw.cxx.libcxx_io.classic = p;
    }
    m.fw.cxx.libcxx_io.classic
}

fn facet_id(m: &mut Machine, f: Facet) -> GuestPtr {
    if let Some(p) = m.fw.cxx.libcxx_io.id_of.get(&f) {
        return *p;
    }
    let p = m.alloc_static(8);
    m.mem_mut().fill(p, 0, 8);
    m.fw.cxx.libcxx_io.ids.insert(p, f);
    m.fw.cxx.libcxx_io.id_of.insert(f, p);
    p
}

fn id_ctype_char(m: &mut Machine) -> GuestPtr {
    facet_id(m, Facet::CtypeChar)
}

fn id_ctype_wchar(m: &mut Machine) -> GuestPtr {
    facet_id(m, Facet::CtypeWchar)
}

fn id_numpunct_char(m: &mut Machine) -> GuestPtr {
    facet_id(m, Facet::NumpunctChar)
}

fn id_numpunct_wchar(m: &mut Machine) -> GuestPtr {
    facet_id(m, Facet::NumpunctWchar)
}

fn id_codecvt_char(m: &mut Machine) -> GuestPtr {
    facet_id(m, Facet::CodecvtChar)
}

fn id_collate_char(m: &mut Machine) -> GuestPtr {
    facet_id(m, Facet::CollateChar)
}

fn id_num_get_char(m: &mut Machine) -> GuestPtr {
    facet_id(m, Facet::NumGetChar)
}

fn id_num_put_char(m: &mut Machine) -> GuestPtr {
    facet_id(m, Facet::NumPutChar)
}

fn id_time_put_char(m: &mut Machine) -> GuestPtr {
    facet_id(m, Facet::TimePutChar)
}

fn id_index(m: &mut Machine, id: GuestPtr) -> u32 {
    let cur = m.mem().read_i32(id + 4);
    if cur > 0 {
        return cur as u32 - 1;
    }
    m.fw.cxx.libcxx_io.next_id += 1;
    let n = m.fw.cxx.libcxx_io.next_id;
    m.mem_mut().write_u32(id, u32::MAX);
    m.mem_mut().write_u32(id + 4, n);
    n - 1
}

fn locale_id_get(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let r = id_index(m, this);
    m.ret_u32(r);
}

fn is_standard_facet(m: &Machine, f: GuestPtr) -> bool {
    m.fw.cxx.libcxx_io.facets.values().any(|p| *p == f)
}

fn facet_add_shared(m: &mut Machine, f: GuestPtr) {
    if is_standard_facet(m, f) {
        return;
    }
    let v = m.mem().read_i32(f + 4).wrapping_add(1);
    m.mem_mut().write_u32(f + 4, v as u32);
}

fn facet_release_shared(m: &mut Machine, f: GuestPtr) {
    if is_standard_facet(m, f) {
        return;
    }
    let v = m.mem().read_i32(f + 4).wrapping_sub(1);
    m.mem_mut().write_u32(f + 4, v as u32);
    if v == -1 {
        vcall(m, f, 2, &[]);
    }
}

fn loc_retain(m: &mut Machine, imp: GuestPtr) {
    if let Some(i) = m.fw.cxx.libcxx_io.imps.get_mut(&imp) {
        i.refs += 1;
    }
}

fn loc_release(m: &mut Machine, imp: GuestPtr) {
    let Some(i) = m.fw.cxx.libcxx_io.imps.get_mut(&imp) else { return };
    i.refs = i.refs.saturating_sub(1);
    if i.refs > 0 {
        return;
    }
    let Some(gone) = m.fw.cxx.libcxx_io.imps.remove(&imp) else { return };
    m.heap.free(imp);
    for (_, f) in gone.facets {
        facet_release_shared(m, f);
    }
}

fn installed_facet(m: &mut Machine, loc: GuestPtr, id: GuestPtr) -> Option<GuestPtr> {
    let imp = m.mem().read_u32(loc);
    if !m.fw.cxx.libcxx_io.imps.contains_key(&imp) {
        return None;
    }
    let idx = id_index(m, id);
    let i = m.fw.cxx.libcxx_io.imps.get(&imp)?;
    i.facets.iter().find(|(k, _)| *k == idx).map(|(_, f)| *f)
}

fn lookup_facet(m: &mut Machine, loc: GuestPtr, id: GuestPtr) -> Option<GuestPtr> {
    if let Some(f) = installed_facet(m, loc, id) {
        return Some(f);
    }
    let f = m.fw.cxx.libcxx_io.ids.get(&id).copied()?;
    Some(facet(m, f))
}

fn locale_install_ctor(m: &mut Machine) {
    let (this, other, f, idx): (GuestPtr, GuestPtr, GuestPtr, i32) = m.args();
    let base = m.mem().read_u32(other);
    if f == 0 {
        loc_retain(m, base);
        m.mem_mut().write_u32(this, base);
        m.ret_u32(this);
        return;
    }
    let mut facets = m.fw.cxx.libcxx_io.imps.get(&base).map(|i| i.facets.clone()).unwrap_or_default();
    for (_, g) in &facets {
        facet_add_shared(m, *g);
    }
    facet_add_shared(m, f);
    let idx = idx as u32;
    match facets.iter().position(|(k, _)| *k == idx) {
        Some(pos) => {
            let old = facets[pos].1;
            facets[pos].1 = f;
            facet_release_shared(m, old);
        }
        None => facets.push((idx, f)),
    }
    let imp = m.heap.alloc(12);
    m.mem_mut().write_u32(imp, 0);
    m.mem_mut().write_u32(imp + 4, 0);
    m.mem_mut().write_u32(imp + 8, imp);
    m.fw.cxx.libcxx_io.imps.insert(imp, Imp { refs: 1, facets });
    m.mem_mut().write_u32(this, imp);
    m.ret_u32(this);
}

fn facet_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn facet_destroyed(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.crash(&format!("a facet of the classic std::__1::locale ({this:#x}) lost its last reference; classic facets are never freed"));
}

fn ct_toupper(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(sign_char((c as u8).to_ascii_uppercase() as u32));
}

fn ct_tolower(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(sign_char((c as u8).to_ascii_lowercase() as u32));
}

fn ct_map_range(m: &mut Machine, upper: bool) {
    let (_this, lo, hi): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut p = lo;
    while p < hi {
        let c = m.mem().read_u8(p);
        let r = if upper { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
        m.mem_mut().write_u8(p, r);
        p += 1;
    }
    m.ret_u32(hi);
}

fn ct_toupper_range(m: &mut Machine) {
    ct_map_range(m, true)
}

fn ct_tolower_range(m: &mut Machine) {
    ct_map_range(m, false)
}

fn ct_widen(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(sign_char(c));
}

fn ct_widen_range(m: &mut Machine) {
    let (_this, lo, hi, to): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if hi > lo {
        m.mem_mut().copy_within(lo, to, hi - lo);
    }
    m.ret_u32(hi);
}

fn ct_narrow(m: &mut Machine) {
    let (_this, c, _dfault): (GuestPtr, u32, u32) = m.args();
    m.ret_u32(sign_char(c));
}

fn ct_narrow_range(m: &mut Machine) {
    let (_this, lo, hi, _dfault, to): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if hi > lo {
        m.mem_mut().copy_within(lo, to, hi - lo);
    }
    m.ret_u32(hi);
}

fn wide_bits(c: u32) -> u32 {
    crate::libc::ctype::class_bits(c)
}

fn wct_is(m: &mut Machine) {
    let (_this, mask, c): (GuestPtr, u32, u32) = m.args();
    m.ret_bool(wide_bits(c) & mask != 0);
}

fn wct_is_range(m: &mut Machine) {
    let (_this, lo, hi, vec): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut p = lo;
    let mut out = vec;
    while p < hi {
        let c = m.mem().read_u32(p);
        m.mem_mut().write_u32(out, wide_bits(c));
        p += 4;
        out += 4;
    }
    m.ret_u32(hi);
}

fn wct_scan(m: &mut Machine, want: bool) {
    let (_this, mask, lo, hi): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let mut p = lo;
    while p < hi {
        let c = m.mem().read_u32(p);
        if (wide_bits(c) & mask != 0) == want {
            break;
        }
        p += 4;
    }
    m.ret_u32(p);
}

fn wct_scan_is(m: &mut Machine) {
    wct_scan(m, true)
}

fn wct_scan_not(m: &mut Machine) {
    wct_scan(m, false)
}

fn wide_case(c: u32, upper: bool) -> u32 {
    if c < 0x80 {
        let b = c as u8;
        (if upper { b.to_ascii_uppercase() } else { b.to_ascii_lowercase() }) as u32
    } else {
        c
    }
}

fn wct_toupper(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(wide_case(c, true));
}

fn wct_tolower(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(wide_case(c, false));
}

fn wct_map_range(m: &mut Machine, upper: bool) {
    let (_this, lo, hi): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut p = lo;
    while p < hi {
        let c = m.mem().read_u32(p);
        m.mem_mut().write_u32(p, wide_case(c, upper));
        p += 4;
    }
    m.ret_u32(hi);
}

fn wct_toupper_range(m: &mut Machine) {
    wct_map_range(m, true)
}

fn wct_tolower_range(m: &mut Machine) {
    wct_map_range(m, false)
}

fn btowc(c: u32) -> u32 {
    let b = c & 0xff;
    if b == 0xff { EOF } else { b }
}

fn wct_widen(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(btowc(c));
}

fn wct_widen_range(m: &mut Machine) {
    let (_this, lo, hi, to): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut p = lo;
    let mut out = to;
    while p < hi {
        let c = m.mem().read_u8(p) as u32;
        m.mem_mut().write_u32(out, btowc(c));
        p += 1;
        out += 4;
    }
    m.ret_u32(hi);
}

fn wct_narrow(m: &mut Machine) {
    let (_this, c, dfault): (GuestPtr, u32, u32) = m.args();
    m.ret_u32(if c < 256 { sign_char(c) } else { sign_char(dfault) });
}

fn wct_narrow_range(m: &mut Machine) {
    let (_this, lo, hi, dfault, to): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let mut p = lo;
    let mut out = to;
    while p < hi {
        let c = m.mem().read_u32(p);
        m.mem_mut().write_u8(out, if c < 256 { c as u8 } else { dfault as u8 });
        p += 4;
        out += 1;
    }
    m.ret_u32(hi);
}

fn np_decimal(m: &mut Machine) {
    m.ret_u32(b'.' as u32);
}

fn np_thousands(m: &mut Machine) {
    m.ret_u32(b',' as u32);
}

fn np_grouping(m: &mut Machine) {
    let (dest, _this): (GuestPtr, GuestPtr) = m.args();
    libcxx::construct(m, dest, b"");
}

fn np_truename(m: &mut Machine) {
    let (dest, _this): (GuestPtr, GuestPtr) = m.args();
    libcxx::construct(m, dest, b"true");
}

fn np_falsename(m: &mut Machine) {
    let (dest, _this): (GuestPtr, GuestPtr) = m.args();
    libcxx::construct(m, dest, b"false");
}

fn wnp_truename(m: &mut Machine) {
    let (dest, _this): (GuestPtr, GuestPtr) = m.args();
    let u: Vec<u32> = "true".chars().map(|c| c as u32).collect();
    libcxx::construct_wide(m, dest, &u);
}

fn wnp_falsename(m: &mut Machine) {
    let (dest, _this): (GuestPtr, GuestPtr) = m.args();
    let u: Vec<u32> = "false".chars().map(|c| c as u32).collect();
    libcxx::construct_wide(m, dest, &u);
}

fn wnp_grouping(m: &mut Machine) {
    let (dest, _this): (GuestPtr, GuestPtr) = m.args();
    libcxx::construct(m, dest, b"");
}

fn cvt_noconv(m: &mut Machine) {
    let (_this, _st, from, _from_end, from_next, to, _to_end, to_next): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.mem_mut().write_u32(from_next, from);
    m.mem_mut().write_u32(to_next, to);
    m.ret_u32(3);
}

fn cvt_unshift(m: &mut Machine) {
    let (_this, _st, to, _to_end, to_next): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.mem_mut().write_u32(to_next, to);
    m.ret_u32(3);
}

fn cvt_one(m: &mut Machine) {
    m.ret_u32(1);
}

fn cvt_length(m: &mut Machine) {
    let (_this, _st, from, end, max): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    m.ret_u32((end.saturating_sub(from)).min(max));
}

fn coll_compare(m: &mut Machine) {
    let (_this, lo1, hi1, lo2, hi2): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let a = m.mem().bytes(lo1, hi1 - lo1).to_vec();
    let b = m.mem().bytes(lo2, hi2 - lo2).to_vec();
    let r = match a.iter().map(|c| *c as i8).cmp(b.iter().map(|c| *c as i8)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    m.ret_i32(r);
}

fn coll_transform(m: &mut Machine) {
    let (dest, _this, lo, hi): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let a = m.mem().bytes(lo, hi - lo).to_vec();
    libcxx::construct(m, dest, &a);
}

fn coll_hash(m: &mut Machine) {
    let (_this, lo, hi): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut h: u32 = 0;
    let sr = 24;
    let mask = 0xfu32 << (sr + 4);
    let mut p = lo;
    while p < hi {
        h = (h << 4).wrapping_add(sign_char(m.mem().read_u8(p) as u32));
        let g = h & mask;
        h ^= g | (g >> sr);
        p += 1;
    }
    m.ret_u32(h);
}

fn it_peek(m: &mut Machine, sb: &mut GuestPtr) -> Option<u8> {
    if *sb == 0 {
        return None;
    }
    let c = sgetc(m, *sb);
    if c == EOF {
        *sb = 0;
        None
    } else {
        Some(c as u8)
    }
}

fn int_base(flags: u32) -> u32 {
    match flags & (F_DEC | F_OCT | F_HEX) {
        F_OCT => 8,
        F_HEX => 16,
        0 => 0,
        _ => 10,
    }
}

fn scan_integral(m: &mut Machine, sb: &mut GuestPtr, base: u32) -> Vec<u8> {
    let atoms = b"0123456789abcdefABCDEFxX+-";
    let mut a: Vec<u8> = Vec::new();
    while let Some(ch) = it_peek(m, sb) {
        if a.is_empty() && (ch == b'+' || ch == b'-') {
            a.push(ch);
            sbumpc(m, *sb);
            continue;
        }
        let Some(f) = atoms.iter().position(|x| *x == ch) else { break };
        if f >= 24 {
            break;
        }
        match base {
            8 | 10 if f >= base as usize => break,
            16 if f >= 22 => {
                if !a.is_empty() && a.len() <= 2 && *a.last().unwrap_or(&0) == b'0' {
                    a.push(ch);
                    sbumpc(m, *sb);
                    continue;
                }
                break;
            }
            _ => {}
        }
        a.push(ch);
        sbumpc(m, *sb);
    }
    a
}

fn scan_float(m: &mut Machine, sb: &mut GuestPtr) -> Vec<u8> {
    let mut a: Vec<u8> = Vec::new();
    while let Some(ch) = it_peek(m, sb) {
        let ok = match ch {
            b'+' | b'-' => a.is_empty() || matches!(a.last(), Some(b'e' | b'E' | b'p' | b'P')),
            b'.' => !a.contains(&b'.'),
            _ => b"0123456789abcdefABCDEFxXpPiInN".contains(&ch),
        };
        if !ok {
            break;
        }
        a.push(ch);
        sbumpc(m, *sb);
    }
    a
}

fn to_signed(a: &[u8], base: u32, bits: u32, err: &mut u32) -> i128 {
    let max = (1i128 << (bits - 1)) - 1;
    let min = -max - 1;
    match parse_integral(a, base) {
        None => {
            *err |= FAILBIT;
            0
        }
        Some((neg, mag)) => {
            let v = if neg { -(mag as i128) } else { mag as i128 };
            if v < min {
                *err |= FAILBIT;
                min
            } else if v > max {
                *err |= FAILBIT;
                max
            } else {
                v
            }
        }
    }
}

fn to_unsigned(a: &[u8], base: u32, bits: u32, err: &mut u32) -> u128 {
    let max = (1u128 << bits) - 1;
    match parse_integral(a, base) {
        None => {
            *err |= FAILBIT;
            0
        }
        Some((_, mag)) if mag > max => {
            *err |= FAILBIT;
            max
        }
        Some((neg, mag)) => {
            if neg {
                mag.wrapping_neg() & max
            } else {
                mag
            }
        }
    }
}

fn parse_float_atoms(a: &[u8], err: &mut u32) -> f64 {
    let (v, n) = crate::libc::parse_float_prefix(a);
    if a.is_empty() || n != a.len() {
        *err |= FAILBIT;
        0.0
    } else {
        v
    }
}

fn store_sized(m: &mut Machine, out: GuestPtr, size: u32, v: u64) {
    match size {
        2 => m.mem_mut().write_u16(out, v as u16),
        4 => m.mem_mut().write_u32(out, v as u32),
        _ => m.mem_mut().write_u64(out, v),
    }
}

fn ng_finish(m: &mut Machine, mut it: GuestPtr, end: GuestPtr, errp: GuestPtr, mut err: u32) {
    let in_eof = it_peek(m, &mut it).is_none();
    let mut e = end;
    let end_eof = it_peek(m, &mut e).is_none();
    if in_eof == end_eof {
        err |= EOFBIT;
    }
    if err != 0 {
        let old = m.mem().read_u32(errp);
        m.mem_mut().write_u32(errp, old | err);
    }
    m.ret_u32(it);
}

fn ng_integral(m: &mut Machine, size: u32, signed: bool) {
    let (_this, inp, end, ios, errp, out): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let base = int_base(flags);
    let mut it = inp;
    let a = scan_integral(m, &mut it, base);
    let mut err = 0;
    let v = if signed { to_signed(&a, base, size * 8, &mut err) as u64 } else { to_unsigned(&a, base, size * 8, &mut err) as u64 };
    store_sized(m, out, size, v);
    ng_finish(m, it, end, errp, err);
}

fn ng_long(m: &mut Machine) {
    ng_integral(m, 4, true)
}

fn ng_longlong(m: &mut Machine) {
    ng_integral(m, 8, true)
}

fn ng_ushort(m: &mut Machine) {
    ng_integral(m, 2, false)
}

fn ng_uint(m: &mut Machine) {
    ng_integral(m, 4, false)
}

fn ng_ulonglong(m: &mut Machine) {
    ng_integral(m, 8, false)
}

fn ng_bool(m: &mut Machine) {
    let (_this, inp, end, ios, errp, out): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let mut it = inp;
    let mut err = 0;
    let v = if flags & F_BOOLALPHA == 0 {
        let base = int_base(flags);
        let a = scan_integral(m, &mut it, base);
        match to_signed(&a, base, 32, &mut err) {
            0 => false,
            1 => true,
            _ => {
                err |= FAILBIT;
                true
            }
        }
    } else {
        let names: [&[u8]; 2] = [b"true", b"false"];
        let mut got: Vec<u8> = Vec::new();
        while let Some(ch) = it_peek(m, &mut it) {
            got.push(ch);
            if !names.iter().any(|n| n.starts_with(&got)) {
                got.pop();
                break;
            }
            sbumpc(m, it);
            if names.iter().any(|n| *n == &got[..]) {
                break;
            }
        }
        if got == names[0] {
            true
        } else {
            if got != names[1] {
                err |= FAILBIT;
            }
            false
        }
    };
    m.mem_mut().write_u8(out, v as u8);
    ng_finish(m, it, end, errp, err);
}

fn ng_floating(m: &mut Machine, size: u32) {
    let (_this, inp, end, _ios, errp, out): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut it = inp;
    let a = scan_float(m, &mut it);
    let mut err = 0;
    let v = parse_float_atoms(&a, &mut err);
    if size == 4 {
        let f = v as f32;
        if f.is_infinite() && v.is_finite() {
            err |= FAILBIT;
        }
        m.mem_mut().write_u32(out, f.to_bits());
    } else {
        m.mem_mut().write_u64(out, v.to_bits());
    }
    ng_finish(m, it, end, errp, err);
}

fn ng_float(m: &mut Machine) {
    ng_floating(m, 4)
}

fn ng_double(m: &mut Machine) {
    ng_floating(m, 8)
}

fn ng_pointer(m: &mut Machine) {
    let (_this, inp, end, _ios, errp, out): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut it = inp;
    let a = scan_integral(m, &mut it, 16);
    let mut err = 0;
    let v = to_unsigned(&a, 16, 32, &mut err) as u32;
    m.mem_mut().write_u32(out, v);
    ng_finish(m, it, end, errp, err);
}

fn put_formatted(m: &mut Machine, sb: GuestPtr, ios: GuestPtr, fill: u32, body: &[u8]) {
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let width = m.mem().read_i32(ios + IOS_WIDTH);
    m.mem_mut().write_u32(ios + IOS_WIDTH, 0);
    let out = pad_body(body, flags, width, fill as u8);
    let r = if sb != 0 && sputn(m, sb, &out) as usize == out.len() { sb } else { 0 };
    m.ret_u32(r);
}

fn npt_bool(m: &mut Machine) {
    let (_this, sb, ios, fill, v): (GuestPtr, GuestPtr, GuestPtr, u32, bool) = m.args();
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let body = if flags & F_BOOLALPHA != 0 { (if v { &b"true"[..] } else { &b"false"[..] }).to_vec() } else { format_int(flags, Some(v as i64), v as u64) };
    put_formatted(m, sb, ios, fill, &body);
}

fn npt_long(m: &mut Machine) {
    let (_this, sb, ios, fill, v): (GuestPtr, GuestPtr, GuestPtr, u32, i32) = m.args();
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let body = format_int(flags, Some(v as i64), v as u32 as u64);
    put_formatted(m, sb, ios, fill, &body);
}

fn npt_longlong(m: &mut Machine) {
    let (_this, sb, ios, fill, v): (GuestPtr, GuestPtr, GuestPtr, u32, i64) = m.args();
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let body = format_int(flags, Some(v), v as u64);
    put_formatted(m, sb, ios, fill, &body);
}

fn npt_ulong(m: &mut Machine) {
    let (_this, sb, ios, fill, v): (GuestPtr, GuestPtr, GuestPtr, u32, u32) = m.args();
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let body = format_int(flags, None, v as u64);
    put_formatted(m, sb, ios, fill, &body);
}

fn npt_ulonglong(m: &mut Machine) {
    let (_this, sb, ios, fill, v): (GuestPtr, GuestPtr, GuestPtr, u32, u64) = m.args();
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let body = format_int(flags, None, v);
    put_formatted(m, sb, ios, fill, &body);
}

fn npt_double(m: &mut Machine) {
    let (_this, sb, ios, fill, v): (GuestPtr, GuestPtr, GuestPtr, u32, f64) = m.args();
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let prec = m.mem().read_i32(ios + IOS_PRECISION);
    let body = format_float(flags, prec, v);
    put_formatted(m, sb, ios, fill, &body);
}

fn npt_pointer(m: &mut Machine) {
    let (_this, sb, ios, fill, v): (GuestPtr, GuestPtr, GuestPtr, u32, u32) = m.args();
    let body = format!("{v:#x}").into_bytes();
    put_formatted(m, sb, ios, fill, &body);
}

fn iter_put(m: &mut Machine, sb: GuestPtr, c: u8) -> GuestPtr {
    if sb == 0 || sputc(m, sb, c) == EOF {
        0
    } else {
        sb
    }
}

const TIME_PUT_BUF: usize = 100;
const SLOT_TIME_DO_PUT: u32 = 3;
const SLOT_CTYPE_NARROW: u32 = 9;

fn tp_do_put(m: &mut Machine) {
    let (_this, s, _ios, _fill, tm, fmt, modifier): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr, u32, u32) = m.args();
    let mut pattern = vec![b'%'];
    if modifier as u8 != 0 {
        pattern.push(modifier as u8);
    }
    pattern.push(fmt as u8);
    let out = crate::libc::time::strftime_tm(m, tm, &pattern);
    let mut s = s;
    if out.len() < TIME_PUT_BUF {
        for c in out {
            s = iter_put(m, s, c);
        }
    }
    m.ret_u32(s);
}

fn narrow_with(m: &mut Machine, ct: GuestPtr, c: u8) -> u8 {
    if is_standard_facet(m, ct) {
        c
    } else {
        vcall(m, ct, SLOT_CTYPE_NARROW, &[c as u32, 0]) as u8
    }
}

fn time_put_pattern(m: &mut Machine) {
    let (this, s, ios, fill, tm, pb, pe): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let ctype_id = facet_id(m, Facet::CtypeChar);
    let Some(ct) = lookup_facet(m, ios + IOS_LOC, ctype_id) else {
        m.crash("std::__1::time_put::put: the stream locale has no ctype<char> facet");
    };
    let mut s = s;
    let mut p = pb;
    while p < pe {
        let c = m.mem().read_u8(p);
        if narrow_with(m, ct, c) != b'%' {
            s = iter_put(m, s, c);
            p += 1;
            continue;
        }
        p += 1;
        if p == pe {
            s = iter_put(m, s, c);
            break;
        }
        let mut modifier = 0u8;
        let raw = m.mem().read_u8(p);
        let mut fmt = narrow_with(m, ct, raw);
        if fmt == b'E' || fmt == b'O' {
            p += 1;
            if p == pe {
                let a = m.mem().read_u8(p - 2);
                let b = m.mem().read_u8(p - 1);
                s = iter_put(m, s, a);
                s = iter_put(m, s, b);
                break;
            }
            modifier = fmt;
            let raw = m.mem().read_u8(p);
            fmt = narrow_with(m, ct, raw);
        }
        s = vcall(m, this, SLOT_TIME_DO_PUT, &[s, ios, fill, tm, fmt as u32, modifier as u32]);
        p += 1;
    }
    m.ret_u32(s);
}

fn facet_vtable(m: &mut Machine, key: &'static str, fns: &[(&'static str, HostFn)]) -> GuestPtr {
    if let Some(v) = m.fw.cxx.libcxx_io.vtables.get(key) {
        return *v;
    }
    let mut slots = vec![
        tramp(m, "std::__1::locale::facet::~facet()", facet_dtor),
        tramp(m, "std::__1::locale::facet::~facet() deleting", facet_destroyed),
        tramp(m, "std::__1::locale::facet::__on_zero_shared()", facet_destroyed),
    ];
    for (n, f) in fns {
        slots.push(tramp(m, n, *f));
    }
    let p = m.alloc_static(8 + slots.len() as u32 * 4);
    m.mem_mut().write_u32(p, 0);
    m.mem_mut().write_u32(p + 4, 0);
    for (i, s) in slots.iter().enumerate() {
        m.mem_mut().write_u32(p + 8 + i as u32 * 4, *s);
    }
    m.fw.cxx.libcxx_io.vtables.insert(key, p);
    p
}

fn make_facet(m: &mut Machine, f: Facet) -> GuestPtr {
    let (key, fns, size): (&'static str, &[(&'static str, HostFn)], u32) = match f {
        Facet::CtypeChar => (
            "ctype<char>",
            &[
                ("ctype<char>::do_toupper(char)", ct_toupper),
                ("ctype<char>::do_toupper(char*,const char*)", ct_toupper_range),
                ("ctype<char>::do_tolower(char)", ct_tolower),
                ("ctype<char>::do_tolower(char*,const char*)", ct_tolower_range),
                ("ctype<char>::do_widen(char)", ct_widen),
                ("ctype<char>::do_widen(range)", ct_widen_range),
                ("ctype<char>::do_narrow(char,char)", ct_narrow),
                ("ctype<char>::do_narrow(range)", ct_narrow_range),
            ],
            16,
        ),
        Facet::CtypeWchar => (
            "ctype<wchar_t>",
            &[
                ("ctype<wchar_t>::do_is(mask,wchar_t)", wct_is),
                ("ctype<wchar_t>::do_is(range)", wct_is_range),
                ("ctype<wchar_t>::do_scan_is", wct_scan_is),
                ("ctype<wchar_t>::do_scan_not", wct_scan_not),
                ("ctype<wchar_t>::do_toupper(wchar_t)", wct_toupper),
                ("ctype<wchar_t>::do_toupper(range)", wct_toupper_range),
                ("ctype<wchar_t>::do_tolower(wchar_t)", wct_tolower),
                ("ctype<wchar_t>::do_tolower(range)", wct_tolower_range),
                ("ctype<wchar_t>::do_widen(char)", wct_widen),
                ("ctype<wchar_t>::do_widen(range)", wct_widen_range),
                ("ctype<wchar_t>::do_narrow(wchar_t,char)", wct_narrow),
                ("ctype<wchar_t>::do_narrow(range)", wct_narrow_range),
            ],
            8,
        ),
        Facet::NumpunctChar => (
            "numpunct<char>",
            &[
                ("numpunct<char>::do_decimal_point", np_decimal),
                ("numpunct<char>::do_thousands_sep", np_thousands),
                ("numpunct<char>::do_grouping", np_grouping),
                ("numpunct<char>::do_truename", np_truename),
                ("numpunct<char>::do_falsename", np_falsename),
            ],
            24,
        ),
        Facet::NumpunctWchar => (
            "numpunct<wchar_t>",
            &[
                ("numpunct<wchar_t>::do_decimal_point", np_decimal),
                ("numpunct<wchar_t>::do_thousands_sep", np_thousands),
                ("numpunct<wchar_t>::do_grouping", wnp_grouping),
                ("numpunct<wchar_t>::do_truename", wnp_truename),
                ("numpunct<wchar_t>::do_falsename", wnp_falsename),
            ],
            28,
        ),
        Facet::CodecvtChar => (
            "codecvt<char,char,mbstate_t>",
            &[
                ("codecvt<char>::do_out", cvt_noconv),
                ("codecvt<char>::do_in", cvt_noconv),
                ("codecvt<char>::do_unshift", cvt_unshift),
                ("codecvt<char>::do_encoding", cvt_one),
                ("codecvt<char>::do_always_noconv", cvt_one),
                ("codecvt<char>::do_length", cvt_length),
                ("codecvt<char>::do_max_length", cvt_one),
            ],
            8,
        ),
        Facet::CollateChar => (
            "collate<char>",
            &[
                ("collate<char>::do_compare", coll_compare),
                ("collate<char>::do_transform", coll_transform),
                ("collate<char>::do_hash", coll_hash),
            ],
            8,
        ),
        Facet::NumGetChar => (
            "num_get<char>",
            &[
                ("num_get<char>::do_get(bool&)", ng_bool),
                ("num_get<char>::do_get(long&)", ng_long),
                ("num_get<char>::do_get(long long&)", ng_longlong),
                ("num_get<char>::do_get(unsigned short&)", ng_ushort),
                ("num_get<char>::do_get(unsigned int&)", ng_uint),
                ("num_get<char>::do_get(unsigned long&)", ng_uint),
                ("num_get<char>::do_get(unsigned long long&)", ng_ulonglong),
                ("num_get<char>::do_get(float&)", ng_float),
                ("num_get<char>::do_get(double&)", ng_double),
                ("num_get<char>::do_get(long double&)", ng_double),
                ("num_get<char>::do_get(void*&)", ng_pointer),
            ],
            8,
        ),
        Facet::NumPutChar => (
            "num_put<char>",
            &[
                ("num_put<char>::do_put(bool)", npt_bool),
                ("num_put<char>::do_put(long)", npt_long),
                ("num_put<char>::do_put(long long)", npt_longlong),
                ("num_put<char>::do_put(unsigned long)", npt_ulong),
                ("num_put<char>::do_put(unsigned long long)", npt_ulonglong),
                ("num_put<char>::do_put(double)", npt_double),
                ("num_put<char>::do_put(long double)", npt_double),
                ("num_put<char>::do_put(const void*)", npt_pointer),
            ],
            8,
        ),
        Facet::TimePutChar => ("time_put<char>", &[("time_put<char>::do_put", tp_do_put)], 12),
    };
    let vt = facet_vtable(m, key, fns);
    let p = m.alloc_static(size);
    m.mem_mut().fill(p, 0, size);
    m.mem_mut().write_u32(p, vt + 8);
    match f {
        Facet::CtypeChar => {
            let table = crate::libc::ctype::rune_locale(m) + 0x34;
            m.mem_mut().write_u32(p + 8, table);
        }
        Facet::NumpunctChar => {
            m.mem_mut().write_u8(p + 8, b'.');
            m.mem_mut().write_u8(p + 9, b',');
        }
        Facet::NumpunctWchar => {
            m.mem_mut().write_u32(p + 8, b'.' as u32);
            m.mem_mut().write_u32(p + 12, b',' as u32);
        }
        _ => {}
    }
    p
}

fn facet(m: &mut Machine, f: Facet) -> GuestPtr {
    if let Some(p) = m.fw.cxx.libcxx_io.facets.get(&f) {
        return *p;
    }
    let p = make_facet(m, f);
    m.fw.cxx.libcxx_io.facets.insert(f, p);
    p
}

fn locale_default(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let c = classic(m);
    m.mem_mut().write_u32(this, c);
    m.ret_u32(this);
}

fn locale_named(m: &mut Machine) {
    let (this, name): (GuestPtr, GuestPtr) = m.args();
    if name == 0 {
        throw_std(m, "St13runtime_error", "locale constructed with null");
    }
    let n = m.mem().cstr(name);
    if !(n.is_empty() || n == "C" || n == "POSIX") {
        m.crash(&format!("std::__1::locale(\"{n}\"): named locales other than C/POSIX are not implemented"));
    }
    let c = classic(m);
    m.mem_mut().write_u32(this, c);
    m.ret_u32(this);
}

fn locale_copy(m: &mut Machine) {
    let (this, other): (GuestPtr, GuestPtr) = m.args();
    let v = m.mem().read_u32(other);
    loc_retain(m, v);
    m.mem_mut().write_u32(this, v);
    m.ret_u32(this);
}

fn locale_assign(m: &mut Machine) {
    let (this, other): (GuestPtr, GuestPtr) = m.args();
    let new = m.mem().read_u32(other);
    let old = m.mem().read_u32(this);
    loc_retain(m, new);
    m.mem_mut().write_u32(this, new);
    loc_release(m, old);
    m.ret_u32(this);
}

fn locale_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let imp = m.mem().read_u32(this);
    loc_release(m, imp);
    m.ret_u32(this);
}

fn locale_classic(m: &mut Machine) {
    let c = classic(m);
    m.ret_u32(c + 8);
}

fn locale_name_of(m: &Machine, loc: GuestPtr) -> String {
    let imp = m.mem().read_u32(loc);
    let n = m.mem().read_u32(imp + 4);
    if n == 0 { "*".to_string() } else { m.mem().cstr(n) }
}

fn locale_name(m: &mut Machine) {
    let (dest, this): (GuestPtr, GuestPtr) = m.args();
    let n = locale_name_of(m, this);
    libcxx::construct(m, dest, n.as_bytes());
}

fn locale_eq(m: &mut Machine) {
    let (this, other): (GuestPtr, GuestPtr) = m.args();
    let same = m.mem().read_u32(this) == m.mem().read_u32(other);
    let a = locale_name_of(m, this);
    let b = locale_name_of(m, other);
    m.ret_bool(same || (a != "*" && a == b));
}

fn facet_on_zero_shared(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    vcall(m, this, 1, &[]);
}

fn locale_has_facet(m: &mut Machine) {
    let (this, id): (GuestPtr, GuestPtr) = m.args();
    let r = installed_facet(m, this, id).is_some() || m.fw.cxx.libcxx_io.ids.contains_key(&id);
    m.ret_bool(r);
}

fn locale_use_facet(m: &mut Machine) {
    let (this, id): (GuestPtr, GuestPtr) = m.args();
    let Some(p) = lookup_facet(m, this, id) else {
        let obj = m.heap.alloc(4);
        let vt = super::except::bad_cast_vtable(m);
        m.mem_mut().write_u32(obj, vt + 8);
        let ti = type_info(m, "St8bad_cast");
        super::except::throw_object(m, obj, ti, 0)
    };
    m.ret_u32(p);
}

fn ios_init(m: &mut Machine, ios: GuestPtr, sb: GuestPtr) {
    let c = classic(m);
    let mem = m.mem_mut();
    mem.write_u32(ios + IOS_RDBUF, sb);
    mem.write_u32(ios + IOS_STATE, if sb != 0 { 0 } else { BADBIT });
    mem.write_u32(ios + IOS_EXCEPTIONS, 0);
    mem.write_u32(ios + IOS_FLAGS, F_SKIPWS | F_DEC);
    mem.write_u32(ios + IOS_WIDTH, 0);
    mem.write_u32(ios + IOS_PRECISION, 6);
    mem.fill(ios + IOS_FN, 0, 40);
    mem.write_u32(ios + IOS_LOC, c);
}

fn ios_base_init(m: &mut Machine) {
    let (this, sb): (GuestPtr, GuestPtr) = m.args();
    ios_init(m, this, sb);
}

fn ios_clear_to(m: &mut Machine, ios: GuestPtr, st: u32) {
    let sb = m.mem().read_u32(ios + IOS_RDBUF);
    let st = if sb != 0 { st } else { st | BADBIT };
    m.mem_mut().write_u32(ios + IOS_STATE, st);
    let exc = m.mem().read_u32(ios + IOS_EXCEPTIONS);
    if st & exc != 0 {
        super::system_error::throw_ios_failure(m, b"ios_base::clear");
    }
}

fn setstate(m: &mut Machine, ios: GuestPtr, bits: u32) {
    let st = m.mem().read_u32(ios + IOS_STATE);
    ios_clear_to(m, ios, st | bits);
}

fn ios_base_clear(m: &mut Machine) {
    let (this, st): (GuestPtr, u32) = m.args();
    ios_clear_to(m, this, st);
}

fn ios_badbit_rethrow(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let st = m.mem().read_u32(this + IOS_STATE) | BADBIT;
    m.mem_mut().write_u32(this + IOS_STATE, st);
    if m.mem().read_u32(this + IOS_EXCEPTIONS) & BADBIT != 0 {
        crate::objc::exceptions::rethrow(m, "std::__1::ios_base::__set_badbit_and_consider_rethrow");
    }
}

fn ios_getloc(m: &mut Machine) {
    let (dest, this): (GuestPtr, GuestPtr) = m.args();
    let l = m.mem().read_u32(this + IOS_LOC);
    loc_retain(m, l);
    m.mem_mut().write_u32(dest, l);
    m.ret_u32(dest);
}

const IOS_EVENT_SIZE: u32 = 40;
const IMBUE_EVENT: u32 = 1;

fn ios_imbue(m: &mut Machine) {
    let (dest, this, newloc): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let old = m.mem().read_u32(this + IOS_LOC);
    let new = m.mem().read_u32(newloc);
    loc_retain(m, new);
    m.mem_mut().write_u32(this + IOS_LOC, new);
    m.mem_mut().write_u32(dest, old);
    let n = m.mem().read_u32(this + IOS_EVENT_SIZE);
    for i in (0..n).rev() {
        let fns = m.mem().read_u32(this + IOS_FN);
        let index = m.mem().read_u32(this + IOS_INDEX);
        let f = m.mem().read_u32(fns + i * 4);
        let ix = m.mem().read_u32(index + i * 4);
        m.call_guest(f, &[IMBUE_EVENT, this, ix]);
    }
    m.ret_u32(dest);
}

fn ios_destroy(m: &mut Machine, ios: GuestPtr) {
    let loc = m.mem().read_u32(ios + IOS_LOC);
    m.mem_mut().write_u32(ios + IOS_LOC, 0);
    loc_release(m, loc);
    for off in [IOS_FN, IOS_INDEX, IOS_IARRAY, IOS_PARRAY] {
        let p = m.mem().read_u32(ios + off);
        if p != 0 {
            m.heap.free(p);
            m.mem_mut().write_u32(ios + off, 0);
        }
    }
}

fn basic_ios_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    ios_destroy(m, this);
    m.ret_u32(this);
}

fn vcall(m: &mut Machine, obj: GuestPtr, slot: u32, args: &[u32]) -> u32 {
    let vptr = m.mem().read_u32(obj);
    let f = m.mem().read_u32(vptr + slot * 4);
    let mut a = vec![obj];
    a.extend_from_slice(args);
    m.call_guest(f, &a).0
}

fn sb_slot_is(m: &mut Machine, sb: GuestPtr, slot: u32, name: &'static str, f: HostFn) -> bool {
    let vptr = m.mem().read_u32(sb);
    let cur = m.mem().read_u32(vptr + slot * 4);
    cur == tramp(m, name, f)
}

fn sgetc(m: &mut Machine, sb: GuestPtr) -> u32 {
    let g = m.mem().read_u32(sb + SB_GPTR);
    let e = m.mem().read_u32(sb + SB_EGPTR);
    if g < e { m.mem().read_u8(g) as u32 } else { vcall(m, sb, SLOT_UNDERFLOW, &[]) }
}

fn sbumpc(m: &mut Machine, sb: GuestPtr) -> u32 {
    let g = m.mem().read_u32(sb + SB_GPTR);
    let e = m.mem().read_u32(sb + SB_EGPTR);
    if g < e {
        m.mem_mut().write_u32(sb + SB_GPTR, g + 1);
        m.mem().read_u8(g) as u32
    } else {
        vcall(m, sb, SLOT_UFLOW, &[])
    }
}

fn sputc(m: &mut Machine, sb: GuestPtr, c: u8) -> u32 {
    let p = m.mem().read_u32(sb + SB_PPTR);
    let e = m.mem().read_u32(sb + SB_EPPTR);
    if p < e {
        m.mem_mut().write_u8(p, c);
        m.mem_mut().write_u32(sb + SB_PPTR, p + 1);
        c as u32
    } else {
        vcall(m, sb, SLOT_OVERFLOW, &[c as u32])
    }
}

fn default_xsputn(m: &mut Machine, sb: GuestPtr, data: &[u8]) -> u32 {
    let mut i = 0usize;
    while i < data.len() {
        let p = m.mem().read_u32(sb + SB_PPTR);
        let e = m.mem().read_u32(sb + SB_EPPTR);
        if p < e {
            let chunk = ((e - p) as usize).min(data.len() - i);
            m.mem_mut().write_bytes(p, &data[i..i + chunk]);
            m.mem_mut().write_u32(sb + SB_PPTR, p + chunk as u32);
            i += chunk;
        } else if vcall(m, sb, SLOT_OVERFLOW, &[data[i] as u32]) == EOF {
            break;
        } else {
            i += 1;
        }
    }
    i as u32
}

fn sputn(m: &mut Machine, sb: GuestPtr, data: &[u8]) -> u32 {
    if data.is_empty() {
        return 0;
    }
    if sb_slot_is(m, sb, SLOT_XSPUTN, SYM_XSPUTN, sb_xsputn) {
        return default_xsputn(m, sb, data);
    }
    let tmp = m.heap.alloc(data.len() as u32);
    m.mem_mut().write_bytes(tmp, data);
    let r = vcall(m, sb, SLOT_XSPUTN, &[tmp, data.len() as u32]);
    m.heap.free(tmp);
    r
}

const SYM_XSPUTN: &str = "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE6xsputnEPKci";

fn sb_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let vt = streambuf_vtable(m);
    let c = classic(m);
    m.mem_mut().fill(this, 0, SB_SIZE);
    m.mem_mut().write_u32(this, vt + 8);
    m.mem_mut().write_u32(this + SB_LOC, c);
    m.ret_u32(this);
}

fn sb_release_locale(m: &mut Machine, sb: GuestPtr) {
    let loc = m.mem().read_u32(sb + SB_LOC);
    m.mem_mut().write_u32(sb + SB_LOC, 0);
    loc_release(m, loc);
}

fn sb_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    sb_release_locale(m, this);
    m.ret_u32(this);
}

fn sb_dtor_deleting(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    sb_release_locale(m, this);
    m.heap.free(this);
}

fn sb_imbue(_m: &mut Machine) {}

fn sb_setbuf(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn sb_seek_fail(m: &mut Machine) {
    let (dest,): (GuestPtr,) = m.args();
    m.mem_mut().fill(dest, 0, 128);
    m.mem_mut().write_u64(dest + 128, u64::MAX);
    m.ret_u32(dest);
}

fn sb_zero(m: &mut Machine) {
    m.ret_u32(0);
}

fn sb_eof(m: &mut Machine) {
    m.ret_u32(EOF);
}

fn sb_uflow(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    if vcall(m, this, SLOT_UNDERFLOW, &[]) == EOF {
        m.ret_u32(EOF);
        return;
    }
    let g = m.mem().read_u32(this + SB_GPTR);
    m.mem_mut().write_u32(this + SB_GPTR, g + 1);
    let c = m.mem().read_u8(g) as u32;
    m.ret_u32(c);
}

fn sb_xsgetn(m: &mut Machine) {
    let (this, s, n): (GuestPtr, GuestPtr, i32) = m.args();
    let mut i = 0i32;
    while i < n {
        let g = m.mem().read_u32(this + SB_GPTR);
        let e = m.mem().read_u32(this + SB_EGPTR);
        if g < e {
            let chunk = ((e - g) as i32).min(n - i) as u32;
            m.mem_mut().copy_within(g, s + i as u32, chunk);
            m.mem_mut().write_u32(this + SB_GPTR, g + chunk);
            i += chunk as i32;
        } else {
            let c = vcall(m, this, SLOT_UFLOW, &[]);
            if c == EOF {
                break;
            }
            m.mem_mut().write_u8(s + i as u32, c as u8);
            i += 1;
        }
    }
    m.ret_i32(i);
}

fn sb_xsputn(m: &mut Machine) {
    let (this, s, n): (GuestPtr, GuestPtr, i32) = m.args();
    let data = if n > 0 { m.mem().bytes(s, n as u32).to_vec() } else { Vec::new() };
    let r = default_xsputn(m, this, &data);
    m.ret_u32(r);
}

fn streambuf_slots(m: &mut Machine) -> Vec<GuestPtr> {
    vec![
        tramp(m, "std::__1::basic_streambuf::~basic_streambuf()", sb_dtor),
        tramp(m, "std::__1::basic_streambuf::~basic_streambuf() deleting", sb_dtor_deleting),
        tramp(m, "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE5imbueERKNS_6localeE", sb_imbue),
        tramp(m, "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE6setbufEPci", sb_setbuf),
        tramp(m, "std::__1::basic_streambuf::seekoff", sb_seek_fail),
        tramp(m, "std::__1::basic_streambuf::seekpos", sb_seek_fail),
        tramp(m, "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE4syncEv", sb_zero),
        tramp(m, "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE9showmanycEv", sb_zero),
        tramp(m, "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE6xsgetnEPci", sb_xsgetn),
        tramp(m, "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE9underflowEv", sb_eof),
        tramp(m, "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE5uflowEv", sb_uflow),
        tramp(m, "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE9pbackfailEi", sb_eof),
        tramp(m, SYM_XSPUTN, sb_xsputn),
        tramp(m, "__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE8overflowEi", sb_eof),
    ]
}

fn write_vtable(m: &mut Machine, ti: GuestPtr, slots: &[GuestPtr]) -> GuestPtr {
    let p = m.alloc_static(8 + slots.len() as u32 * 4);
    m.mem_mut().write_u32(p, 0);
    m.mem_mut().write_u32(p + 4, ti);
    for (i, s) in slots.iter().enumerate() {
        m.mem_mut().write_u32(p + 8 + i as u32 * 4, *s);
    }
    p
}

fn streambuf_vtable(m: &mut Machine) -> GuestPtr {
    if let Some(v) = m.fw.cxx.libcxx_io.vtables.get("streambuf") {
        return *v;
    }
    let ti = type_info(m, TI_STREAMBUF);
    let slots = streambuf_slots(m);
    let p = write_vtable(m, ti, &slots);
    m.fw.cxx.libcxx_io.vtables.insert("streambuf", p);
    p
}

fn stdout_overflow(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    if c == EOF {
        m.ret_u32(0);
        return;
    }
    let ok = std::io::stdout().write_all(&[c as u8]).is_ok();
    m.ret_u32(if ok { c } else { EOF });
}

fn stdout_xsputn(m: &mut Machine) {
    let (_this, s, n): (GuestPtr, GuestPtr, i32) = m.args();
    let data = if n > 0 { m.mem().bytes(s, n as u32).to_vec() } else { Vec::new() };
    let ok = std::io::stdout().write_all(&data).is_ok();
    m.ret_i32(if ok { n.max(0) } else { 0 });
}

fn stdout_sync(m: &mut Machine) {
    let ok = std::io::stdout().flush().is_ok();
    m.ret_i32(if ok { 0 } else { -1 });
}

fn stderr_overflow(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    if c == EOF {
        m.ret_u32(0);
        return;
    }
    crate::libc::stdio::write_stderr(&[c as u8]);
    m.ret_u32(c);
}

fn stderr_xsputn(m: &mut Machine) {
    let (_this, s, n): (GuestPtr, GuestPtr, i32) = m.args();
    if n > 0 {
        let data = m.mem().bytes(s, n as u32).to_vec();
        crate::libc::stdio::write_stderr(&data);
    }
    m.ret_i32(n.max(0));
}

fn host_streambuf(m: &mut Machine, ti_key: &'static str, overrides: &[(u32, &'static str, HostFn)]) -> GuestPtr {
    let ti = type_info(m, ti_key);
    let mut slots = streambuf_slots(m);
    for (slot, name, f) in overrides {
        slots[*slot as usize] = tramp(m, name, *f);
    }
    let svt = write_vtable(m, ti, &slots);
    let sb = m.alloc_static(SB_SIZE);
    let c = classic(m);
    m.mem_mut().fill(sb, 0, SB_SIZE);
    m.mem_mut().write_u32(sb, svt + 8);
    m.mem_mut().write_u32(sb + SB_LOC, c);
    sb
}

fn standard_ostream(m: &mut Machine, sb: GuestPtr) -> GuestPtr {
    let vt = ostream_vtable(m);
    let os = m.alloc_static(4 + IOS_SIZE);
    m.mem_mut().fill(os, 0, 4 + IOS_SIZE);
    m.mem_mut().write_u32(os, vt + 12);
    m.mem_mut().write_u32(os + 4, vt + 32);
    ios_init(m, os + 4, sb);
    m.mem_mut().write_u32(os + 4 + IOS_TIE, 0);
    m.mem_mut().write_u32(os + 4 + IOS_FILL, EOF);
    os
}

fn cerr_sym(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.libcxx_io.cerr != 0 {
        return m.fw.cxx.libcxx_io.cerr;
    }
    let cout = cout_sym(m);
    let sb = host_streambuf(
        m,
        TI_STDOUTBUF,
        &[
            (SLOT_SYNC, "std::__1::__stdoutbuf<char>::sync (stderr)", sb_zero),
            (SLOT_XSPUTN, "std::__1::__stdoutbuf<char>::xsputn (stderr)", stderr_xsputn),
            (SLOT_OVERFLOW, "std::__1::__stdoutbuf<char>::overflow (stderr)", stderr_overflow),
        ],
    );
    let os = standard_ostream(m, sb);
    let flags = m.mem().read_u32(os + 4 + IOS_FLAGS) | F_UNITBUF;
    m.mem_mut().write_u32(os + 4 + IOS_FLAGS, flags);
    m.mem_mut().write_u32(os + 4 + IOS_TIE, cout);
    m.fw.cxx.libcxx_io.cerr = os;
    os
}

fn cin_sym(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.libcxx_io.cin != 0 {
        return m.fw.cxx.libcxx_io.cin;
    }
    let cout = cout_sym(m);
    let sb = host_streambuf(m, TI_STDINBUF, &[]);
    let vt = istream_vtable(m);
    let is = m.alloc_static(8 + IOS_SIZE);
    m.mem_mut().fill(is, 0, 8 + IOS_SIZE);
    m.mem_mut().write_u32(is, vt + 12);
    m.mem_mut().write_u32(is + 8, vt + 32);
    ios_init(m, is + 8, sb);
    m.mem_mut().write_u32(is + 8 + IOS_TIE, cout);
    m.mem_mut().write_u32(is + 8 + IOS_FILL, EOF);
    m.fw.cxx.libcxx_io.cin = is;
    is
}

fn ios_vtables(m: &mut Machine, key: &'static str, ti_key: &'static str, vbase: i32, dtors: [(&'static str, HostFn); 4]) -> GuestPtr {
    if let Some(v) = m.fw.cxx.libcxx_io.vtables.get(key) {
        return *v;
    }
    let [d1, d0, vd1, vd0] = dtors;
    let ti = type_info(m, ti_key);
    let words = [
        vbase as u32,
        0,
        ti,
        tramp(m, d1.0, d1.1),
        tramp(m, d0.0, d0.1),
        (-vbase) as u32,
        (-vbase) as u32,
        ti,
        tramp(m, vd1.0, vd1.1),
        tramp(m, vd0.0, vd0.1),
    ];
    let p = m.alloc_static(words.len() as u32 * 4);
    for (i, w) in words.iter().enumerate() {
        m.mem_mut().write_u32(p + i as u32 * 4, *w);
    }
    m.fw.cxx.libcxx_io.vtables.insert(key, p);
    p
}

fn istream_vtable(m: &mut Machine) -> GuestPtr {
    ios_vtables(
        m,
        "istream",
        TI_ISTREAM,
        8,
        [
            ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEED1Ev", is_d1),
            ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEED0Ev", is_d0),
            ("__ZTv0_n12_NSt3__113basic_istreamIcNS_11char_traitsIcEEED1Ev", v_is_d1),
            ("__ZTv0_n12_NSt3__113basic_istreamIcNS_11char_traitsIcEEED0Ev", v_is_d0),
        ],
    )
}

fn ostream_vtable(m: &mut Machine) -> GuestPtr {
    ios_vtables(
        m,
        "ostream",
        TI_OSTREAM,
        4,
        [
            ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEED1Ev", os_d1),
            ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEED0Ev", os_d0),
            ("__ZTv0_n12_NSt3__113basic_ostreamIcNS_11char_traitsIcEEED1Ev", v_os_d1),
            ("__ZTv0_n12_NSt3__113basic_ostreamIcNS_11char_traitsIcEEED0Ev", v_os_d0),
        ],
    )
}

fn vt_istream(m: &mut Machine) -> GuestPtr {
    istream_vtable(m)
}

fn cout_sym(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.libcxx_io.cout != 0 {
        return m.fw.cxx.libcxx_io.cout;
    }
    let sb = host_streambuf(
        m,
        TI_STDOUTBUF,
        &[
            (SLOT_SYNC, "std::__1::__stdoutbuf<char>::sync", stdout_sync),
            (SLOT_XSPUTN, "std::__1::__stdoutbuf<char>::xsputn", stdout_xsputn),
            (SLOT_OVERFLOW, "std::__1::__stdoutbuf<char>::overflow", stdout_overflow),
        ],
    );
    let os = standard_ostream(m, sb);
    m.fw.cxx.libcxx_io.cout = os;
    os
}

fn vt_ostream(m: &mut Machine) -> GuestPtr {
    ostream_vtable(m)
}

fn ios_of(m: &Machine, p: GuestPtr) -> GuestPtr {
    let vptr = m.mem().read_u32(p);
    let off = m.mem().read_i32(vptr - 12);
    (p as i32 + off) as u32
}

fn adjust_virtual(m: &Machine, p: GuestPtr) -> GuestPtr {
    let vptr = m.mem().read_u32(p);
    let off = m.mem().read_i32(vptr - 12);
    (p as i32 + off) as u32
}

fn stream_d1_at(m: &mut Machine, this: GuestPtr) {
    let ios = ios_of(m, this);
    ios_destroy(m, ios);
}

fn is_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    stream_d1_at(m, this);
    m.ret_u32(this);
}

fn is_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    stream_d1_at(m, this);
    m.heap.free(this);
}

fn stream_d2(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn v_is_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let whole = adjust_virtual(m, this);
    stream_d1_at(m, whole);
    m.ret_u32(whole);
}

fn v_is_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let whole = adjust_virtual(m, this);
    stream_d1_at(m, whole);
    m.heap.free(whole);
}

fn os_d1(m: &mut Machine) {
    is_d1(m)
}

fn os_d0(m: &mut Machine) {
    is_d0(m)
}

fn v_os_d1(m: &mut Machine) {
    v_is_d1(m)
}

fn v_os_d0(m: &mut Machine) {
    v_is_d0(m)
}

fn ios_d1(m: &mut Machine) {
    is_d1(m)
}

fn ios_d0(m: &mut Machine) {
    is_d0(m)
}

fn thn8_ios_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let whole = this - 8;
    stream_d1_at(m, whole);
    m.ret_u32(whole);
}

fn thn8_ios_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let whole = this - 8;
    stream_d1_at(m, whole);
    m.heap.free(whole);
}

fn good(m: &Machine, ios: GuestPtr) -> bool {
    m.mem().read_u32(ios + IOS_STATE) == 0
}

fn flush_stream(m: &mut Machine, os: GuestPtr) {
    let ios = ios_of(m, os);
    let sb = m.mem().read_u32(ios + IOS_RDBUF);
    if sb == 0 {
        return;
    }
    if os_sentry_enter(m, ios) && vcall(m, sb, SLOT_SYNC, &[]) == EOF {
        setstate(m, ios, BADBIT);
    }
    os_sentry_leave(m, ios);
}

fn os_sentry_enter(m: &mut Machine, ios: GuestPtr) -> bool {
    if !good(m, ios) {
        return false;
    }
    let tie = m.mem().read_u32(ios + IOS_TIE);
    if tie != 0 {
        flush_stream(m, tie);
    }
    true
}

fn os_sentry_leave(m: &mut Machine, ios: GuestPtr) {
    let sb = m.mem().read_u32(ios + IOS_RDBUF);
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    if sb != 0 && good(m, ios) && flags & F_UNITBUF != 0 && vcall(m, sb, SLOT_SYNC, &[]) == EOF {
        setstate(m, ios, BADBIT);
    }
}

fn os_sentry_ctor(m: &mut Machine) {
    let (this, os): (GuestPtr, GuestPtr) = m.args();
    m.mem_mut().write_u8(this, 0);
    m.mem_mut().write_u32(this + 4, os);
    let ios = ios_of(m, os);
    let ok = os_sentry_enter(m, ios);
    m.mem_mut().write_u8(this, ok as u8);
    m.ret_u32(this);
}

fn os_sentry_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let os = m.mem().read_u32(this + 4);
    let ios = ios_of(m, os);
    os_sentry_leave(m, ios);
    m.ret_u32(this);
}

fn os_flush(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    flush_stream(m, this);
    m.ret_u32(this);
}

fn os_put(m: &mut Machine) {
    let (this, c): (GuestPtr, u32) = m.args();
    let ios = ios_of(m, this);
    if os_sentry_enter(m, ios) {
        let sb = m.mem().read_u32(ios + IOS_RDBUF);
        if sputc(m, sb, c as u8) == EOF {
            setstate(m, ios, BADBIT);
        }
    }
    os_sentry_leave(m, ios);
    m.ret_u32(this);
}

fn os_write(m: &mut Machine) {
    let (this, p, n): (GuestPtr, GuestPtr, i32) = m.args();
    let ios = ios_of(m, this);
    if os_sentry_enter(m, ios) && n > 0 {
        let data = m.mem().bytes(p, n as u32).to_vec();
        let sb = m.mem().read_u32(ios + IOS_RDBUF);
        if sputn(m, sb, &data) != n as u32 {
            setstate(m, ios, BADBIT);
        }
    }
    os_sentry_leave(m, ios);
    m.ret_u32(this);
}

fn fill_char(m: &mut Machine, ios: GuestPtr) -> u8 {
    let f = m.mem().read_u32(ios + IOS_FILL);
    if f == EOF {
        m.mem_mut().write_u32(ios + IOS_FILL, b' ' as u32);
        return b' ';
    }
    f as u8
}

fn padding_point(body: &[u8], flags: u32) -> usize {
    match flags & (F_LEFT | F_RIGHT | F_INTERNAL) {
        F_LEFT => body.len(),
        F_INTERNAL => {
            if !body.is_empty() && (body[0] == b'-' || body[0] == b'+') {
                1
            } else if body.len() >= 2 && body[0] == b'0' && (body[1] == b'x' || body[1] == b'X') {
                2
            } else {
                0
            }
        }
        _ => 0,
    }
}

fn pad_body(body: &[u8], flags: u32, width: i32, fill: u8) -> Vec<u8> {
    let at = padding_point(body, flags);
    let pad = if width > 0 && width as usize > body.len() { width as usize - body.len() } else { 0 };
    let mut out = Vec::with_capacity(body.len() + pad);
    out.extend_from_slice(&body[..at]);
    out.extend(std::iter::repeat_n(fill, pad));
    out.extend_from_slice(&body[at..]);
    out
}

fn pad_and_output(m: &mut Machine, ios: GuestPtr, body: &[u8]) -> bool {
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let width = m.mem().read_i32(ios + IOS_WIDTH);
    let fill = fill_char(m, ios);
    let out = pad_body(body, flags, width, fill);
    m.mem_mut().write_u32(ios + IOS_WIDTH, 0);
    let sb = m.mem().read_u32(ios + IOS_RDBUF);
    sputn(m, sb, &out) as usize == out.len()
}

fn format_int(flags: u32, signed: Option<i64>, unsigned: u64) -> Vec<u8> {
    let upper = flags & F_UPPERCASE != 0;
    let alt = flags & F_SHOWBASE != 0;
    match flags & (F_DEC | F_OCT | F_HEX) {
        F_OCT => {
            let s = format!("{unsigned:o}");
            if alt && unsigned != 0 { format!("0{s}").into_bytes() } else { s.into_bytes() }
        }
        F_HEX => {
            let s = if upper { format!("{unsigned:X}") } else { format!("{unsigned:x}") };
            if alt && unsigned != 0 {
                format!("{}{s}", if upper { "0X" } else { "0x" }).into_bytes()
            } else {
                s.into_bytes()
            }
        }
        _ => match signed {
            Some(v) => {
                if flags & F_SHOWPOS != 0 && v >= 0 {
                    format!("+{v}").into_bytes()
                } else {
                    v.to_string().into_bytes()
                }
            }
            None => unsigned.to_string().into_bytes(),
        },
    }
}

fn format_float(flags: u32, prec: i32, v: f64) -> Vec<u8> {
    let upper = flags & F_UPPERCASE != 0;
    let (conv, precision) = match flags & (F_FIXED | F_SCIENTIFIC) {
        F_FIXED => (b'f', Some(if prec < 0 { 6 } else { prec as usize })),
        F_SCIENTIFIC => (b'e', Some(if prec < 0 { 6 } else { prec as usize })),
        x if x == F_FIXED | F_SCIENTIFIC => (b'a', None),
        _ => (b'g', Some(if prec < 0 { 6 } else { prec as usize })),
    };
    let conv = if upper { conv.to_ascii_uppercase() } else { conv };
    crate::libc::printf::format_double(v, conv, precision, flags & F_SHOWPOINT != 0, flags & F_SHOWPOS != 0)
}

fn insert_formatted(m: &mut Machine, os: GuestPtr, make: impl FnOnce(u32, i32) -> (Vec<u8>, bool)) {
    let ios = ios_of(m, os);
    if os_sentry_enter(m, ios) {
        let flags = m.mem().read_u32(ios + IOS_FLAGS);
        let prec = m.mem().read_i32(ios + IOS_PRECISION);
        let (body, padded) = make(flags, prec);
        let ok = if padded {
            pad_and_output(m, ios, &body)
        } else {
            let sb = m.mem().read_u32(ios + IOS_RDBUF);
            sputn(m, sb, &body) as usize == body.len()
        };
        if !ok {
            setstate(m, ios, BADBIT | FAILBIT);
        }
    }
    os_sentry_leave(m, ios);
    m.ret_u32(os);
}

fn os_bool(m: &mut Machine) {
    let (os, v): (GuestPtr, u32) = m.args();
    let b = v & 0xff != 0;
    insert_formatted(m, os, |f, _| {
        if f & F_BOOLALPHA != 0 {
            ((if b { &b"true"[..] } else { &b"false"[..] }).to_vec(), false)
        } else {
            (format_int(f, Some(b as i64), b as u64), true)
        }
    });
}

fn os_double(m: &mut Machine) {
    let (os, v): (GuestPtr, f64) = m.args();
    insert_formatted(m, os, |f, p| (format_float(f, p, v), true));
}

fn os_int(m: &mut Machine) {
    let (os, v): (GuestPtr, i32) = m.args();
    insert_formatted(m, os, |f, _| (format_int(f, Some(v as i64), v as u32 as u64), true));
}

fn os_uint(m: &mut Machine) {
    let (os, v): (GuestPtr, u32) = m.args();
    insert_formatted(m, os, |f, _| (format_int(f, None, v as u64), true));
}

fn os_longlong(m: &mut Machine) {
    let (os, v): (GuestPtr, i64) = m.args();
    insert_formatted(m, os, |f, _| (format_int(f, Some(v), v as u64), true));
}

fn os_float(m: &mut Machine) {
    let (os, v): (GuestPtr, f32) = m.args();
    insert_formatted(m, os, |f, p| (format_float(f, p, v as f64), true));
}

fn os_short(m: &mut Machine) {
    let (os, v): (GuestPtr, u32) = m.args();
    let n = v as u16 as i16;
    insert_formatted(m, os, |f, _| {
        if f & (F_OCT | F_HEX) != 0 {
            (format_int(f, None, n as u16 as u64), true)
        } else {
            (format_int(f, Some(n as i64), n as i32 as u32 as u64), true)
        }
    });
}

fn os_ushort(m: &mut Machine) {
    let (os, v): (GuestPtr, u32) = m.args();
    insert_formatted(m, os, |f, _| (format_int(f, None, v as u16 as u64), true));
}

fn os_streambuf(m: &mut Machine) {
    let (this, src): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, this);
    if os_sentry_enter(m, ios) {
        if src == 0 {
            setstate(m, ios, BADBIT);
        } else {
            let dst = m.mem().read_u32(ios + IOS_RDBUF);
            let mut copied = 0u32;
            loop {
                let c = sgetc(m, src);
                if c == EOF || sputc(m, dst, c as u8) == EOF {
                    break;
                }
                sbumpc(m, src);
                copied += 1;
            }
            if copied == 0 {
                setstate(m, ios, FAILBIT);
            }
        }
    }
    os_sentry_leave(m, ios);
    m.ret_u32(this);
}

fn is_float(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, this);
    if !is_sentry(m, this, false) {
        m.ret_u32(this);
        return;
    }
    let mut sb = m.mem().read_u32(ios + IOS_RDBUF);
    let a = scan_float(m, &mut sb);
    let mut err = 0;
    let wide = parse_float_atoms(&a, &mut err);
    let value = wide as f32;
    if wide.is_finite() && !value.is_finite() {
        err |= FAILBIT;
    }
    if sb == 0 {
        err |= EOFBIT;
    }
    m.mem_mut().write_u32(out, value.to_bits());
    if err != 0 {
        setstate(m, ios, err);
    }
    m.ret_u32(this);
}

fn is_sentry(m: &mut Machine, is: GuestPtr, noskipws: bool) -> bool {
    let ios = ios_of(m, is);
    if !good(m, ios) {
        setstate(m, ios, FAILBIT);
        return false;
    }
    let tie = m.mem().read_u32(ios + IOS_TIE);
    if tie != 0 {
        flush_stream(m, tie);
    }
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    if !noskipws && flags & F_SKIPWS != 0 {
        let sb = m.mem().read_u32(ios + IOS_RDBUF);
        loop {
            let c = sgetc(m, sb);
            if c == EOF {
                setstate(m, ios, FAILBIT | EOFBIT);
                break;
            }
            if crate::libc::ctype::class_bits(c & 0xff) & 0x4000 == 0 {
                break;
            }
            sbumpc(m, sb);
        }
    }
    good(m, ios)
}

fn is_sentry_ctor(m: &mut Machine) {
    let (this, is, noskipws): (GuestPtr, GuestPtr, u32) = m.args();
    let ok = is_sentry(m, is, noskipws & 0xff != 0);
    m.mem_mut().write_u8(this, ok as u8);
    m.ret_u32(this);
}

fn is_read(m: &mut Machine) {
    let (this, s, n): (GuestPtr, GuestPtr, i32) = m.args();
    m.mem_mut().write_u32(this + 4, 0);
    let ios = ios_of(m, this);
    if is_sentry(m, this, true) {
        let sb = m.mem().read_u32(ios + IOS_RDBUF);
        let got = vcall(m, sb, SLOT_XSGETN, &[s, n as u32]) as i32;
        m.mem_mut().write_u32(this + 4, got as u32);
        if got != n {
            setstate(m, ios, FAILBIT | EOFBIT);
        }
    } else {
        setstate(m, ios, FAILBIT);
    }
    m.ret_u32(this);
}

const SLOT_SEEKOFF: u32 = 4;
const SEEK_CUR: u32 = 1;
const OPEN_IN: u32 = 8;
const FPOS_SIZE: u32 = 136;
const FPOS_OFF: u32 = 128;

fn seekoff(m: &mut Machine, sb: GuestPtr, off: i64, dir: u32) -> i64 {
    let dest = m.heap.alloc(FPOS_SIZE);
    let vptr = m.mem().read_u32(sb);
    let f = m.mem().read_u32(vptr + SLOT_SEEKOFF * 4);
    m.call_guest(f, &[dest, sb, off as u32, (off >> 32) as u32, dir, OPEN_IN]);
    let r = m.mem().read_u64(dest + FPOS_OFF) as i64;
    m.heap.free(dest);
    r
}

fn is_seekg_off(m: &mut Machine) {
    let (this, off, dir): (GuestPtr, u64, u32) = m.args();
    let ios = ios_of(m, this);
    let st = m.mem().read_u32(ios + IOS_STATE);
    ios_clear_to(m, ios, st & !EOFBIT);
    if is_sentry(m, this, true) {
        let sb = m.mem().read_u32(ios + IOS_RDBUF);
        if sb == 0 || seekoff(m, sb, off as i64, dir) == -1 {
            setstate(m, ios, FAILBIT);
        }
    }
    m.ret_u32(this);
}

fn is_seekg_pos(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let sp = m.cpu.sp();
    let off = m.mem().read_u64(sp + FPOS_OFF - 12) as i64;
    let ios = ios_of(m, this);
    let st = m.mem().read_u32(ios + IOS_STATE);
    ios_clear_to(m, ios, st & !EOFBIT);
    if is_sentry(m, this, true) {
        let sb = m.mem().read_u32(ios + IOS_RDBUF);
        if sb == 0 || seekoff(m, sb, off, 0) == -1 {
            setstate(m, ios, FAILBIT);
        }
    }
    m.ret_u32(this);
}

fn is_tellg(m: &mut Machine) {
    let (dest, this): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, this);
    let pos = if is_sentry(m, this, true) {
        let sb = m.mem().read_u32(ios + IOS_RDBUF);
        if sb == 0 { -1 } else { seekoff(m, sb, 0, SEEK_CUR) }
    } else {
        -1
    };
    m.mem_mut().fill(dest, 0, FPOS_OFF);
    m.mem_mut().write_u64(dest + FPOS_OFF, pos as u64);
    m.ret_u32(dest);
}

fn parse_integral(a: &[u8], base: u32) -> Option<(bool, u128)> {
    let mut i = 0;
    let mut neg = false;
    if i < a.len() && (a[i] == b'+' || a[i] == b'-') {
        neg = a[i] == b'-';
        i += 1;
    }
    let mut base = base;
    if (base == 0 || base == 16) && a.len() >= i + 2 && a[i] == b'0' && (a[i + 1] == b'x' || a[i + 1] == b'X') && a.len() > i + 2 {
        base = 16;
        i += 2;
    } else if base == 0 {
        base = if a.len() > i + 1 && a[i] == b'0' { 8 } else { 10 };
    }
    if i >= a.len() {
        return None;
    }
    let mut v: u128 = 0;
    for &c in &a[i..] {
        let d = (c as char).to_digit(base)? as u128;
        v = v.saturating_mul(base as u128).saturating_add(d).min(u64::MAX as u128 + 1);
    }
    Some((neg, v))
}

fn is_scan_integral(m: &mut Machine, this: GuestPtr, bits: u32, signed: bool) -> Option<u64> {
    let ios = ios_of(m, this);
    if !is_sentry(m, this, false) {
        return None;
    }
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let base = int_base(flags);
    let mut sb = m.mem().read_u32(ios + IOS_RDBUF);
    let a = scan_integral(m, &mut sb, base);
    let mut err = 0;
    let value = if signed { to_signed(&a, base, bits, &mut err) as u64 } else { to_unsigned(&a, base, bits, &mut err) as u64 };
    if sb == 0 {
        err |= EOFBIT;
    }
    if err != 0 {
        setstate(m, ios, err);
    }
    Some(value)
}

fn is_uint(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(v) = is_scan_integral(m, this, 32, false) {
        m.mem_mut().write_u32(out, v as u32);
    }
    m.ret_u32(this);
}

fn is_long_long(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(v) = is_scan_integral(m, this, 64, true) {
        m.mem_mut().write_bytes(out, &v.to_le_bytes());
    }
    m.ret_u32(this);
}

fn is_get_char(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.mem_mut().write_u32(this + 4, 0);
    let ios = ios_of(m, this);
    if !is_sentry(m, this, true) {
        setstate(m, ios, FAILBIT);
        m.ret_u32(EOF);
        return;
    }
    let sb = m.mem().read_u32(ios + IOS_RDBUF);
    let c = sbumpc(m, sb);
    if c == EOF {
        setstate(m, ios, FAILBIT | EOFBIT);
    } else {
        m.mem_mut().write_u32(this + 4, 1);
    }
    m.ret_u32(c);
}

fn is_peek(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.mem_mut().write_u32(this + 4, 0);
    let ios = ios_of(m, this);
    if !is_sentry(m, this, true) {
        m.ret_u32(EOF);
        return;
    }
    let sb = m.mem().read_u32(ios + IOS_RDBUF);
    let c = sgetc(m, sb);
    if c == EOF {
        setstate(m, ios, EOFBIT);
    }
    m.ret_u32(c);
}

fn is_putback(m: &mut Machine) {
    let (this, c): (GuestPtr, u32) = m.args();
    m.mem_mut().write_u32(this + 4, 0);
    let ios = ios_of(m, this);
    let st = m.mem().read_u32(ios + IOS_STATE);
    ios_clear_to(m, ios, st & !EOFBIT);
    if !is_sentry(m, this, true) {
        setstate(m, ios, FAILBIT);
        m.ret_u32(this);
        return;
    }
    let sb = m.mem().read_u32(ios + IOS_RDBUF);
    let g = m.mem().read_u32(sb + SB_GPTR);
    let back = m.mem().read_u32(sb + SB_EBACK);
    let ok = if g > back && m.mem().read_u8(g - 1) == c as u8 {
        m.mem_mut().write_u32(sb + SB_GPTR, g - 1);
        true
    } else {
        vcall(m, sb, SLOT_PBACKFAIL, &[c & 0xff]) != EOF
    };
    if !ok {
        setstate(m, ios, BADBIT);
    }
    m.ret_u32(this);
}

fn is_ignore(m: &mut Machine) {
    let (this, n, delim): (GuestPtr, i32, i32) = m.args();
    m.mem_mut().write_u32(this + 4, 0);
    let ios = ios_of(m, this);
    if !is_sentry(m, this, true) {
        m.ret_u32(this);
        return;
    }
    let sb = m.mem().read_u32(ios + IOS_RDBUF);
    let mut count = 0u32;
    while n == i32::MAX || (count as i32) < n {
        let c = sbumpc(m, sb);
        if c == EOF {
            setstate(m, ios, EOFBIT);
            break;
        }
        count += 1;
        if delim as u32 != EOF && c == delim as u32 & 0xff {
            break;
        }
    }
    m.mem_mut().write_u32(this + 4, count);
    m.ret_u32(this);
}

fn is_getline(m: &mut Machine) {
    let (this, s, n, delim): (GuestPtr, GuestPtr, i32, u32) = m.args();
    m.mem_mut().write_u32(this + 4, 0);
    let ios = ios_of(m, this);
    let mut written = 0u32;
    if is_sentry(m, this, true) {
        let sb = m.mem().read_u32(ios + IOS_RDBUF);
        let mut count = 0u32;
        let mut err = 0;
        loop {
            let c = sgetc(m, sb);
            if c == EOF {
                err |= EOFBIT;
                break;
            }
            if c & 0xff == delim & 0xff {
                sbumpc(m, sb);
                count += 1;
                break;
            }
            if written as i64 >= n as i64 - 1 {
                err |= FAILBIT;
                break;
            }
            m.mem_mut().write_u8(s + written, c as u8);
            sbumpc(m, sb);
            written += 1;
            count += 1;
        }
        if count == 0 {
            err |= FAILBIT;
        }
        m.mem_mut().write_u32(this + 4, count);
        setstate(m, ios, err);
    }
    if n > 0 {
        m.mem_mut().write_u8(s + written, 0);
    }
    m.ret_u32(this);
}

fn is_long(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(v) = is_scan_integral(m, this, 32, true) {
        m.mem_mut().write_u32(out, v as u32);
    }
    m.ret_u32(this);
}

fn is_short(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(v) = is_scan_integral(m, this, 16, true) {
        m.mem_mut().write_u16(out, v as u16);
    }
    m.ret_u32(this);
}

fn is_ushort(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(v) = is_scan_integral(m, this, 16, false) {
        m.mem_mut().write_u16(out, v as u16);
    }
    m.ret_u32(this);
}

fn is_ulonglong(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(v) = is_scan_integral(m, this, 64, false) {
        m.mem_mut().write_bytes(out, &v.to_le_bytes());
    }
    m.ret_u32(this);
}

fn is_bool(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, this);
    if m.mem().read_u32(ios + IOS_FLAGS) & F_BOOLALPHA != 0 {
        m.crash("reading a bool with std::boolalpha from a libc++ istream is not implemented yet");
    }
    if let Some(v) = is_scan_integral(m, this, 32, true) {
        if v as i64 == 0 || v as i64 == 1 {
            m.mem_mut().write_u8(out, v as u8);
        } else {
            m.mem_mut().write_u8(out, 1);
            setstate(m, ios, FAILBIT);
        }
    }
    m.ret_u32(this);
}

fn is_double(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, this);
    if !is_sentry(m, this, false) {
        m.ret_u32(this);
        return;
    }
    let mut sb = m.mem().read_u32(ios + IOS_RDBUF);
    let a = scan_float(m, &mut sb);
    let mut err = 0;
    let value = parse_float_atoms(&a, &mut err);
    if sb == 0 {
        err |= EOFBIT;
    }
    m.mem_mut().write_bytes(out, &value.to_le_bytes());
    if err != 0 {
        setstate(m, ios, err);
    }
    m.ret_u32(this);
}

fn os_ulonglong(m: &mut Machine) {
    let (os, v): (GuestPtr, u64) = m.args();
    insert_formatted(m, os, |f, _| (format_int(f, None, v), true));
}

fn os_pointer(m: &mut Machine) {
    let (os, v): (GuestPtr, u32) = m.args();
    insert_formatted(m, os, |_, _| (format!("{v:#x}").into_bytes(), true));
}

fn is_int(m: &mut Machine) {
    let (this, out): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, this);
    if !is_sentry(m, this, false) {
        m.ret_u32(this);
        return;
    }
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let base = int_base(flags);
    let mut sb = m.mem().read_u32(ios + IOS_RDBUF);
    let a = scan_integral(m, &mut sb, base);
    let at_eof = sb == 0;
    let mut err = 0;
    let value = to_signed(&a, base, 32, &mut err) as i32;
    if at_eof {
        err |= EOFBIT;
    }
    m.mem_mut().write_u32(out, value as u32);
    if err != 0 {
        setstate(m, ios, err);
    }
    m.ret_u32(this);
}

fn ti_ios_base(m: &mut Machine) -> GuestPtr {
    type_info(m, TI_IOS_BASE)
}

fn ti_streambuf(m: &mut Machine) -> GuestPtr {
    type_info(m, TI_STREAMBUF)
}

fn ti_istream(m: &mut Machine) -> GuestPtr {
    type_info(m, TI_ISTREAM)
}

fn ti_ostream(m: &mut Machine) -> GuestPtr {
    type_info(m, TI_OSTREAM)
}

fn ti_iostream(m: &mut Machine) -> GuestPtr {
    type_info(m, TI_IOSTREAM)
}

pub fn type_info_shape(key: &str) -> Option<super::except::TypeInfoShape> {
    let r = match key {
        TI_IOS_BASE | TI_STREAMBUF | "NSt3__114__shared_countE" => ("class", vec![], 0),
        "NSt3__19basic_iosIcNS_11char_traitsIcEEEE" => ("si", vec![(TI_IOS_BASE, 0)], 0),
        TI_STDOUTBUF | TI_STDINBUF => ("si", vec![(TI_STREAMBUF, 0)], 0),
        "NSt3__119__shared_weak_countE" => ("si", vec![("NSt3__114__shared_countE", 0)], 0),
        "NSt3__112bad_weak_ptrE" => ("si", vec![("St9exception", 0)], 0),
        "St14overflow_error" => ("si", vec![("St13runtime_error", 0)], 0),
        TI_ISTREAM | TI_OSTREAM => ("vmi", vec![("NSt3__19basic_iosIcNS_11char_traitsIcEEEE", (-12 << 8) | 3)], 0),
        TI_IOSTREAM => ("vmi", vec![(TI_ISTREAM, 2), (TI_OSTREAM, (8 << 8) | 2)], 2),
        "St8ios_base" | "St15basic_streambufIcSt11char_traitsIcEE" => ("class", vec![], 0),
        "St9basic_iosIcSt11char_traitsIcEE" => ("si", vec![("St8ios_base", 0)], 0),
        "Si" | "So" => ("vmi", vec![("St9basic_iosIcSt11char_traitsIcEE", (-12 << 8) | 3)], 0),
        "Sd" => ("vmi", vec![("Si", 2), ("So", (8 << 8) | 2)], 2),
        _ => return None,
    };
    Some(r)
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNKSt3__16locale9has_facetERNS0_2idE", locale_has_facet),
    ("__ZNKSt3__16locale9use_facetERNS0_2idE", locale_use_facet),
    ("__ZNKSt3__16locale4nameEv", locale_name),
    ("__ZNKSt3__16localeeqERKS0_", locale_eq),
    ("__ZNSt3__16locale7classicEv", locale_classic),
    ("__ZNSt3__16locale5facet16__on_zero_sharedEv", facet_on_zero_shared),
    ("__ZNKSt3__18ios_base6getlocEv", ios_getloc),
    ("__ZNSt3__16localeC1EPKc", locale_named),
    ("__ZNSt3__16localeC2EPKc", locale_named),
    ("__ZNSt3__16localeC1ERKS0_", locale_copy),
    ("__ZNSt3__16localeC2ERKS0_", locale_copy),
    ("__ZNSt3__16localeC1Ev", locale_default),
    ("__ZNSt3__16localeC2Ev", locale_default),
    ("__ZNSt3__16localeD1Ev", locale_dtor),
    ("__ZNSt3__16localeD2Ev", locale_dtor),
    ("__ZNSt3__16localeaSERKS0_", locale_assign),
    ("__ZNSt3__16locale14__install_ctorERKS0_PNS0_5facetEl", locale_install_ctor),
    ("__ZNSt3__16locale2id5__getEv", locale_id_get),
    ("__ZNSt3__16locale5facetD1Ev", facet_dtor),
    ("__ZNSt3__16locale5facetD2Ev", facet_dtor),
    ("__ZNSt3__18ios_base5imbueERKNS_6localeE", ios_imbue),
    ("__ZNKSt3__18time_putIcNS_19ostreambuf_iteratorIcNS_11char_traitsIcEEEEE3putES4_RNS_8ios_baseEcPK2tmPKcSC_", time_put_pattern),
    ("__ZNSt3__18ios_base33__set_badbit_and_consider_rethrowEv", ios_badbit_rethrow),
    ("__ZNSt3__18ios_base4initEPv", ios_base_init),
    ("__ZNSt3__18ios_base5clearEj", ios_base_clear),
    ("__ZNSt3__19basic_iosIcNS_11char_traitsIcEEED2Ev", basic_ios_dtor),
    ("__ZNSt3__18ios_baseD2Ev", basic_ios_dtor),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE4syncEv", sb_zero),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE5imbueERKNS_6localeE", sb_imbue),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE5uflowEv", sb_uflow),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE6setbufEPci", sb_setbuf),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE6xsgetnEPci", sb_xsgetn),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE6xsputnEPKci", sb_xsputn),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE8overflowEi", sb_eof),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE9pbackfailEi", sb_eof),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE9showmanycEv", sb_zero),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE9underflowEv", sb_eof),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEEC2Ev", sb_ctor),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEED2Ev", sb_dtor),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE4readEPci", is_read),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE5seekgExNS_8ios_base7seekdirE", is_seekg_off),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE5tellgEv", is_tellg),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE5seekgENS_4fposI11__mbstate_tEE", is_seekg_pos),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE6sentryC1ERS3_b", is_sentry_ctor),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE6sentryC2ERS3_b", is_sentry_ctor),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEED0Ev", is_d0),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEED1Ev", is_d1),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEED2Ev", stream_d2),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERi", is_int),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERl", is_long),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERm", is_uint),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERs", is_short),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERt", is_ushort),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERy", is_ulonglong),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERb", is_bool),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERd", is_double),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEy", os_ulonglong),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEPKv", os_pointer),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE7seekoffExNS_8ios_base7seekdirEj", sb_seek_fail),
    ("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEE7seekposENS_4fposI11__mbstate_tEEj", sb_seek_fail),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERj", is_uint),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERx", is_long_long),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE3getEv", is_get_char),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE4peekEv", is_peek),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE7putbackEc", is_putback),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE6ignoreEii", is_ignore),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE7getlineEPcic", is_getline),
    ("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERf", is_float),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEE3putEc", os_put),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEE5writeEPKci", os_write),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEE5flushEv", os_flush),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEE6sentryC1ERS3_", os_sentry_ctor),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEE6sentryC2ERS3_", os_sentry_ctor),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEE6sentryD1Ev", os_sentry_dtor),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEE6sentryD2Ev", os_sentry_dtor),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEED0Ev", os_d0),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEED1Ev", os_d1),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEED2Ev", stream_d2),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEb", os_bool),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEd", os_double),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEf", os_float),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEs", os_short),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEt", os_ushort),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEPNS_15basic_streambufIcS2_EE", os_streambuf),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEi", os_int),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEj", os_uint),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEl", os_int),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEm", os_uint),
    ("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEx", os_longlong),
    ("__ZNSt3__114basic_iostreamIcNS_11char_traitsIcEEED0Ev", ios_d0),
    ("__ZNSt3__114basic_iostreamIcNS_11char_traitsIcEEED1Ev", ios_d1),
    ("__ZNSt3__114basic_iostreamIcNS_11char_traitsIcEEED2Ev", stream_d2),
    ("__ZThn8_NSt3__114basic_iostreamIcNS_11char_traitsIcEEED0Ev", thn8_ios_d0),
    ("__ZThn8_NSt3__114basic_iostreamIcNS_11char_traitsIcEEED1Ev", thn8_ios_d1),
    ("__ZTv0_n12_NSt3__113basic_istreamIcNS_11char_traitsIcEEED0Ev", v_is_d0),
    ("__ZTv0_n12_NSt3__113basic_istreamIcNS_11char_traitsIcEEED1Ev", v_is_d1),
    ("__ZTv0_n12_NSt3__113basic_ostreamIcNS_11char_traitsIcEEED0Ev", v_os_d0),
    ("__ZTv0_n12_NSt3__113basic_ostreamIcNS_11char_traitsIcEEED1Ev", v_os_d1),
    ("__ZTv0_n12_NSt3__114basic_iostreamIcNS_11char_traitsIcEEED0Ev", v_is_d0),
    ("__ZTv0_n12_NSt3__114basic_iostreamIcNS_11char_traitsIcEEED1Ev", v_is_d1),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("__ZTINSt3__18ios_baseE", ti_ios_base),
    ("__ZNSt3__14coutE", cout_sym),
    ("__ZNSt3__14cerrE", cerr_sym),
    ("__ZNSt3__13cinE", cin_sym),
    ("__ZTVNSt3__113basic_ostreamIcNS_11char_traitsIcEEEE", vt_ostream),
    ("__ZNSt3__18time_putIcNS_19ostreambuf_iteratorIcNS_11char_traitsIcEEEEE2idE", id_time_put_char),
    ("__ZNSt3__15ctypeIcE2idE", id_ctype_char),
    ("__ZNSt3__15ctypeIwE2idE", id_ctype_wchar),
    ("__ZNSt3__18numpunctIcE2idE", id_numpunct_char),
    ("__ZNSt3__18numpunctIwE2idE", id_numpunct_wchar),
    ("__ZNSt3__17codecvtIcc11__mbstate_tE2idE", id_codecvt_char),
    ("__ZNSt3__17collateIcE2idE", id_collate_char),
    ("__ZNSt3__17num_getIcNS_19istreambuf_iteratorIcNS_11char_traitsIcEEEEE2idE", id_num_get_char),
    ("__ZNSt3__17num_putIcNS_19ostreambuf_iteratorIcNS_11char_traitsIcEEEEE2idE", id_num_put_char),
    ("__ZTINSt3__115basic_streambufIcNS_11char_traitsIcEEEE", ti_streambuf),
    ("__ZTINSt3__113basic_istreamIcNS_11char_traitsIcEEEE", ti_istream),
    ("__ZTINSt3__113basic_ostreamIcNS_11char_traitsIcEEEE", ti_ostream),
    ("__ZTINSt3__114basic_iostreamIcNS_11char_traitsIcEEEE", ti_iostream),
    ("__ZTVNSt3__113basic_istreamIcNS_11char_traitsIcEEEE", vt_istream),
];

#[cfg(test)]
mod num_facet_tests {
    use super::*;
    use crate::testbench::Bench;

    const NUM_GET: &str = "__ZNSt3__17num_getIcNS_19istreambuf_iteratorIcNS_11char_traitsIcEEEEE2idE";
    const NUM_PUT: &str = "__ZNSt3__17num_putIcNS_19ostreambuf_iteratorIcNS_11char_traitsIcEEEEE2idE";

    fn facet_of(b: &mut Bench, id_sym: &str) -> GuestPtr {
        let loc = b.alloc(4);
        b.call_u32("__ZNSt3__16localeC1Ev", &[loc]);
        let id = crate::dyld::resolve_symbol(&mut b.m, id_sym).unwrap_or_else(|e| panic!("{id_sym}: {e}"));
        b.call_u32("__ZNKSt3__16locale9use_facetERNS0_2idE", &[loc, id])
    }

    fn slot(b: &Bench, f: GuestPtr, i: u32) -> GuestPtr {
        let vt = b.read_u32(f);
        b.read_u32(vt + (3 + i) * 4)
    }

    fn stream(b: &mut Bench) -> (GuestPtr, GuestPtr) {
        let sb = b.alloc(SB_SIZE);
        b.call_u32("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEEC2Ev", &[sb]);
        let ios = b.alloc(IOS_SIZE);
        b.call_u32("__ZNSt3__18ios_base4initEPv", &[ios, sb]);
        (sb, ios)
    }

    fn feed(b: &mut Bench, sb: GuestPtr, text: &str) {
        let p = b.bytes(text.as_bytes());
        b.m.mem_mut().write_u32(sb + 8, p);
        b.m.mem_mut().write_u32(sb + SB_GPTR, p);
        b.m.mem_mut().write_u32(sb + SB_EGPTR, p + text.len() as u32);
    }

    #[test]
    fn libcxx_num_get_parses_through_facet() {
        let mut b = Bench::new();
        let f = facet_of(&mut b, NUM_GET);
        let (sb, ios) = stream(&mut b);
        let err = b.alloc(4);
        let out = b.alloc(8);
        b.m.mem_mut().write_u32(err, 0);
        feed(&mut b, sb, "-42 ");
        let it = b.m.call_guest(slot(&b, f, 1), &[f, sb, 0, ios, err, out]).0;
        assert_eq!(it, sb);
        assert_eq!(b.read_u32(out) as i32, -42);
        assert_eq!(b.read_u32(err), 0);
        feed(&mut b, sb, "3.25e2");
        b.m.call_guest(slot(&b, f, 8), &[f, sb, 0, ios, err, out]);
        let lo = b.read_u32(out) as u64;
        let hi = b.read_u32(out + 4) as u64;
        assert_eq!(f64::from_bits(lo | (hi << 32)), 325.0);
        assert_eq!(b.read_u32(err), EOFBIT);
        b.m.mem_mut().write_u32(err, 0);
        feed(&mut b, sb, "99999999999");
        b.m.call_guest(slot(&b, f, 1), &[f, sb, 0, ios, err, out]);
        assert_eq!(b.read_u32(out) as i32, i32::MAX);
        assert_eq!(b.read_u32(err), FAILBIT | EOFBIT);
        b.m.mem_mut().write_u32(err, 0);
        b.m.mem_mut().write_u32(ios + IOS_FLAGS, F_BOOLALPHA | F_DEC);
        feed(&mut b, sb, "false!");
        b.m.call_guest(slot(&b, f, 0), &[f, sb, 0, ios, err, out]);
        assert_eq!(b.read(out, 1)[0], 0);
        assert_eq!(b.read_u32(err), 0);
        b.m.mem_mut().write_u32(ios + IOS_FLAGS, F_HEX);
        feed(&mut b, sb, "ff ");
        b.m.call_guest(slot(&b, f, 3), &[f, sb, 0, ios, err, out]);
        assert_eq!(b.read(out, 2), vec![0xff, 0]);
    }

    #[test]
    fn libcxx_num_put_formats_through_facet() {
        let mut b = Bench::new();
        let f = facet_of(&mut b, NUM_PUT);
        let (sb, ios) = stream(&mut b);
        let buf = b.alloc(64);
        b.m.mem_mut().write_u32(sb + 20, buf);
        b.m.mem_mut().write_u32(sb + SB_PPTR, buf);
        b.m.mem_mut().write_u32(sb + SB_EPPTR, buf + 64);
        b.m.mem_mut().write_u32(ios + IOS_WIDTH, 6);
        let it = b.m.call_guest(slot(&b, f, 1), &[f, sb, ios, b'*' as u32, (-42i32) as u32]).0;
        assert_eq!(it, sb);
        let v = 2.5f64.to_bits();
        b.m.call_guest(slot(&b, f, 5), &[f, sb, ios, b' ' as u32, v as u32, (v >> 32) as u32]);
        b.m.mem_mut().write_u32(ios + IOS_FLAGS, F_HEX | F_SHOWBASE);
        b.m.call_guest(slot(&b, f, 4), &[f, sb, ios, b' ' as u32, 255, 0]);
        b.m.mem_mut().write_u32(ios + IOS_FLAGS, F_BOOLALPHA);
        b.m.call_guest(slot(&b, f, 0), &[f, sb, ios, b' ' as u32, 1]);
        let end = b.read_u32(sb + SB_PPTR);
        assert_eq!(b.read(buf, end - buf), b"***-422.50xfftrue".to_vec());
        assert_eq!(b.read_u32(ios + IOS_WIDTH), 0);
    }

    fn stream_object(b: &mut Bench, ios: GuestPtr) -> GuestPtr {
        let vt = b.alloc(16);
        let obj = ios - 8;
        b.m.mem_mut().write_u32(vt, 8);
        b.m.mem_mut().write_u32(obj, vt + 12);
        obj
    }

    #[test]
    fn libcxx_stream_operators_for_float_short_and_streambuf() {
        let mut b = Bench::new();
        let block = b.alloc(8 + IOS_SIZE);
        let sb = b.alloc(SB_SIZE);
        b.call_u32("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEEC2Ev", &[sb]);
        b.call_u32("__ZNSt3__18ios_base4initEPv", &[block + 8, sb]);
        let os = stream_object(&mut b, block + 8);
        let ios = block + 8;
        let buf = b.alloc(64);
        b.m.mem_mut().write_u32(sb + 20, buf);
        b.m.mem_mut().write_u32(sb + SB_PPTR, buf);
        b.m.mem_mut().write_u32(sb + SB_EPPTR, buf + 64);
        assert_eq!(b.call_u32("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEf", &[os, 2.5f32.to_bits()]), os);
        b.call_u32("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEs", &[os, (-5i32) as u32]);
        b.call_u32("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEt", &[os, 65535]);
        let src = b.alloc(SB_SIZE);
        b.call_u32("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEEC2Ev", &[src]);
        feed(&mut b, src, "xyz");
        b.call_u32("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEPNS_15basic_streambufIcS2_EE", &[os, src]);
        b.m.mem_mut().write_u32(ios + IOS_FLAGS, F_HEX);
        b.call_u32("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEs", &[os, 0xffff]);
        let end = b.read_u32(sb + SB_PPTR);
        assert_eq!(b.read(buf, end - buf), b"2.5-565535xyzffff".to_vec());
        assert_eq!(b.read_u32(ios + IOS_STATE), 0);
        b.call_u32("__ZNSt3__113basic_ostreamIcNS_11char_traitsIcEEElsEPNS_15basic_streambufIcS2_EE", &[os, src]);
        assert_eq!(b.read_u32(ios + IOS_STATE), FAILBIT);
        b.m.mem_mut().write_u32(ios + IOS_STATE, 0);
        b.m.mem_mut().write_u32(ios + IOS_FLAGS, F_SKIPWS | F_DEC);
        feed(&mut b, sb, "  -3.75 next");
        let out = b.alloc(4);
        assert_eq!(b.call_u32("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERf", &[os, out]), os);
        assert_eq!(f32::from_bits(b.read_u32(out)), -3.75);
        assert_eq!(b.read_u32(ios + IOS_STATE), 0);
        b.call_u32("__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEErsERf", &[os, out]);
        assert_eq!(b.read_u32(ios + IOS_STATE) & FAILBIT, FAILBIT);
    }

    #[test]
    fn libcxx_istream_get_peek_putback_ignore_and_integers() {
        let mut b = Bench::new();
        let block = b.alloc(8 + IOS_SIZE);
        let sb = b.alloc(SB_SIZE);
        b.call_u32("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEEC2Ev", &[sb]);
        b.call_u32("__ZNSt3__18ios_base4initEPv", &[block + 8, sb]);
        let is = stream_object(&mut b, block + 8);
        let ios = block + 8;
        b.m.mem_mut().write_u32(ios + IOS_FLAGS, F_SKIPWS | F_DEC);
        feed(&mut b, sb, "ab;cd 4000000000 -9000000000");
        let p = "__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE";
        assert_eq!(b.call_u32(&format!("{p}3getEv"), &[is]), b'a' as u32);
        assert_eq!(b.call_u32(&format!("{p}4peekEv"), &[is]), b'b' as u32);
        b.call_u32(&format!("{p}7putbackEc"), &[is, b'a' as u32]);
        assert_eq!(b.call_u32(&format!("{p}3getEv"), &[is]), b'a' as u32);
        b.call_u32(&format!("{p}6ignoreEii"), &[is, 100, b';' as u32]);
        assert_eq!(b.read_u32(is + 4), 2);
        assert_eq!(b.call_u32(&format!("{p}3getEv"), &[is]), b'c' as u32);
        b.call_u32(&format!("{p}6ignoreEii"), &[is, 1, b'x' as u32]);
        let out = b.alloc(8);
        b.call_u32(&format!("{p}rsERj"), &[is, out]);
        assert_eq!(b.read_u32(out), 4_000_000_000);
        b.call_u32(&format!("{p}rsERx"), &[is, out]);
        assert_eq!(i64::from_le_bytes(b.read(out, 8).try_into().unwrap()), -9_000_000_000);
        assert_eq!(b.read_u32(ios + IOS_STATE) & FAILBIT, 0);
    }

    #[test]
    fn libcxx_istream_getline_short_and_unsigned_long() {
        let mut b = Bench::new();
        let block = b.alloc(8 + IOS_SIZE);
        let sb = b.alloc(SB_SIZE);
        b.call_u32("__ZNSt3__115basic_streambufIcNS_11char_traitsIcEEEC2Ev", &[sb]);
        b.call_u32("__ZNSt3__18ios_base4initEPv", &[block + 8, sb]);
        let is = stream_object(&mut b, block + 8);
        let ios = block + 8;
        let p = "__ZNSt3__113basic_istreamIcNS_11char_traitsIcEEE";
        let getline = format!("{p}7getlineEPcic");
        feed(&mut b, sb, "first line\nabcdefgh\n-40000 4000000000 -12");
        let buf = b.alloc(16);
        assert_eq!(b.call_u32(&getline, &[is, buf, 16, b'\n' as u32]), is);
        assert_eq!(b.read_cstr(buf), "first line");
        assert_eq!(b.read_u32(is + 4), 11);
        assert_eq!(b.read_u32(ios + IOS_STATE), 0);
        b.call_u32(&getline, &[is, buf, 4, b'\n' as u32]);
        assert_eq!(b.read_cstr(buf), "abc");
        assert_eq!(b.read_u32(is + 4), 3);
        assert_eq!(b.read_u32(ios + IOS_STATE), FAILBIT);
        b.m.mem_mut().write_u32(ios + IOS_STATE, 0);
        b.call_u32(&getline, &[is, buf, 16, b'\n' as u32]);
        assert_eq!(b.read_cstr(buf), "defgh");
        let out = b.alloc(4);
        b.m.mem_mut().write_u32(out, 0);
        b.call_u32(&format!("{p}rsERs"), &[is, out]);
        assert_eq!(b.read(out, 2), (i16::MIN).to_le_bytes().to_vec());
        assert_eq!(b.read_u32(ios + IOS_STATE), FAILBIT);
        b.m.mem_mut().write_u32(ios + IOS_STATE, 0);
        b.call_u32(&format!("{p}rsERm"), &[is, out]);
        assert_eq!(b.read_u32(out), 4_000_000_000);
        b.call_u32(&format!("{p}rsERs"), &[is, out]);
        assert_eq!(b.read(out, 2), (-12i16).to_le_bytes().to_vec());
        assert_eq!(b.read_u32(ios + IOS_STATE), EOFBIT);
        b.call_u32(&getline, &[is, buf, 16, b'\n' as u32]);
        assert_eq!(b.read_cstr(buf), "");
        assert_eq!(b.read_u32(is + 4), 0);
        assert_eq!(b.read_u32(ios + IOS_STATE), EOFBIT | FAILBIT);
    }
}
