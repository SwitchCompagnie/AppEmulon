use super::audiofile::{Asbd, LPCM};
use super::coremedia::{self, CmTime};
use super::movie::Video;
use crate::foundation::dictionary::get_str;
use crate::foundation::number::number_of;
use crate::foundation::string::get_or_constant;
use crate::objc::{self, alloc_object, autorelease, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::sync::Arc;

const STATUS_UNKNOWN: i32 = 0;
const STATUS_READING: i32 = 1;
const STATUS_COMPLETED: i32 = 2;
const STATUS_FAILED: i32 = 3;
const STATUS_CANCELLED: i32 = 4;
const BGRA: u32 = 0x4247_5241;
const FLAG_NON_INTERLEAVED: u32 = 0x20;
const AUDIO_CHUNK: usize = 8192;

#[derive(serde::Serialize, serde::Deserialize)]
struct ReaderData {
    asset: Id,
    outputs: Vec<Id>,
    status: i32,
    error: Id,
    start: CmTime,
    duration: CmTime,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Kind {
    Video,
    Audio,
    Mix,
}

struct VideoLive {
    video: Video,
    media: Arc<super::avplayback::Media>,
    timescale: i32,
    frame: Vec<u8>,
}

crate::unsaveable!(VideoLive, "an asset reader is decoding video");

#[derive(serde::Serialize, serde::Deserialize)]
struct AudioLive {
    frames: Vec<f32>,
    pos: usize,
    first: i64,
    asbd: Asbd,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Live {
    Video(Box<VideoLive>),
    Audio(AudioLive),
}

#[derive(serde::Serialize, serde::Deserialize)]
struct OutputData {
    kind: Kind,
    tracks: Vec<Id>,
    settings: Id,
    reader: Id,
    always_copies: bool,
    audio_mix: Id,
    live: Option<Live>,
    done: bool,
}

fn reader(m: &mut Machine, r: Id) -> &mut ReaderData {
    if m.objc.host::<ReaderData>(r).is_none() {
        m.crash(&format!("AVAssetReader method on {r:#x}, which was not created with -initWithAsset:error:"));
    }
    m.objc.host_mut::<ReaderData>(r).expect("asset reader")
}

fn output(m: &mut Machine, o: Id) -> &mut OutputData {
    if m.objc.host::<OutputData>(o).is_none() {
        m.crash(&format!("AVAssetReaderOutput method on {o:#x}, which was not created with a track"));
    }
    m.objc.host_mut::<OutputData>(o).expect("asset reader output")
}

fn number(m: &mut Machine, d: Id, key: &str) -> Option<f64> {
    if d == NIL {
        return None;
    }
    let v = get_str(m, d, key);
    number_of(m, v).map(|n| n.as_f64())
}

fn av_error(m: &mut Machine, code: i32, desc: &str) -> Id {
    crate::foundation::error::new_error(m, "AVFoundationErrorDomain", code, desc)
}

fn reader_init(m: &mut Machine, this: Id, asset: Id, error: GuestPtr) -> Id {
    let loaded = if asset == NIL { Err("Cannot Open".to_string()) } else { super::avplayback::asset_media(m, asset).map(|_| ()) };
    if let Err(e) = loaded {
        if error != 0 {
            let err = av_error(m, -11828, &e);
            m.mem_mut().write_u32(error, err);
        }
        objc::free_object(m, this);
        return NIL;
    }
    let asset = objc::retain(m, asset);
    let inf = CmTime { value: 0, timescale: 0, flags: coremedia::VALID | coremedia::POSITIVE_INFINITY, epoch: 0 };
    m.objc.set_host(this, ReaderData { asset, outputs: Vec::new(), status: STATUS_UNKNOWN, error: NIL, start: CmTime::new(0, 1), duration: inf });
    this
}

fn reader_with_asset(m: &mut Machine) {
    let (cls, _sel, asset, error): (Class, Sel, Id, GuestPtr) = m.args();
    let o = alloc_object(m, cls);
    let r = reader_init(m, o, asset, error);
    let r = if r == NIL { NIL } else { autorelease(m, r) };
    m.ret_u32(r);
}

fn reader_init_with_asset(m: &mut Machine) {
    let (this, _sel, asset, error): (Id, Sel, Id, GuestPtr) = m.args();
    let r = reader_init(m, this, asset, error);
    m.ret_u32(r);
}

fn reader_asset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = reader(m, this).asset;
    m.ret_u32(r);
}

fn reader_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = reader(m, this).status;
    m.ret_i32(r);
}

fn reader_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = reader(m, this).error;
    m.ret_u32(r);
}

fn reader_outputs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = reader(m, this).outputs.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn reader_time_range(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (start, duration) = {
        let d = reader(m, this);
        (d.start, d.duration)
    };
    start.write(m, dest);
    duration.write(m, dest + 24);
}

fn reader_set_time_range(m: &mut Machine) {
    let this: Id = crate::arg::<u32>(m, 0);
    let w: Vec<u32> = (0..12).map(|i| crate::arg::<u32>(m, 2 + i)).collect();
    if reader(m, this).status != STATUS_UNKNOWN {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVAssetReader setTimeRange:] cannot be called after reading has started");
    }
    let d = reader(m, this);
    d.start = CmTime::from_words(&w[0..6]);
    d.duration = CmTime::from_words(&w[6..12]);
}

fn can_add(m: &mut Machine, r: Id, o: Id) -> bool {
    if reader(m, r).status != STATUS_UNKNOWN || output(m, o).reader != NIL {
        return false;
    }
    let asset = reader(m, r).asset;
    let tracks = output(m, o).tracks.clone();
    tracks.iter().all(|t| msg(m, *t, "asset", &[]) == asset)
}

fn reader_can_add_output(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = o != NIL && can_add(m, this, o);
    m.ret_bool(r);
}

fn reader_add_output(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    if o == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVAssetReader addOutput:] output cannot be nil");
    }
    if reader(m, this).status != STATUS_UNKNOWN {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVAssetReader addOutput:] cannot add a new output after reading has started");
    }
    if !can_add(m, this, o) {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVAssetReader addOutput:] cannot add output");
    }
    let o = objc::retain(m, o);
    output(m, o).reader = this;
    reader(m, this).outputs.push(o);
}

fn seconds(t: &CmTime) -> f64 {
    if t.flags & coremedia::POSITIVE_INFINITY != 0 {
        f64::INFINITY
    } else if t.flags & coremedia::VALID == 0 || t.timescale == 0 {
        0.0
    } else {
        t.value as f64 / t.timescale as f64
    }
}

fn range_seconds(m: &mut Machine, r: Id) -> (f64, f64) {
    let (start, duration) = {
        let d = reader(m, r);
        (d.start, d.duration)
    };
    let s = seconds(&start).max(0.0);
    (s, s + seconds(&duration))
}

fn prepare_video(m: &mut Machine, o: Id, start: f64) -> Result<Live, String> {
    let settings = output(m, o).settings;
    if settings == NIL {
        m.crash("AVAssetReaderTrackOutput for video with nil output settings (compressed samples) is not implemented yet");
    }
    let format = number(m, settings, "PixelFormatType").map(|f| f as u32).unwrap_or(BGRA);
    if format != BGRA {
        m.crash(&format!("AVAssetReaderTrackOutput pixel format '{}' is not implemented yet (only kCVPixelFormatType_32BGRA is)", String::from_utf8_lossy(&format.to_be_bytes())));
    }
    let track = output(m, o).tracks[0];
    let (media, index) = super::avplayback::track_source(m, track).ok_or_else(|| "Cannot Open".to_string())?;
    let t = &media.tracks[index];
    let mut video = Video::new(t, &media.file)?;
    video.seek(start)?;
    let timescale = t.timescale.max(1) as i32;
    Ok(Live::Video(Box::new(VideoLive { video, media: media.clone(), timescale, frame: Vec::new() })))
}

fn resample(frames: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || from == 0 || to == 0 {
        return frames.to_vec();
    }
    let n = frames.len() / 2;
    let out_n = (n as u64 * to as u64 / from as u64) as usize;
    let step = from as f64 / to as f64;
    let mut out = Vec::with_capacity(out_n * 2);
    for i in 0..out_n {
        let p = i as f64 * step;
        let k = p.floor() as usize;
        let f = (p - k as f64) as f32;
        let k1 = (k + 1).min(n.saturating_sub(1));
        for c in 0..2 {
            let a = frames[k * 2 + c];
            let b = frames[k1 * 2 + c];
            out.push(a + (b - a) * f);
        }
    }
    out
}

fn audio_format(m: &mut Machine, settings: Id, kind: Kind, rate: u32, channels: u32) -> Asbd {
    if settings == NIL {
        if kind == Kind::Audio {
            m.crash("AVAssetReaderTrackOutput for audio with nil output settings (compressed samples) is not implemented yet");
        }
        let mut f = Asbd::lpcm(rate, channels, 32, true, false);
        f.flags |= FLAG_NON_INTERLEAVED;
        f.bytes_per_packet = 4;
        f.bytes_per_frame = 4;
        return f;
    }
    let format = number(m, settings, "AVFormatIDKey").map(|f| f as u32).unwrap_or(LPCM);
    if format != LPCM {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** AVAssetReaderOutput cannot decode audio to format '{}', only linear PCM", String::from_utf8_lossy(&format.to_be_bytes())));
    }
    let rate = number(m, settings, "AVSampleRateKey").map(|r| r as u32).unwrap_or(rate);
    let channels = number(m, settings, "AVNumberOfChannelsKey").map(|c| c as u32).unwrap_or(channels);
    if !(1..=2).contains(&channels) {
        m.crash(&format!("AVAssetReaderOutput decoding audio to {channels} channels is not implemented yet (1 and 2 are)"));
    }
    let bits = number(m, settings, "AVLinearPCMBitDepthKey").map(|b| b as u32).unwrap_or(16);
    let float = number(m, settings, "AVLinearPCMIsFloatKey").unwrap_or(0.0) != 0.0;
    let big = number(m, settings, "AVLinearPCMIsBigEndianKey").unwrap_or(0.0) != 0.0;
    let planar = number(m, settings, "AVLinearPCMIsNonInterleaved").unwrap_or(0.0) != 0.0;
    let supported = if float { bits == 32 || bits == 64 } else { matches!(bits, 8 | 16 | 24 | 32) };
    if !supported {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** AVAssetReaderOutput cannot decode audio to {bits}-bit{} linear PCM", if float { " float" } else { "" }));
    }
    let mut f = Asbd::lpcm(rate, channels, bits, float, big);
    if planar {
        f.flags |= FLAG_NON_INTERLEAVED;
        f.bytes_per_packet = bits / 8;
        f.bytes_per_frame = bits / 8;
    }
    f
}

fn prepare_audio(m: &mut Machine, o: Id, start: f64, end: f64) -> Result<Live, String> {
    let (kind, tracks, settings, mix) = {
        let d = output(m, o);
        (d.kind, d.tracks.clone(), d.settings, d.audio_mix)
    };
    let mut sounds = Vec::new();
    for t in &tracks {
        let (media, index) = super::avplayback::track_source(m, *t).ok_or_else(|| "Cannot Open".to_string())?;
        let s = super::avplayback::track_sound(&media, index)?;
        let volume = if kind == Kind::Mix { super::avplayback::track_volume(m, mix, *t) } else { super::avplayback::Envelope::default() };
        sounds.push((s, volume));
    }
    let source_rate = sounds.first().map(|(s, _)| s.rate).unwrap_or(44100);
    let source_channels = if sounds.iter().all(|(s, _)| s.mono) { 1 } else { 2 };
    let asbd = audio_format(m, settings, kind, source_rate, source_channels);
    let rate = asbd.rate as u32;
    let mut frames: Vec<f32> = Vec::new();
    for (s, volume) in sounds {
        let r = resample(&s.frames, s.rate, rate);
        if frames.len() < r.len() {
            frames.resize(r.len(), 0.0);
        }
        for (k, (d, x)) in frames.iter_mut().zip(r.iter()).enumerate() {
            *d += x * volume.at((k / 2) as f64 / rate as f64);
        }
    }
    let total = frames.len() / 2;
    let first = ((start * rate as f64).round() as usize).min(total);
    let last = if end.is_finite() { ((end * rate as f64).round() as usize).clamp(first, total) } else { total };
    let frames = frames[first * 2..last * 2].to_vec();
    Ok(Live::Audio(AudioLive { frames, pos: 0, first: first as i64, asbd }))
}

fn encode(f: &Asbd, frames: &[f32]) -> Vec<Vec<u8>> {
    let channels = f.channels.max(1) as usize;
    let width = (f.bits / 8) as usize;
    let float = f.flags & 1 != 0;
    let big = f.flags & 2 != 0;
    let planar = f.flags & FLAG_NON_INTERLEAVED != 0;
    let n = frames.len() / 2;
    let sample = |v: f32, out: &mut Vec<u8>| {
        let v = v.clamp(-1.0, 1.0);
        let mut b: Vec<u8> = match (float, width) {
            (true, 8) => (v as f64).to_le_bytes().to_vec(),
            (true, _) => v.to_le_bytes().to_vec(),
            (false, 1) => vec![((v * 127.0).round() as i32 + 128) as u8],
            (false, 2) => ((v * 32767.0).round() as i16).to_le_bytes().to_vec(),
            (false, 3) => ((v * 8_388_607.0).round() as i32).to_le_bytes()[0..3].to_vec(),
            (false, _) => ((v as f64 * 2_147_483_647.0).round() as i32).to_le_bytes().to_vec(),
        };
        if big {
            b.reverse();
        }
        out.extend_from_slice(&b);
    };
    let value = |i: usize, c: usize| -> f32 {
        if channels == 1 {
            (frames[i * 2] + frames[i * 2 + 1]) * 0.5
        } else {
            frames[i * 2 + c]
        }
    };
    if planar {
        (0..channels)
            .map(|c| {
                let mut out = Vec::with_capacity(n * width);
                for i in 0..n {
                    sample(value(i, c), &mut out);
                }
                out
            })
            .collect()
    } else {
        let mut out = Vec::with_capacity(n * width * channels);
        for i in 0..n {
            for c in 0..channels {
                sample(value(i, c), &mut out);
            }
        }
        vec![out]
    }
}

fn fail(m: &mut Machine, r: Id, e: &str) {
    let err = av_error(m, -11800, e);
    let err = objc::retain(m, err);
    let d = reader(m, r);
    d.status = STATUS_FAILED;
    let old = std::mem::replace(&mut d.error, err);
    objc::release(m, old);
}

fn reader_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if reader(m, this).status != STATUS_UNKNOWN {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetReader startReading] cannot be called again after reading has already started");
    }
    let (start, end) = range_seconds(m, this);
    let outputs = reader(m, this).outputs.clone();
    for o in outputs {
        let live = match output(m, o).kind {
            Kind::Video => prepare_video(m, o, start),
            Kind::Audio | Kind::Mix => prepare_audio(m, o, start, end),
        };
        match live {
            Ok(l) => output(m, o).live = Some(l),
            Err(e) => {
                fail(m, this, &e);
                m.ret_bool(false);
                return;
            }
        }
    }
    reader(m, this).status = STATUS_READING;
    m.ret_bool(true);
}

fn reader_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let outputs = reader(m, this).outputs.clone();
    for o in outputs {
        let d = output(m, o);
        d.live = None;
        d.done = true;
    }
    let d = reader(m, this);
    if d.status == STATUS_UNKNOWN || d.status == STATUS_READING {
        d.status = STATUS_CANCELLED;
    }
}

fn reader_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((asset, outputs, error)) = m.objc.host::<ReaderData>(this).map(|d| (d.asset, d.outputs.clone(), d.error)) {
        for o in &outputs {
            if let Some(d) = m.objc.host_mut::<OutputData>(*o) {
                d.live = None;
            }
        }
        crate::foundation::util::release_all(m, &outputs);
        objc::release(m, asset);
        objc::release(m, error);
    }
    objc::free_object(m, this);
}

fn next_video(m: &mut Machine, o: Id, start: f64, end: f64) -> Result<Id, String> {
    let Some(Live::Video(mut v)) = output(m, o).live.take() else { return Ok(NIL) };
    let r = loop {
        let at = v.video.display.get(v.video.shown).copied();
        let Some(at) = at else { break Ok(None) };
        if at >= end {
            break Ok(None);
        }
        match v.video.decode_next(&v.media.file, &mut v.frame) {
            Ok(true) if at + 1e-6 >= start => break Ok(Some(at)),
            Ok(true) => continue,
            Ok(false) => break Ok(None),
            Err(e) => break Err(e),
        }
    };
    let result = match r {
        Ok(Some(at)) => {
            let (w, h) = (v.video.width, v.video.height);
            let mut bgra = v.frame.clone();
            for px in bgra.as_chunks_mut::<4>().0.iter_mut() {
                px.swap(0, 2);
            }
            let pb = super::capture::new_pixel_buffer(m, &bgra, w, h);
            let pts = CmTime::new((at * v.timescale as f64).round() as i64, v.timescale);
            let sb = coremedia::new_image_sample(m, pb, pts);
            objc::release(m, pb);
            Ok(sb)
        }
        Ok(None) => Ok(NIL),
        Err(e) => Err(e),
    };
    output(m, o).live = Some(Live::Video(v));
    result
}

fn next_audio(m: &mut Machine, o: Id) -> Id {
    let Some(Live::Audio(a)) = output(m, o).live.as_mut() else { return NIL };
    let total = a.frames.len() / 2;
    if a.pos >= total {
        return NIL;
    }
    let n = (total - a.pos).min(AUDIO_CHUNK);
    let chunk = a.frames[a.pos * 2..(a.pos + n) * 2].to_vec();
    let pts = CmTime::new(a.first + a.pos as i64, (a.asbd.rate as i32).max(1));
    a.pos += n;
    let asbd = a.asbd;
    let buffers = encode(&asbd, &chunk);
    coremedia::new_audio_sample(m, asbd, buffers, n as u32, pts)
}

fn output_copy_next(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output(m, this).reader;
    if r == NIL || reader(m, r).status == STATUS_UNKNOWN {
        objc::raise_exception(m, "NSInternalInconsistencyException", "*** -[AVAssetReaderOutput copyNextSampleBuffer] cannot copy next sample buffer before adding this output to an instance of AVAssetReader (using -addOutput:) and calling -startReading on that asset reader");
    }
    if reader(m, r).status != STATUS_READING || output(m, this).done {
        m.ret_u32(NIL);
        return;
    }
    let (start, end) = range_seconds(m, r);
    let sb = match output(m, this).kind {
        Kind::Video => match next_video(m, this, start, end) {
            Ok(sb) => sb,
            Err(e) => {
                fail(m, r, &e);
                NIL
            }
        },
        Kind::Audio | Kind::Mix => next_audio(m, this),
    };
    if sb == NIL {
        let d = output(m, this);
        d.done = true;
        d.live = None;
        let outputs = reader(m, r).outputs.clone();
        let all = outputs.iter().all(|o| m.objc.host::<OutputData>(*o).is_some_and(|d| d.done));
        if all && reader(m, r).status == STATUS_READING {
            reader(m, r).status = STATUS_COMPLETED;
        }
    }
    m.ret_u32(sb);
}

fn output_init(m: &mut Machine, this: Id, kind: Kind, tracks: Vec<Id>, settings: Id) -> Id {
    if tracks.is_empty() || tracks.contains(&NIL) {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** AVAssetReaderOutput: track cannot be nil");
    }
    for t in &tracks {
        objc::retain(m, *t);
    }
    let settings = if settings == NIL { NIL } else { msg(m, settings, "copy", &[]) };
    m.objc.set_host(this, OutputData { kind, tracks, settings, reader: NIL, always_copies: true, audio_mix: NIL, live: None, done: false });
    this
}

fn track_kind(m: &mut Machine, track: Id) -> Kind {
    let t = if track == NIL { NIL } else { msg(m, track, "mediaType", &[]) };
    let ty = if t == NIL { String::new() } else { crate::foundation::string::to_rust(m, t) };
    match ty.as_str() {
        "vide" => Kind::Video,
        "soun" => Kind::Audio,
        other => objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** AVAssetReaderTrackOutput: media type {other} is not supported")),
    }
}

fn track_output_with_track(m: &mut Machine) {
    let (cls, _sel, track, settings): (Class, Sel, Id, Id) = m.args();
    let kind = track_kind(m, track);
    let o = alloc_object(m, cls);
    let o = output_init(m, o, kind, vec![track], settings);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn track_output_init(m: &mut Machine) {
    let (this, _sel, track, settings): (Id, Sel, Id, Id) = m.args();
    let kind = track_kind(m, track);
    let r = output_init(m, this, kind, vec![track], settings);
    m.ret_u32(r);
}

fn mix_output_with_tracks(m: &mut Machine) {
    let (cls, _sel, tracks, settings): (Class, Sel, Id, Id) = m.args();
    let list = if tracks == NIL { Vec::new() } else { crate::foundation::array::items_of(m, tracks) };
    let o = alloc_object(m, cls);
    let o = output_init(m, o, Kind::Mix, list, settings);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn mix_output_init(m: &mut Machine) {
    let (this, _sel, tracks, settings): (Id, Sel, Id, Id) = m.args();
    let list = if tracks == NIL { Vec::new() } else { crate::foundation::array::items_of(m, tracks) };
    let r = output_init(m, this, Kind::Mix, list, settings);
    m.ret_u32(r);
}

fn output_media_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let ty = if output(m, this).kind == Kind::Video { "vide" } else { "soun" };
    let r = get_or_constant(m, ty);
    m.ret_u32(r);
}

fn output_track(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output(m, this).tracks[0];
    m.ret_u32(r);
}

fn output_tracks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = output(m, this).tracks.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn output_settings(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output(m, this).settings;
    m.ret_u32(r);
}

fn output_always_copies(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output(m, this).always_copies;
    m.ret_bool(r);
}

fn output_set_always_copies(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    output(m, this).always_copies = v;
}

fn output_audio_mix(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output(m, this).audio_mix;
    m.ret_u32(r);
}

fn output_set_audio_mix(m: &mut Machine) {
    let (this, _sel, mix): (Id, Sel, Id) = m.args();
    let r = output(m, this).reader;
    if r != NIL && m.objc.host::<ReaderData>(r).is_some_and(|d| d.status != STATUS_UNKNOWN) {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVAssetReaderAudioMixOutput setAudioMix:] cannot be called after reading has started");
    }
    let mix = if mix == NIL { NIL } else { msg(m, mix, "copy", &[]) };
    let old = std::mem::replace(&mut output(m, this).audio_mix, mix);
    objc::release(m, old);
}

fn output_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<OutputData>(this) {
        d.live = None;
        let (tracks, settings, mix) = (std::mem::take(&mut d.tracks), d.settings, d.audio_mix);
        crate::foundation::util::release_all(m, &tracks);
        objc::release(m, settings);
        objc::release(m, mix);
    }
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVAssetReader",
        superclass: Some("NSObject"),
        class_methods: &[("assetReaderWithAsset:error:", reader_with_asset)],
        instance_methods: &[
            ("initWithAsset:error:", reader_init_with_asset),
            ("asset", reader_asset),
            ("status", reader_status),
            ("error", reader_error),
            ("outputs", reader_outputs),
            ("timeRange", reader_time_range),
            ("setTimeRange:", reader_set_time_range),
            ("canAddOutput:", reader_can_add_output),
            ("addOutput:", reader_add_output),
            ("startReading", reader_start),
            ("cancelReading", reader_cancel),
            ("dealloc", reader_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAssetReaderOutput",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("mediaType", output_media_type),
            ("copyNextSampleBuffer", output_copy_next),
            ("alwaysCopiesSampleData", output_always_copies),
            ("setAlwaysCopiesSampleData:", output_set_always_copies),
            ("dealloc", output_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAssetReaderTrackOutput",
        superclass: Some("AVAssetReaderOutput"),
        class_methods: &[("assetReaderTrackOutputWithTrack:outputSettings:", track_output_with_track)],
        instance_methods: &[("initWithTrack:outputSettings:", track_output_init), ("track", output_track), ("outputSettings", output_settings)],
    },
    ClassTemplate {
        name: "AVAssetReaderAudioMixOutput",
        superclass: Some("AVAssetReaderOutput"),
        class_methods: &[("assetReaderAudioMixOutputWithAudioTracks:audioSettings:", mix_output_with_tracks)],
        instance_methods: &[
            ("initWithAudioTracks:audioSettings:", mix_output_init),
            ("audioTracks", output_tracks),
            ("audioSettings", output_settings),
            ("audioMix", output_audio_mix),
            ("setAudioMix:", output_set_audio_mix),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_halves_frame_count() {
        let frames: Vec<f32> = (0..8).flat_map(|i| [i as f32, -(i as f32)]).collect();
        let r = resample(&frames, 44100, 22050);
        assert_eq!(r.len(), 8);
        assert_eq!(r[2], 2.0);
        assert_eq!(r[3], -2.0);
    }

    #[test]
    fn encode_interleaved_and_planar_pcm() {
        let frames = [0.5f32, -0.5, 1.0, 0.0];
        let f = Asbd::lpcm(44100, 2, 16, false, false);
        let b = encode(&f, &frames);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0], vec![0x00u8, 0x40, 0x00, 0xc0, 0xff, 0x7f, 0x00, 0x00]);
        let mut p = Asbd::lpcm(44100, 2, 32, true, false);
        p.flags |= FLAG_NON_INTERLEAVED;
        let b = encode(&p, &frames);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0], [0.5f32.to_le_bytes(), 1.0f32.to_le_bytes()].concat());
        let mono = Asbd::lpcm(44100, 1, 16, false, true);
        assert_eq!(encode(&mono, &frames)[0], vec![0x00, 0x00, 0x40, 0x00]);
    }
}
