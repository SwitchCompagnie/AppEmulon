use crate::foundation::error::new_error;
use crate::objc::{self, alloc_object, autorelease, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const NOT_SUPPORTED: i32 = 7001;
const NOT_ACTIVATED: i32 = 0;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    session: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SessionData {
    delegate: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TransferData {
    first: Id,
    second: Id,
    complication: bool,
}

fn not_supported_error(m: &mut Machine) -> Id {
    new_error(m, "WCErrorDomain", NOT_SUPPORTED, "WatchConnectivity session on this device is not supported.")
}

fn data(m: &mut Machine, this: Id) -> &mut SessionData {
    if m.objc.host::<SessionData>(this).is_none() {
        m.objc.set_host(this, SessionData::default());
    }
    m.objc.host_mut::<SessionData>(this).expect("watch session")
}

fn is_supported(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(false);
}

fn default_session(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.watch.session == NIL {
        let s = alloc_object(m, cls);
        data(m, s);
        m.fw.watch.session = s;
    }
    let r = m.fw.watch.session;
    m.ret_u32(r);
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

fn activate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data(m, this).delegate;
    if d != NIL && objc::responds_to(m, d, "session:activationDidCompleteWithState:error:") {
        let e = not_supported_error(m);
        crate::foundation::runloop::send_later(m, d, "session:activationDidCompleteWithState:error:", &[this, NOT_ACTIVATED as u32, e], &[e]);
    }
}

fn activation_state(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(NOT_ACTIVATED);
}

fn no(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn empty_dictionary(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let d = crate::foundation::dictionary::new_dict(m, &[]);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn empty_array(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn fail_with_error_out(m: &mut Machine, out: GuestPtr) {
    if out != 0 {
        let e = not_supported_error(m);
        m.mem_mut().write_u32(out, e);
    }
    m.ret_bool(false);
}

fn update_application_context(m: &mut Machine) {
    let (_this, _sel, _ctx, out): (Id, Sel, Id, GuestPtr) = m.args();
    fail_with_error_out(m, out);
}

fn send_message(m: &mut Machine) {
    let (_this, _sel, _message, _reply, error_handler): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let e = not_supported_error(m);
    crate::foundation::runloop::call_block_later(m, error_handler, &[e]);
}

fn new_held(m: &mut Machine, class: &str, first: Id, second: Id, complication: bool) -> Id {
    let cls = objc::class_named(m, class);
    let o = alloc_object(m, cls);
    objc::retain(m, first);
    objc::retain(m, second);
    m.objc.set_host(o, TransferData { first, second, complication });
    o
}

fn held(m: &Machine, this: Id) -> (Id, Id, bool) {
    m.objc.host::<TransferData>(this).map(|d| (d.first, d.second, d.complication)).unwrap_or((NIL, NIL, false))
}

fn finish_later(m: &mut Machine, session: Id, sel: &str, transfer: Id) {
    let d = data(m, session).delegate;
    if d != NIL && objc::responds_to(m, d, sel) {
        let e = not_supported_error(m);
        crate::foundation::runloop::send_later(m, d, sel, &[session, transfer, e], &[transfer, e]);
        objc::release(m, e);
    }
}

fn start_user_info_transfer(m: &mut Machine, this: Id, info: Id, complication: bool) {
    let t = new_held(m, "WCSessionUserInfoTransfer", info, NIL, complication);
    finish_later(m, this, "session:didFinishUserInfoTransfer:error:", t);
    let r = autorelease(m, t);
    m.ret_u32(r);
}

fn transfer_user_info(m: &mut Machine) {
    let (this, _sel, info): (Id, Sel, Id) = m.args();
    start_user_info_transfer(m, this, info, false);
}

fn transfer_complication_user_info(m: &mut Machine) {
    let (this, _sel, info): (Id, Sel, Id) = m.args();
    start_user_info_transfer(m, this, info, true);
}

fn transfer_file(m: &mut Machine) {
    let (this, _sel, url, metadata): (Id, Sel, Id, Id) = m.args();
    let file = new_held(m, "WCSessionFile", url, metadata, false);
    let t = new_held(m, "WCSessionFileTransfer", file, NIL, false);
    objc::release(m, file);
    finish_later(m, this, "session:didFinishFileTransfer:error:", t);
    let r = autorelease(m, t);
    m.ret_u32(r);
}

fn held_first(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = held(m, this).0;
    m.ret_u32(r);
}

fn held_second(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = held(m, this).1;
    m.ret_u32(r);
}

fn is_complication(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = held(m, this).2;
    m.ret_bool(r);
}

fn cancel(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn held_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (first, second, _) = held(m, this);
    objc::release(m, first);
    objc::release(m, second);
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "WCSession",
    superclass: Some("NSObject"),
    class_methods: &[("isSupported", is_supported), ("defaultSession", default_session)],
    instance_methods: &[
        ("delegate", delegate),
        ("setDelegate:", set_delegate),
        ("activateSession", activate),
        ("activationState", activation_state),
        ("isPaired", no),
        ("isWatchAppInstalled", no),
        ("isComplicationEnabled", no),
        ("isReachable", no),
        ("hasContentPending", no),
        ("watchDirectoryURL", nil),
        ("applicationContext", empty_dictionary),
        ("receivedApplicationContext", empty_dictionary),
        ("outstandingUserInfoTransfers", empty_array),
        ("outstandingFileTransfers", empty_array),
        ("updateApplicationContext:error:", update_application_context),
        ("sendMessage:replyHandler:errorHandler:", send_message),
        ("sendMessageData:replyHandler:errorHandler:", send_message),
        ("transferUserInfo:", transfer_user_info),
        ("transferCurrentComplicationUserInfo:", transfer_complication_user_info),
        ("transferFile:metadata:", transfer_file),
    ],
}, ClassTemplate {
    name: "WCSessionUserInfoTransfer",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("userInfo", held_first),
        ("isCurrentComplicationInfo", is_complication),
        ("isTransferring", no),
        ("cancel", cancel),
        ("dealloc", held_dealloc),
    ],
}, ClassTemplate {
    name: "WCSessionFile",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("fileURL", held_first), ("metadata", held_second), ("dealloc", held_dealloc)],
}, ClassTemplate {
    name: "WCSessionFileTransfer",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("file", held_first), ("isTransferring", no), ("cancel", cancel), ("dealloc", held_dealloc)],
}];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn wcsession_transfers_keep_their_payload() {
        let mut b = Bench::new();
        let s = b.class_msg("WCSession", "defaultSession", &[]);
        let info = b.dict(&[("k", "v")]);
        let t = b.msg(s, "transferUserInfo:", &[info]);
        assert_ne!(t, 0);
        assert_eq!(b.msg(t, "userInfo", &[]), info);
        assert_eq!(b.msg(t, "isCurrentComplicationInfo", &[]) & 0xff, 0);
        let c = b.msg(s, "transferCurrentComplicationUserInfo:", &[info]);
        assert_eq!(b.msg(c, "isCurrentComplicationInfo", &[]) & 0xff, 1);
        let url = b.string("file:///tmp/a");
        let meta = b.dict(&[("m", "1")]);
        let ft = b.msg(s, "transferFile:metadata:", &[url, meta]);
        let file = b.msg(ft, "file", &[]);
        assert_eq!(b.msg(file, "fileURL", &[]), url);
        assert_eq!(b.msg(file, "metadata", &[]), meta);
        assert_eq!(b.msg(ft, "isTransferring", &[]) & 0xff, 0);
    }
}
