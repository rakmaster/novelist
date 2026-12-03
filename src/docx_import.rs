//! Word (.docx) import: reads the document's paragraphs and styles, and
//! hands them to `doc_import`, which builds the book. Headings are found by
//! paragraph style (Heading 1, Heading 2, ... or any style based on one, or
//! an outline level).

use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::doc_import::{self, Format, Imported, Role, attr, entity, local, part};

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
    let paragraphs = paragraphs.into_iter().map(|p| p.resolve(&styles)).collect();
    Ok(doc_import::assemble(paragraphs, title, author, fallback_title))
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

// ---------- document ----------

/// A paragraph as it appears in document.xml, before its style is read.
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
    /// What its style makes it, for the shared importer.
    fn resolve(self, styles: &Styles) -> doc_import::Para {
        let is = |want: &str| self.style.as_deref().is_some_and(|s| styles.is(s, want));
        let role = if is("Title") {
            Role::Title
        } else if is("TitlePage") || is("Subtitle") {
            Role::Skip
        } else if is("ChapterLabel") {
            Role::ChapterLabel
        } else if is("SceneBreak") {
            Role::SceneBreak
        } else {
            Role::Text
        };
        let heading = self.style.as_deref().and_then(|s| styles.heading_level(s)).or(self.outline.map(|l| l + 1));
        doc_import::Para { role, heading, list: self.list, runs: self.runs }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contact::Contact;
    use crate::doc_import::tests::outline;
    use crate::manuscript;
    use crate::model::NodeKind;
    use std::io::{Read, Write};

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
