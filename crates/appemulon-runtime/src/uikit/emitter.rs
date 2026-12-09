use super::color::ColorData;
use super::geometry::{Affine, Point, Rect, Size};
use super::{ext, ext_get, ext_take};
use crate::foundation::number::{new_number_autoreleased, number_of, NumberData};
use crate::foundation::string::to_rust;
use crate::foundation::value::ValueData;
use crate::objc::{self, alloc_object, autorelease, msg, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashSet;

const MAX_PARTICLES: usize = 8000;
const MAX_STEP: f64 = 1.0 / 30.0;
const MAX_CATCH_UP: f64 = 0.5;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Float,
    Double,
    Bool,
}

const CELL_NUMS: &[(&str, Kind, f64)] = &[
    ("birthRate", Kind::Float, 0.0),
    ("lifetime", Kind::Float, 0.0),
    ("lifetimeRange", Kind::Float, 0.0),
    ("emissionLatitude", Kind::Float, 0.0),
    ("emissionLongitude", Kind::Float, 0.0),
    ("emissionRange", Kind::Float, 0.0),
    ("velocity", Kind::Float, 0.0),
    ("velocityRange", Kind::Float, 0.0),
    ("xAcceleration", Kind::Float, 0.0),
    ("yAcceleration", Kind::Float, 0.0),
    ("zAcceleration", Kind::Float, 0.0),
    ("scale", Kind::Float, 1.0),
    ("scaleRange", Kind::Float, 0.0),
    ("scaleSpeed", Kind::Float, 0.0),
    ("spin", Kind::Float, 0.0),
    ("spinRange", Kind::Float, 0.0),
    ("redRange", Kind::Float, 0.0),
    ("greenRange", Kind::Float, 0.0),
    ("blueRange", Kind::Float, 0.0),
    ("alphaRange", Kind::Float, 0.0),
    ("redSpeed", Kind::Float, 0.0),
    ("greenSpeed", Kind::Float, 0.0),
    ("blueSpeed", Kind::Float, 0.0),
    ("alphaSpeed", Kind::Float, 0.0),
    ("contentsScale", Kind::Float, 1.0),
    ("minificationFilterBias", Kind::Float, 0.0),
    ("beginTime", Kind::Double, 0.0),
    ("duration", Kind::Double, 0.0),
    ("speed", Kind::Float, 1.0),
    ("timeOffset", Kind::Double, 0.0),
    ("repeatCount", Kind::Float, 0.0),
    ("repeatDuration", Kind::Double, 0.0),
    ("enabled", Kind::Bool, 1.0),
    ("autoreverses", Kind::Bool, 0.0),
];

const BIRTH_RATE: usize = 0;
const LIFETIME: usize = 1;
const LIFETIME_RANGE: usize = 2;
const LATITUDE: usize = 3;
const LONGITUDE: usize = 4;
const EMISSION_RANGE: usize = 5;
const VELOCITY: usize = 6;
const VELOCITY_RANGE: usize = 7;
const X_ACCEL: usize = 8;
const Y_ACCEL: usize = 9;
const SCALE: usize = 11;
const SCALE_RANGE: usize = 12;
const SCALE_SPEED: usize = 13;
const SPIN: usize = 14;
const SPIN_RANGE: usize = 15;
const RED_RANGE: usize = 16;
const RED_SPEED: usize = 20;
const CONTENTS_SCALE: usize = 24;
const BEGIN_TIME: usize = 26;
const DURATION: usize = 27;
const SPEED: usize = 28;
const TIME_OFFSET: usize = 29;
const REPEAT_COUNT: usize = 30;
const REPEAT_DURATION: usize = 31;
const ENABLED: usize = 32;
const AUTOREVERSES: usize = 33;

const CELL_OBJS: &[(&str, bool)] = &[
    ("name", true),
    ("color", false),
    ("contents", false),
    ("minificationFilter", true),
    ("magnificationFilter", true),
    ("emitterCells", true),
    ("style", true),
    ("fillMode", true),
];

const NAME: usize = 0;
const COLOR: usize = 1;
const CONTENTS: usize = 2;
const CELLS: usize = 5;

const LAYER_NUMS: &[(&str, Kind, f64)] = &[
    ("birthRate", Kind::Float, 1.0),
    ("lifetime", Kind::Float, 1.0),
    ("velocity", Kind::Float, 1.0),
    ("scale", Kind::Float, 1.0),
    ("spin", Kind::Float, 1.0),
    ("emitterZPosition", Kind::Float, 0.0),
    ("emitterDepth", Kind::Float, 0.0),
    ("seed", Kind::Float, 0.0),
    ("preservesDepth", Kind::Bool, 0.0),
];

const L_BIRTH_RATE: usize = 0;
const L_LIFETIME: usize = 1;
const L_VELOCITY: usize = 2;
const L_SCALE: usize = 3;
const L_SPIN: usize = 4;
const L_SEED: usize = 7;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct CellData {
    nums: Vec<f64>,
    objs: Vec<Id>,
    contents_rect: Rect,
}

impl Default for CellData {
    fn default() -> Self {
        CellData { nums: CELL_NUMS.iter().map(|p| p.2).collect(), objs: vec![NIL; CELL_OBJS.len()], contents_rect: super::layer::UNIT_RECT }
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Particle {
    cell: Id,
    age: f32,
    life: f32,
    pos: (f32, f32),
    vel: (f32, f32),
    accel: (f32, f32),
    scale: f32,
    scale_speed: f32,
    angle: f32,
    spin: f32,
    color: [f32; 4],
    color_speed: [f32; 4],
    births: Vec<f32>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Simulation {
    started: Option<f64>,
    last: f64,
    births: Vec<(Id, f32)>,
    particles: Vec<Particle>,
    rng: u64,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct EmitterData {
    nums: Vec<f64>,
    cells: Id,
    shape: Id,
    mode: Id,
    render: Id,
    position: Point,
    size: Size,
    sim: Simulation,
}

impl Default for EmitterData {
    fn default() -> Self {
        EmitterData { nums: LAYER_NUMS.iter().map(|p| p.2).collect(), cells: NIL, shape: NIL, mode: NIL, render: NIL, position: Point::default(), size: Size::default(), sim: Simulation::default() }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Point,
    Line,
    Rectangle,
    Circle,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Points,
    Outline,
    Surface,
}

pub fn shape_named(s: &str) -> Shape {
    match s {
        "line" => Shape::Line,
        "rectangle" | "cuboid" => Shape::Rectangle,
        "circle" | "sphere" => Shape::Circle,
        _ => Shape::Point,
    }
}

pub fn mode_named(s: &str) -> Mode {
    match s {
        "points" => Mode::Points,
        "outline" => Mode::Outline,
        _ => Mode::Surface,
    }
}

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn signed(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

pub fn emission_point(shape: Shape, mode: Mode, center: Point, size: Size, rng: &mut Rng) -> (f32, f32) {
    let (cx, cy) = (center.x, center.y);
    let (hw, hh) = (size.w / 2.0, size.h / 2.0);
    match shape {
        Shape::Point => (cx, cy),
        Shape::Line => match mode {
            Mode::Points => (if rng.next() < 0.5 { cx - hw } else { cx + hw }, cy),
            _ => (cx + rng.signed() * hw, cy),
        },
        Shape::Rectangle => match mode {
            Mode::Points => {
                let corner = (rng.next() * 4.0) as u32;
                (if corner & 1 == 0 { cx - hw } else { cx + hw }, if corner & 2 == 0 { cy - hh } else { cy + hh })
            }
            Mode::Outline => {
                let perimeter = 2.0 * (size.w + size.h);
                if perimeter <= 0.0 {
                    return (cx, cy);
                }
                let d = rng.next() * perimeter;
                if d < size.w {
                    (cx - hw + d, cy - hh)
                } else if d < size.w + size.h {
                    (cx + hw, cy - hh + (d - size.w))
                } else if d < 2.0 * size.w + size.h {
                    (cx + hw - (d - size.w - size.h), cy + hh)
                } else {
                    (cx - hw, cy + hh - (d - 2.0 * size.w - size.h))
                }
            }
            Mode::Surface => (cx + rng.signed() * hw, cy + rng.signed() * hh),
        },
        Shape::Circle => {
            let r = size.w;
            let a = rng.next() * std::f32::consts::TAU;
            match mode {
                Mode::Points => (cx, cy),
                Mode::Outline => (cx + r * a.cos(), cy + r * a.sin()),
                Mode::Surface => {
                    let d = r * rng.next().sqrt();
                    (cx + d * a.cos(), cy + d * a.sin())
                }
            }
        }
    }
}

pub fn emission_direction(latitude: f32, longitude: f32, range: f32, rng: &mut Rng) -> (f32, f32) {
    let axis = [latitude.cos() * longitude.cos(), latitude.cos() * longitude.sin(), latitude.sin()];
    let half = (range / 2.0).clamp(0.0, std::f32::consts::PI);
    if half <= 0.0 {
        return (axis[0], axis[1]);
    }
    let cos_t = 1.0 - rng.next() * (1.0 - half.cos());
    let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
    let phi = rng.next() * std::f32::consts::TAU;
    let helper = if axis[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let u = normalize(cross(axis, helper));
    let v = cross(axis, u);
    let d: Vec<f32> = (0..3).map(|i| axis[i] * cos_t + (u[i] * phi.cos() + v[i] * phi.sin()) * sin_t).collect();
    (d[0], d[1])
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-9);
    [a[0] / l, a[1] / l, a[2] / l]
}

pub fn cell_active(nums: &[f64], local: f64) -> bool {
    if nums[ENABLED] == 0.0 {
        return false;
    }
    let t = (local - nums[BEGIN_TIME]) * nums[SPEED] + nums[TIME_OFFSET];
    if t < 0.0 {
        return false;
    }
    let duration = nums[DURATION];
    if duration <= 0.0 {
        return true;
    }
    let mut active = duration;
    if nums[REPEAT_DURATION] > 0.0 {
        active = nums[REPEAT_DURATION];
    } else if nums[REPEAT_COUNT] > 0.0 {
        active = duration * nums[REPEAT_COUNT];
    }
    if nums[AUTOREVERSES] != 0.0 {
        active *= 2.0;
    }
    t < active
}

fn cell_data(m: &Machine, cell: Id) -> Option<&CellData> {
    ext_get::<CellData>(m, cell)
}

fn cell_mut(m: &mut Machine, cell: Id) -> &mut CellData {
    ext::<CellData>(m, cell)
}

fn emitter(m: &mut Machine, layer: Id) -> &mut EmitterData {
    ext::<EmitterData>(m, layer)
}

fn subcells(m: &mut Machine, cell: Id) -> Vec<Id> {
    let list = cell_data(m, cell).map(|c| c.objs[CELLS]).unwrap_or(NIL);
    if list == NIL {
        Vec::new()
    } else {
        crate::foundation::array::items_of(m, list)
    }
}

pub struct Multipliers {
    pub birth: f32,
    pub life: f32,
    pub velocity: f32,
    pub scale: f32,
    pub spin: f32,
}

pub fn spawn(nums: &[f64], color: ColorData, k: &Multipliers, origin: (f32, f32), subcount: usize, rng: &mut Rng) -> Particle {
    let f = |i: usize| nums[i] as f32;
    let life = ((f(LIFETIME) + rng.signed() * f(LIFETIME_RANGE)) * k.life).max(0.0);
    let speed = (f(VELOCITY) + rng.signed() * f(VELOCITY_RANGE)) * k.velocity;
    let (dx, dy) = emission_direction(f(LATITUDE), f(LONGITUDE), f(EMISSION_RANGE), rng);
    let base = [color.r, color.g, color.b, color.a];
    let mut c = [0f32; 4];
    let mut cs = [0f32; 4];
    for i in 0..4 {
        c[i] = (base[i] + rng.signed() * f(RED_RANGE + i)).clamp(0.0, 1.0);
        cs[i] = f(RED_SPEED + i);
    }
    Particle {
        cell: NIL,
        age: 0.0,
        life,
        pos: origin,
        vel: (dx * speed, dy * speed),
        accel: (f(X_ACCEL), f(Y_ACCEL)),
        scale: (f(SCALE) + rng.signed() * f(SCALE_RANGE)) * k.scale,
        scale_speed: f(SCALE_SPEED) * k.scale,
        angle: 0.0,
        spin: (f(SPIN) + rng.signed() * f(SPIN_RANGE)) * k.spin,
        color: c,
        color_speed: cs,
        births: vec![0.0; subcount],
    }
}

pub fn integrate(p: &mut Particle, dt: f32) {
    p.age += dt;
    p.vel.0 += p.accel.0 * dt;
    p.vel.1 += p.accel.1 * dt;
    p.pos.0 += p.vel.0 * dt;
    p.pos.1 += p.vel.1 * dt;
    p.scale += p.scale_speed * dt;
    p.angle += p.spin * dt;
    for i in 0..4 {
        p.color[i] = (p.color[i] + p.color_speed[i] * dt).clamp(0.0, 1.0);
    }
}

fn cell_color(m: &Machine, cell: &CellData) -> ColorData {
    let c = cell.objs[COLOR];
    if c == NIL {
        ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
    } else {
        super::color::color_of(m, c)
    }
}

fn reachable(m: &mut Machine, roots: &[Id], out: &mut HashSet<Id>) {
    for c in roots {
        if *c != NIL && out.insert(*c) {
            let subs = subcells(m, *c);
            reachable(m, &subs, out);
        }
    }
}

fn step(m: &mut Machine, layer: Id, top: &[Id], sim: &mut Simulation, local: f64, dt: f32, k: &Multipliers) {
    let mut rng = Rng(sim.rng.max(1));
    for p in sim.particles.iter_mut() {
        integrate(p, dt);
    }
    sim.particles.retain(|p| p.age < p.life);
    let mut born = Vec::new();
    for idx in 0..sim.particles.len() {
        let parent = sim.particles[idx].cell;
        let age = sim.particles[idx].age as f64;
        let pos = sim.particles[idx].pos;
        for (j, sub) in subcells(m, parent).into_iter().enumerate() {
            let Some(cd) = cell_data(m, sub).cloned() else { continue };
            if !cell_active(&cd.nums, age) {
                continue;
            }
            let Some(acc) = sim.particles[idx].births.get_mut(j) else { continue };
            *acc += cd.nums[BIRTH_RATE] as f32 * k.birth * dt;
            while *acc >= 1.0 {
                *acc -= 1.0;
                born.push((sub, pos));
            }
        }
    }
    for c in top {
        let Some(cd) = cell_data(m, *c).cloned() else { continue };
        if !cell_active(&cd.nums, local) {
            continue;
        }
        let slot = match sim.births.iter().position(|(x, _)| x == c) {
            Some(i) => i,
            None => {
                sim.births.push((*c, 0.0));
                sim.births.len() - 1
            }
        };
        sim.births[slot].1 += cd.nums[BIRTH_RATE] as f32 * k.birth * dt;
        let (shape, mode, center, size) = {
            let e = emitter(m, layer);
            (e.shape, e.mode, e.position, e.size)
        };
        let shape = shape_named(&string_or(m, shape, "point"));
        let mode = mode_named(&string_or(m, mode, "volume"));
        while sim.births[slot].1 >= 1.0 {
            sim.births[slot].1 -= 1.0;
            let origin = emission_point(shape, mode, center, size, &mut rng);
            born.push((*c, origin));
        }
    }
    for (cell, origin) in born {
        if sim.particles.len() >= MAX_PARTICLES {
            break;
        }
        let Some(cd) = cell_data(m, cell).cloned() else { continue };
        let subcount = subcells(m, cell).len();
        let color = cell_color(m, &cd);
        let mut p = spawn(&cd.nums, color, k, origin, subcount, &mut rng);
        p.cell = cell;
        if p.life > 0.0 {
            sim.particles.push(p);
        }
    }
    sim.rng = rng.0;
}

fn string_or(m: &mut Machine, s: Id, def: &str) -> String {
    if s == NIL {
        def.to_string()
    } else {
        to_rust(m, s)
    }
}

fn advance(m: &mut Machine, layer: Id) {
    let now = super::quartz::media_time(m);
    let (mut sim, nums, cells) = {
        let e = emitter(m, layer);
        (std::mem::take(&mut e.sim), e.nums.clone(), e.cells)
    };
    let top = if cells == NIL { Vec::new() } else { crate::foundation::array::items_of(m, cells) };
    let mut live = HashSet::new();
    reachable(m, &top, &mut live);
    sim.particles.retain(|p| live.contains(&p.cell));
    sim.births.retain(|(c, _)| top.contains(c));
    let k = Multipliers { birth: nums[L_BIRTH_RATE] as f32, life: nums[L_LIFETIME] as f32, velocity: nums[L_VELOCITY] as f32, scale: nums[L_SCALE] as f32, spin: nums[L_SPIN] as f32 };
    let started = match sim.started {
        Some(s) => s,
        None => {
            sim.started = Some(now);
            sim.last = now;
            sim.rng = (nums[L_SEED] as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ layer as u64 ^ 0x2545_f491_4f6c_dd1d;
            now
        }
    };
    let mut from = sim.last.max(now - MAX_CATCH_UP);
    while from < now {
        let dt = (now - from).min(MAX_STEP);
        from += dt;
        step(m, layer, &top, &mut sim, from - started, dt as f32, &k);
    }
    sim.last = now;
    emitter(m, layer).sim = sim;
}

pub fn is_emitter(m: &Machine, layer: Id) -> bool {
    ext_get::<EmitterData>(m, layer).is_some()
}

pub fn particles(m: &Machine, layer: Id) -> Vec<Particle> {
    ext_get::<EmitterData>(m, layer).map(|e| e.sim.particles.clone()).unwrap_or_default()
}

pub fn draw(m: &mut Machine, layer: Id, mx: &Affine, alpha: f32) {
    if !is_emitter(m, layer) {
        return;
    }
    advance(m, layer);
    let render = ext_get::<EmitterData>(m, layer).map(|e| e.render).unwrap_or(NIL);
    let render = string_or(m, render, "unordered");
    let mut list = particles(m, layer);
    if render == "oldestLast" {
        list.reverse();
    }
    let additive = render == "additive";
    if additive {
        super::compositor::set_additive(m, true);
    }
    for p in &list {
        let Some(cd) = cell_data(m, p.cell).cloned() else { continue };
        let img = cd.objs[CONTENTS];
        if img == NIL {
            continue;
        }
        let Some((tex, iw, ih)) = super::compositor::contents_texture(m, p.cell, img) else { continue };
        let r = cd.contents_rect;
        let cs = (cd.nums[CONTENTS_SCALE] as f32).max(1e-3);
        let (w, h) = (iw as f32 * r.w / cs, ih as f32 * r.h / cs);
        let local = Affine::translate(-w / 2.0, -h / 2.0).concat(&Affine::scale(p.scale, p.scale)).concat(&Affine::rotate(p.angle)).concat(&Affine::translate(p.pos.0, p.pos.1));
        let a = p.color[3] * alpha;
        if a <= 0.0 {
            continue;
        }
        let color = [p.color[0] * a, p.color[1] * a, p.color[2] * a, a];
        super::compositor::draw_quad(m, &local.concat(mx), Rect::new(0.0, 0.0, w, h), tex, color, super::layer::contents_uv(r));
    }
    if additive {
        super::compositor::set_additive(m, false);
    }
}

fn find_num(table: &[(&str, Kind, f64)], key: &str) -> Option<usize> {
    table.iter().position(|p| p.0 == key)
}

fn boxed(m: &mut Machine, kind: Kind, v: f64) -> Id {
    let n = match kind {
        Kind::Float => NumberData::Float(v as f32),
        Kind::Double => NumberData::Double(v),
        Kind::Bool => NumberData::Bool(v != 0.0),
    };
    new_number_autoreleased(m, n)
}

fn unboxed(m: &mut Machine, v: Id) -> f64 {
    number_of(m, v).map(|n| n.as_f64()).unwrap_or(0.0)
}

fn value_floats(m: &Machine, v: Id) -> Vec<f32> {
    m.objc.host::<ValueData>(v).map(|d| d.bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()).unwrap_or_default()
}

fn object_kvc_get(m: &mut Machine, this: Id, key: Id) -> u32 {
    let cls = objc::class_named(m, "NSObject");
    let s = objc::sel(m, "valueForKey:");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s, key]).0
}

fn object_kvc_set(m: &mut Machine, this: Id, value: Id, key: Id) {
    crate::foundation::kvo::set_value_for_key(m, this, value, key);
}

fn object_path_call(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let cls = objc::class_named(m, "NSObject");
    let s = objc::sel(m, sel);
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut words = vec![this, s];
    words.extend_from_slice(args);
    objc::call_imp(m, imp, &words).0
}

fn named_cell(m: &mut Machine, list: Id, name: &str) -> Id {
    if list == NIL {
        return NIL;
    }
    for c in crate::foundation::array::items_of(m, list) {
        let n = cell_data(m, c).map(|d| d.objs[NAME]).unwrap_or(NIL);
        if n != NIL && to_rust(m, n) == name {
            return c;
        }
    }
    NIL
}

fn split_cell_path(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("emitterCells.")?;
    let (name, tail) = rest.split_once('.')?;
    Some((name, tail))
}

fn cells_of(m: &Machine, this: Id) -> Id {
    if let Some(e) = ext_get::<EmitterData>(m, this) {
        return e.cells;
    }
    cell_data(m, this).map(|c| c.objs[CELLS]).unwrap_or(NIL)
}

fn set_value_for_key_path(m: &mut Machine) {
    let (this, _sel, value, path): (Id, Sel, Id, Id) = m.args();
    let p = to_rust(m, path);
    if let Some((name, tail)) = split_cell_path(&p) {
        let list = cells_of(m, this);
        let cell = named_cell(m, list, name);
        if cell != NIL {
            let t = crate::foundation::string::new_autoreleased(m, tail);
            msg(m, cell, "setValue:forKeyPath:", &[value, t]);
        }
        return;
    }
    object_path_call(m, this, "setValue:forKeyPath:", &[value, path]);
}

fn value_for_key_path(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    if let Some((name, tail)) = split_cell_path(&p) {
        let list = cells_of(m, this);
        let cell = named_cell(m, list, name);
        let r = if cell == NIL {
            NIL
        } else {
            let t = crate::foundation::string::new_autoreleased(m, tail);
            msg(m, cell, "valueForKeyPath:", &[t])
        };
        m.ret_u32(r);
        return;
    }
    let r = object_path_call(m, this, "valueForKeyPath:", &[path]);
    m.ret_u32(r);
}

fn cell_value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    if let Some(i) = find_num(CELL_NUMS, &k) {
        let v = cell_mut(m, this).nums[i];
        let r = boxed(m, CELL_NUMS[i].1, v);
        m.ret_u32(r);
        return;
    }
    if k == "contentsRect" {
        let r = cell_mut(m, this).contents_rect;
        let v = crate::foundation::value::new_value(m, &[r.x, r.y, r.w, r.h], "{CGRect={CGPoint=ff}{CGSize=ff}}");
        let v = autorelease(m, v);
        m.ret_u32(v);
        return;
    }
    let r = object_kvc_get(m, this, key);
    m.ret_u32(r);
}

fn cell_set_value_for_key(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    if let Some(i) = find_num(CELL_NUMS, &k) {
        let v = unboxed(m, value);
        cell_mut(m, this).nums[i] = v;
        return;
    }
    if k == "contentsRect" {
        let f = value_floats(m, value);
        if f.len() >= 4 {
            cell_mut(m, this).contents_rect = Rect::new(f[0], f[1], f[2], f[3]);
        }
        return;
    }
    object_kvc_set(m, this, value, key);
}

fn layer_value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    if let Some(i) = find_num(LAYER_NUMS, &k) {
        let v = emitter(m, this).nums[i];
        let r = boxed(m, LAYER_NUMS[i].1, v);
        m.ret_u32(r);
        return;
    }
    let pair = match k.as_str() {
        "emitterPosition" => Some((emitter(m, this).position.x, emitter(m, this).position.y, "{CGPoint=ff}")),
        "emitterSize" => Some((emitter(m, this).size.w, emitter(m, this).size.h, "{CGSize=ff}")),
        _ => None,
    };
    if let Some((a, b, ty)) = pair {
        let v = crate::foundation::value::new_value(m, &[a, b], ty);
        let v = autorelease(m, v);
        m.ret_u32(v);
        return;
    }
    let r = object_kvc_get(m, this, key);
    m.ret_u32(r);
}

fn layer_set_value_for_key(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    if let Some(i) = find_num(LAYER_NUMS, &k) {
        let v = unboxed(m, value);
        emitter(m, this).nums[i] = v;
        return;
    }
    if k == "emitterPosition" || k == "emitterSize" {
        let f = value_floats(m, value);
        if f.len() >= 2 {
            let e = emitter(m, this);
            if k == "emitterPosition" {
                e.position = Point { x: f[0], y: f[1] };
            } else {
                e.size = Size { w: f[0], h: f[1] };
            }
        }
        return;
    }
    object_kvc_set(m, this, value, key);
}

macro_rules! cell_num {
    ($get:ident, $set:ident, $idx:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let v = cell_mut(m, this).nums[$idx];
            match CELL_NUMS[$idx].1 {
                Kind::Float => m.ret_f32(v as f32),
                Kind::Double => m.ret_f64(v),
                Kind::Bool => m.ret_bool(v != 0.0),
            }
        }
        fn $set(m: &mut Machine) {
            let v = match CELL_NUMS[$idx].1 {
                Kind::Float => m.args::<(Id, Sel, f32)>().2 as f64,
                Kind::Double => m.args::<(Id, Sel, f64)>().2,
                Kind::Bool => m.args::<(Id, Sel, bool)>().2 as u8 as f64,
            };
            let this: Id = crate::arg(m, 0);
            cell_mut(m, this).nums[$idx] = v;
        }
    };
}

cell_num!(c_birth_rate, c_set_birth_rate, 0);
cell_num!(c_lifetime, c_set_lifetime, 1);
cell_num!(c_lifetime_range, c_set_lifetime_range, 2);
cell_num!(c_latitude, c_set_latitude, 3);
cell_num!(c_longitude, c_set_longitude, 4);
cell_num!(c_emission_range, c_set_emission_range, 5);
cell_num!(c_velocity, c_set_velocity, 6);
cell_num!(c_velocity_range, c_set_velocity_range, 7);
cell_num!(c_x_accel, c_set_x_accel, 8);
cell_num!(c_y_accel, c_set_y_accel, 9);
cell_num!(c_z_accel, c_set_z_accel, 10);
cell_num!(c_scale, c_set_scale, 11);
cell_num!(c_scale_range, c_set_scale_range, 12);
cell_num!(c_scale_speed, c_set_scale_speed, 13);
cell_num!(c_spin, c_set_spin, 14);
cell_num!(c_spin_range, c_set_spin_range, 15);
cell_num!(c_red_range, c_set_red_range, 16);
cell_num!(c_green_range, c_set_green_range, 17);
cell_num!(c_blue_range, c_set_blue_range, 18);
cell_num!(c_alpha_range, c_set_alpha_range, 19);
cell_num!(c_red_speed, c_set_red_speed, 20);
cell_num!(c_green_speed, c_set_green_speed, 21);
cell_num!(c_blue_speed, c_set_blue_speed, 22);
cell_num!(c_alpha_speed, c_set_alpha_speed, 23);
cell_num!(c_contents_scale, c_set_contents_scale, 24);
cell_num!(c_filter_bias, c_set_filter_bias, 25);
cell_num!(c_begin_time, c_set_begin_time, 26);
cell_num!(c_duration, c_set_duration, 27);
cell_num!(c_speed, c_set_speed, 28);
cell_num!(c_time_offset, c_set_time_offset, 29);
cell_num!(c_repeat_count, c_set_repeat_count, 30);
cell_num!(c_repeat_duration, c_set_repeat_duration, 31);
cell_num!(c_enabled, c_set_enabled, 32);
cell_num!(c_autoreverses, c_set_autoreverses, 33);

macro_rules! cell_obj {
    ($get:ident, $set:ident, $idx:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = cell_mut(m, this).objs[$idx];
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL {
                NIL
            } else if CELL_OBJS[$idx].1 {
                msg(m, v, "copy", &[])
            } else {
                objc::retain(m, v)
            };
            let old = std::mem::replace(&mut cell_mut(m, this).objs[$idx], v);
            objc::release(m, old);
            if $idx == CONTENTS {
                super::compositor::forget_view(m, this);
            }
        }
    };
}

cell_obj!(c_name, c_set_name, 0);
cell_obj!(c_color, c_set_color, 1);
cell_obj!(c_contents, c_set_contents, 2);
cell_obj!(c_min_filter, c_set_min_filter, 3);
cell_obj!(c_mag_filter, c_set_mag_filter, 4);
cell_obj!(c_cells, c_set_cells, 5);
cell_obj!(c_style, c_set_style, 6);
cell_obj!(c_fill_mode, c_set_fill_mode, 7);

fn c_contents_rect(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = cell_mut(m, this).contents_rect;
    m.ret_struct(dest, r);
}

fn c_set_contents_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    cell_mut(m, this).contents_rect = r;
}

fn c_emitter_cell(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    *cell_mut(m, this) = CellData::default();
    m.ret_u32(this);
}

fn c_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let data = cell_mut(m, this).clone();
    let cls = objc::isa(m, this);
    let o = alloc_object(m, cls);
    for v in &data.objs {
        objc::retain(m, *v);
    }
    *cell_mut(m, o) = data;
    m.ret_u32(o);
}

fn c_default_value_for_key(m: &mut Machine) {
    let (_cls, _sel, key): (Class, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = match find_num(CELL_NUMS, &k) {
        Some(i) => boxed(m, CELL_NUMS[i].1, CELL_NUMS[i].2),
        None => NIL,
    };
    m.ret_u32(r);
}

fn c_should_archive(m: &mut Machine) {
    let (_cls, _sel, _key): (Class, Sel, Id) = m.args();
    m.ret_bool(true);
}

fn c_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<CellData>(m, this) {
        crate::foundation::util::release_all(m, &d.objs);
    }
    super::compositor::forget_view(m, this);
    let s = objc::sel(m, "dealloc");
    let cls = objc::class_named(m, "NSObject");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

macro_rules! layer_num {
    ($get:ident, $set:ident, $idx:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let v = emitter(m, this).nums[$idx];
            match LAYER_NUMS[$idx].1 {
                Kind::Bool => m.ret_bool(v != 0.0),
                _ => m.ret_f32(v as f32),
            }
        }
        fn $set(m: &mut Machine) {
            let v = match LAYER_NUMS[$idx].1 {
                Kind::Bool => m.args::<(Id, Sel, bool)>().2 as u8 as f64,
                _ => m.args::<(Id, Sel, f32)>().2 as f64,
            };
            let this: Id = crate::arg(m, 0);
            emitter(m, this).nums[$idx] = v;
        }
    };
}

layer_num!(l_birth_rate, l_set_birth_rate, 0);
layer_num!(l_lifetime, l_set_lifetime, 1);
layer_num!(l_velocity, l_set_velocity, 2);
layer_num!(l_scale, l_set_scale, 3);
layer_num!(l_spin, l_set_spin, 4);
layer_num!(l_z_position, l_set_z_position, 5);
layer_num!(l_depth, l_set_depth, 6);
layer_num!(l_preserves_depth, l_set_preserves_depth, 8);

fn l_seed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = emitter(m, this).nums[L_SEED] as u32;
    m.ret_u32(v);
}

fn l_set_seed(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    emitter(m, this).nums[L_SEED] = v as f64;
}

macro_rules! layer_obj {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = emitter(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
            let old = std::mem::replace(&mut emitter(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

layer_obj!(l_cells, l_set_cells, cells);
layer_obj!(l_render_mode, l_set_render_mode, render);

fn l_shape(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = emitter(m, this).shape;
    let r = if s == NIL { crate::foundation::string::get_or_constant(m, "point") } else { s };
    m.ret_u32(r);
}

fn l_set_shape(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut emitter(m, this).shape, v);
    objc::release(m, old);
}

fn l_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = emitter(m, this).mode;
    let r = if s == NIL { crate::foundation::string::get_or_constant(m, "volume") } else { s };
    m.ret_u32(r);
}

fn l_set_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut emitter(m, this).mode, v);
    objc::release(m, old);
}

fn l_position(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = emitter(m, this).position;
    m.ret_struct(dest, r);
}

fn l_set_position(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    emitter(m, this).position = p;
}

fn l_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = emitter(m, this).size;
    m.ret_struct(dest, r);
}

fn l_set_size(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Size) = m.args();
    emitter(m, this).size = s;
}

fn l_init(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let cls = objc::class_named(m, "CALayer");
    let imp = m.objc.lookup_imp(cls, sel).unwrap_or(0);
    let r = objc::call_imp(m, imp, &[this, sel]).0;
    if r != NIL {
        *emitter(m, r) = EmitterData::default();
    }
    m.ret_u32(r);
}

fn l_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(e) = ext_take::<EmitterData>(m, this) {
        crate::foundation::util::release_all(m, &[e.cells, e.shape, e.mode, e.render]);
    }
    let s = objc::sel(m, "dealloc");
    let cls = objc::class_named(m, "CALayer");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

fn string_const(m: &mut Machine, v: &str) -> GuestPtr {
    let s = crate::foundation::string::get_or_constant(m, v);
    let cell = m.alloc_static(4);
    m.mem_mut().write_u32(cell, s);
    cell
}

macro_rules! constants {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { string_const(m, $v) })*
    };
}

constants!(
    k_point => "point", k_line => "line", k_rectangle => "rectangle", k_cuboid => "cuboid", k_circle => "circle", k_sphere => "sphere",
    k_points => "points", k_outline => "outline", k_surface => "surface", k_volume => "volume",
    k_unordered => "unordered", k_oldest_first => "oldestFirst", k_oldest_last => "oldestLast", k_back_to_front => "backToFront", k_additive => "additive",
);

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[
    ("_kCAEmitterLayerPoint", k_point),
    ("_kCAEmitterLayerLine", k_line),
    ("_kCAEmitterLayerRectangle", k_rectangle),
    ("_kCAEmitterLayerCuboid", k_cuboid),
    ("_kCAEmitterLayerCircle", k_circle),
    ("_kCAEmitterLayerSphere", k_sphere),
    ("_kCAEmitterLayerPoints", k_points),
    ("_kCAEmitterLayerOutline", k_outline),
    ("_kCAEmitterLayerSurface", k_surface),
    ("_kCAEmitterLayerVolume", k_volume),
    ("_kCAEmitterLayerUnordered", k_unordered),
    ("_kCAEmitterLayerOldestFirst", k_oldest_first),
    ("_kCAEmitterLayerOldestLast", k_oldest_last),
    ("_kCAEmitterLayerBackToFront", k_back_to_front),
    ("_kCAEmitterLayerAdditive", k_additive),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "CAEmitterCell",
        superclass: Some("NSObject"),
        class_methods: &[("emitterCell", c_emitter_cell), ("defaultValueForKey:", c_default_value_for_key), ("shouldArchiveValueForKey:", c_should_archive)],
        instance_methods: &[
            ("init", c_init),
            ("copy", c_copy),
            ("copyWithZone:", c_copy),
            ("dealloc", c_dealloc),
            ("valueForKey:", cell_value_for_key),
            ("setValue:forKey:", cell_set_value_for_key),
            ("valueForKeyPath:", value_for_key_path),
            ("setValue:forKeyPath:", set_value_for_key_path),
            ("birthRate", c_birth_rate),
            ("setBirthRate:", c_set_birth_rate),
            ("lifetime", c_lifetime),
            ("setLifetime:", c_set_lifetime),
            ("lifetimeRange", c_lifetime_range),
            ("setLifetimeRange:", c_set_lifetime_range),
            ("emissionLatitude", c_latitude),
            ("setEmissionLatitude:", c_set_latitude),
            ("emissionLongitude", c_longitude),
            ("setEmissionLongitude:", c_set_longitude),
            ("emissionRange", c_emission_range),
            ("setEmissionRange:", c_set_emission_range),
            ("velocity", c_velocity),
            ("setVelocity:", c_set_velocity),
            ("velocityRange", c_velocity_range),
            ("setVelocityRange:", c_set_velocity_range),
            ("xAcceleration", c_x_accel),
            ("setXAcceleration:", c_set_x_accel),
            ("yAcceleration", c_y_accel),
            ("setYAcceleration:", c_set_y_accel),
            ("zAcceleration", c_z_accel),
            ("setZAcceleration:", c_set_z_accel),
            ("scale", c_scale),
            ("setScale:", c_set_scale),
            ("scaleRange", c_scale_range),
            ("setScaleRange:", c_set_scale_range),
            ("scaleSpeed", c_scale_speed),
            ("setScaleSpeed:", c_set_scale_speed),
            ("spin", c_spin),
            ("setSpin:", c_set_spin),
            ("spinRange", c_spin_range),
            ("setSpinRange:", c_set_spin_range),
            ("redRange", c_red_range),
            ("setRedRange:", c_set_red_range),
            ("greenRange", c_green_range),
            ("setGreenRange:", c_set_green_range),
            ("blueRange", c_blue_range),
            ("setBlueRange:", c_set_blue_range),
            ("alphaRange", c_alpha_range),
            ("setAlphaRange:", c_set_alpha_range),
            ("redSpeed", c_red_speed),
            ("setRedSpeed:", c_set_red_speed),
            ("greenSpeed", c_green_speed),
            ("setGreenSpeed:", c_set_green_speed),
            ("blueSpeed", c_blue_speed),
            ("setBlueSpeed:", c_set_blue_speed),
            ("alphaSpeed", c_alpha_speed),
            ("setAlphaSpeed:", c_set_alpha_speed),
            ("contentsScale", c_contents_scale),
            ("setContentsScale:", c_set_contents_scale),
            ("minificationFilterBias", c_filter_bias),
            ("setMinificationFilterBias:", c_set_filter_bias),
            ("beginTime", c_begin_time),
            ("setBeginTime:", c_set_begin_time),
            ("duration", c_duration),
            ("setDuration:", c_set_duration),
            ("speed", c_speed),
            ("setSpeed:", c_set_speed),
            ("timeOffset", c_time_offset),
            ("setTimeOffset:", c_set_time_offset),
            ("repeatCount", c_repeat_count),
            ("setRepeatCount:", c_set_repeat_count),
            ("repeatDuration", c_repeat_duration),
            ("setRepeatDuration:", c_set_repeat_duration),
            ("isEnabled", c_enabled),
            ("enabled", c_enabled),
            ("setEnabled:", c_set_enabled),
            ("autoreverses", c_autoreverses),
            ("setAutoreverses:", c_set_autoreverses),
            ("name", c_name),
            ("setName:", c_set_name),
            ("color", c_color),
            ("setColor:", c_set_color),
            ("contents", c_contents),
            ("setContents:", c_set_contents),
            ("minificationFilter", c_min_filter),
            ("setMinificationFilter:", c_set_min_filter),
            ("magnificationFilter", c_mag_filter),
            ("setMagnificationFilter:", c_set_mag_filter),
            ("emitterCells", c_cells),
            ("setEmitterCells:", c_set_cells),
            ("style", c_style),
            ("setStyle:", c_set_style),
            ("fillMode", c_fill_mode),
            ("setFillMode:", c_set_fill_mode),
            ("contentsRect", c_contents_rect),
            ("setContentsRect:", c_set_contents_rect),
        ],
    },
    ClassTemplate {
        name: "CAEmitterLayer",
        superclass: Some("CALayer"),
        class_methods: &[],
        instance_methods: &[
            ("init", l_init),
            ("dealloc", l_dealloc),
            ("valueForKey:", layer_value_for_key),
            ("setValue:forKey:", layer_set_value_for_key),
            ("valueForKeyPath:", value_for_key_path),
            ("setValue:forKeyPath:", set_value_for_key_path),
            ("emitterCells", l_cells),
            ("setEmitterCells:", l_set_cells),
            ("birthRate", l_birth_rate),
            ("setBirthRate:", l_set_birth_rate),
            ("lifetime", l_lifetime),
            ("setLifetime:", l_set_lifetime),
            ("velocity", l_velocity),
            ("setVelocity:", l_set_velocity),
            ("scale", l_scale),
            ("setScale:", l_set_scale),
            ("spin", l_spin),
            ("setSpin:", l_set_spin),
            ("emitterZPosition", l_z_position),
            ("setEmitterZPosition:", l_set_z_position),
            ("emitterDepth", l_depth),
            ("setEmitterDepth:", l_set_depth),
            ("preservesDepth", l_preserves_depth),
            ("setPreservesDepth:", l_set_preserves_depth),
            ("seed", l_seed),
            ("setSeed:", l_set_seed),
            ("emitterShape", l_shape),
            ("setEmitterShape:", l_set_shape),
            ("emitterMode", l_mode),
            ("setEmitterMode:", l_set_mode),
            ("renderMode", l_render_mode),
            ("setRenderMode:", l_set_render_mode),
            ("emitterPosition", l_position),
            ("setEmitterPosition:", l_set_position),
            ("emitterSize", l_size),
            ("setEmitterSize:", l_set_size),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn nums() -> Vec<f64> {
        CELL_NUMS.iter().map(|p| p.2).collect()
    }

    fn unit() -> Multipliers {
        Multipliers { birth: 1.0, life: 1.0, velocity: 1.0, scale: 1.0, spin: 1.0 }
    }

    const WHITE: ColorData = ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

    #[test]
    fn particles_follow_velocity_and_acceleration() {
        let mut n = nums();
        n[LIFETIME] = 2.0;
        n[VELOCITY] = 100.0;
        n[LONGITUDE] = std::f64::consts::FRAC_PI_2;
        n[Y_ACCEL] = 50.0;
        n[SPIN] = 1.0;
        n[SCALE_SPEED] = 0.5;
        n[RED_SPEED + 3] = -0.25;
        let mut rng = Rng(7);
        let mut p = spawn(&n, WHITE, &unit(), (10.0, 20.0), 0, &mut rng);
        assert!((p.vel.0).abs() < 1e-3 && (p.vel.1 - 100.0).abs() < 1e-3);
        for _ in 0..10 {
            integrate(&mut p, 0.1);
        }
        assert!((p.age - 1.0).abs() < 1e-4);
        assert!((p.pos.0 - 10.0).abs() < 1e-3);
        assert!((p.pos.1 - (20.0 + 100.0 + 27.5)).abs() < 1e-2, "{}", p.pos.1);
        assert!((p.angle - 1.0).abs() < 1e-4);
        assert!((p.scale - 1.5).abs() < 1e-4);
        assert!((p.color[3] - 0.75).abs() < 1e-4);
    }

    #[test]
    fn ranges_stay_within_bounds() {
        let mut n = nums();
        n[LIFETIME] = 3.0;
        n[LIFETIME_RANGE] = 1.0;
        n[VELOCITY] = 50.0;
        n[VELOCITY_RANGE] = 10.0;
        n[SCALE] = 0.5;
        n[SCALE_RANGE] = 0.25;
        n[RED_RANGE] = 0.5;
        let half = ColorData { r: 0.5, g: 0.5, b: 0.5, a: 1.0 };
        let mut rng = Rng(99);
        for _ in 0..500 {
            let p = spawn(&n, half, &Multipliers { life: 2.0, ..unit() }, (0.0, 0.0), 0, &mut rng);
            assert!((4.0..=8.0).contains(&p.life));
            let speed = (p.vel.0 * p.vel.0 + p.vel.1 * p.vel.1).sqrt();
            assert!((39.9..=60.1).contains(&speed));
            assert!((0.25..=0.75).contains(&p.scale));
            assert!((0.0..=1.0).contains(&p.color[0]));
        }
    }

    #[test]
    fn emission_range_spreads_directions() {
        let mut rng = Rng(3);
        for _ in 0..200 {
            let (x, y) = emission_direction(0.0, 0.0, 0.5, &mut rng);
            assert!(x > 0.96, "{x} {y}");
        }
        let mut left = 0;
        for _ in 0..400 {
            let (x, _) = emission_direction(0.0, 0.0, std::f32::consts::TAU, &mut rng);
            if x < 0.0 {
                left += 1;
            }
        }
        assert!((120..280).contains(&left), "{left}");
    }

    #[test]
    fn emitter_shapes_place_particles() {
        let mut rng = Rng(11);
        let c = Point { x: 100.0, y: 50.0 };
        let s = Size { w: 40.0, h: 20.0 };
        assert_eq!(emission_point(Shape::Point, Mode::Surface, c, s, &mut rng), (100.0, 50.0));
        for _ in 0..100 {
            let (x, y) = emission_point(Shape::Line, Mode::Surface, c, s, &mut rng);
            assert!((80.0..=120.0).contains(&x) && y == 50.0);
            let (x, y) = emission_point(Shape::Rectangle, Mode::Surface, c, s, &mut rng);
            assert!((80.0..=120.0).contains(&x) && (40.0..=60.0).contains(&y));
            let (x, y) = emission_point(Shape::Rectangle, Mode::Outline, c, s, &mut rng);
            assert!((x - 80.0).abs() < 1e-3 || (x - 120.0).abs() < 1e-3 || (y - 40.0).abs() < 1e-3 || (y - 60.0).abs() < 1e-3);
            let (x, y) = emission_point(Shape::Circle, Mode::Outline, c, s, &mut rng);
            assert!((((x - 100.0).powi(2) + (y - 50.0).powi(2)).sqrt() - 40.0).abs() < 1e-2);
        }
        assert_eq!(shape_named("cuboid"), Shape::Rectangle);
        assert_eq!(mode_named("volume"), Mode::Surface);
    }

    #[test]
    fn cell_timing_limits_emission() {
        let mut n = nums();
        assert!(cell_active(&n, 0.0));
        n[BEGIN_TIME] = 1.0;
        n[DURATION] = 0.5;
        assert!(!cell_active(&n, 0.5));
        assert!(cell_active(&n, 1.2));
        assert!(!cell_active(&n, 1.6));
        n[REPEAT_COUNT] = 2.0;
        assert!(cell_active(&n, 1.9));
        n[ENABLED] = 0.0;
        assert!(!cell_active(&n, 1.2));
    }

    #[test]
    fn emitter_layer_simulates_through_the_runtime() {
        let mut b = crate::testbench::Bench::new();
        let layer = b.class_msg("CAEmitterLayer", "layer", &[]);
        let cell = b.class_msg("CAEmitterCell", "emitterCell", &[]);
        b.msg(cell, "setBirthRate:", &[100f32.to_bits()]);
        b.msg(cell, "setLifetime:", &[1f32.to_bits()]);
        b.msg(cell, "setVelocity:", &[10f32.to_bits()]);
        let name = b.string("spark");
        b.msg(cell, "setName:", &[name]);
        let arr = b.class_msg("NSArray", "arrayWithObject:", &[cell]);
        b.msg(layer, "setEmitterCells:", &[arr]);
        let rate = new_number_autoreleased(&mut b.m, NumberData::Double(0.0));
        let path = b.string("emitterCells.spark.birthRate");
        b.msg(layer, "setValue:forKeyPath:", &[rate, path]);
        let got = b.msg(layer, "valueForKeyPath:", &[path]);
        assert_eq!(number_of(&mut b.m, got).map(|n| n.as_f64()), Some(0.0));
        let r = b.msg(cell, "birthRate", &[]);
        assert_eq!(f32::from_bits(r), 0.0);
        b.msg(cell, "setBirthRate:", &[100f32.to_bits()]);
        let m = &mut b.m;
        advance(m, layer);
        let start = ext_get::<EmitterData>(m, layer).unwrap().sim.started.unwrap();
        let sim = &mut ext::<EmitterData>(m, layer).sim;
        sim.started = Some(start - 0.2);
        sim.last = start - 0.2;
        advance(m, layer);
        let n = particles(m, layer).len();
        assert!((15..=25).contains(&n), "{n}");
    }
}
