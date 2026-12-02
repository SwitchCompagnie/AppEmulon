use super::catalog::{self, Game};
use super::compare::load_png;
use super::games_md;
use super::ipa::{self, Arch, IpaInfo};
use super::observe::{self, End, LoadError, Observation, RunLog, Shot};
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
const DEFAULT_GAME_SECONDS: f64 = 75.0;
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
    #[arg(long, default_value_t = 3)]
    pub jobs: usize,
    #[arg(long, default_value_t = 60)]
    pub timeout: u64,
    #[arg(long)]
    pub only: Vec<String>,
    #[arg(long)]
    pub changed: bool,
    #[arg(long)]
    pub accept: bool,
    #[arg(long)]
    pub prune: bool,
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    info: IpaInfo,
    emulator: String,
    obs: Option<Observation>,
    duration_s: f64,
    written: Option<(u8, String)>,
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
    obs: Observation,
}

#[derive(Debug, Serialize)]
struct ScanReport {
    emulator: String,
    started_unix: u64,
    timeout_s: u64,
    jobs: usize,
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
    taps: Vec<String>,
}

struct Settings {
    exe: PathBuf,
    out: PathBuf,
    work: PathBuf,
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

struct Child {
    child: std::process::Child,
    readers: Vec<std::thread::JoinHandle<()>>,
    log: Arc<Mutex<BufWriter<File>>>,
}

impl Child {
    fn spawn(mut cmd: Command, log_path: &Path, run: Option<Arc<Mutex<RunLog>>>, text: Option<Arc<Mutex<String>>>) -> Result<Child, String> {
        let file = File::create(log_path).map_err(|e| format!("cannot create {}: {e}", log_path.display()))?;
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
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

    fn finish(mut self, status: Option<ExitStatus>) -> Option<ExitStatus> {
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
    let times: Vec<f64> = SHOT_POINTS.iter().map(|p| (job.timeout * p * 10.0).round() / 10.0).collect();
    let shots: Vec<(String, PathBuf)> = (0..times.len()).map(|k| shot_path(s, &job.slug, k)).collect();
    for (_, p) in &shots {
        let _ = std::fs::remove_file(p);
    }
    let mut cmd = Command::new(&s.exe);
    cmd.arg("run").arg(&job.ipa).arg("--work").arg(work).arg("--stats");
    for (t, (_, p)) in times.iter().zip(&shots) {
        cmd.arg("--shot").arg(format!("{t}:{}", p.display()));
    }
    for t in &job.taps {
        cmd.arg(format!("--tap={t}"));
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
    let end = match status {
        None => End::Survived,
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
            Err(_) => taken.push(Shot { at_s: *t, file: None, look: None }),
        }
    }
    let changing = images.windows(2).any(|w| observe::differs(&w[0], &w[1]));
    let mut all = missing;
    all.extend(run.missing.iter().cloned());
    Ok(Observation {
        load_error: None,
        missing: observe::order_missing(all),
        frames: run.frames.max(images.len() as u64),
        fps_max: run.fps.iter().copied().fold(0.0, f64::max),
        fps_last: run.fps.last().copied().unwrap_or(0.0),
        run_s: if matches!(end, End::Survived) { run.last_t.max(job.timeout) } else { at_s },
        open_alerts: run.open_alerts(),
        end,
        shots: taken,
        changing,
        problems: run.problems,
    })
}

fn process(s: &Settings, job: &Job) -> Observation {
    let work = s.work.join(&job.slug);
    remove_dir(&work);
    let result = std::fs::create_dir_all(&work).map_err(|e| format!("cannot create {}: {e}", work.display())).and_then(|_| match run_check(s, job, &work)? {
        (Some(e), mut missing) => {
            if let LoadError::Missing(v) = &e {
                missing.extend(v.iter().cloned());
            }
            Ok(Observation { missing: observe::order_missing(missing), ..Observation::not_run(e) })
        }
        (None, missing) => run_game(s, job, &work, missing),
    });
    remove_dir(&work);
    result.unwrap_or_else(|e| Observation::not_run(LoadError::Failed(e)))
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

    let mut observations: Vec<Option<(Observation, bool, f64)>> = vec![None; targets.len()];
    let mut jobs = Vec::new();
    let mut estimate = 0.0;
    let known_durations: Vec<f64> = cache.ipas.values().filter(|c| c.obs.as_ref().is_some_and(|o| o.load_error.is_none())).map(|c| c.duration_s).collect();
    let typical = if known_durations.is_empty() { DEFAULT_GAME_SECONDS } else { known_durations.iter().sum::<f64>() / known_durations.len() as f64 };
    for (ti, t) in targets.iter().enumerate() {
        let info = &infos[t.info];
        if !selected(&a.only, info, &t.name) {
            continue;
        }
        if let Some(o) = static_observation(info) {
            observations[ti] = Some((o, true, 0.0));
            continue;
        }
        let cached = cache.ipas.get(&info.file).filter(|c| c.emulator == emulator && c.info.size == info.size && c.info.mtime == info.mtime).and_then(|c| c.obs.clone().map(|o| (o, c.duration_s)));
        if a.changed {
            if let Some((o, d)) = cached {
                observations[ti] = Some((o, false, d));
                continue;
            }
        }
        let entry = t.entry.map(|e| &games[e]);
        let timeout = entry.and_then(|g| g.timeout).map(|s| s as f64).unwrap_or(a.timeout as f64).max(10.0);
        estimate += cache.ipas.get(&info.file).map(|c| c.duration_s).filter(|d| *d > 0.0).unwrap_or(typical);
        jobs.push(Job { target: ti, ipa: ipa_dir.join(&info.file), slug: t.slug.clone(), timeout, taps: entry.map(|g| g.taps.clone()).unwrap_or_default() });
    }
    let jobs_n = a.jobs.max(1);
    let total = jobs.len();
    if total > 0 {
        println!("running {total} games with {jobs_n} jobs, about {:.0} min (reports in {})", estimate / jobs_n as f64 / 60.0, out.display());
    }
    let settings = Arc::new(Settings { exe, out: out.clone(), work: work.clone() });
    let done = Arc::new(Mutex::new(0usize));
    let names: Arc<Vec<String>> = Arc::new(targets.iter().map(|t| t.name.clone()).collect());
    let ran = parallel(jobs, jobs_n, {
        let settings = settings.clone();
        move |job: Job| {
            let t0 = Instant::now();
            let o = process(&settings, &job);
            let d = t0.elapsed().as_secs_f64();
            let n = done.lock().map(|mut d| {
                *d += 1;
                *d
            });
            let (sc, st) = score::auto_score(&o);
            println!("[{}/{total}] {}: {sc}/10 {st} ({} frames, {:.0} fps, {:.0} s)", n.unwrap_or(0), names[job.target], o.frames, o.fps_max, d);
            (job.target, o, d)
        }
    });
    for (ti, o, d) in ran {
        observations[ti] = Some((o, true, d));
    }
    let _ = std::fs::remove_dir(&work);

    let mut entries = Vec::new();
    let mut additions = Vec::new();
    let mut regressions = 0usize;
    let mut new_games = 0usize;
    let mut updated: Vec<Option<Game>> = vec![None; games.len()];
    for (ti, t) in targets.iter().enumerate() {
        let Some((obs, fresh, duration)) = observations[ti].clone() else { continue };
        let info = &infos[t.info];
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
        let (mut g, regression) = score::decide(base, existing, edited, &obs, a.accept);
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
        let (auto_score, auto_status) = score::auto_score(&obs);
        let entry = Entry {
            name: g.name.clone(),
            file: info.file.clone(),
            duplicates: t.duplicates.iter().map(|i| infos[*i].file.clone()).collect(),
            bundle_id: g.bundle_id.clone(),
            version: g.version.clone(),
            ran: fresh,
            previous,
            auto_score,
            auto_status,
            score: g.score,
            status: g.status.clone(),
            verified: g.verified,
            regression,
            duration_s: duration,
            log: fresh.then(|| format!("logs/{}.log", t.slug)).filter(|p| out.join(p).exists()),
            check_log: fresh.then(|| format!("logs/{}.check.log", t.slug)).filter(|p| out.join(p).exists()),
            obs: obs.clone(),
        };
        let prior = cache.ipas.get(&info.file).cloned();
        cache.ipas.insert(
            info.file.clone(),
            CacheEntry {
                info: info.clone(),
                emulator: if fresh { emulator.clone() } else { prior.as_ref().map(|c| c.emulator.clone()).unwrap_or_default() },
                obs: Some(obs),
                duration_s: duration,
                written: (!g.verified).then(|| (g.score, g.status.clone())),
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
            cache.ipas.insert(info.file.clone(), CacheEntry { info: info.clone(), emulator: String::new(), obs: None, duration_s: 0.0, written: None });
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
        "{} games checked ({} started, {} not startable, {} from the cache), {} new, {} pruned, {:.0} min",
        r.entries.len(),
        r.entries.iter().filter(|e| e.ran && e.duration_s > 0.0).count(),
        r.entries.iter().filter(|e| e.ran && e.duration_s == 0.0).count(),
        r.entries.iter().filter(|e| !e.ran).count(),
        new_games,
        pruned.len(),
        took.as_secs_f64() / 60.0
    );
    let counts: Vec<String> = per_score.iter().enumerate().rev().filter(|(_, n)| **n > 0).map(|(s, n)| format!("{s}/10: {n}")).collect();
    println!("scores: {}", counts.join(", "));
    for u in &r.unreadable {
        println!("unreadable IPA: {u}");
    }
    let regs: Vec<&Entry> = r.entries.iter().filter(|e| e.regression.is_some()).collect();
    if regs.is_empty() {
        println!("No regressions.");
    } else {
        println!("REGRESSIONS ({}):", regs.len());
        for e in regs {
            if let Some(x) = &e.regression {
                let shot = e.obs.last_shot().map(|s| format!(" [{}]", out.join(s).display())).unwrap_or_default();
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

fn write_report(out: &Path, r: &ScanReport) -> Result<(), String> {
    let json = serde_json::to_string_pretty(r).map_err(|e| e.to_string())?;
    std::fs::write(out.join("scan.json"), json + "\n").map_err(|e| format!("cannot write {}: {e}", out.join("scan.json").display()))?;
    let mut md = String::new();
    md.push_str("# AppEmulon compatibility scan\n\n");
    md.push_str(&format!("{} games · timeout {} s · {} jobs · IPAs from `{}`\n\n", r.entries.len(), r.timeout_s, r.jobs, r.ipa_dir));
    let regs: Vec<&Entry> = r.entries.iter().filter(|e| e.regression.is_some()).collect();
    if !regs.is_empty() {
        md.push_str("## Regressions\n\n");
        for e in regs {
            if let Some(x) = &e.regression {
                let shot = e.obs.last_shot().map(|s| format!(" ([last screenshot]({s}))")).unwrap_or_default();
                md.push_str(&format!("- **{}**: was {}/10 \"{}\", now {}{}{}\n", e.name, x.previous_score, x.previous_status, x.observed, if x.accepted { " (accepted)" } else { "" }, shot));
            }
        }
        md.push('\n');
    }
    md.push_str("## Games\n\n| Game | IPA | Score | Status | Automatic | Frames | FPS max | Screens | Not implemented |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for e in &r.entries {
        let shots: Vec<String> = e.obs.shots.iter().enumerate().map(|(k, s)| match &s.file {
            Some(f) => format!("[{}]({f})", k + 1),
            None => "–".into(),
        }).collect();
        md.push_str(&format!(
            "| {} | {} | {}/10{} | {} | {}/10 {} | {} | {:.0} | {} | {} |\n",
            md_cell(&e.name),
            md_cell(&e.file),
            e.score,
            if e.verified { " (by hand)" } else { "" },
            md_cell(&e.status),
            e.auto_score,
            md_cell(&e.auto_status),
            e.obs.frames,
            e.obs.fps_max,
            shots.join(" "),
            e.obs.missing.len()
        ));
    }
    let dups: Vec<&Entry> = r.entries.iter().filter(|e| !e.duplicates.is_empty()).collect();
    if !dups.is_empty() {
        md.push_str("\n## Duplicate IPAs\n\n");
        for e in dups {
            md.push_str(&format!("- `{}` kept; same app: {}\n", e.file, e.duplicates.iter().map(|d| format!("`{d}`")).collect::<Vec<_>>().join(", ")));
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
        md.push_str(&format!("`{}` · {} {} · {}\n\n", e.file, e.bundle_id, e.version, if e.ran { format!("ran in {:.0} s", e.duration_s) } else { "from the cache".into() }));
        if let Some(l) = &e.log {
            md.push_str(&format!("Log: [{l}]({l})"));
            if let Some(c) = &e.check_log {
                md.push_str(&format!(" · [{c}]({c})"));
            }
            md.push_str("\n\n");
        }
        match &e.obs.end {
            End::Crashed { reason, at_s } => md.push_str(&format!("Crashed after {at_s:.1} s: {}\n\n", md_cell(reason))),
            End::Exited { at_s, .. } => md.push_str(&format!("Quit by itself after {at_s:.1} s\n\n")),
            End::Survived => {}
        }
        for a in &e.obs.open_alerts {
            md.push_str(&format!("Alert on screen at the end: **{}** {}\n\n", md_cell(&a.title), md_cell(&a.message)));
        }
        if !e.obs.missing.is_empty() {
            md.push_str(&format!("Not implemented ({}): {}\n", e.obs.missing.len(), e.obs.missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ")));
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
