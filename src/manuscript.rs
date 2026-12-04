//! The book's text as headings, paragraphs and breaks, read from the outline
//! the way the Format tab lays it out. Every export (EPUB, DOCX, and later ODT
//! and PDF) starts from this, so they can't disagree about where chapters
//! begin or what a line of text means.

use crate::format;
use crate::model::{Book, BookStyle, Node, NodeId, NodeKind};

/// A stretch of text with one set of inline styles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// `first` when it opens a chapter or follows a heading or scene break.
    Paragraph { runs: Vec<Run>, first: bool },
    /// A `#` line on its own.
    SceneBreak,
    /// A `#`, `##` or `###` heading line in the text.
    Subheading(Vec<Run>),
    /// A `- ` or `1. ` line.
    ListItem { ordered: bool, runs: Vec<Run> },
    /// The title of a section nested inside a chapter, which flows on
    /// rather than starting a new page.
    SectionTitle(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpeningKind {
    Part,
    /// A numbered chapter.
    Chapter,
    /// An unnumbered section before the story, such as a Prologue.
    Front,
    /// An unnumbered section after the story, such as an Epilogue.
    Back,
}

/// A part or top-level chapter: everything that starts on a new page.
#[derive(Clone, Debug)]
pub struct Opening {
    /// The outline section it comes from.
    pub id: NodeId,
    pub kind: OpeningKind,
    /// The small line over a chapter title, such as "CHAPTER 3".
    pub label: Option<String>,
    pub title: Option<String>,
    /// How it reads in a table of contents, such as "Chapter 3: The Mills".
    pub contents_title: String,
    pub blocks: Vec<Block>,
    /// A part's chapters.
    pub children: Vec<Opening>,
}

/// The book's text, opening by opening, with headings as the Book style sets them.
pub fn openings(book: &Book) -> Vec<Opening> {
    Reader { style: book.style, numbers: book.chapter_numbers() }.openings(&book.roots)
}

struct Reader {
    style: BookStyle,
    numbers: std::collections::HashMap<NodeId, String>,
}

impl Reader {
    fn openings(&self, nodes: &[Node]) -> Vec<Opening> {
        nodes.iter().map(|n| self.opening(n)).collect()
    }

    fn opening(&self, n: &Node) -> Opening {
        if n.kind() == NodeKind::Part {
            let title = n.title.trim().to_string();
            return Opening {
                id: n.id,
                kind: OpeningKind::Part,
                label: None,
                title: Some(title.clone()),
                contents_title: title,
                blocks: blocks(&n.body),
                children: self.openings(&n.children),
            };
        }
        let number = (n.kind() == NodeKind::Chapter).then(|| self.numbers.get(&n.id).map(String::as_str)).flatten();
        let (label, title) = self.style.chapter_heading(n.title.trim(), number);
        let title = title.filter(|t| !t.is_empty());
        let contents_title = match (&label, &title) {
            (Some(l), Some(t)) => format!("{}: {t}", capitalize(l)),
            (_, Some(t)) => t.clone(),
            (Some(l), None) => capitalize(l),
            (None, None) => "Untitled".into(),
        };
        let mut body = blocks(&n.body);
        nested(&n.children, &mut body);
        let kind = match n.kind() {
            NodeKind::Front => OpeningKind::Front,
            NodeKind::Back => OpeningKind::Back,
            _ => OpeningKind::Chapter,
        };
        Opening { id: n.id, kind, label, title, contents_title, blocks: body, children: Vec::new() }
    }
}

fn nested(nodes: &[Node], out: &mut Vec<Block>) {
    for n in nodes {
        if !n.title.trim().is_empty() {
            out.push(Block::SectionTitle(n.title.trim().to_string()));
        }
        out.extend(blocks(&n.body));
        nested(&n.children, out);
    }
}

/// The blocks of one section's text.
pub fn blocks(body: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut fresh = true;
    // Inline notes never print.
    let body = format::strip_notes(body);
    for line in body.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some((ordered, text)) = list_item(t) {
            out.push(Block::ListItem { ordered, runs: runs(text) });
            fresh = false;
        } else if format::is_scene_break(t) {
            out.push(Block::SceneBreak);
            fresh = true;
        } else if let Some(text) = heading(t) {
            out.push(Block::Subheading(runs(text)));
            fresh = true;
        } else {
            out.push(Block::Paragraph { runs: runs(t), first: fresh });
            fresh = false;
        }
    }
    out
}

fn heading(line: &str) -> Option<&str> {
    let level = line.bytes().take_while(|&b| b == b'#').count();
    ((1..=3).contains(&level) && line.as_bytes().get(level) == Some(&b' ')).then(|| line[level + 1..].trim())
}

/// `- item` or `1. item`: whether it's numbered, and the item text.
fn list_item(line: &str) -> Option<(bool, &str)> {
    if let Some(rest) = line.strip_prefix("- ") {
        return Some((false, rest));
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    line[digits..].strip_prefix(". ").filter(|_| digits > 0).map(|rest| (true, rest))
}

/// One line of text split where its bold, italic and underline change.
pub fn runs(line: &str) -> Vec<Run> {
    format::spans(line)
        .into_iter()
        .filter(|(_, st)| !st.marker)
        .map(|(range, st)| Run {
            text: line[range].to_string(),
            bold: st.bold,
            italic: st.italic,
            underline: st.underline,
        })
        .collect()
}

/// Put the opening words in capitals, up to and including the third space,
/// as the Format tab does for "Flush left, opening words in capitals".
pub fn capitalize_opening(runs: &mut [Run]) {
    let mut spaces_left = 3;
    for run in runs {
        if spaces_left == 0 {
            break;
        }
        let mut text = String::with_capacity(run.text.len());
        for c in run.text.chars() {
            if spaces_left > 0 {
                if c == ' ' {
                    spaces_left -= 1;
                }
                text.extend(c.to_uppercase());
            } else {
                text.push(c);
            }
        }
        run.text = text;
    }
}

/// The word count as manuscripts give it: "about 82,000 words", rounded to
/// the nearest thousand (hundred for short works).
pub fn approximate_words(words: usize) -> String {
    let step = if words >= 10_000 { 1000 } else { 100 };
    let rounded = ((words + step / 2) / step * step).max(step);
    let digits = rounded.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("about {grouped} words")
}

/// The running head of a manuscript page, before the page number:
/// "Surname / TITLE / ".
pub fn running_head(book: &Book, title: &str) -> String {
    let mut head = String::new();
    if let Some(surname) = book.author.split_whitespace().last() {
        head.push_str(surname);
        head.push_str(" / ");
    }
    head.push_str(&title.to_uppercase());
    head.push_str(" / ");
    head
}

/// Escape text for XML (XHTML, OOXML, ODF).
pub fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn capitalize(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut chars = lower.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Run {
        Run { text: text.into(), ..Run::default() }
    }

    #[test]
    fn reads_paragraphs_breaks_headings_and_lists() {
        let b = blocks("One *two*.\nThree.\n\n* * *\n## Later\nFour.\n- a\n2. b");
        assert_eq!(
            b,
            vec![
                Block::Paragraph {
                    runs: vec![plain("One "), Run { text: "two".into(), italic: true, ..Run::default() }, plain(".")],
                    first: true
                },
                Block::Paragraph { runs: vec![plain("Three.")], first: false },
                Block::SceneBreak,
                Block::Subheading(vec![plain("Later")]),
                Block::Paragraph { runs: vec![plain("Four.")], first: true },
                Block::ListItem { ordered: false, runs: vec![plain("a")] },
                Block::ListItem { ordered: true, runs: vec![plain("b")] },
            ]
        );
    }

    #[test]
    fn word_counts_are_rounded_like_a_manuscript() {
        assert_eq!(approximate_words(0), "about 100 words");
        assert_eq!(approximate_words(4_349), "about 4,300 words");
        assert_eq!(approximate_words(81_520), "about 82,000 words");
        assert_eq!(approximate_words(1_234_567), "about 1,235,000 words");
    }

    #[test]
    fn capitals_stop_after_the_third_space() {
        let mut r = vec![plain("At that "), Run { text: "moment they came".into(), italic: true, ..Run::default() }];
        capitalize_opening(&mut r);
        assert_eq!(r[0].text, "AT THAT ");
        assert_eq!(r[1].text, "MOMENT they came");
    }
}
