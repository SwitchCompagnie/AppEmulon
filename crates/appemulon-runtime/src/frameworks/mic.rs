use crate::Machine;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

const RING_SECONDS: usize = 2;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Ring {
    samples: VecDeque<f32>,
    cap: usize,
}

pub struct Mic {
    ring: Arc<Mutex<Ring>>,
    _stream: cpal::Stream,
    rate: f64,
    pos: f64,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    mic: Option<Mic>,
    failure: Option<String>,
}

pub fn power_db(amplitude: f32) -> f32 {
    if amplitude <= 0.0 {
        -160.0
    } else {
        (20.0 * amplitude.log10()).clamp(-160.0, 0.0)
    }
}

pub fn host_has_input() -> bool {
    cpal::default_host().default_input_device().is_some()
}

fn push<T>(ring: &Arc<Mutex<Ring>>, data: &[T], channels: usize)
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let Ok(mut r) = ring.lock() else { return };
    for frame in data.chunks(channels) {
        let sum: f32 = frame.iter().map(|s| <f32 as cpal::FromSample<T>>::from_sample_(*s)).sum();
        r.samples.push_back(sum / frame.len().max(1) as f32);
    }
    let cap = r.cap;
    let extra = r.samples.len().saturating_sub(cap);
    r.samples.drain(..extra);
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, ring: Arc<Mutex<Ring>>) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + Send + 'static,
    f32: cpal::FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    device
        .build_input_stream::<T, _, _>(config, move |data: &[T], _: &cpal::InputCallbackInfo| push(&ring, data, channels), |_err| {}, None)
        .map_err(|e| format!("opening the host microphone failed: {e}"))
}

fn open() -> Result<Mic, String> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or("the host has no microphone")?;
    let supported = device.default_input_config().map_err(|e| format!("reading the host microphone format failed: {e}"))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate as f64;
    let ring = Arc::new(Mutex::new(Ring { samples: VecDeque::new(), cap: config.sample_rate as usize * RING_SECONDS }));
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, config, ring.clone())?,
        cpal::SampleFormat::F64 => build::<f64>(&device, config, ring.clone())?,
        cpal::SampleFormat::I8 => build::<i8>(&device, config, ring.clone())?,
        cpal::SampleFormat::I16 => build::<i16>(&device, config, ring.clone())?,
        cpal::SampleFormat::I32 => build::<i32>(&device, config, ring.clone())?,
        cpal::SampleFormat::U8 => build::<u8>(&device, config, ring.clone())?,
        cpal::SampleFormat::U16 => build::<u16>(&device, config, ring.clone())?,
        cpal::SampleFormat::U32 => build::<u32>(&device, config, ring.clone())?,
        f => return Err(format!("the host microphone uses sample format {f}, which is not implemented yet")),
    };
    stream.play().map_err(|e| format!("starting the host microphone failed: {e}"))?;
    Ok(Mic { ring, _stream: stream, rate, pos: 0.0 })
}

pub fn start(m: &mut Machine) -> Result<(), String> {
    if m.fw.mic.mic.is_some() {
        return Ok(());
    }
    if let Some(e) = &m.fw.mic.failure {
        return Err(e.clone());
    }
    match open() {
        Ok(mic) => {
            m.fw.mic.mic = Some(mic);
            Ok(())
        }
        Err(e) => {
            m.fw.mic.failure = Some(e.clone());
            Err(e)
        }
    }
}

pub fn available(m: &Machine, rate: f64) -> usize {
    let Some(mic) = &m.fw.mic.mic else { return 0 };
    let have = mic.ring.lock().map(|r| r.samples.len()).unwrap_or(0) as f64;
    ((have - mic.pos - 1.0).max(0.0) * rate / mic.rate) as usize
}

pub fn read(m: &mut Machine, frames: usize, rate: f64) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames);
    let Some(mic) = &mut m.fw.mic.mic else {
        out.resize(frames, 0.0);
        return out;
    };
    let step = mic.rate / rate.max(1.0);
    let Ok(mut r) = mic.ring.lock() else {
        out.resize(frames, 0.0);
        return out;
    };
    for _ in 0..frames {
        let i = mic.pos as usize;
        if i + 1 >= r.samples.len() {
            break;
        }
        let t = (mic.pos - i as f64) as f32;
        let a = r.samples[i];
        let b = r.samples[i + 1];
        out.push(a + (b - a) * t);
        mic.pos += step;
    }
    let used = (mic.pos as usize).min(r.samples.len());
    r.samples.drain(..used);
    mic.pos -= used as f64;
    out.resize(frames, 0.0);
    out
}

pub fn read_available(m: &mut Machine, rate: f64) -> Vec<f32> {
    let n = available(m, rate);
    read(m, n, rate)
}

crate::unsaveable!(Mic, "the microphone is recording");
