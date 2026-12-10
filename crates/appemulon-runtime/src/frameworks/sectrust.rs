use crate::objc::{self, alloc_object, ClassTemplate, Id, Sel, NIL};
use crate::foundation::string::to_rust;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use md5::Digest;
use num_bigint::{BigInt, BigUint, Sign};
use num_traits::{One, Zero};

const ERR_SUCCESS: i32 = 0;
const ERR_PARAM: i32 = -50;
const RESULT_PROCEED: u32 = 1;
const RESULT_UNSPECIFIED: u32 = 4;
const RESULT_RECOVERABLE: u32 = 5;
const RESULT_FATAL: u32 = 6;
const OID_RSA_ENCRYPTION: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
const OID_PKCS1_PREFIX: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01];

pub struct DerItem<'a> {
    pub tag: u8,
    pub content: &'a [u8],
    pub raw: &'a [u8],
}

pub fn der_read<'a>(b: &'a [u8], i: &mut usize) -> Option<DerItem<'a>> {
    let start = *i;
    let tag = *b.get(*i)?;
    let first = *b.get(*i + 1)?;
    *i += 2;
    let len = if first < 0x80 {
        first as usize
    } else {
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 {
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
    Some(DerItem { tag, content, raw: &b[start..end] })
}

pub fn der_children(b: &[u8]) -> Option<Vec<DerItem<'_>>> {
    let mut i = 0;
    let mut v = Vec::new();
    while i < b.len() {
        v.push(der_read(b, &mut i)?);
    }
    Some(v)
}

fn der_single(b: &[u8]) -> Option<DerItem<'_>> {
    let mut i = 0;
    let d = der_read(b, &mut i)?;
    (i == b.len()).then_some(d)
}

fn der_wrap(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    if content.len() < 0x80 {
        v.push(content.len() as u8);
    } else {
        let bytes: Vec<u8> = content.len().to_be_bytes().iter().copied().skip_while(|b| *b == 0).collect();
        v.push(0x80 | bytes.len() as u8);
        v.extend(bytes);
    }
    v.extend_from_slice(content);
    v
}

fn der_uint(x: &BigUint) -> Vec<u8> {
    let mut b = x.to_bytes_be();
    if b[0] & 0x80 != 0 {
        b.insert(0, 0);
    }
    der_wrap(0x02, &b)
}

pub struct RsaKey {
    pub n: BigUint,
    pub e: BigUint,
    pub d: Option<BigUint>,
}

impl RsaKey {
    pub fn size(&self) -> usize {
        (self.n.bits() as usize).div_ceil(8)
    }
}

fn der_biguint(item: &DerItem) -> Option<BigUint> {
    (item.tag == 0x02).then(|| BigUint::from_bytes_be(item.content))
}

pub fn parse_rsa_key(bytes: &[u8]) -> Option<RsaKey> {
    let top = der_single(bytes)?;
    if top.tag != 0x30 {
        return None;
    }
    let parts = der_children(top.content)?;
    match parts.len() {
        2 => Some(RsaKey { n: der_biguint(&parts[0])?, e: der_biguint(&parts[1])?, d: None }),
        n if n >= 9 => Some(RsaKey { n: der_biguint(&parts[1])?, e: der_biguint(&parts[2])?, d: Some(der_biguint(&parts[3])?) }),
        _ => None,
    }
}

pub fn public_key_der(n: &BigUint, e: &BigUint) -> Vec<u8> {
    der_wrap(0x30, &[der_uint(n), der_uint(e)].concat())
}

fn fill_random(buf: &mut [u8]) -> bool {
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), buf).is_ok()
}

fn random_below(n: &BigUint) -> Option<BigUint> {
    let len = (n.bits() as usize).div_ceil(8) + 8;
    let mut b = vec![0u8; len];
    fill_random(&mut b).then(|| BigUint::from_bytes_be(&b) % n)
}

fn small_primes() -> Vec<u32> {
    let limit = 4096usize;
    let mut sieve = vec![true; limit];
    let mut out = Vec::new();
    for i in 2..limit {
        if sieve[i] {
            out.push(i as u32);
            let mut j = i * i;
            while j < limit {
                sieve[j] = false;
                j += i;
            }
        }
    }
    out
}

fn is_probable_prime(n: &BigUint, small: &[u32], rounds: usize) -> Option<bool> {
    for p in small {
        let p = BigUint::from(*p);
        if *n == p {
            return Some(true);
        }
        if (n % &p).is_zero() {
            return Some(false);
        }
    }
    let one = BigUint::one();
    let n1 = n - &one;
    let mut d = n1.clone();
    let mut s = 0u32;
    while (&d & &one).is_zero() {
        d >>= 1;
        s += 1;
    }
    let two = BigUint::from(2u32);
    let span = n - 3u32;
    for _ in 0..rounds {
        let a = random_below(&span)? + &two;
        let mut x = a.modpow(&d, n);
        if x == one || x == n1 {
            continue;
        }
        let mut composite = true;
        for _ in 1..s {
            x = x.modpow(&two, n);
            if x == n1 {
                composite = false;
                break;
            }
        }
        if composite {
            return Some(false);
        }
    }
    Some(true)
}

fn generate_prime(bits: u32, e: &BigUint, small: &[u32]) -> Option<BigUint> {
    let len = (bits as usize).div_ceil(8);
    let extra = len * 8 - bits as usize;
    loop {
        let mut b = vec![0u8; len];
        if !fill_random(&mut b) {
            return None;
        }
        b[0] &= 0xffu8 >> extra;
        b[0] |= 0xc0u8 >> extra;
        if extra >= 7 {
            b[1] |= 0x80;
        }
        b[len - 1] |= 1;
        let p = BigUint::from_bytes_be(&b);
        if is_probable_prime(&p, small, 24)? && gcd(&(&p - 1u32), e).is_one() {
            return Some(p);
        }
    }
}

fn gcd(a: &BigUint, b: &BigUint) -> BigUint {
    let (mut x, mut y) = (a.clone(), b.clone());
    while !y.is_zero() {
        let r = &x % &y;
        x = y;
        y = r;
    }
    x
}

fn mod_inverse(a: &BigUint, m: &BigUint) -> Option<BigUint> {
    let modulus = BigInt::from_biguint(Sign::Plus, m.clone());
    let (mut old_r, mut r) = (BigInt::from_biguint(Sign::Plus, a.clone()), modulus.clone());
    let (mut old_s, mut s) = (BigInt::one(), BigInt::zero());
    while !r.is_zero() {
        let q = &old_r / &r;
        let next_r = &old_r - &q * &r;
        old_r = std::mem::replace(&mut r, next_r);
        let next_s = &old_s - &q * &s;
        old_s = std::mem::replace(&mut s, next_s);
    }
    if !old_r.is_one() {
        return None;
    }
    (((old_s % &modulus) + &modulus) % &modulus).to_biguint()
}

pub fn generate_rsa(bits: u32) -> Option<(Vec<u8>, Vec<u8>)> {
    let e = BigUint::from(65537u32);
    let small = small_primes();
    loop {
        let p = generate_prime(bits - bits / 2, &e, &small)?;
        let q = generate_prime(bits / 2, &e, &small)?;
        if p == q {
            continue;
        }
        let n = &p * &q;
        if n.bits() != bits as u64 {
            continue;
        }
        let p1 = &p - 1u32;
        let q1 = &q - 1u32;
        let phi = &p1 * &q1;
        let Some(d) = mod_inverse(&e, &phi) else { continue };
        let Some(qinv) = mod_inverse(&q, &p) else { continue };
        let dp = &d % &p1;
        let dq = &d % &q1;
        let private = der_wrap(0x30, &[der_uint(&BigUint::zero()), der_uint(&n), der_uint(&e), der_uint(&d), der_uint(&p), der_uint(&q), der_uint(&dp), der_uint(&dq), der_uint(&qinv)].concat());
        return Some((public_key_der(&n, &e), private));
    }
}

fn left_pad(v: Vec<u8>, k: usize) -> Vec<u8> {
    if v.len() >= k {
        return v[v.len() - k..].to_vec();
    }
    let mut out = vec![0u8; k - v.len()];
    out.extend(v);
    out
}

pub fn left_pad_block(v: &[u8], k: usize) -> Vec<u8> {
    left_pad(v.to_vec(), k)
}

pub fn rsa_public_op(key: &RsaKey, input: &[u8]) -> Option<Vec<u8>> {
    let x = BigUint::from_bytes_be(input);
    if x >= key.n {
        return None;
    }
    Some(left_pad(x.modpow(&key.e, &key.n).to_bytes_be(), key.size()))
}

pub fn rsa_private_op(key: &RsaKey, input: &[u8]) -> Option<Vec<u8>> {
    let d = key.d.as_ref()?;
    let x = BigUint::from_bytes_be(input);
    if x >= key.n {
        return None;
    }
    Some(left_pad(x.modpow(d, &key.n).to_bytes_be(), key.size()))
}

pub fn pkcs1_type1(k: usize, t: &[u8]) -> Option<Vec<u8>> {
    if t.len() + 11 > k {
        return None;
    }
    let mut em = vec![0x00, 0x01];
    em.extend(std::iter::repeat_n(0xffu8, k - t.len() - 3));
    em.push(0);
    em.extend_from_slice(t);
    Some(em)
}

pub fn pkcs1_type2(k: usize, msg: &[u8]) -> Option<Vec<u8>> {
    if msg.len() + 11 > k {
        return None;
    }
    let mut ps = vec![0u8; k - msg.len() - 3];
    for b in ps.iter_mut() {
        while *b == 0 {
            let mut one = [0u8; 1];
            if !fill_random(&mut one) {
                return None;
            }
            *b = one[0];
        }
    }
    let mut em = vec![0x00, 0x02];
    em.extend(ps);
    em.push(0);
    em.extend_from_slice(msg);
    Some(em)
}

pub fn pkcs1_type2_unpad(em: &[u8]) -> Option<Vec<u8>> {
    if em.len() < 11 || em[0] != 0 || em[1] != 2 {
        return None;
    }
    let sep = em[2..].iter().position(|b| *b == 0)? + 2;
    if sep < 10 {
        return None;
    }
    Some(em[sep + 1..].to_vec())
}

fn mgf1_sha1(seed: &[u8], len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut counter = 0u32;
    while out.len() < len {
        let mut h = sha1::Sha1::new();
        h.update(seed);
        h.update(counter.to_be_bytes());
        out.extend_from_slice(&h.finalize());
        counter += 1;
    }
    out.truncate(len);
    out
}

pub fn oaep_sha1_pad(k: usize, msg: &[u8]) -> Option<Vec<u8>> {
    let h_len = 20;
    if msg.len() + 2 * h_len + 2 > k {
        return None;
    }
    let l_hash = sha1::Sha1::digest(b"");
    let mut db = l_hash.to_vec();
    db.extend(std::iter::repeat_n(0u8, k - msg.len() - 2 * h_len - 2));
    db.push(1);
    db.extend_from_slice(msg);
    let mut seed = vec![0u8; h_len];
    if !fill_random(&mut seed) {
        return None;
    }
    let db_mask = mgf1_sha1(&seed, k - h_len - 1);
    let masked_db: Vec<u8> = db.iter().zip(db_mask).map(|(a, b)| a ^ b).collect();
    let seed_mask = mgf1_sha1(&masked_db, h_len);
    let masked_seed: Vec<u8> = seed.iter().zip(seed_mask).map(|(a, b)| a ^ b).collect();
    let mut em = vec![0u8];
    em.extend(masked_seed);
    em.extend(masked_db);
    Some(em)
}

pub fn oaep_sha1_unpad(em: &[u8]) -> Option<Vec<u8>> {
    let h_len = 20;
    if em.len() < 2 * h_len + 2 || em[0] != 0 {
        return None;
    }
    let (masked_seed, masked_db) = em[1..].split_at(h_len);
    let seed_mask = mgf1_sha1(masked_db, h_len);
    let seed: Vec<u8> = masked_seed.iter().zip(seed_mask).map(|(a, b)| a ^ b).collect();
    let db_mask = mgf1_sha1(&seed, masked_db.len());
    let db: Vec<u8> = masked_db.iter().zip(db_mask).map(|(a, b)| a ^ b).collect();
    if db[..h_len] != sha1::Sha1::digest(b"")[..] {
        return None;
    }
    let one = db[h_len..].iter().position(|b| *b != 0)? + h_len;
    (db[one] == 1).then(|| db[one + 1..].to_vec())
}

pub struct Certificate {
    pub tbs: Vec<u8>,
    pub signature_algorithm: Vec<u8>,
    pub signature: Vec<u8>,
    pub issuer: Vec<u8>,
    pub subject: Vec<u8>,
    pub not_before: i64,
    pub not_after: i64,
    pub key_algorithm: Vec<u8>,
    pub key: Vec<u8>,
}

fn parse_time(item: &DerItem) -> Option<i64> {
    let s = std::str::from_utf8(item.content).ok()?.strip_suffix('Z')?;
    let (year, rest) = match item.tag {
        0x17 => {
            let y: i32 = s.get(0..2)?.parse().ok()?;
            (if y < 50 { 2000 + y } else { 1900 + y }, s.get(2..)?)
        }
        0x18 => (s.get(0..4)?.parse().ok()?, s.get(4..)?),
        _ => return None,
    };
    let num = |r: std::ops::Range<usize>| -> Option<u32> { rest.get(r)?.parse().ok() };
    let seconds = if rest.len() >= 10 { num(8..10)? } else { 0 };
    let date = chrono::NaiveDate::from_ymd_opt(year, num(0..2)?, num(2..4)?)?;
    let time = date.and_hms_opt(num(4..6)?, num(6..8)?, seconds)?;
    Some(time.and_utc().timestamp())
}

fn algorithm_oid(item: &DerItem) -> Option<Vec<u8>> {
    let parts = der_children(item.content)?;
    let oid = parts.first()?;
    (oid.tag == 0x06).then(|| oid.content.to_vec())
}

fn bit_string(item: &DerItem) -> Option<Vec<u8>> {
    (item.tag == 0x03 && !item.content.is_empty()).then(|| item.content[1..].to_vec())
}

fn split_spki(spki_content: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let parts = der_children(spki_content)?;
    Some((algorithm_oid(parts.first()?)?, bit_string(parts.get(1)?)?))
}

pub fn parse_certificate(der: &[u8]) -> Option<Certificate> {
    let top = der_single(der)?;
    if top.tag != 0x30 {
        return None;
    }
    let parts = der_children(top.content)?;
    if parts.len() != 3 || parts[0].tag != 0x30 {
        return None;
    }
    let tbs = der_children(parts[0].content)?;
    let base = if tbs.first()?.tag == 0xa0 { 1 } else { 0 };
    let field = |i: usize| tbs.get(base + i);
    let validity = der_children(field(3)?.content)?;
    let spki = field(5)?;
    if spki.tag != 0x30 || field(2)?.tag != 0x30 || field(4)?.tag != 0x30 {
        return None;
    }
    let (key_algorithm, key) = split_spki(spki.content)?;
    Some(Certificate {
        tbs: parts[0].raw.to_vec(),
        signature_algorithm: algorithm_oid(&parts[1])?,
        signature: bit_string(&parts[2])?,
        issuer: field(2)?.content.to_vec(),
        subject: field(4)?.content.to_vec(),
        not_before: parse_time(validity.first()?)?,
        not_after: parse_time(validity.get(1)?)?,
        key_algorithm,
        key,
    })
}

fn signed_digest(algorithm: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let (prefix, digest): (u32, Vec<u8>) = match algorithm.strip_prefix(OID_PKCS1_PREFIX)? {
        [0x04] => (0x8001, md5::Md5::digest(data).to_vec()),
        [0x05] => (0x8002, sha1::Sha1::digest(data).to_vec()),
        [0x0e] => (0x8003, sha2::Sha224::digest(data).to_vec()),
        [0x0b] => (0x8004, sha2::Sha256::digest(data).to_vec()),
        [0x0c] => (0x8005, sha2::Sha384::digest(data).to_vec()),
        [0x0d] => (0x8006, sha2::Sha512::digest(data).to_vec()),
        _ => return None,
    };
    Some([crate::frameworks::security::digest_info(prefix)?, digest.as_slice()].concat())
}

fn oid_text(oid: &[u8]) -> String {
    oid.iter().map(|b| format!("{b:02x}")).collect()
}

fn signed_by(cert: &Certificate, key_algorithm: &[u8], key: &[u8]) -> Result<bool, String> {
    if key_algorithm != OID_RSA_ENCRYPTION {
        return Err(format!("issuer key algorithm {}", oid_text(key_algorithm)));
    }
    let Some(t) = signed_digest(&cert.signature_algorithm, &cert.tbs) else {
        return Err(format!("signature algorithm {}", oid_text(&cert.signature_algorithm)));
    };
    let Some(rsa) = parse_rsa_key(key) else { return Ok(false) };
    let k = rsa.size();
    if cert.signature.len() != k {
        return Ok(false);
    }
    Ok(match (rsa_public_op(&rsa, &cert.signature), pkcs1_type1(k, &t)) {
        (Some(em), Some(expected)) => em == expected,
        _ => false,
    })
}

struct Evaluation {
    result: u32,
    chain: Vec<usize>,
}

fn evaluate(certs: &[Vec<u8>], anchors: &[Vec<u8>], anchors_only: bool, now: i64) -> Result<Evaluation, String> {
    let parsed: Vec<Option<Certificate>> = certs.iter().map(|d| parse_certificate(d)).collect();
    let anchor_certs: Vec<Option<Certificate>> = anchors.iter().map(|d| parse_certificate(d)).collect();
    let Some(Some(_)) = parsed.first() else {
        return Ok(Evaluation { result: RESULT_FATAL, chain: vec![0] });
    };
    let mut chain = vec![0usize];
    let mut trusted = false;
    let mut times_ok = true;
    for _ in 0..16 {
        let cur_index = *chain.last().unwrap_or(&0);
        let Some(cur) = parsed[cur_index].as_ref() else { break };
        times_ok &= cur.not_before <= now && now <= cur.not_after;
        if anchors.contains(&certs[cur_index]) {
            trusted = true;
            break;
        }
        if !anchors_only && webpki_roots::TLS_SERVER_ROOTS.iter().any(|a| a.subject.as_ref() == cur.subject.as_slice() && split_spki(a.subject_public_key_info.as_ref()).is_some_and(|(alg, key)| alg == cur.key_algorithm && key == cur.key)) {
            trusted = true;
            break;
        }
        let mut anchored = false;
        for a in anchor_certs.iter().flatten() {
            if a.subject == cur.issuer && signed_by(cur, &a.key_algorithm, &a.key)? {
                times_ok &= a.not_before <= now && now <= a.not_after;
                anchored = true;
                break;
            }
        }
        if !anchored && !anchors_only {
            for a in webpki_roots::TLS_SERVER_ROOTS.iter().filter(|a| a.subject.as_ref() == cur.issuer.as_slice()) {
                if let Some((alg, key)) = split_spki(a.subject_public_key_info.as_ref()) {
                    if signed_by(cur, &alg, &key)? {
                        anchored = true;
                        break;
                    }
                }
            }
        }
        if anchored {
            trusted = true;
            break;
        }
        if cur.subject == cur.issuer {
            break;
        }
        let mut next = None;
        for (i, c) in parsed.iter().enumerate() {
            let Some(c) = c else { continue };
            if chain.contains(&i) || c.subject != cur.issuer {
                continue;
            }
            if signed_by(cur, &c.key_algorithm, &c.key)? {
                next = Some(i);
                break;
            }
        }
        match next {
            Some(i) => chain.push(i),
            None => break,
        }
    }
    let result = if trusted && times_ok { RESULT_UNSPECIFIED } else { RESULT_RECOVERABLE };
    Ok(Evaluation { result, chain })
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CertificateData {
    pub der: Vec<u8>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PolicyData {
    ssl: bool,
    #[serde(default)]
    host: Option<String>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TrustData {
    certs: Vec<Id>,
    anchors: Option<Vec<Id>>,
    anchors_only: bool,
    policies: Vec<Id>,
    result: Option<u32>,
    chain: Vec<Id>,
    #[serde(default)]
    ssl_host: Option<String>,
    #[serde(default)]
    verify_date: Option<f64>,
    #[serde(default)]
    exceptions: Option<Vec<u8>>,
}

pub fn new_certificate(m: &mut Machine, der: Vec<u8>) -> Id {
    let cls = objc::class_named(m, "SecCertificate");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CertificateData { der });
    o
}

fn certificate_der(m: &Machine, cert: Id) -> Option<Vec<u8>> {
    m.objc.host::<CertificateData>(cert).map(|c| c.der.clone())
}

fn certificate_create_with_data(m: &mut Machine) {
    let (_alloc, data): (GuestPtr, Id) = m.args();
    if data == NIL {
        m.ret_u32(0);
        return;
    }
    let der = crate::foundation::data::bytes_of(m, data);
    if parse_certificate(&der).is_none() {
        m.ret_u32(0);
        return;
    }
    let o = new_certificate(m, der);
    m.ret_u32(o);
}

fn certificate_copy_data(m: &mut Machine) {
    let (cert,): (Id,) = m.args();
    let Some(der) = certificate_der(m, cert) else {
        m.crash(&format!("SecCertificateCopyData called with {cert:#x}, which is not a SecCertificate"));
    };
    let r = crate::foundation::data::new_data(m, &der);
    m.ret_u32(r);
}

fn policy_create_basic_x509(m: &mut Machine) {
    let cls = objc::class_named(m, "SecPolicy");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, PolicyData { ssl: false, host: None });
    m.ret_u32(o);
}

fn policy_create_ssl(m: &mut Machine) {
    let (_server, hostname): (bool, Id) = m.args();
    let host = if hostname == NIL { None } else { Some(to_rust(m, hostname)) };
    let cls = objc::class_named(m, "SecPolicy");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, PolicyData { ssl: true, host });
    m.ret_u32(o);
}

fn objects_of(m: &mut Machine, v: Id) -> Vec<Id> {
    if v == NIL {
        Vec::new()
    } else if objc::is_kind_of(m, v, "NSArray") {
        crate::foundation::array::items_of(m, v)
    } else {
        vec![v]
    }
}

fn trust_create(m: &mut Machine) {
    let (certificates, policies, out): (Id, Id, GuestPtr) = m.args();
    let certs = objects_of(m, certificates);
    if out == 0 || certs.is_empty() || certs.iter().any(|c| certificate_der(m, *c).is_none()) {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let policies = objects_of(m, policies);
    let ssl_host = policies.iter().find_map(|p| m.objc.host::<PolicyData>(*p).filter(|d| d.ssl).and_then(|d| d.host.clone()));
    for o in certs.iter().chain(policies.iter()) {
        objc::retain(m, *o);
    }
    let cls = objc::class_named(m, "SecTrust");
    let t = alloc_object(m, cls);
    m.objc.set_host(t, TrustData { certs, policies, ssl_host, ..TrustData::default() });
    m.mem_mut().write_u32(out, t);
    m.ret_i32(ERR_SUCCESS);
}

fn name_matches(leaf: &[u8], host: &str) -> bool {
    let der = rustls::pki_types::CertificateDer::from(leaf);
    let Ok(parsed) = rustls::server::ParsedCertificate::try_from(&der) else {
        return false;
    };
    let Ok(name) = rustls::pki_types::ServerName::try_from(host) else {
        return false;
    };
    rustls::client::verify_server_name(&parsed, &name).is_ok()
}

pub fn new_peer_trust(m: &mut Machine, chain: &[Vec<u8>], host: Option<String>) -> Id {
    let certs: Vec<Id> = chain.iter().map(|d| new_certificate(m, d.clone())).collect();
    let cls = objc::class_named(m, "SecTrust");
    let t = alloc_object(m, cls);
    m.objc.set_host(t, TrustData { certs, ssl_host: host, ..TrustData::default() });
    t
}

pub fn new_evaluated_basic_trust(m: &mut Machine, certs: &[Id], what: &str) -> (Id, Vec<Id>) {
    let cls = objc::class_named(m, "SecPolicy");
    let policy = alloc_object(m, cls);
    m.objc.set_host(policy, PolicyData { ssl: false, host: None });
    for c in certs {
        objc::retain(m, *c);
    }
    let cls = objc::class_named(m, "SecTrust");
    let t = alloc_object(m, cls);
    m.objc.set_host(t, TrustData { certs: certs.to_vec(), policies: vec![policy], ..TrustData::default() });
    ensure_evaluated(m, t, what);
    let chain = trust(m, t, what).chain.clone();
    (t, chain)
}

fn trust<'a>(m: &'a mut Machine, t: Id, what: &str) -> &'a mut TrustData {
    if m.objc.host::<TrustData>(t).is_none() {
        m.crash(&format!("{what} called with {t:#x}, which is not a SecTrust"));
    }
    m.objc.host_mut::<TrustData>(t).expect("SecTrust")
}

fn trust_set_anchors(m: &mut Machine) {
    let (t, anchors): (Id, Id) = m.args();
    let list = objects_of(m, anchors);
    if list.iter().any(|c| certificate_der(m, *c).is_none()) {
        m.ret_i32(ERR_PARAM);
        return;
    }
    for c in &list {
        objc::retain(m, *c);
    }
    let d = trust(m, t, "SecTrustSetAnchorCertificates");
    let old = d.anchors.replace(list).unwrap_or_default();
    d.anchors_only = true;
    d.result = None;
    for c in old {
        objc::release(m, c);
    }
    m.ret_i32(ERR_SUCCESS);
}

fn trust_set_anchors_only(m: &mut Machine) {
    let (t, only): (Id, u32) = m.args();
    let d = trust(m, t, "SecTrustSetAnchorCertificatesOnly");
    d.anchors_only = only & 0xff != 0;
    d.result = None;
    m.ret_i32(ERR_SUCCESS);
}

fn ensure_evaluated(m: &mut Machine, t: Id, what: &str) -> u32 {
    if let Some(r) = trust(m, t, what).result {
        return r;
    }
    let (cert_ids, anchor_ids, only) = {
        let d = trust(m, t, what);
        (d.certs.clone(), d.anchors.clone().unwrap_or_default(), d.anchors_only)
    };
    let certs: Vec<Vec<u8>> = cert_ids.iter().map(|c| certificate_der(m, *c).unwrap_or_default()).collect();
    let anchors: Vec<Vec<u8>> = anchor_ids.iter().map(|c| certificate_der(m, *c).unwrap_or_default()).collect();
    let now = trust(m, t, what).verify_date.unwrap_or_else(crate::clock::unix_now) as i64;
    let e = match evaluate(&certs, &anchors, only, now) {
        Ok(e) => e,
        Err(what_failed) => m.crash(&format!("SecTrustEvaluate: certificates using the {what_failed} are not implemented yet")),
    };
    let host = trust(m, t, what).ssl_host.clone();
    let result = match (e.result, host, certs.first()) {
        (RESULT_UNSPECIFIED, Some(h), Some(leaf)) if !name_matches(leaf, &h) => RESULT_RECOVERABLE,
        (r, _, _) => r,
    };
    let excepted = certs.first().map(|leaf| exception_blob(leaf));
    let result = if result == RESULT_RECOVERABLE && excepted.is_some() && trust(m, t, what).exceptions == excepted { RESULT_PROCEED } else { result };
    let mut chain: Vec<Id> = e.chain.iter().map(|i| cert_ids[*i]).collect();
    let last_der = chain.last().and_then(|c| certificate_der(m, *c)).unwrap_or_default();
    if let Some(last) = parse_certificate(&last_der) {
        for (a, der) in anchor_ids.iter().zip(&anchors) {
            let Some(c) = parse_certificate(der) else { continue };
            if c.subject == last.issuer && c.subject != last.subject {
                chain.push(*a);
                break;
            }
        }
    }
    for c in &chain {
        objc::retain(m, *c);
    }
    let d = trust(m, t, what);
    let old = std::mem::replace(&mut d.chain, chain);
    d.result = Some(result);
    for c in old {
        objc::release(m, c);
    }
    result
}

fn trust_evaluate(m: &mut Machine) {
    let (t, out): (Id, GuestPtr) = m.args();
    trust(m, t, "SecTrustEvaluate").result = None;
    let r = ensure_evaluated(m, t, "SecTrustEvaluate");
    if out != 0 {
        m.mem_mut().write_u32(out, r);
    }
    m.ret_i32(ERR_SUCCESS);
}

fn exception_blob(leaf: &[u8]) -> Vec<u8> {
    let mut v = b"appemulon-trust-exception:".to_vec();
    v.extend_from_slice(&sha2::Sha256::digest(leaf));
    v
}

fn trust_set_policies(m: &mut Machine) {
    let (t, policies): (Id, Id) = m.args();
    let list = objects_of(m, policies);
    if list.iter().any(|p| m.objc.host::<PolicyData>(*p).is_none()) {
        m.ret_i32(ERR_PARAM);
        return;
    }
    for p in &list {
        objc::retain(m, *p);
    }
    let ssl_host = list.iter().find_map(|p| m.objc.host::<PolicyData>(*p).filter(|d| d.ssl).and_then(|d| d.host.clone()));
    let d = trust(m, t, "SecTrustSetPolicies");
    let old = std::mem::replace(&mut d.policies, list);
    d.ssl_host = ssl_host;
    d.result = None;
    release_all(m, old);
    m.ret_i32(ERR_SUCCESS);
}

fn trust_set_verify_date(m: &mut Machine) {
    let (t, date): (Id, Id) = m.args();
    if date == NIL {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let when = crate::foundation::date::interval_of(m, date) + crate::foundation::date::REFERENCE_EPOCH;
    let d = trust(m, t, "SecTrustSetVerifyDate");
    d.verify_date = Some(when);
    d.result = None;
    m.ret_i32(ERR_SUCCESS);
}

fn trust_copy_exceptions(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    ensure_evaluated(m, t, "SecTrustCopyExceptions");
    let leaf = trust(m, t, "SecTrustCopyExceptions").certs.first().copied();
    let der = leaf.and_then(|c| certificate_der(m, c)).unwrap_or_default();
    let r = crate::foundation::data::new_data(m, &exception_blob(&der));
    m.ret_u32(r);
}

fn trust_set_exceptions(m: &mut Machine) {
    let (t, data): (Id, Id) = m.args();
    let blob = if data == NIL { None } else { Some(crate::foundation::data::bytes_of(m, data)) };
    let leaf = trust(m, t, "SecTrustSetExceptions").certs.first().copied();
    let der = leaf.and_then(|c| certificate_der(m, c)).unwrap_or_default();
    let applies = blob.as_deref() == Some(exception_blob(&der).as_slice());
    let d = trust(m, t, "SecTrustSetExceptions");
    d.exceptions = blob;
    d.result = None;
    m.ret_bool(applies);
}

fn trust_copy_info(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    ensure_evaluated(m, t, "SecTrustCopyInfo");
    let r = crate::foundation::dictionary::new_dict(m, &[]);
    m.ret_u32(r);
}

fn trust_get_result(m: &mut Machine) {
    let (t, out): (Id, GuestPtr) = m.args();
    let r = trust(m, t, "SecTrustGetTrustResult").result.unwrap_or(0);
    if out != 0 {
        m.mem_mut().write_u32(out, r);
    }
    m.ret_i32(ERR_SUCCESS);
}

fn trust_certificate_count(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    ensure_evaluated(m, t, "SecTrustGetCertificateCount");
    let n = trust(m, t, "SecTrustGetCertificateCount").chain.len();
    m.ret_u32(n as u32);
}

fn trust_certificate_at(m: &mut Machine) {
    let (t, index): (Id, u32) = m.args();
    ensure_evaluated(m, t, "SecTrustGetCertificateAtIndex");
    let r = trust(m, t, "SecTrustGetCertificateAtIndex").chain.get(index as usize).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn trust_copy_public_key(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    ensure_evaluated(m, t, "SecTrustCopyPublicKey");
    let leaf = trust(m, t, "SecTrustCopyPublicKey").chain.first().copied().unwrap_or(NIL);
    let cert = certificate_der(m, leaf).and_then(|d| parse_certificate(&d));
    let Some(cert) = cert.filter(|c| c.key_algorithm == OID_RSA_ENCRYPTION && parse_rsa_key(&c.key).is_some()) else {
        m.ret_u32(0);
        return;
    };
    let k = crate::frameworks::security::new_key(m, cert.key, false);
    m.ret_u32(k);
}

fn release_all(m: &mut Machine, ids: Vec<Id>) {
    for o in ids {
        objc::release(m, o);
    }
}

fn trust_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<TrustData>(this) {
        let mut ids = std::mem::take(&mut d.certs);
        ids.extend(d.anchors.take().unwrap_or_default());
        ids.append(&mut d.policies);
        ids.append(&mut d.chain);
        release_all(m, ids);
    }
    objc::free_object(m, this);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_SecCertificateCreateWithData", certificate_create_with_data),
    ("_SecCertificateCopyData", certificate_copy_data),
    ("_SecPolicyCreateBasicX509", policy_create_basic_x509),
    ("_SecPolicyCreateSSL", policy_create_ssl),
    ("_SecTrustCreateWithCertificates", trust_create),
    ("_SecTrustSetAnchorCertificates", trust_set_anchors),
    ("_SecTrustSetAnchorCertificatesOnly", trust_set_anchors_only),
    ("_SecTrustEvaluate", trust_evaluate),
    ("_SecTrustGetTrustResult", trust_get_result),
    ("_SecTrustGetCertificateCount", trust_certificate_count),
    ("_SecTrustGetCertificateAtIndex", trust_certificate_at),
    ("_SecTrustCopyPublicKey", trust_copy_public_key),
    ("_SecTrustSetPolicies", trust_set_policies),
    ("_SecTrustSetVerifyDate", trust_set_verify_date),
    ("_SecTrustCopyExceptions", trust_copy_exceptions),
    ("_SecTrustSetExceptions", trust_set_exceptions),
    ("_SecTrustCopyInfo", trust_copy_info),
];

fn k_extended_validation(m: &mut Machine) -> GuestPtr {
    super::coremedia::string_cell(m, "ExtendedValidation")
}

pub const DATA: &[(&str, super::DataFn)] = &[("_kSecTrustInfoExtendedValidationKey", k_extended_validation)];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "SecCertificate", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "SecPolicy", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "SecTrust", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", trust_dealloc)] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssl_policy_keeps_its_host() {
        let mut b = crate::testbench::Bench::new();
        let host = b.string("example.com");
        let p = b.call_u32("_SecPolicyCreateSSL", &[1, host]);
        let d = b.m.objc.host::<PolicyData>(p).expect("policy");
        assert!(d.ssl);
        assert_eq!(d.host.as_deref(), Some("example.com"));
    }

    #[test]
    fn rsa_round_trip() {
        let (public, private) = generate_rsa(512).expect("keygen");
        let pk = parse_rsa_key(&public).expect("public");
        let sk = parse_rsa_key(&private).expect("private");
        assert_eq!(pk.n, sk.n);
        assert_eq!(pk.size(), 64);
        let em = pkcs1_type2(64, b"hello").expect("pad");
        let c = rsa_public_op(&pk, &em).expect("encrypt");
        let back = rsa_private_op(&sk, &c).expect("decrypt");
        assert_eq!(pkcs1_type2_unpad(&back).expect("unpad"), b"hello");
        let em = oaep_sha1_pad(64, b"oaep").expect("oaep");
        let c = rsa_public_op(&pk, &em).expect("encrypt");
        let back = rsa_private_op(&sk, &c).expect("decrypt");
        assert_eq!(oaep_sha1_unpad(&back).expect("unpad"), b"oaep");
    }

    #[test]
    fn certificate_times() {
        let utc = [0x17, 0x0d, b'2', b'4', b'0', b'1', b'0', b'2', b'0', b'3', b'0', b'4', b'0', b'5', b'Z'];
        let mut i = 0;
        let item = der_read(&utc, &mut i).expect("der");
        assert_eq!(parse_time(&item), Some(1704164645));
    }
}
