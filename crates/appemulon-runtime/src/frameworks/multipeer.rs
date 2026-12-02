use crate::foundation::array::new_array_autoreleased;
use crate::foundation::error::new_error;
use crate::foundation::string::new_autoreleased;
use crate::objc::{self, msg, msg_class, ClassTemplate, Id, Sel, NIL};
use crate::uikit::{ext, ext_get, ext_take};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const MC_ERROR_NOT_CONNECTED: i32 = 1;
const ENCRYPTION_OPTIONAL: i32 = 0;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct McData {
    delegate: Id,
    peer: Id,
    name: Id,
    info: Id,
    service: Id,
    identity: Id,
    encryption: i32,
    session: Id,
    browser: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct BrowserVcData {
    delegate: Id,
    session: Id,
    browser: Id,
    minimum: u32,
    maximum: u32,
    done: Id,
}

fn data(m: &mut Machine, this: Id) -> &mut McData {
    if m.objc.host::<McData>(this).is_none() {
        m.objc.set_host(this, McData::default());
    }
    m.objc.host_mut::<McData>(this).expect("multipeer object")
}

fn copied(m: &mut Machine, v: Id) -> Id {
    if v == NIL {
        NIL
    } else {
        msg(m, v, "copy", &[])
    }
}

fn super_call(m: &mut Machine, class: &str, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, class);
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn release_data(m: &mut Machine, this: Id) {
    let d = std::mem::take(data(m, this));
    for o in [d.peer, d.name, d.info, d.service, d.identity, d.browser] {
        objc::release(m, o);
    }
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    release_data(m, this);
    super_call(m, "NSObject", this, "dealloc", &[]);
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    data(m, this).delegate = d;
}

fn my_peer(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).peer;
    m.ret_u32(r);
}

fn service_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).service;
    m.ret_u32(r);
}

fn discovery_info(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).info;
    m.ret_u32(r);
}

fn nothing(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn peer_init(m: &mut Machine) {
    let (this, _sel, name): (Id, Sel, Id) = m.args();
    let len = if name == NIL { 0 } else { msg(m, name, "lengthOfBytesUsingEncoding:", &[4]) };
    if len == 0 || len > 63 {
        m.crash("-[MCPeerID initWithDisplayName:]: the display name must be a non-empty string of at most 63 UTF-8 bytes");
    }
    let r = super_call(m, "NSObject", this, "init", &[]);
    let n = copied(m, name);
    data(m, r).name = n;
    m.ret_u32(r);
}

fn peer_display_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).name;
    m.ret_u32(r);
}

fn peer_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn peer_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = data(m, this).name;
    let name = if n == NIL { String::new() } else { crate::foundation::string::to_rust(m, n) };
    let r = new_autoreleased(m, &format!("<MCPeerID: {this:#x} DisplayName = {name}>"));
    m.ret_u32(r);
}

fn session_init_full(m: &mut Machine) {
    let (this, _sel, peer, identity, encryption): (Id, Sel, Id, Id, i32) = m.args();
    session_setup(m, this, peer, identity, encryption);
}

fn session_init(m: &mut Machine) {
    let (this, _sel, peer): (Id, Sel, Id) = m.args();
    session_setup(m, this, peer, NIL, ENCRYPTION_OPTIONAL);
}

fn session_setup(m: &mut Machine, this: Id, peer: Id, identity: Id, encryption: i32) {
    if peer == NIL {
        m.crash("-[MCSession initWithPeer:]: peerID must not be nil");
    }
    let r = super_call(m, "NSObject", this, "init", &[]);
    let peer = objc::retain(m, peer);
    let identity = if identity == NIL { NIL } else { objc::retain(m, identity) };
    let d = data(m, r);
    d.peer = peer;
    d.identity = identity;
    d.encryption = encryption;
    m.ret_u32(r);
}

fn session_identity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).identity;
    m.ret_u32(r);
}

fn session_encryption(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).encryption;
    m.ret_i32(r);
}

fn empty_array(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn not_connected(m: &mut Machine, out: GuestPtr) {
    if out != 0 {
        let e = new_error(m, "MCErrorDomain", MC_ERROR_NOT_CONNECTED, "Peers are not connected");
        m.mem_mut().write_u32(out, e);
    }
    m.ret_bool(false);
}

fn session_send_data(m: &mut Machine) {
    let (_this, _sel, _data, _peers, _mode, out): (Id, Sel, Id, Id, i32, GuestPtr) = m.args();
    not_connected(m, out);
}

fn session_start_stream(m: &mut Machine) {
    let (_this, _sel, _name, _peer, out): (Id, Sel, Id, Id, GuestPtr) = m.args();
    if out != 0 {
        let e = new_error(m, "MCErrorDomain", MC_ERROR_NOT_CONNECTED, "Peers are not connected");
        m.mem_mut().write_u32(out, e);
    }
    m.ret_u32(NIL);
}

fn session_send_resource(m: &mut Machine) {
    let (_this, _sel, _url, _name, _peer, handler): (Id, Sel, Id, Id, Id, GuestPtr) = m.args();
    if handler != 0 {
        let b = crate::libc::blocks::copy_block(m, handler);
        let e = new_error(m, "MCErrorDomain", MC_ERROR_NOT_CONNECTED, "Peers are not connected");
        let e = objc::retain(m, e);
        crate::foundation::runloop::call_block_later(m, b, &[e]);
    }
    m.ret_u32(NIL);
}

fn advertiser_init(m: &mut Machine) {
    let (this, _sel, peer, info, service): (Id, Sel, Id, Id, Id) = m.args();
    if peer == NIL || service == NIL {
        m.crash("-[MCNearbyServiceAdvertiser initWithPeer:discoveryInfo:serviceType:]: peerID and serviceType must not be nil");
    }
    let r = super_call(m, "NSObject", this, "init", &[]);
    let peer = objc::retain(m, peer);
    let info = copied(m, info);
    let service = copied(m, service);
    let d = data(m, r);
    d.peer = peer;
    d.info = info;
    d.service = service;
    m.ret_u32(r);
}

fn browser_init(m: &mut Machine) {
    let (this, _sel, peer, service): (Id, Sel, Id, Id) = m.args();
    if peer == NIL || service == NIL {
        m.crash("-[MCNearbyServiceBrowser initWithPeer:serviceType:]: peerID and serviceType must not be nil");
    }
    let r = super_call(m, "NSObject", this, "init", &[]);
    let peer = objc::retain(m, peer);
    let service = copied(m, service);
    let d = data(m, r);
    d.peer = peer;
    d.service = service;
    m.ret_u32(r);
}

fn browser_invite(m: &mut Machine) {
    let (_this, _sel, _peer, _session, _context, _timeout): (Id, Sel, Id, Id, Id, f64) = m.args();
    m.crash("-[MCNearbyServiceBrowser invitePeer:toSession:withContext:timeout:]: no nearby peer was ever found on this device");
}

fn nav_super(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    super_call(m, "UINavigationController", this, sel, args)
}

fn searching_root(m: &mut Machine, owner: Id) -> (Id, Id) {
    let vc = msg_class(m, "UIViewController", "alloc", &[]);
    let vc = msg(m, vc, "init", &[]);
    let b = crate::uikit::screen_bounds();
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &[0, 0, b.w.to_bits(), b.h.to_bits()]);
    let bg = msg_class(m, "UIColor", "groupTableViewBackgroundColor", &[]);
    msg(m, v, "setBackgroundColor:", &[bg]);
    let l = msg_class(m, "UILabel", "alloc", &[]);
    let l = msg(m, l, "initWithFrame:", &[20f32.to_bits(), 120f32.to_bits(), (b.w - 40.0).to_bits(), 80f32.to_bits()]);
    let text = new_autoreleased(m, "Searching for nearby devices…\nNo nearby devices found");
    msg(m, l, "setText:", &[text]);
    msg(m, l, "setNumberOfLines:", &[0]);
    msg(m, l, "setTextAlignment:", &[1]);
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, l, "setBackgroundColor:", &[clear]);
    msg(m, v, "addSubview:", &[l]);
    objc::release(m, l);
    msg(m, vc, "setView:", &[v]);
    objc::release(m, v);
    let t = new_autoreleased(m, "Choose Players");
    msg(m, vc, "setTitle:", &[t]);
    let item = msg(m, vc, "navigationItem", &[]);
    let cancel = msg_class(m, "UIBarButtonItem", "alloc", &[]);
    let s = objc::sel(m, "_appemulonCancel:");
    let cancel = msg(m, cancel, "initWithBarButtonSystemItem:target:action:", &[1, owner, s]);
    msg(m, item, "setLeftBarButtonItem:", &[cancel]);
    objc::release(m, cancel);
    let done = msg_class(m, "UIBarButtonItem", "alloc", &[]);
    let s = objc::sel(m, "_appemulonDone:");
    let done = msg(m, done, "initWithBarButtonSystemItem:target:action:", &[0, owner, s]);
    msg(m, done, "setEnabled:", &[0]);
    msg(m, item, "setRightBarButtonItem:", &[done]);
    (vc, done)
}

fn browser_vc_setup(m: &mut Machine, this: Id, browser: Id, session: Id) {
    let (root, done) = searching_root(m, this);
    let r = nav_super(m, this, "initWithRootViewController:", &[root]);
    objc::release(m, root);
    if r == NIL {
        objc::release(m, done);
        objc::release(m, browser);
        m.ret_u32(NIL);
        return;
    }
    let session = objc::retain(m, session);
    let d = ext::<BrowserVcData>(m, r);
    d.browser = browser;
    d.session = session;
    d.minimum = 2;
    d.maximum = 8;
    d.done = done;
    m.ret_u32(r);
}

fn browser_vc_init_service(m: &mut Machine) {
    let (this, _sel, service, session): (Id, Sel, Id, Id) = m.args();
    if service == NIL || session == NIL {
        m.crash("-[MCBrowserViewController initWithServiceType:session:]: serviceType and session must not be nil");
    }
    let peer = data(m, session).peer;
    let browser = msg_class(m, "MCNearbyServiceBrowser", "alloc", &[]);
    let browser = msg(m, browser, "initWithPeer:serviceType:", &[peer, service]);
    browser_vc_setup(m, this, browser, session);
}

fn browser_vc_init_browser(m: &mut Machine) {
    let (this, _sel, browser, session): (Id, Sel, Id, Id) = m.args();
    if browser == NIL || session == NIL {
        m.crash("-[MCBrowserViewController initWithBrowser:session:]: browser and session must not be nil");
    }
    let browser = objc::retain(m, browser);
    browser_vc_setup(m, this, browser, session);
}

fn browser_vc_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<BrowserVcData>(m, this).delegate;
    m.ret_u32(r);
}

fn browser_vc_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<BrowserVcData>(m, this).delegate = d;
}

fn browser_vc_browser(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<BrowserVcData>(m, this).browser;
    m.ret_u32(r);
}

fn browser_vc_session(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<BrowserVcData>(m, this).session;
    m.ret_u32(r);
}

fn browser_vc_minimum(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<BrowserVcData>(m, this).minimum;
    m.ret_u32(r);
}

fn browser_vc_set_minimum(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    ext::<BrowserVcData>(m, this).minimum = v;
}

fn browser_vc_maximum(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<BrowserVcData>(m, this).maximum;
    m.ret_u32(r);
}

fn browser_vc_set_maximum(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    ext::<BrowserVcData>(m, this).maximum = v;
}

fn browser_vc_finish(m: &mut Machine, this: Id, sel: &str) {
    let d = ext_get::<BrowserVcData>(m, this).map(|d| d.delegate).unwrap_or(NIL);
    if d != NIL && objc::responds_to(m, d, sel) {
        msg(m, d, sel, &[this]);
    }
}

fn browser_vc_cancel(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    browser_vc_finish(m, this, "browserViewControllerWasCancelled:");
}

fn browser_vc_done(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    browser_vc_finish(m, this, "browserViewControllerDidFinish:");
}

fn browser_vc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<BrowserVcData>(m, this) {
        objc::release(m, d.browser);
        objc::release(m, d.session);
        objc::release(m, d.done);
    }
    nav_super(m, this, "dealloc", &[]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "MCPeerID",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithDisplayName:", peer_init),
            ("displayName", peer_display_name),
            ("copyWithZone:", peer_copy),
            ("description", peer_description),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate {
        name: "MCSession",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithPeer:", session_init),
            ("initWithPeer:securityIdentity:encryptionPreference:", session_init_full),
            ("myPeerID", my_peer),
            ("securityIdentity", session_identity),
            ("encryptionPreference", session_encryption),
            ("connectedPeers", empty_array),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("sendData:toPeers:withMode:error:", session_send_data),
            ("startStreamWithName:toPeer:error:", session_start_stream),
            ("sendResourceAtURL:withName:toPeer:withCompletionHandler:", session_send_resource),
            ("disconnect", nothing),
            ("cancelConnectPeer:", nothing_arg),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate {
        name: "MCNearbyServiceAdvertiser",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithPeer:discoveryInfo:serviceType:", advertiser_init),
            ("myPeerID", my_peer),
            ("discoveryInfo", discovery_info),
            ("serviceType", service_type),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("startAdvertisingPeer", nothing),
            ("stopAdvertisingPeer", nothing),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate {
        name: "MCNearbyServiceBrowser",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithPeer:serviceType:", browser_init),
            ("myPeerID", my_peer),
            ("serviceType", service_type),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("startBrowsingForPeers", nothing),
            ("stopBrowsingForPeers", nothing),
            ("invitePeer:toSession:withContext:timeout:", browser_invite),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate {
        name: "MCBrowserViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[
            ("initWithServiceType:session:", browser_vc_init_service),
            ("initWithBrowser:session:", browser_vc_init_browser),
            ("delegate", browser_vc_delegate),
            ("setDelegate:", browser_vc_set_delegate),
            ("browser", browser_vc_browser),
            ("session", browser_vc_session),
            ("minimumNumberOfPeers", browser_vc_minimum),
            ("setMinimumNumberOfPeers:", browser_vc_set_minimum),
            ("maximumNumberOfPeers", browser_vc_maximum),
            ("setMaximumNumberOfPeers:", browser_vc_set_maximum),
            ("_appemulonCancel:", browser_vc_cancel),
            ("_appemulonDone:", browser_vc_done),
            ("dealloc", browser_vc_dealloc),
        ],
    },
];

fn nothing_arg(m: &mut Machine) {
    let (_this, _sel, _arg): (Id, Sel, Id) = m.args();
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn multipeer_finds_no_nearby_peers() {
        let mut b = Bench::new();
        let name = b.string("Player");
        let peer = b.class_msg("MCPeerID", "alloc", &[]);
        let peer = b.msg(peer, "initWithDisplayName:", &[name]);
        let dn = b.msg(peer, "displayName", &[]);
        assert_eq!(b.to_string(dn).as_deref(), Some("Player"));
        let session = b.class_msg("MCSession", "alloc", &[]);
        let session = b.msg(session, "initWithPeer:securityIdentity:encryptionPreference:", &[peer, 0, 0]);
        assert_eq!(b.msg(session, "myPeerID", &[]), peer);
        let peers = b.msg(session, "connectedPeers", &[]);
        assert_eq!(b.msg(peers, "count", &[]), 0);
        let payload = b.data(b"x");
        let arr = b.class_msg("NSArray", "arrayWithObject:", &[peer]);
        let err = b.alloc(4);
        assert_eq!(b.msg(session, "sendData:toPeers:withMode:error:", &[payload, arr, 0, err]) & 0xff, 0);
        let e = b.read_u32(err);
        assert_eq!(b.msg(e, "code", &[]), 1);
        let service = b.string("mm-race");
        let adv = b.class_msg("MCNearbyServiceAdvertiser", "alloc", &[]);
        let adv = b.msg(adv, "initWithPeer:discoveryInfo:serviceType:", &[peer, 0, service]);
        b.msg(adv, "startAdvertisingPeer", &[]);
        let st = b.msg(adv, "serviceType", &[]);
        assert_eq!(b.to_string(st).as_deref(), Some("mm-race"));
        b.msg(adv, "stopAdvertisingPeer", &[]);
        let vc = b.class_msg("MCBrowserViewController", "alloc", &[]);
        let vc = b.msg(vc, "initWithServiceType:session:", &[service, session]);
        assert_ne!(vc, 0);
        assert_eq!(b.msg(vc, "session", &[]), session);
        assert_eq!(b.msg(vc, "maximumNumberOfPeers", &[]), 8);
        b.msg(vc, "setMaximumNumberOfPeers:", &[4]);
        assert_eq!(b.msg(vc, "maximumNumberOfPeers", &[]), 4);
        let browser = b.msg(vc, "browser", &[]);
        assert_eq!(b.msg(browser, "myPeerID", &[]), peer);
        b.msg(vc, "_appemulonCancel:", &[0]);
    }
}
