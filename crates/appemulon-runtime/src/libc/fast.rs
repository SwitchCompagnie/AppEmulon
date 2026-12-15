use crate::Machine;
use appemulon_cpu::{Cpu, GuestPtr, RunExit};

const HEAP: [u32; 132] = [
    0xE3500A01, 0x8A000016, 0xE2501001, 0x33A01000, 0xE381100F, 0xE16F1F11, 0xE261101C, 0xE59FC1C8, 0xE79C2101, 0xE2522001, 0x259F31CC, 0x20833881,
    0x27930102, 0x278C2101, 0x2040300C, 0x21A03223, 0x2203101F, 0x23A02001, 0x21A01112, 0x21A032A3, 0x259FC1A0, 0x279C2103, 0x21822001, 0x278C2103,
    0x212FFF1E, 0xE59FF194, 0xE3500000, 0x012FFF1E, 0xE59FC174, 0xE040100C, 0xE59F2170, 0xE1510002, 0x359F316C, 0x37D33621, 0x32432001, 0x33520009,
    0x2A000023, 0xE3A0C010, 0xE1A0C21C, 0xE24CC001, 0xE111000C, 0x1A00001E, 0xE92D0030, 0xE59FC140, 0xE7DCC621, 0xE02CC003, 0xE1A04221, 0xE204501F,
    0xE3A03001, 0xE1A05513, 0xE1A042A4, 0xE59F3124, 0xE7933104, 0xE1C53003, 0xE18CC003, 0xE59F3108, 0xE7933102, 0xE2431902, 0xE1A01FA1, 0xE2211001,
    0xE19CC001, 0x059F10FC, 0x0791C104, 0x01CCC005, 0x0781C104, 0x059F10F0, 0x00811882, 0x07810103, 0x02833001, 0x059F10D0, 0x07813102, 0xE8BD0030,
    0x012FFF1E, 0xE59FF0D8, 0xE0832190, 0xE3530000, 0x1A00000F, 0xE3520C02, 0x8A00000D, 0xE92D4004, 0xE1A00002, 0xEBFFFFAD, 0xE8BD4004, 0xE3520000,
    0x03A02001, 0xE282200F, 0xE3C2200F, 0xE3A01000, 0xE1A03000, 0xE4831004, 0xE2522004, 0x1AFFFFFC, 0xE12FFF1E, 0xE59FF08C, 0xE3500000, 0x01A00001,
    0x0AFFFF9E, 0xE59FC060, 0xE040200C, 0xE59F305C, 0xE1520003, 0x2A000013, 0xE59F3054, 0xE7D33622, 0xE2433001, 0xE3530009, 0x2A00000E, 0xE3A0C010,
    0xE1A0C31C, 0xE151000C, 0x8A00000A, 0xE24C3001, 0xE1120003, 0x1A000007, 0xE1A02222, 0xE202301F, 0xE1A022A2, 0xE59FC01C, 0xE79CC102, 0xE1A0C33C,
    0xE31C0001, 0x112FFF1E, 0xE59FF01C, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

const MUTEX: [u32; 82] = [
    0xE59FC12C, 0xE59CC000, 0xE5901000, 0xE59F2124, 0xE1510002, 0x05901004, 0x03510000, 0x0580C004, 0x03A01001, 0x05801008, 0x03A00000, 0x012FFF1E,
    0xE5901000, 0xE59F20FC, 0xE0211002, 0xE5902004, 0xE022200C, 0xE1811002, 0xE590200C, 0xE2222002, 0xE1811002, 0xE3510000, 0x05902008, 0x02822001,
    0x05802008, 0x03A00000, 0x012FFF1E, 0xE59FF0C8, 0xE59FC0BC, 0xE59CC000, 0xE5901000, 0xE59F20B4, 0xE1510002, 0x05901004, 0x03510000, 0x0580C004,
    0x03A01001, 0x05801008, 0x03A00000, 0x012FFF1E, 0xE5901000, 0xE59F208C, 0xE0211002, 0xE5902004, 0xE022200C, 0xE1811002, 0xE590200C, 0xE2222002,
    0xE1811002, 0xE3510000, 0x05902008, 0x02822001, 0x05802008, 0x03A00000, 0x012FFF1E, 0xE59FF05C, 0xE59FC04C, 0xE59CC000, 0xE5901000, 0xE59F2044,
    0xE0211002, 0xE5902004, 0xE022200C, 0xE1811002, 0xE5902008, 0xE3520000, 0x03811001, 0xE3510000, 0x02422001, 0x05802008, 0x02623000, 0x01833002,
    0x000C3FC3, 0x05803004, 0x03A00000, 0x012FFF1E, 0xE59FF00C, 0, 0, 0, 0, 0,
];

const SORT: [u32; 171] = [
    0xE92D4DF0, 0xE59D8020, 0xE1A04000, 0xE1A05001, 0xE1A06002, 0xE1A07003, 0xE3560000, 0x0A00000B, 0xE1A000A6, 0xE02A5790, 0xE1A00004, 0xE1A0100A,
    0xE12FFF38, 0xE3500000, 0x01A0000A, 0x0A000004, 0xC08A5007, 0xC2466001, 0xE1A060A6, 0xEAFFFFF1, 0xE3A00000, 0xE8BD8DF0, 0xE3510002, 0x312FFF1E,
    0xE3520000, 0x012FFF1E, 0xE3520C01, 0x8A000014, 0xE92D4DF0, 0xE282C007, 0xE3CCC007, 0xE04DD08C, 0xE24DD018, 0xE1A0800D, 0xE5880000, 0xE5882004,
    0xE5883008, 0xE2884018, 0xE588400C, 0xE084400C, 0xE5884010, 0xE588C014, 0xE3A06000, 0xE2417001, 0xEB000004, 0xE598C014, 0xE288D018, 0xE08DD08C,
    0xE8BD8DF0, 0xE59FF1DC, 0xE92D4DF0, 0xE1560007, 0xAA000064, 0xE0470006, 0xE350000C, 0xAA00001C, 0xE2864001, 0xE1540007, 0xCA00005E, 0xE1A05004,
    0xE1550006, 0xDA000014, 0xE5980004, 0xE5981000, 0xE02B1095, 0xE04BA000, 0xE1A0000A, 0xE1A0100B, 0xE598C008, 0xE12FFF3C, 0xE3500000, 0xDA00000A,
    0xE598000C, 0xE1A0100A, 0xEB00004F, 0xE1A0000A, 0xE1A0100B, 0xEB00004C, 0xE1A0000B, 0xE598100C, 0xEB000049, 0xE2455001, 0xEAFFFFE8, 0xE2844001,
    0xEAFFFFE3, 0xE0470006, 0xE08600A0, 0xE5982004, 0xE5981000, 0xE0211290, 0xE5980010, 0xEB00003E, 0xE1A04006, 0xE1A05007, 0xE1540005, 0xCA000029,
    0xE1540007, 0xAA000008, 0xE5982004, 0xE5981000, 0xE0201294, 0xE5981010, 0xE598C008, 0xE12FFF3C, 0xE3500000, 0xB2844001, 0xBAFFFFF4, 0xE1550006,
    0xDA000008, 0xE5982004, 0xE5981000, 0xE0201295, 0xE5981010, 0xE598C008, 0xE12FFF3C, 0xE3500000, 0xC2455001, 0xCAFFFFF4, 0xE1540005, 0xCA000011,
    0xE5982004, 0xE5981000, 0xE02A1294, 0xE02B1295, 0xE15A000B, 0x0A000008, 0xE598000C, 0xE1A0100A, 0xEB000019, 0xE1A0000A, 0xE1A0100B, 0xEB000016,
    0xE1A0000B, 0xE598100C, 0xEB000013, 0xE2844001, 0xE2455001, 0xEAFFFFD3, 0xE0450006, 0xE0471004, 0xE1500001, 0xAA000005, 0xE1A0A007, 0xE1A07005,
    0xEBFFFFA0, 0xE1A0700A, 0xE1A06004, 0xEAFFFF9E, 0xE1A0A006, 0xE1A06004, 0xEBFFFF9A, 0xE1A0600A, 0xE1A07005, 0xEAFFFF98, 0xE8BD8DF0, 0xE5982004,
    0xE1803001, 0xE1833002, 0xE3130003, 0x1A000004, 0xE4913004, 0xE4803004, 0xE2522004, 0x1AFFFFFB, 0xE12FFF1E, 0xE4D13001, 0xE4C03001, 0xE2522001,
    0x1AFFFFFB, 0xE12FFF1E, 0,
];

const STRCASECMP: [u32; 15] = [
    0xE4D02001, 0xE4D13001, 0xE242C041, 0xE35C001A, 0x32822020, 0xE243C041, 0xE35C001A, 0x32833020, 0xE3520001, 0x21520003, 0x0AFFFFF4, 0xE0520003,
    0x83A00001, 0x33E00000, 0xE12FFF1E,
];
const STRNCMP: [u32; 14] = [
    0xE3520000, 0x03A00000, 0x012FFF1E, 0xE4D03001, 0xE4D1C001, 0xE2522001, 0x0A000002, 0xE3530001, 0x2153000C, 0x0AFFFFF8, 0xE053000C, 0x83A00001,
    0x33E00000, 0xE12FFF1E,
];
const STRNCASECMP: [u32; 22] = [
    0xE3520000, 0x03A00000, 0x012FFF1E, 0xE92D0010, 0xE4D03001, 0xE4D1C001, 0xE2434041, 0xE354001A, 0x32833020, 0xE24C4041, 0xE354001A, 0x328CC020,
    0xE2522001, 0x0A000002, 0xE3530001, 0x2153000C, 0x0AFFFFF2, 0xE8BD0010, 0xE053000C, 0x83A00001, 0x33E00000, 0xE12FFF1E,
];

pub const GUEST_CODE: &[(&str, &[u32], bool)] = &[("_strcasecmp", &STRCASECMP, false), ("_strncmp", &STRNCMP, false), ("_strncasecmp", &STRNCASECMP, false)];

enum Literals {
    Heap,
    Mutex,
    Hosts,
}

struct Block {
    kind: Literals,
    code: &'static [u32],
    entries: &'static [(&'static str, u32)],
    fallbacks: &'static [&'static str],
    literals: u32,
    atomic: &'static [(u32, u32)],
}

const HEAP_BLOCK: Block = Block {
    kind: Literals::Heap,
    code: &HEAP,
    entries: &[("_malloc", 0), ("_free", 26), ("_calloc", 74), ("_realloc", 94)],
    fallbacks: &["_malloc", "_free", "_calloc", "_realloc"],
    literals: 123,
    atomic: &[(0, 74), (94, 123)],
};

const CXX_HEAP_BLOCK: Block = Block {
    kind: Literals::Heap,
    code: &HEAP,
    entries: &[("__Znwm", 0), ("__Znam", 0), ("__ZdlPv", 26), ("__ZdaPv", 26)],
    fallbacks: &["__Znwm", "__ZdlPv", "_calloc", "_realloc"],
    literals: 123,
    atomic: &[(0, 74), (94, 123)],
};

const MUTEX_BLOCK: Block = Block {
    kind: Literals::Mutex,
    code: &MUTEX,
    entries: &[("_pthread_mutex_lock", 0), ("_pthread_mutex_trylock", 28), ("_pthread_mutex_unlock", 56)],
    fallbacks: &["_pthread_mutex_lock", "_pthread_mutex_trylock", "_pthread_mutex_unlock"],
    literals: 77,
    atomic: &[(0, 77)],
};

const SORT_BLOCK: Block = Block {
    kind: Literals::Hosts,
    code: &SORT,
    entries: &[("_bsearch", 0), ("_qsort", 22)],
    fallbacks: &["_qsort"],
    literals: 170,
    atomic: &[],
};

const BLOCKS: [&Block; 4] = [&HEAP_BLOCK, &CXX_HEAP_BLOCK, &MUTEX_BLOCK, &SORT_BLOCK];

fn prefix(m: &mut Machine, b: &Block) -> Vec<u32> {
    match b.kind {
        Literals::Heap => {
            let h = m.heap.guest_heap();
            vec![h.base, h.span, h.pages, h.bits, h.stacks]
        }
        Literals::Mutex => {
            let cell = super::self_cell(m);
            vec![cell, super::sync::MUTEX_SIG]
        }
        Literals::Hosts => Vec::new(),
    }
}

fn link(code: &[u32], literals: u32, prefix: &[u32], hosts: &[GuestPtr]) -> Vec<u32> {
    let mut words = code.to_vec();
    for (i, w) in prefix.iter().chain(hosts).enumerate() {
        words[literals as usize + i] = *w;
    }
    words
}

pub fn install(m: &mut Machine, name: &str) -> Option<GuestPtr> {
    let b = BLOCKS.into_iter().find(|b| b.entries.iter().any(|(n, _)| *n == name))?;
    let mut hosts = Vec::new();
    for f in b.fallbacks {
        let host = *m.dyld.fn_table.get(*f)?;
        hosts.push(crate::dyld::host_fn_trampoline(m, f, host));
    }
    let pre = prefix(m, b);
    let words = link(b.code, b.literals, &pre, &hosts);
    let pages = (words.len() as u32 * 4 + 0xfff) & !0xfff;
    let at = (m.alloc_static(pages + 0xfff) + 0xfff) & !0xfff;
    for (i, w) in words.iter().enumerate() {
        m.mem_mut().write_u32(at + i as u32 * 4, *w);
    }
    if m.fw.libc.fast.trap == 0 {
        m.fw.libc.fast.trap = crate::dyld::host_fn_trampoline(m, "<preempted routine return>", stray_trap);
    }
    for (s, e) in b.atomic {
        m.fw.libc.fast.atomic.push((at + s * 4, at + e * 4));
    }
    let mut found = None;
    for (n, off) in b.entries {
        let p = at + off * 4;
        m.dyld.symbols.insert(n.to_string(), p);
        if *n == name {
            found = Some(p);
        }
    }
    found
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    atomic: Vec<(GuestPtr, GuestPtr)>,
    trap: GuestPtr,
}

fn stray_trap(m: &mut Machine) {
    m.crash("the preempted routine return trampoline was reached outside a preempted routine");
}

pub fn finish(cpu: &mut Cpu, atomic: &[(GuestPtr, GuestPtr)], trap: GuestPtr, run: fn(&mut Cpu) -> RunExit) -> Option<RunExit> {
    let pc = cpu.pc();
    if !atomic.iter().any(|&(s, e)| pc >= s && pc < e) {
        return None;
    }
    let lr = cpu.lr();
    cpu.set_reg(14, trap);
    loop {
        match run(cpu) {
            RunExit::Timeout => {}
            RunExit::Svc(_) if cpu.pc().wrapping_sub(4) == trap => {
                cpu.set_pc_with_thumb(lr);
                return None;
            }
            other => {
                if cpu.lr() == trap {
                    cpu.set_reg(14, lr);
                }
                return Some(other);
            }
        }
    }
}

pub fn in_atomic(m: &Machine, pc: GuestPtr) -> bool {
    m.fw.libc.fast.atomic.iter().any(|&(s, e)| pc >= s && pc < e)
}

pub fn finish_preempted(m: &mut Machine, exit: RunExit) -> RunExit {
    match exit {
        RunExit::Timeout if !m.fw.libc.fast.atomic.is_empty() => {
            let st = &m.fw.libc.fast;
            finish(&mut m.cpu, &st.atomic, st.trap, Cpu::run).unwrap_or(RunExit::Timeout)
        }
        e => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc::Allocator;
    use crate::libc::stdlib::{sort_range, SortAccess};
    use appemulon_cpu::{Cpu, RunExit};
    use std::collections::HashMap;

    const RET: u32 = 0x8000;
    const HOSTS: u32 = 0x8100;
    const CODE: u32 = 0x10000;
    const SCRATCH: u32 = 0x40_0000;
    const STACK: u32 = 0x30_0000;

    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct Rig {
        cpu: Cpu,
        seed: u64,
        _serial: std::sync::MutexGuard<'static, ()>,
    }

    enum Exit {
        Done(u32),
        Host(u32),
    }

    impl Rig {
        fn new() -> Self {
            let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            let mut cpu = Cpu::new().unwrap();
            cpu.mem_mut().write_u32(RET, 0xEF00_0000);
            for i in 0..8 {
                cpu.mem_mut().write_u32(HOSTS + i * 4, 0xEF00_0001 + i);
            }
            Rig { cpu, seed: 0x2545_f491_4f6c_dd1d, _serial: serial }
        }

        fn load(&mut self, b: &Block, at: u32, prefix: &[u32]) {
            self.load_at(b, at, prefix, 1);
        }

        fn load_at(&mut self, b: &Block, at: u32, prefix: &[u32], first_svc: u32) {
            let hosts: Vec<u32> = (0..b.fallbacks.len() as u32).map(|i| HOSTS + (first_svc - 1 + i) * 4).collect();
            for (i, w) in link(b.code, b.literals, prefix, &hosts).iter().enumerate() {
                self.cpu.mem_mut().write_u32(at + i as u32 * 4, *w);
            }
        }

        fn run(&mut self, at: u32, args: &[u32]) -> Exit {
            self.run_nested(at, args, &mut |_, _| None)
        }

        fn run_nested(&mut self, at: u32, args: &[u32], host: &mut dyn FnMut(u32, &mut Cpu) -> Option<u32>) -> Exit {
            for (i, a) in args.iter().take(4).enumerate() {
                self.cpu.set_reg(i, *a);
            }
            let sp = STACK - 0x100;
            for (i, a) in args.iter().skip(4).enumerate() {
                self.cpu.mem_mut().write_u32(sp + i as u32 * 4, *a);
            }
            self.cpu.set_reg(13, sp);
            self.cpu.set_reg(14, RET);
            self.cpu.set_pc_with_thumb(at);
            let exit = loop {
                match self.cpu.run() {
                    RunExit::Svc(0) => break Exit::Done(self.cpu.reg(0)),
                    RunExit::Svc(n) if self.cpu.lr() != RET => {
                        let v = host(n, &mut self.cpu).unwrap_or_else(|| panic!("nested host call {n}"));
                        self.cpu.set_reg(0, v);
                        let lr = self.cpu.lr();
                        self.cpu.set_pc_with_thumb(lr);
                    }
                    RunExit::Svc(n) => break Exit::Host(n),
                    e => panic!("{e:?}"),
                }
            };
            if let Exit::Done(_) = exit {
                assert_eq!(self.cpu.sp(), sp, "stack balanced");
            }
            exit
        }

        fn next(&mut self) -> u64 {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            self.seed
        }
    }

    fn entry(b: &Block, name: &str) -> u32 {
        CODE + b.entries.iter().find(|(n, _)| *n == name).unwrap().1 * 4
    }

    #[test]
    fn blocks_fit_one_page() {
        for b in BLOCKS {
            assert!(b.code.len() * 4 <= 0x1000);
            assert_eq!(b.literals as usize + b.fallbacks.len() + prefix_len(b), b.code.len());
        }
    }

    fn prefix_len(b: &Block) -> usize {
        match b.kind {
            Literals::Heap => 5,
            Literals::Mutex => 2,
            Literals::Hosts => 0,
        }
    }

    fn capacity(size: u32) -> u32 {
        size.max(16).next_power_of_two()
    }

    #[test]
    fn heap_routines() {
        let mut r = Rig::new();
        let mut heap = Allocator::new(crate::HEAP_BASE, crate::HEAP_END, r.cpu.mem_mut());
        let h = heap.guest_heap();
        r.load(&HEAP_BLOCK, CODE, &[h.base, h.span, h.pages, h.bits, h.stacks]);
        let (malloc, free, calloc, realloc) = (entry(&HEAP_BLOCK, "_malloc"), entry(&HEAP_BLOCK, "_free"), entry(&HEAP_BLOCK, "_calloc"), entry(&HEAP_BLOCK, "_realloc"));
        let mut live: HashMap<u32, u32> = HashMap::new();
        let mut guest_hits = [0u32; 4];
        let check_new = |live: &HashMap<u32, u32>, p: u32, cap: u32| {
            for (&q, &c) in live {
                assert!(p + cap <= q || q + c <= p, "{p:#x}+{cap:#x} overlaps {q:#x}+{c:#x}");
            }
        };
        for step in 0..60_000u32 {
            let op = r.next() % 10;
            let size = match r.next() % 8 {
                0 => 0,
                1..=4 => (r.next() % 200) as u32,
                5 | 6 => (r.next() % 5000) as u32,
                _ => (r.next() % 70_000) as u32,
            };
            let victim = if live.is_empty() { None } else { live.keys().nth((r.next() % live.len() as u64) as usize).copied() };
            match (op, victim) {
                (0..=3, _) => {
                    let p = match r.run(malloc, &[size]) {
                        Exit::Done(p) => {
                            guest_hits[0] += 1;
                            assert!(size <= 4096);
                            p
                        }
                        Exit::Host(1) => heap.alloc(size),
                        _ => panic!("malloc fallback"),
                    };
                    let cap = heap.capacity_of(p).unwrap();
                    assert!(cap >= size.max(1));
                    if size <= 4096 {
                        assert_eq!(cap, capacity(size));
                    }
                    check_new(&live, p, cap);
                    r.cpu.mem_mut().fill(p, 0xa5, cap);
                    live.insert(p, cap);
                }
                (4, _) => {
                    let n = (r.next() % 40) as u32;
                    let each = (r.next() % 40) as u32;
                    let p = match r.run_nested(calloc, &[n, each], &mut |k, cpu| (k == 1).then(|| heap.alloc(cpu.reg(0)))) {
                        Exit::Done(p) => {
                            guest_hits[2] += 1;
                            assert!(n * each <= 512);
                            p
                        }
                        Exit::Host(3) => {
                            let p = heap.alloc(n * each);
                            r.cpu.mem_mut().fill(p, 0, (n * each).max(1));
                            p
                        }
                        _ => panic!("calloc fallback"),
                    };
                    let cap = heap.capacity_of(p).unwrap();
                    assert_eq!(cap, capacity(n * each));
                    assert!(r.cpu.mem().bytes(p, (n * each).max(1)).iter().all(|b| *b == 0), "calloc zeroed");
                    check_new(&live, p, cap);
                    live.insert(p, cap);
                }
                (5..=8, Some(p)) => {
                    match r.run(free, &[p]) {
                        Exit::Done(_) => {
                            guest_hits[1] += 1;
                            assert!(live[&p] <= 4096);
                        }
                        Exit::Host(2) => assert!(heap.free(p)),
                        _ => panic!("free fallback"),
                    }
                    live.remove(&p);
                    assert!(!heap.is_live(p));
                    assert_eq!(heap.capacity_of(p), None);
                }
                (9, Some(p)) => {
                    let cap = live[&p];
                    let q = match r.run(realloc, &[p, size]) {
                        Exit::Done(q) => {
                            guest_hits[3] += 1;
                            assert!(size <= cap && cap <= 4096);
                            q
                        }
                        Exit::Host(4) => {
                            if size <= cap {
                                p
                            } else {
                                let q = heap.alloc(size);
                                r.cpu.mem_mut().copy_within(p, q, cap);
                                assert!(heap.free(p));
                                q
                            }
                        }
                        _ => panic!("realloc fallback"),
                    };
                    live.remove(&p);
                    let qcap = heap.capacity_of(q).unwrap();
                    check_new(&live, q, qcap);
                    live.insert(q, qcap);
                }
                _ => {
                    let p = match r.run(realloc, &[0, size]) {
                        Exit::Done(p) => p,
                        Exit::Host(1) => heap.alloc(size),
                        _ => panic!("realloc of NULL"),
                    };
                    let cap = heap.capacity_of(p).unwrap();
                    check_new(&live, p, cap);
                    live.insert(p, cap);
                    assert!(matches!(r.run(free, &[0]), Exit::Done(_)));
                    let bogus = h.base + 0x10_0000 + (step % 64) * 4;
                    assert!(matches!(r.run(free, &[bogus]), Exit::Host(2)));
                    assert!(matches!(r.run(realloc, &[bogus, 1]), Exit::Host(4)));
                }
            }
            if step % 4096 == 0 {
                for (&p, &c) in &live {
                    assert_eq!(heap.capacity_of(p), Some(c));
                }
                let total: u64 = live.values().map(|c| *c as u64).sum();
                assert_eq!(heap.used_bytes(), total);
            }
        }
        assert!(guest_hits.iter().all(|n| *n > 1000), "{guest_hits:?}");
        let p = heap.alloc(64);
        assert!(matches!(r.run(free, &[p]), Exit::Done(_)));
        assert!(matches!(r.run(free, &[p]), Exit::Host(2)));
        assert!(!heap.free(p));
        let p = heap.alloc(64);
        heap.set_protected(&[(p & !0xfff, (p & !0xfff) + 0x1000)]);
        assert!(matches!(r.run(free, &[p]), Exit::Host(2)));
        assert!(matches!(r.run(realloc, &[p, 8]), Exit::Host(4)));
        heap.set_protected(&[]);
        assert!(matches!(r.run(realloc, &[p, 8]), Exit::Done(q) if q == p));
        assert!(matches!(r.run(free, &[p]), Exit::Done(_)));
    }

    const STRESS: [u32; 33] = [
        0xE3A06000, 0xE59F0060, 0xE59FC064, 0xE12FFF3C, 0xE59F2058, 0xE5921000, 0xE2811001, 0xE5821000, 0xE59F0044, 0xE59FC04C, 0xE12FFF3C, 0xE206007F,
        0xE0800007, 0xE59FC040, 0xE12FFF3C, 0xE5806000, 0xE1A08000, 0xE206100F, 0xE7950101, 0xE7858101, 0xE3500000, 0x159FC024, 0x112FFF3C, 0xE2866001,
        0xE1560004, 0x3AFFFFE6, 0xEF000009, 0, 0, 0, 0, 0, 0,
    ];

    const STRESS_SELF: u32 = SCRATCH;
    const STRESS_MX: u32 = SCRATCH + 0x200;
    const STRESS_COUNTER: u32 = SCRATCH + 0x300;
    const STRESS_RINGS: u32 = SCRATCH + 0x1000;
    const STRESS_MUTEX_AT: u32 = CODE + 0x1000;
    const STRESS_PROG_AT: u32 = CODE + 0x2000;
    const STRESS_TRAP: u32 = HOSTS + 7 * 4;

    #[derive(Clone, Copy, PartialEq)]
    enum Preempt {
        Steps,
        Watchdog,
    }

    struct Stress {
        r: Rig,
        heap: Allocator,
        atomic: Vec<(u32, u32)>,
        inside: u32,
    }

    fn stress_rig() -> Stress {
        let mut r = Rig::new();
        let heap = Allocator::new(crate::HEAP_BASE, crate::HEAP_END, r.cpu.mem_mut());
        let h = heap.guest_heap();
        r.load_at(&HEAP_BLOCK, CODE, &[h.base, h.span, h.pages, h.bits, h.stacks], 1);
        r.load_at(&MUTEX_BLOCK, STRESS_MUTEX_AT, &[STRESS_SELF, crate::libc::sync::MUTEX_SIG], 5);
        let unlock = entry(&MUTEX_BLOCK, "_pthread_mutex_unlock") - CODE + STRESS_MUTEX_AT;
        let lits = [STRESS_MX, STRESS_COUNTER, STRESS_MUTEX_AT, unlock, entry(&HEAP_BLOCK, "_malloc"), entry(&HEAP_BLOCK, "_free")];
        for (i, w) in STRESS.iter().take(27).chain(lits.iter()).enumerate() {
            r.cpu.mem_mut().write_u32(STRESS_PROG_AT + i as u32 * 4, *w);
        }
        let mut atomic: Vec<(u32, u32)> = HEAP_BLOCK.atomic.iter().map(|(s, e)| (CODE + s * 4, CODE + e * 4)).collect();
        atomic.extend(MUTEX_BLOCK.atomic.iter().map(|(s, e)| (STRESS_MUTEX_AT + s * 4, STRESS_MUTEX_AT + e * 4)));
        Stress { r, heap, atomic, inside: 0 }
    }

    #[test]
    fn preempted_every_few_instructions() {
        let mut s = stress_rig();
        for _ in 0..4 {
            stress_round(&mut s, Preempt::Steps, 20_000);
        }
        assert!(s.inside > 1000, "only {} preemptions inside the routines", s.inside);
    }

    #[test]
    fn preempted_by_watchdog() {
        let mut s = stress_rig();
        let mut rounds = 0u32;
        while s.inside < 100 {
            rounds += 1;
            assert!(rounds <= 1000, "only {} preemptions inside the routines", s.inside);
            stress_round(&mut s, Preempt::Watchdog, 500_000);
        }
    }

    fn stress_round(s: &mut Stress, mode: Preempt, iter: u32) {
        let r = &mut s.r;
        for (i, w) in [crate::libc::sync::MUTEX_SIG, 0, 0, 0].iter().enumerate() {
            r.cpu.mem_mut().write_u32(STRESS_MX + i as u32 * 4, *w);
        }
        r.cpu.mem_mut().write_u32(STRESS_COUNTER, 0);
        r.cpu.mem_mut().fill(STRESS_RINGS, 0, 128);
        let handles = [0x0f10_0040u32, 0x0f10_0080];
        let mut states: Vec<_> = (0..2u32)
            .map(|t| {
                r.cpu.set_reg(4, iter);
                r.cpu.set_reg(5, STRESS_RINGS + t * 64);
                r.cpu.set_reg(7, t * 200);
                r.cpu.set_reg(13, STACK - t * 0x1_0000);
                r.cpu.set_reg(14, RET);
                r.cpu.set_pc_with_thumb(STRESS_PROG_AT);
                r.cpu.save()
            })
            .collect();
        let mut done = [false; 2];
        let mut t = 0usize;
        while !done.iter().all(|d| *d) {
            if done[t] {
                t ^= 1;
            }
            r.cpu.restore(&states[t]);
            r.cpu.mem_mut().write_u32(STRESS_SELF, handles[t]);
            loop {
                let resume = |cpu: &mut Cpu, v: u32| {
                    cpu.set_reg(0, v);
                    let lr = cpu.lr();
                    cpu.set_pc_with_thumb(lr);
                };
                let n = r.next();
                let exit = match mode {
                    Preempt::Steps => r.cpu.run_steps(1 + (n % 150) as usize),
                    Preempt::Watchdog => r.cpu.run_for(1 + n % 300),
                };
                let exit = match exit {
                    RunExit::Timeout => {
                        let pc = r.cpu.pc();
                        if s.atomic.iter().any(|&(a, b)| pc >= a && pc < b) {
                            s.inside += 1;
                        }
                        finish(&mut r.cpu, &s.atomic, STRESS_TRAP, if mode == Preempt::Steps { |c: &mut Cpu| c.run_steps(1 << 20) } else { Cpu::run }).unwrap_or(RunExit::Timeout)
                    }
                    e => e,
                };
                match exit {
                    RunExit::Timeout => break,
                    RunExit::Svc(9) => {
                        done[t] = true;
                        break;
                    }
                    RunExit::Svc(1) => {
                        let p = s.heap.alloc(r.cpu.reg(0));
                        resume(&mut r.cpu, p);
                    }
                    RunExit::Svc(2) => {
                        assert!(s.heap.free(r.cpu.reg(0)));
                        resume(&mut r.cpu, 0);
                    }
                    RunExit::Svc(5) => {
                        let owner = r.cpu.mem().read_u32(STRESS_MX + 4);
                        assert_ne!(owner, handles[t]);
                        if owner == 0 {
                            r.cpu.mem_mut().write_u32(STRESS_MX + 4, handles[t]);
                            r.cpu.mem_mut().write_u32(STRESS_MX + 8, 1);
                            resume(&mut r.cpu, 0);
                        } else {
                            r.cpu.set_pc_with_thumb(STRESS_MUTEX_AT);
                            break;
                        }
                    }
                    e => panic!("{e:?} at {:#x}", r.cpu.pc()),
                }
            }
            states[t] = r.cpu.save();
            t ^= 1;
        }
        assert_eq!(r.cpu.mem().read_u32(STRESS_COUNTER), 2 * iter);
        let mut live: Vec<(u32, u32)> = Vec::new();
        for t in 0..2u32 {
            for k in 0..16u32 {
                let p = r.cpu.mem().read_u32(STRESS_RINGS + t * 64 + k * 4);
                let i = r.cpu.mem().read_u32(p);
                assert_eq!(i % 16, k);
                let cap = s.heap.capacity_of(p).unwrap_or_else(|| panic!("ring block {p:#x} of thread {t} is not live"));
                assert_eq!(cap, capacity((i & 127) + t * 200));
                live.push((p, cap));
            }
        }
        live.sort();
        assert!(live.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0));
        for (p, _) in live {
            assert!(s.heap.free(p));
        }
        assert_eq!(s.heap.used_bytes(), 0);
    }

    #[test]
    fn mutex_routines() {
        const SELF: u32 = SCRATCH;
        const MX: u32 = SCRATCH + 0x100;
        const A: u32 = 0x0f10_0040;
        const B: u32 = 0x0f10_0080;
        let mut r = Rig::new();
        r.load(&MUTEX_BLOCK, CODE, &[SELF, crate::libc::sync::MUTEX_SIG]);
        let (lock, trylock, unlock) = (entry(&MUTEX_BLOCK, "_pthread_mutex_lock"), entry(&MUTEX_BLOCK, "_pthread_mutex_trylock"), entry(&MUTEX_BLOCK, "_pthread_mutex_unlock"));
        for _ in 0..20_000 {
            let sig = match r.next() % 4 {
                0 => 0x32AA_ABA7,
                _ => crate::libc::sync::MUTEX_SIG,
            };
            let owner = [0, 0, A, B][(r.next() % 4) as usize];
            let depth = if owner == 0 { 0 } else { (r.next() % 4) as u32 };
            let me = if r.next() % 2 == 0 { A } else { B };
            let kind = (r.next() % 3) as u32;
            let state = [sig, owner, depth, kind];
            let (name, at, host) = [("lock", lock, 1), ("trylock", trylock, 2), ("unlock", unlock, 3)][(r.next() % 3) as usize];
            for (i, w) in state.iter().enumerate() {
                r.cpu.mem_mut().write_u32(MX + i as u32 * 4, *w);
            }
            r.cpu.mem_mut().write_u32(SELF, me);
            let after: Vec<u32> = (0..4).map(|i| r.cpu.mem().read_u32(MX + i * 4)).collect();
            let fast = sig == crate::libc::sync::MUTEX_SIG && if name == "unlock" { owner == me && depth >= 1 } else { owner == 0 || (owner == me && kind == 2) };
            match r.run(at, &[MX]) {
                Exit::Done(v) => {
                    assert!(fast, "{name} {state:?} me={me:#x}");
                    assert_eq!(v, 0);
                    let want = match (name, owner) {
                        ("unlock", _) if depth == 1 => [sig, 0, 0, kind],
                        ("unlock", _) => [sig, me, depth - 1, kind],
                        (_, 0) => [sig, me, 1, kind],
                        _ => [sig, me, depth + 1, kind],
                    };
                    for (i, w) in want.iter().enumerate() {
                        assert_eq!(r.cpu.mem().read_u32(MX + i as u32 * 4), *w, "{name} word {i}");
                    }
                }
                Exit::Host(n) => {
                    assert!(!fast, "{name} {state:?}");
                    assert_eq!(n, host);
                    assert_eq!(r.cpu.reg(0), MX);
                    let now: Vec<u32> = (0..4).map(|i| r.cpu.mem().read_u32(MX + i * 4)).collect();
                    assert_eq!(now, after);
                }
            }
        }
    }

    fn reference(a: &[u8], b: &[u8], n: Option<usize>, fold: bool) -> i32 {
        let prep = |s: &[u8]| -> Vec<u8> {
            let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
            let end = n.map_or(end, |n| end.min(n));
            s[..end].iter().map(|c| if fold { c.to_ascii_lowercase() } else { *c }).collect()
        };
        let (x, y) = (prep(a), prep(b));
        for (p, q) in x.iter().zip(y.iter()) {
            if p != q {
                return (*p as i32 - *q as i32).signum();
            }
        }
        (x.len() as i32 - y.len() as i32).signum()
    }

    #[test]
    fn string_compare() {
        let mut r = Rig::new();
        let mut at = CODE;
        let mut routines = Vec::new();
        for (name, code, _) in GUEST_CODE {
            for (i, w) in code.iter().enumerate() {
                r.cpu.mem_mut().write_u32(at + i as u32 * 4, *w);
            }
            routines.push((*name, at));
            at += 0x100;
        }
        let alphabet = b"aAbBzZ@[`{\x7f\x80\xc1\xe1\x01";
        for _ in 0..40_000 {
            let len = (r.next() % 12) as usize;
            let a: Vec<u8> = (0..len).map(|_| alphabet[(r.next() % alphabet.len() as u64) as usize]).chain([0]).collect();
            let mut b = a.clone();
            match r.next() % 4 {
                0 => b = (0..(r.next() % 12) as usize).map(|_| alphabet[(r.next() % alphabet.len() as u64) as usize]).chain([0]).collect(),
                1 if len > 0 => {
                    let i = (r.next() % len as u64) as usize;
                    b[i] = alphabet[(r.next() % alphabet.len() as u64) as usize];
                }
                2 if len > 0 => {
                    b.truncate((r.next() % len as u64) as usize);
                    b.push(0);
                }
                _ => {}
            }
            let (pa, pb) = (SCRATCH + (r.next() % 4) as u32, SCRATCH + 0x100 + (r.next() % 4) as u32);
            r.cpu.mem_mut().write_bytes(pa, &a);
            r.cpu.mem_mut().write_bytes(pb, &b);
            let n = (r.next() % 14) as u32;
            for &(name, code) in &routines {
                let bounded = name.contains("strn");
                let fold = name.contains("case");
                let want = reference(&a, &b, bounded.then_some(n as usize), fold);
                let Exit::Done(got) = r.run(code, &[pa, pb, n]) else { panic!("{name} fallback") };
                assert_eq!(got as i32, want, "{name} {a:?} {b:?} {n}");
            }
        }
    }

    const CMP_WORD: [u32; 7] = [0xE5902000, 0xE5913000, 0xE1520003, 0x33E00000, 0x83A00001, 0x03A00000, 0xE12FFF1E];
    const CMP_BYTE: [u32; 4] = [0xE5D02000, 0xE5D13000, 0xE0420003, 0xE12FFF1E];

    struct Model<'a> {
        mem: &'a mut Vec<u8>,
        word: bool,
        calls: u32,
    }

    impl SortAccess for Model<'_> {
        fn compare(&mut self, a: GuestPtr, b: GuestPtr) -> i32 {
            self.calls += 1;
            if self.word {
                let r = |p: u32| u32::from_le_bytes(self.mem[p as usize..p as usize + 4].try_into().unwrap());
                r(a).cmp(&r(b)) as i32
            } else {
                self.mem[a as usize] as i32 - self.mem[b as usize] as i32
            }
        }

        fn copy(&mut self, src: GuestPtr, dst: GuestPtr, n: u32) {
            self.mem.copy_within(src as usize..(src + n) as usize, dst as usize);
        }
    }

    #[test]
    fn sort_routines() {
        let mut r = Rig::new();
        r.load(&SORT_BLOCK, CODE, &[]);
        let (bsearch, qsort) = (entry(&SORT_BLOCK, "_bsearch"), entry(&SORT_BLOCK, "_qsort"));
        let cmp_word = CODE + 0x1000;
        let cmp_byte = CODE + 0x1100;
        for (i, w) in CMP_WORD.iter().enumerate() {
            r.cpu.mem_mut().write_u32(cmp_word + i as u32 * 4, *w);
        }
        for (i, w) in CMP_BYTE.iter().enumerate() {
            r.cpu.mem_mut().write_u32(cmp_byte + i as u32 * 4, *w);
        }
        let base = SCRATCH;
        for round in 0..3000u32 {
            let word = round % 3 != 0;
            let size = if word { 4 * ((r.next() % 6) as u32 + 1) } else { (r.next() % 7) as u32 + 1 };
            let n = match r.next() % 4 {
                0 => (r.next() % 4) as u32,
                1 => (r.next() % 20) as u32,
                _ => (r.next() % 400) as u32,
            };
            let spread = if r.next() % 2 == 0 { 8 } else { 1 << 20 };
            let mut data: Vec<u8> = (0..n * size).map(|_| r.next() as u8).collect();
            if word {
                for i in 0..n as usize {
                    let k = (r.next() % spread) as u32;
                    data[i * size as usize..i * size as usize + 4].copy_from_slice(&k.to_le_bytes());
                }
            } else {
                for i in 0..n as usize {
                    data[i * size as usize] %= spread.min(250) as u8;
                }
            }
            r.cpu.mem_mut().write_bytes(base, &data);
            let cmp = if word { cmp_word } else { cmp_byte };
            assert!(matches!(r.run(qsort, &[base, n, size, cmp]), Exit::Done(_)));
            let mut model = vec![0u8; (n * size + 2 * size) as usize];
            model[..data.len()].copy_from_slice(&data);
            if n >= 2 {
                let mut s = Model { mem: &mut model, word, calls: 0 };
                sort_range(&mut s, 0, 0, n as i64 - 1, size, n * size, n * size + size);
            }
            assert_eq!(r.cpu.mem().bytes(base, n * size), &model[..(n * size) as usize], "qsort n={n} size={size}");
            for _ in 0..20 {
                let key_at = SCRATCH + 0x10_0000;
                let probe = if n > 0 && r.next() % 2 == 0 { base + (r.next() % n as u64) as u32 * size } else { 0 };
                let key: Vec<u8> = if probe != 0 { r.cpu.mem().bytes(probe, size).to_vec() } else { (0..size).map(|_| r.next() as u8).collect() };
                r.cpu.mem_mut().write_bytes(key_at, &key);
                let Exit::Done(found) = r.run(bsearch, &[key_at, base, n, size, cmp]) else { panic!("bsearch fallback") };
                let mut lo = 0u32;
                let mut hi = n;
                let mut want = 0u32;
                let mut s = Model { mem: &mut model, word, calls: 0 };
                s.mem.resize((n * size + size) as usize, 0);
                s.mem[(n * size) as usize..].copy_from_slice(&key);
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    let c = s.compare(n * size, mid * size);
                    if c == 0 {
                        want = base + mid * size;
                        break;
                    }
                    if c < 0 {
                        hi = mid;
                    } else {
                        lo = mid + 1;
                    }
                }
                assert_eq!(found, want, "bsearch n={n} size={size}");
            }
        }
        assert!(matches!(r.run(qsort, &[base, 10, 257, cmp_word]), Exit::Host(1)));
    }

    const CMP_FLAGGED: [u32; 13] = [
        0xE5902000, 0xE5913000, 0xE3120001, 0x13A00001, 0x112FFF1E, 0xE3130001, 0x13E00000, 0x112FFF1E, 0xE1520003, 0x33E00000, 0x83A00001, 0x03A00000,
        0xE12FFF1E,
    ];

    struct Flagged<'a> {
        mem: &'a mut Vec<u8>,
    }

    impl SortAccess for Flagged<'_> {
        fn compare(&mut self, a: GuestPtr, b: GuestPtr) -> i32 {
            let r = |p: u32| u32::from_le_bytes(self.mem[p as usize..p as usize + 4].try_into().unwrap());
            let (x, y) = (r(a), r(b));
            if x & 1 != 0 {
                1
            } else if y & 1 != 0 {
                -1
            } else {
                x.cmp(&y) as i32
            }
        }

        fn copy(&mut self, src: GuestPtr, dst: GuestPtr, n: u32) {
            self.mem.copy_within(src as usize..(src + n) as usize, dst as usize);
        }
    }

    #[test]
    fn qsort_stays_in_bounds_with_an_inconsistent_comparator() {
        let mut r = Rig::new();
        r.load(&SORT_BLOCK, CODE, &[]);
        let qsort = entry(&SORT_BLOCK, "_qsort");
        let cmp = CODE + 0x1000;
        for (i, w) in CMP_FLAGGED.iter().enumerate() {
            r.cpu.mem_mut().write_u32(cmp + i as u32 * 4, *w);
        }
        let guard = SCRATCH;
        let base = SCRATCH + 0x100;
        for round in 0..400u32 {
            let n = (r.next() % 80) as u32 + 2;
            let flagged = round % 4;
            let words: Vec<u32> = (0..n).map(|_| {
                let v = (r.next() % 1000) as u32 * 2;
                if flagged == 0 || r.next() % flagged as u64 == 0 { v | 1 } else { v }
            }).collect();
            let data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            r.cpu.mem_mut().write_bytes(guard, &[0xAA; 0x100]);
            r.cpu.mem_mut().write_bytes(base, &data);
            r.cpu.mem_mut().write_bytes(base + n * 4, &[0x55; 0x100]);
            assert!(matches!(r.run(qsort, &[base, n, 4, cmp]), Exit::Done(_)));
            assert_eq!(r.cpu.mem().bytes(guard, 0x100), &[0xAA; 0x100][..]);
            assert_eq!(r.cpu.mem().bytes(base + n * 4, 0x100), &[0x55; 0x100][..]);
            let mut model = vec![0u8; (n * 4 + 8) as usize];
            model[..data.len()].copy_from_slice(&data);
            sort_range(&mut Flagged { mem: &mut model }, 0, 0, n as i64 - 1, 4, n * 4, n * 4 + 4);
            let got = r.cpu.mem().bytes(base, n * 4).to_vec();
            assert_eq!(got, &model[..(n * 4) as usize], "n={n}");
            let mut a = words.clone();
            let mut b: Vec<u32> = got.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
            a.sort();
            b.sort();
            assert_eq!(a, b);
        }
    }
}
