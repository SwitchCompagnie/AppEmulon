use crate::objc::{self, alloc_object, autorelease, isa, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use super::util::description_with_locale;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum NumberData {
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f32),
    Double(f64),
}

impl NumberData {
    pub fn as_f64(&self) -> f64 {
        match *self {
            NumberData::Bool(b) => b as i32 as f64,
            NumberData::Int(i) => i as f64,
            NumberData::UInt(u) => u as f64,
            NumberData::Float(f) => f as f64,
            NumberData::Double(d) => d,
        }
    }

    pub fn as_i64(&self) -> i64 {
        match *self {
            NumberData::Bool(b) => b as i64,
            NumberData::Int(i) => i,
            NumberData::UInt(u) => u as i64,
            NumberData::Float(f) => f as i64,
            NumberData::Double(d) => d as i64,
        }
    }

    pub fn is_float(&self) -> bool {
        matches!(self, NumberData::Float(_) | NumberData::Double(_))
    }

    pub fn hash(&self) -> u32 {
        let d = self.as_f64();
        if d.fract() == 0.0 && d.abs() < 1e18 {
            (d as i64) as u32
        } else {
            let b = d.to_bits();
            (b ^ (b >> 32)) as u32
        }
    }

    pub fn equals(&self, o: &NumberData) -> bool {
        if self.is_float() || o.is_float() {
            self.as_f64() == o.as_f64()
        } else {
            self.as_i64() == o.as_i64()
        }
    }

    pub fn compare(&self, o: &NumberData) -> i32 {
        let (a, b) = (self.as_f64(), o.as_f64());
        if !self.is_float() && !o.is_float() {
            return self.as_i64().cmp(&o.as_i64()) as i32;
        }
        if a < b {
            -1
        } else if a > b {
            1
        } else {
            0
        }
    }

    pub fn describe(&self) -> String {
        match *self {
            NumberData::Bool(b) => (b as i32).to_string(),
            NumberData::Int(i) => i.to_string(),
            NumberData::UInt(u) => u.to_string(),
            NumberData::Float(f) => format_g(f as f64, 7),
            NumberData::Double(d) => format_g(d, 15),
        }
    }

    pub fn objc_type(&self) -> &'static [u8] {
        match self {
            NumberData::Bool(_) => b"c\0",
            NumberData::Int(_) => b"q\0",
            NumberData::UInt(_) => b"Q\0",
            NumberData::Float(_) => b"f\0",
            NumberData::Double(_) => b"d\0",
        }
    }
}

pub fn format_g(v: f64, digits: usize) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if !v.is_finite() {
        return if v.is_nan() { "nan".into() } else if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let exp = v.abs().log10().floor() as i32;
    let s = if exp < -4 || exp >= digits as i32 {
        let s = format!("{:.*e}", digits - 1, v);
        let (mant, e) = s.split_at(s.find('e').unwrap_or(s.len()));
        let mant = if mant.contains('.') {
            mant.trim_end_matches('0').trim_end_matches('.')
        } else {
            mant
        };
        let e = &e[1..];
        let (sign, d) = match e.strip_prefix('-') {
            Some(d) => ('-', d),
            None => ('+', e),
        };
        format!("{mant}e{sign}{:0>2}", d)
    } else {
        let s = format!("{:.*}", (digits as i32 - 1 - exp).max(0) as usize, v);
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    };
    s
}

pub fn number_of(m: &mut Machine, id: Id) -> Option<NumberData> {
    if id == NIL {
        return None;
    }
    if let Some(n) = m.objc.host::<NumberData>(id) {
        return Some(*n);
    }
    if objc::is_kind_of(m, id, "NSString") {
        let s = super::string::to_rust(m, id);
        let (v, _) = crate::libc::parse_float_prefix(s.as_bytes());
        return Some(NumberData::Double(v));
    }
    None
}

fn small_key(n: NumberData) -> Option<(bool, i64)> {
    match n {
        NumberData::Int(v) if (-1..=12).contains(&v) => Some((false, v)),
        NumberData::UInt(v) if v <= 12 => Some((true, v as i64)),
        _ => None,
    }
}

fn cached_small(m: &mut Machine, cls: Class, n: NumberData) -> Option<Id> {
    let key = small_key(n)?;
    let base = objc::class_named(m, "NSNumber");
    if cls != base {
        return None;
    }
    if let Some(o) = m.fw.foundation.small_numbers.get(&key).copied() {
        objc::raw_retain(m, o);
        return Some(o);
    }
    let o = alloc_object(m, base);
    m.objc.set_host(o, n);
    objc::raw_retain(m, o);
    m.fw.foundation.small_numbers.insert(key, o);
    Some(o)
}

pub fn new_number(m: &mut Machine, n: NumberData) -> Id {
    let cls = objc::class_named(m, "NSNumber");
    if let Some(o) = cached_small(m, cls, n) {
        return o;
    }
    let o = alloc_object(m, cls);
    m.objc.set_host(o, n);
    o
}

pub fn new_number_autoreleased(m: &mut Machine, n: NumberData) -> Id {
    let o = new_number(m, n);
    autorelease(m, o)
}

fn make(m: &mut Machine, recv: Id, n: NumberData) -> Id {
    let cls = if m.objc.is_class(recv) { recv } else { isa(m, recv) };
    if let Some(o) = cached_small(m, cls, n) {
        return autorelease(m, o);
    }
    let o = alloc_object(m, cls);
    m.objc.set_host(o, n);
    autorelease(m, o)
}

macro_rules! ctor {
    ($name:ident, $t:ty, $wrap:expr) => {
        fn $name(m: &mut Machine) {
            let (cls, _sel, v): (Class, Sel, $t) = m.args();
            let f: fn($t) -> NumberData = $wrap;
            let r = make(m, cls, f(v));
            m.ret_u32(r);
        }
    };
}

macro_rules! initer {
    ($name:ident, $t:ty, $wrap:expr) => {
        fn $name(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, $t) = m.args();
            let f: fn($t) -> NumberData = $wrap;
            let cls = isa(m, this);
            if let Some(o) = cached_small(m, cls, f(v)) {
                objc::release(m, this);
                m.ret_u32(o);
                return;
            }
            m.objc.set_host(this, f(v));
            m.ret_u32(this);
        }
    };
}

ctor!(number_with_bool, bool, NumberData::Bool);
ctor!(number_with_char, i8, |v| NumberData::Int(v as i64));
ctor!(number_with_uchar, u8, |v| NumberData::UInt(v as u64));
ctor!(number_with_short, i16, |v| NumberData::Int(v as i64));
ctor!(number_with_ushort, u16, |v| NumberData::UInt(v as u64));
ctor!(number_with_int, i32, |v| NumberData::Int(v as i64));
ctor!(number_with_uint, u32, |v| NumberData::UInt(v as u64));
ctor!(number_with_long_long, i64, NumberData::Int);
ctor!(number_with_ulong_long, u64, NumberData::UInt);
ctor!(number_with_float, f32, NumberData::Float);
ctor!(number_with_double, f64, NumberData::Double);
initer!(init_with_bool, bool, NumberData::Bool);
initer!(init_with_int, i32, |v| NumberData::Int(v as i64));
initer!(init_with_uint, u32, |v| NumberData::UInt(v as u64));
initer!(init_with_long_long, i64, NumberData::Int);
initer!(init_with_ulong_long, u64, NumberData::UInt);
initer!(init_with_float, f32, NumberData::Float);
initer!(init_with_double, f64, NumberData::Double);

fn get(m: &mut Machine) -> NumberData {
    let (this, _sel): (Id, Sel) = m.args();
    match m.objc.host::<NumberData>(this) {
        Some(n) => *n,
        None => m.crash("NSNumber accessor on an object without a value"),
    }
}

fn bool_value(m: &mut Machine) {
    let n = get(m);
    m.ret_bool(n.as_f64() != 0.0);
}

fn char_value(m: &mut Machine) {
    let n = get(m);
    m.ret_i32(n.as_i64() as i8 as i32);
}

fn short_value(m: &mut Machine) {
    let n = get(m);
    m.ret_i32(n.as_i64() as i16 as i32);
}

fn int_value(m: &mut Machine) {
    let n = get(m);
    m.ret_i32(n.as_i64() as i32);
}

fn uint_value(m: &mut Machine) {
    let n = get(m);
    m.ret_u32(n.as_i64() as u32);
}

fn long_long_value(m: &mut Machine) {
    let n = get(m);
    m.ret_u64(n.as_i64() as u64);
}

fn float_value(m: &mut Machine) {
    let n = get(m);
    m.ret_f32(n.as_f64() as f32);
}

fn double_value(m: &mut Machine) {
    let n = get(m);
    m.ret_f64(n.as_f64());
}

fn string_value(m: &mut Machine) {
    let n = get(m);
    let r = super::string::new_autoreleased(m, &n.describe());
    m.ret_u32(r);
}

fn objc_type(m: &mut Machine) {
    let n = get(m);
    let key = std::str::from_utf8(n.objc_type()).unwrap_or("q\0").trim_end_matches('\0').to_string();
    let p = m.alloc_static_cstr(&key);
    m.ret_u32(p);
}

fn compare(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = number_of(m, this).unwrap_or(NumberData::Int(0));
    let b = match number_of(m, other) {
        Some(b) => b,
        None => objc::raise_exception(m, "NSInvalidArgumentException", "-[NSNumber compare:]: nil argument"),
    };
    m.ret_i32(a.compare(&b));
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = number_of(m, this);
    let b = if other != NIL && m.objc.host::<NumberData>(other).is_some() {
        number_of(m, other)
    } else {
        None
    };
    let r = matches!((a, b), (Some(x), Some(y)) if x.equals(&y));
    m.ret_bool(r);
}

fn hash(m: &mut Machine) {
    let n = get(m);
    m.ret_u32(n.hash());
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn decimal_with_string(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Id) = m.args();
    let text = super::string::to_rust(m, s);
    let (v, n) = crate::libc::parse_float_prefix(text.as_bytes());
    let val = if n == 0 { f64::NAN } else { v };
    let r = make(m, cls, NumberData::Double(val));
    m.ret_u32(r);
}

fn decimal_with_mantissa(m: &mut Machine) {
    let (cls, _sel, mant, exp, neg): (Class, Sel, u64, i16, bool) = m.args();
    let v = mant as f64 * 10f64.powi(exp as i32) * if neg { -1.0 } else { 1.0 };
    let r = make(m, cls, NumberData::Double(v));
    m.ret_u32(r);
}

fn init_decimal_with_mantissa(m: &mut Machine) {
    let (this, _sel, mant, exp, neg): (Id, Sel, u64, i16, bool) = m.args();
    let v = mant as f64 * 10f64.powi(exp as i32) * if neg { -1.0 } else { 1.0 };
    let cls = isa(m, this);
    objc::free_object(m, this);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, NumberData::Double(v));
    m.ret_u32(o);
}

fn decimal_zero(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = make(m, cls, NumberData::Double(0.0));
    m.ret_u32(r);
}

fn decimal_one(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = make(m, cls, NumberData::Double(1.0));
    m.ret_u32(r);
}

fn decimal_binop(m: &mut Machine, f: fn(f64, f64) -> f64) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = number_of(m, this).map(|n| n.as_f64()).unwrap_or(0.0);
    let b = number_of(m, other).map(|n| n.as_f64()).unwrap_or(0.0);
    let r = make(m, this, NumberData::Double(f(a, b)));
    m.ret_u32(r);
}

fn decimal_add(m: &mut Machine) {
    decimal_binop(m, |a, b| a + b)
}

fn decimal_sub(m: &mut Machine) {
    decimal_binop(m, |a, b| a - b)
}

fn decimal_mul(m: &mut Machine) {
    decimal_binop(m, |a, b| a * b)
}

fn decimal_div(m: &mut Machine) {
    let (_, _, other): (Id, Sel, Id) = m.args();
    if number_of(m, other).map(|n| n.as_f64()) == Some(0.0) {
        objc::raise_exception(m, "NSDecimalNumberDivideByZeroException", "NSDecimalNumber divide by zero exception");
    }
    decimal_binop(m, |a, b| a / b)
}

const NUMBER_INSTANCE: &[(&str, crate::HostFn)] = &[
    ("initWithCoder:", super::coder::number_init_with_coder),
    ("initWithBool:", init_with_bool),
    ("initWithInt:", init_with_int),
    ("initWithInteger:", init_with_int),
    ("initWithUnsignedInt:", init_with_uint),
    ("initWithUnsignedInteger:", init_with_uint),
    ("initWithLongLong:", init_with_long_long),
    ("initWithUnsignedLongLong:", init_with_ulong_long),
    ("initWithFloat:", init_with_float),
    ("initWithDouble:", init_with_double),
    ("boolValue", bool_value),
    ("charValue", char_value),
    ("unsignedCharValue", char_value),
    ("shortValue", short_value),
    ("unsignedShortValue", short_value),
    ("intValue", int_value),
    ("integerValue", int_value),
    ("longValue", int_value),
    ("unsignedIntValue", uint_value),
    ("unsignedIntegerValue", uint_value),
    ("unsignedLongValue", uint_value),
    ("longLongValue", long_long_value),
    ("unsignedLongLongValue", long_long_value),
    ("floatValue", float_value),
    ("doubleValue", double_value),
    ("stringValue", string_value),
    ("description", string_value),
    ("objCType", objc_type),
    ("compare:", compare),
    ("isEqual:", is_equal),
    ("isEqualToNumber:", is_equal),
    ("hash", hash),
    ("copyWithZone:", copy_with_zone),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSValue",
        superclass: Some("NSObject"),
        class_methods: super::value::VALUE_CLASS_METHODS,
        instance_methods: super::value::VALUE_INSTANCE_METHODS,
    },
    ClassTemplate {
        name: "NSNumber",
        superclass: Some("NSValue"),
        class_methods: &[
            ("numberWithBool:", number_with_bool),
            ("numberWithChar:", number_with_char),
            ("numberWithUnsignedChar:", number_with_uchar),
            ("numberWithShort:", number_with_short),
            ("numberWithUnsignedShort:", number_with_ushort),
            ("numberWithInt:", number_with_int),
            ("numberWithInteger:", number_with_int),
            ("numberWithLong:", number_with_int),
            ("numberWithUnsignedInt:", number_with_uint),
            ("numberWithUnsignedInteger:", number_with_uint),
            ("numberWithUnsignedLong:", number_with_uint),
            ("numberWithLongLong:", number_with_long_long),
            ("numberWithUnsignedLongLong:", number_with_ulong_long),
            ("numberWithFloat:", number_with_float),
            ("numberWithDouble:", number_with_double),
        ],
        instance_methods: NUMBER_INSTANCE,
    },
    ClassTemplate {
        name: "NSDecimalNumber",
        superclass: Some("NSNumber"),
        class_methods: &[
            ("decimalNumberWithString:", decimal_with_string),
            ("decimalNumberWithMantissa:exponent:isNegative:", decimal_with_mantissa),
            ("zero", decimal_zero),
            ("one", decimal_one),
        ],
        instance_methods: &[
            ("initWithMantissa:exponent:isNegative:", init_decimal_with_mantissa),
            ("decimalNumberByAdding:", decimal_add),
            ("decimalNumberBySubtracting:", decimal_sub),
            ("decimalNumberByMultiplyingBy:", decimal_mul),
            ("decimalNumberByDividingBy:", decimal_div),
        ],
    },
];

fn decimal_with_string_locale(m: &mut Machine) {
    let (cls, _sel, s, _locale): (Class, Sel, Id, Id) = m.args();
    let r = msg(m, cls, "decimalNumberWithString:", &[s]);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "NSNumber", class_methods: &[], instance_methods: &[("descriptionWithLocale:", description_with_locale)] },
    CategoryTemplate { class: "NSDecimalNumber", class_methods: &[("decimalNumberWithString:locale:", decimal_with_string_locale)], instance_methods: &[] },
    CategoryTemplate { class: "NSNumber", class_methods: &[], instance_methods: &[("initWithLong:", number_init_long)] },
    CategoryTemplate { class: "NSDecimalNumber", class_methods: &[("notANumber", not_a_number)], instance_methods: &[] },
];

fn number_init_long(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    let r = msg(m, this, "initWithInt:", &[v as u32]);
    m.ret_u32(r);
}

fn not_a_number(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = objc::alloc_object(m, cls);
    m.objc.set_host(o, super::number::NumberData::Double(f64::NAN));
    let r = autorelease(m, o);
    m.ret_u32(r);
}
