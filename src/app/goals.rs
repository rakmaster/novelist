//! The goals panel that opens from the word count in the status bar: an
//! optional length target, an optional date with a pace estimate, and the
//! writing log. Everything here is off until the author turns it on, and it
//! only ever describes what has been written, never what hasn't.

use super::*;
use crate::model::Pace;
use chrono::{Datelike, NaiveDate};

impl App {
    pub(super) fn target_ui(&mut self, ui: &mut egui::Ui) {
        ui.set_width(280.0);
        ui.label(egui::RichText::new("Book length target").strong());
        ui.weak("Optional. Shows how far along the book is, next to the word count. Many novels run 70,000 to 100,000 words.");
        ui.add_space(6.0);
        let id = egui::Id::unique("target_words_input");
        let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| {
            self.book.goals.target_words.map(|t| fmt_thousands(t as usize)).unwrap_or_default()
        });
        let parsed: Option<u32> = text.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok().filter(|n| *n > 0);
        let mut set = false;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text("80,000").desired_width(110.0));
            ui.label("words");
            set = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        });
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
        ui.horizontal(|ui| {
            set |= ui.add_enabled(parsed.is_some(), egui::Button::new("Set target")).clicked();
            if self.book.goals.target_words.is_some() && ui.button("Remove target").clicked() {
                self.book.goals.target_words = None;
                self.book.goals.deadline = None;
                self.dirty = true;
                ui.data_mut(|d| d.remove::<String>(id));
            }
        });
        if set && let Some(n) = parsed {
            if self.book.goals.target_words != Some(n) {
                self.book.goals.target_words = Some(n);
                self.dirty = true;
            }
            ui.data_mut(|d| d.remove::<String>(id));
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        if self.book.goals.target_words.is_some() {
            ui.add_space(6.0);
            self.deadline_ui(ui);
        }
        ui.add_space(4.0);
        ui.separator();
        self.log_ui(ui);
        ui.add_space(4.0);
        ui.separator();
        self.sprint_ui(ui);
    }

    fn log_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Writing log").strong());
        let mut on = self.book.goals.log_on;
        if ui.checkbox(&mut on, "Keep a writing log for this book").changed() {
            self.book.goals.log_on = on;
            self.log = on.then(|| crate::writing_log::Tracker::starting_now(&self.book));
            self.dirty = true;
        }
        if !on {
            ui.weak("Notes the words you add and remove each day, so a day of revising counts too.");
            return;
        }
        if self.log.as_mut().is_some_and(|t| t.update(&mut self.book, crate::writing_log::today())) {
            self.dirty = true;
        }
        if self.book.goals.log.is_empty() {
            ui.weak("Days you write or revise will appear here.");
            return;
        }
        let today = crate::writing_log::today();
        egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
            egui::Grid::new("writing_log").num_columns(3).spacing([14.0, 4.0]).show(ui, |ui| {
                for day in self.book.goals.log.iter().rev() {
                    ui.label(log_date(&day.date, today));
                    ui.label(format!("{} added", fmt_thousands(day.added as usize)));
                    ui.weak(format!("{} removed", fmt_thousands(day.removed as usize)));
                    ui.end_row();
                }
            });
        });
    }

    fn deadline_ui(&mut self, ui: &mut egui::Ui) {
        let today = crate::writing_log::today();
        let due = self.book.goals.deadline_date();
        let open_id = egui::Id::unique("deadline_calendar_open");
        let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
        ui.horizontal(|ui| {
            ui.label("Finish by");
            let label = due.map_or("Choose a date\u{2026}".to_string(), |d| d.format("%a, %b %-d, %Y").to_string());
            if ui.add(egui::Button::new(label).selected(open)).clicked() {
                open = !open;
            }
            if due.is_some() && ui.button("Clear").clicked() {
                self.book.goals.deadline = None;
                self.dirty = true;
                open = false;
            }
        });
        if open {
            let month_id = egui::Id::unique("deadline_calendar_month");
            let mut month = ui
                .data(|d| d.get_temp::<NaiveDate>(month_id))
                .unwrap_or_else(|| first_of_month(due.unwrap_or(today)));
            if let Some(d) = calendar(ui, &mut month, due, today) {
                self.book.goals.deadline = Some(crate::writing_log::key(d));
                self.dirty = true;
                open = false;
            }
            ui.data_mut(|d| d.insert_temp(month_id, month));
        }
        ui.data_mut(|d| d.insert_temp(open_id, open));
        match self.book.goals.pace(self.book.total_word_count(), today) {
            Some(Pace::PerDay { words, days }) => {
                let target = fmt_thousands(self.book.goals.target_words.unwrap_or(0) as usize);
                let by = due.map(|d| short_date(d, today)).unwrap_or_default();
                ui.label(format!("About {} words a day would reach {target} by {by}.", fmt_thousands(words as usize)));
                let days = if days == 1 { "1 day".to_string() } else { format!("{days} days") };
                ui.weak(format!("An estimate over {days}, counting today. It's a guide, not a quota."));
            }
            Some(Pace::Reached) => {
                ui.label("You\u{2019}ve reached your target.");
            }
            Some(Pace::Passed) => {
                ui.weak("Choose a later date to see a daily estimate.");
            }
            None if !open => {
                ui.weak("Optional. With a date, Wordmill estimates a daily pace.");
            }
            None => {}
        }
    }
}

/// "Mar 31", or "Mar 31, 2028" when it isn't this year.
fn short_date(d: NaiveDate, today: NaiveDate) -> String {
    if d.year() == today.year() { d.format("%b %-d") } else { d.format("%b %-d, %Y") }.to_string()
}

fn first_of_month(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// A month calendar drawn inside the panel. Days before today can't be
/// chosen. Returns the day clicked.
fn calendar(ui: &mut egui::Ui, month: &mut NaiveDate, selected: Option<NaiveDate>, today: NaiveDate) -> Option<NaiveDate> {
    const CELL: egui::Vec2 = egui::vec2(32.0, 22.0);
    let mut picked = None;
    ui.horizontal(|ui| {
        let earliest = first_of_month(today);
        if ui.add_enabled(*month > earliest, egui::Button::new("\u{2039}").frame(false)).clicked() {
            *month = first_of_month(*month - chrono::Days::new(1));
        }
        ui.add_sized([CELL.x * 7.0 - 48.0, CELL.y], egui::Label::new(egui::RichText::new(month.format("%B %Y").to_string()).strong()));
        if ui.add(egui::Button::new("\u{203A}").frame(false)).clicked() {
            *month = first_of_month(*month + chrono::Days::new(32));
        }
    });
    egui::Grid::new("deadline_calendar").spacing([0.0, 2.0]).min_col_width(CELL.x).show(ui, |ui| {
        for w in ["S", "M", "T", "W", "T", "F", "S"] {
            ui.add_sized(CELL, egui::Label::new(egui::RichText::new(w).weak()));
        }
        ui.end_row();
        let lead = month.weekday().num_days_from_sunday();
        for _ in 0..lead {
            ui.add_sized(CELL, egui::Label::new(""));
        }
        let mut col = lead;
        let mut d = *month;
        while d.month() == month.month() {
            let mut text = egui::RichText::new(d.day().to_string());
            if d == today {
                text = text.strong().underline();
            }
            let r = ui.add_enabled(d >= today, |ui: &mut egui::Ui| {
                ui.add_sized(CELL, egui::Button::selectable(selected == Some(d), text).frame_when_inactive(selected == Some(d)))
            });
            if r.clicked() {
                picked = Some(d);
            }
            col += 1;
            if col.is_multiple_of(7) {
                ui.end_row();
            }
            d = d + chrono::Days::new(1);
        }
    });
    picked
}

/// "Today", "Yesterday", "Wed, Dec 2", or with the year when it isn't this one.
fn log_date(date: &str, today: chrono::NaiveDate) -> String {
    let Ok(d) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") else {
        return date.to_string();
    };
    use chrono::Datelike;
    if d == today {
        "Today".into()
    } else if today.pred_opt() == Some(d) {
        "Yesterday".into()
    } else if d.year() == today.year() {
        d.format("%a, %b %-d").to_string()
    } else {
        d.format("%b %-d, %Y").to_string()
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_read_naturally() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(log_date("2026-12-04", today), "Today");
        assert_eq!(log_date("2026-12-03", today), "Yesterday");
        assert_eq!(log_date("2026-11-30", today), "Mon, Nov 30");
        assert_eq!(log_date("2025-12-30", today), "Dec 30, 2025");
        assert_eq!(short_date(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(), today), "Dec 31");
        assert_eq!(short_date(NaiveDate::from_ymd_opt(2027, 3, 31).unwrap(), today), "Mar 31, 2027");
        assert_eq!(first_of_month(NaiveDate::from_ymd_opt(2027, 3, 31).unwrap()), NaiveDate::from_ymd_opt(2027, 3, 1).unwrap());
    }
}
