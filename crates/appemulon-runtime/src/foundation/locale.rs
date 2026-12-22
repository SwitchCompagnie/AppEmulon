use super::number::NumberData;
use super::string::{new_autoreleased, to_rust};
use crate::libc::time::civil_from_days;
use crate::objc::{self, alloc_object, autorelease, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use crate::objc::msg;
use crate::objc::CategoryTemplate;

pub const REGION: &str = "US";

pub fn language(m: &Machine) -> &str {
    if m.options.language.is_empty() {
        "en"
    } else {
        &m.options.language
    }
}

pub fn language_code(m: &Machine) -> &str {
    let l = language(m);
    l.split(['-', '_']).next().unwrap_or(l)
}

pub fn locale_id(m: &Machine) -> String {
    format!("{}_{REGION}", language(m).replace('-', "_"))
}

fn singleton_locale(m: &mut Machine, cls: Class) -> Id {
    if m.fw.foundation.locale == 0 {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.locale = o;
    }
    m.fw.foundation.locale
}

fn current_locale(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = singleton_locale(m, cls);
    m.ret_u32(r);
}

fn init_with_identifier(m: &mut Machine) {
    let (this, _sel, _id): (Id, Sel, Id) = m.args();
    m.ret_u32(this);
}

fn preferred_languages(m: &mut Machine) {
    let lang = language(m).to_string();
    let l = new_autoreleased(m, &lang);
    let r = super::array::new_array_autoreleased(m, &[l]);
    m.ret_u32(r);
}

pub const AVAILABLE_LOCALES: &[&str] = &[
    "af", "af_ZA", "am", "am_ET", "ar", "ar_AE", "ar_BH", "ar_DZ", "ar_EG", "ar_IQ", "ar_JO", "ar_KW", "ar_LB", "ar_LY", "ar_MA", "ar_OM", "ar_QA",
    "ar_SA", "ar_SD", "ar_SY", "ar_TN", "ar_YE", "az", "az_AZ", "be", "be_BY", "bg", "bg_BG", "bn", "bn_BD", "bn_IN", "bs", "bs_BA", "ca", "ca_ES",
    "cs", "cs_CZ", "cy", "cy_GB", "da", "da_DK", "de", "de_AT", "de_BE", "de_CH", "de_DE", "de_LI", "de_LU", "el", "el_CY", "el_GR", "en", "en_AU",
    "en_BE", "en_BW", "en_BZ", "en_CA", "en_GB", "en_HK", "en_IE", "en_IN", "en_JM", "en_MT", "en_NA", "en_NZ", "en_PH", "en_PK", "en_SG", "en_TT",
    "en_US", "en_US_POSIX", "en_ZA", "en_ZW", "es", "es_AR", "es_BO", "es_CL", "es_CO", "es_CR", "es_DO", "es_EC", "es_ES", "es_GT", "es_HN",
    "es_MX", "es_NI", "es_PA", "es_PE", "es_PR", "es_PY", "es_SV", "es_US", "es_UY", "es_VE", "et", "et_EE", "eu", "eu_ES", "fa", "fa_AF", "fa_IR",
    "fi", "fi_FI", "fil", "fil_PH", "fo", "fo_FO", "fr", "fr_BE", "fr_CA", "fr_CH", "fr_FR", "fr_LU", "fr_MC", "fr_SN", "ga", "ga_IE", "gl",
    "gl_ES", "gu", "gu_IN", "he", "he_IL", "hi", "hi_IN", "hr", "hr_HR", "hu", "hu_HU", "hy", "hy_AM", "id", "id_ID", "is", "is_IS", "it", "it_CH",
    "it_IT", "ja", "ja_JP", "ka", "ka_GE", "kk", "kk_KZ", "km", "km_KH", "kn", "kn_IN", "ko", "ko_KR", "lo", "lo_LA", "lt", "lt_LT", "lv", "lv_LV",
    "mk", "mk_MK", "ml", "ml_IN", "mn", "mn_MN", "mr", "mr_IN", "ms", "ms_BN", "ms_MY", "mt", "mt_MT", "my", "my_MM", "nb", "nb_NO", "ne", "ne_NP",
    "nl", "nl_BE", "nl_NL", "nn", "nn_NO", "pa", "pa_IN", "pl", "pl_PL", "ps", "ps_AF", "pt", "pt_AO", "pt_BR", "pt_MZ", "pt_PT", "ro", "ro_MD",
    "ro_RO", "ru", "ru_RU", "ru_UA", "si", "si_LK", "sk", "sk_SK", "sl", "sl_SI", "sq", "sq_AL", "sr", "sr_Cyrl", "sr_Cyrl_RS", "sr_Latn",
    "sr_Latn_RS", "sv", "sv_FI", "sv_SE", "sw", "sw_KE", "sw_TZ", "ta", "ta_IN", "ta_LK", "te", "te_IN", "th", "th_TH", "tr", "tr_TR", "uk", "uk_UA",
    "ur", "ur_IN", "ur_PK", "uz", "uz_UZ", "vi", "vi_VN", "zh", "zh_Hans", "zh_Hans_CN", "zh_Hans_SG", "zh_Hant", "zh_Hant_HK", "zh_Hant_MO",
    "zh_Hant_TW", "zu", "zu_ZA",
];

const RTL_LANGUAGES: &[&str] = &["ar", "he", "iw", "fa", "ur", "ps", "yi", "ji", "sd", "ug", "dv", "syr", "ckb", "ks"];

pub fn language_direction(lang: &str) -> u32 {
    let base = lang.split('@').next().unwrap_or("").replace('-', "_");
    let mut parts = base.split('_');
    let code = parts.next().unwrap_or("").to_ascii_lowercase();
    let rtl = match parts.next().filter(|p| p.len() == 4) {
        Some(script) => matches!(script, "Arab" | "Hebr" | "Thaa" | "Syrc" | "Nkoo" | "Adlm" | "Rohg"),
        None => RTL_LANGUAGES.contains(&code.as_str()),
    };
    if rtl { 2 } else { 1 }
}

fn character_direction(m: &mut Machine) {
    let (_cls, _sel, lang): (Class, Sel, Id) = m.args();
    let l = if lang == NIL { String::new() } else { to_rust(m, lang) };
    m.ret_u32(language_direction(&l));
}

fn line_direction(m: &mut Machine) {
    let (_cls, _sel, _lang): (Class, Sel, Id) = m.args();
    m.ret_u32(3);
}

pub fn available_identifiers(m: &mut Machine) -> Id {
    let items: Vec<Id> = AVAILABLE_LOCALES.iter().map(|l| new_autoreleased(m, l)).collect();
    super::array::new_array(m, &items)
}

pub const ISO_COUNTRY_CODES: &[&str] = &[
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX", "AZ", "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BI", "BJ", "BL",
    "BM", "BN", "BO", "BQ", "BR", "BS", "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD", "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN", "CO", "CR", "CU", "CV",
    "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM", "DO", "DZ", "EC", "EE", "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR", "GA", "GB", "GD",
    "GE", "GF", "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS", "GT", "GU", "GW", "GY", "HK", "HM", "HN", "HR", "HT", "HU", "ID", "IE", "IL", "IM",
    "IN", "IO", "IQ", "IR", "IS", "IT", "JE", "JM", "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN", "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC", "LI", "LK",
    "LR", "LS", "LT", "LU", "LV", "LY", "MA", "MC", "MD", "ME", "MF", "MG", "MH", "MK", "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS", "MT", "MU", "MV", "MW",
    "MX", "MY", "MZ", "NA", "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG", "PH", "PK", "PL", "PM", "PN", "PR",
    "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS", "RU", "RW", "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS",
    "ST", "SV", "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO", "TR", "TT", "TV", "TW", "TZ", "UA", "UG", "UM", "US", "UY",
    "UZ", "VA", "VC", "VE", "VG", "VI", "VN", "VU", "WF", "WS", "YE", "YT", "ZA", "ZM", "ZW",
];

fn iso_country_codes(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let items: Vec<Id> = ISO_COUNTRY_CODES.iter().map(|c| new_autoreleased(m, c)).collect();
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn available_locale_identifiers(m: &mut Machine) {
    let a = available_identifiers(m);
    let r = autorelease(m, a);
    m.ret_u32(r);
}

fn identifier_components(id: &str) -> Vec<(&'static str, String)> {
    let base = id.split('@').next().unwrap_or("");
    let mut parts = base.split(['_', '-']).filter(|p| !p.is_empty());
    let mut out = Vec::new();
    let Some(language) = parts.next() else {
        return out;
    };
    out.push(("kCFLocaleLanguageCodeKey", language.to_string()));
    let mut rest: Vec<&str> = parts.collect();
    if rest.first().is_some_and(|p| p.len() == 4 && p.chars().all(|c| c.is_ascii_alphabetic())) {
        out.push(("kCFLocaleScriptCodeKey", rest.remove(0).to_string()));
    }
    if rest.first().is_some_and(|p| (p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic())) || (p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))) {
        out.push(("kCFLocaleCountryCodeKey", rest.remove(0).to_string()));
    }
    if !rest.is_empty() {
        out.push(("kCFLocaleVariantCodeKey", rest.join("_")));
    }
    out
}

fn components_from_identifier(m: &mut Machine) {
    let (_cls, _sel, id): (Class, Sel, Id) = m.args();
    let text = to_rust(m, id);
    let mut pairs = Vec::new();
    for (k, v) in identifier_components(&text) {
        let key = super::string::get_or_constant(m, k);
        let value = new_autoreleased(m, &v);
        pairs.push((key, value));
    }
    let d = super::dictionary::new_dict(m, &pairs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn canonical_identifier(id: &str) -> String {
    let mut out = Vec::new();
    for (k, v) in identifier_components(id) {
        let part = match k {
            "kCFLocaleLanguageCodeKey" => v.to_lowercase(),
            "kCFLocaleScriptCodeKey" => {
                let mut c = v.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()).unwrap_or_default()
            }
            "kCFLocaleCountryCodeKey" => v.to_uppercase(),
            _ => v.to_uppercase(),
        };
        out.push(part);
    }
    out.join("_")
}

fn canonical_locale_identifier(m: &mut Machine) {
    let (_cls, _sel, s): (Class, Sel, Id) = m.args();
    let text = to_rust(m, s);
    let r = new_autoreleased(m, &canonical_identifier(&text));
    m.ret_u32(r);
}

fn locale_identifier(m: &mut Machine) {
    let id = locale_id(m);
    let r = new_autoreleased(m, &id);
    m.ret_u32(r);
}

pub fn locale_value(m: &Machine, key: &str) -> Option<String> {
    Some(match key {
        "locale:countryCode" | "NSLocaleCountryCode" | "kCFLocaleCountryCodeKey" => REGION.to_string(),
        "locale:languageCode" | "NSLocaleLanguageCode" | "kCFLocaleLanguageCodeKey" => language_code(m).to_string(),
        "locale:currencyCode" | "NSLocaleCurrencyCode" | "currency" => "USD".to_string(),
        "locale:currencySymbol" | "NSLocaleCurrencySymbol" | "currencySymbol" => "$".to_string(),
        "locale:decimalSeparator" | "NSLocaleDecimalSeparator" | "decimal" => ".".to_string(),
        "locale:groupingSeparator" | "NSLocaleGroupingSeparator" | "grouping" => ",".to_string(),
        "locale:identifier" | "NSLocaleIdentifier" | "kCFLocaleIdentifierKey" => locale_id(m),
        "locale:usesMetricSystem" | "NSLocaleUsesMetricSystem" | "kCFLocaleUsesMetricSystemKey" => "0".to_string(),
        _ => return None,
    })
}

fn object_for_key(m: &mut Machine) {
    let (_this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = match locale_value(m, &k).as_deref() {
        Some("0") => super::number::new_number_autoreleased(m, NumberData::Bool(false)),
        Some(v) => new_autoreleased(m, v),
        None => NIL,
    };
    m.ret_u32(r);
}

fn locale_property(m: &mut Machine, key: &str) {
    let r = match locale_value(m, key) {
        Some(v) => new_autoreleased(m, &v),
        None => NIL,
    };
    m.ret_u32(r);
}

macro_rules! locale_properties {
    ($($f:ident => $k:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) {
            let (_this, _sel): (Id, Sel) = m.args();
            locale_property(m, $k);
        })*
    };
}

locale_properties! {
    locale_country_code => "NSLocaleCountryCode",
    locale_language_code => "NSLocaleLanguageCode",
    locale_currency_code => "NSLocaleCurrencyCode",
    locale_currency_symbol => "NSLocaleCurrencySymbol",
    locale_decimal_separator => "NSLocaleDecimalSeparator",
    locale_grouping_separator => "NSLocaleGroupingSeparator",
}

fn locale_uses_metric(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let metric = locale_value(m, "NSLocaleUsesMetricSystem").as_deref() == Some("1");
    m.ret_bool(metric);
}

fn display_name(m: &mut Machine) {
    let (_this, _sel, key, value): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    let v = to_rust(m, value);
    let name = match (k.as_str(), v.as_str()) {
        (_, "en") => "English".to_string(),
        (_, "US") => "United States".to_string(),
        (_, "en_US") => "English (United States)".to_string(),
        (_, "USD") => "US Dollar".to_string(),
        _ => v,
    };
    let r = new_autoreleased(m, &name);
    m.ret_u32(r);
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct CalendarData {
    #[serde(default = "sunday")]
    first_weekday: i64,
}

fn sunday() -> i64 {
    1
}

impl Default for CalendarData {
    fn default() -> Self {
        CalendarData { first_weekday: 1 }
    }
}

#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Components {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub weekday: i64,
    pub era: i64,
    pub week: i64,
    pub weekday_ordinal: i64,
    #[serde(default)]
    pub nanosecond: i64,
    #[serde(default)]
    pub week_of_month: i64,
    #[serde(default)]
    pub week_of_year: i64,
}

const UNDEFINED: i64 = 0x7fff_ffff;

fn current_calendar(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CalendarData::default());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn copy_calendar(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let data = m.objc.host::<CalendarData>(this).copied().unwrap_or_default();
    let cls = crate::objc::isa(m, this);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, data);
    m.ret_u32(o);
}

fn init_calendar(m: &mut Machine) {
    let (this, _sel, _ident): (Id, Sel, Id) = m.args();
    m.objc.set_host(this, CalendarData::default());
    m.ret_u32(this);
}

fn first_weekday_of(m: &Machine, cal: Id) -> i64 {
    m.objc.host::<CalendarData>(cal).map(|c| c.first_weekday).unwrap_or(1)
}

fn get_first_weekday(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = first_weekday_of(m, this) as u32;
    m.ret_u32(r);
}

fn set_first_weekday(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    let v = if (1..=7).contains(&v) { v as i64 } else { (v as i64 - 1).rem_euclid(7) + 1 };
    match m.objc.host_mut::<CalendarData>(this) {
        Some(c) => c.first_weekday = v,
        None => m.objc.set_host(this, CalendarData { first_weekday: v }),
    }
}

const UNIT_ERA: u32 = 2;
const UNIT_YEAR: u32 = 4;
const UNIT_MONTH: u32 = 8;
const UNIT_DAY: u32 = 16;
const UNIT_HOUR: u32 = 32;
const UNIT_MINUTE: u32 = 64;
const UNIT_SECOND: u32 = 128;
const UNIT_WEEK: u32 = 256;
const UNIT_WEEKDAY: u32 = 512;
const UNIT_QUARTER: u32 = 2048;
const UNIT_WEEK_OF_MONTH: u32 = 4096;
const UNIT_WEEK_OF_YEAR: u32 = 8192;

fn weekday_of_day(days: i64) -> i64 {
    (days + 4).rem_euclid(7) + 1
}

fn is_week_unit(unit: u32) -> bool {
    matches!(unit, UNIT_WEEK | UNIT_WEEK_OF_MONTH | UNIT_WEEK_OF_YEAR)
}

pub fn unit_bounds(unit: u32, secs: i64, first_weekday: i64) -> Option<(i64, i64)> {
    let days = secs.div_euclid(86400);
    let (y, mo, _) = civil_from_days(days);
    let month_start = |y: i64, mo: i64| days_from_civil(y + (mo - 1).div_euclid(12), (mo - 1).rem_euclid(12) + 1, 1) * 86400;
    Some(match unit {
        UNIT_SECOND => (secs, 1),
        UNIT_MINUTE => (secs.div_euclid(60) * 60, 60),
        UNIT_HOUR => (secs.div_euclid(3600) * 3600, 3600),
        UNIT_DAY | UNIT_WEEKDAY => (days * 86400, 86400),
        u if is_week_unit(u) => {
            let back = (weekday_of_day(days) - first_weekday).rem_euclid(7);
            ((days - back) * 86400, 7 * 86400)
        }
        UNIT_MONTH => (month_start(y, mo), month_start(y, mo + 1) - month_start(y, mo)),
        UNIT_QUARTER => {
            let q = (mo - 1) / 3 * 3 + 1;
            (month_start(y, q), month_start(y, q + 3) - month_start(y, q))
        }
        UNIT_YEAR => (month_start(y, 1), month_start(y + 1, 1) - month_start(y, 1)),
        _ => return None,
    })
}

pub fn ordinality(small: u32, large: u32, secs: i64, first_weekday: i64) -> Option<i64> {
    let days = secs.div_euclid(86400);
    let (y, mo, _) = civil_from_days(days);
    let large_start = if large == UNIT_ERA { days_from_civil(1, 1, 1) * 86400 } else { unit_bounds(large, secs, first_weekday)?.0 };
    if is_week_unit(large) && is_week_unit(small) {
        return None;
    }
    let fixed = |len: i64| Some((secs - large_start).div_euclid(len) + 1);
    match small {
        UNIT_SECOND if large != UNIT_SECOND => fixed(1),
        UNIT_MINUTE if !matches!(large, UNIT_SECOND | UNIT_MINUTE) => fixed(60),
        UNIT_HOUR if !matches!(large, UNIT_SECOND | UNIT_MINUTE | UNIT_HOUR) => fixed(3600),
        UNIT_DAY | UNIT_WEEKDAY if !matches!(large, UNIT_SECOND | UNIT_MINUTE | UNIT_HOUR | UNIT_DAY | UNIT_WEEKDAY) => fixed(86400),
        s if is_week_unit(s) && matches!(large, UNIT_MONTH | UNIT_QUARTER | UNIT_YEAR | UNIT_ERA) => {
            let start_day = large_start.div_euclid(86400);
            let offset = (weekday_of_day(start_day) - first_weekday).rem_euclid(7);
            Some((days - start_day + offset) / 7 + 1)
        }
        UNIT_MONTH => match large {
            UNIT_QUARTER => Some((mo - 1) % 3 + 1),
            UNIT_YEAR => Some(mo),
            UNIT_ERA => Some((y - 1) * 12 + mo),
            _ => None,
        },
        UNIT_QUARTER => match large {
            UNIT_YEAR => Some((mo - 1) / 3 + 1),
            UNIT_ERA => Some((y - 1) * 4 + (mo - 1) / 3 + 1),
            _ => None,
        },
        UNIT_YEAR if large == UNIT_ERA => Some(y),
        _ => None,
    }
}

fn date_secs(m: &mut Machine, date: Id) -> (i64, f64) {
    let t = super::date::interval_of(m, date) + super::date::REFERENCE_EPOCH;
    (t.floor() as i64, t)
}

fn range_of_unit_start(m: &mut Machine) {
    let (this, _sel, unit, start, interval, date): (Id, Sel, u32, appemulon_cpu::GuestPtr, appemulon_cpu::GuestPtr, Id) = m.args();
    let (secs, _) = date_secs(m, date);
    let fw = first_weekday_of(m, this);
    let Some((s, len)) = unit_bounds(unit, secs, fw) else {
        m.ret_bool(false);
        return;
    };
    if start != 0 {
        let d = super::date::new_date(m, s as f64 - super::date::REFERENCE_EPOCH);
        let d = autorelease(m, d);
        m.mem_mut().write_u32(start, d);
    }
    if interval != 0 {
        m.mem_mut().write_u64(interval, (len as f64).to_bits());
    }
    m.ret_bool(true);
}

fn ordinality_of_unit(m: &mut Machine) {
    let (this, _sel, small, large, date): (Id, Sel, u32, u32, Id) = m.args();
    let (secs, _) = date_secs(m, date);
    let fw = first_weekday_of(m, this);
    let r = ordinality(small, large, secs, fw).map(|v| v as u32).unwrap_or(0x7fff_ffff);
    m.ret_u32(r);
}

fn is_same_day(m: &mut Machine) {
    let (_this, _sel, a, b): (Id, Sel, Id, Id) = m.args();
    let (sa, _) = date_secs(m, a);
    let (sb, _) = date_secs(m, b);
    m.ret_bool(sa.div_euclid(86400) == sb.div_euclid(86400));
}

fn start_of_day(m: &mut Machine) {
    let (_this, _sel, date): (Id, Sel, Id) = m.args();
    let (secs, _) = date_secs(m, date);
    let d = super::date::new_date(m, (secs.div_euclid(86400) * 86400) as f64 - super::date::REFERENCE_EPOCH);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn days_from_civil(y: i64, mo: i64, d: i64) -> i64 {
    let y = if mo <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn components_from_date(m: &mut Machine) {
    let (this, _sel, _units, date): (Id, Sel, u32, Id) = m.args();
    let fw = first_weekday_of(m, this);
    let t = super::date::interval_of(m, date) + super::date::REFERENCE_EPOCH;
    let secs = t.floor() as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    let comps = Components {
        year: y,
        month: mo,
        day: d,
        hour: rem / 3600,
        minute: (rem / 60) % 60,
        second: rem % 60,
        weekday: (days + 4).rem_euclid(7) + 1,
        era: 1,
        week: week_of_year(y, days),
        weekday_ordinal: (d - 1) / 7 + 1,
        nanosecond: ((t - t.floor()) * 1e9) as i64,
        week_of_month: ordinality(UNIT_WEEK_OF_MONTH, UNIT_MONTH, secs, fw).unwrap_or(UNDEFINED),
        week_of_year: ordinality(UNIT_WEEK_OF_YEAR, UNIT_YEAR, secs, fw).unwrap_or(UNDEFINED),
    };
    let cls = objc::class_named(m, "NSDateComponents");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, comps);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn date_from_components(m: &mut Machine) {
    let (_this, _sel, comps): (Id, Sel, Id) = m.args();
    let c = m.objc.host::<Components>(comps).copied().unwrap_or_default();
    let fix = |v: i64, d: i64| if v == UNDEFINED { d } else { v };
    let days = days_from_civil(fix(c.year, 2001), fix(c.month, 1), fix(c.day, 1));
    let t = days * 86400 + fix(c.hour, 0) * 3600 + fix(c.minute, 0) * 60 + fix(c.second, 0);
    let d = super::date::new_date(m, t as f64 + fix(c.nanosecond, 0) as f64 / 1e9 - super::date::REFERENCE_EPOCH);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn comps_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(
        this,
        Components {
            year: UNDEFINED,
            month: UNDEFINED,
            day: UNDEFINED,
            hour: UNDEFINED,
            minute: UNDEFINED,
            second: UNDEFINED,
            weekday: UNDEFINED,
            era: UNDEFINED,
            week: UNDEFINED,
            weekday_ordinal: UNDEFINED,
            nanosecond: UNDEFINED,
            week_of_month: UNDEFINED,
            week_of_year: UNDEFINED,
        },
    );
    m.ret_u32(this);
}

macro_rules! comp_accessors {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = m.objc.host::<Components>(this).map(|c| c.$field).unwrap_or(UNDEFINED);
            m.ret_i32(r as i32);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            if let Some(c) = m.objc.host_mut::<Components>(this) {
                c.$field = v as i64;
            }
        }
    };
}

comp_accessors!(year, set_year, year);
comp_accessors!(month, set_month, month);
comp_accessors!(day, set_day, day);
comp_accessors!(hour, set_hour, hour);
comp_accessors!(minute, set_minute, minute);
comp_accessors!(second, set_second, second);
comp_accessors!(weekday, set_weekday, weekday);
comp_accessors!(era, set_era, era);
comp_accessors!(week, set_week, week);
comp_accessors!(weekday_ordinal, set_weekday_ordinal, weekday_ordinal);
comp_accessors!(nanosecond, set_nanosecond, nanosecond);
comp_accessors!(week_of_month, set_week_of_month, week_of_month);
comp_accessors!(week_of_year_comp, set_week_of_year_comp, week_of_year);

fn week_of_year(y: i64, days: i64) -> i64 {
    let jan1 = days_from_civil(y, 1, 1);
    let jan1_wd = (jan1 + 4).rem_euclid(7);
    (days - jan1 + jan1_wd) / 7 + 1
}

fn split_time(t: f64) -> (i64, i64, i64, i64) {
    let secs = t.floor() as i64;
    let days = secs.div_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    (y, mo, d, secs.rem_euclid(86400))
}

fn add_months(t: f64, months: i64) -> f64 {
    let (y, mo, d, rem) = split_time(t);
    let total = y * 12 + (mo - 1) + months;
    let ny = total.div_euclid(12);
    let nm = total.rem_euclid(12) + 1;
    let dim = days_from_civil(if nm == 12 { ny + 1 } else { ny }, if nm == 12 { 1 } else { nm + 1 }, 1) - days_from_civil(ny, nm, 1);
    let nd = d.min(dim);
    (days_from_civil(ny, nm, nd) * 86400 + rem) as f64 + (t - t.floor())
}

fn components_between(m: &mut Machine) {
    let (_this, _sel, units, from, to, _opts): (Id, Sel, u32, Id, Id, u32) = m.args();
    let a = super::date::interval_of(m, from) + super::date::REFERENCE_EPOCH;
    let b = super::date::interval_of(m, to) + super::date::REFERENCE_EPOCH;
    let mut c = Components { year: UNDEFINED, month: UNDEFINED, day: UNDEFINED, hour: UNDEFINED, minute: UNDEFINED, second: UNDEFINED, weekday: UNDEFINED, era: UNDEFINED, week: UNDEFINED, weekday_ordinal: UNDEFINED, nanosecond: UNDEFINED, week_of_month: UNDEFINED, week_of_year: UNDEFINED };
    let mut anchor = a;
    if units & (4 | 8) != 0 {
        let (y1, m1, _, _) = split_time(a);
        let (y2, m2, _, _) = split_time(b);
        let mut months = (y2 * 12 + m2) - (y1 * 12 + m1);
        if months > 0 && add_months(a, months) > b {
            months -= 1;
        } else if months < 0 && add_months(a, months) < b {
            months += 1;
        }
        if units & 4 != 0 {
            c.year = months / 12;
            if units & 8 != 0 {
                c.month = months % 12;
            } else {
                months = c.year * 12;
            }
        } else {
            c.month = months;
        }
        anchor = add_months(a, months);
    }
    let mut rem = (b - anchor).trunc() as i64;
    if units & 256 != 0 {
        c.week = rem / (7 * 86400);
        rem -= c.week * 7 * 86400;
    }
    if units & 16 != 0 {
        c.day = rem / 86400;
        rem -= c.day * 86400;
    }
    if units & 32 != 0 {
        c.hour = rem / 3600;
        rem -= c.hour * 3600;
    }
    if units & 64 != 0 {
        c.minute = rem / 60;
        rem -= c.minute * 60;
    }
    if units & 128 != 0 {
        c.second = rem;
    }
    if units & 2 != 0 {
        c.era = 1;
    }
    let cls = objc::class_named(m, "NSDateComponents");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn date_by_adding(m: &mut Machine) {
    let (_this, _sel, comps, date, _opts): (Id, Sel, Id, Id, u32) = m.args();
    let c = m.objc.host::<Components>(comps).copied().unwrap_or_default();
    let v = |x: i64| if x == UNDEFINED { 0 } else { x };
    let mut t = super::date::interval_of(m, date) + super::date::REFERENCE_EPOCH;
    let months = v(c.year) * 12 + v(c.month);
    if months != 0 {
        t = add_months(t, months);
    }
    t += ((v(c.week) * 7 + v(c.day)) * 86400 + v(c.hour) * 3600 + v(c.minute) * 60 + v(c.second)) as f64;
    let d = super::date::new_date(m, t - super::date::REFERENCE_EPOCH);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct FormatterData {
    style: u32,
    min_fraction: i32,
    max_fraction: i32,
    currency_code: String,
    currency_symbol: Option<String>,
    uses_grouping: bool,
    behavior: u32,
    min_integer: usize,
    positive: Option<(String, String)>,
    negative: Option<(String, String)>,
    padding: Option<(u32, char, usize)>,
    #[serde(default)]
    grouping_separator: Option<String>,
    #[serde(default)]
    grouping_size: Option<usize>,
    #[serde(default)]
    always_decimal: bool,
    #[serde(default)]
    international_symbol: Option<String>,
    #[serde(default)]
    zero_symbol: Option<String>,
    #[serde(default = "half_even")]
    rounding: u32,
    #[serde(default)]
    decimal_separator: Option<String>,
}

fn half_even() -> u32 {
    4
}

pub fn round_decimal(v: f64, digits: usize, mode: u32, negative: bool) -> String {
    let s = format!("{}", v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    if frac.len() <= digits {
        let pad = "0".repeat(digits - frac.len());
        return if digits == 0 { int.to_string() } else { format!("{int}.{frac}{pad}") };
    }
    let rest = &frac.as_bytes()[digits..];
    let mut kept: Vec<u8> = int.bytes().chain(frac.bytes().take(digits)).collect();
    let nonzero = rest.iter().any(|b| *b != b'0');
    let tie = rest[0] == b'5' && rest[1..].iter().all(|b| *b == b'0');
    let above = rest[0] > b'5' || (rest[0] == b'5' && !tie);
    let odd = kept.last().is_some_and(|d| (d - b'0') % 2 == 1);
    let up = match mode {
        0 => nonzero && !negative,
        1 => nonzero && negative,
        2 => false,
        3 => nonzero,
        5 => above,
        6 => above || tie,
        _ => above || (tie && odd),
    };
    if up {
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, b'1');
                break;
            }
            i -= 1;
            if kept[i] == b'9' {
                kept[i] = b'0';
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    let split = kept.len() - digits;
    let int_part = String::from_utf8_lossy(&kept[..split]).into_owned();
    if digits == 0 {
        int_part
    } else {
        format!("{int_part}.{}", String::from_utf8_lossy(&kept[split..]))
    }
}

fn get_rounding_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FormatterData>(this).map(|d| d.rounding).unwrap_or(4);
    m.ret_u32(r);
}

fn set_rounding_mode(m: &mut Machine) {
    let v: u32 = crate::arg(m, 2);
    with_formatter(m, |d| d.rounding = v);
}

impl FormatterData {
    fn separator(&self) -> &str {
        self.grouping_separator.as_deref().unwrap_or(",")
    }

    fn size(&self) -> usize {
        self.grouping_size.unwrap_or(3)
    }

    fn decimal(&self) -> &str {
        self.decimal_separator.as_deref().unwrap_or(".")
    }

    fn positive_prefix(&self) -> String {
        match (&self.positive, self.style) {
            (Some((p, _)), _) => p.clone(),
            (None, 2) => self.currency_symbol.clone().unwrap_or_else(|| currency_symbol_for(&self.currency_code)),
            _ => String::new(),
        }
    }

    fn positive_suffix(&self) -> String {
        match (&self.positive, self.style) {
            (Some((_, s)), _) => s.clone(),
            (None, 3) => "%".to_string(),
            _ => String::new(),
        }
    }
}

fn currency_symbol_for(code: &str) -> String {
    match code {
        "USD" => "$".into(),
        "EUR" => "€".into(),
        "GBP" => "£".into(),
        c => format!("{c} "),
    }
}

pub fn cf_property(m: &mut Machine, f: Id, key: &str) -> Result<Id, String> {
    let Some(d) = m.objc.host::<FormatterData>(f) else {
        return Err(format!("CFNumberFormatterCopyProperty on {f:#x}, which is not a number formatter"));
    };
    let int = |m: &mut Machine, v: i64| super::number::new_number(m, NumberData::Int(v));
    let text = |m: &mut Machine, s: &str| super::string::new_string(m, s);
    let (min_f, max_f, min_i, code, symbol, grouping, pos, neg) = (d.min_fraction, d.max_fraction, d.min_integer, d.currency_code.clone(), d.currency_symbol.clone(), d.uses_grouping, d.positive.clone(), d.negative.clone());
    let (sep, size, zero, intl) = (d.separator().to_string(), d.size(), d.zero_symbol.clone(), d.international_symbol.clone().unwrap_or_else(|| d.currency_code.clone()));
    let decimal = d.decimal().to_string();
    Ok(match key {
        "kCFNumberFormatterMinFractionDigitsKey" => int(m, min_f as i64),
        "kCFNumberFormatterMaxFractionDigitsKey" => int(m, max_f as i64),
        "kCFNumberFormatterMinIntegerDigitsKey" => int(m, min_i as i64),
        "kCFNumberFormatterGroupingSizeKey" => int(m, size as i64),
        "kCFNumberFormatterSecondaryGroupingSizeKey" => int(m, 0),
        "kCFNumberFormatterDecimalSeparatorKey" | "kCFNumberFormatterCurrencyDecimalSeparatorKey" => text(m, &decimal),
        "kCFNumberFormatterGroupingSeparatorKey" | "kCFNumberFormatterCurrencyGroupingSeparatorKey" => text(m, &sep),
        "kCFNumberFormatterZeroSymbolKey" => match zero {
            Some(z) => text(m, &z),
            None => NIL,
        },
        "kCFNumberFormatterInternationalCurrencySymbolKey" => text(m, &intl),
        "kCFNumberFormatterMinusSignKey" => text(m, "-"),
        "kCFNumberFormatterCurrencyCodeKey" => text(m, &code),
        "kCFNumberFormatterCurrencySymbolKey" => text(m, symbol.as_deref().unwrap_or("$")),
        "kCFNumberFormatterUseGroupingSeparatorKey" => super::number::new_number(m, NumberData::Bool(grouping)),
        "kCFNumberFormatterPositivePrefixKey" => text(m, &pos.map(|p| p.0).unwrap_or_default()),
        "kCFNumberFormatterPositiveSuffixKey" => text(m, &pos.map(|p| p.1).unwrap_or_default()),
        "kCFNumberFormatterNegativePrefixKey" => text(m, &neg.map(|p| p.0).unwrap_or_else(|| "-".into())),
        "kCFNumberFormatterNegativeSuffixKey" => text(m, &neg.map(|p| p.1).unwrap_or_default()),
        k => return Err(format!("CFNumberFormatterCopyProperty({k}) is not implemented yet")),
    })
}

pub fn cf_set_property(m: &mut Machine, f: Id, key: &str, value: Id) -> Result<(), String> {
    let num = super::number::number_of(m, value).map(|n| n.as_f64());
    let text = if value != NIL && objc::is_kind_of(m, value, "NSString") { Some(to_rust(m, value)) } else { None };
    let Some(d) = m.objc.host_mut::<FormatterData>(f) else {
        return Err(format!("CFNumberFormatterSetProperty on {f:#x}, which is not a number formatter"));
    };
    match (key, num, text) {
        ("kCFNumberFormatterMinFractionDigitsKey", Some(v), _) => d.min_fraction = v as i32,
        ("kCFNumberFormatterMaxFractionDigitsKey", Some(v), _) => d.max_fraction = v as i32,
        ("kCFNumberFormatterMinIntegerDigitsKey", Some(v), _) => d.min_integer = v as usize,
        ("kCFNumberFormatterUseGroupingSeparatorKey", Some(v), _) => d.uses_grouping = v != 0.0,
        ("kCFNumberFormatterCurrencyCodeKey", _, Some(t)) => d.currency_code = t,
        ("kCFNumberFormatterCurrencySymbolKey", _, Some(t)) => d.currency_symbol = Some(t),
        ("kCFNumberFormatterPositivePrefixKey", _, Some(t)) => d.positive = Some((t, d.positive.clone().map(|p| p.1).unwrap_or_default())),
        ("kCFNumberFormatterPositiveSuffixKey", _, Some(t)) => d.positive = Some((d.positive.clone().map(|p| p.0).unwrap_or_default(), t)),
        ("kCFNumberFormatterNegativePrefixKey", _, Some(t)) => d.negative = Some((t, d.negative.clone().map(|p| p.1).unwrap_or_default())),
        ("kCFNumberFormatterNegativeSuffixKey", _, Some(t)) => d.negative = Some((d.negative.clone().map(|p| p.0).unwrap_or_else(|| "-".into()), t)),
        ("kCFNumberFormatterDecimalSeparatorKey" | "kCFNumberFormatterCurrencyDecimalSeparatorKey", _, Some(t)) => d.decimal_separator = Some(t),
        ("kCFNumberFormatterGroupingSeparatorKey" | "kCFNumberFormatterCurrencyGroupingSeparatorKey", _, Some(t)) => d.grouping_separator = Some(t),
        ("kCFNumberFormatterGroupingSizeKey", Some(v), _) if v >= 0.0 => d.grouping_size = Some(v as usize),
        ("kCFNumberFormatterZeroSymbolKey", _, t) => d.zero_symbol = t,
        ("kCFNumberFormatterInternationalCurrencySymbolKey", _, Some(t)) => d.international_symbol = Some(t),
        (k, _, _) => return Err(format!("CFNumberFormatterSetProperty({k}) with this value is not implemented yet")),
    }
    Ok(())
}

fn formatter_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(
        this,
        FormatterData {
            style: 0,
            min_fraction: 0,
            max_fraction: 0,
            currency_code: "USD".into(),
            currency_symbol: None,
            uses_grouping: false,
            behavior: effective_behavior(m.fw.foundation.default_formatter_behavior),
            min_integer: 1,
            positive: None,
            negative: None,
            padding: None,
            grouping_separator: None,
            grouping_size: None,
            always_decimal: false,
            international_symbol: None,
            zero_symbol: None,
            rounding: 4,
            decimal_separator: None,
        },
    );
    m.ret_u32(this);
}

fn with_formatter(m: &mut Machine, f: impl FnOnce(&mut FormatterData)) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<FormatterData>(this) {
        f(d);
    }
}

fn effective_behavior(v: u32) -> u32 {
    if v == 0 { 1040 } else { v }
}

fn set_formatter_behavior(m: &mut Machine) {
    let v: u32 = crate::arg(m, 2);
    if v != 0 && v != 1000 && v != 1040 {
        m.crash(&format!("-[NSNumberFormatter setFormatterBehavior:] with unknown behavior {v}"));
    }
    with_formatter(m, |d| d.behavior = effective_behavior(v));
}

fn formatter_behavior(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FormatterData>(this).map(|d| d.behavior).unwrap_or(1040);
    m.ret_u32(r);
}

fn localized_string_from_number(m: &mut Machine) {
    let (cls, _sel, number, style): (Class, Sel, Id, u32) = m.args();
    let f = objc::alloc_object(m, cls);
    let f = msg(m, f, "init", &[]);
    msg(m, f, "setNumberStyle:", &[style]);
    let s = msg(m, f, "stringFromNumber:", &[number]);
    objc::retain(m, s);
    objc::release(m, f);
    let r = objc::autorelease(m, s);
    m.ret_u32(r);
}

fn set_default_formatter_behavior(m: &mut Machine) {
    let v: u32 = crate::arg(m, 2);
    if v != 0 && v != 1000 && v != 1040 {
        m.crash(&format!("+[NSNumberFormatter setDefaultFormatterBehavior:] with unknown behavior {v}"));
    }
    m.fw.foundation.default_formatter_behavior = effective_behavior(v);
}

fn default_formatter_behavior(m: &mut Machine) {
    let r = effective_behavior(m.fw.foundation.default_formatter_behavior);
    m.ret_u32(r);
}

fn set_number_style(m: &mut Machine) {
    let v: u32 = crate::arg(m, 2);
    with_formatter(m, |d| {
        d.style = v;
        match v {
            1 => {
                d.max_fraction = 3;
                d.uses_grouping = true;
            }
            2 => {
                d.min_fraction = 2;
                d.max_fraction = 2;
                d.uses_grouping = true;
            }
            _ => {}
        }
    });
}

fn set_max_fraction(m: &mut Machine) {
    let v: i32 = crate::arg(m, 2);
    with_formatter(m, |d| d.max_fraction = v);
}

fn set_min_fraction(m: &mut Machine) {
    let v: i32 = crate::arg(m, 2);
    with_formatter(m, |d| d.min_fraction = v);
}

fn set_uses_grouping(m: &mut Machine) {
    let v: bool = crate::arg(m, 2);
    with_formatter(m, |d| d.uses_grouping = v);
}

fn set_currency_code(m: &mut Machine) {
    let s: Id = crate::arg(m, 2);
    let code = to_rust(m, s);
    with_formatter(m, |d| d.currency_code = code);
}

fn set_currency_symbol(m: &mut Machine) {
    let s: Id = crate::arg(m, 2);
    let sym = to_rust(m, s);
    with_formatter(m, |d| d.currency_symbol = Some(sym));
}

struct Pattern {
    prefix: String,
    suffix: String,
    grouping: bool,
    min_integer: usize,
    min_fraction: i32,
    max_fraction: i32,
}

fn parse_pattern(p: &str) -> Pattern {
    let is_num = |c: char| matches!(c, '#' | '0' | ',' | '.');
    let start = p.find(is_num).unwrap_or(p.len());
    let rest = &p[start..];
    let end = rest.find(|c: char| !is_num(c)).map(|i| start + i).unwrap_or(p.len());
    let body = &p[start..end];
    let (int_part, frac_part) = body.split_once('.').unwrap_or((body, ""));
    Pattern {
        prefix: p[..start].replace('\'', ""),
        suffix: p[end..].replace('\'', ""),
        grouping: int_part.contains(','),
        min_integer: int_part.chars().filter(|c| *c == '0').count(),
        min_fraction: frac_part.chars().filter(|c| *c == '0').count() as i32,
        max_fraction: frac_part.chars().filter(|c| *c == '0' || *c == '#').count() as i32,
    }
}

fn set_positive_format(m: &mut Machine) {
    let s: Id = crate::arg(m, 2);
    let p = parse_pattern(&to_rust(m, s));
    with_formatter(m, |d| {
        d.uses_grouping = p.grouping;
        d.min_integer = p.min_integer;
        d.min_fraction = p.min_fraction;
        d.max_fraction = p.max_fraction;
        d.positive = Some((p.prefix, p.suffix));
    });
}

fn set_negative_format(m: &mut Machine) {
    let s: Id = crate::arg(m, 2);
    let p = parse_pattern(&to_rust(m, s));
    with_formatter(m, |d| d.negative = Some((p.prefix, p.suffix)));
}

fn padding_mut(d: &mut FormatterData) -> &mut (u32, char, usize) {
    d.padding.get_or_insert((0, ' ', 0))
}

fn set_padding_position(m: &mut Machine) {
    let v: u32 = crate::arg(m, 2);
    with_formatter(m, |d| padding_mut(d).0 = v);
}

fn set_padding_character(m: &mut Machine) {
    let s: Id = crate::arg(m, 2);
    let c = to_rust(m, s).chars().next().unwrap_or(' ');
    with_formatter(m, |d| padding_mut(d).1 = c);
}

fn set_format_width(m: &mut Machine) {
    let v: u32 = crate::arg(m, 2);
    with_formatter(m, |d| padding_mut(d).2 = v as usize);
}

fn apply_padding(d: &FormatterData, prefix: &str, body: &str, suffix: &str) -> String {
    let Some((pos, c, width)) = d.padding else {
        return format!("{prefix}{body}{suffix}");
    };
    let len = prefix.chars().count() + body.chars().count() + suffix.chars().count();
    let pad: String = std::iter::repeat_n(c, width.saturating_sub(len)).collect();
    match pos {
        0 => format!("{pad}{prefix}{body}{suffix}"),
        1 => format!("{prefix}{pad}{body}{suffix}"),
        2 => format!("{prefix}{body}{pad}{suffix}"),
        _ => format!("{prefix}{body}{suffix}{pad}"),
    }
}

fn set_locale(m: &mut Machine) {
    let (_this, _sel, _loc): (Id, Sel, Id) = m.args();
}

fn group(int_part: &str, sep: &str, size: usize) -> String {
    if size == 0 {
        return int_part.to_string();
    }
    let mut out = String::new();
    let len = int_part.len();
    for (i, c) in int_part.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(size) {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

fn positive_format(d: &FormatterData) -> String {
    let size = d.size();
    let int = if d.uses_grouping && size > 0 {
        let n = (size + 1).max(d.min_integer);
        let mut p: String = (0..n).map(|i| if i >= n - d.min_integer { '0' } else { '#' }).collect();
        p.insert(n - size, ',');
        p
    } else if d.min_integer == 0 {
        "#".to_string()
    } else {
        "0".repeat(d.min_integer)
    };
    let minf = d.min_fraction.max(0) as usize;
    let maxf = (d.max_fraction.max(0) as usize).max(minf);
    let frac = if maxf > 0 {
        format!(".{}{}", "0".repeat(minf), "#".repeat(maxf - minf))
    } else if d.always_decimal {
        ".".to_string()
    } else {
        String::new()
    };
    let (pre, suf) = match (&d.positive, d.style) {
        (Some((p, s)), _) => (p.clone(), s.clone()),
        (None, 2) => ("\u{a4}".to_string(), String::new()),
        (None, 3) => (String::new(), "%".to_string()),
        _ => (String::new(), String::new()),
    };
    format!("{pre}{int}{frac}{suf}")
}

fn get_positive_format(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = m.objc.host::<FormatterData>(this).map(positive_format).unwrap_or_default();
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn formatter_text(m: &mut Machine, f: impl FnOnce(&FormatterData) -> Option<String>) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = m.objc.host::<FormatterData>(this).and_then(f);
    let r = match s {
        Some(s) => new_autoreleased(m, &s),
        None => NIL,
    };
    m.ret_u32(r);
}

fn get_international_currency_symbol(m: &mut Machine) {
    formatter_text(m, |d| Some(d.international_symbol.clone().unwrap_or_else(|| d.currency_code.clone())));
}

fn set_international_currency_symbol(m: &mut Machine) {
    let s: Id = crate::arg(m, 2);
    let sym = if s == NIL { None } else { Some(to_rust(m, s)) };
    with_formatter(m, |d| d.international_symbol = sym);
}

fn get_grouping_separator(m: &mut Machine) {
    formatter_text(m, |d| Some(d.separator().to_string()));
}

fn set_grouping_separator(m: &mut Machine) {
    let s: Id = crate::arg(m, 2);
    let sep = if s == NIL { None } else { Some(to_rust(m, s)) };
    with_formatter(m, |d| d.grouping_separator = sep);
}

fn get_grouping_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FormatterData>(this).map(|d| d.size()).unwrap_or(3) as u32;
    m.ret_u32(r);
}

fn set_grouping_size(m: &mut Machine) {
    let v: u32 = crate::arg(m, 2);
    with_formatter(m, |d| d.grouping_size = Some(v as usize));
}

fn get_always_shows_decimal(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FormatterData>(this).is_some_and(|d| d.always_decimal);
    m.ret_u32(r as u32);
}

fn set_always_shows_decimal(m: &mut Machine) {
    let v: bool = crate::arg(m, 2);
    with_formatter(m, |d| d.always_decimal = v);
}

fn get_decimal_separator(m: &mut Machine) {
    formatter_text(m, |d| Some(d.decimal().to_string()));
}

fn set_decimal_separator(m: &mut Machine) {
    let s: Id = crate::arg(m, 2);
    let sep = if s == NIL { None } else { Some(to_rust(m, s)) };
    with_formatter(m, |d| d.decimal_separator = sep);
}

fn get_positive_prefix(m: &mut Machine) {
    formatter_text(m, |d| Some(d.positive_prefix()));
}

fn get_positive_suffix(m: &mut Machine) {
    formatter_text(m, |d| Some(d.positive_suffix()));
}

fn get_negative_prefix(m: &mut Machine) {
    formatter_text(m, |d| Some(d.negative.clone().map(|n| n.0).unwrap_or_else(|| format!("-{}", d.positive_prefix()))));
}

fn get_negative_suffix(m: &mut Machine) {
    formatter_text(m, |d| Some(d.negative.clone().map(|n| n.1).unwrap_or_else(|| d.positive_suffix())));
}

fn text_arg(m: &mut Machine) -> String {
    let s: Id = crate::arg(m, 2);
    if s == NIL { String::new() } else { to_rust(m, s) }
}

fn set_positive_prefix(m: &mut Machine) {
    let t = text_arg(m);
    with_formatter(m, |d| d.positive = Some((t, d.positive_suffix())));
}

fn set_positive_suffix(m: &mut Machine) {
    let t = text_arg(m);
    with_formatter(m, |d| d.positive = Some((d.positive_prefix(), t)));
}

fn set_negative_prefix(m: &mut Machine) {
    let t = text_arg(m);
    with_formatter(m, |d| {
        let suffix = d.negative.clone().map(|n| n.1).unwrap_or_else(|| d.positive_suffix());
        d.negative = Some((t, suffix));
    });
}

fn set_negative_suffix(m: &mut Machine) {
    let t = text_arg(m);
    with_formatter(m, |d| {
        let prefix = d.negative.clone().map(|n| n.0).unwrap_or_else(|| format!("-{}", d.positive_prefix()));
        d.negative = Some((prefix, t));
    });
}

fn get_zero_symbol(m: &mut Machine) {
    formatter_text(m, |d| d.zero_symbol.clone());
}

fn set_zero_symbol(m: &mut Machine) {
    let s: Id = crate::arg(m, 2);
    let z = if s == NIL { None } else { Some(to_rust(m, s)) };
    with_formatter(m, |d| d.zero_symbol = z);
}

fn format_number(d: &FormatterData, v: f64) -> String {
    if let (Some(z), true) = (&d.zero_symbol, v == 0.0) {
        return z.clone();
    }
    let maxf = d.max_fraction.max(d.min_fraction).max(0) as usize;
    let mut s = round_decimal(v, maxf, d.rounding, v < 0.0);
    if s.contains('.') {
        let minf = d.min_fraction.max(0) as usize;
        let (ip, fp) = s.split_once('.').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
        let mut fp = fp;
        while fp.len() > minf && fp.ends_with('0') {
            fp.pop();
        }
        s = if fp.is_empty() { ip } else { format!("{ip}.{fp}") };
    }
    let (ip, fp) = match s.split_once('.') {
        Some((a, b)) => (a.to_string(), format!(".{b}")),
        None => (s.clone(), String::new()),
    };
    let ip = if ip == "0" && d.min_integer == 0 { String::new() } else { format!("{ip:0>width$}", width = d.min_integer) };
    let ip = if d.uses_grouping { group(&ip, d.separator(), d.size()) } else { ip };
    let fp = if fp.is_empty() && d.always_decimal { ".".to_string() } else { fp };
    let fp = fp.replacen('.', d.decimal(), 1);
    let body = format!("{ip}{fp}");
    let sign = if v < 0.0 { "-" } else { "" };
    if let Some((pre, suf)) = &d.positive {
        return match (&d.negative, v < 0.0) {
            (Some((npre, nsuf)), true) => apply_padding(d, npre, &body, nsuf),
            (None, true) => apply_padding(d, &format!("-{pre}"), &body, suf),
            _ => apply_padding(d, pre, &body, suf),
        };
    }
    match d.style {
        2 => {
            let sym = d.currency_symbol.clone().unwrap_or_else(|| currency_symbol_for(&d.currency_code));
            format!("{sign}{sym}{body}")
        }
        3 => format!("{sign}{}%", group(&round_decimal(v * 100.0, 0, d.rounding, v < 0.0), d.separator(), d.size())),
        _ => format!("{sign}{body}"),
    }
}

fn string_for_object_value(m: &mut Machine) {
    let (this, _sel, obj): (Id, Sel, Id) = m.args();
    let Some(v) = m.objc.host::<super::number::NumberData>(obj).map(|n| n.as_f64()) else {
        m.ret_u32(0);
        return;
    };
    let s = match m.objc.host::<FormatterData>(this) {
        Some(d) => format_number(d, v),
        None => super::number::format_g(v, 15),
    };
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn string_from_number(m: &mut Machine) {
    let (this, _sel, num): (Id, Sel, Id) = m.args();
    let v = super::number::number_of(m, num).map(|n| n.as_f64()).unwrap_or(0.0);
    let s = match m.objc.host::<FormatterData>(this) {
        Some(d) => format_number(d, v),
        None => super::number::format_g(v, 15),
    };
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn number_from_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let (sep, decimal) = m.objc.host::<FormatterData>(this).map(|d| (d.separator().to_string(), d.decimal().to_string())).unwrap_or_else(|| (",".into(), ".".into()));
    let raw = to_rust(m, s);
    let raw = if sep.is_empty() { raw } else { raw.replace(&sep, "") };
    let raw = if decimal != "." && !decimal.is_empty() { raw.replace('.', "\u{0}").replace(&decimal, ".") } else { raw };
    let t: String = raw.chars().filter(|c| *c != '$').collect();
    let (v, n) = crate::libc::parse_float_prefix(t.trim().as_bytes());
    let r = if n == 0 || n != t.trim().len() {
        NIL
    } else if v.fract() == 0.0 && v.abs() < 9e15 {
        super::number::new_number_autoreleased(m, NumberData::Int(v as i64))
    } else {
        super::number::new_number_autoreleased(m, NumberData::Double(v))
    };
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSLocale",
        superclass: Some("NSObject"),
        class_methods: &[
            ("currentLocale", current_locale),
            ("systemLocale", current_locale),
            ("autoupdatingCurrentLocale", current_locale),
            ("preferredLanguages", preferred_languages),
            ("characterDirectionForLanguage:", character_direction),
            ("lineDirectionForLanguage:", line_direction),
            ("availableLocaleIdentifiers", available_locale_identifiers),
            ("ISOCountryCodes", iso_country_codes),
            ("componentsFromLocaleIdentifier:", components_from_identifier),
            ("canonicalLocaleIdentifierFromString:", canonical_locale_identifier),
        ],
        instance_methods: &[
            ("initWithLocaleIdentifier:", init_with_identifier),
            ("localeIdentifier", locale_identifier),
            ("objectForKey:", object_for_key),
            ("displayNameForKey:value:", display_name),
            ("countryCode", locale_country_code),
            ("languageCode", locale_language_code),
            ("currencyCode", locale_currency_code),
            ("currencySymbol", locale_currency_symbol),
            ("decimalSeparator", locale_decimal_separator),
            ("groupingSeparator", locale_grouping_separator),
            ("usesMetricSystem", locale_uses_metric),
        ],
    },
    ClassTemplate {
        name: "NSCalendar",
        superclass: Some("NSObject"),
        class_methods: &[
            ("currentCalendar", current_calendar),
            ("autoupdatingCurrentCalendar", current_calendar),
        ],
        instance_methods: &[
            ("initWithCalendarIdentifier:", init_calendar),
            ("copyWithZone:", copy_calendar),
            ("components:fromDate:", components_from_date),
            ("components:fromDate:toDate:options:", components_between),
            ("dateByAddingComponents:toDate:options:", date_by_adding),
            ("dateFromComponents:", date_from_components),
            ("firstWeekday", get_first_weekday),
            ("setFirstWeekday:", set_first_weekday),
            ("rangeOfUnit:startDate:interval:forDate:", range_of_unit_start),
            ("ordinalityOfUnit:inUnit:forDate:", ordinality_of_unit),
            ("isDate:inSameDayAsDate:", is_same_day),
            ("startOfDayForDate:", start_of_day),
        ],
    },
    ClassTemplate {
        name: "NSDateComponents",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", comps_init),
            ("year", year),
            ("setYear:", set_year),
            ("month", month),
            ("setMonth:", set_month),
            ("day", day),
            ("setDay:", set_day),
            ("hour", hour),
            ("setHour:", set_hour),
            ("minute", minute),
            ("setMinute:", set_minute),
            ("second", second),
            ("setSecond:", set_second),
            ("weekday", weekday),
            ("setWeekday:", set_weekday),
            ("era", era),
            ("setEra:", set_era),
            ("week", week),
            ("setWeek:", set_week),
            ("weekdayOrdinal", weekday_ordinal),
            ("setWeekdayOrdinal:", set_weekday_ordinal),
            ("nanosecond", nanosecond),
            ("setNanosecond:", set_nanosecond),
            ("weekOfMonth", week_of_month),
            ("setWeekOfMonth:", set_week_of_month),
            ("weekOfYear", week_of_year_comp),
            ("setWeekOfYear:", set_week_of_year_comp),
        ],
    },
    ClassTemplate {
        name: "NSFormatter",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "NSNumberFormatter",
        superclass: Some("NSFormatter"),
        class_methods: &[("setDefaultFormatterBehavior:", set_default_formatter_behavior), ("defaultFormatterBehavior", default_formatter_behavior), ("localizedStringFromNumber:numberStyle:", localized_string_from_number)],
        instance_methods: &[
            ("init", formatter_init),
            ("setFormatterBehavior:", set_formatter_behavior),
            ("roundingMode", get_rounding_mode),
            ("setRoundingMode:", set_rounding_mode),
            ("formatterBehavior", formatter_behavior),
            ("setNumberStyle:", set_number_style),
            ("setPositiveFormat:", set_positive_format),
            ("setNegativeFormat:", set_negative_format),
            ("setPaddingPosition:", set_padding_position),
            ("setPaddingCharacter:", set_padding_character),
            ("setFormatWidth:", set_format_width),
            ("setMaximumFractionDigits:", set_max_fraction),
            ("setMinimumFractionDigits:", set_min_fraction),
            ("setUsesGroupingSeparator:", set_uses_grouping),
            ("setCurrencyCode:", set_currency_code),
            ("setCurrencySymbol:", set_currency_symbol),
            ("positiveFormat", get_positive_format),
            ("internationalCurrencySymbol", get_international_currency_symbol),
            ("setInternationalCurrencySymbol:", set_international_currency_symbol),
            ("groupingSeparator", get_grouping_separator),
            ("setGroupingSeparator:", set_grouping_separator),
            ("groupingSize", get_grouping_size),
            ("setGroupingSize:", set_grouping_size),
            ("alwaysShowsDecimalSeparator", get_always_shows_decimal),
            ("setAlwaysShowsDecimalSeparator:", set_always_shows_decimal),
            ("decimalSeparator", get_decimal_separator),
            ("setDecimalSeparator:", set_decimal_separator),
            ("positivePrefix", get_positive_prefix),
            ("setPositivePrefix:", set_positive_prefix),
            ("positiveSuffix", get_positive_suffix),
            ("setPositiveSuffix:", set_positive_suffix),
            ("negativePrefix", get_negative_prefix),
            ("setNegativePrefix:", set_negative_prefix),
            ("negativeSuffix", get_negative_suffix),
            ("setNegativeSuffix:", set_negative_suffix),
            ("zeroSymbol", get_zero_symbol),
            ("setZeroSymbol:", set_zero_symbol),
            ("setLocale:", set_locale),
            ("stringFromNumber:", string_from_number),
            ("stringForObjectValue:", string_for_object_value),
            ("numberFromString:", number_from_string),
        ],
    },
];

fn locale_with_identifier(m: &mut Machine) {
    let (cls, _sel, ident): (Class, Sel, Id) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "initWithLocaleIdentifier:", &[ident]);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "NSLocale", class_methods: &[("localeWithLocaleIdentifier:", locale_with_identifier)], instance_methods: &[] },
];

#[cfg(test)]
mod tests {
    use super::{format_number, positive_format, FormatterData, ISO_COUNTRY_CODES};

    #[test]
    fn iso_country_codes_are_the_sorted_unique_alpha2_list() {
        assert_eq!(ISO_COUNTRY_CODES.len(), 249);
        assert!(ISO_COUNTRY_CODES.windows(2).all(|w| w[0] < w[1]));
        assert!(ISO_COUNTRY_CODES.iter().all(|c| c.len() == 2 && c.chars().all(|x| x.is_ascii_uppercase())));
    }

    fn decimal() -> FormatterData {
        FormatterData {
            style: 1,
            min_fraction: 0,
            max_fraction: 3,
            currency_code: "USD".into(),
            currency_symbol: None,
            uses_grouping: true,
            behavior: 1040,
            min_integer: 1,
            positive: None,
            negative: None,
            padding: None,
            grouping_separator: None,
            grouping_size: None,
            always_decimal: false,
            international_symbol: None,
            zero_symbol: None,
            rounding: 4,
            decimal_separator: None,
        }
    }

    #[test]
    fn custom_decimal_separator_and_prefixes() {
        let mut b = crate::testbench::Bench::new();
        let f = b.class_msg("NSNumberFormatter", "new", &[]);
        b.msg(f, "setNumberStyle:", &[1]);
        let comma = b.string(",");
        let dot = b.string(".");
        b.msg(f, "setDecimalSeparator:", &[comma]);
        b.msg(f, "setGroupingSeparator:", &[dot]);
        let plus = b.string("+");
        b.msg(f, "setPositivePrefix:", &[plus]);
        let n = b.class_msg("NSNumber", "numberWithDouble:", &[0, 0x40934a00]);
        let s = b.msg(f, "stringFromNumber:", &[n]);
        assert_eq!(b.string_of(s).as_deref(), Some("+1.234,5"));
        let p = b.msg(f, "positivePrefix", &[]);
        assert_eq!(b.string_of(p).as_deref(), Some("+"));
        let neg = b.msg(f, "negativePrefix", &[]);
        assert_eq!(b.string_of(neg).as_deref(), Some("-+"));
        let sep = b.msg(f, "decimalSeparator", &[]);
        assert_eq!(b.string_of(sep).as_deref(), Some(","));
        let text = b.string("2.500,25");
        let parsed = b.msg(f, "numberFromString:", &[text]);
        assert_eq!(super::super::number::number_of(&mut b.m, parsed).map(|v| v.as_f64()), Some(2500.25));
    }

    #[test]
    fn rounding_modes_work_on_the_shortest_decimal_form() {
        use super::round_decimal;
        assert_eq!(round_decimal(2.675, 2, 4, false), "2.68");
        assert_eq!(round_decimal(2.665, 2, 4, false), "2.66");
        assert_eq!(round_decimal(2.665, 2, 6, false), "2.67");
        assert_eq!(round_decimal(2.665, 2, 5, false), "2.66");
        assert_eq!(round_decimal(2.661, 2, 0, false), "2.67");
        assert_eq!(round_decimal(2.661, 2, 0, true), "2.66");
        assert_eq!(round_decimal(2.669, 2, 1, false), "2.66");
        assert_eq!(round_decimal(2.661, 2, 3, false), "2.67");
        assert_eq!(round_decimal(2.669, 2, 2, false), "2.66");
        assert_eq!(round_decimal(9.995, 2, 6, false), "10.00");
        assert_eq!(round_decimal(0.5, 0, 4, false), "0");
        assert_eq!(round_decimal(1.5, 0, 4, false), "2");
        assert_eq!(round_decimal(3.0, 2, 4, false), "3.00");
        let mut d = decimal();
        d.max_fraction = 0;
        d.rounding = 1;
        assert_eq!(format_number(&d, 7.9), "7");
    }

    #[test]
    fn calendar_units_and_ordinality() {
        use super::{days_from_civil, ordinality, unit_bounds};
        let secs = days_from_civil(2024, 3, 13) * 86400 + 15 * 3600 + 30 * 60 + 5;
        assert_eq!(unit_bounds(16, secs, 1), Some((days_from_civil(2024, 3, 13) * 86400, 86400)));
        assert_eq!(unit_bounds(8, secs, 1), Some((days_from_civil(2024, 3, 1) * 86400, 31 * 86400)));
        assert_eq!(unit_bounds(4, secs, 1), Some((days_from_civil(2024, 1, 1) * 86400, 366 * 86400)));
        assert_eq!(unit_bounds(8192, secs, 1), Some((days_from_civil(2024, 3, 10) * 86400, 7 * 86400)));
        assert_eq!(unit_bounds(8192, secs, 2), Some((days_from_civil(2024, 3, 11) * 86400, 7 * 86400)));
        assert_eq!(ordinality(16, 8, secs, 1), Some(13));
        assert_eq!(ordinality(16, 4, secs, 1), Some(31 + 29 + 13));
        assert_eq!(ordinality(512, 8192, secs, 1), Some(4));
        assert_eq!(ordinality(512, 8192, secs, 2), Some(3));
        assert_eq!(ordinality(32, 16, secs, 1), Some(16));
        assert_eq!(ordinality(4096, 8, secs, 1), Some(3));
        assert_eq!(ordinality(8192, 4, secs, 1), Some(11));
        assert_eq!(ordinality(8, 4, secs, 1), Some(3));
    }

    #[test]
    fn grouping_separator_and_size() {
        let mut d = decimal();
        assert_eq!(format_number(&d, 1234567.5), "1,234,567.5");
        assert_eq!(positive_format(&d), "#,##0.###");
        d.grouping_separator = Some(" ".into());
        d.grouping_size = Some(2);
        assert_eq!(format_number(&d, -1234567.0), "-1 23 45 67");
        assert_eq!(positive_format(&d), "#,#0.###");
        d.grouping_size = Some(0);
        assert_eq!(format_number(&d, 1234567.0), "1234567");
    }

    #[test]
    fn decimal_separator_and_zero_symbol() {
        let mut d = decimal();
        d.max_fraction = 0;
        d.always_decimal = true;
        assert_eq!(format_number(&d, 12.0), "12.");
        assert_eq!(positive_format(&d), "#,##0.");
        d.zero_symbol = Some("none".into());
        assert_eq!(format_number(&d, 0.0), "none");
        assert_eq!(format_number(&d, 3.0), "3.");
        d.style = 2;
        d.min_fraction = 2;
        d.max_fraction = 2;
        d.always_decimal = false;
        assert_eq!(positive_format(&d), "\u{a4}#,##0.00");
    }
}
