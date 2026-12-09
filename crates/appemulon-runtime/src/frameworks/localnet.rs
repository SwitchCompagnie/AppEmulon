use crate::foundation::runloop::send_later;
use crate::foundation::string::{get_or_constant, new_autoreleased};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const GK_SESSION_PEER_NOT_FOUND: i32 = 30501;
const GK_VOICE_UNABLE_TO_CONNECT: i32 = 32002;
const NS_NET_SERVICES_UNKNOWN: i32 = -72000;
const NS_NET_SERVICES_NOT_FOUND: i32 = -72002;
const NS_NET_SERVICES_ACTIVITY_IN_PROGRESS: i32 = -72003;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Session {
    session_id: Id,
    display_name: Id,
    peer_id: Id,
    mode: i32,
    delegate: Id,
    available: bool,
    handler: Id,
    context: GuestPtr,
    timeout: f64,
}

fn session(m: &mut Machine, this: Id) -> &mut Session {
    if m.objc.host::<Session>(this).is_none() {
        m.objc.set_host(this, Session { timeout: 20.0, ..Default::default() });
    }
    m.objc.host_mut::<Session>(this).expect("session")
}

fn set_error(m: &mut Machine, out: GuestPtr, domain: &str, code: i32, text: &str) {
    if out != 0 {
        let e = crate::foundation::error::new_error(m, domain, code, text);
        m.mem_mut().write_u32(out, e);
    }
}

fn copy_or_nil(m: &mut Machine, o: Id) -> Id {
    if o == NIL { NIL } else { msg(m, o, "copy", &[]) }
}

fn gk_init(m: &mut Machine) {
    let (this, _sel, sid, name, mode): (Id, Sel, Id, Id, i32) = m.args();
    let sid = if sid == NIL {
        let b = msg_class(m, "NSBundle", "mainBundle", &[]);
        let i = msg(m, b, "bundleIdentifier", &[]);
        copy_or_nil(m, i)
    } else {
        copy_or_nil(m, sid)
    };
    let name = if name == NIL {
        let s = new_autoreleased(m, crate::uikit::device_model());
        copy_or_nil(m, s)
    } else {
        copy_or_nil(m, name)
    };
    let n = crate::libc::stdlib::arc4_next(m) % 1_000_000_000 + 1;
    let pid = crate::foundation::string::new_string(m, &n.to_string());
    let s = session(m, this);
    s.session_id = sid;
    s.display_name = name;
    s.peer_id = pid;
    s.mode = mode;
    m.ret_u32(this);
}

macro_rules! session_get {
    ($name:ident, $field:ident) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = session(m, this).$field;
            m.ret_u32(r);
        }
    };
}

session_get!(gk_session_id, session_id);
session_get!(gk_display_name, display_name);
session_get!(gk_peer_id, peer_id);
session_get!(gk_delegate, delegate);

fn gk_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = session(m, this).mode;
    m.ret_i32(r);
}

fn gk_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    session(m, this).delegate = d;
}

fn gk_available(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = session(m, this).available;
    m.ret_bool(r);
}

fn gk_set_available(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    session(m, this).available = v;
}

fn gk_timeout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = session(m, this).timeout;
    m.ret_f64(r);
}

fn gk_set_timeout(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    session(m, this).timeout = v;
}

fn gk_set_handler(m: &mut Machine) {
    let (this, _sel, h, ctx): (Id, Sel, Id, GuestPtr) = m.args();
    let s = session(m, this);
    s.handler = h;
    s.context = ctx;
}

fn gk_peers(m: &mut Machine) {
    let (_this, _sel, _state): (Id, Sel, i32) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn gk_display_name_for(m: &mut Machine) {
    let (this, _sel, peer): (Id, Sel, Id) = m.args();
    let (pid, name) = {
        let s = session(m, this);
        (s.peer_id, s.display_name)
    };
    let r = if peer != NIL && crate::foundation::util::obj_equal(m, peer, pid) { name } else { NIL };
    m.ret_u32(r);
}

fn gk_connect(m: &mut Machine) {
    let (this, _sel, peer, _timeout): (Id, Sel, Id, f64) = m.args();
    let d = session(m, this).delegate;
    if d != NIL && objc::responds_to(m, d, "session:connectionWithPeerFailed:withError:") {
        let e = crate::foundation::error::new_error(m, "com.apple.gamekit.GKSessionErrorDomain", GK_SESSION_PEER_NOT_FOUND, "The peer is not available.");
        send_later(m, d, "session:connectionWithPeerFailed:withError:", &[this, peer, e], &[peer, e]);
    }
}

fn gk_accept(m: &mut Machine) {
    let (_this, _sel, _peer, err): (Id, Sel, Id, GuestPtr) = m.args();
    set_error(m, err, "com.apple.gamekit.GKSessionErrorDomain", GK_SESSION_PEER_NOT_FOUND, "The peer is not available.");
    m.ret_bool(false);
}

fn gk_deny(m: &mut Machine) {
    let (_this, _sel, _peer): (Id, Sel, Id) = m.args();
}

fn gk_cancel_connect(m: &mut Machine) {
    let (_this, _sel, _peer): (Id, Sel, Id) = m.args();
}

fn gk_disconnect_all(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn gk_disconnect_peer(m: &mut Machine) {
    let (_this, _sel, _peer): (Id, Sel, Id) = m.args();
}

fn gk_send(m: &mut Machine) {
    let (_this, _sel, _data, peers, _mode, err): (Id, Sel, Id, Id, i32, GuestPtr) = m.args();
    let n = if peers == NIL { 0 } else { msg(m, peers, "count", &[]) };
    if n == 0 {
        m.ret_bool(true);
        return;
    }
    set_error(m, err, "com.apple.gamekit.GKSessionErrorDomain", GK_SESSION_PEER_NOT_FOUND, "The peer is not connected.");
    m.ret_bool(false);
}

fn gk_send_all(m: &mut Machine) {
    let (_this, _sel, _data, _mode, _err): (Id, Sel, Id, i32, GuestPtr) = m.args();
    m.ret_bool(true);
}

fn gk_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = m.objc.host::<Session>(this) {
        let objs = [s.session_id, s.display_name, s.peer_id];
        crate::foundation::util::release_all(m, &objs);
    }
    free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct VoiceChat {
    client: Id,
    muted: bool,
    volume: f32,
}

fn voice_service(m: &mut Machine) -> Id {
    if m.fw.localnet.voice == NIL {
        let cls = objc::class_named(m, "GKVoiceChatService");
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.objc.set_host(o, VoiceChat { volume: 1.0, ..Default::default() });
        m.fw.localnet.voice = o;
    }
    m.fw.localnet.voice
}

fn vc_default(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = voice_service(m);
    m.ret_u32(r);
}

fn vc_allowed(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(false);
}

fn vc(m: &mut Machine, this: Id) -> &mut VoiceChat {
    if m.objc.host::<VoiceChat>(this).is_none() {
        m.objc.set_host(this, VoiceChat { volume: 1.0, ..Default::default() });
    }
    m.objc.host_mut::<VoiceChat>(this).expect("voice chat")
}

fn vc_client(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = vc(m, this).client;
    m.ret_u32(r);
}

fn vc_set_client(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    vc(m, this).client = c;
}

fn vc_fail(m: &mut Machine) {
    let (_this, _sel, _participant, err): (Id, Sel, Id, GuestPtr) = m.args();
    set_error(m, err, "com.apple.gamekit.GKVoiceChatServiceErrorDomain", GK_VOICE_UNABLE_TO_CONNECT, "Voice chat is not available on this device.");
    m.ret_bool(false);
}

fn vc_accept(m: &mut Machine) {
    let (_this, _sel, _call, err): (Id, Sel, i32, GuestPtr) = m.args();
    set_error(m, err, "com.apple.gamekit.GKVoiceChatServiceErrorDomain", GK_VOICE_UNABLE_TO_CONNECT, "Voice chat is not available on this device.");
    m.ret_bool(false);
}

fn vc_one_arg(m: &mut Machine) {
    let (_this, _sel, _a): (Id, Sel, u32) = m.args();
}

fn vc_received(m: &mut Machine) {
    let (_this, _sel, _data, _from): (Id, Sel, Id, Id) = m.args();
}

fn vc_muted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = vc(m, this).muted;
    m.ret_bool(r);
}

fn vc_set_muted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    vc(m, this).muted = v;
}

fn vc_volume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = vc(m, this).volume;
    m.ret_f32(r);
}

fn vc_set_volume(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    vc(m, this).volume = v.clamp(0.0, 1.0);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct NetService {
    domain: Id,
    kind: Id,
    name: Id,
    port: i32,
    delegate: Id,
    txt: Id,
}

fn ns(m: &mut Machine, this: Id) -> &mut NetService {
    if m.objc.host::<NetService>(this).is_none() {
        m.objc.set_host(this, NetService { port: -1, ..Default::default() });
    }
    m.objc.host_mut::<NetService>(this).expect("net service")
}

fn ns_init_port(m: &mut Machine) {
    let (this, _sel, domain, kind, name, port): (Id, Sel, Id, Id, Id, i32) = m.args();
    let (domain, kind, name) = (copy_or_nil(m, domain), copy_or_nil(m, kind), copy_or_nil(m, name));
    let s = ns(m, this);
    s.domain = domain;
    s.kind = kind;
    s.name = name;
    s.port = port;
    m.ret_u32(this);
}

fn ns_init(m: &mut Machine) {
    let (this, _sel, domain, kind, name): (Id, Sel, Id, Id, Id) = m.args();
    let (domain, kind, name) = (copy_or_nil(m, domain), copy_or_nil(m, kind), copy_or_nil(m, name));
    let s = ns(m, this);
    s.domain = domain;
    s.kind = kind;
    s.name = name;
    m.ret_u32(this);
}

macro_rules! ns_get {
    ($name:ident, $field:ident) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = ns(m, this).$field;
            m.ret_u32(r);
        }
    };
}

ns_get!(ns_domain, domain);
ns_get!(ns_type, kind);
ns_get!(ns_name, name);
ns_get!(ns_delegate, delegate);
ns_get!(ns_txt, txt);

fn ns_port(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ns(m, this).port;
    m.ret_i32(r);
}

fn ns_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ns(m, this).delegate = d;
}

fn ns_set_txt(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    let d = copy_or_nil(m, d);
    let old = std::mem::replace(&mut ns(m, this).txt, d);
    objc::release(m, old);
    m.ret_bool(true);
}

fn ns_host_name(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn ns_addresses(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn ns_get_streams(m: &mut Machine) {
    let (_this, _sel, input, output): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    let (r, w) = super::cfsocket::socket_pair(m, input, output, None);
    let failure = ("kCFErrorDomainCFNetwork".to_string(), NS_NET_SERVICES_NOT_FOUND, format!("The operation couldn’t be completed. (kCFErrorDomainCFNetwork error {NS_NET_SERVICES_NOT_FOUND}.)"));
    for s in [r, w] {
        if let Some(st) = m.objc.host_mut::<super::cfsocket::ReadStream>(s) {
            st.open_error = Some(failure.clone());
        }
    }
    m.ret_bool(true);
}

fn ns_run_loop(m: &mut Machine) {
    let (_this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
}

fn error_dict(m: &mut Machine, code: i32) -> Id {
    let k_code = get_or_constant(m, "NSNetServicesErrorCode");
    let k_domain = get_or_constant(m, "NSNetServicesErrorDomain");
    let v_code = crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::Int(code as i64));
    let v_domain = crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::Int(10));
    let d = crate::foundation::dictionary::new_dict(m, &[(k_code, v_code), (k_domain, v_domain)]);
    autorelease(m, d)
}

fn ns_publish(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = ns(m, this).delegate;
    if d == NIL {
        return;
    }
    if objc::responds_to(m, d, "netServiceWillPublish:") {
        send_later(m, d, "netServiceWillPublish:", &[this], &[]);
    }
    if objc::responds_to(m, d, "netService:didNotPublish:") {
        let e = error_dict(m, NS_NET_SERVICES_UNKNOWN);
        send_later(m, d, "netService:didNotPublish:", &[this, e], &[e]);
    }
}

fn ns_publish_options(m: &mut Machine) {
    let (this, _sel, _opts): (Id, Sel, u32) = m.args();
    m.cpu.set_reg(0, this);
    ns_publish(m);
}

fn ns_resolve(m: &mut Machine) {
    let (this, _sel, _timeout): (Id, Sel, f64) = m.args();
    let d = ns(m, this).delegate;
    if d != NIL && objc::responds_to(m, d, "netService:didNotResolve:") {
        let e = error_dict(m, NS_NET_SERVICES_NOT_FOUND);
        send_later(m, d, "netService:didNotResolve:", &[this, e], &[e]);
    }
}

fn txt_record(entries: &[(String, Option<Vec<u8>>)]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for (key, value) in entries {
        if key.is_empty() || key.contains('=') {
            return None;
        }
        let mut item = key.as_bytes().to_vec();
        if let Some(v) = value {
            item.push(b'=');
            item.extend_from_slice(v);
        }
        if item.len() > 255 {
            return None;
        }
        out.push(item.len() as u8);
        out.extend(item);
    }
    Some(out)
}

fn ns_data_from_txt(m: &mut Machine) {
    let (_cls, _sel, dict): (Class, Sel, Id) = m.args();
    if dict == NIL {
        m.ret_u32(NIL);
        return;
    }
    let mut entries = Vec::new();
    for (k, v) in crate::foundation::dictionary::entries(m, dict) {
        if !objc::is_kind_of(m, k, "NSString") {
            m.ret_u32(NIL);
            return;
        }
        let key = crate::foundation::string::to_rust(m, k);
        let value = if objc::is_kind_of(m, v, "NSData") {
            Some(crate::foundation::data::bytes_of(m, v))
        } else if objc::is_kind_of(m, v, "NSString") {
            Some(crate::foundation::string::to_rust(m, v).into_bytes())
        } else if objc::is_kind_of(m, v, "NSNull") {
            None
        } else {
            m.ret_u32(NIL);
            return;
        };
        entries.push((key, value));
    }
    let r = match txt_record(&entries) {
        Some(b) => crate::foundation::data::new_data_autoreleased(m, &b),
        None => NIL,
    };
    m.ret_u32(r);
}

fn ns_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = ns(m, this).delegate;
    if d != NIL && objc::responds_to(m, d, "netServiceDidStop:") {
        send_later(m, d, "netServiceDidStop:", &[this], &[]);
    }
}

fn ns_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = m.objc.host::<NetService>(this) {
        let objs = [s.domain, s.kind, s.name, s.txt];
        crate::foundation::util::release_all(m, &objs);
    }
    free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Browser {
    delegate: Id,
    searching: bool,
}

fn br(m: &mut Machine, this: Id) -> &mut Browser {
    if m.objc.host::<Browser>(this).is_none() {
        m.objc.set_host(this, Browser::default());
    }
    m.objc.host_mut::<Browser>(this).expect("browser")
}

fn br_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    br(m, this);
    m.ret_u32(this);
}

fn br_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = br(m, this).delegate;
    m.ret_u32(r);
}

fn br_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    br(m, this).delegate = d;
}

fn br_search(m: &mut Machine) {
    let (this, _sel, _kind, _domain): (Id, Sel, Id, Id) = m.args();
    let d = br(m, this).delegate;
    if br(m, this).searching {
        if d != NIL && objc::responds_to(m, d, "netServiceBrowser:didNotSearch:") {
            let e = error_dict(m, NS_NET_SERVICES_ACTIVITY_IN_PROGRESS);
            send_later(m, d, "netServiceBrowser:didNotSearch:", &[this, e], &[e]);
        }
        return;
    }
    br(m, this).searching = true;
    if d != NIL && objc::responds_to(m, d, "netServiceBrowserWillSearch:") {
        send_later(m, d, "netServiceBrowserWillSearch:", &[this], &[]);
    }
}

fn br_search_domains(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = br(m, this).delegate;
    br(m, this).searching = true;
    if d != NIL && objc::responds_to(m, d, "netServiceBrowserWillSearch:") {
        send_later(m, d, "netServiceBrowserWillSearch:", &[this], &[]);
    }
}

fn br_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let was = std::mem::replace(&mut br(m, this).searching, false);
    let d = br(m, this).delegate;
    if was && d != NIL && objc::responds_to(m, d, "netServiceBrowserDidStopSearch:") {
        send_later(m, d, "netServiceBrowserDidStopSearch:", &[this], &[]);
    }
}

fn br_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    voice: Id,
}

fn k_gk_session_domain(m: &mut Machine) -> GuestPtr {
    let o = get_or_constant(m, "com.apple.gamekit.GKSessionErrorDomain");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn k_gk_voice_domain(m: &mut Machine) -> GuestPtr {
    let o = get_or_constant(m, "com.apple.gamekit.GKVoiceChatServiceErrorDomain");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn k_net_code(m: &mut Machine) -> GuestPtr {
    let o = get_or_constant(m, "NSNetServicesErrorCode");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn k_net_domain(m: &mut Machine) -> GuestPtr {
    let o = get_or_constant(m, "NSNetServicesErrorDomain");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_GKSessionErrorDomain", k_gk_session_domain),
    ("_GKVoiceChatServiceErrorDomain", k_gk_voice_domain),
    ("_NSNetServicesErrorCode", k_net_code),
    ("_NSNetServicesErrorDomain", k_net_domain),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "GKSession",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithSessionID:displayName:sessionMode:", gk_init),
            ("sessionID", gk_session_id),
            ("displayName", gk_display_name),
            ("peerID", gk_peer_id),
            ("sessionMode", gk_mode),
            ("delegate", gk_delegate),
            ("setDelegate:", gk_set_delegate),
            ("isAvailable", gk_available),
            ("available", gk_available),
            ("setAvailable:", gk_set_available),
            ("disconnectTimeout", gk_timeout),
            ("setDisconnectTimeout:", gk_set_timeout),
            ("setDataReceiveHandler:withContext:", gk_set_handler),
            ("peersWithConnectionState:", gk_peers),
            ("displayNameForPeer:", gk_display_name_for),
            ("connectToPeer:withTimeout:", gk_connect),
            ("cancelConnectToPeer:", gk_cancel_connect),
            ("acceptConnectionFromPeer:error:", gk_accept),
            ("denyConnectionFromPeer:", gk_deny),
            ("disconnectFromAllPeers", gk_disconnect_all),
            ("disconnectPeerFromAllPeers:", gk_disconnect_peer),
            ("sendData:toPeers:withDataMode:error:", gk_send),
            ("sendDataToAllPeers:withDataMode:error:", gk_send_all),
            ("dealloc", gk_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKVoiceChatService",
        superclass: Some("NSObject"),
        class_methods: &[("defaultVoiceChatService", vc_default), ("isVoIPAllowed", vc_allowed)],
        instance_methods: &[
            ("client", vc_client),
            ("setClient:", vc_set_client),
            ("startVoiceChatWithParticipantID:error:", vc_fail),
            ("acceptCallID:error:", vc_accept),
            ("denyCallID:", vc_one_arg),
            ("stopVoiceChatWithParticipantID:", vc_one_arg),
            ("receivedData:fromParticipantID:", vc_received),
            ("receivedRealTimeData:fromParticipantID:", vc_received),
            ("isMicrophoneMuted", vc_muted),
            ("setMicrophoneMuted:", vc_set_muted),
            ("remoteParticipantVolume", vc_volume),
            ("setRemoteParticipantVolume:", vc_set_volume),
        ],
    },
    ClassTemplate {
        name: "NSNetService",
        superclass: Some("NSObject"),
        class_methods: &[("dataFromTXTRecordDictionary:", ns_data_from_txt)],
        instance_methods: &[
            ("initWithDomain:type:name:port:", ns_init_port),
            ("initWithDomain:type:name:", ns_init),
            ("domain", ns_domain),
            ("type", ns_type),
            ("name", ns_name),
            ("port", ns_port),
            ("hostName", ns_host_name),
            ("addresses", ns_addresses),
            ("delegate", ns_delegate),
            ("setDelegate:", ns_set_delegate),
            ("TXTRecordData", ns_txt),
            ("setTXTRecordData:", ns_set_txt),
            ("scheduleInRunLoop:forMode:", ns_run_loop),
            ("removeFromRunLoop:forMode:", ns_run_loop),
            ("publish", ns_publish),
            ("publishWithOptions:", ns_publish_options),
            ("resolveWithTimeout:", ns_resolve),
            ("getInputStream:outputStream:", ns_get_streams),
            ("stop", ns_stop),
            ("dealloc", ns_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSNetServiceBrowser",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", br_init),
            ("delegate", br_delegate),
            ("setDelegate:", br_set_delegate),
            ("scheduleInRunLoop:forMode:", ns_run_loop),
            ("removeFromRunLoop:forMode:", ns_run_loop),
            ("searchForServicesOfType:inDomain:", br_search),
            ("searchForBrowsableDomains", br_search_domains),
            ("searchForRegistrationDomains", br_search_domains),
            ("stop", br_stop),
            ("dealloc", br_dealloc),
        ],
    },
    ClassTemplate {
        name: "__CFNetService",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("_appemulonNetServiceFailed:", cf_service_failed), ("dealloc", cf_service_dealloc)],
    },
    ClassTemplate { name: "__CFNetServiceBrowser", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", cf_browser_dealloc)] },
];

const STREAM_ERROR_DOMAIN_NET_SERVICES: u32 = 10;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CfClient {
    callback: GuestPtr,
    info: GuestPtr,
    release: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CfNetService {
    name: Id,
    kind: Id,
    domain: Id,
    client: CfClient,
    #[serde(default)]
    txt: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CfBrowser {
    client: CfClient,
    searching: bool,
}

fn client_from(m: &mut Machine, callback: GuestPtr, ctx: GuestPtr) -> CfClient {
    if callback == 0 || ctx == 0 {
        return CfClient::default();
    }
    let (mut info, retain, release) = (m.mem().read_u32(ctx + 4), m.mem().read_u32(ctx + 8), m.mem().read_u32(ctx + 12));
    if retain != 0 && info != 0 {
        info = m.call_guest(retain, &[info]).0;
    }
    CfClient { callback, info, release }
}

fn drop_client(m: &mut Machine, c: CfClient) {
    if c.release != 0 && c.info != 0 {
        m.call_guest(c.release, &[c.info]);
    }
}

fn write_stream_error(m: &mut Machine, out: GuestPtr, code: i32) {
    if out != 0 {
        m.mem_mut().write_u32(out, STREAM_ERROR_DOMAIN_NET_SERVICES);
        m.mem_mut().write_u32(out + 4, code as u32);
    }
}

fn cf_service(m: &mut Machine, s: Id) -> &mut CfNetService {
    if m.objc.host::<CfNetService>(s).is_none() {
        m.crash(&format!("CFNetService function called on an invalid service {s:#x}"));
    }
    m.objc.host_mut::<CfNetService>(s).expect("net service")
}

fn cf_browser(m: &mut Machine, b: Id) -> &mut CfBrowser {
    if m.objc.host::<CfBrowser>(b).is_none() {
        m.crash(&format!("CFNetServiceBrowser function called on an invalid browser {b:#x}"));
    }
    m.objc.host_mut::<CfBrowser>(b).expect("net service browser")
}

fn cf_service_create(m: &mut Machine) {
    let (_alloc, domain, kind, name, _port): (GuestPtr, Id, Id, Id, i32) = m.args();
    let (domain, kind, name) = (copy_or_nil(m, domain), copy_or_nil(m, kind), copy_or_nil(m, name));
    let cls = objc::class_named(m, "__CFNetService");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CfNetService { name, kind, domain, client: CfClient::default(), txt: NIL });
    m.ret_u32(o);
}

fn cf_service_create_copy(m: &mut Machine) {
    let (_alloc, s): (GuestPtr, Id) = m.args();
    let (name, kind, domain, txt) = {
        let src = cf_service(m, s);
        (src.name, src.kind, src.domain, src.txt)
    };
    let (name, kind, domain, txt) = (copy_or_nil(m, name), copy_or_nil(m, kind), copy_or_nil(m, domain), copy_or_nil(m, txt));
    let cls = objc::class_named(m, "__CFNetService");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CfNetService { name, kind, domain, client: CfClient::default(), txt });
    m.ret_u32(o);
}

fn cf_service_set_client(m: &mut Machine) {
    let (s, callback, ctx): (Id, GuestPtr, GuestPtr) = m.args();
    let c = client_from(m, callback, ctx);
    let old = std::mem::replace(&mut cf_service(m, s).client, c);
    drop_client(m, old);
    m.ret_u32(1);
}

fn cf_service_fail_later(m: &mut Machine, s: Id, code: i32, error: GuestPtr) -> bool {
    write_stream_error(m, error, code);
    if cf_service(m, s).client.callback == 0 {
        return false;
    }
    let n = crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::Int(code as i64));
    send_later(m, s, "_appemulonNetServiceFailed:", &[n], &[n]);
    true
}

fn cf_service_register(m: &mut Machine) {
    let (s, _options, error): (Id, u32, GuestPtr) = m.args();
    let r = cf_service_fail_later(m, s, NS_NET_SERVICES_UNKNOWN, error);
    m.ret_u32(r as u32);
}

fn cf_service_resolve(m: &mut Machine) {
    let (s, _timeout, error): (Id, f64, GuestPtr) = m.args();
    let r = cf_service_fail_later(m, s, NS_NET_SERVICES_NOT_FOUND, error);
    m.ret_u32(r as u32);
}

fn cf_service_failed(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    let code = msg(m, n, "intValue", &[]) as i32;
    let (callback, info) = match m.objc.host::<CfNetService>(this) {
        Some(d) => (d.client.callback, d.client.info),
        None => return,
    };
    if callback == 0 {
        return;
    }
    let err = m.heap.alloc(8);
    write_stream_error(m, err, code);
    m.call_guest(callback, &[this, err, info]);
    m.heap.free(err);
}

fn cf_service_cancel(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    cf_service(m, s);
}

fn cf_service_get_domain(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = cf_service(m, s).domain;
    m.ret_u32(r);
}

fn cf_service_get_port(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    cf_service(m, s);
    m.ret_i32(-1);
}

fn cf_service_get_txt(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = cf_service(m, s).txt;
    m.ret_u32(r);
}

fn cf_service_set_txt(m: &mut Machine) {
    let (s, data): (Id, Id) = m.args();
    let copy = if data == NIL { NIL } else { msg(m, data, "copy", &[]) };
    let old = std::mem::replace(&mut cf_service(m, s).txt, copy);
    objc::release(m, old);
    m.ret_bool(true);
}

fn txt_entries(m: &Machine, len: u32, bytes: GuestPtr) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < len {
        let n = m.mem().read_u8(bytes + i) as u32;
        if i + 1 + n > len {
            break;
        }
        out.push((bytes + i + 1, n));
        i += 1 + n;
    }
    out
}

fn txt_record_get_count(m: &mut Machine) {
    let (len, bytes): (u32, GuestPtr) = m.args();
    let n = if bytes == 0 { 0 } else { txt_entries(m, len & 0xffff, bytes).len() };
    m.ret_u32(n as u32);
}

fn txt_record_get_item_at_index(m: &mut Machine) {
    let (len, bytes, index, key_len, key, value_len, value): (u32, GuestPtr, u32, u32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let entries = if bytes == 0 { Vec::new() } else { txt_entries(m, len & 0xffff, bytes) };
    let Some(&(start, n)) = entries.get(index as usize) else {
        m.ret_i32(-65555);
        return;
    };
    let item = m.mem().bytes(start, n).to_vec();
    let eq = item.iter().position(|b| *b == b'=');
    let k = &item[..eq.unwrap_or(item.len())];
    if k.len() as u32 + 1 > key_len {
        m.ret_i32(-65555);
        return;
    }
    m.mem_mut().write_bytes(key, k);
    m.mem_mut().write_u8(key + k.len() as u32, 0);
    let (vptr, vlen) = match eq {
        Some(p) => (start + p as u32 + 1, n - p as u32 - 1),
        None => (0, 0),
    };
    if value_len != 0 {
        m.mem_mut().write_u8(value_len, vlen as u8);
    }
    if value != 0 {
        m.mem_mut().write_u32(value, vptr);
    }
    m.ret_i32(0);
}

fn cf_service_get_name(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = cf_service(m, s).name;
    m.ret_u32(r);
}

fn cf_service_get_type(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = cf_service(m, s).kind;
    m.ret_u32(r);
}

fn cf_service_get_target_host(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    cf_service(m, s);
    m.ret_u32(NIL);
}

fn cf_service_get_addressing(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    cf_service(m, s);
    m.ret_u32(NIL);
}

fn cf_service_schedule(m: &mut Machine) {
    let (s, _rl, _mode): (Id, Id, Id) = m.args();
    cf_service(m, s);
}

fn cf_service_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<CfNetService>(this) {
        let objs = [d.name, d.kind, d.domain, d.txt];
        let c = std::mem::take(&mut d.client);
        drop_client(m, c);
        crate::foundation::util::release_all(m, &objs);
    }
    free_object(m, this);
}

fn cf_browser_create(m: &mut Machine) {
    let (_alloc, callback, ctx): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let client = client_from(m, callback, ctx);
    let cls = objc::class_named(m, "__CFNetServiceBrowser");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CfBrowser { client, searching: false });
    m.ret_u32(o);
}

fn cf_browser_search(m: &mut Machine) {
    let (b, _domain, _kind, error): (Id, Id, Id, GuestPtr) = m.args();
    if std::mem::replace(&mut cf_browser(m, b).searching, true) {
        write_stream_error(m, error, NS_NET_SERVICES_ACTIVITY_IN_PROGRESS);
        m.ret_u32(0);
        return;
    }
    m.ret_u32(1);
}

fn cf_browser_stop(m: &mut Machine) {
    let (b, _error): (Id, GuestPtr) = m.args();
    cf_browser(m, b).searching = false;
}

fn cf_browser_invalidate(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let c = std::mem::take(&mut cf_browser(m, b).client);
    cf_browser(m, b).searching = false;
    drop_client(m, c);
}

fn cf_browser_schedule(m: &mut Machine) {
    let (b, _rl, _mode): (Id, Id, Id) = m.args();
    cf_browser(m, b);
}

fn cf_browser_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<CfBrowser>(this) {
        let c = std::mem::take(&mut d.client);
        drop_client(m, c);
    }
    free_object(m, this);
}

const DNS_SD_BAD_PARAM: i32 = -65540;
const DNS_SD_SERVICE_NOT_RUNNING: i32 = -65563;

fn dns_sd_connect(m: &mut Machine, sd_ref: GuestPtr, required: &[u32]) {
    if sd_ref == 0 || required.contains(&0) {
        m.ret_i32(DNS_SD_BAD_PARAM);
        return;
    }
    m.mem_mut().write_u32(sd_ref, 0);
    m.ret_i32(DNS_SD_SERVICE_NOT_RUNNING);
}

fn dns_sd_create_connection(m: &mut Machine) {
    let (sd_ref,): (GuestPtr,) = m.args();
    dns_sd_connect(m, sd_ref, &[]);
}

fn dns_sd_browse(m: &mut Machine) {
    let (sd_ref, _flags, _iface, regtype, _domain, callback, _ctx): (GuestPtr, u32, u32, GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    dns_sd_connect(m, sd_ref, &[regtype, callback]);
}

fn dns_sd_resolve(m: &mut Machine) {
    let (sd_ref, _flags, _iface, name, regtype, domain, callback, _ctx): (GuestPtr, u32, u32, GuestPtr, GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    dns_sd_connect(m, sd_ref, &[name, regtype, domain, callback]);
}

fn dns_sd_query_record(m: &mut Machine) {
    let (sd_ref, _flags, _iface, fullname, _rrtype, _rrclass, callback, _ctx): (GuestPtr, u32, u32, GuestPtr, u32, u32, GuestPtr, u32) = m.args();
    dns_sd_connect(m, sd_ref, &[fullname, callback]);
}

fn dns_sd_register(m: &mut Machine) {
    let (sd_ref, _flags, _iface, _name, regtype): (GuestPtr, u32, u32, GuestPtr, GuestPtr) = m.args();
    dns_sd_connect(m, sd_ref, &[regtype]);
}

fn dns_sd_get_addr_info(m: &mut Machine) {
    let (sd_ref, _flags, _iface, _protocol, hostname, callback, _ctx): (GuestPtr, u32, u32, u32, GuestPtr, GuestPtr, u32) = m.args();
    dns_sd_connect(m, sd_ref, &[hostname, callback]);
}

fn dns_sd_nat_port_mapping_create(m: &mut Machine) {
    let (sd_ref, _flags, _iface, _protocol, _internal, _external, _ttl, callback, _ctx): (GuestPtr, u32, u32, u32, u32, u32, u32, GuestPtr, u32) = m.args();
    dns_sd_connect(m, sd_ref, &[callback]);
}

fn dns_sd_ref_sock_fd(m: &mut Machine) {
    let (_sd,): (GuestPtr,) = m.args();
    m.ret_i32(-1);
}

fn dns_sd_process_result(m: &mut Machine) {
    let (_sd,): (GuestPtr,) = m.args();
    m.ret_i32(DNS_SD_BAD_PARAM);
}

fn dns_sd_ref_deallocate(m: &mut Machine) {
    let (_sd,): (GuestPtr,) = m.args();
}

pub const FUNCTIONS: &[(&str, crate::HostFn)] = &[
    ("_DNSServiceCreateConnection", dns_sd_create_connection),
    ("_DNSServiceBrowse", dns_sd_browse),
    ("_DNSServiceResolve", dns_sd_resolve),
    ("_DNSServiceQueryRecord", dns_sd_query_record),
    ("_DNSServiceRegister", dns_sd_register),
    ("_DNSServiceGetAddrInfo", dns_sd_get_addr_info),
    ("_DNSServiceNATPortMappingCreate", dns_sd_nat_port_mapping_create),
    ("_DNSServiceRefSockFD", dns_sd_ref_sock_fd),
    ("_DNSServiceProcessResult", dns_sd_process_result),
    ("_DNSServiceRefDeallocate", dns_sd_ref_deallocate),
    ("_CFNetServiceCreate", cf_service_create),
    ("_CFNetServiceCreateCopy", cf_service_create_copy),
    ("_CFNetServiceSetClient", cf_service_set_client),
    ("_CFNetServiceRegisterWithOptions", cf_service_register),
    ("_CFNetServiceResolveWithTimeout", cf_service_resolve),
    ("_CFNetServiceCancel", cf_service_cancel),
    ("_CFNetServiceGetName", cf_service_get_name),
    ("_CFNetServiceGetType", cf_service_get_type),
    ("_CFNetServiceGetDomain", cf_service_get_domain),
    ("_CFNetServiceGetPortNumber", cf_service_get_port),
    ("_CFNetServiceGetTXTData", cf_service_get_txt),
    ("_CFNetServiceSetTXTData", cf_service_set_txt),
    ("_TXTRecordGetCount", txt_record_get_count),
    ("_TXTRecordGetItemAtIndex", txt_record_get_item_at_index),
    ("_CFNetServiceGetTargetHost", cf_service_get_target_host),
    ("_CFNetServiceGetAddressing", cf_service_get_addressing),
    ("_CFNetServiceScheduleWithRunLoop", cf_service_schedule),
    ("_CFNetServiceUnscheduleFromRunLoop", cf_service_schedule),
    ("_CFNetServiceBrowserCreate", cf_browser_create),
    ("_CFNetServiceBrowserSearchForServices", cf_browser_search),
    ("_CFNetServiceBrowserStopSearch", cf_browser_stop),
    ("_CFNetServiceBrowserInvalidate", cf_browser_invalidate),
    ("_CFNetServiceBrowserScheduleWithRunLoop", cf_browser_schedule),
    ("_CFNetServiceBrowserUnscheduleFromRunLoop", cf_browser_schedule),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn dns_service_calls_report_the_daemon_as_unreachable() {
        let mut b = Bench::new();
        let slot = b.alloc(4);
        b.write(slot, &0xdead_beefu32.to_le_bytes());
        let name = b.cstr("_xmpp-client._tcp.example.com");
        let r = b.call_u32("_DNSServiceQueryRecord", &[slot, 0, 0, name, 33, 1, 0x1000, 0]) as i32;
        assert_eq!(r, super::DNS_SD_SERVICE_NOT_RUNNING);
        assert_eq!(b.read_u32(slot), 0);
        let r = b.call_u32("_DNSServiceQueryRecord", &[slot, 0, 0, name, 33, 1, 0, 0]) as i32;
        assert_eq!(r, super::DNS_SD_BAD_PARAM);
        assert_eq!(b.call_u32("_DNSServiceRefSockFD", &[0]) as i32, -1);
        assert_eq!(b.call_u32("_DNSServiceProcessResult", &[0]) as i32, super::DNS_SD_BAD_PARAM);
    }

    #[test]
    fn txt_dictionaries_encode_as_length_prefixed_pairs() {
        let entries = vec![("txtvers".to_string(), Some(b"1".to_vec())), ("flag".to_string(), None)];
        assert_eq!(super::txt_record(&entries).unwrap(), b"\x09txtvers=1\x04flag".to_vec());
        assert!(super::txt_record(&[("a=b".to_string(), None)]).is_none());
        assert!(super::txt_record(&[("k".to_string(), Some(vec![0; 300]))]).is_none());
    }

    #[test]
    fn txt_record_items_are_split_into_keys_and_values() {
        let mut b = Bench::new();
        let rec = b.bytes(b"\x07txtvers\x0bpath=/games");
        assert_eq!(b.call_u32("_TXTRecordGetCount", &[20, rec]), 2);
        let key = b.alloc(32);
        let vlen = b.alloc(4);
        let vptr = b.alloc(4);
        assert_eq!(b.call_u32("_TXTRecordGetItemAtIndex", &[20, rec, 1, 32, key, vlen, vptr]), 0);
        assert_eq!(b.read_cstr(key), "path");
        let v = b.read_u32(vptr);
        let n = b.read(vlen, 1)[0] as u32;
        assert_eq!(b.read(v, n), b"/games".to_vec());
        assert_eq!(b.call_u32("_TXTRecordGetItemAtIndex", &[20, rec, 0, 32, key, vlen, vptr]), 0);
        assert_eq!(b.read_cstr(key), "txtvers");
        assert_eq!(b.read_u32(vptr), 0);
        assert_eq!(b.call_u32("_TXTRecordGetItemAtIndex", &[20, rec, 2, 32, key, vlen, vptr]) as i32, -65555);
    }
}
