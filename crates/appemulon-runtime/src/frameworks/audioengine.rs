use super::audiofile::{Asbd, LPCM};
use super::mixer::Chunk;
use crate::objc::{self, alloc_object, autorelease, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::{HashMap, VecDeque};

const HW_RATE: f64 = 44100.0;
const HW_CHANNELS: u32 = 2;
const SLICE_FRAMES: usize = 512;
const MAX_DEPTH: u32 = 64;

const FLAG_FLOAT: u32 = 1;
const FLAG_BIG_ENDIAN: u32 = 2;
const FLAG_SIGNED: u32 = 4;
const FLAG_PACKED: u32 = 8;
const FLAG_NON_INTERLEAVED: u32 = 0x20;

const COMMON_OTHER: u32 = 0;
const COMMON_FLOAT32: u32 = 1;
const COMMON_FLOAT64: u32 = 2;
const COMMON_INT16: u32 = 3;
const COMMON_INT32: u32 = 4;

const OPTION_LOOPS: u32 = 1;
const OPTION_INTERRUPTS: u32 = 2;
const OPTION_INTERRUPTS_AT_LOOP: u32 = 4;

const TIME_SAMPLE_VALID: u32 = 1;
const TIME_HOST_VALID: u32 = 2;
const TIME_RATE_VALID: u32 = 4;

const AVFAUDIO: &str = "com.apple.coreaudio.avfaudio";

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    running: Vec<Id>,
    pending: HashMap<u32, Pending>,
    next: u32,
    run_fn: GuestPtr,
    queue: GuestPtr,
    input_channels: Option<u32>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Pending {
    block: GuestPtr,
    args: Vec<u32>,
    keep: Vec<Id>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FormatData {
    asbd: Asbd,
    desc: GuestPtr,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct BufferData {
    format: Id,
    asbd: Asbd,
    capacity: u32,
    length: u32,
    abl: GuestPtr,
    ptrs: GuestPtr,
    data: GuestPtr,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct TimeData {
    sample: i64,
    rate: f64,
    host: u64,
    flags: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Kind {
    Output,
    Input,
    Mixer,
    Player,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Tap {
    bus: u32,
    size: usize,
    asbd: Asbd,
    block: GuestPtr,
    pending: Vec<Vec<f32>>,
    pending_frames: usize,
    start: i64,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Scheduled {
    buffer: Id,
    pos: usize,
    loops: bool,
    completion: GuestPtr,
    start: Option<i64>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Player {
    queue: VecDeque<Scheduled>,
    playing: bool,
    time: i64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct NodeData {
    kind: Kind,
    engine: Id,
    volume: f32,
    pan: f32,
    output_volume: f32,
    taps: Vec<Tap>,
    player: Player,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Connection {
    src: Id,
    src_bus: u32,
    dst: Id,
    dst_bus: u32,
    asbd: Asbd,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct EngineData {
    nodes: Vec<Id>,
    connections: Vec<Connection>,
    output: Id,
    mixer: Id,
    input: Id,
    running: bool,
    voice: u64,
    sample_time: i64,
    start_sample: i64,
    start_host: u64,
}

fn common_asbd(common: u32, rate: f64, channels: u32, interleaved: bool) -> Option<Asbd> {
    let (bits, flags) = match common {
        COMMON_FLOAT32 => (32, FLAG_FLOAT | FLAG_PACKED),
        COMMON_FLOAT64 => (64, FLAG_FLOAT | FLAG_PACKED),
        COMMON_INT16 => (16, FLAG_SIGNED | FLAG_PACKED),
        COMMON_INT32 => (32, FLAG_SIGNED | FLAG_PACKED),
        _ => return None,
    };
    let frame = if interleaved { bits / 8 * channels } else { bits / 8 };
    let flags = if interleaved { flags } else { flags | FLAG_NON_INTERLEAVED };
    Some(Asbd { rate, format: LPCM, flags, bytes_per_packet: frame, frames_per_packet: 1, bytes_per_frame: frame, channels, bits })
}

fn standard_asbd(rate: f64, channels: u32) -> Asbd {
    common_asbd(COMMON_FLOAT32, rate, channels, false).expect("float32 is a common format")
}

fn common_of(a: &Asbd) -> u32 {
    if a.format != LPCM || a.flags & FLAG_BIG_ENDIAN != 0 {
        return COMMON_OTHER;
    }
    match (a.flags & FLAG_FLOAT != 0, a.flags & FLAG_SIGNED != 0, a.bits) {
        (true, _, 32) => COMMON_FLOAT32,
        (true, _, 64) => COMMON_FLOAT64,
        (false, true, 16) => COMMON_INT16,
        (false, true, 32) => COMMON_INT32,
        _ => COMMON_OTHER,
    }
}

fn interleaved(a: &Asbd) -> bool {
    a.flags & FLAG_NON_INTERLEAVED == 0
}

fn sample_width(a: &Asbd) -> u32 {
    a.bits.div_ceil(8)
}

fn same_format(a: &Asbd, b: &Asbd) -> bool {
    a.to_bytes() == b.to_bytes()
}

fn decode_samples(bytes: &[u8], common: u32, stride: usize, frames: usize) -> Vec<f32> {
    let width = match common {
        COMMON_FLOAT64 => 8,
        COMMON_INT16 => 2,
        _ => 4,
    };
    (0..frames)
        .map(|i| {
            let s = &bytes[i * stride..i * stride + width];
            match common {
                COMMON_FLOAT32 => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                COMMON_FLOAT64 => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]) as f32,
                COMMON_INT16 => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
                _ => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
            }
        })
        .collect()
}

fn encode_sample(out: &mut [u8], v: f32, common: u32) {
    match common {
        COMMON_FLOAT32 => out[..4].copy_from_slice(&v.to_le_bytes()),
        COMMON_FLOAT64 => out[..8].copy_from_slice(&(v as f64).to_le_bytes()),
        COMMON_INT16 => out[..2].copy_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()),
        _ => out[..4].copy_from_slice(&((v.clamp(-1.0, 1.0) as f64 * 2_147_483_647.0).round() as i32).to_le_bytes()),
    }
}

fn remap(src: Vec<Vec<f32>>, channels: usize, frames: usize) -> Vec<Vec<f32>> {
    if src.len() == channels {
        return src;
    }
    if channels == 0 {
        return Vec::new();
    }
    if src.is_empty() {
        return vec![vec![0.0; frames]; channels];
    }
    if channels == 1 {
        let n = src.len() as f32;
        return vec![(0..frames).map(|i| src.iter().map(|c| c[i]).sum::<f32>() / n).collect()];
    }
    if src.len() == 1 {
        return vec![src[0].clone(); channels];
    }
    (0..channels).map(|c| src.get(c).cloned().unwrap_or_else(|| vec![0.0; frames])).collect()
}

fn format_data(m: &Machine, f: Id) -> Option<&FormatData> {
    m.objc.host::<FormatData>(f)
}

fn format_asbd(m: &Machine, f: Id) -> Asbd {
    match format_data(m, f) {
        Some(d) => d.asbd,
        None => m.crash(&format!("{f:#x} is not an AVAudioFormat")),
    }
}

fn attach_format(m: &mut Machine, this: Id, asbd: Asbd) {
    let desc = m.heap.alloc(40);
    asbd.write(m, desc);
    m.objc.set_host(this, FormatData { asbd, desc });
}

fn new_format(m: &mut Machine, asbd: Asbd) -> Id {
    let f = alloc_object(m, objc::class_named(m, "AVAudioFormat"));
    attach_format(m, f, asbd);
    f
}

fn finish_format_init(m: &mut Machine, this: Id, asbd: Option<Asbd>) {
    match asbd.filter(|a| a.channels <= 2) {
        Some(a) => {
            attach_format(m, this, a);
            m.ret_u32(this);
        }
        None => {
            free_object(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn format_init_standard(m: &mut Machine) {
    let (this, _sel, rate, channels): (Id, Sel, f64, u32) = m.args();
    finish_format_init(m, this, Some(standard_asbd(rate, channels)));
}

fn format_init_common(m: &mut Machine) {
    let (this, _sel, common, rate, channels, inter): (Id, Sel, u32, f64, u32, bool) = m.args();
    finish_format_init(m, this, common_asbd(common, rate, channels, inter));
}

fn format_init_stream(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, GuestPtr) = m.args();
    let asbd = (p != 0).then(|| Asbd::read(m, p));
    finish_format_init(m, this, asbd);
}

fn format_sample_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = format_asbd(m, this).rate;
    m.ret_f64(r);
}

fn format_channel_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = format_asbd(m, this).channels;
    m.ret_u32(r);
}

fn format_common(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = common_of(&format_asbd(m, this));
    m.ret_u32(r);
}

fn format_is_interleaved(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = interleaved(&format_asbd(m, this));
    m.ret_bool(r);
}

fn format_is_standard(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = format_asbd(m, this);
    m.ret_bool(common_of(&a) == COMMON_FLOAT32 && !interleaved(&a));
}

fn format_stream_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = format_data(m, this).map(|d| d.desc).unwrap_or(0);
    m.ret_u32(r);
}

fn format_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = match (format_data(m, this), format_data(m, other)) {
        (Some(a), Some(b)) => same_format(&a.asbd, &b.asbd),
        _ => false,
    };
    m.ret_bool(r);
}

fn format_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = format_asbd(m, this);
    let r = (a.rate as u32) ^ a.channels.rotate_left(16) ^ a.flags.rotate_left(8) ^ a.bits;
    m.ret_u32(r);
}

fn format_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn format_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = format_data(m, this).map(|d| d.desc) {
        m.heap.free(d);
    }
    free_object(m, this);
}

fn buffer(m: &Machine, this: Id) -> &BufferData {
    match m.objc.host::<BufferData>(this) {
        Some(b) => b,
        None => m.crash(&format!("{this:#x} is not an initialized AVAudioPCMBuffer")),
    }
}

fn buffer_count(a: &Asbd) -> u32 {
    if interleaved(a) {
        1
    } else {
        a.channels
    }
}

fn buffer_bytes(a: &Asbd, capacity: u32) -> u32 {
    capacity * a.bytes_per_frame
}

fn sync_buffer_list(m: &mut Machine, this: Id) {
    let b = buffer(m, this);
    let (asbd, abl, ptrs, data, capacity, length) = (b.asbd, b.abl, b.ptrs, b.data, b.capacity, b.length);
    let n = buffer_count(&asbd);
    let per = buffer_bytes(&asbd, capacity);
    let per_channel = if interleaved(&asbd) { asbd.channels } else { 1 };
    m.mem_mut().write_u32(abl, n);
    for i in 0..n {
        let e = abl + 4 + 12 * i;
        m.mem_mut().write_u32(e, per_channel);
        m.mem_mut().write_u32(e + 4, length * asbd.bytes_per_frame);
        m.mem_mut().write_u32(e + 8, data + per * i);
    }
    for c in 0..asbd.channels {
        let p = if interleaved(&asbd) { data + c * sample_width(&asbd) } else { data + per * c };
        m.mem_mut().write_u32(ptrs + 4 * c, p);
    }
}

fn set_length(m: &mut Machine, this: Id, length: u32) {
    let (abl, asbd) = {
        let b = buffer(m, this);
        (b.abl, b.asbd)
    };
    if let Some(b) = m.objc.host_mut::<BufferData>(this) {
        b.length = length;
    }
    for i in 0..buffer_count(&asbd) {
        m.mem_mut().write_u32(abl + 4 + 12 * i + 4, length * asbd.bytes_per_frame);
    }
}

fn attach_buffer(m: &mut Machine, this: Id, format: Id, asbd: Asbd, capacity: u32) {
    let n = buffer_count(&asbd);
    let abl_size = (4 + 12 * n).max(16);
    let ptr_size = (4 * asbd.channels).max(4);
    let head = (abl_size + ptr_size).div_ceil(16) * 16;
    let block = m.heap.alloc(head + (buffer_bytes(&asbd, capacity) * n).max(16));
    m.mem_mut().fill(block, 0, head + (buffer_bytes(&asbd, capacity) * n).max(16));
    let format = objc::retain(m, format);
    m.objc.set_host(this, BufferData { format, asbd, capacity, length: 0, abl: block, ptrs: block + abl_size, data: block + head });
    sync_buffer_list(m, this);
}

fn new_buffer(m: &mut Machine, asbd: Asbd, capacity: u32) -> Id {
    let format = new_format(m, asbd);
    let b = alloc_object(m, objc::class_named(m, "AVAudioPCMBuffer"));
    attach_buffer(m, b, format, asbd, capacity);
    objc::release(m, format);
    b
}

fn read_channels(m: &Machine, this: Id) -> Vec<Vec<f32>> {
    let b = buffer(m, this);
    let (asbd, abl, frames) = (b.asbd, b.abl, b.length as usize);
    let common = common_of(&asbd);
    if common == COMMON_OTHER {
        m.crash("reading AVAudioPCMBuffer samples in a non-common PCM format is not implemented yet");
    }
    let width = sample_width(&asbd) as usize;
    if frames == 0 {
        return vec![Vec::new(); asbd.channels as usize];
    }
    let mem = m.mem();
    (0..asbd.channels as usize)
        .map(|c| {
            if interleaved(&asbd) {
                let base = mem.read_u32(abl + 12);
                let stride = width * asbd.channels as usize;
                let bytes = mem.bytes(base, (stride * frames) as u32);
                decode_samples(&bytes[c * width..], common, stride, frames)
            } else {
                let base = mem.read_u32(abl + 4 + 12 * c as u32 + 8);
                decode_samples(mem.bytes(base, (width * frames) as u32), common, width, frames)
            }
        })
        .collect()
}

fn write_channels(m: &mut Machine, this: Id, samples: &[Vec<f32>], frames: usize) {
    let (asbd, abl, capacity) = {
        let b = buffer(m, this);
        (b.asbd, b.abl, b.capacity as usize)
    };
    let frames = frames.min(capacity);
    let common = common_of(&asbd);
    if common == COMMON_OTHER {
        m.crash("writing AVAudioPCMBuffer samples in a non-common PCM format is not implemented yet");
    }
    let width = sample_width(&asbd) as usize;
    let ch = asbd.channels as usize;
    if interleaved(&asbd) {
        let base = m.mem().read_u32(abl + 12);
        let mut bytes = vec![0u8; width * ch * frames];
        for (c, s) in samples.iter().enumerate().take(ch) {
            for (i, v) in s.iter().enumerate().take(frames) {
                encode_sample(&mut bytes[(i * ch + c) * width..], *v, common);
            }
        }
        m.mem_mut().write_bytes(base, &bytes);
    } else {
        for (c, s) in samples.iter().enumerate().take(ch) {
            let base = m.mem().read_u32(abl + 4 + 12 * c as u32 + 8);
            let mut bytes = vec![0u8; width * frames];
            for (i, v) in s.iter().enumerate().take(frames) {
                encode_sample(&mut bytes[i * width..], *v, common);
            }
            m.mem_mut().write_bytes(base, &bytes);
        }
    }
    set_length(m, this, frames as u32);
}

fn buffer_init(m: &mut Machine) {
    let (this, _sel, format, capacity): (Id, Sel, Id, u32) = m.args();
    let asbd = format_data(m, format).map(|d| d.asbd).filter(|a| a.format == LPCM);
    match asbd {
        Some(a) => {
            attach_buffer(m, this, format, a, capacity);
            m.ret_u32(this);
        }
        None => {
            free_object(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn buffer_format(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = buffer(m, this).format;
    m.ret_u32(r);
}

fn buffer_frame_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = buffer(m, this).length;
    m.ret_u32(r);
}

fn buffer_set_frame_length(m: &mut Machine) {
    let (this, _sel, length): (Id, Sel, u32) = m.args();
    if length > buffer(m, this).capacity {
        objc::raise_exception(m, AVFAUDIO, "required condition is false: length <= _imp->_frameCapacity");
    }
    set_length(m, this, length);
}

fn buffer_frame_capacity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = buffer(m, this).capacity;
    m.ret_u32(r);
}

fn buffer_stride(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = buffer(m, this).asbd;
    m.ret_u32(if interleaved(&a) { a.channels } else { 1 });
}

fn channel_data(m: &mut Machine, this: Id, common: u32) -> GuestPtr {
    let b = buffer(m, this);
    if common_of(&b.asbd) == common {
        b.ptrs
    } else {
        0
    }
}

fn buffer_float_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = channel_data(m, this, COMMON_FLOAT32);
    m.ret_u32(r);
}

fn buffer_int16_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = channel_data(m, this, COMMON_INT16);
    m.ret_u32(r);
}

fn buffer_int32_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = channel_data(m, this, COMMON_INT32);
    m.ret_u32(r);
}

fn buffer_list(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    sync_buffer_list(m, this);
    let r = buffer(m, this).abl;
    m.ret_u32(r);
}

fn buffer_mutable_list(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = buffer(m, this).abl;
    m.ret_u32(r);
}

fn buffer_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((format, abl)) = m.objc.host::<BufferData>(this).map(|b| (b.format, b.abl)) {
        m.heap.free(abl);
        objc::release(m, format);
    }
    free_object(m, this);
}

fn time(m: &Machine, this: Id) -> TimeData {
    match m.objc.host::<TimeData>(this) {
        Some(t) => *t,
        None => m.crash(&format!("{this:#x} is not an initialized AVAudioTime")),
    }
}

fn new_time(m: &mut Machine, t: TimeData) -> Id {
    let o = alloc_object(m, objc::class_named(m, "AVAudioTime"));
    m.objc.set_host(o, t);
    o
}

fn init_time(m: &mut Machine, this: Id, t: TimeData) {
    m.objc.set_host(this, t);
    m.ret_u32(this);
}

fn class_time(m: &mut Machine, cls: Class, t: TimeData) {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, t);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn sample_time_data(sample: i64, rate: f64) -> TimeData {
    TimeData { sample, rate, host: 0, flags: TIME_SAMPLE_VALID }
}

fn host_time_data(host: u64) -> TimeData {
    TimeData { sample: 0, rate: 0.0, host, flags: TIME_HOST_VALID }
}

fn full_time_data(host: u64, sample: i64, rate: f64) -> TimeData {
    TimeData { sample, rate, host, flags: TIME_SAMPLE_VALID | TIME_HOST_VALID }
}

fn stamp_time_data(m: &Machine, p: GuestPtr, rate: f64) -> TimeData {
    let mem = m.mem();
    let flags = mem.read_u32(p + 56);
    TimeData { sample: mem.read_f64(p) as i64, rate, host: mem.read_u64(p + 8), flags: flags & (TIME_SAMPLE_VALID | TIME_HOST_VALID) }
}

fn time_init_sample(m: &mut Machine) {
    let (this, _sel, sample, rate): (Id, Sel, i64, f64) = m.args();
    init_time(m, this, sample_time_data(sample, rate));
}

fn time_init_host(m: &mut Machine) {
    let (this, _sel, host): (Id, Sel, u64) = m.args();
    init_time(m, this, host_time_data(host));
}

fn time_init_full(m: &mut Machine) {
    let (this, _sel, host, sample, rate): (Id, Sel, u64, i64, f64) = m.args();
    init_time(m, this, full_time_data(host, sample, rate));
}

fn time_init_stamp(m: &mut Machine) {
    let (this, _sel, p, rate): (Id, Sel, GuestPtr, f64) = m.args();
    let t = stamp_time_data(m, p, rate);
    init_time(m, this, t);
}

fn time_with_sample(m: &mut Machine) {
    let (cls, _sel, sample, rate): (Class, Sel, i64, f64) = m.args();
    class_time(m, cls, sample_time_data(sample, rate));
}

fn time_with_host(m: &mut Machine) {
    let (cls, _sel, host): (Class, Sel, u64) = m.args();
    class_time(m, cls, host_time_data(host));
}

fn time_with_full(m: &mut Machine) {
    let (cls, _sel, host, sample, rate): (Class, Sel, u64, i64, f64) = m.args();
    class_time(m, cls, full_time_data(host, sample, rate));
}

fn time_with_stamp(m: &mut Machine) {
    let (cls, _sel, p, rate): (Class, Sel, GuestPtr, f64) = m.args();
    let t = stamp_time_data(m, p, rate);
    class_time(m, cls, t);
}

fn time_host_for_seconds(m: &mut Machine) {
    let (_cls, _sel, secs): (Class, Sel, f64) = m.args();
    m.ret_u64((secs.max(0.0) * 1e9) as u64);
}

fn time_seconds_for_host(m: &mut Machine) {
    let (_cls, _sel, host): (Class, Sel, u64) = m.args();
    m.ret_f64(host as f64 / 1e9);
}

fn time_sample_time(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = time(m, this).sample;
    m.ret_u64(r as u64);
}

fn time_sample_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = time(m, this).rate;
    m.ret_f64(r);
}

fn time_host_time(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = time(m, this).host;
    m.ret_u64(r);
}

fn time_sample_valid(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = time(m, this).flags & TIME_SAMPLE_VALID != 0;
    m.ret_bool(r);
}

fn time_host_valid(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = time(m, this).flags & TIME_HOST_VALID != 0;
    m.ret_bool(r);
}

fn time_stamp(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = time(m, this);
    m.mem_mut().fill(dest, 0, 64);
    let mut flags = t.flags;
    if t.flags & TIME_SAMPLE_VALID != 0 {
        m.mem_mut().write_f64(dest, t.sample as f64);
    }
    if t.flags & TIME_HOST_VALID != 0 {
        m.mem_mut().write_u64(dest + 8, t.host);
        m.mem_mut().write_f64(dest + 16, 1.0);
        flags |= TIME_RATE_VALID;
    }
    m.mem_mut().write_u32(dest + 56, flags);
}

fn hw_input_asbd(m: &mut Machine) -> Asbd {
    let channels = *m.fw.audioengine.input_channels.get_or_insert_with(|| super::mic::host_has_input() as u32);
    standard_asbd(if channels > 0 { HW_RATE } else { 0.0 }, channels)
}

fn node(m: &Machine, this: Id) -> &NodeData {
    match m.objc.host::<NodeData>(this) {
        Some(n) => n,
        None => m.crash(&format!("{this:#x} is not an AVAudioNode")),
    }
}

fn node_mut(m: &mut Machine, this: Id) -> &mut NodeData {
    if m.objc.host::<NodeData>(this).is_none() {
        m.crash(&format!("{this:#x} is not an AVAudioNode"));
    }
    m.objc.host_mut::<NodeData>(this).expect("node")
}

fn new_node_data(kind: Kind, engine: Id) -> NodeData {
    NodeData { kind, engine, volume: 1.0, pan: 0.0, output_volume: 1.0, taps: Vec::new(), player: Player::default() }
}

fn new_node(m: &mut Machine, class: &str, kind: Kind, engine: Id) -> Id {
    let o = alloc_object(m, objc::class_named(m, class));
    m.objc.set_host(o, new_node_data(kind, engine));
    o
}

fn engine(m: &Machine, this: Id) -> &EngineData {
    match m.objc.host::<EngineData>(this) {
        Some(e) => e,
        None => m.crash(&format!("{this:#x} is not an initialized AVAudioEngine")),
    }
}

fn engine_mut(m: &mut Machine, this: Id) -> &mut EngineData {
    if m.objc.host::<EngineData>(this).is_none() {
        m.crash(&format!("{this:#x} is not an initialized AVAudioEngine"));
    }
    m.objc.host_mut::<EngineData>(this).expect("engine")
}

fn connections(m: &Machine, n: Id) -> Vec<Connection> {
    let e = node(m, n).engine;
    m.objc.host::<EngineData>(e).map(|d| d.connections.clone()).unwrap_or_default()
}

fn default_asbd(m: &mut Machine, kind: Kind) -> Asbd {
    match kind {
        Kind::Output => standard_asbd(HW_RATE, HW_CHANNELS),
        Kind::Input => hw_input_asbd(m),
        Kind::Mixer | Kind::Player => standard_asbd(HW_RATE, 2),
    }
}

fn output_asbd(m: &mut Machine, n: Id, bus: u32) -> Asbd {
    if let Some(c) = connections(m, n).iter().find(|c| c.src == n && c.src_bus == bus) {
        return c.asbd;
    }
    let kind = node(m, n).kind;
    default_asbd(m, kind)
}

fn input_asbd(m: &mut Machine, n: Id, bus: u32) -> Asbd {
    if let Some(c) = connections(m, n).iter().find(|c| c.dst == n && c.dst_bus == bus) {
        return c.asbd;
    }
    let kind = node(m, n).kind;
    default_asbd(m, kind)
}

fn input_count(m: &Machine, n: Id) -> u32 {
    match node(m, n).kind {
        Kind::Player => 0,
        Kind::Mixer => connections(m, n).iter().filter(|c| c.dst == n).map(|c| c.dst_bus + 1).max().unwrap_or(0).max(1),
        Kind::Output | Kind::Input => 1,
    }
}

fn next_input_bus(m: &Machine, n: Id) -> u32 {
    let used: Vec<u32> = connections(m, n).iter().filter(|c| c.dst == n).map(|c| c.dst_bus).collect();
    (0..).find(|b| !used.contains(b)).unwrap_or(0)
}

fn engine_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let output = new_node(m, "AVAudioOutputNode", Kind::Output, this);
    m.objc.set_host(
        this,
        EngineData { nodes: vec![output], connections: Vec::new(), output, mixer: NIL, input: NIL, running: false, voice: 0, sample_time: 0, start_sample: 0, start_host: 0 },
    );
    m.ret_u32(this);
}

fn engine_output_node(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = engine(m, this).output;
    m.ret_u32(r);
}

fn engine_main_mixer(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if engine(m, this).mixer == NIL {
        let mixer = new_node(m, "AVAudioMixerNode", Kind::Mixer, this);
        let output = engine(m, this).output;
        let asbd = output_asbd(m, output, 0);
        let e = engine_mut(m, this);
        e.mixer = mixer;
        e.nodes.push(mixer);
        e.connections.retain(|c| !(c.dst == output && c.dst_bus == 0));
        e.connections.push(Connection { src: mixer, src_bus: 0, dst: output, dst_bus: 0, asbd });
    }
    let r = engine(m, this).mixer;
    m.ret_u32(r);
}

fn engine_input_node(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if engine(m, this).input == NIL {
        let input = new_node(m, "AVAudioInputNode", Kind::Input, this);
        let running = engine(m, this).running;
        let e = engine_mut(m, this);
        e.input = input;
        e.nodes.push(input);
        if running {
            start_mic(m);
        }
    }
    let r = engine(m, this).input;
    m.ret_u32(r);
}

fn start_mic(m: &mut Machine) {
    if let Err(e) = super::mic::start(m) {
        eprintln!("appemulon: AVAudioEngine input node: {e}");
    }
}

fn require_attached(m: &mut Machine, this: Id, n: Id, what: &str) {
    if !m.objc.host::<NodeData>(n).is_some_and(|d| d.engine == this) || !engine(m, this).nodes.contains(&n) {
        objc::raise_exception(m, AVFAUDIO, &format!("required condition is false: IsNodeAttached({what})"));
    }
}

fn engine_attach(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    if node(m, n).engine != NIL {
        objc::raise_exception(m, AVFAUDIO, "required condition is false: !nodeimpl->HasEngineImpl()");
    }
    objc::retain(m, n);
    node_mut(m, n).engine = this;
    engine_mut(m, this).nodes.push(n);
}

fn engine_detach(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    require_attached(m, this, n, "node");
    if engine(m, this).output == n {
        objc::raise_exception(m, AVFAUDIO, "required condition is false: node != _outputNode");
    }
    let e = engine_mut(m, this);
    e.nodes.retain(|x| *x != n);
    e.connections.retain(|c| c.src != n && c.dst != n);
    if e.mixer == n {
        e.mixer = NIL;
    }
    if e.input == n {
        e.input = NIL;
    }
    node_mut(m, n).engine = NIL;
    objc::release(m, n);
}

fn connect(m: &mut Machine, this: Id, src: Id, dst: Id, src_bus: u32, dst_bus: u32, format: Id) {
    require_attached(m, this, src, "srcNode");
    require_attached(m, this, dst, "destNode");
    if src_bus > 0 {
        objc::raise_exception(m, AVFAUDIO, &format!("required condition is false: srcbus {src_bus} < number of outputs 1"));
    }
    let dst_kind = node(m, dst).kind;
    if dst_kind == Kind::Player || (dst_kind != Kind::Mixer && dst_bus > 0) {
        objc::raise_exception(m, AVFAUDIO, &format!("required condition is false: dstbus {dst_bus} < number of inputs {}", input_count(m, dst)));
    }
    let asbd = if format == NIL { output_asbd(m, src, src_bus) } else { format_asbd(m, format) };
    let e = engine_mut(m, this);
    e.connections.retain(|c| !(c.src == src && c.src_bus == src_bus) && !(c.dst == dst && c.dst_bus == dst_bus));
    e.connections.push(Connection { src, src_bus, dst, dst_bus, asbd });
}

fn engine_connect(m: &mut Machine) {
    let (this, _sel, src, dst, format): (Id, Sel, Id, Id, Id) = m.args();
    require_attached(m, this, dst, "destNode");
    let dst_bus = if node(m, dst).kind == Kind::Mixer { next_input_bus(m, dst) } else { 0 };
    connect(m, this, src, dst, 0, dst_bus, format);
}

fn engine_connect_buses(m: &mut Machine) {
    let (this, _sel, src, dst, src_bus, dst_bus, format): (Id, Sel, Id, Id, u32, u32, Id) = m.args();
    connect(m, this, src, dst, src_bus, dst_bus, format);
}

fn engine_disconnect_input(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    engine_mut(m, this).connections.retain(|c| c.dst != n);
}

fn engine_disconnect_input_bus(m: &mut Machine) {
    let (this, _sel, n, bus): (Id, Sel, Id, u32) = m.args();
    engine_mut(m, this).connections.retain(|c| !(c.dst == n && c.dst_bus == bus));
}

fn engine_disconnect_output(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    engine_mut(m, this).connections.retain(|c| c.src != n);
}

fn engine_disconnect_output_bus(m: &mut Machine) {
    let (this, _sel, n, bus): (Id, Sel, Id, u32) = m.args();
    engine_mut(m, this).connections.retain(|c| !(c.src == n && c.src_bus == bus));
}

fn engine_prepare(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    engine(m, this);
}

fn engine_start(m: &mut Machine) {
    let (this, _sel, err): (Id, Sel, GuestPtr) = m.args();
    if err != 0 {
        m.mem_mut().write_u32(err, NIL);
    }
    if !engine(m, this).running {
        let voice = super::audio::mixer(m).add_stream();
        super::audio::mixer(m).with_stream(voice, |s| s.playing = true);
        let host = (m.now_seconds() * 1e9) as u64;
        let has_input = engine(m, this).input != NIL;
        let e = engine_mut(m, this);
        e.running = true;
        e.voice = voice;
        e.start_host = host;
        e.start_sample = e.sample_time;
        m.fw.audioengine.running.push(this);
        if has_input {
            start_mic(m);
        }
    }
    m.ret_bool(true);
}

fn halt(m: &mut Machine, this: Id) {
    let voice = engine(m, this).voice;
    if voice != 0 {
        super::audio::mixer(m).remove_stream(voice);
    }
    let e = engine_mut(m, this);
    e.running = false;
    e.voice = 0;
    m.fw.audioengine.running.retain(|x| *x != this);
}

fn engine_pause(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    halt(m, this);
}

fn engine_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    halt(m, this);
    engine_mut(m, this).sample_time = 0;
    for n in engine(m, this).nodes.clone() {
        for t in node_mut(m, n).taps.iter_mut() {
            t.pending.clear();
            t.pending_frames = 0;
            t.start = 0;
        }
    }
}

fn engine_reset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    for n in engine(m, this).nodes.clone() {
        if node(m, n).kind == Kind::Player {
            stop_player(m, n);
        }
    }
}

fn engine_is_running(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = engine(m, this).running;
    m.ret_bool(r);
}

fn engine_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.objc.host::<EngineData>(this).is_some() {
        halt(m, this);
        for n in engine(m, this).nodes.clone() {
            node_mut(m, n).engine = NIL;
            objc::release(m, n);
        }
    }
    free_object(m, this);
}

fn callback_queue(m: &mut Machine) -> GuestPtr {
    if m.fw.audioengine.queue == 0 {
        m.fw.audioengine.queue = crate::libc::dispatch::new_serial_queue(m, "com.apple.avfaudio.callbacks");
    }
    m.fw.audioengine.queue
}

fn run_pending(m: &mut Machine) {
    let (token,): (u32,) = m.args();
    let Some(p) = m.fw.audioengine.pending.remove(&token) else {
        m.crash("AVAudioEngine callback delivered twice");
    };
    crate::foundation::util::call_block(m, p.block, &p.args);
    crate::libc::blocks::release_block(m, p.block);
    crate::foundation::util::release_all(m, &p.keep);
}

fn call_later(m: &mut Machine, block: GuestPtr, args: Vec<u32>, keep: Vec<Id>) {
    m.fw.audioengine.next += 1;
    let token = m.fw.audioengine.next;
    m.fw.audioengine.pending.insert(token, Pending { block, args, keep });
    if m.fw.audioengine.run_fn == 0 {
        m.fw.audioengine.run_fn = crate::dyld::host_fn_trampoline(m, "<AVAudioEngine callback>", run_pending);
    }
    let (q, f) = (callback_queue(m), m.fw.audioengine.run_fn);
    crate::libc::dispatch::async_function(m, q, f, token);
}

fn finish_scheduled(m: &mut Machine, s: Scheduled) {
    if s.completion != 0 {
        call_later(m, s.completion, Vec::new(), Vec::new());
    }
    objc::release(m, s.buffer);
}

fn stop_player(m: &mut Machine, n: Id) {
    let p = &mut node_mut(m, n).player;
    p.playing = false;
    p.time = 0;
    let dropped: Vec<Scheduled> = p.queue.drain(..).collect();
    for s in dropped {
        finish_scheduled(m, s);
    }
}

fn render_player(m: &mut Machine, n: Id, frames: usize, channels: usize) -> Vec<Vec<f32>> {
    let mut out = vec![vec![0.0f32; frames]; channels];
    if !node(m, n).player.playing {
        return out;
    }
    let mut cache: HashMap<Id, Vec<Vec<f32>>> = HashMap::new();
    let mut f = 0;
    while f < frames {
        let (front, time) = {
            let p = &node(m, n).player;
            (p.queue.front().copied(), p.time)
        };
        let Some(s) = front else {
            node_mut(m, n).player.time += (frames - f) as i64;
            break;
        };
        if let Some(start) = s.start.filter(|t| *t > time) {
            let wait = ((start - time) as usize).min(frames - f);
            f += wait;
            node_mut(m, n).player.time += wait as i64;
            continue;
        }
        cache.entry(s.buffer).or_insert_with(|| {
            let src = read_channels(m, s.buffer);
            let len = buffer(m, s.buffer).length as usize;
            remap(src, channels, len)
        });
        let data = &cache[&s.buffer];
        let len = buffer(m, s.buffer).length as usize;
        let take = len.saturating_sub(s.pos).min(frames - f);
        for (c, ch) in data.iter().enumerate() {
            out[c][f..f + take].copy_from_slice(&ch[s.pos..s.pos + take]);
        }
        f += take;
        let p = &mut node_mut(m, n).player;
        p.time += take as i64;
        let end = s.pos + take >= len;
        if let Some(q) = p.queue.front_mut() {
            q.pos = if end && s.loops && len > 0 { 0 } else { s.pos + take };
        }
        if end && !(s.loops && len > 0) {
            if let Some(done) = p.queue.pop_front() {
                cache.remove(&done.buffer);
                finish_scheduled(m, done);
            }
        }
    }
    out
}

fn render_mixer(m: &mut Machine, e: Id, n: Id, frames: usize, asbd: Asbd, depth: u32) -> Vec<Vec<f32>> {
    let channels = asbd.channels as usize;
    let mut out = vec![vec![0.0f32; frames]; channels];
    let mut inputs: Vec<Connection> = connections(m, n).into_iter().filter(|c| c.dst == n).collect();
    inputs.sort_by_key(|c| c.dst_bus);
    for c in inputs {
        if c.asbd.rate != asbd.rate {
            m.crash(&format!("AVAudioMixerNode sample-rate conversion from {} Hz to {} Hz is not implemented yet", c.asbd.rate, asbd.rate));
        }
        let src = render(m, e, c.src, c.src_bus, frames, depth + 1);
        let (volume, pan) = {
            let d = node(m, c.src);
            (d.volume, d.pan.clamp(-1.0, 1.0))
        };
        let mapped = remap(src, channels, frames);
        for (k, ch) in mapped.iter().enumerate() {
            let balance = match (channels, k) {
                (2, 0) => (1.0 - pan).min(1.0),
                (2, 1) => (1.0 + pan).min(1.0),
                _ => 1.0,
            };
            let gain = volume * balance;
            for (o, v) in out[k].iter_mut().zip(ch) {
                *o += v * gain;
            }
        }
    }
    let gain = node(m, n).output_volume;
    for ch in out.iter_mut() {
        for v in ch.iter_mut() {
            *v *= gain;
        }
    }
    out
}

fn pull(m: &mut Machine, e: Id, n: Id, bus: u32, frames: usize, asbd: Asbd, depth: u32) -> Vec<Vec<f32>> {
    let channels = asbd.channels as usize;
    let Some(c) = connections(m, n).into_iter().find(|c| c.dst == n && c.dst_bus == bus) else {
        return vec![vec![0.0; frames]; channels];
    };
    if c.asbd.rate != asbd.rate {
        m.crash(&format!("AVAudioEngine sample-rate conversion from {} Hz to {} Hz is not implemented yet", c.asbd.rate, asbd.rate));
    }
    let src = render(m, e, c.src, c.src_bus, frames, depth + 1);
    remap(src, channels, frames)
}

fn render(m: &mut Machine, e: Id, n: Id, bus: u32, frames: usize, depth: u32) -> Vec<Vec<f32>> {
    if depth > MAX_DEPTH {
        m.crash("AVAudioEngine graph contains a cycle");
    }
    let kind = node(m, n).kind;
    let asbd = output_asbd(m, n, bus);
    let channels = asbd.channels as usize;
    let out = match kind {
        Kind::Output => {
            let input = input_asbd(m, n, 0);
            let pulled = pull(m, e, n, 0, frames, input, depth);
            remap(pulled, channels, frames)
        }
        Kind::Input => {
            let samples = if channels > 0 { super::mic::read(m, frames, asbd.rate) } else { Vec::new() };
            let volume = node(m, n).volume;
            let samples: Vec<f32> = samples.into_iter().map(|v| v * volume).collect();
            remap(vec![samples], channels, frames)
        }
        Kind::Mixer => render_mixer(m, e, n, frames, asbd, depth),
        Kind::Player => render_player(m, n, frames, channels),
    };
    feed_taps(m, e, n, bus, &out, frames);
    out
}

fn feed_taps(m: &mut Machine, e: Id, n: Id, bus: u32, out: &[Vec<f32>], frames: usize) {
    let count = node(m, n).taps.len();
    for i in 0..count {
        let (tap_bus, channels) = {
            let t = &node(m, n).taps[i];
            (t.bus, t.asbd.channels as usize)
        };
        if tap_bus != bus {
            continue;
        }
        let mapped = remap(out.to_vec(), channels, frames);
        {
            let t = &mut node_mut(m, n).taps[i];
            if t.pending.len() != channels {
                t.pending = vec![Vec::new(); channels];
            }
            for (p, s) in t.pending.iter_mut().zip(mapped) {
                p.extend(s);
            }
            t.pending_frames += frames;
        }
        loop {
            let (size, asbd, block, start, ready) = {
                let t = &node(m, n).taps[i];
                (t.size, t.asbd, t.block, t.start, t.pending_frames >= t.size)
            };
            if !ready {
                break;
            }
            let chunk: Vec<Vec<f32>> = {
                let t = &mut node_mut(m, n).taps[i];
                t.pending_frames -= size;
                t.start += size as i64;
                t.pending.iter_mut().map(|p| p.drain(..size).collect()).collect()
            };
            let buf = new_buffer(m, asbd, size as u32);
            write_channels(m, buf, &chunk, size);
            let host = host_time_for(m, e, start, asbd.rate);
            let when = new_time(m, full_time_data(host, start, asbd.rate));
            let b = crate::libc::blocks::copy_block(m, block);
            call_later(m, b, vec![buf, when], vec![buf, when]);
        }
    }
}

fn host_time_for(m: &Machine, e: Id, sample: i64, rate: f64) -> u64 {
    let d = engine(m, e);
    let offset = if rate > 0.0 { (sample - d.start_sample) as f64 / rate * 1e9 } else { 0.0 };
    (d.start_host as f64 + offset).max(0.0) as u64
}

fn render_cycle(m: &mut Machine, e: Id, frames: usize) {
    let (output, input) = {
        let d = engine(m, e);
        (d.output, d.input)
    };
    let out = render(m, e, output, 0, frames, 0);
    if input != NIL && !node(m, input).taps.is_empty() && !connections(m, input).iter().any(|c| c.src == input) {
        render(m, e, input, 0, frames, 0);
    }
    let rate = output_asbd(m, output, 0).rate.round().max(1.0) as u32;
    let stereo = remap(out, 2, frames);
    let mut interleaved = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        interleaved.push(stereo[0][i]);
        interleaved.push(stereo[1][i]);
    }
    let d = engine_mut(m, e);
    d.sample_time += frames as i64;
    let voice = d.voice;
    if voice != 0 {
        super::audio::mixer(m).with_stream(voice, |s| s.chunks.push_back(Chunk { tag: 0, frames: interleaved, rate }));
    }
}

pub fn pump(m: &mut Machine) {
    for e in m.fw.audioengine.running.clone() {
        let Some(voice) = m.objc.host::<EngineData>(e).filter(|d| d.running).map(|d| d.voice) else { continue };
        super::audio::mixer(m).drop_consumed(voice);
        let target = (HW_RATE * super::audiounit::buffered_seconds(m)) as usize;
        let mut queued = super::audio::mixer(m).with_stream(voice, |s| s.chunks.iter().map(|c| c.frames.len() / 2).sum::<usize>().saturating_sub(s.pos as usize)).unwrap_or(0);
        let mut guard = 0;
        while queued < target && guard < 64 {
            guard += 1;
            render_cycle(m, e, SLICE_FRAMES);
            queued += SLICE_FRAMES;
            if !m.objc.host::<EngineData>(e).is_some_and(|d| d.running) {
                break;
            }
        }
    }
}

fn node_engine(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = node(m, this).engine;
    m.ret_u32(r);
}

fn node_inputs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = input_count(m, this);
    m.ret_u32(r);
}

fn node_outputs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    node(m, this);
    m.ret_u32(1);
}

fn node_input_format(m: &mut Machine) {
    let (this, _sel, bus): (Id, Sel, u32) = m.args();
    if bus >= input_count(m, this) {
        objc::raise_exception(m, AVFAUDIO, &format!("required condition is false: bus {bus} < number of inputs {}", input_count(m, this)));
    }
    let a = input_asbd(m, this, bus);
    let f = new_format(m, a);
    let r = autorelease(m, f);
    m.ret_u32(r);
}

fn node_output_format(m: &mut Machine) {
    let (this, _sel, bus): (Id, Sel, u32) = m.args();
    if bus > 0 {
        objc::raise_exception(m, AVFAUDIO, &format!("required condition is false: bus {bus} < number of outputs 1"));
    }
    let a = output_asbd(m, this, bus);
    let f = new_format(m, a);
    let r = autorelease(m, f);
    m.ret_u32(r);
}

fn node_install_tap(m: &mut Machine) {
    let (this, _sel, bus, size, format, block): (Id, Sel, u32, u32, Id, GuestPtr) = m.args();
    if node(m, this).taps.iter().any(|t| t.bus == bus) {
        objc::raise_exception(m, AVFAUDIO, "required condition is false: nullptr == Tap()");
    }
    if bus > 0 {
        objc::raise_exception(m, AVFAUDIO, &format!("required condition is false: bus {bus} < number of outputs 1"));
    }
    let bus_asbd = output_asbd(m, this, bus);
    let asbd = if format == NIL { bus_asbd } else { format_asbd(m, format) };
    if asbd.rate != bus_asbd.rate {
        objc::raise_exception(m, AVFAUDIO, &format!("required condition is false: format.sampleRate == hwFormat.sampleRate ({} vs {})", asbd.rate, bus_asbd.rate));
    }
    let size = (size as f64).clamp(asbd.rate * 0.1, asbd.rate * 0.4).round().max(1.0) as usize;
    let block = crate::libc::blocks::copy_block(m, block);
    let start = node(m, this).engine;
    let start = m.objc.host::<EngineData>(start).map(|d| d.sample_time).unwrap_or(0);
    node_mut(m, this).taps.push(Tap { bus, size, asbd, block, pending: Vec::new(), pending_frames: 0, start });
}

fn node_remove_tap(m: &mut Machine) {
    let (this, _sel, bus): (Id, Sel, u32) = m.args();
    let removed: Vec<GuestPtr> = {
        let n = node_mut(m, this);
        let gone = n.taps.iter().filter(|t| t.bus == bus).map(|t| t.block).collect();
        n.taps.retain(|t| t.bus != bus);
        gone
    };
    for b in removed {
        crate::libc::blocks::release_block(m, b);
    }
}

fn node_last_render_time(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let e = node(m, this).engine;
    let running = m.objc.host::<EngineData>(e).is_some_and(|d| d.running);
    if !running {
        m.ret_u32(NIL);
        return;
    }
    let rate = output_asbd(m, this, 0).rate;
    let sample = engine(m, e).sample_time;
    let host = host_time_for(m, e, sample, rate);
    let t = new_time(m, full_time_data(host, sample, rate));
    let r = autorelease(m, t);
    m.ret_u32(r);
}

fn node_reset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if node(m, this).kind == Kind::Player {
        stop_player(m, this);
    }
}

fn node_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(n) = m.objc.host_mut::<NodeData>(this) {
        let taps: Vec<GuestPtr> = n.taps.drain(..).map(|t| t.block).collect();
        let queued: Vec<Scheduled> = n.player.queue.drain(..).collect();
        for b in taps {
            crate::libc::blocks::release_block(m, b);
        }
        for s in queued {
            crate::libc::blocks::release_block(m, s.completion);
            objc::release(m, s.buffer);
        }
    }
    free_object(m, this);
}

fn mixer_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, new_node_data(Kind::Mixer, NIL));
    m.ret_u32(this);
}

fn mixer_output_volume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = node(m, this).output_volume;
    m.ret_f32(r);
}

fn mixer_set_output_volume(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    node_mut(m, this).output_volume = v.clamp(0.0, 1.0);
}

fn mixer_next_bus(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = next_input_bus(m, this);
    m.ret_u32(r);
}

fn mixing_volume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = node(m, this).volume;
    m.ret_f32(r);
}

fn mixing_set_volume(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    node_mut(m, this).volume = v.clamp(0.0, 1.0);
}

fn mixing_pan(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = node(m, this).pan;
    m.ret_f32(r);
}

fn mixing_set_pan(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    node_mut(m, this).pan = v.clamp(-1.0, 1.0);
}

fn player_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, new_node_data(Kind::Player, NIL));
    m.ret_u32(this);
}

fn schedule(m: &mut Machine, this: Id, buf: Id, when: Id, options: u32, handler: GuestPtr) {
    let have = buffer(m, buf).asbd.channels;
    let want = output_asbd(m, this, 0).channels;
    if have != want {
        objc::raise_exception(m, AVFAUDIO, &format!("required condition is false: _outputFormat.channelCount == buffer.format.channelCount ({want} vs {have})"));
    }
    let start = if when == NIL {
        None
    } else {
        let t = time(m, when);
        if t.flags & TIME_SAMPLE_VALID != 0 {
            Some(t.sample)
        } else {
            let rate = output_asbd(m, this, 0).rate;
            let now = (m.now_seconds() * 1e9) as i64;
            let ahead = ((t.host as i64 - now) as f64 / 1e9 * rate).max(0.0) as i64;
            Some(node(m, this).player.time + ahead)
        }
    };
    let dropped: Vec<Scheduled> = {
        let q = &mut node_mut(m, this).player.queue;
        if options & OPTION_INTERRUPTS != 0 {
            q.drain(..).collect()
        } else if options & OPTION_INTERRUPTS_AT_LOOP != 0 {
            if let Some(f) = q.front_mut() {
                f.loops = false;
            }
            q.drain(1.min(q.len())..).collect()
        } else {
            Vec::new()
        }
    };
    for s in dropped {
        finish_scheduled(m, s);
    }
    let buffer = objc::retain(m, buf);
    let completion = if handler != 0 { crate::libc::blocks::copy_block(m, handler) } else { 0 };
    node_mut(m, this).player.queue.push_back(Scheduled { buffer, pos: 0, loops: options & OPTION_LOOPS != 0, completion, start });
}

fn player_schedule_buffer(m: &mut Machine) {
    let (this, _sel, buf, handler): (Id, Sel, Id, GuestPtr) = m.args();
    schedule(m, this, buf, NIL, 0, handler);
}

fn player_schedule_buffer_at(m: &mut Machine) {
    let (this, _sel, buf, when, options, handler): (Id, Sel, Id, Id, u32, GuestPtr) = m.args();
    schedule(m, this, buf, when, options, handler);
}

fn player_play(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    node_mut(m, this).player.playing = true;
}

fn player_pause(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    node_mut(m, this).player.playing = false;
}

fn player_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    stop_player(m, this);
}

fn player_is_playing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = node(m, this).player.playing;
    m.ret_bool(r);
}

const MIXING: [(&str, crate::HostFn); 4] = [("volume", mixing_volume), ("setVolume:", mixing_set_volume), ("pan", mixing_pan), ("setPan:", mixing_set_pan)];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVAudioFormat",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initStandardFormatWithSampleRate:channels:", format_init_standard),
            ("initWithCommonFormat:sampleRate:channels:interleaved:", format_init_common),
            ("initWithStreamDescription:", format_init_stream),
            ("sampleRate", format_sample_rate),
            ("channelCount", format_channel_count),
            ("commonFormat", format_common),
            ("isInterleaved", format_is_interleaved),
            ("isStandard", format_is_standard),
            ("streamDescription", format_stream_description),
            ("isEqual:", format_is_equal),
            ("hash", format_hash),
            ("copyWithZone:", format_copy),
            ("dealloc", format_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAudioBuffer",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("format", buffer_format), ("audioBufferList", buffer_list), ("mutableAudioBufferList", buffer_mutable_list), ("dealloc", buffer_dealloc)],
    },
    ClassTemplate {
        name: "AVAudioPCMBuffer",
        superclass: Some("AVAudioBuffer"),
        class_methods: &[],
        instance_methods: &[
            ("initWithPCMFormat:frameCapacity:", buffer_init),
            ("frameLength", buffer_frame_length),
            ("setFrameLength:", buffer_set_frame_length),
            ("frameCapacity", buffer_frame_capacity),
            ("stride", buffer_stride),
            ("floatChannelData", buffer_float_data),
            ("int16ChannelData", buffer_int16_data),
            ("int32ChannelData", buffer_int32_data),
        ],
    },
    ClassTemplate {
        name: "AVAudioTime",
        superclass: Some("NSObject"),
        class_methods: &[
            ("timeWithSampleTime:atRate:", time_with_sample),
            ("timeWithHostTime:", time_with_host),
            ("timeWithHostTime:sampleTime:atRate:", time_with_full),
            ("timeWithAudioTimeStamp:sampleRate:", time_with_stamp),
            ("hostTimeForSeconds:", time_host_for_seconds),
            ("secondsForHostTime:", time_seconds_for_host),
        ],
        instance_methods: &[
            ("initWithSampleTime:atRate:", time_init_sample),
            ("initWithHostTime:", time_init_host),
            ("initWithHostTime:sampleTime:atRate:", time_init_full),
            ("initWithAudioTimeStamp:sampleRate:", time_init_stamp),
            ("sampleTime", time_sample_time),
            ("sampleRate", time_sample_rate),
            ("hostTime", time_host_time),
            ("isSampleTimeValid", time_sample_valid),
            ("isHostTimeValid", time_host_valid),
            ("audioTimeStamp", time_stamp),
        ],
    },
    ClassTemplate {
        name: "AVAudioNode",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("engine", node_engine),
            ("numberOfInputs", node_inputs),
            ("numberOfOutputs", node_outputs),
            ("inputFormatForBus:", node_input_format),
            ("outputFormatForBus:", node_output_format),
            ("installTapOnBus:bufferSize:format:block:", node_install_tap),
            ("removeTapOnBus:", node_remove_tap),
            ("lastRenderTime", node_last_render_time),
            ("reset", node_reset),
            ("dealloc", node_dealloc),
        ],
    },
    ClassTemplate { name: "AVAudioIONode", superclass: Some("AVAudioNode"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVAudioOutputNode", superclass: Some("AVAudioIONode"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVAudioInputNode", superclass: Some("AVAudioIONode"), class_methods: &[], instance_methods: &MIXING },
    ClassTemplate {
        name: "AVAudioMixerNode",
        superclass: Some("AVAudioNode"),
        class_methods: &[],
        instance_methods: &[
            ("init", mixer_init),
            ("outputVolume", mixer_output_volume),
            ("setOutputVolume:", mixer_set_output_volume),
            ("nextAvailableInputBus", mixer_next_bus),
            MIXING[0],
            MIXING[1],
            MIXING[2],
            MIXING[3],
        ],
    },
    ClassTemplate {
        name: "AVAudioPlayerNode",
        superclass: Some("AVAudioNode"),
        class_methods: &[],
        instance_methods: &[
            ("init", player_init),
            ("scheduleBuffer:completionHandler:", player_schedule_buffer),
            ("scheduleBuffer:atTime:options:completionHandler:", player_schedule_buffer_at),
            ("play", player_play),
            ("pause", player_pause),
            ("stop", player_stop),
            ("isPlaying", player_is_playing),
            MIXING[0],
            MIXING[1],
            MIXING[2],
            MIXING[3],
        ],
    },
    ClassTemplate {
        name: "AVAudioEngine",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", engine_init),
            ("outputNode", engine_output_node),
            ("mainMixerNode", engine_main_mixer),
            ("inputNode", engine_input_node),
            ("attachNode:", engine_attach),
            ("detachNode:", engine_detach),
            ("connect:to:format:", engine_connect),
            ("connect:to:fromBus:toBus:format:", engine_connect_buses),
            ("disconnectNodeInput:", engine_disconnect_input),
            ("disconnectNodeInput:bus:", engine_disconnect_input_bus),
            ("disconnectNodeOutput:", engine_disconnect_output),
            ("disconnectNodeOutput:bus:", engine_disconnect_output_bus),
            ("prepare", engine_prepare),
            ("startAndReturnError:", engine_start),
            ("pause", engine_pause),
            ("stop", engine_stop),
            ("reset", engine_reset),
            ("isRunning", engine_is_running),
            ("dealloc", engine_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dyld::host_fn_trampoline;
    use crate::testbench::Bench;
    use crate::HostFn;
    use std::cell::RefCell;

    type TapRecord = (i64, Vec<f32>, Vec<f32>);

    thread_local! {
        static TAPPED: RefCell<Vec<TapRecord>> = const { RefCell::new(Vec::new()) };
        static DONE: RefCell<u32> = const { RefCell::new(0) };
    }

    fn record_tap(m: &mut Machine) {
        let (_block, buf, when): (GuestPtr, Id, Id) = m.args();
        let frames = objc::msg(m, buf, "frameLength", &[]);
        let ptrs = objc::msg(m, buf, "floatChannelData", &[]);
        let read = |m: &Machine, c: u32| -> Vec<f32> {
            let base = m.mem().read_u32(ptrs + 4 * c);
            (0..frames).map(|i| m.mem().read_f32(base + 4 * i)).collect()
        };
        let (l, r) = (read(m, 0), read(m, 1));
        let sample = time(m, when).sample;
        TAPPED.with(|t| t.borrow_mut().push((sample, l, r)));
    }

    fn record_done(_m: &mut Machine) {
        DONE.with(|d| *d.borrow_mut() += 1);
    }

    fn block(b: &mut Bench, name: &'static str, f: HostFn) -> GuestPtr {
        let invoke = host_fn_trampoline(&mut b.m, name, f);
        let desc = b.alloc(8);
        b.write(desc, &[0, 0, 0, 0, 20, 0, 0, 0]);
        let blk = b.alloc(20);
        let words = [0u32, 1 << 28, 0, invoke, desc];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        b.write(blk, &bytes);
        blk
    }

    fn standard(b: &mut Bench, rate: f64, channels: u32) -> Id {
        let f = b.class_msg("AVAudioFormat", "alloc", &[]);
        let bits = rate.to_bits();
        b.msg(f, "initStandardFormatWithSampleRate:channels:", &[bits as u32, (bits >> 32) as u32, channels])
    }

    #[test]
    fn formats_describe_their_stream_layout() {
        let mut b = Bench::new();
        let f = standard(&mut b, 48000.0, 2);
        assert_ne!(f, NIL);
        let desc = b.msg(f, "streamDescription", &[]);
        let a = Asbd::read(&b.m, desc);
        assert_eq!((a.rate, a.format, a.flags, a.bytes_per_frame, a.channels, a.bits), (48000.0, LPCM, 0x29, 4, 2, 32));
        assert_eq!(b.msg(f, "commonFormat", &[]), COMMON_FLOAT32);
        assert_eq!(b.msg(f, "isInterleaved", &[]) & 0xff, 0);
        assert_eq!(b.msg(f, "isStandard", &[]) & 0xff, 1);
        let g = b.class_msg("AVAudioFormat", "alloc", &[]);
        let bits = 48000f64.to_bits();
        let g = b.msg(g, "initWithCommonFormat:sampleRate:channels:interleaved:", &[COMMON_INT16, bits as u32, (bits >> 32) as u32, 2, 1]);
        let gdesc = b.msg(g, "streamDescription", &[]);
        let gd = Asbd::read(&b.m, gdesc);
        assert_eq!((gd.flags, gd.bytes_per_frame, gd.bits), (FLAG_SIGNED | FLAG_PACKED, 4, 16));
        assert_eq!(b.msg(g, "isEqual:", &[f]) & 0xff, 0);
        let h = b.class_msg("AVAudioFormat", "alloc", &[]);
        let h = b.msg(h, "initWithStreamDescription:", &[desc]);
        assert_eq!(b.msg(h, "isEqual:", &[f]) & 0xff, 1);
        assert_eq!(standard(&mut b, 44100.0, 3), NIL);
    }

    #[test]
    fn pcm_buffers_expose_channel_pointers_and_sized_buffer_lists() {
        let mut b = Bench::new();
        let f = b.class_msg("AVAudioFormat", "alloc", &[]);
        let bits = 22050f64.to_bits();
        let f = b.msg(f, "initWithCommonFormat:sampleRate:channels:interleaved:", &[COMMON_INT16, bits as u32, (bits >> 32) as u32, 2, 1]);
        let buf = b.class_msg("AVAudioPCMBuffer", "alloc", &[]);
        let buf = b.msg(buf, "initWithPCMFormat:frameCapacity:", &[f, 8]);
        assert_eq!((b.msg(buf, "frameCapacity", &[]), b.msg(buf, "frameLength", &[]), b.msg(buf, "stride", &[])), (8, 0, 2));
        assert_eq!(b.msg(buf, "floatChannelData", &[]), 0);
        let ptrs = b.msg(buf, "int16ChannelData", &[]);
        assert_eq!(b.read_u32(ptrs + 4), b.read_u32(ptrs) + 2);
        b.msg(buf, "setFrameLength:", &[5]);
        let abl = b.msg(buf, "audioBufferList", &[]);
        assert_eq!((b.read_u32(abl), b.read_u32(abl + 4), b.read_u32(abl + 8), b.read_u32(abl + 12)), (1, 2, 20, b.read_u32(ptrs)));
        let s = standard(&mut b, 44100.0, 2);
        let fb = b.class_msg("AVAudioPCMBuffer", "alloc", &[]);
        let fb = b.msg(fb, "initWithPCMFormat:frameCapacity:", &[s, 16]);
        b.msg(fb, "setFrameLength:", &[16]);
        let abl = b.msg(fb, "audioBufferList", &[]);
        let ptrs = b.msg(fb, "floatChannelData", &[]);
        assert_eq!(b.read_u32(abl), 2);
        assert_eq!((b.read_u32(abl + 4), b.read_u32(abl + 8)), (1, 64));
        assert_eq!((b.read_u32(abl + 12), b.read_u32(abl + 24)), (b.read_u32(ptrs), b.read_u32(ptrs + 4)));
    }

    #[test]
    fn output_taps_receive_the_mixed_samples_of_a_scheduled_buffer() {
        let mut b = Bench::new();
        TAPPED.with(|t| t.borrow_mut().clear());
        DONE.with(|d| *d.borrow_mut() = 0);
        let e = b.class_msg("AVAudioEngine", "alloc", &[]);
        let e = b.msg(e, "init", &[]);
        let player = b.class_msg("AVAudioPlayerNode", "alloc", &[]);
        let player = b.msg(player, "init", &[]);
        b.msg(e, "attachNode:", &[player]);
        let mixer = b.msg(e, "mainMixerNode", &[]);
        b.msg(e, "connect:to:format:", &[player, mixer, NIL]);
        assert_eq!(b.msg(player, "engine", &[]), e);
        assert_eq!(b.msg(mixer, "nextAvailableInputBus", &[]), 1);
        let frames = 4410usize;
        let f = standard(&mut b, HW_RATE, 2);
        let buf = b.class_msg("AVAudioPCMBuffer", "alloc", &[]);
        let buf = b.msg(buf, "initWithPCMFormat:frameCapacity:", &[f, frames as u32]);
        let ramp: Vec<f32> = (0..frames).map(|i| i as f32 / frames as f32).collect();
        let neg: Vec<f32> = ramp.iter().map(|v| -v).collect();
        write_channels(&mut b.m, buf, &[ramp.clone(), neg], frames);
        b.msg(player, "setVolume:", &[0.5f32.to_bits()]);
        let done = block(&mut b, "<test buffer done>", record_done);
        b.msg(player, "scheduleBuffer:completionHandler:", &[buf, done]);
        b.msg(player, "play", &[]);
        let out = b.msg(e, "outputNode", &[]);
        let tap = block(&mut b, "<test output tap>", record_tap);
        b.msg(out, "installTapOnBus:bufferSize:format:block:", &[0, 1024, NIL, tap]);
        render_cycle(&mut b.m, e, frames);
        render_cycle(&mut b.m, e, 16);
        for _ in 0..200 {
            if TAPPED.with(|t| !t.borrow().is_empty()) && DONE.with(|d| *d.borrow()) == 1 {
                break;
            }
            crate::thread::run_ready_threads(&mut b.m);
        }
        assert_eq!(DONE.with(|d| *d.borrow()), 1);
        let tapped = TAPPED.with(|t| t.borrow().clone());
        assert_eq!(tapped.len(), 1);
        let (sample, l, r) = &tapped[0];
        assert_eq!((*sample, l.len()), (0, frames));
        for i in [0, 1, 2205, frames - 1] {
            assert!((l[i] - ramp[i] * 0.5).abs() < 1e-6 && (r[i] + ramp[i] * 0.5).abs() < 1e-6, "frame {i}: {} {}", l[i], r[i]);
        }
        b.msg(out, "removeTapOnBus:", &[0]);
        assert!(node(&b.m, out).taps.is_empty());
    }
}
