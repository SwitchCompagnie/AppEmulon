use crate::Machine;
use std::path::PathBuf;

const GIVE_UP_FRAMES: u64 = 900;
const EVERY: u64 = 8;

#[derive(Default, Clone)]
pub struct ScreenWatch {
    pub first_shot: Option<PathBuf>,
    pub confirm_shot: Option<PathBuf>,
    pub confirm_after: f64,
    first: Option<(u32, u32, Vec<u8>)>,
}

impl ScreenWatch {
    pub fn new(first_shot: Option<PathBuf>, confirm_shot: Option<PathBuf>, confirm_after: f64) -> Self {
        ScreenWatch { first_shot, confirm_shot, confirm_after, first: None }
    }

    fn active(&self) -> bool {
        self.first_shot.is_some() || self.confirm_shot.is_some()
    }
}

pub(super) fn on_present(m: &mut Machine) {
    if !m.options.watch.active() || m.options.frames_presented % EVERY != 1 {
        return;
    }
    if m.options.watch.first.is_none() {
        if m.options.frames_presented > GIVE_UP_FRAMES {
            m.options.watch = ScreenWatch::default();
            return;
        }
        let (w, h, px) = super::eagl::read_frame(m);
        if !crate::uikit::png::has_content(&px) {
            return;
        }
        if let Some(path) = m.options.watch.first_shot.take() {
            let _ = std::fs::write(path, crate::uikit::png::encode(w, h, &px));
        }
        if m.options.watch.confirm_shot.is_some() {
            m.options.watch.first = Some((w, h, px));
        }
        return;
    }
    let now = m.script_time().unwrap_or_else(|| m.now_seconds());
    if now < m.options.watch.confirm_after {
        return;
    }
    let (w, h, px) = super::eagl::read_frame(m);
    let changed = m.options.watch.first.as_ref().is_some_and(|(fw, fh, first)| (*fw, *fh) != (w, h) || crate::uikit::png::frames_differ(first, &px, w, h));
    if !changed || !crate::uikit::png::has_content(&px) {
        return;
    }
    if let Some(path) = m.options.watch.confirm_shot.take() {
        let _ = std::fs::write(path, crate::uikit::png::encode(w, h, &px));
    }
    crate::diag::stop(m, &format!("a changed screen was confirmed after {now:.1} s"));
}
