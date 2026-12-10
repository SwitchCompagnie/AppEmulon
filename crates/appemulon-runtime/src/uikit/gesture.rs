use super::geometry::Point;
use super::touch::{TouchData, PHASE_BEGAN, PHASE_ENDED, PHASE_MOVED};
use super::view::from_window;
use super::{ext, ext_get};
use crate::objc::{self, free_object, msg, msg_send, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

pub const POSSIBLE: i32 = 0;
pub const BEGAN: i32 = 1;
pub const CHANGED: i32 = 2;
pub const ENDED: i32 = 3;
pub const CANCELLED: i32 = 4;
pub const FAILED: i32 = 5;

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Kind {
    Base,
    Tap,
    LongPress,
    Pan,
    Swipe,
    Pinch,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct GrData {
    kind: Kind,
    targets: Vec<(Id, Sel)>,
    state: i32,
    view: Id,
    delegate: Id,
    enabled: bool,
    cancels: bool,
    delays_began: bool,
    delays_ended: bool,
    require_fail: Vec<Id>,
    pending: Option<i32>,
    location: Point,
    start: Point,
    start_time: f64,
    touching: bool,
    taps_required: u32,
    touches_required: u32,
    taps: u32,
    last_up: f64,
    min_duration: f64,
    allowable: f32,
    translation: Point,
    velocity: Point,
    last_move: (Point, f64),
    direction: u32,
    min_touches: u32,
    max_touches: u32,
    scale: f32,
    #[serde(default)]
    rotation: f32,
    #[serde(default)]
    edges: u32,
    #[serde(default)]
    pops: Id,
}

impl GrData {
    fn new(kind: Kind) -> GrData {
        GrData {
            kind,
            targets: Vec::new(),
            state: POSSIBLE,
            view: NIL,
            delegate: NIL,
            enabled: true,
            cancels: true,
            delays_began: false,
            delays_ended: true,
            require_fail: Vec::new(),
            pending: None,
            location: Point::default(),
            start: Point::default(),
            start_time: 0.0,
            touching: false,
            taps_required: 1,
            touches_required: 1,
            taps: 0,
            last_up: 0.0,
            min_duration: 0.5,
            allowable: 10.0,
            translation: Point::default(),
            velocity: Point::default(),
            last_move: (Point::default(), 0.0),
            direction: 1,
            min_touches: 1,
            max_touches: u32::MAX,
            scale: 1.0,
            rotation: 0.0,
            edges: 0,
            pops: NIL,
        }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Recognizers(pub Vec<Id>);

#[derive(serde::Serialize, serde::Deserialize)]
struct Active {
    grs: Vec<Id>,
    view_cancelled: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    active: HashMap<Id, Active>,
    live: Vec<Id>,
}

pub enum Delivery {
    Normal,
    Cancel,
    Skip,
}

fn kind_of(m: &Machine, this: Id) -> Kind {
    let checks = [("UITapGestureRecognizer", Kind::Tap), ("UILongPressGestureRecognizer", Kind::LongPress), ("UIPanGestureRecognizer", Kind::Pan), ("UISwipeGestureRecognizer", Kind::Swipe), ("UIPinchGestureRecognizer", Kind::Pinch)];
    for (name, k) in checks {
        if objc::is_kind_of(m, this, name) {
            return k;
        }
    }
    Kind::Base
}

fn gr(m: &mut Machine, this: Id) -> &mut GrData {
    if m.objc.host::<GrData>(this).is_none() {
        let k = kind_of(m, this);
        m.objc.set_host(this, GrData::new(k));
        if !m.fw.uikit.gestures.live.contains(&this) {
            m.fw.uikit.gestures.live.push(this);
        }
    }
    m.objc.host_mut::<GrData>(this).expect("gesture recognizer")
}

fn init_target(m: &mut Machine) {
    let (this, _sel, target, action): (Id, Sel, Id, Sel) = m.args();
    let d = gr(m, this);
    if target != NIL && action != 0 {
        d.targets.push((target, action));
    }
    m.ret_u32(this);
}

fn init_plain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    gr(m, this);
    m.ret_u32(this);
}

fn add_target(m: &mut Machine) {
    let (this, _sel, target, action): (Id, Sel, Id, Sel) = m.args();
    let d = gr(m, this);
    if !d.targets.contains(&(target, action)) {
        d.targets.push((target, action));
    }
}

fn remove_target(m: &mut Machine) {
    let (this, _sel, target, action): (Id, Sel, Id, Sel) = m.args();
    gr(m, this).targets.retain(|(t, a)| !((target == NIL || *t == target) && (action == 0 || *a == action)));
}

fn fire(m: &mut Machine, this: Id) {
    let targets = gr(m, this).targets.clone();
    for (t, a) in targets {
        let name = objc::sel_name(m, a);
        if name.ends_with(':') {
            msg_send(m, t, a, &[this]);
        } else {
            msg_send(m, t, a, &[]);
        }
    }
}

fn blockers_pending(m: &mut Machine, this: Id) -> Option<bool> {
    let list = gr(m, this).require_fail.clone();
    let mut waiting = false;
    for o in list {
        let d = gr(m, o);
        match d.state {
            FAILED => {}
            POSSIBLE if d.touching || d.taps > 0 => waiting = true,
            POSSIBLE => {}
            _ => return None,
        }
    }
    Some(waiting)
}

pub fn new_recognizer(m: &mut Machine, class: &str, target: Id, action: &str, cancels: bool) -> Id {
    let g = crate::objc::msg_class(m, class, "alloc", &[]);
    let action = if action.is_empty() { 0 } else { objc::sel(m, action) };
    let g = msg(m, g, "initWithTarget:action:", &[target, action]);
    gr(m, g).cancels = cancels;
    g
}

pub fn allows_tracking(m: &Machine, g: Id) -> bool {
    m.objc.host::<GrData>(g).is_none_or(|d| d.enabled && d.state != FAILED)
}

pub fn set_pops(m: &mut Machine, g: Id, nav: Id) {
    gr(m, g).pops = nav;
}

pub fn translation_and_velocity(m: &mut Machine, g: Id) -> (Point, Point) {
    let d = gr(m, g);
    (d.translation, d.velocity)
}

pub fn starts_at_edge(m: &Machine, edges: u32, window_point: Point) -> bool {
    const REACH: f32 = 20.0;
    let (p, w, h) = super::layout_guide::interface_location(m, window_point);
    (edges & 1 != 0 && p.y <= REACH) || (edges & 2 != 0 && p.x <= REACH) || (edges & 4 != 0 && p.y >= h - REACH) || (edges & 8 != 0 && p.x >= w - REACH)
}

pub fn transition(m: &mut Machine, this: Id, new: i32) {
    let old = gr(m, this).state;
    if old == new && new != CHANGED {
        return;
    }
    if old == POSSIBLE && (new == BEGAN || new == ENDED) {
        let (pops, delegate) = (gr(m, this).pops, gr(m, this).delegate);
        if pops != NIL && delegate == NIL && !super::navigation::can_pop_interactively(m, pops) {
            gr(m, this).state = FAILED;
            return;
        }
        let delegate = gr(m, this).delegate;
        if delegate != NIL && objc::responds_to(m, delegate, "gestureRecognizerShouldBegin:") && msg(m, delegate, "gestureRecognizerShouldBegin:", &[this]) & 0xff == 0 {
            gr(m, this).state = FAILED;
            return;
        }
        match blockers_pending(m, this) {
            None => {
                gr(m, this).state = FAILED;
                return;
            }
            Some(true) => {
                gr(m, this).pending = Some(new);
                return;
            }
            Some(false) => {}
        }
    }
    gr(m, this).state = new;
    if matches!(new, BEGAN | CHANGED | ENDED | CANCELLED) {
        fire(m, this);
    }
}

fn state(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gr(m, this).state;
    m.ret_i32(r);
}

fn set_state(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, i32) = m.args();
    transition(m, this, s);
}

fn gr_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gr(m, this).view;
    m.ret_u32(r);
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gr(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    gr(m, this).delegate = d;
}

macro_rules! bool_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = gr(m, this).$field;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            gr(m, this).$field = v;
        }
    };
}

bool_prop!(enabled, set_enabled, enabled);
bool_prop!(cancels, set_cancels, cancels);
bool_prop!(delays_began, set_delays_began, delays_began);
bool_prop!(delays_ended, set_delays_ended, delays_ended);

macro_rules! u32_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = gr(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, u32) = m.args();
            gr(m, this).$field = v;
        }
    };
}

u32_prop!(taps_required, set_taps_required, taps_required);
u32_prop!(touches_required, set_touches_required, touches_required);
u32_prop!(direction, set_direction, direction);
u32_prop!(min_touches, set_min_touches, min_touches);
u32_prop!(max_touches, set_max_touches, max_touches);
u32_prop!(edges, set_edges, edges);

fn min_duration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gr(m, this).min_duration;
    m.ret_f64(r);
}

fn set_min_duration(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    gr(m, this).min_duration = v;
}

fn allowable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gr(m, this).allowable;
    m.ret_f32(r);
}

fn set_allowable(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    gr(m, this).allowable = v;
}

fn location_in(m: &mut Machine) {
    let (dest, (this, _sel, view)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let p = gr(m, this).location;
    let r = if view == NIL { p } else { from_window(m, view, p) };
    m.ret_struct(dest, r);
}

fn location_of_touch(m: &mut Machine) {
    let (dest, (this, _sel, _i, view)): (GuestPtr, (Id, Sel, u32, Id)) = m.args_stret();
    let p = gr(m, this).location;
    let r = if view == NIL { p } else { from_window(m, view, p) };
    m.ret_struct(dest, r);
}

fn number_of_touches(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gr(m, this).touching as u32;
    m.ret_u32(r);
}

fn require_to_fail(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if !gr(m, this).require_fail.contains(&other) {
        gr(m, other);
        gr(m, this).require_fail.push(other);
    }
}

fn base_reset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = gr(m, this);
    d.taps = 0;
    d.pending = None;
    d.translation = Point::default();
    d.velocity = Point::default();
}

fn ignore_touch(m: &mut Machine) {
    let (this, _sel, t, _event): (Id, Sel, Id, Id) = m.args();
    if let Some(a) = m.fw.uikit.gestures.active.get_mut(&t) {
        a.grs.retain(|g| *g != this);
    }
}

fn base_touches(m: &mut Machine) {
    let (_this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
}

fn can_prevent(m: &mut Machine) {
    let (_this, _sel, _other): (Id, Sel, Id) = m.args();
    m.ret_bool(true);
}

fn translation_in(m: &mut Machine) {
    let (dest, (this, _sel, _view)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let r = gr(m, this).translation;
    m.ret_struct(dest, r);
}

fn set_translation(m: &mut Machine) {
    let (this, _sel, p, _view): (Id, Sel, Point, Id) = m.args();
    let d = gr(m, this);
    d.translation = p;
    d.start = Point { x: d.location.x - p.x, y: d.location.y - p.y };
}

fn velocity_in(m: &mut Machine) {
    let (dest, (this, _sel, _view)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let r = gr(m, this).velocity;
    m.ret_struct(dest, r);
}

fn gr_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.uikit.gestures.live.retain(|g| *g != this);
    for a in m.fw.uikit.gestures.active.values_mut() {
        a.grs.retain(|g| *g != this);
    }
    free_object(m, this);
}

fn dist(a: Point, b: Point) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

fn builtin(m: &mut Machine, this: Id, phase: i32, p: Point, now: f64) {
    let kind = gr(m, this).kind;
    let st = gr(m, this).state;
    match (kind, phase) {
        (Kind::Tap, PHASE_BEGAN) => {
            let d = gr(m, this);
            if d.taps > 0 && (now - d.last_up > 0.35 || dist(d.start, p) > 45.0) {
                d.taps = 0;
            }
            d.start = p;
        }
        (Kind::Tap, PHASE_MOVED) => {
            if st == POSSIBLE && dist(gr(m, this).start, p) > 10.0 {
                transition(m, this, FAILED);
            }
        }
        (Kind::Tap, PHASE_ENDED) => {
            if st == POSSIBLE {
                let d = gr(m, this);
                d.taps += 1;
                d.last_up = now;
                if d.taps >= d.taps_required {
                    transition(m, this, ENDED);
                }
            }
        }
        (Kind::LongPress, PHASE_BEGAN) => {
            let d = gr(m, this);
            d.start = p;
            d.start_time = now;
        }
        (Kind::LongPress, PHASE_MOVED) => match st {
            POSSIBLE if dist(gr(m, this).start, p) > gr(m, this).allowable => transition(m, this, FAILED),
            BEGAN | CHANGED => transition(m, this, CHANGED),
            _ => {}
        },
        (Kind::LongPress, PHASE_ENDED) => match st {
            BEGAN | CHANGED => transition(m, this, ENDED),
            POSSIBLE => transition(m, this, FAILED),
            _ => {}
        },
        (Kind::Pan, PHASE_BEGAN) => {
            let d = gr(m, this);
            d.start = p;
            d.last_move = (p, now);
            d.translation = Point::default();
            let edges = d.edges;
            if objc::is_kind_of(m, this, "UIScreenEdgePanGestureRecognizer") && !starts_at_edge(m, edges, p) {
                transition(m, this, FAILED);
            }
        }
        (Kind::Pan, PHASE_MOVED) => {
            let d = gr(m, this);
            let (lp, lt) = d.last_move;
            let dt = (now - lt).max(1e-3) as f32;
            d.velocity = Point { x: (p.x - lp.x) / dt, y: (p.y - lp.y) / dt };
            d.last_move = (p, now);
            d.translation = Point { x: p.x - d.start.x, y: p.y - d.start.y };
            match st {
                POSSIBLE if dist(d.start, p) > 10.0 => transition(m, this, BEGAN),
                BEGAN | CHANGED => transition(m, this, CHANGED),
                _ => {}
            }
        }
        (Kind::Pan, PHASE_ENDED) => match st {
            BEGAN | CHANGED => transition(m, this, ENDED),
            POSSIBLE => transition(m, this, FAILED),
            _ => {}
        },
        (Kind::Swipe, PHASE_BEGAN) => {
            let d = gr(m, this);
            d.start = p;
            d.start_time = now;
        }
        (Kind::Swipe, PHASE_MOVED) | (Kind::Swipe, PHASE_ENDED) => {
            if st != POSSIBLE {
                return;
            }
            let d = gr(m, this);
            let (dx, dy) = (p.x - d.start.x, p.y - d.start.y);
            let dir = d.direction;
            let hit = (dir & 1 != 0 && dx > 50.0 && dy.abs() < dx.abs() / 2.0)
                || (dir & 2 != 0 && dx < -50.0 && dy.abs() < dx.abs() / 2.0)
                || (dir & 4 != 0 && dy < -50.0 && dx.abs() < dy.abs() / 2.0)
                || (dir & 8 != 0 && dy > 50.0 && dx.abs() < dy.abs() / 2.0);
            let late = now - d.start_time > 0.7;
            if hit && !late {
                transition(m, this, ENDED);
            } else if phase == PHASE_ENDED || late {
                transition(m, this, FAILED);
            }
        }
        _ => {}
    }
}

fn collect(m: &mut Machine, t: Id, view: Id) -> Vec<Id> {
    let mut out = Vec::new();
    let mut v = view;
    while v != NIL {
        if let Some(list) = ext_get::<Recognizers>(m, v).map(|r| r.0.clone()) {
            for g in list {
                let d = gr(m, g);
                if !d.enabled {
                    continue;
                }
                let delegate = d.delegate;
                if delegate != NIL && objc::responds_to(m, delegate, "gestureRecognizer:shouldReceiveTouch:") && msg(m, delegate, "gestureRecognizer:shouldReceiveTouch:", &[g, t]) & 0xff == 0 {
                    continue;
                }
                out.push(g);
            }
        }
        v = super::view::view_data(m, v).map(|d| d.superview).unwrap_or(NIL);
    }
    out
}

fn simultaneous(m: &mut Machine, a: Id, b: Id) -> bool {
    for (x, y) in [(a, b), (b, a)] {
        let d = gr(m, x).delegate;
        if d != NIL && objc::responds_to(m, d, "gestureRecognizer:shouldRecognizeSimultaneouslyWithGestureRecognizer:") && msg(m, d, "gestureRecognizer:shouldRecognizeSimultaneouslyWithGestureRecognizer:", &[x, y]) & 0xff != 0 {
            return true;
        }
    }
    false
}

pub fn touch_recognizers(m: &Machine, t: Id) -> Vec<Id> {
    m.fw.uikit.gestures.active.get(&t).map(|a| a.grs.clone()).unwrap_or_default()
}

pub fn deliver(m: &mut Machine, t: Id, phase: i32, set: Id, event: Id, now: f64) -> Delivery {
    let Some((view, loc)) = m.objc.host::<TouchData>(t).map(|d| (d.view, d.location)) else {
        return Delivery::Normal;
    };
    if phase == PHASE_BEGAN {
        let grs = collect(m, t, view);
        m.fw.uikit.gestures.active.insert(t, Active { grs, view_cancelled: false });
    }
    let Some(grs) = m.fw.uikit.gestures.active.get(&t).map(|a| a.grs.clone()) else {
        return Delivery::Normal;
    };
    if grs.is_empty() {
        if phase == PHASE_ENDED {
            m.fw.uikit.gestures.active.remove(&t);
        }
        return Delivery::Normal;
    }
    let sel = match phase {
        PHASE_BEGAN => "touchesBegan:withEvent:",
        PHASE_MOVED => "touchesMoved:withEvent:",
        PHASE_ENDED => "touchesEnded:withEvent:",
        _ => "touchesCancelled:withEvent:",
    };
    for g in &grs {
        let d = gr(m, *g);
        d.location = loc;
        d.touching = phase != PHASE_ENDED;
        if matches!(d.state, POSSIBLE | BEGAN | CHANGED) {
            builtin(m, *g, phase, loc, now);
            msg(m, *g, sel, &[set, event]);
        }
    }
    let recognized: Vec<Id> = grs.iter().copied().filter(|g| matches!(gr(m, *g).state, BEGAN | CHANGED | ENDED)).collect();
    for g in &grs {
        if gr(m, *g).state == POSSIBLE && gr(m, *g).pending.is_none() && recognized.iter().any(|r| r != g && !simultaneous(m, *r, *g)) {
            gr(m, *g).state = FAILED;
        }
    }
    let cancel = recognized.iter().any(|g| gr(m, *g).cancels);
    let result = if cancel {
        let a = m.fw.uikit.gestures.active.get_mut(&t).expect("active touch");
        if a.view_cancelled {
            Delivery::Skip
        } else {
            a.view_cancelled = true;
            Delivery::Cancel
        }
    } else if m.fw.uikit.gestures.active.get(&t).is_some_and(|a| a.view_cancelled) {
        Delivery::Skip
    } else {
        Delivery::Normal
    };
    if phase == PHASE_ENDED {
        m.fw.uikit.gestures.active.remove(&t);
        for g in grs {
            let st = gr(m, g).state;
            if matches!(st, BEGAN | CHANGED) {
                transition(m, g, CANCELLED);
            }
            if matches!(gr(m, g).state, ENDED | CANCELLED | FAILED) {
                gr(m, g).state = POSSIBLE;
                msg(m, g, "reset", &[]);
            }
        }
    }
    result
}

pub fn tick(m: &mut Machine) {
    let now = m.now_seconds();
    let live = m.fw.uikit.gestures.live.clone();
    for g in live {
        let Some((kind, state, touching, start_time, taps, last_up, min_duration, pending)) =
            m.objc.host::<GrData>(g).map(|d| (d.kind, d.state, d.touching, d.start_time, d.taps, d.last_up, d.min_duration, d.pending))
        else {
            continue;
        };
        if kind == Kind::LongPress && state == POSSIBLE && touching && now - start_time >= min_duration {
            transition(m, g, BEGAN);
        }
        if kind == Kind::Tap && state == POSSIBLE && !touching && taps > 0 && now - last_up > 0.35 && pending.is_none() {
            gr(m, g).state = POSSIBLE;
            msg(m, g, "reset", &[]);
        }
        if let Some(target) = pending {
            match blockers_pending(m, g) {
                None => {
                    gr(m, g).pending = None;
                    gr(m, g).state = POSSIBLE;
                    msg(m, g, "reset", &[]);
                }
                Some(false) => {
                    gr(m, g).pending = None;
                    gr(m, g).state = target;
                    fire(m, g);
                    if !gr(m, g).touching && matches!(target, ENDED) {
                        gr(m, g).state = POSSIBLE;
                        msg(m, g, "reset", &[]);
                    }
                }
                Some(true) => {}
            }
        }
    }
}

fn view_add(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    let old_view = gr(m, g).view;
    if old_view != NIL && old_view != this {
        ext::<Recognizers>(m, old_view).0.retain(|x| *x != g);
        objc::release(m, g);
    }
    if !ext::<Recognizers>(m, this).0.contains(&g) {
        let g2 = objc::retain(m, g);
        ext::<Recognizers>(m, this).0.push(g2);
    }
    gr(m, g).view = this;
}

fn view_remove(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    let had = ext::<Recognizers>(m, this).0.contains(&g);
    if had {
        ext::<Recognizers>(m, this).0.retain(|x| *x != g);
        gr(m, g).view = NIL;
        objc::release(m, g);
    }
}

fn view_list(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = ext_get::<Recognizers>(m, this).map(|r| r.0.clone()).unwrap_or_default();
    let r = if list.is_empty() { NIL } else { crate::foundation::array::new_array_autoreleased(m, &list) };
    m.ret_u32(r);
}

fn view_set_list(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let old = ext::<Recognizers>(m, this).0.clone();
    for g in old {
        gr(m, g).view = NIL;
        objc::release(m, g);
    }
    ext::<Recognizers>(m, this).0.clear();
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    for g in items {
        let g2 = objc::retain(m, g);
        ext::<Recognizers>(m, this).0.push(g2);
        gr(m, g).view = this;
    }
}

pub fn view_forget(m: &mut Machine, v: Id) {
    if let Some(r) = super::ext_take::<Recognizers>(m, v) {
        for g in r.0 {
            if m.objc.host::<GrData>(g).is_some() {
                gr(m, g).view = NIL;
            }
            objc::release(m, g);
        }
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UIView",
    class_methods: &[],
    instance_methods: &[
        ("addGestureRecognizer:", view_add),
        ("removeGestureRecognizer:", view_remove),
        ("gestureRecognizers", view_list),
        ("setGestureRecognizers:", view_set_list),
    ],
}];

fn pinch_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gr(m, this).scale;
    m.ret_f32(r);
}

fn pinch_set_scale(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    gr(m, this).scale = v;
}

fn pinch_velocity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    gr(m, this);
    m.ret_f32(0.0);
}

fn rotation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gr(m, this).rotation;
    m.ret_f32(r);
}

fn set_rotation(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    gr(m, this).rotation = v;
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIGestureRecognizer",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", init_plain),
            ("initWithTarget:action:", init_target),
            ("addTarget:action:", add_target),
            ("removeTarget:action:", remove_target),
            ("state", state),
            ("setState:", set_state),
            ("view", gr_view),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("isEnabled", enabled),
            ("setEnabled:", set_enabled),
            ("cancelsTouchesInView", cancels),
            ("setCancelsTouchesInView:", set_cancels),
            ("delaysTouchesBegan", delays_began),
            ("setDelaysTouchesBegan:", set_delays_began),
            ("delaysTouchesEnded", delays_ended),
            ("setDelaysTouchesEnded:", set_delays_ended),
            ("locationInView:", location_in),
            ("locationOfTouch:inView:", location_of_touch),
            ("numberOfTouches", number_of_touches),
            ("requireGestureRecognizerToFail:", require_to_fail),
            ("reset", base_reset),
            ("ignoreTouch:forEvent:", ignore_touch),
            ("touchesBegan:withEvent:", base_touches),
            ("touchesMoved:withEvent:", base_touches),
            ("touchesEnded:withEvent:", base_touches),
            ("touchesCancelled:withEvent:", base_touches),
            ("canPreventGestureRecognizer:", can_prevent),
            ("canBePreventedByGestureRecognizer:", can_prevent),
            ("dealloc", gr_dealloc),
        ],
    },
    ClassTemplate {
        name: "UITapGestureRecognizer",
        superclass: Some("UIGestureRecognizer"),
        class_methods: &[],
        instance_methods: &[
            ("numberOfTapsRequired", taps_required),
            ("setNumberOfTapsRequired:", set_taps_required),
            ("numberOfTouchesRequired", touches_required),
            ("setNumberOfTouchesRequired:", set_touches_required),
        ],
    },
    ClassTemplate {
        name: "UILongPressGestureRecognizer",
        superclass: Some("UIGestureRecognizer"),
        class_methods: &[],
        instance_methods: &[
            ("minimumPressDuration", min_duration),
            ("setMinimumPressDuration:", set_min_duration),
            ("allowableMovement", allowable),
            ("setAllowableMovement:", set_allowable),
            ("numberOfTapsRequired", taps_required),
            ("setNumberOfTapsRequired:", set_taps_required),
            ("numberOfTouchesRequired", touches_required),
            ("setNumberOfTouchesRequired:", set_touches_required),
        ],
    },
    ClassTemplate {
        name: "UIPanGestureRecognizer",
        superclass: Some("UIGestureRecognizer"),
        class_methods: &[],
        instance_methods: &[
            ("translationInView:", translation_in),
            ("setTranslation:inView:", set_translation),
            ("velocityInView:", velocity_in),
            ("minimumNumberOfTouches", min_touches),
            ("setMinimumNumberOfTouches:", set_min_touches),
            ("maximumNumberOfTouches", max_touches),
            ("setMaximumNumberOfTouches:", set_max_touches),
        ],
    },
    ClassTemplate {
        name: "UISwipeGestureRecognizer",
        superclass: Some("UIGestureRecognizer"),
        class_methods: &[],
        instance_methods: &[
            ("direction", direction),
            ("setDirection:", set_direction),
            ("numberOfTouchesRequired", touches_required),
            ("setNumberOfTouchesRequired:", set_touches_required),
        ],
    },
    ClassTemplate {
        name: "UIPinchGestureRecognizer",
        superclass: Some("UIGestureRecognizer"),
        class_methods: &[],
        instance_methods: &[("scale", pinch_scale), ("setScale:", pinch_set_scale), ("velocity", pinch_velocity)],
    },
    ClassTemplate {
        name: "UIRotationGestureRecognizer",
        superclass: Some("UIGestureRecognizer"),
        class_methods: &[],
        instance_methods: &[("rotation", rotation), ("setRotation:", set_rotation), ("velocity", pinch_velocity)],
    },
    ClassTemplate {
        name: "UIScreenEdgePanGestureRecognizer",
        superclass: Some("UIPanGestureRecognizer"),
        class_methods: &[],
        instance_methods: &[("edges", edges), ("setEdges:", set_edges)],
    },
];
