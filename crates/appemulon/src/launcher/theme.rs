use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect, RichText, Stroke, Visuals};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(3, 3, 8);
pub const FG: Color32 = Color32::from_rgb(238, 238, 248);
pub const MUTED: Color32 = Color32::from_rgb(140, 140, 160);
pub const SURFACE: Color32 = Color32::from_rgb(13, 13, 24);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(26, 26, 46);
pub const LINE: Color32 = Color32::from_rgb(38, 38, 56);
pub const OUTLINE: Color32 = Color32::from_rgb(72, 72, 100);
pub const PURPLE: Color32 = Color32::from_rgb(169, 127, 245);
pub const PINK: Color32 = Color32::from_rgb(255, 0, 106);
pub const GREEN: Color32 = Color32::from_rgb(96, 214, 150);
pub const AMBER: Color32 = Color32::from_rgb(255, 176, 72);
pub const BUTTON_FG: Color32 = Color32::from_rgb(8, 8, 16);

pub const LOGO_PNG: &[u8] = include_bytes!("../../assets/appemulon-logo-256.png");
pub const ICON_PNG: &[u8] = include_bytes!("../../assets/appemulon-icon-256.png");

pub fn title() -> FontFamily {
    FontFamily::Name("title".into())
}

pub fn label() -> FontFamily {
    FontFamily::Name("label".into())
}

pub fn caps(text: &str, size: f32) -> RichText {
    RichText::new(text.to_uppercase()).family(label()).size(size).extra_letter_spacing(size * 0.12)
}

const CJK_FONTS: &[&str] = &[
    "C:/Windows/Fonts/YuGothM.ttc",
    "C:/Windows/Fonts/meiryo.ttc",
    "C:/Windows/Fonts/msgothic.ttc",
    "C:/Windows/Fonts/msyh.ttc",
    "C:/Windows/Fonts/malgun.ttf",
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/PingFang.ttc",
    "/System/Library/Fonts/AppleSDGothicNeo.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
];

fn system_cjk_fonts() -> Vec<Vec<u8>> {
    let mut found: Vec<Vec<u8>> = Vec::new();
    for path in CJK_FONTS {
        if found.len() >= 3 {
            break;
        }
        if let Ok(bytes) = std::fs::read(path) {
            found.push(bytes);
        }
    }
    found
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("inter".into(), Arc::new(FontData::from_static(appemulon_host::fonts::INTER)));
    fonts.font_data.insert("orbitron".into(), Arc::new(FontData::from_static(appemulon_host::fonts::ORBITRON)));
    fonts.font_data.insert("space-mono".into(), Arc::new(FontData::from_static(appemulon_host::fonts::SPACE_MONO)));
    fonts.font_data.insert("space-mono-bold".into(), Arc::new(FontData::from_static(appemulon_host::fonts::SPACE_MONO_BOLD)));
    if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
        f.insert(0, "inter".into());
    }
    if let Some(f) = fonts.families.get_mut(&FontFamily::Monospace) {
        f.insert(0, "space-mono".into());
    }
    let cjk: Vec<String> = system_cjk_fonts()
        .into_iter()
        .enumerate()
        .map(|(i, bytes)| {
            let name = format!("cjk-{i}");
            fonts.font_data.insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
            name
        })
        .collect();
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        if let Some(f) = fonts.families.get_mut(&family) {
            f.extend(cjk.iter().cloned());
        }
    }
    let fallback: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.insert(title(), [vec!["orbitron".to_string()], fallback.clone()].concat());
    fonts.families.insert(label(), [vec!["space-mono-bold".to_string()], fallback].concat());
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::ThemePreference::Dark);
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = SURFACE;
    v.faint_bg_color = SURFACE;
    v.override_text_color = Some(FG);
    v.window_corner_radius = CornerRadius::same(18);
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.selection.bg_fill = PURPLE.gamma_multiply(0.6);
    v.selection.stroke = Stroke::new(1.0_f32, PURPLE);
    v.hyperlink_color = PURPLE;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(255);
        w.fg_stroke = Stroke::new(1.0_f32, FG);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_fill = SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    v.widgets.hovered.bg_fill = SURFACE_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, FG.gamma_multiply(0.45));
    v.widgets.active.weak_bg_fill = SURFACE_HOVER;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, FG.gamma_multiply(0.8));
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(10.0, 8.0);
        s.spacing.button_padding = egui::vec2(16.0, 7.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(egui::TextStyle::Button, FontId::new(13.0, label()));
    });
}

pub fn gradient_rect(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(caps(text, 13.0).color(BUTTON_FG)).fill(Color32::WHITE).stroke(Stroke::NONE).corner_radius(255)
}

pub fn primary_small(text: &str) -> egui::Button<'static> {
    egui::Button::new(caps(text, 11.0).color(BUTTON_FG)).fill(Color32::WHITE).stroke(Stroke::NONE).corner_radius(255).min_size(egui::vec2(0.0, 26.0))
}

pub fn secondary(text: &str) -> egui::Button<'static> {
    egui::Button::new(caps(text, 11.0).color(FG)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, OUTLINE)).corner_radius(255).min_size(egui::vec2(0.0, 32.0))
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

pub fn spinner(ui: &mut egui::Ui, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    let center = rect.center();
    let width = (size * 0.13).max(1.6);
    let radius = size * 0.5 - width;
    let painter = ui.painter();
    painter.circle_stroke(center, radius, Stroke::new(width, LINE));
    let start = t * 5.2;
    let sweep = 2.4 + (t * 2.3).sin() * 1.1;
    let steps = 28;
    let point = |a: f32| center + egui::vec2(a.cos(), a.sin()) * radius;
    for k in 0..steps {
        let a0 = start + sweep * k as f32 / steps as f32;
        let a1 = start + sweep * (k + 1) as f32 / steps as f32;
        let color = mix(MUTED, FG, k as f32 / steps as f32);
        painter.line_segment([point(a0), point(a1)], Stroke::new(width, color));
    }
    painter.circle_filled(point(start + sweep), width * 0.5, FG);
    ui.ctx().request_repaint();
    resp
}

pub fn checkbox(ui: &mut egui::Ui, checked: &mut bool, text: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(14.0), FG);
    let box_size = 18.0;
    let size = egui::vec2(box_size + 10.0 + galley.size().x, box_size.max(galley.size().y) + 6.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    let hot = resp.hovered();
    let b = Rect::from_min_size(egui::pos2(rect.left(), rect.center().y - box_size / 2.0), egui::vec2(box_size, box_size));
    let painter = ui.painter();
    if *checked {
        painter.rect_filled(b, 5.0, FG);
        check_mark(painter, b.center(), box_size * 0.62, 1.0, BUTTON_FG);
    } else {
        painter.rect(b, 5.0, Color32::TRANSPARENT, Stroke::new(1.5_f32, if hot { FG } else { OUTLINE }), egui::StrokeKind::Inside);
    }
    painter.galley(egui::pos2(b.right() + 10.0, rect.center().y - galley.size().y / 2.0), galley, FG);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn check_mark(painter: &egui::Painter, center: egui::Pos2, size: f32, progress: f32, color: Color32) {
    let p = |x: f32, y: f32| center + egui::vec2(x, y) * size;
    let a = p(-0.42, 0.02);
    let b = p(-0.12, 0.32);
    let c = p(0.44, -0.30);
    let first = (a - b).length();
    let second = (c - b).length();
    let drawn = (first + second) * progress.clamp(0.0, 1.0);
    let stroke = Stroke::new(size * 0.2, color);
    if drawn <= first {
        painter.line_segment([a, a + (b - a) * (drawn / first)], stroke);
    } else {
        painter.line_segment([a, b], stroke);
        painter.line_segment([b, b + (c - b) * ((drawn - first) / second)], stroke);
    }
    painter.circle_filled(a, size * 0.1, color);
    if progress > 0.0 {
        let end = if drawn <= first { a + (b - a) * (drawn / first) } else { b + (c - b) * ((drawn - first) / second) };
        painter.circle_filled(end, size * 0.1, color);
    }
}

pub const COPIED_FOR: f64 = 1.6;

pub fn copy_button(ui: &mut egui::Ui, text: &str, copied_at: Option<f64>, primary_style: bool) -> egui::Response {
    let now = ui.input(|i| i.time);
    let elapsed = copied_at.map(|t| now - t).filter(|e| *e >= 0.0 && *e < COPIED_FOR);
    let Some(e) = elapsed else {
        let b = if primary_style { primary(text) } else { secondary(text) };
        return ui.add(b.min_size(egui::vec2(150.0, 36.0)));
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(150.0, 36.0), egui::Sense::click());
    let pop = 1.0 + 0.06 * (1.0 - (e as f32 / 0.18).min(1.0)) * ((e as f32 / 0.18).min(1.0) * std::f32::consts::PI).sin().max(0.0);
    let r = Rect::from_center_size(rect.center(), rect.size() * pop);
    let fade = if e > COPIED_FOR - 0.3 { ((COPIED_FOR - e) / 0.3) as f32 } else { 1.0 };
    let painter = ui.painter();
    painter.rect(r, 255.0, FG.gamma_multiply(0.08 * fade), Stroke::new(1.5_f32, FG.gamma_multiply(fade)), egui::StrokeKind::Inside);
    let icon_center = egui::pos2(r.left() + 30.0, r.center().y);
    painter.circle_filled(icon_center, 10.0, FG.gamma_multiply(fade));
    check_mark(painter, icon_center, 9.0, (e as f32 / 0.28).min(1.0), BUTTON_FG);
    painter.text(egui::pos2(r.left() + 48.0, r.center().y), egui::Align2::LEFT_CENTER, "COPIED!", FontId::new(12.5, label()), FG.gamma_multiply(fade));
    ui.ctx().request_repaint();
    resp
}

pub fn busy_chip(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new().fill(FG.gamma_multiply(0.05)).stroke(Stroke::new(1.0_f32, OUTLINE)).corner_radius(255).inner_margin(egui::Margin { left: 6, right: 10, top: 3, bottom: 3 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            spinner(ui, 14.0);
            ui.label(caps(text, 10.5).color(FG));
        });
    });
}

pub fn qr_code(ui: &mut egui::Ui, text: &str, size: f32) -> bool {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else { return false };
    let n = code.width();
    let colors = code.to_colors();
    let quiet = 4;
    let cell = size / (n + quiet * 2) as f32;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 14.0, Color32::WHITE);
    for y in 0..n {
        for x in 0..n {
            if colors[y * n + x] == qrcode::Color::Dark {
                let min = rect.min + egui::vec2((x + quiet) as f32 * cell, (y + quiet) as f32 * cell);
                painter.rect_filled(Rect::from_min_size(min, egui::vec2(cell + 0.6, cell + 0.6)), 0.0, BG);
            }
        }
    }
    true
}

pub fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new().fill(FG.gamma_multiply(0.05)).stroke(Stroke::new(1.0_f32, OUTLINE)).corner_radius(255).inner_margin(egui::Margin { left: 8, right: 10, top: 3, bottom: 3 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, color);
            ui.label(caps(text, 10.5).color(FG));
        });
    });
}
