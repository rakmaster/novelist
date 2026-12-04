//! Inline notes: `[[...]]` in a section's text, the writer's own. They never
//! print, export, read aloud or count as words. The status bar shows how
//! many the book has, and clicking it lists them to jump to.

use std::ops::Range;

use eframe::egui;

use super::App;
use crate::format;
use crate::model::{Book, NodeId};
use crate::search::Match;

/// One note somewhere in the book.
pub(super) struct NoteRef {
    pub node: NodeId,
    /// Byte range in the section's body, brackets included.
    pub range: Range<usize>,
    pub text: String,
}

/// Every note in the book, in outline order.
pub(super) fn book_notes(book: &Book) -> Vec<NoteRef> {
    let mut out = Vec::new();
    for (id, _, _) in book.flatten() {
        let Some(n) = book.find(id) else { continue };
        for range in format::notes(&n.body) {
            let text = format::note_text(&n.body, range.clone()).to_string();
            out.push(NoteRef { node: id, range, text });
        }
    }
    out
}

/// Cut `s` to about `max` characters on a word boundary.
fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    let cut = cut.rfind(' ').map_or(cut.as_str(), |p| &cut[..p]);
    format!("{}\u{2026}", cut.trim_end())
}

impl App {
    /// "N notes" in the status bar, when there are any, with the list in a
    /// popup above it.
    pub(super) fn notes_status(&mut self, ui: &mut egui::Ui) {
        let notes = book_notes(&self.book);
        if notes.is_empty() {
            return;
        }
        ui.separator();
        let label = if notes.len() == 1 { "1 note".to_string() } else { format!("{} notes", notes.len()) };
        let resp = ui
            .add(egui::Label::new(label).sense(egui::Sense::click()))
            .on_hover_text("Your notes in the text, [[like this]]. They never print or export. Click to list them.");
        let mut jump = None;
        egui::Popup::from_toggle_button_response(&resp)
            .align(egui::RectAlign::TOP_START)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(340.0);
                ui.label(egui::RichText::new("Notes").strong());
                ui.weak("Click one to go to it.");
                ui.add_space(4.0);
                let numbers: std::collections::HashMap<NodeId, String> =
                    self.book.flatten().into_iter().map(|(i, _, n)| (i, n)).collect();
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    let mut last = None;
                    for n in &notes {
                        if last != Some(n.node) {
                            last = Some(n.node);
                            let title = self.book.find(n.node).map(|s| s.title.as_str()).unwrap_or("");
                            let num = numbers.get(&n.node).map(String::as_str).unwrap_or("");
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(format!("{num}  {title}")).small().weak());
                        }
                        let text = if n.text.is_empty() { "(empty note)".to_string() } else { clip(&n.text, 80) };
                        let r = ui.add(
                            egui::Button::new(text)
                                .fill(crate::editor::note_fill(ui.visuals()))
                                .wrap()
                                .min_size(egui::vec2(ui.available_width(), 0.0)),
                        );
                        if r.clicked() {
                            jump = Some(Match { node: n.node, range: n.range.clone() });
                            ui.close();
                        }
                    }
                });
            });
        if let Some(m) = jump {
            self.goto_match(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_listed_in_outline_order() {
        let mut b = Book::default();
        let first = b.roots[0].id;
        b.find_mut(first).unwrap().body = "One [[check this]] two.\n[[ move up ]]".into();
        let second = b.add_child(None, "Two").unwrap();
        b.find_mut(second).unwrap().body = "Plain.".into();
        let third = b.add_child(None, "Three").unwrap();
        b.find_mut(third).unwrap().body = "Last [[]].".into();
        let notes = book_notes(&b);
        let got: Vec<(NodeId, &str)> = notes.iter().map(|n| (n.node, n.text.as_str())).collect();
        assert_eq!(got, vec![(first, "check this"), (first, "move up"), (third, "")]);
        // Notes don't count as words.
        assert_eq!(b.find(first).unwrap().word_count(), 2);
    }

    #[test]
    fn long_notes_are_clipped_on_a_word() {
        assert_eq!(clip("short", 10), "short");
        assert_eq!(clip("one two three four", 10), "one two\u{2026}");
    }
}
