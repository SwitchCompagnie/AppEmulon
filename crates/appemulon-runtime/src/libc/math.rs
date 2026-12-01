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

fn lround(m: &mut Machine) {
    let (x,): (f64,) = m.args();
    m.ret_i32(x.round() as i32);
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

fn ldexp(m: &mut Machine) {
    let (x, e): (f64, i32) = m.args();
    m.ret_f64(x * 2f64.powi(e));
}

fn ldexpf(m: &mut Machine) {
    let (x, e): (f32, i32) = m.args();
    m.ret_f32(x * 2f32.powi(e));
}

const UDIVSI3: [u32; 2] = [0xE730F110, 0xE12FFF1E];
const DIVSI3: [u32; 2] = [0xE710F110, 0xE12FFF1E];
const UMODSI3: [u32; 3] = [0xE732F110, 0xE0600192, 0xE12FFF1E];
const MODSI3: [u32; 3] = [0xE712F110, 0xE0600192, 0xE12FFF1E];

const MEMCPY: [u32; 9] = [0xE3520060, 0x259FF014, 0xE1A0C000, 0xE2522001, 0x54D13001, 0x54CC3001, 0x5AFFFFFB, 0xE12FFF1E, 0];
const MEMMOVE: [u32; 18] = [
    0xE3520060, 0x259FF038, 0xE1500001, 0x9A000006, 0xE0811002, 0xE080C002, 0xE2522001, 0x55713001, 0x556C3001, 0x5AFFFFFB, 0xE12FFF1E, 0xE1A0C000, 0xE2522001, 0x54D13001, 0x54CC3001, 0x5AFFFFFB, 0xE12FFF1E, 0,
];
const MEMSET: [u32; 8] = [0xE3520060, 0x259FF010, 0xE1A0C000, 0xE2522001, 0x54CC1001, 0x5AFFFFFC, 0xE12FFF1E, 0];
const MEMCMP: [u32; 12] = [0xE3520060, 0x259FF020, 0xE1A0C000, 0xE2522001, 0x43A00000, 0x412FFF1E, 0xE4DC3001, 0xE4D10001, 0xE0530000, 0x0AFFFFF8, 0xE12FFF1E, 0];

pub const GUEST_CODE: &[(&str, &[u32], bool)] = &[
    ("___divsi3", &DIVSI3, false),
    ("___modsi3", &MODSI3, false),
    ("___udivsi3", &UDIVSI3, false),
    ("___umodsi3", &UMODSI3, false),
    ("_memcpy", &MEMCPY, true),
    ("_memmove", &MEMMOVE, true),
    ("_memset", &MEMSET, true),
    ("_memcmp", &MEMCMP, true),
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
    ("_hypot", hypot),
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
    ("_fmodf", fmodf),
    ("_remainderf", remainderf),
    ("_remainder", remainder),
    ("_hypotf", hypotf),
    ("_fminf", fminf),
    ("_fmaxf", fmaxf),
    ("_lround", lround),
    ("_lroundf", lroundf),
    ("_modf", modf),
    ("_frexp", frexp),
    ("_frexpf", frexpf),
    ("_ldexp", ldexp),
    ("_ldexpf", ldexpf),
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
];
