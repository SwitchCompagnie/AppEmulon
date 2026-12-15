use super::asm::*;
use super::context::*;
use super::{guest, ADDR, CTX, FLAGS, MODE, READ, STATE, STOP, TEMP, WORK, WORK2, WRITE};
use crate::arm::ir::Cond;
use crate::jit::layout::*;

const FRAME: i32 = 112;
const RETURN: u32 = 96;
const SAVED: [(u8, u8); 5] = [(19, 20), (21, 22), (23, 24), (25, 26), (27, 28)];
const STATUS: Gp = TEMP[0];
const INDEX: Gp = TEMP[0];
const ENTRY: Gp = TEMP[0];
const FPCR_GUEST: u64 = 0x03c0_0000;
const FLAG_BYTES: [(usize, u8); 4] = [(OFF_N, 31), (OFF_Z, 30), (OFF_C, 29), (OFF_V, 28)];

#[derive(Clone, Copy)]
pub struct Stubs {
    pub helper: u64,
    pub miss: u64,
    leave: [u64; 7],
}

impl Stubs {
    pub fn leave(&self, status: u32) -> u64 {
        self.leave[status as usize]
    }
}

struct Writer {
    a: Asm,
}

impl Writer {
    fn set_fpcr(&mut self, from: u32) {
        self.a.ldr(Width::X, WORK, CTX, from);
        self.a.mrs(WORK2, Sys::Fpcr);
        let same = self.a.label();
        self.a.eor(W::X, WORK2, WORK2, WORK);
        self.a.cb(false, W::X, WORK2, same);
        self.a.msr(Sys::Fpcr, WORK);
        self.a.bind(same);
    }

    fn registers(&mut self, load: bool) {
        for r in (0..14).step_by(2) {
            self.a.pair(W::W, load, guest(r), guest(r + 1), STATE, OFF_R as i32 + 4 * r as i32);
        }
        self.a.mem(Width::W, load, false, guest(14), STATE, OFF_R as u32 + 56);
    }

    fn load_state(&mut self) {
        self.a.movz(W::W, FLAGS, 0, 0);
        for (off, bit) in FLAG_BYTES {
            self.a.ldr(Width::B, WORK, STATE, off as u32);
            self.a.orr(W::W, FLAGS, FLAGS, Operand(WORK, Shift::Lsl, bit));
        }
        self.a.ldr(Width::W, ADDR, STATE, OFF_FPSCR as u32);
        self.a.and_i(W::W, WORK, ADDR, FPCR_GUEST);
        self.a.str(Width::X, WORK, CTX, CTX_FPCR);
        self.set_fpcr(CTX_FPCR);
        self.a.msr(Sys::Fpsr, ZR);
        self.a.extract(false, W::W, WORK, ADDR, 16, 3);
        self.a.cmp_i(W::W, WORK, 0);
        self.a.cset(Cond::Ne, MODE);
        self.a.orr(W::W, MODE, MODE, Operand(MODE, Shift::Lsl, MODE_VFP_PRODUCT));
        let inexact = self.a.label();
        self.a.tb(true, ADDR, 4, inexact);
        self.a.orr_i(W::W, MODE, MODE, 1 << MODE_EXACT);
        self.a.extract(false, W::W, WORK, ADDR, 24, 1);
        self.a.orr(W::W, MODE, MODE, Operand(WORK, Shift::Lsl, MODE_VFP_PRODUCT));
        self.a.bind(inexact);
        self.a.ldr(Width::W, WORK, CTX, CTX_FPCR);
        self.a.movz(W::W, WORK2, 1, FPCR_NEON >> 16);
        self.a.add_sub(Sum::Subs, W::W, ZR, WORK, WORK2);
        self.a.cset(Cond::Ne, WORK);
        self.a.orr(W::W, MODE, MODE, Operand(WORK, Shift::Lsl, MODE_SWITCH));
        self.registers(true);
    }

    fn save_state(&mut self) {
        self.registers(false);
        for (off, bit) in FLAG_BYTES {
            self.a.extract(false, W::W, WORK, FLAGS, bit, 1);
            self.a.str(Width::B, WORK, STATE, off as u32);
        }
        self.a.mrs(ADDR, Sys::Fpsr);
        self.a.ldr(Width::X, WORK, CTX, CTX_HOST_FPSR);
        self.a.msr(Sys::Fpsr, WORK);
        self.a.ldr(Width::W, WORK, STATE, OFF_FPSCR as u32);
        self.a.orr(W::W, WORK, WORK, ADDR);
        self.a.str(Width::W, WORK, STATE, OFF_FPSCR as u32);
        self.set_fpcr(CTX_HOST_FPCR);
    }

    fn store_position(&mut self) {
        self.a.str(Width::W, ADDR, STATE, OFF_R as u32 + 60);
        self.a.str(Width::B, WORK2, STATE, OFF_THUMB as u32);
        self.a.shift_i(Shift::Lsr, W::W, WORK2, WORK2, 8);
        self.a.str(Width::B, WORK2, STATE, OFF_IT as u32);
    }

    fn saved_registers(&mut self, load: bool) {
        for (k, (x, y)) in SAVED.into_iter().enumerate() {
            self.a.sp_pair(load, Gp(x), Gp(y), 16 + 16 * k as i32);
        }
    }

    fn enter(&mut self) {
        self.a.push_frame(Gp(29), LR, FRAME);
        self.a.mov_from_sp(Gp(29));
        self.saved_registers(false);
        self.a.mov(W::X, STATE, Gp(0));
        self.a.mov(W::X, CTX, Gp(1));
        self.a.mov(W::X, ENTRY, Gp(2));
        self.a.ldr(Width::X, STOP, CTX, CTX_STOP as u32);
        self.a.add_i(W::X, READ, CTX, CTX_READ as u32);
        self.a.add_i(W::X, WRITE, CTX, CTX_WRITE as u32);
        for (s, at) in [(Sys::Fpcr, CTX_HOST_FPCR), (Sys::Fpsr, CTX_HOST_FPSR)] {
            self.a.mrs(WORK, s);
            self.a.str(Width::X, WORK, CTX, at);
        }
        self.load_state();
        self.a.br(ENTRY);
    }

    fn helper(&mut self, out: Label) {
        self.a.sp_mem(false, LR, RETURN);
        self.a.mov(W::W, INDEX, WORK);
        self.store_position();
        self.save_state();
        self.a.mov(W::X, Gp(0), CTX);
        self.a.mov(W::W, Gp(1), INDEX);
        self.a.ldr(Width::X, WORK, CTX, CTX_HELPER);
        self.a.blr(WORK);
        self.a.cb(true, W::W, Gp(0), out);
        self.load_state();
        self.a.sp_mem(true, WORK2, RETURN);
        self.a.ret(WORK2);
    }
}

pub fn write(base: u64) -> (Vec<u8>, Stubs) {
    let mut w = Writer { a: Asm::new(base, false) };
    let (out, common) = (w.a.label(), w.a.label());
    w.enter();
    let mut stubs = Stubs { helper: base + w.a.pos() as u64, miss: 0, leave: [0; 7] };
    w.helper(out);
    stubs.miss = base + w.a.pos() as u64;
    w.a.mov(W::W, ADDR, WORK);
    w.a.shift_i(Shift::Lsr, W::X, WORK2, WORK, 32);
    for status in [ST_DISPATCH, ST_LINK, ST_STOP, ST_SVC, ST_YIELD] {
        stubs.leave[status as usize] = base + w.a.pos() as u64;
        match status {
            ST_LINK => w.a.str(Width::X, WORK, CTX, CTX_LINK as u32),
            ST_SVC => w.a.str(Width::X, WORK, CTX, CTX_SVC as u32),
            _ => {}
        }
        w.a.movz(W::W, STATUS, 0, status);
        w.a.b(common);
    }
    w.a.bind(common);
    w.store_position();
    w.save_state();
    w.a.mov(W::W, Gp(0), STATUS);
    w.a.bind(out);
    w.saved_registers(true);
    w.a.pop_frame(Gp(29), LR, FRAME);
    w.a.ret(LR);
    (w.a.finish().expect("stubs within branch range"), stubs)
}
