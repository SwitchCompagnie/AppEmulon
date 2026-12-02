use super::{relative, App};
use crate::theme::{self, FG, LINE, MUTED, OUTLINE, PURPLE};
use crate::update::{Phase, Release};
use eframe::egui::{self, Vec2};

fn dismiss(ui: &mut egui::Ui, hint: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
    let hot = resp.hovered();
    if hot {
        ui.painter().circle_filled(r.center(), 11.0, theme::SURFACE_HOVER);
    }
    let c = r.center();
    let k = 4.0;
    let stroke = egui::Stroke::new(1.6_f32, if hot { FG } else { MUTED });
    ui.painter().line_segment([c + Vec2::new(-k, -k), c + Vec2::new(k, k)], stroke);
    ui.painter().line_segment([c + Vec2::new(-k, k), c + Vec2::new(k, -k)], stroke);
    resp.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn link(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let id = ui.next_auto_id();
    let hot = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    ui.add(egui::Label::new(theme::caps(text, 10.5).color(if hot { FG } else { MUTED }).underline()).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn progress_bar(ui: &mut egui::Ui, fraction: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(120.0, 6.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 3.0, LINE);
    let mut done = r;
    done.set_width(r.width() * fraction.clamp(0.0, 1.0));
    ui.painter().rect_filled(done, 3.0, FG);
}

fn accent_dot(ui: &mut egui::Ui) {
    let (dot, _) = ui.allocate_exact_size(Vec2::splat(6.0), egui::Sense::hover());
    ui.painter().circle_filled(dot.center(), 3.0, PURPLE);
}

fn pill(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(FG.gamma_multiply(0.05)).stroke(egui::Stroke::new(1.0_f32, OUTLINE)).corner_radius(255).inner_margin(egui::Margin { left: 12, right: 4, top: 3, bottom: 3 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        add(ui);
    });
}

impl App {
    pub(super) fn update_corner(&mut self, ui: &mut egui::Ui, offer: Option<Release>) {
        let mut open: Option<String> = None;
        let mut start = false;
        let mut idle = false;
        let mut skip = false;
        let mut check = false;
        let running = self.running.is_some();
        match (&self.updater.phase, offer) {
            (Phase::Downloading { version, done, total }, _) => {
                let fraction = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
                pill(ui, |ui| {
                    ui.add_space(8.0);
                    ui.label(theme::caps(&format!("{:.0}%", fraction * 100.0), 10.5).color(FG));
                    progress_bar(ui, fraction);
                    ui.label(theme::caps(&format!("Downloading {version}"), 10.5).color(MUTED));
                });
            }
            (Phase::Failed(error), offer) => {
                pill(ui, |ui| {
                    idle = dismiss(ui, "Hide");
                    start = ui.add_enabled(!running, theme::secondary("Retry").min_size(Vec2::new(0.0, 26.0))).clicked();
                    if let Some(r) = &offer {
                        if link(ui, "What's new").clicked() {
                            open = Some(r.page.clone());
                        }
                    }
                    ui.label(theme::caps("Update failed", 10.5).color(FG)).on_hover_text(error.as_str());
                });
            }
            (Phase::Waiting(message), _) => {
                pill(ui, |ui| {
                    idle = dismiss(ui, "Hide");
                    ui.label(egui::RichText::new(message.as_str()).size(13.0).color(FG));
                    accent_dot(ui);
                });
            }
            (Phase::Idle | Phase::Checking { .. }, Some(release)) => {
                pill(ui, |ui| {
                    skip = dismiss(ui, "Skip this version");
                    start = ui.add_enabled(!running, theme::primary_small("Update")).on_disabled_hover_text("Stop the game to update").clicked();
                    if link(ui, "What's new").clicked() {
                        open = Some(release.page.clone());
                    }
                    ui.label(theme::caps(&format!("AppEmulon {} is available", release.version_text()), 10.5).color(FG));
                    accent_dot(ui);
                });
            }
            (Phase::Checking { manual: true }, None) => {
                ui.label(theme::caps("Checking…", 10.5).color(MUTED));
                theme::spinner(ui, 14.0);
            }
            (Phase::Idle | Phase::Checking { manual: false }, None) => {
                let text = match &self.updater.note {
                    Some((note, _)) => note.clone(),
                    None => format!("v{}", self.updater.current()),
                };
                let hint = match (&self.updater.check_error, self.updater.checked_at()) {
                    (Some(e), _) => format!("Check for updates\nCouldn't check: {e}"),
                    (None, 0) => "Check for updates".to_string(),
                    (None, t) => format!("Check for updates\nLast checked {}", relative(t)),
                };
                check = link(ui, &text).on_hover_text(hint).clicked();
            }
        }
        let ctx = ui.ctx().clone();
        if idle {
            self.updater.phase = Phase::Idle;
        }
        if skip {
            self.updater.skip();
        }
        if check {
            let c = ctx.clone();
            self.updater.check(true, move || c.request_repaint());
        }
        if start {
            let c = ctx.clone();
            if let Some(url) = self.updater.start(move || c.request_repaint()) {
                open = Some(url);
            }
        }
        if let Some(url) = open {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
    }
}

