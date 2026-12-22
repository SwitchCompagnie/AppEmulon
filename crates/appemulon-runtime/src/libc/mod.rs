pub mod blocks;
pub mod ctype;
pub mod dispatch;
pub mod dispatch_data;
pub mod pthread;
pub mod math;
pub mod posix;
pub mod printf;
pub mod stdio;
pub mod stdlib;
pub mod loopback;
pub mod regex;
pub mod icu_regex;
pub mod uregex;
pub mod sync;
pub mod string;
pub mod system;
pub mod time;
pub mod softfloat;
pub mod fenv;
pub mod compilerrt;
pub mod crypt;
pub mod dir;
pub mod dl;
pub mod fsinfo;
pub mod getopt;
pub mod hash;
pub mod iconv;
pub mod inet;
pub mod langinfo;
pub mod libgen;
pub mod passwd;
pub mod sem;
pub mod socket;
pub mod kqueue;
pub mod uuid;
pub mod wchar;
pub mod asl;
pub mod notify;
pub mod mach;
pub mod fast;
pub mod signals;
pub mod rwlock;

use crate::frameworks::DataFn;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

pub use stdio::write_stderr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Caught {
    pub block: GuestPtr,
    pub count: u32,
    pub rethrown: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(default)]
    pub crypt_buf: GuestPtr,
    pub regex: regex::State,
    pub uregex: uregex::State,
    pub block_imps: std::collections::HashMap<GuestPtr, GuestPtr>,
    pub environ: GuestPtr,
    #[serde(default)]
    pub environ_cell: GuestPtr,
    pub errno_ptr: GuestPtr,
    pub sjlj_cell: GuestPtr,
    #[serde(with = "crate::savestate::static_keys")]
    pub native_routines: std::collections::HashMap<&'static str, GuestPtr>,
    pub self_cell: GuestPtr,
    pub caught: Vec<Caught>,
    pub sync: sync::State,
    pub extra2: dir::State,
    pub extra3: dl::State,
    pub signals: signals::State,
    #[serde(default)]
    pub kqueues: kqueue::State,
    #[serde(default)]
    pub rwlock: rwlock::State,
    pub posix2: passwd::State,
    pub asl: asl::State,
    #[serde(default)]
    pub notify: notify::State,
    pub mach: mach::State,
    pub fast: fast::State,
    pub extra_tmp_counter: u32,
    pub extra_tmp_buf: GuestPtr,
    pub xattrs: HashMap<(String, String), Vec<u8>>,
    pub ifaddrs: HashMap<GuestPtr, Vec<GuestPtr>>,
    pub unwinding: GuestPtr,
    pub last_exception: String,
    pub default_zone: GuestPtr,
    pub zones: HashMap<GuestPtr, std::collections::HashSet<GuestPtr>>,
    pub keymgr: HashMap<u32, (GuestPtr, Option<u32>)>,
    pub atexit: Vec<(GuestPtr, GuestPtr)>,
    pub files: HashMap<GuestPtr, stdio::GuestFile>,
    pub file_pool: Vec<GuestPtr>,
    pub fds: HashMap<i32, posix::Fd>,
    #[serde(default)]
    pub fd_paths: HashMap<i32, std::path::PathBuf>,
    #[serde(default)]
    pub fd_guest_paths: HashMap<i32, String>,
    pub pipes: HashMap<u32, posix::PipeBuf>,
    pub next_pipe: u32,
    pub next_fd: i32,
    pub stdin_file: GuestPtr,
    pub stdout_file: GuestPtr,
    pub stderr_file: GuestPtr,
    pub stdio_ptrs: GuestPtr,
    pub rand_cell: GuestPtr,
    pub arc4_state: u64,
    pub env: HashMap<String, GuestPtr>,
    pub static_tm: GuestPtr,
    pub strtok_save: GuestPtr,
    pub basename_buf: GuestPtr,
    pub dirname_buf: GuestPtr,
    pub file_locks: std::collections::HashMap<GuestPtr, (u32, u32)>,
    pub progname: GuestPtr,
    pub strerror_buf: GuestPtr,
    pub asctime_buf: GuestPtr,
    pub cvt_buf: GuestPtr,
    pub localeconv: GuestPtr,
    #[serde(default)]
    pub thread_locales: HashMap<u32, GuestPtr>,
    pub rune_locale: GuestPtr,
    pub hostent: GuestPtr,
    pub res_state: GuestPtr,
    pub h_errno: i32,
    #[serde(default)]
    pub h_errno_cell: GuestPtr,
    #[serde(default)]
    pub umask: Option<u32>,
    #[serde(default)]
    pub getopt: getopt::State,
    pub dispatch: dispatch::DispatchState,
    pub pthread: pthread::PthreadState,
    pub system: system::State,
}

pub fn user_path(m: &mut Machine, p: GuestPtr) -> Option<String> {
    if !m.mem().is_valid(p, 1) {
        set_errno(m, 14);
        return None;
    }
    Some(m.mem().cstr(p))
}

pub fn set_errno(m: &mut Machine, e: i32) {
    let p = errno_ptr(m);
    m.mem_mut().write_u32(p, e as u32);
}

pub fn errno(m: &mut Machine) -> i32 {
    let p = errno_ptr(m);
    m.mem().read_i32(p)
}

pub fn errno_ptr(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.errno_ptr == 0 {
        m.fw.libc.errno_ptr = m.alloc_static(4);
    }
    m.fw.libc.errno_ptr
}

fn error_fn(m: &mut Machine) {
    let p = errno_ptr(m);
    m.ret_u32(p);
}

pub fn exit_process(m: &mut Machine, code: i32) -> ! {
    while let Some((f, arg)) = m.fw.libc.atexit.pop() {
        m.call_guest(f, &[arg]);
    }
    end_process(m, code)
}

pub fn end_process(m: &mut Machine, code: i32) -> ! {
    stdio::flush_all(m);
    m.report_end();
    std::process::exit(code)
}

fn exit_fn(m: &mut Machine) {
    let (code,): (i32,) = m.args();
    if code != 0 {
        let caller = m.dyld.describe_addr(m.cpu.lr());
        write_stderr(format!("appemulon: the app called exit({code}) from {caller}\n").as_bytes());
    }
    exit_process(m, code);
}

fn abort_fn(m: &mut Machine) {
    if m.fw.libc.last_exception.is_empty() {
        m.crash("abort() called");
    }
    let e = m.fw.libc.last_exception.clone();
    m.crash(&format!("abort() called (last Objective-C exception raised: {e})"));
}

fn assert_rtn(m: &mut Machine) {
    let (func, file, line, expr): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let func = if func == 0 { String::new() } else { m.mem().cstr(func) };
    let file = m.mem().cstr(file);
    let expr = m.mem().cstr(expr);
    m.crash(&format!(
        "Assertion failed: ({expr}), function {func}, file {file}, line {line}."
    ));
}

fn stack_chk_fail(m: &mut Machine) {
    m.crash("stack buffer overflow detected (__stack_chk_fail)");
}

fn cxa_atexit(m: &mut Machine) {
    let (f, arg, _dso): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.fw.libc.atexit.push((f, arg));
    m.ret_i32(0);
}

pub fn sjlj_cell(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.sjlj_cell == 0 {
        let c = m.alloc_static(4);
        m.mem_mut().write_u32(c, 0);
        m.fw.libc.sjlj_cell = c;
    }
    m.fw.libc.sjlj_cell
}

pub fn rand_cell(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.rand_cell == 0 {
        let c = m.alloc_static(4);
        m.mem_mut().write_u32(c, 0);
        m.fw.libc.rand_cell = c;
    }
    m.fw.libc.rand_cell
}

pub fn set_rand_seed(m: &mut Machine, seed: u32) {
    let c = rand_cell(m);
    m.mem_mut().write_u32(c, seed);
}

pub const RAND: [u32; 10] = [0xE59FC020, 0xE59C0000, 0xE3500000, 0x03A00001, 0xE59F1014, 0xE3032039, 0xE0202190, 0xE58C0000, 0xE1A000A0, 0xE12FFF1E];

fn native_rand(m: &mut Machine) -> GuestPtr {
    if let Some(p) = m.fw.libc.native_routines.get("rand") {
        return *p;
    }
    let cell = rand_cell(m);
    let p = m.alloc_code(RAND.len() as u32 * 4 + 8);
    for (i, w) in RAND.iter().chain([cell, 1103515245].iter()).enumerate() {
        m.mem_mut().write_u32(p + i as u32 * 4, *w);
    }
    m.fw.libc.native_routines.insert("rand", p);
    p
}

pub fn sjlj_head(m: &mut Machine) -> GuestPtr {
    let c = sjlj_cell(m);
    m.mem().read_u32(c)
}

pub fn set_sjlj_head(m: &mut Machine, v: GuestPtr) {
    let c = sjlj_cell(m);
    m.mem_mut().write_u32(c, v);
}

pub fn self_cell(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.self_cell == 0 {
        let c = m.alloc_static(4);
        let tid = crate::thread::current_id(m);
        let h = pthread::handle_for(m, tid);
        m.mem_mut().write_u32(c, h);
        m.fw.libc.self_cell = c;
    }
    m.fw.libc.self_cell
}

pub fn thumb_code(m: &mut Machine, halfwords: &[u16]) -> GuestPtr {
    let code = m.alloc_code(halfwords.len() as u32 * 2 + 4);
    for (i, h) in halfwords.iter().enumerate() {
        m.mem_mut().write_u16(code + i as u32 * 2, *h);
    }
    code | 1
}

fn thumb_routine(m: &mut Machine, halfwords: &[u16], literal: u32) -> GuestPtr {
    let mut words = halfwords.to_vec();
    if !words.len().is_multiple_of(2) {
        words.push(0xbf00);
    }
    words.push(literal as u16);
    words.push((literal >> 16) as u16);
    thumb_code(m, &words)
}

fn native_sjlj_register(m: &mut Machine) -> GuestPtr {
    let cell = sjlj_cell(m);
    thumb_routine(m, &[0x4902, 0x680a, 0x6002, 0x6008, 0x4770], cell)
}

fn native_sjlj_unregister(m: &mut Machine) -> GuestPtr {
    let cell = sjlj_cell(m);
    thumb_routine(m, &[0x6801, 0x4a01, 0x6011, 0x4770], cell)
}

fn native_pthread_self(m: &mut Machine) -> GuestPtr {
    let cell = self_cell(m);
    thumb_routine(m, &[0x4801, 0x6800, 0x4770], cell)
}

fn sjlj_resume(m: &mut Machine) {
    let (block,): (GuestPtr,) = m.args();
    crate::objc::unwind_exception(m, block);
}

const JMP_MASK: u32 = 104;
const JMP_SAVED: u32 = 108;

fn save_jmp(m: &mut Machine, buf: GuestPtr, save_mask: bool) {
    for i in 4..12 {
        let v = m.cpu.reg(i);
        m.mem_mut().write_u32(buf + (i as u32 - 4) * 4, v);
    }
    let sp = m.cpu.sp();
    let lr = m.cpu.lr();
    m.mem_mut().write_u32(buf + 32, sp);
    m.mem_mut().write_u32(buf + 36, lr);
    for i in 0..8u32 {
        let d = m.cpu.d_reg(8 + i as usize);
        m.mem_mut().write_u64(buf + 40 + i * 8, d);
    }
    let mask = signals::sig_mask(m);
    m.mem_mut().write_u32(buf + JMP_MASK, mask);
    m.mem_mut().write_u32(buf + JMP_SAVED, save_mask as u32);
    m.ret_i32(0);
}

fn setjmp_fn(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    save_jmp(m, buf, true);
}

fn underscore_setjmp(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    save_jmp(m, buf, false);
}

fn sigsetjmp(m: &mut Machine) {
    let (buf, save): (GuestPtr, i32) = m.args();
    save_jmp(m, buf, save != 0);
}

fn jump(m: &mut Machine, buf: GuestPtr, val: i32, restore_mask: bool) {
    if restore_mask && m.mem().read_u32(buf + JMP_SAVED) == 1 {
        let mask = m.mem().read_u32(buf + JMP_MASK);
        signals::set_sig_mask(m, mask);
    }
    let mut st = m.cpu.save();
    for (i, r) in st.regs.iter_mut().enumerate().take(12).skip(4) {
        *r = m.mem().read_u32(buf + (i as u32 - 4) * 4);
    }
    st.regs[13] = m.mem().read_u32(buf + 32);
    st.regs[14] = m.mem().read_u32(buf + 36);
    for i in 0..8u32 {
        st.d[8 + i as usize] = m.mem().read_u64(buf + 40 + i * 8);
    }
    st.regs[0] = if val == 0 { 1 } else { val as u32 };
    m.cpu.restore(&st);
    let sp = st.regs[13];
    let tid = crate::thread::current_id(m);
    m.fw.libc.extra2.signal_frames.retain(|&(t, f)| t != tid || f > sp);
    if m.guest_levels.last().is_some_and(|outer| sp >= *outer) {
        std::panic::resume_unwind(Box::new(crate::GuestUnwind { sp }));
    }
}

fn longjmp_fn(m: &mut Machine) {
    let (buf, val): (GuestPtr, i32) = m.args();
    jump(m, buf, val, true);
}

fn underscore_longjmp(m: &mut Machine) {
    let (buf, val): (GuestPtr, i32) = m.args();
    jump(m, buf, val, false);
}

fn dyld_register_func_for_remove_image(m: &mut Machine) {
    let (_callback,): (GuestPtr,) = m.args();
}

fn dyld_register_func_for_add_image(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    for (header, slide, _) in crate::dyld::image_headers(m) {
        m.call_guest(f, &[header, slide]);
    }
}

fn localeconv(m: &mut Machine) {
    if m.fw.libc.localeconv == 0 {
        let p = m.alloc_static(56);
        let dot = m.alloc_static_cstr(".");
        let empty = m.alloc_static_cstr("");
        for i in 0..10u32 {
            m.mem_mut().write_u32(p + i * 4, if i == 0 { dot } else { empty });
        }
        for i in 0..14u32 {
            m.mem_mut().write_u8(p + 40 + i, 127);
        }
        m.fw.libc.localeconv = p;
    }
    let r = m.fw.libc.localeconv;
    m.ret_u32(r);
}

fn setlocale(m: &mut Machine) {
    let (_cat, locale): (i32, GuestPtr) = m.args();
    let name = if locale == 0 { "C".to_string() } else { m.mem().cstr(locale) };
    let ok = name.is_empty() || name == "C" || name == "POSIX";
    let r = if ok { m.alloc_static_cstr("C") } else { 0 };
    m.ret_u32(r);
}

fn newlocale(m: &mut Machine) {
    let (_mask, locale, base): (i32, GuestPtr, GuestPtr) = m.args();
    let name = if locale == 0 { None } else { Some(m.mem().cstr(locale)) };
    match name.as_deref() {
        Some("" | "C" | "POSIX") => {
            let r = if base != 0 && base != LC_GLOBAL_LOCALE { base } else { m.heap.alloc(16) };
            m.ret_u32(r);
        }
        Some(_) => {
            set_errno(m, 2);
            m.ret_u32(0);
        }
        None => {
            set_errno(m, 22);
            m.ret_u32(0);
        }
    }
}

fn freelocale(m: &mut Machine) {
    let (loc,): (GuestPtr,) = m.args();
    if loc != 0 && loc != LC_GLOBAL_LOCALE && m.heap.is_live(loc) {
        m.heap.free(loc);
    }
    m.ret_i32(0);
}

const LC_GLOBAL_LOCALE: GuestPtr = u32::MAX;

fn uselocale(m: &mut Machine) {
    let (loc,): (GuestPtr,) = m.args();
    let tid = crate::thread::current_id(m);
    let previous = m.fw.libc.thread_locales.get(&tid).copied().unwrap_or(LC_GLOBAL_LOCALE);
    match loc {
        0 => {}
        LC_GLOBAL_LOCALE => {
            m.fw.libc.thread_locales.remove(&tid);
        }
        _ => {
            m.fw.libc.thread_locales.insert(tid, loc);
        }
    }
    m.ret_u32(previous);
}

fn stack_chk_guard(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, 0x2f8a_51c3);
    p
}

fn stderrp(m: &mut Machine) -> GuestPtr {
    stdio::ensure_std_files(m);
    m.fw.libc.stdio_ptrs + 8
}

fn stdoutp(m: &mut Machine) -> GuestPtr {
    stdio::ensure_std_files(m);
    m.fw.libc.stdio_ptrs + 4
}

fn stdinp(m: &mut Machine) -> GuestPtr {
    stdio::ensure_std_files(m);
    m.fw.libc.stdio_ptrs
}

fn default_rune_locale(m: &mut Machine) -> GuestPtr {
    ctype::rune_locale(m)
}

pub fn parse_float_prefix(s: &[u8]) -> (f64, usize) {
    let mut i = 0;
    while i < s.len() && s[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        i += 1;
    }
    let lower: Vec<u8> = s[i..s.len().min(i + 8)].iter().map(|c| c.to_ascii_lowercase()).collect();
    if lower.starts_with(b"inf") {
        let n = if lower.starts_with(b"infinity") { 8 } else { 3 };
        let neg = s[start] == b'-';
        return (if neg { f64::NEG_INFINITY } else { f64::INFINITY }, i + n);
    }
    if lower.starts_with(b"nan") {
        return (f64::NAN, i + 3);
    }
    if lower.starts_with(b"0x") {
        let mut j = i + 2;
        let mut mant: f64 = 0.0;
        let mut any = false;
        while j < s.len() && (s[j] as char).is_ascii_hexdigit() {
            mant = mant * 16.0 + (s[j] as char).to_digit(16).unwrap_or(0) as f64;
            j += 1;
            any = true;
        }
        let mut scale = 0i32;
        if j < s.len() && s[j] == b'.' {
            j += 1;
            while j < s.len() && (s[j] as char).is_ascii_hexdigit() {
                mant = mant * 16.0 + (s[j] as char).to_digit(16).unwrap_or(0) as f64;
                scale -= 4;
                j += 1;
                any = true;
            }
        }
        if !any {
            return (0.0, 0);
        }
        if j < s.len() && (s[j] == b'p' || s[j] == b'P') {
            let mut k = j + 1;
            let mut neg = false;
            if k < s.len() && (s[k] == b'+' || s[k] == b'-') {
                neg = s[k] == b'-';
                k += 1;
            }
            let es = k;
            let mut e = 0i32;
            while k < s.len() && s[k].is_ascii_digit() {
                e = e.saturating_mul(10).saturating_add((s[k] - b'0') as i32);
                k += 1;
            }
            if k > es {
                scale += if neg { -e } else { e };
                j = k;
            }
        }
        let v = mant * 2f64.powi(scale);
        return (if s[start] == b'-' { -v } else { v }, j);
    }
    let digits_start = i;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    if i < s.len() && s[i] == b'.' {
        i += 1;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i == digits_start || (i == digits_start + 1 && s[digits_start] == b'.') {
        return (0.0, 0);
    }
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        let mut j = i + 1;
        if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
            j += 1;
        }
        let es = j;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > es {
            i = j;
        }
    }
    let text = std::str::from_utf8(&s[start..i]).unwrap_or("0");
    (text.parse::<f64>().unwrap_or(0.0), i)
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("___error", error_fn),
    ("_exit", exit_fn),
    ("__exit", exit_fn),
    ("_abort", abort_fn),
    ("___assert_rtn", assert_rtn),
    ("___stack_chk_fail", stack_chk_fail),
    ("___cxa_atexit", cxa_atexit),
    ("__Unwind_SjLj_Resume", sjlj_resume),
    ("__Unwind_SjLj_Resume_or_Rethrow", sjlj_resume),
    ("_setjmp", setjmp_fn),
    ("__setjmp", underscore_setjmp),
    ("_longjmp", longjmp_fn),
    ("_sigsetjmp", sigsetjmp),
    ("_siglongjmp", longjmp_fn),
    ("__longjmp", underscore_longjmp),
    ("__dyld_register_func_for_add_image", dyld_register_func_for_add_image),
    ("__dyld_register_func_for_remove_image", dyld_register_func_for_remove_image),
    ("_localeconv", localeconv),
    ("_setlocale", setlocale),
    ("_newlocale", newlocale),
    ("_freelocale", freelocale),
    ("_uselocale", uselocale),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("__Unwind_SjLj_Register", native_sjlj_register),
    ("__Unwind_SjLj_Unregister", native_sjlj_unregister),
    ("_pthread_self", native_pthread_self),
    ("_rand", native_rand),
    ("_random", native_rand),
    ("___stack_chk_guard", stack_chk_guard),
    ("___stderrp", stderrp),
    ("___stdoutp", stdoutp),
    ("___stdinp", stdinp),
    ("_environ", stdlib::environ_cell),
    ("_h_errno", posix::h_errno_cell),
    ("_optarg", getopt::optarg_cell),
    ("_optind", getopt::optind_cell),
    ("_opterr", getopt::opterr_cell),
    ("_optopt", getopt::optopt_cell),
    ("_optreset", getopt::optreset_cell),
    ("__DefaultRuneLocale", default_rune_locale),
];

#[cfg(test)]
mod tests {
    #[test]
    fn uselocale_swaps_the_thread_locale_and_reports_the_previous_one() {
        let mut b = crate::testbench::Bench::new();
        let c = b.cstr("C");
        let loc = b.call_u32("_newlocale", &[0x3f, c, 0]);
        assert_ne!(loc, 0);
        assert_eq!(b.call_u32("_uselocale", &[0]), u32::MAX);
        assert_eq!(b.call_u32("_uselocale", &[loc]), u32::MAX);
        assert_eq!(b.call_u32("_uselocale", &[0]), loc);
        assert_eq!(b.call_u32("_uselocale", &[u32::MAX]), loc);
        assert_eq!(b.call_u32("_uselocale", &[0]), u32::MAX);
        assert_eq!(b.call_u32("_freelocale", &[loc]), 0);
    }
}
