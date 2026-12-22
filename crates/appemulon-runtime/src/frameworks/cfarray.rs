use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::foundation::array::ItemCallbacks;
use crate::objc::alloc_object;
use crate::objc::ClassTemplate;
use crate::objc::Class;
use crate::objc::Sel;

fn array_get_count(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    let r = msg(m, a, "count", &[]);
    m.ret_u32(r);
}

fn array_get_value(m: &mut Machine) {
    let (a, i): (Id, u32) = m.args();
    let r = msg(m, a, "objectAtIndex:", &[i]);
    m.ret_u32(r);
}

fn array_apply_function(m: &mut Machine) {
    let (a, loc, len, f, ctx): (Id, u32, u32, GuestPtr, GuestPtr) = m.args();
    if f == 0 {
        return;
    }
    let items = crate::foundation::array::items_of(m, a);
    let end = loc.saturating_add(len) as usize;
    if end > items.len() {
        m.crash(&format!("CFArrayApplyFunction range {loc}+{len} is beyond the array count {}", items.len()));
    }
    for v in items[loc as usize..end].iter().copied() {
        m.call_guest(f, &[v, ctx]);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFArrayGetCount", array_get_count),
    ("_CFArrayGetValueAtIndex", array_get_value),
    ("_CFArrayApplyFunction", array_apply_function),
    ("_CFArrayCreate", array_create),
    ("_CFArrayCreateMutable", array_create_mutable),
    ("_CFArrayCreateMutableCopy", array_create_mutable_copy),
    ("_CFArrayAppendValue", array_append),
    ("_CFArrayAppendArray", array_append_array),
    ("_CFArrayRemoveAllValues", array_remove_all),
    ("_CFArrayRemoveValueAtIndex", array_remove_at),
    ("_CFArrayInsertValueAtIndex", array_insert_at),
    ("_CFArraySetValueAtIndex", array_set_at),
    ("_CFArraySortValues", array_sort_values),
    ("_CFArrayGetValues", array_get_values),
    ("_CFArrayGetFirstIndexOfValue", array_first_index_of),
    ("_CFArrayGetLastIndexOfValue", array_last_index_of),
    ("_CFArrayContainsValue", array_contains_value),
    ("_CFArrayGetCountOfValue", array_count_of_value),
    ("_CFArrayReplaceValues", array_replace_values),
];

#[derive(serde::Serialize, serde::Deserialize)]
pub struct RawArray(pub Vec<u32>);

fn type_retain(m: &mut Machine) {
    let (_alloc, v): (GuestPtr, Id) = m.args();
    let r = objc::retain(m, v);
    m.ret_u32(r);
}

fn type_release(m: &mut Machine) {
    let (_alloc, v): (GuestPtr, Id) = m.args();
    objc::release(m, v);
}

fn type_description(m: &mut Machine) {
    let (v,): (Id,) = m.args();
    let d = msg(m, v, "description", &[]);
    let r = msg(m, d, "copy", &[]);
    m.ret_u32(r);
}

fn type_equal(m: &mut Machine) {
    let (a, b): (Id, Id) = m.args();
    let r = a == b || (a != NIL && b != NIL && msg(m, a, "isEqual:", &[b]) & 0xff != 0);
    m.ret_bool(r);
}

pub(crate) fn type_array_callbacks(m: &mut Machine) -> GuestPtr {
    if m.fw.cf3.type_array_callbacks == 0 {
        let p = m.alloc_static(20);
        let fns = [
            0,
            crate::dyld::host_fn_trampoline(m, "kCFTypeArrayCallBacks.retain", type_retain),
            crate::dyld::host_fn_trampoline(m, "kCFTypeArrayCallBacks.release", type_release),
            crate::dyld::host_fn_trampoline(m, "kCFTypeArrayCallBacks.copyDescription", type_description),
            crate::dyld::host_fn_trampoline(m, "kCFTypeArrayCallBacks.equal", type_equal),
        ];
        for (i, f) in fns.iter().enumerate() {
            m.mem_mut().write_u32(p + i as u32 * 4, *f);
        }
        m.fw.cf3.type_array_callbacks = p;
    }
    m.fw.cf3.type_array_callbacks
}

fn read_callbacks(m: &Machine, cb: GuestPtr) -> ItemCallbacks {
    ItemCallbacks { retain: m.mem().read_u32(cb + 4), release: m.mem().read_u32(cb + 8), equal: m.mem().read_u32(cb + 16) }
}

enum ArrayKind {
    Objects(Option<ItemCallbacks>),
    Raw,
}

fn array_kind(m: &mut Machine, cb: GuestPtr) -> ArrayKind {
    if cb == 0 {
        return ArrayKind::Raw;
    }
    let tcb = type_array_callbacks(m);
    let version = m.mem().read_u32(cb);
    if version != 0 {
        m.crash(&format!("CFArrayCallBacks version {version} is not implemented yet"));
    }
    let custom = read_callbacks(m, cb);
    if cb == tcb || custom == read_callbacks(m, tcb) {
        return ArrayKind::Objects(None);
    }
    ArrayKind::Objects(Some(custom))
}

fn new_raw(m: &mut Machine, items: Vec<u32>) -> Id {
    let cls = raw_class(m);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, RawArray(items));
    o
}

pub(crate) fn raw_class(m: &mut Machine) -> Class {
    objc::class_named(m, "__CFRawArray")
}

fn array_create(m: &mut Machine) {
    let (_alloc, values, n, cb): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let items: Vec<u32> = (0..n.max(0) as u32).map(|i| m.mem().read_u32(values + i * 4)).collect();
    let r = match array_kind(m, cb) {
        ArrayKind::Objects(None) => crate::foundation::array::new_array(m, &items),
        ArrayKind::Objects(Some(c)) => crate::foundation::array::new_array_with_callbacks(m, false, &items, c),
        ArrayKind::Raw => new_raw(m, items),
    };
    m.ret_u32(r);
}

fn array_create_mutable(m: &mut Machine) {
    let (_alloc, _cap, cb): (GuestPtr, i32, GuestPtr) = m.args();
    let r = match array_kind(m, cb) {
        ArrayKind::Objects(None) => crate::foundation::array::new_mutable_array(m, &[]),
        ArrayKind::Objects(Some(c)) => crate::foundation::array::new_array_with_callbacks(m, true, &[], c),
        ArrayKind::Raw => new_raw(m, Vec::new()),
    };
    m.ret_u32(r);
}

fn array_append(m: &mut Machine) {
    let (a, v): (Id, u32) = m.args();
    msg(m, a, "addObject:", &[v]);
}

fn array_append_array(m: &mut Machine) {
    let (a, other, loc, len): (Id, Id, u32, u32) = m.args();
    for i in loc..loc + len {
        let v = msg(m, other, "objectAtIndex:", &[i]);
        msg(m, a, "addObject:", &[v]);
    }
}

fn array_remove_all(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    msg(m, a, "removeAllObjects", &[]);
}

fn array_remove_at(m: &mut Machine) {
    let (a, i): (Id, u32) = m.args();
    msg(m, a, "removeObjectAtIndex:", &[i]);
}

fn array_insert_at(m: &mut Machine) {
    let (a, i, v): (Id, u32, u32) = m.args();
    msg(m, a, "insertObject:atIndex:", &[v, i]);
}

fn array_set_at(m: &mut Machine) {
    let (a, i, v): (Id, u32, u32) = m.args();
    let n = msg(m, a, "count", &[]);
    if i == n {
        msg(m, a, "addObject:", &[v]);
    } else {
        msg(m, a, "replaceObjectAtIndex:withObject:", &[i, v]);
    }
}

fn array_create_mutable_copy(m: &mut Machine) {
    let (_alloc, _cap, a): (GuestPtr, i32, Id) = m.args();
    let r = msg(m, a, "mutableCopy", &[]);
    m.ret_u32(r);
}

fn raw_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = raw(m, this).0.len() as u32;
    m.ret_u32(r);
}

fn raw_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let Some(v) = raw(m, this).0.get(i as usize).copied() else {
        objc::raise_exception(m, "NSRangeException", "CFArrayGetValueAtIndex: index out of bounds");
    };
    m.ret_u32(v);
}

fn raw_add(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    raw(m, this).0.push(v);
}

fn raw_insert(m: &mut Machine) {
    let (this, _sel, v, i): (Id, Sel, u32, u32) = m.args();
    if i as usize > raw(m, this).0.len() {
        objc::raise_exception(m, "NSRangeException", "CFArrayInsertValueAtIndex: index out of bounds");
    }
    raw(m, this).0.insert(i as usize, v);
}

fn raw_replace(m: &mut Machine) {
    let (this, _sel, i, v): (Id, Sel, u32, u32) = m.args();
    let Some(slot) = raw(m, this).0.get_mut(i as usize) else {
        objc::raise_exception(m, "NSRangeException", "CFArraySetValueAtIndex: index out of bounds");
    };
    *slot = v;
}

fn raw_remove_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    if i as usize >= raw(m, this).0.len() {
        objc::raise_exception(m, "NSRangeException", "CFArrayRemoveValueAtIndex: index out of bounds");
    }
    raw(m, this).0.remove(i as usize);
}

fn raw_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    raw(m, this).0.clear();
}

fn raw_mutable_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = raw(m, this).0.clone();
    let o = new_raw(m, items);
    m.ret_u32(o);
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFTypeArrayCallBacks", type_array_callbacks),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "__CFRawArray",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("count", raw_count),
            ("objectAtIndex:", raw_at),
            ("addObject:", raw_add),
            ("insertObject:atIndex:", raw_insert),
            ("replaceObjectAtIndex:withObject:", raw_replace),
            ("removeObjectAtIndex:", raw_remove_at),
            ("removeAllObjects", raw_remove_all),
            ("mutableCopy", raw_mutable_copy),
        ],
    },
];

fn array_sort_values(m: &mut Machine) {
    let (arr, loc, len, cmp, ctx): (Id, u32, u32, GuestPtr, GuestPtr) = m.args();
    let items = crate::foundation::array::items_of(m, arr);
    let end = loc as usize + len as usize;
    if end > items.len() {
        objc::raise_exception(m, "NSRangeException", &format!("CFArraySortValues: range {{{loc}, {len}}} beyond bounds {}", items.len()));
    }
    let mut part: Vec<Id> = items[loc as usize..end].to_vec();
    let mut width = 1;
    let n = part.len();
    let mut buf = part.clone();
    while width < n {
        let mut i = 0;
        while i < n {
            let mid = (i + width).min(n);
            let hi = (i + 2 * width).min(n);
            let (mut a, mut b, mut k) = (i, mid, i);
            while a < mid && b < hi {
                let r = m.call_guest(cmp, &[part[a], part[b], ctx]).0 as i32;
                if r <= 0 {
                    buf[k] = part[a];
                    a += 1;
                } else {
                    buf[k] = part[b];
                    b += 1;
                }
                k += 1;
            }
            while a < mid {
                buf[k] = part[a];
                a += 1;
                k += 1;
            }
            while b < hi {
                buf[k] = part[b];
                b += 1;
                k += 1;
            }
            i += 2 * width;
        }
        std::mem::swap(&mut part, &mut buf);
        width *= 2;
    }
    for (i, o) in part.into_iter().enumerate() {
        objc::retain(m, o);
        msg(m, arr, "replaceObjectAtIndex:withObject:", &[loc + i as u32, o]);
        objc::release(m, o);
    }
}

fn array_matches(m: &mut Machine, a: Id, loc: u32, len: u32, v: u32) -> Vec<u32> {
    let items = match super::cfarray::raw_items(m, a) {
        Some(raw) => raw,
        None => crate::foundation::array::items_of(m, a),
    };
    let end = loc.saturating_add(len);
    if end as usize > items.len() {
        objc::raise_exception(m, "NSRangeException", &format!("CFArray range {loc}+{len} is beyond the {} values", items.len()));
    }
    let raw = super::cfarray::raw_items(m, a).is_some();
    let mut out = Vec::new();
    for i in loc..end {
        let x = items[i as usize];
        if if raw { x == v } else { crate::foundation::array::same(m, a, x, v) } {
            out.push(i);
        }
    }
    out
}

fn array_first_index_of(m: &mut Machine) {
    let (a, loc, len, v): (Id, u32, u32, u32) = m.args();
    let r = array_matches(m, a, loc, len, v).first().map(|i| *i as i32).unwrap_or(-1);
    m.ret_i32(r);
}

fn array_last_index_of(m: &mut Machine) {
    let (a, loc, len, v): (Id, u32, u32, u32) = m.args();
    let r = array_matches(m, a, loc, len, v).last().map(|i| *i as i32).unwrap_or(-1);
    m.ret_i32(r);
}

fn array_contains_value(m: &mut Machine) {
    let (a, loc, len, v): (Id, u32, u32, u32) = m.args();
    let r = !array_matches(m, a, loc, len, v).is_empty();
    m.ret_bool(r);
}

fn array_count_of_value(m: &mut Machine) {
    let (a, loc, len, v): (Id, u32, u32, u32) = m.args();
    let r = array_matches(m, a, loc, len, v).len() as u32;
    m.ret_u32(r);
}

fn array_get_values(m: &mut Machine) {
    let (a, loc, len, out): (Id, u32, u32, GuestPtr) = m.args();
    for i in 0..len {
        let v = msg(m, a, "objectAtIndex:", &[loc + i]);
        m.mem_mut().write_u32(out + i * 4, v);
    }
}

fn array_replace_values(m: &mut Machine) {
    let (a, loc, len, values, count): (Id, u32, u32, GuestPtr, u32) = m.args();
    let n = msg(m, a, "count", &[]);
    if loc > n || loc + len > n {
        objc::raise_exception(m, "NSRangeException", "CFArrayReplaceValues: range out of bounds");
    }
    for _ in 0..len {
        msg(m, a, "removeObjectAtIndex:", &[loc]);
    }
    for i in 0..count {
        let v = m.mem().read_u32(values + i * 4);
        msg(m, a, "insertObject:atIndex:", &[v, loc + i]);
    }
}

pub fn raw_items(m: &Machine, a: Id) -> Option<Vec<u32>> {
    m.objc.host::<RawArray>(a).map(|r| r.0.clone())
}

pub fn new_raw_array(m: &mut Machine, items: Vec<u32>) -> Id {
    let cls = raw_class(m);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, RawArray(items));
    o
}

pub(crate) fn raw(m: &mut Machine, this: Id) -> &mut RawArray {
    if m.objc.host::<RawArray>(this).is_none() {
        m.objc.set_host(this, RawArray(Vec::new()));
    }
    m.objc.host_mut::<RawArray>(this).expect("raw array")
}
