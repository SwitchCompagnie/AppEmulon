use super::string::new_autoreleased;
use super::string::to_rust;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

fn url_string(m: &mut Machine, this: Id) -> String {
    let s = msg(m, this, "absoluteString", &[]);
    to_rust(m, s)
}

fn resource_specifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = url_string(m, this);
    let r = match s.find(':') {
        Some(i) if s[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) => new_autoreleased(m, &s[i + 1..]),
        _ => new_autoreleased(m, &s),
    };
    m.ret_u32(r);
}

fn parameter_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = url_string(m, this);
    let without_scheme_host = s.split_once("://").map(|(_, rest)| rest.find('/').map(|i| &rest[i..]).unwrap_or("")).unwrap_or(&s);
    let path = without_scheme_host.split(['?', '#']).next().unwrap_or("");
    let r = match path.find(';') {
        Some(i) => new_autoreleased(m, &path[i + 1..]),
        None => NIL,
    };
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSURL",
        class_methods: &[],
        instance_methods: &[("resourceSpecifier", resource_specifier), ("parameterString", parameter_string)],
    },
];
