use super::number::NumberData;
use crate::objc::{self, isa, msg, Class, Id, Sel, NIL};
use std::collections::HashMap;
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Observer {
    pub target: Id,
    pub observer: Id,
    pub key: String,
    pub options: u32,
    pub context: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    classes: HashMap<Class, Class>,
    setters: Vec<(Class, Sel, String)>,
    pending: Vec<Pending>,
    setter_imp: GuestPtr,
    class_imp: GuestPtr,
    #[serde(default)]
    info_set: HashMap<Id, GuestPtr>,
    #[serde(default)]
    info_objects: HashMap<Id, Id>,
}

pub fn observation_info(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.fw.foundation.kvo.info_set.get(&this).copied() {
        m.ret_u32(p);
        return;
    }
    let observed = m.fw.foundation.observers.iter().any(|o| o.target == this);
    let cached = m.fw.foundation.kvo.info_objects.get(&this).copied();
    let r = match (observed, cached) {
        (true, Some(o)) => o,
        (true, None) => {
            let cls = objc::class_named(m, "NSKeyValueObservationInfo");
            let o = objc::alloc_object(m, cls);
            m.fw.foundation.kvo.info_objects.insert(this, o);
            o
        }
        (false, Some(o)) => {
            m.fw.foundation.kvo.info_objects.remove(&this);
            objc::release(m, o);
            NIL
        }
        (false, None) => NIL,
    };
    m.ret_u32(r);
}

pub fn set_observation_info(m: &mut Machine) {
    let (this, _sel, info): (Id, Sel, GuestPtr) = m.args();
    if info == 0 {
        m.fw.foundation.kvo.info_set.remove(&this);
    } else {
        m.fw.foundation.kvo.info_set.insert(this, info);
    }
}

pub const CLASSES: &[crate::objc::ClassTemplate] = &[crate::objc::ClassTemplate { name: "NSKeyValueObservationInfo", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] }];

#[derive(serde::Serialize, serde::Deserialize)]
struct Pending {
    target: Id,
    key: String,
    changes: Vec<Change>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Change {
    owner: Id,
    observer: Id,
    path: String,
    options: u32,
    context: GuestPtr,
    old: Option<Id>,
}

const NEW: u32 = 1;
const OLD: u32 = 2;
const INITIAL: u32 = 4;
const PRIOR: u32 = 8;

pub const SETTING: u32 = 1;
pub const INSERTION: u32 = 2;
pub const REMOVAL: u32 = 3;
pub const REPLACEMENT: u32 = 4;

#[derive(Clone, Copy)]
pub struct ToMany {
    pub kind: u32,
    pub indexes: Id,
}

enum Phase {
    Initial,
    Prior,
    After,
}

pub fn add(m: &mut Machine, target: Id, observer: Id, key: Id, options: u32, context: GuestPtr) {
    let key = super::string::to_rust(m, key);
    m.fw.foundation.observers.push(Observer {
        target,
        observer,
        key: key.clone(),
        options,
        context,
    });
    hook_path(m, target, &key);
    if options & INITIAL != 0 {
        let c = Change { owner: target, observer, path: key, options, context, old: None };
        deliver(m, &c, Phase::Initial, None);
    }
}

pub fn remove(m: &mut Machine, target: Id, observer: Id, key: Id) {
    let key = super::string::to_rust(m, key);
    m.fw
        .foundation
        .observers
        .retain(|o| !(o.target == target && o.observer == observer && o.key == key));
}

fn path_value(m: &mut Machine, target: Id, path: &str) -> Id {
    let mut cur = target;
    for part in path.split('.') {
        if cur == NIL {
            return NIL;
        }
        cur = value_for_key_default(m, cur, part);
    }
    cur
}

fn null_if_nil(m: &mut Machine, v: Id) -> Id {
    if v != NIL {
        return v;
    }
    let cls = objc::class_named(m, "NSNull");
    msg(m, cls, "null", &[])
}

fn part(m: &mut Machine, collection: Id, many: ToMany, other: Option<Id>) -> Id {
    if collection == NIL {
        return NIL;
    }
    if many.indexes != NIL {
        return msg(m, collection, "objectsAtIndexes:", &[many.indexes]);
    }
    let r = msg(m, collection, "mutableCopy", &[]);
    if let Some(o) = other.filter(|&o| o != NIL) {
        msg(m, r, "minusSet:", &[o]);
    }
    objc::autorelease(m, r)
}

fn deliver(m: &mut Machine, c: &Change, phase: Phase, many: Option<ToMany>) {
    let kind_key = super::string::get_or_constant(m, "kind");
    let kind = super::number::new_number_autoreleased(m, NumberData::Int(many.map_or(SETTING, |t| t.kind) as i64));
    let mut pairs = vec![(kind_key, kind)];
    if let Some(t) = many.filter(|t| t.indexes != NIL) {
        let ik = super::string::get_or_constant(m, "indexes");
        pairs.push((ik, t.indexes));
    }
    let gives_new = many.is_none_or(|t| t.kind != REMOVAL);
    let gives_old = many.is_none_or(|t| t.kind != INSERTION);
    if c.options & NEW != 0 && gives_new && !matches!(phase, Phase::Prior) {
        let v = path_value(m, c.owner, &c.path);
        let v = match many {
            Some(t) => part(m, v, t, c.old),
            None => null_if_nil(m, v),
        };
        let nk = super::string::get_or_constant(m, "new");
        pairs.push((nk, v));
    }
    if c.options & OLD != 0 && gives_old {
        if let Some(old) = c.old {
            let v = match many {
                Some(t) => {
                    let now = path_value(m, c.owner, &c.path);
                    part(m, old, t, (!matches!(phase, Phase::Prior)).then_some(now))
                }
                None => null_if_nil(m, old),
            };
            let ok = super::string::get_or_constant(m, "old");
            pairs.push((ok, v));
        }
    }
    if matches!(phase, Phase::Prior) {
        let pk = super::string::get_or_constant(m, "notificationIsPrior");
        let yes = super::number::new_number_autoreleased(m, NumberData::Bool(true));
        pairs.push((pk, yes));
    }
    let change = super::dictionary::new_dict(m, &pairs);
    let change = objc::autorelease(m, change);
    let key_obj = super::string::new_autoreleased(m, &c.path);
    msg(
        m,
        c.observer,
        "observeValueForKeyPath:ofObject:change:context:",
        &[key_obj, c.owner, change, c.context],
    );
}

fn affected(m: &mut Machine, target: Id, key: &str) -> Vec<Change> {
    let wanted: Vec<&str> = key.split('.').collect();
    let candidates: Vec<(Id, Id, String, u32, GuestPtr)> = m
        .fw
        .foundation
        .observers
        .iter()
        .filter(|o| o.key.split('.').any(|c| c == wanted[0]))
        .map(|o| (o.target, o.observer, o.key.clone(), o.options, o.context))
        .collect();
    let mut out = Vec::new();
    for (owner, observer, path, options, context) in candidates {
        let comps: Vec<&str> = path.split('.').collect();
        let hit = (0..comps.len()).filter(|&i| comps[i..].starts_with(&wanted)).any(|i| {
            if i == 0 {
                owner == target
            } else {
                path_value(m, owner, &comps[..i].join(".")) == target
            }
        });
        if hit {
            out.push(Change { owner, observer, path: path.clone(), options, context, old: None });
        }
    }
    out
}

pub fn will_change(m: &mut Machine, target: Id, key: &str) {
    will_change_many(m, target, key, None);
}

pub fn will_change_many(m: &mut Machine, target: Id, key: &str, many: Option<ToMany>) {
    let mut changes = affected(m, target, key);
    for c in changes.iter_mut() {
        if c.options & (OLD | PRIOR) != 0 || many.is_some() {
            let v = path_value(m, c.owner, &c.path);
            let v = if many.is_some() && v != NIL { msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
            c.old = Some(v);
        }
        if c.options & PRIOR != 0 {
            let prior = c.clone();
            deliver(m, &prior, Phase::Prior, many);
        }
    }
    m.fw.foundation.kvo.pending.push(Pending { target, key: key.to_string(), changes });
}

pub fn did_change(m: &mut Machine, target: Id, key: &str) {
    did_change_many(m, target, key, None);
}

pub fn did_change_many(m: &mut Machine, target: Id, key: &str, many: Option<ToMany>) {
    let pending = &mut m.fw.foundation.kvo.pending;
    let changes = match pending.iter().rposition(|p| p.target == target && p.key == key) {
        Some(i) => pending.remove(i).changes,
        None => affected(m, target, key),
    };
    for c in changes {
        hook_path(m, c.owner, &c.path);
        deliver(m, &c, Phase::After, many);
        if let Some(old) = c.old {
            objc::release(m, old);
        }
    }
}

pub fn notify(m: &mut Machine, target: Id, key: Id) {
    let k = super::string::to_rust(m, key);
    did_change(m, target, &k);
}

pub fn will_notify(m: &mut Machine, target: Id, key: Id) {
    let k = super::string::to_rust(m, key);
    will_change(m, target, &k);
}

fn hook_path(m: &mut Machine, owner: Id, path: &str) {
    let parts: Vec<&str> = path.split('.').collect();
    let mut cur = owner;
    for (i, part) in parts.iter().enumerate() {
        if cur == NIL {
            return;
        }
        hook(m, cur, part);
        if i + 1 < parts.len() {
            cur = value_for_key_default(m, cur, part);
        }
    }
}

pub fn visible_class(m: &Machine, cls: Class) -> Class {
    if m.fw.foundation.kvo.classes.values().any(|&c| c == cls) {
        m.objc.superclass_of(cls)
    } else {
        cls
    }
}

fn hooked(m: &Machine, cls: Class, sel: Sel) -> bool {
    m.fw.foundation.kvo.setters.iter().any(|(c, s, _)| *c == cls && *s == sel)
}

fn automatically_notifies(m: &mut Machine, cls: Class, key: &str) -> bool {
    let k = super::string::new_autoreleased(m, key);
    let s = objc::sel(m, "automaticallyNotifiesObserversForKey:");
    let meta = m.objc.metaclass_of(cls);
    if m.objc.lookup_imp(meta, s).is_none() {
        return true;
    }
    objc::msg_send(m, cls, s, &[k]).0 & 0xff != 0
}

fn notifying_class(m: &mut Machine, original: Class) -> Class {
    if let Some(&c) = m.fw.foundation.kvo.classes.get(&original) {
        return c;
    }
    if m.fw.foundation.kvo.class_imp == 0 {
        m.fw.foundation.kvo.class_imp = crate::dyld::host_fn_trampoline(m, "-[NSKVONotifying class]", notifying_class_m);
        m.fw.foundation.kvo.setter_imp = crate::dyld::host_fn_trampoline(m, "-[NSKVONotifying setter]", notifying_setter);
    }
    let name = format!("NSKVONotifying_{}", m.objc.class_name(original));
    let cls = objc::allocate_class_pair(m, original, &name);
    objc::register_class_pair(m, cls);
    let meta = m.objc.metaclass_of(cls);
    for c in [cls, meta] {
        if let Some(info) = m.objc.classes.get_mut(&c) {
            info.initialized = true;
        }
    }
    let s = objc::sel(m, "class");
    let imp = m.fw.foundation.kvo.class_imp;
    let handle = objc::alloc_method_handle(m, s, imp);
    if let Some(info) = m.objc.classes.get_mut(&cls) {
        info.methods.insert(s, objc::Method { imp, handle });
    }
    m.fw.foundation.kvo.classes.insert(original, cls);
    cls
}

fn hook(m: &mut Machine, obj: Id, key: &str) {
    let cls = isa(m, obj);
    let original = visible_class(m, cls);
    if m.objc.classes.get(&original).is_none_or(|c| c.host || c.is_meta) {
        return;
    }
    let s = objc::sel(m, &format!("set{}:", capitalized(key)));
    let Some(orig_method) = m.objc.find_method(original, s) else {
        return;
    };
    let notifying = notifying_class(m, original);
    if !hooked(m, notifying, s) {
        if !automatically_notifies(m, original, key) {
            return;
        }
        let imp = m.fw.foundation.kvo.setter_imp;
        let handle = objc::alloc_method_handle(m, s, imp);
        let types = m.mem().read_u32(orig_method.handle + 4);
        m.mem_mut().write_u32(handle + 4, types);
        if let Some(info) = m.objc.classes.get_mut(&notifying) {
            info.methods.insert(s, objc::Method { imp, handle });
        }
        m.fw.foundation.kvo.setters.push((notifying, s, key.to_string()));
    }
    if cls != notifying {
        m.mem_mut().write_u32(obj, notifying);
    }
    objc::invalidate_caches(m);
}

fn notifying_class_m(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let cls = isa(m, this);
    let r = visible_class(m, cls);
    m.ret_u32(r);
}

fn notifying_setter(m: &mut Machine) {
    let this = m.cpu.reg(0);
    let sel = m.cpu.reg(1);
    let sp = m.cpu.reg(13);
    let mut args = vec![this, sel, m.cpu.reg(2), m.cpu.reg(3)];
    for i in 0..4 {
        args.push(m.mem().read_u32(sp + i * 4));
    }
    let cls = isa(m, this);
    let key = m.fw.foundation.kvo.setters.iter().find(|(c, s, _)| *c == cls && *s == sel).map(|(_, _, k)| k.clone());
    let original = visible_class(m, cls);
    let Some(imp) = m.objc.lookup_imp(original, sel) else {
        let name = objc::sel_name(m, sel);
        m.crash(&format!("KVO setter {name} has no implementation in {}", m.objc.class_name(original)));
    };
    if let Some(k) = &key {
        will_change(m, this, k);
    }
    let (lo, hi) = objc::call_imp(m, imp, &args);
    if let Some(k) = &key {
        did_change(m, this, k);
    }
    m.ret_u64((hi as u64) << 32 | lo as u64);
}

fn method_return_type(m: &mut Machine, cls: u32, sel: u32) -> Option<u8> {
    let meth = m.objc.find_method(cls, sel)?;
    let types = m.mem().read_u32(meth.handle + 4);
    let raw = if types == 0 {
        let name = objc::sel_name(m, sel);
        super::invocation::host_types(m, cls, &name).into_bytes()
    } else {
        m.mem().cstr(types).into_bytes()
    };
    raw.into_iter().find(|c| !b"rnNoORV".contains(c))
}

fn box_scalar(m: &mut Machine, t: u8, lo: u32, hi: u32) -> Id {
    let n = match t {
        b'c' => NumberData::Int(lo as i8 as i64),
        b'C' => NumberData::UInt(lo as u8 as u64),
        b'B' => NumberData::Bool(lo & 0xff != 0),
        b's' => NumberData::Int(lo as i16 as i64),
        b'S' => NumberData::UInt(lo as u16 as u64),
        b'i' | b'l' => NumberData::Int(lo as i32 as i64),
        b'I' | b'L' => NumberData::UInt(lo as u64),
        b'q' => NumberData::Int(((hi as u64) << 32 | lo as u64) as i64),
        b'Q' => NumberData::UInt((hi as u64) << 32 | lo as u64),
        b'f' => NumberData::Float(f32::from_bits(lo)),
        b'd' => NumberData::Double(f64::from_bits((hi as u64) << 32 | lo as u64)),
        _ => return lo,
    };
    super::number::new_number_autoreleased(m, n)
}

fn capitalized(key: &str) -> String {
    let mut c = key.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub(super) fn find_ivar(m: &Machine, mut cls: u32, names: &[String]) -> Option<(u32, String)> {
    while cls != 0 {
        let info = m.objc.classes.get(&cls)?;
        for iv in &info.ivars {
            if names.contains(&iv.name) && iv.offset_ptr != 0 {
                return Some((m.mem().read_u32(iv.offset_ptr), iv.name.clone()));
            }
        }
        cls = info.superclass;
    }
    None
}

fn ivar_type(m: &Machine, mut cls: u32, name: &str) -> u8 {
    while cls != 0 {
        let Some(info) = m.objc.classes.get(&cls) else {
            return b'@';
        };
        if let Some(iv) = info.ivars.iter().find(|i| i.name == name) {
            let tp = m.mem().read_u32(iv.handle + 8);
            return if tp == 0 { b'@' } else { m.mem().read_u8(tp) };
        }
        cls = info.superclass;
    }
    b'@'
}

pub fn value_for_key_default(m: &mut Machine, this: Id, key: &str) -> Id {
    let cls = isa(m, this);
    for getter in [key.to_string(), format!("is{}", capitalized(key))] {
        let s = objc::sel(m, &getter);
        if m.objc.lookup_imp(cls, s).is_some() {
            let t = method_return_type(m, cls, s).unwrap_or(b'@');
            let (lo, hi) = objc::msg_send(m, this, s, &[]);
            return if t == b'@' || t == b'#' { lo } else { box_scalar(m, t, lo, hi) };
        }
    }
    let names = vec![format!("_{key}"), key.to_string()];
    if let Some((off, name)) = find_ivar(m, cls, &names) {
        let t = ivar_type(m, cls, &name);
        let lo = m.mem().read_u32(this + off);
        let hi = if matches!(t, b'q' | b'Q' | b'd') { m.mem().read_u32(this + off + 4) } else { 0 };
        let lo = match t {
            b'c' | b'C' | b'B' => m.mem().read_u8(this + off) as u32,
            b's' | b'S' => m.mem().read_u16(this + off) as u32,
            _ => lo,
        };
        return if t == b'@' { lo } else { box_scalar(m, t, lo, hi) };
    }
    let k = super::string::new_autoreleased(m, key);
    msg(m, this, "valueForUndefinedKey:", &[k])
}

pub fn value_for_key(m: &mut Machine, this: Id, key: Id) -> Id {
    let k = super::string::to_rust(m, key);
    value_for_key_default(m, this, &k)
}

fn unbox_words(m: &mut Machine, t: u8, value: Id) -> Vec<u32> {
    let n = super::number::number_of(m, value).unwrap_or(NumberData::Int(0));
    match t {
        b'f' => vec![(n.as_f64() as f32).to_bits()],
        b'd' => {
            let b = n.as_f64().to_bits();
            vec![b as u32, (b >> 32) as u32]
        }
        b'q' | b'Q' => {
            let v = n.as_i64() as u64;
            vec![v as u32, (v >> 32) as u32]
        }
        _ => vec![n.as_i64() as u32],
    }
}

pub fn set_value_for_key(m: &mut Machine, this: Id, value: Id, key: Id) {
    let k = super::string::to_rust(m, key);
    let cls = isa(m, this);
    let setter = format!("set{}:", capitalized(&k));
    let s = objc::sel(m, &setter);
    if let Some(meth) = m.objc.find_method(cls, s) {
        let types = m.mem().read_u32(meth.handle + 4);
        let arg_type = if types == 0 {
            b'@'
        } else {
            let t = m.mem().cstr(types);
            let mut parts = t
                .split(|c: char| c.is_ascii_digit())
                .filter(|p| !p.is_empty());
            parts.nth(3).and_then(|p| p.bytes().next()).unwrap_or(b'@')
        };
        let words = if arg_type == b'@' { vec![value] } else { unbox_words(m, arg_type, value) };
        let automatic = hooked(m, cls, s);
        if !automatic {
            will_change(m, this, &k);
        }
        objc::msg_send(m, this, s, &words);
        if !automatic {
            did_change(m, this, &k);
        }
        return;
    }
    let names = vec![format!("_{k}"), k.clone()];
    if let Some((off, name)) = find_ivar(m, cls, &names) {
        let t = ivar_type(m, cls, &name);
        will_change(m, this, &k);
        if t == b'@' {
            let old = m.mem().read_u32(this + off);
            let new = objc::retain(m, value);
            m.mem_mut().write_u32(this + off, new);
            objc::release(m, old);
        } else {
            let words = unbox_words(m, t, value);
            for (i, w) in words.iter().enumerate() {
                m.mem_mut().write_u32(this + off + i as u32 * 4, *w);
            }
        }
        did_change(m, this, &k);
        return;
    }
    msg(m, this, "setValue:forUndefinedKey:", &[value, key]);
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    const GET: &[u16] = &[0x6840, 0x4770];
    const SET: &[u16] = &[0x6042, 0x4770];
    const OBSERVE: &[u16] = &[0x9900, 0x6041, 0x6882, 0x3201, 0x6082, 0x4770];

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
            let s = crate::objc::sel(&mut b.m, sel);
            let t = b.cstr(types);
            b.call_u32("_class_addMethod", &[cls, s, imp, t]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
    }

    fn change_value(b: &mut Bench, observer: u32, key: &str) -> u32 {
        let change = b.read_u32(observer + 4);
        let k = b.string(key);
        b.msg(change, "objectForKey:", &[k])
    }

    #[test]
    fn direct_setters_notify_key_path_observers_with_old_and_new_values() {
        let mut b = Bench::new();
        class(&mut b, "BenchKvoScore", &["_score"], &[("score", "@8@0:4", GET), ("setScore:", "v12@0:4@8", SET)]);
        class(&mut b, "BenchKvoOwner", &["_holder"], &[("holder", "@8@0:4", GET), ("setHolder:", "v12@0:4@8", SET)]);
        class(&mut b, "BenchKvoWatcher", &["_change", "_count"], &[("observeValueForKeyPath:ofObject:change:context:", "v24@0:4@8@12@16^v20", OBSERVE)]);
        let first = b.class_msg("BenchKvoScore", "new", &[]);
        let owner = b.class_msg("BenchKvoOwner", "new", &[]);
        let watcher = b.class_msg("BenchKvoWatcher", "new", &[]);
        b.msg(owner, "setHolder:", &[first]);
        let path = b.string("holder.score");
        b.msg(owner, "addObserver:forKeyPath:options:context:", &[watcher, path, 3, 0]);
        let owner_name = b.cstr("BenchKvoOwner");
        let owner_class = b.call_u32("_objc_getClass", &[owner_name]);
        assert_eq!(b.msg(owner, "class", &[]), owner_class);
        assert_ne!(b.call_u32("_object_getClass", &[owner]), owner_class);

        let five = b.class_msg("NSNumber", "numberWithInt:", &[5]);
        b.msg(first, "setScore:", &[five]);
        assert_eq!(b.read_u32(watcher + 8), 1);
        let new = change_value(&mut b, watcher, "new");
        assert_eq!(b.msg(new, "intValue", &[]), 5);
        let null = b.class_msg("NSNull", "null", &[]);
        assert_eq!(change_value(&mut b, watcher, "old"), null);

        let second = b.class_msg("BenchKvoScore", "new", &[]);
        b.msg(owner, "setHolder:", &[second]);
        assert_eq!(b.read_u32(watcher + 8), 2);
        let old = change_value(&mut b, watcher, "old");
        assert_eq!(b.msg(old, "intValue", &[]), 5);
        assert_eq!(change_value(&mut b, watcher, "new"), null);

        let seven = b.class_msg("NSNumber", "numberWithInt:", &[7]);
        b.msg(second, "setScore:", &[seven]);
        assert_eq!(b.read_u32(watcher + 8), 3);
        let new = change_value(&mut b, watcher, "new");
        assert_eq!(b.msg(new, "intValue", &[]), 7);

        let key = b.string("holder");
        b.msg(owner, "setValue:forKey:", &[first, key]);
        assert_eq!(b.read_u32(watcher + 8), 4);
    }

    #[test]
    fn observation_info_exists_only_while_observed() {
        let mut b = Bench::new();
        class(&mut b, "BenchKvoInfoScore", &["_score"], &[("score", "@8@0:4", GET), ("setScore:", "v12@0:4@8", SET)]);
        class(&mut b, "BenchKvoInfoWatcher", &["_change", "_count"], &[("observeValueForKeyPath:ofObject:change:context:", "v24@0:4@8@12@16^v20", OBSERVE)]);
        let score = b.class_msg("BenchKvoInfoScore", "new", &[]);
        let watcher = b.class_msg("BenchKvoInfoWatcher", "new", &[]);
        assert_eq!(b.msg(score, "observationInfo", &[]), 0);
        let key = b.string("score");
        b.msg(score, "addObserver:forKeyPath:options:context:", &[watcher, key, 1, 0]);
        let info = b.msg(score, "observationInfo", &[]);
        assert_ne!(info, 0);
        assert_eq!(b.msg(score, "observationInfo", &[]), info);
        b.msg(score, "removeObserver:forKeyPath:", &[watcher, key]);
        assert_eq!(b.msg(score, "observationInfo", &[]), 0);
        b.msg(score, "setObservationInfo:", &[0x1234]);
        assert_eq!(b.msg(score, "observationInfo", &[]), 0x1234);
    }

    #[test]
    fn to_many_changes_report_their_kind_indexes_and_objects() {
        let mut b = Bench::new();
        class(&mut b, "BenchKvoBag", &["_items"], &[("items", "@8@0:4", GET), ("setItems:", "v12@0:4@8", SET)]);
        class(&mut b, "BenchKvoBagWatcher", &["_change", "_count"], &[("observeValueForKeyPath:ofObject:change:context:", "v24@0:4@8@12@16^v20", OBSERVE)]);
        let bag = b.class_msg("BenchKvoBag", "new", &[]);
        let watcher = b.class_msg("BenchKvoBagWatcher", "new", &[]);
        let (x, y) = (b.string("x"), b.string("y"));
        let list = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(list, "addObject:", &[x]);
        b.msg(list, "addObject:", &[y]);
        b.msg(bag, "setItems:", &[list]);
        let key = b.string("items");
        b.msg(bag, "addObserver:forKeyPath:options:context:", &[watcher, key, 3, 0]);

        let at = b.class_msg("NSIndexSet", "indexSetWithIndex:", &[1]);
        b.msg(bag, "willChange:valuesAtIndexes:forKey:", &[3, at, key]);
        b.msg(list, "removeObjectAtIndex:", &[1]);
        b.msg(bag, "didChange:valuesAtIndexes:forKey:", &[3, at, key]);
        assert_eq!(b.read_u32(watcher + 8), 1);
        let kind = change_value(&mut b, watcher, "kind");
        assert_eq!(b.msg(kind, "intValue", &[]), 3);
        assert_eq!(change_value(&mut b, watcher, "indexes"), at);
        assert_eq!(change_value(&mut b, watcher, "new"), 0);
        let old = change_value(&mut b, watcher, "old");
        assert_eq!(b.msg(old, "count", &[]), 1);
        assert_eq!(b.msg(old, "objectAtIndex:", &[0]), y);

        let tags = b.class_msg("NSMutableSet", "set", &[]);
        b.msg(tags, "addObject:", &[x]);
        b.msg(bag, "setItems:", &[tags]);
        let added = b.class_msg("NSSet", "setWithObject:", &[y]);
        b.msg(bag, "willChangeValueForKey:withSetMutation:usingObjects:", &[key, 1, added]);
        b.msg(tags, "addObject:", &[y]);
        b.msg(bag, "didChangeValueForKey:withSetMutation:usingObjects:", &[key, 1, added]);
        assert_eq!(b.read_u32(watcher + 8), 3);
        let kind = change_value(&mut b, watcher, "kind");
        assert_eq!(b.msg(kind, "intValue", &[]), 2);
        let new = change_value(&mut b, watcher, "new");
        assert_eq!(b.msg(new, "count", &[]), 1);
        assert_ne!(b.msg(new, "containsObject:", &[y]) & 0xff, 0);
        assert_eq!(change_value(&mut b, watcher, "old"), 0);
    }
}
