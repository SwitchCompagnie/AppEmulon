use super::util::release_all;
use crate::objc::{self, alloc_object, autorelease, free_object, ClassTemplate, Id, Sel};
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct EnumData {
    items: Vec<Id>,
    pos: usize,
}

pub fn new_enumerator(m: &mut Machine, items: Vec<Id>) -> Id {
    super::util::retain_all(m, &items);
    let cls = objc::class_named(m, "NSEnumerator");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, EnumData { items, pos: 0 });
    autorelease(m, o)
}

fn next_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match m.objc.host_mut::<EnumData>(this) {
        Some(d) if d.pos < d.items.len() => {
            d.pos += 1;
            d.items[d.pos - 1]
        }
        _ => 0,
    };
    m.ret_u32(r);
}

fn all_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let rest = match m.objc.host_mut::<EnumData>(this) {
        Some(d) => {
            let r = d.items[d.pos..].to_vec();
            d.pos = d.items.len();
            r
        }
        None => Vec::new(),
    };
    let r = super::array::new_array_autoreleased(m, &rest);
    m.ret_u32(r);
}

fn count_by_enumerating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let rest = match m.objc.host_mut::<EnumData>(this) {
        Some(d) => {
            let r = d.items[d.pos..].to_vec();
            r
        }
        None => Vec::new(),
    };
    super::array::fast_enumerate(m, this, &rest, 0);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m
        .objc
        .host::<EnumData>(this)
        .map(|d| d.items.clone())
        .unwrap_or_default();
    release_all(m, &items);
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSEnumerator",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("nextObject", next_object),
        ("allObjects", all_objects),
        ("countByEnumeratingWithState:objects:count:", count_by_enumerating),
        ("dealloc", dealloc),
    ],
}];
