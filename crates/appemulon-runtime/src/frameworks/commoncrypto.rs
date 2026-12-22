use crate::{HostFn, Machine};
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use appemulon_cpu::GuestPtr;
use md5::Digest;
use std::collections::HashMap;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(with = "crate::savestate::idle_digest")]
    sha1: HashMap<GuestPtr, sha1::Sha1>,
    #[serde(with = "crate::savestate::idle_digest")]
    sha256: HashMap<GuestPtr, sha2::Sha256>,
    #[serde(with = "crate::savestate::idle_digest")]
    sha512: HashMap<GuestPtr, sha2::Sha512>,
    #[serde(with = "crate::savestate::idle_digest")]
    md5: HashMap<GuestPtr, md5::Md5>,
    hmac: HashMap<GuestPtr, (u32, Vec<u8>, Vec<u8>)>,
    cryptors: HashMap<GuestPtr, Cryptor>,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Engine {
    Block { cipher: Cipher, bs: usize, chain: Vec<u8>, pad: bool, ecb: bool },
    Stream { s: Vec<u8>, i: usize, j: usize },
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Cryptor {
    encrypt: bool,
    engine: Engine,
    pending: Vec<u8>,
}

fn one_shot<D: Digest>(m: &mut Machine) {
    let (data, len, out): (GuestPtr, u32, GuestPtr) = m.args();
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(data, len).to_vec() };
    let digest = D::digest(&bytes);
    m.mem_mut().write_bytes(out, &digest);
    m.ret_u32(out);
}

fn cc_md5(m: &mut Machine) {
    one_shot::<md5::Md5>(m)
}

fn md4(data: &[u8]) -> [u8; 16] {
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_le_bytes());
    let mut st = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in msg.as_chunks::<64>().0.iter() {
        let x: Vec<u32> = block.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect();
        let [mut a, mut b, mut c, mut d] = st;
        let f = |x: u32, y: u32, z: u32| (x & y) | (!x & z);
        let g = |x: u32, y: u32, z: u32| (x & y) | (x & z) | (y & z);
        let h = |x: u32, y: u32, z: u32| x ^ y ^ z;
        for i in [0usize, 4, 8, 12] {
            a = a.wrapping_add(f(b, c, d)).wrapping_add(x[i]).rotate_left(3);
            d = d.wrapping_add(f(a, b, c)).wrapping_add(x[i + 1]).rotate_left(7);
            c = c.wrapping_add(f(d, a, b)).wrapping_add(x[i + 2]).rotate_left(11);
            b = b.wrapping_add(f(c, d, a)).wrapping_add(x[i + 3]).rotate_left(19);
        }
        for i in 0..4usize {
            a = a.wrapping_add(g(b, c, d)).wrapping_add(x[i]).wrapping_add(0x5a82_7999).rotate_left(3);
            d = d.wrapping_add(g(a, b, c)).wrapping_add(x[i + 4]).wrapping_add(0x5a82_7999).rotate_left(5);
            c = c.wrapping_add(g(d, a, b)).wrapping_add(x[i + 8]).wrapping_add(0x5a82_7999).rotate_left(9);
            b = b.wrapping_add(g(c, d, a)).wrapping_add(x[i + 12]).wrapping_add(0x5a82_7999).rotate_left(13);
        }
        for i in [0usize, 2, 1, 3] {
            a = a.wrapping_add(h(b, c, d)).wrapping_add(x[i]).wrapping_add(0x6ed9_eba1).rotate_left(3);
            d = d.wrapping_add(h(a, b, c)).wrapping_add(x[i + 8]).wrapping_add(0x6ed9_eba1).rotate_left(9);
            c = c.wrapping_add(h(d, a, b)).wrapping_add(x[i + 4]).wrapping_add(0x6ed9_eba1).rotate_left(11);
            b = b.wrapping_add(h(c, d, a)).wrapping_add(x[i + 12]).wrapping_add(0x6ed9_eba1).rotate_left(15);
        }
        st = [st[0].wrapping_add(a), st[1].wrapping_add(b), st[2].wrapping_add(c), st[3].wrapping_add(d)];
    }
    let mut out = [0u8; 16];
    for (i, w) in st.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

fn cc_md4(m: &mut Machine) {
    let (data, len, out): (GuestPtr, u32, GuestPtr) = m.args();
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(data, len).to_vec() };
    let digest = md4(&bytes);
    m.mem_mut().write_bytes(out, &digest);
    m.ret_u32(out);
}

fn cc_sha1(m: &mut Machine) {
    one_shot::<sha1::Sha1>(m)
}

fn cc_sha256(m: &mut Machine) {
    one_shot::<sha2::Sha256>(m)
}

fn cc_sha224(m: &mut Machine) {
    one_shot::<sha2::Sha224>(m)
}

fn cc_sha384(m: &mut Machine) {
    one_shot::<sha2::Sha384>(m)
}

fn cc_sha512(m: &mut Machine) {
    one_shot::<sha2::Sha512>(m)
}

fn sha1_init(m: &mut Machine) {
    let (ctx,): (GuestPtr,) = m.args();
    m.fw.crypto.sha1.insert(ctx, sha1::Sha1::new());
    m.ret_i32(1);
}

fn sha1_update(m: &mut Machine) {
    let (ctx, data, len): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(data, len).to_vec() };
    match m.fw.crypto.sha1.get_mut(&ctx) {
        Some(h) => h.update(&bytes),
        None => m.crash("CC_SHA1_Update on a context that was not initialised with CC_SHA1_Init"),
    }
    m.ret_i32(1);
}

fn sha1_final(m: &mut Machine) {
    let (out, ctx): (GuestPtr, GuestPtr) = m.args();
    let Some(h) = m.fw.crypto.sha1.remove(&ctx) else {
        m.crash("CC_SHA1_Final on a context that was not initialised with CC_SHA1_Init");
    };
    let d = h.finalize();
    m.mem_mut().write_bytes(out, &d);
    m.ret_i32(1);
}

fn sha256_init(m: &mut Machine) {
    let (ctx,): (GuestPtr,) = m.args();
    m.fw.crypto.sha256.insert(ctx, sha2::Sha256::new());
    m.ret_i32(1);
}

fn sha256_update(m: &mut Machine) {
    let (ctx, data, len): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(data, len).to_vec() };
    match m.fw.crypto.sha256.get_mut(&ctx) {
        Some(h) => h.update(&bytes),
        None => m.crash("CC_SHA256_Update on a context that was not initialised with CC_SHA256_Init"),
    }
    m.ret_i32(1);
}

fn sha256_final(m: &mut Machine) {
    let (out, ctx): (GuestPtr, GuestPtr) = m.args();
    let Some(h) = m.fw.crypto.sha256.remove(&ctx) else {
        m.crash("CC_SHA256_Final on a context that was not initialised with CC_SHA256_Init");
    };
    let d = h.finalize();
    m.mem_mut().write_bytes(out, &d);
    m.ret_i32(1);
}

fn sha512_init(m: &mut Machine) {
    let (ctx,): (GuestPtr,) = m.args();
    m.fw.crypto.sha512.insert(ctx, sha2::Sha512::new());
    m.ret_i32(1);
}

fn sha512_update(m: &mut Machine) {
    let (ctx, data, len): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(data, len).to_vec() };
    match m.fw.crypto.sha512.get_mut(&ctx) {
        Some(h) => h.update(&bytes),
        None => m.crash("CC_SHA512_Update on a context that was not initialised with CC_SHA512_Init"),
    }
    m.ret_i32(1);
}

fn sha512_final(m: &mut Machine) {
    let (out, ctx): (GuestPtr, GuestPtr) = m.args();
    let Some(h) = m.fw.crypto.sha512.remove(&ctx) else {
        m.crash("CC_SHA512_Final on a context that was not initialised with CC_SHA512_Init");
    };
    let d = h.finalize();
    m.mem_mut().write_bytes(out, &d);
    m.ret_i32(1);
}

fn md5_init(m: &mut Machine) {
    let (ctx,): (GuestPtr,) = m.args();
    m.fw.crypto.md5.insert(ctx, md5::Md5::new());
    m.ret_i32(1);
}

fn md5_update(m: &mut Machine) {
    let (ctx, data, len): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(data, len).to_vec() };
    match m.fw.crypto.md5.get_mut(&ctx) {
        Some(h) => h.update(&bytes),
        None => m.crash("CC_MD5_Update on a context that was not initialised with CC_MD5_Init"),
    }
    m.ret_i32(1);
}

fn md5_final(m: &mut Machine) {
    let (out, ctx): (GuestPtr, GuestPtr) = m.args();
    let Some(h) = m.fw.crypto.md5.remove(&ctx) else {
        m.crash("CC_MD5_Final on a context that was not initialised with CC_MD5_Init");
    };
    let d = h.finalize();
    m.mem_mut().write_bytes(out, &d);
    m.ret_i32(1);
}

const PARAM_ERROR: i32 = -4300;
const BUFFER_TOO_SMALL: i32 = -4301;
const ALIGNMENT_ERROR: i32 = -4303;
const DECODE_ERROR: i32 = -4304;

type BlockFn<const N: usize> = Box<dyn Fn(&mut [u8; N], bool)>;

enum Cipher {
    Aes(BlockFn<16>, u32, Vec<u8>),
    Des(BlockFn<8>, u32, Vec<u8>),
}

impl serde::Serialize for Cipher {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Cipher::Aes(_, alg, key) | Cipher::Des(_, alg, key) => (alg, key).serialize(s),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Cipher {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (alg, key): (u32, Vec<u8>) = serde::Deserialize::deserialize(d)?;
        block_cipher(alg, &key).ok_or_else(|| <D::Error as serde::de::Error>::custom("a saved cipher key is invalid"))
    }
}

fn block_cipher(alg: u32, key: &[u8]) -> Option<Cipher> {
    match alg {
        0 => {
            let k = key.to_vec();
            match k.len() {
                16 => {
                    let c = aes::Aes128::new_from_slice(&k).ok()?;
                    Some(Cipher::Aes(Box::new(move |b: &mut [u8; 16], enc| {
                        let ga = aes::Block::from_mut_slice(b);
                        if enc {
                            c.encrypt_block(ga)
                        } else {
                            c.decrypt_block(ga)
                        }
                    }), 0, k.clone()))
                }
                24 => {
                    let c = aes::Aes192::new_from_slice(&k).ok()?;
                    Some(Cipher::Aes(Box::new(move |b: &mut [u8; 16], enc| {
                        let ga = aes::Block::from_mut_slice(b);
                        if enc {
                            c.encrypt_block(ga)
                        } else {
                            c.decrypt_block(ga)
                        }
                    }), 0, k.clone()))
                }
                32 => {
                    let c = aes::Aes256::new_from_slice(&k).ok()?;
                    Some(Cipher::Aes(Box::new(move |b: &mut [u8; 16], enc| {
                        let ga = aes::Block::from_mut_slice(b);
                        if enc {
                            c.encrypt_block(ga)
                        } else {
                            c.decrypt_block(ga)
                        }
                    }), 0, k.clone()))
                }
                _ => None,
            }
        }
        1 if key.len() == 8 => {
            let c = des::Des::new_from_slice(key).ok()?;
            Some(Cipher::Des(Box::new(move |b: &mut [u8; 8], enc| {
                let ga = des::cipher::Block::<des::Des>::from_mut_slice(b);
                if enc {
                    c.encrypt_block(ga)
                } else {
                    c.decrypt_block(ga)
                }
            }), 1, key.to_vec()))
        }
        2 if key.len() == 24 => {
            let c = des::TdesEde3::new_from_slice(key).ok()?;
            Some(Cipher::Des(Box::new(move |b: &mut [u8; 8], enc| {
                let ga = des::cipher::Block::<des::TdesEde3>::from_mut_slice(b);
                if enc {
                    c.encrypt_block(ga)
                } else {
                    c.decrypt_block(ga)
                }
            }), 2, key.to_vec()))
        }
        _ => None,
    }
}

fn run_blocks(cipher: &Cipher, data: &mut [u8], iv: &[u8], encrypt: bool, ecb: bool) {
    let bs = match cipher {
        Cipher::Aes(..) => 16,
        Cipher::Des(..) => 8,
    };
    let mut prev = iv.to_vec();
    prev.resize(bs, 0);
    for chunk in data.chunks_exact_mut(bs) {
        let input = chunk.to_vec();
        if encrypt && !ecb {
            for (c, p) in chunk.iter_mut().zip(&prev) {
                *c ^= p;
            }
        }
        match cipher {
            Cipher::Aes(f, ..) => {
                let mut b = [0u8; 16];
                b.copy_from_slice(chunk);
                f(&mut b, encrypt);
                chunk.copy_from_slice(&b);
            }
            Cipher::Des(f, ..) => {
                let mut b = [0u8; 8];
                b.copy_from_slice(chunk);
                f(&mut b, encrypt);
                chunk.copy_from_slice(&b);
            }
        }
        if !encrypt && !ecb {
            for (c, p) in chunk.iter_mut().zip(&prev) {
                *c ^= p;
            }
        }
        prev = if encrypt { chunk.to_vec() } else { input };
    }
}

pub(crate) fn rc4(key: &[u8], data: &mut [u8]) {
    let mut s = rc4_state(key);
    let (mut i, mut j) = (0usize, 0usize);
    for b in data.iter_mut() {
        i = (i + 1) & 255;
        j = (j + s[i] as usize) & 255;
        s.swap(i, j);
        *b ^= s[(s[i] as usize + s[j] as usize) & 255];
    }
}

fn crypt(m: &mut Machine) {
    let (op, alg, options, key, key_len, iv, input, in_len, out, out_avail, moved): (u32, u32, u32, GuestPtr, u32, GuestPtr, GuestPtr, u32, GuestPtr, u32, GuestPtr) = m.args();
    let key_bytes = m.mem().bytes(key, key_len.max(1)).to_vec()[..key_len as usize].to_vec();
    let mut data = if in_len == 0 { Vec::new() } else { m.mem().bytes(input, in_len).to_vec() };
    let encrypt = op == 0;
    let result: Result<Vec<u8>, i32> = if alg == 4 {
        if key_bytes.is_empty() {
            Err(PARAM_ERROR)
        } else {
            rc4(&key_bytes, &mut data);
            Ok(data)
        }
    } else {
        match block_cipher(alg, &key_bytes) {
            None if matches!(alg, 0..=2) => Err(PARAM_ERROR),
            None => m.crash(&format!("CCCrypt algorithm {alg} (CAST/RC2/Blowfish) is not implemented")),
            Some(c) => {
                let bs = if alg == 0 { 16 } else { 8 };
                let pad = options & 1 != 0;
                let ecb = options & 2 != 0;
                let iv_bytes = if iv == 0 || ecb { vec![0u8; bs] } else { m.mem().bytes(iv, bs as u32).to_vec() };
                if encrypt {
                    if pad {
                        let n = bs - data.len() % bs;
                        data.extend(std::iter::repeat_n(n as u8, n));
                    }
                    if data.len() % bs != 0 {
                        Err(ALIGNMENT_ERROR)
                    } else {
                        run_blocks(&c, &mut data, &iv_bytes, true, ecb);
                        Ok(data)
                    }
                } else if data.len() % bs != 0 {
                    Err(ALIGNMENT_ERROR)
                } else {
                    run_blocks(&c, &mut data, &iv_bytes, false, ecb);
                    if pad {
                        let n = data.last().copied().unwrap_or(0) as usize;
                        if n == 0 || n > bs || n > data.len() || !data[data.len() - n..].iter().all(|b| *b as usize == n) {
                            Err(DECODE_ERROR)
                        } else {
                            data.truncate(data.len() - n);
                            Ok(data)
                        }
                    } else {
                        Ok(data)
                    }
                }
            }
        }
    };
    match result {
        Ok(bytes) => {
            if moved != 0 {
                m.mem_mut().write_u32(moved, bytes.len() as u32);
            }
            if bytes.len() as u32 > out_avail {
                m.ret_i32(BUFFER_TOO_SMALL);
                return;
            }
            m.mem_mut().write_bytes(out, &bytes);
            m.ret_i32(0);
        }
        Err(e) => {
            if moved != 0 {
                m.mem_mut().write_u32(moved, 0);
            }
            m.ret_i32(e);
        }
    }
}

fn hmac_bytes<D: Digest + hmac::digest::core_api::BlockSizeUser>(key: &[u8], data: &[u8]) -> Vec<u8> {
    use hmac::Mac;
    let mut mac = <hmac::SimpleHmac<D> as Mac>::new_from_slice(key).expect("hmac accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn hmac_init(m: &mut Machine) {
    let (ctx, alg, key, key_len): (GuestPtr, u32, GuestPtr, u32) = m.args();
    if alg > 5 {
        m.crash(&format!("CCHmacInit: algorithm {alg} does not exist"));
    }
    let k = if key_len == 0 { Vec::new() } else { m.mem().bytes(key, key_len).to_vec() };
    m.fw.crypto.hmac.insert(ctx, (alg, k, Vec::new()));
}

fn hmac_update(m: &mut Machine) {
    let (ctx, data, len): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(data, len).to_vec() };
    match m.fw.crypto.hmac.get_mut(&ctx) {
        Some(h) => h.2.extend_from_slice(&bytes),
        None => m.crash("CCHmacUpdate on a context that was not initialised with CCHmacInit"),
    }
}

fn hmac_final(m: &mut Machine) {
    let (ctx, out): (GuestPtr, GuestPtr) = m.args();
    let Some((alg, k, d)) = m.fw.crypto.hmac.remove(&ctx) else {
        m.crash("CCHmacFinal on a context that was not initialised with CCHmacInit");
    };
    let mac = hmac_for(m, alg, &k, &d);
    m.mem_mut().write_bytes(out, &mac);
}

fn cc_hmac(m: &mut Machine) {
    let (alg, key, key_len, data, data_len, out): (u32, GuestPtr, u32, GuestPtr, u32, GuestPtr) = m.args();
    let k = m.mem().bytes(key, key_len).to_vec();
    let d = m.mem().bytes(data, data_len).to_vec();
    let mac = hmac_for(m, alg, &k, &d);
    m.mem_mut().write_bytes(out, &mac);
}

pub(crate) type HmacFn = fn(&[u8], &[u8]) -> Vec<u8>;

pub(crate) fn hmac_fn(alg: u32) -> Option<HmacFn> {
    Some(match alg {
        0 => hmac_bytes::<sha1::Sha1>,
        1 => hmac_bytes::<md5::Md5>,
        2 => hmac_bytes::<sha2::Sha256>,
        3 => hmac_bytes::<sha2::Sha384>,
        4 => hmac_bytes::<sha2::Sha512>,
        5 => hmac_bytes::<sha2::Sha224>,
        _ => return None,
    })
}

fn hmac_for(m: &mut Machine, alg: u32, k: &[u8], d: &[u8]) -> Vec<u8> {
    match hmac_fn(alg) {
        Some(f) => f(k, d),
        None => m.crash(&format!("CCHmac: algorithm {alg} does not exist")),
    }
}

pub(crate) fn pbkdf2(prf: HmacFn, password: &[u8], salt: &[u8], rounds: u32, len: usize) -> Vec<u8> {
    let mut key = Vec::with_capacity(len);
    let mut block = 1u32;
    while key.len() < len {
        let mut s = salt.to_vec();
        s.extend_from_slice(&block.to_be_bytes());
        let mut u = prf(password, &s);
        let mut t = u.clone();
        for _ in 1..rounds {
            u = prf(password, &u);
            for (a, b) in t.iter_mut().zip(&u) {
                *a ^= b;
            }
        }
        key.extend_from_slice(&t);
        block += 1;
    }
    key.truncate(len);
    key
}

fn key_derivation_pbkdf(m: &mut Machine) {
    let (alg, pw, pw_len, salt, salt_len, prf, rounds, out, out_len): (u32, GuestPtr, u32, GuestPtr, u32, u32, u32, GuestPtr, u32) = m.args();
    let mac = match prf {
        1 => hmac_fn(0),
        2 => hmac_fn(5),
        3 => hmac_fn(2),
        4 => hmac_fn(3),
        5 => hmac_fn(4),
        _ => None,
    };
    let Some(mac) = mac.filter(|_| alg == 2 && rounds != 0 && out != 0 && out_len != 0) else {
        m.ret_i32(-4300);
        return;
    };
    let password = m.mem().bytes(pw, pw_len).to_vec();
    let salt = m.mem().bytes(salt, salt_len).to_vec();
    let key = pbkdf2(mac, &password, &salt, rounds, out_len as usize);
    m.mem_mut().write_bytes(out, &key);
    m.ret_i32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CCHmac", cc_hmac),
    ("_CCKeyDerivationPBKDF", key_derivation_pbkdf),
    ("_CCCryptorCreate", cryptor_create),
    ("_CCCryptorUpdate", cryptor_update),
    ("_CCCryptorFinal", cryptor_final),
    ("_CCCryptorRelease", cryptor_release),
    ("_CCCryptorGetOutputLength", cryptor_output_length),
    ("_CCHmacInit", hmac_init),
    ("_CCHmacUpdate", hmac_update),
    ("_CCHmacFinal", hmac_final),
    ("_CC_SHA224", cc_sha224),
    ("_CC_SHA384", cc_sha384),
    ("_CC_SHA512", cc_sha512),
    ("_CC_MD4", cc_md4),
    ("_CC_MD5", cc_md5),
    ("_CC_MD5_Init", md5_init),
    ("_CC_MD5_Update", md5_update),
    ("_CC_MD5_Final", md5_final),
    ("_CC_SHA1", cc_sha1),
    ("_CC_SHA1_Init", sha1_init),
    ("_CC_SHA1_Update", sha1_update),
    ("_CC_SHA1_Final", sha1_final),
    ("_CC_SHA256", cc_sha256),
    ("_CC_SHA256_Init", sha256_init),
    ("_CC_SHA512_Init", sha512_init),
    ("_CC_SHA512_Update", sha512_update),
    ("_CC_SHA512_Final", sha512_final),
    ("_CC_SHA256_Update", sha256_update),
    ("_CC_SHA256_Final", sha256_final),
    ("_CCCrypt", crypt),
];

fn rc4_state(key: &[u8]) -> Vec<u8> {
    let mut s: Vec<u8> = (0..=255).collect();
    let mut j = 0usize;
    for i in 0..256 {
        j = (j + s[i] as usize + key[i % key.len()] as usize) & 255;
        s.swap(i, j);
    }
    s
}

fn cryptor_create(m: &mut Machine) {
    let (op, alg, options, key, key_len, iv, out_ref): (u32, u32, u32, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let key_bytes = if key_len == 0 { Vec::new() } else { m.mem().bytes(key, key_len).to_vec() };
    let engine = if alg == 4 {
        if key_bytes.is_empty() {
            m.ret_i32(PARAM_ERROR);
            return;
        }
        Engine::Stream { s: rc4_state(&key_bytes), i: 0, j: 0 }
    } else {
        match block_cipher(alg, &key_bytes) {
            None if matches!(alg, 0..=2) => {
                m.ret_i32(PARAM_ERROR);
                return;
            }
            None => m.crash(&format!("CCCryptorCreate algorithm {alg} (CAST/RC2/Blowfish) is not implemented")),
            Some(cipher) => {
                let bs = if alg == 0 { 16 } else { 8 };
                let ecb = options & 2 != 0;
                let chain = if iv == 0 || ecb { vec![0u8; bs] } else { m.mem().bytes(iv, bs as u32).to_vec() };
                Engine::Block { cipher, bs, chain, pad: options & 1 != 0, ecb }
            }
        }
    };
    let h = m.heap.alloc(16);
    m.fw.crypto.cryptors.insert(h, Cryptor { encrypt: op == 0, engine, pending: Vec::new() });
    m.mem_mut().write_u32(out_ref, h);
    m.ret_i32(0);
}

fn take_ready(c: &mut Cryptor, input: &[u8], last: bool) -> Result<Vec<u8>, i32> {
    c.pending.extend_from_slice(input);
    match &mut c.engine {
        Engine::Stream { s, i, j } => {
            let mut data = std::mem::take(&mut c.pending);
            for b in data.iter_mut() {
                *i = (*i + 1) & 255;
                *j = (*j + s[*i] as usize) & 255;
                s.swap(*i, *j);
                *b ^= s[(s[*i] as usize + s[*j] as usize) & 255];
            }
            Ok(data)
        }
        Engine::Block { cipher, bs, chain, pad, ecb } => {
            let bs = *bs;
            if last && c.encrypt && *pad {
                let n = bs - c.pending.len() % bs;
                c.pending.extend(std::iter::repeat_n(n as u8, n));
            }
            if last && !c.pending.len().is_multiple_of(bs) {
                return Err(ALIGNMENT_ERROR);
            }
            let mut take = c.pending.len() / bs * bs;
            if !last && !c.encrypt && *pad && take == c.pending.len() && take > 0 {
                take -= bs;
            }
            let mut data: Vec<u8> = c.pending.drain(..take).collect();
            if data.is_empty() {
                return Ok(data);
            }
            let next_chain = if c.encrypt { None } else { Some(data[data.len() - bs..].to_vec()) };
            run_blocks(cipher, &mut data, chain, c.encrypt, *ecb);
            if !*ecb {
                *chain = next_chain.unwrap_or_else(|| data[data.len() - bs..].to_vec());
            }
            if last && !c.encrypt && *pad {
                let n = data.last().copied().unwrap_or(0) as usize;
                if n == 0 || n > bs || n > data.len() || !data[data.len() - n..].iter().all(|b| *b as usize == n) {
                    return Err(DECODE_ERROR);
                }
                data.truncate(data.len() - n);
            }
            Ok(data)
        }
    }
}

fn finish_output(m: &mut Machine, result: Result<Vec<u8>, i32>, out: GuestPtr, out_avail: u32, moved: GuestPtr) {
    match result {
        Ok(bytes) => {
            if moved != 0 {
                m.mem_mut().write_u32(moved, bytes.len() as u32);
            }
            if bytes.len() as u32 > out_avail {
                m.ret_i32(BUFFER_TOO_SMALL);
                return;
            }
            m.mem_mut().write_bytes(out, &bytes);
            m.ret_i32(0);
        }
        Err(e) => {
            if moved != 0 {
                m.mem_mut().write_u32(moved, 0);
            }
            m.ret_i32(e);
        }
    }
}

fn cryptor_update(m: &mut Machine) {
    let (h, input, in_len, out, out_avail, moved): (GuestPtr, GuestPtr, u32, GuestPtr, u32, GuestPtr) = m.args();
    let data = if in_len == 0 { Vec::new() } else { m.mem().bytes(input, in_len).to_vec() };
    let Some(mut c) = m.fw.crypto.cryptors.remove(&h) else {
        m.ret_i32(PARAM_ERROR);
        return;
    };
    let r = take_ready(&mut c, &data, false);
    m.fw.crypto.cryptors.insert(h, c);
    finish_output(m, r, out, out_avail, moved);
}

fn cryptor_final(m: &mut Machine) {
    let (h, out, out_avail, moved): (GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let Some(mut c) = m.fw.crypto.cryptors.remove(&h) else {
        m.ret_i32(PARAM_ERROR);
        return;
    };
    let r = take_ready(&mut c, &[], true);
    m.fw.crypto.cryptors.insert(h, c);
    finish_output(m, r, out, out_avail, moved);
}

fn cryptor_release(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    if m.fw.crypto.cryptors.remove(&h).is_some() {
        m.heap.free(h);
        m.ret_i32(0);
    } else {
        m.ret_i32(PARAM_ERROR);
    }
}

fn cryptor_output_length(m: &mut Machine) {
    let (h, in_len, last): (GuestPtr, u32, bool) = m.args();
    let Some(c) = m.fw.crypto.cryptors.get(&h) else {
        m.ret_u32(0);
        return;
    };
    let total = c.pending.len() as u32 + in_len;
    let r = match &c.engine {
        Engine::Stream { .. } => total,
        Engine::Block { bs, pad, .. } => {
            let bs = *bs as u32;
            if last && c.encrypt && *pad {
                (total / bs + 1) * bs
            } else {
                total / bs * bs
            }
        }
    };
    m.ret_u32(r);
}

#[cfg(test)]
mod tests {
    fn md4_hex(b: &mut crate::testbench::Bench, input: &str) -> String {
        let data = b.cstr(input);
        let out = b.alloc(16);
        let r = b.call_u32("_CC_MD4", &[data, input.len() as u32, out]);
        assert_eq!(r, out);
        b.read(out, 16).iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn pbkdf2_matches_rfc6070_vectors() {
        let mut b = crate::testbench::Bench::new();
        let pw = b.cstr("password");
        let salt = b.cstr("salt");
        let out = b.alloc(20);
        for (rounds, want) in [(1, "0c60c80f961f0e71f3a9b524af6012062fe037a6"), (4096, "4b007901b765489abead49d926f721d065a429c1")] {
            assert_eq!(b.call_u32("_CCKeyDerivationPBKDF", &[2, pw, 8, salt, 4, 1, rounds, out, 20]), 0);
            let hex: String = b.read(out, 20).iter().map(|x| format!("{x:02x}")).collect();
            assert_eq!(hex, want);
        }
    }

    #[test]
    fn cc_md4_matches_rfc1320_vectors() {
        let mut b = crate::testbench::Bench::new();
        assert_eq!(md4_hex(&mut b, ""), "31d6cfe0d16ae931b73c59d7e0c089c0");
        assert_eq!(md4_hex(&mut b, "abc"), "a448017aaf21d8525fc10ae87aa6729d");
        assert_eq!(md4_hex(&mut b, "12345678901234567890123456789012345678901234567890123456789012345678901234567890"), "e33b4ddc9c38f2199c3e7b164fcc0536");
    }
}
