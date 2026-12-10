use super::number::{new_number_autoreleased, number_of, NumberData};
use super::predicate::{array_reader, expr_str, parse_expression, parse_format, va_reader, Expr};
use super::string::{new_autoreleased, to_rust};
use crate::abi::VaList;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;

const TYPE_CONSTANT: u32 = 0;
const TYPE_EVALUATED_OBJECT: u32 = 1;
const TYPE_VARIABLE: u32 = 2;
const TYPE_KEY_PATH: u32 = 3;
const TYPE_FUNCTION: u32 = 4;
const TYPE_AGGREGATE: u32 = 14;

const FUNCTIONS: &[(&str, usize)] = &[
    ("sum:", 1),
    ("count:", 1),
    ("min:", 1),
    ("max:", 1),
    ("average:", 1),
    ("median:", 1),
    ("mode:", 1),
    ("stddev:", 1),
    ("add:to:", 2),
    ("from:subtract:", 2),
    ("multiply:by:", 2),
    ("divide:by:", 2),
    ("modulus:by:", 2),
    ("sqrt:", 1),
    ("log:", 1),
    ("ln:", 1),
    ("raise:toPower:", 2),
    ("exp:", 1),
    ("ceiling:", 1),
    ("floor:", 1),
    ("abs:", 1),
    ("trunc:", 1),
    ("random", 0),
    ("random:", 1),
    ("now", 0),
    ("uppercase:", 1),
    ("lowercase:", 1),
    ("bitwiseAnd:with:", 2),
    ("bitwiseOr:with:", 2),
    ("bitwiseXor:with:", 2),
    ("leftshift:by:", 2),
    ("rightshift:by:", 2),
    ("onesComplement:", 1),
    ("noindex:", 1),
    ("distanceToLocation:fromLocation:", 2),
    ("objectFrom:withIndex:", 2),
    ("castObject:toType:", 2),
];

pub fn resolve_function(name: &str, argc: usize) -> Option<String> {
    if let Some((n, _)) = FUNCTIONS.iter().find(|(n, c)| *n == name && *c == argc) {
        return Some(n.to_string());
    }
    if name.contains(':') {
        return None;
    }
    FUNCTIONS.iter().find(|(n, c)| *c == argc && n.split(':').next().is_some_and(|k| k.eq_ignore_ascii_case(name))).map(|(n, _)| n.to_string())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ExpressionData {
    expr: Expr,
    retained: Vec<Id>,
}

fn constants(e: &Expr, out: &mut Vec<Id>) {
    match e {
        Expr::Const(o) if *o != NIL => out.push(*o),
        Expr::Aggregate(items) | Expr::Func(_, items) => items.iter().for_each(|x| constants(x, out)),
        Expr::Invoke(target, _, args) => {
            constants(target, out);
            args.iter().for_each(|x| constants(x, out));
        }
        _ => {}
    }
}

fn wrap(m: &mut Machine, cls: Class, expr: Expr) -> Id {
    let mut retained = Vec::new();
    constants(&expr, &mut retained);
    super::util::retain_all(m, &retained);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ExpressionData { expr, retained });
    autorelease(m, o)
}

fn base_class(m: &mut Machine) -> Class {
    objc::class_named(m, "NSExpression")
}

fn expr_of(m: &mut Machine, e: Id) -> Expr {
    match m.objc.host::<ExpressionData>(e) {
        Some(d) => d.expr.clone(),
        None => m.crash(&format!("{e:#x} is not an initialised NSExpression")),
    }
}

fn number(m: &mut Machine, v: f64) -> Id {
    let n = if v.is_finite() && v.fract() == 0.0 && v.abs() < 9.0e15 { NumberData::Int(v as i64) } else { NumberData::Double(v) };
    new_number_autoreleased(m, n)
}

fn invalid(m: &mut Machine, function: &str, what: &str) -> ! {
    objc::raise_exception(m, "NSInvalidArgumentException", &format!("Invalid argument to function {function}: {what}"))
}

fn numeric(m: &mut Machine, function: &str, o: Id) -> f64 {
    if o != NIL && (objc::is_kind_of(m, o, "NSNumber") || objc::is_kind_of(m, o, "NSString")) {
        if let Some(n) = number_of(m, o) {
            return n.as_f64();
        }
    }
    let d = if o == NIL { "nil".to_string() } else { super::util::describe(m, o) };
    invalid(m, function, &format!("{d} is not a number"))
}

fn integer(m: &mut Machine, function: &str, o: Id) -> i64 {
    if o != NIL && objc::is_kind_of(m, o, "NSNumber") {
        if let Some(n) = number_of(m, o) {
            return n.as_i64();
        }
    }
    numeric(m, function, o) as i64
}

fn collection(m: &mut Machine, function: &str, o: Id) -> Vec<Id> {
    if o != NIL && objc::is_kind_of(m, o, "NSArray") {
        return super::array::items_of(m, o);
    }
    if o != NIL && objc::is_kind_of(m, o, "NSSet") {
        return super::set::items_of(m, o);
    }
    if o != NIL && objc::is_kind_of(m, o, "NSOrderedSet") {
        let a = msg(m, o, "array", &[]);
        return super::array::items_of(m, a);
    }
    let d = if o == NIL { "nil".to_string() } else { super::util::describe(m, o) };
    invalid(m, function, &format!("{d} is not a collection"))
}

fn numbers(m: &mut Machine, function: &str, o: Id) -> Vec<(Id, f64)> {
    let items = collection(m, function, o);
    let null = objc::msg_class(m, "NSNull", "null", &[]);
    items.into_iter().filter(|x| *x != null).map(|x| (x, numeric(m, function, x))).collect()
}

fn random_unit(m: &mut Machine) -> f64 {
    let hi = crate::libc::stdlib::arc4_next(m) as u64;
    let lo = crate::libc::stdlib::arc4_next(m) as u64;
    (((hi << 32) | lo) >> 11) as f64 / (1u64 << 53) as f64
}

fn string_arg(m: &mut Machine, function: &str, o: Id) -> String {
    if o != NIL && objc::is_kind_of(m, o, "NSString") {
        return to_rust(m, o);
    }
    let d = if o == NIL { "nil".to_string() } else { super::util::describe(m, o) };
    invalid(m, function, &format!("{d} is not a string"))
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

fn modes(v: &[f64]) -> Vec<f64> {
    let mut counts: Vec<(f64, usize)> = Vec::new();
    for x in v {
        match counts.iter_mut().find(|(y, _)| y == x) {
            Some(c) => c.1 += 1,
            None => counts.push((*x, 1)),
        }
    }
    let best = counts.iter().map(|c| c.1).max().unwrap_or(0);
    counts.into_iter().filter(|c| c.1 == best).map(|c| c.0).collect()
}

fn std_dev(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    Some((v.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / v.len() as f64).sqrt())
}

fn index_into(m: &mut Machine, collection_obj: Id, index: &Expr, obj: Id, ctx: Id) -> Id {
    if collection_obj == NIL {
        return NIL;
    }
    if let Expr::Symbol(s) = index {
        let items = collection(m, "objectFrom:withIndex:", collection_obj);
        return match s.as_str() {
            "FIRST" => items.first().copied().unwrap_or(NIL),
            "LAST" => items.last().copied().unwrap_or(NIL),
            _ => number(m, items.len() as f64),
        };
    }
    let i = value_of(m, index, obj, ctx);
    if objc::is_kind_of(m, collection_obj, "NSDictionary") {
        return msg(m, collection_obj, "objectForKey:", &[i]);
    }
    let items = collection(m, "objectFrom:withIndex:", collection_obj);
    let n = integer(m, "objectFrom:withIndex:", i);
    if n < 0 || n as usize >= items.len() {
        objc::raise_exception(m, "NSRangeException", &format!("Index ({n}) beyond bounds ({})", items.len()));
    }
    items[n as usize]
}

fn cast(m: &mut Machine, o: Id, ty: Id) -> Id {
    let ty = string_arg(m, "castObject:toType:", ty);
    if o == NIL {
        return NIL;
    }
    match ty.as_str() {
        "NSString" => {
            if objc::is_kind_of(m, o, "NSString") {
                o
            } else {
                msg(m, o, "description", &[])
            }
        }
        "NSNumber" => {
            if objc::is_kind_of(m, o, "NSNumber") {
                o
            } else if objc::is_kind_of(m, o, "NSDate") {
                let t = super::date::interval_of(m, o);
                number(m, t)
            } else {
                let v = numeric(m, "castObject:toType:", o);
                number(m, v)
            }
        }
        "NSDate" => {
            if objc::is_kind_of(m, o, "NSDate") {
                o
            } else {
                let t = numeric(m, "castObject:toType:", o);
                let d = super::date::new_date(m, t);
                autorelease(m, d)
            }
        }
        other => {
            let cls = super::class_for_name(m, other);
            if cls != 0 && objc::is_kind_of(m, o, other) {
                o
            } else {
                invalid(m, "castObject:toType:", &format!("cannot cast to {other}"))
            }
        }
    }
}

fn call_function(m: &mut Machine, name: &str, a: &[Id]) -> Id {
    let arg = |i: usize| a.get(i).copied().unwrap_or(NIL);
    let unary = |m: &mut Machine, f: fn(f64) -> f64| {
        let x = numeric(m, name, arg(0));
        number(m, f(x))
    };
    let binary = |m: &mut Machine, f: fn(f64, f64) -> f64| {
        let x = numeric(m, name, arg(0));
        let y = numeric(m, name, arg(1));
        number(m, f(x, y))
    };
    let bits = |m: &mut Machine, f: fn(i64, i64) -> i64| {
        let x = integer(m, name, arg(0));
        let y = integer(m, name, arg(1));
        new_number_autoreleased(m, NumberData::Int(f(x, y)))
    };
    match name {
        "sum:" => {
            let v = numbers(m, name, arg(0));
            number(m, v.iter().map(|x| x.1).sum())
        }
        "count:" => {
            let v = collection(m, name, arg(0));
            number(m, v.len() as f64)
        }
        "min:" | "max:" => {
            let v = numbers(m, name, arg(0));
            let pick = if name == "min:" { v.iter().min_by(|x, y| x.1.total_cmp(&y.1)) } else { v.iter().max_by(|x, y| x.1.total_cmp(&y.1)) };
            pick.map(|x| x.0).unwrap_or(NIL)
        }
        "average:" => {
            let v = numbers(m, name, arg(0));
            if v.is_empty() {
                NIL
            } else {
                number(m, v.iter().map(|x| x.1).sum::<f64>() / v.len() as f64)
            }
        }
        "median:" => {
            let v: Vec<f64> = numbers(m, name, arg(0)).into_iter().map(|x| x.1).collect();
            match median(v) {
                Some(x) => number(m, x),
                None => NIL,
            }
        }
        "mode:" => {
            let v: Vec<f64> = numbers(m, name, arg(0)).into_iter().map(|x| x.1).collect();
            let items: Vec<Id> = modes(&v).into_iter().map(|x| number(m, x)).collect();
            super::array::new_array_autoreleased(m, &items)
        }
        "stddev:" => {
            let v: Vec<f64> = numbers(m, name, arg(0)).into_iter().map(|x| x.1).collect();
            match std_dev(&v) {
                Some(x) => number(m, x),
                None => NIL,
            }
        }
        "add:to:" => binary(m, |x, y| x + y),
        "from:subtract:" => binary(m, |x, y| x - y),
        "multiply:by:" => binary(m, |x, y| x * y),
        "divide:by:" => binary(m, |x, y| x / y),
        "modulus:by:" => binary(m, |x, y| x % y),
        "raise:toPower:" => binary(m, f64::powf),
        "sqrt:" => unary(m, f64::sqrt),
        "log:" => unary(m, f64::log10),
        "ln:" => unary(m, f64::ln),
        "exp:" => unary(m, f64::exp),
        "ceiling:" => unary(m, f64::ceil),
        "floor:" => unary(m, f64::floor),
        "abs:" => unary(m, f64::abs),
        "trunc:" => unary(m, f64::trunc),
        "random" => {
            let x = random_unit(m);
            new_number_autoreleased(m, NumberData::Double(x))
        }
        "random:" => {
            let v = collection(m, name, arg(0));
            if v.is_empty() {
                NIL
            } else {
                let i = crate::libc::stdlib::arc4_next(m) as usize % v.len();
                v[i]
            }
        }
        "now" => {
            let d = super::date::new_date(m, super::date::now_reference());
            autorelease(m, d)
        }
        "uppercase:" | "lowercase:" => {
            let s = string_arg(m, name, arg(0));
            let out = if name == "uppercase:" { s.to_uppercase() } else { s.to_lowercase() };
            new_autoreleased(m, &out)
        }
        "bitwiseAnd:with:" => bits(m, |x, y| x & y),
        "bitwiseOr:with:" => bits(m, |x, y| x | y),
        "bitwiseXor:with:" => bits(m, |x, y| x ^ y),
        "leftshift:by:" => bits(m, |x, y| x.wrapping_shl(y as u32)),
        "rightshift:by:" => bits(m, |x, y| x.wrapping_shr(y as u32)),
        "onesComplement:" => {
            let x = integer(m, name, arg(0));
            new_number_autoreleased(m, NumberData::Int(!x))
        }
        "noindex:" => arg(0),
        "distanceToLocation:fromLocation:" => {
            if arg(0) == NIL || arg(1) == NIL {
                invalid(m, name, "nil location");
            }
            let s = objc::sel(m, "distanceFromLocation:");
            let (lo, hi) = objc::msg_send(m, arg(0), s, &[arg(1)]);
            new_number_autoreleased(m, NumberData::Double(f64::from_bits((hi as u64) << 32 | lo as u64)))
        }
        "castObject:toType:" => cast(m, arg(0), arg(1)),
        other => objc::raise_exception(m, "NSInvalidArgumentException", &format!("Unsupported function: {other}")),
    }
}

fn boxed(m: &mut Machine, o: Id) -> Id {
    if o == NIL {
        objc::msg_class(m, "NSNull", "null", &[])
    } else {
        o
    }
}

pub fn value_of(m: &mut Machine, e: &Expr, obj: Id, ctx: Id) -> Id {
    match e {
        Expr::SelfObj => obj,
        Expr::KeyPath(k) => {
            if obj == NIL {
                return NIL;
            }
            let key = new_autoreleased(m, k);
            msg(m, obj, "valueForKeyPath:", &[key])
        }
        Expr::Const(o) => *o,
        Expr::Str(s) => new_autoreleased(m, s),
        Expr::Num(n) => number(m, *n),
        Expr::Bool(b) => new_number_autoreleased(m, NumberData::Bool(*b)),
        Expr::Nil => NIL,
        Expr::Symbol(s) => new_autoreleased(m, s),
        Expr::Aggregate(items) => {
            let mut vals = Vec::with_capacity(items.len());
            for x in items {
                let v = value_of(m, x, obj, ctx);
                vals.push(boxed(m, v));
            }
            super::array::new_array_autoreleased(m, &vals)
        }
        Expr::Var(v) => {
            let found = if ctx != NIL && objc::is_kind_of(m, ctx, "NSDictionary") {
                let key = new_autoreleased(m, v);
                super::dictionary::contains_key(m, ctx, key).then(|| msg(m, ctx, "objectForKey:", &[key]))
            } else {
                None
            };
            match found {
                Some(o) => o,
                None => objc::raise_exception(m, "NSInvalidArgumentException", &format!("Can't get value for '{v}' in bindings {{\n}}.")),
            }
        }
        Expr::Func(name, args) if name == "objectFrom:withIndex:" && args.len() == 2 => {
            let c = value_of(m, &args[0], obj, ctx);
            index_into(m, c, &args[1], obj, ctx)
        }
        Expr::Func(name, args) => {
            let vals: Vec<Id> = args.iter().map(|x| value_of(m, x, obj, ctx)).collect();
            call_function(m, name, &vals)
        }
        Expr::Invoke(target, selector, args) => {
            let t = value_of(m, target, obj, ctx);
            let vals: Vec<Id> = args.iter().map(|x| value_of(m, x, obj, ctx)).collect();
            if t == NIL {
                return NIL;
            }
            let s = objc::sel(m, selector);
            objc::msg_send(m, t, s, &vals).0
        }
    }
}

fn with_format(m: &mut Machine) {
    let (cls, _sel, fmt, va): (Class, Sel, Id, VaList) = m.args();
    let r = from_va_list(m, cls, fmt, va);
    m.ret_u32(r);
}

fn with_format_arguments(m: &mut Machine) {
    let (cls, _sel, fmt, ap): (Class, Sel, Id, u32) = m.args();
    let r = from_va_list(m, cls, fmt, VaList::from_pointer(ap));
    m.ret_u32(r);
}

fn from_va_list(m: &mut Machine, cls: Class, fmt: Id, va: VaList) -> Id {
    let f = to_rust(m, fmt);
    finish(m, cls, &f, va_reader(va))
}

fn with_format_array(m: &mut Machine) {
    let (cls, _sel, fmt, arr): (Class, Sel, Id, Id) = m.args();
    let f = to_rust(m, fmt);
    let items = if arr == NIL { Vec::new() } else { super::array::items_of(m, arr) };
    let r = finish(m, cls, &f, array_reader(items));
    m.ret_u32(r);
}

fn finish(m: &mut Machine, cls: Class, format: &str, next: impl FnMut(&mut Machine, char) -> Option<(u32, f64)>) -> Id {
    let (expr, retained) = parse_format(m, format, next, parse_expression);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ExpressionData { expr, retained });
    autorelease(m, o)
}

fn for_constant(m: &mut Machine) {
    let (cls, _sel, v): (Class, Sel, Id) = m.args();
    let r = wrap(m, cls, if v == NIL { Expr::Nil } else { Expr::Const(v) });
    m.ret_u32(r);
}

fn for_evaluated_object(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = wrap(m, cls, Expr::SelfObj);
    m.ret_u32(r);
}

fn for_key_path(m: &mut Machine) {
    let (cls, _sel, k): (Class, Sel, Id) = m.args();
    if k == NIL || !objc::is_kind_of(m, k, "NSString") {
        objc::raise_exception(m, "NSInvalidArgumentException", "Key path must be a string");
    }
    let k = to_rust(m, k);
    let r = wrap(m, cls, Expr::KeyPath(k));
    m.ret_u32(r);
}

fn for_variable(m: &mut Machine) {
    let (cls, _sel, v): (Class, Sel, Id) = m.args();
    if v == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "Variable name must not be nil");
    }
    let v = to_rust(m, v);
    let r = wrap(m, cls, Expr::Var(v));
    m.ret_u32(r);
}

fn exprs_of_array(m: &mut Machine, arr: Id) -> Vec<Expr> {
    let items = if arr == NIL { Vec::new() } else { super::array::items_of(m, arr) };
    let base = base_class(m);
    items
        .into_iter()
        .map(|x| {
            let cls = objc::isa(m, x);
            if !m.objc.is_subclass(cls, base) {
                objc::raise_exception(m, "NSInvalidArgumentException", "Arguments must be NSExpression objects");
            }
            expr_of(m, x)
        })
        .collect()
}

fn for_aggregate(m: &mut Machine) {
    let (cls, _sel, arr): (Class, Sel, Id) = m.args();
    let items = exprs_of_array(m, arr);
    let r = wrap(m, cls, Expr::Aggregate(items));
    m.ret_u32(r);
}

fn for_function(m: &mut Machine) {
    let (cls, _sel, name, arr): (Class, Sel, Id, Id) = m.args();
    let n = if name == NIL { String::new() } else { to_rust(m, name) };
    let args = exprs_of_array(m, arr);
    let Some(resolved) = FUNCTIONS.iter().find(|(f, c)| *f == n && *c == args.len()).map(|(f, _)| f.to_string()) else {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("Unsupported function name or argument count: {n}"));
    };
    let r = wrap(m, cls, Expr::Func(resolved, args));
    m.ret_u32(r);
}

fn for_function_selector(m: &mut Machine) {
    let (cls, _sel, target, name, arr): (Class, Sel, Id, Id, Id) = m.args();
    let target = expr_of(m, target);
    let n = if name == NIL { String::new() } else { to_rust(m, name) };
    let args = exprs_of_array(m, arr);
    let r = wrap(m, cls, Expr::Invoke(Box::new(target), n, args));
    m.ret_u32(r);
}

fn expression_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = match expr_of(m, this) {
        Expr::SelfObj => TYPE_EVALUATED_OBJECT,
        Expr::Var(_) => TYPE_VARIABLE,
        Expr::KeyPath(_) => TYPE_KEY_PATH,
        Expr::Func(..) | Expr::Invoke(..) => TYPE_FUNCTION,
        Expr::Aggregate(_) => TYPE_AGGREGATE,
        Expr::Const(_) | Expr::Str(_) | Expr::Num(_) | Expr::Bool(_) | Expr::Nil | Expr::Symbol(_) => TYPE_CONSTANT,
    };
    m.ret_u32(t);
}

fn wrong_type(m: &mut Machine, this: Id, what: &str) -> ! {
    let name = m.objc.class_name(objc::isa(m, this)).to_string();
    objc::raise_exception(m, "NSInternalInconsistencyException", &format!("{what} is not valid for this expression ({name})"))
}

fn constant_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let e = expr_of(m, this);
    let r = match e {
        Expr::Const(_) | Expr::Str(_) | Expr::Num(_) | Expr::Bool(_) | Expr::Nil | Expr::Symbol(_) => value_of(m, &e, NIL, NIL),
        _ => wrong_type(m, this, "constantValue"),
    };
    m.ret_u32(r);
}

fn key_path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match expr_of(m, this) {
        Expr::KeyPath(k) => new_autoreleased(m, &k),
        _ => wrong_type(m, this, "keyPath"),
    };
    m.ret_u32(r);
}

fn variable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match expr_of(m, this) {
        Expr::Var(v) => new_autoreleased(m, &v),
        _ => wrong_type(m, this, "variable"),
    };
    m.ret_u32(r);
}

fn function(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match expr_of(m, this) {
        Expr::Func(name, _) | Expr::Invoke(_, name, _) => new_autoreleased(m, &name),
        _ => wrong_type(m, this, "function"),
    };
    m.ret_u32(r);
}

fn wrap_all(m: &mut Machine, items: Vec<Expr>) -> Id {
    let cls = base_class(m);
    let objs: Vec<Id> = items.into_iter().map(|x| wrap(m, cls, x)).collect();
    super::array::new_array_autoreleased(m, &objs)
}

fn arguments(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match expr_of(m, this) {
        Expr::Func(_, args) | Expr::Invoke(_, _, args) => wrap_all(m, args),
        _ => wrong_type(m, this, "arguments"),
    };
    m.ret_u32(r);
}

fn operand(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match expr_of(m, this) {
        Expr::Invoke(target, _, _) => {
            let cls = base_class(m);
            wrap(m, cls, *target)
        }
        Expr::Func(..) => {
            let cls = base_class(m);
            let o = objc::msg_class(m, "NSNull", "null", &[]);
            wrap(m, cls, Expr::Const(o))
        }
        _ => wrong_type(m, this, "operand"),
    };
    m.ret_u32(r);
}

fn collection_accessor(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match expr_of(m, this) {
        Expr::Aggregate(items) => wrap_all(m, items),
        _ => wrong_type(m, this, "collection"),
    };
    m.ret_u32(r);
}

fn value_with_object(m: &mut Machine) {
    let (this, _sel, obj, ctx): (Id, Sel, Id, Id) = m.args();
    let e = expr_of(m, this);
    let r = value_of(m, &e, obj, ctx);
    m.ret_u32(r);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let e = expr_of(m, this);
    let s = expr_str(m, &e);
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn allow_evaluation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    expr_of(m, this);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(r) = m.objc.host::<ExpressionData>(this).map(|d| d.retained.clone()) {
        super::util::release_all(m, &r);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSExpression",
    superclass: Some("NSObject"),
    class_methods: &[
        ("expressionWithFormat:", with_format),
        ("expressionWithFormat:arguments:", with_format_arguments),
        ("expressionWithFormat:argumentArray:", with_format_array),
        ("expressionForConstantValue:", for_constant),
        ("expressionForEvaluatedObject", for_evaluated_object),
        ("expressionForKeyPath:", for_key_path),
        ("expressionForVariable:", for_variable),
        ("expressionForAggregate:", for_aggregate),
        ("expressionForFunction:arguments:", for_function),
        ("expressionForFunction:selectorName:arguments:", for_function_selector),
    ],
    instance_methods: &[
        ("expressionType", expression_type),
        ("constantValue", constant_value),
        ("keyPath", key_path),
        ("variable", variable),
        ("function", function),
        ("arguments", arguments),
        ("operand", operand),
        ("collection", collection_accessor),
        ("expressionValueWithObject:context:", value_with_object),
        ("allowEvaluation", allow_evaluation),
        ("description", description),
        ("predicateFormat", description),
        ("copyWithZone:", copy_with_zone),
        ("dealloc", dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use crate::foundation::number::number_of;
    use crate::testbench::Bench;

    fn number(b: &mut Bench, v: i32) -> u32 {
        b.class_msg("NSNumber", "numberWithInt:", &[v as u32])
    }

    fn value(b: &mut Bench, e: u32) -> f64 {
        let r = b.msg(e, "expressionValueWithObject:context:", &[0, 0]);
        number_of(&mut b.m, r).map(|n| n.as_f64()).expect("a number")
    }

    fn format(b: &mut Bench, f: &str) -> u32 {
        let f = b.string(f);
        let empty = b.class_msg("NSArray", "array", &[]);
        b.class_msg("NSExpression", "expressionWithFormat:argumentArray:", &[f, empty])
    }

    #[test]
    fn arithmetic_follows_precedence_and_prints_back() {
        let mut b = Bench::new();
        let e = format(&mut b, "4 + 5 - 2**3");
        assert_eq!(value(&mut b, e), 1.0);
        let e = format(&mut b, "(1 + 2) * 3 - -4 / 2");
        assert_eq!(value(&mut b, e), 11.0);
        let e = format(&mut b, "2 ** 3 ** 2");
        assert_eq!(value(&mut b, e), 512.0);
        let d = b.msg(e, "description", &[]);
        assert_eq!(b.to_string(d).as_deref(), Some("2 ** (3 ** 2)"));
        assert_eq!(b.msg(e, "expressionType", &[]), 4);
        let f = b.msg(e, "function", &[]);
        assert_eq!(b.to_string(f).as_deref(), Some("raise:toPower:"));
        let args = b.msg(e, "arguments", &[]);
        assert_eq!(b.msg(args, "count", &[]), 2);
    }

    #[test]
    fn functions_aggregate_their_collection() {
        let mut b = Bench::new();
        let items: Vec<u32> = [1, 2, 3, 4, 4, 5, 9, 11].iter().map(|v| number(&mut b, *v)).collect();
        let arr = b.class_msg("NSMutableArray", "array", &[]);
        for i in &items {
            b.msg(arr, "addObject:", &[*i]);
        }
        let c = b.class_msg("NSExpression", "expressionForConstantValue:", &[arr]);
        let args = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(args, "addObject:", &[c]);
        for (f, want) in [("sum:", 39.0), ("count:", 8.0), ("average:", 4.875), ("median:", 4.0), ("max:", 11.0), ("min:", 1.0)] {
            let name = b.string(f);
            let e = b.class_msg("NSExpression", "expressionForFunction:arguments:", &[name, args]);
            assert_eq!(value(&mut b, e), want, "{f}");
        }
        let name = b.string("stddev:");
        let e = b.class_msg("NSExpression", "expressionForFunction:arguments:", &[name, args]);
        assert!((value(&mut b, e) - 3.2186).abs() < 1e-3);
        let name = b.string("mode:");
        let e = b.class_msg("NSExpression", "expressionForFunction:arguments:", &[name, args]);
        let r = b.msg(e, "expressionValueWithObject:context:", &[0, 0]);
        assert_eq!(b.msg(r, "count", &[]), 1);
        let first = b.msg(r, "objectAtIndex:", &[0]);
        assert_eq!(number_of(&mut b.m, first).map(|n| n.as_f64()), Some(4.0));
        let f = b.string("max:(%@)");
        let fargs = b.class_msg("NSArray", "arrayWithObject:", &[arr]);
        let e = b.class_msg("NSExpression", "expressionWithFormat:argumentArray:", &[f, fargs]);
        assert_eq!(value(&mut b, e), 11.0);
        let e = format(&mut b, "modulus:by:(10, 3)");
        assert_eq!(value(&mut b, e), 1.0);
        let e = format(&mut b, "{1, 2, 3}[LAST]");
        assert_eq!(value(&mut b, e), 3.0);
        let e = format(&mut b, "{1, 2, 3}[SIZE]");
        assert_eq!(value(&mut b, e), 3.0);
    }

    #[test]
    fn key_paths_variables_and_predicates_share_the_evaluator() {
        let mut b = Bench::new();
        let person = b.class_msg("NSMutableDictionary", "dictionary", &[]);
        let age = number(&mut b, 41);
        let k = b.string("age");
        b.msg(person, "setObject:forKey:", &[age, k]);
        let e = b.class_msg("NSExpression", "expressionForKeyPath:", &[k]);
        assert_eq!(b.msg(e, "expressionType", &[]), 3);
        let r = b.msg(e, "expressionValueWithObject:context:", &[person, 0]);
        assert_eq!(r, age);
        let e = format(&mut b, "age * 2 + $BONUS");
        let ctx = b.class_msg("NSMutableDictionary", "dictionary", &[]);
        let bonus = number(&mut b, 3);
        let k = b.string("BONUS");
        b.msg(ctx, "setObject:forKey:", &[bonus, k]);
        let r = b.msg(e, "expressionValueWithObject:context:", &[person, ctx]);
        assert_eq!(number_of(&mut b.m, r).map(|n| n.as_f64()), Some(85.0));
        let f = b.string("age + 1 > 41 AND uppercase:('a') == 'A'");
        let empty = b.class_msg("NSArray", "array", &[]);
        let p = b.class_msg("NSPredicate", "predicateWithFormat:argumentArray:", &[f, empty]);
        assert_eq!(b.msg(p, "evaluateWithObject:", &[person]) & 0xff, 1);
        let c = b.class_msg("NSExpression", "expressionForConstantValue:", &[age]);
        assert_eq!(b.msg(c, "constantValue", &[]), age);
        assert_eq!(b.msg(c, "expressionType", &[]), 0);
    }
}
