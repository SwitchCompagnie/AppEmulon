use crate::objc::{self, alloc_object, Id};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const REACHABLE: u32 = 1 << 1;
const IS_LOCAL_ADDRESS: u32 = 1 << 16;
const IS_DIRECT: u32 = 1 << 17;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Reach {
    flags: u32,
    callback: GuestPtr,
    info: GuestPtr,
    release: GuestPtr,
    scheduled: bool,
    announced: bool,
}

fn new_target(m: &mut Machine, flags: u32) -> Id {
    let cls = objc::class_named(m, "__SCNetworkReachability");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, Reach { flags, callback: 0, info: 0, release: 0, scheduled: false, announced: false });
    o
}

fn flags_for_address(m: &Machine, addr: GuestPtr) -> u32 {
    if addr == 0 {
        return REACHABLE;
    }
    let len = m.mem().read_u8(addr).max(16) as u32;
    let bytes = m.mem().bytes(addr, len.min(28)).to_vec();
    match super::sock::decode_addr(&bytes) {
        Some(a) if a.ip().is_loopback() => REACHABLE | IS_LOCAL_ADDRESS | IS_DIRECT,
        Some(std::net::SocketAddr::V4(v)) if v.ip().is_link_local() => REACHABLE | IS_DIRECT,
        _ => REACHABLE,
    }
}

pub fn create_with_address(m: &mut Machine, addr: GuestPtr) -> Id {
    let flags = flags_for_address(m, addr);
    super::trace(m, || format!("reachability for address -> flags {flags:#x}"));
    new_target(m, flags)
}

pub fn create_with_name(m: &mut Machine, name: &str) -> Id {
    let lower = name.to_ascii_lowercase();
    let flags = if lower == "localhost" || super::dns::literal(&lower).is_some_and(|ip| ip.is_loopback()) { REACHABLE | IS_LOCAL_ADDRESS | IS_DIRECT } else { REACHABLE };
    if super::dns::literal(&lower).is_none() && lower != "localhost" {
        m.fw.net.dns.begin(&lower);
    }
    super::trace(m, || format!("reachability for {name} -> flags {flags:#x}"));
    new_target(m, flags)
}

pub fn flags(m: &Machine, r: Id) -> u32 {
    m.objc.host::<Reach>(r).map(|d| d.flags).unwrap_or(REACHABLE)
}

pub fn set_callback(m: &mut Machine, r: Id, cb: GuestPtr, ctx: GuestPtr) -> bool {
    if m.objc.host::<Reach>(r).is_none() {
        return false;
    }
    let (mut info, retain, release) = if ctx != 0 && cb != 0 { (m.mem().read_u32(ctx + 4), m.mem().read_u32(ctx + 8), m.mem().read_u32(ctx + 12)) } else { (0, 0, 0) };
    if retain != 0 && info != 0 {
        info = m.call_guest(retain, &[info]).0;
    }
    let old = m.objc.host_mut::<Reach>(r).map(|d| {
        let old = (d.info, d.release);
        d.callback = cb;
        d.info = info;
        d.release = release;
        old
    });
    if let Some((oi, orel)) = old {
        if orel != 0 && oi != 0 {
            m.call_guest(orel, &[oi]);
        }
    }
    true
}

pub fn schedule(m: &mut Machine, r: Id, on: bool) -> bool {
    let Some(d) = m.objc.host_mut::<Reach>(r) else { return false };
    d.scheduled = on;
    if on {
        d.announced = false;
        if !m.fw.net.reachability_notified.contains(&r) {
            objc::retain(m, r);
            m.fw.net.reachability_notified.push(r);
        }
    } else if let Some(i) = m.fw.net.reachability_notified.iter().position(|x| *x == r) {
        m.fw.net.reachability_notified.remove(i);
        objc::release(m, r);
    }
    true
}

pub fn pump(m: &mut Machine) {
    let list = m.fw.net.reachability_notified.clone();
    for r in list {
        let Some((cb, info, flags)) = m.objc.host_mut::<Reach>(r).and_then(|d| {
            if d.scheduled && !d.announced && d.callback != 0 {
                d.announced = true;
                Some((d.callback, d.info, d.flags))
            } else {
                None
            }
        }) else {
            continue;
        };
        m.call_guest(cb, &[r, flags, info]);
    }
}

pub fn dealloc(m: &mut Machine, r: Id) {
    if let Some((info, release)) = m.objc.host::<Reach>(r).map(|d| (d.info, d.release)) {
        if release != 0 && info != 0 {
            m.call_guest(release, &[info]);
        }
    }
}
