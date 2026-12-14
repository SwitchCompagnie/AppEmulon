use super::lanes::{count, get, put};
use crate::arm::interp::{Flow, Interp, Stop};
use crate::arm::ir::{Reg, PC};
use crate::arm::mem::MemFault;

macro_rules! mem {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Flow::Exit(Stop::Fault(f)),
        }
    };
}

impl Interp {
    fn read_element(&mut self, addr: u32, size: u8) -> Result<u64, MemFault> {
        match size {
            0 => self.mem.read8(addr).map(u64::from),
            1 => self.mem.read16(addr).map(u64::from),
            2 => self.mem.read32(addr).map(u64::from),
            _ => self.mem.read64(addr),
        }
    }

    fn write_element(&mut self, addr: u32, size: u8, v: u64) -> Result<(), MemFault> {
        match size {
            0 => self.mem.write8(addr, v as u32),
            1 => self.mem.write16(addr, v as u32),
            2 => self.mem.write32(addr, v as u32),
            _ => self.mem.write64(addr, v),
        }
    }

    fn load_lane(&mut self, addr: u32, size: u8, reg: u8, index: usize) -> Result<(), MemFault> {
        let v = self.read_element(addr, size)?;
        let mut w = [self.st.d[reg as usize], 0];
        put(&mut w, size, index, v);
        self.st.d[reg as usize] = w[0];
        Ok(())
    }

    fn store_lane(&mut self, addr: u32, size: u8, reg: u8, index: usize) -> Result<(), MemFault> {
        let v = get(&[self.st.d[reg as usize], 0], size, index);
        self.write_element(addr, size, v)
    }

    fn neon_writeback(&mut self, rn: Reg, rm: Reg, stride: u32) -> Flow {
        if rm != PC {
            let inc = if rm == 13 { stride } else { self.rv(rm) };
            let v = self.rv(rn).wrapping_add(inc);
            self.set(rn, v);
        }
        Flow::Next
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn neon_elements(&mut self, load: bool, size: u8, regs: u8, interleave: u8, spacing: u8, vd: u8, rn: Reg, rm: Reg) -> Flow {
        let mut addr = self.rv(rn);
        for reg in 0..regs {
            for n in 0..count(size, false) {
                for xs in 0..interleave {
                    let tt = vd + reg + spacing * xs;
                    if load {
                        mem!(self.load_lane(addr, size, tt, n));
                    } else {
                        mem!(self.store_lane(addr, size, tt, n));
                    }
                    addr = addr.wrapping_add(1 << size);
                }
            }
        }
        self.neon_writeback(rn, rm, regs as u32 * interleave as u32 * 8)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn neon_all_lanes(&mut self, size: u8, count: u8, step: u8, wide: bool, vd: u8, rn: Reg, rm: Reg) -> Flow {
        let mut addr = self.rv(rn);
        let mut reg = vd;
        for _ in 0..count {
            let v = mem!(self.read_element(addr, size));
            self.neon_dup(size, wide, reg, v);
            addr = addr.wrapping_add(1 << size);
            reg += step;
        }
        self.neon_writeback(rn, rm, (1u32 << size) * count as u32)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn neon_lane(&mut self, load: bool, size: u8, count: u8, step: u8, index: u8, vd: u8, rn: Reg, rm: Reg) -> Flow {
        let mut addr = self.rv(rn);
        let mut reg = vd;
        for _ in 0..count {
            if load {
                mem!(self.load_lane(addr, size, reg, index as usize));
            } else {
                mem!(self.store_lane(addr, size, reg, index as usize));
            }
            addr = addr.wrapping_add(1 << size);
            reg += step;
        }
        self.neon_writeback(rn, rm, (count as u32) << size)
    }
}
