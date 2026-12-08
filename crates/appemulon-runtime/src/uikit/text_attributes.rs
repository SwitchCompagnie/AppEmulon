use super::{ext, ext_get, ext_take};
use crate::foundation::dictionary::get_str;
use crate::objc::{self, msg, CategoryTemplate, Id, Sel, NIL};
use crate::Machine;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct StateAttributes(Vec<(u32, Id)>);

pub fn exact(m: &Machine, obj: Id, state: u32) -> Id {
    ext_get::<StateAttributes>(m, obj).and_then(|s| s.0.iter().find(|(k, _)| *k == state).map(|(_, v)| *v)).unwrap_or(NIL)
}

pub fn resolved(m: &Machine, obj: Id, state: u32) -> Id {
    let r = exact(m, obj, state);
    if r != NIL {
        r
    } else {
        exact(m, obj, 0)
    }
}

pub fn value(m: &mut Machine, attrs: Id, keys: &[&str]) -> Id {
    if attrs == NIL {
        return NIL;
    }
    for k in keys {
        let v = get_str(m, attrs, k);
        if v != NIL {
            return v;
        }
    }
    NIL
}

pub fn font_of(m: &mut Machine, attrs: Id) -> Id {
    value(m, attrs, &["NSFont", "UITextAttributeFont"])
}

pub fn color_of(m: &mut Machine, attrs: Id) -> Id {
    value(m, attrs, &["NSColor", "UITextAttributeTextColor"])
}

fn store(m: &mut Machine, obj: Id, state: u32, attrs: Id) {
    let copy = if attrs == NIL { NIL } else { msg(m, attrs, "copy", &[]) };
    let list = &mut ext::<StateAttributes>(m, obj).0;
    let old = match list.iter().position(|(k, _)| *k == state) {
        Some(i) if copy == NIL => list.remove(i).1,
        Some(i) => std::mem::replace(&mut list[i].1, copy),
        None => {
            if copy != NIL {
                list.push((state, copy));
            }
            NIL
        }
    };
    objc::release(m, old);
}

fn set_title_text_attributes(m: &mut Machine) {
    let (this, _sel, attrs, state): (Id, Sel, Id, u32) = m.args();
    store(m, this, state, attrs);
    if objc::is_kind_of(m, this, "UIView") {
        super::view::set_needs_display(m, this);
    } else {
        super::navigation::item_changed(m, this);
    }
}

fn title_text_attributes(m: &mut Machine) {
    let (this, _sel, state): (Id, Sel, u32) = m.args();
    let r = exact(m, this, state);
    m.ret_u32(r);
}

pub fn release(m: &mut Machine, obj: Id) {
    if let Some(s) = ext_take::<StateAttributes>(m, obj) {
        for (_, a) in s.0 {
            objc::release(m, a);
        }
    }
}

const METHODS: &[(&str, crate::HostFn)] = &[("setTitleTextAttributes:forState:", set_title_text_attributes), ("titleTextAttributesForState:", title_text_attributes)];

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "UIBarItem", class_methods: &[], instance_methods: METHODS },
    CategoryTemplate { class: "UISegmentedControl", class_methods: &[], instance_methods: METHODS },
];
