use super::geometry::{Affine, Rect};
use super::layer::{geom, view_of, Geom, UNIT_RECT};
use super::layer_space::{layer_bounds, to_parent};
use super::view::{bounds_of, LayerData, ViewData};
use crate::frameworks::cg;
use crate::objc::{self, msg, CategoryTemplate, Id, Sel, NIL};
use crate::uikit::png::Decoded;
use crate::Machine;

const MAX_DEPTH: u32 = 128;
const MAX_TILES: i32 = 4096;

struct Pass {
    ctx: Id,
    capture_gl: bool,
    flipped: bool,
}

fn det(a: &Affine) -> f32 {
    a.a * a.d - a.b * a.c
}

pub fn render_layer_tree(m: &mut Machine, ctx: Id, layer: Id, capture_gl: bool) {
    if layer == NIL || !cg::is_context(m, ctx) {
        return;
    }
    let pass = Pass { ctx, capture_gl, flipped: det(&cg::ctm_of(m, ctx)) < 0.0 };
    let Some((hidden, alpha)) = visibility(m, layer) else { return };
    if hidden {
        return;
    }
    cg::push_gstate(m, ctx);
    cg::multiply_alpha(m, ctx, alpha);
    draw_grouped(m, &pass, layer, alpha, 0);
    cg::pop_gstate(m, ctx);
}

fn draw_grouped(m: &mut Machine, pass: &Pass, layer: Id, alpha: f32, depth: u32) {
    let group = alpha < 1.0 && has_children(m, layer) && super::layer::allows_group_opacity(m, layer);
    if group {
        cg::begin_transparency(m, pass.ctx);
    }
    draw_tree(m, pass, layer, depth);
    if group {
        cg::end_transparency(m, pass.ctx);
    }
}

fn has_children(m: &Machine, layer: Id) -> bool {
    let v = view_of(m, layer);
    geom(m, layer).is_some_and(|g| !g.sublayers.is_empty()) || m.objc.host::<ViewData>(v).is_some_and(|d| !d.subviews.is_empty())
}

fn visibility(m: &Machine, layer: Id) -> Option<(bool, f32)> {
    let v = view_of(m, layer);
    if let Some(d) = m.objc.host::<ViewData>(v) {
        return Some((d.hidden, d.alpha.clamp(0.0, 1.0)));
    }
    let g = geom(m, layer)?;
    Some((g.hidden, g.opacity.clamp(0.0, 1.0)))
}

fn children(m: &Machine, layer: Id, g: &Geom) -> Vec<Id> {
    let v = view_of(m, layer);
    let mut extra: Vec<(Id, usize, f32)> = g.sublayers.iter().map(|(l, pos)| (*l, *pos, geom(m, *l).map(|x| x.z).unwrap_or(0.0))).collect();
    extra.sort_by(|x, y| x.2.total_cmp(&y.2));
    let subviews = m.objc.host::<ViewData>(v).map(|d| d.subviews.clone()).unwrap_or_default();
    if subviews.is_empty() {
        return extra.into_iter().map(|e| e.0).collect();
    }
    let mut out = Vec::new();
    let count = subviews.len();
    for (i, sub) in subviews.into_iter().enumerate() {
        out.extend(extra.iter().filter(|e| e.1 == i).map(|e| e.0));
        if let Some(l) = m.objc.host::<ViewData>(sub).map(|d| d.layer).filter(|l| *l != NIL) {
            out.push(l);
        }
    }
    out.extend(extra.iter().filter(|e| e.1 >= count).map(|e| e.0));
    out
}

fn draw_tree(m: &mut Machine, pass: &Pass, layer: Id, depth: u32) {
    if depth > MAX_DEPTH {
        return;
    }
    let g = geom(m, layer).cloned().unwrap_or_default();
    let v = view_of(m, layer);
    let b = layer_bounds(m, layer);
    let clips = g.masks || m.objc.host::<ViewData>(v).is_some_and(|d| d.clips);
    let facing = g.double_sided || (det(&cg::ctm_of(m, pass.ctx)) < 0.0) == pass.flipped;
    if facing {
        draw_content(m, pass, layer, v, &g, b);
    }
    let subs = children(m, layer, &g);
    if subs.is_empty() {
        return;
    }
    cg::push_gstate(m, pass.ctx);
    if clips {
        cg::clip_context_to_rect(m, pass.ctx, b);
    }
    for sub in subs {
        let Some((hidden, alpha)) = visibility(m, sub) else { continue };
        if hidden || alpha <= 0.0 {
            continue;
        }
        let (_, local) = to_parent(m, sub);
        cg::push_gstate(m, pass.ctx);
        cg::concat_ctm_with(m, pass.ctx, local);
        cg::multiply_alpha(m, pass.ctx, alpha);
        draw_grouped(m, pass, sub, alpha, depth + 1);
        cg::pop_gstate(m, pass.ctx);
    }
    cg::pop_gstate(m, pass.ctx);
}

fn draw_content(m: &mut Machine, pass: &Pass, layer: Id, v: Id, g: &Geom, b: Rect) {
    let background = match m.objc.host::<ViewData>(v) {
        Some(d) => d.background,
        None => g.background,
    };
    draw_background(m, pass.ctx, background, b);
    if let Some(gr) = &g.gradient {
        draw_gradient(m, pass.ctx, gr, b);
    }
    if super::compositor::is_gl_layer(m, layer) {
        if pass.capture_gl {
            draw_gl(m, pass.ctx, layer, b);
        }
    } else if !draw_image(m, pass.ctx, layer, v, g, b) {
        draw_custom(m, pass.ctx, layer, v, g, b);
    }
    draw_border(m, pass.ctx, g, b);
}

fn draw_background(m: &mut Machine, ctx: Id, color: Id, b: Rect) {
    if color == NIL {
        return;
    }
    if let Some(img) = m.objc.host::<super::color::PatternColor>(color).map(|p| p.image) {
        draw_pattern(m, ctx, img, b);
        return;
    }
    let c = super::color::color_of(m, color);
    if c.a > 0.0 {
        cg::fill_rect_rgba(m, ctx, b, [c.r, c.g, c.b, c.a]);
    }
}

fn draw_pattern(m: &mut Machine, ctx: Id, img: Id, b: Rect) {
    let Some((cgi, _)) = super::image::cg_and_scale(m, img) else { return };
    let (tw, th) = super::image::point_size_pub(m, img);
    if tw <= 0.0 || th <= 0.0 {
        return;
    }
    let (x0, x1) = ((b.x / tw).floor() as i32, ((b.x + b.w) / tw).ceil() as i32);
    let (y0, y1) = ((b.y / th).floor() as i32, ((b.y + b.h) / th).ceil() as i32);
    if (x1 - x0).saturating_mul(y1 - y0) > MAX_TILES {
        return;
    }
    cg::push_gstate(m, ctx);
    cg::clip_context_to_rect(m, ctx, b);
    for j in y0..y1 {
        for i in x0..x1 {
            cg::draw_image_uikit(m, ctx, Rect::new(i as f32 * tw, j as f32 * th, tw, th), cgi, 1.0);
        }
    }
    cg::pop_gstate(m, ctx);
}

fn draw_gradient(m: &mut Machine, ctx: Id, gr: &super::layer::Gradient, b: Rect) {
    if b.w <= 0.0 || b.h <= 0.0 {
        return;
    }
    let s = super::raster_scale(b.w, b.h);
    let w = ((b.w * s).ceil() as u32).clamp(1, 1024);
    let h = ((b.h * s).ceil() as u32).clamp(1, 1024);
    let Some(rgba) = super::compositor::gradient_pixels(m, gr, w, h) else { return };
    let img = cg::new_image(m, Decoded { width: w, height: h, rgba, has_alpha: true, gray: false });
    cg::draw_image_uikit(m, ctx, b, img, 1.0);
    objc::release(m, img);
}

fn draw_gl(m: &mut Machine, ctx: Id, layer: Id, b: Rect) {
    let Some((mut rgba, w, h)) = super::compositor::gl_layer_pixels(m, layer) else { return };
    let opaque = m.objc.host::<LayerData>(layer).is_some_and(|l| l.opaque);
    for p in rgba.as_chunks_mut::<4>().0.iter_mut() {
        let a = p[3] as u32;
        if opaque {
            p[3] = 255;
        } else if a != 0 && a != 255 {
            for c in p.iter_mut().take(3) {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let img = cg::new_image(m, Decoded { width: w, height: h, rgba, has_alpha: !opaque, gray: false });
    cg::draw_image_uikit(m, ctx, b, img, 1.0);
    objc::release(m, img);
}

pub fn cropped_rect(target: Rect, crop: Rect) -> Option<Rect> {
    if crop.w == 0.0 || crop.h == 0.0 {
        return None;
    }
    let w = target.w / crop.w;
    let h = target.h / crop.h;
    Some(Rect::new(target.x - crop.x * w, target.y - crop.y * h, w, h))
}

fn draw_cg_image(m: &mut Machine, ctx: Id, cgi: Id, r: Rect, crop: Rect) {
    if crop == UNIT_RECT {
        cg::draw_image_uikit(m, ctx, r, cgi, 1.0);
        return;
    }
    let Some(full) = cropped_rect(r, crop) else { return };
    cg::push_gstate(m, ctx);
    cg::clip_context_to_rect(m, ctx, r);
    cg::draw_image_uikit(m, ctx, full, cgi, 1.0);
    cg::pop_gstate(m, ctx);
}

fn draw_image(m: &mut Machine, ctx: Id, layer: Id, v: Id, g: &Geom, b: Rect) -> bool {
    let mode = m.objc.host::<ViewData>(v).map(|d| d.content_mode);
    if let Some(ui) = super::imageview::displayed_image(m, v) {
        let Some((cgi, _)) = super::image::cg_and_scale(m, ui) else { return true };
        let (nw, nh) = super::image::point_size_pub(m, ui);
        let mode = mode.unwrap_or(0);
        let r = super::compositor::content_rect(mode, b, nw * g.contents_rect.w, nh * g.contents_rect.h);
        if g.contents_rect == UNIT_RECT && super::image::caps_of(m, ui).is_some() {
            with_current_context(m, ctx, |m| {
                msg(m, ui, "drawInRect:", &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]);
            });
        } else {
            draw_cg_image(m, ctx, cgi, r, g.contents_rect);
        }
        return true;
    }
    let (contents, scale) = m.objc.host::<LayerData>(layer).map(|l| (l.contents, l.contents_scale.max(0.01))).unwrap_or((NIL, 1.0));
    if contents == NIL {
        return false;
    }
    let Some((iw, ih)) = cg::image_of(m, contents).map(|i| (i.width as f32 / scale, i.height as f32 / scale)) else { return true };
    let r = match mode {
        Some(mode) => super::compositor::content_rect(mode, b, iw * g.contents_rect.w, ih * g.contents_rect.h),
        None => super::compositor::gravity_rect(m, layer, contents, b),
    };
    draw_cg_image(m, ctx, contents, r, g.contents_rect);
    true
}

fn with_current_context(m: &mut Machine, ctx: Id, f: impl FnOnce(&mut Machine)) {
    m.fw.uikit.graphics_stack.push(ctx);
    f(m);
    if let Some(pos) = m.fw.uikit.graphics_stack.iter().rposition(|c| *c == ctx) {
        m.fw.uikit.graphics_stack.remove(pos);
    }
}

fn draw_custom(m: &mut Machine, ctx: Id, layer: Id, v: Id, g: &Geom, b: Rect) {
    if v != NIL {
        if !super::compositor::draws(m, v) {
            return;
        }
        cg::push_gstate(m, ctx);
        cg::clip_context_to_rect(m, ctx, b);
        with_current_context(m, ctx, |m| {
            msg(m, v, "drawRect:", &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
        });
        cg::pop_gstate(m, ctx);
        return;
    }
    let own = objc::responds_to(m, layer, "drawInContext:");
    let del = g.delegate != NIL && objc::responds_to(m, g.delegate, "drawLayer:inContext:");
    if !own && !del {
        return;
    }
    cg::push_gstate(m, ctx);
    cg::clip_context_to_rect(m, ctx, b);
    with_current_context(m, ctx, |m| {
        if own {
            msg(m, layer, "drawInContext:", &[ctx]);
        } else {
            msg(m, g.delegate, "drawLayer:inContext:", &[layer, ctx]);
        }
    });
    cg::pop_gstate(m, ctx);
}

fn draw_border(m: &mut Machine, ctx: Id, g: &Geom, b: Rect) {
    if g.border_width <= 0.0 || g.border_color == NIL {
        return;
    }
    let c = super::color::color_of(m, g.border_color);
    if c.a <= 0.0 {
        return;
    }
    let w = g.border_width.min(b.w / 2.0).min(b.h / 2.0);
    let col = [c.r, c.g, c.b, c.a];
    for r in [Rect::new(b.x, b.y, b.w, w), Rect::new(b.x, b.y + b.h - w, b.w, w), Rect::new(b.x, b.y + w, w, b.h - 2.0 * w), Rect::new(b.x + b.w - w, b.y + w, w, b.h - 2.0 * w)] {
        cg::fill_rect_rgba(m, ctx, r, col);
    }
}

pub fn hierarchy_transform(bounds: Rect, target: Rect) -> Option<Affine> {
    if bounds.w <= 0.0 || bounds.h <= 0.0 {
        return None;
    }
    Some(Affine::translate(-bounds.x, -bounds.y).concat(&Affine::scale(target.w / bounds.w, target.h / bounds.h)).concat(&Affine::translate(target.x, target.y)))
}

fn view_layer(m: &mut Machine, v: Id) -> Id {
    match m.objc.host::<ViewData>(v).map(|d| d.layer) {
        Some(l) if l != NIL => l,
        _ => msg(m, v, "layer", &[]),
    }
}

fn draw_view_hierarchy(m: &mut Machine) {
    let (this, _sel, r, after): (Id, Sel, Rect, bool) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL || !cg::is_context(m, ctx) {
        m.ret_bool(false);
        return;
    }
    if after {
        super::view::layout_tree(m, this);
    }
    let Some(t) = hierarchy_transform(bounds_of(m, this), r) else {
        m.ret_bool(false);
        return;
    };
    let layer = view_layer(m, this);
    cg::push_gstate(m, ctx);
    cg::concat_ctm_with(m, ctx, t);
    render_layer_tree(m, ctx, layer, true);
    cg::pop_gstate(m, ctx);
    m.ret_bool(true);
}

fn snapshot_view(m: &mut Machine) {
    let (this, _sel, after): (Id, Sel, bool) = m.args();
    if after {
        super::view::layout_tree(m, this);
    }
    let b = bounds_of(m, this);
    let cls = objc::class_named(m, "UIView");
    let snap = msg(m, cls, "alloc", &[]);
    let snap = msg(m, snap, "initWithFrame:", &[0, 0, b.w.to_bits(), b.h.to_bits()]);
    let scale = super::screen_scale();
    let (w, h) = ((b.w * scale).ceil(), (b.h * scale).ceil());
    if w >= 1.0 && h >= 1.0 && w <= 4096.0 && h <= 4096.0 {
        let ctx = cg::new_bitmap_context(m, w as u32, h as u32);
        cg::set_ctm(m, ctx, Affine { a: scale, b: 0.0, c: 0.0, d: -scale, tx: -scale * b.x, ty: h + scale * b.y });
        let layer = view_layer(m, this);
        render_layer_tree(m, ctx, layer, true);
        let img = cg::image_from_context(m, ctx);
        objc::release(m, ctx);
        if let Some(img) = img {
            let snap_layer = view_layer(m, snap);
            super::view::set_layer_contents(m, snap_layer, img);
            msg(m, snap_layer, "setContentsScale:", &[scale.to_bits()]);
            objc::release(m, img);
        }
    }
    let r = objc::autorelease(m, snap);
    m.ret_u32(r);
}

pub fn render_in_context(m: &mut Machine) {
    let (this, _sel, ctx): (Id, Sel, Id) = m.args();
    render_layer_tree(m, ctx, this, false);
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UIView",
    class_methods: &[],
    instance_methods: &[("drawViewHierarchyInRect:afterScreenUpdates:", draw_view_hierarchy), ("snapshotViewAfterScreenUpdates:", snapshot_view)],
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn color(b: &mut Bench, r: f32, g: f32, bl: f32) -> Id {
        b.class_msg("UIColor", "colorWithRed:green:blue:alpha:", &[r.to_bits(), g.to_bits(), bl.to_bits(), 1f32.to_bits()])
    }

    fn uikit_context(b: &mut Bench, w: u32, h: u32) -> Id {
        let ctx = cg::new_bitmap_context(&mut b.m, w, h);
        cg::set_ctm(&mut b.m, ctx, Affine { a: 1.0, b: 0.0, c: 0.0, d: -1.0, tx: 0.0, ty: h as f32 });
        ctx
    }

    fn pixel(b: &Bench, ctx: Id, x: u32, y: u32) -> [u8; 4] {
        let (px, w, _) = cg::context_premultiplied_rgba(&b.m, ctx).expect("pixels");
        let o = ((y * w + x) * 4) as usize;
        [px[o], px[o + 1], px[o + 2], px[o + 3]]
    }

    fn rect_words(r: Rect) -> [u32; 4] {
        [r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]
    }

    #[test]
    fn view_hierarchy_draws_backgrounds_into_the_target_rect() {
        let mut b = Bench::new();
        let parent = b.class_msg("UIView", "alloc", &[]);
        let parent = b.msg(parent, "initWithFrame:", &rect_words(Rect::new(0.0, 0.0, 20.0, 20.0)));
        let red = color(&mut b, 1.0, 0.0, 0.0);
        b.msg(parent, "setBackgroundColor:", &[red]);
        let child = b.class_msg("UIView", "alloc", &[]);
        let child = b.msg(child, "initWithFrame:", &rect_words(Rect::new(10.0, 0.0, 10.0, 10.0)));
        let blue = color(&mut b, 0.0, 0.0, 1.0);
        b.msg(child, "setBackgroundColor:", &[blue]);
        b.msg(parent, "addSubview:", &[child]);
        let ctx = uikit_context(&mut b, 40, 40);
        b.m.fw.uikit.graphics_stack.push(ctx);
        let mut args = rect_words(Rect::new(0.0, 0.0, 40.0, 40.0)).to_vec();
        args.push(1);
        let ok = b.msg(parent, "drawViewHierarchyInRect:afterScreenUpdates:", &args);
        b.m.fw.uikit.graphics_stack.pop();
        assert_eq!(ok & 0xff, 1);
        assert_eq!(pixel(&b, ctx, 5, 5), [255, 0, 0, 255]);
        assert_eq!(pixel(&b, ctx, 30, 5), [0, 0, 255, 255]);
        assert_eq!(pixel(&b, ctx, 30, 30), [255, 0, 0, 255]);
    }

    #[test]
    fn layers_honour_sublayer_transform_and_contents_rect() {
        let mut b = Bench::new();
        let root = b.class_msg("CALayer", "layer", &[]);
        b.msg(root, "setFrame:", &rect_words(Rect::new(0.0, 0.0, 20.0, 20.0)));
        let mut scale2 = IDENTITY_WORDS;
        scale2[0] = 2f32.to_bits();
        scale2[5] = 2f32.to_bits();
        b.msg(root, "setSublayerTransform:", &scale2);
        let dot = b.class_msg("CALayer", "layer", &[]);
        b.msg(dot, "setFrame:", &rect_words(Rect::new(10.0, 10.0, 5.0, 5.0)));
        let green = color(&mut b, 0.0, 1.0, 0.0);
        b.msg(dot, "setBackgroundColor:", &[green]);
        b.msg(root, "addSublayer:", &[dot]);
        let pic = b.class_msg("CALayer", "layer", &[]);
        b.msg(pic, "setFrame:", &rect_words(Rect::new(0.0, 0.0, 4.0, 4.0)));
        let mut rgba = [255u8, 0, 0, 255].repeat(4);
        rgba.extend([0u8, 0, 255, 255].repeat(4));
        let img = cg::new_image(&mut b.m, Decoded { width: 8, height: 1, rgba, has_alpha: true, gray: false });
        b.msg(pic, "setContents:", &[img]);
        b.msg(pic, "setContentsRect:", &rect_words(Rect::new(0.5, 0.0, 0.5, 1.0)));
        let ctx = uikit_context(&mut b, 20, 20);
        b.msg(root, "renderInContext:", &[ctx]);
        assert_eq!(pixel(&b, ctx, 12, 12), [0, 255, 0, 255]);
        assert_eq!(pixel(&b, ctx, 18, 18), [0, 255, 0, 255]);
        assert_eq!(pixel(&b, ctx, 9, 9), [0, 0, 0, 0]);
        let small = uikit_context(&mut b, 4, 4);
        b.msg(pic, "renderInContext:", &[small]);
        assert_eq!(pixel(&b, small, 0, 0), [0, 0, 255, 255]);
        assert_eq!(pixel(&b, small, 3, 3), [0, 0, 255, 255]);
    }

    const IDENTITY_WORDS: [u32; 16] = [0x3f80_0000, 0, 0, 0, 0, 0x3f80_0000, 0, 0, 0, 0, 0x3f80_0000, 0, 0, 0, 0, 0x3f80_0000];

    #[test]
    fn cropping_scales_the_whole_image_around_the_target() {
        let full = cropped_rect(Rect::new(10.0, 20.0, 50.0, 40.0), Rect::new(0.5, 0.25, 0.5, 0.5)).expect("crop");
        assert_eq!(full, Rect::new(-40.0, 0.0, 100.0, 80.0));
        assert!(cropped_rect(Rect::new(0.0, 0.0, 1.0, 1.0), Rect::new(0.0, 0.0, 0.0, 1.0)).is_none());
    }

    #[test]
    fn hierarchy_maps_bounds_onto_the_target_rect() {
        let t = hierarchy_transform(Rect::new(5.0, 10.0, 100.0, 50.0), Rect::new(0.0, 0.0, 50.0, 100.0)).expect("transform");
        assert_eq!(t.apply(5.0, 10.0), (0.0, 0.0));
        assert_eq!(t.apply(105.0, 60.0), (50.0, 100.0));
        assert!(hierarchy_transform(Rect::new(0.0, 0.0, 0.0, 10.0), Rect::new(0.0, 0.0, 1.0, 1.0)).is_none());
    }
}
