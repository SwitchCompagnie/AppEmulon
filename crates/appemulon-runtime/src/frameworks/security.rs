use crate::foundation::plist::{from_plist, to_plist};
use crate::foundation::string::{get_or_constant, new_string, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, ClassTemplate, Id, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use plist::{Dictionary, Value};

const ERR_SUCCESS: i32 = 0;
const ERR_PARAM: i32 = -50;
const ERR_DUPLICATE: i32 = -25299;
const ERR_NOT_FOUND: i32 = -25300;
const ERR_AUTH_FAILED: i32 = -25293;
const ERR_BAD_REQ: i32 = -909;
const ACCESSIBILITIES: &[&str] = &["dk", "ak", "ck", "dku", "aku", "cku", "akpu"];
const AC_USER_AUTH: u32 = 1 | 2 | 8 | 16 | 1 << 31;
const AC_VALID: u32 = AC_USER_AUTH | 1 << 14 | 1 << 15 | 1 << 30;
const ASSOCIATED_DOMAINS: &str = "com.apple.developer.associated-domains";

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(with = "crate::savestate::opt_plist_dicts")]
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

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AccessControlData {
    protection: String,
    flags: u32,
}

fn dict_arg(m: &mut Machine, d: Id) -> Option<Dictionary> {
    if d == NIL || !objc::is_kind_of(m, d, "NSDictionary") {
        return None;
    }
    let mut out = Dictionary::new();
    for (k, v) in crate::foundation::dictionary::entries(m, d) {
        if !objc::is_kind_of(m, k, "NSString") {
            return None;
        }
        let key = to_rust(m, k);
        let val = match m.objc.host::<AccessControlData>(v) {
            Some(a) => Value::Dictionary(Dictionary::from_iter([("prot".to_string(), Value::String(a.protection.clone())), ("flags".to_string(), Value::Integer(a.flags.into()))])),
            None => to_plist(m, v)?,
        };
        out.insert(key, val);
    }
    Some(out)
}

fn access_control_parts(v: &Value) -> Option<(String, u32)> {
    let d = v.as_dictionary()?;
    Some((d.get("prot")?.as_string()?.to_string(), d.get("flags")?.as_unsigned_integer()? as u32))
}

fn primary_keys(class: &str) -> &'static [&'static str] {
    match class {
        "genp" => &["acct", "svce", "agrp"],
        "inet" => &["acct", "sdmn", "srvr", "ptcl", "atyp", "port", "path", "agrp"],
        "keys" => &["atag", "type", "kcls", "klbl", "agrp"],
        _ => &["agrp", "labl"],
    }
}

const SYNC: &str = "sync";
const SYNC_ANY: &str = "syna";
const PREF: &str = "pref";
const PREF_TAG: &[u8] = b"appemulon-keychain-item:";

#[derive(serde::Serialize, serde::Deserialize)]
pub struct KeyData {
    pub bytes: Vec<u8>,
    pub key_type: String,
    #[serde(default)]
    pub private: bool,
}

fn persistent_ref_bytes(item: &Dictionary) -> Option<Vec<u8>> {
    match item.get(PREF) {
        Some(Value::String(s)) => Some([PREF_TAG, s.as_bytes()].concat()),
        _ => None,
    }
}

fn matches(item: &Dictionary, query: &Dictionary) -> bool {
    if let Some(Value::Data(r)) = query.get("v_PersistentRef") {
        if persistent_ref_bytes(item).as_ref() != Some(r) {
            return false;
        }
    }
    if let Some(Value::Array(list)) = query.get("m_ItemList") {
        let Some(own) = persistent_ref_bytes(item) else { return false };
        if !list.iter().any(|v| matches!(v, Value::Data(d) if *d == own)) {
            return false;
        }
    }
    let any_sync = matches!(query.get(SYNC), Some(Value::String(s)) if s == SYNC_ANY);
    if !any_sync && flag(query, SYNC) != flag(item, SYNC) {
        return false;
    }
    let fold = flag(query, "m_CaseInsensitive");
    query.iter().filter(|(k, _)| !is_control(k) && k.as_str() != "v_PersistentRef" && k.as_str() != SYNC).all(|(k, v)| match (item.get(k), v) {
        (Some(Value::String(a)), Value::String(b)) if fold => a.to_lowercase() == b.to_lowercase(),
        (got, _) => got == Some(v),
    })
}

const CERTIFICATE_MATCHES: &[(&str, &str)] = &[
    ("m_Issuers", "kSecMatchIssuers"),
    ("m_EmailAddressIfPresent", "kSecMatchEmailAddressIfPresent"),
    ("m_SubjectContains", "kSecMatchSubjectContains"),
    ("m_TrustedOnly", "kSecMatchTrustedOnly"),
    ("m_ValidOnDate", "kSecMatchValidOnDate"),
];

fn next_pref(m: &mut Machine) -> String {
    let used: Vec<u64> = items(m).iter().filter_map(|it| match it.get(PREF) {
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }).collect();
    (used.into_iter().max().unwrap_or(0) + 1).to_string()
}

fn key_object(m: &mut Machine, item: &Dictionary) -> Id {
    let class = match item.get("class") {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    if class != "keys" {
        m.crash(&format!("SecItem: kSecReturnRef for keychain class '{class}' is not implemented yet"));
    }
    let bytes = match item.get("v_Data") {
        Some(Value::Data(d)) => d.clone(),
        _ => Vec::new(),
    };
    let key_type = match item.get("type") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Integer(i)) => i.as_signed().unwrap_or(0).to_string(),
        _ => String::new(),
    };
    let private = matches!(item.get("kcls"), Some(Value::String(s)) if s == "1");
    let cls = objc::class_named(m, "SecKey");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, KeyData { bytes, key_type, private });
    o
}

fn item_result(m: &mut Machine, item: &Dictionary, data: bool, attrs: bool, want_ref: bool, pref: bool) -> Id {
    let wanted = [data, attrs, want_ref, pref].iter().filter(|x| **x).count();
    if wanted == 1 && !attrs {
        if data {
            let v = item.get("v_Data").cloned().unwrap_or(Value::Data(Vec::new()));
            return from_plist(m, &v, false);
        }
        if pref {
            let v = Value::Data(persistent_ref_bytes(item).unwrap_or_default());
            return from_plist(m, &v, false);
        }
        return key_object(m, item);
    }
    let mut d: Dictionary = if attrs {
        item.iter().filter(|(k, _)| k.as_str() != "v_Data" && k.as_str() != PREF).map(|(k, v)| (k.clone(), v.clone())).collect()
    } else {
        Dictionary::new()
    };
    if attrs && !d.contains_key("class") {
        d.insert("class".into(), Value::String("genp".into()));
    }
    if data {
        d.insert("v_Data".into(), item.get("v_Data").cloned().unwrap_or(Value::Data(Vec::new())));
    }
    if pref {
        d.insert("v_PersistentRef".into(), Value::Data(persistent_ref_bytes(item).unwrap_or_default()));
    }
    let r = from_plist(m, &Value::Dictionary(d), true);
    if want_ref {
        let k = key_object(m, item);
        let key = get_or_constant(m, "v_Ref");
        objc::msg(m, r, "setObject:forKey:", &[k, key]);
        objc::release(m, k);
    }
    r
}

fn find(m: &mut Machine, query: &Dictionary) -> Vec<usize> {
    if let Some((_, name)) = CERTIFICATE_MATCHES.iter().find(|(k, _)| query.contains_key(*k)) {
        m.crash(&format!("SecItem: matching certificates with {name} is not implemented yet"));
    }
    if matches!(query.get("m_ItemList"), Some(v) if !matches!(v, Value::Array(a) if a.iter().all(|x| matches!(x, Value::Data(_))))) {
        m.crash("SecItem: kSecMatchItemList with item references is not implemented yet (persistent references are)");
    }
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
    let want_ref = flag(query, "r_Ref");
    let want_pref = flag(query, "r_PersistentRef");
    if !want_data && !want_attrs && !want_ref && !want_pref {
        return NIL;
    }
    let all = matches!(query.get("m_Limit"), Some(Value::String(s)) if s == "m_LimitAll");
    let picked: Vec<Dictionary> = idx.iter().take(if all { usize::MAX } else { 1 }).map(|i| items(m)[*i].clone()).collect();
    let results: Vec<Id> = picked.iter().map(|it| item_result(m, it, want_data, want_attrs, want_ref, want_pref)).collect();
    if all {
        let a = crate::foundation::array::new_array(m, &results);
        for r in results {
            objc::release(m, r);
        }
        a
    } else {
        results.first().copied().unwrap_or(NIL)
    }
}

fn der_length(b: &[u8], i: &mut usize) -> Option<usize> {
    let first = *b.get(*i)?;
    *i += 1;
    if first < 0x80 {
        return Some(first as usize);
    }
    let n = (first & 0x7f) as usize;
    let mut len = 0usize;
    for _ in 0..n {
        len = (len << 8) | *b.get(*i)? as usize;
        *i += 1;
    }
    Some(len)
}

fn der_integer<'a>(b: &'a [u8], i: &mut usize) -> Option<&'a [u8]> {
    if *b.get(*i)? != 0x02 {
        return None;
    }
    *i += 1;
    let len = der_length(b, i)?;
    let v = b.get(*i..*i + len)?;
    *i += len;
    let skip = v.iter().take_while(|x| **x == 0).count();
    Some(&v[skip..])
}

fn rsa_public_key(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut i = 0;
    if *b.first()? != 0x30 {
        return None;
    }
    i += 1;
    der_length(b, &mut i)?;
    let n = der_integer(b, &mut i)?;
    let e = der_integer(b, &mut i)?;
    Some((n, e))
}

fn limbs(be: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(be.len() / 4 + 1);
    for chunk in be.rchunks(4) {
        let mut v = 0u32;
        for b in chunk {
            v = (v << 8) | *b as u32;
        }
        out.push(v);
    }
    out
}

fn to_be(l: &[u32], len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    for (i, limb) in l.iter().enumerate() {
        for k in 0..4 {
            let pos = i * 4 + k;
            if pos < len {
                out[len - 1 - pos] = (limb >> (8 * k)) as u8;
            }
        }
    }
    out
}

fn big_mul(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = vec![0u32; a.len() + b.len()];
    for (i, x) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, y) in b.iter().enumerate() {
            let t = out[i + j] as u64 + (*x as u64) * (*y as u64) + carry;
            out[i + j] = t as u32;
            carry = t >> 32;
        }
        out[i + b.len()] = carry as u32;
    }
    out
}

fn big_ge(a: &[u32], b: &[u32]) -> bool {
    for i in (0..a.len().max(b.len())).rev() {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    true
}

fn big_sub(a: &mut [u32], b: &[u32]) {
    let mut borrow = 0i64;
    for (i, limb) in a.iter_mut().enumerate() {
        let t = *limb as i64 - b.get(i).copied().unwrap_or(0) as i64 - borrow;
        borrow = if t < 0 { 1 } else { 0 };
        *limb = t.rem_euclid(1 << 32) as u32;
    }
}

fn big_mod(x: &[u32], n: &[u32]) -> Vec<u32> {
    let mut r = vec![0u32; n.len() + 1];
    for i in (0..x.len() * 32).rev() {
        let mut carry = (x[i / 32] >> (i % 32)) & 1;
        for limb in r.iter_mut() {
            let next = *limb >> 31;
            *limb = (*limb << 1) | carry;
            carry = next;
        }
        if big_ge(&r, n) {
            big_sub(&mut r, n);
        }
    }
    r.truncate(n.len());
    r
}

fn mod_pow(base: &[u8], exp: &[u8], modulus: &[u8]) -> Vec<u8> {
    let n = limbs(modulus);
    let b = big_mod(&limbs(base), &n);
    let mut result = big_mod(&[1], &n);
    for byte in exp {
        for bit in (0..8).rev() {
            result = big_mod(&big_mul(&result, &result), &n);
            if (byte >> bit) & 1 == 1 {
                result = big_mod(&big_mul(&result, &b), &n);
            }
        }
    }
    to_be(&result, modulus.len())
}

pub fn digest_info(padding: u32) -> Option<&'static [u8]> {
    Some(match padding {
        1 => &[],
        0x8001 => &[0x30, 0x20, 0x30, 0x0c, 0x06, 0x08, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x02, 0x05, 0x05, 0x00, 0x04, 0x10],
        0x8002 => &[0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14],
        0x8003 => &[0x30, 0x2d, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x04, 0x05, 0x00, 0x04, 0x1c],
        0x8004 => &[0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05, 0x00, 0x04, 0x20],
        0x8005 => &[0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02, 0x05, 0x00, 0x04, 0x30],
        0x8006 => &[0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03, 0x05, 0x00, 0x04, 0x40],
        _ => return None,
    })
}

const ERR_SSL_CRYPTO: i32 = -9809;

fn key_raw_verify(m: &mut Machine) {
    let (key, padding, data, data_len, sig, sig_len): (Id, u32, GuestPtr, u32, GuestPtr, u32) = m.args();
    let Some((bytes, key_type)) = m.objc.host::<KeyData>(key).map(|k| (k.bytes.clone(), k.key_type.clone())) else {
        m.crash(&format!("SecKeyRawVerify on {key:#x}, which is not a SecKey"));
    };
    if key_type != "42" {
        m.crash(&format!("SecKeyRawVerify for key type '{key_type}' is not implemented yet"));
    }
    let Some((n, e)) = rsa_public_key(&bytes) else {
        m.crash("SecKeyRawVerify: the key data is not a PKCS#1 RSA public key");
    };
    let signed = m.mem().bytes(data, data_len).to_vec();
    let signature = m.mem().bytes(sig, sig_len).to_vec();
    if signature.len() != n.len() || !big_ge(&limbs(n), &limbs(&signature)) || limbs(n) == limbs(&signature) {
        m.ret_i32(ERR_SSL_CRYPTO);
        return;
    }
    let em = mod_pow(&signature, e, n);
    let ok = if padding == 0 {
        em.ends_with(&signed) && em[..em.len() - signed.len()].iter().all(|b| *b == 0)
    } else {
        let Some(prefix) = digest_info(padding) else {
            m.crash(&format!("SecKeyRawVerify with padding {padding:#x} is not implemented yet"));
        };
        let t: Vec<u8> = [prefix, signed.as_slice()].concat();
        em.len() >= t.len() + 11 && {
            let ps = em.len() - t.len() - 3;
            em[0] == 0 && em[1] == 1 && em[2..2 + ps].iter().all(|b| *b == 0xff) && em[2 + ps] == 0 && em[3 + ps..] == t[..]
        }
    };
    m.ret_i32(if ok { ERR_SUCCESS } else { ERR_SSL_CRYPTO });
}

fn der_element(b: &[u8], i: &mut usize) -> Option<(u8, usize, usize)> {
    let tag = *b.get(*i)?;
    *i += 1;
    let len = der_length(b, i)?;
    let start = *i;
    if start.checked_add(len)? > b.len() {
        return None;
    }
    *i = start + len;
    Some((tag, start, len))
}

fn certificate_fields(der: &[u8]) -> Option<Vec<(u8, usize, usize)>> {
    let mut i = 0;
    let (tag, start, len) = der_element(der, &mut i)?;
    if tag != 0x30 || start + len != der.len() {
        return None;
    }
    let mut j = start;
    let (tbs_tag, tbs_start, tbs_len) = der_element(der, &mut j)?;
    if tbs_tag != 0x30 {
        return None;
    }
    let (alg_tag, _, _) = der_element(der, &mut j)?;
    let (sig_tag, _, _) = der_element(der, &mut j)?;
    if alg_tag != 0x30 || sig_tag != 0x03 || j != start + len {
        return None;
    }
    let mut k = tbs_start;
    let mut fields = Vec::new();
    while k < tbs_start + tbs_len {
        fields.push(der_element(der, &mut k)?);
    }
    if fields.first().map(|f| f.0) == Some(0xa0) {
        fields.remove(0);
    }
    if fields.len() < 6 {
        return None;
    }
    Some(fields)
}

fn name_attribute(der: &[u8], name: (usize, usize), oid: &[u8]) -> Option<String> {
    let mut i = name.0;
    while i < name.0 + name.1 {
        let (_, set_start, set_len) = der_element(der, &mut i)?;
        let mut j = set_start;
        while j < set_start + set_len {
            let (_, seq_start, _) = der_element(der, &mut j)?;
            let mut k = seq_start;
            let (oid_tag, oid_start, oid_len) = der_element(der, &mut k)?;
            let (value_tag, value_start, value_len) = der_element(der, &mut k)?;
            if oid_tag == 0x06 && &der[oid_start..oid_start + oid_len] == oid {
                let bytes = &der[value_start..value_start + value_len];
                return Some(match value_tag {
                    0x1e => {
                        let units: Vec<u16> = bytes.chunks(2).map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect();
                        String::from_utf16_lossy(&units)
                    }
                    _ => String::from_utf8_lossy(bytes).into_owned(),
                });
            }
        }
    }
    None
}

fn cert_der(m: &mut Machine, cert: Id, func: &str) -> Vec<u8> {
    match m.objc.host::<crate::frameworks::sectrust::CertificateData>(cert) {
        Some(c) => c.der.clone(),
        None => m.crash(&format!("{func} on {cert:#x}, which is not a SecCertificate")),
    }
}

fn certificate_copy_subject_summary(m: &mut Machine) {
    let (cert,): (Id,) = m.args();
    let der = cert_der(m, cert, "SecCertificateCopySubjectSummary");
    let Some(fields) = certificate_fields(&der) else {
        m.ret_u32(NIL);
        return;
    };
    let subject = (fields[4].1, fields[4].2);
    let summary = [&[0x55u8, 0x04, 0x03][..], &[0x55, 0x04, 0x0b], &[0x55, 0x04, 0x0a]]
        .iter()
        .find_map(|oid| name_attribute(&der, subject, oid));
    let r = match summary {
        Some(s) => new_string(m, &s),
        None => NIL,
    };
    m.ret_u32(r);
}

fn key_block_size(m: &mut Machine) {
    let (key,): (Id,) = m.args();
    let Some(k) = m.objc.host::<KeyData>(key) else {
        m.crash(&format!("SecKeyGetBlockSize on {key:#x}, which is not a SecKey"));
    };
    if k.key_type != "42" {
        let t = k.key_type.clone();
        m.crash(&format!("SecKeyGetBlockSize for key type '{t}' is not implemented yet"));
    }
    let Some(n) = super::sectrust::parse_rsa_key(&k.bytes).map(|r| r.size()) else {
        m.crash("SecKeyGetBlockSize: the key data is not a PKCS#1 RSA key");
    };
    m.ret_u32(n as u32);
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
    if matches!(d.get(SYNC), Some(Value::String(s)) if s == SYNC_ANY) {
        m.ret_i32(ERR_PARAM);
        return;
    }
    if let Some(ac) = d.get("accc") {
        let Some((prot, flags)) = access_control_parts(ac).filter(|_| !d.contains_key("pdmn")) else {
            m.ret_i32(ERR_PARAM);
            return;
        };
        if flags & AC_USER_AUTH != 0 {
            m.ret_i32(ERR_AUTH_FAILED);
            return;
        }
        d.insert("pdmn".to_string(), Value::String(prot));
    }
    if !d.contains_key("agrp") {
        if let Some(g) = m.bundle.keychain_access_group() {
            d.insert("agrp".to_string(), Value::String(g));
        }
    }
    let key: Dictionary = d.iter().filter(|(k, _)| k.as_str() == "class" || primary_keys(&class).contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    let dup = items(m).iter().any(|it| {
        primary_keys(&class).iter().all(|k| it.get(*k) == key.get(*k)) && it.get("class") == key.get("class") && flag(it, SYNC) == flag(&d, SYNC)
    });
    if dup {
        m.ret_i32(ERR_DUPLICATE);
        return;
    }
    let mut stored: Dictionary = d.iter().filter(|(k, _)| !is_control(k) || k.as_str() == "v_Data").map(|(k, v)| (k.clone(), v.clone())).collect();
    let pref = next_pref(m);
    stored.insert(PREF.to_string(), Value::String(pref));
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

pub fn mime_for_extension(ext: &str) -> Option<&'static str> {
    let ext = ext.to_ascii_lowercase();
    UTIS.iter().find(|(_, exts, _)| exts.contains(&ext.as_str())).and_then(|(_, _, mimes)| mimes.first().copied())
}

pub fn uti_for_extension(ext: &str) -> String {
    let ext = ext.to_ascii_lowercase();
    match UTIS.iter().find(|(_, exts, _)| exts.contains(&ext.as_str())) {
        Some((u, _, _)) => u.to_string(),
        None => dynamic_uti("public.filename-extension", &ext),
    }
}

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
    k_class_key => "keys",
    k_class_identity => "idnt",
    k_attr_key_type => "type",
    k_attr_key_type_rsa => "42",
    k_attr_application_tag => "atag",
    k_account => "acct",
    k_service => "svce",
    k_generic => "gena",
    k_label => "labl",
    k_description => "desc",
    k_comment => "icmt",
    k_access_group => "agrp",
    k_synchronizable => "sync",
    k_synchronizable_any => "syna",
    k_use_no_authentication_ui => "u_NoAuthUI",
    k_use_operation_prompt => "u_OpPrompt",
    k_accessible => "pdmn",
    k_accessible_always => "dk",
    k_accessible_unlocked => "ak",
    k_accessible_first_unlock => "ck",
    k_accessible_always_device => "dku",
    k_accessible_unlocked_device => "aku",
    k_accessible_first_unlock_device => "cku",
    k_match_limit => "m_Limit",
    k_match_policy => "m_Policy",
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
    k_attr_key_class => "kcls",
    k_attr_key_class_public => "0",
    k_attr_key_class_private => "1",
    k_attr_key_class_symmetric => "2",
    k_attr_key_size => "bsiz",
    k_attr_effective_key_size => "esiz",
    k_attr_permanent => "perm",
    k_attr_application_label => "klbl",
    k_attr_can_encrypt => "encr",
    k_attr_can_decrypt => "decr",
    k_attr_can_sign => "sign",
    k_attr_can_verify => "vrfy",
    k_private_key_attrs => "private",
    k_public_key_attrs => "public",
    k_value_persistent_ref => "v_PersistentRef",
    k_tag_extension => "public.filename-extension",
    k_tag_mime => "public.mime-type",
    k_class_certificate => "cert",
    k_match_item_list => "m_ItemList",
    k_match_case_insensitive => "m_CaseInsensitive",
    k_match_issuers => "m_Issuers",
    k_match_email => "m_EmailAddressIfPresent",
    k_match_subject_contains => "m_SubjectContains",
    k_match_trusted_only => "m_TrustedOnly",
    k_match_valid_on_date => "m_ValidOnDate",
    k_accessible_passcode_device => "akpu",
    k_auth_ntlm => "ntlm",
    k_auth_msn => "msna",
    k_auth_dpa => "dpaa",
    k_auth_rpa => "rpaa",
    k_auth_http_basic => "http",
    k_auth_http_digest => "httd",
    k_auth_html_form => "form",
    k_protocol_afp => "afp ",
    k_protocol_appletalk => "atlk",
    k_protocol_ftp => "ftp ",
    k_protocol_ftp_account => "ftpa",
    k_protocol_http => "http",
    k_protocol_irc => "irc ",
    k_protocol_nntp => "nntp",
    k_protocol_pop3 => "pop3",
    k_protocol_smtp => "smtp",
    k_protocol_socks => "sox ",
    k_protocol_imap => "imap",
    k_protocol_ldap => "ldap",
    k_protocol_telnet => "teln",
    k_protocol_ssh => "ssh ",
    k_protocol_ftps => "ftps",
    k_protocol_https => "htps",
    k_protocol_http_proxy => "htpx",
    k_protocol_https_proxy => "htsx",
    k_protocol_ftp_proxy => "ftpx",
    k_protocol_smb => "smb ",
    k_protocol_rtsp => "rtsp",
    k_protocol_rtsp_proxy => "rtsx",
    k_protocol_daap => "daap",
    k_protocol_eppc => "eppc",
    k_protocol_ipp => "ipp ",
    k_protocol_nntps => "ntps",
    k_protocol_ldaps => "ldps",
    k_protocol_telnets => "tels",
    k_protocol_imaps => "imps",
    k_protocol_ircs => "ircs",
    k_protocol_pop3s => "pops",
    k_protocol_cifs => "cifs",
    k_access_control => "accc",
    k_shared_password => "spwd",
    k_import_passphrase => "passphrase",
    k_import_identity => "identity",
    k_import_trust => "trust",
    k_import_cert_chain => "chain",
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

pub fn new_key(m: &mut Machine, bytes: Vec<u8>, private: bool) -> Id {
    let cls = objc::class_named(m, "SecKey");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, KeyData { bytes, key_type: "42".to_string(), private });
    o
}

fn rsa_key_of(m: &mut Machine, key: Id, what: &str) -> (super::sectrust::RsaKey, bool) {
    let Some((bytes, key_type, private)) = m.objc.host::<KeyData>(key).map(|k| (k.bytes.clone(), k.key_type.clone(), k.private)) else {
        m.crash(&format!("{what} on {key:#x}, which is not a SecKey"));
    };
    if key_type != "42" {
        m.crash(&format!("{what} for key type '{key_type}' is not implemented yet"));
    }
    let Some(rsa) = super::sectrust::parse_rsa_key(&bytes) else {
        m.crash(&format!("{what}: the key data is not a PKCS#1 RSA key"));
    };
    (rsa, private)
}

const PADDING_NONE: u32 = 0;
const PADDING_PKCS1: u32 = 1;
const PADDING_OAEP: u32 = 2;

fn write_output(m: &mut Machine, out: GuestPtr, out_len: GuestPtr, bytes: &[u8]) -> i32 {
    if out == 0 || out_len == 0 {
        return ERR_PARAM;
    }
    let cap = m.mem().read_u32(out_len) as usize;
    if cap < bytes.len() {
        return ERR_PARAM;
    }
    m.mem_mut().write_bytes(out, bytes);
    m.mem_mut().write_u32(out_len, bytes.len() as u32);
    ERR_SUCCESS
}

fn key_encrypt(m: &mut Machine) {
    let (key, padding, plain, plain_len, cipher, cipher_len): (Id, u32, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let (rsa, _) = rsa_key_of(m, key, "SecKeyEncrypt");
    let k = rsa.size();
    let input = m.mem().bytes(plain, plain_len).to_vec();
    let em = match padding {
        PADDING_NONE => (input.len() <= k).then(|| super::sectrust::left_pad_block(&input, k)),
        PADDING_PKCS1 => super::sectrust::pkcs1_type2(k, &input),
        PADDING_OAEP => super::sectrust::oaep_sha1_pad(k, &input),
        other => m.crash(&format!("SecKeyEncrypt with padding {other:#x} is not implemented yet")),
    };
    let Some(out) = em.and_then(|em| super::sectrust::rsa_public_op(&rsa, &em)) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let r = write_output(m, cipher, cipher_len, &out);
    m.ret_i32(r);
}

fn key_decrypt(m: &mut Machine) {
    let (key, padding, cipher, cipher_len, plain, plain_len): (Id, u32, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let (rsa, private) = rsa_key_of(m, key, "SecKeyDecrypt");
    let input = m.mem().bytes(cipher, cipher_len).to_vec();
    if !private || input.len() != rsa.size() {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let Some(em) = super::sectrust::rsa_private_op(&rsa, &input) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let out = match padding {
        PADDING_NONE => Some(em.iter().copied().skip_while(|b| *b == 0).collect()),
        PADDING_PKCS1 => super::sectrust::pkcs1_type2_unpad(&em),
        PADDING_OAEP => super::sectrust::oaep_sha1_unpad(&em),
        other => m.crash(&format!("SecKeyDecrypt with padding {other:#x} is not implemented yet")),
    };
    let Some(out) = out else {
        m.ret_i32(ERR_SSL_CRYPTO);
        return;
    };
    let r = write_output(m, plain, plain_len, &out);
    m.ret_i32(r);
}

fn key_raw_sign(m: &mut Machine) {
    let (key, padding, data, data_len, sig, sig_len): (Id, u32, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let (rsa, private) = rsa_key_of(m, key, "SecKeyRawSign");
    if !private {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let k = rsa.size();
    let input = m.mem().bytes(data, data_len).to_vec();
    let em = if padding == PADDING_NONE {
        (input.len() <= k).then(|| super::sectrust::left_pad_block(&input, k))
    } else {
        let Some(prefix) = digest_info(padding) else {
            m.crash(&format!("SecKeyRawSign with padding {padding:#x} is not implemented yet"));
        };
        super::sectrust::pkcs1_type1(k, &[prefix, input.as_slice()].concat())
    };
    let Some(out) = em.and_then(|em| super::sectrust::rsa_private_op(&rsa, &em)) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let r = write_output(m, sig, sig_len, &out);
    m.ret_i32(r);
}

fn number_attr(v: Option<&Value>) -> Option<u32> {
    match v? {
        Value::Integer(i) => i.as_unsigned().map(|x| x as u32),
        Value::String(s) => s.parse().ok(),
        Value::Real(r) => Some(*r as u32),
        _ => None,
    }
}

fn key_generate_pair(m: &mut Machine) {
    let (params, public_out, private_out): (Id, GuestPtr, GuestPtr) = m.args();
    let Some(p) = dict_arg(m, params) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let key_type = match p.get("type") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Integer(i)) => i.as_signed().unwrap_or(0).to_string(),
        _ => String::new(),
    };
    if key_type != "42" {
        m.crash(&format!("SecKeyGeneratePair for key type '{key_type}' is not implemented yet"));
    }
    let Some(bits) = number_attr(p.get("bsiz")).filter(|b| (512..=4096).contains(b) && b % 8 == 0) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let Some((public, private)) = super::sectrust::generate_rsa(bits) else {
        m.crash("SecKeyGeneratePair: the host random number generator failed");
    };
    let label = Value::Data(<sha1::Sha1 as sha1::Digest>::digest(&public).to_vec());
    let common: Dictionary = p.iter().filter(|(k, _)| !is_control(k) && k.as_str() != "public" && k.as_str() != "private" && k.as_str() != "perm").map(|(k, v)| (k.clone(), v.clone())).collect();
    let top_permanent = flag(&p, "perm");
    let mut saved = false;
    for (side, der, class, out) in [("public", public, "0", public_out), ("private", private, "1", private_out)] {
        let attrs = match p.get(side) {
            Some(Value::Dictionary(d)) => d.clone(),
            _ => Dictionary::new(),
        };
        let permanent = if attrs.contains_key("perm") { flag(&attrs, "perm") } else { top_permanent };
        if permanent {
            let mut item = common.clone();
            for (k, v) in attrs.iter().filter(|(k, _)| !is_control(k) && k.as_str() != "perm") {
                item.insert(k.clone(), v.clone());
            }
            item.insert("class".into(), Value::String("keys".into()));
            item.insert("type".into(), Value::String("42".into()));
            item.insert("kcls".into(), Value::String(class.into()));
            item.insert("bsiz".into(), Value::Integer(bits.into()));
            item.insert("esiz".into(), Value::Integer(bits.into()));
            item.insert("klbl".into(), label.clone());
            item.insert("perm".into(), Value::Boolean(true));
            if !item.contains_key("agrp") {
                if let Some(g) = m.bundle.keychain_access_group() {
                    item.insert("agrp".into(), Value::String(g));
                }
            }
            item.insert("v_Data".into(), Value::Data(der.clone()));
            let pref = next_pref(m);
            item.insert(PREF.into(), Value::String(pref));
            items(m).push(item);
            saved = true;
        }
        let k = new_key(m, der, class == "1");
        if out != 0 {
            m.mem_mut().write_u32(out, k);
        } else {
            objc::release(m, k);
        }
    }
    if saved {
        save(m);
    }
    m.ret_i32(ERR_SUCCESS);
}

fn osstatus_error(m: &mut Machine, code: i32, desc: &str) -> Id {
    crate::foundation::error::new_error(m, "NSOSStatusErrorDomain", code, desc)
}

fn access_control_create(m: &mut Machine) {
    let (_alloc, protection, flags, error): (GuestPtr, Id, u32, GuestPtr) = m.args();
    let prot = if protection != NIL && objc::is_kind_of(m, protection, "NSString") { Some(to_rust(m, protection)) } else { None };
    let failure = match &prot {
        Some(p) if ACCESSIBILITIES.contains(&p.as_str()) => (flags & !AC_VALID != 0).then(|| format!("SecAccessControl: invalid flags {flags:#x}")),
        Some(p) => Some(format!("SecAccessControl: invalid protection {p}")),
        None => Some("SecAccessControl: invalid protection".to_string()),
    };
    if let Some(desc) = failure {
        if error != 0 {
            let e = osstatus_error(m, ERR_PARAM, &desc);
            let e = objc::retain(m, e);
            m.mem_mut().write_u32(error, e);
        }
        m.ret_u32(NIL);
        return;
    }
    let cls = objc::class_named(m, "SecAccessControl");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, AccessControlData { protection: prot.unwrap_or_default(), flags });
    m.ret_u32(o);
}

fn web_credential_domains(m: &Machine) -> Vec<(String, Option<u16>)> {
    let Some(e) = m.bundle.entitlements() else {
        return Vec::new();
    };
    let Some(Value::Array(list)) = e.get(ASSOCIATED_DOMAINS) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| v.as_string())
        .filter_map(|s| s.strip_prefix("webcredentials:"))
        .map(|s| s.split('?').next().unwrap_or(s))
        .map(|s| match s.rsplit_once(':') {
            Some((h, p)) if p.parse::<u16>().is_ok() => (h.to_ascii_lowercase(), p.parse().ok()),
            _ => (s.to_ascii_lowercase(), None),
        })
        .collect()
}

fn entitled_for(domains: &[(String, Option<u16>)], fqdn: &str) -> bool {
    let (host, port) = match fqdn.rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok() => (h.to_ascii_lowercase(), p.parse().ok()),
        _ => (fqdn.to_ascii_lowercase(), None),
    };
    domains.iter().any(|(d, p)| {
        let host_ok = match d.strip_prefix("*.") {
            Some(base) => host == base || host.ends_with(&format!(".{base}")),
            None => *d == host,
        };
        host_ok && *p == port
    })
}

fn web_credential_error(m: &mut Machine, fqdn: Option<&str>) -> Id {
    let domains = web_credential_domains(m);
    match fqdn {
        Some(f) if !entitled_for(&domains, f) => osstatus_error(m, ERR_BAD_REQ, &format!("{f} not found in {ASSOCIATED_DOMAINS} entitlement")),
        None if domains.is_empty() => osstatus_error(m, ERR_BAD_REQ, &format!("no webcredentials domains in {ASSOCIATED_DOMAINS} entitlement")),
        Some(f) => osstatus_error(m, ERR_AUTH_FAILED, &format!("{f} is not an approved web credentials domain for this app")),
        None => osstatus_error(m, ERR_NOT_FOUND, "no matching shared web credentials"),
    }
}

fn add_shared_web_credential(m: &mut Machine) {
    let (fqdn, _account, _password, completion): (Id, Id, Id, GuestPtr) = m.args();
    let f = if fqdn == NIL { None } else { Some(to_rust(m, fqdn)) };
    let err = match f {
        None => osstatus_error(m, ERR_PARAM, "No fqdn present"),
        Some(f) => web_credential_error(m, Some(&f)),
    };
    crate::foundation::runloop::call_block_later(m, completion, &[err]);
}

fn request_shared_web_credential(m: &mut Machine) {
    let (fqdn, _account, completion): (Id, Id, GuestPtr) = m.args();
    let f = if fqdn == NIL { None } else { Some(to_rust(m, fqdn)) };
    let err = web_credential_error(m, f.as_deref());
    crate::foundation::runloop::call_block_later(m, completion, &[NIL, err]);
}

pub fn shared_web_password(mut next: impl FnMut() -> u32) -> String {
    const LOWER: &[u8] = b"abcdefghkmnopqrstuvwxyz";
    const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    const DIGITS: &[u8] = b"3456789";
    let all: Vec<u8> = [LOWER, UPPER, DIGITS].concat();
    let mut chars: Vec<u8> = (0..12).map(|_| all[next() as usize % all.len()]).collect();
    let upper = next() as usize % 12;
    let mut digit = next() as usize % 11;
    if digit >= upper {
        digit += 1;
    }
    chars[upper] = UPPER[next() as usize % UPPER.len()];
    chars[digit] = DIGITS[next() as usize % DIGITS.len()];
    chars.chunks(3).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-")
}

fn create_shared_web_credential_password(m: &mut Machine) {
    let pw = shared_web_password(|| crate::libc::stdlib::arc4_next(m));
    let r = new_string(m, &pw);
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_SecAccessControlCreateWithFlags", access_control_create),
    ("_SecAddSharedWebCredential", add_shared_web_credential),
    ("_SecRequestSharedWebCredential", request_shared_web_credential),
    ("_SecCreateSharedWebCredentialPassword", create_shared_web_credential_password),
    ("_SecCertificateCopySubjectSummary", certificate_copy_subject_summary),
    ("_SecKeyGeneratePair", key_generate_pair),
    ("_SecKeyEncrypt", key_encrypt),
    ("_SecKeyDecrypt", key_decrypt),
    ("_SecKeyRawSign", key_raw_sign),
    ("_SecKeyGetBlockSize", key_block_size),
    ("_SecKeyRawVerify", key_raw_verify),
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
    ("_kSecClassKey", k_class_key),
    ("_kSecClassIdentity", k_class_identity),
    ("_kSecAttrKeyType", k_attr_key_type),
    ("_kSecAttrKeyTypeRSA", k_attr_key_type_rsa),
    ("_kSecAttrApplicationTag", k_attr_application_tag),
    ("_kSecClassInternetPassword", k_class_internet),
    ("_kSecAttrAccount", k_account),
    ("_kSecAttrService", k_service),
    ("_kSecAttrGeneric", k_generic),
    ("_kSecAttrLabel", k_label),
    ("_kSecAttrDescription", k_description),
    ("_kSecAttrComment", k_comment),
    ("_kSecAttrAccessGroup", k_access_group),
    ("_kSecAttrSynchronizable", k_synchronizable),
    ("_kSecAttrSynchronizableAny", k_synchronizable_any),
    ("_kSecUseNoAuthenticationUI", k_use_no_authentication_ui),
    ("_kSecUseOperationPrompt", k_use_operation_prompt),
    ("_kSecAttrAccessible", k_accessible),
    ("_kSecAttrAccessibleAlways", k_accessible_always),
    ("_kSecAttrAccessibleWhenUnlocked", k_accessible_unlocked),
    ("_kSecAttrAccessibleAfterFirstUnlock", k_accessible_first_unlock),
    ("_kSecAttrAccessibleAlwaysThisDeviceOnly", k_accessible_always_device),
    ("_kSecAttrAccessibleWhenUnlockedThisDeviceOnly", k_accessible_unlocked_device),
    ("_kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly", k_accessible_first_unlock_device),
    ("_kSecMatchLimit", k_match_limit),
    ("_kSecMatchPolicy", k_match_policy),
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
    ("_kSecAttrKeyClass", k_attr_key_class),
    ("_kSecAttrKeyClassPublic", k_attr_key_class_public),
    ("_kSecAttrKeyClassPrivate", k_attr_key_class_private),
    ("_kSecAttrKeyClassSymmetric", k_attr_key_class_symmetric),
    ("_kSecAttrKeySizeInBits", k_attr_key_size),
    ("_kSecAttrEffectiveKeySize", k_attr_effective_key_size),
    ("_kSecAttrIsPermanent", k_attr_permanent),
    ("_kSecAttrApplicationLabel", k_attr_application_label),
    ("_kSecAttrCanEncrypt", k_attr_can_encrypt),
    ("_kSecAttrCanDecrypt", k_attr_can_decrypt),
    ("_kSecAttrCanSign", k_attr_can_sign),
    ("_kSecAttrCanVerify", k_attr_can_verify),
    ("_kSecPrivateKeyAttrs", k_private_key_attrs),
    ("_kSecPublicKeyAttrs", k_public_key_attrs),
    ("_kSecValuePersistentRef", k_value_persistent_ref),
    ("_kUTTagClassFilenameExtension", k_tag_extension),
    ("_kUTTagClassMIMEType", k_tag_mime),
    ("_kSecClassCertificate", k_class_certificate),
    ("_kSecMatchItemList", k_match_item_list),
    ("_kSecMatchCaseInsensitive", k_match_case_insensitive),
    ("_kSecMatchIssuers", k_match_issuers),
    ("_kSecMatchEmailAddressIfPresent", k_match_email),
    ("_kSecMatchSubjectContains", k_match_subject_contains),
    ("_kSecMatchTrustedOnly", k_match_trusted_only),
    ("_kSecMatchValidOnDate", k_match_valid_on_date),
    ("_kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly", k_accessible_passcode_device),
    ("_kSecAttrAuthenticationTypeNTLM", k_auth_ntlm),
    ("_kSecAttrAuthenticationTypeMSN", k_auth_msn),
    ("_kSecAttrAuthenticationTypeDPA", k_auth_dpa),
    ("_kSecAttrAuthenticationTypeRPA", k_auth_rpa),
    ("_kSecAttrAuthenticationTypeHTTPBasic", k_auth_http_basic),
    ("_kSecAttrAuthenticationTypeHTTPDigest", k_auth_http_digest),
    ("_kSecAttrAuthenticationTypeHTMLForm", k_auth_html_form),
    ("_kSecAttrProtocolAFP", k_protocol_afp),
    ("_kSecAttrProtocolAppleTalk", k_protocol_appletalk),
    ("_kSecAttrProtocolFTP", k_protocol_ftp),
    ("_kSecAttrProtocolFTPAccount", k_protocol_ftp_account),
    ("_kSecAttrProtocolHTTP", k_protocol_http),
    ("_kSecAttrProtocolIRC", k_protocol_irc),
    ("_kSecAttrProtocolNNTP", k_protocol_nntp),
    ("_kSecAttrProtocolPOP3", k_protocol_pop3),
    ("_kSecAttrProtocolSMTP", k_protocol_smtp),
    ("_kSecAttrProtocolSOCKS", k_protocol_socks),
    ("_kSecAttrProtocolIMAP", k_protocol_imap),
    ("_kSecAttrProtocolLDAP", k_protocol_ldap),
    ("_kSecAttrProtocolTelnet", k_protocol_telnet),
    ("_kSecAttrProtocolSSH", k_protocol_ssh),
    ("_kSecAttrProtocolFTPS", k_protocol_ftps),
    ("_kSecAttrProtocolHTTPS", k_protocol_https),
    ("_kSecAttrProtocolHTTPProxy", k_protocol_http_proxy),
    ("_kSecAttrProtocolHTTPSProxy", k_protocol_https_proxy),
    ("_kSecAttrProtocolFTPProxy", k_protocol_ftp_proxy),
    ("_kSecAttrProtocolSMB", k_protocol_smb),
    ("_kSecAttrProtocolRTSP", k_protocol_rtsp),
    ("_kSecAttrProtocolRTSPProxy", k_protocol_rtsp_proxy),
    ("_kSecAttrProtocolDAAP", k_protocol_daap),
    ("_kSecAttrProtocolEPPC", k_protocol_eppc),
    ("_kSecAttrProtocolIPP", k_protocol_ipp),
    ("_kSecAttrProtocolNNTPS", k_protocol_nntps),
    ("_kSecAttrProtocolLDAPS", k_protocol_ldaps),
    ("_kSecAttrProtocolTelnetS", k_protocol_telnets),
    ("_kSecAttrProtocolIMAPS", k_protocol_imaps),
    ("_kSecAttrProtocolIRCS", k_protocol_ircs),
    ("_kSecAttrProtocolPOP3S", k_protocol_pop3s),
    ("_kSecAttrProtocolCIFS", k_protocol_cifs),
    ("_kSecAttrAccessControl", k_access_control),
    ("_kSecSharedPassword", k_shared_password),
    ("_kSecImportExportPassphrase", k_import_passphrase),
    ("_kSecImportItemIdentity", k_import_identity),
    ("_kSecImportItemTrust", k_import_trust),
    ("_kSecImportItemCertChain", k_import_cert_chain),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "SecKey", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "SecAccessControl", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];

#[cfg(test)]
mod tests {
    use super::{matches, shared_web_password, SYNC, SYNC_ANY};
    use plist::{Dictionary, Value};

    #[test]
    fn shared_password_has_four_groups_with_upper_and_digit() {
        let mut n = 0u32;
        let pw = shared_web_password(|| {
            n = n.wrapping_mul(1103515245).wrapping_add(12345);
            n >> 8
        });
        assert_eq!(pw.len(), 15);
        assert_eq!(pw.split('-').count(), 4);
        assert!(pw.split('-').all(|g| g.len() == 3));
        assert!(pw.chars().any(|c| c.is_ascii_uppercase()));
        assert!(pw.chars().any(|c| c.is_ascii_digit()));
    }

    #[test]
    fn access_control_validates_protection_and_flags() {
        let mut b = crate::testbench::Bench::new();
        let err = b.alloc(4);
        let ak = b.string("ak");
        let ac = b.call_u32("_SecAccessControlCreateWithFlags", &[0, ak, 1, err]);
        assert_ne!(ac, 0);
        let bogus = b.string("nope");
        b.write(err, &[0; 4]);
        assert_eq!(b.call_u32("_SecAccessControlCreateWithFlags", &[0, bogus, 0, err]), 0);
        let e = b.read_u32(err);
        assert_ne!(e, 0);
        assert_eq!(b.msg(e, "code", &[]) as i32, -50);
        assert_eq!(b.call_u32("_SecAccessControlCreateWithFlags", &[0, ak, 1 << 5, 0]), 0);
    }

    #[test]
    fn synchronizable_items_only_match_queries_that_ask_for_them() {
        let entry = |sync: Option<Value>| {
            let mut d = Dictionary::new();
            d.insert("class".into(), Value::String("genp".into()));
            d.insert("acct".into(), Value::String("me".into()));
            if let Some(v) = sync {
                d.insert(SYNC.into(), v);
            }
            d
        };
        let local = entry(None);
        let synced = entry(Some(Value::Boolean(true)));
        let plain = entry(None);
        let want_sync = entry(Some(Value::Boolean(true)));
        let any = entry(Some(Value::String(SYNC_ANY.into())));
        assert!(matches(&local, &plain));
        assert!(!matches(&synced, &plain));
        assert!(matches(&synced, &want_sync));
        assert!(!matches(&local, &want_sync));
        assert!(matches(&local, &any) && matches(&synced, &any));
    }
}
