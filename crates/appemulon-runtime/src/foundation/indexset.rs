use super::string::new_autoreleased;
use crate::objc;
use crate::objc::alloc_object;
use crate::objc::autorelease;
use crate::objc::CategoryTemplate;
use crate::objc::ClassTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::BTreeSet;
use super::util::indexes;

const NOT_FOUND: u32 = 0x7fff_ffff;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct IndexSet(pub(crate) BTreeSet<u32>);

fn indexes_mut(m: &mut Machine, o: Id) -> &mut BTreeSet<u32> {
    if m.objc.host::<IndexSet>(o).is_none() {
        m.objc.set_host(o, IndexSet::default());
    }
    &mut m.objc.host_mut::<IndexSet>(o).expect("index set storage").0
}

pub fn new_index_set(m: &mut Machine, cls: Class, set: BTreeSet<u32>) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, IndexSet(set));
    o
}

fn range_set(loc: u32, len: u32) -> BTreeSet<u32> {
    (loc..loc.saturating_add(len)).collect()
}

fn is_class_index_set(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = new_index_set(m, cls, BTreeSet::new());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn is_class_with_index(m: &mut Machine) {
    let (cls, _sel, i): (Class, Sel, u32) = m.args();
    let o = new_index_set(m, cls, [i].into_iter().collect());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn is_class_with_range(m: &mut Machine) {
    let (cls, _sel, loc, len): (Class, Sel, u32, u32) = m.args();
    let o = new_index_set(m, cls, range_set(loc, len));
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn is_class_with_set(m: &mut Machine) {
    let (cls, _sel, other): (Class, Sel, Id) = m.args();
    let s = indexes(m, other);
    let o = new_index_set(m, cls, s);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn is_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, IndexSet::default());
    m.ret_u32(this);
}

fn is_init_index(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    m.objc.set_host(this, IndexSet([i].into_iter().collect()));
    m.ret_u32(this);
}

fn is_init_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    m.objc.set_host(this, IndexSet(range_set(loc, len)));
    m.ret_u32(this);
}

fn is_init_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let s = indexes(m, other);
    m.objc.set_host(this, IndexSet(s));
    m.ret_u32(this);
}

fn is_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = indexes(m, this).len() as u32;
    m.ret_u32(r);
}

fn is_first(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = indexes(m, this).first().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_last(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = indexes(m, this).last().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_contains(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).contains(&i);
    m.ret_bool(r);
}

fn is_contains_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let s = indexes(m, this);
    let r = len > 0 && range_set(loc, len).is_subset(&s);
    m.ret_bool(r);
}

fn is_contains_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = indexes(m, other).is_subset(&indexes(m, this));
    m.ret_bool(r);
}

fn is_intersects_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let r = indexes(m, this).range(loc..loc.saturating_add(len)).next().is_some();
    m.ret_bool(r);
}

fn is_count_in_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let r = indexes(m, this).range(loc..loc.saturating_add(len)).count() as u32;
    m.ret_u32(r);
}

fn is_greater(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).range(i.saturating_add(1)..).next().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_greater_eq(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).range(i..).next().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_less(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).range(..i).next_back().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_less_eq(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).range(..=i).next_back().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_get_indexes(m: &mut Machine) {
    let (this, _sel, buf, max, range_ptr): (Id, Sel, GuestPtr, u32, GuestPtr) = m.args();
    let s = indexes(m, this);
    let (lo, hi) = if range_ptr == 0 {
        (0, u32::MAX)
    } else {
        let loc = m.mem().read_u32(range_ptr);
        let len = m.mem().read_u32(range_ptr + 4);
        (loc, loc.saturating_add(len))
    };
    let picked: Vec<u32> = s.range(lo..hi).take(max as usize).copied().collect();
    for (i, v) in picked.iter().enumerate() {
        m.mem_mut().write_u32(buf + 4 * i as u32, *v);
    }
    if range_ptr != 0 {
        let next = picked.last().map(|l| l + 1).unwrap_or(hi);
        let next = if picked.len() < max as usize { hi } else { next };
        m.mem_mut().write_u32(range_ptr, next);
        m.mem_mut().write_u32(range_ptr + 4, hi - next);
    }
    m.ret_u32(picked.len() as u32);
}

fn is_equal_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = other != NIL && m.objc.host::<IndexSet>(other).is_some() && indexes(m, this) == indexes(m, other);
    m.ret_bool(r);
}

fn is_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = indexes(m, this);
    let r = s.iter().fold(s.len() as u32, |h, v| h.wrapping_mul(31).wrapping_add(*v));
    m.ret_u32(r);
}

fn is_copy(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let s = indexes(m, this);
    let cls = objc::class_named(m, "NSIndexSet");
    let r = new_index_set(m, cls, s);
    m.ret_u32(r);
}

fn is_mutable_copy(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let s = indexes(m, this);
    let cls = objc::class_named(m, "NSMutableIndexSet");
    let r = new_index_set(m, cls, s);
    m.ret_u32(r);
}

fn ranges_of(s: &BTreeSet<u32>) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for v in s {
        match out.last_mut() {
            Some((start, len)) if *start + *len == *v => *len += 1,
            _ => out.push((*v, 1)),
        }
    }
    out
}

fn is_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = indexes(m, this);
    let parts: Vec<String> = ranges_of(&s).iter().map(|(a, l)| if *l == 1 { format!("{a}") } else { format!("{a}-{}", a + l - 1) }).collect();
    let text = format!("<{}: 0x{this:08x}>[number of indexes: {} (in {} ranges), indexes: ({})]", { let c = objc::isa(m, this); m.objc.class_name(c).to_string() }, s.len(), parts.len(), parts.join(" "));
    let r = new_autoreleased(m, &text);
    m.ret_u32(r);
}

fn is_enumerate(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    enumerate(m, this, block, false);
}

fn is_enumerate_options(m: &mut Machine) {
    let (this, _sel, opts, block): (Id, Sel, u32, GuestPtr) = m.args();
    enumerate(m, this, block, opts & 2 != 0);
}

fn enumerate(m: &mut Machine, this: Id, block: GuestPtr, reverse: bool) {
    let mut s: Vec<u32> = indexes(m, this).into_iter().collect();
    if reverse {
        s.reverse();
    }
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    for i in s {
        m.call_guest(invoke, &[block, i, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn is_index_passing(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let s: Vec<u32> = indexes(m, this).into_iter().collect();
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    let mut r = NOT_FOUND;
    for i in s {
        let hit = m.call_guest(invoke, &[block, i, stop]).0 & 0xff != 0;
        if hit {
            r = i;
            break;
        }
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
    m.ret_u32(r);
}

fn mis_add(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    indexes_mut(m, this).insert(i);
}

fn mis_add_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let o = indexes(m, other);
    indexes_mut(m, this).extend(o);
}

fn mis_add_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    indexes_mut(m, this).extend(range_set(loc, len));
}

fn mis_remove(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    indexes_mut(m, this).remove(&i);
}

fn mis_remove_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let o = indexes(m, other);
    indexes_mut(m, this).retain(|v| !o.contains(v));
}

fn mis_remove_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let end = loc.saturating_add(len);
    indexes_mut(m, this).retain(|v| *v < loc || *v >= end);
}

fn mis_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    indexes_mut(m, this).clear();
}

fn mis_shift(m: &mut Machine) {
    let (this, _sel, start, delta): (Id, Sel, u32, i32) = m.args();
    let s = indexes(m, this);
    let cut = start as i64 + delta.min(0) as i64;
    let mut out = BTreeSet::new();
    for v in s {
        if v < start {
            if (v as i64) < cut {
                out.insert(v);
            }
        } else {
            let n = v as i64 + delta as i64;
            if n >= 0 {
                out.insert(n as u32);
            }
        }
    }
    m.objc.set_host(this, IndexSet(out));
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSIndexSet",
        superclass: Some("NSObject"),
        class_methods: &[
            ("indexSet", is_class_index_set),
            ("indexSetWithIndex:", is_class_with_index),
            ("indexSetWithIndexesInRange:", is_class_with_range),
        ],
        instance_methods: &[
            ("init", is_init),
            ("initWithIndex:", is_init_index),
            ("initWithIndexesInRange:", is_init_range),
            ("initWithIndexSet:", is_init_set),
            ("count", is_count),
            ("firstIndex", is_first),
            ("lastIndex", is_last),
            ("containsIndex:", is_contains),
            ("containsIndexesInRange:", is_contains_range),
            ("containsIndexes:", is_contains_set),
            ("intersectsIndexesInRange:", is_intersects_range),
            ("countOfIndexesInRange:", is_count_in_range),
            ("indexGreaterThanIndex:", is_greater),
            ("indexGreaterThanOrEqualToIndex:", is_greater_eq),
            ("indexLessThanIndex:", is_less),
            ("indexLessThanOrEqualToIndex:", is_less_eq),
            ("getIndexes:maxCount:inIndexRange:", is_get_indexes),
            ("isEqualToIndexSet:", is_equal_set),
            ("isEqual:", is_equal_set),
            ("hash", is_hash),
            ("copyWithZone:", is_copy),
            ("mutableCopyWithZone:", is_mutable_copy),
            ("description", is_description),
            ("enumerateIndexesUsingBlock:", is_enumerate),
            ("enumerateIndexesWithOptions:usingBlock:", is_enumerate_options),
            ("indexPassingTest:", is_index_passing),
        ],
    },
    ClassTemplate {
        name: "NSMutableIndexSet",
        superclass: Some("NSIndexSet"),
        class_methods: &[],
        instance_methods: &[
            ("addIndex:", mis_add),
            ("addIndexes:", mis_add_set),
            ("addIndexesInRange:", mis_add_range),
            ("removeIndex:", mis_remove),
            ("removeIndexes:", mis_remove_set),
            ("removeIndexesInRange:", mis_remove_range),
            ("removeAllIndexes", mis_remove_all),
            ("shiftIndexesStartingAtIndex:by:", mis_shift),
        ],
    },
];

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSIndexSet",
        class_methods: &[("indexSetWithIndexSet:", is_class_with_set)],
        instance_methods: &[],
    },
];
