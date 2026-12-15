pub(crate) mod check;
mod front;
mod ir;
mod layout;
mod x64;

use crate::arm::cpu::stop_exit;
use crate::arm::interp::{Interp, Stop};
use crate::arm::ir::Instr;
use crate::arm::mem::{GuestMem, MemFault, MAPPED, PERM_READ, PERM_WRITE, WATCH};
use crate::arm::state::{ArmState, CPSR_T, FPSCR_MASK};
use crate::core::Core;
use crate::os::{ExecMem, Region};
use crate::{CpuError, CpuState, Memory, RunExit, PAGE_SHIFT};
use layout::*;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use x64::{Emitter, Env};

const CODE_SIZE: usize = 64 << 20;
const BLOCK_LIMIT: usize = 48;
const EMPTY_KEY: u64 = u64::MAX;

type Enter = unsafe extern "sysv64" fn(*mut ArmState, *mut u8, u64) -> u32;

struct Meta {
    key: u64,
    entry: u64,
    dispatch: u64,
    incoming: Vec<u64>,
    valid: bool,
}

pub(crate) struct Options {
    pub chain: bool,
    pub count: bool,
    pub log_stores: bool,
    pub limit: usize,
}

pub(crate) struct Jit {
    pub(crate) interp: Interp,
    ctx: Region,
    code: ExecMem,
    used: usize,
    start: usize,
    epilogue: u64,
    blocks: Vec<Meta>,
    map: HashMap<u64, usize>,
    by_phys: HashMap<u32, Vec<(usize, u16, u16)>>,
    code_mask: HashMap<u32, u64>,
    sites: HashMap<u64, u64>,
    watched: HashSet<u32>,
    aliases: HashMap<u32, Vec<u32>>,
    arena: Vec<Instr>,
    pending: Option<Stop>,
    mode: Option<(bool, bool)>,
    generation: u64,
    opts: Options,
    profile: Option<HashMap<u32, Box<u64>>>,
    helper_stats: Option<HelperStats>,
    counts: Counts,
}

#[derive(Default)]
struct HelperStats {
    ids: HashMap<String, u32>,
    names: Vec<String>,
    counts: Vec<u64>,
    of_arena: Vec<u32>,
}

#[derive(Default)]
struct Counts {
    compiled: u64,
    invalidated: u64,
    flushes: u64,
    watch_hits: u64,
    hit_pages: HashMap<u32, u64>,
}

fn key_of(st: &ArmState) -> u64 {
    st.r[15] as u64 | (st.thumb as u64) << 32 | (st.it as u64) << 40
}

impl Jit {
    pub(crate) fn new(mem: &mut Memory, opts: Options) -> Box<Jit> {
        let interp = Interp::new(GuestMem::new(mem));
        let ctx = Region::reserve(CTX_SIZE);
        let code = ExecMem::new(CODE_SIZE).expect("jit code cache");
        let mut jit = Box::new(Jit {
            interp,
            ctx,
            code,
            used: 0,
            start: 0,
            epilogue: 0,
            blocks: Vec::new(),
            map: HashMap::new(),
            by_phys: HashMap::new(),
            code_mask: HashMap::new(),
            sites: HashMap::new(),
            watched: HashSet::new(),
            aliases: HashMap::new(),
            arena: Vec::new(),
            pending: None,
            mode: None,
            generation: 0,
            opts,
            profile: None,
            helper_stats: None,
            counts: Counts::default(),
        });
        let base = jit.code.rx() as u64;
        let (tramp, epilogue) = x64::trampoline(base);
        jit.code.write(0, &tramp);
        jit.epilogue = base + epilogue as u64;
        jit.start = tramp.len().div_ceil(64) * 64;
        jit.used = jit.start;
        jit.ctx.ensure(0, CTX_READ as usize);
        unsafe {
            let p = jit.ctx.ptr();
            p.add(CTX_SIGN32 as usize).cast::<u32>().write(0x8000_0000);
            p.add(CTX_SIGN64 as usize + 4).cast::<u32>().write(0x8000_0000);
            p.add(CTX_MXCSR as usize).cast::<u32>().write(MXCSR);
            for i in 0..4 {
                p.add(CTX_ABS32 as usize + 4 * i).cast::<u32>().write(0x7fff_ffff);
                p.add(CTX_NORM32 as usize + 4 * i).cast::<u32>().write(0x007f_ffff);
                p.add(CTX_INF32 as usize + 4 * i).cast::<u32>().write(0x7f80_0000);
                p.add(CTX_DNAN32 as usize + 4 * i).cast::<u32>().write(0x7fc0_0000);
                p.add(CTX_F65536 as usize + 4 * i).cast::<u32>().write(0x4780_0000);
                p.add(CTX_LO16 as usize + 4 * i).cast::<u32>().write(0xffff);
                p.add(CTX_SIGNX4 as usize + 4 * i).cast::<u32>().write(0x8000_0000);
                p.add(CTX_SIGN8 as usize + 4 * i).cast::<u32>().write(0x8080_8080);
                p.add(CTX_SIGN16 as usize + 4 * i).cast::<u32>().write(0x8000_8000);
                p.add(CTX_LO8 as usize + 4 * i).cast::<u32>().write(0x00ff_00ff);
                p.add(CTX_LO32 as usize + 4 * i).cast::<u32>().write(if i % 2 == 0 { 0xffff_ffff } else { 0 });
            }
        }
        jit.clear_lut();
        for p in 0..jit.interp.mem.page_count() as u32 {
            let e = jit.interp.mem.entry(p);
            if e & MAPPED != 0 && e >> PAGE_SHIFT != p {
                jit.aliases.entry(e >> PAGE_SHIFT).or_default().push(p);
            }
        }
        jit
    }

    fn ctx_u64(&self, off: usize) -> *mut u64 {
        unsafe { self.ctx.ptr().add(off).cast::<u64>() }
    }

    fn clear_lut(&mut self) {
        for i in 0..=LUT_MASK as usize {
            unsafe { self.ctx_u64(CTX_LUT as usize + 16 * i).write(EMPTY_KEY) };
        }
    }

    fn lut_slot(&self, key: u64) -> *mut u64 {
        let i = ((key as u32) >> 1) & LUT_MASK;
        self.ctx_u64(CTX_LUT as usize + 16 * i as usize)
    }

    fn sync_page(&mut self, page: u32) {
        let (slow_read, slow_write) = self.mode.unwrap_or((true, true));
        let e = self.interp.mem.entry(page);
        let addend = (self.interp.mem.host_base() as u64).wrapping_add((e & !0xfff) as u64).wrapping_sub((page as u64) << PAGE_SHIFT);
        let read = if e & MAPPED != 0 && e & PERM_READ != 0 && !slow_read { addend } else { 0 };
        let write = if e & MAPPED != 0 && e & PERM_WRITE != 0 && e & WATCH == 0 && !slow_write { addend } else { 0 };
        let r = CTX_READ as usize + 8 * page as usize;
        let w = CTX_WRITE as usize + 8 * page as usize;
        self.ctx.ensure(r, 8);
        self.ctx.ensure(w, 8);
        unsafe {
            self.ctx_u64(r).write(read);
            self.ctx_u64(w).write(write);
        }
    }

    fn sync_all(&mut self) {
        for p in 0..self.interp.mem.page_count() as u32 {
            self.sync_page(p);
        }
    }

    fn sync_mode(&mut self) {
        let mode = (self.interp.mem.probed(), self.interp.mem.probed() || self.interp.mem.journaling());
        if self.mode != Some(mode) {
            self.mode = Some(mode);
            self.sync_all();
        }
    }

    fn guest_pages(&self, phys: u32) -> Vec<u32> {
        let mut v = Vec::new();
        if (phys as usize) < self.interp.mem.page_count() && self.interp.mem.entry(phys) >> PAGE_SHIFT == phys && self.interp.mem.entry(phys) & MAPPED != 0 {
            v.push(phys);
        }
        if let Some(a) = self.aliases.get(&phys) {
            v.extend(a.iter().copied().filter(|&p| self.interp.mem.entry(p) >> PAGE_SHIFT == phys));
        }
        v
    }

    fn phys_of(&self, page: u32) -> u32 {
        self.interp.mem.entry(page) >> PAGE_SHIFT
    }

    fn watch(&mut self, phys: u32) {
        if !self.watched.insert(phys) {
            return;
        }
        for p in self.guest_pages(phys) {
            self.interp.mem.set_watch(p, true);
            self.sync_page(p);
        }
    }

    fn unwatch(&mut self, phys: u32) {
        if !self.watched.remove(&phys) {
            return;
        }
        for p in self.guest_pages(phys) {
            self.interp.mem.set_watch(p, false);
            self.sync_page(p);
        }
    }

    fn write_code(&mut self, at: u64, bytes: &[u8]) {
        let off = (at - self.code.rx() as u64) as usize;
        self.code.write(off, bytes);
    }

    fn jmp_bytes(from: u64, to: u64) -> [u8; 5] {
        let rel = (to as i64 - (from as i64 + 5)) as i32;
        let r = rel.to_le_bytes();
        [0xe9, r[0], r[1], r[2], r[3]]
    }

    fn invalidate_block(&mut self, id: usize) {
        if !self.blocks[id].valid {
            return;
        }
        self.counts.invalidated += 1;
        self.blocks[id].valid = false;
        let (key, entry, dispatch) = (self.blocks[id].key, self.blocks[id].entry, self.blocks[id].dispatch);
        if self.map.get(&key) == Some(&id) {
            self.map.remove(&key);
        }
        let slot = self.lut_slot(key);
        unsafe {
            if slot.read() == key {
                slot.write(EMPTY_KEY);
            }
        }
        self.write_code(entry, &Self::jmp_bytes(entry, dispatch));
        for site in std::mem::take(&mut self.blocks[id].incoming) {
            if let Some(&stub) = self.sites.get(&site) {
                let rel = (stub as i64 - (site as i64 + 4)) as i32;
                self.write_code(site, &rel.to_le_bytes());
            }
        }
    }

    fn chunks(lo: u32, hi: u32) -> u64 {
        let (a, b) = (lo >> 6, (hi - 1) >> 6);
        (u64::MAX >> (63 - b)) & (u64::MAX << a)
    }

    fn invalidate_phys(&mut self, phys: u32, lo: u32, hi: u32) -> bool {
        let mask = self.code_mask.get(&phys).copied().unwrap_or(0);
        if mask & Self::chunks(lo, hi) == 0 {
            return false;
        }
        let list = self.by_phys.remove(&phys).unwrap_or_default();
        let mut keep = Vec::new();
        let mut hit = false;
        let mut mask = 0;
        for (id, a, b) in list {
            if !self.blocks[id].valid {
                continue;
            }
            if (a as u32) < hi && lo < b as u32 {
                self.invalidate_block(id);
                hit = true;
            } else {
                mask |= Self::chunks(a as u32, b as u32);
                keep.push((id, a, b));
            }
        }
        if keep.is_empty() {
            self.code_mask.remove(&phys);
            self.unwatch(phys);
        } else {
            self.code_mask.insert(phys, mask);
            self.by_phys.insert(phys, keep);
        }
        hit
    }

    fn invalidate_bytes(&mut self, addr: u32, len: u32) -> bool {
        let end = (addr as u64 + len.max(1) as u64).min(1 << 32);
        let mut at = addr as u64;
        let mut hit = false;
        while at < end {
            let page = (at >> PAGE_SHIFT) as u32;
            let next = ((page as u64 + 1) << PAGE_SHIFT).min(end);
            if (page as usize) < self.interp.mem.page_count() {
                let phys = self.phys_of(page);
                let base = (page as u64) << PAGE_SHIFT;
                hit |= self.invalidate_phys(phys, (at - base) as u32, (next - base) as u32);
            }
            at = next;
        }
        hit
    }

    pub(crate) fn invalidate_range(&mut self, addr: u32, len: u32) {
        self.invalidate_bytes(addr, len);
        self.interp.invalidate(addr, len);
    }

    pub(crate) fn process_watch(&mut self) -> bool {
        if self.interp.mem.watch_hits.is_empty() {
            return false;
        }
        let mut hit = false;
        for (addr, len) in std::mem::take(&mut self.interp.mem.watch_hits) {
            self.counts.watch_hits += 1;
            if self.invalidate_bytes(addr, len) {
                *self.counts.hit_pages.entry(addr >> PAGE_SHIFT).or_insert(0) += 1;
                hit = true;
            }
        }
        hit
    }

    pub(crate) fn flush(&mut self) {
        for id in 0..self.blocks.len() {
            self.blocks[id].valid = false;
        }
        self.blocks.clear();
        self.map.clear();
        self.by_phys.clear();
        self.code_mask.clear();
        self.sites.clear();
        self.arena.clear();
        if let Some(h) = &mut self.helper_stats {
            h.of_arena.clear();
        }
        for phys in self.watched.clone() {
            self.unwatch(phys);
        }
        self.clear_lut();
        self.used = self.start;
        self.generation += 1;
        self.counts.flushes += 1;
        if let Some(p) = &mut self.profile {
            p.retain(|_, c| **c != 0);
        }
    }

    fn compile(&mut self, key: u64) -> Result<u64, MemFault> {
        let (pc, thumb, it) = (key as u32, (key >> 32) & 1 != 0, (key >> 40) as u8);
        let block = front::build(&self.interp.mem, pc, thumb, it, self.opts.limit)?;
        let alloc = front::allocate(&block, x64::SLOTS.len());
        let env = Env {
            epilogue: self.epilogue,
            helper: helper_interp as *const () as u64,
            chain: self.opts.chain,
            count: self.opts.count,
            log_stores: self.opts.log_stores,
            sse41: std::arch::is_x86_feature_detected!("sse4.1"),
        };
        let counter = self.profile.as_mut().map(|p| &mut **p.entry(pc).or_insert_with(|| Box::new(0)) as *mut u64 as u64);
        let bytes = (block.end.wrapping_sub(block.pc)) as u64;
        let mut attempt = 0;
        let emitted = loop {
            let base = self.code.rx() as u64 + self.used as u64;
            let arena = &mut self.arena;
            let stats = &mut self.helper_stats;
            let mut push = |i: Instr| {
                if let Some(h) = stats {
                    let name = op_name(&i);
                    let id = match h.ids.get(&name) {
                        Some(&id) => id,
                        None => {
                            let id = h.names.len() as u32;
                            h.ids.insert(name.clone(), id);
                            h.names.push(name);
                            h.counts.push(0);
                            id
                        }
                    };
                    h.of_arena.push(id);
                }
                arena.push(i);
                arena.len() as u32 - 1
            };
            let e = Emitter::emit(base, &env, &block, alloc, &mut push, counter.map(|c| (c, bytes)));
            if self.used + e.code.len() <= self.code.len() || attempt > 0 {
                break (base, e);
            }
            attempt += 1;
            self.flush();
        };
        let (base, e) = emitted;
        let offset = self.used;
        self.code.write(offset, &e.code);
        self.used = (offset + e.code.len()).div_ceil(16) * 16;
        let id = self.blocks.len();
        self.counts.compiled += 1;
        let mut at = block.pc as u64;
        let end = if block.end <= block.pc { block.pc as u64 + 4 } else { block.end as u64 };
        while at < end {
            let page = (at >> PAGE_SHIFT) as u32;
            let base = (page as u64) << PAGE_SHIFT;
            let next = (base + (1 << PAGE_SHIFT)).min(end);
            let phys = self.phys_of(page);
            let (lo, hi) = ((at - base) as u32, (next - base) as u32);
            self.by_phys.entry(phys).or_default().push((id, lo as u16, hi as u16));
            *self.code_mask.entry(phys).or_insert(0) |= Self::chunks(lo, hi);
            self.watch(phys);
            at = next;
        }
        for (site, stub) in e.sites {
            self.sites.insert(base + site as u64, base + stub as u64);
        }
        self.blocks.push(Meta { key, entry: base, dispatch: base + e.dispatch as u64, incoming: Vec::new(), valid: true });
        self.map.insert(key, id);
        unsafe {
            let slot = self.lut_slot(key);
            slot.write(key);
            slot.add(1).write(base);
        }
        Ok(base)
    }

    fn entry_for(&mut self, key: u64) -> Result<u64, MemFault> {
        match self.map.get(&key) {
            Some(&id) => Ok(self.blocks[id].entry),
            None => self.compile(key),
        }
    }

    fn link(&mut self) {
        let site = unsafe { self.ctx_u64(CTX_LINK as usize).read() };
        let key = key_of(&self.interp.st);
        let generation = self.generation;
        let Ok(target) = self.entry_for(key) else { return };
        if generation != self.generation || !self.sites.contains_key(&site) {
            return;
        }
        let id = self.map[&key];
        let rel = (target as i64 - (site as i64 + 4)) as i32;
        self.write_code(site, &rel.to_le_bytes());
        self.blocks[id].incoming.push(site);
    }

    pub(crate) fn prepare(&mut self, stop: &AtomicBool) {
        self.interp.st.monitor = None;
        self.sync_mode();
        self.process_watch();
        unsafe {
            self.ctx_u64(CTX_STOP as usize).write(stop as *const AtomicBool as u64);
            self.ctx_u64(CTX_RT as usize).write(self as *mut Jit as u64);
        }
    }

    pub(crate) fn step(&mut self, stop: &AtomicBool) -> Option<Option<Stop>> {
        if stop.load(Ordering::Relaxed) {
            return Some(None);
        }
        let key = key_of(&self.interp.st);
        let entry = match self.entry_for(key) {
            Ok(e) => e,
            Err(f) => return Some(Some(Stop::Fault(f))),
        };
        let enter: Enter = unsafe { std::mem::transmute::<*const u8, Enter>(self.code.rx()) };
        let status = unsafe { enter(&mut self.interp.st, self.ctx.ptr(), entry) };
        match status {
            ST_DISPATCH => None,
            ST_LINK => {
                self.link();
                None
            }
            ST_STOP => Some(None),
            ST_SVC => Some(Some(Stop::Svc(unsafe { self.ctx_u64(CTX_SVC as usize).read() } as u32))),
            ST_PENDING => Some(self.pending.take()),
            ST_YIELD => Some(Some(Stop::Yield)),
            s => unreachable!("jit exit status {s}"),
        }
    }

    pub(crate) fn run(&mut self, stop: &AtomicBool) -> Option<Stop> {
        self.prepare(stop);
        loop {
            if let Some(s) = self.step(stop) {
                return s;
            }
        }
    }

    pub(crate) fn icount(&self) -> u64 {
        unsafe { self.ctx_u64(CTX_ICOUNT as usize).read() }
    }

    pub(crate) fn set_icount(&mut self, v: u64) {
        unsafe { self.ctx_u64(CTX_ICOUNT as usize).write(v) }
    }

    pub(crate) fn start_log(&mut self, buf: &mut Vec<[u64; 2]>) {
        unsafe { self.ctx_u64(CTX_LOG as usize).write(buf.as_mut_ptr() as u64) }
    }

    pub(crate) fn log_len(&self, buf: &[[u64; 2]]) -> usize {
        let end = unsafe { self.ctx_u64(CTX_LOG as usize).read() };
        (end - buf.as_ptr() as u64) as usize / 16
    }

    pub(crate) fn remap(&mut self, mem: &Memory, pages: &[u32]) {
        self.flush();
        self.interp.mem.remap(mem, pages);
        for &p in pages {
            for list in self.aliases.values_mut() {
                list.retain(|&g| g != p);
            }
            let e = self.interp.mem.entry(p);
            if e & MAPPED != 0 && e >> PAGE_SHIFT != p {
                self.aliases.entry(e >> PAGE_SHIFT).or_default().push(p);
            }
            self.sync_page(p);
        }
        self.interp.flush();
    }

    pub(crate) fn protect(&mut self, addr: u32, size: u32, prot: u32) -> bool {
        if !self.interp.mem.protect(addr, size, prot) {
            return false;
        }
        for p in addr >> PAGE_SHIFT..(addr as u64 + size as u64).div_ceil(1 << PAGE_SHIFT) as u32 {
            self.sync_page(p);
        }
        true
    }

    pub(crate) fn code_bytes(&self) -> (usize, usize) {
        (self.used, self.code.committed())
    }

    fn helper(&mut self, idx: u32) -> u32 {
        let instr = self.arena[idx as usize];
        if let Some(h) = &mut self.helper_stats {
            let id = h.of_arena[idx as usize];
            h.counts[id as usize] += 1;
        }
        if self.opts.log_stores {
            self.interp.mem.start_journal();
        }
        let flow = self.interp.execute(&instr);
        if self.opts.log_stores {
            let at = unsafe { self.ctx_u64(CTX_LOG as usize).read() } as *mut [u64; 2];
            let journal = self.interp.mem.journal();
            for (k, &(a, old)) in journal.iter().enumerate() {
                unsafe { at.add(k).write([a as u64 | 1 << 32, old as u64]) };
            }
            let n = journal.len();
            unsafe { self.ctx_u64(CTX_LOG as usize).write(at.add(n) as u64) };
            self.interp.mem.stop_journal();
        }
        let hit = self.process_watch();
        match flow {
            crate::arm::interp::Flow::Next if !hit => 0,
            crate::arm::interp::Flow::Next | crate::arm::interp::Flow::Jump => ST_DISPATCH,
            crate::arm::interp::Flow::Exit(s) => {
                self.pending = Some(s);
                ST_PENDING
            }
        }
    }
}

fn op_name(i: &Instr) -> String {
    let s = format!("{:?}", i.op);
    let end = s.find([',', '}']).unwrap_or(s.len());
    s[..end].trim_end().to_string()
}

unsafe extern "sysv64" fn helper_interp(ctx: *mut u8, idx: u32) -> u32 {
    let jit = unsafe { &mut *(ctx.add(CTX_RT as usize).cast::<*mut Jit>().read()) };
    jit.helper(idx)
}

pub(crate) struct JitCpu {
    pub(crate) jit: Box<Jit>,
    check: Option<Box<check::Checker>>,
    fault: Cell<Option<(bool, u64)>>,
}

impl JitCpu {
    pub(crate) fn new(mem: &mut Memory, checked: bool) -> Self {
        let opts = Options { chain: !checked, count: checked, log_stores: checked, limit: BLOCK_LIMIT };
        JitCpu { jit: Jit::new(mem, opts), check: checked.then(|| Box::new(check::Checker::new())), fault: Cell::new(None) }
    }

    #[cfg(test)]
    pub(crate) fn single(mem: &mut Memory) -> Self {
        let opts = Options { chain: false, count: true, log_stores: true, limit: 1 };
        JitCpu { jit: Jit::new(mem, opts), check: Some(Box::new(check::Checker::new())), fault: Cell::new(None) }
    }

    #[cfg(test)]
    pub(crate) fn check_one(&mut self, stop: &AtomicBool) -> Result<RunExit, String> {
        self.fault.set(None);
        let c = self.check.as_mut().expect("a checked jit");
        self.jit.prepare(stop);
        let s = c.step(&mut self.jit, stop)?.flatten();
        let (exit, fault) = stop_exit(s, self.jit.interp.st.r[15]);
        self.fault.set(fault);
        Ok(exit)
    }

    pub(crate) fn run(&mut self, stop: &AtomicBool) -> RunExit {
        self.fault.set(None);
        let s = match &mut self.check {
            Some(c) => match c.run(&mut self.jit, stop) {
                Ok(s) => s,
                Err(msg) => {
                    eprintln!("{msg}");
                    return RunExit::Fault(msg);
                }
            },
            None => self.jit.run(stop),
        };
        let (exit, fault) = stop_exit(s, self.jit.interp.st.r[15]);
        self.fault.set(fault);
        exit
    }

    pub(crate) fn run_steps(&mut self, steps: u64, stop: &AtomicBool) -> RunExit {
        self.fault.set(None);
        self.jit.interp.st.monitor = None;
        let s = self.jit.interp.run(steps, stop);
        self.jit.process_watch();
        let (exit, fault) = stop_exit(s, self.jit.interp.st.r[15]);
        self.fault.set(fault);
        exit
    }
}

pub(crate) fn core_restore(st: &mut ArmState, s: &CpuState) {
    st.set_cpsr(s.cpsr);
    st.r = s.regs;
    st.r[15] = s.regs[15] & !1;
    st.thumb = s.cpsr & CPSR_T != 0;
    st.fpscr = s.fpscr & FPSCR_MASK;
    st.d = s.d;
    st.monitor = None;
}

impl Core for JitCpu {
    fn reg(&self, n: usize) -> u32 {
        self.jit.interp.st.r[n]
    }

    fn set_reg(&mut self, n: usize, v: u32) {
        let st = &mut self.jit.interp.st;
        if n == 15 {
            st.thumb = v & 1 != 0;
            st.r[15] = v & !1;
            st.monitor = None;
        } else {
            st.r[n] = v;
        }
    }

    fn cpsr(&self) -> u32 {
        self.jit.interp.st.cpsr()
    }

    fn fpscr(&self) -> u32 {
        self.jit.interp.st.fpscr
    }

    fn set_fpscr(&mut self, v: u32) {
        self.jit.interp.st.fpscr = v & FPSCR_MASK;
    }

    fn set_thread_register(&mut self, v: u32) {
        self.jit.interp.st.tpidruro = v;
    }

    fn d_reg(&self, n: usize) -> u64 {
        self.jit.interp.st.d[n]
    }

    fn save(&self) -> CpuState {
        let st = &self.jit.interp.st;
        CpuState { regs: st.r, cpsr: st.cpsr(), fpscr: st.fpscr, d: st.d }
    }

    fn restore(&mut self, s: &CpuState) {
        core_restore(&mut self.jit.interp.st, s);
    }

    fn protect(&mut self, addr: u32, size: u32, prot: u32) -> bool {
        self.jit.protect(addr, size, prot & 7)
    }

    fn remap(&mut self, mem: &mut Memory, pages: &[u32]) -> Result<(), CpuError> {
        self.jit.remap(mem, pages);
        Ok(())
    }

    fn invalidate_code(&mut self, addr: u32, len: u32) -> Result<(), CpuError> {
        self.jit.invalidate_range(addr, len);
        Ok(())
    }

    fn take_fault(&self) -> Option<(bool, u64)> {
        self.fault.take()
    }

    fn enable_profile(&mut self) -> Result<(), CpuError> {
        self.jit.profile = Some(HashMap::new());
        self.jit.helper_stats = Some(HelperStats::default());
        self.jit.flush();
        Ok(())
    }

    fn profile_top(&self, n: usize) -> Vec<(u32, u64)> {
        if let Some(h) = &self.jit.helper_stats {
            let mut v: Vec<(&String, &u64)> = h.names.iter().zip(h.counts.iter()).collect();
            v.sort_by(|a, b| b.1.cmp(a.1));
            for (name, count) in v.into_iter().take(n) {
                eprintln!("[jit-helper] {count:>12} {name}");
            }
            let (used, committed) = self.jit.code_bytes();
            let c = &self.jit.counts;
            let mut pages: Vec<(&u32, &u64)> = c.hit_pages.iter().collect();
            pages.sort_by(|a, b| b.1.cmp(a.1));
            pages.truncate(8);
            eprintln!(
                "[jit] code cache {used} bytes used, {committed} committed, ctx {} committed, {} live blocks, {} compiled, {} invalidated, {} flushes, {} watch hits {pages:x?}",
                self.jit.ctx.committed_bytes(),
                self.jit.map.len(),
                c.compiled,
                c.invalidated,
                c.flushes,
                c.watch_hits
            );
        }
        let Some(p) = &self.jit.profile else { return Vec::new() };
        let mut v: Vec<(u32, u64)> = p.iter().map(|(a, c)| (*a, **c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.truncate(n);
        v
    }
}
