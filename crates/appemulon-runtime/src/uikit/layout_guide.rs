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

pub fn interface_location(m: &Machine, window_point: Point) -> (Point, f32, f32) {
    let o = orientation(m);
    let screen = super::screen_bounds();
    let (w, h) = if matches!(o, 3 | 4) { (screen.h, screen.w) } else { (screen.w, screen.h) };
    (interface_point(o, screen, window_point), w, h)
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

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum GuideKind {
    Custom,
    SafeArea,
    Margins,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LayoutGuideData {
    owner: Id,
    frame: Rect,
    kind: GuideKind,
    identifier: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ViewGuides {
    added: Vec<Id>,
    safe_area: Id,
    margins: Id,
}

pub fn is_layout_guide(m: &Machine, g: Id) -> bool {
    m.objc.host::<LayoutGuideData>(g).is_some()
}

pub fn guide_owner(m: &Machine, g: Id) -> Id {
    m.objc.host::<LayoutGuideData>(g).map(|d| d.owner).unwrap_or(NIL)
}

fn inset_bounds(b: Rect, insets: [f32; 4]) -> Rect {
    let [t, l, bo, r] = insets;
    Rect::new(b.x + l, b.y + t, (b.w - l - r).max(0.0), (b.h - t - bo).max(0.0))
}

pub fn guide_layout(m: &mut Machine, g: Id) -> Option<(Id, Rect, bool)> {
    let (owner, frame, kind) = m.objc.host::<LayoutGuideData>(g).map(|d| (d.owner, d.frame, d.kind))?;
    if owner == NIL || view_data(m, owner).is_none() {
        return None;
    }
    let b = bounds_of(m, owner);
    Some(match kind {
        GuideKind::Custom => (owner, frame, false),
        GuideKind::SafeArea => {
            let (t, l, bo, r) = safe_area_insets(m, owner);
            (owner, inset_bounds(b, [t, l, bo, r]), true)
        }
        GuideKind::Margins => {
            let insets = super::ext_get::<Margins>(m, owner).map(|d| d.insets).unwrap_or([8.0; 4]);
            (owner, inset_bounds(b, insets), true)
        }
    })
}

pub fn set_guide_frame(m: &mut Machine, g: Id, r: Rect) {
    if let Some(d) = m.objc.host_mut::<LayoutGuideData>(g) {
        if d.kind == GuideKind::Custom {
            d.frame = r;
        }
    }
}

fn new_guide(m: &mut Machine, owner: Id, kind: GuideKind) -> Id {
    let cls = objc::class_named(m, "UILayoutGuide");
    let g = objc::alloc_object(m, cls);
    m.objc.set_host(g, LayoutGuideData { owner, frame: Rect::default(), kind, identifier: NIL });
    g
}

fn guide_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, LayoutGuideData { owner: NIL, frame: Rect::default(), kind: GuideKind::Custom, identifier: NIL });
    m.ret_u32(this);
}

fn guide_owning_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = guide_owner(m, this);
    m.ret_u32(r);
}

fn attach(m: &mut Machine, g: Id, owner: Id) {
    let old = guide_owner(m, g);
    if old == owner {
        return;
    }
    if old != NIL {
        if let Some(list) = super::ext_get_mut::<ViewGuides>(m, old).map(|v| &mut v.added) {
            let before = list.len();
            list.retain(|x| *x != g);
            if list.len() != before {
                objc::release(m, g);
            }
        }
    }
    if let Some(d) = m.objc.host_mut::<LayoutGuideData>(g) {
        d.owner = owner;
    }
    if owner != NIL && !ext::<ViewGuides>(m, owner).added.contains(&g) {
        let g = objc::retain(m, g);
        ext::<ViewGuides>(m, owner).added.push(g);
    }
}

fn guide_set_owning_view(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    attach(m, this, v);
}

fn guide_layout_frame(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let owner = guide_owner(m, this);
    if owner != NIL {
        msg(m, owner, "layoutIfNeeded", &[]);
    }
    let r = guide_layout(m, this).map(|x| x.1).unwrap_or_default();
    m.ret_struct(dest, r);
}

fn guide_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<LayoutGuideData>(this).map(|d| d.identifier).unwrap_or(NIL);
    m.ret_u32(r);
}

fn guide_set_identifier(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = m.objc.host_mut::<LayoutGuideData>(this).map(|d| std::mem::replace(&mut d.identifier, v)).unwrap_or(NIL);
    objc::release(m, old);
}

fn guide_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(id) = m.objc.host::<LayoutGuideData>(this).map(|d| d.identifier) {
        objc::release(m, id);
    }
    objc::free_object(m, this);
}

fn view_add_layout_guide(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    if !is_layout_guide(m, g) {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[UIView addLayoutGuide:]: argument is not a UILayoutGuide");
    }
    attach(m, g, this);
    super::layout::invalidate(m, this);
}

fn view_remove_layout_guide(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    if guide_owner(m, g) == this {
        attach(m, g, NIL);
        super::layout::invalidate(m, this);
    }
}

fn view_layout_guides(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = super::ext_get::<ViewGuides>(m, this).map(|v| v.added.clone()).unwrap_or_default();
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn fixed_guide(m: &mut Machine, v: Id, kind: GuideKind) -> Id {
    let existing = super::ext_get::<ViewGuides>(m, v).map(|g| if kind == GuideKind::SafeArea { g.safe_area } else { g.margins }).unwrap_or(NIL);
    if existing != NIL {
        return existing;
    }
    let g = new_guide(m, v, kind);
    let gs = ext::<ViewGuides>(m, v);
    if kind == GuideKind::SafeArea {
        gs.safe_area = g;
    } else {
        gs.margins = g;
    }
    g
}

fn view_safe_area_layout_guide(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fixed_guide(m, this, GuideKind::SafeArea);
    m.ret_u32(r);
}

fn view_layout_margins_guide(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fixed_guide(m, this, GuideKind::Margins);
    m.ret_u32(r);
}

pub fn forget_view(m: &mut Machine, v: Id) {
    let Some(gs) = ext_take::<ViewGuides>(m, v) else { return };
    for g in gs.added.iter().copied().chain([gs.safe_area, gs.margins]) {
        if let Some(d) = m.objc.host_mut::<LayoutGuideData>(g) {
            d.owner = NIL;
        }
    }
    crate::foundation::util::release_all(m, &gs.added);
    crate::foundation::util::release_all(m, &[gs.safe_area, gs.margins]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "_UILayoutGuide",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[("length", guide_length)],
    },
    ClassTemplate {
        name: "UILayoutGuide",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", guide_init),
            ("owningView", guide_owning_view),
            ("setOwningView:", guide_set_owning_view),
            ("layoutFrame", guide_layout_frame),
            ("identifier", guide_identifier),
            ("setIdentifier:", guide_set_identifier),
            ("dealloc", guide_dealloc),
        ],
    },
];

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
            ("addLayoutGuide:", view_add_layout_guide),
            ("removeLayoutGuide:", view_remove_layout_guide),
            ("layoutGuides", view_layout_guides),
            ("safeAreaLayoutGuide", view_safe_area_layout_guide),
            ("layoutMarginsGuide", view_layout_margins_guide),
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
