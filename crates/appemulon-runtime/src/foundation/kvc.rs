use super::number::{new_number_autoreleased, number_of, NumberData};
use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, msg, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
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

#[derive(serde::Serialize, serde::Deserialize)]
struct ArrayProxy {
    owner: Id,
    key: String,
    mutations: u32,
}

enum Store {
    Fast,
    Setter,
    Ivar(u32),
    Undefined,
}

fn upper_first(key: &str) -> String {
    let mut c = key.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn responds(m: &mut Machine, o: Id, sel: &str) -> bool {
    objc::responds_to(m, o, sel)
}

fn proxy_of(m: &mut Machine, this: Id) -> (Id, String) {
    match m.objc.host::<ArrayProxy>(this) {
        Some(p) => (p.owner, p.key.clone()),
        None => m.crash("NSKeyValueMutableArray without a container"),
    }
}

fn store(m: &mut Machine, owner: Id, key: &str) -> Store {
    let k = upper_first(key);
    let insert = responds(m, owner, &format!("insertObject:in{k}AtIndex:")) || responds(m, owner, &format!("insert{k}:atIndexes:"));
    let remove = responds(m, owner, &format!("removeObjectFrom{k}AtIndex:")) || responds(m, owner, &format!("remove{k}AtIndexes:"));
    if insert && remove {
        return Store::Fast;
    }
    if responds(m, owner, &format!("set{k}:")) {
        return Store::Setter;
    }
    let cls = objc::isa(m, owner);
    let direct = !responds(m, cls, "accessInstanceVariablesDirectly") || msg(m, cls, "accessInstanceVariablesDirectly", &[]) & 0xff != 0;
    let names = vec![format!("_{key}"), format!("_is{k}"), key.to_string(), format!("is{k}")];
    match super::kvo::find_ivar(m, cls, &names) {
        Some((off, _)) if direct => Store::Ivar(off),
        _ => Store::Undefined,
    }
}

fn undefined(m: &mut Machine, owner: Id, key: &str) {
    let k = key_str(m, key);
    msg(m, owner, "valueForUndefinedKey:", &[k]);
}

fn current(m: &mut Machine, owner: Id, key: &str) -> Vec<Id> {
    let k = upper_first(key);
    let count_sel = format!("countOf{k}");
    let at_sel = format!("objectIn{k}AtIndex:");
    if responds(m, owner, &count_sel) && responds(m, owner, &at_sel) {
        let n = msg(m, owner, &count_sel, &[]);
        return (0..n).map(|i| msg(m, owner, &at_sel, &[i])).collect();
    }
    let kid = key_str(m, key);
    let v = msg(m, owner, "valueForKey:", &[kid]);
    super::array::items_of(m, v)
}

fn index_set(m: &mut Machine, indexes: &[u32]) -> Id {
    let s = objc::msg_class(m, "NSMutableIndexSet", "indexSet", &[]);
    for i in indexes {
        msg(m, s, "addIndex:", &[*i]);
    }
    s
}

fn ivar_array(m: &mut Machine, owner: Id, off: u32) -> Id {
    m.mem().read_u32(owner + off)
}

fn bump(m: &mut Machine, this: Id) {
    if let Some(p) = m.objc.host_mut::<ArrayProxy>(this) {
        p.mutations = p.mutations.wrapping_add(1);
    }
}

fn set_all(m: &mut Machine, owner: Id, key: &str, items: &[Id]) {
    let a = super::array::new_array_autoreleased(m, items);
    let k = key_str(m, key);
    msg(m, owner, "setValue:forKey:", &[a, k]);
}

fn insert_at(m: &mut Machine, this: Id, index: u32, obj: Id) {
    let (owner, key) = proxy_of(m, this);
    let mut items = current(m, owner, &key);
    if obj == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSKeyValueMutableArray insertObject:atIndex:]: object cannot be nil");
    }
    if index as usize > items.len() {
        objc::raise_exception(m, "NSRangeException", &format!("*** -[NSKeyValueMutableArray insertObject:atIndex:]: index {index} beyond bounds [0 .. {}]", items.len()));
    }
    let k = upper_first(&key);
    match store(m, owner, &key) {
        Store::Fast => {
            let one = format!("insertObject:in{k}AtIndex:");
            if responds(m, owner, &one) {
                msg(m, owner, &one, &[obj, index]);
            } else {
                let a = super::array::new_array_autoreleased(m, &[obj]);
                let s = index_set(m, &[index]);
                msg(m, owner, &format!("insert{k}:atIndexes:"), &[a, s]);
            }
        }
        Store::Setter => {
            items.insert(index as usize, obj);
            set_all(m, owner, &key, &items);
        }
        Store::Ivar(off) => {
            let a = ivar_array(m, owner, off);
            super::kvo::will_change(m, owner, &key);
            msg(m, a, "insertObject:atIndex:", &[obj, index]);
            super::kvo::did_change(m, owner, &key);
        }
        Store::Undefined => undefined(m, owner, &key),
    }
    bump(m, this);
}

fn remove_at(m: &mut Machine, this: Id, index: u32) {
    let (owner, key) = proxy_of(m, this);
    let mut items = current(m, owner, &key);
    if index as usize >= items.len() {
        objc::raise_exception(m, "NSRangeException", &format!("*** -[NSKeyValueMutableArray removeObjectAtIndex:]: index {index} beyond bounds [0 .. {}]", items.len() as i64 - 1));
    }
    let k = upper_first(&key);
    match store(m, owner, &key) {
        Store::Fast => {
            let one = format!("removeObjectFrom{k}AtIndex:");
            if responds(m, owner, &one) {
                msg(m, owner, &one, &[index]);
            } else {
                let s = index_set(m, &[index]);
                msg(m, owner, &format!("remove{k}AtIndexes:"), &[s]);
            }
        }
        Store::Setter => {
            items.remove(index as usize);
            set_all(m, owner, &key, &items);
        }
        Store::Ivar(off) => {
            let a = ivar_array(m, owner, off);
            super::kvo::will_change(m, owner, &key);
            msg(m, a, "removeObjectAtIndex:", &[index]);
            super::kvo::did_change(m, owner, &key);
        }
        Store::Undefined => undefined(m, owner, &key),
    }
    bump(m, this);
}

fn replace_at(m: &mut Machine, this: Id, index: u32, obj: Id) {
    let (owner, key) = proxy_of(m, this);
    let mut items = current(m, owner, &key);
    if obj == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSKeyValueMutableArray replaceObjectAtIndex:withObject:]: object cannot be nil");
    }
    if index as usize >= items.len() {
        objc::raise_exception(m, "NSRangeException", &format!("*** -[NSKeyValueMutableArray replaceObjectAtIndex:withObject:]: index {index} beyond bounds [0 .. {}]", items.len() as i64 - 1));
    }
    let k = upper_first(&key);
    match store(m, owner, &key) {
        Store::Fast => {
            let one = format!("replaceObjectIn{k}AtIndex:withObject:");
            let many = format!("replace{k}AtIndexes:with{k}:");
            if responds(m, owner, &one) {
                msg(m, owner, &one, &[index, obj]);
            } else if responds(m, owner, &many) {
                let s = index_set(m, &[index]);
                let a = super::array::new_array_autoreleased(m, &[obj]);
                msg(m, owner, &many, &[s, a]);
            } else {
                remove_at(m, this, index);
                insert_at(m, this, index, obj);
            }
        }
        Store::Setter => {
            items[index as usize] = obj;
            set_all(m, owner, &key, &items);
        }
        Store::Ivar(off) => {
            let a = ivar_array(m, owner, off);
            super::kvo::will_change(m, owner, &key);
            msg(m, a, "replaceObjectAtIndex:withObject:", &[index, obj]);
            super::kvo::did_change(m, owner, &key);
        }
        Store::Undefined => undefined(m, owner, &key),
    }
    bump(m, this);
}

fn replace_all(m: &mut Machine, this: Id, new_items: &[Id]) {
    let (owner, key) = proxy_of(m, this);
    match store(m, owner, &key) {
        Store::Fast => {
            let n = current(m, owner, &key).len() as u32;
            for i in (0..n).rev() {
                remove_at(m, this, i);
            }
            for (i, o) in new_items.iter().enumerate() {
                insert_at(m, this, i as u32, *o);
            }
        }
        Store::Setter => set_all(m, owner, &key, new_items),
        Store::Ivar(off) => {
            let a = ivar_array(m, owner, off);
            let src = super::array::new_array_autoreleased(m, new_items);
            super::kvo::will_change(m, owner, &key);
            msg(m, a, "setArray:", &[src]);
            super::kvo::did_change(m, owner, &key);
        }
        Store::Undefined => undefined(m, owner, &key),
    }
    bump(m, this);
}

fn proxy_items(m: &mut Machine, this: Id) -> Vec<Id> {
    let (owner, key) = proxy_of(m, this);
    current(m, owner, &key)
}

fn snapshot(m: &mut Machine, this: Id) -> Id {
    let items = proxy_items(m, this);
    super::array::new_array_autoreleased(m, &items)
}

fn mutable_array_value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    if key == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSObject mutableArrayValueForKey:]: key cannot be nil");
    }
    let k = to_rust(m, key);
    let cls = objc::class_named(m, "NSKeyValueMutableArray");
    let p = objc::alloc_object(m, cls);
    let owner = objc::retain(m, this);
    m.objc.set_host(p, ArrayProxy { owner, key: k, mutations: 0 });
    let r = objc::autorelease(m, p);
    m.ret_u32(r);
}

fn mutable_array_value_for_key_path(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let (owner, last) = match p.rsplit_once('.') {
        Some((head, last)) => (value_for_path(m, this, head), last.to_string()),
        None => (this, p),
    };
    let k = key_str(m, &last);
    let r = msg(m, owner, "mutableArrayValueForKey:", &[k]);
    m.ret_u32(r);
}

fn ka_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = proxy_items(m, this).len() as u32;
    m.ret_u32(r);
}

fn ka_object_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let items = proxy_items(m, this);
    let Some(o) = items.get(i as usize).copied() else {
        objc::raise_exception(m, "NSRangeException", &format!("*** -[NSKeyValueMutableArray objectAtIndex:]: index {i} beyond bounds [0 .. {}]", items.len() as i64 - 1));
    };
    m.ret_u32(o);
}

fn ka_insert(m: &mut Machine) {
    let (this, _sel, o, i): (Id, Sel, Id, u32) = m.args();
    insert_at(m, this, i, o);
}

fn ka_add(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let n = proxy_items(m, this).len() as u32;
    insert_at(m, this, n, o);
}

fn ka_add_all(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let add = super::array::items_of(m, other);
    let n = proxy_items(m, this).len() as u32;
    for (i, o) in add.into_iter().enumerate() {
        insert_at(m, this, n + i as u32, o);
    }
}

fn ka_insert_at_indexes(m: &mut Machine) {
    let (this, _sel, other, set): (Id, Sel, Id, Id) = m.args();
    let add = super::array::items_of(m, other);
    let at: Vec<u32> = super::util::indexes(m, set).into_iter().collect();
    if at.len() != add.len() {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[NSKeyValueMutableArray insertObjects:atIndexes:]: count of array ({}) differs from count of index set ({})", add.len(), at.len()));
    }
    for (i, o) in at.into_iter().zip(add) {
        insert_at(m, this, i, o);
    }
}

fn ka_remove_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    remove_at(m, this, i);
}

fn ka_remove_at_indexes(m: &mut Machine) {
    let (this, _sel, set): (Id, Sel, Id) = m.args();
    let at: Vec<u32> = super::util::indexes(m, set).into_iter().collect();
    for i in at.into_iter().rev() {
        remove_at(m, this, i);
    }
}

fn ka_remove_last(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = proxy_items(m, this).len() as u32;
    if n > 0 {
        remove_at(m, this, n - 1);
    }
}

fn remove_matching(m: &mut Machine, this: Id, targets: &[Id]) {
    let items = proxy_items(m, this);
    for i in (0..items.len()).rev() {
        let hit = targets.iter().any(|t| super::util::obj_equal(m, items[i], *t));
        if hit {
            remove_at(m, this, i as u32);
        }
    }
}

fn ka_remove_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    remove_matching(m, this, &[o]);
}

fn ka_remove_in_array(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let targets = super::array::items_of(m, other);
    remove_matching(m, this, &targets);
}

fn ka_replace(m: &mut Machine) {
    let (this, _sel, i, o): (Id, Sel, u32, Id) = m.args();
    replace_at(m, this, i, o);
}

fn ka_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    replace_all(m, this, &[]);
}

fn ka_set_array(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let items = super::array::items_of(m, other);
    replace_all(m, this, &items);
}

fn ka_enumerate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = proxy_items(m, this);
    let muts = m.objc.host::<ArrayProxy>(this).map(|p| p.mutations).unwrap_or(0);
    super::array::fast_enumerate(m, this, &items, muts);
}

fn ka_forward(m: &mut Machine) {
    let (this, _sel, _s): (Id, Sel, Sel) = m.args();
    let r = snapshot(m, this);
    m.ret_u32(r);
}

fn class_chain_contains(m: &Machine, mut c: u32, target: u32) -> bool {
    while c != 0 {
        if c == target {
            return true;
        }
        c = m.objc.superclass_of(c);
    }
    false
}

fn ka_is_kind(m: &mut Machine) {
    let (this, _sel, cls): (Id, Sel, u32) = m.args();
    let base = objc::class_named(m, "NSMutableArray");
    let own = objc::isa(m, this);
    let r = class_chain_contains(m, base, cls) || class_chain_contains(m, own, cls);
    m.ret_bool(r);
}

fn ka_responds(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let own = objc::isa(m, this);
    let base = objc::class_named(m, "NSMutableArray");
    let r = m.objc.lookup_imp(own, s).is_some() || m.objc.lookup_imp(base, s).is_some();
    m.ret_bool(r);
}

fn ka_forward_msg(m: &mut Machine, sel: &str, args_from: fn(&mut Machine) -> (Id, Vec<u32>)) {
    let (this, args) = args_from(m);
    let snap = snapshot(m, this);
    let r = msg(m, snap, sel, &args);
    m.ret_u32(r);
}

fn no_args(m: &mut Machine) -> (Id, Vec<u32>) {
    let (this, _sel): (Id, Sel) = m.args();
    (this, Vec::new())
}

fn one_arg(m: &mut Machine) -> (Id, Vec<u32>) {
    let (this, _sel, a): (Id, Sel, u32) = m.args();
    (this, vec![a])
}

fn ka_description(m: &mut Machine) {
    ka_forward_msg(m, "description", no_args);
}

fn ka_hash(m: &mut Machine) {
    ka_forward_msg(m, "hash", no_args);
}

fn ka_is_equal(m: &mut Machine) {
    ka_forward_msg(m, "isEqual:", one_arg);
}

fn ka_value_for_key(m: &mut Machine) {
    ka_forward_msg(m, "valueForKey:", one_arg);
}

fn ka_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let items = proxy_items(m, this);
    let cls = objc::class_named(m, "NSArray");
    let r = super::array::new_array_of_class(m, cls, &items);
    m.ret_u32(r);
}

fn ka_mutable_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let items = proxy_items(m, this);
    let cls = objc::class_named(m, "NSMutableArray");
    let r = super::array::new_array_of_class(m, cls, &items);
    m.ret_u32(r);
}

fn ka_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(owner) = m.objc.host::<ArrayProxy>(this).map(|p| p.owner) {
        objc::release(m, owner);
    }
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSKeyValueMutableArray",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("count", ka_count),
        ("objectAtIndex:", ka_object_at),
        ("insertObject:atIndex:", ka_insert),
        ("addObject:", ka_add),
        ("addObjectsFromArray:", ka_add_all),
        ("insertObjects:atIndexes:", ka_insert_at_indexes),
        ("removeObjectAtIndex:", ka_remove_at),
        ("removeObjectsAtIndexes:", ka_remove_at_indexes),
        ("removeLastObject", ka_remove_last),
        ("removeObject:", ka_remove_object),
        ("removeObjectsInArray:", ka_remove_in_array),
        ("removeAllObjects", ka_remove_all),
        ("replaceObjectAtIndex:withObject:", ka_replace),
        ("setArray:", ka_set_array),
        ("countByEnumeratingWithState:objects:count:", ka_enumerate),
        ("forwardingTargetForSelector:", ka_forward),
        ("isKindOfClass:", ka_is_kind),
        ("respondsToSelector:", ka_responds),
        ("description", ka_description),
        ("hash", ka_hash),
        ("isEqual:", ka_is_equal),
        ("valueForKey:", ka_value_for_key),
        ("copyWithZone:", ka_copy),
        ("mutableCopyWithZone:", ka_mutable_copy),
        ("dealloc", ka_dealloc),
    ],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSObject",
        class_methods: &[],
        instance_methods: &[
            ("valueForKeyPath:", value_for_key_path),
            ("setValue:forKeyPath:", set_value_for_key_path),
            ("dictionaryWithValuesForKeys:", dictionary_with_values),
            ("setValuesForKeysWithDictionary:", set_values_with_dictionary),
            ("mutableArrayValueForKey:", mutable_array_value_for_key),
            ("mutableArrayValueForKeyPath:", mutable_array_value_for_key_path),
        ],
    },
    CategoryTemplate { class: "NSArray", class_methods: &[], instance_methods: &[("valueForKey:", array_value_for_key), ("setValue:forKey:", array_set_value_for_key)] },
    CategoryTemplate { class: "NSSet", class_methods: &[], instance_methods: &[("valueForKey:", array_value_for_key), ("setValue:forKey:", array_set_value_for_key)] },
];

#[cfg(test)]
mod tests {
    use crate::objc::{self, Id};
    use crate::testbench::Bench;

    const GET: &[u16] = &[0x6840, 0x4770];
    const SET: &[u16] = &[0x6042, 0x4770];

    fn class(b: &mut Bench, name: &str, ivars: &[&str], methods: &[(&str, &str, &[u16])]) {
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let n = b.cstr(name);
        let cls = b.call_u32("_objc_allocateClassPair", &[base, n, 0]);
        let object = b.cstr("@");
        for iv in ivars {
            let i = b.cstr(iv);
            b.call_u32("_class_addIvar", &[cls, i, 4, 2, object]);
        }
        for (sel, types, code) in methods {
            let imp = crate::libc::thumb_code(&mut b.m, code);
            let s = objc::sel(&mut b.m, sel);
            let t = b.cstr(types);
            b.call_u32("_class_addMethod", &[cls, s, imp, t]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
    }

    fn strings(b: &mut Bench, arr: Id) -> Vec<String> {
        crate::foundation::array::items_of(&mut b.m, arr).into_iter().map(|s| b.to_string(s).unwrap_or_default()).collect()
    }

    #[test]
    fn mutable_array_proxies_write_through_ivars_and_setters() {
        let mut b = Bench::new();
        class(&mut b, "BenchKvcIvarHolder", &["_items"], &[]);
        class(&mut b, "BenchKvcSetterHolder", &["_items"], &[("items", "@8@0:4", GET), ("setItems:", "v12@0:4@8", SET)]);
        let holder = b.class_msg("BenchKvcIvarHolder", "new", &[]);
        let backing = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(backing, "retain", &[]);
        b.m.mem_mut().write_u32(holder + 4, backing);
        let key = b.string("items");
        let proxy = b.msg(holder, "mutableArrayValueForKey:", &[key]);
        let (x, y, z) = (b.string("x"), b.string("y"), b.string("z"));
        b.msg(proxy, "addObject:", &[x]);
        b.msg(proxy, "insertObject:atIndex:", &[y, 0]);
        b.msg(proxy, "addObject:", &[z]);
        b.msg(proxy, "removeObjectAtIndex:", &[1]);
        assert_eq!(strings(&mut b, backing), ["y", "z"]);
        assert_eq!(b.msg(proxy, "count", &[]), 2);
        let mutable_array = objc::class_named(&b.m, "NSMutableArray");
        assert_eq!(b.msg(proxy, "isKindOfClass:", &[mutable_array]) & 0xff, 1);
        let holder2 = b.class_msg("BenchKvcSetterHolder", "new", &[]);
        let initial = b.class_msg("NSArray", "arrayWithObject:", &[x]);
        b.msg(initial, "retain", &[]);
        b.msg(holder2, "setItems:", &[initial]);
        let proxy2 = b.msg(holder2, "mutableArrayValueForKey:", &[key]);
        b.msg(proxy2, "addObject:", &[y]);
        b.msg(proxy2, "replaceObjectAtIndex:withObject:", &[0, z]);
        let now = b.msg(holder2, "items", &[]);
        assert_ne!(now, initial);
        assert_eq!(strings(&mut b, now), ["z", "y"]);
        assert_eq!(strings(&mut b, initial), ["x"]);
        let last = b.msg(proxy2, "lastObject", &[]);
        assert_eq!(b.to_string(last).as_deref(), Some("y"));
    }
}
