use super::geometry::Rect;
use super::view::{add_subview, bounds_of, remove_from_superview, set_frame, set_needs_display};
use super::{ext, ext_get, ext_take};
use crate::objc::{self, msg, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

const HEIGHT: f32 = 60.0;
const PULL: f32 = 80.0;
const VALUE_CHANGED: u32 = 1 << 12;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct RefreshData {
    refreshing: bool,
    tint: Id,
    title: Id,
    scroll: Id,
    added_inset: f32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Attached(Id);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Owned(Id);

fn data(m: &mut Machine, v: Id) -> &mut RefreshData {
    ext::<RefreshData>(m, v)
}

fn call_control(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIControl");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = call_control(m, this, "initWithFrame:", &[0, 0, 320f32.to_bits(), HEIGHT.to_bits()]);
    if r != NIL {
        data(m, r);
    }
    m.ret_u32(r);
}

fn shift_inset(m: &mut Machine, scroll: Id, by: f32) {
    if scroll == NIL || !super::scroll::is_scroll_view(m, scroll) {
        return;
    }
    super::scroll::data(m, scroll).inset[0] += by;
}

pub fn begin(m: &mut Machine, this: Id) {
    if data(m, this).refreshing {
        return;
    }
    let scroll = data(m, this).scroll;
    let d = data(m, this);
    d.refreshing = true;
    d.added_inset = if scroll != NIL { HEIGHT } else { 0.0 };
    shift_inset(m, scroll, HEIGHT);
    set_needs_display(m, this);
}

fn begin_refreshing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    begin(m, this);
}

fn end_refreshing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if !data(m, this).refreshing {
        return;
    }
    let scroll = data(m, this).scroll;
    let d = data(m, this);
    d.refreshing = false;
    let added = std::mem::take(&mut d.added_inset);
    shift_inset(m, scroll, -added);
    if scroll != NIL && super::scroll::is_scroll_view(m, scroll) {
        let off = super::scroll::offset(m, scroll);
        let top = -super::scroll::data(m, scroll).inset[0];
        if off.y < top {
            super::scroll::set_offset(m, scroll, super::geometry::Point { x: off.x, y: top });
        }
    }
    set_needs_display(m, this);
}

fn is_refreshing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).refreshing;
    m.ret_bool(r);
}

fn tint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).tint;
    m.ret_u32(r);
}

fn set_tint(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut data(m, this).tint, c);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).title;
    m.ret_u32(r);
}

fn set_title(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = if t == NIL { NIL } else { msg(m, t, "copy", &[]) };
    let old = std::mem::replace(&mut data(m, this).title, t);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let (refreshing, tint, title) = {
        let d = data(m, this);
        (d.refreshing, d.tint, d.title)
    };
    let color = if tint != NIL {
        let c = super::color::color_of(m, tint);
        [c.r, c.g, c.b, c.a]
    } else {
        [0.45, 0.45, 0.48, 1.0]
    };
    let mid = b.x + b.w / 2.0;
    if refreshing {
        let phase = (m.now_seconds() * 12.0) as usize % 12;
        for i in 0..12 {
            let angle = i as f32 * std::f32::consts::TAU / 12.0;
            let (s, c) = angle.sin_cos();
            let fade = ((i + 12 - phase) % 12) as f32 / 12.0;
            let alpha = color[3] * (0.25 + 0.75 * (1.0 - fade));
            let r = Rect::new(mid + c * 8.0 - 1.5, b.y + 20.0 + s * 8.0 - 1.5, 3.0, 3.0);
            crate::frameworks::cg::fill_rect_rgba(m, ctx, r, [color[0], color[1], color[2], alpha]);
        }
        set_needs_display(m, this);
    }
    if title != NIL {
        let s = msg(m, title, "string", &[]);
        let text = crate::foundation::string::to_rust(m, s);
        let font = crate::objc::msg_class(m, "UIFont", "systemFontOfSize:", &[12f32.to_bits()]);
        crate::frameworks::cg::set_fill_rgba(m, ctx, color);
        super::strings::draw_text_block(m, ctx, &text, font, Rect::new(b.x + 8.0, b.y + 36.0, b.w - 16.0, 18.0), (1, 1), true);
    }
}

pub fn attach(m: &mut Machine, control: Id, scroll: Id) {
    if let Some(old) = ext_take::<Attached>(m, scroll) {
        if old.0 != NIL && old.0 != control {
            data(m, old.0).scroll = NIL;
            remove_from_superview(m, old.0);
        }
    }
    if control == NIL {
        return;
    }
    ext::<Attached>(m, scroll).0 = control;
    data(m, control).scroll = scroll;
    let w = bounds_of(m, scroll).w;
    set_frame(m, control, Rect::new(0.0, -HEIGHT, w, HEIGHT));
    msg(m, control, "setAutoresizingMask:", &[2]);
    add_subview(m, scroll, control);
}

pub fn released_drag(m: &mut Machine, scroll: Id) {
    let Some(control) = ext_get::<Attached>(m, scroll).map(|a| a.0) else {
        return;
    };
    if control == NIL || data(m, control).refreshing || msg(m, control, "isEnabled", &[]) & 0xff == 0 {
        return;
    }
    let off = super::scroll::offset(m, scroll);
    let top = -super::scroll::data(m, scroll).inset[0];
    if top - off.y >= PULL {
        begin(m, control);
        super::controls::send_actions(m, control, VALUE_CHANGED, NIL);
    }
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<RefreshData>(m, this) {
        if d.scroll != NIL && ext_get::<Attached>(m, d.scroll).is_some_and(|a| a.0 == this) {
            ext_take::<Attached>(m, d.scroll);
        }
        crate::foundation::util::release_all(m, &[d.tint, d.title]);
    }
    call_control(m, this, "dealloc", &[]);
}

fn tvc_refresh_control(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Owned>(m, this).map(|o| o.0).unwrap_or(NIL);
    m.ret_u32(r);
}

fn tvc_set_refresh_control(m: &mut Machine) {
    let (this, _sel, control): (Id, Sel, Id) = m.args();
    let control = objc::retain(m, control);
    let old = std::mem::replace(&mut ext::<Owned>(m, this).0, control);
    let table = msg(m, this, "tableView", &[]);
    if old != NIL && old != control {
        if ext_get::<RefreshData>(m, old).is_some() {
            data(m, old).scroll = NIL;
        }
        remove_from_superview(m, old);
    }
    if table != NIL {
        attach(m, control, table);
    }
    objc::release(m, old);
}

pub fn release_owned(m: &mut Machine, vc: Id) {
    if let Some(o) = ext_take::<Owned>(m, vc) {
        objc::release(m, o.0);
    }
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UIRefreshControl",
    superclass: Some("UIControl"),
    class_methods: &[],
    instance_methods: &[
        ("init", init),
        ("beginRefreshing", begin_refreshing),
        ("endRefreshing", end_refreshing),
        ("isRefreshing", is_refreshing),
        ("tintColor", tint),
        ("setTintColor:", set_tint),
        ("attributedTitle", title),
        ("setAttributedTitle:", set_title),
        ("drawRect:", draw),
        ("dealloc", dealloc),
    ],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UITableViewController",
    class_methods: &[],
    instance_methods: &[("refreshControl", tvc_refresh_control), ("setRefreshControl:", tvc_set_refresh_control)],
}];
