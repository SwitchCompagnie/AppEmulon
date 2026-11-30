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

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("inter".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/Inter.ttf"))));
    fonts.font_data.insert("orbitron".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/Orbitron.ttf"))));
    fonts.font_data.insert("space-mono".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/SpaceMono-Regular.ttf"))));
    fonts.font_data.insert("space-mono-bold".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/SpaceMono-Bold.ttf"))));
    if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
        f.insert(0, "inter".into());
    }
    if let Some(f) = fonts.families.get_mut(&FontFamily::Monospace) {
        f.insert(0, "space-mono".into());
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
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, PURPLE.gamma_multiply(0.7));
    v.widgets.active.weak_bg_fill = SURFACE_HOVER;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, PINK);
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

pub fn secondary(text: &str) -> egui::Button<'static> {
    egui::Button::new(caps(text, 11.0).color(FG)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, OUTLINE)).corner_radius(255).min_size(egui::vec2(0.0, 32.0))
}

pub fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new().fill(color.gamma_multiply(0.14)).stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.55))).corner_radius(255).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
        ui.label(caps(text, 10.5).color(color));
    });
}
