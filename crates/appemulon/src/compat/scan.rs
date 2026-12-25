use super::analyze::{self, Analysis, Drift, Mode, Why};
use super::catalog::{self, Game};
use super::compare::{load_png, Image};
use super::games_md;
use super::ipa::{self, Arch, IpaInfo};
use super::observe::{self, End, LoadError, Observation, RunLog, Shot};
use super::resources;
use super::score::{self, Regression};
use clap::Args;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SHOT_POINTS: [f64; 3] = [0.25, 0.6, 0.97];
const EARLY_POINTS: [f64; 2] = [0.05, 0.12];
pub const NEUTRAL_TAPS: [f64; 2] = [0.58, 0.75];
const CONFIRM_AFTER_S: f64 = 8.0;
const CONFIRMED_SCORE: u8 = 3;
const DEFAULT_GAME_SECONDS: f64 = 75.0;
const STATIC_JOBS: usize = 8;
const CHECK_TIMEOUT: Duration = Duration::from_secs(600);
const START_ALLOWANCE: Duration = Duration::from_secs(120);

#[derive(Args, Debug)]
pub struct ScanArgs {
    #[arg(long, default_value = "compat/games.toml")]
    pub games: PathBuf,
    #[arg(long, default_value = "GAMES.md")]
    pub games_md: PathBuf,
    #[arg(long)]
    pub ipa_dir: Option<PathBuf>,
    #[arg(long)]
    pub out: Option<PathBuf>,
    #[arg(long)]
    pub work: Option<PathBuf>,
    #[arg(long)]
    pub cache: Option<PathBuf>,
    #[arg(long)]
    pub jobs: Option<usize>,
    #[arg(long, default_value_t = 60)]
    pub timeout: u64,
    #[arg(long, default_value_t = 20)]
    pub quick: u64,
    #[arg(long)]
    pub only: Vec<String>,
    #[arg(long, conflicts_with_all = ["run_all", "static_only"])]
    pub run: bool,
    #[arg(long, conflicts_with = "static_only")]
    pub run_all: bool,
    #[arg(long)]
    pub static_only: bool,
    #[arg(long)]
    pub static_jobs: Option<usize>,
    #[arg(long)]
    pub accept: bool,
    #[arg(long)]
    pub prune: bool,
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub real_time: bool,
    #[arg(long)]
    pub cpu: Option<crate::CpuBackend>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    info: IpaInfo,
    emulator: String,
    obs: Option<Observation>,
    duration_s: f64,
    written: Option<(u8, String)>,
    #[serde(default)]
    statics: Option<StaticEntry>,
    #[serde(default)]
    run_missing: Option<Vec<String>>,
    #[serde(default)]
    needs_full: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StaticEntry {
    emulator: String,
    analysis: Analysis,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Cache {
    ipas: BTreeMap<String, CacheEntry>,
}

#[derive(Debug, Clone, Serialize)]
struct Entry {
    name: String,
    file: String,
    duplicates: Vec<String>,
    bundle_id: String,
    version: String,
    ran: bool,
    basis: &'static str,
    why: Option<Why>,
    drift: Option<Drift>,
    analysis: Option<Analysis>,
    previous: Option<(u8, String, bool)>,
    auto_score: u8,
    auto_status: String,
    score: u8,
    status: String,
    verified: bool,
    regression: Option<Regression>,
    duration_s: f64,
    log: Option<String>,
    check_log: Option<String>,
    obs: Option<Observation>,
}

#[derive(Debug, Serialize)]
struct ScanReport {
    emulator: String,
    started_unix: u64,
    timeout_s: u64,
    jobs: usize,
    static_s: f64,
    ipa_dir: String,
    entries: Vec<Entry>,
    unreadable: Vec<String>,
}

struct Target {
    info: usize,
    duplicates: Vec<usize>,
    entry: Option<usize>,
    name: String,
    slug: String,
}

struct Job {
    target: usize,
    ipa: PathBuf,
    slug: String,
    timeout: f64,
    full: f64,
    baseline: Option<u8>,
    guard: Option<u8>,
    confirm: bool,
    long: bool,
    expected: f64,
    taps: Vec<String>,
    missing: Option<Vec<String>>,
}

struct Ran {
    obs: Observation,
    escalated: bool,
    needs_full: bool,
}

const HOST_GRAPHICS_FAILED: &str = "function was not loaded";
const HOST_RETRY_PAUSE: Duration = Duration::from_secs(5);

fn host_failed(o: &Observation) -> bool {
    o.frames == 0 && matches!(&o.end, End::Crashed { reason, .. } if reason.contains(HOST_GRAPHICS_FAILED))
}

fn attempt(s: &Settings, job: &Job) -> Observation {
    let obs = process(s, job);
    if !host_failed(&obs) {
        return obs;
    }
    std::thread::sleep(HOST_RETRY_PAUSE);
    process(s, job)
}

fn optimistic(s: &Settings, job: &Job) -> Ran {
    let obs = attempt(s, job);
    let quick = score::auto_score(&obs).0;
    let held = job.guard.is_none_or(|g| score::shortfall(g, &obs).is_none());
    if job.timeout >= job.full || (job.baseline.is_none_or(|b| quick >= b) && held) {
        return Ran { obs, escalated: false, needs_full: job.long };
    }
    let long = Job { timeout: job.full, confirm: false, taps: job.taps.clone(), missing: job.missing.clone(), ipa: job.ipa.clone(), slug: job.slug.clone(), ..*job };
    let obs_full = attempt(s, &long);
    let needs_full = score::auto_score(&obs_full).0 > quick;
    Ran { obs: obs_full, escalated: true, needs_full }
}

struct Settings {
    exe: PathBuf,
    out: PathBuf,
    work: PathBuf,
    turbo: bool,
}

fn default_cache() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("AppEmulon")).unwrap_or_else(crate::data_dir).join("compat-cache.json")
}

fn load_cache(path: &Path) -> Cache {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_cache(path: &Path, cache: &Cache) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("cannot create {}: {e}", p.display()))?;
    }
    let text = serde_json::to_string(cache).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn list_ipas(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("cannot list {}: {e}", dir.display()))?;
    let mut out: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ipa")))
        .collect();
    out.sort_by_key(|p| p.file_name().map(|s| s.to_string_lossy().to_lowercase()));
    Ok(out)
}

fn parallel<T: Send + 'static, R: Send + 'static>(items: Vec<T>, jobs: usize, f: impl Fn(T) -> R + Send + Sync + 'static) -> Vec<R> {
    let n = items.len();
    let queue = Arc::new(Mutex::new(items.into_iter().enumerate().collect::<VecDeque<_>>()));
    let results = Arc::new(Mutex::new(Vec::with_capacity(n)));
    let f = Arc::new(f);
    let workers: Vec<_> = (0..jobs.max(1).min(n.max(1)))
        .map(|_| {
            let (queue, results, f) = (queue.clone(), results.clone(), f.clone());
            std::thread::spawn(move || loop {
                let item = queue.lock().ok().and_then(|mut q| q.pop_front());
                let Some((i, item)) = item else { break };
                let r = f(item);
                if let Ok(mut v) = results.lock() {
                    v.push((i, r));
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    let mut v = std::mem::take(&mut *results.lock().unwrap_or_else(|p| p.into_inner()));
    v.sort_by_key(|(i, _)| *i);
    v.into_iter().map(|(_, r)| r).collect()
}

fn remove_dir(p: &Path) {
    for _ in 0..20 {
        if !p.exists() || std::fs::remove_dir_all(p).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn pump<R: Read + Send + 'static>(r: R, log: Arc<Mutex<BufWriter<File>>>, run: Option<Arc<Mutex<RunLog>>>, text: Option<Arc<Mutex<String>>>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let line = String::from_utf8_lossy(&buf);
            let line = line.trim_end_matches(['\r', '\n']);
            if let Ok(mut l) = log.lock() {
                let _ = writeln!(l, "{line}");
            }
            if let Some(run) = &run {
                if let Ok(mut r) = run.lock() {
                    r.line(line);
                }
            }
            if let Some(text) = &text {
                if let Ok(mut t) = text.lock() {
                    t.push_str(line);
                    t.push('\n');
                }
            }
        }
    })
}

pub(crate) struct Child {
    pub(crate) child: std::process::Child,
    readers: Vec<std::thread::JoinHandle<()>>,
    log: Arc<Mutex<BufWriter<File>>>,
}

#[cfg(windows)]
fn background_priority(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    cmd.creation_flags(BELOW_NORMAL_PRIORITY_CLASS);
}

#[cfg(not(windows))]
fn background_priority(_cmd: &mut Command) {}

impl Child {
    pub(crate) fn spawn(mut cmd: Command, log_path: &Path, run: Option<Arc<Mutex<RunLog>>>, text: Option<Arc<Mutex<String>>>) -> Result<Child, String> {
        let file = File::create(log_path).map_err(|e| format!("cannot create {}: {e}", log_path.display()))?;
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        background_priority(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| format!("cannot start the emulator: {e}"))?;
        let log = Arc::new(Mutex::new(BufWriter::new(file)));
        let mut readers = Vec::new();
        if let Some(o) = child.stdout.take() {
            readers.push(pump(o, log.clone(), run.clone(), text.clone()));
        }
        if let Some(e) = child.stderr.take() {
            readers.push(pump(e, log.clone(), run, text));
        }
        Ok(Child { child, readers, log })
    }

    pub(crate) fn finish(mut self, status: Option<ExitStatus>) -> Option<ExitStatus> {
        let status = match status {
            Some(s) => Some(s),
            None => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                None
            }
        };
        for r in self.readers {
            let _ = r.join();
        }
        if let Ok(mut l) = self.log.lock() {
            let _ = l.flush();
        }
        status
    }
}

fn run_check(s: &Settings, job: &Job, work: &Path) -> Result<(Option<LoadError>, Vec<String>), String> {
    let log_path = s.out.join("logs").join(format!("{}.check.log", job.slug));
    let text = Arc::new(Mutex::new(String::new()));
    let mut cmd = Command::new(&s.exe);
    cmd.arg("check").arg(&job.ipa).arg("--work").arg(work);
    let mut child = Child::spawn(cmd, &log_path, None, Some(text.clone()))?;
    let started = Instant::now();
    let mut status = None;
    while started.elapsed() < CHECK_TIMEOUT {
        match child.child.try_wait() {
            Ok(Some(st)) => {
                status = Some(st);
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    let status = child.finish(status);
    let output = std::mem::take(&mut *text.lock().unwrap_or_else(|p| p.into_inner()));
    match status {
        Some(st) => Ok(observe::parse_check(&output, st.success())),
        None => Ok((Some(LoadError::Failed("loading the app took more than 10 minutes".into())), Vec::new())),
    }
}

fn shot_path(s: &Settings, slug: &str, k: usize) -> (String, PathBuf) {
    let rel = format!("shots/{slug}-{}.png", k + 1);
    let abs = s.out.join(&rel);
    (rel, abs)
}

fn run_game(s: &Settings, job: &Job, work: &Path, missing: Vec<String>) -> Result<Observation, String> {
    let seconds = |p: &f64| (job.timeout * p * 10.0).round() / 10.0;
    let times: Vec<f64> = SHOT_POINTS.iter().map(seconds).collect();
    let shots: Vec<(String, PathBuf)> = (0..times.len()).map(|k| shot_path(s, &job.slug, k)).collect();
    let early: Vec<(f64, PathBuf)> = EARLY_POINTS.iter().enumerate().map(|(k, p)| (seconds(p), shot_path(s, &format!("{}-early", job.slug), k).1)).collect();
    let first = shot_path(s, &format!("{}-first", job.slug), 0).1;
    let confirmed = shot_path(s, &job.slug, times.len());
    for p in shots.iter().map(|(_, p)| p).chain(early.iter().map(|(_, p)| p)).chain([&first, &confirmed.1]) {
        let _ = std::fs::remove_file(p);
    }
    let mut cmd = Command::new(&s.exe);
    cmd.arg("run").arg(&job.ipa).arg("--work").arg(work).arg("--stats").arg("--skip-unimplemented").args(["--timezone", "UTC"]);
    if s.turbo {
        cmd.arg("--turbo");
    }
    cmd.arg("--first-content-shot").arg(&first);
    cmd.arg("--extract-on-demand");
    if job.confirm {
        cmd.arg("--confirm-change-shot").arg(&confirmed.1).arg("--confirm-change-after").arg(CONFIRM_AFTER_S.to_string());
    }
    for (t, p) in early.iter().map(|(t, p)| (t, p)).chain(times.iter().zip(shots.iter().map(|(_, p)| p))) {
        cmd.arg("--shot").arg(format!("{t}:{}", p.display()));
    }
    for t in &job.taps {
        cmd.arg(format!("--tap={t}"));
    }
    if job.taps.is_empty() {
        for p in NEUTRAL_TAPS {
            cmd.arg("--center-tap").arg(format!("{:.1}", job.timeout * p));
        }
    }
    let run = Arc::new(Mutex::new(RunLog::default()));
    let log_path = s.out.join("logs").join(format!("{}.log", job.slug));
    let mut child = Child::spawn(cmd, &log_path, Some(run.clone()), None)?;
    let started = Instant::now();
    let hard = Duration::from_secs_f64(job.timeout) + START_ALLOWANCE;
    let last_shot = shots.last().map(|(_, p)| p.clone());
    let mut status = None;
    loop {
        match child.child.try_wait() {
            Ok(Some(st)) => {
                status = Some(st);
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if last_shot.as_ref().is_some_and(|p| p.exists()) {
            std::thread::sleep(Duration::from_millis(300));
            break;
        }
        let t = run.lock().map(|r| r.last_t).unwrap_or(0.0);
        if t >= job.timeout + 3.0 || started.elapsed() >= hard {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let status = child.finish(status);
    let run = std::mem::take(&mut *run.lock().unwrap_or_else(|p| p.into_inner()));
    let at_s = run.end_t.unwrap_or(run.last_t);
    let confirmed_img = load_png(&confirmed.1).ok();
    let was_confirmed = confirmed_img.is_some();
    let end = match status {
        None => End::Survived,
        Some(st) if st.success() && was_confirmed => End::Survived,
        Some(st) if st.success() => End::Exited { code: 0, at_s },
        Some(st) => {
            let reason = run.crash.as_deref().map(observe::short_reason).unwrap_or_else(|| format!("exit code {}", st.code().unwrap_or(-1)));
            End::Crashed { reason, at_s }
        }
    };
    let mut images = Vec::new();
    let mut taken = Vec::new();
    for (t, (rel, abs)) in times.iter().zip(&shots) {
        match load_png(abs) {
            Ok(img) => {
                taken.push(Shot { at_s: *t, file: Some(rel.clone()), look: Some(observe::look(&img)) });
                images.push(img);
            }
            Err(_) if was_confirmed => {}
            Err(_) => taken.push(Shot { at_s: *t, file: None, look: None }),
        }
    }
    if let Some(img) = confirmed_img {
        taken.push(Shot { at_s, file: Some(confirmed.0.clone()), look: Some(observe::look(&img)) });
        images.push(img);
    }
    let frames_seen = images.len() as u64;
    let mut sequence: Vec<Image> = [&first].into_iter().chain(early.iter().map(|(_, p)| p)).filter_map(|p| load_png(p).ok()).filter(|i| !observe::look(i).blank()).collect();
    let _ = std::fs::remove_file(&first);
    for (_, p) in &early {
        let _ = std::fs::remove_file(p);
    }
    sequence.append(&mut images);
    let changing = sequence.windows(2).any(|w| observe::differs(&w[0], &w[1]));
    let mut all = missing;
    all.extend(run.missing.iter().cloned());
    let called = observe::order_missing(run.missing.clone());
    Ok(Observation {
        load_error: None,
        missing: observe::order_missing(all),
        frames: run.frames.max(frames_seen),
        fps_max: run.fps.iter().copied().fold(0.0, f64::max),
        fps_last: run.fps.last().copied().unwrap_or(0.0),
        run_s: if was_confirmed { at_s } else if matches!(end, End::Survived) { run.last_t.max(job.timeout) } else { at_s },
        open_alerts: run.open_alerts(),
        end,
        shots: taken,
        changing,
        problems: run.problems,
        called,
    })
}

fn process(s: &Settings, job: &Job) -> Observation {
    let work = s.work.join(&job.slug);
    remove_dir(&work);
    let result = std::fs::create_dir_all(&work).map_err(|e| format!("cannot create {}: {e}", work.display())).and_then(|_| match job.missing.clone() {
        Some(missing) => run_game(s, job, &work, missing),
        None => checked(s, job, &work),
    });
    remove_dir(&work);
    result.unwrap_or_else(|e| Observation::not_run(LoadError::Failed(e)))
}

fn checked(s: &Settings, job: &Job, work: &Path) -> Result<Observation, String> {
    match run_check(s, job, work)? {
        (Some(e), mut missing) => {
            if let LoadError::Missing(v) = &e {
                missing.extend(v.iter().cloned());
            }
            Ok(Observation { missing: observe::order_missing(missing), ..Observation::not_run(e) })
        }
        (None, missing) => run_game(s, job, work, missing),
    }
}

fn static_observation(info: &IpaInfo) -> Option<Observation> {
    if info.error.is_some() {
        return None;
    }
    match &info.arch {
        Arch::Arm64Only => Some(Observation::not_run(LoadError::Arm64Only)),
        Arch::Other(c) => Some(Observation::not_run(LoadError::Cpu(c.clone()))),
        Arch::Arm32 if info.encrypted => Some(Observation::not_run(LoadError::Encrypted)),
        Arch::Arm32 => None,
    }
}

fn selected(only: &[String], info: &IpaInfo, name: &str) -> bool {
    only.is_empty()
        || only.iter().any(|o| {
            let o = o.to_lowercase();
            info.file.to_lowercase().contains(&o) || name.to_lowercase().contains(&o) || (!info.bundle_id.is_empty() && info.bundle_id.to_lowercase() == o)
        })
}

fn unique_name(base: &str, version: &str, taken: &HashSet<String>) -> String {
    let base = base.trim();
    let base = if base.is_empty() { "Game" } else { base };
    let mut candidates = vec![base.to_string()];
    if !version.is_empty() {
        candidates.push(format!("{base} {version}"));
    }
    for c in &candidates {
        if !taken.contains(&c.to_lowercase()) {
            return c.clone();
        }
    }
    let last = candidates.last().cloned().unwrap_or_default();
    (2..).map(|k| format!("{last} ({k})")).find(|c| !taken.contains(&c.to_lowercase())).unwrap_or(last)
}

pub fn match_entries(games: &[Game], infos: &[IpaInfo], groups: &[ipa::Group], present: &HashSet<String>) -> Vec<Option<usize>> {
    let mut used = vec![false; games.len()];
    let mut out = vec![None; groups.len()];
    for (gi, g) in groups.iter().enumerate() {
        let files: Vec<&str> = std::iter::once(g.keep).chain(g.duplicates.iter().copied()).map(|i| infos[i].file.as_str()).collect();
        if let Some(e) = games.iter().enumerate().position(|(i, x)| !used[i] && !x.ipa.is_empty() && files.contains(&x.ipa.as_str())) {
            used[e] = true;
            out[gi] = Some(e);
        }
    }
    for (gi, g) in groups.iter().enumerate() {
        if out[gi].is_some() {
            continue;
        }
        let info = &infos[g.keep];
        if info.bundle_id.is_empty() {
            continue;
        }
        let found = games.iter().enumerate().position(|(i, x)| {
            !used[i] && x.bundle_id == info.bundle_id && info.matches_version(&x.version) && (x.ipa.is_empty() || !present.contains(&x.ipa))
        });
        if let Some(e) = found {
            used[e] = true;
            out[gi] = Some(e);
        }
    }
    out
}

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn run(a: ScanArgs) -> Result<bool, String> {
    crate::select_cpu(a.cpu);
    let begun = Instant::now();
    let started_unix = now_unix();
    let ipa_dir = a.ipa_dir.clone().or_else(super::default_ipa_dir).ok_or("no --ipa-dir given and no home directory found")?;
    let out = a.out.clone().unwrap_or_else(|| std::env::temp_dir().join("appemulon-compat-scan"));
    let work = a.work.clone().unwrap_or_else(|| std::env::temp_dir().join("appemulon-scan-work"));
    let cache_path = a.cache.clone().unwrap_or_else(default_cache);
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate the emulator executable: {e}"))?;
    let emulator = ipa::file_hash(&exe)?;
    let mut games = catalog::load(&a.games)?;
    let mut cache = load_cache(&cache_path);
    for d in [out.clone(), out.join("shots"), out.join("logs"), work.clone()] {
        std::fs::create_dir_all(&d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    }

    let paths = list_ipas(&ipa_dir)?;
    let present: HashSet<String> = paths.iter().filter_map(|p| p.file_name().map(|s| s.to_string_lossy().into_owned())).collect();
    println!("{} IPA files in {}", paths.len(), ipa_dir.display());
    let known: Vec<Option<IpaInfo>> = paths
        .iter()
        .map(|p| {
            let file = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let (size, mtime) = ipa::signature(p);
            cache.ipas.get(&file).filter(|c| c.info.size == size && c.info.mtime == mtime && c.info.error.is_none()).map(|c| c.info.clone())
        })
        .collect();
    let to_inspect: Vec<(usize, PathBuf)> = known.iter().enumerate().filter(|(_, k)| k.is_none()).map(|(i, _)| (i, paths[i].clone())).collect();
    if !to_inspect.is_empty() {
        println!("reading the metadata of {} IPA files", to_inspect.len());
    }
    let inspected = parallel(to_inspect, 4, |(i, p)| (i, ipa::inspect(&p)));
    let mut infos: Vec<Option<IpaInfo>> = known;
    for (i, info) in inspected {
        infos[i] = Some(info);
    }
    let infos: Vec<IpaInfo> = infos.into_iter().flatten().collect();
    let unreadable: Vec<String> = infos.iter().filter_map(|i| i.error.as_ref().map(|e| format!("{}: {e}", i.file))).collect();

    let listed: HashSet<String> = games.iter().map(|g| g.ipa.clone()).filter(|f| !f.is_empty()).collect();
    let groups = ipa::dedup(&infos, |i| listed.contains(&i.file));
    let matched = match_entries(&games, &infos, &groups, &present);
    let mut taken: HashSet<String> = games.iter().map(|g| g.name.to_lowercase()).collect();
    let mut targets: Vec<Target> = Vec::new();
    for (g, entry) in groups.iter().zip(&matched) {
        let info = &infos[g.keep];
        let name = match entry {
            Some(e) => games[*e].name.clone(),
            None => {
                let n = unique_name(&info.name, &info.version, &taken);
                taken.insert(n.to_lowercase());
                n
            }
        };
        targets.push(Target { info: g.keep, duplicates: g.duplicates.clone(), entry: *entry, name, slug: String::new() });
    }
    let slugs = catalog::unique_slugs(targets.iter().map(|t| t.name.as_str()));
    for (t, s) in targets.iter_mut().zip(slugs) {
        t.slug = s;
    }
    for t in &targets {
        if !t.duplicates.is_empty() {
            let d: Vec<&str> = t.duplicates.iter().map(|i| infos[*i].file.as_str()).collect();
            println!("duplicate of {}: {}", infos[t.info].file, d.join(", "));
        }
    }

    let mode = if a.static_only {
        Mode::StaticOnly
    } else if a.run_all {
        Mode::All
    } else if a.run {
        Mode::Changed
    } else {
        Mode::Reference
    };
    let chosen: Vec<bool> = targets.iter().map(|t| selected(&a.only, &infos[t.info], &t.name)).collect();
    let static_started = Instant::now();
    let mut analyses: Vec<Option<Analysis>> = vec![None; targets.len()];
    let mut to_analyse = Vec::new();
    for (ti, t) in targets.iter().enumerate() {
        let info = &infos[t.info];
        if !chosen[ti] || static_observation(info).is_some() || info.error.is_some() {
            continue;
        }
        let cached = cache.ipas.get(&info.file).filter(|c| c.info.size == info.size && c.info.mtime == info.mtime).and_then(|c| c.statics.as_ref()).filter(|s| s.emulator == emulator);
        match cached {
            Some(s) => analyses[ti] = Some(s.analysis.clone()),
            None => to_analyse.push((ti, ipa_dir.join(&info.file), work.join(format!("static-{ti}")))),
        }
    }
    let analysed_now = to_analyse.len();
    let static_jobs = a.static_jobs.unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get().min(STATIC_JOBS)).unwrap_or(4)).max(1);
    if analysed_now > 0 {
        println!("static analysis of {analysed_now} IPAs with {static_jobs} jobs");
    }
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let analysed = parallel(to_analyse, static_jobs, |(ti, path, scratch): (usize, PathBuf, PathBuf)| {
        let r = analyze::analyze(&path, &scratch);
        remove_dir(&scratch);
        (ti, r)
    });
    std::panic::set_hook(hook);
    for (ti, r) in analysed {
        analyses[ti] = Some(r);
    }
    let static_s = static_started.elapsed().as_secs_f64();
    println!("static analysis: {} IPAs in {static_s:.1} s ({analysed_now} analysed, the rest from the cache)", analyses.iter().filter(|x| x.is_some()).count());

    let mut certain: Vec<Option<Observation>> = vec![None; targets.len()];
    let mut usable: Vec<Option<(Observation, f64)>> = vec![None; targets.len()];
    let mut baselines: Vec<Option<Vec<String>>> = vec![None; targets.len()];
    let mut drifts: Vec<Option<Drift>> = vec![None; targets.len()];
    let mut whys: Vec<Option<Why>> = vec![None; targets.len()];
    let mut jobs = Vec::new();
    let mut estimate = 0.0;
    let mut changed_estimate = (0usize, 0.0);
    let known_durations: Vec<f64> = cache.ipas.values().filter(|c| c.obs.as_ref().is_some_and(|o| o.load_error.is_none())).map(|c| c.duration_s).filter(|d| *d > 0.0).collect();
    let typical = if known_durations.is_empty() { DEFAULT_GAME_SECONDS } else { known_durations.iter().sum::<f64>() / known_durations.len() as f64 };
    for (ti, t) in targets.iter().enumerate() {
        let info = &infos[t.info];
        if !chosen[ti] {
            continue;
        }
        if let Some(o) = static_observation(info) {
            certain[ti] = Some(o);
            continue;
        }
        if let Some(e) = analyses[ti].as_ref().and_then(|x| x.load_error.clone()) {
            let missing = analyses[ti].as_ref().map(|x| x.missing.clone()).unwrap_or_default();
            certain[ti] = Some(Observation { missing, ..Observation::not_run(e) });
            continue;
        }
        let prior = cache.ipas.get(&info.file).filter(|c| c.info.size == info.size && c.info.mtime == info.mtime);
        usable[ti] = prior.and_then(|c| c.obs.clone().filter(|o| o.load_error.is_none()).map(|o| (o, c.duration_s)));
        let now = analyses[ti].as_ref().map(|x| x.missing.clone());
        if usable[ti].is_some() {
            baselines[ti] = prior.and_then(|c| c.run_missing.clone()).or_else(|| now.clone());
        }
        drifts[ti] = baselines[ti].as_ref().zip(now.as_ref()).map(|(b, n)| Drift::between(b, n)).filter(|d| !d.is_empty());
        let entry = t.entry.map(|e| &games[e]);
        let reference = entry.is_some_and(|g| g.reference);
        let ran_before = usable[ti].is_some();
        let duration = prior.map(|c| c.duration_s).filter(|d| *d > 0.0).unwrap_or(typical);
        if analyze::why_run(Mode::Changed, false, reference, ran_before, drifts[ti].as_ref()).is_some() {
            changed_estimate.0 += 1;
            changed_estimate.1 += duration;
        }
        whys[ti] = analyze::why_run(mode, !a.only.is_empty(), reference, ran_before, drifts[ti].as_ref());
        if whys[ti].is_none() {
            continue;
        }
        let set = entry.and_then(|g| g.timeout).map(|s| s as f64);
        let full = set.unwrap_or(a.timeout as f64).max(10.0);
        let taps = entry.map(|g| g.taps.clone()).unwrap_or_default();
        let listed = entry.map_or(0, |g| g.score.min(CONFIRMED_SCORE));
        let baseline = usable[ti].as_ref().map(|(o, _)| score::auto_score(o).0.max(listed));
        let guard = entry.filter(|g| g.verified).map(|g| g.score);
        let long = prior.is_some_and(|c| c.needs_full);
        let free = set.is_none() && taps.is_empty();
        let confirm = free && baseline == Some(CONFIRMED_SCORE);
        let timeout = if free && !confirm && baseline.is_some() && !long && a.quick > 0 { (a.quick as f64).clamp(10.0, full) } else { full };
        estimate += duration;
        jobs.push(Job { target: ti, ipa: ipa_dir.join(&info.file), slug: t.slug.clone(), timeout, full, baseline, guard, confirm, long: long && !confirm, expected: duration, taps, missing: now });
    }
    jobs.sort_by(|a, b| b.expected.total_cmp(&a.expected));
    let jobs_n = a.jobs.unwrap_or_else(resources::default_run_jobs).max(1);
    let total = jobs.len();
    if mode != Mode::Changed && mode != Mode::All {
        println!("--run would start {} games, about {:.0} min with {jobs_n} jobs", changed_estimate.0, changed_estimate.1 / jobs_n as f64 / 60.0);
    }
    if total > 0 {
        println!("running {total} games with {jobs_n} jobs, about {:.0} min (reports in {})", estimate / jobs_n as f64 / 60.0, out.display());
    }
    let settings = Arc::new(Settings { exe, out: out.clone(), work: work.clone(), turbo: !a.real_time });
    let done = Arc::new(Mutex::new(0usize));
    let names: Arc<Vec<String>> = Arc::new(targets.iter().map(|t| t.name.clone()).collect());
    let ran = parallel(jobs, jobs_n, {
        let settings = settings.clone();
        move |job: Job| {
            let t0 = Instant::now();
            let r = optimistic(&settings, &job);
            let o = r.obs;
            let d = t0.elapsed().as_secs_f64();
            let how = if r.escalated {
                ", full run after a drop".to_string()
            } else if job.confirm && o.run_s < job.timeout {
                format!(", confirmed at {:.0} s", o.run_s)
            } else if job.timeout < job.full {
                ", quick run".to_string()
            } else {
                String::new()
            };
            let n = done.lock().map(|mut d| {
                *d += 1;
                *d
            });
            let (sc, st) = score::auto_score(&o);
            println!("[{}/{total}] {}: {sc}/10 {st} ({} frames, {:.0} fps, {:.0} s{how})", n.unwrap_or(0), names[job.target], o.frames, o.fps_max, d);
            (job.target, o, d, r.needs_full)
        }
    });
    let mut fresh_runs: Vec<Option<(Observation, f64)>> = vec![None; targets.len()];
    let mut needs_full: Vec<Option<bool>> = vec![None; targets.len()];
    for (ti, o, d, long) in ran {
        fresh_runs[ti] = Some((o, d));
        needs_full[ti] = Some(long);
    }
    let _ = std::fs::remove_dir(&work);

    let mut entries = Vec::new();
    let mut additions = Vec::new();
    let mut regressions = 0usize;
    let mut new_games = 0usize;
    let mut updated: Vec<Option<Game>> = vec![None; games.len()];
    for (ti, t) in targets.iter().enumerate() {
        if !chosen[ti] {
            continue;
        }
        let info = &infos[t.info];
        let analysis = analyses[ti].clone();
        let (basis, obs, fresh, duration) = if let Some(o) = certain[ti].clone() {
            ("static", Some(o), true, 0.0)
        } else if let Some((o, d)) = fresh_runs[ti].clone() {
            ("run", Some(o), true, d)
        } else if let Some((o, d)) = usable[ti].clone() {
            ("cached run", Some(o), false, d)
        } else if analysis.is_some() {
            ("static", None, false, 0.0)
        } else {
            continue;
        };
        let (base, existing) = match t.entry {
            Some(e) => (games[e].clone(), true),
            None => {
                let mut g = Game::new(&t.name, 0, "");
                g.bundle_id = info.bundle_id.clone();
                g.version = info.version.clone();
                (g, false)
            }
        };
        let written = cache.ipas.get(&info.file).and_then(|c| c.written.clone());
        let edited = existing && !base.verified && written.as_ref().is_some_and(|(s, st)| *s != base.score || *st != base.status);
        let previous = existing.then(|| (base.score, base.status.clone(), base.verified || edited));
        let missing = analysis.as_ref().map(|x| x.missing.clone()).unwrap_or_default();
        let (mut g, regression, auto) = match &obs {
            Some(o) => {
                let (g, r) = score::decide(base, existing, edited, o, a.accept);
                (g, r, score::auto_score(o))
            }
            None => {
                let p = analyze::predict(&missing);
                (score::decide_predicted(base, existing, edited, p.clone(), &missing), None, p)
            }
        };
        g.ipa = info.file.clone();
        if g.bundle_id.is_empty() {
            g.bundle_id = info.bundle_id.clone();
        }
        if g.version.is_empty() {
            g.version = info.version.clone();
        }
        if regression.as_ref().is_some_and(|r| !r.accepted) {
            regressions += 1;
        }
        let ran_now = fresh_runs[ti].is_some();
        let entry = Entry {
            name: g.name.clone(),
            file: info.file.clone(),
            duplicates: t.duplicates.iter().map(|i| infos[*i].file.clone()).collect(),
            bundle_id: g.bundle_id.clone(),
            version: g.version.clone(),
            ran: fresh,
            basis,
            why: whys[ti],
            drift: if ran_now { None } else { drifts[ti].clone() },
            analysis: analysis.clone(),
            previous,
            auto_score: auto.0,
            auto_status: auto.1,
            score: g.score,
            status: g.status.clone(),
            verified: g.verified,
            regression,
            duration_s: duration,
            log: ran_now.then(|| format!("logs/{}.log", t.slug)).filter(|p| out.join(p).exists()),
            check_log: ran_now.then(|| format!("logs/{}.check.log", t.slug)).filter(|p| out.join(p).exists()),
            obs: obs.clone(),
        };
        let prior = cache.ipas.get(&info.file).cloned();
        let keep_prior = obs.is_none() || basis == "cached run";
        cache.ipas.insert(
            info.file.clone(),
            CacheEntry {
                info: info.clone(),
                emulator: if ran_now { emulator.clone() } else { prior.as_ref().map(|c| c.emulator.clone()).unwrap_or_default() },
                obs: if keep_prior { prior.as_ref().and_then(|c| c.obs.clone()) } else { obs },
                duration_s: if keep_prior { prior.as_ref().map(|c| c.duration_s).unwrap_or(0.0) } else { duration },
                written: (!g.verified).then(|| (g.score, g.status.clone())),
                statics: analysis.map(|analysis| StaticEntry { emulator: emulator.clone(), analysis }),
                run_missing: if ran_now { Some(missing) } else { baselines[ti].clone() },
                needs_full: needs_full[ti].unwrap_or_else(|| prior.as_ref().is_some_and(|c| c.needs_full)),
            },
        );
        entries.push(entry);
        match t.entry {
            Some(e) => updated[e] = Some(g),
            None => {
                new_games += 1;
                additions.push(g);
            }
        }
    }
    for info in &infos {
        if let Some(c) = cache.ipas.get_mut(&info.file) {
            c.info = info.clone();
        } else if info.error.is_none() {
            cache.ipas.insert(info.file.clone(), CacheEntry { info: info.clone(), emulator: String::new(), obs: None, duration_s: 0.0, written: None, statics: None, run_missing: None, needs_full: false });
        }
    }
    let matched_entries: HashSet<usize> = targets.iter().filter_map(|t| t.entry).collect();
    let mut next = Vec::new();
    let mut pruned = Vec::new();
    for (i, g) in games.drain(..).enumerate() {
        let keep = !a.prune || !a.only.is_empty() || matched_entries.contains(&i);
        if !keep {
            pruned.push(g.name);
            continue;
        }
        next.push(updated[i].take().unwrap_or(g));
    }
    next.extend(additions);

    let report = ScanReport {
        emulator: emulator.clone(),
        started_unix,
        timeout_s: a.timeout,
        jobs: jobs_n,
        static_s,
        ipa_dir: ipa_dir.display().to_string(),
        entries,
        unreadable,
    };
    write_report(&out, &report)?;
    if !a.dry_run {
        catalog::save(&a.games, &next)?;
        let doc = std::fs::read_to_string(&a.games_md).map_err(|e| format!("cannot read {}: {e}", a.games_md.display()))?;
        let new_doc = games_md::splice(&doc, &next)?;
        if new_doc != doc {
            std::fs::write(&a.games_md, new_doc).map_err(|e| format!("cannot write {}: {e}", a.games_md.display()))?;
        }
        save_cache(&cache_path, &cache)?;
    }
    print_summary(&report, new_games, &pruned, begun.elapsed(), &out, a.dry_run);
    Ok(regressions == 0)
}

fn print_summary(r: &ScanReport, new_games: usize, pruned: &[String], took: Duration, out: &Path, dry_run: bool) {
    let mut per_score = [0usize; 11];
    for e in &r.entries {
        per_score[e.score.min(10) as usize] += 1;
    }
    println!();
    println!(
        "{} games checked ({} started, {} not startable, {} from earlier runs, {} predicted), {} new, {} pruned, {:.1} min (static analysis {:.0} s)",
        r.entries.len(),
        r.entries.iter().filter(|e| e.basis == "run").count(),
        r.entries.iter().filter(|e| e.basis == "static" && e.obs.is_some()).count(),
        r.entries.iter().filter(|e| e.basis == "cached run").count(),
        r.entries.iter().filter(|e| e.obs.is_none()).count(),
        new_games,
        pruned.len(),
        took.as_secs_f64() / 60.0,
        r.static_s
    );
    let counts: Vec<String> = per_score.iter().enumerate().rev().filter(|(_, n)| **n > 0).map(|(s, n)| format!("{s}/10: {n}")).collect();
    println!("scores: {}", counts.join(", "));
    for u in &r.unreadable {
        println!("unreadable IPA: {u}");
    }
    let fewer: Vec<&str> = r.entries.iter().filter(|e| e.drift.as_ref().is_some_and(|d| d.added.is_empty())).map(|e| e.name.as_str()).collect();
    if !fewer.is_empty() {
        println!("fewer missing features since their last run, worth re-running with --run ({}): {}", fewer.len(), fewer.join(", "));
    }
    let more: Vec<String> = r.entries.iter().filter_map(|e| e.drift.as_ref().filter(|d| !d.added.is_empty()).map(|d| format!("{} (+{})", e.name, d.added.join(", ")))).collect();
    if !more.is_empty() {
        println!("REGRESSION RISK, newly missing features since their last run ({}): {}", more.len(), more.join("; "));
    }
    let regs: Vec<&Entry> = r.entries.iter().filter(|e| e.regression.is_some()).collect();
    if regs.is_empty() {
        println!("No regressions.");
    } else {
        println!("REGRESSIONS ({}):", regs.len());
        for e in regs {
            if let Some(x) = &e.regression {
                let shot = e.obs.as_ref().and_then(|o| o.last_shot()).map(|s| format!(" [{}]", out.join(s).display())).unwrap_or_default();
                let fate = if x.accepted { " (accepted)" } else { "" };
                println!("  - {}: was {}/10 \"{}\", now {}{fate}{shot}", e.name, x.previous_score, x.previous_status, x.observed);
            }
        }
    }
    if dry_run {
        println!("dry run: compat/games.toml, GAMES.md and the cache were not written");
    }
    println!("report: {}", out.join("scan.md").display());
}

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn md_list(v: &[String]) -> String {
    if v.is_empty() {
        return "\u{2013}".into();
    }
    v.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ")
}

fn write_report(out: &Path, r: &ScanReport) -> Result<(), String> {
    let json = serde_json::to_string_pretty(r).map_err(|e| e.to_string())?;
    std::fs::write(out.join("scan.json"), json + "\n").map_err(|e| format!("cannot write {}: {e}", out.join("scan.json").display()))?;
    let dot = " \u{b7} ";
    let mut md = String::new();
    md.push_str("# AppEmulon compatibility scan\n\n");
    md.push_str(&format!("{} games{dot}static analysis {:.0} s{dot}timeout {} s{dot}{} jobs{dot}IPAs from `{}`\n\n", r.entries.len(), r.static_s, r.timeout_s, r.jobs, r.ipa_dir));
    let regs: Vec<&Entry> = r.entries.iter().filter(|e| e.regression.is_some()).collect();
    if !regs.is_empty() {
        md.push_str("## Regressions\n\n");
        for e in regs {
            if let Some(x) = &e.regression {
                let shot = e.obs.as_ref().and_then(|o| o.last_shot()).map(|s| format!(" ([last screenshot]({s}))")).unwrap_or_default();
                md.push_str(&format!("- **{}**: was {}/10 \"{}\", now {}{}{}\n", e.name, x.previous_score, x.previous_status, x.observed, if x.accepted { " (accepted)" } else { "" }, shot));
            }
        }
        md.push('\n');
    }
    let drifting: Vec<&Entry> = r.entries.iter().filter(|e| e.drift.is_some()).collect();
    if !drifting.is_empty() {
        md.push_str("## Missing features changed since the last run\n\n");
        for e in drifting {
            if let Some(d) = &e.drift {
                let risk = if d.added.is_empty() { "re-run candidate" } else { "**regression risk**" };
                md.push_str(&format!("- **{}** ({risk}): now implemented {}{dot}newly missing {}\n", md_cell(&e.name), md_list(&d.gone), md_list(&d.added)));
            }
        }
        md.push('\n');
    }
    md.push_str("## Games\n\n| Game | IPA | Score | Status | Automatic | Basis | Engine | Frames | FPS max | Screens | Not implemented |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for e in &r.entries {
        let shots: Vec<String> = e
            .obs
            .iter()
            .flat_map(|o| o.shots.iter())
            .enumerate()
            .map(|(k, s)| match &s.file {
                Some(f) => format!("[{}]({f})", k + 1),
                None => "\u{2013}".into(),
            })
            .collect();
        let engine = e.analysis.as_ref().map(|x| x.engines.join(", ")).unwrap_or_default();
        let missing = e.obs.as_ref().map(|o| o.missing.len()).or_else(|| e.analysis.as_ref().map(|x| x.missing.len())).unwrap_or(0);
        md.push_str(&format!(
            "| {} | {} | {}/10{} | {} | {}/10 {} | {} | {} | {} | {:.0} | {} | {} |\n",
            md_cell(&e.name),
            md_cell(&e.file),
            e.score,
            if e.verified { " (by hand)" } else { "" },
            md_cell(&e.status),
            e.auto_score,
            md_cell(&e.auto_status),
            e.basis,
            md_cell(&engine),
            e.obs.as_ref().map(|o| o.frames).unwrap_or(0),
            e.obs.as_ref().map(|o| o.fps_max).unwrap_or(0.0),
            shots.join(" "),
            missing
        ));
    }
    let dups: Vec<&Entry> = r.entries.iter().filter(|e| !e.duplicates.is_empty()).collect();
    if !dups.is_empty() {
        md.push_str("\n## Duplicate IPAs\n\n");
        for e in dups {
            md.push_str(&format!("- `{}` kept; same app: {}\n", e.file, md_list(&e.duplicates)));
        }
    }
    if !r.unreadable.is_empty() {
        md.push_str("\n## Unreadable IPAs\n\n");
        for u in &r.unreadable {
            md.push_str(&format!("- {}\n", md_cell(u)));
        }
    }
    md.push_str("\n## Details\n");
    for e in &r.entries {
        md.push_str(&format!("\n### {}\n\n", md_cell(&e.name)));
        let basis = match (e.basis, e.why) {
            ("run", Some(w)) => format!("ran in {:.0} s ({})", e.duration_s, w.describe()),
            ("cached run", _) => "result of an earlier run".into(),
            ("static", _) if e.obs.is_none() => "predicted by static analysis, never run".into(),
            _ => "decided by static analysis".into(),
        };
        md.push_str(&format!("`{}`{dot}{} {}{dot}{basis}\n\n", e.file, e.bundle_id, e.version));
        if let Some(x) = &e.analysis {
            for (label, v) in [("Engine", &x.engines), ("SDKs", &x.sdks), ("Online signals", &x.online), ("Uses", &x.subsystems)] {
                if !v.is_empty() {
                    md.push_str(&format!("{label}: {}  \n", md_cell(&v.join(", "))));
                }
            }
            md.push('\n');
        }
        if let Some(l) = &e.log {
            md.push_str(&format!("Log: [{l}]({l})"));
            if let Some(c) = &e.check_log {
                md.push_str(&format!("{dot}[{c}]({c})"));
            }
            md.push_str("\n\n");
        }
        let missing = match &e.obs {
            Some(obs) => {
                match &obs.end {
                    End::Crashed { reason, at_s } => md.push_str(&format!("Crashed after {at_s:.1} s: {}\n\n", md_cell(reason))),
                    End::Exited { at_s, .. } => md.push_str(&format!("Quit by itself after {at_s:.1} s\n\n")),
                    End::Survived => {}
                }
                for a in &obs.open_alerts {
                    md.push_str(&format!("Alert on screen at the end: **{}** {}\n\n", md_cell(&a.title), md_cell(&a.message)));
                }
                &obs.missing
            }
            None => match &e.analysis {
                Some(x) => &x.missing,
                None => continue,
            },
        };
        if !missing.is_empty() {
            md.push_str(&format!("Not implemented ({}): {}\n", missing.len(), md_list(missing)));
        }
    }
    std::fs::write(out.join("scan.md"), md).map_err(|e| format!("cannot write {}: {e}", out.join("scan.md").display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(file: &str, id: &str, version: &str, hash: &str) -> IpaInfo {
        IpaInfo {
            file: file.into(),
            size: 1,
            mtime: 1,
            name: "Game".into(),
            bundle_id: id.into(),
            version: version.into(),
            bundle_version: version.into(),
            exe_hash: hash.into(),
            arch: Arch::Arm32,
            encrypted: false,
            error: None,
        }
    }

    #[test]
    fn matches_ipas_to_catalog_entries() {
        let mut a = Game::new("Listed", 8, "Playable");
        a.ipa = "listed (1).ipa".into();
        let mut b = Game::new("By id", 5, "x");
        b.bundle_id = "com.b".into();
        b.version = "2.0".into();
        let mut c = Game::new("Other version", 5, "x");
        c.bundle_id = "com.c".into();
        c.version = "1.0".into();
        let mut d = Game::new("Renamed", 4, "x");
        d.bundle_id = "com.d".into();
        d.ipa = "old-name.ipa".into();
        let games = vec![a, b, c, d];
        let infos = vec![info("listed.ipa", "com.a", "1", "h1"), info("listed (1).ipa", "com.a", "1", "h1"), info("b.ipa", "com.b", "2.0", "h2"), info("c.ipa", "com.c", "2.0", "h3"), info("d.ipa", "com.d", "3", "h4")];
        let groups = ipa::dedup(&infos, |i| i.file == "listed (1).ipa");
        assert_eq!(groups.len(), 4);
        let present: HashSet<String> = infos.iter().map(|i| i.file.clone()).collect();
        assert_eq!(match_entries(&games, &infos, &groups, &present), vec![Some(0), Some(1), None, Some(3)]);
    }

    #[test]
    fn names_new_games_without_clashes() {
        let taken: HashSet<String> = ["jurassic park", "sas 1.0"].iter().map(|s| s.to_string()).collect();
        assert_eq!(unique_name("Jurassic Park", "4.9.0", &taken), "Jurassic Park 4.9.0");
        assert_eq!(unique_name("SAS", "1.0", &["sas".to_string(), "sas 1.0".to_string()].into_iter().collect()), "SAS 1.0 (2)");
        assert_eq!(unique_name("  ", "", &HashSet::new()), "Game");
    }

    #[test]
    fn selects_by_file_name_title_or_bundle_id() {
        let i = info("Temple Run 1.5.ipa", "com.imangi.templerun", "1.5", "h");
        assert!(selected(&[], &i, "Temple Run"));
        assert!(selected(&["temple".into()], &i, "x"));
        assert!(selected(&["com.imangi.templerun".into()], &i, "x"));
        assert!(!selected(&["com.imangi".into(), "ninja".into()], &i, "x"));
    }
}
