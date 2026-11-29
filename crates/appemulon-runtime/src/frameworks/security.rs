use crate::foundation::plist::{from_plist, to_plist};
use crate::foundation::string::{get_or_constant, new_string, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{Id, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use plist::{Dictionary, Value};

const ERR_SUCCESS: i32 = 0;
const ERR_PARAM: i32 = -50;
const ERR_DUPLICATE: i32 = -25299;
const ERR_NOT_FOUND: i32 = -25300;

#[derive(Default)]
pub struct State {
    items: Option<Vec<Dictionary>>,
}

fn store_path(m: &Machine) -> std::path::PathBuf {
    m.bundle.sandbox.with_extension("keychain.plist")
}

fn items(m: &mut Machine) -> &mut Vec<Dictionary> {
    if m.fw.security.items.is_none() {
        let path = store_path(m);
        let mut loaded: Vec<Dictionary> = match Value::from_file(&path) {
            Ok(Value::Array(a)) => a.into_iter().filter_map(|v| v.into_dictionary()).collect(),
            _ => Vec::new(),
        };
        if let Some(g) = m.bundle.keychain_access_group() {
            for it in loaded.iter_mut().filter(|it| !it.contains_key("agrp")) {
                it.insert("agrp".to_string(), Value::String(g.clone()));
            }
        }
        m.fw.security.items = Some(loaded);
    }
    m.fw.security.items.as_mut().expect("keychain items")
}

fn save(m: &mut Machine) {
    let path = store_path(m);
    let list: Vec<Value> = items(m).iter().cloned().map(Value::Dictionary).collect();
    if let Err(e) = Value::Array(list).to_file_binary(&path) {
        m.crash(&format!("keychain: cannot save {}: {e}", path.display()));
    }
}

fn is_control(key: &str) -> bool {
    key.starts_with("r_") || key.starts_with("m_") || key.starts_with("u_")
}

fn dict_arg(m: &mut Machine, d: Id) -> Option<Dictionary> {
    if d == NIL {
        return None;
    }
    to_plist(m, d).and_then(|v| v.into_dictionary())
}

fn primary_keys(class: &str) -> &'static [&'static str] {
    match class {
        "genp" => &["acct", "svce", "agrp"],
        "inet" => &["acct", "sdmn", "srvr", "ptcl", "atyp", "port", "path", "agrp"],
        _ => &["agrp", "labl"],
    }
}

fn matches(item: &Dictionary, query: &Dictionary) -> bool {
    query.iter().filter(|(k, _)| !is_control(k)).all(|(k, v)| item.get(k) == Some(v))
}

fn find(m: &mut Machine, query: &Dictionary) -> Vec<usize> {
    items(m).iter().enumerate().filter(|(_, it)| matches(it, query)).map(|(i, _)| i).collect()
}

fn flag(query: &Dictionary, key: &str) -> bool {
    match query.get(key) {
        Some(Value::Boolean(b)) => *b,
        Some(Value::Integer(i)) => i.as_signed().unwrap_or(0) != 0,
        _ => false,
    }
}

fn result_for(m: &mut Machine, query: &Dictionary, idx: &[usize]) -> Id {
    let want_data = flag(query, "r_Data");
    let want_attrs = flag(query, "r_Attributes");
    if flag(query, "r_Ref") || flag(query, "r_PersistentRef") {
        m.crash("SecItem: kSecReturnRef / kSecReturnPersistentRef results are not implemented yet");
    }
    if !want_data && !want_attrs {
        return NIL;
    }
    let all = matches!(query.get("m_Limit"), Some(Value::String(s)) if s == "m_LimitAll");
    let picked: Vec<Dictionary> = idx.iter().take(if all { usize::MAX } else { 1 }).map(|i| items(m)[*i].clone()).collect();
    let values: Vec<Value> = picked
        .into_iter()
        .map(|it| {
            if want_attrs {
                let mut d: Dictionary = it.iter().filter(|(k, _)| want_data || k.as_str() != "v_Data").map(|(k, v)| (k.clone(), v.clone())).collect();
                if !d.contains_key("class") {
                    d.insert("class".into(), Value::String("genp".into()));
                }
                Value::Dictionary(d)
            } else {
                it.get("v_Data").cloned().unwrap_or(Value::Data(Vec::new()))
            }
        })
        .collect();
    let v = if all { Value::Array(values) } else { values.into_iter().next().unwrap_or(Value::Data(Vec::new())) };
    from_plist(m, &v, false)
}

fn item_add(m: &mut Machine) {
    let (attrs, result): (Id, GuestPtr) = m.args();
    let Some(d) = dict_arg(m, attrs) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let class = match d.get("class") {
        Some(Value::String(s)) => s.clone(),
        _ => {
            m.ret_i32(ERR_PARAM);
            return;
        }
    };
    let mut d = d;
    if !d.contains_key("agrp") {
        if let Some(g) = m.bundle.keychain_access_group() {
            d.insert("agrp".to_string(), Value::String(g));
        }
    }
    let key: Dictionary = d.iter().filter(|(k, _)| k.as_str() == "class" || primary_keys(&class).contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    let dup = items(m).iter().any(|it| {
        primary_keys(&class).iter().all(|k| it.get(*k) == key.get(*k)) && it.get("class") == key.get("class")
    });
    if dup {
        m.ret_i32(ERR_DUPLICATE);
        return;
    }
    let stored: Dictionary = d.iter().filter(|(k, _)| !is_control(k) || k.as_str() == "v_Data").map(|(k, v)| (k.clone(), v.clone())).collect();
    items(m).push(stored);
    save(m);
    if result != 0 {
        let n = items(m).len() - 1;
        let r = result_for(m, &d, &[n]);
        m.mem_mut().write_u32(result, r);
    }
    m.ret_i32(ERR_SUCCESS);
}

fn item_copy_matching(m: &mut Machine) {
    let (query, result): (Id, GuestPtr) = m.args();
    let Some(q) = dict_arg(m, query) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let idx = find(m, &q);
    if result != 0 {
        m.mem_mut().write_u32(result, NIL);
    }
    if idx.is_empty() {
        m.ret_i32(ERR_NOT_FOUND);
        return;
    }
    if result != 0 {
        let r = result_for(m, &q, &idx);
        m.mem_mut().write_u32(result, r);
    }
    m.ret_i32(ERR_SUCCESS);
}

fn item_update(m: &mut Machine) {
    let (query, attrs): (Id, Id) = m.args();
    let (Some(q), Some(a)) = (dict_arg(m, query), dict_arg(m, attrs)) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let idx = find(m, &q);
    if idx.is_empty() {
        m.ret_i32(ERR_NOT_FOUND);
        return;
    }
    for i in idx {
        let it = &mut items(m)[i];
        for (k, v) in a.iter().filter(|(k, _)| !is_control(k) || k.as_str() == "v_Data") {
            it.insert(k.clone(), v.clone());
        }
    }
    save(m);
    m.ret_i32(ERR_SUCCESS);
}

fn item_delete(m: &mut Machine) {
    let (query,): (Id,) = m.args();
    let Some(q) = dict_arg(m, query) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let idx = find(m, &q);
    if idx.is_empty() {
        m.ret_i32(ERR_NOT_FOUND);
        return;
    }
    let list = items(m);
    for i in idx.into_iter().rev() {
        list.remove(i);
    }
    save(m);
    m.ret_i32(ERR_SUCCESS);
}

const UTIS: &[(&str, &[&str], &[&str])] = &[
    ("public.png", &["png"], &["image/png"]),
    ("public.jpeg", &["jpg", "jpeg", "jpe"], &["image/jpeg", "image/jpg"]),
    ("com.compuserve.gif", &["gif"], &["image/gif"]),
    ("public.tiff", &["tif", "tiff"], &["image/tiff"]),
    ("com.microsoft.bmp", &["bmp"], &["image/bmp"]),
    ("com.microsoft.ico", &["ico"], &["image/vnd.microsoft.icon"]),
    ("public.plain-text", &["txt", "text"], &["text/plain"]),
    ("public.html", &["html", "htm"], &["text/html"]),
    ("public.xml", &["xml"], &["application/xml", "text/xml"]),
    ("public.json", &["json"], &["application/json"]),
    ("public.css", &["css"], &["text/css"]),
    ("com.netscape.javascript-source", &["js"], &["text/javascript", "application/javascript"]),
    ("public.rtf", &["rtf"], &["text/rtf"]),
    ("public.vcard", &["vcf", "vcard"], &["text/vcard", "text/x-vcard"]),
    ("com.adobe.pdf", &["pdf"], &["application/pdf"]),
    ("public.mp3", &["mp3"], &["audio/mpeg", "audio/mp3"]),
    ("com.apple.m4a-audio", &["m4a"], &["audio/x-m4a", "audio/mp4"]),
    ("public.mpeg-4", &["mp4", "mpeg4"], &["video/mp4"]),
    ("com.apple.quicktime-movie", &["mov", "qt"], &["video/quicktime"]),
    ("com.microsoft.waveform-audio", &["wav", "wave"], &["audio/wav", "audio/x-wav"]),
    ("public.aiff-audio", &["aif", "aiff"], &["audio/aiff", "audio/x-aiff"]),
    ("com.apple.coreaudio-format", &["caf"], &["audio/x-caf"]),
    ("com.pkware.zip-archive", &["zip"], &["application/zip"]),
    ("org.gnu.gnu-zip-archive", &["gz", "gzip"], &["application/x-gzip"]),
    ("com.apple.property-list", &["plist"], &[]),
    ("public.comma-separated-values-text", &["csv"], &["text/csv"]),
];

fn dynamic_uti(class: &str, tag: &str) -> String {
    let alphabet = b"abcdefghkmnpqrstuvwxyz0123456789";
    let src = format!("?0={}:1={tag}", if class == "public.mime-type" { "7" } else { "1" });
    let mut out = String::from("dyn.a");
    let mut acc = 0u32;
    let mut bits = 0u32;
    for b in src.bytes() {
        acc = (acc << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(alphabet[((acc >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(alphabet[((acc << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn create_preferred_identifier(m: &mut Machine) {
    let (class, tag, _conforming): (Id, Id, Id) = m.args();
    let c = to_rust(m, class);
    let t = to_rust(m, tag).to_ascii_lowercase();
    let found = UTIS.iter().find(|(_, exts, mimes)| match c.as_str() {
        "public.filename-extension" => exts.contains(&t.as_str()),
        "public.mime-type" => mimes.contains(&t.as_str()),
        _ => false,
    });
    let uti = match found {
        Some((u, _, _)) => u.to_string(),
        None => dynamic_uti(&c, &t),
    };
    let r = new_string(m, &uti);
    m.ret_u32(r);
}

fn copy_preferred_tag(m: &mut Machine) {
    let (uti, class): (Id, Id) = m.args();
    let u = to_rust(m, uti);
    let c = to_rust(m, class);
    let tag = UTIS.iter().find(|(x, _, _)| *x == u).and_then(|(_, exts, mimes)| match c.as_str() {
        "public.filename-extension" => exts.first().copied(),
        "public.mime-type" => mimes.first().copied(),
        _ => None,
    });
    let r = match tag {
        Some(t) => new_string(m, t),
        None => NIL,
    };
    m.ret_u32(r);
}

fn cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = get_or_constant(m, s);
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, o);
    p
}

macro_rules! sec_constants {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { cell(m, $v) })*
    };
}

sec_constants! {
    k_class => "class",
    k_class_generic => "genp",
    k_class_internet => "inet",
    k_account => "acct",
    k_service => "svce",
    k_generic => "gena",
    k_label => "labl",
    k_description => "desc",
    k_comment => "icmt",
    k_access_group => "agrp",
    k_accessible => "pdmn",
    k_accessible_always => "dk",
    k_accessible_unlocked => "ak",
    k_accessible_first_unlock => "ck",
    k_accessible_always_device => "dku",
    k_accessible_unlocked_device => "aku",
    k_accessible_first_unlock_device => "cku",
    k_match_limit => "m_Limit",
    k_match_limit_one => "m_LimitOne",
    k_match_limit_all => "m_LimitAll",
    k_return_data => "r_Data",
    k_return_attributes => "r_Attributes",
    k_return_ref => "r_Ref",
    k_return_persistent_ref => "r_PersistentRef",
    k_value_data => "v_Data",
    k_server => "srvr",
    k_protocol => "ptcl",
    k_auth_type => "atyp",
    k_auth_type_default => "dflt",
    k_security_domain => "sdmn",
    k_attr_type => "type",
    k_attr_port => "port",
    k_attr_path => "path",
    k_attr_creator => "crtr",
    k_attr_creation_date => "cdat",
    k_attr_modification_date => "mdat",
    k_attr_invisible => "invi",
    k_attr_negative => "nega",
    k_value_ref => "v_Ref",
    k_value_persistent_ref => "v_PersistentRef",
    k_tag_extension => "public.filename-extension",
    k_tag_mime => "public.mime-type",
}

fn random_copy_bytes(m: &mut Machine) {
    let (_rnd, n, buf): (GuestPtr, u32, GuestPtr) = m.args();
    let mut i = 0;
    while i < n {
        for b in crate::libc::stdlib::arc4_next(m).to_le_bytes() {
            if i < n {
                m.mem_mut().write_u8(buf + i, b);
                i += 1;
            }
        }
    }
    m.ret_i32(0);
}

fn k_random_default(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, 0);
    p
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_SecRandomCopyBytes", random_copy_bytes),
    ("_SecItemAdd", item_add),
    ("_SecItemCopyMatching", item_copy_matching),
    ("_SecItemUpdate", item_update),
    ("_SecItemDelete", item_delete),
    ("_UTTypeCreatePreferredIdentifierForTag", create_preferred_identifier),
    ("_UTTypeCopyPreferredTagWithClass", copy_preferred_tag),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kSecRandomDefault", k_random_default),
    ("_kSecClass", k_class),
    ("_kSecClassGenericPassword", k_class_generic),
    ("_kSecClassInternetPassword", k_class_internet),
    ("_kSecAttrAccount", k_account),
    ("_kSecAttrService", k_service),
    ("_kSecAttrGeneric", k_generic),
    ("_kSecAttrLabel", k_label),
    ("_kSecAttrDescription", k_description),
    ("_kSecAttrComment", k_comment),
    ("_kSecAttrAccessGroup", k_access_group),
    ("_kSecAttrAccessible", k_accessible),
    ("_kSecAttrAccessibleAlways", k_accessible_always),
    ("_kSecAttrAccessibleWhenUnlocked", k_accessible_unlocked),
    ("_kSecAttrAccessibleAfterFirstUnlock", k_accessible_first_unlock),
    ("_kSecAttrAccessibleAlwaysThisDeviceOnly", k_accessible_always_device),
    ("_kSecAttrAccessibleWhenUnlockedThisDeviceOnly", k_accessible_unlocked_device),
    ("_kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly", k_accessible_first_unlock_device),
    ("_kSecMatchLimit", k_match_limit),
    ("_kSecMatchLimitOne", k_match_limit_one),
    ("_kSecMatchLimitAll", k_match_limit_all),
    ("_kSecReturnData", k_return_data),
    ("_kSecReturnAttributes", k_return_attributes),
    ("_kSecReturnRef", k_return_ref),
    ("_kSecReturnPersistentRef", k_return_persistent_ref),
    ("_kSecValueData", k_value_data),
    ("_kSecAttrServer", k_server),
    ("_kSecAttrProtocol", k_protocol),
    ("_kSecAttrAuthenticationType", k_auth_type),
    ("_kSecAttrAuthenticationTypeDefault", k_auth_type_default),
    ("_kSecAttrSecurityDomain", k_security_domain),
    ("_kSecAttrType", k_attr_type),
    ("_kSecAttrPort", k_attr_port),
    ("_kSecAttrPath", k_attr_path),
    ("_kSecAttrCreator", k_attr_creator),
    ("_kSecAttrCreationDate", k_attr_creation_date),
    ("_kSecAttrModificationDate", k_attr_modification_date),
    ("_kSecAttrIsInvisible", k_attr_invisible),
    ("_kSecAttrIsNegative", k_attr_negative),
    ("_kSecValueRef", k_value_ref),
    ("_kSecValuePersistentRef", k_value_persistent_ref),
    ("_kUTTagClassFilenameExtension", k_tag_extension),
    ("_kUTTagClassMIMEType", k_tag_mime),
];
