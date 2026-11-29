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

#[derive(Default)]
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

#[derive(Default)]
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

#[derive(Default)]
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

#[derive(Default)]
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

#[derive(Default)]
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
        class_methods: &[],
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
];
