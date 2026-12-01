use super::dns::{self, EAI_NONAME};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

const AI_PASSIVE: u32 = 1;
const AI_CANONNAME: u32 = 2;
const AI_NUMERICHOST: u32 = 4;
const AI_V4MAPPED: u32 = 0x800;
const EAI_FAMILY: i32 = 5;
const EAI_SERVICE: i32 = 9;
const EAI_SOCKTYPE: i32 = 10;

fn service_port(s: &str, socktype: u32) -> Result<u16, i32> {
    if let Ok(p) = s.parse::<u16>() {
        return Ok(p);
    }
    let tcp = socktype != 2;
    let p = match s {
        "http" | "www" => 80,
        "https" => 443,
        "ftp" => 21,
        "ssh" => 22,
        "telnet" => 23,
        "smtp" => 25,
        "domain" => 53,
        "pop3" => 110,
        "imap" => 143,
        "ntp" if !tcp => 123,
        "xmpp-client" => 5222,
        _ => return Err(EAI_SERVICE),
    };
    Ok(p)
}

pub fn getaddrinfo(m: &mut Machine, node: GuestPtr, service: GuestPtr, hints: GuestPtr, res: GuestPtr) {
    let host = if node == 0 { None } else { Some(m.mem().cstr(node)) };
    let (flags, family, socktype, protocol) = if hints == 0 {
        (0, 0, 0, 0)
    } else {
        (m.mem().read_u32(hints), m.mem().read_u32(hints + 4), m.mem().read_u32(hints + 8), m.mem().read_u32(hints + 12))
    };
    if family != 0 && family != 2 && family != 30 {
        m.ret_i32(EAI_FAMILY);
        return;
    }
    if socktype != 0 && socktype != 1 && socktype != 2 {
        m.ret_i32(EAI_SOCKTYPE);
        return;
    }
    let port = if service == 0 {
        0
    } else {
        let s = m.mem().cstr(service);
        match service_port(&s, socktype) {
            Ok(p) => p,
            Err(e) => {
                m.ret_i32(e);
                return;
            }
        }
    };
    if host.is_none() && service == 0 {
        m.ret_i32(EAI_NONAME);
        return;
    }
    let ips: Vec<IpAddr> = match host.as_deref() {
        None => {
            let passive = flags & AI_PASSIVE != 0;
            let v4 = if passive { IpAddr::V4(Ipv4Addr::UNSPECIFIED) } else { IpAddr::V4(Ipv4Addr::LOCALHOST) };
            let v6 = if passive { IpAddr::V6(Ipv6Addr::UNSPECIFIED) } else { IpAddr::V6(Ipv6Addr::LOCALHOST) };
            match family {
                30 => vec![v6],
                2 => vec![v4],
                _ => vec![v4, v6],
            }
        }
        Some(h) => {
            if let Some(ip) = dns::literal(h) {
                vec![ip]
            } else if flags & AI_NUMERICHOST != 0 {
                m.ret_i32(EAI_NONAME);
                return;
            } else {
                match dns::lookup(m, h) {
                    None => return,
                    Some(Err(e)) => {
                        m.ret_i32(e);
                        return;
                    }
                    Some(Ok(list)) => list,
                }
            }
        }
    };
    let ips: Vec<IpAddr> = ips
        .into_iter()
        .filter_map(|ip| match (family, ip) {
            (0, ip) => Some(ip),
            (2, IpAddr::V4(a)) => Some(IpAddr::V4(a)),
            (30, IpAddr::V6(a)) => Some(IpAddr::V6(a)),
            (30, IpAddr::V4(a)) if flags & AI_V4MAPPED != 0 => Some(IpAddr::V6(a.to_ipv6_mapped())),
            _ => None,
        })
        .collect();
    if ips.is_empty() {
        m.ret_i32(EAI_NONAME);
        return;
    }
    let kinds: Vec<(u32, u32)> = if socktype != 0 { vec![(socktype, protocol)] } else { vec![(1, 6), (2, 17)] };
    let canon = if flags & AI_CANONNAME != 0 { host.clone() } else { None };
    let mut nodes: Vec<GuestPtr> = Vec::new();
    for ip in &ips {
        for (st, pr) in &kinds {
            let addr = crate::net::sock::encode_addr(&SocketAddr::new(*ip, port));
            let ai = m.heap.alloc(32);
            let sa = m.heap.alloc(addr.len() as u32);
            m.mem_mut().write_bytes(sa, &addr);
            let canon_ptr = match (&canon, nodes.is_empty()) {
                (Some(c), true) => {
                    let p = m.heap.alloc(c.len() as u32 + 1);
                    m.mem_mut().write_cstr(p, c.as_bytes());
                    p
                }
                _ => 0,
            };
            let fam = if ip.is_ipv4() { 2 } else { 30 };
            let proto = if *pr != 0 { *pr } else if *st == 2 { 17 } else { 6 };
            let words = [flags, fam, *st, proto, addr.len() as u32, canon_ptr, sa, 0];
            for (i, w) in words.iter().enumerate() {
                m.mem_mut().write_u32(ai + i as u32 * 4, *w);
            }
            if let Some(prev) = nodes.last() {
                m.mem_mut().write_u32(prev + 28, ai);
            }
            nodes.push(ai);
        }
    }
    let head = nodes[0];
    m.fw.libc.extra2.addrinfos.insert(head, nodes);
    m.mem_mut().write_u32(res, head);
    m.ret_i32(0);
}
