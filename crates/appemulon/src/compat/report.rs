use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    ReachedFrame,
    Timeout,
    Exited,
    Crashed,
    FailedToStart,
}

impl Outcome {
    pub fn describe(self, frames: u64) -> String {
        match self {
            Outcome::ReachedFrame => format!("reached frame {frames}"),
            Outcome::Timeout => "timed out".into(),
            Outcome::Exited => "exited".into(),
            Outcome::Crashed => "crashed".into(),
            Outcome::FailedToStart => "failed to start".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameResult {
    pub name: String,
    pub bundle_id: String,
    pub version: String,
    pub score: u8,
    pub ipa: String,
    pub slug: String,
    pub target_frame: u64,
    pub outcome: Outcome,
    pub exit_code: Option<i32>,
    pub duration_s: f64,
    pub frames: u64,
    pub fps_max: f64,
    pub fps_last: f64,
    pub fps_samples: Vec<f64>,
    pub screenshot: Option<String>,
    pub log: String,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skipped {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    NewCrash,
    LostScreenshot,
    ScreenshotChanged,
    ScreenshotSize,
    FpsDrop,
    NotRun,
    CrashFixed,
    NewScreenshot,
    FpsGain,
}

impl ChangeKind {
    pub fn is_regression(self) -> bool {
        matches!(self, ChangeKind::NewCrash | ChangeKind::LostScreenshot | ChangeKind::ScreenshotChanged | ChangeKind::ScreenshotSize | ChangeKind::FpsDrop)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    pub name: String,
    pub kind: ChangeKind,
    pub detail: String,
    pub diff_image: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comparison {
    pub baseline: String,
    pub shot_grid: u32,
    pub shot_threshold: u8,
    pub shot_tolerance_pct: f64,
    pub fps_tolerance_pct: f64,
    pub regressions: Vec<Change>,
    pub notes: Vec<Change>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub emulator_version: String,
    pub started_unix: u64,
    pub jobs: usize,
    pub timeout_s: u64,
    pub settle_s: u64,
    pub games: Vec<GameResult>,
    pub skipped: Vec<Skipped>,
    #[serde(skip_deserializing)]
    pub comparison: Option<Comparison>,
}

pub const JSON_NAME: &str = "report.json";
pub const MD_NAME: &str = "report.md";

pub fn read(dir: &Path) -> Result<Report, String> {
    let path = dir.join(JSON_NAME);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn write(dir: &Path, report: &Report) -> Result<(), String> {
    let json = serde_json::to_string_pretty(report).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(JSON_NAME), json + "\n").map_err(|e| format!("cannot write {}: {e}", dir.join(JSON_NAME).display()))?;
    std::fs::write(dir.join(MD_NAME), markdown(report)).map_err(|e| format!("cannot write {}: {e}", dir.join(MD_NAME).display()))
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn fps(v: f64) -> String {
    format!("{v:.1}")
}

pub fn change_line(c: &Change) -> String {
    match &c.diff_image {
        Some(d) => format!("**{}**: {} ([diff]({d}))", c.name, c.detail),
        None => format!("**{}**: {}", c.name, c.detail),
    }
}

pub fn markdown(r: &Report) -> String {
    let mut out = String::new();
    out.push_str("# AppEmulon compatibility run\n\n");
    let crashed = r.games.iter().filter(|g| g.outcome == Outcome::Crashed).count();
    let reached = r.games.iter().filter(|g| g.outcome == Outcome::ReachedFrame).count();
    out.push_str(&format!(
        "AppEmulon {} · {} games run ({} reached their screenshot frame, {} crashed) · {} skipped · {} jobs · timeout {} s\n\n",
        r.emulator_version,
        r.games.len(),
        reached,
        crashed,
        r.skipped.len(),
        r.jobs,
        r.timeout_s
    ));
    if let Some(c) = &r.comparison {
        out.push_str(&format!("## Comparison with `{}`\n\n", c.baseline));
        out.push_str(&format!(
            "Tolerances: {:.0}% of the {}x{} screenshot grid cells whose average colour moves by more than {}, {:.0}% peak fps drop.\n\n",
            c.shot_tolerance_pct, c.shot_grid, c.shot_grid, c.shot_threshold, c.fps_tolerance_pct
        ));
        if c.regressions.is_empty() {
            out.push_str("No regressions.\n\n");
        } else {
            out.push_str(&format!("### {} regression{}\n\n", c.regressions.len(), if c.regressions.len() == 1 { "" } else { "s" }));
            for x in &c.regressions {
                out.push_str(&format!("- {}\n", change_line(x)));
            }
            out.push('\n');
        }
        if !c.notes.is_empty() {
            out.push_str("### Other changes\n\n");
            for x in &c.notes {
                out.push_str(&format!("- {}\n", change_line(x)));
            }
            out.push('\n');
        }
    }
    out.push_str("## Results\n\n");
    out.push_str("| Game | Score | Outcome | Frames | FPS max / last | Time | Screenshot | Problems |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for g in &r.games {
        let shot = g.screenshot.as_ref().map(|s| format!("[png]({s})")).unwrap_or_else(|| "none".into());
        let problems = if g.problems.is_empty() {
            String::new()
        } else {
            let first = g.problems[0].chars().take(140).collect::<String>();
            if g.problems.len() > 1 {
                format!("`{}` (+{} more)", first.replace('`', "'"), g.problems.len() - 1)
            } else {
                format!("`{}`", first.replace('`', "'"))
            }
        };
        out.push_str(&format!(
            "| {} | {}/10 | {} | {} | {} / {} | {:.0} s | {} | {} |\n",
            cell(&g.name),
            g.score,
            g.outcome.describe(g.target_frame),
            g.frames,
            fps(g.fps_max),
            fps(g.fps_last),
            g.duration_s,
            shot,
            cell(&problems)
        ));
    }
    if !r.skipped.is_empty() {
        out.push_str("\n## Not run\n\n");
        for s in &r.skipped {
            out.push_str(&format!("- {}: {}\n", s.name, s.reason));
        }
    }
    out
}
