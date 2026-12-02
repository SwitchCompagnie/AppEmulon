use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

const KERN_SUCCESS: i32 = 0;
const KERN_INVALID_ADDRESS: i32 = 1;
const KERN_INVALID_ARGUMENT: i32 = 4;
const KERN_INVALID_NAME: i32 = 15;
const MACH_SEND_MSG: u32 = 1;
const MACH_RCV_MSG: u32 = 2;
const MACH_RCV_TIMEOUT: u32 = 0x100;
const MACH_SEND_INVALID_DEST: i32 = 0x1000_0003;
const MACH_RCV_TIMED_OUT: i32 = 0x1000_4003;
const MACH_RCV_TOO_LARGE: i32 = 0x1000_4004;
const MACH_RCV_INVALID_NAME: i32 = 0x1000_4002;
const ARM_THREAD_STATE: u32 = 1;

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

fn region_at(m: &Machine, addr: GuestPtr) -> Option<(GuestPtr, u32, u32)> {
    if let Some(s) = m.dyld.image.segments.iter().find(|s| s.vmsize > 0 && (s.vmaddr..s.vmaddr + s.vmsize).contains(&(addr as u64))) {
        return Some((s.vmaddr as GuestPtr, s.vmsize as u32, s.prot));
    }
    if let Some((start, (_, len))) = m.fw.libc.mach.vm_regions.iter().find(|(start, (_, len))| addr >= **start && addr < **start + *len) {
        return Some((*start, *len, 3));
    }
    let page = addr & !(PAGE - 1);
    m.mem().is_valid(page, PAGE).then_some((page, PAGE, 3))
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
    let Some((start, len, prot)) = region_at(m, addr) else {
        m.ret_i32(KERN_INVALID_ADDRESS);
        return;
    };
    let mut v = vec![prot, 7, 1, 0, 0, 0, 0, 0];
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
    if flags & 1 == 0 {
        m.crash("vm_allocate at a fixed address (without VM_FLAGS_ANYWHERE) is not implemented");
    }
    let p = vm_reserve(m, size);
    m.mem_mut().write_u32(addr, p);
    m.ret_i32(KERN_SUCCESS);
}

fn vm_deallocate(m: &mut Machine) {
    let (_task, addr, _size): (u32, GuestPtr, u32) = m.args();
    if let Some((raw, len)) = m.fw.libc.mach.vm_regions.remove(&addr) {
        let n = m.heap.capacity_of(raw).unwrap_or(len);
        restore_protection(m, raw, n);
        m.heap.free(raw);
    } else if m.heap.is_live(addr) {
        let n = m.heap.capacity_of(addr).unwrap_or(0);
        restore_protection(m, addr, n);
        m.heap.free(addr);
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

pub fn set_protection(m: &mut Machine, addr: GuestPtr, size: u32, prot: u32) {
    let start = addr & !0xfff;
    let end = addr.saturating_add(size).saturating_add(0xfff) & !0xfff;
    if !m.cpu.protect(start, end - start, prot) {
        m.crash(&format!("changing the protection of {start:#x}..{end:#x} to {prot} failed in the CPU emulator"));
    }
    m.fw.libc.mach.applied.retain(|(s, e, _)| *s < start || *e > end);
    if prot & 7 == 7 {
        m.fw.libc.mach.protected.retain(|(s, e)| *s < start || *e > end);
    } else {
        m.fw.libc.mach.protected.push((start, end));
        m.fw.libc.mach.applied.push((start, end, prot));
    }
    sync_heap_protection(m);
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
    if flags & 1 == 0 {
        m.crash("vm_map at a fixed address (without VM_FLAGS_ANYWHERE) is not implemented");
    }
    let p = vm_reserve(m, size);
    m.mem_mut().write_u32(addr, p);
    m.ret_i32(KERN_SUCCESS);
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
        let data = q.pop_front().unwrap_or_default();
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
        let until = Duration::try_from_secs_f64(deadline - now).ok().and_then(|d| std::time::Instant::now().checked_add(d));
        let ports: Vec<u32> = match m.fw.libc.mach.sets.get(&rcv_name) {
            Some(members) => members.clone(),
            None => vec![rcv_name],
        };
        let ready = move |m: &Machine| m.now_seconds() >= deadline || ports.iter().any(|p| m.fw.libc.mach.queues.get(p).is_some_and(|q| !q.is_empty()));
        thread::wait_until_deadline(m, "mach_msg", ready, until);
        mach_msg(m);
        return;
    }
    let pc = m.cpu.pc();
    m.cpu.set_pc_with_thumb(pc - 4);
    thread::block_current_for(m, Duration::from_millis(5));
}

fn mig_get_reply_port(m: &mut Machine) {
    let tid = thread::current_id(m);
    let p = match m.fw.libc.mach.reply_ports.get(&tid) {
        Some(p) => *p,
        None => {
            let p = allocate_port(m);
            m.fw.libc.mach.reply_ports.insert(tid, p);
            p
        }
    };
    m.ret_u32(p);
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

fn thread_get_state(m: &mut Machine) {
    let (port, flavor, out, count): (u32, u32, GuestPtr, GuestPtr) = m.args();
    if flavor != ARM_THREAD_STATE {
        m.crash(&format!("thread_get_state flavor {flavor} is not implemented (only ARM_THREAD_STATE)"));
    }
    let Some(tid) = tid_of_port(m, port) else {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    };
    let cap = m.mem().read_u32(count);
    if cap < 17 {
        m.ret_i32(KERN_INVALID_ARGUMENT);
        return;
    }
    let st = if tid == thread::current_id(m) {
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
    let (port, flavor): (u32, u32) = m.args();
    m.crash(&format!("thread_set_state(port {port:#x}, flavor {flavor}) is not implemented"));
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
    ("_mach_port_type", mach_port_type),
    ("_vm_deallocate", vm_deallocate),
    ("_vm_protect", vm_protect),
    ("_vm_map", vm_map),
    ("_task_swap_exception_ports", task_swap_exception_ports),
    ("_mach_msg", mach_msg),
    ("_mig_get_reply_port", mig_get_reply_port),
    ("_mig_dealloc_reply_port", mig_dealloc_reply_port),
    ("_mig_put_reply_port", mig_put_reply_port),
    ("_task_threads", task_threads),
    ("_thread_suspend", thread_suspend),
    ("_thread_resume", thread_resume),
    ("_thread_get_state", thread_get_state),
    ("_thread_set_state", thread_set_state),
    ("_vm_read_overwrite", vm_read_overwrite),
];
