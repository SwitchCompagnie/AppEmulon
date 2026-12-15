pub mod arm;
mod core;
#[cfg(target_arch = "x86_64")]
mod jit;
mod lockstep;
mod memory;
mod os;
#[cfg(test)]
mod tests;
mod unicorn_backend;
mod watchdog;

pub use memory::{BytesMut, GuestPtr, Memory, Window, PAGE_SHIFT, PAGE_SIZE};

use crate::arm::cpu::InterpCpu;
use crate::core::Core;
#[cfg(target_arch = "x86_64")]
use crate::jit::JitCpu;
use crate::lockstep::Lockstep;
use crate::unicorn_backend::UnicornCpu;
use crate::watchdog::{Stopper, Watchdog};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use unicorn_engine::unicorn_const::uc_error;

pub const GUEST_MEMORY_SIZE: usize = 0x4000_0000;
pub const NULL_PAGE_SIZE: u32 = 0x1000;
pub const CPSR_THUMB: u32 = 1 << 5;

#[derive(Debug, Error)]
pub enum CpuError {
    #[error("unicorn: {0:?}")]
    Unicorn(uc_error),
    #[error("{0}")]
    Backend(String),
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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CpuState {
    pub regs: [u32; 16],
    pub cpsr: u32,
    pub fpscr: u32,
    pub d: [u64; 32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Unicorn,
    Interp,
    Lockstep,
    Jit,
    LockstepJit,
}

impl Backend {
    pub const ENV: &'static str = "APPEMULON_CPU";
    pub const ALL: [Backend; 5] = [Backend::Unicorn, Backend::Interp, Backend::Lockstep, Backend::Jit, Backend::LockstepJit];

    pub fn name(self) -> &'static str {
        match self {
            Backend::Unicorn => "unicorn",
            Backend::Interp => "interp",
            Backend::Lockstep => "lockstep",
            Backend::Jit => "jit",
            Backend::LockstepJit => "lockstep-jit",
        }
    }

    pub fn parse(s: &str) -> Result<Backend, String> {
        Backend::ALL
            .into_iter()
            .find(|b| b.name() == s.trim().to_ascii_lowercase())
            .ok_or_else(|| format!("unknown cpu backend {s:?} (expected unicorn, interp, lockstep, jit or lockstep-jit)"))
    }

    pub fn current() -> Result<Backend, CpuError> {
        match std::env::var(Backend::ENV) {
            Ok(v) if !v.trim().is_empty() => Backend::parse(&v).map_err(CpuError::Backend),
            _ => Ok(Backend::Unicorn),
        }
    }
}

impl std::str::FromStr for Backend {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Backend::parse(s)
    }
}

enum Engine {
    Unicorn(UnicornCpu),
    Interp(InterpCpu),
    Lockstep(Box<Lockstep>),
    #[cfg(target_arch = "x86_64")]
    Jit(Box<JitCpu>),
}

pub struct Cpu {
    watchdog: Watchdog,
    engine: Engine,
    stop: Arc<AtomicBool>,
    backend: Backend,
    mem: Memory,
}

impl Cpu {
    pub fn new() -> Result<Self, CpuError> {
        Self::with_backend(Backend::current()?)
    }

    pub fn with_backend(backend: Backend) -> Result<Self, CpuError> {
        let mut mem = Memory::new(GUEST_MEMORY_SIZE);
        let stop = Arc::new(AtomicBool::new(false));
        let (engine, uc) = match backend {
            Backend::Unicorn => {
                let u = UnicornCpu::new(&mut mem)?;
                let h = u.handle();
                (Engine::Unicorn(u), Some(h))
            }
            Backend::Interp => (Engine::Interp(InterpCpu::new(&mut mem)), None),
            Backend::Lockstep => (Engine::Lockstep(Box::new(Lockstep::new(&mut mem, stop.clone())?)), None),
            #[cfg(target_arch = "x86_64")]
            Backend::Jit => (Engine::Jit(Box::new(JitCpu::new(&mut mem, false))), None),
            #[cfg(target_arch = "x86_64")]
            Backend::LockstepJit => (Engine::Jit(Box::new(JitCpu::new(&mut mem, true))), None),
            #[cfg(not(target_arch = "x86_64"))]
            Backend::Jit | Backend::LockstepJit => return Err(CpuError::Backend(format!("the {} backend needs an x86-64 host", backend.name()))),
        };
        let watchdog = Watchdog::new(Stopper { flag: stop.clone(), uc });
        Ok(Self { watchdog, engine, stop, backend, mem })
    }

    pub fn backend(&self) -> Backend {
        self.backend
    }

    fn core(&self) -> &dyn Core {
        match &self.engine {
            Engine::Unicorn(e) => e,
            Engine::Interp(e) => e,
            Engine::Lockstep(e) => e.as_ref(),
            #[cfg(target_arch = "x86_64")]
            Engine::Jit(e) => e.as_ref(),
        }
    }

    fn core_mut(&mut self) -> &mut dyn Core {
        match &mut self.engine {
            Engine::Unicorn(e) => e,
            Engine::Interp(e) => e,
            Engine::Lockstep(e) => e.as_mut(),
            #[cfg(target_arch = "x86_64")]
            Engine::Jit(e) => e.as_mut(),
        }
    }

    pub fn enable_profile(&mut self) -> Result<(), CpuError> {
        self.core_mut().enable_profile()
    }

    pub fn profile_top(&self, n: usize) -> Vec<(u32, u64)> {
        self.core().profile_top(n)
    }

    pub fn mem(&self) -> &Memory {
        &self.mem
    }

    pub fn invalidate_code(&mut self, addr: u32, len: u32) -> Result<(), CpuError> {
        self.core_mut().invalidate_code(addr, len)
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
        let core: &mut dyn Core = match &mut self.engine {
            Engine::Unicorn(e) => e,
            Engine::Interp(e) => e,
            Engine::Lockstep(e) => e.as_mut(),
            #[cfg(target_arch = "x86_64")]
            Engine::Jit(e) => e.as_mut(),
        };
        core.remap(&mut self.mem, &pages)
    }

    pub fn reg(&self, n: usize) -> u32 {
        self.core().reg(n)
    }

    pub fn args4(&self) -> [u32; 4] {
        [self.reg(0), self.reg(1), self.reg(2), self.reg(3)]
    }

    pub fn set_reg(&mut self, n: usize, v: u32) {
        self.core_mut().set_reg(n, v);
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
        self.core().cpsr()
    }

    pub fn thumb(&self) -> bool {
        self.cpsr() & CPSR_THUMB != 0
    }

    pub fn pc_with_thumb(&self) -> u32 {
        self.pc() | (self.thumb() as u32)
    }

    pub fn set_pc_with_thumb(&mut self, addr: u32) {
        self.set_reg(15, addr);
    }

    pub fn protect(&mut self, addr: u32, size: u32, prot: u32) -> bool {
        self.core_mut().protect(addr, size, prot)
    }

    pub fn fpscr(&self) -> u32 {
        self.core().fpscr()
    }

    pub fn set_fpscr(&mut self, v: u32) {
        self.core_mut().set_fpscr(v);
    }

    pub fn set_thread_register(&mut self, v: u32) {
        self.core_mut().set_thread_register(v);
    }

    pub fn d_reg(&self, n: usize) -> u64 {
        self.core().d_reg(n)
    }

    pub fn save(&self) -> CpuState {
        self.core().save()
    }

    pub fn restore(&mut self, s: &CpuState) {
        self.core_mut().restore(s);
    }

    pub fn take_fault(&self) -> Option<(bool, u64)> {
        self.core().take_fault()
    }

    pub fn run(&mut self) -> RunExit {
        self.run_for(0)
    }

    pub fn set_tick(&mut self, period: Option<Duration>) {
        self.watchdog.set_tick(period);
    }

    pub fn take_tick(&self) -> bool {
        self.watchdog.take_tick()
    }

    pub fn run_for(&mut self, timeout_us: u64) -> RunExit {
        self.stop.store(false, Ordering::Relaxed);
        let ticked = timeout_us == 0 && self.watchdog.ticking;
        if timeout_us != 0 {
            self.watchdog.arm(Duration::from_micros(timeout_us));
        } else if ticked {
            self.watchdog.begin_untimed();
        }
        let watchdog = &self.watchdog;
        let fired = || if timeout_us != 0 { watchdog.disarm() } else { ticked && watchdog.end_untimed() };
        match &mut self.engine {
            Engine::Unicorn(u) => {
                u.begin_run();
                let res = u.emu(0);
                let fired = fired();
                u.exit_of(&self.mem, res, fired)
            }
            Engine::Interp(i) => {
                let exit = i.run(u64::MAX, &self.stop);
                fired();
                exit
            }
            Engine::Lockstep(l) => {
                let exit = l.run(&self.mem, u64::MAX);
                fired();
                exit
            }
            #[cfg(target_arch = "x86_64")]
            Engine::Jit(j) => {
                let exit = j.run(&self.stop);
                fired();
                exit
            }
        }
    }

    pub fn run_steps(&mut self, steps: usize) -> RunExit {
        self.stop.store(false, Ordering::Relaxed);
        let steps = steps.max(1);
        match &mut self.engine {
            Engine::Unicorn(u) => {
                u.begin_run();
                let res = u.emu(steps);
                u.exit_of(&self.mem, res, true)
            }
            Engine::Interp(i) => i.run(steps as u64, &self.stop),
            Engine::Lockstep(l) => l.run(&self.mem, steps as u64),
            #[cfg(target_arch = "x86_64")]
            Engine::Jit(j) => j.run_steps(steps as u64, &self.stop),
        }
    }
}
