use super::geometry::Rect;
use appemulon_cpu::GuestPtr;
use crate::foundation::string::{new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_send, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;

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

macro_rules! named_color {
    ($name:ident, $r:expr, $g:expr, $b:expr, $a:expr) => {
        fn $name(m: &mut Machine) {
            let (cls, _sel): (Class, Sel) = m.args();
            let o = make_color(m, cls, ColorData { r: $r, g: $g, b: $b, a: $a });
            m.ret_u32(o);
        }
    };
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

#[derive(serde::Serialize, serde::Deserialize)]
pub struct FontData {
    pub size: f32,
    pub bold: bool,
    pub name: String,
}

fn make_font(m: &mut Machine, cls: Class, size: f32, bold: bool, name: &str) -> Id {
    let key = (cls, name.to_string(), size.to_bits(), bold);
    if let Some(f) = m.fw.uikit.font_cache.get(&key) {
        return *f;
    }
    let o = alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    m.objc.set_host(o, FontData { size, bold, name: name.to_string() });
    m.fw.uikit.font_cache.insert(key, o);
    o
}

fn font_with_size(m: &mut Machine) {
    let (this, _sel, size): (Id, Sel, f32) = m.args();
    let (bold, name) = m.objc.host::<FontData>(this).map(|f| (f.bold, f.name.clone())).unwrap_or((false, "Helvetica".to_string()));
    let cls = objc::isa(m, this);
    let r = make_font(m, cls, size, bold, &name);
    m.ret_u32(r);
}

fn system_font(m: &mut Machine) {
    let (cls, _sel, size): (Class, Sel, f32) = m.args();
    let r = make_font(m, cls, size, false, "Helvetica");
    m.ret_u32(r);
}

fn bold_system_font(m: &mut Machine) {
    let (cls, _sel, size): (Class, Sel, f32) = m.args();
    let r = make_font(m, cls, size, true, "Helvetica-Bold");
    m.ret_u32(r);
}

fn font_with_name(m: &mut Machine) {
    let (cls, _sel, name, size): (Class, Sel, Id, f32) = m.args();
    let n = to_rust(m, name);
    let bold = n.contains("Bold");
    let r = make_font(m, cls, size, bold, &n);
    m.ret_u32(r);
}

pub fn font_metrics(m: &Machine, font: Id) -> (f32, bool) {
    m.objc.host::<FontData>(font).map(|f| (f.size, f.bold)).unwrap_or((12.0, false))
}

fn font_point_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FontData>(this).map(|f| f.size).unwrap_or(12.0);
    m.ret_f32(r);
}

fn font_line_height(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FontData>(this).map(|f| (f.size * 1.2).ceil()).unwrap_or(14.0);
    m.ret_f32(r);
}

fn font_ascender(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FontData>(this).map(|f| f.size * 0.77).unwrap_or(9.0);
    m.ret_f32(r);
}

fn font_descender(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FontData>(this).map(|f| -f.size * 0.23).unwrap_or(-3.0);
    m.ret_f32(r);
}

fn font_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = m.objc.host::<FontData>(this).map(|f| f.name.clone()).unwrap_or_default();
    let r = new_autoreleased(m, &n);
    m.ret_u32(r);
}

fn current_device(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.uikit.device == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.uikit.device = o;
    }
    let r = m.fw.uikit.device;
    m.ret_u32(r);
}

macro_rules! device_string {
    ($name:ident, $value:expr) => {
        fn $name(m: &mut Machine) {
            let r = crate::foundation::string::get_or_constant(m, $value);
            m.ret_u32(r);
        }
    };
}

device_string!(device_model, super::device_model());
device_string!(device_name, super::device_model());
device_string!(device_system_name, "iPhone OS");
device_string!(device_system_version, super::SYSTEM_VERSION);
device_string!(device_unique_identifier, "2b6f0cc904d137be2e1730235f5664094b831186");

fn device_idiom(m: &mut Machine) {
    m.ret_i32(if super::device() == super::Device::IPad { 1 } else { 0 });
}

fn device_orientation(m: &mut Machine) {
    let r = m.fw.uikit.device_orientation;
    m.ret_i32(r);
}

fn device_multitasking(m: &mut Machine) {
    m.ret_bool(true);
}

fn device_begin_orientation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.uikit.orientation_notifications += 1;
    if m.fw.uikit.orientation_notifications == 1 {
        let name = crate::foundation::string::get_or_constant(m, "UIDeviceOrientationDidChangeNotification");
        let note = crate::foundation::notification::new_notification(m, name, this, NIL);
        let center = objc::msg_class(m, "NSNotificationCenter", "defaultCenter", &[]);
        crate::foundation::runloop::send_later(m, center, "postNotification:", &[note], &[note]);
    }
}

fn device_end_orientation(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.fw.uikit.orientation_notifications = m.fw.uikit.orientation_notifications.saturating_sub(1);
}

fn device_generating_orientation(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.orientation_notifications > 0;
    m.ret_bool(r);
}

fn device_battery_level(m: &mut Machine) {
    m.ret_f32(1.0);
}

fn device_battery_state(m: &mut Machine) {
    m.ret_i32(3);
}

fn device_bool_no(m: &mut Machine) {
    m.ret_bool(false);
}

fn device_noop1(m: &mut Machine) {
    let (_this, _sel, _a): (Id, Sel, u32) = m.args();
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AccelerometerData {
    pub delegate: Id,
    pub interval: f64,
    pub next: f64,
}

fn shared_accelerometer(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.uikit.accelerometer == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.objc.set_host(o, AccelerometerData { delegate: NIL, interval: 0.1, next: 0.0 });
        m.fw.uikit.accelerometer = o;
    }
    let r = m.fw.uikit.accelerometer;
    m.ret_u32(r);
}

fn accel_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    if let Some(a) = m.objc.host_mut::<AccelerometerData>(this) {
        a.delegate = d;
    }
}

fn accel_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<AccelerometerData>(this).map(|a| a.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn accel_set_interval(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, f64) = m.args();
    if let Some(a) = m.objc.host_mut::<AccelerometerData>(this) {
        a.interval = i.max(0.01);
    }
}

fn accel_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<AccelerometerData>(this).map(|a| a.interval).unwrap_or(0.1);
    m.ret_f64(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AccelerationData {
    x: f64,
    y: f64,
    z: f64,
    t: f64,
}

pub fn deliver_accelerometer(m: &mut Machine) {
    let acc = m.fw.uikit.accelerometer;
    if acc == NIL {
        return;
    }
    let now = m.now_seconds();
    let Some((delegate, interval, next)) = m.objc.host::<AccelerometerData>(acc).map(|a| (a.delegate, a.interval, a.next)) else {
        return;
    };
    if delegate == NIL || now < next || !objc::responds_to(m, delegate, "accelerometer:didAccelerate:") {
        return;
    }
    if let Some(a) = m.objc.host_mut::<AccelerometerData>(acc) {
        a.next = now + interval;
    }
    let cls = objc::class_named(m, "UIAcceleration");
    let o = alloc_object(m, cls);
    let (x, y, z) = crate::frameworks::devices::gravity(m);
    m.objc.set_host(o, AccelerationData { x, y, z, t: now });
    let o = autorelease(m, o);
    msg(m, delegate, "accelerometer:didAccelerate:", &[acc, o]);
}

fn acceleration_component(m: &mut Machine, f: fn(&AccelerationData) -> f64) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<AccelerationData>(this).map(f).unwrap_or(0.0);
    m.ret_f64(r);
}

fn acc_x(m: &mut Machine) {
    acceleration_component(m, |a| a.x)
}
fn acc_y(m: &mut Machine) {
    acceleration_component(m, |a| a.y)
}
fn acc_z(m: &mut Machine) {
    acceleration_component(m, |a| a.z)
}
fn acc_t(m: &mut Machine) {
    acceleration_component(m, |a| a.t)
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DisplayLinkData {
    pub target: Id,
    pub selector: Sel,
    pub frame_interval: i32,
    pub paused: bool,
    pub scheduled: bool,
    pub last: f64,
    pub timestamp: f64,
}

fn display_link_with_target(m: &mut Machine) {
    let (cls, _sel, target, s): (Class, Sel, Id, Sel) = m.args();
    let o = alloc_object(m, cls);
    let target = objc::retain(m, target);
    m.objc.set_host(o, DisplayLinkData { target, selector: s, frame_interval: 1, paused: false, scheduled: false, last: 0.0, timestamp: 0.0 });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn dl_add_to_run_loop(m: &mut Machine) {
    let (this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
    let fresh = m.objc.host_mut::<DisplayLinkData>(this).map(|d| !std::mem::replace(&mut d.scheduled, true)).unwrap_or(false);
    if fresh {
        objc::retain(m, this);
        m.fw.uikit.display_links.push(this);
    }
}

fn dl_remove(m: &mut Machine, this: Id) {
    let was = m.objc.host_mut::<DisplayLinkData>(this).map(|d| std::mem::replace(&mut d.scheduled, false)).unwrap_or(false);
    if was {
        m.fw.uikit.display_links.retain(|x| *x != this);
        objc::release(m, this);
    }
}

fn dl_remove_from_run_loop(m: &mut Machine) {
    let (this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
    dl_remove(m, this);
}

fn dl_invalidate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let target = m.objc.host_mut::<DisplayLinkData>(this).map(|d| std::mem::replace(&mut d.target, NIL));
    dl_remove(m, this);
    if let Some(t) = target {
        objc::release(m, t);
    }
}

fn dl_set_frame_interval(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, i32) = m.args();
    if let Some(d) = m.objc.host_mut::<DisplayLinkData>(this) {
        d.frame_interval = n.max(1);
    }
}

fn dl_frame_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DisplayLinkData>(this).map(|d| d.frame_interval).unwrap_or(1);
    m.ret_i32(r);
}

fn dl_set_paused(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, bool) = m.args();
    if let Some(d) = m.objc.host_mut::<DisplayLinkData>(this) {
        d.paused = p;
    }
}

fn dl_is_paused(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DisplayLinkData>(this).is_some_and(|d| d.paused);
    m.ret_bool(r);
}

fn dl_timestamp(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DisplayLinkData>(this).map(|d| d.timestamp).unwrap_or(0.0);
    m.ret_f64(r);
}

fn dl_duration(m: &mut Machine) {
    m.ret_f64(1.0 / 60.0);
}

fn dl_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(t) = m.objc.host::<DisplayLinkData>(this).map(|d| d.target) {
        objc::release(m, t);
    }
    free_object(m, this);
}

pub fn fire_display_links(m: &mut Machine) {
    let links = m.fw.uikit.display_links.clone();
    let now = m.now_seconds();
    for l in links {
        let Some((target, s, interval, paused, last)) = m
            .objc
            .host::<DisplayLinkData>(l)
            .map(|d| (d.target, d.selector, d.frame_interval, d.paused, d.last))
        else {
            continue;
        };
        let period = interval as f64 / 60.0;
        if paused || target == NIL || now - last < period - 0.002 {
            continue;
        }
        if let Some(d) = m.objc.host_mut::<DisplayLinkData>(l) {
            d.last = if now - last > period * 3.0 { now } else { last + period };
            d.timestamp = now;
        }
        objc::retain(m, l);
        msg_send(m, target, s, &[l]);
        objc::release(m, l);
    }
}

pub fn next_display_link_time(m: &Machine) -> Option<f64> {
    m.fw
        .uikit
        .display_links
        .iter()
        .filter_map(|l| m.objc.host::<DisplayLinkData>(*l))
        .filter(|d| !d.paused && d.target != NIL)
        .map(|d| d.last + d.frame_interval as f64 / 60.0)
        .fold(None, |a: Option<f64>, b| Some(a.map_or(b, |x| x.min(b))))
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PasteboardData {
    pub name: Id,
    pub items: Vec<(Id, Id)>,
}

fn pasteboard_with_name(m: &mut Machine) {
    let (cls, _sel, name, create): (Class, Sel, Id, bool) = m.args();
    let n = to_rust(m, name);
    if let Some(p) = m.fw.uikit.pasteboards.get(&n) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    if !create {
        m.ret_u32(0);
        return;
    }
    let o = alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    let name = objc::msg(m, name, "copy", &[]);
    m.objc.set_host(o, PasteboardData { name, items: Vec::new() });
    m.fw.uikit.pasteboards.insert(n, o);
    m.ret_u32(o);
}

fn general_pasteboard(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let name = crate::foundation::string::get_or_constant(m, "com.apple.UIKit.pboard.general");
    let n = "com.apple.UIKit.pboard.general".to_string();
    if let Some(p) = m.fw.uikit.pasteboards.get(&n) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    let o = alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    m.objc.set_host(o, PasteboardData { name, items: Vec::new() });
    m.fw.uikit.pasteboards.insert(n, o);
    m.ret_u32(o);
}

fn pasteboard_set_data(m: &mut Machine) {
    let (this, _sel, data, ty): (Id, Sel, Id, Id) = m.args();
    let data = objc::msg(m, data, "copy", &[]);
    let ty = objc::msg(m, ty, "copy", &[]);
    let old = m.objc.host_mut::<PasteboardData>(this).map(|p| std::mem::replace(&mut p.items, vec![(ty, data)]));
    for (a, b) in old.unwrap_or_default() {
        objc::release(m, a);
        objc::release(m, b);
    }
}

fn pasteboard_data_for_type(m: &mut Machine) {
    let (this, _sel, ty): (Id, Sel, Id) = m.args();
    let items = m.objc.host::<PasteboardData>(this).map(|p| p.items.clone()).unwrap_or_default();
    for (t, d) in items {
        if crate::foundation::util::obj_equal(m, t, ty) {
            m.ret_u32(d);
            return;
        }
    }
    m.ret_u32(0);
}

fn pasteboard_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host::<PasteboardData>(this).map(|p| p.items.clone()).unwrap_or_default();
    for (t, d) in items {
        let ts = to_rust(m, t);
        if ts == "public.utf8-plain-text" || ts == "public.text" {
            let r = if objc::is_kind_of(m, d, "NSString") {
                d
            } else {
                let b = crate::foundation::data::bytes_of(m, d);
                new_autoreleased(m, &String::from_utf8_lossy(&b))
            };
            m.ret_u32(r);
            return;
        }
    }
    m.ret_u32(0);
}

fn pasteboard_set_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let ty = crate::foundation::string::get_or_constant(m, "public.utf8-plain-text");
    let s = objc::msg(m, s, "copy", &[]);
    let old = m.objc.host_mut::<PasteboardData>(this).map(|p| std::mem::replace(&mut p.items, vec![(ty, s)]));
    for (_a, b) in old.unwrap_or_default() {
        objc::release(m, b);
    }
}

fn pasteboard_set_items(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let mut items = Vec::new();
    for d in crate::foundation::array::items_of(m, arr) {
        for (k, v) in crate::foundation::dictionary::entries(m, d) {
            let k = objc::msg(m, k, "copy", &[]);
            let v = objc::msg(m, v, "copy", &[]);
            items.push((k, v));
        }
    }
    let old = m.objc.host_mut::<PasteboardData>(this).map(|p| std::mem::replace(&mut p.items, items));
    for (a, b) in old.unwrap_or_default() {
        objc::release(m, a);
        objc::release(m, b);
    }
}

fn pasteboard_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host::<PasteboardData>(this).map(|p| p.items.clone()).unwrap_or_default();
    let r = if items.is_empty() {
        crate::foundation::array::new_array_autoreleased(m, &[])
    } else {
        let d = crate::foundation::dictionary::new_dict(m, &items);
        let a = crate::foundation::array::new_array_autoreleased(m, &[d]);
        objc::release(m, d);
        a
    };
    m.ret_u32(r);
}

fn pasteboard_set_persistent(m: &mut Machine) {
    let (_this, _sel, _p): (Id, Sel, bool) = m.args();
}

fn pasteboard_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PasteboardData>(this).map(|p| p.name).unwrap_or(NIL);
    m.ret_u32(r);
}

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

fn control_touches_began(m: &mut Machine) {
    let (this, _sel, _touches, event): (Id, Sel, Id, Id) = m.args();
    control_data(m, this).highlighted = true;
    super::view::set_needs_display(m, this);
    send_actions(m, this, 1, event);
}

fn control_touches_ended(m: &mut Machine) {
    let (this, _sel, touches, event): (Id, Sel, Id, Id) = m.args();
    control_data(m, this).highlighted = false;
    super::view::set_needs_display(m, this);
    let t = crate::foundation::set::items_of(m, touches).first().copied().unwrap_or(NIL);
    let inside = if t != NIL {
        let p_ptr = m.heap.alloc(8);
        let s = objc::sel(m, "locationInView:");
        objc::msg_send_stret(m, p_ptr, t, s, &[this]);
        let x = m.mem().read_f32(p_ptr);
        let y = m.mem().read_f32(p_ptr + 4);
        m.heap.free(p_ptr);
        super::view::bounds_of(m, this).contains(super::geometry::Point { x, y })
    } else {
        false
    };
    send_actions(m, this, if inside { 1 << 6 } else { 1 << 7 }, event);
}

fn control_touches_moved(m: &mut Machine) {
    let (_this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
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
    let text = if title != NIL { to_rust(m, title) } else { String::new() };
    let font = if label != NIL { label_font_of(m, label) } else { NIL };
    let font = if font == NIL { bold_font(m, 15.0) } else { font };
    let ts = if text.is_empty() { super::geometry::Size::default() } else { super::strings::text_size(m, &text, font) };
    let total = iw + ts.w;
    let lay = super::more::button_layout(m, this);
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
    if img != NIL {
        let s = objc::sel(m, "drawInRect:blendMode:alpha:");
        let y = place(ih);
        msg_send(m, img, s, &[x0.to_bits(), y.to_bits(), iw.to_bits(), ih.to_bits(), 0, fade.to_bits()]);
    }
    if !text.is_empty() {
        let c = if tcolor != NIL { color_of(m, tcolor) } else { default_title_color(ty, highlighted) };
        let r = Rect::new(x0 + iw, place(ts.h), ts.w + 1.0, ts.h);
        let shadow = state_pick(&lay.shadow_colors, state);
        if shadow != NIL {
            let off = if label != NIL { super::misc::label_shadow_offset(m, label) } else { (0.0, 0.0) };
            let sc = color_of(m, shadow);
            crate::frameworks::cg::set_fill_rgba(m, ctx, [sc.r, sc.g, sc.b, sc.a * fade]);
            let sr = Rect::new(r.x + off.0, r.y + off.1, r.w, r.h);
            super::strings::draw_text_block(m, ctx, &text, font, sr, 0, 1, true);
        }
        crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a * fade]);
        super::strings::draw_text_block(m, ctx, &text, font, r, 0, 1, true);
    }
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
        crate::foundation::util::release_all(m, &all);
    }
    let s = objc::sel(m, "dealloc");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct LabelData {
    pub text: Id,
    pub font: Id,
    pub color: Id,
    pub alignment: i32,
    pub lines: i32,
    pub highlighted: bool,
    pub highlighted_color: Id,
    pub shadow_color: Id,
    pub shadow_offset: (f32, f32),
    pub adjusts: bool,
    pub min_font: f32,
}

pub fn label_shadow_offset(m: &mut Machine, l: Id) -> (f32, f32) {
    label(m, l).shadow_offset
}

fn label(m: &mut Machine, this: Id) -> &mut LabelData {
    if !m.fw.uikit.label_data.contains_key(&this) {
        m.fw.uikit.label_data.insert(this, LabelData { text: NIL, font: NIL, color: NIL, alignment: 0, lines: 1, highlighted: false, highlighted_color: NIL, shadow_color: NIL, shadow_offset: (0.0, -1.0), adjusts: false, min_font: 0.0 });
    }
    m.fw.uikit.label_data.get_mut(&this).expect("label")
}

macro_rules! label_obj_prop {
    ($get:ident, $set:ident, $field:ident, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = label(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if $copy { objc::msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
            let old = std::mem::replace(&mut label(m, this).$field, v);
            objc::release(m, old);
            super::view::set_needs_display(m, this);
        }
    };
}

label_obj_prop!(label_text, label_set_text, text, true);
label_obj_prop!(label_font, label_set_font, font, false);
fn label_set_color(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut label(m, this).color, v);
    objc::release(m, old);
    super::view::set_needs_display(m, this);
}

fn label_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if label(m, this).color == NIL {
        let black = new_color(m, ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 });
        label(m, this).color = black;
    }
    let r = label(m, this).color;
    m.ret_u32(r);
}

fn label_set_alignment(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    label(m, this).alignment = v;
    super::view::set_needs_display(m, this);
}

fn label_set_lines(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    label(m, this).lines = v;
    super::view::set_needs_display(m, this);
}

fn label_set_highlighted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    label(m, this).highlighted = v;
    super::view::set_needs_display(m, this);
}

fn label_is_highlighted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).highlighted;
    m.ret_bool(r);
}

fn label_set_highlighted_color(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut label(m, this).highlighted_color, c);
    objc::release(m, old);
    super::view::set_needs_display(m, this);
}

fn label_highlighted_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).highlighted_color;
    m.ret_u32(r);
}

fn label_set_shadow_color(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut label(m, this).shadow_color, c);
    objc::release(m, old);
    super::view::set_needs_display(m, this);
}

fn label_shadow_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).shadow_color;
    m.ret_u32(r);
}

fn label_shadow_offset_getter(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = label(m, this).shadow_offset;
    m.mem_mut().write_f32(dest, w);
    m.mem_mut().write_f32(dest + 4, h);
}

fn label_set_shadow_offset(m: &mut Machine) {
    let (this, _sel, w, h): (Id, Sel, f32, f32) = m.args();
    label(m, this).shadow_offset = (w, h);
    super::view::set_needs_display(m, this);
}

fn label_alignment(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).alignment;
    m.ret_i32(r);
}

fn label_lines(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).lines;
    m.ret_i32(r);
}

pub fn set_label_fields(m: &mut Machine, this: Id, text: Id, font: Id, color: Id, align: i32, lines: i32) {
    let d = label(m, this);
    let old = [d.text, d.font, d.color];
    d.text = text;
    d.font = font;
    d.color = color;
    d.alignment = align;
    d.lines = lines;
    crate::foundation::util::release_all(m, &old);
    super::view::set_needs_display(m, this);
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

pub fn label_font_of(m: &mut Machine, l: Id) -> Id {
    label(m, l).font
}

pub fn new_color(m: &mut Machine, c: ColorData) -> Id {
    let cls = objc::class_named(m, "UIColor");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    o
}

fn label_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let s = objc::sel(m, "initWithFrame:");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    let r = objc::call_imp(m, imp, &[this, s, f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]).0;
    if r != NIL {
        label(m, r);
        let white = new_color(m, ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
        if let Some(d) = m.objc.host_mut::<super::view::ViewData>(r) {
            d.background = white;
            d.content_mode = 3;
            d.interaction = false;
        }
    }
    m.ret_u32(r);
}

fn label_draw_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let s = objc::sel(m, "drawTextInRect:");
    msg_send(m, this, s, &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]);
}

fn label_draw_text_in_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    let (text, font, color, align, lines, hl, hl_color, shadow, shadow_off) = {
        let d = label(m, this);
        (d.text, d.font, d.color, d.alignment, d.lines, d.highlighted, d.highlighted_color, d.shadow_color, d.shadow_offset)
    };
    if ctx == NIL || text == NIL {
        return;
    }
    let s = to_rust(m, text);
    let font = fitted_font(m, this, &s, font, r.w);
    if shadow != NIL {
        let sc = color_of(m, shadow);
        crate::frameworks::cg::set_fill_rgba(m, ctx, [sc.r, sc.g, sc.b, sc.a]);
        let sr = Rect::new(r.x + shadow_off.0, r.y + shadow_off.1, r.w, r.h);
        super::strings::draw_text_block(m, ctx, &s, font, sr, align, lines, true);
    }
    let color = if hl && hl_color != NIL { hl_color } else { color };
    let c = if color == NIL { ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 } } else { color_of(m, color) };
    crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
    super::strings::draw_text_block(m, ctx, &s, font, r, align, lines, true);
}

fn label_size_that_fits(m: &mut Machine) {
    let (dest, (this, _sel, _s)): (GuestPtr, (Id, Sel, super::geometry::Size)) = m.args_stret();
    let (text, font) = {
        let d = label(m, this);
        (d.text, d.font)
    };
    let s = if text == NIL { String::new() } else { to_rust(m, text) };
    let mut r = super::strings::text_size(m, &s, font);
    r.w = r.w.ceil();
    r.h = r.h.ceil();
    m.ret_struct(dest, r);
}

fn label_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.fw.uikit.label_data.remove(&this) {
        crate::foundation::util::release_all(m, &[d.text, d.font, d.color, d.highlighted_color, d.shadow_color]);
    }
    let s = objc::sel(m, "dealloc");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

fn label_adjusts(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).adjusts;
    m.ret_bool(r);
}

fn label_set_adjusts(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    label(m, this).adjusts = v;
    super::view::set_needs_display(m, this);
}

fn label_min_font(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).min_font;
    m.ret_f32(r);
}

fn label_set_min_font(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    label(m, this).min_font = v;
    super::view::set_needs_display(m, this);
}

fn fitted_font(m: &mut Machine, this: Id, text: &str, font: Id, width: f32) -> Id {
    let (adjusts, min_font, lines) = {
        let d = label(m, this);
        (d.adjusts, d.min_font, d.lines)
    };
    if !adjusts || lines != 1 || font == NIL {
        return font;
    }
    let w = super::strings::text_size(m, text, font).w;
    if w <= width || w <= 0.0 {
        return font;
    }
    let (size, bold) = font_metrics(m, font);
    let target = (size * width / w).floor().max(min_font).min(size);
    let name = m.objc.host::<FontData>(font).map(|f| f.name.clone()).unwrap_or_else(|| "Helvetica".to_string());
    let cls = objc::isa(m, font);
    make_font(m, cls, target, bold, &name)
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

fn spinner(m: &mut Machine, this: Id) -> &mut SpinnerData {
    if !m.fw.uikit.spinner_data.contains_key(&this) {
        m.fw.uikit.spinner_data.insert(this, SpinnerData { animating: false, hides_when_stopped: true, style: 0, color: NIL });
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

#[derive(serde::Serialize, serde::Deserialize)]
pub struct WebViewData {
    pub delegate: Id,
    pub loading: bool,
    pub inline_media: bool,
    pub media_needs_action: bool,
    pub media_airplay: bool,
    pub scroll: Id,
}

fn webview_scroll_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if webview(m, this).scroll == NIL {
        let b = super::view::bounds_of(m, this);
        let sv = msg(m, objc::class_named(m, "UIScrollView"), "alloc", &[]);
        let sv = msg(m, sv, "initWithFrame:", &[0f32.to_bits(), 0f32.to_bits(), b.w.to_bits(), b.h.to_bits()]);
        msg(m, sv, "setAutoresizingMask:", &[18]);
        super::view::add_subview(m, this, sv);
        objc::release(m, sv);
        webview(m, this).scroll = sv;
    }
    let r = webview(m, this).scroll;
    m.ret_u32(r);
}

fn webview(m: &mut Machine, this: Id) -> &mut WebViewData {
    if !m.fw.uikit.webview_data.contains_key(&this) {
        m.fw.uikit.webview_data.insert(this, WebViewData { delegate: NIL, loading: false, inline_media: false, media_needs_action: true, media_airplay: true, scroll: NIL });
    }
    m.fw.uikit.webview_data.get_mut(&this).expect("webview")
}

fn webview_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    webview(m, this).delegate = d;
}

fn webview_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).delegate;
    m.ret_u32(r);
}

fn webview_load_request(m: &mut Machine) {
    let (this, _sel, req): (Id, Sel, Id) = m.args();
    super::extras::web_remember_request(m, this, req);
    let delegate = webview(m, this).delegate;
    let should = if objc::responds_to(m, delegate, "webView:shouldStartLoadWithRequest:navigationType:") {
        msg(m, delegate, "webView:shouldStartLoadWithRequest:navigationType:", &[this, req, 5]) & 0xff != 0
    } else {
        true
    };
    if !should {
        return;
    }
    webview(m, this).loading = true;
    if objc::responds_to(m, delegate, "webViewDidStartLoad:") {
        msg(m, delegate, "webViewDidStartLoad:", &[this]);
    }
    let s = objc::sel(m, "_appemulonFailLoad:");
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, 0.0);
}

fn webview_load_content(m: &mut Machine, this: Id, base: Id) {
    let delegate = webview(m, this).delegate;
    let url = if base == NIL { crate::foundation::url::new_url(m, "about:blank") } else { base };
    let cls = objc::class_named(m, "NSURLRequest");
    let req = msg(m, cls, "requestWithURL:", &[url]);
    let should = if objc::responds_to(m, delegate, "webView:shouldStartLoadWithRequest:navigationType:") {
        msg(m, delegate, "webView:shouldStartLoadWithRequest:navigationType:", &[this, req, 5]) & 0xff != 0
    } else {
        true
    };
    if !should {
        return;
    }
    webview(m, this).loading = true;
    if objc::responds_to(m, delegate, "webViewDidStartLoad:") {
        msg(m, delegate, "webViewDidStartLoad:", &[this]);
    }
    let s = objc::sel(m, "_appemulonCannotShow:");
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, 0.0);
}

fn webview_load_html(m: &mut Machine) {
    let (this, _sel, _html, base): (Id, Sel, Id, Id) = m.args();
    webview_load_content(m, this, base);
}

fn webview_load_data(m: &mut Machine) {
    let (this, _sel, _data, _mime, _enc, base): (Id, Sel, Id, Id, Id, Id) = m.args();
    webview_load_content(m, this, base);
}

fn webview_cannot_show(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    webview(m, this).loading = false;
    let delegate = webview(m, this).delegate;
    if objc::responds_to(m, delegate, "webView:didFailLoadWithError:") {
        let e = crate::foundation::error::new_error(m, "WebKitErrorDomain", 100, "AppEmulon has no HTML engine, so this content can't be shown.");
        msg(m, delegate, "webView:didFailLoadWithError:", &[this, e]);
    }
}

fn webview_inline_media(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).inline_media;
    m.ret_bool(r);
}

fn webview_set_inline_media(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    webview(m, this).inline_media = v;
}

fn webview_media_needs_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).media_needs_action;
    m.ret_bool(r);
}

fn webview_set_media_needs_action(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    webview(m, this).media_needs_action = v;
}

fn webview_media_airplay(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).media_airplay;
    m.ret_bool(r);
}

fn webview_set_media_airplay(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    webview(m, this).media_airplay = v;
}

fn webview_fail_load(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    webview(m, this).loading = false;
    let delegate = webview(m, this).delegate;
    if objc::responds_to(m, delegate, "webView:didFailLoadWithError:") {
        let e = crate::foundation::error::new_error(m, "NSURLErrorDomain", -1009, "The Internet connection appears to be offline.");
        msg(m, delegate, "webView:didFailLoadWithError:", &[this, e]);
    }
}

fn webview_eval_js(m: &mut Machine) {
    let (_this, _sel, _js): (Id, Sel, Id) = m.args();
    let r = crate::foundation::string::get_or_constant(m, "");
    m.ret_u32(r);
}

fn webview_is_loading(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).loading;
    m.ret_bool(r);
}

fn webview_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    webview(m, this).loading = false;
    let s = objc::sel(m, "_appemulonFailLoad:");
    crate::foundation::runloop::cancel_perform(m, this, Some((s, NIL)));
}

fn webview_noop1(m: &mut Machine) {
    let (_this, _sel, _v): (Id, Sel, u32) = m.args();
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AlertData {
    pub title: Id,
    pub message: Id,
    pub delegate: Id,
    pub buttons: Vec<Id>,
    pub cancel_index: i32,
    pub visible: bool,
}

fn alert(m: &mut Machine, this: Id) -> &mut AlertData {
    if !m.fw.uikit.alert_data.contains_key(&this) {
        m.fw.uikit.alert_data.insert(this, AlertData { title: NIL, message: NIL, delegate: NIL, buttons: Vec::new(), cancel_index: -1, visible: false });
    }
    m.fw.uikit.alert_data.get_mut(&this).expect("alert")
}

fn alert_init(m: &mut Machine) {
    let (this, _sel, title, message, delegate, cancel, mut va): (Id, Sel, Id, Id, Id, Id, crate::abi::VaList) = m.args();
    super::view::init_view(m, this, Rect::new(0.0, 0.0, 284.0, 141.0));
    let title = objc::msg(m, title, "copy", &[]);
    let message = objc::msg(m, message, "copy", &[]);
    let mut buttons = Vec::new();
    let mut cancel_index = -1;
    if cancel != NIL {
        cancel_index = 0;
        buttons.push(objc::msg(m, cancel, "copy", &[]));
    }
    loop {
        let b: Id = va.next(m);
        if b == NIL {
            break;
        }
        buttons.push(objc::msg(m, b, "copy", &[]));
    }
    let d = alert(m, this);
    d.title = title;
    d.message = message;
    d.delegate = delegate;
    d.buttons = buttons;
    d.cancel_index = cancel_index;
    m.ret_u32(this);
}

fn alert_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).title;
    m.ret_u32(r);
}

fn alert_set_title(m: &mut Machine) {
    let (this, _sel, title): (Id, Sel, Id) = m.args();
    let t = if title == NIL { NIL } else { objc::msg(m, title, "copy", &[]) };
    let old = std::mem::replace(&mut alert(m, this).title, t);
    objc::release(m, old);
}

fn alert_message(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).message;
    m.ret_u32(r);
}

fn alert_set_message(m: &mut Machine) {
    let (this, _sel, message): (Id, Sel, Id) = m.args();
    let t = if message == NIL { NIL } else { objc::msg(m, message, "copy", &[]) };
    let old = std::mem::replace(&mut alert(m, this).message, t);
    objc::release(m, old);
}

fn alert_add_button(m: &mut Machine) {
    let (this, _sel, title): (Id, Sel, Id) = m.args();
    let t = objc::msg(m, title, "copy", &[]);
    let d = alert(m, this);
    d.buttons.push(t);
    let r = d.buttons.len() as i32 - 1;
    m.ret_i32(r);
}

fn alert_cancel_index(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).cancel_index;
    m.ret_i32(r);
}

fn alert_set_cancel_index(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, i32) = m.args();
    alert(m, this).cancel_index = i;
}

fn alert_number_of_buttons(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).buttons.len() as i32;
    m.ret_i32(r);
}

fn alert_button_title(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, i32) = m.args();
    let r = alert(m, this).buttons.get(i as usize).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn alert_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    alert(m, this).delegate = d;
}

fn alert_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).delegate;
    m.ret_u32(r);
}

fn alert_show(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if alert(m, this).visible {
        return;
    }
    alert(m, this).visible = true;
    objc::retain(m, this);
    let delegate = alert(m, this).delegate;
    if objc::responds_to(m, delegate, "willPresentAlertView:") {
        msg(m, delegate, "willPresentAlertView:", &[this]);
    }
    if objc::responds_to(m, delegate, "didPresentAlertView:") {
        msg(m, delegate, "didPresentAlertView:", &[this]);
    }
    let title = alert(m, this).title;
    let message = alert(m, this).message;
    let buttons = alert(m, this).buttons.clone();
    let t = to_rust(m, title);
    let msgtxt = to_rust(m, message);
    let labels: Vec<String> = buttons.iter().map(|b| to_rust(m, *b)).collect();
    super::alert_dialog::show(m, this, &t, &msgtxt, &labels);
}

pub fn dismiss_alert(m: &mut Machine, this: Id, index: i32) {
    if !alert(m, this).visible {
        return;
    }
    let delegate = alert(m, this).delegate;
    if index >= 0 && objc::responds_to(m, delegate, "alertView:clickedButtonAtIndex:") {
        msg(m, delegate, "alertView:clickedButtonAtIndex:", &[this, index as u32]);
    }
    if objc::responds_to(m, delegate, "alertView:willDismissWithButtonIndex:") {
        msg(m, delegate, "alertView:willDismissWithButtonIndex:", &[this, index as u32]);
    }
    alert(m, this).visible = false;
    if objc::responds_to(m, delegate, "alertView:didDismissWithButtonIndex:") {
        msg(m, delegate, "alertView:didDismissWithButtonIndex:", &[this, index as u32]);
    }
    objc::release(m, this);
}

fn alert_dismiss(m: &mut Machine) {
    let (this, _sel, index, _animated): (Id, Sel, i32, bool) = m.args();
    let delegate = alert(m, this).delegate;
    if objc::responds_to(m, delegate, "alertView:willDismissWithButtonIndex:") && alert(m, this).visible {
        msg(m, delegate, "alertView:willDismissWithButtonIndex:", &[this, index as u32]);
    }
    if alert(m, this).visible {
        alert(m, this).visible = false;
        super::alert_dialog::remove(m, this);
        if objc::responds_to(m, delegate, "alertView:didDismissWithButtonIndex:") {
            msg(m, delegate, "alertView:didDismissWithButtonIndex:", &[this, index as u32]);
        }
        objc::release(m, this);
    }
}

fn alert_is_visible(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).visible;
    m.ret_bool(r);
}

fn alert_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.fw.uikit.alert_data.remove(&this) {
        let mut all = d.buttons.clone();
        all.push(d.title);
        all.push(d.message);
        crate::foundation::util::release_all(m, &all);
    }
    let s = objc::sel(m, "dealloc");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIColor",
        superclass: Some("NSObject"),
        class_methods: &[
            ("colorWithRed:green:blue:alpha:", color_rgba),
            ("colorWithWhite:alpha:", color_white_alpha),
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
            ("initWithWhite:alpha:", init_color_white),
            ("getRed:green:blue:alpha:", color_get_rgba),
            ("set", color_set_fill),
            ("setFill", color_set_fill),
            ("CGColor", color_cg),
        ],
    },
    ClassTemplate {
        name: "UIFont",
        superclass: Some("NSObject"),
        class_methods: &[
            ("systemFontOfSize:", system_font),
            ("boldSystemFontOfSize:", bold_system_font),
            ("fontWithName:size:", font_with_name),
        ],
        instance_methods: &[
            ("fontWithSize:", font_with_size),
            ("initWithCoder:", super::nib::font_init_with_coder),
            ("pointSize", font_point_size),
            ("lineHeight", font_line_height),
            ("leading", font_line_height),
            ("ascender", font_ascender),
            ("descender", font_descender),
            ("fontName", font_name),
            ("familyName", font_name),
        ],
    },
    ClassTemplate {
        name: "UIDevice",
        superclass: Some("NSObject"),
        class_methods: &[("currentDevice", current_device)],
        instance_methods: &[
            ("model", device_model),
            ("localizedModel", device_model),
            ("name", device_name),
            ("systemName", device_system_name),
            ("systemVersion", device_system_version),
            ("uniqueIdentifier", device_unique_identifier),
            ("userInterfaceIdiom", device_idiom),
            ("orientation", device_orientation),
            ("isMultitaskingSupported", device_multitasking),
            ("beginGeneratingDeviceOrientationNotifications", device_begin_orientation),
            ("endGeneratingDeviceOrientationNotifications", device_end_orientation),
            ("isGeneratingDeviceOrientationNotifications", device_generating_orientation),
            ("batteryLevel", device_battery_level),
            ("batteryState", device_battery_state),
            ("setBatteryMonitoringEnabled:", device_noop1),
            ("isProximityMonitoringEnabled", device_bool_no),
            ("setProximityMonitoringEnabled:", device_noop1),
        ],
    },
    ClassTemplate {
        name: "UIAccelerometer",
        superclass: Some("NSObject"),
        class_methods: &[("sharedAccelerometer", shared_accelerometer)],
        instance_methods: &[
            ("setDelegate:", accel_set_delegate),
            ("delegate", accel_delegate),
            ("setUpdateInterval:", accel_set_interval),
            ("updateInterval", accel_interval),
        ],
    },
    ClassTemplate {
        name: "UIAcceleration",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("x", acc_x), ("y", acc_y), ("z", acc_z), ("timestamp", acc_t)],
    },
    ClassTemplate {
        name: "CADisplayLink",
        superclass: Some("NSObject"),
        class_methods: &[("displayLinkWithTarget:selector:", display_link_with_target)],
        instance_methods: &[
            ("addToRunLoop:forMode:", dl_add_to_run_loop),
            ("removeFromRunLoop:forMode:", dl_remove_from_run_loop),
            ("invalidate", dl_invalidate),
            ("setFrameInterval:", dl_set_frame_interval),
            ("frameInterval", dl_frame_interval),
            ("setPaused:", dl_set_paused),
            ("isPaused", dl_is_paused),
            ("timestamp", dl_timestamp),
            ("duration", dl_duration),
            ("dealloc", dl_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIPasteboard",
        superclass: Some("NSObject"),
        class_methods: &[
            ("pasteboardWithName:create:", pasteboard_with_name),
            ("generalPasteboard", general_pasteboard),
        ],
        instance_methods: &[
            ("setData:forPasteboardType:", pasteboard_set_data),
            ("dataForPasteboardType:", pasteboard_data_for_type),
            ("valueForPasteboardType:", pasteboard_data_for_type),
            ("setValue:forPasteboardType:", pasteboard_set_data),
            ("string", pasteboard_string),
            ("setString:", pasteboard_set_string),
            ("setItems:", pasteboard_set_items),
            ("items", pasteboard_items),
            ("setPersistent:", pasteboard_set_persistent),
            ("name", pasteboard_name),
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
    ClassTemplate {
        name: "UILabel",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithCoder:", super::nib::label_init_with_coder),
            ("text", label_text),
            ("setText:", label_set_text),
            ("font", label_font),
            ("setFont:", label_set_font),
            ("textColor", label_color),
            ("setTextColor:", label_set_color),
            ("initWithFrame:", label_init_with_frame),
            ("setTextAlignment:", label_set_alignment),
            ("textAlignment", label_alignment),
            ("setNumberOfLines:", label_set_lines),
            ("numberOfLines", label_lines),
            ("drawRect:", label_draw_rect),
            ("drawTextInRect:", label_draw_text_in_rect),
            ("sizeThatFits:", label_size_that_fits),
            ("adjustsFontSizeToFitWidth", label_adjusts),
            ("setAdjustsFontSizeToFitWidth:", label_set_adjusts),
            ("minimumFontSize", label_min_font),
            ("setMinimumFontSize:", label_set_min_font),
            ("setShadowColor:", label_set_shadow_color),
            ("shadowColor", label_shadow_color),
            ("setShadowOffset:", label_set_shadow_offset),
            ("shadowOffset", label_shadow_offset_getter),
            ("setHighlighted:", label_set_highlighted),
            ("isHighlighted", label_is_highlighted),
            ("setHighlightedTextColor:", label_set_highlighted_color),
            ("highlightedTextColor", label_highlighted_color),
            ("dealloc", label_dealloc),
        ],
    },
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
    ClassTemplate {
        name: "UIWebView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("setDelegate:", webview_set_delegate),
            ("delegate", webview_delegate),
            ("loadRequest:", webview_load_request),
            ("_appemulonFailLoad:", webview_fail_load),
            ("_appemulonCannotShow:", webview_cannot_show),
            ("loadHTMLString:baseURL:", webview_load_html),
            ("loadData:MIMEType:textEncodingName:baseURL:", webview_load_data),
            ("allowsInlineMediaPlayback", webview_inline_media),
            ("setAllowsInlineMediaPlayback:", webview_set_inline_media),
            ("mediaPlaybackRequiresUserAction", webview_media_needs_action),
            ("setMediaPlaybackRequiresUserAction:", webview_set_media_needs_action),
            ("mediaPlaybackAllowsAirPlay", webview_media_airplay),
            ("setMediaPlaybackAllowsAirPlay:", webview_set_media_airplay),
            ("stringByEvaluatingJavaScriptFromString:", webview_eval_js),
            ("isLoading", webview_is_loading),
            ("scrollView", webview_scroll_view),
            ("stopLoading", webview_stop),
            ("setScalesPageToFit:", webview_noop1),
            ("setDataDetectorTypes:", webview_noop1),
        ],
    },
    ClassTemplate {
        name: "UIAlertView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            (
                "initWithTitle:message:delegate:cancelButtonTitle:otherButtonTitles:",
                alert_init,
            ),
            ("addButtonWithTitle:", alert_add_button),
            ("title", alert_title),
            ("setTitle:", alert_set_title),
            ("message", alert_message),
            ("setMessage:", alert_set_message),
            ("cancelButtonIndex", alert_cancel_index),
            ("setCancelButtonIndex:", alert_set_cancel_index),
            ("numberOfButtons", alert_number_of_buttons),
            ("buttonTitleAtIndex:", alert_button_title),
            ("setDelegate:", alert_set_delegate),
            ("delegate", alert_delegate),
            ("show", alert_show),
            ("dismissWithClickedButtonIndex:animated:", alert_dismiss),
            ("isVisible", alert_is_visible),
            ("dealloc", alert_dealloc),
        ],
    },
];

