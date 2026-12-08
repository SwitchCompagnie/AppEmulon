use super::util::{describe, obj_equal, obj_hash, release_all};
use crate::abi::VaList;
use crate::objc::{self, alloc_object, autorelease, free_object, isa, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use appemulon_cpu::GuestPtr;
use super::util::description_with_locale;
use crate::objc::msg_class;
use super::array::call_block;
use super::util::new_stop;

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

fn c_items(m: &mut Machine, ptr: appemulon_cpu::GuestPtr, n: u32) -> Vec<Id> {
    let items: Vec<Id> = (0..n).map(|i| m.mem().read_u32(ptr + i * 4)).collect();
    if let Some(i) = items.iter().position(|o| *o == NIL) {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[NSSet initWithObjects:count:]: attempt to insert nil object from objects[{i}]"));
    }
    items
}

fn set_with_objects_count(m: &mut Machine) {
    let (cls, _sel, ptr, n): (Class, Sel, appemulon_cpu::GuestPtr, u32) = m.args();
    let items = c_items(m, ptr, n);
    let r = make(m, cls, &items);
    m.ret_u32(r);
}

fn init_with_objects_count(m: &mut Machine) {
    let (this, _sel, ptr, n): (Id, Sel, appemulon_cpu::GuestPtr, u32) = m.args();
    let items = c_items(m, ptr, n);
    let r = reinit(m, this, &items);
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
            ("setWithObjects:count:", set_with_objects_count),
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
            ("initWithObjects:count:", init_with_objects_count),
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

fn set_items(m: &mut Machine, s: Id) -> Vec<Id> {
    super::set::items_of(m, s)
}

fn contains_item(m: &mut Machine, list: &[Id], o: Id) -> bool {
    list.iter().any(|x| obj_equal(m, *x, o))
}

fn intersect_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let mine = set_items(m, this);
    let theirs = set_items(m, other);
    for o in mine {
        if !contains_item(m, &theirs, o) {
            msg(m, this, "removeObject:", &[o]);
        }
    }
}

fn is_subset(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let mine = set_items(m, this);
    let theirs = set_items(m, other);
    let r = mine.iter().all(|o| contains_item(m, &theirs, *o));
    m.ret_bool(r);
}

fn is_equal_to_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        m.ret_bool(false);
        return;
    }
    let mine = set_items(m, this);
    let theirs = set_items(m, other);
    let r = mine.len() == theirs.len() && mine.iter().all(|o| contains_item(m, &theirs, *o));
    m.ret_bool(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSSet",
        class_methods: &[],
        instance_methods: &[("descriptionWithLocale:", description_with_locale), ("isEqualToSet:", is_equal_to_set), ("isSubsetOfSet:", is_subset)],
    },
    CategoryTemplate { class: "NSMutableSet", class_methods: &[], instance_methods: &[("intersectSet:", intersect_set)] },
    CategoryTemplate { class: "NSSet", class_methods: &[], instance_methods: &[
            ("setByAddingObjectsFromArray:", set_adding_array),
            ("setByAddingObject:", set_adding_object),
            ("setByAddingObjectsFromSet:", set_adding_set),
            ("objectsPassingTest:", set_objects_passing),
            ("objectsWithOptions:passingTest:", set_objects_options_passing),
            ("enumerateObjectsUsingBlock:", set_enumerate_block),
            ("enumerateObjectsWithOptions:usingBlock:", set_enumerate_options),
        ] },
    CategoryTemplate {
        class: "NSSet",
        class_methods: &[],
        instance_methods: &[("intersectsSet:", set_intersects), ("initWithSet:copyItems:", set_init_with_set_copy)],
    },
    CategoryTemplate { class: "NSMutableSet", class_methods: &[], instance_methods: &[("setSet:", set_set_set)] },
];

fn set_passing(m: &mut Machine, this: Id, block: GuestPtr) -> Id {
    let items = super::set::items_of(m, this);
    let stop = new_stop(m);
    let mut kept = Vec::new();
    for o in items {
        if call_block(m, block, &[o, stop]) & 0xff != 0 {
            kept.push(o);
        }
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
    let arr = super::array::new_array_autoreleased(m, &kept);
    msg_class(m, "NSSet", "setWithArray:", &[arr])
}

fn set_objects_passing(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let r = set_passing(m, this, block);
    m.ret_u32(r);
}

fn set_objects_options_passing(m: &mut Machine) {
    let (this, _sel, _opts, block): (Id, Sel, u32, GuestPtr) = m.args();
    let r = set_passing(m, this, block);
    m.ret_u32(r);
}

fn set_enumerate(m: &mut Machine, this: Id, block: GuestPtr) {
    let items = super::set::items_of(m, this);
    let stop = new_stop(m);
    for o in items {
        call_block(m, block, &[o, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn set_enumerate_block(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    set_enumerate(m, this, block);
}

fn set_enumerate_options(m: &mut Machine) {
    let (this, _sel, _opts, block): (Id, Sel, u32, GuestPtr) = m.args();
    set_enumerate(m, this, block);
}

fn set_adding_array(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let s = msg(m, this, "mutableCopy", &[]);
    if arr != NIL {
        msg(m, s, "addObjectsFromArray:", &[arr]);
    }
    let r = msg(m, s, "copy", &[]);
    objc::release(m, s);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn set_adding_object(m: &mut Machine) {
    let (this, _sel, obj): (Id, Sel, Id) = m.args();
    let s = msg(m, this, "mutableCopy", &[]);
    if obj != NIL {
        msg(m, s, "addObject:", &[obj]);
    }
    let r = msg(m, s, "copy", &[]);
    objc::release(m, s);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn set_adding_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let s = msg(m, this, "mutableCopy", &[]);
    if other != NIL {
        msg(m, s, "unionSet:", &[other]);
    }
    let r = msg(m, s, "copy", &[]);
    objc::release(m, s);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn set_intersects(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let items = if other == NIL { Vec::new() } else { super::set::items_of(m, other) };
    let mut r = false;
    for o in items {
        if msg(m, this, "containsObject:", &[o]) & 0xff != 0 {
            r = true;
            break;
        }
    }
    m.ret_bool(r);
}

fn set_init_with_set_copy(m: &mut Machine) {
    let (this, _sel, other, copy): (Id, Sel, Id, bool) = m.args();
    let items = if other == NIL { Vec::new() } else { super::set::items_of(m, other) };
    let arr = if copy {
        let mut copies = Vec::with_capacity(items.len());
        for o in items {
            copies.push(msg(m, o, "copy", &[]));
        }
        let a = super::array::new_array_autoreleased(m, &copies);
        crate::foundation::util::release_all(m, &copies);
        a
    } else {
        super::array::new_array_autoreleased(m, &items)
    };
    let r = msg(m, this, "initWithArray:", &[arr]);
    m.ret_u32(r);
}

fn set_set_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let items = if other == NIL { Vec::new() } else { super::set::items_of(m, other) };
    let arr = super::array::new_array(m, &items);
    msg(m, this, "removeAllObjects", &[]);
    msg(m, this, "addObjectsFromArray:", &[arr]);
    objc::release(m, arr);
}
