use super::string::{new_autoreleased, path_append, to_rust};
use crate::objc::{self, alloc_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use crate::objc::msg;
use crate::objc::CategoryTemplate;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct BundleData {
    path: String,
    info: Id,
    loaded: bool,
}

fn main_bundle_object(m: &mut Machine, cls: Class) -> Id {
    if m.fw.foundation.main_bundle == 0 {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.main_bundle = o;
    }
    m.fw.foundation.main_bundle
}

fn class_main_bundle(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = main_bundle_object(m, cls);
    m.ret_u32(r);
}

fn is_main(m: &Machine, this: Id) -> bool {
    m.objc.host::<BundleData>(this).is_none()
}

fn root_of(m: &Machine, this: Id) -> String {
    match m.objc.host::<BundleData>(this) {
        Some(d) => d.path.clone(),
        None => m.fs.guest_bundle_path().to_string(),
    }
}

fn bundle_for_path(m: &mut Machine, cls: Class, p: &str) -> Option<Id> {
    let norm = m.fs.normalize(p);
    if norm == m.fs.guest_bundle_path() {
        return Some(main_bundle_object(m, cls));
    }
    if !m.fs.is_dir(&norm) {
        return None;
    }
    if let Some(o) = m.fw.foundation.bundles.get(&norm) {
        return Some(*o);
    }
    let o = alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    m.objc.set_host(o, BundleData { path: norm.clone(), info: NIL, loaded: false });
    m.fw.foundation.bundles.insert(norm, o);
    Some(o)
}

fn bundle_with_path(m: &mut Machine) {
    let (cls, _sel, path): (Class, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let r = bundle_for_path(m, cls, &p).unwrap_or(NIL);
    m.ret_u32(r);
}

fn bundle_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let pid = objc::msg(m, url, "path", &[]);
    let p = to_rust(m, pid);
    let r = bundle_for_path(m, cls, &p).unwrap_or(NIL);
    m.ret_u32(r);
}

fn bundle_with_identifier(m: &mut Machine) {
    let (cls, _sel, ident): (Class, Sel, Id) = m.args();
    if ident == NIL {
        m.ret_u32(NIL);
        return;
    }
    let wanted = to_rust(m, ident);
    if m.bundle.identifier() == wanted {
        let r = main_bundle_object(m, cls);
        m.ret_u32(r);
        return;
    }
    let mut known: Vec<(String, Id)> = m.fw.foundation.bundles.iter().map(|(k, v)| (k.clone(), *v)).collect();
    known.sort();
    for (_, b) in known {
        let own = msg(m, b, "bundleIdentifier", &[]);
        if own != NIL && to_rust(m, own) == wanted {
            m.ret_u32(b);
            return;
        }
    }
    m.ret_u32(NIL);
}

fn all_bundles(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let main = main_bundle_object(m, cls);
    let mut known: Vec<(String, Id)> = m.fw.foundation.bundles.iter().filter(|(k, _)| !k.ends_with(".framework")).map(|(k, v)| (k.clone(), *v)).collect();
    known.sort();
    let mut items = vec![main];
    items.extend(known.into_iter().map(|(_, b)| b));
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn sub_path(m: &mut Machine, name: &str) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = path_append(&root_of(m, this), name);
    let r = new_autoreleased(m, &p);
    m.ret_u32(r);
}

fn sub_url(m: &mut Machine, name: &str) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = path_append(&root_of(m, this), name);
    let r = super::url::new_file_url(m, &format!("{p}/"));
    m.ret_u32(r);
}

fn plugins_path(m: &mut Machine) {
    sub_path(m, "PlugIns")
}

fn plugins_url(m: &mut Machine) {
    sub_url(m, "PlugIns")
}

fn private_frameworks_path(m: &mut Machine) {
    sub_path(m, "Frameworks")
}

fn private_frameworks_url(m: &mut Machine) {
    sub_url(m, "Frameworks")
}

fn shared_frameworks_path(m: &mut Machine) {
    sub_path(m, "SharedFrameworks")
}

fn shared_support_path(m: &mut Machine) {
    sub_path(m, "SharedSupport")
}

fn init_with_path(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    let p = to_rust(m, path);
    let cls = objc::isa(m, this);
    objc::free_object(m, this);
    let r = bundle_for_path(m, cls, &p).unwrap_or(NIL);
    m.ret_u32(r);
}

fn bundle_path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = root_of(m, this);
    let r = new_autoreleased(m, &p);
    m.ret_u32(r);
}

fn bundle_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = root_of(m, this);
    let r = super::url::new_file_url(m, &format!("{p}/"));
    m.ret_u32(r);
}

fn app_store_receipt_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = root_of(m, this);
    let r = super::url::new_file_url(m, &format!("{p}/StoreKit/receipt"));
    m.ret_u32(r);
}

fn executable_path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if is_main(m, this) {
        let p = m.fs.guest_executable_path();
        let r = new_autoreleased(m, &p);
        m.ret_u32(r);
        return;
    }
    let info = bundle_info(m, this);
    let key = new_autoreleased(m, "CFBundleExecutable");
    let exe = if info == NIL { NIL } else { super::dictionary::get(m, info, key) };
    let r = if exe == NIL {
        NIL
    } else {
        let name = to_rust(m, exe);
        let full = path_append(&root_of(m, this), &name);
        if m.fs.resolve(&full).is_some_and(|h| h.host.exists()) { new_autoreleased(m, &full) } else { NIL }
    };
    m.ret_u32(r);
}

fn localizations_in(m: &Machine, base: &str) -> Vec<String> {
    let mut v = Vec::new();
    if let Some(hp) = m.fs.resolve(base) {
        if let Ok(rd) = crate::payload::read_dir(&hp.host) {
            for e in rd.flatten() {
                let n = crate::fs::guest_name(&e.file_name().to_string_lossy());
                if let Some(l) = n.strip_suffix(".lproj") {
                    v.push(l.to_string());
                }
            }
        }
    }
    if base.trim_end_matches('/') == m.fs.guest_bundle_path().trim_end_matches('/') {
        if let Some(plist::Value::Array(declared)) = m.bundle.info.get("CFBundleLocalizations") {
            for l in declared.iter().filter_map(|x| x.as_string()) {
                if !v.iter().any(|x| x == l) {
                    v.push(l.to_string());
                }
            }
        }
    }
    v.sort();
    v
}

fn legacy_language(name: &str) -> &str {
    match name {
        "English" => "en",
        "French" => "fr",
        "German" => "de",
        "Japanese" => "ja",
        "Spanish" => "es",
        "Italian" => "it",
        "Dutch" => "nl",
        _ => name,
    }
}

fn traditional_chinese(tag: &str) -> bool {
    tag.contains("hant") || tag.ends_with("-tw") || tag.ends_with("-hk") || tag.ends_with("-mo")
}

pub fn language_match(want: &str, name: &str) -> Option<u8> {
    let norm = |s: &str| legacy_language(s).to_ascii_lowercase().replace('_', "-");
    let (want, have) = (norm(want), norm(name));
    if want == have {
        return Some(0);
    }
    let base = |s: &str| s.split('-').next().unwrap_or("").to_string();
    let (wb, hb) = (base(&want), base(&have));
    if wb != hb {
        return None;
    }
    if wb == "zh" && have != "zh" && traditional_chinese(&want) != traditional_chinese(&have) {
        return None;
    }
    Some(if have == hb { 1 } else { 2 })
}

fn preferred_order(m: &Machine, names: &[String]) -> Vec<usize> {
    let lang = super::locale::language(m).to_string();
    let mut ranked: Vec<(u8, usize)> = names.iter().enumerate().filter_map(|(i, n)| language_match(&lang, n).map(|r| (r, i))).collect();
    ranked.sort();
    let mut order: Vec<usize> = ranked.into_iter().map(|(_, i)| i).collect();
    let dev = m.bundle.string("CFBundleDevelopmentRegion").unwrap_or("en").to_string();
    for want in ["en", "English", "en_US", dev.as_str(), "Base"] {
        if let Some(i) = names.iter().position(|n| n == want) {
            if !order.contains(&i) {
                order.push(i);
            }
        }
    }
    order
}

fn preferred_lproj_in(m: &Machine, base: &str) -> Vec<String> {
    let locs = localizations_in(m, base);
    preferred_order(m, &locs).into_iter().map(|i| locs[i].clone()).collect()
}

fn preferred_localizations_of(m: &Machine, base: &str) -> Vec<String> {
    let order = preferred_lproj_in(m, base);
    if !order.is_empty() {
        return order;
    }
    if let Some(first) = localizations_in(m, base).into_iter().next() {
        return vec![first];
    }
    vec![m.bundle.string("CFBundleDevelopmentRegion").unwrap_or("en").to_string()]
}

pub fn find_resource(m: &Machine, name: &str, ext: &str, dir: &str) -> Option<String> {
    let base = m.fs.guest_bundle_path().to_string();
    find_resource_in(m, &base, name, ext, dir)
}

pub fn resource_root(m: &Machine, bundle: Id) -> String {
    if bundle == NIL {
        return m.fs.guest_bundle_path().to_string();
    }
    root_of(m, bundle)
}

pub fn find_resource_under(m: &Machine, base: &str, name: &str, ext: &str, dir: &str) -> Option<String> {
    find_resource_in(m, base, name, ext, dir)
}

fn find_resource_in(m: &Machine, base: &str, name: &str, ext: &str, dir: &str) -> Option<String> {
    let langs = preferred_lproj_in(m, base);
    find_resource_for(m, base, name, ext, dir, &langs)
}

fn find_resource_for(m: &Machine, base: &str, name: &str, ext: &str, dir: &str, langs: &[String]) -> Option<String> {
    let file = if ext.is_empty() {
        name.to_string()
    } else {
        format!("{name}.{}", ext.trim_start_matches('.'))
    };
    if file.is_empty() {
        let d = if dir.is_empty() { base.to_string() } else { path_append(base, dir) };
        return m.fs.resolve(&d).filter(|h| h.host.is_dir()).map(|_| format!("{}/", d.trim_end_matches('/')));
    }
    let files = device_specific_files(name, ext, &file);
    let mut candidates = Vec::new();
    let mut in_dir = |d: &str| {
        let d = if dir.is_empty() { d.to_string() } else { path_append(d, dir) };
        for f in &files {
            candidates.push(path_append(&d, f));
        }
    };
    in_dir(base);
    for l in langs {
        in_dir(&path_append(base, &format!("{l}.lproj")));
    }
    let found = candidates.into_iter().find(|c| m.fs.resolve(c).is_some_and(|h| h.host.exists()));
    if found.is_none() && m.options.trace {
        eprintln!("[trace] resource not found: {base}/{dir}/{file}");
    }
    found
}

fn device_specific_files(name: &str, ext: &str, file: &str) -> Vec<String> {
    if name.is_empty() || name.contains('~') {
        return vec![file.to_string()];
    }
    let modifier = crate::uikit::device_modifier();
    let (stem, ext) = if ext.is_empty() {
        (super::string::deleting_extension(name), super::string::path_extension(name))
    } else {
        (name.to_string(), ext.trim_start_matches('.').to_string())
    };
    let specific = if ext.is_empty() { format!("{stem}{modifier}") } else { format!("{stem}{modifier}.{ext}") };
    vec![specific, file.to_string()]
}

fn resources_of_type(m: &Machine, base: &str, ext: &str, dir: &str) -> Vec<String> {
    let base = path_append(base, dir);
    let Some(hp) = m.fs.resolve(&base) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Ok(rd) = crate::payload::read_dir(&hp.host) {
        for e in rd.flatten() {
            let n = crate::fs::guest_name(&e.file_name().to_string_lossy());
            if ext.is_empty() || super::string::path_extension(&n) == ext.trim_start_matches('.') {
                out.push(path_append(&base, &n));
            }
        }
    }
    out.sort();
    out
}

fn path_for_resource(m: &mut Machine) {
    let (this, _sel, name, ext): (Id, Sel, Id, Id) = m.args();
    let n = to_rust(m, name);
    let e = to_rust(m, ext);
    let base = root_of(m, this);
    let r = match find_resource_in(m, &base, &n, &e, "") {
        Some(p) => new_autoreleased(m, &p),
        None => NIL,
    };
    m.ret_u32(r);
}

fn path_for_resource_in_directory(m: &mut Machine) {
    let (this, _sel, name, ext, dir): (Id, Sel, Id, Id, Id) = m.args();
    let n = to_rust(m, name);
    let e = to_rust(m, ext);
    let d = to_rust(m, dir);
    let base = root_of(m, this);
    let r = match find_resource_in(m, &base, &n, &e, &d) {
        Some(p) => new_autoreleased(m, &p),
        None => NIL,
    };
    m.ret_u32(r);
}

fn path_for_resource_for_localization(m: &mut Machine) {
    let (this, _sel, name, ext, dir, loc): (Id, Sel, Id, Id, Id, Id) = m.args();
    let n = to_rust(m, name);
    let e = to_rust(m, ext);
    let d = to_rust(m, dir);
    let l = to_rust(m, loc);
    let base = root_of(m, this);
    let langs = if l.is_empty() { Vec::new() } else { vec![l] };
    let r = match find_resource_for(m, &base, &n, &e, &d, &langs) {
        Some(p) => new_autoreleased(m, &p),
        None => NIL,
    };
    m.ret_u32(r);
}

fn paths_for_resources_of_type(m: &mut Machine) {
    let (this, _sel, ext, dir): (Id, Sel, Id, Id) = m.args();
    let e = to_rust(m, ext);
    let d = to_rust(m, dir);
    let base = root_of(m, this);
    let paths = resources_of_type(m, &base, &e, &d);
    let items: Vec<Id> = paths.iter().map(|p| new_autoreleased(m, p)).collect();
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn url_for_resource(m: &mut Machine) {
    let (this, _sel, name, ext): (Id, Sel, Id, Id) = m.args();
    let n = to_rust(m, name);
    let e = to_rust(m, ext);
    let base = root_of(m, this);
    let r = match find_resource_in(m, &base, &n, &e, "") {
        Some(p) => super::url::new_file_url(m, &p),
        None => NIL,
    };
    m.ret_u32(r);
}

fn url_for_resource_subdirectory(m: &mut Machine) {
    let (this, _sel, name, ext, dir): (Id, Sel, Id, Id, Id) = m.args();
    let r = resource_url(m, this, name, ext, dir);
    m.ret_u32(r);
}

pub fn resource_url(m: &mut Machine, bundle: Id, name: Id, ext: Id, dir: Id) -> Id {
    if name == NIL {
        return NIL;
    }
    let n = to_rust(m, name);
    let e = if ext == NIL { String::new() } else { to_rust(m, ext) };
    let d = if dir == NIL { String::new() } else { to_rust(m, dir) };
    let base = root_of(m, bundle);
    match find_resource_in(m, &base, &n, &e, &d) {
        Some(p) => super::url::new_file_url(m, &p),
        None => NIL,
    }
}

pub fn root_path(m: &Machine, bundle: Id) -> String {
    root_of(m, bundle)
}

pub fn info_dictionary(m: &mut Machine) -> Id {
    if m.fw.foundation.info_dictionary == 0 {
        let v = plist::Value::Dictionary(m.bundle.info.clone());
        let d = super::plist::from_plist(m, &v, false);
        m.objc.refcounts.remove(&d);
        m.fw.foundation.info_dictionary = d;
    }
    m.fw.foundation.info_dictionary
}

fn bundle_info(m: &mut Machine, this: Id) -> Id {
    let Some((path, info)) = m.objc.host::<BundleData>(this).map(|d| (d.path.clone(), d.info)) else {
        return info_dictionary(m);
    };
    if info != NIL {
        return info;
    }
    let plist_path = path_append(&path, "Info.plist");
    let value = m.fs.resolve(&plist_path).and_then(|h| plist::Value::from_file(&h.host).ok());
    let d = match value {
        Some(v @ plist::Value::Dictionary(_)) => super::plist::from_plist(m, &v, false),
        _ => super::dictionary::new_dict(m, &[]),
    };
    if let Some(b) = m.objc.host_mut::<BundleData>(this) {
        b.info = d;
    }
    d
}

fn info_dictionary_m(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bundle_info(m, this);
    m.ret_u32(r);
}

fn object_for_info_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let d = bundle_info(m, this);
    let r = super::dictionary::get(m, d, key);
    m.ret_u32(r);
}

fn bundle_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if is_main(m, this) {
        let id = m.bundle.identifier().to_string();
        let r = new_autoreleased(m, &id);
        m.ret_u32(r);
        return;
    }
    let d = bundle_info(m, this);
    let key = new_autoreleased(m, "CFBundleIdentifier");
    let r = super::dictionary::get(m, d, key);
    m.ret_u32(r);
}

fn load_strings_table(m: &mut Machine, base: &str, table: &str) -> Option<plist::Dictionary> {
    let path = find_resource_in(m, base, table, "strings", "")?;
    let hp = m.fs.resolve(&path)?;
    let bytes = std::fs::read(&hp.host).ok()?;
    if let Ok(plist::Value::Dictionary(d)) = plist::Value::from_reader(std::io::Cursor::new(&bytes)) {
        return Some(d);
    }
    let text = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let be = bytes[0] == 0xfe;
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>().0.iter()
            .map(|c| if be { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) })
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Some(parse_strings_file(&text))
}

pub fn parse_strings_file(text: &str) -> plist::Dictionary {
    let mut d = plist::Dictionary::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let skip = |i: &mut usize| loop {
        while *i < chars.len() && chars[*i].is_whitespace() {
            *i += 1;
        }
        if *i + 1 < chars.len() && chars[*i] == '/' && chars[*i + 1] == '*' {
            *i += 2;
            while *i + 1 < chars.len() && !(chars[*i] == '*' && chars[*i + 1] == '/') {
                *i += 1;
            }
            *i += 2;
        } else if *i + 1 < chars.len() && chars[*i] == '/' && chars[*i + 1] == '/' {
            while *i < chars.len() && chars[*i] != '\n' {
                *i += 1;
            }
        } else {
            break;
        }
    };
    let read_token = |i: &mut usize| -> Option<String> {
        if *i >= chars.len() {
            return None;
        }
        if chars[*i] == '"' {
            *i += 1;
            let mut s = String::new();
            while *i < chars.len() && chars[*i] != '"' {
                if chars[*i] == '\\' && *i + 1 < chars.len() {
                    *i += 1;
                    match chars[*i] {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        'U' | 'u' => {
                            let hex: String = chars[*i + 1..(*i + 5).min(chars.len())].iter().collect();
                            if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                                s.push(c);
                            }
                            *i += 4;
                        }
                        c => s.push(c),
                    }
                } else {
                    s.push(chars[*i]);
                }
                *i += 1;
            }
            *i += 1;
            Some(s)
        } else {
            let mut s = String::new();
            while *i < chars.len() && (chars[*i].is_alphanumeric() || "_.-$/:".contains(chars[*i])) {
                s.push(chars[*i]);
                *i += 1;
            }
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        }
    };
    loop {
        skip(&mut i);
        let Some(k) = read_token(&mut i) else {
            break;
        };
        skip(&mut i);
        let v = if i < chars.len() && chars[i] == '=' {
            i += 1;
            skip(&mut i);
            read_token(&mut i).unwrap_or_default()
        } else {
            k.clone()
        };
        skip(&mut i);
        if i < chars.len() && chars[i] == ';' {
            i += 1;
        }
        d.insert(k, plist::Value::String(v));
    }
    d
}

fn localized_string(m: &mut Machine) {
    let (this, _sel, key, value, table): (Id, Sel, Id, Id, Id) = m.args();
    let t = if table == NIL { "Localizable".to_string() } else { to_rust(m, table) };
    let k = to_rust(m, key);
    let base = root_of(m, this);
    let cache_key = (base.clone(), t.clone());
    let table = match m.fw.foundation.strings_tables.get(&cache_key) {
        Some(d) => d.clone(),
        None => {
            let d = load_strings_table(m, &base, &t).map(std::rc::Rc::new);
            m.fw.foundation.strings_tables.insert(cache_key, d.clone());
            d
        }
    };
    let found = table.and_then(|d| d.get(&k).and_then(|v| v.as_string()).map(|s| s.to_string()));
    let r = match found {
        Some(s) => new_autoreleased(m, &s),
        None if value != NIL && !to_rust(m, value).is_empty() => value,
        None => key,
    };
    m.ret_u32(r);
}

fn preferred_localizations(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let base = root_of(m, this);
    let locs = preferred_localizations_of(m, &base);
    let items: Vec<Id> = locs.iter().map(|l| new_autoreleased(m, l)).collect();
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn all_localizations(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let base = root_of(m, this);
    let locs = localizations_in(m, &base);
    let items: Vec<Id> = locs.iter().map(|l| new_autoreleased(m, l)).collect();
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn load(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if is_main(m, this) {
        m.ret_bool(true);
        return;
    }
    let info = bundle_info(m, this);
    let key = new_autoreleased(m, "CFBundleExecutable");
    let exe = if info == NIL { NIL } else { super::dictionary::get(m, info, key) };
    if exe != NIL {
        let name = to_rust(m, exe);
        m.crash(&format!("-[NSBundle load]: loading executable code from bundle {} ({name}) is not implemented yet", root_of(m, this)));
    }
    if let Some(d) = m.objc.host_mut::<BundleData>(this) {
        d.loaded = true;
    }
    m.ret_bool(true);
}

fn unload(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match m.objc.host_mut::<BundleData>(this) {
        Some(d) => {
            d.loaded = false;
            true
        }
        None => false,
    };
    m.ret_bool(r);
}

fn is_loaded(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<BundleData>(this).map(|d| d.loaded).unwrap_or(true);
    m.ret_bool(r);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSBundle",
    superclass: Some("NSObject"),
    class_methods: &[
        ("mainBundle", class_main_bundle),
        ("bundleWithPath:", bundle_with_path),
        ("bundleWithURL:", bundle_with_url),
        ("bundleWithIdentifier:", bundle_with_identifier),
        ("allBundles", all_bundles),
    ],
    instance_methods: &[
            ("loadNibNamed:owner:options:", crate::uikit::nib::bundle_load_nib),
        ("initWithPath:", init_with_path),
        ("bundlePath", bundle_path),
        ("bundleURL", bundle_url),
        ("appStoreReceiptURL", app_store_receipt_url),
        ("resourcePath", bundle_path),
        ("resourceURL", bundle_url),
        ("executablePath", executable_path),
        ("builtInPlugInsPath", plugins_path),
        ("builtInPlugInsURL", plugins_url),
        ("privateFrameworksPath", private_frameworks_path),
        ("privateFrameworksURL", private_frameworks_url),
        ("sharedFrameworksPath", shared_frameworks_path),
        ("sharedSupportPath", shared_support_path),
        ("pathForResource:ofType:", path_for_resource),
        ("pathForResource:ofType:inDirectory:", path_for_resource_in_directory),
        ("pathForResource:ofType:inDirectory:forLocalization:", path_for_resource_for_localization),
        ("pathsForResourcesOfType:inDirectory:", paths_for_resources_of_type),
        ("URLForResource:withExtension:", url_for_resource),
        ("URLForResource:withExtension:subdirectory:", url_for_resource_subdirectory),
        ("infoDictionary", info_dictionary_m),
        ("localizedInfoDictionary", info_dictionary_m),
        ("objectForInfoDictionaryKey:", object_for_info_key),
        ("bundleIdentifier", bundle_identifier),
        ("localizedStringForKey:value:table:", localized_string),
        ("preferredLocalizations", preferred_localizations),
        ("localizations", all_localizations),
        ("load", load),
        ("classNamed:", class_named),
        ("isLoaded", is_loaded),
        ("unload", unload),
    ],
}];

fn class_named(m: &mut Machine) {
    let (this, _sel, name): (Id, Sel, Id) = m.args();
    if name == NIL {
        m.ret_u32(NIL);
        return;
    }
    let n = to_rust(m, name);
    let cls = super::class_for_name(m, &n);
    let in_app = cls != 0 && super::class_in_app(m, cls);
    let system = root_of(m, this).starts_with("/System/Library/Frameworks/");
    let r = if (is_main(m, this) && in_app) || (system && cls != 0 && !in_app) { cls } else { NIL };
    m.ret_u32(r);
}

fn bundle_preferred_from_array(m: &mut Machine) {
    let (_cls, _sel, arr): (Class, Sel, Id) = m.args();
    let items = super::array::items_of(m, arr);
    let names: Vec<String> = items.iter().map(|i| to_rust(m, *i)).collect();
    let pick = preferred_order(m, &names).first().copied();
    let chosen: Vec<Id> = pick.or(if items.is_empty() { None } else { Some(0) }).map(|i| vec![items[i]]).unwrap_or_default();
    let r = super::array::new_array_autoreleased(m, &chosen);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "NSBundle", class_methods: &[("preferredLocalizationsFromArray:", bundle_preferred_from_array)], instance_methods: &[] },
    CategoryTemplate { class: "NSBundle", class_methods: &[("bundleForClass:", bundle_for_class)], instance_methods: &[] },
];

fn bundle_for_class(m: &mut Machine) {
    let (cls, _sel, _c): (Class, Sel, Class) = m.args();
    let r = msg(m, cls, "mainBundle", &[]);
    m.ret_u32(r);
}

#[cfg(test)]
mod tests {
    use super::language_match;
    use crate::testbench::Bench;

    #[test]
    fn unloading_keeps_the_main_bundle_and_clears_other_bundles() {
        let mut b = Bench::new();
        let main = b.class_msg("NSBundle", "mainBundle", &[]);
        assert_eq!(b.msg(main, "unload", &[]) & 0xff, 0);
        assert_eq!(b.msg(main, "isLoaded", &[]) & 0xff, 1);
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.string_of(home).expect("home");
        let path = b.string(&format!("{home}/Documents/Plugin.bundle"));
        let fm = b.class_msg("NSFileManager", "defaultManager", &[]);
        assert_eq!(b.msg(fm, "createDirectoryAtPath:withIntermediateDirectories:attributes:error:", &[path, 1, 0, 0]) & 0xff, 1);
        let plugin = b.class_msg("NSBundle", "bundleWithPath:", &[path]);
        assert_ne!(plugin, 0);
        assert_eq!(b.msg(plugin, "load", &[]) & 0xff, 1);
        assert_eq!(b.msg(plugin, "isLoaded", &[]) & 0xff, 1);
        assert_eq!(b.msg(plugin, "unload", &[]) & 0xff, 1);
        assert_eq!(b.msg(plugin, "isLoaded", &[]) & 0xff, 0);
        assert_eq!(b.msg(plugin, "unload", &[]) & 0xff, 1);
    }

    #[test]
    fn resources_prefer_the_device_specific_variant() {
        let mut b = Bench::new();
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.string_of(home).expect("home");
        let dir = format!("{home}/Documents/Art.bundle");
        let path = b.string(&dir);
        let fm = b.class_msg("NSFileManager", "defaultManager", &[]);
        assert_eq!(b.msg(fm, "createDirectoryAtPath:withIntermediateDirectories:attributes:error:", &[path, 1, 0, 0]) & 0xff, 1);
        let modifier = crate::uikit::device_modifier();
        for file in ["Art.png".to_string(), format!("Art{modifier}.png"), "Plain.png".to_string()] {
            let f = b.string(&format!("{dir}/{file}"));
            assert_eq!(b.msg(fm, "createFileAtPath:contents:attributes:", &[f, 0, 0]) & 0xff, 1);
        }
        let bundle = b.class_msg("NSBundle", "bundleWithPath:", &[path]);
        let art = b.string("Art");
        let png = b.string("png");
        let found = b.msg(bundle, "pathForResource:ofType:", &[art, png]);
        assert_eq!(b.string_of(found), Some(format!("{dir}/Art{modifier}.png")));
        let art_png = b.string("Art.png");
        let found = b.msg(bundle, "pathForResource:ofType:", &[art_png, 0]);
        assert_eq!(b.string_of(found), Some(format!("{dir}/Art{modifier}.png")));
        let plain = b.string("Plain");
        let found = b.msg(bundle, "pathForResource:ofType:", &[plain, png]);
        assert_eq!(b.string_of(found), Some(format!("{dir}/Plain.png")));
    }

    #[test]
    fn matches_localization_folders_to_the_language() {
        assert_eq!(language_match("fr", "fr"), Some(0));
        assert_eq!(language_match("fr", "French"), Some(0));
        assert_eq!(language_match("fr", "fr_FR"), Some(2));
        assert_eq!(language_match("ja", "Japanese"), Some(0));
        assert_eq!(language_match("fr", "en"), None);
        assert_eq!(language_match("zh-Hans", "zh_CN"), Some(2));
        assert_eq!(language_match("zh-Hans", "zh-Hant"), None);
        assert_eq!(language_match("zh-Hant", "zh_TW"), Some(2));
        assert_eq!(language_match("zh-Hant", "zh"), Some(1));
        assert_eq!(language_match("pt", "pt-BR"), Some(2));
    }
}
