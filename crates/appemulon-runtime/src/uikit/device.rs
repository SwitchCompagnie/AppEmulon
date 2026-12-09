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

fn device_system_version(m: &mut Machine) {
    let r = crate::foundation::string::get_or_constant(m, os_release(m).version);
    m.ret_u32(r);
}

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

pub struct OsRelease {
    pub version: &'static str,
    pub build: &'static str,
    pub darwin: &'static str,
    pub cf_number: f64,
    pub foundation_number: f64,
}

const OS_RELEASES: &[OsRelease] = &[
    OsRelease { version: "5.1.1", build: "9B206", darwin: "11.0.0", cf_number: 690.10, foundation_number: 890.10 },
    OsRelease { version: "6.0", build: "10A403", darwin: "13.0.0", cf_number: 793.00, foundation_number: 992.00 },
    OsRelease { version: "6.1", build: "10B141", darwin: "13.0.0", cf_number: 793.00, foundation_number: 993.00 },
    OsRelease { version: "7.0", build: "11A465", darwin: "14.0.0", cf_number: 847.20, foundation_number: 1047.20 },
    OsRelease { version: "7.1", build: "11D167", darwin: "14.0.0", cf_number: 847.24, foundation_number: 1047.25 },
    OsRelease { version: "8.0", build: "12A365", darwin: "14.0.0", cf_number: 1140.10, foundation_number: 1140.11 },
    OsRelease { version: "9.0", build: "13A344", darwin: "15.0.0", cf_number: 1240.10, foundation_number: 1240.10 },
];

pub fn version_parts(v: &str) -> Option<[u32; 3]> {
    let mut out = [0; 3];
    for (i, p) in v.trim().split('.').take(3).enumerate() {
        out[i] = p.parse().ok()?;
    }
    Some(out)
}

fn release_for(minimum: Option<&str>) -> &'static OsRelease {
    let want = minimum.and_then(version_parts).unwrap_or_default();
    OS_RELEASES
        .iter()
        .find(|r| version_parts(r.version).is_some_and(|v| v >= want))
        .unwrap_or(&OS_RELEASES[OS_RELEASES.len() - 1])
}

pub fn os_release(m: &Machine) -> &'static OsRelease {
    release_for(m.bundle.string("MinimumOSVersion"))
}

pub fn os_at_least(m: &Machine, major: u32) -> bool {
    version_parts(os_release(m).version).is_some_and(|p| p[0] >= major)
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

#[cfg(test)]
mod tests {
    use super::release_for;

    #[test]
    fn the_device_runs_the_oldest_release_the_app_supports() {
        assert_eq!(release_for(None).version, "5.1.1");
        assert_eq!(release_for(Some("3.1.3")).version, "5.1.1");
        assert_eq!(release_for(Some("5.1.1")).version, "5.1.1");
        assert_eq!(release_for(Some("6.0")).version, "6.0");
        assert_eq!(release_for(Some("6.0.1")).version, "6.1");
        assert_eq!(release_for(Some("7.0")).version, "7.0");
        assert_eq!(release_for(Some("8.0")).foundation_number, 1140.11);
        assert_eq!(release_for(Some("13.0")).version, "9.0");
        assert_eq!(release_for(Some("garbage")).version, "5.1.1");
    }
}
