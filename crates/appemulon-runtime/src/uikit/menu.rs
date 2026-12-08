use super::geometry::{Point, Rect};
use super::view::{add_subview, bounds_of, remove_from_superview, set_frame, to_window, from_window, view_data, window_of};
use super::{ext, ext_get, ext_take};
use crate::foundation::string::{get_or_constant, new_autoreleased, to_rust};
use crate::objc::{self, msg, msg_class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

const SYSTEM: [(&str, &str); 6] = [("cut:", "Cut"), ("copy:", "Copy"), ("paste:", "Paste"), ("select:", "Select"), ("selectAll:", "Select All"), ("delete:", "Delete")];
const BUTTON_H: f32 = 36.0;
const ARROW: f32 = 10.0;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MenuData {
    visible: bool,
    target: Rect,
    view: Id,
    items: Id,
    arrow: i32,
    frame: Rect,
    callout: Id,
    actions: Vec<Sel>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Shared(Id);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ItemData {
    title: Id,
    action: Sel,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CalloutOwner(Id);

fn data(m: &mut Machine, this: Id) -> &mut MenuData {
    ext::<MenuData>(m, this)
}

fn shared_menu(m: &mut Machine) -> Id {
    let cls = objc::class_named(m, "UIMenuController");
    if let Some(s) = ext_get::<Shared>(m, cls) {
        return s.0;
    }
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    ext::<Shared>(m, cls).0 = o;
    o
}

fn shared(m: &mut Machine) {
    let r = shared_menu(m);
    m.ret_u32(r);
}

fn post(m: &mut Machine, name: &str, obj: Id) {
    let n = get_or_constant(m, name);
    let note = crate::foundation::notification::new_notification(m, n, obj, NIL);
    crate::foundation::notification::post(m, note);
}

fn can_perform(m: &mut Machine, responder: Id, action: Sel, sender: Id) -> bool {
    if responder == NIL {
        return false;
    }
    if objc::responds_to(m, responder, "canPerformAction:withSender:") {
        return msg(m, responder, "canPerformAction:withSender:", &[action, sender]) & 0xff != 0;
    }
    let cls = objc::isa(m, responder);
    m.objc.lookup_imp(cls, action).is_some()
}

fn responder_for(m: &mut Machine, action: Sel, sender: Id) -> Id {
    let mut cur = m.fw.uikit.first_responder;
    for _ in 0..64 {
        if cur == NIL {
            break;
        }
        if can_perform(m, cur, action, sender) {
            return cur;
        }
        cur = msg(m, cur, "nextResponder", &[]);
    }
    NIL
}

fn available(m: &mut Machine, this: Id) -> Vec<(Sel, String)> {
    let mut out = Vec::new();
    for (sel, title) in SYSTEM {
        let s = objc::sel(m, sel);
        if responder_for(m, s, this) != NIL {
            out.push((s, title.to_string()));
        }
    }
    let items = data(m, this).items;
    let custom = if items == NIL { Vec::new() } else { crate::foundation::array::items_of(m, items) };
    for it in custom {
        let Some((title, action)) = ext_get::<ItemData>(m, it).map(|d| (d.title, d.action)) else {
            continue;
        };
        if action != 0 && responder_for(m, action, this) != NIL {
            let t = to_rust(m, title);
            out.push((action, t));
        }
    }
    out
}

fn interface_root(m: &Machine, v: Id) -> Id {
    let mut cur = v;
    loop {
        let sup = view_data(m, cur).map(|d| d.superview).unwrap_or(NIL);
        if sup == NIL || objc::is_kind_of(m, sup, "UIWindow") {
            return cur;
        }
        cur = sup;
    }
}

fn rect_in(m: &Machine, from: Id, to: Id, r: Rect) -> Rect {
    let corners = [(r.x, r.y), (r.x + r.w, r.y), (r.x, r.y + r.h), (r.x + r.w, r.y + r.h)];
    let pts: Vec<Point> = corners.iter().map(|(x, y)| from_window(m, to, to_window(m, from, Point { x: *x, y: *y }))).collect();
    let x0 = pts.iter().map(|p| p.x).fold(f32::MAX, f32::min);
    let y0 = pts.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    let x1 = pts.iter().map(|p| p.x).fold(f32::MIN, f32::max);
    let y1 = pts.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

pub fn place(target: Rect, width: f32, area: Rect, arrow: i32) -> (Rect, bool) {
    let h = BUTTON_H + ARROW;
    let x = (target.x + target.w / 2.0 - width / 2.0).clamp(area.x, (area.x + area.w - width).max(area.x));
    let above = target.y - h;
    let below = target.y + target.h;
    let up = match arrow {
        1 => true,
        2 => false,
        _ => above < area.y,
    };
    if up {
        (Rect::new(x, below.min(area.y + area.h - h), width, h), true)
    } else {
        (Rect::new(x, above.max(area.y), width, h), false)
    }
}

fn button_width(title: &str) -> f32 {
    super::strings::text_width(title, 14.0, false) + 24.0
}

fn show(m: &mut Machine, this: Id) {
    let view = data(m, this).view;
    if view == NIL || window_of(m, view) == NIL {
        return;
    }
    let entries = available(m, this);
    if entries.is_empty() {
        return;
    }
    post(m, "UIMenuControllerWillShowMenuNotification", this);
    let root = interface_root(m, view);
    let target = data(m, this).target;
    let target = rect_in(m, view, root, target);
    let widths: Vec<f32> = entries.iter().map(|(_, t)| button_width(t)).collect();
    let total: f32 = widths.iter().sum();
    let arrow = data(m, this).arrow;
    let area = bounds_of(m, root);
    let (frame, pointing_up) = place(target, total, area, arrow);
    let cls = objc::class_named(m, "_UIMenuCalloutView");
    let callout = msg(m, cls, "alloc", &[]);
    let callout = msg(m, callout, "initWithFrame:", &[frame.x.to_bits(), frame.y.to_bits(), frame.w.to_bits(), frame.h.to_bits()]);
    ext::<CalloutOwner>(m, callout).0 = this;
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, callout, "setBackgroundColor:", &[clear]);
    let fill = msg_class(m, "UIColor", "colorWithWhite:alpha:", &[0.1f32.to_bits(), 0.92f32.to_bits()]);
    let white = msg_class(m, "UIColor", "whiteColor", &[]);
    let action = objc::sel(m, "_appemulonMenuItem:");
    let mut x = 0.0;
    let y = if pointing_up { ARROW } else { 0.0 };
    for (i, ((_, title), w)) in entries.iter().zip(&widths).enumerate() {
        let b = msg_class(m, "UIButton", "buttonWithType:", &[0]);
        set_frame(m, b, Rect::new(x, y, *w - 1.0, BUTTON_H));
        msg(m, b, "setBackgroundColor:", &[fill]);
        let t = new_autoreleased(m, title);
        msg(m, b, "setTitle:forState:", &[t, 0]);
        msg(m, b, "setTitleColor:forState:", &[white, 0]);
        let font = msg_class(m, "UIFont", "systemFontOfSize:", &[14f32.to_bits()]);
        let label = msg(m, b, "titleLabel", &[]);
        msg(m, label, "setFont:", &[font]);
        msg(m, b, "setTag:", &[i as u32]);
        msg(m, b, "addTarget:action:forControlEvents:", &[callout, action, 1 << 6]);
        add_subview(m, callout, b);
        x += w;
    }
    let arrow_x = (target.x + target.w / 2.0 - frame.x).clamp(ARROW, (frame.w - ARROW).max(ARROW));
    let tip = msg_class(m, "UIView", "alloc", &[]);
    let ay = if pointing_up { 0.0 } else { BUTTON_H };
    let tip = msg(m, tip, "initWithFrame:", &[(arrow_x - ARROW / 2.0).to_bits(), ay.to_bits(), ARROW.to_bits(), ARROW.to_bits()]);
    msg(m, tip, "setBackgroundColor:", &[fill]);
    add_subview(m, callout, tip);
    objc::release(m, tip);
    add_subview(m, root, callout);
    let window_frame = rect_in(m, root, window_of(m, root), frame);
    let d = data(m, this);
    d.callout = callout;
    d.actions = entries.iter().map(|(s, _)| *s).collect();
    d.frame = window_frame;
    d.visible = true;
    post(m, "UIMenuControllerDidShowMenuNotification", this);
}

fn hide(m: &mut Machine, this: Id) {
    if !data(m, this).visible {
        return;
    }
    post(m, "UIMenuControllerWillHideMenuNotification", this);
    let callout = std::mem::take(&mut data(m, this).callout);
    data(m, this).visible = false;
    if callout != NIL {
        ext_take::<CalloutOwner>(m, callout);
        remove_from_superview(m, callout);
        objc::release(m, callout);
    }
    post(m, "UIMenuControllerDidHideMenuNotification", this);
}

fn set_visible(m: &mut Machine, this: Id, on: bool) {
    if on == data(m, this).visible {
        return;
    }
    if on {
        show(m, this);
    } else {
        hide(m, this);
    }
}

fn is_visible(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).visible;
    m.ret_bool(r);
}

fn set_menu_visible(m: &mut Machine) {
    let (this, _sel, on): (Id, Sel, bool) = m.args();
    set_visible(m, this, on);
}

fn set_menu_visible_animated(m: &mut Machine) {
    let (this, _sel, on, _animated): (Id, Sel, bool, bool) = m.args();
    set_visible(m, this, on);
}

fn set_target_rect(m: &mut Machine) {
    let (this, _sel, r, view): (Id, Sel, Rect, Id) = m.args();
    let d = data(m, this);
    d.target = r;
    d.view = view;
}

fn menu_frame(m: &mut Machine) {
    let (dest, (this, _sel)): (appemulon_cpu::GuestPtr, (Id, Sel)) = m.args_stret();
    let r = data(m, this).frame;
    m.ret_struct(dest, r);
}

fn menu_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).items;
    m.ret_u32(r);
}

fn set_menu_items(m: &mut Machine) {
    let (this, _sel, items): (Id, Sel, Id) = m.args();
    let items = if items == NIL { NIL } else { msg(m, items, "copy", &[]) };
    let old = std::mem::replace(&mut data(m, this).items, items);
    objc::release(m, old);
}

fn arrow_direction(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).arrow;
    m.ret_i32(r);
}

fn set_arrow_direction(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    data(m, this).arrow = v;
}

fn update(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if data(m, this).visible {
        hide_silently(m, this);
        show(m, this);
    }
}

fn hide_silently(m: &mut Machine, this: Id) {
    let callout = std::mem::take(&mut data(m, this).callout);
    data(m, this).visible = false;
    if callout != NIL {
        ext_take::<CalloutOwner>(m, callout);
        remove_from_superview(m, callout);
        objc::release(m, callout);
    }
}

fn callout_pressed(m: &mut Machine) {
    let (this, _sel, sender): (Id, Sel, Id) = m.args();
    let Some(menu) = ext_get::<CalloutOwner>(m, this).map(|o| o.0) else {
        return;
    };
    let index = msg(m, sender, "tag", &[]) as usize;
    let Some(action) = data(m, menu).actions.get(index).copied() else {
        return;
    };
    hide(m, menu);
    let target = responder_for(m, action, menu);
    if target != NIL {
        objc::msg_send(m, target, action, &[menu]);
    }
}

fn item_init(m: &mut Machine) {
    let (this, _sel, title, action): (Id, Sel, Id, Sel) = m.args();
    let title = if title == NIL { NIL } else { msg(m, title, "copy", &[]) };
    *ext::<ItemData>(m, this) = ItemData { title, action };
    m.ret_u32(this);
}

fn item_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ItemData>(m, this).title;
    m.ret_u32(r);
}

fn item_set_title(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = if t == NIL { NIL } else { msg(m, t, "copy", &[]) };
    let old = std::mem::replace(&mut ext::<ItemData>(m, this).title, t);
    objc::release(m, old);
}

fn item_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ItemData>(m, this).action;
    m.ret_u32(r);
}

fn item_set_action(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Sel) = m.args();
    ext::<ItemData>(m, this).action = a;
}

fn item_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ItemData>(m, this) {
        objc::release(m, d.title);
    }
    let cls = objc::class_named(m, "NSObject");
    let imp = m.objc.lookup_imp(cls, sel).unwrap_or(0);
    objc::call_imp(m, imp, &[this, sel]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIMenuController",
        superclass: Some("NSObject"),
        class_methods: &[("sharedMenuController", shared)],
        instance_methods: &[
            ("isMenuVisible", is_visible),
            ("setMenuVisible:", set_menu_visible),
            ("setMenuVisible:animated:", set_menu_visible_animated),
            ("setTargetRect:inView:", set_target_rect),
            ("menuFrame", menu_frame),
            ("menuItems", menu_items),
            ("setMenuItems:", set_menu_items),
            ("arrowDirection", arrow_direction),
            ("setArrowDirection:", set_arrow_direction),
            ("update", update),
        ],
    },
    ClassTemplate {
        name: "UIMenuItem",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithTitle:action:", item_init),
            ("title", item_title),
            ("setTitle:", item_set_title),
            ("action", item_action),
            ("setAction:", item_set_action),
            ("dealloc", item_dealloc),
        ],
    },
    ClassTemplate {
        name: "_UIMenuCalloutView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[("_appemulonMenuItem:", callout_pressed)],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callout_sits_above_unless_there_is_no_room() {
        let area = Rect::new(0.0, 0.0, 320.0, 480.0);
        let (r, up) = place(Rect::new(100.0, 200.0, 40.0, 20.0), 120.0, area, 0);
        assert!(!up);
        assert_eq!((r.x, r.y), (60.0, 200.0 - BUTTON_H - ARROW));
        let (r, up) = place(Rect::new(0.0, 10.0, 40.0, 20.0), 120.0, area, 0);
        assert!(up);
        assert_eq!((r.x, r.y), (0.0, 30.0));
        let (_, up) = place(Rect::new(100.0, 200.0, 40.0, 20.0), 120.0, area, 1);
        assert!(up);
        let (_, up) = place(Rect::new(100.0, 200.0, 40.0, 20.0), 120.0, area, 2);
        assert!(!up);
    }
}
