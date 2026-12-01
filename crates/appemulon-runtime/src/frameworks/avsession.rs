use crate::foundation::string::{get_or_constant, new_autoreleased, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct State {
    session: Id,
    delegate: Id,
    category: String,
    category_options: u32,
    mode: String,
    preferred_rate: f64,
    preferred_buffer: f64,
}

impl Default for State {
    fn default() -> Self {
        State {
            session: NIL,
            delegate: NIL,
            category: "AVAudioSessionCategorySoloAmbient".into(),
            category_options: 0,
            mode: "AVAudioSessionModeDefault".into(),
            preferred_rate: 0.0,
            preferred_buffer: 0.0,
        }
    }
}

const CATEGORIES: &[(&str, &[u8; 4])] = &[
    ("AVAudioSessionCategoryAmbient", b"ambi"),
    ("AVAudioSessionCategorySoloAmbient", b"solo"),
    ("AVAudioSessionCategoryPlayback", b"medi"),
    ("AVAudioSessionCategoryRecord", b"reca"),
    ("AVAudioSessionCategoryPlayAndRecord", b"plar"),
    ("AVAudioSessionCategoryAudioProcessing", b"proc"),
];

fn shared_instance(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.avsession.session == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.avsession.session = o;
    }
    let r = m.fw.avsession.session;
    m.ret_u32(r);
}

fn set_category(m: &mut Machine) {
    let (_this, _sel, cat, err): (Id, Sel, Id, GuestPtr) = m.args();
    apply_category(m, cat, 0, err);
}

fn set_category_options(m: &mut Machine) {
    let (_this, _sel, cat, options, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    apply_category(m, cat, options, err);
}

fn category_options(m: &mut Machine) {
    let r = m.fw.avsession.category_options;
    m.ret_u32(r);
}

fn apply_category(m: &mut Machine, cat: Id, options: u32, err: GuestPtr) {
    let c = to_rust(m, cat);
    let Some((_, code)) = CATEGORIES.iter().find(|(n, _)| *n == c) else {
        if err != 0 {
            let e = crate::foundation::error::new_error(m, "NSOSStatusErrorDomain", -50, "The operation couldn't be completed.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
        return;
    };
    m.fw.audio.properties.insert(u32::from_be_bytes(*b"acat"), u32::from_be_bytes(**code).to_le_bytes().to_vec());
    m.fw.avsession.category = c;
    m.fw.avsession.category_options = options;
    m.ret_bool(true);
}

fn category(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let c = m.fw.avsession.category.clone();
    let r = get_or_constant(m, &c);
    m.ret_u32(r);
}

fn set_mode(m: &mut Machine) {
    let (_this, _sel, mode, _err): (Id, Sel, Id, GuestPtr) = m.args();
    let v = to_rust(m, mode);
    m.fw.avsession.mode = v;
    m.ret_bool(true);
}

fn mode(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let c = m.fw.avsession.mode.clone();
    let r = get_or_constant(m, &c);
    m.ret_u32(r);
}

fn other_audio_playing(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn set_active(m: &mut Machine) {
    let (_this, _sel, active, _err): (Id, Sel, bool, GuestPtr) = m.args();
    m.fw.audio.active = active;
    super::audio::mixer(m);
    m.ret_bool(true);
}

fn set_active_flags(m: &mut Machine) {
    let (_this, _sel, active, _flags, _err): (Id, Sel, bool, u32, GuestPtr) = m.args();
    m.fw.audio.active = active;
    super::audio::mixer(m);
    m.ret_bool(true);
}

fn set_delegate(m: &mut Machine) {
    let (_this, _sel, d): (Id, Sel, Id) = m.args();
    m.fw.avsession.delegate = d;
}

fn delegate(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.avsession.delegate;
    m.ret_u32(r);
}

fn set_preferred_rate(m: &mut Machine) {
    let (_this, _sel, rate, _err): (Id, Sel, f64, GuestPtr) = m.args();
    m.fw.avsession.preferred_rate = rate;
    m.ret_bool(true);
}

fn preferred_rate(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.avsession.preferred_rate;
    m.ret_f64(r);
}

fn current_rate(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f64(44100.0);
}

fn set_preferred_buffer(m: &mut Machine) {
    let (_this, _sel, d, _err): (Id, Sel, f64, GuestPtr) = m.args();
    m.fw.avsession.preferred_buffer = d;
    m.ret_bool(true);
}

fn preferred_buffer(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.avsession.preferred_buffer;
    m.ret_f64(r);
}

fn io_buffer_duration(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f64(super::audiounit::SLICE_FRAMES as f64 / 44100.0);
}

fn output_channels(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(2);
}

fn no(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn input_available(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(super::mic::host_has_input());
}

fn input_channels(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(super::mic::host_has_input() as u32);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AccountType {
    identifier: Id,
}

fn store_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn account_type_with_identifier(m: &mut Machine) {
    let (_this, _sel, ident): (Id, Sel, Id) = m.args();
    let cls = objc::class_named(m, "ACAccountType");
    let o = alloc_object(m, cls);
    let ident = objc::msg(m, ident, "copy", &[]);
    m.objc.set_host(o, AccountType { identifier: ident });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn accounts_with_type(m: &mut Machine) {
    let (_this, _sel, _ty): (Id, Sel, Id) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn accounts(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn request_access(m: &mut Machine) {
    let (_this, _sel, _ty, handler): (Id, Sel, Id, GuestPtr) = m.args();
    crate::foundation::runloop::call_block_later(m, handler, &[0, NIL]);
}

fn request_access_options(m: &mut Machine) {
    let (_this, _sel, _ty, _opts, handler): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let e = crate::foundation::error::new_error(m, "com.apple.accounts", 6, "No accounts of this type are set up on this device.");
    crate::foundation::runloop::call_block_later(m, handler, &[0, e]);
}

fn type_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<AccountType>(this).map(|t| t.identifier).unwrap_or(NIL);
    m.ret_u32(r);
}

fn type_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let ident = m.objc.host::<AccountType>(this).map(|t| t.identifier).unwrap_or(NIL);
    let id = if ident == NIL { String::new() } else { to_rust(m, ident) };
    let name = match id.as_str() {
        "com.apple.twitter" => "Twitter",
        "com.apple.facebook" => "Facebook",
        "com.apple.sinaweibo" => "Sina Weibo",
        _ => "",
    };
    let r = new_autoreleased(m, name);
    m.ret_u32(r);
}

fn type_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(i) = m.objc.host::<AccountType>(this).map(|t| t.identifier) {
        objc::release(m, i);
    }
    objc::free_object(m, this);
}

fn cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = get_or_constant(m, s);
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, o);
    p
}

macro_rules! constants {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { cell(m, $v) })*
    };
}

constants! {
    cat_ambient => "AVAudioSessionCategoryAmbient",
    cat_solo => "AVAudioSessionCategorySoloAmbient",
    cat_playback => "AVAudioSessionCategoryPlayback",
    cat_record => "AVAudioSessionCategoryRecord",
    cat_play_record => "AVAudioSessionCategoryPlayAndRecord",
    cat_processing => "AVAudioSessionCategoryAudioProcessing",
    cat_multi_route => "AVAudioSessionCategoryMultiRoute",
    media_reset => "AVAudioSessionMediaServicesWereResetNotification",
    port_receiver => "Receiver",
    route_previous => "AVAudioSessionRouteChangePreviousRouteKey",
    mode_default => "AVAudioSessionModeDefault",
    mode_voice_chat => "AVAudioSessionModeVoiceChat",
    mode_game_chat => "AVAudioSessionModeGameChat",
    mode_video_recording => "AVAudioSessionModeVideoRecording",
    mode_measurement => "AVAudioSessionModeMeasurement",
    acc_twitter => "com.apple.twitter",
    acc_facebook => "com.apple.facebook",
    acc_changed => "ACAccountStoreDidChangeNotification",
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_AVAudioSessionCategoryAmbient", cat_ambient),
    ("_AVAudioSessionCategorySoloAmbient", cat_solo),
    ("_AVAudioSessionCategoryPlayback", cat_playback),
    ("_AVAudioSessionCategoryRecord", cat_record),
    ("_AVAudioSessionCategoryPlayAndRecord", cat_play_record),
    ("_AVAudioSessionCategoryAudioProcessing", cat_processing),
    ("_AVAudioSessionCategoryMultiRoute", cat_multi_route),
    ("_AVAudioSessionMediaServicesWereResetNotification", media_reset),
    ("_AVAudioSessionPortBuiltInReceiver", port_receiver),
    ("_AVAudioSessionRouteChangePreviousRouteKey", route_previous),
    ("_AVAudioSessionModeDefault", mode_default),
    ("_AVAudioSessionModeVoiceChat", mode_voice_chat),
    ("_AVAudioSessionModeGameChat", mode_game_chat),
    ("_AVAudioSessionModeVideoRecording", mode_video_recording),
    ("_AVAudioSessionModeMeasurement", mode_measurement),
    ("_ACAccountTypeIdentifierTwitter", acc_twitter),
    ("_ACAccountTypeIdentifierFacebook", acc_facebook),
    ("_ACAccountStoreDidChangeNotification", acc_changed),
];

pub const CLASSES: &[ClassTemplate] = &[

    ClassTemplate {
        name: "AVAudioSession",
        superclass: Some("NSObject"),
        class_methods: &[("sharedInstance", shared_instance)],
        instance_methods: &[
            ("setCategory:error:", set_category),
            ("setCategory:withOptions:error:", set_category_options),
            ("categoryOptions", category_options),
            ("category", category),
            ("setMode:error:", set_mode),
            ("mode", mode),
            ("setActive:error:", set_active),
            ("isOtherAudioPlaying", other_audio_playing),
            ("secondaryAudioShouldBeSilencedHint", other_audio_playing),
            ("setActive:withFlags:error:", set_active_flags),
            ("setDelegate:", set_delegate),
            ("delegate", delegate),
            ("setPreferredHardwareSampleRate:error:", set_preferred_rate),
            ("preferredHardwareSampleRate", preferred_rate),
            ("currentHardwareSampleRate", current_rate),
            ("setPreferredIOBufferDuration:error:", set_preferred_buffer),
            ("preferredIOBufferDuration", preferred_buffer),
            ("currentHardwareOutputNumberOfChannels", output_channels),
            ("currentHardwareInputNumberOfChannels", input_channels),
            ("inputIsAvailable", input_available),
            ("isInputAvailable", input_available),
            ("sampleRate", current_rate),
            ("preferredSampleRate", preferred_rate),
            ("setPreferredSampleRate:error:", set_preferred_rate),
            ("IOBufferDuration", io_buffer_duration),
            ("outputNumberOfChannels", output_channels),
            ("inputNumberOfChannels", input_channels),
        ],
    },
    ClassTemplate {
        name: "ACAccountStore",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", store_init),
            ("accountTypeWithAccountTypeIdentifier:", account_type_with_identifier),
            ("accountsWithAccountType:", accounts_with_type),
            ("accounts", accounts),
            ("requestAccessToAccountsWithType:withCompletionHandler:", request_access),
            ("requestAccessToAccountsWithType:options:completion:", request_access_options),
        ],
    },
    ClassTemplate {
        name: "ACAccountType",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("identifier", type_identifier), ("accountTypeDescription", type_description), ("accessGranted", no), ("dealloc", type_dealloc)],
    },
];
