use crate::compat::catalog::{self, Game};
use crate::compat::compare::{load_png, Image};
use crate::compat::observe::{self, Look, RunLog};
use crate::compat::scan::{Child, NEUTRAL_TAPS};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SAMPLES: usize = 8;
const KEPT: [usize; 3] = [1, 4, 7];
const RECENT_CALLS: usize = 30;
const START_ALLOWANCE: Duration = Duration::from_secs(120);

#[derive(clap::Args, Debug)]
#[command(about = "Run a game once and print what went wrong (exit code: 0 content on screen, 1 crash or load failure, 2 blank or frozen screen, 3 diagnose error)")]
pub struct Args {
    pub game: String,
    #[arg(long, default_value_t = 60.0)]
    pub seconds: f64,
    #[arg(long)]
    pub real_time: bool,
    #[arg(long)]
    pub out: Option<PathBuf>,
    #[arg(long, default_value = "compat/games.toml")]
    pub games: PathBuf,
    #[arg(long)]
    pub ipa_dir: Option<PathBuf>,
    #[arg(long)]
    pub trace: bool,
    #[arg(long = "tap")]
    pub taps: Vec<String>,
    #[arg(long)]
    pub cpu: Option<crate::CpuBackend>,
}

struct Target {
    name: String,
    ipa: PathBuf,
    taps: Vec<String>,
}

fn find_game(a: &Args) -> Result<Target, String> {
    let path = PathBuf::from(&a.game);
    if path.is_file() {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        return Ok(Target { name, ipa: path, taps: Vec::new() });
    }
    let games = catalog::load(&a.games)?;
    let want = a.game.to_lowercase();
    let pick = |f: &dyn Fn(&Game) -> bool| games.iter().filter(|g| !g.ipa.is_empty()).find(|g| f(g)).cloned();
    let game = pick(&|g| g.name.to_lowercase() == want || g.bundle_id.to_lowercase() == want || g.ipa.to_lowercase() == want)
        .or_else(|| pick(&|g| g.name.to_lowercase().contains(&want)))
        .ok_or_else(|| format!("{} is neither an IPA file nor a game listed in {}", a.game, a.games.display()))?;
    let dir = a.ipa_dir.clone().or_else(crate::compat::default_ipa_dir).ok_or("no --ipa-dir given and no home directory found")?;
    let ipa = dir.join(&game.ipa);
    if !ipa.is_file() {
        return Err(format!("{} not found (use --ipa-dir)", ipa.display()));
    }
    Ok(Target { name: game.name, ipa, taps: game.taps })
}

fn prepare(dir: &Path) -> Result<(), String> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| format!("cannot clear {}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))
}

fn crash_block(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = text.lines().skip_while(|l| !l.contains("guest crash:") && !l.starts_with("appemulon: "));
    if let Some(first) = lines.next() {
        out.push(first.trim_end().to_string());
        for l in lines {
            if l.starts_with("  ") || l.starts_with("appemulon:   ") {
                out.push(l.trim_end().to_string());
            } else {
                break;
            }
        }
    }
    out
}

fn look_name(l: Look) -> &'static str {
    match l {
        Look::Content => "content",
        Look::Black => "black",
        Look::White => "white",
        Look::Uniform => "uniform",
    }
}

pub fn main(a: Args) -> ExitCode {
    match run(a) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(3)
        }
    }
}

fn run(a: Args) -> Result<u8, String> {
    crate::select_cpu(a.cpu);
    let target = find_game(&a)?;
    let slug = catalog::slug(&target.name);
    let out = a.out.clone().unwrap_or_else(|| std::env::temp_dir().join("appemulon-diagnose").join(&slug));
    prepare(&out)?;
    let work = out.join("work");
    let samples = out.join("samples");
    std::fs::create_dir_all(&samples).map_err(|e| format!("cannot create {}: {e}", samples.display()))?;
    let seconds = a.seconds.max(2.0);
    let times: Vec<f64> = (1..=SAMPLES).map(|k| ((seconds * k as f64 / SAMPLES as f64).min(seconds - 0.5) * 10.0).round() / 10.0).collect();
    let shots: Vec<PathBuf> = (0..SAMPLES).map(|k| samples.join(format!("{k}.png"))).collect();
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate the emulator executable: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("run").arg(&target.ipa).arg("--work").arg(&work).arg("--stats").args(["--timezone", "UTC"]);
    cmd.arg("--exit-after").arg(format!("{seconds}")).arg("--recent-calls").arg(RECENT_CALLS.to_string());
    if !a.real_time {
        cmd.arg("--turbo");
    }
    if a.trace {
        cmd.arg("--trace");
    }
    for (t, p) in times.iter().zip(&shots) {
        cmd.arg("--shot").arg(format!("{t}:{}", p.display()));
    }
    for t in a.taps.iter().chain(&target.taps) {
        cmd.arg(format!("--tap={t}"));
    }
    if a.taps.is_empty() && target.taps.is_empty() {
        for p in NEUTRAL_TAPS {
            cmd.arg("--center-tap").arg(format!("{:.1}", seconds * p));
        }
    }
    let log_path = out.join("log.txt");
    let runlog = Arc::new(Mutex::new(RunLog::default()));
    let text = Arc::new(Mutex::new(String::new()));
    let started = Instant::now();
    let mut child = Child::spawn(cmd, &log_path, Some(runlog.clone()), Some(text.clone()))?;
    let hard = Duration::from_secs_f64(seconds) + START_ALLOWANCE;
    let mut status = None;
    while started.elapsed() < hard {
        match child.child.try_wait() {
            Ok(Some(st)) => {
                status = Some(st);
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
    let status = child.finish(status);
    let real = started.elapsed().as_secs_f64();
    let _ = std::fs::remove_dir_all(&work);
    let log = std::mem::take(&mut *runlog.lock().unwrap_or_else(|p| p.into_inner()));
    let text = std::mem::take(&mut *text.lock().unwrap_or_else(|p| p.into_inner()));
    let stopped = text.lines().any(|l| l.starts_with("[diag] stopped after"));
    let emulated = log.end_t.unwrap_or(log.last_t);

    let mut images: Vec<(f64, Option<Image>)> = Vec::new();
    for (t, p) in times.iter().zip(&shots) {
        images.push((*t, load_png(p).ok()));
    }
    let mut kept = Vec::new();
    for (n, k) in KEPT.iter().enumerate() {
        let dest = out.join(format!("shot-{}.png", n + 1));
        if std::fs::copy(&shots[*k], &dest).is_ok() {
            kept.push(dest);
        }
    }
    let _ = std::fs::remove_dir_all(&samples);

    let mode = if a.real_time { "real time" } else { "turbo" };
    println!("diagnose: {} ({})", target.name, target.ipa.display());
    println!("run: {mode}, {emulated:.1} s emulated in {real:.1} s real ({:.1}x)", emulated / real.max(0.001));
    let load_failed = text.lines().any(|l| l.starts_with("error: "));
    let load_error = observe::parse_check(&text, !load_failed).0;
    let crash = if load_failed { Vec::new() } else { crash_block(&text) };
    let outcome = if let Some(e) = &load_error {
        format!("failed to load: {e:?}")
    } else if stopped || status.is_none() {
        format!("survived {seconds:.0} s")
    } else if let Some(st) = status.filter(|s| s.success()) {
        format!("the app exited by itself (code {}) at {emulated:.1} s", st.code().unwrap_or(0))
    } else {
        let reason = log.crash.as_deref().map(observe::short_reason).unwrap_or_else(|| "no message".into());
        format!("crashed at {emulated:.1} s: {reason}")
    };
    println!("outcome: {outcome}");
    println!("frames: {} (fps max {:.0}, last {:.0})", log.frames, log.fps.iter().copied().fold(0.0, f64::max), log.fps.last().copied().unwrap_or(0.0));
    let mut screen = Vec::new();
    let mut prev: Option<&Image> = None;
    for (t, img) in &images {
        match img {
            Some(i) => {
                let changed = prev.map(|p| observe::differs(p, i)).unwrap_or(true);
                screen.push(format!("{t:.0}s {}{}", look_name(observe::look(i)), if changed { "" } else { " (same)" }));
                prev = Some(i);
            }
            None => screen.push(format!("{t:.0}s none")),
        }
    }
    println!("screen: {}", screen.join(", "));
    let last = images.iter().rev().find_map(|(_, i)| i.as_ref());
    let blank = last.is_none_or(|i| observe::look(i).blank());
    let present: Vec<&Image> = images.iter().filter_map(|(_, i)| i.as_ref()).collect();
    let frozen = present.len() >= 3 && present[present.len() / 2..].windows(2).all(|w| !observe::differs(w[0], w[1]));
    if blank {
        println!("screen verdict: blank at the end");
    } else if frozen {
        println!("screen verdict: static during the second half");
    } else {
        println!("screen verdict: content, changing");
    }
    let alerts = log.open_alerts();
    if alerts.is_empty() {
        println!("alerts: none open");
    }
    for al in &alerts {
        println!("alert: {} | {}", al.title, al.message);
    }
    let missing = observe::order_missing(log.missing.clone());
    println!("missing (hit at run time): {}", if missing.is_empty() { "none".to_string() } else { missing.join(", ") });
    for p in log.problems.iter().filter(|p| !crash.iter().any(|c| c.trim() == p.as_str())).take(8) {
        println!("problem: {p}");
    }
    if !crash.is_empty() {
        println!("crash:");
        for l in &crash {
            println!("  {}", l.trim_start_matches("appemulon: "));
        }
    }
    for l in text.lines().filter(|l| l.starts_with("[diag]") && !l.starts_with("[diag] stopped")) {
        println!("{}", l.trim_start_matches("[diag] "));
    }
    for k in &kept {
        println!("screenshot: {}", k.display());
    }
    println!("log: {}", log_path.display());
    let crashed = !(stopped || status.is_none() || status.is_some_and(|s| s.success()));
    Ok(if crashed || load_error.is_some() {
        1
    } else if blank || frozen {
        2
    } else {
        0
    })
}
