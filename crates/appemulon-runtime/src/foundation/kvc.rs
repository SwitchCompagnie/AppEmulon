use super::number::{new_number_autoreleased, number_of, NumberData};
use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, msg, CategoryTemplate, Id, Sel, NIL};
use crate::Machine;

fn key_str(m: &mut Machine, s: &str) -> Id {
    new_autoreleased(m, s)
}

fn is_collection(m: &Machine, o: Id) -> bool {
    objc::is_kind_of(m, o, "NSArray") || objc::is_kind_of(m, o, "NSSet")
}

fn items(m: &mut Machine, o: Id) -> Vec<Id> {
    if objc::is_kind_of(m, o, "NSSet") {
        let a = msg(m, o, "allObjects", &[]);
        super::array::items_of(m, a)
    } else {
        super::array::items_of(m, o)
    }
}

fn collection_value(m: &mut Machine, o: Id, key: &str) -> Id {
    let list = items(m, o);
    let k = key_str(m, key);
    let mut out = Vec::new();
    for it in list {
        let v = msg(m, it, "valueForKey:", &[k]);
        let v = if v == NIL { super::string::with_class(m, "NSNull", "null", &[]) } else { v };
        out.push(v);
    }
    if objc::is_kind_of(m, o, "NSSet") {
        let s = super::set::new_set(m, &out);
        objc::autorelease(m, s)
    } else {
        super::array::new_array_autoreleased(m, &out)
    }
}

fn operator(m: &mut Machine, target: Id, op: &str, rest: &str) -> Id {
    let list = items(m, target);
    let values: Vec<Id> = if rest.is_empty() {
        list.clone()
    } else {
        list.iter().map(|it| value_for_path(m, *it, rest)).collect()
    };
    let nums: Vec<f64> = values.iter().filter(|v| **v != NIL).filter_map(|v| number_of(m, *v).map(|n| n.as_f64()).or_else(|| Some(to_rust(m, *v).trim().parse::<f64>().unwrap_or(0.0)))).collect();
    match op {
        "count" => new_number_autoreleased(m, NumberData::Int(list.len() as i64)),
        "sum" => new_number_autoreleased(m, NumberData::Double(nums.iter().sum())),
        "avg" => {
            if nums.is_empty() {
                new_number_autoreleased(m, NumberData::Int(0))
            } else {
                new_number_autoreleased(m, NumberData::Double(nums.iter().sum::<f64>() / nums.len() as f64))
            }
        }
        "max" | "min" => {
            let mut best: Option<Id> = None;
            for v in values.into_iter().filter(|v| *v != NIL) {
                best = match best {
                    None => Some(v),
                    Some(b) => {
                        let c = msg(m, v, "compare:", &[b]) as i32;
                        if (op == "max" && c > 0) || (op == "min" && c < 0) {
                            Some(v)
                        } else {
                            Some(b)
                        }
                    }
                };
            }
            best.unwrap_or(NIL)
        }
        "unionOfObjects" => super::array::new_array_autoreleased(m, &values),
        "distinctUnionOfObjects" => {
            let mut out: Vec<Id> = Vec::new();
            for v in values {
                if !out.iter().any(|o| super::util::obj_equal(m, *o, v)) {
                    out.push(v);
                }
            }
            super::array::new_array_autoreleased(m, &out)
        }
        other => objc::raise_exception(m, "NSUnknownKeyException", &format!("[<collection> valueForKeyPath:]: this class does not implement the {other} operation.")),
    }
}

pub fn value_for_path(m: &mut Machine, target: Id, path: &str) -> Id {
    if target == NIL {
        return NIL;
    }
    if let Some(op) = path.strip_prefix('@') {
        let (name, rest) = op.split_once('.').unwrap_or((op, ""));
        if is_collection(m, target) {
            return operator(m, target, name, rest);
        }
    }
    let (first, rest) = path.split_once('.').unwrap_or((path, ""));
    let v = if is_collection(m, target) && !first.starts_with('@') {
        collection_value(m, target, first)
    } else {
        let k = key_str(m, first);
        msg(m, target, "valueForKey:", &[k])
    };
    if rest.is_empty() {
        v
    } else {
        value_for_path(m, v, rest)
    }
}

fn value_for_key_path(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let r = value_for_path(m, this, &p);
    m.ret_u32(r);
}

fn set_value_for_key_path(m: &mut Machine) {
    let (this, _sel, value, path): (Id, Sel, Id, Id) = m.args();
    let p = to_rust(m, path);
    match p.rsplit_once('.') {
        Some((head, last)) => {
            let owner = value_for_path(m, this, head);
            let k = key_str(m, last);
            msg(m, owner, "setValue:forKey:", &[value, k]);
        }
        None => {
            msg(m, this, "setValue:forKey:", &[value, path]);
        }
    }
}

fn dictionary_with_values(m: &mut Machine) {
    let (this, _sel, keys): (Id, Sel, Id) = m.args();
    let ks = super::array::items_of(m, keys);
    let mut pairs = Vec::new();
    for k in ks {
        let v = msg(m, this, "valueForKey:", &[k]);
        let v = if v == NIL { super::string::with_class(m, "NSNull", "null", &[]) } else { v };
        pairs.push((k, v));
    }
    let d = super::dictionary::new_dict(m, &pairs);
    let r = objc::autorelease(m, d);
    m.ret_u32(r);
}

fn set_values_with_dictionary(m: &mut Machine) {
    let (this, _sel, dict): (Id, Sel, Id) = m.args();
    let null = super::string::with_class(m, "NSNull", "null", &[]);
    for (k, v) in super::dictionary::entries(m, dict) {
        let v = if v == null { NIL } else { v };
        msg(m, this, "setValue:forKey:", &[v, k]);
    }
}

fn array_value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = if let Some(op) = k.strip_prefix('@') {
        super::kvo::value_for_key_default(m, this, op)
    } else {
        collection_value(m, this, &k)
    };
    m.ret_u32(r);
}

fn array_set_value_for_key(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    for it in items(m, this) {
        msg(m, it, "setValue:forKey:", &[value, key]);
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSObject",
        class_methods: &[],
        instance_methods: &[
            ("valueForKeyPath:", value_for_key_path),
            ("setValue:forKeyPath:", set_value_for_key_path),
            ("dictionaryWithValuesForKeys:", dictionary_with_values),
            ("setValuesForKeysWithDictionary:", set_values_with_dictionary),
        ],
    },
    CategoryTemplate { class: "NSArray", class_methods: &[], instance_methods: &[("valueForKey:", array_value_for_key), ("setValue:forKey:", array_set_value_for_key)] },
    CategoryTemplate { class: "NSSet", class_methods: &[], instance_methods: &[("valueForKey:", array_value_for_key), ("setValue:forKey:", array_set_value_for_key)] },
];
