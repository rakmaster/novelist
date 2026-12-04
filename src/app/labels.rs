//! Section labels: free-form words such as "flashback" or "battle" that the
//! writer attaches to sections, then uses to filter the outline.

use super::*;

pub(super) enum LabelChange {
    Add(String),
    Remove(String),
}

/// The label choices for one section: the book's labels as checkboxes, and
/// a field for a new one. Stays open so several can be ticked in a row.
pub(super) fn labels_menu(
    ui: &mut egui::Ui,
    salt: egui::Id,
    all: &[(String, usize)],
    current: &[String],
) -> Option<LabelChange> {
    let mut change = None;
    if all.is_empty() {
        ui.weak("No labels yet. Labels are words of your own, such as \u{201C}flashback\u{201D} or \u{201C}battle\u{201D}.");
    }
    for (label, _) in all {
        let mut on = current.iter().any(|l| l.to_lowercase() == label.to_lowercase());
        if ui.checkbox(&mut on, label).changed() {
            change = Some(if on { LabelChange::Add(label.clone()) } else { LabelChange::Remove(label.clone()) });
        }
    }
    ui.separator();
    let id = salt.with("new_label");
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text("New label").desired_width(140.0));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let add = ui.add_enabled(!text.trim().is_empty(), egui::Button::new("Add")).clicked();
        if (enter || add) && !text.trim().is_empty() {
            change = Some(LabelChange::Add(std::mem::take(&mut text)));
            r.request_focus();
        }
    });
    ui.data_mut(|d| d.insert_temp(id, text));
    change
}

/// Apply a change to a section, spelling new labels the way the book does.
pub(super) fn apply(node: &mut crate::model::Node, all: &[(String, usize)], change: LabelChange) -> bool {
    match change {
        LabelChange::Add(l) => crate::model::canonical_label(all, &l).is_some_and(|l| node.add_label(l)),
        LabelChange::Remove(l) => node.remove_label(&l),
    }
}

/// "Labels: flashback, battle" for the header, cut short if long.
pub(super) fn summary(labels: &[String]) -> String {
    const MAX: usize = 32;
    let all = labels.join(", ");
    if all.chars().count() <= MAX {
        format!("Labels: {all}")
    } else {
        format!("Labels: {}\u{2026}", all.chars().take(MAX - 1).collect::<String>().trim_end())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_is_short() {
        assert_eq!(summary(&["flashback".into(), "battle".into()]), "Labels: flashback, battle");
        let long: Vec<String> = ["one", "two", "three", "four", "five", "six", "seven"].map(String::from).to_vec();
        assert_eq!(summary(&long), "Labels: one, two, three, four, five, si\u{2026}");
    }
}
