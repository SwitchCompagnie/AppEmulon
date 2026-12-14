use super::interp::{Interp, Stop};
use super::mem::GuestMem;
use super::state::{CPSR_T, FPSCR_MASK};
use crate::core::Core;
use crate::{CpuError, CpuState, Memory, RunExit};
use std::cell::Cell;
use std::sync::atomic::AtomicBool;

pub(crate) fn stop_exit(stop: Option<Stop>, pc: u32) -> (RunExit, Option<(bool, u64)>) {
    let exit = match stop {
        None | Some(Stop::Yield) => RunExit::Timeout,
        Some(Stop::Svc(code)) if code & 0x0100_0000 != 0 => RunExit::Fault(format!("thumb svc #{} at pc {:#x}", code & 0xff, pc.wrapping_sub(2))),
        Some(Stop::Svc(code)) => RunExit::Svc(code),
        Some(Stop::Exception(n)) => RunExit::Fault(format!("unexpected cpu exception {n} at pc {pc:#x}")),
        Some(Stop::Undefined) => RunExit::Fault(format!("INSN_INVALID at pc {pc:#x}")),
        Some(Stop::Fault(f)) => {
            let msg = format!("{} at pc {pc:#x}: {} of {} bytes at {:#x}", f.kind(), if f.is_write() { "write" } else { "read" }, f.size, f.addr);
            return (RunExit::Fault(msg), Some((f.is_write(), f.addr as u64)));
        }
    };
    (exit, None)
}

pub(crate) struct InterpCpu {
    pub(crate) interp: Interp,
    fault: Cell<Option<(bool, u64)>>,
}

impl InterpCpu {
    pub(crate) fn new(mem: &mut Memory) -> Self {
        InterpCpu { interp: Interp::new(GuestMem::new(mem)), fault: Cell::new(None) }
    }

    pub(crate) fn run(&mut self, budget: u64, stop: &AtomicBool) -> RunExit {
        self.fault.set(None);
        self.interp.st.monitor = None;
        let s = self.interp.run(budget, stop);
        let (exit, fault) = stop_exit(s, self.interp.st.r[15]);
        self.fault.set(fault);
        exit
    }

    pub(crate) fn set_fault(&self, f: Option<(bool, u64)>) {
        self.fault.set(f);
    }
}

impl Core for InterpCpu {
    fn reg(&self, n: usize) -> u32 {
        self.interp.st.r[n]
    }

    fn set_reg(&mut self, n: usize, v: u32) {
        let st = &mut self.interp.st;
        if n == 15 {
            st.thumb = v & 1 != 0;
            st.r[15] = v & !1;
            st.monitor = None;
        } else {
            st.r[n] = v;
        }
    }

    fn cpsr(&self) -> u32 {
        self.interp.st.cpsr()
    }

    fn fpscr(&self) -> u32 {
        self.interp.st.fpscr
    }

    fn set_fpscr(&mut self, v: u32) {
        self.interp.st.fpscr = v & FPSCR_MASK;
    }

    fn set_thread_register(&mut self, v: u32) {
        self.interp.st.tpidruro = v;
    }

    fn d_reg(&self, n: usize) -> u64 {
        self.interp.st.d[n]
    }

    fn save(&self) -> CpuState {
        let st = &self.interp.st;
        CpuState { regs: st.r, cpsr: st.cpsr(), fpscr: st.fpscr, d: st.d }
    }

    fn restore(&mut self, s: &CpuState) {
        let st = &mut self.interp.st;
        st.set_cpsr(s.cpsr);
        st.r = s.regs;
        st.r[15] = s.regs[15] & !1;
        st.thumb = s.cpsr & CPSR_T != 0;
        st.fpscr = s.fpscr & FPSCR_MASK;
        st.d = s.d;
        st.monitor = None;
    }

    fn protect(&mut self, addr: u32, size: u32, prot: u32) -> bool {
        self.interp.mem.protect(addr, size, prot & 7)
    }

    fn remap(&mut self, mem: &mut Memory, pages: &[u32]) -> Result<(), CpuError> {
        self.interp.mem.remap(mem, pages);
        self.interp.flush();
        Ok(())
    }

    fn invalidate_code(&mut self, addr: u32, len: u32) -> Result<(), CpuError> {
        self.interp.invalidate(addr, len);
        Ok(())
    }

    fn take_fault(&self) -> Option<(bool, u64)> {
        self.fault.take()
    }

    fn enable_profile(&mut self) -> Result<(), CpuError> {
        self.interp.enable_profile();
        Ok(())
    }

    fn profile_top(&self, n: usize) -> Vec<(u32, u64)> {
        self.interp.profile_top(n)
    }
}
