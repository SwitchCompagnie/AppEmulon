use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn locale_get_system(m: &mut Machine) {
    let cls = objc::class_named(m, "NSLocale");
    let r = msg(m, cls, "systemLocale", &[]);
    m.ret_u32(r);
}

fn locale_create_copy(m: &mut Machine) {
    let (_alloc, l): (u32, Id) = m.args();
    let r = if l == 0 { 0 } else { objc::retain(m, l) };
    m.ret_u32(r);
}

fn locale_copy_current(m: &mut Machine) {
    let cls = objc::class_named(m, "NSLocale");
    let l = msg(m, cls, "currentLocale", &[]);
    let r = objc::retain(m, l);
    m.ret_u32(r);
}

fn locale_copy_preferred_languages(m: &mut Machine) {
    let cls = objc::class_named(m, "NSLocale");
    let a = msg(m, cls, "preferredLanguages", &[]);
    let r = objc::retain(m, a);
    m.ret_u32(r);
}

fn locale_copy_available_identifiers(m: &mut Machine) {
    let r = crate::foundation::locale::available_identifiers(m);
    m.ret_u32(r);
}

fn locale_get_value(m: &mut Machine) {
    let (locale, key): (Id, Id) = m.args();
    let r = msg(m, locale, "objectForKey:", &[key]);
    m.ret_u32(r);
}

fn locale_get_identifier(m: &mut Machine) {
    let (locale,): (Id,) = m.args();
    let r = msg(m, locale, "localeIdentifier", &[]);
    m.ret_u32(r);
}

fn locale_country_code(m: &mut Machine) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, "kCFLocaleCountryCodeKey");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn locale_language_code(m: &mut Machine) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, "kCFLocaleLanguageCodeKey");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn locale_currency_code(m: &mut Machine) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, "currency");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn locale_create(m: &mut Machine) {
    let (_alloc, identifier): (GuestPtr, Id) = m.args();
    let cls = objc::class_named(m, "NSLocale");
    let l = msg(m, cls, "alloc", &[]);
    let r = msg(m, l, "initWithLocaleIdentifier:", &[identifier]);
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFLocaleGetSystem", locale_get_system),
    ("_CFLocaleCopyCurrent", locale_copy_current),
    ("_CFLocaleCreateCopy", locale_create_copy),
    ("_CFLocaleGetValue", locale_get_value),
    ("_CFLocaleGetIdentifier", locale_get_identifier),
    ("_CFLocaleCopyPreferredLanguages", locale_copy_preferred_languages),
    ("_CFLocaleCopyAvailableLocaleIdentifiers", locale_copy_available_identifiers),
    ("_CFLocaleCreate", locale_create),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFLocaleCountryCode", locale_country_code),
    ("_kCFLocaleLanguageCode", locale_language_code),
    ("_kCFLocaleCurrencyCode", locale_currency_code),
];
