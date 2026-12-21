mod alu;
mod asm;
mod context;
mod fp;
mod mem;
mod permute;
mod vec;

use super::front::{allocate, Alloc};
use super::host::{Counter, Emitted, Env, Host};
use super::ir::{Block, Body, Exit, Ind, Uop, D, V};
use super::layout::*;
use crate::arm::ir::{Cond, HalfMulOp, Instr, Op};
use crate::arm::state::ArmState;
use asm::*;
use context::*;

const TEMP: [Gp; 4] = [RSI, RDI, R8, R9];
const SLOTS: [Gp; 6] = [RBP, R12, R13, R14, R10, R11];
const STATE: Gp = RBX;
const CTX: Gp = R15;

type Enter = unsafe extern "sysv64" fn(*mut ArmState, *mut u8, u64) -> u32;

pub struct X64;

impl Host for X64 {
    type Stubs = u64;
    type Jump = [u8; 5];

    fn stubs(base: u64) -> (Vec<u8>, u64) {
        let (code, epilogue) = trampoline(base);
        (code, base + epilogue as u64)
    }

    fn init_context(ctx: *mut u8) {
        context::init(ctx);
    }

    fn takes(op: &Op) -> bool {
        match op {
            Op::Neon(n) => permute::takes(n) || vec::takes_float(n),
            _ => matches!(op, Op::LoadExclusive { .. } | Op::StoreExclusive { .. } | Op::ClearExclusive | Op::MulHalf { op: HalfMulOp::Smla, .. }),
        }
    }

    fn emit(base: u64, env: &Env<u64>, block: &Block, helper: &mut dyn FnMut(Instr) -> u32, counter: Option<Counter>) -> Emitted {
        Emitter::emit(base, env, block, helper, counter)
    }

    fn jump(from: u64, to: u64) -> [u8; 5] {
        let r = Self::relink(from + 1, to);
        [0xe9, r[0], r[1], r[2], r[3]]
    }

    fn relink(site: u64, to: u64) -> [u8; 4] {
        ((to as i64 - (site as i64 + 4)) as i32).to_le_bytes()
    }

    unsafe fn enter(stubs: *const u8, st: *mut ArmState, ctx: *mut u8, entry: u64) -> u32 {
        let enter: Enter = unsafe { std::mem::transmute::<*const u8, Enter>(stubs) };
        unsafe { enter(st, ctx, entry) }
    }
}

unsafe extern "sysv64" fn helper_interp(ctx: *mut u8, idx: u32) -> u32 {
    unsafe { super::run_helper(ctx, idx) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hf {
    No,
    Add,
    Sub,
    Logic,
}

#[derive(Clone, Copy, Debug)]
enum Loc {
    G(Gp),
    M(Mem),
    I(u32),
}

enum Cold {
    Slow { at: Label, insn: usize, dirty: u16, resume: Label },
    Link { at: Label, site: usize, pc: u32, thumb: bool, it: u8 },
    Stop { at: Label },
}

fn trampoline(base: u64) -> (Vec<u8>, usize) {
    let mut a = Asm::new(base);
    for r in [RBP, RBX, R12, R13, R14, R15] {
        a.push(r);
    }
    a.alu_i(Alu::Sub, W::Q, RSP, 8);
    a.load(W::Q, RBX, RDI);
    a.load(W::Q, R15, RSI);
    a.ldmxcsr(Mem::at(R15, CTX_MXCSR));
    a.jmp_rm(RDX);
    let epilogue = a.pos();
    a.alu_i(Alu::Add, W::Q, RSP, 8);
    for r in [R15, R14, R13, R12, RBX, RBP] {
        a.pop(r);
    }
    a.ret();
    (a.finish(), epilogue)
}

pub(super) fn st(off: usize) -> Mem {
    Mem::at(STATE, off as i32)
}

fn reg_mem(r: u8) -> Mem {
    st(OFF_R + 4 * r as usize)
}

fn fmem(f: u16) -> Mem {
    st(OFF_D + f as usize)
}

struct Emitter<'a> {
    a: Asm,
    env: &'a Env<u64>,
    b: &'a Block,
    alloc: Alloc,
    dirty: u16,
    hf: Hf,
    cold: Vec<Cold>,
    insn: usize,
    end: Label,
    helper_ids: Vec<Option<u32>>,
    arena: &'a mut dyn FnMut(Instr) -> u32,
    counter: Option<Counter>,
    sse41: bool,
    sites: Vec<(usize, usize)>,
}

impl<'a> Emitter<'a> {
    fn emit(base: u64, env: &'a Env<u64>, b: &'a Block, arena: &'a mut dyn FnMut(Instr) -> u32, counter: Option<Counter>) -> Emitted {
        let mut a = Asm::new(base);
        let end = a.label();
        let mut e = Emitter {
            a,
            env,
            b,
            alloc: allocate(b, SLOTS.len()),
            dirty: 0,
            hf: Hf::No,
            cold: Vec::new(),
            insn: 0,
            end,
            helper_ids: vec![None; b.insns.len()],
            arena,
            counter,
            sse41: std::arch::is_x86_feature_detected!("sse4.1"),
            sites: Vec::new(),
        };
        e.body();
        let dispatch = e.cold_code();
        let sites = std::mem::take(&mut e.sites);
        Emitted { code: e.a.finish(), dispatch, sites }
    }

    fn body(&mut self) {
        self.a.load(W::Q, RAX, Mem::at(CTX, CTX_STOP));
        self.a.alu_i(Alu::Cmp, W::B, Mem::at(RAX, 0), 0);
        let stop = self.a.label();
        self.a.jcc(Cc::Ne, stop);
        self.cold.push(Cold::Stop { at: stop });
        if let Some(c) = self.counter {
            self.a.mov_imm64(RAX, c.at);
            self.a.alu_i(Alu::Add, W::Q, Mem::at(RAX, 0), c.bytes as i32);
        }
        for (r, s) in self.alloc.regs() {
            if self.alloc.load & (1 << r) != 0 {
                self.a.load(W::D, SLOTS[s as usize], reg_mem(r));
            }
        }
        for i in 0..self.b.insns.len() {
            self.insn = i;
            self.instruction();
        }
        if let Some((pc, it)) = self.b.fallthrough() {
            self.writeback(self.dirty);
            self.jump_exit(pc, self.b.thumb, it);
        }
    }

    fn cur(&self) -> &'a super::ir::Insn {
        &self.b.insns[self.insn]
    }

    fn instruction(&mut self) {
        let insn = self.cur();
        if self.env.count {
            self.a.load(W::Q, RAX, Mem::at(CTX, CTX_ICOUNT));
            self.a.lea(W::Q, RAX, Mem::at(RAX, 1));
            self.a.mov(W::Q, Mem::at(CTX, CTX_ICOUNT), RAX);
        }
        let uops = match &insn.body {
            Body::Helper => {
                self.helper_call(self.insn, self.dirty);
                self.reload();
                self.dirty = 0;
                self.hf = Hf::No;
                return;
            }
            Body::Native(u) => u,
        };
        self.end = self.a.label();
        let dirty0 = self.dirty;
        if insn.cond != Cond::Al {
            let end = self.end;
            self.cond_skip(insn.cond, end);
        }
        let hf_test = self.hf;
        for (k, u) in uops.iter().enumerate() {
            let mask = insn.flags.get(k).copied().unwrap_or(0);
            self.uop(u, mask);
        }
        let end = self.end;
        self.a.bind(end);
        self.dirty |= dirty0;
        if insn.cond != Cond::Al && self.hf != hf_test {
            self.hf = Hf::No;
        }
        if uops.iter().any(|u| u.guarded()) {
            self.hf = Hf::No;
        }
    }

    fn uop(&mut self, u: &Uop, mask: u8) {
        match *u {
            Uop::Exit(e) => self.exit(e),
            Uop::CondExit { s, nonzero, exit } => self.cond_exit(s, nonzero, exit),
            Uop::Load { .. } | Uop::Store { .. } | Uop::Load64 { .. } | Uop::Store64 { .. } | Uop::Multi { .. } | Uop::LoadF { .. } | Uop::StoreF { .. } => self.memory(u),
            Uop::LoadEx { .. } | Uop::StoreEx { .. } | Uop::ClearEx => self.exclusive(u),
            Uop::FArith { .. }
            | Uop::FUnary { .. }
            | Uop::FMov { .. }
            | Uop::FImm { .. }
            | Uop::FCmp { .. }
            | Uop::FCvt { .. }
            | Uop::FFromInt { .. }
            | Uop::FToInt { .. }
            | Uop::FpscrFlags
            | Uop::GetS { .. }
            | Uop::SetS { .. }
            | Uop::GetLane { .. }
            | Uop::SetLane { .. } => self.float(u, mask),
            Uop::Vec { .. } | Uop::VecScalar { .. } | Uop::VecImm { .. } | Uop::VecMisc { .. } | Uop::VecTrn { .. } | Uop::VecDup { .. } | Uop::VecDupLane { .. } => self.vector(u),
            Uop::MulMost { .. } => self.mul_most(u),
            Uop::Neon(n) if vec::takes_float(&n) => self.float_neon(n),
            Uop::Neon(n) => self.permute(n),
            _ => self.integer(u, mask),
        }
    }

    fn loc(&self, v: V) -> Loc {
        match v {
            V::I(x) => Loc::I(x),
            V::T(t) => Loc::G(TEMP[t as usize]),
            V::R(r) => match self.alloc.slot[r as usize] {
                Some(s) => Loc::G(SLOTS[s as usize]),
                None => Loc::M(reg_mem(r)),
            },
        }
    }

    fn host(&self, d: D) -> Option<Gp> {
        match self.loc(d.v()) {
            Loc::G(g) => Some(g),
            _ => None,
        }
    }

    fn get(&mut self, v: V, r: Gp) {
        match self.loc(v) {
            Loc::G(g) if g == r => {}
            Loc::G(g) => self.a.load(W::D, r, g),
            Loc::M(m) => self.a.load(W::D, r, m),
            Loc::I(x) => self.a.mov_i(W::D, r, x as i32),
        }
    }

    fn put(&mut self, d: D, r: Gp) {
        if let D::R(x) = d {
            if self.alloc.slot[x as usize].is_some() {
                self.dirty |= 1 << x;
            }
        }
        match self.loc(d.v()) {
            Loc::G(g) if g == r => {}
            Loc::G(g) => self.a.load(W::D, g, r),
            Loc::M(m) => self.a.mov(W::D, m, r),
            Loc::I(_) => unreachable!("immediate destination"),
        }
    }

    fn writeback(&mut self, dirty: u16) {
        for (r, s) in self.alloc.regs() {
            if dirty & (1 << r) != 0 {
                self.a.mov(W::D, reg_mem(r), SLOTS[s as usize]);
            }
        }
    }

    fn reload(&mut self) {
        for (r, s) in self.alloc.regs() {
            self.a.load(W::D, SLOTS[s as usize], reg_mem(r));
        }
    }

    fn set_pc(&mut self, pc: u32, thumb: bool, it: u8) {
        self.a.mov_i(W::D, st(OFF_R + 60), pc as i32);
        self.a.mov_i(W::B, st(OFF_THUMB), thumb as i32);
        self.a.mov_i(W::B, st(OFF_IT), it as i32);
    }

    fn leave(&mut self, status: u32) {
        self.a.mov_i(W::D, RAX, status as i32);
        self.a.jmp_abs(self.env.stubs);
    }

    fn helper_index(&mut self, insn: usize) -> u32 {
        if let Some(i) = self.helper_ids[insn] {
            return i;
        }
        let i = (self.arena)(self.b.insns[insn].instr);
        self.helper_ids[insn] = Some(i);
        i
    }

    fn helper_call(&mut self, insn: usize, dirty: u16) {
        let idx = self.helper_index(insn);
        self.writeback(dirty);
        let i = &self.b.insns[insn];
        self.set_pc(i.pc, self.b.thumb, i.it_before);
        self.a.load(W::Q, RDI, CTX);
        self.a.mov_i(W::D, RSI, idx as i32);
        self.a.call_far(helper_interp as *const () as u64);
        self.a.ldmxcsr(Mem::at(CTX, CTX_MXCSR));
        self.a.test(W::D, RAX, RAX);
        self.a.jcc_abs(Cc::Ne, self.env.stubs);
    }

    fn slow(&mut self) -> Label {
        let at = self.a.label();
        self.cold.push(Cold::Slow { at, insn: self.insn, dirty: self.dirty, resume: self.end });
        at
    }

    fn flag_mem(f: u8) -> Mem {
        st(match f {
            8 => OFF_N,
            4 => OFF_Z,
            2 => OFF_C,
            _ => OFF_V,
        })
    }

    fn store_flags(&mut self, mask: u8, mode: Hf) {
        if mask & 8 != 0 {
            self.a.setcc(Cc::S, Self::flag_mem(8));
        }
        if mask & 4 != 0 {
            self.a.setcc(Cc::E, Self::flag_mem(4));
        }
        if mask & 2 != 0 {
            let cc = if mode == Hf::Sub { Cc::Ae } else { Cc::B };
            self.a.setcc(cc, Self::flag_mem(2));
        }
        if mask & 1 != 0 {
            self.a.setcc(Cc::O, Self::flag_mem(1));
        }
    }

    fn host_cc(&self, c: Cond) -> Option<Cc> {
        let common = match c {
            Cond::Eq => Some(Cc::E),
            Cond::Ne => Some(Cc::Ne),
            Cond::Mi => Some(Cc::S),
            Cond::Pl => Some(Cc::Ns),
            _ => None,
        };
        match self.hf {
            Hf::No => None,
            Hf::Logic => common,
            Hf::Add => common.or(match c {
                Cond::Cs => Some(Cc::B),
                Cond::Cc => Some(Cc::Ae),
                Cond::Vs => Some(Cc::O),
                Cond::Vc => Some(Cc::No),
                Cond::Ge => Some(Cc::Ge),
                Cond::Lt => Some(Cc::L),
                Cond::Gt => Some(Cc::G),
                Cond::Le => Some(Cc::Le),
                _ => None,
            }),
            Hf::Sub => common.or(match c {
                Cond::Cs => Some(Cc::Ae),
                Cond::Cc => Some(Cc::B),
                Cond::Vs => Some(Cc::O),
                Cond::Vc => Some(Cc::No),
                Cond::Hi => Some(Cc::A),
                Cond::Ls => Some(Cc::Be),
                Cond::Ge => Some(Cc::Ge),
                Cond::Lt => Some(Cc::L),
                Cond::Gt => Some(Cc::G),
                Cond::Le => Some(Cc::Le),
                _ => None,
            }),
        }
    }

    fn cond_skip(&mut self, c: Cond, skip: Label) {
        if let Some(cc) = self.host_cc(c) {
            self.a.jcc(cc.not(), skip);
            return;
        }
        let byte = |f: u8| Self::flag_mem(f);
        let (fail, test): (Cc, u8) = match c {
            Cond::Eq => (Cc::E, 4),
            Cond::Ne => (Cc::Ne, 4),
            Cond::Cs => (Cc::E, 2),
            Cond::Cc => (Cc::Ne, 2),
            Cond::Mi => (Cc::E, 8),
            Cond::Pl => (Cc::Ne, 8),
            Cond::Vs => (Cc::E, 1),
            Cond::Vc => (Cc::Ne, 1),
            _ => (Cc::O, 0),
        };
        if test != 0 {
            self.a.alu_i(Alu::Cmp, W::B, byte(test), 0);
            self.a.jcc(fail, skip);
        } else {
            match c {
                Cond::Hi | Cond::Ls => {
                    self.a.load(W::B, RAX, byte(2));
                    self.a.alu_r(Alu::Cmp, W::B, RAX, byte(4));
                    self.a.jcc(if c == Cond::Hi { Cc::Be } else { Cc::A }, skip);
                }
                Cond::Ge | Cond::Lt => {
                    self.a.load(W::B, RAX, byte(8));
                    self.a.alu_r(Alu::Cmp, W::B, RAX, byte(1));
                    self.a.jcc(if c == Cond::Ge { Cc::Ne } else { Cc::E }, skip);
                }
                _ => {
                    self.a.load(W::B, RAX, byte(8));
                    self.a.alu_r(Alu::Xor, W::B, RAX, byte(1));
                    self.a.alu_r(Alu::Or, W::B, RAX, byte(4));
                    self.a.jcc(if c == Cond::Gt { Cc::Ne } else { Cc::E }, skip);
                }
            }
        }
        self.hf = Hf::No;
    }

    fn exit(&mut self, e: Exit) {
        let it = self.cur().it_after;
        self.writeback(self.dirty);
        match e {
            Exit::Jump { pc, thumb } => self.jump_exit(pc, thumb, it),
            Exit::Indirect { v, kind } => self.indirect(v, kind, it),
            Exit::Svc(code) => {
                let next = self.cur().next();
                self.set_pc(next, self.b.thumb, it);
                self.a.mov_i(W::D, Mem::at(CTX, CTX_SVC), code as i32);
                self.leave(ST_SVC);
            }
            Exit::Yield => {
                let next = self.cur().next();
                self.set_pc(next, self.b.thumb, it);
                self.leave(ST_YIELD);
            }
        }
    }

    fn cond_exit(&mut self, s: V, nonzero: bool, exit: Exit) {
        let skip = self.a.label();
        match self.loc(s) {
            Loc::I(x) => {
                if (x != 0) != nonzero {
                    return;
                }
            }
            Loc::G(g) => {
                self.a.test(W::D, g, g);
                self.a.jcc(if nonzero { Cc::E } else { Cc::Ne }, skip);
            }
            Loc::M(m) => {
                self.a.alu_i(Alu::Cmp, W::D, m, 0);
                self.a.jcc(if nonzero { Cc::E } else { Cc::Ne }, skip);
            }
        }
        self.exit(exit);
        self.a.bind(skip);
        self.hf = Hf::No;
    }

    fn jump_exit(&mut self, pc: u32, thumb: bool, it: u8) {
        if self.env.chain {
            let at = self.a.label();
            let site = self.a.pos() + 1;
            self.a.jmp(at);
            self.cold.push(Cold::Link { at, site, pc, thumb, it });
        } else {
            self.set_pc(pc, thumb, it);
            self.leave(ST_DISPATCH);
        }
    }

    fn indirect(&mut self, v: V, kind: Ind, it: u8) {
        self.get(v, RAX);
        match kind {
            Ind::Bx => {
                self.a.load(W::D, RCX, RAX);
                self.a.alu_i(Alu::And, W::D, RCX, -2);
                self.a.alu_i(Alu::And, W::D, RAX, 1);
                self.a.shift_i(Shf::Shl, W::Q, RAX, 32);
                self.a.alu(Alu::Or, W::Q, RAX, RCX);
            }
            Ind::Thumb => {
                self.a.alu_i(Alu::And, W::D, RAX, -2);
                self.a.bt_op(5, W::Q, RAX, 32);
            }
        }
        if it != 0 {
            self.a.mov_imm64(RCX, (it as u64) << 40);
            self.a.alu(Alu::Or, W::Q, RAX, RCX);
        }
        if self.env.chain {
            self.a.load(W::D, RCX, RAX);
            self.a.shift_i(Shf::Shr, W::D, RCX, 1);
            self.a.alu_i(Alu::And, W::D, RCX, LUT_MASK as i32);
            self.a.shift_i(Shf::Shl, W::D, RCX, 4);
            let entry = Mem::idx(CTX, RCX, 0, CTX_LUT);
            self.a.alu_r(Alu::Cmp, W::Q, RAX, entry);
            let miss = self.a.label();
            self.a.jcc_short(Cc::Ne, miss);
            self.a.jmp_rm(entry.off(8));
            self.a.bind(miss);
        }
        self.a.mov(W::D, st(OFF_R + 60), RAX);
        self.a.load(W::Q, RCX, RAX);
        self.a.shift_i(Shf::Shr, W::Q, RCX, 32);
        self.a.mov(W::B, st(OFF_THUMB), RCX);
        self.a.mov_i(W::B, st(OFF_IT), it as i32);
        self.leave(ST_DISPATCH);
    }

    fn cold_code(&mut self) -> usize {
        let cold = std::mem::take(&mut self.cold);
        for c in cold {
            match c {
                Cold::Slow { at, insn, dirty, resume } => {
                    self.a.bind(at);
                    self.helper_call(insn, dirty);
                    self.reload();
                    self.a.jmp(resume);
                }
                Cold::Link { at, site, pc, thumb, it } => {
                    self.a.bind(at);
                    self.sites.push((site, self.a.pos()));
                    self.set_pc(pc, thumb, it);
                    let site = self.a.base() + site as u64;
                    self.a.mov_imm64(RAX, site);
                    self.a.mov(W::Q, Mem::at(CTX, CTX_LINK), RAX);
                    self.leave(ST_LINK);
                }
                Cold::Stop { at } => {
                    self.a.bind(at);
                    self.set_pc(self.b.pc, self.b.thumb, self.b.it);
                    self.leave(ST_STOP);
                }
            }
        }
        let dispatch = self.a.pos();
        self.set_pc(self.b.pc, self.b.thumb, self.b.it);
        self.leave(ST_DISPATCH);
        dispatch
    }
}
