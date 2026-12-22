use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

macro_rules! f64_unary {
    ($name:ident, $op:expr) => {
        fn $name(m: &mut Machine) {
            let (x,): (f64,) = m.args();
            let f: fn(f64) -> f64 = $op;
            m.ret_f64(f(x));
        }
    };
}

macro_rules! f32_unary {
    ($name:ident, $op:expr) => {
        fn $name(m: &mut Machine) {
            let (x,): (f32,) = m.args();
            let f: fn(f32) -> f32 = $op;
            m.ret_f32(f(x));
        }
    };
}

macro_rules! f64_binary {
    ($name:ident, $op:expr) => {
        fn $name(m: &mut Machine) {
            let (x, y): (f64, f64) = m.args();
            let f: fn(f64, f64) -> f64 = $op;
            m.ret_f64(f(x, y));
        }
    };
}

macro_rules! f32_binary {
    ($name:ident, $op:expr) => {
        fn $name(m: &mut Machine) {
            let (x, y): (f32, f32) = m.args();
            let f: fn(f32, f32) -> f32 = $op;
            m.ret_f32(f(x, y));
        }
    };
}

fn c_fmod(x: f64, y: f64) -> f64 {
    x % y
}

fn c_fmodf(x: f32, y: f32) -> f32 {
    x % y
}

fn c_remainder(x: f64, y: f64) -> f64 {
    if y == 0.0 || x.is_infinite() || x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    x - (x / y).round_ties_even() * y
}

fn c_remainderf(x: f32, y: f32) -> f32 {
    c_remainder(x as f64, y as f64) as f32
}

fn c_round(x: f64) -> f64 {
    x.round()
}

f64_unary!(sin, f64::sin);
f64_unary!(cos, f64::cos);
f64_unary!(tan, f64::tan);
f64_unary!(asin, f64::asin);
f64_unary!(acos, f64::acos);
f64_unary!(atan, f64::atan);
f64_unary!(sinh, f64::sinh);
f64_unary!(cosh, f64::cosh);
f64_unary!(tanh, f64::tanh);
f64_unary!(exp, f64::exp);
f64_unary!(exp2, f64::exp2);
f64_unary!(log, f64::ln);
f64_unary!(log2, f64::log2);
f64_unary!(log10, f64::log10);
f64_unary!(sqrt, f64::sqrt);
f64_unary!(cbrt, f64::cbrt);
f64_unary!(ceil, f64::ceil);
f64_unary!(floor, f64::floor);
f64_unary!(trunc, f64::trunc);
f64_unary!(round, c_round);
f64_unary!(fabs, f64::abs);
f64_binary!(atan2, f64::atan2);
f64_binary!(pow, f64::powf);
f64_binary!(fmod, c_fmod);
f64_binary!(hypot, f64::hypot);
f64_binary!(nextafter, next_after);

fn next_after(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return x + y;
    }
    if x == y {
        return y;
    }
    if x == 0.0 {
        return f64::from_bits(1).copysign(y);
    }
    let bits = x.to_bits();
    let away = (y > x) == (x > 0.0);
    f64::from_bits(if away { bits + 1 } else { bits - 1 })
}
f64_binary!(fmin, f64::min);
f64_binary!(fmax, f64::max);

f32_unary!(sinf, f32::sin);
f32_unary!(cosf, f32::cos);
f32_unary!(tanf, f32::tan);
f32_unary!(asinf, f32::asin);
f32_unary!(acosf, f32::acos);
f32_unary!(atanf, f32::atan);
f32_unary!(expf, f32::exp);
f32_unary!(logf, f32::ln);
f32_unary!(log10f, f32::log10);
f32_unary!(log2f, f32::log2);
f32_unary!(sqrtf, f32::sqrt);
f32_unary!(ceilf, f32::ceil);
f32_unary!(floorf, f32::floor);
f32_unary!(truncf, f32::trunc);
f32_unary!(roundf, f32::round);
f32_unary!(fabsf, f32::abs);
f32_binary!(atan2f, f32::atan2);
f32_binary!(powf, f32::powf);
f32_binary!(fmodf, c_fmodf);
f32_binary!(remainderf, c_remainderf);
f64_binary!(remainder, c_remainder);
f32_binary!(hypotf, f32::hypot);
f32_binary!(fminf, f32::min);
f32_binary!(fmaxf, f32::max);
f32_binary!(fdimf, libm::fdimf);
f32_binary!(nextafterf, libm::nextafterf);

f32_unary!(acoshf, libm::acoshf);
f32_unary!(asinhf, libm::asinhf);
f32_unary!(atanhf, libm::atanhf);
f32_unary!(cbrtf, libm::cbrtf);
f32_unary!(erff, libm::erff);
f32_unary!(erfcf, libm::erfcf);
f32_unary!(expm1f, libm::expm1f);
f32_unary!(log1pf, libm::log1pf);
f32_unary!(tgammaf, libm::tgammaf);
f32_unary!(logbf, c_logbf);
f64_unary!(j0, libm::j0);
f64_unary!(j1, libm::j1);
f64_unary!(y0, libm::y0);
f64_unary!(y1, libm::y1);

fn c_logbf(x: f32) -> f32 {
    if x == 0.0 {
        return f32::NEG_INFINITY;
    }
    if !x.is_finite() {
        return x * x;
    }
    libm::ilogbf(x) as f32
}

fn fmaf(m: &mut Machine) {
    let (x, y, z): (f32, f32, f32) = m.args();
    m.ret_f32(libm::fmaf(x, y, z));
}

fn ilogb(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_i32(libm::ilogb(x));
}

fn ilogbf(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_i32(libm::ilogbf(x));
}

fn jn(m: &mut Machine) {
    let (n, x): (i32, f64) = m.args();
    m.ret_f64(libm::jn(n, x));
}

fn yn(m: &mut Machine) {
    let (n, x): (i32, f64) = m.args();
    m.ret_f64(libm::yn(n, x));
}

fn lgamma_r(m: &mut Machine) {
    let (x, sign): (f64, GuestPtr) = m.args();
    let (v, s) = libm::lgamma_r(x);
    if sign != 0 {
        m.mem_mut().write_u32(sign, s as u32);
    }
    m.ret_f64(v);
}

fn lgammaf_r(m: &mut Machine) {
    let (x, sign): (f32, GuestPtr) = m.args();
    let (v, s) = libm::lgammaf_r(x);
    if sign != 0 {
        m.mem_mut().write_u32(sign, s as u32);
    }
    m.ret_f32(v);
}

fn remquo(m: &mut Machine) {
    let (x, y, quo): (f64, f64, GuestPtr) = m.args();
    let (r, q) = libm::remquo(x, y);
    if quo != 0 {
        m.mem_mut().write_u32(quo, q as u32);
    }
    m.ret_f64(r);
}

fn remquof(m: &mut Machine) {
    let (x, y, quo): (f32, f32, GuestPtr) = m.args();
    let (r, q) = libm::remquof(x, y);
    if quo != 0 {
        m.mem_mut().write_u32(quo, q as u32);
    }
    m.ret_f32(r);
}

fn nan_payload(tag: &[u8]) -> u64 {
    let (digits, radix) = match tag {
        [b'0', b'x' | b'X', rest @ ..] => (rest, 16),
        [b'0', rest @ ..] => (rest, 8),
        _ => (tag, 10),
    };
    digits.iter().map_while(|c| (*c as char).to_digit(radix)).fold(0u64, |v, d| v.wrapping_mul(radix as u64).wrapping_add(d as u64))
}

fn nanf(m: &mut Machine) {
    let (tag,): (GuestPtr,) = m.args();
    let payload = if tag == 0 { 0 } else { nan_payload(m.mem().cstr_bytes(tag)) };
    m.ret_f32(f32::from_bits(0x7fc0_0000 | (payload as u32 & 0x003f_ffff)));
}

fn nearbyintf(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    let r = round_in_mode(x as f64, m.cpu.fpscr());
    m.ret_f32(r as f32);
}

fn signbitf(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_i32(x.is_sign_negative() as i32);
}

fn lround(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_i32(x.round() as i32);
}

fn llround(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_u64(x.round() as i64 as u64);
}

fn lroundf(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_i32(x.round() as i32);
}

fn modf(m: &mut Machine) {
    let (x, ip): (f64, GuestPtr) = m.args();
    let t = x.trunc();
    m.mem_mut().write_f64(ip, t);
    m.ret_f64(x - t);
}

fn split_f64(x: f64) -> (f64, i32) {
    if x == 0.0 || !x.is_finite() {
        return (x, 0);
    }
    let (x, bias) = if x.abs() < f64::MIN_POSITIVE { (x * 2f64.powi(64), 64) } else { (x, 0) };
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let mant = f64::from_bits((bits & !(0x7ffu64 << 52)) | (1022u64 << 52));
    (mant, exp - 1022 - bias)
}

fn split_f32(x: f32) -> (f32, i32) {
    if x == 0.0 || !x.is_finite() {
        return (x, 0);
    }
    let (x, bias) = if x.abs() < f32::MIN_POSITIVE { (x * 2f32.powi(32), 32) } else { (x, 0) };
    let bits = x.to_bits();
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = f32::from_bits((bits & !(0xffu32 << 23)) | (126u32 << 23));
    (mant, exp - 126 - bias)
}

fn frexp(m: &mut Machine) {
    let (x, ep): (f64, GuestPtr) = m.args();
    let (mant, e) = split_f64(x);
    m.mem_mut().write_u32(ep, e as u32);
    m.ret_f64(mant);
}

fn frexpf(m: &mut Machine) {
    let (x, ep): (f32, GuestPtr) = m.args();
    let (mant, e) = split_f32(x);
    m.mem_mut().write_u32(ep, e as u32);
    m.ret_f32(mant);
}

fn scalbn(x: f64, n: i32) -> f64 {
    let up = f64::from_bits(0x7fe0_0000_0000_0000);
    let down = f64::from_bits(0x0360_0000_0000_0000);
    let (mut y, mut n) = (x, n);
    if n > 1023 {
        y *= up;
        n -= 1023;
        if n > 1023 {
            y *= up;
            n = (n - 1023).min(1023);
        }
    } else if n < -1022 {
        y *= down;
        n += 969;
        if n < -1022 {
            y *= down;
            n = (n + 969).max(-1022);
        }
    }
    y * f64::from_bits(((0x3ff + n) as u64) << 52)
}

fn scalbnf(x: f32, n: i32) -> f32 {
    let up = f32::from_bits(0x7f00_0000);
    let down = f32::from_bits(0x0c80_0000);
    let (mut y, mut n) = (x, n);
    if n > 127 {
        y *= up;
        n -= 127;
        if n > 127 {
            y *= up;
            n = (n - 127).min(127);
        }
    } else if n < -126 {
        y *= down;
        n += 102;
        if n < -126 {
            y *= down;
            n = (n + 102).max(-126);
        }
    }
    y * f32::from_bits(((0x7f + n) as u32) << 23)
}

fn ldexp(m: &mut Machine) {
    let (x, e): (f64, i32) = m.args();
    m.ret_f64(scalbn(x, e));
}

fn ldexpf(m: &mut Machine) {
    let (x, e): (f32, i32) = m.args();
    m.ret_f32(scalbnf(x, e));
}

fn powi_f64(a: f64, b: i32) -> f64 {
    let recip = b < 0;
    let mut a = a;
    let mut b = b;
    let mut r = 1.0;
    loop {
        if b & 1 != 0 {
            r *= a;
        }
        b /= 2;
        if b == 0 {
            break;
        }
        a *= a;
    }
    if recip {
        1.0 / r
    } else {
        r
    }
}

fn powi_f32(a: f32, b: i32) -> f32 {
    let recip = b < 0;
    let mut a = a;
    let mut b = b;
    let mut r = 1.0;
    loop {
        if b & 1 != 0 {
            r *= a;
        }
        b /= 2;
        if b == 0 {
            break;
        }
        a *= a;
    }
    if recip {
        1.0 / r
    } else {
        r
    }
}

fn powidf2(m: &mut Machine) {
    let (a, b): (f64, i32) = m.args();
    m.ret_f64(powi_f64(a, b));
}

fn powisf2(m: &mut Machine) {
    let (a, b): (f32, i32) = m.args();
    m.ret_f32(powi_f32(a, b));
}

const UDIVSI3: [u32; 2] = [0xE730F110, 0xE12FFF1E];
const DIVSI3: [u32; 2] = [0xE710F110, 0xE12FFF1E];
const UMODSI3: [u32; 3] = [0xE732F110, 0xE0600192, 0xE12FFF1E];
const MODSI3: [u32; 3] = [0xE712F110, 0xE0600192, 0xE12FFF1E];

const MEMCPY: [u32; 25] = [
    0xE0403001, 0xE1530002, 0x359FF050, 0xE1803001, 0xE3130003, 0x1A000009, 0xE3520C02, 0x259FF03C, 0xE1A0C000, 0xE2522004, 0x54913004, 0x548C3004, 0x5AFFFFFB, 0xE2922004, 0x012FFF1E, 0xEA000002, 0xE3520060, 0x259FF014,
    0xE1A0C000, 0xE2522001, 0x54D13001, 0x54CC3001, 0x5AFFFFFB, 0xE12FFF1E, 0,
];
const MEMMOVE: [u32; 18] = [
    0xE3520060, 0x259FF038, 0xE1500001, 0x9A000006, 0xE0811002, 0xE080C002, 0xE2522001, 0x55713001, 0x556C3001, 0x5AFFFFFB, 0xE12FFF1E, 0xE1A0C000, 0xE2522001, 0x54D13001, 0x54CC3001, 0x5AFFFFFB, 0xE12FFF1E, 0,
];
const MEMSET: [u32; 21] = [
    0xE3100003, 0x1A00000A, 0xE3520C02, 0x259FF03C, 0xE20130FF, 0xE1833403, 0xE1833803, 0xE1A0C000, 0xE2522004, 0x548C3004, 0x5AFFFFFC, 0xE2922004, 0xEA000002, 0xE3520060, 0x259FF010, 0xE1A0C000, 0xE2522001, 0x54CC1001, 0x5AFFFFFC,
    0xE12FFF1E, 0,
];
const MEMCMP: [u32; 12] = [0xE3520060, 0x259FF020, 0xE1A0C000, 0xE2522001, 0x43A00000, 0x412FFF1E, 0xE4DC3001, 0xE4D10001, 0xE0530000, 0x0AFFFFF8, 0xE12FFF1E, 0];

const LDEXP: [u32; 14] = [0xE300C3FE, 0xE082300C, 0xE300C7FD, 0xE153000C, 0x859FF01C, 0xE2833001, 0xE1A03A03, 0xE3A0C000, 0xEC410B10, 0xEC43CB11, 0xEE200B01, 0xEC510B10, 0xE12FFF1E, 0];
const LDEXPF: [u32; 11] = [0xE281307E, 0xE35300FD, 0x859FF018, 0xE2833001, 0xE1A03B83, 0xEE000A10, 0xEE003A90, 0xEE200A20, 0xEE100A10, 0xE12FFF1E, 0];
const FIXDFDI: [u32; 14] = [0xEC410B10, 0xEEB01BC0, 0xE3A02000, 0xE3A03441, 0xE38338E0, 0xEC432B12, 0xEEB41B42, 0xEEF1FA10, 0xA59FF00C, 0xEEBD0BC0, 0xEE100A10, 0xE1A01FC0, 0xE12FFF1E, 0];
const FIXSFDI: [u32; 15] = [0xEE000A10, 0xEEB70AC0, 0xEEB01BC0, 0xE3A02000, 0xE3A03441, 0xE38338E0, 0xEC432B12, 0xEEB41B42, 0xEEF1FA10, 0xA59FF00C, 0xEEBD0BC0, 0xEE100A10, 0xE1A01FC0, 0xE12FFF1E, 0];
const FIXUNSDFDI: [u32; 13] = [0xEC410B10, 0xE3A02000, 0xE3A03441, 0xE38338F0, 0xEC432B12, 0xEEB40B42, 0xEEF1FA10, 0xA59FF00C, 0xEEBC0BC0, 0xEE100A10, 0xE3A01000, 0xE12FFF1E, 0];
const FIXUNSSFDI: [u32; 14] = [0xEE000A10, 0xEEB70AC0, 0xE3A02000, 0xE3A03441, 0xE38338F0, 0xEC432B12, 0xEEB40B42, 0xEEF1FA10, 0xA59FF00C, 0xEEBC0BC0, 0xEE100A10, 0xE3A01000, 0xE12FFF1E, 0];
const FLOATDIDF: [u32; 12] = [0xEE001A10, 0xEEB81BC0, 0xE3A02000, 0xE3A03441, 0xE38338F0, 0xEC432B12, 0xEE211B02, 0xEE000A10, 0xEEB80B40, 0xEE300B01, 0xEC510B10, 0xE12FFF1E];
const FLOATUNDIDF: [u32; 12] = [0xEE001A10, 0xEEB81B40, 0xE3A02000, 0xE3A03441, 0xE38338F0, 0xEC432B12, 0xEE211B02, 0xEE000A10, 0xEEB80B40, 0xEE300B01, 0xEC510B10, 0xE12FFF1E];
const FLOATDISF: [u32; 26] = [
    0xE1A0CFC1, 0xE020000C, 0xE021100C, 0xE050000C, 0xE0C1100C, 0xE20CC102, 0xE3510602, 0x3A000003, 0xE1B03A80, 0xE1A005A0, 0x13800001, 0xE1A00580, 0xEE001A10, 0xEEB81B40, 0xE3A02000, 0xE3A03441, 0xE38338F0, 0xEC432B12, 0xEE211B02,
    0xEE000A10, 0xEEB80B40, 0xEE300B01, 0xEEB70BC0, 0xEE100A10, 0xE020000C, 0xE12FFF1E,
];
const FLOATUNDISF: [u32; 19] = [
    0xE3510602, 0x3A000003, 0xE1B03A80, 0xE1A005A0, 0x13800001, 0xE1A00580, 0xEE001A10, 0xEEB81B40, 0xE3A02000, 0xE3A03441, 0xE38338F0, 0xEC432B12, 0xEE211B02, 0xEE000A10, 0xEEB80B40, 0xEE300B01, 0xEEB70BC0, 0xEE100A10,
    0xE12FFF1E,
];
const MULDI3: [u32; 5] = [0xE00C0390, 0xE02CC291, 0xE0810290, 0xE081100C, 0xE12FFF1E];
const STRLEN: [u32; 7] = [0xE1A0C000, 0xE4DC3001, 0xE3530000, 0x1AFFFFFC, 0xE04C0000, 0xE2400001, 0xE12FFF1E];
const STRCMP: [u32; 7] = [0xE4D02001, 0xE4D13001, 0xE3520001, 0x21520003, 0x0AFFFFFA, 0xE0420003, 0xE12FFF1E];
const FABS: [u32; 2] = [0xE3C11102, 0xE12FFF1E];
const FABSF: [u32; 2] = [0xE3C00102, 0xE12FFF1E];

pub const GUEST_CODE: &[(&str, &[u32], bool)] = &[
    ("___divsi3", &DIVSI3, false),
    ("___modsi3", &MODSI3, false),
    ("___udivsi3", &UDIVSI3, false),
    ("___umodsi3", &UMODSI3, false),
    ("_memcpy", &MEMCPY, true),
    ("_memmove", &MEMMOVE, true),
    ("_memset", &MEMSET, true),
    ("_memcmp", &MEMCMP, true),
    ("_ldexp", &LDEXP, true),
    ("_ldexpf", &LDEXPF, true),
    ("_scalbn", &LDEXP, true),
    ("_scalbnf", &LDEXPF, true),
    ("___fixdfdi", &FIXDFDI, true),
    ("___fixsfdi", &FIXSFDI, true),
    ("___fixunsdfdi", &FIXUNSDFDI, true),
    ("___fixunssfdi", &FIXUNSSFDI, true),
    ("___floatdidf", &FLOATDIDF, false),
    ("___floatundidf", &FLOATUNDIDF, false),
    ("___floatdisf", &FLOATDISF, false),
    ("___floatundisf", &FLOATUNDISF, false),
    ("___muldi3", &MULDI3, false),
    ("_strlen", &STRLEN, false),
    ("_strcmp", &STRCMP, false),
    ("_fabs", &FABS, false),
    ("_fabsf", &FABSF, false),
];

fn muldi3(m: &mut Machine) {
    let (a, b): (u64, u64) = m.args();
    m.ret_u64(a.wrapping_mul(b));
}

fn udivdi3(m: &mut Machine) {
    let (a, b): (u64, u64) = m.args();
    if b == 0 {
        m.ret_u64(0);
        return;
    }
    m.ret_u64(a / b);
}

fn umoddi3(m: &mut Machine) {
    let (a, b): (u64, u64) = m.args();
    if b == 0 {
        m.ret_u64(0);
        return;
    }
    m.ret_u64(a % b);
}

fn divdi3(m: &mut Machine) {
    let (a, b): (i64, i64) = m.args();
    if b == 0 {
        m.ret_u64(0);
        return;
    }
    m.ret_u64(a.wrapping_div(b) as u64);
}

fn moddi3(m: &mut Machine) {
    let (a, b): (i64, i64) = m.args();
    if b == 0 {
        m.ret_u64(0);
        return;
    }
    m.ret_u64(a.wrapping_rem(b) as u64);
}

fn sat_i64(x: f64) -> i64 {
    if x.is_nan() {
        0
    } else {
        x as i64
    }
}

fn fixdfdi(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_u64(sat_i64(x) as u64);
}

fn fixsfdi(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_u64(sat_i64(x as f64) as u64);
}

fn fixunsdfdi(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_u64(if x <= 0.0 || x.is_nan() { 0 } else { x as u64 });
}

fn fixunssfdi(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_u64(if x <= 0.0 || x.is_nan() { 0 } else { x as u64 });
}

fn floatdidf(m: &mut Machine) {
    let (x,): (i64,) = m.args();
    m.ret_f64(x as f64);
}

fn floatundidf(m: &mut Machine) {
    let (x,): (u64,) = m.args();
    m.ret_f64(x as f64);
}

fn floatdisf(m: &mut Machine) {
    let (x,): (i64,) = m.args();
    m.ret_f32(x as f32);
}

fn floatundisf(m: &mut Machine) {
    let (x,): (u64,) = m.args();
    m.ret_f32(x as f32);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_sin", sin),
    ("_cos", cos),
    ("_tan", tan),
    ("_asin", asin),
    ("_acos", acos),
    ("_atan", atan),
    ("_sinh", sinh),
    ("_cosh", cosh),
    ("_tanh", tanh),
    ("_exp", exp),
    ("_exp2", exp2),
    ("_log", log),
    ("_log2", log2),
    ("_log10", log10),
    ("_sqrt", sqrt),
    ("_cbrt", cbrt),
    ("_ceil", ceil),
    ("_floor", floor),
    ("_trunc", trunc),
    ("_round", round),
    ("_fabs", fabs),
    ("_atan2", atan2),
    ("_pow", pow),
    ("_fmod", fmod),
    ("_fmodl", fmod),
    ("_hypot", hypot),
    ("_nextafter", nextafter),
    ("_fmin", fmin),
    ("_fmax", fmax),
    ("_sinf", sinf),
    ("_cosf", cosf),
    ("_tanf", tanf),
    ("_asinf", asinf),
    ("_acosf", acosf),
    ("_atanf", atanf),
    ("_expf", expf),
    ("_logf", logf),
    ("_log10f", log10f),
    ("_log2f", log2f),
    ("_sqrtf", sqrtf),
    ("_ceilf", ceilf),
    ("_floorf", floorf),
    ("_truncf", truncf),
    ("_roundf", roundf),
    ("_fabsf", fabsf),
    ("_atan2f", atan2f),
    ("_powf", powf),
    ("___powidf2", powidf2),
    ("___powisf2", powisf2),
    ("_fmodf", fmodf),
    ("_remainderf", remainderf),
    ("_remainder", remainder),
    ("_hypotf", hypotf),
    ("_fminf", fminf),
    ("_fmaxf", fmaxf),
    ("_fdimf", fdimf),
    ("_fmaf", fmaf),
    ("_nextafterf", nextafterf),
    ("_acoshf", acoshf),
    ("_asinhf", asinhf),
    ("_atanhf", atanhf),
    ("_cbrtf", cbrtf),
    ("_erff", erff),
    ("_erfcf", erfcf),
    ("_expm1f", expm1f),
    ("_log1pf", log1pf),
    ("_logbf", logbf),
    ("_ilogb", ilogb),
    ("_ilogbf", ilogbf),
    ("_tgammaf", tgammaf),
    ("_lgamma_r", lgamma_r),
    ("_lgammaf_r", lgammaf_r),
    ("_remquo", remquo),
    ("_remquof", remquof),
    ("_j0", j0),
    ("_j1", j1),
    ("_jn", jn),
    ("_y0", y0),
    ("_y1", y1),
    ("_yn", yn),
    ("_nanf", nanf),
    ("_lround", lround),
    ("_lroundl", lround),
    ("_llround", llround),
    ("_lroundf", lroundf),
    ("_modf", modf),
    ("_frexp", frexp),
    ("_frexpf", frexpf),
    ("_ldexp", ldexp),
    ("_ldexpf", ldexpf),
    ("_scalbn", ldexp),
    ("_scalbnf", ldexpf),
    ("___udivdi3", udivdi3),
    ("___muldi3", muldi3),
    ("___umoddi3", umoddi3),
    ("___divdi3", divdi3),
    ("___moddi3", moddi3),
    ("___fixdfdi", fixdfdi),
    ("___fixsfdi", fixsfdi),
    ("___fixunsdfdi", fixunsdfdi),
    ("___fixunssfdi", fixunssfdi),
    ("___floatdidf", floatdidf),
    ("___floatundidf", floatundidf),
    ("___floatdisf", floatdisf),
    ("___floatundisf", floatundisf),
    ("_lrintf", lrintf),
    ("_lrint", lrint),
    ("_llrint", llrint),
    ("_llrintl", llrint),
    ("_llrintf", llrintf),
    ("_sinhf", sinhf),
    ("_coshf", coshf),
    ("_tanhf", tanhf),
    ("_exp2f", exp2f),
    ("_modff", modff),
    ("_rint", rint),
    ("_nearbyint", rint),
    ("_nearbyintf", nearbyintf),
    ("_rintf", rintf),
    ("___exp10", exp10),
    ("___exp10f", exp10f),
    ("___isfinited", isfinited),
    ("___isnand", isnand),
    ("___isinfd", isinfd),
    ("___isnanf", isnanf),
    ("___isinff", isinff),
    ("___isfinitef", isfinitef),
    ("___signbitf", signbitf),
    ("___sincos_stret", sincos_stret),
    ("___sincosf_stret", sincosf_stret),
];

fn lrintf(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    let r = v.round_ties_even();
    m.ret_i32(r as i32);
}

fn lrint(m: &mut Machine) {
    let (v,): (f64,) = m.args();
    m.ret_i32(v.round_ties_even() as i32);
}

fn round_in_mode(x: f64, fpscr: u32) -> f64 {
    match (fpscr >> 22) & 3 {
        1 => x.ceil(),
        2 => x.floor(),
        3 => x.trunc(),
        _ => x.round_ties_even(),
    }
}

fn llrint(m: &mut Machine) {
    let (v,): (f64,) = m.args();
    let r = round_in_mode(v, m.cpu.fpscr());
    m.ret_u64(r as i64 as u64);
}

fn llrintf(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    let r = round_in_mode(v as f64, m.cpu.fpscr());
    m.ret_u64(r as i64 as u64);
}

fn sinhf(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    m.ret_f32(v.sinh());
}

fn coshf(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    m.ret_f32(v.cosh());
}

fn tanhf(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    m.ret_f32(v.tanh());
}

fn exp2f(m: &mut Machine) {
    let (x,): (f32,) = m.args();
    m.ret_f32(x.exp2());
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

fn modff(m: &mut Machine) {
    let (x, ip): (f32, GuestPtr) = m.args();
    let i = x.trunc();
    if ip != 0 {
        m.mem_mut().write_u32(ip, i.to_bits());
    }
    let f = if x.is_infinite() { 0.0f32.copysign(x) } else { x - i };
    m.ret_f32(f);
}

#[cfg(test)]
mod tests {
    use super::*;
    use appemulon_cpu::{Cpu, RunExit};

    const RET: u32 = 0x8000;
    const HOST: u32 = 0x8004;
    const CODE: u32 = 0x10000;

    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct Rig {
        cpu: Cpu,
        seed: u64,
        next_code: u32,
        _serial: std::sync::MutexGuard<'static, ()>,
    }

    impl Rig {
        fn new() -> Self {
            let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            let mut cpu = Cpu::new().unwrap();
            cpu.mem_mut().write_u32(RET, 0xEF00_0000);
            cpu.mem_mut().write_u32(HOST, 0xEF00_0001);
            Rig { cpu, seed: 0x9e37_79b9_7f4a_7c15, next_code: CODE, _serial: serial }
        }

        fn load(&mut self, code: &[u32], fallback: bool) -> u32 {
            let at = self.next_code;
            self.next_code += 0x400;
            for (i, w) in code.iter().enumerate() {
                self.cpu.mem_mut().write_u32(at + i as u32 * 4, *w);
            }
            if fallback {
                self.cpu.mem_mut().write_u32(at + (code.len() as u32 - 1) * 4, HOST);
            }
            at
        }

        fn call(&mut self, at: u32, args: [u32; 4]) -> Option<(u32, u32)> {
            for (i, a) in args.iter().enumerate() {
                self.cpu.set_reg(i, *a);
            }
            self.cpu.set_reg(13, 0x30_0000);
            self.cpu.set_reg(14, RET);
            self.cpu.set_pc_with_thumb(at);
            match self.cpu.run() {
                RunExit::Svc(0) => Some((self.cpu.reg(0), self.cpu.reg(1))),
                RunExit::Svc(1) => None,
                e => panic!("{e:?}"),
            }
        }

        fn next(&mut self) -> u64 {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            self.seed
        }

        fn int(&mut self) -> u64 {
            let r = self.next();
            let s = self.next() % 64;
            r >> s
        }

        fn double(&mut self) -> f64 {
            match self.next() % 8 {
                0 => (self.int() as i64) as f64,
                1 => f64::from_bits(self.next()),
                2 => (self.next() as i64 >> (self.next() % 64)) as f64 / 7.0,
                _ => f64::from_bits((self.next() & 0x800f_ffff_ffff_ffff) | ((self.next() % 120 + 960) << 52)),
            }
        }
    }

    fn lo_hi(v: u64) -> (u32, u32) {
        (v as u32, (v >> 32) as u32)
    }

    fn join(r: (u32, u32)) -> u64 {
        r.0 as u64 | (r.1 as u64) << 32
    }

    const EDGES: [u64; 12] = [0, 1, u64::MAX, 1 << 63, (1 << 63) - 1, (1 << 53) + 1, (1 << 53) - 1, (1 << 24) + 1, 0x0020_0000_0000_0801, 0x0020_0000_0000_0800, 0xffff_ffff, 0x1_0000_0000];

    #[test]
    fn int64_to_float() {
        let mut r = Rig::new();
        let d = r.load(&FLOATDIDF, false);
        let ud = r.load(&FLOATUNDIDF, false);
        let s = r.load(&FLOATDISF, false);
        let us = r.load(&FLOATUNDISF, false);
        for i in 0..200_000 {
            let v = match EDGES.get(i) {
                Some(&e) => e,
                None if i % 2 == 0 => r.int(),
                None => r.next(),
            };
            let (lo, hi) = lo_hi(v);
            assert_eq!(join(r.call(d, [lo, hi, 0, 0]).unwrap()), (v as i64 as f64).to_bits(), "floatdidf {v:#x}");
            assert_eq!(join(r.call(ud, [lo, hi, 0, 0]).unwrap()), (v as f64).to_bits(), "floatundidf {v:#x}");
            assert_eq!(r.call(s, [lo, hi, 0, 0]).unwrap().0, (v as i64 as f32).to_bits(), "floatdisf {v:#x}");
            assert_eq!(r.call(us, [lo, hi, 0, 0]).unwrap().0, (v as f32).to_bits(), "floatundisf {v:#x}");
        }
    }

    #[test]
    fn float_to_int64() {
        let mut r = Rig::new();
        let d = r.load(&FIXDFDI, true);
        let s = r.load(&FIXSFDI, true);
        let ud = r.load(&FIXUNSDFDI, true);
        let us = r.load(&FIXUNSSFDI, true);
        let specials = [0.0, -0.0, 0.5, -0.5, 2147483647.9, -2147483648.0, -2147483647.5, 4294967295.9, 4294967296.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1e300];
        for i in 0..200_000 {
            let x = if i < specials.len() { specials[i] } else { r.double() };
            let (lo, hi) = lo_hi(x.to_bits());
            match r.call(d, [lo, hi, 0, 0]) {
                Some(r) => assert_eq!(join(r), sat_i64(x) as u64, "fixdfdi {x}"),
                None => assert!(x.abs() >= 2147483648.0, "fixdfdi fallback {x}"),
            }
            match r.call(ud, [lo, hi, 0, 0]) {
                Some(r) => assert_eq!(join(r), if x <= 0.0 || x.is_nan() { 0 } else { x as u64 }, "fixunsdfdi {x}"),
                None => assert!(x >= 4294967296.0, "fixunsdfdi fallback {x}"),
            }
            let f = x as f32;
            match r.call(s, [f.to_bits(), 0, 0, 0]) {
                Some(r) => assert_eq!(join(r), sat_i64(f as f64) as u64, "fixsfdi {f}"),
                None => assert!(f.abs() >= 2147483648.0, "fixsfdi fallback {f}"),
            }
            match r.call(us, [f.to_bits(), 0, 0, 0]) {
                Some(r) => assert_eq!(join(r), if f <= 0.0 || f.is_nan() { 0 } else { f as u64 }, "fixunssfdi {f}"),
                None => assert!(f >= 4294967296.0, "fixunssfdi fallback {f}"),
            }
        }
    }

    #[test]
    fn scale() {
        assert_eq!(scalbn(1.0, -1074).to_bits(), 1);
        assert_eq!(scalbn(f64::from_bits(1), 1074), 1.0);
        assert_eq!(scalbn(1.5, -1075).to_bits(), 1);
        assert_eq!(scalbn(1.0, 1024), f64::INFINITY);
        assert_eq!(scalbn(0.75, 1024), f64::from_bits(0x7fe8_0000_0000_0000));
        assert_eq!(scalbnf(1.0, -149).to_bits(), 1);
        assert_eq!(scalbnf(f32::from_bits(1), 149), 1.0);
        assert_eq!(scalbnf(1.0, 128), f32::INFINITY);
        let mut r = Rig::new();
        let d = r.load(&LDEXP, true);
        let s = r.load(&LDEXPF, true);
        for i in 0..200_000 {
            let x = r.double();
            let n = (r.next() % 2400) as i32 - 1200;
            let n = if i % 3 == 0 { n / 8 } else { n };
            let (lo, hi) = lo_hi(x.to_bits());
            match r.call(d, [lo, hi, n as u32, 0]) {
                Some(r) => assert_eq!(join(r), scalbn(x, n).to_bits(), "ldexp {x} {n}"),
                None => assert!(!(-1022..=1023).contains(&n), "ldexp fallback {n}"),
            }
            let f = x as f32;
            let m = n / 8;
            match r.call(s, [f.to_bits(), m as u32, 0, 0]) {
                Some(r) => assert_eq!(r.0, scalbnf(f, m).to_bits(), "ldexpf {f} {m}"),
                None => assert!(!(-126..=127).contains(&m), "ldexpf fallback {m}"),
            }
        }
    }

    #[test]
    fn rand_sequence() {
        const CELL: u32 = 0x40_0000;
        let mut code = super::super::RAND.to_vec();
        code.extend([CELL, 1103515245]);
        let mut r = Rig::new();
        let code = r.load(&code, false);
        let mut s = 0u32;
        r.cpu.mem_mut().write_u32(CELL, s);
        for _ in 0..1000 {
            if s == 0 {
                s = 1;
            }
            s = s.wrapping_mul(1103515245).wrapping_add(12345);
            assert_eq!(r.call(code, [0, 0, 0, 0]).unwrap().0, s >> 1);
            assert_eq!(r.cpu.mem().read_u32(CELL), s);
        }
    }

    #[test]
    fn thread_specific() {
        use super::super::pthread::{GETSPECIFIC, SETSPECIFIC};
        const TSD: u32 = 0x40_0000;
        let mut r = Rig::new();
        let get = r.load(&GETSPECIFIC, true);
        let set = r.load(&SETSPECIFIC, true);
        assert_eq!(r.call(get, [300, 0, 0, 0]), None);
        assert_eq!(r.call(set, [300, 5, 0, 0]), None);
        r.cpu.set_thread_register(TSD);
        for k in [0u32, 1, 256, 300, 767] {
            assert_eq!(r.call(set, [k, k * 7 + 1, 0, 0]), Some((0, k * 7 + 1)));
            assert_eq!(r.cpu.mem().read_u32(TSD + k * 4), k * 7 + 1);
            assert_eq!(r.call(get, [k, 0, 0, 0]).map(|v| v.0), Some(k * 7 + 1));
        }
        assert_eq!(r.call(get, [768, 0, 0, 0]), None);
        assert_eq!(r.call(set, [768, 1, 0, 0]), None);
    }

    #[test]
    fn small_routines() {
        const BUF: u32 = 0x40_0000;
        let mut r = Rig::new();
        let len = r.load(&STRLEN, false);
        let abs = r.load(&FABS, false);
        let absf = r.load(&FABSF, false);
        let cmp = r.load(&STRCMP, false);
        for n in 0..300u32 {
            let a: Vec<u8> = (0..n % 40).map(|_| (r.next() % 3) as u8 + 0x7f).chain([0]).collect();
            let b: Vec<u8> = (0..(n / 3) % 40).map(|_| (r.next() % 3) as u8 + 0x7f).chain([0]).collect();
            r.cpu.mem_mut().write_bytes(BUF, &a);
            r.cpu.mem_mut().write_bytes(BUF + 0x100 + n % 4, &b);
            let got = r.call(cmp, [BUF, BUF + 0x100 + n % 4, 0, 0]).unwrap().0 as i32;
            let want = a.iter().zip(b.iter()).find(|(x, y)| x != y || **x == 0).map(|(x, y)| *x as i32 - *y as i32).unwrap_or(0);
            assert_eq!(got.signum(), want.signum(), "strcmp {a:?} {b:?}");
            assert_eq!(got, want);
        }
        for n in 0..300u32 {
            let s: Vec<u8> = (0..n).map(|_| (r.next() % 255) as u8 + 1).chain([0, 7]).collect();
            r.cpu.mem_mut().write_bytes(BUF + n % 4, &s);
            assert_eq!(r.call(len, [BUF + n % 4, 0, 0, 0]).unwrap().0, n);
        }
        for x in [0.0, -0.0, -1.5, 3.25, f64::NAN, -f64::NAN, f64::NEG_INFINITY, -1e-310] {
            let (lo, hi) = lo_hi(x.to_bits());
            assert_eq!(join(r.call(abs, [lo, hi, 0, 0]).unwrap()), x.abs().to_bits());
            let f = x as f32;
            assert_eq!(r.call(absf, [f.to_bits(), 0, 0, 0]).unwrap().0, f.abs().to_bits());
        }
    }

    #[test]
    fn tree_walk() {
        use crate::cxx::tree::{DECREMENT, INCREMENT};
        const NODES: u32 = 0x40_0000;
        let mut r = Rig::new();
        let inc = r.load(&INCREMENT, false);
        let dec = r.load(&DECREMENT, false);
        for round in 0..200u32 {
            let n = round % 40 + 1;
            let header = NODES;
            let node = |i: u32| NODES + 16 * (i + 1);
            let mut keys: Vec<u64> = (0..n).map(|_| r.next()).collect();
            keys.sort();
            keys.dedup();
            let n = keys.len() as u32;
            let mut order: Vec<u32> = (0..n).collect();
            for i in (1..order.len()).rev() {
                let j = (r.next() % (i as u64 + 1)) as usize;
                order.swap(i, j);
            }
            let mut mem = std::collections::HashMap::new();
            let mut root = 0u32;
            for &i in &order {
                let p = node(i);
                mem.insert(p, [(r.next() % 2) as u32, 0, 0, 0]);
                if root == 0 {
                    root = p;
                    continue;
                }
                let mut cur = root;
                loop {
                    let ci = (cur - NODES) / 16 - 1;
                    let slot = if keys[i as usize] < keys[ci as usize] { 2 } else { 3 };
                    let next = mem[&cur][slot];
                    if next == 0 {
                        mem.get_mut(&cur).unwrap()[slot] = p;
                        mem.get_mut(&p).unwrap()[1] = cur;
                        break;
                    }
                    cur = next;
                }
            }
            mem.get_mut(&root).unwrap()[0] = 1;
            mem.get_mut(&root).unwrap()[1] = header;
            mem.insert(header, [0, root, node(0), node(n - 1)]);
            for (p, f) in &mem {
                for (k, v) in f.iter().enumerate() {
                    r.cpu.mem_mut().write_u32(p + k as u32 * 4, *v);
                }
            }
            let mut x = node(0);
            for i in 1..=n {
                x = r.call(inc, [x, 0, 0, 0]).unwrap().0;
                assert_eq!(x, if i == n { header } else { node(i) });
            }
            for i in (0..n).rev() {
                x = r.call(dec, [x, 0, 0, 0]).unwrap().0;
                assert_eq!(x, node(i));
            }
        }
    }

    #[test]
    fn multiply64() {
        let mut r = Rig::new();
        let code = r.load(&MULDI3, false);
        for _ in 0..100_000 {
            let (a, b) = (r.int(), r.next());
            let (al, ah) = lo_hi(a);
            let (bl, bh) = lo_hi(b);
            assert_eq!(join(r.call(code, [al, ah, bl, bh]).unwrap()), a.wrapping_mul(b));
        }
    }

    #[test]
    fn copy_and_fill() {
        const BUF: u32 = 0x40_0000;
        let mut r = Rig::new();
        let c = r.load(&MEMCPY, true);
        let f = r.load(&MEMSET, true);
        for _ in 0..20_000 {
            let n = (r.next() % 700) as u32;
            let n = if r.next().is_multiple_of(2) { n % 40 } else { n };
            let src = BUF + 0x40 + (r.next() % 8) as u32;
            let dst = if r.next().is_multiple_of(3) { src + (r.next() % 48) as u32 - 16 } else { BUF + 0x1000 + (r.next() % 8) as u32 };
            let data: Vec<u8> = (0..0x1800).map(|_| r.next() as u8).collect();
            r.cpu.mem_mut().write_bytes(BUF, &data);
            match r.call(c, [dst, src, n, 0]) {
                Some((r0, _)) => {
                    assert_eq!(r0, dst);
                    let mut want = data.clone();
                    want.copy_within((src - BUF) as usize..(src - BUF + n) as usize, (dst - BUF) as usize);
                    assert_eq!(r.cpu.mem().bytes(BUF, 0x1800), &want[..], "memcpy {src:#x} {dst:#x} {n}");
                }
                None => assert!(dst.wrapping_sub(src) < n || (n >= 0x60 && (n >= 0x200 || (src | dst) & 3 != 0)), "memcpy fallback {n}"),
            }
            let v = r.next() as u32;
            r.cpu.mem_mut().write_bytes(BUF, &data);
            match r.call(f, [dst, v, n, 0]) {
                Some((r0, _)) => {
                    assert_eq!(r0, dst);
                    let mut want = data.clone();
                    want[(dst - BUF) as usize..(dst - BUF + n) as usize].fill(v as u8);
                    assert_eq!(r.cpu.mem().bytes(BUF, 0x1800), &want[..], "memset {dst:#x} {n}");
                }
                None => assert!(n >= 0x60 && (n >= 0x200 || dst & 3 != 0), "memset fallback {n}"),
            }
        }
    }

    #[test]
    fn llrint_uses_the_current_rounding_mode() {
        let mut b = crate::testbench::Bench::new();
        let words = |x: f64| [x.to_bits() as u32, (x.to_bits() >> 32) as u32];
        let call = |b: &mut crate::testbench::Bench, x: f64| {
            let (lo, hi) = b.call("_llrint", &words(x));
            ((hi as u64) << 32 | lo as u64) as i64
        };
        assert_eq!(call(&mut b, 2.5), 2);
        assert_eq!(call(&mut b, 3.5), 4);
        assert_eq!(call(&mut b, -2.5), -2);
        assert_eq!(call(&mut b, 1e12 + 0.75), 1_000_000_000_001);
        assert_eq!(call(&mut b, -5_000_000_000.4), -5_000_000_000);
        b.m.cpu.set_fpscr(0x0040_0000);
        assert_eq!(call(&mut b, 2.1), 3);
        assert_eq!(call(&mut b, -2.9), -2);
        b.m.cpu.set_fpscr(0x0080_0000);
        assert_eq!(call(&mut b, 2.9), 2);
        assert_eq!(call(&mut b, -2.1), -3);
        b.m.cpu.set_fpscr(0x00c0_0000);
        assert_eq!(call(&mut b, -2.9), -2);
        let (lo, hi) = b.call("_llrintf", &[7.5f32.to_bits()]);
        assert_eq!(((hi as u64) << 32 | lo as u64) as i64, 7);
        b.m.cpu.set_fpscr(0);
    }

    #[test]
    fn single_precision_and_special_functions() {
        use crate::testbench::Bench;
        let mut b = Bench::new();
        let f = |b: &mut Bench, name: &str, args: &[f32]| f32::from_bits(b.call_u32(name, &args.iter().map(|x| x.to_bits()).collect::<Vec<_>>()));
        let d = |b: &mut Bench, name: &str, args: &[u32]| f64::from_bits(join(b.call(name, args)));
        let w = |x: f64| [x.to_bits() as u32, (x.to_bits() >> 32) as u32];
        let close = |a: f64, e: f64| assert!((a - e).abs() <= 1e-6 * e.abs().max(1.0), "{a} != {e}");
        assert_eq!(f(&mut b, "_acoshf", &[1.0]), 0.0);
        close(f(&mut b, "_asinhf", &[1.0]) as f64, 0.881373587);
        close(f(&mut b, "_atanhf", &[0.5]) as f64, 0.549306144);
        assert_eq!(f(&mut b, "_cbrtf", &[-27.0]), -3.0);
        close(f(&mut b, "_erff", &[1.0]) as f64, 0.842700793);
        close(f(&mut b, "_erfcf", &[1.0]) as f64, 0.157299207);
        close(f(&mut b, "_expm1f", &[1e-10]) as f64 * 1e10, 1.0);
        close(f(&mut b, "_log1pf", &[1e-10]) as f64 * 1e10, 1.0);
        assert_eq!(f(&mut b, "_tgammaf", &[5.0]), 24.0);
        assert_eq!(f(&mut b, "_logbf", &[8.5]), 3.0);
        assert_eq!(f(&mut b, "_logbf", &[0.0]), f32::NEG_INFINITY);
        assert_eq!(f(&mut b, "_fdimf", &[5.0, 3.0]), 2.0);
        assert_eq!(f(&mut b, "_fdimf", &[3.0, 5.0]), 0.0);
        assert_eq!(f(&mut b, "_fmaf", &[2.0, 3.0, 4.0]), 10.0);
        assert_eq!(f(&mut b, "_nextafterf", &[1.0, 2.0]).to_bits(), 0x3f80_0001);
        assert_eq!(b.call_u32("_ilogb", &w(1024.0)) as i32, 10);
        assert_eq!(b.call_u32("_ilogb", &w(0.0)) as i32, i32::MIN);
        assert_eq!(b.call_u32("_ilogbf", &[0.5f32.to_bits()]) as i32, -1);
        assert_eq!(d(&mut b, "_fmodl", &[w(7.5), w(2.0)].concat()), 1.5);
        assert_eq!(d(&mut b, "_j0", &w(0.0)), 1.0);
        assert_eq!(d(&mut b, "_j1", &w(0.0)), 0.0);
        close(d(&mut b, "_jn", &[&[0u32][..], &w(1.0)].concat()), 0.765197686557966);
        close(d(&mut b, "_jn", &[&[2u32][..], &w(1.0)].concat()), 0.114903484931900);
        close(d(&mut b, "_y0", &w(1.0)), 0.088256964215677);
        close(d(&mut b, "_y1", &w(1.0)), -0.781212821300289);
        close(d(&mut b, "_yn", &[&[2u32][..], &w(1.0)].concat()), -1.650682606816255);
        let out = b.alloc(4);
        close(d(&mut b, "_lgamma_r", &[&w(-0.5)[..], &[out]].concat()), 1.265512123484645);
        assert_eq!(b.read_u32(out) as i32, -1);
        close(f32::from_bits(b.call_u32("_lgammaf_r", &[3.0f32.to_bits(), out])) as f64, std::f64::consts::LN_2);
        assert_eq!(b.read_u32(out) as i32, 1);
        assert_eq!(d(&mut b, "_remquo", &[&w(10.0)[..], &w(3.0), &[out]].concat()), 1.0);
        assert_eq!(b.read_u32(out) as i32, 3);
        assert_eq!(f32::from_bits(b.call_u32("_remquof", &[(-7.0f32).to_bits(), 2.0f32.to_bits(), out])), 1.0);
        assert_eq!(b.read_u32(out) as i32 & 7, -4 & 7);
        assert!((b.read_u32(out) as i32) < 0);
        let empty = b.cstr("");
        let tagged = b.cstr("0x5");
        assert_eq!(b.call_u32("_nanf", &[empty]), 0x7fc0_0000);
        assert_eq!(b.call_u32("_nanf", &[tagged]), 0x7fc0_0005);
        assert_eq!(f(&mut b, "_nearbyintf", &[2.5]), 2.0);
        assert_eq!(f(&mut b, "_nearbyintf", &[-3.5]), -4.0);
        b.m.cpu.set_fpscr(0x0040_0000);
        assert_eq!(f(&mut b, "_nearbyintf", &[2.1]), 3.0);
        b.m.cpu.set_fpscr(0);
        assert_eq!(b.call_u32("___signbitf", &[(-0.0f32).to_bits()]), 1);
        assert_eq!(b.call_u32("___signbitf", &[1.0f32.to_bits()]), 0);
    }
}
