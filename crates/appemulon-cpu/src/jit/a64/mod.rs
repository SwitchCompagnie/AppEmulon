mod alu;
mod asm;
mod cold;
mod context;
mod flags;
mod fp;
mod lanes;
mod mem;
mod neon;
mod state;
mod stubs;
mod vec;

use super::front::cond_reads;
use super::host::{Counter, Emitted, Env, Host};
use super::ir::{Block, Body, Exit, Ind, Insn, Uop, D, V};
use super::layout::*;
use crate::arm::ir::{Cond, Instr, Op};
use crate::arm::state::ArmState;
use asm::*;
use cold::Cold;
use state::{FpCache, FpMode, HostFlags, Slot};
use stubs::Stubs;

const ADDR: Gp = Gp(15);
const WORK: Gp = Gp(16);
const WORK2: Gp = Gp(17);
const TEMP: [Gp; 4] = [Gp(19), Gp(20), Gp(21), Gp(22)];
const STATE: Gp = Gp(23);
const CTX: Gp = Gp(24);
const STOP: Gp = Gp(25);
const FLAGS: Gp = Gp(26);
const READ: Gp = Gp(27);
const WRITE: Gp = Gp(28);
const MODE: Gp = Gp(30);

type Enter = unsafe extern "C" fn(*mut ArmState, *mut u8, u64) -> u32;

pub struct A64;

impl Host for A64 {
    type Stubs = Stubs;
    type Jump = [u8; 4];

    fn stubs(base: u64) -> (Vec<u8>, Stubs) {
        stubs::write(base)
    }

    fn init_context(ctx: *mut u8) {
        context::init(ctx, helper_interp as *const () as u64);
    }

    fn emit(base: u64, env: &Env<Stubs>, block: &Block, helper: &mut dyn FnMut(Instr) -> u32, counter: Option<Counter>) -> Emitted {
        let mut ids = vec![None; block.insns.len()];
        [starts_far(), true]
            .into_iter()
            .find_map(|far| Emitter::emit(Asm::new(base, far), env, block, helper, &mut ids, counter))
            .expect("a block within branch range")
    }

    fn takes(op: &Op) -> bool {
        matches!(op, Op::Neon(n) if neon::takes(n))
    }

    fn jump(from: u64, to: u64) -> [u8; 4] {
        branch(from, to).to_le_bytes()
    }

    fn relink(site: u64, to: u64) -> [u8; 4] {
        branch(site, to).to_le_bytes()
    }

    unsafe fn enter(stubs: *const u8, st: *mut ArmState, ctx: *mut u8, entry: u64) -> u32 {
        let enter: Enter = unsafe { std::mem::transmute::<*const u8, Enter>(stubs) };
        unsafe { enter(st, ctx, entry) }
    }
}

#[cfg(test)]
pub static LONG_BRANCHES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
fn starts_far() -> bool {
    LONG_BRANCHES.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(not(test))]
fn starts_far() -> bool {
    false
}

unsafe extern "C" fn helper_interp(ctx: *mut u8, idx: u32) -> u32 {
    unsafe { super::run_helper(ctx, idx) }
}

fn guest(r: u8) -> Gp {
    assert!(r < 15, "r{r} has no host register");
    Gp(r)
}

#[derive(Clone)]
struct Track {
    flags: HostFlags,
    fp: FpMode,
    cache: FpCache,
}

impl Track {
    fn new() -> Track {
        Track { flags: HostFlags::Stale, fp: FpMode::Vfp, cache: FpCache::default() }
    }
}

struct Emitter<'a> {
    a: Asm,
    env: &'a Env<Stubs>,
    b: &'a Block,
    now: Track,
    cold: Vec<Cold>,
    insn: usize,
    slow: Option<Label>,
    helper_ids: &'a mut [Option<u32>],
    arena: &'a mut dyn FnMut(Instr) -> u32,
    sites: Vec<(usize, usize)>,
}

impl<'a> Emitter<'a> {
    fn emit(a: Asm, env: &'a Env<Stubs>, b: &'a Block, arena: &'a mut dyn FnMut(Instr) -> u32, ids: &'a mut [Option<u32>], counter: Option<Counter>) -> Option<Emitted> {
        let mut e = Emitter { a, env, b, now: Track::new(), cold: Vec::new(), insn: 0, slow: None, helper_ids: ids, arena, sites: Vec::new() };
        e.body(counter);
        let dispatch = e.cold_code();
        let code = e.a.finish().ok()?;
        Some(Emitted { code, dispatch, sites: e.sites })
    }

    fn body(&mut self, counter: Option<Counter>) {
        self.a.ldr(Width::B, WORK, STOP, 0);
        let stop = self.a.label();
        self.a.cb(true, W::W, WORK, stop);
        self.cold.push(Cold::Stop { at: stop });
        if let Some(c) = counter {
            self.a.mov_i64(WORK, c.at);
            self.a.ldr(Width::X, WORK2, WORK, 0);
            self.a.add_i(W::X, WORK2, WORK2, c.bytes as u32);
            self.a.str(Width::X, WORK2, WORK, 0);
        }
        for i in 0..self.b.insns.len() {
            self.insn = i;
            self.instruction();
        }
        if let Some((pc, it)) = self.b.fallthrough() {
            self.fp_mode(FpMode::Vfp);
            self.jump_exit(pc, self.b.thumb, it);
        }
    }

    fn cur(&self) -> &'a Insn {
        &self.b.insns[self.insn]
    }

    fn instruction(&mut self) {
        let insn = self.cur();
        if self.env.count {
            self.a.ldr(Width::X, WORK, CTX, CTX_ICOUNT as u32);
            self.a.add_i(W::X, WORK, WORK, 1);
            self.a.str(Width::X, WORK, CTX, CTX_ICOUNT as u32);
        }
        let uops = match &insn.body {
            Body::Helper => {
                self.helper_call(self.insn);
                self.now = Track::new();
                return;
            }
            Body::Native(u) => u,
        };
        self.slow = None;
        let end = self.a.label();
        let skipped = (insn.cond != Cond::Al).then(|| {
            self.cond_skip(insn.cond, end);
            self.now.clone()
        });
        let mut k = 0;
        while k < uops.len() {
            k += self.step(&uops[k..], &insn.flags[k..]);
        }
        if let Some(before) = skipped {
            if matches!(uops.last(), Some(Uop::Exit(_))) {
                self.now = before;
            } else {
                self.fp_mode(before.fp);
                self.now.flags = self.now.flags.join(before.flags);
                self.now.cache.keep_common(before.cache.slots());
            }
        }
        self.a.bind(end);
        if let Some(at) = self.slow.take() {
            let slots: Vec<Slot> = self.now.cache.slots().to_vec();
            self.cold.push(Cold::Slow { at, insn: self.insn, resume: end, flags: self.now.flags, fp: self.now.fp, slots });
        }
    }

    fn step(&mut self, uops: &[Uop], masks: &[u8]) -> usize {
        if let Some(n) = self.fuse(uops, masks) {
            return n;
        }
        let (u, mask) = (&uops[0], masks[0]);
        match *u {
            Uop::Exit(e) => self.exit(e),
            Uop::CondExit { s, nonzero, exit } => self.cond_exit(s, nonzero, exit),
            Uop::Load { .. } | Uop::Store { .. } | Uop::Load64 { .. } | Uop::Store64 { .. } | Uop::Multi { .. } | Uop::LoadF { .. } | Uop::StoreF { .. } => self.memory(u),
            Uop::FArith { .. }
            | Uop::FUnary { .. }
            | Uop::FMov { .. }
            | Uop::FImm { .. }
            | Uop::FCmp { .. }
            | Uop::FCvt { .. }
            | Uop::FFromInt { .. }
            | Uop::FToInt { .. }
            | Uop::GetS { .. }
            | Uop::SetS { .. }
            | Uop::GetLane { .. }
            | Uop::SetLane { .. } => self.float(u),
            Uop::Vec { .. } | Uop::VecScalar { .. } | Uop::VecImm { .. } | Uop::VecMisc { .. } | Uop::VecTrn { .. } | Uop::VecDup { .. } | Uop::VecDupLane { .. } => self.vector(u),
            Uop::Neon(ref op) => self.neon(op),
            _ => self.integer(u, mask),
        }
        1
    }

    fn reg(&mut self, v: V, scratch: Gp) -> Gp {
        match v {
            V::R(r) => guest(r),
            V::T(t) => TEMP[t as usize],
            V::I(0) => ZR,
            V::I(x) => {
                self.a.mov_i(scratch, x);
                scratch
            }
        }
    }

    fn dst(&self, d: D) -> Gp {
        match d {
            D::R(r) => guest(r),
            D::T(t) => TEMP[t as usize],
        }
    }

    fn slow(&mut self) -> Label {
        if let Some(l) = self.slow {
            return l;
        }
        let l = self.a.label();
        self.slow = Some(l);
        l
    }

    fn exit(&mut self, e: Exit) {
        let insn = self.cur();
        let (it, next) = (insn.it_after, insn.next());
        let held = self.now.fp;
        self.fp_mode(FpMode::Vfp);
        match e {
            Exit::Jump { pc, thumb } => self.jump_exit(pc, thumb, it),
            Exit::Indirect { v, kind } => self.indirect(v, kind, it),
            Exit::Svc(code) => {
                self.set_pc(next, self.b.thumb, it);
                self.a.mov_i(WORK, code);
                self.a.b_abs(self.env.stubs.leave(ST_SVC));
            }
            Exit::Yield => {
                self.set_pc(next, self.b.thumb, it);
                self.a.b_abs(self.env.stubs.leave(ST_YIELD));
            }
        }
        self.now.fp = held;
    }

    fn cond_exit(&mut self, s: V, nonzero: bool, exit: Exit) {
        if let V::I(x) = s {
            if (x != 0) == nonzero {
                self.exit(exit);
            }
            return;
        }
        let skip = self.a.label();
        let r = self.reg(s, WORK);
        self.a.cb(!nonzero, W::W, r, skip);
        self.exit(exit);
        self.a.bind(skip);
    }

    fn jump_exit(&mut self, pc: u32, thumb: bool, it: u8) {
        if self.env.chain {
            let at = self.a.label();
            let site = self.a.pos();
            self.a.b(at);
            self.cold.push(Cold::Link { at, site, pc, thumb, it });
        } else {
            self.set_pc(pc, thumb, it);
            self.a.b_abs(self.env.stubs.leave(ST_DISPATCH));
        }
    }

    fn indirect(&mut self, v: V, kind: Ind, it: u8) {
        let r = self.reg(v, ADDR);
        self.a.and_i(W::X, WORK, r, 0xffff_fffe);
        match kind {
            Ind::Bx => self.a.bfi(W::X, WORK, r, 32, 1),
            Ind::Thumb => self.a.orr_i(W::X, WORK, WORK, 1 << 32),
        }
        if it != 0 {
            self.a.mov_i64(WORK2, (it as u64) << 40);
            self.a.orr(W::X, WORK, WORK, WORK2);
        }
        if !self.env.chain {
            self.a.b_abs(self.env.stubs.miss);
            return;
        }
        self.a.extract(false, W::W, WORK2, WORK, 1, LUT_BITS as u8);
        self.a.add(W::X, WORK2, CTX, Operand(WORK2, Shift::Lsl, 4));
        self.a.ldr(Width::X, ADDR, WORK2, CTX_LUT as u32);
        self.a.eor(W::X, ADDR, ADDR, WORK);
        let miss = self.a.label();
        self.a.cb(true, W::X, ADDR, miss);
        self.cold.push(Cold::Miss { at: miss });
        self.a.ldr(Width::X, WORK2, WORK2, CTX_LUT as u32 + 8);
        self.a.br(WORK2);
    }
}
