use crate::foundation::string::get_or_constant;
use crate::objc::{free_object, ClassTemplate, Id, Sel, NIL};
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

fn constant_cell(m: &mut Machine, value: &str) -> GuestPtr {
    let o = get_or_constant(m, value);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

macro_rules! radio_constant {
    ($f:ident, $val:expr) => {
        fn $f(m: &mut Machine) -> GuestPtr {
            constant_cell(m, $val)
        }
    };
}

radio_constant!(radio_changed, "kCTRadioAccessTechnologyDidChangeNotification");
radio_constant!(radio_gprs, "CTRadioAccessTechnologyGPRS");
radio_constant!(radio_edge, "CTRadioAccessTechnologyEdge");
radio_constant!(radio_wcdma, "CTRadioAccessTechnologyWCDMA");
radio_constant!(radio_hsdpa, "CTRadioAccessTechnologyHSDPA");
radio_constant!(radio_hsupa, "CTRadioAccessTechnologyHSUPA");
radio_constant!(radio_cdma1x, "CTRadioAccessTechnologyCDMA1x");
radio_constant!(radio_cdmaevdorev0, "CTRadioAccessTechnologyCDMAEVDORev0");
radio_constant!(radio_cdmaevdoreva, "CTRadioAccessTechnologyCDMAEVDORevA");
radio_constant!(radio_cdmaevdorevb, "CTRadioAccessTechnologyCDMAEVDORevB");
radio_constant!(radio_ehrpd, "CTRadioAccessTechnologyeHRPD");
radio_constant!(radio_lte, "CTRadioAccessTechnologyLTE");

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[
    ("_CTRadioAccessTechnologyDidChangeNotification", radio_changed),
    ("_CTRadioAccessTechnologyGPRS", radio_gprs),
    ("_CTRadioAccessTechnologyEdge", radio_edge),
    ("_CTRadioAccessTechnologyWCDMA", radio_wcdma),
    ("_CTRadioAccessTechnologyHSDPA", radio_hsdpa),
    ("_CTRadioAccessTechnologyHSUPA", radio_hsupa),
    ("_CTRadioAccessTechnologyCDMA1x", radio_cdma1x),
    ("_CTRadioAccessTechnologyCDMAEVDORev0", radio_cdmaevdorev0),
    ("_CTRadioAccessTechnologyCDMAEVDORevA", radio_cdmaevdoreva),
    ("_CTRadioAccessTechnologyCDMAEVDORevB", radio_cdmaevdorevb),
    ("_CTRadioAccessTechnologyeHRPD", radio_ehrpd),
    ("_CTRadioAccessTechnologyLTE", radio_lte),
];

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
            ("currentRadioAccessTechnology", nil_getter),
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
];
