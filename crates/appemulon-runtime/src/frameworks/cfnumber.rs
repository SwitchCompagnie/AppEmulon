use crate::foundation::number::NumberData;
use crate::foundation::string::new_string;
use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::foundation::number::new_number;
use crate::foundation::number::number_of;

pub fn store_number(m: &mut Machine, v: NumberData, ty: i32, out: GuestPtr) -> bool {
    let f = v.as_f64();
    let i = match v {
        NumberData::Int(i) => i,
        NumberData::UInt(u) => u as i64,
        NumberData::Bool(b) => b as i64,
        _ => f as i64,
    };
    let exact_int = matches!(v, NumberData::Int(_) | NumberData::UInt(_) | NumberData::Bool(_)) || f.fract() == 0.0;
    let mem = m.mem_mut();
    match ty {
        1 | 7 => {
            mem.write_u8(out, i as u8);
            exact_int && i == i as i8 as i64
        }
        2 | 8 => {
            mem.write_u16(out, i as u16);
            exact_int && i == i as i16 as i64
        }
        3 | 9 | 10 | 14 | 15 => {
            mem.write_u32(out, i as u32);
            exact_int && i == i as i32 as i64
        }
        4 | 11 => {
            mem.write_u64(out, i as u64);
            exact_int
        }
        5 | 12 | 16 => {
            mem.write_f32(out, f as f32);
            (f as f32) as f64 == f
        }
        6 | 13 => {
            mem.write_f64(out, f);
            true
        }
        _ => false,
    }
}

fn number_get_value(m: &mut Machine) {
    let (n, ty, out): (Id, i32, GuestPtr) = m.args();
    let Some(v) = crate::foundation::number::number_of(m, n) else {
        m.ret_bool(false);
        return;
    };
    let ok = store_number(m, v, ty, out);
    m.ret_bool(ok);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFNumberGetValue", number_get_value),
    ("_CFNumberGetType", number_get_type),
    ("_CFNumberIsFloatType", number_is_float_type),
    ("_CFBooleanGetValue", boolean_get_value),
    ("_CFNumberCreate", number_create),
    ("_CFNumberFormatterCreate", number_formatter_create),
    ("_CFNumberFormatterCreateStringWithValue", number_formatter_create_string_with_value),
    ("_CFNumberFormatterCopyProperty", number_formatter_copy_property),
    ("_CFNumberFormatterSetProperty", number_formatter_set_property),
    ("_CFNumberFormatterGetValueFromString", number_formatter_value),
    ("_CFNumberCompare", number_compare),
];

fn number_get_type(m: &mut Machine) {
    let (n,): (Id,) = m.args();
    let r = match crate::foundation::number::number_of(m, n) {
        Some(NumberData::Bool(_)) => 7,
        Some(NumberData::Int(v)) if v >= i32::MIN as i64 && v <= i32::MAX as i64 => 3,
        Some(NumberData::Int(_)) => 4,
        Some(NumberData::UInt(_)) => 4,
        Some(NumberData::Float(_)) => 5,
        Some(NumberData::Double(_)) => 6,
        None => 3,
    };
    m.ret_i32(r);
}

fn number_is_float_type(m: &mut Machine) {
    let (n,): (Id,) = m.args();
    let r = matches!(crate::foundation::number::number_of(m, n), Some(NumberData::Float(_) | NumberData::Double(_)));
    m.ret_bool(r);
}

pub fn cell(m: &mut Machine, name: &'static str, value: Id) -> GuestPtr {
    if let Some(p) = m.fw.cf3.cells.get(name) {
        return *p;
    }
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, value);
    m.fw.cf3.cells.insert(name, p);
    p
}

pub fn bool_obj(m: &mut Machine, v: bool) -> Id {
    let key = if v { "kCFBooleanTrueObj" } else { "kCFBooleanFalseObj" };
    if let Some(p) = m.fw.cf3.cells.get(key) {
        return m.mem().read_u32(*p);
    }
    let o = new_number(m, NumberData::Bool(v));
    m.objc.refcounts.remove(&o);
    cell(m, key, o);
    o
}

fn k_true(m: &mut Machine) -> GuestPtr {
    let o = bool_obj(m, true);
    cell(m, "kCFBooleanTrue", o)
}

fn k_false(m: &mut Machine) -> GuestPtr {
    let o = bool_obj(m, false);
    cell(m, "kCFBooleanFalse", o)
}

fn number_const(m: &mut Machine, name: &'static str, v: f64) -> GuestPtr {
    if let Some(p) = m.fw.cf3.cells.get(name) {
        return *p;
    }
    let o = new_number(m, NumberData::Double(v));
    m.objc.refcounts.remove(&o);
    cell(m, name, o)
}

fn k_nan(m: &mut Machine) -> GuestPtr {
    number_const(m, "kCFNumberNaN", f64::NAN)
}

fn k_pos_inf(m: &mut Machine) -> GuestPtr {
    number_const(m, "kCFNumberPositiveInfinity", f64::INFINITY)
}

fn k_neg_inf(m: &mut Machine) -> GuestPtr {
    number_const(m, "kCFNumberNegativeInfinity", f64::NEG_INFINITY)
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFBooleanTrue", k_true),
    ("_kCFBooleanFalse", k_false),
    ("_kCFNumberNaN", k_nan),
    ("_kCFNumberPositiveInfinity", k_pos_inf),
    ("_kCFNumberNegativeInfinity", k_neg_inf),
];

fn boolean_get_value(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let v = match number_of(m, b) {
        Some(n) => n.as_f64() != 0.0,
        None => m.crash(&format!("CFBooleanGetValue on non-boolean {b:#x}")),
    };
    m.ret_bool(v);
}

fn read_number(m: &mut Machine, ty: u32, p: GuestPtr) -> NumberData {
    let mem = m.mem();
    match ty {
        1 | 7 => NumberData::Int(mem.read_u8(p) as i8 as i64),
        2 | 8 => NumberData::Int(mem.read_u16(p) as i16 as i64),
        3 | 9 | 10 | 14 | 15 => NumberData::Int(mem.read_i32(p) as i64),
        4 | 11 => NumberData::Int(mem.read_u64(p) as i64),
        5 | 12 | 16 => NumberData::Float(mem.read_f32(p)),
        6 | 13 => NumberData::Double(mem.read_f64(p)),
        _ => m.crash(&format!("CFNumberCreate with invalid CFNumberType {ty}")),
    }
}

fn number_create(m: &mut Machine) {
    let (_alloc, ty, p): (GuestPtr, u32, GuestPtr) = m.args();
    let v = read_number(m, ty, p);
    let r = new_number(m, v);
    m.ret_u32(r);
}

fn number_formatter_create_string_with_value(m: &mut Machine) {
    let (_alloc, f, ty, p): (GuestPtr, Id, u32, GuestPtr) = m.args();
    use crate::foundation::number::NumberData;
    let n = match ty {
        1 | 7 => NumberData::Int(m.mem().read_u8(p) as i8 as i64),
        2 | 8 => NumberData::Int(m.mem().read_u16(p) as i16 as i64),
        3 | 9 | 10 | 14 | 15 => NumberData::Int(m.mem().read_i32(p) as i64),
        4 | 11 => NumberData::Int(m.mem().read_u64(p) as i64),
        5 | 12 | 16 => NumberData::Float(m.mem().read_f32(p)),
        6 | 13 => NumberData::Double(m.mem().read_f64(p)),
        t => m.crash(&format!("CFNumberFormatterCreateStringWithValue with number type {t} does not exist")),
    };
    let num = crate::foundation::number::new_number(m, n);
    let s = msg(m, f, "stringFromNumber:", &[num]);
    objc::release(m, num);
    let r = if s == NIL { NIL } else { objc::retain(m, s) };
    m.ret_u32(r);
}

fn number_formatter_copy_property(m: &mut Machine) {
    let (f, key): (Id, Id) = m.args();
    let k = crate::foundation::string::to_rust(m, key);
    match crate::foundation::locale::cf_property(m, f, &k) {
        Ok(v) => m.ret_u32(v),
        Err(e) => m.crash(&e),
    }
}

fn number_formatter_set_property(m: &mut Machine) {
    let (f, key, value): (Id, Id, Id) = m.args();
    let k = crate::foundation::string::to_rust(m, key);
    if let Err(e) = crate::foundation::locale::cf_set_property(m, f, &k, value) {
        m.crash(&e);
    }
}

fn number_formatter_create(m: &mut Machine) {
    let (_alloc, locale, style): (GuestPtr, Id, u32) = m.args();
    let cls = objc::class_named(m, "NSNumberFormatter");
    let f = msg(m, cls, "alloc", &[]);
    let f = msg(m, f, "init", &[]);
    msg(m, f, "setNumberStyle:", &[style]);
    if locale != NIL {
        msg(m, f, "setLocale:", &[locale]);
    }
    m.ret_u32(f);
}

fn number_formatter_value(m: &mut Machine) {
    let (f, s, rangep, ty, out): (Id, Id, GuestPtr, u32, GuestPtr) = m.args();
    let text = to_rust(m, s);
    let units: Vec<u16> = text.encode_utf16().collect();
    let (loc, len) = if rangep != 0 { (m.mem().read_u32(rangep) as usize, m.mem().read_u32(rangep + 4) as usize) } else { (0, units.len()) };
    let end = (loc + len).min(units.len());
    let sub = String::from_utf16_lossy(&units[loc.min(end)..end]);
    let subs = new_string(m, &sub);
    let n = msg(m, f, "numberFromString:", &[subs]);
    objc::release(m, subs);
    let Some(v) = (if n == NIL { None } else { number_of(m, n) }) else {
        m.ret_bool(false);
        return;
    };
    let ok = super::cfnumber::store_number(m, v, ty as i32, out);
    if ok && rangep != 0 {
        m.mem_mut().write_u32(rangep + 4, (end - loc) as u32);
    }
    m.ret_bool(ok);
}

fn number_compare(m: &mut Machine) {
    let (a, b, _ctx): (Id, Id, GuestPtr) = m.args();
    let r = msg(m, a, "compare:", &[b]);
    m.ret_u32(r);
}

#[cfg(test)]
mod formatter_property_tests {
    use crate::testbench::Bench;

    #[test]
    fn set_and_copy_fraction_digits_then_format() {
        let mut b = Bench::new();
        let f = b.call_u32("_CFNumberFormatterCreate", &[0, 0, 1]);
        let key = b.string("kCFNumberFormatterMaxFractionDigitsKey");
        let two = b.alloc(4);
        b.write(two, &2i32.to_le_bytes());
        let n = b.call_u32("_CFNumberCreate", &[0, 3, two]);
        b.call("_CFNumberFormatterSetProperty", &[f, key, n]);
        let got = b.call_u32("_CFNumberFormatterCopyProperty", &[f, key]);
        let out = b.alloc(4);
        b.call_u32("_CFNumberGetValue", &[got, 3, out]);
        assert_eq!(b.read_u32(out), 2);
        let v = b.alloc(8);
        b.write(v, &std::f64::consts::PI.to_le_bytes());
        let s = b.call_u32("_CFNumberFormatterCreateStringWithValue", &[0, f, 6, v]);
        assert_eq!(crate::foundation::string::to_rust(&mut b.m, s), "3.14");
    }
}
