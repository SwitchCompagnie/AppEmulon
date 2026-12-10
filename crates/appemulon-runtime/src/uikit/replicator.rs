use super::color::ColorData;
use super::geometry::{Affine, Rect};
use super::layer::{affine_of_3d, IDENTITY3D};
use super::{ext, ext_get, ext_take};
use crate::abi::ArgCursor;
use crate::objc::{self, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct ReplicatorData {
    count: i32,
    transform: [f32; 16],
    delay: f64,
    color: Id,
    offsets: [f32; 4],
    preserves_depth: bool,
}

impl Default for ReplicatorData {
    fn default() -> Self {
        ReplicatorData { count: 1, transform: IDENTITY3D, delay: 0.0, color: NIL, offsets: [0.0; 4], preserves_depth: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instances {
    pub count: usize,
    pub step: Affine,
    pub delay: f64,
    pub color: [f32; 4],
    pub offsets: [f32; 4],
}

impl Instances {
    pub fn color_of(&self, k: usize) -> [f32; 4] {
        let mut c = [0.0; 4];
        for (i, v) in c.iter_mut().enumerate() {
            *v = (self.color[i] + self.offsets[i] * k as f32).clamp(0.0, 1.0);
        }
        c
    }

    pub fn tint_of(&self, k: usize) -> [f32; 4] {
        let c = self.color_of(k);
        [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
    }
}

fn data(m: &mut Machine, this: Id) -> &mut ReplicatorData {
    ext::<ReplicatorData>(m, this)
}

pub fn step_about_center(bounds: Rect, t: &[f32; 16]) -> Affine {
    let cx = bounds.x + bounds.w / 2.0;
    let cy = bounds.y + bounds.h / 2.0;
    Affine::translate(-cx, -cy).concat(&affine_of_3d(t)).concat(&Affine::translate(cx, cy))
}

pub fn instances(m: &Machine, layer: Id, bounds: Rect) -> Option<Instances> {
    let d = ext_get::<ReplicatorData>(m, layer)?;
    let c = if d.color == NIL { ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 } } else { super::color::color_of(m, d.color) };
    Some(Instances {
        count: d.count.max(0) as usize,
        step: step_about_center(bounds, &d.transform),
        delay: d.delay,
        color: [c.r, c.g, c.b, c.a],
        offsets: d.offsets,
    })
}

fn r_init(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let cls = objc::class_named(m, "CALayer");
    let imp = m.objc.lookup_imp(cls, sel).unwrap_or(0);
    let r = objc::call_imp(m, imp, &[this, sel]).0;
    if r != NIL {
        data(m, r);
    }
    m.ret_u32(r);
}

fn r_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ReplicatorData>(m, this) {
        objc::release(m, d.color);
    }
    let cls = objc::class_named(m, "CALayer");
    let imp = m.objc.lookup_imp(cls, sel).unwrap_or(0);
    objc::call_imp(m, imp, &[this, sel]);
}

fn r_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).count;
    m.ret_i32(r);
}

fn r_set_count(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    data(m, this).count = v;
}

fn r_transform(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = data(m, this).transform;
    for (i, f) in t.iter().enumerate() {
        m.mem_mut().write_f32(dest + i as u32 * 4, *f);
    }
}

fn r_set_transform(m: &mut Machine) {
    let this = m.cpu.reg(0);
    let mut c = ArgCursor::new(m, 2);
    let mut t = [0f32; 16];
    for v in t.iter_mut() {
        *v = f32::from_bits(c.word(m));
    }
    data(m, this).transform = t;
}

fn r_delay(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).delay;
    m.ret_f64(r);
}

fn r_set_delay(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    data(m, this).delay = v;
}

fn r_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if data(m, this).color == NIL {
        let white = super::color::new_color(m, ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
        data(m, this).color = white;
    }
    let r = data(m, this).color;
    m.ret_u32(r);
}

fn r_set_color(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut data(m, this).color, c);
    objc::release(m, old);
}

macro_rules! offset_prop {
    ($get:ident, $set:ident, $idx:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = data(m, this).offsets[$idx];
            m.ret_f32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f32) = m.args();
            data(m, this).offsets[$idx] = v;
                }
    };
}

offset_prop!(r_red, r_set_red, 0);
offset_prop!(r_green, r_set_green, 1);
offset_prop!(r_blue, r_set_blue, 2);
offset_prop!(r_alpha, r_set_alpha, 3);

fn r_preserves_depth(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).preserves_depth;
    m.ret_bool(r);
}

fn r_set_preserves_depth(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).preserves_depth = v;
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "CAReplicatorLayer",
    superclass: Some("CALayer"),
    class_methods: &[],
    instance_methods: &[
        ("init", r_init),
        ("dealloc", r_dealloc),
        ("instanceCount", r_count),
        ("setInstanceCount:", r_set_count),
        ("instanceTransform", r_transform),
        ("setInstanceTransform:", r_set_transform),
        ("instanceDelay", r_delay),
        ("setInstanceDelay:", r_set_delay),
        ("instanceColor", r_color),
        ("setInstanceColor:", r_set_color),
        ("instanceRedOffset", r_red),
        ("setInstanceRedOffset:", r_set_red),
        ("instanceGreenOffset", r_green),
        ("setInstanceGreenOffset:", r_set_green),
        ("instanceBlueOffset", r_blue),
        ("setInstanceBlueOffset:", r_set_blue),
        ("instanceAlphaOffset", r_alpha),
        ("setInstanceAlphaOffset:", r_set_alpha),
        ("preservesDepth", r_preserves_depth),
        ("setPreservesDepth:", r_set_preserves_depth),
    ],
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn instance_colours_step_by_the_offsets_and_clamp() {
        let r = Instances { count: 3, step: Affine::IDENTITY, delay: 0.0, color: [1.0, 0.5, 0.2, 1.0], offsets: [-0.4, 0.3, 0.0, -0.25] };
        assert_eq!(r.color_of(0), [1.0, 0.5, 0.2, 1.0]);
        let c2 = r.color_of(2);
        assert!((c2[0] - 0.2).abs() < 1e-6 && (c2[1] - 1.0).abs() < 1e-6 && (c2[3] - 0.5).abs() < 1e-6);
        assert_eq!(r.color_of(5)[1], 1.0);
        let t = r.tint_of(2);
        assert!((t[0] - 0.1).abs() < 1e-6 && (t[3] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn instance_transform_turns_about_the_replicator_centre() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let mut t = IDENTITY3D;
        t[0] = quarter.cos();
        t[1] = quarter.sin();
        t[4] = -quarter.sin();
        t[5] = quarter.cos();
        let step = step_about_center(Rect::new(0.0, 0.0, 100.0, 100.0), &t);
        let (x, y) = step.apply(100.0, 50.0);
        assert!((x - 50.0).abs() < 1e-3 && (y - 100.0).abs() < 1e-3);
        let (cx, cy) = step.apply(50.0, 50.0);
        assert!((cx - 50.0).abs() < 1e-3 && (cy - 50.0).abs() < 1e-3);
    }

    #[test]
    fn replicator_properties_round_trip() {
        let mut b = Bench::new();
        let l = b.class_msg("CAReplicatorLayer", "layer", &[]);
        assert_eq!(b.msg(l, "instanceCount", &[]), 1);
        b.msg(l, "setInstanceCount:", &[36]);
        assert_eq!(b.msg(l, "instanceCount", &[]), 36);
        let mut words = IDENTITY3D.map(f32::to_bits);
        words[12] = 5f32.to_bits();
        b.msg(l, "setInstanceTransform:", &words);
        b.msg(l, "setInstanceAlphaOffset:", &[(-0.1f32).to_bits()]);
        assert_eq!(f32::from_bits(b.msg(l, "instanceAlphaOffset", &[])), -0.1);
        let r = instances(&b.m, l, Rect::new(0.0, 0.0, 10.0, 10.0)).expect("replicator");
        assert_eq!(r.count, 36);
        assert_eq!(r.step.apply(0.0, 0.0), (5.0, 0.0));
        assert_eq!(r.color, [1.0; 4]);
        let white = b.msg(l, "instanceColor", &[]);
        assert_eq!(super::super::color::color_of(&b.m, white).a, 1.0);
        let plain = b.class_msg("CALayer", "layer", &[]);
        assert!(instances(&b.m, plain, Rect::new(0.0, 0.0, 10.0, 10.0)).is_none());
    }
}
