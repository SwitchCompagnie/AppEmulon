use super::util::{describe, obj_equal, release_all, retain_all};
use crate::abi::VaList;
use crate::objc::{self, alloc_object, autorelease, free_object, isa, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ItemCallbacks {
    pub retain: GuestPtr,
    pub release: GuestPtr,
    pub equal: GuestPtr,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ArrayData {
    pub items: Vec<Id>,
    pub mutations: u32,
    pub callbacks: Option<ItemCallbacks>,
}

fn callbacks(m: &Machine, a: Id) -> Option<ItemCallbacks> {
    m.objc.host::<ArrayData>(a).and_then(|d| d.callbacks)
}

fn keep(m: &mut Machine, a: Id, o: Id) -> Id {
    match callbacks(m, a) {
        None => objc::retain(m, o),
        Some(c) if c.retain != 0 => m.call_guest(c.retain, &[0, o]).0,
        Some(_) => o,
    }
}

fn keep_all(m: &mut Machine, a: Id, items: Vec<Id>) -> Vec<Id> {
    items.into_iter().map(|o| keep(m, a, o)).collect()
}

fn drop_all(m: &mut Machine, a: Id, items: &[Id]) {
    match callbacks(m, a) {
        None => release_all(m, items),
        Some(c) if c.release != 0 => {
            for o in items {
                m.call_guest(c.release, &[0, *o]);
            }
        }
        Some(_) => {}
    }
}

pub fn same(m: &mut Machine, a: Id, x: Id, y: Id) -> bool {
    match callbacks(m, a) {
        None => obj_equal(m, x, y),
        Some(c) if c.equal != 0 => x == y || m.call_guest(c.equal, &[x, y]).0 & 0xff != 0,
        Some(_) => x == y,
    }
}

pub fn new_array_with_callbacks(m: &mut Machine, mutable: bool, items: &[Id], cbs: ItemCallbacks) -> Id {
    let cls = objc::class_named(m, if mutable { "NSMutableArray" } else { "NSArray" });
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ArrayData { items: Vec::new(), mutations: 0, callbacks: Some(cbs) });
    let kept = keep_all(m, o, items.to_vec());
    data_mut(m, o).items = kept;
    o
}

fn copy_of(m: &mut Machine, this: Id, mutable: bool) -> Id {
    let items = items_of(m, this);
    match callbacks(m, this) {
        Some(c) => new_array_with_callbacks(m, mutable, &items, c),
        None if mutable => new_mutable_array(m, &items),
        None => new_array(m, &items),
    }
}

pub fn items_of(m: &mut Machine, a: Id) -> Vec<Id> {
    if a == NIL {
        return Vec::new();
    }
    if let Some(d) = m.objc.host::<ArrayData>(a) {
        return d.items.clone();
    }
    if let Some(items) = crate::frameworks::cf3::raw_items(m, a) {
        return items;
    }
    if !objc::is_kind_of(m, a, "NSArray") {
        m.crash(&format!(
            "expected an NSArray, got {}",
            m.objc.class_name(isa(m, a))
        ));
    }
    let n = msg(m, a, "count", &[]);
    (0..n).map(|i| msg(m, a, "objectAtIndex:", &[i])).collect()
}

fn data_mut(m: &mut Machine, a: Id) -> &mut ArrayData {
    if m.objc.host::<ArrayData>(a).is_none() {
        m.objc.set_host(a, ArrayData { items: Vec::new(), mutations: 0, callbacks: None });
    }
    m.objc.host_mut::<ArrayData>(a).expect("array data")
}

pub fn new_array_of_class(m: &mut Machine, cls: Class, items: &[Id]) -> Id {
    retain_all(m, items);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ArrayData { items: items.to_vec(), mutations: 0, callbacks: None });
    o
}

pub fn new_array(m: &mut Machine, items: &[Id]) -> Id {
    let cls = objc::class_named(m, "NSArray");
    new_array_of_class(m, cls, items)
}

pub fn new_mutable_array(m: &mut Machine, items: &[Id]) -> Id {
    let cls = objc::class_named(m, "NSMutableArray");
    new_array_of_class(m, cls, items)
}

pub fn new_array_autoreleased(m: &mut Machine, items: &[Id]) -> Id {
    let a = new_array(m, items);
    autorelease(m, a)
}

fn result_of_class(m: &mut Machine, recv: Id, items: &[Id]) -> Id {
    let cls = if m.objc.is_class(recv) { recv } else { isa(m, recv) };
    let o = new_array_of_class(m, cls, items);
    autorelease(m, o)
}

fn init_in_place(m: &mut Machine, this: Id, items: Vec<Id>) -> Id {
    retain_all(m, &items);
    let old = m.objc.host::<ArrayData>(this).map(|d| d.items.clone()).unwrap_or_default();
    m.objc.set_host(this, ArrayData { items, mutations: 0, callbacks: None });
    release_all(m, &old);
    this
}

fn va_objects(m: &mut Machine, first: Id, va: &mut VaList) -> Vec<Id> {
    let mut v = Vec::new();
    let mut cur = first;
    while cur != NIL {
        v.push(cur);
        cur = va.next(m);
    }
    v
}

fn c_array(m: &Machine, ptr: GuestPtr, n: u32) -> Vec<Id> {
    (0..n).map(|i| m.mem().read_u32(ptr + i * 4)).collect()
}

fn alloc(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ArrayData { items: Vec::new(), mutations: 0, callbacks: None });
    m.ret_u32(o);
}

fn array(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = result_of_class(m, cls, &[]);
    m.ret_u32(r);
}

fn array_with_object(m: &mut Machine) {
    let (cls, _sel, o): (Class, Sel, Id) = m.args();
    let r = result_of_class(m, cls, &[o]);
    m.ret_u32(r);
}

fn array_with_objects(m: &mut Machine) {
    let (cls, _sel, first, mut va): (Class, Sel, Id, VaList) = m.args();
    let items = va_objects(m, first, &mut va);
    let r = result_of_class(m, cls, &items);
    m.ret_u32(r);
}

fn array_with_objects_count(m: &mut Machine) {
    let (cls, _sel, ptr, n): (Class, Sel, GuestPtr, u32) = m.args();
    let items = c_array(m, ptr, n);
    let r = result_of_class(m, cls, &items);
    m.ret_u32(r);
}

fn array_with_array(m: &mut Machine) {
    let (cls, _sel, other): (Class, Sel, Id) = m.args();
    let items = items_of(m, other);
    let r = result_of_class(m, cls, &items);
    m.ret_u32(r);
}

fn array_with_capacity(m: &mut Machine) {
    let (cls, _sel, _cap): (Class, Sel, u32) = m.args();
    let r = result_of_class(m, cls, &[]);
    m.ret_u32(r);
}

fn read_plist_file(m: &mut Machine, path: Id) -> Option<Id> {
    let p = super::string::to_rust(m, path);
    let hp = m.fs.resolve(&p)?;
    let v = plist::Value::from_file(&hp.host).ok()?;
    Some(super::plist::from_plist(m, &v, false))
}

fn array_with_contents_of_file(m: &mut Machine) {
    let (cls, _sel, path): (Class, Sel, Id) = m.args();
    let r = match read_plist_file(m, path) {
        Some(o) if objc::is_kind_of(m, o, "NSArray") => {
            let items = items_of(m, o);
            let r = result_of_class(m, cls, &items);
            objc::release(m, o);
            r
        }
        Some(o) => {
            objc::release(m, o);
            0
        }
        None => 0,
    };
    m.ret_u32(r);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = init_in_place(m, this, Vec::new());
    m.ret_u32(r);
}

fn init_with_capacity(m: &mut Machine) {
    let (this, _sel, _cap): (Id, Sel, u32) = m.args();
    let r = init_in_place(m, this, Vec::new());
    m.ret_u32(r);
}

fn init_with_objects(m: &mut Machine) {
    let (this, _sel, first, mut va): (Id, Sel, Id, VaList) = m.args();
    let items = va_objects(m, first, &mut va);
    let r = init_in_place(m, this, items);
    m.ret_u32(r);
}

fn init_with_objects_count(m: &mut Machine) {
    let (this, _sel, ptr, n): (Id, Sel, GuestPtr, u32) = m.args();
    let items = c_array(m, ptr, n);
    let r = init_in_place(m, this, items);
    m.ret_u32(r);
}

fn init_with_array(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let items = items_of(m, other);
    let r = init_in_place(m, this, items);
    m.ret_u32(r);
}

fn init_with_contents_of_file(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    match read_plist_file(m, path) {
        Some(o) if objc::is_kind_of(m, o, "NSArray") => {
            let items = items_of(m, o);
            let r = init_in_place(m, this, items);
            objc::release(m, o);
            m.ret_u32(r);
        }
        other => {
            if let Some(o) = other {
                objc::release(m, o);
            }
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host::<ArrayData>(this).map(|d| d.items.clone()).unwrap_or_default();
    drop_all(m, this, &items);
    free_object(m, this);
}

fn count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ArrayData>(this).map(|d| d.items.len()).unwrap_or(0);
    m.ret_u32(r as u32);
}

fn range_exception(m: &mut Machine, idx: u32, len: usize) -> ! {
    let reason = if len == 0 {
        format!("*** -[__NSArrayI objectAtIndex:]: index {idx} beyond bounds for empty array")
    } else {
        format!("*** -[__NSArrayI objectAtIndex:]: index {idx} beyond bounds [0 .. {}]", len - 1)
    };
    objc::raise_exception(m, "NSRangeException", &reason)
}

fn object_at_index(m: &mut Machine) {
    let (this, _sel, idx): (Id, Sel, u32) = m.args();
    let items = &m.objc.host::<ArrayData>(this).map(|d| d.items.clone()).unwrap_or_default();
    match items.get(idx as usize) {
        Some(o) => m.ret_u32(*o),
        None => range_exception(m, idx, items.len()),
    }
}

fn first_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = items_of(m, this).first().copied().unwrap_or(0);
    m.ret_u32(r);
}

fn last_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = items_of(m, this).last().copied().unwrap_or(0);
    m.ret_u32(r);
}

fn index_of_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let items = items_of(m, this);
    for (i, it) in items.iter().enumerate() {
        if same(m, this, *it, o) {
            m.ret_u32(i as u32);
            return;
        }
    }
    m.ret_u32(0x7fff_ffff);
}

fn index_of_object_identical(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = items_of(m, this)
        .iter()
        .position(|x| *x == o)
        .map(|i| i as u32)
        .unwrap_or(0x7fff_ffff);
    m.ret_u32(r);
}

fn contains_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let items = items_of(m, this);
    let mut found = false;
    for it in items {
        if same(m, this, it, o) {
            found = true;
            break;
        }
    }
    m.ret_bool(found);
}

fn object_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let r = super::enumerator::new_enumerator(m, items);
    m.ret_u32(r);
}

fn reverse_object_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let mut items = items_of(m, this);
    items.reverse();
    let r = super::enumerator::new_enumerator(m, items);
    m.ret_u32(r);
}

pub fn fast_enumerate(m: &mut Machine, this: Id, items: &[Id], mutations: u32) {
    let (state, buf, len): (GuestPtr, GuestPtr, u32) = (
        crate::arg(m, 2),
        crate::arg(m, 3),
        crate::arg(m, 4),
    );
    let _ = this;
    let start = m.mem().read_u32(state);
    if start == 0 {
        let mut_ptr = m.alloc_static(4);
        m.mem_mut().write_u32(mut_ptr, mutations);
        m.mem_mut().write_u32(state + 8, mut_ptr);
    } else {
        let mut_ptr = m.mem().read_u32(state + 8);
        m.mem_mut().write_u32(mut_ptr, mutations);
    }
    let remaining = items.len().saturating_sub(start as usize);
    let n = remaining.min(len as usize) as u32;
    for i in 0..n {
        m.mem_mut().write_u32(buf + i * 4, items[(start + i) as usize]);
    }
    m.mem_mut().write_u32(state, start + n);
    m.mem_mut().write_u32(state + 4, buf);
    m.ret_u32(n);
}

fn count_by_enumerating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (items, muts) = m
        .objc
        .host::<ArrayData>(this)
        .map(|d| (d.items.clone(), d.mutations))
        .unwrap_or_default();
    fast_enumerate(m, this, &items, muts);
}

fn make_objects_perform(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    for it in items_of(m, this) {
        objc::msg_send(m, it, s, &[]);
    }
}

fn make_objects_perform_with(m: &mut Machine) {
    let (this, _sel, s, arg): (Id, Sel, Sel, Id) = m.args();
    for it in items_of(m, this) {
        objc::msg_send(m, it, s, &[arg]);
    }
}

fn enumerate_with_block(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let items = items_of(m, this);
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    for (i, it) in items.iter().enumerate() {
        m.call_guest(invoke, &[block, *it, i as u32, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn array_by_adding_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let mut items = items_of(m, this);
    items.push(o);
    let r = new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn array_by_adding_objects(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let mut items = items_of(m, this);
    items.extend(items_of(m, other));
    let r = new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn subarray_with_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let items = items_of(m, this);
    if (loc + len) as usize > items.len() {
        objc::raise_exception(m, "NSRangeException", "-[NSArray subarrayWithRange:]: range out of bounds");
    }
    let r = new_array_autoreleased(m, &items[loc as usize..(loc + len) as usize]);
    m.ret_u32(r);
}

fn components_joined(m: &mut Machine) {
    let (this, _sel, sep): (Id, Sel, Id) = m.args();
    let sep = super::string::to_rust(m, sep);
    let items = items_of(m, this);
    let parts: Vec<String> = items.iter().map(|i| describe(m, *i)).collect();
    let r = super::string::new_autoreleased(m, &parts.join(&sep));
    m.ret_u32(r);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let mut s = String::from("(\n");
    for (i, it) in items.iter().enumerate() {
        let d = describe(m, *it);
        s.push_str("    ");
        s.push_str(&d);
        if i + 1 < items.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s.push(')');
    let r = super::string::new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn is_equal_to_array(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL || !objc::is_kind_of(m, other, "NSArray") {
        m.ret_bool(false);
        return;
    }
    let a = items_of(m, this);
    let b = items_of(m, other);
    let mut eq = a.len() == b.len();
    if eq {
        for (x, y) in a.iter().zip(b.iter()) {
            if !obj_equal(m, *x, *y) {
                eq = false;
                break;
            }
        }
    }
    m.ret_bool(eq);
}

fn hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = items_of(m, this).len() as u32;
    m.ret_u32(n);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let cls = isa(m, this);
    let mutable = objc::class_named(m, "NSMutableArray");
    if m.objc.is_subclass(cls, mutable) {
        let r = copy_of(m, this, false);
        m.ret_u32(r);
    } else {
        let r = objc::retain(m, this);
        m.ret_u32(r);
    }
}

fn mutable_copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let r = copy_of(m, this, true);
    m.ret_u32(r);
}

fn sorted_using_selector(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let mut items = items_of(m, this);
    sort_items(m, &mut items, |m, a, b| objc::msg_send(m, a, s, &[b]).0 as i32);
    let r = new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn sorted_using_function(m: &mut Machine) {
    let (this, _sel, f, ctx): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    let mut items = items_of(m, this);
    sort_items(m, &mut items, |m, a, b| m.call_guest(f, &[a, b, ctx]).0 as i32);
    let r = new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn sorted_using_descriptors(m: &mut Machine) {
    let (this, _sel, descs): (Id, Sel, Id) = m.args();
    let mut items = items_of(m, this);
    let descs = items_of(m, descs);
    sort_items(m, &mut items, |m, a, b| super::sort::compare_with_descriptors(m, &descs, a, b));
    let r = new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

pub fn sort_items(m: &mut Machine, items: &mut [Id], mut cmp: impl FnMut(&mut Machine, Id, Id) -> i32) {
    for i in 1..items.len() {
        let mut j = i;
        let cur = items[i];
        let mut lo = 0;
        let mut hi = i;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if cmp(m, cur, items[mid]) < 0 {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        while j > lo {
            items[j] = items[j - 1];
            j -= 1;
        }
        items[lo] = cur;
    }
}

fn write_to_file(m: &mut Machine) {
    let (this, _sel, path, _atomic): (Id, Sel, Id, bool) = m.args();
    let ok = super::plist::write_object_to_file(m, this, path);
    m.ret_bool(ok);
}

fn mutate(m: &mut Machine, this: Id) -> &mut ArrayData {
    let d = data_mut(m, this);
    d.mutations = d.mutations.wrapping_add(1);
    d
}

fn add_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    if o == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[__NSArrayM insertObject:atIndex:]: object cannot be nil");
    }
    let o = keep(m, this, o);
    mutate(m, this).items.push(o);
}

fn add_objects_from_array(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let items = items_of(m, other);
    let items = keep_all(m, this, items);
    mutate(m, this).items.extend(items);
}

fn insert_object_at_index(m: &mut Machine) {
    let (this, _sel, o, idx): (Id, Sel, Id, u32) = m.args();
    if o == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[__NSArrayM insertObject:atIndex:]: object cannot be nil");
    }
    let len = items_of(m, this).len();
    if idx as usize > len {
        range_exception(m, idx, len);
    }
    let o = keep(m, this, o);
    mutate(m, this).items.insert(idx as usize, o);
}

fn remove_object_at_index(m: &mut Machine) {
    let (this, _sel, idx): (Id, Sel, u32) = m.args();
    let len = items_of(m, this).len();
    if idx as usize >= len {
        range_exception(m, idx, len);
    }
    let o = mutate(m, this).items.remove(idx as usize);
    drop_all(m, this, &[o]);
}

fn remove_last_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(o) = mutate(m, this).items.pop() {
        drop_all(m, this, &[o]);
    }
}

fn remove_all_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = std::mem::take(&mut mutate(m, this).items);
    drop_all(m, this, &items);
}

fn remove_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let items = items_of(m, this);
    let mut kept = Vec::new();
    let mut removed = Vec::new();
    for it in items {
        if same(m, this, it, o) {
            removed.push(it);
        } else {
            kept.push(it);
        }
    }
    mutate(m, this).items = kept;
    drop_all(m, this, &removed);
}

fn remove_object_identical(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let items = items_of(m, this);
    let removed: Vec<Id> = items.iter().copied().filter(|x| *x == o).collect();
    mutate(m, this).items.retain(|x| *x != o);
    drop_all(m, this, &removed);
}

fn remove_objects_in_array(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let others = items_of(m, other);
    let items = items_of(m, this);
    let mut kept = Vec::new();
    let mut removed = Vec::new();
    for it in items {
        let mut hit = false;
        for o in &others {
            if same(m, this, it, *o) {
                hit = true;
                break;
            }
        }
        if hit {
            removed.push(it);
        } else {
            kept.push(it);
        }
    }
    mutate(m, this).items = kept;
    drop_all(m, this, &removed);
}

fn remove_objects_in_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let total = items_of(m, this).len();
    if (loc + len) as usize > total {
        range_exception(m, loc + len, total);
    }
    let removed: Vec<Id> = mutate(m, this).items.drain(loc as usize..(loc + len) as usize).collect();
    drop_all(m, this, &removed);
}

fn replace_object_at_index(m: &mut Machine) {
    let (this, _sel, idx, o): (Id, Sel, u32, Id) = m.args();
    let len = items_of(m, this).len();
    if idx as usize >= len {
        range_exception(m, idx, len);
    }
    let o = keep(m, this, o);
    let old = std::mem::replace(&mut mutate(m, this).items[idx as usize], o);
    drop_all(m, this, &[old]);
}

fn exchange_objects(m: &mut Machine) {
    let (this, _sel, a, b): (Id, Sel, u32, u32) = m.args();
    let len = items_of(m, this).len();
    if a as usize >= len || b as usize >= len {
        range_exception(m, a.max(b), len);
    }
    mutate(m, this).items.swap(a as usize, b as usize);
}

fn set_array(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let items = items_of(m, other);
    let items = keep_all(m, this, items);
    let old = std::mem::replace(&mut mutate(m, this).items, items);
    drop_all(m, this, &old);
}

fn sort_using_selector(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let mut items = items_of(m, this);
    sort_items(m, &mut items, |m, a, b| objc::msg_send(m, a, s, &[b]).0 as i32);
    mutate(m, this).items = items;
}

fn sort_using_function(m: &mut Machine) {
    let (this, _sel, f, ctx): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    let mut items = items_of(m, this);
    sort_items(m, &mut items, |m, a, b| m.call_guest(f, &[a, b, ctx]).0 as i32);
    mutate(m, this).items = items;
}

fn sort_using_descriptors(m: &mut Machine) {
    let (this, _sel, descs): (Id, Sel, Id) = m.args();
    let mut items = items_of(m, this);
    let descs = items_of(m, descs);
    sort_items(m, &mut items, |m, a, b| super::sort::compare_with_descriptors(m, &descs, a, b));
    mutate(m, this).items = items;
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSArray",
        superclass: Some("NSObject"),
        class_methods: &[
            ("alloc", alloc),
            ("allocWithZone:", alloc),
            ("array", array),
            ("arrayWithObject:", array_with_object),
            ("arrayWithObjects:", array_with_objects),
            ("arrayWithObjects:count:", array_with_objects_count),
            ("arrayWithArray:", array_with_array),
            ("arrayWithContentsOfFile:", array_with_contents_of_file),
        ],
        instance_methods: &[
            ("filteredArrayUsingPredicate:", super::predicate::array_filtered),
            ("initWithCoder:", super::coder::array_init_with_coder),
            ("init", init),
            ("initWithObjects:", init_with_objects),
            ("initWithObjects:count:", init_with_objects_count),
            ("initWithArray:", init_with_array),
            ("initWithContentsOfFile:", init_with_contents_of_file),
            ("dealloc", dealloc),
            ("count", count),
            ("objectAtIndex:", object_at_index),
            ("firstObject", first_object),
            ("lastObject", last_object),
            ("indexOfObject:", index_of_object),
            ("indexOfObjectIdenticalTo:", index_of_object_identical),
            ("containsObject:", contains_object),
            ("objectEnumerator", object_enumerator),
            ("reverseObjectEnumerator", reverse_object_enumerator),
            ("countByEnumeratingWithState:objects:count:", count_by_enumerating),
            ("makeObjectsPerformSelector:", make_objects_perform),
            ("makeObjectsPerformSelector:withObject:", make_objects_perform_with),
            ("enumerateObjectsUsingBlock:", enumerate_with_block),
            ("arrayByAddingObject:", array_by_adding_object),
            ("arrayByAddingObjectsFromArray:", array_by_adding_objects),
            ("subarrayWithRange:", subarray_with_range),
            ("componentsJoinedByString:", components_joined),
            ("description", description),
            ("isEqualToArray:", is_equal_to_array),
            ("isEqual:", is_equal_to_array),
            ("hash", hash),
            ("copyWithZone:", copy_with_zone),
            ("mutableCopyWithZone:", mutable_copy_with_zone),
            ("sortedArrayUsingSelector:", sorted_using_selector),
            ("sortedArrayUsingFunction:context:", sorted_using_function),
            ("sortedArrayUsingDescriptors:", sorted_using_descriptors),
            ("writeToFile:atomically:", write_to_file),
        ],
    },
    ClassTemplate {
        name: "NSMutableArray",
        superclass: Some("NSArray"),
        class_methods: &[("arrayWithCapacity:", array_with_capacity)],
        instance_methods: &[
            ("filterUsingPredicate:", super::predicate::array_filter_in_place),
            ("initWithCapacity:", init_with_capacity),
            ("addObject:", add_object),
            ("addObjectsFromArray:", add_objects_from_array),
            ("insertObject:atIndex:", insert_object_at_index),
            ("removeObjectAtIndex:", remove_object_at_index),
            ("removeLastObject", remove_last_object),
            ("removeAllObjects", remove_all_objects),
            ("removeObject:", remove_object),
            ("removeObjectIdenticalTo:", remove_object_identical),
            ("removeObjectsInArray:", remove_objects_in_array),
            ("removeObjectsInRange:", remove_objects_in_range),
            ("replaceObjectAtIndex:withObject:", replace_object_at_index),
            ("exchangeObjectAtIndex:withObjectAtIndex:", exchange_objects),
            ("setArray:", set_array),
            ("sortUsingSelector:", sort_using_selector),
            ("sortUsingFunction:context:", sort_using_function),
            ("sortUsingDescriptors:", sort_using_descriptors),
        ],
    },
];
