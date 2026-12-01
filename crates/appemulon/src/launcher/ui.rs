use crate::library::{self, Entry, Status};
use crate::runner::{self, Finished, Report, Running};
use crate::theme::{self, AMBER, BG, FG, GREEN, LINE, MUTED, PINK, PURPLE, SURFACE};
use eframe::egui::{self, Align, Color32, Layout, RichText, TextureHandle, Vec2};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

type ImportResult = Result<Entry, (PathBuf, String)>;

struct CheckResult {
    path: PathBuf,
    ok: bool,
    log: String,
}

struct ReportView {
    name: String,
    report: Report,
    log: String,
}

pub struct App {
    data: PathBuf,
    entries: Vec<Entry>,
    icons: HashMap<PathBuf, Option<TextureHandle>>,
    importing: usize,
    tx: Sender<ImportResult>,
    rx: Receiver<ImportResult>,
    running: Option<Running>,
    report: Option<ReportView>,
    notice: Option<String>,
    filter: String,
    capture: Option<(PathBuf, u32)>,
    pending_play: Option<PathBuf>,
    logo: Option<TextureHandle>,
    checking: HashSet<PathBuf>,
    check_tx: Sender<CheckResult>,
    check_rx: Receiver<CheckResult>,
    signature: String,
    copied: Option<(u8, f64)>,
    launch_choice: Option<usize>,
    phone_view: bool,
    tilt_angle: u32,
    render_scale: u32,
}

const DEFAULT_TILT: u32 = 30;
const RENDER_SCALES: [u32; 4] = [1, 2, 3, 4];

fn display_file(data: &std::path::Path) -> PathBuf {
    data.join("display.txt")
}

fn load_render_scale(data: &std::path::Path) -> u32 {
    std::fs::read_to_string(display_file(data))
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("render_scale=").and_then(|v| v.trim().parse().ok())))
        .filter(|v| RENDER_SCALES.contains(v))
        .unwrap_or(1)
}

fn controls_file(data: &std::path::Path) -> PathBuf {
    data.join("controls.txt")
}

fn load_tilt(data: &std::path::Path) -> u32 {
    std::fs::read_to_string(controls_file(data))
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("tilt_angle=").and_then(|v| v.trim().parse().ok())))
        .filter(|v| (10..=60).contains(v))
        .unwrap_or(DEFAULT_TILT)
}

fn modal_frame() -> egui::Frame {
    egui::Frame::new().fill(SURFACE).stroke(egui::Stroke::new(1.0_f32, LINE)).corner_radius(22).inner_margin(egui::Margin::same(22))
}

fn modal_header(ui: &mut egui::Ui, title: &str, color: Color32) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 6.0, color);
        ui.add(egui::Label::new(RichText::new(title.to_uppercase()).family(theme::title()).size(18.0).color(FG)).truncate());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (r, x) = ui.allocate_exact_size(Vec2::splat(32.0), egui::Sense::click());
            let hot = x.hovered();
            if hot {
                ui.painter().circle_filled(r.center(), 16.0, theme::SURFACE_HOVER);
            }
            let c = r.center();
            let k = 6.0;
            let stroke = egui::Stroke::new(2.0_f32, if hot { FG } else { MUTED });
            ui.painter().line_segment([c + Vec2::new(-k, -k), c + Vec2::new(k, k)], stroke);
            ui.painter().line_segment([c + Vec2::new(-k, k), c + Vec2::new(k, -k)], stroke);
            if x.on_hover_text("Close").clicked() {
                close = true;
            }
        });
    });
    ui.add_space(8.0);
    let line = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 2.0));
    theme::gradient_rect(ui.painter(), line, PURPLE, PINK);
    ui.add_space(16.0);
    close
}

#[derive(Clone, Copy)]
enum ChoiceIcon {
    Computer,
    Phone,
}

fn draw_choice_icon(p: &egui::Painter, c: egui::Pos2, icon: ChoiceIcon, color: Color32) {
    let stroke = egui::Stroke::new(2.5_f32, color);
    match icon {
        ChoiceIcon::Computer => {
            let screen = egui::Rect::from_center_size(c + Vec2::new(0.0, -6.0), Vec2::new(58.0, 38.0));
            p.rect_stroke(screen, 5.0, stroke, egui::StrokeKind::Middle);
            p.line_segment([egui::pos2(c.x, screen.bottom()), egui::pos2(c.x, screen.bottom() + 10.0)], stroke);
            p.line_segment([egui::pos2(c.x - 14.0, screen.bottom() + 11.0), egui::pos2(c.x + 14.0, screen.bottom() + 11.0)], stroke);
        }
        ChoiceIcon::Phone => {
            let body = egui::Rect::from_center_size(c, Vec2::new(30.0, 52.0));
            p.rect_stroke(body, 7.0, stroke, egui::StrokeKind::Middle);
            p.line_segment([egui::pos2(c.x - 5.0, body.top() + 6.0), egui::pos2(c.x + 5.0, body.top() + 6.0)], stroke);
            p.circle_filled(egui::pos2(c.x, body.bottom() - 7.0), 2.5, color);
        }
    }
}

fn choice_tile(ui: &mut egui::Ui, size: Vec2, icon: ChoiceIcon, title: &str, text: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let hot = resp.hovered();
    let p = ui.painter();
    p.rect(rect, 18.0, if hot { theme::SURFACE_HOVER } else { BG }, egui::Stroke::new(1.5_f32, if hot { PURPLE } else { LINE }), egui::StrokeKind::Inside);
    draw_choice_icon(p, egui::pos2(rect.center().x, rect.top() + 52.0), icon, if hot { PINK } else { PURPLE });
    p.text(egui::pos2(rect.center().x, rect.top() + 104.0), egui::Align2::CENTER_CENTER, title.to_uppercase(), egui::FontId::new(13.0, theme::label()), FG);
    let galley = p.layout(text.to_string(), egui::FontId::proportional(13.0), MUTED, rect.width() - 32.0);
    let pos = egui::pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 122.0);
    p.galley(pos, galley, MUTED);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn window_icon() -> Option<egui::IconData> {
    let (w, h, rgba) = appemulon_runtime::decode_png(theme::ICON_PNG)?;
    let size = w.max(h);
    let mut out = vec![0u8; (size * size * 4) as usize];
    let oy = (size - h) / 2;
    for y in 0..h {
        let src = (y * w * 4) as usize;
        let dst = (((y + oy) * size) * 4) as usize;
        out[dst..dst + (w * 4) as usize].copy_from_slice(&rgba[src..src + (w * 4) as usize]);
    }
    Some(egui::IconData { rgba: out, width: size, height: size })
}

pub fn run() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default().with_title("AppEmulon").with_inner_size([960.0, 660.0]).with_min_inner_size([640.0, 440.0]).with_drag_and_drop(true);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native("AppEmulon", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

fn crash_reason(s: &str) -> String {
    let reason = s.split_once("reason: '").map(|(_, r)| r.trim_end_matches('\'')).unwrap_or(s);
    let reason = reason.trim_start_matches("*** ");
    let mut c = reason.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn status_from(report: &Report) -> Status {
    if report.damaged {
        Status::Damaged
    } else if report.unsupported {
        Status::Unsupported(report.missing.first().cloned().unwrap_or_else(|| report.summary.clone()))
    } else {
        Status::Crashed(report.summary.clone())
    }
}

fn upload_icon(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let p = ui.painter();
    let stroke = egui::Stroke::new(size * 0.075, Color32::WHITE);
    let c = rect.center();
    let u = size / 64.0;
    let top = egui::pos2(c.x, rect.top() + 8.0 * u);
    p.line_segment([egui::pos2(c.x, rect.top() + 42.0 * u), top], stroke);
    p.line_segment([egui::pos2(c.x - 13.0 * u, top.y + 13.0 * u), top], stroke);
    p.line_segment([egui::pos2(c.x + 13.0 * u, top.y + 13.0 * u), top], stroke);
    let l = rect.left() + 8.0 * u;
    let r = rect.right() - 8.0 * u;
    let y0 = rect.top() + 38.0 * u;
    let y1 = rect.bottom() - 8.0 * u;
    p.line_segment([egui::pos2(l, y0), egui::pos2(l, y1)], stroke);
    p.line_segment([egui::pos2(l, y1), egui::pos2(r, y1)], stroke);
    p.line_segment([egui::pos2(r, y1), egui::pos2(r, y0)], stroke);
    for corner in [egui::pos2(l, y0), egui::pos2(l, y1), egui::pos2(r, y1), egui::pos2(r, y0), top] {
        p.circle_filled(corner, stroke.width / 2.0, Color32::WHITE);
    }
}

fn relative(ts: u64) -> String {
    let d = library::now().saturating_sub(ts);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86_399 => format!("{} h ago", d / 3600),
        86_400..=172_799 => "1 day ago".into(),
        _ => format!("{} days ago", d / 86_400),
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let logo = appemulon_runtime::decode_png(theme::LOGO_PNG).map(|(w, h, rgba)| {
            let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            cc.egui_ctx.load_texture("appemulon-logo", img, egui::TextureOptions::LINEAR)
        });
        let data = library::data_dir();
        let entries = library::load(&data);
        let (tx, rx) = channel();
        let (check_tx, check_rx) = channel();
        let signature = runner::emulator_signature();
        let mut app = App { data, entries, icons: HashMap::new(), importing: 0, tx, rx, running: None, report: None, notice: None, filter: String::new(), capture: std::env::var_os("APPEMULON_LAUNCHER_SCREENSHOT").map(|p| (PathBuf::from(p), 0)), pending_play: None, logo, checking: HashSet::new(), check_tx, check_rx, signature, copied: None, launch_choice: None, phone_view: false, tilt_angle: DEFAULT_TILT, render_scale: 1 };
        app.tilt_angle = load_tilt(&app.data);
        app.render_scale = load_render_scale(&app.data);
        app.start_checks(&cc.egui_ctx);
        let mut args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        if args.first().is_some_and(|a| a.as_os_str() == "--play") {
            args.remove(0);
            app.pending_play = args.first().cloned();
        }
        app.add_paths(args, &cc.egui_ctx);
        app
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        for p in paths {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if ext != "ipa" && ext != "app" {
                self.notice = Some(format!("{} is not an .ipa or .app", p.display()));
                continue;
            }
            self.importing += 1;
            let tx = self.tx.clone();
            let data = self.data.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let r = library::inspect(&p, &data).map_err(|e| (p.clone(), e));
                let _ = tx.send(r);
                ctx.request_repaint();
            });
        }
    }

    fn start_checks(&mut self, ctx: &egui::Context) {
        if self.signature.is_empty() {
            return;
        }
        let stale: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|e| matches!(e.status, Status::Unsupported(_) | Status::Crashed(_) | Status::Damaged) && e.checked_with != self.signature)
            .map(|e| e.path.clone())
            .collect();
        if stale.is_empty() {
            return;
        }
        self.checking.extend(stale.iter().cloned());
        let tx = self.check_tx.clone();
        let work = library::work_dir(&self.data);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for path in stale {
                let (ok, log) = runner::check(&path, &work);
                if tx.send(CheckResult { path, ok, log }).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }

    fn receive_checks(&mut self) {
        let mut changed = false;
        while let Ok(r) = self.check_rx.try_recv() {
            self.checking.remove(&r.path);
            let Some(entry) = self.entries.iter_mut().find(|e| e.path == r.path) else { continue };
            entry.checked_with = self.signature.clone();
            if r.ok {
                entry.status = Status::New;
            } else {
                let report = runner::analyze(&r.log);
                entry.status = status_from(&report);
                let log_path = entry.log_path(&self.data);
                if let Some(dir) = log_path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(&log_path, &r.log);
            }
            changed = true;
        }
        if changed {
            self.save();
        }
    }

    fn save(&mut self) {
        if let Err(e) = library::save(&self.data, &self.entries) {
            self.notice = Some(format!("could not save the library: {e}"));
        }
    }

    fn receive_imports(&mut self) {
        while let Ok(r) = self.rx.try_recv() {
            self.importing = self.importing.saturating_sub(1);
            match r {
                Ok(e) => {
                    if let Some(old) = self.entries.iter_mut().find(|x| x.bundle_id == e.bundle_id || x.path == e.path) {
                        let last = old.last_played;
                        let keep = if e.status == Status::Encrypted { Status::Encrypted } else { old.status.clone() };
                        *old = Entry { last_played: last, status: keep, ..e };
                        if let Some(icon) = &old.icon {
                            self.icons.remove(icon);
                        }
                    } else {
                        self.entries.push(e);
                    }
                    self.save();
                    if let Some(want) = self.pending_play.clone() {
                        if let Some(i) = self.entries.iter().position(|x| x.path == want) {
                            self.pending_play = None;
                            if self.entries[i].status == Status::Encrypted {
                                self.notice = Some(format!("{} is FairPlay-encrypted and cannot run", self.entries[i].name));
                            } else {
                                self.launch_choice = Some(i);
                            }
                        }
                    }
                }
                Err((p, e)) => {
                    if self.pending_play.as_ref() == Some(&p) {
                        self.pending_play = None;
                    }
                    self.notice = Some(format!("could not add {}: {e}", p.display()));
                }
            }
        }
    }

    fn icon(&mut self, ctx: &egui::Context, path: &Option<PathBuf>) -> Option<TextureHandle> {
        let p = path.as_ref()?;
        if let Some(t) = self.icons.get(p) {
            return t.clone();
        }
        let tex = std::fs::read(p).ok().and_then(|b| appemulon_runtime::decode_png(&b)).map(|(w, h, rgba)| {
            let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            ctx.load_texture(p.to_string_lossy(), img, egui::TextureOptions::LINEAR)
        });
        self.icons.insert(p.clone(), tex.clone());
        tex
    }

    fn launch(&mut self, index: usize, phone: bool) {
        if self.running.is_some() {
            return;
        }
        let e = &self.entries[index];
        match runner::launch(index, &e.path, &library::work_dir(&self.data), phone, self.tilt_angle, self.render_scale) {
            Ok(r) => {
                self.running = Some(r);
                self.phone_view = phone;
                self.entries[index].last_played = library::now();
                self.save();
            }
            Err(err) => self.notice = Some(err),
        }
    }

    fn finish(&mut self, f: Finished) {
        let Some(entry) = self.entries.get_mut(f.index) else { return };
        let log_path = entry.log_path(&self.data);
        if let Some(dir) = log_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&log_path, &f.log);
        entry.checked_with = self.signature.clone();
        if f.success || f.stopped_by_user {
            entry.status = Status::Played;
        } else {
            let report = runner::analyze(&f.log);
            entry.status = status_from(&report);
            self.report = Some(ReportView { name: entry.name.clone(), report, log: f.log });
        }
        self.save();
    }

    fn show_details(&mut self, index: usize) {
        let e = &self.entries[index];
        let log = std::fs::read_to_string(e.log_path(&self.data)).unwrap_or_default();
        let report = runner::analyze(&log);
        self.report = Some(ReportView { name: e.name.clone(), report, log });
    }

    fn header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header").exact_height(76.0).frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(22, 0))).show(ctx, |ui| {
            let full = ui.max_rect();
            let wide = full.width() > 900.0;
            let search_w = if wide { 220.0 } else { (full.width() - 470.0).clamp(110.0, 220.0) };
            ui.horizontal_centered(|ui| {
                if let Some(logo) = &self.logo {
                    let size = logo.size_vec2();
                    ui.add(egui::Image::new((logo.id(), Vec2::new(52.0 * size.x / size.y, 52.0))));
                    ui.add_space(8.0);
                }
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.add_space(if wide { 14.0 } else { 22.0 });
                    ui.label(RichText::new("APPEMULON").family(theme::title()).size(24.0).color(FG).extra_letter_spacing(3.0));
                    if wide {
                        ui.label(theme::caps("Classic mobile games and apps on your PC", 10.0).color(MUTED));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(theme::primary("+  Add apps").min_size(Vec2::new(150.0, 36.0))).clicked() {
                        self.pick_files(ui.ctx());
                    }
                    ui.add_sized([search_w, 34.0], egui::TextEdit::singleline(&mut self.filter).hint_text("Search your library").margin(egui::Margin::symmetric(14, 8)));
                });
            });
            let line = egui::Rect::from_min_max(egui::pos2(full.left() - 22.0, full.bottom() - 2.0), egui::pos2(full.right() + 22.0, full.bottom()));
            theme::gradient_rect(ui.painter(), line, PURPLE, PINK);
        });
    }

    fn pick_files(&mut self, ctx: &egui::Context) {
        if let Some(files) = rfd::FileDialog::new().add_filter("iOS app (.ipa)", &["ipa"]).set_title("Add games and apps").pick_files() {
            self.notice = None;
            self.add_paths(files, ctx);
        }
    }

    fn footer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("footer").exact_height(46.0).frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(22, 0)).stroke(egui::Stroke::new(1.0_f32, LINE))).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                let mut stop = false;
                if let Some(r) = &self.running {
                    let name = self.entries.get(r.index).map(|e| e.name.clone()).unwrap_or_default();
                    theme::spinner(ui, 18.0);
                    ui.label(theme::caps(&format!("Running {name}  ·  {}s", r.started.elapsed().as_secs()), 11.0).color(GREEN));
                    stop = ui.add(theme::secondary("Stop")).clicked();
                    if r.uses_phone {
                        let connected = r.phone().connected > 0;
                        let label = if connected { "Phone connected" } else { "Phone" };
                        if ui.add(theme::secondary(label)).on_hover_text("Show the QR code to connect your phone").clicked() {
                            self.phone_view = true;
                        }
                    }
                } else if self.importing > 0 {
                    theme::spinner(ui, 18.0);
                    ui.label(theme::caps(&format!("Adding {} app{}…", self.importing, if self.importing == 1 { "" } else { "s" }), 11.0).color(MUTED));
                } else if let Some(n) = &self.notice {
                    ui.label(RichText::new(n).color(AMBER));
                } else {
                    ui.label(theme::caps("Drop .ipa files anywhere to add them", 10.5).color(MUTED));
                }
                if stop {
                    if let Some(mut r) = self.running.take() {
                        let f = r.stop();
                        self.finish(f);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.hyperlink_to(theme::caps("Switch Compagnie", 10.5).color(FG), "https://switchcompagnie.eu");
                    ui.label(theme::caps("Made by", 10.5).color(MUTED));
                });
            });
        });
    }

    fn empty_state(&mut self, ui: &mut egui::Ui) {
        let area = ui.max_rect().shrink(28.0);
        let hovered = ui.rect_contains_pointer(area);
        let stroke = egui::Stroke::new(1.5_f32, if hovered { PURPLE } else { LINE });
        ui.painter().rect(area, 24.0, SURFACE.gamma_multiply(0.6), stroke, egui::StrokeKind::Inside);
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(area.height() / 2.0 - 110.0);
                upload_icon(ui, 64.0);
                ui.add_space(14.0);
                ui.label(RichText::new("DROP YOUR GAMES & APPS HERE").family(theme::title()).size(24.0).color(FG).extra_letter_spacing(2.0));
                ui.add_space(6.0);
                ui.label(RichText::new("Drag and drop an .ipa file (a game or an app) onto this window to add it to your library.").size(15.0).color(MUTED));
                ui.add_space(18.0);
                if ui.add(theme::primary("Choose a file").min_size(Vec2::new(170.0, 38.0))).clicked() {
                    let ctx = ui.ctx().clone();
                    self.pick_files(&ctx);
                }
            });
        });
    }

    fn status_chip(ui: &mut egui::Ui, e: &Entry, checking: bool) {
        if checking {
            theme::busy_chip(ui, "Checking…");
            return;
        }
        match &e.status {
            Status::New => theme::chip(ui, "Ready", MUTED),
            Status::Played => theme::chip(ui, &format!("Opened {}", relative(e.last_played)), GREEN),
            Status::Encrypted => theme::chip(ui, "Encrypted file", PINK),
            Status::Unsupported(_) => theme::chip(ui, "Not supported yet", AMBER),
            Status::Crashed(_) => theme::chip(ui, "Stopped", PINK),
            Status::Damaged => theme::chip(ui, "Damaged file", PINK),
        }
    }

    fn status_text(e: &Entry) -> Option<String> {
        match &e.status {
            Status::Encrypted => Some("This copy is protected and cannot be played.".into()),
            Status::Unsupported(s) => Some(format!("Needs {}", ["Function ", "Class ", "Method ", "Constant "].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(s))),
            Status::Crashed(s) => Some(crash_reason(s)),
            Status::Damaged => Some("This copy is damaged and cannot run.".into()),
            _ => None,
        }
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        let mut order: Vec<usize> = (0..self.entries.len()).collect();
        order.sort_by_key(|i| std::cmp::Reverse(self.entries[*i].recency()));
        let needle = self.filter.to_lowercase();
        let mut play = None;
        let mut details = None;
        let mut remove = None;
        let busy = self.running.is_some();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(14.0);
            for i in order {
                let e = self.entries[i].clone();
                if !needle.is_empty() && !e.name.to_lowercase().contains(&needle) && !e.bundle_id.to_lowercase().contains(&needle) {
                    continue;
                }
                let tex = self.icon(ui.ctx(), &e.icon);
                let playing = self.running.as_ref().is_some_and(|r| r.index == i);
                let resp = egui::Frame::new().fill(SURFACE).stroke(egui::Stroke::new(1.0_f32, if playing { GREEN } else { LINE })).corner_radius(18).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        match &tex {
                            Some(t) => {
                                ui.add(egui::Image::new((t.id(), Vec2::splat(68.0))).corner_radius(16));
                            }
                            None => {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(68.0), egui::Sense::hover());
                                theme::gradient_rect(ui.painter(), r, PURPLE, PINK);
                                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, e.name.chars().next().unwrap_or('?'), egui::FontId::new(28.0, theme::title()), Color32::WHITE);
                            }
                        }
                        ui.add_space(10.0);
                        let buttons_w = if e.log_path(&self.data).exists() { 350.0 } else { 250.0 };
                        let text_w = (ui.available_width() - buttons_w).max(140.0);
                        ui.allocate_ui_with_layout(Vec2::new(text_w, 68.0), Layout::top_down(Align::Min), |ui| {
                            ui.set_max_width(text_w);
                            ui.add_space(2.0);
                            ui.add(egui::Label::new(RichText::new(&e.name).size(19.0).strong().color(FG)).truncate());
                            let mut meta = Vec::new();
                            if !e.version.is_empty() {
                                meta.push(format!("Version {}", e.version));
                            }
                            if !e.min_os.is_empty() {
                                meta.push(format!("iOS {}+", e.min_os));
                            }
                            ui.add(egui::Label::new(theme::caps(&meta.join("   ·   "), 10.0).color(MUTED)).truncate());
                            ui.horizontal(|ui| {
                                let checking = self.checking.contains(&e.path);
                                Self::status_chip(ui, &e, checking);
                                if let Some(t) = Self::status_text(&e).filter(|_| !checking) {
                                    ui.add(egui::Label::new(RichText::new(t).size(13.0).color(MUTED)).truncate());
                                }
                            });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(theme::secondary("Remove")).on_hover_text("Remove from the library (your .ipa file is kept)").clicked() {
                                remove = Some(i);
                            }
                            if e.log_path(&self.data).exists() && ui.add(theme::secondary("Details")).clicked() {
                                details = Some(i);
                            }
                            let can_play = !busy && e.status != Status::Encrypted;
                            let label = if playing { "Running" } else { "▶  Launch" };
                            if ui.add_enabled(can_play, theme::primary(label).min_size(Vec2::new(112.0, 38.0))).clicked() {
                                play = Some(i);
                            }
                            if playing {
                                theme::spinner(ui, 24.0);
                            }
                        });
                    });
                });
                if resp.response.hovered() && !playing {
                    ui.painter().rect_stroke(resp.response.rect, 18.0, egui::Stroke::new(1.0_f32, PURPLE.gamma_multiply(0.8)), egui::StrokeKind::Inside);
                }
                ui.add_space(10.0);
            }
        });
        if let Some(i) = play {
            self.launch_choice = Some(i);
        }
        if let Some(i) = details {
            self.show_details(i);
        }
        if let Some(i) = remove {
            if !busy {
                self.entries.remove(i);
                self.save();
            }
        }
    }

    fn report_window(&mut self, ctx: &egui::Context) {
        let Some(view) = &self.report else { return };
        let screen = ctx.screen_rect();
        let width = (screen.width() - 64.0).clamp(300.0, 640.0);
        let max_body = (screen.height() - 300.0).clamp(90.0, 320.0);
        let now = ctx.input(|i| i.time);
        let copied = self.copied.filter(|(_, t)| now - t < theme::COPIED_FOR);
        let mut close = false;
        let mut copy: Option<(u8, String)> = None;
        let (label, color) = if !view.report.missing.is_empty() || view.report.unsupported {
            ("Not supported yet", AMBER)
        } else if view.report.damaged {
            ("Damaged file", PINK)
        } else {
            ("Stopped", PINK)
        };
        let modal = egui::Modal::new(egui::Id::new("report"))
            .backdrop_color(Color32::from_rgba_unmultiplied(3, 3, 8, 200))
            .frame(egui::Frame::new().fill(SURFACE).stroke(egui::Stroke::new(1.0_f32, LINE)).corner_radius(22).inner_margin(egui::Margin::same(22)))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 6.0, color);
                    ui.add(egui::Label::new(RichText::new(view.name.to_uppercase()).family(theme::title()).size(18.0).color(FG)).truncate());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (r, x) = ui.allocate_exact_size(Vec2::splat(32.0), egui::Sense::click());
                        let hot = x.hovered();
                        if hot {
                            ui.painter().circle_filled(r.center(), 16.0, theme::SURFACE_HOVER);
                        }
                        let c = r.center();
                        let k = 6.0;
                        let stroke = egui::Stroke::new(2.0_f32, if hot { FG } else { MUTED });
                        ui.painter().line_segment([c + Vec2::new(-k, -k), c + Vec2::new(k, k)], stroke);
                        ui.painter().line_segment([c + Vec2::new(-k, k), c + Vec2::new(k, -k)], stroke);
                        if x.on_hover_text("Close").clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(8.0);
                let line = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 2.0));
                theme::gradient_rect(ui.painter(), line, PURPLE, PINK);
                ui.add_space(16.0);
                theme::chip(ui, label, color);
                ui.add_space(10.0);
                let n = view.report.missing.len();
                let intro = if n > 0 {
                    format!("This app uses {n} feature{} that AppEmulon does not support yet:", if n == 1 { "" } else { "s" })
                } else if view.report.unsupported {
                    "This app needs something AppEmulon does not support yet:".to_string()
                } else if view.report.damaged {
                    "This copy of the app is damaged and cannot run:".to_string()
                } else {
                    "The app stopped unexpectedly. This is most likely a bug in AppEmulon:".to_string()
                };
                ui.add(egui::Label::new(RichText::new(intro).size(15.0).color(FG)).wrap());
                ui.add_space(8.0);
                egui::Frame::new().fill(BG).stroke(egui::Stroke::new(1.0_f32, LINE)).corner_radius(14).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("report-body").max_height(max_body).auto_shrink([false, true]).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if n > 0 {
                            for m in &view.report.missing {
                                ui.add(egui::Label::new(RichText::new(format!("•  {m}")).monospace().size(13.0).color(FG)).wrap());
                            }
                        } else {
                            ui.add(egui::Label::new(RichText::new(&view.report.summary).monospace().size(13.0).color(FG)).wrap());
                        }
                    });
                });
                ui.add_space(18.0);
                ui.horizontal_wrapped(|ui| {
                    if theme::copy_button(ui, "Copy report", copied.filter(|c| c.0 == 0).map(|c| c.1), true).clicked() {
                        let mut text = format!("{}\n{}\n", view.name, view.report.summary);
                        for m in &view.report.missing {
                            text.push_str(&format!("- {m}\n"));
                        }
                        copy = Some((0, text));
                    }
                    if theme::copy_button(ui, "Copy full log", copied.filter(|c| c.0 == 1).map(|c| c.1), false).clicked() {
                        copy = Some((1, view.log.clone()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(theme::secondary("Close").min_size(Vec2::new(96.0, 36.0))).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if let Some((which, text)) = copy {
            ctx.copy_text(text);
            self.copied = Some((which, now));
        }
        if close || modal.should_close() {
            self.report = None;
            self.copied = None;
        }
    }

    fn launch_window(&mut self, ctx: &egui::Context) {
        let Some(index) = self.launch_choice else { return };
        let Some(name) = self.entries.get(index).map(|e| e.name.clone()).filter(|_| self.running.is_none()) else {
            self.launch_choice = None;
            return;
        };
        let screen = ctx.screen_rect();
        let tile_w = ((screen.width() - 120.0) / 2.0).clamp(150.0, 240.0);
        let width = tile_w * 2.0 + 14.0;
        let mut close = false;
        let mut start: Option<bool> = None;
        let current_scale = self.render_scale;
        let mut picked_scale: Option<u32> = None;
        let modal = egui::Modal::new(egui::Id::new("launch")).backdrop_color(Color32::from_rgba_unmultiplied(3, 3, 8, 200)).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(width);
            close = modal_header(ui, &name, PURPLE);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                if choice_tile(ui, Vec2::new(tile_w, 180.0), ChoiceIcon::Computer, "This computer", "Mouse to touch, side button to turn, arrow keys to tilt") {
                    start = Some(false);
                }
                if choice_tile(ui, Vec2::new(tile_w, 180.0), ChoiceIcon::Phone, "My phone", "Scan a QR code and play with your phone") {
                    start = Some(true);
                }
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Rendering resolution").size(14.0).color(MUTED));
                ui.add_space(8.0);
                for s in RENDER_SCALES {
                    if ui.selectable_label(current_scale == s, RichText::new(format!("{s}×")).size(14.0)).clicked() {
                        picked_scale = Some(s);
                    }
                }
            });
        });
        if let Some(s) = picked_scale {
            self.render_scale = s;
            let _ = std::fs::write(display_file(&self.data), format!("render_scale={s}\n"));
        }
        if let Some(phone) = start {
            self.launch_choice = None;
            self.launch(index, phone);
        } else if close || modal.should_close() {
            self.launch_choice = None;
        }
    }

    fn phone_window(&mut self, ctx: &egui::Context) {
        if !self.phone_view {
            return;
        }
        let Some(link) = self.running.as_ref().filter(|r| r.uses_phone).map(|r| r.phone()) else {
            self.phone_view = false;
            return;
        };
        let screen = ctx.screen_rect();
        let width = (screen.width() - 64.0).clamp(300.0, 640.0);
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("phone")).backdrop_color(Color32::from_rgba_unmultiplied(3, 3, 8, 200)).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(width);
            close = modal_header(ui, "Connect your phone", if link.connected > 0 { GREEN } else { PURPLE });
            if let Some(err) = &link.error {
                theme::chip(ui, "Phone unavailable", AMBER);
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(format!("The phone link could not start: {err}. The game still runs with the mouse and keyboard.")).size(14.5).color(FG)).wrap());
            } else if let Some(url) = &link.url {
                ui.horizontal_top(|ui| {
                    let qr = (width * 0.42).clamp(170.0, 240.0);
                    if !theme::qr_code(ui, url, qr) {
                        ui.label(RichText::new(url).monospace());
                    }
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        if link.connected > 0 {
                            theme::chip(ui, "Phone connected", GREEN);
                        } else {
                            theme::busy_chip(ui, "Waiting for the phone…");
                            ui.add_space(6.0);
                            ui.label(RichText::new("The game starts as soon as your phone is connected.").size(13.0).color(MUTED));
                        }
                        ui.add_space(10.0);
                        let steps = [
                            "Connect the phone to the same Wi-Fi as this computer.",
                            "Scan the code with the camera app.",
                            "The first time, the phone warns that the connection is not private: open the details and continue. It is AppEmulon on this computer.",
                            "Tap Connect and allow motion access.",
                        ];
                        for (i, s) in steps.iter().enumerate() {
                            ui.add(egui::Label::new(RichText::new(format!("{}.  {s}", i + 1)).size(13.5).color(FG)).wrap());
                            ui.add_space(4.0);
                        }
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(RichText::new("If Windows asks, allow AppEmulon on private networks. Keep the page open on the phone: it reconnects by itself for every game.").size(12.5).color(MUTED)).wrap());
                    });
                });
                ui.add_space(12.0);
                ui.add(egui::Label::new(RichText::new(url).monospace().size(12.0).color(MUTED)).wrap());
            } else {
                ui.horizontal(|ui| {
                    theme::spinner(ui, 18.0);
                    ui.label(RichText::new("Starting the phone link…").size(14.5).color(MUTED));
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(theme::secondary("Hide").min_size(Vec2::new(96.0, 36.0))).clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.phone_view = false;
        }
    }

    fn capture(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = self.capture.as_mut() else { return };
        let shot = ctx.input(|i| i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let Some(img) = shot {
            let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            let _ = std::fs::write(&*path, appemulon_runtime::encode_png(img.size[0] as u32, img.size[1] as u32, &rgba));
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        *frames += 1;
        if self.importing == 0 && self.running.is_none() && self.pending_play.is_none() && (30..1000).contains(frames) {
            *frames = 1000;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        ctx.request_repaint();
    }

    fn drop_overlay(&mut self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.notice = None;
            self.add_paths(dropped, ctx);
        }
        if hovering {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(3, 3, 8, 225));
            painter.rect_stroke(screen.shrink(18.0), 24.0, egui::Stroke::new(2.0_f32, PURPLE), egui::StrokeKind::Inside);
            painter.text(screen.center(), egui::Align2::CENTER_CENTER, "DROP TO ADD", egui::FontId::new(30.0, theme::title()), Color32::WHITE);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive_imports();
        self.receive_checks();
        let done = self.running.as_mut().and_then(|r| r.poll());
        if let Some(f) = done {
            self.running = None;
            self.finish(f);
        }
        if self.running.is_some() || self.importing > 0 || !self.checking.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.header(ctx);
        self.footer(ctx);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(22, 0))).show(ctx, |ui| {
            if self.entries.is_empty() {
                self.empty_state(ui);
            } else {
                self.list(ui);
            }
        });
        self.report_window(ctx);
        self.launch_window(ctx);
        self.phone_window(ctx);
        self.drop_overlay(ctx);
        self.capture(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(mut r) = self.running.take() {
            let f = r.stop();
            self.finish(f);
        }
    }
}
