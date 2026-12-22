use super::util::{describe, obj_equal, obj_hash, quote_if_needed};
use crate::abi::VaList;
use crate::objc::{self, alloc_object, autorelease, free_object, isa, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use crate::objc::CategoryTemplate;
use super::util::copied_items;
use super::util::description_locale_indent;
use super::util::description_with_locale;
use crate::objc::msg_class;
use super::array::call_block;
use super::util::data_write_url;
use super::util::new_stop;
use super::util::url_path_on_disk;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct DictData {
    pub keys: Vec<Id>,
    pub values: Vec<Id>,
    buckets: HashMap<u32, Vec<usize>>,
    pub mutations: u32,
}

impl DictData {
    fn rebuild(&mut self, hashes: &[u32]) {
        self.buckets.clear();
        for (i, h) in hashes.iter().enumerate() {
            self.buckets.entry(*h).or_default().push(i);
        }
    }
}

fn find_index(m: &mut Machine, d: Id, key: Id) -> Option<usize> {
    let h = obj_hash(m, key);
    let candidates: Vec<(usize, Id)> = {
        let data = m.objc.host::<DictData>(d)?;
        data.buckets
            .get(&h)
            .map(|v| v.iter().map(|&i| (i, data.keys[i])).collect())
            .unwrap_or_default()
    };
    for (i, k) in candidates {
        if obj_equal(m, k, key) {
            return Some(i);
        }
    }
    None
}

pub fn get(m: &mut Machine, d: Id, key: Id) -> Id {
    if d == NIL || key == NIL {
        return NIL;
    }
    if m.objc.host::<DictData>(d).is_none() {
        return msg(m, d, "objectForKey:", &[key]);
    }
    match find_index(m, d, key) {
        Some(i) => m.objc.host::<DictData>(d).map(|x| x.values[i]).unwrap_or(0),
        None => NIL,
    }
}

pub fn get_str(m: &mut Machine, d: Id, key: &str) -> Id {
    let k = super::string::new_string(m, key);
    let r = get(m, d, k);
    objc::release(m, k);
    r
}

pub fn entries(m: &mut Machine, d: Id) -> Vec<(Id, Id)> {
    if d == NIL {
        return Vec::new();
    }
    if let Some(x) = m.objc.host::<DictData>(d) {
        return x.keys.iter().copied().zip(x.values.iter().copied()).collect();
    }
    let keys = msg(m, d, "allKeys", &[]);
    let keys = super::array::items_of(m, keys);
    keys.iter()
        .map(|k| (*k, msg(m, d, "objectForKey:", &[*k])))
        .collect()
}

pub fn set(m: &mut Machine, d: Id, key: Id, value: Id) {
    let key = msg(m, key, "copy", &[]);
    insert_owned_key(m, d, key, value);
}

pub fn set_retaining_key(m: &mut Machine, d: Id, key: Id, value: Id) {
    let key = objc::retain(m, key);
    insert_owned_key(m, d, key, value);
}

pub fn contains_key(m: &mut Machine, d: Id, key: Id) -> bool {
    m.objc.host::<DictData>(d).is_some() && find_index(m, d, key).is_some()
}

pub fn is_host_dictionary(m: &Machine, d: Id) -> bool {
    m.objc.host::<DictData>(d).is_some()
}

fn insert_owned_key(m: &mut Machine, d: Id, key: Id, value: Id) {
    objc::retain(m, value);
    let h = obj_hash(m, key);
    if m.objc.host::<DictData>(d).is_none() {
        m.objc.set_host(d, DictData::default());
    }
    match find_index(m, d, key) {
        Some(i) => {
            let data = m.objc.host_mut::<DictData>(d).expect("dict");
            let old_v = std::mem::replace(&mut data.values[i], value);
            data.mutations = data.mutations.wrapping_add(1);
            objc::release(m, old_v);
            objc::release(m, key);
        }
        None => {
            let data = m.objc.host_mut::<DictData>(d).expect("dict");
            let idx = data.keys.len();
            data.keys.push(key);
            data.values.push(value);
            data.buckets.entry(h).or_default().push(idx);
            data.mutations = data.mutations.wrapping_add(1);
        }
    }
}

fn remove(m: &mut Machine, d: Id, key: Id) {
    let Some(i) = find_index(m, d, key) else {
        return;
    };
    let (k, v) = {
        let data = m.objc.host_mut::<DictData>(d).expect("dict");
        let k = data.keys.remove(i);
        let v = data.values.remove(i);
        data.mutations = data.mutations.wrapping_add(1);
        (k, v)
    };
    let keys = m.objc.host::<DictData>(d).map(|x| x.keys.clone()).unwrap_or_default();
    let hashes: Vec<u32> = keys.iter().map(|k| obj_hash(m, *k)).collect();
    m.objc.host_mut::<DictData>(d).expect("dict").rebuild(&hashes);
    objc::release(m, k);
    objc::release(m, v);
}

fn clear(m: &mut Machine, d: Id) {
    let (keys, values) = match m.objc.host_mut::<DictData>(d) {
        Some(data) => {
            data.mutations = data.mutations.wrapping_add(1);
            data.buckets.clear();
            (std::mem::take(&mut data.keys), std::mem::take(&mut data.values))
        }
        None => return,
    };
    super::util::release_all(m, &keys);
    super::util::release_all(m, &values);
}

pub fn new_dict_of_class(m: &mut Machine, cls: Class, pairs: &[(Id, Id)]) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, DictData::default());
    for (k, v) in pairs {
        set(m, o, *k, *v);
    }
    o
}

pub fn new_dict(m: &mut Machine, pairs: &[(Id, Id)]) -> Id {
    let cls = objc::class_named(m, "NSDictionary");
    new_dict_of_class(m, cls, pairs)
}

pub fn new_mutable_dict(m: &mut Machine, pairs: &[(Id, Id)]) -> Id {
    let cls = objc::class_named(m, "NSMutableDictionary");
    new_dict_of_class(m, cls, pairs)
}

fn result_of_class(m: &mut Machine, recv: Id, pairs: &[(Id, Id)]) -> Id {
    if let Some(i) = pairs.iter().position(|(_, v)| *v == NIL) {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[__NSPlaceholderDictionary initWithObjects:forKeys:count:]: attempt to insert nil object from objects[{i}]"));
    }
    if let Some(i) = pairs.iter().position(|(k, _)| *k == NIL) {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[__NSPlaceholderDictionary initWithObjects:forKeys:count:]: attempt to insert nil key from keys[{i}]"));
    }
    let cls = if m.objc.is_class(recv) { recv } else { isa(m, recv) };
    let o = new_dict_of_class(m, cls, pairs);
    autorelease(m, o)
}

fn init_in_place(m: &mut Machine, this: Id, pairs: &[(Id, Id)]) -> Id {
    clear(m, this);
    m.objc.set_host(this, DictData::default());
    for (k, v) in pairs {
        if *v == NIL {
            objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSDictionary initWithObjects:forKeys:]: attempt to insert nil object");
        }
        set(m, this, *k, *v);
    }
    this
}

fn alloc(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, DictData::default());
    m.ret_u32(o);
}

fn dictionary(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = result_of_class(m, cls, &[]);
    m.ret_u32(r);
}

fn dictionary_with_capacity(m: &mut Machine) {
    let (cls, _sel, _cap): (Class, Sel, u32) = m.args();
    let r = result_of_class(m, cls, &[]);
    m.ret_u32(r);
}

fn dictionary_with_object_for_key(m: &mut Machine) {
    let (cls, _sel, v, k): (Class, Sel, Id, Id) = m.args();
    let r = result_of_class(m, cls, &[(k, v)]);
    m.ret_u32(r);
}

fn va_pairs(m: &mut Machine, first: Id, va: &mut VaList) -> Vec<(Id, Id)> {
    let mut pairs = Vec::new();
    let mut v = first;
    while v != NIL {
        let k: Id = va.next(m);
        pairs.push((k, v));
        v = va.next(m);
    }
    pairs
}

fn dictionary_with_objects_and_keys(m: &mut Machine) {
    let (cls, _sel, first, mut va): (Class, Sel, Id, VaList) = m.args();
    let pairs = va_pairs(m, first, &mut va);
    let r = result_of_class(m, cls, &pairs);
    m.ret_u32(r);
}

fn dictionary_with_objects_for_keys(m: &mut Machine) {
    let (cls, _sel, objs, keys): (Class, Sel, Id, Id) = m.args();
    let o = super::array::items_of(m, objs);
    let k = super::array::items_of(m, keys);
    if o.len() != k.len() {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSDictionary initWithObjects:forKeys:]: count of objects differs from count of keys");
    }
    let pairs: Vec<(Id, Id)> = k.into_iter().zip(o).collect();
    let r = result_of_class(m, cls, &pairs);
    m.ret_u32(r);
}

fn dictionary_with_objects_for_keys_count(m: &mut Machine) {
    let (cls, _sel, objs, keys, n): (Class, Sel, GuestPtr, GuestPtr, u32) = m.args();
    let pairs: Vec<(Id, Id)> = (0..n)
        .map(|i| (m.mem().read_u32(keys + i * 4), m.mem().read_u32(objs + i * 4)))
        .collect();
    let r = result_of_class(m, cls, &pairs);
    m.ret_u32(r);
}

fn dictionary_with_dictionary(m: &mut Machine) {
    let (cls, _sel, other): (Class, Sel, Id) = m.args();
    let pairs = entries(m, other);
    let r = result_of_class(m, cls, &pairs);
    m.ret_u32(r);
}

fn read_plist(m: &mut Machine, path: Id) -> Option<Id> {
    let p = super::string::to_rust(m, path);
    let hp = m.fs.resolve(&p)?;
    let v = plist::Value::from_file(&hp.host).ok()?;
    let o = super::plist::from_plist(m, &v, false);
    if objc::is_kind_of(m, o, "NSDictionary") {
        Some(o)
    } else {
        objc::release(m, o);
        None
    }
}

fn dictionary_with_contents_of_file(m: &mut Machine) {
    let (cls, _sel, path): (Class, Sel, Id) = m.args();
    let r = match read_plist(m, path) {
        Some(o) => {
            let pairs = entries(m, o);
            let r = result_of_class(m, cls, &pairs);
            objc::release(m, o);
            r
        }
        None => 0,
    };
    m.ret_u32(r);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = init_in_place(m, this, &[]);
    m.ret_u32(r);
}

fn init_with_capacity(m: &mut Machine) {
    let (this, _sel, _cap): (Id, Sel, u32) = m.args();
    let r = init_in_place(m, this, &[]);
    m.ret_u32(r);
}

fn init_with_dictionary(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let pairs = entries(m, other);
    let r = init_in_place(m, this, &pairs);
    m.ret_u32(r);
}

fn init_with_objects_and_keys(m: &mut Machine) {
    let (this, _sel, first, mut va): (Id, Sel, Id, VaList) = m.args();
    let pairs = va_pairs(m, first, &mut va);
    let r = init_in_place(m, this, &pairs);
    m.ret_u32(r);
}

fn init_with_objects_for_keys(m: &mut Machine) {
    let (this, _sel, objs, keys): (Id, Sel, Id, Id) = m.args();
    let o = super::array::items_of(m, objs);
    let k = super::array::items_of(m, keys);
    let pairs: Vec<(Id, Id)> = k.into_iter().zip(o).collect();
    let r = init_in_place(m, this, &pairs);
    m.ret_u32(r);
}

fn init_with_objects_for_keys_count(m: &mut Machine) {
    let (this, _sel, objs, keys, n): (Id, Sel, GuestPtr, GuestPtr, u32) = m.args();
    let pairs: Vec<(Id, Id)> = (0..n)
        .map(|i| (m.mem().read_u32(keys + i * 4), m.mem().read_u32(objs + i * 4)))
        .collect();
    let r = init_in_place(m, this, &pairs);
    m.ret_u32(r);
}

fn init_with_contents_of_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let path = if url != NIL && msg(m, url, "isFileURL", &[]) != 0 { msg(m, url, "path", &[]) } else { NIL };
    init_from_path(m, this, path);
}

fn init_with_contents_of_file(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    init_from_path(m, this, path);
}

fn init_from_path(m: &mut Machine, this: Id, path: Id) {
    if path == NIL {
        free_object(m, this);
        m.ret_u32(0);
        return;
    }
    match read_plist(m, path) {
        Some(o) => {
            let pairs = entries(m, o);
            let r = init_in_place(m, this, &pairs);
            objc::release(m, o);
            m.ret_u32(r);
        }
        None => {
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    clear(m, this);
    free_object(m, this);
}

fn count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DictData>(this).map(|d| d.keys.len()).unwrap_or(0);
    m.ret_u32(r as u32);
}

fn object_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    if key == NIL {
        m.ret_u32(0);
        return;
    }
    let r = match find_index(m, this, key) {
        Some(i) => m.objc.host::<DictData>(this).map(|d| d.values[i]).unwrap_or(0),
        None => 0,
    };
    m.ret_u32(r);
}

fn all_keys(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let keys = m.objc.host::<DictData>(this).map(|d| d.keys.clone()).unwrap_or_default();
    let r = super::array::new_array_autoreleased(m, &keys);
    m.ret_u32(r);
}

fn all_values(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = m.objc.host::<DictData>(this).map(|d| d.values.clone()).unwrap_or_default();
    let r = super::array::new_array_autoreleased(m, &v);
    m.ret_u32(r);
}

fn get_objects_and_keys(m: &mut Machine) {
    let (this, _sel, objects, keys): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    write_entries(m, this, objects, keys, u32::MAX);
}

fn get_objects_and_keys_count(m: &mut Machine) {
    let (this, _sel, objects, keys, count): (Id, Sel, GuestPtr, GuestPtr, u32) = m.args();
    write_entries(m, this, objects, keys, count);
}

fn write_entries(m: &mut Machine, d: Id, objects: GuestPtr, keys: GuestPtr, limit: u32) {
    for (i, (k, v)) in entries(m, d).into_iter().take(limit as usize).enumerate() {
        let at = 4 * i as u32;
        if objects != 0 {
            m.mem_mut().write_u32(objects + at, v);
        }
        if keys != 0 {
            m.mem_mut().write_u32(keys + at, k);
        }
    }
}

fn all_keys_for_object(m: &mut Machine) {
    let (this, _sel, obj): (Id, Sel, Id) = m.args();
    let pairs = entries(m, this);
    let mut keys = Vec::new();
    for (k, v) in pairs {
        if obj_equal(m, v, obj) {
            keys.push(k);
        }
    }
    let r = super::array::new_array_autoreleased(m, &keys);
    m.ret_u32(r);
}

fn key_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let keys = m.objc.host::<DictData>(this).map(|d| d.keys.clone()).unwrap_or_default();
    let r = super::enumerator::new_enumerator(m, keys);
    m.ret_u32(r);
}

fn object_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = m.objc.host::<DictData>(this).map(|d| d.values.clone()).unwrap_or_default();
    let r = super::enumerator::new_enumerator(m, v);
    m.ret_u32(r);
}

fn count_by_enumerating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (keys, muts) = m
        .objc
        .host::<DictData>(this)
        .map(|d| (d.keys.clone(), d.mutations))
        .unwrap_or_default();
    super::array::fast_enumerate(m, this, &keys, muts);
}

fn enumerate_keys_and_objects(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let pairs = entries(m, this);
    enumerate_pairs(m, block, pairs);
}

fn enumerate_keys_and_objects_with_options(m: &mut Machine) {
    let (this, _sel, options, block): (Id, Sel, u32, GuestPtr) = m.args();
    let mut pairs = entries(m, this);
    if options & 2 != 0 {
        pairs.reverse();
    }
    enumerate_pairs(m, block, pairs);
}

fn enumerate_pairs(m: &mut Machine, block: GuestPtr, pairs: Vec<(Id, Id)>) {
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    for (k, v) in pairs {
        m.call_guest(invoke, &[block, k, v, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = super::string::to_rust(m, key);
    if let Some(rest) = k.strip_prefix('@') {
        let r = super::kvo::value_for_key_default(m, this, rest);
        m.ret_u32(r);
        return;
    }
    let r = get(m, this, key);
    m.ret_u32(r);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let pairs = entries(m, this);
    let mut s = String::from("{\n");
    for (k, v) in pairs {
        let ks = describe(m, k);
        let vs = describe(m, v);
        s.push_str(&format!("    {} = {};\n", quote_if_needed(&ks), vs));
    }
    s.push('}');
    let r = super::string::new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn strings_file_quote(s: &str) -> String {
    let mut q = String::with_capacity(s.len() + 2);
    q.push('"');
    for c in s.chars() {
        match c {
            '"' => q.push_str("\\\""),
            '\\' => q.push_str("\\\\"),
            '\n' => q.push_str("\\n"),
            '\t' => q.push_str("\\t"),
            _ => q.push(c),
        }
    }
    q.push('"');
    q
}

fn description_in_strings_file_format(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let pairs = entries(m, this);
    let mut s = String::new();
    for (k, v) in pairs {
        let ks = describe(m, k);
        let vs = describe(m, v);
        s.push_str(&format!("{} = {};\n", strings_file_quote(&ks), strings_file_quote(&vs)));
    }
    let r = super::string::new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn dictionary_of_variable_bindings(m: &mut Machine) {
    let (names, first, mut va): (Id, Id, VaList) = m.args();
    let list = super::string::to_rust(m, names);
    let mut pairs = Vec::new();
    let mut v = first;
    for (i, name) in list.split(',').map(str::trim).filter(|n| !n.is_empty()).enumerate() {
        if i > 0 {
            v = va.next(m);
        }
        if v == NIL {
            continue;
        }
        let k = super::string::new_autoreleased(m, name);
        pairs.push((k, v));
    }
    let d = new_dict(m, &pairs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn is_equal_to_dictionary(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL || !objc::is_kind_of(m, other, "NSDictionary") {
        m.ret_bool(false);
        return;
    }
    let a = entries(m, this);
    let b = entries(m, other);
    if a.len() != b.len() {
        m.ret_bool(false);
        return;
    }
    for (k, v) in a {
        let ov = get(m, other, k);
        if !obj_equal(m, v, ov) {
            m.ret_bool(false);
            return;
        }
    }
    m.ret_bool(true);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let mutable = objc::class_named(m, "NSMutableDictionary");
    if m.objc.is_subclass(isa(m, this), mutable) {
        let pairs = entries(m, this);
        let r = new_dict(m, &pairs);
        m.ret_u32(r);
    } else {
        let r = objc::retain(m, this);
        m.ret_u32(r);
    }
}

fn mutable_copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let pairs = entries(m, this);
    let r = new_mutable_dict(m, &pairs);
    m.ret_u32(r);
}

fn write_to_file(m: &mut Machine) {
    let (this, _sel, path, _atomic): (Id, Sel, Id, bool) = m.args();
    let ok = super::plist::write_object_to_file(m, this, path);
    m.ret_bool(ok);
}

fn keys_sorted_by_selector(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let pairs = entries(m, this);
    let mut keys: Vec<Id> = pairs.iter().map(|p| p.0).collect();
    let lookup: HashMap<Id, Id> = pairs.into_iter().collect();
    super::array::sort_items(m, &mut keys, |m, a, b| {
        objc::msg_send(m, lookup[&a], s, &[lookup[&b]]).0 as i32
    });
    let r = super::array::new_array_autoreleased(m, &keys);
    m.ret_u32(r);
}

fn set_object_for_key(m: &mut Machine) {
    let (this, _sel, v, k): (Id, Sel, Id, Id) = m.args();
    if k == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[__NSDictionaryM setObject:forKey:]: key cannot be nil");
    }
    if v == NIL {
        let ks = describe(m, k);
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[__NSDictionaryM setObject:forKey:]: object cannot be nil (key: {ks})"));
    }
    set(m, this, k, v);
}

fn set_value_for_key(m: &mut Machine) {
    let (this, _sel, v, k): (Id, Sel, Id, Id) = m.args();
    if v == NIL {
        remove(m, this, k);
    } else {
        set(m, this, k, v);
    }
}

fn remove_object_for_key(m: &mut Machine) {
    let (this, _sel, k): (Id, Sel, Id) = m.args();
    remove(m, this, k);
}

fn remove_objects_for_keys(m: &mut Machine) {
    let (this, _sel, keys): (Id, Sel, Id) = m.args();
    for k in super::array::items_of(m, keys) {
        remove(m, this, k);
    }
}

fn remove_all_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    clear(m, this);
}

fn add_entries_from_dictionary(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    for (k, v) in entries(m, other) {
        set(m, this, k, v);
    }
}

fn set_dictionary(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let pairs = entries(m, other);
    for (k, v) in &pairs {
        objc::retain(m, *k);
        objc::retain(m, *v);
    }
    clear(m, this);
    for (k, v) in &pairs {
        set(m, this, *k, *v);
        objc::release(m, *k);
        objc::release(m, *v);
    }
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSDictionary",
        superclass: Some("NSObject"),
        class_methods: &[
            ("alloc", alloc),
            ("allocWithZone:", alloc),
            ("dictionary", dictionary),
            ("dictionaryWithObject:forKey:", dictionary_with_object_for_key),
            ("dictionaryWithObjectsAndKeys:", dictionary_with_objects_and_keys),
            ("dictionaryWithObjects:forKeys:", dictionary_with_objects_for_keys),
            ("dictionaryWithObjects:forKeys:count:", dictionary_with_objects_for_keys_count),
            ("dictionaryWithDictionary:", dictionary_with_dictionary),
            ("dictionaryWithContentsOfFile:", dictionary_with_contents_of_file),
        ],
        instance_methods: &[
            ("initWithCoder:", super::coder::dictionary_init_with_coder),
            ("init", init),
            ("initWithDictionary:", init_with_dictionary),
            ("initWithObjectsAndKeys:", init_with_objects_and_keys),
            ("initWithObjects:forKeys:", init_with_objects_for_keys),
            ("initWithObjects:forKeys:count:", init_with_objects_for_keys_count),
            ("initWithContentsOfFile:", init_with_contents_of_file),
            ("initWithContentsOfURL:", init_with_contents_of_url),
            ("dealloc", dealloc),
            ("count", count),
            ("objectForKey:", object_for_key),
            ("valueForKey:", value_for_key),
            ("allKeys", all_keys),
            ("allValues", all_values),
            ("allKeysForObject:", all_keys_for_object),
            ("getObjects:andKeys:", get_objects_and_keys),
            ("getObjects:andKeys:count:", get_objects_and_keys_count),
            ("keyEnumerator", key_enumerator),
            ("objectEnumerator", object_enumerator),
            ("countByEnumeratingWithState:objects:count:", count_by_enumerating),
            ("enumerateKeysAndObjectsUsingBlock:", enumerate_keys_and_objects),
            ("enumerateKeysAndObjectsWithOptions:usingBlock:", enumerate_keys_and_objects_with_options),
            ("description", description),
            ("descriptionInStringsFileFormat", description_in_strings_file_format),
            ("isEqualToDictionary:", is_equal_to_dictionary),
            ("isEqual:", is_equal_to_dictionary),
            ("copyWithZone:", copy_with_zone),
            ("mutableCopyWithZone:", mutable_copy_with_zone),
            ("writeToFile:atomically:", write_to_file),
            ("keysSortedByValueUsingSelector:", keys_sorted_by_selector),
        ],
    },
    ClassTemplate {
        name: "NSMutableDictionary",
        superclass: Some("NSDictionary"),
        class_methods: &[("dictionaryWithCapacity:", dictionary_with_capacity)],
        instance_methods: &[
            ("initWithCapacity:", init_with_capacity),
            ("setObject:forKey:", set_object_for_key),
            ("setValue:forKey:", set_value_for_key),
            ("removeObjectForKey:", remove_object_for_key),
            ("removeObjectsForKeys:", remove_objects_for_keys),
            ("removeAllObjects", remove_all_objects),
            ("addEntriesFromDictionary:", add_entries_from_dictionary),
            ("setDictionary:", set_dictionary),
        ],
    },
];

fn dict_init_copy_items(m: &mut Machine) {
    let (this, _sel, other, copy): (Id, Sel, Id, bool) = m.args();
    if !copy {
        let r = msg(m, this, "initWithDictionary:", &[other]);
        m.ret_u32(r);
        return;
    }
    let pairs = super::dictionary::entries(m, other);
    let values: Vec<Id> = pairs.iter().map(|p| p.1).collect();
    let copies = copied_items(m, &values);
    let new_pairs: Vec<(Id, Id)> = pairs.iter().map(|p| p.0).zip(copies.iter().copied()).collect();
    let tmp = super::dictionary::new_dict(m, &new_pairs);
    for c in &copies {
        objc::release(m, *c);
    }
    let r = msg(m, this, "initWithDictionary:", &[tmp]);
    objc::release(m, tmp);
    m.ret_u32(r);
}

fn dict_value(m: &mut Machine, this: Id, key: &str) -> Id {
    let k = super::string::get_or_constant(m, key);
    msg(m, this, "objectForKey:", &[k])
}

fn dict_file_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = dict_value(m, this, "NSFileType");
    m.ret_u32(r);
}

fn dict_file_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = dict_value(m, this, "NSFileSize");
    let r = if v == NIL { 0 } else { super::number::number_of(m, v).map(|n| n.as_f64() as u64).unwrap_or(0) };
    m.ret_u64(r);
}

fn dict_file_creation_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = dict_value(m, this, "NSFileCreationDate");
    m.ret_u32(r);
}

fn dict_file_mod_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = dict_value(m, this, "NSFileModificationDate");
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSDictionary",
        class_methods: &[],
        instance_methods: &[
            ("initWithDictionary:copyItems:", dict_init_copy_items),
            ("descriptionWithLocale:indent:", description_locale_indent),
            ("fileType", dict_file_type),
            ("fileSize", dict_file_size),
            ("fileModificationDate", dict_file_mod_date),
            ("fileCreationDate", dict_file_creation_date),
        ],
    },
    CategoryTemplate { class: "NSDictionary", class_methods: &[], instance_methods: &[("descriptionWithLocale:", description_with_locale)] },
    CategoryTemplate { class: "NSDictionary", class_methods: &[], instance_methods: &[("writeToURL:atomically:", data_write_url)] },
    CategoryTemplate { class: "NSDictionary", class_methods: &[], instance_methods: &[("keysOfEntriesPassingTest:", dict_keys_passing), ("keysOfEntriesWithOptions:passingTest:", dict_keys_options_passing)] },
    CategoryTemplate { class: "NSDictionary", class_methods: &[], instance_methods: &[("objectForKeyedSubscript:", dict_subscript)] },
    CategoryTemplate { class: "NSMutableDictionary", class_methods: &[], instance_methods: &[("setObject:forKeyedSubscript:", dict_set_subscript)] },
    CategoryTemplate {
        class: "NSDictionary",
        class_methods: &[],
        instance_methods: &[("objectsForKeys:notFoundMarker:", dict_objects_for_keys), ("keysSortedByValueUsingComparator:", dict_keys_sorted_by_value), ("keysSortedByValueWithOptions:usingComparator:", dict_keys_sorted_by_value_options)],
    },
    CategoryTemplate { class: "NSDictionary", class_methods: &[("dictionaryWithContentsOfURL:", dictionary_with_url)], instance_methods: &[] },
];

fn dict_subscript(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = msg(m, this, "objectForKey:", &[key]);
    m.ret_u32(r);
}

fn dict_set_subscript(m: &mut Machine) {
    let (this, _sel, obj, key): (Id, Sel, Id, Id) = m.args();
    msg(m, this, "setObject:forKey:", &[obj, key]);
}

fn dict_keys_passing(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let entries = super::dictionary::entries(m, this);
    let stop = new_stop(m);
    let mut keys = Vec::new();
    for (k, v) in entries {
        if call_block(m, block, &[k, v, stop]) & 0xff != 0 {
            keys.push(k);
        }
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
    let arr = super::array::new_array_autoreleased(m, &keys);
    let r = msg_class(m, "NSSet", "setWithArray:", &[arr]);
    m.ret_u32(r);
}

fn dict_keys_options_passing(m: &mut Machine) {
    let (this, _sel, _opts, block): (Id, Sel, u32, GuestPtr) = m.args();
    let sel = objc::sel(m, "keysOfEntriesPassingTest:");
    super::thread::tail_send(m, this, sel, &[block]);
}

fn dict_objects_for_keys(m: &mut Machine) {
    let (this, _sel, keys, marker): (Id, Sel, Id, Id) = m.args();
    let keys = super::array::items_of(m, keys);
    let mut out = Vec::with_capacity(keys.len());
    for k in keys {
        let v = msg(m, this, "objectForKey:", &[k]);
        out.push(if v == NIL { marker } else { v });
    }
    let r = super::array::new_array_autoreleased(m, &out);
    m.ret_u32(r);
}

fn keys_sorted_by_value_block(m: &mut Machine, this: Id, block: GuestPtr) -> Id {
    let entries = super::dictionary::entries(m, this);
    let mut keys: Vec<Id> = entries.iter().map(|(k, _)| *k).collect();
    super::array::sort_items(m, &mut keys, |m, a, b| {
        let va = msg(m, this, "objectForKey:", &[a]);
        let vb = msg(m, this, "objectForKey:", &[b]);
        call_block(m, block, &[va, vb]) as i32
    });
    super::array::new_array_autoreleased(m, &keys)
}

fn dict_keys_sorted_by_value(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let r = keys_sorted_by_value_block(m, this, block);
    m.ret_u32(r);
}

fn dict_keys_sorted_by_value_options(m: &mut Machine) {
    let (this, _sel, _options, block): (Id, Sel, u32, GuestPtr) = m.args();
    let r = keys_sorted_by_value_block(m, this, block);
    m.ret_u32(r);
}

fn dictionary_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let r = if url_path_on_disk(m, url).is_some() {
        let guest = msg(m, url, "path", &[]);
        msg(m, cls, "dictionaryWithContentsOfFile:", &[guest])
    } else {
        NIL
    };
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, crate::HostFn)] = &[("__NSDictionaryOfVariableBindings", dictionary_of_variable_bindings)];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn strings_file_format_and_variable_bindings() {
        let mut b = Bench::new();
        let d = b.dict(&[("greeting", "say \"hi\"\n")]);
        let s = b.msg(d, "descriptionInStringsFileFormat", &[]);
        assert_eq!(b.string_of(s).unwrap(), "\"greeting\" = \"say \\\"hi\\\"\\n\";\n");
        let names = b.string("first, second");
        let x = b.string("x");
        let y = b.string("y");
        let r = b.call_u32("__NSDictionaryOfVariableBindings", &[names, x, y, 0]);
        let got = b.dict_strings(r);
        assert_eq!(got.get("first").map(String::as_str), Some("x"));
        assert_eq!(got.get("second").map(String::as_str), Some("y"));
    }

    #[test]
    fn objects_and_keys_fill_parallel_buffers() {
        let mut b = Bench::new();
        let d = b.dict(&[("a", "1"), ("b", "2")]);
        let objs = b.alloc(8);
        let keys = b.alloc(8);
        b.msg(d, "getObjects:andKeys:", &[objs, keys]);
        let mut got: Vec<(String, String)> = (0..2)
            .map(|i| {
                let k = b.read_u32(keys + 4 * i);
                let v = b.read_u32(objs + 4 * i);
                (b.string_of(k).unwrap(), b.string_of(v).unwrap())
            })
            .collect();
        got.sort();
        assert_eq!(got, [("a".to_string(), "1".to_string()), ("b".to_string(), "2".to_string())]);
        let one = b.alloc(8);
        b.write(one + 4, &7u32.to_le_bytes());
        b.msg(d, "getObjects:andKeys:count:", &[one, 0, 1]);
        assert_ne!(b.read_u32(one), 0);
        assert_eq!(b.read_u32(one + 4), 7);
    }
}
