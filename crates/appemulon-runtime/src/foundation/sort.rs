use crate::objc::{self, alloc_object, autorelease, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SortDescriptor {
    key: Id,
    ascending: bool,
    selector: Sel,
}

pub fn compare_with_descriptors(m: &mut Machine, descs: &[Id], a: Id, b: Id) -> i32 {
    for d in descs {
        let Some((key, asc, s)) = m.objc.host::<SortDescriptor>(*d).map(|x| (x.key, x.ascending, x.selector)) else {
            continue;
        };
        let (va, vb) = if key == NIL {
            (a, b)
        } else {
            (
                objc::msg(m, a, "valueForKeyPath:", &[key]),
                objc::msg(m, b, "valueForKeyPath:", &[key]),
            )
        };
        let c = if va == NIL && vb == NIL {
            0
        } else if va == NIL {
            -1
        } else if vb == NIL {
            1
        } else {
            objc::msg_send(m, va, s, &[vb]).0 as i32
        };
        if c != 0 {
            return if asc { c } else { -c };
        }
    }
    0
}

fn make(m: &mut Machine, this: Id, key: Id, asc: bool, s: Sel) -> Id {
    let key = objc::retain(m, key);
    m.objc.set_host(this, SortDescriptor { key, ascending: asc, selector: s });
    this
}

fn sort_descriptor_with_key(m: &mut Machine) {
    let (cls, _sel, key, asc): (Class, Sel, Id, bool) = m.args();
    let s = objc::sel(m, "compare:");
    let o = alloc_object(m, cls);
    make(m, o, key, asc, s);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn sort_descriptor_with_key_selector(m: &mut Machine) {
    let (cls, _sel, key, asc, s): (Class, Sel, Id, bool, Sel) = m.args();
    let o = alloc_object(m, cls);
    make(m, o, key, asc, s);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_key(m: &mut Machine) {
    let (this, _sel, key, asc): (Id, Sel, Id, bool) = m.args();
    let s = objc::sel(m, "compare:");
    let r = make(m, this, key, asc, s);
    m.ret_u32(r);
}

fn init_with_key_selector(m: &mut Machine) {
    let (this, _sel, key, asc, s): (Id, Sel, Id, bool, Sel) = m.args();
    let r = make(m, this, key, asc, s);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(k) = m.objc.host::<SortDescriptor>(this).map(|d| d.key) {
        objc::release(m, k);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSSortDescriptor",
    superclass: Some("NSObject"),
    class_methods: &[
        ("sortDescriptorWithKey:ascending:", sort_descriptor_with_key),
        ("sortDescriptorWithKey:ascending:selector:", sort_descriptor_with_key_selector),
    ],
    instance_methods: &[
        ("initWithKey:ascending:", init_with_key),
        ("initWithKey:ascending:selector:", init_with_key_selector),
        ("dealloc", dealloc),
    ],
}];
