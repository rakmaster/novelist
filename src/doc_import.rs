//! Shared by the word-processor imports (Word, OpenDocument): each reader
//! turns its file into a list of paragraphs, and this module turns those
//! into a new book. Headings become parts and chapters, the text between
//! them becomes each section's body, and bold, italic, underlining, lists
//! and scene breaks are kept.
//!
//! Headings come from paragraph styles. A document without heading styles
//! falls back to paragraphs that read like headings: "Chapter 3", "Part Two:
//! The Inn", "Prologue". Manuscripts exported by Wordmill come back as they
//! went out.

use std::io::Read;

use quick_xml::events::BytesStart;

use crate::model::{Book, NodeId, NodeKind};

/// The new book and what went into it, for the status message.
pub struct Imported {
    pub book: Book,
    pub parts: usize,
    pub chapters: usize,
    /// Text before the first heading was kept in a section of its own.
    pub front_matter: bool,
}

pub fn part<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let mut file = zip.by_name(name).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

/// A tag or attribute name without its namespace prefix.
pub fn local(name: &str) -> &[u8] {
    name.rsplit(':').next().unwrap_or(name).as_bytes()
}

pub fn attr(e: &BytesStart, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| local(a.key.into_inner()) == key.as_bytes())
        .and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok().map(|v| v.into_owned()))
}

pub fn entity(r: &quick_xml::events::BytesRef) -> String {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return c.to_string();
    }
    match r.xml10_content().as_ref() {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        _ => "",
    }
    .to_string()
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Format {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// What a paragraph is, from its style.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Text,
    /// The document's title (Word's Title style); used as the book title.
    Title,
    /// Not part of the story: a subtitle, or Wordmill's own title page.
    Skip,
    /// Wordmill's "CHAPTER 3" line over a chapter title.
    ChapterLabel,
    SceneBreak,
}

/// One paragraph as a reader found it.
#[derive(Default)]
pub struct Para {
    pub role: Role,
    /// The heading level its style gives (1 = top), if any.
    pub heading: Option<u8>,
    /// `Some(ordered)` for a list paragraph.
    pub list: Option<bool>,
    pub runs: Vec<(String, Format)>,
}

impl Para {
    pub fn plain(&self) -> String {
        self.runs.iter().map(|(t, _)| t.as_str()).collect::<String>().trim().to_string()
    }
}

enum Item {
    Heading {
        level: u8,
        text: String,
    },
    /// Wordmill's "CHAPTER 3" line over a chapter title.
    Label(String),
    Break,
    Line(String),
}

/// Section titles that are front or back matter rather than chapters.
fn is_matter(text: &str) -> bool {
    let t = text.trim().trim_end_matches(['.', ':']).to_lowercase();
    matches!(
        t.as_str(),
        "prologue"
            | "epilogue"
            | "prelude"
            | "interlude"
            | "foreword"
            | "preface"
            | "introduction"
            | "afterword"
            | "acknowledgments"
            | "acknowledgements"
            | "dedication"
            | "about the author"
            | "author's note"
            | "author\u{2019}s note"
            | "glossary"
            | "appendix"
            | "coda"
    )
}

fn starts_with_word(text: &str, words: &[&str]) -> bool {
    let lower = text.trim().to_lowercase();
    let mut it = lower.split_whitespace();
    let first = it.next().unwrap_or("");
    words.contains(&first.trim_end_matches([':', '.'])) && it.next().is_some()
}

fn is_part_title(text: &str) -> bool {
    starts_with_word(text, &["part", "book"])
}

fn is_chapter_title(text: &str) -> bool {
    starts_with_word(text, &["chapter"])
}

fn is_scene_break(text: &str) -> bool {
    crate::format::is_scene_break(text)
        || matches!(text.trim(), "*" | "* * * *" | "****" | "~" | "\u{2042}" | "§" | "* *")
}

/// A paragraph's text in Wordmill's inline format: `**bold**`, `*italic*`,
/// `__underline__`. Spaces stay outside the markers so they still pair up.
fn markup(runs: &[(String, Format)]) -> String {
    // Merge neighbours with the same format first.
    let mut merged: Vec<(String, Format)> = Vec::new();
    for (text, f) in runs {
        match merged.last_mut() {
            Some((t, g)) if g == f => t.push_str(text),
            _ => merged.push((text.clone(), *f)),
        }
    }
    let mut out = String::new();
    for (text, f) in &merged {
        let trimmed = text.trim();
        if trimmed.is_empty() || *f == Format::default() {
            out.push_str(text);
            continue;
        }
        let lead = &text[..text.len() - text.trim_start().len()];
        let tail = &text[text.trim_end().len()..];
        let (mut open, mut close) = (String::new(), String::new());
        if f.underline {
            open.push_str("__");
        }
        if f.bold {
            open.push_str("**");
        }
        if f.italic {
            open.push('*');
        }
        close.extend(open.chars().rev());
        out.push_str(lead);
        out.push_str(&open);
        out.push_str(trimmed);
        out.push_str(&close);
        out.push_str(tail);
    }
    out.replace(['\t', '\n'], " ").trim().to_string()
}

/// Sort paragraphs into headings, scene breaks and lines of text. Returns
/// the items and the first title paragraph, if any.
fn classify(paras: Vec<Para>) -> (Vec<Item>, Option<String>) {
    // Without heading styles, paragraphs that read like headings stand in.
    let any_styled = paras.iter().any(|p| p.heading.is_some() && !p.plain().is_empty());
    let guessed = |plain: &str| {
        if plain.split_whitespace().count() > 12 || plain.len() > 100 {
            None
        } else if is_part_title(plain) {
            Some(1)
        } else if is_chapter_title(plain) || is_matter(plain) {
            Some(2)
        } else {
            None
        }
    };

    let mut items = Vec::new();
    let mut title = None;
    for p in paras {
        let plain = p.plain();
        if plain.is_empty() {
            continue;
        }
        match p.role {
            Role::Title => {
                title.get_or_insert(plain);
                continue;
            }
            Role::Skip => continue,
            Role::ChapterLabel => {
                items.push(Item::Label(plain));
                continue;
            }
            Role::SceneBreak => {
                items.push(Item::Break);
                continue;
            }
            Role::Text => {}
        }
        if is_scene_break(&plain) {
            items.push(Item::Break);
            continue;
        }
        let level = if any_styled { p.heading } else { guessed(&plain) };
        if let Some(level) = level {
            items.push(Item::Heading { level, text: plain });
            continue;
        }
        let mut line = markup(&p.runs);
        // Lists typed as text: "•<tab>item" or "3.<tab>item" (Wordmill's own
        // exports, and many converters).
        let raw: String = p.runs.iter().map(|(t, _)| t.as_str()).collect();
        let raw = raw.trim_start();
        let digits = raw.bytes().take_while(u8::is_ascii_digit).count();
        let typed_number = digits > 0 && raw[digits..].trim_start_matches(['.', ')']).starts_with('\t');
        if let Some(rest) = line.strip_prefix('\u{2022}').or_else(|| line.strip_prefix('\u{25E6}')) {
            line = format!("- {}", rest.trim_start());
        } else if typed_number {
            let rest = line[digits..].trim_start_matches(['.', ')']).trim_start();
            line = format!("1. {rest}");
        } else if let Some(ordered) = p.list {
            line = if ordered { format!("1. {line}") } else { format!("- {line}") };
        }
        items.push(Item::Line(line));
    }
    // A trailing "END" is the manuscript's closing mark, not story text.
    loop {
        match items.last() {
            Some(Item::Line(l)) if l.trim() == "END" => {}
            Some(Item::Break) => {}
            _ => break,
        }
        items.pop();
    }
    // Number ordered lists 1. 2. 3.
    let mut n = 0;
    for item in &mut items {
        match item {
            Item::Line(l) if l.starts_with("1. ") => {
                n += 1;
                *l = format!("{n}. {}", &l[3..]);
            }
            _ => n = 0,
        }
    }
    (items, title)
}

/// A part, chapter or other section: its kind, the index of its part in
/// the list (if any), its title and its lines of text.
struct Section {
    kind: NodeKind,
    parent: Option<usize>,
    title: String,
    lines: Vec<String>,
}

/// Build the outline. With two or more heading levels, the top one holds
/// parts when its headings have (almost) no text of their own; otherwise
/// it holds chapters. Levels below the chapters become subheadings.
fn build(mut items: Vec<Item>) -> (Vec<Section>, bool) {
    let mut levels: Vec<u8> =
        items.iter().filter_map(|i| if let Item::Heading { level, .. } = i { Some(*level) } else { None }).collect();
    levels.sort_unstable();
    levels.dedup();

    let part_mode = match (levels.first(), levels.get(1)) {
        (Some(&top), Some(_)) => {
            let mut quiet = true;
            let mut chapterish = false;
            for (i, item) in items.iter().enumerate() {
                if let Item::Heading { level, text } = item
                    && *level == top
                {
                    if is_part_title(text) {
                        continue;
                    }
                    chapterish |= is_chapter_title(text);
                    if is_matter(text) {
                        continue;
                    }
                    let lines = items[i + 1..]
                        .iter()
                        .take_while(|n| !matches!(n, Item::Heading { .. }))
                        .filter(|n| matches!(n, Item::Line(_)))
                        .count();
                    quiet &= lines <= 2;
                }
            }
            !chapterish && quiet
        }
        _ => false,
    };
    let chapter_level = if part_mode { levels[1] } else { levels.first().copied().unwrap_or(2) };

    // A chapter label stands in for a heading only where no title follows it.
    for i in 0..items.len() {
        if let Item::Label(text) = &items[i]
            && !matches!(items.get(i + 1), Some(Item::Heading { .. }))
        {
            items[i] = Item::Heading { level: chapter_level, text: text.clone() };
        }
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut part: Option<usize> = None;
    let mut front = false;
    for item in items {
        match item {
            Item::Label(_) => {}
            Item::Heading { level, text } if level <= chapter_level => {
                let (kind, parent) = if is_part_title(&text)
                    || (level < chapter_level && !is_chapter_title(&text) && !is_matter(&text))
                {
                    (NodeKind::Part, None)
                } else if is_matter(&text) {
                    // After the first chapter, a prologue-like heading is back matter.
                    let after = sections.iter().any(|s| s.kind == NodeKind::Chapter);
                    (if after { NodeKind::Back } else { NodeKind::Front }, None)
                } else if level < chapter_level {
                    (NodeKind::Chapter, None)
                } else {
                    (NodeKind::Chapter, part)
                };
                if parent.is_none() {
                    part = None;
                }
                sections.push(Section { kind, parent, title: text, lines: Vec::new() });
                if kind == NodeKind::Part {
                    part = Some(sections.len() - 1);
                }
            }
            Item::Heading { text, .. } => push_line(&mut sections, &mut front, format!("## {text}")),
            Item::Line(line) => push_line(&mut sections, &mut front, line),
            Item::Break => {
                if let Some(Section { lines, .. }) = sections.last_mut()
                    && lines.last().is_some_and(|l| l != "#")
                {
                    lines.push("#".into());
                }
            }
        }
    }
    (sections, front)
}

fn push_line(sections: &mut Vec<Section>, front: &mut bool, line: String) {
    if sections.is_empty() {
        *front = true;
        sections.push(Section {
            kind: NodeKind::Front,
            parent: None,
            title: "Front matter".into(),
            lines: Vec::new(),
        });
    }
    sections.last_mut().unwrap().lines.push(line);
}

/// Turn a document's paragraphs into a new book. `title` and `author` come
/// from the document's properties; `fallback_title` (usually the file name)
/// is used when neither they nor a title paragraph give one.
pub fn assemble(paras: Vec<Para>, title: String, author: String, fallback_title: &str) -> Imported {
    let (items, styled_title) = classify(paras);
    let title = [title, styled_title.unwrap_or_default(), fallback_title.to_string()]
        .into_iter()
        .find(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "Untitled Novel".into());
    let (mut sections, mut front) = build(items);
    // A document with no headings at all is one chapter.
    if sections.len() == 1 && front {
        sections[0].kind = NodeKind::Chapter;
        sections[0].title = "Chapter 1".into();
        front = false;
    }
    let mut book = Book::default();
    book.title = title;
    book.author = author;
    book.roots.clear();
    let mut ids: Vec<Option<NodeId>> = Vec::new();
    let (mut parts, mut chapters) = (0, 0);
    for Section { kind, parent, title, lines } in sections {
        let parent_id = parent.and_then(|i| ids.get(i).copied().flatten());
        let id = book.add_child(parent_id, &title);
        if let Some(id) = id {
            book.set_kind(id, kind);
            if let Some(n) = book.find_mut(id) {
                n.body = lines.join("\n");
            }
        }
        match kind {
            NodeKind::Part => parts += 1,
            NodeKind::Chapter => chapters += 1,
            NodeKind::Front | NodeKind::Back => {}
        }
        ids.push(id);
    }
    if book.roots.is_empty() {
        let id = book.add_child(None, "Chapter 1");
        if let Some(id) = id {
            book.set_kind(id, NodeKind::Chapter);
        }
    }
    Imported { book, parts, chapters, front_matter: front }
}

#[cfg(test)]
pub mod tests {
    use crate::model::{Book, Node, NodeKind};

    /// Each section's title, kind and depth, in order.
    pub fn outline(b: &Book) -> Vec<(String, NodeKind, usize)> {
        fn walk(nodes: &[Node], depth: usize, out: &mut Vec<(String, NodeKind, usize)>) {
            for n in nodes {
                out.push((n.title.clone(), n.kind.unwrap_or_default(), depth));
                walk(&n.children, depth + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(&b.roots, 0, &mut out);
        out
    }
}
