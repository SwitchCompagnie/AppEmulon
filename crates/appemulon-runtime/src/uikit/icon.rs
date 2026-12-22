use super::png::{self, Decoded};
use crate::Machine;
use plist::Value;
use std::path::PathBuf;

fn icon_names(info: &plist::Dictionary) -> Vec<String> {
    let mut names = Vec::new();
    let mut push_array = |v: Option<&Value>| {
        if let Some(arr) = v.and_then(|v| v.as_array()) {
            for n in arr {
                if let Some(s) = n.as_string() {
                    names.push(s.to_string());
                }
            }
        }
    };
    for key in ["CFBundleIcons", "CFBundleIcons~ipad"] {
        let primary = info
            .get(key)
            .and_then(|v| v.as_dictionary())
            .and_then(|d| d.get("CFBundlePrimaryIcon"))
            .and_then(|v| v.as_dictionary())
            .and_then(|d| d.get("CFBundleIconFiles"));
        push_array(primary);
    }
    push_array(info.get("CFBundleIconFiles"));
    if let Some(s) = info.get("CFBundleIconFile").and_then(|v| v.as_string()) {
        names.push(s.to_string());
    }
    names.extend(["Icon.png", "Icon@2x.png", "Icon-72.png", "iTunesArtwork"].iter().map(|s| s.to_string()));
    names
}

fn candidates(bundle: &crate::Bundle, name: &str) -> Vec<PathBuf> {
    let root = &bundle.root;
    let stem = name.strip_suffix(".png").unwrap_or(name);
    let mut out = vec![root.join(name)];
    for suffix in ["@2x.png", ".png", "@2x~iphone.png", "~iphone.png", "@2x~ipad.png", "~ipad.png"] {
        out.push(root.join(format!("{stem}{suffix}")));
    }
    for p in &out {
        crate::payload::ensure(p);
    }
    out
}

pub fn find_app_icon(m: &Machine) -> Option<Decoded> {
    find_bundle_icon(&m.bundle)
}

pub fn find_bundle_icon(bundle: &crate::Bundle) -> Option<Decoded> {
    let mut best: Option<Decoded> = None;
    for name in icon_names(&bundle.info) {
        for path in candidates(bundle, &name) {
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let Ok(d) = png::decode(&bytes) else {
                continue;
            };
            if d.width != d.height {
                continue;
            }
            if best.as_ref().is_none_or(|b| d.width > b.width) {
                best = Some(d);
            }
        }
    }
    best
}

pub fn downscale(d: &Decoded, size: u32) -> Vec<u8> {
    if d.width <= size {
        return d.rgba.clone();
    }
    let mut out = vec![0u8; (size * size * 4) as usize];
    let ratio = d.width as f32 / size as f32;
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            let sx0 = (x as f32 * ratio) as u32;
            let sy0 = (y as f32 * ratio) as u32;
            let sx1 = (((x + 1) as f32 * ratio) as u32).max(sx0 + 1).min(d.width);
            let sy1 = (((y + 1) as f32 * ratio) as u32).max(sy0 + 1).min(d.height);
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let o = ((sy * d.width + sx) * 4) as usize;
                    for k in 0..4 {
                        acc[k] += d.rgba[o + k] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * size + x) * 4) as usize;
            for k in 0..4 {
                out[o + k] = (acc[k] / n.max(1)) as u8;
            }
        }
    }
    out
}

pub fn install(m: &mut Machine) {
    let Some(icon) = find_app_icon(m) else {
        return;
    };
    let size = icon.width.min(256);
    let rgba = downscale(&icon, size);
    if let Some(h) = m.fw.uikit.host.as_ref() {
        let _ = h.set_icon(rgba.clone(), size, size);
    }
    let file = format!("{}.icon.png", m.bundle.identifier());
    let path = m.bundle.sandbox.parent().map(|p| p.join(&file)).unwrap_or_else(|| PathBuf::from(&file));
    if std::fs::write(&path, png::encode(size, size, &rgba)).is_ok() {
        m.fw.uikit.icon_path = Some(path);
    }
}
