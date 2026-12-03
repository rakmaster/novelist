//! OpenDocument (.odt, LibreOffice) import: reads the document's paragraphs
//! and styles, and hands them to `doc_import`, which builds the book.
//! Headings are `<text:h>` elements with an outline level, or paragraphs
//! whose style gives one.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::doc_import::{self, Format, Imported, Para, Role, attr, entity, local, part};

pub fn import(path: &Path) -> Result<Imported, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled");
    read(&bytes, name)
}

const NOT_ODT: &str = "This isn't an OpenDocument text file.";

/// Read an .odt from memory; `fallback_title` is used when the document has
/// no title of its own (usually the file name).
pub fn read(bytes: &[u8], fallback_title: &str) -> Result<Imported, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| NOT_ODT.to_string())?;
    let content = part(&mut zip, "content.xml").ok_or(NOT_ODT)?;
    let mut styles = Styles::default();
    if let Some(xml) = part(&mut zip, "styles.xml") {
        styles.read(&xml);
    }
    styles.read(&content);
    let (title, author) = part(&mut zip, "meta.xml").map(|x| read_meta(&x)).unwrap_or_default();
    let paragraphs = read_content(&content, &styles).map_err(|e| format!("Couldn't read the document: {e}"))?;
    Ok(doc_import::assemble(paragraphs, title, author, fallback_title))
}

// ---------- styles ----------

#[derive(Default)]
struct StyleInfo {
    display: String,
    parent: Option<String>,
    outline: Option<u8>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
}

/// Paragraph and text styles from styles.xml and content.xml's automatic
/// styles, and whether each list style's levels are numbered.
#[derive(Default)]
struct Styles {
    by_name: HashMap<String, StyleInfo>,
    /// (list style, level from 1) → numbered rather than bulleted.
    lists: HashMap<(String, u8), bool>,
}

/// Style names encode spaces as `_20_`; compare names without them.
fn squash(name: &str) -> String {
    name.replace("_20_", "").chars().filter(|c| !c.is_whitespace() && *c != '_').collect::<String>().to_lowercase()
}

impl Styles {
    fn read(&mut self, xml: &str) {
        let mut reader = Reader::from_str(xml);
        let mut current: Option<String> = None;
        let mut list: Option<String> = None;
        while let Ok(event) = reader.read_event() {
            match event {
                Event::Start(e) | Event::Empty(e) => match local(e.name().into_inner()) {
                    b"style" => {
                        let Some(name) = attr(&e, "name") else { continue };
                        let info = StyleInfo {
                            display: attr(&e, "display-name").unwrap_or_default(),
                            parent: attr(&e, "parent-style-name"),
                            outline: attr(&e, "default-outline-level").and_then(|v| v.parse().ok()),
                            ..StyleInfo::default()
                        };
                        self.by_name.insert(name.clone(), info);
                        current = Some(name);
                    }
                    b"text-properties" => {
                        if let Some(s) = current.as_ref().and_then(|n| self.by_name.get_mut(n)) {
                            if let Some(w) = attr(&e, "font-weight") {
                                s.bold = Some(w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600));
                            }
                            if let Some(st) = attr(&e, "font-style") {
                                s.italic = Some(st == "italic" || st == "oblique");
                            }
                            if let Some(u) = attr(&e, "text-underline-style") {
                                s.underline = Some(u != "none");
                            }
                        }
                    }
                    b"list-style" => list = attr(&e, "name"),
                    tag @ (b"list-level-style-number" | b"list-level-style-bullet") => {
                        if let (Some(name), Some(level)) = (&list, attr(&e, "level").and_then(|v| v.parse::<u8>().ok()))
                        {
                            self.lists.insert((name.clone(), level), tag == b"list-level-style-number");
                        }
                    }
                    _ => {}
                },
                Event::End(e) => match local(e.name().into_inner()) {
                    b"style" => current = None,
                    b"list-style" => list = None,
                    _ => {}
                },
                Event::Eof => break,
                _ => {}
            }
        }
    }

    /// Follow parent links from a style, nearest first.
    fn chain(&self, name: &str) -> Vec<(&str, &StyleInfo)> {
        let mut out: Vec<(&str, &StyleInfo)> = Vec::new();
        let mut next = Some(name);
        while let Some(name) = next {
            let Some((key, s)) = self.by_name.get_key_value(name) else { break };
            if out.len() > 10 || out.iter().any(|(k, _)| *k == key.as_str()) {
                break;
            }
            out.push((key.as_str(), s));
            next = s.parent.as_deref();
        }
        out
    }

    /// Whether the style or one it's based on has this name, ignoring case,
    /// spaces and `_20_` ("Title_20_Page" matches "TitlePage").
    fn is(&self, name: &str, want: &str) -> bool {
        let want = squash(want);
        squash(name) == want || self.chain(name).iter().any(|(k, s)| squash(k) == want || squash(&s.display) == want)
    }

    fn heading_level(&self, name: &str) -> Option<u8> {
        for (key, s) in self.chain(name) {
            if let Some(level) = s.outline {
                return Some(level);
            }
            for n in [key, s.display.as_str()] {
                let n = squash(n);
                if let Some(level) = n.strip_prefix("heading").and_then(|l| l.parse::<u8>().ok()) {
                    return Some(level);
                }
            }
        }
        None
    }

    /// This style's formatting laid over `base`.
    fn format(&self, name: &str, base: Format) -> Format {
        let (mut b, mut i, mut u) = (None, None, None);
        for (_, s) in self.chain(name) {
            b = b.or(s.bold);
            i = i.or(s.italic);
            u = u.or(s.underline);
        }
        Format {
            bold: b.unwrap_or(base.bold),
            italic: i.unwrap_or(base.italic),
            underline: u.unwrap_or(base.underline),
        }
    }

    fn role(&self, name: &str) -> Role {
        if self.is(name, "TitlePage") || self.is(name, "Subtitle") {
            Role::Skip
        } else if self.is(name, "Title") {
            Role::Title
        } else if self.is(name, "ChapterLabel") {
            Role::ChapterLabel
        } else if self.is(name, "SceneBreak") {
            Role::SceneBreak
        } else {
            Role::Text
        }
    }
}

fn read_meta(xml: &str) -> (String, String) {
    let (mut title, mut creator, mut initial) = (String::new(), String::new(), String::new());
    let mut reader = Reader::from_str(xml);
    let mut field: Option<u8> = None;
    while let Ok(event) = reader.read_event() {
        let text = match &event {
            Event::Start(e) => {
                field = match local(e.name().into_inner()) {
                    b"title" => Some(0),
                    b"creator" => Some(1),
                    b"initial-creator" => Some(2),
                    _ => None,
                };
                continue;
            }
            Event::Text(t) => t.xml10_content().into_owned(),
            Event::GeneralRef(r) => entity(r),
            Event::End(_) => {
                field = None;
                continue;
            }
            Event::Eof => break,
            _ => continue,
        };
        match field {
            Some(0) => title.push_str(&text),
            Some(1) => creator.push_str(&text),
            Some(2) => initial.push_str(&text),
            _ => {}
        }
    }
    let author = if initial.trim().is_empty() { creator } else { initial };
    (title.trim().to_string(), author.trim().to_string())
}

// ---------- content ----------

/// Elements whose text isn't part of the story: footnotes, comments,
/// tracked deletions, frames (images, text boxes), tables of contents and
/// other generated indexes.
const SKIP: [&[u8]; 14] = [
    b"note",
    b"annotation",
    b"tracked-changes",
    b"frame",
    b"table-of-content",
    b"alphabetical-index",
    b"illustration-index",
    b"table-index",
    b"object-index",
    b"user-index",
    b"bibliography",
    b"sequence-decls",
    b"variable-decls",
    b"forms",
];

fn read_content(xml: &str, styles: &Styles) -> Result<Vec<Para>, quick_xml::Error> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut skip = 0usize;
    let mut in_body = false;
    // The paragraph being read, its formatting stack (paragraph, then
    // nested spans), and whether the last character was a collapsible space.
    let mut para: Option<Para> = None;
    let mut formats: Vec<Format> = Vec::new();
    let mut space = true;
    // Lists: each open <text:list>'s style (inherited when unnamed).
    let mut lists: Vec<Option<String>> = Vec::new();

    loop {
        let event = reader.read_event()?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                let empty = matches!(event, Event::Empty(_));
                let name = local(e.name().into_inner()).to_vec();
                if skip > 0 || SKIP.contains(&name.as_slice()) {
                    if !empty {
                        skip += 1;
                    }
                    continue;
                }
                match name.as_slice() {
                    b"text" if !empty => in_body = true,
                    b"list" if in_body && !empty => {
                        let style = attr(e, "style-name").or_else(|| lists.last().cloned().flatten());
                        lists.push(style);
                    }
                    tag @ (b"p" | b"h") if in_body => {
                        let style = attr(e, "style-name").unwrap_or_default();
                        let heading = if tag == b"h" {
                            Some(attr(e, "outline-level").and_then(|v| v.parse().ok()).unwrap_or(1))
                        } else {
                            styles.heading_level(&style)
                        };
                        let list = if tag == b"p" && !lists.is_empty() {
                            let level = lists.len() as u8;
                            let ordered = lists.last().cloned().flatten().and_then(|s| styles.lists.get(&(s, level)));
                            Some(ordered.copied().unwrap_or(false))
                        } else {
                            None
                        };
                        let p = Para { role: styles.role(&style), heading, list, runs: Vec::new() };
                        formats = vec![styles.format(&style, Format::default())];
                        space = true;
                        if empty {
                            out.push(p);
                        } else {
                            para = Some(p);
                        }
                    }
                    b"span" if para.is_some() && !empty => {
                        let base = formats.last().copied().unwrap_or_default();
                        let f = attr(e, "style-name").map_or(base, |s| styles.format(&s, base));
                        formats.push(f);
                    }
                    b"s" | b"tab" | b"line-break" => {
                        if let Some(p) = para.as_mut() {
                            let text = match name.as_slice() {
                                b"s" => " ".repeat(attr(e, "c").and_then(|c| c.parse().ok()).unwrap_or(1).min(100)),
                                b"tab" => "\t".into(),
                                _ => " ".into(),
                            };
                            p.runs.push((text, formats.last().copied().unwrap_or_default()));
                            space = name != b"s";
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(t) if skip == 0 => {
                if let Some(p) = para.as_mut() {
                    let text = collapse(&t.xml10_content(), &mut space);
                    if !text.is_empty() {
                        p.runs.push((text, formats.last().copied().unwrap_or_default()));
                    }
                }
            }
            Event::GeneralRef(r) if skip == 0 => {
                if let Some(p) = para.as_mut() {
                    p.runs.push((entity(r), formats.last().copied().unwrap_or_default()));
                    space = false;
                }
            }
            Event::End(e) => {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                match local(e.name().into_inner()) {
                    b"p" | b"h" => {
                        if let Some(p) = para.take() {
                            out.push(p);
                        }
                    }
                    b"span" if para.is_some() => {
                        if formats.len() > 1 {
                            formats.pop();
                        }
                    }
                    b"list" => {
                        lists.pop();
                    }
                    b"text" => in_body = false,
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// ODF text collapses runs of spaces, tabs and newlines to one space, and
/// drops them at the start of a paragraph; `<text:s/>` is how a document
/// keeps extra spaces. `space` says whether the text so far ends in one.
fn collapse(text: &str, space: &mut bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            if !*space {
                out.push(' ');
                *space = true;
            }
        } else {
            out.push(c);
            *space = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contact::Contact;
    use crate::doc_import::tests::outline;
    use crate::manuscript;
    use crate::model::NodeKind;
    use std::io::Write;

    const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0""#;

    /// A minimal .odt with these automatic styles and this body.
    fn odt(auto: &str, body: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("mimetype", opts).unwrap();
        zip.write_all(b"application/vnd.oasis.opendocument.text").unwrap();
        zip.start_file("content.xml", opts).unwrap();
        write!(
            zip,
            r#"<?xml version="1.0"?><office:document-content {NS}><office:automatic-styles>{auto}</office:automatic-styles><office:body><office:text><text:sequence-decls><text:sequence-decl text:name="Table"/></text:sequence-decls>{body}</office:text></office:body></office:document-content>"#
        )
        .unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_wordmill_odt_comes_back_as_it_went_out() {
        let (original, _) = crate::shots::sample_book();
        let bytes = crate::odt::build(&original, &Contact::default(), "2026-12-03T00:00:00Z").unwrap();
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
    fn headings_spans_lists_and_spaces() {
        let auto = concat!(
            r#"<style:style style:name="T1" style:family="text"><style:text-properties fo:font-style="italic"/></style:style>"#,
            r#"<style:style style:name="T2" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>"#,
            r#"<style:style style:name="T3" style:family="text"><style:text-properties style:text-underline-style="solid"/></style:style>"#,
            r#"<text:list-style style:name="L1"><text:list-level-style-number text:level="1"/></text:list-style>"#,
            r#"<text:list-style style:name="L2"><text:list-level-style-bullet text:level="1"/></text:list-style>"#,
        );
        let body = concat!(
            r#"<text:h text:outline-level="1">Prologue</text:h>"#,
            r#"<text:p>Plain <text:span text:style-name="T1">slanted <text:span text:style-name="T2">both</text:span></text:span>"#,
            r#" &amp; <text:span text:style-name="T3">under</text:span>.<text:s text:c="2"/>Two   spaces<text:note><text:note-body><text:p>A footnote.</text:p></text:note-body></text:note></text:p>"#,
            r#"<text:list text:style-name="L1"><text:list-item><text:p>first</text:p></text:list-item><text:list-item><text:p>second</text:p></text:list-item></text:list>"#,
            r#"<text:list text:style-name="L2"><text:list-item><text:p>bullet</text:p></text:list-item></text:list>"#,
            r#"<text:p>* * *</text:p><text:p>After.</text:p>"#,
            r#"<text:h text:outline-level="1">Chapter One</text:h><text:p>Go.</text:p><text:h text:outline-level="2">Later</text:h><text:p>On.</text:p>"#,
        );
        let book = read(&odt(auto, body), "Notes").unwrap().book;
        assert_eq!(book.title, "Notes");
        assert_eq!(
            outline(&book),
            vec![("Prologue".into(), NodeKind::Matter, 0), ("Chapter One".into(), NodeKind::Chapter, 0)]
        );
        assert_eq!(
            book.roots[0].body,
            "Plain *slanted* ***both*** & __under__.  Two spaces\n1. first\n2. second\n- bullet\n#\nAfter."
        );
        assert_eq!(book.roots[1].body, "Go.\n## Later\nOn.");
    }

    #[test]
    fn without_headings_chapter_lines_are_used() {
        let body = r#"<text:p>CHAPTER ONE</text:p><text:p>It began.</text:p><text:p>Chapter Two</text:p><text:p>It went on.</text:p>"#;
        let book = read(&odt("", body), "x").unwrap().book;
        assert_eq!(
            outline(&book),
            vec![("CHAPTER ONE".into(), NodeKind::Chapter, 0), ("Chapter Two".into(), NodeKind::Chapter, 0)]
        );
    }

    #[test]
    fn not_an_odt() {
        assert!(read(b"hello", "x").is_err());
    }
}
