//! Writing sprints: a timed stretch of writing that ends with a gentle notice
//! of the words added and removed during it. Nothing is saved in the book,
//! and an unfinished sprint simply ends.

use super::*;
use crate::writing_log::Baseline;
use std::time::{Duration, SystemTime};

pub(super) const LENGTHS: [u32; 5] = [10, 15, 25, 45, 60];

pub(super) struct Sprint {
    minutes: u32,
    started: SystemTime,
    base: Baseline,
    /// Words counted before the baseline was last moved.
    carried: (u32, u32),
}

pub(super) struct SprintDone {
    minutes: u32,
    early: bool,
    added: u32,
    removed: u32,
    /// When the notice first showed, for the confetti; set on first draw.
    shown_at: Option<f64>,
    /// Picks the headline and lays out the confetti.
    seed: u64,
}

/// How long the confetti falls, in seconds.
const CONFETTI_SECONDS: f64 = 3.5;

const CHEERS: [&str; 6] = [
    "Sprint complete!",
    "Nicely done!",
    "Look at you go!",
    "Words on the page!",
    "That\u{2019}s a sprint!",
    "Well written!",
];

/// A small xorshift generator: enough to scatter confetti.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Confetti falling across the whole window, `t` seconds in. Each piece is
/// worked out from the seed, so nothing needs to be stored between frames.
fn paint_confetti(ctx: &egui::Context, seed: u64, t: f32) {
    const COLORS: [Color32; 6] = [
        Color32::from_rgb(0xF2, 0xB7, 0x05),
        Color32::from_rgb(0xEF, 0x5B, 0x5B),
        Color32::from_rgb(0x2E, 0xC4, 0xB6),
        Color32::from_rgb(0x8E, 0x6C, 0xEF),
        Color32::from_rgb(0x3A, 0x9B, 0xF0),
        Color32::from_rgb(0xF5, 0x8A, 0x3C),
    ];
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("sprint_confetti")));
    let fade = (1.0 - ((t - (CONFETTI_SECONDS as f32 - 1.0)).max(0.0))).clamp(0.0, 1.0);
    let mut rng = Rng(seed | 1);
    for _ in 0..240 {
        let x0 = rect.left() + rng.next() * rect.width();
        let y0 = rect.top() - 20.0 - rng.next() * rect.height() * 0.6;
        let fall = 140.0 + rng.next() * 200.0;
        let sway = 10.0 + rng.next() * 30.0;
        let phase = rng.next() * std::f32::consts::TAU;
        let spin = (rng.next() - 0.5) * 12.0;
        let (w, h) = (7.0 + rng.next() * 6.0, 4.0 + rng.next() * 4.0);
        let color = COLORS[(rng.next() * COLORS.len() as f32) as usize % COLORS.len()];
        let y = y0 + fall * t + 60.0 * t * t;
        if y > rect.bottom() + 10.0 || y < rect.top() - 10.0 {
            continue;
        }
        let centre = egui::pos2(x0 + sway * (phase + t * 3.0).sin(), y);
        let angle = phase + spin * t;
        // Flipping over: the piece narrows and widens as it turns.
        let flip = (phase * 2.0 + t * 5.0).cos().abs().max(0.2);
        let (c, s) = (angle.cos(), angle.sin());
        let corner = |dx: f32, dy: f32| centre + vec2(dx * c - dy * s, dx * s + dy * c);
        let (hw, hh) = (w / 2.0, h / 2.0 * flip);
        painter.add(egui::Shape::convex_polygon(
            vec![corner(-hw, -hh), corner(hw, -hh), corner(hw, hh), corner(-hw, hh)],
            color.gamma_multiply(fade),
            Stroke::NONE,
        ));
    }
}

impl Sprint {
    fn ends(&self) -> SystemTime {
        self.started + Duration::from_secs(self.minutes as u64 * 60)
    }

    fn remaining(&self) -> Duration {
        self.ends().duration_since(SystemTime::now()).unwrap_or_default()
    }

    /// Words added and removed since the sprint started.
    fn changes(&self, book: &crate::model::Book) -> (u32, u32) {
        let (a, r) = self.base.changes(book);
        (self.carried.0 + a, self.carried.1 + r)
    }

    /// The book is being replaced wholesale (a version restored): keep what
    /// was written up to now, and count from the new book onward.
    pub(super) fn rebase(&mut self, before: &crate::model::Book, after: &crate::model::Book) {
        self.carried = self.changes(before);
        self.base = Baseline::new(after);
    }
}

/// "18 min left", or "under a minute left".
fn left(d: Duration) -> String {
    match d.as_secs().div_ceil(60) {
        0 | 1 if d.as_secs() < 60 => "under a minute left".into(),
        m => format!("{m} min left"),
    }
}

fn words_line(added: u32, removed: u32) -> String {
    match (added, removed) {
        (0, 0) => "No changes to the text.".into(),
        (a, 0) => format!("{} words added.", fmt_thousands(a as usize)),
        (0, r) => format!("{} words removed.", fmt_thousands(r as usize)),
        (a, r) => format!("{} words added, {} removed.", fmt_thousands(a as usize), fmt_thousands(r as usize)),
    }
}

impl App {
    pub(super) fn start_sprint(&mut self) {
        self.sprint_done = None;
        self.sprint = Some(Sprint {
            minutes: self.sprint_minutes,
            started: SystemTime::now(),
            base: Baseline::new(&self.book),
            carried: (0, 0),
        });
    }

    fn end_sprint(&mut self, early: bool) {
        let Some(s) = self.sprint.take() else { return };
        let (added, removed) = s.changes(&self.book);
        let minutes = if early {
            let secs = SystemTime::now().duration_since(s.started).unwrap_or_default().as_secs();
            ((secs + 30) / 60) as u32
        } else {
            s.minutes
        };
        let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
        self.sprint_done = Some(SprintDone { minutes, early, added, removed, shown_at: None, seed });
    }

    /// End the sprint when its time is up, and repaint in time to show the
    /// minutes going down. Runs every frame, in focus mode too.
    pub(super) fn tick_sprint(&mut self, ctx: &egui::Context) {
        let Some(s) = &self.sprint else { return };
        let left = s.remaining();
        if left.is_zero() {
            self.end_sprint(false);
            if !ctx.input(|i| i.viewport().focused.unwrap_or(true)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Informational,
                ));
            }
            return;
        }
        // The display changes once a minute; wake for that or the end.
        let to_next_minute = Duration::from_millis(left.as_millis() as u64 % 60_000 + 50);
        ctx.request_repaint_after(to_next_minute.min(left));
    }

    /// The running sprint in the status bar, quiet and grey. Clicking it
    /// opens the goals panel, where it can be ended early.
    pub(super) fn sprint_status(&self, ui: &mut egui::Ui) -> Option<egui::Response> {
        let s = self.sprint.as_ref()?;
        let text = egui::RichText::new(format!("Sprint \u{b7} {}", left(s.remaining()))).weak();
        Some(
            ui.add(egui::Label::new(text).sense(Sense::click()))
                .on_hover_text("Click to see the words so far or end the sprint early."),
        )
    }

    /// The faint time left in a corner, in focus mode.
    pub(super) fn sprint_corner(&self, ui: &egui::Ui) {
        let Some(s) = &self.sprint else { return };
        let rect = ui.ctx().content_rect();
        ui.painter().text(
            rect.right_bottom() - vec2(20.0, 14.0),
            Align2::RIGHT_BOTTOM,
            format!("Sprint \u{b7} {}", left(s.remaining())),
            FontId::proportional(12.0),
            ui.visuals().weak_text_color().gamma_multiply(0.7),
        );
    }

    /// The sprint section of the goals panel.
    pub(super) fn sprint_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Writing sprint").strong());
        if let Some(s) = &self.sprint {
            let (added, removed) = s.changes(&self.book);
            ui.label(format!("A {}-minute sprint \u{b7} {}", s.minutes, left(s.remaining())));
            ui.weak(format!("So far: {}", words_line(added, removed).to_lowercase()));
            if ui.button("End sprint").clicked() {
                self.end_sprint(true);
                ui.close();
            }
            return;
        }
        ui.weak("Write for a set time, then see the words you added.");
        ui.horizontal(|ui| {
            for m in LENGTHS {
                if ui.selectable_label(self.sprint_minutes == m, format!("{m} min")).clicked() {
                    self.sprint_minutes = m;
                }
            }
        });
        if ui.button("Start sprint").clicked() {
            self.start_sprint();
            ui.close();
        }
    }

    /// The end-of-sprint celebration: confetti, a cheer and the words
    /// written, large. It doesn't block writing and stays until dismissed.
    /// Even a sprint with no new words gets a kind word.
    pub(super) fn sprint_done_window(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some(d) = &mut self.sprint_done else { return };
        let since = now - *d.shown_at.get_or_insert(now);
        let party = !d.early || d.added > 0;
        if party && since < CONFETTI_SECONDS {
            paint_confetti(ctx, d.seed, since as f32);
            ctx.request_repaint();
        }
        let cheer = if d.early && d.added == 0 {
            "Sprint ended"
        } else {
            CHEERS[(d.seed % CHEERS.len() as u64) as usize]
        };
        let time = match d.minutes {
            0 => "in less than a minute".to_string(),
            1 => "in 1 minute".to_string(),
            m => format!("in {m} minutes"),
        };
        let (added, removed) = (d.added, d.removed);
        let (mut again, mut close) = (false, false);
        let style = ctx.global_style();
        egui::Window::new("Sprint finished")
            .id(egui::Id::unique("sprint_done"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .frame(egui::Frame::window(&style).inner_margin(28.0))
            .anchor(Align2::CENTER_TOP, vec2(0.0, 90.0))
            .show(ctx, |ui| {
                ui.set_width(320.0);
                ui.vertical_centered(|ui| {
                    let accent = ui.visuals().selection.stroke.color;
                    let bold = FontFamily::Name(editor::SERIF_BOLD.into());
                    ui.label(egui::RichText::new(cheer).font(FontId::new(26.0, bold.clone())));
                    ui.add_space(10.0);
                    if added > 0 {
                        ui.label(egui::RichText::new(fmt_thousands(added as usize)).font(FontId::new(52.0, bold)).color(accent));
                        let noun = if added == 1 { "new word" } else { "new words" };
                        ui.label(egui::RichText::new(format!("{noun} {time}")).size(15.0));
                    } else {
                        let spent = time.trim_start_matches("in ");
                        let spent = spent[..1].to_uppercase() + &spent[1..];
                        ui.label(egui::RichText::new(format!("{spent} with your book.")).size(15.0));
                        ui.label(egui::RichText::new("Thinking and planning count too.").size(15.0));
                    }
                    if removed > 0 {
                        ui.add_space(2.0);
                        ui.weak(format!("and {} trimmed along the way", fmt_thousands(removed as usize)));
                    }
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        let width = 100.0 + 8.0 + 170.0;
                        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
                        close = ui.add_sized([100.0, 28.0], egui::Button::new("Done")).clicked();
                        again = ui
                            .add_sized([170.0, 28.0], egui::Button::new(format!("Another {} minutes", self.sprint_minutes)))
                            .clicked();
                    });
                });
            });
        if again {
            self.start_sprint();
        } else if close || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.sprint_done = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_left_reads_calmly() {
        assert_eq!(left(Duration::from_secs(25 * 60)), "25 min left");
        assert_eq!(left(Duration::from_secs(18 * 60 + 1)), "19 min left");
        assert_eq!(left(Duration::from_secs(61)), "2 min left");
        assert_eq!(left(Duration::from_secs(59)), "under a minute left");
    }

    #[test]
    fn restoring_a_version_mid_sprint_keeps_the_words_and_skips_the_restore() {
        use crate::model::Book;
        let mut book = Book::default();
        let id = book.add_child(None, "One").unwrap();
        book.find_mut(id).unwrap().body = "one two".into();
        let mut s = Sprint { minutes: 25, started: SystemTime::now(), base: Baseline::new(&book), carried: (0, 0) };
        book.find_mut(id).unwrap().body = "one two three four".into();
        assert_eq!(s.changes(&book), (2, 0));
        let mut restored = Book::default();
        let other = restored.add_child(None, "Old").unwrap();
        restored.find_mut(other).unwrap().body = "a whole other book".into();
        s.rebase(&book, &restored);
        assert_eq!(s.changes(&restored), (2, 0));
        restored.find_mut(other).unwrap().body = "a whole other book again".into();
        assert_eq!(s.changes(&restored), (3, 0));
    }

    #[test]
    fn confetti_random_numbers_stay_in_range() {
        let mut r = Rng(12345);
        assert!((0..10_000).map(|_| r.next()).all(|x| (0.0..1.0).contains(&x)));
    }

    #[test]
    fn words_line_mentions_only_what_happened() {
        assert_eq!(words_line(612, 40), "612 words added, 40 removed.");
        assert_eq!(words_line(1_200, 0), "1,200 words added.");
        assert_eq!(words_line(0, 0), "No changes to the text.");
    }
}
