use super::{relative, App};
use crate::compat;
use crate::covers;
use crate::images::{Art, Images};
use crate::issue;
use crate::library::{self, Entry, Status};
use crate::playtime::{self, PlayLog};
use crate::runner;
use crate::theme::{self, AMBER, BG, BUTTON_FG, FG, GREEN, LINE, MUTED, OUTLINE, PINK, PURPLE, SURFACE};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Rect, RichText, Stroke, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

const CARD_MIN_W: f32 = 290.0;
const CARD_H: f32 = 322.0;
const COVER_H: f32 = 132.0;
const GAP: f32 = 14.0;
const PAD: f32 = 14.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort {
    Recent,
    Name,
    Score,
    LastPlayed,
    PlayTime,
}

impl Sort {
    const ALL: [Sort; 5] = [Sort::Recent, Sort::Name, Sort::Score, Sort::LastPlayed, Sort::PlayTime];

    fn label(self) -> &'static str {
        match self {
            Sort::Recent => "Recent",
            Sort::Name => "Name",
            Sort::Score => "Compatibility",
            Sort::LastPlayed => "Last played",
            Sort::PlayTime => "Play time",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Show {
    All,
    Tested,
    Untested,
    Problems,
}

impl Show {
    const ALL: [Show; 4] = [Show::All, Show::Tested, Show::Untested, Show::Problems];

    fn label(self) -> &'static str {
        match self {
            Show::All => "All",
            Show::Tested => "Tested",
            Show::Untested => "Not tested",
            Show::Problems => "Problems",
        }
    }
}

enum Action {
    Play(usize),
    Details(usize),
    Remove(usize),
    Report(usize),
    Network(usize, bool),
    Device(usize, crate::devices::Device),
    DetectDevice(usize),
    BackupSaves(usize),
    RestoreSaves(usize),
}

pub struct Browse {
    pub images: Images,
    plays: PlayLog,
    sort: Sort,
    show: Show,
    logs: HashMap<PathBuf, bool>,
    issue_tx: Sender<String>,
    issue_rx: Receiver<String>,
    reporting: Option<PathBuf>,
}

impl Browse {
    pub fn new(ctx: &egui::Context, data: &Path) -> Browse {
        let (issue_tx, issue_rx) = channel();
        Browse { images: Images::new(ctx), plays: PlayLog::load(data), sort: Sort::Recent, show: Show::All, logs: HashMap::new(), issue_tx, issue_rx, reporting: None }
    }

    pub fn forget_logs(&mut self) {
        self.logs.clear();
    }

    pub fn forget_art(&mut self, data: &Path, e: &Entry) {
        if let Some(icon) = &e.icon {
            self.images.forget(icon);
        }
        let cover = covers::cover_file(data, &e.bundle_id);
        self.images.forget(&cover);
        self.images.forget_cover(&e.bundle_id);
        let _ = std::fs::remove_file(cover);
    }

    pub fn record_play(&mut self, data: &Path, bundle_id: &str, seconds: u64) -> Result<(), String> {
        self.plays.record(bundle_id, seconds, library::now());
        self.plays.save(data)
    }

    fn has_log(&mut self, e: &Entry, data: &Path) -> bool {
        *self.logs.entry(e.path.clone()).or_insert_with(|| e.log_path(data).exists())
    }
}

fn is_problem(s: &Status) -> bool {
    matches!(s, Status::Unsupported(_) | Status::Crashed(_) | Status::Damaged | Status::Encrypted)
}

fn arrange(entries: &[Entry], plays: &PlayLog, needle: &str, show: Show, sort: Sort, tested: impl Fn(&Entry) -> Option<Option<u8>>) -> Vec<usize> {
    let needle = needle.trim().to_lowercase();
    let mut keyed: Vec<(usize, Option<Option<u8>>)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| needle.is_empty() || e.name.to_lowercase().contains(&needle) || e.bundle_id.to_lowercase().contains(&needle))
        .map(|(i, e)| (i, tested(e)))
        .filter(|(i, t)| match show {
            Show::All => true,
            Show::Tested => t.is_some(),
            Show::Untested => t.is_none(),
            Show::Problems => is_problem(&entries[*i].status),
        })
        .collect();
    let name = |i: usize| entries[i].name.to_lowercase();
    keyed.sort_by(|(a, ta), (b, tb)| {
        let (ea, eb) = (&entries[*a], &entries[*b]);
        let primary = match sort {
            Sort::Recent => eb.recency().cmp(&ea.recency()),
            Sort::Name => std::cmp::Ordering::Equal,
            Sort::Score => {
                let rank = |t: &Option<Option<u8>>| t.map(|s| s.map(|v| v as i16).unwrap_or(-1)).unwrap_or(-2);
                rank(tb).cmp(&rank(ta))
            }
            Sort::LastPlayed => eb.last_played.cmp(&ea.last_played),
            Sort::PlayTime => plays.get(&eb.bundle_id).seconds.cmp(&plays.get(&ea.bundle_id).seconds),
        };
        primary.then_with(|| name(*a).cmp(&name(*b)))
    });
    keyed.into_iter().map(|(i, _)| i).collect()
}

fn score_color(score: u8) -> Color32 {
    match score {
        8..=10 => GREEN,
        5..=7 => PURPLE,
        3..=4 => AMBER,
        _ => PINK,
    }
}

fn issue_status(s: &Status) -> &'static str {
    match s {
        Status::Unsupported(_) => "Not supported yet",
        Status::Crashed(_) => "Stopped",
        Status::Encrypted => "Encrypted file",
        Status::Damaged => "Damaged file",
        Status::New | Status::Played => "It runs, but something is wrong",
    }
}

fn fallback_summary(s: &Status) -> Option<String> {
    match s {
        Status::Unsupported(m) => Some(format!("Needs {m}")),
        Status::Crashed(c) => Some(c.clone()),
        Status::Damaged => Some("The app file is damaged (its code does not match its headers)".into()),
        Status::Encrypted => Some("The executable is FairPlay-encrypted; a decrypted copy is required".into()),
        Status::New | Status::Played => None,
    }
}

fn problem_for(e: &Entry, log: &str, system: String) -> issue::Problem {
    let (summary, missing) = if is_problem(&e.status) && !log.trim().is_empty() {
        let r = runner::analyze(log);
        (Some(r.summary), r.missing)
    } else {
        (fallback_summary(&e.status), Vec::new())
    };
    issue::Problem { name: e.name.clone(), bundle_id: e.bundle_id.clone(), version: e.version.clone(), min_os: e.min_os.clone(), status: issue_status(&e.status).to_string(), summary, missing, system }
}

fn shade(c: Color32, k: f32) -> Color32 {
    let f = |x: u8, base: u8| (base as f32 + (x as f32 - base as f32) * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r(), BG.r()), f(c.g(), BG.g()), f(c.b(), BG.b()))
}

fn vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

fn fill_uv(texture: Vec2, target: Vec2) -> Rect {
    let (a, c) = (texture.x / texture.y.max(1.0), target.x / target.y.max(1.0));
    if a > c {
        let w = c / a;
        Rect::from_min_max(egui::pos2((1.0 - w) / 2.0, 0.0), egui::pos2((1.0 + w) / 2.0, 1.0))
    } else {
        let h = a / c;
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, h))
    }
}

fn pill(ui: &mut egui::Ui, text: &str, selected: bool) -> egui::Response {
    let label = theme::caps(text, 10.5).color(if selected { BUTTON_FG } else { FG });
    let b = egui::Button::new(label).fill(if selected { FG } else { Color32::TRANSPARENT }).stroke(if selected { Stroke::NONE } else { Stroke::new(1.0_f32, OUTLINE) }).corner_radius(255).min_size(Vec2::new(0.0, 28.0));
    ui.add(b)
}

fn badge(ui: &mut egui::Ui, cover: Rect, m: Option<compat::Match<'static>>) {
    let (text, fill, color, stroke, dot) = match m.and_then(|m| m.game.score.map(|s| (m, s))) {
        Some((_, s)) => (format!("{s}/10"), FG, BUTTON_FG, Stroke::NONE, Some(score_color(s))),
        None if m.is_some() => ("TESTED".to_string(), Color32::from_rgba_unmultiplied(3, 3, 8, 210), FG, Stroke::new(1.0_f32, OUTLINE), None),
        None => ("NOT TESTED YET".to_string(), Color32::from_rgba_unmultiplied(3, 3, 8, 210), MUTED, Stroke::new(1.0_f32, OUTLINE), None),
    };
    let size = if m.is_some_and(|m| m.game.score.is_some()) { 13.0 } else { 10.0 };
    let galley = ui.painter().layout_no_wrap(text, egui::FontId::new(size, theme::label()), color);
    let extra = if dot.is_some() { 12.0 } else { 0.0 };
    let r = Rect::from_min_size(egui::pos2(cover.right() - galley.size().x - extra - 32.0, cover.top() + 10.0), galley.size() + Vec2::new(22.0 + extra, 10.0));
    ui.painter().rect(r, 255.0, fill, stroke, egui::StrokeKind::Inside);
    if let Some(c) = dot {
        ui.painter().circle_filled(egui::pos2(r.left() + 13.0, r.center().y), 3.5, c);
    }
    ui.painter().galley(egui::pos2(r.center().x - galley.size().x / 2.0 + extra / 2.0, r.center().y - galley.size().y / 2.0), galley, color);
    let tip = match m {
        Some(m) if m.exact => format!("Compatibility from the AppEmulon test list: {} (version {})", if m.game.status.is_empty() { "tested" } else { &m.game.status }, m.game.version),
        Some(m) => format!("Compatibility from the AppEmulon test list for version {} (yours is a different version): {}", m.game.version, if m.game.status.is_empty() { "tested" } else { &m.game.status }),
        None => "This game is not in the AppEmulon test list yet".to_string(),
    };
    ui.interact(r, ui.id().with(("badge", cover.min.x as i32, cover.min.y as i32)), egui::Sense::hover()).on_hover_text(tip);
}

impl App {
    pub(super) fn grid(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.browse.images.receive(&ctx);
        while let Ok(url) = self.browse.issue_rx.try_recv() {
            ctx.open_url(egui::OpenUrl::new_tab(url));
            self.browse.reporting = None;
        }
        let tested = |e: &Entry| compat::lookup(&e.bundle_id, &e.version).map(|m| m.game.score);
        let order = arrange(&self.entries, &self.browse.plays, &self.filter, self.browse.show, self.browse.sort, tested);
        self.toolbar(ui, order.len());
        let mut action = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(6.0);
            if order.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("NO GAME MATCHES").family(theme::title()).size(18.0).color(FG));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Try another search or filter.").size(14.0).color(MUTED));
                });
                return;
            }
            let avail = ui.available_width();
            let cols = (((avail + GAP) / (CARD_MIN_W + GAP)).floor() as usize).max(1);
            let w = ((avail - GAP * (cols - 1) as f32) / cols as f32).floor();
            for row in order.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for &i in row {
                        if let Some(a) = self.card(ui, i, w) {
                            action = Some(a);
                        }
                    }
                });
                ui.add_space(GAP - ui.spacing().item_spacing.y);
            }
            ui.add_space(8.0);
        });
        match action {
            Some(Action::Play(i)) => self.launch_choice = Some(i),
            Some(Action::Details(i)) => self.show_details(i),
            Some(Action::Report(i)) => self.report_problem(i, &ctx),
            Some(Action::Remove(i)) => {
                if self.running.is_none() {
                    self.entries.remove(i);
                    self.save();
                }
            }
            Some(Action::Device(i, d)) => {
                if let Some(id) = self.entries.get(i).map(|e| e.bundle_id.clone()) {
                    if let Err(e) = self.devices.set(&id, d) {
                        self.notice = Some(e);
                    }
                }
            }
            Some(Action::DetectDevice(i)) => {
                if let Some(e) = self.entries.get_mut(i) {
                    e.universal = Some(crate::devices::is_universal(&e.path).unwrap_or(false));
                    self.save();
                }
            }
            Some(Action::BackupSaves(i)) => self.backup_saves(i),
            Some(Action::RestoreSaves(i)) => self.restore_saves(i),
            Some(Action::Network(i, on)) => {
                if let Some(id) = self.entries.get(i).map(|e| e.bundle_id.clone()) {
                    if let Err(e) = self.network.set(&id, on) {
                        self.notice = Some(e);
                    }
                }
            }
            None => {}
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, shown: usize) {
        ui.add_space(14.0);
        let counts: Vec<usize> = Show::ALL
            .iter()
            .map(|s| match s {
                Show::All => self.entries.len(),
                Show::Tested => self.entries.iter().filter(|e| compat::lookup(&e.bundle_id, &e.version).is_some()).count(),
                Show::Untested => self.entries.iter().filter(|e| compat::lookup(&e.bundle_id, &e.version).is_none()).count(),
                Show::Problems => self.entries.iter().filter(|e| is_problem(&e.status)).count(),
            })
            .collect();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (s, n) in Show::ALL.iter().zip(counts) {
                if pill(ui, &format!("{}  {n}", s.label()), self.browse.show == *s).clicked() {
                    self.browse.show = *s;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let sort = &mut self.browse.sort;
                ui.allocate_ui_with_layout(Vec2::new(170.0, 30.0), Layout::top_down(Align::Min), |ui| {
                    egui::ComboBox::from_id_salt("sort-games").width(170.0).selected_text(theme::caps(sort.label(), 10.5).color(FG)).show_ui(ui, |ui| {
                        for s in Sort::ALL {
                            ui.selectable_value(sort, s, s.label());
                        }
                    });
                });
                ui.label(theme::caps("Sort by", 10.0).color(MUTED));
                if shown != self.entries.len() {
                    ui.label(theme::caps(&format!("{shown} shown"), 10.0).color(MUTED));
                }
            });
        });
        ui.add_space(8.0);
    }

    fn cover_art(&mut self, e: &Entry) -> (Option<Art>, bool) {
        if let Some(icon) = &e.icon {
            return (self.browse.images.get(icon), false);
        }
        let out = covers::cover_file(&self.data, &e.bundle_id);
        let found = self.browse.images.cover(&e.bundle_id, &e.path, &library::work_dir(&self.data), out);
        (found.and_then(|p| self.browse.images.get(&p)), true)
    }

    fn card(&mut self, ui: &mut egui::Ui, i: usize, w: f32) -> Option<Action> {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, CARD_H), egui::Sense::hover());
        if !ui.is_rect_visible(rect) {
            return None;
        }
        let e = self.entries[i].clone();
        let playing = self.running.as_ref().is_some_and(|r| r.index == i);
        let hovered = ui.rect_contains_pointer(rect);
        let (art, launch_image) = self.cover_art(&e);
        let m = compat::lookup(&e.bundle_id, &e.version);
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 18.0, SURFACE);
        let cover = Rect::from_min_size(rect.min, Vec2::new(w, COVER_H));
        let top = CornerRadius { nw: 18, ne: 18, sw: 0, se: 0 };
        let fade = Rect::from_min_max(egui::pos2(cover.left(), cover.top() + COVER_H * 0.4), cover.max);
        match &art {
            Some(a) if launch_image => {
                egui::Image::new((a.texture.id(), cover.size())).uv(fill_uv(a.texture.size_vec2(), cover.size())).corner_radius(top).paint_at(ui, cover);
                vertical_gradient(&painter, fade, Color32::TRANSPARENT, SURFACE);
            }
            Some(a) => {
                painter.rect_filled(cover, top, shade(a.tint, 0.55));
                vertical_gradient(&painter, fade, Color32::TRANSPARENT, SURFACE);
                let icon = Rect::from_center_size(cover.center() + Vec2::new(0.0, 4.0), Vec2::splat(88.0));
                painter.rect_filled(icon.translate(Vec2::new(0.0, 5.0)).expand(3.0), 22.0, Color32::from_black_alpha(110));
                egui::Image::new((a.texture.id(), icon.size())).corner_radius(20).paint_at(ui, icon);
            }
            None => {
                painter.rect_filled(cover, top, OUTLINE.gamma_multiply(0.5));
                vertical_gradient(&painter, fade, Color32::TRANSPARENT, SURFACE);
                painter.text(cover.center(), egui::Align2::CENTER_CENTER, e.name.chars().next().unwrap_or('?').to_uppercase().to_string(), egui::FontId::new(46.0, theme::title()), Color32::WHITE);
            }
        }
        badge(ui, cover, m);
        let border = if playing {
            Stroke::new(1.5_f32, FG)
        } else if hovered {
            Stroke::new(1.0_f32, FG.gamma_multiply(0.45))
        } else {
            Stroke::new(1.0_f32, LINE)
        };
        painter.rect_stroke(rect, 18.0, border, egui::StrokeKind::Inside);

        let body = Rect::from_min_max(egui::pos2(rect.left() + PAD, cover.bottom() + 8.0), egui::pos2(rect.right() - PAD, rect.bottom() - PAD - 42.0));
        let mut info = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)).id_salt(("card-body", i)));
        info.set_clip_rect(body.intersect(ui.clip_rect()));
        info.spacing_mut().item_spacing.y = 5.0;
        info.add(egui::Label::new(RichText::new(&e.name).size(18.0).strong().color(FG)).truncate()).on_hover_text(&e.bundle_id);
        let mut meta = Vec::new();
        if !e.version.is_empty() {
            meta.push(format!("Version {}", e.version));
        }
        if !e.min_os.is_empty() {
            meta.push(format!("iOS {}+", e.min_os));
        }
        info.add(egui::Label::new(theme::caps(&meta.join("  ·  "), 10.0).color(MUTED)).truncate());
        let compat_line = match m {
            Some(m) if m.exact => RichText::new(if m.game.status.is_empty() { "Tested with this version".to_string() } else { m.game.status.clone() }).color(FG),
            Some(m) => RichText::new(format!("{}  ·  tested with version {}", if m.game.status.is_empty() { "Tested" } else { &m.game.status }, m.game.version)).color(MUTED),
            None => RichText::new("No compatibility report yet").color(MUTED),
        };
        info.add(egui::Label::new(compat_line.size(13.0)).truncate());
        info.horizontal(|ui| {
            let checking = self.checking.contains(&e.path);
            Self::status_chip(ui, &e, checking);
            if let Some(t) = Self::status_text(&e).filter(|_| !checking) {
                ui.add(egui::Label::new(RichText::new(t).size(12.5).color(MUTED)).truncate());
            }
        });
        let play = self.browse.plays.get(&e.bundle_id);
        let sessions = if play.sessions == 1 { "1 session".to_string() } else { format!("{} sessions", play.sessions) };
        let played = match (play.seconds, e.last_played) {
            (0, 0) => "Never played".to_string(),
            (0, _) if e.status == Status::Played => "Play time not recorded yet".to_string(),
            (0, t) => format!("Last played {}", relative(t)),
            (s, t) if t == 0 || e.status == Status::Played => format!("{} played  ·  {sessions}", playtime::duration(s)),
            (s, t) => format!("{} played  ·  last {}", playtime::duration(s), relative(t)),
        };
        info.add(egui::Label::new(RichText::new(played).size(12.5).color(MUTED)).truncate());

        let bar = Rect::from_min_max(egui::pos2(rect.left() + PAD, rect.bottom() - PAD - 36.0), egui::pos2(rect.right() - PAD, rect.bottom() - PAD));
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(Layout::left_to_right(Align::Center)).id_salt(("card-bar", i)));
        row.spacing_mut().item_spacing.x = 8.0;
        let mut action = None;
        let can_play = self.running.is_none() && e.status != Status::Encrypted;
        let label = if playing { "Running" } else { "▶  Launch" };
        if row.add_enabled(can_play, theme::primary(label).min_size(Vec2::new(0.0, 36.0))).clicked() {
            action = Some(Action::Play(i));
        }
        if playing {
            theme::spinner(&mut row, 22.0);
        }
        let reporting = self.browse.reporting.as_ref() == Some(&e.path);
        let report = row.add_enabled(!reporting, theme::secondary("Report").min_size(Vec2::new(0.0, 36.0)));
        if report.on_hover_text("Report a problem with this game on GitHub (opens your browser with the details filled in)").clicked() {
            action = Some(Action::Report(i));
        }
        let has_log = self.browse.has_log(&e, &self.data);
        let busy = self.running.is_some();
        egui::menu::menu_custom_button(&mut row, theme::secondary("•••").min_size(Vec2::new(0.0, 36.0)), |ui| {
            ui.set_min_width(170.0);
            if ui.add_enabled(has_log, egui::Button::new("Details")).on_disabled_hover_text("No log yet: launch the game first").clicked() {
                action = Some(Action::Details(i));
                ui.close_menu();
            }
            let mut online = self.network.allowed(&e.bundle_id);
            if theme::checkbox(ui, &mut online, "Allow internet access").on_hover_text("On by default: the game can reach its servers through this PC. Turn it off to make the game see a device without internet (takes effect at the next launch).").changed() {
                action = Some(Action::Network(i, online));
            }
            match e.universal {
                Some(true) => {
                    use crate::devices::Device;
                    ui.separator();
                    ui.label("Play as");
                    let mut chosen = self.devices.get(&e.bundle_id);
                    let ipad = ui.radio_value(&mut chosen, Device::IPad, "iPad").on_hover_text("The default: the game sees an iPad and uses its iPad screens and art (takes effect at the next launch)");
                    let iphone = ui.radio_value(&mut chosen, Device::IPhone, "iPhone").on_hover_text("The game sees an iPhone 4S and uses its iPhone screens and art (takes effect at the next launch)");
                    if ipad.changed() || iphone.changed() {
                        action = Some(Action::Device(i, chosen));
                    }
                    ui.separator();
                }
                Some(false) => {}
                None => action = Some(Action::DetectDevice(i)),
            }
            if ui.button("Back up saves").on_hover_text("Save this game's Documents and Library folders to a .zip file").clicked() {
                action = Some(Action::BackupSaves(i));
                ui.close_menu();
            }
            if ui.add_enabled(!busy, egui::Button::new("Restore saves")).on_hover_text("Replace this game's Documents and Library folders with a backup").on_disabled_hover_text("Close the running game first").clicked() {
                action = Some(Action::RestoreSaves(i));
                ui.close_menu();
            }
            if ui.add_enabled(!busy, egui::Button::new("Remove from library")).on_hover_text("Your .ipa file is kept").clicked() {
                action = Some(Action::Remove(i));
                ui.close_menu();
            }
        });
        action
    }

    fn backup_saves(&mut self, i: usize) {
        let Some(e) = self.entries.get(i).cloned() else { return };
        let name = format!("{} saves.zip", crate::library::sanitize(&e.name));
        let Some(dest) = rfd::FileDialog::new().add_filter("Zip archive", &["zip"]).set_file_name(name).set_title("Back up saves").save_file() else { return };
        self.notice = Some(match crate::saves::backup(&self.data, &e.bundle_id, &dest) {
            Ok(n) => format!("Backed up {n} saved files of {} to {}", e.name, dest.display()),
            Err(err) => format!("Could not back up the saves of {}: {err}", e.name),
        });
    }

    fn restore_saves(&mut self, i: usize) {
        if self.running.is_some() {
            return;
        }
        let Some(e) = self.entries.get(i).cloned() else { return };
        let Some(src) = rfd::FileDialog::new().add_filter("Zip archive", &["zip"]).set_title("Restore saves").pick_file() else { return };
        let confirm = rfd::MessageDialog::new()
            .set_title("Restore saves")
            .set_description(format!("Replace the saved data of {} with {}? Its current Documents and Library folders are deleted.", e.name, src.display()))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if confirm != rfd::MessageDialogResult::Yes {
            return;
        }
        self.notice = Some(match crate::saves::restore(&self.data, &e.bundle_id, &src) {
            Ok(n) => format!("Restored {n} saved files of {}", e.name),
            Err(err) => format!("Could not restore the saves of {}: {err}", e.name),
        });
    }

    fn report_problem(&mut self, i: usize, ctx: &egui::Context) {
        let Some(e) = self.entries.get(i).cloned() else { return };
        let log_path = e.log_path(&self.data);
        let tx = self.browse.issue_tx.clone();
        let ctx = ctx.clone();
        self.browse.reporting = Some(e.path.clone());
        std::thread::spawn(move || {
            let log = std::fs::read_to_string(&log_path).unwrap_or_default();
            let (homes, users) = issue::local_identity();
            let url = issue::url(&problem_for(&e, &log, issue::system()), &homes, &users);
            let _ = tx.send(url);
            ctx.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{arrange, fill_uv, problem_for, Show, Sort};
    use crate::library::{Entry, Status};
    use crate::playtime::PlayLog;
    use eframe::egui::Vec2;
    use std::path::PathBuf;

    fn entry(name: &str, id: &str, added: u64, last: u64, status: Status) -> Entry {
        Entry { path: PathBuf::from(format!("{name}.ipa")), name: name.into(), bundle_id: id.into(), version: "1.0".into(), min_os: "3.0".into(), icon: None, added, last_played: last, status, checked_with: String::new(), universal: None }
    }

    fn library() -> Vec<Entry> {
        vec![
            entry("Zeta", "com.z", 10, 0, Status::New),
            entry("alpha", "com.a", 20, 500, Status::Played),
            entry("Mid", "com.m", 30, 100, Status::Crashed("boom".into())),
        ]
    }

    fn tested(e: &Entry) -> Option<Option<u8>> {
        match e.bundle_id.as_str() {
            "com.z" => Some(Some(9)),
            "com.m" => Some(None),
            _ => None,
        }
    }

    #[test]
    fn sorts() {
        let lib = library();
        let mut plays = PlayLog::default();
        plays.record("com.z", 600, 1);
        plays.record("com.m", 60, 1);
        assert_eq!(arrange(&lib, &plays, "", Show::All, Sort::Name, tested), vec![1, 2, 0]);
        assert_eq!(arrange(&lib, &plays, "", Show::All, Sort::Recent, tested), vec![1, 2, 0]);
        assert_eq!(arrange(&lib, &plays, "", Show::All, Sort::Score, tested), vec![0, 2, 1]);
        assert_eq!(arrange(&lib, &plays, "", Show::All, Sort::LastPlayed, tested), vec![1, 2, 0]);
        assert_eq!(arrange(&lib, &plays, "", Show::All, Sort::PlayTime, tested), vec![0, 2, 1]);
    }

    #[test]
    fn filters() {
        let lib = library();
        let plays = PlayLog::default();
        assert_eq!(arrange(&lib, &plays, "ALP", Show::All, Sort::Name, tested), vec![1]);
        assert_eq!(arrange(&lib, &plays, "com.", Show::Tested, Sort::Name, tested), vec![2, 0]);
        assert_eq!(arrange(&lib, &plays, "", Show::Untested, Sort::Name, tested), vec![1]);
        assert_eq!(arrange(&lib, &plays, "", Show::Problems, Sort::Name, tested), vec![2]);
        assert!(arrange(&lib, &plays, "nothing", Show::All, Sort::Name, tested).is_empty());
    }

    #[test]
    fn report_uses_the_log() {
        let lib = library();
        let p = problem_for(&lib[2], "appemulon: guest crash: called unimplemented function _mach_port_allocate from 0x385101\n", "AppEmulon".into());
        assert_eq!(p.status, "Stopped");
        assert_eq!(p.missing, vec!["Function mach_port_allocate()".to_string()]);
        let p = problem_for(&lib[2], "", "AppEmulon".into());
        assert_eq!(p.summary.as_deref(), Some("boom"));
        let p = problem_for(&lib[1], "anything", "AppEmulon".into());
        assert_eq!(p.status, "It runs, but something is wrong");
        assert!(p.summary.is_none() && p.missing.is_empty());
    }

    #[test]
    fn cover_crop() {
        let uv = fill_uv(Vec2::new(200.0, 100.0), Vec2::new(100.0, 100.0));
        assert_eq!((uv.min.x, uv.max.x, uv.min.y, uv.max.y), (0.25, 0.75, 0.0, 1.0));
        let uv = fill_uv(Vec2::new(100.0, 200.0), Vec2::new(100.0, 100.0));
        assert_eq!((uv.min.x, uv.max.x, uv.min.y, uv.max.y), (0.0, 1.0, 0.0, 0.5));
    }
}
