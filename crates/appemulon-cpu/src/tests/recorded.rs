use super::fuzz::{DATA_BASE, MAX_REPORTED, NO_ACCESS_PAGE, READ_ONLY_PAGE};
use super::*;
use std::collections::BTreeMap;
use std::fmt::Write;

pub type Record = (&'static str, u64, u64);

pub struct Step {
    pub before: CpuState,
    pub after: CpuState,
    pub exit: RunExit,
    pub fault: Option<(bool, u64)>,
    written: Vec<(u32, u8)>,
}

pub struct Recorder {
    interp: Cpu,
    jit: Cpu,
    old: BTreeMap<u32, u8>,
    digests: BTreeMap<&'static str, (u64, u64)>,
    failures: Vec<String>,
}

fn mix(hash: u64, v: u64) -> u64 {
    let x = (hash ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^ x >> 29
}

fn mix_exit(hash: u64, exit: &RunExit) -> u64 {
    match exit {
        RunExit::Timeout => mix(hash, 1),
        RunExit::Svc(n) => mix(mix(hash, 2), *n as u64),
        RunExit::Fault(m) => m.split(" at pc").next().unwrap_or(m).bytes().fold(mix(hash, 3), |h, b| mix(h, b as u64)),
    }
}

impl Step {
    fn digest(&self, hash: u64) -> u64 {
        let s = &self.after;
        let h = s.regs.iter().fold(mix_exit(hash, &self.exit), |h, &r| mix(h, r as u64));
        let h = s.d.iter().fold(mix(h, s.cpsr as u64 | (s.fpscr as u64) << 32), |h, &d| mix(h, d));
        match self.fault {
            Some((write, addr)) => mix(h, addr << 1 | write as u64),
            None => self.written.iter().fold(h, |h, &(a, b)| mix(h, a as u64 | (b as u64) << 32)),
        }
    }
}

impl Recorder {
    pub fn new(code: &[u32]) -> Self {
        let mut r = Recorder { interp: Cpu::with_backend(Backend::Interp).unwrap(), jit: jit_cpu(), old: BTreeMap::new(), digests: BTreeMap::new(), failures: Vec::new() };
        r.each(|cpu| {
            put(cpu, CODE, code);
            assert!(cpu.protect(READ_ONLY_PAGE, PAGE_SIZE, 1));
            assert!(cpu.protect(NO_ACCESS_PAGE, PAGE_SIZE, 0));
        });
        r
    }

    pub fn each(&mut self, mut f: impl FnMut(&mut Cpu)) {
        f(&mut self.interp);
        f(&mut self.jit);
    }

    pub fn fill(&mut self, data: &[u8]) {
        self.each(|cpu| cpu.mem_mut().write_bytes(DATA_BASE, data));
    }

    pub fn state(&self) -> CpuState {
        self.interp.save()
    }

    pub fn restore(&mut self, state: &CpuState) {
        self.interp.restore(state);
    }

    pub fn fail(&mut self, what: impl FnOnce() -> String) {
        if self.failures.len() < MAX_REPORTED {
            self.failures.push(what());
        }
    }

    pub fn step(&mut self, label: impl FnOnce() -> String) -> Step {
        let before = self.interp.save();
        if let Engine::Interp(i) = &mut self.interp.engine {
            i.interp.mem.start_journal();
        }
        let exit = self.interp.run_steps(1);
        let fault = self.interp.take_fault();
        if let Err(e) = jit_step(&mut self.jit, &before) {
            self.fail(|| format!("{}: {e}", label()));
        }
        if let Engine::Interp(i) = &mut self.interp.engine {
            for &(a, b) in i.interp.mem.journal() {
                self.old.entry(a).or_insert(b);
            }
            i.interp.mem.stop_journal();
        }
        let written = self.old.keys().map(|&a| (a, self.interp.mem().read_u8(a))).collect();
        Step { before, after: self.interp.save(), exit, fault, written }
    }

    pub fn record(&mut self, class: &'static str, step: &Step) {
        let (count, hash) = self.digests.entry(class).or_default();
        *count += 1;
        *hash = step.digest(*hash);
    }

    pub fn wrote_to(&self, range: std::ops::Range<u32>) -> bool {
        self.old.range(range).next().is_some()
    }

    pub fn rewind(&mut self) {
        for (a, b) in std::mem::take(&mut self.old) {
            self.each(|cpu| cpu.mem_mut().write_u8(a, b));
        }
    }

    pub fn finish(self, recorded: &[Record]) {
        assert!(self.failures.is_empty(), "{} failures:\n{}", self.failures.len(), self.failures.join("\n"));
        let now: Vec<Record> = self.digests.iter().map(|(&c, &(n, h))| (c, n, h)).collect();
        let mut changed = String::new();
        for r in &now {
            if !recorded.contains(r) {
                let _ = writeln!(changed, "    ({:?}, {}, {:#018x}),", r.0, r.1, r.2);
            }
        }
        assert!(changed.is_empty() && now.len() == recorded.len(), "{} classes ran and {} are recorded; these differ from their recorded results:\n{changed}", now.len(), recorded.len());
    }
}
