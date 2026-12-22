use super::geometry::{Affine, Point, Rect, Size};
use super::layer::Geom;
use super::color::ColorData;
use super::{ext, ext_get, ext_get_mut, ext_take};
use crate::foundation::number::number_of;
use crate::foundation::string::to_rust;
use crate::foundation::value::ValueData;
use crate::frameworks::cg;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, CategoryTemplate, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, Copy)]
pub struct TransitionView {
    pub kind: u8,
    pub dir: u8,
    pub progress: f32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TransitionData {
    kind: u8,
    dir: u8,
    begin: f64,
    duration: f64,
    timing: [f32; 4],
    start: f32,
    end: f32,
    anim: Id,
    delegate: Id,
    started: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    transitions: std::collections::HashMap<Id, TransitionData>,
    layers: Vec<Id>,
    transactions: Vec<Transaction>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Transaction {
    values: Vec<(String, Id)>,
    completion: GuestPtr,
    end: f64,
    endless: bool,
}

fn txn_value(m: &Machine, key: &str) -> Option<Id> {
    m.fw.uikit.quartz.transactions.iter().rev().find_map(|t| t.values.iter().find(|(k, _)| k == key).map(|(_, v)| *v))
}

fn txn_set(m: &mut Machine, key: &str, v: Id) {
    if m.fw.uikit.quartz.transactions.is_empty() {
        m.fw.uikit.quartz.transactions.push(Transaction::default());
        implicit_commit_later(m);
    }
    let v = objc::retain(m, v);
    let old = {
        let t = m.fw.uikit.quartz.transactions.last_mut().expect("transaction");
        let old = t.values.iter().position(|(k, _)| k == key).map(|i| t.values.remove(i).1);
        t.values.push((key.to_string(), v));
        old
    };
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn implicit_commit_later(m: &mut Machine) {
    let s = objc::sel(m, "commit");
    let cls = objc::class_named(m, "CATransaction");
    crate::foundation::runloop::schedule_perform(m, cls, s, NIL, 0.0);
}

fn ct_begin(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.fw.uikit.quartz.transactions.push(Transaction::default());
}

fn ct_commit(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let Some(t) = m.fw.uikit.quartz.transactions.pop() else { return };
    for (_, v) in &t.values {
        objc::release(m, *v);
    }
    if let Some(outer) = m.fw.uikit.quartz.transactions.last_mut() {
        outer.end = outer.end.max(t.end);
        outer.endless |= t.endless;
    }
    if t.completion != 0 {
        if !t.endless {
            let at = t.end.max(media_time(m));
            crate::libc::dispatch::main_block_at(m, at, t.completion);
        }
        crate::libc::blocks::release_block(m, t.completion);
    }
}

fn ct_flush(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn ct_number(m: &mut Machine, key: &str, def: f64) -> f64 {
    match txn_value(m, key) {
        Some(v) if v != NIL => number_of(m, v).map(|n| n.as_f64()).unwrap_or(def),
        _ => def,
    }
}

fn ct_duration(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let d = ct_number(m, "animationDuration", 0.25);
    m.ret_f64(d);
}

fn ct_set_duration(m: &mut Machine) {
    let (_cls, _sel, d): (Class, Sel, f64) = m.args();
    let n = crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::Double(d));
    txn_set(m, "animationDuration", n);
}

fn ct_disable_actions(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let d = ct_number(m, "disableActions", 0.0) != 0.0;
    m.ret_bool(d);
}

fn ct_set_disable_actions(m: &mut Machine) {
    let (_cls, _sel, v): (Class, Sel, bool) = m.args();
    let n = crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::Bool(v));
    txn_set(m, "disableActions", n);
}

fn ct_timing(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = txn_value(m, "animationTimingFunction").unwrap_or(NIL);
    m.ret_u32(r);
}

fn ct_set_timing(m: &mut Machine) {
    let (_cls, _sel, f): (Class, Sel, Id) = m.args();
    txn_set(m, "animationTimingFunction", f);
}

fn ct_completion(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = m.fw.uikit.quartz.transactions.last().map(|t| t.completion).unwrap_or(0);
    m.ret_u32(r);
}

fn ct_set_completion(m: &mut Machine) {
    let (_cls, _sel, b): (Class, Sel, GuestPtr) = m.args();
    if m.fw.uikit.quartz.transactions.is_empty() {
        m.fw.uikit.quartz.transactions.push(Transaction::default());
        implicit_commit_later(m);
    }
    let nb = if b == 0 { 0 } else { crate::libc::blocks::copy_block(m, b) };
    let old = m.fw.uikit.quartz.transactions.last_mut().map(|t| std::mem::replace(&mut t.completion, nb)).unwrap_or(0);
    if old != 0 {
        crate::libc::blocks::release_block(m, old);
    }
}

fn ct_value_for_key(m: &mut Machine) {
    let (_cls, _sel, key): (Class, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = txn_value(m, &k).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ct_set_value_for_key(m: &mut Machine) {
    let (_cls, _sel, v, key): (Class, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    txn_set(m, &k, v);
}

fn note_animation(m: &mut Machine, spec: &Spec, begin: f64) {
    if m.fw.uikit.quartz.transactions.is_empty() {
        return;
    }
    let infinite = spec.repeat.is_infinite() || spec.repeat_duration.is_infinite();
    let cycles = if spec.repeat_duration > 0.0 { spec.repeat_duration / spec.duration.max(1e-9) } else if spec.repeat > 0.0 { spec.repeat } else { 1.0 };
    let per = if spec.autoreverse { 2.0 } else { 1.0 };
    let speed = if spec.speed > 0.0 { spec.speed } else { 1.0 };
    let end = begin + (cycles * spec.duration * per - spec.offset) / speed;
    if let Some(t) = m.fw.uikit.quartz.transactions.last_mut() {
        if infinite {
            t.endless = true;
        } else {
            t.end = t.end.max(end);
        }
    }
}

pub fn media_time(m: &Machine) -> f64 {
    m.now_seconds()
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Timing([f32; 4]);

fn named_timing(name: &str) -> Option<[f32; 4]> {
    Some(match name {
        "linear" => [0.0, 0.0, 1.0, 1.0],
        "easeIn" => [0.42, 0.0, 1.0, 1.0],
        "easeOut" => [0.0, 0.0, 0.58, 1.0],
        "easeInEaseOut" => [0.42, 0.0, 0.58, 1.0],
        "default" => [0.25, 0.1, 0.25, 1.0],
        _ => return None,
    })
}

fn bezier(p1: f32, p2: f32, t: f32) -> f32 {
    let mt = 1.0 - t;
    3.0 * mt * mt * t * p1 + 3.0 * mt * t * t * p2 + t * t * t
}

fn timing_eval(c: [f32; 4], x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if c == [0.0, 0.0, 1.0, 1.0] {
        return x;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if bezier(c[0], c[2], mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier(c[1], c[3], (lo + hi) / 2.0)
}

fn timing_of(m: &Machine, f: Id) -> Option<[f32; 4]> {
    if f == NIL {
        return None;
    }
    m.objc.host::<Timing>(f).map(|t| t.0)
}

fn c_function_with_name(m: &mut Machine) {
    let (cls, _sel, name): (Class, Sel, Id) = m.args();
    let n = to_rust(m, name);
    let Some(c) = named_timing(&n) else {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("+[CAMediaTimingFunction functionWithName:] unknown name {n}"));
    };
    let o = alloc_object(m, cls);
    m.objc.set_host(o, Timing(c));
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_function_with_points(m: &mut Machine) {
    let (cls, _sel, a, b, c, d): (Class, Sel, f32, f32, f32, f32) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, Timing([a, b, c, d]));
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn i_init_points(m: &mut Machine) {
    let (this, _sel, a, b, c, d): (Id, Sel, f32, f32, f32, f32) = m.args();
    m.objc.set_host(this, Timing([a, b, c, d]));
    m.ret_u32(this);
}

fn i_control_point(m: &mut Machine) {
    let (this, _sel, idx, out): (Id, Sel, u32, GuestPtr) = m.args();
    let c = timing_of(m, this).unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let (x, y) = match idx {
        0 => (0.0, 0.0),
        1 => (c[0], c[1]),
        2 => (c[2], c[3]),
        3 => (1.0, 1.0),
        _ => objc::raise_exception(m, "NSRangeException", &format!("-[CAMediaTimingFunction getControlPointAtIndex:values:] index {idx} out of range")),
    };
    m.mem_mut().write_f32(out, x);
    m.mem_mut().write_f32(out + 4, y);
}

fn i_timing_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum Slot {
    Obj(Id),
    Num(f64),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AnimData {
    props: Vec<(String, Slot)>,
}

fn bag_get(m: &Machine, this: Id, key: &str) -> Option<Slot> {
    m.objc.host::<AnimData>(this).and_then(|d| d.props.iter().find(|(k, _)| k == key).map(|(_, v)| *v))
}

fn bag_obj(m: &Machine, this: Id, key: &str) -> Id {
    match bag_get(m, this, key) {
        Some(Slot::Obj(o)) => o,
        _ => NIL,
    }
}

fn bag_num(m: &Machine, this: Id, key: &str, default: f64) -> f64 {
    match bag_get(m, this, key) {
        Some(Slot::Num(v)) => v,
        _ => default,
    }
}

fn bag_set(m: &mut Machine, this: Id, key: &str, v: Slot) {
    if m.objc.host::<AnimData>(this).is_none() {
        m.objc.set_host(this, AnimData::default());
    }
    if let Slot::Obj(o) = v {
        objc::retain(m, o);
    }
    let old = m.objc.host_mut::<AnimData>(this).and_then(|d| {
        let old = d.props.iter().position(|(k, _)| k == key).map(|i| d.props.remove(i).1);
        d.props.push((key.to_string(), v));
        old
    });
    if let Some(Slot::Obj(o)) = old {
        objc::release(m, o);
    }
}

fn bag_set_obj(m: &mut Machine, this: Id, key: &str, v: Id, copy: bool) {
    let v = if copy && v != NIL { msg(m, v, "copy", &[]) } else { v };
    bag_set(m, this, key, Slot::Obj(v));
    if copy && v != NIL {
        objc::release(m, v);
    }
}

macro_rules! obj_prop {
    ($get:ident, $set:ident, $key:expr, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = bag_obj(m, this, $key);
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            bag_set_obj(m, this, $key, v, $copy);
        }
    };
}

macro_rules! f64_prop {
    ($get:ident, $set:ident, $key:expr, $def:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = bag_num(m, this, $key, $def);
            m.ret_f64(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f64) = m.args();
            bag_set(m, this, $key, Slot::Num(v));
        }
    };
}

macro_rules! f32_prop {
    ($get:ident, $set:ident, $key:expr, $def:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = bag_num(m, this, $key, $def) as f32;
            m.ret_f32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f32) = m.args();
            bag_set(m, this, $key, Slot::Num(v as f64));
        }
    };
}

macro_rules! bool_prop {
    ($get:ident, $set:ident, $key:expr, $def:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = bag_num(m, this, $key, $def as u8 as f64) != 0.0;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, u32) = m.args();
            bag_set(m, this, $key, Slot::Num((v & 0xff != 0) as u8 as f64));
        }
    };
}

obj_prop!(a_key_path, a_set_key_path, "keyPath", true);
obj_prop!(a_values, a_set_values, "values", true);
obj_prop!(g_animations, g_set_animations, "animations", true);
obj_prop!(a_key_times, a_set_key_times, "keyTimes", true);
obj_prop!(a_path, a_set_path, "path", false);
obj_prop!(a_timing, a_set_timing, "timingFunction", false);
obj_prop!(a_timings, a_set_timings, "timingFunctions", true);
obj_prop!(a_calc_mode, a_set_calc_mode, "calculationMode", true);
obj_prop!(a_fill_mode, a_set_fill_mode, "fillMode", true);
obj_prop!(a_type, a_set_type, "type", true);
obj_prop!(a_subtype, a_set_subtype, "subtype", true);
obj_prop!(a_from, a_set_from, "fromValue", false);
obj_prop!(a_to, a_set_to, "toValue", false);
obj_prop!(a_by, a_set_by, "byValue", false);
obj_prop!(a_delegate, a_set_delegate, "delegate", false);
obj_prop!(a_rotation_mode, a_set_rotation_mode, "rotationMode", true);
f64_prop!(a_duration, a_set_duration, "duration", 0.0);
f64_prop!(a_begin, a_set_begin, "beginTime", 0.0);
f64_prop!(a_offset, a_set_offset, "timeOffset", 0.0);
f64_prop!(a_repeat_duration, a_set_repeat_duration, "repeatDuration", 0.0);
f32_prop!(a_repeat, a_set_repeat, "repeatCount", 0.0);
f32_prop!(a_speed, a_set_speed, "speed", 1.0);
f32_prop!(a_start_progress, a_set_start_progress, "startProgress", 0.0);
f32_prop!(a_end_progress, a_set_end_progress, "endProgress", 1.0);
bool_prop!(a_autoreverses, a_set_autoreverses, "autoreverses", false);
bool_prop!(a_removed, a_set_removed, "removedOnCompletion", true);
bool_prop!(a_additive, a_set_additive, "additive", false);
bool_prop!(a_cumulative, a_set_cumulative, "cumulative", false);

fn c_animation(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, AnimData::default());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_animation_with_key_path(m: &mut Machine) {
    let (cls, _sel, path): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, AnimData::default());
    bag_set_obj(m, o, "keyPath", path, true);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn a_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.objc.host::<AnimData>(this).is_none() {
        m.objc.set_host(this, AnimData::default());
    }
    m.ret_u32(this);
}

fn a_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let props = m.objc.host::<AnimData>(this).map(|d| d.props.clone()).unwrap_or_default();
    for (_, v) in &props {
        if let Slot::Obj(o) = v {
            objc::retain(m, *o);
        }
    }
    let cls = objc::isa(m, this);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, AnimData { props });
    m.ret_u32(o);
}

fn a_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let props = m.objc.host_mut::<AnimData>(this).map(|d| std::mem::take(&mut d.props)).unwrap_or_default();
    for (_, v) in props {
        if let Slot::Obj(o) = v {
            objc::release(m, o);
        }
    }
    free_object(m, this);
}

fn a_set_value_for_key(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    bag_set(m, this, &k, Slot::Obj(v));
}

fn a_value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = match bag_get(m, this, &k) {
        Some(Slot::Obj(o)) => o,
        Some(Slot::Num(v)) => crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::Double(v)),
        None => NIL,
    };
    m.ret_u32(r);
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
enum Target {
    Position,
    PositionX,
    PositionY,
    Opacity,
    Transform,
    Scale,
    ScaleX,
    ScaleY,
    Rotation,
    TranslationX,
    TranslationY,
    Translation,
    Bounds,
    BoundsSize,
    CornerRadius,
    ZPosition,
    Background,
    StrokeStart,
    StrokeEnd,
}

fn target_of(path: &str) -> Option<Target> {
    Some(match path {
        "position" => Target::Position,
        "position.x" => Target::PositionX,
        "position.y" => Target::PositionY,
        "opacity" => Target::Opacity,
        "transform" => Target::Transform,
        "transform.scale" => Target::Scale,
        "transform.scale.x" => Target::ScaleX,
        "transform.scale.y" => Target::ScaleY,
        "transform.rotation" | "transform.rotation.z" => Target::Rotation,
        "transform.translation.x" => Target::TranslationX,
        "transform.translation.y" => Target::TranslationY,
        "transform.translation" => Target::Translation,
        "bounds" => Target::Bounds,
        "bounds.size" => Target::BoundsSize,
        "cornerRadius" => Target::CornerRadius,
        "zPosition" => Target::ZPosition,
        "backgroundColor" => Target::Background,
        "strokeStart" => Target::StrokeStart,
        "strokeEnd" => Target::StrokeEnd,
        _ => return None,
    })
}

fn affine_scale(t: &Affine) -> (f32, f32) {
    ((t.a * t.a + t.b * t.b).sqrt(), (t.c * t.c + t.d * t.d).sqrt())
}

fn model_value(m: &Machine, layer: Id, g: &Geom, t: Target) -> Vec<f32> {
    match t {
        Target::Position => vec![g.position.x, g.position.y],
        Target::PositionX => vec![g.position.x],
        Target::PositionY => vec![g.position.y],
        Target::Opacity => vec![g.opacity],
        Target::Transform => vec![g.transform.a, g.transform.b, g.transform.c, g.transform.d, g.transform.tx, g.transform.ty],
        Target::Scale => vec![affine_scale(&g.transform).0],
        Target::ScaleX => vec![affine_scale(&g.transform).0],
        Target::ScaleY => vec![affine_scale(&g.transform).1],
        Target::Rotation => vec![g.transform.b.atan2(g.transform.a)],
        Target::TranslationX => vec![g.transform.tx],
        Target::TranslationY => vec![g.transform.ty],
        Target::Translation => vec![g.transform.tx, g.transform.ty],
        Target::Bounds => vec![g.bounds.x, g.bounds.y, g.bounds.w, g.bounds.h],
        Target::BoundsSize => vec![g.bounds.w, g.bounds.h],
        Target::CornerRadius => vec![g.corner],
        Target::ZPosition => vec![g.z],
        Target::Background => {
            let c = if g.background == NIL { ColorData { r: 0.0, g: 0.0, b: 0.0, a: 0.0 } } else { super::color::color_of(m, g.background) };
            vec![c.r, c.g, c.b, c.a]
        }
        Target::StrokeStart => vec![ext_get::<ShapeData>(m, layer).map(|s| s.stroke_start).unwrap_or(0.0)],
        Target::StrokeEnd => vec![ext_get::<ShapeData>(m, layer).map(|s| s.stroke_end).unwrap_or(1.0)],
    }
}

fn floats_of_value(m: &mut Machine, v: Id, t: Target) -> Option<Vec<f32>> {
    if v == NIL {
        return None;
    }
    let want = match t {
        Target::Position | Target::Translation | Target::BoundsSize => 2,
        Target::Transform => 6,
        Target::Bounds | Target::Background => 4,
        _ => 1,
    };
    if t == Target::Background {
        let c = super::color::color_of(m, v);
        return Some(vec![c.r, c.g, c.b, c.a]);
    }
    if want == 1 {
        return number_of(m, v).map(|n| vec![n.as_f64() as f32]);
    }
    let bytes = m.objc.host::<ValueData>(v).map(|d| d.bytes.clone())?;
    let f: Vec<f32> = bytes.chunks(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if t == Target::Transform {
        if f.len() >= 16 {
            return Some(vec![f[0], f[1], f[4], f[5], f[12], f[13]]);
        }
        if f.len() >= 6 {
            return Some(f[..6].to_vec());
        }
        return None;
    }
    (f.len() >= want).then(|| f[..want].to_vec())
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Mode {
    Linear,
    Discrete,
    Cubic,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Spec {
    target: Target,
    frames: Vec<Option<Vec<f32>>>,
    key_times: Vec<f32>,
    timing: Option<[f32; 4]>,
    timings: Vec<[f32; 4]>,
    mode: Mode,
    duration: f64,
    repeat: f64,
    repeat_duration: f64,
    autoreverse: bool,
    fill_backwards: bool,
    fill_forwards: bool,
    removed: bool,
    additive: bool,
    speed: f64,
    offset: f64,
    delegate: Id,
    group: Option<GroupClip>,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct GroupClip {
    end: f64,
    removed: bool,
    fill_forwards: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Active {
    key: Id,
    anim: Id,
    spec: Spec,
    begin: f64,
    started: bool,
    color: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct LayerAnims {
    list: Vec<Active>,
}

fn distances(frames: &[Vec<f32>]) -> Vec<f32> {
    let mut out = vec![0.0];
    let mut acc = 0.0;
    for w in frames.windows(2) {
        let d: f32 = w[0].iter().zip(w[1].iter()).map(|(a, b)| (b - a) * (b - a)).sum::<f32>().sqrt();
        acc += d;
        out.push(acc);
    }
    if acc > 0.0 {
        out.iter().map(|x| x / acc).collect()
    } else {
        let n = frames.len().max(2) - 1;
        (0..frames.len()).map(|i| i as f32 / n as f32).collect()
    }
}

fn build_spec(m: &mut Machine, layer: Id, anim: Id) -> Spec {
    let path_id = bag_obj(m, anim, "keyPath");
    let path = if path_id == NIL { String::new() } else { to_rust(m, path_id) };
    let Some(target) = target_of(&path) else {
        let cls = m.objc.class_name(objc::isa(m, anim)).to_string();
        m.crash(&format!("-[CALayer addAnimation:forKey:]: animating key path \"{path}\" ({cls}) is not implemented"));
    };
    let g = ext_get::<Geom>(m, layer).cloned().unwrap_or_default();
    let model = model_value(m, layer, &g, target);
    let mut frames: Vec<Option<Vec<f32>>> = Vec::new();
    let mut key_times: Vec<f32> = Vec::new();
    let calc = bag_obj(m, anim, "calculationMode");
    let calc = if calc == NIL { "linear".to_string() } else { to_rust(m, calc) };
    let mut mode = match calc.as_str() {
        "discrete" => Mode::Discrete,
        "cubic" | "cubicPaced" => Mode::Cubic,
        _ => Mode::Linear,
    };
    let paced = calc == "paced" || calc == "cubicPaced";
    if objc::is_kind_of(m, anim, "CAKeyframeAnimation") {
        let p = bag_obj(m, anim, "path");
        if p != NIL && matches!(target, Target::Position) {
            let mut pts: Vec<Vec<f32>> = Vec::new();
            for sp in cg::path_subpaths(m, p) {
                for q in sp {
                    pts.push(vec![q.0, q.1]);
                }
            }
            key_times = distances(&pts);
            frames = pts.into_iter().map(Some).collect();
            mode = Mode::Linear;
        } else {
            let values = bag_obj(m, anim, "values");
            let items = if values == NIL { Vec::new() } else { crate::foundation::array::items_of(m, values) };
            for v in items {
                frames.push(Some(floats_of_value(m, v, target).unwrap_or_else(|| model.clone())));
            }
            let kt = bag_obj(m, anim, "keyTimes");
            if kt != NIL && !paced {
                let items = crate::foundation::array::items_of(m, kt);
                key_times = items.iter().map(|x| number_of(m, *x).map(|n| n.as_f64() as f32).unwrap_or(0.0)).collect();
            }
            if paced {
                let fs: Vec<Vec<f32>> = frames.iter().flatten().cloned().collect();
                key_times = distances(&fs);
            }
        }
    } else if objc::is_kind_of(m, anim, "CABasicAnimation") {
        let from = floats_of_value(m, bag_obj(m, anim, "fromValue"), target);
        let to = floats_of_value(m, bag_obj(m, anim, "toValue"), target);
        let by = floats_of_value(m, bag_obj(m, anim, "byValue"), target);
        let add = |a: &[f32], b: &[f32]| a.iter().zip(b.iter()).map(|(x, y)| x + y).collect::<Vec<f32>>();
        let sub = |a: &[f32], b: &[f32]| a.iter().zip(b.iter()).map(|(x, y)| x - y).collect::<Vec<f32>>();
        let (f, t) = match (from, to, by) {
            (Some(f), Some(t), _) => (Some(f), Some(t)),
            (Some(f), None, Some(b)) => (Some(f.clone()), Some(add(&f, &b))),
            (None, Some(t), Some(b)) => (Some(sub(&t, &b)), Some(t)),
            (Some(f), None, None) => (Some(f), None),
            (None, Some(t), None) => (Some(model.clone()), Some(t)),
            (None, None, Some(b)) => (Some(model.clone()), Some(add(&model, &b))),
            (None, None, None) => (Some(model.clone()), None),
        };
        frames = vec![f, t];
    } else {
        let cls = m.objc.class_name(objc::isa(m, anim)).to_string();
        m.crash(&format!("-[CALayer addAnimation:forKey:] with a {cls} is not implemented"));
    }
    if frames.is_empty() {
        frames = vec![Some(model.clone())];
    }
    if key_times.len() != frames.len() {
        let n = frames.len().max(2) - 1;
        key_times = (0..frames.len()).map(|i| i as f32 / n as f32).collect();
    }
    let timing = timing_of(m, bag_obj(m, anim, "timingFunction"));
    let tfs = bag_obj(m, anim, "timingFunctions");
    let timings = if tfs == NIL { Vec::new() } else { crate::foundation::array::items_of(m, tfs).into_iter().filter_map(|f| timing_of(m, f)).collect() };
    let fill = bag_obj(m, anim, "fillMode");
    let fill = if fill == NIL { "removed".to_string() } else { to_rust(m, fill) };
    let duration = bag_num(m, anim, "duration", 0.0);
    Spec {
        target,
        frames,
        key_times,
        timing,
        timings,
        mode,
        duration: if duration <= 0.0 { 0.25 } else { duration },
        repeat: bag_num(m, anim, "repeatCount", 0.0),
        repeat_duration: bag_num(m, anim, "repeatDuration", 0.0),
        autoreverse: bag_num(m, anim, "autoreverses", 0.0) != 0.0,
        fill_backwards: fill == "backwards" || fill == "both",
        fill_forwards: fill == "forwards" || fill == "both",
        removed: bag_num(m, anim, "removedOnCompletion", 1.0) != 0.0,
        additive: bag_num(m, anim, "additive", 0.0) != 0.0,
        speed: bag_num(m, anim, "speed", 1.0),
        offset: bag_num(m, anim, "timeOffset", 0.0),
        delegate: bag_obj(m, anim, "delegate"),
        group: None,
    }
}

enum Phase {
    Before,
    Running(f32),
    After(f32),
}

struct Status {
    phase: Phase,
    removed: bool,
    fill_forwards: bool,
}

fn status(s: &Spec, begin: f64, now: f64) -> Status {
    let Some(g) = s.group else {
        return Status { phase: phase(s, begin, now), removed: s.removed, fill_forwards: s.fill_forwards };
    };
    if now < g.end {
        return Status { phase: phase(s, begin, now), removed: false, fill_forwards: s.fill_forwards };
    }
    let (t, shown) = match phase(s, begin, g.end - 1e-9) {
        Phase::Running(t) => (t, true),
        Phase::After(t) => (t, s.fill_forwards),
        Phase::Before => (0.0, s.fill_backwards),
    };
    Status { phase: Phase::After(t), removed: g.removed, fill_forwards: g.fill_forwards && shown }
}

fn phase(s: &Spec, begin: f64, now: f64) -> Phase {
    let elapsed = (now - begin) * s.speed + s.offset;
    if elapsed < 0.0 {
        return Phase::Before;
    }
    let dur = s.duration;
    let cycles = if s.repeat_duration > 0.0 { s.repeat_duration / dur } else if s.repeat > 0.0 { s.repeat } else { 1.0 };
    let per = if s.autoreverse { 2.0 } else { 1.0 };
    let total = cycles * dur * per;
    let at = |e: f64| -> f32 {
        let c = e / dur;
        if s.autoreverse {
            let n = c.floor() as i64;
            let f = c - c.floor();
            (if n % 2 == 1 { 1.0 - f } else { f }) as f32
        } else {
            (c - c.floor()) as f32
        }
    };
    if elapsed >= total {
        let end = if s.autoreverse {
            let c = total / dur;
            let n = c.floor() as i64;
            let f = c - c.floor();
            if f == 0.0 { if n % 2 == 1 { 1.0 } else { 0.0 } } else { at(total) as f64 }
        } else {
            let f = cycles - cycles.floor();
            if f == 0.0 { 1.0 } else { f }
        };
        return Phase::After(end as f32);
    }
    Phase::Running(at(elapsed))
}

fn lerp_vec(a: &[f32], b: &[f32], u: f32) -> Vec<f32> {
    a.iter().zip(b.iter()).map(|(x, y)| x + (y - x) * u).collect()
}

fn catmull(p0: &[f32], p1: &[f32], p2: &[f32], p3: &[f32], u: f32) -> Vec<f32> {
    let u2 = u * u;
    let u3 = u2 * u;
    (0..p1.len()).map(|i| 0.5 * (2.0 * p1[i] + (-p0[i] + p2[i]) * u + (2.0 * p0[i] - 5.0 * p1[i] + 4.0 * p2[i] - p3[i]) * u2 + (-p0[i] + 3.0 * p1[i] - 3.0 * p2[i] + p3[i]) * u3)).collect()
}

fn sample(s: &Spec, model: &[f32], t: f32) -> Vec<f32> {
    let t = match s.timing {
        Some(c) => timing_eval(c, t),
        None => t,
    };
    let frames: Vec<Vec<f32>> = s.frames.iter().map(|f| f.clone().unwrap_or_else(|| model.to_vec())).collect();
    if frames.len() == 1 {
        return frames[0].clone();
    }
    let kt = &s.key_times;
    let mut i = 0;
    while i + 2 < frames.len() && t > kt[i + 1] {
        i += 1;
    }
    let span = (kt[i + 1] - kt[i]).max(1e-6);
    let mut u = ((t - kt[i]) / span).clamp(0.0, 1.0);
    if let Some(c) = s.timings.get(i).or(if s.timings.len() == 1 { s.timings.first() } else { None }) {
        u = timing_eval(*c, u);
    }
    match s.mode {
        Mode::Discrete => frames[if t >= 1.0 { frames.len() - 1 } else { i }].clone(),
        Mode::Linear => lerp_vec(&frames[i], &frames[i + 1], u),
        Mode::Cubic => {
            let p0 = if i == 0 { &frames[0] } else { &frames[i - 1] };
            let p3 = if i + 2 < frames.len() { &frames[i + 2] } else { &frames[i + 1] };
            catmull(p0, &frames[i], &frames[i + 1], p3, u)
        }
    }
}

fn apply_value(m: &mut Machine, g: &mut Geom, model: &Geom, t: Target, v: &[f32], additive: bool, color: &mut Id) {
    let base = |i: usize, mv: f32| if additive { mv + v[i] } else { v[i] };
    match t {
        Target::Position => {
            g.position = Point { x: base(0, model.position.x), y: base(1, model.position.y) };
        }
        Target::PositionX => g.position.x = base(0, model.position.x),
        Target::PositionY => g.position.y = base(0, model.position.y),
        Target::Opacity => g.opacity = base(0, model.opacity),
        Target::Transform => {
            let a = Affine { a: v[0], b: v[1], c: v[2], d: v[3], tx: v[4], ty: v[5] };
            g.transform = if additive { a.concat(&model.transform) } else { a };
        }
        Target::Scale | Target::ScaleX | Target::ScaleY => {
            let (sx, sy) = affine_scale(&model.transform);
            let s = v[0];
            let (fx, fy) = match t {
                Target::Scale => (if sx > 0.0 && !additive { s / sx } else { s }, if sy > 0.0 && !additive { s / sy } else { s }),
                Target::ScaleX => (if sx > 0.0 && !additive { s / sx } else { s }, 1.0),
                _ => (1.0, if sy > 0.0 && !additive { s / sy } else { s }),
            };
            g.transform = Affine::scale(fx, fy).concat(&model.transform);
        }
        Target::Rotation => {
            let r = if additive { v[0] } else { v[0] - model.transform.b.atan2(model.transform.a) };
            g.transform = Affine::rotate(r).concat(&model.transform);
        }
        Target::TranslationX => g.transform.tx = base(0, model.transform.tx),
        Target::TranslationY => g.transform.ty = base(0, model.transform.ty),
        Target::Translation => {
            g.transform.tx = base(0, model.transform.tx);
            g.transform.ty = base(1, model.transform.ty);
        }
        Target::Bounds => g.bounds = Rect::new(base(0, model.bounds.x), base(1, model.bounds.y), base(2, model.bounds.w), base(3, model.bounds.h)),
        Target::BoundsSize => {
            g.bounds.w = base(0, model.bounds.w);
            g.bounds.h = base(1, model.bounds.h);
        }
        Target::CornerRadius => g.corner = base(0, model.corner),
        Target::ZPosition => g.z = base(0, model.z),
        Target::Background => {
            let c = ColorData { r: v[0], g: v[1], b: v[2], a: v[3] };
            if *color == NIL {
                *color = super::color::new_color(m, c);
            } else {
                m.objc.set_host(*color, c);
            }
            g.background = *color;
        }
        Target::StrokeStart | Target::StrokeEnd => {}
    }
}

pub fn apply(m: &mut Machine, layer: Id, g: &mut Geom) {
    let Some(n) = ext_get::<LayerAnims>(m, layer).map(|a| a.list.len()) else { return };
    let now = media_time(m) - super::compositor::time_shift(m);
    let model = g.clone();
    for i in 0..n {
        let Some((spec, begin, mut color)) = ext_get::<LayerAnims>(m, layer).and_then(|a| a.list.get(i)).map(|a| (a.spec.clone(), a.begin, a.color)) else { break };
        let st = status(&spec, begin, now);
        let t = match st.phase {
            Phase::Before if spec.fill_backwards => 0.0,
            Phase::Before => continue,
            Phase::Running(t) => t,
            Phase::After(t) if st.fill_forwards => t,
            Phase::After(_) => continue,
        };
        let mv = model_value(m, layer, &model, spec.target);
        let v = sample(&spec, &mv, t);
        apply_value(m, g, &model, spec.target, &v, spec.additive, &mut color);
        if let Some(a) = ext_get_mut::<LayerAnims>(m, layer).and_then(|a| a.list.get_mut(i)) {
            a.color = color;
        }
    }
}

fn presented_scalar(m: &mut Machine, layer: Id, target: Target, model: f32) -> f32 {
    let Some(list) = ext_get::<LayerAnims>(m, layer).map(|a| a.list.iter().filter(|x| x.spec.target == target).map(|x| (x.spec.clone(), x.begin)).collect::<Vec<_>>()) else { return model };
    let now = media_time(m);
    let mut v = model;
    for (spec, begin) in list {
        let st = status(&spec, begin, now);
        let t = match st.phase {
            Phase::Before if spec.fill_backwards => 0.0,
            Phase::Before => continue,
            Phase::Running(t) => t,
            Phase::After(t) if st.fill_forwards => t,
            Phase::After(_) => continue,
        };
        let s = sample(&spec, &[model], t)[0];
        v = if spec.additive { model + s } else { s };
    }
    v
}

pub fn apply_view(m: &mut Machine, layer: Id, bounds: &mut Rect, center: &mut (f32, f32), alpha: &mut f32, transform: &mut Affine) {
    if layer == NIL || ext_get::<LayerAnims>(m, layer).is_none() {
        return;
    }
    let mut g = Geom { bounds: *bounds, position: Point { x: center.0, y: center.1 }, opacity: *alpha, transform: *transform, ..Geom::default() };
    apply(m, layer, &mut g);
    *bounds = g.bounds;
    *center = (g.position.x, g.position.y);
    *alpha = g.opacity.clamp(0.0, 1.0);
    *transform = g.transform;
}

fn ca_current_media_time(m: &mut Machine) {
    let t = media_time(m);
    m.ret_f64(t);
}

pub const FUNCTIONS: &[(&str, crate::HostFn)] = &[("_CACurrentMediaTime", ca_current_media_time)];

fn stop_delegate(m: &mut Machine, a: &Active, finished: bool) {
    if a.spec.delegate != NIL && objc::responds_to(m, a.spec.delegate, "animationDidStop:finished:") {
        msg(m, a.spec.delegate, "animationDidStop:finished:", &[a.anim, finished as u32]);
    }
}

fn release_active(m: &mut Machine, a: Active) {
    crate::foundation::util::release_all(m, &[a.key, a.anim, a.color]);
}

fn add_transition(m: &mut Machine, layer: Id, anim: Id) {
    let copy = msg(m, anim, "copy", &[]);
    let kind_name = {
        let t = bag_obj(m, copy, "type");
        if t == NIL { "fade".to_string() } else { to_rust(m, t) }
    };
    let kind = match kind_name.as_str() {
        "fade" => 0,
        "moveIn" => 1,
        "push" => 2,
        "reveal" => 3,
        other => m.crash(&format!("CATransition type \"{other}\" is not implemented (fade, moveIn, push and reveal are)")),
    };
    let dir = {
        let s = bag_obj(m, copy, "subtype");
        let name = if s == NIL { String::new() } else { to_rust(m, s) };
        match name.as_str() {
            "fromRight" => 0,
            "fromTop" => 2,
            "fromBottom" => 3,
            _ => 1,
        }
    };
    let duration = bag_num(m, copy, "duration", 0.0);
    let duration = if duration > 0.0 { duration } else { 0.25 };
    let timing = timing_of(m, bag_obj(m, copy, "timingFunction")).unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let start = bag_num(m, copy, "startProgress", 0.0) as f32;
    let end = bag_num(m, copy, "endProgress", 1.0) as f32;
    let delegate = bag_obj(m, copy, "delegate");
    let begin_time = bag_num(m, copy, "beginTime", 0.0);
    let begin = if begin_time > 0.0 { begin_time } else { media_time(m) };
    if let Some(old) = m.fw.uikit.quartz.transitions.remove(&layer) {
        finish_transition(m, layer, old, false);
    }
    m.fw.uikit.quartz.transitions.insert(layer, TransitionData { kind, dir, begin, duration, timing, start, end: if end > start { end } else { 1.0 }, anim: copy, delegate, started: false });
}

fn finish_transition(m: &mut Machine, layer: Id, t: TransitionData, finished: bool) {
    super::compositor::forget_transition(m, layer);
    if t.delegate != NIL && objc::responds_to(m, t.delegate, "animationDidStop:finished:") {
        msg(m, t.delegate, "animationDidStop:finished:", &[t.anim, finished as u32]);
    }
    objc::release(m, t.anim);
}

pub fn transition_view(m: &Machine, layer: Id) -> Option<TransitionView> {
    let t = m.fw.uikit.quartz.transitions.get(&layer)?;
    let x = ((media_time(m) - t.begin) / t.duration).clamp(0.0, 1.0) as f32;
    let e = timing_eval(t.timing, x);
    Some(TransitionView { kind: t.kind, dir: t.dir, progress: t.start + (t.end - t.start) * e })
}

fn tick_transitions(m: &mut Machine) {
    let now = media_time(m);
    let layers: Vec<Id> = m.fw.uikit.quartz.transitions.keys().copied().collect();
    for layer in layers {
        let Some((started, delegate, anim, done)) = m.fw.uikit.quartz.transitions.get(&layer).map(|t| (t.started, t.delegate, t.anim, now >= t.begin + t.duration)) else { continue };
        if !started && now >= m.fw.uikit.quartz.transitions.get(&layer).map(|t| t.begin).unwrap_or(now) {
            if let Some(t) = m.fw.uikit.quartz.transitions.get_mut(&layer) {
                t.started = true;
            }
            if delegate != NIL && objc::responds_to(m, delegate, "animationDidStart:") {
                msg(m, delegate, "animationDidStart:", &[anim]);
            }
        }
        if done {
            if let Some(t) = m.fw.uikit.quartz.transitions.remove(&layer) {
                finish_transition(m, layer, t, true);
            }
        }
    }
}

pub fn forget_transition_layer(m: &mut Machine, layer: Id) {
    if let Some(t) = m.fw.uikit.quartz.transitions.remove(&layer) {
        finish_transition(m, layer, t, false);
    }
}

pub fn tick(m: &mut Machine) {
    tick_transitions(m);
    let layers = m.fw.uikit.quartz.layers.clone();
    let now = media_time(m);
    for layer in layers {
        let n = ext_get::<LayerAnims>(m, layer).map(|a| a.list.len()).unwrap_or(0);
        let mut i = 0;
        let mut redraw = false;
        let mut total = n;
        while i < total {
            let Some((spec, begin, started, anim)) = ext_get::<LayerAnims>(m, layer).and_then(|a| a.list.get(i)).map(|a| (a.spec.clone(), a.begin, a.started, a.anim)) else { break };
            if matches!(spec.target, Target::StrokeStart | Target::StrokeEnd) {
                redraw = true;
            }
            let st = status(&spec, begin, now);
            let ph = st.phase;
            if !started && !matches!(ph, Phase::Before) {
                if let Some(a) = ext_get_mut::<LayerAnims>(m, layer).and_then(|a| a.list.get_mut(i)) {
                    a.started = true;
                }
                if spec.delegate != NIL && objc::responds_to(m, spec.delegate, "animationDidStart:") {
                    msg(m, spec.delegate, "animationDidStart:", &[anim]);
                }
            }
            if matches!(ph, Phase::After(_)) && st.removed {
                let a = ext_get_mut::<LayerAnims>(m, layer).map(|l| l.list.remove(i));
                if let Some(a) = a {
                    stop_delegate(m, &a, true);
                    release_active(m, a);
                }
                total -= 1;
                continue;
            }
            if matches!(ph, Phase::After(_)) && !st.removed {
                let fired = ext_get::<LayerAnims>(m, layer).and_then(|a| a.list.get(i)).map(|a| a.spec.delegate == NIL).unwrap_or(true);
                if !fired {
                    let delegate_anim = ext_get_mut::<LayerAnims>(m, layer).and_then(|a| a.list.get_mut(i)).map(|a| {
                        let d = a.spec.delegate;
                        a.spec.delegate = NIL;
                        (d, a.anim)
                    });
                    if let Some((d, an)) = delegate_anim {
                        if objc::responds_to(m, d, "animationDidStop:finished:") {
                            msg(m, d, "animationDidStop:finished:", &[an, 1]);
                        }
                    }
                }
            }
            i += 1;
        }
        if redraw {
            super::compositor::invalidate_layer(m, layer);
        }
        let empty = ext_get::<LayerAnims>(m, layer).is_none_or(|a| a.list.is_empty());
        if empty {
            ext_take::<LayerAnims>(m, layer);
            m.fw.uikit.quartz.layers.retain(|l| *l != layer);
        }
    }
}

fn remove_key(m: &mut Machine, layer: Id, key: Id) {
    while remove_one_key(m, layer, key) {}
}

fn remove_one_key(m: &mut Machine, layer: Id, key: Id) -> bool {
    let idx = {
        let keys: Vec<Id> = ext_get::<LayerAnims>(m, layer).map(|a| a.list.iter().map(|x| x.key).collect()).unwrap_or_default();
        let mut found = None;
        for (i, k) in keys.iter().enumerate() {
            if *k != NIL && key != NIL && crate::foundation::util::obj_equal(m, *k, key) {
                found = Some(i);
                break;
            }
        }
        found
    };
    let Some(i) = idx else {
        return false;
    };
    let a = ext_get_mut::<LayerAnims>(m, layer).map(|l| l.list.remove(i));
    if let Some(a) = a {
        stop_delegate(m, &a, false);
        release_active(m, a);
    }
    true
}

fn l_add_animation(m: &mut Machine) {
    let (this, _sel, anim, key): (Id, Sel, Id, Id) = m.args();
    if anim == NIL {
        return;
    }
    if objc::is_kind_of(m, anim, "CATransition") {
        add_transition(m, this, anim);
        return;
    }
    let copy = msg(m, anim, "copy", &[]);
    if objc::is_kind_of(m, copy, "CAAnimationGroup") {
        add_group(m, this, copy, key);
        return;
    }
    let spec = build_spec(m, this, copy);
    let begin_time = bag_num(m, copy, "beginTime", 0.0);
    let begin = if begin_time > 0.0 { begin_time } else { media_time(m) };
    if key != NIL {
        remove_key(m, this, key);
    }
    let key = if key == NIL { NIL } else { msg(m, key, "copy", &[]) };
    note_animation(m, &spec, begin);
    ext::<LayerAnims>(m, this).list.push(Active { key, anim: copy, spec, begin, started: false, color: NIL });
    if !m.fw.uikit.quartz.layers.contains(&this) {
        m.fw.uikit.quartz.layers.push(this);
    }
}

fn add_group(m: &mut Machine, layer: Id, group: Id, key: Id) {
    for (name, default) in [("repeatCount", 0.0), ("repeatDuration", 0.0), ("autoreverses", 0.0), ("timeOffset", 0.0)] {
        if bag_num(m, group, name, default) != default {
            m.crash(&format!("CAAnimationGroup with {name} set is not implemented yet"));
        }
    }
    let begin_time = bag_num(m, group, "beginTime", 0.0);
    let begin = if begin_time > 0.0 { begin_time } else { media_time(m) };
    let speed = bag_num(m, group, "speed", 1.0);
    let duration = bag_num(m, group, "duration", 0.0);
    let duration = if duration <= 0.0 { 0.25 } else { duration };
    let fill = bag_obj(m, group, "fillMode");
    let fill = if fill == NIL { "removed".to_string() } else { to_rust(m, fill) };
    let clip = GroupClip {
        end: begin + duration / speed.max(1e-6),
        removed: bag_num(m, group, "removedOnCompletion", 1.0) != 0.0,
        fill_forwards: fill == "forwards" || fill == "both",
    };
    let delegate = bag_obj(m, group, "delegate");
    let children = bag_obj(m, group, "animations");
    let children = if children == NIL { Vec::new() } else { crate::foundation::array::items_of(m, children) };
    if key != NIL {
        remove_key(m, layer, key);
    }
    let mut first = true;
    for child in children {
        if objc::is_kind_of(m, child, "CAAnimationGroup") || objc::is_kind_of(m, child, "CATransition") {
            let cls = m.objc.class_name(objc::isa(m, child)).to_string();
            m.crash(&format!("a {cls} inside a CAAnimationGroup is not implemented yet"));
        }
        let mut spec = build_spec(m, layer, child);
        let child_begin = begin + bag_num(m, child, "beginTime", 0.0) / speed.max(1e-6);
        if child_begin >= clip.end {
            continue;
        }
        spec.speed *= speed;
        spec.group = Some(clip);
        spec.delegate = if first { delegate } else { NIL };
        first = false;
        let k = if key == NIL { NIL } else { msg(m, key, "copy", &[]) };
        objc::retain(m, group);
        note_animation(m, &spec, child_begin);
        ext::<LayerAnims>(m, layer).list.push(Active { key: k, anim: group, spec, begin: child_begin, started: false, color: NIL });
    }
    objc::release(m, group);
    if !m.fw.uikit.quartz.layers.contains(&layer) && ext_get::<LayerAnims>(m, layer).is_some_and(|a| !a.list.is_empty()) {
        m.fw.uikit.quartz.layers.push(layer);
    }
}

fn l_animation_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let list: Vec<(Id, Id)> = ext_get::<LayerAnims>(m, this).map(|a| a.list.iter().map(|x| (x.key, x.anim)).collect()).unwrap_or_default();
    let mut r = NIL;
    for (k, a) in list {
        if k != NIL && key != NIL && crate::foundation::util::obj_equal(m, k, key) {
            r = a;
        }
    }
    m.ret_u32(r);
}

fn l_animation_keys(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let all: Vec<Id> = ext_get::<LayerAnims>(m, this).map(|a| a.list.iter().map(|x| x.key).filter(|k| *k != NIL).collect()).unwrap_or_default();
    let mut keys: Vec<Id> = Vec::new();
    for k in all {
        let mut seen = false;
        for x in &keys {
            if crate::foundation::util::obj_equal(m, *x, k) {
                seen = true;
            }
        }
        if !seen {
            keys.push(k);
        }
    }
    let r = if keys.is_empty() { NIL } else { crate::foundation::array::new_array_autoreleased(m, &keys) };
    m.ret_u32(r);
}

fn l_remove_animation(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    remove_key(m, this, key);
}

fn l_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    forget_transition_layer(m, this);
    if let Some(l) = ext_take::<LayerAnims>(m, this) {
        for a in l.list {
            stop_delegate(m, &a, false);
            release_active(m, a);
        }
    }
    m.fw.uikit.quartz.layers.retain(|l| *l != this);
}

pub fn forget_layer(m: &mut Machine, layer: Id) {
    forget_transition_layer(m, layer);
    if let Some(l) = ext_take::<LayerAnims>(m, layer) {
        for a in l.list {
            release_active(m, a);
        }
    }
    m.fw.uikit.quartz.layers.retain(|l| *l != layer);
    if let Some(s) = ext_take::<ShapeData>(m, layer) {
        crate::foundation::util::release_all(m, &[s.path, s.fill, s.stroke, s.dash, s.cap, s.join, s.rule]);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ShapeData {
    path: Id,
    fill: Id,
    stroke: Id,
    line_width: f32,
    stroke_start: f32,
    stroke_end: f32,
    miter: f32,
    dash: Id,
    cap: Id,
    join: Id,
    rule: Id,
}

impl Default for ShapeData {
    fn default() -> Self {
        ShapeData { path: NIL, fill: NIL, stroke: NIL, line_width: 1.0, stroke_start: 0.0, stroke_end: 1.0, miter: 10.0, dash: NIL, cap: NIL, join: NIL, rule: NIL }
    }
}

fn shape(m: &mut Machine, layer: Id) -> &mut ShapeData {
    ext::<ShapeData>(m, layer)
}

pub fn copy_shape(m: &mut Machine, from: Id, to: Id) {
    let Some(s) = ext_get::<ShapeData>(m, from) else { return };
    let copy = ShapeData { path: s.path, fill: s.fill, stroke: s.stroke, line_width: s.line_width, stroke_start: s.stroke_start, stroke_end: s.stroke_end, miter: s.miter, dash: s.dash, cap: s.cap, join: s.join, rule: s.rule };
    for id in [copy.path, copy.fill, copy.stroke, copy.dash, copy.cap, copy.join, copy.rule] {
        objc::retain(m, id);
    }
    let old = std::mem::replace(shape(m, to), copy);
    crate::foundation::util::release_all(m, &[old.path, old.fill, old.stroke, old.dash, old.cap, old.join, old.rule]);
}

fn s_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let sup = objc::class_named(m, "CALayer");
    let sel = objc::sel(m, "init");
    let imp = objc::lookup_from_class(m, this, sup, sel);
    let r = m.call_guest(imp, &[this, sel]).0;
    if r != NIL && ext_get::<ShapeData>(m, r).is_none() {
        let black = super::color::new_color(m, ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 });
        shape(m, r).fill = black;
    }
    m.ret_u32(r);
}

fn set_shape_obj(m: &mut Machine, layer: Id, f: fn(&mut ShapeData) -> &mut Id, v: Id, copy: bool) {
    let v = if copy && v != NIL { msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
    let old = std::mem::replace(f(shape(m, layer)), v);
    objc::release(m, old);
    super::compositor::invalidate_layer(m, layer);
}

macro_rules! shape_obj {
    ($get:ident, $set:ident, $field:ident, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = shape(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            set_shape_obj(m, this, |s| &mut s.$field, v, $copy);
        }
    };
}

macro_rules! shape_f32 {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = shape(m, this).$field;
            m.ret_f32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f32) = m.args();
            shape(m, this).$field = v;
            super::compositor::invalidate_layer(m, this);
        }
    };
}

shape_obj!(s_path, s_set_path, path, false);
shape_obj!(s_fill, s_set_fill, fill, false);
shape_obj!(s_stroke, s_set_stroke, stroke, false);
shape_obj!(s_dash, s_set_dash, dash, true);
shape_obj!(s_cap, s_set_cap, cap, true);
shape_obj!(s_join, s_set_join, join, true);
shape_obj!(s_rule, s_set_rule, rule, true);
shape_f32!(s_line_width, s_set_line_width, line_width);
shape_f32!(s_stroke_start, s_set_stroke_start, stroke_start);
shape_f32!(s_stroke_end, s_set_stroke_end, stroke_end);
shape_f32!(s_miter, s_set_miter, miter);

fn trim(subpaths: Vec<Vec<(f32, f32)>>, from: f32, to: f32) -> Vec<Vec<(f32, f32)>> {
    let seg_len = |a: (f32, f32), b: (f32, f32)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let total: f32 = subpaths.iter().map(|sp| sp.windows(2).map(|w| seg_len(w[0], w[1])).sum::<f32>()).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let (a, b) = (from.clamp(0.0, 1.0) * total, to.clamp(0.0, 1.0) * total);
    let mut out = Vec::new();
    let mut acc = 0.0;
    for sp in subpaths {
        let mut cur: Vec<(f32, f32)> = Vec::new();
        for w in sp.windows(2) {
            let l = seg_len(w[0], w[1]);
            let (s, e) = (acc, acc + l);
            acc = e;
            if e < a || s > b || l <= 0.0 {
                continue;
            }
            let t0 = ((a - s) / l).max(0.0);
            let t1 = ((b - s) / l).min(1.0);
            let p0 = (w[0].0 + (w[1].0 - w[0].0) * t0, w[0].1 + (w[1].1 - w[0].1) * t0);
            let p1 = (w[0].0 + (w[1].0 - w[0].0) * t1, w[0].1 + (w[1].1 - w[0].1) * t1);
            if cur.last() != Some(&p0) {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur = vec![p0];
            }
            cur.push(p1);
        }
        if cur.len() > 1 {
            out.push(cur);
        }
    }
    out
}

fn s_draw_in_context(m: &mut Machine) {
    let (this, _sel, ctx): (Id, Sel, Id) = m.args();
    let (path, fill, stroke, width, start, end, dash, join, rule) = {
        let s = shape(m, this);
        (s.path, s.fill, s.stroke, s.line_width, s.stroke_start, s.stroke_end, s.dash, s.join, s.rule)
    };
    if path == NIL {
        return;
    }
    if dash != NIL && msg(m, dash, "count", &[]) > 0 {
        m.crash("CAShapeLayer lineDashPattern rendering is not implemented");
    }
    let even_odd = rule != NIL && to_rust(m, rule) == "even-odd";
    let join = if join == NIL {
        0
    } else {
        match to_rust(m, join).as_str() {
            "round" => 1,
            "bevel" => 2,
            _ => 0,
        }
    };
    if fill != NIL {
        let c = super::color::color_of(m, fill);
        cg::context_fill_path_obj(m, ctx, path, Some([c.r, c.g, c.b, c.a]), even_odd);
    }
    if stroke != NIL && width > 0.0 {
        let c = super::color::color_of(m, stroke);
        let start = presented_scalar(m, this, Target::StrokeStart, start);
        let end = presented_scalar(m, this, Target::StrokeEnd, end);
        if start <= 0.0 && end >= 1.0 {
            cg::context_stroke_path_obj(m, ctx, path, Some([c.r, c.g, c.b, c.a]), width, join);
        } else if end > start {
            let sub = trim(cg::path_subpaths(m, path), start, end);
            let tmp = cg::path_new(m);
            for sp in sub {
                cg::path_push_subpath(m, tmp, sp);
            }
            cg::context_stroke_path_obj(m, ctx, tmp, Some([c.r, c.g, c.b, c.a]), width, join);
            objc::release(m, tmp);
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct BezierData {
    path: Id,
    line_width: f32,
    cap: u32,
    join: u32,
    miter: f32,
    flatness: f32,
    #[serde(default)]
    even_odd: bool,
}

fn bezier_of(m: &mut Machine, this: Id) -> &mut BezierData {
    if m.objc.host::<BezierData>(this).is_none() {
        let p = cg::path_new(m);
        m.objc.set_host(this, BezierData { path: p, line_width: 1.0, cap: 0, join: 0, miter: 10.0, flatness: 0.6, even_odd: false });
    }
    m.objc.host_mut::<BezierData>(this).expect("bezier path")
}

fn bpath(m: &mut Machine, this: Id) -> Id {
    bezier_of(m, this).path
}

fn new_bezier(m: &mut Machine, cls: Class) -> Id {
    let o = alloc_object(m, cls);
    bezier_of(m, o);
    o
}

fn rounded_rect(m: &mut Machine, p: Id, r: Rect, corners: u32, rx: f32, ry: f32) {
    let r = r.standardized();
    let rad = rx.max(ry).min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let pi = std::f32::consts::PI;
    let tl = if corners & 1 != 0 { rad } else { 0.0 };
    let tr = if corners & 2 != 0 { rad } else { 0.0 };
    let bl = if corners & 4 != 0 { rad } else { 0.0 };
    let br = if corners & 8 != 0 { rad } else { 0.0 };
    cg::path_push_move(m, p, r.min_x() + tl, r.min_y());
    cg::path_push_line(m, p, r.max_x() - tr, r.min_y());
    if tr > 0.0 {
        cg::path_push_arc(m, p, (r.max_x() - tr, r.min_y() + tr), tr, -pi / 2.0, 0.0, false);
    }
    cg::path_push_line(m, p, r.max_x(), r.max_y() - br);
    if br > 0.0 {
        cg::path_push_arc(m, p, (r.max_x() - br, r.max_y() - br), br, 0.0, pi / 2.0, false);
    }
    cg::path_push_line(m, p, r.min_x() + bl, r.max_y());
    if bl > 0.0 {
        cg::path_push_arc(m, p, (r.min_x() + bl, r.max_y() - bl), bl, pi / 2.0, pi, false);
    }
    cg::path_push_line(m, p, r.min_x(), r.min_y() + tl);
    if tl > 0.0 {
        cg::path_push_arc(m, p, (r.min_x() + tl, r.min_y() + tl), tl, pi, 1.5 * pi, false);
    }
    cg::path_close_sub(m, p);
}

fn c_bezier_path(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = new_bezier(m, cls);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_bezier_rect(m: &mut Machine) {
    let (cls, _sel, rect): (Class, Sel, Rect) = m.args();
    let o = new_bezier(m, cls);
    let p = bpath(m, o);
    cg::path_push_rect(m, p, rect.standardized());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_bezier_oval(m: &mut Machine) {
    let (cls, _sel, rect): (Class, Sel, Rect) = m.args();
    let o = new_bezier(m, cls);
    let p = bpath(m, o);
    cg::path_push_ellipse(m, p, rect);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_bezier_rounded(m: &mut Machine) {
    let (cls, _sel, rect, radius): (Class, Sel, Rect, f32) = m.args();
    let o = new_bezier(m, cls);
    let p = bpath(m, o);
    rounded_rect(m, p, rect, 15, radius, radius);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_bezier_rounded_corners(m: &mut Machine) {
    let (cls, _sel, rect, corners, radii): (Class, Sel, Rect, u32, Size) = m.args();
    let o = new_bezier(m, cls);
    let p = bpath(m, o);
    rounded_rect(m, p, rect, corners, radii.w, radii.h);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_bezier_arc(m: &mut Machine) {
    let (cls, _sel, center, radius, a0, a1, cw): (Class, Sel, Point, f32, f32, f32, u32) = m.args();
    let o = new_bezier(m, cls);
    let p = bpath(m, o);
    cg::path_push_arc(m, p, (center.x, center.y), radius, a0, a1, cw & 0xff == 0);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_bezier_cgpath(m: &mut Machine) {
    let (cls, _sel, path): (Class, Sel, Id) = m.args();
    let o = new_bezier(m, cls);
    let p = bpath(m, o);
    cg::path_append(m, p, path, Affine::IDENTITY);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn b_move(m: &mut Machine) {
    let (this, _sel, pt): (Id, Sel, Point) = m.args();
    let p = bpath(m, this);
    cg::path_push_move(m, p, pt.x, pt.y);
}

fn b_line(m: &mut Machine) {
    let (this, _sel, pt): (Id, Sel, Point) = m.args();
    let p = bpath(m, this);
    if cg::path_current(m, p).is_none() {
        m.crash("-[UIBezierPath addLineToPoint:] with no current point");
    }
    cg::path_push_line(m, p, pt.x, pt.y);
}

fn b_arc(m: &mut Machine) {
    let (this, _sel, center, radius, a0, a1, cw): (Id, Sel, Point, f32, f32, f32, u32) = m.args();
    let p = bpath(m, this);
    cg::path_push_arc(m, p, (center.x, center.y), radius, a0, a1, cw & 0xff == 0);
}

fn b_curve(m: &mut Machine) {
    let (this, _sel, end, c1, c2): (Id, Sel, Point, Point, Point) = m.args();
    let p = bpath(m, this);
    cg::path_push_curve(m, p, (c1.x, c1.y), (c2.x, c2.y), (end.x, end.y));
}

fn b_quad(m: &mut Machine) {
    let (this, _sel, end, c): (Id, Sel, Point, Point) = m.args();
    let p = bpath(m, this);
    cg::path_push_quad(m, p, (c.x, c.y), (end.x, end.y));
}

fn b_close(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = bpath(m, this);
    cg::path_close_sub(m, p);
}

fn b_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = bpath(m, this);
    cg::path_clear(m, p);
}

fn b_append(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let p = bpath(m, this);
    let q = bpath(m, other);
    cg::path_append(m, p, q, Affine::IDENTITY);
}

fn b_cgpath(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bpath(m, this);
    m.ret_u32(r);
}

fn b_set_cgpath(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    let copy = if path == NIL { cg::path_new(m) } else { cg::path_copy(m, path) };
    let old = std::mem::replace(&mut bezier_of(m, this).path, copy);
    objc::release(m, old);
}

fn b_apply_transform(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Affine) = m.args();
    let p = bpath(m, this);
    cg::path_apply_transform(m, p, t);
}

fn b_bounds(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let p = bpath(m, this);
    let b = cg::path_bounds(m, p);
    m.ret_struct(dest, b);
}

fn b_current_point(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let p = bpath(m, this);
    let c = cg::path_current(m, p).unwrap_or((0.0, 0.0));
    m.ret_struct(dest, Point { x: c.0, y: c.1 });
}

fn b_is_empty(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = bpath(m, this);
    let r = cg::path_subpaths(m, p).is_empty();
    m.ret_bool(r);
}

fn b_contains(m: &mut Machine) {
    let (this, _sel, pt): (Id, Sel, Point) = m.args();
    let p = bpath(m, this);
    let even_odd = bezier_of(m, this).even_odd;
    let r = cg::path_contains(m, p, pt.x, pt.y, even_odd);
    m.ret_bool(r);
}

fn current_context(m: &Machine) -> Option<Id> {
    m.fw.uikit.graphics_stack.last().copied()
}

fn b_fill(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some(ctx) = current_context(m) else { return };
    let p = bpath(m, this);
    let even_odd = bezier_of(m, this).even_odd;
    cg::context_fill_path_obj(m, ctx, p, None, even_odd);
}

fn b_even_odd(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bezier_of(m, this).even_odd;
    m.ret_bool(r);
}

fn b_set_even_odd(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    bezier_of(m, this).even_odd = v;
}

fn b_fill_blend(m: &mut Machine) {
    let (this, _sel, mode, alpha): (Id, Sel, u32, f32) = m.args();
    if mode != 0 {
        m.crash(&format!("-[UIBezierPath fillWithBlendMode:alpha:] with blend mode {mode} is not implemented"));
    }
    let Some(ctx) = current_context(m) else { return };
    let p = bpath(m, this);
    let base = cg::context_fill_rgba(m, ctx);
    let even_odd = bezier_of(m, this).even_odd;
    cg::context_fill_path_obj(m, ctx, p, Some([base[0], base[1], base[2], base[3] * alpha]), even_odd);
}

fn b_stroke(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some(ctx) = current_context(m) else { return };
    let (p, w, j) = {
        let b = bezier_of(m, this);
        (b.path, b.line_width, b.join)
    };
    cg::context_stroke_path_obj(m, ctx, p, None, w, j);
}

fn b_add_clip(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some(ctx) = current_context(m) else { return };
    let p = bpath(m, this);
    let even_odd = bezier_of(m, this).even_odd;
    cg::context_clip_path_obj(m, ctx, p, even_odd);
}

fn b_line_width(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bezier_of(m, this).line_width;
    m.ret_f32(r);
}

fn b_set_line_width(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    bezier_of(m, this).line_width = v;
}

fn b_cap(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bezier_of(m, this).cap;
    m.ret_u32(r);
}

fn b_set_cap(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    bezier_of(m, this).cap = v;
}

fn b_join(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bezier_of(m, this).join;
    m.ret_u32(r);
}

fn b_set_join(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    bezier_of(m, this).join = v;
}

fn b_miter(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bezier_of(m, this).miter;
    m.ret_f32(r);
}

fn b_set_miter(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    bezier_of(m, this).miter = v;
}

fn b_flatness(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bezier_of(m, this).flatness;
    m.ret_f32(r);
}

fn b_set_flatness(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    bezier_of(m, this).flatness = v;
}

fn b_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (p, w, c, j, mi, f, eo) = {
        let b = bezier_of(m, this);
        (b.path, b.line_width, b.cap, b.join, b.miter, b.flatness, b.even_odd)
    };
    let np = cg::path_copy(m, p);
    let cls = objc::isa(m, this);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, BezierData { path: np, line_width: w, cap: c, join: j, miter: mi, flatness: f, even_odd: eo });
    m.ret_u32(o);
}

fn b_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<BezierData>(this).map(|b| b.path) {
        objc::release(m, p);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "CATransaction",
        superclass: Some("NSObject"),
        class_methods: &[
            ("begin", ct_begin),
            ("commit", ct_commit),
            ("flush", ct_flush),
            ("animationDuration", ct_duration),
            ("setAnimationDuration:", ct_set_duration),
            ("disableActions", ct_disable_actions),
            ("setDisableActions:", ct_set_disable_actions),
            ("animationTimingFunction", ct_timing),
            ("setAnimationTimingFunction:", ct_set_timing),
            ("completionBlock", ct_completion),
            ("setCompletionBlock:", ct_set_completion),
            ("valueForKey:", ct_value_for_key),
            ("setValue:forKey:", ct_set_value_for_key),
        ],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "CAMediaTimingFunction",
        superclass: Some("NSObject"),
        class_methods: &[("functionWithName:", c_function_with_name), ("functionWithControlPoints::::", c_function_with_points)],
        instance_methods: &[("initWithControlPoints::::", i_init_points), ("getControlPointAtIndex:values:", i_control_point), ("copyWithZone:", i_timing_copy)],
    },
    ClassTemplate {
        name: "CAAnimation",
        superclass: Some("NSObject"),
        class_methods: &[("animation", c_animation)],
        instance_methods: &[
            ("init", a_init),
            ("copyWithZone:", a_copy),
            ("dealloc", a_dealloc),
            ("setValue:forKey:", a_set_value_for_key),
            ("valueForKey:", a_value_for_key),
            ("duration", a_duration),
            ("setDuration:", a_set_duration),
            ("beginTime", a_begin),
            ("setBeginTime:", a_set_begin),
            ("timeOffset", a_offset),
            ("setTimeOffset:", a_set_offset),
            ("repeatCount", a_repeat),
            ("setRepeatCount:", a_set_repeat),
            ("repeatDuration", a_repeat_duration),
            ("setRepeatDuration:", a_set_repeat_duration),
            ("speed", a_speed),
            ("setSpeed:", a_set_speed),
            ("autoreverses", a_autoreverses),
            ("setAutoreverses:", a_set_autoreverses),
            ("isRemovedOnCompletion", a_removed),
            ("setRemovedOnCompletion:", a_set_removed),
            ("fillMode", a_fill_mode),
            ("setFillMode:", a_set_fill_mode),
            ("timingFunction", a_timing),
            ("setTimingFunction:", a_set_timing),
            ("delegate", a_delegate),
            ("setDelegate:", a_set_delegate),
        ],
    },
    ClassTemplate {
        name: "CAPropertyAnimation",
        superclass: Some("CAAnimation"),
        class_methods: &[("animationWithKeyPath:", c_animation_with_key_path)],
        instance_methods: &[
            ("keyPath", a_key_path),
            ("setKeyPath:", a_set_key_path),
            ("isAdditive", a_additive),
            ("setAdditive:", a_set_additive),
            ("isCumulative", a_cumulative),
            ("setCumulative:", a_set_cumulative),
        ],
    },
    ClassTemplate {
        name: "CABasicAnimation",
        superclass: Some("CAPropertyAnimation"),
        class_methods: &[],
        instance_methods: &[
            ("fromValue", a_from),
            ("setFromValue:", a_set_from),
            ("toValue", a_to),
            ("setToValue:", a_set_to),
            ("byValue", a_by),
            ("setByValue:", a_set_by),
        ],
    },
    ClassTemplate {
        name: "CAKeyframeAnimation",
        superclass: Some("CAPropertyAnimation"),
        class_methods: &[],
        instance_methods: &[
            ("values", a_values),
            ("setValues:", a_set_values),
            ("keyTimes", a_key_times),
            ("setKeyTimes:", a_set_key_times),
            ("path", a_path),
            ("setPath:", a_set_path),
            ("timingFunctions", a_timings),
            ("setTimingFunctions:", a_set_timings),
            ("calculationMode", a_calc_mode),
            ("setCalculationMode:", a_set_calc_mode),
            ("rotationMode", a_rotation_mode),
            ("setRotationMode:", a_set_rotation_mode),
        ],
    },
    ClassTemplate {
        name: "CAAnimationGroup",
        superclass: Some("CAAnimation"),
        class_methods: &[],
        instance_methods: &[("animations", g_animations), ("setAnimations:", g_set_animations)],
    },
    ClassTemplate {
        name: "CATransition",
        superclass: Some("CAAnimation"),
        class_methods: &[],
        instance_methods: &[
            ("type", a_type),
            ("setType:", a_set_type),
            ("subtype", a_subtype),
            ("setSubtype:", a_set_subtype),
            ("startProgress", a_start_progress),
            ("setStartProgress:", a_set_start_progress),
            ("endProgress", a_end_progress),
            ("setEndProgress:", a_set_end_progress),
        ],
    },
    ClassTemplate {
        name: "CATiledLayer",
        superclass: Some("CALayer"),
        class_methods: &[("fadeDuration", tiled_fade_duration)],
        instance_methods: &[
            ("tileSize", tiled_tile_size),
            ("setTileSize:", tiled_set_tile_size),
            ("levelsOfDetail", tiled_levels),
            ("setLevelsOfDetail:", tiled_set_levels),
            ("levelsOfDetailBias", tiled_bias),
            ("setLevelsOfDetailBias:", tiled_set_bias),
        ],
    },
    ClassTemplate {
        name: "CAShapeLayer",
        superclass: Some("CALayer"),
        class_methods: &[],
        instance_methods: &[
            ("init", s_init),
            ("path", s_path),
            ("setPath:", s_set_path),
            ("fillColor", s_fill),
            ("setFillColor:", s_set_fill),
            ("strokeColor", s_stroke),
            ("setStrokeColor:", s_set_stroke),
            ("lineWidth", s_line_width),
            ("setLineWidth:", s_set_line_width),
            ("strokeStart", s_stroke_start),
            ("setStrokeStart:", s_set_stroke_start),
            ("strokeEnd", s_stroke_end),
            ("setStrokeEnd:", s_set_stroke_end),
            ("miterLimit", s_miter),
            ("setMiterLimit:", s_set_miter),
            ("lineDashPattern", s_dash),
            ("setLineDashPattern:", s_set_dash),
            ("lineCap", s_cap),
            ("setLineCap:", s_set_cap),
            ("lineJoin", s_join),
            ("setLineJoin:", s_set_join),
            ("fillRule", s_rule),
            ("setFillRule:", s_set_rule),
            ("drawInContext:", s_draw_in_context),
        ],
    },
    ClassTemplate {
        name: "UIBezierPath",
        superclass: Some("NSObject"),
        class_methods: &[
            ("bezierPath", c_bezier_path),
            ("bezierPathWithRect:", c_bezier_rect),
            ("bezierPathWithOvalInRect:", c_bezier_oval),
            ("bezierPathWithRoundedRect:cornerRadius:", c_bezier_rounded),
            ("bezierPathWithRoundedRect:byRoundingCorners:cornerRadii:", c_bezier_rounded_corners),
            ("bezierPathWithArcCenter:radius:startAngle:endAngle:clockwise:", c_bezier_arc),
            ("bezierPathWithCGPath:", c_bezier_cgpath),
        ],
        instance_methods: &[
            ("moveToPoint:", b_move),
            ("addLineToPoint:", b_line),
            ("addArcWithCenter:radius:startAngle:endAngle:clockwise:", b_arc),
            ("addCurveToPoint:controlPoint1:controlPoint2:", b_curve),
            ("addQuadCurveToPoint:controlPoint:", b_quad),
            ("closePath", b_close),
            ("removeAllPoints", b_remove_all),
            ("appendPath:", b_append),
            ("CGPath", b_cgpath),
            ("setCGPath:", b_set_cgpath),
            ("applyTransform:", b_apply_transform),
            ("bounds", b_bounds),
            ("currentPoint", b_current_point),
            ("isEmpty", b_is_empty),
            ("containsPoint:", b_contains),
            ("usesEvenOddFillRule", b_even_odd),
            ("setUsesEvenOddFillRule:", b_set_even_odd),
            ("fill", b_fill),
            ("fillWithBlendMode:alpha:", b_fill_blend),
            ("stroke", b_stroke),
            ("addClip", b_add_clip),
            ("lineWidth", b_line_width),
            ("setLineWidth:", b_set_line_width),
            ("lineCapStyle", b_cap),
            ("setLineCapStyle:", b_set_cap),
            ("lineJoinStyle", b_join),
            ("setLineJoinStyle:", b_set_join),
            ("miterLimit", b_miter),
            ("setMiterLimit:", b_set_miter),
            ("flatness", b_flatness),
            ("setFlatness:", b_set_flatness),
            ("copyWithZone:", b_copy),
            ("dealloc", b_dealloc),
        ],
    },
];

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "CALayer",
    class_methods: &[],
    instance_methods: &[
        ("addAnimation:forKey:", l_add_animation),
        ("animationForKey:", l_animation_for_key),
        ("animationKeys", l_animation_keys),
        ("removeAnimationForKey:", l_remove_animation),
        ("removeAllAnimations", l_remove_all),
    ],
}];

#[derive(serde::Serialize, serde::Deserialize)]
struct Tiling {
    tile: Size,
    levels: u32,
    bias: u32,
}

impl Default for Tiling {
    fn default() -> Self {
        Tiling { tile: Size { w: 256.0, h: 256.0 }, levels: 1, bias: 0 }
    }
}

fn tiled_fade_duration(m: &mut Machine) {
    m.ret_f64(0.25);
}

fn tiled_tile_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let s = ext::<Tiling>(m, this).tile;
    m.ret_struct(dest, s);
}

fn tiled_set_tile_size(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Size) = m.args();
    ext::<Tiling>(m, this).tile = s;
}

fn tiled_levels(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<Tiling>(m, this).levels;
    m.ret_u32(r);
}

fn tiled_set_levels(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    ext::<Tiling>(m, this).levels = v;
}

fn tiled_bias(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<Tiling>(m, this).bias;
    m.ret_u32(r);
}

fn tiled_set_bias(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    ext::<Tiling>(m, this).bias = v;
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn even_odd_paths_leave_nested_holes() {
        let mut b = Bench::new();
        let outer = b.class_msg("UIBezierPath", "bezierPathWithRect:", &[0, 0, 100f32.to_bits(), 100f32.to_bits()]);
        let inner = b.class_msg("UIBezierPath", "bezierPathWithRect:", &[25f32.to_bits(), 25f32.to_bits(), 50f32.to_bits(), 50f32.to_bits()]);
        b.msg(outer, "appendPath:", &[inner]);
        let centre = [50f32.to_bits(), 50f32.to_bits()];
        let rim = [10f32.to_bits(), 10f32.to_bits()];
        assert_eq!(b.msg(outer, "containsPoint:", &centre) & 0xff, 1);
        b.msg(outer, "setUsesEvenOddFillRule:", &[1]);
        assert_eq!(b.msg(outer, "usesEvenOddFillRule", &[]) & 0xff, 1);
        assert_eq!(b.msg(outer, "containsPoint:", &centre) & 0xff, 0);
        assert_eq!(b.msg(outer, "containsPoint:", &rim) & 0xff, 1);
        let copy = b.msg(outer, "copy", &[]);
        assert_eq!(b.msg(copy, "usesEvenOddFillRule", &[]) & 0xff, 1);
    }
}
