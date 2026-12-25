#![windows_subsystem = "windows"]

mod compat;
mod covers;
mod devices;
mod images;
mod issue;
mod library;
mod network;
mod playtime;
mod runner;
mod saves;
mod settings;
mod theme;
mod ui;
mod update;

fn main() -> eframe::Result {
    ui::run()
}
