use super::geometry::{Affine, Point, Rect};
use super::view::{LayerData, ViewData};
use super::{ext, ext_get};
use crate::abi::ArgCursor;
use crate::objc::{self, msg, msg_class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Gradient {
    pub colors: Id,
    pub locations: Id,
    pub start: Point,
    pub end: Point,
    pub generation: u32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Geom {
    pub bounds: Rect,
    pub position: Point,
    pub anchor: Point,
    pub hidden: bool,
    pub opacity: f32,
    pub background: Id,
    pub corner: f32,
    pub border_width: f32,
    pub border_color: Id,
    pub masks: bool,
    pub z: f32,
    pub transform: Affine,
    pub sublayers: Vec<(Id, usize)>,
    pub superlayer: Id,
    pub name: Id,
    pub delegate: Id,
    pub mask: Id,
    pub gravity: Id,
    pub gradient: Option<Gradient>,
    pub shadow: (Id, f32, Point, f32),
    pub needs_display_on_bounds: bool,
    pub min_filter: Id,
    pub mag_filter: Id,
    #[serde(default = "unit_rect")]
    pub contents_rect: Rect,
    #[serde(default = "identity3d")]
    pub sublayer_transform: [f32; 16],
    #[serde(default = "double_sided_default")]
    pub double_sided: bool,
    #[serde(default)]
    pub filters: Id,
    #[serde(default)]
    pub background_filters: Id,
    #[serde(default)]
    pub compositing_filter: Id,
    #[serde(default)]
    pub actions: Id,
    #[serde(default)]
    pub anchor_z: f32,
    #[serde(default)]
    pub draws_async: bool,
    #[serde(default)]
    pub needs_layout: bool,
    #[serde(default)]
    pub presents_with_transaction: bool,
    #[serde(default)]
    pub group_opacity: Option<bool>,
}

pub const UNIT_RECT: Rect = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

pub const IDENTITY3D: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn unit_rect() -> Rect {
    UNIT_RECT
}

fn identity3d() -> [f32; 16] {
    IDENTITY3D
}

fn double_sided_default() -> bool {
    true
}

pub fn affine_of_3d(t: &[f32; 16]) -> Affine {
    Affine { a: t[0], b: t[1], c: t[4], d: t[5], tx: t[12], ty: t[13] }
}

pub fn sublayer_affine(bounds: Rect, anchor: Point, t: &[f32; 16]) -> Option<Affine> {
    if *t == IDENTITY3D {
        return None;
    }
    let ax = bounds.x + anchor.x * bounds.w;
    let ay = bounds.y + anchor.y * bounds.h;
    Some(Affine::translate(-ax, -ay).concat(&affine_of_3d(t)).concat(&Affine::translate(ax, ay)))
}

pub fn sublayer_affine_of(m: &Machine, layer: Id) -> Option<Affine> {
    let gm = geom(m, layer)?;
    if gm.sublayer_transform == IDENTITY3D {
        return None;
    }
    let v = view_of(m, layer);
    let bounds = if v != NIL { super::view::bounds_of(m, v) } else { gm.bounds };
    sublayer_affine(bounds, gm.anchor, &gm.sublayer_transform)
}

pub fn contents_uv(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.x + r.w, r.y + r.h]
}

pub fn contents_rect_of(m: &Machine, layer: Id) -> Rect {
    geom(m, layer).map(|g| g.contents_rect).unwrap_or(UNIT_RECT)
}

impl Default for Geom {
    fn default() -> Self {
        Geom {
            bounds: Rect::default(),
            position: Point::default(),
            anchor: Point { x: 0.5, y: 0.5 },
            hidden: false,
            opacity: 1.0,
            background: NIL,
            corner: 0.0,
            border_width: 0.0,
            border_color: NIL,
            masks: false,
            z: 0.0,
            transform: Affine::IDENTITY,
            sublayers: Vec::new(),
            superlayer: NIL,
            name: NIL,
            delegate: NIL,
            mask: NIL,
            gravity: NIL,
            gradient: None,
            shadow: (NIL, 0.0, Point { x: 0.0, y: -3.0 }, 3.0),
            needs_display_on_bounds: false,
            min_filter: NIL,
            mag_filter: NIL,
            contents_rect: UNIT_RECT,
            sublayer_transform: IDENTITY3D,
            double_sided: true,
            filters: NIL,
            background_filters: NIL,
            compositing_filter: NIL,
            actions: NIL,
            anchor_z: 0.0,
            draws_async: false,
            needs_layout: false,
            presents_with_transaction: false,
            group_opacity: None,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TextLayer {
    string: Id,
    font: Id,
    size: f32,
    color: Id,
    alignment: String,
    wrapped: bool,
    truncation: String,
}

impl Default for TextLayer {
    fn default() -> Self {
        TextLayer { string: NIL, font: NIL, size: 36.0, color: NIL, alignment: "natural".to_string(), wrapped: false, truncation: "none".to_string() }
    }
}

fn text_layer(m: &mut Machine, layer: Id) -> &mut TextLayer {
    ext::<TextLayer>(m, layer)
}

fn text_changed(m: &mut Machine, layer: Id) {
    msg(m, layer, "setNeedsDisplay", &[]);
}

pub fn alignment_of_mode(mode: &str) -> i32 {
    match mode {
        "center" => 1,
        "right" => 2,
        _ => 0,
    }
}

fn text_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = text_layer(m, this).string;
    m.ret_u32(r);
}

fn text_set_string(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut text_layer(m, this).string, v);
    objc::release(m, old);
    text_changed(m, this);
}

fn text_font(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = text_layer(m, this).font;
    m.ret_u32(r);
}

fn text_set_font(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut text_layer(m, this).font, v);
    objc::release(m, old);
    text_changed(m, this);
}

fn text_font_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = text_layer(m, this).size;
    m.ret_f32(r);
}

fn text_set_font_size(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    text_layer(m, this).size = v;
    text_changed(m, this);
}

fn text_foreground(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = text_layer(m, this).color;
    m.ret_u32(r);
}

fn text_set_foreground(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut text_layer(m, this).color, v);
    objc::release(m, old);
    text_changed(m, this);
}

fn string_property(m: &mut Machine, v: Id) -> Option<String> {
    if v == NIL {
        None
    } else {
        Some(crate::foundation::string::to_rust(m, v))
    }
}

fn text_alignment(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = text_layer(m, this).alignment.clone();
    let r = crate::foundation::string::new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn text_set_alignment(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let s = string_property(m, v).unwrap_or_else(|| "natural".to_string());
    text_layer(m, this).alignment = s;
    text_changed(m, this);
}

fn text_wrapped(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = text_layer(m, this).wrapped;
    m.ret_bool(r);
}

fn text_set_wrapped(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    text_layer(m, this).wrapped = v;
    text_changed(m, this);
}

fn text_truncation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = text_layer(m, this).truncation.clone();
    let r = crate::foundation::string::new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn text_set_truncation(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let s = string_property(m, v).unwrap_or_else(|| "none".to_string());
    text_layer(m, this).truncation = s;
    text_changed(m, this);
}

fn font_name_of(m: &mut Machine, font: Id) -> String {
    if font == NIL {
        return "Helvetica".to_string();
    }
    if objc::is_kind_of(m, font, "NSString") {
        return crate::foundation::string::to_rust(m, font);
    }
    if let Some(f) = m.objc.host::<super::font::FontData>(font) {
        return f.name.clone();
    }
    "Helvetica".to_string()
}

fn text_draw(m: &mut Machine) {
    let (this, _sel, ctx): (Id, Sel, Id) = m.args();
    let (string, font, size, color, alignment, wrapped) = {
        let t = text_layer(m, this);
        (t.string, t.font, t.size, t.color, t.alignment.clone(), t.wrapped)
    };
    if string == NIL || ctx == NIL {
        return;
    }
    let attributed = objc::is_kind_of(m, string, "NSAttributedString");
    let (text, run_font, run_color) = if attributed {
        let s = msg(m, string, "string", &[]);
        let text = if s == NIL { String::new() } else { crate::foundation::string::to_rust(m, s) };
        let attrs = if msg(m, string, "length", &[]) > 0 { msg(m, string, "attributesAtIndex:effectiveRange:", &[0, 0]) } else { NIL };
        (text, super::text_attributes::font_of(m, attrs), super::text_attributes::color_of(m, attrs))
    } else {
        (crate::foundation::string::to_rust(m, string), NIL, NIL)
    };
    let ui_font = if run_font != NIL {
        run_font
    } else {
        let name = font_name_of(m, font);
        let n = crate::foundation::string::new_autoreleased(m, &name);
        msg_class(m, "UIFont", "fontWithName:size:", &[n, size.to_bits()])
    };
    let c = if run_color != NIL {
        super::color::color_of(m, run_color)
    } else if color != NIL {
        super::color::color_of(m, color)
    } else {
        super::color::ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
    };
    crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
    let b = geom(m, this).map(|g| g.bounds).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
    super::strings::draw_text_block(m, ctx, &text, ui_font, b, (alignment_of_mode(&alignment), if wrapped { 0 } else { 1 }), false);
}

fn text_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(t) = super::ext_take::<TextLayer>(m, this) {
        crate::foundation::util::release_all(m, &[t.string, t.font, t.color]);
    }
    let s = objc::sel(m, "dealloc");
    let cls = objc::class_named(m, "CALayer");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

pub fn geom(m: &Machine, layer: Id) -> Option<&Geom> {
    ext_get::<Geom>(m, layer)
}

fn g(m: &mut Machine, layer: Id) -> &mut Geom {
    ext::<Geom>(m, layer)
}

pub fn view_of(m: &Machine, layer: Id) -> Id {
    m.objc.host::<LayerData>(layer).map(|l| l.view).unwrap_or(NIL)
}

fn ensure(m: &mut Machine, layer: Id) {
    if m.objc.host::<LayerData>(layer).is_none() {
        m.objc.set_host(layer, LayerData { view: NIL, contents_scale: 1.0, drawable_properties: NIL, opaque: false, contents: NIL });
    }
    g(m, layer);
}

fn words(m: &Machine, start: u32, n: usize) -> Vec<u32> {
    let mut c = ArgCursor::new(m, start);
    (0..n).map(|_| c.word(m)).collect()
}

fn needs_display_on_bounds(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = geom(m, this).is_some_and(|g| g.needs_display_on_bounds);
    m.ret_bool(r);
}

fn set_needs_display_on_bounds(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    g(m, this).needs_display_on_bounds = v;
}

fn redisplay_owner(m: &mut Machine, layer: Id) {
    let mut l = layer;
    for _ in 0..64 {
        let v = view_of(m, l);
        if v != NIL {
            super::view::set_needs_display(m, v);
            return;
        }
        let s = geom(m, l).map(|g| g.superlayer).unwrap_or(NIL);
        if s == NIL {
            return;
        }
        l = s;
    }
}

pub fn bounds(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = view_of(m, this);
    let r = if v != NIL { super::view::bounds_of(m, v) } else { geom(m, this).map(|g| g.bounds).unwrap_or_default() };
    m.ret_struct(dest, r);
}

pub fn frame_of_layer(m: &Machine, this: Id) -> Rect {
    let v = view_of(m, this);
    if v != NIL {
        return super::view::frame_of(m, v);
    }
    let Some(gm) = geom(m, this) else { return Rect::default() };
    let b = gm.bounds;
    let x = gm.position.x - gm.anchor.x * b.w;
    let y = gm.position.y - gm.anchor.y * b.h;
    if gm.transform.is_identity() {
        return Rect::new(x, y, b.w, b.h);
    }
    let local = Affine::translate(-(b.x + gm.anchor.x * b.w), -(b.y + gm.anchor.y * b.h)).concat(&gm.transform).concat(&Affine::translate(gm.position.x, gm.position.y));
    let pts = [(b.x, b.y), (b.x + b.w, b.y), (b.x, b.y + b.h), (b.x + b.w, b.y + b.h)].map(|(px, py)| local.apply(px, py));
    let minx = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let miny = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    let maxx = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
    let maxy = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
    Rect::new(minx, miny, maxx - minx, maxy - miny)
}

pub fn frame(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = frame_of_layer(m, this);
    m.ret_struct(dest, r);
}

fn set_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let v = view_of(m, this);
    if v != NIL {
        super::view::set_frame(m, v, f);
        return;
    }
    let d = g(m, this);
    d.bounds = Rect::new(d.bounds.x, d.bounds.y, f.w, f.h);
    d.position = Point { x: f.x + d.anchor.x * f.w, y: f.y + d.anchor.y * f.h };
    if let Some(gr) = d.gradient.as_mut() {
        gr.generation += 1;
    }
    redisplay_owner(m, this);
}

fn set_bounds(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, Rect) = m.args();
    let v = view_of(m, this);
    if v != NIL {
        msg(m, v, "setBounds:", &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
        return;
    }
    let d = g(m, this);
    d.bounds = b;
    if let Some(gr) = d.gradient.as_mut() {
        gr.generation += 1;
    }
    redisplay_owner(m, this);
}

fn position(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = view_of(m, this);
    let r = if v != NIL { m.objc.host::<ViewData>(v).map(|d| d.center).unwrap_or_default() } else { geom(m, this).map(|g| g.position).unwrap_or_default() };
    m.ret_struct(dest, r);
}

fn set_position(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let v = view_of(m, this);
    if v != NIL {
        msg(m, v, "setCenter:", &[p.x.to_bits(), p.y.to_bits()]);
        return;
    }
    g(m, this).position = p;
    redisplay_owner(m, this);
}

fn anchor(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = g(m, this).anchor;
    m.ret_struct(dest, r);
}

fn set_anchor(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    g(m, this).anchor = p;
    redisplay_owner(m, this);
}

fn hidden(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = view_of(m, this);
    let r = if v != NIL { m.objc.host::<ViewData>(v).is_some_and(|d| d.hidden) } else { g(m, this).hidden };
    m.ret_bool(r);
}

fn set_hidden(m: &mut Machine) {
    let (this, _sel, h): (Id, Sel, bool) = m.args();
    let v = view_of(m, this);
    if v != NIL {
        msg(m, v, "setHidden:", &[h as u32]);
        return;
    }
    g(m, this).hidden = h;
    redisplay_owner(m, this);
}

fn opacity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = view_of(m, this);
    let r = if v != NIL { m.objc.host::<ViewData>(v).map(|d| d.alpha).unwrap_or(1.0) } else { g(m, this).opacity };
    m.ret_f32(r);
}

fn set_opacity(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, f32) = m.args();
    let v = view_of(m, this);
    if v != NIL {
        msg(m, v, "setAlpha:", &[o.to_bits()]);
        return;
    }
    g(m, this).opacity = o;
    redisplay_owner(m, this);
}

fn background(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = view_of(m, this);
    let r = if v != NIL { m.objc.host::<ViewData>(v).map(|d| d.background).unwrap_or(NIL) } else { g(m, this).background };
    m.ret_u32(r);
}

fn set_background(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let v = view_of(m, this);
    if v != NIL {
        let color = if c == NIL { NIL } else { color_object(m, c) };
        msg(m, v, "setBackgroundColor:", &[color]);
        return;
    }
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut g(m, this).background, c);
    objc::release(m, old);
    redisplay_owner(m, this);
}

fn color_object(m: &mut Machine, c: Id) -> Id {
    if m.objc.host::<super::color::ColorData>(c).is_some() || m.objc.host::<super::color::PatternColor>(c).is_some() {
        return c;
    }
    let k = super::color::color_of(m, c);
    msg_class(m, "UIColor", "colorWithRed:green:blue:alpha:", &[k.r.to_bits(), k.g.to_bits(), k.b.to_bits(), k.a.to_bits()])
}

macro_rules! f32_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = g(m, this).$field;
            m.ret_f32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f32) = m.args();
            g(m, this).$field = v;
            redisplay_owner(m, this);
        }
    };
}

f32_prop!(corner, set_corner, corner);
f32_prop!(border_width, set_border_width, border_width);
f32_prop!(z_position, set_z_position, z);

macro_rules! obj_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = g(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = objc::retain(m, v);
            let old = std::mem::replace(&mut g(m, this).$field, v);
            objc::release(m, old);
            redisplay_owner(m, this);
        }
    };
}

obj_prop!(border_color, set_border_color, border_color);
obj_prop!(name, set_name, name);
obj_prop!(mask, set_mask, mask);
obj_prop!(gravity, set_gravity, gravity);
obj_prop!(min_filter, set_min_filter, min_filter);
obj_prop!(mag_filter, set_mag_filter, mag_filter);
obj_prop!(compositing_filter, set_compositing_filter, compositing_filter);

macro_rules! copied_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = g(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
            let old = std::mem::replace(&mut g(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

copied_prop!(filters, set_filters, filters);
copied_prop!(background_filters, set_background_filters, background_filters);
copied_prop!(actions, set_actions, actions);

fn contents_rect(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = g(m, this).contents_rect;
    m.ret_struct(dest, r);
}

fn set_contents_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    g(m, this).contents_rect = r;
    redisplay_owner(m, this);
}

fn double_sided(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = g(m, this).double_sided;
    m.ret_bool(r);
}

fn set_double_sided(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    g(m, this).double_sided = v;
    redisplay_owner(m, this);
}

pub fn default_group_opacity(m: &Machine) -> bool {
    match m.bundle.info.get("UIViewGroupOpacity").and_then(|v| v.as_boolean()) {
        Some(v) => v,
        None => super::linked_sdk_major(m) >= 7,
    }
}

pub fn allows_group_opacity(m: &Machine, layer: Id) -> bool {
    match geom(m, layer).and_then(|g| g.group_opacity) {
        Some(v) => v,
        None => default_group_opacity(m),
    }
}

fn group_opacity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = allows_group_opacity(m, this);
    m.ret_bool(r);
}

fn set_group_opacity(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    g(m, this).group_opacity = Some(v);
}

fn anchor_z(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = g(m, this).anchor_z;
    m.ret_f32(r);
}

fn set_anchor_z(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    g(m, this).anchor_z = v;
    redisplay_owner(m, this);
}

fn draws_async(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = g(m, this).draws_async;
    m.ret_bool(r);
}

fn set_draws_async(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    g(m, this).draws_async = v;
}

fn presents_with_transaction(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = g(m, this).presents_with_transaction;
    m.ret_bool(r);
}

fn set_presents_with_transaction(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    g(m, this).presents_with_transaction = v;
}

fn contents_are_flipped(m: &mut Machine) {
    m.ret_bool(false);
}

fn needs_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = view_of(m, this);
    let r = if v != NIL { super::view::view_data(m, v).is_some_and(|d| d.needs_layout) } else { g(m, this).needs_layout };
    m.ret_bool(r);
}

fn set_needs_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = view_of(m, this);
    if v != NIL {
        super::view::set_needs_layout(m, v);
    } else {
        g(m, this).needs_layout = true;
    }
}

pub fn layout_layer_tree(m: &mut Machine, layer: Id) {
    let v = view_of(m, layer);
    if v != NIL {
        super::view::layout_tree(m, v);
        return;
    }
    if std::mem::take(&mut g(m, layer).needs_layout) {
        msg(m, layer, "layoutSublayers", &[]);
    }
    let subs: Vec<Id> = g(m, layer).sublayers.iter().map(|(c, _)| *c).collect();
    for s in subs {
        layout_layer_tree(m, s);
    }
}

fn layout_if_needed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    layout_layer_tree(m, this);
}

fn layout_sublayers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = if view_of(m, this) != NIL { NIL } else { g(m, this).delegate };
    if d != NIL && objc::responds_to(m, d, "layoutSublayersOfLayer:") {
        msg(m, d, "layoutSublayersOfLayer:", &[this]);
    }
}

fn set_sublayers(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    ensure(m, this);
    let new = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    for c in &new {
        objc::retain(m, *c);
    }
    let cur = msg(m, this, "sublayers", &[]);
    let old = if cur == NIL { Vec::new() } else { crate::foundation::array::items_of(m, cur) };
    for c in old {
        msg(m, c, "removeFromSuperlayer", &[]);
    }
    for c in new {
        insert(m, this, c, None);
        objc::release(m, c);
    }
}

fn sublayer_transform(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = g(m, this).sublayer_transform;
    for (i, f) in t.iter().enumerate() {
        m.mem_mut().write_f32(dest + i as u32 * 4, *f);
    }
}

fn set_sublayer_transform(m: &mut Machine) {
    let w = words(m, 2, 16);
    let this = m.cpu.reg(0);
    let mut t = [0f32; 16];
    for (i, x) in w.iter().enumerate() {
        t[i] = f32::from_bits(*x);
    }
    g(m, this).sublayer_transform = t;
    redisplay_owner(m, this);
}

fn masks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = g(m, this).masks;
    m.ret_bool(r);
}

fn set_masks(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    g(m, this).masks = v;
    redisplay_owner(m, this);
}

fn shadow_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = g(m, this).shadow.0;
    m.ret_u32(r);
}

fn set_shadow_color(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut g(m, this).shadow.0, c);
    objc::release(m, old);
}

fn shadow_opacity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = g(m, this).shadow.1;
    m.ret_f32(r);
}

fn set_shadow_opacity(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    g(m, this).shadow.1 = v;
}

fn shadow_offset(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let p = g(m, this).shadow.2;
    m.ret_struct(dest, super::geometry::Size { w: p.x, h: p.y });
}

fn set_shadow_offset(m: &mut Machine) {
    let (this, _sel, w, h): (Id, Sel, f32, f32) = m.args();
    g(m, this).shadow.2 = Point { x: w, y: h };
}

fn shadow_radius(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = g(m, this).shadow.3;
    m.ret_f32(r);
}

fn set_shadow_radius(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    g(m, this).shadow.3 = v;
}

fn transform3d(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = view_of(m, this);
    let a = if v != NIL { m.objc.host::<ViewData>(v).map(|d| d.transform).unwrap_or_default() } else { g(m, this).transform };
    let vals = [a.a, a.b, 0.0, 0.0, a.c, a.d, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, a.tx, a.ty, 0.0, 1.0];
    for (i, f) in vals.iter().enumerate() {
        m.mem_mut().write_f32(dest + i as u32 * 4, *f);
    }
}

fn apply_affine(m: &mut Machine, this: Id, a: Affine) {
    let v = view_of(m, this);
    if v != NIL {
        msg(m, v, "setTransform:", &[a.a.to_bits(), a.b.to_bits(), a.c.to_bits(), a.d.to_bits(), a.tx.to_bits(), a.ty.to_bits()]);
        return;
    }
    g(m, this).transform = a;
    redisplay_owner(m, this);
}

fn set_transform3d(m: &mut Machine) {
    let w = words(m, 2, 16);
    let this = m.cpu.reg(0);
    let f: Vec<f32> = w.iter().map(|x| f32::from_bits(*x)).collect();
    apply_affine(m, this, Affine { a: f[0], b: f[1], c: f[4], d: f[5], tx: f[12], ty: f[13] });
}

fn affine(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = view_of(m, this);
    let a = if v != NIL { m.objc.host::<ViewData>(v).map(|d| d.transform).unwrap_or_default() } else { g(m, this).transform };
    m.ret_struct(dest, a);
}

fn set_affine(m: &mut Machine) {
    let w = words(m, 2, 6);
    let this = m.cpu.reg(0);
    let f: Vec<f32> = w.iter().map(|x| f32::from_bits(*x)).collect();
    apply_affine(m, this, Affine { a: f[0], b: f[1], c: f[2], d: f[3], tx: f[4], ty: f[5] });
}

fn host_view_subviews(m: &Machine, layer: Id) -> usize {
    let v = view_of(m, layer);
    m.objc.host::<ViewData>(v).map(|d| d.subviews.len()).unwrap_or(0)
}

fn detach(m: &mut Machine, child: Id) -> bool {
    let parent = g(m, child).superlayer;
    if parent == NIL {
        return false;
    }
    g(m, parent).sublayers.retain(|(c, _)| *c != child);
    g(m, child).superlayer = NIL;
    redisplay_owner(m, parent);
    true
}

fn insert(m: &mut Machine, parent: Id, child: Id, index: Option<usize>) {
    ensure(m, child);
    if view_of(m, child) != NIL {
        let cv = view_of(m, child);
        let pv = view_of(m, parent);
        if pv != NIL {
            match index {
                Some(i) => msg(m, pv, "insertSubview:atIndex:", &[cv, i as u32]),
                None => msg(m, pv, "addSubview:", &[cv]),
            };
            return;
        }
        m.crash("CALayer: moving a view's backing layer under a standalone layer is not implemented yet");
    }
    let child = objc::retain(m, child);
    if detach(m, child) {
        objc::release(m, child);
    }
    let subviews = host_view_subviews(m, parent);
    let list_len = g(m, parent).sublayers.len();
    let (slot, pos) = match index {
        Some(i) => {
            let slot = i.min(list_len);
            (slot, i.min(subviews))
        }
        None => (list_len, subviews),
    };
    g(m, parent).sublayers.insert(slot, (child, pos));
    g(m, child).superlayer = parent;
    redisplay_owner(m, parent);
}

fn add_sublayer(m: &mut Machine) {
    let (this, _sel, child): (Id, Sel, Id) = m.args();
    ensure(m, this);
    insert(m, this, child, None);
}

fn insert_at(m: &mut Machine) {
    let (this, _sel, child, i): (Id, Sel, Id, u32) = m.args();
    ensure(m, this);
    insert(m, this, child, Some(i as usize));
}

fn index_of(m: &mut Machine, parent: Id, sib: Id) -> Option<usize> {
    g(m, parent).sublayers.iter().position(|(c, _)| *c == sib)
}

fn insert_below(m: &mut Machine) {
    let (this, _sel, child, sib): (Id, Sel, Id, Id) = m.args();
    ensure(m, this);
    let i = index_of(m, this, sib);
    insert(m, this, child, Some(i.unwrap_or(0)));
}

fn insert_above(m: &mut Machine) {
    let (this, _sel, child, sib): (Id, Sel, Id, Id) = m.args();
    ensure(m, this);
    let i = index_of(m, this, sib).map(|i| i + 1);
    insert(m, this, child, i);
}

fn replace_sublayer(m: &mut Machine) {
    let (this, _sel, old, new): (Id, Sel, Id, Id) = m.args();
    let Some(i) = index_of(m, this, old) else { return };
    insert(m, this, new, Some(i));
    if detach(m, old) {
        objc::release(m, old);
    }
}

fn remove_from_superlayer(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = view_of(m, this);
    if v != NIL {
        msg(m, v, "removeFromSuperview", &[]);
        return;
    }
    if detach(m, this) {
        objc::release(m, this);
    }
}

fn sublayers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = view_of(m, this);
    let mut list: Vec<Id> = Vec::new();
    if v != NIL {
        let subs = m.objc.host::<ViewData>(v).map(|d| d.subviews.clone()).unwrap_or_default();
        for s in subs {
            let l = m.objc.host::<ViewData>(s).map(|d| d.layer).unwrap_or(NIL);
            if l != NIL {
                list.push(l);
            }
        }
    }
    list.extend(g(m, this).sublayers.iter().map(|(c, _)| *c));
    let r = if list.is_empty() { NIL } else { crate::foundation::array::new_array_autoreleased(m, &list) };
    m.ret_u32(r);
}

fn superlayer(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = view_of(m, this);
    let r = if v != NIL {
        let sv = m.objc.host::<ViewData>(v).map(|d| d.superview).unwrap_or(NIL);
        m.objc.host::<ViewData>(sv).map(|d| d.layer).unwrap_or(NIL)
    } else {
        g(m, this).superlayer
    };
    m.ret_u32(r);
}

pub fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = view_of(m, this);
    let r = if v != NIL { v } else { g(m, this).delegate };
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    g(m, this).delegate = d;
}

fn class_layer(m: &mut Machine) {
    let (cls, _sel): (crate::objc::Class, Sel) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn gradient(m: &mut Machine, this: Id) -> &mut Gradient {
    let d = g(m, this);
    if d.gradient.is_none() {
        d.gradient = Some(Gradient { colors: NIL, locations: NIL, start: Point { x: 0.5, y: 0.0 }, end: Point { x: 0.5, y: 1.0 }, generation: 1 });
    }
    d.gradient.as_mut().expect("gradient")
}

fn gr_colors(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gradient(m, this).colors;
    m.ret_u32(r);
}

fn gr_set_colors(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let a = if a == NIL { NIL } else { msg(m, a, "copy", &[]) };
    let gd = gradient(m, this);
    let old = std::mem::replace(&mut gd.colors, a);
    gd.generation += 1;
    objc::release(m, old);
    redisplay_owner(m, this);
}

fn gr_locations(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gradient(m, this).locations;
    m.ret_u32(r);
}

fn gr_set_locations(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let a = if a == NIL { NIL } else { msg(m, a, "copy", &[]) };
    let gd = gradient(m, this);
    let old = std::mem::replace(&mut gd.locations, a);
    gd.generation += 1;
    objc::release(m, old);
    redisplay_owner(m, this);
}

fn gr_start(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = gradient(m, this).start;
    m.ret_struct(dest, r);
}

fn gr_set_start(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let gd = gradient(m, this);
    gd.start = p;
    gd.generation += 1;
    redisplay_owner(m, this);
}

fn gr_end(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = gradient(m, this).end;
    m.ret_struct(dest, r);
}

fn gr_set_end(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let gd = gradient(m, this);
    gd.end = p;
    gd.generation += 1;
    redisplay_owner(m, this);
}

fn gr_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ensure(m, this);
    gradient(m, this);
    m.ret_u32(this);
}

pub fn gradient_stops(m: &mut Machine, gd: &Gradient) -> Vec<(f32, [f32; 4])> {
    let colors = if gd.colors == NIL { Vec::new() } else { crate::foundation::array::items_of(m, gd.colors) };
    let locs: Vec<f32> = if gd.locations == NIL {
        Vec::new()
    } else {
        crate::foundation::array::items_of(m, gd.locations).iter().map(|n| crate::foundation::number::number_of(m, *n).map(|x| x.as_f64() as f32).unwrap_or(0.0)).collect()
    };
    let n = colors.len();
    colors
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let k = super::color::color_of(m, *c);
            let t = locs.get(i).copied().unwrap_or(if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 });
            (t, [k.r, k.g, k.b, k.a])
        })
        .collect()
}

pub fn release_geom(m: &mut Machine, layer: Id) {
    super::quartz::forget_layer(m, layer);
    if let Some(values) = super::ext_take::<LayerValues>(m, layer) {
        let ids: Vec<Id> = values.0.into_iter().map(|(_, v)| v).collect();
        crate::foundation::util::release_all(m, &ids);
    }
    let Some(d) = super::ext_take::<Geom>(m, layer) else { return };
    let mut all = vec![d.background, d.border_color, d.name, d.mask, d.gravity, d.shadow.0, d.min_filter, d.mag_filter, d.filters, d.background_filters, d.compositing_filter, d.actions];
    if let Some(gr) = &d.gradient {
        all.push(gr.colors);
        all.push(gr.locations);
    }
    for (c, _) in &d.sublayers {
        if let Some(cg) = super::ext_get_mut::<Geom>(m, *c) {
            cg.superlayer = NIL;
        }
        all.push(*c);
    }
    crate::foundation::util::release_all(m, &all);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct LayerValues(Vec<(String, Id)>);

fn value_for_undefined_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = crate::foundation::string::to_rust(m, key);
    let r = ext_get::<LayerValues>(m, this).and_then(|v| v.0.iter().find(|(n, _)| *n == k).map(|(_, v)| *v)).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_value_for_undefined_key(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    let k = crate::foundation::string::to_rust(m, key);
    let value = objc::retain(m, value);
    let values = &mut ext::<LayerValues>(m, this).0;
    let old = match values.iter_mut().find(|(n, _)| *n == k) {
        Some(slot) => std::mem::replace(&mut slot.1, value),
        None => {
            values.push((k, value));
            NIL
        }
    };
    objc::release(m, old);
}

pub const METHODS: &[(&str, crate::HostFn)] = &[
    ("valueForUndefinedKey:", value_for_undefined_key),
    ("setValue:forUndefinedKey:", set_value_for_undefined_key),
    ("setFrame:", set_frame),
    ("setBounds:", set_bounds),
    ("needsDisplayOnBoundsChange", needs_display_on_bounds),
    ("setNeedsDisplayOnBoundsChange:", set_needs_display_on_bounds),
    ("minificationFilter", min_filter),
    ("setMinificationFilter:", set_min_filter),
    ("magnificationFilter", mag_filter),
    ("setMagnificationFilter:", set_mag_filter),
    ("position", position),
    ("setPosition:", set_position),
    ("anchorPoint", anchor),
    ("setAnchorPoint:", set_anchor),
    ("isHidden", hidden),
    ("setHidden:", set_hidden),
    ("opacity", opacity),
    ("setOpacity:", set_opacity),
    ("backgroundColor", background),
    ("setBackgroundColor:", set_background),
    ("cornerRadius", corner),
    ("setCornerRadius:", set_corner),
    ("borderWidth", border_width),
    ("setBorderWidth:", set_border_width),
    ("borderColor", border_color),
    ("setBorderColor:", set_border_color),
    ("masksToBounds", masks),
    ("setMasksToBounds:", set_masks),
    ("zPosition", z_position),
    ("setZPosition:", set_z_position),
    ("name", name),
    ("setName:", set_name),
    ("mask", mask),
    ("setMask:", set_mask),
    ("contentsGravity", gravity),
    ("setContentsGravity:", set_gravity),
    ("shadowColor", shadow_color),
    ("setShadowColor:", set_shadow_color),
    ("shadowOpacity", shadow_opacity),
    ("setShadowOpacity:", set_shadow_opacity),
    ("shadowOffset", shadow_offset),
    ("setShadowOffset:", set_shadow_offset),
    ("shadowRadius", shadow_radius),
    ("setShadowRadius:", set_shadow_radius),
    ("transform", transform3d),
    ("setTransform:", set_transform3d),
    ("affineTransform", affine),
    ("setAffineTransform:", set_affine),
    ("addSublayer:", add_sublayer),
    ("insertSublayer:atIndex:", insert_at),
    ("insertSublayer:below:", insert_below),
    ("insertSublayer:above:", insert_above),
    ("replaceSublayer:with:", replace_sublayer),
    ("removeFromSuperlayer", remove_from_superlayer),
    ("sublayers", sublayers),
    ("superlayer", superlayer),
    ("setDelegate:", set_delegate),
    ("renderInContext:", super::render::render_in_context),
    ("contentsRect", contents_rect),
    ("setContentsRect:", set_contents_rect),
    ("sublayerTransform", sublayer_transform),
    ("setSublayerTransform:", set_sublayer_transform),
    ("isDoubleSided", double_sided),
    ("doubleSided", double_sided),
    ("setDoubleSided:", set_double_sided),
    ("filters", filters),
    ("setFilters:", set_filters),
    ("backgroundFilters", background_filters),
    ("setBackgroundFilters:", set_background_filters),
    ("compositingFilter", compositing_filter),
    ("setCompositingFilter:", set_compositing_filter),
    ("actions", actions),
    ("setActions:", set_actions),
    ("allowsGroupOpacity", group_opacity),
    ("setAllowsGroupOpacity:", set_group_opacity),
    ("anchorPointZ", anchor_z),
    ("setAnchorPointZ:", set_anchor_z),
    ("drawsAsynchronously", draws_async),
    ("setDrawsAsynchronously:", set_draws_async),
    ("contentsAreFlipped", contents_are_flipped),
    ("needsLayout", needs_layout),
    ("setNeedsLayout", set_needs_layout),
    ("layoutIfNeeded", layout_if_needed),
    ("layoutSublayers", layout_sublayers),
    ("setSublayers:", set_sublayers),
];

pub const EAGL_METHODS: &[(&str, crate::HostFn)] = &[
    ("presentsWithTransaction", presents_with_transaction),
    ("setPresentsWithTransaction:", set_presents_with_transaction),
];

pub const CLASS_METHODS: &[(&str, crate::HostFn)] = &[("layer", class_layer)];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "CAGradientLayer",
    superclass: Some("CALayer"),
    class_methods: &[],
    instance_methods: &[
        ("init", gr_init),
        ("colors", gr_colors),
        ("setColors:", gr_set_colors),
        ("locations", gr_locations),
        ("setLocations:", gr_set_locations),
        ("startPoint", gr_start),
        ("setStartPoint:", gr_set_start),
        ("endPoint", gr_end),
        ("setEndPoint:", gr_set_end),
    ],
},
    ClassTemplate {
        name: "CATextLayer",
        superclass: Some("CALayer"),
        class_methods: &[],
        instance_methods: &[
            ("string", text_string),
            ("setString:", text_set_string),
            ("font", text_font),
            ("setFont:", text_set_font),
            ("fontSize", text_font_size),
            ("setFontSize:", text_set_font_size),
            ("foregroundColor", text_foreground),
            ("setForegroundColor:", text_set_foreground),
            ("alignmentMode", text_alignment),
            ("setAlignmentMode:", text_set_alignment),
            ("isWrapped", text_wrapped),
            ("wrapped", text_wrapped),
            ("setWrapped:", text_set_wrapped),
            ("truncationMode", text_truncation),
            ("setTruncationMode:", text_set_truncation),
            ("drawInContext:", text_draw),
            ("dealloc", text_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn group_opacity_follows_the_info_plist_and_linked_sdk() {
        let mut b = Bench::new();
        let l = b.class_msg("CALayer", "layer", &[]);
        assert!(!default_group_opacity(&b.m));
        assert_eq!(b.msg(l, "allowsGroupOpacity", &[]) & 0xff, 0);
        b.m.bundle.info.insert("DTSDKName".into(), "iphoneos10.2".into());
        assert!(allows_group_opacity(&b.m, l));
        b.m.bundle.info.insert("UIViewGroupOpacity".into(), false.into());
        assert!(!allows_group_opacity(&b.m, l));
        b.msg(l, "setAllowsGroupOpacity:", &[1]);
        assert_eq!(b.msg(l, "allowsGroupOpacity", &[]) & 0xff, 1);
    }
}
