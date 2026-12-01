use super::geometry::Rect;
use super::{ext, ext_get};
use crate::objc::{self, msg, CategoryTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ViewExtras {
    clears: bool,
    exclusive: bool,
    accessibility_id: Id,
    translates: bool,
    pub needs_constraints: bool,
}

impl Default for ViewExtras {
    fn default() -> Self {
        ViewExtras { clears: true, exclusive: false, accessibility_id: NIL, translates: true, needs_constraints: false }
    }
}

fn extras(m: &mut Machine, v: Id) -> &mut ViewExtras {
    ext::<ViewExtras>(m, v)
}

fn clears(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ViewExtras>(m, this).map(|e| e.clears).unwrap_or(true);
    m.ret_bool(r);
}

fn set_clears(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    extras(m, this).clears = v & 0xff != 0;
}

fn exclusive(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ViewExtras>(m, this).map(|e| e.exclusive).unwrap_or(false);
    m.ret_bool(r);
}

fn set_exclusive(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    extras(m, this).exclusive = v & 0xff != 0;
}

fn accessibility_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ViewExtras>(m, this).map(|e| e.accessibility_id).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_accessibility_id(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut extras(m, this).accessibility_id, v);
    objc::release(m, old);
}

fn translates(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ViewExtras>(m, this).map(|e| e.translates).unwrap_or(true);
    m.ret_bool(r);
}

fn set_translates(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    extras(m, this).translates = v & 0xff != 0;
}

fn set_needs_update_constraints(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    extras(m, this).needs_constraints = true;
    super::view::set_needs_layout(m, this);
}

fn update_constraints(_m: &mut Machine) {}

fn invalidate_intrinsic(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    super::view::set_needs_layout(m, this);
}

pub fn forget(m: &mut Machine, v: Id) {
    if let Some(e) = super::ext_take::<ViewExtras>(m, v) {
        objc::release(m, e.accessibility_id);
    }
}

pub fn take_needs_constraints(m: &mut Machine, v: Id) -> bool {
    match super::ext_get_mut::<ViewExtras>(m, v) {
        Some(e) if e.needs_constraints => {
            e.needs_constraints = false;
            true
        }
        _ => false,
    }
}

fn convert_rect_to_window(m: &mut Machine) {
    let (dest, (this, _sel, r, win)): (GuestPtr, (Id, Sel, Rect, Id)) = m.args_stret();
    let sel = objc::sel(m, "convertRect:toView:");
    let imp = m.objc.lookup_imp(objc::isa(m, this), sel).unwrap_or(0);
    objc::call_imp(m, imp, &[dest, this, sel, r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits(), win]);
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UIView",
    class_methods: &[],
    instance_methods: &[
        ("clearsContextBeforeDrawing", clears),
        ("setClearsContextBeforeDrawing:", set_clears),
        ("isExclusiveTouch", exclusive),
        ("setExclusiveTouch:", set_exclusive),
        ("accessibilityIdentifier", accessibility_id),
        ("setAccessibilityIdentifier:", set_accessibility_id),
        ("translatesAutoresizingMaskIntoConstraints", translates),
        ("setTranslatesAutoresizingMaskIntoConstraints:", set_translates),
        ("setNeedsUpdateConstraints", set_needs_update_constraints),
        ("updateConstraints", update_constraints),
        ("invalidateIntrinsicContentSize", invalidate_intrinsic),
        ("convertRect:toWindow:", convert_rect_to_window),
    ],
}];
