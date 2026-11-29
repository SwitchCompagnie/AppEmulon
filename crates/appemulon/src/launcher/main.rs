#![windows_subsystem = "windows"]

mod library;
mod runner;
mod theme;
mod ui;

fn main() -> eframe::Result {
    ui::run()
}
