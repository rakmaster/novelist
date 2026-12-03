//! Settings: the Settings window, manuscript contact details, and saving
//! preferences between launches.

use super::*;
use crate::settings::Topic;

impl App {
    pub(super) fn apply_settings(&mut self, ctx: &egui::Context, s: crate::settings::Settings) {
        self.font_size = s.font_size;
        self.manuscript_format = s.manuscript_layout;
        ctx.set_theme(egui::ThemePreference::from(s.theme));
        self.spell_on = s.spellcheck;
        self.grammar_on = s.grammar;
        self.grammar_off = s.grammar_off.clone();
        self.grammar.set_off_rules(&self.grammar_off);
        self.format_device = s.format_device;
        self.format_text = s.format_text;
        self.format_thumbs = s.format_thumbnails;
        self.pdf_size = s.pdf_size;
        self.pdf_chapters_on_right = s.pdf_chapters_on_right;
        self.settings_topic = s.settings_topic;
        self.settings_size = s.settings_size;
        self.settings_saved = s;
    }

    pub(super) fn current_settings(&self, ctx: &egui::Context) -> crate::settings::Settings {
        crate::settings::Settings {
            font_size: self.font_size,
            manuscript_layout: self.manuscript_format,
            theme: ctx.options(|o| o.theme_preference).into(),
            spellcheck: self.spell_on,
            grammar: self.grammar_on,
            grammar_off: self.grammar_off.clone(),
            format_device: self.format_device,
            format_text: self.format_text,
            format_thumbnails: self.format_thumbs,
            pdf_size: self.pdf_size,
            pdf_chapters_on_right: self.pdf_chapters_on_right,
            settings_topic: self.settings_topic,
            settings_size: self.settings_size,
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

    /// Open Settings at a topic.
    pub(super) fn open_settings(&mut self, topic: Topic) {
        self.settings_topic = topic;
        self.settings_search.clear();
        self.settings_open = true;
    }

    /// Settings in the style of an IDE's preferences: topics down the left,
    /// with a search box, and the chosen topic's settings on the right.
    /// Everything saves as soon as it changes.
    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let [w, h] = self.settings_size;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_size([w, h])
            .min_size([560.0, 360.0])
            .show(ctx, |ui| {
                let size = ui.available_size();
                self.settings_size = [size.x.round(), size.y.round()];
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(vec2(190.0, size.y), egui::Layout::top_down(Align::Min), |ui| {
                        self.settings_topics(ui)
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        egui::ScrollArea::vertical().id_salt("settings_page").auto_shrink(false).show(ui, |ui| {
                            ui.set_max_width(ui.available_width().min(620.0));
                            self.settings_page(ui);
                        });
                    });
                });
            });
        self.settings_open = open;
    }

    fn settings_topics(&mut self, ui: &mut egui::Ui) {
        ui.set_width(190.0);
        ui.add(egui::TextEdit::singleline(&mut self.settings_search).hint_text("Search settings").desired_width(180.0));
        ui.add_space(8.0);
        let shown: Vec<Topic> = Topic::ALL.into_iter().filter(|t| t.matches(&self.settings_search)).collect();
        if let Some(&first) = shown.first()
            && !shown.contains(&self.settings_topic)
        {
            self.settings_topic = first;
        }
        if shown.is_empty() {
            ui.weak("No settings match.");
        }
        for topic in shown {
            let text = egui::RichText::new(topic.title()).size(15.0);
            let row = egui::Button::selectable(self.settings_topic == topic, text).min_size(vec2(180.0, 28.0));
            if ui.add(row).clicked() {
                self.settings_topic = topic;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(Align::Min), |ui| {
            ui.weak(format!("Wordmill {}", crate::VERSION));
        });
    }

    fn grammar_ui(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.grammar_on, "Check grammar as you type");
        explain(
            ui,
            "Underlines grammar and punctuation problems in blue. Right-click one to see what's wrong and fix it. \
             Checking happens on this Mac with Harper; nothing is sent anywhere.",
        );
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Checks you turned off").strong());
        if self.grammar_off.is_empty() {
            explain(ui, "None. To turn a check off, right-click a problem it found and choose Turn off this check.");
            return;
        }
        let mut back_on = None;
        for rule in &self.grammar_off {
            ui.horizontal(|ui| {
                ui.label(crate::grammar::rule_title(rule));
                if ui.small_button("Turn back on").clicked() {
                    back_on = Some(rule.clone());
                }
            });
        }
        if let Some(rule) = back_on {
            self.grammar_off.retain(|r| *r != rule);
            self.grammar.set_off_rules(&self.grammar_off);
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let topic = self.settings_topic;
        ui.heading(topic.title());
        ui.add_space(10.0);
        match topic {
            Topic::Editor => {
                ui.add(egui::Slider::new(&mut self.font_size, 12.0..=36.0).text("Font size"));
                explain(ui, "The size of the text you write in. The Format tab and the exports set their own sizes.");
                ui.checkbox(&mut self.manuscript_format, "Manuscript layout");
                explain(
                    ui,
                    "Double-spaced, with a half-inch first-line indent and a 6.5-inch column, like a printed manuscript.",
                );
                ui.checkbox(&mut self.spell_on, "Check spelling as you type");
                explain(
                    ui,
                    "Underlines words the dictionary doesn't know. Character and place names are always known.",
                );
            }
            Topic::Grammar => self.grammar_ui(ui),
            Topic::Appearance => {
                ui.horizontal(|ui| {
                    ui.label("Theme");
                    egui::widgets::global_theme_preference_buttons(ui);
                });
                explain(ui, "System follows your computer's light or dark mode.");
            }
            Topic::Manuscripts => self.contact_ui(ui),
            Topic::Export => {
                use crate::pdf::PageSize;
                ui.label(egui::RichText::new("PDF").strong());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Page size");
                    egui::ComboBox::from_id_salt("settings_pdf_size")
                        .selected_text(self.pdf_size.label())
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for size in PageSize::ALL {
                                ui.selectable_value(&mut self.pdf_size, size, size.label());
                            }
                        });
                });
                explain(
                    ui,
                    "Export PDF starts with this size. Letter and A4 make a reading copy; the trim sizes make a print-ready interior.",
                );
                ui.checkbox(&mut self.pdf_chapters_on_right, "Start each part and chapter on a right-hand page");
                explain(ui, "For print sizes only. Blank pages are added where needed.");
                ui.add_space(6.0);
                ui.weak("EPUB and PDF follow the Book style in the Format tab, which is saved with each book.");
            }
            Topic::AudioService => self.audio_service_ui(ui),
        }
    }

    fn contact_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Title page contact details").strong());
        ui.weak("Optional. Shown under your name at the top of Word and ODT manuscripts, so agents and editors can reach you. Leave blank to show just your name.");
        ui.add_space(4.0);
        let before = self.contact.clone();
        let c = &mut self.contact;
        egui::Grid::new("contact").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Legal name");
            ui.add(
                egui::TextEdit::singleline(&mut c.legal_name)
                    .hint_text("If you write under a pen name")
                    .desired_width(300.0),
            );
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

/// A setting's explanation, under its control.
fn explain(ui: &mut egui::Ui, text: &str) {
    ui.add_space(2.0);
    ui.weak(text);
    ui.add_space(12.0);
}
