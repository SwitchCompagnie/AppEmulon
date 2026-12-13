use super::geometry::{Point, Rect};
use super::view::{bounds_of, set_needs_display};
use super::{ext, ext_get, ext_take};
use crate::objc::{self, msg, msg_class, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::foundation::string::to_rust;
use crate::objc::alloc_object;
use crate::objc::autorelease;
use crate::objc::msg_send;
use crate::objc::Class;
use super::color::ColorData;
use super::font::FontData;
use super::color::color_of;
use super::label::label;
use super::color::make_color;

const NO_SEGMENT: i32 = -1;
const VALUE_CHANGED: u32 = 1 << 12;

fn rect_words(r: Rect) -> [u32; 4] {
    [r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]
}

fn super_call(m: &mut Machine, class: &str, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, class);
    let imp = m.objc.lookup_imp(cls, s).unwrap_or_else(|| m.crash(&format!("{class} does not implement {sel}")));
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn current_ctx(m: &Machine) -> Id {
    m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL)
}

fn send_actions_for(m: &mut Machine) {
    let (this, _sel, events): (Id, Sel, u32) = m.args();
    super::controls::send_actions(m, this, events, NIL);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct ProgressData {
    progress: f32,
    style: i32,
    tint: Id,
    track: Id,
}

fn progress_init_style(m: &mut Machine) {
    let (this, _sel, style): (Id, Sel, i32) = m.args();
    let h = if style == 1 { 11.0 } else { 9.0 };
    let r = super_call(m, "UIView", this, "initWithFrame:", &rect_words(Rect::new(0.0, 0.0, 150.0, h)));
    if r != NIL {
        ext::<ProgressData>(m, r).style = style;
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, r, "setBackgroundColor:", &[clear]);
    }
    m.ret_u32(r);
}

fn progress_init_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = super_call(m, "UIView", this, "initWithFrame:", &rect_words(f));
    if r != NIL {
        ext::<ProgressData>(m, r);
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, r, "setBackgroundColor:", &[clear]);
    }
    m.ret_u32(r);
}

fn progress_get(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ProgressData>(m, this).map(|d| d.progress).unwrap_or(0.0);
    m.ret_f32(r);
}

fn progress_set_value(m: &mut Machine, this: Id, v: f32) {
    ext::<ProgressData>(m, this).progress = v.clamp(0.0, 1.0);
    set_needs_display(m, this);
}

fn progress_set(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    progress_set_value(m, this, v);
}

fn progress_set_animated(m: &mut Machine) {
    let (this, _sel, v, _animated): (Id, Sel, f32, bool) = m.args();
    progress_set_value(m, this, v);
}

fn progress_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ProgressData>(m, this).style;
    m.ret_i32(r);
}

fn progress_set_style(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    ext::<ProgressData>(m, this).style = v;
    set_needs_display(m, this);
}

fn progress_tint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ProgressData>(m, this).tint;
    m.ret_u32(r);
}

fn progress_set_tint(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut ext::<ProgressData>(m, this).tint, c);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn progress_track(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ProgressData>(m, this).track;
    m.ret_u32(r);
}

fn progress_set_track(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut ext::<ProgressData>(m, this).track, c);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn color_or(m: &Machine, c: Id, d: [f32; 4]) -> [f32; 4] {
    if c == NIL {
        return d;
    }
    let k = super::color::color_of(m, c);
    [k.r, k.g, k.b, k.a]
}

fn progress_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = current_ctx(m);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let (p, style, tint, track) = ext_get::<ProgressData>(m, this).map(|d| (d.progress, d.style, d.tint, d.track)).unwrap_or((0.0, 0, NIL, NIL));
    let track_c = color_or(m, track, if style == 1 { [0.35, 0.38, 0.42, 1.0] } else { [0.82, 0.83, 0.85, 1.0] });
    let fill_c = color_or(m, tint, [0.16, 0.45, 0.88, 1.0]);
    crate::frameworks::cg::fill_rect_rgba(m, ctx, b, [0.45, 0.47, 0.5, 1.0]);
    let inner = Rect::new(b.x + 1.0, b.y + 1.0, (b.w - 2.0).max(0.0), (b.h - 2.0).max(0.0));
    crate::frameworks::cg::fill_rect_rgba(m, ctx, inner, track_c);
    let w = inner.w * p;
    if w > 0.0 {
        crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(inner.x, inner.y, w, inner.h), fill_c);
        crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(inner.x, inner.y, w, inner.h / 2.0), [1.0, 1.0, 1.0, 0.18]);
    }
}

fn progress_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ProgressData>(m, this) {
        crate::foundation::util::release_all(m, &[d.tint, d.track]);
    }
    super_call(m, "UIView", this, "dealloc", &[]);
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Segment {
    title: Id,
    image: Id,
    enabled: bool,
    width: f32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SegData {
    items: Vec<Segment>,
    selected: i32,
    momentary: bool,
    style: i32,
    tint: Id,
    pressed: Option<usize>,
}

impl Default for SegData {
    fn default() -> Self {
        SegData { items: Vec::new(), selected: NO_SEGMENT, momentary: false, style: 0, tint: NIL, pressed: None }
    }
}

fn seg(m: &mut Machine, this: Id) -> &mut SegData {
    ext::<SegData>(m, this)
}

fn seg_title_width(m: &mut Machine, title: Id) -> f32 {
    if title == NIL {
        return 0.0;
    }
    let t = crate::foundation::string::to_rust(m, title);
    super::strings::text_width(&t, 13.0, true)
}

fn seg_init_items(m: &mut Machine) {
    let (this, _sel, items): (Id, Sel, Id) = m.args();
    let list = if items == NIL { Vec::new() } else { crate::foundation::array::items_of(m, items) };
    let mut segs = Vec::new();
    let mut natural = 0.0;
    for it in list {
        let is_string = objc::is_kind_of(m, it, "NSString");
        let it = if is_string { msg(m, it, "copy", &[]) } else { objc::retain(m, it) };
        let w = if is_string { seg_title_width(m, it) + 22.0 } else { 44.0 };
        natural += w.max(44.0);
        segs.push(Segment { title: if is_string { it } else { NIL }, image: if is_string { NIL } else { it }, enabled: true, width: 0.0 });
    }
    let r = super_call(m, "UIControl", this, "initWithFrame:", &rect_words(Rect::new(0.0, 0.0, natural.max(44.0), 44.0)));
    if r != NIL {
        seg(m, r).items = segs;
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, r, "setBackgroundColor:", &[clear]);
    }
    m.ret_u32(r);
}

fn seg_init_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = super_call(m, "UIControl", this, "initWithFrame:", &rect_words(f));
    if r != NIL {
        seg(m, r);
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, r, "setBackgroundColor:", &[clear]);
    }
    m.ret_u32(r);
}

fn seg_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = seg(m, this).items.len() as u32;
    m.ret_u32(r);
}

fn seg_insert(m: &mut Machine, this: Id, title: Id, image: Id, at: u32) {
    let title = if title == NIL { NIL } else { msg(m, title, "copy", &[]) };
    let image = objc::retain(m, image);
    let d = seg(m, this);
    let i = (at as usize).min(d.items.len());
    d.items.insert(i, Segment { title, image, enabled: true, width: 0.0 });
    if d.selected >= i as i32 && d.selected != NO_SEGMENT {
        d.selected += 1;
    }
    set_needs_display(m, this);
}

fn seg_insert_title(m: &mut Machine) {
    let (this, _sel, title, at, _anim): (Id, Sel, Id, u32, bool) = m.args();
    seg_insert(m, this, title, NIL, at);
}

fn seg_insert_image(m: &mut Machine) {
    let (this, _sel, image, at, _anim): (Id, Sel, Id, u32, bool) = m.args();
    seg_insert(m, this, NIL, image, at);
}

fn seg_remove(m: &mut Machine) {
    let (this, _sel, at, _anim): (Id, Sel, u32, bool) = m.args();
    let removed = {
        let d = seg(m, this);
        if (at as usize) < d.items.len() {
            let s = d.items.remove(at as usize);
            if d.selected == at as i32 {
                d.selected = NO_SEGMENT;
            } else if d.selected > at as i32 {
                d.selected -= 1;
            }
            Some(s)
        } else {
            None
        }
    };
    if let Some(s) = removed {
        crate::foundation::util::release_all(m, &[s.title, s.image]);
    }
    set_needs_display(m, this);
}

fn seg_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = std::mem::take(&mut seg(m, this).items);
    for s in items {
        crate::foundation::util::release_all(m, &[s.title, s.image]);
    }
    seg(m, this).selected = NO_SEGMENT;
    set_needs_display(m, this);
}

fn checked(m: &mut Machine, this: Id, i: u32) -> Option<usize> {
    let n = seg(m, this).items.len();
    if (i as usize) < n {
        Some(i as usize)
    } else {
        None
    }
}

fn seg_set_title(m: &mut Machine) {
    let (this, _sel, title, i): (Id, Sel, Id, u32) = m.args();
    let Some(i) = checked(m, this, i) else { return };
    let title = if title == NIL { NIL } else { msg(m, title, "copy", &[]) };
    let (old_t, old_i) = {
        let s = &mut seg(m, this).items[i];
        (std::mem::replace(&mut s.title, title), std::mem::replace(&mut s.image, NIL))
    };
    crate::foundation::util::release_all(m, &[old_t, old_i]);
    set_needs_display(m, this);
}

fn seg_title(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = checked(m, this, i).map(|i| seg(m, this).items[i].title).unwrap_or(NIL);
    m.ret_u32(r);
}

fn seg_set_image(m: &mut Machine) {
    let (this, _sel, image, i): (Id, Sel, Id, u32) = m.args();
    let Some(i) = checked(m, this, i) else { return };
    let image = objc::retain(m, image);
    let (old_t, old_i) = {
        let s = &mut seg(m, this).items[i];
        (std::mem::replace(&mut s.title, NIL), std::mem::replace(&mut s.image, image))
    };
    crate::foundation::util::release_all(m, &[old_t, old_i]);
    set_needs_display(m, this);
}

fn seg_image(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = checked(m, this, i).map(|i| seg(m, this).items[i].image).unwrap_or(NIL);
    m.ret_u32(r);
}

fn seg_set_width(m: &mut Machine) {
    let (this, _sel, w, i): (Id, Sel, f32, u32) = m.args();
    if let Some(i) = checked(m, this, i) {
        seg(m, this).items[i].width = w.max(0.0);
        set_needs_display(m, this);
    }
}

fn seg_width(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = checked(m, this, i).map(|i| seg(m, this).items[i].width).unwrap_or(0.0);
    m.ret_f32(r);
}

fn seg_set_enabled(m: &mut Machine) {
    let (this, _sel, v, i): (Id, Sel, bool, u32) = m.args();
    if let Some(i) = checked(m, this, i) {
        seg(m, this).items[i].enabled = v;
        set_needs_display(m, this);
    }
}

fn seg_is_enabled(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = checked(m, this, i).is_some_and(|i| seg(m, this).items[i].enabled);
    m.ret_bool(r);
}

fn seg_selected(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = seg(m, this).selected;
    m.ret_i32(r);
}

fn seg_set_selected(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    let n = seg(m, this).items.len() as i32;
    seg(m, this).selected = if v >= 0 && v < n { v } else { NO_SEGMENT };
    set_needs_display(m, this);
}

fn seg_momentary(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = seg(m, this).momentary;
    m.ret_bool(r);
}

fn seg_set_momentary(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    seg(m, this).momentary = v;
}

fn seg_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = seg(m, this).style;
    m.ret_i32(r);
}

fn seg_set_style(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    seg(m, this).style = v;
    if v == 2 {
        let f = super::view::frame_of(m, this);
        super::view::set_frame(m, this, Rect::new(f.x, f.y, f.w, 30.0));
    }
    set_needs_display(m, this);
}

fn seg_tint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = seg(m, this).tint;
    m.ret_u32(r);
}

fn seg_set_tint(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut seg(m, this).tint, c);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn segment_rects(m: &mut Machine, this: Id) -> Vec<Rect> {
    let b = bounds_of(m, this);
    let items = seg(m, this).items.clone();
    if items.is_empty() {
        return Vec::new();
    }
    let fixed: f32 = items.iter().map(|s| s.width).sum();
    let auto = items.iter().filter(|s| s.width == 0.0).count();
    let each = if auto > 0 { ((b.w - fixed) / auto as f32).max(0.0) } else { 0.0 };
    let mut x = b.x;
    items
        .iter()
        .map(|s| {
            let w = if s.width > 0.0 { s.width } else { each };
            let r = Rect::new(x, b.y, w, b.h);
            x += w;
            r
        })
        .collect()
}

fn segment_at(m: &mut Machine, this: Id, p: Point) -> Option<usize> {
    segment_rects(m, this).iter().position(|r| r.contains(p))
}

fn touch_point(m: &mut Machine, this: Id, touches: Id) -> Point {
    let t = msg(m, touches, "anyObject", &[]);
    let Some(wp) = m.objc.host::<super::touch::TouchData>(t).map(|d| d.location) else {
        return Point::default();
    };
    super::view::from_window(m, this, wp)
}

fn seg_touches_began(m: &mut Machine) {
    let (this, _sel, touches, _event): (Id, Sel, Id, Id) = m.args();
    let p = touch_point(m, this, touches);
    let hit = segment_at(m, this, p).filter(|i| seg(m, this).items[*i].enabled);
    seg(m, this).pressed = hit;
    set_needs_display(m, this);
}

fn seg_touches_moved(m: &mut Machine) {
    let (_this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
}

fn seg_touches_ended(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    let p = touch_point(m, this, touches);
    let pressed = seg(m, this).pressed.take();
    let hit = segment_at(m, this, p);
    if let (Some(a), Some(b)) = (pressed, hit) {
        if a == b {
            let (cur, momentary) = (seg(m, this).selected, seg(m, this).momentary);
            if cur != a as i32 || momentary {
                seg(m, this).selected = a as i32;
                super::controls::send_actions(m, this, VALUE_CHANGED, event);
                if momentary {
                    seg(m, this).selected = NO_SEGMENT;
                }
            }
        }
    }
    set_needs_display(m, this);
}

fn seg_touches_cancelled(m: &mut Machine) {
    let (this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
    seg(m, this).pressed = None;
    set_needs_display(m, this);
}

fn seg_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = current_ctx(m);
    if ctx == NIL {
        return;
    }
    let rects = segment_rects(m, this);
    let (items, selected, pressed, style, tint) = {
        let d = seg(m, this);
        (d.items.clone(), d.selected, d.pressed, d.style, d.tint)
    };
    let base = color_or(m, tint, if style == 2 { [0.43, 0.52, 0.64, 1.0] } else { [0.16, 0.45, 0.88, 1.0] });
    let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[13.0f32.to_bits()]);
    let b = bounds_of(m, this);
    crate::frameworks::cg::fill_rect_rgba(m, ctx, b, [0.55, 0.56, 0.58, 1.0]);
    for (i, (r, s)) in rects.iter().zip(items.iter()).enumerate() {
        let inner = Rect::new(r.x + if i == 0 { 1.0 } else { 0.5 }, r.y + 1.0, (r.w - if i == 0 { 1.5 } else { 1.0 }).max(0.0), (r.h - 2.0).max(0.0));
        let on = selected == i as i32;
        let down = pressed == Some(i);
        let fill = if on {
            base
        } else if style == 2 {
            [base[0] * 1.15, base[1] * 1.15, base[2] * 1.15, 1.0]
        } else if down {
            [0.85, 0.86, 0.88, 1.0]
        } else {
            [0.97, 0.97, 0.98, 1.0]
        };
        crate::frameworks::cg::fill_rect_rgba(m, ctx, inner, fill);
        crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(inner.x, inner.y, inner.w, inner.h / 2.0), [1.0, 1.0, 1.0, if on || style == 2 { 0.15 } else { 0.35 }]);
        let alpha = if s.enabled { 1.0 } else { 0.4 };
        if s.image != NIL {
            let sz = super::image::point_size_pub(m, s.image);
            let ir = Rect::new(inner.x + (inner.w - sz.0) / 2.0, inner.y + (inner.h - sz.1) / 2.0, sz.0, sz.1);
            crate::frameworks::cg::draw_image_uikit(m, ctx, ir, s.image, alpha);
        } else if s.title != NIL {
            let t = crate::foundation::string::to_rust(m, s.title);
            let white = on || style == 2;
            let state = if !s.enabled { 2 } else if down { 1 } else if on { 4 } else { 0 };
            let attrs = super::text_attributes::resolved(m, this, state);
            let custom_font = super::text_attributes::font_of(m, attrs);
            let custom_color = super::text_attributes::color_of(m, attrs);
            let c = if custom_color != NIL {
                let k = super::color::color_of(m, custom_color);
                [k.r, k.g, k.b, k.a * alpha]
            } else if white {
                [1.0, 1.0, 1.0, alpha]
            } else {
                [0.3, 0.32, 0.36, alpha]
            };
            crate::frameworks::cg::set_fill_rgba(m, ctx, c);
            let f = if custom_font != NIL { custom_font } else { font };
            super::strings::draw_text_block(m, ctx, &t, f, inner, 1, 1, true);
        }
    }
}

fn seg_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<SegData>(m, this) {
        let mut all: Vec<Id> = d.items.iter().flat_map(|s| [s.title, s.image]).collect();
        all.push(d.tint);
        crate::foundation::util::release_all(m, &all);
    }
    super::text_attributes::release(m, this);
    super_call(m, "UIControl", this, "dealloc", &[]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct TableVcData {
    style: i32,
    table: Id,
    clears: bool,
    configured: bool,
}

fn tvc(m: &mut Machine, this: Id) -> &mut TableVcData {
    let d = ext::<TableVcData>(m, this);
    if !d.configured {
        d.configured = true;
        d.clears = true;
    }
    d
}

fn tvc_init_style(m: &mut Machine) {
    let (this, _sel, style): (Id, Sel, i32) = m.args();
    let r = msg(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    if r != NIL {
        tvc(m, r).style = style;
    }
    m.ret_u32(r);
}

fn tvc_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    if r != NIL {
        tvc(m, r);
    }
    m.ret_u32(r);
}

fn tvc_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let has_nib = m.objc.host::<super::view::ControllerData>(this).is_some_and(|c| c.nib_name != NIL) || super::nib::controller_nib_name(m, this).is_some();
    if has_nib {
        super_call(m, "UIViewController", this, "loadView", &[]);
        let v = m.objc.host::<super::view::ControllerData>(this).map(|c| c.view).unwrap_or(NIL);
        if v != NIL && objc::is_kind_of(m, v, "UITableView") && tvc(m, this).table == NIL {
            let v = objc::retain(m, v);
            tvc(m, this).table = v;
        }
        return;
    }
    let style = tvc(m, this).style;
    let frame = crate::uikit::screen_application_frame(m);
    let t = msg_class(m, "UITableView", "alloc", &[]);
    let mut args = rect_words(frame).to_vec();
    args.push(style as u32);
    let t = msg(m, t, "initWithFrame:style:", &args);
    msg(m, t, "setDataSource:", &[this]);
    msg(m, t, "setDelegate:", &[this]);
    msg(m, t, "setAutoresizingMask:", &[18]);
    msg(m, this, "setView:", &[t]);
    let old = std::mem::replace(&mut tvc(m, this).table, t);
    objc::release(m, old);
}

fn tvc_table(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if tvc(m, this).table == NIL {
        msg(m, this, "view", &[]);
    }
    let r = tvc(m, this).table;
    m.ret_u32(r);
}

fn tvc_set_table(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = objc::retain(m, t);
    let old = std::mem::replace(&mut tvc(m, this).table, t);
    objc::release(m, old);
    msg(m, this, "setView:", &[t]);
}

fn tvc_clears(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = tvc(m, this).clears;
    m.ret_bool(r);
}

fn tvc_set_clears(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    tvc(m, this).clears = v;
}

fn tvc_will_appear(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    super_call(m, "UIViewController", this, "viewWillAppear:", &[animated as u32]);
    let t = tvc(m, this).table;
    if t == NIL {
        return;
    }
    let rows = msg(m, t, "numberOfSections", &[]);
    if rows == 0 {
        msg(m, t, "reloadData", &[]);
    }
    if tvc(m, this).clears {
        let sel = msg(m, t, "indexPathForSelectedRow", &[]);
        if sel != NIL {
            msg(m, t, "deselectRowAtIndexPath:animated:", &[sel, animated as u32]);
        }
    }
}

fn tvc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<TableVcData>(m, this) {
        objc::release(m, d.table);
    }
    super::refresh::release_owned(m, this);
    super_call(m, "UIViewController", this, "dealloc", &[]);
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate { class: "UIControl", class_methods: &[], instance_methods: &[("sendActionsForControlEvents:", send_actions_for), ("actionsForTarget:forControlEvent:", actions_for_target), ("allControlEvents", control_all_events)] },
    CategoryTemplate {
        class: "UIButton",
        class_methods: &[],
        instance_methods: &[
            ("setAttributedTitle:forState:", button_set_attributed_title),
            ("attributedTitleForState:", button_attributed_title_for_state),
            ("currentAttributedTitle", button_current_attributed_title),
            ("buttonType", button_type),
            ("titleColorForState:", button_title_color_for_state),
        ],
    },
    CategoryTemplate {
        class: "UIButton",
        class_methods: &[],
        instance_methods: &[
            ("setContentEdgeInsets:", set_content_insets),
            ("contentEdgeInsets", content_insets),
            ("setTitleEdgeInsets:", set_title_insets),
            ("titleEdgeInsets", title_insets),
            ("setImageEdgeInsets:", set_image_insets),
            ("imageEdgeInsets", image_insets),
            ("setTitleShadowColor:forState:", set_title_shadow_color),
            ("setTitleShadowOffset:", set_title_shadow_offset),
            ("titleShadowOffset", title_shadow_offset),
            ("titleShadowColorForState:", title_shadow_color),
            ("currentTitleShadowColor", current_title_shadow_color),
            ("contentRectForBounds:", content_rect_for_bounds),
        ],
    },
    CategoryTemplate {
        class: "UIControl",
        class_methods: &[],
        instance_methods: &[
            ("setContentHorizontalAlignment:", set_halign),
            ("contentHorizontalAlignment", halign),
            ("setContentVerticalAlignment:", set_valign),
            ("contentVerticalAlignment", valign),
            ("sendAction:to:forEvent:", control_send_action),
        ],
    },
    CategoryTemplate {
        class: "UIButton",
        class_methods: &[],
        instance_methods: &[("setAdjustsImageWhenHighlighted:", button_set_adjusts_image), ("adjustsImageWhenHighlighted", button_adjusts_image), ("setAdjustsImageWhenDisabled:", button_set_adjusts_disabled), ("adjustsImageWhenDisabled", button_adjusts_disabled)],
    },
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PageData {
    pages: i32,
    current: i32,
    hides_single: bool,
    defers: bool,
    shown: i32,
    tint: Id,
    current_tint: Id,
}

const DOT: f32 = 7.0;
const DOT_GAP: f32 = 9.0;

fn page(m: &mut Machine, this: Id) -> &mut PageData {
    ext::<PageData>(m, this)
}

fn page_init_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = super_call(m, "UIControl", this, "initWithFrame:", &rect_words(f));
    if r != NIL {
        page(m, r);
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, r, "setBackgroundColor:", &[clear]);
    }
    m.ret_u32(r);
}

fn page_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = page(m, this).pages;
    m.ret_i32(r);
}

fn page_set_count(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, i32) = m.args();
    let d = page(m, this);
    d.pages = n.max(0);
    d.current = d.current.clamp(0, (d.pages - 1).max(0));
    d.shown = d.current;
    page_visibility(m, this);
    set_needs_display(m, this);
}

fn page_visibility(m: &mut Machine, this: Id) {
    let (hide, pages) = {
        let d = page(m, this);
        (d.hides_single, d.pages)
    };
    if hide {
        msg(m, this, "setHidden:", &[(pages <= 1) as u32]);
    }
}

fn page_current(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = page(m, this).current;
    m.ret_i32(r);
}

fn page_set_current(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, i32) = m.args();
    let d = page(m, this);
    d.current = n.clamp(0, (d.pages - 1).max(0));
    d.shown = d.current;
    set_needs_display(m, this);
}

fn page_hides(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = page(m, this).hides_single;
    m.ret_bool(r);
}

fn page_set_hides(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    page(m, this).hides_single = v;
    page_visibility(m, this);
}

fn page_defers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = page(m, this).defers;
    m.ret_bool(r);
}

fn page_set_defers(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    page(m, this).defers = v;
}

fn page_update_display(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = page(m, this);
    d.shown = d.current;
    set_needs_display(m, this);
}

fn page_size_for(m: &mut Machine) {
    let (dest, (_this, _sel, n)): (appemulon_cpu::GuestPtr, (Id, Sel, i32)) = m.args_stret();
    let n = n.max(0) as f32;
    let w = if n > 0.0 { n * DOT + (n - 1.0) * DOT_GAP } else { 0.0 };
    m.ret_struct(dest, super::geometry::Size { w, h: 36.0 });
}

fn page_tint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = page(m, this).tint;
    m.ret_u32(r);
}

fn page_set_tint(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut page(m, this).tint, c);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn page_current_tint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = page(m, this).current_tint;
    m.ret_u32(r);
}

fn page_set_current_tint(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut page(m, this).current_tint, c);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn page_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = current_ctx(m);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let (pages, shown, tint, cur) = {
        let d = page(m, this);
        (d.pages, d.shown, d.tint, d.current_tint)
    };
    let other = color_or(m, tint, [1.0, 1.0, 1.0, 0.35]);
    let active = color_or(m, cur, [1.0, 1.0, 1.0, 1.0]);
    let n = pages.max(0) as f32;
    let total = if n > 0.0 { n * DOT + (n - 1.0) * DOT_GAP } else { 0.0 };
    let x0 = b.x + (b.w - total) / 2.0;
    let y = b.y + (b.h - DOT) / 2.0;
    for i in 0..pages.max(0) {
        let r = Rect::new(x0 + i as f32 * (DOT + DOT_GAP), y, DOT, DOT);
        crate::frameworks::cg::fill_ellipse_rgba(m, ctx, r, if i == shown { active } else { other });
    }
}

fn page_touches_ended(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    let p = touch_point(m, this, touches);
    let b = bounds_of(m, this);
    let (cur, pages, defers) = {
        let d = page(m, this);
        (d.current, d.pages, d.defers)
    };
    let next = if p.x < b.x + b.w / 2.0 { cur - 1 } else { cur + 1 };
    if pages > 0 && (0..pages).contains(&next) {
        let d = page(m, this);
        d.current = next;
        if !defers {
            d.shown = next;
        }
        set_needs_display(m, this);
        super::controls::send_actions(m, this, VALUE_CHANGED, event);
    }
}

fn page_touch_ignore(m: &mut Machine) {
    let (_this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
}

fn page_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PageData>(m, this) {
        crate::foundation::util::release_all(m, &[d.tint, d.current_tint]);
    }
    super_call(m, "UIControl", this, "dealloc", &[]);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SliderData {
    value: f32,
    min: f32,
    max: f32,
    continuous: bool,
    tracking: bool,
    min_tint: Id,
    max_tint: Id,
    thumb_tint: Id,
    thumb: Id,
    min_track: Id,
    max_track: Id,
}

impl Default for SliderData {
    fn default() -> Self {
        SliderData { value: 0.0, min: 0.0, max: 1.0, continuous: true, tracking: false, min_tint: NIL, max_tint: NIL, thumb_tint: NIL, thumb: NIL, min_track: NIL, max_track: NIL }
    }
}

const THUMB: f32 = 23.0;
const TOUCH_DOWN: u32 = 1;
const TOUCH_UP_INSIDE: u32 = 1 << 6;
const TOUCH_CANCEL: u32 = 1 << 8;

fn slider(m: &mut Machine, this: Id) -> &mut SliderData {
    ext::<SliderData>(m, this)
}

fn slider_init_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let f = Rect::new(f.x, f.y, f.w, if f.h > 0.0 { f.h } else { 23.0 });
    let r = super_call(m, "UIControl", this, "initWithFrame:", &rect_words(f));
    if r != NIL {
        slider(m, r);
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, r, "setBackgroundColor:", &[clear]);
    }
    m.ret_u32(r);
}

fn slider_init_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let r = super_call(m, "UIControl", this, "initWithCoder:", &[c]);
    if r != NIL {
        let mut d = SliderData::default();
        for (key, slot) in [("UIMinValue", &mut d.min), ("UIMaxValue", &mut d.max), ("UIValue", &mut d.value)] {
            if crate::foundation::coder::value(m, c, key).is_some() {
                *slot = crate::foundation::coder::decode_f64(m, c, key) as f32;
            }
        }
        if crate::foundation::coder::value(m, c, "UIContinuous").is_some() {
            d.continuous = crate::foundation::coder::decode_bool(m, c, "UIContinuous");
        }
        d.value = slider_clamp(&d, d.value);
        *slider(m, r) = d;
        let f = super::view::frame_of(m, r);
        if f.h <= 0.0 {
            msg(m, r, "setFrame:", &rect_words(Rect::new(f.x, f.y, f.w, 23.0)));
        }
    }
    m.ret_u32(r);
}

fn slider_clamp(d: &SliderData, v: f32) -> f32 {
    let (lo, hi) = if d.min <= d.max { (d.min, d.max) } else { (d.max, d.min) };
    v.clamp(lo, hi)
}

macro_rules! slider_f32 {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = slider(m, this).$field;
            m.ret_f32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f32) = m.args();
            let d = slider(m, this);
            d.$field = v;
            d.value = slider_clamp(d, d.value);
            set_needs_display(m, this);
        }
    };
}

slider_f32!(slider_min, slider_set_min, min);
slider_f32!(slider_max, slider_set_max, max);

fn slider_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = slider(m, this).value;
    m.ret_f32(r);
}

fn slider_set_value(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    let d = slider(m, this);
    d.value = slider_clamp(d, v);
    set_needs_display(m, this);
}

fn slider_set_value_animated(m: &mut Machine) {
    let (this, _sel, v, _animated): (Id, Sel, f32, bool) = m.args();
    let d = slider(m, this);
    d.value = slider_clamp(d, v);
    set_needs_display(m, this);
}

fn slider_continuous(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = slider(m, this).continuous;
    m.ret_bool(r);
}

fn slider_set_continuous(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    slider(m, this).continuous = v;
}

fn slider_is_tracking(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = slider(m, this).tracking;
    m.ret_bool(r);
}

macro_rules! slider_obj {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = slider(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = objc::retain(m, v);
            let old = std::mem::replace(&mut slider(m, this).$field, v);
            objc::release(m, old);
            set_needs_display(m, this);
        }
    };
}

slider_obj!(slider_min_tint, slider_set_min_tint, min_tint);
slider_obj!(slider_max_tint, slider_set_max_tint, max_tint);
slider_obj!(slider_thumb_tint, slider_set_thumb_tint, thumb_tint);

macro_rules! slider_image {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel, _state): (Id, Sel, u32) = m.args();
            let r = slider(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v, state): (Id, Sel, Id, u32) = m.args();
            if state != 0 {
                return;
            }
            let v = objc::retain(m, v);
            let old = std::mem::replace(&mut slider(m, this).$field, v);
            objc::release(m, old);
            set_needs_display(m, this);
        }
    };
}

slider_image!(slider_thumb_image, slider_set_thumb_image, thumb);
slider_image!(slider_min_track_image, slider_set_min_track_image, min_track);
slider_image!(slider_max_track_image, slider_set_max_track_image, max_track);

fn slider_current_thumb(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = slider(m, this).thumb;
    m.ret_u32(r);
}

fn slider_fraction(d: &SliderData) -> f32 {
    if (d.max - d.min).abs() < f32::EPSILON {
        0.0
    } else {
        ((d.value - d.min) / (d.max - d.min)).clamp(0.0, 1.0)
    }
}

fn slider_thumb_size(m: &Machine, thumb: Id) -> (f32, f32) {
    let Some(d) = m.objc.host::<super::image::UIImageData>(thumb) else { return (THUMB, THUMB) };
    let scale = if d.scale > 0.0 { d.scale } else { 1.0 };
    match crate::frameworks::cg::image_of(m, d.cg) {
        Some(i) => (i.width as f32 / scale, i.height as f32 / scale),
        None => (THUMB, THUMB),
    }
}

fn slider_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = current_ctx(m);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let (frac, min_tint, max_tint, thumb_tint, thumb, min_track, max_track) = {
        let d = slider(m, this);
        (slider_fraction(d), d.min_tint, d.max_tint, d.thumb_tint, d.thumb, d.min_track, d.max_track)
    };
    let (tw, th) = slider_thumb_size(m, thumb);
    let travel = (b.w - tw).max(0.0);
    let cx = b.x + tw / 2.0 + travel * frac;
    let cy = b.y + b.h / 2.0;
    let track_h = 4.0;
    let left = Rect::new(b.x + 2.0, cy - track_h / 2.0, (cx - b.x - 2.0).max(0.0), track_h);
    let right = Rect::new(cx, cy - track_h / 2.0, (b.x + b.w - 2.0 - cx).max(0.0), track_h);
    if min_track != NIL {
        crate::frameworks::cg::draw_image_uikit(m, ctx, left, min_track, 1.0);
    } else {
        let c = color_or(m, min_tint, [0.16, 0.45, 0.88, 1.0]);
        crate::frameworks::cg::fill_rect_rgba(m, ctx, left, c);
    }
    if max_track != NIL {
        crate::frameworks::cg::draw_image_uikit(m, ctx, right, max_track, 1.0);
    } else {
        let c = color_or(m, max_tint, [0.72, 0.73, 0.76, 1.0]);
        crate::frameworks::cg::fill_rect_rgba(m, ctx, right, c);
    }
    let tr = Rect::new(cx - tw / 2.0, cy - th / 2.0, tw, th);
    if thumb != NIL {
        crate::frameworks::cg::draw_image_uikit(m, ctx, tr, thumb, 1.0);
    } else {
        crate::frameworks::cg::fill_ellipse_rgba(m, ctx, Rect::new(tr.x - 0.5, tr.y - 0.5, tr.w + 1.0, tr.h + 1.0), [0.55, 0.56, 0.6, 1.0]);
        let c = color_or(m, thumb_tint, [0.98, 0.98, 0.98, 1.0]);
        crate::frameworks::cg::fill_ellipse_rgba(m, ctx, tr, c);
    }
}

fn slider_track_to(m: &mut Machine, this: Id, touches: Id) {
    let p = touch_point(m, this, touches);
    let b = bounds_of(m, this);
    let thumb = slider(m, this).thumb;
    let (tw, _) = slider_thumb_size(m, thumb);
    let travel = (b.w - tw).max(1.0);
    let frac = ((p.x - b.x - tw / 2.0) / travel).clamp(0.0, 1.0);
    let d = slider(m, this);
    d.value = slider_clamp(d, d.min + (d.max - d.min) * frac);
    set_needs_display(m, this);
}

fn slider_touches_began(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    slider(m, this).tracking = true;
    super::controls::send_actions(m, this, TOUCH_DOWN, event);
    slider_track_to(m, this, touches);
    if slider(m, this).continuous {
        super::controls::send_actions(m, this, VALUE_CHANGED, event);
    }
}

fn slider_touches_moved(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    slider_track_to(m, this, touches);
    if slider(m, this).continuous {
        super::controls::send_actions(m, this, VALUE_CHANGED, event);
    }
}

fn slider_touches_ended(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    slider_track_to(m, this, touches);
    slider(m, this).tracking = false;
    if !slider(m, this).continuous {
        super::controls::send_actions(m, this, VALUE_CHANGED, event);
    }
    super::controls::send_actions(m, this, TOUCH_UP_INSIDE, event);
}

fn slider_touches_cancelled(m: &mut Machine) {
    let (this, _sel, _touches, event): (Id, Sel, Id, Id) = m.args();
    slider(m, this).tracking = false;
    super::controls::send_actions(m, this, TOUCH_CANCEL, event);
}

fn slider_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<SliderData>(m, this) {
        crate::foundation::util::release_all(m, &[d.min_tint, d.max_tint, d.thumb_tint, d.thumb, d.min_track, d.max_track]);
    }
    super_call(m, "UIControl", this, "dealloc", &[]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SwitchData {
    on: bool,
    on_tint: Id,
    thumb_tint: Id,
}

const SWITCH_W: f32 = 94.0;
const SWITCH_H: f32 = 27.0;

fn switch_data(m: &mut Machine, this: Id) -> &mut SwitchData {
    ext::<SwitchData>(m, this)
}

fn switch_fix_size(m: &mut Machine, this: Id) {
    let f = super::view::frame_of(m, this);
    if (f.w, f.h) != (SWITCH_W, SWITCH_H) {
        msg(m, this, "setFrame:", &rect_words(Rect::new(f.x, f.y, SWITCH_W, SWITCH_H)));
    }
}

fn switch_init_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = super_call(m, "UIControl", this, "initWithFrame:", &rect_words(Rect::new(f.x, f.y, SWITCH_W, SWITCH_H)));
    if r != NIL {
        switch_data(m, r);
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, r, "setBackgroundColor:", &[clear]);
    }
    m.ret_u32(r);
}

fn switch_init_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let r = super_call(m, "UIControl", this, "initWithCoder:", &[c]);
    if r != NIL {
        let on = crate::foundation::coder::decode_bool(m, c, "UISwitchOn");
        switch_data(m, r).on = on;
        switch_fix_size(m, r);
    }
    m.ret_u32(r);
}

fn switch_is_on(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = switch_data(m, this).on;
    m.ret_bool(r);
}

fn switch_set_on(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    switch_data(m, this).on = v;
    set_needs_display(m, this);
}

fn switch_set_on_animated(m: &mut Machine) {
    let (this, _sel, v, _animated): (Id, Sel, bool, bool) = m.args();
    switch_data(m, this).on = v;
    set_needs_display(m, this);
}

fn switch_on_tint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = switch_data(m, this).on_tint;
    m.ret_u32(r);
}

fn switch_set_on_tint(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut switch_data(m, this).on_tint, c);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn switch_thumb_tint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = switch_data(m, this).thumb_tint;
    m.ret_u32(r);
}

fn switch_set_thumb_tint(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut switch_data(m, this).thumb_tint, c);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn switch_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = current_ctx(m);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let (on, on_tint, thumb_tint) = {
        let d = switch_data(m, this);
        (d.on, d.on_tint, d.thumb_tint)
    };
    let track = if on { color_or(m, on_tint, [0.0, 0.5, 0.92, 1.0]) } else { [0.93, 0.93, 0.93, 1.0] };
    let r = b.h / 2.0;
    crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(b.x + r, b.y, (b.w - 2.0 * r).max(0.0), b.h), [0.6, 0.6, 0.62, 1.0]);
    crate::frameworks::cg::fill_ellipse_rgba(m, ctx, Rect::new(b.x, b.y, b.h, b.h), [0.6, 0.6, 0.62, 1.0]);
    crate::frameworks::cg::fill_ellipse_rgba(m, ctx, Rect::new(b.x + b.w - b.h, b.y, b.h, b.h), [0.6, 0.6, 0.62, 1.0]);
    let inner = Rect::new(b.x + 1.0, b.y + 1.0, b.w - 2.0, b.h - 2.0);
    let ir = inner.h / 2.0;
    crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(inner.x + ir, inner.y, (inner.w - 2.0 * ir).max(0.0), inner.h), track);
    crate::frameworks::cg::fill_ellipse_rgba(m, ctx, Rect::new(inner.x, inner.y, inner.h, inner.h), track);
    crate::frameworks::cg::fill_ellipse_rgba(m, ctx, Rect::new(inner.x + inner.w - inner.h, inner.y, inner.h, inner.h), track);
    let tx = if on { b.x + b.w - b.h } else { b.x };
    let thumb = color_or(m, thumb_tint, [1.0, 1.0, 1.0, 1.0]);
    crate::frameworks::cg::fill_ellipse_rgba(m, ctx, Rect::new(tx, b.y, b.h, b.h), [0.55, 0.55, 0.57, 1.0]);
    crate::frameworks::cg::fill_ellipse_rgba(m, ctx, Rect::new(tx + 1.0, b.y + 1.0, b.h - 2.0, b.h - 2.0), thumb);
}

fn switch_touches_began(m: &mut Machine) {
    let (this, _sel, _touches, event): (Id, Sel, Id, Id) = m.args();
    super::controls::send_actions(m, this, TOUCH_DOWN, event);
}

fn switch_touch_ignore(m: &mut Machine) {
    let (_this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
}

fn switch_touches_ended(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    let p = touch_point(m, this, touches);
    let b = bounds_of(m, this);
    let inside = p.x >= b.x && p.x <= b.x + b.w && p.y >= b.y && p.y <= b.y + b.h;
    if inside {
        let d = switch_data(m, this);
        d.on = !d.on;
        set_needs_display(m, this);
        super::controls::send_actions(m, this, VALUE_CHANGED, event);
        super::controls::send_actions(m, this, TOUCH_UP_INSIDE, event);
    }
}

fn switch_touches_cancelled(m: &mut Machine) {
    let (this, _sel, _touches, event): (Id, Sel, Id, Id) = m.args();
    super::controls::send_actions(m, this, TOUCH_CANCEL, event);
}

fn switch_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<SwitchData>(m, this) {
        crate::foundation::util::release_all(m, &[d.on_tint, d.thumb_tint]);
    }
    super_call(m, "UIControl", this, "dealloc", &[]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UISwitch",
        superclass: Some("UIControl"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", switch_init_frame),
            ("initWithCoder:", switch_init_coder),
            ("isOn", switch_is_on),
            ("on", switch_is_on),
            ("setOn:", switch_set_on),
            ("setOn:animated:", switch_set_on_animated),
            ("onTintColor", switch_on_tint),
            ("setOnTintColor:", switch_set_on_tint),
            ("thumbTintColor", switch_thumb_tint),
            ("setThumbTintColor:", switch_set_thumb_tint),
            ("drawRect:", switch_draw),
            ("touchesBegan:withEvent:", switch_touches_began),
            ("touchesMoved:withEvent:", switch_touch_ignore),
            ("touchesEnded:withEvent:", switch_touches_ended),
            ("touchesCancelled:withEvent:", switch_touches_cancelled),
            ("dealloc", switch_dealloc),
        ],
    },
    ClassTemplate {
        name: "UISlider",
        superclass: Some("UIControl"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", slider_init_frame),
            ("initWithCoder:", slider_init_coder),
            ("value", slider_value),
            ("setValue:", slider_set_value),
            ("setValue:animated:", slider_set_value_animated),
            ("minimumValue", slider_min),
            ("setMinimumValue:", slider_set_min),
            ("maximumValue", slider_max),
            ("setMaximumValue:", slider_set_max),
            ("isContinuous", slider_continuous),
            ("continuous", slider_continuous),
            ("setContinuous:", slider_set_continuous),
            ("isTracking", slider_is_tracking),
            ("minimumTrackTintColor", slider_min_tint),
            ("setMinimumTrackTintColor:", slider_set_min_tint),
            ("maximumTrackTintColor", slider_max_tint),
            ("setMaximumTrackTintColor:", slider_set_max_tint),
            ("thumbTintColor", slider_thumb_tint),
            ("setThumbTintColor:", slider_set_thumb_tint),
            ("thumbImageForState:", slider_thumb_image),
            ("setThumbImage:forState:", slider_set_thumb_image),
            ("minimumTrackImageForState:", slider_min_track_image),
            ("setMinimumTrackImage:forState:", slider_set_min_track_image),
            ("maximumTrackImageForState:", slider_max_track_image),
            ("setMaximumTrackImage:forState:", slider_set_max_track_image),
            ("currentThumbImage", slider_current_thumb),
            ("drawRect:", slider_draw),
            ("touchesBegan:withEvent:", slider_touches_began),
            ("touchesMoved:withEvent:", slider_touches_moved),
            ("touchesEnded:withEvent:", slider_touches_ended),
            ("touchesCancelled:withEvent:", slider_touches_cancelled),
            ("dealloc", slider_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIPageControl",
        superclass: Some("UIControl"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", page_init_frame),
            ("numberOfPages", page_count),
            ("setNumberOfPages:", page_set_count),
            ("currentPage", page_current),
            ("setCurrentPage:", page_set_current),
            ("hidesForSinglePage", page_hides),
            ("setHidesForSinglePage:", page_set_hides),
            ("defersCurrentPageDisplay", page_defers),
            ("setDefersCurrentPageDisplay:", page_set_defers),
            ("updateCurrentPageDisplay", page_update_display),
            ("sizeForNumberOfPages:", page_size_for),
            ("pageIndicatorTintColor", page_tint),
            ("setPageIndicatorTintColor:", page_set_tint),
            ("currentPageIndicatorTintColor", page_current_tint),
            ("setCurrentPageIndicatorTintColor:", page_set_current_tint),
            ("drawRect:", page_draw),
            ("touchesBegan:withEvent:", page_touch_ignore),
            ("touchesMoved:withEvent:", page_touch_ignore),
            ("touchesEnded:withEvent:", page_touches_ended),
            ("touchesCancelled:withEvent:", page_touch_ignore),
            ("dealloc", page_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIProgressView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithProgressViewStyle:", progress_init_style),
            ("initWithFrame:", progress_init_frame),
            ("progress", progress_get),
            ("setProgress:", progress_set),
            ("setProgress:animated:", progress_set_animated),
            ("progressViewStyle", progress_style),
            ("setProgressViewStyle:", progress_set_style),
            ("progressTintColor", progress_tint),
            ("setProgressTintColor:", progress_set_tint),
            ("trackTintColor", progress_track),
            ("setTrackTintColor:", progress_set_track),
            ("drawRect:", progress_draw),
            ("dealloc", progress_dealloc),
        ],
    },
    ClassTemplate {
        name: "UISegmentedControl",
        superclass: Some("UIControl"),
        class_methods: &[],
        instance_methods: &[
            ("initWithItems:", seg_init_items),
            ("initWithFrame:", seg_init_frame),
            ("numberOfSegments", seg_count),
            ("insertSegmentWithTitle:atIndex:animated:", seg_insert_title),
            ("insertSegmentWithImage:atIndex:animated:", seg_insert_image),
            ("removeSegmentAtIndex:animated:", seg_remove),
            ("removeAllSegments", seg_remove_all),
            ("setTitle:forSegmentAtIndex:", seg_set_title),
            ("titleForSegmentAtIndex:", seg_title),
            ("setImage:forSegmentAtIndex:", seg_set_image),
            ("imageForSegmentAtIndex:", seg_image),
            ("setWidth:forSegmentAtIndex:", seg_set_width),
            ("widthForSegmentAtIndex:", seg_width),
            ("setEnabled:forSegmentAtIndex:", seg_set_enabled),
            ("isEnabledForSegmentAtIndex:", seg_is_enabled),
            ("selectedSegmentIndex", seg_selected),
            ("setSelectedSegmentIndex:", seg_set_selected),
            ("isMomentary", seg_momentary),
            ("setMomentary:", seg_set_momentary),
            ("segmentedControlStyle", seg_style),
            ("setSegmentedControlStyle:", seg_set_style),
            ("tintColor", seg_tint),
            ("setTintColor:", seg_set_tint),
            ("touchesBegan:withEvent:", seg_touches_began),
            ("touchesMoved:withEvent:", seg_touches_moved),
            ("touchesEnded:withEvent:", seg_touches_ended),
            ("touchesCancelled:withEvent:", seg_touches_cancelled),
            ("drawRect:", seg_draw),
            ("dealloc", seg_dealloc),
        ],
    },
    ClassTemplate {
        name: "UITableViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("init", tvc_init),
            ("initWithStyle:", tvc_init_style),
            ("loadView", tvc_load_view),
            ("tableView", tvc_table),
            ("setTableView:", tvc_set_table),
            ("clearsSelectionOnViewWillAppear", tvc_clears),
            ("setClearsSelectionOnViewWillAppear:", tvc_set_clears),
            ("viewWillAppear:", tvc_will_appear),
            ("dealloc", tvc_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIControl",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithCoder:", super::nib::control_init_with_coder),
            ("addTarget:action:forControlEvents:", control_add_target),
            ("removeTarget:action:forControlEvents:", control_remove_target),
            ("touchesBegan:withEvent:", control_touches_began),
            ("touchesMoved:withEvent:", control_touches_moved),
            ("touchesEnded:withEvent:", control_touches_ended),
            ("touchesCancelled:withEvent:", control_touches_cancelled),
            ("beginTrackingWithTouch:withEvent:", control_begin_tracking),
            ("continueTrackingWithTouch:withEvent:", control_continue_tracking),
            ("endTrackingWithTouch:withEvent:", control_end_tracking),
            ("cancelTrackingWithEvent:", control_cancel_tracking),
            ("isTracking", control_is_tracking),
            ("isTouchInside", control_is_touch_inside),
            ("isEnabled", control_enabled),
            ("setEnabled:", control_set_enabled),
            ("isSelected", control_selected),
            ("setSelected:", control_set_selected),
            ("isHighlighted", control_highlighted),
            ("setHighlighted:", control_set_highlighted),
            ("dealloc", control_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIButton",
        superclass: Some("UIControl"),
        class_methods: &[("buttonWithType:", button_with_type)],
        instance_methods: &[
            ("initWithCoder:", super::nib::button_init_with_coder),
            ("setImage:forState:", button_set_image),
            ("setBackgroundImage:forState:", button_set_background_image),
            ("imageForState:", button_image_for_state),
            ("backgroundImageForState:", button_background_image_for_state),
            ("titleForState:", button_title_for_state),
            ("currentTitle", button_current_title),
            ("currentImage", button_current_image),
            ("currentTitleColor", button_current_title_color),
            ("currentBackgroundImage", button_current_background_image),
            ("drawRect:", button_draw_rect),
            ("setTitle:forState:", button_set_title),
            ("setTitleColor:forState:", button_set_title_color),
            ("titleLabel", button_title_label),
            ("setFont:", button_set_font),
            ("font", button_font),
            ("imageView", button_image_view),
            ("setShowsTouchWhenHighlighted:", button_set_shows_touch),
        ],
    },
];

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ControlData {
    pub targets: Vec<(Id, Sel, u32)>,
    pub enabled: bool,
    pub selected: bool,
    pub highlighted: bool,
    pub images: Vec<(u32, Id)>,
    pub background_images: Vec<(u32, Id)>,
    pub titles: Vec<(u32, Id)>,
    pub title_colors: Vec<(u32, Id)>,
    pub title_label: Id,
    pub image_view: Id,
    pub shows_touch: bool,
    pub button_type: i32,
    #[serde(default)]
    pub tracking: bool,
    #[serde(default)]
    pub touch_inside: bool,
}

fn control_data(m: &mut Machine, this: Id) -> &mut ControlData {
    if !m.fw.uikit.control_data.contains_key(&this) {
        m.fw.uikit.control_data.insert(
            this,
            ControlData {
                targets: Vec::new(),
                enabled: true,
                selected: false,
                highlighted: false,
                images: Vec::new(),
                background_images: Vec::new(),
                titles: Vec::new(),
                title_colors: Vec::new(),
                title_label: NIL,
                image_view: NIL,
                shows_touch: false,
                button_type: 0,
                tracking: false,
                touch_inside: false,
            },
        );
    }
    m.fw.uikit.control_data.get_mut(&this).expect("control")
}

fn control_add_target(m: &mut Machine) {
    let (this, _sel, target, action, events): (Id, Sel, Id, Sel, u32) = m.args();
    control_data(m, this).targets.push((target, action, events));
}

fn control_remove_target(m: &mut Machine) {
    let (this, _sel, target, action, events): (Id, Sel, Id, Sel, u32) = m.args();
    control_data(m, this)
        .targets
        .retain(|(t, a, e)| !((target == NIL || *t == target) && (action == 0 || *a == action) && (*e & events) != 0));
}

pub fn send_actions(m: &mut Machine, this: Id, events: u32, event: Id) {
    let targets: Vec<(Id, Sel, u32)> = control_data(m, this).targets.clone();
    for (t, a, e) in targets {
        if e & events != 0 {
            let sel_name = objc::sel_name(m, a);
            let argc = sel_name.matches(':').count();
            match argc {
                0 => {
                    msg_send(m, t, a, &[]);
                }
                1 => {
                    msg_send(m, t, a, &[this]);
                }
                _ => {
                    msg_send(m, t, a, &[this, event]);
                }
            }
        }
    }
}

fn touch_is_inside(m: &mut Machine, this: Id, t: Id) -> bool {
    if t == NIL {
        return false;
    }
    let p_ptr = m.heap.alloc(8);
    let s = objc::sel(m, "locationInView:");
    objc::msg_send_stret(m, p_ptr, t, s, &[this]);
    let x = m.mem().read_f32(p_ptr);
    let y = m.mem().read_f32(p_ptr + 4);
    m.heap.free(p_ptr);
    super::view::bounds_of(m, this).contains(super::geometry::Point { x, y })
}

fn first_touch(m: &mut Machine, touches: Id) -> Id {
    if touches == NIL {
        return NIL;
    }
    crate::foundation::set::items_of(m, touches).first().copied().unwrap_or(NIL)
}

fn control_touches_began(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    let t = first_touch(m, touches);
    let d = control_data(m, this);
    d.touch_inside = true;
    d.highlighted = true;
    let tracking = msg(m, this, "beginTrackingWithTouch:withEvent:", &[t, event]) & 0xff != 0;
    control_data(m, this).tracking = tracking;
    super::view::set_needs_display(m, this);
    send_actions(m, this, 1, event);
}

fn control_touches_ended(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    let t = first_touch(m, touches);
    let inside = touch_is_inside(m, this, t);
    let d = control_data(m, this);
    d.highlighted = false;
    d.touch_inside = inside;
    let tracking = std::mem::replace(&mut d.tracking, false);
    if tracking {
        msg(m, this, "endTrackingWithTouch:withEvent:", &[t, event]);
    }
    super::view::set_needs_display(m, this);
    send_actions(m, this, if inside { 1 << 6 } else { 1 << 7 }, event);
    control_data(m, this).touch_inside = false;
}

fn control_touches_moved(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    let t = first_touch(m, touches);
    let inside = touch_is_inside(m, this, t);
    let was_inside = std::mem::replace(&mut control_data(m, this).touch_inside, inside);
    if control_data(m, this).tracking {
        let keep = msg(m, this, "continueTrackingWithTouch:withEvent:", &[t, event]) & 0xff != 0;
        control_data(m, this).tracking = keep;
    }
    let events = match (was_inside, inside) {
        (true, false) => (1 << 5) | (1 << 3),
        (false, true) => (1 << 4) | (1 << 2),
        (true, true) => 1 << 2,
        (false, false) => 1 << 3,
    };
    if control_data(m, this).highlighted != inside {
        control_data(m, this).highlighted = inside;
        super::view::set_needs_display(m, this);
    }
    send_actions(m, this, events, event);
}

fn control_touches_cancelled(m: &mut Machine) {
    let (this, _sel, _touches, event): (Id, Sel, Id, Id) = m.args();
    let d = control_data(m, this);
    d.touch_inside = false;
    let tracking = std::mem::replace(&mut d.tracking, false);
    if tracking {
        msg(m, this, "cancelTrackingWithEvent:", &[event]);
    }
    control_data(m, this).highlighted = false;
    super::view::set_needs_display(m, this);
    send_actions(m, this, 1 << 8, event);
}

fn control_begin_tracking(m: &mut Machine) {
    let (_this, _sel, _touch, _event): (Id, Sel, Id, Id) = m.args();
    m.ret_bool(true);
}

fn control_continue_tracking(m: &mut Machine) {
    let (_this, _sel, _touch, _event): (Id, Sel, Id, Id) = m.args();
    m.ret_bool(true);
}

fn control_end_tracking(m: &mut Machine) {
    let (_this, _sel, _touch, _event): (Id, Sel, Id, Id) = m.args();
}

fn control_cancel_tracking(m: &mut Machine) {
    let (_this, _sel, _event): (Id, Sel, Id) = m.args();
}

fn control_is_tracking(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = control_data(m, this).tracking;
    m.ret_bool(r);
}

fn control_is_touch_inside(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = control_data(m, this).touch_inside;
    m.ret_bool(r);
}

fn control_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = control_data(m, this).enabled;
    m.ret_bool(r);
}

fn control_set_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    control_data(m, this).enabled = v;
    super::view::set_needs_display(m, this);
}

fn control_selected(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = control_data(m, this).selected;
    m.ret_bool(r);
}

fn control_set_selected(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    control_data(m, this).selected = v;
    super::view::set_needs_display(m, this);
}

fn control_highlighted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = control_data(m, this).highlighted;
    m.ret_bool(r);
}

fn control_set_highlighted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    control_data(m, this).highlighted = v;
    super::view::set_needs_display(m, this);
}

fn button_with_type(m: &mut Machine) {
    let (cls, _sel, ty): (Class, Sel, i32) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "initWithFrame:", &[0, 0, 0, 0]);
    control_data(m, o).button_type = ty;
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn set_state_value(list: &mut Vec<(u32, Id)>, state: u32, v: Id) -> Option<Id> {
    match list.iter_mut().find(|(s, _)| *s == state) {
        Some(e) => Some(std::mem::replace(&mut e.1, v)),
        None => {
            list.push((state, v));
            None
        }
    }
}

fn button_set_image(m: &mut Machine) {
    let (this, _sel, img, state): (Id, Sel, Id, u32) = m.args();
    let img = objc::retain(m, img);
    let old = set_state_value(&mut control_data(m, this).images, state, img);
    if let Some(o) = old {
        objc::release(m, o);
    }
    super::view::set_needs_display(m, this);
}

fn button_set_background_image(m: &mut Machine) {
    let (this, _sel, img, state): (Id, Sel, Id, u32) = m.args();
    let img = objc::retain(m, img);
    let old = set_state_value(&mut control_data(m, this).background_images, state, img);
    if let Some(o) = old {
        objc::release(m, o);
    }
    super::view::set_needs_display(m, this);
}

fn button_background_image_for_state(m: &mut Machine) {
    let (this, _sel, state): (Id, Sel, u32) = m.args();
    let r = control_data(m, this).background_images.iter().find(|(s, _)| *s == state).map(|x| x.1).unwrap_or(NIL);
    m.ret_u32(r);
}

fn button_title_for_state(m: &mut Machine) {
    let (this, _sel, state): (Id, Sel, u32) = m.args();
    let r = control_data(m, this).titles.iter().find(|(s, _)| *s == state).map(|x| x.1).unwrap_or(NIL);
    m.ret_u32(r);
}

fn button_current_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let state = control_state(m, this);
    let r = state_pick(&control_data(m, this).titles, state);
    m.ret_u32(r);
}

fn default_title_color(ty: i32, highlighted: bool) -> ColorData {
    if ty == 1 && !highlighted {
        ColorData { r: 0.196, g: 0.31, b: 0.522, a: 1.0 }
    } else {
        ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
    }
}

fn button_current_title_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let state = control_state(m, this);
    let (picked, ty) = {
        let d = control_data(m, this);
        (state_pick(&d.title_colors, state), d.button_type)
    };
    let r = if picked != NIL {
        picked
    } else {
        let cls = objc::class_named(m, "UIColor");
        make_color(m, cls, default_title_color(ty, state == 1))
    };
    m.ret_u32(r);
}

fn button_current_background_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let state = control_state(m, this);
    let r = state_pick(&control_data(m, this).background_images, state);
    m.ret_u32(r);
}

fn button_current_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let state = control_state(m, this);
    let r = state_pick(&control_data(m, this).images, state);
    m.ret_u32(r);
}

fn control_state(m: &mut Machine, this: Id) -> u32 {
    let d = control_data(m, this);
    if !d.enabled {
        2
    } else if d.highlighted {
        1
    } else if d.selected {
        4
    } else {
        0
    }
}

fn state_pick(list: &[(u32, Id)], state: u32) -> Id {
    list.iter()
        .find(|(s, v)| *s == state && *v != NIL)
        .or_else(|| list.iter().find(|(s, v)| *s == 0 && *v != NIL))
        .map(|x| x.1)
        .unwrap_or(NIL)
}

fn image_points(m: &Machine, img: Id) -> (f32, f32) {
    match super::image::cg_and_scale(m, img) {
        Some((cg, s)) => crate::frameworks::cg::image_of(m, cg).map(|i| (i.width as f32 / s, i.height as f32 / s)).unwrap_or((0.0, 0.0)),
        None => (0.0, 0.0),
    }
}

fn button_draw_rect(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let b = super::view::bounds_of(m, this);
    let state = control_state(m, this);
    let (bg, img, title, tcolor, label, ty, enabled) = {
        let d = control_data(m, this);
        (
            state_pick(&d.background_images, state),
            state_pick(&d.images, state),
            state_pick(&d.titles, state),
            state_pick(&d.title_colors, state),
            d.title_label,
            d.button_type,
            d.enabled,
        )
    };
    let highlighted = state == 1;
    if ty == 1 && bg == NIL {
        crate::frameworks::cg::fill_rect_rgba(m, ctx, b, [0.55, 0.55, 0.55, 1.0]);
        let inner = Rect::new(b.x + 1.0, b.y + 1.0, (b.w - 2.0).max(0.0), (b.h - 2.0).max(0.0));
        let fill = if highlighted { [0.11, 0.42, 0.93, 1.0] } else { [1.0, 1.0, 1.0, 1.0] };
        crate::frameworks::cg::fill_rect_rgba(m, ctx, inner, fill);
    }
    let fade: f32 = if enabled { 1.0 } else { 0.5 };
    if bg != NIL {
        let s = objc::sel(m, "drawInRect:blendMode:alpha:");
        msg_send(m, bg, s, &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits(), 0, fade.to_bits()]);
    }
    let (iw, ih) = if img != NIL { image_points(m, img) } else { (0.0, 0.0) };
    let attributed = attributed_title_pick(m, this, state);
    let (attr_font, attr_color) = attributed_style(m, attributed);
    let text = if attributed != NIL {
        let s = msg(m, attributed, "string", &[]);
        if s == NIL { String::new() } else { to_rust(m, s) }
    } else if title != NIL {
        to_rust(m, title)
    } else {
        String::new()
    };
    let tcolor = if attributed != NIL { attr_color } else { tcolor };
    let font = if attr_font != NIL { attr_font } else if label != NIL { label_font_of(m, label) } else { NIL };
    let font = if font == NIL { bold_font(m, 15.0) } else { font };
    let ts = if text.is_empty() { super::geometry::Size::default() } else { super::strings::text_size(m, &text, font) };
    let total = iw + ts.w;
    let lay = super::controls::button_layout(m, this);
    let cb = Rect::new(b.x + lay.insets[1], b.y + lay.insets[0], (b.w - lay.insets[1] - lay.insets[3]).max(0.0), (b.h - lay.insets[0] - lay.insets[2]).max(0.0));
    let x0 = match lay.halign {
        1 => cb.x,
        2 => cb.x + cb.w - total,
        _ => cb.x + (cb.w - total) / 2.0,
    };
    let place = |h: f32| match lay.valign {
        1 => cb.y,
        2 => cb.y + cb.h - h,
        _ => cb.y + (cb.h - h) / 2.0,
    };
    let (ix, iy) = super::controls::inset_shift(lay.image_insets, lay.halign, lay.valign);
    let (title_dx, title_dy) = super::controls::inset_shift(lay.title_insets, lay.halign, lay.valign);
    if img != NIL {
        let s = objc::sel(m, "drawInRect:blendMode:alpha:");
        let y = place(ih) + iy;
        let x = x0 + ix;
        msg_send(m, img, s, &[x.to_bits(), y.to_bits(), iw.to_bits(), ih.to_bits(), 0, fade.to_bits()]);
    }
    if !text.is_empty() {
        let c = if tcolor != NIL {
            color_of(m, tcolor)
        } else if attributed != NIL {
            ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }
        } else {
            default_title_color(ty, highlighted)
        };
        let r = Rect::new(x0 + iw + title_dx, place(ts.h) + title_dy, ts.w + 1.0, ts.h);
        let shadow = state_pick(&lay.shadow_colors, state);
        if shadow != NIL {
            let off = if label != NIL { super::controls::label_shadow_offset(m, label) } else { (0.0, 0.0) };
            let sc = color_of(m, shadow);
            crate::frameworks::cg::set_fill_rgba(m, ctx, [sc.r, sc.g, sc.b, sc.a * fade]);
            let sr = Rect::new(r.x + off.0, r.y + off.1, r.w, r.h);
            super::strings::draw_text_block(m, ctx, &text, font, sr, 0, 1, true);
        }
        crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a * fade]);
        super::strings::draw_text_block(m, ctx, &text, font, r, 0, 1, true);
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AttributedTitles(Vec<(u32, Id)>);

fn attributed_title_pick(m: &Machine, this: Id, state: u32) -> Id {
    super::ext_get::<AttributedTitles>(m, this).map(|a| state_pick(&a.0, state)).unwrap_or(NIL)
}

fn attributed_style(m: &mut Machine, attributed: Id) -> (Id, Id) {
    if attributed == NIL || msg(m, attributed, "length", &[]) == 0 {
        return (NIL, NIL);
    }
    let attrs = msg(m, attributed, "attributesAtIndex:effectiveRange:", &[0, 0]);
    (super::text_attributes::font_of(m, attrs), super::text_attributes::color_of(m, attrs))
}

fn button_set_attributed_title(m: &mut Machine) {
    let (this, _sel, title, state): (Id, Sel, Id, u32) = m.args();
    let title = if title == NIL { NIL } else { msg(m, title, "copy", &[]) };
    let old = set_state_value(&mut super::ext::<AttributedTitles>(m, this).0, state, title);
    if let Some(o) = old {
        objc::release(m, o);
    }
    super::view::set_needs_display(m, this);
}

fn button_attributed_title_for_state(m: &mut Machine) {
    let (this, _sel, state): (Id, Sel, u32) = m.args();
    let r = super::ext_get::<AttributedTitles>(m, this).and_then(|a| a.0.iter().find(|(s, _)| *s == state).map(|x| x.1)).unwrap_or(NIL);
    m.ret_u32(r);
}

fn button_current_attributed_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let state = control_state(m, this);
    let r = attributed_title_pick(m, this, state);
    m.ret_u32(r);
}

fn button_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = control_data(m, this).button_type;
    m.ret_i32(r);
}

fn button_title_color_for_state(m: &mut Machine) {
    let (this, _sel, state): (Id, Sel, u32) = m.args();
    let (picked, ty) = {
        let d = control_data(m, this);
        (state_pick(&d.title_colors, state), d.button_type)
    };
    let r = if picked != NIL {
        picked
    } else {
        let cls = objc::class_named(m, "UIColor");
        make_color(m, cls, default_title_color(ty, state == 1))
    };
    m.ret_u32(r);
}

fn control_all_events(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = control_data(m, this).targets.iter().fold(0, |acc, t| acc | t.2);
    m.ret_u32(r);
}

fn bold_font(m: &mut Machine, size: f32) -> Id {
    let cls = objc::class_named(m, "UIFont");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, FontData { size, bold: true, name: "Helvetica-Bold".to_string() });
    autorelease(m, o)
}

fn button_set_title(m: &mut Machine) {
    let (this, _sel, title, state): (Id, Sel, Id, u32) = m.args();
    let title = objc::msg(m, title, "copy", &[]);
    let old = set_state_value(&mut control_data(m, this).titles, state, title);
    if let Some(o) = old {
        objc::release(m, o);
    }
    super::view::set_needs_display(m, this);
}

fn button_set_title_color(m: &mut Machine) {
    let (this, _sel, color, state): (Id, Sel, Id, u32) = m.args();
    let color = objc::retain(m, color);
    let old = set_state_value(&mut control_data(m, this).title_colors, state, color);
    if let Some(o) = old {
        objc::release(m, o);
    }
    super::view::set_needs_display(m, this);
}

fn button_image_for_state(m: &mut Machine) {
    let (this, _sel, state): (Id, Sel, u32) = m.args();
    let r = control_data(m, this).images.iter().find(|(s, _)| *s == state).map(|x| x.1).unwrap_or(NIL);
    m.ret_u32(r);
}

fn button_title_label(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if control_data(m, this).title_label == NIL {
        let l = msg(m, objc::class_named(m, "UILabel"), "alloc", &[]);
        let l = msg(m, l, "initWithFrame:", &[0, 0, 0, 0]);
        control_data(m, this).title_label = l;
    }
    let r = control_data(m, this).title_label;
    m.ret_u32(r);
}

fn button_set_font(m: &mut Machine) {
    let (this, _sel, font): (Id, Sel, Id) = m.args();
    let l = msg(m, this, "titleLabel", &[]);
    msg(m, l, "setFont:", &[font]);
    super::view::set_needs_display(m, this);
}

fn button_font(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let l = msg(m, this, "titleLabel", &[]);
    let r = msg(m, l, "font", &[]);
    m.ret_u32(r);
}

fn button_image_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if control_data(m, this).image_view == NIL {
        let v = msg(m, objc::class_named(m, "UIImageView"), "alloc", &[]);
        let v = msg(m, v, "initWithFrame:", &[0, 0, 0, 0]);
        control_data(m, this).image_view = v;
    }
    let state = control_state(m, this);
    let image = state_pick(&control_data(m, this).images, state);
    let v = control_data(m, this).image_view;
    msg(m, v, "setImage:", &[image]);
    m.ret_u32(v);
}

fn button_set_shows_touch(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    control_data(m, this).shows_touch = v;
}

fn control_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.fw.uikit.control_data.remove(&this) {
        let mut all: Vec<Id> = d.images.iter().map(|x| x.1).collect();
        all.extend(d.titles.iter().map(|x| x.1));
        all.extend(d.background_images.iter().map(|x| x.1));
        all.extend(d.title_colors.iter().map(|x| x.1));
        all.push(d.title_label);
        all.push(d.image_view);
        if let Some(a) = super::ext_take::<AttributedTitles>(m, this) {
            all.extend(a.0.iter().map(|x| x.1));
        }
        crate::foundation::util::release_all(m, &all);
    }
    let s = objc::sel(m, "dealloc");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

pub fn label_shadow_offset(m: &mut Machine, l: Id) -> (f32, f32) {
    label(m, l).shadow_offset
}

pub fn set_control_state(m: &mut Machine, this: Id, enabled: bool, selected: bool, highlighted: bool) {
    let d = control_data(m, this);
    d.enabled = enabled;
    d.selected = selected;
    d.highlighted = highlighted;
}

pub fn set_button_contents(m: &mut Machine, this: Id, ty: i32, states: &[(u32, Id, Id, Id, Id)], font: Id) {
    control_data(m, this).button_type = ty;
    for (state, title, image, bg, color) in states.iter().copied() {
        for (v, which) in [(title, 0), (image, 1), (bg, 2), (color, 3)] {
            if v == NIL {
                continue;
            }
            let v = if which == 0 { objc::msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
            let d = control_data(m, this);
            let list = match which {
                0 => &mut d.titles,
                1 => &mut d.images,
                2 => &mut d.background_images,
                _ => &mut d.title_colors,
            };
            if let Some(o) = set_state_value(list, state, v) {
                objc::release(m, o);
            }
        }
    }
    if font != NIL {
        let l = msg(m, this, "titleLabel", &[]);
        msg(m, l, "setFont:", &[font]);
    }
    super::view::set_needs_display(m, this);
}

pub fn label_font_of(m: &mut Machine, l: Id) -> Id {
    label(m, l).font
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct ButtonLayout {
    pub insets: [f32; 4],
    #[serde(default)]
    pub title_insets: [f32; 4],
    #[serde(default)]
    pub image_insets: [f32; 4],
    pub halign: i32,
    pub valign: i32,
    pub shadow_colors: Vec<(u32, Id)>,
}

pub fn button_layout(m: &Machine, b: Id) -> ButtonLayout {
    super::ext_get::<ButtonLayout>(m, b).cloned().unwrap_or_default()
}

fn set_content_insets(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    super::ext::<ButtonLayout>(m, this).insets = [t, l, b, r];
}

fn set_title_insets(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    super::ext::<ButtonLayout>(m, this).title_insets = [t, l, b, r];
    super::view::set_needs_display(m, this);
}

fn set_image_insets(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    super::ext::<ButtonLayout>(m, this).image_insets = [t, l, b, r];
    super::view::set_needs_display(m, this);
}

fn write_insets(m: &mut Machine, dest: GuestPtr, v: [f32; 4]) {
    for (i, f) in v.iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * i as u32, *f);
    }
}

fn title_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = button_layout(m, this).title_insets;
    write_insets(m, dest, v);
}

fn image_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = button_layout(m, this).image_insets;
    write_insets(m, dest, v);
}

pub fn inset_shift(ins: [f32; 4], halign: i32, valign: i32) -> (f32, f32) {
    let dx = match halign {
        1 => ins[1],
        2 => -ins[3],
        _ => (ins[1] - ins[3]) / 2.0,
    };
    let dy = match valign {
        1 => ins[0],
        2 => -ins[2],
        _ => (ins[0] - ins[2]) / 2.0,
    };
    (dx, dy)
}

fn content_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = button_layout(m, this).insets;
    for (i, f) in v.iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * i as u32, *f);
    }
}

fn set_halign(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    super::ext::<ButtonLayout>(m, this).halign = v;
}

fn halign(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = button_layout(m, this).halign;
    m.ret_i32(r);
}

fn set_valign(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    super::ext::<ButtonLayout>(m, this).valign = v;
}

fn valign(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = button_layout(m, this).valign;
    m.ret_i32(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TitleShadowOffset(f32, f32);

fn set_title_shadow_offset(m: &mut Machine) {
    let (this, _sel, w, h): (Id, Sel, f32, f32) = m.args();
    *ext::<TitleShadowOffset>(m, this) = TitleShadowOffset(w, h);
}

fn title_shadow_offset(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let o = ext_get::<TitleShadowOffset>(m, this).map(|o| super::geometry::Size { w: o.0, h: o.1 }).unwrap_or_default();
    m.ret_struct(dest, o);
}

fn set_title_shadow_color(m: &mut Machine) {
    let (this, _sel, color, state): (Id, Sel, Id, u32) = m.args();
    let c = objc::retain(m, color);
    let list = &mut super::ext::<ButtonLayout>(m, this).shadow_colors;
    let old = match list.iter_mut().find(|(s, _)| *s == state) {
        Some(e) => Some(std::mem::replace(&mut e.1, c)),
        None => {
            list.push((state, c));
            None
        }
    };
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn current_title_shadow_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let state = control_state(m, this);
    let picked = state_pick(&button_layout(m, this).shadow_colors, state);
    let r = if picked != NIL { picked } else { msg_class(m, "UIColor", "colorWithWhite:alpha:", &[0f32.to_bits(), 0.5f32.to_bits()]) };
    m.ret_u32(r);
}

fn content_rect_for_bounds(m: &mut Machine) {
    let (dest, (this, _sel, b)): (GuestPtr, (Id, Sel, Rect)) = m.args_stret();
    let [t, l, bo, r] = button_layout(m, this).insets;
    m.ret_struct(dest, Rect::new(b.x + l, b.y + t, (b.w - l - r).max(0.0), (b.h - t - bo).max(0.0)));
}

fn actions_for_target(m: &mut Machine) {
    let (this, _sel, target, event): (Id, Sel, Id, u32) = m.args();
    let actions: Vec<Sel> = control_data(m, this).targets.iter().filter(|(t, _, e)| *t == target && e & event != 0).map(|(_, a, _)| *a).collect();
    if actions.is_empty() {
        m.ret_u32(NIL);
        return;
    }
    let names: Vec<Id> = actions
        .iter()
        .map(|a| {
            let n = objc::sel_name(m, *a);
            crate::foundation::string::new_autoreleased(m, &n)
        })
        .collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &names);
    m.ret_u32(r);
}

fn title_shadow_color(m: &mut Machine) {
    let (this, _sel, state): (Id, Sel, u32) = m.args();
    let l = button_layout(m, this).shadow_colors;
    let r = l.iter().find(|(s, v)| *s == state && *v != NIL).or_else(|| l.iter().find(|(s, v)| *s == 0 && *v != NIL)).map(|x| x.1).unwrap_or(NIL);
    m.ret_u32(r);
}

pub fn button_forget(m: &mut Machine, b: Id) {
    if let Some(l) = super::ext_take::<ButtonLayout>(m, b) {
        for (_, c) in l.shadow_colors {
            objc::release(m, c);
        }
    }
}

fn control_send_action(m: &mut Machine) {
    let (this, _sel, action, target, event): (Id, Sel, Sel, Id, Id) = m.args();
    let app = m.fw.uikit.application;
    let s = objc::sel(m, "sendAction:to:from:forEvent:");
    objc::msg_send(m, app, s, &[action, target, this, event]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ButtonExtras {
    adjusts_when_highlighted: Option<bool>,
    adjusts_when_disabled: Option<bool>,
}

fn button_set_adjusts_image(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<ButtonExtras>(m, this).adjusts_when_highlighted = Some(v);
}

fn button_adjusts_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ButtonExtras>(m, this).and_then(|e| e.adjusts_when_highlighted).unwrap_or(true);
    m.ret_bool(r);
}

fn button_set_adjusts_disabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<ButtonExtras>(m, this).adjusts_when_disabled = Some(v);
}

fn button_adjusts_disabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ButtonExtras>(m, this).and_then(|e| e.adjusts_when_disabled).unwrap_or(true);
    m.ret_bool(r);
}

#[cfg(test)]
mod tests {
    use crate::objc::NIL;
    use crate::testbench::Bench;

    #[test]
    fn cancelled_touches_end_the_tracking_session() {
        let mut b = Bench::new();
        let c = b.class_msg("UIControl", "alloc", &[]);
        let c = b.msg(c, "initWithFrame:", &[0, 0, 100f32.to_bits(), 40f32.to_bits()]);
        assert_eq!(b.msg(c, "isTracking", &[]) & 0xff, 0);
        b.msg(c, "touchesBegan:withEvent:", &[NIL, NIL]);
        assert_eq!(b.msg(c, "isTracking", &[]) & 0xff, 1);
        assert_eq!(b.msg(c, "isTouchInside", &[]) & 0xff, 1);
        assert_eq!(b.msg(c, "isHighlighted", &[]) & 0xff, 1);
        b.msg(c, "touchesCancelled:withEvent:", &[NIL, NIL]);
        assert_eq!(b.msg(c, "isTracking", &[]) & 0xff, 0);
        assert_eq!(b.msg(c, "isTouchInside", &[]) & 0xff, 0);
        assert_eq!(b.msg(c, "isHighlighted", &[]) & 0xff, 0);
        b.msg(c, "cancelTrackingWithEvent:", &[NIL]);
        assert_eq!(b.msg(c, "isTracking", &[]) & 0xff, 0);
    }
}
