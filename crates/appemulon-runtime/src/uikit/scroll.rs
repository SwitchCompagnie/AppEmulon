use super::geometry::{Affine, Point, Rect, Size};
use super::view::{bounds_of, set_geometry, ViewData};
use super::{ext, ext_get, ext_take};
use crate::foundation::coder;
use crate::objc::{self, msg, responds_to, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::CategoryTemplate;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ScrollData {
    pub content: Size,
    pub inset: [f32; 4],
    pub enabled: bool,
    pub paging: bool,
    pub bounces: bool,
    pub delegate: Id,
    pub dragging: bool,
    pub tracking: bool,
    pub decelerating: bool,
    pub start_offset: Point,
    pub start_point: Point,
    pub last_point: Point,
    pub last_time: f64,
    pub velocity: Point,
    pub moved: bool,
    pub zoom: f32,
    pub min_zoom: f32,
    pub max_zoom: f32,
    pub shows_h: bool,
    pub shows_v: bool,
    pub direction_lock: bool,
    pub scrolls_to_top: bool,
    pub delays: bool,
    pub cancels: bool,
    pub animating_to: Option<(Point, f64, Point, f64)>,
    #[serde(default = "normal_rate")]
    pub rate: f32,
}

pub const NORMAL_RATE: f32 = 0.998;

fn normal_rate() -> f32 {
    NORMAL_RATE
}

pub fn glide_distance(rate: f32, velocity: f32) -> f32 {
    let r = rate.clamp(0.0, 0.9999);
    velocity / 1000.0 * r / (1.0 - r)
}

pub fn glide_duration(rate: f32, speed: f32) -> f64 {
    let r = rate.clamp(0.0, 0.9999) as f64;
    let per_ms = (speed.abs() as f64) / 1000.0;
    if per_ms <= 0.01 || r <= 0.0 {
        return 0.2;
    }
    let ms = (0.01 / per_ms).ln() / r.ln();
    (ms / 1000.0).clamp(0.2, 3.0)
}

impl Default for ScrollData {
    fn default() -> Self {
        ScrollData {
            content: Size::default(),
            inset: [0.0; 4],
            enabled: true,
            paging: false,
            bounces: true,
            delegate: NIL,
            dragging: false,
            tracking: false,
            decelerating: false,
            start_offset: Point::default(),
            start_point: Point::default(),
            last_point: Point::default(),
            last_time: 0.0,
            velocity: Point::default(),
            moved: false,
            zoom: 1.0,
            min_zoom: 1.0,
            max_zoom: 1.0,
            shows_h: true,
            shows_v: true,
            direction_lock: false,
            scrolls_to_top: true,
            delays: true,
            cancels: true,
            animating_to: None,
            rate: NORMAL_RATE,
        }
    }
}

pub fn data(m: &mut Machine, v: Id) -> &mut ScrollData {
    ext::<ScrollData>(m, v)
}

pub fn is_scroll_view(m: &Machine, v: Id) -> bool {
    objc::is_kind_of(m, v, "UIScrollView")
}

pub fn offset(m: &Machine, v: Id) -> Point {
    let b = bounds_of(m, v);
    Point { x: b.x, y: b.y }
}

fn limits(m: &mut Machine, v: Id) -> (Point, Point) {
    let b = bounds_of(m, v);
    let d = data(m, v);
    let min = Point { x: -d.inset[1], y: -d.inset[0] };
    let max = Point { x: (d.content.w + d.inset[3] - b.w).max(min.x), y: (d.content.h + d.inset[2] - b.h).max(min.y) };
    (min, max)
}

fn clamp(p: Point, min: Point, max: Point) -> Point {
    Point { x: p.x.clamp(min.x, max.x), y: p.y.clamp(min.y, max.y) }
}

pub fn set_offset(m: &mut Machine, v: Id, p: Point) {
    let b = bounds_of(m, v);
    if b.x == p.x && b.y == p.y {
        return;
    }
    let (center, transform) = match m.objc.host::<ViewData>(v) {
        Some(d) => (d.center, d.transform),
        None => return,
    };
    set_geometry(m, v, Rect::new(p.x, p.y, b.w, b.h), center, transform);
    let d = data(m, v).delegate;
    if d != NIL && responds_to(m, d, "scrollViewDidScroll:") {
        msg(m, d, "scrollViewDidScroll:", &[v]);
    }
}

fn delegate_call(m: &mut Machine, v: Id, sel: &str, extra: &[u32]) {
    let d = data(m, v).delegate;
    if d != NIL && responds_to(m, d, sel) {
        let mut args = vec![v];
        args.extend_from_slice(extra);
        msg(m, d, sel, &args);
    }
}

pub fn begin_drag(m: &mut Machine, v: Id, p: Point) {
    let off = offset(m, v);
    let now = m.now_seconds();
    let d = data(m, v);
    d.tracking = true;
    d.dragging = false;
    d.moved = false;
    d.decelerating = false;
    d.animating_to = None;
    d.start_offset = off;
    d.start_point = p;
    d.last_point = p;
    d.last_time = now;
    d.velocity = Point::default();
}

pub fn drag_to(m: &mut Machine, v: Id, p: Point) -> bool {
    let (enabled, start_off, start_pt, last, last_t) = {
        let d = data(m, v);
        (d.enabled, d.start_offset, d.start_point, d.last_point, d.last_time)
    };
    if !enabled || !pan_allows(m, v) {
        return false;
    }
    let b = bounds_of(m, v);
    let can_x = data(m, v).content.w > b.w;
    let can_y = data(m, v).content.h > b.h || data(m, v).bounces;
    let dx = if can_x { p.x - start_pt.x } else { 0.0 };
    let dy = if can_y { p.y - start_pt.y } else { 0.0 };
    if !data(m, v).dragging {
        if dx.abs() < 8.0 && dy.abs() < 8.0 {
            return false;
        }
        data(m, v).dragging = true;
        data(m, v).moved = true;
        dismiss_keyboard_on_drag(m, v);
        delegate_call(m, v, "scrollViewWillBeginDragging:", &[]);
    }
    let (min, max) = limits(m, v);
    let target = Point { x: start_off.x - dx, y: start_off.y - dy };
    let bounces = data(m, v).bounces;
    let next = if bounces {
        let rubber = |val: f32, lo: f32, hi: f32| {
            if val < lo {
                lo - (lo - val) / 2.0
            } else if val > hi {
                hi + (val - hi) / 2.0
            } else {
                val
            }
        };
        Point { x: rubber(target.x, min.x, max.x), y: rubber(target.y, min.y, max.y) }
    } else {
        clamp(target, min, max)
    };
    let now = m.now_seconds();
    let dt = (now - last_t).max(1e-3) as f32;
    let d = data(m, v);
    d.velocity = Point { x: -(p.x - last.x) / dt, y: -(p.y - last.y) / dt };
    d.last_point = p;
    d.last_time = now;
    set_offset(m, v, next);
    true
}

pub fn end_drag(m: &mut Machine, v: Id) -> bool {
    let (dragging, paging, vel, rate) = {
        let d = data(m, v);
        d.tracking = false;
        (d.dragging, d.paging, d.velocity, d.rate)
    };
    if !dragging {
        return false;
    }
    data(m, v).dragging = false;
    super::refresh::released_drag(m, v);
    let (min, max) = limits(m, v);
    let off = offset(m, v);
    let b = bounds_of(m, v);
    let target = if paging {
        let px = if b.w > 0.0 { ((off.x + vel.x * 0.1) / b.w).round() * b.w } else { off.x };
        let py = if b.h > 0.0 { ((off.y + vel.y * 0.1) / b.h).round() * b.h } else { off.y };
        Some(clamp(Point { x: px, y: py }, min, max))
    } else {
        let projected = Point { x: off.x + glide_distance(rate, vel.x), y: off.y + glide_distance(rate, vel.y) };
        let c = clamp(projected, min, max);
        if (c.x - off.x).abs() > 0.5 || (c.y - off.y).abs() > 0.5 {
            Some(c)
        } else {
            None
        }
    };
    let decel = target.is_some();
    delegate_call(m, v, "scrollViewDidEndDragging:willDecelerate:", &[decel as u32]);
    match target {
        Some(t) => {
            let now = m.now_seconds();
            let d = data(m, v);
            d.decelerating = true;
            let glide = glide_duration(rate, vel.x.hypot(vel.y));
            d.animating_to = Some((off, now, t, if paging { 0.3 } else { glide }));
            delegate_call(m, v, "scrollViewWillBeginDecelerating:", &[]);
            if !m.fw.uikit.scrolling.contains(&v) {
                objc::retain(m, v);
                m.fw.uikit.scrolling.push(v);
            }
        }
        None => {}
    }
    true
}

pub fn animate_scroll_views(m: &mut Machine) {
    let list = m.fw.uikit.scrolling.clone();
    let now = m.now_seconds();
    for v in list {
        let anim = ext_get::<ScrollData>(m, v).and_then(|d| d.animating_to);
        let done = match anim {
            Some((from, start, to, dur)) => {
                let t = ((now - start) / dur).clamp(0.0, 1.0) as f32;
                let e = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
                let p = Point { x: from.x + (to.x - from.x) * e, y: from.y + (to.y - from.y) * e };
                set_offset(m, v, p);
                t >= 1.0
            }
            None => true,
        };
        if done {
            let was_decel = ext_get::<ScrollData>(m, v).is_some_and(|d| d.decelerating);
            if let Some(d) = m.fw.uikit.ext.get_mut(&(v, std::any::TypeId::of::<ScrollData>())).and_then(|b| b.downcast_mut::<ScrollData>()) {
                d.animating_to = None;
                d.decelerating = false;
            }
            m.fw.uikit.scrolling.retain(|x| *x != v);
            if was_decel {
                delegate_call(m, v, "scrollViewDidEndDecelerating:", &[]);
            } else {
                delegate_call(m, v, "scrollViewDidEndScrollingAnimation:", &[]);
            }
            objc::release(m, v);
        }
    }
}

pub fn scroll_ancestor(m: &mut Machine, mut v: Id) -> Id {
    while v != NIL {
        if is_scroll_view(m, v) && data(m, v).enabled {
            return v;
        }
        v = m.objc.host::<ViewData>(v).map(|d| d.superview).unwrap_or(NIL);
    }
    NIL
}

fn touch_point(m: &mut Machine, this: Id, touches: Id) -> Option<Point> {
    let t = crate::foundation::set::items_of(m, touches).first().copied()?;
    let wp = m.objc.host::<super::touch::TouchData>(t).map(|d| d.location)?;
    Some(super::view::from_window(m, this, wp))
}

fn superview_point(m: &Machine, this: Id, p: Point) -> Point {
    let o = offset(m, this);
    Point { x: p.x - o.x, y: p.y - o.y }
}

fn touches_began(m: &mut Machine) {
    let (this, _sel, touches, _event): (Id, Sel, Id, Id) = m.args();
    if let Some(p) = touch_point(m, this, touches) {
        let p = superview_point(m, this, p);
        begin_drag(m, this, p);
    }
}

fn touches_moved(m: &mut Machine) {
    let (this, _sel, touches, _event): (Id, Sel, Id, Id) = m.args();
    if let Some(p) = touch_point(m, this, touches) {
        let p = superview_point(m, this, p);
        drag_to(m, this, p);
    }
}

fn touches_ended(m: &mut Machine) {
    let (this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
    end_drag(m, this);
}

fn content_offset(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let p = offset(m, this);
    m.ret_struct(dest, p);
}

fn set_content_offset(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    set_offset(m, this, p);
}

fn set_content_offset_animated(m: &mut Machine) {
    let (this, _sel, p, animated): (Id, Sel, Point, bool) = m.args();
    if !animated {
        set_offset(m, this, p);
        delegate_call(m, this, "scrollViewDidEndScrollingAnimation:", &[]);
        return;
    }
    let now = m.now_seconds();
    let from = offset(m, this);
    data(m, this).animating_to = Some((from, now, p, 0.3));
    if !m.fw.uikit.scrolling.contains(&this) {
        objc::retain(m, this);
        m.fw.uikit.scrolling.push(this);
    }
}

fn scroll_rect_to_visible(m: &mut Machine) {
    let (this, _sel, r, animated): (Id, Sel, Rect, bool) = m.args();
    let b = bounds_of(m, this);
    let mut o = Point { x: b.x, y: b.y };
    if r.x < b.x {
        o.x = r.x;
    } else if r.x + r.w > b.x + b.w {
        o.x = r.x + r.w - b.w;
    }
    if r.y < b.y {
        o.y = r.y;
    } else if r.y + r.h > b.y + b.h {
        o.y = r.y + r.h - b.h;
    }
    let (min, max) = limits(m, this);
    let o = clamp(o, min, max);
    if animated {
        let now = m.now_seconds();
        let from = offset(m, this);
        data(m, this).animating_to = Some((from, now, o, 0.3));
        if !m.fw.uikit.scrolling.contains(&this) {
            objc::retain(m, this);
            m.fw.uikit.scrolling.push(this);
        }
    } else {
        set_offset(m, this, o);
    }
}

fn content_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let s = data(m, this).content;
    m.ret_struct(dest, s);
}

fn set_content_size(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Size) = m.args();
    data(m, this).content = s;
}

fn content_inset(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let i = data(m, this).inset;
    m.ret_words(dest, &[i[0].to_bits(), i[1].to_bits(), i[2].to_bits(), i[3].to_bits()]);
}

fn set_content_inset(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    data(m, this).inset = [t, l, b, r];
}

macro_rules! scroll_bool {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = data(m, this).$field;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            data(m, this).$field = v;
        }
    };
}

scroll_bool!(scroll_enabled, set_scroll_enabled, enabled);
scroll_bool!(paging_enabled, set_paging_enabled, paging);
scroll_bool!(bounces, set_bounces, bounces);

fn deceleration_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).rate;
    m.ret_f32(r);
}

fn set_deceleration_rate(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    data(m, this).rate = v;
}
scroll_bool!(shows_h, set_shows_h, shows_h);
scroll_bool!(shows_v, set_shows_v, shows_v);
scroll_bool!(direction_lock, set_direction_lock, direction_lock);
scroll_bool!(scrolls_to_top, set_scrolls_to_top, scrolls_to_top);
scroll_bool!(delays, set_delays, delays);
scroll_bool!(cancels, set_cancels, cancels);

fn always_bounce(m: &mut Machine) {
    let (_this, _sel, _v): (Id, Sel, bool) = m.args();
}

fn is_dragging(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).dragging;
    m.ret_bool(r);
}

fn is_tracking(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).tracking;
    m.ret_bool(r);
}

fn is_decelerating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).decelerating;
    m.ret_bool(r);
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    data(m, this).delegate = d;
}

macro_rules! scroll_float {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = data(m, this).$field;
            m.ret_f32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f32) = m.args();
            data(m, this).$field = v;
        }
    };
}

fn zoom_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).zoom;
    m.ret_f32(r);
}

scroll_float!(min_zoom, set_min_zoom, min_zoom);
scroll_float!(max_zoom, set_max_zoom, max_zoom);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ScrollPan(Id);

fn pan_allows(m: &Machine, v: Id) -> bool {
    ext_get::<ScrollPan>(m, v).is_none_or(|p| super::gesture::allows_tracking(m, p.0))
}

fn pan_gesture_recognizer(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let mut g = ext_get::<ScrollPan>(m, this).map(|p| p.0).unwrap_or(NIL);
    if g == NIL {
        g = super::gesture::new_recognizer(m, "UIPanGestureRecognizer", NIL, "", false);
        msg(m, this, "addGestureRecognizer:", &[g]);
        ext::<ScrollPan>(m, this).0 = g;
    }
    m.ret_u32(g);
}

fn zooming_view(m: &mut Machine, v: Id) -> Id {
    let d = data(m, v).delegate;
    if d != NIL && responds_to(m, d, "viewForZoomingInScrollView:") {
        msg(m, d, "viewForZoomingInScrollView:", &[v])
    } else {
        NIL
    }
}

fn clamp_zoom(m: &mut Machine, v: Id, scale: f32) -> f32 {
    let d = data(m, v);
    let (lo, hi) = (d.min_zoom, d.max_zoom.max(d.min_zoom));
    if scale.is_nan() {
        lo
    } else {
        scale.clamp(lo, hi)
    }
}

pub fn apply_zoom(m: &mut Machine, v: Id, scale: f32) -> Id {
    let z = zooming_view(m, v);
    if z == NIL || m.objc.host::<ViewData>(z).is_none() {
        return NIL;
    }
    let s = clamp_zoom(m, v, scale);
    data(m, v).zoom = s;
    let zb = bounds_of(m, z);
    let origin = super::view::frame_of(m, z);
    let center = Point { x: origin.x + zb.w * s / 2.0, y: origin.y + zb.h * s / 2.0 };
    set_geometry(m, z, zb, center, Affine::scale(s, s));
    data(m, v).content = Size { w: zb.w * s, h: zb.h * s };
    let (min, max) = limits(m, v);
    let off = offset(m, v);
    set_offset(m, v, clamp(off, min, max));
    delegate_call(m, v, "scrollViewDidZoom:", &[]);
    z
}

fn end_zooming(m: &mut Machine, v: Id, z: Id) {
    let s = data(m, v).zoom;
    delegate_call(m, v, "scrollViewDidEndZooming:withView:atScale:", &[z, s.to_bits()]);
}

fn set_zoom_scale_plain(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    if apply_zoom(m, this, v) == NIL {
        set_zoom_scale_stored_value(m, this, v);
    }
}

fn set_zoom_scale_stored_value(m: &mut Machine, v: Id, scale: f32) {
    let s = clamp_zoom(m, v, scale);
    data(m, v).zoom = s;
}

fn set_zoom_scale_animated(m: &mut Machine) {
    let (this, _sel, v, animated): (Id, Sel, f32, bool) = m.args();
    let z = apply_zoom(m, this, v);
    if z == NIL {
        set_zoom_scale_stored_value(m, this, v);
    } else if animated {
        end_zooming(m, this, z);
    }
}

fn zoom_to_rect(m: &mut Machine) {
    let (this, _sel, r, animated): (Id, Sel, Rect, bool) = m.args();
    let b = bounds_of(m, this);
    let wanted = (b.w / r.w).min(b.h / r.h);
    let z = apply_zoom(m, this, wanted);
    if z == NIL {
        return;
    }
    let s = data(m, this).zoom;
    let zb = bounds_of(m, z);
    let origin = super::view::frame_of(m, z);
    let mid = Point { x: origin.x + (r.x + r.w / 2.0 - zb.x) * s, y: origin.y + (r.y + r.h / 2.0 - zb.y) * s };
    let (min, max) = limits(m, this);
    let target = clamp(Point { x: mid.x - b.w / 2.0, y: mid.y - b.h / 2.0 }, min, max);
    set_offset(m, this, target);
    if animated {
        end_zooming(m, this, z);
    }
}

fn flash_indicators(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = call_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    if r != NIL {
        data(m, r);
        if let Some(d) = m.objc.host_mut::<ViewData>(r) {
            d.clips = true;
        }
    }
    m.ret_u32(r);
}

pub fn decode_scroll(m: &mut Machine, this: Id, c: Id) {
    let size = coder::decode_size(m, c, "UIContentSize");
    let d = data(m, this);
    d.content = size;
    let paging = coder::decode_bool(m, c, "UIPagingEnabled");
    let disabled = coder::decode_bool(m, c, "UIScrollDisabled");
    let d = data(m, this);
    d.paging = paging;
    d.enabled = !disabled;
}

fn init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    super::nib::decode_view(m, this, c);
    decode_scroll(m, this, c);
    m.ret_u32(this);
}

pub fn call_view(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ext_take::<ScrollData>(m, this);
    if let Some(p) = ext_take::<ScrollPan>(m, this) {
        objc::release(m, p.0);
    }
    call_view(m, this, "dealloc", &[]);
}

pub const METHODS: &[(&str, crate::HostFn)] = &[
    ("initWithFrame:", init_with_frame),
    ("initWithCoder:", init_with_coder),
    ("contentOffset", content_offset),
    ("setContentOffset:", set_content_offset),
    ("setContentOffset:animated:", set_content_offset_animated),
    ("scrollRectToVisible:animated:", scroll_rect_to_visible),
    ("contentSize", content_size),
    ("setContentSize:", set_content_size),
    ("contentInset", content_inset),
    ("setContentInset:", set_content_inset),
    ("isScrollEnabled", scroll_enabled),
    ("setScrollEnabled:", set_scroll_enabled),
    ("isPagingEnabled", paging_enabled),
    ("setPagingEnabled:", set_paging_enabled),
    ("bounces", bounces),
    ("setBounces:", set_bounces),
    ("decelerationRate", deceleration_rate),
    ("setDecelerationRate:", set_deceleration_rate),
    ("setAlwaysBounceVertical:", always_bounce),
    ("setAlwaysBounceHorizontal:", always_bounce),
    ("showsHorizontalScrollIndicator", shows_h),
    ("setShowsHorizontalScrollIndicator:", set_shows_h),
    ("showsVerticalScrollIndicator", shows_v),
    ("setShowsVerticalScrollIndicator:", set_shows_v),
    ("indicatorStyle", indicator_style),
    ("setIndicatorStyle:", set_indicator_style),
    ("isDirectionalLockEnabled", direction_lock),
    ("setDirectionalLockEnabled:", set_direction_lock),
    ("scrollsToTop", scrolls_to_top),
    ("setScrollsToTop:", set_scrolls_to_top),
    ("delaysContentTouches", delays),
    ("setDelaysContentTouches:", set_delays),
    ("canCancelContentTouches", cancels),
    ("setCanCancelContentTouches:", set_cancels),
    ("isDragging", is_dragging),
    ("isTracking", is_tracking),
    ("isDecelerating", is_decelerating),
    ("delegate", delegate),
    ("setDelegate:", set_delegate),
    ("zoomScale", zoom_scale),
    ("setZoomScale:", set_zoom_scale_plain),
    ("setZoomScale:animated:", set_zoom_scale_animated),
    ("zoomToRect:animated:", zoom_to_rect),
    ("panGestureRecognizer", pan_gesture_recognizer),
    ("minimumZoomScale", min_zoom),
    ("setMinimumZoomScale:", set_min_zoom),
    ("maximumZoomScale", max_zoom),
    ("setMaximumZoomScale:", set_max_zoom),
    ("flashScrollIndicators", flash_indicators),
    ("touchesBegan:withEvent:", touches_began),
    ("touchesMoved:withEvent:", touches_moved),
    ("touchesEnded:withEvent:", touches_ended),
    ("touchesCancelled:withEvent:", touches_ended),
    ("dealloc", dealloc),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate { name: "UIScrollView", superclass: Some("UIView"), class_methods: &[], instance_methods: METHODS }];

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct IndicatorInsets([f32; 4]);

fn set_indicator_insets(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    super::ext::<IndicatorInsets>(m, this).0 = [t, l, b, r];
}

fn indicator_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = super::ext_get::<IndicatorInsets>(m, this).copied().unwrap_or_default().0;
    for (i, f) in v.iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * i as u32, *f);
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIScrollView",
        class_methods: &[],
        instance_methods: &[
            ("setScrollIndicatorInsets:", set_indicator_insets),
            ("scrollIndicatorInsets", indicator_insets),
            ("bouncesZoom", bounces_zoom),
            ("setBouncesZoom:", set_bounces_zoom),
            ("keyboardDismissMode", keyboard_dismiss_mode),
            ("setKeyboardDismissMode:", set_keyboard_dismiss_mode),
            ("contentInsetAdjustmentBehavior", inset_adjustment),
            ("setContentInsetAdjustmentBehavior:", set_inset_adjustment),
        ],
    },
];

#[derive(serde::Serialize, serde::Deserialize)]
struct ScrollExtras {
    bounces_zoom: bool,
    keyboard_dismiss: i32,
    inset_adjustment: i32,
}

impl Default for ScrollExtras {
    fn default() -> Self {
        ScrollExtras { bounces_zoom: true, keyboard_dismiss: 0, inset_adjustment: 0 }
    }
}

fn extras(m: &mut Machine, v: Id) -> &mut ScrollExtras {
    ext::<ScrollExtras>(m, v)
}

fn dismiss_keyboard_on_drag(m: &mut Machine, v: Id) {
    if ext_get::<ScrollExtras>(m, v).map(|e| e.keyboard_dismiss).unwrap_or(0) == 0 {
        return;
    }
    let responder = m.fw.uikit.first_responder;
    if responder != NIL {
        msg(m, responder, "resignFirstResponder", &[]);
    }
}

fn bounces_zoom(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = extras(m, this).bounces_zoom;
    m.ret_bool(r);
}

fn set_bounces_zoom(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    extras(m, this).bounces_zoom = v;
}

fn keyboard_dismiss_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = extras(m, this).keyboard_dismiss;
    m.ret_i32(r);
}

fn set_keyboard_dismiss_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    extras(m, this).keyboard_dismiss = v;
}

fn inset_adjustment(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = extras(m, this).inset_adjustment;
    m.ret_i32(r);
}

fn set_inset_adjustment(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    extras(m, this).inset_adjustment = v;
}



#[derive(Default, serde::Serialize, serde::Deserialize)]
struct IndicatorStyle(i32);

fn indicator_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<IndicatorStyle>(m, this).map(|s| s.0).unwrap_or(0);
    m.ret_i32(r);
}

fn set_indicator_style(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    ext::<IndicatorStyle>(m, this).0 = v;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_rate_glides_shorter_and_quicker() {
        let normal = glide_distance(NORMAL_RATE, 1000.0);
        let fast = glide_distance(0.99, 1000.0);
        assert!((normal - 499.0).abs() < 0.5);
        assert!((fast - 99.0).abs() < 0.5);
        assert!(glide_duration(0.99, 1000.0) < glide_duration(NORMAL_RATE, 1000.0));
        assert_eq!(glide_distance(NORMAL_RATE, -1000.0), -normal);
    }

    #[test]
    fn zoom_to_rect_scales_the_zooming_view_and_centres_the_rect() {
        let mut b = crate::testbench::Bench::new();
        let content = b.class_msg("UIView", "alloc", &[]);
        let content = b.msg(content, "initWithFrame:", &[0, 0, 200f32.to_bits(), 100f32.to_bits()]);
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchZoomDelegate");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let give = crate::libc::thumb_code(&mut b.m, &[0x4800, 0x4770, content as u16, (content >> 16) as u16]);
        let s = objc::sel(&mut b.m, "viewForZoomingInScrollView:");
        let t = b.cstr("@12@0:4@8");
        b.call_u32("_class_addMethod", &[cls, s, give, t]);
        b.call_u32("_objc_registerClassPair", &[cls]);
        let delegate = b.class_msg("BenchZoomDelegate", "new", &[]);
        let sv = b.class_msg("UIScrollView", "alloc", &[]);
        let sv = b.msg(sv, "initWithFrame:", &[0, 0, 100f32.to_bits(), 100f32.to_bits()]);
        b.msg(sv, "addSubview:", &[content]);
        b.msg(sv, "setDelegate:", &[delegate]);
        b.msg(sv, "setMaximumZoomScale:", &[4f32.to_bits()]);
        b.msg(sv, "zoomToRect:animated:", &[100f32.to_bits(), 25f32.to_bits(), 50f32.to_bits(), 50f32.to_bits(), 0]);
        assert_eq!(data(&mut b.m, sv).zoom, 2.0);
        assert_eq!(data(&mut b.m, sv).content, Size { w: 400.0, h: 200.0 });
        assert_eq!(crate::uikit::view::frame_of(&b.m, content), Rect::new(0.0, 0.0, 400.0, 200.0));
        assert_eq!(offset(&b.m, sv), Point { x: 200.0, y: 50.0 });
        b.msg(sv, "setZoomScale:", &[10f32.to_bits()]);
        assert_eq!(data(&mut b.m, sv).zoom, 4.0);
        b.msg(sv, "setZoomScale:", &[1f32.to_bits()]);
        assert_eq!(data(&mut b.m, sv).content, Size { w: 200.0, h: 100.0 });
        assert_eq!(offset(&b.m, sv), Point { x: 100.0, y: 0.0 });
    }

    #[test]
    fn a_disabled_pan_recognizer_stops_dragging() {
        let mut b = crate::testbench::Bench::new();
        let sv = b.class_msg("UIScrollView", "alloc", &[]);
        let sv = b.msg(sv, "initWithFrame:", &[0, 0, 100f32.to_bits(), 100f32.to_bits()]);
        b.msg(sv, "setContentSize:", &[300f32.to_bits(), 300f32.to_bits()]);
        let pan = b.msg(sv, "panGestureRecognizer", &[]);
        assert_eq!(b.msg(sv, "panGestureRecognizer", &[]), pan);
        assert_eq!(b.msg(pan, "view", &[]), sv);
        assert_eq!(b.msg(pan, "cancelsTouchesInView", &[]) & 0xff, 0);
        begin_drag(&mut b.m, sv, Point { x: 50.0, y: 50.0 });
        assert!(drag_to(&mut b.m, sv, Point { x: 20.0, y: 50.0 }));
        end_drag(&mut b.m, sv);
        b.msg(pan, "setEnabled:", &[0]);
        begin_drag(&mut b.m, sv, Point { x: 50.0, y: 50.0 });
        assert!(!drag_to(&mut b.m, sv, Point { x: 20.0, y: 50.0 }));
    }
}
