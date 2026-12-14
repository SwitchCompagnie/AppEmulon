use super::super::neon::{FloatOp, ImmOp, IntOp, LogicOp, LongOp, MiscOp, NarrowOp, NeonOp, ScalarOp, ShiftOp};
use super::super::Reg;
use super::{lower, R};

fn v(q: bool, n: u8) -> String {
    if q {
        format!("q{}", n >> 1)
    } else {
        format!("d{n}")
    }
}

fn bits(size: u8) -> u32 {
    8 << size
}

fn su(unsigned: bool) -> &'static str {
    if unsigned {
        "u"
    } else {
        "s"
    }
}

fn address(rn: Reg, rm: Reg) -> String {
    match rm {
        15 => format!("[{}]", R(rn)),
        13 => format!("[{}]!", R(rn)),
        _ => format!("[{}], {}", R(rn), R(rm)),
    }
}

fn int(op: IntOp, size: u8, unsigned: bool, q: bool, vd: u8, vn: u8, vm: u8) -> String {
    let t = match op {
        IntOp::Add | IntOp::Sub | IntOp::Tst | IntOp::Ceq | IntOp::Mla | IntOp::Mls | IntOp::Mul | IntOp::Padd => format!("i{}", bits(size)),
        IntOp::Pmul => "p8".to_string(),
        IntOp::Qdmulh | IntOp::Qrdmulh => format!("s{}", bits(size)),
        _ => format!("{}{}", su(unsigned), bits(size)),
    };
    let (a, b) = match op {
        IntOp::Shl | IntOp::Qshl | IntOp::Rshl | IntOp::Qrshl => (vm, vn),
        _ => (vn, vm),
    };
    format!("v{}.{t} {}, {}, {}", lower(op), v(q, vd), v(q, a), v(q, b))
}

fn float(op: FloatOp, q: bool, vd: u8, vn: u8, vm: u8) -> String {
    format!("v{}.f32 {}, {}, {}", lower(op), v(q, vd), v(q, vn), v(q, vm))
}

fn long(op: LongOp, size: u8, unsigned: bool, vd: u8, vn: u8, m: String) -> String {
    let (name, t) = match op {
        LongOp::Pmull => ("vmull".to_string(), "p8".to_string()),
        LongOp::Qdmlal | LongOp::Qdmlsl | LongOp::Qdmull => (format!("v{}", lower(op)), format!("s{}", bits(size))),
        _ => (format!("v{}", lower(op)), format!("{}{}", su(unsigned), bits(size))),
    };
    format!("{name}.{t} {}, {}, {m}", v(true, vd), v(op.wide_first(), vn))
}

fn by_scalar(op: ScalarOp, size: u8, q: bool, vd: u8, vn: u8, dm: u8, index: u8) -> String {
    let (name, t) = match op {
        ScalarOp::Mla => ("vmla", format!("i{}", bits(size))),
        ScalarOp::Mls => ("vmls", format!("i{}", bits(size))),
        ScalarOp::Mul => ("vmul", format!("i{}", bits(size))),
        ScalarOp::Mlaf => ("vmla", "f32".to_string()),
        ScalarOp::Mlsf => ("vmls", "f32".to_string()),
        ScalarOp::Mulf => ("vmul", "f32".to_string()),
        ScalarOp::Qdmulh => ("vqdmulh", format!("s{}", bits(size))),
        ScalarOp::Qrdmulh => ("vqrdmulh", format!("s{}", bits(size))),
    };
    format!("{name}.{t} {}, {}, d{dm}[{index}]", v(q, vd), v(q, vn))
}

fn shift(op: ShiftOp, size: u8, unsigned: bool, q: bool, vd: u8, vm: u8, amount: u8) -> String {
    let t = match op {
        ShiftOp::Shl => format!("i{}", bits(size)),
        ShiftOp::Sri | ShiftOp::Sli => format!("{}", bits(size)),
        ShiftOp::Qshlu => format!("s{}", bits(size)),
        _ => format!("{}{}", su(unsigned), bits(size)),
    };
    format!("v{}.{t} {}, {}, #{amount}", lower(op), v(q, vd), v(q, vm))
}

fn narrow(op: NarrowOp, round: bool, size: u8, vd: u8, vm: u8, amount: u8) -> String {
    let wide = bits(size) * 2;
    let r = if round { "r" } else { "" };
    let (name, t) = match (op, amount) {
        (NarrowOp::Plain, 0) => ("vmovn".to_string(), format!("i{wide}")),
        (NarrowOp::Plain, _) => (format!("v{r}shrn"), format!("i{wide}")),
        (NarrowOp::SignedSat, 0) => ("vqmovn".to_string(), format!("s{wide}")),
        (NarrowOp::SignedSat, _) => (format!("vq{r}shrn"), format!("s{wide}")),
        (NarrowOp::UnsignedSat, 0) => ("vqmovn".to_string(), format!("u{wide}")),
        (NarrowOp::UnsignedSat, _) => (format!("vq{r}shrn"), format!("u{wide}")),
        (NarrowOp::SignedToUnsigned, 0) => ("vqmovun".to_string(), format!("s{wide}")),
        (NarrowOp::SignedToUnsigned, _) => (format!("vq{r}shrun"), format!("s{wide}")),
    };
    let sh = if amount != 0 { format!(", #{amount}") } else { String::new() };
    format!("{name}.{t} {}, {}{sh}", v(false, vd), v(true, vm))
}

fn misc(op: MiscOp, size: u8, q: bool, vd: u8, vm: u8) -> String {
    let b = bits(size);
    let (name, t, zero) = match op {
        MiscOp::Rev64 | MiscOp::Rev32 | MiscOp::Rev16 | MiscOp::Trn | MiscOp::Uzp | MiscOp::Zip => (format!("v{}", lower(op)), format!(".{b}"), false),
        MiscOp::PaddlS | MiscOp::PaddlU | MiscOp::PadalS | MiscOp::PadalU => {
            let s = lower(op);
            (format!("v{}", &s[..5]), format!(".{}{b}", &s[5..]), false)
        }
        MiscOp::Cls | MiscOp::Qabs | MiscOp::Qneg | MiscOp::Abs | MiscOp::Neg => (format!("v{}", lower(op)), format!(".s{b}"), false),
        MiscOp::Clz => ("vclz".to_string(), format!(".i{b}"), false),
        MiscOp::Cnt => ("vcnt".to_string(), ".8".to_string(), false),
        MiscOp::Mvn | MiscOp::Swp => (format!("v{}", lower(op)), String::new(), false),
        MiscOp::Ceq0 => ("vceq".to_string(), format!(".i{b}"), true),
        MiscOp::Cgt0 | MiscOp::Cge0 | MiscOp::Cle0 | MiscOp::Clt0 => {
            let s = lower(op);
            (format!("v{}", &s[..3]), format!(".s{b}"), true)
        }
        MiscOp::Cgt0f | MiscOp::Cge0f | MiscOp::Ceq0f | MiscOp::Cle0f | MiscOp::Clt0f => {
            let s = lower(op);
            (format!("v{}", &s[..3]), ".f32".to_string(), true)
        }
        MiscOp::Absf => ("vabs".to_string(), ".f32".to_string(), false),
        MiscOp::Negf => ("vneg".to_string(), ".f32".to_string(), false),
        MiscOp::Recpe => ("vrecpe".to_string(), ".u32".to_string(), false),
        MiscOp::Rsqrte => ("vrsqrte".to_string(), ".u32".to_string(), false),
        MiscOp::Recpef => ("vrecpe".to_string(), ".f32".to_string(), false),
        MiscOp::Rsqrtef => ("vrsqrte".to_string(), ".f32".to_string(), false),
        MiscOp::FromSigned => ("vcvt".to_string(), ".f32.s32".to_string(), false),
        MiscOp::FromUnsigned => ("vcvt".to_string(), ".f32.u32".to_string(), false),
        MiscOp::ToSigned => ("vcvt".to_string(), ".s32.f32".to_string(), false),
        MiscOp::ToUnsigned => ("vcvt".to_string(), ".u32.f32".to_string(), false),
    };
    format!("{name}{t} {}, {}{}", v(q, vd), v(q, vm), if zero { ", #0" } else { "" })
}

fn list(regs: impl Iterator<Item = u8>, lane: &str) -> String {
    let regs: Vec<String> = regs.map(|r| format!("d{r}{lane}")).collect();
    format!("{{{}}}", regs.join(", "))
}

pub fn text(n: &NeonOp) -> String {
    match *n {
        NeonOp::Int { op, size, unsigned, q, vd, vn, vm } => int(op, size, unsigned, q, vd, vn, vm),
        NeonOp::Logic { op, q, vd, vn, vm } => {
            let name = match op {
                LogicOp::And => "vand",
                LogicOp::Bic => "vbic",
                LogicOp::Orr => "vorr",
                LogicOp::Orn => "vorn",
                LogicOp::Eor => "veor",
                LogicOp::Bsl => "vbsl",
                LogicOp::Bit => "vbit",
                LogicOp::Bif => "vbif",
            };
            format!("{name} {}, {}, {}", v(q, vd), v(q, vn), v(q, vm))
        }
        NeonOp::Float { op, q, vd, vn, vm } => float(op, q, vd, vn, vm),
        NeonOp::Long { op, size, unsigned, vd, vn, vm } => long(op, size, unsigned, vd, vn, v(false, vm)),
        NeonOp::NarrowHigh { sub, round, size, vd, vn, vm } => {
            format!("v{}{}hn.i{} {}, {}, {}", if round { "r" } else { "" }, if sub { "sub" } else { "add" }, bits(size) * 2, v(false, vd), v(true, vn), v(true, vm))
        }
        NeonOp::ByScalar { op, size, q, vd, vn, dm, index } => by_scalar(op, size, q, vd, vn, dm, index),
        NeonOp::LongByScalar { op, size, unsigned, vd, vn, dm, index } => long(op, size, unsigned, vd, vn, format!("d{dm}[{index}]")),
        NeonOp::Shift { op, size, unsigned, q, vd, vm, shift: amount } => shift(op, size, unsigned, q, vd, vm, amount),
        NeonOp::Narrow { op, round, size, vd, vm, shift: amount } => narrow(op, round, size, vd, vm, amount),
        NeonOp::Widen { size, unsigned, vd, vm, shift: amount } => match amount {
            0 => format!("vmovl.{}{} {}, {}", su(unsigned), bits(size), v(true, vd), v(false, vm)),
            _ => format!("vshll.{}{} {}, {}, #{amount}", su(unsigned), bits(size), v(true, vd), v(false, vm)),
        },
        NeonOp::Fixed { to_fixed, unsigned, q, vd, vm, frac } => {
            let i = format!("{}32", su(unsigned));
            let t = if to_fixed { format!("{i}.f32") } else { format!("f32.{i}") };
            format!("vcvt.{t} {}, {}, #{frac}", v(q, vd), v(q, vm))
        }
        NeonOp::Imm { op, q, vd, imm } => {
            let name = match op {
                ImmOp::Mov => "vmov",
                ImmOp::Orr => "vorr",
                ImmOp::And => "vand",
            };
            format!("{name}.i64 {}, #{imm:#x}", v(q, vd))
        }
        NeonOp::Misc { op, size, q, vd, vm } => misc(op, size, q, vd, vm),
        NeonOp::Ext { q, vd, vn, vm, imm } => format!("vext.8 {}, {}, {}, #{imm}", v(q, vd), v(q, vn), v(q, vm)),
        NeonOp::Table { extend, len, vd, vn, vm } => {
            format!("{}.8 {}, {}, {}", if extend { "vtbx" } else { "vtbl" }, v(false, vd), list(vn..=vn + len, ""), v(false, vm))
        }
        NeonOp::DupScalar { size, q, vd, dm, index } => format!("vdup.{} {}, d{dm}[{index}]", bits(size), v(q, vd)),
        NeonOp::DupCore { size, q, vd, rt } => format!("vdup.{} {}, {}", bits(size), v(q, vd), R(rt)),
        NeonOp::Elements { load, size, regs, interleave, spacing, vd, rn, rm } => {
            let mut all: Vec<u8> = (0..interleave).flat_map(|x| (0..regs).map(move |r| vd + r + spacing * x)).collect();
            all.sort_unstable();
            format!("{}{}.{} {}, {}", if load { "vld" } else { "vst" }, interleave, bits(size), list(all.into_iter(), ""), address(rn, rm))
        }
        NeonOp::AllLanes { size, count, step, vd, rn, rm, .. } => {
            format!("vld{count}.{} {}, {}", bits(size), list((0..count).map(|i| vd + i * step), "[]"), address(rn, rm))
        }
        NeonOp::Lane { load, size, count, step, index, vd, rn, rm } => {
            let lane = format!("[{index}]");
            format!("{}{count}.{} {}, {}", if load { "vld" } else { "vst" }, bits(size), list((0..count).map(|i| vd + i * step), &lane), address(rn, rm))
        }
    }
}
