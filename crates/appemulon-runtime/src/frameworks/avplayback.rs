use super::coremedia::{self, CmTime};
use super::movie::{self, Track, Video};
use crate::foundation::string::get_or_constant;
use crate::objc::{self, alloc_object, autorelease, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::sync::Arc;

const TIMESCALE: i32 = 600;
const STATUS_UNKNOWN: i32 = 0;
const STATUS_READY: i32 = 1;
const STATUS_FAILED: i32 = 2;
const KEY_LOADING: i32 = 1;
const KEY_LOADED: i32 = 2;
const KEY_FAILED: i32 = 3;
const KEY_CANCELLED: i32 = 4;
const BGRA: u32 = 0x4247_5241;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Media {
    pub file: Arc<Vec<u8>>,
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub decoded: Option<Arc<super::mixer::Sound>>,
}

const DECODED: [u8; 4] = *b"lpcm";
const DECODED_CHUNK: usize = 1024;

fn decoded_media(file: Vec<u8>, ext: &str) -> Result<Media, String> {
    let sound = super::mixer::decode(file.clone(), ext)?;
    let frames = sound.frames.len() / 2;
    if frames == 0 {
        return Err("Cannot Open".into());
    }
    let samples = (0..frames.div_ceil(DECODED_CHUNK))
        .map(|i| movie::Sample { offset: 0, size: 0, dts: (i * DECODED_CHUNK) as i64, cts: (i * DECODED_CHUNK) as i64, sync: true })
        .collect();
    let track = Track {
        handler: *b"soun",
        format: DECODED,
        timescale: sound.rate.max(1),
        samples,
        channels: if sound.mono { 1 } else { 2 },
        rate: sound.rate,
        movie_timescale: sound.rate.max(1),
        sample_bits: 32,
        ..Track::default()
    };
    Ok(Media { file: Arc::new(file), tracks: vec![track], decoded: Some(Arc::new(sound)) })
}

pub fn track_sound(media: &Media, index: usize) -> Result<Arc<super::mixer::Sound>, String> {
    let t = &media.tracks[index];
    match &media.decoded {
        Some(s) if t.format == DECODED => Ok(s.clone()),
        _ => movie::decode_audio(t, &media.file).map(Arc::new),
    }
}

pub fn asset_media(m: &mut Machine, a: Id) -> Result<Arc<Media>, String> {
    load_asset(m, a)
}

pub fn track_volume(m: &mut Machine, mix: Id, track: Id) -> Envelope {
    if mix == NIL {
        return Envelope::default();
    }
    let id = m.objc.host::<TrackData>(track).map(|d| d.index as i32 + 1).unwrap_or(0);
    let params = m.objc.host::<MixData>(mix).map(|d| d.params).unwrap_or(NIL);
    let list = if params == NIL { Vec::new() } else { crate::foundation::array::items_of(m, params) };
    list.iter().filter_map(|p| m.objc.host::<MixParamsData>(*p)).find(|d| d.track_id == id).map(|d| Envelope(d.ramps.clone())).unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VolumeRamp {
    start: f32,
    end: f32,
    from: CmTime,
    duration: CmTime,
}

impl VolumeRamp {
    fn until(&self) -> CmTime {
        coremedia::add(self.from, self.duration, false)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Envelope(Vec<VolumeRamp>);

impl Envelope {
    pub fn at(&self, t: f64) -> f32 {
        let mut v = 1.0;
        for r in &self.0 {
            let s = r.from.seconds();
            if t < s {
                break;
            }
            let d = r.duration.seconds();
            if t < s + d {
                return r.start + (r.end - r.start) * ((t - s) / d) as f32;
            }
            v = r.end;
        }
        v
    }

    fn ramp_for(&self, t: CmTime) -> Option<VolumeRamp> {
        let mut previous: Option<&VolumeRamp> = None;
        for r in &self.0 {
            if t.compare(&r.from).is_lt() {
                let (volume, from) = previous.map(|p| (p.end, p.until())).unwrap_or((1.0, CmTime::new(0, r.from.timescale.max(1))));
                return Some(VolumeRamp { start: volume, end: volume, from, duration: coremedia::add(r.from, from, true) });
            }
            if t.compare(&r.until()).is_lt() {
                return Some(*r);
            }
            previous = Some(r);
        }
        None
    }

    fn insert(&mut self, r: VolumeRamp) {
        self.0.retain(|x| x.from.compare(&r.from).is_ne());
        let at = self.0.iter().position(|x| x.from.compare(&r.from).is_gt()).unwrap_or(self.0.len());
        self.0.insert(at, r);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AssetData {
    url: Id,
    media: Option<Result<Arc<Media>, String>>,
    tracks: Vec<Id>,
    #[serde(default)]
    loader: Id,
    #[serde(default)]
    waiters: Vec<GuestPtr>,
    #[serde(default)]
    cancelled: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TrackData {
    asset: Id,
    index: usize,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ItemData {
    asset: Id,
    status: i32,
    loaded_status: i32,
    status_pending: bool,
    error: Id,
    outputs: Vec<Id>,
    video: Option<Video>,
    voice: Option<u64>,
    audio_rate: f64,
    duration: f64,
    position: f64,
    anchor: f64,
    rate: f64,
    frame: Vec<u8>,
    frame_time: f64,
    frame_seq: u64,
    prepared: bool,
    end_sent: bool,
    audio_mix: Id,
    player_gain: f32,
    #[serde(default)]
    tracks: Vec<Id>,
    #[serde(default)]
    tap: Option<TapStream>,
    #[serde(default)]
    pitch_algorithm: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TapStream {
    tap: Id,
    stream: u64,
    pos: f64,
    rate: u32,
    abl: GuestPtr,
    data: [GuestPtr; 2],
    out: GuestPtr,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TapData {
    client_info: GuestPtr,
    finalize: GuestPtr,
    prepare: GuestPtr,
    unprepare: GuestPtr,
    process: GuestPtr,
    storage: GuestPtr,
    prepared: bool,
}

#[derive(Default)]
pub struct TapSource {
    tap: Id,
    sound: Option<Arc<super::mixer::Sound>>,
    pos: f64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ItemTrackData {
    item: Id,
    asset_track: Id,
    enabled: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MixData {
    params: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MixParamsData {
    track_id: i32,
    #[serde(default)]
    ramps: Vec<VolumeRamp>,
    #[serde(default)]
    tap: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TimeObserver {
    token: Id,
    interval: f64,
    block: GuestPtr,
    last: f64,
    #[serde(default)]
    boundaries: Vec<f64>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PlayerData {
    item: Id,
    rate: f32,
    status: i32,
    status_pending: bool,
    volume: f32,
    muted: bool,
    action_at_end: i32,
    observers: Vec<TimeObserver>,
    #[serde(default = "external_default")]
    allows_external: bool,
    #[serde(default = "external_default")]
    waits_to_minimize_stalling: bool,
    #[serde(default)]
    external_while_screen_active: bool,
    #[serde(default)]
    prerolls: Vec<GuestPtr>,
}

fn external_default() -> bool {
    true
}

#[derive(serde::Serialize, serde::Deserialize)]
struct OutputData {
    item: Id,
    last_seq: u64,
    delegate: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TextureData {
    name: u32,
    target: u32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PlayerLayerData {
    player: Id,
    gravity: Id,
    last_seq: u64,
    last_item: Id,
    ready: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    players: Vec<Id>,
    pending_items: Vec<Id>,
    #[serde(default)]
    layers: Vec<Id>,
    #[serde(skip)]
    tap_source: TapSource,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct GeneratorData {
    asset: Id,
    applies_transform: bool,
    max_size: (f32, f32),
    tolerance_before: f64,
    tolerance_after: f64,
}

fn time_bytes(secs: f64, timescale: i32) -> [u8; 24] {
    let mut b = [0u8; 24];
    if secs.is_nan() {
        return b;
    }
    let (value, flags) = if secs == f64::INFINITY {
        (0i64, 1u32 | 4)
    } else if secs == f64::NEG_INFINITY {
        (0i64, 1u32 | 8)
    } else {
        ((secs * timescale as f64).round() as i64, 1u32)
    };
    b[0..8].copy_from_slice(&value.to_le_bytes());
    b[8..12].copy_from_slice(&timescale.to_le_bytes());
    b[12..16].copy_from_slice(&flags.to_le_bytes());
    b
}

fn write_time(m: &mut Machine, dest: GuestPtr, secs: f64) {
    if dest != 0 {
        let b = time_bytes(secs, TIMESCALE);
        m.mem_mut().write_bytes(dest, &b);
    }
}

fn seconds_of(value: i64, timescale: i32, flags: u32) -> f64 {
    if flags & 1 == 0 {
        f64::NAN
    } else if flags & 4 != 0 {
        f64::INFINITY
    } else if flags & 8 != 0 {
        f64::NEG_INFINITY
    } else if flags & 0x10 != 0 || timescale == 0 {
        f64::NAN
    } else {
        value as f64 / timescale as f64
    }
}

fn host_file(m: &mut Machine, url: Id) -> Result<Vec<u8>, String> {
    if url == NIL {
        return Err("The requested URL was not found on this server.".into());
    }
    let is_file = msg(m, url, "isFileURL", &[]) & 0xff != 0;
    if !is_file {
        return Err("The Internet connection appears to be offline.".into());
    }
    let p = msg(m, url, "path", &[]);
    let path = if p == NIL { String::new() } else { crate::foundation::string::to_rust(m, p) };
    let host = m.fs.resolve(&path).map(|h| h.host).ok_or_else(|| "The requested URL was not found on this server.".to_string())?;
    std::fs::read(&host).map_err(|_| "The requested URL was not found on this server.".to_string())
}

fn asset_data(m: &mut Machine, a: Id) -> &mut AssetData {
    if m.objc.host::<AssetData>(a).is_none() {
        m.objc.set_host(a, AssetData { url: NIL, media: None, tracks: Vec::new(), loader: NIL, waiters: Vec::new(), cancelled: false });
    }
    m.objc.host_mut::<AssetData>(a).expect("asset")
}

const LOADING: &str = "The resource loader delegate has not finished loading the media";

fn delegated_file(m: &mut Machine, a: Id, url: Id) -> Option<Result<Vec<u8>, String>> {
    let loader = asset_data(m, a).loader;
    if loader == NIL || url == NIL {
        return None;
    }
    let scheme = msg(m, url, "scheme", &[]);
    let scheme = if scheme == NIL { String::new() } else { crate::foundation::string::to_rust(m, scheme) };
    if !super::resourceloader::handles_scheme(&scheme) {
        return None;
    }
    match super::resourceloader::fetch(m, loader, url) {
        super::resourceloader::Fetch::Unhandled => None,
        super::resourceloader::Fetch::Pending => Some(Err(LOADING.into())),
        super::resourceloader::Fetch::Done(r) => Some(r),
    }
}

fn load_asset(m: &mut Machine, a: Id) -> Result<Arc<Media>, String> {
    if let Some(r) = asset_data(m, a).media.clone() {
        return r;
    }
    let url = asset_data(m, a).url;
    let ext = if url == NIL {
        String::new()
    } else {
        let e = msg(m, url, "pathExtension", &[]);
        if e == NIL { String::new() } else { crate::foundation::string::to_rust(m, e).to_ascii_lowercase() }
    };
    let file = match delegated_file(m, a, url) {
        Some(Err(e)) if e == LOADING => return Err(e),
        Some(r) => r,
        None => host_file(m, url),
    };
    let r = file.and_then(|file| match movie::parse(&file) {
        Ok(tracks) if !tracks.is_empty() => Ok(Arc::new(Media { file: Arc::new(file), tracks, decoded: None })),
        _ => decoded_media(file, &ext).map(Arc::new).map_err(|_| "Cannot Open".to_string()),
    });
    if let Ok(media) = &r {
        let cls = objc::class_named(m, "AVAssetTrack");
        let mut objs = Vec::new();
        for (index, t) in media.tracks.iter().enumerate() {
            if &t.handler == b"vide" || &t.handler == b"soun" {
                let o = alloc_object(m, cls);
                m.objc.set_host(o, TrackData { asset: a, index });
                objs.push(o);
            }
        }
        asset_data(m, a).tracks = objs;
    }
    asset_data(m, a).media = Some(r.clone());
    r
}

fn asset_loading(m: &mut Machine, a: Id) -> bool {
    let _ = load_asset(m, a);
    asset_data(m, a).media.is_none()
}

pub fn resource_loaded(m: &mut Machine, a: Id) {
    let _ = load_asset(m, a);
    let waiters = std::mem::take(&mut asset_data(m, a).waiters);
    for w in waiters {
        crate::foundation::runloop::call_block_later(m, w, &[]);
        crate::libc::blocks::release_block(m, w);
    }
}

fn asset_resource_loader(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if asset_data(m, this).loader == NIL {
        let l = super::resourceloader::new_loader(m, this);
        asset_data(m, this).loader = l;
    }
    let r = asset_data(m, this).loader;
    m.ret_u32(r);
}

pub fn track_source(m: &mut Machine, t: Id) -> Option<(Arc<Media>, usize)> {
    let asset = m.objc.host::<TrackData>(t).map(|d| d.asset)?;
    let media = load_asset(m, asset).ok()?;
    let index = m.objc.host::<TrackData>(t).map(|d| d.index)?;
    Some((media, index))
}

pub fn track_duration(t: &Track) -> f64 {
    let ts = t.timescale.max(1) as f64;
    let lo = t.samples.iter().map(|s| s.cts).min().unwrap_or(0);
    let hi = t.samples.iter().map(|s| s.cts).max().unwrap_or(0);
    let n = t.samples.len().max(1) as f64;
    let span = (hi - lo) as f64 / ts;
    span + span / (n - 1.0).max(1.0)
}

fn media_duration(media: &Media) -> f64 {
    media.tracks.iter().filter(|t| !t.samples.is_empty()).map(track_duration).fold(0.0, f64::max)
}

fn asset_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let a = alloc_object(m, cls);
    let url = objc::retain(m, url);
    asset_data(m, a).url = url;
    let r = autorelease(m, a);
    m.ret_u32(r);
}

fn url_asset_with_url(m: &mut Machine) {
    let (cls, _sel, url, _opts): (Class, Sel, Id, Id) = m.args();
    let a = alloc_object(m, cls);
    let url = objc::retain(m, url);
    asset_data(m, a).url = url;
    let r = autorelease(m, a);
    m.ret_u32(r);
}

fn asset_init_with_url(m: &mut Machine) {
    let (this, _sel, url, _opts): (Id, Sel, Id, Id) = m.args();
    let url = objc::retain(m, url);
    asset_data(m, this).url = url;
    m.ret_u32(this);
}

fn asset_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = asset_data(m, this).url;
    m.ret_u32(r);
}

fn asset_load_values(m: &mut Machine) {
    let (this, _sel, _keys, handler): (Id, Sel, Id, GuestPtr) = m.args();
    asset_data(m, this).cancelled = false;
    if asset_loading(m, this) && handler != 0 {
        let b = crate::libc::blocks::copy_block(m, handler);
        asset_data(m, this).waiters.push(b);
        return;
    }
    crate::foundation::runloop::call_block_later(m, handler, &[]);
}

fn asset_cancel_loading(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if !asset_loading(m, this) {
        return;
    }
    let d = asset_data(m, this);
    d.cancelled = true;
    let waiters = std::mem::take(&mut d.waiters);
    for w in waiters {
        crate::foundation::runloop::call_block_later(m, w, &[]);
        crate::libc::blocks::release_block(m, w);
    }
}

fn asset_status_of_value(m: &mut Machine) {
    let (this, _sel, _key, err): (Id, Sel, Id, GuestPtr) = m.args();
    if asset_loading(m, this) {
        let r = if asset_data(m, this).cancelled { KEY_CANCELLED } else { KEY_LOADING };
        m.ret_i32(r);
        return;
    }
    match load_asset(m, this) {
        Ok(_) => m.ret_i32(KEY_LOADED),
        Err(e) => {
            if err != 0 {
                let ne = crate::foundation::error::new_error(m, "AVFoundationErrorDomain", -11800, &e);
                let ne = autorelease(m, ne);
                m.mem_mut().write_u32(err, ne);
            }
            m.ret_i32(KEY_FAILED);
        }
    }
}

fn asset_duration(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let d = load_asset(m, this).map(|media| media_duration(&media)).unwrap_or(0.0);
    write_time(m, dest, d);
}

fn asset_tracks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let _ = load_asset(m, this);
    let list = asset_data(m, this).tracks.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn track_handler(m: &mut Machine, t: Id) -> Option<([u8; 4], Arc<Media>, usize)> {
    let (asset, index) = m.objc.host::<TrackData>(t).map(|d| (d.asset, d.index))?;
    let media = asset_data(m, asset).media.clone()?.ok()?;
    Some((media.tracks[index].handler, media, index))
}

fn asset_tracks_with_type(m: &mut Machine) {
    let (this, _sel, ty): (Id, Sel, Id) = m.args();
    let want = crate::foundation::string::to_rust(m, ty);
    let _ = load_asset(m, this);
    let list = asset_data(m, this).tracks.clone();
    let mut out = Vec::new();
    for t in list {
        if track_handler(m, t).is_some_and(|(h, _, _)| h == want.as_bytes()) {
            out.push(t);
        }
    }
    let r = crate::foundation::array::new_array_autoreleased(m, &out);
    m.ret_u32(r);
}

fn asset_playable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = load_asset(m, this).is_ok();
    m.ret_bool(r);
}

fn asset_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((url, tracks, loader, waiters)) = m.objc.host::<AssetData>(this).map(|d| (d.url, d.tracks.clone(), d.loader, d.waiters.clone())) {
        objc::release(m, url);
        for t in tracks {
            objc::release(m, t);
        }
        objc::release(m, loader);
        for w in waiters {
            crate::libc::blocks::release_block(m, w);
        }
    }
    objc::free_object(m, this);
}

const AUDIOVISUAL_MIME_TYPES: &[&str] = &[
    "video/mp4",
    "video/quicktime",
    "video/x-m4v",
    "video/3gpp",
    "video/3gpp2",
    "audio/mp4",
    "audio/x-m4a",
    "audio/aac",
    "audio/x-aac",
    "audio/mpeg",
    "audio/mp3",
    "audio/mpeg3",
    "audio/x-mp3",
    "audio/x-mpeg",
    "audio/wav",
    "audio/x-wav",
    "audio/wave",
    "audio/aiff",
    "audio/x-aiff",
    "audio/x-caf",
    "audio/3gpp",
    "audio/3gpp2",
];

fn codec_playable(codec: &str) -> bool {
    let c = codec.trim().trim_matches(|ch| ch == '"' || ch == '\'').to_ascii_lowercase();
    let mut parts = c.split('.');
    match parts.next().unwrap_or("") {
        "avc1" | "mp4v" => true,
        "mp4a" => match parts.next() {
            None => true,
            Some("40") => matches!(parts.next(), None | Some("2")),
            Some(_) => false,
        },
        _ => false,
    }
}

pub fn extended_mime_playable(t: &str) -> bool {
    let mut parts = t.split(';');
    let base = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    if !AUDIOVISUAL_MIME_TYPES.contains(&base.as_str()) {
        return false;
    }
    for p in parts {
        let Some((k, v)) = p.split_once('=') else { continue };
        if k.trim().eq_ignore_ascii_case("codecs") && !v.split(',').all(codec_playable) {
            return false;
        }
    }
    true
}

fn is_playable_extended_mime(m: &mut Machine) {
    let (_cls, _sel, t): (Class, Sel, Id) = m.args();
    let r = t != NIL && {
        let s = crate::foundation::string::to_rust(m, t);
        extended_mime_playable(&s)
    };
    m.ret_bool(r);
}

fn audiovisual_mime_types(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let list: Vec<Id> = AUDIOVISUAL_MIME_TYPES.iter().map(|t| get_or_constant(m, t)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn track_format_description(m: &mut Machine, t: &Track) -> Option<Id> {
    let fourcc = |b: [u8; 4]| u32::from_be_bytes(b);
    match &t.handler {
        b"vide" => Some(super::coremedia::new_video_format_of(m, fourcc(t.format), t.width as i32, t.height as i32)),
        b"soun" => {
            let rate = t.rate as f64;
            let channels = t.channels.max(1);
            let asbd = match &t.format {
                b"mp4a" => {
                    let object = t.config.first().map(|b| (b >> 3) as u32).unwrap_or(0);
                    super::audiofile::Asbd { rate, format: fourcc(*b"aac "), flags: object, bytes_per_packet: 0, frames_per_packet: 1024, bytes_per_frame: 0, channels, bits: 0 }
                }
                b"sowt" | b"twos" | b"lpcm" | b"raw " => {
                    let bits = if t.sample_bits == 0 { 16 } else { t.sample_bits };
                    let big = if &t.format == b"twos" { 2 } else { 0 };
                    let frame = channels * bits.div_ceil(8);
                    super::audiofile::Asbd { rate, format: fourcc(*b"lpcm"), flags: 4 | 8 | big, bytes_per_packet: frame, frames_per_packet: 1, bytes_per_frame: frame, channels, bits }
                }
                b"fl32" => {
                    let frame = channels * 4;
                    super::audiofile::Asbd { rate, format: fourcc(*b"lpcm"), flags: 1 | 8, bytes_per_packet: frame, frames_per_packet: 1, bytes_per_frame: frame, channels, bits: 32 }
                }
                f => super::audiofile::Asbd { rate, format: fourcc(*f), flags: 0, bytes_per_packet: 0, frames_per_packet: 0, bytes_per_frame: 0, channels, bits: 0 },
            };
            Some(super::coremedia::new_audio_format_of(m, asbd))
        }
        _ => None,
    }
}

fn track_format_descriptions(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let mut list = Vec::new();
    if let Some((_, media, i)) = track_handler(m, this) {
        let t = &media.tracks[i];
        if t.format != DECODED {
            if let Some(f) = track_format_description(m, t) {
                list.push(f);
            }
        } else {
            let frame = t.channels.max(1) * 4;
            let asbd = super::audiofile::Asbd { rate: t.rate as f64, format: u32::from_be_bytes(*b"lpcm"), flags: 1 | 8, bytes_per_packet: frame, frames_per_packet: 1, bytes_per_frame: frame, channels: t.channels.max(1), bits: 32 };
            list.push(super::coremedia::new_audio_format_of(m, asbd));
        }
    }
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    crate::foundation::util::release_all(m, &list);
    m.ret_u32(r);
}

fn track_natural_time_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = track_handler(m, this).map(|(_, media, i)| media.tracks[i].timescale as i32).unwrap_or(0);
    m.ret_i32(r);
}

fn track_total_sample_data_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r: u64 = track_handler(m, this).map(|(_, media, i)| media.tracks[i].samples.iter().map(|s| s.size as u64).sum()).unwrap_or(0);
    m.ret_u64(r);
}

fn track_media_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let h = track_handler(m, this).map(|(h, _, _)| h).unwrap_or(*b"vide");
    let r = get_or_constant(m, std::str::from_utf8(&h).unwrap_or("vide"));
    m.ret_u32(r);
}

fn track_natural_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = track_handler(m, this).map(|(_, media, i)| (media.tracks[i].width as f32, media.tracks[i].height as f32)).unwrap_or((0.0, 0.0));
    m.ret_struct(dest, crate::uikit::geometry::Size { w, h });
}

fn track_frame_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = nominal_frame_rate(m, this);
    m.ret_f32(r);
}

fn nominal_frame_rate(m: &mut Machine, track: Id) -> f32 {
    track_handler(m, track)
        .filter(|(h, _, _)| h == b"vide")
        .map(|(_, media, i)| {
            let t = &media.tracks[i];
            let d = track_duration(t);
            if d > 0.0 {
                (t.samples.len() as f64 / d) as f32
            } else {
                0.0
            }
        })
        .unwrap_or(0.0)
}

fn track_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<TrackData>(this).map(|d| d.index as i32 + 1).unwrap_or(0);
    m.ret_i32(r);
}

fn track_time_range(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let d = track_handler(m, this).map(|(_, media, i)| track_duration(&media.tracks[i])).unwrap_or(0.0);
    write_time(m, dest, 0.0);
    write_time(m, dest + 24, d);
}

fn track_transform(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    for (i, v) in [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0].iter().enumerate() {
        m.mem_mut().write_u32(dest + i as u32 * 4, v.to_bits());
    }
}

fn track_asset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<TrackData>(this).map(|d| d.asset).unwrap_or(NIL);
    m.ret_u32(r);
}

fn track_data_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = track_handler(m, this)
        .map(|(_, media, i)| {
            let t = &media.tracks[i];
            let bytes: u64 = t.samples.iter().map(|s| s.size as u64).sum();
            let d = track_duration(t);
            if d > 0.0 {
                (bytes as f64 * 8.0 / d) as f32
            } else {
                0.0
            }
        })
        .unwrap_or(0.0);
    m.ret_f32(r);
}

fn item(m: &mut Machine, i: Id) -> &mut ItemData {
    if m.objc.host::<ItemData>(i).is_none() {
        m.objc.set_host(
            i,
            ItemData {
                asset: NIL,
                status: STATUS_UNKNOWN,
                loaded_status: STATUS_UNKNOWN,
                status_pending: false,
                error: NIL,
                outputs: Vec::new(),
                video: None,
                voice: None,
                audio_rate: 0.0,
                duration: 0.0,
                position: 0.0,
                anchor: 0.0,
                rate: 0.0,
                frame: Vec::new(),
                frame_time: f64::NEG_INFINITY,
                frame_seq: 0,
                prepared: false,
                end_sent: false,
                audio_mix: NIL,
                player_gain: 1.0,
                tracks: Vec::new(),
                tap: None,
                pitch_algorithm: NIL,
            },
        );
    }
    m.objc.host_mut::<ItemData>(i).expect("player item")
}

fn init_item(m: &mut Machine, i: Id, asset: Id) {
    let asset = objc::retain(m, asset);
    let d = item(m, i);
    d.asset = asset;
    d.status_pending = true;
    if !m.fw.avplayback.pending_items.contains(&i) {
        let r = objc::retain(m, i);
        m.fw.avplayback.pending_items.push(r);
    }
}

fn prepare_item(m: &mut Machine, i: Id) {
    if item(m, i).prepared {
        return;
    }
    let asset = item(m, i).asset;
    if asset != NIL && asset_loading(m, asset) {
        return;
    }
    item(m, i).prepared = true;
    match load_asset(m, asset) {
        Ok(media) => {
            let mut video = None;
            let mut sound = None;
            for t in &media.tracks {
                if &t.handler == b"vide" && video.is_none() && !t.samples.is_empty() {
                    match Video::new(t, &media.file) {
                        Ok(v) => video = Some(v),
                        Err(e) => m.crash(&format!("AVPlayerItem: {e}")),
                    }
                } else if &t.handler == b"soun" && sound.is_none() && !t.samples.is_empty() {
                    let index = media.tracks.iter().position(|x| std::ptr::eq(x, t)).unwrap_or(0);
                    match track_sound(&media, index) {
                        Ok(s) => sound = Some(s),
                        Err(e) => m.crash(&format!("AVPlayerItem: {e}")),
                    }
                }
            }
            let duration = media_duration(&media);
            let audio_rate = sound.as_ref().map(|s| s.rate as f64).unwrap_or(0.0);
            let voice = sound.map(|s| super::audio::mixer(m).add(s));
            if let Some(id) = voice {
                super::audio::mixer(m).with(id, |v| v.playing = false);
            }
            let d = item(m, i);
            d.video = video;
            d.voice = voice;
            d.audio_rate = audio_rate;
            d.duration = duration;
            d.loaded_status = STATUS_READY;
        }
        Err(e) => {
            let err = crate::foundation::error::new_error(m, "AVFoundationErrorDomain", -11800, &e);
            let d = item(m, i);
            d.error = err;
            d.loaded_status = STATUS_FAILED;
        }
    }
}

fn item_time(m: &mut Machine, i: Id) -> f64 {
    let now = m.now_seconds();
    let d = item(m, i);
    let t = if d.rate != 0.0 { d.position + (now - d.anchor) * d.rate } else { d.position };
    if d.duration > 0.0 {
        t.clamp(0.0, d.duration)
    } else {
        t.max(0.0)
    }
}

fn mix_volume(m: &mut Machine, i: Id) -> f32 {
    let mix = item(m, i).audio_mix;
    if mix == NIL {
        return 1.0;
    }
    let params = m.objc.host::<MixData>(mix).map(|d| d.params).unwrap_or(NIL);
    let list = if params == NIL { Vec::new() } else { crate::foundation::array::items_of(m, params) };
    let envelope = list.iter().filter_map(|p| m.objc.host::<MixParamsData>(*p).map(|d| Envelope(d.ramps.clone()))).next().unwrap_or_default();
    let t = item_time(m, i);
    envelope.at(t)
}

fn played_track_enabled(m: &mut Machine, i: Id, handler: &[u8; 4]) -> bool {
    let tracks = item(m, i).tracks.clone();
    for t in tracks {
        let Some((enabled, asset_track)) = m.objc.host::<ItemTrackData>(t).map(|d| (d.enabled, d.asset_track)) else { continue };
        if enabled {
            continue;
        }
        if let Some((h, media, index)) = track_handler(m, asset_track) {
            let played = media.tracks.iter().position(|x| &x.handler == handler && !x.samples.is_empty());
            if &h == handler && played == Some(index) {
                return false;
            }
        }
    }
    true
}

fn item_gain(m: &mut Machine, i: Id) -> f32 {
    if played_track_enabled(m, i, b"soun") && item(m, i).tap.is_none() {
        mix_volume(m, i)
    } else {
        0.0
    }
}

fn apply_item_gain(m: &mut Machine, i: Id) {
    let g = item(m, i).player_gain * item_gain(m, i);
    if let Some(id) = item(m, i).voice {
        super::audio::mixer(m).with(id, |v| v.gain = g);
    }
}

fn set_item_rate(m: &mut Machine, i: Id, rate: f64, gain: f32) {
    item(m, i).player_gain = gain;
    let gain = gain * item_gain(m, i);
    let t = item_time(m, i);
    let now = m.now_seconds();
    super::accesslog::playback_changed(m, i, rate != 0.0, t);
    let d = item(m, i);
    d.position = t;
    d.anchor = now;
    d.rate = rate;
    if rate != 0.0 {
        d.end_sent = false;
    }
    if let Some(id) = d.voice {
        super::audio::mixer(m).with(id, |v| {
            v.playing = rate != 0.0;
            v.finished = false;
            v.gain = gain;
        });
    }
}

fn seek_item(m: &mut Machine, i: Id, t: f64) {
    prepare_item(m, i);
    let now = m.now_seconds();
    let d = item(m, i);
    let t = if d.duration > 0.0 { t.clamp(0.0, d.duration) } else { t.max(0.0) };
    d.position = t;
    d.anchor = now;
    d.end_sent = false;
    d.frame_time = f64::NEG_INFINITY;
    let (voice, rate) = (d.voice, d.audio_rate);
    if let Some(v) = d.video.as_mut() {
        if let Err(e) = v.seek(t) {
            m.crash(&format!("AVPlayerItem: {e}"));
        }
    }
    if let Some(id) = voice {
        super::audio::mixer(m).with(id, |vc| {
            vc.pos = t * rate;
            vc.finished = false;
        });
    }
    if let Some(ts) = item(m, i).tap.as_mut() {
        ts.pos = t * ts.rate as f64;
        let stream = ts.stream;
        super::audio::mixer(m).with_stream(stream, |s| {
            s.chunks.clear();
            s.pos = 0.0;
        });
    }
}

fn advance_video(m: &mut Machine, i: Id, t: f64) {
    prepare_item(m, i);
    if !played_track_enabled(m, i, b"vide") {
        return;
    }
    let asset = item(m, i).asset;
    let Some(media) = m.objc.host::<AssetData>(asset).and_then(|a| a.media.clone()).and_then(|r| r.ok()) else { return };
    let Some(mut v) = item(m, i).video.take() else { return };
    let mut frame = std::mem::take(&mut item(m, i).frame);
    let mut shown = None;
    let mut failure = None;
    while v.frame_due(t) {
        let at = v.display.get(v.shown).copied().unwrap_or(t);
        match v.decode_next(&media.file, &mut frame) {
            Ok(true) => shown = Some(at),
            Ok(false) => break,
            Err(e) => {
                failure = Some(e);
                break;
            }
        }
    }
    if let Some(e) = failure {
        m.crash(&format!("AVPlayerItem: {e}"));
    }
    let d = item(m, i);
    d.video = Some(v);
    d.frame = frame;
    if let Some(at) = shown {
        d.frame_seq += 1;
        d.frame_time = at;
    }
}

fn item_with_asset(m: &mut Machine) {
    let (cls, _sel, asset): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    init_item(m, o, asset);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn new_asset_for_url(m: &mut Machine, url: Id) -> Id {
    let cls = objc::class_named(m, "AVURLAsset");
    let a = alloc_object(m, cls);
    let url = objc::retain(m, url);
    asset_data(m, a).url = url;
    autorelease(m, a)
}

fn item_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let asset = new_asset_for_url(m, url);
    let o = alloc_object(m, cls);
    init_item(m, o, asset);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn item_init_with_asset(m: &mut Machine) {
    let (this, _sel, asset): (Id, Sel, Id) = m.args();
    init_item(m, this, asset);
    m.ret_u32(this);
}

fn item_init_with_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let asset = new_asset_for_url(m, url);
    init_item(m, this, asset);
    m.ret_u32(this);
}

fn item_asset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item(m, this).asset;
    m.ret_u32(r);
}

fn item_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item(m, this).status;
    m.ret_i32(r);
}

fn item_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item(m, this).error;
    m.ret_u32(r);
}

fn item_duration(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let d = item(m, this);
    if d.status == STATUS_READY {
        let v = d.duration;
        write_time(m, dest, v);
    } else {
        let mut b = [0u8; 24];
        b[12..16].copy_from_slice(&0x11u32.to_le_bytes());
        m.mem_mut().write_bytes(dest, &b);
    }
}

fn item_current_time(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = item_time(m, this);
    write_time(m, dest, t);
}

fn item_add_output(m: &mut Machine) {
    let (this, _sel, out): (Id, Sel, Id) = m.args();
    if item(m, this).outputs.contains(&out) {
        return;
    }
    let out = objc::retain(m, out);
    item(m, this).outputs.push(out);
    if let Some(o) = m.objc.host_mut::<OutputData>(out) {
        o.item = this;
        o.last_seq = 0;
    }
}

fn item_remove_output(m: &mut Machine) {
    let (this, _sel, out): (Id, Sel, Id) = m.args();
    let d = item(m, this);
    if let Some(p) = d.outputs.iter().position(|o| *o == out) {
        d.outputs.remove(p);
        if let Some(o) = m.objc.host_mut::<OutputData>(out) {
            o.item = NIL;
        }
        objc::release(m, out);
    }
}

fn item_outputs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = item(m, this).outputs.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn item_seek(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch): (Id, Sel, i64, i32, u32, i64) = m.args();
    let t = seconds_of(value, timescale, flags);
    if !t.is_nan() {
        seek_item(m, this, t);
    }
}

fn item_pitch_algorithm(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = item(m, this).pitch_algorithm;
    let r = if a == NIL { get_or_constant(m, "AVAudioTimePitchAlgorithmLowQualityZeroLatency") } else { a };
    m.ret_u32(r);
}

fn item_set_pitch_algorithm(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let a = if a == NIL { NIL } else { msg(m, a, "copy", &[]) };
    let old = std::mem::replace(&mut item(m, this).pitch_algorithm, a);
    objc::release(m, old);
}

fn item_seek_handler(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch, handler): (Id, Sel, i64, i32, u32, i64, GuestPtr) = m.args();
    let t = seconds_of(value, timescale, flags);
    if !t.is_nan() {
        seek_item(m, this, t);
    }
    crate::foundation::runloop::call_block_later_raw(m, handler, &[!t.is_nan() as u32], &[]);
}

fn seek_words(m: &Machine) -> (f64, GuestPtr) {
    let w = crate::foundation::value::struct_arg_words(m, 19);
    let t = super::coremedia::CmTime::from_words(&w[0..6]);
    (seconds_of(t.value, t.timescale, t.flags), w[18])
}

fn item_seek_tolerance_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (t, handler) = seek_words(m);
    if !t.is_nan() {
        seek_item(m, this, t);
    }
    crate::foundation::runloop::call_block_later_raw(m, handler, &[!t.is_nan() as u32], &[]);
}

fn player_seek_tolerance_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (t, handler) = seek_words(m);
    let it = player(m, this).item;
    let ok = it != NIL && !t.is_nan();
    if ok {
        seek_item(m, it, t);
    }
    crate::foundation::runloop::call_block_later_raw(m, handler, &[ok as u32], &[]);
}

fn player_waits_to_minimize_stalling(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).waits_to_minimize_stalling;
    m.ret_bool(r);
}

fn player_set_waits_to_minimize_stalling(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    player(m, this).waits_to_minimize_stalling = v;
}

fn cancel_pending_seeks(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn item_loaded_ranges(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = item(m, this);
    let list = if d.status == STATUS_READY {
        let dur = d.duration;
        let mut bytes = time_bytes(0.0, TIMESCALE).to_vec();
        bytes.extend_from_slice(&time_bytes(dur, TIMESCALE));
        vec![crate::foundation::value::new_value_bytes(m, bytes, "{?={?=qiIq}{?=qiIq}}")]
    } else {
        Vec::new()
    };
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn item_presentation_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = item(m, this).video.as_ref().map(|v| (v.width as f32, v.height as f32)).unwrap_or((0.0, 0.0));
    m.ret_struct(dest, crate::uikit::geometry::Size { w, h });
}

fn item_likely_to_keep_up(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item(m, this).status == STATUS_READY;
    m.ret_bool(r);
}

fn item_buffer_empty(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item(m, this).status != STATUS_READY;
    m.ret_bool(r);
}

fn item_tracks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let ready = item(m, this).status == STATUS_READY;
    if ready && item(m, this).tracks.is_empty() {
        let asset = item(m, this).asset;
        let _ = load_asset(m, asset);
        let asset_tracks = asset_data(m, asset).tracks.clone();
        let cls = objc::class_named(m, "AVPlayerItemTrack");
        let mut list = Vec::new();
        for t in asset_tracks {
            let o = alloc_object(m, cls);
            let asset_track = objc::retain(m, t);
            m.objc.set_host(o, ItemTrackData { item: this, asset_track, enabled: true });
            list.push(o);
        }
        item(m, this).tracks = list;
    }
    let list = if ready { item(m, this).tracks.clone() } else { Vec::new() };
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn item_timed_metadata(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    item(m, this);
    m.ret_u32(NIL);
}

fn log_source(m: &mut Machine, i: Id) -> super::accesslog::LogSource {
    let (asset, duration, error) = {
        let d = item(m, i);
        (d.asset, d.duration, d.error)
    };
    let (url, bytes) = if asset == NIL {
        (NIL, 0)
    } else {
        let a = asset_data(m, asset);
        let bytes = match &a.media {
            Some(Ok(media)) => media.file.len() as u64,
            _ => 0,
        };
        (a.url, bytes)
    };
    super::accesslog::LogSource { url, bytes, duration, error }
}

fn item_access_log(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let src = log_source(m, this);
    let r = super::accesslog::access_log(m, src, this);
    m.ret_u32(r);
}

fn item_error_log(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let src = log_source(m, this);
    let r = super::accesslog::error_log(m, src, this);
    m.ret_u32(r);
}

fn item_step(m: &mut Machine) {
    let (this, _sel, count): (Id, Sel, i32) = m.args();
    if item(m, this).status != STATUS_READY || item(m, this).video.is_none() || count == 0 {
        return;
    }
    let asset = item(m, this).asset;
    let tracks = if asset == NIL { Vec::new() } else { asset_data(m, asset).tracks.clone() };
    let rate = tracks.into_iter().map(|t| nominal_frame_rate(m, t)).find(|r| *r > 0.0).unwrap_or(0.0);
    if rate <= 0.0 {
        return;
    }
    let t = item_time(m, this) + count as f64 / rate as f64;
    seek_item(m, this, t);
}

fn item_can_step(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item(m, this).status == STATUS_READY && item(m, this).video.is_some();
    m.ret_bool(r);
}

fn item_track_data(m: &Machine, t: Id) -> (Id, Id, bool) {
    match m.objc.host::<ItemTrackData>(t) {
        Some(d) => (d.item, d.asset_track, d.enabled),
        None => (NIL, NIL, false),
    }
}

fn item_track_asset_track(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item_track_data(m, this).1;
    m.ret_u32(r);
}

fn item_track_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item_track_data(m, this).2;
    m.ret_bool(r);
}

fn item_track_set_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    let Some(d) = m.objc.host_mut::<ItemTrackData>(this) else { return };
    d.enabled = v;
    let it = d.item;
    if it != NIL {
        apply_item_gain(m, it);
    }
}

fn item_track_frame_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (it, track, _) = item_track_data(m, this);
    let rate = if it == NIL { 0.0 } else { item(m, it).rate };
    let r = if rate == 0.0 { 0.0 } else { nominal_frame_rate(m, track) * rate.abs() as f32 };
    m.ret_f32(r);
}

fn item_track_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = item_track_data(m, this).1;
    objc::release(m, t);
    objc::free_object(m, this);
}

const TAP_CHUNK: u32 = 1024;
const TAP_LOOKAHEAD: f64 = 0.25;
const TAP_FLAG_START_OF_STREAM: u32 = 1 << 8;
const TAP_FLAG_END_OF_STREAM: u32 = 1 << 9;
const PARAM_ERR: i32 = -50;

fn played_sound_track_id(m: &mut Machine, i: Id) -> Option<i32> {
    let asset = item(m, i).asset;
    let media = m.objc.host::<AssetData>(asset).and_then(|a| a.media.clone()).and_then(|r| r.ok())?;
    media.tracks.iter().position(|x| &x.handler == b"soun" && !x.samples.is_empty()).map(|p| p as i32 + 1)
}

fn item_tap(m: &mut Machine, i: Id) -> Id {
    let mix = item(m, i).audio_mix;
    if mix == NIL {
        return NIL;
    }
    let Some(id) = played_sound_track_id(m, i) else { return NIL };
    let params = m.objc.host::<MixData>(mix).map(|d| d.params).unwrap_or(NIL);
    let list = if params == NIL { Vec::new() } else { crate::foundation::array::items_of(m, params) };
    list.iter().filter_map(|p| m.objc.host::<MixParamsData>(*p)).find(|d| d.track_id == id && d.tap != NIL).map(|d| d.tap).unwrap_or(NIL)
}

fn tap_data(m: &Machine, tap: Id) -> Option<(GuestPtr, GuestPtr, GuestPtr, bool)> {
    m.objc.host::<TapData>(tap).map(|d| (d.prepare, d.unprepare, d.process, d.prepared))
}

fn unprepare_tap(m: &mut Machine, tap: Id) {
    let Some((_, unprepare, _, prepared)) = tap_data(m, tap) else { return };
    if !prepared {
        return;
    }
    if let Some(d) = m.objc.host_mut::<TapData>(tap) {
        d.prepared = false;
    }
    if unprepare != 0 {
        m.call_guest(unprepare, &[tap]);
    }
}

fn stop_tap(m: &mut Machine, i: Id) {
    let Some(ts) = item(m, i).tap.take() else { return };
    super::audio::mixer(m).remove_stream(ts.stream);
    for p in [ts.abl, ts.data[0], ts.data[1], ts.out] {
        m.heap.free(p);
    }
    unprepare_tap(m, ts.tap);
    objc::release(m, ts.tap);
    apply_item_gain(m, i);
}

fn start_tap(m: &mut Machine, i: Id, tap: Id, rate: u32) {
    let Some((prepare, _, _, prepared)) = tap_data(m, tap) else { return };
    let tap = objc::retain(m, tap);
    if !prepared {
        if let Some(d) = m.objc.host_mut::<TapData>(tap) {
            d.prepared = true;
        }
        if prepare != 0 {
            let asbd = m.heap.alloc(40);
            let format = super::audiofile::Asbd { rate: rate as f64, format: u32::from_be_bytes(*b"lpcm"), flags: 0x29, bytes_per_packet: 4, frames_per_packet: 1, bytes_per_frame: 4, channels: 2, bits: 32 };
            format.write(m, asbd);
            m.call_guest(prepare, &[tap, TAP_CHUNK, asbd]);
            m.heap.free(asbd);
        }
    }
    let abl = m.heap.alloc(4 + 2 * 12);
    let data = [m.heap.alloc(TAP_CHUNK * 4), m.heap.alloc(TAP_CHUNK * 4)];
    let out = m.heap.alloc(8);
    let stream = super::audio::mixer(m).add_stream();
    let pos = item_time(m, i) * rate as f64;
    item(m, i).tap = Some(TapStream { tap, stream, pos, rate, abl, data, out });
    apply_item_gain(m, i);
}

fn write_buffer_list(m: &mut Machine, abl: GuestPtr, data: [GuestPtr; 2], frames: u32) {
    m.mem_mut().write_u32(abl, 2);
    for (k, p) in data.iter().enumerate() {
        let b = abl + 4 + k as u32 * 12;
        m.mem_mut().write_u32(b, 1);
        m.mem_mut().write_u32(b + 4, frames * 4);
        m.mem_mut().write_u32(b + 8, *p);
    }
}

fn read_channel(m: &Machine, abl: GuestPtr, k: u32, frames: u32) -> Vec<f32> {
    let count = m.mem().read_u32(abl);
    let k = k.min(count.saturating_sub(1));
    let b = abl + 4 + k * 12;
    let (channels, size, p) = (m.mem().read_u32(b).max(1), m.mem().read_u32(b + 4), m.mem().read_u32(b + 8));
    let n = frames.min(size / (4 * channels));
    let mut out = vec![0f32; frames as usize];
    if p == 0 {
        return out;
    }
    let lane = if count == 1 && channels >= 2 { k } else { 0 };
    for (f, slot) in out.iter_mut().enumerate().take(n as usize) {
        *slot = f32::from_bits(m.mem().read_u32(p + (f as u32 * channels + lane) * 4));
    }
    out
}

fn pump_tap(m: &mut Machine, i: Id, gain: f32) {
    let playing = item(m, i).rate != 0.0;
    let Some((tap, stream, rate, abl, data, out)) = item(m, i).tap.as_ref().map(|t| (t.tap, t.stream, t.rate, t.abl, t.data, t.out)) else { return };
    super::audio::mixer(m).drop_consumed(stream);
    super::audio::mixer(m).with_stream(stream, |s| {
        s.playing = playing;
        s.gain = gain;
    });
    let Some((_, _, process, _)) = tap_data(m, tap) else { return };
    let Some(voice) = item(m, i).voice else { return };
    let Some(sound) = super::audio::mixer(m).with(voice, |v| v.sound.clone()) else { return };
    let total = (sound.frames.len() / 2) as f64;
    let target = ((item_time(m, i) + TAP_LOOKAHEAD) * rate as f64).min(total);
    if !playing || process == 0 {
        return;
    }
    loop {
        let pos = item(m, i).tap.as_ref().map(|t| t.pos).unwrap_or(total);
        if pos >= target {
            break;
        }
        let frames = (target - pos).ceil().min(TAP_CHUNK as f64) as u32;
        write_buffer_list(m, abl, data, frames);
        m.mem_mut().write_u32(out, 0);
        m.mem_mut().write_u32(out + 4, 0);
        let flags = if pos == 0.0 { TAP_FLAG_START_OF_STREAM } else { 0 };
        m.fw.avplayback.tap_source = TapSource { tap, sound: Some(sound.clone()), pos };
        m.call_guest(process, &[tap, frames, flags, abl, out, out + 4]);
        let used = std::mem::take(&mut m.fw.avplayback.tap_source).pos;
        let produced = m.mem().read_u32(out).min(frames);
        let (l, r) = (read_channel(m, abl, 0, produced), read_channel(m, abl, 1, produced));
        let mut interleaved = Vec::with_capacity(produced as usize * 2);
        for (a, b) in l.iter().zip(r.iter()) {
            interleaved.push(*a);
            interleaved.push(*b);
        }
        let next = if used > pos { used } else { pos + frames as f64 };
        if let Some(t) = item(m, i).tap.as_mut() {
            t.pos = next;
        }
        if !interleaved.is_empty() {
            super::audio::mixer(m).with_stream(stream, |s| s.chunks.push_back(super::mixer::Chunk { tag: 0, frames: interleaved, rate }));
        }
        if produced == 0 && next <= pos {
            break;
        }
    }
}

fn tick_tap(m: &mut Machine, i: Id, gain: f32) {
    let want = if item(m, i).voice.is_some() { item_tap(m, i) } else { NIL };
    let have = item(m, i).tap.as_ref().map(|t| t.tap).unwrap_or(NIL);
    if want != have {
        stop_tap(m, i);
        if want != NIL {
            let rate = item(m, i).audio_rate as u32;
            start_tap(m, i, want, rate.max(1));
        }
    }
    if want != NIL {
        pump_tap(m, i, gain);
    }
}

fn tap_create(m: &mut Machine) {
    let (_alloc, callbacks, flags, out): (u32, GuestPtr, u32, GuestPtr) = m.args();
    if callbacks == 0 || out == 0 || !matches!(flags, 1 | 2) || m.mem().read_u32(callbacks) != 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    let w: Vec<u32> = (1..7).map(|k| m.mem().read_u32(callbacks + k * 4)).collect();
    let (client_info, init) = (w[0], w[1]);
    let cls = objc::class_named(m, "MTAudioProcessingTap");
    let tap = alloc_object(m, cls);
    m.objc.set_host(tap, TapData { client_info, finalize: w[2], prepare: w[3], unprepare: w[4], process: w[5], storage: 0, prepared: false });
    if init != 0 {
        let cell = m.heap.alloc(4);
        m.mem_mut().write_u32(cell, 0);
        m.call_guest(init, &[tap, client_info, cell]);
        let storage = m.mem().read_u32(cell);
        m.heap.free(cell);
        if let Some(d) = m.objc.host_mut::<TapData>(tap) {
            d.storage = storage;
        }
    }
    m.mem_mut().write_u32(out, tap);
    m.ret_i32(0);
}

fn tap_get_storage(m: &mut Machine) {
    let (tap,): (Id,) = m.args();
    let r = m.objc.host::<TapData>(tap).map(|d| d.storage).unwrap_or(0);
    m.ret_u32(r);
}

fn tap_get_source_audio(m: &mut Machine) {
    let (tap, frames, abl, flags_out, range_out, frames_out): (Id, u32, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let src = &m.fw.avplayback.tap_source;
    let pos = src.pos;
    let Some(sound) = src.sound.clone().filter(|_| src.tap == tap && tap != NIL && abl != 0) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    let total = sound.frames.len() / 2;
    let start = (pos as usize).min(total);
    let n = (frames as usize).min(total - start);
    let count = m.mem().read_u32(abl);
    for k in 0..count {
        let b = abl + 4 + k * 12;
        let channels = m.mem().read_u32(b).max(1);
        let p = m.mem().read_u32(b + 8);
        let size = m.mem().read_u32(b + 4);
        if p == 0 {
            continue;
        }
        let room = (size / (4 * channels)) as usize;
        let n = n.min(room);
        for f in 0..n {
            for c in 0..channels {
                let lane = if count == 1 { c } else { k }.min(1) as usize;
                let v = sound.frames[(start + f) * 2 + lane];
                m.mem_mut().write_u32(p + (f as u32 * channels + c) * 4, v.to_bits());
            }
        }
        m.mem_mut().write_u32(b + 4, n as u32 * 4 * channels);
    }
    if frames_out != 0 {
        m.mem_mut().write_u32(frames_out, n as u32);
    }
    if flags_out != 0 {
        let end = start + n >= total;
        m.mem_mut().write_u32(flags_out, if end { TAP_FLAG_END_OF_STREAM } else { 0 });
    }
    if range_out != 0 {
        let rate = sound.rate.max(1) as i32;
        let mut b = Vec::with_capacity(48);
        for (value, timescale) in [(start as i64, rate), (n as i64, rate)] {
            b.extend_from_slice(&value.to_le_bytes());
            b.extend_from_slice(&timescale.to_le_bytes());
            b.extend_from_slice(&1u32.to_le_bytes());
            b.extend_from_slice(&0i64.to_le_bytes());
        }
        m.mem_mut().write_bytes(range_out, &b);
    }
    m.fw.avplayback.tap_source.pos = (start + n) as f64;
    m.ret_i32(0);
}

fn tap_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    unprepare_tap(m, this);
    if let Some(finalize) = m.objc.host::<TapData>(this).map(|d| d.finalize) {
        if finalize != 0 {
            m.call_guest(finalize, &[this]);
        }
    }
    objc::free_object(m, this);
}

fn item_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    stop_tap(m, this);
    super::accesslog::forget(m, this);
    if let Some(d) = m.objc.host::<ItemData>(this) {
        let (asset, outputs, voice, error, mix, tracks, pitch) = (d.asset, d.outputs.clone(), d.voice, d.error, d.audio_mix, d.tracks.clone(), d.pitch_algorithm);
        objc::release(m, pitch);
        for t in tracks {
            if let Some(td) = m.objc.host_mut::<ItemTrackData>(t) {
                td.item = NIL;
            }
            objc::release(m, t);
        }
        objc::release(m, mix);
        if let Some(id) = voice {
            super::audio::mixer(m).remove(id);
        }
        for o in outputs {
            if let Some(od) = m.objc.host_mut::<OutputData>(o) {
                od.item = NIL;
            }
            objc::release(m, o);
        }
        objc::release(m, asset);
        objc::release(m, error);
    }
    objc::free_object(m, this);
}

fn player(m: &mut Machine, p: Id) -> &mut PlayerData {
    if m.objc.host::<PlayerData>(p).is_none() {
        m.objc.set_host(p, PlayerData { item: NIL, rate: 0.0, status: STATUS_UNKNOWN, status_pending: true, volume: 1.0, muted: false, action_at_end: 1, observers: Vec::new(), allows_external: true, waits_to_minimize_stalling: true, external_while_screen_active: false, prerolls: Vec::new() });
    }
    m.objc.host_mut::<PlayerData>(p).expect("player")
}

fn register_player(m: &mut Machine, p: Id) {
    player(m, p);
    if !m.fw.avplayback.players.contains(&p) {
        m.fw.avplayback.players.push(p);
    }
}

fn gain_of(m: &mut Machine, p: Id) -> f32 {
    let d = player(m, p);
    if d.muted {
        0.0
    } else {
        d.volume
    }
}

fn set_player_item(m: &mut Machine, p: Id, new: Id) {
    let old = player(m, p).item;
    if old == new {
        return;
    }
    if old != NIL {
        let g = gain_of(m, p);
        set_item_rate(m, old, 0.0, g);
    }
    let new = objc::retain(m, new);
    player(m, p).item = new;
    if new != NIL {
        prepare_item(m, new);
        let rate = player(m, p).rate as f64;
        let g = gain_of(m, p);
        set_item_rate(m, new, rate, g);
    }
    objc::release(m, old);
}

fn player_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    register_player(m, this);
    m.ret_u32(this);
}

fn player_init_with_item(m: &mut Machine) {
    let (this, _sel, it): (Id, Sel, Id) = m.args();
    register_player(m, this);
    set_player_item(m, this, it);
    m.ret_u32(this);
}

fn player_init_with_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    register_player(m, this);
    let asset = new_asset_for_url(m, url);
    let cls = objc::class_named(m, "AVPlayerItem");
    let it = alloc_object(m, cls);
    init_item(m, it, asset);
    set_player_item(m, this, it);
    objc::release(m, it);
    m.ret_u32(this);
}

fn player_with_item(m: &mut Machine) {
    let (cls, _sel, it): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    register_player(m, o);
    set_player_item(m, o, it);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn player_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    register_player(m, o);
    let asset = new_asset_for_url(m, url);
    let icls = objc::class_named(m, "AVPlayerItem");
    let it = alloc_object(m, icls);
    init_item(m, it, asset);
    set_player_item(m, o, it);
    objc::release(m, it);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn notify(m: &mut Machine, obj: Id, key: &str) {
    let k = get_or_constant(m, key);
    crate::foundation::kvo::notify(m, obj, k);
}

fn player_current_item(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).item;
    m.ret_u32(r);
}

fn player_replace_item(m: &mut Machine) {
    let (this, _sel, it): (Id, Sel, Id) = m.args();
    set_player_item(m, this, it);
    notify(m, this, "currentItem");
}

fn finish_prerolls(m: &mut Machine, p: Id, finished: bool) {
    let pending = std::mem::take(&mut player(m, p).prerolls);
    if pending.is_empty() {
        return;
    }
    if !finished {
        let s = objc::sel(m, "_appemulonFinishPrerolls:");
        crate::foundation::runloop::cancel_perform(m, p, Some((s, NIL)));
    }
    for b in pending {
        crate::foundation::runloop::call_block_later_raw(m, b, &[finished as u32], &[]);
        crate::libc::blocks::release_block(m, b);
    }
}

fn player_preroll(m: &mut Machine) {
    let (this, _sel, _rate, handler): (Id, Sel, f32, GuestPtr) = m.args();
    if player(m, this).status != STATUS_READY {
        objc::raise_exception(m, "NSInvalidArgumentException", "AVPlayer cannot service a preroll request until its status is AVPlayerStatusReadyToPlay.");
    }
    let b = crate::libc::blocks::copy_block(m, handler);
    player(m, this).prerolls.push(b);
    let s = objc::sel(m, "_appemulonFinishPrerolls:");
    crate::foundation::runloop::cancel_perform(m, this, Some((s, NIL)));
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, 0.0);
}

fn player_finish_prerolls(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    finish_prerolls(m, this, true);
}

fn player_cancel_prerolls(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    finish_prerolls(m, this, false);
}

fn set_rate(m: &mut Machine, p: Id, rate: f32) {
    if player(m, p).rate == rate {
        return;
    }
    if rate != 0.0 {
        finish_prerolls(m, p, false);
    }
    player(m, p).rate = rate;
    let it = player(m, p).item;
    if it != NIL {
        let g = gain_of(m, p);
        set_item_rate(m, it, rate as f64, g);
    }
    notify(m, p, "rate");
}

fn player_play(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    set_rate(m, this, 1.0);
}

fn player_pause(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    set_rate(m, this, 0.0);
}

fn player_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).rate;
    m.ret_f32(r);
}

fn player_set_rate(m: &mut Machine) {
    let (this, _sel, rate): (Id, Sel, f32) = m.args();
    set_rate(m, this, rate);
}

fn player_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).status;
    m.ret_i32(r);
}

fn player_error(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn player_current_time(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let it = player(m, this).item;
    let t = if it == NIL { 0.0 } else { item_time(m, it) };
    write_time(m, dest, t);
}

fn player_seek(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch): (Id, Sel, i64, i32, u32, i64) = m.args();
    let t = seconds_of(value, timescale, flags);
    let it = player(m, this).item;
    if it != NIL && !t.is_nan() {
        seek_item(m, it, t);
    }
}

fn player_seek_handler(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch, handler): (Id, Sel, i64, i32, u32, i64, GuestPtr) = m.args();
    let t = seconds_of(value, timescale, flags);
    let it = player(m, this).item;
    if it != NIL && !t.is_nan() {
        seek_item(m, it, t);
    }
    crate::foundation::runloop::call_block_later_raw(m, handler, &[1], &[]);
}

fn player_volume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).volume;
    m.ret_f32(r);
}

fn apply_gain(m: &mut Machine, p: Id) {
    let it = player(m, p).item;
    let g = gain_of(m, p);
    if it != NIL {
        item(m, it).player_gain = g;
        apply_item_gain(m, it);
    }
}

fn item_audio_mix(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item(m, this).audio_mix;
    m.ret_u32(r);
}

fn item_set_audio_mix(m: &mut Machine) {
    let (this, _sel, mix): (Id, Sel, Id) = m.args();
    let mix = if mix == NIL { NIL } else { objc::msg(m, mix, "copy", &[]) };
    let old = std::mem::replace(&mut item(m, this).audio_mix, mix);
    objc::release(m, old);
    apply_item_gain(m, this);
}

fn mix_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, MixData::default());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn mix_input_parameters(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = m.objc.host::<MixData>(this).map(|d| d.params).unwrap_or(NIL);
    let r = if p == NIL { crate::foundation::array::new_array_autoreleased(m, &[]) } else { p };
    m.ret_u32(r);
}

fn mix_set_input_parameters(m: &mut Machine) {
    let (this, _sel, list): (Id, Sel, Id) = m.args();
    let list = if list == NIL { NIL } else { objc::msg(m, list, "copy", &[]) };
    let old = m.objc.host::<MixData>(this).map(|d| d.params).unwrap_or(NIL);
    m.objc.set_host(this, MixData { params: list });
    objc::release(m, old);
}

fn mix_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let p = m.objc.host::<MixData>(this).map(|d| d.params).unwrap_or(NIL);
    let cls = objc::class_named(m, "AVMutableAudioMix");
    let o = alloc_object(m, cls);
    let p = objc::retain(m, p);
    m.objc.set_host(o, MixData { params: p });
    m.ret_u32(o);
}

fn mix_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<MixData>(this).map(|d| d.params) {
        objc::release(m, p);
    }
    objc::free_object(m, this);
}

fn params_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, MixParamsData { track_id: 0, ramps: Vec::new(), tap: NIL });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn params_new_with_track(m: &mut Machine) {
    let (cls, _sel, track): (Class, Sel, Id) = m.args();
    let id = m.objc.host::<TrackData>(track).map(|d| d.index as i32 + 1).unwrap_or(0);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, MixParamsData { track_id: id, ramps: Vec::new(), tap: NIL });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn params(m: &mut Machine, p: Id) -> &mut MixParamsData {
    if m.objc.host::<MixParamsData>(p).is_none() {
        m.objc.set_host(p, MixParamsData { track_id: 0, ramps: Vec::new(), tap: NIL });
    }
    m.objc.host_mut::<MixParamsData>(p).expect("mix parameters")
}

fn params_track_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = params(m, this).track_id;
    m.ret_i32(r);
}

fn params_set_track_id(m: &mut Machine) {
    let (this, _sel, id): (Id, Sel, i32) = m.args();
    params(m, this).track_id = id;
}

fn time_words(m: &Machine, first: u32) -> CmTime {
    let w: Vec<u32> = (0..6).map(|i| crate::arg::<u32>(m, first + i)).collect();
    CmTime::from_words(&w)
}

fn add_ramp(m: &mut Machine, this: Id, sel: &str, ramp: VolumeRamp) {
    if !ramp.from.is_numeric() || !ramp.duration.is_numeric() || ramp.from.value < 0 || ramp.duration.value < 0 {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[AVMutableAudioMixInputParameters {sel}] invalid time"));
    }
    let mut e = Envelope(std::mem::take(&mut params(m, this).ramps));
    e.insert(ramp);
    params(m, this).ramps = e.0;
}

fn params_set_volume(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let v = f32::from_bits(crate::arg::<u32>(m, 2)).clamp(0.0, 1.0);
    let from = time_words(m, 3);
    let duration = CmTime::new(0, from.timescale.max(1));
    add_ramp(m, this, "setVolume:atTime:", VolumeRamp { start: v, end: v, from, duration });
}

fn params_set_volume_ramp(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let start = f32::from_bits(crate::arg::<u32>(m, 2)).clamp(0.0, 1.0);
    let end = f32::from_bits(crate::arg::<u32>(m, 3)).clamp(0.0, 1.0);
    let from = time_words(m, 4);
    let duration = time_words(m, 10);
    add_ramp(m, this, "setVolumeRampFromStartVolume:toEndVolume:timeRange:", VolumeRamp { start, end, from, duration });
}

fn params_get_volume_ramp(m: &mut Machine) {
    let this: Id = crate::arg(m, 0);
    let t = time_words(m, 2);
    let start: GuestPtr = crate::arg(m, 8);
    let end: GuestPtr = crate::arg(m, 9);
    let range: GuestPtr = crate::arg(m, 10);
    let found = if t.is_numeric() { Envelope(params(m, this).ramps.clone()).ramp_for(t) } else { None };
    let Some(r) = found else {
        m.ret_bool(false);
        return;
    };
    if start != 0 {
        m.mem_mut().write_u32(start, r.start.to_bits());
    }
    if end != 0 {
        m.mem_mut().write_u32(end, r.end.to_bits());
    }
    if range != 0 {
        r.from.write(m, range);
        r.duration.write(m, range + 24);
    }
    m.ret_bool(true);
}

fn params_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let (track_id, ramps, tap) = {
        let d = params(m, this);
        (d.track_id, d.ramps.clone(), d.tap)
    };
    let cls = objc::class_named(m, "AVMutableAudioMixInputParameters");
    let o = alloc_object(m, cls);
    let tap = objc::retain(m, tap);
    m.objc.set_host(o, MixParamsData { track_id, ramps, tap });
    m.ret_u32(o);
}

fn params_tap(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = params(m, this).tap;
    m.ret_u32(r);
}

fn params_set_tap(m: &mut Machine) {
    let (this, _sel, tap): (Id, Sel, Id) = m.args();
    let tap = objc::retain(m, tap);
    let old = std::mem::replace(&mut params(m, this).tap, tap);
    objc::release(m, old);
}

fn params_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(t) = m.objc.host::<MixParamsData>(this).map(|d| d.tap) {
        objc::release(m, t);
    }
    objc::free_object(m, this);
}

fn player_set_volume(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    player(m, this).volume = v.clamp(0.0, 1.0);
    apply_gain(m, this);
}

fn player_muted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).muted;
    m.ret_bool(r);
}

fn player_set_muted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    player(m, this).muted = v;
    apply_gain(m, this);
}

fn player_allows_external(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).allows_external;
    m.ret_bool(r);
}

fn player_set_allows_external(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    player(m, this).allows_external = v;
}

fn player_external_while_screen_active(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).external_while_screen_active;
    m.ret_bool(r);
}

fn player_set_external_while_screen_active(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    player(m, this).external_while_screen_active = v;
}

fn player_external_active(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn player_action_at_end(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).action_at_end;
    m.ret_i32(r);
}

fn player_set_action_at_end(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    player(m, this).action_at_end = v;
}

fn player_add_periodic(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch, queue, block): (Id, Sel, i64, i32, u32, i64, GuestPtr, GuestPtr) = m.args();
    let main = crate::libc::dispatch::main_queue(m);
    if queue != 0 && queue != main {
        m.crash("-[AVPlayer addPeriodicTimeObserverForInterval:queue:usingBlock:] on a queue other than the main queue is not implemented");
    }
    let interval = seconds_of(value, timescale, flags);
    let b = crate::libc::blocks::copy_block(m, block);
    let cls = objc::class_named(m, "NSObject");
    let token = alloc_object(m, cls);
    let last = f64::NEG_INFINITY;
    player(m, this).observers.push(TimeObserver { token, interval, block: b, last, boundaries: Vec::new() });
    let r = autorelease(m, token);
    objc::retain(m, r);
    m.ret_u32(r);
}

fn player_add_boundary(m: &mut Machine) {
    let (this, _sel, times, queue, block): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let main = crate::libc::dispatch::main_queue(m);
    if queue != 0 && queue != main {
        m.crash("-[AVPlayer addBoundaryTimeObserverForTimes:queue:usingBlock:] on a queue other than the main queue is not implemented");
    }
    let items = crate::foundation::array::items_of(m, times);
    let mut boundaries = Vec::new();
    for v in items {
        let bytes = m.objc.host::<crate::foundation::value::ValueData>(v).map(|d| d.bytes.clone()).unwrap_or_default();
        if bytes.len() < 16 {
            m.crash("-[AVPlayer addBoundaryTimeObserverForTimes:queue:usingBlock:] with a time that is not an NSValue holding a CMTime");
        }
        let value = i64::from_le_bytes(bytes[0..8].try_into().expect("cmtime value"));
        let timescale = i32::from_le_bytes(bytes[8..12].try_into().expect("cmtime timescale"));
        let flags = u32::from_le_bytes(bytes[12..16].try_into().expect("cmtime flags"));
        let t = seconds_of(value, timescale, flags);
        if t.is_finite() {
            boundaries.push(t);
        }
    }
    let it = player(m, this).item;
    let last = if it == NIL { 0.0 } else { item_time(m, it) };
    let b = crate::libc::blocks::copy_block(m, block);
    let cls = objc::class_named(m, "NSObject");
    let token = alloc_object(m, cls);
    player(m, this).observers.push(TimeObserver { token, interval: f64::NAN, block: b, last, boundaries });
    let r = autorelease(m, token);
    objc::retain(m, r);
    m.ret_u32(r);
}

fn player_remove_observer(m: &mut Machine) {
    let (this, _sel, token): (Id, Sel, Id) = m.args();
    let d = player(m, this);
    if let Some(p) = d.observers.iter().position(|o| o.token == token) {
        d.observers.remove(p);
        objc::release(m, token);
    }
}

fn player_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<PlayerData>(this) {
        let it = d.item;
        let tokens: Vec<Id> = d.observers.iter().map(|o| o.token).collect();
        let prerolls = d.prerolls.clone();
        for b in prerolls {
            crate::libc::blocks::release_block(m, b);
        }
        if it != NIL {
            set_item_rate(m, it, 0.0, 0.0);
        }
        objc::release(m, it);
        for t in tokens {
            objc::release(m, t);
        }
    }
    m.fw.avplayback.players.retain(|p| *p != this);
    objc::free_object(m, this);
}

fn output(m: &mut Machine, o: Id) -> &mut OutputData {
    if m.objc.host::<OutputData>(o).is_none() {
        m.objc.set_host(o, OutputData { item: NIL, last_seq: 0, delegate: NIL });
    }
    m.objc.host_mut::<OutputData>(o).expect("video output")
}

fn output_init(m: &mut Machine) {
    let (this, _sel, _attrs): (Id, Sel, Id) = m.args();
    output(m, this);
    m.ret_u32(this);
}

fn output_has_new(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch): (Id, Sel, i64, i32, u32, i64) = m.args();
    let it = output(m, this).item;
    if it == NIL {
        m.ret_bool(false);
        return;
    }
    let t = seconds_of(value, timescale, flags);
    if !t.is_nan() {
        advance_video(m, it, t);
    }
    let seq = item(m, it).frame_seq;
    let r = seq != 0 && seq != output(m, this).last_seq;
    m.ret_bool(r);
}

fn output_copy_buffer(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch, display): (Id, Sel, i64, i32, u32, i64, GuestPtr) = m.args();
    let it = output(m, this).item;
    if it == NIL {
        m.ret_u32(NIL);
        return;
    }
    let t = seconds_of(value, timescale, flags);
    if !t.is_nan() {
        advance_video(m, it, t);
    }
    let d = item(m, it);
    if d.frame_seq == 0 {
        m.ret_u32(NIL);
        return;
    }
    let (seq, shown) = (d.frame_seq, d.frame_time);
    let (w, h) = d.video.as_ref().map(|v| (v.width, v.height)).unwrap_or((0, 0));
    let mut bgra = d.frame.clone();
    for px in bgra.as_chunks_mut::<4>().0.iter_mut() {
        px.swap(0, 2);
    }
    let pb = super::capture::new_pixel_buffer(m, &bgra, w, h);
    output(m, this).last_seq = seq;
    write_time(m, display, shown);
    m.ret_u32(pb);
}

fn output_time_for_host(m: &mut Machine) {
    let (dest, (this, _sel, host)): (GuestPtr, (Id, Sel, f64)) = m.args_stret();
    let it = output(m, this).item;
    if it == NIL {
        write_time(m, dest, f64::NAN);
        return;
    }
    let now = crate::uikit::quartz::media_time(m);
    let rate = item(m, it).rate;
    let t = item_time(m, it) + (host - now) * rate;
    let dur = item(m, it).duration;
    write_time(m, dest, if dur > 0.0 { t.clamp(0.0, dur) } else { t.max(0.0) });
}

fn output_time_for_mach(m: &mut Machine) {
    let (dest, (this, _sel, ticks)): (GuestPtr, (Id, Sel, u64)) = m.args_stret();
    let it = output(m, this).item;
    if it == NIL {
        write_time(m, dest, f64::NAN);
        return;
    }
    let host = ticks as f64 / 1e9;
    let now = m.now_seconds();
    let rate = item(m, it).rate;
    let t = item_time(m, it) + (host - now) * rate;
    let dur = item(m, it).duration;
    write_time(m, dest, if dur > 0.0 { t.clamp(0.0, dur) } else { t.max(0.0) });
}

fn output_set_delegate(m: &mut Machine) {
    let (this, _sel, delegate, _queue): (Id, Sel, Id, GuestPtr) = m.args();
    output(m, this).delegate = delegate;
}

fn output_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output(m, this).delegate;
    m.ret_u32(r);
}

fn output_request_change(m: &mut Machine) {
    let (this, _sel, _interval): (Id, Sel, f64) = m.args();
    let delegate = output(m, this).delegate;
    if delegate != NIL {
        let s = objc::sel(m, "outputMediaDataWillChange:");
        crate::foundation::runloop::schedule_perform(m, delegate, s, this, 0.0);
    }
}

fn output_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::free_object(m, this);
}

pub fn tick(m: &mut Machine) {
    tick_layers(m);
    let pending = std::mem::take(&mut m.fw.avplayback.pending_items);
    for it in pending {
        if item(m, it).status_pending {
            prepare_item(m, it);
            if !item(m, it).prepared {
                m.fw.avplayback.pending_items.push(it);
                continue;
            }
            item(m, it).status_pending = false;
            let d = item(m, it);
            d.status = d.loaded_status;
            notify(m, it, "status");
        }
        objc::release(m, it);
    }
    let list = m.fw.avplayback.players.clone();
    for obj in list {
        if !m.fw.avplayback.players.contains(&obj) {
            continue;
        }
        if player(m, obj).status_pending {
            player(m, obj).status_pending = false;
            player(m, obj).status = STATUS_READY;
            notify(m, obj, "status");
        }
        let it = player(m, obj).item;
        if it == NIL {
            continue;
        }
        let t = item_time(m, it);
        let playing = player(m, obj).rate != 0.0;
        let crossings: Vec<(usize, bool, GuestPtr)> = player(m, obj).observers.iter().enumerate().filter(|(_, o)| !o.boundaries.is_empty()).map(|(i, o)| (i, playing && o.boundaries.iter().any(|b| *b > o.last && *b <= t), o.block)).collect();
        for (i, crossed, block) in crossings {
            if let Some(o) = player(m, obj).observers.get_mut(i) {
                o.last = t;
            }
            if crossed {
                crate::foundation::runloop::call_block_later(m, block, &[]);
            }
        }
        let observers: Vec<(usize, f64, f64, GuestPtr)> = player(m, obj).observers.iter().enumerate().filter(|(_, o)| o.boundaries.is_empty()).map(|(i, o)| (i, o.interval, o.last, o.block)).collect();
        for (i, interval, last, block) in observers {
            if playing && (last == f64::NEG_INFINITY || (t - last).abs() >= interval.max(0.001)) {
                if let Some(o) = player(m, obj).observers.get_mut(i) {
                    o.last = t;
                }
                let b = time_bytes(t, TIMESCALE);
                let words: Vec<u32> = b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
                crate::foundation::runloop::call_block_later_raw(m, block, &words, &[]);
            }
        }
        let g = gain_of(m, obj) * mix_volume(m, it);
        if playing {
            apply_item_gain(m, it);
        }
        tick_tap(m, it, g);
        let d = item(m, it);
        let ended = d.rate != 0.0 && d.duration > 0.0 && t >= d.duration && !d.end_sent;
        if ended {
            d.end_sent = true;
            if player(m, obj).action_at_end != 2 {
                set_rate(m, obj, 0.0);
            }
            let n = get_or_constant(m, "AVPlayerItemDidPlayToEndTimeNotification");
            let note = crate::foundation::notification::new_notification(m, n, it, NIL);
            crate::foundation::notification::post(m, note);
        }
    }
}

fn player_layer(m: &mut Machine, l: Id) -> &mut PlayerLayerData {
    if !m.fw.avplayback.layers.contains(&l) {
        m.fw.avplayback.layers.push(l);
    }
    crate::uikit::ext::<PlayerLayerData>(m, l)
}

fn layer_with_player(m: &mut Machine) {
    let (cls, _sel, p): (Class, Sel, Id) = m.args();
    let l = msg(m, cls, "layer", &[]);
    if l != NIL {
        let p = objc::retain(m, p);
        let old = std::mem::replace(&mut player_layer(m, l).player, p);
        objc::release(m, old);
    }
    m.ret_u32(l);
}

fn layer_player(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player_layer(m, this).player;
    m.ret_u32(r);
}

fn layer_set_player(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let p = objc::retain(m, p);
    let d = player_layer(m, this);
    let old = std::mem::replace(&mut d.player, p);
    d.last_seq = 0;
    d.last_item = NIL;
    objc::release(m, old);
    if p == NIL {
        crate::uikit::compositor::forget_video(m, this);
    }
}

fn layer_gravity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let g = player_layer(m, this).gravity;
    let r = if g == NIL { get_or_constant(m, "AVLayerVideoGravityResizeAspect") } else { g };
    m.ret_u32(r);
}

fn layer_set_gravity(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    let g = if g == NIL { NIL } else { msg(m, g, "copy", &[]) };
    let d = player_layer(m, this);
    let old = std::mem::replace(&mut d.gravity, g);
    d.last_seq = 0;
    objc::release(m, old);
}

fn gravity_mode(m: &mut Machine, l: Id) -> i32 {
    let g = player_layer(m, l).gravity;
    if g == NIL {
        return 1;
    }
    match crate::foundation::string::to_rust(m, g).as_str() {
        "AVLayerVideoGravityResize" => 0,
        "AVLayerVideoGravityResizeAspectFill" => 2,
        _ => 1,
    }
}

fn layer_ready(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player_layer(m, this).ready;
    m.ret_bool(r);
}

fn layer_video_rect(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let zero = crate::uikit::geometry::Rect::new(0.0, 0.0, 0.0, 0.0);
    let b = crate::uikit::layer::geom(m, this).map(|g| g.bounds).unwrap_or(zero);
    let p = player_layer(m, this).player;
    let it = if p == NIL { NIL } else { player(m, p).item };
    let size = if it == NIL { None } else { item(m, it).video.as_ref().map(|v| (v.width as f32, v.height as f32)) };
    let mode = gravity_mode(m, this);
    let r = match size {
        Some((w, h)) if w > 0.0 && h > 0.0 => match mode {
            0 => b,
            _ => {
                let s = if mode == 2 { (b.w / w).max(b.h / h) } else { (b.w / w).min(b.h / h) };
                crate::uikit::geometry::Rect::new(b.x + (b.w - w * s) / 2.0, b.y + (b.h - h * s) / 2.0, w * s, h * s)
            }
        },
        _ => zero,
    };
    m.ret_struct(dest, r);
}

fn layer_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.avplayback.layers.retain(|l| *l != this);
    if let Some(d) = crate::uikit::ext_take::<PlayerLayerData>(m, this) {
        objc::release(m, d.player);
        objc::release(m, d.gravity);
    }
    let s = objc::sel(m, "dealloc");
    let cls = objc::class_named(m, "CALayer");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

fn tick_layers(m: &mut Machine) {
    let layers = m.fw.avplayback.layers.clone();
    for l in layers {
        let p = player_layer(m, l).player;
        if p == NIL {
            continue;
        }
        let it = player(m, p).item;
        if it == NIL {
            continue;
        }
        prepare_item(m, it);
        if item(m, it).video.is_none() {
            continue;
        }
        let t = item_time(m, it);
        advance_video(m, it, t);
        let (seq, w, h) = {
            let d = item(m, it);
            (d.frame_seq, d.video.as_ref().map(|v| v.width).unwrap_or(0), d.video.as_ref().map(|v| v.height).unwrap_or(0))
        };
        let pl = player_layer(m, l);
        if seq == 0 || (seq == pl.last_seq && pl.last_item == it) {
            continue;
        }
        pl.last_seq = seq;
        pl.last_item = it;
        let first = !pl.ready;
        pl.ready = true;
        let mode = gravity_mode(m, l);
        let frame = std::mem::take(&mut item(m, it).frame);
        crate::uikit::compositor::set_video_frame(m, l, &frame, w, h, mode);
        item(m, it).frame = frame;
        if first {
            notify(m, l, "readyForDisplay");
        }
    }
}

fn texture_cache_create(m: &mut Machine) {
    let (_alloc, _attrs, _ctx, _tex_attrs, out): (u32, Id, Id, Id, GuestPtr) = m.args();
    let cls = objc::class_named(m, "CVOpenGLESTextureCache");
    let o = alloc_object(m, cls);
    if out != 0 {
        m.mem_mut().write_u32(out, o);
    }
    m.ret_i32(0);
}

fn texture_from_image(m: &mut Machine) {
    let (_alloc, _cache, image, _attrs, target, internal, width, height, format, ty, plane, out): (u32, Id, Id, Id, u32, i32, i32, i32, u32, u32, u32, GuestPtr) = m.args();
    if plane != 0 {
        m.crash("CVOpenGLESTextureCacheCreateTextureFromImage of a planar plane is not implemented");
    }
    let (base, w, h, bpr) = super::capture::pixel_buffer(m, image);
    if bpr != w * 4 || width as u32 > w || height as u32 > h {
        m.crash("CVOpenGLESTextureCacheCreateTextureFromImage with a padded or smaller pixel buffer is not implemented");
    }
    let name = crate::gles::tex::create_texture(m, target, (width, height), (internal, format, ty), base);
    let cls = objc::class_named(m, "CVOpenGLESTexture");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, TextureData { name, target });
    if out != 0 {
        m.mem_mut().write_u32(out, o);
    }
    m.ret_i32(0);
}

fn texture_name(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    let r = m.objc.host::<TextureData>(t).map(|d| d.name).unwrap_or(0);
    m.ret_u32(r);
}

fn texture_target(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    let r = m.objc.host::<TextureData>(t).map(|d| d.target).unwrap_or(0);
    m.ret_u32(r);
}

fn texture_flipped(m: &mut Machine) {
    let (_t,): (Id,) = m.args();
    m.ret_bool(false);
}

fn texture_cache_flush(m: &mut Machine) {
    let (_cache, _opts): (Id, u32) = m.args();
}

fn texture_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(name) = m.objc.host::<TextureData>(this).map(|d| d.name) {
        crate::gles::tex::delete_texture(m, name);
    }
    objc::free_object(m, this);
}

const CV_RETURN_INVALID_ARGUMENT: i32 = -6661;

fn metal_texture_cache_create(m: &mut Machine) {
    let (_alloc, _attrs, device, _tex_attrs, out): (u32, Id, Id, Id, GuestPtr) = m.args();
    if out != 0 {
        m.mem_mut().write_u32(out, NIL);
    }
    let r = if device == NIL || out == 0 { CV_RETURN_INVALID_ARGUMENT } else { m.crash("CVMetalTextureCacheCreate with a Metal device, which the emulated device does not have") };
    m.ret_i32(r);
}

fn metal_texture_from_image(m: &mut Machine) {
    let (_alloc, cache, image, _attrs, _format, _width, _height, _plane, out): (u32, Id, Id, Id, u32, u32, u32, u32, GuestPtr) = m.args();
    if out != 0 {
        m.mem_mut().write_u32(out, NIL);
    }
    let r = if cache == NIL || image == NIL || out == 0 { CV_RETURN_INVALID_ARGUMENT } else { m.crash("CVMetalTextureCacheCreateTextureFromImage on a texture cache the emulated device cannot create") };
    m.ret_i32(r);
}

fn metal_texture_cache_flush(m: &mut Machine) {
    let (_cache, _opts): (Id, u32) = m.args();
}

fn metal_texture_get_texture(m: &mut Machine) {
    let (_t,): (Id,) = m.args();
    m.ret_u32(NIL);
}

fn metal_texture_flipped(m: &mut Machine) {
    let (_t,): (Id,) = m.args();
    m.ret_bool(false);
}

fn generator(m: &mut Machine, g: Id) -> &mut GeneratorData {
    if m.objc.host::<GeneratorData>(g).is_none() {
        m.objc.set_host(g, GeneratorData { asset: NIL, applies_transform: false, max_size: (0.0, 0.0), tolerance_before: f64::INFINITY, tolerance_after: f64::INFINITY });
    }
    m.objc.host_mut::<GeneratorData>(g).expect("image generator")
}

fn generator_with_asset(m: &mut Machine) {
    let (cls, _sel, asset): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let asset = objc::retain(m, asset);
    generator(m, o).asset = asset;
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn generator_init(m: &mut Machine) {
    let (this, _sel, asset): (Id, Sel, Id) = m.args();
    let asset = objc::retain(m, asset);
    generator(m, this).asset = asset;
    m.ret_u32(this);
}

fn generator_asset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = generator(m, this).asset;
    m.ret_u32(r);
}

fn generator_applies_transform(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = generator(m, this).applies_transform;
    m.ret_bool(r);
}

fn generator_set_applies_transform(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    generator(m, this).applies_transform = v;
}

fn generator_max_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = generator(m, this).max_size;
    m.ret_struct(dest, crate::uikit::geometry::Size { w, h });
}

fn generator_set_max_size(m: &mut Machine) {
    let (this, _sel, w, h): (Id, Sel, f32, f32) = m.args();
    generator(m, this).max_size = (w.max(0.0), h.max(0.0));
}

fn generator_tolerance_before(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = generator(m, this).tolerance_before;
    write_time(m, dest, t);
}

fn generator_tolerance_after(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = generator(m, this).tolerance_after;
    write_time(m, dest, t);
}

fn tolerance_of(value: i64, timescale: i32, flags: u32) -> f64 {
    let t = seconds_of(value, timescale, flags);
    if t.is_nan() {
        f64::INFINITY
    } else {
        t.max(0.0)
    }
}

fn generator_set_tolerance_before(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch): (Id, Sel, i64, i32, u32, i64) = m.args();
    generator(m, this).tolerance_before = tolerance_of(value, timescale, flags);
}

fn generator_set_tolerance_after(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch): (Id, Sel, i64, i32, u32, i64) = m.args();
    generator(m, this).tolerance_after = tolerance_of(value, timescale, flags);
}

fn generate_still(m: &mut Machine, g: Id, t: f64) -> Result<movie::Still, (i32, String)> {
    let d = generator(m, g);
    let (asset, (max_w, max_h), exact) = (d.asset, d.max_size, d.tolerance_before == 0.0 && d.tolerance_after == 0.0);
    if asset == NIL {
        return Err((-11800, "The operation could not be completed".into()));
    }
    let media = load_asset(m, asset).map_err(|e| (-11800, e))?;
    let duration = media_duration(&media);
    let t = if duration > 0.0 { t.clamp(0.0, duration) } else { t.max(0.0) };
    let still = movie::still_of_tracks(&media.tracks, &media.file, t, exact).map_err(|e| (-11821, e))?;
    let still = still.ok_or((-11800, "The operation could not be completed".to_string()))?;
    Ok(movie::fit_still(still, max_w.round() as u32, max_h.round() as u32))
}

fn generator_copy_image(m: &mut Machine) {
    let (this, _sel, value, timescale, flags, _epoch, actual, error): (Id, Sel, i64, i32, u32, i64, GuestPtr, GuestPtr) = m.args();
    let t = seconds_of(value, timescale, flags);
    let result = if t.is_finite() { generate_still(m, this, t) } else { Err((-11800, "The operation could not be completed".into())) };
    match result {
        Ok(s) => {
            write_time(m, actual, s.time);
            if error != 0 {
                m.mem_mut().write_u32(error, NIL);
            }
            let img = super::cg::new_image(m, crate::uikit::png::Decoded { width: s.width, height: s.height, rgba: s.rgba, has_alpha: false, gray: false });
            m.ret_u32(img);
        }
        Err((code, desc)) => {
            if error != 0 {
                let e = crate::foundation::error::new_error(m, "AVFoundationErrorDomain", code, &desc);
                let e = autorelease(m, e);
                m.mem_mut().write_u32(error, e);
            }
            m.ret_u32(NIL);
        }
    }
}

fn generator_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(a) = m.objc.host::<GeneratorData>(this).map(|d| d.asset) {
        objc::release(m, a);
    }
    objc::free_object(m, this);
}

fn pixel_buffer_create(m: &mut Machine) {
    let (_alloc, w, h, fmt, _attrs, out): (u32, u32, u32, u32, Id, GuestPtr) = m.args();
    if fmt != BGRA {
        m.crash(&format!("CVPixelBufferCreate with pixel format {fmt:#x} is not implemented"));
    }
    let data = vec![0u8; (w * h * 4) as usize];
    let pb = super::capture::new_pixel_buffer(m, &data, w, h);
    if out != 0 {
        m.mem_mut().write_u32(out, pb);
    }
    m.ret_i32(0);
}

fn buffer_release(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    if b != NIL {
        objc::release(m, b);
    }
}

fn buffer_retain(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    if b != NIL {
        objc::retain(m, b);
    }
    m.ret_u32(b);
}

fn time_make_with_seconds(m: &mut Machine) {
    let (dest, (secs, timescale)): (GuestPtr, (f64, i32)) = m.args_stret();
    let b = time_bytes(secs, timescale);
    m.mem_mut().write_bytes(dest, &b);
}

fn time_rank(value: i64, timescale: i32, flags: u32) -> (i32, f64) {
    if flags & 1 == 0 || flags & 0x10 != 0 {
        (3, 0.0)
    } else if flags & 8 != 0 {
        (0, 0.0)
    } else if flags & 4 != 0 {
        (2, 0.0)
    } else {
        (1, seconds_of(value, timescale, flags))
    }
}

fn compare_times(v1: i64, t1: i32, f1: u32, v2: i64, t2: i32, f2: u32) -> std::cmp::Ordering {
    let a = time_rank(v1, t1, f1);
    let b = time_rank(v2, t2, f2);
    match a.0.cmp(&b.0) {
        std::cmp::Ordering::Equal if a.0 == 1 => (v1 as i128 * t2 as i128).cmp(&(v2 as i128 * t1 as i128)),
        o => o,
    }
}

fn time_compare(m: &mut Machine) {
    let (v1, t1, f1, _e1, v2, t2, f2, _e2): (i64, i32, u32, i64, i64, i32, u32, i64) = m.args();
    m.ret_i32(compare_times(v1, t1, f1, v2, t2, f2) as i32);
}

fn write_cmtime(m: &mut Machine, dest: GuestPtr, value: i64, timescale: i32, flags: u32, epoch: i64) {
    let mut b = [0u8; 24];
    b[0..8].copy_from_slice(&value.to_le_bytes());
    b[8..12].copy_from_slice(&timescale.to_le_bytes());
    b[12..16].copy_from_slice(&flags.to_le_bytes());
    b[16..24].copy_from_slice(&epoch.to_le_bytes());
    m.mem_mut().write_bytes(dest, &b);
}

type TimePair = (i64, i32, u32, i64, i64, i32, u32, i64);

fn pick_time(m: &mut Machine, keep: std::cmp::Ordering) {
    let (dest, (v1, t1, f1, e1, v2, t2, f2, e2)): (GuestPtr, TimePair) = m.args_stret();
    if compare_times(v1, t1, f1, v2, t2, f2) == keep.reverse() {
        write_cmtime(m, dest, v2, t2, f2, e2);
    } else {
        write_cmtime(m, dest, v1, t1, f1, e1);
    }
}

fn time_maximum(m: &mut Machine) {
    pick_time(m, std::cmp::Ordering::Greater);
}

fn time_minimum(m: &mut Machine) {
    pick_time(m, std::cmp::Ordering::Less);
}

fn time_multiply_float(m: &mut Machine) {
    let (dest, (value, timescale, flags, epoch, k)): (GuestPtr, (i64, i32, u32, i64, f64)) = m.args_stret();
    let v = if flags & 0x1d == 1 { (value as f64 * k).round() as i64 } else { value };
    write_cmtime(m, dest, v, timescale, flags, epoch);
}

pub fn aspect_fit(aspect: crate::uikit::geometry::Size, bounds: crate::uikit::geometry::Rect) -> crate::uikit::geometry::Rect {
    use crate::uikit::geometry::Rect;
    if aspect.w <= 0.0 || aspect.h <= 0.0 {
        return Rect { x: bounds.x + bounds.w / 2.0, y: bounds.y + bounds.h / 2.0, w: 0.0, h: 0.0 };
    }
    let scale = (bounds.w / aspect.w).min(bounds.h / aspect.h);
    let (w, h) = (aspect.w * scale, aspect.h * scale);
    Rect { x: bounds.x + (bounds.w - w) / 2.0, y: bounds.y + (bounds.h - h) / 2.0, w, h }
}

fn make_rect_with_aspect_ratio(m: &mut Machine) {
    let (dest, (aspect, bounds)): (GuestPtr, (crate::uikit::geometry::Size, crate::uikit::geometry::Rect)) = m.args_stret();
    m.ret_struct(dest, aspect_fit(aspect, bounds));
}

fn time_range_make(m: &mut Machine) {
    let (dest, (v1, t1, f1, e1, v2, t2, f2, e2)): (GuestPtr, TimePair) = m.args_stret();
    let mut b = Vec::with_capacity(48);
    for (v, t, f, e) in [(v1, t1, f1, e1), (v2, t2, f2, e2)] {
        b.extend_from_slice(&v.to_le_bytes());
        b.extend_from_slice(&t.to_le_bytes());
        b.extend_from_slice(&f.to_le_bytes());
        b.extend_from_slice(&e.to_le_bytes());
    }
    m.mem_mut().write_bytes(dest, &b);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CVOpenGLESTextureCacheCreate", texture_cache_create),
    ("_CVOpenGLESTextureCacheCreateTextureFromImage", texture_from_image),
    ("_CVOpenGLESTextureCacheFlush", texture_cache_flush),
    ("_CVOpenGLESTextureGetName", texture_name),
    ("_CVOpenGLESTextureGetTarget", texture_target),
    ("_CVOpenGLESTextureIsFlipped", texture_flipped),
    ("_MTAudioProcessingTapCreate", tap_create),
    ("_MTAudioProcessingTapGetStorage", tap_get_storage),
    ("_MTAudioProcessingTapGetSourceAudio", tap_get_source_audio),
    ("_CVMetalTextureCacheCreate", metal_texture_cache_create),
    ("_CVMetalTextureCacheCreateTextureFromImage", metal_texture_from_image),
    ("_CVMetalTextureCacheFlush", metal_texture_cache_flush),
    ("_CVMetalTextureGetTexture", metal_texture_get_texture),
    ("_CVMetalTextureIsFlipped", metal_texture_flipped),
    ("_CVPixelBufferCreate", pixel_buffer_create),
    ("_CVBufferRelease", buffer_release),
    ("_CVBufferRetain", buffer_retain),
    ("_CVPixelBufferRelease", buffer_release),
    ("_CVPixelBufferRetain", buffer_retain),
    ("_CMTimeMakeWithSeconds", time_make_with_seconds),
    ("_CMTimeCompare", time_compare),
    ("_CMTimeMaximum", time_maximum),
    ("_CMTimeMinimum", time_minimum),
    ("_CMTimeMultiplyByFloat64", time_multiply_float),
    ("_CMTimeRangeMake", time_range_make),
    ("_AVMakeRectWithAspectRatioInsideRect", make_rect_with_aspect_ratio),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct PlayerVcData {
    player: Id,
    view: Id,
    overlay: Id,
    gravity: Id,
    hides_controls: bool,
    disallows_pip: bool,
}

fn player_view_layer_class(m: &mut Machine) {
    let c = objc::class_named(m, "AVPlayerLayer");
    m.ret_u32(c);
}

fn vc_super(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIViewController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn pvc_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = crate::uikit::screen_bounds();
    let frame = [0, 0, b.w.to_bits(), b.h.to_bits()];
    let v = objc::msg_class(m, "AVPlayerLayerView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &frame);
    msg(m, v, "setAutoresizingMask:", &[18]);
    let black = objc::msg_class(m, "UIColor", "blackColor", &[]);
    msg(m, v, "setBackgroundColor:", &[black]);
    let o = objc::msg_class(m, "UIView", "alloc", &[]);
    let o = msg(m, o, "initWithFrame:", &frame);
    msg(m, o, "setAutoresizingMask:", &[18]);
    let clear = objc::msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, o, "setBackgroundColor:", &[clear]);
    msg(m, v, "addSubview:", &[o]);
    let (p, g) = {
        let d = crate::uikit::ext::<PlayerVcData>(m, this);
        d.view = v;
        d.overlay = o;
        (d.player, d.gravity)
    };
    let layer = msg(m, v, "layer", &[]);
    msg(m, layer, "setPlayer:", &[p]);
    if g != NIL {
        msg(m, layer, "setVideoGravity:", &[g]);
    }
    msg(m, this, "setView:", &[v]);
    objc::release(m, v);
}

fn pvc_layer(m: &mut Machine, this: Id) -> Id {
    let v = crate::uikit::ext_get::<PlayerVcData>(m, this).map(|d| d.view).unwrap_or(NIL);
    if v == NIL {
        NIL
    } else {
        msg(m, v, "layer", &[])
    }
}

fn pvc_player(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext::<PlayerVcData>(m, this).player;
    m.ret_u32(r);
}

fn pvc_set_player(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let p = objc::retain(m, p);
    let old = std::mem::replace(&mut crate::uikit::ext::<PlayerVcData>(m, this).player, p);
    objc::release(m, old);
    let layer = pvc_layer(m, this);
    if layer != NIL {
        msg(m, layer, "setPlayer:", &[p]);
    }
}

fn pvc_gravity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let g = crate::uikit::ext::<PlayerVcData>(m, this).gravity;
    let r = if g == NIL { get_or_constant(m, "AVLayerVideoGravityResizeAspect") } else { g };
    m.ret_u32(r);
}

fn pvc_set_gravity(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    let g = if g == NIL { NIL } else { msg(m, g, "copy", &[]) };
    let old = std::mem::replace(&mut crate::uikit::ext::<PlayerVcData>(m, this).gravity, g);
    objc::release(m, old);
    let layer = pvc_layer(m, this);
    if layer != NIL {
        msg(m, layer, "setVideoGravity:", &[g]);
    }
}

fn pvc_ready(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let layer = pvc_layer(m, this);
    let r = layer != NIL && msg(m, layer, "isReadyForDisplay", &[]) & 0xff != 0;
    m.ret_bool(r);
}

fn pvc_overlay(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    msg(m, this, "view", &[]);
    let r = crate::uikit::ext::<PlayerVcData>(m, this).overlay;
    m.ret_u32(r);
}

fn pvc_shows_controls(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !crate::uikit::ext::<PlayerVcData>(m, this).hides_controls;
    m.ret_bool(r);
}

fn pvc_set_shows_controls(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    crate::uikit::ext::<PlayerVcData>(m, this).hides_controls = !v;
}

fn pvc_allows_pip(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !crate::uikit::ext::<PlayerVcData>(m, this).disallows_pip;
    m.ret_bool(r);
}

fn pvc_set_allows_pip(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    crate::uikit::ext::<PlayerVcData>(m, this).disallows_pip = !v;
}

fn pvc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = crate::uikit::ext_take::<PlayerVcData>(m, this) {
        crate::foundation::util::release_all(m, &[d.player, d.overlay, d.gravity]);
    }
    vc_super(m, this, "dealloc", &[]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "AVPlayerLayerView", superclass: Some("UIView"), class_methods: &[("layerClass", player_view_layer_class)], instance_methods: &[] },
    ClassTemplate {
        name: "AVPlayerViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("loadView", pvc_load_view),
            ("player", pvc_player),
            ("setPlayer:", pvc_set_player),
            ("videoGravity", pvc_gravity),
            ("setVideoGravity:", pvc_set_gravity),
            ("isReadyForDisplay", pvc_ready),
            ("contentOverlayView", pvc_overlay),
            ("showsPlaybackControls", pvc_shows_controls),
            ("setShowsPlaybackControls:", pvc_set_shows_controls),
            ("allowsPictureInPicturePlayback", pvc_allows_pip),
            ("setAllowsPictureInPicturePlayback:", pvc_set_allows_pip),
            ("dealloc", pvc_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAsset",
        superclass: Some("NSObject"),
        class_methods: &[("assetWithURL:", asset_with_url)],
        instance_methods: &[
            ("loadValuesAsynchronouslyForKeys:completionHandler:", asset_load_values),
            ("statusOfValueForKey:error:", asset_status_of_value),
            ("cancelLoading", asset_cancel_loading),
            ("duration", asset_duration),
            ("tracks", asset_tracks),
            ("tracksWithMediaType:", asset_tracks_with_type),
            ("isPlayable", asset_playable),
            ("isReadable", asset_playable),
            ("dealloc", asset_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVURLAsset",
        superclass: Some("AVAsset"),
        class_methods: &[("URLAssetWithURL:options:", url_asset_with_url), ("isPlayableExtendedMIMEType:", is_playable_extended_mime), ("audiovisualMIMETypes", audiovisual_mime_types)],
        instance_methods: &[("initWithURL:options:", asset_init_with_url), ("URL", asset_url), ("resourceLoader", asset_resource_loader)],
    },
    ClassTemplate {
        name: "AVAssetTrack",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("mediaType", track_media_type),
            ("naturalSize", track_natural_size),
            ("nominalFrameRate", track_frame_rate),
            ("trackID", track_id),
            ("timeRange", track_time_range),
            ("preferredTransform", track_transform),
            ("asset", track_asset),
            ("estimatedDataRate", track_data_rate),
            ("formatDescriptions", track_format_descriptions),
            ("naturalTimeScale", track_natural_time_scale),
            ("totalSampleDataLength", track_total_sample_data_length),
            ("segments", super::tracksegment::track_segments),
            ("segmentForTrackTime:", super::tracksegment::track_segment_for_time),
        ],
    },
    ClassTemplate {
        name: "AVPlayerItem",
        superclass: Some("NSObject"),
        class_methods: &[("playerItemWithAsset:", item_with_asset), ("playerItemWithURL:", item_with_url)],
        instance_methods: &[
            ("initWithAsset:", item_init_with_asset),
            ("initWithURL:", item_init_with_url),
            ("asset", item_asset),
            ("status", item_status),
            ("error", item_error),
            ("duration", item_duration),
            ("currentTime", item_current_time),
            ("addOutput:", item_add_output),
            ("removeOutput:", item_remove_output),
            ("outputs", item_outputs),
            ("seekToTime:", item_seek),
            ("seekToTime:toleranceBefore:toleranceAfter:", item_seek),
            ("seekToTime:completionHandler:", item_seek_handler),
            ("audioTimePitchAlgorithm", item_pitch_algorithm),
            ("setAudioTimePitchAlgorithm:", item_set_pitch_algorithm),
            ("seekToTime:toleranceBefore:toleranceAfter:completionHandler:", item_seek_tolerance_handler),
            ("cancelPendingSeeks", cancel_pending_seeks),
            ("prerollAtRate:completionHandler:", player_preroll),
            ("cancelPendingPrerolls", player_cancel_prerolls),
            ("_appemulonFinishPrerolls:", player_finish_prerolls),
            ("loadedTimeRanges", item_loaded_ranges),
            ("presentationSize", item_presentation_size),
            ("isPlaybackLikelyToKeepUp", item_likely_to_keep_up),
            ("isPlaybackBufferFull", item_likely_to_keep_up),
            ("isPlaybackBufferEmpty", item_buffer_empty),
            ("audioMix", item_audio_mix),
            ("setAudioMix:", item_set_audio_mix),
            ("tracks", item_tracks),
            ("accessLog", item_access_log),
            ("timedMetadata", item_timed_metadata),
            ("errorLog", item_error_log),
            ("canStepForward", item_can_step),
            ("stepByCount:", item_step),
            ("canStepBackward", item_can_step),
            ("dealloc", item_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVPlayer",
        superclass: Some("NSObject"),
        class_methods: &[("playerWithPlayerItem:", player_with_item), ("playerWithURL:", player_with_url)],
        instance_methods: &[
            ("init", player_init),
            ("initWithPlayerItem:", player_init_with_item),
            ("initWithURL:", player_init_with_url),
            ("currentItem", player_current_item),
            ("replaceCurrentItemWithPlayerItem:", player_replace_item),
            ("play", player_play),
            ("pause", player_pause),
            ("rate", player_rate),
            ("setRate:", player_set_rate),
            ("status", player_status),
            ("error", player_error),
            ("currentTime", player_current_time),
            ("seekToTime:", player_seek),
            ("seekToTime:toleranceBefore:toleranceAfter:", player_seek),
            ("cancelPendingSeeks", cancel_pending_seeks),
            ("seekToTime:completionHandler:", player_seek_handler),
            ("seekToTime:toleranceBefore:toleranceAfter:completionHandler:", player_seek_tolerance_handler),
            ("automaticallyWaitsToMinimizeStalling", player_waits_to_minimize_stalling),
            ("setAutomaticallyWaitsToMinimizeStalling:", player_set_waits_to_minimize_stalling),
            ("volume", player_volume),
            ("setVolume:", player_set_volume),
            ("isMuted", player_muted),
            ("setMuted:", player_set_muted),
            ("allowsExternalPlayback", player_allows_external),
            ("setAllowsExternalPlayback:", player_set_allows_external),
            ("allowsAirPlayVideo", player_allows_external),
            ("setAllowsAirPlayVideo:", player_set_allows_external),
            ("isExternalPlaybackActive", player_external_active),
            ("usesExternalPlaybackWhileExternalScreenIsActive", player_external_while_screen_active),
            ("setUsesExternalPlaybackWhileExternalScreenIsActive:", player_set_external_while_screen_active),
            ("isAirPlayVideoActive", player_external_active),
            ("actionAtItemEnd", player_action_at_end),
            ("setActionAtItemEnd:", player_set_action_at_end),
            ("addPeriodicTimeObserverForInterval:queue:usingBlock:", player_add_periodic),
            ("addBoundaryTimeObserverForTimes:queue:usingBlock:", player_add_boundary),
            ("removeTimeObserver:", player_remove_observer),
            ("dealloc", player_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAssetImageGenerator",
        superclass: Some("NSObject"),
        class_methods: &[("assetImageGeneratorWithAsset:", generator_with_asset)],
        instance_methods: &[
            ("initWithAsset:", generator_init),
            ("asset", generator_asset),
            ("appliesPreferredTrackTransform", generator_applies_transform),
            ("setAppliesPreferredTrackTransform:", generator_set_applies_transform),
            ("maximumSize", generator_max_size),
            ("setMaximumSize:", generator_set_max_size),
            ("requestedTimeToleranceBefore", generator_tolerance_before),
            ("setRequestedTimeToleranceBefore:", generator_set_tolerance_before),
            ("requestedTimeToleranceAfter", generator_tolerance_after),
            ("setRequestedTimeToleranceAfter:", generator_set_tolerance_after),
            ("copyCGImageAtTime:actualTime:error:", generator_copy_image),
            ("dealloc", generator_dealloc),
        ],
    },
    ClassTemplate { name: "MTAudioProcessingTap", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", tap_dealloc)] },
    ClassTemplate {
        name: "AVPlayerItemTrack",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("assetTrack", item_track_asset_track),
            ("isEnabled", item_track_enabled),
            ("setEnabled:", item_track_set_enabled),
            ("currentVideoFrameRate", item_track_frame_rate),
            ("dealloc", item_track_dealloc),
        ],
    },
    ClassTemplate { name: "AVPlayerItemOutput", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "AVPlayerItemVideoOutput",
        superclass: Some("AVPlayerItemOutput"),
        class_methods: &[],
        instance_methods: &[
            ("initWithPixelBufferAttributes:", output_init),
            ("hasNewPixelBufferForItemTime:", output_has_new),
            ("copyPixelBufferForItemTime:itemTimeForDisplay:", output_copy_buffer),
            ("itemTimeForHostTime:", output_time_for_host),
            ("itemTimeForMachAbsoluteTime:", output_time_for_mach),
            ("setDelegate:queue:", output_set_delegate),
            ("delegate", output_delegate),
            ("requestNotificationOfMediaDataChangeWithAdvanceInterval:", output_request_change),
            ("dealloc", output_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAudioMix",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("inputParameters", mix_input_parameters), ("copyWithZone:", mix_copy), ("mutableCopyWithZone:", mix_copy), ("dealloc", mix_dealloc)],
    },
    ClassTemplate { name: "AVMutableAudioMix", superclass: Some("AVAudioMix"), class_methods: &[("audioMix", mix_new)], instance_methods: &[("setInputParameters:", mix_set_input_parameters)] },
    ClassTemplate {
        name: "AVAudioMixInputParameters",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("trackID", params_track_id),
            ("audioTapProcessor", params_tap),
            ("getVolumeRampForTime:startVolume:endVolume:timeRange:", params_get_volume_ramp),
            ("copyWithZone:", params_copy),
            ("mutableCopyWithZone:", params_copy),
            ("dealloc", params_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVMutableAudioMixInputParameters",
        superclass: Some("AVAudioMixInputParameters"),
        class_methods: &[("audioMixInputParameters", params_new), ("audioMixInputParametersWithTrack:", params_new_with_track)],
        instance_methods: &[("setTrackID:", params_set_track_id), ("setVolume:atTime:", params_set_volume), ("setVolumeRampFromStartVolume:toEndVolume:timeRange:", params_set_volume_ramp), ("setAudioTapProcessor:", params_set_tap)],
    },
    ClassTemplate {
        name: "AVPlayerLayer",
        superclass: Some("CALayer"),
        class_methods: &[("playerLayerWithPlayer:", layer_with_player)],
        instance_methods: &[
            ("player", layer_player),
            ("setPlayer:", layer_set_player),
            ("videoGravity", layer_gravity),
            ("setVideoGravity:", layer_set_gravity),
            ("isReadyForDisplay", layer_ready),
            ("videoRect", layer_video_rect),
            ("dealloc", layer_dealloc),
        ],
    },
    ClassTemplate { name: "CVOpenGLESTextureCache", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CVOpenGLESTexture", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", texture_dealloc)] },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn words(t: CmTime) -> Vec<u32> {
        t.bytes().as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()
    }

    #[test]
    fn volume_ramps_are_reported_and_shape_the_volume() {
        let mut b = Bench::new();
        let p = b.class_msg("AVMutableAudioMixInputParameters", "audioMixInputParameters", &[]);
        let mut args = vec![0.5f32.to_bits()];
        args.extend(words(CmTime::new(0, 600)));
        b.msg(p, "setVolume:atTime:", &args);
        let mut args = vec![1.0f32.to_bits(), 0.0f32.to_bits()];
        args.extend(words(CmTime::new(1200, 600)));
        args.extend(words(CmTime::new(1200, 600)));
        b.msg(p, "setVolumeRampFromStartVolume:toEndVolume:timeRange:", &args);
        let (s, e, r) = (b.alloc(4), b.alloc(4), b.alloc(48));
        let ask = |b: &mut Bench, secs: i64| {
            let mut args = words(CmTime::new(secs * 600, 600));
            args.extend([s, e, r]);
            let found = b.msg(p, "getVolumeRampForTime:startVolume:endVolume:timeRange:", &args) & 0xff == 1;
            let range = (CmTime::read(&b.m, r).seconds(), CmTime::read(&b.m, r + 24).seconds());
            (found, f32::from_bits(b.read_u32(s)), f32::from_bits(b.read_u32(e)), range)
        };
        assert_eq!(ask(&mut b, 1), (true, 0.5, 0.5, (0.0, 2.0)));
        assert_eq!(ask(&mut b, 3), (true, 1.0, 0.0, (2.0, 2.0)));
        assert!(!ask(&mut b, 5).0);
        let envelope = Envelope(b.m.objc.host::<MixParamsData>(p).unwrap().ramps.clone());
        assert_eq!(envelope.at(1.0), 0.5);
        assert_eq!(envelope.at(3.0), 0.5);
        assert_eq!(envelope.at(9.0), 0.0);
        assert_eq!(Envelope::default().at(9.0), 1.0);
    }

    #[test]
    fn processing_tap_creation_and_source_audio() {
        let mut b = Bench::new();
        let cb = b.alloc(28);
        b.write(cb, &[0u8; 28]);
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_MTAudioProcessingTapCreate", &[0, cb, 3, out]) as i32, PARAM_ERR);
        assert_eq!(b.call_u32("_MTAudioProcessingTapCreate", &[0, cb, 1, out]), 0);
        let tap = b.read_u32(out);
        assert_eq!(b.call_u32("_MTAudioProcessingTapGetStorage", &[tap]), 0);
        let abl = b.alloc(28);
        let data = [b.alloc(16), b.alloc(16)];
        b.m.mem_mut().write_u32(abl, 2);
        for (k, p) in data.iter().enumerate() {
            let at = abl + 4 + k as u32 * 12;
            b.m.mem_mut().write_u32(at, 1);
            b.m.mem_mut().write_u32(at + 4, 16);
            b.m.mem_mut().write_u32(at + 8, *p);
        }
        let counts = b.alloc(8);
        assert_eq!(b.call_u32("_MTAudioProcessingTapGetSourceAudio", &[tap, 4, abl, counts, 0, counts + 4]) as i32, PARAM_ERR);
        let sound = super::super::mixer::Sound { frames: vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6], rate: 100, mono: false };
        b.m.fw.avplayback.tap_source = TapSource { tap, sound: Some(Arc::new(sound)), pos: 1.0 };
        assert_eq!(b.call_u32("_MTAudioProcessingTapGetSourceAudio", &[tap, 4, abl, counts, 0, counts + 4]), 0);
        assert_eq!(b.read_u32(counts + 4), 2);
        assert_eq!(b.read_u32(counts), TAP_FLAG_END_OF_STREAM);
        assert_eq!(f32::from_bits(b.read_u32(data[0] + 4)), 0.5);
        assert_eq!(f32::from_bits(b.read_u32(data[1])), 0.4);
        assert_eq!(b.read_u32(abl + 8), 8);
        assert_eq!(b.m.fw.avplayback.tap_source.pos, 3.0);
    }

    #[test]
    fn player_view_controller_hosts_a_player_layer() {
        let mut b = Bench::new();
        let vc = b.class_msg("AVPlayerViewController", "alloc", &[]);
        let vc = b.msg(vc, "init", &[]);
        assert_eq!(b.msg(vc, "showsPlaybackControls", &[]) & 0xff, 1);
        b.msg(vc, "setShowsPlaybackControls:", &[0]);
        assert_eq!(b.msg(vc, "showsPlaybackControls", &[]) & 0xff, 0);
        let p = b.class_msg("AVPlayer", "alloc", &[]);
        let p = b.msg(p, "init", &[]);
        b.msg(vc, "setPlayer:", &[p]);
        let v = b.msg(vc, "view", &[]);
        let layer = b.msg(v, "layer", &[]);
        assert_eq!(b.msg(layer, "player", &[]), p);
        assert_ne!(b.msg(vc, "contentOverlayView", &[]), 0);
        let g = b.msg(vc, "videoGravity", &[]);
        assert_eq!(b.string_of(g).as_deref(), Some("AVLayerVideoGravityResizeAspect"));
        assert_eq!(b.msg(vc, "isReadyForDisplay", &[]) & 0xff, 0);
    }

    #[test]
    fn extended_mime_types() {
        assert!(extended_mime_playable("video/mp4"));
        assert!(extended_mime_playable("video/mp4; codecs=\"avc1.42E01E, mp4a.40.2\""));
        assert!(!extended_mime_playable("video/mp4; codecs=\"hvc1.1.6.L93.B0\""));
        assert!(!extended_mime_playable("video/webm"));
        assert!(extended_mime_playable("Audio/MPEG"));
        assert!(!extended_mime_playable("audio/mp4; codecs=\"mp4a.40.5\""));
    }

    #[test]
    fn metal_texture_cache_needs_a_metal_device() {
        let mut b = Bench::new();
        let out = b.alloc(4);
        b.m.mem_mut().write_u32(out, 0x1234);
        assert_eq!(b.call_u32("_CVMetalTextureCacheCreate", &[0, 0, 0, 0, out]) as i32, CV_RETURN_INVALID_ARGUMENT);
        assert_eq!(b.read_u32(out), 0);
        assert_eq!(b.call_u32("_CVMetalTextureGetTexture", &[0]), 0);
    }

    #[test]
    fn image_generator_without_asset_reports_an_error() {
        let mut b = Bench::new();
        let g = b.class_msg("AVAssetImageGenerator", "alloc", &[]);
        let g = b.msg(g, "initWithAsset:", &[0]);
        let err = b.alloc(4);
        let img = b.msg(g, "copyCGImageAtTime:actualTime:error:", &[0, 0, 600, 1, 0, 0, 0, err]);
        assert_eq!(img, 0);
        let e = b.read_u32(err);
        assert_eq!(b.msg(e, "code", &[]) as i32, -11800);
        assert_eq!(b.msg(g, "appliesPreferredTrackTransform", &[]) & 0xff, 0);
    }

    #[test]
    fn player_external_playback_is_allowed_by_default() {
        let mut b = Bench::new();
        let p = b.class_msg("AVPlayer", "alloc", &[]);
        let p = b.msg(p, "init", &[]);
        assert_eq!(b.msg(p, "allowsExternalPlayback", &[]) & 0xff, 1);
        b.msg(p, "setAllowsAirPlayVideo:", &[0]);
        assert_eq!(b.msg(p, "allowsExternalPlayback", &[]) & 0xff, 0);
        assert_eq!(b.msg(p, "isExternalPlaybackActive", &[]) & 0xff, 0);
    }

    #[test]
    fn aspect_rect_is_centered_inside_bounds() {
        let mut b = Bench::new();
        let dest = b.alloc(16);
        let args = [dest, 16f32.to_bits(), 9f32.to_bits(), 10f32.to_bits(), 20f32.to_bits(), 320f32.to_bits(), 480f32.to_bits()];
        b.call_u32("_AVMakeRectWithAspectRatioInsideRect", &args);
        let r: Vec<f32> = (0..4).map(|i| f32::from_bits(b.read_u32(dest + i * 4))).collect();
        assert_eq!(r, vec![10.0, 170.0, 320.0, 180.0]);
    }
}
