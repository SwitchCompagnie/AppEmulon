use crate::foundation::util::{obj_equal, obj_hash};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const SET_TYPE_ID: u32 = 17;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    type_callbacks: GuestPtr,
    copy_string_callbacks: GuestPtr,
    default_allocator: Id,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Callbacks {
    retain: GuestPtr,
    release: GuestPtr,
    equal: GuestPtr,
    hash: GuestPtr,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CustomSet {
    entries: Vec<(u32, u32)>,
    callbacks: Callbacks,
}

fn cb_retain(m: &mut Machine) {
    let (_alloc, v): (GuestPtr, Id) = m.args();
    let r = objc::retain(m, v);
    m.ret_u32(r);
}

fn cb_copy(m: &mut Machine) {
    let (_alloc, v): (GuestPtr, Id) = m.args();
    let r = msg(m, v, "copy", &[]);
    m.ret_u32(r);
}

fn cb_release(m: &mut Machine) {
    let (_alloc, v): (GuestPtr, Id) = m.args();
    objc::release(m, v);
}

fn cb_description(m: &mut Machine) {
    let (v,): (Id,) = m.args();
    let d = msg(m, v, "description", &[]);
    let r = msg(m, d, "copy", &[]);
    m.ret_u32(r);
}

fn cb_equal(m: &mut Machine) {
    let (a, b): (Id, Id) = m.args();
    let r = obj_equal(m, a, b);
    m.ret_bool(r);
}

fn cb_hash(m: &mut Machine) {
    let (v,): (Id,) = m.args();
    let r = obj_hash(m, v);
    m.ret_u32(r);
}

fn build_callbacks(m: &mut Machine, name: &str, retain: HostFn) -> GuestPtr {
    let p = m.alloc_static(24);
    let fns = [
        0,
        crate::dyld::host_fn_trampoline(m, &format!("{name}.retain"), retain),
        crate::dyld::host_fn_trampoline(m, &format!("{name}.release"), cb_release),
        crate::dyld::host_fn_trampoline(m, &format!("{name}.copyDescription"), cb_description),
        crate::dyld::host_fn_trampoline(m, &format!("{name}.equal"), cb_equal),
        crate::dyld::host_fn_trampoline(m, &format!("{name}.hash"), cb_hash),
    ];
    for (i, f) in fns.iter().enumerate() {
        m.mem_mut().write_u32(p + i as u32 * 4, *f);
    }
    p
}

fn type_callbacks(m: &mut Machine) -> GuestPtr {
    if m.fw.cfset.type_callbacks == 0 {
        m.fw.cfset.type_callbacks = build_callbacks(m, "kCFTypeSetCallBacks", cb_retain);
    }
    m.fw.cfset.type_callbacks
}

fn copy_string_callbacks(m: &mut Machine) -> GuestPtr {
    if m.fw.cfset.copy_string_callbacks == 0 {
        m.fw.cfset.copy_string_callbacks = build_callbacks(m, "kCFCopyStringSetCallBacks", cb_copy);
    }
    m.fw.cfset.copy_string_callbacks
}

fn custom(m: &Machine, s: Id) -> Option<(Vec<(u32, u32)>, Callbacks)> {
    m.objc.host::<CustomSet>(s).map(|x| (x.entries.clone(), x.callbacks))
}

fn read_callbacks(m: &mut Machine, p: GuestPtr) -> Option<Callbacks> {
    if p == 0 {
        return Some(Callbacks { retain: 0, release: 0, equal: 0, hash: 0 });
    }
    if p == type_callbacks(m) {
        return None;
    }
    let version = m.mem().read_u32(p);
    if version != 0 {
        m.crash(&format!("CFSetCallBacks version {version} is not implemented yet"));
    }
    let w: Vec<u32> = (1..6).map(|i| m.mem().read_u32(p + i * 4)).collect();
    Some(Callbacks { retain: w[0], release: w[1], equal: w[3], hash: w[4] })
}

fn hash_of(m: &mut Machine, cb: Callbacks, v: u32) -> u32 {
    if cb.hash == 0 {
        v
    } else {
        m.call_guest(cb.hash, &[v]).0
    }
}

fn equal(m: &mut Machine, cb: Callbacks, a: u32, b: u32) -> bool {
    a == b || (cb.equal != 0 && m.call_guest(cb.equal, &[a, b]).0 & 0xff != 0)
}

fn find(m: &mut Machine, s: Id, v: u32) -> Option<usize> {
    let (entries, cb) = custom(m, s)?;
    let h = hash_of(m, cb, v);
    entries.iter().position(|&(e, eh)| eh == h && equal(m, cb, e, v))
}

fn retain_with(m: &mut Machine, cb: Callbacks, v: u32) -> u32 {
    if cb.retain == 0 {
        v
    } else {
        m.call_guest(cb.retain, &[0, v]).0
    }
}

fn release_with(m: &mut Machine, cb: Callbacks, v: u32) {
    if cb.release != 0 {
        m.call_guest(cb.release, &[0, v]);
    }
}

fn custom_insert(m: &mut Machine, s: Id, v: u32, add: bool, replace: bool) {
    let Some((_, cb)) = custom(m, s) else { return };
    match find(m, s, v) {
        Some(i) => {
            if !replace {
                return;
            }
            let nv = retain_with(m, cb, v);
            let h = hash_of(m, cb, nv);
            let old = std::mem::replace(&mut m.objc.host_mut::<CustomSet>(s).expect("custom set").entries[i], (nv, h));
            release_with(m, cb, old.0);
        }
        None => {
            if !add {
                return;
            }
            let nv = retain_with(m, cb, v);
            let h = hash_of(m, cb, nv);
            m.objc.host_mut::<CustomSet>(s).expect("custom set").entries.push((nv, h));
        }
    }
}

fn custom_remove(m: &mut Machine, s: Id, v: u32) {
    let Some((_, cb)) = custom(m, s) else { return };
    if let Some(i) = find(m, s, v) {
        let (old, _) = m.objc.host_mut::<CustomSet>(s).expect("custom set").entries.remove(i);
        release_with(m, cb, old);
    }
}

fn custom_clear(m: &mut Machine, s: Id) {
    let Some((_, cb)) = custom(m, s) else { return };
    let entries = std::mem::take(&mut m.objc.host_mut::<CustomSet>(s).expect("custom set").entries);
    for (v, _) in entries {
        release_with(m, cb, v);
    }
}

fn new_custom(m: &mut Machine, cb: Callbacks, values: &[u32]) -> Id {
    let cls = objc::class_named(m, "__CFCustomSet");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CustomSet { entries: Vec::new(), callbacks: cb });
    for v in values {
        custom_insert(m, o, *v, true, false);
    }
    o
}

fn new_object_set(m: &mut Machine, values: &[u32], mutable: bool) -> Id {
    let cls = objc::class_named(m, if mutable { "NSMutableSet" } else { "NSSet" });
    crate::foundation::set::new_set_of_class(m, cls, values)
}

fn create_with(m: &mut Machine, cbp: GuestPtr, values: &[u32], mutable: bool) -> Id {
    match read_callbacks(m, cbp) {
        Some(cb) => new_custom(m, cb, values),
        None => new_object_set(m, values, mutable),
    }
}

pub fn values_of(m: &mut Machine, s: Id) -> Vec<u32> {
    match custom(m, s) {
        Some((entries, _)) => entries.iter().map(|e| e.0).collect(),
        None => crate::foundation::set::items_of(m, s),
    }
}

fn lookup(m: &mut Machine, s: Id, v: u32) -> Option<u32> {
    if custom(m, s).is_some() {
        return find(m, s, v).map(|i| m.objc.host::<CustomSet>(s).expect("custom set").entries[i].0);
    }
    if v == NIL {
        return None;
    }
    let r = msg(m, s, "member:", &[v]);
    (r != NIL).then_some(r)
}

fn store(m: &mut Machine, s: Id, v: u32, add: bool, replace: bool) {
    if custom(m, s).is_some() {
        custom_insert(m, s, v, add, replace);
        return;
    }
    if v == NIL {
        return;
    }
    let present = msg(m, s, "member:", &[v]) != NIL;
    if (present && !replace) || (!present && !add) {
        return;
    }
    if present {
        objc::retain(m, v);
        msg(m, s, "removeObject:", &[v]);
        msg(m, s, "addObject:", &[v]);
        objc::release(m, v);
    } else {
        msg(m, s, "addObject:", &[v]);
    }
}

fn set_create(m: &mut Machine) {
    let (_alloc, values, n, cb): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let items: Vec<u32> = (0..n.max(0) as u32).map(|i| m.mem().read_u32(values + i * 4)).collect();
    let r = create_with(m, cb, &items, false);
    m.ret_u32(r);
}

fn set_create_mutable(m: &mut Machine) {
    let (_alloc, _cap, cb): (GuestPtr, i32, GuestPtr) = m.args();
    let r = create_with(m, cb, &[], true);
    m.ret_u32(r);
}

fn copy_of(m: &mut Machine, s: Id, mutable: bool) -> Id {
    if s == NIL {
        m.crash("CFSetCreateCopy called with a NULL set");
    }
    let values = values_of(m, s);
    match custom(m, s) {
        Some((_, cb)) => new_custom(m, cb, &values),
        None => new_object_set(m, &values, mutable),
    }
}

fn set_create_copy(m: &mut Machine) {
    let (_alloc, s): (GuestPtr, Id) = m.args();
    let r = copy_of(m, s, false);
    m.ret_u32(r);
}

fn set_create_mutable_copy(m: &mut Machine) {
    let (_alloc, _cap, s): (GuestPtr, i32, Id) = m.args();
    let r = copy_of(m, s, true);
    m.ret_u32(r);
}

fn set_get_count(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = values_of(m, s).len() as u32;
    m.ret_u32(r);
}

fn set_get_count_of_value(m: &mut Machine) {
    let (s, v): (Id, u32) = m.args();
    let r = lookup(m, s, v).is_some();
    m.ret_u32(u32::from(r));
}

fn set_contains_value(m: &mut Machine) {
    let (s, v): (Id, u32) = m.args();
    let r = lookup(m, s, v).is_some();
    m.ret_bool(r);
}

fn set_get_value(m: &mut Machine) {
    let (s, v): (Id, u32) = m.args();
    let r = lookup(m, s, v).unwrap_or(0);
    m.ret_u32(r);
}

fn set_get_value_if_present(m: &mut Machine) {
    let (s, v, out): (Id, u32, GuestPtr) = m.args();
    let r = lookup(m, s, v);
    if let (Some(x), true) = (r, out != 0) {
        m.mem_mut().write_u32(out, x);
    }
    m.ret_bool(r.is_some());
}

fn set_get_values(m: &mut Machine) {
    let (s, out): (Id, GuestPtr) = m.args();
    if out == 0 {
        return;
    }
    for (i, v) in values_of(m, s).into_iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, v);
    }
}

fn set_apply_function(m: &mut Machine) {
    let (s, f, ctx): (Id, GuestPtr, GuestPtr) = m.args();
    if f == 0 {
        return;
    }
    for v in values_of(m, s) {
        m.call_guest(f, &[v, ctx]);
    }
}

fn set_add_value(m: &mut Machine) {
    let (s, v): (Id, u32) = m.args();
    store(m, s, v, true, false);
}

fn set_set_value(m: &mut Machine) {
    let (s, v): (Id, u32) = m.args();
    store(m, s, v, true, true);
}

fn set_replace_value(m: &mut Machine) {
    let (s, v): (Id, u32) = m.args();
    store(m, s, v, false, true);
}

fn set_remove_value(m: &mut Machine) {
    let (s, v): (Id, u32) = m.args();
    if custom(m, s).is_some() {
        custom_remove(m, s, v);
    } else if v != NIL {
        msg(m, s, "removeObject:", &[v]);
    }
}

fn set_remove_all_values(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if custom(m, s).is_some() {
        custom_clear(m, s);
    } else {
        msg(m, s, "removeAllObjects", &[]);
    }
}

fn set_get_type_id(m: &mut Machine) {
    m.ret_u32(SET_TYPE_ID);
}

fn allocator_get_default(m: &mut Machine) {
    if m.fw.cfset.default_allocator == NIL {
        let cls = objc::class_named(m, "__CFAllocator");
        m.fw.cfset.default_allocator = alloc_object(m, cls);
    }
    let r = m.fw.cfset.default_allocator;
    m.ret_u32(r);
}

fn count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = values_of(m, this).len() as u32;
    m.ret_u32(r);
}

fn member(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    let r = lookup(m, this, v).unwrap_or(0);
    m.ret_u32(r);
}

fn contains_object(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    let r = lookup(m, this, v).is_some();
    m.ret_bool(r);
}

fn add_object(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    custom_insert(m, this, v, true, false);
}

fn remove_object(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    custom_remove(m, this, v);
}

fn remove_all_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    custom_clear(m, this);
}

fn all_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let values = values_of(m, this);
    let r = super::cfarray::new_raw_array(m, values);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn any_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = values_of(m, this).first().copied().unwrap_or(0);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    custom_clear(m, this);
    free_object(m, this);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFSetCreate", set_create),
    ("_CFSetCreateMutable", set_create_mutable),
    ("_CFSetCreateCopy", set_create_copy),
    ("_CFSetCreateMutableCopy", set_create_mutable_copy),
    ("_CFSetGetCount", set_get_count),
    ("_CFSetGetCountOfValue", set_get_count_of_value),
    ("_CFSetContainsValue", set_contains_value),
    ("_CFSetGetValue", set_get_value),
    ("_CFSetGetValueIfPresent", set_get_value_if_present),
    ("_CFSetGetValues", set_get_values),
    ("_CFSetApplyFunction", set_apply_function),
    ("_CFSetAddValue", set_add_value),
    ("_CFSetSetValue", set_set_value),
    ("_CFSetReplaceValue", set_replace_value),
    ("_CFSetRemoveValue", set_remove_value),
    ("_CFSetRemoveAllValues", set_remove_all_values),
    ("_CFSetGetTypeID", set_get_type_id),
    ("_CFAllocatorGetDefault", allocator_get_default),
];

pub const DATA: &[(&str, DataFn)] = &[("_kCFTypeSetCallBacks", type_callbacks), ("_kCFCopyStringSetCallBacks", copy_string_callbacks)];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "__CFCustomSet",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("count", count),
        ("member:", member),
        ("containsObject:", contains_object),
        ("addObject:", add_object),
        ("removeObject:", remove_object),
        ("removeAllObjects", remove_all_objects),
        ("allObjects", all_objects),
        ("anyObject", any_object),
        ("dealloc", dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;
    use crate::Machine;

    fn mod_equal(m: &mut Machine) {
        let (a, b): (u32, u32) = m.args();
        m.ret_bool(a % 10 == b % 10);
    }

    fn mod_hash(m: &mut Machine) {
        let (a,): (u32,) = m.args();
        m.ret_u32(a % 10);
    }

    fn collect(m: &mut Machine) {
        let (v, ctx): (u32, u32) = m.args();
        let n = m.mem().read_u32(ctx);
        m.mem_mut().write_u32(ctx + 4 + n * 4, v);
        m.mem_mut().write_u32(ctx, n + 1);
    }

    fn count_pairs(m: &mut Machine) {
        let (k, v, ctx): (u32, u32, u32) = m.args();
        assert!(k != 0 && v != 0);
        let n = m.mem().read_u32(ctx);
        m.mem_mut().write_u32(ctx, n + 1);
    }

    #[test]
    fn cfset_with_null_callbacks_uses_pointer_identity() {
        let mut b = Bench::new();
        let s = b.call_u32("_CFSetCreateMutable", &[0, 0, 0]);
        b.call("_CFSetAddValue", &[s, 7]);
        b.call("_CFSetAddValue", &[s, 7]);
        b.call("_CFSetAddValue", &[s, 9]);
        assert_eq!(b.call_u32("_CFSetGetCount", &[s]), 2);
        assert_eq!(b.call_u32("_CFSetContainsValue", &[s, 9]) & 0xff, 1);
        assert_eq!(b.call_u32("_CFSetContainsValue", &[s, 8]) & 0xff, 0);
        b.call("_CFSetRemoveValue", &[s, 7]);
        assert_eq!(b.call_u32("_CFSetGetCount", &[s]), 1);
        let out = b.alloc(8);
        b.call("_CFSetGetValues", &[s, out]);
        assert_eq!(b.read_u32(out), 9);
        let copy = b.call_u32("_CFSetCreateMutableCopy", &[0, 0, s]);
        b.call("_CFSetRemoveAllValues", &[s]);
        assert_eq!(b.call_u32("_CFSetGetCount", &[s]), 0);
        assert_eq!(b.call_u32("_CFSetGetCount", &[copy]), 1);
        assert_eq!(b.call_u32("_CFGetTypeID", &[copy]), b.call_u32("_CFSetGetTypeID", &[]));
    }

    #[test]
    fn cfset_honours_custom_equal_and_hash() {
        let mut b = Bench::new();
        let cb = b.alloc(24);
        let eq = crate::dyld::host_fn_trampoline(&mut b.m, "test.equal", mod_equal);
        let h = crate::dyld::host_fn_trampoline(&mut b.m, "test.hash", mod_hash);
        for (i, v) in [0, 0, 0, 0, eq, h].iter().enumerate() {
            b.m.mem_mut().write_u32(cb + i as u32 * 4, *v);
        }
        let values = b.alloc(12);
        for (i, v) in [3u32, 13, 4].iter().enumerate() {
            b.m.mem_mut().write_u32(values + i as u32 * 4, *v);
        }
        let s = b.call_u32("_CFSetCreate", &[0, values, 3, cb]);
        assert_eq!(b.call_u32("_CFSetGetCount", &[s]), 2);
        assert_eq!(b.call_u32("_CFSetGetValue", &[s, 23]), 3);
        let m = b.call_u32("_CFSetCreateMutableCopy", &[0, 0, s]);
        b.call("_CFSetSetValue", &[m, 33]);
        assert_eq!(b.call_u32("_CFSetGetValue", &[m, 3]), 33);
        b.call("_CFSetReplaceValue", &[m, 5]);
        assert_eq!(b.call_u32("_CFSetGetCount", &[m]), 2);
        let ctx = b.alloc(16);
        b.m.mem_mut().fill(ctx, 0, 16);
        let f = crate::dyld::host_fn_trampoline(&mut b.m, "test.collect", collect);
        b.call("_CFSetApplyFunction", &[m, f, ctx]);
        assert_eq!(b.read_u32(ctx), 2);
        let mut seen = vec![b.read_u32(ctx + 4), b.read_u32(ctx + 8)];
        seen.sort();
        assert_eq!(seen, vec![4, 33]);
    }

    #[test]
    fn cfset_with_type_callbacks_is_an_nsset() {
        let mut b = Bench::new();
        let cb = super::type_callbacks(&mut b.m);
        let s = b.call_u32("_CFSetCreateMutable", &[0, 0, cb]);
        let x = b.string("x");
        let x2 = b.string("x");
        b.call("_CFSetAddValue", &[s, x]);
        b.call("_CFSetAddValue", &[s, x2]);
        assert_eq!(b.msg(s, "count", &[]), 1);
        assert_eq!(b.call_u32("_CFSetContainsValue", &[s, x2]) & 0xff, 1);
        assert!(crate::objc::is_kind_of(&b.m, s, "NSSet"));
        let d = b.call_u32("_CFAllocatorGetDefault", &[]);
        assert_ne!(d, 0);
        let p = b.call_u32("_CFAllocatorAllocate", &[d, 16, 0]);
        assert_ne!(p, 0);
        b.call("_CFAllocatorDeallocate", &[d, p]);
    }

    #[test]
    fn cfdictionary_apply_and_mutable_copy() {
        let mut b = Bench::new();
        let d = b.dict(&[("a", "1"), ("b", "2")]);
        let copy = b.call_u32("_CFDictionaryCreateMutableCopy", &[0, 0, d]);
        let k = b.string("c");
        b.call("_CFDictionarySetValue", &[copy, k, k]);
        assert_eq!(b.msg(copy, "count", &[]), 3);
        assert_eq!(b.msg(d, "count", &[]), 2);
        let ctx = b.alloc(32);
        b.m.mem_mut().fill(ctx, 0, 32);
        let g = crate::dyld::host_fn_trampoline(&mut b.m, "test.count_pairs", count_pairs);
        b.call("_CFDictionaryApplyFunction", &[copy, g, ctx]);
        assert_eq!(b.read_u32(ctx), 3);
        let f = crate::dyld::host_fn_trampoline(&mut b.m, "test.collect2", collect);
        let a = crate::foundation::array::new_array(&mut b.m, &[k, k, k]);
        b.m.mem_mut().fill(ctx, 0, 32);
        b.call("_CFArrayApplyFunction", &[a, 1, 2, f, ctx]);
        assert_eq!(b.read_u32(ctx), 2);
    }
}
