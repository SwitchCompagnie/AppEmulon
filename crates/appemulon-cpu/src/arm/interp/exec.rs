use super::alu::{add_with_carry, parallel, shift_c, signed_sat, unsigned_sat};
use super::{Flow, Interp, Stop};
use crate::arm::ir::*;
use crate::arm::mem::MemFault;
use crate::arm::state::{Exclusive, MRS_MASK};

const ALIGNMENT_EXCEPTION: u32 = 4;
const BKPT_EXCEPTION: u32 = 7;

macro_rules! mem {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Flow::Exit(Stop::Fault(f)),
        }
    };
}

fn half(v: u32, top: bool) -> i64 {
    (if top { (v >> 16) as i16 } else { v as i16 }) as i64
}

impl Interp {
    #[inline(always)]
    pub(crate) fn rv(&self, r: Reg) -> u32 {
        if r == PC {
            self.st.r[15].wrapping_add(if self.st.thumb { 4 } else { 8 })
        } else {
            self.st.r[r as usize]
        }
    }

    #[inline(always)]
    pub(crate) fn base(&self, r: Reg) -> u32 {
        if r == PC {
            self.rv(PC) & !3
        } else {
            self.st.r[r as usize]
        }
    }

    fn next_pc(&self, len: u8) -> u32 {
        self.st.r[15].wrapping_add(len as u32)
    }

    fn link_value(&self, len: u8) -> u32 {
        self.next_pc(len) | self.st.thumb as u32
    }

    pub(crate) fn bx_write(&mut self, v: u32) -> Flow {
        self.st.thumb = v & 1 != 0;
        self.st.r[15] = v & !1;
        Flow::Jump
    }

    fn branch_write(&mut self, v: u32) -> Flow {
        self.st.r[15] = if self.st.thumb { v & !1 } else { v & !3 };
        Flow::Jump
    }

    fn alu_write(&mut self, rd: Reg, v: u32) -> Flow {
        if rd == PC {
            if self.st.thumb {
                self.branch_write(v)
            } else {
                self.bx_write(v)
            }
        } else {
            self.st.r[rd as usize] = v;
            Flow::Next
        }
    }

    pub(crate) fn load_write(&mut self, rt: Reg, v: u32) -> Flow {
        if rt == PC {
            self.bx_write(v)
        } else {
            self.st.r[rt as usize] = v;
            Flow::Next
        }
    }

    pub(crate) fn set(&mut self, r: Reg, v: u32) {
        if r == PC {
            self.st.r[15] = if self.st.thumb { v & !1 } else { v & !3 };
            self.jumped = true;
        } else {
            self.st.r[r as usize] = v;
        }
    }

    fn operand(&self, o: Operand) -> (u32, bool) {
        match o {
            Operand::Imm { value, carry } => (value, carry.unwrap_or(self.st.c)),
            Operand::Reg { rm, shift, amount } => shift_c(self.rv(rm), shift, amount as u32, self.st.c),
            Operand::RegShift { rm, shift, rs } => shift_c(self.rv(rm), shift, self.rv(rs) & 0xff, self.st.c),
        }
    }

    fn offset(&self, o: Offset) -> u32 {
        match o {
            Offset::Imm(v) => v,
            Offset::Reg { rm, shift, amount } => shift_c(self.rv(rm), shift, amount as u32, self.st.c).0,
        }
    }

    fn address(&self, a: &Addressing) -> (u32, u32) {
        let base = match a.offset {
            Offset::Imm(_) => self.base(a.rn),
            Offset::Reg { .. } => self.rv(a.rn),
        };
        let off = self.offset(a.offset);
        let target = if a.add { base.wrapping_add(off) } else { base.wrapping_sub(off) };
        (if a.index { target } else { base }, target)
    }

    #[inline(always)]
    pub(crate) fn exec(&mut self, i: &Instr) -> Flow {
        match i.op {
            Op::Alu { op, s, rd, rn, operand } => self.alu(op, s, rd, rn, operand),
            Op::Movw { rd, imm } => {
                self.set(rd, imm as u32);
                Flow::Next
            }
            Op::Movt { rd, imm } => {
                let v = (self.rv(rd) & 0xffff) | (imm as u32) << 16;
                self.set(rd, v);
                Flow::Next
            }
            Op::Mul { op, s, rd, rn, rm, ra } => {
                let p = self.rv(rn).wrapping_mul(self.rv(rm));
                let v = match op {
                    MulOp::Mul => p,
                    MulOp::Mla => p.wrapping_add(self.rv(ra)),
                    MulOp::Mls => self.rv(ra).wrapping_sub(p),
                };
                if s {
                    self.st.set_nz(v);
                }
                self.set(rd, v);
                Flow::Next
            }
            Op::MulLong { op, s, rdlo, rdhi, rn, rm } => {
                let (a, b) = (self.rv(rn), self.rv(rm));
                let acc = (self.rv(rdhi) as u64) << 32 | self.rv(rdlo) as u64;
                let v = match op {
                    MulLongOp::Umull => a as u64 * b as u64,
                    MulLongOp::Umlal => (a as u64 * b as u64).wrapping_add(acc),
                    MulLongOp::Smull => (a as i32 as i64 * b as i32 as i64) as u64,
                    MulLongOp::Smlal => ((a as i32 as i64 * b as i32 as i64) as u64).wrapping_add(acc),
                    MulLongOp::Umaal => a as u64 * b as u64 + self.rv(rdhi) as u64 + self.rv(rdlo) as u64,
                };
                if s {
                    self.st.n = (v as i64) < 0;
                    self.st.z = v == 0;
                }
                self.set(rdlo, v as u32);
                self.set(rdhi, (v >> 32) as u32);
                Flow::Next
            }
            Op::MulHalf { op, rd, rn, rm, ra, n_top, m_top } => {
                let (a, b) = (self.rv(rn), self.rv(rm));
                match op {
                    HalfMulOp::Smla | HalfMulOp::Smul => {
                        let p = half(a, n_top) * half(b, m_top);
                        let v = if op == HalfMulOp::Smla { p + self.rv(ra) as i32 as i64 } else { p };
                        if v != v as i32 as i64 {
                            self.st.q = true;
                        }
                        self.set(rd, v as u32);
                    }
                    HalfMulOp::Smlaw | HalfMulOp::Smulw => {
                        let p = (a as i32 as i64 * half(b, m_top)) >> 16;
                        let v = if op == HalfMulOp::Smlaw { p + self.rv(ra) as i32 as i64 } else { p };
                        if v != v as i32 as i64 {
                            self.st.q = true;
                        }
                        self.set(rd, v as u32);
                    }
                    HalfMulOp::Smlal => {
                        let acc = ((self.rv(rd) as u64) << 32 | self.rv(ra) as u64) as i64;
                        let v = acc.wrapping_add(half(a, n_top) * half(b, m_top)) as u64;
                        self.set(ra, v as u32);
                        self.set(rd, (v >> 32) as u32);
                    }
                }
                Flow::Next
            }
            Op::MulDual { sub, swap, rd, rn, rm, ra } => {
                let (a, b) = (self.rv(rn), self.rv(rm));
                let b = if swap { b.rotate_right(16) } else { b };
                let (p1, p2) = (half(a, false) * half(b, false), half(a, true) * half(b, true));
                let v = if sub { p1 - p2 } else { p1 + p2 } + ra.map_or(0, |r| self.rv(r) as i32 as i64);
                if v != v as i32 as i64 {
                    self.st.q = true;
                }
                self.set(rd, v as u32);
                Flow::Next
            }
            Op::MulDualLong { sub, swap, rdlo, rdhi, rn, rm } => {
                let (a, b) = (self.rv(rn), self.rv(rm));
                let b = if swap { b.rotate_right(16) } else { b };
                let (p1, p2) = (half(a, false) * half(b, false), half(a, true) * half(b, true));
                let acc = ((self.rv(rdhi) as u64) << 32 | self.rv(rdlo) as u64) as i64;
                let v = acc.wrapping_add(if sub { p1 - p2 } else { p1 + p2 }) as u64;
                self.set(rdlo, v as u32);
                self.set(rdhi, (v >> 32) as u32);
                Flow::Next
            }
            Op::MulMost { sub, round, rd, rn, rm, ra } => {
                let p = self.rv(rn) as i32 as i64 * self.rv(rm) as i32 as i64;
                let acc = ra.map_or(0, |r| (self.rv(r) as i32 as i64) << 32);
                let mut v = if sub { acc.wrapping_sub(p) } else { acc.wrapping_add(p) };
                if round {
                    v = v.wrapping_add(0x8000_0000);
                }
                self.set(rd, (v >> 32) as u32);
                Flow::Next
            }
            Op::Div { signed, rd, rn, rm } => {
                let (a, b) = (self.rv(rn), self.rv(rm));
                let v = match (b, signed) {
                    (0, _) => 0,
                    (_, true) => (a as i32).wrapping_div(b as i32) as u32,
                    (_, false) => a / b,
                };
                self.set(rd, v);
                Flow::Next
            }
            Op::Sat { op, rd, rn, rm } => {
                let (a, b) = (self.rv(rm) as i32 as i64, self.rv(rn) as i32 as i64);
                let (b, q1) = match op {
                    SatOp::Qdadd | SatOp::Qdsub => signed_sat(2 * b, 32),
                    _ => (b as u32, false),
                };
                let b = b as i32 as i64;
                let (v, q2) = signed_sat(if matches!(op, SatOp::Qadd | SatOp::Qdadd) { a + b } else { a - b }, 32);
                if q1 || q2 {
                    self.st.q = true;
                }
                self.set(rd, v);
                Flow::Next
            }
            Op::SatImm { signed, rd, bits, rn, shift, amount } => {
                let v = shift_c(self.rv(rn), shift, amount as u32, false).0 as i32 as i64;
                let (v, q) = if signed { signed_sat(v, bits as u32) } else { unsigned_sat(v, bits as u32) };
                if q {
                    self.st.q = true;
                }
                self.set(rd, v);
                Flow::Next
            }
            Op::Sat16 { signed, rd, bits, rn } => {
                let a = self.rv(rn);
                let mut out = 0;
                for i in 0..2 {
                    let lane = half(a, i == 1);
                    let (v, q) = if signed { signed_sat(lane, bits as u32) } else { unsigned_sat(lane, bits as u32) };
                    if q {
                        self.st.q = true;
                    }
                    out |= (v & 0xffff) << (16 * i);
                }
                self.set(rd, out);
                Flow::Next
            }
            Op::Parallel { op, kind, rd, rn, rm } => {
                let (v, ge) = parallel(op, kind, self.rv(rn), self.rv(rm), self.st.ge);
                self.st.ge = ge;
                self.set(rd, v);
                Flow::Next
            }
            Op::Extend { op, rd, rn, rm, rotate } => {
                let x = self.rv(rm).rotate_right(rotate as u32);
                let add = rn.map_or(0, |r| self.rv(r));
                let v = match op {
                    ExtendOp::Sxtb => (x as i8 as i32 as u32).wrapping_add(add),
                    ExtendOp::Sxth => (x as i16 as i32 as u32).wrapping_add(add),
                    ExtendOp::Uxtb => (x & 0xff).wrapping_add(add),
                    ExtendOp::Uxth => (x & 0xffff).wrapping_add(add),
                    ExtendOp::Sxtb16 | ExtendOp::Uxtb16 => {
                        let ext = |b: u32| if op == ExtendOp::Sxtb16 { b as u8 as i8 as i32 as u32 } else { b & 0xff };
                        let lo = ext(x).wrapping_add(add) & 0xffff;
                        let hi = ext(x >> 16).wrapping_add(add >> 16) & 0xffff;
                        lo | hi << 16
                    }
                };
                self.set(rd, v);
                Flow::Next
            }
            Op::Pkh { top, rd, rn, rm, amount } => {
                let (a, b) = (self.rv(rn), self.rv(rm));
                let v = if top {
                    (a & 0xffff_0000) | (shift_c(b, Shift::Asr, amount as u32, false).0 & 0xffff)
                } else {
                    (a & 0xffff) | (shift_c(b, Shift::Lsl, amount as u32, false).0 & 0xffff_0000)
                };
                self.set(rd, v);
                Flow::Next
            }
            Op::Sel { rd, rn, rm } => {
                let (a, b) = (self.rv(rn), self.rv(rm));
                let mask = (0..4).fold(0u32, |m, i| if self.st.ge & (1 << i) != 0 { m | 0xff << (8 * i) } else { m });
                self.set(rd, (a & mask) | (b & !mask));
                Flow::Next
            }
            Op::Rev { op, rd, rm } => {
                let x = self.rv(rm);
                let v = match op {
                    RevOp::Rev => x.swap_bytes(),
                    RevOp::Rev16 => ((x >> 8) & 0x00ff_00ff) | ((x << 8) & 0xff00_ff00),
                    RevOp::Revsh => (x as u16).swap_bytes() as i16 as i32 as u32,
                    RevOp::Rbit => x.reverse_bits(),
                };
                self.set(rd, v);
                Flow::Next
            }
            Op::Clz { rd, rm } => {
                let v = self.rv(rm).leading_zeros();
                self.set(rd, v);
                Flow::Next
            }
            Op::Usad8 { rd, rn, rm, ra } => {
                let (a, b) = (self.rv(rn), self.rv(rm));
                let sum = (0..4).map(|i| ((a >> (8 * i)) & 0xff).abs_diff((b >> (8 * i)) & 0xff)).sum::<u32>();
                let v = sum.wrapping_add(ra.map_or(0, |r| self.rv(r)));
                self.set(rd, v);
                Flow::Next
            }
            Op::Bfi { rd, rn, lsb, msb } => {
                let mask = (((1u64 << (msb - lsb + 1)) - 1) << lsb) as u32;
                let src = rn.map_or(0, |r| self.rv(r)) << lsb;
                let v = (self.rv(rd) & !mask) | (src & mask);
                self.set(rd, v);
                Flow::Next
            }
            Op::Bfx { signed, rd, rn, lsb, width } => {
                let x = self.rv(rn);
                let up = x << (32 - lsb as u32 - width as u32);
                let v = if signed { ((up as i32) >> (32 - width as u32)) as u32 } else { ((up as u64) >> (32 - width as u32)) as u32 };
                self.set(rd, v);
                Flow::Next
            }
            Op::LoadStore { op, rt, addr, .. } => self.load_store(op, rt, &addr),
            Op::LoadStoreDual { load, rt, rt2, addr } => self.load_store_dual(load, rt, rt2, &addr),
            Op::Block { load, rn, list, mode, writeback } => self.block(load, rn, list, mode, writeback),
            Op::Swap { byte, rt, rt2, rn } => {
                let a = self.rv(rn);
                if !byte && a & 3 != 0 {
                    return Flow::Exit(Stop::Exception(ALIGNMENT_EXCEPTION));
                }
                let old = mem!(if byte { self.mem.read8(a) } else { self.mem.read32(a) });
                let new = self.rv(rt2);
                mem!(if byte { self.mem.write8(a, new) } else { self.mem.write32(a, new) });
                self.set(rt, old);
                Flow::Next
            }
            Op::LoadExclusive { size, rt, rt2, rn, imm } => {
                let a = self.base(rn).wrapping_add(imm);
                if a & (size.bytes() - 1) != 0 {
                    return Flow::Exit(Stop::Exception(ALIGNMENT_EXCEPTION));
                }
                let v = mem!(self.read_sized(size, a));
                self.st.monitor = Some(Exclusive { addr: a, value: v });
                if size == MemSize::Double {
                    self.set(rt2, (v >> 32) as u32);
                }
                self.load_write(rt, v as u32)
            }
            Op::StoreExclusive { size, rd, rt, rt2, rn, imm } => {
                let a = self.base(rn).wrapping_add(imm);
                let status = match self.st.monitor {
                    Some(m) if m.addr == a => {
                        if a & (size.bytes() - 1) != 0 {
                            return Flow::Exit(Stop::Exception(ALIGNMENT_EXCEPTION));
                        }
                        let old = mem!(self.read_sized(size, a));
                        let expected = if size == MemSize::Double { m.value } else { m.value & (u64::MAX >> (64 - 8 * size.bytes())) };
                        let new = if size == MemSize::Double { (self.rv(rt2) as u64) << 32 | self.rv(rt) as u64 } else { self.rv(rt) as u64 };
                        let ok = old == expected;
                        mem!(self.write_sized(size, a, if ok { new } else { old }));
                        !ok as u32
                    }
                    _ => 1,
                };
                self.st.monitor = None;
                self.set(rd, status);
                Flow::Next
            }
            Op::ClearExclusive => {
                self.st.monitor = None;
                Flow::Next
            }
            Op::Branch { target, link } => {
                if link {
                    let lr = self.link_value(i.len);
                    self.set(LR, lr);
                }
                self.st.r[15] = target;
                Flow::Jump
            }
            Op::BranchLinkExchange { target } => {
                let lr = self.link_value(i.len);
                self.set(LR, lr);
                self.st.thumb = !self.st.thumb;
                self.st.r[15] = target;
                Flow::Jump
            }
            Op::BranchExchange { target } => self.bx_write(target),
            Op::Bx { rm, link } => {
                let target = self.rv(rm);
                if link {
                    let lr = self.link_value(i.len);
                    self.set(LR, lr);
                }
                self.bx_write(target)
            }
            Op::CompareBranch { nonzero, rn, target } => {
                if (self.rv(rn) != 0) == nonzero {
                    self.st.r[15] = target;
                    Flow::Jump
                } else {
                    Flow::Next
                }
            }
            Op::TableBranch { half, rn, rm } => {
                let (base, index) = (self.rv(rn), self.rv(rm));
                let offset = if half { mem!(self.mem.read16(base.wrapping_add(index << 1))) } else { mem!(self.mem.read8(base.wrapping_add(index))) };
                let target = self.rv(PC).wrapping_add(offset << 1);
                self.st.r[15] = target;
                Flow::Jump
            }
            Op::It { firstcond, mask } => {
                self.st.it = firstcond << 4 | mask;
                Flow::Next
            }
            Op::Mrs { rd } => {
                let v = self.st.cpsr() & MRS_MASK;
                self.set(rd, v);
                Flow::Next
            }
            Op::Msr { nzcvq, ge, src } => {
                let v = match src {
                    MsrSource::Imm(v) => v,
                    MsrSource::Reg(r) => self.rv(r),
                };
                if nzcvq {
                    self.st.set_nzcvq(v);
                }
                if ge {
                    self.st.ge = ((v >> 16) & 0xf) as u8;
                }
                Flow::Next
            }
            Op::SetEnd { big } => {
                if big {
                    Flow::Exit(Stop::Undefined)
                } else {
                    Flow::Next
                }
            }
            Op::Hint(h) => match h {
                Hint::Yield | Hint::Wfe | Hint::Wfi => {
                    self.st.r[15] = self.next_pc(i.len);
                    Flow::Exit(Stop::Yield)
                }
                Hint::Nop | Hint::Sev | Hint::Barrier | Hint::Preload => Flow::Next,
            },
            Op::Svc { imm } => {
                self.st.r[15] = self.next_pc(i.len);
                Flow::Exit(Stop::Svc(if self.st.thumb { (imm & 0xff) | 0x0100_0000 } else { imm }))
            }
            Op::Bkpt { .. } => Flow::Exit(Stop::Exception(BKPT_EXCEPTION)),
            Op::Mrc { rt, reg } => {
                let v = match reg {
                    SysReg::Tpidruro => self.st.tpidruro,
                    SysReg::Tpidrurw => self.st.tpidrurw,
                    SysReg::Barrier => return Flow::Exit(Stop::Undefined),
                };
                self.set(rt, v);
                Flow::Next
            }
            Op::Mcr { rt, reg } => {
                match reg {
                    SysReg::Tpidrurw => self.st.tpidrurw = self.rv(rt),
                    SysReg::Barrier => {}
                    SysReg::Tpidruro => return Flow::Exit(Stop::Undefined),
                }
                Flow::Next
            }
            Op::Vfp(op) => self.exec_vfp(op),
            Op::Neon(op) => self.exec_neon(op),
            Op::Undefined | Op::Unsupported => Flow::Exit(Stop::Undefined),
        }
    }

    fn alu(&mut self, op: AluOp, s: bool, rd: Reg, rn: Reg, operand: Operand) -> Flow {
        let (b, carry) = self.operand(operand);
        let a = self.rv(rn);
        let c = self.st.c;
        let (v, c, ov) = match op {
            AluOp::And | AluOp::Tst => (a & b, carry, self.st.v),
            AluOp::Eor | AluOp::Teq => (a ^ b, carry, self.st.v),
            AluOp::Orr => (a | b, carry, self.st.v),
            AluOp::Orn => (a | !b, carry, self.st.v),
            AluOp::Bic => (a & !b, carry, self.st.v),
            AluOp::Mov => (b, carry, self.st.v),
            AluOp::Mvn => (!b, carry, self.st.v),
            AluOp::Add | AluOp::Cmn => add_with_carry(a, b, false),
            AluOp::Adc => add_with_carry(a, b, c),
            AluOp::Sub | AluOp::Cmp => add_with_carry(a, !b, true),
            AluOp::Sbc => add_with_carry(a, !b, c),
            AluOp::Rsb => add_with_carry(b, !a, true),
            AluOp::Rsc => add_with_carry(b, !a, c),
        };
        if s {
            self.st.set_nz(v);
            self.st.c = c;
            self.st.v = ov;
        }
        if op.is_test() {
            Flow::Next
        } else {
            self.alu_write(rd, v)
        }
    }

    fn read_sized(&mut self, size: MemSize, a: u32) -> Result<u64, MemFault> {
        match size {
            MemSize::Byte => self.mem.read8(a).map(|v| v as u64),
            MemSize::Half => self.mem.read16(a).map(|v| v as u64),
            MemSize::Word => self.mem.read32(a).map(|v| v as u64),
            MemSize::Double => self.mem.read64(a),
        }
    }

    fn write_sized(&mut self, size: MemSize, a: u32, v: u64) -> Result<(), MemFault> {
        match size {
            MemSize::Byte => self.mem.write8(a, v as u32),
            MemSize::Half => self.mem.write16(a, v as u32),
            MemSize::Word => self.mem.write32(a, v as u32),
            MemSize::Double => self.mem.write64(a, v),
        }
    }

    fn load_store(&mut self, op: LoadStoreOp, rt: Reg, addr: &Addressing) -> Flow {
        let (a, wb) = self.address(addr);
        if op.is_load() {
            let v = mem!(match op {
                LoadStoreOp::Ldr => self.mem.read32(a),
                LoadStoreOp::Ldrb => self.mem.read8(a),
                LoadStoreOp::Ldrh => self.mem.read16(a),
                LoadStoreOp::Ldrsb => self.mem.read8(a).map(|v| v as i8 as i32 as u32),
                _ => self.mem.read16(a).map(|v| v as i16 as i32 as u32),
            });
            if addr.writeback {
                self.set(addr.rn, wb);
            }
            self.load_write(rt, v)
        } else {
            let v = self.rv(rt);
            mem!(match op {
                LoadStoreOp::Str => self.mem.write32(a, v),
                LoadStoreOp::Strb => self.mem.write8(a, v),
                _ => self.mem.write16(a, v),
            });
            if addr.writeback {
                self.set(addr.rn, wb);
            }
            Flow::Next
        }
    }

    fn load_store_dual(&mut self, load: bool, rt: Reg, rt2: Reg, addr: &Addressing) -> Flow {
        let (a, wb) = self.address(addr);
        let a2 = a.wrapping_add(4);
        if load {
            let lo = mem!(self.mem.read32(a));
            if rt != PC {
                self.set(rt, lo);
            }
            let hi = mem!(self.mem.read32(a2));
            if rt == PC {
                self.set(rt, lo);
            }
            self.set(rt2, hi);
            if addr.writeback {
                let wb = if addr.index {
                    wb
                } else {
                    let off = self.offset(addr.offset);
                    if addr.add {
                        a.wrapping_add(off)
                    } else {
                        a.wrapping_sub(off)
                    }
                };
                self.set(addr.rn, wb);
            }
            Flow::Next
        } else {
            mem!(self.mem.check_write(a, 4));
            mem!(self.mem.check_write(a2, 4));
            let (lo, hi) = (self.rv(rt), self.rv(rt2));
            mem!(self.mem.write32(a, lo));
            mem!(self.mem.write32(a2, hi));
            if addr.writeback {
                self.set(addr.rn, wb);
            }
            Flow::Next
        }
    }

    fn block(&mut self, load: bool, rn: Reg, list: u16, mode: BlockMode, writeback: bool) -> Flow {
        let base = self.rv(rn);
        let size = list.count_ones() * 4;
        let (start, wb) = match mode {
            BlockMode::Ia => (base, base.wrapping_add(size)),
            BlockMode::Ib => (base.wrapping_add(4), base.wrapping_add(size)),
            BlockMode::Da => (base.wrapping_sub(size).wrapping_add(4), base.wrapping_sub(size)),
            BlockMode::Db => (base.wrapping_sub(size), base.wrapping_sub(size)),
        };
        if load {
            let (mut loaded_base, mut loaded_pc) = (None, 0);
            let mut at = start;
            for r in 0..16u8 {
                if list & (1 << r) != 0 {
                    let v = mem!(self.mem.read32(at));
                    at = at.wrapping_add(4);
                    if r == rn {
                        loaded_base = Some(v);
                    } else if r == PC {
                        loaded_pc = v;
                    } else {
                        self.st.r[r as usize] = v;
                    }
                }
            }
            if writeback {
                self.set(rn, wb);
            }
            if let Some(v) = loaded_base {
                self.st.r[rn as usize] = v;
            }
            if list & 0x8000 != 0 {
                return self.bx_write(loaded_pc);
            }
            Flow::Next
        } else {
            let mut at = start;
            for _ in 0..list.count_ones() {
                mem!(self.mem.check_write(at, 4));
                at = at.wrapping_add(4);
            }
            let mut at = start;
            for r in 0..16u8 {
                if list & (1 << r) != 0 {
                    let v = self.rv(r);
                    mem!(self.mem.write32(at, v));
                    at = at.wrapping_add(4);
                }
            }
            if writeback {
                self.set(rn, wb);
            }
            Flow::Next
        }
    }
}
