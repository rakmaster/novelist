mod app;
mod audio;
mod editor;
mod elevenlabs;
mod format;
mod icons;
mod import;
#[cfg(target_os = "macos")]
mod macos_menu;
mod model;
mod pages;
mod portrait;
mod recents;
mod search;
mod shots;
mod spell;
mod templates;
mod theme;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_title("Wordmill"),
        ..Default::default()
    };
    eframe::run_native(
        "Wordmill",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc, shots::from_args())))),
    )
}
