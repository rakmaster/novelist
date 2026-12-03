//! Import and export: opening Word and ODT files as books, the outline &
//! notes importer, and saving EPUB, Word, ODT, PDF, Markdown and text.

use super::*;

impl App {
    /// Open a Word or OpenDocument file as a new, unsaved book.
    pub(super) fn import_document(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Word or OpenDocument", &["docx", "odt"])
            .pick_file()
        else {
            return;
        };
        let odt = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("odt"));
        let result = if odt { crate::odt_import::import(&path) } else { crate::docx_import::import(&path) };
        match result {
            Ok(imported) => {
                let count = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
                let mut message = format!("Imported \u{201C}{}\u{201D}: ", imported.book.title);
                if imported.parts > 0 {
                    message.push_str(&count(imported.parts, "part", "parts"));
                    message.push_str(", ");
                }
                message.push_str(&count(imported.chapters, "chapter", "chapters"));
                message.push('.');
                if imported.front_matter {
                    message.push_str(" Text before the first heading is in \u{201C}Front matter\u{201D}.");
                }
                message.push_str(" Save asks where to put the book.");
                self.load_book(imported.book, None);
                self.dirty = true;
                self.message = message;
            }
            Err(e) => {
                self.message = format!("Import failed: {e}");
                self.launcher_error = self.message.clone();
            }
        }
    }

    pub(super) fn export(&mut self, markdown: bool) {
        let (ext, text) = if markdown {
            ("md", self.book.to_markdown())
        } else {
            ("txt", self.book.to_plain_text())
        };
        if let Some(p) = rfd::FileDialog::new()
            .set_file_name(format!("{}.{ext}", self.book.title))
            .save_file()
        {
            self.message = match std::fs::write(&p, text) {
                Ok(()) => "Exported".into(),
                Err(e) => format!("Export failed: {e}"),
            };
        }
    }

    pub(super) fn export_epub(&mut self) {
        self.export_file("EPUB ebook", "epub", crate::epub::export);
    }

    pub(super) fn export_docx(&mut self) {
        let contact = self.contact.clone();
        self.export_file("Word manuscript", "docx", move |book, path| crate::docx::export(book, &contact, path));
    }

    pub(super) fn export_odt(&mut self) {
        let contact = self.contact.clone();
        self.export_file("OpenDocument manuscript", "odt", move |book, path| crate::odt::export(book, &contact, path));
    }

    pub(super) fn pdf_window(&mut self, ctx: &egui::Context) {
        use crate::pdf::{PageSize, PdfLayout};
        let mut open = self.pdf_open;
        let mut export = false;
        egui::Window::new("Export PDF").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label(egui::RichText::new("Page size").small().weak());
            egui::ComboBox::from_id_salt("pdf_size").selected_text(self.pdf_size.label()).width(220.0).show_ui(ui, |ui| {
                for size in PageSize::ALL {
                    ui.selectable_value(&mut self.pdf_size, size, size.label());
                }
            });
            ui.add_space(6.0);
            if self.pdf_size.is_print() {
                ui.label("A print-ready interior: mirrored margins with room for the spine, the author and title at the top of facing pages, and page numbers. Upload the cover to your print service separately.");
                ui.checkbox(&mut self.pdf_chapters_on_right, "Start each part and chapter on a right-hand page");
            } else {
                ui.label("A copy for reading on screen or printing at home, with the cover and page numbers.");
            }
            ui.weak("Fonts, headings and scene breaks follow the Book style in the Format tab.");
            ui.add_space(8.0);
            export = ui.button("Export…").clicked();
        });
        self.pdf_open = open && !export;
        if export {
            let mut layout = PdfLayout::new(self.pdf_size);
            layout.chapters_on_right = self.pdf_size.is_print() && self.pdf_chapters_on_right;
            let ctx = ctx.clone();
            self.export_file("PDF", "pdf", move |book, path| crate::pdf::export(&ctx, book, &layout, path));
        }
    }

    pub(super) fn export_file(
        &mut self,
        kind: &str,
        ext: &str,
        write: impl FnOnce(&Book, &std::path::Path) -> std::io::Result<()>,
    ) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter(kind, &[ext])
            .set_file_name(format!("{}.{ext}", self.book.title))
            .save_file()
        {
            self.message = match write(&self.book, &p) {
                Ok(()) => format!("Exported {}", p.file_name().unwrap_or_default().to_string_lossy()),
                Err(e) => format!("{kind} export failed: {e}"),
            };
        }
    }

    pub(super) fn import_window(&mut self, ctx: &egui::Context) {
        let mut open = self.import_open;
        let mut do_import = false;
        let mut load_file = false;
        let mut cancel = false;
        egui::Window::new("Import outline & notes")
            .open(&mut open)
            .collapsible(false)
            .default_size([620.0, 420.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.import_mode, ImportMode::Combined, "All (outline, characters, background)");
                    ui.radio_value(&mut self.import_mode, ImportMode::Outline, "Outline only");
                    ui.radio_value(&mut self.import_mode, ImportMode::Characters, "Characters only");
                    ui.radio_value(&mut self.import_mode, ImportMode::World, "Background only");
                });
                ui.weak(match self.import_mode {
                    ImportMode::Outline => {
                        "Lines: 'Prelude: synopsis', 'Part I: Title (Chapters 1-7)', 'Chapter N: Title: synopsis'. Chapters nest under the preceding Part."
                    }
                    ImportMode::Characters => {
                        "Use '# Name' headings, 'Name: description' lines, or a name on its own line. Optional labels: Aliases, Role, Description, Synopsis, Notes."
                    }
                    ImportMode::World => {
                        "Paste background notes (world, places, timeline, research...). Short standalone lines (or '# Category') become categories; a short title line followed by text becomes an entry. 'Name - Alt - Alt' sets other names."
                    }
                    ImportMode::Combined => {
                        "Separate the parts with lines reading 'Outline', 'Characters' and 'Background' (text before the first header is the outline)."
                    }
                });
                egui::ScrollArea::vertical().max_height(ui.available_height() - 40.0).show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.import_text)
                            .desired_width(f32::INFINITY)
                            .desired_rows(16),
                    );
                });
                ui.horizontal(|ui| {
                    do_import = ui
                        .add_enabled(!self.import_text.trim().is_empty(), egui::Button::new("Import"))
                        .clicked();
                    load_file = ui.button("Load from file…").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if load_file
            && let Some(p) = rfd::FileDialog::new().add_filter("Text", &["txt", "md"]).pick_file() {
                match std::fs::read_to_string(&p) {
                    Ok(s) => self.import_text = s,
                    Err(e) => self.message = format!("Read failed: {e}"),
                }
            }
        if do_import {
            self.snapshot();
            let text = std::mem::take(&mut self.import_text);
            self.message = match self.import_mode {
                ImportMode::Outline => format!("Imported {} sections", self.book.import_outline(&text)),
                ImportMode::Characters => {
                    let (a, u) = self.book.import_characters(&text);
                    format!("Characters: {a} added, {u} updated")
                }
                ImportMode::World => {
                    let (a, u) = self.book.import_world(&text);
                    format!("Background: {a} added, {u} updated")
                }
                ImportMode::Combined => {
                    let (s, a, u, w) = self.book.import_combined(&text);
                    format!("Imported {s} sections; characters: {a} added, {u} updated; background entries: {w}")
                }
            };
            if self.selected_char.is_none() {
                self.selected_char = self.book.characters.first().map(|c| c.id);
            }
            if self.selected_world.is_none() {
                self.selected_world = self.book.world.first().map(|e| e.id);
            }
            self.dirty = true;
            self.selected = self.book.roots.first().map(|n| n.id);
            open = false;
        }
        if cancel {
            open = false;
        }
        self.import_open = open;
    }
}
