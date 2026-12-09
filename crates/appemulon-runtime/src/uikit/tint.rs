use super::color::{color_of, new_color, ColorData};
use super::view::view_data;
use super::{ext, ext_get, ext_take};
use crate::objc::{self, msg, CategoryTemplate, Id, Sel, NIL};
use crate::Machine;

pub const MODE_AUTOMATIC: i32 = 0;
pub const MODE_NORMAL: i32 = 1;
pub const MODE_DIMMED: i32 = 2;
pub const SYSTEM_TINT: ColorData = ColorData { r: 0.0, g: 122.0 / 255.0, b: 1.0, a: 1.0 };

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Tint {
    color: Id,
    mode: i32,
}

fn superview(m: &Machine, v: Id) -> Id {
    view_data(m, v).map(|d| d.superview).unwrap_or(NIL)
}

pub fn effective_mode(m: &Machine, v: Id) -> i32 {
    let mut cur = v;
    while cur != NIL {
        let mode = ext_get::<Tint>(m, cur).map(|t| t.mode).unwrap_or(MODE_AUTOMATIC);
        if mode != MODE_AUTOMATIC {
            return mode;
        }
        cur = superview(m, cur);
    }
    MODE_NORMAL
}

pub fn dimmed(c: ColorData) -> ColorData {
    let y = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
    ColorData { r: y, g: y, b: y, a: c.a }
}

pub fn effective_color(m: &Machine, v: Id) -> ColorData {
    let mut cur = v;
    let mut base = SYSTEM_TINT;
    while cur != NIL {
        let c = ext_get::<Tint>(m, cur).map(|t| t.color).unwrap_or(NIL);
        if c != NIL {
            base = color_of(m, c);
            break;
        }
        cur = superview(m, cur);
    }
    if effective_mode(m, v) == MODE_DIMMED {
        dimmed(base)
    } else {
        base
    }
}

fn inherits(m: &Machine, v: Id, color: bool) -> bool {
    ext_get::<Tint>(m, v).is_none_or(|t| if color { t.color == NIL } else { t.mode == MODE_AUTOMATIC })
}

fn notify(m: &mut Machine, v: Id, color: bool) {
    msg(m, v, "tintColorDidChange", &[]);
    let subs = view_data(m, v).map(|d| d.subviews.clone()).unwrap_or_default();
    for s in subs {
        if inherits(m, s, color) {
            notify(m, s, color);
        }
    }
}

fn tint_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = effective_color(m, this);
    let r = new_color(m, c);
    m.ret_u32(r);
}

fn set_tint_color(m: &mut Machine) {
    let (this, _sel, color): (Id, Sel, Id) = m.args();
    let color = objc::retain(m, color);
    let old = std::mem::replace(&mut ext::<Tint>(m, this).color, color);
    objc::release(m, old);
    notify(m, this, true);
}

fn tint_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = effective_mode(m, this);
    m.ret_i32(r);
}

fn set_tint_mode(m: &mut Machine) {
    let (this, _sel, mode): (Id, Sel, i32) = m.args();
    let mode = if (MODE_AUTOMATIC..=MODE_DIMMED).contains(&mode) { mode } else { MODE_AUTOMATIC };
    let before = effective_mode(m, this);
    ext::<Tint>(m, this).mode = mode;
    if effective_mode(m, this) != before {
        notify(m, this, false);
    }
}

fn tint_color_did_change(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

pub fn forget(m: &mut Machine, v: Id) {
    if let Some(t) = ext_take::<Tint>(m, v) {
        objc::release(m, t.color);
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UIView",
    class_methods: &[],
    instance_methods: &[
        ("tintColor", tint_color),
        ("setTintColor:", set_tint_color),
        ("tintAdjustmentMode", tint_mode),
        ("setTintAdjustmentMode:", set_tint_mode),
        ("tintColorDidChange", tint_color_did_change),
    ],
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn view(b: &mut Bench) -> Id {
        let v = b.class_msg("UIView", "alloc", &[]);
        b.msg(v, "initWithFrame:", &[0, 0, 10f32.to_bits(), 10f32.to_bits()])
    }

    fn rgba(b: &mut Bench, color: Id) -> ColorData {
        color_of(&b.m, color)
    }

    #[test]
    fn tint_is_inherited_and_dimmed() {
        let mut b = Bench::new();
        let parent = view(&mut b);
        let child = view(&mut b);
        b.msg(parent, "addSubview:", &[child]);
        let c = b.msg(child, "tintColor", &[]);
        let got = rgba(&mut b, c);
        assert_eq!((got.r, got.g, got.b), (SYSTEM_TINT.r, SYSTEM_TINT.g, SYSTEM_TINT.b));
        let red = b.class_msg("UIColor", "redColor", &[]);
        b.msg(parent, "setTintColor:", &[red]);
        let c = b.msg(child, "tintColor", &[]);
        assert_eq!(rgba(&mut b, c).r, 1.0);
        assert_eq!(b.msg(child, "tintAdjustmentMode", &[]), MODE_NORMAL as u32);
        b.msg(parent, "setTintAdjustmentMode:", &[MODE_DIMMED as u32]);
        assert_eq!(b.msg(child, "tintAdjustmentMode", &[]), MODE_DIMMED as u32);
        let c = b.msg(child, "tintColor", &[]);
        let d = rgba(&mut b, c);
        assert!((d.r - 0.299).abs() < 1e-5 && d.r == d.g && d.g == d.b);
        b.msg(child, "setTintAdjustmentMode:", &[MODE_NORMAL as u32]);
        let c = b.msg(child, "tintColor", &[]);
        assert_eq!(rgba(&mut b, c).r, 1.0);
    }
}
