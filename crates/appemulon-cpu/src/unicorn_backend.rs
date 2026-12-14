use crate::arm::state::CPSR_IT;
use crate::core::Core;
use crate::watchdog::Handle;
use crate::{CpuError, CpuState, Memory, RunExit, CPSR_THUMB, GUEST_MEMORY_SIZE, NULL_PAGE_SIZE, PAGE_SHIFT};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use unicorn_engine::unicorn_const::{uc_error, Arch, HookType, MemType, Mode, Prot};
use unicorn_engine::{ArmCpuModel, RegisterARM, Unicorn};

const MAP_CHUNK: u64 = 0x100_0000;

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

pub(crate) struct UnicornCpu {
    pub(crate) uc: Unicorn<'static, ()>,
    pub(crate) svc: Rc<Cell<Option<u32>>>,
    pub(crate) bad_access: Rc<Cell<Option<(bool, u64, usize)>>>,
    last_fault: Cell<Option<(bool, u64)>>,
    profile: Option<Rc<RefCell<HashMap<u32, u64>>>>,
}

pub(crate) fn state_of(uc: &Unicorn<'_, ()>) -> CpuState {
    let mut vals = [0u64; STATE_REGS];
    let base = vals.as_mut_ptr();
    let mut ptrs: [*mut std::ffi::c_void; STATE_REGS] = std::array::from_fn(|i| unsafe { base.add(i) }.cast());
    unsafe {
        unicorn_engine_sys::uc_reg_read_batch(uc.get_handle(), STATE_IDS.as_ptr(), ptrs.as_mut_ptr(), STATE_REGS as i32);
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

impl UnicornCpu {
    pub(crate) fn new(mem: &mut Memory) -> Result<Self, CpuError> {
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
        Ok(Self { uc, svc, bad_access, last_fault: Cell::new(None), profile: None })
    }

    pub(crate) fn handle(&self) -> Handle {
        Handle(self.uc.get_handle())
    }

    pub(crate) fn pc(&self) -> u32 {
        self.reg(15)
    }

    fn thumb(&self) -> bool {
        self.cpsr() & CPSR_THUMB != 0
    }

    pub(crate) fn pc_with_thumb(&self) -> u32 {
        self.pc() | (self.thumb() as u32)
    }

    pub(crate) fn clear_condexec(&mut self) {
        let cpsr = self.cpsr();
        let _ = self.uc.reg_write(RegisterARM::CPSR, (cpsr & !CPSR_IT) as u64);
    }

    pub(crate) fn begin_run(&mut self) {
        self.svc.set(None);
        self.bad_access.set(None);
        self.last_fault.set(None);
    }

    pub(crate) fn emu(&mut self, count: usize) -> Result<(), uc_error> {
        self.emu_until(u64::MAX, count)
    }

    pub(crate) fn emu_until(&mut self, until: u64, count: usize) -> Result<(), uc_error> {
        let begin = self.pc_with_thumb() as u64;
        let res = self.uc.emu_start(begin, until, 0, count);
        if self.bad_access.get().is_some() {
            let _ = self.uc.ctl_flush_tlb();
        }
        res
    }

    fn after_yield_hint(&self, mem: &Memory) -> bool {
        let pc = self.pc();
        if self.thumb() {
            (mem.is_valid(pc.wrapping_sub(2), 2) && mem.read_u16(pc - 2) == 0xbf10)
                || (mem.is_valid(pc.wrapping_sub(4), 4) && mem.read_u16(pc - 4) == 0xf3af && mem.read_u16(pc - 2) == 0x8001)
        } else {
            mem.is_valid(pc.wrapping_sub(4), 4) && mem.read_u32(pc - 4) & 0x0fff_ffff == 0x0320_f001
        }
    }

    pub(crate) fn exit_of(&self, mem: &Memory, res: Result<(), uc_error>, fired: bool) -> RunExit {
        if let Some(code) = self.svc.take() {
            if code & 0x0200_0000 != 0 {
                return RunExit::Fault(format!("unexpected cpu exception {} at pc {:#x}", code & 0xff, self.pc()));
            }
            if code & 0x0100_0000 != 0 {
                return RunExit::Fault(format!("thumb svc #{} at pc {:#x}", code & 0xff, self.pc().wrapping_sub(2)));
            }
            return RunExit::Svc(code);
        }
        match res {
            Ok(()) if fired => RunExit::Timeout,
            Ok(()) => RunExit::Fault(format!("emulation stopped at pc {:#x}", self.pc())),
            Err(uc_error::INSN_INVALID) if self.after_yield_hint(mem) => RunExit::Timeout,
            Err(e) => match self.bad_access.take() {
                Some((write, addr, size)) => {
                    self.last_fault.set(Some((write, addr)));
                    RunExit::Fault(format!("{e:?} at pc {:#x}: {} of {size} bytes at {addr:#x}", self.pc(), if write { "write" } else { "read" }))
                }
                None => RunExit::Fault(format!("{e:?} at pc {:#x}", self.pc())),
            },
        }
    }
}

impl Core for UnicornCpu {
    fn reg(&self, n: usize) -> u32 {
        self.uc.reg_read(GPRS[n]).unwrap_or(0) as u32
    }

    fn set_reg(&mut self, n: usize, v: u32) {
        let _ = self.uc.reg_write(GPRS[n], v as u64);
    }

    fn cpsr(&self) -> u32 {
        self.uc.reg_read(RegisterARM::CPSR).unwrap_or(0) as u32
    }

    fn fpscr(&self) -> u32 {
        self.uc.reg_read(RegisterARM::FPSCR).unwrap_or(0) as u32
    }

    fn set_fpscr(&mut self, v: u32) {
        let _ = self.uc.reg_write(RegisterARM::FPSCR, v as u64);
    }

    fn set_thread_register(&mut self, v: u32) {
        let _ = self.uc.reg_write(RegisterARM::C13_C0_3, v as u64);
    }

    fn d_reg(&self, n: usize) -> u64 {
        self.uc.reg_read(RegisterARM::D0 as i32 + n as i32).unwrap_or(0)
    }

    fn save(&self) -> CpuState {
        state_of(&self.uc)
    }

    fn restore(&mut self, s: &CpuState) {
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

    fn protect(&mut self, addr: u32, size: u32, prot: u32) -> bool {
        self.uc.mem_protect(addr as u64, size as u64, Prot((prot & 7) as i32)).is_ok()
    }

    fn remap(&mut self, mem: &mut Memory, pages: &[u32]) -> Result<(), CpuError> {
        let regions = self.uc.mem_regions()?;
        let mut i = 0;
        while i < pages.len() {
            let first = pages[i];
            let phys = mem.physical_page(first);
            let mut n = 1u32;
            while i + (n as usize) < pages.len() && pages[i + n as usize] == first + n && mem.physical_page(first + n) == phys + n {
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
                let host = mem.host_ptr_mut(((phys as u64) << PAGE_SHIFT) as u32 + (s - begin) as u32);
                unsafe {
                    self.uc.mem_map_ptr(s, e - s, Prot(perms), host.cast())?;
                }
            }
            self.uc.ctl_remove_cache(begin, end)?;
            i += n as usize;
        }
        Ok(())
    }

    fn invalidate_code(&mut self, addr: u32, len: u32) -> Result<(), CpuError> {
        let end = (addr as u64 + len as u64).max(addr as u64 + 1);
        self.uc.ctl_remove_cache(addr as u64, end)?;
        Ok(())
    }

    fn take_fault(&self) -> Option<(bool, u64)> {
        self.last_fault.take()
    }

    fn enable_profile(&mut self) -> Result<(), CpuError> {
        let hist: Rc<RefCell<HashMap<u32, u64>>> = Rc::default();
        let h = hist.clone();
        self.uc.add_block_hook(1, 0, move |_uc, addr, size| {
            *h.borrow_mut().entry(addr as u32).or_insert(0) += size as u64;
        })?;
        self.profile = Some(hist);
        Ok(())
    }

    fn profile_top(&self, n: usize) -> Vec<(u32, u64)> {
        let Some(p) = &self.profile else { return Vec::new() };
        let mut v: Vec<(u32, u64)> = p.borrow().iter().map(|(a, c)| (*a, *c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.truncate(n);
        v
    }
}
