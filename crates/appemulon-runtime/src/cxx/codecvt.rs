use crate::dyld::host_fn_trampoline;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const OWNERS: u32 = 4;
const C_LOCALE: u32 = 8;
const MAXCODE: u32 = 12;
const MODE: u32 = 16;
const SLOT_D0: u32 = 1;

const NOCONV: u32 = 3;
const CONSUME_HEADER: u32 = 4;
const GENERATE_HEADER: u32 = 2;
const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conv {
    Ok,
    Partial,
    Error,
}

impl Conv {
    fn code(self) -> u32 {
        match self {
            Conv::Ok => 0,
            Conv::Partial => 1,
            Conv::Error => 2,
        }
    }
}

fn encode_utf8(wc: u32) -> Vec<u8> {
    if wc < 0x80 {
        vec![wc as u8]
    } else if wc < 0x800 {
        vec![0xC0 | (wc >> 6) as u8, 0x80 | (wc & 0x3F) as u8]
    } else if wc < 0x10000 {
        vec![0xE0 | (wc >> 12) as u8, 0x80 | ((wc >> 6) & 0x3F) as u8, 0x80 | (wc & 0x3F) as u8]
    } else {
        vec![0xF0 | (wc >> 18) as u8, 0x80 | ((wc >> 12) & 0x3F) as u8, 0x80 | ((wc >> 6) & 0x3F) as u8, 0x80 | (wc & 0x3F) as u8]
    }
}

pub fn ucs4_to_utf8(from: &[u32], cap: usize, maxcode: u32, mode: u32) -> (Conv, usize, Vec<u8>) {
    let mut out = Vec::new();
    if mode & GENERATE_HEADER != 0 {
        if cap < 3 {
            return (Conv::Partial, 0, out);
        }
        out.extend_from_slice(&BOM);
    }
    for (i, &wc) in from.iter().enumerate() {
        if wc & 0xFFFF_F800 == 0xD800 || wc > maxcode {
            return (Conv::Error, i, out);
        }
        let bytes = encode_utf8(wc);
        if cap - out.len() < bytes.len() {
            return (Conv::Partial, i, out);
        }
        out.extend_from_slice(&bytes);
    }
    (Conv::Ok, from.len(), out)
}

fn skip_header(from: &[u8], mode: u32) -> usize {
    if mode & CONSUME_HEADER != 0 && from.starts_with(&BOM) {
        3
    } else {
        0
    }
}

enum Decoded {
    Char(u32, usize),
    Short,
    Bad,
}

fn decode_one(from: &[u8], maxcode: u32) -> Decoded {
    let c1 = from[0];
    let cont = |b: u8| b & 0xC0 == 0x80;
    let (t, n) = if c1 < 0x80 {
        (c1 as u32, 1)
    } else if c1 < 0xC2 {
        return Decoded::Bad;
    } else if c1 < 0xE0 {
        if from.len() < 2 {
            return Decoded::Short;
        }
        if !cont(from[1]) {
            return Decoded::Bad;
        }
        ((((c1 & 0x1F) as u32) << 6) | (from[1] & 0x3F) as u32, 2)
    } else if c1 < 0xF0 {
        if from.len() < 3 {
            return Decoded::Short;
        }
        let (c2, c3) = (from[1], from[2]);
        let lead_ok = match c1 {
            0xE0 => c2 & 0xE0 == 0xA0,
            0xED => c2 & 0xE0 == 0x80,
            _ => cont(c2),
        };
        if !lead_ok || !cont(c3) {
            return Decoded::Bad;
        }
        ((((c1 & 0x0F) as u32) << 12) | (((c2 & 0x3F) as u32) << 6) | (c3 & 0x3F) as u32, 3)
    } else if c1 < 0xF5 {
        if from.len() < 4 {
            return Decoded::Short;
        }
        let (c2, c3, c4) = (from[1], from[2], from[3]);
        let lead_ok = match c1 {
            0xF0 => (0x90..=0xBF).contains(&c2),
            0xF4 => c2 & 0xF0 == 0x80,
            _ => cont(c2),
        };
        if !lead_ok || !cont(c3) || !cont(c4) {
            return Decoded::Bad;
        }
        ((((c1 & 0x07) as u32) << 18) | (((c2 & 0x3F) as u32) << 12) | (((c3 & 0x3F) as u32) << 6) | (c4 & 0x3F) as u32, 4)
    } else {
        return Decoded::Bad;
    };
    if t > maxcode {
        return Decoded::Bad;
    }
    Decoded::Char(t, n)
}

pub fn utf8_to_ucs4(from: &[u8], cap: usize, maxcode: u32, mode: u32) -> (Conv, usize, Vec<u32>) {
    let mut i = skip_header(from, mode);
    let mut out = Vec::new();
    while i < from.len() && out.len() < cap {
        match decode_one(&from[i..], maxcode) {
            Decoded::Char(t, n) => {
                out.push(t);
                i += n;
            }
            Decoded::Short => return (Conv::Partial, i, out),
            Decoded::Bad => return (Conv::Error, i, out),
        }
    }
    let r = if i < from.len() { Conv::Partial } else { Conv::Ok };
    (r, i, out)
}

pub fn utf8_to_ucs4_length(from: &[u8], max: usize, maxcode: u32, mode: u32) -> usize {
    let mut i = skip_header(from, mode);
    let mut n = 0;
    while i < from.len() && n < max {
        match decode_one(&from[i..], maxcode) {
            Decoded::Char(_, len) => i += len,
            _ => break,
        }
        n += 1;
    }
    i
}

pub fn wide_to_c_locale(from: &[u32], cap: usize) -> (Conv, usize, Vec<u8>) {
    let mut out = Vec::new();
    for (i, &wc) in from.iter().enumerate() {
        if wc > 0xFF {
            return (Conv::Error, i, out);
        }
        if out.len() == cap {
            return (Conv::Partial, i, out);
        }
        out.push(wc as u8);
    }
    (Conv::Ok, from.len(), out)
}

fn read_wide(m: &Machine, from: GuestPtr, end: GuestPtr) -> Vec<u32> {
    let n = end.saturating_sub(from) / 4;
    (0..n).map(|i| m.mem().read_u32(from + i * 4)).collect()
}

fn read_narrow(m: &Machine, from: GuestPtr, end: GuestPtr) -> Vec<u8> {
    let n = end.saturating_sub(from);
    if n == 0 {
        Vec::new()
    } else {
        m.mem().bytes(from, n).to_vec()
    }
}

fn finish_out(m: &mut Machine, (r, used, out): (Conv, usize, Vec<u8>), from: GuestPtr, from_next: GuestPtr, to: GuestPtr, to_next: GuestPtr) {
    if !out.is_empty() {
        m.mem_mut().write_bytes(to, &out);
    }
    m.mem_mut().write_u32(from_next, from + used as u32 * 4);
    m.mem_mut().write_u32(to_next, to + out.len() as u32);
    m.ret_u32(r.code());
}

fn finish_in(m: &mut Machine, (r, used, out): (Conv, usize, Vec<u32>), from: GuestPtr, from_next: GuestPtr, to: GuestPtr, to_next: GuestPtr) {
    for (i, wc) in out.iter().enumerate() {
        m.mem_mut().write_u32(to + i as u32 * 4, *wc);
    }
    m.mem_mut().write_u32(from_next, from + used as u32);
    m.mem_mut().write_u32(to_next, to + out.len() as u32 * 4);
    m.ret_u32(r.code());
}

type CvtArgs = (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr);

fn utf8_do_out(m: &mut Machine) {
    let (this, _st, from, from_end, from_next, to, to_end, to_next): CvtArgs = m.args();
    let maxcode = m.mem().read_u32(this + MAXCODE);
    let mode = m.mem().read_u32(this + MODE);
    let src = read_wide(m, from, from_end);
    let r = ucs4_to_utf8(&src, to_end.saturating_sub(to) as usize, maxcode, mode);
    finish_out(m, r, from, from_next, to, to_next);
}

fn utf8_do_in(m: &mut Machine) {
    let (this, _st, from, from_end, from_next, to, to_end, to_next): CvtArgs = m.args();
    let maxcode = m.mem().read_u32(this + MAXCODE);
    let mode = m.mem().read_u32(this + MODE);
    let src = read_narrow(m, from, from_end);
    let r = utf8_to_ucs4(&src, (to_end.saturating_sub(to) / 4) as usize, maxcode, mode);
    finish_in(m, r, from, from_next, to, to_next);
}

fn utf8_do_unshift(m: &mut Machine) {
    let (_this, _st, to, _to_end, to_next): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.mem_mut().write_u32(to_next, to);
    m.ret_u32(NOCONV);
}

fn utf8_do_encoding(m: &mut Machine) {
    m.ret_i32(0);
}

fn do_always_noconv(m: &mut Machine) {
    m.ret_bool(false);
}

fn utf8_do_length(m: &mut Machine) {
    let (this, _st, from, from_end, max): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    let maxcode = m.mem().read_u32(this + MAXCODE);
    let mode = m.mem().read_u32(this + MODE);
    let src = read_narrow(m, from, from_end);
    let n = utf8_to_ucs4_length(&src, max as usize, maxcode, mode);
    m.ret_u32(n as u32);
}

fn utf8_do_max_length(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let mode = m.mem().read_u32(this + MODE);
    m.ret_u32(if mode & CONSUME_HEADER != 0 { 7 } else { 4 });
}

fn wide_do_out(m: &mut Machine) {
    let (_this, _st, from, from_end, from_next, to, to_end, to_next): CvtArgs = m.args();
    let src = read_wide(m, from, from_end);
    let r = wide_to_c_locale(&src, to_end.saturating_sub(to) as usize);
    finish_out(m, r, from, from_next, to, to_next);
}

fn wide_do_in(m: &mut Machine) {
    let (_this, _st, from, from_end, from_next, to, to_end, to_next): CvtArgs = m.args();
    let src = read_narrow(m, from, from_end);
    let cap = (to_end.saturating_sub(to) / 4) as usize;
    let n = src.len().min(cap);
    let out: Vec<u32> = src[..n].iter().map(|b| *b as u32).collect();
    let r = if n < src.len() { Conv::Partial } else { Conv::Ok };
    finish_in(m, (r, n, out), from, from_next, to, to_next);
}

fn wide_do_unshift(m: &mut Machine) {
    let (_this, _st, to, _to_end, to_next): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.mem_mut().write_u32(to_next, to);
    m.ret_u32(Conv::Ok.code());
}

fn wide_do_encoding(m: &mut Machine) {
    m.ret_i32(1);
}

fn wide_do_length(m: &mut Machine) {
    let (_this, _st, from, from_end, max): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    m.ret_u32(from_end.saturating_sub(from).min(max));
}

fn wide_do_max_length(m: &mut Machine) {
    m.ret_u32(1);
}

fn wide_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn wide_dtor_deleting(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    crate::libc::stdlib::release_block(m, this, "operator delete");
}

fn on_zero_shared(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let vptr = m.mem().read_u32(this);
    let d0 = m.mem().read_u32(vptr + SLOT_D0 * 4);
    m.call_guest(d0, &[this]);
}

fn wide_vtable(m: &mut Machine) -> GuestPtr {
    if let Some(v) = m.fw.cxx.except.vtables.get("codecvt<wchar_t,char,mbstate_t>") {
        return *v;
    }
    let slots: [(&str, HostFn); 10] = [
        ("__ZNSt3__17codecvtIwc11__mbstate_tED1Ev", wide_dtor),
        ("__ZNSt3__17codecvtIwc11__mbstate_tED0Ev", wide_dtor_deleting),
        ("std::__1::codecvt<wchar_t,char,mbstate_t>::__on_zero_shared()", on_zero_shared),
        ("__ZNKSt3__17codecvtIwc11__mbstate_tE6do_outERS1_PKwS5_RS5_PcS7_RS7_", wide_do_out),
        ("__ZNKSt3__17codecvtIwc11__mbstate_tE5do_inERS1_PKcS5_RS5_PwS7_RS7_", wide_do_in),
        ("__ZNKSt3__17codecvtIwc11__mbstate_tE10do_unshiftERS1_PcS4_RS4_", wide_do_unshift),
        ("__ZNKSt3__17codecvtIwc11__mbstate_tE11do_encodingEv", wide_do_encoding),
        ("__ZNKSt3__17codecvtIwc11__mbstate_tE16do_always_noconvEv", do_always_noconv),
        ("__ZNKSt3__17codecvtIwc11__mbstate_tE9do_lengthERS1_PKcS5_m", wide_do_length),
        ("__ZNKSt3__17codecvtIwc11__mbstate_tE13do_max_lengthEv", wide_do_max_length),
    ];
    let vt = m.alloc_static(8 + slots.len() as u32 * 4);
    m.mem_mut().write_u32(vt, 0);
    m.mem_mut().write_u32(vt + 4, 0);
    for (i, (n, f)) in slots.iter().enumerate() {
        let t = host_fn_trampoline(m, n, *f);
        m.mem_mut().write_u32(vt + 8 + i as u32 * 4, t);
    }
    m.fw.cxx.except.vtables.insert("codecvt<wchar_t,char,mbstate_t>", vt);
    vt
}

fn wide_ctor(m: &mut Machine) {
    let (this, refs): (GuestPtr, u32) = m.args();
    let vt = wide_vtable(m);
    m.mem_mut().write_u32(this, vt + 8);
    m.mem_mut().write_u32(this + OWNERS, refs.wrapping_sub(1));
    m.mem_mut().write_u32(this + C_LOCALE, 0);
    m.ret_u32(this);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNSt3__17codecvtIwc11__mbstate_tEC1Em", wide_ctor),
    ("__ZNSt3__17codecvtIwc11__mbstate_tEC2Em", wide_ctor),
    ("__ZNSt3__17codecvtIwc11__mbstate_tED1Ev", wide_dtor),
    ("__ZNSt3__17codecvtIwc11__mbstate_tED2Ev", wide_dtor),
    ("__ZNSt3__17codecvtIwc11__mbstate_tED0Ev", wide_dtor_deleting),
    ("__ZNKSt3__17codecvtIwc11__mbstate_tE6do_outERS1_PKwS5_RS5_PcS7_RS7_", wide_do_out),
    ("__ZNKSt3__17codecvtIwc11__mbstate_tE5do_inERS1_PKcS5_RS5_PwS7_RS7_", wide_do_in),
    ("__ZNKSt3__17codecvtIwc11__mbstate_tE10do_unshiftERS1_PcS4_RS4_", wide_do_unshift),
    ("__ZNKSt3__17codecvtIwc11__mbstate_tE11do_encodingEv", wide_do_encoding),
    ("__ZNKSt3__17codecvtIwc11__mbstate_tE16do_always_noconvEv", do_always_noconv),
    ("__ZNKSt3__17codecvtIwc11__mbstate_tE9do_lengthERS1_PKcS5_m", wide_do_length),
    ("__ZNKSt3__17codecvtIwc11__mbstate_tE13do_max_lengthEv", wide_do_max_length),
    ("__ZNKSt3__114__codecvt_utf8IwE6do_outER11__mbstate_tPKwS5_RS5_PcS7_RS7_", utf8_do_out),
    ("__ZNKSt3__114__codecvt_utf8IwE5do_inER11__mbstate_tPKcS5_RS5_PwS7_RS7_", utf8_do_in),
    ("__ZNKSt3__114__codecvt_utf8IwE10do_unshiftER11__mbstate_tPcS4_RS4_", utf8_do_unshift),
    ("__ZNKSt3__114__codecvt_utf8IwE11do_encodingEv", utf8_do_encoding),
    ("__ZNKSt3__114__codecvt_utf8IwE16do_always_noconvEv", do_always_noconv),
    ("__ZNKSt3__114__codecvt_utf8IwE9do_lengthER11__mbstate_tPKcS5_m", utf8_do_length),
    ("__ZNKSt3__114__codecvt_utf8IwE13do_max_lengthEv", utf8_do_max_length),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    const MAX: u32 = 0x10FFFF;

    #[test]
    fn utf8_encoding_round_trips() {
        let text: Vec<u32> = "aé€😀".chars().map(|c| c as u32).collect();
        let (r, used, out) = ucs4_to_utf8(&text, 64, MAX, 0);
        assert_eq!((r, used), (Conv::Ok, 4));
        assert_eq!(out, "aé€😀".as_bytes());
        let (r, used, back) = utf8_to_ucs4(&out, 64, MAX, 0);
        assert_eq!((r, used), (Conv::Ok, out.len()));
        assert_eq!(back, text);
        assert_eq!(utf8_to_ucs4_length(&out, 2, MAX, 0), 3);
    }

    #[test]
    fn utf8_partial_error_and_headers() {
        let (r, used, out) = ucs4_to_utf8(&[0x41, 0x20AC], 3, MAX, 0);
        assert_eq!((r, used, out), (Conv::Partial, 1, vec![0x41]));
        let (r, used, _) = ucs4_to_utf8(&[0x41, 0xD800], 8, MAX, 0);
        assert_eq!((r, used), (Conv::Error, 1));
        let (r, used, _) = ucs4_to_utf8(&[0x41, 0x100], 8, 0xFF, 0);
        assert_eq!((r, used), (Conv::Error, 1));
        let (r, _, out) = ucs4_to_utf8(&[0x41], 8, MAX, GENERATE_HEADER);
        assert_eq!((r, out), (Conv::Ok, vec![0xEF, 0xBB, 0xBF, 0x41]));
        let (r, used, out) = utf8_to_ucs4(&[0x41, 0xE2, 0x82], 8, MAX, 0);
        assert_eq!((r, used, out), (Conv::Partial, 1, vec![0x41]));
        let (r, used, _) = utf8_to_ucs4(&[0x41, 0xC0, 0x80], 8, MAX, 0);
        assert_eq!((r, used), (Conv::Error, 1));
        let (r, used, _) = utf8_to_ucs4(&[0xED, 0xA0, 0x80], 8, MAX, 0);
        assert_eq!((r, used), (Conv::Error, 0));
        let (r, used, out) = utf8_to_ucs4(&[0xEF, 0xBB, 0xBF, 0x42], 8, MAX, CONSUME_HEADER);
        assert_eq!((r, used, out), (Conv::Ok, 4, vec![0x42]));
        let (r, used, out) = utf8_to_ucs4(&[0x41, 0x42, 0x43], 2, MAX, 0);
        assert_eq!((r, used, out), (Conv::Partial, 2, vec![0x41, 0x42]));
    }

    #[test]
    fn guest_codecvt_utf8_converts_through_vtable_layout() {
        let mut b = Bench::new();
        let f = b.alloc(20);
        b.call_u32("__ZNSt3__17codecvtIwc11__mbstate_tEC2Em", &[f, 1]);
        assert_eq!(b.read_u32(f + OWNERS), 0);
        b.m.mem_mut().write_u32(f + MAXCODE, MAX);
        b.m.mem_mut().write_u32(f + MODE, 0);
        let src = b.alloc(8);
        b.m.mem_mut().write_u32(src, 0xE9);
        b.m.mem_mut().write_u32(src + 4, 0x1F600);
        let dst = b.alloc(16);
        let from_next = b.alloc(4);
        let to_next = b.alloc(4);
        let st = b.alloc(128);
        let r = b.call_u32("__ZNKSt3__114__codecvt_utf8IwE6do_outER11__mbstate_tPKwS5_RS5_PcS7_RS7_", &[f, st, src, src + 8, from_next, dst, dst + 16, to_next]);
        assert_eq!(r, 0);
        assert_eq!(b.read_u32(from_next), src + 8);
        assert_eq!(b.read_u32(to_next), dst + 6);
        assert_eq!(b.read(dst, 6), "é😀".as_bytes().to_vec());
        let wide = b.alloc(16);
        let r = b.call_u32("__ZNKSt3__114__codecvt_utf8IwE5do_inER11__mbstate_tPKcS5_RS5_PwS7_RS7_", &[f, st, dst, dst + 6, from_next, wide, wide + 16, to_next]);
        assert_eq!(r, 0);
        assert_eq!(b.read_u32(to_next), wide + 8);
        assert_eq!(b.read_u32(wide + 4), 0x1F600);
        assert_eq!(b.call_u32("__ZNKSt3__114__codecvt_utf8IwE13do_max_lengthEv", &[f]), 4);
        let base = b.read_u32(f);
        let wide_out = b.read_u32(base + 3 * 4);
        let r = b.m.call_guest(wide_out, &[f, st, src, src + 8, from_next, dst, dst + 16, to_next]).0;
        assert_eq!(r, 2);
        assert_eq!(b.read_u32(from_next), src + 4);
        assert_eq!(b.read(dst, 1), vec![0xE9]);
    }
}
