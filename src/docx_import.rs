//! Word (.docx) import: a manuscript becomes a new book. Headings become
//! parts and chapters, the text between them becomes each section's body,
//! and bold, italic, underlining, lists and scene breaks are kept.
//!
//! Headings are found by their paragraph style (Heading 1, Heading 2, ... or
//! any style based on one, or an outline level). A document without heading
//! styles falls back to paragraphs that read like headings: "Chapter 3",
//! "Part Two: The Inn", "Prologue". Manuscripts exported by Wordmill come
//! back as they went out.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::model::{Book, NodeId, NodeKind};

/// The new book and what went into it, for the status message.
pub struct Imported {
    pub book: Book,
    pub parts: usize,
    pub chapters: usize,
    /// Text before the first heading was kept in a section of its own.
    pub front_matter: bool,
}

pub fn import(path: &Path) -> Result<Imported, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled");
    read(&bytes, name)
}

/// Read a .docx from memory; `fallback_title` is used when the document has
/// no title of its own (usually the file name).
pub fn read(bytes: &[u8], fallback_title: &str) -> Result<Imported, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "This isn't a Word document.".to_string())?;
    let document = part(&mut zip, "word/document.xml").ok_or("This isn't a Word document.")?;
    let styles = part(&mut zip, "word/styles.xml").map(|x| read_styles(&x)).unwrap_or_default();
    let numbering = part(&mut zip, "word/numbering.xml").map(|x| read_numbering(&x)).unwrap_or_default();
    let (title, author) = part(&mut zip, "docProps/core.xml").map(|x| read_core(&x)).unwrap_or_default();
    let paragraphs =
        read_document(&document, &styles, &numbering).map_err(|e| format!("Couldn't read the document: {e}"))?;
    let (items, styled_title) = classify(paragraphs, &styles);
    let title = [title, styled_title.unwrap_or_default(), fallback_title.to_string()]
        .into_iter()
        .find(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "Untitled Novel".into());
    Ok(assemble(items, title, author))
}

fn part<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let mut file = zip.by_name(name).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

// ---------- styles ----------

#[derive(Clone, Default)]
struct StyleInfo {
    name: String,
    based_on: Option<String>,
    outline: Option<u8>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
}

#[derive(Default)]
struct Styles {
    by_id: HashMap<String, StyleInfo>,
}

impl Styles {
    /// Follow `basedOn` links from a style, nearest first.
    fn chain(&self, id: &str) -> Vec<(&str, &StyleInfo)> {
        let mut out = Vec::new();
        let mut next = Some(id);
        while let Some(id) = next {
            let Some((key, s)) = self.by_id.get_key_value(id) else { break };
            if out.len() > 10 || out.iter().any(|(k, _)| *k == key.as_str()) {
                break;
            }
            out.push((key.as_str(), s));
            next = s.based_on.as_deref();
        }
        out
    }

    /// The heading level (1 = top) a paragraph style gives, if any.
    fn heading_level(&self, id: &str) -> Option<u8> {
        for (key, s) in self.chain(id) {
            if let Some(level) = heading_name(&s.name).or_else(|| heading_name(key)) {
                return Some(level);
            }
            if let Some(level) = s.outline {
                return Some(level + 1);
            }
        }
        None
    }

    /// Whether the style or one it's based on has this id or name, ignoring
    /// case and spaces ("TitlePage" matches "Title Page").
    fn is(&self, id: &str, want: &str) -> bool {
        let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        let want = squash(want);
        squash(id) == want || self.chain(id).iter().any(|(k, s)| squash(k) == want || squash(&s.name) == want)
    }

    /// Bold, italic and underline set by a style and the ones it's based on.
    fn format(&self, id: &str) -> Format {
        let mut f = Format::default();
        let (mut b, mut i, mut u) = (None, None, None);
        for (_, s) in self.chain(id) {
            b = b.or(s.bold);
            i = i.or(s.italic);
            u = u.or(s.underline);
        }
        f.bold = b.unwrap_or(false);
        f.italic = i.unwrap_or(false);
        f.underline = u.unwrap_or(false);
        f
    }
}

/// "heading 2" → 2. Word's built-in names are English whatever the language.
fn heading_name(name: &str) -> Option<u8> {
    let lower = name.to_lowercase().replace(' ', "");
    let n: u8 = lower.strip_prefix("heading")?.parse().ok()?;
    (1..=9).contains(&n).then_some(n)
}

/// A tag or attribute name without its namespace prefix.
fn local(name: &str) -> &[u8] {
    name.rsplit(':').next().unwrap_or(name).as_bytes()
}

fn attr(e: &BytesStart, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| local(a.key.into_inner()) == key.as_bytes())
        .and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok().map(|v| v.into_owned()))
}

/// A `<w:b/>`-style toggle: on unless its value says otherwise.
fn toggle(e: &BytesStart) -> bool {
    !matches!(attr(e, "val").as_deref(), Some("0" | "false" | "off" | "none"))
}

fn read_styles(xml: &str) -> Styles {
    let mut styles = Styles::default();
    let mut reader = Reader::from_str(xml);
    let mut current: Option<(String, StyleInfo)> = None;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(e) | Event::Empty(e) => match local(e.name().into_inner()) {
                b"style" => current = attr(&e, "styleId").map(|id| (id, StyleInfo::default())),
                tag => {
                    if let Some((_, s)) = current.as_mut() {
                        match tag {
                            b"name" => s.name = attr(&e, "val").unwrap_or_default(),
                            b"basedOn" => s.based_on = attr(&e, "val"),
                            b"outlineLvl" => {
                                s.outline = attr(&e, "val").and_then(|v| v.parse().ok()).filter(|&l| l < 9)
                            }
                            b"b" => s.bold = Some(toggle(&e)),
                            b"i" => s.italic = Some(toggle(&e)),
                            b"u" => s.underline = Some(toggle(&e)),
                            _ => {}
                        }
                    }
                }
            },
            Event::End(e) if local(e.name().into_inner()) == b"style" => {
                if let Some((id, s)) = current.take() {
                    styles.by_id.insert(id, s);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    styles
}

/// For each list (`numId`), whether each level is numbered rather than bulleted.
#[derive(Default)]
struct Numbering {
    ordered: HashMap<(String, u8), bool>,
}

fn read_numbering(xml: &str) -> Numbering {
    let mut abstract_levels: HashMap<String, HashMap<u8, bool>> = HashMap::new();
    let mut nums: Vec<(String, String)> = Vec::new();
    let mut reader = Reader::from_str(xml);
    let (mut abstract_id, mut level, mut num_id): (Option<String>, u8, Option<String>) = (None, 0, None);
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(e) | Event::Empty(e) => match local(e.name().into_inner()) {
                b"abstractNum" => abstract_id = attr(&e, "abstractNumId"),
                b"lvl" => level = attr(&e, "ilvl").and_then(|v| v.parse().ok()).unwrap_or(0),
                b"numFmt" => {
                    if let Some(id) = &abstract_id {
                        let format = attr(&e, "val").unwrap_or_default();
                        abstract_levels
                            .entry(id.clone())
                            .or_default()
                            .insert(level, !matches!(format.as_str(), "bullet" | "none"));
                    }
                }
                b"num" => num_id = attr(&e, "numId"),
                b"abstractNumId" => {
                    if let (Some(n), Some(a)) = (num_id.clone(), attr(&e, "val")) {
                        nums.push((n, a));
                    }
                }
                _ => {}
            },
            Event::End(e) if local(e.name().into_inner()) == b"abstractNum" => abstract_id = None,
            Event::Eof => break,
            _ => {}
        }
    }
    let mut numbering = Numbering::default();
    for (num, abs) in nums {
        for (&lvl, &ordered) in abstract_levels.get(&abs).into_iter().flatten() {
            numbering.ordered.insert((num.clone(), lvl), ordered);
        }
    }
    numbering
}

fn read_core(xml: &str) -> (String, String) {
    let (mut title, mut author) = (String::new(), String::new());
    let mut reader = Reader::from_str(xml);
    let mut field: Option<bool> = None;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(e) => {
                field = match local(e.name().into_inner()) {
                    b"title" => Some(true),
                    b"creator" => Some(false),
                    _ => None,
                }
            }
            Event::Text(t) => match field {
                Some(true) => title.push_str(&t.xml10_content()),
                Some(false) => author.push_str(&t.xml10_content()),
                None => {}
            },
            Event::GeneralRef(r) => {
                let text = entity(&r);
                match field {
                    Some(true) => title.push_str(&text),
                    Some(false) => author.push_str(&text),
                    None => {}
                }
            }
            Event::End(_) => field = None,
            Event::Eof => break,
            _ => {}
        }
    }
    (title.trim().to_string(), author.trim().to_string())
}

fn entity(r: &quick_xml::events::BytesRef) -> String {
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

// ---------- document ----------

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Format {
    bold: bool,
    italic: bool,
    underline: bool,
}

#[derive(Default)]
struct Para {
    style: Option<String>,
    outline: Option<u8>,
    /// `Some(ordered)` for a list paragraph.
    list: Option<bool>,
    num: Option<(String, u8)>,
    runs: Vec<(String, Format)>,
}

impl Para {
    fn plain(&self) -> String {
        self.runs.iter().map(|(t, _)| t.as_str()).collect::<String>().trim().to_string()
    }
}

/// Elements whose text isn't part of the story: deleted revisions, the
/// fallback copy of drawings, text boxes, footnote and comment marks.
const SKIP: [&[u8]; 8] =
    [b"del", b"moveFrom", b"Fallback", b"txbxContent", b"drawing", b"pict", b"object", b"instrText"];

fn read_document(xml: &str, styles: &Styles, numbering: &Numbering) -> Result<Vec<Para>, quick_xml::Error> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut para: Option<Para> = None;
    let mut skip = 0usize;
    // Run properties: whether we're inside <w:rPr> of a run (not of the
    // paragraph mark), and the run's direct formatting so far.
    let mut in_run = false;
    let mut in_rpr = false;
    let mut in_ppr = false;
    let mut in_text = false;
    let mut run_style: Option<String> = None;
    let mut direct: (Option<bool>, Option<bool>, Option<bool>) = (None, None, None);

    let run_format = |para: &Para, run_style: &Option<String>, direct: (Option<bool>, Option<bool>, Option<bool>)| {
        let base = para.style.as_deref().map(|s| styles.format(s)).unwrap_or_default();
        let ch = run_style.as_deref().map(|s| styles.format(s)).unwrap_or_default();
        Format {
            bold: direct.0.unwrap_or(base.bold || ch.bold),
            italic: direct.1.unwrap_or(base.italic || ch.italic),
            underline: direct.2.unwrap_or(base.underline || ch.underline),
        }
    };

    loop {
        let event = reader.read_event()?;
        match &event {
            Event::Start(e) => {
                let name = local(e.name().into_inner()).to_vec();
                if skip > 0 || SKIP.contains(&name.as_slice()) {
                    skip += 1;
                    continue;
                }
                match name.as_slice() {
                    b"p" => para = Some(Para::default()),
                    b"pPr" => in_ppr = true,
                    b"r" => {
                        in_run = true;
                        run_style = None;
                        direct = (None, None, None);
                    }
                    b"rPr" if in_run => in_rpr = true,
                    b"t" if in_run => in_text = true,
                    _ => {}
                }
                start_or_empty(e, &mut para, in_ppr, in_rpr, &mut run_style, &mut direct);
            }
            Event::Empty(e) => {
                if skip > 0 {
                    continue;
                }
                start_or_empty(e, &mut para, in_ppr, in_rpr, &mut run_style, &mut direct);
                if in_run && !in_rpr {
                    let text = match local(e.name().into_inner()) {
                        b"tab" => "\t",
                        b"cr" => " ",
                        b"br" if attr(e, "type").as_deref() != Some("page") => " ",
                        b"noBreakHyphen" => "-",
                        _ => "",
                    };
                    if let Some(p) = para.as_mut().filter(|_| !text.is_empty()) {
                        let f = run_format(p, &run_style, direct);
                        p.runs.push((text.to_string(), f));
                    }
                }
            }
            Event::Text(t) if in_text && skip == 0 => {
                if let Some(p) = para.as_mut() {
                    let f = run_format(p, &run_style, direct);
                    p.runs.push((t.xml10_content().into_owned(), f));
                }
            }
            Event::GeneralRef(r) if in_text && skip == 0 => {
                if let Some(p) = para.as_mut() {
                    let f = run_format(p, &run_style, direct);
                    p.runs.push((entity(r), f));
                }
            }
            Event::End(e) => {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                match local(e.name().into_inner()) {
                    b"p" => {
                        if let Some(p) = para.take() {
                            out.push(p);
                        }
                    }
                    b"pPr" => in_ppr = false,
                    b"r" => in_run = false,
                    b"rPr" => in_rpr = false,
                    b"t" => in_text = false,
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    for p in &mut out {
        if let Some((id, level)) = &p.num {
            p.list = Some(numbering.ordered.get(&(id.clone(), *level)).copied().unwrap_or(false));
        }
    }
    Ok(out)
}

/// Properties that can come as either an empty or an opening tag.
fn start_or_empty(
    e: &BytesStart,
    para: &mut Option<Para>,
    in_ppr: bool,
    in_rpr: bool,
    run_style: &mut Option<String>,
    direct: &mut (Option<bool>, Option<bool>, Option<bool>),
) {
    let Some(p) = para.as_mut() else { return };
    let name = local(e.name().into_inner());
    if in_rpr {
        match name {
            b"rStyle" => *run_style = attr(e, "val"),
            b"b" => direct.0 = Some(toggle(e)),
            b"i" => direct.1 = Some(toggle(e)),
            b"u" => direct.2 = Some(toggle(e)),
            _ => {}
        }
    } else if in_ppr {
        match name {
            b"pStyle" => p.style = attr(e, "val"),
            b"outlineLvl" => p.outline = attr(e, "val").and_then(|v| v.parse().ok()).filter(|&l| l < 9),
            b"numId" => {
                let id = attr(e, "val").unwrap_or_default();
                // numId 0 switches numbering off.
                p.num = (id != "0").then(|| (id, p.num.as_ref().map_or(0, |n| n.1)));
            }
            b"ilvl" => {
                let level = attr(e, "val").and_then(|v| v.parse().ok()).unwrap_or(0);
                match &mut p.num {
                    Some(n) => n.1 = level,
                    None => p.num = Some((String::new(), level)),
                }
            }
            _ => {}
        }
    }
}

// ---------- building the book ----------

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
/// the items and the first Title-styled paragraph, if any.
fn classify(paras: Vec<Para>, styles: &Styles) -> (Vec<Item>, Option<String>) {
    let is = |p: &Para, want: &str| p.style.as_deref().is_some_and(|s| styles.is(s, want));
    let styled = |p: &Para| p.style.as_deref().and_then(|s| styles.heading_level(s)).or(p.outline.map(|l| l + 1));
    // Without heading styles, paragraphs that read like headings stand in.
    let any_styled = paras.iter().any(|p| styled(p).is_some() && !p.plain().is_empty());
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
        if is(&p, "Title") {
            title.get_or_insert(plain);
            continue;
        }
        if is(&p, "TitlePage") || is(&p, "Subtitle") {
            continue;
        }
        if is(&p, "ChapterLabel") {
            items.push(Item::Label(plain));
            continue;
        }
        if is(&p, "SceneBreak") || is_scene_break(&plain) {
            items.push(Item::Break);
            continue;
        }
        let level = if any_styled { styled(&p) } else { guessed(&plain) };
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

/// Build the outline. With two or more heading levels, the top one holds
/// parts when its headings have (almost) no text of their own; otherwise
/// it holds chapters. Levels below the chapters become subheadings.
/// A part, chapter or other section: its kind, the index of its part in
/// the list (if any), its title and its lines of text.
struct Section {
    kind: NodeKind,
    parent: Option<usize>,
    title: String,
    lines: Vec<String>,
}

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
                    (NodeKind::Matter, None)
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
            kind: NodeKind::Matter,
            parent: None,
            title: "Front matter".into(),
            lines: Vec::new(),
        });
    }
    sections.last_mut().unwrap().lines.push(line);
}

fn assemble(items: Vec<Item>, title: String, author: String) -> Imported {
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
            NodeKind::Matter => {}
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
mod tests {
    use super::*;
    use crate::contact::Contact;
    use crate::manuscript;
    use crate::model::Node;
    use std::io::Write;

    /// A minimal .docx with this body and, optionally, styles.
    fn docx(body: &str, styles: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
        zip.start_file("word/document.xml", opts).unwrap();
        write!(zip, r#"<?xml version="1.0"?><w:document {w}><w:body>{body}</w:body></w:document>"#).unwrap();
        if !styles.is_empty() {
            zip.start_file("word/styles.xml", opts).unwrap();
            write!(zip, r#"<?xml version="1.0"?><w:styles {w}>{styles}</w:styles>"#).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn p(style: &str, text: &str) -> String {
        let ppr =
            if style.is_empty() { String::new() } else { format!(r#"<w:pPr><w:pStyle w:val="{style}"/></w:pPr>"#) };
        format!(r#"<w:p>{ppr}<w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
    }

    const HEADINGS: &str = r#"<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/></w:style><w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/></w:style>"#;

    fn outline(b: &Book) -> Vec<(String, NodeKind, usize)> {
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

    #[test]
    fn a_wordmill_manuscript_comes_back_as_it_went_out() {
        let (original, _) = crate::shots::sample_book();
        let bytes = crate::docx::build(&original, &Contact::default(), "2026-12-03T00:00:00Z").unwrap();
        let imported = read(&bytes, "file").unwrap();
        let book = imported.book;
        assert_eq!(book.title, original.title);
        assert_eq!(book.author, original.author);
        assert_eq!(outline(&book), outline(&original));
        assert!(!imported.front_matter);
        assert_eq!((imported.parts, imported.chapters), (2, 4));
        for ((a, _, _), (b, _, _)) in original.flatten().iter().zip(book.flatten().iter()) {
            let (a, b) = (original.find(*a).unwrap(), book.find(*b).unwrap());
            assert_eq!(manuscript::blocks(&b.body), manuscript::blocks(&a.body), "{}", a.title);
        }
    }

    #[test]
    fn one_heading_level_with_text_makes_chapters_and_subheadings() {
        let body = [
            p("Heading1", "Prologue"),
            p("", "It began."),
            p("Heading1", "The Road"),
            p("", "They rode."),
            p("", "And rode."),
            p("", "And rode on."),
            p("Heading2", "Later"),
            p("", "Still riding."),
            p("", "* * *"),
            p("", "Night."),
        ]
        .concat();
        let book = read(&docx(&body, HEADINGS), "Road Book").unwrap().book;
        assert_eq!(book.title, "Road Book");
        assert_eq!(
            outline(&book),
            vec![("Prologue".into(), NodeKind::Matter, 0), ("The Road".into(), NodeKind::Chapter, 0)]
        );
        assert_eq!(book.roots[1].body, "They rode.\nAnd rode.\nAnd rode on.\n## Later\nStill riding.\n#\nNight.");
    }

    #[test]
    fn a_top_level_without_text_holds_parts() {
        let body = [
            p("Heading1", "The First Sally"),
            p("Heading2", "Rides Out"),
            p("", "Text."),
            p("Heading2", "Mills"),
            p("", "Giants."),
            p("Heading1", "Epilogue"),
            p("", "The end of it."),
        ]
        .concat();
        let book = read(&docx(&body, HEADINGS), "x").unwrap().book;
        assert_eq!(
            outline(&book),
            vec![
                ("The First Sally".into(), NodeKind::Part, 0),
                ("Rides Out".into(), NodeKind::Chapter, 1),
                ("Mills".into(), NodeKind::Chapter, 1),
                ("Epilogue".into(), NodeKind::Matter, 0),
            ]
        );
    }

    #[test]
    fn without_heading_styles_chapter_lines_become_headings() {
        let body = [
            p("", "My Novel"),
            p("", "by Someone"),
            p("", "PART ONE"),
            p("", "Chapter 1"),
            p("", "Once there was a road."),
            p("", "CHAPTER TWO: The Inn"),
            p("", "An inn."),
        ]
        .concat();
        let imported = read(&docx(&body, ""), "x").unwrap();
        assert!(imported.front_matter);
        assert_eq!(
            outline(&imported.book),
            vec![
                ("Front matter".into(), NodeKind::Matter, 0),
                ("PART ONE".into(), NodeKind::Part, 0),
                ("Chapter 1".into(), NodeKind::Chapter, 1),
                ("CHAPTER TWO: The Inn".into(), NodeKind::Chapter, 1),
            ]
        );
        assert_eq!(imported.book.roots[0].body, "My Novel\nby Someone");
    }

    #[test]
    fn a_document_without_headings_is_one_chapter() {
        let book = read(&docx(&[p("", "One."), p("", "Two.")].concat(), ""), "x").unwrap().book;
        assert_eq!(outline(&book), vec![("Chapter 1".into(), NodeKind::Chapter, 0)]);
        assert_eq!(book.roots[0].body, "One.\nTwo.");
    }

    #[test]
    fn formatting_lists_entities_and_revisions() {
        let body = concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">Plain </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">slanted </w:t></w:r>"#,
            r#"<w:r><w:rPr><w:b/><w:i/></w:rPr><w:t>both</w:t></w:r><w:r><w:rPr><w:b w:val="0"/></w:rPr><w:t xml:space="preserve"> &amp; </w:t></w:r>"#,
            r#"<w:r><w:rPr><w:u w:val="single"/></w:rPr><w:t>under</w:t></w:r><w:del><w:r><w:delText>gone</w:delText></w:r></w:del>"#,
            r#"<w:ins><w:r><w:t>.</w:t></w:r></w:ins><w:r><w:tab/><w:t>tab&#8217;s</w:t></w:r></w:p>"#,
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>first</w:t></w:r></w:p>"#,
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>second</w:t></w:r></w:p>"#,
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr><w:r><w:t>bullet</w:t></w:r></w:p>"#,
        );
        let mut zip = zip::ZipArchive::new(Cursor::new(docx(body, ""))).unwrap();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            out.start_file(f.name().unwrap(), opts).unwrap();
            out.write_all(&data).unwrap();
        }
        out.start_file("word/numbering.xml", opts).unwrap();
        write!(
            out,
            r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="8"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="7"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="8"/></w:num></w:numbering>"#
        )
        .unwrap();
        let bytes = out.finish().unwrap().into_inner();
        let book = read(&bytes, "x").unwrap().book;
        assert_eq!(
            book.roots[0].body,
            "Plain *slanted* ***both*** & __under__. tab\u{2019}s\n1. first\n2. second\n- bullet"
        );
        let runs = manuscript::runs("Plain *slanted* ***both*** & __under__.");
        assert!(runs.iter().any(|r| r.text == "both" && r.bold && r.italic));
        assert!(runs.iter().any(|r| r.text == "under" && r.underline));
    }

    #[test]
    fn not_a_word_document() {
        assert!(read(b"hello", "x").is_err());
    }
}
