mod memory;

pub use memory::{BytesMut, GuestPtr, Memory, Window, PAGE_SHIFT, PAGE_SIZE};

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use thiserror::Error;
use unicorn_engine::unicorn_const::{uc_error, Arch, HookType, MemType, Mode, Prot};
use unicorn_engine::{ArmCpuModel, RegisterARM, Unicorn};

pub const GUEST_MEMORY_SIZE: usize = 0x4000_0000;
pub const NULL_PAGE_SIZE: u32 = 0x1000;
const MAP_CHUNK: u64 = 0x100_0000;
pub const CPSR_THUMB: u32 = 1 << 5;

#[derive(Debug, Error)]
pub enum CpuError {
    #[error("unicorn: {0:?}")]
    Unicorn(uc_error),
}

impl From<uc_error> for CpuError {
    fn from(e: uc_error) -> Self {
        Self::Unicorn(e)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunExit {
    Svc(u32),
    Timeout,
    Fault(String),
}

const GPRS: [RegisterARM; 16] = [
    RegisterARM::R0,
    RegisterARM::R1,
    RegisterARM::R2,
    RegisterARM::R3,
    RegisterARM::R4,
    RegisterARM::R5,
    RegisterARM::R6,
    RegisterARM::R7,
    RegisterARM::R8,
    RegisterARM::R9,
    RegisterARM::R10,
    RegisterARM::R11,
    RegisterARM::R12,
    RegisterARM::SP,
    RegisterARM::LR,
    RegisterARM::PC,
];

const STATE_REGS: usize = 50;

const STATE_IDS: [i32; STATE_REGS] = {
    let mut ids = [0i32; STATE_REGS];
    let mut i = 0;
    while i < 15 {
        ids[i] = GPRS[i] as i32;
        i += 1;
    }
    ids[15] = RegisterARM::CPSR as i32;
    ids[16] = RegisterARM::PC as i32;
    ids[17] = RegisterARM::FPSCR as i32;
    let mut j = 0;
    while j < 32 {
        ids[18 + j] = RegisterARM::D0 as i32 + j as i32;
        j += 1;
    }
    ids
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CpuState {
    pub regs: [u32; 16],
    pub cpsr: u32,
    pub fpscr: u32,
    pub d: [u64; 32],
}

struct Handle(*mut unicorn_engine_sys::uc_engine);

unsafe impl Send for Handle {}

#[derive(Default)]
struct WatchState {
    deadline: Option<Instant>,
    tick: Option<Duration>,
    next_tick: Option<Instant>,
    untimed: bool,
    fired: bool,
    shutdown: bool,
    parked: bool,
}

struct Watchdog {
    shared: Arc<(Mutex<WatchState>, Condvar)>,
    tick_due: Arc<AtomicBool>,
    ticking: bool,
    thread: Option<std::thread::JoinHandle<()>>,
}

const WATCHDOG_IDLE_POLL: Duration = Duration::from_millis(2);
const WATCHDOG_IDLE_ROUNDS: u32 = 50;

impl Watchdog {
    fn new(handle: Handle) -> Self {
        let shared = Arc::new((Mutex::new(WatchState::default()), Condvar::new()));
        let tick_due = Arc::new(AtomicBool::new(false));
        let s2 = shared.clone();
        let due = tick_due.clone();
        let thread = std::thread::spawn(move || {
            let handle = handle;
            let (lock, cv) = &*s2;
            let mut idle_rounds = 0u32;
            loop {
                let mut st = lock.lock().expect("watchdog lock");
                if st.shutdown {
                    return;
                }
                let now = Instant::now();
                if let (Some(period), Some(at)) = (st.tick, st.next_tick) {
                    if now >= at {
                        st.next_tick = Some(now + period);
                        due.store(true, Ordering::Release);
                        if st.untimed {
                            st.fired = true;
                            unsafe {
                                unicorn_engine_sys::uc_emu_stop(handle.0);
                            }
                        }
                    }
                }
                let pause = match st.deadline {
                    None if idle_rounds >= WATCHDOG_IDLE_ROUNDS && st.tick.is_none() => {
                        st.parked = true;
                        while st.parked && !st.shutdown {
                            st = cv.wait(st).expect("watchdog wait");
                        }
                        idle_rounds = 0;
                        continue;
                    }
                    None => {
                        idle_rounds += 1;
                        WATCHDOG_IDLE_POLL
                    }
                    Some(d) => {
                        idle_rounds = 0;
                        if now >= d {
                            st.deadline = None;
                            st.fired = true;
                            unsafe {
                                unicorn_engine_sys::uc_emu_stop(handle.0);
                            }
                            continue;
                        }
                        d - now
                    }
                };
                let pause = match st.next_tick {
                    Some(t) => pause.min(t.saturating_duration_since(now)),
                    None => pause,
                };
                drop(st);
                std::thread::sleep(pause);
            }
        });
        Watchdog { shared, tick_due, ticking: false, thread: Some(thread) }
    }

    fn unpark(st: &mut WatchState, cv: &Condvar) {
        if st.parked {
            st.parked = false;
            cv.notify_one();
        }
    }

    fn set_tick(&mut self, period: Option<Duration>) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.tick = period;
        st.next_tick = period.map(|p| Instant::now() + p);
        self.ticking = period.is_some();
        Self::unpark(&mut st, cv);
    }

    fn arm(&self, d: Duration) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.fired = false;
        st.deadline = Some(Instant::now() + d);
        Self::unpark(&mut st, cv);
    }

    fn disarm(&self) -> bool {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.deadline = None;
        std::mem::replace(&mut st.fired, false)
    }

    fn begin_untimed(&self) {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.fired = false;
        st.untimed = true;
    }

    fn end_untimed(&self) -> bool {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.untimed = false;
        std::mem::replace(&mut st.fired, false)
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        {
            let (lock, cv) = &*self.shared;
            let mut st = lock.lock().expect("watchdog lock");
            st.shutdown = true;
            st.parked = false;
            cv.notify_one();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub struct Cpu {
    watchdog: Watchdog,
    uc: Unicorn<'static, ()>,
    mem: Memory,
    svc: Rc<Cell<Option<u32>>>,
    bad_access: Rc<Cell<Option<(bool, u64, usize)>>>,
    last_fault: Cell<Option<(bool, u64)>>,
    profile: Option<Rc<std::cell::RefCell<std::collections::HashMap<u32, u64>>>>,
}

impl Cpu {
    pub fn enable_profile(&mut self) -> Result<(), CpuError> {
        let hist: Rc<std::cell::RefCell<std::collections::HashMap<u32, u64>>> = Rc::default();
        let h = hist.clone();
        self.uc.add_block_hook(1, 0, move |_uc, addr, size| {
            *h.borrow_mut().entry(addr as u32).or_insert(0) += size as u64;
        })?;
        self.profile = Some(hist);
        Ok(())
    }

    pub fn profile_top(&self, n: usize) -> Vec<(u32, u64)> {
        let Some(p) = &self.profile else { return Vec::new() };
        let mut v: Vec<(u32, u64)> = p.borrow().iter().map(|(a, c)| (*a, *c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.truncate(n);
        v
    }

    pub fn new() -> Result<Self, CpuError> {
        let mut mem = Memory::new(GUEST_MEMORY_SIZE);
        let mut uc = Unicorn::new(Arch::ARM, Mode::ARM | Mode::LITTLE_ENDIAN)?;
        uc.ctl_set_cpu_model(ArmCpuModel::CORTEX_A8 as i32)?;
        let mut base = NULL_PAGE_SIZE as u64;
        while base < GUEST_MEMORY_SIZE as u64 {
            let end = ((base / MAP_CHUNK) + 1) * MAP_CHUNK;
            unsafe {
                uc.mem_map_ptr(base, end - base, Prot::ALL, mem.host_ptr_mut(base as u32).cast())?;
            }
            base = end;
        }
        let cpacr = uc.reg_read(RegisterARM::C1_C0_2)?;
        uc.reg_write(RegisterARM::C1_C0_2, cpacr | (0xf << 20))?;
        uc.reg_write(RegisterARM::FPEXC, 0x4000_0000)?;
        let svc = Rc::new(Cell::new(None));
        let svc_hook = svc.clone();
        uc.add_intr_hook(move |uc, intno| {
            if intno == 2 {
                let pc = uc.reg_read(RegisterARM::PC).unwrap_or(0) as u32;
                let cpsr = uc.reg_read(RegisterARM::CPSR).unwrap_or(0) as u32;
                let mut buf = [0u8; 4];
                let imm = if cpsr & CPSR_THUMB != 0 {
                    let _ = uc.mem_read((pc - 2) as u64, &mut buf[..2]);
                    (buf[0] as u32) | 0x0100_0000
                } else {
                    let _ = uc.mem_read((pc - 4) as u64, &mut buf);
                    u32::from_le_bytes(buf) & 0x00ff_ffff
                };
                svc_hook.set(Some(imm));
            } else {
                svc_hook.set(Some(0x0200_0000 | intno));
            }
            let _ = uc.emu_stop();
        })?;
        let bad_access = Rc::new(Cell::new(None));
        let bad_hook = bad_access.clone();
        uc.add_mem_hook(HookType::MEM_INVALID, 1, 0, move |_uc, kind, addr, size, _value| {
            let write = matches!(kind, MemType::WRITE_UNMAPPED | MemType::WRITE_PROT);
            bad_hook.set(Some((write, addr, size)));
            false
        })?;
        let watchdog = Watchdog::new(Handle(uc.get_handle()));
        Ok(Self { watchdog, uc, mem, svc, bad_access, last_fault: Cell::new(None), profile: None })
    }

    pub fn mem(&self) -> &Memory {
        &self.mem
    }

    pub fn invalidate_code(&mut self, addr: u32, len: u32) -> Result<(), CpuError> {
        let end = (addr as u64 + len as u64).max(addr as u64 + 1);
        self.uc.ctl_remove_cache(addr as u64, end)?;
        Ok(())
    }

    pub fn mem_mut(&mut self) -> &mut Memory {
        self.mem.release_spans();
        &mut self.mem
    }

    pub fn share_pages(&mut self, dst: GuestPtr, src: GuestPtr, len: u32) -> Result<(), CpuError> {
        let mut changed = Vec::new();
        for i in 0..len >> PAGE_SHIFT {
            changed.extend(self.mem.share_page((dst >> PAGE_SHIFT) + i, (src >> PAGE_SHIFT) + i));
        }
        self.remap_pages(changed)
    }

    pub fn release_pages(&mut self, addr: GuestPtr, len: u32) -> Result<(), CpuError> {
        let mut changed = Vec::new();
        for i in 0..len >> PAGE_SHIFT {
            changed.extend(self.mem.drop_page((addr >> PAGE_SHIFT) + i));
        }
        self.remap_pages(changed)
    }

    pub fn shared_pages(&self) -> Vec<(u32, u32)> {
        self.mem.aliases()
    }

    pub fn set_shared_pages(&mut self, list: &[(u32, u32)]) -> Result<(), CpuError> {
        let mut changed = Vec::new();
        for (page, _) in self.mem.aliases() {
            changed.extend(self.mem.drop_page(page));
        }
        for &(dst, src) in list {
            changed.extend(self.mem.share_page(dst, src));
        }
        self.remap_pages(changed)
    }

    fn remap_pages(&mut self, mut pages: Vec<u32>) -> Result<(), CpuError> {
        if pages.is_empty() {
            return Ok(());
        }
        pages.sort_unstable();
        pages.dedup();
        let regions = self.uc.mem_regions()?;
        let mut i = 0;
        while i < pages.len() {
            let first = pages[i];
            let phys = self.mem.physical_page(first);
            let mut n = 1u32;
            while i + (n as usize) < pages.len() && pages[i + n as usize] == first + n && self.mem.physical_page(first + n) == phys + n {
                n += 1;
            }
            let begin = (first as u64) << PAGE_SHIFT;
            let end = begin + ((n as u64) << PAGE_SHIFT);
            let pieces: Vec<(u64, u64, i32)> = regions
                .iter()
                .map(|r| (r.begin.max(begin), (r.end + 1).min(end), r.perms as i32))
                .filter(|(s, e, _)| s < e)
                .collect();
            self.uc.mem_unmap(begin, end - begin)?;
            for (s, e, perms) in pieces {
                let host = self.mem.host_ptr_mut(((phys as u64) << PAGE_SHIFT) as u32 + (s - begin) as u32);
                unsafe {
                    self.uc.mem_map_ptr(s, e - s, Prot(perms), host.cast())?;
                }
            }
            self.uc.ctl_remove_cache(begin, end)?;
            i += n as usize;
        }
        Ok(())
    }

    pub fn reg(&self, n: usize) -> u32 {
        self.uc.reg_read(GPRS[n]).unwrap_or(0) as u32
    }

    pub fn args4(&self) -> [u32; 4] {
        [self.reg(0), self.reg(1), self.reg(2), self.reg(3)]
    }

    pub fn set_reg(&mut self, n: usize, v: u32) {
        let _ = self.uc.reg_write(GPRS[n], v as u64);
    }

    pub fn pc(&self) -> u32 {
        self.reg(15)
    }

    pub fn sp(&self) -> u32 {
        self.reg(13)
    }

    pub fn lr(&self) -> u32 {
        self.reg(14)
    }

    pub fn cpsr(&self) -> u32 {
        self.uc.reg_read(RegisterARM::CPSR).unwrap_or(0) as u32
    }

    pub fn thumb(&self) -> bool {
        self.cpsr() & CPSR_THUMB != 0
    }

    pub fn pc_with_thumb(&self) -> u32 {
        self.pc() | (self.thumb() as u32)
    }

    pub fn set_pc_with_thumb(&mut self, addr: u32) {
        let _ = self.uc.reg_write(RegisterARM::PC, addr as u64);
    }

    pub fn protect(&mut self, addr: u32, size: u32, prot: u32) -> bool {
        self.uc.mem_protect(addr as u64, size as u64, Prot((prot & 7) as i32)).is_ok()
    }

    pub fn fpscr(&self) -> u32 {
        self.uc.reg_read(RegisterARM::FPSCR).unwrap_or(0) as u32
    }

    pub fn set_fpscr(&mut self, v: u32) {
        let _ = self.uc.reg_write(RegisterARM::FPSCR, v as u64);
    }

    pub fn set_thread_register(&mut self, v: u32) {
        let _ = self.uc.reg_write(RegisterARM::C13_C0_3, v as u64);
    }

    pub fn d_reg(&self, n: usize) -> u64 {
        self.uc
            .reg_read(RegisterARM::D0 as i32 + n as i32)
            .unwrap_or(0)
    }

    pub fn save(&self) -> CpuState {
        let mut vals = [0u64; STATE_REGS];
        let base = vals.as_mut_ptr();
        let mut ptrs: [*mut std::ffi::c_void; STATE_REGS] = std::array::from_fn(|i| unsafe { base.add(i) }.cast());
        unsafe {
            unicorn_engine_sys::uc_reg_read_batch(self.uc.get_handle(), STATE_IDS.as_ptr(), ptrs.as_mut_ptr(), STATE_REGS as i32);
        }
        let mut regs = [0u32; 16];
        for (r, v) in regs.iter_mut().zip(&vals[..15]) {
            *r = *v as u32;
        }
        regs[15] = vals[16] as u32;
        let mut d = [0u64; 32];
        d.copy_from_slice(&vals[18..]);
        CpuState { regs, cpsr: vals[15] as u32, fpscr: vals[17] as u32, d }
    }

    pub fn restore(&mut self, s: &CpuState) {
        let mut vals = [0u64; STATE_REGS];
        for (v, r) in vals.iter_mut().zip(&s.regs[..15]) {
            *v = *r as u64;
        }
        vals[15] = s.cpsr as u64;
        vals[16] = (s.regs[15] | (s.cpsr & CPSR_THUMB != 0) as u32) as u64;
        vals[17] = s.fpscr as u64;
        vals[18..].copy_from_slice(&s.d);
        let ptrs: [*const std::ffi::c_void; STATE_REGS] = std::array::from_fn(|i| (&vals[i] as *const u64).cast());
        unsafe {
            unicorn_engine_sys::uc_reg_write_batch(self.uc.get_handle(), STATE_IDS.as_ptr(), ptrs.as_ptr() as *const *mut std::ffi::c_void, STATE_REGS as i32);
        }
    }

    pub fn take_fault(&self) -> Option<(bool, u64)> {
        self.last_fault.take()
    }

    fn after_yield_hint(&self) -> bool {
        let pc = self.pc();
        if self.thumb() {
            (self.mem.is_valid(pc.wrapping_sub(2), 2) && self.mem.read_u16(pc - 2) == 0xbf10)
                || (self.mem.is_valid(pc.wrapping_sub(4), 4) && self.mem.read_u16(pc - 4) == 0xf3af && self.mem.read_u16(pc - 2) == 0x8001)
        } else {
            self.mem.is_valid(pc.wrapping_sub(4), 4) && self.mem.read_u32(pc - 4) & 0x0fff_ffff == 0x0320_f001
        }
    }

    pub fn run(&mut self) -> RunExit {
        self.run_for(0)
    }

    pub fn set_tick(&mut self, period: Option<Duration>) {
        self.watchdog.set_tick(period);
    }

    pub fn take_tick(&self) -> bool {
        self.watchdog.tick_due.load(Ordering::Relaxed) && self.watchdog.tick_due.swap(false, Ordering::Acquire)
    }

    pub fn run_for(&mut self, timeout_us: u64) -> RunExit {
        self.svc.set(None);
        self.bad_access.set(None);
        self.last_fault.set(None);
        let begin = self.pc_with_thumb() as u64;
        let ticked = timeout_us == 0 && self.watchdog.ticking;
        if timeout_us != 0 {
            self.watchdog.arm(Duration::from_micros(timeout_us));
        } else if ticked {
            self.watchdog.begin_untimed();
        }
        let res = self.uc.emu_start(begin, u64::MAX, 0, 0);
        self.forget_faulted_pages();
        let fired = if timeout_us != 0 {
            self.watchdog.disarm()
        } else {
            ticked && self.watchdog.end_untimed()
        };
        self.exit_of(res, fired)
    }

    pub fn run_steps(&mut self, steps: usize) -> RunExit {
        self.svc.set(None);
        self.bad_access.set(None);
        self.last_fault.set(None);
        let begin = self.pc_with_thumb() as u64;
        let res = self.uc.emu_start(begin, u64::MAX, 0, steps.max(1));
        self.forget_faulted_pages();
        self.exit_of(res, true)
    }

    fn forget_faulted_pages(&mut self) {
        if self.bad_access.get().is_some() {
            let _ = self.uc.ctl_flush_tlb();
        }
    }

    fn exit_of(&self, res: Result<(), uc_error>, fired: bool) -> RunExit {
        if let Some(code) = self.svc.take() {
            if code & 0x0200_0000 != 0 {
                return RunExit::Fault(format!(
                    "unexpected cpu exception {} at pc {:#x}",
                    code & 0xff,
                    self.pc()
                ));
            }
            if code & 0x0100_0000 != 0 {
                return RunExit::Fault(format!(
                    "thumb svc #{} at pc {:#x}",
                    code & 0xff,
                    self.pc().wrapping_sub(2)
                ));
            }
            return RunExit::Svc(code);
        }
        match res {
            Ok(()) if fired => RunExit::Timeout,
            Ok(()) => RunExit::Fault(format!("emulation stopped at pc {:#x}", self.pc())),
            Err(uc_error::INSN_INVALID) if self.after_yield_hint() => RunExit::Timeout,
            Err(e) => match self.bad_access.take() {
                Some((write, addr, size)) => {
                    self.last_fault.set(Some((write, addr)));
                    RunExit::Fault(format!(
                        "{e:?} at pc {:#x}: {} of {size} bytes at {addr:#x}",
                        self.pc(),
                        if write { "write" } else { "read" }
                    ))
                }
                None => RunExit::Fault(format!("{e:?} at pc {:#x}", self.pc())),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: u32 = 0x1_0000;
    const DATA: u32 = 0x2_0000;
    const SVC0: u32 = 0xEF00_0000;
    const NEXT_BLOCK: u32 = 0xEAFF_FFFF;

    static SERIAL: Mutex<()> = Mutex::new(());

    struct Probe {
        cpu: Cpu,
        count: Rc<Cell<u64>>,
        stop_at: Rc<Cell<u64>>,
        _serial: std::sync::MutexGuard<'static, ()>,
    }

    impl Probe {
        fn new() -> Self {
            let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            let mut cpu = Cpu::new().unwrap();
            let count = Rc::new(Cell::new(0u64));
            let stop_at = Rc::new(Cell::new(0u64));
            let (c, s) = (count.clone(), stop_at.clone());
            cpu.uc
                .add_mem_hook(HookType::MEM_READ | HookType::MEM_WRITE, 1, 0, move |uc, _kind, _addr, _size, _value| {
                    c.set(c.get() + 1);
                    if s.get() != 0 && c.get() == s.get() {
                        let h = Handle(uc.get_handle());
                        std::thread::scope(|scope| {
                            scope.spawn(move || {
                                let h = h;
                                unsafe {
                                    unicorn_engine_sys::uc_emu_stop(h.0);
                                }
                            });
                        });
                    }
                    true
                })
                .unwrap();
            Probe { cpu, count, stop_at, _serial: serial }
        }

        fn load(&mut self, at: u32, words: &[u32]) {
            for (i, w) in words.iter().enumerate() {
                self.cpu.mem_mut().write_u32(at + i as u32 * 4, *w);
            }
            self.cpu.invalidate_code(at, words.len() as u32 * 4).unwrap();
        }

        fn go(&mut self) -> RunExit {
            self.cpu.svc.set(None);
            self.cpu.bad_access.set(None);
            let begin = self.cpu.pc_with_thumb() as u64;
            let res = self.cpu.uc.emu_start(begin, u64::MAX, 0, 0);
            self.cpu.exit_of(res, true)
        }

        fn accesses(&mut self, setup: &dyn Fn(&mut Cpu)) -> u64 {
            setup(&mut self.cpu);
            self.cpu.set_pc_with_thumb(CODE);
            self.stop_at.set(0);
            self.count.set(0);
            assert!(matches!(self.go(), RunExit::Svc(0)));
            self.count.get()
        }

        fn stop_inside(&mut self, insn: u32, setup: &dyn Fn(&mut Cpu), other_thread: &dyn Fn(&mut Cpu), check: &dyn Fn(&Cpu)) -> u64 {
            self.load(CODE, &[insn, NEXT_BLOCK, SVC0]);
            let n = self.accesses(setup);
            assert!(n > 0);
            for k in 1..=n {
                setup(&mut self.cpu);
                self.cpu.set_pc_with_thumb(CODE);
                self.count.set(0);
                self.stop_at.set(k);
                assert!(matches!(self.go(), RunExit::Timeout), "{insn:#x} access {k}");
                assert_eq!(self.cpu.pc(), CODE + 8, "{insn:#x} stopped inside the instruction at access {k}");
                self.stop_at.set(0);
                other_thread(&mut self.cpu);
                assert!(matches!(self.go(), RunExit::Svc(0)));
                check(&self.cpu);
            }
            n
        }
    }

    fn words(cpu: &Cpu, at: u32, n: u32) -> Vec<u32> {
        (0..n).map(|i| cpu.mem().read_u32(at + i * 4)).collect()
    }

    fn put(cpu: &mut Cpu, at: u32, v: &[u32]) {
        for (i, w) in v.iter().enumerate() {
            cpu.mem_mut().write_u32(at + i as u32 * 4, *w);
        }
    }

    fn round_trip_ns(cpu: &mut Cpu, n: u32, run: &dyn Fn(&mut Cpu) -> RunExit) -> f64 {
        let t0 = Instant::now();
        for i in 0..n {
            assert_eq!(run(cpu), RunExit::Svc(1));
            let args = cpu.args4();
            cpu.set_reg(0, args[0].wrapping_add(i));
        }
        t0.elapsed().as_nanos() as f64 / n as f64
    }

    #[test]
    fn shared_pages_alias_for_the_cpu_and_the_host() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut cpu = Cpu::new().unwrap();
        let src = 0x30000;
        let dst = src + 2 * PAGE_SIZE;
        cpu.share_pages(dst, src, 2 * PAGE_SIZE).unwrap();
        assert_eq!(cpu.shared_pages(), vec![(dst >> PAGE_SHIFT, src >> PAGE_SHIFT), ((dst >> PAGE_SHIFT) + 1, (src >> PAGE_SHIFT) + 1)]);
        put(&mut cpu, CODE, &[0xE580_1000, 0xE593_2000, SVC0]);
        cpu.invalidate_code(CODE, 12).unwrap();
        cpu.mem_mut().write_u32(dst + 8, 0x1234);
        cpu.set_reg(0, dst + 4);
        cpu.set_reg(1, 0xabcd);
        cpu.set_reg(3, src + 8);
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run_for(0), RunExit::Svc(0));
        assert_eq!(cpu.mem().read_u32(src + 4), 0xabcd);
        assert_eq!(cpu.reg(2), 0x1234);
        cpu.mem_mut().write_bytes(dst - 4, &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(cpu.mem().bytes(src, 4), [5, 6, 7, 8]);
        assert_eq!(cpu.mem().bytes(dst - 4, 8), [1, 2, 3, 4, 5, 6, 7, 8]);
        cpu.mem_mut().write_bytes(src, b"ab\0");
        cpu.mem_mut().write_bytes(dst - 2, b"xy");
        assert_eq!(cpu.mem().cstr(dst - 2), "xyab");
        cpu.mem_mut().copy_within(dst - 2, 0x40000, 4);
        assert_eq!(cpu.mem().bytes(0x40000, 4), b"xyab");
        cpu.mem_mut().bytes_mut(dst + PAGE_SIZE - 2, 4).copy_from_slice(&[9, 9, 9, 9]);
        assert_eq!(cpu.mem().bytes(src + PAGE_SIZE - 2, 4), [9, 9, 9, 9]);
        assert!(cpu.protect(dst, PAGE_SIZE, 1));
        cpu.set_reg(0, dst);
        cpu.set_pc_with_thumb(CODE);
        assert!(matches!(cpu.run_for(0), RunExit::Fault(_)));
        assert_eq!(cpu.take_fault(), Some((true, dst as u64)));
        cpu.set_reg(0, src);
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run_for(0), RunExit::Svc(0));
        cpu.mem_mut().write_u32(src + 16, 77);
        cpu.release_pages(src, PAGE_SIZE).unwrap();
        assert_eq!(cpu.mem().read_u32(dst + 16), 77);
        cpu.mem_mut().write_u32(src + 16, 78);
        assert_eq!(cpu.mem().read_u32(dst + 16), 77);
        assert!(cpu.protect(dst, PAGE_SIZE, 7));
        cpu.set_reg(0, dst + 16);
        cpu.set_reg(1, 79);
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run_for(0), RunExit::Svc(0));
        assert_eq!((cpu.mem().read_u32(dst + 16), cpu.mem().read_u32(src + 16)), (79, 78));
        cpu.release_pages(dst, 2 * PAGE_SIZE).unwrap();
        assert!(cpu.shared_pages().is_empty());
        cpu.mem_mut().write_u32(src + PAGE_SIZE, 5);
        assert_ne!(cpu.mem().read_u32(dst + PAGE_SIZE), 5);
    }

    #[test]
    fn a_protected_page_faults_again_after_a_fault() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut cpu = Cpu::new().unwrap();
        put(&mut cpu, CODE, &[0xE590_1000, 0xE590_2004, SVC0]);
        cpu.invalidate_code(CODE, 12).unwrap();
        cpu.set_reg(0, DATA);
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run_for(0), RunExit::Svc(0));
        assert!(cpu.protect(DATA, 0x1000, 0));
        cpu.set_reg(0, DATA);
        cpu.set_pc_with_thumb(CODE);
        assert!(matches!(cpu.run_for(0), RunExit::Fault(_)));
        assert_eq!(cpu.take_fault(), Some((false, DATA as u64)));
        cpu.set_pc_with_thumb(CODE + 4);
        assert!(matches!(cpu.run_for(0), RunExit::Fault(_)));
        assert_eq!(cpu.take_fault(), Some((false, DATA as u64 + 4)));
        assert!(cpu.protect(DATA, 0x1000, 7));
        put(&mut cpu, DATA, &[5, 6]);
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run_for(0), RunExit::Svc(0));
        assert_eq!((cpu.reg(1), cpu.reg(2)), (5, 6));
    }

    #[test]
    fn batched_save_restore_round_trips_every_register() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut cpu = Cpu::new().unwrap();
        let mut s = cpu.save();
        for (i, r) in s.regs.iter_mut().enumerate() {
            *r = 0x1000_0000 + i as u32 * 0x111;
        }
        s.regs[15] = CODE + 0x40;
        s.cpsr = (s.cpsr & !0xf000_0000) | 0x6000_0000 | CPSR_THUMB;
        s.fpscr = 0x0300_0000;
        for (i, d) in s.d.iter_mut().enumerate() {
            *d = 0x0123_4567_89ab_cdef ^ ((i as u64) << 40);
        }
        cpu.restore(&s);
        let back = cpu.save();
        assert_eq!(back.regs, s.regs);
        assert_eq!(back.cpsr, s.cpsr);
        assert_eq!(back.fpscr, s.fpscr);
        assert_eq!(back.d, s.d);
        assert_eq!(cpu.reg(5), s.regs[5]);
        assert_eq!(cpu.d_reg(31), s.d[31]);
        assert!(cpu.thumb());
    }

    #[test]
    fn host_call_round_trip_cost() {
        const N: u32 = 20_000;
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut cpu = Cpu::new().unwrap();
        for (i, w) in [0xEF00_0001u32, 0xEAFF_FFFD].iter().enumerate() {
            cpu.mem_mut().write_u32(CODE + i as u32 * 4, *w);
        }
        cpu.invalidate_code(CODE, 8).unwrap();
        cpu.set_pc_with_thumb(CODE);
        let untimed = round_trip_ns(&mut cpu, N, &|c| c.run());
        let sliced = round_trip_ns(&mut cpu, N, &|c| c.run_for(10_000));
        cpu.set_tick(Some(Duration::from_millis(16)));
        let ticking = round_trip_ns(&mut cpu, N, &|c| c.run());
        cpu.set_tick(None);
        let t0 = Instant::now();
        for _ in 0..N {
            let s = cpu.save();
            cpu.restore(&s);
        }
        let save_restore = t0.elapsed().as_nanos() as f64 / N as f64;
        assert_eq!(cpu.pc(), CODE + 4);
        eprintln!("host call round trip: untimed {untimed:.0} ns, sliced {sliced:.0} ns, ticking {ticking:.0} ns, save+restore {save_restore:.0} ns");
        assert!(untimed > 0.0 && sliced > 0.0 && ticking > 0.0);
    }

    #[test]
    fn multi_access_instructions_never_replay_after_a_stop() {
        let mut p = Probe::new();
        let n = p.stop_inside(
            0xE8A0_001E,
            &|c| {
                put(c, DATA, &[0; 4]);
                c.set_reg(0, DATA);
                for r in 1..5 {
                    c.set_reg(r, r as u32);
                }
            },
            &|c| put(c, DATA, &[0xB0, 0xB1, 0xB2, 0xB3]),
            &|c| {
                assert_eq!(words(c, DATA, 4), [0xB0, 0xB1, 0xB2, 0xB3], "stmia replayed its stores");
                assert_eq!(c.reg(0), DATA + 16);
            },
        );
        assert_eq!(n, 4);
        p.stop_inside(
            0xE8B6_0780,
            &|c| {
                put(c, DATA, &[10, 11, 12, 13]);
                c.set_reg(6, DATA);
                for r in 7..11 {
                    c.set_reg(r, 0);
                }
            },
            &|c| put(c, DATA, &[20, 21, 22, 23]),
            &|c| {
                assert_eq!((7..11).map(|r| c.reg(r)).collect::<Vec<_>>(), [10, 11, 12, 13], "ldmia reloaded after a stop");
                assert_eq!(c.reg(6), DATA + 16);
            },
        );
        p.stop_inside(
            0xE92D_00F0,
            &|c| {
                put(c, DATA + 0xF0, &[0; 4]);
                c.set_reg(13, DATA + 0x100);
                for r in 4..8 {
                    c.set_reg(r, r as u32);
                }
            },
            &|c| put(c, DATA + 0xF0, &[0xC0, 0xC1, 0xC2, 0xC3]),
            &|c| {
                assert_eq!(words(c, DATA + 0xF0, 4), [0xC0, 0xC1, 0xC2, 0xC3], "push replayed its stores");
                assert_eq!(c.sp(), DATA + 0xF0);
            },
        );
        p.stop_inside(
            0xE1C0_20F0,
            &|c| {
                put(c, DATA, &[0; 2]);
                c.set_reg(0, DATA);
                c.set_reg(2, 0x22);
                c.set_reg(3, 0x33);
            },
            &|c| put(c, DATA, &[0xD0, 0xD1]),
            &|c| assert_eq!(words(c, DATA, 2), [0xD0, 0xD1], "strd replayed its stores"),
        );
    }

    #[test]
    fn swap_and_vector_stores_never_replay_after_a_stop() {
        let mut p = Probe::new();
        p.stop_inside(
            0xE100_1092,
            &|c| {
                put(c, DATA, &[5]);
                c.set_reg(0, DATA);
                c.set_reg(1, 0);
                c.set_reg(2, 7);
            },
            &|c| put(c, DATA, &[9]),
            &|c| {
                assert_eq!(c.reg(1), 5, "swp loaded twice");
                assert_eq!(words(c, DATA, 1), [9], "swp stored twice");
            },
        );
        let n = p.stop_inside(
            0xECA0_0B04,
            &|c| {
                put(c, DATA, &[0; 4]);
                let mut s = c.save();
                s.d[0] = 0x1111_1111_2222_2222;
                s.d[1] = 0x3333_3333_4444_4444;
                s.regs[0] = DATA;
                c.restore(&s);
            },
            &|c| put(c, DATA, &[0xE0, 0xE1, 0xE2, 0xE3]),
            &|c| {
                assert_eq!(words(c, DATA, 4), [0xE0, 0xE1, 0xE2, 0xE3], "vstmia replayed its stores");
                assert_eq!(c.reg(0), DATA + 16);
            },
        );
        assert!(n >= 2);
    }

    #[test]
    fn interleaved_stores_land_exactly_once() {
        let mut p = Probe::new();
        p.load(CODE, &[0xE480_5004, 0xE254_4001, 0x1AFF_FFFC, SVC0]);
        for k in (1..=64u32).step_by(3) {
            put(&mut p.cpu, DATA, &[0; 64]);
            p.cpu.set_reg(0, DATA);
            p.cpu.set_reg(4, 64);
            p.cpu.set_reg(5, 0xA);
            p.cpu.set_pc_with_thumb(CODE);
            p.count.set(0);
            p.stop_at.set(k as u64);
            assert!(matches!(p.go(), RunExit::Timeout));
            p.stop_at.set(0);
            put(&mut p.cpu, DATA, &[0xB; 64]);
            assert!(matches!(p.go(), RunExit::Svc(0)));
            let want: Vec<u32> = (0..64).map(|i| if i < k { 0xB } else { 0xA }).collect();
            assert_eq!(words(&p.cpu, DATA, 64), want, "stop after store {k}");
            assert_eq!(p.cpu.reg(0), DATA + 256);
        }
    }

    #[test]
    fn exclusive_increments_stay_exact_across_stops() {
        const PER_THREAD: u32 = 300;
        let mut p = Probe::new();
        p.load(CODE, &[0xE190_1F9F, 0xE281_1001, 0xE180_2F91, 0xE352_0000, 0x1AFF_FFFA, 0xE254_4001, 0x1AFF_FFF8, SVC0]);
        put(&mut p.cpu, DATA, &[0]);
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut states: Vec<CpuState> = (0..2)
            .map(|_| {
                p.cpu.set_reg(0, DATA);
                p.cpu.set_reg(4, PER_THREAD);
                p.cpu.set_pc_with_thumb(CODE);
                p.cpu.save()
            })
            .collect();
        let mut done = [false; 2];
        let mut t = 0usize;
        let mut stops = 0u32;
        while !done.iter().all(|d| *d) {
            if done[t] {
                t ^= 1;
            }
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            p.cpu.restore(&states[t]);
            p.count.set(0);
            p.stop_at.set(1 + seed % 9);
            match p.go() {
                RunExit::Timeout => stops += 1,
                RunExit::Svc(0) => done[t] = true,
                e => panic!("{e:?}"),
            }
            states[t] = p.cpu.save();
            t ^= 1;
        }
        assert!(stops > 100);
        assert_eq!(p.cpu.mem().read_u32(DATA), 2 * PER_THREAD, "an exclusive increment was applied twice or lost");
    }

    #[test]
    fn instruction_count_stops_before_the_next_instruction() {
        let mut p = Probe::new();
        let mut code = vec![0xE280_0001u32; 64];
        code.push(SVC0);
        p.load(CODE, &code);
        for n in [1usize, 5, 37, 63] {
            p.cpu.set_reg(0, 0);
            p.cpu.set_pc_with_thumb(CODE);
            assert!(matches!(p.cpu.run_steps(n), RunExit::Timeout));
            assert_eq!(p.cpu.reg(0), n as u32);
            assert_eq!(p.cpu.pc(), CODE + n as u32 * 4);
        }
    }

    #[test]
    fn faulting_store_stops_before_later_stores() {
        let mut p = Probe::new();
        p.load(CODE, &[0xE582_1000, 0xE584_3000, SVC0]);
        assert!(p.cpu.protect(DATA + 0x1000, 0x1000, 1));
        for bad in [DATA + 0x1000, 0x5000_0000] {
            put(&mut p.cpu, DATA, &[0x77]);
            p.cpu.set_reg(1, 0x11);
            p.cpu.set_reg(2, bad);
            p.cpu.set_reg(3, 0x33);
            p.cpu.set_reg(4, DATA);
            p.cpu.set_pc_with_thumb(CODE);
            assert!(matches!(p.go(), RunExit::Fault(_)), "store to {bad:#x}");
            assert_eq!(p.cpu.pc(), CODE);
            assert_eq!(words(&p.cpu, DATA, 1), [0x77], "a store after the fault ran");
        }
    }
}
