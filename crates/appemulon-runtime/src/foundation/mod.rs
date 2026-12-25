pub mod array;
pub mod bundle;
pub mod calendar;
pub mod cache;
pub mod metadata;
pub mod archiver;
pub mod charset;
pub mod coredata;
pub mod coredata_keys;
pub mod coredata_migration;
pub mod coredata_relationship;
pub mod coder;
pub mod data;
pub mod date;
pub mod defaults;
pub mod dictionary;
pub mod enumerator;
pub mod error;
pub mod exception;
pub mod expression;
pub mod extension;
pub mod fileman;
pub mod indexset;
pub mod textenc;
pub mod timer;
pub mod urlparts;
pub mod urlresponse;
pub mod filecoord;
pub mod fetched;
pub mod momodel;
pub mod invocation;
pub mod scanner;
pub mod urlcache;
pub mod urlsession;
pub mod urlstream;
pub mod undo;
pub mod urlauth;
pub mod formatter;
pub mod kvo;
pub mod locale;
pub mod lock;
pub mod notification;
pub mod number;
pub mod object;
pub mod plist;
pub mod predicate;
pub mod runloop;
pub mod set;
pub mod sort;
pub mod string;
pub mod string_locale;
pub mod thread;
pub mod io;
pub mod kvc;
pub mod linguistic;
pub mod naturaldate;
pub mod orderedset;
pub mod json;
pub mod regex;
pub mod detector;
pub mod tables;
pub mod attributed;
pub mod urlprotocol;
pub mod netobj;
pub mod ops;
pub mod progress;
pub mod fileversion;
pub mod timezone;
pub mod url;
pub mod urlcomponents;
pub mod util;
pub mod value;
pub mod xmlparser;

use crate::abi::VaList;
use crate::frameworks::DataFn;
use crate::objc::{self, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(default)]
    pub next_object_id: u32,
    pub unarchiver_classes: HashMap<String, objc::Class>,
    pub shared_url_session: Id,
    pub default_formatter_behavior: u32,
    pub urlprotocol: urlprotocol::State,
    pub ops: ops::State,
    pub netobj: netobj::State,
    pub io: io::State,
    pub uncaught_handler: GuestPtr,
    pub interned: HashMap<String, Id>,
    #[serde(default)]
    pub small_numbers: HashMap<(bool, i64), Id>,
    pub deferred_free: Vec<GuestPtr>,
    pub pool_objects: std::collections::HashMap<u32, Vec<Id>>,
    pub observers: Vec<kvo::Observer>,
    #[serde(default)]
    pub kvo: kvo::State,
    pub performs: Vec<runloop::Perform>,
    pub perform_seq: u64,
    pub performs_running: Vec<u64>,
    pub pending_waits: HashMap<(u32, Id, Sel), u64>,
    pub runloop_deadlines: HashMap<u32, f64>,
    pub runloop_frames: HashMap<u32, Vec<runloop::RunFrame>>,
    pub runloop_continue: GuestPtr,
    pub invoke_frames: Vec<invocation::InvokeFrame>,
    pub invoke_return: GuestPtr,
    pub merge_policies: HashMap<u32, Id>,
    #[serde(default)]
    pub core_data_accessors: Option<[GuestPtr; 6]>,
    pub thread_runloops: HashMap<u32, Id>,
    pub url_resources: HashMap<(String, String), Id>,
    pub bundles: HashMap<String, Id>,
    pub timers: Vec<Id>,
    pub main_queue: Vec<runloop::MainWork>,
    pub main_enqueued: u64,
    pub main_executed: u64,
    pub main_runloop: Id,
    pub nsthread_entry: GuestPtr,
    pub nsthread_done: GuestPtr,
    pub main_bundle: Id,
    pub info_dictionary: Id,
    pub file_manager: Id,
    pub defaults: Id,
    pub defaults_store: Id,
    pub kvs_store: Id,
    pub preference_domains: HashMap<String, Id>,
    pub defaults_registered: Id,
    pub defaults_global: Id,
    pub notification_center: Id,
    pub notification_observers: Vec<notification::ObserverEntry>,
    #[serde(default)]
    pub notification_queues: HashMap<u32, Id>,
    pub locale: Id,
    #[serde(default)]
    pub string_encodings: GuestPtr,
    pub current_activity: Id,
    pub predefined_charsets: HashMap<u32, Id>,
    #[serde(skip)]
    pub strings_tables: HashMap<(String, String), Option<std::rc::Rc<::plist::Dictionary>>>,
    pub null_object: Id,
    pub assertion_handler: Id,
    pub cookie_storage: Id,
    pub system_time_zone: Id,
    pub default_time_zone: Id,
    pub sync: lock::SyncState,
    pub url_cache: Id,
    pub file_presenters: Vec<Id>,
    pub fetched_controllers: Vec<Id>,
    #[serde(default)]
    pub progress_current: HashMap<u32, Vec<progress::Current>>,
    #[serde(default)]
    pub data_deallocators: HashMap<Id, GuestPtr>,
    #[serde(default)]
    pub undo_event_groups: Vec<(u32, Id)>,
}

pub fn log_line(m: &mut Machine, s: &str) {
    let name = m.bundle.executable_name().to_string();
    let line = format!("{name}[4242] {s}\n");
    crate::libc::write_stderr(line.as_bytes());
    crate::libc::asl::record(m, s);
}

fn ns_log(m: &mut Machine) {
    let (fmt, mut va): (Id, VaList) = m.args();
    let s = string::format_objc(m, fmt, &mut va);
    log_line(m, &s);
}

fn ns_logv(m: &mut Machine) {
    let (fmt, ap): (Id, GuestPtr) = m.args();
    let mut va = VaList::from_pointer(ap);
    let s = string::format_objc(m, fmt, &mut va);
    log_line(m, &s);
}

fn ns_string_from_class(m: &mut Machine) {
    let (cls,): (u32,) = m.args();
    let r = if cls == 0 {
        NIL
    } else {
        let n = m.objc.class_name(cls).to_string();
        string::new_autoreleased(m, &n)
    };
    m.ret_u32(r);
}

fn ns_string_from_selector(m: &mut Machine) {
    let (s,): (Sel,) = m.args();
    let r = if s == 0 {
        NIL
    } else {
        let n = objc::sel_name(m, s);
        string::new_autoreleased(m, &n)
    };
    m.ret_u32(r);
}

fn ns_selector_from_string(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = if s == NIL {
        0
    } else {
        let n = string::to_rust(m, s);
        objc::sel(m, &n)
    };
    m.ret_u32(r);
}

pub fn class_in_app(m: &Machine, cls: u32) -> bool {
    crate::dyld::image_containing(m, cls).is_some()
}

pub fn class_for_name(m: &Machine, n: &str) -> u32 {
    let cls = m.objc.class_named(n).unwrap_or(0);
    if cls != 0 && !class_in_app(m, cls) && crate::dyld::absent_on_ios5(m, n) {
        0
    } else {
        cls
    }
}

fn ns_protocol_from_string(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = if s == NIL {
        0
    } else {
        let n = string::to_rust(m, s);
        m.objc.protocols.get(&n).copied().unwrap_or(0)
    };
    m.ret_u32(r);
}

fn ns_class_from_string(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = if s == NIL {
        0
    } else {
        let n = string::to_rust(m, s);
        class_for_name(m, &n)
    };
    m.ret_u32(r);
}

pub fn search_path(m: &Machine, dir: u32) -> Option<String> {
    let home = m.fs.guest_home().to_string();
    Some(match dir {
        9 => format!("{home}/Documents"),
        5 => format!("{home}/Library"),
        13 => format!("{home}/Library/Caches"),
        14 => format!("{home}/Library/Application Support"),
        1 => format!("{home}/Applications"),
        _ => return None,
    })
}

fn ns_search_path(m: &mut Machine) {
    let (dir, _mask, expand): (u32, u32, bool) = m.args();
    let mut items = Vec::new();
    if let Some(p) = search_path(m, dir) {
        if dir == 14 {
            if let Some(hp) = m.fs.resolve(&p) {
                let _ = std::fs::create_dir_all(hp.host);
            }
        }
        let p = if expand {
            p
        } else {
            p.replacen(m.fs.guest_home(), "~", 1)
        };
        items.push(string::new_autoreleased(m, &p));
    }
    let r = array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn ns_allocate_memory_pages(m: &mut Machine) {
    let (bytes,): (u32,) = m.args();
    let size = bytes.max(1).next_multiple_of(0x1000);
    let p = crate::libc::stdlib::guest_alloc(m, size);
    m.mem_mut().fill(p, 0, size);
    m.ret_u32(p);
}

fn ns_deallocate_memory_pages(m: &mut Machine) {
    let (p, _bytes): (GuestPtr, u32) = m.args();
    crate::libc::stdlib::release_block(m, p, "NSDeallocateMemoryPages");
}

fn ns_home_directory(m: &mut Machine) {
    let h = m.fs.guest_home().to_string();
    let r = string::new_autoreleased(m, &h);
    m.ret_u32(r);
}

fn ns_temporary_directory(m: &mut Machine) {
    let h = format!("{}/tmp/", m.fs.guest_home());
    let r = string::new_autoreleased(m, &h);
    m.ret_u32(r);
}

fn ns_set_uncaught_exception_handler(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    m.fw.foundation.uncaught_handler = f;
}

fn ns_get_uncaught_exception_handler(m: &mut Machine) {
    let r = m.fw.foundation.uncaught_handler;
    m.ret_u32(r);
}

fn fmt_f(v: f32) -> String {
    number::format_g(v as f64, 6)
}

fn ns_string_from_cgpoint(m: &mut Machine) {
    let (x, y): (f32, f32) = m.args();
    let r = string::new_autoreleased(m, &format!("{{{}, {}}}", fmt_f(x), fmt_f(y)));
    m.ret_u32(r);
}

fn ns_string_from_cgrect(m: &mut Machine) {
    let (x, y, w, h): (f32, f32, f32, f32) = m.args();
    let r = string::new_autoreleased(
        m,
        &format!("{{{{{}, {}}}, {{{}, {}}}}}", fmt_f(x), fmt_f(y), fmt_f(w), fmt_f(h)),
    );
    m.ret_u32(r);
}

fn ns_string_from_range(m: &mut Machine) {
    let (loc, len): (u32, u32) = m.args();
    let r = string::new_autoreleased(m, &format!("{{{loc}, {len}}}"));
    m.ret_u32(r);
}

fn ns_range_from_string(m: &mut Machine) {
    let (dest, s): (GuestPtr, crate::objc::Id) = m.args();
    let text = string::to_rust(m, s);
    let mut nums = text.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).map(|p| p.parse::<u64>().unwrap_or(u64::MAX).min(u32::MAX as u64) as u32);
    let loc = nums.next().unwrap_or(0);
    let len = nums.next().unwrap_or(0);
    write_range(m, dest, loc, len);
}

fn write_range(m: &mut Machine, dest: GuestPtr, loc: u32, len: u32) {
    m.mem_mut().write_u32(dest, loc);
    m.mem_mut().write_u32(dest + 4, len);
}

fn ns_union_range(m: &mut Machine) {
    let (dest, (l1, n1, l2, n2)): (GuestPtr, (u32, u32, u32, u32)) = m.args_stret();
    let start = l1.min(l2);
    let end = l1.wrapping_add(n1).max(l2.wrapping_add(n2));
    write_range(m, dest, start, end.wrapping_sub(start));
}

fn ns_intersection_range(m: &mut Machine) {
    let (dest, (l1, n1, l2, n2)): (GuestPtr, (u32, u32, u32, u32)) = m.args_stret();
    let start = l1.max(l2);
    let end = l1.wrapping_add(n1).min(l2.wrapping_add(n2));
    if end < start {
        write_range(m, dest, 0, 0);
    } else {
        write_range(m, dest, start, end - start);
    }
}

fn ns_decimal_string(m: &mut Machine) {
    let (d, locale): (GuestPtr, Id) = m.args();
    let head = m.mem().read_u32(d);
    let exponent = (head & 0xff) as u8 as i8 as i32;
    let length = (head >> 8) & 0xf;
    let negative = (head >> 12) & 1 != 0;
    let mut mantissa: u128 = 0;
    for i in (0..length.min(8)).rev() {
        mantissa = (mantissa << 16) | m.mem().read_u16(d + 4 + i * 2) as u128;
    }
    let sep = if locale == NIL {
        ".".to_string()
    } else {
        let key = string::get_or_constant(m, if objc::is_kind_of(m, locale, "NSDictionary") { "NSDecimalSeparator" } else { "locale:decimalSeparator" });
        let v = objc::msg(m, locale, "objectForKey:", &[key]);
        if v == NIL { ".".to_string() } else { string::to_rust(m, v) }
    };
    let text = if length == 0 && negative {
        "NaN".to_string()
    } else {
        let digits = mantissa.to_string();
        let body = if exponent >= 0 || mantissa == 0 {
            if mantissa == 0 { "0".to_string() } else { format!("{digits}{}", "0".repeat(exponent.max(0) as usize)) }
        } else {
            let frac = (-exponent) as usize;
            let padded = if digits.len() <= frac { format!("{}{digits}", "0".repeat(frac + 1 - digits.len())) } else { digits };
            let (int, rest) = padded.split_at(padded.len() - frac);
            let rest = rest.trim_end_matches('0');
            if rest.is_empty() { int.to_string() } else { format!("{int}{sep}{rest}") }
        };
        if negative && mantissa != 0 { format!("-{body}") } else { body }
    };
    let r = string::new_autoreleased(m, &text);
    m.ret_u32(r);
}

fn parse_floats(s: &str) -> Vec<f32> {
    s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' || c == '+'))
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse::<f32>().ok())
        .collect()
}

fn ns_string_from_edge_insets(m: &mut Machine) {
    let (t, l, b, r): (f32, f32, f32, f32) = m.args();
    let s = string::new_autoreleased(m, &format!("{{{}, {}, {}, {}}}", fmt_f(t), fmt_f(l), fmt_f(b), fmt_f(r)));
    m.ret_u32(s);
}

fn edge_insets_from_string(m: &mut Machine) {
    let (dest, (s,)): (GuestPtr, (Id,)) = m.args_stret();
    let t = if s == NIL { String::new() } else { string::to_rust(m, s) };
    let v = parse_floats(&t);
    for i in 0..4 {
        m.mem_mut().write_f32(dest + i * 4, v.get(i as usize).copied().unwrap_or(0.0));
    }
}

fn cgpoint_from_string(m: &mut Machine) {
    let (dest, (s,)): (GuestPtr, (Id,)) = m.args_stret();
    let t = string::to_rust(m, s);
    let v = parse_floats(&t);
    m.mem_mut().write_f32(dest, v.first().copied().unwrap_or(0.0));
    m.mem_mut().write_f32(dest + 4, v.get(1).copied().unwrap_or(0.0));
}

fn cgrect_from_string(m: &mut Machine) {
    let (dest, (s,)): (GuestPtr, (Id,)) = m.args_stret();
    let t = string::to_rust(m, s);
    let v = parse_floats(&t);
    for i in 0..4 {
        m.mem_mut().write_f32(dest + i * 4, v.get(i as usize).copied().unwrap_or(0.0));
    }
}

fn ns_get_size_and_alignment(m: &mut Machine) {
    let (ty, size, align): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let t = m.mem().cstr_bytes(ty).to_vec();
    let mut i = 0;
    let (s, a) = value::parse_type(&t, &mut i);
    if size != 0 {
        m.mem_mut().write_u32(size, s);
    }
    if align != 0 {
        m.mem_mut().write_u32(align, a);
    }
    m.ret_u32(ty + i as u32);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_NSLog", ns_log),
    ("_NSLogv", ns_logv),
    ("_NSStringFromClass", ns_string_from_class),
    ("_NSStringFromSelector", ns_string_from_selector),
    ("_NSSelectorFromString", ns_selector_from_string),
    ("_NSClassFromString", ns_class_from_string),
    ("_NSProtocolFromString", ns_protocol_from_string),
    ("_NSSearchPathForDirectoriesInDomains", ns_search_path),
    ("_NSHomeDirectory", ns_home_directory),
    ("_NSAllocateMemoryPages", ns_allocate_memory_pages),
    ("_NSDeallocateMemoryPages", ns_deallocate_memory_pages),
    ("_NSTemporaryDirectory", ns_temporary_directory),
    ("_NSSetUncaughtExceptionHandler", ns_set_uncaught_exception_handler),
    ("_NSGetUncaughtExceptionHandler", ns_get_uncaught_exception_handler),
    ("_NSStringFromCGPoint", ns_string_from_cgpoint),
    ("_NSStringFromCGSize", ns_string_from_cgpoint),
    ("_NSStringFromCGRect", ns_string_from_cgrect),
    ("_NSStringFromRange", ns_string_from_range),
    ("_NSRangeFromString", ns_range_from_string),
    ("_NSUnionRange", ns_union_range),
    ("_NSDecimalString", ns_decimal_string),
    ("_NSIntersectionRange", ns_intersection_range),
    ("_CGPointFromString", cgpoint_from_string),
    ("_NSStringFromUIEdgeInsets", ns_string_from_edge_insets),
    ("_UIEdgeInsetsFromString", edge_insets_from_string),
    ("_CGSizeFromString", cgpoint_from_string),
    ("_CGRectFromString", cgrect_from_string),
    ("_NSGetSizeAndAlignment", ns_get_size_and_alignment),
];

fn string_constant(m: &mut Machine, value: &str) -> GuestPtr {
    let s = string::get_or_constant(m, value);
    let cell = m.alloc_static(4);
    m.mem_mut().write_u32(cell, s);
    cell
}

macro_rules! string_symbols {
    ($($fname:ident => $value:expr),* $(,)?) => {
        $(fn $fname(m: &mut Machine) -> GuestPtr { string_constant(m, $value) })*
    };
}

string_symbols! {
    default_run_loop_mode => "kCFRunLoopDefaultMode",
    run_loop_common_modes => "kCFRunLoopCommonModes",
    gregorian_calendar => "gregorian",
    ubiquitous_kvs_changed => "NSUbiquitousKeyValueStoreDidChangeExternallyNotification",
    buddhist_calendar => "buddhist",
    chinese_calendar => "chinese",
    hebrew_calendar => "hebrew",
    iso8601_calendar => "iso8601",
    indian_calendar => "indian",
    islamic_calendar => "islamic",
    islamic_civil_calendar => "islamic-civil",
    japanese_calendar => "japanese",
    persian_calendar => "persian",
    roc_calendar => "roc",
    ubiquitous_kvs_reason => "NSUbiquitousKeyValueStoreChangeReasonKey",
    ubiquitous_kvs_keys => "NSUbiquitousKeyValueStoreChangedKeysKey",
    internal_inconsistency => "NSInternalInconsistencyException",
    invalid_argument => "NSInvalidArgumentException",
    range_exception => "NSRangeException",
    generic_exception => "NSGenericException",
    kvo_prior => "notificationIsPrior",
    kvo_new => "new",
    kvo_old => "old",
    kvo_kind => "kind",
    locale_country => "kCFLocaleCountryCodeKey",
    locale_script => "kCFLocaleScriptCodeKey",
    recovery_attempter => "NSRecoveryAttempter",
    locale_language => "kCFLocaleLanguageCodeKey",
    locale_currency => "locale:currencyCode",
    locale_grouping => "grouping",
    locale_decimal => "decimal",
    locale_currency_symbol => "currencySymbol",
    locale_metric => "kCFLocaleUsesMetricSystemKey",
    localized_description => "NSLocalizedDescription",
    underlying_error => "NSUnderlyingError",
    url_error_domain => "NSURLErrorDomain",
    cocoa_error_domain => "NSCocoaErrorDomain",
    file_size => "NSFileSize",
    file_append_only => "NSFileAppendOnly",
    file_busy => "NSFileBusy",
    file_device_identifier => "NSFileDeviceIdentifier",
    file_extension_hidden => "NSFileExtensionHidden",
    file_group_owner_name => "NSFileGroupOwnerAccountName",
    file_hfs_creator => "NSFileHFSCreatorCode",
    file_hfs_type => "NSFileHFSTypeCode",
    file_immutable => "NSFileImmutable",
    file_owner_name => "NSFileOwnerAccountName",
    file_reference_count => "NSFileReferenceCount",
    file_system_file_number => "NSFileSystemFileNumber",
    file_system_number => "NSFileSystemNumber",
    file_system_nodes => "NSFileSystemNodes",
    file_system_free_nodes => "NSFileSystemFreeNodes",
    file_owner_id => "NSFileOwnerAccountID",
    file_group_owner_id => "NSFileGroupOwnerAccountID",
    file_type => "NSFileType",
    file_type_directory => "NSFileTypeDirectory",
    file_type_regular => "NSFileTypeRegular",
    file_type_symlink => "NSFileTypeSymbolicLink",
    file_modification_date => "NSFileModificationDate",
    file_protection_key => "NSFileProtectionKey",
    file_protection_none => "NSFileProtectionNone",
    file_protection_complete => "NSFileProtectionComplete",
    file_protection_unless_open => "NSFileProtectionCompleteUnlessOpen",
    file_protection_until_auth => "NSFileProtectionCompleteUntilFirstUserAuthentication",
    failure_reason => "NSLocalizedFailureReason",
    recovery_suggestion => "NSLocalizedRecoverySuggestion",
    osstatus_domain => "NSOSStatusErrorDomain",
    posix_domain => "NSPOSIXErrorDomain",
    mach_domain => "NSMachErrorDomain",
    file_path_error => "NSFilePath",
    gk_error_domain => "GKErrorDomain",
    sk_error_domain => "SKErrorDomain",
    url_localized_type_description => "NSURLLocalizedTypeDescriptionKey",
    shadow_attribute => "NSShadow",
    stroke_color_attribute => "NSStrokeColor",
    link_attribute => "NSLink",
    detailed_errors => "NSDetailedErrors",
    parse_error_exception => "NSParseErrorException",
    calendar_identifier_gregorian => "gregorian",
    keyed_archive_root => "root",
    recovery_options => "NSLocalizedRecoveryOptions",
    url_ubiquitous_downloaded => "NSURLUbiquitousItemIsDownloadedKey",
    power_state_changed => "NSProcessInfoPowerStateDidChangeNotification",
}

fn constant_string_class_ref(m: &mut Machine) -> GuestPtr {
    string::constant_string_class(m)
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_NSDefaultRunLoopMode", default_run_loop_mode),
    ("_NSRunLoopCommonModes", run_loop_common_modes),
    ("_NSGregorianCalendar", gregorian_calendar),
    ("_NSBuddhistCalendar", buddhist_calendar),
    ("_NSChineseCalendar", chinese_calendar),
    ("_NSHebrewCalendar", hebrew_calendar),
    ("_NSISO8601Calendar", iso8601_calendar),
    ("_NSIndianCalendar", indian_calendar),
    ("_NSIslamicCalendar", islamic_calendar),
    ("_NSIslamicCivilCalendar", islamic_civil_calendar),
    ("_NSJapaneseCalendar", japanese_calendar),
    ("_NSPersianCalendar", persian_calendar),
    ("_NSRepublicOfChinaCalendar", roc_calendar),
    ("_NSUbiquitousKeyValueStoreDidChangeExternallyNotification", ubiquitous_kvs_changed),
    ("_NSUbiquitousKeyValueStoreChangeReasonKey", ubiquitous_kvs_reason),
    ("_NSUbiquitousKeyValueStoreChangedKeysKey", ubiquitous_kvs_keys),
    ("_NSInternalInconsistencyException", internal_inconsistency),
    ("_NSInvalidArgumentException", invalid_argument),
    ("_NSRangeException", range_exception),
    ("_NSGenericException", generic_exception),
    ("_NSKeyValueChangeNotificationIsPriorKey", kvo_prior),
    ("_NSKeyValueChangeNewKey", kvo_new),
    ("_NSKeyValueChangeOldKey", kvo_old),
    ("_NSKeyValueChangeKindKey", kvo_kind),
    ("_NSLocaleCountryCode", locale_country),
    ("_NSLocaleScriptCode", locale_script),
    ("_NSRecoveryAttempterErrorKey", recovery_attempter),
    ("_NSLocaleLanguageCode", locale_language),
    ("_NSLocaleCurrencyCode", locale_currency),
    ("_NSLocaleGroupingSeparator", locale_grouping),
    ("_NSLocaleDecimalSeparator", locale_decimal),
    ("_NSLocaleCurrencySymbol", locale_currency_symbol),
    ("_NSLocaleUsesMetricSystem", locale_metric),
    ("_NSLocalizedDescriptionKey", localized_description),
    ("_NSUnderlyingErrorKey", underlying_error),
    ("_NSURLErrorDomain", url_error_domain),
    ("_NSCocoaErrorDomain", cocoa_error_domain),
    ("_NSFileSize", file_size),
    ("_NSFileAppendOnly", file_append_only),
    ("_NSFileBusy", file_busy),
    ("_NSFileDeviceIdentifier", file_device_identifier),
    ("_NSFileExtensionHidden", file_extension_hidden),
    ("_NSFileGroupOwnerAccountName", file_group_owner_name),
    ("_NSFileHFSCreatorCode", file_hfs_creator),
    ("_NSFileHFSTypeCode", file_hfs_type),
    ("_NSFileImmutable", file_immutable),
    ("_NSFileOwnerAccountName", file_owner_name),
    ("_NSFileReferenceCount", file_reference_count),
    ("_NSFileSystemFileNumber", file_system_file_number),
    ("_NSFileSystemNumber", file_system_number),
    ("_NSFileSystemNodes", file_system_nodes),
    ("_NSFileSystemFreeNodes", file_system_free_nodes),
    ("_NSFileOwnerAccountID", file_owner_id),
    ("_NSFileGroupOwnerAccountID", file_group_owner_id),
    ("_NSFileType", file_type),
    ("_NSFileTypeDirectory", file_type_directory),
    ("_NSFileTypeRegular", file_type_regular),
    ("_NSFileTypeSymbolicLink", file_type_symlink),
    ("_NSFileModificationDate", file_modification_date),
    ("_NSFileProtectionKey", file_protection_key),
    ("_NSFileProtectionNone", file_protection_none),
    ("_NSFileProtectionComplete", file_protection_complete),
    ("_NSFileProtectionCompleteUnlessOpen", file_protection_unless_open),
    ("_NSFileProtectionCompleteUntilFirstUserAuthentication", file_protection_until_auth),
    ("_NSLocalizedFailureReasonErrorKey", failure_reason),
    ("_NSLocalizedRecoverySuggestionErrorKey", recovery_suggestion),
    ("_NSOSStatusErrorDomain", osstatus_domain),
    ("_NSPOSIXErrorDomain", posix_domain),
    ("_NSMachErrorDomain", mach_domain),
    ("_NSFilePathErrorKey", file_path_error),
    ("_GKErrorDomain", gk_error_domain),
    ("_SKErrorDomain", sk_error_domain),
    ("_NSURLLocalizedTypeDescriptionKey", url_localized_type_description),
    ("_NSShadowAttributeName", shadow_attribute),
    ("_NSStrokeColorAttributeName", stroke_color_attribute),
    ("_NSLinkAttributeName", link_attribute),
    ("_NSDetailedErrorsKey", detailed_errors),
    ("_NSParseErrorException", parse_error_exception),
    ("_NSCalendarIdentifierGregorian", calendar_identifier_gregorian),
    ("_NSKeyedArchiveRootObjectKey", keyed_archive_root),
    ("_NSLocalizedRecoveryOptionsErrorKey", recovery_options),
    ("_NSURLUbiquitousItemIsDownloadedKey", url_ubiquitous_downloaded),
    ("_NSProcessInfoPowerStateDidChangeNotification", power_state_changed),
    ("___CFConstantStringClassReference", constant_string_class_ref),
];

pub const CLASS_GROUPS: &[&[ClassTemplate]] = &[
    object::CLASSES,
    defaults::KVS_CLASSES,
    coder::CLASSES,
    string::CLASSES,
    array::CLASSES,
    dictionary::CLASSES,
    set::CLASSES,
    number::CLASSES,
    value::CLASSES,
    data::CLASSES,
    enumerator::CLASSES,
    exception::CLASSES,
    error::CLASSES,
    charset::CLASSES,
    plist::CLASSES,
    sort::CLASSES,
    runloop::CLASSES,
    thread::CLASSES,
    date::CLASSES,
    bundle::CLASSES,
    fileman::CLASSES,
    defaults::CLASSES,
    notification::CLASSES,
    locale::CLASSES,
    calendar::CLASSES,
    cache::CLASSES,
    url::CLASSES,
    urlcomponents::CLASSES,
    lock::CLASSES,
    timezone::CLASSES,
    formatter::CLASSES,
    invocation::CLASSES,
    scanner::CLASSES,
    urlcache::CLASSES,
    urlsession::CLASSES,
    urlstream::CLASSES,
    archiver::CLASSES,
    xmlparser::CLASSES,
    predicate::CLASSES,
    expression::CLASSES,
    undo::CLASSES,
    linguistic::CLASSES,
    ops::CLASSES,
    progress::CLASSES,
    fileversion::CLASSES,
    netobj::CLASSES,
    urlauth::CLASSES,
    metadata::CLASSES,
    extension::CLASSES,
    io::CLASSES,
    indexset::CLASSES,
    orderedset::CLASSES,
    json::CLASSES,
    regex::CLASSES,
    detector::CLASSES,
    tables::CLASSES,
    attributed::CLASSES,
    urlprotocol::CLASSES,
    coredata::CLASSES,
    coredata_keys::CLASSES,
    coredata_relationship::CLASSES,
    coredata_migration::CLASSES,
    filecoord::CLASSES,
    fetched::CLASSES,
    kvc::CLASSES,
    kvo::CLASSES,
];
