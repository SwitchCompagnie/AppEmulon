use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use crate::frameworks::DataFn;

const KERN_SUCCESS: i32 = 0;
const KERN_INVALID_ADDRESS: i32 = 1;
const KERN_NO_SPACE: i32 = 3;
const KERN_INVALID_ARGUMENT: i32 = 4;
const VM_FLAGS_ANYWHERE: u32 = 0x1;
const VM_FLAGS_OVERWRITE: u32 = 0x4000;
const KERN_INVALID_NAME: i32 = 15;
const MACH_SEND_MSG: u32 = 1;
const MACH_RCV_MSG: u32 = 2;
const MACH_RCV_TIMEOUT: u32 = 0x100;
const MACH_SEND_INVALID_DEST: i32 = 0x1000_0003;
const MACH_RCV_TIMED_OUT: i32 = 0x1000_4003;
const MACH_RCV_TOO_LARGE: i32 = 0x1000_4004;
const MACH_RCV_INVALID_NAME: i32 = 0x1000_4002;
const ARM_THREAD_STATE: u32 = 1;
const ARM_EXCEPTION_STATE: u32 = 3;
const T_DATA_ABT: u32 = 4;
const FSR_TRANSLATION: u32 = 0x7;
const FSR_PERMISSION: u32 = 0xf;
const FSR_WRITE: u32 = 0x800;
const CPSR_USER_BITS: u32 = 0xf80f_0220;
const KERN_PROTECTION_FAILURE: u32 = 2;
const EXC_BAD_ACCESS: u32 = 1;
const EXCEPTION_DEFAULT: u32 = 1;
const MACH_EXCEPTION_CODES: u32 = 0x8000_0000;

#[derive(serde::Serialize, serde::Deserialize)]
struct PendingFault {
    state: appemulon_cpu::CpuState,
    reply: u32,
    id: u32,
    write: bool,
    addr: u32,
    message: String,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    queues: HashMap<u32, VecDeque<Vec<u8>>>,
    handlers: Vec<(u32, u32, u32, u32)>,
    thread_handlers: HashMap<u32, Vec<(u32, u32, u32, u32)>>,
    vm_regions: HashMap<GuestPtr, (GuestPtr, u32)>,
    pub protected: Vec<(u32, u32)>,
    pub applied: Vec<(u32, u32, u32)>,
    sets: HashMap<u32, Vec<u32>>,
    deadlines: HashMap<(u32, u32), f64>,
    reply_ports: HashMap<u32, u32>,
    raising: HashMap<u32, u32>,
    #[serde(default)]
    faults: HashMap<u32, PendingFault>,
    #[serde(default)]
    fault_trampoline: GuestPtr,
    #[serde(default)]
    holes: Vec<(u32, u32)>,
    #[serde(default)]
    pub shared: Vec<(u32, u32)>,
}

fn allocate_port(m: &mut Machine) -> u32 {
    let p = super::sync::new_port(m);
    m.fw.libc.mach.queues.insert(p, VecDeque::new());
    p
}

fn mach_port_allocate(m: &mut Machine) {
    let (_task, right, out): (u32, u32, GuestPtr) = m.args();
    if right > 4 {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    }
    let p = if right == MACH_PORT_RIGHT_PORT_SET {
        let p = super::sync::new_port(m);
        m.fw.libc.mach.sets.insert(p, Vec::new());
        p
    } else {
        allocate_port(m)
    };
    m.mem_mut().write_u32(out, p);
    m.ret_i32(KERN_SUCCESS);
}

const MACH_PORT_RIGHT_PORT_SET: u32 = 3;

fn mach_port_move_member(m: &mut Machine) {
    let (_task, member, after): (u32, u32, u32) = m.args();
    if !m.fw.libc.mach.queues.contains_key(&member) {
        m.ret_i32(KERN_INVALID_NAME);
        return;
    }
    if after != 0 && !m.fw.libc.mach.sets.contains_key(&after) {
        m.ret_i32(KERN_INVALID_NAME);
        return;
    }
    for members in m.fw.libc.mach.sets.values_mut() {
        members.retain(|p| *p != member);
    }
    if let Some(members) = m.fw.libc.mach.sets.get_mut(&after) {
        members.push(member);
    }
    m.ret_i32(KERN_SUCCESS);
}

fn mach_port_insert_right(m: &mut Machine) {
    let (_task, name, poly, _ty): (u32, u32, u32, u32) = m.args();
    let known = m.fw.libc.mach.queues.contains_key(&name);
    m.ret_i32(if known && name == poly { KERN_SUCCESS } else { KERN_INVALID_NAME });
}

fn mach_port_request_notification(m: &mut Machine) {
    let (_task, _name, _variant, _sync, _notify, _poly, previous): (u32, u32, u32, u32, u32, u32, GuestPtr) = m.args();
    if previous != 0 {
        m.mem_mut().write_u32(previous, 0);
    }
    m.ret_i32(KERN_SUCCESS);
}

fn task_set_exception_ports(m: &mut Machine) {
    let (_task, mask, port, behavior, flavor): (u32, u32, u32, u32, u32) = m.args();
    let h = &mut m.fw.libc.mach.handlers;
    h.retain(|e| e.0 & !mask != 0);
    for e in h.iter_mut() {
        e.0 &= !mask;
    }
    h.push((mask, port, behavior, flavor));
    m.ret_i32(KERN_SUCCESS);
}

fn task_swap_exception_ports(m: &mut Machine) {
    let (_task, mask, port, behavior, flavor, masks, count, ports, behaviors, flavors): (u32, u32, u32, u32, u32, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let cap = m.mem().read_u32(count) as usize;
    let old: Vec<(u32, u32, u32, u32)> = m.fw.libc.mach.handlers.iter().filter(|e| e.0 & mask != 0).map(|e| (e.0 & mask, e.1, e.2, e.3)).collect();
    let n = old.len().min(cap);
    for (i, e) in old.iter().take(n).enumerate() {
        let o = i as u32 * 4;
        m.mem_mut().write_u32(masks + o, e.0);
        m.mem_mut().write_u32(ports + o, e.1);
        m.mem_mut().write_u32(behaviors + o, e.2);
        m.mem_mut().write_u32(flavors + o, e.3);
    }
    m.mem_mut().write_u32(count, n as u32);
    let h = &mut m.fw.libc.mach.handlers;
    h.retain(|e| e.0 & !mask != 0);
    for e in h.iter_mut() {
        e.0 &= !mask;
    }
    h.push((mask, port, behavior, flavor));
    m.ret_i32(KERN_SUCCESS);
}

fn set_ports(list: &mut Vec<(u32, u32, u32, u32)>, mask: u32, port: u32, behavior: u32, flavor: u32) {
    list.retain(|e| e.0 & !mask != 0);
    for e in list.iter_mut() {
        e.0 &= !mask;
    }
    list.push((mask, port, behavior, flavor));
}

fn thread_set_exception_ports(m: &mut Machine) {
    let (thread, mask, port, behavior, flavor): (u32, u32, u32, u32, u32) = m.args();
    let list = m.fw.libc.mach.thread_handlers.entry(thread).or_default();
    set_ports(list, mask, port, behavior, flavor);
    m.ret_i32(KERN_SUCCESS);
}

fn thread_swap_exception_ports(m: &mut Machine) {
    let (thread, mask, port, behavior, flavor, masks, count, ports, behaviors, flavors): (u32, u32, u32, u32, u32, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let cap = m.mem().read_u32(count) as usize;
    let old: Vec<(u32, u32, u32, u32)> = m.fw.libc.mach.thread_handlers.get(&thread).map(|l| l.iter().filter(|e| e.0 & mask != 0).map(|e| (e.0 & mask, e.1, e.2, e.3)).collect()).unwrap_or_default();
    let n = old.len().min(cap);
    for (i, e) in old.iter().take(n).enumerate() {
        let o = i as u32 * 4;
        m.mem_mut().write_u32(masks + o, e.0);
        m.mem_mut().write_u32(ports + o, e.1);
        m.mem_mut().write_u32(behaviors + o, e.2);
        m.mem_mut().write_u32(flavors + o, e.3);
    }
    m.mem_mut().write_u32(count, n as u32);
    let list = m.fw.libc.mach.thread_handlers.entry(thread).or_default();
    set_ports(list, mask, port, behavior, flavor);
    m.ret_i32(KERN_SUCCESS);
}

fn write_ports(m: &mut Machine, list: Vec<(u32, u32, u32, u32)>, masks: GuestPtr, count: GuestPtr, ports: GuestPtr, behaviors: GuestPtr, flavors: GuestPtr) {
    let cap = m.mem().read_u32(count) as usize;
    let n = list.len().min(cap);
    for (i, e) in list.iter().take(n).enumerate() {
        let o = i as u32 * 4;
        m.mem_mut().write_u32(masks + o, e.0);
        m.mem_mut().write_u32(ports + o, e.1);
        m.mem_mut().write_u32(behaviors + o, e.2);
        m.mem_mut().write_u32(flavors + o, e.3);
    }
    m.mem_mut().write_u32(count, n as u32);
}

fn thread_get_exception_ports(m: &mut Machine) {
    let (thread, mask, masks, count, ports, behaviors, flavors): (u32, u32, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let list: Vec<(u32, u32, u32, u32)> = m.fw.libc.mach.thread_handlers.get(&thread).map(|l| l.iter().filter(|e| e.0 & mask != 0).map(|e| (e.0 & mask, e.1, e.2, e.3)).collect()).unwrap_or_default();
    write_ports(m, list, masks, count, ports, behaviors, flavors);
    m.ret_i32(KERN_SUCCESS);
}

fn task_get_exception_ports(m: &mut Machine) {
    let (_task, mask, masks, count, ports, behaviors, flavors): (u32, u32, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let list: Vec<(u32, u32, u32, u32)> = m.fw.libc.mach.handlers.iter().filter(|e| e.0 & mask != 0).map(|e| (e.0 & mask, e.1, e.2, e.3)).collect();
    write_ports(m, list, masks, count, ports, behaviors, flavors);
    m.ret_i32(KERN_SUCCESS);
}

const PAGE: u32 = 4096;
const VM_PAGE_QUERY_PAGE_PRESENT: u32 = 0x1;
const VM_PAGE_QUERY_PAGE_REF: u32 = 0x4;
const VM_PAGE_QUERY_PAGE_DIRTY: u32 = 0x8;
const VM_REGION_BASIC_INFO: i32 = 10;
const VM_REGION_BASIC_INFO_64: i32 = 9;

fn vm_reserve(m: &mut Machine, size: u32) -> GuestPtr {
    let len = size.max(1).div_ceil(PAGE) * PAGE;
    let raw = m.heap.alloc(len + PAGE);
    let aligned = raw.div_ceil(PAGE) * PAGE;
    m.mem_mut().fill(aligned, 0, len);
    m.fw.libc.mach.vm_regions.insert(aligned, (raw, len));
    aligned
}

fn vm_map_page_query(m: &mut Machine) {
    let (_map, offset, disposition, ref_count): (u32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let page = offset & !(PAGE - 1);
    if !m.mem().is_valid(page, PAGE) {
        m.ret_i32(KERN_INVALID_ADDRESS);
        return;
    }
    if disposition != 0 {
        m.mem_mut().write_u32(disposition, VM_PAGE_QUERY_PAGE_PRESENT | VM_PAGE_QUERY_PAGE_REF | VM_PAGE_QUERY_PAGE_DIRTY);
    }
    if ref_count != 0 {
        m.mem_mut().write_u32(ref_count, 1);
    }
    m.ret_i32(KERN_SUCCESS);
}

const VM_MEMORY_MALLOC: u32 = 1;
const VM_MEMORY_STACK: u32 = 30;
const SM_COW: u32 = 1;
const SM_PRIVATE: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Region {
    pub start: GuestPtr,
    pub end: GuestPtr,
    pub prot: u32,
    pub tag: u32,
    pub image: bool,
}

fn carve(list: &mut Vec<Region>, s: GuestPtr, e: GuestPtr, f: impl Fn(Region) -> Region) {
    let mut out = Vec::new();
    for r in list.drain(..) {
        if r.end <= s || r.start >= e {
            out.push(r);
            continue;
        }
        if r.start < s {
            out.push(Region { end: s, ..r });
        }
        out.push(f(Region { start: r.start.max(s), end: r.end.min(e), ..r }));
        if r.end > e {
            out.push(Region { start: e, ..r });
        }
    }
    *list = out;
}

pub fn region_list(base: &[Region], allocations: &[(GuestPtr, GuestPtr)], applied: &[(u32, u32, u32)]) -> Vec<Region> {
    let mut list: Vec<Region> = base.iter().copied().filter(|r| r.end > r.start).collect();
    for &(s, e) in allocations {
        carve(&mut list, s, e, |r| Region { tag: 0, ..r });
    }
    for &(s, e, p) in applied {
        carve(&mut list, s, e, |r| Region { prot: p, ..r });
    }
    list.sort_by_key(|r| r.start);
    let mut merged: Vec<Region> = Vec::new();
    for r in list {
        match merged.last_mut() {
            Some(l) if l.end == r.start && l.prot == r.prot && l.tag == r.tag && l.image == r.image && !l.image => l.end = r.end,
            _ => merged.push(r),
        }
    }
    merged
}

fn memory_map(m: &Machine) -> Vec<Region> {
    let round = |a: GuestPtr| a.div_ceil(PAGE) * PAGE;
    let mut base: Vec<Region> = m
        .dyld
        .image
        .segments
        .iter()
        .filter(|s| s.vmsize > 0 && s.vmaddr >= PAGE as u64 && s.vmaddr + s.vmsize <= crate::TRAMPOLINE_BASE as u64)
        .map(|s| Region { start: s.vmaddr as GuestPtr, end: round((s.vmaddr + s.vmsize) as GuestPtr), prot: s.prot, tag: 0, image: true })
        .collect();
    base.push(Region { start: crate::TRAMPOLINE_BASE, end: crate::TRAMPOLINE_BASE + crate::TRAMPOLINE_SIZE, prot: 5, tag: 0, image: false });
    base.push(Region { start: crate::DATA_BASE, end: round(m.data_bump).min(crate::DATA_END), prot: 3, tag: 0, image: false });
    base.push(Region { start: m.heap.base(), end: round(m.heap.high_water()), prot: 3, tag: VM_MEMORY_MALLOC, image: false });
    base.push(Region { start: crate::STACK_REGION_BASE, end: round(thread::stack_extent(m)), prot: 3, tag: VM_MEMORY_STACK, image: false });
    base.push(Region { start: crate::STACK_REGION_END - crate::MAIN_STACK_SIZE - PAGE, end: crate::STACK_REGION_END, prot: 3, tag: VM_MEMORY_STACK, image: false });
    let allocations: Vec<(GuestPtr, GuestPtr)> = m.fw.libc.mach.vm_regions.iter().map(|(s, (_, len))| (*s, *s + *len)).collect();
    region_list(&base, &allocations, &m.fw.libc.mach.applied)
}

fn region_at(m: &Machine, addr: GuestPtr) -> Option<Region> {
    memory_map(m).into_iter().find(|r| r.end > addr)
}

fn vm_region_recurse_64(m: &mut Machine) {
    let (_task, address, size, depth, info, count): (u32, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let words = m.mem().read_u32(count);
    if words < 16 {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    }
    let addr = m.mem().read_u32(address);
    let Some(r) = region_at(m, addr) else {
        m.ret_i32(KERN_INVALID_ADDRESS);
        return;
    };
    let pages = (r.end - r.start) / PAGE;
    let mut b = [0u8; 76];
    let mut put = |off: usize, v: u32| b[off..off + 4].copy_from_slice(&v.to_le_bytes());
    put(0, r.prot);
    put(4, 7);
    put(8, 1);
    put(20, r.tag);
    put(24, pages);
    put(40, 1);
    put(56, r.start >> 12);
    b[47] = if r.image { SM_COW as u8 } else { SM_PRIVATE as u8 };
    let n = words.min(19);
    m.mem_mut().write_bytes(info, &b[..n as usize * 4]);
    m.mem_mut().write_u32(address, r.start);
    m.mem_mut().write_u32(size, r.end - r.start);
    if depth != 0 {
        m.mem_mut().write_u32(depth, 0);
    }
    m.mem_mut().write_u32(count, n);
    m.ret_i32(KERN_SUCCESS);
}

fn vm_read(m: &mut Machine) {
    let (_task, addr, size, data, data_count): (u32, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    if size == 0 || !m.mem().is_valid(addr, size) {
        m.ret_i32(KERN_INVALID_ADDRESS);
        return;
    }
    let p = vm_reserve(m, size);
    m.mem_mut().copy_within(addr, p, size);
    m.mem_mut().write_u32(data, p);
    m.mem_mut().write_u32(data_count, size);
    m.ret_i32(KERN_SUCCESS);
}

fn page_span(addr: GuestPtr, size: u32) -> Option<(GuestPtr, GuestPtr)> {
    let start = addr & !(PAGE - 1);
    let end = (addr as u64 + size as u64).div_ceil(PAGE as u64) * PAGE as u64;
    (size > 0 && end <= u32::MAX as u64).then_some((start, end as u32))
}

fn covered(ranges: impl Iterator<Item = (u32, u32)> + Clone, start: u32, end: u32) -> bool {
    let mut at = start;
    while at < end {
        match ranges.clone().find(|(s, e)| *s <= at && at < *e) {
            Some((_, e)) => at = e,
            None => return false,
        }
    }
    true
}

fn is_hole(m: &Machine, start: u32, end: u32) -> bool {
    covered(m.fw.libc.mach.holes.iter().copied(), start, end)
}

fn is_vm_owned(m: &Machine, start: u32, end: u32) -> bool {
    covered(m.fw.libc.mach.vm_regions.iter().map(|(s, (_, len))| (*s, *s + *len)), start, end)
}

fn fill_holes(m: &mut Machine, start: u32, end: u32) {
    cut_ranges(&mut m.fw.libc.mach.holes, start, end, |r| (r.0, r.1), |_, s, e| (s, e));
}

fn release_pages(m: &mut Machine, start: u32, end: u32) {
    if let Err(e) = m.cpu.release_pages(start, end - start) {
        m.crash(&format!("unmapping the pages {start:#x}..{end:#x} failed in the CPU emulator: {e}"));
    }
    m.fw.libc.mach.shared = m.cpu.shared_pages();
}

fn claim_fixed(m: &mut Machine, start: u32, end: u32, flags: u32) -> bool {
    if start < PAGE || !m.mem().is_valid(start, end - start) {
        return false;
    }
    if is_hole(m, start, end) {
        fill_holes(m, start, end);
        return true;
    }
    if flags & VM_FLAGS_OVERWRITE != 0 && is_vm_owned(m, start, end) {
        fill_holes(m, start, end);
        return true;
    }
    false
}

fn vm_remap(m: &mut Machine) {
    let (_target, target_addr, size, _mask, flags, _src_task, src, copy, cur, max, _inherit): (u32, GuestPtr, u32, u32, u32, u32, GuestPtr, u32, GuestPtr, GuestPtr, u32) = m.args();
    let Some((start, end)) = page_span(src, size).filter(|(s, e)| m.mem().is_valid(*s, e - s)) else {
        m.ret_i32(KERN_INVALID_ADDRESS);
        return;
    };
    let len = end - start;
    let prot = region_at(m, start).filter(|r| r.start <= start).map(|r| r.prot).unwrap_or(3);
    let target = if flags & VM_FLAGS_ANYWHERE != 0 {
        vm_reserve(m, len)
    } else {
        let t = m.mem().read_u32(target_addr) & !(PAGE - 1);
        if t.checked_add(len).is_none() || !claim_fixed(m, t, t + len, flags) {
            m.ret_i32(KERN_NO_SPACE);
            return;
        }
        t
    };
    if copy == 0 {
        if let Err(e) = m.cpu.share_pages(target, start, len) {
            m.crash(&format!("sharing the pages {start:#x}..{end:#x} at {target:#x} failed in the CPU emulator: {e}"));
        }
        m.fw.libc.mach.shared = m.cpu.shared_pages();
    } else {
        release_pages(m, target, target + len);
        m.mem_mut().copy_within(start, target, len);
    }
    set_protection(m, target, len, prot);
    m.mem_mut().write_u32(target_addr, target);
    if cur != 0 {
        m.mem_mut().write_u32(cur, prot);
    }
    if max != 0 {
        m.mem_mut().write_u32(max, 7);
    }
    m.ret_i32(KERN_SUCCESS);
}

fn vm_region(m: &mut Machine) {
    let (_task, address, size, flavor, info, count, object): (u32, GuestPtr, GuestPtr, i32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let words = match flavor {
        VM_REGION_BASIC_INFO => 8,
        VM_REGION_BASIC_INFO_64 => 9,
        other => m.crash(&format!("vm_region flavor {other} is not implemented yet (only VM_REGION_BASIC_INFO and VM_REGION_BASIC_INFO_64)")),
    };
    if m.mem().read_u32(count) < words {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    }
    let addr = m.mem().read_u32(address);
    let Some(r) = region_at(m, addr) else {
        m.ret_i32(KERN_INVALID_ADDRESS);
        return;
    };
    let (start, len) = (r.start, r.end - r.start);
    let mut v = vec![r.prot, 7, 1, 0, 0, 0, 0, 0];
    if flavor == VM_REGION_BASIC_INFO_64 {
        v.push(0);
    }
    for (i, w) in v.iter().enumerate() {
        m.mem_mut().write_u32(info + i as u32 * 4, *w);
    }
    m.mem_mut().write_u32(address, start);
    m.mem_mut().write_u32(size, len);
    m.mem_mut().write_u32(count, words);
    if object != 0 {
        m.mem_mut().write_u32(object, 0);
    }
    m.ret_i32(KERN_SUCCESS);
}

fn vm_allocate(m: &mut Machine) {
    let (_task, addr, size, flags): (u32, GuestPtr, u32, u32) = m.args();
    let r = allocate(m, addr, size, flags);
    m.ret_i32(r);
}

fn allocate(m: &mut Machine, addr: GuestPtr, size: u32, flags: u32) -> i32 {
    if flags & VM_FLAGS_ANYWHERE != 0 {
        let p = vm_reserve(m, size);
        m.mem_mut().write_u32(addr, p);
        return KERN_SUCCESS;
    }
    let wanted = m.mem().read_u32(addr);
    let Some((start, end)) = page_span(wanted, size) else { return KERN_INVALID_ARGUMENT };
    if !claim_fixed(m, start, end, flags) {
        return KERN_NO_SPACE;
    }
    release_pages(m, start, end);
    m.mem_mut().fill(start, 0, end - start);
    set_protection(m, start, end - start, 7);
    m.mem_mut().write_u32(addr, start);
    KERN_SUCCESS
}

fn free_vm_region(m: &mut Machine, start: GuestPtr) {
    let Some((raw, len)) = m.fw.libc.mach.vm_regions.remove(&start) else { return };
    fill_holes(m, start, start + len);
    let n = m.heap.capacity_of(raw).unwrap_or(len);
    restore_protection(m, raw, n);
    m.heap.free(raw);
}

fn vm_deallocate(m: &mut Machine) {
    let (_task, addr, size): (u32, GuestPtr, u32) = m.args();
    let Some((start, end)) = page_span(addr, size) else {
        m.ret_i32(if size == 0 { KERN_SUCCESS } else { KERN_INVALID_ARGUMENT });
        return;
    };
    let regions: Vec<(GuestPtr, u32)> = m.fw.libc.mach.vm_regions.iter().filter(|(s, (_, len))| **s < end && start < **s + *len).map(|(s, (_, len))| (*s, *len)).collect();
    if regions.is_empty() {
        if m.heap.is_live(addr) {
            let n = m.heap.capacity_of(addr).unwrap_or(0);
            restore_protection(m, addr, n);
            m.heap.free(addr);
        }
        m.ret_i32(KERN_SUCCESS);
        return;
    }
    release_pages(m, start, end);
    for (s, len) in regions {
        let (a, b) = (start.max(s), end.min(s + len));
        fill_holes(m, a, b);
        m.fw.libc.mach.holes.push((a, b));
        if is_hole(m, s, s + len) {
            free_vm_region(m, s);
        }
    }
    m.ret_i32(KERN_SUCCESS);
}

fn vm_protect(m: &mut Machine) {
    let (_task, addr, size, _set_max, prot): (u32, GuestPtr, u32, u32, u32) = m.args();
    if size == 0 {
        m.ret_i32(KERN_SUCCESS);
        return;
    }
    if !m.mem().is_valid(addr, size) {
        m.ret_i32(KERN_INVALID_ADDRESS);
        return;
    }
    set_protection(m, addr, size, prot);
    m.ret_i32(KERN_SUCCESS);
}

fn cut_ranges<T: Copy>(list: &mut Vec<T>, start: u32, end: u32, span: impl Fn(&T) -> (u32, u32), with: impl Fn(&T, u32, u32) -> T) {
    let mut out = Vec::with_capacity(list.len());
    for r in list.iter() {
        let (s, e) = span(r);
        if e <= start || s >= end {
            out.push(*r);
            continue;
        }
        if s < start {
            out.push(with(r, s, start));
        }
        if e > end {
            out.push(with(r, end, e));
        }
    }
    *list = out;
}

pub fn set_protection(m: &mut Machine, addr: GuestPtr, size: u32, prot: u32) {
    let start = addr & !0xfff;
    let end = addr.saturating_add(size).saturating_add(0xfff) & !0xfff;
    if !m.cpu.protect(start, end - start, prot) {
        m.crash(&format!("changing the protection of {start:#x}..{end:#x} to {prot} failed in the CPU emulator"));
    }
    cut_ranges(&mut m.fw.libc.mach.applied, start, end, |r| (r.0, r.1), |r, s, e| (s, e, r.2));
    cut_ranges(&mut m.fw.libc.mach.protected, start, end, |r| (r.0, r.1), |_, s, e| (s, e));
    if prot & 7 != 7 {
        m.fw.libc.mach.protected.push((start, end));
        m.fw.libc.mach.applied.push((start, end, prot));
    }
    sync_heap_protection(m);
}

pub fn unprotect(m: &mut Machine, addr: GuestPtr, size: u32) {
    let end = addr.saturating_add(size);
    if m.fw.libc.mach.protected.iter().any(|(s, e)| *s < end && *e > addr) {
        set_protection(m, addr, size, 7);
    }
}

fn exception_target(m: &mut Machine, tid: u32, exception: u32) -> Option<(u32, u32)> {
    let mask = 1 << exception;
    let port = super::sync::thread_port_of(m, tid);
    let usable = |e: &&(u32, u32, u32, u32)| e.0 & mask != 0 && e.1 != 0;
    let thread = m.fw.libc.mach.thread_handlers.get(&port).and_then(|l| l.iter().find(usable)).copied();
    let task = m.fw.libc.mach.handlers.iter().find(usable).copied();
    thread.or(task).map(|e| (e.1, e.2))
}

fn fault_trampoline(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.mach.fault_trampoline == 0 {
        m.fw.libc.mach.fault_trampoline = crate::dyld::host_fn_trampoline(m, "exception reply wait", await_exception_reply);
    }
    m.fw.libc.mach.fault_trampoline
}

pub fn raise_bad_access(m: &mut Machine, write: bool, addr: u32, message: &str) -> bool {
    let tid = thread::current_id(m);
    if m.fw.libc.mach.faults.contains_key(&tid) {
        return false;
    }
    let Some((port, behavior)) = exception_target(m, tid, EXC_BAD_ACCESS) else {
        return false;
    };
    if behavior & !MACH_EXCEPTION_CODES != EXCEPTION_DEFAULT || !m.fw.libc.mach.queues.contains_key(&port) {
        return false;
    }
    let wide = behavior & MACH_EXCEPTION_CODES != 0;
    let page = addr & !0xfff;
    let code = if m.fw.libc.mach.protected.iter().any(|(s, e)| page >= *s && page < *e) { KERN_PROTECTION_FAILURE } else { KERN_INVALID_ADDRESS as u32 };
    let thread_port = super::sync::thread_port_of(m, tid);
    let mut body = Vec::new();
    port_descriptors(&mut body, &[thread_port, TASK_SELF_PORT]);
    body.extend_from_slice(&NDR);
    body.extend_from_slice(&EXC_BAD_ACCESS.to_le_bytes());
    body.extend_from_slice(&2u32.to_le_bytes());
    for c in [code, addr] {
        if wide {
            body.extend_from_slice(&(c as u64).to_le_bytes());
        } else {
            body.extend_from_slice(&c.to_le_bytes());
        }
    }
    let reply = allocate_port(m);
    let id = if wide { 2405 } else { 2401 };
    let bits = COPY_SEND | (MAKE_SEND_ONCE << 8) | MACH_MSGH_BITS_COMPLEX;
    let mut msg = Vec::with_capacity(24 + body.len());
    for w in [bits, 24 + body.len() as u32, port, reply, 0, id] {
        msg.extend_from_slice(&w.to_le_bytes());
    }
    msg.extend_from_slice(&body);
    if let Some(q) = m.fw.libc.mach.queues.get_mut(&port) {
        q.push_back(msg);
    }
    let state = m.cpu.save();
    m.fw.libc.mach.faults.insert(tid, PendingFault { state, reply, id, write, addr, message: message.to_string() });
    let t = fault_trampoline(m);
    m.cpu.set_pc_with_thumb(t);
    true
}

fn await_exception_reply(m: &mut Machine) {
    let tid = thread::current_id(m);
    let Some(reply) = m.fw.libc.mach.faults.get(&tid).map(|f| f.reply) else {
        m.crash(&format!("thread {tid} waits for an exception reply without a pending fault"));
    };
    let ready = move |m: &Machine| m.fw.libc.mach.queues.get(&reply).is_some_and(|q| !q.is_empty());
    if !thread::wait_until(m, "the reply to an exception message", ready) {
        return;
    }
    let answer = m.fw.libc.mach.queues.remove(&reply).and_then(|mut q| q.pop_front()).unwrap_or_default();
    let Some(f) = m.fw.libc.mach.faults.remove(&tid) else {
        return;
    };
    m.cpu.restore(&f.state);
    let handled = word(&answer, 20) == f.id + 100 && word(&answer, 32) as i32 == KERN_SUCCESS;
    if !handled && !super::signals::deliver_fault_signal(m, f.write, f.addr) {
        m.crash(&f.message);
    }
}

fn sync_heap_protection(m: &mut Machine) {
    let ranges = m.fw.libc.mach.protected.clone();
    m.heap.set_protected(&ranges);
}

pub fn restore_protection(m: &mut Machine, addr: GuestPtr, len: u32) {
    if m.fw.libc.mach.protected.is_empty() {
        return;
    }
    let end = addr.saturating_add(len);
    let hits: Vec<(u32, u32)> = m.fw.libc.mach.protected.iter().copied().filter(|(s, e)| *s < end && *e > addr).collect();
    if hits.is_empty() {
        return;
    }
    m.fw.libc.mach.protected.retain(|(s, e)| !(*s < end && *e > addr));
    m.fw.libc.mach.applied.retain(|(s, e, _)| !(*s < end && *e > addr));
    for (s, e) in hits {
        if !m.cpu.protect(s, e - s, 7) {
            m.crash(&format!("restoring the protection of {s:#x}..{e:#x} failed in the CPU emulator"));
        }
    }
    sync_heap_protection(m);
}

fn vm_map(m: &mut Machine) {
    let (_task, addr, size, _mask, flags, object, _offset, _copy, _cur, _max, _inherit): (u32, GuestPtr, u32, u32, u32, u32, u32, u32, u32, u32, u32) = m.args();
    if object != 0 {
        m.crash("vm_map of a memory object is not implemented (only anonymous memory)");
    }
    let r = allocate(m, addr, size, flags);
    m.ret_i32(r);
}

fn mach_msg(m: &mut Machine) {
    let (msg, option, send_size, rcv_size, rcv_name, timeout, _notify): (GuestPtr, u32, u32, u32, u32, u32, u32) = m.args();
    let tid = thread::current_id(m);
    let waiting = m.fw.libc.mach.deadlines.contains_key(&(tid, rcv_name));
    if option & MACH_SEND_MSG != 0 && !waiting {
        let dest = m.mem().read_u32(msg + 8);
        let data = m.mem().bytes(msg, send_size).to_vec();
        match m.fw.libc.mach.queues.get_mut(&dest) {
            Some(q) => q.push_back(data),
            None => {
                m.ret_i32(MACH_SEND_INVALID_DEST);
                return;
            }
        }
        if option & MACH_RCV_MSG == 0 {
            m.ret_i32(KERN_SUCCESS);
            return;
        }
    }
    if option & MACH_RCV_MSG == 0 {
        m.ret_i32(KERN_SUCCESS);
        return;
    }
    let source = if let Some(members) = m.fw.libc.mach.sets.get(&rcv_name) {
        members.iter().copied().find(|p| m.fw.libc.mach.queues.get(p).is_some_and(|q| !q.is_empty())).unwrap_or(rcv_name)
    } else if m.fw.libc.mach.queues.contains_key(&rcv_name) {
        rcv_name
    } else {
        m.ret_i32(MACH_RCV_INVALID_NAME);
        return;
    };
    let mut no_queue = VecDeque::new();
    let q = m.fw.libc.mach.queues.get_mut(&source).unwrap_or(&mut no_queue);
    if let Some(front) = q.front() {
        if front.len() as u32 > rcv_size {
            m.fw.libc.mach.deadlines.remove(&(tid, rcv_name));
            m.ret_i32(MACH_RCV_TOO_LARGE);
            return;
        }
        let mut data = q.pop_front().unwrap_or_default();
        received_header(&mut data);
        m.fw.libc.mach.deadlines.remove(&(tid, rcv_name));
        m.mem_mut().write_bytes(msg, &data);
        m.mem_mut().write_u32(msg + 4, data.len() as u32);
        m.ret_i32(KERN_SUCCESS);
        return;
    }
    let now = m.now_seconds();
    if option & MACH_RCV_TIMEOUT != 0 {
        let deadline = *m.fw.libc.mach.deadlines.entry((tid, rcv_name)).or_insert(now + timeout as f64 / 1000.0);
        if now >= deadline {
            m.fw.libc.mach.deadlines.remove(&(tid, rcv_name));
            m.ret_i32(MACH_RCV_TIMED_OUT);
            return;
        }
    } else {
        m.fw.libc.mach.deadlines.entry((tid, rcv_name)).or_insert(f64::INFINITY);
    }
    if thread::is_main(m) {
        m.crash(&format!("mach_msg on the main thread would block waiting for port {rcv_name:#x}"));
    }
    if thread::in_nested_call(m) {
        let deadline = m.fw.libc.mach.deadlines.get(&(tid, rcv_name)).copied().unwrap_or(f64::INFINITY);
        let ports: Vec<u32> = match m.fw.libc.mach.sets.get(&rcv_name) {
            Some(members) => members.clone(),
            None => vec![rcv_name],
        };
        let ready = move |m: &Machine| m.now_seconds() >= deadline || ports.iter().any(|p| m.fw.libc.mach.queues.get(p).is_some_and(|q| !q.is_empty()));
        thread::wait_until_deadline(m, "mach_msg", ready, deadline.is_finite().then_some(deadline));
        mach_msg(m);
        return;
    }
    let pc = m.cpu.pc();
    m.cpu.set_pc_with_thumb(pc - 4);
    thread::block_current_for(m, Duration::from_millis(5));
}

fn received_right(disposition: u32) -> u32 {
    match disposition {
        MAKE_SEND | COPY_SEND => MOVE_SEND,
        MAKE_SEND_ONCE => MOVE_SEND_ONCE,
        d => d,
    }
}

fn received_header(data: &mut [u8]) {
    if data.len() < 16 {
        return;
    }
    let bits = word(data, 0);
    let remote = received_right(bits & 0x1f);
    let local = received_right((bits >> 8) & 0x1f);
    let bits = (bits & !0x1f1f) | local | (remote << 8);
    data[0..4].copy_from_slice(&bits.to_le_bytes());
    let (to, from) = (word(data, 8), word(data, 12));
    data[8..12].copy_from_slice(&from.to_le_bytes());
    data[12..16].copy_from_slice(&to.to_le_bytes());
}

fn reply_port(m: &mut Machine) -> u32 {
    let tid = thread::current_id(m);
    match m.fw.libc.mach.reply_ports.get(&tid) {
        Some(p) => *p,
        None => {
            let p = allocate_port(m);
            m.fw.libc.mach.reply_ports.insert(tid, p);
            p
        }
    }
}

fn mig_get_reply_port(m: &mut Machine) {
    let p = reply_port(m);
    m.ret_u32(p);
}

const MIG_ARRAY_TOO_LARGE: i32 = -307;
const MIG_REPLY_MISMATCH: i32 = -301;
const MIG_TYPE_ERROR: i32 = -300;
const MACH_MSGH_BITS_COMPLEX: u32 = 0x8000_0000;
const MOVE_SEND: u32 = 17;
const MOVE_SEND_ONCE: u32 = 18;
const COPY_SEND: u32 = 19;
const MAKE_SEND: u32 = 20;
const MAKE_SEND_ONCE: u32 = 21;
const STATE_MAX: u32 = 1296;
const NDR: [u8; 8] = [0, 0, 0, 0, 1, 0, 0, 0];

enum Raise {
    Reply(Vec<u8>),
    Failed(i32),
    Blocked,
}

fn mig_rpc(m: &mut Machine, dest: u32, id: u32, complex: bool, body: &[u8]) -> Raise {
    let tid = thread::current_id(m);
    let port = reply_port(m);
    if !m.fw.libc.mach.raising.contains_key(&tid) {
        let mut msg = Vec::with_capacity(24 + body.len());
        let bits = COPY_SEND | (MAKE_SEND_ONCE << 8) | if complex { MACH_MSGH_BITS_COMPLEX } else { 0 };
        for w in [bits, 24 + body.len() as u32, dest, port, 0, id] {
            msg.extend_from_slice(&w.to_le_bytes());
        }
        msg.extend_from_slice(body);
        match m.fw.libc.mach.queues.get_mut(&dest) {
            Some(q) => q.push_back(msg),
            None => return Raise::Failed(MACH_SEND_INVALID_DEST),
        }
        m.fw.libc.mach.raising.insert(tid, id);
    }
    if let Some(reply) = m.fw.libc.mach.queues.get_mut(&port).and_then(|q| q.pop_front()) {
        m.fw.libc.mach.raising.remove(&tid);
        let rid = reply.get(20..24).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).unwrap_or(0);
        if rid != id + 100 {
            return Raise::Failed(MIG_REPLY_MISMATCH);
        }
        if reply.len() < 36 {
            return Raise::Failed(MIG_TYPE_ERROR);
        }
        return Raise::Reply(reply);
    }
    if thread::is_main(m) && !thread::in_nested_call(m) {
        m.fw.libc.mach.raising.remove(&tid);
        m.crash(&format!("exception message {id} on the main thread would block waiting for the handler on port {dest:#x}"));
    }
    if thread::in_nested_call(m) {
        let ready = move |m: &Machine| m.fw.libc.mach.queues.get(&port).is_some_and(|q| !q.is_empty());
        thread::wait_until_deadline(m, "exception_raise", ready, None);
        return mig_rpc(m, dest, id, complex, body);
    }
    let pc = m.cpu.pc();
    m.cpu.set_pc_with_thumb(pc - 4);
    thread::block_current_for(m, Duration::from_millis(5));
    Raise::Blocked
}

fn word(v: &[u8], at: usize) -> u32 {
    v.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).unwrap_or(0)
}

fn port_descriptors(body: &mut Vec<u8>, ports: &[u32]) {
    body.extend_from_slice(&(ports.len() as u32).to_le_bytes());
    for p in ports {
        body.extend_from_slice(&p.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&(COPY_SEND << 16).to_le_bytes());
    }
}

fn words_from(m: &Machine, p: GuestPtr, n: u32) -> Vec<u8> {
    if n == 0 {
        Vec::new()
    } else {
        m.mem().bytes(p, n * 4).to_vec()
    }
}

fn exception_body(m: &Machine, body: &mut Vec<u8>, exception: u32, code: GuestPtr, count: u32) {
    body.extend_from_slice(&NDR);
    body.extend_from_slice(&exception.to_le_bytes());
    body.extend_from_slice(&count.to_le_bytes());
    body.extend_from_slice(&words_from(m, code, count));
}

fn exception_raise(m: &mut Machine) {
    let (port, thread, task, exception, code, count): (u32, u32, u32, u32, GuestPtr, u32) = m.args();
    if count > 2 {
        m.ret_i32(MIG_ARRAY_TOO_LARGE);
        return;
    }
    let mut body = Vec::new();
    port_descriptors(&mut body, &[thread, task]);
    exception_body(m, &mut body, exception, code, count);
    match mig_rpc(m, port, 2401, true, &body) {
        Raise::Reply(r) => m.ret_i32(word(&r, 32) as i32),
        Raise::Failed(e) => m.ret_i32(e),
        Raise::Blocked => {}
    }
}

fn finish_state_reply(m: &mut Machine, r: &[u8], flavor: GuestPtr, new_state: GuestPtr, new_count: GuestPtr) {
    let ret = word(r, 32) as i32;
    if ret != KERN_SUCCESS {
        m.ret_i32(ret);
        return;
    }
    if r.len() < 44 {
        m.ret_i32(MIG_TYPE_ERROR);
        return;
    }
    let n = word(r, 40);
    let cap = m.mem().read_u32(new_count);
    if n > cap || r.len() < 44 + n as usize * 4 {
        m.ret_i32(MIG_TYPE_ERROR);
        return;
    }
    m.mem_mut().write_u32(flavor, word(r, 36));
    if n > 0 {
        let bytes = r[44..44 + n as usize * 4].to_vec();
        m.mem_mut().write_bytes(new_state, &bytes);
    }
    m.mem_mut().write_u32(new_count, n);
    m.ret_i32(KERN_SUCCESS);
}

fn state_body(m: &Machine, body: &mut Vec<u8>, flavor: GuestPtr, old_state: GuestPtr, old_count: u32) {
    body.extend_from_slice(&m.mem().read_u32(flavor).to_le_bytes());
    body.extend_from_slice(&old_count.to_le_bytes());
    body.extend_from_slice(&words_from(m, old_state, old_count));
}

fn exception_raise_state(m: &mut Machine) {
    let (port, exception, code, count, flavor, old_state, old_count, new_state, new_count): (u32, u32, GuestPtr, u32, GuestPtr, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    if count > 2 || old_count > STATE_MAX {
        m.ret_i32(MIG_ARRAY_TOO_LARGE);
        return;
    }
    let mut body = Vec::new();
    exception_body(m, &mut body, exception, code, count);
    state_body(m, &mut body, flavor, old_state, old_count);
    match mig_rpc(m, port, 2402, false, &body) {
        Raise::Reply(r) => finish_state_reply(m, &r, flavor, new_state, new_count),
        Raise::Failed(e) => m.ret_i32(e),
        Raise::Blocked => {}
    }
}

fn exception_raise_state_identity(m: &mut Machine) {
    let (port, thread, task, exception, code, count, flavor, old_state, old_count, new_state, new_count): (u32, u32, u32, u32, GuestPtr, u32, GuestPtr, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    if count > 2 || old_count > STATE_MAX {
        m.ret_i32(MIG_ARRAY_TOO_LARGE);
        return;
    }
    let mut body = Vec::new();
    port_descriptors(&mut body, &[thread, task]);
    exception_body(m, &mut body, exception, code, count);
    state_body(m, &mut body, flavor, old_state, old_count);
    match mig_rpc(m, port, 2403, true, &body) {
        Raise::Reply(r) => finish_state_reply(m, &r, flavor, new_state, new_count),
        Raise::Failed(e) => m.ret_i32(e),
        Raise::Blocked => {}
    }
}

fn mig_dealloc_reply_port(m: &mut Machine) {
    let (p,): (u32,) = m.args();
    let tid = thread::current_id(m);
    if m.fw.libc.mach.reply_ports.get(&tid) == Some(&p) {
        m.fw.libc.mach.reply_ports.remove(&tid);
        m.fw.libc.mach.queues.remove(&p);
    }
}

fn mig_put_reply_port(_m: &mut Machine) {}

fn tid_of_port(m: &Machine, port: u32) -> Option<u32> {
    m.fw.libc.sync.thread_ports.iter().find(|(_, p)| **p == port).map(|(t, _)| *t)
}

const MACH_PORT_TYPE_SEND: u32 = 0x1_0000;
const MACH_PORT_TYPE_RECEIVE: u32 = 0x2_0000;
const MACH_PORT_TYPE_PORT_SET: u32 = 0x8_0000;
const MACH_PORT_TYPE_DEAD_NAME: u32 = 0x10_0000;
const TASK_SELF_PORT: u32 = 0x103;

fn mach_port_type(m: &mut Machine) {
    let (_task, name, out): (u32, u32, GuestPtr) = m.args();
    let ty = if m.fw.libc.mach.sets.contains_key(&name) {
        Some(MACH_PORT_TYPE_PORT_SET)
    } else if m.fw.libc.mach.queues.contains_key(&name) {
        Some(MACH_PORT_TYPE_RECEIVE | MACH_PORT_TYPE_SEND)
    } else if name == TASK_SELF_PORT || super::sync::is_semaphore(m, name) {
        Some(MACH_PORT_TYPE_SEND)
    } else {
        tid_of_port(m, name).map(|tid| {
            let alive = tid == 0 || m.threads.list.iter().any(|t| t.id == tid && !t.finished);
            if alive { MACH_PORT_TYPE_SEND } else { MACH_PORT_TYPE_DEAD_NAME }
        })
    };
    match ty {
        Some(t) => {
            m.mem_mut().write_u32(out, t);
            m.ret_i32(KERN_SUCCESS);
        }
        None => m.ret_i32(KERN_INVALID_NAME),
    }
}

fn task_threads(m: &mut Machine) {
    let (_task, list, count): (u32, GuestPtr, GuestPtr) = m.args();
    let mut tids = vec![0u32];
    tids.extend(m.threads.list.iter().filter(|t| !t.finished).map(|t| t.id));
    let ports: Vec<u32> = tids.into_iter().map(|t| super::sync::thread_port_of(m, t)).collect();
    let arr = m.heap.alloc((ports.len() as u32 * 4).max(4));
    for (i, p) in ports.iter().enumerate() {
        m.mem_mut().write_u32(arr + i as u32 * 4, *p);
    }
    m.mem_mut().write_u32(list, arr);
    m.mem_mut().write_u32(count, ports.len() as u32);
    m.ret_i32(KERN_SUCCESS);
}

fn thread_suspend(m: &mut Machine) {
    let (port,): (u32,) = m.args();
    let Some(tid) = tid_of_port(m, port) else {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    };
    if tid == thread::current_id(m) {
        m.crash(&format!("thread_suspend of the calling thread {tid} is not implemented"));
    }
    if tid == 0 {
        m.threads.main_suspended += 1;
        m.ret_i32(KERN_SUCCESS);
        return;
    }
    if let Some(t) = m.threads.list.iter_mut().find(|t| t.id == tid) {
        t.suspended += 1;
    }
    m.ret_i32(KERN_SUCCESS);
}

fn thread_resume(m: &mut Machine) {
    let (port,): (u32,) = m.args();
    let Some(tid) = tid_of_port(m, port) else {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    };
    let mut ok = false;
    if tid == 0 && m.threads.main_suspended > 0 {
        m.threads.main_suspended -= 1;
        ok = true;
    }
    if let Some(t) = m.threads.list.iter_mut().find(|t| t.id == tid) {
        if t.suspended > 0 {
            t.suspended -= 1;
            ok = true;
        }
    }
    m.ret_i32(if ok { KERN_SUCCESS } else { KERN_INVALID_ARGUMENT });
}

fn exception_state(m: &Machine, tid: u32) -> [u32; 3] {
    match m.fw.libc.mach.faults.get(&tid) {
        Some(f) => {
            let status = if m.fw.libc.mach.protected.iter().any(|(s, e)| f.addr >= *s && f.addr < *e) { FSR_PERMISSION } else { FSR_TRANSLATION };
            [T_DATA_ABT, status | if f.write { FSR_WRITE } else { 0 }, f.addr]
        }
        None => [0; 3],
    }
}

fn thread_get_state(m: &mut Machine) {
    let (port, flavor, out, count): (u32, u32, GuestPtr, GuestPtr) = m.args();
    if flavor != ARM_THREAD_STATE && flavor != ARM_EXCEPTION_STATE {
        m.crash(&format!("thread_get_state flavor {flavor} is not implemented (only ARM_THREAD_STATE and ARM_EXCEPTION_STATE)"));
    }
    let Some(tid) = tid_of_port(m, port) else {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    };
    if flavor == ARM_EXCEPTION_STATE {
        if m.mem().read_u32(count) < 3 {
            m.ret_i32(KERN_INVALID_ARGUMENT);
            return;
        }
        for (i, w) in exception_state(m, tid).iter().enumerate() {
            m.mem_mut().write_u32(out + i as u32 * 4, *w);
        }
        m.mem_mut().write_u32(count, 3);
        m.ret_i32(KERN_SUCCESS);
        return;
    }
    let cap = m.mem().read_u32(count);
    if cap < 17 {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    }
    let st = if let Some(f) = m.fw.libc.mach.faults.get(&tid) {
        f.state.clone()
    } else if tid == thread::current_id(m) {
        m.cpu.save()
    } else if tid == 0 {
        match m.threads.main_state.clone() {
            Some(s) => s,
            None => m.crash("thread_get_state of the main thread without a saved main thread state"),
        }
    } else {
        match m.threads.list.iter().find(|t| t.id == tid) {
            Some(t) => t.state.clone(),
            None => {
                m.ret_i32(KERN_INVALID_ARGUMENT);
                return;
            }
        }
    };
    for i in 0..16 {
        m.mem_mut().write_u32(out + i as u32 * 4, st.regs[i]);
    }
    m.mem_mut().write_u32(out + 64, st.cpsr);
    m.mem_mut().write_u32(count, 17);
    m.ret_i32(KERN_SUCCESS);
}

fn thread_set_state(m: &mut Machine) {
    let (port, flavor, state, count): (u32, u32, GuestPtr, u32) = m.args();
    if flavor != ARM_THREAD_STATE {
        m.crash(&format!("thread_set_state flavor {flavor} is not implemented (only ARM_THREAD_STATE)"));
    }
    let Some(tid) = tid_of_port(m, port) else {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    };
    if count < 17 {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    }
    let regs: [u32; 16] = std::array::from_fn(|i| m.mem().read_u32(state + i as u32 * 4));
    let cpsr = m.mem().read_u32(state + 64);
    let apply = |st: &mut appemulon_cpu::CpuState| {
        st.regs = regs;
        st.cpsr = (st.cpsr & !CPSR_USER_BITS) | (cpsr & CPSR_USER_BITS);
    };
    if let Some(f) = m.fw.libc.mach.faults.get_mut(&tid) {
        apply(&mut f.state);
    } else if tid == thread::current_id(m) {
        let mut st = m.cpu.save();
        apply(&mut st);
        m.cpu.restore(&st);
        return;
    } else if let Some(t) = m.threads.list.iter_mut().find(|t| t.id == tid && !t.finished) {
        apply(&mut t.state);
    } else if tid == 0 {
        m.crash("thread_set_state of the main thread from another thread is not implemented unless the main thread waits on an exception reply");
    } else {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    }
    m.ret_i32(KERN_SUCCESS);
}

fn vm_read_overwrite(m: &mut Machine) {
    let (_task, addr, size, data, out_size): (u32, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    if size == 0 || !m.mem().is_valid(addr, size) || !m.mem().is_valid(data, size) {
        m.ret_i32(KERN_INVALID_ADDRESS);
        return;
    }
    m.mem_mut().copy_within(addr, data, size);
    if out_size != 0 {
        m.mem_mut().write_u32(out_size, size);
    }
    m.ret_i32(KERN_SUCCESS);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_mach_port_allocate", mach_port_allocate),
    ("_mach_port_insert_right", mach_port_insert_right),
    ("_mach_port_move_member", mach_port_move_member),
    ("_mach_port_request_notification", mach_port_request_notification),
    ("_task_set_exception_ports", task_set_exception_ports),
    ("_thread_set_exception_ports", thread_set_exception_ports),
    ("_thread_get_exception_ports", thread_get_exception_ports),
    ("_task_get_exception_ports", task_get_exception_ports),
    ("_thread_swap_exception_ports", thread_swap_exception_ports),
    ("_vm_allocate", vm_allocate),
    ("_vm_map_page_query", vm_map_page_query),
    ("_vm_region", vm_region),
    ("_vm_region_64", vm_region),
    ("_vm_region_recurse_64", vm_region_recurse_64),
    ("_vm_read", vm_read),
    ("_vm_remap", vm_remap),
    ("_mach_port_type", mach_port_type),
    ("_vm_deallocate", vm_deallocate),
    ("_vm_protect", vm_protect),
    ("_vm_map", vm_map),
    ("_task_swap_exception_ports", task_swap_exception_ports),
    ("_mach_msg", mach_msg),
    ("_mig_get_reply_port", mig_get_reply_port),
    ("_exception_raise", exception_raise),
    ("_exception_raise_state", exception_raise_state),
    ("_exception_raise_state_identity", exception_raise_state_identity),
    ("_mig_dealloc_reply_port", mig_dealloc_reply_port),
    ("_mig_put_reply_port", mig_put_reply_port),
    ("_task_threads", task_threads),
    ("_thread_suspend", thread_suspend),
    ("_thread_resume", thread_resume),
    ("_thread_get_state", thread_get_state),
    ("_thread_set_state", thread_set_state),
    ("_vm_read_overwrite", vm_read_overwrite),
    ("_NXGetLocalArchInfo", nx_local_arch_info),
    ("_host_page_size", host_page_size),
    ("_host_get_clock_service", host_get_clock_service),
    ("_clock_get_time", clock_get_time),
    ("_mach_error_string", mach_error_string),
    ("_mach_error", mach_error),
    ("_pthread_from_mach_thread_np", pthread_from_mach_thread),
    ("_task_info", task_info),
    ("_NXGetArchInfoFromCpuType", arch_info_from_cputype),
];

#[cfg(test)]
mod region_tests {
    use super::{cut_ranges, region_list, Region};

    #[test]
    fn changing_part_of_a_protected_range_keeps_the_rest() {
        let mut list = vec![(0x1000u32, 0x5000u32, 0u32), (0x8000, 0x9000, 1)];
        cut_ranges(&mut list, 0x2000, 0x3000, |r| (r.0, r.1), |r, s, e| (s, e, r.2));
        assert_eq!(list, vec![(0x1000, 0x2000, 0), (0x3000, 0x5000, 0), (0x8000, 0x9000, 1)]);
        cut_ranges(&mut list, 0x0, 0x8800, |r| (r.0, r.1), |r, s, e| (s, e, r.2));
        assert_eq!(list, vec![(0x8800, 0x9000, 1)]);
    }

    #[test]
    fn allocations_and_protections_split_regions() {
        let heap = Region { start: 0x1000_0000, end: 0x1010_0000, prot: 3, tag: 1, image: false };
        let text = Region { start: 0x4000, end: 0x8000, prot: 5, tag: 0, image: true };
        let data = Region { start: 0x8000, end: 0x9000, prot: 3, tag: 0, image: true };
        let list = region_list(&[heap, data, text], &[(0x1002_0000, 0x1003_0000)], &[(0x1004_0000, 0x1004_1000, 1)]);
        let spans: Vec<(u32, u32, u32, u32)> = list.iter().map(|r| (r.start, r.end, r.prot, r.tag)).collect();
        assert_eq!(
            spans,
            vec![
                (0x4000, 0x8000, 5, 0),
                (0x8000, 0x9000, 3, 0),
                (0x1000_0000, 0x1002_0000, 3, 1),
                (0x1002_0000, 0x1003_0000, 3, 0),
                (0x1003_0000, 0x1004_0000, 3, 1),
                (0x1004_0000, 0x1004_1000, 1, 1),
                (0x1004_1000, 0x1010_0000, 3, 1),
            ]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{MOVE_SEND, MOVE_SEND_ONCE};
    use crate::testbench::Bench;

    fn remap(b: &mut Bench, target: u32, at: u32, size: u32, flags: u32, src: u32, copy: u32) -> i32 {
        b.write(target, &at.to_le_bytes());
        let prot = b.alloc(8);
        b.call_u32("_vm_remap", &[0, target, size, 0, flags, 0, src, copy, prot, prot + 4, 1]) as i32
    }

    #[test]
    fn remapped_pages_mirror_a_ring_buffer_for_guest_and_host() {
        let mut b = Bench::new();
        let size = 4 * 4096;
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_vm_allocate", &[0, out, 2 * size, 1]), 0);
        let a = b.read_u32(out);
        assert_eq!(b.call_u32("_vm_deallocate", &[0, a + size, size]), 0);
        let target = b.alloc(4);
        assert_eq!(remap(&mut b, target, a + size, size, 0, a, 0), 0);
        assert_eq!(b.read_u32(target), a + size);
        let src: Vec<u8> = (1..=16).collect();
        let p = b.bytes(&src);
        b.call_u32("_memcpy", &[a + size - 8, p, 16]);
        assert_eq!(b.read(a, 8), (9..=16).collect::<Vec<u8>>());
        assert_eq!(b.read(a + 2 * size - 8, 8), src[..8]);
        let code = b.bytes(&[0x00, 0x10, 0x80, 0xE5, 0x1E, 0xFF, 0x2F, 0xE1]);
        b.m.call_guest(code, &[a + size + 0x20, 0x55]);
        assert_eq!(b.read_u32(a + 0x20), 0x55);
        assert_eq!(remap(&mut b, target, a, size, 0, a, 0), super::KERN_NO_SPACE);
        assert_eq!(remap(&mut b, target, a + size, size, super::VM_FLAGS_OVERWRITE, a, 0), 0);
        assert_eq!(b.read_u32(a + size + 0x20), 0x55);
        assert_eq!(b.call_u32("_vm_allocate", &[0, out, size, 1]), 0);
        let other = b.read_u32(out);
        b.write(other + 0x20, &7u32.to_le_bytes());
        assert_eq!(remap(&mut b, target, a, size, super::VM_FLAGS_OVERWRITE, other, 0), 0);
        assert_eq!(b.read_u32(a + 0x20), 7);
        assert_eq!(b.read_u32(a + size + 0x20), 0x55);
        b.write(a + 0x24, &8u32.to_le_bytes());
        assert_eq!(b.read_u32(other + 0x24), 8);
        assert_eq!(b.call_u32("_vm_deallocate", &[0, a, 2 * size]), 0);
        assert!(b.m.cpu.shared_pages().is_empty());
        assert_eq!(remap(&mut b, target, a + size, size, 0, other, 0), super::KERN_NO_SPACE);
        assert_eq!(b.call_u32("_vm_deallocate", &[0, other, size]), 0);
    }

    #[test]
    fn calendar_clock_service_reads_the_time() {
        let mut b = Bench::new();
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_host_get_clock_service", &[0x103, 1, out]), 0);
        let clock = b.read_u32(out);
        let ts = b.alloc(8);
        assert_eq!(b.call_u32("_clock_get_time", &[clock, ts]), 0);
        assert!(b.read_u32(ts) > 1_600_000_000);
        assert!(b.read_u32(ts + 4) < 1_000_000_000);
        assert_eq!(b.call_u32("_mach_port_deallocate", &[0, clock]), 0);
        assert_eq!(b.call_u32("_host_get_clock_service", &[0x103, 9, out]), 4);
    }

    fn port(b: &mut Bench) -> u32 {
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_mach_port_allocate", &[0, 1, out]), 0);
        b.read_u32(out)
    }

    fn send(b: &mut Bench, words: &[u32]) {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let msg = b.bytes(&bytes);
        assert_eq!(b.call_u32("_mach_msg", &[msg, 1, bytes.len() as u32, 0, 0, 0, 0]), 0);
    }

    fn receive(b: &mut Bench, from: u32) -> Vec<u32> {
        let buf = b.alloc(512);
        assert_eq!(b.call_u32("_mach_msg", &[buf, 0x102, 0, 512, from, 0, 0]), 0);
        let size = b.read_u32(buf + 4);
        (0..size / 4).map(|i| b.read_u32(buf + i * 4)).collect()
    }

    #[test]
    fn a_bad_access_goes_to_the_thread_exception_port_and_resumes_with_the_new_state() {
        let mut b = Bench::new();
        let handler = port(&mut b);
        let me = b.call_u32("_mach_thread_self", &[]);
        assert_eq!(b.call_u32("_thread_set_exception_ports", &[me, 2, handler, 1, 1]), 0);
        b.m.cpu.set_reg(4, 0x44);
        assert!(super::raise_bad_access(&mut b.m, true, 0x5008, "fault"));
        let req = receive(&mut b, handler);
        assert_eq!((req[3], req[5], req[7]), (handler, 2401, me));
        assert_eq!(&req[15..19], &[1, 2, 1, 0x5008]);
        let reply = req[2];
        let info = b.alloc(12);
        let count = b.bytes(&3u32.to_le_bytes());
        assert_eq!(b.call_u32("_thread_get_state", &[me, 3, info, count]), 0);
        assert_eq!((b.read_u32(info), b.read_u32(info + 4), b.read_u32(info + 8)), (4, 0x807, 0x5008));
        let regs = b.alloc(68);
        let count = b.bytes(&17u32.to_le_bytes());
        assert_eq!(b.call_u32("_thread_get_state", &[me, 1, regs, count]), 0);
        assert_eq!(b.read_u32(regs + 16), 0x44);
        b.write(regs + 60, &0x9000u32.to_le_bytes());
        assert_eq!(b.call_u32("_thread_set_state", &[me, 1, regs, 17]), 0);
        send(&mut b, &[0x12, 36, reply, 0, 0, 2501, 0, 0x100, 0]);
        super::await_exception_reply(&mut b.m);
        assert_eq!((b.m.cpu.pc(), b.m.cpu.reg(4)), (0x9000, 0x44));
        assert!(b.m.fw.libc.mach.faults.is_empty());
        assert!(!b.m.fw.libc.mach.queues.contains_key(&reply));
    }

    #[test]
    fn exception_raise_sends_mig_requests_and_reads_replies() {
        let mut b = Bench::new();
        let handler = port(&mut b);
        let reply = b.call_u32("_mig_get_reply_port", &[]);
        send(&mut b, &[0x12, 36, reply, 0, 0, 2501, 0, 0x100, 5]);
        let code = b.bytes(&[1, 0, 0, 0, 0x20, 0, 0, 0]);
        assert_eq!(b.call_u32("_exception_raise", &[handler, 0x103, 0x104, 1, code, 2]), 5);
        let req = receive(&mut b, handler);
        assert_eq!(req[0] & 0x8000_0000, 0x8000_0000);
        assert_eq!((req[2], req[3], req[5]), (reply, handler, 2401));
        assert_eq!(req[0] & 0x1f1f, MOVE_SEND_ONCE | (MOVE_SEND << 8));
        assert_eq!(req[6], 2);
        assert_eq!((req[7], req[10]), (0x103, 0x104));
        assert_eq!(&req[15..19], &[1, 2, 1, 0x20]);
        assert_eq!(req.len(), 19);

        send(&mut b, &[0x12, 56, reply, 0, 0, 2502, 0, 0x100, 0, 9, 3, 7, 8, 9]);
        let flavor = b.bytes(&1u32.to_le_bytes());
        let old = b.bytes(&[0xaa; 8]);
        let new_state = b.alloc(16);
        let new_count = b.bytes(&4u32.to_le_bytes());
        assert_eq!(b.call_u32("_exception_raise_state", &[handler, 1, code, 1, flavor, old, 2, new_state, new_count]), 0);
        assert_eq!(b.read_u32(flavor), 9);
        assert_eq!(b.read_u32(new_count), 3);
        assert_eq!((b.read_u32(new_state), b.read_u32(new_state + 8)), (7, 9));
        let req = receive(&mut b, handler);
        assert_eq!(req[0] & 0x8000_0000, 0);
        assert_eq!(req[5], 2402);
        assert_eq!(&req[8..14], &[1, 1, 1, 1, 2, 0xaaaa_aaaa]);

        send(&mut b, &[0x12, 36, reply, 0, 0, 2503, 0, 0x100, 0x10]);
        b.write(new_count, &4u32.to_le_bytes());
        assert_eq!(b.call_u32("_exception_raise_state_identity", &[handler, 0x103, 0x104, 1, code, 2, flavor, old, 2, new_state, new_count]), 0x10);
        let req = receive(&mut b, handler);
        assert_eq!((req[5], req[7], req[10]), (2403, 0x103, 0x104));
        send(&mut b, &[0x12, 36, reply, 0, 0, 9999, 0, 0x100, 0]);
        assert_eq!(b.call_u32("_exception_raise", &[handler, 0x103, 0x104, 1, code, 2]) as i32, -301);
        assert_eq!(b.call_u32("_exception_raise", &[0xdead, 0x103, 0x104, 1, code, 2]) as i32, 0x1000_0003);
    }
}

fn nx_local_arch_info(m: &mut Machine) {
    if m.fw.libc.extra2.arch_info == 0 {
        let name = m.alloc_static_cstr("armv7");
        let desc = m.alloc_static_cstr("arm v7");
        let p = m.alloc_static(20);
        for (i, w) in [name, 12, 9, 1, desc].iter().enumerate() {
            m.mem_mut().write_u32(p + i as u32 * 4, *w);
        }
        m.fw.libc.extra2.arch_info = p;
    }
    let r = m.fw.libc.extra2.arch_info;
    m.ret_u32(r);
}

pub(crate) fn is_queue(m: &Machine, name: u32) -> bool {
    m.fw.libc.mach.queues.contains_key(&name)
}

pub(crate) const SYSTEM_CLOCK_PORT: u32 = 0x203;
pub(crate) const CALENDAR_CLOCK_PORT: u32 = 0x207;

fn host_get_clock_service(m: &mut Machine) {
    let (_host, id, out): (u32, i32, GuestPtr) = m.args();
    let port = match id {
        0 | 2 => SYSTEM_CLOCK_PORT,
        1 => CALENDAR_CLOCK_PORT,
        _ => {
            m.ret_i32(KERN_INVALID_ARGUMENT);
            return;
        }
    };
    if out != 0 {
        m.mem_mut().write_u32(out, port);
    }
    m.ret_i32(KERN_SUCCESS);
}

fn clock_get_time(m: &mut Machine) {
    let (clock, out): (u32, GuestPtr) = m.args();
    let secs = match clock {
        SYSTEM_CLOCK_PORT => m.now_seconds(),
        CALENDAR_CLOCK_PORT => crate::clock::unix_now(),
        _ => {
            m.ret_i32(KERN_INVALID_ARGUMENT);
            return;
        }
    };
    if out != 0 {
        let whole = secs.floor();
        m.mem_mut().write_u32(out, whole as u32);
        m.mem_mut().write_u32(out + 4, ((secs - whole) * 1e9) as u32);
    }
    m.ret_i32(KERN_SUCCESS);
}

fn host_page_size(m: &mut Machine) {
    let (_host, out): (u32, GuestPtr) = m.args();
    m.mem_mut().write_u32(out, 4096);
    m.ret_i32(0);
}

fn mach_error_string(m: &mut Machine) {
    let (code,): (i32,) = m.args();
    let p = m.alloc_static_cstr(error_text(code));
    m.ret_u32(p);
}

fn mach_error(m: &mut Machine) {
    let (s, code): (GuestPtr, i32) = m.args();
    let prefix = if s == 0 { String::new() } else { m.mem().cstr(s) };
    let line = format!("{prefix} {} ({code:x})\n", error_text(code));
    super::write_stderr(line.as_bytes());
}

fn error_text(code: i32) -> &'static str {
    match code {
        0 => "(os/kern) successful",
        1 => "(os/kern) invalid address",
        2 => "(os/kern) protection failure",
        3 => "(os/kern) no space available",
        4 => "(os/kern) invalid argument",
        5 => "(os/kern) failure",
        14 => "(os/kern) object terminated",
        15 => "(os/kern) invalid name",
        16 => "(os/kern) invalid task",
        17 => "(os/kern) invalid right",
        46 => "(os/kern) not supported",
        49 => "(os/kern) operation timed out",
        _ => "unknown error code",
    }
}

fn pthread_from_mach_thread(m: &mut Machine) {
    let (port,): (u32,) = m.args();
    let tid = m.fw.libc.sync.thread_ports.iter().find(|(_, p)| **p == port).map(|(t, _)| *t);
    let r = match tid {
        Some(t) => super::pthread::handle_for(m, t),
        None => 0,
    };
    m.ret_u32(r);
}

fn task_info(m: &mut Machine) {
    let (_task, flavor, info, count): (u32, u32, GuestPtr, GuestPtr) = m.args();
    let resident = (m.heap.used_bytes() as u64).max(8 << 20);
    let virt = 256u64 << 20;
    let cpu = m.now_seconds();
    let (secs, usecs) = (cpu.floor() as u32, ((cpu - cpu.floor()) * 1e6) as u32);
    let words: Vec<u32> = match flavor {
        4 => vec![0, virt as u32, resident as u32, secs, usecs, 0, 0, 1],
        18 => vec![0, virt as u32, (virt >> 32) as u32, resident as u32, (resident >> 32) as u32, secs, usecs, 0, 0, 1],
        20 => vec![virt as u32, (virt >> 32) as u32, resident as u32, (resident >> 32) as u32, resident as u32, (resident >> 32) as u32, secs, usecs, 0, 0, 1, 0],
        17 => {
            let p = super::system::all_image_infos(m);
            vec![p, 0, super::system::ALL_IMAGE_INFOS_SIZE, 0, 0]
        }
        _ => m.crash(&format!("task_info flavor {flavor} is not implemented yet")),
    };
    let avail = m.mem().read_u32(count) as usize;
    if avail < words.len() {
        m.ret_i32(4);
        return;
    }
    for (i, w) in words.iter().enumerate() {
        m.mem_mut().write_u32(info + i as u32 * 4, *w);
    }
    m.mem_mut().write_u32(count, words.len() as u32);
    m.ret_i32(0);
}

fn ndr_record(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(8);
    m.mem_mut().write_bytes(p, &[0, 0, 0, 0, 1, 0, 0, 0]);
    p
}

fn arch_info_from_cputype(m: &mut Machine) {
    let (ty, sub): (u32, u32) = m.args();
    let (name, desc, sub) = match (ty, sub) {
        (12, 9) => ("armv7", "arm v7", 9),
        (12, 11) => ("armv7s", "arm v7s", 11),
        (12, 6) => ("armv6", "arm v6", 6),
        (12, _) => ("arm", "ARM", 0),
        _ => {
            m.ret_u32(0);
            return;
        }
    };
    if let Some(p) = m.fw.libc.extra3.arch_infos.get(&(ty, sub)) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    let n = m.alloc_static_cstr(name);
    let d = m.alloc_static_cstr(desc);
    let p = m.alloc_static(20);
    for (i, w) in [n, 12, sub, 1, d].iter().enumerate() {
        m.mem_mut().write_u32(p + i as u32 * 4, *w);
    }
    m.fw.libc.extra3.arch_infos.insert((ty, sub), p);
    m.ret_u32(p);
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_NDR_record", ndr_record),
    ("_vm_page_size", vm_page_size),
    ("_vm_page_mask", vm_page_mask),
];

fn vm_page_size(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, 4096);
    p
}

fn vm_page_mask(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, 4095);
    p
}
