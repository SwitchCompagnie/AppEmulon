use super::util::{describe, obj_equal, obj_hash, release_all};
use crate::abi::VaList;
use crate::objc::{self, alloc_object, autorelease, free_object, isa, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct SetData {
    pub items: Vec<Id>,
    pub counts: Vec<u32>,
    pub mutations: u32,
}

pub fn items_of(m: &mut Machine, s: Id) -> Vec<Id> {
    if s == NIL {
        return Vec::new();
    }
    if let Some(d) = m.objc.host::<SetData>(s) {
        return d.items.clone();
    }
    let all = objc::msg(m, s, "allObjects", &[]);
    super::array::items_of(m, all)
}

fn index_of(m: &mut Machine, s: Id, o: Id) -> Option<usize> {
    let items = m.objc.host::<SetData>(s).map(|d| d.items.clone()).unwrap_or_default();
    let h = obj_hash(m, o);
    for (i, it) in items.iter().enumerate() {
        if obj_hash(m, *it) == h && obj_equal(m, *it, o) {
            return Some(i);
        }
    }
    None
}

pub fn add(m: &mut Machine, s: Id, o: Id) {
    if m.objc.host::<SetData>(s).is_none() {
        m.objc.set_host(s, SetData::default());
    }
    match index_of(m, s, o) {
        Some(i) => {
            let d = m.objc.host_mut::<SetData>(s).expect("set");
            d.counts[i] += 1;
        }
        None => {
            objc::retain(m, o);
            let d = m.objc.host_mut::<SetData>(s).expect("set");
            d.items.push(o);
            d.counts.push(1);
            d.mutations = d.mutations.wrapping_add(1);
        }
    }
}

fn remove(m: &mut Machine, s: Id, o: Id, counted: bool) {
    let Some(i) = index_of(m, s, o) else {
        return;
    };
    let removed = {
        let d = m.objc.host_mut::<SetData>(s).expect("set");
        if counted && d.counts[i] > 1 {
            d.counts[i] -= 1;
            None
        } else {
            d.counts.remove(i);
            d.mutations = d.mutations.wrapping_add(1);
            Some(d.items.remove(i))
        }
    };
    if let Some(r) = removed {
        objc::release(m, r);
    }
}

pub fn new_set_of_class(m: &mut Machine, cls: Class, items: &[Id]) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, SetData::default());
    for it in items {
        add(m, o, *it);
    }
    o
}

pub fn new_set(m: &mut Machine, items: &[Id]) -> Id {
    let cls = objc::class_named(m, "NSSet");
    new_set_of_class(m, cls, items)
}

fn make(m: &mut Machine, recv: Id, items: &[Id]) -> Id {
    let cls = if m.objc.is_class(recv) { recv } else { isa(m, recv) };
    let o = new_set_of_class(m, cls, items);
    autorelease(m, o)
}

fn reinit(m: &mut Machine, this: Id, items: &[Id]) -> Id {
    let old = items_of(m, this);
    m.objc.set_host(this, SetData::default());
    for it in items {
        add(m, this, *it);
    }
    release_all(m, &old);
    this
}

fn alloc(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, SetData::default());
    m.ret_u32(o);
}

fn set(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = make(m, cls, &[]);
    m.ret_u32(r);
}

fn set_with_object(m: &mut Machine) {
    let (cls, _sel, o): (Class, Sel, Id) = m.args();
    let r = make(m, cls, &[o]);
    m.ret_u32(r);
}

fn va_items(m: &mut Machine, first: Id, va: &mut VaList) -> Vec<Id> {
    let mut v = Vec::new();
    let mut c = first;
    while c != NIL {
        v.push(c);
        c = va.next(m);
    }
    v
}

fn set_with_objects(m: &mut Machine) {
    let (cls, _sel, first, mut va): (Class, Sel, Id, VaList) = m.args();
    let items = va_items(m, first, &mut va);
    let r = make(m, cls, &items);
    m.ret_u32(r);
}

fn set_with_array(m: &mut Machine) {
    let (cls, _sel, arr): (Class, Sel, Id) = m.args();
    let items = super::array::items_of(m, arr);
    let r = make(m, cls, &items);
    m.ret_u32(r);
}

fn set_with_set(m: &mut Machine) {
    let (cls, _sel, other): (Class, Sel, Id) = m.args();
    let items = items_of(m, other);
    let r = make(m, cls, &items);
    m.ret_u32(r);
}

fn set_with_capacity(m: &mut Machine) {
    let (cls, _sel, _c): (Class, Sel, u32) = m.args();
    let r = make(m, cls, &[]);
    m.ret_u32(r);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = reinit(m, this, &[]);
    m.ret_u32(r);
}

fn init_with_capacity(m: &mut Machine) {
    let (this, _sel, _c): (Id, Sel, u32) = m.args();
    let r = reinit(m, this, &[]);
    m.ret_u32(r);
}

fn init_with_array(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let items = super::array::items_of(m, arr);
    let r = reinit(m, this, &items);
    m.ret_u32(r);
}

fn init_with_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let items = items_of(m, other);
    let r = reinit(m, this, &items);
    m.ret_u32(r);
}

fn init_with_objects(m: &mut Machine) {
    let (this, _sel, first, mut va): (Id, Sel, Id, VaList) = m.args();
    let items = va_items(m, first, &mut va);
    let r = reinit(m, this, &items);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    release_all(m, &items);
    free_object(m, this);
}

fn count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<SetData>(this).map(|d| d.items.len()).unwrap_or(0);
    m.ret_u32(r as u32);
}

fn member(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = index_of(m, this, o)
        .and_then(|i| m.objc.host::<SetData>(this).map(|d| d.items[i]))
        .unwrap_or(0);
    m.ret_u32(r);
}

fn contains(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = index_of(m, this, o).is_some();
    m.ret_bool(r);
}

fn count_for_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = index_of(m, this, o)
        .and_then(|i| m.objc.host::<SetData>(this).map(|d| d.counts[i]))
        .unwrap_or(0);
    m.ret_u32(r);
}

fn all_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn any_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = items_of(m, this).first().copied().unwrap_or(0);
    m.ret_u32(r);
}

fn object_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let r = super::enumerator::new_enumerator(m, items);
    m.ret_u32(r);
}

fn count_by_enumerating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (items, muts) = m
        .objc
        .host::<SetData>(this)
        .map(|d| (d.items.clone(), d.mutations))
        .unwrap_or_default();
    super::array::fast_enumerate(m, this, &items, muts);
}

fn make_objects_perform(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    for it in items_of(m, this) {
        objc::msg_send(m, it, s, &[]);
    }
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let parts: Vec<String> = items.iter().map(|i| describe(m, *i)).collect();
    let r = super::string::new_autoreleased(m, &format!("{{(\n    {}\n)}}", parts.join(",\n    ")));
    m.ret_u32(r);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let items = items_of(m, this);
    let r = new_set(m, &items);
    m.ret_u32(r);
}

fn mutable_copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let items = items_of(m, this);
    let cls = objc::class_named(m, "NSMutableSet");
    let r = new_set_of_class(m, cls, &items);
    m.ret_u32(r);
}

fn add_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    if o == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[__NSSetM addObject:]: object cannot be nil");
    }
    let counted = objc::is_kind_of(m, this, "NSCountedSet");
    if !counted && index_of(m, this, o).is_some() {
        return;
    }
    add(m, this, o);
}

fn add_objects_from_array(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    for it in super::array::items_of(m, arr) {
        if index_of(m, this, it).is_none() {
            add(m, this, it);
        }
    }
}

fn remove_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let counted = objc::is_kind_of(m, this, "NSCountedSet");
    remove(m, this, o, counted);
}

fn remove_all_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    m.objc.set_host(this, SetData::default());
    release_all(m, &items);
}

fn union_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    for it in items_of(m, other) {
        if index_of(m, this, it).is_none() {
            add(m, this, it);
        }
    }
}

fn minus_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    for it in items_of(m, other) {
        remove(m, this, it, false);
    }
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSSet",
        superclass: Some("NSObject"),
        class_methods: &[
            ("alloc", alloc),
            ("allocWithZone:", alloc),
            ("set", set),
            ("setWithObject:", set_with_object),
            ("setWithObjects:", set_with_objects),
            ("setWithArray:", set_with_array),
            ("setWithSet:", set_with_set),
        ],
        instance_methods: &[
            ("filteredSetUsingPredicate:", super::predicate::set_filtered),
            ("initWithCoder:", super::coder::set_init_with_coder),
            ("init", init),
            ("initWithArray:", init_with_array),
            ("initWithSet:", init_with_set),
            ("initWithObjects:", init_with_objects),
            ("dealloc", dealloc),
            ("count", count),
            ("member:", member),
            ("containsObject:", contains),
            ("allObjects", all_objects),
            ("anyObject", any_object),
            ("objectEnumerator", object_enumerator),
            ("countByEnumeratingWithState:objects:count:", count_by_enumerating),
            ("makeObjectsPerformSelector:", make_objects_perform),
            ("description", description),
            ("copyWithZone:", copy_with_zone),
            ("mutableCopyWithZone:", mutable_copy_with_zone),
        ],
    },
    ClassTemplate {
        name: "NSMutableSet",
        superclass: Some("NSSet"),
        class_methods: &[("setWithCapacity:", set_with_capacity)],
        instance_methods: &[
            ("initWithCapacity:", init_with_capacity),
            ("addObject:", add_object),
            ("addObjectsFromArray:", add_objects_from_array),
            ("removeObject:", remove_object),
            ("removeAllObjects", remove_all_objects),
            ("unionSet:", union_set),
            ("minusSet:", minus_set),
        ],
    },
    ClassTemplate {
        name: "NSCountedSet",
        superclass: Some("NSMutableSet"),
        class_methods: &[],
        instance_methods: &[("countForObject:", count_for_object)],
    },
];
