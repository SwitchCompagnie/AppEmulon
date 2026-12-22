use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(Clone)]
pub struct Art {
    pub texture: TextureHandle,
    pub tint: Color32,
}

enum Slot {
    Pending,
    Done(Option<Art>),
}

struct Decoded {
    path: PathBuf,
    image: Option<(ColorImage, Color32)>,
}

struct CoverJob {
    key: String,
    app: PathBuf,
    work: PathBuf,
    out: PathBuf,
}

pub struct Images {
    slots: HashMap<PathBuf, Slot>,
    jobs: Sender<PathBuf>,
    done: Receiver<Decoded>,
    covers: HashMap<String, Option<PathBuf>>,
    cover_jobs: Sender<CoverJob>,
    cover_done: Receiver<(String, Option<PathBuf>)>,
}

pub fn average(rgba: &[u8]) -> Color32 {
    let mut acc = [0u64; 3];
    let mut weight = 0u64;
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3] as u64;
        for c in 0..3 {
            acc[c] += px[c] as u64 * a;
        }
        weight += a;
    }
    if weight == 0 {
        return Color32::from_rgb(40, 40, 60);
    }
    Color32::from_rgb((acc[0] / weight) as u8, (acc[1] / weight) as u8, (acc[2] / weight) as u8)
}

fn decode(path: &Path) -> Option<(ColorImage, Color32)> {
    let (w, h, rgba) = appemulon_runtime::decode_png(&std::fs::read(path).ok()?)?;
    Some((ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba), average(&rgba)))
}

impl Images {
    pub fn new(ctx: &egui::Context) -> Images {
        let (jobs, job_rx) = channel::<PathBuf>();
        let (done_tx, done) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            for path in job_rx {
                let image = decode(&path);
                if done_tx.send(Decoded { path, image }).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        let (cover_jobs, cover_rx) = channel::<CoverJob>();
        let (cover_tx, cover_done) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            for job in cover_rx {
                let made = crate::covers::make_cover(&job.app, &job.work, &job.out);
                if cover_tx.send((job.key, made)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        Images { slots: HashMap::new(), jobs, done, covers: HashMap::new(), cover_jobs, cover_done }
    }

    pub fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(d) = self.done.try_recv() {
            let art = d.image.map(|(img, tint)| {
                let options = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
                Art { texture: ctx.load_texture(d.path.to_string_lossy(), img, options), tint }
            });
            if matches!(self.slots.get(&d.path), Some(Slot::Pending)) {
                self.slots.insert(d.path, Slot::Done(art));
            }
        }
        while let Ok((key, path)) = self.cover_done.try_recv() {
            self.covers.insert(key, path);
        }
    }

    pub fn get(&mut self, path: &Path) -> Option<Art> {
        match self.slots.get(path) {
            Some(Slot::Done(art)) => art.clone(),
            Some(Slot::Pending) => None,
            None => {
                self.slots.insert(path.to_path_buf(), Slot::Pending);
                let _ = self.jobs.send(path.to_path_buf());
                None
            }
        }
    }

    pub fn cover(&mut self, key: &str, app: &Path, work: &Path, out: PathBuf) -> Option<PathBuf> {
        if let Some(found) = self.covers.get(key) {
            return found.clone();
        }
        self.covers.insert(key.to_string(), None);
        let _ = self.cover_jobs.send(CoverJob { key: key.to_string(), app: app.to_path_buf(), work: work.to_path_buf(), out });
        None
    }

    pub fn forget(&mut self, path: &Path) {
        self.slots.remove(path);
    }

    pub fn forget_cover(&mut self, key: &str) {
        self.covers.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::average;
    use eframe::egui::Color32;

    #[test]
    fn average_ignores_transparent_pixels() {
        let rgba = [255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 255];
        assert_eq!(average(&rgba), Color32::from_rgb(127, 127, 0));
        assert_eq!(average(&[1, 2, 3, 0]), Color32::from_rgb(40, 40, 60));
    }
}
