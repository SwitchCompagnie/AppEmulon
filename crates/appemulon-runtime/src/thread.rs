use crate::dyld::host_fn_trampoline;
use crate::objc::{self, Id};
use crate::{Machine, STACK_REGION_BASE, STACK_REGION_END, THREAD_STACK_SIZE};
use appemulon_cpu::{CpuState, GuestPtr, RunExit};
use std::time::{Duration, Instant};

const SLICE_US: u64 = 4000;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct GuestThread {
    pub id: u32,
    pub state: CpuState,
    pub stack: GuestPtr,
    #[serde(with = "crate::savestate::opt_moment")]
    pub wake_at: Option<Instant>,
    pub finished: bool,
    pub exit_value: u32,
    pub nsthread: Id,
    pub pools: Vec<Vec<Id>>,
    pub sjlj_head: GuestPtr,
    pub detached: bool,
    pub joiners: Vec<u32>,
    pub stack_size: u32,
    pub own_stack: bool,
    pub suspended: u32,
    pub gl_context: u32,
    pub gl_api: u32,
    pub errno: u32,
    pub caught: Vec<crate::libc::Caught>,
    pub unwinding: GuestPtr,
    pub started: bool,
}

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Threads {
    pub list: Vec<GuestThread>,
    pub current: Option<usize>,
    pub next_id: u32,
    pub yield_requested: bool,
    pub start_pending: bool,
    free_stacks: Vec<(GuestPtr, u32)>,
    stack_bump: GuestPtr,
    pub exit_trampoline: GuestPtr,
    pub main_nsthread: Id,
    pub main_state: Option<appemulon_cpu::CpuState>,
    pub main_suspended: u32,
}

fn thread_exit(m: &mut Machine) {
    let v = m.cpu.reg(0);
    finish_current(m, v);
}

pub fn finish_current(m: &mut Machine, v: u32) {
    let Some(idx) = m.threads.current else {
        crate::libc::exit_process(m, v as i32);
    };
    let t = &mut m.threads.list[idx];
    t.finished = true;
    t.exit_value = v;
    m.threads.yield_requested = true;
}

fn alloc_stack(m: &mut Machine, size: u32) -> GuestPtr {
    if let Some(i) = m.threads.free_stacks.iter().position(|(_, s)| *s == size) {
        return m.threads.free_stacks.swap_remove(i).0;
    }
    if m.threads.stack_bump == 0 {
        m.threads.stack_bump = STACK_REGION_BASE;
    }
    let s = m.threads.stack_bump;
    if s as u64 + size as u64 > (STACK_REGION_END - crate::MAIN_STACK_SIZE) as u64 {
        m.crash("out of guest thread stacks");
    }
    m.threads.stack_bump += size;
    s
}

pub fn spawn(m: &mut Machine, entry: GuestPtr, args: &[u32], nsthread: Id) -> u32 {
    spawn_with_stack(m, entry, args, nsthread, None, THREAD_STACK_SIZE)
}

pub fn spawn_with_stack(m: &mut Machine, entry: GuestPtr, args: &[u32], nsthread: Id, custom: Option<(GuestPtr, u32)>, size: u32) -> u32 {
    if m.threads.exit_trampoline == 0 {
        m.threads.exit_trampoline = host_fn_trampoline(m, "<thread exit>", thread_exit);
    }
    let (stack, stack_size, own_stack) = match custom {
        Some((base, size)) => (base, size, true),
        None => {
            let size = size.max(THREAD_STACK_SIZE).div_ceil(0x1000) * 0x1000;
            (alloc_stack(m, size), size, false)
        }
    };
    let mut state = m.cpu.save();
    state.regs = [0; 16];
    for (i, a) in args.iter().enumerate().take(4) {
        state.regs[i] = *a;
    }
    state.regs[13] = (stack + stack_size - 64) & !15;
    state.regs[14] = m.threads.exit_trampoline;
    state.regs[15] = entry & !1;
    state.cpsr = if entry & 1 != 0 {
        state.cpsr | appemulon_cpu::CPSR_THUMB
    } else {
        state.cpsr & !appemulon_cpu::CPSR_THUMB
    };
    m.threads.next_id += 1;
    let id = m.threads.next_id;
    m.threads.list.push(GuestThread {
        id,
        state,
        stack,
        wake_at: None,
        finished: false,
        exit_value: 0,
        nsthread,
        pools: vec![Vec::new()],
        sjlj_head: 0,
        detached: false,
        joiners: Vec::new(),
        stack_size,
        own_stack,
        suspended: 0,
        gl_context: 0,
        gl_api: 0,
        errno: 0,
        caught: Vec::new(),
        unwinding: 0,
        started: false,
    });
    m.threads.start_pending = true;
    if m.threads.current.is_some() {
        block_current_for(m, Duration::ZERO);
    }
    id
}

pub fn stack_extent(m: &Machine) -> GuestPtr {
    m.threads.stack_bump
}

pub fn stack_bounds(m: &Machine, tid: u32) -> Option<(GuestPtr, u32)> {
    if tid == 0 {
        return Some((crate::STACK_REGION_END - 0x1000, crate::MAIN_STACK_SIZE));
    }
    m.threads.list.iter().find(|t| t.id == tid).map(|t| (t.stack + t.stack_size, t.stack_size))
}

pub fn current_id(m: &Machine) -> u32 {
    match m.threads.current {
        Some(i) => m.threads.list[i].id,
        None => 0,
    }
}

pub fn tid_of_nsthread(m: &Machine, ns: Id) -> Option<u32> {
    m.threads.list.iter().find(|t| t.nsthread == ns && !t.finished).map(|t| t.id)
}

pub fn main_nsthread(m: &Machine) -> Id {
    m.threads.main_nsthread
}

pub fn current_nsthread(m: &Machine) -> Id {
    match m.threads.current {
        Some(i) => m.threads.list[i].nsthread,
        None => m.threads.main_nsthread,
    }
}

pub fn is_main(m: &Machine) -> bool {
    m.threads.current.is_none()
}

pub fn block_current_for(m: &mut Machine, d: Duration) -> bool {
    if !m.guest_levels.is_empty() {
        return false;
    }
    match m.threads.current {
        Some(idx) => {
            m.threads.list[idx].wake_at = Some(Instant::now() + d);
            m.threads.yield_requested = true;
            true
        }
        None => false,
    }
}

pub fn restore_svc_args(m: &mut Machine) {
    let args = m.svc_args;
    for (i, v) in args.iter().enumerate() {
        m.cpu.set_reg(i, *v);
    }
}

pub fn yield_now(m: &mut Machine) {
    if !block_current_for(m, Duration::ZERO) {
        m.yield_main();
    }
}

fn swap_thread_context(m: &mut Machine, idx: usize, entering: bool) {
    let cell = crate::libc::sjlj_cell(m);
    let cur = m.mem().read_u32(cell);
    let errno_cell = crate::libc::errno_ptr(m);
    let cur_errno = m.mem().read_u32(errno_cell);
    let t = &mut m.threads.list[idx];
    let saved_errno = std::mem::replace(&mut t.errno, cur_errno);
    std::mem::swap(&mut m.fw.libc.caught, &mut t.caught);
    std::mem::swap(&mut m.fw.libc.unwinding, &mut t.unwinding);
    std::mem::swap(&mut m.objc.pools, &mut t.pools);
    let saved = std::mem::replace(&mut t.sjlj_head, cur);
    std::mem::swap(&mut m.fw.gles.current_context, &mut t.gl_context);
    std::mem::swap(&mut m.fw.gles.api, &mut t.gl_api);
    let tid = t.id;
    m.mem_mut().write_u32(cell, saved);
    m.mem_mut().write_u32(errno_cell, saved_errno);
    let self_cell = crate::libc::self_cell(m);
    let h = crate::libc::pthread::handle_for(m, if entering { tid } else { 0 });
    m.mem_mut().write_u32(self_cell, h);
    if !m.fw.libc.pthread.keys.is_empty() {
        crate::libc::pthread::install_thread_register(m, if entering { tid } else { 0 });
    }
}

fn run_slice(m: &mut Machine, idx: usize) {
    let started = Instant::now();
    let main_state = m.cpu.save();
    m.threads.main_state = Some(main_state.clone());
    let main_levels = std::mem::take(&mut m.guest_levels);
    let st = m.threads.list[idx].state.clone();
    m.cpu.restore(&st);
    swap_thread_context(m, idx, true);
    m.threads.current = Some(idx);
    m.threads.list[idx].started = true;
    m.threads.yield_requested = false;
    let deadline = Instant::now() + Duration::from_micros(SLICE_US);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        crate::libc::signals::deliver_pending(m);
        let exit = m.cpu.run_for(left.as_micros().max(1) as u64);
        match crate::libc::fast::finish_preempted(m, exit) {
            RunExit::Svc(0) => m.crash("thread returned through the host return trampoline"),
            RunExit::Svc(n) => {
                m.dispatch_svc_pub(n);
                if m.threads.yield_requested {
                    break;
                }
            }
            RunExit::Timeout => break,
            RunExit::Fault(msg) => {
                if !crate::libc::extra3::deliver_fault(m) {
                    m.crash(&msg);
                }
            }
        }
    }
    m.threads.list[idx].state = m.cpu.save();
    swap_thread_context(m, idx, false);
    m.threads.current = None;
    m.threads.yield_requested = false;
    m.cpu.restore(&main_state);
    m.guest_levels = main_levels;
    m.stats.thread_time += started.elapsed().as_secs_f64();
    if m.threads.list[idx].finished {
        let t = &m.threads.list[idx];
        let ns = t.nsthread;
        let stack = t.stack;
        let stack_size = t.stack_size;
        let joiners = t.joiners.clone();
        let detached = t.detached;
        let own = t.own_stack;
        if !own {
            m.threads.free_stacks.push((stack, stack_size));
        }
        for j in joiners {
            if let Some(w) = m.threads.list.iter_mut().find(|x| x.id == j) {
                w.wake_at = None;
            }
        }
        if detached || ns != 0 {
            m.threads.list.remove(idx);
        }
        if ns != 0 {
            objc::release(m, ns);
            m.cpu.restore(&main_state);
        }
    }
}

pub fn run_ready_threads(m: &mut Machine) -> bool {
    if m.threads.current.is_some() {
        return false;
    }
    m.keep_host_alive();
    let mut ran = false;
    m.threads.start_pending = false;
    let now = Instant::now();
    let mut ready: Vec<(bool, u32)> = m
        .threads
        .list
        .iter()
        .filter(|t| !t.finished && t.suspended == 0 && t.wake_at.is_none_or(|w| w <= now))
        .map(|t| (t.started, t.id))
        .collect();
    ready.sort_by_key(|(started, _)| *started);
    let ids: Vec<u32> = ready.into_iter().map(|(_, id)| id).collect();
    for id in ids {
        if let Some(idx) = m.threads.list.iter().position(|t| t.id == id) {
            m.threads.list[idx].wake_at = None;
            run_slice(m, idx);
            ran = true;
        }
    }
    while m.threads.main_suspended > 0 {
        if !m.threads.list.iter().any(|t| !t.finished && t.suspended == 0) {
            m.crash("deadlock: the main thread is suspended and no other thread can run to resume it");
        }
        let now = Instant::now();
        let ids: Vec<u32> = m.threads.list.iter().filter(|t| !t.finished && t.suspended == 0 && t.wake_at.is_none_or(|w| w <= now)).map(|t| t.id).collect();
        for id in ids {
            if let Some(idx) = m.threads.list.iter().position(|t| t.id == id) {
                m.threads.list[idx].wake_at = None;
                run_slice(m, idx);
            }
        }
        m.keep_host_alive();
        if m.threads.main_suspended > 0 {
            let pause = next_wake(m).map(|w| w.saturating_duration_since(Instant::now())).unwrap_or(Duration::from_millis(1));
            std::thread::sleep(pause.min(Duration::from_millis(1)));
        }
    }
    ran
}

pub fn next_wake(m: &Machine) -> Option<Instant> {
    m.threads
        .list
        .iter()
        .filter(|t| !t.finished && t.suspended == 0)
        .map(|t| t.wake_at.unwrap_or_else(Instant::now))
        .min()
}


pub fn wait_until(m: &mut Machine, what: &str, ready: impl Fn(&Machine) -> bool) -> bool {
    wait_until_deadline(m, what, ready, None)
}

pub fn wait_until_deadline(m: &mut Machine, what: &str, ready: impl Fn(&Machine) -> bool, deadline: Option<Instant>) -> bool {
    if ready(m) {
        return true;
    }
    if is_main(m) {
        loop {
            crate::foundation::ops::pump_background(m);
            if ready(m) {
                return true;
            }
            if !m.threads.list.iter().any(|t| !t.finished) {
                match deadline {
                    Some(d) => {
                        crate::foundation::runloop::wait_host(m, d.saturating_duration_since(Instant::now()));
                        continue;
                    }
                    None => m.crash(&format!("deadlock: the main thread waits on {what} and no other thread can run")),
                }
            }
            run_ready_threads(m);
            if ready(m) {
                return true;
            }
            let pause = next_wake(m).map(|w| w.saturating_duration_since(Instant::now())).unwrap_or(Duration::from_millis(1));
            std::thread::sleep(pause.min(Duration::from_millis(1)));
        }
    }
    let pc = m.cpu.pc();
    m.cpu.set_pc_with_thumb(pc - 4);
    if !block_current_for(m, Duration::from_millis(1)) {
        m.cpu.set_pc_with_thumb(pc);
        m.crash(&format!("cannot block on {what} from a nested guest call on a secondary thread"));
    }
    restore_svc_args(m);
    false
}
