use super::geometry::{Affine, Point, Rect, Size};
use crate::foundation::string::to_rust;
use crate::frameworks::cg;
use crate::objc::{self, alloc_object, autorelease, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::CategoryTemplate;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct UIImageData {
    pub cg: Id,
    pub scale: f32,
}

pub fn decode_image(bytes: &[u8]) -> Result<super::png::Decoded, String> {
    if bytes.starts_with(b"\x89PNG") {
        return super::png::decode(bytes);
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        return decode_jpeg(bytes);
    }
    Err("unrecognised image format".into())
}

fn decode_jpeg(bytes: &[u8]) -> Result<super::png::Decoded, String> {
    let mut dec = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    let pixels = dec.decode().map_err(|e| format!("JPEG: {e}"))?;
    let info = dec.info().ok_or("JPEG without header")?;
    let (w, h) = (info.width as u32, info.height as u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let gray = matches!(info.pixel_format, jpeg_decoder::PixelFormat::L8 | jpeg_decoder::PixelFormat::L16);
    match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => {
            for v in &pixels {
                rgba.extend_from_slice(&[*v, *v, *v, 255]);
            }
        }
        jpeg_decoder::PixelFormat::L16 => {
            for c in pixels.chunks_exact(2) {
                let v = c[0];
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        jpeg_decoder::PixelFormat::RGB24 => {
            for c in pixels.chunks_exact(3) {
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            for c in pixels.chunks_exact(4) {
                let k = c[3] as u32;
                let f = |v: u8| (255 - ((255 - v as u32) * (255 - k) / 255 + k).min(255)) as u8;
                rgba.extend_from_slice(&[f(c[0]), f(c[1]), f(c[2]), 255]);
            }
        }
    }
    Ok(super::png::Decoded { width: w, height: h, rgba, has_alpha: false, gray })
}

#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct ImageCaps {
    left: f32,
    top: f32,
    #[serde(default)]
    insets: Option<(f32, f32, f32, f32, bool)>,
}

pub fn caps_of(m: &Machine, img: Id) -> Option<ImageCaps> {
    super::ext_get::<ImageCaps>(m, img).copied().filter(|c| c.left > 0.0 || c.top > 0.0 || c.insets.is_some_and(|(t, l, b, r, _)| t > 0.0 || l > 0.0 || b > 0.0 || r > 0.0))
}

fn stretch_axis(d: usize, dn: usize, sn: usize, cap: usize) -> usize {
    if sn == 0 {
        return 0;
    }
    if cap == 0 {
        return (d * sn / dn.max(1)).min(sn - 1);
    }
    let cap = cap.min(sn - 1);
    let far = sn - cap - 1;
    if d < cap {
        d
    } else if dn > d && dn - d <= far {
        sn - (dn - d)
    } else {
        cap
    }
}

fn inset_axis(d: usize, dn: usize, sn: usize, near: usize, far: usize, tile: bool) -> usize {
    if sn == 0 {
        return 0;
    }
    let near = near.min(sn);
    let far = far.min(sn - near);
    let mid = sn - near - far;
    if d < near {
        return d;
    }
    if dn > d && dn - d <= far {
        return sn - (dn - d);
    }
    if mid == 0 {
        return near.min(sn - 1);
    }
    let dmid = dn.saturating_sub(near + far).max(1);
    let k = d - near;
    let off = if tile { k % mid } else { (k * mid / dmid).min(mid - 1) };
    near + off
}

pub fn stretched(m: &Machine, img: Id, dw: u32, dh: u32) -> Option<super::png::Decoded> {
    let caps = caps_of(m, img)?;
    let (cgi, scale) = cg_and_scale(m, img)?;
    let i = cg::image_of(m, cgi)?;
    let (sw, sh) = (i.width as usize, i.height as usize);
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || i.rgba.len() < sw * sh * 4 {
        return None;
    }
    let px = |v: f32| (v * scale).round().max(0.0) as usize;
    let (cl, ct) = (px(caps.left), px(caps.top));
    let mut rgba = Vec::with_capacity(dw as usize * dh as usize * 4);
    for y in 0..dh as usize {
        let sy = match caps.insets {
            Some((t, _, b, _, tile)) => inset_axis(y, dh as usize, sh, px(t), px(b), tile),
            None => stretch_axis(y, dh as usize, sh, ct),
        };
        for x in 0..dw as usize {
            let sx = match caps.insets {
                Some((_, l, _, r, tile)) => inset_axis(x, dw as usize, sw, px(l), px(r), tile),
                None => stretch_axis(x, dw as usize, sw, cl),
            };
            let o = (sy * sw + sx) * 4;
            rgba.extend_from_slice(&i.rgba[o..o + 4]);
        }
    }
    Some(super::png::Decoded { width: dw, height: dh, rgba, has_alpha: i.has_alpha, gray: i.gray })
}

fn draw_as_pattern(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL || r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let Some((cgi, scale)) = cg_and_scale(m, this) else {
        return;
    };
    let tiled = {
        let Some(i) = cg::image_of(m, cgi) else {
            return;
        };
        let (sw, sh) = (i.width as usize, i.height as usize);
        if sw == 0 || sh == 0 || i.rgba.len() < sw * sh * 4 {
            return;
        }
        let (dw, dh) = ((r.w * scale).round().max(1.0) as usize, (r.h * scale).round().max(1.0) as usize);
        let mut rgba = Vec::with_capacity(dw * dh * 4);
        for y in 0..dh {
            let row = (y % sh) * sw;
            for x in 0..dw {
                let o = (row + x % sw) * 4;
                rgba.extend_from_slice(&i.rgba[o..o + 4]);
            }
        }
        super::png::Decoded { width: dw as u32, height: dh as u32, rgba, has_alpha: i.has_alpha, gray: i.gray }
    };
    let tmp = cg::new_image(m, tiled);
    cg::draw_image_uikit(m, ctx, r, tmp, 1.0);
    objc::release(m, tmp);
}

fn stretchable(m: &mut Machine) {
    let (this, _sel, left, top): (Id, Sel, i32, i32) = m.args();
    let Some((cgi, scale)) = cg_and_scale(m, this) else {
        m.ret_u32(NIL);
        return;
    };
    let cgi = objc::retain(m, cgi);
    let cls = objc::isa(m, this);
    let o = make_uiimage(m, cls, cgi, scale);
    *super::ext::<ImageCaps>(m, o) = ImageCaps { left: left.max(0) as f32, top: top.max(0) as f32, insets: None };
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn resizable_with(m: &mut Machine, this: Id, t: f32, l: f32, b: f32, r: f32, tile: bool) {
    let Some((cgi, scale)) = cg_and_scale(m, this) else {
        m.ret_u32(NIL);
        return;
    };
    let cgi = objc::retain(m, cgi);
    let cls = objc::isa(m, this);
    let o = make_uiimage(m, cls, cgi, scale);
    *super::ext::<ImageCaps>(m, o) = ImageCaps { left: 0.0, top: 0.0, insets: Some((t.max(0.0), l.max(0.0), b.max(0.0), r.max(0.0), tile)) };
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn resizable(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    resizable_with(m, this, t, l, b, r, true);
}

fn resizable_mode(m: &mut Machine) {
    let (this, _sel, t, l, b, r, mode): (Id, Sel, f32, f32, f32, f32, i32) = m.args();
    resizable_with(m, this, t, l, b, r, mode == 0);
}

fn cap_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (t, l, b, r) = super::ext_get::<ImageCaps>(m, this).and_then(|c| c.insets).map(|(t, l, b, r, _)| (t, l, b, r)).unwrap_or((0.0, 0.0, 0.0, 0.0));
    for (k, v) in [t, l, b, r].into_iter().enumerate() {
        m.mem_mut().write_f32(dest + k as u32 * 4, v);
    }
}

fn resizing_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match super::ext_get::<ImageCaps>(m, this).and_then(|c| c.insets) {
        Some((_, _, _, _, false)) => 1,
        _ => 0,
    };
    m.ret_i32(r);
}

fn left_cap_width(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<ImageCaps>(m, this).map(|c| c.left as i32).unwrap_or(0);
    m.ret_i32(r);
}

fn top_cap_height(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<ImageCaps>(m, this).map(|c| c.top as i32).unwrap_or(0);
    m.ret_i32(r);
}

fn make_uiimage(m: &mut Machine, cls: Class, cg_img: Id, scale: f32) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, UIImageData { cg: cg_img, scale });
    o
}

pub fn image_from_bytes(m: &mut Machine, cls: Class, bytes: &[u8], scale: f32) -> Option<Id> {
    match decode_image(bytes) {
        Ok(d) => {
            let cg_img = cg::new_image(m, d);
            Some(make_uiimage(m, cls, cg_img, scale))
        }
        Err(_) => None,
    }
}

fn scale_for_path(path: &str) -> f32 {
    let stem = crate::foundation::string::deleting_extension(path);
    if stem.ends_with("@2x") {
        2.0
    } else {
        1.0
    }
}

fn load_path(m: &mut Machine, cls: Class, path: &str) -> Option<Id> {
    let hp = m.fs.resolve(path)?;
    let bytes = std::fs::read(&hp.host).ok()?;
    image_from_bytes(m, cls, &bytes, scale_for_path(path))
}

fn image_named(m: &mut Machine) {
    let (cls, _sel, name): (Class, Sel, Id) = m.args();
    let n = to_rust(m, name);
    if let Some(o) = m.fw.uikit.image_cache.get(&n) {
        let o = *o;
        m.ret_u32(o);
        return;
    }
    let ext = crate::foundation::string::path_extension(&n);
    let stem = crate::foundation::string::deleting_extension(&n);
    let exts: Vec<String> = if ext.is_empty() { vec!["png".into()] } else { vec![ext.clone()] };
    let mut found = None;
    for e in &exts {
        for candidate in [format!("{stem}@2x"), stem.clone()] {
            if let Some(p) = crate::foundation::bundle::find_resource(m, &candidate, e, "") {
                found = Some(p);
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    let r = match found.and_then(|p| load_path(m, cls, &p)) {
        Some(o) => {
            m.objc.refcounts.remove(&o);
            m.fw.uikit.image_cache.insert(n, o);
            o
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn image_with_contents_of_file(m: &mut Machine) {
    let (cls, _sel, path): (Class, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let r = match load_path(m, cls, &p) {
        Some(o) => autorelease(m, o),
        None => NIL,
    };
    m.ret_u32(r);
}

fn init_with_contents_of_file(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let loaded = m
        .fs
        .resolve(&p)
        .and_then(|h| std::fs::read(h.host).ok())
        .and_then(|b| decode_image(&b).ok());
    match loaded {
        Some(d) => {
            let cg_img = cg::new_image(m, d);
            m.objc.set_host(this, UIImageData { cg: cg_img, scale: scale_for_path(&p) });
            m.ret_u32(this);
        }
        None => {
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn image_with_data(m: &mut Machine) {
    let (cls, _sel, data): (Class, Sel, Id) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, data);
    let r = match image_from_bytes(m, cls, &bytes, 1.0) {
        Some(o) => autorelease(m, o),
        None => NIL,
    };
    m.ret_u32(r);
}

fn init_with_data(m: &mut Machine) {
    let (this, _sel, data): (Id, Sel, Id) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, data);
    match decode_image(&bytes) {
        Ok(d) => {
            let cg_img = cg::new_image(m, d);
            m.objc.set_host(this, UIImageData { cg: cg_img, scale: 1.0 });
            m.ret_u32(this);
        }
        Err(_) => {
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Animated {
    images: Id,
    duration: f64,
}

pub fn animation_of(m: &mut Machine, img: Id) -> Option<(Vec<Id>, f64)> {
    let (images, duration) = super::ext_get::<Animated>(m, img).map(|a| (a.images, a.duration))?;
    let frames = crate::foundation::array::items_of(m, images);
    (!frames.is_empty()).then_some((frames, duration))
}

fn animated_with_images(m: &mut Machine) {
    let (cls, _sel, images, duration): (Class, Sel, Id, f64) = m.args();
    let frames = if images == NIL { Vec::new() } else { crate::foundation::array::items_of(m, images) };
    let Some(first) = frames.first().copied() else {
        m.ret_u32(NIL);
        return;
    };
    let (cgi, scale) = cg_and_scale(m, first).unwrap_or((NIL, 1.0));
    let cgi = objc::retain(m, cgi);
    let o = make_uiimage(m, cls, cgi, scale);
    let copy = crate::objc::msg(m, images, "copy", &[]);
    *super::ext::<Animated>(m, o) = Animated { images: copy, duration };
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn animated_images(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Animated>(m, this).map(|a| a.images).unwrap_or(NIL);
    m.ret_u32(r);
}

fn animated_duration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Animated>(m, this).map(|a| a.duration).unwrap_or(0.0);
    m.ret_f64(r);
}

fn image_with_cgimage(m: &mut Machine) {
    let (cls, _sel, cgi): (Class, Sel, Id) = m.args();
    let cgi = objc::retain(m, cgi);
    let o = make_uiimage(m, cls, cgi, 1.0);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CiSource(Id);

fn ci_backed(m: &mut Machine, this: Id, ci: Id, scale: f32, orientation: u32) -> Id {
    let rendered = if ci == NIL { NIL } else { crate::frameworks::coreimage::rendered_cgimage(m, ci) };
    let shown = if rendered != NIL && orientation != 0 {
        let o = oriented_cg(m, rendered, orientation);
        objc::release(m, rendered);
        o
    } else {
        rendered
    };
    m.objc.set_host(this, UIImageData { cg: shown, scale: if scale > 0.0 { scale } else { 1.0 } });
    let ci = objc::retain(m, ci);
    super::ext::<CiSource>(m, this).0 = ci;
    this
}

fn image_with_ci(m: &mut Machine) {
    let (cls, _sel, ci): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let o = ci_backed(m, o, ci, 1.0, 0);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn image_with_ci_scale(m: &mut Machine) {
    let (cls, _sel, ci, scale, orientation): (Class, Sel, Id, f32, u32) = m.args();
    let o = alloc_object(m, cls);
    let o = ci_backed(m, o, ci, scale, orientation);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_ci(m: &mut Machine) {
    let (this, _sel, ci): (Id, Sel, Id) = m.args();
    let r = ci_backed(m, this, ci, 1.0, 0);
    m.ret_u32(r);
}

fn init_with_ci_scale(m: &mut Machine) {
    let (this, _sel, ci, scale, orientation): (Id, Sel, Id, f32, u32) = m.args();
    let r = ci_backed(m, this, ci, scale, orientation);
    m.ret_u32(r);
}

fn ci_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<CiSource>(m, this).map(|c| c.0).unwrap_or(NIL);
    m.ret_u32(r);
}

fn cg_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if super::ext_get::<CiSource>(m, this).is_some() {
        m.ret_u32(NIL);
        return;
    }
    let r = match super::image::orientation_of(m, this) {
        Some((original, _)) => original,
        None => m.objc.host::<UIImageData>(this).map(|d| d.cg).unwrap_or(NIL),
    };
    m.ret_u32(r);
}

fn size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (cgi, scale) = m.objc.host::<UIImageData>(this).map(|d| (d.cg, d.scale)).unwrap_or((NIL, 1.0));
    let (w, h) = cg::image_of(m, cgi).map(|i| (i.width, i.height)).unwrap_or((0, 0));
    m.ret_struct(dest, Size { w: w as f32 / scale, h: h as f32 / scale });
}

fn scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<UIImageData>(this).map(|d| d.scale).unwrap_or(1.0);
    m.ret_f32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host::<UIImageData>(this).map(|d| d.cg) {
        objc::release(m, c);
    }
    super::image::forget_orientation(m, this);
    forget_rendering(m, this);
    super::ext_take::<ImageCaps>(m, this);
    if let Some(c) = super::ext_take::<CiSource>(m, this) {
        objc::release(m, c.0);
    }
    if let Some(a) = super::ext_take::<Animated>(m, this) {
        objc::release(m, a.images);
    }
    free_object(m, this);
}

pub fn cg_and_scale(m: &Machine, img: Id) -> Option<(Id, f32)> {
    m.objc.host::<UIImageData>(img).map(|d| (d.cg, d.scale.max(0.01)))
}

pub fn point_size_pub(m: &Machine, img: Id) -> (f32, f32) {
    let s = point_size(m, img);
    (s.w, s.h)
}

fn point_size(m: &Machine, img: Id) -> Size {
    let Some((cgi, scale)) = cg_and_scale(m, img) else {
        return Size::default();
    };
    cg::image_of(m, cgi).map(|i| Size { w: i.width as f32 / scale, h: i.height as f32 / scale }).unwrap_or_default()
}

fn draw_into_current(m: &mut Machine, img: Id, r: Rect, mode: i32, alpha: f32) {
    if mode != 0 {
        m.crash(&format!("UIImage drawing with blend mode {mode} is not supported"));
    }
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    let Some((cgi, _)) = cg_and_scale(m, img) else {
        return;
    };
    if ctx == NIL {
        return;
    }
    if caps_of(m, img).is_some() {
        let scale = cg_and_scale(m, img).map(|x| x.1).unwrap_or(1.0);
        let (dw, dh) = ((r.w * scale).round().max(0.0) as u32, (r.h * scale).round().max(0.0) as u32);
        if let Some(d) = stretched(m, img, dw, dh) {
            let tmp = cg::new_image(m, d);
            cg::draw_image_uikit(m, ctx, r, tmp, alpha);
            objc::release(m, tmp);
        }
        return;
    }
    cg::draw_image_uikit(m, ctx, r, cgi, alpha);
}

fn draw_in_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    draw_into_current(m, this, r, 0, 1.0);
}

fn draw_in_rect_blend(m: &mut Machine) {
    let (this, _sel, r, mode, alpha): (Id, Sel, Rect, i32, f32) = m.args();
    draw_into_current(m, this, r, mode, alpha);
}

fn draw_at_point(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let s = point_size(m, this);
    draw_into_current(m, this, Rect::new(p.x, p.y, s.w, s.h), 0, 1.0);
}

fn draw_at_point_blend(m: &mut Machine) {
    let (this, _sel, p, mode, alpha): (Id, Sel, Point, i32, f32) = m.args();
    let s = point_size(m, this);
    draw_into_current(m, this, Rect::new(p.x, p.y, s.w, s.h), mode, alpha);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ImageContext {
    pub ctx: Id,
    pub scale: f32,
}

fn begin_image_context(m: &mut Machine, size: Size, scale: f32) {
    let scale = if scale <= 0.0 { super::screen_scale() } else { scale };
    let w = (size.w * scale).ceil().max(1.0);
    let h = (size.h * scale).ceil().max(1.0);
    let ctx = cg::new_bitmap_context(m, w as u32, h as u32);
    cg::set_ctm(m, ctx, Affine { a: scale, b: 0.0, c: 0.0, d: -scale, tx: 0.0, ty: h });
    m.fw.uikit.graphics_stack.push(ctx);
    m.fw.uikit.image_contexts.push(ImageContext { ctx, scale });
}

fn ui_begin_image_context(m: &mut Machine) {
    let (size,): (Size,) = m.args();
    begin_image_context(m, size, 1.0);
}

fn ui_begin_image_context_options(m: &mut Machine) {
    let (size, _opaque, scale): (Size, bool, f32) = m.args();
    begin_image_context(m, size, scale);
}

fn ui_image_from_context(m: &mut Machine) {
    let Some((ctx, scale)) = m.fw.uikit.image_contexts.last().map(|c| (c.ctx, c.scale)) else {
        m.ret_u32(NIL);
        return;
    };
    let r = match cg::image_from_context(m, ctx) {
        Some(cgi) => {
            let cls = objc::class_named(m, "UIImage");
            let o = make_uiimage(m, cls, cgi, scale);
            autorelease(m, o)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn ui_end_image_context(m: &mut Machine) {
    if let Some(c) = m.fw.uikit.image_contexts.pop() {
        if let Some(pos) = m.fw.uikit.graphics_stack.iter().rposition(|x| *x == c.ctx) {
            m.fw.uikit.graphics_stack.remove(pos);
        }
        objc::release(m, c.ctx);
    }
}

pub const FUNCTIONS: &[(&str, crate::HostFn)] = &[
    ("_UIGraphicsBeginImageContext", ui_begin_image_context),
    ("_UIGraphicsBeginImageContextWithOptions", ui_begin_image_context_options),
    ("_UIGraphicsGetImageFromCurrentImageContext", ui_image_from_context),
    ("_UIGraphicsEndImageContext", ui_end_image_context),
    ("_CGColorCreateWithPattern", color_create_with_pattern),
];

pub fn write_to_saved_photos_album(m: &mut Machine) {
    let (img, target, sel, context): (Id, Id, Sel, GuestPtr) = m.args();
    let cgi = m.objc.host::<UIImageData>(img).map(|d| d.cg).unwrap_or(NIL);
    let Some((w, h, rgba)) = cg::image_of(m, cgi).map(|i| (i.width, i.height, i.rgba.clone())) else {
        m.crash("UIImageWriteToSavedPhotosAlbum called with an image that has no pixels");
    };
    let dir = m.bundle.sandbox.join("Media").join("DCIM").join("100APPLE");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        m.crash(&format!("UIImageWriteToSavedPhotosAlbum: cannot create {}: {e}", dir.display()));
    }
    let mut n = 1;
    while dir.join(format!("IMG_{n:04}.PNG")).exists() {
        n += 1;
    }
    let path = dir.join(format!("IMG_{n:04}.PNG"));
    if let Err(e) = std::fs::write(&path, super::png::encode(w, h, &rgba)) {
        m.crash(&format!("UIImageWriteToSavedPhotosAlbum: cannot write {}: {e}", path.display()));
    }
    if target != NIL && sel != 0 {
        let name = m.objc.sel_name(sel).unwrap_or("").to_string();
        crate::foundation::runloop::send_later(m, target, &name, &[img, NIL, context], &[img]);
    }
}

const SAVED_VIDEO_EXTENSIONS: &[&str] = &["mov", "mp4", "m4v", "3gp"];

fn saved_video_host_path(m: &mut Machine, path: Id) -> Option<std::path::PathBuf> {
    if path == NIL {
        return None;
    }
    let p = to_rust(m, path);
    let ext = p.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    if !SAVED_VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    let norm = m.fs.normalize(&p);
    m.fs.resolve(&norm).map(|r| r.host).filter(|h| h.is_file())
}

pub fn video_compatible_with_saved_photos_album(m: &mut Machine) {
    let (path,): (Id,) = m.args();
    let ok = saved_video_host_path(m, path).is_some();
    m.ret_bool(ok);
}

pub fn save_video_to_saved_photos_album(m: &mut Machine) {
    let (path, target, sel, context): (Id, Id, Sel, GuestPtr) = m.args();
    let err = match saved_video_host_path(m, path) {
        Some(src) => {
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("MOV").to_ascii_uppercase();
            let dir = m.bundle.sandbox.join("Media").join("DCIM").join("100APPLE");
            if let Err(e) = std::fs::create_dir_all(&dir) {
                m.crash(&format!("UISaveVideoAtPathToSavedPhotosAlbum: cannot create {}: {e}", dir.display()));
            }
            let mut n = 1;
            while dir.join(format!("IMG_{n:04}.{ext}")).exists() {
                n += 1;
            }
            let dst = dir.join(format!("IMG_{n:04}.{ext}"));
            if let Err(e) = std::fs::copy(&src, &dst) {
                m.crash(&format!("UISaveVideoAtPathToSavedPhotosAlbum: cannot copy {} to {}: {e}", src.display(), dst.display()));
            }
            NIL
        }
        None => crate::foundation::error::new_error(m, "ALAssetsLibraryErrorDomain", -3302, "The video is not compatible with the saved photos album."),
    };
    if target != NIL && sel != 0 {
        let name = m.objc.sel_name(sel).unwrap_or("").to_string();
        let keep: Vec<Id> = [path, err].into_iter().filter(|o| *o != NIL).collect();
        crate::foundation::runloop::send_later(m, target, &name, &[path, err, context], &keep);
    }
}

pub fn png_representation(m: &mut Machine) {
    let (img,): (Id,) = m.args();
    let cgi = m.objc.host::<UIImageData>(img).map(|d| d.cg).unwrap_or(NIL);
    let r = match cg::image_of(m, cgi).map(|i| (i.width, i.height, i.rgba.clone())) {
        Some((w, h, rgba)) => {
            let bytes = super::png::encode(w, h, &rgba);
            crate::foundation::data::new_data_autoreleased(m, &bytes)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

pub fn jpeg_representation(m: &mut Machine) {
    let (img, quality): (Id, f32) = m.args();
    let cgi = m.objc.host::<UIImageData>(img).map(|d| d.cg).unwrap_or(NIL);
    let r = match cg::image_of(m, cgi).map(|i| (i.width, i.height, i.rgba.clone())) {
        Some((w, h, rgba)) if w > 0 && h > 0 && w <= 65535 && h <= 65535 => {
            let q = (quality.clamp(0.0, 1.0) * 100.0).round().max(1.0) as u8;
            let mut out = Vec::new();
            let enc = jpeg_encoder::Encoder::new(&mut out, q);
            match enc.encode(&rgba, w as u16, h as u16, jpeg_encoder::ColorType::Rgba) {
                Ok(()) => crate::foundation::data::new_data_autoreleased(m, &out),
                Err(e) => m.crash(&format!("UIImageJPEGRepresentation: {e}")),
            }
        }
        _ => NIL,
    };
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UIImage",
    superclass: Some("NSObject"),
    class_methods: &[
        ("imageNamed:", image_named),
        ("imageWithContentsOfFile:", image_with_contents_of_file),
        ("imageWithData:", image_with_data),
        ("imageWithCGImage:", image_with_cgimage),
        ("animatedImageWithImages:duration:", animated_with_images),
    ],
    instance_methods: &[
        ("initWithContentsOfFile:", init_with_contents_of_file),
        ("initWithData:", init_with_data),
        ("CGImage", cg_image),
        ("images", animated_images),
        ("duration", animated_duration),
        ("size", size),
        ("scale", scale),
        ("drawInRect:", draw_in_rect),
        ("stretchableImageWithLeftCapWidth:topCapHeight:", stretchable),
        ("resizableImageWithCapInsets:", resizable),
        ("resizableImageWithCapInsets:resizingMode:", resizable_mode),
        ("capInsets", cap_insets),
        ("resizingMode", resizing_mode),
        ("drawAsPatternInRect:", draw_as_pattern),
        ("leftCapWidth", left_cap_width),
        ("topCapHeight", top_cap_height),
        ("drawInRect:blendMode:alpha:", draw_in_rect_blend),
        ("drawAtPoint:", draw_at_point),
        ("drawAtPoint:blendMode:alpha:", draw_at_point_blend),
        ("dealloc", dealloc),
    ],
}];

fn color_create_with_pattern(m: &mut Machine) {
    let (_space, pattern, _components): (Id, Id, GuestPtr) = m.args();
    let Some((info, bounds, matrix, step, colored, draw)) = m.objc.host::<cg::PatternData>(pattern).map(|p| (p.info, p.bounds, p.matrix, p.step, p.colored, p.draw)) else {
        m.crash(&format!("CGColorCreateWithPattern with {pattern:#x}, which is not a CGPattern"));
    };
    if !colored {
        m.crash("CGColorCreateWithPattern with an uncolored (stencil) pattern is not implemented");
    }
    let scale = super::screen_scale();
    let cw = (step.0 * (matrix.a * matrix.a + matrix.b * matrix.b).sqrt()).abs();
    let ch = (step.1 * (matrix.c * matrix.c + matrix.d * matrix.d).sqrt()).abs();
    let w = (cw * scale).round().max(1.0) as u32;
    let h = (ch * scale).round().max(1.0) as u32;
    let ctx = cg::new_bitmap_context(m, w, h);
    cg::set_ctm(m, ctx, Affine { a: scale * matrix.a, b: scale * matrix.b, c: scale * matrix.c, d: scale * matrix.d, tx: 0.0, ty: 0.0 });
    cg::clip_context_to_rect(m, ctx, bounds);
    if draw != 0 {
        m.call_guest(draw, &[info, ctx]);
    }
    let cgi = cg::image_from_context(m, ctx);
    objc::release(m, ctx);
    let Some(cgi) = cgi else {
        m.crash("CGColorCreateWithPattern could not render the pattern cell");
    };
    let img_cls = objc::class_named(m, "UIImage");
    let img = make_uiimage(m, img_cls, cgi, scale);
    let color_cls = objc::class_named(m, "UIColor");
    let o = alloc_object(m, color_cls);
    m.objc.set_host(o, super::color::PatternColor { image: img });
    m.ret_u32(o);
}


#[cfg(test)]
mod inset_tests {
    #[test]
    fn cap_insets_keep_the_edges_and_tile_or_stretch_the_middle() {
        let tiled: Vec<usize> = (0..10).map(|d| super::inset_axis(d, 10, 5, 1, 1, true)).collect();
        assert_eq!(tiled, vec![0, 1, 2, 3, 1, 2, 3, 1, 2, 4]);
        let stretched: Vec<usize> = (0..10).map(|d| super::inset_axis(d, 10, 5, 1, 1, false)).collect();
        assert_eq!(stretched, vec![0, 1, 1, 1, 2, 2, 2, 3, 3, 4]);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Oriented {
    pub original: Id,
    pub orientation: u32,
}

fn oriented_cg(m: &mut Machine, cg: Id, orientation: u32) -> Id {
    if orientation > 7 {
        m.crash(&format!("UIImage with invalid UIImageOrientation {orientation}"));
    }
    if orientation == 0 {
        return objc::retain(m, cg);
    }
    let Some(src) = crate::frameworks::cg::image_of(m, cg) else {
        m.crash("UIImage orientation applied to an invalid CGImage");
    };
    let (w, h) = (src.width as usize, src.height as usize);
    let (has_alpha, gray) = (src.has_alpha, src.gray);
    let rgba = src.rgba.clone();
    let base = orientation & 3;
    let mirrored = orientation >= 4;
    let (ow, oh) = if base >= 2 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; ow * oh * 4];
    for dy in 0..oh {
        for dx in 0..ow {
            let ex = if mirrored { ow - 1 - dx } else { dx };
            let (sx, sy) = match base {
                0 => (ex, dy),
                1 => (w - 1 - ex, h - 1 - dy),
                2 => (w - 1 - dy, ex),
                _ => (dy, h - 1 - ex),
            };
            let s = (sy * w + sx) * 4;
            let d = (dy * ow + dx) * 4;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    crate::frameworks::cg::new_image(m, super::png::Decoded { width: ow as u32, height: oh as u32, rgba: out, has_alpha, gray })
}

fn attach_orientation(m: &mut Machine, img: Id, original: Id, orientation: u32) {
    if orientation != 0 {
        let original = objc::retain(m, original);
        *super::ext::<Option<Oriented>>(m, img) = Some(Oriented { original, orientation });
    }
}

pub fn orientation_of(m: &Machine, img: Id) -> Option<(Id, u32)> {
    super::ext_get::<Option<Oriented>>(m, img).and_then(|o| o.as_ref().map(|o| (o.original, o.orientation)))
}

pub fn forget_orientation(m: &mut Machine, img: Id) {
    if let Some(Some(o)) = super::ext_take::<Option<Oriented>>(m, img) {
        objc::release(m, o.original);
    }
}

fn image_with_cg_scale(m: &mut Machine) {
    let (cls, _sel, cg, scale, orientation): (Class, Sel, Id, f32, u32) = m.args();
    if cg == NIL {
        m.ret_u32(NIL);
        return;
    }
    let shown = oriented_cg(m, cg, orientation);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, UIImageData { cg: shown, scale: if scale > 0.0 { scale } else { 1.0 } });
    attach_orientation(m, o, cg, orientation);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_cg(m: &mut Machine) {
    let (this, _sel, cg): (Id, Sel, Id) = m.args();
    if cg == NIL {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    }
    let cg = objc::retain(m, cg);
    m.objc.set_host(this, UIImageData { cg, scale: 1.0 });
    m.ret_u32(this);
}

fn init_with_cg_scale(m: &mut Machine) {
    let (this, _sel, cg, scale, orientation): (Id, Sel, Id, f32, u32) = m.args();
    if cg == NIL {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    }
    let shown = oriented_cg(m, cg, orientation);
    m.objc.set_host(this, UIImageData { cg: shown, scale: if scale > 0.0 { scale } else { 1.0 } });
    attach_orientation(m, this, cg, orientation);
    m.ret_u32(this);
}

pub const RENDERING_ALWAYS_TEMPLATE: i32 = 2;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Rendering {
    mode: i32,
    tinted: Option<([u8; 4], Id)>,
}

pub fn rendering_mode_of(m: &Machine, img: Id) -> i32 {
    super::ext_get::<Rendering>(m, img).map(|r| r.mode).unwrap_or(0)
}

pub fn tint_pixels(rgba: &mut [u8], has_alpha: bool, color: [u8; 4]) {
    for p in rgba.chunks_exact_mut(4) {
        let a = if has_alpha { p[3] as u32 } else { 255 };
        p[0] = color[0];
        p[1] = color[1];
        p[2] = color[2];
        p[3] = ((a * color[3] as u32 + 127) / 255) as u8;
    }
}

pub fn color_bytes(c: super::color::ColorData) -> [u8; 4] {
    let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    [q(c.r), q(c.g), q(c.b), q(c.a)]
}

pub fn template_cg(m: &mut Machine, img: Id, color: super::color::ColorData) -> Option<Id> {
    let key = color_bytes(color);
    if let Some((k, cg)) = super::ext_get::<Rendering>(m, img).and_then(|r| r.tinted) {
        if k == key {
            return Some(cg);
        }
    }
    let (cgi, _) = cg_and_scale(m, img)?;
    let src = cg::image_of(m, cgi)?;
    let mut rgba = src.rgba.clone();
    let (width, height, has_alpha) = (src.width, src.height, src.has_alpha);
    tint_pixels(&mut rgba, has_alpha, key);
    let tinted = cg::new_image(m, super::png::Decoded { width, height, rgba, has_alpha: true, gray: false });
    let old = super::ext::<Rendering>(m, img).tinted.replace((key, tinted));
    if let Some((_, o)) = old {
        objc::release(m, o);
    }
    Some(tinted)
}

fn forget_rendering(m: &mut Machine, img: Id) {
    if let Some(Rendering { tinted: Some((_, cg)), .. }) = super::ext_take::<Rendering>(m, img) {
        objc::release(m, cg);
    }
}

fn image_with_rendering_mode(m: &mut Machine) {
    let (this, _sel, mode): (Id, Sel, i32) = m.args();
    let Some((cgi, scale)) = m.objc.host::<UIImageData>(this).map(|d| (d.cg, d.scale)) else {
        m.ret_u32(NIL);
        return;
    };
    let cgi = objc::retain(m, cgi);
    let cls = objc::isa(m, this);
    let o = make_uiimage(m, cls, cgi, scale);
    if let Some(c) = super::ext_get::<ImageCaps>(m, this).copied() {
        *super::ext::<ImageCaps>(m, o) = c;
    }
    if let Some((original, orientation)) = orientation_of(m, this) {
        attach_orientation(m, o, original, orientation);
    }
    super::ext::<Rendering>(m, o).mode = mode.clamp(0, RENDERING_ALWAYS_TEMPLATE);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn rendering_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = rendering_mode_of(m, this);
    m.ret_i32(r);
}

fn image_orientation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = orientation_of(m, this).map(|o| o.1).unwrap_or(0);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIImage",
        class_methods: &[("imageWithCGImage:scale:orientation:", image_with_cg_scale)],
        instance_methods: &[("initWithCGImage:", init_with_cg), ("initWithCGImage:scale:orientation:", init_with_cg_scale), ("imageOrientation", image_orientation)],
    },
    CategoryTemplate { class: "UIImage", class_methods: &[("imageWithData:scale:", image_with_data_scale)], instance_methods: &[("initWithData:scale:", image_init_with_data_scale)] },
    CategoryTemplate { class: "UIImage", class_methods: &[], instance_methods: &[("imageWithRenderingMode:", image_with_rendering_mode), ("renderingMode", rendering_mode)] },
    CategoryTemplate {
        class: "UIImage",
        class_methods: &[("imageWithCIImage:", image_with_ci), ("imageWithCIImage:scale:orientation:", image_with_ci_scale)],
        instance_methods: &[("initWithCIImage:", init_with_ci), ("initWithCIImage:scale:orientation:", init_with_ci_scale), ("CIImage", ci_image)],
    },
];

fn image_with_data_scale(m: &mut Machine) {
    let (cls, _sel, data, scale): (Class, Sel, Id, f32) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, data);
    let r = match super::image::image_from_bytes(m, cls, &bytes, if scale > 0.0 { scale } else { 1.0 }) {
        Some(o) => autorelease(m, o),
        None => NIL,
    };
    m.ret_u32(r);
}

fn image_init_with_data_scale(m: &mut Machine) {
    let (this, _sel, data, scale): (Id, Sel, Id, f32) = m.args();
    let cls = objc::isa(m, this);
    let bytes = crate::foundation::data::bytes_of(m, data);
    free_object(m, this);
    let r = super::image::image_from_bytes(m, cls, &bytes, if scale > 0.0 { scale } else { 1.0 }).unwrap_or(NIL);
    m.ret_u32(r);
}
