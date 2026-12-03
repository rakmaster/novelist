//! Settings: the Settings window, manuscript contact details, and saving
//! preferences between launches.

use super::*;

impl App {
    pub(super) fn apply_settings(&mut self, ctx: &egui::Context, s: crate::settings::Settings) {
        self.font_size = s.font_size;
        self.manuscript_format = s.manuscript_layout;
        ctx.set_theme(egui::ThemePreference::from(s.theme));
        self.spell_on = s.spellcheck;
        self.format_device = s.format_device;
        self.format_text = s.format_text;
        self.format_thumbs = s.format_thumbnails;
        self.pdf_size = s.pdf_size;
        self.pdf_chapters_on_right = s.pdf_chapters_on_right;
        self.settings_saved = s;
    }

    pub(super) fn current_settings(&self, ctx: &egui::Context) -> crate::settings::Settings {
        crate::settings::Settings {
            font_size: self.font_size,
            manuscript_layout: self.manuscript_format,
            theme: ctx.options(|o| o.theme_preference).into(),
            spellcheck: self.spell_on,
            format_device: self.format_device,
            format_text: self.format_text,
            format_thumbnails: self.format_thumbs,
            pdf_size: self.pdf_size,
            pdf_chapters_on_right: self.pdf_chapters_on_right,
        }
    }

    /// Save preferences when one has changed, once a slider drag is over.
    /// Screenshot mode never touches them.
    pub(super) fn save_settings_if_changed(&mut self, ctx: &egui::Context) {
        if self.shots.is_some() || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let now = self.current_settings(ctx);
        if now != self.settings_saved {
            now.save();
            self.settings_saved = now;
        }
    }

    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .vscroll(true)
            .max_height(640.0)
            .show(ctx, |ui| {
                ui.weak(format!("Wordmill {}", crate::VERSION));
                ui.add_space(4.0);
                ui.heading("Editor");
                ui.add(egui::Slider::new(&mut self.font_size, 12.0..=36.0).text("Font size"));
                ui.checkbox(&mut self.manuscript_format, "Manuscript layout")
                    .on_hover_text("Double-spaced, 0.5\" first-line indent, left-aligned, 6.5\" text column");
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Theme");
                    egui::widgets::global_theme_preference_buttons(ui);
                });
                ui.separator();
                self.contact_ui(ui);
                ui.separator();
                let h = ui.heading("Audio service");
                if std::mem::take(&mut self.settings_focus_audio) {
                    h.scroll_to_me(Some(Align::TOP));
                }
                self.audio_service_ui(ui);
            });
        self.settings_open = open;
    }

    pub(super) fn contact_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Manuscript title page");
        ui.weak("Optional. Shown under your name at the top of Word and ODT manuscripts, so agents and editors can reach you. Leave blank to show just your name.");
        ui.add_space(4.0);
        let before = self.contact.clone();
        let c = &mut self.contact;
        egui::Grid::new("contact").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Legal name");
            ui.add(egui::TextEdit::singleline(&mut c.legal_name).hint_text("If you write under a pen name").desired_width(300.0));
            ui.end_row();
            ui.label("Address");
            ui.add(egui::TextEdit::multiline(&mut c.address).desired_rows(3).desired_width(300.0));
            ui.end_row();
            ui.label("Phone");
            ui.add(egui::TextEdit::singleline(&mut c.phone).desired_width(300.0));
            ui.end_row();
            ui.label("Email");
            ui.add(egui::TextEdit::singleline(&mut c.email).desired_width(300.0));
            ui.end_row();
        });
        if self.contact != before {
            self.contact.save();
        }
    }
}
