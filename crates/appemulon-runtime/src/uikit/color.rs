use appemulon_cpu::GuestPtr;
use crate::objc;
use crate::objc::alloc_object;
use crate::objc::autorelease;
use crate::objc::ClassTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use crate::objc::CategoryTemplate;

macro_rules! named_color {
    ($name:ident, $r:expr, $g:expr, $b:expr, $a:expr) => {
        fn $name(m: &mut Machine) {
            let (cls, _sel): (Class, Sel) = m.args();
            let o = make_color(m, cls, ColorData { r: $r, g: $g, b: $b, a: $a });
            m.ret_u32(o);
        }
    };
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct ColorData {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub fn make_color(m: &mut Machine, cls: Class, c: ColorData) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    autorelease(m, o)
}

fn color_rgba(m: &mut Machine) {
    let (cls, _sel, r, g, b, a): (Class, Sel, f32, f32, f32, f32) = m.args();
    let o = make_color(m, cls, ColorData { r, g, b, a });
    m.ret_u32(o);
}

pub(crate) fn hsb_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let i = h.floor();
    let f = h - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

fn color_hsba(m: &mut Machine) {
    let (cls, _sel, h, s, v, a): (Class, Sel, f32, f32, f32, f32) = m.args();
    let (r, g, b) = hsb_to_rgb(h, s, v);
    let o = make_color(m, cls, ColorData { r, g, b, a });
    m.ret_u32(o);
}

fn init_color_hsba(m: &mut Machine) {
    let (this, _sel, h, s, v, a): (Id, Sel, f32, f32, f32, f32) = m.args();
    let (r, g, b) = hsb_to_rgb(h, s, v);
    m.objc.set_host(this, ColorData { r, g, b, a });
    m.ret_u32(this);
}

fn color_white_alpha(m: &mut Machine) {
    let (cls, _sel, w, a): (Class, Sel, f32, f32) = m.args();
    let o = make_color(m, cls, ColorData { r: w, g: w, b: w, a });
    m.ret_u32(o);
}

fn init_color_rgba(m: &mut Machine) {
    let (this, _sel, r, g, b, a): (Id, Sel, f32, f32, f32, f32) = m.args();
    m.objc.set_host(this, ColorData { r, g, b, a });
    m.ret_u32(this);
}

fn init_color_white(m: &mut Machine) {
    let (this, _sel, w, a): (Id, Sel, f32, f32) = m.args();
    m.objc.set_host(this, ColorData { r: w, g: w, b: w, a });
    m.ret_u32(this);
}

named_color!(clear_color, 0.0, 0.0, 0.0, 0.0);

named_color!(white_color, 1.0, 1.0, 1.0, 1.0);

named_color!(black_color, 0.0, 0.0, 0.0, 1.0);

named_color!(gray_color, 0.5, 0.5, 0.5, 1.0);

named_color!(light_gray_color, 2.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0);

named_color!(dark_gray_color, 1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 1.0);

named_color!(red_color, 1.0, 0.0, 0.0, 1.0);

named_color!(green_color, 0.0, 1.0, 0.0, 1.0);

named_color!(blue_color, 0.0, 0.0, 1.0, 1.0);

fn color_get_rgba(m: &mut Machine) {
    let (this, _sel, r, g, b, a): (Id, Sel, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let c = color_of(m, this);
    for (p, v) in [(r, c.r), (g, c.g), (b, c.b), (a, c.a)] {
        if p != 0 {
            m.mem_mut().write_f32(p, v);
        }
    }
    m.ret_bool(true);
}

fn color_set_fill(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = color_of(m, this);
    if let Some(ctx) = m.fw.uikit.graphics_stack.last().copied() {
        crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
    }
}

fn color_set_stroke(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = color_of(m, this);
    if let Some(ctx) = m.fw.uikit.graphics_stack.last().copied() {
        crate::frameworks::cg::set_stroke_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
    }
}

fn color_set_fill_and_stroke(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = color_of(m, this);
    if let Some(ctx) = m.fw.uikit.graphics_stack.last().copied() {
        crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
        crate::frameworks::cg::set_stroke_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
    }
}

pub fn color_components(m: &mut Machine) {
    let (this,): (Id,) = m.args();
    let c = color_of(m, this);
    let p = m.heap.alloc(16);
    for (i, v) in [c.r, c.g, c.b, c.a].iter().enumerate() {
        m.mem_mut().write_f32(p + i as u32 * 4, *v);
    }
    m.fw.foundation.deferred_free.push(p);
    m.ret_u32(p);
}

fn color_cg(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

pub fn color_equal(m: &mut Machine) {
    let (a, b): (Id, Id) = m.args();
    let r = if a == b {
        true
    } else if a == NIL || b == NIL {
        false
    } else {
        match (m.objc.host::<ColorData>(a), m.objc.host::<ColorData>(b)) {
            (Some(x), Some(y)) => x.r == y.r && x.g == y.g && x.b == y.b && x.a == y.a,
            _ => false,
        }
    };
    m.ret_bool(r);
}

pub fn color_of(m: &Machine, c: Id) -> ColorData {
    m.objc.host::<ColorData>(c).copied().unwrap_or(ColorData { r: 0.0, g: 0.0, b: 0.0, a: 0.0 })
}

pub fn new_color(m: &mut Machine, c: ColorData) -> Id {
    let cls = objc::class_named(m, "UIColor");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    o
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIColor",
        superclass: Some("NSObject"),
        class_methods: &[
            ("colorWithRed:green:blue:alpha:", color_rgba),
            ("colorWithWhite:alpha:", color_white_alpha),
            ("colorWithHue:saturation:brightness:alpha:", color_hsba),
            ("clearColor", clear_color),
            ("whiteColor", white_color),
            ("blackColor", black_color),
            ("grayColor", gray_color),
            ("lightGrayColor", light_gray_color),
            ("darkGrayColor", dark_gray_color),
            ("redColor", red_color),
            ("greenColor", green_color),
            ("blueColor", blue_color),
        ],
        instance_methods: &[
            ("initWithCoder:", super::nib::color_init_with_coder),
            ("initWithRed:green:blue:alpha:", init_color_rgba),
            ("initWithHue:saturation:brightness:alpha:", init_color_hsba),
            ("initWithWhite:alpha:", init_color_white),
            ("getRed:green:blue:alpha:", color_get_rgba),
            ("set", color_set_fill_and_stroke),
            ("setStroke", color_set_stroke),
            ("setFill", color_set_fill),
            ("CGColor", color_cg),
        ],
    },
];

fn color_with_alpha(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, f32) = m.args();
    let mut c = super::color::color_of(m, this);
    c.a = a.clamp(0.0, 1.0);
    let cls = objc::class_named(m, "UIColor");
    let r = super::color::make_color(m, cls, c);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "UIColor", class_methods: &[], instance_methods: &[("colorWithAlphaComponent:", color_with_alpha)] },
    CategoryTemplate {
        class: "UIColor",
        class_methods: &[
            ("yellowColor", yellow),
            ("cyanColor", cyan),
            ("magentaColor", magenta),
            ("orangeColor", orange),
            ("purpleColor", purple),
            ("brownColor", brown),
            ("lightTextColor", light_text),
            ("darkTextColor", dark_text),
            ("groupTableViewBackgroundColor", group_table_background),
            ("viewFlipsideBackgroundColor", flipside_background),
            ("scrollViewTexturedBackgroundColor", scroll_view_textured_background),
            ("colorWithCGColor:", color_with_cgcolor),
            ("colorWithPatternImage:", color_with_pattern),
        ],
        instance_methods: &[
            ("initWithPatternImage:", init_with_pattern),
            ("dealloc", color_dealloc),
            ("initWithCGColor:", init_with_cgcolor),
            ("getHue:saturation:brightness:alpha:", color_get_hsba),
            ("getWhite:alpha:", color_get_white),
        ],
    },
];

macro_rules! color {
    ($name:ident, $r:expr, $g:expr, $b:expr, $a:expr) => {
        fn $name(m: &mut Machine) {
            let (cls, _sel): (Class, Sel) = m.args();
            let r = named(m, cls, ColorData { r: $r, g: $g, b: $b, a: $a });
            m.ret_u32(r);
        }
    };
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PatternColor {
    pub image: Id,
}

fn named(m: &mut Machine, cls: Class, c: ColorData) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    autorelease(m, o)
}

color!(yellow, 1.0, 1.0, 0.0, 1.0);

color!(cyan, 0.0, 1.0, 1.0, 1.0);

color!(magenta, 1.0, 0.0, 1.0, 1.0);

color!(orange, 1.0, 0.5, 0.0, 1.0);

color!(purple, 0.5, 0.0, 0.5, 1.0);

color!(brown, 0.6, 0.4, 0.2, 1.0);

color!(light_text, 1.0, 1.0, 1.0, 0.6);

color!(dark_text, 0.0, 0.0, 0.0, 1.0);

color!(group_table_background, 0.773, 0.8, 0.831, 1.0);

color!(flipside_background, 0.122, 0.129, 0.141, 1.0);

color!(scroll_view_textured_background, 0.435, 0.443, 0.475, 1.0);

fn color_with_cgcolor(m: &mut Machine) {
    let (cls, _sel, cg): (Class, Sel, Id) = m.args();
    if let Some(p) = m.objc.host::<PatternColor>(cg).map(|p| p.image) {
        let o = alloc_object(m, cls);
        let img = objc::retain(m, p);
        m.objc.set_host(o, PatternColor { image: img });
        let r = autorelease(m, o);
        m.ret_u32(r);
        return;
    }
    let c = super::color::color_of(m, cg);
    let r = named(m, cls, c);
    m.ret_u32(r);
}

fn init_with_cgcolor(m: &mut Machine) {
    let (this, _sel, cg): (Id, Sel, Id) = m.args();
    if let Some(p) = m.objc.host::<PatternColor>(cg).map(|p| p.image) {
        let img = objc::retain(m, p);
        m.objc.set_host(this, PatternColor { image: img });
    } else {
        let c = super::color::color_of(m, cg);
        m.objc.set_host(this, c);
    }
    m.ret_u32(this);
}

pub fn rgb_to_hsb(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let s = if max > 0.0 { delta / max } else { 0.0 };
    if delta <= 0.0 {
        return (0.0, s, max);
    }
    let h = if max == r {
        (g - b) / delta
    } else if max == g {
        2.0 + (b - r) / delta
    } else {
        4.0 + (r - g) / delta
    };
    ((h / 6.0).rem_euclid(1.0), s, max)
}

fn color_get_hsba(m: &mut Machine) {
    let (this, _sel, hp, sp, bp, ap): (Id, Sel, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if m.objc.host::<ColorData>(this).is_none() {
        m.ret_bool(false);
        return;
    }
    let c = color_of(m, this);
    let (h, s, v) = rgb_to_hsb(c.r, c.g, c.b);
    for (p, x) in [(hp, h), (sp, s), (bp, v), (ap, c.a)] {
        if p != 0 {
            m.mem_mut().write_f32(p, x);
        }
    }
    m.ret_bool(true);
}

fn color_get_white(m: &mut Machine) {
    let (this, _sel, wp, ap): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    let Some(c) = m.objc.host::<ColorData>(this).copied() else {
        m.ret_bool(false);
        return;
    };
    if c.r != c.g || c.g != c.b {
        m.ret_bool(false);
        return;
    }
    for (p, x) in [(wp, c.r), (ap, c.a)] {
        if p != 0 {
            m.mem_mut().write_f32(p, x);
        }
    }
    m.ret_bool(true);
}

fn color_with_pattern(m: &mut Machine) {
    let (cls, _sel, img): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let img = objc::retain(m, img);
    m.objc.set_host(o, PatternColor { image: img });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_pattern(m: &mut Machine) {
    let (this, _sel, img): (Id, Sel, Id) = m.args();
    let img = objc::retain(m, img);
    m.objc.set_host(this, PatternColor { image: img });
    m.ret_u32(this);
}

fn color_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(i) = m.objc.host::<PatternColor>(this).map(|p| p.image) {
        super::compositor::forget_pattern(m, this);
        objc::release(m, i);
    }
    objc::free_object(m, this);
}

#[cfg(test)]
mod tests {
    use super::{hsb_to_rgb, rgb_to_hsb};

    #[test]
    fn rgb_to_hue_saturation_brightness() {
        assert_eq!(rgb_to_hsb(1.0, 0.0, 0.0), (0.0, 1.0, 1.0));
        let (h, s, v) = rgb_to_hsb(0.0, 0.5, 0.5);
        assert!((h - 0.5).abs() < 1e-5 && (s - 1.0).abs() < 1e-5 && (v - 0.5).abs() < 1e-5);
        assert_eq!(rgb_to_hsb(0.25, 0.25, 0.25), (0.0, 0.0, 0.25));
        let (r, g, b) = hsb_to_rgb(0.7, 0.4, 0.9);
        let (h2, s2, v2) = rgb_to_hsb(r, g, b);
        assert!((h2 - 0.7).abs() < 1e-4 && (s2 - 0.4).abs() < 1e-4 && (v2 - 0.9).abs() < 1e-4);
    }

    #[test]
    fn hue_saturation_brightness_to_rgb() {
        assert_eq!(hsb_to_rgb(0.0, 1.0, 1.0), (1.0, 0.0, 0.0));
        let (r, g, b) = hsb_to_rgb(1.0 / 3.0, 1.0, 1.0);
        assert!(r.abs() < 1e-5 && (g - 1.0).abs() < 1e-5 && b.abs() < 1e-5);
        assert_eq!(hsb_to_rgb(0.5, 0.0, 0.25), (0.25, 0.25, 0.25));
    }
}
