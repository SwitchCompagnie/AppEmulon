use super::host::Host;
use super::{front, Jit, Native};
use crate::arm::interp::Stop;
use crate::arm::state::ArmState;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const LOG_ENTRIES: usize = 1 << 16;
const REPORT_EVERY: Duration = Duration::from_secs(10);

pub(crate) struct Checker {
    log: Vec<[u64; 2]>,
    never: AtomicBool,
    blocks: u64,
    insns: u64,
    last_report: Instant,
}

fn describe(st: &ArmState) -> String {
    let mut s = String::new();
    for (i, r) in st.r.iter().enumerate() {
        let _ = write!(s, "r{i}={r:#x} ");
    }
    let _ = write!(s, "cpsr={:#010x} fpscr={:#010x}", st.cpsr(), st.fpscr);
    s
}

fn compare(j: &ArmState, i: &ArmState, out: &mut String) {
    for r in 0..16 {
        if j.r[r] != i.r[r] {
            let _ = write!(out, "r{r}: jit {:#x} interp {:#x}; ", j.r[r], i.r[r]);
        }
    }
    if j.cpsr() != i.cpsr() {
        let _ = write!(out, "cpsr: jit {:#010x} interp {:#010x}; ", j.cpsr(), i.cpsr());
    }
    if j.fpscr != i.fpscr {
        let _ = write!(out, "fpscr: jit {:#010x} interp {:#010x}; ", j.fpscr, i.fpscr);
    }
    for d in 0..32 {
        if j.d[d] != i.d[d] {
            let _ = write!(out, "d{d}: jit {:#018x} interp {:#018x}; ", j.d[d], i.d[d]);
        }
    }
    if j.monitor != i.monitor {
        let _ = write!(out, "monitor: jit {:?} interp {:?}; ", j.monitor, i.monitor);
    }
    if (j.tpidruro, j.tpidrurw) != (i.tpidruro, i.tpidrurw) {
        let _ = write!(out, "tls: jit {:#x}/{:#x} interp {:#x}/{:#x}; ", j.tpidruro, j.tpidrurw, i.tpidruro, i.tpidrurw);
    }
}

impl Checker {
    pub(crate) fn new() -> Self {
        Checker { log: vec![[0; 2]; LOG_ENTRIES], never: AtomicBool::new(false), blocks: 0, insns: 0, last_report: Instant::now() }
    }

    #[cfg(test)]
    pub(crate) fn checked(&self) -> (u64, u64) {
        (self.blocks, self.insns)
    }

    fn summary(&self) -> String {
        format!("{} blocks, {} instructions checked", self.blocks, self.insns)
    }

    fn listing(jit: &Jit, st: &ArmState) -> String {
        let mut s = String::new();
        if let Ok(b) = front::build(&jit.interp.mem, st.r[15], st.thumb, st.it, jit.opts.limit, Native::takes) {
            for i in &b.insns {
                let native = if matches!(i.body, super::ir::Body::Helper) { "helper" } else { "native" };
                let _ = write!(s, "\n  {:#010x} {} [{native}]", i.pc, i.instr);
            }
        }
        s
    }

    pub(crate) fn step(&mut self, jit: &mut Jit, stop: &AtomicBool) -> Result<Option<Option<Stop>>, String> {
        let before = jit.interp.st.clone();
        jit.set_icount(0);
        jit.start_log(&mut self.log);
        let r = jit.step(stop);
        let n = jit.icount();
        let entries = jit.log_len(&self.log);
        assert!(entries <= LOG_ENTRIES, "lockstep-jit store log overflow");
        if n == 0 {
            jit.process_watch();
            return Ok(r);
        }
        let after = jit.interp.st.clone();
        let mut written: BTreeMap<u32, Option<u8>> = BTreeMap::new();
        for e in &self.log[..entries] {
            let (addr, len) = (e[0] as u32, (e[0] >> 32) as u32);
            for k in 0..len {
                let a = addr.wrapping_add(k);
                written.insert(a, jit.interp.mem.peek(a));
            }
        }
        for e in self.log[..entries].iter().rev() {
            let (addr, len, old) = (e[0] as u32, (e[0] >> 32) as u32, e[1]);
            for k in 0..len {
                jit.interp.mem.poke(addr.wrapping_add(k), (old >> (8 * k)) as u8);
            }
        }
        jit.interp.st = before.clone();
        jit.interp.mem.start_journal();
        let reference = jit.interp.run(n, &self.never);
        let mut interp_written: BTreeMap<u32, u8> = BTreeMap::new();
        for &(a, old) in jit.interp.mem.journal().iter().rev() {
            interp_written.insert(a, old);
        }
        jit.interp.mem.stop_journal();
        jit.process_watch();
        let mut out = String::new();
        let jit_stop = r.flatten();
        if jit_stop != reference {
            let _ = write!(out, "stop: jit {jit_stop:?} interp {reference:?}; ");
        }
        compare(&after, &jit.interp.st, &mut out);
        let mut addrs: Vec<u32> = written.keys().chain(interp_written.keys()).copied().collect();
        addrs.sort_unstable();
        addrs.dedup();
        for a in addrs {
            let jit_value = match written.get(&a) {
                Some(w) => *w,
                None => interp_written.get(&a).copied(),
            };
            let interp_value = jit.interp.mem.peek(a);
            if jit_value != interp_value {
                let _ = write!(out, "mem {a:#x}: jit {jit_value:02x?} interp {interp_value:02x?}; ");
            }
        }
        if !out.is_empty() {
            return Err(format!(
                "lockstep-jit divergence in block at {:#x} ({}) after {n} instructions: {out}state before: {}; {}{}",
                before.r[15],
                if before.thumb { "thumb" } else { "arm" },
                describe(&before),
                self.summary(),
                Self::listing(jit, &before)
            ));
        }
        self.blocks += 1;
        self.insns += n;
        if self.last_report.elapsed() >= REPORT_EVERY {
            self.last_report = Instant::now();
            eprintln!("lockstep-jit: {}", self.summary());
        }
        Ok(reference.map(Some))
    }

    pub(crate) fn run(&mut self, jit: &mut Jit, stop: &AtomicBool) -> Result<Option<Stop>, String> {
        jit.prepare(stop);
        loop {
            if let Some(s) = self.step(jit, stop)? {
                return Ok(s);
            }
        }
    }
}
