use crate::{CpuError, CpuState, Memory};

pub(crate) trait Core {
    fn reg(&self, n: usize) -> u32;
    fn set_reg(&mut self, n: usize, v: u32);
    fn cpsr(&self) -> u32;
    fn fpscr(&self) -> u32;
    fn set_fpscr(&mut self, v: u32);
    fn set_thread_register(&mut self, v: u32);
    fn d_reg(&self, n: usize) -> u64;
    fn save(&self) -> CpuState;
    fn restore(&mut self, s: &CpuState);
    fn protect(&mut self, addr: u32, size: u32, prot: u32) -> bool;
    fn remap(&mut self, mem: &mut Memory, pages: &[u32]) -> Result<(), CpuError>;
    fn invalidate_code(&mut self, addr: u32, len: u32) -> Result<(), CpuError>;
    fn take_fault(&self) -> Option<(bool, u64)>;
    fn enable_profile(&mut self) -> Result<(), CpuError>;
    fn profile_top(&self, n: usize) -> Vec<(u32, u64)>;
}
