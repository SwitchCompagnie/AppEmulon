use super::controller::{loaded_view, VcLinks};
use super::geometry::{Affine, Point, Rect};
use super::view::{add_subview, bounds_of, set_frame, to_window, view_data, window_of};
use super::{ext, ext_get, ext_take};
use crate::objc::{self, msg, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Guide {
    vc: Id,
    top: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Guides {
    top: Id,
    bottom: Id,
}

pub fn interface_point(orientation: i32, screen: Rect, p: Point) -> Point {
    let landscape = matches!(orientation, 3 | 4);
    let (iw, ih) = if landscape { (screen.h, screen.w) } else { (screen.w, screen.h) };
    let angle = super::orientation_angle(orientation);
    let back = if angle == 0.0 { Affine::IDENTITY } else { Affine::rotate(-angle) };
    let (dx, dy) = back.apply(p.x - (screen.x + screen.w / 2.0), p.y - (screen.y + screen.h / 2.0));
    Point { x: iw / 2.0 + dx, y: ih / 2.0 + dy }
}

fn orientation(m: &Machine) -> i32 {
    let o = m.fw.uikit.status_bar_orientation;
    if super::orientation::is_valid(o) {
        o
    } else {
        1
    }
}

fn interface_height(m: &Machine) -> f32 {
    let s = super::screen_bounds();
    if matches!(orientation(m), 3 | 4) {
        s.w
    } else {
        s.h
    }
}

fn interface_rect_of(m: &Machine, v: Id) -> Rect {
    let b = bounds_of(m, v);
    let o = orientation(m);
    let screen = super::screen_bounds();
    let corners = [(b.x, b.y), (b.x + b.w, b.y), (b.x, b.y + b.h), (b.x + b.w, b.y + b.h)];
    let pts: Vec<Point> = corners.iter().map(|(x, y)| interface_point(o, screen, to_window(m, v, Point { x: *x, y: *y }))).collect();
    let x0 = pts.iter().map(|p| p.x).fold(f32::MAX, f32::min);
    let y0 = pts.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    let x1 = pts.iter().map(|p| p.x).fold(f32::MIN, f32::max);
    let y1 = pts.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn shown(m: &Machine, v: Id) -> bool {
    let mut cur = v;
    while cur != NIL {
        match view_data(m, cur) {
            Some(d) if d.hidden => return false,
            Some(d) => cur = d.superview,
            None => return false,
        }
    }
    v != NIL && window_of(m, v) != NIL
}

fn containers(m: &Machine, vc: Id) -> Vec<Id> {
    let mut out = Vec::new();
    let mut cur = ext_get::<VcLinks>(m, vc).map(|l| l.parent).unwrap_or(NIL);
    for _ in 0..64 {
        if cur == NIL {
            break;
        }
        out.push(cur);
        cur = ext_get::<VcLinks>(m, cur).map(|l| l.parent).unwrap_or(NIL);
    }
    out
}

pub fn length(m: &mut Machine, vc: Id, top: bool) -> f32 {
    let v = loaded_view(m, vc);
    if v == NIL || window_of(m, v) == NIL {
        return 0.0;
    }
    let vr = interface_rect_of(m, v);
    let mut edge = if top {
        if m.fw.uikit.status_bar_hidden {
            0.0
        } else {
            20.0
        }
    } else {
        interface_height(m)
    };
    for c in containers(m, vc) {
        let bars: Vec<Id> = if top {
            if objc::is_kind_of(m, c, "UINavigationController") {
                vec![msg(m, c, "navigationBar", &[])]
            } else {
                Vec::new()
            }
        } else if objc::is_kind_of(m, c, "UINavigationController") {
            vec![msg(m, c, "toolbar", &[])]
        } else if objc::is_kind_of(m, c, "UITabBarController") {
            vec![msg(m, c, "tabBar", &[])]
        } else {
            Vec::new()
        };
        for b in bars {
            if !shown(m, b) {
                continue;
            }
            let r = interface_rect_of(m, b);
            edge = if top { edge.max(r.y + r.h) } else { edge.min(r.y) };
        }
    }
    let l = if top { edge - vr.y } else { vr.y + vr.h - edge };
    l.clamp(0.0, vr.h.max(0.0))
}

fn refresh(m: &mut Machine, g: Id) -> f32 {
    let Some((vc, top)) = ext_get::<Guide>(m, g).map(|d| (d.vc, d.top)) else {
        return 0.0;
    };
    let l = length(m, vc, top);
    let v = loaded_view(m, vc);
    if v != NIL {
        if view_data(m, g).map(|d| d.superview) != Some(v) {
            add_subview(m, v, g);
        }
        let b = bounds_of(m, v);
        let y = if top { b.y } else { b.y + b.h - l };
        set_frame(m, g, Rect::new(b.x, y, 0.0, l));
    }
    l
}

fn guide_for(m: &mut Machine, vc: Id, top: bool) -> Id {
    let existing = ext_get::<Guides>(m, vc).map(|g| if top { g.top } else { g.bottom }).unwrap_or(NIL);
    let g = if existing != NIL {
        existing
    } else {
        let cls = objc::class_named(m, "_UILayoutGuide");
        let g = msg(m, cls, "alloc", &[]);
        let g = msg(m, g, "initWithFrame:", &[0, 0, 0, 0]);
        *ext::<Guide>(m, g) = Guide { vc, top };
        msg(m, g, "setUserInteractionEnabled:", &[0]);
        let mask = if top { 2 | 32 } else { 2 | 8 };
        msg(m, g, "setAutoresizingMask:", &[mask]);
        let gs = ext::<Guides>(m, vc);
        if top {
            gs.top = g;
        } else {
            gs.bottom = g;
        }
        g
    };
    refresh(m, g);
    g
}

fn top_layout_guide(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = guide_for(m, this, true);
    m.ret_u32(r);
}

fn bottom_layout_guide(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = guide_for(m, this, false);
    m.ret_u32(r);
}

fn guide_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = refresh(m, this);
    m.ret_f32(r);
}

pub fn release(m: &mut Machine, vc: Id) {
    if let Some(g) = ext_take::<Guides>(m, vc) {
        for id in [g.top, g.bottom] {
            if id != NIL {
                ext_take::<Guide>(m, id);
                objc::release(m, id);
            }
        }
    }
}

fn owning_controller(m: &Machine, v: Id) -> Id {
    let mut cur = v;
    while cur != NIL {
        match view_data(m, cur) {
            Some(d) if d.controller != NIL => return d.controller,
            Some(d) => cur = d.superview,
            None => return NIL,
        }
    }
    NIL
}

pub fn safe_area_insets(m: &mut Machine, v: Id) -> (f32, f32, f32, f32) {
    if v == NIL || window_of(m, v) == NIL {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let r = interface_rect_of(m, v);
    let vc = owning_controller(m, v);
    let (top_edge, bottom_edge) = if vc != NIL && loaded_view(m, vc) != NIL {
        let host = interface_rect_of(m, loaded_view(m, vc));
        let top = length(m, vc, true);
        let bottom = length(m, vc, false);
        (host.y + top, host.y + host.h - bottom)
    } else {
        let top = if m.fw.uikit.status_bar_hidden { 0.0 } else { 20.0 };
        (top, interface_height(m))
    };
    let top = (top_edge - r.y).clamp(0.0, r.h.max(0.0));
    let bottom = (r.y + r.h - bottom_edge).clamp(0.0, r.h.max(0.0));
    (top, 0.0, bottom, 0.0)
}

fn view_safe_area_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (appemulon_cpu::GuestPtr, (Id, Sel)) = m.args_stret();
    let (t, l, b, r) = safe_area_insets(m, this);
    for (k, x) in [t, l, b, r].into_iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * k as u32, x);
    }
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "_UILayoutGuide",
    superclass: Some("UIView"),
    class_methods: &[],
    instance_methods: &[("length", guide_length)],
}];

#[derive(serde::Serialize, serde::Deserialize)]
struct Margins {
    insets: [f32; 4],
    preserves: bool,
}

impl Default for Margins {
    fn default() -> Self {
        Margins { insets: [8.0; 4], preserves: false }
    }
}

fn write_insets(m: &mut Machine, dest: GuestPtr, v: [f32; 4]) {
    for (i, x) in v.into_iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * i as u32, x);
    }
}

fn layout_margins(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = super::ext_get::<Margins>(m, this).map(|d| d.insets).unwrap_or([8.0; 4]);
    write_insets(m, dest, v);
}

fn set_layout_margins(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    super::ext::<Margins>(m, this).insets = [t, l, b, r];
    msg(m, this, "layoutMarginsDidChange", &[]);
    super::view::set_needs_layout(m, this);
}

fn preserves_superview_margins(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Margins>(m, this).is_some_and(|d| d.preserves);
    m.ret_bool(r);
}

fn set_preserves_superview_margins(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    super::ext::<Margins>(m, this).preserves = v;
    super::view::set_needs_layout(m, this);
}

fn layout_margins_did_change(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn alignment_rect_insets(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    write_insets(m, dest, [0.0; 4]);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIViewController",
        class_methods: &[],
        instance_methods: &[("topLayoutGuide", top_layout_guide), ("bottomLayoutGuide", bottom_layout_guide)],
    },
    CategoryTemplate {
        class: "UIView",
        class_methods: &[],
        instance_methods: &[
            ("safeAreaInsets", view_safe_area_insets),
            ("layoutMargins", layout_margins),
            ("setLayoutMargins:", set_layout_margins),
            ("preservesSuperviewLayoutMargins", preserves_superview_margins),
            ("setPreservesSuperviewLayoutMargins:", set_preserves_superview_margins),
            ("layoutMarginsDidChange", layout_margins_did_change),
            ("alignmentRectInsets", alignment_rect_insets),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_points_follow_the_orientation() {
        let screen = Rect::new(0.0, 0.0, 320.0, 480.0);
        let p = interface_point(1, screen, Point { x: 10.0, y: 20.0 });
        assert!((p.x - 10.0).abs() < 1e-3 && (p.y - 20.0).abs() < 1e-3);
        let q = interface_point(3, screen, Point { x: 310.0, y: 0.0 });
        let r = interface_point(4, screen, Point { x: 10.0, y: 480.0 });
        assert!(q.x.abs() < 1e-3 && (q.y - 10.0).abs() < 1e-3);
        assert!(r.x.abs() < 1e-3 && (r.y - 10.0).abs() < 1e-3);
        let u = interface_point(2, screen, Point { x: 320.0, y: 480.0 });
        assert!(u.x.abs() < 1e-3 && u.y.abs() < 1e-3);
    }
}
