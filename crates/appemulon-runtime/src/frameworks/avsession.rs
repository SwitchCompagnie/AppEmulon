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
    #[serde(default)]
    speaker_override: bool,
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
            speaker_override: false,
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
    m.fw.avsession.speaker_override = false;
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

fn output_volume(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = super::mediaplayer::system_volume(m);
    m.ret_f32(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PortDescription {
    port_type: Id,
    name: Id,
    uid: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RouteDescription {
    inputs: Id,
    outputs: Id,
}

const DEFAULT_TO_SPEAKER: u32 = 0x8;

fn new_port(m: &mut Machine, port_type: &str, name: &str, uid: &str) -> Id {
    let cls = objc::class_named(m, "AVAudioSessionPortDescription");
    let o = alloc_object(m, cls);
    let port_type = get_or_constant(m, port_type);
    let name = crate::foundation::string::new_string(m, name);
    let uid = crate::foundation::string::new_string(m, uid);
    m.objc.set_host(o, PortDescription { port_type, name, uid });
    autorelease(m, o)
}

fn category_records(m: &Machine) -> bool {
    let category = m.fw.avsession.category.as_str();
    category == "AVAudioSessionCategoryRecord" || category == "AVAudioSessionCategoryPlayAndRecord"
}

fn builtin_mic(m: &mut Machine) -> Id {
    let ipad = crate::uikit::device() == crate::uikit::Device::IPad;
    let name = if ipad { "iPad Microphone" } else { "iPhone Microphone" };
    new_port(m, "MicrophoneBuiltIn", name, "Built-In Microphone")
}

fn available_inputs(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let mut inputs = Vec::new();
    if category_records(m) && super::mic::host_has_input() {
        inputs.push(builtin_mic(m));
    }
    let r = crate::foundation::array::new_array_autoreleased(m, &inputs);
    m.ret_u32(r);
}

fn current_route(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let category = m.fw.avsession.category.clone();
    let ipad = crate::uikit::device() == crate::uikit::Device::IPad;
    let mut inputs = Vec::new();
    if category_records(m) {
        inputs.push(builtin_mic(m));
    }
    let mut outputs = Vec::new();
    if category != "AVAudioSessionCategoryRecord" {
        let receiver = category == "AVAudioSessionCategoryPlayAndRecord" && m.fw.avsession.category_options & DEFAULT_TO_SPEAKER == 0 && !m.fw.avsession.speaker_override && !ipad;
        outputs.push(if receiver { new_port(m, "Receiver", "Receiver", "Built-In Receiver") } else { new_port(m, "Speaker", "Speaker", "Speaker") });
    }
    let inputs = crate::foundation::array::new_array(m, &inputs);
    let outputs = crate::foundation::array::new_array(m, &outputs);
    let cls = objc::class_named(m, "AVAudioSessionRouteDescription");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, RouteDescription { inputs, outputs });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn route_inputs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RouteDescription>(this).map(|d| d.inputs).unwrap_or(NIL);
    m.ret_u32(r);
}

fn route_outputs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RouteDescription>(this).map(|d| d.outputs).unwrap_or(NIL);
    m.ret_u32(r);
}

fn route_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((i, o)) = m.objc.host::<RouteDescription>(this).map(|d| (d.inputs, d.outputs)) {
        objc::release(m, i);
        objc::release(m, o);
    }
    objc::free_object(m, this);
}

fn port_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PortDescription>(this).map(|d| d.port_type).unwrap_or(NIL);
    m.ret_u32(r);
}

fn port_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PortDescription>(this).map(|d| d.name).unwrap_or(NIL);
    m.ret_u32(r);
}

fn port_uid(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PortDescription>(this).map(|d| d.uid).unwrap_or(NIL);
    m.ret_u32(r);
}

fn port_no_list(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn port_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((n, u)) = m.objc.host::<PortDescription>(this).map(|d| (d.name, d.uid)) {
        objc::release(m, n);
        objc::release(m, u);
    }
    objc::free_object(m, this);
}

const PORT_OVERRIDE_NONE: u32 = 0;
const PORT_OVERRIDE_SPEAKER: u32 = u32::from_be_bytes(*b"spkr");

fn override_output_port(m: &mut Machine) {
    let (_this, _sel, port, err): (Id, Sel, u32, GuestPtr) = m.args();
    let valid = port == PORT_OVERRIDE_NONE || port == PORT_OVERRIDE_SPEAKER;
    if !valid || m.fw.avsession.category != "AVAudioSessionCategoryPlayAndRecord" {
        if err != 0 {
            let e = crate::foundation::error::new_error(m, "NSOSStatusErrorDomain", -50, "The operation couldn't be completed.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
        return;
    }
    m.fw.avsession.speaker_override = port == PORT_OVERRIDE_SPEAKER;
    m.ret_bool(true);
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

const RECORD_PERMISSION_GRANTED: u32 = u32::from_be_bytes(*b"grnt");

fn record_permission(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(RECORD_PERMISSION_GRANTED);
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

fn renew_credentials(m: &mut Machine) {
    let (_this, _sel, _account, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let e = crate::foundation::error::new_error(m, "com.apple.accounts", 6, "The account was not found.");
    crate::foundation::runloop::call_block_later(m, handler, &[2, e]);
}

fn save_account(m: &mut Machine) {
    let (_this, _sel, _account, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let e = crate::foundation::error::new_error(m, "com.apple.accounts", 7, "The application does not have permission to save this account.");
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
    port_builtin_mic => "MicrophoneBuiltIn",
    port_headset_mic => "MicrophoneWired",
    pitch_low_quality => "LowQualityZeroLatency",
    pitch_time_domain => "TimeDomain",
    pitch_spectral => "Spectral",
    pitch_varispeed => "Varispeed",
    route_previous => "AVAudioSessionRouteChangePreviousRouteKey",
    mode_default => "AVAudioSessionModeDefault",
    mode_voice_chat => "AVAudioSessionModeVoiceChat",
    mode_game_chat => "AVAudioSessionModeGameChat",
    mode_video_recording => "AVAudioSessionModeVideoRecording",
    mode_measurement => "AVAudioSessionModeMeasurement",
    acc_twitter => "com.apple.twitter",
    acc_facebook => "com.apple.facebook",
    acc_changed => "ACAccountStoreDidChangeNotification",
    fb_app_id => "ACFacebookAppIdKey",
    fb_permissions => "ACFacebookPermissionsKey",
    fb_audience => "ACFacebookAudienceKey",
    fb_everyone => "everyone",
    fb_friends => "friends",
    fb_only_me => "me",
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
    ("_AVAudioSessionPortBuiltInMic", port_builtin_mic),
    ("_AVAudioSessionPortHeadsetMic", port_headset_mic),
    ("_AVAudioTimePitchAlgorithmLowQualityZeroLatency", pitch_low_quality),
    ("_AVAudioTimePitchAlgorithmTimeDomain", pitch_time_domain),
    ("_AVAudioTimePitchAlgorithmSpectral", pitch_spectral),
    ("_AVAudioTimePitchAlgorithmVarispeed", pitch_varispeed),
    ("_AVAudioSessionRouteChangePreviousRouteKey", route_previous),
    ("_AVAudioSessionModeDefault", mode_default),
    ("_AVAudioSessionModeVoiceChat", mode_voice_chat),
    ("_AVAudioSessionModeGameChat", mode_game_chat),
    ("_AVAudioSessionModeVideoRecording", mode_video_recording),
    ("_AVAudioSessionModeMeasurement", mode_measurement),
    ("_ACAccountTypeIdentifierTwitter", acc_twitter),
    ("_ACAccountTypeIdentifierFacebook", acc_facebook),
    ("_ACAccountStoreDidChangeNotification", acc_changed),
    ("_ACFacebookAppIdKey", fb_app_id),
    ("_ACFacebookPermissionsKey", fb_permissions),
    ("_ACFacebookAudienceKey", fb_audience),
    ("_ACFacebookAudienceEveryone", fb_everyone),
    ("_ACFacebookAudienceFriends", fb_friends),
    ("_ACFacebookAudienceOnlyMe", fb_only_me),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AccountData {
    identifier: Id,
    account_type: Id,
    description: Id,
    username: Id,
    credential: Id,
}

fn account_data(m: &mut Machine, this: Id) -> &mut AccountData {
    if m.objc.host::<AccountData>(this).is_none() {
        m.objc.set_host(this, AccountData::default());
    }
    m.objc.host_mut::<AccountData>(this).expect("ACAccount")
}

fn account_init_with_type(m: &mut Machine) {
    let (this, _sel, ty): (Id, Sel, Id) = m.args();
    let uuid = objc::msg_class(m, "NSUUID", "UUID", &[]);
    let s = objc::msg(m, uuid, "UUIDString", &[]);
    let identifier = objc::msg(m, s, "copy", &[]);
    let account_type = objc::retain(m, ty);
    m.objc.set_host(this, AccountData { identifier, account_type, ..AccountData::default() });
    m.ret_u32(this);
}

fn account_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = account_data(m, this).identifier;
    m.ret_u32(r);
}

fn account_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = account_data(m, this).account_type;
    m.ret_u32(r);
}

fn account_set_type(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut account_data(m, this).account_type, v);
    objc::release(m, old);
}

fn account_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = account_data(m, this).description;
    m.ret_u32(r);
}

fn copied(m: &mut Machine, v: Id) -> Id {
    if v == NIL {
        NIL
    } else {
        objc::msg(m, v, "copy", &[])
    }
}

fn account_set_description(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = copied(m, v);
    let old = std::mem::replace(&mut account_data(m, this).description, v);
    objc::release(m, old);
}

fn account_username(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = account_data(m, this).username;
    m.ret_u32(r);
}

fn account_set_username(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = copied(m, v);
    let old = std::mem::replace(&mut account_data(m, this).username, v);
    objc::release(m, old);
}

fn account_credential(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = account_data(m, this).credential;
    m.ret_u32(r);
}

fn account_set_credential(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut account_data(m, this).credential, v);
    objc::release(m, old);
}

fn account_full_name(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn account_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<AccountData>(this) {
        let ids = [d.identifier, d.account_type, d.description, d.username, d.credential];
        for o in ids {
            objc::release(m, o);
        }
    }
    objc::free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CredentialData {
    token: Id,
    secret: Id,
    refresh: Id,
    expiry: Id,
}

fn credential_init_oauth(m: &mut Machine) {
    let (this, _sel, token, secret): (Id, Sel, Id, Id) = m.args();
    let token = copied(m, token);
    let secret = copied(m, secret);
    m.objc.set_host(this, CredentialData { token, secret, ..CredentialData::default() });
    m.ret_u32(this);
}

fn credential_init_oauth2(m: &mut Machine) {
    let (this, _sel, token, refresh, expiry): (Id, Sel, Id, Id, Id) = m.args();
    let token = copied(m, token);
    let refresh = copied(m, refresh);
    let expiry = objc::retain(m, expiry);
    m.objc.set_host(this, CredentialData { token, refresh, expiry, ..CredentialData::default() });
    m.ret_u32(this);
}

fn credential_token(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CredentialData>(this).map(|d| d.token).unwrap_or(NIL);
    m.ret_u32(r);
}

fn credential_set_token(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = copied(m, v);
    if m.objc.host::<CredentialData>(this).is_none() {
        m.objc.set_host(this, CredentialData::default());
    }
    let old = m.objc.host_mut::<CredentialData>(this).map(|d| std::mem::replace(&mut d.token, v)).unwrap_or(NIL);
    objc::release(m, old);
}

fn credential_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<CredentialData>(this) {
        let ids = [d.token, d.secret, d.refresh, d.expiry];
        for o in ids {
            objc::release(m, o);
        }
    }
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVAudioSessionRouteDescription",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("inputs", route_inputs), ("outputs", route_outputs), ("dealloc", route_dealloc)],
    },
    ClassTemplate {
        name: "AVAudioSessionPortDescription",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("portType", port_type),
            ("portName", port_name),
            ("UID", port_uid),
            ("channels", port_no_list),
            ("dataSources", port_no_list),
            ("dealloc", port_dealloc),
        ],
    },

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
            ("outputVolume", output_volume),
            ("currentRoute", current_route),
            ("availableInputs", available_inputs),
            ("secondaryAudioShouldBeSilencedHint", other_audio_playing),
            ("setActive:withFlags:error:", set_active_flags),
            ("setActive:withOptions:error:", set_active_flags),
            ("overrideOutputAudioPort:error:", override_output_port),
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
            ("recordPermission", record_permission),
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
            ("renewCredentialsForAccount:completion:", renew_credentials),
            ("saveAccount:withCompletionHandler:", save_account),
        ],
    },
    ClassTemplate {
        name: "ACAccountType",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("identifier", type_identifier), ("accountTypeDescription", type_description), ("accessGranted", no), ("dealloc", type_dealloc)],
    },
    ClassTemplate {
        name: "ACAccount",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithAccountType:", account_init_with_type),
            ("identifier", account_identifier),
            ("accountType", account_type),
            ("setAccountType:", account_set_type),
            ("accountDescription", account_description),
            ("setAccountDescription:", account_set_description),
            ("username", account_username),
            ("setUsername:", account_set_username),
            ("userFullName", account_full_name),
            ("credential", account_credential),
            ("setCredential:", account_set_credential),
            ("dealloc", account_dealloc),
        ],
    },
    ClassTemplate {
        name: "ACAccountCredential",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithOAuthToken:tokenSecret:", credential_init_oauth),
            ("initWithOAuth2Token:refreshToken:expiryDate:", credential_init_oauth2),
            ("oauthToken", credential_token),
            ("setOauthToken:", credential_set_token),
            ("dealloc", credential_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn facebook_account_constants() {
        let mut b = Bench::new();
        for (sym, want) in [("_ACFacebookAudienceOnlyMe", "me"), ("_ACFacebookAudienceFriends", "friends"), ("_ACFacebookAppIdKey", "ACFacebookAppIdKey")] {
            let cell = crate::dyld::resolve_symbol(&mut b.m, sym).unwrap();
            let s = b.read_u32(cell);
            assert_eq!(b.to_string(s).as_deref(), Some(want));
        }
    }
}
