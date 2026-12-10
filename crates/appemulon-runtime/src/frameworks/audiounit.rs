use super::audio::mixer;
use super::audiofile::{Asbd, LPCM};
use super::mixer::Chunk;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const TYPE_OUTPUT: u32 = u32::from_be_bytes(*b"auou");
const TYPE_MIXER: u32 = u32::from_be_bytes(*b"aumx");
const TYPE_CONVERTER: u32 = u32::from_be_bytes(*b"aufc");
const SUB_CONVERTER: u32 = u32::from_be_bytes(*b"conv");
const SUB_REMOTE_IO: u32 = u32::from_be_bytes(*b"rioc");
const SUB_GENERIC: u32 = u32::from_be_bytes(*b"genr");
const SUB_VOICE_IO: u32 = u32::from_be_bytes(*b"vpio");
const SUB_MULTICHANNEL: u32 = u32::from_be_bytes(*b"mcmx");
const SUB_3D_MIXER: u32 = u32::from_be_bytes(*b"3dem");
const P3D_AZIMUTH: u32 = 0;
const P3D_DISTANCE: u32 = 2;
const P3D_GAIN: u32 = 3;
const P3D_RATE: u32 = 4;
const P3D_ENABLE: u32 = 5;
const MANU_APPLE: u32 = u32::from_be_bytes(*b"appl");

const PROP_CLASS_INFO: u32 = 0;
const PROP_MAKE_CONNECTION: u32 = 1;
const PROP_SAMPLE_RATE: u32 = 2;
const PROP_STREAM_FORMAT: u32 = 8;
const PROP_ELEMENT_COUNT: u32 = 11;
const PROP_LATENCY: u32 = 12;
const PROP_MAX_FRAMES: u32 = 14;
const PROP_CHANNEL_LAYOUT: u32 = 19;
const PROP_SET_RENDER_CALLBACK: u32 = 23;
const LAYOUT_MONO: u32 = (100 << 16) | 1;
const LAYOUT_STEREO: u32 = (101 << 16) | 2;
const LAYOUT_STEREO_HEADPHONES: u32 = (102 << 16) | 2;
const PROP_SHOULD_ALLOCATE: u32 = 51;
const PROP_ENABLE_IO: u32 = 2003;
const PROP_SET_INPUT_CALLBACK: u32 = 2005;
const PROP_IS_RUNNING: u32 = 2011;

const SCOPE_GLOBAL: u32 = 0;
const SCOPE_INPUT: u32 = 1;
const SCOPE_OUTPUT: u32 = 2;

const PARAM_VOLUME: u32 = 0;
const PARAM_ENABLE: u32 = 1;
const PARAM_PAN: u32 = 2;

const ERR_PARAM: i32 = -50;
const ERR_INVALID_PROPERTY: i32 = -10879;
const ERR_INVALID_PARAMETER: i32 = -10878;
const ERR_INVALID_SCOPE: i32 = -10866;
const ERR_INVALID_ELEMENT: i32 = -10877;
const ERR_UNINITIALIZED: i32 = -10867;
const ERR_FORMAT: i32 = -10868;
const ERR_GRAPH_NODE: i32 = -10860;
const ERR_INVALID_PROPERTY_VALUE: i32 = -10851;
const ERR_FAILED_INITIALIZATION: i32 = -10875;

const FLAG_FLOAT: u32 = 1;
const FLAG_BIG_ENDIAN: u32 = 2;
const FLAG_SIGNED: u32 = 4;
const FLAG_NON_INTERLEAVED: u32 = 32;
const RENDER_OUTPUT_IS_SILENCE: u32 = 16;

pub const SLICE_FRAMES: u32 = 512;
const BUFFERED_SECONDS: f64 = 0.12;

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Kind {
    Io,
    Generic,
    Mixer,
    Converter,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Unit {
    kind: Kind,
    formats: HashMap<(u32, u32), Asbd>,
    callbacks: HashMap<u32, (GuestPtr, GuestPtr)>,
    connections: HashMap<u32, (GuestPtr, u32)>,
    params: HashMap<(u32, u32, u32), f32>,
    enable_io: HashMap<(u32, u32), u32>,
    should_allocate: HashMap<(u32, u32), u32>,
    bus_count: u32,
    max_frames: u32,
    initialized: bool,
    running: bool,
    voice: u64,
    sample_time: f64,
    out_buf: GuestPtr,
    out_buf_size: u32,
    conv_buf: Vec<f32>,
    conv_pos: f64,
    bus_resample: HashMap<u32, (Vec<f32>, f64)>,
    notifies: Vec<(GuestPtr, GuestPtr)>,
    three_d: bool,
    input_callback: Option<(GuestPtr, GuestPtr)>,
    listeners: Vec<(u32, GuestPtr, GuestPtr)>,
    #[serde(default)]
    layouts: HashMap<(u32, u32), u32>,
    #[serde(default)]
    subtype: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Graph {
    nodes: Vec<(i32, [u32; 3], GuestPtr)>,
    connections: Vec<(i32, u32, i32, u32)>,
    callbacks: Vec<(i32, u32, GuestPtr, GuestPtr)>,
    opened: bool,
    initialized: bool,
    running: bool,
    next: i32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    components: HashMap<GuestPtr, u32>,
    units: HashMap<GuestPtr, Unit>,
    graphs: HashMap<GuestPtr, Graph>,
    pumping: bool,
    last_pump: f64,
    pump_gap: f64,
}

fn canonical(rate: f64) -> Asbd {
    Asbd {
        rate,
        format: LPCM,
        flags: FLAG_SIGNED | 8 | FLAG_NON_INTERLEAVED | (24 << 7),
        bytes_per_packet: 4,
        frames_per_packet: 1,
        bytes_per_frame: 4,
        channels: 2,
        bits: 32,
    }
}

fn fourcc(v: u32) -> String {
    String::from_utf8_lossy(&v.to_be_bytes()).into_owned()
}

fn kind_of(ty: u32, sub: u32) -> Option<Kind> {
    match (ty, sub) {
        (TYPE_OUTPUT, SUB_REMOTE_IO | SUB_VOICE_IO | 0) => Some(Kind::Io),
        (TYPE_OUTPUT, SUB_GENERIC) => Some(Kind::Generic),
        (TYPE_MIXER, SUB_MULTICHANNEL | SUB_3D_MIXER) => Some(Kind::Mixer),
        (TYPE_CONVERTER, SUB_CONVERTER) => Some(Kind::Converter),
        _ => None,
    }
}

fn component_for(m: &mut Machine, sub: u32) -> GuestPtr {
    if let Some((c, _)) = m.fw.audiounit.components.iter().find(|(_, s)| **s == sub) {
        return *c;
    }
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, sub);
    m.fw.audiounit.components.insert(c, sub);
    c
}

fn find_next(m: &mut Machine) {
    let (prev, desc): (GuestPtr, GuestPtr) = m.args();
    let ty = m.mem().read_u32(desc);
    let sub = m.mem().read_u32(desc + 4);
    let manu = m.mem().read_u32(desc + 8);
    if manu != MANU_APPLE && manu != 0 {
        m.ret_u32(0);
        return;
    }
    if kind_of(ty, sub).is_none() {
        m.crash(&format!("AudioComponentFindNext: component type '{}' subtype '{}' is not implemented yet", fourcc(ty), fourcc(sub)));
    }
    if prev != 0 {
        m.ret_u32(0);
        return;
    }
    let sub = if sub == 0 { SUB_REMOTE_IO } else { sub };
    let r = component_for(m, sub);
    m.ret_u32(r);
}

fn new_unit(m: &mut Machine, sub: u32) -> GuestPtr {
    let kind = match sub {
        SUB_MULTICHANNEL | SUB_3D_MIXER => Kind::Mixer,
        SUB_CONVERTER => Kind::Converter,
        SUB_GENERIC => Kind::Generic,
        _ => Kind::Io,
    };
    let h = m.heap.alloc(16);
    let voice = if kind == Kind::Io { mixer(m).add_stream() } else { 0 };
    m.fw.audiounit.units.insert(
        h,
        Unit {
            kind,
            formats: HashMap::new(),
            callbacks: HashMap::new(),
            connections: HashMap::new(),
            params: HashMap::new(),
            enable_io: HashMap::new(),
            should_allocate: HashMap::new(),
            bus_count: if kind == Kind::Mixer { 8 } else { 1 },
            max_frames: 1156,
            initialized: false,
            running: false,
            voice,
            sample_time: 0.0,
            out_buf: 0,
            out_buf_size: 0,
            conv_buf: Vec::new(),
            conv_pos: 0.0,
            bus_resample: HashMap::new(),
            notifies: Vec::new(),
            three_d: sub == SUB_3D_MIXER,
            input_callback: None,
            listeners: Vec::new(),
            layouts: HashMap::new(),
            subtype: sub,
        },
    );
    h
}

fn instance_new(m: &mut Machine) {
    let (comp, out): (GuestPtr, GuestPtr) = m.args();
    let Some(sub) = m.fw.audiounit.components.get(&comp).copied() else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let h = new_unit(m, sub);
    m.mem_mut().write_u32(out, h);
    m.ret_i32(0);
}

fn dispose_unit(m: &mut Machine, u: GuestPtr) -> bool {
    let Some(unit) = m.fw.audiounit.units.remove(&u) else { return false };
    if unit.kind == Kind::Io {
        mixer(m).remove_stream(unit.voice);
    }
    if unit.out_buf != 0 {
        m.heap.free(unit.out_buf);
    }
    for other in m.fw.audiounit.units.values_mut() {
        other.connections.retain(|_, (src, _)| *src != u);
    }
    m.heap.free(u);
    true
}

fn instance_dispose(m: &mut Machine) {
    let (u,): (GuestPtr,) = m.args();
    let r = if dispose_unit(m, u) { 0 } else { ERR_PARAM };
    m.ret_i32(r);
}

fn component_description(m: &mut Machine) {
    let (comp, desc): (GuestPtr, GuestPtr) = m.args();
    let Some(sub) = m.fw.audiounit.components.get(&comp).copied() else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let ty = match sub {
        SUB_MULTICHANNEL | SUB_3D_MIXER => TYPE_MIXER,
        SUB_CONVERTER => TYPE_CONVERTER,
        _ => TYPE_OUTPUT,
    };
    let words = [ty, sub, MANU_APPLE, 0, 0];
    for (i, w) in words.iter().enumerate() {
        m.mem_mut().write_u32(desc + 4 * i as u32, *w);
    }
    m.ret_i32(0);
}

fn check_scope(m: &Machine, u: GuestPtr, scope: u32, element: u32) -> Result<(), i32> {
    let Some(unit) = m.fw.audiounit.units.get(&u) else { return Err(ERR_PARAM) };
    if scope > SCOPE_OUTPUT {
        return Err(ERR_INVALID_SCOPE);
    }
    let limit = match (unit.kind, scope) {
        (_, SCOPE_GLOBAL) => 1,
        (Kind::Io, _) => 2,
        (Kind::Mixer, SCOPE_INPUT) => unit.bus_count,
        (Kind::Mixer, _) | (Kind::Converter, _) | (Kind::Generic, _) => 1,
    };
    if element >= limit {
        return Err(ERR_INVALID_ELEMENT);
    }
    Ok(())
}

fn format_of(m: &Machine, u: GuestPtr, scope: u32, element: u32) -> Asbd {
    m.fw.audiounit.units.get(&u).and_then(|x| x.formats.get(&(scope, element)).copied()).unwrap_or_else(|| canonical(44100.0))
}

fn set_property(m: &mut Machine) {
    let (u, prop, scope, element, data, size): (GuestPtr, u32, u32, u32, GuestPtr, u32) = m.args();
    if prop == PROP_ELEMENT_COUNT {
        let Some(kind) = m.fw.audiounit.units.get(&u).map(|x| x.kind) else {
            m.ret_i32(ERR_PARAM);
            return;
        };
        let n = m.mem().read_u32(data);
        if kind != Kind::Mixer || scope != SCOPE_INPUT || n == 0 {
            m.ret_i32(ERR_INVALID_PROPERTY);
            return;
        }
        if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
            unit.bus_count = n;
        }
        m.ret_i32(0);
        return;
    }
    if let Err(e) = check_scope(m, u, scope, element) {
        m.ret_i32(e);
        return;
    }
    let status = match prop {
        PROP_STREAM_FORMAT => {
            if size < 40 {
                ERR_PARAM
            } else {
                let f = Asbd::read(m, data);
                if f.format != LPCM {
                    m.crash(&format!("AudioUnitSetProperty(StreamFormat): data format '{}' is not implemented yet", fourcc(f.format)));
                }
                if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                    unit.formats.insert((scope, element), f);
                }
                0
            }
        }
        PROP_SET_RENDER_CALLBACK => {
            let proc_ = if data == 0 { 0 } else { m.mem().read_u32(data) };
            let refcon = if data == 0 { 0 } else { m.mem().read_u32(data + 4) };
            if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                if proc_ == 0 {
                    unit.callbacks.remove(&element);
                } else {
                    unit.callbacks.insert(element, (proc_, refcon));
                }
            }
            0
        }
        PROP_MAKE_CONNECTION => {
            let src = m.mem().read_u32(data);
            let src_bus = m.mem().read_u32(data + 4);
            let dst_bus = m.mem().read_u32(data + 8);
            if src != 0 && !m.fw.audiounit.units.contains_key(&src) {
                ERR_PARAM
            } else {
                if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                    if src == 0 {
                        unit.connections.remove(&dst_bus);
                    } else {
                        unit.connections.insert(dst_bus, (src, src_bus));
                    }
                }
                0
            }
        }
        PROP_SET_INPUT_CALLBACK => {
            if size < 8 {
                ERR_PARAM
            } else {
                let proc_ = m.mem().read_u32(data);
                let refcon = m.mem().read_u32(data + 4);
                if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                    unit.input_callback = if proc_ == 0 { None } else { Some((proc_, refcon)) };
                }
                0
            }
        }
        PROP_ENABLE_IO => {
            let v = m.mem().read_u32(data);
            if element == 1 && v != 0 && !super::mic::host_has_input() {
                ERR_INVALID_PROPERTY_VALUE
            } else {
                if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                    unit.enable_io.insert((scope, element), v);
                }
                0
            }
        }
        PROP_MAX_FRAMES => {
            let v = m.mem().read_u32(data);
            if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                unit.max_frames = v.max(1);
            }
            0
        }
        PROP_SHOULD_ALLOCATE => {
            let v = m.mem().read_u32(data);
            if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                unit.should_allocate.insert((scope, element), v);
            }
            0
        }
        PROP_CHANNEL_LAYOUT => {
            if size < 12 {
                ERR_PARAM
            } else {
                let tag = m.mem().read_u32(data);
                if !matches!(tag, LAYOUT_MONO | LAYOUT_STEREO | LAYOUT_STEREO_HEADPHONES) {
                    m.crash(&format!("AudioUnitSetProperty(AudioChannelLayout) with layout tag {tag:#x} is not implemented yet"));
                }
                let channels = format_of(m, u, scope, element).channels;
                if channels != 0 && channels != tag & 0xffff {
                    ERR_INVALID_PROPERTY_VALUE
                } else {
                    if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                        unit.layouts.insert((scope, element), tag);
                    }
                    0
                }
            }
        }
        PROP_SAMPLE_RATE => {
            let r = m.mem().read_f64(data);
            let mut f = format_of(m, u, scope, element);
            f.rate = r;
            if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                unit.formats.insert((scope, element), f);
            }
            0
        }
        _ => m.crash(&format!("AudioUnitSetProperty: property {prop} is not implemented yet")),
    };
    m.ret_i32(status);
}

fn write_value(m: &mut Machine, data: GuestPtr, size_ptr: GuestPtr, bytes: &[u8]) -> i32 {
    let avail = if size_ptr == 0 { bytes.len() as u32 } else { m.mem().read_u32(size_ptr) };
    if avail < bytes.len() as u32 {
        return ERR_PARAM;
    }
    m.mem_mut().write_bytes(data, bytes);
    if size_ptr != 0 {
        m.mem_mut().write_u32(size_ptr, bytes.len() as u32);
    }
    0
}

fn get_property(m: &mut Machine) {
    let (u, prop, scope, element, data, size_ptr): (GuestPtr, u32, u32, u32, GuestPtr, GuestPtr) = m.args();
    if prop == PROP_ELEMENT_COUNT {
        let Some((kind, n)) = m.fw.audiounit.units.get(&u).map(|x| (x.kind, x.bus_count)) else {
            m.ret_i32(ERR_PARAM);
            return;
        };
        let v = match (kind, scope) {
            (_, SCOPE_GLOBAL) => 1u32,
            (Kind::Io, _) => 2,
            (Kind::Mixer, SCOPE_INPUT) => n,
            (Kind::Mixer, _) | (Kind::Converter, _) | (Kind::Generic, _) => 1,
        };
        let r = write_value(m, data, size_ptr, &v.to_le_bytes());
        m.ret_i32(r);
        return;
    }
    if let Err(e) = check_scope(m, u, scope, element) {
        m.ret_i32(e);
        return;
    }
    let status = match prop {
        PROP_STREAM_FORMAT => {
            let f = format_of(m, u, scope, element);
            let avail = if size_ptr == 0 { 40 } else { m.mem().read_u32(size_ptr) };
            if avail < 40 {
                ERR_PARAM
            } else {
                f.write(m, data);
                if size_ptr != 0 {
                    m.mem_mut().write_u32(size_ptr, 40);
                }
                0
            }
        }
        PROP_SAMPLE_RATE => {
            let r = format_of(m, u, scope, element).rate;
            write_value(m, data, size_ptr, &r.to_le_bytes())
        }
        PROP_MAX_FRAMES => {
            let v = m.fw.audiounit.units.get(&u).map(|x| x.max_frames).unwrap_or(1156);
            write_value(m, data, size_ptr, &v.to_le_bytes())
        }
        PROP_ENABLE_IO => {
            let v = m.fw.audiounit.units.get(&u).and_then(|x| x.enable_io.get(&(scope, element)).copied()).unwrap_or(if element == 0 { 1 } else { 0 });
            write_value(m, data, size_ptr, &v.to_le_bytes())
        }
        PROP_SHOULD_ALLOCATE => {
            let v = m.fw.audiounit.units.get(&u).and_then(|x| x.should_allocate.get(&(scope, element)).copied()).unwrap_or(1);
            write_value(m, data, size_ptr, &v.to_le_bytes())
        }
        PROP_LATENCY => write_value(m, data, size_ptr, &0f64.to_le_bytes()),
        PROP_CHANNEL_LAYOUT => {
            let stored = m.fw.audiounit.units.get(&u).and_then(|x| x.layouts.get(&(scope, element)).copied());
            let tag = stored.unwrap_or(if format_of(m, u, scope, element).channels == 1 { LAYOUT_MONO } else { LAYOUT_STEREO });
            let bytes: Vec<u8> = [tag, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
            write_value(m, data, size_ptr, &bytes)
        }
        PROP_IS_RUNNING => {
            let v = m.fw.audiounit.units.get(&u).map(|x| x.running as u32).unwrap_or(0);
            write_value(m, data, size_ptr, &v.to_le_bytes())
        }
        PROP_CLASS_INFO => {
            let info = class_info(m, u);
            write_value(m, data, size_ptr, &info.to_le_bytes())
        }
        _ => m.crash(&format!("AudioUnitGetProperty: property {prop} is not implemented yet")),
    };
    m.ret_i32(status);
}

fn saved_parameters(unit: &Unit) -> Vec<u8> {
    let mut keys: Vec<(u32, u32)> = unit.params.keys().map(|(_, s, e)| (*s, *e)).collect();
    keys.sort_unstable();
    keys.dedup();
    let mut out = Vec::new();
    for (scope, element) in keys {
        let mut params: Vec<(u32, f32)> = unit.params.iter().filter(|((_, s, e), _)| *s == scope && *e == element).map(|((id, _, _), v)| (*id, *v)).collect();
        params.sort_unstable_by_key(|(id, _)| *id);
        out.extend_from_slice(&scope.to_be_bytes());
        out.extend_from_slice(&element.to_be_bytes());
        out.extend_from_slice(&(params.len() as u32).to_be_bytes());
        for (id, v) in params {
            out.extend_from_slice(&id.to_be_bytes());
            out.extend_from_slice(&v.to_bits().to_be_bytes());
        }
    }
    out
}

fn class_info(m: &mut Machine, u: GuestPtr) -> u32 {
    use crate::foundation::number::{new_number, NumberData};
    let Some(unit) = m.fw.audiounit.units.get(&u) else {
        return 0;
    };
    let ty = match unit.kind {
        Kind::Io | Kind::Generic => TYPE_OUTPUT,
        Kind::Mixer => TYPE_MIXER,
        Kind::Converter => TYPE_CONVERTER,
    };
    let (sub, bytes) = (unit.subtype, saved_parameters(unit));
    let mut pairs = Vec::new();
    for (key, value) in [("version", 0u32), ("type", ty), ("subtype", sub), ("manufacturer", MANU_APPLE)] {
        let k = crate::foundation::string::get_or_constant(m, key);
        let v = new_number(m, NumberData::Int(value as i32 as i64));
        let v = crate::objc::autorelease(m, v);
        pairs.push((k, v));
    }
    let k = crate::foundation::string::get_or_constant(m, "data");
    let d = crate::foundation::data::new_data_autoreleased(m, &bytes);
    pairs.push((k, d));
    let k = crate::foundation::string::get_or_constant(m, "name");
    let n = crate::foundation::string::get_or_constant(m, "Untitled");
    pairs.push((k, n));
    crate::foundation::dictionary::new_dict(m, &pairs)
}

fn get_property_info(m: &mut Machine) {
    let (u, prop, _scope, _element, size_ptr, writable): (GuestPtr, u32, u32, u32, GuestPtr, GuestPtr) = m.args();
    if !m.fw.audiounit.units.contains_key(&u) {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let (size, w) = match prop {
        PROP_STREAM_FORMAT => (40, 1),
        PROP_SAMPLE_RATE | PROP_LATENCY => (8, 1),
        PROP_MAX_FRAMES | PROP_ENABLE_IO | PROP_SHOULD_ALLOCATE | PROP_ELEMENT_COUNT => (4, 1),
        PROP_IS_RUNNING => (4, 0),
        PROP_CLASS_INFO => (4, 1),
        PROP_SET_RENDER_CALLBACK | PROP_SET_INPUT_CALLBACK => (8, 1),
        PROP_MAKE_CONNECTION => (12, 1),
        _ => {
            m.ret_i32(ERR_INVALID_PROPERTY);
            return;
        }
    };
    if size_ptr != 0 {
        m.mem_mut().write_u32(size_ptr, size);
    }
    if writable != 0 {
        m.mem_mut().write_u8(writable, w);
    }
    m.ret_i32(0);
}

fn param_default_3d(id: u32) -> Option<f32> {
    match id {
        0..=2 => Some(0.0),
        P3D_GAIN => Some(0.0),
        P3D_RATE => Some(1.0),
        P3D_ENABLE => Some(1.0),
        6 => Some(-100.0),
        7 => Some(0.0),
        _ => None,
    }
}

fn unit_param_default(m: &Machine, u: GuestPtr, id: u32) -> Option<f32> {
    if m.fw.audiounit.units.get(&u).is_some_and(|x| x.three_d) {
        param_default_3d(id)
    } else {
        param_default(id)
    }
}

fn param_default(id: u32) -> Option<f32> {
    match id {
        PARAM_VOLUME => Some(1.0),
        PARAM_ENABLE => Some(1.0),
        PARAM_PAN => Some(0.0),
        _ => None,
    }
}

fn set_parameter(m: &mut Machine) {
    let (u, id, scope, element, value, _offset): (GuestPtr, u32, u32, u32, f32, u32) = m.args();
    let Some(kind) = m.fw.audiounit.units.get(&u).map(|x| x.kind) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    if kind != Kind::Mixer {
        m.crash(&format!("AudioUnitSetParameter({id}) on a RemoteIO unit is not implemented yet"));
    }
    if unit_param_default(m, u, id).is_none() {
        m.ret_i32(ERR_INVALID_PARAMETER);
        return;
    }
    if let Err(e) = check_scope(m, u, scope, element) {
        m.ret_i32(e);
        return;
    }
    if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
        unit.params.insert((id, scope, element), value);
    }
    m.ret_i32(0);
}

fn get_parameter(m: &mut Machine) {
    let (u, id, scope, element, out): (GuestPtr, u32, u32, u32, GuestPtr) = m.args();
    let Some(def) = unit_param_default(m, u, id) else {
        m.ret_i32(ERR_INVALID_PARAMETER);
        return;
    };
    if let Err(e) = check_scope(m, u, scope, element) {
        m.ret_i32(e);
        return;
    }
    let v = m.fw.audiounit.units.get(&u).and_then(|x| x.params.get(&(id, scope, element)).copied()).unwrap_or(def);
    m.mem_mut().write_f32(out, v);
    m.ret_i32(0);
}

fn initialize_unit(m: &mut Machine, u: GuestPtr) -> i32 {
    let f = format_of(m, u, SCOPE_INPUT, 0);
    if f.bits == 0 || f.channels == 0 || f.bytes_per_frame == 0 {
        return ERR_FORMAT;
    }
    match m.fw.audiounit.units.get_mut(&u) {
        Some(unit) => {
            unit.initialized = true;
            0
        }
        None => ERR_PARAM,
    }
}

fn initialize(m: &mut Machine) {
    let (u,): (GuestPtr,) = m.args();
    let r = initialize_unit(m, u);
    m.ret_i32(r);
}

fn notify_listeners(m: &mut Machine, u: GuestPtr, prop: u32) {
    let procs: Vec<(GuestPtr, GuestPtr)> = m.fw.audiounit.units.get(&u).map(|x| x.listeners.iter().filter(|l| l.0 == prop).map(|l| (l.1, l.2)).collect()).unwrap_or_default();
    for (proc_, refcon) in procs {
        m.call_guest(proc_, &[refcon, u, prop, SCOPE_GLOBAL, 0]);
    }
}

fn add_property_listener(m: &mut Machine) {
    let (u, prop, proc_, refcon): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    match m.fw.audiounit.units.get_mut(&u) {
        Some(x) if proc_ != 0 => {
            x.listeners.push((prop, proc_, refcon));
            m.ret_i32(0);
        }
        _ => m.ret_i32(ERR_PARAM),
    }
}

fn remove_property_listener(m: &mut Machine) {
    let (u, prop, proc_, refcon): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    match m.fw.audiounit.units.get_mut(&u) {
        Some(x) => {
            x.listeners.retain(|l| *l != (prop, proc_, refcon));
            m.ret_i32(0);
        }
        None => m.ret_i32(ERR_PARAM),
    }
}

fn stop_unit(m: &mut Machine, u: GuestPtr) {
    let Some(unit) = m.fw.audiounit.units.get_mut(&u) else { return };
    let was_running = unit.running;
    unit.running = false;
    let (kind, voice) = (unit.kind, unit.voice);
    if kind == Kind::Io {
        mixer(m).with_stream(voice, |s| {
            s.playing = false;
            s.chunks.clear();
            s.pos = 0.0;
        });
    }
    if was_running {
        notify_listeners(m, u, PROP_IS_RUNNING);
    }
}

fn uninitialize(m: &mut Machine) {
    let (u,): (GuestPtr,) = m.args();
    if !m.fw.audiounit.units.contains_key(&u) {
        m.ret_i32(ERR_PARAM);
        return;
    }
    stop_unit(m, u);
    if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
        unit.initialized = false;
    }
    m.ret_i32(0);
}

fn mic_enabled(m: &Machine, u: GuestPtr) -> bool {
    m.fw.audiounit.units.get(&u).is_some_and(|x| x.kind == Kind::Io && x.enable_io.iter().any(|((_, e), v)| *e == 1 && *v != 0))
}

fn start_unit(m: &mut Machine, u: GuestPtr) -> i32 {
    if mic_enabled(m, u) {
        if let Err(e) = super::mic::start(m) {
            eprintln!("appemulon: AudioOutputUnitStart: {e}");
            return ERR_FAILED_INITIALIZATION;
        }
    }
    let Some(unit) = m.fw.audiounit.units.get_mut(&u) else { return ERR_PARAM };
    if !unit.initialized {
        return ERR_UNINITIALIZED;
    }
    let was_running = std::mem::replace(&mut unit.running, true);
    let (kind, voice) = (unit.kind, unit.voice);
    if kind == Kind::Io {
        mixer(m).with_stream(voice, |s| s.playing = true);
    }
    if !was_running {
        notify_listeners(m, u, PROP_IS_RUNNING);
    }
    0
}

fn output_start(m: &mut Machine) {
    let (u,): (GuestPtr,) = m.args();
    let r = start_unit(m, u);
    m.ret_i32(r);
}

fn output_stop(m: &mut Machine) {
    let (u,): (GuestPtr,) = m.args();
    if !m.fw.audiounit.units.contains_key(&u) {
        m.ret_i32(ERR_PARAM);
        return;
    }
    stop_unit(m, u);
    m.ret_i32(0);
}

fn sample(bytes: &[u8], width: usize, flags: u32) -> f32 {
    let mut b = [0u8; 4];
    let big = flags & FLAG_BIG_ENDIAN != 0;
    for (k, v) in bytes.iter().take(width).enumerate() {
        b[if big { width - 1 - k } else { k }] = *v;
    }
    let frac = (flags >> 7) & 0x3f;
    match (width, flags & FLAG_FLOAT != 0) {
        (4, true) => f32::from_le_bytes(b),
        (1, _) if flags & FLAG_SIGNED == 0 => (b[0] as f32 - 128.0) / 128.0,
        (1, _) => b[0] as i8 as f32 / 128.0,
        (2, _) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
        (4, _) if frac > 0 => i32::from_le_bytes(b) as f32 / (1u64 << frac) as f32,
        (3, _) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8388608.0,
        _ => i32::from_le_bytes(b) as f32 / 2147483648.0,
    }
}

fn encode(v: f32, width: usize, flags: u32) -> Vec<u8> {
    let v = v.clamp(-1.0, 1.0);
    let frac = (flags >> 7) & 0x3f;
    let mut out = match (width, flags & FLAG_FLOAT != 0) {
        (4, true) => v.to_le_bytes().to_vec(),
        (1, _) if flags & FLAG_SIGNED == 0 => vec![((v * 127.0).round() as i32 + 128) as u8],
        (1, _) => vec![(v * 127.0).round() as i8 as u8],
        (2, _) => ((v * 32767.0).round() as i16).to_le_bytes().to_vec(),
        (4, _) if frac > 0 => ((v as f64 * (1u64 << frac) as f64).round() as i32).to_le_bytes().to_vec(),
        (3, _) => ((v * 8_388_607.0).round() as i32).to_le_bytes()[..3].to_vec(),
        _ => ((v as f64 * 2_147_483_647.0).round() as i32).to_le_bytes().to_vec(),
    };
    if flags & FLAG_BIG_ENDIAN != 0 {
        out.reverse();
    }
    out
}

fn read_abl(m: &Machine, f: &Asbd, abl: GuestPtr, frames: u32) -> Vec<f32> {
    let width = f.bits.div_ceil(8).max(1) as usize;
    let ch = f.channels.max(1) as usize;
    let nbuf = m.mem().read_u32(abl) as usize;
    let mut out = vec![0f32; frames as usize * 2];
    if f.flags & FLAG_NON_INTERLEAVED != 0 {
        let chans: Vec<Vec<u8>> = (0..nbuf.min(ch))
            .map(|i| {
                let b = abl + 4 + 12 * i as u32;
                let size = m.mem().read_u32(b + 4).min(frames * width as u32);
                let data = m.mem().read_u32(b + 8);
                if data == 0 { Vec::new() } else { m.mem().bytes(data, size).to_vec() }
            })
            .collect();
        for i in 0..frames as usize {
            let l = chans.first().and_then(|c| c.get(i * width..i * width + width)).map(|s| sample(s, width, f.flags)).unwrap_or(0.0);
            let r = if ch > 1 { chans.get(1).and_then(|c| c.get(i * width..i * width + width)).map(|s| sample(s, width, f.flags)).unwrap_or(0.0) } else { l };
            out[i * 2] = l;
            out[i * 2 + 1] = r;
        }
    } else if nbuf > 0 {
        let size = m.mem().read_u32(abl + 8).min(frames * (width * ch) as u32);
        let data = m.mem().read_u32(abl + 12);
        if data != 0 {
            let bytes = m.mem().bytes(data, size);
            for (i, fr) in bytes.chunks_exact(width * ch).enumerate() {
                let l = sample(&fr[..width], width, f.flags);
                let r = if ch > 1 { sample(&fr[width..width * 2], width, f.flags) } else { l };
                out[i * 2] = l;
                out[i * 2 + 1] = r;
            }
        }
    }
    out
}

fn abl_layout(f: &Asbd, frames: u32) -> (u32, u32, u32) {
    let width = f.bits.div_ceil(8).max(1);
    let ch = f.channels.max(1);
    let non_interleaved = f.flags & FLAG_NON_INTERLEAVED != 0;
    let nbuf = if non_interleaved { ch } else { 1 };
    let per_buf = if non_interleaved { frames * width } else { frames * width * ch };
    (nbuf, per_buf, 4 + 12 * nbuf)
}

fn call_callback(m: &mut Machine, u: GuestPtr, bus: u32, proc_: GuestPtr, refcon: GuestPtr, f: &Asbd, frames: u32) -> Vec<f32> {
    let (nbuf, per_buf, header) = abl_layout(f, frames);
    let need = 8 + 64 + header + per_buf * nbuf;
    let scratch = m.heap.alloc(need);
    m.mem_mut().fill(scratch, 0, need);
    let flags = scratch;
    let ts = scratch + 8;
    let abl = ts + 64;
    let data = abl + header;
    let time = m.fw.audiounit.units.get(&u).map(|x| x.sample_time).unwrap_or(0.0);
    let host = (m.now_seconds() * 1e9) as u64;
    m.mem_mut().write_f64(ts, time);
    m.mem_mut().write_u64(ts + 8, host);
    m.mem_mut().write_f64(ts + 16, 1.0);
    m.mem_mut().write_u32(ts + 56, 3);
    m.mem_mut().write_u32(abl, nbuf);
    let non_interleaved = f.flags & FLAG_NON_INTERLEAVED != 0;
    for i in 0..nbuf {
        let b = abl + 4 + 12 * i;
        m.mem_mut().write_u32(b, if non_interleaved { 1 } else { f.channels.max(1) });
        m.mem_mut().write_u32(b + 4, per_buf);
        m.mem_mut().write_u32(b + 8, data + per_buf * i);
    }
    let (status, _) = m.call_guest(proc_, &[refcon, flags, ts, bus, frames, abl]);
    let silent = m.mem().read_u32(flags) & RENDER_OUTPUT_IS_SILENCE != 0;
    let out = if status != 0 || silent { vec![0f32; frames as usize * 2] } else { read_abl(m, f, abl, frames) };
    m.heap.free(scratch);
    out
}

fn source(m: &mut Machine, u: GuestPtr, bus: u32, frames: u32, depth: u32) -> Vec<f32> {
    let (conn, cb) = match m.fw.audiounit.units.get(&u) {
        Some(x) => (x.connections.get(&bus).copied(), x.callbacks.get(&bus).copied()),
        None => return vec![0.0; frames as usize * 2],
    };
    if let Some((src, _)) = conn {
        if depth > 8 {
            m.crash("AudioUnit connections form a cycle");
        }
        let a = format_of(m, src, SCOPE_OUTPUT, 0).rate;
        let b = format_of(m, u, SCOPE_INPUT, bus).rate;
        if (a - b).abs() > 0.5 && a > 0.0 && b > 0.0 {
            return resample_bus(m, u, bus, frames, a / b, |m, n| render_unit(m, src, n, depth + 1));
        }
        return render_unit(m, src, frames, depth + 1);
    }
    match cb {
        Some((proc_, refcon)) => {
            let f = format_of(m, u, SCOPE_INPUT, bus);
            call_callback(m, u, bus, proc_, refcon, &f, frames)
        }
        None => vec![0.0; frames as usize * 2],
    }
}

const RENDER_PRE: u32 = 4;
const RENDER_POST: u32 = 8;

fn render_notify(m: &mut Machine, u: GuestPtr, flag: u32, frames: u32, samples: Option<&[f32]>) {
    let procs = m.fw.audiounit.units.get(&u).map(|x| x.notifies.clone()).unwrap_or_default();
    if procs.is_empty() {
        return;
    }
    let f = format_of(m, u, SCOPE_OUTPUT, 0);
    let (nbuf, per_buf, header) = abl_layout(&f, frames);
    let need = 8 + 64 + header + per_buf * nbuf;
    let scratch = m.heap.alloc(need);
    let flags = scratch;
    let ts = scratch + 8;
    let abl = ts + 64;
    let data = abl + header;
    let width = f.bits.div_ceil(8).max(1) as usize;
    let ch = f.channels.max(1) as usize;
    let non_interleaved = f.flags & FLAG_NON_INTERLEAVED != 0;
    let time = m.fw.audiounit.units.get(&u).map(|x| x.sample_time).unwrap_or(0.0);
    for (proc_, refcon) in procs {
        m.mem_mut().fill(scratch, 0, need);
        m.mem_mut().write_u32(flags, flag);
        m.mem_mut().write_f64(ts, time);
        let host = (m.now_seconds() * 1e9) as u64;
        m.mem_mut().write_u64(ts + 8, host);
        m.mem_mut().write_f64(ts + 16, 1.0);
        m.mem_mut().write_u32(ts + 56, 3);
        m.mem_mut().write_u32(abl, nbuf);
        for i in 0..nbuf {
            let b = abl + 4 + 12 * i;
            m.mem_mut().write_u32(b, if non_interleaved { 1 } else { f.channels.max(1) });
            m.mem_mut().write_u32(b + 4, per_buf);
            m.mem_mut().write_u32(b + 8, data + per_buf * i);
            if let Some(sm) = samples {
                let mut bytes = Vec::with_capacity(per_buf as usize);
                for fr in 0..frames as usize {
                    if non_interleaved {
                        let c = (i as usize).min(1);
                        bytes.extend(encode(sm.get(fr * 2 + c).copied().unwrap_or(0.0), width, f.flags));
                    } else {
                        for c in 0..ch {
                            bytes.extend(encode(sm.get(fr * 2 + c.min(1)).copied().unwrap_or(0.0), width, f.flags));
                        }
                    }
                }
                m.mem_mut().write_bytes(data + per_buf * i, &bytes);
            }
        }
        m.call_guest(proc_, &[refcon, flags, ts, 0, frames, abl]);
    }
    m.heap.free(scratch);
}

fn render_unit(m: &mut Machine, u: GuestPtr, frames: u32, depth: u32) -> Vec<f32> {
    render_notify(m, u, RENDER_PRE, frames, None);
    let out = render_unit_inner(m, u, frames, depth);
    render_notify(m, u, RENDER_POST, frames, Some(&out));
    out
}

fn add_render_notify(m: &mut Machine) {
    let (u, proc_, refcon): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    match m.fw.audiounit.units.get_mut(&u) {
        Some(x) => {
            x.notifies.push((proc_, refcon));
            m.ret_i32(0);
        }
        None => m.ret_i32(ERR_PARAM),
    }
}

fn remove_render_notify(m: &mut Machine) {
    let (u, proc_, refcon): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    match m.fw.audiounit.units.get_mut(&u) {
        Some(x) => {
            x.notifies.retain(|n| *n != (proc_, refcon));
            m.ret_i32(0);
        }
        None => m.ret_i32(ERR_PARAM),
    }
}

fn render_unit_inner(m: &mut Machine, u: GuestPtr, frames: u32, depth: u32) -> Vec<f32> {
    let Some((kind, buses)) = m.fw.audiounit.units.get(&u).map(|x| (x.kind, x.bus_count)) else {
        return vec![0.0; frames as usize * 2];
    };
    let out = match kind {
        Kind::Io | Kind::Generic => source(m, u, 0, frames, depth),
        Kind::Converter => {
            let in_rate = format_of(m, u, SCOPE_INPUT, 0).rate.max(1.0);
            let out_rate = format_of(m, u, SCOPE_OUTPUT, 0).rate.max(1.0);
            let step = in_rate / out_rate;
            let mut out = Vec::with_capacity(frames as usize * 2);
            for _ in 0..frames {
                let (have, pos) = m.fw.audiounit.units.get(&u).map(|x| (x.conv_buf.len() / 2, x.conv_pos)).unwrap_or((0, 0.0));
                if pos as usize + 1 >= have {
                    let need = ((frames as f64 * step).ceil() as u32 + 2).max(64);
                    let more = source(m, u, 0, need, depth);
                    if let Some(x) = m.fw.audiounit.units.get_mut(&u) {
                        x.conv_buf.extend_from_slice(&more);
                    }
                }
                let Some(x) = m.fw.audiounit.units.get_mut(&u) else { break };
                let i = x.conv_pos as usize;
                let t = (x.conv_pos - x.conv_pos.floor()) as f32;
                let n = x.conv_buf.len() / 2;
                for c in 0..2 {
                    let a = x.conv_buf.get(i * 2 + c).copied().unwrap_or(0.0);
                    let b = if i + 1 < n { x.conv_buf[(i + 1) * 2 + c] } else { a };
                    out.push(a + (b - a) * t);
                }
                x.conv_pos += step;
            }
            if let Some(x) = m.fw.audiounit.units.get_mut(&u) {
                let k = (x.conv_pos as usize).min(x.conv_buf.len() / 2);
                x.conv_buf.drain(..k * 2);
                x.conv_pos -= k as f64;
            }
            out
        }
        Kind::Mixer if m.fw.audiounit.units.get(&u).is_some_and(|x| x.three_d) => {
            let mut acc = vec![0f32; frames as usize * 2];
            let out_rate = format_of(m, u, SCOPE_OUTPUT, 0).rate;
            for bus in 0..buses {
                let p = |m: &Machine, id: u32| m.fw.audiounit.units.get(&u).and_then(|x| x.params.get(&(id, SCOPE_INPUT, bus)).copied()).unwrap_or(param_default_3d(id).unwrap_or(0.0));
                if p(m, P3D_ENABLE) == 0.0 {
                    continue;
                }
                let has_input = m.fw.audiounit.units.get(&u).is_some_and(|x| x.callbacks.contains_key(&bus) || x.connections.contains_key(&bus));
                if !has_input {
                    continue;
                }
                let rate = p(m, P3D_RATE);
                if (rate - 1.0).abs() > 1e-3 {
                    m.crash(&format!("3D mixer playback rate {rate} on bus {bus} is not implemented yet"));
                }
                let in_rate = format_of(m, u, SCOPE_INPUT, bus).rate;
                if (in_rate - out_rate).abs() > 0.5 {
                    m.crash(&format!("3D mixer input bus {bus} at {in_rate} Hz with output at {out_rate} Hz (sample rate conversion) is not implemented yet"));
                }
                let gain = 10f32.powf(p(m, P3D_GAIN) / 20.0);
                let distance = p(m, P3D_DISTANCE);
                let atten = if distance > 1.0 { 1.0 / distance } else { 1.0 };
                let pan = p(m, P3D_AZIMUTH).to_radians().sin().clamp(-1.0, 1.0);
                let (gl, gr) = ((1.0 - pan).min(1.0) * gain * atten, (1.0 + pan).min(1.0) * gain * atten);
                let s = source(m, u, bus, frames, depth);
                for i in 0..frames as usize {
                    acc[i * 2] += s[i * 2] * gl;
                    acc[i * 2 + 1] += s[i * 2 + 1] * gr;
                }
            }
            let master_db = m.fw.audiounit.units.get(&u).and_then(|x| x.params.get(&(P3D_GAIN, SCOPE_OUTPUT, 0)).copied()).unwrap_or(0.0);
            let master = 10f32.powf(master_db / 20.0);
            for v in acc.iter_mut() {
                *v *= master;
            }
            acc
        }
        Kind::Mixer => {
            let mut acc = vec![0f32; frames as usize * 2];
            let out_rate = format_of(m, u, SCOPE_OUTPUT, 0).rate;
            for bus in 0..buses {
                let p = |m: &Machine, id: u32| m.fw.audiounit.units.get(&u).and_then(|x| x.params.get(&(id, SCOPE_INPUT, bus)).copied()).unwrap_or(param_default(id).unwrap_or(0.0));
                if p(m, PARAM_ENABLE) == 0.0 {
                    continue;
                }
                let has_input = m.fw.audiounit.units.get(&u).is_some_and(|x| x.callbacks.contains_key(&bus) || x.connections.contains_key(&bus));
                if !has_input {
                    continue;
                }
                let in_rate = format_of(m, u, SCOPE_INPUT, bus).rate;
                if (in_rate - out_rate).abs() > 0.5 {
                    m.crash(&format!("multichannel mixer input bus {bus} at {in_rate} Hz with output at {out_rate} Hz (sample rate conversion) is not implemented yet"));
                }
                let vol = p(m, PARAM_VOLUME);
                let pan = p(m, PARAM_PAN).clamp(-1.0, 1.0);
                let (gl, gr) = ((1.0 - pan).min(1.0) * vol, (1.0 + pan).min(1.0) * vol);
                let s = source(m, u, bus, frames, depth);
                for i in 0..frames as usize {
                    acc[i * 2] += s[i * 2] * gl;
                    acc[i * 2 + 1] += s[i * 2 + 1] * gr;
                }
            }
            let master = m.fw.audiounit.units.get(&u).and_then(|x| x.params.get(&(PARAM_VOLUME, SCOPE_OUTPUT, 0)).copied()).unwrap_or(1.0);
            for v in acc.iter_mut() {
                *v *= master;
            }
            acc
        }
    };
    if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
        unit.sample_time += frames as f64;
    }
    out
}

fn render(m: &mut Machine) {
    let (u, _flags, _ts, bus, frames, abl): (GuestPtr, GuestPtr, GuestPtr, u32, u32, GuestPtr) = m.args();
    let Some(kind) = m.fw.audiounit.units.get(&u).map(|x| x.kind) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let (f, samples) = if kind == Kind::Io && bus == 1 {
        if !mic_enabled(m, u) {
            m.ret_i32(ERR_INVALID_ELEMENT);
            return;
        }
        let f = format_of(m, u, SCOPE_OUTPUT, 1);
        let mono = super::mic::read(m, frames as usize, f.rate);
        (f, mono.iter().flat_map(|s| [*s, *s]).collect::<Vec<f32>>())
    } else {
        (format_of(m, u, SCOPE_OUTPUT, 0), render_unit(m, u, frames, 0))
    };
    let width = f.bits.div_ceil(8).max(1) as usize;
    let ch = f.channels.max(1) as usize;
    let (nbuf, per_buf, _) = abl_layout(&f, frames);
    let have = m.mem().read_u32(abl);
    if have < nbuf {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let non_interleaved = f.flags & FLAG_NON_INTERLEAVED != 0;
    for i in 0..nbuf {
        let b = abl + 4 + 12 * i;
        let mut data = m.mem().read_u32(b + 8);
        if data == 0 {
            let need = per_buf * nbuf;
            let cur = m.fw.audiounit.units.get(&u).map(|x| (x.out_buf, x.out_buf_size)).unwrap_or((0, 0));
            let base = if cur.1 >= need {
                cur.0
            } else {
                if cur.0 != 0 {
                    m.heap.free(cur.0);
                }
                let p = m.heap.alloc(need);
                if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
                    unit.out_buf = p;
                    unit.out_buf_size = need;
                }
                p
            };
            data = base + per_buf * i;
            m.mem_mut().write_u32(b + 8, data);
        }
        let mut bytes = Vec::with_capacity(per_buf as usize);
        for fr in 0..frames as usize {
            if non_interleaved {
                let c = (i as usize).min(1);
                bytes.extend(encode(samples[fr * 2 + c], width, f.flags));
            } else {
                for c in 0..ch {
                    bytes.extend(encode(samples[fr * 2 + c.min(1)], width, f.flags));
                }
            }
        }
        m.mem_mut().write_bytes(data, &bytes);
        m.mem_mut().write_u32(b + 4, per_buf);
    }
    m.ret_i32(0);
}

fn pull(m: &mut Machine, u: GuestPtr) -> Option<u32> {
    let (max_frames, voice) = {
        let unit = m.fw.audiounit.units.get(&u)?;
        (unit.max_frames, unit.voice)
    };
    let frames = SLICE_FRAMES.min(max_frames);
    let rate = format_of(m, u, SCOPE_INPUT, 0).rate.round().max(1.0) as u32;
    let input = m.fw.audiounit.units.get(&u).and_then(|x| x.input_callback);
    if let (Some((proc_, refcon)), true) = (input, mic_enabled(m, u)) {
        let scratch = m.heap.alloc(72);
        m.mem_mut().fill(scratch, 0, 72);
        let ts = scratch + 8;
        let time = m.fw.audiounit.units.get(&u).map(|x| x.sample_time).unwrap_or(0.0);
        let host = (m.now_seconds() * 1e9) as u64;
        m.mem_mut().write_f64(ts, time);
        m.mem_mut().write_u64(ts + 8, host);
        m.mem_mut().write_f64(ts + 16, 1.0);
        m.mem_mut().write_u32(ts + 56, 3);
        m.call_guest(proc_, &[refcon, scratch, ts, 1, frames, 0]);
        m.heap.free(scratch);
        if !m.fw.audiounit.units.contains_key(&u) {
            return None;
        }
    }
    let samples = render_unit(m, u, frames, 0);
    mixer(m).with_stream(voice, |s| s.chunks.push_back(Chunk { tag: 0, frames: samples, rate }));
    Some(frames)
}

pub fn pump_audio_threads(m: &mut Machine) {
    if m.fw.audiounit.pumping {
        return;
    }
    m.fw.audiounit.pumping = true;
    let now = m.now_seconds();
    let gap = if m.fw.audiounit.last_pump > 0.0 { (now - m.fw.audiounit.last_pump).min(0.5) } else { 0.0 };
    m.fw.audiounit.last_pump = now;
    m.fw.audiounit.pump_gap = gap.max(m.fw.audiounit.pump_gap * 0.5f64.powf(gap / 2.0));
    crate::frameworks::audioqueue::pump(m);
    crate::frameworks::recorder::pump(m);
    crate::frameworks::audioengine::pump(m);
    pump(m);
    m.fw.audiounit.pumping = false;
}

pub fn buffered_seconds(m: &Machine) -> f64 {
    BUFFERED_SECONDS.max(m.fw.audiounit.pump_gap * 2.0)
}

fn pump(m: &mut Machine) {
    if m.fw.audiounit.units.is_empty() {
        return;
    }
    let running: Vec<(GuestPtr, u64, f64)> = m
        .fw
        .audiounit
        .units
        .iter()
        .filter(|(_, x)| x.running && x.kind == Kind::Io)
        .map(|(h, x)| (*h, x.voice, x.formats.get(&(SCOPE_INPUT, 0)).map(|f| f.rate).unwrap_or(44100.0)))
        .collect();
    for (u, voice, rate) in running {
        mixer(m).drop_consumed(voice);
        let target = (rate * buffered_seconds(m)) as usize;
        let mut queued = mixer(m).with_stream(voice, |s| s.chunks.iter().map(|c| c.frames.len() / 2).sum::<usize>().saturating_sub(s.pos as usize)).unwrap_or(0);
        let mut guard = 0;
        while queued < target && guard < 64 {
            guard += 1;
            match pull(m, u) {
                Some(n) => queued += n as usize,
                None => break,
            }
            if !m.fw.audiounit.units.get(&u).is_some_and(|x| x.running) {
                break;
            }
        }
    }
}

fn graph_new(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    let g = m.heap.alloc(4);
    m.fw.audiounit.graphs.insert(g, Graph { nodes: Vec::new(), connections: Vec::new(), callbacks: Vec::new(), opened: false, initialized: false, running: false, next: 1 });
    m.mem_mut().write_u32(out, g);
    m.ret_i32(0);
}

fn graph_add_node(m: &mut Machine) {
    let (g, desc, out): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let d = [m.mem().read_u32(desc), m.mem().read_u32(desc + 4), m.mem().read_u32(desc + 8)];
    if kind_of(d[0], d[1]).is_none() {
        m.crash(&format!("AUGraphAddNode: component type '{}' subtype '{}' is not implemented yet", fourcc(d[0]), fourcc(d[1])));
    }
    let opened = m.fw.audiounit.graphs.get(&g).map(|x| x.opened);
    let Some(opened) = opened else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let unit = if opened { new_unit(m, if d[1] == 0 { SUB_REMOTE_IO } else { d[1] }) } else { 0 };
    let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) else { return };
    let id = graph.next;
    graph.next += 1;
    graph.nodes.push((id, d, unit));
    m.mem_mut().write_u32(out, id as u32);
    m.ret_i32(0);
}

fn graph_unit(m: &Machine, g: GuestPtr, node: i32) -> Option<GuestPtr> {
    m.fw.audiounit.graphs.get(&g)?.nodes.iter().find(|n| n.0 == node).map(|n| n.2)
}

fn apply_graph_wiring(m: &mut Machine, g: GuestPtr) {
    let Some((conns, cbs)) = m.fw.audiounit.graphs.get(&g).map(|x| (x.connections.clone(), x.callbacks.clone())) else { return };
    for (src, src_bus, dst, dst_bus) in conns {
        let (Some(s), Some(d)) = (graph_unit(m, g, src), graph_unit(m, g, dst)) else { continue };
        if let Some(unit) = m.fw.audiounit.units.get_mut(&d) {
            unit.connections.insert(dst_bus, (s, src_bus));
        }
    }
    for (node, bus, proc_, refcon) in cbs {
        let Some(u) = graph_unit(m, g, node) else { continue };
        if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
            unit.callbacks.insert(bus, (proc_, refcon));
        }
    }
}

fn graph_open(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    let Some(nodes) = m.fw.audiounit.graphs.get(&g).map(|x| x.nodes.clone()) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let mut opened = Vec::new();
    for (id, d, unit) in nodes {
        let u = if unit != 0 { unit } else { new_unit(m, if d[1] == 0 { SUB_REMOTE_IO } else { d[1] }) };
        opened.push((id, d, u));
    }
    if let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) {
        graph.nodes = opened;
        graph.opened = true;
    }
    apply_graph_wiring(m, g);
    m.ret_i32(0);
}

fn graph_node_info(m: &mut Machine) {
    let (g, node, desc, out_unit): (GuestPtr, i32, GuestPtr, GuestPtr) = m.args();
    let Some((_, d, u)) = m.fw.audiounit.graphs.get(&g).and_then(|x| x.nodes.iter().find(|n| n.0 == node).copied()) else {
        m.ret_i32(ERR_GRAPH_NODE);
        return;
    };
    if desc != 0 {
        for (i, w) in [d[0], d[1], d[2], 0, 0].iter().enumerate() {
            m.mem_mut().write_u32(desc + i as u32 * 4, *w);
        }
    }
    if out_unit != 0 {
        m.mem_mut().write_u32(out_unit, u);
    }
    m.ret_i32(0);
}

fn graph_connect(m: &mut Machine) {
    let (g, src, src_bus, dst, dst_bus): (GuestPtr, i32, u32, i32, u32) = m.args();
    let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    if !graph.nodes.iter().any(|n| n.0 == src) || !graph.nodes.iter().any(|n| n.0 == dst) {
        m.ret_i32(ERR_GRAPH_NODE);
        return;
    }
    graph.connections.retain(|c| !(c.2 == dst && c.3 == dst_bus));
    graph.connections.push((src, src_bus, dst, dst_bus));
    let opened = graph.opened;
    if opened {
        apply_graph_wiring(m, g);
    }
    m.ret_i32(0);
}

fn graph_set_input_callback(m: &mut Machine) {
    let (g, node, bus, cb): (GuestPtr, i32, u32, GuestPtr) = m.args();
    let proc_ = if cb == 0 { 0 } else { m.mem().read_u32(cb) };
    let refcon = if cb == 0 { 0 } else { m.mem().read_u32(cb + 4) };
    let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    if !graph.nodes.iter().any(|n| n.0 == node) {
        m.ret_i32(ERR_GRAPH_NODE);
        return;
    }
    graph.callbacks.retain(|c| !(c.0 == node && c.1 == bus));
    graph.callbacks.push((node, bus, proc_, refcon));
    let opened = graph.opened;
    if opened {
        apply_graph_wiring(m, g);
    }
    m.ret_i32(0);
}

fn graph_clear_connections(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let conns = std::mem::take(&mut graph.connections);
    let cbs = std::mem::take(&mut graph.callbacks);
    for (src, src_bus, dst, dst_bus) in conns {
        let (Some(s), Some(d)) = (graph_unit(m, g, src), graph_unit(m, g, dst)) else { continue };
        if let Some(unit) = m.fw.audiounit.units.get_mut(&d) {
            if unit.connections.get(&dst_bus) == Some(&(s, src_bus)) {
                unit.connections.remove(&dst_bus);
            }
        }
    }
    for (node, bus, proc_, refcon) in cbs {
        let Some(u) = graph_unit(m, g, node) else { continue };
        if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
            if unit.callbacks.get(&bus) == Some(&(proc_, refcon)) {
                unit.callbacks.remove(&bus);
            }
        }
    }
    m.ret_i32(0);
}

fn graph_node_count(m: &mut Machine) {
    let (g, out): (GuestPtr, GuestPtr) = m.args();
    let Some(n) = m.fw.audiounit.graphs.get(&g).map(|x| x.nodes.len() as u32) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    m.mem_mut().write_u32(out, n);
    m.ret_i32(0);
}

fn graph_ind_node(m: &mut Machine) {
    let (g, index, out): (GuestPtr, u32, GuestPtr) = m.args();
    let Some(graph) = m.fw.audiounit.graphs.get(&g) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let Some(id) = graph.nodes.get(index as usize).map(|n| n.0) else {
        m.ret_i32(ERR_GRAPH_NODE);
        return;
    };
    m.mem_mut().write_u32(out, id as u32);
    m.ret_i32(0);
}

fn graph_units(m: &Machine, g: GuestPtr) -> Vec<GuestPtr> {
    m.fw.audiounit.graphs.get(&g).map(|x| x.nodes.iter().map(|n| n.2).filter(|u| *u != 0).collect()).unwrap_or_default()
}

fn graph_initialize(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    if !m.fw.audiounit.graphs.get(&g).is_some_and(|x| x.opened) {
        m.ret_i32(ERR_UNINITIALIZED);
        return;
    }
    for u in graph_units(m, g) {
        let r = initialize_unit(m, u);
        if r != 0 {
            m.ret_i32(r);
            return;
        }
    }
    if let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) {
        graph.initialized = true;
    }
    m.ret_i32(0);
}

fn graph_uninitialize(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    for u in graph_units(m, g) {
        stop_unit(m, u);
        if let Some(unit) = m.fw.audiounit.units.get_mut(&u) {
            unit.initialized = false;
        }
    }
    if let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) {
        graph.initialized = false;
        graph.running = false;
    }
    m.ret_i32(0);
}

fn graph_start(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    if !m.fw.audiounit.graphs.get(&g).is_some_and(|x| x.initialized) {
        m.ret_i32(ERR_UNINITIALIZED);
        return;
    }
    for u in graph_units(m, g) {
        let r = start_unit(m, u);
        if r != 0 {
            m.ret_i32(r);
            return;
        }
    }
    if let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) {
        graph.running = true;
    }
    m.ret_i32(0);
}

fn graph_stop(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    for u in graph_units(m, g) {
        stop_unit(m, u);
    }
    if let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) {
        graph.running = false;
    }
    m.ret_i32(0);
}

fn graph_flag(m: &mut Machine, f: fn(&Graph) -> bool) {
    let (g, out): (GuestPtr, GuestPtr) = m.args();
    let Some(v) = m.fw.audiounit.graphs.get(&g).map(f) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    m.mem_mut().write_u8(out, v as u8);
    m.ret_i32(0);
}

fn graph_is_initialized(m: &mut Machine) {
    graph_flag(m, |g| g.initialized)
}

fn graph_is_running(m: &mut Machine) {
    graph_flag(m, |g| g.running)
}

fn graph_close(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    for u in graph_units(m, g) {
        dispose_unit(m, u);
    }
    if let Some(graph) = m.fw.audiounit.graphs.get_mut(&g) {
        for n in graph.nodes.iter_mut() {
            n.2 = 0;
        }
        graph.opened = false;
        graph.initialized = false;
        graph.running = false;
    }
    m.ret_i32(0);
}

fn graph_dispose(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    for u in graph_units(m, g) {
        dispose_unit(m, u);
    }
    if m.fw.audiounit.graphs.remove(&g).is_some() {
        m.heap.free(g);
        m.ret_i32(0);
    } else {
        m.ret_i32(ERR_PARAM);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_AudioComponentFindNext", find_next),
    ("_AudioComponentInstanceNew", instance_new),
    ("_AudioComponentInstanceDispose", instance_dispose),
    ("_AudioComponentGetDescription", component_description),
    ("_AudioUnitSetProperty", set_property),
    ("_AudioUnitGetProperty", get_property),
    ("_AudioUnitGetPropertyInfo", get_property_info),
    ("_AudioUnitSetParameter", set_parameter),
    ("_AudioUnitGetParameter", get_parameter),
    ("_AudioUnitInitialize", initialize),
    ("_AudioUnitUninitialize", uninitialize),
    ("_AudioOutputUnitStart", output_start),
    ("_AudioOutputUnitStop", output_stop),
    ("_AudioUnitRender", render),
    ("_AudioUnitAddRenderNotify", add_render_notify),
    ("_AudioUnitRemoveRenderNotify", remove_render_notify),
    ("_AudioUnitAddPropertyListener", add_property_listener),
    ("_AudioUnitRemovePropertyListenerWithUserData", remove_property_listener),
    ("_AUGraphGetNodeCount", graph_node_count),
    ("_AUGraphGetIndNode", graph_ind_node),
    ("_NewAUGraph", graph_new),
    ("_AUGraphAddNode", graph_add_node),
    ("_AUGraphOpen", graph_open),
    ("_AUGraphNodeInfo", graph_node_info),
    ("_AUGraphClearConnections", graph_clear_connections),
    ("_AUGraphConnectNodeInput", graph_connect),
    ("_AUGraphSetNodeInputCallback", graph_set_input_callback),
    ("_AUGraphInitialize", graph_initialize),
    ("_AUGraphUninitialize", graph_uninitialize),
    ("_AUGraphStart", graph_start),
    ("_AUGraphStop", graph_stop),
    ("_AUGraphIsInitialized", graph_is_initialized),
    ("_AUGraphIsRunning", graph_is_running),
    ("_AUGraphClose", graph_close),
    ("_DisposeAUGraph", graph_dispose),
];

fn resample_bus(m: &mut Machine, u: GuestPtr, bus: u32, frames: u32, step: f64, mut pull: impl FnMut(&mut Machine, u32) -> Vec<f32>) -> Vec<f32> {
    let (mut buf, mut pos) = m.fw.audiounit.units.get_mut(&u).and_then(|x| x.bus_resample.remove(&bus)).unwrap_or((Vec::new(), 0.0));
    let mut out = Vec::with_capacity(frames as usize * 2);
    for _ in 0..frames {
        if pos as usize + 1 >= buf.len() / 2 {
            let need = ((frames as f64 * step).ceil() as u32 + 2).max(64);
            let more = pull(m, need);
            buf.extend_from_slice(&more);
        }
        let i = pos as usize;
        let t = (pos - pos.floor()) as f32;
        let n = buf.len() / 2;
        for c in 0..2 {
            let a = buf.get(i * 2 + c).copied().unwrap_or(0.0);
            let b = if i + 1 < n { buf[(i + 1) * 2 + c] } else { a };
            out.push(a + (b - a) * t);
        }
        pos += step;
    }
    let k = (pos as usize).min(buf.len() / 2);
    buf.drain(..k * 2);
    pos -= k as f64;
    if let Some(x) = m.fw.audiounit.units.get_mut(&u) {
        x.bus_resample.insert(bus, (buf, pos));
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn class_info_describes_the_unit_and_its_parameters() {
        let mut b = Bench::new();
        let desc = b.alloc(20);
        let words = [u32::from_be_bytes(*b"aumx"), u32::from_be_bytes(*b"mcmx"), u32::from_be_bytes(*b"appl"), 0, 0];
        b.write(desc, &words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>());
        let comp = b.call_u32("_AudioComponentFindNext", &[0, desc]);
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_AudioComponentInstanceNew", &[comp, out]), 0);
        let unit = b.read_u32(out);
        assert_eq!(b.call_u32("_AudioUnitSetParameter", &[unit, 0, 1, 2, 0.5f32.to_bits(), 0]), 0);
        let (size, writable) = (b.alloc(4), b.alloc(4));
        assert_eq!(b.call_u32("_AudioUnitGetPropertyInfo", &[unit, 0, 0, 0, size, writable]), 0);
        assert_eq!(b.read_u32(size), 4);
        let slot = b.alloc(4);
        b.write(size, &4u32.to_le_bytes());
        assert_eq!(b.call_u32("_AudioUnitGetProperty", &[unit, 0, 0, 0, slot, size]), 0);
        let info = b.read_u32(slot);
        let get = |b: &mut Bench, k: &str| {
            let key = b.string(k);
            b.msg(info, "objectForKey:", &[key])
        };
        let sub = get(&mut b, "subtype");
        assert_eq!(b.msg(sub, "unsignedIntValue", &[]), u32::from_be_bytes(*b"mcmx"));
        let ty = get(&mut b, "type");
        assert_eq!(b.msg(ty, "unsignedIntValue", &[]), u32::from_be_bytes(*b"aumx"));
        let name = get(&mut b, "name");
        assert_eq!(b.to_string(name).as_deref(), Some("Untitled"));
        let data = get(&mut b, "data");
        let mut want = Vec::new();
        for w in [1u32, 2, 1, 0, 0.5f32.to_bits()] {
            want.extend_from_slice(&w.to_be_bytes());
        }
        assert_eq!(b.data_bytes(data), Some(want));
    }
}
