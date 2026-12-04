//! Audio-script export for ElevenLabs.
//!
//! Each section's body is split into narration and quoted dialogue. Every
//! quoted paragraph is attributed to a character: a name next to a speech verb
//! ("said Mara") counts first, then a lone character named in the paragraph
//! ("Mara frowned."), then the speaker before the last one in a run of
//! dialogue. Guesses from that last rule, and lines nobody could be found
//! for, are flagged so the reviewer can check them in the text script.
//!
//! Audio text can differ from the printed book: book-wide rules (see
//! [`apply_rules`]) rewrite automatically spoken text, a section can override
//! its spoken title and add a lead-in/lead-out, and any paragraph can carry a
//! hand-written audio version. Attribution always runs on the printed text.
//!
//! The output is a readable script plus Text to Dialogue request bodies
//! (`{"model_id", "inputs": [{"text", "voice_id"}]}`), each kept under
//! [`MAX_REQUEST_CHARS`].

use crate::model::{
    AudioEdit, AudioRule, Book, Character, Node, NodeId, NodeKind, Speaker, VoiceMode,
};
use crate::search::{Query, find_in_text};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

/// ElevenLabs' recommended ceiling for the text of one dialogue request.
pub const MAX_REQUEST_CHARS: usize = 2000;

/// Placeholder written when no narrator voice is set, so the JSON stays valid
/// and the gap is easy to find.
pub const NARRATOR_PLACEHOLDER: &str = "NARRATOR_VOICE_ID";

const SPEECH_VERBS: &[&str] = &[
    "said", "says", "say", "asked", "asks", "replied", "replies", "answered", "answers",
    "whispered", "whispers", "shouted", "shouts", "yelled", "yells", "muttered", "mutters",
    "murmured", "murmurs", "called", "calls", "cried", "cries", "snapped", "snaps", "growled",
    "growls", "added", "adds", "continued", "continues", "demanded", "demands", "exclaimed",
    "hissed", "hisses", "laughed", "laughs", "sighed", "sighs", "began", "begins", "told",
    "tells", "insisted", "insists", "admitted", "admits", "agreed", "agrees", "protested",
    "repeated", "warned", "warns", "breathed", "barked", "roared", "mumbled", "mumbles",
    "stammered", "pleaded", "offered", "offers", "explained", "explains", "spat", "grumbled",
    "grunted", "chuckled", "teased", "interrupted", "corrected", "announced", "declared",
];

/// How many words either side of a name a speech verb may sit.
const VERB_WINDOW: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confidence {
    /// Name beside a speech verb, or the only character named in the paragraph.
    Named,
    /// Inferred from the back-and-forth of the conversation.
    Guessed,
    /// No speaker found; voiced by the narrator.
    Unknown,
    /// Chosen by hand in the Audio view (`None` speaker = the narrator).
    Manual,
}

impl Confidence {
    /// Lines a reviewer should check.
    pub fn flagged(self) -> bool {
        matches!(self, Confidence::Guessed | Confidence::Unknown)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Heading(String),
    Narration {
        text: String,
        /// The trimmed source paragraph (empty for section lead-in/out).
        paragraph: String,
        /// Text written by hand for the audio: rules are not applied.
        rewritten: bool,
    },
    Dialogue {
        speaker: Option<NodeId>,
        text: String,
        confidence: Confidence,
        /// The trimmed source paragraph: the key for hand-set speakers.
        paragraph: String,
        rewritten: bool,
    },
}

impl Line {
    pub fn paragraph(&self) -> Option<&str> {
        match self {
            Line::Heading(_) => None,
            Line::Narration { paragraph, .. } | Line::Dialogue { paragraph, .. } => Some(paragraph),
        }
    }
}

/// Where a paragraph's audio version stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditState {
    /// Used for the audio. `aligned` is false when its dialogue didn't line
    /// up with the printed paragraph's, so the narrator reads all of it.
    Active { spoken: String, aligned: bool },
    /// Written for an earlier version (`was`) of this paragraph. Not used
    /// until it is kept, edited or discarded.
    Stale { spoken: String, was: String },
}

#[derive(Clone, Debug)]
pub struct Section {
    pub id: NodeId,
    /// Automatic title, e.g. "Chapter 3. Market Street"; also names files.
    pub title: String,
    /// What is actually said for the title.
    pub spoken_title: String,
    /// The spoken title was written by hand (rules are not applied).
    pub title_custom: bool,
    /// Narrator lead-in and lead-out, written by hand.
    pub before: String,
    pub after: String,
    pub lines: Vec<Line>,
    /// Audio versions by printed paragraph.
    pub edits: BTreeMap<String, EditState>,
    /// Audio versions whose paragraph is gone.
    pub orphans: Vec<AudioEdit>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Turn {
    pub text: String,
    pub voice_id: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DialogueSettings {
    pub stability: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Request {
    pub model_id: String,
    pub inputs: Vec<Turn>,
    pub settings: DialogueSettings,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub sections: usize,
    pub dialogue: usize,
    pub guessed: usize,
    pub unknown: usize,
}

/// Remove inline formatting markers; headings keep their text.
pub fn plain(line: &str) -> String {
    let line = line.trim_start_matches('#').trim_start();
    line.replace("**", "").replace("__", "").replace('*', "")
}

/// Byte ranges of quoted passages, including the quote marks. Handles curly
/// quotes and straight double quotes. An unclosed quote runs to the end of the
/// paragraph, matching the convention for multi-paragraph speeches.
fn quote_ranges(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    for (i, c) in text.char_indices() {
        match (c, open) {
            ('\u{201C}', None) | ('"', None) => open = Some(i),
            ('\u{201D}', Some(s)) | ('"', Some(s)) => {
                out.push(s..i + c.len_utf8());
                open = None;
            }
            _ => {}
        }
    }
    if let Some(s) = open {
        out.push(s..text.len());
    }
    out
}

/// Split a paragraph into alternating (is_quote, text) pieces, trimmed and
/// non-empty.
fn split_quotes(text: &str) -> Vec<(bool, String)> {
    split_on(text, quote_ranges(text))
}

/// Like `quote_ranges`, but only curly quotes count, so straight quotes typed
/// for emphasis ("my") stay inside the text.
fn curly_quote_ranges(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    for (i, c) in text.char_indices() {
        match (c, open) {
            ('\u{201C}', None) => open = Some(i),
            ('\u{201D}', Some(s)) => {
                out.push(s..i + c.len_utf8());
                open = None;
            }
            _ => {}
        }
    }
    if let Some(s) = open {
        out.push(s..text.len());
    }
    out
}

fn split_on(text: &str, ranges: Vec<Range<usize>>) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut push = |quote: bool, s: &str| {
        let s = s.trim();
        if !s.is_empty() {
            out.push((quote, s.to_string()));
        }
    };
    for r in ranges {
        push(false, &text[at..r.start]);
        push(true, &text[r.clone()]);
        at = r.end;
    }
    push(false, &text[at..]);
    out
}

/// Every name or alias of `c`, longest first so "Dan Dan" beats "Dan".
fn terms_longest_first(c: &Character) -> Vec<String> {
    let mut t = c.terms();
    t.sort_by_key(|s| std::cmp::Reverse(s.chars().count()));
    t
}

/// Characters named in `text`, as (character, byte range), in text order with
/// overlapping hits resolved to the longest.
fn named_in(text: &str, cast: &[(NodeId, Vec<String>)]) -> Vec<(NodeId, Range<usize>)> {
    let mut hits: Vec<(NodeId, Range<usize>)> = Vec::new();
    for (id, terms) in cast {
        for t in terms {
            let q = Query { needle: t.clone(), case_sensitive: true, whole_word: true };
            for r in find_in_text(text, &q) {
                hits.push((*id, r));
            }
        }
    }
    hits.sort_by_key(|(_, r)| (r.start, std::cmp::Reverse(r.end)));
    let mut out: Vec<(NodeId, Range<usize>)> = Vec::new();
    for h in hits {
        if out.last().is_none_or(|(_, r)| h.1.start >= r.end) {
            out.push(h);
        }
    }
    out
}

fn words(s: &str) -> impl DoubleEndedIterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

fn verb_near(text: &str, r: &Range<usize>) -> bool {
    let before: Vec<String> = words(&text[..r.start]).rev().take(VERB_WINDOW).collect();
    let after: Vec<String> = words(&text[r.end..]).take(VERB_WINDOW).collect();
    before.iter().chain(&after).any(|w| SPEECH_VERBS.contains(&w.as_str()))
}

/// Who speaks in a paragraph, judged from its narration (the text outside
/// the quotes).
fn attribute(narration: &str, cast: &[(NodeId, Vec<String>)]) -> Option<NodeId> {
    let named = named_in(narration, cast);
    if let Some((id, _)) = named.iter().find(|(_, r)| verb_near(narration, r)) {
        return Some(*id);
    }
    let mut ids: Vec<NodeId> = named.iter().map(|(id, _)| *id).collect();
    ids.sort_unstable();
    ids.dedup();
    (ids.len() == 1).then(|| ids[0])
}

/// Split an audio version into pieces whose quoted parts line up one-to-one
/// with the printed paragraph's `quotes` quoted parts. Tries every quote
/// mark first, then curly quotes only (straight quotes used for emphasis).
fn align(spoken: &str, quotes: usize) -> Option<Vec<(bool, String)>> {
    let count = |p: &[(bool, String)]| p.iter().filter(|(q, _)| *q).count();
    let all = split_quotes(spoken);
    if count(&all) == quotes {
        return Some(all);
    }
    let curly = split_on(spoken, curly_quote_ranges(spoken));
    (count(&curly) == quotes).then_some(curly)
}

/// Word-overlap (Dice) similarity of two paragraphs, 0.0 to 1.0.
fn similarity(a: &str, b: &str) -> f32 {
    let mut counts: HashMap<String, i32> = HashMap::new();
    let (mut na, mut nb, mut common) = (0, 0, 0);
    for w in words(a) {
        *counts.entry(w).or_default() += 1;
        na += 1;
    }
    for w in words(b) {
        nb += 1;
        if let Some(c) = counts.get_mut(&w).filter(|c| **c > 0) {
            *c -= 1;
            common += 1;
        }
    }
    if na + nb == 0 {
        0.0
    } else {
        2.0 * common as f32 / (na + nb) as f32
    }
}

/// How similar a changed paragraph must be to keep its audio version (stale).
const REANCHOR_SIMILARITY: f32 = 0.6;

fn is_text_paragraph(trimmed: &str) -> bool {
    !trimmed.is_empty() && !trimmed.starts_with('#') && !matches!(trimmed, "***" | "* * *")
}

/// Match audio versions to the paragraphs of `body`: exact matches are
/// active; the rest attach, as stale, to the most similar paragraph that has
/// none, or are returned as orphans.
pub fn resolve_edits(
    body: &str,
    edits: &[AudioEdit],
) -> (BTreeMap<String, EditState>, Vec<AudioEdit>) {
    let paras: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|t| is_text_paragraph(t))
        .collect();
    let mut map = BTreeMap::new();
    let mut unmatched = Vec::new();
    for e in edits {
        if paras.contains(&e.printed.as_str()) && !map.contains_key(&e.printed) {
            map.insert(
                e.printed.clone(),
                EditState::Active {
                    spoken: e.spoken.clone(),
                    aligned: true,
                },
            );
        } else {
            unmatched.push(e);
        }
    }
    let mut orphans = Vec::new();
    for e in unmatched {
        let best = paras
            .iter()
            .filter(|p| !map.contains_key(**p))
            .map(|p| (*p, similarity(&e.printed, p)))
            .filter(|(_, s)| *s >= REANCHOR_SIMILARITY)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((p, _)) => {
                map.insert(
                    p.to_string(),
                    EditState::Stale {
                        spoken: e.spoken.clone(),
                        was: e.printed.clone(),
                    },
                );
            }
            None => orphans.push(e.clone()),
        }
    }
    (map, orphans)
}

/// Break one section body into script lines. Active audio versions in
/// `edits` replace their paragraph's text; their `aligned` flag is updated.
fn section_lines(
    body: &str,
    cast: &[(NodeId, Vec<String>)],
    fixed: &BTreeMap<String, Speaker>,
    edits: &mut BTreeMap<String, EditState>,
) -> Vec<Line> {
    let mut lines = Vec::new();
    // The last two distinct speakers of the current conversation, latest last.
    let mut recent: Vec<NodeId> = Vec::new();
    for raw in body.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if crate::format::is_scene_break(trimmed) {
            recent.clear();
            continue;
        }
        if trimmed.starts_with('#') {
            lines.push(Line::Heading(plain(trimmed)));
            continue;
        }
        let text = plain(trimmed);
        let pieces = split_quotes(&text);
        let spoken = match edits.get_mut(trimmed) {
            Some(EditState::Active { spoken, aligned }) => {
                Some((spoken.trim().to_string(), aligned))
            }
            _ => None,
        };
        let paragraph = trimmed.to_string();
        let quotes = pieces.iter().filter(|(q, _)| *q).count();
        if quotes == 0 {
            let (text, rewritten) = match spoken {
                Some((s, _)) => (s, true),
                None => (text, false),
            };
            lines.push(Line::Narration {
                text,
                paragraph,
                rewritten,
            });
            continue;
        }
        let narration: String =
            pieces.iter().filter(|(q, _)| !q).map(|(_, s)| s.as_str()).collect::<Vec<_>>().join(" ");
        let manual = fixed.get(trimmed).map(|sp| match sp {
            Speaker::Character(id) if cast.iter().any(|(c, _)| c == id) => Some(*id),
            _ => None,
        });
        let (speaker, confidence) = match (manual, attribute(&narration, cast)) {
            (Some(sp), _) => (sp, Confidence::Manual),
            (None, Some(id)) => (Some(id), Confidence::Named),
            (None, None) if recent.len() == 2 => (Some(recent[0]), Confidence::Guessed),
            (None, None) => (None, Confidence::Unknown),
        };
        if let Some(id) = speaker {
            recent.retain(|&r| r != id);
            recent.push(id);
            if recent.len() > 2 {
                recent.remove(0);
            }
        }
        let (pieces, rewritten) = match spoken {
            None => (pieces, false),
            Some((s, aligned)) => match align(&s, quotes) {
                Some(p) => (p, true),
                None => {
                    // The dialogue can't be matched up: the narrator reads it all.
                    *aligned = false;
                    lines.push(Line::Narration {
                        text: s,
                        paragraph,
                        rewritten: true,
                    });
                    continue;
                }
            },
        };
        for (quote, s) in pieces {
            lines.push(if quote {
                Line::Dialogue {
                    speaker,
                    text: s,
                    confidence,
                    paragraph: paragraph.clone(),
                    rewritten,
                }
            } else {
                Line::Narration {
                    text: s,
                    paragraph: paragraph.clone(),
                    rewritten,
                }
            });
        }
    }
    lines
}

/// Parse the whole book into sections in reading order. Parts become a
/// spoken heading; empty sections are skipped.
pub fn build(book: &Book) -> Vec<Section> {
    let cast = cast(book);
    let numbers = book.chapter_numbers();
    let mut out = Vec::new();
    for (id, _, _) in book.flatten() {
        let Some(n) = book.find(id) else { continue };
        let sec = section_of(n, &cast, &numbers);
        if sec.lines.is_empty() && n.kind() != NodeKind::Part {
            continue;
        }
        out.push(sec);
    }
    out
}

/// The script for one section, empty or not.
pub fn section(book: &Book, id: NodeId) -> Option<Section> {
    Some(section_of(book.find(id)?, &cast(book), &book.chapter_numbers()))
}

fn cast(book: &Book) -> Vec<(NodeId, Vec<String>)> {
    book.characters.iter().map(|c| (c.id, terms_longest_first(c))).collect()
}

fn section_of(
    n: &Node,
    cast: &[(NodeId, Vec<String>)],
    numbers: &std::collections::HashMap<NodeId, String>,
) -> Section {
    let title = match numbers.get(&n.id) {
        Some(num) if n.kind() == NodeKind::Chapter => format!("Chapter {num}. {}", n.title),
        _ => n.title.clone(),
    };
    let sp = &n.audio_section;
    let custom = sp.title.trim();
    // Notes are the writer's own and are never read aloud.
    let body = crate::format::strip_notes(&n.body);
    let (mut edits, orphans) = resolve_edits(&body, &n.audio_edits);
    let lines = section_lines(&body, cast, &n.audio_speakers, &mut edits);
    Section {
        id: n.id,
        spoken_title: if custom.is_empty() {
            title.clone()
        } else {
            custom.to_string()
        },
        title_custom: !custom.is_empty(),
        title,
        before: sp.before.trim().to_string(),
        after: sp.after.trim().to_string(),
        lines,
        edits,
        orphans,
    }
}

pub fn stats(sections: &[Section]) -> Stats {
    let mut s = Stats { sections: sections.len(), ..Stats::default() };
    for l in sections.iter().flat_map(|s| &s.lines) {
        if let Line::Dialogue { confidence, .. } = l {
            s.dialogue += 1;
            match confidence {
                Confidence::Guessed => s.guessed += 1,
                Confidence::Unknown => s.unknown += 1,
                Confidence::Named | Confidence::Manual => {}
            }
        }
    }
    s
}

fn character(book: &Book, id: Option<NodeId>) -> Option<&Character> {
    id.and_then(|id| book.characters.iter().find(|c| c.id == id))
}

fn narrator_voice(book: &Book) -> String {
    let v = book.audio.narrator_voice_id.trim();
    if v.is_empty() { NARRATOR_PLACEHOLDER.into() } else { v.into() }
}

/// Apply the book's pronunciation and emphasis rules to `text`, in order.
pub fn apply_rules(text: &str, rules: &[AudioRule]) -> String {
    let mut out = text.to_string();
    for r in rules {
        if r.find.trim().is_empty() {
            continue;
        }
        let q = Query {
            needle: r.find.trim().to_string(),
            case_sensitive: r.case_sensitive,
            whole_word: r.whole_word,
        };
        let hits = find_in_text(&out, &q);
        for range in hits.into_iter().rev() {
            out.replace_range(range, &r.say);
        }
    }
    out
}

/// The voice and text actually sent for one line.
fn turn(book: &Book, line: &Line) -> Turn {
    let narrator = narrator_voice(book);
    let rules = &book.audio.rules;
    match line {
        Line::Heading(t) => Turn {
            text: apply_rules(t, rules),
            voice_id: narrator,
        },
        Line::Narration {
            text, rewritten, ..
        } => {
            let text = if *rewritten {
                text.clone()
            } else {
                apply_rules(text, rules)
            };
            Turn {
                text,
                voice_id: narrator,
            }
        }
        Line::Dialogue {
            speaker,
            text,
            rewritten,
            ..
        } => {
            let text = &if *rewritten {
                text.clone()
            } else {
                apply_rules(text, rules)
            };
            let c = character(book, *speaker);
            let own_voice = c
                .map(|c| c.voice_id.trim())
                .filter(|v| book.audio.mode == VoiceMode::Cast && !v.is_empty());
            let direction = c.map(|c| c.voice_direction.trim()).unwrap_or("");
            // A character with their own voice doesn't need a direction to tell
            // them apart, but keep it if given: it still shapes delivery.
            let text = if direction.is_empty() { text.clone() } else { format!("[{direction}] {text}") };
            Turn { text, voice_id: own_voice.map_or(narrator, String::from) }
        }
    }
}

/// Split text longer than `max` at sentence ends (or spaces, as a fallback).
fn split_long(text: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while rest.chars().count() > max {
        let limit = rest.char_indices().nth(max).map_or(rest.len(), |(i, _)| i);
        let head = &rest[..limit];
        let cut = head
            .rmatch_indices(['.', '!', '?'])
            .map(|(i, m)| i + m.len())
            .find(|&i| i > limit / 2)
            .or_else(|| head.rfind(' '))
            .unwrap_or(limit);
        out.push(rest[..cut].trim().to_string());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

/// Text to Dialogue request bodies for one section: the lead-in, the spoken
/// title, every line and the lead-out, with adjacent turns in the same voice
/// merged and each request kept within `MAX_REQUEST_CHARS`.
pub fn requests(book: &Book, section: &Section) -> Vec<Request> {
    let mut turns: Vec<Turn> = Vec::new();
    let by_hand = |t: &str| Line::Narration {
        text: t.to_string(),
        paragraph: String::new(),
        rewritten: true,
    };
    let title = if section.title_custom {
        by_hand(&section.spoken_title)
    } else {
        Line::Heading(section.spoken_title.clone())
    };
    let before = (!section.before.is_empty()).then(|| by_hand(&section.before));
    let after = (!section.after.is_empty()).then(|| by_hand(&section.after));
    for line in before
        .iter()
        .chain(std::iter::once(&title))
        .chain(&section.lines)
        .chain(after.iter())
    {
        let t = turn(book, line);
        for piece in split_long(&t.text, MAX_REQUEST_CHARS) {
            match turns.last_mut() {
                Some(prev)
                    if prev.voice_id == t.voice_id
                        && prev.text.chars().count() + 1 + piece.chars().count() <= MAX_REQUEST_CHARS =>
                {
                    prev.text.push(' ');
                    prev.text.push_str(&piece);
                }
                _ => turns.push(Turn { text: piece, voice_id: t.voice_id.clone() }),
            }
        }
    }
    let mut out: Vec<Request> = Vec::new();
    let mut size = 0;
    for t in turns {
        let n = t.text.chars().count();
        if out.is_empty() || size + n > MAX_REQUEST_CHARS {
            out.push(Request {
                model_id: book.audio.model_id.clone(),
                inputs: Vec::new(),
                settings: DialogueSettings { stability: book.audio.stability.value() },
            });
            size = 0;
        }
        size += n;
        out.last_mut().unwrap().inputs.push(t);
    }
    out
}

/// Characters ElevenLabs will bill for these requests (roughly one credit
/// each on most plans).
pub fn char_count(reqs: &[Request]) -> usize {
    reqs.iter().flat_map(|r| &r.inputs).map(|t| t.text.chars().count()).sum()
}

/// A stable fingerprint (FNV-1a over the JSON) of everything sent to
/// ElevenLabs, so generated audio can be marked out of date.
pub fn fingerprint(reqs: &[Request]) -> String {
    let json = serde_json::to_string(reqs).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in json.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Why these requests can't be sent yet, if anything.
pub fn missing_voice(reqs: &[Request]) -> bool {
    reqs.iter().flat_map(|r| &r.inputs).any(|t| t.voice_id.trim().is_empty() || t.voice_id == NARRATOR_PLACEHOLDER)
}

/// File name for a section's audio, e.g. "003 chapter-3-market-street.mp3".
pub fn audio_file_name(index: usize, title: &str) -> String {
    format!("{:03} {}.mp3", index + 1, slug(title))
}

/// A readable script for review, e.g. `MARA [gravelly]: "Storm's coming."`.
/// Guessed speakers are marked `(?)`; unattributed lines read `??`.
pub fn script(book: &Book, sections: &[Section]) -> String {
    let mut out = format!("{}\n", book.title);
    let s = stats(sections);
    out.push_str(&format!(
        "Audio script: {} sections, {} dialogue lines, {} guessed (?), {} unattributed (??)\n",
        s.sections, s.dialogue, s.guessed, s.unknown
    ));
    for sec in sections {
        out.push_str(&format!("\n== {} ==\n\n", sec.title));
        if !sec.before.is_empty() {
            out.push_str(&format!("NARRATOR (before): {}\n", sec.before));
        }
        if sec.title_custom {
            out.push_str(&format!("NARRATOR (title): {}\n", sec.spoken_title));
        }
        for l in &sec.lines {
            match l {
                Line::Heading(t) => out.push_str(&format!("NARRATOR (heading): {t}\n")),
                Line::Narration { text: t, .. } => out.push_str(&format!("NARRATOR: {t}\n")),
                Line::Dialogue {
                    speaker,
                    text,
                    confidence,
                    ..
                } => {
                    let c = character(book, *speaker);
                    let none = if *confidence == Confidence::Manual { "NARRATOR" } else { "??" };
                    let mut who = c.map_or(none.to_string(), |c| c.name.to_uppercase());
                    if *confidence == Confidence::Guessed {
                        who.push_str(" (?)");
                    }
                    if let Some(d) = c.map(|c| c.voice_direction.trim()).filter(|d| !d.is_empty()) {
                        who.push_str(&format!(" [{d}]"));
                    }
                    out.push_str(&format!("{who}: {text}\n"));
                }
            }
        }
        if !sec.after.is_empty() {
            out.push_str(&format!("NARRATOR (after): {}\n", sec.after));
        }
    }
    out
}

/// A file-name-safe slug of at most 40 characters.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.chars().count() >= 40 {
            break;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Write `script.txt` and one JSON request file per chunk into `dir`.
/// Returns the stats and the number of JSON files written.
pub fn export(book: &Book, dir: &std::path::Path) -> std::io::Result<(Stats, usize)> {
    let sections = build(book);
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("script.txt"), script(book, &sections))?;
    let mut files = 0;
    for (i, sec) in sections.iter().enumerate() {
        let reqs = requests(book, sec);
        for (j, r) in reqs.iter().enumerate() {
            let name = format!("{:03}-{}-{:02}.json", i + 1, slug(&sec.title), j + 1);
            let json = serde_json::to_string_pretty(r).map_err(std::io::Error::other)?;
            std::fs::write(dir.join(name), json)?;
            files += 1;
        }
    }
    Ok((stats(&sections), files))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AudioEdit, AudioRule, Book};

    fn book(body: &str) -> (Book, NodeId, NodeId) {
        let mut b = Book::default();
        b.roots.clear();
        let ch = b.add_child(None, "Market Street").unwrap();
        b.find_mut(ch).unwrap().body = body.into();
        let mara = b.add_character("Mara");
        let tom = b.add_character("Tom Reed");
        b.find_character_mut(tom).unwrap().aliases = "Tom, the old man".into();
        (b, mara, tom)
    }

    fn dialogue(sec: &Section) -> Vec<(Option<NodeId>, Confidence, String)> {
        sec.lines
            .iter()
            .filter_map(|l| match l {
                Line::Dialogue { speaker, text, confidence, .. } => Some((*speaker, *confidence, text.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn attributes_by_verb_beat_and_alternation() {
        let (b, mara, tom) = book(
            "\u{201C}Storm's coming,\u{201D} said the old man.\n\
             Mara looked at the sky. \u{201C}How long?\u{201D}\n\
             \u{201C}An hour. Maybe less.\u{201D}\n\
             \u{201C}Then we run.\u{201D}\n\
             #\n\
             \u{201C}Who's there?\u{201D}",
        );
        let secs = build(&b);
        let d = dialogue(&secs[0]);
        use Confidence::*;
        assert_eq!(d[0].0, Some(tom));
        assert_eq!(d[0].1, Named);
        assert_eq!((d[1].0, d[1].1), (Some(mara), Named));
        assert_eq!((d[2].0, d[2].1), (Some(tom), Guessed));
        assert_eq!((d[3].0, d[3].1), (Some(mara), Guessed));
        // A scene break ends the conversation.
        assert_eq!((d[4].0, d[4].1), (None, Unknown));
        assert_eq!(stats(&secs), Stats { sections: 1, dialogue: 5, guessed: 2, unknown: 1 });
    }

    #[test]
    fn verb_beats_beat_other_mentions() {
        let (b, mara, _) = book("\"Tom, stop,\" Mara whispered, grabbing Tom by the arm.");
        let d = dialogue(&build(&b)[0]);
        assert_eq!(d[0].0, Some(mara));
        assert_eq!(d[0].2, "\"Tom, stop,\"");
    }

    #[test]
    fn longest_alias_wins() {
        let (b, _, tom) = book("\u{201C}Run,\u{201D} said Tom Reed.");
        assert_eq!(dialogue(&build(&b)[0])[0].0, Some(tom));
    }

    #[test]
    fn narrator_mode_uses_tags_and_one_voice() {
        let (mut b, mara, _) = book("\u{201C}Hello,\u{201D} Mara said. She smiled.");
        b.audio.narrator_voice_id = "NARR".into();
        let c = b.find_character_mut(mara).unwrap();
        c.voice_direction = "bright, young".into();
        c.voice_id = "MARA".into();
        let secs = build(&b);
        let r = requests(&b, &secs[0]);
        assert_eq!(r.len(), 1);
        let texts: Vec<_> = r[0].inputs.iter().map(|t| (t.voice_id.as_str(), t.text.as_str())).collect();
        assert_eq!(
            texts,
            [("NARR", "Chapter 1. Market Street [bright, young] \u{201C}Hello,\u{201D} Mara said. She smiled.")]
        );

        b.audio.mode = VoiceMode::Cast;
        let r = requests(&b, &secs[0]);
        let voices: Vec<_> = r[0].inputs.iter().map(|t| t.voice_id.as_str()).collect();
        assert_eq!(voices, ["NARR", "MARA", "NARR"]);
        assert_eq!(r[0].model_id, "eleven_v4");
        assert_eq!(r[0].settings.stability, 0.5);

        b.audio.stability = crate::model::Stability::Creative;
        let json = serde_json::to_value(&requests(&b, &secs[0])[0]).unwrap();
        assert_eq!(json["settings"]["stability"], 0.0);
    }

    #[test]
    fn missing_narrator_voice_uses_placeholder() {
        let (b, _, _) = book("It was dark.");
        let r = requests(&b, &build(&b)[0]);
        assert_eq!(r[0].inputs[0].voice_id, NARRATOR_PLACEHOLDER);
    }

    #[test]
    fn requests_stay_under_limit() {
        let para = "The rain kept falling on the roofs of the city. ".repeat(30);
        let body = vec![para; 6].join("\n");
        let (b, _, _) = book(&body);
        let r = requests(&b, &build(&b)[0]);
        assert!(r.len() > 1);
        for req in &r {
            let n: usize = req.inputs.iter().map(|t| t.text.chars().count()).sum();
            assert!(n <= MAX_REQUEST_CHARS, "{n}");
        }
        let all: String = r.iter().flat_map(|q| &q.inputs).map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
        assert_eq!(all.matches("rain").count(), 180);
    }

    #[test]
    fn strips_formatting_and_skips_empty_sections() {
        let (mut b, _, _) = book("She was *very* **tired**.");
        b.add_child(None, "Empty");
        let secs = build(&b);
        assert_eq!(secs.len(), 1);
        assert_eq!(
            secs[0].lines,
            [Line::Narration {
                text: "She was very tired.".into(),
                paragraph: "She was *very* **tired**.".into(),
                rewritten: false
            }]
        );
    }

    #[test]
    fn script_marks_uncertain_lines() {
        let (mut b, mara, _) = book("\u{201C}A,\u{201D} said Mara.\n\u{201C}B,\u{201D} said Tom.\n\u{201C}C.\u{201D}\n\u{201C}D?\u{201D} she asked.");
        b.find_character_mut(mara).unwrap().voice_direction = "tired".into();
        let s = script(&b, &build(&b));
        assert!(s.contains("MARA [tired]: \u{201C}A,\u{201D}"));
        assert!(s.contains("TOM REED: \u{201C}B,\u{201D}"));
        assert!(s.contains("MARA (?) [tired]: \u{201C}C.\u{201D}"));
        assert!(s.contains("TOM REED (?): \u{201C}D?\u{201D}"));
    }

    #[test]
    fn hand_set_speakers_override_and_steer_the_conversation() {
        let (mut b, mara, tom) = book("\u{201C}A,\u{201D} she said.\n\u{201C}B.\u{201D}\n\u{201C}C.\u{201D}");
        let id = b.roots[0].id;
        let n = b.find_mut(id).unwrap();
        n.audio_speakers.insert("\u{201C}A,\u{201D} she said.".into(), Speaker::Character(mara));
        n.audio_speakers.insert("\u{201C}B.\u{201D}".into(), Speaker::Character(tom));
        let d = dialogue(&section(&b, id).unwrap());
        use Confidence::*;
        assert_eq!((d[0].0, d[0].1), (Some(mara), Manual));
        assert_eq!((d[1].0, d[1].1), (Some(tom), Manual));
        // The fixes feed the back-and-forth guess for the next line.
        assert_eq!((d[2].0, d[2].1), (Some(mara), Guessed));

        // Narrator override, and a deleted character falls back to narrator.
        let n = b.find_mut(id).unwrap();
        n.audio_speakers.insert("\u{201C}C.\u{201D}".into(), Speaker::Narrator);
        n.audio_speakers.insert("\u{201C}B.\u{201D}".into(), Speaker::Character(999));
        let sec = section(&b, id).unwrap();
        let d = dialogue(&sec);
        assert_eq!((d[1].0, d[1].1), (None, Manual));
        assert_eq!((d[2].0, d[2].1), (None, Manual));
        assert!(script(&b, &[sec]).contains("NARRATOR: \u{201C}C.\u{201D}"));
    }

    #[test]
    fn editing_a_paragraph_drops_its_fix() {
        let (mut b, mara, _) = book("\u{201C}Hi.\u{201D}\nShe left.");
        let id = b.roots[0].id;
        let n = b.find_mut(id).unwrap();
        n.audio_speakers.insert("\u{201C}Hi.\u{201D}".into(), Speaker::Character(mara));
        n.prune_audio_speakers();
        assert_eq!(n.audio_speakers.len(), 1);
        n.body = "\u{201C}Hello.\u{201D}\nShe left.".into();
        n.prune_audio_speakers();
        assert!(n.audio_speakers.is_empty());
    }

    #[test]
    fn fingerprint_tracks_text_voice_and_settings() {
        let (mut b, mara, _) = book("\u{201C}Hi,\u{201D} said Mara.");
        b.audio.narrator_voice_id = "N".into();
        let id = b.roots[0].id;
        let fp = |b: &Book| fingerprint(&requests(b, &section(b, id).unwrap()));
        let first = fp(&b);
        assert_eq!(first, fp(&b));
        b.find_character_mut(mara).unwrap().voice_direction = "warm".into();
        let second = fp(&b);
        assert_ne!(first, second);
        b.audio.stability = crate::model::Stability::Robust;
        assert_ne!(second, fp(&b));
        let r = requests(&b, &section(&b, id).unwrap());
        assert!(!missing_voice(&r));
        assert_eq!(char_count(&r), r[0].inputs.iter().map(|t| t.text.chars().count()).sum::<usize>());
        b.audio.narrator_voice_id.clear();
        assert!(missing_voice(&requests(&b, &section(&b, id).unwrap())));
    }

    fn texts(b: &Book) -> Vec<(String, String)> {
        let id = b.roots[0].id;
        requests(b, &section(b, id).unwrap())
            .iter()
            .flat_map(|r| &r.inputs)
            .map(|t| (t.voice_id.clone(), t.text.clone()))
            .collect()
    }

    fn edit(b: &mut Book, printed: &str, spoken: &str) {
        let id = b.roots[0].id;
        b.find_mut(id).unwrap().audio_edits.push(AudioEdit {
            printed: printed.into(),
            spoken: spoken.into(),
        });
    }

    #[test]
    fn rules_respect_whole_word_and_case_and_skip_rewrites() {
        let (mut b, _, _) = book("Siobhan met siobhan at the Siobhanry.\nSiobhan left.");
        b.audio.narrator_voice_id = "N".into();
        b.audio.rules.push(AudioRule {
            find: "Siobhan".into(),
            say: "shi-VAWN".into(),
            ..AudioRule::default()
        });
        let t = &texts(&b)[0].1;
        assert!(t.contains("shi-VAWN met shi-VAWN at the Siobhanry."), "{t}");
        b.audio.rules[0].case_sensitive = true;
        b.audio.rules[0].whole_word = false;
        let t = &texts(&b)[0].1;
        assert!(t.contains("shi-VAWN met siobhan at the shi-VAWNry."), "{t}");
        // A hand-written audio version is read exactly as written.
        edit(&mut b, "Siobhan left.", "Siobhan [sighs] left.");
        assert!(texts(&b)[0].1.ends_with("Siobhan [sighs] left."));
        // Rules apply to the automatic title too.
        b.audio.rules.push(AudioRule {
            find: "Market".into(),
            say: "MAR-ket".into(),
            ..AudioRule::default()
        });
        assert!(texts(&b)[0].1.starts_with("Chapter 1. MAR-ket Street"));
    }

    #[test]
    fn section_title_before_and_after_are_spoken_as_written() {
        let (mut b, _, _) = book("It was dark.");
        b.audio.narrator_voice_id = "N".into();
        b.audio.rules.push(AudioRule {
            find: "Twelve".into(),
            say: "XII".into(),
            ..AudioRule::default()
        });
        let id = b.roots[0].id;
        let sp = &mut b.find_mut(id).unwrap().audio_section;
        sp.title = "Chapter Twelve. The Crossing.".into();
        sp.before = "[long pause]".into();
        sp.after = "[pause]".into();
        assert_eq!(
            texts(&b),
            [(
                "N".to_string(),
                "[long pause] Chapter Twelve. The Crossing. It was dark. [pause]".to_string()
            )]
        );
        let sec = section(&b, id).unwrap();
        // Display title and file names stay automatic.
        assert_eq!(sec.title, "Chapter 1. Market Street");
        assert_eq!(
            audio_file_name(0, &sec.title),
            "001 chapter-1-market-street.mp3"
        );
        let s = script(&b, &[sec]);
        assert!(
            s.contains("NARRATOR (before): [long pause]")
                && s.contains("NARRATOR (after): [pause]")
        );
    }

    #[test]
    fn rewrite_with_matching_quotes_keeps_speakers() {
        let p = "\u{201C}Run,\u{201D} said Mara. \u{201C}Now.\u{201D}";
        let (mut b, mara, _) = book(p);
        b.audio.narrator_voice_id = "N".into();
        b.audio.mode = VoiceMode::Cast;
        b.find_character_mut(mara).unwrap().voice_id = "M".into();
        edit(
            &mut b,
            p,
            "\u{201C}[shouting] Run!\u{201D} said Mara... \u{201C}NOW.\u{201D}",
        );
        let sec = section(&b, b.roots[0].id).unwrap();
        let d = dialogue(&sec);
        assert_eq!(d.len(), 2);
        assert!(d.iter().all(|(sp, _, _)| *sp == Some(mara)));
        assert_eq!(d[0].2, "\u{201C}[shouting] Run!\u{201D}");
        assert_eq!(
            sec.edits[p],
            EditState::Active {
                spoken: "\u{201C}[shouting] Run!\u{201D} said Mara... \u{201C}NOW.\u{201D}".into(),
                aligned: true
            }
        );
        let voices: Vec<_> = texts(&b).into_iter().map(|(v, _)| v).collect();
        assert_eq!(voices, ["N", "M", "N", "M"]);
    }

    #[test]
    fn straight_emphasis_quotes_fall_back_to_curly_quotes() {
        let p = "\u{201C}That's my horse,\u{201D} said Mara.";
        let (mut b, mara, _) = book(p);
        edit(&mut b, p, "\u{201C}That's \"my\" horse,\u{201D} said Mara.");
        let sec = section(&b, b.roots[0].id).unwrap();
        let d = dialogue(&sec);
        assert_eq!(
            d,
            [(
                Some(mara),
                Confidence::Named,
                "\u{201C}That's \"my\" horse,\u{201D}".to_string()
            )]
        );
        assert!(matches!(
            sec.edits[p],
            EditState::Active { aligned: true, .. }
        ));
        // Emphasis in a narration paragraph is just narration.
        let (mut b, _, _) = book("It was mine.");
        edit(&mut b, "It was mine.", "It was \"mine\".");
        let sec = section(&b, b.roots[0].id).unwrap();
        assert_eq!(
            sec.lines,
            [Line::Narration {
                text: "It was \"mine\".".into(),
                paragraph: "It was mine.".into(),
                rewritten: true
            }]
        );
    }

    #[test]
    fn mismatched_dialogue_goes_to_the_narrator() {
        let p = "\u{201C}Run,\u{201D} said Mara. \u{201C}Now.\u{201D}";
        let (mut b, mara, _) = book(p);
        b.audio.narrator_voice_id = "N".into();
        b.audio.mode = VoiceMode::Cast;
        b.find_character_mut(mara).unwrap().voice_id = "M".into();
        edit(&mut b, p, "\u{201C}Run, now!\u{201D} said Mara.");
        let sec = section(&b, b.roots[0].id).unwrap();
        assert!(matches!(
            sec.edits[p],
            EditState::Active { aligned: false, .. }
        ));
        assert!(dialogue(&sec).is_empty());
        assert!(texts(&b).iter().all(|(v, _)| v == "N"));
    }

    #[test]
    fn small_edits_leave_a_stale_audio_version_that_is_not_used() {
        let (mut b, _, _) =
            book("The rain fell on the old roofs of the city all night.\nShe slept.");
        b.audio.narrator_voice_id = "N".into();
        edit(
            &mut b,
            "The rain fell on the old roofs of the city all night.",
            "The rain... fell. [softly] All night.",
        );
        let id = b.roots[0].id;
        b.find_mut(id).unwrap().body =
            "The rain fell on the roofs of the old city all night long.\nShe slept.".into();
        let sec = section(&b, id).unwrap();
        let now = "The rain fell on the roofs of the old city all night long.";
        assert_eq!(
            sec.edits[now],
            EditState::Stale {
                spoken: "The rain... fell. [softly] All night.".into(),
                was: "The rain fell on the old roofs of the city all night.".into()
            }
        );
        assert!(sec.orphans.is_empty());
        assert!(texts(&b)[0].1.contains(now));
        // Saving never prunes audio versions.
        b.find_mut(id).unwrap().prune_audio_speakers();
        assert_eq!(b.find(id).unwrap().audio_edits.len(), 1);
    }

    #[test]
    fn deleted_paragraphs_leave_orphans() {
        let (mut b, _, _) = book("A storm came over the hills that evening.\nShe slept.");
        edit(
            &mut b,
            "A storm came over the hills that evening.",
            "A storm [ominous] came.",
        );
        let id = b.roots[0].id;
        b.find_mut(id).unwrap().body = "She slept.".into();
        let sec = section(&b, id).unwrap();
        assert!(sec.edits.is_empty());
        assert_eq!(sec.orphans.len(), 1);
        assert_eq!(sec.orphans[0].spoken, "A storm [ominous] came.");
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Chapter 3. Market Street!"), "chapter-3-market-street");
    }
}
