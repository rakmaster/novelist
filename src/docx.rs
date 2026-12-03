//! Word (DOCX) export in standard manuscript format, the layout agents and
//! editors expect: 12 pt Times New Roman, double-spaced, half-inch paragraph
//! indents, one-inch margins, a title page with the author's name and an
//! approximate word count, "Surname / TITLE / page" at the top of each page,
//! each part and chapter on a new page, and "#" for scene breaks. It
//! deliberately ignores the Book style, which is for the published ebook.

use std::fmt::Write as _;
use std::io::{Cursor, Write};

use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::contact::Contact;
use crate::manuscript::{self, Block, Opening, OpeningKind, Run, escape_xml as esc};
use crate::model::Book;

/// Write the book as a Word document.
pub fn export(book: &Book, contact: &Contact, path: &std::path::Path) -> std::io::Result<()> {
    let modified = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    std::fs::write(path, build(book, contact, &modified)?)
}

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// Twentieths of a point: one inch.
const INCH: u32 = 1440;

/// The document as bytes. `modified` is the timestamp in its properties.
pub fn build(book: &Book, contact: &Contact, modified: &str) -> std::io::Result<Vec<u8>> {
    let title = match book.title.trim() {
        "" => "Untitled",
        t => t,
    };
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut put = |name: &str, text: &str| -> std::io::Result<()> {
        zip.start_file(name, options)?;
        zip.write_all(text.as_bytes())
    };
    put("[Content_Types].xml", CONTENT_TYPES)?;
    put("_rels/.rels", ROOT_RELS)?;
    put("word/_rels/document.xml.rels", DOCUMENT_RELS)?;
    put("word/document.xml", &document(book, contact, title))?;
    put("word/styles.xml", &styles())?;
    put(
        "word/settings.xml",
        &format!(
            r#"{XML}<w:settings xmlns:w="{W}"><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>"#
        ),
    )?;
    put("word/header1.xml", &header(book, title))?;
    put("docProps/core.xml", &core(book, title, modified))?;
    put(
        "docProps/app.xml",
        &format!(
            r#"{XML}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Wordmill</Application></Properties>"#
        ),
    )?;
    Ok(zip.finish()?.into_inner())
}

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
<Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>
<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>
<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>
<Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>
</Types>
"#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/>
</Relationships>
"#;

const DOCUMENT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>
<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>
</Relationships>
"#;

/// Body text is double-spaced with half-inch first-line indents; headings
/// stay 12 pt and plain, as manuscripts have no display type. The headings
/// still use Word's heading styles so the navigation pane lists chapters.
fn styles() -> String {
    let heading = |id: &str, name: &str, level: u8| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:jc w:val="center"/><w:ind w:firstLine="0"/><w:outlineLvl w:val="{level}"/></w:pPr></w:style>"#
        )
    };
    let plain = |id: &str, name: &str, ppr: &str| {
        format!(
            r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="{id}"><w:name w:val="{name}"/><w:basedOn w:val="Normal"/><w:pPr>{ppr}</w:pPr></w:style>"#
        )
    };
    format!(
        r#"{XML}<w:styles xmlns:w="{W}">
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:eastAsia="Times New Roman" w:cs="Times New Roman"/><w:sz w:val="24"/><w:szCs w:val="24"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="0" w:line="480" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/><w:pPr><w:widowControl/><w:spacing w:after="0" w:line="480" w:lineRule="auto"/><w:ind w:firstLine="720"/></w:pPr></w:style>
{}
{}
{}
{}
{}
{}
{}
</w:styles>
"#,
        heading("Heading1", "heading 1", 0),
        heading("Heading2", "heading 2", 1),
        heading("Heading3", "heading 3", 2),
        plain("ChapterLabel", "Chapter Label", r#"<w:keepNext/><w:jc w:val="center"/><w:ind w:firstLine="0"/>"#),
        plain("SceneBreak", "Scene Break", r#"<w:keepNext/><w:jc w:val="center"/><w:ind w:firstLine="0"/>"#),
        plain("ListItem", "List Item", r#"<w:ind w:left="720" w:hanging="360"/>"#),
        plain("TitlePage", "Title Page", r#"<w:spacing w:line="240" w:lineRule="auto"/><w:ind w:firstLine="0"/>"#),
    )
}

fn header(book: &Book, title: &str) -> String {
    let mut slug = String::new();
    if let Some(surname) = book.author.split_whitespace().last() {
        slug.push_str(surname);
        slug.push_str(" / ");
    }
    slug.push_str(&title.to_uppercase());
    slug.push_str(" / ");
    format!(
        r#"{XML}<w:hdr xmlns:w="{W}"><w:p><w:pPr><w:jc w:val="right"/><w:spacing w:line="240" w:lineRule="auto"/><w:ind w:firstLine="0"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p></w:hdr>"#,
        esc(&slug)
    )
}

fn core(book: &Book, title: &str, modified: &str) -> String {
    format!(
        r#"{XML}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>{}</dc:title><dc:creator>{}</dc:creator><dcterms:modified xsi:type="dcterms:W3CDTF">{modified}</dcterms:modified></cp:coreProperties>"#,
        esc(title),
        esc(book.author.trim())
    )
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

fn document(book: &Book, contact: &Contact, title: &str) -> String {
    let mut body = String::new();
    let author = book.author.trim();

    // Title page: name and any contact details top left, word count top
    // right, title and byline halfway down.
    let page_width = 12240 - 2 * INCH;
    let lines = contact.title_page_lines(author);
    let _ = write!(
        body,
        r#"<w:p><w:pPr><w:pStyle w:val="TitlePage"/><w:tabs><w:tab w:val="right" w:pos="{page_width}"/></w:tabs></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:r><w:tab/><w:t>{}</w:t></w:r></w:p>"#,
        esc(lines.first().map_or("", String::as_str)),
        approximate_words(book.total_word_count())
    );
    for line in lines.iter().skip(1) {
        let _ = write!(
            body,
            r#"<w:p><w:pPr><w:pStyle w:val="TitlePage"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            esc(line)
        );
    }
    // Each contact line takes about 0.19", so the title stays halfway down.
    let extra = u32::try_from(lines.len().saturating_sub(1)).unwrap_or(0);
    let _ = write!(
        body,
        r#"<w:p><w:pPr><w:pStyle w:val="TitlePage"/><w:spacing w:before="{}" w:line="480" w:lineRule="auto"/><w:jc w:val="center"/></w:pPr><w:r><w:t>{}</w:t></w:r></w:p>"#,
        (INCH * 7 / 2).saturating_sub(extra * 276).max(INCH),
        esc(&title.to_uppercase())
    );
    if !book.front.subtitle.trim().is_empty() {
        let _ = write!(
            body,
            r#"<w:p><w:pPr><w:pStyle w:val="TitlePage"/><w:spacing w:line="480" w:lineRule="auto"/><w:jc w:val="center"/></w:pPr><w:r><w:t>{}</w:t></w:r></w:p>"#,
            esc(book.front.subtitle.trim())
        );
    }
    // The section break ends the title page, which has no running header;
    // page numbers count from the first page of text.
    let byline = if author.is_empty() { String::new() } else { format!("by {author}") };
    let _ = write!(
        body,
        r#"<w:p><w:pPr><w:pStyle w:val="TitlePage"/><w:spacing w:line="480" w:lineRule="auto"/><w:jc w:val="center"/>{}</w:pPr><w:r><w:t>{}</w:t></w:r></w:p>"#,
        section(false),
        esc(&byline)
    );

    let mut first = true;
    for o in manuscript::openings(book) {
        opening(&o, &mut first, &mut body);
    }
    let _ = write!(
        body,
        r#"<w:p><w:pPr><w:pStyle w:val="SceneBreak"/><w:spacing w:before="480"/></w:pPr><w:r><w:t>END</w:t></w:r></w:p>"#
    );
    body.push_str(&section(true));

    format!("{XML}<w:document xmlns:w=\"{W}\" xmlns:r=\"{R}\"><w:body>{body}</w:body></w:document>\n")
}

/// Page size and margins (US Letter, one inch), with the running header and
/// page numbers starting at 1 for the text.
fn section(text: bool) -> String {
    let header = if text { r#"<w:headerReference w:type="default" r:id="rId3"/>"# } else { "" };
    let numbering = if text { r#"<w:pgNumType w:start="1"/>"# } else { "" };
    format!(
        r#"<w:sectPr>{header}<w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="{INCH}" w:right="{INCH}" w:bottom="{INCH}" w:left="{INCH}" w:header="720" w:footer="720" w:gutter="0"/>{numbering}</w:sectPr>"#
    )
}

/// A part or chapter: a new page (except right after the title page's
/// section break), its heading about a third of the way down, then its text.
fn opening(o: &Opening, first: &mut bool, out: &mut String) {
    let page_break = if std::mem::replace(first, false) { "" } else { "<w:pageBreakBefore/>" };
    let top = if o.kind == OpeningKind::Part { INCH * 3 } else { INCH * 2 };
    let style = if o.kind == OpeningKind::Part { "Heading1" } else { "Heading2" };
    let ((lead_style, lead), title) = match (&o.label, &o.title) {
        (Some(label), title) => (("ChapterLabel", label.as_str()), title.as_deref()),
        (None, Some(title)) => ((style, title.as_str()), None),
        (None, None) => (("ChapterLabel", ""), None),
    };
    let after = if title.is_some() { 0 } else { 480 };
    let _ = write!(
        out,
        r#"<w:p><w:pPr><w:pStyle w:val="{lead_style}"/>{page_break}<w:spacing w:before="{top}" w:after="{after}"/></w:pPr>{}</w:p>"#,
        text_runs(&[plain(lead)])
    );
    if let Some(title) = title {
        let _ = write!(
            out,
            r#"<w:p><w:pPr><w:pStyle w:val="{style}"/><w:spacing w:after="480"/></w:pPr>{}</w:p>"#,
            text_runs(&[plain(title)])
        );
    }
    blocks(&o.blocks, out);
    for child in &o.children {
        opening(child, first, out);
    }
}

fn blocks(blocks: &[Block], out: &mut String) {
    let mut number = 0;
    for block in blocks {
        if !matches!(block, Block::ListItem { ordered: true, .. }) {
            number = 0;
        }
        match block {
            Block::Paragraph { runs, .. } => paragraph(None, runs, out),
            Block::SceneBreak => paragraph(Some("SceneBreak"), &[plain("#")], out),
            Block::Subheading(runs) => {
                let _ = write!(out, r#"<w:p><w:pPr><w:pStyle w:val="Heading3"/></w:pPr>{}</w:p>"#, text_runs(runs));
            }
            Block::SectionTitle(title) => {
                let _ = write!(
                    out,
                    r#"<w:p><w:pPr><w:pStyle w:val="Heading3"/><w:spacing w:before="480"/></w:pPr>{}</w:p>"#,
                    text_runs(&[plain(title)])
                );
            }
            Block::ListItem { ordered, runs } => {
                let marker = if *ordered {
                    number += 1;
                    format!("{number}.\t")
                } else {
                    "\u{2022}\t".into()
                };
                let mut all = vec![plain(&marker)];
                all.extend(runs.iter().cloned());
                paragraph(Some("ListItem"), &all, out);
            }
        }
    }
}

fn plain(text: &str) -> Run {
    Run { text: text.into(), ..Run::default() }
}

fn paragraph(style: Option<&str>, runs: &[Run], out: &mut String) {
    let ppr = style.map(|s| format!(r#"<w:pPr><w:pStyle w:val="{s}"/></w:pPr>"#)).unwrap_or_default();
    let _ = write!(out, "<w:p>{ppr}{}</w:p>", text_runs(runs));
}

fn text_runs(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        let mut rpr = String::new();
        if run.bold {
            rpr.push_str("<w:b/>");
        }
        if run.italic {
            rpr.push_str("<w:i/>");
        }
        if run.underline {
            rpr.push_str(r#"<w:u w:val="single"/>"#);
        }
        if !rpr.is_empty() {
            rpr = format!("<w:rPr>{rpr}</w:rPr>");
        }
        // A tab in a list marker becomes a real tab; everything else is text.
        for (i, piece) in run.text.split('\t').enumerate() {
            let _ = write!(out, "<w:r>{rpr}");
            if i > 0 {
                out.push_str("<w:tab/>");
            }
            if !piece.is_empty() {
                let _ = write!(out, r#"<w:t xml:space="preserve">{}</w:t>"#, esc(piece));
            }
            out.push_str("</w:r>");
        }
    }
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
    fn word_counts_are_rounded_like_a_manuscript() {
        assert_eq!(approximate_words(0), "about 100 words");
        assert_eq!(approximate_words(4_349), "about 4,300 words");
        assert_eq!(approximate_words(81_520), "about 82,000 words");
        assert_eq!(approximate_words(1_234_567), "about 1,235,000 words");
    }

    #[test]
    fn has_the_parts_word_needs() {
        let bytes = build(&sample(), &Contact::default(), "2026-12-03T00:00:00Z").unwrap();
        let types = part(&bytes, "[Content_Types].xml");
        for p in
            ["/word/document.xml", "/word/styles.xml", "/word/settings.xml", "/word/header1.xml", "/docProps/core.xml"]
        {
            assert!(types.contains(&format!("PartName=\"{p}\"")), "{p}");
            part(&bytes, &p[1..]);
        }
        assert!(part(&bytes, "docProps/core.xml").contains("<dc:title>The Mills &amp; the Plain</dc:title>"));
        assert!(part(&bytes, "word/header1.xml").contains("Cervantes / THE MILLS &amp; THE PLAIN / </w:t>"));
    }

    #[test]
    fn puts_contact_details_under_the_name() {
        let contact =
            Contact { legal_name: "Ana Saavedra".into(), email: "ana@example.com".into(), ..Contact::default() };
        let doc = part(&build(&sample(), &contact, "2026-12-03T00:00:00Z").unwrap(), "word/document.xml");
        assert!(doc.contains("Ana Saavedra</w:t></w:r><w:r><w:tab/><w:t>about 100 words"));
        assert!(
            doc.contains(
                r#"<w:pStyle w:val="TitlePage"/></w:pPr><w:r><w:t xml:space="preserve">ana@example.com</w:t>"#
            )
        );
        assert!(doc.contains("<w:t>by Ana de Cervantes</w:t>"), "the byline keeps the author name");
        assert!(doc.contains(r#"w:before="4764""#), "the title moves up a line");
    }

    #[test]
    fn lays_the_book_out_as_a_manuscript() {
        let doc = part(&build(&sample(), &Contact::default(), "2026-12-03T00:00:00Z").unwrap(), "word/document.xml");
        // Title page.
        assert!(doc.contains("Ana de Cervantes</w:t></w:r><w:r><w:tab/><w:t>about 100 words</w:t>"));
        assert!(doc.contains("<w:t>THE MILLS &amp; THE PLAIN</w:t>") && doc.contains("<w:t>by Ana de Cervantes</w:t>"));
        // Prelude follows the title page's section break; the part and both chapters start new pages.
        assert_eq!(doc.matches("<w:pageBreakBefore/>").count(), 3);
        assert_eq!(doc.matches("<w:sectPr>").count(), 2);
        assert!(doc.contains(r#"<w:pStyle w:val="Heading1"/><w:pageBreakBefore/>"#));
        assert!(doc.contains(">CHAPTER 1</w:t>") && doc.contains(">The Windmills</w:t>"));
        assert!(doc.contains(">Chapter 2</w:t>"));
        assert!(doc.contains(r#"<w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">line</w:t></w:r>"#));
        assert!(doc.contains(r#"<w:pStyle w:val="SceneBreak"/></w:pPr><w:r><w:t xml:space="preserve">#</w:t>"#));
        assert!(doc.contains(r#"<w:t xml:space="preserve">2.</w:t></w:r><w:r><w:tab/>"#));
        assert!(doc.ends_with("<w:t>END</w:t></w:r></w:p><w:sectPr><w:headerReference w:type=\"default\" r:id=\"rId3\"/><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/><w:pgNumType w:start=\"1\"/></w:sectPr></w:body></w:document>\n"));
    }
}
