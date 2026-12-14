use super::{Flow, Interp};
use crate::arm::ir::NeonOp;

impl Interp {
    pub(crate) fn exec_neon(&mut self, op: NeonOp) -> Flow {
        match op {}
    }
}
