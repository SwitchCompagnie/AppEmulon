use crate::foundation::string::new_autoreleased;
use crate::objc::{self, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NetworkInfoData {
    notifier: GuestPtr,
}

fn network_info_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, NetworkInfoData { notifier: 0 });
    m.ret_u32(this);
}

fn cellular_provider(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn notifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NetworkInfoData>(this).map(|d| d.notifier).unwrap_or(0);
    m.ret_u32(r);
}

fn set_notifier(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    let b = if b == 0 { 0 } else { crate::libc::blocks::copy_block(m, b) };
    let old = m.objc.host::<NetworkInfoData>(this).map(|d| d.notifier).unwrap_or(0);
    if old != 0 {
        crate::libc::blocks::release_block(m, old);
    }
    m.objc.set_host(this, NetworkInfoData { notifier: b });
}

fn network_info_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(b) = m.objc.host::<NetworkInfoData>(this).map(|d| d.notifier) {
        if b != 0 {
            crate::libc::blocks::release_block(m, b);
        }
    }
    free_object(m, this);
}

fn nil_getter(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn bool_no(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn can_send_tweet(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(false);
}

fn call_vc_impl(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIViewController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn tweet_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = call_vc_impl(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    m.ret_u32(r);
}

fn tweet_set_text(m: &mut Machine) {
    let (_this, _sel, _t): (Id, Sel, Id) = m.args();
    m.ret_bool(true);
}

fn tweet_add(m: &mut Machine) {
    let (_this, _sel, _o): (Id, Sel, Id) = m.args();
    m.ret_bool(true);
}

fn tweet_remove_all(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(true);
}

fn tweet_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.fw.media.tweet_sheets.get(&this).copied().unwrap_or(0);
    m.ret_u32(r);
}

fn tweet_set_handler(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    let b = if b == 0 { 0 } else { crate::libc::blocks::copy_block(m, b) };
    if let Some(old) = m.fw.media.tweet_sheets.insert(this, b) {
        if old != 0 {
            crate::libc::blocks::release_block(m, old);
        }
    }
}

fn tweet_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = crate::uikit::screen_bounds();
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &[0, 0, b.w.to_bits(), b.h.to_bits()]);
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, v, "setBackgroundColor:", &[clear]);
    msg(m, this, "setView:", &[v]);
    objc::release(m, v);
}

fn tweet_did_appear(m: &mut Machine) {
    let (this, _sel, _animated): (Id, Sel, bool) = m.args();
    let a = msg_class(m, "UIAlertView", "alloc", &[]);
    let title = new_autoreleased(m, "No Twitter Accounts");
    let body = new_autoreleased(m, "There are no Twitter accounts configured. You can add or create a Twitter account in Settings.");
    let cancel = new_autoreleased(m, "Cancel");
    let a = msg(m, a, "initWithTitle:message:delegate:cancelButtonTitle:otherButtonTitles:", &[title, body, this, cancel, NIL]);
    msg(m, a, "show", &[]);
    objc::release(m, a);
}

fn tweet_alert_clicked(m: &mut Machine) {
    let (this, _sel, _alert, _index): (Id, Sel, Id, i32) = m.args();
    let handler = m.fw.media.tweet_sheets.get(&this).copied().unwrap_or(0);
    if handler != 0 {
        let invoke = m.mem().read_u32(handler + 12);
        m.call_guest(invoke, &[handler, 0]);
    } else {
        msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    }
}

fn release_handler(m: &mut Machine, this: Id) {
    if let Some(b) = m.fw.media.tweet_sheets.remove(&this) {
        if b != 0 {
            crate::libc::blocks::release_block(m, b);
        }
    }
}

fn tweet_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    release_handler(m, this);
    call_vc_impl(m, this, "dealloc", &[]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ComposeData {
    service: Id,
}

const SERVICES: &[(&str, &str, &str)] = &[
    ("_SLServiceTypeFacebook", "com.apple.social.facebook", "Facebook"),
    ("_SLServiceTypeTwitter", "com.apple.social.twitter", "Twitter"),
    ("_SLServiceTypeSinaWeibo", "com.apple.social.sinaweibo", "Sina Weibo"),
    ("_SLServiceTypeTencentWeibo", "com.apple.social.tencentweibo", "Tencent Weibo"),
];

fn service_name(m: &mut Machine, service: Id) -> Option<&'static str> {
    if service == NIL {
        return None;
    }
    let s = crate::foundation::string::to_rust(m, service);
    SERVICES.iter().find(|(_, id, _)| *id == s).map(|(_, _, name)| *name)
}

fn compose_available(m: &mut Machine) {
    let (_cls, _sel, _service): (Class, Sel, Id) = m.args();
    m.ret_bool(false);
}

fn compose_for_service(m: &mut Machine) {
    let (cls, _sel, service): (Class, Sel, Id) = m.args();
    if service_name(m, service).is_none() {
        m.ret_u32(NIL);
        return;
    }
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    if o != NIL {
        let s = msg(m, service, "copy", &[]);
        crate::uikit::ext::<ComposeData>(m, o).service = s;
    }
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn compose_service_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext_get::<ComposeData>(m, this).map(|d| d.service).unwrap_or(NIL);
    m.ret_u32(r);
}

fn compose_did_appear(m: &mut Machine) {
    let (this, _sel, _animated): (Id, Sel, bool) = m.args();
    let service = crate::uikit::ext_get::<ComposeData>(m, this).map(|d| d.service).unwrap_or(NIL);
    let Some(name) = service_name(m, service) else {
        m.crash("SLComposeViewController presented without a service type");
    };
    let a = msg_class(m, "UIAlertView", "alloc", &[]);
    let title = new_autoreleased(m, &format!("No {name} Account"));
    let body = new_autoreleased(m, &format!("There are no {name} accounts configured. You can add or create a {name} account in Settings."));
    let cancel = new_autoreleased(m, "Cancel");
    let a = msg(m, a, "initWithTitle:message:delegate:cancelButtonTitle:otherButtonTitles:", &[title, body, this, cancel, NIL]);
    msg(m, a, "show", &[]);
    objc::release(m, a);
}

fn compose_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = crate::uikit::ext_take::<ComposeData>(m, this) {
        objc::release(m, d.service);
    }
    release_handler(m, this);
    call_vc_impl(m, this, "dealloc", &[]);
}

fn service_cell(m: &mut Machine, name: &str) -> GuestPtr {
    let Some((_, id, _)) = SERVICES.iter().find(|(sym, _, _)| *sym == name) else {
        m.crash(&format!("unknown Social service symbol {name}"));
    };
    let o = crate::foundation::string::get_or_constant(m, id);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn sl_facebook(m: &mut Machine) -> GuestPtr {
    service_cell(m, "_SLServiceTypeFacebook")
}

fn sl_twitter(m: &mut Machine) -> GuestPtr {
    service_cell(m, "_SLServiceTypeTwitter")
}

fn sl_sina(m: &mut Machine) -> GuestPtr {
    service_cell(m, "_SLServiceTypeSinaWeibo")
}

fn sl_tencent(m: &mut Machine) -> GuestPtr {
    service_cell(m, "_SLServiceTypeTencentWeibo")
}

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[
    ("_SLServiceTypeFacebook", sl_facebook),
    ("_SLServiceTypeTwitter", sl_twitter),
    ("_SLServiceTypeSinaWeibo", sl_sina),
    ("_SLServiceTypeTencentWeibo", sl_tencent),
];

#[derive(serde::Serialize, serde::Deserialize)]
struct CallCenterData {
    handler: GuestPtr,
}

fn call_center_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, CallCenterData { handler: 0 });
    m.ret_u32(this);
}

fn call_center_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CallCenterData>(this).map(|d| d.handler).unwrap_or(0);
    m.ret_u32(r);
}

fn call_center_set_handler(m: &mut Machine) {
    let (this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let h = if handler == 0 { 0 } else { crate::libc::blocks::copy_block(m, handler) };
    let old = m.objc.host::<CallCenterData>(this).map(|d| d.handler).unwrap_or(0);
    m.objc.set_host(this, CallCenterData { handler: h });
    if old != 0 {
        crate::libc::blocks::release_block(m, old);
    }
}

fn call_center_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(h) = m.objc.host::<CallCenterData>(this).map(|d| d.handler) {
        if h != 0 {
            crate::libc::blocks::release_block(m, h);
        }
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "CTCallCenter",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", call_center_init),
            ("callEventHandler", call_center_handler),
            ("setCallEventHandler:", call_center_set_handler),
            ("currentCalls", nil_getter),
            ("dealloc", call_center_dealloc),
        ],
    },
    ClassTemplate {
        name: "CTTelephonyNetworkInfo",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", network_info_init),
            ("subscriberCellularProvider", cellular_provider),
            ("subscriberCellularProviderDidUpdateNotifier", notifier),
            ("setSubscriberCellularProviderDidUpdateNotifier:", set_notifier),
            ("dealloc", network_info_dealloc),
        ],
    },
    ClassTemplate {
        name: "CTCarrier",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("carrierName", nil_getter),
            ("mobileCountryCode", nil_getter),
            ("mobileNetworkCode", nil_getter),
            ("isoCountryCode", nil_getter),
            ("allowsVOIP", bool_no),
        ],
    },
    ClassTemplate {
        name: "TWTweetComposeViewController",
        superclass: Some("UIViewController"),
        class_methods: &[("canSendTweet", can_send_tweet)],
        instance_methods: &[
            ("init", tweet_init),
            ("setInitialText:", tweet_set_text),
            ("addImage:", tweet_add),
            ("addURL:", tweet_add),
            ("removeAllImages", tweet_remove_all),
            ("removeAllURLs", tweet_remove_all),
            ("completionHandler", tweet_handler),
            ("setCompletionHandler:", tweet_set_handler),
            ("loadView", tweet_load_view),
            ("viewDidAppear:", tweet_did_appear),
            ("alertView:clickedButtonAtIndex:", tweet_alert_clicked),
            ("dealloc", tweet_dealloc),
        ],
    },
    ClassTemplate {
        name: "SLComposeViewController",
        superclass: Some("UIViewController"),
        class_methods: &[("isAvailableForServiceType:", compose_available), ("composeViewControllerForServiceType:", compose_for_service)],
        instance_methods: &[
            ("init", tweet_init),
            ("serviceType", compose_service_type),
            ("setInitialText:", tweet_set_text),
            ("addImage:", tweet_add),
            ("addURL:", tweet_add),
            ("removeAllImages", tweet_remove_all),
            ("removeAllURLs", tweet_remove_all),
            ("completionHandler", tweet_handler),
            ("setCompletionHandler:", tweet_set_handler),
            ("loadView", tweet_load_view),
            ("viewDidAppear:", compose_did_appear),
            ("alertView:clickedButtonAtIndex:", tweet_alert_clicked),
            ("dealloc", compose_dealloc),
        ],
    },
];
