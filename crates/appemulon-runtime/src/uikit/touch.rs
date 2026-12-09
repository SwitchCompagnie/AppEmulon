use super::geometry::Point;
use super::view::{from_window, window_of};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

pub const PHASE_BEGAN: i32 = 0;
pub const PHASE_MOVED: i32 = 1;
pub const PHASE_STATIONARY: i32 = 2;
pub const PHASE_ENDED: i32 = 3;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct TouchData {
    pub location: Point,
    pub previous: Point,
    pub phase: i32,
    pub view: Id,
    pub window: Id,
    pub timestamp: f64,
    pub tap_count: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct EventData {
    pub touches: Vec<Id>,
    pub timestamp: f64,
}

fn touch(m: &Machine, t: Id) -> Option<&TouchData> {
    m.objc.host::<TouchData>(t)
}

fn location_in_view(m: &mut Machine) {
    let (dest, (this, _sel, view)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let p = touch(m, this).map(|t| t.location).unwrap_or_default();
    let r = if view == NIL { p } else { from_window(m, view, p) };
    m.ret_struct(dest, r);
}

fn previous_location_in_view(m: &mut Machine) {
    let (dest, (this, _sel, view)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let p = touch(m, this).map(|t| t.previous).unwrap_or_default();
    let r = if view == NIL { p } else { from_window(m, view, p) };
    m.ret_struct(dest, r);
}

fn phase(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = touch(m, this).map(|t| t.phase).unwrap_or(0);
    m.ret_i32(r);
}

fn view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = touch(m, this).map(|t| t.view).unwrap_or(NIL);
    m.ret_u32(r);
}

fn gesture_recognizers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let grs = super::gesture::touch_recognizers(m, this);
    let r = crate::foundation::array::new_array_autoreleased(m, &grs);
    m.ret_u32(r);
}

fn window(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = touch(m, this).map(|t| t.window).unwrap_or(NIL);
    m.ret_u32(r);
}

fn timestamp(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = touch(m, this).map(|t| t.timestamp).unwrap_or(0.0);
    m.ret_f64(r);
}

fn tap_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = touch(m, this).map(|t| t.tap_count).unwrap_or(1);
    m.ret_u32(r);
}

fn touch_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((v, w)) = touch(m, this).map(|t| (t.view, t.window)) {
        objc::release(m, v);
        objc::release(m, w);
    }
    free_object(m, this);
}

fn event_all_touches(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = m.objc.host::<EventData>(this).map(|e| e.touches.clone()).unwrap_or_default();
    let s = crate::foundation::set::new_set(m, &t);
    let r = autorelease(m, s);
    m.ret_u32(r);
}

fn event_touches_for_view(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let t: Vec<Id> = m
        .objc
        .host::<EventData>(this)
        .map(|e| e.touches.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|t| m.objc.host::<TouchData>(*t).is_some_and(|d| d.view == v))
        .collect();
    let s = crate::foundation::set::new_set(m, &t);
    let r = autorelease(m, s);
    m.ret_u32(r);
}

fn event_touches_for_window(m: &mut Machine) {
    let (this, _sel, w): (Id, Sel, Id) = m.args();
    let t: Vec<Id> = m
        .objc
        .host::<EventData>(this)
        .map(|e| e.touches.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|t| m.objc.host::<TouchData>(*t).is_some_and(|d| d.window == w))
        .collect();
    let s = crate::foundation::set::new_set(m, &t);
    let r = autorelease(m, s);
    m.ret_u32(r);
}

fn event_timestamp(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<EventData>(this).map(|e| e.timestamp).unwrap_or(0.0);
    m.ret_f64(r);
}

fn event_type(m: &mut Machine) {
    m.ret_i32(0);
}

fn event_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = m.objc.host::<EventData>(this).map(|e| e.touches.clone()).unwrap_or_default();
    crate::foundation::util::release_all(m, &t);
    free_object(m, this);
}

fn active(m: &Machine, finger: u32) -> Option<Id> {
    m.fw.uikit.active_touches.iter().find(|(f, _)| *f == finger).map(|(_, t)| *t)
}

fn take_active(m: &mut Machine, finger: u32) -> Option<Id> {
    let i = m.fw.uikit.active_touches.iter().position(|(f, _)| *f == finger)?;
    Some(m.fw.uikit.active_touches.remove(i).1)
}

fn view_busy(m: &Machine, view: Id) -> bool {
    let single = super::view::view_data(m, view).is_some_and(|d| !d.multitouch);
    single && m.fw.uikit.active_touches.iter().any(|(_, t)| m.objc.host::<TouchData>(*t).is_some_and(|d| d.view == view))
}

pub fn handle_host_touch(m: &mut Machine, finger: u32, phase: appemulon_host::TouchPhase, nx: f32, ny: f32) {
    if super::alert_dialog::active(m) {
        let (dw, dh) = super::display_size(m);
        if super::alert_dialog::wants_keyboard(m) && super::textinput::keyboard_touch(m, phase, nx * dw, ny * dh) {
            return;
        }
        super::alert_dialog::touch(m, phase, nx, ny);
        return;
    }
    {
        let (dw, dh) = super::display_size(m);
        if super::textinput::keyboard_touch(m, phase, nx * dw, ny * dh) {
            return;
        }
    }
    let (dw, dh) = super::display_size(m);
    let (sx, sy) = super::display_to_screen(m, nx * dw, ny * dh);
    let p = Point { x: sx, y: sy };
    let now = m.now_seconds();
    let win = m.fw.uikit.key_window;
    if win == NIL {
        return;
    }
    let (touch_obj, phase_code) = match phase {
        appemulon_host::TouchPhase::Began => {
            let wp = from_window(m, win, p);
            let target = msg(m, win, "hitTest:withEvent:", &[wp.x.to_bits(), wp.y.to_bits(), NIL]);
            if m.options.trace {
                let mut chain = Vec::new();
                let mut v = target;
                while v != NIL {
                    let f = super::view::frame_of(m, v);
                    chain.push(format!("{}({:.0},{:.0},{:.0},{:.0})", m.objc.class_name(objc::isa(m, v)), f.x, f.y, f.w, f.h));
                    v = super::view::view_data(m, v).map(|d| d.superview).unwrap_or(NIL);
                }
                let name = if chain.is_empty() { "nil".to_string() } else { chain.join(" < ") };
                crate::libc::write_stderr(format!("[trace] touch at ({:.1}, {:.1}) hits {name} {target:#x}
", p.x, p.y).as_bytes());
            }
            if target == NIL {
                return;
            }
            if let Some(old) = take_active(m, finger) {
                objc::release(m, old);
            }
            if view_busy(m, target) {
                return;
            }
            let taps = if now - m.fw.uikit.last_tap_time < 0.35 { m.fw.uikit.last_tap_count + 1 } else { 1 };
            m.fw.uikit.last_tap_time = now;
            m.fw.uikit.last_tap_count = taps;
            let cls = objc::class_named(m, "UITouch");
            let t = alloc_object(m, cls);
            let target = objc::retain(m, target);
            let w = window_of(m, target);
            let w = objc::retain(m, w);
            m.objc.set_host(
                t,
                TouchData { location: p, previous: p, phase: PHASE_BEGAN, view: target, window: w, timestamp: now, tap_count: taps },
            );
            m.fw.uikit.active_touches.push((finger, t));
            let sv = super::scroll::scroll_ancestor(m, target);
            if m.fw.uikit.touch_scroll.is_none_or(|(f, _, _)| f == finger) {
                m.fw.uikit.touch_scroll = if sv != NIL && sv != target && !super::textinput::is_text_input(m, target) {
                    let lp = scroll_local(m, sv, p);
                    super::scroll::begin_drag(m, sv, lp);
                    Some((finger, sv, false))
                } else {
                    None
                };
            }
            (t, PHASE_BEGAN)
        }
        appemulon_host::TouchPhase::Moved => {
            let Some(t) = active(m, finger) else {
                return;
            };
            if let Some(d) = m.objc.host_mut::<TouchData>(t) {
                d.previous = d.location;
                d.location = p;
                d.phase = if d.previous == p { PHASE_STATIONARY } else { PHASE_MOVED };
                d.timestamp = now;
            }
            if m.objc.host::<TouchData>(t).is_some_and(|d| d.phase == PHASE_STATIONARY) {
                return;
            }
            if let Some((f, sv, false)) = m.fw.uikit.touch_scroll.filter(|s| s.0 == finger) {
                let lp = scroll_local(m, sv, p);
                if super::scroll::drag_to(m, sv, lp) {
                    m.fw.uikit.touch_scroll = Some((f, sv, true));
                    steal_touch(m, t, sv, now);
                    return;
                }
            }
            (t, PHASE_MOVED)
        }
        appemulon_host::TouchPhase::Ended => {
            let Some(t) = take_active(m, finger) else {
                return;
            };
            if m.fw.uikit.touch_scroll.is_some_and(|s| s.0 == finger) {
                if let Some((_, sv, false)) = m.fw.uikit.touch_scroll.take() {
                    super::scroll::end_drag(m, sv);
                }
            }
            if let Some(d) = m.objc.host_mut::<TouchData>(t) {
                d.previous = d.location;
                d.location = p;
                d.phase = PHASE_ENDED;
                d.timestamp = now;
            }
            (t, PHASE_ENDED)
        }
    };
    let ecls = objc::class_named(m, "UIEvent");
    let event = alloc_object(m, ecls);
    let mut touches = vec![objc::retain(m, touch_obj)];
    let others: Vec<Id> = m.fw.uikit.active_touches.iter().map(|(_, t)| *t).filter(|t| *t != touch_obj).collect();
    for o in others {
        if let Some(d) = m.objc.host_mut::<TouchData>(o) {
            d.phase = PHASE_STATIONARY;
        }
        touches.push(objc::retain(m, o));
    }
    m.objc.set_host(event, EventData { touches, timestamp: now });
    let event = autorelease(m, event);
    let win = m.objc.host::<TouchData>(touch_obj).map(|d| d.window).unwrap_or(win);
    msg(m, win, "sendEvent:", &[event]);
    let _ = phase_code;
    if matches!(phase, appemulon_host::TouchPhase::Ended) {
        objc::release(m, touch_obj);
    }
}

fn scroll_local(m: &mut Machine, sv: Id, wp: Point) -> Point {
    let p = from_window(m, sv, wp);
    let o = super::scroll::offset(m, sv);
    Point { x: p.x - o.x, y: p.y - o.y }
}

fn steal_touch(m: &mut Machine, t: Id, sv: Id, now: f64) {
    let Some((old_view, win)) = m.objc.host::<TouchData>(t).map(|d| (d.view, d.window)) else {
        return;
    };
    let ecls = objc::class_named(m, "UIEvent");
    let event = alloc_object(m, ecls);
    let tt = objc::retain(m, t);
    m.objc.set_host(event, EventData { touches: vec![tt], timestamp: now });
    let event = autorelease(m, event);
    let set = crate::foundation::set::new_set(m, &[t]);
    let set = autorelease(m, set);
    msg(m, old_view, "touchesCancelled:withEvent:", &[set, event]);
    let sv = objc::retain(m, sv);
    if let Some(d) = m.objc.host_mut::<TouchData>(t) {
        d.view = sv;
    }
    objc::release(m, old_view);
    let _ = win;
}

pub fn dispatch_event(m: &mut Machine, event: Id) {
    let touches = m.objc.host::<EventData>(event).map(|e| e.touches.clone()).unwrap_or_default();
    for t in touches {
        let Some((v, ph)) = m.objc.host::<TouchData>(t).map(|d| (d.view, d.phase)) else {
            continue;
        };
        let s = match ph {
            PHASE_BEGAN => "touchesBegan:withEvent:",
            PHASE_MOVED => "touchesMoved:withEvent:",
            PHASE_ENDED => "touchesEnded:withEvent:",
            _ => continue,
        };
        let set = crate::foundation::set::new_set(m, &[t]);
        let set = autorelease(m, set);
        let now = m.now_seconds();
        match super::gesture::deliver(m, t, ph, set, event, now) {
            super::gesture::Delivery::Normal => {
                msg(m, v, s, &[set, event]);
            }
            super::gesture::Delivery::Cancel => {
                msg(m, v, "touchesCancelled:withEvent:", &[set, event]);
            }
            super::gesture::Delivery::Skip => {}
        }
    }
}

fn touch_type(m: &mut Machine) {
    m.ret_u32(0);
}

fn touch_force(m: &mut Machine) {
    m.ret_f32(0.0);
}

fn touch_altitude(m: &mut Machine) {
    m.ret_f32(std::f32::consts::FRAC_PI_2);
}

fn touch_azimuth(m: &mut Machine) {
    m.ret_f32(0.0);
}

const FINGER_RADIUS_STEP: f32 = 10.416_667;

fn touch_major_radius(m: &mut Machine) {
    m.ret_f32(FINGER_RADIUS_STEP * 2.0);
}

fn touch_major_radius_tolerance(m: &mut Machine) {
    m.ret_f32(FINGER_RADIUS_STEP / 2.0);
}

fn event_coalesced_touches(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let member = t != NIL && m.objc.host::<EventData>(this).is_some_and(|e| e.touches.contains(&t));
    let r = if member { crate::foundation::array::new_array_autoreleased(m, &[t]) } else { NIL };
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UITouch",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("locationInView:", location_in_view),
            ("previousLocationInView:", previous_location_in_view),
            ("preciseLocationInView:", location_in_view),
            ("precisePreviousLocationInView:", previous_location_in_view),
            ("majorRadius", touch_major_radius),
            ("majorRadiusTolerance", touch_major_radius_tolerance),
            ("phase", phase),
            ("view", view),
            ("window", window),
            ("gestureRecognizers", gesture_recognizers),
            ("timestamp", timestamp),
            ("tapCount", tap_count),
            ("type", touch_type),
            ("force", touch_force),
            ("maximumPossibleForce", touch_force),
            ("altitudeAngle", touch_altitude),
            ("azimuthAngleInView:", touch_azimuth),
            ("dealloc", touch_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIEvent",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("allTouches", event_all_touches),
            ("touchesForView:", event_touches_for_view),
            ("touchesForWindow:", event_touches_for_window),
            ("coalescedTouchesForTouch:", event_coalesced_touches),
            ("timestamp", event_timestamp),
            ("type", event_type),
            ("dealloc", event_dealloc),
        ],
    },
];
