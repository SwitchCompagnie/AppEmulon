use super::report::{Change, ChangeKind, Comparison, GameResult, Outcome, Report};
use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub struct Tolerances {
    pub shot_grid: u32,
    pub shot_threshold: u8,
    pub shot_tolerance_pct: f64,
    pub fps_tolerance_pct: f64,
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn load_png(path: &Path) -> Result<Image, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("{}: {e}", path.display()))?;
    let size = reader.output_buffer_size().ok_or_else(|| format!("{}: image too large", path.display()))?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return Err(format!("{}: unexpected indexed colour after expansion", path.display())),
    };
    let (w, h) = (info.width, info.height);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h as usize {
        let line = &buf[row * info.line_size..row * info.line_size + w as usize * channels];
        for p in line.chunks_exact(channels) {
            match channels {
                1 => rgba.extend_from_slice(&[p[0], p[0], p[0], 255]),
                2 => rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]),
                3 => rgba.extend_from_slice(&[p[0], p[1], p[2], 255]),
                _ => rgba.extend_from_slice(p),
            }
        }
    }
    Ok(Image { width: w, height: h, rgba })
}

pub fn save_png(path: &Path, img: &Image) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&img.rgba).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())
}

fn cell_means(img: &Image, grid: u32) -> Vec<[f64; 3]> {
    let (w, h) = (img.width as usize, img.height as usize);
    let g = grid as usize;
    let mut sums = vec![[0f64; 4]; g * g];
    for y in 0..h {
        let cy = y * g / h.max(1);
        for x in 0..w {
            let cx = x * g / w.max(1);
            let p = &img.rgba[(y * w + x) * 4..(y * w + x) * 4 + 3];
            let s = &mut sums[cy * g + cx];
            s[0] += p[0] as f64;
            s[1] += p[1] as f64;
            s[2] += p[2] as f64;
            s[3] += 1.0;
        }
    }
    sums.iter().map(|s| {
        let n = s[3].max(1.0);
        [s[0] / n, s[1] / n, s[2] / n]
    }).collect()
}

pub fn diff(a: &Image, b: &Image, grid: u32, threshold: u8) -> (f64, Image) {
    let grid = grid.clamp(1, b.width.min(b.height).max(1));
    let (ma, mb) = (cell_means(a, grid), cell_means(b, grid));
    let changed: Vec<bool> = ma.iter().zip(&mb).map(|(x, y)| (0..3).map(|i| (x[i] - y[i]).abs()).fold(0.0, f64::max) > threshold as f64).collect();
    let (w, h, g) = (b.width as usize, b.height as usize, grid as usize);
    let mut out = Vec::with_capacity(b.rgba.len());
    for y in 0..h {
        for x in 0..w {
            let p = &b.rgba[(y * w + x) * 4..(y * w + x) * 4 + 3];
            let l = (p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10 / 3;
            if changed[(y * g / h) * g + x * g / w] {
                out.extend_from_slice(&[(128 + l) as u8, l as u8 / 2, (32 + l / 2) as u8, 255]);
            } else {
                out.extend_from_slice(&[l as u8, l as u8, l as u8, 255]);
            }
        }
    }
    let pct = changed.iter().filter(|c| **c).count() as f64 * 100.0 / changed.len().max(1) as f64;
    (pct, Image { width: b.width, height: b.height, rgba: out })
}

fn change(g: &GameResult, kind: ChangeKind, detail: String) -> Change {
    Change { name: g.name.clone(), kind, detail, diff_image: None }
}

fn compare_screens(base_dir: &Path, cur_dir: &Path, base: &GameResult, cur: &GameResult, tol: Tolerances) -> Option<Change> {
    let (Some(bs), Some(cs)) = (&base.screenshot, &cur.screenshot) else {
        return None;
    };
    let a = match load_png(&base_dir.join(bs)) {
        Ok(i) => i,
        Err(e) => return Some(change(cur, ChangeKind::ScreenshotChanged, format!("the baseline screenshot cannot be read ({e})"))),
    };
    let b = match load_png(&cur_dir.join(cs)) {
        Ok(i) => i,
        Err(e) => return Some(change(cur, ChangeKind::ScreenshotChanged, format!("the screenshot cannot be read ({e})"))),
    };
    if (a.width, a.height) != (b.width, b.height) {
        return Some(change(cur, ChangeKind::ScreenshotSize, format!("screenshot size changed from {}x{} to {}x{}", a.width, a.height, b.width, b.height)));
    }
    let (pct, img) = diff(&a, &b, tol.shot_grid, tol.shot_threshold);
    if pct <= tol.shot_tolerance_pct {
        return None;
    }
    let rel = format!("diffs/{}.png", cur.slug);
    let saved = std::fs::create_dir_all(cur_dir.join("diffs")).is_ok() && save_png(&cur_dir.join(&rel), &img).is_ok();
    let mut c = change(cur, ChangeKind::ScreenshotChanged, format!("screenshot at frame {} differs from the baseline on {pct:.0}% of its {}x{} grid cells (tolerance {:.0}%)", cur.target_frame, tol.shot_grid, tol.shot_grid, tol.shot_tolerance_pct));
    if saved {
        c.diff_image = Some(rel);
    }
    Some(c)
}

pub fn compare(base_dir: &Path, base: &Report, cur_dir: &Path, cur: &Report, tol: Tolerances) -> Comparison {
    let mut regressions = Vec::new();
    let mut notes = Vec::new();
    for b in &base.games {
        let Some(c) = cur.games.iter().find(|g| g.name == b.name) else {
            let reason = cur.skipped.iter().find(|s| s.name == b.name).map(|s| s.reason.clone()).unwrap_or_else(|| "not selected".into());
            notes.push(change(b, ChangeKind::NotRun, format!("was run in the baseline but not now ({reason})")));
            continue;
        };
        let was_crash = b.outcome == Outcome::Crashed || b.outcome == Outcome::FailedToStart;
        let is_crash = c.outcome == Outcome::Crashed || c.outcome == Outcome::FailedToStart;
        if is_crash && !was_crash {
            let why = c.problems.first().cloned().unwrap_or_else(|| format!("exit code {}", c.exit_code.map(|x| x.to_string()).unwrap_or_else(|| "unknown".into())));
            regressions.push(change(c, ChangeKind::NewCrash, format!("now crashes after {:.0} s (baseline: {}): {why}", c.duration_s, b.outcome.describe(b.target_frame))));
        } else if was_crash && !is_crash {
            notes.push(change(c, ChangeKind::CrashFixed, format!("no longer crashes (now {})", c.outcome.describe(c.target_frame))));
        }
        if b.target_frame == c.target_frame {
            match (&b.screenshot, &c.screenshot) {
                (Some(_), None) => regressions.push(change(c, ChangeKind::LostScreenshot, format!("no longer reaches frame {} (stopped at frame {}, {})", c.target_frame, c.frames, c.outcome.describe(c.target_frame)))),
                (None, Some(_)) => notes.push(change(c, ChangeKind::NewScreenshot, format!("now reaches frame {}", c.target_frame))),
                _ => {}
            }
            if let Some(x) = compare_screens(base_dir, cur_dir, b, c, tol) {
                regressions.push(x);
            }
        } else {
            notes.push(change(c, ChangeKind::NotRun, format!("screenshot frame changed from {} to {}, screenshots not compared", b.target_frame, c.target_frame)));
        }
        if b.fps_max > 0.0 {
            let drop = (b.fps_max - c.fps_max) * 100.0 / b.fps_max;
            if drop > tol.fps_tolerance_pct {
                regressions.push(change(c, ChangeKind::FpsDrop, format!("peak fps dropped from {:.1} to {:.1} (-{drop:.0}%, tolerance {:.0}%)", b.fps_max, c.fps_max, tol.fps_tolerance_pct)));
            } else if -drop > tol.fps_tolerance_pct {
                notes.push(change(c, ChangeKind::FpsGain, format!("peak fps rose from {:.1} to {:.1}", b.fps_max, c.fps_max)));
            }
        }
    }
    Comparison {
        baseline: base_dir.display().to_string(),
        shot_grid: tol.shot_grid,
        shot_threshold: tol.shot_threshold,
        shot_tolerance_pct: tol.shot_tolerance_pct,
        fps_tolerance_pct: tol.fps_tolerance_pct,
        regressions,
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, c: [u8; 4]) -> Image {
        Image { width: w, height: h, rgba: c.iter().copied().cycle().take((w * h * 4) as usize).collect() }
    }

    #[test]
    fn diff_counts_cells_over_threshold() {
        let a = solid(8, 8, [10, 10, 10, 255]);
        let mut b = solid(8, 8, [10, 10, 10, 255]);
        for y in 0..2 {
            for x in 0..2 {
                b.rgba[(y * 8 + x) * 4] = 250;
            }
        }
        b.rgba[(7 * 8 + 7) * 4] = 60;
        let (pct, img) = diff(&a, &b, 4, 40);
        assert!((pct - 6.25).abs() < 1e-9);
        assert_ne!(img.rgba[0], img.rgba[1]);
        assert_eq!(img.rgba[(7 * 8 + 7) * 4], img.rgba[(7 * 8 + 7) * 4 + 1]);
    }

    fn result(name: &str, outcome: Outcome, fps: f64) -> GameResult {
        GameResult {
            name: name.into(),
            bundle_id: String::new(),
            version: String::new(),
            score: 3,
            ipa: String::new(),
            slug: name.to_lowercase(),
            target_frame: 600,
            outcome,
            exit_code: None,
            duration_s: 10.0,
            frames: 700,
            fps_max: fps,
            fps_last: fps,
            fps_samples: vec![fps],
            screenshot: None,
            log: String::new(),
            problems: vec![],
        }
    }

    fn report(games: Vec<GameResult>) -> Report {
        Report { emulator_version: String::new(), started_unix: 0, jobs: 1, timeout_s: 1, settle_s: 1, games, skipped: vec![], comparison: None }
    }

    #[test]
    fn finds_new_crashes_and_fps_drops() {
        let tol = Tolerances { shot_grid: 24, shot_threshold: 40, shot_tolerance_pct: 20.0, fps_tolerance_pct: 25.0 };
        let base = report(vec![result("A", Outcome::ReachedFrame, 60.0), result("B", Outcome::ReachedFrame, 60.0), result("C", Outcome::Crashed, 0.0), result("D", Outcome::ReachedFrame, 30.0)]);
        let cur = report(vec![result("A", Outcome::Crashed, 60.0), result("B", Outcome::ReachedFrame, 30.0), result("C", Outcome::ReachedFrame, 0.0)]);
        let c = compare(Path::new("base"), &base, Path::new("cur"), &cur, tol);
        let kinds: Vec<(&str, ChangeKind)> = c.regressions.iter().map(|x| (x.name.as_str(), x.kind)).collect();
        assert_eq!(kinds, vec![("A", ChangeKind::NewCrash), ("B", ChangeKind::FpsDrop)]);
        let notes: Vec<(&str, ChangeKind)> = c.notes.iter().map(|x| (x.name.as_str(), x.kind)).collect();
        assert_eq!(notes, vec![("C", ChangeKind::CrashFixed), ("D", ChangeKind::NotRun)]);
    }

    #[test]
    fn png_round_trip() {
        let dir = std::env::temp_dir().join(format!("appemulon-compat-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.png");
        let img = solid(3, 2, [1, 2, 3, 255]);
        save_png(&p, &img).unwrap();
        let back = load_png(&p).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((back.width, back.height), (3, 2));
        assert_eq!(back.rgba, img.rgba);
    }
}
