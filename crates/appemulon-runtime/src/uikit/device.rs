use crate::objc;
use crate::objc::alloc_object;
use crate::objc::autorelease;
use crate::objc::msg;
use crate::objc::ClassTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use crate::objc::msg_class;
use crate::objc::CategoryTemplate;

macro_rules! device_string {
    ($name:ident, $value:expr) => {
        fn $name(m: &mut Machine) {
            let r = crate::foundation::string::get_or_constant(m, $value);
            m.ret_u32(r);
        }
    };
}

fn current_device(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.uikit.device == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.uikit.device = o;
    }
    let r = m.fw.uikit.device;
    m.ret_u32(r);
}

device_string!(device_model, super::device_model());

device_string!(device_name, super::device_model());

device_string!(device_system_name, "iPhone OS");

device_string!(device_system_version, super::SYSTEM_VERSION);

device_string!(device_unique_identifier, "2b6f0cc904d137be2e1730235f5664094b831186");

fn device_idiom(m: &mut Machine) {
    m.ret_i32(if super::device() == super::Device::IPad { 1 } else { 0 });
}

fn device_orientation(m: &mut Machine) {
    let r = m.fw.uikit.device_orientation;
    m.ret_i32(r);
}

fn device_multitasking(m: &mut Machine) {
    m.ret_bool(true);
}

fn device_begin_orientation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.uikit.orientation_notifications += 1;
    if m.fw.uikit.orientation_notifications == 1 {
        let name = crate::foundation::string::get_or_constant(m, "UIDeviceOrientationDidChangeNotification");
        let note = crate::foundation::notification::new_notification(m, name, this, NIL);
        let center = objc::msg_class(m, "NSNotificationCenter", "defaultCenter", &[]);
        crate::foundation::runloop::send_later(m, center, "postNotification:", &[note], &[note]);
    }
}

fn device_end_orientation(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.fw.uikit.orientation_notifications = m.fw.uikit.orientation_notifications.saturating_sub(1);
}

fn device_generating_orientation(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.orientation_notifications > 0;
    m.ret_bool(r);
}

fn device_battery_level(m: &mut Machine) {
    m.ret_f32(1.0);
}

fn device_battery_state(m: &mut Machine) {
    m.ret_i32(3);
}

fn device_bool_no(m: &mut Machine) {
    m.ret_bool(false);
}

fn device_noop1(m: &mut Machine) {
    let (_this, _sel, _a): (Id, Sel, u32) = m.args();
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIDevice",
        superclass: Some("NSObject"),
        class_methods: &[("currentDevice", current_device)],
        instance_methods: &[
            ("model", device_model),
            ("localizedModel", device_model),
            ("name", device_name),
            ("systemName", device_system_name),
            ("systemVersion", device_system_version),
            ("uniqueIdentifier", device_unique_identifier),
            ("userInterfaceIdiom", device_idiom),
            ("orientation", device_orientation),
            ("isMultitaskingSupported", device_multitasking),
            ("beginGeneratingDeviceOrientationNotifications", device_begin_orientation),
            ("endGeneratingDeviceOrientationNotifications", device_end_orientation),
            ("isGeneratingDeviceOrientationNotifications", device_generating_orientation),
            ("batteryLevel", device_battery_level),
            ("batteryState", device_battery_state),
            ("setBatteryMonitoringEnabled:", device_noop1),
            ("isProximityMonitoringEnabled", device_bool_no),
            ("proximityState", device_bool_no),
            ("setProximityMonitoringEnabled:", device_noop1),
        ],
    },
];

fn fnv(seed: u64, data: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ seed;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn device_identifier_for_vendor(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let bundle = msg_class(m, "NSBundle", "mainBundle", &[]);
    let id = msg(m, bundle, "bundleIdentifier", &[]);
    let name = if id == NIL { String::new() } else { super::super::foundation::string::to_rust(m, id) };
    let vendor: String = name.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(name);
    let r = stable_uuid(m, vendor.as_bytes());
    m.ret_u32(r);
}

pub(crate) fn stable_uuid(m: &mut Machine, key: &[u8]) -> Id {
    let a = fnv(0x4170_706c_6f6e, key);
    let b = fnv(0x7665_6e64_6f72, key);
    let text = format!(
        "{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}",
        (a >> 32) as u32,
        (a >> 16) as u16,
        (a as u16) & 0x0fff,
        ((b >> 48) as u16 & 0x3fff) | 0x8000,
        b & 0xffff_ffff_ffff
    );
    let s = super::super::foundation::string::new_autoreleased(m, &text);
    let cls = objc::class_named(m, "NSUUID");
    let u = alloc_object(m, cls);
    let u = msg(m, u, "initWithUUIDString:", &[s]);
    autorelease(m, u)
}

fn device_battery_monitoring(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIDevice",
        class_methods: &[],
        instance_methods: &[("identifierForVendor", device_identifier_for_vendor), ("isBatteryMonitoringEnabled", device_battery_monitoring)],
    },
];
