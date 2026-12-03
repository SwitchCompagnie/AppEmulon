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
            return Some(r);
        }
    }
    cache.start(host);
    let watched = cache.clone();
    let name = host.to_string();
    match super::wait(m, "a host name lookup", Some(LIMIT), move |_| watched.ready(&name).is_some()) {
        Wait::Ready => cache.poll(host),
        Wait::TimedOut => Some(Err(EAI_AGAIN)),
        Wait::Blocked => None,
    }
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
