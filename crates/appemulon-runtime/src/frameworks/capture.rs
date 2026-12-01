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
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DeviceData {
    index: usize,
    position: i32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct InputData {
    device: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SessionData {
    preset: Id,
    inputs: Vec<Id>,
    outputs: Vec<Id>,
    running: bool,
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
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PixelBufferData {
    base: GuestPtr,
    width: u32,
    height: u32,
    bytes_per_row: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SampleBufferData {
    image: Id,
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
        m.objc.set_host(d, DeviceData { index, position });
        out.push(d);
    }
    m.fw.capture.devices = Some(out.clone());
    out
}

fn is_video(m: &mut Machine, media: Id) -> bool {
    media != NIL && to_rust(m, media) == "vide"
}

fn device_data(m: &Machine, d: Id) -> (usize, i32) {
    match m.objc.host::<DeviceData>(d) {
        Some(x) => (x.index, x.position),
        None => m.crash("AVCaptureDevice method on an object that is not a capture device"),
    }
}

fn device_list(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let list = devices(m);
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn devices_with_media(m: &mut Machine) {
    let (_cls, _sel, media): (Class, Sel, Id) = m.args();
    let list = if is_video(m, media) { devices(m) } else { Vec::new() };
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn default_device(m: &mut Machine) {
    let (_cls, _sel, media): (Class, Sel, Id) = m.args();
    let r = if is_video(m, media) { devices(m).first().copied().unwrap_or(NIL) } else { NIL };
    m.ret_u32(r);
}

fn device_unique_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (index, _) = device_data(m, this);
    let r = get_or_constant(m, &format!("com.apple.avfoundation.avcapturedevice.built-in_video:{index}"));
    m.ret_u32(r);
}

fn device_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (_, position) = device_data(m, this);
    let r = get_or_constant(m, if position == POSITION_FRONT { "Front Camera" } else { "Back Camera" });
    m.ret_u32(r);
}

fn device_model_id(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = get_or_constant(m, "com.apple.avfoundation.avcapturedevice.built-in_video");
    m.ret_u32(r);
}

fn device_position(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (_, position) = device_data(m, this);
    m.ret_i32(position);
}

fn device_has_media(m: &mut Machine) {
    let (_this, _sel, media): (Id, Sel, Id) = m.args();
    let r = is_video(m, media);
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
    let (_this, _sel, error): (Id, Sel, GuestPtr) = m.args();
    if error != 0 {
        m.mem_mut().write_u32(error, NIL);
    }
    m.ret_bool(true);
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
    if device == NIL || m.objc.host::<DeviceData>(device).is_none() {
        m.crash("AVCaptureDeviceInput created without a capture device");
    }
    let d = objc::retain(m, device);
    m.objc.set_host(this, InputData { device: d });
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
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn input_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<InputData>(this).map(|d| d.device) {
        objc::release(m, d);
    }
    objc::free_object(m, this);
}

fn session(m: &mut Machine, this: Id) -> &mut SessionData {
    if m.objc.host::<SessionData>(this).is_none() {
        let preset = get_or_constant(m, "AVCaptureSessionPresetHigh");
        m.objc.set_host(this, SessionData { preset, inputs: Vec::new(), outputs: Vec::new(), running: false });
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
}

fn session_add_output(m: &mut Machine) {
    let (this, _sel, output): (Id, Sel, Id) = m.args();
    if m.objc.host::<OutputData>(output).is_none() {
        output_data(m, output);
    }
    let o = objc::retain(m, output);
    session(m, this).outputs.push(o);
}

fn session_remove(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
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
        m.objc.set_host(conn, ConnectionData { orientation: 3, mirrored: false, enabled: true, min_frame: [0; 6] });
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
    let r = if is_video(m, media) { output_data(m, this).connection } else { NIL };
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

fn conn_dealloc(m: &mut Machine) {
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
    if let Some(base) = m.objc.host::<PixelBufferData>(this).map(|d| d.base) {
        m.heap.free(base);
    }
    objc::free_object(m, this);
}

fn sample_buffer_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(i) = m.objc.host::<SampleBufferData>(this).map(|d| d.image) {
        objc::release(m, i);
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

fn render_frame(frame: &host::Frame, w: u32, h: u32, d_turns: u32, o_turns: u32, mirrored: bool) -> (u32, u32, Vec<u8>) {
    let (sw, sh) = if d_turns % 2 == 1 { (h as f32, w as f32) } else { (w as f32, h as f32) };
    let (ow, oh) = if o_turns % 2 == 1 { (h, w) } else { (w, h) };
    let net = (d_turns + 4 - o_turns) % 4;
    let (fw, fh) = (frame.width as f32, frame.height as f32);
    let scale = (sw / fw).max(sh / fh);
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
    let pb = alloc_object(m, class(m, "CVPixelBuffer"));
    let base = m.heap.alloc(bgra.len() as u32);
    m.mem_mut().write_bytes(base, bgra);
    m.objc.set_host(pb, PixelBufferData { base, width: w, height: h, bytes_per_row: w * 4 });
    let sb = alloc_object(m, class(m, "CMSampleBuffer"));
    m.objc.set_host(sb, SampleBufferData { image: pb });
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
        let Some(index) = session_devices(m, s).first().copied() else { continue };
        let Some(feed) = m.fw.capture.feeds.get(&index).cloned() else { continue };
        let preset = session(m, s).preset;
        let p = to_rust(m, preset);
        let Some((w, h)) = preset_size(&p) else { continue };
        for output in session(m, s).outputs.clone() {
            let Some((delegate, queue, settings, conn_id, last_seq, last_time, in_flight, discard, min_frame)) =
                m.objc.host::<OutputData>(output).map(|d| (d.delegate, d.queue, d.settings, d.connection, d.last_seq, d.last_time, d.in_flight, d.discard, d.min_frame))
            else {
                continue;
            };
            if delegate == NIL || queue == 0 {
                continue;
            }
            let (enabled, conn_min, video_orientation, mirrored) = m.objc.host::<ConnectionData>(conn_id).map(|c| (c.enabled, c.min_frame, c.orientation, c.mirrored)).unwrap_or((true, [0; 6], 3, false));
            if !enabled || (discard && in_flight > 0) {
                continue;
            }
            let interval = seconds(min_frame).max(seconds(conn_min));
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
                    Some(f) if f.seq != last_seq && f.width > 0 && f.height > 0 => Some((f.seq, render_frame(f, w, h, d_turns, o_turns, mirrored))),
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
}

pub fn new_pixel_buffer(m: &mut Machine, bgra: &[u8], w: u32, h: u32) -> Id {
    let pb = alloc_object(m, class(m, "CVPixelBuffer"));
    let base = m.heap.alloc((bgra.len() as u32).max(4));
    m.mem_mut().write_bytes(base, bgra);
    m.objc.set_host(pb, PixelBufferData { base, width: w, height: h, bytes_per_row: w * 4 });
    pb
}

pub fn pixel_buffer(m: &Machine, pb: Id) -> (GuestPtr, u32, u32, u32) {
    match m.objc.host::<PixelBufferData>(pb) {
        Some(d) => (d.base, d.width, d.height, d.bytes_per_row),
        None => m.crash(&format!("CVPixelBuffer function called on {pb:#x}, which is not a pixel buffer")),
    }
}

fn sample_get_image_buffer(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let r = match m.objc.host::<SampleBufferData>(sb) {
        Some(d) => d.image,
        None => m.crash(&format!("CMSampleBufferGetImageBuffer called on {sb:#x}, which is not a sample buffer")),
    };
    m.ret_u32(r);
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
    ("_CMSampleBufferGetImageBuffer", sample_get_image_buffer),
    ("_CVPixelBufferGetBaseAddress", pb_base_address),
    ("_CVPixelBufferGetWidth", pb_width),
    ("_CVPixelBufferGetHeight", pb_height),
    ("_CVPixelBufferGetBytesPerRow", pb_bytes_per_row),
    ("_CVPixelBufferGetDataSize", pb_data_size),
    ("_CVPixelBufferGetPixelFormatType", pb_pixel_format),
    ("_CVPixelBufferIsPlanar", pb_is_planar),
    ("_CVPixelBufferLockBaseAddress", pb_lock),
    ("_CVPixelBufferUnlockBaseAddress", pb_lock),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVCaptureDevice",
        superclass: Some("NSObject"),
        class_methods: &[("devices", device_list), ("devicesWithMediaType:", devices_with_media), ("defaultDeviceWithMediaType:", default_device)],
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
            ("unlockForConfiguration", noop),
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
        name: "AVCaptureConnection",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("isVideoOrientationSupported", yes),
            ("videoOrientation", conn_orientation),
            ("setVideoOrientation:", conn_set_orientation),
            ("isVideoMirroringSupported", yes),
            ("isVideoMirrored", conn_mirrored),
            ("setVideoMirrored:", conn_set_mirrored),
            ("isEnabled", conn_enabled),
            ("setEnabled:", conn_set_enabled),
            ("isActive", conn_enabled),
            ("isVideoMinFrameDurationSupported", yes),
            ("videoMinFrameDuration", conn_min_frame),
            ("setVideoMinFrameDuration:", conn_set_min_frame),
            ("dealloc", conn_dealloc),
        ],
    },
    ClassTemplate {
        name: "CVPixelBuffer",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("dealloc", pixel_buffer_dealloc)],
    },
    ClassTemplate {
        name: "CMSampleBuffer",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("dealloc", sample_buffer_dealloc)],
    },
];

crate::unsaveable!(host::Feed, "the camera is in use");
