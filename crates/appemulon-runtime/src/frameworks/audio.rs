use super::mixer::{self, Mixer};
use crate::frameworks::DataFn;
use crate::objc::{self, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub mixer: Option<Mixer>,
    pub properties: HashMap<u32, Vec<u8>>,
    pub players: HashMap<u64, Id>,
    pub active: bool,
    pub system_sounds: HashMap<u32, Arc<mixer::Sound>>,
    pub system_voices: HashMap<u64, u32>,
    pub next_system_sound: u32,
    pub sound_completions: HashMap<u32, (GuestPtr, GuestPtr)>,
}

pub fn mixer(m: &mut Machine) -> &mut Mixer {
    let now = m.now_seconds();
    let mx = m.fw.audio.mixer.get_or_insert_with(Mixer::default);
    mx.advance(now);
    mx
}

fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

fn session_initialize(m: &mut Machine) {
    let (_rl, _mode, _listener, _data): (GuestPtr, Id, GuestPtr, GuestPtr) = m.args();
    mixer(m);
    m.ret_i32(0);
}

fn session_set_active(m: &mut Machine) {
    let (active,): (bool,) = m.args();
    m.fw.audio.active = active;
    m.ret_i32(0);
}

fn session_set_property(m: &mut Machine) {
    let (id, size, data): (u32, u32, GuestPtr) = m.args();
    let bytes = if data != 0 { m.mem().bytes(data, size).to_vec() } else { Vec::new() };
    m.fw.audio.properties.insert(id, bytes);
    m.ret_i32(0);
}

fn session_get_property_size(m: &mut Machine) {
    let (id, size_ptr): (u32, GuestPtr) = m.args();
    let size = if id == fourcc(b"aurt") || id == fourcc(b"rout") { Some(4) } else { session_property_value(m, id).map(|v| v.len() as u32) };
    let Some(size) = size else {
        m.ret_i32(0x7074_793f);
        return;
    };
    if size_ptr != 0 {
        m.mem_mut().write_u32(size_ptr, size);
    }
    m.ret_i32(0);
}

fn session_property_value(m: &mut Machine, id: u32) -> Option<Vec<u8>> {
    Some(if id == fourcc(b"othr") {
        0u32.to_le_bytes().to_vec()
    } else if id == fourcc(b"chov") {
        1.0f32.to_le_bytes().to_vec()
    } else if id == fourcc(b"chsr") {
        44100.0f64.to_le_bytes().to_vec()
    } else if id == fourcc(b"chbd") {
        (super::audiounit::SLICE_FRAMES as f32 / 44100.0).to_le_bytes().to_vec()
    } else if id == fourcc(b"choc") {
        2u32.to_le_bytes().to_vec()
    } else if id == fourcc(b"chic") {
        (super::mic::host_has_input() as u32).to_le_bytes().to_vec()
    } else if id == fourcc(b"aurt") || id == fourcc(b"rout") {
        let s = crate::foundation::string::new_string(m, "Speaker");
        s.to_le_bytes().to_vec()
    } else if id == fourcc(b"aiav") {
        (super::mic::host_has_input() as u32).to_le_bytes().to_vec()
    } else if id == fourcc(b"acat") {
        m.fw.audio.properties.get(&id).cloned().unwrap_or_else(|| fourcc(b"solo").to_le_bytes().to_vec())
    } else {
        return m.fw.audio.properties.get(&id).cloned();
    })
}

fn session_get_property(m: &mut Machine) {
    let (id, size_ptr, data): (u32, GuestPtr, GuestPtr) = m.args();
    let Some(value) = session_property_value(m, id) else {
        m.ret_i32(0x7074_793f);
        return;
    };
    let cap = if size_ptr != 0 { m.mem().read_u32(size_ptr) } else { value.len() as u32 };
    let n = (value.len() as u32).min(cap);
    if data != 0 {
        m.mem_mut().write_bytes(data, &value[..n as usize]);
    }
    if size_ptr != 0 {
        m.mem_mut().write_u32(size_ptr, n);
    }
    m.ret_i32(0);
}

fn session_add_listener(m: &mut Machine) {
    let (_id, _proc, _data): (u32, GuestPtr, GuestPtr) = m.args();
    m.ret_i32(0);
}

fn session_remove_listener(m: &mut Machine) {
    let (_id, _proc): (u32, GuestPtr) = m.args();
    m.ret_i32(0);
}

fn session_remove_listener_with_data(m: &mut Machine) {
    let (_id, _proc, _data): (u32, GuestPtr, GuestPtr) = m.args();
    m.ret_i32(0);
}

const VIBRATE: u32 = 4095;
const ERR_BAD_SOUND: i32 = -1500;

fn create_system_sound(m: &mut Machine) {
    let (url, out): (Id, GuestPtr) = m.args();
    let Some(host) = super::audiofile::url_host_path(m, url) else {
        m.ret_i32(ERR_BAD_SOUND);
        return;
    };
    let ext = host.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let Ok(bytes) = std::fs::read(&host) else {
        m.ret_i32(ERR_BAD_SOUND);
        return;
    };
    let sound = match mixer::decode(bytes, &ext) {
        Ok(s) => s,
        Err(e) => m.crash(&format!("AudioServicesCreateSystemSoundID: {e}")),
    };
    m.fw.audio.next_system_sound = m.fw.audio.next_system_sound.max(4096) + 1;
    let id = m.fw.audio.next_system_sound;
    m.fw.audio.system_sounds.insert(id, Arc::new(sound));
    m.mem_mut().write_u32(out, id);
    m.ret_i32(0);
}

fn dispose_system_sound(m: &mut Machine) {
    let (id,): (u32,) = m.args();
    let had = m.fw.audio.system_sounds.remove(&id).is_some();
    m.fw.audio.sound_completions.remove(&id);
    m.ret_i32(if had { 0 } else { ERR_BAD_SOUND });
}

fn play_system_sound(m: &mut Machine) {
    let (id,): (u32,) = m.args();
    if id == VIBRATE {
        return;
    }
    let Some(sound) = m.fw.audio.system_sounds.get(&id).cloned() else {
        return;
    };
    let mx = mixer(m);
    let voice = mx.add(sound);
    mx.with(voice, |v| v.playing = true);
    m.fw.audio.system_voices.insert(voice, id);
}

fn add_sound_completion(m: &mut Machine) {
    let (id, _rl, _mode, proc_, data): (u32, Id, Id, GuestPtr, GuestPtr) = m.args();
    if !m.fw.audio.system_sounds.contains_key(&id) {
        m.ret_i32(ERR_BAD_SOUND);
        return;
    }
    m.fw.audio.sound_completions.insert(id, (proc_, data));
    m.ret_i32(0);
}

fn remove_sound_completion(m: &mut Machine) {
    let (id,): (u32,) = m.args();
    m.fw.audio.sound_completions.remove(&id);
}


#[derive(serde::Serialize, serde::Deserialize)]
pub struct PlayerData {
    pub voice: u64,
    pub delegate: Id,
    pub volume: f32,
    pub loops: i32,
    pub duration: f64,
    pub url: Id,
    #[serde(default)]
    pub channels: u32,
    #[serde(default)]
    pub pan: f32,
}

fn init_with_bytes(m: &mut Machine, this: Id, bytes: Vec<u8>, ext: &str, err: GuestPtr, url: Id) {
    match mixer::decode_with_channels(bytes, ext) {
        Ok((sound, channels)) => {
            let duration = sound.duration();
            let voice = mixer(m).add(Arc::new(sound));
            let url = objc::retain(m, url);
            m.objc.set_host(this, PlayerData { voice, delegate: NIL, volume: 1.0, loops: 0, duration, url, channels, pan: 0.0 });
            m.fw.audio.players.insert(voice, this);
            m.ret_u32(this);
        }
        Err(e) => {
            if err != 0 {
                let er = crate::foundation::error::new_error(m, "NSOSStatusErrorDomain", 1954115647, &e);
                m.mem_mut().write_u32(err, er);
            }
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn init_with_contents_of_url(m: &mut Machine) {
    let (this, _sel, url, err): (Id, Sel, Id, GuestPtr) = m.args();
    let path = {
        let p = msg(m, url, "path", &[]);
        crate::foundation::string::to_rust(m, p)
    };
    let ext = crate::foundation::string::path_extension(&path).to_lowercase();
    match m.fs.resolve(&path).and_then(|h| std::fs::read(h.host).ok()) {
        Some(bytes) => init_with_bytes(m, this, bytes, &ext, err, url),
        None => {
            if err != 0 {
                let er = crate::foundation::error::new_error(m, "NSOSStatusErrorDomain", -43, "file not found");
                m.mem_mut().write_u32(err, er);
            }
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn init_with_data(m: &mut Machine) {
    let (this, _sel, data, err): (Id, Sel, Id, GuestPtr) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, data);
    init_with_bytes(m, this, bytes, "", err, NIL);
}

fn player(m: &Machine, this: Id) -> Option<&PlayerData> {
    m.objc.host::<PlayerData>(this)
}

fn start(m: &mut Machine, this: Id, delay: f64) -> bool {
    let Some((voice, vol, loops)) = player(m, this).map(|p| (p.voice, p.volume, p.loops)) else {
        return false;
    };
    mixer(m).with(voice, |v| {
        if v.pos >= (v.sound.frames.len() / 2) as f64 {
            v.pos = 0.0;
        }
        v.gain = vol;
        v.loops = loops;
        v.delay = delay;
        v.playing = true;
    });
    true
}

fn play(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = start(m, this, 0.0);
    m.ret_bool(r);
}

fn play_at_time(m: &mut Machine) {
    let (this, _sel, at): (Id, Sel, f64) = m.args();
    let now = m.now_seconds();
    let delay = if at.is_finite() { (at - now).max(0.0) } else { 0.0 };
    let r = start(m, this, delay);
    m.ret_bool(r);
}

fn device_current_time(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.now_seconds();
    m.ret_f64(r);
}

fn halt(m: &mut Machine, this: Id) {
    if let Some(voice) = player(m, this).map(|p| p.voice) {
        mixer(m).with(voice, |v| {
            v.playing = false;
            v.delay = 0.0;
        });
    }
}

fn pause(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    halt(m, this);
}

fn stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    halt(m, this);
}

fn prepare_to_play(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).is_some();
    m.ret_bool(r);
}

fn is_playing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match player(m, this).map(|p| p.voice) {
        Some(voice) => mixer(m).with(voice, |v| v.playing).unwrap_or(false),
        None => false,
    };
    m.ret_bool(r);
}

fn set_number_of_loops(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, i32) = m.args();
    let voice = player(m, this).map(|p| p.voice);
    if let Some(p) = m.objc.host_mut::<PlayerData>(this) {
        p.loops = n;
    }
    if let Some(voice) = voice {
        mixer(m).with(voice, |v| v.loops = n);
    }
}

fn number_of_loops(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).map(|p| p.loops).unwrap_or(0);
    m.ret_i32(r);
}

fn set_volume(m: &mut Machine) {
    let (this, _sel, vol): (Id, Sel, f32) = m.args();
    let voice = player(m, this).map(|p| p.voice);
    if let Some(p) = m.objc.host_mut::<PlayerData>(this) {
        p.volume = vol.clamp(0.0, 1.0);
    }
    if let Some(voice) = voice {
        mixer(m).with(voice, |v| v.gain = vol.clamp(0.0, 1.0));
    }
}

fn volume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).map(|p| p.volume).unwrap_or(1.0);
    m.ret_f32(r);
}

fn current_time(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match player(m, this).map(|p| p.voice) {
        Some(voice) => mixer(m).with(voice, |v| v.pos / v.sound.rate.max(1) as f64).unwrap_or(0.0),
        None => 0.0,
    };
    m.ret_f64(r);
}

fn set_current_time(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, f64) = m.args();
    if let Some(voice) = player(m, this).map(|p| p.voice) {
        mixer(m).with(voice, |v| v.pos = (t.max(0.0) * v.sound.rate as f64).min((v.sound.frames.len() / 2) as f64));
    }
}

fn duration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).map(|p| p.duration).unwrap_or(0.0);
    m.ret_f64(r);
}

fn pan(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).map(|p| p.pan).unwrap_or(0.0);
    m.ret_f32(r);
}

fn set_pan(m: &mut Machine) {
    let (this, _sel, pan): (Id, Sel, f32) = m.args();
    let pan = pan.clamp(-1.0, 1.0);
    let voice = player(m, this).map(|p| p.voice);
    if let Some(p) = m.objc.host_mut::<PlayerData>(this) {
        p.pan = pan;
    }
    if let Some(voice) = voice {
        mixer(m).with(voice, |v| v.pan = ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0)));
    }
}

fn number_of_channels(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).map(|p| p.channels).unwrap_or(0);
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    if let Some(p) = m.objc.host_mut::<PlayerData>(this) {
        p.delegate = d;
    }
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).map(|p| p.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).map(|p| p.url).unwrap_or(NIL);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((voice, url)) = player(m, this).map(|p| (p.voice, p.url)) {
        mixer(m).remove(voice);
        m.fw.audio.players.remove(&voice);
        objc::release(m, url);
    }
    free_object(m, this);
}

pub fn deliver_finished(m: &mut Machine) {
    let Some(mx) = m.fw.audio.mixer.as_ref() else {
        return;
    };
    let done = mx.take_finished();
    for voice in done {
        if let Some(id) = m.fw.audio.system_voices.remove(&voice) {
            mixer(m).remove(voice);
            if let Some((proc_, data)) = m.fw.audio.sound_completions.get(&id).copied() {
                m.call_guest(proc_, &[id, data]);
            }
            continue;
        }
        if let Some(p) = m.fw.audio.players.get(&voice).copied() {
            let d = player(m, p).map(|x| x.delegate).unwrap_or(NIL);
            if d != NIL && objc::responds_to(m, d, "audioPlayerDidFinishPlaying:successfully:") {
                objc::retain(m, p);
                msg(m, d, "audioPlayerDidFinishPlaying:successfully:", &[p, 1]);
                objc::release(m, p);
            }
        } else {
            super::openal::voice_finished(m, voice);
        }
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_AudioSessionInitialize", session_initialize),
    ("_AudioSessionSetActive", session_set_active),
    ("_AudioSessionSetProperty", session_set_property),
    ("_AudioSessionGetProperty", session_get_property),
    ("_AudioSessionGetPropertySize", session_get_property_size),
    ("_AudioSessionAddPropertyListener", session_add_listener),
    ("_AudioSessionRemovePropertyListener", session_remove_listener),
    ("_AudioSessionRemovePropertyListenerWithUserData", session_remove_listener_with_data),
    ("_AudioServicesPlaySystemSound", play_system_sound),
    ("_AudioServicesPlayAlertSound", play_system_sound),
    ("_AudioServicesCreateSystemSoundID", create_system_sound),
    ("_AudioServicesDisposeSystemSoundID", dispose_system_sound),
    ("_AudioServicesAddSystemSoundCompletion", add_sound_completion),
    ("_AudioServicesRemoveSystemSoundCompletion", remove_sound_completion),
];

pub const DATA: &[(&str, DataFn)] = &[];

pub const CLASS_GROUPS: &[&[ClassTemplate]] = &[&[ClassTemplate {
    name: "AVAudioPlayer",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("initWithContentsOfURL:error:", init_with_contents_of_url),
        ("initWithData:error:", init_with_data),
        ("play", play),
        ("playAtTime:", play_at_time),
        ("deviceCurrentTime", device_current_time),
        ("pause", pause),
        ("stop", stop),
        ("prepareToPlay", prepare_to_play),
        ("isPlaying", is_playing),
        ("setNumberOfLoops:", set_number_of_loops),
        ("numberOfLoops", number_of_loops),
        ("setVolume:", set_volume),
        ("volume", volume),
        ("currentTime", current_time),
        ("setCurrentTime:", set_current_time),
        ("duration", duration),
        ("numberOfChannels", number_of_channels),
        ("pan", pan),
        ("setPan:", set_pan),
        ("setDelegate:", set_delegate),
        ("delegate", delegate),
        ("url", url),
        ("dealloc", dealloc),
    ],
}]];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn get(b: &mut Bench, id: &[u8; 4]) -> (u32, u32, u32) {
        let size = b.alloc(4);
        let out = b.alloc(8);
        b.write(size, &8u32.to_le_bytes());
        b.write(out, &[0; 8]);
        let r = b.call_u32("_AudioSessionGetProperty", &[u32::from_be_bytes(*id), size, out]);
        (r, b.read_u32(size), b.read_u32(out))
    }

    #[test]
    fn session_reports_the_current_hardware_buffer_and_output_channels() {
        let mut b = Bench::new();
        let (r, size, bits) = get(&mut b, b"chbd");
        assert_eq!((r, size), (0, 4));
        let secs = f32::from_bits(bits);
        assert!(secs > 0.001 && secs < 0.1);
        assert_eq!(get(&mut b, b"choc"), (0, 4, 2));
    }
}
