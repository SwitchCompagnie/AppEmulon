use super::geometry::{Point, Rect};
use super::view::{bounds_of, set_needs_display};
use super::{ext, ext_get, ext_take};
use crate::objc::{self, msg, msg_class, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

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
    super::misc::send_actions(m, this, events, NIL);
}

#[derive(Default)]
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
    let k = super::misc::color_of(m, c);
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

#[derive(Clone)]
struct Segment {
    title: Id,
    image: Id,
    enabled: bool,
    width: f32,
}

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
                super::misc::send_actions(m, this, VALUE_CHANGED, event);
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
            let c = if white { [1.0, 1.0, 1.0, alpha] } else { [0.3, 0.32, 0.36, alpha] };
            crate::frameworks::cg::set_fill_rgba(m, ctx, c);
            super::strings::draw_text_block(m, ctx, &t, font, inner, 1, 1, true);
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
    super_call(m, "UIControl", this, "dealloc", &[]);
}

#[derive(Default)]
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
    super_call(m, "UIViewController", this, "dealloc", &[]);
}

fn popover_init(m: &mut Machine) {
    let (_this, _sel, _vc): (Id, Sel, Id) = m.args();
    objc::raise_exception(m, "NSInvalidArgumentException", "-[UIPopoverController initWithContentViewController:] called when not running under UIUserInterfaceIdiomPad.");
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate { class: "UIControl", class_methods: &[], instance_methods: &[("sendActionsForControlEvents:", send_actions_for)] }];

#[derive(Default)]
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
        super::misc::send_actions(m, this, VALUE_CHANGED, event);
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
    super::misc::send_actions(m, this, TOUCH_DOWN, event);
    slider_track_to(m, this, touches);
    if slider(m, this).continuous {
        super::misc::send_actions(m, this, VALUE_CHANGED, event);
    }
}

fn slider_touches_moved(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    slider_track_to(m, this, touches);
    if slider(m, this).continuous {
        super::misc::send_actions(m, this, VALUE_CHANGED, event);
    }
}

fn slider_touches_ended(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    slider_track_to(m, this, touches);
    slider(m, this).tracking = false;
    if !slider(m, this).continuous {
        super::misc::send_actions(m, this, VALUE_CHANGED, event);
    }
    super::misc::send_actions(m, this, TOUCH_UP_INSIDE, event);
}

fn slider_touches_cancelled(m: &mut Machine) {
    let (this, _sel, _touches, event): (Id, Sel, Id, Id) = m.args();
    slider(m, this).tracking = false;
    super::misc::send_actions(m, this, TOUCH_CANCEL, event);
}

fn slider_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<SliderData>(m, this) {
        crate::foundation::util::release_all(m, &[d.min_tint, d.max_tint, d.thumb_tint, d.thumb, d.min_track, d.max_track]);
    }
    super_call(m, "UIControl", this, "dealloc", &[]);
}

#[derive(Default)]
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
    super::misc::send_actions(m, this, TOUCH_DOWN, event);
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
        super::misc::send_actions(m, this, VALUE_CHANGED, event);
        super::misc::send_actions(m, this, TOUCH_UP_INSIDE, event);
    }
}

fn switch_touches_cancelled(m: &mut Machine) {
    let (this, _sel, _touches, event): (Id, Sel, Id, Id) = m.args();
    super::misc::send_actions(m, this, TOUCH_CANCEL, event);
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
    ClassTemplate { name: "UIPopoverController", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("initWithContentViewController:", popover_init)] },
];
