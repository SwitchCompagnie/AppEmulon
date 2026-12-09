use crate::objc::{self, alloc_object, autorelease, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use crate::objc::msg;
use crate::objc::CategoryTemplate;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ErrorData {
    pub domain: Id,
    pub code: i32,
    pub user_info: Id,
}

pub fn new_error(m: &mut Machine, domain: &str, code: i32, desc: &str) -> Id {
    let cls = objc::class_named(m, "NSError");
    let d = super::string::new_string(m, domain);
    let key = super::string::get_or_constant(m, "NSLocalizedDescription");
    let val = super::string::new_autoreleased(m, desc);
    let info = super::dictionary::new_dict(m, &[(key, val)]);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ErrorData { domain: d, code, user_info: info });
    autorelease(m, o)
}

fn error_with_domain(m: &mut Machine) {
    let (cls, _sel, domain, code, info): (Class, Sel, Id, i32, Id) = m.args();
    let o = alloc_object(m, cls);
    let domain = objc::retain(m, domain);
    let info = objc::retain(m, info);
    m.objc.set_host(o, ErrorData { domain, code, user_info: info });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_domain(m: &mut Machine) {
    let (this, _sel, domain, code, info): (Id, Sel, Id, i32, Id) = m.args();
    let domain = objc::retain(m, domain);
    let info = objc::retain(m, info);
    m.objc.set_host(this, ErrorData { domain, code, user_info: info });
    m.ret_u32(this);
}

fn domain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ErrorData>(this).map(|d| d.domain).unwrap_or(0);
    m.ret_u32(r);
}

fn code(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ErrorData>(this).map(|d| d.code).unwrap_or(0);
    m.ret_i32(r);
}

fn user_info(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ErrorData>(this).map(|d| d.user_info).unwrap_or(0);
    m.ret_u32(r);
}

fn localized_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let info = m.objc.host::<ErrorData>(this).map(|d| d.user_info).unwrap_or(0);
    let v = if info != NIL {
        super::dictionary::get_str(m, info, "NSLocalizedDescription")
    } else {
        NIL
    };
    let r = if v != NIL {
        v
    } else {
        let (dom, code) = {
            let d = m.objc.host::<ErrorData>(this).map(|d| (d.domain, d.code)).unwrap_or((0, 0));
            d
        };
        let ds = super::string::to_rust(m, dom);
        super::string::new_autoreleased(m, &format!("The operation couldn't be completed. ({ds} error {code}.)"))
    };
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<ErrorData>(this) {
        let (a, b) = (d.domain, d.user_info);
        objc::release(m, a);
        objc::release(m, b);
    }
    free_object(m, this);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSError",
    superclass: Some("NSObject"),
    class_methods: &[("errorWithDomain:code:userInfo:", error_with_domain)],
    instance_methods: &[
        ("initWithDomain:code:userInfo:", init_with_domain),
        ("copyWithZone:", copy_with_zone),
        ("domain", domain),
        ("code", code),
        ("userInfo", user_info),
        ("localizedDescription", localized_description),
        ("description", localized_description),
        ("dealloc", dealloc),
    ],
}];

fn localized_failure_reason(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let info = msg(m, this, "userInfo", &[]);
    let r = if info == NIL {
        NIL
    } else {
        let k = super::string::get_or_constant(m, "NSLocalizedFailureReason");
        msg(m, info, "objectForKey:", &[k])
    };
    m.ret_u32(r);
}

fn localized_recovery_suggestion(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let info = msg(m, this, "userInfo", &[]);
    let r = if info == NIL {
        NIL
    } else {
        let k = super::string::get_or_constant(m, "NSLocalizedRecoverySuggestion");
        msg(m, info, "objectForKey:", &[k])
    };
    m.ret_u32(r);
}

fn info_value(m: &mut Machine, key: &str) {
    let (this, _sel): (Id, Sel) = m.args();
    let info = msg(m, this, "userInfo", &[]);
    let r = if info == NIL {
        NIL
    } else {
        let k = super::string::get_or_constant(m, key);
        msg(m, info, "objectForKey:", &[k])
    };
    m.ret_u32(r);
}

fn recovery_attempter(m: &mut Machine) {
    info_value(m, "NSRecoveryAttempter");
}

fn localized_recovery_options(m: &mut Machine) {
    info_value(m, "NSLocalizedRecoveryOptions");
}

fn help_anchor(m: &mut Machine) {
    info_value(m, "NSHelpAnchor");
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "NSError", class_methods: &[], instance_methods: &[("localizedFailureReason", localized_failure_reason), ("localizedRecoverySuggestion", localized_recovery_suggestion)] },
    CategoryTemplate {
        class: "NSError",
        class_methods: &[],
        instance_methods: &[("recoveryAttempter", recovery_attempter), ("localizedRecoveryOptions", localized_recovery_options), ("helpAnchor", help_anchor)],
    },
];
