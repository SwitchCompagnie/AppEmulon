use crate::foundation::number::NumberData;
use crate::foundation::string::{get_or_constant, to_rust};
use crate::objc::{self, alloc_object, autorelease, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[cfg(windows)]
mod host {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use windows::core::PWSTR;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

    pub struct Frame {
        pub width: u32,
        pub height: u32,
        pub bgra: Vec<u8>,
        pub seq: u64,
    }

    #[derive(Default)]
    pub struct Feed {
        pub frame: Mutex<Option<Frame>>,
        pub error: Mutex<Option<String>>,
        pub stop: AtomicBool,
    }

    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    fn err(what: &str, e: windows::core::Error) -> String {
        format!("Media Foundation {what}: {e}")
    }

    fn sources() -> Result<Vec<IMFActivate>, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| err("startup", e))?;
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| err("attributes", e))?;
            let attrs = attrs.ok_or("Media Foundation: no attribute store")?;
            attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).map_err(|e| err("attributes", e))?;
            let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count = 0u32;
            MFEnumDeviceSources(&attrs, &mut list, &mut count).map_err(|e| err("camera list", e))?;
            let mut out = Vec::new();
            for i in 0..count as usize {
                if let Some(a) = std::ptr::read(list.add(i)) {
                    out.push(a);
                }
            }
            if !list.is_null() {
                CoTaskMemFree(Some(list as *const _));
            }
            Ok(out)
        }
    }

    pub fn names() -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for a in sources()? {
            let mut p = PWSTR::null();
            let mut len = 0u32;
            let name = unsafe {
                match a.GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut p, &mut len) {
                    Ok(()) => {
                        let s = p.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(p.0 as *const _));
                        s
                    }
                    Err(_) => String::new(),
                }
            };
            out.push(name);
        }
        Ok(out)
    }

    pub fn start(index: usize) -> Arc<Feed> {
        let feed = Arc::new(Feed::default());
        let shared = feed.clone();
        std::thread::spawn(move || {
            if let Err(e) = run(index, &shared) {
                if let Ok(mut slot) = shared.error.lock() {
                    *slot = Some(e);
                }
            }
        });
        feed
    }

    fn run(index: usize, feed: &Feed) -> Result<(), String> {
        let list = sources()?;
        let activate = list.get(index).ok_or("the camera is no longer connected")?;
        unsafe {
            let source: IMFMediaSource = activate.ActivateObject().map_err(|e| err("camera activation", e))?;
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| err("attributes", e))?;
            let attrs = attrs.ok_or("Media Foundation: no attribute store")?;
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(|e| err("attributes", e))?;
            let reader = MFCreateSourceReaderFromMediaSource(&source, &attrs).map_err(|e| err("camera reader", e))?;
            let mt = MFCreateMediaType().map_err(|e| err("media type", e))?;
            mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| err("media type", e))?;
            mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| err("media type", e))?;
            reader.SetCurrentMediaType(VIDEO, None, &mt).map_err(|e| err("camera format", e))?;
            let cur = reader.GetCurrentMediaType(VIDEO).map_err(|e| err("camera format", e))?;
            let size = cur.GetUINT64(&MF_MT_FRAME_SIZE).map_err(|e| err("frame size", e))?;
            let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
            let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(w as i32 * 4);
            let mut seq = 0u64;
            while !feed.stop.load(Ordering::Relaxed) {
                let mut flags = 0u32;
                let mut sample: Option<IMFSample> = None;
                reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample)).map_err(|e| err("camera frame", e))?;
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 | MF_SOURCE_READERF_ERROR.0 as u32) != 0 {
                    return Err("the camera stopped delivering frames".into());
                }
                let Some(sample) = sample else { continue };
                let buffer = sample.ConvertToContiguousBuffer().map_err(|e| err("frame buffer", e))?;
                let mut ptr: *mut u8 = std::ptr::null_mut();
                let mut len = 0u32;
                buffer.Lock(&mut ptr, None, Some(&mut len)).map_err(|e| err("frame lock", e))?;
                let src = std::slice::from_raw_parts(ptr, len as usize);
                let pitch = stride.unsigned_abs() as usize;
                let mut bgra = vec![0u8; w * h * 4];
                for y in 0..h {
                    let sy = if stride < 0 { h - 1 - y } else { y };
                    let Some(row) = src.get(sy * pitch..sy * pitch + w * 4) else { break };
                    let out = &mut bgra[y * w * 4..(y + 1) * w * 4];
                    out.copy_from_slice(row);
                    for px in out.chunks_exact_mut(4) {
                        px[3] = 255;
                    }
                }
                let _ = buffer.Unlock();
                seq += 1;
                if let Ok(mut slot) = feed.frame.lock() {
                    *slot = Some(Frame { width: w as u32, height: h as u32, bgra, seq });
                }
            }
            let _ = source.Shutdown();
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod host {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    pub struct Frame {
        pub width: u32,
        pub height: u32,
        pub bgra: Vec<u8>,
        pub seq: u64,
    }

    #[derive(Default)]
    pub struct Feed {
        pub frame: Mutex<Option<Frame>>,
        pub error: Mutex<Option<String>>,
        pub stop: AtomicBool,
    }

    pub fn names() -> Result<Vec<String>, String> {
        Err("PC cameras are only implemented on Windows (Media Foundation)".into())
    }

    pub fn start(_index: usize) -> Arc<Feed> {
        Arc::new(Feed::default())
    }
}

const BGRA: u32 = 0x4247_5241;
const POSITION_BACK: i32 = 1;
const POSITION_FRONT: i32 = 2;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    devices: Option<Vec<Id>>,
    feeds: HashMap<usize, Arc<host::Feed>>,
    running: Vec<Id>,
    pending: HashMap<Id, (Id, Id, Id)>,
    deliver_fn: GuestPtr,
    previews: Vec<Id>,
    #[serde(default)]
    formats: Vec<Id>,
    #[serde(default)]
    mic: Id,
    #[serde(default)]
    mic_format: Id,
    #[serde(default)]
    has_mic: Option<bool>,
    #[serde(default)]
    mic_device_format: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MicDevice {
    locked: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ChannelData {
    average: f32,
    peak: f32,
}

const AUDIO_RATE: f64 = 44100.0;
const AUDIO_CHUNK: usize = 1024;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PreviewData {
    session: Id,
    gravity: Id,
    orientation: i32,
    mirrored: Option<bool>,
    last_seq: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct StillData {
    settings: Id,
    connection: Id,
    capturing: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DeviceData {
    index: usize,
    position: i32,
    #[serde(default)]
    active_format: Option<usize>,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    min_frame: Option<(i64, i32)>,
    #[serde(default)]
    max_frame: Option<(i64, i32)>,
    #[serde(default)]
    subject_area_monitoring: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CaptureFormat {
    width: u32,
    height: u32,
    description: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RateRange {
    min_rate: f64,
    max_rate: f64,
}

const FORMAT_SIZES: [(u32, u32); 7] = [(192, 144), (352, 288), (480, 360), (640, 480), (960, 540), (1280, 720), (1920, 1080)];
const DEFAULT_FORMAT: usize = 5;
const MAX_FRAME_RATE: f64 = 30.0;
const MIN_FRAME_RATE: f64 = 1.0;
const YUV_420V: u32 = 0x3432_3076;
const INPUT_PRIORITY: &str = "AVCaptureSessionPresetInputPriority";

#[derive(serde::Serialize, serde::Deserialize)]
struct InputData {
    device: Id,
    #[serde(default)]
    ports: Vec<Id>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PortData {
    input: Id,
    media: Id,
    enabled: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SessionData {
    preset: Id,
    inputs: Vec<Id>,
    outputs: Vec<Id>,
    running: bool,
    #[serde(default)]
    audio_backlog: Vec<f32>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct OutputData {
    settings: Id,
    discard: bool,
    min_frame: [u32; 6],
    delegate: Id,
    queue: GuestPtr,
    connection: Id,
    last_seq: u64,
    last_time: f64,
    in_flight: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ConnectionData {
    orientation: i32,
    mirrored: bool,
    enabled: bool,
    min_frame: [u32; 6],
    #[serde(default)]
    ports: Vec<Id>,
    #[serde(default)]
    max_frame: [u32; 6],
    #[serde(default = "default_true")]
    auto_mirroring: bool,
    #[serde(default = "default_factor")]
    scale_crop: f32,
    #[serde(default)]
    still: bool,
    #[serde(default)]
    audio: bool,
    #[serde(default)]
    channels: Vec<Id>,
}

fn default_true() -> bool {
    true
}

fn default_factor() -> f32 {
    1.0
}

const MAX_STILL_SCALE_AND_CROP: f32 = 5.0;

fn new_connection(orientation: i32, still: bool) -> ConnectionData {
    ConnectionData { orientation, mirrored: false, enabled: true, min_frame: [0; 6], ports: Vec::new(), max_frame: [0; 6], auto_mirroring: true, scale_crop: 1.0, still, audio: false, channels: Vec::new() }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PixelBufferData {
    base: GuestPtr,
    width: u32,
    height: u32,
    bytes_per_row: u32,
    release: Option<(GuestPtr, GuestPtr)>,
}

fn class(m: &Machine, name: &str) -> Class {
    objc::class_named(m, name)
}

fn devices(m: &mut Machine) -> Vec<Id> {
    if let Some(d) = &m.fw.capture.devices {
        return d.clone();
    }
    let names = match host::names() {
        Ok(n) => n,
        Err(e) => m.crash(&format!("could not list the PC cameras: {e}")),
    };
    let cls = class(m, "AVCaptureDevice");
    let mut out = Vec::new();
    for index in 0..names.len() {
        let position = if names.len() == 1 || index == 1 { POSITION_FRONT } else { POSITION_BACK };
        let d = alloc_object(m, cls);
        m.objc.refcounts.remove(&d);
        m.objc.set_host(d, DeviceData { index, position, active_format: None, locked: false, min_frame: None, max_frame: None, subject_area_monitoring: false });
        out.push(d);
    }
    m.fw.capture.devices = Some(out.clone());
    out
}

fn is_video(m: &mut Machine, media: Id) -> bool {
    media != NIL && to_rust(m, media) == "vide"
}

fn is_audio(m: &mut Machine, media: Id) -> bool {
    media != NIL && to_rust(m, media) == "soun"
}

fn mic_device(m: &mut Machine) -> Option<Id> {
    if m.fw.capture.mic != NIL {
        return Some(m.fw.capture.mic);
    }
    if !*m.fw.capture.has_mic.get_or_insert_with(super::mic::host_has_input) {
        return None;
    }
    let d = alloc_object(m, class(m, "AVCaptureDevice"));
    m.objc.refcounts.remove(&d);
    m.objc.set_host(d, MicDevice { locked: false });
    m.fw.capture.mic = d;
    Some(d)
}

fn is_mic(m: &Machine, d: Id) -> bool {
    m.objc.host::<MicDevice>(d).is_some()
}

fn capture_asbd() -> super::audiofile::Asbd {
    super::audiofile::Asbd::lpcm(AUDIO_RATE as u32, 1, 16, false, false)
}

fn mic_format(m: &mut Machine) -> Id {
    if m.fw.capture.mic_format == NIL {
        m.fw.capture.mic_format = super::coremedia::new_audio_format_of(m, capture_asbd());
    }
    m.fw.capture.mic_format
}

fn mic_capture_format(m: &mut Machine) -> Id {
    if m.fw.capture.mic_device_format == NIL {
        let description = mic_format(m);
        let o = alloc_object(m, class(m, "AVCaptureDeviceFormat"));
        m.objc.refcounts.remove(&o);
        m.objc.set_host(o, CaptureFormat { width: 0, height: 0, description });
        m.fw.capture.mic_device_format = o;
    }
    m.fw.capture.mic_device_format
}

fn device_format_list(m: &mut Machine, device: Id) -> Vec<Id> {
    if is_mic(m, device) {
        vec![mic_capture_format(m)]
    } else {
        formats(m)
    }
}

fn device_data(m: &Machine, d: Id) -> (usize, i32) {
    match m.objc.host::<DeviceData>(d) {
        Some(x) => (x.index, x.position),
        None => m.crash("AVCaptureDevice method on an object that is not a capture device"),
    }
}

fn device_list(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let mut list = devices(m);
    list.extend(mic_device(m));
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn devices_with_media(m: &mut Machine) {
    let (_cls, _sel, media): (Class, Sel, Id) = m.args();
    let list = if is_video(m, media) {
        devices(m)
    } else if is_audio(m, media) {
        mic_device(m).into_iter().collect()
    } else {
        Vec::new()
    };
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn default_device(m: &mut Machine) {
    let (_cls, _sel, media): (Class, Sel, Id) = m.args();
    let r = if is_video(m, media) {
        devices(m).first().copied().unwrap_or(NIL)
    } else if is_audio(m, media) {
        mic_device(m).unwrap_or(NIL)
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn device_unique_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if is_mic(m, this) {
        let r = get_or_constant(m, "com.apple.avfoundation.avcapturedevice.built-in_audio:0");
        m.ret_u32(r);
        return;
    }
    let (index, _) = device_data(m, this);
    let r = get_or_constant(m, &format!("com.apple.avfoundation.avcapturedevice.built-in_video:{index}"));
    m.ret_u32(r);
}

fn device_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let name = if is_mic(m, this) {
        "iPhone Microphone"
    } else if device_data(m, this).1 == POSITION_FRONT {
        "Front Camera"
    } else {
        "Back Camera"
    };
    let r = get_or_constant(m, name);
    m.ret_u32(r);
}

fn device_model_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = get_or_constant(m, if is_mic(m, this) { "com.apple.avfoundation.avcapturedevice.built-in_audio" } else { "com.apple.avfoundation.avcapturedevice.built-in_video" });
    m.ret_u32(r);
}

fn device_position(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let position = if is_mic(m, this) { 0 } else { device_data(m, this).1 };
    m.ret_i32(position);
}

fn device_has_media(m: &mut Machine) {
    let (this, _sel, media): (Id, Sel, Id) = m.args();
    let r = if is_mic(m, this) { is_audio(m, media) } else { is_video(m, media) };
    m.ret_bool(r);
}

fn device_supports_preset(m: &mut Machine) {
    let (_this, _sel, preset): (Id, Sel, Id) = m.args();
    let r = preset != NIL && {
        let p = to_rust(m, preset);
        preset_size(&p).is_some()
    };
    m.ret_bool(r);
}

fn yes(m: &mut Machine) {
    m.ret_bool(true);
}

fn no(m: &mut Machine) {
    m.ret_bool(false);
}

fn zero(m: &mut Machine) {
    m.ret_i32(0);
}

fn lock_for_configuration(m: &mut Machine) {
    let (this, _sel, error): (Id, Sel, GuestPtr) = m.args();
    if error != 0 {
        m.mem_mut().write_u32(error, NIL);
    }
    if let Some(d) = m.objc.host_mut::<DeviceData>(this) {
        d.locked = true;
    }
    if let Some(d) = m.objc.host_mut::<MicDevice>(this) {
        d.locked = true;
    }
    m.ret_bool(true);
}

fn unlock_for_configuration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<DeviceData>(this) {
        d.locked = false;
    }
    if let Some(d) = m.objc.host_mut::<MicDevice>(this) {
        d.locked = false;
    }
}

fn require_lock(m: &mut Machine, this: Id, sel: Sel) {
    if m.objc.host::<DeviceData>(this).is_some_and(|d| !d.locked) || m.objc.host::<MicDevice>(this).is_some_and(|d| !d.locked) {
        let name = m.objc.sel_name(sel).unwrap_or("?").to_string();
        objc::raise_exception(m, "NSGenericException", &format!("*** -[AVCaptureDevice {name}] Cannot be called without first calling lockForConfiguration:"));
    }
}

fn formats(m: &mut Machine) -> Vec<Id> {
    if !m.fw.capture.formats.is_empty() {
        return m.fw.capture.formats.clone();
    }
    let cls = class(m, "AVCaptureDeviceFormat");
    let mut out = Vec::new();
    for (width, height) in FORMAT_SIZES {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        let description = super::coremedia::new_video_format_of(m, YUV_420V, width as i32, height as i32);
        m.objc.set_host(o, CaptureFormat { width, height, description });
        out.push(o);
    }
    m.fw.capture.formats = out.clone();
    out
}

fn format_index_for_size(w: u32, h: u32) -> usize {
    FORMAT_SIZES.iter().position(|s| *s == (w, h)).unwrap_or(DEFAULT_FORMAT)
}

fn running_session_preset(m: &mut Machine, device: Id) -> Option<String> {
    let index = m.objc.host::<DeviceData>(device)?.index;
    for s in m.fw.capture.running.clone() {
        if session_devices(m, s).contains(&index) {
            let p = session(m, s).preset;
            return Some(to_rust(m, p));
        }
    }
    None
}

fn active_format_index(m: &mut Machine, device: Id) -> usize {
    if let Some(i) = m.objc.host::<DeviceData>(device).and_then(|d| d.active_format) {
        return i;
    }
    match running_session_preset(m, device).as_deref().and_then(preset_size) {
        Some((w, h)) => format_index_for_size(w, h),
        None => DEFAULT_FORMAT,
    }
}

fn device_formats(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = device_format_list(m, this);
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn device_active_format(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if is_mic(m, this) {
        let r = mic_capture_format(m);
        m.ret_u32(r);
        return;
    }
    let i = active_format_index(m, this);
    let r = formats(m)[i];
    m.ret_u32(r);
}

fn device_set_active_format(m: &mut Machine) {
    let (this, sel, format): (Id, Sel, Id) = m.args();
    require_lock(m, this, sel);
    let Some(i) = device_format_list(m, this).iter().position(|f| *f == format) else {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVCaptureDevice setActiveFormat:] Unsupported format");
    };
    if is_mic(m, this) {
        return;
    }
    let index = device_data(m, this).0;
    if let Some(d) = m.objc.host_mut::<DeviceData>(this) {
        d.active_format = Some(i);
        d.min_frame = None;
        d.max_frame = None;
    }
    for s in m.fw.capture.running.clone() {
        if session_devices(m, s).contains(&index) {
            let p = get_or_constant(m, INPUT_PRIORITY);
            session(m, s).preset = p;
        }
    }
}

fn default_frame_duration() -> (i64, i32) {
    (1, MAX_FRAME_RATE as i32)
}

fn write_duration(m: &mut Machine, dest: GuestPtr, (value, timescale): (i64, i32)) {
    super::coremedia::CmTime::new(value, timescale).write(m, dest);
}

fn device_min_frame(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = m.objc.host::<DeviceData>(this).and_then(|d| d.min_frame).unwrap_or_else(default_frame_duration);
    write_duration(m, dest, t);
}

fn device_max_frame(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = m.objc.host::<DeviceData>(this).and_then(|d| d.max_frame).unwrap_or_else(default_frame_duration);
    write_duration(m, dest, t);
}

fn checked_duration(m: &mut Machine, sel: Sel, value: i64, timescale: i32, flags: u32) -> Option<(i64, i32)> {
    if flags & 1 == 0 {
        return None;
    }
    let secs = if timescale > 0 && flags & 0x1c == 0 { value as f64 / timescale as f64 } else { f64::NAN };
    if !frame_duration_supported(secs) {
        let name = m.objc.sel_name(sel).unwrap_or("?").to_string();
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[AVCaptureDevice {name}] Unsupported frame duration - use -activeFormat.videoSupportedFrameRateRanges to discover valid ranges"));
    }
    Some((value, timescale))
}

fn frame_duration_supported(secs: f64) -> bool {
    secs.is_finite() && secs >= 1.0 / MAX_FRAME_RATE - 1e-9 && secs <= 1.0 / MIN_FRAME_RATE + 1e-9
}

fn device_set_min_frame(m: &mut Machine) {
    let (this, sel, value, timescale, flags, _epoch): (Id, Sel, i64, i32, u32, i64) = m.args();
    require_lock(m, this, sel);
    let t = checked_duration(m, sel, value, timescale, flags);
    if let Some(d) = m.objc.host_mut::<DeviceData>(this) {
        d.min_frame = t;
    }
}

fn device_subject_area_monitoring(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DeviceData>(this).is_some_and(|d| d.subject_area_monitoring);
    m.ret_bool(r);
}

fn device_set_subject_area_monitoring(m: &mut Machine) {
    let (this, sel, v): (Id, Sel, bool) = m.args();
    require_lock(m, this, sel);
    if let Some(d) = m.objc.host_mut::<DeviceData>(this) {
        d.subject_area_monitoring = v;
    }
}

fn device_set_max_frame(m: &mut Machine) {
    let (this, sel, value, timescale, flags, _epoch): (Id, Sel, i64, i32, u32, i64) = m.args();
    require_lock(m, this, sel);
    let t = checked_duration(m, sel, value, timescale, flags);
    if let Some(d) = m.objc.host_mut::<DeviceData>(this) {
        d.max_frame = t;
    }
}

fn device_frame_interval(m: &mut Machine, index: usize) -> f64 {
    let Some(d) = devices(m).get(index).copied() else { return 0.0 };
    let (value, timescale) = m.objc.host::<DeviceData>(d).and_then(|x| x.min_frame).unwrap_or_else(default_frame_duration);
    if timescale > 0 {
        value as f64 / timescale as f64
    } else {
        0.0
    }
}

fn device_input_size(m: &mut Machine, index: usize) -> Option<(u32, u32)> {
    let d = devices(m).get(index).copied()?;
    let i = active_format_index(m, d);
    Some(FORMAT_SIZES[i])
}

fn capture_format(m: &Machine, this: Id) -> (u32, u32, Id) {
    match m.objc.host::<CaptureFormat>(this) {
        Some(f) => (f.width, f.height, f.description),
        None => m.crash("AVCaptureDeviceFormat method on an object that is not a capture format"),
    }
}

fn is_audio_format(m: &Machine, this: Id) -> bool {
    super::coremedia::audio_format(m, capture_format(m, this).2).is_some()
}

fn format_media_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = get_or_constant(m, if is_audio_format(m, this) { "soun" } else { "vide" });
    m.ret_u32(r);
}

fn format_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = capture_format(m, this).2;
    m.ret_u32(r);
}

fn format_rate_ranges(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if is_audio_format(m, this) {
        let r = crate::foundation::array::new_array_autoreleased(m, &[]);
        m.ret_u32(r);
        return;
    }
    let cls = class(m, "AVFrameRateRange");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, RateRange { min_rate: MIN_FRAME_RATE, max_rate: MAX_FRAME_RATE });
    let o = autorelease(m, o);
    let r = crate::foundation::array::new_array_autoreleased(m, &[o]);
    m.ret_u32(r);
}

fn format_max_zoom(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f32(1.0);
}

fn format_still_dimensions(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h, _) = capture_format(m, this);
    m.ret_words(dest, &[w, h]);
}

fn rate_range(m: &Machine, this: Id) -> (f64, f64) {
    m.objc.host::<RateRange>(this).map(|r| (r.min_rate, r.max_rate)).unwrap_or((0.0, 0.0))
}

fn range_min_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = rate_range(m, this).0;
    m.ret_f64(r);
}

fn range_max_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = rate_range(m, this).1;
    m.ret_f64(r);
}

fn range_min_duration(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let max = rate_range(m, this).1;
    write_duration(m, dest, (1, max as i32));
}

fn range_max_duration(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let min = rate_range(m, this).0;
    write_duration(m, dest, (1, min as i32));
}

fn range_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::free_object(m, this);
}

fn noop(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn unsupported_setting(m: &mut Machine) {
    let (_this, sel, mode): (Id, Sel, i32) = m.args();
    let name = m.objc.sel_name(sel).unwrap_or("?").to_string();
    m.crash(&format!("-[AVCaptureDevice {name}] with mode {mode} is not supported by the PC camera"));
}

fn preset_size(p: &str) -> Option<(u32, u32)> {
    Some(match p {
        "AVCaptureSessionPresetHigh" | "AVCaptureSessionPreset1280x720" => (1280, 720),
        "AVCaptureSessionPreset1920x1080" => (1920, 1080),
        "AVCaptureSessionPreset640x480" => (640, 480),
        "AVCaptureSessionPresetMedium" => (480, 360),
        "AVCaptureSessionPresetLow" => (192, 144),
        "AVCaptureSessionPreset352x288" => (352, 288),
        "AVCaptureSessionPresetiFrame960x540" => (960, 540),
        "AVCaptureSessionPresetiFrame1280x720" => (1280, 720),
        _ => return None,
    })
}

fn input_init(m: &mut Machine, this: Id, device: Id, error: GuestPtr) -> Id {
    if device == NIL || (m.objc.host::<DeviceData>(device).is_none() && !is_mic(m, device)) {
        m.crash("AVCaptureDeviceInput created without a capture device");
    }
    let d = objc::retain(m, device);
    let port = alloc_object(m, class(m, "AVCaptureInputPort"));
    let media = get_or_constant(m, if is_mic(m, device) { "soun" } else { "vide" });
    m.objc.set_host(port, PortData { input: this, media, enabled: true });
    m.objc.set_host(this, InputData { device: d, ports: vec![port] });
    if error != 0 {
        m.mem_mut().write_u32(error, NIL);
    }
    this
}

fn input_with_device(m: &mut Machine) {
    let (cls, _sel, device, error): (Class, Sel, Id, GuestPtr) = m.args();
    let o = alloc_object(m, cls);
    let o = input_init(m, o, device, error);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn input_init_with_device(m: &mut Machine) {
    let (this, _sel, device, error): (Id, Sel, Id, GuestPtr) = m.args();
    let r = input_init(m, this, device, error);
    m.ret_u32(r);
}

fn input_device(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<InputData>(this).map(|d| d.device).unwrap_or(NIL);
    m.ret_u32(r);
}

fn input_ports(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let ports = m.objc.host::<InputData>(this).map(|d| d.ports.clone()).unwrap_or_default();
    let r = crate::foundation::array::new_array_autoreleased(m, &ports);
    m.ret_u32(r);
}

fn input_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((d, ports)) = m.objc.host::<InputData>(this).map(|d| (d.device, d.ports.clone())) {
        objc::release(m, d);
        for p in ports {
            if let Some(x) = m.objc.host_mut::<PortData>(p) {
                x.input = NIL;
            }
            objc::release(m, p);
        }
    }
    objc::free_object(m, this);
}

fn port(m: &mut Machine, this: Id) -> &mut PortData {
    if m.objc.host::<PortData>(this).is_none() {
        m.crash("AVCaptureInputPort method on an object that is not a capture input port");
    }
    m.objc.host_mut::<PortData>(this).expect("input port")
}

fn port_input(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = port(m, this).input;
    m.ret_u32(r);
}

fn port_media_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = port(m, this).media;
    m.ret_u32(r);
}

fn port_format_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let input = port(m, this).input;
    let device = m.objc.host::<InputData>(input).map(|d| d.device).unwrap_or(NIL);
    if device == NIL {
        m.ret_u32(NIL);
        return;
    }
    if is_mic(m, device) {
        let r = mic_format(m);
        m.ret_u32(r);
        return;
    }
    let i = active_format_index(m, device);
    let f = formats(m)[i];
    let r = capture_format(m, f).2;
    m.ret_u32(r);
}

fn port_is_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = port(m, this).enabled;
    m.ret_bool(r);
}

fn port_set_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    port(m, this).enabled = v;
}

fn output_connection(m: &Machine, output: Id) -> Id {
    m.objc.host::<OutputData>(output).map(|d| d.connection).or_else(|| m.objc.host::<StillData>(output).map(|d| d.connection)).unwrap_or(NIL)
}

fn input_ports_of(m: &Machine, inputs: &[Id]) -> Vec<Id> {
    inputs.iter().filter_map(|i| m.objc.host::<InputData>(*i)).flat_map(|d| d.ports.iter().copied()).collect()
}

fn port_is_audio(m: &mut Machine, p: Id) -> bool {
    let media = m.objc.host::<PortData>(p).map(|d| d.media).unwrap_or(NIL);
    is_audio(m, media)
}

fn connect_ports(m: &mut Machine, conn: Id, ports: &[Id]) {
    let Some(audio) = m.objc.host::<ConnectionData>(conn).map(|c| c.audio) else { return };
    let mut matching = Vec::new();
    for p in ports {
        if port_is_audio(m, *p) == audio {
            matching.push(*p);
        }
    }
    let fresh: Vec<Id> = match m.objc.host::<ConnectionData>(conn) {
        Some(c) => matching.into_iter().filter(|p| !c.ports.contains(p)).collect(),
        None => return,
    };
    for p in &fresh {
        objc::retain(m, *p);
    }
    if let Some(c) = m.objc.host_mut::<ConnectionData>(conn) {
        c.ports.extend(fresh);
    }
}

fn disconnect_ports(m: &mut Machine, conn: Id, ports: &[Id]) {
    let gone: Vec<Id> = match m.objc.host_mut::<ConnectionData>(conn) {
        Some(c) => {
            let gone = c.ports.iter().copied().filter(|p| ports.contains(p)).collect();
            c.ports.retain(|p| !ports.contains(p));
            gone
        }
        None => return,
    };
    crate::foundation::util::release_all(m, &gone);
}

fn session(m: &mut Machine, this: Id) -> &mut SessionData {
    if m.objc.host::<SessionData>(this).is_none() {
        let preset = get_or_constant(m, "AVCaptureSessionPresetHigh");
        m.objc.set_host(this, SessionData { preset, inputs: Vec::new(), outputs: Vec::new(), running: false, audio_backlog: Vec::new() });
    }
    m.objc.host_mut::<SessionData>(this).expect("session")
}

fn session_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    session(m, this);
    m.ret_u32(this);
}

fn session_preset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = session(m, this).preset;
    m.ret_u32(r);
}

fn session_can_set_preset(m: &mut Machine) {
    let (_this, _sel, preset): (Id, Sel, Id) = m.args();
    let r = preset != NIL && {
        let p = to_rust(m, preset);
        preset_size(&p).is_some()
    };
    m.ret_bool(r);
}

fn session_set_preset(m: &mut Machine) {
    let (this, _sel, preset): (Id, Sel, Id) = m.args();
    let p = if preset == NIL { String::new() } else { to_rust(m, preset) };
    if preset_size(&p).is_none() {
        m.crash(&format!("AVCaptureSession preset {p:?} is not implemented yet"));
    }
    let v = get_or_constant(m, &p);
    session(m, this).preset = v;
    let all = devices(m);
    for index in session_devices(m, this) {
        if let Some(d) = all.get(index).and_then(|d| m.objc.host_mut::<DeviceData>(*d)) {
            d.active_format = None;
        }
    }
}

fn session_can_add(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let s = session(m, this);
    let r = o != NIL && !s.inputs.contains(&o) && !s.outputs.contains(&o);
    m.ret_bool(r);
}

fn session_add_input(m: &mut Machine) {
    let (this, _sel, input): (Id, Sel, Id) = m.args();
    if m.objc.host::<InputData>(input).is_none() {
        m.crash("-[AVCaptureSession addInput:] with an object that is not a capture device input");
    }
    let i = objc::retain(m, input);
    session(m, this).inputs.push(i);
    let ports = input_ports_of(m, &[input]);
    let outputs = session(m, this).outputs.clone();
    for o in outputs {
        let c = output_connection(m, o);
        connect_ports(m, c, &ports);
    }
}

fn session_add_output(m: &mut Machine) {
    let (this, _sel, output): (Id, Sel, Id) = m.args();
    if objc::is_kind_of(m, output, "AVCaptureStillImageOutput") {
        still(m, output);
    } else if m.objc.host::<OutputData>(output).is_none() {
        output_data(m, output);
    }
    let o = objc::retain(m, output);
    session(m, this).outputs.push(o);
    let inputs = session(m, this).inputs.clone();
    let ports = input_ports_of(m, &inputs);
    let c = output_connection(m, output);
    connect_ports(m, c, &ports);
}

fn session_remove(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let (inputs, outputs) = {
        let s = session(m, this);
        (s.inputs.clone(), s.outputs.clone())
    };
    if inputs.contains(&o) {
        let ports = input_ports_of(m, &[o]);
        for out in outputs {
            let c = output_connection(m, out);
            disconnect_ports(m, c, &ports);
        }
    } else if outputs.contains(&o) {
        let ports = input_ports_of(m, &inputs);
        let c = output_connection(m, o);
        disconnect_ports(m, c, &ports);
    }
    let s = session(m, this);
    let before = s.inputs.len() + s.outputs.len();
    s.inputs.retain(|x| *x != o);
    s.outputs.retain(|x| *x != o);
    if s.inputs.len() + s.outputs.len() != before {
        objc::release(m, o);
    }
}

fn session_inputs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = session(m, this).inputs.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn session_outputs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = session(m, this).outputs.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn session_devices(m: &mut Machine, this: Id) -> Vec<usize> {
    let inputs = session(m, this).inputs.clone();
    inputs
        .iter()
        .filter_map(|i| m.objc.host::<InputData>(*i).map(|d| d.device))
        .filter_map(|d| m.objc.host::<DeviceData>(d).map(|x| x.index))
        .collect()
}

fn session_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if session(m, this).running {
        return;
    }
    for index in session_devices(m, this) {
        if !m.fw.capture.feeds.contains_key(&index) {
            let feed = host::start(index);
            m.fw.capture.feeds.insert(index, feed);
        }
    }
    if session_has_mic(m, this) {
        if let Err(e) = super::mic::start(m) {
            eprintln!("appemulon: AVCaptureSession audio input: {e}");
        }
    }
    session(m, this).running = true;
    let s = objc::retain(m, this);
    m.fw.capture.running.push(s);
}

fn stop_session(m: &mut Machine, this: Id) {
    if !session(m, this).running {
        return;
    }
    session(m, this).running = false;
    m.fw.capture.running.retain(|s| *s != this);
    let mut still: Vec<usize> = Vec::new();
    for s in m.fw.capture.running.clone() {
        still.extend(session_devices(m, s));
    }
    for index in session_devices(m, this) {
        if !still.contains(&index) {
            if let Some(feed) = m.fw.capture.feeds.remove(&index) {
                feed.stop.store(true, Ordering::Relaxed);
            }
        }
    }
    objc::release(m, this);
}

fn session_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    stop_session(m, this);
}

fn session_is_running(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = session(m, this).running;
    m.ret_bool(r);
}

fn session_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<SessionData>(this) {
        let all: Vec<Id> = d.inputs.iter().chain(d.outputs.iter()).copied().collect();
        crate::foundation::util::release_all(m, &all);
    }
    objc::free_object(m, this);
}

fn output_data(m: &mut Machine, this: Id) -> &mut OutputData {
    if m.objc.host::<OutputData>(this).is_none() {
        let conn = alloc_object(m, class(m, "AVCaptureConnection"));
        let mut data = new_connection(3, false);
        if objc::is_kind_of(m, this, "AVCaptureAudioDataOutput") {
            data.audio = true;
            for _ in 0..capture_asbd().channels {
                let ch = alloc_object(m, class(m, "AVCaptureAudioChannel"));
                m.objc.set_host(ch, ChannelData { average: super::mic::power_db(0.0), peak: super::mic::power_db(0.0) });
                data.channels.push(ch);
            }
        }
        m.objc.set_host(conn, data);
        m.objc.set_host(this, OutputData { settings: NIL, discard: true, min_frame: [0; 6], delegate: NIL, queue: 0, connection: conn, last_seq: 0, last_time: 0.0, in_flight: 0 });
    }
    m.objc.host_mut::<OutputData>(this).expect("output")
}

fn output_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    output_data(m, this);
    m.ret_u32(this);
}

fn settings_format(m: &mut Machine, settings: Id) -> Option<u32> {
    if settings == NIL {
        return None;
    }
    let v = crate::foundation::dictionary::get_str(m, settings, "PixelFormatType");
    if v == NIL {
        return None;
    }
    crate::foundation::number::number_of(m, v).map(|n| n.as_i64() as u32)
}

fn output_video_settings(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output_data(m, this).settings;
    m.ret_u32(r);
}

fn output_set_video_settings(m: &mut Machine) {
    let (this, _sel, settings): (Id, Sel, Id) = m.args();
    if let Some(f) = settings_format(m, settings) {
        if f != BGRA {
            let s = String::from_utf8_lossy(&f.to_be_bytes()).into_owned();
            m.crash(&format!("camera pixel format '{s}' is not implemented yet (only kCVPixelFormatType_32BGRA is)"));
        }
    }
    let s = if settings == NIL { NIL } else { msg(m, settings, "copy", &[]) };
    let old = std::mem::replace(&mut output_data(m, this).settings, s);
    objc::release(m, old);
}

fn output_pixel_formats(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let n = crate::foundation::number::new_number_autoreleased(m, NumberData::UInt(BGRA as u64));
    let r = crate::foundation::array::new_array_autoreleased(m, &[n]);
    m.ret_u32(r);
}

fn output_discards(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output_data(m, this).discard;
    m.ret_bool(r);
}

fn output_set_discards(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    output_data(m, this).discard = v;
}

fn output_min_frame(m: &mut Machine) {
    let (out, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = output_data(m, this).min_frame;
    for (i, w) in t.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *w);
    }
}

fn output_set_min_frame(m: &mut Machine) {
    let (this, _sel, a, b, c, d, e, f): (Id, Sel, u32, u32, u32, u32, u32, u32) = m.args();
    output_data(m, this).min_frame = [a, b, c, d, e, f];
}

fn output_set_delegate(m: &mut Machine) {
    let (this, _sel, delegate, queue): (Id, Sel, Id, GuestPtr) = m.args();
    if delegate != NIL && queue == 0 {
        m.crash("-[AVCaptureVideoDataOutput setSampleBufferDelegate:queue:] with a NULL queue");
    }
    if queue != 0 {
        crate::libc::dispatch::retain_obj(m, queue);
    }
    let d = output_data(m, this);
    let old = std::mem::replace(&mut d.queue, queue);
    d.delegate = delegate;
    if old != 0 {
        crate::libc::dispatch::release_obj(m, old);
    }
}

fn output_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output_data(m, this).delegate;
    m.ret_u32(r);
}

fn output_queue(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = output_data(m, this).queue;
    m.ret_u32(r);
}

fn output_connections(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = output_data(m, this).connection;
    let r = crate::foundation::array::new_array_autoreleased(m, &[c]);
    m.ret_u32(r);
}

fn output_connection_with_media(m: &mut Machine) {
    let (this, _sel, media): (Id, Sel, Id) = m.args();
    let c = output_data(m, this).connection;
    let audio = m.objc.host::<ConnectionData>(c).is_some_and(|d| d.audio);
    let r = if (audio && is_audio(m, media)) || (!audio && is_video(m, media)) { c } else { NIL };
    m.ret_u32(r);
}

fn output_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((settings, conn, queue)) = m.objc.host::<OutputData>(this).map(|d| (d.settings, d.connection, d.queue)) {
        objc::release(m, settings);
        objc::release(m, conn);
        if queue != 0 {
            crate::libc::dispatch::release_obj(m, queue);
        }
    }
    objc::free_object(m, this);
}

fn conn(m: &mut Machine, this: Id) -> &mut ConnectionData {
    if m.objc.host::<ConnectionData>(this).is_none() {
        m.crash("AVCaptureConnection method on an object that is not a capture connection");
    }
    m.objc.host_mut::<ConnectionData>(this).expect("connection")
}

fn conn_orientation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = conn(m, this).orientation;
    m.ret_i32(r);
}

fn conn_set_orientation(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    if !(1..=4).contains(&v) {
        m.crash(&format!("invalid AVCaptureVideoOrientation {v}"));
    }
    conn(m, this).orientation = v;
}

fn conn_mirrored(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = conn(m, this).mirrored;
    m.ret_bool(r);
}

fn conn_set_mirrored(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    conn(m, this).mirrored = v;
}

fn conn_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = conn(m, this).enabled;
    m.ret_bool(r);
}

fn conn_set_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    conn(m, this).enabled = v;
}

fn conn_min_frame(m: &mut Machine) {
    let (out, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = conn(m, this).min_frame;
    for (i, w) in t.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *w);
    }
}

fn conn_set_min_frame(m: &mut Machine) {
    let (this, _sel, a, b, c, d, e, f): (Id, Sel, u32, u32, u32, u32, u32, u32) = m.args();
    conn(m, this).min_frame = [a, b, c, d, e, f];
}

fn conn_max_frame(m: &mut Machine) {
    let (out, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = conn(m, this).max_frame;
    for (i, w) in t.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *w);
    }
}

fn conn_set_max_frame(m: &mut Machine) {
    let (this, _sel, a, b, c, d, e, f): (Id, Sel, u32, u32, u32, u32, u32, u32) = m.args();
    conn(m, this).max_frame = [a, b, c, d, e, f];
}

fn conn_auto_mirroring(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = conn(m, this).auto_mirroring;
    m.ret_bool(r);
}

fn conn_set_auto_mirroring(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    let c = conn(m, this);
    c.auto_mirroring = v;
    if v {
        c.mirrored = false;
    }
}

fn max_scale_crop(c: &ConnectionData) -> f32 {
    if c.still {
        MAX_STILL_SCALE_AND_CROP
    } else {
        1.0
    }
}

fn conn_scale_crop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = conn(m, this).scale_crop;
    m.ret_f32(r);
}

fn conn_max_scale_crop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = max_scale_crop(conn(m, this));
    m.ret_f32(r);
}

fn conn_set_scale_crop(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    let max = max_scale_crop(conn(m, this));
    if !(1.0..=max).contains(&v) {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[AVCaptureConnection setVideoScaleAndCropFactor:] {v} is out of range [1.0, {max}]"));
    }
    conn(m, this).scale_crop = v;
}

fn conn_input_ports(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let ports = conn(m, this).ports.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &ports);
    m.ret_u32(r);
}

fn conn_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (ports, channels) = m.objc.host::<ConnectionData>(this).map(|c| (c.ports.clone(), c.channels.clone())).unwrap_or_default();
    crate::foundation::util::release_all(m, &ports);
    crate::foundation::util::release_all(m, &channels);
    objc::free_object(m, this);
}

fn conn_is_video(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !conn(m, this).audio;
    m.ret_bool(r);
}

fn conn_audio_channels(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let channels = conn(m, this).channels.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &channels);
    m.ret_u32(r);
}

fn channel(m: &Machine, this: Id) -> &ChannelData {
    match m.objc.host::<ChannelData>(this) {
        Some(c) => c,
        None => m.crash(&format!("{this:#x} is not an AVCaptureAudioChannel")),
    }
}

fn channel_average(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = channel(m, this).average;
    m.ret_f32(r);
}

fn channel_peak(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = channel(m, this).peak;
    m.ret_f32(r);
}

fn session_has_mic(m: &mut Machine, s: Id) -> bool {
    let inputs = session(m, s).inputs.clone();
    inputs.iter().filter_map(|i| m.objc.host::<InputData>(*i).map(|d| d.device)).any(|d| is_mic(m, d))
}

fn levels(samples: &[f32]) -> (f32, f32) {
    let n = samples.len().max(1) as f64;
    let rms = (samples.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / n).sqrt() as f32;
    let peak = samples.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    (super::mic::power_db(rms), super::mic::power_db(peak))
}

fn is_audio_output(m: &Machine, o: Id) -> bool {
    m.objc.host::<OutputData>(o).and_then(|d| m.objc.host::<ConnectionData>(d.connection)).is_some_and(|c| c.audio)
}

fn feed_audio(m: &mut Machine, s: Id, samples: Vec<f32>) {
    let now = m.now_seconds();
    let outputs: Vec<Id> = session(m, s).outputs.clone().into_iter().filter(|o| is_audio_output(m, *o)).collect();
    let mut queued = {
        let d = session(m, s);
        d.audio_backlog.extend(samples);
        d.audio_backlog.len()
    };
    while queued >= AUDIO_CHUNK {
        let chunk: Vec<f32> = session(m, s).audio_backlog.drain(..AUDIO_CHUNK).collect();
        let start = now - queued as f64 / AUDIO_RATE;
        queued -= AUDIO_CHUNK;
        let (average, peak) = levels(&chunk);
        let bytes: Vec<u8> = chunk.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()).collect();
        for &o in &outputs {
            let Some((delegate, queue, connection)) = m.objc.host::<OutputData>(o).map(|d| (d.delegate, d.queue, d.connection)) else { continue };
            let Some((enabled, channels)) = m.objc.host::<ConnectionData>(connection).map(|c| (c.enabled, c.channels.clone())) else { continue };
            if !enabled {
                continue;
            }
            for ch in channels {
                if let Some(c) = m.objc.host_mut::<ChannelData>(ch) {
                    c.average = average;
                    c.peak = peak;
                }
            }
            if delegate == NIL || queue == 0 {
                continue;
            }
            let pts = super::coremedia::CmTime::new((start * AUDIO_RATE).round() as i64, AUDIO_RATE as i32);
            let sb = super::coremedia::new_audio_sample(m, capture_asbd(), vec![bytes.clone()], AUDIO_CHUNK as u32, pts);
            m.fw.capture.pending.insert(sb, (delegate, o, connection));
            if m.fw.capture.deliver_fn == 0 {
                m.fw.capture.deliver_fn = crate::dyld::host_fn_trampoline(m, "<camera frame delivery>", deliver);
            }
            let f = m.fw.capture.deliver_fn;
            crate::libc::dispatch::async_function(m, queue, f, sb);
        }
    }
}

fn port_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::free_object(m, this);
}

fn seconds(t: [u32; 6]) -> f64 {
    let value = (t[0] as u64 | ((t[1] as u64) << 32)) as i64;
    let scale = t[2] as i32;
    if t[3] & 1 == 0 || scale <= 0 {
        return 0.0;
    }
    value as f64 / scale as f64
}

fn pixel_buffer_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    super::coremedia::drop_attachments(m, this);
    match m.objc.host::<PixelBufferData>(this).map(|d| (d.base, d.release)) {
        Some((base, None)) => {
            m.heap.free(base);
        }
        Some((base, Some((cb, refcon)))) if cb != 0 => {
            m.call_guest(cb, &[refcon, base]);
        }
        _ => {}
    }
    objc::free_object(m, this);
}

fn camera_pixel(frame: &host::Frame, u: f32, v: f32) -> [u8; 4] {
    let x = ((u * frame.width as f32) as u32).min(frame.width - 1);
    let y = ((v * frame.height as f32) as u32).min(frame.height - 1);
    let i = ((y * frame.width + x) * 4) as usize;
    [frame.bgra[i], frame.bgra[i + 1], frame.bgra[i + 2], frame.bgra[i + 3]]
}

fn device_turns(device_orientation: i32) -> u32 {
    match device_orientation {
        3 => 0,
        4 => 2,
        2 => 3,
        _ => 1,
    }
}

fn video_turns(video_orientation: i32) -> u32 {
    match video_orientation {
        1 => 1,
        2 => 3,
        4 => 2,
        _ => 0,
    }
}

fn render_frame(frame: &host::Frame, w: u32, h: u32, d_turns: u32, o_turns: u32, mirrored: bool, zoom: f32) -> (u32, u32, Vec<u8>) {
    let (sw, sh) = if d_turns % 2 == 1 { (h as f32, w as f32) } else { (w as f32, h as f32) };
    let (ow, oh) = if o_turns % 2 == 1 { (h, w) } else { (w, h) };
    let net = (d_turns + 4 - o_turns) % 4;
    let (fw, fh) = (frame.width as f32, frame.height as f32);
    let scale = (sw / fw).max(sh / fh) * zoom.max(1.0);
    let (cw, ch) = (sw / scale / fw, sh / scale / fh);
    let (cx, cy) = ((1.0 - cw) * 0.5, (1.0 - ch) * 0.5);
    let mut out = vec![0u8; (ow * oh * 4) as usize];
    for y in 0..oh {
        for x in 0..ow {
            let sx = if mirrored { ow - 1 - x } else { x } as f32;
            let sy = y as f32;
            let (px, py) = match net {
                0 => (sx, sy),
                1 => (sw - 1.0 - sy, sx),
                2 => (sw - 1.0 - sx, sh - 1.0 - sy),
                _ => (sy, sh - 1.0 - sx),
            };
            let p = camera_pixel(frame, cx + (px + 0.5) / sw * cw, cy + (py + 0.5) / sh * ch);
            let i = ((y * ow + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&p);
        }
    }
    (ow, oh, out)
}

fn new_sample_buffer(m: &mut Machine, bgra: &[u8], w: u32, h: u32) -> Id {
    let pb = new_pixel_buffer(m, bgra, w, h);
    let pts = super::coremedia::host_time(m);
    let sb = super::coremedia::new_image_sample(m, pb, pts);
    objc::release(m, pb);
    sb
}

fn deliver(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let Some((delegate, output, connection)) = m.fw.capture.pending.remove(&sb) else {
        m.crash("camera frame delivered twice");
    };
    if let Some(d) = m.objc.host_mut::<OutputData>(output) {
        d.in_flight = d.in_flight.saturating_sub(1);
    }
    if delegate != NIL {
        msg(m, delegate, "captureOutput:didOutputSampleBuffer:fromConnection:", &[output, sb, connection]);
    }
    objc::release(m, sb);
}

pub fn tick(m: &mut Machine) {
    if m.fw.capture.running.is_empty() {
        return;
    }
    for (index, feed) in m.fw.capture.feeds.clone() {
        let e = feed.error.lock().ok().and_then(|e| e.clone());
        if let Some(e) = e {
            m.crash(&format!("the PC camera {index} failed: {e}"));
        }
    }
    let now = m.now_seconds();
    for s in m.fw.capture.running.clone() {
        if session_has_mic(m, s) {
            let samples = super::mic::read_available(m, AUDIO_RATE);
            feed_audio(m, s, samples);
        }
        let Some(index) = session_devices(m, s).first().copied() else { continue };
        let Some(feed) = m.fw.capture.feeds.get(&index).cloned() else { continue };
        let Some((w, h)) = session_size(m, s) else { continue };
        let device_interval = device_frame_interval(m, index);
        for output in session(m, s).outputs.clone() {
            let Some((delegate, queue, settings, conn_id, last_seq, last_time, in_flight, discard, min_frame)) =
                m.objc.host::<OutputData>(output).map(|d| (d.delegate, d.queue, d.settings, d.connection, d.last_seq, d.last_time, d.in_flight, d.discard, d.min_frame))
            else {
                continue;
            };
            if delegate == NIL || queue == 0 || m.objc.host::<ConnectionData>(conn_id).is_some_and(|c| c.audio) {
                continue;
            }
            let (enabled, conn_min, video_orientation, mirrored) = m.objc.host::<ConnectionData>(conn_id).map(|c| (c.enabled, c.min_frame, c.orientation, c.mirrored)).unwrap_or((true, [0; 6], 3, false));
            if !enabled || (discard && in_flight > 0) {
                continue;
            }
            let interval = seconds(min_frame).max(seconds(conn_min)).max(device_interval);
            if now - last_time < interval {
                continue;
            }
            if settings_format(m, settings) != Some(BGRA) {
                m.crash("the camera output uses the default 420v YpCbCr pixel format, which is not implemented yet (only kCVPixelFormatType_32BGRA is)");
            }
            let d_turns = device_turns(m.fw.uikit.device_orientation);
            let o_turns = video_turns(video_orientation);
            let rendered = {
                let Ok(slot) = feed.frame.lock() else { continue };
                match slot.as_ref() {
                    Some(f) if f.seq != last_seq && f.width > 0 && f.height > 0 => Some((f.seq, render_frame(f, w, h, d_turns, o_turns, mirrored, 1.0))),
                    _ => None,
                }
            };
            let Some((seq, (bw, bh, bgra))) = rendered else { continue };
            let sb = new_sample_buffer(m, &bgra, bw, bh);
            if let Some(d) = m.objc.host_mut::<OutputData>(output) {
                d.last_seq = seq;
                d.last_time = now;
                d.in_flight += 1;
            }
            m.fw.capture.pending.insert(sb, (delegate, output, conn_id));
            if m.fw.capture.deliver_fn == 0 {
                m.fw.capture.deliver_fn = crate::dyld::host_fn_trampoline(m, "<camera frame delivery>", deliver);
            }
            let f = m.fw.capture.deliver_fn;
            crate::libc::dispatch::async_function(m, queue, f, sb);
        }
    }
    update_previews(m);
}

fn session_size(m: &mut Machine, s: Id) -> Option<(u32, u32)> {
    let preset = session(m, s).preset;
    let p = to_rust(m, preset);
    if p == INPUT_PRIORITY {
        let index = session_devices(m, s).first().copied()?;
        device_input_size(m, index)
    } else {
        preset_size(&p)
    }
}

fn session_feed(m: &mut Machine, s: Id) -> Option<(Arc<host::Feed>, i32)> {
    let index = session_devices(m, s).first().copied()?;
    let position = devices(m).get(index).map(|d| device_data(m, *d).1).unwrap_or(POSITION_BACK);
    m.fw.capture.feeds.get(&index).cloned().map(|f| (f, position))
}

fn update_previews(m: &mut Machine) {
    for layer in m.fw.capture.previews.clone() {
        let Some((s, orientation, mirrored, last_seq)) = crate::uikit::ext_get::<PreviewData>(m, layer).map(|d| (d.session, d.orientation, d.mirrored, d.last_seq)) else { continue };
        if s == NIL || !session(m, s).running {
            continue;
        }
        let Some((feed, position)) = session_feed(m, s) else { continue };
        let Some((w, h)) = session_size(m, s) else { continue };
        let scale = (640.0 / w.max(h) as f32).min(1.0);
        let (w, h) = (((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1));
        let mirrored = mirrored.unwrap_or(position == POSITION_FRONT);
        let d_turns = device_turns(m.fw.uikit.device_orientation);
        let o_turns = video_turns(orientation);
        let rendered = {
            let Ok(slot) = feed.frame.lock() else { continue };
            match slot.as_ref() {
                Some(f) if f.seq != last_seq && f.width > 0 && f.height > 0 => Some((f.seq, render_frame(f, w, h, d_turns, o_turns, mirrored, 1.0))),
                _ => None,
            }
        };
        let Some((seq, (bw, bh, bgra))) = rendered else { continue };
        let rgba: Vec<u8> = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        let img = crate::frameworks::cg::new_image(m, crate::uikit::png::Decoded { width: bw, height: bh, rgba, has_alpha: false, gray: false });
        crate::uikit::view::set_layer_contents(m, layer, img);
        objc::release(m, img);
        crate::uikit::ext::<PreviewData>(m, layer).last_seq = seq;
    }
}

fn gravity_for(m: &mut Machine, g: Id) -> &'static str {
    match if g == NIL { String::new() } else { to_rust(m, g) }.as_str() {
        "AVLayerVideoGravityResizeAspectFill" => "resizeAspectFill",
        "AVLayerVideoGravityResize" => "resize",
        _ => "resizeAspect",
    }
}

fn preview_setup(m: &mut Machine, layer: Id, s: Id) {
    let s = if s != NIL { objc::retain(m, s) } else { NIL };
    let gravity = get_or_constant(m, "AVLayerVideoGravityResizeAspect");
    let d = crate::uikit::ext::<PreviewData>(m, layer);
    let old = std::mem::replace(&mut d.session, s);
    d.gravity = gravity;
    d.orientation = 1;
    objc::release(m, old);
    let g = get_or_constant(m, "resizeAspect");
    msg(m, layer, "setContentsGravity:", &[g]);
    if !m.fw.capture.previews.contains(&layer) {
        m.fw.capture.previews.push(layer);
    }
}

fn preview_with_session(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let o = msg(m, o, "init", &[]);
    preview_setup(m, o, s);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn preview_init_with_session(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let o = msg(m, this, "init", &[]);
    preview_setup(m, o, s);
    m.ret_u32(o);
}

fn preview_session(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext_get::<PreviewData>(m, this).map(|d| d.session).unwrap_or(NIL);
    m.ret_u32(r);
}

fn preview_set_session(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let gravity = crate::uikit::ext_get::<PreviewData>(m, this).map(|d| d.gravity);
    preview_setup(m, this, s);
    if let Some(g) = gravity {
        crate::uikit::ext::<PreviewData>(m, this).gravity = g;
    }
}

fn preview_gravity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext_get::<PreviewData>(m, this).map(|d| d.gravity).unwrap_or(NIL);
    m.ret_u32(r);
}

fn preview_set_gravity(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    let name = if g == NIL { "AVLayerVideoGravityResizeAspect".to_string() } else { to_rust(m, g) };
    let v = get_or_constant(m, &name);
    crate::uikit::ext::<PreviewData>(m, this).gravity = v;
    let mode = gravity_for(m, v);
    let c = get_or_constant(m, mode);
    msg(m, this, "setContentsGravity:", &[c]);
}

fn preview_orientation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext_get::<PreviewData>(m, this).map(|d| d.orientation).unwrap_or(1);
    m.ret_i32(r);
}

fn preview_set_orientation(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    if !(1..=4).contains(&v) {
        m.crash(&format!("invalid AVCaptureVideoOrientation {v}"));
    }
    let d = crate::uikit::ext::<PreviewData>(m, this);
    d.orientation = v;
    d.last_seq = 0;
}

fn preview_mirrored(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = crate::uikit::ext_get::<PreviewData>(m, this).map(|d| (d.mirrored, d.session));
    let r = match d {
        Some((Some(v), _)) => v,
        Some((None, s)) if s != NIL => session_feed(m, s).is_some_and(|(_, p)| p == POSITION_FRONT),
        _ => false,
    };
    m.ret_bool(r);
}

fn preview_set_mirrored(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    let d = crate::uikit::ext::<PreviewData>(m, this);
    d.mirrored = Some(v);
    d.last_seq = 0;
}

fn preview_adjusts_mirroring(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext_get::<PreviewData>(m, this).is_none_or(|d| d.mirrored.is_none());
    m.ret_bool(r);
}

fn preview_set_adjusts_mirroring(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    if v {
        crate::uikit::ext::<PreviewData>(m, this).mirrored = None;
    } else if crate::uikit::ext_get::<PreviewData>(m, this).is_none_or(|d| d.mirrored.is_none()) {
        crate::uikit::ext::<PreviewData>(m, this).mirrored = Some(false);
    }
}

fn preview_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = crate::uikit::ext_take::<PreviewData>(m, this) {
        objc::release(m, d.session);
    }
    m.fw.capture.previews.retain(|l| *l != this);
    let s = objc::sel(m, "dealloc");
    let cls = class(m, "CALayer");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

fn still(m: &mut Machine, this: Id) -> &mut StillData {
    if m.objc.host::<StillData>(this).is_none() {
        let conn = alloc_object(m, class(m, "AVCaptureConnection"));
        m.objc.set_host(conn, new_connection(1, true));
        m.objc.set_host(this, StillData { settings: NIL, connection: conn, capturing: false });
    }
    m.objc.host_mut::<StillData>(this).expect("still image output")
}

fn still_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    still(m, this);
    m.ret_u32(this);
}

fn still_settings(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = still(m, this).settings;
    m.ret_u32(r);
}

fn still_codec(m: &mut Machine, settings: Id) -> Option<String> {
    if settings == NIL {
        return Some("jpeg".into());
    }
    let c = crate::foundation::dictionary::get_str(m, settings, "AVVideoCodecKey");
    if c != NIL {
        return Some(to_rust(m, c));
    }
    match settings_format(m, settings) {
        Some(BGRA) => None,
        Some(f) => m.crash(&format!("still image pixel format '{}' is not implemented yet (only kCVPixelFormatType_32BGRA is)", String::from_utf8_lossy(&f.to_be_bytes()))),
        None => Some("jpeg".into()),
    }
}

fn still_set_settings(m: &mut Machine) {
    let (this, _sel, settings): (Id, Sel, Id) = m.args();
    if let Some(c) = still_codec(m, settings) {
        if c != "jpeg" {
            m.crash(&format!("AVCaptureStillImageOutput codec {c:?} is not implemented yet (only AVVideoCodecJPEG is)"));
        }
    }
    let s = if settings == NIL { NIL } else { msg(m, settings, "copy", &[]) };
    let old = std::mem::replace(&mut still(m, this).settings, s);
    objc::release(m, old);
}

fn still_pixel_formats(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let n = crate::foundation::number::new_number_autoreleased(m, NumberData::UInt(BGRA as u64));
    let r = crate::foundation::array::new_array_autoreleased(m, &[n]);
    m.ret_u32(r);
}

fn still_codecs(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let c = get_or_constant(m, "jpeg");
    let r = crate::foundation::array::new_array_autoreleased(m, &[c]);
    m.ret_u32(r);
}

fn still_connections(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = still(m, this).connection;
    let r = crate::foundation::array::new_array_autoreleased(m, &[c]);
    m.ret_u32(r);
}

fn still_connection_with_media(m: &mut Machine) {
    let (this, _sel, media): (Id, Sel, Id) = m.args();
    let r = if is_video(m, media) { still(m, this).connection } else { NIL };
    m.ret_u32(r);
}

fn still_is_capturing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = still(m, this).capturing;
    m.ret_bool(r);
}

fn still_capture(m: &mut Machine) {
    let (this, _sel, connection, block): (Id, Sel, Id, GuestPtr) = m.args();
    let conn = still(m, this).connection;
    if connection != conn {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVCaptureStillImageOutput captureStillImageAsynchronouslyFromConnection:completionHandler:] - the connection does not belong to this output");
    }
    let session = m.fw.capture.running.iter().copied().find(|s| m.objc.host::<SessionData>(*s).is_some_and(|d| d.outputs.contains(&this)));
    let frame = session.and_then(|s| session_feed(m, s)).and_then(|(feed, _)| {
        let slot = feed.frame.lock().ok()?;
        let f = slot.as_ref().filter(|f| f.width > 0 && f.height > 0)?;
        let (orientation, mirrored, zoom) = m.objc.host::<ConnectionData>(conn).map(|c| (c.orientation, c.mirrored, c.scale_crop)).unwrap_or((1, false, 1.0));
        let d_turns = device_turns(m.fw.uikit.device_orientation);
        let o_turns = video_turns(orientation);
        let (w, h) = if d_turns % 2 == 1 { (f.width.max(f.height), f.width.min(f.height)) } else { (f.width.min(f.height), f.width.max(f.height)) };
        Some(render_frame(f, w, h, d_turns, o_turns, mirrored, zoom))
    });
    let Some((w, h, bgra)) = frame else {
        let err = crate::foundation::error::new_error(m, "AVFoundationErrorDomain", -11803, "Cannot Record");
        crate::foundation::runloop::call_block_later_raw(m, block, &[NIL, err], &[err]);
        return;
    };
    let settings = still(m, this).settings;
    let jpeg = still_codec(m, settings).is_some();
    let sb = new_sample_buffer(m, &bgra, w, h);
    if jpeg {
        super::coremedia::mark_jpeg(m, sb);
    }
    crate::foundation::runloop::call_block_later_raw(m, block, &[sb, NIL], &[sb]);
    objc::release(m, sb);
}

fn still_jpeg_representation(m: &mut Machine) {
    let (_cls, _sel, sb): (Class, Sel, Id) = m.args();
    if sb == NIL || !super::coremedia::is_jpeg(m, sb) {
        objc::raise_exception(m, "NSInvalidArgumentException", "+[AVCaptureStillImageOutput jpegStillImageNSDataRepresentation:] - the sample buffer does not contain JPEG data");
    }
    let pb = super::coremedia::sample(m, sb).image;
    let (base, w, h, bpr) = pixel_buffer(m, pb);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let row = m.mem().bytes(base + y * bpr, w * 4);
        for p in row.chunks_exact(4) {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    let mut out = Vec::new();
    let enc = jpeg_encoder::Encoder::new(&mut out, 90);
    if let Err(e) = enc.encode(&rgba, w as u16, h as u16, jpeg_encoder::ColorType::Rgba) {
        m.crash(&format!("jpegStillImageNSDataRepresentation: {e}"));
    }
    let r = crate::foundation::data::new_data_autoreleased(m, &out);
    m.ret_u32(r);
}

fn still_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((settings, conn)) = m.objc.host::<StillData>(this).map(|d| (d.settings, d.connection)) {
        objc::release(m, settings);
        objc::release(m, conn);
    }
    objc::free_object(m, this);
}

pub fn new_pixel_buffer(m: &mut Machine, bgra: &[u8], w: u32, h: u32) -> Id {
    let pb = alloc_object(m, class(m, "CVPixelBuffer"));
    let base = m.heap.alloc((bgra.len() as u32).max(4));
    m.mem_mut().write_bytes(base, bgra);
    m.objc.set_host(pb, PixelBufferData { base, width: w, height: h, bytes_per_row: w * 4, release: None });
    pb
}

pub fn wrap_pixel_buffer(m: &mut Machine, base: GuestPtr, w: u32, h: u32, bytes_per_row: u32, release: (GuestPtr, GuestPtr)) -> Id {
    let pb = alloc_object(m, class(m, "CVPixelBuffer"));
    m.objc.set_host(pb, PixelBufferData { base, width: w, height: h, bytes_per_row, release: Some(release) });
    pb
}

pub fn is_pixel_buffer(m: &Machine, pb: Id) -> bool {
    m.objc.host::<PixelBufferData>(pb).is_some()
}

pub fn pixel_buffer(m: &Machine, pb: Id) -> (GuestPtr, u32, u32, u32) {
    match m.objc.host::<PixelBufferData>(pb) {
        Some(d) => (d.base, d.width, d.height, d.bytes_per_row),
        None => m.crash(&format!("CVPixelBuffer function called on {pb:#x}, which is not a pixel buffer")),
    }
}


fn pb_base_address(m: &mut Machine) {
    let (pb,): (Id,) = m.args();
    let r = pixel_buffer(m, pb).0;
    m.ret_u32(r);
}

fn pb_width(m: &mut Machine) {
    let (pb,): (Id,) = m.args();
    let r = pixel_buffer(m, pb).1;
    m.ret_u32(r);
}

fn pb_height(m: &mut Machine) {
    let (pb,): (Id,) = m.args();
    let r = pixel_buffer(m, pb).2;
    m.ret_u32(r);
}

fn pb_bytes_per_row(m: &mut Machine) {
    let (pb,): (Id,) = m.args();
    let r = pixel_buffer(m, pb).3;
    m.ret_u32(r);
}

fn pb_data_size(m: &mut Machine) {
    let (pb,): (Id,) = m.args();
    let (_, _, h, bpr) = pixel_buffer(m, pb);
    m.ret_u32(h * bpr);
}

fn pb_pixel_format(m: &mut Machine) {
    let (pb,): (Id,) = m.args();
    pixel_buffer(m, pb);
    m.ret_u32(BGRA);
}

fn pb_plane_zero(m: &mut Machine) {
    let (pb, _plane): (Id, u32) = m.args();
    pixel_buffer(m, pb);
    m.ret_u32(0);
}

fn pb_plane_count(m: &mut Machine) {
    let (pb,): (Id,) = m.args();
    pixel_buffer(m, pb);
    m.ret_u32(0);
}

fn pb_is_planar(m: &mut Machine) {
    let (pb,): (Id,) = m.args();
    pixel_buffer(m, pb);
    m.ret_bool(false);
}

fn pb_lock(m: &mut Machine) {
    let (pb, _flags): (Id, u32) = m.args();
    pixel_buffer(m, pb);
    m.ret_i32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CVPixelBufferGetBaseAddress", pb_base_address),
    ("_CVPixelBufferGetWidth", pb_width),
    ("_CVPixelBufferGetHeight", pb_height),
    ("_CVPixelBufferGetBytesPerRow", pb_bytes_per_row),
    ("_CVPixelBufferGetDataSize", pb_data_size),
    ("_CVPixelBufferGetPixelFormatType", pb_pixel_format),
    ("_CVPixelBufferIsPlanar", pb_is_planar),
    ("_CVPixelBufferGetPlaneCount", pb_plane_count),
    ("_CVPixelBufferGetBaseAddressOfPlane", pb_plane_zero),
    ("_CVPixelBufferGetBytesPerRowOfPlane", pb_plane_zero),
    ("_CVPixelBufferGetWidthOfPlane", pb_plane_zero),
    ("_CVPixelBufferGetHeightOfPlane", pb_plane_zero),
    ("_CVPixelBufferLockBaseAddress", pb_lock),
    ("_CVPixelBufferUnlockBaseAddress", pb_lock),
];

fn authorization_status(m: &mut Machine) {
    let (_cls, _sel, _media): (Class, Sel, Id) = m.args();
    m.ret_u32(3);
}

fn request_access(m: &mut Machine) {
    let (_cls, _sel, _media, handler): (Class, Sel, Id, GuestPtr) = m.args();
    if handler != 0 {
        crate::foundation::runloop::call_block_later(m, handler, &[1]);
    }
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVCaptureDevice",
        superclass: Some("NSObject"),
        class_methods: &[
            ("devices", device_list),
            ("devicesWithMediaType:", devices_with_media),
            ("defaultDeviceWithMediaType:", default_device),
            ("authorizationStatusForMediaType:", authorization_status),
            ("requestAccessForMediaType:completionHandler:", request_access),
        ],
        instance_methods: &[
            ("uniqueID", device_unique_id),
            ("localizedName", device_name),
            ("modelID", device_model_id),
            ("position", device_position),
            ("hasMediaType:", device_has_media),
            ("supportsAVCaptureSessionPreset:", device_supports_preset),
            ("isConnected", yes),
            ("isInUseByAnotherApplication", no),
            ("lockForConfiguration:", lock_for_configuration),
            ("unlockForConfiguration", unlock_for_configuration),
            ("formats", device_formats),
            ("activeFormat", device_active_format),
            ("setActiveFormat:", device_set_active_format),
            ("activeVideoMinFrameDuration", device_min_frame),
            ("setActiveVideoMinFrameDuration:", device_set_min_frame),
            ("activeVideoMaxFrameDuration", device_max_frame),
            ("setActiveVideoMaxFrameDuration:", device_set_max_frame),
            ("isSubjectAreaChangeMonitoringEnabled", device_subject_area_monitoring),
            ("setSubjectAreaChangeMonitoringEnabled:", device_set_subject_area_monitoring),
            ("hasTorch", no),
            ("hasFlash", no),
            ("isTorchAvailable", no),
            ("isFlashAvailable", no),
            ("torchMode", zero),
            ("flashMode", zero),
            ("focusMode", zero),
            ("exposureMode", zero),
            ("whiteBalanceMode", zero),
            ("isTorchModeSupported:", no),
            ("isFlashModeSupported:", no),
            ("isFocusModeSupported:", no),
            ("isExposureModeSupported:", no),
            ("isWhiteBalanceModeSupported:", no),
            ("isFocusPointOfInterestSupported", no),
            ("isExposurePointOfInterestSupported", no),
            ("isAdjustingFocus", no),
            ("isAdjustingExposure", no),
            ("setTorchMode:", unsupported_setting),
            ("setFlashMode:", unsupported_setting),
            ("setFocusMode:", unsupported_setting),
            ("setExposureMode:", unsupported_setting),
            ("setWhiteBalanceMode:", unsupported_setting),
        ],
    },
    ClassTemplate {
        name: "AVCaptureDeviceFormat",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("mediaType", format_media_type),
            ("formatDescription", format_description),
            ("videoSupportedFrameRateRanges", format_rate_ranges),
            ("videoMaxZoomFactor", format_max_zoom),
            ("highResolutionStillImageDimensions", format_still_dimensions),
        ],
    },
    ClassTemplate {
        name: "AVFrameRateRange",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("minFrameRate", range_min_rate),
            ("maxFrameRate", range_max_rate),
            ("minFrameDuration", range_min_duration),
            ("maxFrameDuration", range_max_duration),
            ("dealloc", range_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVCaptureInput",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "AVCaptureDeviceInput",
        superclass: Some("AVCaptureInput"),
        class_methods: &[("deviceInputWithDevice:error:", input_with_device)],
        instance_methods: &[("initWithDevice:error:", input_init_with_device), ("device", input_device), ("ports", input_ports), ("dealloc", input_dealloc)],
    },
    ClassTemplate {
        name: "AVCaptureInputPort",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("input", port_input),
            ("mediaType", port_media_type),
            ("formatDescription", port_format_description),
            ("isEnabled", port_is_enabled),
            ("setEnabled:", port_set_enabled),
            ("dealloc", port_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVCaptureSession",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", session_init),
            ("sessionPreset", session_preset),
            ("setSessionPreset:", session_set_preset),
            ("canSetSessionPreset:", session_can_set_preset),
            ("canAddInput:", session_can_add),
            ("canAddOutput:", session_can_add),
            ("addInput:", session_add_input),
            ("addOutput:", session_add_output),
            ("removeInput:", session_remove),
            ("removeOutput:", session_remove),
            ("inputs", session_inputs),
            ("outputs", session_outputs),
            ("beginConfiguration", noop),
            ("commitConfiguration", noop),
            ("startRunning", session_start),
            ("stopRunning", session_stop),
            ("isRunning", session_is_running),
            ("isInterrupted", no),
            ("dealloc", session_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVCaptureOutput",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "AVCaptureVideoDataOutput",
        superclass: Some("AVCaptureOutput"),
        class_methods: &[],
        instance_methods: &[
            ("init", output_init),
            ("videoSettings", output_video_settings),
            ("setVideoSettings:", output_set_video_settings),
            ("availableVideoCVPixelFormatTypes", output_pixel_formats),
            ("alwaysDiscardsLateVideoFrames", output_discards),
            ("setAlwaysDiscardsLateVideoFrames:", output_set_discards),
            ("minFrameDuration", output_min_frame),
            ("setMinFrameDuration:", output_set_min_frame),
            ("setSampleBufferDelegate:queue:", output_set_delegate),
            ("sampleBufferDelegate", output_delegate),
            ("sampleBufferCallbackQueue", output_queue),
            ("connections", output_connections),
            ("connectionWithMediaType:", output_connection_with_media),
            ("dealloc", output_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVCaptureStillImageOutput",
        superclass: Some("AVCaptureOutput"),
        class_methods: &[("jpegStillImageNSDataRepresentation:", still_jpeg_representation)],
        instance_methods: &[
            ("init", still_init),
            ("outputSettings", still_settings),
            ("setOutputSettings:", still_set_settings),
            ("availableImageDataCodecTypes", still_codecs),
            ("availableImageDataCVPixelFormatTypes", still_pixel_formats),
            ("connections", still_connections),
            ("connectionWithMediaType:", still_connection_with_media),
            ("isCapturingStillImage", still_is_capturing),
            ("captureStillImageAsynchronouslyFromConnection:completionHandler:", still_capture),
            ("dealloc", still_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVCaptureVideoPreviewLayer",
        superclass: Some("CALayer"),
        class_methods: &[("layerWithSession:", preview_with_session)],
        instance_methods: &[
            ("initWithSession:", preview_init_with_session),
            ("session", preview_session),
            ("setSession:", preview_set_session),
            ("videoGravity", preview_gravity),
            ("setVideoGravity:", preview_set_gravity),
            ("isOrientationSupported", yes),
            ("orientation", preview_orientation),
            ("setOrientation:", preview_set_orientation),
            ("isMirroringSupported", yes),
            ("isMirrored", preview_mirrored),
            ("setMirrored:", preview_set_mirrored),
            ("automaticallyAdjustsMirroring", preview_adjusts_mirroring),
            ("setAutomaticallyAdjustsMirroring:", preview_set_adjusts_mirroring),
            ("dealloc", preview_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVCaptureConnection",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("isVideoOrientationSupported", conn_is_video),
            ("videoOrientation", conn_orientation),
            ("setVideoOrientation:", conn_set_orientation),
            ("isVideoMirroringSupported", conn_is_video),
            ("isVideoMirrored", conn_mirrored),
            ("setVideoMirrored:", conn_set_mirrored),
            ("isEnabled", conn_enabled),
            ("setEnabled:", conn_set_enabled),
            ("isActive", conn_enabled),
            ("isVideoMinFrameDurationSupported", yes),
            ("videoMinFrameDuration", conn_min_frame),
            ("setVideoMinFrameDuration:", conn_set_min_frame),
            ("isVideoMaxFrameDurationSupported", yes),
            ("videoMaxFrameDuration", conn_max_frame),
            ("setVideoMaxFrameDuration:", conn_set_max_frame),
            ("automaticallyAdjustsVideoMirroring", conn_auto_mirroring),
            ("setAutomaticallyAdjustsVideoMirroring:", conn_set_auto_mirroring),
            ("videoScaleAndCropFactor", conn_scale_crop),
            ("videoMaxScaleAndCropFactor", conn_max_scale_crop),
            ("setVideoScaleAndCropFactor:", conn_set_scale_crop),
            ("inputPorts", conn_input_ports),
            ("audioChannels", conn_audio_channels),
            ("dealloc", conn_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVCaptureAudioChannel",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("averagePowerLevel", channel_average), ("peakHoldLevel", channel_peak)],
    },
    ClassTemplate {
        name: "AVCaptureAudioDataOutput",
        superclass: Some("AVCaptureOutput"),
        class_methods: &[],
        instance_methods: &[
            ("init", output_init),
            ("setSampleBufferDelegate:queue:", output_set_delegate),
            ("sampleBufferDelegate", output_delegate),
            ("sampleBufferCallbackQueue", output_queue),
            ("connections", output_connections),
            ("connectionWithMediaType:", output_connection_with_media),
            ("dealloc", output_dealloc),
        ],
    },
    ClassTemplate {
        name: "CVPixelBuffer",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("dealloc", pixel_buffer_dealloc)],
    },
];

crate::unsaveable!(host::Feed, "the camera is in use");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_follow_preset_sizes_and_frame_rates() {
        assert_eq!(format_index_for_size(640, 480), 3);
        assert_eq!(format_index_for_size(1, 1), DEFAULT_FORMAT);
        assert_eq!(Some(FORMAT_SIZES[DEFAULT_FORMAT]), preset_size("AVCaptureSessionPresetHigh"));
        assert!(frame_duration_supported(1.0 / 30.0));
        assert!(frame_duration_supported(1.0 / 15.0));
        assert!(!frame_duration_supported(1.0 / 60.0));
        assert!(!frame_duration_supported(2.0));
        assert!(!frame_duration_supported(f64::NAN));
    }

    #[test]
    fn still_connections_scale_and_crop_the_frame() {
        let frame = host::Frame { width: 4, height: 4, bgra: (0..16u8).flat_map(|i| [i % 4, i / 4, 0, 255]).collect(), seq: 1 };
        let (w, h, out) = render_frame(&frame, 4, 4, 0, 0, false, 2.0);
        assert_eq!((w, h), (4, 4));
        let px = |x: usize, y: usize| (out[(y * 4 + x) * 4], out[(y * 4 + x) * 4 + 1]);
        assert_eq!((px(0, 0), px(3, 3)), ((1, 1), (2, 2)));
        let (_, _, full) = render_frame(&frame, 4, 4, 0, 0, false, 1.0);
        assert_eq!((full[0], full[15 * 4]), (0, 3));
        let mut b = crate::testbench::Bench::new();
        let m = &mut b.m;
        let s = objc::msg_class(m, "AVCaptureStillImageOutput", "alloc", &[]);
        let s = msg(m, s, "init", &[]);
        let sc = still(m, s).connection;
        assert_eq!(f32::from_bits(msg(m, sc, "videoMaxScaleAndCropFactor", &[])), MAX_STILL_SCALE_AND_CROP);
        msg(m, sc, "setVideoScaleAndCropFactor:", &[2.0f32.to_bits()]);
        assert_eq!(f32::from_bits(msg(m, sc, "videoScaleAndCropFactor", &[])), 2.0);
        let o = objc::msg_class(m, "AVCaptureVideoDataOutput", "alloc", &[]);
        let o = msg(m, o, "init", &[]);
        let oc = output_data(m, o).connection;
        assert_eq!(f32::from_bits(msg(m, oc, "videoMaxScaleAndCropFactor", &[])), 1.0);
        assert_eq!(msg(m, oc, "isVideoMaxFrameDurationSupported", &[]) & 0xff, 1);
        assert_eq!(msg(m, oc, "automaticallyAdjustsVideoMirroring", &[]) & 0xff, 1);
        msg(m, oc, "setAutomaticallyAdjustsVideoMirroring:", &[0]);
        msg(m, oc, "setVideoMirrored:", &[1]);
        assert_eq!(msg(m, oc, "isVideoMirrored", &[]) & 0xff, 1);
        msg(m, oc, "setAutomaticallyAdjustsVideoMirroring:", &[1]);
        assert_eq!(msg(m, oc, "isVideoMirrored", &[]) & 0xff, 0);
    }

    #[test]
    fn audio_channels_meter_the_samples_the_microphone_delivers() {
        let mut b = crate::testbench::Bench::new();
        let m = &mut b.m;
        let mic = alloc_object(m, class(m, "AVCaptureDevice"));
        m.objc.set_host(mic, MicDevice { locked: false });
        m.fw.capture.mic = mic;
        let soun = get_or_constant(m, "soun");
        assert_eq!(objc::msg_class(m, "AVCaptureDevice", "defaultDeviceWithMediaType:", &[soun]), mic);
        assert_eq!(msg(m, mic, "hasMediaType:", &[soun]) & 0xff, 1);
        let format = msg(m, mic, "activeFormat", &[]);
        let media = msg(m, format, "mediaType", &[]);
        assert_eq!(to_rust(m, media), "soun");
        let desc = msg(m, format, "formatDescription", &[]);
        assert_eq!(super::super::coremedia::audio_format(m, desc).map(|a| (a.rate, a.channels, a.bits)), Some((AUDIO_RATE, 1, 16)));
        let input = objc::msg_class(m, "AVCaptureDeviceInput", "deviceInputWithDevice:error:", &[mic, 0]);
        let s = objc::msg_class(m, "AVCaptureSession", "alloc", &[]);
        let s = msg(m, s, "init", &[]);
        let audio = objc::msg_class(m, "AVCaptureAudioDataOutput", "alloc", &[]);
        let audio = msg(m, audio, "init", &[]);
        let video = objc::msg_class(m, "AVCaptureVideoDataOutput", "alloc", &[]);
        let video = msg(m, video, "init", &[]);
        msg(m, s, "addInput:", &[input]);
        msg(m, s, "addOutput:", &[audio]);
        msg(m, s, "addOutput:", &[video]);
        let conn = msg(m, audio, "connectionWithMediaType:", &[soun]);
        assert_eq!(conn, output_connection(m, audio));
        assert_eq!(msg(m, conn, "isVideoOrientationSupported", &[]) & 0xff, 0);
        let ports = msg(m, conn, "inputPorts", &[]);
        assert_eq!(msg(m, ports, "count", &[]), 1);
        let vc = output_connection(m, video);
        let vports = msg(m, vc, "inputPorts", &[]);
        assert_eq!(msg(m, vports, "count", &[]), 0);
        let vchannels = msg(m, vc, "audioChannels", &[]);
        assert_eq!(msg(m, vchannels, "count", &[]), 0);
        let channels = msg(m, conn, "audioChannels", &[]);
        assert_eq!(msg(m, channels, "count", &[]), 1);
        let ch = msg(m, channels, "objectAtIndex:", &[0]);
        let level = |m: &mut Machine, sel: &str| f32::from_bits(msg(m, ch, sel, &[]));
        assert_eq!(level(m, "averagePowerLevel"), -160.0);
        let tone: Vec<f32> = (0..AUDIO_CHUNK).map(|i| if i % 2 == 0 { 0.5 } else { -0.25 }).collect();
        feed_audio(m, s, tone);
        let expected_rms = 20.0 * ((0.25f32 + 0.0625) / 2.0).sqrt().log10();
        assert!((level(m, "averagePowerLevel") - expected_rms).abs() < 1e-3);
        assert!((level(m, "peakHoldLevel") - 20.0 * 0.5f32.log10()).abs() < 1e-3);
        feed_audio(m, s, vec![0.0; AUDIO_CHUNK - 24]);
        assert!((level(m, "peakHoldLevel") - 20.0 * 0.5f32.log10()).abs() < 1e-3);
        feed_audio(m, s, vec![0.0; 24]);
        assert_eq!((level(m, "averagePowerLevel"), level(m, "peakHoldLevel")), (-160.0, -160.0));
    }

    #[test]
    fn connections_expose_the_session_input_ports() {
        let mut b = crate::testbench::Bench::new();
        let m = &mut b.m;
        let device = alloc_object(m, class(m, "AVCaptureDevice"));
        m.objc.set_host(device, DeviceData { index: 0, position: POSITION_BACK, active_format: Some(3), locked: false, min_frame: None, max_frame: None, subject_area_monitoring: false });
        let input = objc::msg_class(m, "AVCaptureDeviceInput", "deviceInputWithDevice:error:", &[device, 0]);
        let ports = msg(m, input, "ports", &[]);
        assert_eq!(msg(m, ports, "count", &[]), 1);
        let port = msg(m, ports, "objectAtIndex:", &[0]);
        assert_eq!(msg(m, port, "input", &[]), input);
        let media = msg(m, port, "mediaType", &[]);
        assert_eq!(to_rust(m, media), "vide");
        let desc = msg(m, port, "formatDescription", &[]);
        assert_eq!(super::super::coremedia::video_size(m, desc), Some((640, 480)));
        let s = objc::msg_class(m, "AVCaptureSession", "alloc", &[]);
        let s = msg(m, s, "init", &[]);
        let out = objc::msg_class(m, "AVCaptureVideoDataOutput", "alloc", &[]);
        let out = msg(m, out, "init", &[]);
        let still = objc::msg_class(m, "AVCaptureStillImageOutput", "alloc", &[]);
        let still = msg(m, still, "init", &[]);
        msg(m, s, "addOutput:", &[out]);
        msg(m, s, "addInput:", &[input]);
        msg(m, s, "addOutput:", &[still]);
        for o in [out, still] {
            let c = output_connection(m, o);
            let p = msg(m, c, "inputPorts", &[]);
            assert_eq!(msg(m, p, "count", &[]), 1);
            assert_eq!(msg(m, p, "objectAtIndex:", &[0]), port);
        }
        let formats = msg(m, still, "availableImageDataCVPixelFormatTypes", &[]);
        assert_eq!(msg(m, formats, "count", &[]), 1);
        msg(m, s, "removeInput:", &[input]);
        let c = output_connection(m, out);
        let p = msg(m, c, "inputPorts", &[]);
        assert_eq!(msg(m, p, "count", &[]), 0);
    }
}
