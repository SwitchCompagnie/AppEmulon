use crate::foundation::string::get_or_constant;
use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfbase::string_cell;

fn bundle_version_key(m: &mut Machine) -> GuestPtr {
    string_cell(m, "CFBundleVersion")
}

fn bundle_identifier_key(m: &mut Machine) -> GuestPtr {
    string_cell(m, "CFBundleIdentifier")
}

fn bundle_name_key(m: &mut Machine) -> GuestPtr {
    string_cell(m, "CFBundleName")
}

fn bundle_executable_key(m: &mut Machine) -> GuestPtr {
    string_cell(m, "CFBundleExecutable")
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFBundleVersionKey", bundle_version_key),
    ("_kCFBundleIdentifierKey", bundle_identifier_key),
    ("_kCFBundleNameKey", bundle_name_key),
    ("_kCFBundleExecutableKey", bundle_executable_key),
];

fn bundle_copy_resource_url(m: &mut Machine) {
    let (b, name, ext, dir): (Id, Id, Id, Id) = m.args();
    let u = crate::foundation::bundle::resource_url(m, b, name, ext, dir);
    let r = objc::retain(m, u);
    m.ret_u32(r);
}

fn bundle_copy_dir_url(m: &mut Machine, suffix: &str) -> Id {
    let (b,): (Id,) = m.args();
    let root = crate::foundation::bundle::root_path(m, b);
    let u = crate::foundation::url::new_file_url(m, &format!("{root}{suffix}"));
    objc::retain(m, u)
}

fn bundle_copy_bundle_url(m: &mut Machine) {
    let r = bundle_copy_dir_url(m, "/");
    m.ret_u32(r);
}

fn bundle_copy_resources_url(m: &mut Machine) {
    let r = bundle_copy_dir_url(m, "/");
    m.ret_u32(r);
}

fn bundle_copy_executable_url(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let p = msg(m, b, "executablePath", &[]);
    let r = if p == NIL {
        NIL
    } else {
        let u = objc::msg_class(m, "NSURL", "fileURLWithPath:", &[p]);
        objc::retain(m, u)
    };
    m.ret_u32(r);
}

fn bundle_with_identifier(m: &mut Machine) {
    let (id,): (Id,) = m.args();
    let main = crate::objc::msg_class(m, "NSBundle", "mainBundle", &[]);
    let own = msg(m, main, "bundleIdentifier", &[]);
    let same = id != 0 && own != 0 && msg(m, own, "isEqualToString:", &[id]) & 0xff != 0;
    m.ret_u32(if same { main } else { 0 });
}

fn bundle_identifier(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let r = msg(m, b, "bundleIdentifier", &[]);
    m.ret_u32(r);
}

fn bundle_info(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let r = msg(m, b, "infoDictionary", &[]);
    m.ret_u32(r);
}

fn bundle_version_number(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let k = get_or_constant(m, "CFBundleVersion");
    let v = msg(m, b, "objectForInfoDictionaryKey:", &[k]);
    let s = if v == NIL { String::new() } else { to_rust(m, v) };
    let mut it = s.split('.').map(|p| p.trim().parse::<u32>().unwrap_or(0));
    let major = it.next().unwrap_or(0).min(99);
    let minor = it.next().unwrap_or(0).min(9);
    let bug = it.next().unwrap_or(0).min(9);
    let major_bcd = ((major / 10) << 4) | (major % 10);
    let r = (major_bcd << 24) | (minor << 20) | (bug << 16) | (0x80 << 8);
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFBundleGetIdentifier", bundle_identifier),
    ("_CFBundleGetBundleWithIdentifier", bundle_with_identifier),
    ("_CFBundleCopyResourceURL", bundle_copy_resource_url),
    ("_CFBundleCopyBundleURL", bundle_copy_bundle_url),
    ("_CFBundleCopyResourcesDirectoryURL", bundle_copy_resources_url),
    ("_CFBundleCopyExecutableURL", bundle_copy_executable_url),
    ("_CFBundleGetInfoDictionary", bundle_info),
    ("_CFBundleGetVersionNumber", bundle_version_number),
    ("_CFBundleCopyBundleLocalizations", bundle_copy_localizations),
];

fn bundle_copy_localizations(m: &mut Machine) {
    let (bundle,): (Id,) = m.args();
    let a = msg(m, bundle, "localizations", &[]);
    let r = objc::retain(m, a);
    m.ret_u32(r);
}
