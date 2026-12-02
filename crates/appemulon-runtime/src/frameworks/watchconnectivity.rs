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
    ],
}];
