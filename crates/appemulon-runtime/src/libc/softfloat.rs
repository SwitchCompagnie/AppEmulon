use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const S_ARGS: [u16; 4] = [0xee00, 0x0a10, 0xee00, 0x1a90];
const D_ARGS: [u16; 4] = [0xec41, 0x0b10, 0xec43, 0x2b11];
const S_RET: [u16; 3] = [0xee10, 0x0a10, 0x4770];
const D_RET: [u16; 3] = [0xec51, 0x0b10, 0x4770];
const S_CMP: [u16; 4] = [0xeeb4, 0x0a60, 0xeef1, 0xfa10];
const D_CMP: [u16; 4] = [0xeeb4, 0x0b41, 0xeef1, 0xfa10];
const MOV0: [u16; 2] = [0xf04f, 0x0000];
const MOV1: [u16; 2] = [0xf04f, 0x0001];
const MOVM1: [u16; 2] = [0xf06f, 0x0000];
const IT_EQ_0: [u16; 2] = [0xbf08, 0x2000];
const IT_EQ_1: [u16; 2] = [0xbf08, 0x2001];
const IT_MI_1: [u16; 2] = [0xbf48, 0x2001];
const IT_MI_M1: [u16; 3] = [0xbf48, 0xf06f, 0x0000];
const IT_GT_1: [u16; 2] = [0xbfc8, 0x2001];
const IT_LS_1: [u16; 2] = [0xbf98, 0x2001];
const IT_GE_1: [u16; 2] = [0xbfa8, 0x2001];
const IT_VS_1: [u16; 2] = [0xbf68, 0x2001];
const BX_LR: [u16; 1] = [0x4770];

fn native(m: &mut Machine, key: &'static str, parts: &[&[u16]]) -> GuestPtr {
    if let Some(p) = m.fw.libc.native_routines.get(key) {
        return *p;
    }
    let code: Vec<u16> = parts.iter().flat_map(|p| p.iter().copied()).collect();
    let p = super::thumb_code(m, &code);
    m.fw.libc.native_routines.insert(key, p);
    p
}

macro_rules! native_fn {
    ($f:ident, $key:expr, [$($part:expr),*]) => {
        fn $f(m: &mut Machine) -> GuestPtr {
            native(m, $key, &[$(&$part),*])
        }
    };
}

native_fn!(n_addsf3, "addsf3", [S_ARGS, [0xee30, 0x0a20], S_RET]);
native_fn!(n_subsf3, "subsf3", [S_ARGS, [0xee30, 0x0a60], S_RET]);
native_fn!(n_mulsf3, "mulsf3", [S_ARGS, [0xee20, 0x0a20], S_RET]);
native_fn!(n_divsf3, "divsf3", [S_ARGS, [0xee80, 0x0a20], S_RET]);
native_fn!(n_adddf3, "adddf3", [D_ARGS, [0xee30, 0x0b01], D_RET]);
native_fn!(n_subdf3, "subdf3", [D_ARGS, [0xee30, 0x0b41], D_RET]);
native_fn!(n_muldf3, "muldf3", [D_ARGS, [0xee20, 0x0b01], D_RET]);
native_fn!(n_divdf3, "divdf3", [D_ARGS, [0xee80, 0x0b01], D_RET]);
native_fn!(n_eqsf2, "eqsf2", [S_ARGS, S_CMP, MOV1, IT_EQ_0, BX_LR]);
native_fn!(n_ltsf2, "ltsf2", [S_ARGS, S_CMP, MOV1, IT_EQ_0, IT_MI_M1, BX_LR]);
native_fn!(n_gtsf2, "gtsf2", [S_ARGS, S_CMP, MOVM1, IT_EQ_0, IT_GT_1, BX_LR]);
native_fn!(n_eqdf2, "eqdf2", [D_ARGS, D_CMP, MOV1, IT_EQ_0, BX_LR]);
native_fn!(n_ltdf2, "ltdf2", [D_ARGS, D_CMP, MOV1, IT_EQ_0, IT_MI_M1, BX_LR]);
native_fn!(n_gtdf2, "gtdf2", [D_ARGS, D_CMP, MOVM1, IT_EQ_0, IT_GT_1, BX_LR]);
native_fn!(n_unordsf2, "unordsf2", [S_ARGS, S_CMP, MOV0, IT_VS_1, BX_LR]);
native_fn!(n_unorddf2, "unorddf2", [D_ARGS, D_CMP, MOV0, IT_VS_1, BX_LR]);
native_fn!(n_eqsf2vfp, "eqsf2vfp", [S_ARGS, S_CMP, MOV0, IT_EQ_1, BX_LR]);
native_fn!(n_nesf2vfp, "nesf2vfp", [S_ARGS, S_CMP, MOV1, IT_EQ_0, BX_LR]);
native_fn!(n_ltsf2vfp, "ltsf2vfp", [S_ARGS, S_CMP, MOV0, IT_MI_1, BX_LR]);
native_fn!(n_lesf2vfp, "lesf2vfp", [S_ARGS, S_CMP, MOV0, IT_LS_1, BX_LR]);
native_fn!(n_gtsf2vfp, "gtsf2vfp", [S_ARGS, S_CMP, MOV0, IT_GT_1, BX_LR]);
native_fn!(n_gesf2vfp, "gesf2vfp", [S_ARGS, S_CMP, MOV0, IT_GE_1, BX_LR]);
native_fn!(n_eqdf2vfp, "eqdf2vfp", [D_ARGS, D_CMP, MOV0, IT_EQ_1, BX_LR]);
native_fn!(n_nedf2vfp, "nedf2vfp", [D_ARGS, D_CMP, MOV1, IT_EQ_0, BX_LR]);
native_fn!(n_ltdf2vfp, "ltdf2vfp", [D_ARGS, D_CMP, MOV0, IT_MI_1, BX_LR]);
native_fn!(n_ledf2vfp, "ledf2vfp", [D_ARGS, D_CMP, MOV0, IT_LS_1, BX_LR]);
native_fn!(n_gtdf2vfp, "gtdf2vfp", [D_ARGS, D_CMP, MOV0, IT_GT_1, BX_LR]);
native_fn!(n_gedf2vfp, "gedf2vfp", [D_ARGS, D_CMP, MOV0, IT_GE_1, BX_LR]);
native_fn!(n_extendsfdf2, "extendsfdf2", [[0xee00, 0x0a10, 0xeeb7, 0x0ac0], D_RET]);
native_fn!(n_truncdfsf2, "truncdfsf2", [[0xec41, 0x0b10, 0xeeb7, 0x0bc0], S_RET]);
native_fn!(n_fixsfsi, "fixsfsi", [[0xee00, 0x0a10, 0xeebd, 0x0ac0], S_RET]);
native_fn!(n_fixunssfsi, "fixunssfsi", [[0xee00, 0x0a10, 0xeebc, 0x0ac0], S_RET]);
native_fn!(n_fixdfsi, "fixdfsi", [[0xec41, 0x0b10, 0xeebd, 0x0bc0], S_RET]);
native_fn!(n_fixunsdfsi, "fixunsdfsi", [[0xec41, 0x0b10, 0xeebc, 0x0bc0], S_RET]);
native_fn!(n_floatsisf, "floatsisf", [[0xee00, 0x0a10, 0xeeb8, 0x0ac0], S_RET]);
native_fn!(n_floatunsisf, "floatunsisf", [[0xee00, 0x0a10, 0xeeb8, 0x0a40], S_RET]);
native_fn!(n_floatsidf, "floatsidf", [[0xee00, 0x0a10, 0xeeb8, 0x0bc0], D_RET]);
native_fn!(n_floatunsidf, "floatunsidf", [[0xee00, 0x0a10, 0xeeb8, 0x0b40], D_RET]);

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[
    ("___addsf3", n_addsf3),
    ("___subsf3", n_subsf3),
    ("___mulsf3", n_mulsf3),
    ("___divsf3", n_divsf3),
    ("___adddf3", n_adddf3),
    ("___subdf3", n_subdf3),
    ("___muldf3", n_muldf3),
    ("___divdf3", n_divdf3),
    ("___addsf3vfp", n_addsf3),
    ("___subsf3vfp", n_subsf3),
    ("___mulsf3vfp", n_mulsf3),
    ("___divsf3vfp", n_divsf3),
    ("___adddf3vfp", n_adddf3),
    ("___subdf3vfp", n_subdf3),
    ("___muldf3vfp", n_muldf3),
    ("___divdf3vfp", n_divdf3),
    ("___eqsf2", n_eqsf2),
    ("___nesf2", n_eqsf2),
    ("___ltsf2", n_ltsf2),
    ("___lesf2", n_ltsf2),
    ("___gtsf2", n_gtsf2),
    ("___gesf2", n_gtsf2),
    ("___eqdf2", n_eqdf2),
    ("___nedf2", n_eqdf2),
    ("___ltdf2", n_ltdf2),
    ("___ledf2", n_ltdf2),
    ("___gtdf2", n_gtdf2),
    ("___gedf2", n_gtdf2),
    ("___unordsf2", n_unordsf2),
    ("___unorddf2", n_unorddf2),
    ("___eqsf2vfp", n_eqsf2vfp),
    ("___nesf2vfp", n_nesf2vfp),
    ("___ltsf2vfp", n_ltsf2vfp),
    ("___lesf2vfp", n_lesf2vfp),
    ("___gtsf2vfp", n_gtsf2vfp),
    ("___gesf2vfp", n_gesf2vfp),
    ("___unordsf2vfp", n_unordsf2),
    ("___eqdf2vfp", n_eqdf2vfp),
    ("___nedf2vfp", n_nedf2vfp),
    ("___ltdf2vfp", n_ltdf2vfp),
    ("___ledf2vfp", n_ledf2vfp),
    ("___gtdf2vfp", n_gtdf2vfp),
    ("___gedf2vfp", n_gedf2vfp),
    ("___unorddf2vfp", n_unorddf2),
    ("___extendsfdf2", n_extendsfdf2),
    ("___extendsfdf2vfp", n_extendsfdf2),
    ("___truncdfsf2", n_truncdfsf2),
    ("___truncdfsf2vfp", n_truncdfsf2),
    ("___fixsfsi", n_fixsfsi),
    ("___fixsfsivfp", n_fixsfsi),
    ("___fixdfsi", n_fixdfsi),
    ("___fixdfsivfp", n_fixdfsi),
    ("___fixunssfsi", n_fixunssfsi),
    ("___fixunssfsivfp", n_fixunssfsi),
    ("___fixunsdfsi", n_fixunsdfsi),
    ("___fixunsdfsivfp", n_fixunsdfsi),
    ("___floatsisf", n_floatsisf),
    ("___floatsisfvfp", n_floatsisf),
    ("___floatsidf", n_floatsidf),
    ("___floatsidfvfp", n_floatsidf),
    ("___floatunsisf", n_floatunsisf),
    ("___floatunssisfvfp", n_floatunsisf),
    ("___floatunsidf", n_floatunsidf),
    ("___floatunssidfvfp", n_floatunsidf),
];

fn fpclassify(m: &mut Machine) {
    let (a,): (f64,) = m.args();
    let r = match a.classify() {
        std::num::FpCategory::Nan => 1,
        std::num::FpCategory::Infinite => 2,
        std::num::FpCategory::Zero => 3,
        std::num::FpCategory::Normal => 4,
        std::num::FpCategory::Subnormal => 5,
    };
    m.ret_i32(r);
}

fn fpclassifyf(m: &mut Machine) {
    let (a,): (f32,) = m.args();
    let r = match a.classify() {
        std::num::FpCategory::Nan => 1,
        std::num::FpCategory::Infinite => 2,
        std::num::FpCategory::Zero => 3,
        std::num::FpCategory::Normal => 4,
        std::num::FpCategory::Subnormal => 5,
    };
    m.ret_i32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[("___fpclassify", fpclassify), ("___fpclassifyd", fpclassify), ("___fpclassifyf", fpclassifyf)];
