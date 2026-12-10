mod gl;
mod serial;

pub use serial::{code, file, idle_digest, mapped_file, moment, opt_file, opt_plist_dicts, plist_dicts, plist_values, refuse, regex_bytes, regex_fancy, regex_text, static_keys, time_zone, typed_ext, HostBox};

use crate::{alloc, dyld, frameworks, fs, objc, thread, GuestUnwind, Machine};
use appemulon_cpu::{CpuState, GuestPtr};
use appemulon_host::StateRequest;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAGIC: &[u8; 8] = b"AEMSTATE";
const FORMAT: u32 = 1;
const PAGE: u32 = 0x1000;
const SANDBOX_LIMIT: u64 = 512 << 20;
const SAVE_WAIT: Duration = Duration::from_secs(3);
const MAIN_HOST_FN: &str = "_UIApplicationMain";

#[derive(Serialize, Deserialize)]
struct Core<Fw, Objc, Threads, Files, Fns, Syms> {
    cpu: CpuState,
    heap: alloc::AllocImage,
    host_fns: Fns,
    return_trampoline: GuestPtr,
    symbols: Syms,
    local_symbols: Syms,
    objc: Objc,
    fw: Fw,
    fs: Files,
    threads: Threads,
    elapsed: f64,
    data_bump: GuestPtr,
    stack_extent: GuestPtr,
    current_host_fn: u32,
}

type CoreOwned = Core<frameworks::State, objc::ObjC, thread::Threads, fs::Fs, Vec<dyld::HostFnEntry>, HashMap<String, GuestPtr>>;
type CoreRef<'a> = Core<&'a frameworks::State, &'a objc::ObjC, &'a thread::Threads, &'a fs::Fs, &'a Vec<dyld::HostFnEntry>, &'a HashMap<String, GuestPtr>>;

#[derive(Default)]
pub struct Control {
    pending: Option<(StateRequest, Instant)>,
}

pub struct Reload {
    path: Option<PathBuf>,
    slot: u32,
    notice: Option<String>,
}

struct Header {
    version: String,
    fingerprint: [u8; 32],
    bundle: String,
}

fn fingerprint() -> [u8; 32] {
    static PRINT: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    *PRINT.get_or_init(|| {
        use sha2::Digest;
        let bytes = std::env::current_exe().ok().and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
        let d = sha2::Sha256::digest(&bytes);
        let mut out = [0u8; 32];
        out.copy_from_slice(&d);
        out
    })
}

fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn slot_path(m: &Machine, slot: u32) -> Result<PathBuf, String> {
    let dir = m.options.states_dir.clone().ok_or("save states are not available in this session")?;
    Ok(dir.join(format!("slot{slot}.state")))
}

fn notify(m: &mut Machine, text: &str) {
    crate::libc::write_stderr(format!("[state] {}\n", text.replace('\n', ": ")).as_bytes());
    if let Some(h) = m.fw.uikit.host.as_mut() {
        h.notify(text);
    }
}

fn queue(m: &mut Machine, r: StateRequest) {
    m.state.pending = Some((r, Instant::now()));
}

pub fn poll(m: &mut Machine) {
    if let Some(wall) = m.script_time() {
        if let Some(i) = m.options.state_script.iter().position(|(t, _)| wall >= *t) {
            let (_, r) = m.options.state_script.remove(i);
            queue(m, r);
        }
    }
    if let Some(r) = m.fw.uikit.host.as_mut().and_then(|h| h.take_state_request()) {
        queue(m, r);
    }
    match m.state.pending {
        Some((StateRequest::Load(slot), _)) => {
            m.state.pending = None;
            begin_load(m, slot);
        }
        Some((StateRequest::Save(slot), since)) if since.elapsed() > SAVE_WAIT => {
            m.state.pending = None;
            let why = save_blocker(m).unwrap_or_else(|| "the game did not return to its main loop".to_string());
            notify(m, &format!("Save state {slot} failed\n{why}"));
        }
        _ => {}
    }
}

fn save_blocker(m: &Machine) -> Option<String> {
    if !m.guest_levels.is_empty() || !thread::is_main(m) || !m.threads.nested.is_empty() {
        return Some("the game is inside a nested run loop or a callback".to_string());
    }
    let top = m.current_host_fn.and_then(|n| m.dyld.host_fns.get(n as usize)).map(|e| e.name.as_str());
    if top != Some(MAIN_HOST_FN) {
        return Some("the game is not running its main UIApplicationMain loop".to_string());
    }
    if m.threads.main_suspended > 0 {
        return Some("the main thread is suspended".to_string());
    }
    None
}

pub fn at_safe_point(m: &mut Machine) {
    poll(m);
    let Some((StateRequest::Save(slot), _)) = m.state.pending else {
        return;
    };
    if save_blocker(m).is_some() {
        return;
    }
    m.state.pending = None;
    let started = Instant::now();
    match save(m, slot) {
        Ok((path, size)) => {
            crate::libc::write_stderr(format!("[state] saved slot {slot} to {} ({:.1} MB, {:.2} s)\n", path.display(), size as f64 / 1048576.0, started.elapsed().as_secs_f64()).as_bytes());
            notify(m, &format!("State saved to slot {slot}"));
        }
        Err(e) => notify(m, &format!("Save state {slot} failed\n{e}")),
    }
}

fn image_end(m: &Machine) -> GuestPtr {
    let libraries = m.dyld.libraries.iter().map(|l| l.image.vm_range().1);
    m.dyld.image.segments.iter().map(|s| s.vmaddr + s.vmsize).chain(libraries).map(|e| e.min(crate::TRAMPOLINE_BASE as u64) as u32).max().unwrap_or(PAGE).max(PAGE)
}

fn ranges(image_end: GuestPtr, data_bump: GuestPtr, heap_top: GuestPtr, stack_top: GuestPtr) -> Vec<(GuestPtr, GuestPtr)> {
    let round = |a: GuestPtr| a.div_ceil(PAGE) * PAGE;
    let mut v = vec![(PAGE, round(image_end)), (crate::TRAMPOLINE_BASE, round(data_bump).min(crate::DATA_END)), (crate::HEAP_BASE, round(heap_top).min(crate::HEAP_END))];
    if stack_top > crate::STACK_REGION_BASE {
        v.push((crate::STACK_REGION_BASE, round(stack_top)));
    }
    v.push((crate::STACK_REGION_END - crate::MAIN_STACK_SIZE - PAGE, crate::STACK_REGION_END));
    v.retain(|(a, b)| b > a);
    v
}

fn put_u32(w: &mut impl Write, v: u32) -> std::io::Result<()> {
    w.write_all(&v.to_le_bytes())
}

fn put_u64(w: &mut impl Write, v: u64) -> std::io::Result<()> {
    w.write_all(&v.to_le_bytes())
}

fn put_bytes(w: &mut impl Write, b: &[u8]) -> std::io::Result<()> {
    put_u64(w, b.len() as u64)?;
    w.write_all(b)
}

fn get_u32(r: &mut impl Read) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| format!("the state file is truncated ({e})"))?;
    Ok(u32::from_le_bytes(b))
}

fn get_u64(r: &mut impl Read) -> Result<u64, String> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).map_err(|e| format!("the state file is truncated ({e})"))?;
    Ok(u64::from_le_bytes(b))
}

fn get_bytes(r: &mut impl Read, limit: u64) -> Result<Vec<u8>, String> {
    let n = get_u64(r)?;
    if n > limit {
        return Err("the state file is corrupt".to_string());
    }
    let mut v = vec![0u8; n as usize];
    r.read_exact(&mut v).map_err(|e| format!("the state file is truncated ({e})"))?;
    Ok(v)
}

fn get_string(r: &mut impl Read) -> Result<String, String> {
    String::from_utf8(get_bytes(r, 1 << 16)?).map_err(|_| "the state file is corrupt".to_string())
}

fn sandbox_entries(root: &Path) -> Result<Vec<(String, Option<PathBuf>)>, String> {
    let mut out = Vec::new();
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let rel = p.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                out.push((rel, None));
                stack.push(p);
            } else {
                total += meta.len();
                if total > SANDBOX_LIMIT {
                    return Err(format!("the game's files take more than {} MB", SANDBOX_LIMIT >> 20));
                }
                out.push((rel, Some(p)));
            }
        }
    }
    out.sort();
    Ok(out)
}

fn save(m: &mut Machine, slot: u32) -> Result<(PathBuf, u64), String> {
    let path = slot_path(m, slot)?;
    let dir = path.parent().ok_or("invalid state directory")?.to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    crate::libc::stdio::flush_all(m);
    let gl = match m.fw.uikit.host.as_ref() {
        Some(h) => gl::capture(h, &m.fw.gles.objects, &m.fw.gles.links)?,
        None => gl::GlSnapshot::default(),
    };
    let gl_bytes = serial::encode(&gl)?;
    drop(gl);
    let core = CoreRef {
        cpu: m.cpu.save(),
        heap: m.heap.image(),
        host_fns: &m.dyld.host_fns,
        return_trampoline: m.dyld.return_trampoline,
        symbols: &m.dyld.symbols,
        local_symbols: m.dyld.local_symbols(),
        objc: &m.objc,
        fw: &m.fw,
        fs: &m.fs,
        threads: &m.threads,
        elapsed: m.now_seconds(),
        data_bump: m.data_bump,
        stack_extent: thread::stack_extent(m),
        current_host_fn: m.current_host_fn.unwrap_or(0),
    };
    let core_bytes = serial::with_clock(|| serial::encode(&core))?;
    let entries = sandbox_entries(&m.bundle.sandbox)?;
    let tmp = dir.join(format!("slot{slot}.state.tmp"));
    let result = (|| -> Result<u64, String> {
        let f = std::fs::File::create(&tmp).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        let mut w = BufWriter::with_capacity(1 << 20, f);
        let io = |e: std::io::Error| format!("writing the state failed: {e}");
        w.write_all(MAGIC).map_err(io)?;
        put_u32(&mut w, FORMAT).map_err(io)?;
        put_bytes(&mut w, version().as_bytes()).map_err(io)?;
        w.write_all(&fingerprint()).map_err(io)?;
        put_bytes(&mut w, m.bundle.identifier().as_bytes()).map_err(io)?;
        let mut z = flate2::write::ZlibEncoder::new(w, flate2::Compression::fast());
        put_u32(&mut z, entries.len() as u32).map_err(io)?;
        for (rel, file) in &entries {
            put_bytes(&mut z, rel.as_bytes()).map_err(io)?;
            match file {
                Some(p) => {
                    z.write_all(&[1]).map_err(io)?;
                    let data = std::fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
                    put_bytes(&mut z, &data).map_err(io)?;
                }
                None => z.write_all(&[0]).map_err(io)?,
            }
        }
        put_bytes(&mut z, &core_bytes).map_err(io)?;
        put_bytes(&mut z, &gl_bytes).map_err(io)?;
        let mem = m.mem();
        for (start, end) in ranges(image_end(m), m.data_bump, m.heap.high_water(), thread::stack_extent(m)) {
            let mut a = start;
            while a < end {
                if mem.bytes(a, PAGE).iter().all(|b| *b == 0) {
                    a += PAGE;
                    continue;
                }
                let mut b = a + PAGE;
                while b < end && !mem.bytes(b, PAGE).iter().all(|x| *x == 0) {
                    b += PAGE;
                }
                put_u32(&mut z, a).map_err(io)?;
                put_u32(&mut z, b - a).map_err(io)?;
                z.write_all(mem.bytes(a, b - a)).map_err(io)?;
                a = b;
            }
        }
        put_u32(&mut z, 0).map_err(io)?;
        let w = z.finish().map_err(io)?;
        let f = w.into_inner().map_err(|e| format!("writing the state failed: {e}"))?;
        f.sync_all().map_err(io)?;
        Ok(f.metadata().map(|md| md.len()).unwrap_or(0))
    })();
    match result {
        Ok(size) => {
            std::fs::rename(&tmp, &path).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            Ok((path, size))
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn read_header(r: &mut impl Read) -> Result<Header, String> {
    let mut magic = [0u8; 8];
    r.read_exact(&mut magic).map_err(|_| "the file is not an AppEmulon save state".to_string())?;
    if &magic != MAGIC {
        return Err("the file is not an AppEmulon save state".to_string());
    }
    let format = get_u32(r)?;
    let version = get_string(r)?;
    let mut print = [0u8; 32];
    r.read_exact(&mut print).map_err(|_| "the state file is truncated".to_string())?;
    let bundle = get_string(r)?;
    if format != FORMAT {
        return Err(format!("it was made by AppEmulon {version} with state format {format}, this AppEmulon reads format {FORMAT}"));
    }
    Ok(Header { version, fingerprint: print, bundle })
}

fn check_header(m: &Machine, h: &Header) -> Result<(), String> {
    if h.bundle != m.bundle.identifier() {
        return Err(format!("it belongs to {}", h.bundle));
    }
    if h.version != version() || h.fingerprint != fingerprint() {
        return Err(format!("it was made by a different AppEmulon build ({}), states only load in the build that saved them", h.version));
    }
    Ok(())
}

fn begin_load(m: &mut Machine, slot: u32) {
    let checked = slot_path(m, slot).and_then(|p| {
        let f = std::fs::File::open(&p).map_err(|_| format!("slot {slot} is empty"))?;
        let h = read_header(&mut BufReader::new(f))?;
        check_header(m, &h)?;
        Ok(p)
    });
    match checked {
        Ok(path) => {
            crate::libc::stdio::flush_all(m);
            std::panic::resume_unwind(Box::new(Reload { path: Some(path), slot, notice: None }))
        }
        Err(e) => notify(m, &format!("Load state {slot} failed\n{e}")),
    }
}

pub fn is_reload(p: &(dyn std::any::Any + Send)) -> bool {
    p.is::<Reload>()
}

fn restore_sandbox(root: &Path, r: &mut impl Read) -> Result<(), String> {
    let n = get_u32(r)?;
    if root.exists() {
        std::fs::remove_dir_all(root).map_err(|e| format!("cannot clear {}: {e}", root.display()))?;
    }
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    for _ in 0..n {
        let rel = String::from_utf8(get_bytes(r, 1 << 16)?).map_err(|_| "the state file is corrupt".to_string())?;
        if rel.split('/').any(|c| c == ".." || c.is_empty()) {
            return Err("the state file is corrupt".to_string());
        }
        let p = root.join(&rel);
        let mut kind = [0u8; 1];
        r.read_exact(&mut kind).map_err(|_| "the state file is truncated".to_string())?;
        if kind[0] == 0 {
            std::fs::create_dir_all(&p).map_err(|e| format!("cannot create {}: {e}", p.display()))?;
        } else {
            let data = get_bytes(r, SANDBOX_LIMIT)?;
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&p, data).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
        }
    }
    for sub in ["Documents", "Library/Caches", "Library/Preferences", "tmp"] {
        let _ = std::fs::create_dir_all(root.join(sub));
    }
    Ok(())
}

fn load_into(m: &mut Machine, path: &Path) -> Result<(), String> {
    let f = std::fs::File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut r = BufReader::with_capacity(1 << 20, f);
    let h = read_header(&mut r)?;
    check_header(m, &h)?;
    let mut z = flate2::read::ZlibDecoder::new(r);
    restore_sandbox(&m.bundle.sandbox, &mut z)?;
    let core_bytes = get_bytes(&mut z, 1 << 34)?;
    let core: CoreOwned = serial::with_clock(|| serial::decode(&core_bytes))?;
    drop(core_bytes);
    let gl_bytes = get_bytes(&mut z, 1 << 34)?;
    let snap: gl::GlSnapshot = serial::decode(&gl_bytes)?;
    drop(gl_bytes);
    m.cpu.set_shared_pages(&[]).map_err(|e| format!("the shared pages could not be reset: {e}"))?;
    let fresh = ranges(image_end(m), m.data_bump, m.heap.high_water(), thread::stack_extent(m));
    let saved = ranges(image_end(m), core.data_bump, core.heap.high_water(), core.stack_extent);
    for (a, b) in fresh.iter().chain(saved.iter()) {
        m.mem_mut().fill(*a, 0, b - a);
    }
    loop {
        let addr = get_u32(&mut z)?;
        if addr == 0 {
            break;
        }
        let len = get_u32(&mut z)?;
        if !saved.iter().any(|(a, b)| addr >= *a && addr.checked_add(len).is_some_and(|e| e <= *b)) {
            return Err("the state file is corrupt".to_string());
        }
        z.read_exact(&mut m.mem_mut().bytes_mut(addr, len)).map_err(|e| format!("the state file is truncated ({e})"))?;
    }
    let Core { cpu, heap, host_fns, return_trampoline, symbols, local_symbols, objc, fw, fs, threads, elapsed, data_bump, stack_extent: _, current_host_fn } = core;
    m.heap = alloc::Allocator::from_image(heap, m.cpu.mem_mut());
    m.dyld.host_fns = host_fns;
    m.dyld.return_trampoline = return_trampoline;
    m.dyld.symbols = symbols;
    m.dyld.set_local_symbols(local_symbols);
    m.objc = objc;
    let host = m.fw.uikit.host.take();
    let phone = m.fw.uikit.phone.take();
    m.fw = fw;
    m.fw.uikit.host = host;
    m.fw.uikit.phone = phone;
    m.fs = fs;
    m.threads = threads;
    crate::clock::set_now(elapsed.max(0.0));
    m.data_bump = data_bump;
    m.current_host_fn = Some(current_host_fn);
    m.guest_levels.clear();
    m.last_preempt = Instant::now();
    if let Some(h) = m.fw.uikit.host.as_mut() {
        h.reset_gl()?;
    }
    if let Some(h) = m.fw.uikit.host.as_ref() {
        gl::restore(h, &snap)?;
    }
    drop(snap);
    let shared = m.fw.libc.mach.shared.clone();
    m.cpu.set_shared_pages(&shared).map_err(|e| format!("the shared pages could not be restored: {e}"))?;
    for (s, e, p) in m.fw.libc.mach.applied.clone() {
        if !m.cpu.protect(s, e - s, p) {
            return Err(format!("the page protection of {s:#x}..{e:#x} could not be restored"));
        }
    }
    if let Some(mx) = m.fw.audio.mixer.as_mut() {
        mx.reopen();
    }
    crate::frameworks::sqlite::after_load(m)?;
    m.fw.uikit.overlay.dirty = true;
    m.cpu.restore(&cpu);
    if !m.fw.libc.pthread.keys.is_empty() {
        crate::libc::pthread::install_thread_register(m, 0);
    }
    Ok(())
}

pub fn resume(m: &mut Machine, req: Reload) -> ! {
    let Some(path) = req.path else {
        if let Some(n) = req.notice {
            notify(m, &n);
        }
        m.run_entry()
    };
    let started = Instant::now();
    if let Err(e) = load_into(m, &path) {
        std::panic::resume_unwind(Box::new(Reload { path: None, slot: req.slot, notice: Some(format!("Load state {} failed, the game restarted\n{e}", req.slot)) }));
    }
    crate::libc::write_stderr(format!("[state] loaded slot {} from {} ({:.2} s)\n", req.slot, path.display(), started.elapsed().as_secs_f64()).as_bytes());
    notify(m, &format!("State {} loaded", req.slot));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| loop {
        crate::foundation::runloop::run_until(m, f64::INFINITY);
    }));
    let payload = match r {
        Ok(()) => crate::libc::exit_process(m, 0),
        Err(p) => p,
    };
    if payload.downcast_ref::<GuestUnwind>().is_none() {
        std::panic::resume_unwind(payload);
    }
    m.guest_levels.clear();
    m.current_host_fn = None;
    m.run_until_return();
    let code = m.cpu.reg(0);
    crate::libc::exit_process(m, code as i32)
}
