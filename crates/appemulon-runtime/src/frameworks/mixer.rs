use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Sound {
    pub frames: Vec<f32>,
    pub rate: u32,
    pub mono: bool,
}

impl Sound {
    pub fn duration(&self) -> f64 {
        (self.frames.len() / 2) as f64 / self.rate.max(1) as f64
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Voice {
    pub sound: Arc<Sound>,
    pub pos: f64,
    pub gain: f32,
    pub pitch: f32,
    pub loops: i32,
    pub playing: bool,
    pub finished: bool,
    pub pan: (f32, f32),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Chunk {
    pub tag: u32,
    pub frames: Vec<f32>,
    pub rate: u32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct StreamVoice {
    pub chunks: VecDeque<Chunk>,
    pub pos: f64,
    pub gain: f32,
    pub pan: (f32, f32),
    pub playing: bool,
    pub played: f64,
    pub pitch: f32,
    pub looping: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Shared {
    voices: HashMap<u64, Voice>,
    streams: HashMap<u64, StreamVoice>,
    consumed: Vec<(u64, u32)>,
    out_rate: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Mixer {
    shared: Arc<Mutex<Shared>>,
    #[serde(skip)]
    _stream: Option<cpal::Stream>,
    next: u64,
    #[serde(skip)]
    mixed_until: Option<f64>,
}

const VIRTUAL_CHUNK: usize = 4096;

impl Mixer {
    pub fn reopen(&mut self) {
        if crate::clock::is_virtual() {
            self.mixed_until.get_or_insert_with(crate::clock::now);
            return;
        }
        if self._stream.is_none() {
            self._stream = open_stream(self.shared.clone());
        }
    }

    pub fn advance(&mut self, now: f64) {
        let Some(at) = self.mixed_until else {
            return;
        };
        let rate = self.out_rate().max(1) as f64;
        let frames = ((now - at) * rate).floor();
        if frames < 1.0 {
            return;
        }
        let mut left = frames as usize;
        let mut scratch = vec![0f32; VIRTUAL_CHUNK.min(left) * 2];
        while left > 0 {
            let n = left.min(VIRTUAL_CHUNK);
            mix(&self.shared, &mut scratch[..n * 2], 2);
            left -= n;
        }
        self.mixed_until = Some(at + frames / rate);
    }
}

impl Default for Mixer {
    fn default() -> Self {
        let shared = Arc::new(Mutex::new(Shared { out_rate: 44100, ..Default::default() }));
        if crate::clock::is_virtual() {
            return Mixer { shared, _stream: None, next: 1, mixed_until: Some(crate::clock::now()) };
        }
        let stream = open_stream(shared.clone());
        Mixer { shared, _stream: stream, next: 1, mixed_until: None }
    }
}

fn open_stream(shared: Arc<Mutex<Shared>>) -> Option<cpal::Stream> {
    let host = cpal::default_host();
    let device = host.default_output_device()?;
    let supported = device.default_output_config().ok()?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        return None;
    }
    let config: cpal::StreamConfig = supported.into();
    let channels = config.channels as usize;
    let rate = config.sample_rate;
    if let Ok(mut s) = shared.lock() {
        s.out_rate = rate;
    }
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| mix(&shared, data, channels),
            |_err| {},
            None,
        )
        .ok()?;
    stream.play().ok()?;
    Some(stream)
}

fn mix(shared: &Arc<Mutex<Shared>>, out: &mut [f32], channels: usize) {
    out.fill(0.0);
    let Ok(mut s) = shared.lock() else {
        return;
    };
    let out_rate = s.out_rate.max(1) as f64;
    for v in s.voices.values_mut() {
        if !v.playing {
            continue;
        }
        let total = v.sound.frames.len() / 2;
        if total == 0 {
            v.playing = false;
            v.finished = true;
            continue;
        }
        let step = v.sound.rate as f64 / out_rate * v.pitch.max(0.01) as f64;
        for frame in out.chunks_mut(channels) {
            let i = v.pos as usize;
            if i >= total {
                if v.loops != 0 {
                    if v.loops > 0 {
                        v.loops -= 1;
                    }
                    v.pos -= total as f64;
                } else {
                    v.playing = false;
                    v.finished = true;
                    break;
                }
            }
            let i = (v.pos as usize).min(total - 1);
            let j = (i + 1) % total;
            let t = (v.pos - v.pos.floor()) as f32;
            let l = v.sound.frames[i * 2] * (1.0 - t) + v.sound.frames[j * 2] * t;
            let r = v.sound.frames[i * 2 + 1] * (1.0 - t) + v.sound.frames[j * 2 + 1] * t;
            if channels >= 2 {
                frame[0] += l * v.gain * v.pan.0;
                frame[1] += r * v.gain * v.pan.1;
            } else {
                frame[0] += (l + r) * 0.5 * v.gain;
            }
            v.pos += step;
        }
    }
    let mut consumed = Vec::new();
    for (id, st) in s.streams.iter_mut() {
        if !st.playing {
            continue;
        }
        for frame in out.chunks_mut(channels) {
            while let Some(c) = st.chunks.front() {
                let n = c.frames.len() / 2;
                if (st.pos as usize) < n {
                    break;
                }
                st.pos -= n as f64;
                if let Some(c) = st.chunks.pop_front() {
                    if st.looping && n > 0 {
                        st.chunks.push_back(c);
                    } else {
                        consumed.push((*id, c.tag));
                    }
                }
            }
            let Some(c) = st.chunks.front() else {
                st.pos = 0.0;
                break;
            };
            let i = st.pos as usize;
            let (l, r) = (c.frames[i * 2], c.frames[i * 2 + 1]);
            if channels >= 2 {
                frame[0] += l * st.gain * st.pan.0;
                frame[1] += r * st.gain * st.pan.1;
            } else {
                frame[0] += (l + r) * 0.5 * st.gain;
            }
            st.pos += c.rate.max(1) as f64 / out_rate * st.pitch.max(0.0) as f64;
            st.played += 1.0 / out_rate;
        }
    }
    s.consumed.extend(consumed);
    for x in out.iter_mut() {
        *x = x.clamp(-1.0, 1.0);
    }
}

impl Mixer {
    pub fn out_rate(&self) -> u32 {
        self.shared.lock().map(|s| s.out_rate).unwrap_or(44100)
    }

    pub fn add(&mut self, sound: Arc<Sound>) -> u64 {
        let id = self.next;
        self.next += 1;
        if let Ok(mut s) = self.shared.lock() {
            s.voices.insert(id, Voice { sound, pos: 0.0, gain: 1.0, pitch: 1.0, loops: 0, playing: false, finished: false, pan: (1.0, 1.0) });
        }
        id
    }

    pub fn remove(&mut self, id: u64) {
        if let Ok(mut s) = self.shared.lock() {
            s.voices.remove(&id);
        }
    }

    pub fn with<R>(&self, id: u64, f: impl FnOnce(&mut Voice) -> R) -> Option<R> {
        let mut s = self.shared.lock().ok()?;
        s.voices.get_mut(&id).map(f)
    }

    pub fn add_stream(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        if let Ok(mut s) = self.shared.lock() {
            s.streams.insert(id, StreamVoice { gain: 1.0, pan: (1.0, 1.0), pitch: 1.0, ..Default::default() });
        }
        id
    }

    pub fn remove_stream(&mut self, id: u64) {
        if let Ok(mut s) = self.shared.lock() {
            s.streams.remove(&id);
            s.consumed.retain(|(v, _)| *v != id);
        }
    }

    pub fn with_stream<R>(&self, id: u64, f: impl FnOnce(&mut StreamVoice) -> R) -> Option<R> {
        let mut s = self.shared.lock().ok()?;
        s.streams.get_mut(&id).map(f)
    }

    pub fn drop_consumed(&self, id: u64) {
        if let Ok(mut s) = self.shared.lock() {
            s.consumed.retain(|(v, _)| *v != id);
        }
    }

    pub fn take_consumed_for(&self, ids: &[u64]) -> Vec<(u64, u32)> {
        let Ok(mut s) = self.shared.lock() else {
            return Vec::new();
        };
        let (mine, rest): (Vec<(u64, u32)>, Vec<(u64, u32)>) = std::mem::take(&mut s.consumed).into_iter().partition(|(v, _)| ids.contains(v));
        s.consumed = rest;
        mine
    }

    pub fn take_finished(&self) -> Vec<u64> {
        let Ok(mut s) = self.shared.lock() else {
            return Vec::new();
        };
        let mut v = Vec::new();
        for (id, voice) in s.voices.iter_mut() {
            if voice.finished {
                voice.finished = false;
                v.push(*id);
            }
        }
        v
    }
}

pub fn decode(bytes: Vec<u8>, ext: &str) -> Result<Sound, String> {
    if bytes.len() >= 12 && &bytes[0..4] == b"FORM" && (&bytes[8..12] == b"AIFF" || &bytes[8..12] == b"AIFC") {
        let Some(af) = super::audiofile::parse(bytes)? else {
            return Err("unsupported audio file: unreadable AIFF".into());
        };
        let end = (af.data_offset + af.data_len).min(af.bytes.len());
        let frames = super::audiofile::pcm_to_stereo(&af.format, &af.bytes[af.data_offset..end]);
        return Ok(Sound { frames, rate: af.format.rate as u32, mono: af.format.channels == 1 });
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let tracks = super::movie::parse(&bytes)?;
        let track = tracks.iter().find(|t| &t.handler == b"soun" && !t.samples.is_empty()).ok_or("MPEG-4 audio file has no sound track")?;
        return super::movie::decode_audio(track, &bytes);
    }
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    if !ext.is_empty() {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("unsupported audio file: {e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("audio file has no track")?;
    let track_id = track.id;
    let rate = track.codec_params.sample_rate.unwrap_or(44100);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("unsupported audio codec: {e}"))?;
    let mut frames = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count();
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        for f in buf.samples().chunks(ch.max(1)) {
            let l = f[0];
            let r = if ch > 1 { f[1] } else { f[0] };
            frames.push(l);
            frames.push(r);
        }
    }
    Ok(Sound { frames, rate, mono: false })
}

pub fn from_pcm(data: &[u8], channels: u32, bits: u32, rate: u32) -> Sound {
    let mut frames = Vec::new();
    let bytes_per = (bits / 8) as usize;
    let frame_bytes = bytes_per * channels as usize;
    for f in data.chunks_exact(frame_bytes.max(1)) {
        let sample = |k: usize| -> f32 {
            if bits == 8 {
                (f[k] as f32 - 128.0) / 128.0
            } else {
                i16::from_le_bytes([f[k * 2], f[k * 2 + 1]]) as f32 / 32768.0
            }
        };
        let l = sample(0);
        let r = if channels > 1 { sample(1) } else { l };
        frames.push(l);
        frames.push(r);
    }
    Sound { frames, rate, mono: channels == 1 }
}
