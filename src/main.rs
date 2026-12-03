mod app;
mod audio;
mod autosave;
mod contact;
mod docx;
mod docx_import;
mod editor;
mod elevenlabs;
mod epub;
mod fonts;
mod format;
mod icons;
mod import;
#[cfg(target_os = "macos")]
mod macos_menu;
mod manuscript;
mod model;
mod odt;
mod pages;
mod pdf;
mod portrait;
mod recents;
mod search;
mod shots;
mod spell;
mod templates;
mod theme;
mod versions;

/// The app version, from `Cargo.toml`. Release tags are `v` + this.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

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
