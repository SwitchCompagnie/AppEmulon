mod memory;

pub use memory::{GuestPtr, Memory, Window};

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

#[derive(Debug, Clone)]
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
        let base = NULL_PAGE_SIZE as u64;
        let size = GUEST_MEMORY_SIZE as u64 - base;
        unsafe {
            uc.mem_map_ptr(
                base,
                size,
                Prot::ALL,
                mem.host_ptr_mut(NULL_PAGE_SIZE).cast(),
            )?;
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
        &mut self.mem
    }

    pub fn reg(&self, n: usize) -> u32 {
        self.uc.reg_read(GPRS[n]).unwrap_or(0) as u32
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
        let mut regs = [0u32; 16];
        for (i, r) in regs.iter_mut().enumerate() {
            *r = self.reg(i);
        }
        let mut d = [0u64; 32];
        for (i, v) in d.iter_mut().enumerate() {
            *v = self.d_reg(i);
        }
        CpuState {
            regs,
            cpsr: self.cpsr(),
            fpscr: self.uc.reg_read(RegisterARM::FPSCR).unwrap_or(0) as u32,
            d,
        }
    }

    pub fn restore(&mut self, s: &CpuState) {
        for (i, r) in s.regs.iter().enumerate().take(15) {
            self.set_reg(i, *r);
        }
        let _ = self.uc.reg_write(RegisterARM::CPSR, s.cpsr as u64);
        let thumb = (s.cpsr & CPSR_THUMB != 0) as u32;
        let _ = self.uc.reg_write(RegisterARM::PC, (s.regs[15] | thumb) as u64);
        let _ = self.uc.reg_write(RegisterARM::FPSCR, s.fpscr as u64);
        for (i, v) in s.d.iter().enumerate() {
            let _ = self.uc.reg_write(RegisterARM::D0 as i32 + i as i32, *v);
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
        self.exit_of(res, true)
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
