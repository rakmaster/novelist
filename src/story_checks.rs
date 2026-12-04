//! Story checks: places where the manuscript disagrees with the story bible.
//! Everything here compares the text with names and facts the writer has
//! entered, on this machine. The checks are deliberately conservative, and
//! every finding can be dismissed.
//!
//! - **Name variants:** a capitalised word one or two letters away from a
//!   character's or Background entry's name ("Sanco" for "Sancho").
//! - **Fact mismatches:** a colour fact ("eyes: grey") contradicted by a
//!   colour before the same word ("her blue eyes"), or an age fact ("age:
//!   50") contradicted by "forty years old", in a paragraph that names that
//!   one character or entry and no other.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use crate::format;
use crate::model::{Book, Fact, NodeId};
use crate::search::Match;
use crate::spell::{self, SpellChecker};

#[derive(Clone, Debug, PartialEq)]
pub enum Finding {
    /// `word` looks like a misspelling of `name`, one of `entity`'s names.
    Variant { word: String, entity: NodeId, name: String, places: Vec<Match> },
    /// The text near `entity` says `found` where the fact says `fact.value`.
    Fact { entity: NodeId, fact: Fact, found: String, places: Vec<Match> },
}

impl Finding {
    /// A stable key, saved in the book when the writer dismisses it.
    pub fn key(&self) -> String {
        match self {
            Finding::Variant { word, entity, .. } => format!("variant:{entity}:{word}"),
            Finding::Fact { entity, fact, found, .. } => {
                format!("fact:{entity}:{}:{}", fact.key.trim().to_lowercase(), found.to_lowercase())
            }
        }
    }

    pub fn places(&self) -> &[Match] {
        match self {
            Finding::Variant { places, .. } | Finding::Fact { places, .. } => places,
        }
    }
}

/// Every finding in the book that hasn't been dismissed, name variants
/// first. `mentions` is each character's and entry's mentions in the text,
/// as the Characters and Background views already find them.
pub fn check(book: &Book, spell: Option<&SpellChecker>, mentions: &HashMap<NodeId, Vec<Match>>) -> Vec<Finding> {
    let dismissed: HashSet<&str> = book.dismissed_checks.iter().map(String::as_str).collect();
    let mut out = variants(book, spell);
    out.extend(fact_mismatches(book, mentions));
    out.retain(|f| !dismissed.contains(f.key().as_str()));
    out
}

// ---------- name variants ----------

/// Strip a possessive: "Sancho's" -> "Sancho".
fn stem(word: &str) -> &str {
    word.strip_suffix("'s").or_else(|| word.strip_suffix("\u{2019}s")).unwrap_or(word)
}

fn starts_upper(w: &str) -> bool {
    w.chars().next().is_some_and(char::is_uppercase)
}

/// How far a word may be from a name and still count as a variant.
fn max_distance(len: usize) -> usize {
    if len >= 7 { 2 } else { 1 }
}

fn variants(book: &Book, spell: Option<&SpellChecker>) -> Vec<Finding> {
    // Each capitalised word of every name and alias, with whose it is.
    let mut names: Vec<(String, NodeId)> = Vec::new();
    let entities = book
        .characters
        .iter()
        .map(|c| (c.id, c.terms()))
        .chain(book.world.iter().map(|e| (e.id, e.terms())));
    for (id, terms) in entities {
        for t in terms {
            for r in spell::words(&t) {
                let w = stem(&t[r]);
                if w.chars().count() >= 4 && starts_upper(w) && !names.iter().any(|(n, _)| n == w) {
                    names.push((w.to_string(), id));
                }
            }
        }
    }
    if names.is_empty() {
        return Vec::new();
    }
    let known: HashSet<&str> = names
        .iter()
        .map(|(n, _)| n.as_str())
        .chain(book.custom_words.iter().map(String::as_str))
        .collect();

    // Unique candidate words first, so each is compared with the names once.
    let mut seen: BTreeMap<String, Vec<Match>> = BTreeMap::new();
    for (id, _, _) in book.flatten() {
        let Some(n) = book.find(id) else { continue };
        let notes = format::notes(&n.body);
        for r in spell::words(&n.body) {
            let w = stem(&n.body[r.clone()]);
            if w.chars().count() < 4 || !starts_upper(w) || known.contains(w) || format::in_note(&notes, &r) {
                continue;
            }
            // ALL CAPS is emphasis, not a name.
            if w.chars().all(|c| !c.is_lowercase()) {
                continue;
            }
            seen.entry(w.to_string()).or_default().push(Match { node: id, range: r.start..r.start + w.len() });
        }
    }
    let mut out = Vec::new();
    for (word, places) in seen {
        // A real word ("Mark", "Sand") isn't a misspelt name.
        if spell.is_some_and(|s| s.is_correct(&word)) {
            continue;
        }
        let lower = word.to_lowercase();
        let first = lower.chars().next();
        let best = names
            .iter()
            .filter(|(n, _)| n.to_lowercase().chars().next() == first)
            .map(|(n, id)| (spell::edit_distance(&lower, &n.to_lowercase()), n, *id))
            .filter(|(d, n, _)| *d > 0 && *d <= max_distance(n.chars().count().min(word.chars().count())))
            .min_by_key(|(d, _, _)| *d);
        if let Some((_, name, entity)) = best {
            out.push(Finding::Variant { word, entity, name: name.clone(), places });
        }
    }
    out
}

// ---------- fact mismatches ----------

const COLOURS: &[&str] = &[
    "amber", "auburn", "black", "blond", "blonde", "blue", "brown", "chestnut", "copper", "dark", "fair", "ginger",
    "gold", "golden", "gray", "green", "grey", "hazel", "red", "russet", "silver", "violet", "white", "yellow",
];

/// One spelling per colour: "gray" is "grey", "blond" is "blonde".
fn colour(word: &str) -> Option<&'static str> {
    let w = word.to_lowercase();
    let w = match w.as_str() {
        "gray" => "grey",
        "blond" => "blonde",
        "gold" => "golden",
        other => other,
    };
    COLOURS.iter().copied().find(|c| *c == w)
}

/// Words that make a value approximate, so it can't be contradicted.
const ROUGHLY: &[&str] = &[
    "about", "almost", "around", "early", "late", "maybe", "mid", "nearly", "over", "past", "perhaps", "roughly",
    "some", "under", "young",
];

const ONES: &[&str] = &[
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
    "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];
const TENS: &[&str] = &["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];

/// "50", "fifty", "forty-nine", "forty nine" (as one or two tokens).
fn number(tokens: &[&str]) -> Option<(u32, usize)> {
    let first = tokens.first()?.to_lowercase();
    if let Ok(n) = first.parse::<u32>() {
        return Some((n, 1));
    }
    let parts: Vec<&str> = first.split('-').collect();
    let word = |w: &str| {
        ONES.iter().position(|o| *o == w).map(|i| i as u32).or_else(|| TENS.iter().position(|t| !t.is_empty() && *t == w).map(|i| i as u32 * 10))
    };
    match parts.as_slice() {
        [t, o] => Some((word(t)? + word(o)?, 1)),
        [w] => {
            let n = word(w)?;
            // "forty nine" as two tokens.
            if n >= 20 && n % 10 == 0
                && let Some(next) = tokens.get(1)
                && let Some(o) = ONES.iter().position(|o| *o == next.to_lowercase())
                && (1..10).contains(&o)
            {
                return Some((n + o as u32, 2));
            }
            Some((n, 1))
        }
        _ => None,
    }
}

/// Words of a paragraph with their byte ranges; hyphenated words stay whole.
fn tokens(text: &str) -> Vec<(Range<usize>, &str)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_alphanumeric() || c == '-' || c == '\'' || c == '\u{2019}' {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            out.push((s..i, &text[s..i]));
        }
    }
    if let Some(s) = start {
        out.push((s..text.len(), &text[s..]));
    }
    out
}

/// What a fact can be checked against, if anything.
enum Kind {
    /// Colours allowed before the key word, e.g. "eyes" -> {grey}.
    Colour { key: String, allowed: Vec<&'static str> },
    Age(u32),
}

fn kind(fact: &Fact) -> Option<Kind> {
    let key = fact.key.trim().to_lowercase();
    let value = fact.value.trim().to_lowercase();
    if key.is_empty() || value.is_empty() {
        return None;
    }
    let words: Vec<&str> = value.split(|c: char| !c.is_alphanumeric() && c != '-').filter(|w| !w.is_empty()).collect();
    if words.iter().any(|w| ROUGHLY.contains(w)) {
        return None;
    }
    if key == "age" {
        // "50" or "50 years old".
        let words: Vec<&str> = words.iter().copied().filter(|w| !matches!(*w, "years" | "year" | "old")).collect();
        return number(&words).filter(|(_, used)| *used == words.len()).map(|(n, _)| Kind::Age(n));
    }
    // "grey" or "blue-grey": every word of the value must be a colour.
    let parts: Vec<&str> = words.iter().flat_map(|w| w.split('-')).collect();
    let allowed: Vec<&'static str> = parts.iter().filter_map(|w| colour(w)).collect();
    if allowed.is_empty() || allowed.len() != parts.len() || key.contains(' ') {
        return None;
    }
    Some(Kind::Colour { key, allowed })
}

/// Does `word` name the fact's subject: "eyes" for key "eyes" or "eye".
fn is_key(word: &str, key: &str) -> bool {
    let w = word.to_lowercase();
    let k = key.trim_end_matches('s');
    w == key || w.trim_end_matches('s') == k
}

/// Contradictions of `kind` in one paragraph, as (found text, byte range).
fn contradictions(text: &str, kind: &Kind) -> Vec<(String, Range<usize>)> {
    let toks = tokens(text);
    let mut out = Vec::new();
    match kind {
        Kind::Colour { key, allowed } => {
            for (i, (r, w)) in toks.iter().enumerate() {
                if !is_key(w, key) {
                    continue;
                }
                // The colour words just before: "blue eyes", "pale blue-grey eyes".
                let before: Vec<&(Range<usize>, &str)> = toks[i.saturating_sub(2)..i].iter().collect();
                let colours: Vec<&'static str> =
                    before.iter().flat_map(|(_, b)| b.split('-')).filter_map(colour).collect();
                if colours.is_empty() || colours.iter().any(|c| allowed.contains(c)) {
                    continue;
                }
                let from = before.iter().find(|(_, b)| b.split('-').any(|p| colour(p).is_some())).map_or(r.start, |(br, _)| br.start);
                out.push((text[from..r.end].to_string(), from..r.end));
            }
        }
        Kind::Age(age) => {
            let words: Vec<&str> = toks.iter().map(|(_, w)| *w).collect();
            for i in 0..toks.len() {
                // "forty years old", "forty-year-old", "aged forty".
                let lower = words[i].to_lowercase();
                let hit = if lower == "aged" {
                    number(&words[i + 1..]).map(|(n, used)| (n, i, i + used))
                } else if let Some(stem) = lower.strip_suffix("-year-old").or_else(|| lower.strip_suffix("-years-old")) {
                    number(&[stem]).map(|(n, _)| (n, i, i))
                } else if let Some((n, used)) = number(&words[i..]) {
                    let next = words.get(i + used).map(|w| w.to_lowercase());
                    let then = words.get(i + used + 1).map(|w| w.to_lowercase());
                    let years_old = matches!(next.as_deref(), Some("years" | "year")) && then.as_deref() == Some("old");
                    years_old.then_some((n, i, i + used + 1))
                } else {
                    None
                };
                if let Some((n, a, b)) = hit
                    && n != *age
                    && n > 0
                {
                    let range = toks[a].0.start..toks[b].0.end;
                    out.push((text[range.clone()].to_string(), range));
                }
            }
        }
    }
    out
}

/// Each character's or entry's checkable facts, and whether it's a character.
type Checkable = (NodeId, Vec<(Fact, Kind)>, bool);

fn fact_mismatches(book: &Book, mentions: &HashMap<NodeId, Vec<Match>>) -> Vec<Finding> {
    let mut facts: Vec<Checkable> = Vec::new();
    for c in &book.characters {
        let k: Vec<(Fact, Kind)> = c.facts.iter().filter_map(|f| kind(f).map(|k| (f.clone(), k))).collect();
        facts.push((c.id, k, true));
    }
    for e in &book.world {
        let k: Vec<(Fact, Kind)> = e.facts.iter().filter_map(|f| kind(f).map(|k| (f.clone(), k))).collect();
        facts.push((e.id, k, false));
    }
    if facts.iter().all(|(_, k, _)| k.is_empty()) {
        return Vec::new();
    }
    let is_character: HashMap<NodeId, bool> = facts.iter().map(|(id, _, c)| (*id, *c)).collect();
    // Who is named in each paragraph: (section, paragraph start) -> ids.
    let mut named: HashMap<(NodeId, usize), Vec<NodeId>> = HashMap::new();
    let mut starts: HashMap<NodeId, Vec<usize>> = HashMap::new();
    for (id, _, _) in book.flatten() {
        if let Some(n) = book.find(id) {
            let mut v = vec![0];
            v.extend(n.body.match_indices('\n').map(|(i, _)| i + 1));
            starts.insert(id, v);
        }
    }
    for (who, ms) in mentions {
        for m in ms {
            let Some(s) = starts.get(&m.node) else { continue };
            let para = s[s.partition_point(|&p| p <= m.range.start) - 1];
            let list = named.entry((m.node, para)).or_default();
            if !list.contains(who) {
                list.push(*who);
            }
        }
    }
    let mut found: BTreeMap<String, Finding> = BTreeMap::new();
    let mut paras: Vec<(&(NodeId, usize), &Vec<NodeId>)> = named.iter().collect();
    let order: HashMap<NodeId, usize> = book.flatten().into_iter().enumerate().map(|(i, (id, _, _))| (id, i)).collect();
    paras.sort_by_key(|((node, at), _)| (order.get(node).copied().unwrap_or(usize::MAX), *at));
    for ((node, at), who) in paras {
        let Some(n) = book.find(*node) else { continue };
        let end = n.body[*at..].find('\n').map_or(n.body.len(), |p| at + p);
        let text = &n.body[*at..end];
        let notes = format::notes(text);
        // Only when the paragraph names one character (or one entry), so
        // "her blue eyes" can't belong to someone else.
        for wants_character in [true, false] {
            let subjects: Vec<NodeId> =
                who.iter().copied().filter(|w| is_character.get(w) == Some(&wants_character)).collect();
            let [subject] = subjects.as_slice() else { continue };
            let Some((_, kinds, _)) = facts.iter().find(|(id, _, _)| id == subject) else { continue };
            for (fact, kind) in kinds {
                for (said, r) in contradictions(text, kind) {
                    if format::in_note(&notes, &r) {
                        continue;
                    }
                    let place = Match { node: *node, range: at + r.start..at + r.end };
                    let f = Finding::Fact { entity: *subject, fact: fact.clone(), found: said.clone(), places: vec![] };
                    match found.entry(f.key()).or_insert(f) {
                        Finding::Fact { places, .. } => places.push(place),
                        Finding::Variant { .. } => {}
                    }
                }
            }
        }
    }
    found.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(text: &str) -> (Book, NodeId, NodeId) {
        let mut b = Book::default();
        let s = b.roots[0].id;
        b.find_mut(s).unwrap().body = text.into();
        let sancho = b.add_character("Sancho Panza");
        b.find_character_mut(sancho).unwrap().aliases = "Sancho".into();
        (b, s, sancho)
    }

    fn mentions(b: &Book) -> HashMap<NodeId, Vec<Match>> {
        b.characters
            .iter()
            .map(|c| (c.id, crate::search::mentions(b, &c.terms())))
            .chain(b.world.iter().map(|e| (e.id, crate::search::mentions(b, &e.terms()))))
            .collect()
    }

    #[test]
    fn near_misses_of_names_are_variants() {
        let (b, s, sancho) = book("Sanco rode on. Sancho's donkey. Panza nodded. Sanchoo laughed. SANCO! Pansa. Mark it.");
        let got = variants(&b, None);
        let words: Vec<&str> = got
            .iter()
            .map(|f| match f {
                Finding::Variant { word, entity, .. } => {
                    assert_eq!(*entity, sancho);
                    word.as_str()
                }
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(words, vec!["Pansa", "Sanchoo", "Sanco"]);
        assert_eq!(got[2].places(), &[Match { node: s, range: 0..5 }]);
    }

    #[test]
    fn notes_and_dismissals_are_skipped() {
        let (mut b, _, _) = book("Sanco rode. [[Sanco?]]");
        assert_eq!(variants(&b, None)[0].places().len(), 1);
        let key = variants(&b, None)[0].key();
        b.dismissed_checks.push(key);
        assert!(check(&b, None, &mentions(&b)).is_empty());
    }

    #[test]
    fn colour_facts_are_checked_where_only_that_character_is_named() {
        let (mut b, s, sancho) = book(
            "Sancho blinked his blue eyes.\nDon Quixote looked at Sancho with his brown eyes.\nSancho's grey eyes. Sancho's eyes were pale gray-green eyes.",
        );
        b.add_character("Don Quixote");
        b.find_character_mut(sancho).unwrap().facts.push(Fact { key: "eyes".into(), value: "grey".into() });
        let got = fact_mismatches(&b, &mentions(&b));
        assert_eq!(got.len(), 1, "{got:?}");
        match &got[0] {
            Finding::Fact { entity, found, places, .. } => {
                assert_eq!(*entity, sancho);
                assert_eq!(found, "blue eyes");
                assert_eq!(&b.find(s).unwrap().body[places[0].range.clone()], "blue eyes");
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn ages_are_checked_unless_the_fact_is_approximate() {
        let (mut b, _, sancho) = book("Sancho was forty years old.\nSancho, aged fifty, sat.\nSancho, a forty-nine-year-old man.");
        b.find_character_mut(sancho).unwrap().facts.push(Fact { key: "age".into(), value: "50".into() });
        let found: Vec<String> = fact_mismatches(&b, &mentions(&b))
            .into_iter()
            .map(|f| match f {
                Finding::Fact { found, .. } => found,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(found, vec!["forty years old".to_string(), "forty-nine-year-old".to_string()]);
        b.find_character_mut(sancho).unwrap().facts[0].value = "nearly fifty".into();
        assert!(fact_mismatches(&b, &mentions(&b)).is_empty());
    }

    #[test]
    fn numbers_in_words() {
        assert_eq!(number(&["forty-nine"]), Some((49, 1)));
        assert_eq!(number(&["forty", "nine"]), Some((49, 2)));
        assert_eq!(number(&["12"]), Some((12, 1)));
        assert_eq!(number(&["fifty"]), Some((50, 1)));
        assert_eq!(number(&["fish"]), None);
    }

    /// A long book: 30 chapters of 4,000 words, three characters with facts.
    /// `cargo test --release story_checks::tests::speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        let mut b = Book::default();
        let sentence = "Mara looked out at the grey sea while Sancho counted the coins and Tomas slept. ";
        let chapter = sentence.repeat(4000 / 15) + "[[check this]] Sanco waited.";
        for i in 0..30 {
            let id = b.add_child(None, &format!("Ch {i}")).unwrap();
            b.find_mut(id).unwrap().body = chapter.clone();
        }
        for name in ["Mara", "Sancho", "Tomas"] {
            let id = b.add_character(name);
            b.find_character_mut(id).unwrap().facts.push(Fact { key: "eyes".into(), value: "grey".into() });
        }
        let spell = SpellChecker::new(&[]);
        let t = std::time::Instant::now();
        let m = mentions(&b);
        let found_mentions = t.elapsed();
        let t = std::time::Instant::now();
        let found = check(&b, Some(&spell), &m);
        println!(
            "120,000 words: mentions {found_mentions:?}, story checks {:?} ({} findings)",
            t.elapsed(),
            found.len()
        );
        let t = std::time::Instant::now();
        for (id, _, _) in b.flatten() {
            let _ = format::notes(&b.find(id).unwrap().body);
        }
        println!("notes in every section: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let _ = b.total_word_count();
        println!("word count without notes: {:?}", t.elapsed());
    }
}
