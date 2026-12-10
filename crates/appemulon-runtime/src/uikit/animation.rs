use super::geometry::{Affine, Point, Rect};
use super::color::ColorData;
use super::view::ViewData;
use crate::libc::blocks::{copy_block, release_block};
use crate::objc::{CategoryTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum Value {
    Center(Point),
    Size(f32, f32),
    Alpha(f32),
    Transform(Affine),
    Color([f32; 4]),
}

#[derive(Clone, Copy, PartialEq)]
enum Prop {
    Center,
    Size,
    Alpha,
    Transform,
    Color,
}

impl Value {
    fn prop(&self) -> Prop {
        match self {
            Value::Center(_) => Prop::Center,
            Value::Size(..) => Prop::Size,
            Value::Alpha(_) => Prop::Alpha,
            Value::Transform(_) => Prop::Transform,
            Value::Color(_) => Prop::Color,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Keyframe {
    pub group: u32,
    pub offset: f64,
    pub length: f64,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Running {
    view: Id,
    from: Value,
    to: Value,
    start: f64,
    duration: f64,
    curve: i32,
    repeat: f32,
    autoreverse: bool,
    #[serde(default)]
    keyframe: Option<Keyframe>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub running: Vec<Running>,
    pub completions: Vec<(f64, GuestPtr)>,
    pub disabled: bool,
    #[serde(default)]
    pub keyframe_groups: u32,
}

fn ease(curve: i32, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match curve {
        3 => t,
        1 => t * t * t,
        2 => 1.0 - (1.0 - t).powi(3),
        _ => t * t * (3.0 - 2.0 * t),
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mix(from: Value, to: Value, t: f32) -> Value {
    match (from, to) {
        (Value::Center(a), Value::Center(b)) => Value::Center(Point { x: lerp(a.x, b.x, t), y: lerp(a.y, b.y, t) }),
        (Value::Size(aw, ah), Value::Size(bw, bh)) => Value::Size(lerp(aw, bw, t), lerp(ah, bh, t)),
        (Value::Alpha(a), Value::Alpha(b)) => Value::Alpha(lerp(a, b, t)),
        (Value::Transform(a), Value::Transform(b)) => Value::Transform(Affine { a: lerp(a.a, b.a, t), b: lerp(a.b, b.b, t), c: lerp(a.c, b.c, t), d: lerp(a.d, b.d, t), tx: lerp(a.tx, b.tx, t), ty: lerp(a.ty, b.ty, t) }),
        (Value::Color(a), Value::Color(b)) => Value::Color([lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t), lerp(a[3], b[3], t)]),
        (_, to) => to,
    }
}

fn cycle_position(r: &Running, now: f64) -> Option<(f64, bool)> {
    if now < r.start {
        return Some((0.0, false));
    }
    let dur = r.duration.max(1e-6);
    let cycles = (now - r.start) / dur;
    let limit = if r.repeat < 0.0 { f64::INFINITY } else { (r.repeat.max(1.0)) as f64 * if r.autoreverse { 2.0 } else { 1.0 } };
    if cycles >= limit {
        return None;
    }
    let back = r.autoreverse && (cycles.floor() as i64) % 2 == 1;
    Some((cycles.fract(), back))
}

pub fn keyframe_progress(k: Keyframe, at: f64) -> f64 {
    if k.length <= 0.0 {
        return if at >= k.offset { 1.0 } else { 0.0 };
    }
    ((at - k.offset) / k.length).clamp(0.0, 1.0)
}

pub fn keyframe_rank(k: Keyframe, at: f64) -> f64 {
    if at >= k.offset {
        k.offset
    } else {
        -1.0 - k.offset
    }
}

fn phase(r: &Running, now: f64) -> Option<(f32, f64)> {
    let (u, back) = cycle_position(r, now)?;
    match r.keyframe {
        None => {
            let t = ease(r.curve, u);
            Some((if back { 1.0 - t } else { t } as f32, 0.0))
        }
        Some(k) => {
            let at = if back { 1.0 - u } else { u } * r.duration;
            Some((ease(r.curve, keyframe_progress(k, at)) as f32, keyframe_rank(k, at)))
        }
    }
}

fn progress(r: &Running, now: f64) -> Option<f32> {
    phase(r, now).map(|p| p.0)
}

fn pick(m: &Machine, v: Id, prop: Prop, now: f64) -> Option<Value> {
    let mut best: Option<(f64, Value)> = None;
    for r in m.fw.uikit.animations.running.iter().filter(|r| r.view == v && r.from.prop() == prop) {
        let Some((t, rank)) = phase(r, now) else { continue };
        if best.as_ref().is_none_or(|b| rank >= b.0) {
            best = Some((rank, mix(r.from, r.to, t)));
        }
    }
    best.map(|b| b.1)
}

fn model_value(m: &Machine, v: Id, prop: Prop) -> Option<Value> {
    let d = m.objc.host::<ViewData>(v)?;
    Some(match prop {
        Prop::Center => Value::Center(d.center),
        Prop::Size => Value::Size(d.bounds.w, d.bounds.h),
        Prop::Alpha => Value::Alpha(d.alpha),
        Prop::Transform => Value::Transform(d.transform),
        Prop::Color => {
            let c = if d.background == NIL { ColorData { r: 0.0, g: 0.0, b: 0.0, a: 0.0 } } else { super::color::color_of(m, d.background) };
            Value::Color([c.r, c.g, c.b, c.a])
        }
    })
}

fn current_value(m: &Machine, v: Id, prop: Prop) -> Option<Value> {
    let d = m.objc.host::<ViewData>(v)?;
    let model = match prop {
        Prop::Center => Value::Center(d.center),
        Prop::Size => Value::Size(d.bounds.w, d.bounds.h),
        Prop::Alpha => Value::Alpha(d.alpha),
        Prop::Transform => Value::Transform(d.transform),
        Prop::Color => {
            let c = if d.background == NIL { ColorData { r: 0.0, g: 0.0, b: 0.0, a: 0.0 } } else { super::color::color_of(m, d.background) };
            Value::Color([c.r, c.g, c.b, c.a])
        }
    };
    let now = m.now_seconds();
    Some(pick(m, v, prop, now).unwrap_or(model))
}

pub fn animating(m: &Machine) -> bool {
    !m.fw.uikit.animations.disabled && m.fw.uikit.animation_stack.last().is_some_and(|a| a.duration > 0.0)
}

pub fn record(m: &mut Machine, v: Id, to: Value) {
    if !animating(m) {
        let prop = to.prop();
        m.fw.uikit.animations.running.retain(|r| !(r.view == v && r.from.prop() == prop));
        return;
    }
    let Some(a) = m.fw.uikit.animation_stack.last().cloned() else { return };
    let prop = to.prop();
    let from = if a.from_current { current_value(m, v, prop) } else { model_value(m, v, prop) };
    let Some(from) = from else { return };
    let now = m.now_seconds();
    let group = a.keyframe.map(|k| k.group);
    m.fw.uikit.animations.running.retain(|r| !(r.view == v && r.from.prop() == prop && (group.is_none() || r.keyframe.map(|k| k.group) != group)));
    m.fw.uikit.animations.running.push(Running { view: v, from, to, start: now + a.delay, duration: a.duration, curve: a.curve, repeat: a.repeat, autoreverse: a.autoreverse, keyframe: a.keyframe });
}

pub fn record_color(m: &mut Machine, v: Id, color: Id) {
    let c = if color == NIL { ColorData { r: 0.0, g: 0.0, b: 0.0, a: 0.0 } } else { super::color::color_of(m, color) };
    record(m, v, Value::Color([c.r, c.g, c.b, c.a]));
}

pub struct Presentation {
    pub center: Option<Point>,
    pub size: Option<(f32, f32)>,
    pub alpha: Option<f32>,
    pub transform: Option<Affine>,
    pub color: Option<[f32; 4]>,
}

pub fn presentation(m: &Machine, v: Id) -> Option<Presentation> {
    if m.fw.uikit.animations.running.is_empty() {
        return None;
    }
    let now = m.now_seconds();
    let mut p = Presentation { center: None, size: None, alpha: None, transform: None, color: None };
    let mut any = false;
    for prop in [Prop::Center, Prop::Size, Prop::Alpha, Prop::Transform, Prop::Color] {
        let Some(value) = pick(m, v, prop, now) else { continue };
        any = true;
        match value {
            Value::Center(c) => p.center = Some(c),
            Value::Size(w, h) => p.size = Some((w, h)),
            Value::Alpha(a) => p.alpha = Some(a),
            Value::Transform(x) => p.transform = Some(x),
            Value::Color(c) => p.color = Some(c),
        }
    }
    any.then_some(p)
}

pub fn presented_bounds(b: Rect, p: &Presentation) -> Rect {
    match p.size {
        Some((w, h)) => Rect::new(b.x, b.y, w, h),
        None => b,
    }
}

pub fn tick(m: &mut Machine) {
    let now = m.now_seconds();
    m.fw.uikit.animations.running.retain(|r| progress(r, now).is_some());
    let mut due = Vec::new();
    let mut i = 0;
    while i < m.fw.uikit.animations.completions.len() {
        if m.fw.uikit.animations.completions[i].0 <= now {
            due.push(m.fw.uikit.animations.completions.remove(i).1);
        } else {
            i += 1;
        }
    }
    for b in due {
        let invoke = m.mem().read_u32(b + 12);
        m.call_guest(invoke, &[b, 1]);
        release_block(m, b);
    }
}

pub fn forget_view(m: &mut Machine, v: Id) {
    m.fw.uikit.animations.running.retain(|r| r.view != v);
}

fn begin_block(m: &mut Machine, duration: f64, delay: f64, options: u32) {
    let repeat = if options & (1 << 3) != 0 { -1.0 } else { 1.0 };
    m.fw.uikit.animation_stack.push(super::Animation {
        id: NIL,
        duration,
        delegate: NIL,
        did_stop: 0,
        will_start: 0,
        context: 0,
        delay,
        curve: ((options >> 16) & 3) as i32,
        repeat,
        autoreverse: options & (1 << 4) != 0,
        from_current: options & (1 << 2) != 0,
        keyframe: None,
    });
}

pub fn begin_transaction(m: &mut Machine, duration: f64) {
    begin_block(m, duration, 0.0, 0);
}

pub fn end_transaction(m: &mut Machine) {
    m.fw.uikit.animation_stack.pop();
}

fn invoke_block(m: &mut Machine, block: GuestPtr) {
    if block != 0 {
        let invoke = m.mem().read_u32(block + 12);
        m.call_guest(invoke, &[block]);
    }
}

fn run_animations(m: &mut Machine, duration: f64, delay: f64, options: u32, animations: GuestPtr, completion: GuestPtr) {
    begin_block(m, duration, delay, options);
    invoke_block(m, animations);
    let a = m.fw.uikit.animation_stack.pop();
    schedule_block_completion(m, a, delay, duration, completion);
}

fn schedule_block_completion(m: &mut Machine, a: Option<super::Animation>, delay: f64, duration: f64, completion: GuestPtr) {
    if completion != 0 {
        let b = copy_block(m, completion);
        let repeats = a.as_ref().is_some_and(|a| a.repeat < 0.0);
        if !repeats {
            let at = m.now_seconds() + delay + if animating_with(&a) { duration } else { 0.0 };
            m.fw.uikit.animations.completions.push((at, b));
        } else {
            m.fw.uikit.animations.completions.push((f64::INFINITY, b));
        }
    }
}

pub fn run_block_animations(m: &mut Machine, duration: f64, delay: f64, options: u32, animations: GuestPtr, completion: GuestPtr) {
    run_animations(m, duration, delay, options, animations, completion);
}

pub fn schedule_completion(m: &mut Machine, duration: f64, completion: GuestPtr) {
    if completion == 0 {
        return;
    }
    let b = copy_block(m, completion);
    let wait = if m.fw.uikit.animations.disabled { 0.0 } else { duration.max(0.0) };
    let at = m.now_seconds() + wait;
    m.fw.uikit.animations.completions.push((at, b));
}

fn perform_without_animation(m: &mut Machine) {
    let (_cls, _sel, actions): (Class, Sel, GuestPtr) = m.args();
    if actions == 0 {
        return;
    }
    let was = std::mem::replace(&mut m.fw.uikit.animations.disabled, true);
    let invoke = m.mem().read_u32(actions + 12);
    m.call_guest(invoke, &[actions]);
    m.fw.uikit.animations.disabled = was;
}

const SHOW_HIDE_TRANSITION_VIEWS: u32 = 1 << 8;

fn transition_from_view(m: &mut Machine) {
    let (_cls, _sel, from, to, duration, options, completion): (Class, Sel, Id, Id, f64, u32, GuestPtr) = m.args();
    if options & SHOW_HIDE_TRANSITION_VIEWS != 0 {
        if from != NIL {
            crate::objc::msg(m, from, "setHidden:", &[1]);
        }
        if to != NIL {
            crate::objc::msg(m, to, "setHidden:", &[0]);
        }
    } else {
        let parent = if from == NIL { NIL } else { crate::objc::msg(m, from, "superview", &[]) };
        if parent != NIL && to != NIL {
            crate::objc::msg(m, parent, "insertSubview:aboveSubview:", &[to, from]);
        }
        if from != NIL {
            crate::objc::msg(m, from, "removeFromSuperview", &[]);
        }
    }
    run_animations(m, duration, 0.0, options, 0, completion);
}

fn animating_with(a: &Option<super::Animation>) -> bool {
    a.as_ref().is_some_and(|a| a.duration > 0.0)
}

fn animate(m: &mut Machine) {
    let (_cls, _sel, duration, animations): (Class, Sel, f64, GuestPtr) = m.args();
    run_animations(m, duration, 0.0, 0, animations, 0);
}

fn animate_completion(m: &mut Machine) {
    let (_cls, _sel, duration, animations, completion): (Class, Sel, f64, GuestPtr, GuestPtr) = m.args();
    run_animations(m, duration, 0.0, 0, animations, completion);
}

fn animate_full(m: &mut Machine) {
    let (_cls, _sel, duration, delay, options, animations, completion): (Class, Sel, f64, f64, u32, GuestPtr, GuestPtr) = m.args();
    run_animations(m, duration, delay, options, animations, completion);
}

fn animate_spring(m: &mut Machine) {
    let (_cls, _sel, duration, delay, _damping, _velocity, options, animations, completion): (Class, Sel, f64, f64, f32, f32, u32, GuestPtr, GuestPtr) = m.args();
    run_animations(m, duration, delay, options, animations, completion);
}

const KEYFRAME_CURVE_LINEAR: i32 = 3;

fn animate_keyframes(m: &mut Machine) {
    let (_cls, _sel, duration, delay, options, animations, completion): (Class, Sel, f64, f64, u32, GuestPtr, GuestPtr) = m.args();
    m.fw.uikit.animations.keyframe_groups = m.fw.uikit.animations.keyframe_groups.wrapping_add(1);
    let group = m.fw.uikit.animations.keyframe_groups;
    begin_block(m, duration, delay, options & 0xffff);
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.curve = KEYFRAME_CURVE_LINEAR;
        a.keyframe = Some(Keyframe { group, offset: 0.0, length: duration });
    }
    invoke_block(m, animations);
    let a = m.fw.uikit.animation_stack.pop();
    schedule_block_completion(m, a, delay, duration, completion);
}

fn add_keyframe(m: &mut Machine) {
    let (_cls, _sel, start, length, animations): (Class, Sel, f64, f64, GuestPtr) = m.args();
    let outer = m.fw.uikit.animation_stack.last().cloned().filter(|a| a.keyframe.is_some());
    let Some(mut a) = outer else {
        invoke_block(m, animations);
        return;
    };
    let group = a.keyframe.map(|k| k.group).unwrap_or(0);
    a.keyframe = Some(Keyframe { group, offset: start.clamp(0.0, 1.0) * a.duration, length: length.max(0.0) * a.duration });
    m.fw.uikit.animation_stack.push(a);
    invoke_block(m, animations);
    m.fw.uikit.animation_stack.pop();
}

fn transition_with_view(m: &mut Machine) {
    let (_cls, _sel, _view, duration, options, animations, completion): (Class, Sel, Id, f64, u32, GuestPtr, GuestPtr) = m.args();
    run_animations(m, duration, 0.0, options, animations, completion);
}

fn set_enabled(m: &mut Machine) {
    let (_cls, _sel, v): (Class, Sel, bool) = m.args();
    m.fw.uikit.animations.disabled = !v;
}

fn are_enabled(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(!m.fw.uikit.animations.disabled);
}

fn set_curve(m: &mut Machine) {
    let (_cls, _sel, c): (Class, Sel, i32) = m.args();
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.curve = c;
    }
}

fn set_delay(m: &mut Machine) {
    let (_cls, _sel, d): (Class, Sel, f64) = m.args();
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.delay = d;
    }
}

fn set_repeat_count(m: &mut Machine) {
    let (_cls, _sel, n): (Class, Sel, f32) = m.args();
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.repeat = if n >= 1e30 { -1.0 } else { n };
    }
}

fn set_autoreverses(m: &mut Machine) {
    let (_cls, _sel, v): (Class, Sel, bool) = m.args();
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.autoreverse = v;
    }
}

fn set_will_start(m: &mut Machine) {
    let (_cls, _sel, s): (Class, Sel, Sel) = m.args();
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.will_start = s;
    }
}

fn set_begins_from_current(m: &mut Machine) {
    let (_cls, _sel, v): (Class, Sel, bool) = m.args();
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.from_current = v;
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UIView",
    class_methods: &[
        ("animateWithDuration:animations:", animate),
        ("animateWithDuration:animations:completion:", animate_completion),
        ("animateWithDuration:delay:options:animations:completion:", animate_full),
        ("animateWithDuration:delay:usingSpringWithDamping:initialSpringVelocity:options:animations:completion:", animate_spring),
        ("animateKeyframesWithDuration:delay:options:animations:completion:", animate_keyframes),
        ("addKeyframeWithRelativeStartTime:relativeDuration:animations:", add_keyframe),
        ("transitionWithView:duration:options:animations:completion:", transition_with_view),
        ("transitionFromView:toView:duration:options:completion:", transition_from_view),
        ("performWithoutAnimation:", perform_without_animation),
        ("setAnimationsEnabled:", set_enabled),
        ("areAnimationsEnabled", are_enabled),
        ("setAnimationCurve:", set_curve),
        ("setAnimationDelay:", set_delay),
        ("setAnimationRepeatCount:", set_repeat_count),
        ("setAnimationRepeatAutoreverses:", set_autoreverses),
        ("setAnimationWillStartSelector:", set_will_start),
        ("setAnimationBeginsFromCurrentState:", set_begins_from_current),
    ],
    instance_methods: &[],
}];

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(group: u32, offset: f64, length: f64) -> Keyframe {
        Keyframe { group, offset, length }
    }

    #[test]
    fn keyframes_progress_inside_their_window() {
        let k = frame(1, 0.5, 1.0);
        assert_eq!(keyframe_progress(k, 0.2), 0.0);
        assert_eq!(keyframe_progress(k, 1.0), 0.5);
        assert_eq!(keyframe_progress(k, 3.0), 1.0);
        assert_eq!(keyframe_progress(frame(1, 0.5, 0.0), 0.5), 1.0);
        assert!(keyframe_rank(frame(1, 0.0, 1.0), 0.2) > keyframe_rank(frame(1, 0.5, 1.0), 0.2));
        assert!(keyframe_rank(frame(1, 1.0, 1.0), 1.2) > keyframe_rank(frame(1, 0.0, 1.0), 1.2));
    }

    #[test]
    fn the_latest_started_keyframe_drives_the_property() {
        let mut b = crate::testbench::Bench::new();
        let v = 0x1000;
        let now = b.m.now_seconds();
        let run = |from: f32, to: f32, k: Keyframe| Running { view: v, from: Value::Alpha(from), to: Value::Alpha(to), start: now - 1.5, duration: 2.0, curve: 3, repeat: 1.0, autoreverse: false, keyframe: Some(k) };
        b.m.fw.uikit.animations.running = vec![run(0.0, 0.5, frame(1, 1.0, 1.0)), run(1.0, 0.0, frame(1, 0.0, 1.0))];
        match pick(&b.m, v, Prop::Alpha, now) {
            Some(Value::Alpha(a)) => assert!((a - 0.25).abs() < 1e-4),
            _ => panic!("no alpha"),
        }
        b.m.fw.uikit.animations.running = vec![run(1.0, 0.0, frame(1, 0.0, 1.0)), run(0.0, 0.5, frame(1, 1.75, 0.25))];
        match pick(&b.m, v, Prop::Alpha, now) {
            Some(Value::Alpha(a)) => assert!(a.abs() < 1e-4),
            _ => panic!("no alpha"),
        }
    }
}
