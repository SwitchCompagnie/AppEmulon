use super::fuzz::{describe, register_value, user_coprocessor, CASES, DATA_SIZE, STATE_CPSR};
use super::fuzz_vfp::harness::{d_value, fpscr_value};
use super::gen::Rng;
use super::gen_thumb::{pick_class, thumb_instruction, ThumbClass, IT_BLOCK};
use super::recorded::{Record, Recorder};
use super::*;
use crate::arm::decode::{decode, DecodeCtx};
use crate::arm::ir::vfp::FpSysReg;
use crate::arm::ir::{Encoding, Hint, Instr, Op, VfpOp};

const SLOT: u32 = CODE + 0x800;
const MAX_SEQUENCE: usize = 12;

const RECORDED: &[Record] = &[
    ("it-block", 81902, 0x4950587f3e02b1d3),
    ("t16-add-sub", 7319, 0x5a7354cd6a7d9d4e),
    ("t16-adr-add-sp", 7310, 0xa30e9065086e1212),
    ("t16-b", 5811, 0x710b6f23350a964d),
    ("t16-bcond-svc", 7123, 0x4695c1d76b83bb34),
    ("t16-bx-blx", 5766, 0x407c014cb88c4f2b),
    ("t16-cbz", 6542, 0x01f26ac9db1b606c),
    ("t16-data", 7105, 0x11d1d0a07fe94005),
    ("t16-high-reg", 7045, 0xb27e9a2e906432a9),
    ("t16-hint", 7311, 0xa07f5b29ca059702),
    ("t16-imm8", 7173, 0x1e5ea9a13db7da29),
    ("t16-ldm-stm", 6541, 0xbc4976f2a40f11a9),
    ("t16-ldr-literal", 7178, 0x9777deaae01911ec),
    ("t16-ldst-half", 6699, 0x5364e7d697599aab),
    ("t16-ldst-imm", 6589, 0x83568bff45c62351),
    ("t16-ldst-reg", 6702, 0xbb76f73a3e36534e),
    ("t16-ldst-sp", 6599, 0xc552637d5fa33b00),
    ("t16-misc", 6988, 0x71135d0247b582fa),
    ("t16-push-pop", 6283, 0x8882464d643e1874),
    ("t16-random", 6944, 0x863e8059a2b571e2),
    ("t16-shift-imm", 7182, 0x5c3127f777a01a44),
    ("t32-barrier", 7300, 0xe099c6827a4b7901),
    ("t32-bitfield-sat", 7261, 0x9a35ec408d6f9215),
    ("t32-bl-blx", 6181, 0x630682a42f51c593),
    ("t32-branch", 6174, 0xca2acdcd3915381b),
    ("t32-coprocessor", 7029, 0x8a7d086564c4b0b8),
    ("t32-cp15-barrier", 7231, 0x85ff2dd922553707),
    ("t32-data-reg", 7284, 0x5c82b32704ba0ef0),
    ("t32-dual-exclusive", 6733, 0x06872e30b0de7a59),
    ("t32-exclusive-bhd", 7170, 0x5ca3959f74bcaf2a),
    ("t32-hint", 7177, 0x5cea8778c064a18b),
    ("t32-ldm-stm", 6650, 0x2cc1dea904f13d73),
    ("t32-ldm-stm-plain", 6376, 0x3d7d8754783b5c33),
    ("t32-ldrd-strd", 6589, 0x3dfb9d802d9c2bd9),
    ("t32-ldrex", 6937, 0x3cf7f871c64304a6),
    ("t32-ldrex-strex", 7287, 0x8c206babd3643eb1),
    ("t32-ldst-imm12", 6848, 0x840fad8ca475bff0),
    ("t32-ldst-imm8", 6954, 0x75268d91213ce57d),
    ("t32-ldst-reg", 6800, 0x478a811f4085c281),
    ("t32-ldst-single", 6901, 0x26bfc2f8b4dd68eb),
    ("t32-load-literal", 7080, 0xc4c00eb9dbe8c448),
    ("t32-misc-control", 7309, 0xa0dbaba22ea6ae60),
    ("t32-modified-imm", 7078, 0x9052ee2495a1851e),
    ("t32-mrs", 7211, 0x28827f40768928df),
    ("t32-msr", 7198, 0x176acc14998b3282),
    ("t32-multiply", 7263, 0xf6e229a030d14964),
    ("t32-multiply-long", 7265, 0x1225b8a0f8abc9fc),
    ("t32-neon-data", 7098, 0x6e9c1bbf504e7617),
    ("t32-neon-load-store", 6962, 0xd493e867d68eff06),
    ("t32-plain-imm", 6987, 0xbbbc6fcf3584ffcf),
    ("t32-random", 7107, 0x30927927e5edfaa5),
    ("t32-shifted-reg", 7028, 0x9bf01afc2353beef),
    ("t32-tbb-tbh", 6485, 0x47b80360b5d318cd),
    ("t32-tls", 7274, 0xc5f3f2d44e70bb87),
    ("t32-tls-rw", 7167, 0x12dbf4290f5a6173),
    ("t32-vfp", 7181, 0x56ed9c653792c3b4),
    ("t32-vfp-load-store", 7170, 0x0605b1020be8d019),
];

fn privileged(w: u32, op: &Op) -> bool {
    if w <= 0xffff {
        return w & 0xffe8 == 0xb660;
    }
    let bit = |n: u32| w & (1 << n) != 0;
    if w & 0xf800_d000 == 0xf000_8000 && (w >> 23) & 7 == 7 {
        let op = (w >> 20) & 7;
        if bit(26) {
            return !bit(13) && op >= 6;
        }
        return match op {
            0 | 1 => bit(20) || w & 0x320 != 0,
            2 => (w >> 16) & 15 == 15 && !bit(11) && w & 0x700 != 0,
            5 => true,
            6 | 7 => bit(20) || bit(5),
            _ => false,
        };
    }
    let exception_return = w & 0xffff_8f00 == 0xea5f_0f00 || w & 0xfbff_8f00 == 0xf05f_0f00 || w & 0xff90_f0f0 == 0xfa10_f000 && (w >> 8) & 15 == 15;
    let srs_rfe = w & 0xfe40_0000 == 0xe800_0000 && matches!((w >> 23) & 3, 0 | 3);
    let cp = (w >> 8) & 15;
    let coprocessor = w & 0xec00_0000 == 0xec00_0000 && (w >> 24) & 3 != 3 && cp != 10 && cp != 11 && !user_coprocessor(op);
    exception_return || srs_rfe || coprocessor
}

fn skipped(w: u32, op: &Op) -> bool {
    matches!(op, Op::Unsupported | Op::Hint(Hint::Wfe) | Op::Hint(Hint::Wfi) | Op::SetEnd { big: true } | Op::Vfp(VfpOp::WriteSys { reg: FpSysReg::Fpexc, .. })) || privileged(w, op)
}

fn advance(it: u8) -> u8 {
    if it & 7 == 0 {
        0
    } else {
        (it & 0xe0) | ((it << 1) & 0x1f)
    }
}

fn ctx(pc: u32, it: u8) -> DecodeCtx {
    DecodeCtx { pc, thumb: true, in_it: it & 0xf != 0, last_in_it: it & 0xf == 8 }
}

struct Slot {
    addr: u32,
    word: u32,
    instr: Instr,
    class: &'static str,
}

fn sequence(rng: &mut Rng) -> Vec<Slot> {
    let mut slots: Vec<Slot> = Vec::new();
    let mut addr = SLOT;
    let mut it = 0u8;
    loop {
        let mut class: &'static ThumbClass = if slots.is_empty() && rng.chance(1, 4) { &IT_BLOCK } else { pick_class(rng) };
        let mut attempts = 0;
        let (word, instr) = loop {
            let word = thumb_instruction(rng, class);
            let instr = decode(word, &ctx(addr, it));
            if !skipped(word, &instr.op) && !(instr.len == 4 && word & 0xffff == 0xbf10) {
                break (word, instr);
            }
            attempts += 1;
            if attempts % 16 == 0 {
                class = pick_class(rng);
            }
        };
        it = match instr.op {
            Op::It { firstcond, mask } => firstcond << 4 | mask,
            _ => advance(it),
        };
        slots.push(Slot { addr, word, instr, class: class.name });
        addr += instr.len as u32;
        if it & 0xf == 0 || slots.len() >= MAX_SEQUENCE {
            return slots;
        }
    }
}

fn write_sequence(cpu: &mut Cpu, slots: &[Slot]) {
    for s in slots {
        if s.instr.len == 4 {
            cpu.mem_mut().write_u16(s.addr, (s.word >> 16) as u16);
            cpu.mem_mut().write_u16(s.addr + 2, s.word as u16);
        } else {
            cpu.mem_mut().write_u16(s.addr, s.word as u16);
        }
    }
    cpu.invalidate_code(SLOT & !0xfff, 0x1000);
}

fn itstate(cpsr: u32) -> u8 {
    (((cpsr >> 25) & 3) | ((cpsr >> 10) & 0x3f) << 2) as u8
}

fn listing(slots: &[Slot]) -> String {
    slots.iter().map(|s| format!("{:#x}: {} `{}`", s.addr, Encoding { word: s.word, thumb: true }, s.instr)).collect::<Vec<_>>().join("; ")
}

fn expected_it(model: u8, op: &Op, exit: &RunExit) -> u8 {
    let completed = *exit == RunExit::Timeout || matches!(op, Op::Svc { .. });
    match op {
        Op::It { firstcond, mask } if completed => firstcond << 4 | mask,
        _ if completed => advance(model),
        _ => model,
    }
}

fn run_sequence(rec: &mut Recorder, rng: &mut Rng, case: u64, slots: &[Slot]) {
    let code = SLOT..slots.last().map_or(SLOT, |s| s.addr + s.instr.len as u32);
    let mut model = 0u8;
    for (n, slot) in slots.iter().enumerate() {
        let label = || format!("case {case} step {n} [{}] {}", slot.class, listing(slots));
        let step = rec.step(label);
        let pc = step.after.regs[15];
        let it = itstate(step.after.cpsr);
        let jumped = pc != slot.addr + slot.instr.len as u32 && step.exit == RunExit::Timeout;
        if jumped && (it & 0xf != 0 || pc == slot.addr) || model & 0xf != 0 && step.fault.is_some() {
            return;
        }
        let expected = expected_it(model, &slot.instr.op, &step.exit);
        if it != expected {
            rec.fail(|| format!("{}: itstate {it:#04x} expected {expected:#04x}, before {}", label(), describe(&step.before)));
            return;
        }
        rec.record(slot.class, &step);
        if rec.wrote_to(code.clone()) || step.exit != RunExit::Timeout || jumped || slot.instr.op == Op::Hint(Hint::Yield) {
            return;
        }
        model = expected;
        if rng.chance(1, 8) {
            let s = rec.state();
            rec.restore(&s);
        }
    }
}

#[test]
fn random_thumb_instructions_keep_their_recorded_results() {
    let _serial = serial();
    let mut rng = Rng::new(0x7468_756d_6232_3021);
    let fill: Vec<u32> = (0..0x400u32).map(|i| 0xdf00_df00 | (i & 0xff) << 16 | ((i + 1) & 0xff)).collect();
    let mut rec = Recorder::new(&fill);
    rec.each(|cpu| cpu.set_thread_register(0x1234_5678));
    let mut data = vec![0u8; DATA_SIZE as usize];
    for case in 0..CASES {
        if case % 512 == 0 {
            for b in data.iter_mut() {
                *b = rng.u32() as u8;
            }
            rec.fill(&data);
        }
        let slots = sequence(&mut rng);
        let mut state = rec.state();
        for r in 0..15 {
            state.regs[r] = register_value(&mut rng);
        }
        state.regs[15] = SLOT;
        state.cpsr = (0x4000_01d3 & !STATE_CPSR) | (rng.u32() & STATE_CPSR) | CPSR_THUMB;
        state.fpscr = fpscr_value(&mut rng, true);
        for d in state.d.iter_mut() {
            *d = d_value(&mut rng);
        }
        rec.each(|cpu| write_sequence(cpu, &slots));
        rec.restore(&state);
        run_sequence(&mut rec, &mut rng, case, &slots);
        rec.rewind();
    }
    rec.finish(RECORDED);
}
