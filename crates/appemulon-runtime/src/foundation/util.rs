use super::number::NumberData;
use super::string::{hash_str, StringData};
use crate::objc::{self, isa, msg, Id, NIL};
use crate::Machine;

pub fn obj_hash(m: &mut Machine, a: Id) -> u32 {
    if a == NIL {
        return 0;
    }
    if let Some(s) = m.objc.host::<StringData>(a) {
        return hash_str(&s.s);
    }
    if let Some(n) = m.objc.host::<NumberData>(a) {
        return n.hash();
    }
    if isa(m, a) == super::string::constant_string_class(m) {
        let s = super::string::to_rust(m, a);
        return hash_str(&s);
    }
    msg(m, a, "hash", &[])
}

pub fn obj_equal(m: &mut Machine, a: Id, b: Id) -> bool {
    if a == b {
        return true;
    }
    if a == NIL || b == NIL {
        return false;
    }
    let a_str = m.objc.host::<StringData>(a).map(|s| s.s.clone());
    let b_str = m.objc.host::<StringData>(b).map(|s| s.s.clone());
    if let (Some(x), Some(y)) = (&a_str, &b_str) {
        return x == y;
    }
    let cs = super::string::constant_string_class(m);
    let a_is_str = a_str.is_some() || isa(m, a) == cs;
    let b_is_str = b_str.is_some() || isa(m, b) == cs;
    if a_is_str && b_is_str {
        let x = super::string::to_rust(m, a);
        let y = super::string::to_rust(m, b);
        return x == y;
    }
    if let (Some(x), Some(y)) = (
        m.objc.host::<NumberData>(a).copied(),
        m.objc.host::<NumberData>(b).copied(),
    ) {
        return x.equals(&y);
    }
    msg(m, a, "isEqual:", &[b]) & 0xff != 0
}

pub fn describe(m: &mut Machine, a: Id) -> String {
    if a == NIL {
        return "(null)".into();
    }
    let d = msg(m, a, "description", &[]);
    super::string::to_rust(m, d)
}

pub fn retain_all(m: &mut Machine, items: &[Id]) {
    for &i in items {
        objc::retain(m, i);
    }
}

pub fn release_all(m: &mut Machine, items: &[Id]) {
    for &i in items {
        objc::release(m, i);
    }
}

pub fn quote_if_needed(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}
