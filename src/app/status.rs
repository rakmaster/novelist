//! Section status: Draft, Revised or Done. Shown as a small coloured dot in
//! the outline, set from the outline's right-click menu or above the text,
//! and usable as an outline filter. Never red: a status says where a
//! section is, not that anything is wrong.

use super::*;
use crate::model::Status;

/// The dot colour for a status, readable in light and dark mode.
pub(super) fn color(status: Status) -> Color32 {
    match status {
        Status::Draft => Color32::from_rgb(0xD9, 0xA2, 0x1B),
        Status::Revised => Color32::from_rgb(0x3A, 0x8E, 0xE6),
        Status::Done => Color32::from_rgb(0x34, 0xA8, 0x53),
    }
}

pub(super) fn paint_dot(painter: &egui::Painter, center: egui::Pos2, status: Status) {
    painter.circle_filled(center, 4.0, color(status));
}

/// A label with the status's dot in front, for menus.
fn dot_label(ui: &mut egui::Ui, selected: bool, status: Option<Status>, text: &str) -> egui::Response {
    let r = ui.add(egui::Button::selectable(selected, format!("     {text}")));
    if let Some(s) = status {
        paint_dot(ui.painter(), egui::pos2(r.rect.left() + 12.0, r.rect.center().y), s);
    }
    r
}

/// Choices for a section's status. Returns the one picked, if any.
pub(super) fn status_menu(ui: &mut egui::Ui, current: Option<Status>) -> Option<Option<Status>> {
    let mut picked = None;
    for s in Status::ALL {
        if dot_label(ui, current == Some(s), Some(s), s.label()).clicked() {
            picked = Some(Some(s));
        }
    }
    ui.separator();
    if dot_label(ui, current.is_none(), None, "No status").clicked() {
        picked = Some(None);
    }
    if picked.is_some() {
        ui.close();
    }
    picked
}

/// The outline filter: all sections, or only those with one status.
pub(super) type Filter = Option<Option<Status>>;

fn filter_name(f: Filter) -> &'static str {
    match f {
        None => "All",
        Some(Some(s)) => s.label(),
        Some(None) => "No status",
    }
}

impl App {
    /// The filter button at the top of the outline. Returns a new filter
    /// when one is picked.
    pub(super) fn status_filter_ui(&self, ui: &mut egui::Ui) -> Option<Filter> {
        let f = self.status_filter;
        let text = match f {
            None => egui::RichText::new("Show: All"),
            Some(Some(s)) => egui::RichText::new(format!("Show: {}", s.label())).color(color(s)),
            Some(None) => egui::RichText::new("Show: No status"),
        };
        let counts = self.book.status_counts();
        let mut chosen = None;
        ui.menu_button(text, |ui| {
            let mut pick = |ui: &mut egui::Ui, choice: Filter, status: Option<Status>, n: Option<usize>| {
                let label = match n {
                    Some(n) => format!("{} ({n})", filter_name(choice)),
                    None => filter_name(choice).to_string(),
                };
                if dot_label(ui, f == choice, status, &label).clicked() {
                    chosen = Some(choice);
                    ui.close();
                }
            };
            pick(ui, None, None, None);
            ui.separator();
            for s in Status::ALL {
                pick(ui, Some(Some(s)), Some(s), Some(counts.get(&Some(s)).copied().unwrap_or(0)));
            }
            pick(ui, Some(None), None, Some(counts.get(&None).copied().unwrap_or(0)));
        })
        .response
        .on_hover_text("Show only sections with a given status");
        chosen
    }
}
