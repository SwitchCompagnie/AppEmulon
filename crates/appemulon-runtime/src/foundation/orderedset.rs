use super::util::{obj_equal, obj_hash};
use crate::abi::VaList;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::CategoryTemplate;
use super::util::array_subscript;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct OrderedData {
    items: Vec<Id>,
    mutations: u32,
}

fn items_of(m: &Machine, o: Id) -> Vec<Id> {
    m.objc.host::<OrderedData>(o).map(|d| d.items.clone()).unwrap_or_default()
}

fn unique(m: &mut Machine, src: &[Id]) -> Vec<Id> {
    let mut out: Vec<Id> = Vec::new();
    for &o in src {
        if o == NIL {
            continue;
        }
        if !out.iter().any(|x| obj_equal(m, *x, o)) {
            out.push(o);
        }
    }
    out
}

fn fill(m: &mut Machine, this: Id, src: &[Id]) -> Id {
    let items = unique(m, src);
    for &o in &items {
        objc::retain(m, o);
    }
    let old = m.objc.host::<OrderedData>(this).map(|d| d.items.clone()).unwrap_or_default();
    m.objc.set_host(this, OrderedData { items, mutations: 0 });
    for o in old {
        objc::release(m, o);
    }
    this
}

fn make(m: &mut Machine, cls: Class, src: &[Id]) -> Id {
    let o = alloc_object(m, cls);
    fill(m, o, src);
    autorelease(m, o)
}

fn va_items(m: &Machine, first: Id, va: &mut VaList) -> Vec<Id> {
    let mut out = Vec::new();
    let mut cur = first;
    while cur != NIL {
        out.push(cur);
        cur = va.next::<Id>(m);
    }
    out
}

fn c_ordered_set(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = make(m, cls, &[]);
    m.ret_u32(r);
}

fn c_with_capacity(m: &mut Machine) {
    let (cls, _sel, _n): (Class, Sel, u32) = m.args();
    let r = make(m, cls, &[]);
    m.ret_u32(r);
}

fn c_with_object(m: &mut Machine) {
    let (cls, _sel, o): (Class, Sel, Id) = m.args();
    let r = make(m, cls, &[o]);
    m.ret_u32(r);
}

fn c_with_array(m: &mut Machine) {
    let (cls, _sel, a): (Class, Sel, Id) = m.args();
    let src = super::array::items_of(m, a);
    let r = make(m, cls, &src);
    m.ret_u32(r);
}

fn c_with_set(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Id) = m.args();
    let src = super::set::items_of(m, s);
    let r = make(m, cls, &src);
    m.ret_u32(r);
}

fn c_with_ordered_set(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Id) = m.args();
    let src = items_of(m, s);
    let r = make(m, cls, &src);
    m.ret_u32(r);
}

fn c_with_objects(m: &mut Machine) {
    let (cls, _sel, first, mut va): (Class, Sel, Id, VaList) = m.args();
    let src = va_items(m, first, &mut va);
    let r = make(m, cls, &src);
    m.ret_u32(r);
}

fn i_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fill(m, this, &[]);
    m.ret_u32(r);
}

fn i_init_capacity(m: &mut Machine) {
    let (this, _sel, _n): (Id, Sel, u32) = m.args();
    let r = fill(m, this, &[]);
    m.ret_u32(r);
}

fn i_init_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = fill(m, this, &[o]);
    m.ret_u32(r);
}

fn i_init_array(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let src = super::array::items_of(m, a);
    let r = fill(m, this, &src);
    m.ret_u32(r);
}

fn i_init_set(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let src = super::set::items_of(m, s);
    let r = fill(m, this, &src);
    m.ret_u32(r);
}

fn i_init_ordered_set(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let src = items_of(m, s);
    let r = fill(m, this, &src);
    m.ret_u32(r);
}

fn i_init_objects(m: &mut Machine) {
    let (this, _sel, first, mut va): (Id, Sel, Id, VaList) = m.args();
    let src = va_items(m, first, &mut va);
    let r = fill(m, this, &src);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    for o in items_of(m, this) {
        objc::release(m, o);
    }
    free_object(m, this);
}

fn count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = items_of(m, this).len() as u32;
    m.ret_u32(r);
}

fn range_error(m: &mut Machine, sel: &str, i: u32, n: usize) -> ! {
    objc::raise_exception(m, "NSRangeException", &format!("-[NSOrderedSet {sel}]: index {i} beyond bounds [0 .. {}]", n as i64 - 1))
}

fn object_at_index(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let items = items_of(m, this);
    match items.get(i as usize) {
        Some(o) => m.ret_u32(*o),
        None => range_error(m, "objectAtIndex:", i, items.len()),
    }
}

fn index_of(m: &mut Machine, this: Id, o: Id) -> Option<usize> {
    let items = items_of(m, this);
    items.iter().position(|x| obj_equal(m, *x, o))
}

fn index_of_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = index_of(m, this, o).map(|i| i as u32).unwrap_or(0x7fff_ffff);
    m.ret_u32(r);
}

fn contains_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = index_of(m, this, o).is_some();
    m.ret_bool(r);
}

fn first_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = items_of(m, this).first().copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn last_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = items_of(m, this).last().copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn array(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn set(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let s = super::set::new_set(m, &items);
    let r = autorelease(m, s);
    m.ret_u32(r);
}

fn object_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let r = super::enumerator::new_enumerator(m, items);
    m.ret_u32(r);
}

fn reverse_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let mut items = items_of(m, this);
    items.reverse();
    let r = super::enumerator::new_enumerator(m, items);
    m.ret_u32(r);
}

fn reversed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let mut items = items_of(m, this);
    items.reverse();
    let cls = objc::class_named(m, "NSOrderedSet");
    let r = make(m, cls, &items);
    m.ret_u32(r);
}

fn fast_enumeration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (items, muts) = m.objc.host::<OrderedData>(this).map(|d| (d.items.clone(), d.mutations)).unwrap_or_default();
    super::array::fast_enumerate(m, this, &items, muts);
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

fn index_passing(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let items = items_of(m, this);
    let r = super::array::first_passing(m, &items, block, 0);
    m.ret_u32(r);
}

fn index_options_passing(m: &mut Machine) {
    let (this, _sel, options, block): (Id, Sel, u32, GuestPtr) = m.args();
    let items = items_of(m, this);
    let r = super::array::first_passing(m, &items, block, options);
    m.ret_u32(r);
}

fn objects_at_indexes(m: &mut Machine) {
    let (this, _sel, set): (Id, Sel, Id) = m.args();
    let a = msg(m, this, "array", &[]);
    let r = msg(m, a, "objectsAtIndexes:", &[set]);
    m.ret_u32(r);
}

fn is_equal_to_ordered_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = if other == NIL || m.objc.host::<OrderedData>(other).is_none() {
        false
    } else {
        let a = items_of(m, this);
        let b = items_of(m, other);
        a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| obj_equal(m, *x, *y))
    };
    m.ret_bool(r);
}

fn hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let mut h = items.len() as u32;
    for o in items {
        h = h.wrapping_mul(31).wrapping_add(obj_hash(m, o));
    }
    m.ret_u32(h);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let items = items_of(m, this);
    let cls = objc::class_named(m, "NSOrderedSet");
    let o = alloc_object(m, cls);
    fill(m, o, &items);
    m.ret_u32(o);
}

fn mutable_copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let items = items_of(m, this);
    let cls = objc::class_named(m, "NSMutableOrderedSet");
    let o = alloc_object(m, cls);
    fill(m, o, &items);
    m.ret_u32(o);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    let a = super::array::new_array_autoreleased(m, &items);
    let d = msg(m, a, "description", &[]);
    let text = super::string::to_rust(m, d);
    let inner = text.trim().trim_start_matches('(').trim_end_matches(')');
    let r = super::string::new_autoreleased(m, &format!("{{({inner})}}"));
    m.ret_u32(r);
}

fn mutate(m: &mut Machine, this: Id, f: impl FnOnce(&mut Vec<Id>)) {
    let d = m.objc.host_mut::<OrderedData>(this);
    let Some(d) = d else { return };
    f(&mut d.items);
    d.mutations = d.mutations.wrapping_add(1);
}

fn insert_at(m: &mut Machine, this: Id, o: Id, i: usize) -> bool {
    if o == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSMutableOrderedSet insertObject:atIndex:]: object cannot be nil");
    }
    let n = items_of(m, this).len();
    if i > n {
        range_error(m, "insertObject:atIndex:", i as u32, n);
    }
    if index_of(m, this, o).is_some() {
        return false;
    }
    objc::retain(m, o);
    mutate(m, this, |v| v.insert(i, o));
    true
}

fn add_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let n = items_of(m, this).len();
    insert_at(m, this, o, n);
}

fn add_objects_from_array(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    for o in super::array::items_of(m, a) {
        let n = items_of(m, this).len();
        insert_at(m, this, o, n);
    }
}

fn insert_object_at(m: &mut Machine) {
    let (this, _sel, o, i): (Id, Sel, Id, u32) = m.args();
    insert_at(m, this, o, i as usize);
}

fn remove_at(m: &mut Machine, this: Id, i: usize) {
    let items = items_of(m, this);
    let Some(&o) = items.get(i) else {
        range_error(m, "removeObjectAtIndex:", i as u32, items.len());
    };
    mutate(m, this, |v| {
        v.remove(i);
    });
    objc::release(m, o);
}

fn remove_object_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    remove_at(m, this, i as usize);
}

fn remove_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    if let Some(i) = index_of(m, this, o) {
        remove_at(m, this, i);
    }
}

fn remove_objects_in_array(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    for o in super::array::items_of(m, a) {
        if let Some(i) = index_of(m, this, o) {
            remove_at(m, this, i);
        }
    }
}

fn remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = items_of(m, this);
    mutate(m, this, |v| v.clear());
    for o in items {
        objc::release(m, o);
    }
}

fn replace_at(m: &mut Machine) {
    let (this, _sel, i, o): (Id, Sel, u32, Id) = m.args();
    let items = items_of(m, this);
    let Some(&old) = items.get(i as usize) else {
        range_error(m, "replaceObjectAtIndex:withObject:", i, items.len());
    };
    if let Some(j) = index_of(m, this, o) {
        if j != i as usize {
            return;
        }
    }
    objc::retain(m, o);
    mutate(m, this, |v| v[i as usize] = o);
    objc::release(m, old);
}

fn set_object_at(m: &mut Machine) {
    let (this, _sel, o, i): (Id, Sel, Id, u32) = m.args();
    let n = items_of(m, this).len();
    if i as usize == n {
        insert_at(m, this, o, n);
        return;
    }
    let items = items_of(m, this);
    let Some(&old) = items.get(i as usize) else {
        range_error(m, "setObject:atIndex:", i, n);
    };
    if index_of(m, this, o).is_some_and(|j| j != i as usize) {
        return;
    }
    objc::retain(m, o);
    mutate(m, this, |v| v[i as usize] = o);
    objc::release(m, old);
}

fn exchange(m: &mut Machine) {
    let (this, _sel, a, b): (Id, Sel, u32, u32) = m.args();
    let n = items_of(m, this).len();
    if a as usize >= n || b as usize >= n {
        range_error(m, "exchangeObjectAtIndex:withObjectAtIndex:", a.max(b), n);
    }
    mutate(m, this, |v| v.swap(a as usize, b as usize));
}

const BASE_CLASS: &[(&str, crate::HostFn)] = &[
    ("orderedSet", c_ordered_set),
    ("orderedSetWithObject:", c_with_object),
    ("orderedSetWithArray:", c_with_array),
    ("orderedSetWithSet:", c_with_set),
    ("orderedSetWithOrderedSet:", c_with_ordered_set),
    ("orderedSetWithObjects:", c_with_objects),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSOrderedSet",
        superclass: Some("NSObject"),
        class_methods: BASE_CLASS,
        instance_methods: &[
            ("init", i_init),
            ("initWithObject:", i_init_object),
            ("initWithArray:", i_init_array),
            ("initWithSet:", i_init_set),
            ("initWithOrderedSet:", i_init_ordered_set),
            ("initWithObjects:", i_init_objects),
            ("dealloc", dealloc),
            ("count", count),
            ("objectAtIndex:", object_at_index),
            ("indexOfObject:", index_of_object),
            ("containsObject:", contains_object),
            ("firstObject", first_object),
            ("lastObject", last_object),
            ("array", array),
            ("set", set),
            ("objectEnumerator", object_enumerator),
            ("reverseObjectEnumerator", reverse_enumerator),
            ("reversedOrderedSet", reversed),
            ("countByEnumeratingWithState:objects:count:", fast_enumeration),
            ("enumerateObjectsUsingBlock:", enumerate_with_block),
            ("indexOfObjectPassingTest:", index_passing),
            ("indexOfObjectWithOptions:passingTest:", index_options_passing),
            ("objectsAtIndexes:", objects_at_indexes),
            ("isEqualToOrderedSet:", is_equal_to_ordered_set),
            ("isEqual:", is_equal_to_ordered_set),
            ("hash", hash),
            ("copyWithZone:", copy_with_zone),
            ("mutableCopyWithZone:", mutable_copy_with_zone),
            ("description", description),
        ],
    },
    ClassTemplate {
        name: "NSMutableOrderedSet",
        superclass: Some("NSOrderedSet"),
        class_methods: &[("orderedSetWithCapacity:", c_with_capacity)],
        instance_methods: &[
            ("initWithCapacity:", i_init_capacity),
            ("addObject:", add_object),
            ("addObjectsFromArray:", add_objects_from_array),
            ("insertObject:atIndex:", insert_object_at),
            ("removeObject:", remove_object),
            ("removeObjectAtIndex:", remove_object_at),
            ("removeObjectsInArray:", remove_objects_in_array),
            ("removeAllObjects", remove_all),
            ("replaceObjectAtIndex:withObject:", replace_at),
            ("setObject:atIndex:", set_object_at),
            ("exchangeObjectAtIndex:withObjectAtIndex:", exchange),
        ],
    },
];

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "NSOrderedSet", class_methods: &[], instance_methods: &[("objectAtIndexedSubscript:", array_subscript)] },
];
