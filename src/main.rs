//! Q-Converter — lightweight, all-in-one file & data converter.
//!
//! Entry point: sets up the native window (icon, size, DPI), installs a crash
//! logger and hands control to the egui application.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod engine;
mod fonts;
mod formats;
mod settings;
mod theme;
mod update;

use eframe::egui;

/// Window icon decoded from the PNG embedded at compile time.
fn load_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .ok()?
        .to_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

/// In release builds there is no console, so a panic would vanish silently.
/// Write it to `%APPDATA%\Q-Converter\crash.log` instead.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let dir = settings::Settings::config_dir().unwrap_or_else(std::env::temp_dir);
        let _ = std::fs::create_dir_all(&dir);
        let message = format!(
            "Q-Converter crash\nversion: {}\n\n{info}\n",
            update::current_version()
        );
        let _ = std::fs::write(dir.join("crash.log"), message);
    }));
}

fn main() -> eframe::Result<()> {
    install_panic_hook();

    // Files passed on the command line (drag & drop onto the exe, "Open with"
    // and the Explorer context menu all land here).
    let initial_files: Vec<std::path::PathBuf> = std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .filter(|path| path.exists())
        .collect();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Q-Converter")
        .with_app_id("com.quotient.q-converter")
        .with_inner_size([1020.0, 700.0])
        .with_min_inner_size([880.0, 600.0]);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "Q-Converter",
        options,
        Box::new(move |cc| Ok(Box::new(app::ConverterApp::new(cc, initial_files)))),
    )
}
