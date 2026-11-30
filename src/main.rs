#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod audio;
mod config;
mod diagnostics;
mod input;
mod presets;
mod scrcpy_protocol;
mod session;
mod theme;
mod ui;
mod video;

use eframe::egui;

fn main() -> eframe::Result<()> {
    diagnostics::init();
    log::info!("Drust Cast v{} started", env!("CARGO_PKG_VERSION"));

    let app_title = format!("Drust Cast v{}", env!("CARGO_PKG_VERSION"));
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(&app_title)
            .with_inner_size([1040.0, 680.0])
            .with_min_inner_size([360.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        &app_title,
        native_options,
        Box::new(|cc| Ok(Box::new(ui::DrustCastApp::new(cc)))),
    )
}
