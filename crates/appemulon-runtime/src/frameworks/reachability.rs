use crate::foundation::string::new_string;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::alloc_object;
use crate::objc::ClassTemplate;
use super::cfbase::string_cell;

fn cn_copy_supported_interfaces(m: &mut Machine) {
    let en0 = new_string(m, "en0");
    let a = crate::foundation::array::new_array(m, &[en0]);
    objc::release(m, en0);
    m.ret_u32(a);
}

fn cn_copy_current_network_info(m: &mut Machine) {
    let (_interface,): (Id,) = m.args();
    m.ret_u32(NIL);
}

fn reachability_unschedule(m: &mut Machine) {
    let (r, _rl, _mode): (Id, GuestPtr, Id) = m.args();
    if crate::net::enabled(m) {
        let ok = crate::net::reach::schedule(m, r, false);
        m.ret_bool(ok);
        return;
    }
    m.ret_bool(true);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CNCopySupportedInterfaces", cn_copy_supported_interfaces),
    ("_CNCopyCurrentNetworkInfo", cn_copy_current_network_info),
    ("_SCNetworkReachabilityUnscheduleFromRunLoop", reachability_unschedule),
    ("_SCNetworkReachabilitySetDispatchQueue", reachability_set_queue),
    ("_SCNetworkReachabilityCreateWithAddress", reachability_create_with_address),
    ("_SCNetworkReachabilityCreateWithName", reachability_create_with_name),
    ("_SCNetworkReachabilityGetFlags", reachability_get_flags),
    ("_SCNetworkReachabilitySetCallback", reachability_set_callback),
    ("_SCNetworkReachabilityScheduleWithRunLoop", reachability_schedule),
];

fn s_cn_ssid(m: &mut Machine) -> GuestPtr {
    string_cell(m, "SSID")
}

fn s_cn_bssid(m: &mut Machine) -> GuestPtr {
    string_cell(m, "BSSID")
}

fn s_cn_ssid_data(m: &mut Machine) -> GuestPtr {
    string_cell(m, "SSIDDATA")
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCNNetworkInfoKeySSID", s_cn_ssid),
    ("_kCNNetworkInfoKeyBSSID", s_cn_bssid),
    ("_kCNNetworkInfoKeySSIDData", s_cn_ssid_data),
];

fn reachability_create_with_address(m: &mut Machine) {
    let (_alloc, addr): (GuestPtr, GuestPtr) = m.args();
    if crate::net::enabled(m) {
        let o = crate::net::reach::create_with_address(m, addr);
        m.ret_u32(o);
        return;
    }
    let cls = objc::class_named(m, "__SCNetworkReachability");
    let o = alloc_object(m, cls);
    m.ret_u32(o);
}

fn reachability_create_with_name(m: &mut Machine) {
    let (_alloc, name): (GuestPtr, GuestPtr) = m.args();
    let n = m.mem().cstr(name);
    if crate::net::enabled(m) {
        let o = crate::net::reach::create_with_name(m, &n);
        m.ret_u32(o);
        return;
    }
    let cls = objc::class_named(m, "__SCNetworkReachability");
    let o = alloc_object(m, cls);
    m.ret_u32(o);
}

fn reachability_get_flags(m: &mut Machine) {
    let (r, out): (Id, GuestPtr) = m.args();
    let flags = if crate::net::enabled(m) { crate::net::reach::flags(m, r) } else { 0 };
    m.mem_mut().write_u32(out, flags);
    m.ret_bool(true);
}

fn reachability_set_callback(m: &mut Machine) {
    let (r, cb, ctx): (Id, GuestPtr, GuestPtr) = m.args();
    if crate::net::enabled(m) {
        let ok = crate::net::reach::set_callback(m, r, cb, ctx);
        m.ret_bool(ok);
        return;
    }
    m.ret_bool(true);
}

fn reachability_schedule(m: &mut Machine) {
    let (r, _rl, _mode): (Id, GuestPtr, Id) = m.args();
    if crate::net::enabled(m) {
        let ok = crate::net::reach::schedule(m, r, true);
        m.ret_bool(ok);
        return;
    }
    m.ret_bool(true);
}

fn reachability_set_queue(m: &mut Machine) {
    let (r, q): (Id, GuestPtr) = m.args();
    if crate::net::enabled(m) {
        let ok = crate::net::reach::schedule(m, r, q != 0);
        m.ret_bool(ok);
        return;
    }
    m.ret_bool(true);
}

fn reachability_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, crate::objc::Sel) = m.args();
    crate::net::reach::dealloc(m, this);
    crate::objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "__SCNetworkReachability",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("dealloc", reachability_dealloc)],
    },
];
