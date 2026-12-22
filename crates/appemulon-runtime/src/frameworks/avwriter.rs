use super::aacenc;
use super::audiofile::{Asbd, LPCM};
use super::coremedia::{self, add, string_cell, CmTime};
use super::mp4mux::{self, Kind, Muxer};
use super::DataFn;
use crate::foundation::dictionary::get_str;
use crate::foundation::number::number_of;
use crate::foundation::string::{get_or_constant, to_rust};
use crate::objc::{self, alloc_object, autorelease, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::uikit::geometry::Affine;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const STATUS_UNKNOWN: i32 = 0;
const STATUS_WRITING: i32 = 1;
const STATUS_COMPLETED: i32 = 2;
const STATUS_FAILED: i32 = 3;
const STATUS_CANCELLED: i32 = 4;
const EXPORT_EXPORTING: i32 = 2;
const EXPORT_COMPLETED: i32 = 3;
const EXPORT_FAILED: i32 = 4;
const EXPORT_CANCELLED: i32 = 5;
const VIDEO_TIMESCALE: u32 = 90000;
const MEDIA_VIDEO: &str = "vide";
const MEDIA_AUDIO: &str = "soun";
const AAC: u32 = u32::from_be_bytes(*b"aac ");
const BGRA: u32 = 0x4247_5241;
const ERR_UNKNOWN: i32 = -11800;
const ERR_FILE_EXISTS: i32 = -11823;
const ERR_EXPORT_FAILED: i32 = -11820;
const ERR_ENCODER_NOT_FOUND: i32 = -11834;

struct Live {
    muxer: Muxer,
    encoders: HashMap<Id, openh264::encoder::Encoder>,
    aac: HashMap<Id, AacTrack>,
}

struct AacTrack {
    encoder: aacenc::Encoder,
    resampler: Resampler,
}

struct Resampler {
    step: f64,
    pos: f64,
    last: Vec<f32>,
}

impl Resampler {
    fn new(from: f64, to: u32, channels: usize) -> Resampler {
        Resampler { step: from / to as f64, pos: 1.0, last: vec![0.0; channels] }
    }

    fn run(&mut self, input: &[f32]) -> Vec<f32> {
        let ch = self.last.len();
        if (self.step - 1.0).abs() < 1e-9 {
            return input.to_vec();
        }
        let n = input.len() / ch;
        if n == 0 {
            return Vec::new();
        }
        let frame = |i: usize, c: usize| if i == 0 { self.last[c] } else { input[(i - 1) * ch + c] };
        let mut out = Vec::new();
        while self.pos <= n as f64 {
            let idx = self.pos.floor() as usize;
            let frac = (self.pos - idx as f64) as f32;
            for c in 0..ch {
                let a = frame(idx, c);
                let b = if idx < n { frame(idx + 1, c) } else { a };
                out.push(a + (b - a) * frac);
            }
            self.pos += self.step;
        }
        self.pos -= n as f64;
        self.last = input[(n - 1) * ch..n * ch].to_vec();
        out
    }
}

crate::unsaveable!(Live, "a movie file is being written");

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    live: HashMap<Id, Live>,
    pump_fn: GuestPtr,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Codec {
    H264 { width: u32, height: u32, bitrate: u32, keyframes: u32 },
    Jpeg { width: u32, height: u32, quality: u8 },
    Pcm { channels: u32, rate: u32, bits: u32, big_endian: bool },
    Aac {
        channels: u32,
        rate: u32,
        #[serde(default)]
        bitrate: u32,
    },
    Passthrough {
        audio: bool,
    },
}

#[derive(serde::Serialize, serde::Deserialize)]
struct WriterData {
    url: Id,
    file_type: Id,
    quicktime: bool,
    #[serde(default)]
    audio_only: bool,
    host: String,
    status: i32,
    error: Id,
    inputs: Vec<Id>,
    session: Option<CmTime>,
    end: Option<CmTime>,
    fast_start: bool,
    #[serde(default)]
    movie_time_scale: i32,
    #[serde(default)]
    fragment_interval: Option<CmTime>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct InputData {
    media: Id,
    settings: Id,
    codec: Codec,
    writer: Id,
    track: usize,
    last_pts: Option<i64>,
    finished: bool,
    realtime: bool,
    transform: [f32; 6],
    ready: Option<(GuestPtr, GuestPtr)>,
    #[serde(default)]
    hint: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AdaptorData {
    input: Id,
    attributes: Id,
    pool: Id,
}

fn number(m: &mut Machine, d: Id, key: &str) -> Option<f64> {
    if d == NIL {
        return None;
    }
    let v = get_str(m, d, key);
    number_of(m, v).map(|n| n.as_f64())
}

fn string(m: &mut Machine, d: Id, key: &str) -> Option<String> {
    if d == NIL {
        return None;
    }
    let v = get_str(m, d, key);
    (v != NIL).then(|| to_rust(m, v))
}

fn invalid_argument(m: &mut Machine, reason: &str) -> ! {
    objc::raise_exception(m, "NSInvalidArgumentException", reason)
}

fn parse_codec(m: &mut Machine, media: &str, settings: Id, hint: Id) -> Codec {
    if settings == NIL {
        return match media {
            MEDIA_VIDEO | MEDIA_AUDIO => Codec::Passthrough { audio: media == MEDIA_AUDIO },
            other => invalid_argument(m, &format!("*** -[AVAssetWriterInput initWithMediaType:outputSettings:] Media type {other} is not supported")),
        };
    }
    match media {
        MEDIA_VIDEO => {
            let codec = string(m, settings, "AVVideoCodecKey").unwrap_or_default();
            let hinted = if hint == NIL { None } else { coremedia::video_size(m, hint) };
            let width = number(m, settings, "AVVideoWidthKey").or(hinted.map(|s| s.0 as f64));
            let height = number(m, settings, "AVVideoHeightKey").or(hinted.map(|s| s.1 as f64));
            let (Some(w), Some(h)) = (width, height) else {
                invalid_argument(m, "*** -[AVAssetWriterInput initWithMediaType:outputSettings:] Output settings dictionary must contain AVVideoWidthKey and AVVideoHeightKey");
            };
            let (w, h) = (w as u32, h as u32);
            if w == 0 || h == 0 {
                invalid_argument(m, "*** -[AVAssetWriterInput initWithMediaType:outputSettings:] Video width and height must be positive");
            }
            let props = get_str(m, settings, "AVVideoCompressionPropertiesKey");
            match codec.as_str() {
                "avc1" => {
                    if w % 2 != 0 || h % 2 != 0 {
                        m.crash(&format!("H.264 encoding of odd dimensions {w}x{h} is not implemented yet"));
                    }
                    let bitrate = number(m, props, "AverageBitRate").map(|b| b as u32).unwrap_or(w * h * 4).max(64_000);
                    let keyframes = number(m, props, "MaxKeyFrameInterval").map(|k| k as u32).unwrap_or(30);
                    Codec::H264 { width: w, height: h, bitrate, keyframes }
                }
                "jpeg" => {
                    let q = number(m, props, "Quality").unwrap_or(0.75);
                    Codec::Jpeg { width: w, height: h, quality: (q.clamp(0.0, 1.0) * 100.0).round().max(1.0) as u8 }
                }
                other => invalid_argument(m, &format!("*** -[AVAssetWriterInput initWithMediaType:outputSettings:] Cannot encode video with codec type '{other}'")),
            }
        }
        MEDIA_AUDIO => {
            let hinted = if hint == NIL { None } else { coremedia::audio_format(m, hint) };
            let format = number(m, settings, "AVFormatIDKey").map(|f| f as u32).unwrap_or(0);
            let rate = number(m, settings, "AVSampleRateKey").or(hinted.map(|a| a.rate)).unwrap_or(44100.0) as u32;
            let channels = number(m, settings, "AVNumberOfChannelsKey").or(hinted.map(|a| a.channels as f64)).unwrap_or(1.0) as u32;
            match format {
                LPCM => {
                    let bits = number(m, settings, "AVLinearPCMBitDepthKey").unwrap_or(16.0) as u32;
                    let float = number(m, settings, "AVLinearPCMIsFloatKey").unwrap_or(0.0) != 0.0;
                    let big_endian = number(m, settings, "AVLinearPCMIsBigEndianKey").unwrap_or(0.0) != 0.0;
                    if float || !(bits == 8 || bits == 16) {
                        m.crash(&format!("writing {bits}-bit{} linear PCM audio is not implemented yet (8- and 16-bit integer PCM are)", if float { " float" } else { "" }));
                    }
                    Codec::Pcm { channels, rate, bits, big_endian }
                }
                AAC => {
                    if !aacenc::supported(rate, channels) {
                        invalid_argument(m, &format!("*** -[AVAssetWriterInput initWithMediaType:outputSettings:] Cannot encode AAC audio with {channels} channels at {rate} Hz"));
                    }
                    let per_channel = number(m, settings, "AVEncoderBitRatePerChannelKey").map(|b| b as u32 * channels);
                    let bitrate = number(m, settings, "AVEncoderBitRateKey").map(|b| b as u32).or(per_channel).unwrap_or(64000 * channels).clamp(8000 * channels, 320_000);
                    Codec::Aac { channels, rate, bitrate }
                }
                f => invalid_argument(m, &format!("*** -[AVAssetWriterInput initWithMediaType:outputSettings:] Cannot encode audio with format '{}'", String::from_utf8_lossy(&f.to_be_bytes()))),
            }
        }
        other => invalid_argument(m, &format!("*** -[AVAssetWriterInput initWithMediaType:outputSettings:] Media type {other} is not supported")),
    }
}

fn writer(m: &mut Machine, w: Id) -> &mut WriterData {
    if m.objc.host::<WriterData>(w).is_none() {
        m.crash(&format!("AVAssetWriter method on {w:#x}, which was not created with -initWithURL:fileType:error:"));
    }
    m.objc.host_mut::<WriterData>(w).expect("writer")
}

fn input(m: &mut Machine, i: Id) -> &mut InputData {
    if m.objc.host::<InputData>(i).is_none() {
        m.crash(&format!("AVAssetWriterInput method on {i:#x}, which was not created with -initWithMediaType:outputSettings:"));
    }
    m.objc.host_mut::<InputData>(i).expect("writer input")
}

fn av_error(m: &mut Machine, code: i32, desc: &str) -> Id {
    let e = crate::foundation::error::new_error(m, "AVFoundationErrorDomain", code, desc);
    objc::retain(m, e)
}

fn writer_init(m: &mut Machine, this: Id, url: Id, file_type: Id, error: GuestPtr) -> Id {
    let ty = if file_type == NIL { String::new() } else { to_rust(m, file_type) };
    let (quicktime, audio_only) = match ty.as_str() {
        "public.mpeg-4" | "com.apple.m4v-video" => (false, false),
        "com.apple.m4a-audio" => (false, true),
        "com.apple.quicktime-movie" => (true, false),
        _ => m.crash(&format!("AVAssetWriter output file type {ty:?} is not implemented yet")),
    };
    let is_file = url != NIL && msg(m, url, "isFileURL", &[]) & 0xff != 0;
    let path = if is_file {
        let p = msg(m, url, "path", &[]);
        if p == NIL { String::new() } else { to_rust(m, p) }
    } else {
        String::new()
    };
    let host = m.fs.resolve(&path).filter(|h| h.writable).map(|h| h.host.to_string_lossy().into_owned());
    let Some(host) = host else {
        if error != 0 {
            let e = av_error(m, ERR_UNKNOWN, "The operation could not be completed");
            let e = autorelease(m, e);
            m.mem_mut().write_u32(error, e);
        }
        objc::release(m, this);
        return NIL;
    };
    let url = objc::retain(m, url);
    let file_type = objc::retain(m, file_type);
    m.objc.set_host(this, WriterData { url, file_type, quicktime, audio_only, host, status: STATUS_UNKNOWN, error: NIL, inputs: Vec::new(), session: None, end: None, fast_start: false, movie_time_scale: 0, fragment_interval: None });
    if error != 0 {
        m.mem_mut().write_u32(error, NIL);
    }
    this
}

fn writer_with_url(m: &mut Machine) {
    let (cls, _sel, url, ty, error): (Class, Sel, Id, Id, GuestPtr) = m.args();
    let o = alloc_object(m, cls);
    let o = writer_init(m, o, url, ty, error);
    let r = if o == NIL { NIL } else { autorelease(m, o) };
    m.ret_u32(r);
}

fn writer_init_with_url(m: &mut Machine) {
    let (this, _sel, url, ty, error): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let r = writer_init(m, this, url, ty, error);
    m.ret_u32(r);
}

fn writer_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = writer(m, this).url;
    m.ret_u32(r);
}

fn writer_file_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = writer(m, this).file_type;
    m.ret_u32(r);
}

fn writer_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = writer(m, this).status;
    m.ret_i32(r);
}

fn writer_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = writer(m, this).error;
    m.ret_u32(r);
}

fn writer_inputs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = writer(m, this).inputs.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn writer_media_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let audio_only = writer(m, this).audio_only;
    let a = get_or_constant(m, MEDIA_AUDIO);
    let items = if audio_only { vec![a] } else { vec![get_or_constant(m, MEDIA_VIDEO), a] };
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn writer_optimize(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = writer(m, this).fast_start;
    m.ret_bool(r);
}

fn writer_set_optimize(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    writer(m, this).fast_start = v;
}

fn writer_movie_time_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = writer(m, this).movie_time_scale;
    m.ret_i32(r);
}

fn writer_fragment_interval(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = writer(m, this).fragment_interval.unwrap_or(CmTime::INVALID);
    r.write(m, dest);
}

fn writer_set_fragment_interval(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let t = time_arg(m, 2);
    if writer(m, this).status != STATUS_UNKNOWN {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetWriter setMovieFragmentInterval:] Cannot call method after writing has started");
    }
    writer(m, this).fragment_interval = t.is_valid().then_some(t);
}

fn writer_set_movie_time_scale(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    writer(m, this).movie_time_scale = v;
}

fn codec_allowed(c: &Codec, quicktime: bool, audio_only: bool) -> bool {
    if audio_only {
        return matches!(c, Codec::Aac { .. });
    }
    match c {
        Codec::Aac { .. } | Codec::H264 { .. } => true,
        Codec::Jpeg { .. } | Codec::Pcm { .. } | Codec::Passthrough { .. } => quicktime,
    }
}

fn can_add(m: &mut Machine, w: Id, i: Id) -> bool {
    let (status, quicktime, audio_only, has) = {
        let d = writer(m, w);
        (d.status, d.quicktime, d.audio_only, d.inputs.contains(&i))
    };
    let (codec, owner) = {
        let d = input(m, i);
        (d.codec, d.writer)
    };
    status == STATUS_UNKNOWN && !has && owner == NIL && codec_allowed(&codec, quicktime, audio_only)
}

fn writer_can_add_input(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, Id) = m.args();
    let r = i != NIL && can_add(m, this, i);
    m.ret_bool(r);
}

fn writer_add_input(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, Id) = m.args();
    if i == NIL || !can_add(m, this, i) {
        invalid_argument(m, "*** -[AVAssetWriter addInput:] Cannot add input: the input cannot be added to this writer");
    }
    let i = objc::retain(m, i);
    writer(m, this).inputs.push(i);
    input(m, i).writer = this;
}

fn writer_can_apply(m: &mut Machine) {
    let (this, _sel, settings, media): (Id, Sel, Id, Id) = m.args();
    let (quicktime, audio_only) = {
        let d = writer(m, this);
        (d.quicktime, d.audio_only)
    };
    let media = if media == NIL { String::new() } else { to_rust(m, media) };
    let ok = match media.as_str() {
        MEDIA_VIDEO | MEDIA_AUDIO if settings == NIL => quicktime,
        MEDIA_VIDEO if audio_only => false,
        MEDIA_VIDEO => {
            let codec = string(m, settings, "AVVideoCodecKey").unwrap_or_default();
            let sized = number(m, settings, "AVVideoWidthKey").is_some_and(|w| w > 0.0 && (w as u32).is_multiple_of(2)) && number(m, settings, "AVVideoHeightKey").is_some_and(|h| h > 0.0 && (h as u32).is_multiple_of(2));
            sized && (codec == "avc1" || (codec == "jpeg" && quicktime))
        }
        MEDIA_AUDIO => {
            let format = number(m, settings, "AVFormatIDKey").map(|f| f as u32).unwrap_or(0);
            let bits = number(m, settings, "AVLinearPCMBitDepthKey").unwrap_or(16.0) as u32;
            let float = number(m, settings, "AVLinearPCMIsFloatKey").unwrap_or(0.0) != 0.0;
            let rate = number(m, settings, "AVSampleRateKey").unwrap_or(44100.0) as u32;
            let channels = number(m, settings, "AVNumberOfChannelsKey").unwrap_or(1.0) as u32;
            (format == AAC && aacenc::supported(rate, channels)) || (quicktime && format == LPCM && !float && (bits == 8 || bits == 16))
        }
        _ => false,
    };
    m.ret_bool(ok);
}

fn fail(m: &mut Machine, w: Id, code: i32, desc: &str) {
    let e = av_error(m, code, desc);
    let d = writer(m, w);
    d.status = STATUS_FAILED;
    let old = std::mem::replace(&mut d.error, e);
    objc::release(m, old);
    m.fw.avwriter.live.remove(&w);
}

fn track_kind(codec: &Codec) -> Option<(Kind, u32)> {
    Some(match *codec {
        Codec::H264 { width, height, .. } => (Kind::H264 { width, height, avcc: Vec::new() }, VIDEO_TIMESCALE),
        Codec::Jpeg { width, height, .. } => (Kind::Jpeg { width, height }, VIDEO_TIMESCALE),
        Codec::Pcm { channels, rate, bits, big_endian } => (Kind::Pcm { channels, rate, bits, big_endian }, rate),
        Codec::Aac { channels, rate, bitrate } => (Kind::Aac { channels, rate, esds: super::audiofile::aac_cookie(&aacenc::audio_specific_config(rate, channels), bitrate) }, rate),
        Codec::Passthrough { .. } => return None,
    })
}

fn new_encoder(codec: &Codec) -> Result<Option<openh264::encoder::Encoder>, String> {
    use openh264::encoder::{BitRate, EncoderConfig, FrameRate, IntraFramePeriod};
    let Codec::H264 { bitrate, keyframes, .. } = *codec else { return Ok(None) };
    let config = EncoderConfig::new()
        .bitrate(BitRate::from_bps(bitrate))
        .max_frame_rate(FrameRate::from_hz(30.0))
        .skip_frames(false)
        .intra_frame_period(IntraFramePeriod::from_num_frames(keyframes.max(1)));
    openh264::encoder::Encoder::with_api_config(openh264::OpenH264API::from_source(), config).map(Some).map_err(|e| format!("H.264 encoder: {e}"))
}

fn writer_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (status, host, quicktime, audio_only, inputs) = {
        let d = writer(m, this);
        (d.status, d.host.clone(), d.quicktime, d.audio_only, d.inputs.clone())
    };
    if status != STATUS_UNKNOWN {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetWriter startWriting] Cannot call method when status is not AVAssetWriterStatusUnknown");
    }
    let path = std::path::PathBuf::from(&host);
    if path.exists() {
        fail(m, this, ERR_FILE_EXISTS, "Cannot Save");
        m.ret_bool(false);
        return;
    }
    let created = if audio_only { Muxer::create_m4a(&path) } else { Muxer::create(&path, quicktime) };
    let mut muxer = match created {
        Ok(x) => x,
        Err(_) => {
            fail(m, this, ERR_UNKNOWN, "The operation could not be completed");
            m.ret_bool(false);
            return;
        }
    };
    let movie_time_scale = writer(m, this).movie_time_scale;
    if movie_time_scale > 0 {
        muxer.set_movie_timescale(movie_time_scale as u32);
    }
    let mut encoders = HashMap::new();
    let mut aac = HashMap::new();
    for i in inputs {
        let (codec, t) = {
            let d = input(m, i);
            (d.codec, d.transform)
        };
        let Some((kind, timescale)) = track_kind(&codec) else { continue };
        let track = muxer.add_track(kind, timescale);
        muxer.set_matrix(track, [t[0] as f64, t[1] as f64, t[2] as f64, t[3] as f64, t[4] as f64, t[5] as f64]);
        let size = crate::uikit::ext::<InputSize>(m, i);
        muxer.set_natural_size(track, size.0 as f64, size.1 as f64);
        input(m, i).track = track;
        if let Codec::Aac { channels, rate, bitrate } = codec {
            match aacenc::Encoder::new(rate, channels, bitrate) {
                Ok(encoder) => {
                    aac.insert(i, AacTrack { encoder, resampler: Resampler::new(rate as f64, rate, channels as usize) });
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&path);
                    fail(m, this, ERR_ENCODER_NOT_FOUND, &e);
                    m.ret_bool(false);
                    return;
                }
            }
        }
        match new_encoder(&codec) {
            Ok(Some(e)) => {
                encoders.insert(i, e);
            }
            Ok(None) => {}
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                fail(m, this, ERR_ENCODER_NOT_FOUND, &e);
                m.ret_bool(false);
                return;
            }
        }
    }
    m.fw.avwriter.live.insert(this, Live { muxer, encoders, aac });
    writer(m, this).status = STATUS_WRITING;
    m.ret_bool(true);
}

fn time_arg(m: &Machine, first: u32) -> CmTime {
    let w: Vec<u32> = (0..6).map(|i| crate::arg::<u32>(m, first + i)).collect();
    CmTime::from_words(&w)
}

fn writer_start_session(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let t = time_arg(m, 2);
    let d = writer(m, this);
    if d.status != STATUS_WRITING {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetWriter startSessionAtSourceTime:] Cannot call method when status is not AVAssetWriterStatusWriting");
    }
    if d.session.is_some() {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetWriter startSessionAtSourceTime:] Cannot call method more than once per session");
    }
    d.session = Some(t);
}

fn writer_end_session(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let t = time_arg(m, 2);
    writer(m, this).end = Some(t);
}

fn relative_ticks(session: CmTime, t: CmTime, timescale: u32) -> Option<i64> {
    let rel = add(t, session, true);
    if !rel.is_numeric() {
        return None;
    }
    Some(rel.convert_scale(timescale as i32, 0).value)
}

fn finish(m: &mut Machine, w: Id) -> bool {
    let (status, session, end, fast_start, inputs) = {
        let d = writer(m, w);
        (d.status, d.session, d.end, d.fast_start, d.inputs.clone())
    };
    if status != STATUS_WRITING {
        return status == STATUS_COMPLETED;
    }
    let Some(mut live) = m.fw.avwriter.live.remove(&w) else { return false };
    let mut flushed = Ok(());
    for i in &inputs {
        let track = input(m, *i).track;
        if let Some(t) = live.aac.get_mut(i) {
            for frame in t.encoder.finish() {
                flushed = flushed.and(live.muxer.write_sample(track, &frame, aacenc::FRAME as u32, 0, true));
            }
        }
    }
    if flushed.is_err() {
        fail(m, w, ERR_UNKNOWN, "The operation could not be completed");
        return false;
    }
    for i in inputs {
        let (track, last, codec) = {
            let d = input(m, i);
            d.finished = true;
            (d.track, d.last_pts, d.codec)
        };
        if let (Some(last), Some(s), Some(e), Codec::H264 { .. } | Codec::Jpeg { .. }) = (last, session, end, codec) {
            if let Some(end) = relative_ticks(s, e, VIDEO_TIMESCALE) {
                if end > last {
                    live.muxer.set_last_duration(track, (end - last) as u32);
                }
            }
        }
    }
    let r = live.muxer.finish(fast_start);
    match r {
        Ok(()) => {
            writer(m, w).status = STATUS_COMPLETED;
            true
        }
        Err(_) => {
            fail(m, w, ERR_UNKNOWN, "The operation could not be completed");
            false
        }
    }
}

fn writer_finish(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = finish(m, this);
    m.ret_bool(r);
}

fn writer_finish_with_handler(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    finish(m, this);
    crate::foundation::runloop::call_block_later_raw(m, block, &[], &[]);
}

fn writer_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (status, host) = {
        let d = writer(m, this);
        (d.status, d.host.clone())
    };
    if status == STATUS_WRITING {
        m.fw.avwriter.live.remove(&this);
        let _ = std::fs::remove_file(&host);
        writer(m, this).status = STATUS_CANCELLED;
    }
}

fn writer_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.avwriter.live.remove(&this);
    if let Some((url, ty, error, inputs)) = m.objc.host::<WriterData>(this).map(|d| (d.url, d.file_type, d.error, d.inputs.clone())) {
        for i in &inputs {
            if let Some(d) = m.objc.host_mut::<InputData>(*i) {
                d.writer = NIL;
            }
        }
        crate::foundation::util::release_all(m, &inputs);
        objc::release(m, url);
        objc::release(m, ty);
        objc::release(m, error);
    }
    objc::free_object(m, this);
}

fn input_init(m: &mut Machine, this: Id, media: Id, settings: Id, hint: Id) -> Id {
    let media_name = if media == NIL { String::new() } else { to_rust(m, media) };
    let codec = parse_codec(m, &media_name, settings, hint);
    let media = get_or_constant(m, &media_name);
    let settings = msg(m, settings, "copy", &[]);
    let hint = objc::retain(m, hint);
    m.objc.set_host(this, InputData { media, settings, codec, writer: NIL, track: 0, last_pts: None, finished: false, realtime: false, transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], ready: None, hint });
    this
}

fn input_with_media(m: &mut Machine) {
    let (cls, _sel, media, settings): (Class, Sel, Id, Id) = m.args();
    let o = alloc_object(m, cls);
    let o = input_init(m, o, media, settings, NIL);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn input_with_media_hint(m: &mut Machine) {
    let (cls, _sel, media, settings, hint): (Class, Sel, Id, Id, Id) = m.args();
    let o = alloc_object(m, cls);
    let o = input_init(m, o, media, settings, hint);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn input_init_with_media(m: &mut Machine) {
    let (this, _sel, media, settings): (Id, Sel, Id, Id) = m.args();
    let r = input_init(m, this, media, settings, NIL);
    m.ret_u32(r);
}

fn input_init_with_media_hint(m: &mut Machine) {
    let (this, _sel, media, settings, hint): (Id, Sel, Id, Id, Id) = m.args();
    let r = input_init(m, this, media, settings, hint);
    m.ret_u32(r);
}

fn input_hint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = input(m, this).hint;
    m.ret_u32(r);
}

fn input_media_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = input(m, this).media;
    m.ret_u32(r);
}

fn input_settings(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = input(m, this).settings;
    m.ret_u32(r);
}

fn input_realtime(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = input(m, this).realtime;
    m.ret_bool(r);
}

fn input_set_realtime(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    input(m, this).realtime = v;
}

fn input_transform(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = input(m, this).transform;
    m.ret_struct(dest, Affine { a: t[0], b: t[1], c: t[2], d: t[3], tx: t[4], ty: t[5] });
}

fn input_require_unstarted(m: &mut Machine, this: Id, what: &str) {
    let w = input(m, this).writer;
    if w != NIL && writer(m, w).status != STATUS_UNKNOWN {
        objc::raise_exception(m, "NSInternalInconsistencyException", &format!("*** -[AVAssetWriterInput {what}] Cannot call method after writing has started"));
    }
}

fn input_set_transform(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Affine) = m.args();
    input_require_unstarted(m, this, "setTransform:");
    input(m, this).transform = [t.a, t.b, t.c, t.d, t.tx, t.ty];
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct InputSize(f32, f32);

fn input_natural_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    input(m, this);
    let s = crate::uikit::ext::<InputSize>(m, this);
    let size = crate::uikit::geometry::Size { w: s.0, h: s.1 };
    m.ret_struct(dest, size);
}

fn input_set_natural_size(m: &mut Machine) {
    let (this, _sel, size): (Id, Sel, crate::uikit::geometry::Size) = m.args();
    input_require_unstarted(m, this, "setNaturalSize:");
    *crate::uikit::ext::<InputSize>(m, this) = InputSize(size.w, size.h);
}

fn is_ready(m: &mut Machine, i: Id) -> bool {
    let (w, finished) = {
        let d = input(m, i);
        (d.writer, d.finished)
    };
    !finished && w != NIL && writer(m, w).status == STATUS_WRITING
}

fn input_ready(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = is_ready(m, this);
    m.ret_bool(r);
}

fn input_mark_finished(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let ready = {
        let d = input(m, this);
        d.finished = true;
        d.ready.take()
    };
    if let Some((q, b)) = ready {
        crate::libc::blocks::release_block(m, b);
        crate::libc::dispatch::release_obj(m, q);
    }
}

fn pump_ready(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    let Some((q, b)) = m.objc.host::<InputData>(i).and_then(|d| d.ready) else {
        objc::release(m, i);
        return;
    };
    if !is_ready(m, i) {
        let w = input(m, i).writer;
        if w == NIL || writer(m, w).status != STATUS_UNKNOWN {
            objc::release(m, i);
            return;
        }
    } else {
        let invoke = m.mem().read_u32(b + 12);
        m.call_guest(invoke, &[b]);
    }
    if m.objc.host::<InputData>(i).and_then(|d| d.ready).is_some() {
        let f = m.fw.avwriter.pump_fn;
        crate::libc::dispatch::async_function(m, q, f, i);
    } else {
        objc::release(m, i);
    }
}

fn input_request_when_ready(m: &mut Machine) {
    let (this, _sel, q, block): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    if q == 0 || block == 0 {
        invalid_argument(m, "*** -[AVAssetWriterInput requestMediaDataWhenReadyOnQueue:usingBlock:] invalid parameter not satisfying: queue != NULL && block != NULL");
    }
    if input(m, this).ready.is_some() {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetWriterInput requestMediaDataWhenReadyOnQueue:usingBlock:] Cannot call method more than once");
    }
    crate::libc::dispatch::retain_obj(m, q);
    let b = crate::libc::blocks::copy_block(m, block);
    input(m, this).ready = Some((q, b));
    if m.fw.avwriter.pump_fn == 0 {
        m.fw.avwriter.pump_fn = crate::dyld::host_fn_trampoline(m, "<AVAssetWriterInput media request>", pump_ready);
    }
    let f = m.fw.avwriter.pump_fn;
    objc::retain(m, this);
    crate::libc::dispatch::async_function(m, q, f, this);
}

fn check_append(m: &mut Machine, i: Id) -> Option<(Id, CmTime)> {
    let w = input(m, i).writer;
    if w == NIL {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetWriterInput appendSampleBuffer:] Input is not attached to an AVAssetWriter");
    }
    if input(m, i).finished {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetWriterInput appendSampleBuffer:] Cannot append sample buffer: Input is marked as finished");
    }
    let (status, session) = {
        let d = writer(m, w);
        (d.status, d.session)
    };
    if status != STATUS_WRITING {
        if status == STATUS_UNKNOWN {
            objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetWriterInput appendSampleBuffer:] Cannot append sample buffer: Must start a session (using -[AVAssetWriter startSessionAtSourceTime:) first");
        }
        return None;
    }
    let Some(session) = session else {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetWriterInput appendSampleBuffer:] Cannot append sample buffer: Must start a session (using -[AVAssetWriter startSessionAtSourceTime:) first");
    };
    Some((w, session))
}

fn frame_bgra(m: &Machine, pb: Id, w: u32, h: u32) -> Vec<u8> {
    let (base, pw, ph, bpr) = super::capture::pixel_buffer(m, pb);
    let src = m.mem().bytes(base, bpr * ph);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let sy = (y as u64 * ph as u64 / h as u64) as u32;
        for x in 0..w {
            let sx = (x as u64 * pw as u64 / w as u64) as u32;
            let s = (sy * bpr + sx * 4) as usize;
            let d = ((y * w + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    out
}

struct H264Frame {
    sample: Vec<u8>,
    sync: bool,
    avcc: Option<Vec<u8>>,
}

fn encode_h264(enc: &mut openh264::encoder::Encoder, bgra: &[u8], width: u32, height: u32) -> Result<Option<H264Frame>, String> {
    let yuv = openh264::formats::YUVBuffer::from_rgb_source(openh264::formats::BgraSliceU8::new(bgra, (width as usize, height as usize)));
    let annexb = match enc.encode(&yuv) {
        Ok(stream) => stream.to_vec(),
        Err(e) => return Err(format!("H.264 encoder: {e}")),
    };
    let nals = mp4mux::split_annexb(&annexb);
    if nals.is_empty() {
        return Ok(None);
    }
    let avcc = mp4mux::avcc_from_annexb(&nals);
    let mut sample = Vec::with_capacity(annexb.len());
    let mut sync = false;
    for n in nals {
        let ty = n[0] & 0x1f;
        if ty == 7 || ty == 8 {
            continue;
        }
        sync |= ty == 5;
        sample.extend_from_slice(&(n.len() as u32).to_be_bytes());
        sample.extend_from_slice(n);
    }
    Ok(Some(H264Frame { sample, sync, avcc }))
}

fn encode_frame(m: &mut Machine, w: Id, i: Id, codec: Codec, pb: Id) -> Result<Option<(Vec<u8>, bool)>, String> {
    match codec {
        Codec::H264 { width, height, .. } => {
            let bgra = frame_bgra(m, pb, width, height);
            let track = input(m, i).track;
            let Some(live) = m.fw.avwriter.live.get_mut(&w) else { return Ok(None) };
            let Some(enc) = live.encoders.get_mut(&i) else { return Ok(None) };
            let Some(frame) = encode_h264(enc, &bgra, width, height)? else { return Ok(None) };
            if let (Some(Kind::H264 { avcc, .. }), Some(c)) = (live.muxer.kind(track), frame.avcc) {
                if avcc.is_empty() {
                    live.muxer.set_kind(track, Kind::H264 { width, height, avcc: c });
                }
            }
            if live.muxer.kind(track).is_some_and(|k| matches!(k, Kind::H264 { avcc, .. } if avcc.is_empty())) {
                return Err("H.264 encoder produced no parameter sets".into());
            }
            Ok((!frame.sample.is_empty()).then_some((frame.sample, frame.sync)))
        }
        Codec::Jpeg { width, height, quality } => {
            let bgra = frame_bgra(m, pb, width, height);
            let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
            let mut out = Vec::new();
            jpeg_encoder::Encoder::new(&mut out, quality).encode(&rgb, width as u16, height as u16, jpeg_encoder::ColorType::Rgb).map_err(|e| format!("JPEG encoder: {e}"))?;
            Ok(Some((out, true)))
        }
        _ => Err("video frames appended to an audio input".into()),
    }
}

fn append_video(m: &mut Machine, i: Id, pb: Id, pts: CmTime) -> bool {
    let Some((w, session)) = check_append(m, i) else { return false };
    if input(m, i).codec == (Codec::Passthrough { audio: false }) {
        m.crash("AVAssetWriterInput passthrough (nil output settings) of uncompressed video frames is not implemented yet");
    }
    if !super::capture::is_pixel_buffer(m, pb) {
        invalid_argument(m, "*** -[AVAssetWriterInput appendSampleBuffer:] the sample buffer has no image buffer");
    }
    let Some(rel) = relative_ticks(session, pts, VIDEO_TIMESCALE) else {
        invalid_argument(m, "*** -[AVAssetWriterInput appendSampleBuffer:] Cannot append sample buffer: invalid presentation time");
    };
    if rel < 0 {
        return true;
    }
    let (codec, track, last) = {
        let d = input(m, i);
        (d.codec, d.track, d.last_pts)
    };
    if last.is_some_and(|l| rel <= l) {
        invalid_argument(m, "*** -[AVAssetWriterInput appendSampleBuffer:] Cannot append sample buffer: presentation time is not later than the previous one");
    }
    let encoded = match encode_frame(m, w, i, codec, pb) {
        Ok(x) => x,
        Err(e) => {
            fail(m, w, ERR_UNKNOWN, &e);
            return false;
        }
    };
    let Some((data, sync)) = encoded else { return true };
    let Some(live) = m.fw.avwriter.live.get_mut(&w) else { return false };
    if let Some(l) = last {
        live.muxer.set_last_duration(track, (rel - l) as u32);
    }
    let duration = live.muxer.last_duration(track).unwrap_or(VIDEO_TIMESCALE / 30);
    if live.muxer.write_sample(track, &data, duration, 0, sync).is_err() {
        fail(m, w, ERR_UNKNOWN, "The operation could not be completed");
        return false;
    }
    input(m, i).last_pts = Some(rel);
    true
}

fn interleave(f: &Asbd, buffers: &[Vec<u8>]) -> Vec<u8> {
    if buffers.len() <= 1 {
        return buffers.first().cloned().unwrap_or_default();
    }
    let width = (f.bits / 8).max(1) as usize;
    let frames = buffers[0].len() / width;
    let mut out = Vec::with_capacity(frames * width * buffers.len());
    for k in 0..frames {
        for b in buffers {
            out.extend_from_slice(b.get(k * width..(k + 1) * width).unwrap_or(&[0; 4][..width]));
        }
    }
    out
}

fn append_audio(m: &mut Machine, i: Id, sb: Id) -> bool {
    let Some((w, session)) = check_append(m, i) else { return false };
    let (codec, track) = {
        let d = input(m, i);
        (d.codec, d.track)
    };
    let format = coremedia::sample(m, sb).format;
    let Some(f) = coremedia::audio_format(m, format) else {
        invalid_argument(m, "*** -[AVAssetWriterInput appendSampleBuffer:] the sample buffer has no audio format");
    };
    if let Codec::Aac { rate, .. } = codec {
        let pts = coremedia::presentation_time(m, sb);
        if relative_ticks(session, pts, rate).is_some_and(|r| r < 0) {
            return true;
        }
        return append_aac(m, w, i, sb, &f, track);
    }
    let (codec, track) = match codec {
        Codec::Passthrough { audio: true } => match passthrough_track(m, w, i, &f) {
            Some(x) => x,
            None => return false,
        },
        c => (c, track),
    };
    let Codec::Pcm { channels, rate, bits, big_endian } = codec else {
        invalid_argument(m, "*** -[AVAssetWriterInput appendSampleBuffer:] audio appended to a video input");
    };
    let src_big = f.flags & 2 != 0;
    if f.format != LPCM || f.flags & 1 != 0 || f.bits != bits || f.channels != channels || f.rate.round() as u32 != rate {
        m.crash(&format!("AVAssetWriterInput audio conversion from {} Hz {}-bit {}-channel '{}' to {rate} Hz {bits}-bit {channels}-channel PCM is not implemented yet", f.rate, f.bits, f.channels, String::from_utf8_lossy(&f.format.to_be_bytes())));
    }
    let pts = coremedia::presentation_time(m, sb);
    if relative_ticks(session, pts, rate).is_some_and(|r| r < 0) {
        return true;
    }
    let buffers = coremedia::sample(m, sb).audio.clone();
    let mut data = interleave(&f, &buffers);
    if bits == 16 && src_big != big_endian {
        for p in data.as_chunks_mut::<2>().0.iter_mut() {
            p.swap(0, 1);
        }
    }
    let frame = channels * bits / 8;
    let Some(live) = m.fw.avwriter.live.get_mut(&w) else { return false };
    if live.muxer.write_frames(track, &data, frame).is_err() {
        fail(m, w, ERR_UNKNOWN, "The operation could not be completed");
        return false;
    }
    true
}

fn passthrough_codec(f: &Asbd) -> Option<Codec> {
    let packed = f.frames_per_packet == 1 && f.bytes_per_frame > 0 && (f.flags & 32 != 0 || f.bytes_per_frame == f.channels * f.bits / 8);
    (f.format == LPCM && f.flags & 1 == 0 && matches!(f.bits, 8 | 16) && f.channels > 0 && f.rate >= 1.0 && packed).then_some(Codec::Pcm { channels: f.channels, rate: f.rate.round() as u32, bits: f.bits, big_endian: f.flags & 2 != 0 })
}

fn passthrough_track(m: &mut Machine, w: Id, i: Id, f: &Asbd) -> Option<(Codec, usize)> {
    let Some(codec) = passthrough_codec(f) else {
        m.crash(&format!("AVAssetWriterInput passthrough (nil output settings) of {} Hz {}-bit {}-channel '{}' audio is not implemented yet (8- and 16-bit integer PCM is)", f.rate, f.bits, f.channels, String::from_utf8_lossy(&f.format.to_be_bytes())));
    };
    let (kind, timescale) = track_kind(&codec)?;
    let live = m.fw.avwriter.live.get_mut(&w)?;
    let track = live.muxer.add_track(kind, timescale);
    let d = input(m, i);
    d.codec = codec;
    d.track = track;
    Some((codec, track))
}

fn pcm_samples(f: &Asbd, data: &[u8]) -> Option<Vec<f32>> {
    let big = f.flags & 2 != 0;
    let float = f.flags & 1 != 0;
    let width = (f.bits / 8) as usize;
    if f.format != LPCM || width == 0 || (float && f.bits != 32 && f.bits != 64) || f.bits > 64 {
        return None;
    }
    Some(
        data.chunks_exact(width)
            .map(|b| {
                let mut raw = [0u8; 8];
                if big {
                    for (k, x) in b.iter().rev().enumerate() {
                        raw[k] = *x;
                    }
                } else {
                    raw[..width].copy_from_slice(b);
                }
                let v = u64::from_le_bytes(raw);
                match (float, f.bits) {
                    (true, 32) => f32::from_bits(v as u32),
                    (true, _) => f64::from_bits(v) as f32,
                    (false, 8) if f.flags & 4 == 0 => (v as u8 as f32 - 128.0) / 128.0,
                    (false, bits) => {
                        let shift = 64 - bits;
                        ((v << shift) as i64 >> shift) as f32 / (1u64 << (bits - 1)) as f32
                    }
                }
            })
            .collect(),
    )
}

fn remix(samples: &[f32], from: usize, to: usize) -> Vec<f32> {
    if from == to {
        return samples.to_vec();
    }
    samples
        .chunks_exact(from)
        .flat_map(|fr| {
            let v: Vec<f32> = match (from, to) {
                (1, _) => vec![fr[0]; to],
                (_, 1) => vec![fr.iter().take(2).sum::<f32>() / 2.0],
                _ => (0..to).map(|c| fr[c.min(from - 1)]).collect(),
            };
            v
        })
        .collect()
}

fn append_aac(m: &mut Machine, w: Id, i: Id, sb: Id, f: &Asbd, track: usize) -> bool {
    let buffers = coremedia::sample(m, sb).audio.clone();
    let data = interleave(f, &buffers);
    let Some(samples) = pcm_samples(f, &data) else {
        m.crash(&format!("AVAssetWriterInput AAC encoding from '{}' {}-bit audio is not implemented yet", String::from_utf8_lossy(&f.format.to_be_bytes()), f.bits));
    };
    let Some(live) = m.fw.avwriter.live.get_mut(&w) else { return false };
    let Some(t) = live.aac.get_mut(&i) else { return false };
    let channels = t.encoder.channels() as usize;
    if (t.resampler.step - f.rate / t.encoder.rate() as f64).abs() > 1e-9 {
        t.resampler = Resampler::new(f.rate, t.encoder.rate(), channels);
    }
    let mixed = remix(&samples, (f.channels as usize).max(1), channels);
    let resampled = t.resampler.run(&mixed);
    let frames = t.encoder.push(&resampled);
    for frame in frames {
        if live.muxer.write_sample(track, &frame, aacenc::FRAME as u32, 0, true).is_err() {
            fail(m, w, ERR_UNKNOWN, "The operation could not be completed");
            return false;
        }
    }
    true
}

fn input_append_sample(m: &mut Machine) {
    let (this, _sel, sb): (Id, Sel, Id) = m.args();
    if sb == NIL {
        invalid_argument(m, "*** -[AVAssetWriterInput appendSampleBuffer:] invalid parameter not satisfying: sampleBuffer != NULL");
    }
    let image = coremedia::sample(m, sb).image;
    let r = if image != NIL {
        let pts = coremedia::presentation_time(m, sb);
        append_video(m, this, image, pts)
    } else {
        append_audio(m, this, sb)
    };
    m.ret_bool(r);
}

fn input_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((settings, ready, hint)) = m.objc.host::<InputData>(this).map(|d| (d.settings, d.ready, d.hint)) {
        objc::release(m, settings);
        objc::release(m, hint);
        if let Some((q, b)) = ready {
            crate::libc::blocks::release_block(m, b);
            crate::libc::dispatch::release_obj(m, q);
        }
    }
    objc::free_object(m, this);
}

fn adaptor_init(m: &mut Machine, this: Id, i: Id, attrs: Id) -> Id {
    if i == NIL || m.objc.host::<InputData>(i).is_none() {
        invalid_argument(m, "*** -[AVAssetWriterInputPixelBufferAdaptor initWithAssetWriterInput:sourcePixelBufferAttributes:] invalid parameter not satisfying: input != nil");
    }
    if let Some(f) = number(m, attrs, "PixelFormatType") {
        if f as u32 != BGRA {
            m.crash(&format!("AVAssetWriterInputPixelBufferAdaptor source pixel format '{}' is not implemented yet (only kCVPixelFormatType_32BGRA is)", String::from_utf8_lossy(&(f as u32).to_be_bytes())));
        }
    }
    let i = objc::retain(m, i);
    let attrs = if attrs == NIL { NIL } else { msg(m, attrs, "copy", &[]) };
    m.objc.set_host(this, AdaptorData { input: i, attributes: attrs, pool: NIL });
    this
}

fn adaptor_with_input(m: &mut Machine) {
    let (cls, _sel, i, attrs): (Class, Sel, Id, Id) = m.args();
    let o = alloc_object(m, cls);
    let o = adaptor_init(m, o, i, attrs);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn adaptor_init_with_input(m: &mut Machine) {
    let (this, _sel, i, attrs): (Id, Sel, Id, Id) = m.args();
    let r = adaptor_init(m, this, i, attrs);
    m.ret_u32(r);
}

fn adaptor(m: &Machine, a: Id) -> (Id, Id, Id) {
    match m.objc.host::<AdaptorData>(a) {
        Some(d) => (d.input, d.attributes, d.pool),
        None => m.crash("AVAssetWriterInputPixelBufferAdaptor method on an object that is not an adaptor"),
    }
}

fn adaptor_input(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = adaptor(m, this).0;
    m.ret_u32(r);
}

fn adaptor_attributes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = adaptor(m, this).1;
    m.ret_u32(r);
}

fn adaptor_pool(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (i, attrs, pool) = adaptor(m, this);
    if pool != NIL {
        m.ret_u32(pool);
        return;
    }
    let w = input(m, i).writer;
    if w == NIL || writer(m, w).status != STATUS_WRITING {
        m.ret_u32(NIL);
        return;
    }
    let (cw, ch) = match input(m, i).codec {
        Codec::H264 { width, height, .. } | Codec::Jpeg { width, height, .. } => (width, height),
        _ => (0, 0),
    };
    let pw = number(m, attrs, "Width").map(|v| v as u32).unwrap_or(cw);
    let ph = number(m, attrs, "Height").map(|v| v as u32).unwrap_or(ch);
    let p = coremedia::new_pool(m, pw.max(1), ph.max(1));
    if let Some(d) = m.objc.host_mut::<AdaptorData>(this) {
        d.pool = p;
    }
    m.ret_u32(p);
}

fn adaptor_append(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let pb: Id = crate::arg(m, 2);
    let pts = time_arg(m, 3);
    if pb == NIL {
        invalid_argument(m, "*** -[AVAssetWriterInputPixelBufferAdaptor appendPixelBuffer:withPresentationTime:] invalid parameter not satisfying: pixelBuffer != NULL");
    }
    let i = adaptor(m, this).0;
    let r = append_video(m, i, pb, pts);
    m.ret_bool(r);
}

fn adaptor_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<AdaptorData>(this).map(|d| [d.input, d.attributes, d.pool]) {
        crate::foundation::util::release_all(m, &d);
    }
    objc::free_object(m, this);
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Segment {
    source: Id,
    start: CmTime,
    duration: CmTime,
    at: CmTime,
    #[serde(default)]
    scaled: Option<CmTime>,
}

impl Segment {
    fn length(&self) -> CmTime {
        self.scaled.unwrap_or(self.duration)
    }

    fn end(&self) -> CmTime {
        add(self.at, self.length(), false)
    }
}

fn shared_timescale(times: &[CmTime]) -> i32 {
    times.iter().filter(|t| t.is_numeric()).fold(1, |acc, t| coremedia::common_timescale(acc, t.timescale))
}

fn ticks(t: CmTime, ts: i32) -> i128 {
    t.convert_scale(ts, 0).value as i128
}

fn split_segment(s: &Segment, cut: CmTime) -> Option<(Segment, Segment)> {
    if !(cut.compare(&s.at).is_gt() && cut.compare(&s.end()).is_lt()) {
        return None;
    }
    let ts = shared_timescale(&[s.start, s.duration, s.at, s.length(), cut]);
    let len = ticks(s.length(), ts);
    let into = ticks(cut, ts) - ticks(s.at, ts);
    let source = ticks(s.duration, ts) * into / len;
    let first_duration = CmTime::new(source as i64, ts);
    let first = Segment { duration: first_duration, scaled: s.scaled.map(|_| CmTime::new(into as i64, ts)), ..*s };
    let second = Segment {
        start: add(s.start, first_duration, false),
        duration: add(s.duration, first_duration, true),
        at: cut,
        scaled: s.scaled.map(|l| add(l, CmTime::new(into as i64, ts), true)),
        ..*s
    };
    Some((first, second))
}

fn scale_segments(segments: Vec<Segment>, from: CmTime, length: CmTime, to: CmTime) -> Vec<Segment> {
    let until = add(from, length, false);
    let mut pieces = Vec::new();
    for s in segments {
        let mut rest = s;
        for cut in [from, until] {
            if let Some((a, b)) = split_segment(&rest, cut) {
                pieces.push(a);
                rest = b;
            }
        }
        pieces.push(rest);
    }
    let grown = add(to, length, true);
    for p in pieces.iter_mut() {
        if p.at.compare(&until).is_ge() {
            p.at = add(p.at, grown, false);
        } else if p.at.compare(&from).is_ge() {
            let ts = shared_timescale(&[from, length, to, p.at, p.length()]);
            let (old, new) = (ticks(length, ts), ticks(to, ts));
            let offset = ticks(p.at, ts) - ticks(from, ts);
            p.at = add(from, CmTime::new((offset * new / old) as i64, ts), false);
            p.scaled = Some(CmTime::new((ticks(p.length(), ts) * new / old) as i64, ts));
        }
    }
    pieces
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CompositionData {
    tracks: Vec<Id>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CompositionTrackData {
    media: Id,
    id: i32,
    segments: Vec<Segment>,
    #[serde(default)]
    transform: Option<[f32; 6]>,
    #[serde(default)]
    natural_size: Option<(f32, f32)>,
}

fn composition(m: &mut Machine, c: Id) -> &mut CompositionData {
    if m.objc.host::<CompositionData>(c).is_none() {
        m.objc.set_host(c, CompositionData { tracks: Vec::new() });
    }
    m.objc.host_mut::<CompositionData>(c).expect("composition")
}

fn comp_track(m: &mut Machine, t: Id) -> &mut CompositionTrackData {
    if m.objc.host::<CompositionTrackData>(t).is_none() {
        m.crash("AVMutableCompositionTrack method on an object that is not a composition track");
    }
    m.objc.host_mut::<CompositionTrackData>(t).expect("composition track")
}

fn composition_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    composition(m, o);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn composition_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    composition(m, this);
    m.ret_u32(this);
}

fn add_composition_track(m: &mut Machine, c: Id, name: &str, preferred: i32) -> Id {
    if name != MEDIA_VIDEO && name != MEDIA_AUDIO {
        m.crash(&format!("AVMutableComposition track of media type {name:?} is not implemented yet"));
    }
    let existing: Vec<i32> = composition(m, c).tracks.clone().iter().filter_map(|t| m.objc.host::<CompositionTrackData>(*t).map(|d| d.id)).collect();
    let id = if preferred > 0 && !existing.contains(&preferred) { preferred } else { existing.iter().copied().max().unwrap_or(0) + 1 };
    let media = get_or_constant(m, name);
    let t = alloc_object(m, objc::class_named(m, "AVMutableCompositionTrack"));
    m.objc.set_host(t, CompositionTrackData { media, id, segments: Vec::new(), transform: None, natural_size: None });
    composition(m, c).tracks.push(t);
    t
}

fn composition_add_track(m: &mut Machine) {
    let (this, _sel, media, preferred): (Id, Sel, Id, i32) = m.args();
    let name = if media == NIL { String::new() } else { to_rust(m, media) };
    let t = add_composition_track(m, this, &name, preferred);
    m.ret_u32(t);
}

fn source_track_media(m: &mut Machine, t: Id) -> Option<&'static str> {
    let (media, index) = super::avplayback::track_source(m, t)?;
    match &media.tracks[index].handler {
        b"vide" => Some(MEDIA_VIDEO),
        b"soun" => Some(MEDIA_AUDIO),
        _ => None,
    }
}

fn composition_insert_asset(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let start = time_arg(m, 2);
    let duration = time_arg(m, 8);
    let asset: Id = crate::arg(m, 14);
    let at = time_arg(m, 15);
    let error: GuestPtr = crate::arg(m, 21);
    let list = if asset == NIL { NIL } else { msg(m, asset, "tracks", &[]) };
    let items = if list == NIL { Vec::new() } else { crate::foundation::array::items_of(m, list) };
    let sources: Vec<(Id, &'static str)> = items.into_iter().filter_map(|t| source_track_media(m, t).map(|k| (t, k))).collect();
    let ok = !sources.is_empty() && start.is_numeric() && duration.is_numeric() && at.is_numeric() && duration.value >= 0;
    if !ok {
        if error != 0 {
            let e = av_error(m, ERR_UNKNOWN, "The operation could not be completed");
            let e = autorelease(m, e);
            m.mem_mut().write_u32(error, e);
        }
        m.ret_bool(false);
        return;
    }
    let tracks = composition(m, this).tracks.clone();
    for t in &tracks {
        for s in comp_track(m, *t).segments.iter_mut() {
            if s.at.compare(&at).is_ge() {
                s.at = add(s.at, duration, false);
            }
        }
    }
    let mut used = Vec::new();
    for (source, kind) in sources {
        let existing = tracks.iter().copied().find(|t| {
            let media = m.objc.host::<CompositionTrackData>(*t).map(|d| d.media).unwrap_or(NIL);
            !used.contains(t) && media != NIL && to_rust(m, media) == kind
        });
        let target = match existing {
            Some(t) => t,
            None => add_composition_track(m, this, kind, 0),
        };
        used.push(target);
        let source = objc::retain(m, source);
        comp_track(m, target).segments.push(Segment { source, start, duration, at, scaled: None });
    }
    if error != 0 {
        m.mem_mut().write_u32(error, NIL);
    }
    m.ret_bool(true);
}

fn composition_scale(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let from = time_arg(m, 2);
    let length = time_arg(m, 8);
    let to = time_arg(m, 14);
    if !from.is_numeric() || !length.is_numeric() || !to.is_numeric() || length.value <= 0 || to.value < 0 {
        return;
    }
    for t in composition(m, this).tracks.clone() {
        let d = comp_track(m, t);
        let segments = std::mem::take(&mut d.segments);
        d.segments = scale_segments(segments, from, length, to);
    }
}

fn composition_tracks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = composition(m, this).tracks.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn composition_tracks_with_type(m: &mut Machine) {
    let (this, _sel, media): (Id, Sel, Id) = m.args();
    let want = if media == NIL { String::new() } else { to_rust(m, media) };
    let mut items = Vec::new();
    for t in composition(m, this).tracks.clone() {
        let mt = comp_track(m, t).media;
        if to_rust(m, mt) == want {
            items.push(t);
        }
    }
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn track_end(m: &mut Machine, t: Id) -> CmTime {
    comp_track(m, t).segments.iter().fold(CmTime::new(0, 600), |acc, s| {
        let end = s.end();
        if end.compare(&acc).is_gt() {
            end
        } else {
            acc
        }
    })
}

fn composition_duration(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let mut d = CmTime::new(0, 600);
    for t in composition(m, this).tracks.clone() {
        let e = track_end(m, t);
        if e.compare(&d).is_gt() {
            d = e;
        }
    }
    d.write(m, dest);
}

fn composition_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(t) = m.objc.host::<CompositionData>(this).map(|d| d.tracks.clone()) {
        crate::foundation::util::release_all(m, &t);
    }
    objc::free_object(m, this);
}

fn shift_segments(segments: &mut [Segment], at: CmTime, duration: CmTime) {
    for s in segments.iter_mut() {
        if s.at.compare(&at).is_ge() {
            s.at = add(s.at, duration, false);
        }
    }
}

fn empty_range(m: &Machine) -> Option<(CmTime, CmTime)> {
    let at = time_arg(m, 2);
    let duration = time_arg(m, 8);
    (at.is_numeric() && duration.is_numeric() && duration.value > 0).then_some((at, duration))
}

fn comp_insert_empty(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    if let Some((at, duration)) = empty_range(m) {
        shift_segments(&mut comp_track(m, this).segments, at, duration);
    }
}

fn composition_insert_empty(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let Some((at, duration)) = empty_range(m) else { return };
    for t in composition(m, this).tracks.clone() {
        shift_segments(&mut comp_track(m, t).segments, at, duration);
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CompositionSize(f32, f32);

fn composition_natural_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let s = crate::uikit::ext::<CompositionSize>(m, this);
    let size = crate::uikit::geometry::Size { w: s.0, h: s.1 };
    m.ret_struct(dest, size);
}

fn composition_set_natural_size(m: &mut Machine) {
    let (this, _sel, size): (Id, Sel, crate::uikit::geometry::Size) = m.args();
    *crate::uikit::ext::<CompositionSize>(m, this) = CompositionSize(size.w, size.h);
}

fn comp_insert(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let start = time_arg(m, 2);
    let duration = time_arg(m, 8);
    let source: Id = crate::arg(m, 14);
    let at = time_arg(m, 15);
    let error: GuestPtr = crate::arg(m, 21);
    let ok = source != NIL && super::avplayback::track_source(m, source).is_some() && start.is_numeric() && duration.is_numeric() && at.is_numeric();
    if !ok {
        if error != 0 {
            let e = av_error(m, ERR_UNKNOWN, "The operation could not be completed");
            let e = autorelease(m, e);
            m.mem_mut().write_u32(error, e);
        }
        m.ret_bool(false);
        return;
    }
    let source = objc::retain(m, source);
    let segments = &mut comp_track(m, this).segments;
    shift_segments(segments, at, duration);
    segments.push(Segment { source, start, duration, at, scaled: None });
    if error != 0 {
        m.mem_mut().write_u32(error, NIL);
    }
    m.ret_bool(true);
}

fn comp_track_segments(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list: Vec<(Id, CmTime, CmTime, CmTime, CmTime)> = comp_track(m, this).segments.iter().map(|s| (s.source, s.start, s.duration, s.at, s.length())).collect();
    let mut pieces = Vec::new();
    for (source, start, duration, at, length) in list {
        let asset = msg(m, source, "asset", &[]);
        let url = if asset != NIL && objc::responds_to(m, asset, "URL") { msg(m, asset, "URL", &[]) } else { NIL };
        let track_id = msg(m, source, "trackID", &[]) as i32;
        pieces.push(super::tracksegment::Piece {
            source: super::tracksegment::Range { start, duration },
            target: super::tracksegment::Range { start: at, duration: length },
            url,
            track_id,
        });
    }
    let r = super::tracksegment::composition_segments(m, pieces);
    m.ret_u32(r);
}

fn comp_track_media(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = comp_track(m, this).media;
    m.ret_u32(r);
}

fn comp_track_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = comp_track(m, this).id;
    m.ret_i32(r);
}

fn comp_track_range(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let end = track_end(m, this);
    CmTime::new(0, 600).write(m, dest);
    end.write(m, dest + 24);
}

fn comp_track_transform(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = comp_track(m, this).transform.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    m.ret_struct(dest, Affine { a: t[0], b: t[1], c: t[2], d: t[3], tx: t[4], ty: t[5] });
}

fn comp_track_set_transform(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Affine) = m.args();
    comp_track(m, this).transform = Some([t.a, t.b, t.c, t.d, t.tx, t.ty]);
}

fn comp_track_natural_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (explicit, first) = {
        let d = comp_track(m, this);
        (d.natural_size, d.segments.iter().min_by(|a, b| a.at.compare(&b.at)).map(|s| s.source))
    };
    let (w, h) = match (explicit, first) {
        (Some(s), _) => s,
        (None, Some(src)) => super::avplayback::track_source(m, src).map(|(media, i)| (media.tracks[i].width as f32, media.tracks[i].height as f32)).unwrap_or((0.0, 0.0)),
        (None, None) => (0.0, 0.0),
    };
    m.ret_struct(dest, crate::uikit::geometry::Size { w, h });
}

fn comp_track_set_natural_size(m: &mut Machine) {
    let (this, _sel, size): (Id, Sel, crate::uikit::geometry::Size) = m.args();
    comp_track(m, this).natural_size = Some((size.w, size.h));
}

fn comp_track_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = m.objc.host::<CompositionTrackData>(this).map(|d| d.segments.iter().map(|s| s.source).collect::<Vec<Id>>()) {
        crate::foundation::util::release_all(m, &s);
    }
    objc::free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ExportData {
    asset: Id,
    preset: Id,
    url: Id,
    file_type: Id,
    status: i32,
    error: Id,
    fast_start: bool,
    progress: f32,
}

fn export(m: &mut Machine, e: Id) -> &mut ExportData {
    if m.objc.host::<ExportData>(e).is_none() {
        m.crash("AVAssetExportSession method on an object that was not created with -initWithAsset:presetName:");
    }
    m.objc.host_mut::<ExportData>(e).expect("export session")
}

fn export_init(m: &mut Machine, this: Id, asset: Id, preset: Id) -> Id {
    let asset = objc::retain(m, asset);
    let preset = objc::retain(m, preset);
    m.objc.set_host(this, ExportData { asset, preset, url: NIL, file_type: NIL, status: 0, error: NIL, fast_start: false, progress: 0.0 });
    this
}

fn export_with_asset(m: &mut Machine) {
    let (cls, _sel, asset, preset): (Class, Sel, Id, Id) = m.args();
    let o = alloc_object(m, cls);
    let o = export_init(m, o, asset, preset);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn export_init_with_asset(m: &mut Machine) {
    let (this, _sel, asset, preset): (Id, Sel, Id, Id) = m.args();
    let r = export_init(m, this, asset, preset);
    m.ret_u32(r);
}

const PASSTHROUGH_PRESETS: &[&str] = &["AVAssetExportPresetPassthrough", "AVAssetExportPresetAppleM4A"];

fn export_presets(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let items: Vec<Id> = PASSTHROUGH_PRESETS.iter().map(|p| get_or_constant(m, p)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn export_presets_for_asset(m: &mut Machine) {
    let (_cls, _sel, _asset): (Class, Sel, Id) = m.args();
    let items: Vec<Id> = PASSTHROUGH_PRESETS.iter().map(|p| get_or_constant(m, p)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

macro_rules! export_getter {
    ($f:ident, $field:ident) => {
        fn $f(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = export(m, this).$field;
            m.ret_u32(r);
        }
    };
}

export_getter!(export_url, url);
export_getter!(export_file_type, file_type);
export_getter!(export_error, error);
export_getter!(export_asset, asset);
export_getter!(export_preset, preset);

fn export_set_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let u = if url == NIL { NIL } else { msg(m, url, "copy", &[]) };
    let old = std::mem::replace(&mut export(m, this).url, u);
    objc::release(m, old);
}

fn export_set_file_type(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = if t == NIL { NIL } else { msg(m, t, "copy", &[]) };
    let old = std::mem::replace(&mut export(m, this).file_type, t);
    objc::release(m, old);
}

fn export_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = export(m, this).status;
    m.ret_i32(r);
}

fn export_progress(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = export(m, this).progress;
    m.ret_f32(r);
}

fn export_optimize(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = export(m, this).fast_start;
    m.ret_bool(r);
}

fn export_set_optimize(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    export(m, this).fast_start = v;
}

fn export_supported_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let preset = export(m, this).preset;
    let p = if preset == NIL { String::new() } else { to_rust(m, preset) };
    let names: &[&str] = if p == "AVAssetExportPresetAppleM4A" { &["com.apple.m4a-audio"] } else { &["com.apple.quicktime-movie", "public.mpeg-4", "com.apple.m4v-video"] };
    let items: Vec<Id> = names.iter().map(|n| get_or_constant(m, n)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

struct SourcePiece {
    media: std::sync::Arc<super::avplayback::Media>,
    index: usize,
    start: CmTime,
    duration: CmTime,
    at: CmTime,
    scaled: Option<CmTime>,
}

struct SourceTrack {
    segments: Vec<SourcePiece>,
    video: bool,
    transform: Option<[f32; 6]>,
}

fn source_tracks(m: &mut Machine, asset: Id) -> Vec<SourceTrack> {
    let mut out = Vec::new();
    if let Some(tracks) = m.objc.host::<CompositionData>(asset).map(|d| d.tracks.clone()) {
        for t in tracks {
            let (media, segments, transform) = {
                let d = comp_track(m, t);
                (d.media, d.segments.clone(), d.transform)
            };
            let video = to_rust(m, media) == MEDIA_VIDEO;
            let mut list = Vec::new();
            let mut segments = segments;
            segments.sort_by(|a, b| a.at.compare(&b.at));
            for s in segments {
                if let Some((media, index)) = super::avplayback::track_source(m, s.source) {
                    list.push(SourcePiece { media, index, start: s.start, duration: s.duration, at: s.at, scaled: s.scaled });
                }
            }
            out.push(SourceTrack { segments: list, video, transform });
        }
        return out;
    }
    let list = msg(m, asset, "tracks", &[]);
    let n = if list == NIL { 0 } else { msg(m, list, "count", &[]) };
    for k in 0..n {
        let t = msg(m, list, "objectAtIndex:", &[k]);
        if let Some((media, index)) = super::avplayback::track_source(m, t) {
            let tr = &media.tracks[index];
            let video = &tr.handler == b"vide";
            let zero = CmTime::new(0, tr.timescale.max(1) as i32);
            let all = CmTime { value: 0, timescale: 0, flags: coremedia::VALID | coremedia::POSITIVE_INFINITY, epoch: 0 };
            out.push(SourceTrack { segments: vec![SourcePiece { media: media.clone(), index, start: zero, duration: all, at: zero, scaled: None }], video, transform: None });
        }
    }
    out
}

fn passthrough_kind(t: &super::movie::Track) -> Result<Kind, String> {
    match &t.format {
        b"avc1" => Ok(Kind::H264 { width: t.width, height: t.height, avcc: t.config.clone() }),
        b"jpeg" => Ok(Kind::Jpeg { width: t.width, height: t.height }),
        b"mp4a" => Ok(Kind::Aac { channels: t.channels, rate: t.rate, esds: t.esds.clone() }),
        b"sowt" | b"twos" | b"raw " => Ok(Kind::Pcm { channels: t.channels, rate: t.rate, bits: t.sample_bits, big_endian: &t.format == b"twos" }),
        f => Err(format!("passthrough export of '{}' media is not implemented yet", String::from_utf8_lossy(f))),
    }
}

fn run_export(m: &mut Machine, e: Id) -> Result<(), (i32, String)> {
    let (asset, preset, url, file_type, fast_start) = {
        let d = export(m, e);
        (d.asset, d.preset, d.url, d.file_type, d.fast_start)
    };
    let preset = if preset == NIL { String::new() } else { to_rust(m, preset) };
    if !PASSTHROUGH_PRESETS.contains(&preset.as_str()) {
        m.crash(&format!("AVAssetExportSession preset {preset} (re-encoding) is not implemented yet"));
    }
    let ty = if file_type == NIL { String::new() } else { to_rust(m, file_type) };
    let quicktime = match ty.as_str() {
        "com.apple.quicktime-movie" => true,
        "public.mpeg-4" | "com.apple.m4v-video" | "com.apple.m4a-audio" => false,
        _ => {
            objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVAssetExportSession exportAsynchronouslyWithCompletionHandler:] Output file type is invalid");
        }
    };
    if url == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVAssetExportSession exportAsynchronouslyWithCompletionHandler:] Output URL not set");
    }
    let p = msg(m, url, "path", &[]);
    let path = if p == NIL { String::new() } else { to_rust(m, p) };
    let Some(host) = m.fs.resolve(&path).filter(|h| h.writable).map(|h| h.host) else {
        return Err((ERR_EXPORT_FAILED, "Operation Stopped".into()));
    };
    if host.exists() {
        return Err((ERR_FILE_EXISTS, "Cannot Save".into()));
    }
    let tracks = source_tracks(m, asset);
    let audio_only = preset == "AVAssetExportPresetAppleM4A";
    let created = if ty == "com.apple.m4a-audio" { Muxer::create_m4a(&host) } else { Muxer::create(&host, quicktime) };
    let mut mux = created.map_err(|_| (ERR_EXPORT_FAILED, "Operation Stopped".to_string()))?;
    for st in tracks {
        if (audio_only && st.video) || st.segments.is_empty() {
            continue;
        }
        let first = &st.segments[0];
        let src = &first.media.tracks[first.index];
        let kind = match passthrough_kind(src) {
            Ok(k) => k,
            Err(e) => m.crash(&e),
        };
        if audio_only && !matches!(kind, Kind::Aac { .. }) {
            m.crash("AVAssetExportPresetAppleM4A from non-AAC audio (re-encoding) is not implemented yet");
        }
        let timescale = src.timescale.max(1);
        let track = mux.add_track(kind.clone(), timescale);
        if let Some(t) = st.transform {
            mux.set_matrix(track, [t[0] as f64, t[1] as f64, t[2] as f64, t[3] as f64, t[4] as f64, t[5] as f64]);
        }
        let mut cursor: i64 = 0;
        for SourcePiece { media, index, start, duration, at, scaled } in &st.segments {
            let t = &media.tracks[*index];
            let stretch = scaled.filter(|s| duration.is_numeric() && s.compare(duration).is_ne()).map(|s| {
                let ts = shared_timescale(&[s, *duration]);
                (ticks(s, ts), ticks(*duration, ts).max(1))
            });
            if stretch.is_some() && !st.video {
                m.crash("exporting a composition whose audio time range was scaled (time-stretching audio) is not implemented yet");
            }
            if passthrough_kind(t).ok().as_ref() != Some(&kind) || t.timescale.max(1) != timescale {
                m.crash("exporting a composition whose segments use different formats is not implemented yet");
            }
            let ts = timescale as i32;
            let s0 = start.convert_scale(ts, 0).value;
            let s1 = if duration.is_numeric() { s0 + duration.convert_scale(ts, 0).value } else { i64::MAX };
            let dest = at.convert_scale(ts, 0).value;
            if dest > cursor && mux.sample_count(track) > 0 {
                let last = mux.last_duration(track).unwrap_or(0) as i64;
                mux.set_last_duration(track, (last + dest - cursor) as u32);
                cursor = dest;
            }
            let picked: Vec<&super::movie::Sample> = t.samples.iter().filter(|s| s.dts >= s0 && s.dts < s1).collect();
            let mut previous = (timescale / 30).max(1) as i64;
            for (k, s) in picked.iter().enumerate() {
                let dur = match picked.get(k + 1) {
                    Some(n) => n.dts - s.dts,
                    None if s1 != i64::MAX => s1 - s.dts,
                    None => previous,
                }
                .max(1);
                previous = dur;
                let (dur, offset) = match stretch {
                    Some((num, den)) => {
                        let at = |x: i64| ((x - s0) as i128 * num / den) as i64;
                        ((at(s.dts + dur) - at(s.dts)).max(1), at(s.cts) - at(s.dts))
                    }
                    None => (dur, s.cts - s.dts),
                };
                let dur = dur as u32;
                let bytes = media.file.get(s.offset as usize..s.offset as usize + s.size as usize).ok_or((ERR_EXPORT_FAILED, "Operation Stopped".to_string()))?;
                mux.write_sample(track, bytes, dur, offset as i32, s.sync).map_err(|_| (ERR_EXPORT_FAILED, "Operation Stopped".to_string()))?;
                cursor += dur as i64;
            }
        }
    }
    mux.finish(fast_start).map_err(|_| (ERR_EXPORT_FAILED, "Operation Stopped".to_string()))
}

fn export_run(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    export(m, this).status = EXPORT_EXPORTING;
    let r = run_export(m, this);
    match r {
        Ok(()) => {
            let d = export(m, this);
            d.status = EXPORT_COMPLETED;
            d.progress = 1.0;
        }
        Err((code, desc)) => {
            let err = av_error(m, code, &desc);
            let d = export(m, this);
            d.status = EXPORT_FAILED;
            let old = std::mem::replace(&mut d.error, err);
            objc::release(m, old);
        }
    }
    crate::foundation::runloop::call_block_later_raw(m, block, &[], &[]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ExportComposition {
    video: Id,
}

fn export_video_composition(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    export(m, this);
    let r = crate::uikit::ext::<ExportComposition>(m, this).video;
    m.ret_u32(r);
}

fn export_set_video_composition(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    export(m, this);
    let c = if c == NIL { NIL } else { msg(m, c, "copy", &[]) };
    let old = std::mem::replace(&mut crate::uikit::ext::<ExportComposition>(m, this).video, c);
    objc::release(m, old);
}

fn export_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = export(m, this);
    if d.status < EXPORT_COMPLETED {
        d.status = EXPORT_CANCELLED;
    }
}

fn export_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<ExportData>(this).map(|d| [d.asset, d.preset, d.url, d.file_type, d.error]) {
        crate::foundation::util::release_all(m, &d);
    }
    if let Some(c) = crate::uikit::ext_take::<ExportComposition>(m, this) {
        objc::release(m, c.video);
    }
    objc::free_object(m, this);
}

macro_rules! strings {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { string_cell(m, $v) })*
    };
}

strings! {
    s_preset_passthrough => "AVAssetExportPresetPassthrough",
    s_preset_m4a => "AVAssetExportPresetAppleM4A",
    s_preset_low => "AVAssetExportPresetLowQuality",
    s_preset_medium => "AVAssetExportPresetMediumQuality",
    s_preset_highest => "AVAssetExportPresetHighestQuality",
    s_preset_640 => "AVAssetExportPreset640x480",
    s_preset_960 => "AVAssetExportPreset960x540",
    s_preset_1280 => "AVAssetExportPreset1280x720",
    s_file_mp4 => "public.mpeg-4",
    s_file_m4v => "com.apple.m4v-video",
    s_file_m4a => "com.apple.m4a-audio",
    s_file_mov => "com.apple.quicktime-movie",
    s_file_wave => "com.microsoft.waveform-audio",
    s_file_caf => "com.apple.coreaudio-format",
    s_video_codec_key => "AVVideoCodecKey",
    s_video_codec_h264 => "avc1",
    s_video_codec_jpeg => "jpeg",
    s_video_width => "AVVideoWidthKey",
    s_video_height => "AVVideoHeightKey",
    s_video_compression => "AVVideoCompressionPropertiesKey",
    s_video_bitrate => "AverageBitRate",
    s_video_max_keyframe => "MaxKeyFrameInterval",
    s_video_profile_key => "ProfileLevel",
    s_video_quality => "Quality",
    s_video_scaling_mode => "AVVideoScalingModeKey",
    s_h264_baseline30 => "H264_Baseline_3_0",
    s_h264_baseline31 => "H264_Baseline_3_1",
    s_h264_baseline41 => "H264_Baseline_4_1",
    s_h264_main30 => "H264_Main_3_0",
    s_h264_main31 => "H264_Main_3_1",
    s_h264_main32 => "H264_Main_3_2",
    s_h264_main41 => "H264_Main_4_1",
    s_channel_layout => "AVChannelLayoutKey",
    s_session_started => "AVCaptureSessionDidStartRunningNotification",
    s_session_stopped => "AVCaptureSessionDidStopRunningNotification",
    s_session_interrupted => "AVCaptureSessionWasInterruptedNotification",
    s_session_interruption_ended => "AVCaptureSessionInterruptionEndedNotification",
    s_session_runtime_error => "AVCaptureSessionRuntimeErrorNotification",
    s_session_error_key => "AVCaptureSessionErrorKey",
    s_capture_photo => "AVCaptureSessionPresetPhoto",
    s_capture_high => "AVCaptureSessionPresetHigh",
    s_capture_352 => "AVCaptureSessionPreset352x288",
    s_capture_iframe960 => "AVCaptureSessionPresetiFrame960x540",
    s_capture_iframe1280 => "AVCaptureSessionPresetiFrame1280x720",
    s_capture_1080 => "AVCaptureSessionPreset1920x1080",
    s_gravity_fill => "AVLayerVideoGravityResizeAspectFill",
    s_gravity_resize => "AVLayerVideoGravityResize",
    s_item_failed_to_end => "AVPlayerItemFailedToPlayToEndTimeNotification",
    s_precise_duration => "AVURLAssetPreferPreciseDurationAndTimingKey",
    s_port_airplay => "AirPlay",
    s_port_a2dp => "BluetoothA2DPOutput",
    s_port_hdmi => "HDMIOutput",
    s_port_line_out => "LineOut",
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_AVAssetExportPresetPassthrough", s_preset_passthrough),
    ("_AVAssetExportPresetAppleM4A", s_preset_m4a),
    ("_AVAssetExportPresetLowQuality", s_preset_low),
    ("_AVAssetExportPresetMediumQuality", s_preset_medium),
    ("_AVAssetExportPresetHighestQuality", s_preset_highest),
    ("_AVAssetExportPreset640x480", s_preset_640),
    ("_AVAssetExportPreset960x540", s_preset_960),
    ("_AVAssetExportPreset1280x720", s_preset_1280),
    ("_AVFileTypeMPEG4", s_file_mp4),
    ("_AVFileTypeAppleM4V", s_file_m4v),
    ("_AVFileTypeAppleM4A", s_file_m4a),
    ("_AVFileTypeQuickTimeMovie", s_file_mov),
    ("_AVFileTypeWAVE", s_file_wave),
    ("_AVFileTypeCoreAudioFormat", s_file_caf),
    ("_AVVideoCodecKey", s_video_codec_key),
    ("_AVVideoCodecH264", s_video_codec_h264),
    ("_AVVideoCodecJPEG", s_video_codec_jpeg),
    ("_AVVideoWidthKey", s_video_width),
    ("_AVVideoHeightKey", s_video_height),
    ("_AVVideoCompressionPropertiesKey", s_video_compression),
    ("_AVVideoAverageBitRateKey", s_video_bitrate),
    ("_AVVideoMaxKeyFrameIntervalKey", s_video_max_keyframe),
    ("_AVVideoProfileLevelKey", s_video_profile_key),
    ("_AVVideoQualityKey", s_video_quality),
    ("_AVVideoScalingModeKey", s_video_scaling_mode),
    ("_AVVideoProfileLevelH264Baseline30", s_h264_baseline30),
    ("_AVVideoProfileLevelH264Baseline31", s_h264_baseline31),
    ("_AVVideoProfileLevelH264Baseline41", s_h264_baseline41),
    ("_AVVideoProfileLevelH264Main30", s_h264_main30),
    ("_AVVideoProfileLevelH264Main31", s_h264_main31),
    ("_AVVideoProfileLevelH264Main32", s_h264_main32),
    ("_AVVideoProfileLevelH264Main41", s_h264_main41),
    ("_AVChannelLayoutKey", s_channel_layout),
    ("_AVCaptureSessionDidStartRunningNotification", s_session_started),
    ("_AVCaptureSessionDidStopRunningNotification", s_session_stopped),
    ("_AVCaptureSessionWasInterruptedNotification", s_session_interrupted),
    ("_AVCaptureSessionInterruptionEndedNotification", s_session_interruption_ended),
    ("_AVCaptureSessionRuntimeErrorNotification", s_session_runtime_error),
    ("_AVCaptureSessionErrorKey", s_session_error_key),
    ("_AVCaptureSessionPresetPhoto", s_capture_photo),
    ("_AVCaptureSessionPresetHigh", s_capture_high),
    ("_AVCaptureSessionPreset352x288", s_capture_352),
    ("_AVCaptureSessionPresetiFrame960x540", s_capture_iframe960),
    ("_AVCaptureSessionPresetiFrame1280x720", s_capture_iframe1280),
    ("_AVCaptureSessionPreset1920x1080", s_capture_1080),
    ("_AVLayerVideoGravityResizeAspectFill", s_gravity_fill),
    ("_AVLayerVideoGravityResize", s_gravity_resize),
    ("_AVPlayerItemFailedToPlayToEndTimeNotification", s_item_failed_to_end),
    ("_AVURLAssetPreferPreciseDurationAndTimingKey", s_precise_duration),
    ("_AVAudioSessionPortAirPlay", s_port_airplay),
    ("_AVAudioSessionPortBluetoothA2DP", s_port_a2dp),
    ("_AVAudioSessionPortHDMI", s_port_hdmi),
    ("_AVAudioSessionPortLineOut", s_port_line_out),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVAssetWriter",
        superclass: Some("NSObject"),
        class_methods: &[("assetWriterWithURL:fileType:error:", writer_with_url)],
        instance_methods: &[
            ("initWithURL:fileType:error:", writer_init_with_url),
            ("outputURL", writer_url),
            ("outputFileType", writer_file_type),
            ("status", writer_status),
            ("error", writer_error),
            ("inputs", writer_inputs),
            ("availableMediaTypes", writer_media_types),
            ("shouldOptimizeForNetworkUse", writer_optimize),
            ("setShouldOptimizeForNetworkUse:", writer_set_optimize),
            ("movieTimeScale", writer_movie_time_scale),
            ("setMovieTimeScale:", writer_set_movie_time_scale),
            ("movieFragmentInterval", writer_fragment_interval),
            ("setMovieFragmentInterval:", writer_set_fragment_interval),
            ("canAddInput:", writer_can_add_input),
            ("addInput:", writer_add_input),
            ("canApplyOutputSettings:forMediaType:", writer_can_apply),
            ("startWriting", writer_start),
            ("startSessionAtSourceTime:", writer_start_session),
            ("endSessionAtSourceTime:", writer_end_session),
            ("finishWriting", writer_finish),
            ("finishWritingWithCompletionHandler:", writer_finish_with_handler),
            ("cancelWriting", writer_cancel),
            ("dealloc", writer_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAssetWriterInput",
        superclass: Some("NSObject"),
        class_methods: &[
            ("assetWriterInputWithMediaType:outputSettings:", input_with_media),
            ("assetWriterInputWithMediaType:outputSettings:sourceFormatHint:", input_with_media_hint),
        ],
        instance_methods: &[
            ("initWithMediaType:outputSettings:", input_init_with_media),
            ("initWithMediaType:outputSettings:sourceFormatHint:", input_init_with_media_hint),
            ("sourceFormatHint", input_hint),
            ("mediaType", input_media_type),
            ("outputSettings", input_settings),
            ("expectsMediaDataInRealTime", input_realtime),
            ("setExpectsMediaDataInRealTime:", input_set_realtime),
            ("transform", input_transform),
            ("setTransform:", input_set_transform),
            ("naturalSize", input_natural_size),
            ("setNaturalSize:", input_set_natural_size),
            ("isReadyForMoreMediaData", input_ready),
            ("appendSampleBuffer:", input_append_sample),
            ("markAsFinished", input_mark_finished),
            ("requestMediaDataWhenReadyOnQueue:usingBlock:", input_request_when_ready),
            ("dealloc", input_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAssetWriterInputPixelBufferAdaptor",
        superclass: Some("NSObject"),
        class_methods: &[("assetWriterInputPixelBufferAdaptorWithAssetWriterInput:sourcePixelBufferAttributes:", adaptor_with_input)],
        instance_methods: &[
            ("initWithAssetWriterInput:sourcePixelBufferAttributes:", adaptor_init_with_input),
            ("assetWriterInput", adaptor_input),
            ("sourcePixelBufferAttributes", adaptor_attributes),
            ("pixelBufferPool", adaptor_pool),
            ("appendPixelBuffer:withPresentationTime:", adaptor_append),
            ("dealloc", adaptor_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAssetExportSession",
        superclass: Some("NSObject"),
        class_methods: &[
            ("exportSessionWithAsset:presetName:", export_with_asset),
            ("allExportPresets", export_presets),
            ("exportPresetsCompatibleWithAsset:", export_presets_for_asset),
        ],
        instance_methods: &[
            ("initWithAsset:presetName:", export_init_with_asset),
            ("asset", export_asset),
            ("presetName", export_preset),
            ("outputURL", export_url),
            ("setOutputURL:", export_set_url),
            ("outputFileType", export_file_type),
            ("setOutputFileType:", export_set_file_type),
            ("supportedFileTypes", export_supported_types),
            ("shouldOptimizeForNetworkUse", export_optimize),
            ("setShouldOptimizeForNetworkUse:", export_set_optimize),
            ("status", export_status),
            ("error", export_error),
            ("progress", export_progress),
            ("exportAsynchronouslyWithCompletionHandler:", export_run),
            ("cancelExport", export_cancel),
            ("videoComposition", export_video_composition),
            ("setVideoComposition:", export_set_video_composition),
            ("dealloc", export_dealloc),
        ],
    },
    ClassTemplate { name: "AVComposition", superclass: Some("AVAsset"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "AVMutableComposition",
        superclass: Some("AVComposition"),
        class_methods: &[("composition", composition_new)],
        instance_methods: &[
            ("init", composition_init),
            ("addMutableTrackWithMediaType:preferredTrackID:", composition_add_track),
            ("insertTimeRange:ofAsset:atTime:error:", composition_insert_asset),
            ("scaleTimeRange:toDuration:", composition_scale),
            ("insertEmptyTimeRange:", composition_insert_empty),
            ("naturalSize", composition_natural_size),
            ("setNaturalSize:", composition_set_natural_size),
            ("tracks", composition_tracks),
            ("tracksWithMediaType:", composition_tracks_with_type),
            ("duration", composition_duration),
            ("dealloc", composition_dealloc),
        ],
    },
    ClassTemplate { name: "AVCompositionTrack", superclass: Some("AVAssetTrack"), class_methods: &[], instance_methods: &[("segments", comp_track_segments)] },
    ClassTemplate {
        name: "AVMutableCompositionTrack",
        superclass: Some("AVCompositionTrack"),
        class_methods: &[],
        instance_methods: &[
            ("insertTimeRange:ofTrack:atTime:error:", comp_insert),
            ("insertEmptyTimeRange:", comp_insert_empty),
            ("mediaType", comp_track_media),
            ("trackID", comp_track_id),
            ("timeRange", comp_track_range),
            ("preferredTransform", comp_track_transform),
            ("setPreferredTransform:", comp_track_set_transform),
            ("naturalSize", comp_track_natural_size),
            ("setNaturalSize:", comp_track_set_natural_size),
            ("dealloc", comp_track_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn secs(v: i64) -> CmTime {
        CmTime::new(v * 600, 600)
    }

    fn words(t: CmTime) -> Vec<u32> {
        t.bytes().as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()
    }

    fn span(s: &Segment) -> (f64, f64, f64, f64) {
        (s.start.seconds(), s.duration.seconds(), s.at.seconds(), s.length().seconds())
    }

    #[test]
    fn scaling_a_time_range_splits_stretches_and_shifts_segments() {
        let whole = Segment { source: 7, start: secs(0), duration: secs(10), at: secs(0), scaled: None };
        let out = scale_segments(vec![whole], secs(2), secs(2), secs(4));
        let spans: Vec<_> = out.iter().map(span).collect();
        assert_eq!(spans, vec![(0.0, 2.0, 0.0, 2.0), (2.0, 2.0, 2.0, 4.0), (4.0, 6.0, 6.0, 6.0)]);
        assert!(out.iter().all(|s| s.source == 7));
        let again = scale_segments(out, secs(0), secs(12), secs(6));
        let total = again.iter().map(|s| s.end().seconds()).fold(0.0, f64::max);
        assert_eq!(total, 6.0);
        assert_eq!(span(&again[1]), (2.0, 2.0, 1.0, 2.0));
    }

    fn caf_asset(b: &mut Bench, name: &str) -> Id {
        let mut file = b"caff".to_vec();
        file.extend_from_slice(&[0, 1, 0, 0]);
        let mut desc = 8000f64.to_be_bytes().to_vec();
        desc.extend_from_slice(b"lpcm");
        for v in [2u32, 4, 1, 2, 16] {
            desc.extend_from_slice(&v.to_be_bytes());
        }
        for (id, body) in [(b"desc", desc), (b"data", [vec![0; 4], vec![0; 4 * 16000]].concat())] {
            file.extend_from_slice(id);
            file.extend_from_slice(&(body.len() as i64).to_be_bytes());
            file.extend_from_slice(&body);
        }
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.string_of(home).unwrap();
        let path = format!("{home}/{name}");
        let host = b.m.fs.resolve(&path).unwrap().host;
        std::fs::write(&host, &file).unwrap();
        let p = b.string(&path);
        let url = b.class_msg("NSURL", "fileURLWithPath:", &[p]);
        b.class_msg("AVURLAsset", "URLAssetWithURL:options:", &[url, NIL])
    }

    #[test]
    fn inserting_an_asset_fills_matching_tracks_and_shifts_later_media() {
        let mut b = Bench::new();
        let asset = caf_asset(&mut b, "clip.caf");
        let c = b.class_msg("AVMutableComposition", "composition", &[]);
        let insert = |b: &mut Bench, at: i64| {
            let mut args = words(secs(0));
            args.extend(words(secs(2)));
            args.push(asset);
            args.extend(words(secs(at)));
            args.push(0);
            b.msg(c, "insertTimeRange:ofAsset:atTime:error:", &args) & 0xff
        };
        assert_eq!(insert(&mut b, 0), 1);
        assert_eq!(insert(&mut b, 0), 1);
        let tracks = b.msg(c, "tracks", &[]);
        assert_eq!(b.msg(tracks, "count", &[]), 1);
        let t = b.msg(tracks, "objectAtIndex:", &[0]);
        let media = b.msg(t, "mediaType", &[]);
        assert_eq!(b.string_of(media).as_deref(), Some("soun"));
        let mut ats: Vec<f64> = comp_track(&mut b.m, t).segments.iter().map(|s| s.at.seconds()).collect();
        ats.sort_by(f64::total_cmp);
        assert_eq!(ats, vec![0.0, 2.0]);
        assert_eq!(track_end(&mut b.m, t).seconds(), 4.0);
        let mut args = words(secs(0));
        args.extend(words(secs(4)));
        args.extend(words(secs(8)));
        b.msg(c, "scaleTimeRange:toDuration:", &args);
        assert_eq!(track_end(&mut b.m, t).seconds(), 8.0);
        let mut gap = words(secs(0));
        gap.extend(words(secs(1)));
        b.msg(c, "insertEmptyTimeRange:", &gap);
        assert_eq!(track_end(&mut b.m, t).seconds(), 9.0);
        b.msg(t, "insertEmptyTimeRange:", &gap);
        assert_eq!(track_end(&mut b.m, t).seconds(), 10.0);
        let none = b.class_msg("AVMutableComposition", "composition", &[]);
        let err = b.alloc(4);
        let mut args = words(secs(0));
        args.extend(words(secs(2)));
        args.push(NIL);
        args.extend(words(secs(0)));
        args.push(err);
        assert_eq!(b.msg(none, "insertTimeRange:ofAsset:atTime:error:", &args) & 0xff, 0);
        assert_ne!(b.read_u32(err), NIL);
    }

    fn settings(b: &mut Bench, pairs: &[(&str, u32)]) -> Id {
        let d = b.class_msg("NSMutableDictionary", "dictionary", &[]);
        for (k, v) in pairs {
            let n = b.class_msg("NSNumber", "numberWithUnsignedInt:", &[*v]);
            let k = b.string(k);
            b.msg(d, "setObject:forKey:", &[n, k]);
        }
        d
    }

    fn writer(b: &mut Bench, name: &str, file_type: &str) -> Id {
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.string_of(home).unwrap();
        let p = b.string(&format!("{home}/{name}"));
        let url = b.class_msg("NSURL", "fileURLWithPath:", &[p]);
        let t = b.string(file_type);
        b.class_msg("AVAssetWriter", "assetWriterWithURL:fileType:error:", &[url, t, 0])
    }

    fn input(b: &mut Bench, media: &str, pairs: &[(&str, u32)]) -> Id {
        let s = settings(b, pairs);
        let media = b.string(media);
        b.class_msg("AVAssetWriterInput", "assetWriterInputWithMediaType:outputSettings:", &[media, s])
    }

    #[test]
    fn writers_accept_inputs_their_container_can_hold() {
        let mut b = Bench::new();
        let aac = [("AVFormatIDKey", AAC), ("AVNumberOfChannelsKey", 2), ("AVSampleRateKey", 44100), ("AVEncoderBitRateKey", 64000)];
        let pcm = [("AVFormatIDKey", LPCM), ("AVNumberOfChannelsKey", 2), ("AVSampleRateKey", 44100), ("AVLinearPCMBitDepthKey", 16)];
        let mp4 = writer(&mut b, "a.mp4", "public.mpeg-4");
        let mov = writer(&mut b, "a.mov", "com.apple.quicktime-movie");
        let audio = input(&mut b, "soun", &aac);
        assert_eq!(b.msg(mp4, "canAddInput:", &[audio]) & 0xff, 1);
        b.msg(audio, "setNaturalSize:", &[320f32.to_bits(), 240f32.to_bits()]);
        let size = crate::uikit::ext::<InputSize>(&mut b.m, audio);
        assert_eq!((size.0, size.1), (320.0, 240.0));
        b.msg(mp4, "addInput:", &[audio]);
        let inputs = b.msg(mp4, "inputs", &[]);
        assert_eq!(b.msg(inputs, "count", &[]), 1);
        let raw = input(&mut b, "soun", &pcm);
        assert_eq!(b.msg(mp4, "canAddInput:", &[raw]) & 0xff, 0);
        assert_eq!(b.msg(mov, "canAddInput:", &[raw]) & 0xff, 1);
        let soun = b.string("soun");
        let good = settings(&mut b, &aac);
        assert_eq!(b.msg(mp4, "canApplyOutputSettings:forMediaType:", &[good, soun]) & 0xff, 1);
        let surround = settings(&mut b, &[("AVFormatIDKey", AAC), ("AVNumberOfChannelsKey", 6), ("AVSampleRateKey", 44100)]);
        assert_eq!(b.msg(mp4, "canApplyOutputSettings:forMediaType:", &[surround, soun]) & 0xff, 0);
    }

    fn host_path(b: &mut Bench, name: &str) -> std::path::PathBuf {
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.string_of(home).unwrap();
        b.m.fs.resolve(&format!("{home}/{name}")).unwrap().host.to_path_buf()
    }

    #[test]
    fn passthrough_and_m4a_inputs_follow_the_container_rules() {
        let mut b = Bench::new();
        let aac = [("AVFormatIDKey", AAC), ("AVNumberOfChannelsKey", 2), ("AVSampleRateKey", 44100), ("AVEncoderBitRateKey", 64000)];
        let m4a = writer(&mut b, "p.m4a", "com.apple.m4a-audio");
        let mp4 = writer(&mut b, "p.mp4", "public.mpeg-4");
        let mov = writer(&mut b, "p.mov", "com.apple.quicktime-movie");
        let soun = b.string("soun");
        let vide = b.string("vide");
        for (w, ok) in [(mov, 1), (mp4, 0), (m4a, 0)] {
            assert_eq!(b.msg(w, "canApplyOutputSettings:forMediaType:", &[NIL, soun]) & 0xff, ok);
            assert_eq!(b.msg(w, "canApplyOutputSettings:forMediaType:", &[NIL, vide]) & 0xff, ok);
        }
        let types = b.msg(m4a, "availableMediaTypes", &[]);
        assert_eq!(b.msg(types, "count", &[]), 1);
        let pass = b.class_msg("AVAssetWriterInput", "assetWriterInputWithMediaType:outputSettings:", &[soun, NIL]);
        assert_eq!(b.msg(pass, "outputSettings", &[]), NIL);
        assert_eq!(b.msg(mp4, "canAddInput:", &[pass]) & 0xff, 0);
        assert_eq!(b.msg(m4a, "canAddInput:", &[pass]) & 0xff, 0);
        assert_eq!(b.msg(mov, "canAddInput:", &[pass]) & 0xff, 1);
        let encoded = input(&mut b, "soun", &aac);
        assert_eq!(b.msg(m4a, "canAddInput:", &[encoded]) & 0xff, 1);
        b.msg(m4a, "addInput:", &[encoded]);
        assert_eq!(b.msg(m4a, "startWriting", &[]) & 0xff, 1);
        b.msg(m4a, "startSessionAtSourceTime:", &words(secs(0)));
        assert_eq!(b.msg(m4a, "finishWriting", &[]) & 0xff, 1);
        let bytes = std::fs::read(host_path(&mut b, "p.m4a")).unwrap();
        assert_eq!(&bytes[4..12], b"ftypM4A ");

        b.msg(mov, "addInput:", &[pass]);
        assert_eq!(b.msg(mov, "startWriting", &[]) & 0xff, 1);
        b.msg(mov, "startSessionAtSourceTime:", &words(secs(0)));
        let f = Asbd::lpcm(8000, 2, 16, false, false);
        let data: Vec<u8> = (0..400i16).flat_map(|v| v.to_le_bytes()).collect();
        let sb = coremedia::new_audio_sample(&mut b.m, f, vec![data], 200, secs(0));
        assert_eq!(b.msg(pass, "appendSampleBuffer:", &[sb]) & 0xff, 1);
        b.msg(pass, "markAsFinished", &[]);
        assert_eq!(b.msg(mov, "finishWriting", &[]) & 0xff, 1);
        let bytes = std::fs::read(host_path(&mut b, "p.mov")).unwrap();
        let tracks = crate::frameworks::movie::parse(&bytes).unwrap();
        assert_eq!(tracks.len(), 1);
        let t = &tracks[0];
        assert_eq!((&t.format, t.channels, t.rate, t.samples.len()), (b"sowt", 2, 8000, 200));
        let s = t.samples[1];
        assert_eq!(&bytes[s.offset as usize..s.offset as usize + 4], &[2, 0, 3, 0]);
    }

    #[test]
    fn pcm_input_is_converted_for_the_encoder() {
        let f = Asbd { rate: 44100.0, format: LPCM, flags: 4 | 8, bytes_per_packet: 4, frames_per_packet: 1, bytes_per_frame: 4, channels: 2, bits: 16 };
        let data: Vec<u8> = [16384i16, -32768, 0, 32767].iter().flat_map(|v| v.to_le_bytes()).collect();
        let s = pcm_samples(&f, &data).unwrap();
        assert_eq!(s, vec![0.5, -1.0, 0.0, 32767.0 / 32768.0]);
        assert_eq!(remix(&[0.25, 0.75], 2, 1), vec![0.5]);
        assert_eq!(remix(&[0.5], 1, 2), vec![0.5, 0.5]);
        let mut r = Resampler::new(22050.0, 44100, 1);
        let out = r.run(&[0.0, 1.0, 0.0, 1.0]);
        assert!(out.len() >= 6 && out.len() <= 8, "{}", out.len());
        assert!(out.iter().all(|x| (0.0..=1.0).contains(x)));
    }

    #[test]
    fn a_truncated_trailing_h264_sample_is_dropped() {
        let codec = Codec::H264 { width: 64, height: 48, bitrate: 200_000, keyframes: 30 };
        let mut enc = new_encoder(&codec).unwrap().unwrap();
        let path = std::env::temp_dir().join(format!("appemulon-truncated-{}.mov", std::process::id()));
        let mut mux = Muxer::create(&path, true).unwrap();
        let (kind, ts) = track_kind(&codec).unwrap();
        let t = mux.add_track(kind, ts);
        let mut last = Vec::new();
        for k in 0..4u8 {
            let bgra: Vec<u8> = (0..64 * 48).flat_map(|i| [(i % 64) as u8 * 4 + k * 9, k * 40, 200, 255]).collect();
            let f = encode_h264(&mut enc, &bgra, 64, 48).unwrap().unwrap();
            if let Some(c) = f.avcc {
                mux.set_kind(t, Kind::H264 { width: 64, height: 48, avcc: c });
            }
            mux.write_sample(t, &f.sample, 3000, 0, f.sync).unwrap();
            last = f.sample;
        }
        let mut cut = vec![0, 0, 0, 9];
        cut.extend_from_slice(&last[4..13]);
        mux.write_sample(t, &cut, 3000, 0, false).unwrap();
        mux.finish(false).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let tracks = crate::frameworks::movie::parse(&bytes).unwrap();
        let mut v = crate::frameworks::movie::Video::new(&tracks[0], &bytes).unwrap();
        let mut rgba = Vec::new();
        let mut frames = 0;
        while v.decode_next(&bytes, &mut rgba).unwrap() {
            frames += 1;
        }
        assert!(frames >= 4, "{frames}");
        assert_eq!(v.shown, v.display.len());
    }

    #[test]
    fn encoded_h264_movie_decodes() {
        let codec = Codec::H264 { width: 64, height: 48, bitrate: 200_000, keyframes: 30 };
        let mut enc = new_encoder(&codec).unwrap().unwrap();
        let path = std::env::temp_dir().join(format!("appemulon-writer-{}.mov", std::process::id()));
        let mut mux = Muxer::create(&path, true).unwrap();
        let (kind, ts) = track_kind(&codec).unwrap();
        let t = mux.add_track(kind, ts);
        for k in 0..4u8 {
            let bgra: Vec<u8> = (0..64 * 48).flat_map(|i| [(i % 64) as u8 * 4, k * 40, 200, 255]).collect();
            let f = encode_h264(&mut enc, &bgra, 64, 48).unwrap().unwrap();
            if let Some(c) = f.avcc {
                mux.set_kind(t, Kind::H264 { width: 64, height: 48, avcc: c });
            }
            assert_eq!(f.sync, k == 0);
            mux.write_sample(t, &f.sample, 3000, 0, f.sync).unwrap();
        }
        mux.finish(false).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let tracks = crate::frameworks::movie::parse(&bytes).unwrap();
        let v = &tracks[0];
        assert_eq!((&v.format, v.width, v.height, v.samples.len()), (b"avc1", 64, 48, 4));
        let mut dec = openh264::decoder::Decoder::new().unwrap();
        let c = &v.config;
        let sps_len = u16::from_be_bytes([c[6], c[7]]) as usize;
        let pps_len = u16::from_be_bytes([c[9 + sps_len], c[10 + sps_len]]) as usize;
        let mut stream = vec![0, 0, 0, 1];
        stream.extend_from_slice(&c[8..8 + sps_len]);
        stream.extend_from_slice(&[0, 0, 0, 1]);
        stream.extend_from_slice(&c[11 + sps_len..11 + sps_len + pps_len]);
        let s = v.samples[0];
        let mut o = s.offset as usize;
        let end = o + s.size as usize;
        while o < end {
            let n = u32::from_be_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as usize;
            stream.extend_from_slice(&[0, 0, 0, 1]);
            stream.extend_from_slice(&bytes[o + 4..o + 4 + n]);
            o += 4 + n;
        }
        let frame = dec.decode(&stream).unwrap();
        assert!(frame.is_some());
    }
}
