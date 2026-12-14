use super::super::vfp::{FpSysReg, VfpArith, VfpOp, VfpUnary};
use super::{lower, R};

fn reg(double: bool, n: u8) -> String {
    format!("{}{n}", if double { "d" } else { "s" })
}

fn ty(double: bool) -> &'static str {
    if double {
        "f64"
    } else {
        "f32"
    }
}

fn int_ty(signed: bool, half: bool) -> String {
    format!("{}{}", if signed { "s" } else { "u" }, if half { 16 } else { 32 })
}

fn sys(reg: FpSysReg) -> String {
    lower(reg)
}

fn imm(double: bool, v: u64) -> String {
    if double {
        format!("#{:?}", f64::from_bits(v))
    } else {
        format!("#{:?}", f32::from_bits(v as u32))
    }
}

pub fn text(v: &VfpOp, c: &str) -> String {
    match *v {
        VfpOp::Transfer { load, double, vd, rn, offset } => {
            let off = if offset != 0 { format!(", #{offset}") } else { String::new() };
            format!("{}{c} {}, [{}{off}]", if load { "vldr" } else { "vstr" }, reg(double, vd), R(rn))
        }
        VfpOp::Multiple { load, double, vd, count, rn, decrement, writeback, .. } => {
            let regs: Vec<String> = (0..count).map(|i| reg(double, vd + i)).collect();
            format!(
                "{}{}{c} {}{}, {{{}}}",
                if load { "vldm" } else { "vstm" },
                if decrement { "db" } else { "ia" },
                R(rn),
                if writeback { "!" } else { "" },
                regs.join(", ")
            )
        }
        VfpOp::ReadSys { reg: s, rt } => match (s, rt) {
            (FpSysReg::Fpscr, 15) => format!("vmrs{c} apsr_nzcv, fpscr"),
            _ => format!("vmrs{c} {}, {}", R(rt), sys(s)),
        },
        VfpOp::WriteSys { reg: s, rt } => format!("vmsr{c} {}, {}", sys(s), R(rt)),
        VfpOp::Arith { op, double, vd, vn, vm } => {
            let name = match op {
                VfpArith::Mla => "vmla",
                VfpArith::Mls => "vmls",
                VfpArith::Nmls => "vnmls",
                VfpArith::Nmla => "vnmla",
                VfpArith::Mul => "vmul",
                VfpArith::Nmul => "vnmul",
                VfpArith::Add => "vadd",
                VfpArith::Sub => "vsub",
                VfpArith::Div => "vdiv",
            };
            format!("{name}{c}.{} {}, {}, {}", ty(double), reg(double, vd), reg(double, vn), reg(double, vm))
        }
        VfpOp::Unary { op, double, vd, vm } => {
            let name = match op {
                VfpUnary::Mov => "vmov",
                VfpUnary::Abs => "vabs",
                VfpUnary::Neg => "vneg",
                VfpUnary::Sqrt => "vsqrt",
            };
            format!("{name}{c}.{} {}, {}", ty(double), reg(double, vd), reg(double, vm))
        }
        VfpOp::MovImm { double, vd, imm: v } => format!("vmov{c}.{} {}, {}", ty(double), reg(double, vd), imm(double, v)),
        VfpOp::Compare { double, vd, vm, zero, signaling } => {
            let m = if zero { "#0.0".to_string() } else { reg(double, vm) };
            format!("vcmp{}{c}.{} {}, {m}", if signaling { "e" } else { "" }, ty(double), reg(double, vd))
        }
        VfpOp::Precision { to_double, vd, vm } => {
            format!("vcvt{c}.{}.{} {}, {}", ty(to_double), ty(!to_double), reg(to_double, vd), reg(!to_double, vm))
        }
        VfpOp::FromInt { double, signed, vd, vm } => {
            format!("vcvt{c}.{}.{} {}, {}", ty(double), int_ty(signed, false), reg(double, vd), reg(false, vm))
        }
        VfpOp::ToInt { double, signed, round_zero, vd, vm } => {
            let r = if round_zero { "" } else { "r" };
            format!("vcvt{r}{c}.{}.{} {}, {}", int_ty(signed, false), ty(double), reg(false, vd), reg(double, vm))
        }
        VfpOp::FromFixed { double, signed, half, vd, frac } => {
            format!("vcvt{c}.{}.{} {}, {}, #{frac}", ty(double), int_ty(signed, half), reg(double, vd), reg(double, vd))
        }
        VfpOp::ToFixed { double, signed, half, vd, frac } => {
            format!("vcvt{c}.{}.{} {}, {}, #{frac}", int_ty(signed, half), ty(double), reg(double, vd), reg(double, vd))
        }
        VfpOp::ToCore { rt, sn } => format!("vmov{c} {}, s{sn}", R(rt)),
        VfpOp::FromCore { sn, rt } => format!("vmov{c} s{sn}, {}", R(rt)),
        VfpOp::PairToCore { rt, rt2, sm } => format!("vmov{c} {}, {}, s{sm}, s{}", R(rt), R(rt2), sm + 1),
        VfpOp::PairFromCore { sm, rt, rt2 } => format!("vmov{c} s{sm}, s{}, {}, {}", sm + 1, R(rt), R(rt2)),
        VfpOp::ScalarToCore { rt, dn, size, index, signed } => {
            let t = if size == 2 { "32".to_string() } else { format!("{}{}", if signed { "s" } else { "u" }, 8 << size) };
            format!("vmov{c}.{t} {}, d{dn}[{index}]", R(rt))
        }
        VfpOp::ScalarFromCore { dn, rt, size, index } => format!("vmov{c}.{} d{dn}[{index}], {}", 8 << size, R(rt)),
    }
}
