use super::{modal_frame, modal_header, App};
use crate::settings::{automatic_label, language_name, matching_time_zones, time_zone_label, AUTOMATIC, LANGUAGES};
use crate::theme::{self, FG, MUTED, PURPLE};
use eframe::egui::{self, Align, Color32, Layout, RichText, Vec2};

const LIST_HEIGHT: f32 = 260.0;

fn section(ui: &mut egui::Ui, title: &str, about: &str) {
    ui.label(RichText::new(title).size(15.0).color(FG));
    ui.add_space(4.0);
    ui.add(egui::Label::new(RichText::new(about).size(13.0).color(MUTED)).wrap());
    ui.add_space(10.0);
}

fn language_box(ui: &mut egui::Ui, width: f32, current: &mut String) {
    egui::ComboBox::from_id_salt("language").width(width).selected_text(language_name(current)).show_ui(ui, |ui| {
        for (code, name) in LANGUAGES {
            ui.selectable_value(current, code.to_string(), *name);
        }
    });
}

fn time_zone_box(ui: &mut egui::Ui, width: f32, current: &mut String, filter: &mut String) {
    let selected = if current == AUTOMATIC { automatic_label() } else { time_zone_label(current) };
    egui::ComboBox::from_id_salt("time-zone").width(width).height(LIST_HEIGHT).selected_text(selected).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
        ui.set_min_height(LIST_HEIGHT);
        ui.add(egui::TextEdit::singleline(filter).hint_text("Search a city").margin(Vec2::new(14.0, 7.0)).desired_width(f32::INFINITY));
        ui.add_space(4.0);
        let mut picked = None;
        if filter.trim().is_empty() && ui.selectable_label(current == AUTOMATIC, automatic_label()).clicked() {
            picked = Some(AUTOMATIC);
        }
        let zones = matching_time_zones(filter);
        for z in &zones {
            if ui.selectable_label(current == z, time_zone_label(z)).clicked() {
                picked = Some(z);
            }
        }
        if zones.is_empty() {
            ui.label(RichText::new("No time zone matches").color(MUTED));
        }
        if let Some(z) = picked {
            *current = z.to_string();
            filter.clear();
            ui.memory_mut(|m| m.close_popup());
        }
    });
}

impl App {
    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let width = (ctx.screen_rect().width() - 64.0).clamp(300.0, 520.0);
        let mut close = false;
        let mut language = self.settings.language.clone();
        let mut time_zone = self.settings.time_zone.clone();
        let modal = egui::Modal::new(egui::Id::new("settings")).backdrop_color(Color32::from_rgba_unmultiplied(3, 3, 8, 200)).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(width);
            close = modal_header(ui, "Settings", PURPLE);
            section(ui, "Device language", "The language the emulated iPhone reports to games. Games that include this language show it, like on a real device set to it; the others stay in their default language. It applies the next time a game starts.");
            language_box(ui, width.min(280.0), &mut language);
            ui.add_space(18.0);
            section(ui, "Time zone", "The time zone games use for clocks, daily rewards and timed events. Automatic follows this computer. It applies the next time a game starts.");
            time_zone_box(ui, width.min(340.0), &mut time_zone, &mut self.zone_filter);
            ui.add_space(18.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(theme::secondary("Close").min_size(Vec2::new(96.0, 36.0))).clicked() {
                    close = true;
                }
            });
        });
        if language != self.settings.language || time_zone != self.settings.time_zone {
            self.settings.language = language;
            self.settings.time_zone = time_zone;
            if let Err(e) = self.settings.save() {
                self.notice = Some(e);
            }
        }
        if close || modal.should_close() {
            self.settings_open = false;
            self.zone_filter.clear();
        }
    }
}
