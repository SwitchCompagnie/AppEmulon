use super::Wait;
use crate::Machine;
use std::collections::HashMap;
use std::net::{IpAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const EAI_AGAIN: i32 = 2;
pub const EAI_FAIL: i32 = 4;
pub const EAI_NONAME: i32 = 8;

const KEEP: Duration = Duration::from_secs(60);
const KEEP_FAILURE: Duration = Duration::from_secs(5);
const LIMIT: Duration = Duration::from_secs(30);

#[derive(serde::Serialize, serde::Deserialize)]
enum Entry {
    Pending,
    Done(#[serde(with = "crate::savestate::moment")] Instant, Result<Vec<IpAddr>, i32>),
}

#[derive(Default, Clone)]
pub struct Cache {
    map: Arc<Mutex<HashMap<String, Entry>>>,
}

impl serde::Serialize for Cache {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let done: Vec<(&String, &Entry)> = map.iter().filter(|(_, e)| matches!(e, Entry::Done(..))).collect();
        done.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Cache {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let done: Vec<(String, Entry)> = serde::Deserialize::deserialize(d)?;
        Ok(Cache { map: Arc::new(Mutex::new(done.into_iter().collect())) })
    }
}

fn resolve(host: &str) -> Result<Vec<IpAddr>, i32> {
    match (host, 0u16).to_socket_addrs() {
        Ok(list) => {
            let mut v4: Vec<IpAddr> = Vec::new();
            let mut v6: Vec<IpAddr> = Vec::new();
            for a in list {
                let ip = a.ip();
                let bucket = if ip.is_ipv4() { &mut v4 } else { &mut v6 };
                if !bucket.contains(&ip) {
                    bucket.push(ip);
                }
            }
            v4.extend(v6);
            if v4.is_empty() {
                Err(EAI_NONAME)
            } else {
                Ok(v4)
            }
        }
        Err(e) => Err(match e.raw_os_error() {
            Some(11002) | Some(-3) => EAI_AGAIN,
            Some(11003) => EAI_FAIL,
            _ => EAI_NONAME,
        }),
    }
}

pub fn literal(host: &str) -> Option<IpAddr> {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    h.parse::<IpAddr>().ok()
}

impl Cache {
    fn ready(&self, host: &str) -> Option<Result<Vec<IpAddr>, i32>> {
        let map = self.map.lock().ok()?;
        match map.get(host) {
            Some(Entry::Done(_, r)) => Some(r.clone()),
            _ => None,
        }
    }

    fn start(&self, host: &str) {
        let Ok(mut map) = self.map.lock() else { return };
        let fresh = match map.get(host) {
            Some(Entry::Pending) => true,
            Some(Entry::Done(at, r)) => at.elapsed() < if r.is_ok() { KEEP } else { KEEP_FAILURE },
            None => false,
        };
        if fresh {
            return;
        }
        map.insert(host.to_string(), Entry::Pending);
        drop(map);
        let map = self.map.clone();
        let name = host.to_string();
        let spawned = std::thread::Builder::new().name("appemulon-dns".into()).spawn(move || {
            let r = resolve(&name);
            if let Ok(mut m) = map.lock() {
                m.insert(name, Entry::Done(Instant::now(), r));
            }
        });
        if spawned.is_err() {
            if let Ok(mut m) = self.map.lock() {
                m.insert(host.to_string(), Entry::Done(Instant::now(), Err(EAI_AGAIN)));
            }
        }
    }

    pub fn begin(&self, host: &str) {
        if literal(host).is_none() && !host.eq_ignore_ascii_case("localhost") {
            self.start(host);
        }
    }

    pub fn poll(&self, host: &str) -> Option<Result<Vec<IpAddr>, i32>> {
        if let Some(ip) = literal(host) {
            return Some(Ok(vec![ip]));
        }
        if host.eq_ignore_ascii_case("localhost") {
            return Some(Ok(vec![IpAddr::from([127, 0, 0, 1])]));
        }
        self.ready(host)
    }
}

pub fn lookup(m: &mut Machine, host: &str) -> Option<Result<Vec<IpAddr>, i32>> {
    let cache = m.fw.net.dns.clone();
    if let Some(r) = cache.poll(host) {
        if let Some(ip) = literal(host) {
            return Some(Ok(vec![ip]));
        }
        let fresh = cache.map.lock().ok().and_then(|map| match map.get(host) {
            Some(Entry::Done(at, r)) => Some(at.elapsed() < if r.is_ok() { KEEP } else { KEEP_FAILURE }),
            _ => None,
        });
        if fresh != Some(false) {
            super::trace(m, || format!("resolve {host} -> {r:?}"));
            return Some(r);
        }
    }
    cache.start(host);
    let watched = cache.clone();
    let name = host.to_string();
    let r = match super::wait(m, "a host name lookup", Some(LIMIT), move |_| watched.ready(&name).is_some()) {
        Wait::Ready => cache.poll(host),
        Wait::TimedOut => Some(Err(EAI_AGAIN)),
        Wait::Blocked => None,
    };
    if let Some(r) = &r {
        super::trace(m, || format!("resolve {host} -> {r:?}"));
    }
    r
}

pub fn gethostbyname(m: &mut Machine, name: &str, af: i32) {
    let local = name.eq_ignore_ascii_case(crate::uikit::device_model());
    let found = if local {
        Ok(vec![IpAddr::from([127, 0, 0, 1])])
    } else {
        match lookup(m, name) {
            Some(r) => r,
            None => return,
        }
    };
    let want_v6 = af == 30;
    let addrs: Vec<Vec<u8>> = match &found {
        Ok(list) => list
            .iter()
            .filter_map(|ip| match (ip, want_v6) {
                (IpAddr::V4(a), false) => Some(a.octets().to_vec()),
                (IpAddr::V6(a), true) => Some(a.octets().to_vec()),
                (IpAddr::V4(a), true) => Some(a.to_ipv6_mapped().octets().to_vec()),
                _ => None,
            })
            .take(8)
            .collect(),
        Err(_) => Vec::new(),
    };
    if addrs.is_empty() {
        let code = match found {
            Err(EAI_AGAIN) => 2,
            Ok(_) => 4,
            Err(_) => 1,
        };
        crate::libc::posix::set_h_errno(m, code);
        m.ret_u32(0);
        return;
    }
    if m.fw.net.hostent == 0 {
        m.fw.net.hostent = m.alloc_static(20 + 4 + 9 * 4 + 8 * 16 + 256);
    }
    let h = m.fw.net.hostent;
    let aliases = h + 20;
    let list = aliases + 4;
    let bytes = list + 9 * 4;
    let name_buf = bytes + 8 * 16;
    let mut name_bytes = name.as_bytes().to_vec();
    name_bytes.truncate(255);
    let len = if want_v6 { 16 } else { 4 };
    let mem = m.mem_mut();
    mem.write_cstr(name_buf, &name_bytes);
    mem.write_u32(aliases, 0);
    for (i, a) in addrs.iter().enumerate() {
        let p = bytes + i as u32 * 16;
        mem.write_bytes(p, a);
        mem.write_u32(list + i as u32 * 4, p);
    }
    mem.write_u32(list + addrs.len() as u32 * 4, 0);
    mem.write_u32(h, name_buf);
    mem.write_u32(h + 4, aliases);
    mem.write_u32(h + 8, if want_v6 { 30 } else { 2 });
    mem.write_u32(h + 12, len);
    mem.write_u32(h + 16, list);
    m.ret_u32(h);
}

#[derive(Debug, Clone, PartialEq)]
pub enum RData {
    Address([u8; 4]),
    Address6([u8; 16]),
    Names(Vec<String>),
    Soa(String, String, [u32; 5]),
    Strings(Vec<String>),
    Pref(u16, String),
    Afsdb(u32, String),
    Srv(u16, u16, u16, String),
    Loc([u8; 4], [u32; 3]),
    Wks([u8; 4], u8, Vec<u8>),
    Isdn(String, Option<String>),
    Raw(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub name: String,
    pub rtype: u16,
    pub class: u16,
    pub ttl: u32,
    pub data: RData,
}

fn wire_name(buf: &[u8], pos: &mut usize) -> Option<String> {
    let mut labels: Vec<String> = Vec::new();
    let mut at = *pos;
    let mut jumped = false;
    let mut hops = 0;
    loop {
        let len = *buf.get(at)? as usize;
        if len & 0xc0 == 0xc0 {
            let target = ((len & 0x3f) << 8) | *buf.get(at + 1)? as usize;
            if !jumped {
                *pos = at + 2;
            }
            jumped = true;
            hops += 1;
            if hops > 64 {
                return None;
            }
            at = target;
            continue;
        }
        if len == 0 {
            if !jumped {
                *pos = at + 1;
            }
            return Some(labels.join("."));
        }
        let label = buf.get(at + 1..at + 1 + len)?;
        labels.push(String::from_utf8_lossy(label).into_owned());
        at += 1 + len;
    }
}

fn wire_string(buf: &[u8], pos: &mut usize, end: usize) -> Option<String> {
    let len = *buf.get(*pos)? as usize;
    if *pos + 1 + len > end {
        return None;
    }
    let s = String::from_utf8_lossy(&buf[*pos + 1..*pos + 1 + len]).into_owned();
    *pos += 1 + len;
    Some(s)
}

fn be16(buf: &[u8], pos: &mut usize) -> Option<u16> {
    let v = u16::from_be_bytes(buf.get(*pos..*pos + 2)?.try_into().ok()?);
    *pos += 2;
    Some(v)
}

fn be32(buf: &[u8], pos: &mut usize) -> Option<u32> {
    let v = u32::from_be_bytes(buf.get(*pos..*pos + 4)?.try_into().ok()?);
    *pos += 4;
    Some(v)
}

pub fn parse_record(buf: &[u8]) -> Option<Record> {
    let mut pos = 0;
    let name = wire_name(buf, &mut pos)?;
    let rtype = be16(buf, &mut pos)?;
    let class = be16(buf, &mut pos)?;
    let ttl = be32(buf, &mut pos)?;
    let rdlen = be16(buf, &mut pos)? as usize;
    let end = pos + rdlen;
    if end > buf.len() {
        return None;
    }
    let body = &buf[..end];
    let p = &mut pos;
    let data = match rtype {
        1 => RData::Address(body.get(*p..*p + 4)?.try_into().ok()?),
        28 => RData::Address6(body.get(*p..*p + 16)?.try_into().ok()?),
        2..=5 | 7..=9 | 12 => RData::Names(vec![wire_name(body, p)?]),
        14 | 17 => {
            let a = wire_name(body, p)?;
            RData::Names(vec![a, wire_name(body, p)?])
        }
        6 => {
            let a = wire_name(body, p)?;
            let b = wire_name(body, p)?;
            let mut v = [0u32; 5];
            for x in v.iter_mut() {
                *x = be32(body, p)?;
            }
            RData::Soa(a, b, v)
        }
        13 => {
            let a = wire_string(body, p, end)?;
            RData::Strings(vec![a, wire_string(body, p, end)?])
        }
        16 => {
            let mut v = Vec::new();
            while *p < end {
                v.push(wire_string(body, p, end)?);
            }
            RData::Strings(v)
        }
        19 => RData::Strings(vec![wire_string(body, p, end)?]),
        20 => {
            let a = wire_string(body, p, end)?;
            let b = if *p < end { Some(wire_string(body, p, end)?) } else { None };
            RData::Isdn(a, b)
        }
        15 | 21 => {
            let pref = be16(body, p)?;
            RData::Pref(pref, wire_name(body, p)?)
        }
        18 => {
            let sub = be16(body, p)? as u32;
            RData::Afsdb(sub, wire_name(body, p)?)
        }
        33 => {
            let (prio, weight, port) = (be16(body, p)?, be16(body, p)?, be16(body, p)?);
            RData::Srv(prio, weight, port, wire_name(body, p)?)
        }
        29 => {
            let head: [u8; 4] = body.get(*p..*p + 4)?.try_into().ok()?;
            *p += 4;
            let v = [be32(body, p)?, be32(body, p)?, be32(body, p)?];
            RData::Loc(head, v)
        }
        11 => {
            let addr: [u8; 4] = body.get(*p..*p + 4)?.try_into().ok()?;
            let proto = *body.get(*p + 4)?;
            RData::Wks(addr, proto, body.get(*p + 5..end)?.to_vec())
        }
        _ => RData::Raw(body[*p..end].to_vec()),
    };
    Some(Record { name, rtype, class, ttl, data })
}

fn guest_str(m: &mut Machine, s: &str) -> u32 {
    let p = m.heap.alloc(s.len() as u32 + 1);
    m.mem_mut().write_bytes(p, s.as_bytes());
    m.mem_mut().write_u8(p + s.len() as u32, 0);
    p
}

fn guest_block(m: &mut Machine, bytes: &[u8]) -> u32 {
    let p = m.heap.alloc(bytes.len().max(1) as u32);
    m.mem_mut().write_bytes(p, bytes);
    p
}

fn dns_parse_resource_record(m: &mut Machine) {
    let (buf, len): (u32, u32) = m.args();
    if buf == 0 {
        m.ret_u32(0);
        return;
    }
    let bytes = m.mem().bytes(buf, len).to_vec();
    let Some(r) = parse_record(&bytes) else {
        m.ret_u32(0);
        return;
    };
    let name = guest_str(m, &r.name);
    let data = match &r.data {
        RData::Address(a) => guest_block(m, a),
        RData::Address6(a) => guest_block(m, a),
        RData::Names(names) => {
            let ptrs: Vec<u32> = names.iter().map(|n| guest_str(m, n)).collect();
            let b: Vec<u8> = ptrs.iter().flat_map(|p| p.to_le_bytes()).collect();
            guest_block(m, &b)
        }
        RData::Soa(a, b, v) => {
            let (pa, pb) = (guest_str(m, a), guest_str(m, b));
            let words: Vec<u8> = [pa, pb].iter().chain(v.iter()).flat_map(|w| w.to_le_bytes()).collect();
            guest_block(m, &words)
        }
        RData::Strings(list) if r.rtype == 16 => {
            let ptrs: Vec<u32> = list.iter().map(|s| guest_str(m, s)).collect();
            let arr: Vec<u8> = ptrs.iter().flat_map(|p| p.to_le_bytes()).collect();
            let arr = if ptrs.is_empty() { 0 } else { guest_block(m, &arr) };
            let b: Vec<u8> = [list.len() as u32, arr].iter().flat_map(|w| w.to_le_bytes()).collect();
            guest_block(m, &b)
        }
        RData::Strings(list) => {
            let ptrs: Vec<u32> = list.iter().map(|s| guest_str(m, s)).collect();
            let b: Vec<u8> = ptrs.iter().flat_map(|p| p.to_le_bytes()).collect();
            guest_block(m, &b)
        }
        RData::Isdn(a, b) => {
            let pa = guest_str(m, a);
            let pb = b.as_deref().map(|s| guest_str(m, s)).unwrap_or(0);
            let w: Vec<u8> = [pa, pb].iter().flat_map(|p| p.to_le_bytes()).collect();
            guest_block(m, &w)
        }
        RData::Pref(pref, n) => {
            let pn = guest_str(m, n);
            let w: Vec<u8> = [*pref as u32, pn].iter().flat_map(|p| p.to_le_bytes()).collect();
            guest_block(m, &w)
        }
        RData::Afsdb(sub, n) => {
            let pn = guest_str(m, n);
            let w: Vec<u8> = [*sub, pn].iter().flat_map(|p| p.to_le_bytes()).collect();
            guest_block(m, &w)
        }
        RData::Srv(prio, weight, port, target) => {
            let pt = guest_str(m, target);
            let mut w = Vec::new();
            for v in [*prio, *weight, *port, 0] {
                w.extend_from_slice(&v.to_le_bytes());
            }
            w.extend_from_slice(&pt.to_le_bytes());
            guest_block(m, &w)
        }
        RData::Loc(head, v) => {
            let mut w = head.to_vec();
            for x in v {
                w.extend_from_slice(&x.to_le_bytes());
            }
            guest_block(m, &w)
        }
        RData::Wks(addr, proto, map) => {
            let pm = guest_block(m, map);
            let mut w = addr.to_vec();
            w.extend_from_slice(&[*proto, 0, 0, 0]);
            w.extend_from_slice(&(map.len() as u32).to_le_bytes());
            w.extend_from_slice(&pm.to_le_bytes());
            guest_block(m, &w)
        }
        RData::Raw(b) => {
            let pd = guest_block(m, b);
            let w: Vec<u8> = [b.len() as u32, pd].iter().flat_map(|p| p.to_le_bytes()).collect();
            guest_block(m, &w)
        }
    };
    let rec = m.heap.alloc(16);
    m.mem_mut().write_u32(rec, name);
    m.mem_mut().write_u16(rec + 4, r.rtype);
    m.mem_mut().write_u16(rec + 6, r.class);
    m.mem_mut().write_u32(rec + 8, r.ttl);
    m.mem_mut().write_u32(rec + 12, data);
    m.ret_u32(rec);
}

fn dns_free_resource_record(m: &mut Machine) {
    let (rec,): (u32,) = m.args();
    if rec == 0 {
        return;
    }
    let rd = |m: &Machine, p: u32| m.mem().read_u32(p);
    let free = |m: &mut Machine, p: u32| {
        if p != 0 {
            m.heap.free(p);
        }
    };
    let name = rd(m, rec);
    free(m, name);
    let rtype = m.mem().read_u16(rec + 4);
    let data = rd(m, rec + 12);
    if data != 0 {
        let inner: Vec<u32> = match rtype {
            1 | 28 | 29 => Vec::new(),
            2..=5 | 7..=9 | 12 | 19 => vec![rd(m, data)],
            6 | 13 | 14 | 17 | 20 => vec![rd(m, data), rd(m, data + 4)],
            15 | 18 | 21 | 33 => vec![rd(m, data + if rtype == 33 { 8 } else { 4 })],
            16 => {
                let (n, arr) = (rd(m, data), rd(m, data + 4));
                let mut v: Vec<u32> = (0..n).map(|i| rd(m, arr + i * 4)).collect();
                v.push(arr);
                v
            }
            11 => vec![rd(m, data + 12)],
            _ => vec![rd(m, data + 4)],
        };
        for p in inner {
            free(m, p);
        }
        free(m, data);
    }
    free(m, rec);
}

pub const FUNCTIONS: &[(&str, crate::HostFn)] = &[
    ("_dns_parse_resource_record", dns_parse_resource_record),
    ("_dns_free_resource_record", dns_free_resource_record),
];

#[cfg(test)]
mod record_tests {
    use super::{parse_record, RData};

    #[test]
    fn parses_srv_txt_and_compressed_names() {
        let mut srv = vec![4, b'_', b's', b'i', b'p', 3, b'c', b'o', b'm', 0, 0, 33, 0, 1, 0, 0, 0, 60];
        let rdata = [0u8, 10, 0, 5, 0x13, 0xc4, 4, b'h', b'o', b's', b't', 0xc0, 5];
        srv.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        srv.extend_from_slice(&rdata);
        let r = parse_record(&srv).expect("srv");
        assert_eq!(r.name, "_sip.com");
        assert_eq!(r.ttl, 60);
        assert_eq!(r.data, RData::Srv(10, 5, 5060, "host.com".into()));
        let txt = [0u8, 0, 16, 0, 1, 0, 0, 0, 1, 0, 8, 3, b'a', b'=', b'1', 3, b'b', b'=', b'2'];
        assert_eq!(parse_record(&txt).expect("txt").data, RData::Strings(vec!["a=1".into(), "b=2".into()]));
        assert!(parse_record(&txt[..txt.len() - 1]).is_none());
    }
}
