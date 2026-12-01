use super::{Class, Sel};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const ENTRIES: u32 = 1 << 15;
const ENTRY_SIZE: u32 = 16;

const MSG_SEND: [u32; 24] = [
    0xE3500000, 0x03A01000, 0x012FFF1E, 0xE3500A01, 0x359FF044, 0xE3500101, 0x259FF03C, 0xE92D0030, 0xE5904000, 0xE59F502C, 0xE024C001, 0xE1A0C78C,
    0xE1A0C8AC, 0xE085C20C, 0xE59C5000, 0xE1550004, 0x059C5004, 0x01550001, 0x059CC008, 0xE8BD0030, 0x012FFF1C, 0xE59FF000, 0, 0,
];

const MSG_SEND_STRET: [u32; 23] = [
    0xE3510000, 0x012FFF1E, 0xE3510A01, 0x359FF044, 0xE3510101, 0x259FF03C, 0xE92D0030, 0xE5914000, 0xE59F502C, 0xE024C002, 0xE1A0C78C, 0xE1A0C8AC,
    0xE085C20C, 0xE59C5000, 0xE1550004, 0x059C5004, 0x01550002, 0x059CC008, 0xE8BD0030, 0x012FFF1C, 0xE59FF000, 0, 0,
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    table: GuestPtr,
    used: Vec<u32>,
}

fn table(m: &mut Machine) -> GuestPtr {
    if m.objc.guest_cache.table == 0 {
        let size = ENTRIES * ENTRY_SIZE;
        let p = m.heap.alloc(size);
        m.mem_mut().fill(p, 0, size);
        m.objc.guest_cache.table = p;
    }
    m.objc.guest_cache.table
}

pub fn install(m: &mut Machine, name: &str, host: HostFn) -> Option<GuestPtr> {
    let code: &[u32] = match name {
        "_objc_msgSend" => &MSG_SEND,
        "_objc_msgSend_stret" => &MSG_SEND_STRET,
        _ => return None,
    };
    let t = table(m);
    let fallback = crate::dyld::host_fn_trampoline(m, name, host);
    let p = m.alloc_static(code.len() as u32 * 4);
    for (i, w) in code.iter().enumerate() {
        m.mem_mut().write_u32(p + i as u32 * 4, *w);
    }
    let n = code.len() as u32;
    m.mem_mut().write_u32(p + (n - 2) * 4, t);
    m.mem_mut().write_u32(p + (n - 1) * 4, fallback);
    Some(p)
}

fn index(cls: Class, sel: Sel) -> u32 {
    ((cls ^ sel) >> 2) & (ENTRIES - 1)
}

pub fn remember(m: &mut Machine, cls: Class, sel: Sel, imp: GuestPtr) {
    let t = m.objc.guest_cache.table;
    if t == 0 {
        return;
    }
    let i = index(cls, sel);
    let e = t + i * ENTRY_SIZE;
    let mem = m.mem_mut();
    mem.write_u32(e, cls);
    mem.write_u32(e + 4, sel);
    mem.write_u32(e + 8, imp);
    if m.objc.guest_cache.used.len() < ENTRIES as usize {
        m.objc.guest_cache.used.push(i);
    }
}

pub fn forget_all(m: &mut Machine) {
    let t = m.objc.guest_cache.table;
    if t == 0 {
        return;
    }
    let used = std::mem::take(&mut m.objc.guest_cache.used);
    if used.len() >= ENTRIES as usize {
        m.mem_mut().fill(t, 0, ENTRIES * ENTRY_SIZE);
    } else {
        for i in used {
            m.mem_mut().fill(t + i * ENTRY_SIZE, 0, ENTRY_SIZE);
        }
    }
}
