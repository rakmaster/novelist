//! The neutral writing log: words added and removed per day.
//!
//! Counting edits as they happen would count every half-typed word, so the
//! log compares the book with how it stood at the start of the day (or when
//! the book was opened) instead. A word counts as added when the section now
//! has more of it than before, and removed when it has fewer. Replacing a
//! word counts as one of each, so a day of revision shows up as work too.
//! Moving text around within a section counts as neither.

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::model::{Book, LogDay, Node, NodeId, count_words};

/// The section texts at one moment, to count words added and removed since.
pub struct Baseline(HashMap<NodeId, String>);

impl Baseline {
    pub fn new(book: &Book) -> Self {
        Baseline(bodies(book))
    }

    /// Words added and removed in the book since the baseline was taken.
    pub fn changes(&self, book: &Book) -> (u32, u32) {
        let base = &self.0;
        let (mut added, mut removed) = (0u32, 0u32);
        let mut seen = 0;
        visit(&book.roots, &mut |id, text| {
            let before = match base.get(&id) {
                Some(b) => {
                    seen += 1;
                    b.as_str()
                }
                None => "",
            };
            if before != text {
                let (a, r) = diff(before, text);
                added += a;
                removed += r;
            }
        });
        if seen < base.len() {
            let mut now = std::collections::HashSet::new();
            visit(&book.roots, &mut |id, _| {
                now.insert(id);
            });
            for (id, text) in base {
                if !now.contains(id) {
                    removed += count_words(text) as u32;
                }
            }
        }
        (added, removed)
    }
}

/// Compares the book with a baseline and keeps today's log entry current.
pub struct Tracker {
    date: NaiveDate,
    base: Baseline,
    /// Today's entry as it stood when the baseline was taken.
    start: (u32, u32),
}

impl Tracker {
    pub fn new(book: &Book, today: NaiveDate) -> Self {
        Tracker { date: today, base: Baseline::new(book), start: entry(book, today) }
    }

    /// A tracker starting from the book as it is now.
    pub fn starting_now(book: &Book) -> Self {
        Tracker::new(book, today())
    }

    /// Bring today's entry up to date with the book. Returns whether the log
    /// changed. On a new day, the previous day keeps what it had and counting
    /// starts again from the book as it is now.
    pub fn update(&mut self, book: &mut Book, today: NaiveDate) -> bool {
        let changed = self.record(book);
        if today != self.date {
            *self = Tracker::new(book, today);
        }
        changed
    }

    fn record(&self, book: &mut Book) -> bool {
        let (added, removed) = self.base.changes(book);
        let (added, removed) = (self.start.0 + added, self.start.1 + removed);
        let date = key(self.date);
        let log = &mut book.goals.log;
        match log.iter_mut().find(|d| d.date == date) {
            Some(d) if (d.added, d.removed) == (added, removed) => false,
            Some(d) => {
                (d.added, d.removed) = (added, removed);
                true
            }
            None if added == 0 && removed == 0 => false,
            None => {
                log.push(LogDay { date, added, removed });
                log.sort_by(|a, b| a.date.cmp(&b.date));
                true
            }
        }
    }
}

pub fn key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

fn entry(book: &Book, date: NaiveDate) -> (u32, u32) {
    let date = key(date);
    book.goals.log.iter().find(|d| d.date == date).map_or((0, 0), |d| (d.added, d.removed))
}

fn bodies(book: &Book) -> HashMap<NodeId, String> {
    let mut out = HashMap::new();
    visit(&book.roots, &mut |id, text| {
        out.insert(id, text.to_string());
    });
    out
}

fn visit(nodes: &[Node], f: &mut impl FnMut(NodeId, &str)) {
    for n in nodes {
        // Editing a note isn't writing the book.
        f(n.id, &crate::format::strip_notes(&n.body));
        visit(&n.children, f);
    }
}

/// Words added and removed between two versions of a text, ignoring order.
fn diff(before: &str, after: &str) -> (u32, u32) {
    let mut counts: HashMap<&str, i64> = HashMap::new();
    for w in after.split_whitespace() {
        *counts.entry(w).or_default() += 1;
    }
    for w in before.split_whitespace() {
        *counts.entry(w).or_default() -= 1;
    }
    counts.values().fold((0, 0), |(a, r), &n| {
        if n > 0 { (a + n as u32, r) } else { (a, r + (-n) as u32) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn book_with(text: &str) -> (Book, NodeId) {
        let mut b = Book::default();
        let id = b.add_child(None, "One").unwrap();
        b.find_mut(id).unwrap().body = text.into();
        (b, id)
    }

    /// How long the log and sprints take to compare a novel-length book.
    /// `cargo test --release writing_log::tests::speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        let mut b = Book::default();
        let words: Vec<String> = (0..4000).map(|i| format!("word{}", i % 700)).collect();
        let chapter = words.join(" ");
        let ids: Vec<_> = (0..30).map(|i| b.add_child(None, &format!("Ch {i}")).unwrap()).collect();
        for id in &ids {
            b.find_mut(*id).unwrap().body = chapter.clone();
        }
        let base = Baseline::new(&b);
        b.find_mut(ids[3]).unwrap().body.push_str(" one more sentence here");
        let t = std::time::Instant::now();
        for _ in 0..100 {
            assert_eq!(base.changes(&b), (4, 0));
        }
        println!("120,000 words, one chapter edited: {:?} per comparison", t.elapsed() / 100);
    }

    #[test]
    fn diff_counts_added_removed_and_replaced_words() {
        assert_eq!(diff("", "one two three"), (3, 0));
        assert_eq!(diff("one two three", "one three"), (0, 1));
        assert_eq!(diff("the cat sat", "the dog sat"), (1, 1));
        assert_eq!(diff("a b c", "c b a"), (0, 0));
        assert_eq!(diff("to to", "to"), (0, 1));
    }

    #[test]
    fn logs_a_day_only_when_something_changed() {
        let (mut b, id) = book_with("It was a dark night.");
        let mut t = Tracker::new(&b, day(4));
        assert!(!t.update(&mut b, day(4)));
        assert!(b.goals.log.is_empty());
        b.find_mut(id).unwrap().body = "It was a dark and stormy night.".into();
        assert!(t.update(&mut b, day(4)));
        assert_eq!(b.goals.log, vec![LogDay { date: "2026-12-04".into(), added: 2, removed: 0 }]);
        // Undoing the change brings the day back to nothing written.
        b.find_mut(id).unwrap().body = "It was a dark night.".into();
        t.update(&mut b, day(4));
        assert_eq!((b.goals.log[0].added, b.goals.log[0].removed), (0, 0));
    }

    #[test]
    fn new_and_deleted_sections_count() {
        let (mut b, id) = book_with("one two");
        let mut t = Tracker::new(&b, day(4));
        let other = b.add_child(None, "Two").unwrap();
        b.find_mut(other).unwrap().body = "three four five".into();
        b.remove(id);
        t.update(&mut b, day(4));
        assert_eq!((b.goals.log[0].added, b.goals.log[0].removed), (3, 2));
    }

    #[test]
    fn a_new_day_starts_a_new_entry_and_reopening_continues_today() {
        let (mut b, id) = book_with("one");
        let mut t = Tracker::new(&b, day(3));
        b.find_mut(id).unwrap().body = "one two".into();
        t.update(&mut b, day(4)); // midnight passed: the edit belongs to the 3rd
        b.find_mut(id).unwrap().body = "one two three".into();
        t.update(&mut b, day(4));
        let dates: Vec<_> = b.goals.log.iter().map(|d| (d.date.as_str(), d.added)).collect();
        assert_eq!(dates, vec![("2026-12-03", 1), ("2026-12-04", 1)]);
        // Opening the book again later the same day adds to today's entry.
        let mut t = Tracker::new(&b, day(4));
        b.find_mut(id).unwrap().body = "one two three four".into();
        t.update(&mut b, day(4));
        assert_eq!(b.goals.log[1].added, 2);
    }
}
