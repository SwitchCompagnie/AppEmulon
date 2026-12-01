use super::mic;
use crate::foundation::{dictionary, number, string};
use crate::objc::{self, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const LPCM: u32 = u32::from_be_bytes(*b"lpcm");

#[derive(serde::Serialize, serde::Deserialize)]
struct Recorder {
    url: Id,
    settings: Id,
    delegate: Id,
    path: String,
    format: u32,
    rate: f64,
    channels: u32,
    bits: u32,
    float: bool,
    big: bool,
    recording: bool,
    metering: bool,
    samples: Vec<f32>,
    frames: u64,
    window_sum: f64,
    window_peak: f32,
    window_n: usize,
    average: f32,
    peak: f32,
    stop_at: Option<f64>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    active: Vec<Id>,
}

fn rec(m: &Machine, this: Id) -> &Recorder {
    match m.objc.host::<Recorder>(this) {
        Some(r) => r,
        None => m.crash(&format!("{this:#x} is not an initialized AVAudioRecorder")),
    }
}

fn rec_mut(m: &mut Machine, this: Id) -> &mut Recorder {
    if m.objc.host::<Recorder>(this).is_none() {
        m.crash(&format!("{this:#x} is not an initialized AVAudioRecorder"));
    }
    m.objc.host_mut::<Recorder>(this).expect("recorder")
}

fn setting(m: &mut Machine, settings: Id, key: &str) -> Option<f64> {
    if settings == NIL {
        return None;
    }
    let v = dictionary::get_str(m, settings, key);
    if v == NIL {
        return None;
    }
    number::number_of(m, v).map(|n| n.as_f64())
}

fn init_with_url(m: &mut Machine) {
    let (this, _sel, url, settings, _err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let path = if url == NIL {
        String::new()
    } else {
        let p = msg(m, url, "path", &[]);
        string::to_rust(m, p)
    };
    let format = setting(m, settings, "AVFormatIDKey").map(|v| v as u32).unwrap_or(LPCM);
    let rate = setting(m, settings, "AVSampleRateKey").unwrap_or(44100.0).max(1.0);
    let channels = setting(m, settings, "AVNumberOfChannelsKey").map(|v| v as u32).unwrap_or(1).max(1);
    let bits = setting(m, settings, "AVLinearPCMBitDepthKey").map(|v| v as u32).unwrap_or(16);
    let float = setting(m, settings, "AVLinearPCMIsFloatKey").is_some_and(|v| v != 0.0);
    let big = setting(m, settings, "AVLinearPCMIsBigEndianKey").is_some_and(|v| v != 0.0);
    let url = objc::retain(m, url);
    let settings = if settings == NIL { NIL } else { msg(m, settings, "copy", &[]) };
    m.objc.set_host(
        this,
        Recorder {
            url,
            settings,
            delegate: NIL,
            path,
            format,
            rate,
            channels,
            bits,
            float,
            big,
            recording: false,
            metering: false,
            samples: Vec::new(),
            frames: 0,
            window_sum: 0.0,
            window_peak: 0.0,
            window_n: 0,
            average: 0.0,
            peak: 0.0,
            stop_at: None,
        },
    );
    m.ret_u32(this);
}

fn discards(r: &Recorder) -> bool {
    r.path == "/dev/null"
}

fn prepare(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    rec(m, this);
    m.ret_bool(true);
}

fn begin(m: &mut Machine, this: Id, duration: Option<f64>) -> bool {
    let (format, discard, bits, float) = {
        let r = rec(m, this);
        (r.format, discards(r), r.bits, r.float)
    };
    if format != LPCM && !discard {
        m.crash(&format!("AVAudioRecorder: encoding recordings as '{}' is not implemented yet", String::from_utf8_lossy(&format.to_be_bytes())));
    }
    if !discard && !matches!((bits, float), (32 | 64, true) | (8 | 16 | 24 | 32, false)) {
        m.crash(&format!("AVAudioRecorder: {bits}-bit {} samples are not implemented yet", if float { "float" } else { "integer" }));
    }
    if let Err(e) = mic::start(m) {
        eprintln!("appemulon: AVAudioRecorder record: {e}");
        return false;
    }
    let now = m.now_seconds();
    let r = rec_mut(m, this);
    r.recording = true;
    r.stop_at = duration.map(|d| now + d);
    if !m.fw.recorder.active.contains(&this) {
        objc::retain(m, this);
        m.fw.recorder.active.push(this);
    }
    true
}

fn record(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let ok = begin(m, this, None);
    m.ret_bool(ok);
}

fn record_for_duration(m: &mut Machine) {
    let (this, _sel, duration): (Id, Sel, f64) = m.args();
    let ok = begin(m, this, Some(duration));
    m.ret_bool(ok);
}

fn pause(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    rec_mut(m, this).recording = false;
}

fn sample_bytes(out: &mut Vec<u8>, v: f32, bits: u32, float: bool, big: bool) {
    let v = v.clamp(-1.0, 1.0);
    let bytes: Vec<u8> = match (bits, float) {
        (32, true) => v.to_le_bytes().to_vec(),
        (64, true) => (v as f64).to_le_bytes().to_vec(),
        (8, false) => vec![(v * 127.0).round() as i8 as u8],
        (16, false) => ((v * 32767.0).round() as i16).to_le_bytes().to_vec(),
        (24, false) => ((v * 8_388_607.0).round() as i32).to_le_bytes()[..3].to_vec(),
        (32, false) => ((v as f64 * 2_147_483_647.0).round() as i32).to_le_bytes().to_vec(),
        (b, f) => unreachable!("AVAudioRecorder accepted {b}-bit samples (float: {f})"),
    };
    if big {
        out.extend(bytes.iter().rev());
    } else {
        out.extend(bytes);
    }
}

fn encode_file(r: &Recorder) -> Vec<u8> {
    let mut data = Vec::new();
    for s in &r.samples {
        for _ in 0..r.channels {
            sample_bytes(&mut data, *s, r.bits, r.float, r.big);
        }
    }
    let ext = string::path_extension(&r.path).to_lowercase();
    let bpf = r.channels * r.bits / 8;
    let mut out = Vec::new();
    if ext == "wav" && !r.big {
        out.extend(b"RIFF");
        out.extend((36 + data.len() as u32).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend((if r.float { 3u16 } else { 1u16 }).to_le_bytes());
        out.extend((r.channels as u16).to_le_bytes());
        out.extend((r.rate as u32).to_le_bytes());
        out.extend((r.rate as u32 * bpf).to_le_bytes());
        out.extend((bpf as u16).to_le_bytes());
        out.extend((r.bits as u16).to_le_bytes());
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
    } else {
        out.extend(b"caff");
        out.extend(1u16.to_be_bytes());
        out.extend(0u16.to_be_bytes());
        out.extend(b"desc");
        out.extend(32u64.to_be_bytes());
        out.extend(r.rate.to_be_bytes());
        out.extend(b"lpcm");
        let flags = (r.float as u32) | if r.big { 0 } else { 2 };
        out.extend(flags.to_be_bytes());
        out.extend(bpf.to_be_bytes());
        out.extend(1u32.to_be_bytes());
        out.extend(r.channels.to_be_bytes());
        out.extend(r.bits.to_be_bytes());
        out.extend(b"data");
        out.extend((data.len() as u64 + 4).to_be_bytes());
        out.extend(0u32.to_be_bytes());
    }
    out.extend(data);
    out
}

fn finish(m: &mut Machine, this: Id) {
    let (was, discard) = {
        let r = rec(m, this);
        (r.recording || r.frames > 0, discards(r))
    };
    {
        let r = rec_mut(m, this);
        r.recording = false;
        r.stop_at = None;
    }
    if let Some(i) = m.fw.recorder.active.iter().position(|x| *x == this) {
        m.fw.recorder.active.remove(i);
        objc::release(m, this);
    }
    if !was {
        return;
    }
    let ok = if discard {
        true
    } else {
        let bytes = encode_file(rec(m, this));
        let path = rec(m, this).path.clone();
        match m.fs.resolve(&path) {
            Some(hp) if hp.writable => std::fs::write(hp.host, bytes).is_ok(),
            _ => false,
        }
    };
    {
        let r = rec_mut(m, this);
        r.samples.clear();
        r.frames = 0;
    }
    let d = rec(m, this).delegate;
    if d != NIL && objc::responds_to(m, d, "audioRecorderDidFinishRecording:successfully:") {
        objc::retain(m, this);
        msg(m, d, "audioRecorderDidFinishRecording:successfully:", &[this, ok as u32]);
        objc::release(m, this);
    }
}

fn stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    capture(m, this);
    finish(m, this);
}

fn is_recording(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = rec(m, this).recording;
    m.ret_bool(r);
}

fn current_time(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = rec(m, this);
    let t = if r.recording { r.frames as f64 / r.rate } else { 0.0 };
    m.ret_f64(t);
}

fn url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = rec(m, this).url;
    m.ret_u32(r);
}

fn settings(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = rec(m, this).settings;
    m.ret_u32(r);
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = rec(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    rec_mut(m, this).delegate = d;
}

fn is_metering(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = rec(m, this).metering;
    m.ret_bool(r);
}

fn set_metering(m: &mut Machine) {
    let (this, _sel, on): (Id, Sel, bool) = m.args();
    rec_mut(m, this).metering = on;
}

fn update_meters(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    capture(m, this);
    let r = rec_mut(m, this);
    if r.window_n > 0 {
        r.average = (r.window_sum / r.window_n as f64).sqrt() as f32;
        r.peak = r.window_peak;
    }
    r.window_sum = 0.0;
    r.window_peak = 0.0;
    r.window_n = 0;
}

fn decibels(v: f32, metering: bool) -> f32 {
    if !metering || v <= 0.0 {
        -160.0
    } else {
        (20.0 * v.log10()).clamp(-160.0, 0.0)
    }
}

fn average_power(m: &mut Machine) {
    let (this, _sel, _channel): (Id, Sel, u32) = m.args();
    let r = rec(m, this);
    let v = decibels(r.average, r.metering);
    m.ret_f32(v);
}

fn peak_power(m: &mut Machine) {
    let (this, _sel, _channel): (Id, Sel, u32) = m.args();
    let r = rec(m, this);
    let v = decibels(r.peak, r.metering);
    m.ret_f32(v);
}

fn delete_recording(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (recording, discard, path) = {
        let r = rec(m, this);
        (r.recording, discards(r), r.path.clone())
    };
    if recording || discard {
        m.ret_bool(false);
        return;
    }
    let ok = match m.fs.resolve(&path) {
        Some(hp) if hp.writable => std::fs::remove_file(hp.host).is_ok(),
        _ => false,
    };
    m.ret_bool(ok);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((url, settings)) = m.objc.host::<Recorder>(this).map(|r| (r.url, r.settings)) {
        objc::release(m, url);
        objc::release(m, settings);
    }
    free_object(m, this);
}

fn capture(m: &mut Machine, this: Id) {
    let Some((recording, rate, discard)) = m.objc.host::<Recorder>(this).map(|r| (r.recording, r.rate, discards(r))) else { return };
    if !recording {
        return;
    }
    let samples = mic::read_available(m, rate);
    let r = rec_mut(m, this);
    for s in &samples {
        r.window_sum += (*s as f64) * (*s as f64);
        r.window_peak = r.window_peak.max(s.abs());
    }
    r.window_n += samples.len();
    r.frames += samples.len() as u64;
    if !discard {
        r.samples.extend_from_slice(&samples);
    }
}

pub fn pump(m: &mut Machine) {
    if m.fw.recorder.active.is_empty() {
        return;
    }
    let now = m.now_seconds();
    for this in m.fw.recorder.active.clone() {
        capture(m, this);
        if rec(m, this).stop_at.is_some_and(|t| now >= t) {
            finish(m, this);
        }
    }
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "AVAudioRecorder",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("initWithURL:settings:error:", init_with_url),
        ("prepareToRecord", prepare),
        ("record", record),
        ("recordForDuration:", record_for_duration),
        ("pause", pause),
        ("stop", stop),
        ("isRecording", is_recording),
        ("currentTime", current_time),
        ("url", url),
        ("settings", settings),
        ("delegate", delegate),
        ("setDelegate:", set_delegate),
        ("isMeteringEnabled", is_metering),
        ("setMeteringEnabled:", set_metering),
        ("updateMeters", update_meters),
        ("averagePowerForChannel:", average_power),
        ("peakPowerForChannel:", peak_power),
        ("deleteRecording", delete_recording),
        ("dealloc", dealloc),
    ],
}];
