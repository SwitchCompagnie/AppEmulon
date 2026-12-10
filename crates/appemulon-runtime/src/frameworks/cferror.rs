use crate::foundation::string::get_or_constant;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfnumber::cell;
use super::cfbase::string_cell;

macro_rules! const_str {
    ($f:ident, $sym:expr, $val:expr) => {
        fn $f(m: &mut Machine) -> GuestPtr {
            let s = get_or_constant(m, $val);
            cell(m, $sym, s)
        }
    };
}

const_str!(k_error_cfnetwork, "kCFErrorDomainCFNetwork", "kCFErrorDomainCFNetwork");
const_str!(k_error_osstatus, "kCFErrorDomainOSStatus", "NSOSStatusErrorDomain");

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFErrorDomainCFNetwork", k_error_cfnetwork),
    ("_kCFErrorDomainOSStatus", k_error_osstatus),
    ("_kCFErrorDescriptionKey", s_error_description),
];

fn error_create(m: &mut Machine) {
    let (_alloc, domain, code, keys, values, n): (GuestPtr, Id, i32, GuestPtr, GuestPtr, u32) = m.args();
    let pairs: Vec<(Id, Id)> = (0..n).map(|i| (m.mem().read_u32(keys + i * 4), m.mem().read_u32(values + i * 4))).collect();
    let info = crate::foundation::dictionary::new_dict(m, &pairs);
    let cls = objc::class_named(m, "NSError");
    let e = msg(m, cls, "alloc", &[]);
    let e = msg(m, e, "initWithDomain:code:userInfo:", &[domain, code as u32, info]);
    objc::release(m, info);
    m.ret_u32(e);
}

fn error_create_with_info(m: &mut Machine) {
    let (_alloc, domain, code, info): (GuestPtr, Id, i32, Id) = m.args();
    let cls = objc::class_named(m, "NSError");
    let e = msg(m, cls, "alloc", &[]);
    let e = msg(m, e, "initWithDomain:code:userInfo:", &[domain, code as u32, info]);
    m.ret_u32(e);
}

fn error_get_code(m: &mut Machine) {
    let (e,): (Id,) = m.args();
    let r = msg(m, e, "code", &[]);
    m.ret_u32(r);
}

fn error_get_domain(m: &mut Machine) {
    let (e,): (Id,) = m.args();
    let r = msg(m, e, "domain", &[]);
    m.ret_u32(r);
}

fn error_copy_description(m: &mut Machine) {
    let (e,): (Id,) = m.args();
    let d = msg(m, e, "localizedDescription", &[]);
    let r = objc::retain(m, d);
    m.ret_u32(r);
}

fn error_copy_user_info(m: &mut Machine) {
    let (e,): (Id,) = m.args();
    let d = msg(m, e, "userInfo", &[]);
    let r = if d == NIL { crate::foundation::dictionary::new_dict(m, &[]) } else { objc::retain(m, d) };
    m.ret_u32(r);
}

fn s_error_description(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSDescription")
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFErrorCreate", error_create_with_info),
    ("_CFErrorCreateWithUserInfoKeysAndValues", error_create),
    ("_CFErrorGetCode", error_get_code),
    ("_CFErrorGetDomain", error_get_domain),
    ("_CFErrorCopyDescription", error_copy_description),
    ("_CFErrorCopyUserInfo", error_copy_user_info),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn create_keeps_domain_code_and_user_info() {
        let mut b = Bench::new();
        let p = crate::dyld::resolve_symbol(&mut b.m, "_kCFErrorDomainOSStatus").expect("domain");
        let domain = b.read_u32(p);
        assert_eq!(b.to_string(domain).as_deref(), Some("NSOSStatusErrorDomain"));
        let key = b.string("k");
        let value = b.string("v");
        let info = b.class_msg("NSDictionary", "dictionaryWithObject:forKey:", &[value, key]);
        let e = b.call_u32("_CFErrorCreate", &[0, domain, (-50i32) as u32, info]);
        assert_eq!(b.call_u32("_CFErrorGetCode", &[e]) as i32, -50);
        let error_type = b.call_u32("_CFErrorGetTypeID", &[]);
        assert_eq!(b.call_u32("_CFGetTypeID", &[e]), error_type);
        assert_ne!(error_type, b.call_u32("_CFStringGetTypeID", &[]));
        let d = b.call_u32("_CFErrorGetDomain", &[e]);
        assert_eq!(b.to_string(d).as_deref(), Some("NSOSStatusErrorDomain"));
        let copied = b.call_u32("_CFErrorCopyUserInfo", &[e]);
        let got = b.msg(copied, "objectForKey:", &[key]);
        assert_eq!(b.to_string(got).as_deref(), Some("v"));
    }
}
