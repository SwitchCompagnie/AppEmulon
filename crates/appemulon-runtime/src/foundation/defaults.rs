use super::number::NumberData;
use crate::objc::{self, alloc_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;

fn prefs_path(m: &Machine) -> String {
    format!(
        "{}/Library/Preferences/{}.plist",
        m.fs.guest_home(),
        m.bundle.identifier()
    )
}

fn store(m: &mut Machine) -> Id {
    if m.fw.foundation.defaults_store == 0 {
        let path = prefs_path(m);
        let loaded = m
            .fs
            .resolve(&path)
            .and_then(|h| plist::Value::from_file(h.host).ok())
            .filter(|v| v.as_dictionary().is_some());
        let d = match loaded {
            Some(v) => super::plist::from_plist(m, &v, true),
            None => super::dictionary::new_mutable_dict(m, &[]),
        };
        m.fw.foundation.defaults_store = d;
        m.fw.foundation.defaults_registered = super::dictionary::new_mutable_dict(m, &[]);
    }
    m.fw.foundation.defaults_store
}

fn domain_path(m: &Machine, name: &str) -> String {
    format!("{}/Library/Preferences/{}.plist", m.fs.guest_home(), name)
}

pub fn named_domain(m: &mut Machine, name: &str) -> Id {
    if name == m.bundle.identifier() {
        return store(m);
    }
    if let Some(d) = m.fw.foundation.preference_domains.get(name) {
        return *d;
    }
    let path = domain_path(m, name);
    let loaded = m.fs.resolve(&path).and_then(|h| plist::Value::from_file(h.host).ok()).filter(|v| v.as_dictionary().is_some());
    let d = match loaded {
        Some(v) => super::plist::from_plist(m, &v, true),
        None => super::dictionary::new_mutable_dict(m, &[]),
    };
    m.fw.foundation.preference_domains.insert(name.to_string(), d);
    d
}

pub fn synchronize_domain(m: &mut Machine, name: &str) -> bool {
    if name == m.bundle.identifier() {
        return synchronize(m);
    }
    let Some(d) = m.fw.foundation.preference_domains.get(name).copied() else { return true };
    let path = domain_path(m, name);
    match (super::plist::to_plist(m, d), m.fs.resolve(&path)) {
        (Some(v), Some(hp)) => v.to_file_binary(&hp.host).is_ok(),
        _ => false,
    }
}

pub fn synchronize(m: &mut Machine) -> bool {
    if m.fw.foundation.defaults_store == 0 {
        return true;
    }
    let d = m.fw.foundation.defaults_store;
    let path = prefs_path(m);
    match (super::plist::to_plist(m, d), m.fs.resolve(&path)) {
        (Some(v), Some(hp)) => v.to_file_binary(&hp.host).is_ok(),
        _ => false,
    }
}

fn standard(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.defaults == 0 {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.defaults = o;
    }
    store(m);
    let r = m.fw.foundation.defaults;
    m.ret_u32(r);
}

fn global_domain(m: &mut Machine) -> Id {
    if m.fw.foundation.defaults_global == NIL {
        let lang = super::locale::language(m).to_string();
        let lang = super::string::get_or_constant(m, &lang);
        let langs = super::array::new_array(m, &[lang]);
        let id = super::locale::locale_id(m);
        let locale = super::string::get_or_constant(m, &id);
        let k_langs = super::string::get_or_constant(m, "AppleLanguages");
        let k_ns_langs = super::string::get_or_constant(m, "NSLanguages");
        let k_locale = super::string::get_or_constant(m, "AppleLocale");
        let d = super::dictionary::new_dict(m, &[(k_langs, langs), (k_ns_langs, langs), (k_locale, locale)]);
        objc::release(m, langs);
        m.objc.refcounts.remove(&d);
        m.fw.foundation.defaults_global = d;
    }
    m.fw.foundation.defaults_global
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SuiteDefaults {
    name: String,
    registered: Id,
}

fn suite_name(m: &Machine, this: Id) -> Option<String> {
    m.objc.host::<SuiteDefaults>(this).map(|d| d.name.clone())
}

fn domain_for(m: &mut Machine, this: Id) -> Id {
    match suite_name(m, this) {
        Some(name) => named_domain(m, &name),
        None => store(m),
    }
}

fn registered_for(m: &mut Machine, this: Id) -> Id {
    store(m);
    m.objc.host::<SuiteDefaults>(this).map(|d| d.registered).unwrap_or(m.fw.foundation.defaults_registered)
}

fn init_defaults(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    store(m);
    m.ret_u32(this);
}

fn init_with_suite_name(m: &mut Machine) {
    let (this, _sel, suite): (Id, Sel, Id) = m.args();
    store(m);
    let name = if suite == NIL { String::new() } else { super::string::to_rust(m, suite) };
    if !name.is_empty() && name != m.bundle.identifier() && name != "NSGlobalDomain" {
        let registered = super::dictionary::new_mutable_dict(m, &[]);
        m.objc.set_host(this, SuiteDefaults { name, registered });
    }
    m.ret_u32(this);
}

fn defaults_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(r) = m.objc.host::<SuiteDefaults>(this).map(|d| d.registered) {
        objc::release(m, r);
    }
    objc::free_object(m, this);
}

fn lookup(m: &mut Machine, this: Id, key: Id) -> Id {
    if let Some(name) = suite_name(m, this) {
        let d = named_domain(m, &name);
        let v = super::dictionary::get(m, d, key);
        if v != NIL {
            return v;
        }
    }
    let s = store(m);
    let v = super::dictionary::get(m, s, key);
    if v != NIL {
        return v;
    }
    let reg = registered_for(m, this);
    let v = super::dictionary::get(m, reg, key);
    if v != NIL {
        return v;
    }
    let g = global_domain(m);
    super::dictionary::get(m, g, key)
}

fn object_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = lookup(m, this, key);
    m.ret_u32(r);
}

fn typed<T: 'static>(m: &mut Machine, this: Id, key: Id, class: &str) -> Id {
    let v = lookup(m, this, key);
    let _ = std::marker::PhantomData::<T>;
    if v != NIL && objc::is_kind_of(m, v, class) {
        v
    } else {
        NIL
    }
}

fn string_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let v = lookup(m, this, key);
    let r = if v == NIL {
        NIL
    } else if objc::is_kind_of(m, v, "NSString") {
        v
    } else if objc::is_kind_of(m, v, "NSNumber") {
        objc::msg(m, v, "stringValue", &[])
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn array_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = typed::<()>(m, this, key, "NSArray");
    m.ret_u32(r);
}

fn string_array_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let v = typed::<()>(m, this, key, "NSArray");
    let all_strings = v != NIL && super::array::items_of(m, v).into_iter().all(|o| objc::is_kind_of(m, o, "NSString"));
    m.ret_u32(if all_strings { v } else { NIL });
}

fn url_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let v = lookup(m, this, key);
    let r = if v == NIL {
        NIL
    } else if objc::is_kind_of(m, v, "NSString") {
        let p = objc::msg(m, v, "stringByExpandingTildeInPath", &[]);
        objc::msg_class(m, "NSURL", "fileURLWithPath:", &[p])
    } else if objc::is_kind_of(m, v, "NSData") {
        let u = objc::msg_class(m, "NSKeyedUnarchiver", "unarchiveObjectWithData:", &[v]);
        if u != NIL && objc::is_kind_of(m, u, "NSURL") { u } else { NIL }
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn set_url_for_key(m: &mut Machine) {
    let (this, _sel, url, key): (Id, Sel, Id, Id) = m.args();
    if url == NIL {
        set(m, this, key, NIL);
        return;
    }
    let url = if objc::msg(m, url, "isFileURL", &[]) & 0xff != 0 {
        let p = objc::msg(m, url, "path", &[]);
        let short = objc::msg(m, p, "stringByAbbreviatingWithTildeInPath", &[]);
        objc::msg_class(m, "NSURL", "fileURLWithPath:", &[short])
    } else {
        url
    };
    let d = objc::msg_class(m, "NSKeyedArchiver", "archivedDataWithRootObject:", &[url]);
    set(m, this, key, d);
}

fn dictionary_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = typed::<()>(m, this, key, "NSDictionary");
    m.ret_u32(r);
}

fn data_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = typed::<()>(m, this, key, "NSData");
    m.ret_u32(r);
}

fn number_value(m: &mut Machine, this: Id, key: Id) -> NumberData {
    let v = lookup(m, this, key);
    super::number::number_of(m, v).unwrap_or(NumberData::Int(0))
}

fn integer_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let n = number_value(m, this, key);
    m.ret_i32(n.as_i64() as i32);
}

fn bool_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let v = lookup(m, this, key);
    let r = if v != NIL && objc::is_kind_of(m, v, "NSString") {
        let s = super::string::to_rust(m, v).to_lowercase();
        s == "yes" || s == "true" || s.parse::<i64>().is_ok_and(|x| x != 0)
    } else {
        super::number::number_of(m, v).is_some_and(|n| n.as_f64() != 0.0)
    };
    m.ret_bool(r);
}

fn float_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let n = number_value(m, this, key);
    m.ret_f32(n.as_f64() as f32);
}

fn double_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let n = number_value(m, this, key);
    m.ret_f64(n.as_f64());
}

fn set(m: &mut Machine, this: Id, key: Id, value: Id) {
    let s = domain_for(m, this);
    if value == NIL {
        objc::msg(m, s, "removeObjectForKey:", &[key]);
    } else {
        let copy = objc::msg(m, value, "copy", &[]);
        super::dictionary::set(m, s, key, copy);
        objc::release(m, copy);
    }
}

fn set_object_for_key(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    set(m, this, key, value);
}

fn set_number(m: &mut Machine, this: Id, key: Id, n: NumberData) {
    let v = super::number::new_number_autoreleased(m, n);
    set(m, this, key, v);
}

fn set_integer(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, i32, Id) = m.args();
    set_number(m, this, key, NumberData::Int(v as i64));
}

fn set_bool(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, bool, Id) = m.args();
    set_number(m, this, key, NumberData::Bool(v));
}

fn set_float(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, f32, Id) = m.args();
    set_number(m, this, key, NumberData::Float(v));
}

fn set_double(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, f64, Id) = m.args();
    set_number(m, this, key, NumberData::Double(v));
}

fn remove_object_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    set(m, this, key, NIL);
}

fn register_defaults(m: &mut Machine) {
    let (this, _sel, dict): (Id, Sel, Id) = m.args();
    store(m);
    let reg = registered_for(m, this);
    for (k, v) in super::dictionary::entries(m, dict) {
        super::dictionary::set(m, reg, k, v);
    }
}

fn synchronize_m(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let suite = suite_name(m, this).is_none_or(|name| synchronize_domain(m, &name));
    let r = synchronize(m) && suite;
    m.ret_bool(r);
}

fn dictionary_representation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = store(m);
    let reg = registered_for(m, this);
    let g = global_domain(m);
    let mut pairs = super::dictionary::entries(m, g);
    pairs.extend(super::dictionary::entries(m, reg));
    pairs.extend(super::dictionary::entries(m, s));
    if let Some(name) = suite_name(m, this) {
        let d = named_domain(m, &name);
        pairs.extend(super::dictionary::entries(m, d));
    }
    let d = super::dictionary::new_dict(m, &pairs);
    let r = objc::autorelease(m, d);
    m.ret_u32(r);
}

fn domain_exists(m: &mut Machine, name: &str) -> bool {
    let path = if name == m.bundle.identifier() { prefs_path(m) } else { domain_path(m, name) };
    m.fs.resolve(&path).is_some_and(|h| h.host.exists())
}

fn persistent_domain_for_name(m: &mut Machine) {
    let (_this, _sel, name): (Id, Sel, Id) = m.args();
    let n = super::string::to_rust(m, name);
    let d = named_domain(m, &n);
    let count = objc::msg(m, d, "count", &[]);
    if count == 0 && !domain_exists(m, &n) {
        m.ret_u32(NIL);
        return;
    }
    let c = objc::msg(m, d, "copy", &[]);
    let r = objc::autorelease(m, c);
    m.ret_u32(r);
}

fn set_persistent_domain(m: &mut Machine) {
    let (_this, _sel, dict, name): (Id, Sel, Id, Id) = m.args();
    let n = super::string::to_rust(m, name);
    let d = named_domain(m, &n);
    let pairs = if dict == NIL { Vec::new() } else { super::dictionary::entries(m, dict) };
    objc::msg(m, d, "removeAllObjects", &[]);
    for (k, v) in pairs {
        super::dictionary::set(m, d, k, v);
    }
    if n != m.bundle.identifier() {
        synchronize_domain(m, &n);
    } else {
        synchronize(m);
    }
}

fn remove_persistent_domain(m: &mut Machine) {
    let (_this, _sel, name): (Id, Sel, Id) = m.args();
    let n = super::string::to_rust(m, name);
    let d = named_domain(m, &n);
    objc::msg(m, d, "removeAllObjects", &[]);
    let path = if n == m.bundle.identifier() { prefs_path(m) } else { domain_path(m, &n) };
    if let Some(h) = m.fs.resolve(&path) {
        if h.host.exists() {
            let _ = std::fs::remove_file(&h.host);
        }
    }
}

fn kvs_domain(m: &Machine) -> String {
    format!("{}.UbiquitousKeyValueStore", m.bundle.identifier())
}

fn kvs_dict(m: &mut Machine) -> Id {
    let name = kvs_domain(m);
    named_domain(m, &name)
}

fn kvs_default_store(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.kvs_store == 0 {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.kvs_store = o;
    }
    let r = m.fw.foundation.kvs_store;
    m.ret_u32(r);
}

fn kvs_lookup(m: &mut Machine, key: Id) -> Id {
    let d = kvs_dict(m);
    objc::msg(m, d, "objectForKey:", &[key])
}

fn kvs_typed(m: &mut Machine, key: Id, class: &str) -> Id {
    let v = kvs_lookup(m, key);
    if v != NIL && objc::is_kind_of(m, v, class) {
        v
    } else {
        NIL
    }
}

fn kvs_set(m: &mut Machine, key: Id, value: Id) {
    let d = kvs_dict(m);
    if value == NIL {
        objc::msg(m, d, "removeObjectForKey:", &[key]);
    } else {
        let copy = objc::msg(m, value, "copy", &[]);
        super::dictionary::set(m, d, key, copy);
        objc::release(m, copy);
    }
}

fn kvs_object(m: &mut Machine) {
    let (_this, _sel, key): (Id, Sel, Id) = m.args();
    let r = kvs_lookup(m, key);
    m.ret_u32(r);
}

macro_rules! kvs_typed_getter {
    ($name:ident, $class:expr) => {
        fn $name(m: &mut Machine) {
            let (_this, _sel, key): (Id, Sel, Id) = m.args();
            let r = kvs_typed(m, key, $class);
            m.ret_u32(r);
        }
    };
}

kvs_typed_getter!(kvs_string, "NSString");
kvs_typed_getter!(kvs_array, "NSArray");
kvs_typed_getter!(kvs_dictionary, "NSDictionary");
kvs_typed_getter!(kvs_data, "NSData");

fn kvs_number(m: &mut Machine, key: Id) -> NumberData {
    let v = kvs_lookup(m, key);
    super::number::number_of(m, v).unwrap_or(NumberData::Int(0))
}

fn kvs_long_long(m: &mut Machine) {
    let (_this, _sel, key): (Id, Sel, Id) = m.args();
    let n = kvs_number(m, key);
    m.ret_u64(n.as_i64() as u64);
}

fn kvs_double(m: &mut Machine) {
    let (_this, _sel, key): (Id, Sel, Id) = m.args();
    let n = kvs_number(m, key);
    m.ret_f64(n.as_f64());
}

fn kvs_bool(m: &mut Machine) {
    let (_this, _sel, key): (Id, Sel, Id) = m.args();
    let n = kvs_number(m, key);
    m.ret_bool(n.as_f64() != 0.0);
}

fn kvs_set_object(m: &mut Machine) {
    let (_this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    kvs_set(m, key, value);
}

fn kvs_set_number(m: &mut Machine, key: Id, n: NumberData) {
    let v = super::number::new_number_autoreleased(m, n);
    kvs_set(m, key, v);
}

fn kvs_set_long_long(m: &mut Machine) {
    let (_this, _sel, v, key): (Id, Sel, i64, Id) = m.args();
    kvs_set_number(m, key, NumberData::Int(v));
}

fn kvs_set_double(m: &mut Machine) {
    let (_this, _sel, v, key): (Id, Sel, f64, Id) = m.args();
    kvs_set_number(m, key, NumberData::Double(v));
}

fn kvs_set_bool(m: &mut Machine) {
    let (_this, _sel, v, key): (Id, Sel, bool, Id) = m.args();
    kvs_set_number(m, key, NumberData::Bool(v));
}

fn kvs_remove(m: &mut Machine) {
    let (_this, _sel, key): (Id, Sel, Id) = m.args();
    kvs_set(m, key, NIL);
}

fn kvs_dictionary_representation(m: &mut Machine) {
    let d = kvs_dict(m);
    let c = objc::msg(m, d, "copy", &[]);
    let r = objc::autorelease(m, c);
    m.ret_u32(r);
}

fn kvs_synchronize(m: &mut Machine) {
    let name = kvs_domain(m);
    kvs_dict(m);
    let r = synchronize_domain(m, &name);
    m.ret_bool(r);
}

pub const KVS_CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSUbiquitousKeyValueStore",
    superclass: Some("NSObject"),
    class_methods: &[("defaultStore", kvs_default_store)],
    instance_methods: &[
        ("objectForKey:", kvs_object),
        ("stringForKey:", kvs_string),
        ("arrayForKey:", kvs_array),
        ("dictionaryForKey:", kvs_dictionary),
        ("dataForKey:", kvs_data),
        ("longLongForKey:", kvs_long_long),
        ("doubleForKey:", kvs_double),
        ("boolForKey:", kvs_bool),
        ("setObject:forKey:", kvs_set_object),
        ("setString:forKey:", kvs_set_object),
        ("setArray:forKey:", kvs_set_object),
        ("setDictionary:forKey:", kvs_set_object),
        ("setData:forKey:", kvs_set_object),
        ("setLongLong:forKey:", kvs_set_long_long),
        ("setDouble:forKey:", kvs_set_double),
        ("setBool:forKey:", kvs_set_bool),
        ("removeObjectForKey:", kvs_remove),
        ("dictionaryRepresentation", kvs_dictionary_representation),
        ("synchronize", kvs_synchronize),
    ],
}];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSUserDefaults",
    superclass: Some("NSObject"),
    class_methods: &[("standardUserDefaults", standard)],
    instance_methods: &[
        ("init", init_defaults),
        ("initWithSuiteName:", init_with_suite_name),
        ("dealloc", defaults_dealloc),
        ("objectForKey:", object_for_key),
        ("valueForKey:", object_for_key),
        ("stringForKey:", string_for_key),
        ("arrayForKey:", array_for_key),
        ("stringArrayForKey:", string_array_for_key),
        ("URLForKey:", url_for_key),
        ("setURL:forKey:", set_url_for_key),
        ("dictionaryForKey:", dictionary_for_key),
        ("dataForKey:", data_for_key),
        ("integerForKey:", integer_for_key),
        ("boolForKey:", bool_for_key),
        ("floatForKey:", float_for_key),
        ("doubleForKey:", double_for_key),
        ("setObject:forKey:", set_object_for_key),
        ("setValue:forKey:", set_object_for_key),
        ("setInteger:forKey:", set_integer),
        ("setBool:forKey:", set_bool),
        ("setFloat:forKey:", set_float),
        ("setDouble:forKey:", set_double),
        ("removeObjectForKey:", remove_object_for_key),
        ("registerDefaults:", register_defaults),
        ("synchronize", synchronize_m),
        ("dictionaryRepresentation", dictionary_representation),
        ("persistentDomainForName:", persistent_domain_for_name),
        ("setPersistentDomain:forName:", set_persistent_domain),
        ("removePersistentDomainForName:", remove_persistent_domain),
    ],
}];
