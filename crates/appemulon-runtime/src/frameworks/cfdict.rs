use crate::objc::{self, alloc_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum Callbacks {
    Object,
    CopyString,
    Guest { retain: GuestPtr, release: GuestPtr, equal: GuestPtr },
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CustomDict {
    entries: Vec<(u32, u32)>,
    keys: Callbacks,
    values: Callbacks,
}

fn callbacks(m: &Machine, p: GuestPtr, key_side: bool) -> Callbacks {
    let f = &m.fw.cf;
    if key_side && p == f.copy_string_key_callbacks && p != 0 {
        return Callbacks::CopyString;
    }
    if (key_side && p == f.dict_key_callbacks || !key_side && p == f.dict_value_callbacks) && p != 0 {
        return Callbacks::Object;
    }
    if p == 0 {
        return Callbacks::Guest { retain: 0, release: 0, equal: 0 };
    }
    Callbacks::Guest { retain: m.mem().read_u32(p + 4), release: m.mem().read_u32(p + 8), equal: m.mem().read_u32(p + 16) }
}

fn retain_with(m: &mut Machine, cb: Callbacks, v: u32) -> u32 {
    match cb {
        Callbacks::Object => objc::retain(m, v),
        Callbacks::CopyString => msg(m, v, "copy", &[]),
        Callbacks::Guest { retain, .. } => {
            if retain == 0 {
                v
            } else {
                m.call_guest(retain, &[0, v]).0
            }
        }
    }
}

fn release_with(m: &mut Machine, cb: Callbacks, v: u32) {
    match cb {
        Callbacks::Object | Callbacks::CopyString => objc::release(m, v),
        Callbacks::Guest { release, .. } => {
            if release != 0 {
                m.call_guest(release, &[0, v]);
            }
        }
    }
}

fn keys_equal(m: &mut Machine, cb: Callbacks, a: u32, b: u32) -> bool {
    if a == b {
        return true;
    }
    match cb {
        Callbacks::Object | Callbacks::CopyString => a != NIL && b != NIL && msg(m, a, "isEqual:", &[b]) & 0xff != 0,
        Callbacks::Guest { equal, .. } => equal != 0 && m.call_guest(equal, &[a, b]).0 & 0xff != 0,
    }
}

fn dict(m: &Machine, d: Id) -> (Vec<(u32, u32)>, Callbacks, Callbacks) {
    let x = m.objc.host::<CustomDict>(d).expect("custom dictionary");
    (x.entries.clone(), x.keys, x.values)
}

fn find(m: &mut Machine, d: Id, k: u32) -> Option<usize> {
    let (entries, kcb, _) = dict(m, d);
    entries.iter().position(|(ek, _)| keys_equal(m, kcb, *ek, k))
}

pub fn create(m: &mut Machine, kcb: GuestPtr, vcb: GuestPtr, pairs: &[(u32, u32)]) -> Id {
    let keys = callbacks(m, kcb, true);
    let values = callbacks(m, vcb, false);
    let cls = objc::class_named(m, "__CFCustomDictionary");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CustomDict { entries: Vec::new(), keys, values });
    for (k, v) in pairs {
        set(m, o, *k, *v);
    }
    o
}

fn set(m: &mut Machine, d: Id, k: u32, v: u32) {
    let (_, kcb, vcb) = dict(m, d);
    let nv = retain_with(m, vcb, v);
    match find(m, d, k) {
        Some(i) => {
            let old = std::mem::replace(&mut m.objc.host_mut::<CustomDict>(d).expect("custom dictionary").entries[i].1, nv);
            release_with(m, vcb, old);
        }
        None => {
            let nk = retain_with(m, kcb, k);
            m.objc.host_mut::<CustomDict>(d).expect("custom dictionary").entries.push((nk, nv));
        }
    }
}

fn count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = dict(m, this).0.len() as u32;
    m.ret_u32(r);
}

fn object_for_key(m: &mut Machine) {
    let (this, _sel, k): (Id, Sel, u32) = m.args();
    let r = match find(m, this, k) {
        Some(i) => dict(m, this).0[i].1,
        None => 0,
    };
    m.ret_u32(r);
}

fn set_object_for_key(m: &mut Machine) {
    let (this, _sel, v, k): (Id, Sel, u32, u32) = m.args();
    set(m, this, k, v);
}

fn remove_object_for_key(m: &mut Machine) {
    let (this, _sel, k): (Id, Sel, u32) = m.args();
    if let Some(i) = find(m, this, k) {
        let (ek, ev) = m.objc.host_mut::<CustomDict>(this).expect("custom dictionary").entries.remove(i);
        let (_, kcb, vcb) = dict(m, this);
        release_with(m, kcb, ek);
        release_with(m, vcb, ev);
    }
}

fn remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    release_entries(m, this);
}

fn release_entries(m: &mut Machine, d: Id) {
    let entries = std::mem::take(&mut m.objc.host_mut::<CustomDict>(d).expect("custom dictionary").entries);
    let (_, kcb, vcb) = dict(m, d);
    for (k, v) in entries {
        release_with(m, kcb, k);
        release_with(m, vcb, v);
    }
}

fn all_keys(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let keys: Vec<u32> = dict(m, this).0.iter().map(|e| e.0).collect();
    let r = super::cf3::new_raw_array(m, keys);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn all_values(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let values: Vec<u32> = dict(m, this).0.iter().map(|e| e.1).collect();
    let r = super::cf3::new_raw_array(m, values);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    release_entries(m, this);
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "__CFCustomDictionary",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("count", count),
        ("objectForKey:", object_for_key),
        ("setObject:forKey:", set_object_for_key),
        ("removeObjectForKey:", remove_object_for_key),
        ("removeAllObjects", remove_all),
        ("allKeys", all_keys),
        ("allValues", all_values),
        ("dealloc", dealloc),
    ],
}];

pub fn mutable_copy(m: &mut Machine, d: Id) -> Option<Id> {
    let (entries, keys, values) = {
        let x = m.objc.host::<CustomDict>(d)?;
        (x.entries.clone(), x.keys, x.values)
    };
    let cls = objc::class_named(m, "__CFCustomDictionary");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CustomDict { entries: Vec::new(), keys, values });
    for (k, v) in entries {
        set(m, o, k, v);
    }
    Some(o)
}
