use super::commoncrypto::{hmac_fn, pbkdf2, rc4, HmacFn};
use super::sectrust::{parse_certificate, parse_rsa_key, public_key_der};
use crate::foundation::string::{get_or_constant, to_rust};
use crate::objc::{self, alloc_object, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, KeyInit};
use appemulon_cpu::GuestPtr;
use md5::Digest;

const ERR_SUCCESS: i32 = 0;
const ERR_PARAM: i32 = -50;
const ERR_AUTH_FAILED: i32 = -25293;
const ERR_DECODE: i32 = -26275;

const OID_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01];
const OID_ENCRYPTED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x06];
const OID_BAG_PREFIX: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x0a, 0x01];
const OID_PBE_PREFIX: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x01];
const OID_X509_CERTIFICATE: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x16, 0x01];
const OID_LOCAL_KEY_ID: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x15];
const OID_PBES2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0d];
const OID_PBKDF2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0c];
const OID_HMAC_PREFIX: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x02];
const OID_AES_PREFIX: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01];
const OID_DES_EDE3_CBC: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x03, 0x07];
const OID_DES_CBC: &[u8] = &[0x2b, 0x0e, 0x03, 0x02, 0x07];
const OID_SHA1: &[u8] = &[0x2b, 0x0e, 0x03, 0x02, 0x1a];
const OID_SHA2_PREFIX: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02];
const OID_RSA_ENCRYPTION: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
const OID_EC_PUBLIC_KEY: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const KEY_TYPE_RSA: &str = "42";
const KEY_TYPE_EC: &str = "73";

struct Ber<'a> {
    tag: u8,
    content: &'a [u8],
    raw: &'a [u8],
}

fn ber_read<'a>(b: &'a [u8], i: &mut usize, depth: u32) -> Option<Ber<'a>> {
    if depth > 64 {
        return None;
    }
    let start = *i;
    let tag = *b.get(*i)?;
    if tag & 0x1f == 0x1f {
        return None;
    }
    let first = *b.get(*i + 1)?;
    *i += 2;
    if first == 0x80 {
        if tag & 0x20 == 0 {
            return None;
        }
        let body = *i;
        loop {
            if b.get(*i..*i + 2)? == [0, 0] {
                let content = &b[body..*i];
                *i += 2;
                return Some(Ber { tag, content, raw: &b[start..*i] });
            }
            ber_read(b, i, depth + 1)?;
        }
    }
    let len = if first < 0x80 {
        first as usize
    } else {
        let n = (first & 0x7f) as usize;
        if n > 4 {
            return None;
        }
        let mut l = 0usize;
        for _ in 0..n {
            l = (l << 8) | *b.get(*i)? as usize;
            *i += 1;
        }
        l
    };
    let end = i.checked_add(len)?;
    let content = b.get(*i..end)?;
    *i = end;
    Some(Ber { tag, content, raw: &b[start..end] })
}

fn ber_children(b: &[u8]) -> Option<Vec<Ber<'_>>> {
    let mut i = 0;
    let mut v = Vec::new();
    while i < b.len() {
        v.push(ber_read(b, &mut i, 0)?);
    }
    Some(v)
}

fn ber_first(b: &[u8]) -> Option<Ber<'_>> {
    ber_read(b, &mut 0, 0)
}

fn sequence<'a>(item: &Ber<'a>) -> Option<Vec<Ber<'a>>> {
    if item.tag == 0x30 {
        ber_children(item.content)
    } else {
        None
    }
}

fn explicit<'a>(item: &Ber<'a>) -> Option<Ber<'a>> {
    if item.tag == 0xa0 {
        ber_first(item.content)
    } else {
        None
    }
}

fn octets(item: &Ber) -> Option<Vec<u8>> {
    match item.tag {
        0x04 | 0x80 => Some(item.content.to_vec()),
        0x24 | 0xa0 => {
            let mut out = Vec::new();
            for part in ber_children(item.content)? {
                out.extend(octets(&part)?);
            }
            Some(out)
        }
        _ => None,
    }
}

fn oid<'a>(item: &Ber<'a>) -> Option<&'a [u8]> {
    (item.tag == 0x06).then_some(item.content)
}

fn integer(item: &Ber) -> Option<u32> {
    if item.tag != 0x02 || item.content.is_empty() || item.content[0] & 0x80 != 0 {
        return None;
    }
    let digits = item.content.iter().skip_while(|b| **b == 0).count();
    if digits > 4 {
        return None;
    }
    Some(item.content.iter().fold(0u32, |a, b| (a << 8) | *b as u32))
}

#[derive(Clone, Copy)]
enum Hash {
    Sha1,
    Sha224,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    fn from_digest_oid(o: &[u8]) -> Option<Hash> {
        if o == OID_SHA1 {
            return Some(Hash::Sha1);
        }
        match o.strip_prefix(OID_SHA2_PREFIX)? {
            [0x01] => Some(Hash::Sha256),
            [0x02] => Some(Hash::Sha384),
            [0x03] => Some(Hash::Sha512),
            [0x04] => Some(Hash::Sha224),
            _ => None,
        }
    }

    fn from_hmac_oid(o: &[u8]) -> Option<Hash> {
        match o.strip_prefix(OID_HMAC_PREFIX)? {
            [0x07] => Some(Hash::Sha1),
            [0x08] => Some(Hash::Sha224),
            [0x09] => Some(Hash::Sha256),
            [0x0a] => Some(Hash::Sha384),
            [0x0b] => Some(Hash::Sha512),
            _ => None,
        }
    }

    fn hmac(self) -> HmacFn {
        let alg = match self {
            Hash::Sha1 => 0,
            Hash::Sha256 => 2,
            Hash::Sha384 => 3,
            Hash::Sha512 => 4,
            Hash::Sha224 => 5,
        };
        hmac_fn(alg).expect("CommonCrypto HMAC algorithm")
    }

    fn len(self) -> usize {
        match self {
            Hash::Sha1 => 20,
            Hash::Sha224 => 28,
            Hash::Sha256 => 32,
            Hash::Sha384 => 48,
            Hash::Sha512 => 64,
        }
    }

    fn pkcs12_kdf(self, password: &[u8], salt: &[u8], id: u8, iterations: u32, n: usize) -> Vec<u8> {
        match self {
            Hash::Sha1 => pkcs12_kdf::<sha1::Sha1>(64, password, salt, id, iterations, n),
            Hash::Sha224 => pkcs12_kdf::<sha2::Sha224>(64, password, salt, id, iterations, n),
            Hash::Sha256 => pkcs12_kdf::<sha2::Sha256>(64, password, salt, id, iterations, n),
            Hash::Sha384 => pkcs12_kdf::<sha2::Sha384>(128, password, salt, id, iterations, n),
            Hash::Sha512 => pkcs12_kdf::<sha2::Sha512>(128, password, salt, id, iterations, n),
        }
    }
}

fn pkcs12_kdf<D: Digest>(v: usize, password: &[u8], salt: &[u8], id: u8, iterations: u32, n: usize) -> Vec<u8> {
    let fill = |x: &[u8]| -> Vec<u8> { (0..v * x.len().div_ceil(v)).map(|k| x[k % x.len()]).collect() };
    let mut input = [fill(salt), fill(password)].concat();
    let diversifier = vec![id; v];
    let mut out = Vec::with_capacity(n);
    loop {
        let mut a = D::new().chain_update(&diversifier).chain_update(&input).finalize().to_vec();
        for _ in 1..iterations {
            a = D::digest(&a).to_vec();
        }
        out.extend_from_slice(&a);
        if out.len() >= n {
            out.truncate(n);
            return out;
        }
        let b: Vec<u8> = (0..v).map(|k| a[k % a.len()]).collect();
        for chunk in input.chunks_mut(v) {
            let mut carry = 1u16;
            for k in (0..v).rev() {
                let sum = chunk[k] as u16 + b[k] as u16 + carry;
                chunk[k] = sum as u8;
                carry = sum >> 8;
            }
        }
    }
}

fn bmp_password(password: &str) -> Vec<u8> {
    let mut out: Vec<u8> = password.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
    out.extend_from_slice(&[0, 0]);
    out
}

fn bmp_candidates(password: &str) -> Vec<Vec<u8>> {
    let mut v = vec![bmp_password(password)];
    if password.is_empty() {
        v.push(Vec::new());
    }
    v
}

fn cbc_decrypt<C: BlockDecrypt>(cipher: &C, iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let bs = iv.len();
    if bs == 0 || data.is_empty() || !data.len().is_multiple_of(bs) {
        return None;
    }
    let mut out = data.to_vec();
    let mut prev = iv.to_vec();
    for chunk in out.chunks_exact_mut(bs) {
        let saved = chunk.to_vec();
        cipher.decrypt_block(GenericArray::from_mut_slice(chunk));
        for (c, p) in chunk.iter_mut().zip(&prev) {
            *c ^= p;
        }
        prev = saved;
    }
    let n = *out.last()? as usize;
    if n == 0 || n > bs || !out[out.len() - n..].iter().all(|b| *b as usize == n) {
        return None;
    }
    out.truncate(out.len() - n);
    Some(out)
}

fn cbc_with<C: BlockDecrypt + KeyInit>(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let cipher = C::new_from_slice(key).ok()?;
    cbc_decrypt(&cipher, iv, data)
}

fn pkcs12_pbe_decrypt(scheme: u8, params: &Ber, password: &str, data: &[u8]) -> Result<Vec<u8>, i32> {
    let parts = sequence(params).ok_or(ERR_DECODE)?;
    let salt = parts.first().and_then(octets).ok_or(ERR_DECODE)?;
    let iterations = parts.get(1).and_then(integer).ok_or(ERR_DECODE)?;
    let (key_len, iv_len) = match scheme {
        1 => (16, 0),
        2 => (5, 0),
        3 => (24, 8),
        4 => (16, 8),
        5 => (16, 8),
        6 => (5, 8),
        _ => return Err(ERR_DECODE),
    };
    for pw in bmp_candidates(password) {
        let key = Hash::Sha1.pkcs12_kdf(&pw, &salt, 1, iterations, key_len);
        let iv = if iv_len == 0 { Vec::new() } else { Hash::Sha1.pkcs12_kdf(&pw, &salt, 2, iterations, iv_len) };
        let plain = match scheme {
            1 | 2 => {
                let mut out = data.to_vec();
                rc4(&key, &mut out);
                Some(out)
            }
            3 => cbc_with::<des::TdesEde3>(&key, &iv, data),
            4 => cbc_with::<des::TdesEde2>(&key, &iv, data),
            _ => cbc_with::<rc2::Rc2>(&key, &iv, data),
        };
        if let Some(p) = plain {
            return Ok(p);
        }
    }
    Err(ERR_AUTH_FAILED)
}

fn pbes2_decrypt(params: &Ber, password: &str, data: &[u8]) -> Result<Vec<u8>, i32> {
    let parts = sequence(params).ok_or(ERR_DECODE)?;
    let kdf = parts.first().and_then(sequence).ok_or(ERR_DECODE)?;
    let scheme = parts.get(1).and_then(sequence).ok_or(ERR_DECODE)?;
    if kdf.first().and_then(oid) != Some(OID_PBKDF2) {
        return Err(ERR_DECODE);
    }
    let kdf_params = kdf.get(1).and_then(sequence).ok_or(ERR_DECODE)?;
    let salt = kdf_params.first().and_then(octets).ok_or(ERR_DECODE)?;
    let iterations = kdf_params.get(1).and_then(integer).ok_or(ERR_DECODE)?;
    let mut prf = Hash::Sha1;
    for p in kdf_params.iter().skip(2) {
        if p.tag == 0x30 {
            let alg = sequence(p).ok_or(ERR_DECODE)?;
            prf = alg.first().and_then(oid).and_then(Hash::from_hmac_oid).ok_or(ERR_DECODE)?;
        }
    }
    let cipher = scheme.first().and_then(oid).ok_or(ERR_DECODE)?;
    let iv = scheme.get(1).and_then(octets).ok_or(ERR_DECODE)?;
    let key_len = match cipher {
        OID_DES_EDE3_CBC => 24,
        OID_DES_CBC => 8,
        c => match c.strip_prefix(OID_AES_PREFIX) {
            Some([0x02]) => 16,
            Some([0x16]) => 24,
            Some([0x2a]) => 32,
            _ => return Err(ERR_DECODE),
        },
    };
    let key = pbkdf2(prf.hmac(), password.as_bytes(), &salt, iterations, key_len);
    let plain = match (cipher, key_len) {
        (OID_DES_EDE3_CBC, _) => cbc_with::<des::TdesEde3>(&key, &iv, data),
        (OID_DES_CBC, _) => cbc_with::<des::Des>(&key, &iv, data),
        (_, 16) => cbc_with::<aes::Aes128>(&key, &iv, data),
        (_, 24) => cbc_with::<aes::Aes192>(&key, &iv, data),
        _ => cbc_with::<aes::Aes256>(&key, &iv, data),
    };
    plain.ok_or(ERR_AUTH_FAILED)
}

fn decrypt(algorithm: &Ber, password: Option<&str>, data: &[u8]) -> Result<Vec<u8>, i32> {
    let parts = sequence(algorithm).ok_or(ERR_DECODE)?;
    let alg = parts.first().and_then(oid).ok_or(ERR_DECODE)?;
    let params = parts.get(1).ok_or(ERR_DECODE)?;
    let password = password.ok_or(ERR_AUTH_FAILED)?;
    if alg == OID_PBES2 {
        return pbes2_decrypt(params, password, data);
    }
    match alg.strip_prefix(OID_PBE_PREFIX) {
        Some([scheme]) => pkcs12_pbe_decrypt(*scheme, params, password, data),
        _ => Err(ERR_DECODE),
    }
}

fn verify_mac(mac_data: &Ber, auth_safe: &[u8], password: Option<&str>) -> Result<(), i32> {
    let parts = sequence(mac_data).ok_or(ERR_DECODE)?;
    let digest_info = parts.first().and_then(sequence).ok_or(ERR_DECODE)?;
    let algorithm = digest_info.first().and_then(sequence).ok_or(ERR_DECODE)?;
    let hash = algorithm.first().and_then(oid).and_then(Hash::from_digest_oid).ok_or(ERR_DECODE)?;
    let expected = digest_info.get(1).and_then(octets).ok_or(ERR_DECODE)?;
    let salt = parts.get(1).and_then(octets).ok_or(ERR_DECODE)?;
    let iterations = match parts.get(2) {
        Some(i) => integer(i).ok_or(ERR_DECODE)?,
        None => 1,
    };
    let password = password.ok_or(ERR_AUTH_FAILED)?;
    for pw in bmp_candidates(password) {
        let key = hash.pkcs12_kdf(&pw, &salt, 3, iterations, hash.len());
        if (hash.hmac())(&key, auth_safe) == expected {
            return Ok(());
        }
    }
    Err(ERR_AUTH_FAILED)
}

struct PrivateKey {
    key_type: &'static str,
    bytes: Vec<u8>,
    public: Vec<u8>,
}

fn bit_string(item: &Ber) -> Option<Vec<u8>> {
    (item.tag == 0x03 && !item.content.is_empty()).then(|| item.content[1..].to_vec())
}

fn private_key_info(b: &[u8]) -> Option<PrivateKey> {
    let parts = sequence(&ber_first(b)?)?;
    let algorithm = parts.get(1).and_then(sequence)?;
    let key = parts.get(2).and_then(octets)?;
    match algorithm.first().and_then(oid)? {
        OID_RSA_ENCRYPTION => {
            let rsa = parse_rsa_key(&key)?;
            rsa.d.as_ref()?;
            Some(PrivateKey { key_type: KEY_TYPE_RSA, public: public_key_der(&rsa.n, &rsa.e), bytes: key })
        }
        OID_EC_PUBLIC_KEY => {
            let ec = sequence(&ber_first(&key)?)?;
            let scalar = ec.get(1).and_then(octets)?;
            let public = ec.iter().find(|p| p.tag == 0xa1).and_then(|p| ber_first(p.content)).and_then(|p| bit_string(&p))?;
            let field = public.len().checked_sub(1)? / 2;
            if public.first() != Some(&0x04) || scalar.len() > field {
                return None;
            }
            let mut bytes = public.clone();
            bytes.extend(std::iter::repeat_n(0, field - scalar.len()));
            bytes.extend_from_slice(&scalar);
            Some(PrivateKey { key_type: KEY_TYPE_EC, bytes, public })
        }
        _ => None,
    }
}

fn certificate_public_key(der: &[u8]) -> Option<Vec<u8>> {
    let cert = parse_certificate(der)?;
    match cert.key_algorithm.as_slice() {
        OID_RSA_ENCRYPTION => {
            let rsa = parse_rsa_key(&cert.key)?;
            Some(public_key_der(&rsa.n, &rsa.e))
        }
        _ => Some(cert.key),
    }
}

#[derive(Default)]
struct Bags {
    certs: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    keys: Vec<(PrivateKey, Option<Vec<u8>>)>,
}

fn local_key_id(attributes: Option<&Ber>) -> Option<Vec<u8>> {
    let set = attributes.filter(|a| a.tag == 0x31)?;
    for attr in ber_children(set.content)? {
        let parts = sequence(&attr)?;
        if parts.first().and_then(oid) == Some(OID_LOCAL_KEY_ID) {
            let values = parts.get(1).filter(|v| v.tag == 0x31)?;
            return ber_first(values.content).and_then(|v| octets(&v));
        }
    }
    None
}

fn safe_contents(b: &[u8], password: Option<&str>, bags: &mut Bags, depth: u32) -> Result<(), i32> {
    if depth > 8 {
        return Err(ERR_DECODE);
    }
    let list = ber_first(b).and_then(|s| sequence(&s)).ok_or(ERR_DECODE)?;
    for bag in list {
        let parts = sequence(&bag).ok_or(ERR_DECODE)?;
        let kind = parts.first().and_then(oid).ok_or(ERR_DECODE)?;
        let value = parts.get(1).and_then(explicit).ok_or(ERR_DECODE)?;
        let id = local_key_id(parts.get(2));
        match kind.strip_prefix(OID_BAG_PREFIX) {
            Some([0x01]) => {
                if let Some(k) = private_key_info(value.raw) {
                    bags.keys.push((k, id));
                }
            }
            Some([0x02]) => {
                let epki = sequence(&value).ok_or(ERR_DECODE)?;
                let algorithm = epki.first().ok_or(ERR_DECODE)?;
                let encrypted = epki.get(1).and_then(octets).ok_or(ERR_DECODE)?;
                let plain = decrypt(algorithm, password, &encrypted)?;
                if let Some(k) = private_key_info(&plain) {
                    bags.keys.push((k, id));
                }
            }
            Some([0x03]) => {
                let cert = sequence(&value).ok_or(ERR_DECODE)?;
                if cert.first().and_then(oid) == Some(OID_X509_CERTIFICATE) {
                    let der = cert.get(1).and_then(explicit).and_then(|c| octets(&c)).ok_or(ERR_DECODE)?;
                    bags.certs.push((der, id));
                }
            }
            Some([0x06]) => safe_contents(value.raw, password, bags, depth + 1)?,
            _ => {}
        }
    }
    Ok(())
}

fn decode(data: &[u8], password: Option<&str>) -> Result<Bags, i32> {
    let pfx = ber_first(data).and_then(|p| sequence(&p)).ok_or(ERR_DECODE)?;
    if pfx.first().and_then(integer) != Some(3) {
        return Err(ERR_DECODE);
    }
    let auth = pfx.get(1).and_then(sequence).ok_or(ERR_DECODE)?;
    if auth.first().and_then(oid) != Some(OID_DATA) {
        return Err(ERR_DECODE);
    }
    let auth_safe = auth.get(1).and_then(explicit).and_then(|c| octets(&c)).ok_or(ERR_DECODE)?;
    if let Some(mac) = pfx.get(2) {
        verify_mac(mac, &auth_safe, password)?;
    }
    let infos = ber_first(&auth_safe).and_then(|s| sequence(&s)).ok_or(ERR_DECODE)?;
    let mut bags = Bags::default();
    for info in infos {
        let parts = sequence(&info).ok_or(ERR_DECODE)?;
        let content = parts.get(1).and_then(explicit).ok_or(ERR_DECODE)?;
        match parts.first().and_then(oid) {
            Some(OID_DATA) => {
                let b = octets(&content).ok_or(ERR_DECODE)?;
                safe_contents(&b, password, &mut bags, 0)?;
            }
            Some(OID_ENCRYPTED_DATA) => {
                let ed = sequence(&content).ok_or(ERR_DECODE)?;
                let eci = ed.get(1).and_then(sequence).ok_or(ERR_DECODE)?;
                let algorithm = eci.get(1).ok_or(ERR_DECODE)?;
                let encrypted = eci.get(2).and_then(octets).ok_or(ERR_DECODE)?;
                let plain = decrypt(algorithm, password, &encrypted)?;
                safe_contents(&plain, password, &mut bags, 0)?;
            }
            _ => return Err(ERR_DECODE),
        }
    }
    Ok(bags)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct IdentityData {
    certificate: Id,
    key: Id,
}

fn new_identity(m: &mut Machine, certificate: Id, key: Id) -> Id {
    objc::retain(m, certificate);
    objc::retain(m, key);
    let cls = objc::class_named(m, "SecIdentity");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, IdentityData { certificate, key });
    o
}

fn identity_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((c, k)) = m.objc.host::<IdentityData>(this).map(|d| (d.certificate, d.key)) {
        objc::release(m, c);
        objc::release(m, k);
    }
    objc::free_object(m, this);
}

fn identity_copy_certificate(m: &mut Machine) {
    let (identity, out): (Id, GuestPtr) = m.args();
    let Some(cert) = m.objc.host::<IdentityData>(identity).map(|d| d.certificate) else {
        m.crash(&format!("SecIdentityCopyCertificate called with {identity:#x}, which is not a SecIdentity"));
    };
    if out == 0 {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let cert = objc::retain(m, cert);
    m.mem_mut().write_u32(out, cert);
    m.ret_i32(ERR_SUCCESS);
}

fn identity_items(m: &mut Machine, bags: Bags) -> Id {
    let certs: Vec<Id> = bags.certs.iter().map(|(der, _)| super::sectrust::new_certificate(m, der.clone())).collect();
    let publics: Vec<Option<Vec<u8>>> = bags.certs.iter().map(|(der, _)| certificate_public_key(der)).collect();
    let mut identities = Vec::new();
    for (key, id) in bags.keys {
        let by_id = id.as_ref().and_then(|id| bags.certs.iter().position(|(_, c)| c.as_ref() == Some(id)));
        let by_key = || publics.iter().position(|p| p.as_deref() == Some(key.public.as_slice()));
        let Some(index) = by_id.or_else(by_key) else { continue };
        let leaf = certs[index];
        let sec_key = super::security::new_key(m, key.bytes, true);
        if let Some(k) = m.objc.host_mut::<super::security::KeyData>(sec_key) {
            k.key_type = key.key_type.to_string();
        }
        let identity = new_identity(m, leaf, sec_key);
        objc::release(m, sec_key);
        let mut eval: Vec<Id> = vec![leaf];
        eval.extend(certs.iter().copied().filter(|c| *c != leaf));
        let (trust, chain) = super::sectrust::new_evaluated_basic_trust(m, &eval, "SecPKCS12Import");
        let chain = crate::foundation::array::new_array(m, &chain);
        let keys = [get_or_constant(m, "identity"), get_or_constant(m, "trust"), get_or_constant(m, "chain")];
        let dict = crate::foundation::dictionary::new_dict(m, &[(keys[0], identity), (keys[1], trust), (keys[2], chain)]);
        for o in [identity, trust, chain] {
            objc::release(m, o);
        }
        identities.push(dict);
    }
    for c in certs {
        objc::release(m, c);
    }
    let r = crate::foundation::array::new_array(m, &identities);
    for d in identities {
        objc::release(m, d);
    }
    r
}

fn pkcs12_import(m: &mut Machine) {
    let (data, options, out): (Id, Id, GuestPtr) = m.args();
    if data == NIL || out == 0 {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let bytes = crate::foundation::data::bytes_of(m, data);
    let passphrase = if options == NIL {
        NIL
    } else {
        let key = get_or_constant(m, "passphrase");
        crate::foundation::dictionary::get(m, options, key)
    };
    let password = if passphrase != NIL && objc::is_kind_of(m, passphrase, "NSString") { Some(to_rust(m, passphrase)) } else { None };
    match decode(&bytes, password.as_deref()) {
        Ok(bags) => {
            let items = identity_items(m, bags);
            m.mem_mut().write_u32(out, items);
            m.ret_i32(ERR_SUCCESS);
        }
        Err(e) => m.ret_i32(e),
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[("_SecPKCS12Import", pkcs12_import), ("_SecIdentityCopyCertificate", identity_copy_certificate)];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate { name: "SecIdentity", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", identity_dealloc)] }];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    const LEGACY_CHAIN: &[&str] = &[
        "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",
    ];

    const MODERN_SINGLE: &[&str] = &[
        "MIIFJAIBAzCCBNIGCSqGSIb3DQEHAaCCBMMEggS/MIIEuzCCAnoGCSqGSIb3DQEHBqCCAmswggJnAgEAMIICYAYJKoZIhvcNAQcBMF8GCSqGSIb3DQEFDTBSMDEGCSqGSIb3DQEFDDAkBBAvZuCMWm258+P5HUycD95+AgIIADAMBggqhkiG",
        "9w0CCQUAMB0GCWCGSAFlAwQBKgQQm8FhQecz95CRNi63ykApOICCAfCxoC7rTM5ESrOIfaESEMfPWYi3ovtxwOiTbQVoXiKPfrXsR3zXZqYJBBQ03IvI5fgdGRHaO8DHQmb+c/jVKc2xyKIaJUl9KC3bSyy78PNVG9DvjUEfPO2XF/hMB4MY",
        "k487Gptl/IAlv6n2ygBK6pQLwOpG+AeBwOkV+p/0jci2cyzJzww/8ac4UUV6SP7rVliMZ22pSTNBRvC3rpBZyqX6HePKyil8h5M+Oa/zgnOz1nEfpeinMFldlJFN6SyBDNhDotH3ImponEjcZZGKr81RgyszO5gaK6i9C5c0eoC23nTeMvlB",
        "dzQ2WsAE6lGe+7ALBfofVd4uKemxFvh1rjbbrHpBK5HUzIZ9PyMzcBp66J+/oYEPpnNv2sbiQc+aYJ6fWqEv9vsDnenIl82VzT/NEfoi9JOTYXiNjNtQiujCAtDzUK5aTNN01AGzd1B6Iw9Rp0gsT9pOz2h5DVINlpDdv4oD5Z2k3LDO2WPp",
        "ggvNhiS1kac+emHnekJZSG8Dzu8GwNy7/muGSU4c7nEHpUBB4KYP1kBTIeyKNN02WpvUXvHBhwqkoCYxDqxYYNpaFtfBK3ptxu6cEoMNF/JOPJcOn8Pe4MrPIIVczj7wtTpREp6hQp30ZMRakEsTBDGfajJweQKoOpwbE9mJawqyNt95MIIC",
        "OQYJKoZIhvcNAQcBoIICKgSCAiYwggIiMIICHgYLKoZIhvcNAQwKAQKgggHJMIIBxTBfBgkqhkiG9w0BBQ0wUjAxBgkqhkiG9w0BBQwwJAQQb+qJGguMurbthLZYyHlIWgICCAAwDAYIKoZIhvcNAgkFADAdBglghkgBZQMEASoEEJsPAWym",
        "vS+q7edJlPX1Cd8EggFgDK2kwMDIQQFrskuzbYamy3LBpPI3iiBS1+KM2ocIEVuLUr6Z0vSwEB9MdJ2ntFuZYXIK9iE3cYqtWE1gsnTlwD3zcxyRixhaCRTnDbCjRqCUp0eivqpduIdyupU9xcWVd2LTiOc0ysW6cel17GKgp+NouFWmALH4",
        "r2jBO72y3blCtvhNhhtp6Ra9Nl0meu7sd5gstppYO3SgCRTn0WSKVDFtcSduLjsjS7zb66yKlhz4TjTNk2Qwm59a7p4opsF8B1ggMBPG8DYq+retWajTGlzR3nXkZJo/mWGI0KTfAeIcDa0FuKnnGkVpCzVdmfpBAixMPOD1kgOn6fgZsY1B",
        "Jhik6E9OU4fzJRWS4SsJXUPcUVyeDyUZYG7yKiX6zAfxMnXSLLvb/knolWdWYjCCSobaOavvVysPS63RBlVxarrnrcv7jvlNkmWK1aLx16PA3mfLy8yhSHVeKN67Ated+jFCMBsGCSqGSIb3DQEJFDEOHgwAbQBvAGQAZQByAG4wIwYJKoZI",
        "hvcNAQkVMRYEFOKaInyrT024wTQ1yfGoscLgj+h7MEkwMTANBglghkgBZQMEAgEFAAQg5NfQmxcavzzQTJbb4n73vK3TJaDdq/I6D9axA5i5c50EEM/XCf2WvQesqxOrvqCWyRsCAggA",
    ];

    fn p12_data(b: &mut Bench, parts: &[&str]) -> Id {
        let text = b.string(&parts.concat());
        let alloc = b.class_msg("NSData", "alloc", &[]);
        b.msg(alloc, "initWithBase64EncodedString:options:", &[text, 0])
    }

    fn import(b: &mut Bench, data: Id, passphrase: &str) -> (i32, Id) {
        let options = b.dict(&[("passphrase", passphrase)]);
        let out = b.alloc(4);
        b.write(out, &[0; 4]);
        let status = b.call_u32("_SecPKCS12Import", &[data, options, out]) as i32;
        (status, b.read_u32(out))
    }

    fn summary(b: &mut Bench, cert: Id) -> String {
        let s = b.call_u32("_SecCertificateCopySubjectSummary", &[cert]);
        b.string_of(s).unwrap_or_default()
    }

    #[test]
    fn legacy_pkcs12_yields_identity_trust_and_chain() {
        let mut b = Bench::new();
        let data = p12_data(&mut b, LEGACY_CHAIN);
        let (status, items) = import(&mut b, data, "secret");
        assert_eq!(status, ERR_SUCCESS);
        assert_eq!(b.msg(items, "count", &[]), 1);
        let item = b.msg(items, "objectAtIndex:", &[0]);
        let key = b.string("identity");
        let identity = b.msg(item, "objectForKey:", &[key]);
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_SecIdentityCopyCertificate", &[identity, out]) as i32, ERR_SUCCESS);
        let cert = b.read_u32(out);
        assert_eq!(summary(&mut b, cert), "AppEmulon Leaf");
        let private = b.m.objc.host::<IdentityData>(identity).map(|d| d.key).expect("identity");
        let k = b.m.objc.host::<crate::frameworks::security::KeyData>(private).expect("key");
        assert!(k.private && k.key_type == KEY_TYPE_RSA);
        let key = b.string("chain");
        let chain = b.msg(item, "objectForKey:", &[key]);
        assert_eq!(b.msg(chain, "count", &[]), 2);
        let root = b.msg(chain, "objectAtIndex:", &[1]);
        assert_eq!(summary(&mut b, root), "AppEmulon CA");
        let key = b.string("trust");
        let trust = b.msg(item, "objectForKey:", &[key]);
        assert_eq!(b.call_u32("_SecTrustGetCertificateCount", &[trust]), 2);
    }

    #[test]
    fn pbes2_pkcs12_yields_its_identity() {
        let mut b = Bench::new();
        let data = p12_data(&mut b, MODERN_SINGLE);
        let (status, items) = import(&mut b, data, "secret");
        assert_eq!(status, ERR_SUCCESS);
        assert_eq!(b.msg(items, "count", &[]), 1);
        let item = b.msg(items, "objectAtIndex:", &[0]);
        let key = b.string("identity");
        let identity = b.msg(item, "objectForKey:", &[key]);
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_SecIdentityCopyCertificate", &[identity, out]) as i32, ERR_SUCCESS);
        let cert = b.read_u32(out);
        assert_eq!(summary(&mut b, cert), "AppEmulon Test");
        let key = b.string("chain");
        let chain = b.msg(item, "objectForKey:", &[key]);
        assert_eq!(b.msg(chain, "count", &[]), 1);
    }

    #[test]
    fn wrong_passphrase_and_bad_data_are_rejected() {
        let mut b = Bench::new();
        for parts in [LEGACY_CHAIN, MODERN_SINGLE] {
            let data = p12_data(&mut b, parts);
            assert_eq!(import(&mut b, data, "wrong"), (ERR_AUTH_FAILED, 0));
        }
        let junk = b.data(b"not a pkcs12 file");
        assert_eq!(import(&mut b, junk, "secret"), (ERR_DECODE, 0));
    }

    #[test]
    fn ber_reads_indefinite_lengths_and_constructed_octets() {
        let encoded = [0x30, 0x80, 0x24, 0x80, 0x04, 0x02, 0xaa, 0xbb, 0x04, 0x01, 0xcc, 0x00, 0x00, 0x02, 0x01, 0x07, 0x00, 0x00];
        let top = ber_first(&encoded).expect("ber");
        assert_eq!(top.raw.len(), encoded.len());
        let parts = sequence(&top).expect("sequence");
        assert_eq!(octets(&parts[0]), Some(vec![0xaa, 0xbb, 0xcc]));
        assert_eq!(integer(&parts[1]), Some(7));
    }

    #[test]
    fn pkcs12_kdf_matches_reference_vector() {
        let key = Hash::Sha1.pkcs12_kdf(&bmp_password("smeg"), &[0x0a, 0x58, 0xcf, 0x64, 0x53, 0x0d, 0x82, 0x3f], 1, 1, 24);
        let hex: String = key.iter().map(|x| format!("{x:02X}")).collect();
        assert_eq!(hex, "8AAAE6297B6CB04642AB5B077851284EB7128F1A2A7FBCA3");
    }
}
