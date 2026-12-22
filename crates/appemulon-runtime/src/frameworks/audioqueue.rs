use super::audio::mixer;
use super::audiofile::{decode_ima4, pcm_to_stereo, Asbd, AAC, IMA4, LPCM, MP3};
use super::mixer::Chunk;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CodecParameters, Decoder, DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_MP3};
use std::collections::VecDeque;
use symphonia::core::formats::Packet;

const ERR_INVALID_QUEUE: i32 = -50;
const ERR_INVALID_BUFFER: i32 = -66687;
const ERR_INVALID_DEVICE: i32 = -66683;
const ERR_CANNOT_START: i32 = -66681;
const PROP_IS_RUNNING: u32 = u32::from_be_bytes(*b"aqrn");
const PARAM_VOLUME: u32 = 1;
const PARAM_PAN: u32 = 13;

const BUF_CAPACITY: u32 = 0;
const BUF_DATA: u32 = 4;
const BUF_SIZE: u32 = 8;
const BUF_DESC_CAPACITY: u32 = 16;
const BUF_DESCS: u32 = 20;
const BUF_DESC_COUNT: u32 = 24;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Queue {
    format: Asbd,
    callback: GuestPtr,
    user: GuestPtr,
    voice: u64,
    buffers: Vec<GuestPtr>,
    listeners: Vec<(u32, GuestPtr, GuestPtr)>,
    running: bool,
    stopping: bool,
    #[serde(skip)]
    decoder: Option<Box<dyn Decoder>>,
    cookie: Vec<u8>,
    layout: Vec<u8>,
    volume: f32,
    pan: f32,
    offline: Option<Asbd>,
    pending: VecDeque<(u32, Vec<f32>)>,
    carry: Vec<f32>,
    carry_pos: f64,
    input: bool,
    ready: VecDeque<GuestPtr>,
    stamp: GuestPtr,
    recorded: f64,
    metering: bool,
    levels: Vec<(f32, f32)>,
    codec_policy: u32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    queues: HashMap<GuestPtr, Queue>,
}

fn new_output(m: &mut Machine) {
    let (fmt, callback, user, _runloop, _mode, _flags, out): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let format = Asbd::read(m, fmt);
    if format.format != LPCM && format.format != MP3 && format.format != AAC && format.format != IMA4 {
        m.crash(&format!(
            "AudioQueueNewOutput: data format '{}' is not implemented yet",
            String::from_utf8_lossy(&format.format.to_be_bytes())
        ));
    }
    let voice = mixer(m).add_stream();
    create_queue(m, format, callback, user, voice, false, out);
}

fn new_input(m: &mut Machine) {
    let (fmt, callback, user, _runloop, _mode, _flags, out): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let format = Asbd::read(m, fmt);
    if format.format != LPCM {
        m.crash(&format!(
            "AudioQueueNewInput: recording format '{}' is not implemented yet",
            String::from_utf8_lossy(&format.format.to_be_bytes())
        ));
    }
    if format.flags & 32 != 0 && format.channels > 1 {
        m.crash("AudioQueueNewInput: non-interleaved multichannel recording is not implemented yet");
    }
    if !super::mic::host_has_input() {
        m.ret_i32(ERR_INVALID_DEVICE);
        return;
    }
    create_queue(m, format, callback, user, 0, true, out);
}

fn create_queue(m: &mut Machine, format: Asbd, callback: GuestPtr, user: GuestPtr, voice: u64, input: bool, out: GuestPtr) {
    let stamp = if input { m.alloc_static(64) } else { 0 };
    let h = m.alloc_static(4);
    m.fw.audioqueue.queues.insert(
        h,
        Queue {
            format,
            callback,
            user,
            voice,
            buffers: Vec::new(),
            listeners: Vec::new(),
            running: false,
            stopping: false,
            decoder: None,
            cookie: Vec::new(),
            layout: Vec::new(),
            volume: 1.0,
            pan: 0.0,
            offline: None,
            pending: VecDeque::new(),
            carry: Vec::new(),
            carry_pos: 0.0,
            input,
            ready: VecDeque::new(),
            stamp,
            recorded: 0.0,
            metering: false,
            levels: Vec::new(),
            codec_policy: 0,
        },
    );
    m.mem_mut().write_u32(out, h);
    m.ret_i32(0);
}

fn alloc_buffer_with(m: &mut Machine, q: GuestPtr, capacity: u32, descs: u32, out: GuestPtr) {
    if !m.fw.audioqueue.queues.contains_key(&q) {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    }
    let b = m.heap.alloc(28);
    let data = m.heap.alloc(capacity.max(1));
    let d = if descs > 0 { m.heap.alloc(descs * 16) } else { 0 };
    let mem = m.mem_mut();
    mem.fill(b, 0, 28);
    mem.write_u32(b + BUF_CAPACITY, capacity);
    mem.write_u32(b + BUF_DATA, data);
    mem.write_u32(b + BUF_DESC_CAPACITY, descs);
    mem.write_u32(b + BUF_DESCS, d);
    mem.write_u32(out, b);
    if let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) {
        queue.buffers.push(b);
    }
    m.ret_i32(0);
}

fn allocate_buffer(m: &mut Machine) {
    let (q, capacity, out): (GuestPtr, u32, GuestPtr) = m.args();
    alloc_buffer_with(m, q, capacity, 0, out);
}

fn allocate_buffer_with_descs(m: &mut Machine) {
    let (q, capacity, descs, out): (GuestPtr, u32, u32, GuestPtr) = m.args();
    alloc_buffer_with(m, q, capacity, descs, out);
}

fn free_buffer_memory(m: &mut Machine, b: GuestPtr) {
    let data = m.mem().read_u32(b + BUF_DATA);
    let descs = m.mem().read_u32(b + BUF_DESCS);
    m.heap.free(data);
    if descs != 0 {
        m.heap.free(descs);
    }
    m.heap.free(b);
}

fn free_buffer(m: &mut Machine) {
    let (q, b): (GuestPtr, GuestPtr) = m.args();
    let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    let Some(i) = queue.buffers.iter().position(|x| *x == b) else {
        m.ret_i32(ERR_INVALID_BUFFER);
        return;
    };
    queue.buffers.remove(i);
    free_buffer_memory(m, b);
    m.ret_i32(0);
}

fn decode_mp3(q: &mut Queue, packets: &[&[u8]]) -> Result<Vec<f32>, String> {
    if q.decoder.is_none() {
        let mut params = CodecParameters::new();
        if q.format.format == AAC {
            let config = super::movie::cookie_config(&q.cookie)
                .or_else(|| super::audiofile::aac_config(q.format.flags, q.format.rate as u32, q.format.channels))
                .ok_or("AAC audio queue has no magic cookie (kAudioQueueProperty_MagicCookie) and its format does not describe the codec configuration")?;
            params.for_codec(CODEC_TYPE_AAC).with_sample_rate(q.format.rate as u32).with_extra_data(config.into_boxed_slice());
        } else {
            params.for_codec(CODEC_TYPE_MP3).with_sample_rate(q.format.rate as u32);
        }
        let d = symphonia::default::get_codecs().make(&params, &DecoderOptions::default()).map_err(|e| format!("audio queue decoder: {e}"))?;
        q.decoder = Some(d);
    }
    let Some(dec) = q.decoder.as_mut() else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for p in packets {
        let packet = Packet::new_from_slice(0, 0, 0, p);
        let decoded = match dec.decode(&packet) {
            Ok(d) => d,
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("MP3 decode: {e}")),
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        for f in buf.samples().chunks(ch) {
            out.push(f[0]);
            out.push(if ch > 1 { f[1] } else { f[0] });
        }
    }
    Ok(out)
}

fn enqueue(m: &mut Machine) {
    let (q, b, ndesc, descs): (GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    enqueue_impl(m, q, b, ndesc, descs, 0, 0);
}

fn enqueue_with_parameters(m: &mut Machine) {
    let (q, b, ndesc, descs, trim_start, trim_end, nparams, _params, start, actual): (GuestPtr, GuestPtr, u32, GuestPtr, u32, u32, u32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if nparams > 0 {
        m.crash("AudioQueueEnqueueBufferWithParameters: per-buffer parameter values are not implemented yet");
    }
    if start != 0 && m.mem().read_u32(start + 56) != 0 {
        m.crash("AudioQueueEnqueueBufferWithParameters: a scheduled start time is not implemented yet");
    }
    let ahead = if actual == 0 {
        None
    } else {
        let Some((voice, rate, offline)) = m.fw.audioqueue.queues.get(&q).map(|x| (x.voice, x.format.rate, x.offline.is_some())) else {
            m.ret_i32(ERR_INVALID_QUEUE);
            return;
        };
        if offline {
            m.crash("AudioQueueEnqueueBufferWithParameters: reporting the actual start time of an offline queue is not implemented yet");
        }
        let (played, queued) = mixer(m)
            .with_stream(voice, |s| (s.played, (s.chunks.iter().map(|c| c.frames.len() / 2).sum::<usize>() as f64 - s.pos).max(0.0)))
            .unwrap_or((0.0, 0.0));
        Some((played * rate + queued, queued / rate.max(1.0)))
    };
    enqueue_impl(m, q, b, ndesc, descs, trim_start, trim_end);
    if let Some((sample, delay)) = ahead {
        if m.cpu.reg(0) == 0 {
            let host = ((m.now_seconds() + delay) * 1e9) as u64;
            m.mem_mut().fill(actual, 0, 64);
            m.mem_mut().write_u64(actual, sample.to_bits());
            m.mem_mut().write_u64(actual + 8, host);
            m.mem_mut().write_u64(actual + 16, 1f64.to_bits());
            m.mem_mut().write_u32(actual + 56, 1 | 2 | 4);
        }
    }
}

fn enqueue_impl(m: &mut Machine, q: GuestPtr, b: GuestPtr, ndesc: u32, descs: GuestPtr, trim_start: u32, trim_end: u32) {
    if !m.fw.audioqueue.queues.get(&q).is_some_and(|x| x.buffers.contains(&b)) {
        m.ret_i32(if m.fw.audioqueue.queues.contains_key(&q) { ERR_INVALID_BUFFER } else { ERR_INVALID_QUEUE });
        return;
    }
    if let Some(queue) = m.fw.audioqueue.queues.get_mut(&q).filter(|x| x.input) {
        queue.ready.push_back(b);
        m.ret_i32(0);
        return;
    }
    let data = m.mem().read_u32(b + BUF_DATA);
    let size = m.mem().read_u32(b + BUF_SIZE);
    let bytes = m.mem().bytes(data, size).to_vec();
    let (ndesc, descs) = if descs != 0 && ndesc > 0 {
        (ndesc, descs)
    } else {
        (m.mem().read_u32(b + BUF_DESC_COUNT), m.mem().read_u32(b + BUF_DESCS))
    };
    let ranges: Vec<(usize, usize)> = (0..ndesc)
        .map(|i| {
            let d = descs + i * 16;
            (m.mem().read_u64(d) as usize, m.mem().read_u32(d + 12) as usize)
        })
        .collect();
    let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) else { return };
    let rate = queue.format.rate as u32;
    let frames = if queue.format.format == LPCM {
        Ok(pcm_to_stereo(&queue.format, &bytes))
    } else if queue.format.format == IMA4 {
        let channels = queue.format.channels.max(1);
        let pcm = decode_ima4(&bytes, channels as usize);
        Ok(pcm_to_stereo(&Asbd::lpcm(rate, channels, 16, false, false), &pcm))
    } else {
        let packets: Vec<&[u8]> = if ranges.is_empty() {
            vec![&bytes[..]]
        } else {
            ranges.iter().filter_map(|(o, l)| bytes.get(*o..*o + *l)).collect()
        };
        decode_mp3(queue, &packets)
    };
    let mut frames = match frames {
        Ok(f) => f,
        Err(e) => m.crash(&format!("AudioQueueEnqueueBuffer: {e}")),
    };
    if trim_start > 0 || trim_end > 0 {
        let total = frames.len() / 2;
        let a = (trim_start as usize).min(total);
        let e = total.saturating_sub(trim_end as usize).max(a);
        frames = frames[a * 2..e * 2].to_vec();
    }
    if queue.offline.is_some() {
        queue.pending.push_back((b, frames));
        m.ret_i32(0);
        return;
    }
    let voice = queue.voice;
    mixer(m).with_stream(voice, |s| s.chunks.push_back(Chunk { tag: b, frames, rate }));
    m.ret_i32(0);
}

fn set_offline_format(m: &mut Machine) {
    let (q, fmt, _layout): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let f = if fmt == 0 { None } else { Some(Asbd::read(m, fmt)) };
    if let Some(f) = f {
        if f.format != LPCM {
            m.crash(&format!("AudioQueueSetOfflineRenderFormat: output format '{}' is not implemented yet", String::from_utf8_lossy(&f.format.to_be_bytes())));
        }
        if f.flags & 32 != 0 && f.channels > 1 {
            m.crash("AudioQueueSetOfflineRenderFormat: non-interleaved multichannel output is not implemented yet");
        }
    }
    let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    queue.offline = f;
    queue.pending.clear();
    queue.carry.clear();
    queue.carry_pos = 0.0;
    m.ret_i32(0);
}

fn encode_sample(out: &mut Vec<u8>, v: f32, f: &Asbd) {
    let v = v.clamp(-1.0, 1.0);
    let float = f.flags & 1 != 0;
    let big = f.flags & 2 != 0;
    let frac = (f.flags >> 7) & 0x3f;
    let bytes: Vec<u8> = match (f.bits, float) {
        (32, true) => v.to_le_bytes().to_vec(),
        (64, true) => (v as f64).to_le_bytes().to_vec(),
        (16, _) => ((v * 32767.0).round() as i16).to_le_bytes().to_vec(),
        (8, _) if f.flags & 4 == 0 => vec![((v * 127.0).round() as i32 + 128) as u8],
        (8, _) => vec![(v * 127.0).round() as i8 as u8],
        (24, _) => ((v * 8_388_607.0).round() as i32).to_le_bytes()[..3].to_vec(),
        (32, _) if frac > 0 => ((v as f64 * (1u64 << frac) as f64).round().clamp(i32::MIN as f64, i32::MAX as f64) as i32).to_le_bytes().to_vec(),
        (32, _) => ((v as f64 * 2_147_483_647.0).round() as i32).to_le_bytes().to_vec(),
        (bits, _) => panic!("AudioQueueOfflineRender: {bits}-bit samples are not implemented yet"),
    };
    if big {
        out.extend(bytes.iter().rev());
    } else {
        out.extend(bytes);
    }
}

fn offline_render(m: &mut Machine) {
    let (q, _ts, buffer, frames): (GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    let Some((out_fmt, src_rate, cb, user)) = m.fw.audioqueue.queues.get(&q).map(|x| (x.offline, x.format.rate, x.callback, x.user)) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    let Some(out_fmt) = out_fmt else {
        m.crash("AudioQueueOfflineRender called before AudioQueueSetOfflineRenderFormat");
    };
    if out_fmt.bits != 8 && out_fmt.bits != 16 && out_fmt.bits != 24 && out_fmt.bits != 32 && out_fmt.bits != 64 {
        m.crash(&format!("AudioQueueOfflineRender: {}-bit samples are not implemented yet", out_fmt.bits));
    }
    let capacity = m.mem().read_u32(buffer + BUF_CAPACITY);
    let bpf = out_fmt.bytes_per_frame.max(1);
    let frames = frames.min(capacity / bpf);
    let step = src_rate.max(1.0) / out_fmt.rate.max(1.0);
    let mut rendered: Vec<f32> = Vec::with_capacity(frames as usize * 2);
    while (rendered.len() / 2) < frames as usize {
        let (have, pos) = match m.fw.audioqueue.queues.get(&q) {
            Some(x) => (x.carry.len() / 2, x.carry_pos),
            None => break,
        };
        let i = pos as usize;
        if i + 1 >= have {
            let next = m.fw.audioqueue.queues.get_mut(&q).and_then(|x| x.pending.pop_front());
            match next {
                Some((tag, data)) => {
                    if let Some(x) = m.fw.audioqueue.queues.get_mut(&q) {
                        x.carry.extend_from_slice(&data);
                    }
                    if cb != 0 {
                        m.call_guest(cb, &[user, q, tag]);
                    }
                    continue;
                }
                None => {
                    if i < have {
                        if let Some(x) = m.fw.audioqueue.queues.get_mut(&q) {
                            rendered.push(x.carry[i * 2]);
                            rendered.push(x.carry[i * 2 + 1]);
                            x.carry_pos += step;
                        }
                        continue;
                    }
                    break;
                }
            }
        }
        let Some(x) = m.fw.audioqueue.queues.get_mut(&q) else { break };
        let t = (pos - pos.floor()) as f32;
        for c in 0..2 {
            let a = x.carry[i * 2 + c];
            let b = x.carry[(i + 1) * 2 + c];
            rendered.push(a + (b - a) * t);
        }
        x.carry_pos += step;
    }
    if let Some(x) = m.fw.audioqueue.queues.get_mut(&q) {
        let k = (x.carry_pos as usize).min(x.carry.len() / 2);
        x.carry.drain(..k * 2);
        x.carry_pos -= k as f64;
    }
    let mut bytes = Vec::with_capacity(rendered.len() / 2 * bpf as usize);
    for fr in rendered.as_chunks::<2>().0.iter() {
        if out_fmt.channels == 1 {
            encode_sample(&mut bytes, (fr[0] + fr[1]) * 0.5, &out_fmt);
        } else {
            encode_sample(&mut bytes, fr[0], &out_fmt);
            encode_sample(&mut bytes, fr[1], &out_fmt);
            for _ in 2..out_fmt.channels {
                encode_sample(&mut bytes, 0.0, &out_fmt);
            }
        }
    }
    let data = m.mem().read_u32(buffer + BUF_DATA);
    m.mem_mut().write_bytes(data, &bytes);
    m.mem_mut().write_u32(buffer + BUF_SIZE, bytes.len() as u32);
    let drained = m.fw.audioqueue.queues.get(&q).is_some_and(|x| x.stopping && x.pending.is_empty() && x.carry.len() / 2 <= x.carry_pos as usize + 1);
    if drained {
        set_running(m, q, false);
    }
    m.ret_i32(0);
}

fn notify(m: &mut Machine, q: GuestPtr, prop: u32) {
    let Some(list) = m.fw.audioqueue.queues.get(&q).map(|x| x.listeners.clone()) else { return };
    for (id, proc_, user) in list {
        if id == prop {
            m.call_guest(proc_, &[user, q, prop]);
        }
    }
}

fn set_running(m: &mut Machine, q: GuestPtr, running: bool) {
    let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) else { return };
    let changed = queue.running != running;
    queue.running = running;
    queue.stopping = false;
    let voice = queue.voice;
    mixer(m).with_stream(voice, |s| s.playing = running);
    if changed {
        notify(m, q, PROP_IS_RUNNING);
    }
}

fn start(m: &mut Machine) {
    let (q, _time): (GuestPtr, GuestPtr) = m.args();
    let Some(input) = m.fw.audioqueue.queues.get(&q).map(|x| x.input) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    if input {
        if let Err(e) = super::mic::start(m) {
            eprintln!("appemulon: AudioQueueStart: {e}");
            m.ret_i32(ERR_CANNOT_START);
            return;
        }
    }
    set_running(m, q, true);
    m.ret_i32(0);
}

fn pause(m: &mut Machine) {
    let (q,): (GuestPtr,) = m.args();
    let Some((voice, input)) = m.fw.audioqueue.queues.get(&q).map(|x| (x.voice, x.input)) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    if input {
        if let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) {
            queue.running = false;
        }
    } else {
        mixer(m).with_stream(voice, |s| s.playing = false);
    }
    m.ret_i32(0);
}

fn flush_chunks(m: &mut Machine, q: GuestPtr) {
    let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) else { return };
    queue.decoder = None;
    let voice = queue.voice;
    mixer(m).with_stream(voice, |s| {
        s.chunks.clear();
        s.pos = 0.0;
    });
}

fn stop(m: &mut Machine) {
    let (q, immediate): (GuestPtr, bool) = m.args();
    let Some(running) = m.fw.audioqueue.queues.get(&q).map(|x| x.running) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    if m.fw.audioqueue.queues.get(&q).is_some_and(|x| x.input) {
        if !immediate {
            pump_input(m, q);
        }
        if let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) {
            queue.ready.clear();
        }
        set_running(m, q, false);
        m.ret_i32(0);
        return;
    }
    if immediate || !running {
        flush_chunks(m, q);
        if let Some(v) = m.fw.audioqueue.queues.get(&q).map(|x| x.voice) {
            mixer(m).with_stream(v, |s| s.played = 0.0);
        }
        if let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) {
            queue.pending.clear();
            queue.carry.clear();
            queue.carry_pos = 0.0;
        }
        set_running(m, q, false);
    } else if let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) {
        queue.stopping = true;
    }
    m.ret_i32(0);
}

fn reset(m: &mut Machine) {
    let (q,): (GuestPtr,) = m.args();
    if !m.fw.audioqueue.queues.contains_key(&q) {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    }
    flush_chunks(m, q);
    m.ret_i32(0);
}

fn flush(m: &mut Machine) {
    let (q,): (GuestPtr,) = m.args();
    m.ret_i32(if m.fw.audioqueue.queues.contains_key(&q) { 0 } else { ERR_INVALID_QUEUE });
}

fn prime(m: &mut Machine) {
    let (q, _frames, prepared): (GuestPtr, u32, GuestPtr) = m.args();
    let Some(voice) = m.fw.audioqueue.queues.get(&q).map(|x| x.voice) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    let n = mixer(m).with_stream(voice, |s| s.chunks.iter().map(|c| c.frames.len() / 2).sum::<usize>()).unwrap_or(0);
    if prepared != 0 {
        m.mem_mut().write_u32(prepared, n as u32);
    }
    m.ret_i32(0);
}

fn create_timeline(m: &mut Machine) {
    let (q, out): (GuestPtr, GuestPtr) = m.args();
    if !m.fw.audioqueue.queues.contains_key(&q) {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    }
    let t = m.alloc_static(8);
    m.mem_mut().write_u32(t, q);
    m.mem_mut().write_u32(t + 4, 0);
    if out != 0 {
        m.mem_mut().write_u32(out, t);
    }
    m.ret_i32(0);
}

fn dispose_timeline(m: &mut Machine) {
    let (q, _t): (GuestPtr, GuestPtr) = m.args();
    m.ret_i32(if m.fw.audioqueue.queues.contains_key(&q) { 0 } else { ERR_INVALID_QUEUE });
}

fn current_time(m: &mut Machine) {
    let (q, timeline, ts, disc): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some((voice, rate)) = m.fw.audioqueue.queues.get(&q).map(|x| (x.voice, x.format.rate)) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    let played = mixer(m).with_stream(voice, |s| s.played).unwrap_or(0.0);
    if ts != 0 {
        m.mem_mut().fill(ts, 0, 64);
        m.mem_mut().write_u64(ts, (played * rate).to_bits());
        m.mem_mut().write_u64(ts + 16, 1f64.to_bits());
        m.mem_mut().write_u32(ts + 56, 1 | 4);
    }
    if disc != 0 {
        let d = if timeline != 0 { m.mem().read_u32(timeline + 4) } else { 0 };
        m.mem_mut().write_u8(disc, d as u8);
        if timeline != 0 {
            m.mem_mut().write_u32(timeline + 4, 0);
        }
    }
    m.ret_i32(0);
}

fn device_current_time(m: &mut Machine) {
    let (q, ts): (GuestPtr, GuestPtr) = m.args();
    if !m.fw.audioqueue.queues.contains_key(&q) {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    }
    let now = m.now_seconds();
    m.mem_mut().fill(ts, 0, 64);
    m.mem_mut().write_u64(ts, (now * 44100.0).floor().to_bits());
    m.mem_mut().write_u64(ts + 8, (now * 1e9) as u64);
    m.mem_mut().write_u64(ts + 16, 1f64.to_bits());
    m.mem_mut().write_u32(ts + 56, 1 | 2 | 4);
    m.ret_i32(0);
}

fn dispose(m: &mut Machine) {
    let (q, _immediate): (GuestPtr, bool) = m.args();
    let Some(queue) = m.fw.audioqueue.queues.remove(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    mixer(m).remove_stream(queue.voice);
    for b in queue.buffers {
        free_buffer_memory(m, b);
    }
    m.ret_i32(0);
}

fn add_listener(m: &mut Machine) {
    let (q, id, proc_, user): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    if id != PROP_IS_RUNNING {
        m.crash(&format!(
            "AudioQueueAddPropertyListener: property '{}' is not implemented yet",
            String::from_utf8_lossy(&id.to_be_bytes())
        ));
    }
    let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    queue.listeners.push((id, proc_, user));
    m.ret_i32(0);
}

fn remove_listener(m: &mut Machine) {
    let (q, id, proc_, user): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    queue.listeners.retain(|l| *l != (id, proc_, user));
    m.ret_i32(0);
}

fn get_property(m: &mut Machine) {
    let (q, id, data, io_size): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let device_rate = mixer(m).out_rate() as f64;
    let Some(queue) = m.fw.audioqueue.queues.get(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    let bytes: Vec<u8> = match &id.to_be_bytes() {
        b"aqrn" => (queue.running as u32).to_le_bytes().to_vec(),
        b"aqmc" => queue.cookie.clone(),
        b"aqcl" => queue.layout.clone(),
        b"aqsr" => device_rate.to_le_bytes().to_vec(),
        b"aqme" => (queue.metering as u32).to_le_bytes().to_vec(),
        b"aqcp" => queue.codec_policy.to_le_bytes().to_vec(),
        b"aqmv" => meter_bytes(queue, false),
        b"aqmd" => meter_bytes(queue, true),
        b"aqdc" => 2u32.to_le_bytes().to_vec(),
        b"aqft" => {
            let f = queue.format;
            f.write(m, data);
            m.mem_mut().write_u32(io_size, 40);
            m.ret_i32(0);
            return;
        }
        k => m.crash(&format!("AudioQueueGetProperty: property '{}' is not implemented yet", String::from_utf8_lossy(k))),
    };
    let avail = m.mem().read_u32(io_size) as usize;
    let n = bytes.len().min(avail);
    m.mem_mut().write_bytes(data, &bytes[..n]);
    m.mem_mut().write_u32(io_size, bytes.len() as u32);
    m.ret_i32(0);
}

fn decibels(v: f32) -> f32 {
    if v <= 0.0 {
        -160.0
    } else {
        (20.0 * v.log10()).max(-160.0)
    }
}

fn meter_bytes(queue: &Queue, db: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for c in 0..queue.format.channels.max(1) as usize {
        let (avg, peak) = queue.levels.get(c).copied().unwrap_or((0.0, 0.0));
        let (avg, peak) = if db { (decibels(avg), decibels(peak)) } else { (avg, peak) };
        out.extend(avg.to_le_bytes());
        out.extend(peak.to_le_bytes());
    }
    out
}

fn get_property_size(m: &mut Machine) {
    let (q, id, out): (GuestPtr, u32, GuestPtr) = m.args();
    let Some(queue) = m.fw.audioqueue.queues.get(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    let n = match &id.to_be_bytes() {
        b"aqrn" => 4,
        b"aqmc" => queue.cookie.len() as u32,
        b"aqcl" => queue.layout.len() as u32,
        b"aqsr" => 8,
        b"aqme" => 4,
        b"aqcp" => 4,
        b"aqmv" | b"aqmd" => queue.format.channels.max(1) * 8,
        b"aqdc" => 4,
        b"aqft" => 40,
        k => m.crash(&format!("AudioQueueGetPropertySize: property '{}' is not implemented yet", String::from_utf8_lossy(k))),
    };
    m.mem_mut().write_u32(out, n);
    m.ret_i32(0);
}

fn set_property(m: &mut Machine) {
    let (q, id, data, size): (GuestPtr, u32, GuestPtr, u32) = m.args();
    let bytes = m.mem().bytes(data, size).to_vec();
    let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    match &id.to_be_bytes() {
        b"aqmc" => {
            queue.cookie = bytes;
            queue.decoder = None;
        }
        b"aqcl" => queue.layout = bytes,
        b"aqme" => queue.metering = bytes.first().is_some_and(|v| *v != 0),
        b"aqcp" => queue.codec_policy = bytes.get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).unwrap_or(0),
        k => m.crash(&format!("AudioQueueSetProperty: property '{}' is not implemented yet", String::from_utf8_lossy(k))),
    }
    m.ret_i32(0);
}

fn apply_levels(m: &mut Machine, q: GuestPtr) {
    let Some((voice, vol, pan)) = m.fw.audioqueue.queues.get(&q).map(|x| (x.voice, x.volume, x.pan)) else { return };
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    let (l, r) = if pan == 0.0 { (1.0, 1.0) } else { (angle.cos() * std::f32::consts::SQRT_2, angle.sin() * std::f32::consts::SQRT_2) };
    mixer(m).with_stream(voice, |s| {
        s.gain = vol;
        s.pan = (l, r);
    });
}

fn set_parameter(m: &mut Machine) {
    let (q, id, v): (GuestPtr, u32, f32) = m.args();
    let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    match id {
        PARAM_VOLUME => queue.volume = v.clamp(0.0, 1.0),
        PARAM_PAN => queue.pan = v.clamp(-1.0, 1.0),
        _ => m.crash(&format!("AudioQueueSetParameter: parameter {id} is not implemented yet")),
    }
    apply_levels(m, q);
    m.ret_i32(0);
}

fn get_parameter(m: &mut Machine) {
    let (q, id, out): (GuestPtr, u32, GuestPtr) = m.args();
    let Some(queue) = m.fw.audioqueue.queues.get(&q) else {
        m.ret_i32(ERR_INVALID_QUEUE);
        return;
    };
    let v = match id {
        PARAM_VOLUME => queue.volume,
        PARAM_PAN => queue.pan,
        _ => m.crash(&format!("AudioQueueGetParameter: parameter {id} is not implemented yet")),
    };
    m.mem_mut().write_f32(out, v);
    m.ret_i32(0);
}

fn pump_input(m: &mut Machine, q: GuestPtr) {
    loop {
        let Some((b, format, cb, user, stamp, recorded)) = m
            .fw
            .audioqueue
            .queues
            .get(&q)
            .filter(|x| x.running)
            .and_then(|x| x.ready.front().map(|b| (*b, x.format, x.callback, x.user, x.stamp, x.recorded)))
        else {
            return;
        };
        let capacity = m.mem().read_u32(b + BUF_CAPACITY);
        let frames = (capacity / format.bytes_per_frame.max(1)) as usize;
        if frames == 0 || super::mic::available(m, format.rate) < frames {
            return;
        }
        let samples = super::mic::read(m, frames, format.rate);
        let channels = format.channels.max(1);
        let mut bytes = Vec::with_capacity(frames * format.bytes_per_frame as usize);
        for s in &samples {
            for _ in 0..channels {
                encode_sample(&mut bytes, *s, &format);
            }
        }
        let peak = samples.iter().fold(0f32, |a, s| a.max(s.abs()));
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / frames as f32).sqrt();
        let data = m.mem().read_u32(b + BUF_DATA);
        m.mem_mut().write_bytes(data, &bytes);
        m.mem_mut().write_u32(b + BUF_SIZE, bytes.len() as u32);
        m.mem_mut().write_u32(b + BUF_DESC_COUNT, 0);
        let host = (m.now_seconds() * 1e9) as u64;
        m.mem_mut().fill(stamp, 0, 64);
        m.mem_mut().write_u64(stamp, recorded.to_bits());
        m.mem_mut().write_u64(stamp + 8, host);
        m.mem_mut().write_u64(stamp + 16, 1f64.to_bits());
        m.mem_mut().write_u32(stamp + 56, 1 | 2 | 4);
        if let Some(queue) = m.fw.audioqueue.queues.get_mut(&q) {
            queue.ready.pop_front();
            queue.recorded += frames as f64;
            queue.levels = vec![(rms, peak); channels as usize];
        }
        if cb != 0 {
            m.call_guest(cb, &[user, q, b, stamp, frames as u32, 0]);
        }
    }
}

pub fn pump(m: &mut Machine) {
    if m.fw.audioqueue.queues.is_empty() {
        return;
    }
    let inputs: Vec<GuestPtr> = m.fw.audioqueue.queues.iter().filter(|(_, x)| x.input && x.running).map(|(q, _)| *q).collect();
    for q in inputs {
        pump_input(m, q);
    }
    let voices: Vec<u64> = m.fw.audioqueue.queues.values().map(|x| x.voice).collect();
    let consumed = mixer(m).take_consumed_for(&voices);
    for (voice, tag) in consumed {
        let Some((q, cb, user)) = m.fw.audioqueue.queues.iter().find(|(_, x)| x.voice == voice).map(|(q, x)| (*q, x.callback, x.user)) else {
            continue;
        };
        if cb != 0 {
            m.call_guest(cb, &[user, q, tag]);
        }
    }
    let stopping: Vec<(GuestPtr, u64)> = m.fw.audioqueue.queues.iter().filter(|(_, x)| x.stopping).map(|(q, x)| (*q, x.voice)).collect();
    for (q, voice) in stopping {
        let empty = mixer(m).with_stream(voice, |s| s.chunks.is_empty()).unwrap_or(true);
        if empty {
            set_running(m, q, false);
        }
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_AudioQueueNewOutput", new_output),
    ("_AudioQueueNewInput", new_input),
    ("_AudioQueueAllocateBuffer", allocate_buffer),
    ("_AudioQueueAllocateBufferWithPacketDescriptions", allocate_buffer_with_descs),
    ("_AudioQueueFreeBuffer", free_buffer),
    ("_AudioQueueEnqueueBuffer", enqueue),
    ("_AudioQueueEnqueueBufferWithParameters", enqueue_with_parameters),
    ("_AudioQueueStart", start),
    ("_AudioQueueCreateTimeline", create_timeline),
    ("_AudioQueueDisposeTimeline", dispose_timeline),
    ("_AudioQueueGetCurrentTime", current_time),
    ("_AudioQueueDeviceGetCurrentTime", device_current_time),
    ("_AudioQueuePause", pause),
    ("_AudioQueueStop", stop),
    ("_AudioQueueReset", reset),
    ("_AudioQueueFlush", flush),
    ("_AudioQueuePrime", prime),
    ("_AudioQueueDispose", dispose),
    ("_AudioQueueAddPropertyListener", add_listener),
    ("_AudioQueueRemovePropertyListener", remove_listener),
    ("_AudioQueueGetProperty", get_property),
    ("_AudioQueueGetPropertySize", get_property_size),
    ("_AudioQueueSetProperty", set_property),
    ("_AudioQueueSetParameter", set_parameter),
    ("_AudioQueueGetParameter", get_parameter),
    ("_AudioQueueSetOfflineRenderFormat", set_offline_format),
    ("_AudioQueueOfflineRender", offline_render),
];
