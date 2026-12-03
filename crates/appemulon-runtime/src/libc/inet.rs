use super::set_errno;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::frameworks::DataFn;

fn parse_ipv4(s: &str) -> Option<u32> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut nums = Vec::new();
    for p in &parts {
        let v = if let Some(h) = p.strip_prefix("0x").or_else(|| p.strip_prefix("0X")) {
            u32::from_str_radix(h, 16).ok()?
        } else if p.len() > 1 && p.starts_with('0') {
            u32::from_str_radix(&p[1..], 8).ok()?
        } else {
            p.parse::<u32>().ok()?
        };
        nums.push(v);
    }
    let r = match nums.len() {
        1 => nums[0],
        2 if nums[0] < 256 && nums[1] < (1 << 24) => (nums[0] << 24) | nums[1],
        3 if nums[0] < 256 && nums[1] < 256 && nums[2] < (1 << 16) => (nums[0] << 24) | (nums[1] << 16) | nums[2],
        4 if nums.iter().all(|v| *v < 256) => (nums[0] << 24) | (nums[1] << 16) | (nums[2] << 8) | nums[3],
        _ => return None,
    };
    Some(r)
}

fn inet_addr(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let t = m.mem().cstr(s);
    let r = parse_ipv4(t.trim()).map(|v| v.to_be()).unwrap_or(u32::MAX);
    m.ret_u32(r);
}

fn inet_aton(m: &mut Machine) {
    let (s, out): (GuestPtr, GuestPtr) = m.args();
    let t = m.mem().cstr(s);
    match parse_ipv4(t.trim()) {
        Some(v) => {
            if out != 0 {
                m.mem_mut().write_u32(out, v.to_be());
            }
            m.ret_i32(1);
        }
        None => m.ret_i32(0),
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_inet_addr", inet_addr),
    ("_inet_aton", inet_aton),
    ("_inet_ntoa", inet_ntoa),
    ("_inet_ntop", inet_ntop),
    ("_inet_pton", inet_pton),
];

fn inet_ntop(m: &mut Machine) {
    let (af, src, dst, size): (i32, GuestPtr, GuestPtr, u32) = m.args();
    let text = match af {
        2 => {
            let b = m.mem().bytes(src, 4).to_vec();
            format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
        }
        30 => {
            let mut b = [0u8; 16];
            b.copy_from_slice(m.mem().bytes(src, 16));
            std::net::Ipv6Addr::from(b).to_string()
        }
        _ => {
            set_errno(m, 47);
            m.ret_u32(0);
            return;
        }
    };
    if text.len() as u32 + 1 > size {
        set_errno(m, 28);
        m.ret_u32(0);
        return;
    }
    m.mem_mut().write_bytes(dst, text.as_bytes());
    m.mem_mut().write_u8(dst + text.len() as u32, 0);
    m.ret_u32(dst);
}

fn in6addr_any(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(16);
    m.mem_mut().fill(p, 0, 16);
    p
}

fn in6addr_loopback(m: &mut Machine) -> GuestPtr {
    let p = in6addr_any(m);
    m.mem_mut().write_u8(p + 15, 1);
    p
}

fn inet_ntoa(m: &mut Machine) {
    let (a,): (u32,) = m.args();
    if m.fw.libc.extra3.inet_buf == 0 {
        m.fw.libc.extra3.inet_buf = m.alloc_static(16);
    }
    let b = a.to_le_bytes();
    let s = format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]);
    let p = m.fw.libc.extra3.inet_buf;
    m.mem_mut().write_bytes(p, s.as_bytes());
    m.mem_mut().write_u8(p + s.len() as u32, 0);
    m.ret_u32(p);
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_in6addr_any", in6addr_any),
    ("_in6addr_loopback", in6addr_loopback)
];

const EAFNOSUPPORT: i32 = 47;

fn inet_pton(m: &mut Machine) {
    let (af, src, dst): (i32, GuestPtr, GuestPtr) = m.args();
    let text = m.mem().cstr(src);
    match af {
        2 => match text.parse::<std::net::Ipv4Addr>() {
            Ok(a) => {
                m.mem_mut().write_bytes(dst, &a.octets());
                m.ret_i32(1);
            }
            Err(_) => m.ret_i32(0),
        },
        30 => match text.parse::<std::net::Ipv6Addr>() {
            Ok(a) => {
                m.mem_mut().write_bytes(dst, &a.octets());
                m.ret_i32(1);
            }
            Err(_) => m.ret_i32(0),
        },
        _ => {
            set_errno(m, EAFNOSUPPORT);
            m.ret_i32(-1);
        }
    }
}
