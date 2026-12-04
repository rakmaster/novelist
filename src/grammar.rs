//! Offline grammar checking with Harper (harper-core). Nothing leaves the
//! machine: Harper's rules and dictionary are compiled into the app.
//!
//! Harper takes about 70 µs a word, too slow to run while the editor lays out
//! text every frame. So paragraphs are checked on a worker thread and the
//! results cached by the paragraph's text; the editor shows what's cached and
//! asks for the rest, and the worker repaints when it has answers.
//!
//! Harper's rules are written for all kinds of prose. Fiction trips some of
//! them constantly (dialogue, style advice, names), so those are switched off
//! and only the rest are shown. Character and place names are exempt.

use harper_core::linting::{Lint, LintGroup, LintKind, Suggestion};
use harper_core::parsers::{Markdown, MarkdownOptions};
use harper_core::spell::FstDictionary;
use harper_core::{Dialect, Document};
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Rules that are wrong too often on fiction, or that give style advice
/// rather than catching mistakes. Chosen by running Harper over a novel.
const OFF: &[&str] = &[
    "SpellCheck", // Wordmill has its own spellchecker, which knows the book's names
    "AvoidCurses",
    "CompoundNouns",
    "CondenseAllThe",
    "DisjointPrefixes",
    "DiscourseMarkers",
    "Everyone", // "slay every one" (each one) is right more often than not
    "FindOut",
    "Gonna",
    "LetsConfusion",
    "LitotesDirectPositive",
    "LongSentences",
    "MassNouns",
    "MissingPreposition",
    "MultipleFrequencyAdverbs",
    "NoFrenchSpaces",
    "OnFloor",
    "OxfordComma",
    "PronounVerbAgreement",
    "QuiteQuiet",
    "SentenceCapitalization", // dialogue tags ("he said") follow a closing quote in lower case
    "SplitWords",
    "UseEllipsisCharacter",
];

/// Kinds of lint that are suggestions about style, not mistakes. Characters
/// speak informally and authors choose their words on purpose.
fn is_style(kind: LintKind) -> bool {
    matches!(
        kind,
        LintKind::Enhancement | LintKind::Style | LintKind::Readability | LintKind::Regionalism | LintKind::Nonstandard
    )
}

/// A grammar problem in a paragraph.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    /// Byte range in the paragraph.
    pub range: Range<usize>,
    /// Harper's name for the rule, e.g. `RepeatedWords`.
    pub rule: String,
    pub message: String,
    /// Fixes: a menu label and the text that replaces `range`.
    pub fixes: Vec<(String, String)>,
}

/// An issue found in a section's text: its byte range in the whole text.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub range: Range<usize>,
    pub issue: Arc<Issue>,
}

impl Found {
    /// Identifies this issue for "Ignore": the rule and the flagged text.
    pub fn key(&self, text: &str) -> (String, String) {
        (self.issue.rule.clone(), text[self.range.clone()].to_string())
    }
}

/// `RepeatedWords` -> `Repeated words`.
pub fn rule_title(rule: &str) -> String {
    let mut out = String::new();
    for (i, c) in rule.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn char_to_byte(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map_or(s.len(), |(b, _)| b)
}

fn issues_from(text: &str, rule: String, lint: Lint) -> Option<Issue> {
    if is_style(lint.lint_kind) {
        return None;
    }
    let range = char_to_byte(text, lint.span.start)..char_to_byte(text, lint.span.end);
    let flagged = &text[range.clone()];
    // This rule catches "HIs" and "WIthout", but also flags ordinary lower-case
    // words that share a spelling with a name ("marshall", "lumiere").
    if rule == "OrthographicConsistency" && !flagged.chars().skip(1).any(char::is_uppercase) {
        return None;
    }
    let quoted = |w: &str| if w.trim().is_empty() { "one space".to_string() } else { format!("“{}”", w.trim()) };
    let mut fixes: Vec<(String, String)> = lint
        .suggestions
        .iter()
        .map(|s| match s {
            Suggestion::ReplaceWith(w) => {
                let w: String = w.iter().collect();
                (format!("Change to {}", quoted(&w)), w)
            }
            Suggestion::InsertAfter(w) => {
                let w: String = w.iter().collect();
                (format!("Add {}", quoted(&w)), format!("{flagged}{w}"))
            }
            Suggestion::Remove => (format!("Remove {}", quoted(flagged)), String::new()),
        })
        .collect();
    fixes.dedup_by(|a, b| a.0 == b.0);
    Some(Issue { range, rule, message: lint.message, fixes })
}

/// The rules Wordmill runs.
fn linter() -> LintGroup {
    let mut group = LintGroup::new_curated(FstDictionary::curated(), Dialect::American);
    for rule in OFF {
        group.config.set_rule_enabled(*rule, false);
    }
    group
}

/// Check one paragraph.
fn check(group: &mut LintGroup, parser: &Markdown, text: &str) -> Vec<Issue> {
    let doc = Document::new_curated(text, parser);
    let mut out: Vec<Issue> = group
        .organized_lints(&doc)
        .into_iter()
        .flat_map(|(rule, lints)| lints.into_iter().map(move |l| (rule.clone(), l)))
        .filter_map(|(rule, l)| issues_from(text, rule, l))
        .collect();
    out.sort_by_key(|i| (i.range.start, i.range.end));
    out
}

fn hash(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// Paragraphs of `text` and their byte offsets, skipping blank lines.
fn paragraphs(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = 0;
    text.split('\n').filter_map(move |line| {
        let at = start;
        start += line.len() + 1;
        (!line.trim().is_empty()).then_some((at, line))
    })
}

/// A paragraph's key and the issues found in it.
type Checked = (u64, Vec<Issue>);

const CACHE_LIMIT: usize = 50_000;

pub struct GrammarChecker {
    repaint: Option<eframe::egui::Context>,
    jobs: RefCell<Option<Sender<(u64, String)>>>,
    results: RefCell<Option<Receiver<Checked>>>,
    cache: RefCell<HashMap<u64, Arc<Vec<Arc<Issue>>>>>,
    pending: RefCell<HashSet<u64>>,
    /// Words of character and place names. An issue whose flagged words are
    /// all names (like "Dan Dan" as a repeated word) is not shown.
    names: HashSet<String>,
    /// Rules the author has turned off.
    off: HashSet<String>,
    /// Issues ignored for this session: (rule, flagged text).
    ignored: HashSet<(String, String)>,
}

impl GrammarChecker {
    /// `repaint` is asked to redraw when results arrive.
    pub fn new(repaint: Option<eframe::egui::Context>) -> Self {
        Self {
            repaint,
            jobs: RefCell::new(None),
            results: RefCell::new(None),
            cache: RefCell::default(),
            pending: RefCell::default(),
            names: HashSet::new(),
            off: HashSet::new(),
            ignored: HashSet::new(),
        }
    }

    pub fn set_names(&mut self, words: impl IntoIterator<Item = String>) {
        self.names = words.into_iter().map(|w| w.replace('\u{2019}', "'")).collect();
    }

    pub fn set_off_rules(&mut self, rules: &[String]) {
        self.off = rules.iter().cloned().collect();
    }

    pub fn ignore(&mut self, key: (String, String)) {
        self.ignored.insert(key);
    }

    /// Start the worker on first use, so books that never show text with
    /// grammar checking on don't pay for loading Harper.
    fn send(&self, key: u64, text: &str) {
        let mut jobs = self.jobs.borrow_mut();
        let tx = jobs.get_or_insert_with(|| {
            let (tx, rx) = channel::<(u64, String)>();
            let (done_tx, done_rx) = channel();
            *self.results.borrow_mut() = Some(done_rx);
            let repaint = self.repaint.clone();
            std::thread::Builder::new()
                .name("grammar".into())
                .spawn(move || {
                    let mut group = linter();
                    let parser = Markdown::new(MarkdownOptions::default());
                    while let Ok(first) = rx.recv() {
                        // Newest first: that's the paragraph being typed.
                        let mut batch = vec![first];
                        batch.extend(rx.try_iter());
                        for (key, text) in batch.into_iter().rev() {
                            if done_tx.send((key, check(&mut group, &parser, &text))).is_err() {
                                return;
                            }
                            if let Some(ctx) = &repaint {
                                ctx.request_repaint();
                            }
                        }
                    }
                })
                .expect("start the grammar thread");
            tx
        });
        let _ = tx.send((key, text.to_string()));
    }

    fn collect(&self) {
        if let Some(rx) = self.results.borrow().as_ref() {
            let mut cache = self.cache.borrow_mut();
            let mut pending = self.pending.borrow_mut();
            for (key, issues) in rx.try_iter() {
                pending.remove(&key);
                cache.insert(key, Arc::new(issues.into_iter().map(Arc::new).collect()));
            }
        }
    }

    fn shown(&self, text: &str, found: &Found) -> bool {
        let flagged = &text[found.range.clone()];
        let words = crate::spell::words(flagged);
        let all_names = !words.is_empty()
            && words.iter().all(|r| self.names.contains(&flagged[r.clone()].replace('\u{2019}', "'")));
        !all_names && !self.off.contains(&found.issue.rule) && !self.ignored.contains(&found.key(text))
    }

    /// Issues in `text` that have been checked so far. Paragraphs not yet
    /// checked are sent to the worker and show up on a later frame.
    pub fn issues(&self, text: &str) -> Vec<Found> {
        let mut out = self.all_issues(text);
        // Notes are the writer's shorthand and aren't checked.
        let notes = crate::format::notes(text);
        if !notes.is_empty() {
            out.retain(|f| !crate::format::in_note(&notes, &f.range));
        }
        out
    }

    fn all_issues(&self, text: &str) -> Vec<Found> {
        self.collect();
        let mut out = Vec::new();
        for (at, para) in paragraphs(text) {
            let key = hash(para);
            let cached = self.cache.borrow().get(&key).cloned();
            match cached {
                Some(issues) => out.extend(
                    issues
                        .iter()
                        .map(|i| Found { range: at + i.range.start..at + i.range.end, issue: i.clone() })
                        .filter(|f| self.shown(text, f)),
                ),
                None => {
                    if self.pending.borrow_mut().insert(key) {
                        if self.cache.borrow().len() > CACHE_LIMIT {
                            self.cache.borrow_mut().clear();
                        }
                        self.send(key, para);
                    }
                }
            }
        }
        // Two rules sometimes flag the same words ("to to"); show one.
        out.dedup_by(|a, b| a.range == b.range);
        out
    }

    /// Check `text` and wait for every paragraph's answer. For tests and
    /// screenshots.
    #[cfg(test)]
    pub fn issues_blocking(&self, text: &str) -> Vec<Found> {
        loop {
            let out = self.issues(text);
            if self.pending.borrow().is_empty() {
                return out;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flagged(gc: &GrammarChecker, text: &str) -> Vec<(String, String)> {
        gc.issues_blocking(text).iter().map(|f| f.key(text)).map(|(r, t)| (t, r)).collect()
    }

    #[test]
    fn finds_mistakes_and_offers_fixes() {
        let gc = GrammarChecker::new(None);
        let text = "He walked to to the door.\n\nShe said it was a apple.";
        let found = gc.issues_blocking(text);
        let rules: Vec<&str> = found.iter().map(|f| f.issue.rule.as_str()).collect();
        assert!(rules.contains(&"RepeatedWords"), "{found:#?}");
        let article = found.iter().find(|f| &text[f.range.clone()] == "a").expect("a apple");
        assert!(article.issue.fixes.iter().any(|(_, w)| w == "an"), "{article:#?}");
        assert!(found.iter().all(|f| f.range.end <= text.len()));
    }

    #[test]
    fn names_are_exempt() {
        let mut gc = GrammarChecker::new(None);
        let text = "Dan Dan said nothing.";
        assert!(!flagged(&gc, text).is_empty());
        gc.set_names(["Dan".to_string()]);
        assert!(flagged(&gc, text).is_empty());
    }

    #[test]
    fn rules_can_be_turned_off_and_issues_ignored() {
        let mut gc = GrammarChecker::new(None);
        let text = "It was a apple. He went to to the shop. She went to to the inn.";
        assert_eq!(flagged(&gc, text).len(), 3, "{:?}", flagged(&gc, text));
        let article = gc.issues_blocking(text)[0].clone();
        assert_eq!(&text[article.range.clone()], "a");
        gc.ignore(article.key(text));
        assert_eq!(flagged(&gc, text).len(), 2);
        gc.set_off_rules(&["RepeatedWords".to_string()]);
        assert_eq!(flagged(&gc, text).len(), 2, "another rule also flags “to to”");
        gc.set_off_rules(&["RepeatedWords".to_string(), "ToTo".to_string()]);
        assert!(flagged(&gc, text).is_empty());
    }

    #[test]
    fn names_written_in_lower_case_are_not_flagged() {
        let gc = GrammarChecker::new(None);
        assert_eq!(flagged(&gc, "They would marshall their troops."), Vec::<(String, String)>::new());
        assert_eq!(flagged(&gc, "WIthout a word, she left.").len(), 1);
    }

    #[test]
    fn whitespace_fixes_have_readable_labels() {
        let gc = GrammarChecker::new(None);
        let found = gc.issues_blocking("Four months  since then.");
        assert_eq!(found[0].issue.fixes[0], ("Change to one space".to_string(), " ".to_string()));
    }

    #[test]
    fn style_advice_and_fiction_false_alarms_are_off() {
        let gc = GrammarChecker::new(None);
        let text = "He wasn’t very good looking. All of the men ran. He strode past. “It’s gonna be tight,” he said.";
        assert_eq!(flagged(&gc, text), Vec::<(String, String)>::new());
    }

    #[test]
    fn offsets_are_bytes_in_the_whole_text() {
        let gc = GrammarChecker::new(None);
        let text = "“Café,” she said.\nIt was a apple.";
        let found = gc.issues_blocking(text);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(&text[found[0].range.clone()], "a");
    }

    #[test]
    fn rule_titles() {
        assert_eq!(rule_title("RepeatedWords"), "Repeated words");
        assert_eq!(rule_title("AnA"), "An a");
    }

    /// What Wordmill's grammar checking flags in a real book:
    /// WORDMILL_EVAL_BOOK=path cargo test --release grammar::tests::survey -- --ignored --nocapture
    #[test]
    #[ignore]
    fn survey() {
        let path = std::env::var("WORDMILL_EVAL_BOOK").expect("set WORDMILL_EVAL_BOOK");
        let (book, _) = crate::model::parse_book(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut gc = GrammarChecker::new(None);
        let mut names = Vec::new();
        for (_, terms) in
            book.characters.iter().map(|c| (c.id, c.terms())).chain(book.world.iter().map(|e| (e.id, e.terms())))
        {
            for t in terms {
                names.extend(crate::spell::words(&t).into_iter().map(|r| t[r].to_string()));
            }
        }
        gc.set_names(names);
        let t = std::time::Instant::now();
        let mut lines = Vec::new();
        for (id, _, _) in book.flatten() {
            let body = &book.find(id).unwrap().body;
            for f in gc.issues_blocking(body) {
                let s = body.floor_char_boundary(f.range.start.saturating_sub(40));
                let e = body.ceil_char_boundary((f.range.end + 40).min(body.len()));
                lines.push(format!(
                    "{:22} [{}] {:?} | {}",
                    f.issue.rule,
                    &body[f.range.clone()],
                    f.issue.fixes.iter().map(|f| &f.0).collect::<Vec<_>>(),
                    body[s..e].replace('\n', " / ")
                ));
            }
        }
        println!("{} issues in {:?}", lines.len(), t.elapsed());
        lines.sort();
        for l in lines {
            println!("{l}");
        }
    }
}
