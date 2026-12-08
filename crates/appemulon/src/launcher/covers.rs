use plist::{Dictionary, Value};
use std::path::{Path, PathBuf};

const MAX_SIDE: u32 = 640;

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn app_dir(app: &Path, work: &Path) -> Option<PathBuf> {
    let ext = app.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "app" {
        return app.is_dir().then(|| app.to_path_buf());
    }
    let payload = work.join(app.file_stem()?).join("Payload");
    std::fs::read_dir(payload).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.is_dir() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")))
}

fn info(app: &Path) -> Dictionary {
    Value::from_file(app.join("Info.plist")).ok().and_then(|v| v.into_dictionary()).unwrap_or_default()
}

fn strings(d: &Dictionary, k: &str) -> Vec<String> {
    match d.get(k) {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_string()).map(str::to_string).collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

fn base_names(d: &Dictionary) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if let Some(list) = d.get("UILaunchImages").and_then(|v| v.as_array()) {
        names.extend(list.iter().filter_map(|v| v.as_dictionary()).filter_map(|e| e.get("UILaunchImageName").and_then(|n| n.as_string())).map(str::to_string));
    }
    for k in ["UILaunchImageFile~iphone", "UILaunchImageFile", "UILaunchImageFile~ipad"] {
        names.extend(strings(d, k));
    }
    names.push("Default".into());
    let mut out: Vec<String> = Vec::new();
    for n in names {
        let n = n.trim().trim_end_matches(".png").trim_end_matches(".PNG").to_ascii_lowercase();
        if !n.is_empty() && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

pub fn landscape_turn(d: &Dictionary) -> Option<bool> {
    let mut listed = strings(d, "UISupportedInterfaceOrientations");
    if listed.is_empty() {
        listed = strings(d, "UISupportedInterfaceOrientations~iphone");
    }
    let initial = d.get("UIInterfaceOrientation").and_then(|v| v.as_string()).unwrap_or("");
    let pick = if initial.contains("Landscape") {
        initial.to_string()
    } else if initial.is_empty() && listed.first().is_some_and(|o| o.contains("Landscape")) {
        listed[0].clone()
    } else {
        return None;
    };
    Some(pick.ends_with("LandscapeLeft"))
}

fn rank(file: &str, bases: &[String]) -> Option<(usize, bool, bool, usize)> {
    let lower = file.to_ascii_lowercase();
    let stem = lower.strip_suffix(".png")?;
    let base = bases.iter().position(|b| stem.starts_with(b.as_str()))?;
    Some((base, !stem.contains("landscape"), !stem.contains("@2x"), stem.len()))
}

pub fn find_launch_image(app: &Path) -> Option<Image> {
    let d = info(app);
    let bases = base_names(&d);
    let mut files: Vec<((usize, bool, bool, usize), PathBuf)> = std::fs::read_dir(app)
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            rank(&name, &bases).map(|r| (r, e.path()))
        })
        .collect();
    files.sort();
    let (width, height, rgba) = files.iter().find_map(|(_, p)| std::fs::read(p).ok().and_then(|b| appemulon_runtime::decode_png(&b)).filter(|(w, h, _)| *w > 0 && *h > 0))?;
    let img = Image { width, height, rgba };
    Some(match landscape_turn(&d) {
        Some(left) if img.height > img.width => rotate(&img, left),
        _ => img,
    })
}

pub fn rotate(img: &Image, left: bool) -> Image {
    let (w, h) = (img.width, img.height);
    let mut rgba = vec![0u8; img.rgba.len()];
    for dy in 0..w {
        for dx in 0..h {
            let (sx, sy) = if left { (dy, h - 1 - dx) } else { (w - 1 - dy, dx) };
            let s = ((sy * w + sx) * 4) as usize;
            let o = ((dy * h + dx) * 4) as usize;
            rgba[o..o + 4].copy_from_slice(&img.rgba[s..s + 4]);
        }
    }
    Image { width: h, height: w, rgba }
}

pub fn shrink(img: Image, max_side: u32) -> Image {
    let side = img.width.max(img.height);
    if side <= max_side {
        return img;
    }
    let nw = (img.width as u64 * max_side as u64 / side as u64).max(1) as u32;
    let nh = (img.height as u64 * max_side as u64 / side as u64).max(1) as u32;
    let mut rgba = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let y0 = y * img.height / nh;
        let y1 = ((y + 1) * img.height / nh).max(y0 + 1);
        for x in 0..nw {
            let x0 = x * img.width / nw;
            let x1 = ((x + 1) * img.width / nw).max(x0 + 1);
            let mut acc = [0u64; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * img.width + sx) * 4) as usize;
                    for (c, a) in acc.iter_mut().enumerate() {
                        *a += img.rgba[i + c] as u64;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            let o = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                rgba[o + c] = (acc[c] / n) as u8;
            }
        }
    }
    Image { width: nw, height: nh, rgba }
}

pub fn cover_file(data: &Path, bundle_id: &str) -> PathBuf {
    data.join("covers").join(format!("{}.png", crate::library::sanitize(bundle_id)))
}

pub fn make_cover(app: &Path, work: &Path, out: &Path) -> Option<PathBuf> {
    if out.is_file() {
        return Some(out.to_path_buf());
    }
    let img = shrink(find_launch_image(&app_dir(app, work)?)?, MAX_SIDE);
    std::fs::create_dir_all(out.parent()?).ok()?;
    std::fs::write(out, appemulon_runtime::encode_png(img.width, img.height, &img.rgba)).ok()?;
    Some(out.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::{app_dir, find_launch_image, landscape_turn, make_cover, rotate, shrink, Image};
    use plist::{Dictionary, Value};

    fn portrait() -> Image {
        let (w, h) = (2u32, 3u32);
        let rgba = (0..w * h).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        Image { width: w, height: h, rgba }
    }

    fn red(img: &Image, x: u32, y: u32) -> u8 {
        img.rgba[((y * img.width + x) * 4) as usize]
    }

    #[test]
    fn rotations() {
        let p = portrait();
        let right = rotate(&p, false);
        assert_eq!((right.width, right.height), (3, 2));
        assert_eq!(red(&right, 0, 0), red(&p, 1, 0));
        assert_eq!(red(&right, 2, 0), red(&p, 1, 2));
        let left = rotate(&p, true);
        assert_eq!(red(&left, 0, 0), red(&p, 0, 2));
        assert_eq!(red(&left, 2, 1), red(&p, 1, 0));
    }

    #[test]
    fn shrinks_keeping_aspect() {
        let img = Image { width: 1280, height: 640, rgba: vec![200; 1280 * 640 * 4] };
        let s = shrink(img, 640);
        assert_eq!((s.width, s.height), (640, 320));
        assert!(s.rgba.iter().all(|v| *v == 200));
    }

    #[test]
    fn orientation_from_info() {
        let mut d = Dictionary::new();
        assert_eq!(landscape_turn(&d), None);
        d.insert("UISupportedInterfaceOrientations".into(), Value::Array(vec![Value::String("UIInterfaceOrientationLandscapeLeft".into()), Value::String("UIInterfaceOrientationLandscapeRight".into())]));
        assert_eq!(landscape_turn(&d), Some(true));
        d.insert("UIInterfaceOrientation".into(), Value::String("UIInterfaceOrientationLandscapeRight".into()));
        assert_eq!(landscape_turn(&d), Some(false));
        d.insert("UISupportedInterfaceOrientations".into(), Value::Array(vec![Value::String("UIInterfaceOrientationPortrait".into())]));
        d.remove("UIInterfaceOrientation");
        assert_eq!(landscape_turn(&d), None);
        let mixed = ["UIInterfaceOrientationLandscapeRight", "UIInterfaceOrientationLandscapeLeft", "UIInterfaceOrientationPortrait"];
        d.insert("UISupportedInterfaceOrientations".into(), Value::Array(mixed.iter().map(|s| Value::String(s.to_string())).collect()));
        assert_eq!(landscape_turn(&d), Some(false));
    }

    #[test]
    fn cover_from_launch_image() {
        let root = std::env::temp_dir().join(format!("appemulon-cover-test-{}", std::process::id()));
        let work = root.join("work");
        let app = work.join("Game v1").join("Payload").join("Game.app");
        std::fs::create_dir_all(&app).unwrap();
        let mut d = Dictionary::new();
        d.insert("UIInterfaceOrientation".into(), Value::String("UIInterfaceOrientationLandscapeRight".into()));
        d.insert("UILaunchImageFile".into(), Value::String("Splash.png".into()));
        Value::Dictionary(d).to_file_xml(app.join("Info.plist")).unwrap();
        let p = portrait();
        std::fs::write(app.join("Splash@2x.png"), appemulon_runtime::encode_png(p.width, p.height, &p.rgba)).unwrap();
        std::fs::write(app.join("Default.png"), b"not a png").unwrap();
        let ipa = root.join("Game v1.ipa");
        assert_eq!(app_dir(&ipa, &work), Some(app.clone()));
        let found = find_launch_image(&app).unwrap();
        assert_eq!((found.width, found.height), (3, 2));
        let out = root.join("covers").join("game.png");
        assert_eq!(make_cover(&ipa, &work, &out), Some(out.clone()));
        let (w, h, _) = appemulon_runtime::decode_png(&std::fs::read(&out).unwrap()).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!((w, h), (3, 2));
    }
}
