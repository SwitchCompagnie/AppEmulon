use super::geometry::{Rect, Size};
use crate::objc::{self, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct ImageViewData {
    pub image: Id,
    pub highlighted_image: Id,
    pub animation_images: Id,
    pub duration: f64,
    pub repeat: i32,
    pub animating_since: Option<f64>,
    pub highlighted: bool,
}

fn data(m: &mut Machine, v: Id) -> &mut ImageViewData {
    m.fw.uikit.imageview_data.entry(v).or_default()
}

fn call_view_impl(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn image_size(m: &mut Machine, img: Id) -> Size {
    if img == NIL {
        return Size::default();
    }
    match super::image::cg_and_scale(m, img) {
        Some((cg, scale)) => crate::frameworks::cg::image_of(m, cg)
            .map(|i| Size { w: i.width as f32 / scale, h: i.height as f32 / scale })
            .unwrap_or_default(),
        None => Size::default(),
    }
}

fn set_object(m: &mut Machine, v: Id, img: Id, highlighted: bool) {
    let img = objc::retain(m, img);
    let d = data(m, v);
    let old = if highlighted { std::mem::replace(&mut d.highlighted_image, img) } else { std::mem::replace(&mut d.image, img) };
    objc::release(m, old);
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = call_view_impl(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    if r != NIL {
        data(m, r);
        if let Some(d) = m.objc.host_mut::<super::view::ViewData>(r) {
            d.interaction = false;
        }
    }
    m.ret_u32(r);
}

fn init_with_image(m: &mut Machine) {
    let (this, _sel, img): (Id, Sel, Id) = m.args();
    let s = image_size(m, img);
    let r = objc::msg(m, this, "initWithFrame:", &[0, 0, s.w.to_bits(), s.h.to_bits()]);
    if r != NIL {
        set_object(m, r, img, false);
    }
    m.ret_u32(r);
}

fn init_with_image_highlighted(m: &mut Machine) {
    let (this, _sel, img, hi): (Id, Sel, Id, Id) = m.args();
    let s = image_size(m, img);
    let r = objc::msg(m, this, "initWithFrame:", &[0, 0, s.w.to_bits(), s.h.to_bits()]);
    if r != NIL {
        set_object(m, r, img, false);
        set_object(m, r, hi, true);
    }
    m.ret_u32(r);
}

fn image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).image;
    m.ret_u32(r);
}

fn set_image(m: &mut Machine) {
    let (this, _sel, img): (Id, Sel, Id) = m.args();
    set_object(m, this, img, false);
}

fn highlighted_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).highlighted_image;
    m.ret_u32(r);
}

fn set_highlighted_image(m: &mut Machine) {
    let (this, _sel, img): (Id, Sel, Id) = m.args();
    set_object(m, this, img, true);
}

fn is_highlighted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).highlighted;
    m.ret_bool(r);
}

fn set_highlighted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).highlighted = v;
}

fn animation_images(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).animation_images;
    m.ret_u32(r);
}

fn set_animation_images(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let arr = objc::msg(m, arr, "copy", &[]);
    let old = std::mem::replace(&mut data(m, this).animation_images, arr);
    objc::release(m, old);
}

fn animation_duration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).duration;
    m.ret_f64(r);
}

fn set_animation_duration(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    data(m, this).duration = v;
}

fn repeat_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).repeat;
    m.ret_i32(r);
}

fn set_repeat_count(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    data(m, this).repeat = v;
}

fn start_animating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let now = m.now_seconds();
    let d = data(m, this);
    if d.animating_since.is_none() {
        d.animating_since = Some(now);
    }
}

fn stop_animating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this).animating_since = None;
}

fn frames(m: &mut Machine, v: Id) -> Vec<Id> {
    let arr = data(m, v).animation_images;
    if arr == NIL {
        Vec::new()
    } else {
        crate::foundation::array::items_of(m, arr)
    }
}

fn animation_frame(m: &mut Machine, v: Id) -> Option<Id> {
    let since = data(m, v).animating_since?;
    let imgs = frames(m, v);
    if imgs.is_empty() {
        return None;
    }
    let d = data(m, v);
    let n = imgs.len() as f64;
    let dur = if d.duration > 0.0 { d.duration } else { n / 30.0 };
    let t = m.now_seconds() - since;
    let d = data(m, v);
    if d.repeat > 0 && t >= dur * d.repeat as f64 {
        d.animating_since = None;
        return None;
    }
    let idx = ((t / dur * n).floor() as usize) % imgs.len();
    Some(imgs[idx])
}

fn is_animating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = animation_frame(m, this).is_some();
    m.ret_bool(r);
}

pub fn displayed_image(m: &mut Machine, v: Id) -> Option<Id> {
    if !m.fw.uikit.imageview_data.contains_key(&v) {
        return None;
    }
    if let Some(f) = animation_frame(m, v) {
        return Some(f);
    }
    let d = data(m, v);
    let img = if d.highlighted && d.highlighted_image != NIL { d.highlighted_image } else { d.image };
    (img != NIL).then_some(img)
}

fn size_that_fits(m: &mut Machine) {
    let (dest, (this, _sel, _s)): (GuestPtr, (Id, Sel, Size)) = m.args_stret();
    let img = data(m, this).image;
    let r = image_size(m, img);
    m.ret_struct(dest, r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.fw.uikit.imageview_data.remove(&this) {
        crate::foundation::util::release_all(m, &[d.image, d.highlighted_image, d.animation_images]);
    }
    call_view_impl(m, this, "dealloc", &[]);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UIImageView",
    superclass: Some("UIView"),
    class_methods: &[],
    instance_methods: &[
            ("initWithCoder:", super::nib::image_view_init_with_coder),
        ("initWithFrame:", init_with_frame),
        ("initWithImage:", init_with_image),
        ("initWithImage:highlightedImage:", init_with_image_highlighted),
        ("image", image),
        ("setImage:", set_image),
        ("highlightedImage", highlighted_image),
        ("setHighlightedImage:", set_highlighted_image),
        ("isHighlighted", is_highlighted),
        ("setHighlighted:", set_highlighted),
        ("animationImages", animation_images),
        ("setAnimationImages:", set_animation_images),
        ("animationDuration", animation_duration),
        ("setAnimationDuration:", set_animation_duration),
        ("animationRepeatCount", repeat_count),
        ("setAnimationRepeatCount:", set_repeat_count),
        ("startAnimating", start_animating),
        ("stopAnimating", stop_animating),
        ("isAnimating", is_animating),
        ("sizeThatFits:", size_that_fits),
        ("dealloc", dealloc),
    ],
}];
