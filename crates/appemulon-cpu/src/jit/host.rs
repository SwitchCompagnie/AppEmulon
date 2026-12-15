use super::ir::Block;
use crate::arm::ir::{Instr, NeonOp};
use crate::arm::state::ArmState;

pub struct Env<S> {
    pub stubs: S,
    pub chain: bool,
    pub count: bool,
    pub log_stores: bool,
}

#[derive(Clone, Copy)]
pub struct Counter {
    pub at: u64,
    pub bytes: u64,
}

pub struct Emitted {
    pub code: Vec<u8>,
    pub dispatch: usize,
    pub sites: Vec<(usize, usize)>,
}

pub trait Host {
    type Stubs: Copy;
    type Jump: AsRef<[u8]>;

    fn stubs(base: u64) -> (Vec<u8>, Self::Stubs);

    fn init_context(ctx: *mut u8);

    fn takes(op: &NeonOp) -> bool;

    fn emit(base: u64, env: &Env<Self::Stubs>, block: &Block, helper: &mut dyn FnMut(Instr) -> u32, counter: Option<Counter>) -> Emitted;

    fn jump(from: u64, to: u64) -> Self::Jump;

    fn relink(site: u64, to: u64) -> [u8; 4];

    unsafe fn enter(stubs: *const u8, st: *mut ArmState, ctx: *mut u8, entry: u64) -> u32;
}
