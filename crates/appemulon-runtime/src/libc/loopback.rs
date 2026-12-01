use super::posix::{Fd, SocketState};
use crate::Machine;
use appemulon_cpu::GuestPtr;

pub const EADDRINUSE: i32 = 48;
pub const ENETUNREACH: i32 = 51;
const AF_INET: i32 = 2;
const SOCK_DGRAM: i32 = 2;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Datagram {
    pub data: Vec<u8>,
    pub from_port: u16,
}

pub fn is_udp4(s: &SocketState) -> bool {
    s.domain == AF_INET && s.kind == SOCK_DGRAM
}

fn udp4(m: &Machine, fd: i32) -> Option<&SocketState> {
    match m.fw.libc.fds.get(&fd) {
        Some(Fd::Socket(s)) if is_udp4(s) => Some(s),
        _ => None,
    }
}

fn udp4_mut(m: &mut Machine, fd: i32) -> Option<&mut SocketState> {
    match m.fw.libc.fds.get_mut(&fd) {
        Some(Fd::Socket(s)) if is_udp4(s) => Some(s),
        _ => None,
    }
}

pub fn is_udp4_fd(m: &Machine, fd: i32) -> bool {
    udp4(m, fd).is_some()
}

pub fn readable(m: &Machine, fd: i32) -> bool {
    udp4(m, fd).is_some_and(|s| !s.queue.is_empty())
}

pub fn queued_bytes(m: &Machine, fd: i32) -> u32 {
    udp4(m, fd).map(|s| s.queue.iter().map(|d| d.data.len() as u32).sum()).unwrap_or(0)
}

fn port_owner(m: &Machine, port: u16) -> Option<i32> {
    m.fw.libc.fds.iter().find_map(|(fd, f)| match f {
        Fd::Socket(s) if is_udp4(s) && s.port == port => Some(*fd),
        _ => None,
    })
}

fn ephemeral_port(m: &Machine) -> u16 {
    (49152..=65535).find(|p| port_owner(m, *p).is_none()).unwrap_or(0)
}

fn ensure_bound(m: &mut Machine, fd: i32) -> u16 {
    let current = udp4(m, fd).map(|s| s.port).unwrap_or(0);
    if current != 0 {
        return current;
    }
    let port = ephemeral_port(m);
    if let Some(s) = udp4_mut(m, fd) {
        s.port = port;
        let mut addr = vec![0u8; 16];
        addr[0] = 16;
        addr[1] = AF_INET as u8;
        addr[2..4].copy_from_slice(&port.to_be_bytes());
        s.options.push((-1, -1, addr));
    }
    port
}

pub fn bind(m: &mut Machine, fd: i32, mut addr: Vec<u8>) -> Result<(), i32> {
    if addr.len() < 8 {
        return Err(22);
    }
    let requested = u16::from_be_bytes([addr[2], addr[3]]);
    let port = if requested == 0 { ephemeral_port(m) } else { requested };
    if port_owner(m, port).is_some_and(|o| o != fd) {
        return Err(EADDRINUSE);
    }
    addr[2..4].copy_from_slice(&port.to_be_bytes());
    if let Some(s) = udp4_mut(m, fd) {
        s.port = port;
        s.options.push((-1, -1, addr));
    }
    Ok(())
}

fn is_loopback(ip: [u8; 4]) -> bool {
    ip[0] == 127 || ip == [0, 0, 0, 0]
}

pub fn sendto(m: &mut Machine, fd: i32, data: Vec<u8>, to: GuestPtr, tolen: u32) -> Result<u32, i32> {
    if to == 0 || tolen < 8 {
        return Err(57);
    }
    let port = u16::from_be_bytes([m.mem().read_u8(to + 2), m.mem().read_u8(to + 3)]);
    let ip = [m.mem().read_u8(to + 4), m.mem().read_u8(to + 5), m.mem().read_u8(to + 6), m.mem().read_u8(to + 7)];
    if !is_loopback(ip) {
        return Err(ENETUNREACH);
    }
    let from_port = ensure_bound(m, fd);
    let len = data.len() as u32;
    if let Some(target) = port_owner(m, port) {
        if let Some(s) = udp4_mut(m, target) {
            s.queue.push_back(Datagram { data, from_port });
        }
    }
    Ok(len)
}

pub fn take(m: &mut Machine, fd: i32, peek: bool) -> Option<Datagram> {
    let s = udp4_mut(m, fd)?;
    if peek {
        s.queue.front().map(|d| Datagram { data: d.data.clone(), from_port: d.from_port })
    } else {
        s.queue.pop_front()
    }
}

pub fn write_from(m: &mut Machine, from: GuestPtr, fromlen: GuestPtr, port: u16) {
    if from == 0 || fromlen == 0 {
        return;
    }
    let mut addr = [0u8; 16];
    addr[0] = 16;
    addr[1] = AF_INET as u8;
    addr[2..4].copy_from_slice(&port.to_be_bytes());
    addr[4..8].copy_from_slice(&[127, 0, 0, 1]);
    let cap = m.mem().read_u32(fromlen) as usize;
    let n = cap.min(16);
    m.mem_mut().write_bytes(from, &addr[..n]);
    m.mem_mut().write_u32(fromlen, 16);
}
