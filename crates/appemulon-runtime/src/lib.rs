pub mod phone;
pub mod abi;
mod alloc;
mod bundle;
pub mod clock;
mod cxx;
mod diag;
mod dyld;
mod foundation;
mod frameworks;
mod fs;
mod gles;
mod libc;
mod net;
pub mod payload;
pub mod objc;
mod savestate;
#[cfg(test)]
mod testbench;
mod thread;
mod uikit;

pub use bundle::Bundle;
pub use foundation::timezone::{host_time_zone, time_zone_names, time_zone_offset};
pub use uikit::{device_families, is_universal, prefer_device, Device};
pub use gles::{set_render_scale, ScreenWatch, MAX_RENDER_SCALE};
pub use uikit::png::{cell_means, frames_differ, has_content as frame_has_content};

pub fn app_icon_rgba(bundle: &Bundle, max_size: u32) -> Option<(u32, Vec<u8>)> {
    let icon = uikit::icon::find_bundle_icon(bundle)?;
    let size = icon.width.min(max_size);
    Some((size, uikit::icon::downscale(&icon, size)))
}

pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    uikit::png::encode(width, height, rgba)
}

pub fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    uikit::png::decode(bytes).ok().map(|d| (d.width, d.height, d.rgba))
}

use abi::{ArgCursor, ArgTuple, GuestArg};
use alloc::Allocator;
use appemulon_cpu::{Cpu, CpuState, GuestPtr, RunExit};
use appemulon_macho::MachOImage;
use dyld::Dyld;
use objc::ObjC;
use std::time::Instant;
use thiserror::Error;

pub type HostFn = fn(&mut Machine);

const MAIN_SLICE_US: u64 = 4000;
const SVC_WORD: u32 = 0xef00_0000;
pub const TRAMPOLINE_BASE: GuestPtr = 0x0f00_0000;
pub const TRAMPOLINE_SIZE: u32 = 0x0010_0000;
pub const DATA_BASE: GuestPtr = 0x0f10_0000;
pub const DATA_END: GuestPtr = 0x1000_0000;
pub const HEAP_BASE: GuestPtr = 0x1000_0000;
pub const HEAP_END: GuestPtr = 0x3000_0000;

pub fn heap_range(taken: &[(u64, u64)]) -> (GuestPtr, GuestPtr) {
    const MB: u64 = 0x10_0000;
    let (lo, hi) = (HEAP_BASE as u64, HEAP_END as u64);
    let mut cuts: Vec<(u64, u64)> = taken.iter().filter(|(s, e)| *e > lo && *s < hi).map(|(s, e)| ((*s).max(lo), (*e).min(hi))).collect();
    cuts.sort_unstable();
    let mut gaps = Vec::new();
    let mut at = lo;
    for (s, e) in cuts {
        if s > at {
            gaps.push((at, s));
        }
        at = at.max(e);
    }
    if at < hi {
        gaps.push((at, hi));
    }
    gaps.into_iter()
        .map(|(s, e)| (s.div_ceil(MB) * MB, e / MB * MB))
        .filter(|(s, e)| e > s)
        .max_by_key(|(s, e)| e - s)
        .map(|(s, e)| (s as GuestPtr, e as GuestPtr))
        .unwrap_or((HEAP_BASE, HEAP_END))
}
pub const STACK_REGION_BASE: GuestPtr = 0x3000_0000;
pub const MAIN_STACK_SIZE: u32 = 0x0010_0000;
pub const THREAD_STACK_SIZE: u32 = 0x0008_0000;
pub const STACK_REGION_END: GuestPtr = 0x4000_0000;

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error(transparent)]
    Macho(#[from] appemulon_macho::MachoError),
    #[error(transparent)]
    Cpu(#[from] appemulon_cpu::CpuError),
    #[error("{0}")]
    Msg(String),
}

pub struct Machine {
    pub cpu: Cpu,
    pub heap: Allocator,
    pub dyld: Dyld,
    pub objc: ObjC,
    pub fw: frameworks::State,
    pub bundle: Bundle,
    pub fs: fs::Fs,
    data_bump: GuestPtr,
    code_tail: Option<(GuestPtr, GuestPtr)>,
    host_frames: Vec<String>,
    current_host_fn: Option<u32>,
    backtrace_shown: bool,
    preempt_counter: u32,
    last_preempt: Instant,
    pub(crate) last_host_pump: Option<Instant>,
    pub(crate) guest_levels: Vec<u32>,
    entry_args: Vec<[u32; 4]>,
    pub threads: thread::Threads,
    pub options: Options,
    pub stats: Stats,
    pub(crate) state: savestate::Control,
}

#[derive(Default, Clone)]
pub struct Stats {
    pub svc: u64,
    pub guest_time: f64,
    pub host_time: f64,
    pub last_print: f64,
    pub per_fn: std::collections::HashMap<u32, (u64, f64)>,
    pub last_frames: u64,
    pub thread_time: f64,
    pub samples: std::collections::HashMap<u32, u64>,
    pub fixed: [f64; 8],
    pub phases: [(f64, f64); PHASE_NAMES.len()],
}

pub const PHASE_NAMES: [&str; 10] = ["run_due", "layout", "display_links", "ticks", "compositor", "host_events", "idle_sleep", "vsync_wait", "present", "swap"];

pub struct PhaseStart(Option<(Instant, f64)>);

#[derive(Default, Clone)]
pub struct Options {
    pub stats: bool,
    pub trace: bool,
    pub screenshot: Option<std::path::PathBuf>,
    pub screenshot_after_frames: u64,
    pub frames_presented: u64,
    pub taps: Vec<(f32, f32, f64)>,
    pub center_taps: Vec<f64>,
    pub tap_releases: Vec<(f32, f32, f64)>,
    pub touch_script: Vec<(f64, appemulon_host::TouchPhase, f32, f32)>,
    pub pad_script: Vec<(f64, appemulon_host::PadInput)>,
    pub key_script: Vec<(f64, String, bool)>,
    pub window_shots: Vec<(f64, std::path::PathBuf)>,
    pub network: bool,
    pub states_dir: Option<std::path::PathBuf>,
    pub photos_dir: Option<std::path::PathBuf>,
    pub state_script: Vec<(f64, appemulon_host::StateRequest)>,
    pub shots: Vec<(f64, std::path::PathBuf)>,
    pub watch: gles::ScreenWatch,
    pub clock: Option<f64>,
    pub exit_after: Option<f64>,
    pub recent_calls: usize,
    pub recent: std::collections::VecDeque<(u32, u32, u32)>,
    pub language: String,
    pub time_zone: String,
    pub skip_unimplemented: bool,
    pub unimplemented: std::collections::HashSet<String>,
    pub unimplemented_imp: u32,
}

pub struct GuestUnwind {
    pub sp: u32,
}

impl Machine {
    pub fn enable_phone(&mut self, dir: &std::path::Path) -> Result<String, String> {
        let p = phone::start(dir)?;
        if let Ok(mut sh) = p.shared.lock() {
            sh.game = self.bundle.identifier().to_string();
        }
        self.fw.uikit.phone = Some(p.shared);
        Ok(p.url)
    }

    pub fn phone_connected(&self) -> bool {
        self.fw.uikit.phone.as_ref().and_then(|p| p.lock().ok().map(|s| s.clients > 0)).unwrap_or(false)
    }

    pub fn open_window(&mut self) {
        uikit::app::open_host_window(self);
    }

    pub fn set_controls_file(&mut self, path: &std::path::Path) {
        if let Some(host) = self.fw.uikit.host.as_mut() {
            host.set_controls_file(path);
        }
    }

    pub fn unimplemented_imports(&self) -> Vec<String> {
        dyld::unimplemented_imports(self)
    }

    pub fn unimplemented_selectors(&self) -> Vec<String> {
        objc::unimplemented_selectors(self)
    }

    pub fn new(bundle: Bundle, image: MachOImage) -> Result<Self, RuntimeError> {
        image.ensure_decrypted()?;
        uikit::set_device(uikit::device_for_bundle(&bundle.info));
        if !image.cpu.is_arm32() {
            return Err(RuntimeError::Msg(format!(
                "unsupported cpu {:?}: only armv6/armv7 binaries can run",
                image.cpu
            )));
        }
        let (libraries, main_deps) = dyld::load_libraries(&bundle.root, &image).map_err(RuntimeError::Msg)?;
        let mut cpu = Cpu::new()?;
        clock::restart();
        let mut taken: Vec<(u64, u64)> = image.segments.iter().filter(|s| s.vmsize > 0).map(|s| (s.vmaddr, s.vmaddr + s.vmsize)).collect();
        taken.extend(libraries.iter().map(|l| l.image.vm_range()));
        let (heap_base, heap_end) = heap_range(&taken);
        let heap = Allocator::new(heap_base, heap_end, cpu.mem_mut());
        let fs = fs::Fs::new(&bundle);
        let mut m = Machine {
            cpu,
            heap,
            dyld: {
                let mut d = Dyld::new(image);
                d.attach_libraries(libraries, main_deps);
                d
            },
            objc: ObjC::default(),
            fw: frameworks::State::default(),
            bundle,
            fs,
            data_bump: DATA_BASE,
            code_tail: None,
            host_frames: Vec::new(),
            current_host_fn: None,
            backtrace_shown: false,
            preempt_counter: 0,
            last_preempt: Instant::now(),
            last_host_pump: None,
            guest_levels: Vec::new(),
            entry_args: Vec::new(),
            threads: thread::Threads::default(),
            options: Options::default(),
            stats: Stats::default(),
            state: savestate::Control::default(),
        };
        m.dyld_init()?;
        Ok(m)
    }

    fn dyld_init(&mut self) -> Result<(), RuntimeError> {
        dyld::map_image(self).map_err(RuntimeError::Msg)?;
        dyld::install_return_trampoline(self);
        objc::register_host_classes(self);
        dyld::bind_all(self).map_err(RuntimeError::Msg)?;
        objc::load_image(self);
        Ok(())
    }

    pub fn alloc_static(&mut self, size: u32) -> GuestPtr {
        let p = (self.data_bump + 15) & !15;
        let end = p + size.max(1);
        if end > DATA_END {
            panic!("runtime static data region exhausted");
        }
        self.data_bump = end;
        p
    }

    pub fn alloc_code(&mut self, size: u32) -> GuestPtr {
        const PAGE: GuestPtr = 0x1000;
        let size = size.max(1);
        if let Some((cursor, end)) = self.code_tail {
            let p = (cursor + 15) & !15;
            if self.data_bump == end && p + size <= end {
                self.code_tail = Some((p + size, end));
                return p;
            }
        }
        let p = (self.data_bump + PAGE - 1) & !(PAGE - 1);
        let end = (p + size + PAGE - 1) & !(PAGE - 1);
        if end > DATA_END {
            panic!("runtime static data region exhausted");
        }
        self.data_bump = end;
        self.code_tail = Some((p + size, end));
        p
    }

    pub fn alloc_static_cstr(&mut self, s: &str) -> GuestPtr {
        let p = self.alloc_static(s.len() as u32 + 1);
        self.cpu.mem_mut().write_cstr(p, s.as_bytes());
        p
    }

    pub fn mem(&self) -> &appemulon_cpu::Memory {
        self.cpu.mem()
    }

    pub fn mem_mut(&mut self) -> &mut appemulon_cpu::Memory {
        self.cpu.mem_mut()
    }

    pub fn args<T: ArgTuple>(&self) -> T {
        let mut c = ArgCursor::new(self, 0);
        T::read_all(&mut c, self)
    }

    pub fn args_stret<T: ArgTuple>(&self) -> (GuestPtr, T) {
        let dest = self.cpu.reg(0);
        let mut c = ArgCursor::new(self, 1);
        (dest, T::read_all(&mut c, self))
    }

    pub fn ret_u32(&mut self, v: u32) {
        self.cpu.set_reg(0, v);
    }

    pub fn ret_i32(&mut self, v: i32) {
        self.cpu.set_reg(0, v as u32);
    }

    pub fn ret_bool(&mut self, v: bool) {
        self.cpu.set_reg(0, v as u32);
    }

    pub fn ret_u64(&mut self, v: u64) {
        self.cpu.set_reg(0, v as u32);
        self.cpu.set_reg(1, (v >> 32) as u32);
    }

    pub fn ret_f32(&mut self, v: f32) {
        self.cpu.set_reg(0, v.to_bits());
    }

    pub fn ret_f64(&mut self, v: f64) {
        self.ret_u64(v.to_bits());
    }

    pub fn ret_words(&mut self, dest: GuestPtr, words: &[u32]) {
        for (i, w) in words.iter().enumerate() {
            self.mem_mut().write_u32(dest + 4 * i as u32, *w);
        }
    }

    pub fn ret_struct<T: GuestStruct>(&mut self, dest: GuestPtr, v: T) {
        v.write(self.mem_mut(), dest);
    }

    pub fn now_seconds(&self) -> f64 {
        clock::now()
    }

    pub fn set_turbo(&mut self, on: bool) {
        clock::set_mode(if on { clock::Mode::Virtual } else { clock::Mode::Real });
        if let Some(h) = self.fw.uikit.host.as_mut() {
            h.set_turbo(on);
        }
    }

    pub fn phase_start(&self) -> PhaseStart {
        PhaseStart(self.options.stats.then(|| (Instant::now(), self.stats.guest_time)))
    }

    pub fn phase_end(&mut self, i: usize, start: PhaseStart) {
        if let Some((t, g)) = start.0 {
            let wall = t.elapsed().as_secs_f64();
            let p = &mut self.stats.phases[i];
            p.0 += wall;
            p.1 += wall - (self.stats.guest_time - g);
        }
    }

    pub fn script_time(&self) -> Option<f64> {
        self.options.clock.map(|c| self.now_seconds() - c)
    }

    pub fn report_end(&self) {
        if self.options.stats {
            println!("[stats] end t={:.1}s frames={}", self.now_seconds(), self.options.frames_presented);
        }
        if self.options.recent_calls > 0 {
            use std::io::Write;
            let _ = std::io::stdout().flush();
            libc::write_stderr(diag::report(self).as_bytes());
        }
    }

    pub fn call_guest(&mut self, addr: GuestPtr, args: &[u32]) -> (u32, u32) {
        let t = self.options.stats.then(Instant::now);
        let saved = self.cpu.save();
        if let Some(t) = t {
            self.stats.fixed[6] += t.elapsed().as_secs_f64();
            self.stats.fixed[7] += 1.0;
        }
        let mut sp = saved.regs[13];
        let stack_words = args.len().saturating_sub(4) as u32;
        sp = (sp - 64 - stack_words * 4) & !7;
        for (i, w) in args.iter().enumerate() {
            if i < 4 {
                self.cpu.set_reg(i, *w);
            } else {
                self.mem_mut().write_u32(sp + (i as u32 - 4) * 4, *w);
            }
        }
        self.cpu.set_reg(13, sp);
        self.cpu.set_reg(14, self.dyld.return_trampoline);
        self.cpu.set_pc_with_thumb(addr);
        self.guest_levels.push(saved.regs[13]);
        self.run_until_return();
        self.guest_levels.pop();
        let r = (self.cpu.reg(0), self.cpu.reg(1));
        let mut restore = saved;
        restore.regs[0] = r.0;
        restore.regs[1] = r.1;
        let t = self.options.stats.then(Instant::now);
        self.cpu.restore(&restore);
        if let Some(t) = t {
            self.stats.fixed[6] += t.elapsed().as_secs_f64();
        }
        r
    }

    pub fn continue_guest(&mut self, level: u32) -> (u32, u32) {
        self.guest_levels.push(level);
        self.run_until_return();
        self.guest_levels.pop();
        (self.cpu.reg(0), self.cpu.reg(1))
    }

    pub fn call_guest_f32(&mut self, addr: GuestPtr, args: &[u32]) -> f32 {
        f32::from_bits(self.call_guest(addr, args).0)
    }

    fn run_until_return(&mut self) {
        loop {
            let stats = self.options.stats;
            let t0 = stats.then(Instant::now);
            libc::signals::deliver_pending(self);
            let t1 = stats.then(Instant::now);
            let sliced = stats || (self.threads.current.is_none() && !self.threads.list.is_empty());
            let exit = if sliced { self.cpu.run_for(MAIN_SLICE_US) } else { self.cpu.run() };
            let t2 = stats.then(Instant::now);
            let exit = libc::fast::finish_preempted(self, exit);
            if let (Some(t0), Some(t1), Some(t2)) = (t0, t1, t2) {
                self.stats.fixed[0] += (t1 - t0).as_secs_f64();
                self.stats.guest_time += (t2 - t1).as_secs_f64();
                self.stats.fixed[1] += t2.elapsed().as_secs_f64();
            }
            match exit {
                RunExit::Svc(0) => return,
                RunExit::Svc(n) => {
                    self.dispatch_svc(n);
                    let t = stats.then(Instant::now);
                    self.maybe_preempt_main();
                    if let Some(t) = t {
                        self.stats.fixed[4] += t.elapsed().as_secs_f64();
                    }
                }
                RunExit::Timeout => {
                    if stats {
                        let pc = self.cpu.pc();
                        *self.stats.samples.entry(pc).or_insert(0) += 1;
                    }
                    if self.threads.current.is_none() && !self.threads.list.is_empty() {
                        thread::run_ready_threads(self);
                        self.last_preempt = Instant::now();
                    }
                    self.keep_host_alive();
                }
                RunExit::Fault(msg) => {
                    if !crate::libc::signals::deliver_fault(self, &msg) {
                        self.crash(&msg);
                    }
                }
            }
        }
    }

    pub fn keep_host_alive(&mut self) {
        if self.cpu.take_tick() {
            uikit::app::keep_alive(self);
        }
    }

    pub fn yield_main(&mut self) {
        if self.threads.current.is_none() && !self.threads.list.is_empty() {
            thread::run_ready_threads(self);
            self.last_preempt = Instant::now();
        }
    }

    fn maybe_preempt_main(&mut self) {
        if self.threads.current.is_some() || self.threads.list.is_empty() {
            return;
        }
        if self.threads.start_pending {
            thread::run_ready_threads(self);
            self.last_preempt = Instant::now();
            return;
        }
        self.preempt_counter = self.preempt_counter.wrapping_add(1);
        if self.preempt_counter & 63 != 0 {
            return;
        }
        let now = Instant::now();
        if now.duration_since(self.last_preempt) < std::time::Duration::from_millis(4) {
            return;
        }
        thread::run_ready_threads(self);
        self.last_preempt = Instant::now();
    }

    fn dispatch_svc(&mut self, n: u32) {
        let stats_start = self.options.stats.then(Instant::now);
        let Some(entry) = self.dyld.host_fns.get(n as usize) else {
            self.crash(&format!("svc #{n} has no host function"));
        };
        let f = entry.f;
        if self.options.recent_calls > 0 {
            let tid = self.threads.current.map(|i| self.threads.list[i].id).unwrap_or(0);
            if self.options.recent.len() >= self.options.recent_calls {
                self.options.recent.pop_front();
            }
            self.options.recent.push_back((n, self.cpu.lr(), tid));
        }
        if self.options.trace {
            let line = format!(
                "[trace{}] {} <- {}
",
                self.threads.current.map(|i| format!(" T{}", self.threads.list[i].id)).unwrap_or_default(),
                entry.name,
                self.dyld.describe_addr(self.cpu.lr())
            );
            libc::write_stderr(line.as_bytes());
        }
        let prev = self.current_host_fn.replace(n);
        let my_level = self.guest_levels.len();
        let entry_pc = self.cpu.pc();
        let entry_args = self.cpu.args4();
        self.entry_args.push(entry_args);
        let t0 = stats_start.map(|s| (s, Instant::now()));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        let t1 = t0.map(|t| (t, Instant::now()));
        self.entry_args.pop();
        if result.is_ok() && self.cpu.pc() == entry_pc.wrapping_sub(4) {
            for (i, v) in entry_args.iter().enumerate() {
                self.cpu.set_reg(i, *v);
            }
        }
        self.current_host_fn = prev;
        if let Some(((s, t0), t1)) = t1 {
            self.stats.svc += 1;
            let e = self.stats.per_fn.entry(n).or_insert((0, 0.0));
            e.0 += 1;
            e.1 += (t1 - t0).as_secs_f64();
            self.report_stats();
            let t2 = Instant::now();
            self.stats.fixed[2] += (t0 - s).as_secs_f64();
            self.stats.fixed[5] += (t2 - t1).as_secs_f64();
            if result.is_ok() {
                self.keep_host_alive();
            }
            self.stats.fixed[3] += t2.elapsed().as_secs_f64();
        } else if result.is_ok() {
            self.keep_host_alive();
        }
        if let Err(payload) = result {
            if savestate::is_reload(&*payload) {
                std::panic::resume_unwind(payload);
            }
            if let Some(u) = payload.downcast_ref::<GuestUnwind>() {
                let boundary = if my_level == 0 {
                    u32::MAX
                } else {
                    self.guest_levels[my_level - 1]
                };
                if u.sp < boundary {
                    self.guest_levels.truncate(my_level);
                    return;
                }
            }
            let name = self.dyld.host_fns.get(n as usize).map(|e| e.name.clone()).unwrap_or_default();
            let caller = self.dyld.describe_addr(self.cpu.lr());
            let thread = self.threads.current.map(|i| format!(" on thread {}", self.threads.list[i].id)).unwrap_or_default();
            let pc = self.dyld.describe_addr(self.cpu.pc());
            libc::write_stderr(format!("appemulon:   in {name} called from {caller}{thread} (guest pc {pc})
").as_bytes());
            let text = payload.downcast_ref::<String>().cloned().unwrap_or_default();
            let svc = text.rsplit("0x").next().and_then(|h| u32::from_str_radix(h.trim(), 16).ok()).filter(|a| text.contains("guest memory fault") && a & 0xff00_0000 == SVC_WORD);
            if let Some(e) = svc.and_then(|a| self.dyld.host_fns.get((a & 0x00ff_ffff) as usize)) {
                libc::write_stderr(format!("appemulon:   that address is the SVC instruction of {}: a data symbol was bound to this host function\n", e.name).as_bytes());
            }
            if !self.backtrace_shown {
                self.backtrace_shown = true;
                let bt = self.guest_backtrace();
                libc::write_stderr(bt.as_bytes());
            }
            std::panic::resume_unwind(payload);
        }
    }

    fn frame_chain(&self, mut fp: u32) -> String {
        let mut out = String::new();
        for _ in 0..6 {
            if fp == 0 || fp & 3 != 0 || !self.mem().is_valid(fp, 8) {
                break;
            }
            let lr = self.mem().read_u32(fp + 4);
            if lr == 0 {
                break;
            }
            out.push_str(&format!(" <- {}", self.dyld.describe_addr(lr)));
            let next = self.mem().read_u32(fp);
            if next <= fp {
                break;
            }
            fp = next;
        }
        out
    }

    fn report_stats(&mut self) {
        let now = self.now_seconds();
        if now - self.stats.last_print < 5.0 {
            return;
        }
        let elapsed = now - self.stats.last_print;
        self.stats.last_print = now;
        let mut top: Vec<(u32, (u64, f64))> = self.stats.per_fn.iter().map(|(k, v)| (*k, *v)).collect();
        top.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1));
        let fps = (self.options.frames_presented - self.stats.last_frames) as f64 / elapsed;
        self.stats.last_frames = self.options.frames_presented;
        let mut s = format!(
            "[stats] t={now:.1}s calls={} guest={:.2}s threads={} thread_time={:.2}s frames={} fps={fps:.1}
",
            self.stats.svc,
            self.stats.guest_time,
            self.threads.list.iter().filter(|t| !t.finished).count(),
            self.stats.thread_time,
            self.options.frames_presented
        );
        let [signals, exit, entry, alive, preempt, book, save, calls] = self.stats.fixed;
        s.push_str(&format!(
            "[stats] fixed signals={signals:.3}s exit={exit:.3}s entry={entry:.3}s alive={alive:.3}s preempt={preempt:.3}s bookkeeping={book:.3}s call_guest={calls} save_restore={save:.3}s
"
        ));
        s.push_str("[stats] loop");
        for (name, (wall, own)) in PHASE_NAMES.iter().zip(self.stats.phases.iter()) {
            s.push_str(&format!(" {name}={wall:.3}/{own:.3}s"));
        }
        s.push('\n');
        let (main_pc, main_lr) = match (self.threads.current, &self.threads.main_state) {
            (Some(_), Some(s)) => (s.regs[15], s.regs[14]),
            _ => (self.cpu.pc(), self.cpu.lr()),
        };
        let main_r7 = match (self.threads.current, &self.threads.main_state) {
            (Some(_), Some(s)) => s.regs[7],
            _ => self.cpu.reg(7),
        };
        s.push_str(&format!(
            "[stats] main at {} called from {}{}{}
",
            self.dyld.describe_addr(main_pc),
            self.dyld.describe_addr(main_lr),
            self.frame_chain(main_r7),
            if self.threads.main_suspended > 0 { " (suspended)" } else { "" }
        ));
        for t in self.threads.list.iter().filter(|t| t.started && !t.finished) {
            let st = &t.state;
            s.push_str(&format!(
                "[stats] T{} at {} called from {}{}{}
",
                t.id,
                self.dyld.describe_addr(st.regs[15]),
                self.dyld.describe_addr(st.regs[14]),
                self.frame_chain(st.regs[7]),
                if t.suspended > 0 { " (suspended)" } else { "" }
            ));
        }
        for (k, (c, t)) in top.iter().take(12) {
            let name = self.dyld.host_fns.get(*k as usize).map(|e| e.name.as_str()).unwrap_or("?");
            s.push_str(&format!("[stats]   {c:>9} calls {t:>8.3}s {name}
"));
        }
        let mut samples: Vec<(u32, u64)> = self.stats.samples.iter().map(|(k, v)| (*k, *v)).collect();
        samples.sort_by_key(|x| std::cmp::Reverse(x.1));
        let total: u64 = samples.iter().map(|x| x.1).sum();
        for (addr, n) in samples.iter().take(10) {
            s.push_str(&format!("[sample] {:>5.1}% {addr:#010x} {}
", *n as f64 * 100.0 / total.max(1) as f64, self.dyld.describe_addr(*addr)));
        }
        for (addr, n) in self.cpu.profile_top(25) {
            s.push_str(&format!("[profile] {n:>12} insn-bytes {addr:#010x} {}
", self.dyld.describe_addr(addr)));
        }
        libc::write_stderr(s.as_bytes());
    }

    pub fn rewind_host_call(&mut self) {
        let pc = self.cpu.pc();
        self.cpu.set_pc_with_thumb(pc - 4);
        self.restore_entry_args();
    }

    pub(crate) fn restore_entry_args(&mut self) {
        if let Some(args) = self.entry_args.last().copied() {
            for (i, w) in args.iter().enumerate() {
                self.cpu.set_reg(i, *w);
            }
        }
    }

    pub fn dispatch_svc_pub(&mut self, n: u32) {
        self.dispatch_svc(n);
    }

    pub fn call_host_fn_index(&mut self, n: u32) {
        self.dispatch_svc(n);
    }

    pub fn current_fn_name(&self) -> String {
        self.current_host_fn
            .and_then(|n| self.dyld.host_fns.get(n as usize))
            .map(|e| e.name.clone())
            .unwrap_or_default()
    }

    pub fn push_frame(&mut self, s: String) {
        self.host_frames.push(s);
    }

    pub fn pop_frame(&mut self) {
        self.host_frames.pop();
    }

    pub fn guest_backtrace(&self) -> String {
        let mut out = String::new();
        let mut fp = self.cpu.reg(7);
        for _ in 0..24 {
            if fp == 0 || fp & 3 != 0 || !self.mem().is_valid(fp, 8) {
                break;
            }
            let next = self.mem().read_u32(fp);
            let lr = self.mem().read_u32(fp + 4);
            if lr == 0 {
                break;
            }
            out.push_str(&format!("appemulon:   frame {}
", self.dyld.describe_addr(lr)));
            if next <= fp {
                break;
            }
            fp = next;
        }
        out
    }

    pub fn crash(&self, msg: &str) -> ! {
        let st = self.cpu.save();
        let mut report = String::new();
        report.push_str(&format!("guest crash: {msg}\n"));
        for (i, r) in st.regs.iter().enumerate().take(16) {
            report.push_str(&format!("  r{:<2} = {:#010x}", i, r));
            if i % 4 == 3 {
                report.push('\n');
            }
        }
        report.push_str(&format!("  cpsr = {:#010x}\n", st.cpsr));
        let objects: Vec<String> = (0..13)
            .filter(|i| self.objc.refcounts.contains_key(&st.regs[*i]))
            .map(|i| format!("r{i}={}", self.objc.class_name(objc::isa(self, st.regs[i]))))
            .collect();
        if !objects.is_empty() {
            report.push_str(&format!("  objects: {}\n", objects.join(" ")));
        }
        report.push_str(&format!("  pc   in {}\n", self.dyld.describe_addr(st.regs[15])));
        report.push_str(&format!("  lr   in {}\n", self.dyld.describe_addr(st.regs[14])));
        for f in self.host_frames.iter().rev() {
            report.push_str(&format!("  host frame: {f}\n"));
        }
        panic!("{report}");
    }

    pub fn run(mut self) -> ! {
        let mut resume: Option<Box<savestate::Reload>> = None;
        loop {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match resume.take() {
                Some(req) => savestate::resume(&mut self, *req),
                None => self.run_entry(),
            }));
            let payload = match r {
                Ok(()) => libc::exit_process(&mut self, 0),
                Err(p) => p,
            };
            match payload.downcast::<savestate::Reload>() {
                Ok(req) => {
                    self = self.rebuild();
                    resume = Some(req);
                }
                Err(p) => {
                    self.report_end();
                    std::panic::resume_unwind(p)
                }
            }
        }
    }

    fn rebuild(self) -> Machine {
        let (bundle, image, host, phone, options) = {
            let Machine { bundle, dyld, mut fw, options, .. } = self;
            (bundle, dyld.image, fw.uikit.host.take(), fw.uikit.phone.take(), options)
        };
        let mut m = match Machine::new(bundle, image) {
            Ok(m) => m,
            Err(e) => panic!("the emulated machine could not be rebuilt to load a save state: {e}"),
        };
        if host.is_some() {
            m.cpu.set_tick(Some(appemulon_host::Host::keep_alive_period()));
        }
        m.fw.uikit.host = host;
        m.fw.uikit.phone = phone;
        m.options = options;
        m
    }

    pub fn run_entry(&mut self) -> ! {
        let (argv, envp, apple, argc) = self.setup_main_stack();
        for sections in self.dyld.image_sections() {
            objc::run_load_methods(self, &sections);
            for init in dyld::initializers_in(&sections, self.mem()) {
                self.call_guest(init, &[argc, argv, envp, apple]);
            }
        }
        let entry = self.dyld.image.entry_pc as u32;
        for (i, v) in [argc, argv, envp, apple].iter().enumerate() {
            self.cpu.set_reg(i, *v);
        }
        self.cpu.set_reg(14, self.dyld.return_trampoline);
        self.cpu.set_pc_with_thumb(entry);
        self.run_until_return();
        let code = self.cpu.reg(0);
        libc::exit_process(self, code as i32)
    }

    fn setup_main_stack(&mut self) -> (u32, u32, u32, u32) {
        let top = STACK_REGION_END - 0x1000;
        let exec_path = self.fs.guest_executable_path();
        let exec = self.alloc_static_cstr(&exec_path);
        let apple0 = self.alloc_static_cstr(&format!("executable_path={exec_path}"));
        let env_home = self.alloc_static_cstr(&format!("HOME={}", self.fs.guest_home()));
        let env_tmp = self.alloc_static_cstr(&format!("TMPDIR={}/tmp/", self.fs.guest_home()));
        let env_user = self.alloc_static_cstr("USER=mobile");
        let env_path = self.alloc_static_cstr("PATH=/usr/bin:/bin:/usr/sbin:/sbin");
        let words = [1, exec, 0, env_home, env_tmp, env_user, env_path, 0, apple0, 0];
        let sp = (top - words.len() as u32 * 4) & !15;
        for (i, w) in words.iter().enumerate() {
            self.mem_mut().write_u32(sp + i as u32 * 4, *w);
        }
        let argv = sp + 4;
        let envp = sp + 12;
        let apple = sp + 32;
        self.cpu.set_reg(13, sp);
        self.cpu.set_reg(0, 1);
        self.cpu.set_reg(1, argv);
        self.cpu.set_reg(2, envp);
        self.cpu.set_reg(3, apple);
        self.fw.libc.environ = envp;
        crate::libc::stdlib::publish_environ(self);
        (argv, envp, apple, 1)
    }

    pub fn save_cpu(&self) -> CpuState {
        self.cpu.save()
    }
}

pub trait GuestStruct: Sized + Copy {
    const SIZE: u32;
    fn read(mem: &appemulon_cpu::Memory, addr: GuestPtr) -> Self;
    fn write(self, mem: &mut appemulon_cpu::Memory, addr: GuestPtr);
}

pub fn arg<T: GuestArg>(m: &Machine, index: u32) -> T {
    let mut c = ArgCursor::new(m, index);
    T::read(&mut c, m)
}

#[cfg(test)]
mod heap_range_tests {
    use super::{heap_range, HEAP_BASE, HEAP_END};

    #[test]
    fn heap_takes_the_largest_free_gap() {
        assert_eq!(heap_range(&[(0x1000, 0x43f000)]), (HEAP_BASE, HEAP_END));
        assert_eq!(heap_range(&[(0x2eff_0000, 0x2f00_0000)]), (HEAP_BASE, 0x2ef0_0000));
        assert_eq!(heap_range(&[(0x1000, 0x1080_0000)]), (0x1080_0000, HEAP_END));
    }
}
