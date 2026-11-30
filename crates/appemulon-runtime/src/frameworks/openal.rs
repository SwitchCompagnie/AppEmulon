use super::audio::mixer;
use super::mixer::{from_pcm, Sound};
use crate::frameworks::DataFn;
use crate::objc::ClassTemplate;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::sync::Arc;

const AL_NO_ERROR: i32 = 0;
const AL_INVALID_NAME: i32 = 0xA001;
const AL_INVALID_ENUM: i32 = 0xA002;
const AL_INVALID_VALUE: i32 = 0xA003;
const AL_INVALID_OPERATION: i32 = 0xA004;
const AL_BUFFERS_QUEUED: u32 = 0x1015;
const AL_BUFFERS_PROCESSED: u32 = 0x1016;
const AL_SOURCE_TYPE: u32 = 0x1027;
const AL_STATIC: i32 = 0x1028;
const AL_STREAMING: i32 = 0x1029;
const AL_UNDETERMINED: i32 = 0x1030;
const AL_PITCH: u32 = 0x1003;
const AL_LOOPING: u32 = 0x1007;
const AL_BUFFER: u32 = 0x1009;
const AL_GAIN: u32 = 0x100A;
const AL_SOURCE_STATE: u32 = 0x1010;
const AL_INITIAL: i32 = 0x1011;
const AL_PLAYING: i32 = 0x1012;
const AL_PAUSED: i32 = 0x1013;
const AL_STOPPED: i32 = 0x1014;

pub struct SourceData {
    pub buffer: u32,
    pub voice: Option<u64>,
    pub gain: f32,
    pub pitch: f32,
    pub looping: bool,
    pub state: i32,
    pub params: HashMap<u32, i32>,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub direction: [f32; 3],
    pub relative: bool,
    pub reference: f32,
    pub rolloff: f32,
    pub max_distance: f32,
    pub min_gain: f32,
    pub max_gain: f32,
    pub queue: std::collections::VecDeque<u32>,
    pub processed: usize,
    pub stream: Option<u64>,
}

impl Default for SourceData {
    fn default() -> Self {
        SourceData {
            buffer: 0,
            voice: None,
            gain: 1.0,
            pitch: 1.0,
            looping: false,
            state: AL_INITIAL,
            params: HashMap::new(),
            position: [0.0; 3],
            velocity: [0.0; 3],
            direction: [0.0; 3],
            relative: false,
            reference: 1.0,
            rolloff: 1.0,
            max_distance: f32::MAX,
            min_gain: 0.0,
            max_gain: 1.0,
            queue: std::collections::VecDeque::new(),
            processed: 0,
            stream: None,
        }
    }
}

pub struct Listener {
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub at: [f32; 3],
    pub up: [f32; 3],
    pub gain: f32,
}

impl Default for Listener {
    fn default() -> Self {
        Listener { position: [0.0; 3], velocity: [0.0; 3], at: [0.0, 0.0, -1.0], up: [0.0, 1.0, 0.0], gain: 1.0 }
    }
}

#[derive(Default)]
pub struct State {
    pub buffers: HashMap<u32, Arc<Sound>>,
    pub sources: HashMap<u32, SourceData>,
    pub next_name: u32,
    pub error: i32,
    pub devices: u32,
    pub contexts: u32,
    pub current: u32,
    pub listener: Listener,
    pub distance_model: Option<i32>,
    pub mixer_output_rate: f64,
}

fn set_error(m: &mut Machine, e: i32) {
    if m.fw.openal.error == AL_NO_ERROR {
        m.fw.openal.error = e;
    }
}

fn alc_open_device(m: &mut Machine) {
    let (_name,): (GuestPtr,) = m.args();
    mixer(m);
    m.fw.openal.devices += 1;
    let p = m.alloc_static(16);
    m.ret_u32(p);
}

fn alc_close_device(m: &mut Machine) {
    let (_d,): (GuestPtr,) = m.args();
    m.fw.openal.devices = m.fw.openal.devices.saturating_sub(1);
    m.ret_bool(true);
}

fn alc_create_context(m: &mut Machine) {
    let (d, _attrs): (GuestPtr, GuestPtr) = m.args();
    m.fw.openal.contexts += 1;
    let p = m.alloc_static(16);
    m.mem_mut().write_u32(p, d);
    m.ret_u32(p);
}

fn alc_destroy_context(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    if m.fw.openal.current == c {
        m.fw.openal.current = 0;
    }
}

fn alc_make_context_current(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    m.fw.openal.current = c;
    m.ret_bool(true);
}

fn alc_process_context(m: &mut Machine) {
    let (_c,): (GuestPtr,) = m.args();
}

fn alc_suspend_context(m: &mut Machine) {
    let (_c,): (GuestPtr,) = m.args();
}

fn al_get_error(m: &mut Machine) {
    let e = std::mem::replace(&mut m.fw.openal.error, AL_NO_ERROR);
    m.ret_i32(e);
}

fn gen(m: &mut Machine, source: bool) {
    let (n, out): (i32, GuestPtr) = m.args();
    for i in 0..n.max(0) as u32 {
        m.fw.openal.next_name += 1;
        let name = m.fw.openal.next_name;
        if source {
            m.fw.openal.sources.insert(name, SourceData::default());
        } else {
            m.fw.openal.buffers.insert(name, Arc::new(Sound { frames: Vec::new(), rate: 44100, mono: true }));
        }
        m.mem_mut().write_u32(out + i * 4, name);
    }
}

fn al_gen_buffers(m: &mut Machine) {
    gen(m, false)
}

fn al_gen_sources(m: &mut Machine) {
    gen(m, true)
}

fn al_delete_buffers(m: &mut Machine) {
    let (n, ptr): (i32, GuestPtr) = m.args();
    for i in 0..n.max(0) as u32 {
        let b = m.mem().read_u32(ptr + i * 4);
        if b != 0 && m.fw.openal.sources.values().any(|x| x.queue.contains(&b) || x.buffer == b) {
            set_error(m, AL_INVALID_OPERATION);
            continue;
        }
        if m.fw.openal.buffers.remove(&b).is_none() && b != 0 {
            set_error(m, AL_INVALID_NAME);
        }
    }
}

fn al_delete_sources(m: &mut Machine) {
    let (n, ptr): (i32, GuestPtr) = m.args();
    for i in 0..n.max(0) as u32 {
        let s = m.mem().read_u32(ptr + i * 4);
        match m.fw.openal.sources.remove(&s) {
            Some(src) => {
                if let Some(v) = src.voice {
                    mixer(m).remove(v);
                }
                if let Some(v) = src.stream {
                    mixer(m).remove_stream(v);
                }
            }
            None => set_error(m, AL_INVALID_NAME),
        }
    }
}

fn al_buffer_data(m: &mut Machine) {
    let (b, format, data, size, freq): (u32, u32, GuestPtr, u32, u32) = m.args();
    let (ch, bits) = match format {
        0x1100 => (1, 8),
        0x1101 => (1, 16),
        0x1102 => (2, 8),
        0x1103 => (2, 16),
        _ => {
            set_error(m, AL_INVALID_ENUM);
            return;
        }
    };
    if !m.fw.openal.buffers.contains_key(&b) {
        set_error(m, AL_INVALID_NAME);
        return;
    }
    let bytes = m.mem().bytes(data, size).to_vec();
    let sound = from_pcm(&bytes, ch, bits, freq);
    m.fw.openal.buffers.insert(b, Arc::new(sound));
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

fn spatial(m: &Machine, x: &SourceData, mono: bool) -> (f32, (f32, f32)) {
    let l = &m.fw.openal.listener;
    let rel = if x.relative { x.position } else { sub(x.position, l.position) };
    let d = len(rel);
    let model = m.fw.openal.distance_model.unwrap_or(0xD002);
    let attenuation = if model == 0 {
        1.0
    } else {
        let clamped = matches!(model, 0xD002 | 0xD004 | 0xD006);
        let dist = if clamped { d.clamp(x.reference, x.max_distance.max(x.reference)) } else { d };
        match model {
            0xD003 | 0xD004 => {
                let span = (x.max_distance - x.reference).max(1e-6);
                (1.0 - x.rolloff * (dist - x.reference) / span).clamp(0.0, 1.0)
            }
            0xD005 | 0xD006 => {
                if x.reference <= 0.0 {
                    1.0
                } else {
                    (dist / x.reference).max(1e-6).powf(-x.rolloff)
                }
            }
            _ => {
                let denom = x.reference + x.rolloff * (dist - x.reference);
                if denom <= 0.0 { 1.0 } else { x.reference / denom }
            }
        }
    };
    let gain = (x.gain * attenuation).clamp(x.min_gain, x.max_gain) * l.gain;
    if !mono || d < 1e-6 {
        return (gain, (1.0, 1.0));
    }
    let right = cross(l.at, l.up);
    let rl = len(right);
    let pan = if rl > 1e-6 { (dot(rel, right) / (rl * d)).clamp(-1.0, 1.0) } else { 0.0 };
    let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
    let k = std::f32::consts::SQRT_2;
    (gain, (angle.cos() * k, angle.sin() * k))
}

fn apply_voice(m: &mut Machine, s: u32) {
    let Some((voice, buffer, stream)) = m.fw.openal.sources.get(&s).map(|x| (x.voice, if x.buffer != 0 { x.buffer } else { x.queue.front().copied().unwrap_or(0) }, x.stream)) else {
        return;
    };
    let mono = m.fw.openal.buffers.get(&buffer).is_some_and(|b| b.mono);
    let Some(x) = m.fw.openal.sources.get(&s) else {
        return;
    };
    let (gain, pan) = spatial(m, x, mono);
    let (pitch, looping) = (x.pitch, x.looping);
    if let Some(v) = voice {
        mixer(m).with(v, |vo| {
            vo.gain = gain;
            vo.pitch = pitch;
            vo.pan = pan;
            vo.loops = if looping { -1 } else { 0 };
        });
    }
    if let Some(v) = stream {
        if (pitch - 1.0).abs() > 1e-3 {
            m.crash(&format!("OpenAL: pitch {pitch} on a streaming (queued buffers) source is not implemented yet"));
        }
        if looping {
            m.crash("OpenAL: AL_LOOPING on a streaming (queued buffers) source is not implemented yet");
        }
        mixer(m).with_stream(v, |st| {
            st.gain = gain;
            st.pan = pan;
        });
    }
}

fn sync_queue(m: &mut Machine, s: u32) {
    let Some((stream, state, queued)) = m.fw.openal.sources.get(&s).map(|x| (x.stream, x.state, x.queue.len())) else {
        return;
    };
    if state == AL_STOPPED {
        if let Some(x) = m.fw.openal.sources.get_mut(&s) {
            x.processed = queued;
        }
        return;
    }
    if state == AL_INITIAL {
        return;
    }
    let Some(v) = stream else { return };
    let done = mixer(m).take_consumed_for(&[v]).len();
    let empty = mixer(m).with_stream(v, |st| st.chunks.is_empty()).unwrap_or(true);
    if let Some(x) = m.fw.openal.sources.get_mut(&s) {
        x.processed = (x.processed + done).min(x.queue.len());
        if x.state == AL_PLAYING && empty && x.processed == x.queue.len() {
            x.state = AL_STOPPED;
        }
    }
}

fn chunk_of(m: &Machine, b: u32) -> super::mixer::Chunk {
    let sound = m.fw.openal.buffers.get(&b).cloned();
    match sound {
        Some(snd) => super::mixer::Chunk { tag: b, frames: snd.frames.clone(), rate: snd.rate },
        None => super::mixer::Chunk { tag: b, frames: Vec::new(), rate: 44100 },
    }
}

fn al_source_queue_buffers(m: &mut Machine) {
    let (s, n, ptr): (u32, i32, GuestPtr) = m.args();
    let Some((buffer, queued)) = m.fw.openal.sources.get(&s).map(|x| (x.buffer, x.queue.len())) else {
        set_error(m, AL_INVALID_NAME);
        return;
    };
    if buffer != 0 && queued == 0 {
        set_error(m, AL_INVALID_OPERATION);
        return;
    }
    let names: Vec<u32> = (0..n.max(0) as u32).map(|i| m.mem().read_u32(ptr + i * 4)).collect();
    if names.iter().any(|b| *b != 0 && !m.fw.openal.buffers.contains_key(b)) {
        set_error(m, AL_INVALID_NAME);
        return;
    }
    let stream = match m.fw.openal.sources.get(&s).and_then(|x| x.stream) {
        Some(v) => v,
        None => {
            let v = mixer(m).add_stream();
            if let Some(x) = m.fw.openal.sources.get_mut(&s) {
                x.stream = Some(v);
            }
            v
        }
    };
    let state = m.fw.openal.sources.get(&s).map(|x| x.state).unwrap_or(AL_INITIAL);
    let chunks: Vec<super::mixer::Chunk> = names.iter().map(|b| chunk_of(m, *b)).collect();
    if let Some(x) = m.fw.openal.sources.get_mut(&s) {
        x.queue.extend(names.iter().copied());
    }
    if state == AL_PLAYING || state == AL_PAUSED {
        mixer(m).with_stream(stream, |st| st.chunks.extend(chunks));
    }
    apply_voice(m, s);
}

fn al_source_unqueue_buffers(m: &mut Machine) {
    let (s, n, out): (u32, i32, GuestPtr) = m.args();
    if !m.fw.openal.sources.contains_key(&s) {
        set_error(m, AL_INVALID_NAME);
        return;
    }
    sync_queue(m, s);
    let processed = m.fw.openal.sources.get(&s).map(|x| x.processed).unwrap_or(0);
    if n < 0 || n as usize > processed {
        set_error(m, AL_INVALID_VALUE);
        return;
    }
    for i in 0..n as u32 {
        let b = m.fw.openal.sources.get_mut(&s).and_then(|x| {
            x.processed -= 1;
            x.queue.pop_front()
        });
        m.mem_mut().write_u32(out + i * 4, b.unwrap_or(0));
    }
}

fn start_stream(m: &mut Machine, s: u32) {
    let Some((stream, queue)) = m.fw.openal.sources.get(&s).map(|x| (x.stream, x.queue.clone())) else {
        return;
    };
    let Some(v) = stream else { return };
    mixer(m).drop_consumed(v);
    let chunks: Vec<super::mixer::Chunk> = queue.iter().map(|b| chunk_of(m, *b)).collect();
    mixer(m).with_stream(v, |st| {
        st.chunks = chunks.into_iter().collect();
        st.pos = 0.0;
        st.playing = true;
    });
    if let Some(x) = m.fw.openal.sources.get_mut(&s) {
        x.processed = 0;
        x.state = AL_PLAYING;
    }
    apply_voice(m, s);
}

fn apply_all(m: &mut Machine) {
    let names: Vec<u32> = m.fw.openal.sources.keys().copied().collect();
    for s in names {
        apply_voice(m, s);
    }
}

fn set_listener(m: &mut Machine, param: u32, v: &[f32]) {
    let l = &mut m.fw.openal.listener;
    match param {
        0x1004 if v.len() >= 3 => l.position = [v[0], v[1], v[2]],
        0x1006 if v.len() >= 3 => l.velocity = [v[0], v[1], v[2]],
        0x100F if v.len() >= 6 => {
            l.at = [v[0], v[1], v[2]];
            l.up = [v[3], v[4], v[5]];
        }
        0x100A if !v.is_empty() && v[0] >= 0.0 => l.gain = v[0],
        0x100A => {
            set_error(m, AL_INVALID_VALUE);
            return;
        }
        _ => {
            set_error(m, AL_INVALID_ENUM);
            return;
        }
    }
    apply_all(m);
}

fn al_listenerf(m: &mut Machine) {
    let (param, v): (u32, f32) = m.args();
    set_listener(m, param, &[v]);
}

fn al_listener3f(m: &mut Machine) {
    let (param, x, y, z): (u32, f32, f32, f32) = m.args();
    set_listener(m, param, &[x, y, z]);
}

fn al_listenerfv(m: &mut Machine) {
    let (param, p): (u32, GuestPtr) = m.args();
    let n = if param == 0x100F { 6 } else if param == 0x100A { 1 } else { 3 };
    let v: Vec<f32> = (0..n).map(|i| m.mem().read_f32(p + i * 4)).collect();
    set_listener(m, param, &v);
}

fn al_get_listenerfv(m: &mut Machine) {
    let (param, p): (u32, GuestPtr) = m.args();
    let l = &m.fw.openal.listener;
    let v: Vec<f32> = match param {
        0x1004 => l.position.to_vec(),
        0x1006 => l.velocity.to_vec(),
        0x100F => [l.at, l.up].concat(),
        0x100A => vec![l.gain],
        _ => {
            set_error(m, AL_INVALID_ENUM);
            return;
        }
    };
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_f32(p + i as u32 * 4, *x);
    }
}

fn al_get_listenerf(m: &mut Machine) {
    let (param, p): (u32, GuestPtr) = m.args();
    if param != 0x100A {
        set_error(m, AL_INVALID_ENUM);
        return;
    }
    let g = m.fw.openal.listener.gain;
    m.mem_mut().write_f32(p, g);
}

fn al_get_sourcefv(m: &mut Machine) {
    let (s, param, p): (u32, u32, GuestPtr) = m.args();
    let Some(x) = m.fw.openal.sources.get(&s) else {
        set_error(m, AL_INVALID_NAME);
        return;
    };
    let v = match param {
        0x1004 => x.position,
        0x1006 => x.velocity,
        0x1005 => x.direction,
        _ => {
            m.cpu.set_reg(3, p);
            al_get_sourcef(m);
            return;
        }
    };
    for (i, f) in v.iter().enumerate() {
        m.mem_mut().write_f32(p + i as u32 * 4, *f);
    }
}

fn source_vec(m: &mut Machine, s: u32, param: u32, v: [f32; 3]) {
    let Some(x) = m.fw.openal.sources.get_mut(&s) else {
        set_error(m, AL_INVALID_NAME);
        return;
    };
    match param {
        0x1004 => x.position = v,
        0x1006 => x.velocity = v,
        0x1005 => x.direction = v,
        _ => {
            set_error(m, AL_INVALID_ENUM);
            return;
        }
    }
    apply_voice(m, s);
}

fn al_source3f(m: &mut Machine) {
    let (s, param, x, y, z): (u32, u32, f32, f32, f32) = m.args();
    source_vec(m, s, param, [x, y, z]);
}

fn al_sourcefv(m: &mut Machine) {
    let (s, param, p): (u32, u32, GuestPtr) = m.args();
    if matches!(param, 0x1004..=0x1006) {
        let v = [m.mem().read_f32(p), m.mem().read_f32(p + 4), m.mem().read_f32(p + 8)];
        source_vec(m, s, param, v);
    } else {
        let v = m.mem().read_f32(p);
        set_source_float(m, s, param, v);
    }
}

fn al_is_buffer(m: &mut Machine) {
    let (b,): (u32,) = m.args();
    let r = b == 0 || m.fw.openal.buffers.contains_key(&b);
    m.ret_u32(r as u32);
}

fn al_is_source(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    let r = m.fw.openal.sources.contains_key(&s);
    m.ret_u32(r as u32);
}

fn al_distance_model(m: &mut Machine) {
    let (model,): (i32,) = m.args();
    if model != 0 && !(0xD001..=0xD006).contains(&model) {
        set_error(m, AL_INVALID_VALUE);
        return;
    }
    m.fw.openal.distance_model = Some(model);
    apply_all(m);
}

fn al_sourcei(m: &mut Machine) {
    let (s, param, value): (u32, u32, i32) = m.args();
    if !m.fw.openal.sources.contains_key(&s) {
        set_error(m, AL_INVALID_NAME);
        return;
    }
    match param {
        AL_BUFFER => {
            let b = value as u32;
            if b != 0 && !m.fw.openal.buffers.contains_key(&b) {
                set_error(m, AL_INVALID_VALUE);
                return;
            }
            let stream = m.fw.openal.sources.get_mut(&s).and_then(|x| {
                x.queue.clear();
                x.processed = 0;
                x.stream.take()
            });
            if let Some(v) = stream {
                mixer(m).remove_stream(v);
            }
            let old = m.fw.openal.sources.get_mut(&s).and_then(|x| {
                x.buffer = b;
                x.state = AL_INITIAL;
                x.voice.take()
            });
            if let Some(v) = old {
                mixer(m).remove(v);
            }
        }
        AL_LOOPING => {
            if let Some(x) = m.fw.openal.sources.get_mut(&s) {
                x.looping = value != 0;
            }
            apply_voice(m, s);
        }
        0x202 => {
            if let Some(x) = m.fw.openal.sources.get_mut(&s) {
                x.relative = value != 0;
            }
            apply_voice(m, s);
        }
        _ => {
            if let Some(x) = m.fw.openal.sources.get_mut(&s) {
                x.params.insert(param, value);
            }
        }
    }
}

fn set_source_float(m: &mut Machine, s: u32, param: u32, value: f32) {
    let Some(x) = m.fw.openal.sources.get_mut(&s) else {
        set_error(m, AL_INVALID_NAME);
        return;
    };
    match param {
        AL_GAIN => x.gain = value.max(0.0),
        AL_PITCH => x.pitch = value.max(0.0),
        0x1020 => x.reference = value.max(0.0),
        0x1021 => x.rolloff = value.max(0.0),
        0x1023 => x.max_distance = value.max(0.0),
        0x100D => x.min_gain = value.clamp(0.0, 1.0),
        0x100E => x.max_gain = value.clamp(0.0, 1.0),
        _ => {
            x.params.insert(param, value.to_bits() as i32);
        }
    }
    apply_voice(m, s);
}

fn al_sourcef(m: &mut Machine) {
    let (s, param, value): (u32, u32, f32) = m.args();
    set_source_float(m, s, param, value);
}

fn al_source_play(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    if let Some((stream, state)) = m.fw.openal.sources.get(&s).map(|x| (x.stream, x.state)) {
        if let Some(v) = stream {
            if state == AL_PAUSED {
                mixer(m).with_stream(v, |st| st.playing = true);
                if let Some(x) = m.fw.openal.sources.get_mut(&s) {
                    x.state = AL_PLAYING;
                }
            } else {
                start_stream(m, s);
            }
            return;
        }
    }
    let Some((buffer, voice)) = m.fw.openal.sources.get(&s).map(|x| (x.buffer, x.voice)) else {
        set_error(m, AL_INVALID_NAME);
        return;
    };
    let Some(sound) = m.fw.openal.buffers.get(&buffer).cloned() else {
        if let Some(x) = m.fw.openal.sources.get_mut(&s) {
            x.state = AL_STOPPED;
        }
        return;
    };
    if let Some(v) = voice {
        mixer(m).remove(v);
    }
    let v = mixer(m).add(sound);
    if let Some(x) = m.fw.openal.sources.get_mut(&s) {
        x.voice = Some(v);
        x.state = AL_PLAYING;
    }
    apply_voice(m, s);
    mixer(m).with(v, |vo| vo.playing = true);
}

fn al_source_stop(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    if let Some(v) = m.fw.openal.sources.get(&s).and_then(|x| x.stream) {
        mixer(m).with_stream(v, |st| {
            st.playing = false;
            st.chunks.clear();
            st.pos = 0.0;
        });
        mixer(m).drop_consumed(v);
        if let Some(x) = m.fw.openal.sources.get_mut(&s) {
            x.state = AL_STOPPED;
            x.processed = x.queue.len();
        }
        return;
    }
    let Some(voice) = m.fw.openal.sources.get_mut(&s).map(|x| {
        x.state = AL_STOPPED;
        x.voice
    }) else {
        set_error(m, AL_INVALID_NAME);
        return;
    };
    if let Some(v) = voice {
        mixer(m).with(v, |vo| vo.playing = false);
    }
}

fn al_source_pause(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    if let Some(v) = m.fw.openal.sources.get(&s).and_then(|x| x.stream) {
        sync_queue(m, s);
        mixer(m).with_stream(v, |st| st.playing = false);
        if let Some(x) = m.fw.openal.sources.get_mut(&s) {
            if x.state == AL_PLAYING {
                x.state = AL_PAUSED;
            }
        }
        return;
    }
    let voice = m.fw.openal.sources.get_mut(&s).and_then(|x| {
        if x.state == AL_PLAYING {
            x.state = AL_PAUSED;
        }
        x.voice
    });
    if let Some(v) = voice {
        mixer(m).with(v, |vo| vo.playing = false);
    }
}

fn al_get_sourcei(m: &mut Machine) {
    let (s, param, out): (u32, u32, GuestPtr) = m.args();
    if m.fw.openal.sources.get(&s).is_some_and(|x| x.stream.is_some()) {
        sync_queue(m, s);
    }
    let Some(x) = m.fw.openal.sources.get(&s) else {
        set_error(m, AL_INVALID_NAME);
        return;
    };
    let v = match param {
        AL_SOURCE_STATE => x.state,
        AL_BUFFER => x.buffer as i32,
        AL_LOOPING => x.looping as i32,
        AL_BUFFERS_QUEUED => x.queue.len() as i32,
        AL_BUFFERS_PROCESSED => x.processed as i32,
        AL_SOURCE_TYPE => {
            if !x.queue.is_empty() || x.stream.is_some() {
                AL_STREAMING
            } else if x.buffer != 0 {
                AL_STATIC
            } else {
                AL_UNDETERMINED
            }
        }
        p => x.params.get(&p).copied().unwrap_or(0),
    };
    m.mem_mut().write_u32(out, v as u32);
}

fn alc_get_contexts_device(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    let r = if c == 0 { 0 } else { m.mem().read_u32(c) };
    m.ret_u32(r);
}

fn alc_get_current_context(m: &mut Machine) {
    let r = m.fw.openal.current;
    m.ret_u32(r);
}

fn al_get_sourcef(m: &mut Machine) {
    let (s, param, out): (u32, u32, GuestPtr) = m.args();
    let Some(x) = m.fw.openal.sources.get(&s) else {
        set_error(m, AL_INVALID_NAME);
        return;
    };
    let v = match param {
        AL_GAIN => x.gain,
        AL_PITCH => x.pitch,
        0x1020 => x.reference,
        0x1021 => x.rolloff,
        0x1023 => x.max_distance,
        0x100D => x.min_gain,
        0x100E => x.max_gain,
        0x1024..=0x1026 => m.crash("alGetSourcef with a playback offset (AL_SEC_OFFSET/AL_SAMPLE_OFFSET/AL_BYTE_OFFSET) is not implemented"),
        p => match x.params.get(&p) {
            Some(bits) => f32::from_bits(*bits as u32),
            None => {
                set_error(m, AL_INVALID_ENUM);
                return;
            }
        },
    };
    m.mem_mut().write_u32(out, v.to_bits());
}

fn al_source_rewind(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    if let Some(v) = m.fw.openal.sources.get(&s).and_then(|x| x.stream) {
        mixer(m).with_stream(v, |st| {
            st.playing = false;
            st.chunks.clear();
            st.pos = 0.0;
        });
        mixer(m).drop_consumed(v);
    }
    let Some(voice) = m.fw.openal.sources.get_mut(&s).map(|x| {
        x.state = AL_INITIAL;
        x.voice.take()
    }) else {
        set_error(m, AL_INVALID_NAME);
        return;
    };
    if let Some(v) = voice {
        mixer(m).remove(v);
    }
}

fn al_get_proc_address2(m: &mut Machine) {
    let (_device, name): (GuestPtr, GuestPtr) = m.args();
    m.cpu.set_reg(0, name);
    al_get_proc_address(m);
}

fn alc_mixer_output_rate(m: &mut Machine) {
    let (rate,): (f64,) = m.args();
    m.fw.openal.mixer_output_rate = rate;
}

fn al_get_proc_address(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = if name == 0 { String::new() } else { m.mem().cstr(name) };
    let r = match n.as_str() {
        "alcMacOSXMixerOutputRate" => crate::dyld::host_fn_trampoline(m, "alcMacOSXMixerOutputRate", alc_mixer_output_rate),
        _ => 0,
    };
    m.ret_u32(r);
}

pub fn voice_finished(m: &mut Machine, voice: u64) {
    for x in m.fw.openal.sources.values_mut() {
        if x.voice == Some(voice) && x.state == AL_PLAYING {
            x.state = AL_STOPPED;
        }
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_alcOpenDevice", alc_open_device),
    ("_alcGetCurrentContext", alc_get_current_context),
    ("_alcGetContextsDevice", alc_get_contexts_device),
    ("_alGetSourcef", al_get_sourcef),
    ("_alSourceRewind", al_source_rewind),
    ("_alGetProcAddress", al_get_proc_address),
    ("_alcGetProcAddress", al_get_proc_address2),
    ("_alcCloseDevice", alc_close_device),
    ("_alcCreateContext", alc_create_context),
    ("_alcDestroyContext", alc_destroy_context),
    ("_alcMakeContextCurrent", alc_make_context_current),
    ("_alcProcessContext", alc_process_context),
    ("_alcSuspendContext", alc_suspend_context),
    ("_alGetError", al_get_error),
    ("_alGenBuffers", al_gen_buffers),
    ("_alGenSources", al_gen_sources),
    ("_alDeleteBuffers", al_delete_buffers),
    ("_alDeleteSources", al_delete_sources),
    ("_alBufferData", al_buffer_data),
    ("_alSourcei", al_sourcei),
    ("_alSourcef", al_sourcef),
    ("_alSourcePlay", al_source_play),
    ("_alSourceQueueBuffers", al_source_queue_buffers),
    ("_alSourceUnqueueBuffers", al_source_unqueue_buffers),
    ("_alSourceStop", al_source_stop),
    ("_alSourcePause", al_source_pause),
    ("_alGetSourcei", al_get_sourcei),
    ("_alListenerf", al_listenerf),
    ("_alListener3f", al_listener3f),
    ("_alListenerfv", al_listenerfv),
    ("_alGetListenerfv", al_get_listenerfv),
    ("_alGetListenerf", al_get_listenerf),
    ("_alGetSourcefv", al_get_sourcefv),
    ("_alSource3f", al_source3f),
    ("_alSourcefv", al_sourcefv),
    ("_alIsBuffer", al_is_buffer),
    ("_alIsSource", al_is_source),
    ("_alDistanceModel", al_distance_model),
];

pub const DATA: &[(&str, DataFn)] = &[];
pub const CLASS_GROUPS: &[&[ClassTemplate]] = &[];
