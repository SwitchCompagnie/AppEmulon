use super::geometry::Rect;
use super::scroll;
use super::view::{add_subview, bounds_of, remove_from_superview, set_frame, set_needs_layout, ViewData};
use super::{ext, ext_get, ext_take};
use crate::foundation::coder;
use crate::foundation::string::to_rust;
use crate::objc::{self, autorelease, msg, msg_class, CategoryTemplate, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use std::collections::HashMap;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct HeaderFooterData {
    reuse: Option<String>,
    content_view: Id,
    text_label: Id,
    detail_label: Id,
    background_view: Id,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum Source {
    Class(Class),
    Nib(Id),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Registry(HashMap<String, Source>);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Queue(HashMap<String, Vec<Id>>);

const LABEL_INSET: f32 = 15.0;

fn data(m: &mut Machine, v: Id) -> &mut HeaderFooterData {
    ext::<HeaderFooterData>(m, v)
}

pub fn reuse_identifier(m: &Machine, v: Id) -> Option<String> {
    ext_get::<HeaderFooterData>(m, v).and_then(|d| d.reuse.clone())
}

pub fn enqueue(m: &mut Machine, table: Id, v: Id) {
    if v == NIL {
        return;
    }
    remove_from_superview(m, v);
    match reuse_identifier(m, v) {
        Some(id) => {
            let list = ext::<Queue>(m, table).0.entry(id).or_default();
            if !list.contains(&v) {
                list.push(v);
                return;
            }
            objc::release(m, v);
        }
        None => objc::release(m, v),
    }
}

pub fn claim(m: &mut Machine, table: Id, v: Id) {
    let Some(id) = reuse_identifier(m, v) else { return };
    let removed = match super::ext_get_mut::<Queue>(m, table).and_then(|q| q.0.get_mut(&id)) {
        Some(list) => {
            let before = list.len();
            list.retain(|x| *x != v);
            before != list.len()
        }
        None => false,
    };
    if removed {
        objc::release(m, v);
    }
}

pub fn forget_table(m: &mut Machine, table: Id) {
    if let Some(q) = ext_take::<Queue>(m, table) {
        for list in q.0.values() {
            crate::foundation::util::release_all(m, list);
        }
    }
    if let Some(r) = ext_take::<Registry>(m, table) {
        for s in r.0.values() {
            if let Source::Nib(n) = s {
                objc::release(m, *n);
            }
        }
    }
}

fn register(m: &mut Machine, this: Id, ident: Id, src: Option<Source>) {
    let key = to_rust(m, ident);
    if let Some(Source::Nib(n)) = src {
        objc::retain(m, n);
    }
    let old = match src {
        Some(s) => ext::<Registry>(m, this).0.insert(key, s),
        None => ext::<Registry>(m, this).0.remove(&key),
    };
    if let Some(Source::Nib(n)) = old {
        objc::release(m, n);
    }
}

fn register_class(m: &mut Machine) {
    let (this, _sel, cls, ident): (Id, Sel, Class, Id) = m.args();
    register(m, this, ident, (cls != NIL).then_some(Source::Class(cls)));
}

fn register_nib(m: &mut Machine) {
    let (this, _sel, nib, ident): (Id, Sel, Id, Id) = m.args();
    register(m, this, ident, (nib != NIL).then_some(Source::Nib(nib)));
}

fn make_registered(m: &mut Machine, this: Id, key: &str, ident: Id) -> Option<Id> {
    let src = ext_get::<Registry>(m, this).and_then(|r| r.0.get(key).copied())?;
    let v = match src {
        Source::Class(cls) => {
            let o = msg(m, cls, "alloc", &[]);
            msg(m, o, "initWithReuseIdentifier:", &[ident])
        }
        Source::Nib(nib) => {
            let arr = msg(m, nib, "instantiateWithOwner:options:", &[NIL, NIL]);
            let objs = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
            let views: Vec<Id> = objs.into_iter().filter(|o| objc::is_kind_of(m, *o, "UITableViewHeaderFooterView")).collect();
            if views.len() != 1 {
                let reason = format!("invalid nib registered for identifier ({key}) - nib must contain exactly one top level object which must be a UITableViewHeaderFooterView instance");
                objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
            }
            objc::retain(m, views[0])
        }
    };
    if v != NIL && reuse_identifier(m, v).is_none() {
        data(m, v).reuse = Some(key.to_string());
    }
    Some(v)
}

fn dequeue(m: &mut Machine) {
    let (this, _sel, ident): (Id, Sel, Id) = m.args();
    let key = to_rust(m, ident);
    let queued = super::ext_get_mut::<Queue>(m, this).and_then(|q| q.0.get_mut(&key)).and_then(|l| l.pop());
    let v = match queued {
        Some(v) => {
            msg(m, v, "prepareForReuse", &[]);
            Some(v)
        }
        None => make_registered(m, this, &key, ident),
    };
    let r = match v {
        Some(v) => autorelease(m, v),
        None => NIL,
    };
    m.ret_u32(r);
}

fn add_content_view(m: &mut Machine, this: Id) {
    let b = bounds_of(m, this);
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
    msg(m, v, "setAutoresizingMask:", &[18]);
    add_subview(m, this, v);
    data(m, this).content_view = v;
}

fn setup(m: &mut Machine, this: Id, reuse: Id) {
    let reuse = if reuse == NIL { None } else { Some(to_rust(m, reuse)) };
    data(m, this).reuse = reuse;
    add_content_view(m, this);
    let bg = super::color::new_color(m, super::color::ColorData { r: 0.97, g: 0.97, b: 0.97, a: 1.0 });
    let old = m.objc.host_mut::<ViewData>(this).map(|d| std::mem::replace(&mut d.background, bg)).unwrap_or(NIL);
    objc::release(m, old);
}

fn init_with_reuse(m: &mut Machine) {
    let (this, _sel, reuse): (Id, Sel, Id) = m.args();
    let r = scroll::call_view(m, this, "initWithFrame:", &[0, 0, 320f32.to_bits(), 22f32.to_bits()]);
    if r != NIL {
        setup(m, r, reuse);
    }
    m.ret_u32(r);
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = scroll::call_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    if r != NIL {
        setup(m, r, NIL);
    }
    m.ret_u32(r);
}

fn init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    super::nib::decode_view(m, this, c);
    let content = coder::decode_object(m, c, "UIContentView");
    let reuse = coder::decode_string(m, c, "UIReuseIdentifier");
    data(m, this).reuse = reuse;
    if content == NIL {
        add_content_view(m, this);
    } else {
        let content = objc::retain(m, content);
        data(m, this).content_view = content;
    }
    m.ret_u32(this);
}

fn reuse_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match reuse_identifier(m, this) {
        Some(s) => crate::foundation::string::new_autoreleased(m, &s),
        None => NIL,
    };
    m.ret_u32(r);
}

fn content_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).content_view;
    m.ret_u32(r);
}

fn lazy_label(m: &mut Machine, this: Id, detail: bool) -> Id {
    let existing = if detail { data(m, this).detail_label } else { data(m, this).text_label };
    if existing != NIL {
        return existing;
    }
    let l = msg_class(m, "UILabel", "alloc", &[]);
    let l = msg(m, l, "initWithFrame:", &[0, 0, 0, 0]);
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, l, "setBackgroundColor:", &[clear]);
    let font = if detail { msg_class(m, "UIFont", "systemFontOfSize:", &[12f32.to_bits()]) } else { msg_class(m, "UIFont", "boldSystemFontOfSize:", &[14f32.to_bits()]) };
    msg(m, l, "setFont:", &[font]);
    let color = msg_class(m, "UIColor", "colorWithWhite:alpha:", &[0.43f32.to_bits(), 1f32.to_bits()]);
    msg(m, l, "setTextColor:", &[color]);
    let content = data(m, this).content_view;
    add_subview(m, if content != NIL { content } else { this }, l);
    if detail {
        data(m, this).detail_label = l;
    } else {
        data(m, this).text_label = l;
    }
    set_needs_layout(m, this);
    l
}

fn text_label(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = lazy_label(m, this, false);
    m.ret_u32(r);
}

fn detail_label(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = lazy_label(m, this, true);
    m.ret_u32(r);
}

fn background_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).background_view;
    m.ret_u32(r);
}

fn set_background_view(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut data(m, this).background_view, v);
    if old != NIL && old != v {
        remove_from_superview(m, old);
    }
    objc::release(m, old);
    set_needs_layout(m, this);
}

fn layout_subviews(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = bounds_of(m, this);
    let full = Rect::new(0.0, 0.0, b.w, b.h);
    let (content, tl, dl, bg) = {
        let d = data(m, this);
        (d.content_view, d.text_label, d.detail_label, d.background_view)
    };
    if bg != NIL {
        set_frame(m, bg, full);
        msg(m, this, "insertSubview:atIndex:", &[bg, 0]);
    }
    if content != NIL {
        set_frame(m, content, full);
    }
    let w = (b.w - 2.0 * LABEL_INSET).max(0.0);
    match (tl != NIL, dl != NIL) {
        (true, true) => {
            set_frame(m, tl, Rect::new(LABEL_INSET, 0.0, w, b.h * 0.6));
            set_frame(m, dl, Rect::new(LABEL_INSET, b.h * 0.6, w, b.h * 0.4));
        }
        (true, false) => set_frame(m, tl, Rect::new(LABEL_INSET, 0.0, w, b.h)),
        (false, true) => set_frame(m, dl, Rect::new(LABEL_INSET, 0.0, w, b.h)),
        (false, false) => {}
    }
}

fn prepare_for_reuse(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<HeaderFooterData>(m, this) {
        crate::foundation::util::release_all(m, &[d.content_view, d.text_label, d.detail_label, d.background_view]);
    }
    scroll::call_view(m, this, "dealloc", &[]);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UITableViewHeaderFooterView",
    superclass: Some("UIView"),
    class_methods: &[],
    instance_methods: &[
        ("initWithReuseIdentifier:", init_with_reuse),
        ("initWithFrame:", init_with_frame),
        ("initWithCoder:", init_with_coder),
        ("reuseIdentifier", reuse_id),
        ("contentView", content_view),
        ("textLabel", text_label),
        ("detailTextLabel", detail_label),
        ("backgroundView", background_view),
        ("setBackgroundView:", set_background_view),
        ("layoutSubviews", layout_subviews),
        ("prepareForReuse", prepare_for_reuse),
        ("dealloc", dealloc),
    ],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UITableView",
    class_methods: &[],
    instance_methods: &[
        ("registerClass:forHeaderFooterViewReuseIdentifier:", register_class),
        ("registerNib:forHeaderFooterViewReuseIdentifier:", register_nib),
        ("dequeueReusableHeaderFooterViewWithIdentifier:", dequeue),
    ],
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn header_footer_views_are_registered_dequeued_and_reused() {
        let mut b = Bench::new();
        let t = b.class_msg("UITableView", "alloc", &[]);
        let t = b.msg(t, "initWithFrame:style:", &[0, 0, 320f32.to_bits(), 480f32.to_bits(), 0]);
        let ident = b.string("head");
        assert_eq!(b.msg(t, "dequeueReusableHeaderFooterViewWithIdentifier:", &[ident]), NIL);
        let cls = objc::class_named(&b.m, "UITableViewHeaderFooterView");
        b.msg(t, "registerClass:forHeaderFooterViewReuseIdentifier:", &[cls, ident]);
        let v = b.msg(t, "dequeueReusableHeaderFooterViewWithIdentifier:", &[ident]);
        assert!(objc::is_kind_of(&b.m, v, "UITableViewHeaderFooterView"));
        let rid = b.msg(v, "reuseIdentifier", &[]);
        assert_eq!(b.to_string(rid).as_deref(), Some("head"));
        assert_ne!(b.msg(v, "contentView", &[]), NIL);
        let label = b.msg(v, "textLabel", &[]);
        assert_eq!(b.msg(label, "superview", &[]), b.msg(v, "contentView", &[]));
        objc::retain(&mut b.m, v);
        enqueue(&mut b.m, t, v);
        assert_eq!(b.msg(t, "dequeueReusableHeaderFooterViewWithIdentifier:", &[ident]), v);
    }
}
