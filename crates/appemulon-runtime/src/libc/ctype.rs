use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

pub(crate) const CTYPE_A: u32 = 0x0000_0100;
pub(crate) const CTYPE_C: u32 = 0x0000_0200;
pub(crate) const CTYPE_D: u32 = 0x0000_0400;
pub(crate) const CTYPE_G: u32 = 0x0000_0800;
pub(crate) const CTYPE_L: u32 = 0x0000_1000;
pub(crate) const CTYPE_P: u32 = 0x0000_2000;
pub(crate) const CTYPE_S: u32 = 0x0000_4000;
pub(crate) const CTYPE_U: u32 = 0x0000_8000;
pub(crate) const CTYPE_X: u32 = 0x0001_0000;
pub(crate) const CTYPE_B: u32 = 0x0002_0000;
pub(crate) const CTYPE_R: u32 = 0x0004_0000;

pub fn class_bits(c: u32) -> u32 {
    if c > 0x7f {
        return 0;
    }
    let ch = c as u8;
    let mut bits = 0;
    if ch.is_ascii_alphabetic() {
        bits |= CTYPE_A;
    }
    if ch.is_ascii_control() {
        bits |= CTYPE_C;
    }
    if ch.is_ascii_digit() {
        bits |= CTYPE_D | (ch - b'0') as u32;
    }
    if ch.is_ascii_graphic() {
        bits |= CTYPE_G;
    }
    if ch.is_ascii_lowercase() {
        bits |= CTYPE_L;
    }
    if ch.is_ascii_punctuation() {
        bits |= CTYPE_P;
    }
    if ch.is_ascii_whitespace() || ch == 0x0b {
        bits |= CTYPE_S;
    }
    if ch.is_ascii_uppercase() {
        bits |= CTYPE_U;
    }
    if ch.is_ascii_hexdigit() {
        bits |= CTYPE_X;
        if !ch.is_ascii_digit() {
            bits |= 10 + (ch.to_ascii_lowercase() - b'a') as u32;
        }
    }
    if ch == b' ' || ch == b'\t' {
        bits |= CTYPE_B;
    }
    if ch.is_ascii_graphic() || ch == b' ' {
        bits |= CTYPE_R;
    }
    bits
}

pub fn rune_locale(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.rune_locale != 0 {
        return m.fw.libc.rune_locale;
    }
    let size = 0x3000;
    let p = m.alloc_static(size);
    m.mem_mut().write_bytes(p, b"RuneMagA");
    m.mem_mut().write_bytes(p + 8, b"NONE");
    let rt = p + 0x34;
    let ml = rt + 256 * 4;
    let mu = ml + 256 * 4;
    for c in 0..256u32 {
        m.mem_mut().write_u32(rt + c * 4, class_bits(c));
        let ch = c as u8;
        let lower = if c < 128 { ch.to_ascii_lowercase() as u32 } else { c };
        let upper = if c < 128 { ch.to_ascii_uppercase() as u32 } else { c };
        m.mem_mut().write_u32(ml + c * 4, lower);
        m.mem_mut().write_u32(mu + c * 4, upper);
    }
    m.fw.libc.rune_locale = p;
    p
}

fn maskrune(m: &mut Machine) {
    let (c, mask): (u32, u32) = m.args();
    m.ret_u32(class_bits(c) & mask);
}

fn tolower(m: &mut Machine) {
    let (c,): (i32,) = m.args();
    let r = if (0..128).contains(&c) {
        (c as u8).to_ascii_lowercase() as i32
    } else {
        c
    };
    m.ret_i32(r);
}

fn toupper(m: &mut Machine) {
    let (c,): (i32,) = m.args();
    let r = if (0..128).contains(&c) {
        (c as u8).to_ascii_uppercase() as i32
    } else {
        c
    };
    m.ret_i32(r);
}

macro_rules! is_fn {
    ($name:ident, $mask:expr) => {
        fn $name(m: &mut Machine) {
            let (c,): (u32,) = m.args();
            m.ret_bool(class_bits(c) & $mask != 0);
        }
    };
}

is_fn!(isalpha, CTYPE_A);
is_fn!(isdigit, CTYPE_D);
is_fn!(isspace, CTYPE_S);
is_fn!(isupper, CTYPE_U);
is_fn!(islower, CTYPE_L);
is_fn!(isxdigit, CTYPE_X);
is_fn!(isalnum, CTYPE_A | CTYPE_D);
is_fn!(ispunct, CTYPE_P);
is_fn!(isprint, CTYPE_R);
is_fn!(iscntrl, CTYPE_C);
is_fn!(isgraph, CTYPE_G);

fn digittoint(m: &mut Machine) {
    let (c,): (u32,) = m.args();
    let v = char::from_u32(c).and_then(|ch| ch.to_digit(16)).unwrap_or(0);
    m.ret_u32(v);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_digittoint", digittoint),
    ("___maskrune", maskrune),
    ("___tolower", tolower),
    ("___toupper", toupper),
    ("_tolower", tolower),
    ("_toupper", toupper),
    ("_isalpha", isalpha),
    ("_isdigit", isdigit),
    ("_isspace", isspace),
    ("_isupper", isupper),
    ("_islower", islower),
    ("_isxdigit", isxdigit),
    ("_isalnum", isalnum),
    ("_ispunct", ispunct),
    ("_isprint", isprint),
    ("_iscntrl", iscntrl),
    ("_isgraph", isgraph),
];
