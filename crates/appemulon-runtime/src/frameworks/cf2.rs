use crate::abi::VaList;
use crate::foundation::number::NumberData;
use crate::foundation::string::{get_or_constant, new_mutable_string, new_string, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, msg, Id, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

fn array_get_count(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    let r = msg(m, a, "count", &[]);
    m.ret_u32(r);
}

fn array_get_value(m: &mut Machine) {
    let (a, i): (Id, u32) = m.args();
    let r = msg(m, a, "objectAtIndex:", &[i]);
    m.ret_u32(r);
}

pub fn callbacks_supported(m: &mut Machine, keys: GuestPtr, values: GuestPtr) -> bool {
    let k = m.fw.cf.dict_key_callbacks;
    let ck = m.fw.cf.copy_string_key_callbacks;
    let v = m.fw.cf.dict_value_callbacks;
    (keys == k || keys == ck) && values == v
}

fn dictionary_create_mutable(m: &mut Machine) {
    let (_alloc, _cap, keys, values): (GuestPtr, i32, GuestPtr, GuestPtr) = m.args();
    if !callbacks_supported(m, keys, values) {
        let r = super::cfdict::create(m, keys, values, &[]);
        m.ret_u32(r);
        return;
    }
    let r = crate::foundation::dictionary::new_mutable_dict(m, &[]);
    m.ret_u32(r);
}

fn dictionary_get_value(m: &mut Machine) {
    let (d, k): (Id, Id) = m.args();
    let r = msg(m, d, "objectForKey:", &[k]);
    m.ret_u32(r);
}

fn dictionary_contains_key(m: &mut Machine) {
    let (d, k): (Id, Id) = m.args();
    let r = msg(m, d, "objectForKey:", &[k]);
    m.ret_bool(r != NIL);
}

fn dictionary_get_value_if_present(m: &mut Machine) {
    let (d, k, out): (Id, Id, GuestPtr) = m.args();
    let r = msg(m, d, "objectForKey:", &[k]);
    if r != NIL && out != 0 {
        m.mem_mut().write_u32(out, r);
    }
    m.ret_bool(r != NIL);
}

fn cf_dictionary_store(m: &mut Machine, d: Id, k: Id, v: Id, add: bool, replace: bool) {
    if !crate::foundation::dictionary::is_host_dictionary(m, d) {
        let present = msg(m, d, "objectForKey:", &[k]) != NIL;
        if (present && add) || (!present && replace) {
            return;
        }
        msg(m, d, "setObject:forKey:", &[v, k]);
        return;
    }
    let present = crate::foundation::dictionary::contains_key(m, d, k);
    if (present && add) || (!present && replace) {
        return;
    }
    crate::foundation::dictionary::set_retaining_key(m, d, k, v);
}

fn dictionary_set_value(m: &mut Machine) {
    let (d, k, v): (Id, Id, Id) = m.args();
    cf_dictionary_store(m, d, k, v, false, false);
}

fn dictionary_add_value(m: &mut Machine) {
    let (d, k, v): (Id, Id, Id) = m.args();
    cf_dictionary_store(m, d, k, v, true, false);
}

fn dictionary_replace_value(m: &mut Machine) {
    let (d, k, v): (Id, Id, Id) = m.args();
    cf_dictionary_store(m, d, k, v, false, true);
}

fn dictionary_remove_all(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    msg(m, d, "removeAllObjects", &[]);
}

fn dictionary_remove_value(m: &mut Machine) {
    let (d, k): (Id, Id) = m.args();
    msg(m, d, "removeObjectForKey:", &[k]);
}

pub fn store_number(m: &mut Machine, v: NumberData, ty: i32, out: GuestPtr) -> bool {
    let f = v.as_f64();
    let i = match v {
        NumberData::Int(i) => i,
        NumberData::UInt(u) => u as i64,
        NumberData::Bool(b) => b as i64,
        _ => f as i64,
    };
    let exact_int = matches!(v, NumberData::Int(_) | NumberData::UInt(_) | NumberData::Bool(_)) || f.fract() == 0.0;
    let mem = m.mem_mut();
    match ty {
        1 | 7 => {
            mem.write_u8(out, i as u8);
            exact_int && i == i as i8 as i64
        }
        2 | 8 => {
            mem.write_u16(out, i as u16);
            exact_int && i == i as i16 as i64
        }
        3 | 9 | 10 | 14 | 15 => {
            mem.write_u32(out, i as u32);
            exact_int && i == i as i32 as i64
        }
        4 | 11 => {
            mem.write_u64(out, i as u64);
            exact_int
        }
        5 | 12 | 16 => {
            mem.write_f32(out, f as f32);
            (f as f32) as f64 == f
        }
        6 | 13 => {
            mem.write_f64(out, f);
            true
        }
        _ => false,
    }
}

fn number_get_value(m: &mut Machine) {
    let (n, ty, out): (Id, i32, GuestPtr) = m.args();
    let Some(v) = crate::foundation::number::number_of(m, n) else {
        m.ret_bool(false);
        return;
    };
    let ok = store_number(m, v, ty, out);
    m.ret_bool(ok);
}

fn notification_center_local(m: &mut Machine) {
    let cls = objc::class_named(m, "NSNotificationCenter");
    let r = msg(m, cls, "defaultCenter", &[]);
    m.ret_u32(r);
}

fn notification_center_add_observer(m: &mut Machine) {
    let (_center, observer, callback, name, object, _behavior): (Id, Id, GuestPtr, Id, Id, i32) = m.args();
    crate::foundation::notification::add_c_observer(m, observer, callback, name, object);
}

fn run_loop_main(m: &mut Machine) {
    let cls = objc::class_named(m, "NSRunLoop");
    let r = msg(m, cls, "mainRunLoop", &[]);
    m.ret_u32(r);
}

fn run_loop_current(m: &mut Machine) {
    let cls = objc::class_named(m, "NSRunLoop");
    let r = msg(m, cls, "currentRunLoop", &[]);
    m.ret_u32(r);
}

fn string_append(m: &mut Machine) {
    let (s, add): (Id, Id) = m.args();
    msg(m, s, "appendString:", &[add]);
}

fn string_append_cstring(m: &mut Machine) {
    let (s, p, enc): (Id, GuestPtr, u32) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    let ns = super::cf3::ns_encoding_of_cf(enc);
    let Some(text) = crate::foundation::string::decode_bytes(&bytes, ns) else {
        m.crash(&format!("CFStringAppendCString with CF encoding {enc:#x} is not implemented"));
    };
    let add = crate::foundation::string::new_autoreleased(m, &text);
    msg(m, s, "appendString:", &[add]);
}

fn string_append_format(m: &mut Machine) {
    let (s, _opts, fmt, mut va): (Id, Id, Id, VaList) = m.args();
    let text = crate::foundation::string::format_objc(m, fmt, &mut va);
    let add = new_string(m, &text);
    msg(m, s, "appendString:", &[add]);
    objc::release(m, add);
}

fn string_create_with_format(m: &mut Machine) {
    let (_alloc, _opts, fmt, mut va): (GuestPtr, Id, Id, VaList) = m.args();
    let text = crate::foundation::string::format_objc(m, fmt, &mut va);
    let r = new_string(m, &text);
    m.ret_u32(r);
}

fn string_compare(m: &mut Machine) {
    let (a, b, opts): (Id, Id, u32) = m.args();
    let r = msg(m, a, "compare:options:", &[b, opts]);
    m.ret_u32(r);
}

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

fn string_get_int_value(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = msg(m, s, "intValue", &[]);
    m.ret_u32(r);
}

fn string_get_character_at_index(m: &mut Machine) {
    let (s, idx): (Id, u32) = m.args();
    let r = msg(m, s, "characterAtIndex:", &[idx]);
    m.ret_u32(r & 0xffff);
}

fn string_compare_with_options(m: &mut Machine) {
    let (a, b, loc, len, opts): (Id, Id, u32, u32, u32) = m.args();
    let r = msg(m, a, "compare:options:range:", &[b, opts, loc, len]);
    m.ret_u32(r);
}

fn string_find(m: &mut Machine) {
    let (dest, s, find, opts): (GuestPtr, Id, Id, u32) = m.args();
    let sel = objc::sel(m, "rangeOfString:options:");
    objc::msg_send_stret(m, dest, s, sel, &[find, opts]);
    if m.mem().read_u32(dest) == i32::MAX as u32 {
        m.mem_mut().write_u32(dest, (-1i32) as u32);
        m.mem_mut().write_u32(dest + 4, 0);
    }
}

fn string_find_and_replace(m: &mut Machine) {
    let (s, find, replacement, loc, len, opts): (Id, Id, Id, u32, u32, u32) = m.args();
    let r = msg(m, s, "replaceOccurrencesOfString:withString:options:range:", &[find, replacement, opts, loc, len]);
    m.ret_u32(r);
}

fn string_create_array_by_separating(m: &mut Machine) {
    let (_alloc, s, sep): (GuestPtr, Id, Id) = m.args();
    let a = msg(m, s, "componentsSeparatedByString:", &[sep]);
    let r = objc::retain(m, a);
    m.ret_u32(r);
}

fn string_create_copy(m: &mut Machine) {
    let (_alloc, s): (GuestPtr, Id) = m.args();
    let r = msg(m, s, "copy", &[]);
    m.ret_u32(r);
}

fn string_create_mutable_copy(m: &mut Machine) {
    let (_alloc, _max, s): (GuestPtr, i32, Id) = m.args();
    let text = if s == NIL { String::new() } else { to_rust(m, s) };
    let r = new_mutable_string(m, &text);
    m.ret_u32(r);
}

fn string_create_with_substring(m: &mut Machine) {
    let (_alloc, s, loc, len): (GuestPtr, Id, u32, u32) = m.args();
    let sub = msg(m, s, "substringWithRange:", &[loc, len]);
    let r = objc::retain(m, sub);
    m.ret_u32(r);
}

fn encode(s: &str, enc: u32) -> Option<Vec<u8>> {
    match enc {
        0x0800_0100 => Some(s.as_bytes().to_vec()),
        0x0600 | 0x0000_0001 => s.chars().map(|c| if (c as u32) < 0x80 { Some(c as u8) } else { None }).collect(),
        0 | 0x0201 | 0x0500 => s.chars().map(|c| if (c as u32) < 0x100 { Some(c as u8) } else { None }).collect(),
        _ => None,
    }
}

fn string_get_cstring(m: &mut Machine) {
    let (s, buf, size, enc): (Id, GuestPtr, i32, u32) = m.args();
    let text = to_rust(m, s);
    let Some(bytes) = encode(&text, enc) else {
        m.ret_bool(false);
        return;
    };
    if size <= 0 || bytes.len() + 1 > size as usize {
        m.ret_bool(false);
        return;
    }
    m.mem_mut().write_cstr(buf, &bytes);
    m.ret_bool(true);
}

fn string_get_cstring_ptr(m: &mut Machine) {
    let (s, enc): (Id, u32) = m.args();
    let text = to_rust(m, s);
    let ascii = text.is_ascii();
    let r = if ascii && matches!(enc, 0x0800_0100 | 0x0600 | 0 | 0x0201 | 0x0500) { msg(m, s, "UTF8String", &[]) } else { 0 };
    m.ret_u32(r);
}

fn string_max_size(m: &mut Machine) {
    let (len, enc): (i32, u32) = m.args();
    let per = match enc {
        0x0800_0100 => 3,
        0x0100 | 0x1000_0100 | 0x1400_0100 => 2,
        0x0c00_0100 | 0x1800_0100 | 0x1c00_0100 => 4,
        _ => 1,
    };
    m.ret_i32(len.saturating_mul(per));
}

fn string_has_prefix(m: &mut Machine) {
    let (s, p): (Id, Id) = m.args();
    let a = to_rust(m, s);
    let b = to_rust(m, p);
    m.ret_bool(a.starts_with(&b));
}

fn string_has_suffix(m: &mut Machine) {
    let (s, p): (Id, Id) = m.args();
    let a = to_rust(m, s);
    let b = to_rust(m, p);
    m.ret_bool(a.ends_with(&b));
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

fn cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = get_or_constant(m, s);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn bundle_version_key(m: &mut Machine) -> GuestPtr {
    cell(m, "CFBundleVersion")
}

fn bundle_identifier_key(m: &mut Machine) -> GuestPtr {
    cell(m, "CFBundleIdentifier")
}

fn bundle_name_key(m: &mut Machine) -> GuestPtr {
    cell(m, "CFBundleName")
}

fn bundle_executable_key(m: &mut Machine) -> GuestPtr {
    cell(m, "CFBundleExecutable")
}

fn run_loop_common(m: &mut Machine) -> GuestPtr {
    cell(m, "kCFRunLoopCommonModes")
}

fn run_loop_default(m: &mut Machine) -> GuestPtr {
    cell(m, "kCFRunLoopDefaultMode")
}

fn failing_url_key(m: &mut Machine) -> GuestPtr {
    cell(m, "NSErrorFailingURLStringKey")
}

fn callbacks(m: &mut Machine, size: u32) -> GuestPtr {
    let p = m.alloc_static(size);
    m.mem_mut().fill(p, 0, size);
    p
}

fn type_key_callbacks(m: &mut Machine) -> GuestPtr {
    if m.fw.cf.dict_key_callbacks == 0 {
        m.fw.cf.dict_key_callbacks = callbacks(m, 24);
    }
    m.fw.cf.dict_key_callbacks
}

fn copy_string_key_callbacks(m: &mut Machine) -> GuestPtr {
    if m.fw.cf.copy_string_key_callbacks == 0 {
        m.fw.cf.copy_string_key_callbacks = callbacks(m, 24);
    }
    m.fw.cf.copy_string_key_callbacks
}

fn type_value_callbacks(m: &mut Machine) -> GuestPtr {
    if m.fw.cf.dict_value_callbacks == 0 {
        m.fw.cf.dict_value_callbacks = callbacks(m, 20);
    }
    m.fw.cf.dict_value_callbacks
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFArrayGetCount", array_get_count),
    ("_CFArrayGetValueAtIndex", array_get_value),
    ("_CFDictionaryCreateMutable", dictionary_create_mutable),
    ("_CFDictionaryGetValue", dictionary_get_value),
    ("_CFDictionaryContainsKey", dictionary_contains_key),
    ("_CFDictionaryGetValueIfPresent", dictionary_get_value_if_present),
    ("_CFDictionarySetValue", dictionary_set_value),
    ("_CFDictionaryAddValue", dictionary_add_value),
    ("_CFDictionaryReplaceValue", dictionary_replace_value),
    ("_CFDictionaryRemoveValue", dictionary_remove_value),
    ("_CFDictionaryRemoveAllValues", dictionary_remove_all),
    ("_CFDictionaryApplyFunction", dictionary_apply_function),
    ("_CFDictionaryCreateMutableCopy", dictionary_create_mutable_copy),
    ("_CFArrayApplyFunction", array_apply_function),
    ("_CFNumberGetValue", number_get_value),
    ("_CFNotificationCenterGetLocalCenter", notification_center_local),
    ("_CFNotificationCenterAddObserver", notification_center_add_observer),
    ("_CFRunLoopGetMain", run_loop_main),
    ("_CFRunLoopGetCurrent", run_loop_current),
    ("_CFRunLoopCopyAllModes", run_loop_copy_all_modes),
    ("_CFStringAppend", string_append),
    ("_CFStringAppendCString", string_append_cstring),
    ("_CFStringAppendFormat", string_append_format),
    ("_CFStringCreateWithFormat", string_create_with_format),
    ("_CFStringCreateWithFormatAndArguments", string_create_with_format_and_arguments),
    ("_CFStringDelete", string_delete),
    ("_CFStringInsert", string_insert),
    ("_CFStringNormalize", string_normalize),
    ("_CFShow", show),
    ("_CFCharacterSetGetPredefined", character_set_get_predefined),
    ("_CFCharacterSetIsCharacterMember", character_set_is_character_member),
    ("_CFStringCompare", string_compare),
    ("_CFStringCompareWithOptions", string_compare_with_options),
    ("_CFStringGetCharacterAtIndex", string_get_character_at_index),
    ("_CFStringGetIntValue", string_get_int_value),
    ("_CFStringFind", string_find),
    ("_CFStringFindAndReplace", string_find_and_replace),
    ("_CNCopySupportedInterfaces", cn_copy_supported_interfaces),
    ("_CNCopyCurrentNetworkInfo", cn_copy_current_network_info),
    ("_CFStringCreateArrayBySeparatingStrings", string_create_array_by_separating),
    ("_CFStringCreateCopy", string_create_copy),
    ("_CFStringCreateMutableCopy", string_create_mutable_copy),
    ("_CFStringCreateWithSubstring", string_create_with_substring),
    ("_CFStringGetCString", string_get_cstring),
    ("_CFStringGetCStringPtr", string_get_cstring_ptr),
    ("_CFStringGetMaximumSizeForEncoding", string_max_size),
    ("_CFStringHasPrefix", string_has_prefix),
    ("_CFStringHasSuffix", string_has_suffix),
    ("_SCNetworkReachabilityUnscheduleFromRunLoop", reachability_unschedule),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFBundleVersionKey", bundle_version_key),
    ("_kCFBundleIdentifierKey", bundle_identifier_key),
    ("_kCFBundleNameKey", bundle_name_key),
    ("_kCFBundleExecutableKey", bundle_executable_key),
    ("_kCFRunLoopCommonModes", run_loop_common),
    ("_kCFRunLoopDefaultMode", run_loop_default),
    ("_NSErrorFailingURLStringKey", failing_url_key),
    ("_kCFTypeDictionaryKeyCallBacks", type_key_callbacks),
    ("_kCFCopyStringDictionaryKeyCallBacks", copy_string_key_callbacks),
    ("_kCFTypeDictionaryValueCallBacks", type_value_callbacks),
];

fn string_create_with_format_and_arguments(m: &mut Machine) {
    let (_alloc, _opts, fmt, ap): (GuestPtr, Id, Id, GuestPtr) = m.args();
    let mut va = VaList::from_pointer(ap);
    let text = crate::foundation::string::format_objc(m, fmt, &mut va);
    let r = new_string(m, &text);
    m.ret_u32(r);
}

fn string_delete(m: &mut Machine) {
    let (s, loc, len): (Id, u32, u32) = m.args();
    msg(m, s, "deleteCharactersInRange:", &[loc, len]);
}

fn show(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    let text = if o == NIL {
        "(null)".to_string()
    } else {
        let d = msg(m, o, "description", &[]);
        to_rust(m, d)
    };
    crate::libc::write_stderr(format!("{text}\n").as_bytes());
}

fn character_set_get_predefined(m: &mut Machine) {
    use crate::foundation::charset::CharSet;
    let (which,): (u32,) = m.args();
    if let Some(&o) = m.fw.foundation.predefined_charsets.get(&which) {
        m.ret_u32(o);
        return;
    }
    let set = match which {
        1 => CharSet::Explicit((0..0x20).chain(0x7f..0xa0).collect()),
        2 => CharSet::Whitespace,
        3 => CharSet::WhitespaceNewline,
        4 => CharSet::Decimal,
        5 => CharSet::Letters,
        6 => CharSet::Lowercase,
        7 => CharSet::Uppercase,
        10 => CharSet::Alphanumeric,
        11 => CharSet::Punctuation,
        15 => CharSet::Newline,
        _ => m.crash(&format!("CFCharacterSetGetPredefined: unsupported predefined set {which}")),
    };
    let cls = objc::class_named(m, "NSCharacterSet");
    let o = objc::alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    m.objc.set_host(o, set);
    m.fw.foundation.predefined_charsets.insert(which, o);
    m.ret_u32(o);
}

fn character_set_is_character_member(m: &mut Machine) {
    let (set, c): (Id, u32) = m.args();
    let r = crate::foundation::charset::contains(m, set, c & 0xffff);
    m.ret_bool(r);
}

fn string_insert(m: &mut Machine) {
    let (s, idx, add): (Id, u32, Id) = m.args();
    msg(m, s, "insertString:atIndex:", &[add, idx]);
}

fn string_normalize(m: &mut Machine) {
    use unicode_normalization::UnicodeNormalization;
    let (s, form): (Id, u32) = m.args();
    let text = to_rust(m, s);
    let out: String = match form {
        0 => text.nfd().collect(),
        1 => text.nfkd().collect(),
        2 => text.nfc().collect(),
        3 => text.nfkc().collect(),
        _ => m.crash(&format!("CFStringNormalize: unknown normalization form {form}")),
    };
    let n = new_string(m, &out);
    msg(m, s, "setString:", &[n]);
    objc::release(m, n);
}

fn run_loop_copy_all_modes(m: &mut Machine) {
    let (_rl,): (Id,) = m.args();
    let default = get_or_constant(m, "kCFRunLoopDefaultMode");
    let tracking = get_or_constant(m, "UITrackingRunLoopMode");
    let r = crate::foundation::array::new_array(m, &[default, tracking]);
    m.ret_u32(r);
}

fn dictionary_apply_function(m: &mut Machine) {
    let (d, f, ctx): (Id, GuestPtr, GuestPtr) = m.args();
    if f == 0 {
        return;
    }
    for (k, v) in crate::foundation::dictionary::entries(m, d) {
        m.call_guest(f, &[k, v, ctx]);
    }
}

fn dictionary_create_mutable_copy(m: &mut Machine) {
    let (_alloc, _cap, d): (GuestPtr, i32, Id) = m.args();
    if d == NIL {
        m.crash("CFDictionaryCreateMutableCopy called with a NULL dictionary");
    }
    let r = match super::cfdict::mutable_copy(m, d) {
        Some(r) => r,
        None => msg(m, d, "mutableCopy", &[]),
    };
    m.ret_u32(r);
}

fn array_apply_function(m: &mut Machine) {
    let (a, loc, len, f, ctx): (Id, u32, u32, GuestPtr, GuestPtr) = m.args();
    if f == 0 {
        return;
    }
    let items = crate::foundation::array::items_of(m, a);
    let end = loc.saturating_add(len) as usize;
    if end > items.len() {
        m.crash(&format!("CFArrayApplyFunction range {loc}+{len} is beyond the array count {}", items.len()));
    }
    for v in items[loc as usize..end].to_vec() {
        m.call_guest(f, &[v, ctx]);
    }
}
