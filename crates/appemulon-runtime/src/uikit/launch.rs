use super::png::{self, Decoded};
use super::Device;
use crate::Machine;

fn parse_size(s: &str) -> Option<(f32, f32)> {
    let (w, h) = s.trim().trim_start_matches('{').trim_end_matches('}').split_once(',')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

fn base_names(m: &Machine, landscape: bool) -> Vec<String> {
    let ipad = super::device() == Device::IPad;
    let b = super::screen_bounds();
    let mut listed: Vec<(bool, String)> = Vec::new();
    if let Some(list) = m.bundle.info.get("UILaunchImages").and_then(|v| v.as_array()) {
        for d in list.iter().filter_map(|v| v.as_dictionary()) {
            let Some(name) = d.get("UILaunchImageName").and_then(|v| v.as_string()) else {
                continue;
            };
            let size = d.get("UILaunchImageSize").and_then(|v| v.as_string()).and_then(parse_size);
            if size.is_some_and(|(w, h)| (w, h) != (b.w, b.h) && (w, h) != (b.h, b.w)) {
                continue;
            }
            let wide = d.get("UILaunchImageOrientation").and_then(|v| v.as_string()).is_some_and(|o| o.starts_with("Landscape"));
            listed.push((wide != landscape, name.to_string()));
        }
    }
    listed.sort_by_key(|(mismatch, _)| *mismatch);
    let mut names: Vec<String> = listed.into_iter().map(|(_, n)| n).collect();
    let keys: &[&str] = if ipad { &["UILaunchImageFile~ipad", "UILaunchImageFile"] } else { &["UILaunchImageFile~iphone", "UILaunchImageFile"] };
    for k in keys {
        if let Some(n) = m.bundle.string(k) {
            names.push(n.trim_end_matches(".png").to_string());
        }
    }
    names.push("Default".to_string());
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.clone()));
    names
}

fn candidates(m: &Machine, orientation: i32) -> Vec<String> {
    let landscape = matches!(orientation, 3 | 4);
    let ipad = super::device() == Device::IPad;
    let orientations: &[&str] = match (ipad, landscape) {
        (true, true) if orientation == 4 => &["-Landscape", "-LandscapeLeft", "-LandscapeRight", "", "-Portrait"],
        (true, true) => &["-Landscape", "-LandscapeRight", "-LandscapeLeft", "", "-Portrait"],
        (true, false) => &["-Portrait", "-PortraitUpsideDown", "", "-Landscape"],
        (false, _) => &[""],
    };
    let devices: &[&str] = if ipad { &["~ipad", ""] } else { &["~iphone", ""] };
    let scales: &[&str] = if ipad { &["", "@2x"] } else { &["@2x", ""] };
    let mut out = Vec::new();
    for base in base_names(m, landscape) {
        for o in orientations {
            for d in devices {
                for s in scales {
                    out.push(format!("{base}{o}{s}{d}.png"));
                }
            }
        }
    }
    out
}

fn find(m: &Machine, orientation: i32) -> Option<Decoded> {
    for name in candidates(m, orientation) {
        let path = m.bundle.root.join(&name);
        crate::payload::ensure(&path);
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if let Ok(d) = png::decode(&bytes) {
            if d.width > 0 && d.height > 0 {
                return Some(d);
            }
        }
    }
    None
}

fn image(m: &Machine, orientation: i32, width: u32, height: u32) -> Option<Vec<u8>> {
    let img = find(m, orientation)?;
    let rotate = (img.width > img.height) != (width > height) && img.width != img.height;
    let (sw, sh) = if rotate { (height, width) } else { (width, height) };
    let counter = orientation == 4;
    let (iw, ih) = (img.width as f32, img.height as f32);
    let k = (sw as f32 / iw).min(sh as f32 / ih);
    let (fw, fh) = (((iw * k).round() as u32).clamp(1, sw), ((ih * k).round() as u32).clamp(1, sh));
    let ox = (sw - fw) / 2;
    let oy = sh - fh;
    let mut out = vec![0u8; (width * height * 4) as usize];
    for dy in 0..height {
        for dx in 0..width {
            let (sx, sy) = match (rotate, counter) {
                (false, _) => (dx, dy),
                (true, false) => (sw - 1 - dy, dx),
                (true, true) => (dy, sh - 1 - dx),
            };
            let o = ((dy * width + dx) * 4) as usize;
            out[o + 3] = 255;
            if sx < ox || sy < oy || sx >= ox + fw || sy >= oy + fh {
                continue;
            }
            let ix = (((sx - ox) as f32 + 0.5) / k) as u32;
            let iy = (((sy - oy) as f32 + 0.5) / k) as u32;
            let i = ((iy.min(img.height - 1) * img.width + ix.min(img.width - 1)) * 4) as usize;
            let a = img.rgba[i + 3] as u32;
            for c in 0..3 {
                out[o + c] = (img.rgba[i + c] as u32 * a / 255) as u8;
            }
        }
    }
    Some(out)
}

pub fn show(m: &mut Machine, orientation: i32, width: u32, height: u32) {
    let rgba = image(m, orientation, width, height).unwrap_or_else(|| [0u8, 0, 0, 255].repeat((width * height) as usize));
    if let Some(host) = m.fw.uikit.host.as_mut() {
        host.show_image(&rgba);
    }
}
