use super::geometry::{Affine, Point, Rect};
use super::layer::{geom, view_of, Geom};
use super::view::{LayerData, ViewData};
use super::{ext, ext_get, ext_take};
use crate::foundation::string::{get_or_constant, to_rust};
use crate::objc::{self, msg, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const MAX_DEPTH: usize = 256;

fn local_to_parent(m: &Machine, layer: Id) -> (Id, Affine) {
    let v = view_of(m, layer);
    if v != NIL {
        let Some(d) = m.objc.host::<ViewData>(v) else { return (NIL, Affine::IDENTITY) };
        let b = d.bounds;
        let a = Affine::translate(-(b.x + b.w / 2.0), -(b.y + b.h / 2.0)).concat(&d.transform).concat(&Affine::translate(d.center.x, d.center.y));
        let parent = m.objc.host::<ViewData>(d.superview).map(|s| s.layer).unwrap_or(NIL);
        return (parent, a);
    }
    let Some(gm) = geom(m, layer) else { return (NIL, Affine::IDENTITY) };
    let b = gm.bounds;
    let a = Affine::translate(-(b.x + gm.anchor.x * b.w), -(b.y + gm.anchor.y * b.h)).concat(&gm.transform).concat(&Affine::translate(gm.position.x, gm.position.y));
    (gm.superlayer, a)
}

pub fn to_parent(m: &Machine, layer: Id) -> (Id, Affine) {
    let (parent, a) = local_to_parent(m, layer);
    match super::layer::sublayer_affine_of(m, parent) {
        Some(s) => (parent, a.concat(&s)),
        None => (parent, a),
    }
}

pub fn to_root(m: &Machine, layer: Id) -> Affine {
    let mut total = Affine::IDENTITY;
    let mut cur = layer;
    for _ in 0..MAX_DEPTH {
        if cur == NIL {
            break;
        }
        let (parent, a) = to_parent(m, cur);
        total = total.concat(&a);
        cur = parent;
    }
    total
}

pub fn between(m: &Machine, from: Id, to: Id) -> Affine {
    let up = if from == NIL { Affine::IDENTITY } else { to_root(m, from) };
    let down = if to == NIL { Affine::IDENTITY } else { to_root(m, to).invert().unwrap_or(Affine::IDENTITY) };
    up.concat(&down)
}

pub fn layer_bounds(m: &Machine, layer: Id) -> Rect {
    let v = view_of(m, layer);
    if v != NIL {
        return super::view::bounds_of(m, v);
    }
    geom(m, layer).map(|g| g.bounds).unwrap_or_default()
}

pub fn visible_rect_of(m: &Machine, layer: Id) -> Option<Rect> {
    let mut visible = layer_bounds(m, layer);
    let mut to_cur = Affine::IDENTITY;
    let mut cur = layer;
    for _ in 0..MAX_DEPTH {
        let (parent, a) = to_parent(m, cur);
        if parent == NIL {
            break;
        }
        to_cur = to_cur.concat(&a);
        cur = parent;
        if objc::is_kind_of(m, cur, "CAScrollLayer") {
            let back = to_cur.invert()?;
            visible = visible.intersection(&back.apply_rect(layer_bounds(m, cur)))?;
        }
    }
    Some(visible)
}

fn null_rect() -> Rect {
    Rect::new(f32::INFINITY, f32::INFINITY, 0.0, 0.0)
}

fn convert_point_from(m: &mut Machine) {
    let (dest, (this, _sel, p, from)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    let (x, y) = between(m, from, this).apply(p.x, p.y);
    m.ret_struct(dest, Point { x, y });
}

fn convert_point_to(m: &mut Machine) {
    let (dest, (this, _sel, p, to)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    let (x, y) = between(m, this, to).apply(p.x, p.y);
    m.ret_struct(dest, Point { x, y });
}

fn convert_rect_from(m: &mut Machine) {
    let (dest, (this, _sel, r, from)): (GuestPtr, (Id, Sel, Rect, Id)) = m.args_stret();
    let out = between(m, from, this).apply_rect(r);
    m.ret_struct(dest, out);
}

fn convert_rect_to(m: &mut Machine) {
    let (dest, (this, _sel, r, to)): (GuestPtr, (Id, Sel, Rect, Id)) = m.args_stret();
    let out = between(m, this, to).apply_rect(r);
    m.ret_struct(dest, out);
}

fn visible_rect(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = visible_rect_of(m, this).unwrap_or_else(null_rect);
    m.ret_struct(dest, r);
}

fn hit_test(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let r = hit_layer(m, this, p);
    m.ret_u32(r);
}

fn hit_layer(m: &mut Machine, layer: Id, p: Point) -> Id {
    if msg(m, layer, "isHidden", &[]) & 0xff != 0 {
        return NIL;
    }
    let (_, a) = to_parent(m, layer);
    let Some(inv) = a.invert() else { return NIL };
    let (x, y) = inv.apply(p.x, p.y);
    let local = Point { x, y };
    if msg(m, layer, "containsPoint:", &[local.x.to_bits(), local.y.to_bits()]) & 0xff == 0 {
        return NIL;
    }
    let subs = msg(m, layer, "sublayers", &[]);
    let mut list = if subs == NIL { Vec::new() } else { crate::foundation::array::items_of(m, subs) };
    list.sort_by(|x, y| layer_z(m, *x).total_cmp(&layer_z(m, *y)));
    for sub in list.into_iter().rev() {
        let r = msg(m, sub, "hitTest:", &[local.x.to_bits(), local.y.to_bits()]);
        if r != NIL {
            return r;
        }
    }
    layer
}

fn layer_z(m: &Machine, layer: Id) -> f32 {
    geom(m, layer).map(|g| g.z).unwrap_or(0.0)
}

fn contains_point(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let r = layer_bounds(m, this).contains(p);
    m.ret_bool(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Extras {
    shadow_path: Id,
    edge_mask: Option<u32>,
    #[serde(default)]
    rasterize: bool,
    #[serde(default)]
    raster_scale: Option<f32>,
}

fn should_rasterize(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Extras>(m, this).is_some_and(|e| e.rasterize);
    m.ret_bool(r);
}

fn set_should_rasterize(m: &mut Machine) {
    let (this, _sel, on): (Id, Sel, bool) = m.args();
    ext::<Extras>(m, this).rasterize = on;
}

fn rasterization_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Extras>(m, this).and_then(|e| e.raster_scale).unwrap_or(1.0);
    m.ret_f32(r);
}

fn set_rasterization_scale(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, f32) = m.args();
    ext::<Extras>(m, this).raster_scale = Some(s);
}

fn shadow_path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Extras>(m, this).map(|e| e.shadow_path).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_shadow_path(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    let path = objc::retain(m, path);
    let old = std::mem::replace(&mut ext::<Extras>(m, this).shadow_path, path);
    objc::release(m, old);
}

fn edge_antialiasing_mask(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Extras>(m, this).and_then(|e| e.edge_mask).unwrap_or(15);
    m.ret_u32(r);
}

fn set_edge_antialiasing_mask(m: &mut Machine) {
    let (this, _sel, mask): (Id, Sel, u32) = m.args();
    ext::<Extras>(m, this).edge_mask = Some(mask & 15);
}

pub fn release_extras(m: &mut Machine, layer: Id) {
    if let Some(e) = ext_take::<Extras>(m, layer) {
        objc::release(m, e.shadow_path);
    }
    ext_take::<ModelOf>(m, layer);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ModelOf(Id);

fn model_geom(m: &Machine, layer: Id) -> Geom {
    let mut g = geom(m, layer).cloned().unwrap_or_default();
    let v = view_of(m, layer);
    if let Some(d) = m.objc.host::<ViewData>(v) {
        g.bounds = d.bounds;
        g.position = d.center;
        g.hidden = d.hidden;
        g.opacity = d.alpha;
        g.transform = d.transform;
        g.background = d.background;
        g.masks = g.masks || d.clips;
    }
    g
}

fn presented_geom(m: &mut Machine, layer: Id) -> Geom {
    let mut g = model_geom(m, layer);
    let v = view_of(m, layer);
    if v != NIL {
        if let Some(p) = super::animation::presentation(m, v) {
            g.bounds = super::animation::presented_bounds(g.bounds, &p);
            g.position = p.center.unwrap_or(g.position);
            g.opacity = p.alpha.unwrap_or(g.opacity);
            g.transform = p.transform.unwrap_or(g.transform);
        }
        let mut center = (g.position.x, g.position.y);
        super::quartz::apply_view(m, layer, &mut g.bounds, &mut center, &mut g.opacity, &mut g.transform);
        g.position = Point { x: center.0, y: center.1 };
    } else {
        super::quartz::apply(m, layer, &mut g);
    }
    g
}

fn adopt(m: &mut Machine, to: Id, src: &Geom) {
    let objects = [src.background, src.border_color, src.name, src.gravity, src.shadow.0, src.min_filter, src.mag_filter, src.filters, src.background_filters, src.compositing_filter, src.actions];
    for id in objects {
        objc::retain(m, id);
    }
    let gradient = src.gradient.clone();
    if let Some(gr) = &gradient {
        objc::retain(m, gr.colors);
        objc::retain(m, gr.locations);
    }
    let d = ext::<Geom>(m, to);
    let old = [d.background, d.border_color, d.name, d.gravity, d.shadow.0, d.min_filter, d.mag_filter, d.filters, d.background_filters, d.compositing_filter, d.actions];
    let old_gradient = d.gradient.take();
    d.bounds = src.bounds;
    d.position = src.position;
    d.anchor = src.anchor;
    d.hidden = src.hidden;
    d.opacity = src.opacity;
    d.corner = src.corner;
    d.border_width = src.border_width;
    d.masks = src.masks;
    d.z = src.z;
    d.transform = src.transform;
    d.needs_display_on_bounds = src.needs_display_on_bounds;
    d.contents_rect = src.contents_rect;
    d.sublayer_transform = src.sublayer_transform;
    d.double_sided = src.double_sided;
    d.background = objects[0];
    d.border_color = objects[1];
    d.name = objects[2];
    d.gravity = objects[3];
    d.shadow = (objects[4], src.shadow.1, src.shadow.2, src.shadow.3);
    d.min_filter = objects[5];
    d.mag_filter = objects[6];
    d.filters = objects[7];
    d.background_filters = objects[8];
    d.compositing_filter = objects[9];
    d.actions = objects[10];
    d.gradient = gradient;
    crate::foundation::util::release_all(m, &old);
    if let Some(gr) = old_gradient {
        crate::foundation::util::release_all(m, &[gr.colors, gr.locations]);
    }
}

fn init_with_layer(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if m.objc.host::<LayerData>(this).is_none() {
        m.objc.set_host(this, LayerData { view: NIL, contents_scale: 1.0, drawable_properties: NIL, opaque: false, contents: NIL });
    }
    if other != NIL {
        let src = model_geom(m, other);
        adopt(m, this, &src);
        let (scale, opaque, contents) = m.objc.host::<LayerData>(other).map(|l| (l.contents_scale, l.opaque, l.contents)).unwrap_or((1.0, false, NIL));
        let contents = objc::retain(m, contents);
        let old = m.objc.host_mut::<LayerData>(this).map(|l| {
            l.contents_scale = scale;
            l.opaque = opaque;
            std::mem::replace(&mut l.contents, contents)
        });
        objc::release(m, old.unwrap_or(NIL));
        super::quartz::copy_shape(m, other, this);
        if let Some(path) = ext_get::<Extras>(m, other).map(|e| e.shadow_path) {
            let path = objc::retain(m, path);
            let old = std::mem::replace(&mut ext::<Extras>(m, this).shadow_path, path);
            objc::release(m, old);
        }
        if let Some((mask, rasterize, scale)) = ext_get::<Extras>(m, other).map(|e| (e.edge_mask, e.rasterize, e.raster_scale)) {
            let e = ext::<Extras>(m, this);
            e.edge_mask = mask;
            e.rasterize = rasterize;
            e.raster_scale = scale;
        }
    }
    m.ret_u32(this);
}

fn presentation_layer(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let model = ext_get::<ModelOf>(m, this).map(|x| x.0).unwrap_or(this);
    let cls = objc::isa(m, model);
    let copy = msg(m, cls, "alloc", &[]);
    let copy = msg(m, copy, "initWithLayer:", &[model]);
    if copy == NIL {
        m.ret_u32(NIL);
        return;
    }
    let presented = presented_geom(m, model);
    adopt(m, copy, &presented);
    ext::<ModelOf>(m, copy).0 = model;
    let r = objc::autorelease(m, copy);
    m.ret_u32(r);
}

fn model_layer(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ModelOf>(m, this).map(|x| x.0).unwrap_or(this);
    m.ret_u32(r);
}

fn scroll_layer_of(m: &Machine, layer: Id) -> Option<(Id, Affine)> {
    let mut to_cur = Affine::IDENTITY;
    let mut cur = layer;
    for _ in 0..MAX_DEPTH {
        let (parent, a) = to_parent(m, cur);
        if parent == NIL {
            return None;
        }
        to_cur = to_cur.concat(&a);
        cur = parent;
        if objc::is_kind_of(m, cur, "CAScrollLayer") {
            return Some((cur, to_cur));
        }
    }
    None
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ScrollMode(Id);

fn scroll_mode_name(m: &mut Machine, layer: Id) -> String {
    match ext_get::<ScrollMode>(m, layer).map(|s| s.0).unwrap_or(NIL) {
        NIL => "both".to_string(),
        s => to_rust(m, s),
    }
}

pub fn scrolled_origin(mode: &str, current: Point, target: Point) -> Point {
    match mode {
        "none" => current,
        "vertically" => Point { x: current.x, y: target.y },
        "horizontally" => Point { x: target.x, y: current.y },
        _ => target,
    }
}

pub fn origin_showing(visible: Rect, r: Rect) -> Point {
    let axis = |start: f32, len: f32, rs: f32, rlen: f32| {
        if rs < start || rlen > len {
            rs
        } else if rs + rlen > start + len {
            rs + rlen - len
        } else {
            start
        }
    };
    Point { x: axis(visible.x, visible.w, r.x, r.w), y: axis(visible.y, visible.h, r.y, r.h) }
}

fn scroll_to(m: &mut Machine, layer: Id, p: Point) {
    let mode = scroll_mode_name(m, layer);
    let b = layer_bounds(m, layer);
    let o = scrolled_origin(&mode, Point { x: b.x, y: b.y }, p);
    msg(m, layer, "setBounds:", &[o.x.to_bits(), o.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
}

fn scroll_to_point(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    scroll_to(m, this, p);
}

fn scroll_to_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let b = layer_bounds(m, this);
    scroll_to(m, this, origin_showing(b, r));
}

fn scroll_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match ext_get::<ScrollMode>(m, this).map(|s| s.0).unwrap_or(NIL) {
        NIL => get_or_constant(m, "both"),
        s => s,
    };
    m.ret_u32(r);
}

fn set_scroll_mode(m: &mut Machine) {
    let (this, _sel, mode): (Id, Sel, Id) = m.args();
    let mode = if mode == NIL { NIL } else { msg(m, mode, "copy", &[]) };
    let old = std::mem::replace(&mut ext::<ScrollMode>(m, this).0, mode);
    objc::release(m, old);
}

fn scroll_layer_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(s) = ext_take::<ScrollMode>(m, this) {
        objc::release(m, s.0);
    }
    let sup = objc::class_named(m, "CALayer");
    let imp = objc::lookup_from_class(m, this, sup, sel);
    m.call_guest(imp, &[this, sel]);
}

fn scroll_point(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let Some((scroller, to_scroller)) = scroll_layer_of(m, this) else { return };
    let (x, y) = to_scroller.apply(p.x, p.y);
    scroll_to(m, scroller, Point { x, y });
}

fn scroll_rect_to_visible(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let Some((scroller, to_scroller)) = scroll_layer_of(m, this) else { return };
    let target = to_scroller.apply_rect(r);
    let b = layer_bounds(m, scroller);
    scroll_to(m, scroller, origin_showing(b, target));
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "CAScrollLayer",
    superclass: Some("CALayer"),
    class_methods: &[],
    instance_methods: &[
        ("scrollToPoint:", scroll_to_point),
        ("scrollToRect:", scroll_to_rect),
        ("scrollMode", scroll_mode),
        ("setScrollMode:", set_scroll_mode),
        ("dealloc", scroll_layer_dealloc),
    ],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "CALayer",
    class_methods: &[],
    instance_methods: &[
        ("convertPoint:fromLayer:", convert_point_from),
        ("convertPoint:toLayer:", convert_point_to),
        ("convertRect:fromLayer:", convert_rect_from),
        ("convertRect:toLayer:", convert_rect_to),
        ("containsPoint:", contains_point),
        ("hitTest:", hit_test),
        ("visibleRect", visible_rect),
        ("scrollPoint:", scroll_point),
        ("scrollRectToVisible:", scroll_rect_to_visible),
        ("initWithLayer:", init_with_layer),
        ("presentationLayer", presentation_layer),
        ("modelLayer", model_layer),
        ("shadowPath", shadow_path),
        ("setShadowPath:", set_shadow_path),
        ("edgeAntialiasingMask", edge_antialiasing_mask),
        ("setEdgeAntialiasingMask:", set_edge_antialiasing_mask),
        ("shouldRasterize", should_rasterize),
        ("setShouldRasterize:", set_should_rasterize),
        ("rasterizationScale", rasterization_scale),
        ("setRasterizationScale:", set_rasterization_scale),
    ],
}];

#[cfg(test)]
mod tests {
    use super::*;

    fn layer_at(b: &mut crate::testbench::Bench, parent: Id, r: Rect) -> Id {
        let l = b.class_msg("CALayer", "layer", &[]);
        b.msg(l, "setFrame:", &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]);
        if parent != NIL {
            b.msg(parent, "addSublayer:", &[l]);
        }
        l
    }

    #[test]
    fn hit_test_returns_the_deepest_layer_under_the_point() {
        let mut b = crate::testbench::Bench::new();
        let root = layer_at(&mut b, NIL, Rect::new(0.0, 0.0, 100.0, 100.0));
        let child = layer_at(&mut b, root, Rect::new(10.0, 10.0, 20.0, 20.0));
        let leaf = layer_at(&mut b, child, Rect::new(5.0, 5.0, 5.0, 5.0));
        let hit = |b: &mut crate::testbench::Bench, x: f32, y: f32| b.msg(root, "hitTest:", &[x.to_bits(), y.to_bits()]);
        assert_eq!(hit(&mut b, 17.0, 17.0), leaf);
        assert_eq!(hit(&mut b, 12.0, 12.0), child);
        assert_eq!(hit(&mut b, 50.0, 50.0), root);
        assert_eq!(hit(&mut b, 150.0, 150.0), NIL);
        b.msg(child, "setHidden:", &[1]);
        assert_eq!(hit(&mut b, 17.0, 17.0), root);
    }

    #[test]
    fn scroll_modes_limit_axes() {
        let cur = Point { x: 1.0, y: 2.0 };
        let to = Point { x: 10.0, y: 20.0 };
        assert_eq!(scrolled_origin("both", cur, to), to);
        assert_eq!(scrolled_origin("none", cur, to), cur);
        assert_eq!(scrolled_origin("vertically", cur, to), Point { x: 1.0, y: 20.0 });
        assert_eq!(scrolled_origin("horizontally", cur, to), Point { x: 10.0, y: 2.0 });
    }

    #[test]
    fn scrolling_a_rect_into_view_moves_the_least() {
        let visible = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(origin_showing(visible, Rect::new(10.0, 10.0, 20.0, 20.0)), Point { x: 0.0, y: 0.0 });
        assert_eq!(origin_showing(visible, Rect::new(150.0, 10.0, 20.0, 20.0)), Point { x: 70.0, y: 0.0 });
        assert_eq!(origin_showing(Rect::new(50.0, 50.0, 100.0, 100.0), Rect::new(10.0, 60.0, 20.0, 20.0)), Point { x: 10.0, y: 50.0 });
    }
}
