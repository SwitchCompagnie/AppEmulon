use super::geometry::Rect;
use crate::objc;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use super::color::ColorData;
use super::color::color_of;
use crate::objc::CategoryTemplate;

pub fn set_spinner_state(m: &mut Machine, this: Id, style: i32, animating: bool, hides: bool) {
    let d = spinner(m, this);
    d.style = style;
    d.animating = animating;
    d.hides_when_stopped = hides;
    if hides && !animating {
        if let Some(v) = m.objc.host_mut::<super::view::ViewData>(this) {
            v.hidden = true;
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SpinnerData {
    pub animating: bool,
    pub hides_when_stopped: bool,
    pub style: i32,
    pub color: Id,
}

pub fn spinner_hides(m: &mut Machine, this: Id) -> bool {
    spinner(m, this).hides_when_stopped
}

fn spinner_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = spinner(m, this).style;
    m.ret_i32(r);
}

fn spinner(m: &mut Machine, this: Id) -> &mut SpinnerData {
    if !m.fw.uikit.spinner_data.contains_key(&this) {
        m.fw.uikit.spinner_data.insert(this, SpinnerData { animating: false, hides_when_stopped: true, style: 1, color: NIL });
    }
    m.fw.uikit.spinner_data.get_mut(&this).expect("spinner")
}

fn spinner_init_style(m: &mut Machine) {
    let (this, _sel, style): (Id, Sel, i32) = m.args();
    let size = if style == 0 { 37.0f32 } else { 20.0 };
    super::view::init_view(m, this, Rect::new(0.0, 0.0, size, size));
    spinner(m, this).style = style;
    let hides = spinner(m, this).hides_when_stopped;
    if let Some(v) = m.objc.host_mut::<super::view::ViewData>(this) {
        v.hidden = hides;
    }
    m.ret_u32(this);
}

fn spinner_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    spinner(m, this).animating = true;
    if let Some(v) = m.objc.host_mut::<super::view::ViewData>(this) {
        v.hidden = false;
    }
}

fn spinner_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    spinner(m, this).animating = false;
    let hides = spinner(m, this).hides_when_stopped;
    if hides {
        if let Some(v) = m.objc.host_mut::<super::view::ViewData>(this) {
            v.hidden = true;
        }
    }
}

fn spinner_is_animating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = spinner(m, this).animating;
    m.ret_bool(r);
}

fn spinner_set_style(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, i32) = m.args();
    spinner(m, this).style = s;
    super::view::set_needs_display(m, this);
}

fn spinner_set_hides(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    spinner(m, this).hides_when_stopped = v;
}

fn spinner_set_color(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut spinner(m, this).color, c);
    objc::release(m, old);
    super::view::set_needs_display(m, this);
}

fn spinner_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = spinner(m, this).color;
    m.ret_u32(r);
}

fn spinner_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.fw.uikit.spinner_data.remove(&this) {
        objc::release(m, d.color);
    }
    let s = objc::sel(m, "dealloc");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

pub fn animate_spinners(m: &mut Machine) {
    let active: Vec<Id> = m.fw.uikit.spinner_data.iter().filter(|(_, d)| d.animating).map(|(k, _)| *k).collect();
    for v in active {
        super::view::set_needs_display(m, v);
    }
}

fn spinner_draw_rect(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let (style, color, animating) = {
        let d = spinner(m, this);
        (d.style, d.color, d.animating)
    };
    let c = if color != NIL {
        color_of(m, color)
    } else if style == 2 {
        ColorData { r: 0.5, g: 0.5, b: 0.5, a: 1.0 }
    } else {
        ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
    };
    let b = super::view::bounds_of(m, this);
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    let radius = b.w.min(b.h) / 2.0;
    let phase = if animating { ((m.now_seconds() * 12.0) as i64 % 12) as usize } else { 0 };
    let half = radius * 0.09;
    for i in 0..12usize {
        let angle = i as f32 * std::f32::consts::TAU / 12.0;
        let (s, co) = angle.sin_cos();
        let (r0, r1) = (radius * 0.45, radius * 0.95);
        let p = |r: f32, o: f32| (cx + co * r - s * o, cy + s * r + co * o);
        let pts = [p(r0, -half), p(r1, -half), p(r1, half), p(r0, half)];
        let k = (i + 12 - phase) % 12;
        let a = 0.25 + 0.75 * (k as f32 / 11.0);
        crate::frameworks::cg::fill_polygon(m, ctx, &pts, [c.r, c.g, c.b, c.a * a]);
    }
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIActivityIndicatorView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithCoder:", super::nib::spinner_init_with_coder),
            ("initWithActivityIndicatorStyle:", spinner_init_style),
            ("startAnimating", spinner_start),
            ("stopAnimating", spinner_stop),
            ("isAnimating", spinner_is_animating),
            ("setActivityIndicatorViewStyle:", spinner_set_style),
            ("setHidesWhenStopped:", spinner_set_hides),
            ("setColor:", spinner_set_color),
            ("color", spinner_color),
            ("drawRect:", spinner_draw_rect),
            ("dealloc", spinner_dealloc),
        ],
    },
];

fn spinner_hides_when_stopped(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::spinner::spinner_hides(m, this);
    m.ret_bool(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIActivityIndicatorView",
        class_methods: &[],
        instance_methods: &[("hidesWhenStopped", spinner_hides_when_stopped), ("activityIndicatorViewStyle", spinner_style)],
    },
];
