use crate::arm::cpu::{stop_exit, InterpCpu};
use crate::arm::interp::{Flow, Stop};
use crate::arm::ir::{Cond, Encoding, Instr, ItState, Op};
use crate::arm::state::{CPSR_IT, CPSR_T};
use crate::core::Core;
use crate::unicorn_backend::{state_of, UnicornCpu};
use crate::{CpuError, CpuState, Memory, RunExit};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use unicorn_engine::unicorn_const::{uc_error, HookType};
use unicorn_engine::{RegisterARM, Unicorn};

const CPSR_COMPARED: u32 = 0xf80f_03ff;
const REPORT_EVERY: Duration = Duration::from_secs(10);

struct Checked {
    pc: u32,
    thumb: bool,
    word: u32,
    instr: Instr,
    before: CpuState,
    after: CpuState,
    stop: Option<Stop>,
    writes: BTreeMap<u32, u8>,
}

enum Step {
    Checked(Box<Checked>),
    Fallback,
}

enum Halt {
    Timeout,
    Yield,
    Diverged(String),
}

struct Inner {
    cpu: InterpCpu,
    stop: Arc<AtomicBool>,
    pending: Option<Step>,
    halt: Option<Halt>,
    budget: u64,
    unicorn_writes: BTreeMap<u32, u8>,
    checked: u64,
    fallback: u64,
    last_report: Instant,
}

pub(crate) struct Lockstep {
    pub(crate) uc: UnicornCpu,
    inner: Rc<RefCell<Inner>>,
}

fn resync(cpu: &mut InterpCpu, s: &CpuState) {
    let st = &mut cpu.interp.st;
    st.set_cpsr(s.cpsr);
    st.r = s.regs;
    st.fpscr = s.fpscr;
    st.d = s.d;
}

fn mode(thumb: bool) -> &'static str {
    if thumb {
        "thumb"
    } else {
        "arm"
    }
}

impl Inner {
    fn summary(&self) -> String {
        let total = self.checked + self.fallback;
        let pct = if total == 0 { 0.0 } else { self.fallback as f64 * 100.0 / total as f64 };
        format!("{} instructions checked, {} executed by unicorn only ({pct:.1}%)", self.checked, self.fallback)
    }

    fn report(&mut self) {
        if self.last_report.elapsed() >= REPORT_EVERY {
            self.last_report = Instant::now();
            eprintln!("lockstep: {}", self.summary());
        }
    }

    fn halt(&mut self, uc: &mut Unicorn<'_, ()>, h: Halt) {
        self.halt = Some(h);
        let _ = uc.emu_stop();
    }

    fn diverged(&self, c: &Checked, what: &str) -> String {
        let it = itstate(c.before.cpsr);
        let block = if c.thumb && it & 0xf != 0 { format!(" ({})", ItState(it)) } else { String::new() };
        format!(
            "lockstep divergence at pc {:#x} ({}) encoding {} `{}`{block}: {what}; state before: {}; {}",
            c.pc,
            mode(c.thumb),
            Encoding { word: c.word, thumb: c.thumb },
            c.instr,
            describe(&c.before),
            self.summary()
        )
    }

    fn compare_state(&self, c: &Checked, u: &CpuState, out: &mut String) {
        let i = &c.after;
        for r in 0..16 {
            if i.regs[r] != u.regs[r] {
                let _ = write!(out, "r{r}: interp {:#x} unicorn {:#x}; ", i.regs[r], u.regs[r]);
            }
        }
        if (i.cpsr ^ u.cpsr) & CPSR_COMPARED != 0 {
            let _ = write!(out, "cpsr: interp {:#010x} unicorn {:#010x}; ", i.cpsr, u.cpsr);
        }
        if i.fpscr != u.fpscr {
            let _ = write!(out, "fpscr: interp {:#010x} unicorn {:#010x}; ", i.fpscr, u.fpscr);
        }
        for d in 0..32 {
            if i.d[d] != u.d[d] {
                let _ = write!(out, "d{d}: interp {:#018x} unicorn {:#018x}; ", i.d[d], u.d[d]);
            }
        }
    }

    fn compare_memory(&self, c: &Checked, out: &mut String) {
        let mem = &self.cpu.interp.mem;
        let mut addrs: Vec<u32> = c.writes.keys().chain(self.unicorn_writes.keys()).copied().collect();
        addrs.sort_unstable();
        addrs.dedup();
        for a in addrs {
            let want = c.writes.get(&a).or_else(|| self.unicorn_writes.get(&a)).copied();
            let got = mem.peek(a);
            if want != got {
                let _ = write!(out, "mem {a:#x}: interp {want:02x?} unicorn {got:02x?}; ");
            }
        }
    }

    fn settle(&mut self, step: Step, u: &CpuState) -> Result<(), String> {
        let c = match step {
            Step::Fallback => {
                resync(&mut self.cpu, u);
                self.fallback += 1;
                self.unicorn_writes.clear();
                return Ok(());
            }
            Step::Checked(c) => c,
        };
        let mut out = String::new();
        if let Some(s) = c.stop {
            let _ = write!(out, "the interpreter stopped with {s:?} but unicorn went on to {:#x}; ", u.regs[15]);
        }
        self.compare_state(&c, u, &mut out);
        self.compare_memory(&c, &mut out);
        self.unicorn_writes.clear();
        self.checked += 1;
        if out.is_empty() {
            Ok(())
        } else {
            Err(self.diverged(&c, out.trim_end_matches("; ")))
        }
    }

    fn on_instruction(&mut self, uc: &mut Unicorn<'_, ()>, addr: u32) {
        if matches!(self.halt, Some(Halt::Diverged(_) | Halt::Yield)) {
            let _ = uc.emu_stop();
            return;
        }
        if let Some(step) = self.pending.take() {
            let u = state_of(uc);
            if let Err(msg) = self.settle(step, &u) {
                self.halt(uc, Halt::Diverged(msg));
                return;
            }
        }
        if self.cpu.interp.st.r[15] != addr {
            self.skip_failed_it();
        }
        let ipc = self.cpu.interp.st.r[15];
        if self.halt.is_some() || self.budget == 0 || self.stop.load(Ordering::Relaxed) {
            self.halt(uc, Halt::Timeout);
        }
        self.budget = self.budget.saturating_sub(1);
        if (self.checked + self.fallback) & 0xffff == 0 {
            self.report();
        }
        if ipc != addr {
            let msg = format!("lockstep lost track: unicorn is at {addr:#x} but the interpreter at {ipc:#x}; {}", self.summary());
            self.halt(uc, Halt::Diverged(msg));
            return;
        }
        self.step(uc);
    }

    fn skip_failed_it(&mut self) {
        let interp = &mut self.cpu.interp;
        while interp.st.thumb && interp.st.in_it_block() {
            let cond = Cond::from_bits((interp.st.it >> 4) as u32).unwrap_or(Cond::Al);
            if interp.st.passes(cond) {
                return;
            }
            let Ok(instr) = interp.fetch() else { return };
            if matches!(instr.op, Op::Bkpt { .. }) {
                return;
            }
            interp.execute(&instr);
            self.checked += 1;
        }
    }

    fn step(&mut self, uc: &mut Unicorn<'_, ()>) {
        let interp = &mut self.cpu.interp;
        let (pc, thumb) = (interp.st.r[15], interp.st.thumb);
        let word = interp.word_at_pc().unwrap_or(0);
        let instr = match interp.fetch() {
            Ok(i) => i,
            Err(f) => {
                let msg = format!("lockstep divergence at pc {pc:#x} ({}): unicorn executes it but the interpreter cannot fetch it ({f:?}); {}", mode(thumb), self.summary());
                self.halt(uc, Halt::Diverged(msg));
                return;
            }
        };
        if instr.is_unsupported() {
            self.pending = Some(Step::Fallback);
            return;
        }
        let before = self.cpu.save();
        let interp = &mut self.cpu.interp;
        interp.mem.start_journal();
        let flow = interp.execute(&instr);
        let mut writes = BTreeMap::new();
        for &(a, _) in interp.mem.journal() {
            if let Some(v) = interp.mem.peek(a) {
                writes.insert(a, v);
            }
        }
        interp.mem.undo_journal();
        interp.mem.stop_journal();
        let stop = match flow {
            Flow::Exit(s) => Some(s),
            Flow::Next | Flow::Jump => None,
        };
        if stop == Some(Stop::Yield) {
            self.checked += 1;
            self.halt(uc, Halt::Yield);
            return;
        }
        if stop.is_none() {
            self.skip_failed_it();
        }
        let after = self.cpu.save();
        self.pending = Some(Step::Checked(Box::new(Checked { pc, thumb, word, instr, before, after, stop, writes })));
    }
}

fn forget_restored_condexec(uc: &mut Unicorn<'_, ()>) {
    if let Ok(cpsr) = uc.reg_read(RegisterARM::CPSR) {
        let cpsr = cpsr as u32;
        if cpsr & CPSR_T != 0 && cpsr & CPSR_IT != 0 {
            let _ = uc.reg_write(RegisterARM::CPSR, (cpsr & !CPSR_IT) as u64);
        }
    }
}

fn itstate(cpsr: u32) -> u8 {
    (((cpsr >> 25) & 3) | ((cpsr >> 10) & 0x3f) << 2) as u8
}

fn describe(s: &CpuState) -> String {
    let mut out = String::new();
    for (i, r) in s.regs.iter().enumerate() {
        let _ = write!(out, "r{i}={r:#x} ");
    }
    let _ = write!(out, "cpsr={:#010x}", s.cpsr);
    out
}

impl Lockstep {
    pub(crate) fn new(mem: &mut Memory, stop: Arc<AtomicBool>) -> Result<Self, CpuError> {
        let mut uc = UnicornCpu::new(mem)?;
        let inner = Rc::new(RefCell::new(Inner {
            cpu: InterpCpu::new(mem),
            stop,
            pending: None,
            halt: None,
            budget: 0,
            unicorn_writes: BTreeMap::new(),
            checked: 0,
            fallback: 0,
            last_report: Instant::now(),
        }));
        let hook = inner.clone();
        uc.uc.add_code_hook(1, 0, move |uc, addr, _size| hook.borrow_mut().on_instruction(uc, addr as u32))?;
        let hook = inner.clone();
        uc.uc.add_mem_hook(HookType::MEM_WRITE, 1, 0, move |uc, _kind, addr, size, _value| {
            forget_restored_condexec(uc);
            let mut inner = hook.borrow_mut();
            for i in 0..size as u32 {
                let a = (addr as u32).wrapping_add(i);
                if let Some(old) = inner.cpu.interp.mem.peek(a) {
                    inner.unicorn_writes.entry(a).or_insert(old);
                }
            }
            true
        })?;
        let l = Lockstep { uc, inner };
        let s = l.uc.save();
        l.inner.borrow_mut().cpu.restore(&s);
        Ok(l)
    }

    pub(crate) fn run(&mut self, mem: &Memory, budget: u64) -> RunExit {
        {
            let mut i = self.inner.borrow_mut();
            i.budget = budget;
            i.halt = None;
            i.pending = None;
            i.unicorn_writes.clear();
            i.cpu.interp.st.monitor = None;
            i.cpu.set_fault(None);
        }
        self.uc.begin_run();
        let res = self.uc.emu(0);
        self.finish(mem, res)
    }

    fn finish(&mut self, mem: &Memory, res: Result<(), uc_error>) -> RunExit {
        let mut inner = self.inner.borrow_mut();
        match inner.halt.take() {
            Some(Halt::Diverged(msg)) => {
                eprintln!("{msg}");
                return RunExit::Fault(msg);
            }
            Some(Halt::Timeout) => {
                let u = state_of(&self.uc.uc);
                if u.cpsr & CPSR_T != 0 && u.cpsr & CPSR_IT != 0 {
                    self.uc.clear_condexec();
                }
                inner.pending = None;
                inner.unicorn_writes.clear();
                resync(&mut inner.cpu, &u);
                inner.cpu.interp.st.it = 0;
                return RunExit::Timeout;
            }
            Some(Halt::Yield) => {
                let st = &inner.cpu.interp.st;
                let pc = st.r[15] | st.thumb as u32;
                self.uc.set_reg(15, pc);
                return RunExit::Timeout;
            }
            None => {}
        }
        let uexit = self.uc.exit_of(mem, res, false);
        let ufault = self.uc.take_fault();
        let u = state_of(&self.uc.uc);
        let outcome = match inner.pending.take() {
            Some(Step::Fallback) => {
                resync(&mut inner.cpu, &u);
                inner.fallback += 1;
                Ok(())
            }
            Some(Step::Checked(c)) => match c.stop {
                Some(s) => {
                    let (iexit, ifault) = stop_exit(Some(s), c.after.regs[15]);
                    let mut out = String::new();
                    if iexit != uexit || ifault != ufault {
                        let _ = write!(out, "the interpreter exits with {iexit:?} {ifault:?}, unicorn with {uexit:?} {ufault:?}; ");
                    }
                    if c.thumb && (c.after.cpsr ^ u.cpsr) & CPSR_IT != 0 {
                        let _ = write!(out, "itstate: interp {:#04x} unicorn {:#04x}; ", itstate(c.after.cpsr), itstate(u.cpsr));
                    }
                    if matches!(s, Stop::Svc(_)) {
                        inner.compare_state(&c, &u, &mut out);
                        inner.compare_memory(&c, &mut out);
                        inner.checked += 1;
                    } else if c.after.regs[15] != u.regs[15] {
                        let _ = write!(out, "pc: interp {:#x} unicorn {:#x}; ", c.after.regs[15], u.regs[15]);
                    }
                    inner.unicorn_writes.clear();
                    resync(&mut inner.cpu, &u);
                    if out.is_empty() {
                        Ok(())
                    } else {
                        Err(inner.diverged(&c, out.trim_end_matches("; ")))
                    }
                }
                None => inner.settle(Step::Checked(c), &u).map_err(|m| format!("{m}; unicorn exits with {uexit:?}")).and_then(|()| Self::step_exit(&mut inner, &uexit, ufault)),
            },
            None => Self::step_exit(&mut inner, &uexit, ufault),
        };
        if let Err(msg) = outcome {
            eprintln!("{msg}");
            return RunExit::Fault(msg);
        }
        inner.cpu.set_fault(ufault);
        uexit
    }

    fn step_exit(inner: &mut Inner, uexit: &RunExit, ufault: Option<(bool, u64)>) -> Result<(), String> {
        let interp = &mut inner.cpu.interp;
        let pc = interp.st.r[15];
        let stop = match interp.step() {
            Flow::Exit(s) => Some(s),
            Flow::Next | Flow::Jump => None,
        };
        let (iexit, ifault) = stop_exit(stop, pc);
        if &iexit == uexit && ifault == ufault {
            Ok(())
        } else {
            Err(format!(
                "lockstep divergence at pc {pc:#x}: unicorn stops with {uexit:?} {ufault:?} without executing an instruction, the interpreter with {iexit:?} {ifault:?}; {}",
                inner.summary()
            ))
        }
    }

    fn both(&mut self, f: impl Fn(&mut dyn Core)) {
        f(&mut self.uc);
        f(&mut self.inner.borrow_mut().cpu);
    }
}

impl Drop for Lockstep {
    fn drop(&mut self) {
        eprintln!("lockstep: {}", self.inner.borrow().summary());
    }
}

impl Core for Lockstep {
    fn reg(&self, n: usize) -> u32 {
        self.uc.reg(n)
    }

    fn set_reg(&mut self, n: usize, v: u32) {
        self.both(|c| c.set_reg(n, v));
    }

    fn cpsr(&self) -> u32 {
        self.uc.cpsr()
    }

    fn fpscr(&self) -> u32 {
        self.uc.fpscr()
    }

    fn set_fpscr(&mut self, v: u32) {
        self.both(|c| c.set_fpscr(v));
    }

    fn set_thread_register(&mut self, v: u32) {
        self.both(|c| c.set_thread_register(v));
    }

    fn d_reg(&self, n: usize) -> u64 {
        self.uc.d_reg(n)
    }

    fn save(&self) -> CpuState {
        self.uc.save()
    }

    fn restore(&mut self, s: &CpuState) {
        self.both(|c| c.restore(s));
    }

    fn protect(&mut self, addr: u32, size: u32, prot: u32) -> bool {
        let a = self.uc.protect(addr, size, prot);
        let b = self.inner.borrow_mut().cpu.protect(addr, size, prot);
        a && b
    }

    fn remap(&mut self, mem: &mut Memory, pages: &[u32]) -> Result<(), CpuError> {
        self.uc.remap(mem, pages)?;
        self.inner.borrow_mut().cpu.remap(mem, pages)
    }

    fn invalidate_code(&mut self, addr: u32, len: u32) -> Result<(), CpuError> {
        self.uc.invalidate_code(addr, len)?;
        self.inner.borrow_mut().cpu.invalidate_code(addr, len)
    }

    fn take_fault(&self) -> Option<(bool, u64)> {
        self.inner.borrow().cpu.take_fault()
    }

    fn enable_profile(&mut self) -> Result<(), CpuError> {
        self.uc.enable_profile()
    }

    fn profile_top(&self, n: usize) -> Vec<(u32, u64)> {
        self.uc.profile_top(n)
    }
}
