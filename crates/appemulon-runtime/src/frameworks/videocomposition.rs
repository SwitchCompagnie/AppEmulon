use super::coremedia::CmTime;
use crate::objc::{self, alloc_object, autorelease, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::uikit::geometry::Size;
use crate::Machine;
use appemulon_cpu::GuestPtr;

const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct TimeRange {
    start: CmTime,
    duration: CmTime,
}

impl TimeRange {
    const INVALID: TimeRange = TimeRange { start: CmTime::INVALID, duration: CmTime::INVALID };

    fn from_args(m: &Machine, first: u32) -> TimeRange {
        TimeRange { start: time_arg(m, first), duration: time_arg(m, first + 6) }
    }

    fn write(&self, m: &mut Machine, p: GuestPtr) {
        self.start.write(m, p);
        self.duration.write(m, p + 24);
    }

    fn contains(&self, t: f64) -> bool {
        let s = self.start.seconds();
        let d = self.duration.seconds();
        if s.is_nan() || d.is_nan() {
            return false;
        }
        t >= s && t < s + d
    }
}

fn time_arg(m: &Machine, first: u32) -> CmTime {
    let w: Vec<u32> = (0..6).map(|i| crate::arg::<u32>(m, first + i)).collect();
    CmTime::from_words(&w)
}

fn affine_arg(m: &Machine, first: u32) -> [f32; 6] {
    std::array::from_fn(|i| crate::arg::<f32>(m, first + i as u32))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CompositionData {
    frame_duration: CmTime,
    render_size: (f32, f32),
    render_scale: f32,
    instructions: Id,
    animation_tool: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct InstructionData {
    time_range: TimeRange,
    background: Id,
    layers: Id,
    post_processing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Ramp<T> {
    At { time: CmTime, value: T },
    Between { from: T, to: T, range: TimeRange },
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LayerData {
    track_id: i32,
    transforms: Vec<Ramp<[f32; 6]>>,
    opacities: Vec<Ramp<f32>>,
}

fn composition(m: &mut Machine, c: Id) -> &mut CompositionData {
    if m.objc.host::<CompositionData>(c).is_none() {
        m.objc.set_host(c, CompositionData { frame_duration: CmTime::INVALID, render_size: (0.0, 0.0), render_scale: 1.0, instructions: NIL, animation_tool: NIL });
    }
    m.objc.host_mut::<CompositionData>(c).expect("video composition")
}

fn instruction(m: &mut Machine, i: Id) -> &mut InstructionData {
    if m.objc.host::<InstructionData>(i).is_none() {
        m.objc.set_host(i, InstructionData { time_range: TimeRange::INVALID, background: NIL, layers: NIL, post_processing: true });
    }
    m.objc.host_mut::<InstructionData>(i).expect("video composition instruction")
}

fn layer(m: &mut Machine, l: Id) -> &mut LayerData {
    if m.objc.host::<LayerData>(l).is_none() {
        m.objc.set_host(l, LayerData { track_id: 0, transforms: Vec::new(), opacities: Vec::new() });
    }
    m.objc.host_mut::<LayerData>(l).expect("video composition layer instruction")
}

fn copy_array(m: &mut Machine, a: Id) -> Id {
    if a == NIL {
        NIL
    } else {
        msg(m, a, "copy", &[])
    }
}

fn new_of(m: &mut Machine, cls: Class, init: fn(&mut Machine, Id)) -> Id {
    let o = alloc_object(m, cls);
    init(m, o);
    autorelease(m, o)
}

fn composition_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = new_of(m, cls, |m, o| {
        composition(m, o);
    });
    m.ret_u32(r);
}

fn composition_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    composition(m, this);
    m.ret_u32(this);
}

fn composition_frame_duration(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = composition(m, this).frame_duration;
    t.write(m, dest);
}

fn composition_set_frame_duration(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let t = time_arg(m, 2);
    composition(m, this).frame_duration = t;
}

fn composition_render_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = composition(m, this).render_size;
    m.ret_struct(dest, Size { w, h });
}

fn composition_set_render_size(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Size) = m.args();
    composition(m, this).render_size = (s.w, s.h);
}

fn composition_render_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = composition(m, this).render_scale;
    m.ret_f32(r);
}

fn composition_set_render_scale(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    composition(m, this).render_scale = v;
}

fn composition_instructions(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = composition(m, this).instructions;
    let r = if r == NIL { crate::foundation::array::new_array_autoreleased(m, &[]) } else { r };
    m.ret_u32(r);
}

fn composition_set_instructions(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let a = copy_array(m, a);
    let old = std::mem::replace(&mut composition(m, this).instructions, a);
    objc::release(m, old);
}

fn composition_animation_tool(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = composition(m, this).animation_tool;
    m.ret_u32(r);
}

fn composition_set_animation_tool(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = objc::retain(m, t);
    let old = std::mem::replace(&mut composition(m, this).animation_tool, t);
    objc::release(m, old);
}

fn composition_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (frame_duration, render_size, render_scale, instructions, animation_tool) = {
        let d = composition(m, this);
        (d.frame_duration, d.render_size, d.render_scale, d.instructions, d.animation_tool)
    };
    let cls = objc::class_named(m, "AVMutableVideoComposition");
    let o = alloc_object(m, cls);
    let instructions = copy_array(m, instructions);
    let animation_tool = objc::retain(m, animation_tool);
    m.objc.set_host(o, CompositionData { frame_duration, render_size, render_scale, instructions, animation_tool });
    m.ret_u32(o);
}

fn composition_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<CompositionData>(this).map(|d| [d.instructions, d.animation_tool]) {
        crate::foundation::util::release_all(m, &d);
    }
    objc::free_object(m, this);
}

fn instruction_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = new_of(m, cls, |m, o| {
        instruction(m, o);
    });
    m.ret_u32(r);
}

fn instruction_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    instruction(m, this);
    m.ret_u32(this);
}

fn instruction_time_range(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = instruction(m, this).time_range;
    r.write(m, dest);
}

fn instruction_set_time_range(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let r = TimeRange::from_args(m, 2);
    instruction(m, this).time_range = r;
}

fn instruction_background(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = instruction(m, this).background;
    m.ret_u32(r);
}

fn instruction_set_background(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut instruction(m, this).background, c);
    objc::release(m, old);
}

fn instruction_layers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = instruction(m, this).layers;
    let r = if r == NIL { crate::foundation::array::new_array_autoreleased(m, &[]) } else { r };
    m.ret_u32(r);
}

fn instruction_set_layers(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let a = copy_array(m, a);
    let old = std::mem::replace(&mut instruction(m, this).layers, a);
    objc::release(m, old);
}

fn instruction_post_processing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = instruction(m, this).post_processing;
    m.ret_bool(r);
}

fn instruction_set_post_processing(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    instruction(m, this).post_processing = v;
}

fn instruction_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<InstructionData>(this).map(|d| [d.background, d.layers]) {
        crate::foundation::util::release_all(m, &d);
    }
    objc::free_object(m, this);
}

fn layer_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = new_of(m, cls, |m, o| {
        layer(m, o);
    });
    m.ret_u32(r);
}

fn layer_new_with_track(m: &mut Machine) {
    let (cls, _sel, track): (Class, Sel, Id) = m.args();
    let id = if track == NIL { 0 } else { msg(m, track, "trackID", &[]) as i32 };
    let r = new_of(m, cls, |m, o| {
        layer(m, o);
    });
    layer(m, r).track_id = id;
    m.ret_u32(r);
}

fn layer_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    layer(m, this);
    m.ret_u32(this);
}

fn layer_track_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = layer(m, this).track_id;
    m.ret_i32(r);
}

fn layer_set_track_id(m: &mut Machine) {
    let (this, _sel, id): (Id, Sel, i32) = m.args();
    layer(m, this).track_id = id;
}

fn layer_set_transform_at(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let value = affine_arg(m, 2);
    let time = time_arg(m, 8);
    layer(m, this).transforms.push(Ramp::At { time, value });
}

fn layer_set_transform_ramp(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let from = affine_arg(m, 2);
    let to = affine_arg(m, 8);
    let range = TimeRange::from_args(m, 14);
    layer(m, this).transforms.push(Ramp::Between { from, to, range });
}

fn layer_set_opacity_at(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let value: f32 = crate::arg(m, 2);
    let time = time_arg(m, 3);
    layer(m, this).opacities.push(Ramp::At { time, value });
}

fn layer_set_opacity_ramp(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let from: f32 = crate::arg(m, 2);
    let to: f32 = crate::arg(m, 3);
    let range = TimeRange::from_args(m, 4);
    layer(m, this).opacities.push(Ramp::Between { from, to, range });
}

struct Found<T> {
    from: T,
    to: T,
    range: TimeRange,
}

fn ramp_at<T: Copy>(ramps: &[Ramp<T>], t: f64, default: T) -> Option<Found<T>> {
    let mut steps: Vec<(f64, T)> = Vec::new();
    for r in ramps {
        match r {
            Ramp::Between { from, to, range } if range.contains(t) => return Some(Found { from: *from, to: *to, range: *range }),
            Ramp::At { time, value } => steps.push((time.seconds(), *value)),
            Ramp::Between { from, range, .. } => steps.push((range.start.seconds(), *from)),
        }
    }
    steps.retain(|(s, _)| !s.is_nan());
    steps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let k = steps.iter().rposition(|(s, _)| *s <= t);
    let infinite = CmTime { value: 0, timescale: 0, flags: super::coremedia::VALID | super::coremedia::POSITIVE_INFINITY, epoch: 0 };
    let ended = ramps.iter().filter_map(|r| match r {
        Ramp::Between { to, range, .. } => {
            let end = range.start.seconds() + range.duration.seconds();
            (end <= t).then_some((end, *to))
        }
        _ => None,
    });
    let latest_step = k.map(|k| steps[k]);
    let latest_end = ended.fold(None::<(f64, T)>, |acc, e| match acc {
        Some(a) if a.0 >= e.0 => Some(a),
        _ => Some(e),
    });
    let value = match (latest_step, latest_end) {
        (Some(s), Some(e)) if e.0 > s.0 => e.1,
        (Some(s), _) => s.1,
        (None, Some(e)) => e.1,
        (None, None) if ramps.is_empty() => return None,
        (None, None) => default,
    };
    let start = latest_step.map(|s| s.0).into_iter().chain(latest_end.map(|e| e.0)).fold(f64::NEG_INFINITY, f64::max);
    let start = if start.is_finite() { CmTime::new((start * 600.0).round() as i64, 600) } else { CmTime::new(0, 600) };
    Some(Found { from: value, to: value, range: TimeRange { start, duration: infinite } })
}

fn write_affine(m: &mut Machine, p: GuestPtr, v: [f32; 6]) {
    if p != 0 {
        for (i, x) in v.iter().enumerate() {
            m.mem_mut().write_u32(p + i as u32 * 4, x.to_bits());
        }
    }
}

fn layer_get_transform_ramp(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let t = time_arg(m, 2).seconds();
    let (start, end, range): (GuestPtr, GuestPtr, GuestPtr) = (crate::arg(m, 8), crate::arg(m, 9), crate::arg(m, 10));
    let found = ramp_at(&layer(m, this).transforms, t, IDENTITY);
    let Some(f) = found else {
        m.ret_bool(false);
        return;
    };
    write_affine(m, start, f.from);
    write_affine(m, end, f.to);
    if range != 0 {
        f.range.write(m, range);
    }
    m.ret_bool(true);
}

fn layer_get_opacity_ramp(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let t = time_arg(m, 2).seconds();
    let (start, end, range): (GuestPtr, GuestPtr, GuestPtr) = (crate::arg(m, 8), crate::arg(m, 9), crate::arg(m, 10));
    let found = ramp_at(&layer(m, this).opacities, t, 1.0);
    let Some(f) = found else {
        m.ret_bool(false);
        return;
    };
    if start != 0 {
        m.mem_mut().write_u32(start, f.from.to_bits());
    }
    if end != 0 {
        m.mem_mut().write_u32(end, f.to.to_bits());
    }
    if range != 0 {
        f.range.write(m, range);
    }
    m.ret_bool(true);
}

fn layer_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (track_id, transforms, opacities) = {
        let d = layer(m, this);
        (d.track_id, d.transforms.clone(), d.opacities.clone())
    };
    let cls = objc::class_named(m, "AVMutableVideoCompositionLayerInstruction");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, LayerData { track_id, transforms, opacities });
    m.ret_u32(o);
}

fn instruction_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (time_range, background, layers, post_processing) = {
        let d = instruction(m, this);
        (d.time_range, d.background, d.layers, d.post_processing)
    };
    let cls = objc::class_named(m, "AVMutableVideoCompositionInstruction");
    let o = alloc_object(m, cls);
    let background = objc::retain(m, background);
    let layers = copy_array(m, layers);
    m.objc.set_host(o, InstructionData { time_range, background, layers, post_processing });
    m.ret_u32(o);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVVideoComposition",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", composition_init),
            ("frameDuration", composition_frame_duration),
            ("renderSize", composition_render_size),
            ("renderScale", composition_render_scale),
            ("instructions", composition_instructions),
            ("animationTool", composition_animation_tool),
            ("copyWithZone:", composition_copy),
            ("mutableCopyWithZone:", composition_copy),
            ("dealloc", composition_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVMutableVideoComposition",
        superclass: Some("AVVideoComposition"),
        class_methods: &[("videoComposition", composition_new)],
        instance_methods: &[
            ("setFrameDuration:", composition_set_frame_duration),
            ("setRenderSize:", composition_set_render_size),
            ("setRenderScale:", composition_set_render_scale),
            ("setInstructions:", composition_set_instructions),
            ("setAnimationTool:", composition_set_animation_tool),
        ],
    },
    ClassTemplate {
        name: "AVVideoCompositionInstruction",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", instruction_init),
            ("timeRange", instruction_time_range),
            ("backgroundColor", instruction_background),
            ("layerInstructions", instruction_layers),
            ("enablePostProcessing", instruction_post_processing),
            ("copyWithZone:", instruction_copy),
            ("mutableCopyWithZone:", instruction_copy),
            ("dealloc", instruction_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVMutableVideoCompositionInstruction",
        superclass: Some("AVVideoCompositionInstruction"),
        class_methods: &[("videoCompositionInstruction", instruction_new)],
        instance_methods: &[
            ("setTimeRange:", instruction_set_time_range),
            ("setBackgroundColor:", instruction_set_background),
            ("setLayerInstructions:", instruction_set_layers),
            ("setEnablePostProcessing:", instruction_set_post_processing),
        ],
    },
    ClassTemplate {
        name: "AVVideoCompositionLayerInstruction",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", layer_init),
            ("trackID", layer_track_id),
            ("getTransformRampForTime:startTransform:endTransform:timeRange:", layer_get_transform_ramp),
            ("getOpacityRampForTime:startOpacity:endOpacity:timeRange:", layer_get_opacity_ramp),
            ("copyWithZone:", layer_copy),
            ("mutableCopyWithZone:", layer_copy),
        ],
    },
    ClassTemplate {
        name: "AVMutableVideoCompositionLayerInstruction",
        superclass: Some("AVVideoCompositionLayerInstruction"),
        class_methods: &[
            ("videoCompositionLayerInstruction", layer_new),
            ("videoCompositionLayerInstructionWithAssetTrack:", layer_new_with_track),
        ],
        instance_methods: &[
            ("setTrackID:", layer_set_track_id),
            ("setTransform:atTime:", layer_set_transform_at),
            ("setTransformRampFromStartTransform:toEndTransform:timeRange:", layer_set_transform_ramp),
            ("setOpacity:atTime:", layer_set_opacity_at),
            ("setOpacityRampFromStartOpacity:toEndOpacity:timeRange:", layer_set_opacity_ramp),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn time_words(value: i64, scale: i32) -> Vec<u32> {
        let t = CmTime::new(value, scale);
        t.bytes().chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    fn opacity(b: &mut Bench, l: Id, value: i64) -> Option<(f32, f32, f64)> {
        let out = b.alloc(56);
        let mut args = time_words(value, 600);
        args.extend([out, out + 4, out + 8]);
        if b.msg(l, "getOpacityRampForTime:startOpacity:endOpacity:timeRange:", &args) & 0xff == 0 {
            return None;
        }
        let start = CmTime::read(&b.m, out + 8).seconds();
        Some((f32::from_bits(b.read_u32(out)), f32::from_bits(b.read_u32(out + 4)), start))
    }

    #[test]
    fn a_video_composition_keeps_its_settings_and_layer_ramps() {
        let mut b = Bench::new();
        let c = b.class_msg("AVMutableVideoComposition", "videoComposition", &[]);
        b.msg(c, "setFrameDuration:", &time_words(1, 30));
        b.msg(c, "setRenderSize:", &[480f32.to_bits(), 320f32.to_bits()]);
        b.msg(c, "setRenderScale:", &[2f32.to_bits()]);
        let ins = b.class_msg("AVMutableVideoCompositionInstruction", "videoCompositionInstruction", &[]);
        let mut range = time_words(0, 600);
        range.extend(time_words(1200, 600));
        b.msg(ins, "setTimeRange:", &range);
        let l = b.class_msg("AVMutableVideoCompositionLayerInstruction", "videoCompositionLayerInstruction", &[]);
        b.msg(l, "setTrackID:", &[2]);
        let mut rot = vec![0f32.to_bits(), 1f32.to_bits(), (-1f32).to_bits(), 0f32.to_bits(), 320f32.to_bits(), 0f32.to_bits()];
        rot.extend(time_words(0, 600));
        b.msg(l, "setTransform:atTime:", &rot);
        let mut fade = vec![1f32.to_bits(), 0f32.to_bits()];
        fade.extend(time_words(600, 600));
        fade.extend(time_words(600, 600));
        b.msg(l, "setOpacityRampFromStartOpacity:toEndOpacity:timeRange:", &fade);
        let layers = crate::foundation::array::new_array_autoreleased(&mut b.m, &[l]);
        b.msg(ins, "setLayerInstructions:", &[layers]);
        let list = crate::foundation::array::new_array_autoreleased(&mut b.m, &[ins]);
        b.msg(c, "setInstructions:", &[list]);

        let d = m_comp(&b, c);
        assert_eq!((d.0, d.1, d.2), (CmTime::new(1, 30), (480.0, 320.0), 2.0));
        assert_eq!(b.msg(l, "trackID", &[]), 2);
        assert_eq!(f32::from_bits(b.msg(c, "renderScale", &[])), 2.0);
        let got = b.msg(c, "instructions", &[]);
        assert_eq!(crate::foundation::array::items_of(&mut b.m, got), vec![ins]);
        let got = b.msg(ins, "layerInstructions", &[]);
        assert_eq!(crate::foundation::array::items_of(&mut b.m, got), vec![l]);

        let out = b.alloc(48 + 48);
        let mut args = time_words(900, 600);
        args.extend([out, out + 24, out + 48]);
        assert_eq!(b.msg(l, "getTransformRampForTime:startTransform:endTransform:timeRange:", &args) & 0xff, 1);
        let t: Vec<f32> = (0..6).map(|i| f32::from_bits(b.read_u32(out + i * 4))).collect();
        assert_eq!(t, vec![0.0, 1.0, -1.0, 0.0, 320.0, 0.0]);

        assert_eq!(opacity(&mut b, l, 300), Some((1.0, 1.0, 0.0)));
        assert_eq!(opacity(&mut b, l, 900), Some((1.0, 0.0, 1.0)));
        assert_eq!(opacity(&mut b, l, 1800), Some((0.0, 0.0, 2.0)));
        let bare = b.class_msg("AVMutableVideoCompositionLayerInstruction", "videoCompositionLayerInstruction", &[]);
        assert_eq!(opacity(&mut b, bare, 0), None);

        let copy = b.msg(c, "copy", &[]);
        let d = m_comp(&b, copy);
        assert_eq!((d.0, d.1, d.2), (CmTime::new(1, 30), (480.0, 320.0), 2.0));
    }

    fn m_comp(b: &Bench, c: Id) -> (CmTime, (f32, f32), f32) {
        let d = b.m.objc.host::<CompositionData>(c).expect("composition");
        (d.frame_duration, d.render_size, d.render_scale)
    }
}
