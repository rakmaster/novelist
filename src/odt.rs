//! OpenDocument text (ODT) export for LibreOffice users, in the same standard
//! manuscript format as the Word export: 12 pt Times New Roman, double-spaced,
//! half-inch indents, one-inch margins, a title page with the writer's name,
//! contact details and an approximate word count, "Surname / TITLE / page" at
//! the top of each page after it, each part and chapter on a new page, and
//! "#" for scene breaks.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write};

use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::contact::Contact;
use crate::manuscript::{self, Block, Opening, OpeningKind, Run, escape_xml};
use crate::model::Book;

/// Write the book as an OpenDocument text file.
pub fn export(book: &Book, contact: &Contact, path: &std::path::Path) -> std::io::Result<()> {
    let modified = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    std::fs::write(path, build(book, contact, &modified)?)
}

const MIMETYPE: &str = "application/vnd.oasis.opendocument.text";
const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/" office:version="1.3""#;

/// The document as bytes. `modified` is the timestamp in its metadata.
pub fn build(book: &Book, contact: &Contact, modified: &str) -> std::io::Result<Vec<u8>> {
    let title = match book.title.trim() {
        "" => "Untitled",
        t => t,
    };
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    // Like EPUB, the mimetype comes first and uncompressed.
    zip.start_file("mimetype", SimpleFileOptions::default().compression_method(CompressionMethod::Stored))?;
    zip.write_all(MIMETYPE.as_bytes())?;
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut put = |name: &str, text: &str| -> std::io::Result<()> {
        zip.start_file(name, deflated)?;
        zip.write_all(text.as_bytes())
    };
    put("META-INF/manifest.xml", &manifest())?;
    put("content.xml", &content(book, contact, title))?;
    put("styles.xml", &styles(book, title))?;
    put("meta.xml", &meta(book, title, modified))?;
    Ok(zip.finish()?.into_inner())
}

fn manifest() -> String {
    let entry = |path: &str, kind: &str| {
        format!(r#"<manifest:file-entry manifest:full-path="{path}" manifest:media-type="{kind}"/>"#)
    };
    format!(
        "{XML}<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\">\n<manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" manifest:media-type=\"{MIMETYPE}\"/>\n{}\n{}\n{}\n</manifest:manifest>\n",
        entry("content.xml", "text/xml"),
        entry("styles.xml", "text/xml"),
        entry("meta.xml", "text/xml"),
    )
}

fn meta(book: &Book, title: &str, modified: &str) -> String {
    format!(
        "{XML}<office:document-meta {NS}><office:meta><meta:generator>Wordmill/{}</meta:generator><dc:title>{}</dc:title><meta:initial-creator>{}</meta:initial-creator><dc:date>{modified}</dc:date></office:meta></office:document-meta>\n",
        crate::VERSION,
        escape_xml(title),
        escape_xml(book.author.trim())
    )
}

/// Named styles mirror the Word export: double-spaced body text with
/// half-inch indents, 12 pt plain headings that still carry outline levels
/// (so the Navigator lists chapters), and a title page master page without
/// the running head.
fn styles(book: &Book, title: &str) -> String {
    let heading = |level: u8| {
        format!(
            r#"<style:style style:name="Heading_20_{level}" style:display-name="Heading {level}" style:family="paragraph" style:parent-style-name="Standard" style:next-style-name="Standard" style:default-outline-level="{level}" style:class="text"><style:paragraph-properties fo:text-align="center" fo:text-indent="0in" fo:keep-with-next="always"/></style:style>"#
        )
    };
    let plain = |name: &str, display: &str, props: &str| {
        format!(
            r#"<style:style style:name="{name}" style:display-name="{display}" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties {props}/></style:style>"#
        )
    };
    format!(
        r#"{XML}<office:document-styles {NS}>
<office:font-face-decls><style:font-face style:name="Times New Roman" svg:font-family="'Times New Roman'" style:font-family-generic="roman" style:font-pitch="variable"/></office:font-face-decls>
<office:styles>
<style:default-style style:family="paragraph"><style:paragraph-properties fo:line-height="200%" fo:margin-top="0in" fo:margin-bottom="0in" fo:orphans="2" fo:widows="2"/><style:text-properties style:font-name="Times New Roman" fo:font-size="12pt" fo:language="en" fo:country="US"/></style:default-style>
<style:style style:name="Standard" style:family="paragraph" style:class="text"><style:paragraph-properties fo:line-height="200%" fo:text-indent="0.5in"/></style:style>
{}
{}
{}
{}
{}
{}
{}
{}
</office:styles>
<office:automatic-styles>
<style:page-layout style:name="Text"><style:page-layout-properties fo:page-width="8.5in" fo:page-height="11in" style:print-orientation="portrait" fo:margin-top="0.5in" fo:margin-bottom="1in" fo:margin-left="1in" fo:margin-right="1in"/><style:header-style><style:header-footer-properties fo:min-height="0.5in" fo:margin-bottom="0.25in"/></style:header-style></style:page-layout>
<style:page-layout style:name="Title"><style:page-layout-properties fo:page-width="8.5in" fo:page-height="11in" style:print-orientation="portrait" fo:margin-top="1in" fo:margin-bottom="1in" fo:margin-left="1in" fo:margin-right="1in"/></style:page-layout>
</office:automatic-styles>
<office:master-styles>
<style:master-page style:name="Standard" style:page-layout-name="Text"><style:header><text:p text:style-name="Header">{}<text:page-number text:select-page="current">1</text:page-number></text:p></style:header></style:master-page>
<style:master-page style:name="Title_20_Page" style:display-name="Title Page" style:page-layout-name="Title" style:next-style-name="Standard"/>
</office:master-styles>
</office:document-styles>
"#,
        heading(1),
        heading(2),
        heading(3),
        plain(
            "Chapter_20_Label",
            "Chapter Label",
            r#"fo:text-align="center" fo:text-indent="0in" fo:keep-with-next="always""#
        ),
        plain(
            "Scene_20_Break",
            "Scene Break",
            r#"fo:text-align="center" fo:text-indent="0in" fo:keep-with-next="always""#
        ),
        plain("List_20_Item", "List Item", r#"fo:margin-left="0.5in" fo:text-indent="-0.25in""#),
        plain("Title_20_Page", "Title Page", r#"fo:line-height="100%" fo:text-indent="0in""#),
        plain("Header", "Header", r#"fo:line-height="100%" fo:text-indent="0in" fo:text-align="end""#),
        text(&manuscript::running_head(book, title)),
    )
}

/// Automatic styles made as the text needs them: one per distinct set of
/// paragraph or character properties.
#[derive(Default)]
struct Auto {
    defs: String,
    names: HashMap<String, String>,
}

impl Auto {
    fn paragraph(&mut self, parent: &str, props: &str) -> String {
        let key = format!("P|{parent}|{props}");
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        let name = format!("P{}", self.names.len() + 1);
        let _ = write!(
            self.defs,
            r#"<style:style style:name="{name}" style:family="paragraph" style:parent-style-name="{parent}"{props}</style:style>"#
        );
        self.names.insert(key, name.clone());
        name
    }

    fn span(&mut self, run: &Run) -> Option<String> {
        let mut props = String::new();
        if run.bold {
            props.push_str(r#" fo:font-weight="bold""#);
        }
        if run.italic {
            props.push_str(r#" fo:font-style="italic""#);
        }
        if run.underline {
            props.push_str(r#" style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="font-color""#);
        }
        if props.is_empty() {
            return None;
        }
        let key = format!("T|{props}");
        if let Some(name) = self.names.get(&key) {
            return Some(name.clone());
        }
        let name = format!("T{}", self.names.len() + 1);
        let _ = write!(
            self.defs,
            r#"<style:style style:name="{name}" style:family="text"><style:text-properties{props}/></style:style>"#
        );
        self.names.insert(key, name.clone());
        Some(name)
    }
}

/// Paragraph properties for an automatic style; `more` holds extra elements
/// such as tab stops.
fn props(attrs: &str, master: Option<&str>, more: &str) -> String {
    let master = master.map(|m| format!(r#" style:master-page-name="{m}""#)).unwrap_or_default();
    format!(r#"{master}><style:paragraph-properties {attrs}>{more}</style:paragraph-properties>"#)
}

fn content(book: &Book, contact: &Contact, title: &str) -> String {
    let mut auto = Auto::default();
    let mut body = String::new();
    let author = book.author.trim();

    // Title page: name and any contact details top left, word count top
    // right, title and byline halfway down. It uses the master page without
    // the running head.
    let lines = contact.title_page_lines(author);
    let first = auto.paragraph(
        "Title_20_Page",
        &props(
            "",
            Some("Title_20_Page"),
            r#"<style:tab-stops><style:tab-stop style:position="6.5in" style:type="right"/></style:tab-stops>"#,
        ),
    );
    let _ = write!(
        body,
        r#"<text:p text:style-name="{first}">{}<text:tab/>{}</text:p>"#,
        text(lines.first().map_or("", String::as_str)),
        text(&manuscript::approximate_words(book.total_word_count()))
    );
    for line in lines.iter().skip(1) {
        let _ = write!(body, r#"<text:p text:style-name="Title_20_Page">{}</text:p>"#, text(line));
    }
    // Each contact line takes about 0.19", so the title stays halfway down.
    let top = (3.5 - 0.19 * lines.len().saturating_sub(1) as f32).max(1.0);
    let center = auto.paragraph("Title_20_Page", &props(r#"fo:text-align="center" fo:line-height="200%""#, None, ""));
    let title_style = auto.paragraph(
        "Title_20_Page",
        &props(&format!(r#"fo:text-align="center" fo:line-height="200%" fo:margin-top="{top:.2}in""#), None, ""),
    );
    let _ = write!(body, r#"<text:p text:style-name="{title_style}">{}</text:p>"#, text(&title.to_uppercase()));
    if !book.front.subtitle.trim().is_empty() {
        let _ = write!(body, r#"<text:p text:style-name="{center}">{}</text:p>"#, text(book.front.subtitle.trim()));
    }
    let byline = if author.is_empty() { String::new() } else { format!("by {author}") };
    let _ = write!(body, r#"<text:p text:style-name="{center}">{}</text:p>"#, text(&byline));

    let mut first = true;
    for o in manuscript::openings(book) {
        opening(&o, &mut first, &mut auto, &mut body);
    }
    let end = auto.paragraph("Scene_20_Break", &props(r#"fo:margin-top="0.33in""#, None, ""));
    let _ = write!(body, r#"<text:p text:style-name="{end}">END</text:p>"#);

    format!(
        "{XML}<office:document-content {NS}><office:automatic-styles>{}</office:automatic-styles><office:body><office:text>{body}</office:text></office:body></office:document-content>\n",
        auto.defs
    )
}

/// A part or chapter on a new page, its heading about a third of the way
/// down. The first one also switches to the master page with the running
/// head and starts the page numbers at 1.
fn opening(o: &Opening, first: &mut bool, auto: &mut Auto, out: &mut String) {
    let top = if o.kind == OpeningKind::Part { "3in" } else { "2in" };
    let (master, page) = if std::mem::replace(first, false) {
        (Some("Standard"), r#" style:page-number="1""#)
    } else {
        (None, r#" fo:break-before="page""#)
    };
    let (level, style) = if o.kind == OpeningKind::Part { (1, "Heading_20_1") } else { (2, "Heading_20_2") };
    let ((lead_style, lead), title) = match (&o.label, &o.title) {
        (Some(label), title) => (("Chapter_20_Label", label.as_str()), title.as_deref()),
        (None, Some(title)) => ((style, title.as_str()), None),
        (None, None) => (("Chapter_20_Label", ""), None),
    };
    let after = if title.is_some() { "0in" } else { "0.33in" };
    let lead_auto = auto.paragraph(
        lead_style,
        &props(&format!(r#"fo:margin-top="{top}" fo:margin-bottom="{after}"{page}"#), master, ""),
    );
    if lead_style == style {
        let _ = write!(
            out,
            r#"<text:h text:style-name="{lead_auto}" text:outline-level="{level}">{}</text:h>"#,
            text(lead)
        );
    } else {
        let _ = write!(out, r#"<text:p text:style-name="{lead_auto}">{}</text:p>"#, text(lead));
    }
    if let Some(title) = title {
        let title_auto = auto.paragraph(style, &props(r#"fo:margin-bottom="0.33in""#, None, ""));
        let _ = write!(
            out,
            r#"<text:h text:style-name="{title_auto}" text:outline-level="{level}">{}</text:h>"#,
            text(title)
        );
    }
    blocks(&o.blocks, auto, out);
    for child in &o.children {
        opening(child, first, auto, out);
    }
}

fn blocks(blocks: &[Block], auto: &mut Auto, out: &mut String) {
    let mut number = 0;
    for block in blocks {
        if !matches!(block, Block::ListItem { ordered: true, .. }) {
            number = 0;
        }
        match block {
            Block::Paragraph { runs, .. } => {
                let _ = write!(out, r#"<text:p text:style-name="Standard">{}</text:p>"#, spans(runs, auto));
            }
            Block::SceneBreak => {
                out.push_str(r##"<text:p text:style-name="Scene_20_Break">#</text:p>"##);
            }
            Block::Subheading(runs) => {
                let _ = write!(
                    out,
                    r#"<text:h text:style-name="Heading_20_3" text:outline-level="3">{}</text:h>"#,
                    spans(runs, auto)
                );
            }
            Block::SectionTitle(title) => {
                let style = auto.paragraph("Heading_20_3", &props(r#"fo:margin-top="0.33in""#, None, ""));
                let _ =
                    write!(out, r#"<text:h text:style-name="{style}" text:outline-level="3">{}</text:h>"#, text(title));
            }
            Block::ListItem { ordered, runs } => {
                let marker = if *ordered {
                    number += 1;
                    format!("{number}.\t")
                } else {
                    "\u{2022}\t".into()
                };
                let _ = write!(
                    out,
                    r#"<text:p text:style-name="List_20_Item">{}{}</text:p>"#,
                    text(&marker),
                    spans(runs, auto)
                );
            }
        }
    }
}

fn spans(runs: &[Run], auto: &mut Auto) -> String {
    let mut out = String::new();
    for run in runs {
        match auto.span(run) {
            Some(style) => {
                let _ = write!(out, r#"<text:span text:style-name="{style}">{}</text:span>"#, text(&run.text));
            }
            None => out.push_str(&text(&run.text)),
        }
    }
    out
}

/// Text for an ODF paragraph. ODF collapses runs of spaces and drops tabs
/// unless they're written as `<text:s/>` and `<text:tab/>`.
fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut spaces = 0;
    let flush = |out: &mut String, spaces: &mut usize, at_start: bool| {
        if *spaces == 0 {
            return;
        }
        // One ordinary space survives unless it leads the text.
        let literal = usize::from(!at_start);
        out.push_str(&" ".repeat(literal));
        match *spaces - literal {
            0 => {}
            1 => out.push_str("<text:s/>"),
            n => {
                let _ = write!(out, r#"<text:s text:c="{n}"/>"#);
            }
        }
        *spaces = 0;
    };
    for c in s.chars() {
        if c == ' ' {
            spaces += 1;
            continue;
        }
        let at_start = out.is_empty();
        flush(&mut out, &mut spaces, at_start);
        if c == '\t' {
            out.push_str("<text:tab/>");
        } else {
            out.push_str(&escape_xml(&c.to_string()));
        }
    }
    let at_start = out.is_empty();
    flush(&mut out, &mut spaces, at_start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FrontMatter, Node, NodeKind};
    use std::io::Read;

    fn node(id: u64, title: &str, body: &str, kind: NodeKind, children: Vec<Node>) -> Node {
        let mut n: Node = serde_json::from_str(&format!(r#"{{"id":{id},"title":"","body":""}}"#)).unwrap();
        n.title = title.into();
        n.body = body.into();
        n.kind = Some(kind);
        n.children = children;
        n
    }

    fn sample() -> Book {
        let mut book = Book::default();
        book.title = "The Mills & the Plain".into();
        book.author = "Ana de Cervantes".into();
        book.front = FrontMatter { subtitle: "A Novel".into(), ..FrontMatter::default() };
        book.roots = vec![
            node(1, "Prelude", "Before it all.", NodeKind::Matter, vec![]),
            node(
                2,
                "Part One",
                "",
                NodeKind::Part,
                vec![
                    node(3, "The Windmills", "First *line*.\n#\nAfter.\n1. one\n2. two", NodeKind::Chapter, vec![]),
                    node(4, "", "Untitled chapter text.", NodeKind::Chapter, vec![]),
                ],
            ),
        ];
        book
    }

    fn part(bytes: &[u8], name: &str) -> String {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn is_a_valid_opendocument_package() {
        let bytes = build(&sample(), &Contact::default(), "2026-12-03T00:00:00Z").unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name().unwrap(), "mimetype");
        assert_eq!(first.compression(), CompressionMethod::Stored);
        drop(first);
        assert_eq!(&bytes[38..38 + MIMETYPE.len()], MIMETYPE.as_bytes());
        let manifest = part(&bytes, "META-INF/manifest.xml");
        for p in ["content.xml", "styles.xml", "meta.xml"] {
            assert!(manifest.contains(&format!("full-path=\"{p}\"")), "{p}");
        }
        assert!(part(&bytes, "meta.xml").contains("<dc:title>The Mills &amp; the Plain</dc:title>"));
        assert!(part(&bytes, "styles.xml").contains("Cervantes / THE MILLS &amp; THE PLAIN / <text:page-number"));
    }

    #[test]
    fn lays_the_book_out_as_a_manuscript() {
        let contact = Contact { email: "ana@example.com".into(), ..Contact::default() };
        let doc = part(&build(&sample(), &contact, "2026-12-03T00:00:00Z").unwrap(), "content.xml");
        assert!(doc.contains("Ana de Cervantes<text:tab/>about 100 words</text:p>"));
        assert!(doc.contains(r#"<text:p text:style-name="Title_20_Page">ana@example.com</text:p>"#));
        assert!(doc.contains(">THE MILLS &amp; THE PLAIN</text:p>") && doc.contains(">by Ana de Cervantes</text:p>"));
        // The prelude starts the numbered pages; the part and both chapters break to new ones.
        assert_eq!(doc.matches(r#"style:master-page-name="Standard""#).count(), 1);
        assert_eq!(doc.matches(r#"style:page-number="1""#).count(), 1);
        assert_eq!(doc.matches(r#"fo:break-before="page""#).count(), 3);
        assert!(doc.contains(r#"text:outline-level="1">Part One</text:h>"#));
        assert!(
            doc.contains(">CHAPTER 1</text:p>") && doc.contains(r#"text:outline-level="2">The Windmills</text:h>"#)
        );
        assert!(doc.contains(r#"text:outline-level="2">Chapter 2</text:h>"#));
        assert!(doc.contains(r#"First <text:span text:style-name="T"#) && doc.contains(r#"fo:font-style="italic""#));
        assert!(doc.contains(r##"<text:p text:style-name="Scene_20_Break">#</text:p>"##));
        assert!(doc.contains("2.<text:tab/>two</text:p>"));
        assert!(doc.contains(">END</text:p></office:text>"));
    }

    #[test]
    fn keeps_spaces_and_tabs() {
        assert_eq!(text("a  b"), "a <text:s/>b");
        assert_eq!(text("  a   b\tc "), "<text:s text:c=\"2\"/>a <text:s text:c=\"2\"/>b<text:tab/>c ");
        assert_eq!(text("<&>"), "&lt;&amp;&gt;");
    }
}
