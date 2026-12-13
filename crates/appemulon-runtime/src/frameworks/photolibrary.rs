use crate::foundation::date::REFERENCE_EPOCH;
use crate::objc::Id;
use crate::uikit::png::Decoded;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const GUEST_DIR: &str = "/var/mobile/Media/DCIM/100APPLE";
pub const CAMERA_ROLL: &str = "Camera Roll";
const PHOTO_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png"];
const VIDEO_EXTENSIONS: &[&str] = &["mov", "mp4", "m4v", "3gp"];
const POLL_INTERVAL: f64 = 1.0;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Asset {
    pub name: String,
    pub file: String,
    pub uuid: String,
    pub video: bool,
    pub size: u64,
    pub stamp: u64,
    pub date: f64,
    pub width: u32,
    pub height: u32,
    pub orientation: u32,
    pub duration: f64,
}

impl Asset {
    pub fn extension(&self) -> String {
        let e = self.name.rsplit_once('.').map(|(_, e)| e.to_ascii_uppercase()).unwrap_or_default();
        if e == "JPEG" { "JPG".to_string() } else { e }
    }

    pub fn uti(&self) -> &'static str {
        match self.extension().as_str() {
            "JPG" => "public.jpeg",
            "PNG" => "public.png",
            "MOV" => "com.apple.quicktime-movie",
            "MP4" => "public.mpeg-4",
            "3GP" => "public.3gpp",
            _ => "com.apple.m4v-video",
        }
    }

    pub fn url(&self) -> String {
        let ext = self.extension();
        format!("assets-library://asset/asset.{ext}?id={}&ext={ext}", self.uuid)
    }

    pub fn local_identifier(&self) -> String {
        format!("{}/L0/001", self.uuid)
    }

    pub fn guest_path(&self) -> String {
        format!("{GUEST_DIR}/{}", self.name)
    }

    pub fn upright_size(&self) -> (u32, u32) {
        if self.orientation >= 5 { (self.height, self.width) } else { (self.width, self.height) }
    }

    pub fn ui_orientation(&self) -> u32 {
        ui_orientation(self.orientation)
    }

    pub fn same_content(&self, other: &Asset) -> bool {
        self.size == other.size && self.stamp == other.stamp
    }
}

pub fn ui_orientation(exif: u32) -> u32 {
    [0, 0, 4, 1, 5, 6, 3, 7, 2].get(exif as usize).copied().unwrap_or(0)
}

pub fn exif_orientation(ui: u32) -> u32 {
    [1, 3, 8, 6, 2, 4, 5, 7].get(ui as usize).copied().unwrap_or(1)
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Request {
    pub asset: Id,
    pub handler: GuestPtr,
    pub kind: RequestKind,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum RequestKind {
    Image { width: f32, height: f32, content_mode: i32, resize_mode: i32, crop: [f32; 4] },
    Data,
    Video,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub assets: Vec<Asset>,
    pub loaded: bool,
    pub polled: f64,
    pub library: Id,
    pub observers: Vec<Id>,
    pub image_manager: Id,
    pub filters: [Id; 3],
    pub assets_library_used: bool,
    pub stop_cell: GuestPtr,
    pub runner: GuestPtr,
    pub requests: BTreeMap<i32, Request>,
    pub next_request: i32,
}

pub fn photos_dir(m: &Machine) -> PathBuf {
    m.options.photos_dir.clone().unwrap_or_else(|| m.bundle.sandbox.join("Media").join("DCIM").join("100APPLE"))
}

pub fn host_file(m: &Machine, a: &Asset) -> PathBuf {
    photos_dir(m).join(&a.file)
}

fn be16(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as u32)
}

fn be32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn tiff_orientation(t: &[u8]) -> Option<u32> {
    let le = match t.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let r16 = |o: usize| t.get(o..o + 2).map(|s| if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) } as usize);
    let r32 = |o: usize| t.get(o..o + 4).map(|s| if le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) } as usize);
    let ifd = r32(4)?;
    for k in 0..r16(ifd)? {
        let e = ifd + 2 + k * 12;
        if r16(e)? == 0x0112 {
            let v = r16(e + 8)? as u32;
            return (1..=8).contains(&v).then_some(v);
        }
    }
    None
}

pub fn probe_image(b: &[u8]) -> Option<(u32, u32, u32)> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") && b.get(12..16) == Some(b"IHDR") {
        return Some((be32(b, 16)?, be32(b, 20)?, 1));
    }
    if !b.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut orientation = 1;
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xff {
            return None;
        }
        let marker = b[i + 1];
        if marker == 0xff {
            i += 1;
            continue;
        }
        if marker == 0x01 || (0xd0..=0xd8).contains(&marker) {
            i += 2;
            continue;
        }
        let len = be16(b, i + 2)? as usize;
        let seg = b.get(i + 4..i + 2 + len)?;
        match marker {
            0xe1 if seg.starts_with(b"Exif\0\0") => orientation = tiff_orientation(&seg[6..]).unwrap_or(1),
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => return Some((be16(seg, 3)?, be16(seg, 1)?, orientation)),
            0xda | 0xd9 => return None,
            _ => {}
        }
        i += 2 + len;
    }
    None
}

fn probe_video(b: &[u8]) -> Option<(u32, u32, f64)> {
    let tracks = super::movie::parse(b).ok()?;
    let v = tracks.iter().find(|t| &t.handler == b"vide" && !t.samples.is_empty())?;
    let duration = tracks.iter().filter(|t| !t.samples.is_empty()).map(super::avplayback::track_duration).fold(0.0, f64::max);
    Some((v.width, v.height, duration))
}

pub fn uuid_for(name: &str) -> String {
    use sha1::{Digest, Sha1};
    let d = Sha1::digest(name.as_bytes());
    let h: String = d.iter().take(16).map(|b| format!("{b:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

pub fn group_uuid() -> String {
    uuid_for(CAMERA_ROLL)
}

fn read_asset(path: &Path, name: String, file: String, size: u64, stamp: u64) -> Option<Asset> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    let video = VIDEO_EXTENSIONS.contains(&ext.as_str());
    if !video && !PHOTO_EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let (width, height, orientation, duration) = if video {
        let (w, h, d) = probe_video(&bytes)?;
        (w, h, 1, d)
    } else {
        let (w, h, o) = probe_image(&bytes)?;
        (w, h, o, 0.0)
    };
    if width == 0 || height == 0 {
        return None;
    }
    let date = stamp as f64 / 1e9 - REFERENCE_EPOCH;
    Some(Asset { uuid: uuid_for(&name), name, file, video, size, stamp, date, width, height, orientation, duration })
}

fn scan(dir: &Path, known: &[Asset]) -> Vec<Asset> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found = Vec::new();
    for e in rd.flatten() {
        let Ok(md) = e.metadata() else { continue };
        if !md.is_file() {
            continue;
        }
        let file = e.file_name().to_string_lossy().into_owned();
        let name = crate::fs::guest_name(&file);
        if name.starts_with('.') {
            continue;
        }
        let stamp = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos() as u64).unwrap_or(0);
        let size = md.len();
        match known.iter().find(|a| a.file == file && a.size == size && a.stamp == stamp) {
            Some(a) => found.push(a.clone()),
            None => found.extend(read_asset(&e.path(), name, file, size, stamp)),
        }
    }
    found.sort_by(|a, b| a.date.total_cmp(&b.date).then_with(|| a.name.cmp(&b.name)));
    found
}

pub fn sync(m: &mut Machine) {
    let dir = photos_dir(m);
    let _ = std::fs::create_dir_all(&dir);
    let found = scan(&dir, &m.fw.photos.assets);
    m.fw.photos.polled = m.now_seconds();
    if !m.fw.photos.loaded {
        m.fs.add_system_dir(GUEST_DIR);
    }
    for a in &found {
        if !m.fw.photos.assets.iter().any(|b| b.file == a.file) {
            m.fs.add_system_file(&a.guest_path(), dir.join(&a.file));
        }
    }
    let first = !m.fw.photos.loaded;
    m.fw.photos.loaded = true;
    if found == m.fw.photos.assets {
        return;
    }
    let before = std::mem::replace(&mut m.fw.photos.assets, found);
    if !first {
        let after = m.fw.photos.assets.clone();
        super::photos::library_changed(m, &before, &after);
        super::assetslibrary::library_changed(m, &before, &after);
    }
}

pub fn assets(m: &mut Machine) -> Vec<Asset> {
    sync(m);
    m.fw.photos.assets.clone()
}

pub fn find(m: &mut Machine, uuid: &str) -> Option<Asset> {
    assets(m).into_iter().find(|a| a.uuid == uuid)
}

pub fn tick(m: &mut Machine) {
    if m.fw.photos.loaded && m.now_seconds() - m.fw.photos.polled >= POLL_INTERVAL {
        sync(m);
    }
}

pub fn uuid_in_url(url: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    query.split('&').find_map(|p| p.strip_prefix("id=")).map(|s| s.to_string())
}

fn next_name(dir: &Path, ext: &str) -> String {
    let used = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_ascii_uppercase();
                    n.strip_prefix("IMG_").and_then(|r| r.get(..4)).and_then(|d| d.parse::<u32>().ok())
                })
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    format!("IMG_{:04}.{ext}", used + 1)
}

pub fn save(m: &mut Machine, ext: &str, bytes: &[u8]) -> Result<Asset, String> {
    let dir = photos_dir(m);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let name = next_name(&dir, ext);
    let path = dir.join(&name);
    std::fs::write(&path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    sync(m);
    m.fw.photos.assets.iter().find(|a| a.file == name).cloned().ok_or_else(|| format!("{name} is not a readable photo or video"))
}

pub fn save_pixels(m: &mut Machine, d: &Decoded, orientation: u32) -> Result<Asset, String> {
    if d.has_alpha {
        let bytes = crate::uikit::png::encode(d.width, d.height, &d.rgba);
        return save(m, "PNG", &bytes);
    }
    if d.width == 0 || d.height == 0 || d.width > 65535 || d.height > 65535 {
        return Err(format!("cannot encode a {}x{} image", d.width, d.height));
    }
    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, 90);
    if orientation != 1 {
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        exif.extend_from_slice(&(orientation as u16).to_be_bytes());
        exif.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        enc.add_app_segment(1, &exif).map_err(|e| e.to_string())?;
    }
    enc.encode(&d.rgba, d.width as u16, d.height as u16, jpeg_encoder::ColorType::Rgba).map_err(|e| e.to_string())?;
    save(m, "JPG", &out)
}

pub fn save_video(m: &mut Machine, src: &Path) -> Result<Asset, String> {
    let bytes = std::fs::read(src).map_err(|e| format!("cannot read {}: {e}", src.display()))?;
    if probe_video(&bytes).is_none() {
        return Err("the movie has no playable video track".into());
    }
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("MOV").to_ascii_uppercase();
    save(m, &ext, &bytes)
}

pub fn pixels(m: &Machine, a: &Asset) -> Option<Decoded> {
    let bytes = std::fs::read(host_file(m, a)).ok()?;
    if !a.video {
        return crate::uikit::image::decode_image(&bytes).ok();
    }
    let tracks = super::movie::parse(&bytes).ok()?;
    let s = super::movie::still_of_tracks(&tracks, &bytes, 0.0, false).ok()??;
    Some(Decoded { width: s.width, height: s.height, rgba: s.rgba, has_alpha: false, gray: false })
}

pub fn upright_pixels(m: &Machine, a: &Asset) -> Option<Decoded> {
    pixels(m, a).map(|d| crate::uikit::image::orient_pixels(&d, a.ui_orientation()))
}

pub fn resample(d: &Decoded, crop: [u32; 4], nw: u32, nh: u32) -> Decoded {
    let [cx, cy, cw, ch] = crop;
    let (nw, nh) = (nw.max(1), nh.max(1));
    if [cx, cy, cw, ch] == [0, 0, d.width, d.height] && (nw, nh) == (d.width, d.height) {
        return Decoded { width: d.width, height: d.height, rgba: d.rgba.clone(), has_alpha: d.has_alpha, gray: d.gray };
    }
    let (cw, ch) = (cw.max(1), ch.max(1));
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let y0 = cy + (y as u64 * ch as u64 / nh as u64) as u32;
        let y1 = (cy + ((y as u64 + 1) * ch as u64).div_ceil(nh as u64) as u32).max(y0 + 1).min(d.height);
        for x in 0..nw {
            let x0 = cx + (x as u64 * cw as u64 / nw as u64) as u32;
            let x1 = (cx + ((x as u64 + 1) * cw as u64).div_ceil(nw as u64) as u32).max(x0 + 1).min(d.width);
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * d.width + sx) * 4) as usize;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += d.rgba[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (sum[c] + n / 2).checked_div(n).unwrap_or(0) as u8;
            }
        }
    }
    Decoded { width: nw, height: nh, rgba: out, has_alpha: d.has_alpha, gray: d.gray }
}

pub fn square_thumbnail(d: &Decoded, side: u32) -> Decoded {
    let s = d.width.min(d.height);
    let side = side.min(s);
    resample(d, [(d.width - s) / 2, (d.height - s) / 2, s, s], side, side)
}

pub fn fitted(d: &Decoded, max_w: u32, max_h: u32) -> Decoded {
    let (w, h) = super::movie::fitted_size(d.width, d.height, max_w, max_h);
    resample(d, [0, 0, d.width, d.height], w, h)
}

pub fn new_cg(m: &mut Machine, d: Decoded) -> Id {
    let o = super::cg::new_image(m, d);
    crate::objc::autorelease(m, o)
}

pub fn deliver_later(m: &mut Machine, request: i32) {
    if m.fw.photos.runner == 0 {
        m.fw.photos.runner = crate::dyld::host_fn_trampoline(m, "<Photos request delivery>", run_request);
    }
    let f = m.fw.photos.runner;
    crate::libc::dispatch::push_main(m, crate::foundation::runloop::MainWork::Function(f, request as u32));
}

fn run_request(m: &mut Machine) {
    let (id,): (i32,) = m.args();
    if let Some(r) = m.fw.photos.requests.remove(&id) {
        super::photos::deliver(m, id, r);
    }
}

pub fn cancel(m: &mut Machine, id: i32) {
    if let Some(r) = m.fw.photos.requests.remove(&id) {
        crate::objc::release(m, r.asset);
        crate::libc::blocks::release_block(m, r.handler);
    }
}

pub fn stop_cell(m: &mut Machine) -> GuestPtr {
    if m.fw.photos.stop_cell == 0 {
        m.fw.photos.stop_cell = m.alloc_static(4);
    }
    let c = m.fw.photos.stop_cell;
    m.mem_mut().write_u32(c, 0);
    c
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn jpeg(w: u16, h: u16, exif: u32) -> Vec<u8> {
        let rgba: Vec<u8> = (0..w as u32 * h as u32).flat_map(|i| [(i % 251) as u8, 40, 200, 255]).collect();
        let mut out = Vec::new();
        let mut enc = jpeg_encoder::Encoder::new(&mut out, 90);
        let mut seg = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        seg.extend_from_slice(&(exif as u16).to_le_bytes());
        seg.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        enc.add_app_segment(1, &seg).unwrap();
        enc.encode(&rgba, w, h, jpeg_encoder::ColorType::Rgba).unwrap();
        out
    }

    pub fn png(w: u32, h: u32) -> Vec<u8> {
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| [255, (i % 256) as u8, 0, 255]).collect();
        crate::uikit::png::encode(w, h, &rgba)
    }

    #[test]
    fn probes_dimensions_and_exif_orientation() {
        assert_eq!(probe_image(&png(7, 3)), Some((7, 3, 1)));
        assert_eq!(probe_image(&jpeg(16, 8, 6)), Some((16, 8, 6)));
        assert_eq!(probe_image(&jpeg(5, 9, 1)), Some((5, 9, 1)));
        assert_eq!(probe_image(b"GIF89a"), None);
        assert_eq!(uuid_in_url("assets-library://asset/asset.JPG?id=AB-CD&ext=JPG").as_deref(), Some("AB-CD"));
        assert_eq!((ui_orientation(6), exif_orientation(3)), (3, 6));
        let d = Decoded { width: 4, height: 2, rgba: (0..32).collect(), has_alpha: true, gray: false };
        let t = square_thumbnail(&d, 150);
        assert_eq!((t.width, t.height), (2, 2));
        assert_eq!(&t.rgba[0..4], &d.rgba[4..8]);
        let f = fitted(&d, 2, 2);
        assert_eq!((f.width, f.height), (2, 1));
    }
}
