#![windows_subsystem = "windows"]

mod compat;
mod covers;
mod images;
mod issue;
mod library;
mod network;
mod playtime;
mod runner;
mod saves;
mod theme;
mod ui;

fn main() -> eframe::Result {
    ui::run()
}
