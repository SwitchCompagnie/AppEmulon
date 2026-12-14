pub mod analyze;
pub mod catalog;
pub mod compare;
pub mod games_md;
pub mod ipa;
pub mod observe;
pub mod report;
pub mod resources;
pub mod run;
pub mod scan;
pub mod score;

use clap::{Args, Subcommand};
use compare::Tolerances;
use report::{Comparison, Report, Skipped};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Subcommand, Debug)]
pub enum Command {
    Run(RunArgs),
    Scan(scan::ScanArgs),
    Compare {
        #[arg(long)]
        baseline: PathBuf,
        #[arg(long)]
        current: PathBuf,
        #[command(flatten)]
        tolerances: ToleranceArgs,
    },
    GamesMd {
        #[arg(long, default_value = "compat/games.toml")]
        games: PathBuf,
        #[arg(long, default_value = "GAMES.md")]
        output: PathBuf,
        #[arg(long)]
        check: bool,
    },
}

#[derive(Args, Debug)]
pub struct ToleranceArgs {
    #[arg(long, default_value_t = 24)]
    pub shot_grid: u32,
    #[arg(long, default_value_t = 40)]
    pub shot_threshold: u8,
    #[arg(long, default_value_t = 20.0)]
    pub shot_tolerance: f64,
    #[arg(long, default_value_t = 25.0)]
    pub fps_tolerance: f64,
}

impl ToleranceArgs {
    fn get(&self) -> Tolerances {
        Tolerances { shot_grid: self.shot_grid.max(1), shot_threshold: self.shot_threshold, shot_tolerance_pct: self.shot_tolerance, fps_tolerance_pct: self.fps_tolerance }
    }
}

#[derive(Args, Debug)]
pub struct RunArgs {
    #[arg(long)]
    pub out: PathBuf,
    #[arg(long, default_value = "compat/games.toml")]
    pub games: PathBuf,
    #[arg(long)]
    pub ipa_dir: Option<PathBuf>,
    #[arg(long)]
    pub work: Option<PathBuf>,
    #[arg(long, default_value_t = 2)]
    pub jobs: usize,
    #[arg(long, default_value_t = 120)]
    pub timeout: u64,
    #[arg(long, default_value_t = 6)]
    pub settle: u64,
    #[arg(long)]
    pub only: Vec<String>,
    #[arg(long)]
    pub min_score: Option<u8>,
    #[arg(long)]
    pub keep_work: bool,
    #[arg(long)]
    pub real_time: bool,
    #[arg(long)]
    pub baseline: Option<PathBuf>,
    #[arg(long)]
    pub cpu: Option<crate::CpuBackend>,
    #[command(flatten)]
    pub tolerances: ToleranceArgs,
}

pub fn main(cmd: Command) -> ExitCode {
    let res = match cmd {
        Command::Run(a) => do_run(a),
        Command::Scan(a) => scan::run(a),
        Command::Compare { baseline, current, tolerances } => do_compare(&baseline, &current, tolerances.get()),
        Command::GamesMd { games, output, check } => do_games_md(&games, &output, check),
    };
    match res {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn do_games_md(games: &Path, output: &Path, check: bool) -> Result<bool, String> {
    let list = catalog::load(games)?;
    let doc = std::fs::read_to_string(output).map_err(|e| format!("cannot read {}: {e}", output.display()))?;
    let new = games_md::splice(&doc, &list)?;
    if check {
        if new == doc {
            println!("{} is up to date with {}", output.display(), games.display());
            return Ok(true);
        }
        println!("{} differs from {}; run `appemulon compat games-md` to regenerate it", output.display(), games.display());
        return Ok(false);
    }
    if new != doc {
        std::fs::write(output, &new).map_err(|e| format!("cannot write {}: {e}", output.display()))?;
    }
    println!("{}: {} games", output.display(), list.len());
    Ok(true)
}

pub(crate) fn default_ipa_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(|h| PathBuf::from(h).join("Downloads"))
}

fn selected(g: &catalog::Game, a: &RunArgs) -> bool {
    if a.min_score.is_some_and(|m| g.score < m) {
        return false;
    }
    if a.only.is_empty() {
        return true;
    }
    let name = g.name.to_lowercase();
    a.only.iter().any(|o| {
        let o = o.to_lowercase();
        name.contains(&o) || (!g.bundle_id.is_empty() && g.bundle_id.to_lowercase() == o)
    })
}

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn print_comparison(c: &Comparison) {
    println!();
    if c.regressions.is_empty() {
        println!("No regressions against {}.", c.baseline);
    } else {
        println!("REGRESSIONS against {} ({}):", c.baseline, c.regressions.len());
        for x in &c.regressions {
            let diff = x.diff_image.as_ref().map(|d| format!(" [{d}]")).unwrap_or_default();
            println!("  - {}: {}{diff}", x.name, x.detail);
        }
    }
    if !c.notes.is_empty() {
        println!("Other changes:");
        for x in &c.notes {
            println!("  - {}: {}", x.name, x.detail);
        }
    }
}

fn do_run(a: RunArgs) -> Result<bool, String> {
    crate::select_cpu(a.cpu);
    let games = catalog::load(&a.games)?;
    let slugs = catalog::slugs(&games);
    let ipa_dir = a.ipa_dir.clone().or_else(default_ipa_dir).ok_or("no --ipa-dir given and no home directory found")?;
    let work = a.work.clone().unwrap_or_else(|| std::env::temp_dir().join("appemulon-compat"));
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate the emulator executable: {e}"))?;
    let baseline = match &a.baseline {
        Some(b) => Some((b.clone(), report::read(b)?)),
        None => None,
    };
    for d in [a.out.clone(), a.out.join("shots"), a.out.join("logs"), work.clone()] {
        std::fs::create_dir_all(&d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    }
    let _ = std::fs::remove_dir_all(a.out.join("diffs"));
    let mut jobs = VecDeque::new();
    let mut skipped = Vec::new();
    for (g, slug) in games.iter().zip(slugs) {
        if !selected(g, &a) {
            continue;
        }
        if g.ipa.is_empty() {
            skipped.push(Skipped { name: g.name.clone(), reason: "no IPA file listed".into() });
            continue;
        }
        let ipa = ipa_dir.join(&g.ipa);
        if !ipa.is_file() {
            skipped.push(Skipped { name: g.name.clone(), reason: format!("{} not found", g.ipa) });
            continue;
        }
        jobs.push_back(run::Job { game: g.clone(), slug, ipa });
    }
    let total = jobs.len();
    let settings = Arc::new(run::Settings {
        exe,
        out: a.out.clone(),
        work,
        timeout: Duration::from_secs(a.timeout),
        settle: Duration::from_secs(a.settle),
        keep_work: a.keep_work,
        turbo: !a.real_time,
    });
    println!("running {total} games with {} jobs ({} skipped), output in {}", a.jobs.max(1), skipped.len(), a.out.display());
    let queue = Arc::new(Mutex::new(jobs));
    let results = Arc::new(Mutex::new(Vec::new()));
    let done = Arc::new(Mutex::new(0usize));
    let started = now_unix();
    let workers: Vec<_> = (0..a.jobs.max(1).min(total.max(1)))
        .map(|_| {
            let (queue, results, done, settings) = (queue.clone(), results.clone(), done.clone(), settings.clone());
            std::thread::spawn(move || loop {
                let job = match queue.lock() {
                    Ok(mut q) => q.pop_front(),
                    Err(_) => None,
                };
                let Some(job) = job else { break };
                let r = run::run_one(&job, &settings);
                let n = done.lock().map(|mut d| {
                    *d += 1;
                    *d
                });
                println!(
                    "[{}/{total}] {}: {}, {} frames, {:.1} fps peak, {:.0} s{}",
                    n.unwrap_or(0),
                    r.name,
                    r.outcome.describe(r.target_frame),
                    r.frames,
                    r.fps_max,
                    r.duration_s,
                    r.problems.first().map(|p| format!(" | {p}")).unwrap_or_default()
                );
                if let Ok(mut v) = results.lock() {
                    v.push(r);
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    let mut list = std::mem::take(&mut *results.lock().map_err(|_| "a worker thread panicked")?);
    list.sort_by_key(|r| games.iter().position(|g| g.name == r.name).unwrap_or(usize::MAX));
    let mut rep = Report {
        emulator_version: env!("CARGO_PKG_VERSION").to_string(),
        started_unix: started,
        jobs: a.jobs.max(1),
        timeout_s: a.timeout,
        settle_s: a.settle,
        games: list,
        skipped,
        comparison: None,
    };
    if let Some((dir, base)) = &baseline {
        rep.comparison = Some(compare::compare(dir, base, &a.out, &rep, a.tolerances.get()));
    }
    report::write(&a.out, &rep)?;
    println!("report: {}", a.out.join(report::MD_NAME).display());
    match &rep.comparison {
        Some(c) => {
            print_comparison(c);
            Ok(c.regressions.is_empty())
        }
        None => Ok(true),
    }
}

fn do_compare(baseline: &Path, current: &Path, tol: Tolerances) -> Result<bool, String> {
    let base = report::read(baseline)?;
    let mut cur = report::read(current)?;
    let _ = std::fs::remove_dir_all(current.join("diffs"));
    let c = compare::compare(baseline, &base, current, &cur, tol);
    let ok = c.regressions.is_empty();
    cur.comparison = Some(c);
    report::write(current, &cur)?;
    if let Some(c) = &cur.comparison {
        print_comparison(c);
    }
    println!("report: {}", current.join(report::MD_NAME).display());
    Ok(ok)
}
