//! EPUB 3 export. The book is laid out the way the Format tab previews it:
//! the cover, title page and copyright each get a screen, every part and
//! top-level chapter starts a new file (so a new screen on any reader), and
//! the Book style becomes the stylesheet.

use std::fmt::Write as _;
use std::io::{Cursor, Write};

use base64::Engine;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::manuscript::{self, Block, Opening, OpeningKind, Run, capitalize_opening, escape_xml as esc};
use crate::model::{BodyFont, Book, BookStyle, FirstLine, HeadingAlign, SceneBreak};

/// Write the book as an EPUB file.
pub fn export(book: &Book, path: &std::path::Path) -> std::io::Result<()> {
    let modified = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    std::fs::write(path, build(book, &modified)?)
}

/// One XHTML file in reading order.
struct Doc {
    file: String,
    title: String,
    body: String,
}

/// An entry in the table of contents; parts hold their chapters.
struct TocEntry {
    file: String,
    title: String,
    children: Vec<TocEntry>,
}

/// The EPUB as bytes. `modified` is the required `dcterms:modified` timestamp.
pub fn build(book: &Book, modified: &str) -> std::io::Result<Vec<u8>> {
    let cover = book.front.cover.as_deref().and_then(|b64| base64::engine::general_purpose::STANDARD.decode(b64).ok());
    let title = match book.title.trim() {
        "" => "Untitled",
        t => t,
    };

    let mut docs = Vec::new();
    if cover.is_some() {
        docs.push(Doc {
            file: "cover.xhtml".into(),
            title: "Cover".into(),
            body: format!(r#"<div class="cover"><img src="images/cover.jpg" alt="{}"/></div>"#, esc(title)),
        });
    }
    docs.push(Doc { file: "title.xhtml".into(), title: "Title Page".into(), body: title_page(book, title) });
    docs.push(Doc { file: "copyright.xhtml".into(), title: "Copyright".into(), body: copyright_page(book) });
    let first_text = docs.len();

    let mut text = Vec::new();
    let toc = text_docs(&manuscript::openings(book), &book.style, &mut text);
    docs.extend(text);

    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    // The mimetype must come first and uncompressed, so readers can sniff it.
    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;
    let mut put = |name: &str, bytes: &[u8]| -> std::io::Result<()> {
        zip.start_file(name, deflated)?;
        zip.write_all(bytes)
    };
    put("META-INF/container.xml", CONTAINER.as_bytes())?;
    put("OEBPS/content.opf", package(book, title, modified, &docs, cover.is_some()).as_bytes())?;
    put("OEBPS/nav.xhtml", nav(&docs, &toc, first_text).as_bytes())?;
    put("OEBPS/style.css", stylesheet(&book.style).as_bytes())?;
    if let Some(jpeg) = &cover {
        put("OEBPS/images/cover.jpg", jpeg)?;
    }
    for d in &docs {
        put(&format!("OEBPS/{}", d.file), page(&d.title, &d.body).as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

const CONTAINER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;

fn page(title: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en" xml:lang="en">
<head>
<meta charset="UTF-8"/>
<title>{}</title>
<link rel="stylesheet" type="text/css" href="style.css"/>
</head>
<body>
{body}
</body>
</html>
"#,
        esc(title)
    )
}

/// A stable identifier: the ISBN when there is one, otherwise a UUID derived
/// from the title and author so re-exports replace the same book in a library.
fn identifier(book: &Book, title: &str) -> String {
    let isbn: String = book.front.isbn.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if !isbn.is_empty() {
        return format!("urn:isbn:{isbn}");
    }
    let hash = |seed: u64| {
        // FNV-1a, which is stable across Rust versions unlike DefaultHasher.
        let mut h = 0xcbf2_9ce4_8422_2325 ^ seed;
        for b in title.bytes().chain([0]).chain(book.author.trim().bytes()) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        h
    };
    let (a, b) = (hash(1), hash(2));
    format!(
        "urn:uuid:{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        0x8000 | ((b >> 48) & 0x3fff),
        b & 0xffff_ffff_ffff
    )
}

fn package(book: &Book, title: &str, modified: &str, docs: &[Doc], cover: bool) -> String {
    let f = &book.front;
    let mut meta = format!(
        "    <dc:identifier id=\"book-id\">{}</dc:identifier>\n    <dc:title>{}</dc:title>\n    <dc:language>en</dc:language>\n    <meta property=\"dcterms:modified\">{modified}</meta>\n",
        esc(&identifier(book, title)),
        esc(title)
    );
    let mut line = |tag: &str, value: &str| {
        if !value.trim().is_empty() {
            let _ = writeln!(meta, "    <dc:{tag}>{}</dc:{tag}>", esc(value.trim()));
        }
    };
    line("creator", &book.author);
    line("publisher", &f.publisher);
    line("subject", &book.genre);
    line("rights", book.copyright_text().lines().next().unwrap_or(""));
    if cover {
        meta.push_str("    <meta name=\"cover\" content=\"cover-image\"/>\n");
    }

    let mut manifest = String::from(
        "    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n    <item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n",
    );
    if cover {
        manifest.push_str(
            "    <item id=\"cover-image\" href=\"images/cover.jpg\" media-type=\"image/jpeg\" properties=\"cover-image\"/>\n",
        );
    }
    let mut spine = String::new();
    for (i, d) in docs.iter().enumerate() {
        let _ = writeln!(manifest, "    <item id=\"d{i}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>", d.file);
        let _ = writeln!(spine, "    <itemref idref=\"d{i}\"/>");
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id" xml:lang="en">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
{meta}  </metadata>
  <manifest>
{manifest}  </manifest>
  <spine>
{spine}  </spine>
</package>
"#
    )
}

fn nav(docs: &[Doc], toc: &[TocEntry], first_text: usize) -> String {
    fn list(entries: &[TocEntry], out: &mut String) {
        out.push_str("<ol>\n");
        for e in entries {
            let _ = write!(out, "<li><a href=\"{}\">{}</a>", e.file, esc(&e.title));
            if !e.children.is_empty() {
                out.push('\n');
                list(&e.children, out);
            }
            out.push_str("</li>\n");
        }
        out.push_str("</ol>\n");
    }
    let mut body = String::from("<nav epub:type=\"toc\" id=\"toc\">\n<h1>Contents</h1>\n");
    list(toc, &mut body);
    body.push_str("</nav>\n<nav epub:type=\"landmarks\" hidden=\"\">\n<ol>\n");
    if docs[0].file == "cover.xhtml" {
        body.push_str("<li><a epub:type=\"cover\" href=\"cover.xhtml\">Cover</a></li>\n");
    }
    body.push_str("<li><a epub:type=\"titlepage\" href=\"title.xhtml\">Title Page</a></li>\n");
    if let Some(d) = docs.get(first_text) {
        let _ = writeln!(body, "<li><a epub:type=\"bodymatter\" href=\"{}\">Start</a></li>", d.file);
    }
    body.push_str("</ol>\n</nav>");
    page("Contents", &body)
}

fn stylesheet(style: &BookStyle) -> String {
    let family = match style.body_font {
        BodyFont::Serif => "serif",
        BodyFont::Sans => "sans-serif",
    };
    let heading_align = match style.heading_align {
        HeadingAlign::Center => "center",
        HeadingAlign::Left => "left",
    };
    let text_align = if style.justify { "justify" } else { "left" };
    let first_indent = if style.first_line == FirstLine::Indent { "1.5em" } else { "0" };
    format!(
        "body {{ font-family: {family}; line-height: 1.45; margin: 0; }}
p {{ margin: 0; text-indent: 1.5em; text-align: {text_align}; hyphens: auto; -webkit-hyphens: auto; widows: 2; orphans: 2; }}
p.first {{ text-indent: {first_indent}; }}
h1, h2, h3, .label {{ font-weight: bold; page-break-after: avoid; break-after: avoid; hyphens: none; -webkit-hyphens: none; }}
.label {{ font-weight: normal; font-size: 0.8em; letter-spacing: 0.15em; text-align: {heading_align}; text-indent: 0; margin: 3em 0 0.3em; opacity: 0.7; }}
h1.chapter {{ font-size: 1.5em; text-align: {heading_align}; margin: 0 0 1.6em; }}
.label + h1.chapter {{ margin-top: 0; }}
section > h1.chapter:first-child {{ margin-top: 3em; }}
h1.part {{ font-size: 1.7em; text-align: {heading_align}; margin: 30% 0 1.6em; }}
h2.section {{ font-size: 1.15em; margin: 1.7em 0 0.6em; }}
h3 {{ font-size: 1.1em; margin: 1.45em 0 0.45em; }}
p.break {{ text-align: center; text-indent: 0; margin: 0.7em 0; white-space: pre; }}
ul, ol {{ margin: 0.5em 0; padding-left: 1.5em; }}
li {{ text-align: {text_align}; }}
.title-page {{ text-align: center; }}
.title-page h1 {{ font-size: 2em; margin: 20% 0 0.3em; }}
.title-page .subtitle {{ font-size: 1.1em; opacity: 0.7; margin: 0; }}
.title-page .author {{ font-size: 1.2em; letter-spacing: 0.06em; margin: 25% 0 0; }}
.title-page .publisher {{ font-size: 0.8em; letter-spacing: 0.06em; opacity: 0.7; margin: 25% 0 0; }}
.title-page p, .copyright p {{ text-indent: 0; text-align: center; }}
.copyright {{ font-size: 0.72em; margin-top: 50%; }}
.copyright p {{ text-align: left; margin: 0 0 1em; }}
.cover {{ text-align: center; margin: 0; padding: 0; }}
.cover img {{ max-width: 100%; max-height: 100vh; }}
"
    )
}

fn title_page(book: &Book, title: &str) -> String {
    let mut out = format!("<section class=\"title-page\" epub:type=\"titlepage\">\n<h1>{}</h1>\n", esc(title));
    let mut line = |class: &str, text: &str| {
        if !text.trim().is_empty() {
            let _ = writeln!(out, "<p class=\"{class}\">{}</p>", esc(text.trim()));
        }
    };
    line("subtitle", &book.front.subtitle);
    line("author", &book.author);
    line("publisher", &book.front.publisher);
    out.push_str("</section>");
    out
}

fn copyright_page(book: &Book) -> String {
    let mut out = String::from("<section class=\"copyright\" epub:type=\"copyright-page\">\n");
    for para in book.copyright_text().split("\n\n").filter(|p| !p.trim().is_empty()) {
        let lines: Vec<String> = para.trim().lines().map(esc).collect();
        let _ = writeln!(out, "<p>{}</p>", lines.join("<br/>"));
    }
    out.push_str("</section>");
    out
}

/// One XHTML file per part and top-level chapter, numbered in reading order,
/// and the table of contents that links them.
fn text_docs(openings: &[Opening], style: &BookStyle, docs: &mut Vec<Doc>) -> Vec<TocEntry> {
    let mut toc = Vec::new();
    for o in openings {
        let file = format!("text{:03}.xhtml", docs.len() + 1);
        let mut body = String::new();
        let epub_type = match o.kind {
            OpeningKind::Part => " epub:type=\"part\"",
            OpeningKind::Chapter => " epub:type=\"chapter\"",
            OpeningKind::Front => " epub:type=\"frontmatter\"",
            OpeningKind::Back => " epub:type=\"backmatter\"",
        };
        let _ = writeln!(body, "<section{epub_type}>");
        if let Some(l) = &o.label {
            let _ = writeln!(body, "<p class=\"label\">{}</p>", esc(l));
        }
        if let Some(t) = &o.title {
            let class = if o.kind == OpeningKind::Part { "part" } else { "chapter" };
            let _ = writeln!(body, "<h1 class=\"{class}\">{}</h1>", esc(t));
        }
        blocks_xhtml(&o.blocks, style, &mut body);
        body.push_str("</section>");
        docs.push(Doc { file: file.clone(), title: o.contents_title.clone(), body });
        let children = text_docs(&o.children, style, docs);
        toc.push(TocEntry { file, title: o.contents_title.clone(), children });
    }
    toc
}

fn blocks_xhtml(blocks: &[Block], style: &BookStyle, out: &mut String) {
    let mut list: Option<&str> = None;
    for block in blocks {
        let item = match block {
            Block::ListItem { ordered: true, .. } => Some("ol"),
            Block::ListItem { ordered: false, .. } => Some("ul"),
            _ => None,
        };
        if list != item {
            if let Some(tag) = list.take() {
                let _ = writeln!(out, "</{tag}>");
            }
            if let Some(tag) = item {
                let _ = writeln!(out, "<{tag}>");
                list = Some(tag);
            }
        }
        match block {
            Block::ListItem { runs, .. } => {
                let _ = writeln!(out, "<li>{}</li>", inline(runs));
            }
            Block::SceneBreak => {
                let symbol = match style.scene_break {
                    SceneBreak::Blank => "\u{a0}",
                    b => b.symbol(),
                };
                let _ = writeln!(out, "<p class=\"break\" role=\"separator\">{}</p>", esc(symbol));
            }
            Block::Subheading(runs) => {
                let _ = writeln!(out, "<h3>{}</h3>", inline(runs));
            }
            Block::SectionTitle(title) => {
                let _ = writeln!(out, "<h2 class=\"section\">{}</h2>", esc(title));
            }
            Block::Paragraph { runs, first: false } => {
                let _ = writeln!(out, "<p>{}</p>", inline(runs));
            }
            Block::Paragraph { runs, first: true } => {
                let mut runs = runs.clone();
                if style.first_line == FirstLine::FlushCaps {
                    capitalize_opening(&mut runs);
                }
                let _ = writeln!(out, "<p class=\"first\">{}</p>", inline(&runs));
            }
        }
    }
    if let Some(tag) = list {
        let _ = writeln!(out, "</{tag}>");
    }
}

/// Text runs as XHTML, with their bold, italic and underline.
fn inline(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        let tags: Vec<&str> = [(run.bold, "strong"), (run.italic, "em"), (run.underline, "u")]
            .into_iter()
            .filter_map(|(on, tag)| on.then_some(tag))
            .collect();
        for tag in &tags {
            let _ = write!(out, "<{tag}>");
        }
        out.push_str(&esc(&run.text));
        for tag in tags.iter().rev() {
            let _ = write!(out, "</{tag}>");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ChapterHeading, FrontMatter, Node, NodeId, NodeKind};
    use std::io::Read;

    fn node(id: NodeId, title: &str, body: &str, kind: NodeKind, children: Vec<Node>) -> Node {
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
        book.author = "Ana Cervantes".into();
        book.front = FrontMatter { subtitle: "A Novel".into(), ..FrontMatter::default() };
        book.roots = vec![
            node(1, "Prelude", "Before it all.", NodeKind::Front, vec![]),
            node(
                2,
                "Part One",
                "",
                NodeKind::Part,
                vec![
                    node(
                        3,
                        "The Windmills",
                        "First *line* here.\nSecond **bold** line.\n#\nAfter the <break>.",
                        NodeKind::Chapter,
                        vec![node(4, "A Scene", "- one\n- two\n1. first", NodeKind::Chapter, vec![])],
                    ),
                    node(5, "", "Untitled chapter text.", NodeKind::Chapter, vec![]),
                ],
            ),
        ];
        book
    }

    fn files(bytes: &[u8]) -> Vec<(String, String)> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut f = zip.by_index(i).unwrap();
                let mut s = String::new();
                let name = f.name().unwrap().to_string();
                if name.ends_with(".jpg") {
                    s.push_str("<jpeg>");
                } else {
                    f.read_to_string(&mut s).unwrap();
                }
                (name, s)
            })
            .collect()
    }

    fn file<'a>(files: &'a [(String, String)], name: &str) -> &'a str {
        &files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name}")).1
    }

    #[test]
    fn starts_with_an_uncompressed_mimetype() {
        let bytes = build(&sample(), "2026-12-03T00:00:00Z").unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name().unwrap(), "mimetype");
        assert_eq!(first.compression(), CompressionMethod::Stored);
        assert_eq!(&bytes[30..38], b"mimetype");
    }

    #[test]
    fn each_part_and_top_level_chapter_gets_its_own_file() {
        let f = files(&build(&sample(), "2026-12-03T00:00:00Z").unwrap());
        let opf = file(&f, "OEBPS/content.opf");
        assert!(opf.contains("<dc:title>The Mills &amp; the Plain</dc:title>"));
        assert!(opf.contains("<dc:creator>Ana Cervantes</dc:creator>"));
        assert!(opf.contains("2026-12-03T00:00:00Z"));
        // Title, copyright, prelude, part, two chapters; the nested scene stays in its chapter.
        assert_eq!(opf.matches("<itemref").count(), 6);
        assert!(!opf.contains("cover-image"));

        let prelude = file(&f, "OEBPS/text001.xhtml");
        assert!(prelude.contains("<h1 class=\"chapter\">Prelude</h1>"));
        assert!(!prelude.contains("label"), "front matter isn't numbered");
        assert!(file(&f, "OEBPS/text002.xhtml").contains("<h1 class=\"part\">Part One</h1>"));

        let chapter = file(&f, "OEBPS/text003.xhtml");
        assert!(chapter.contains("<p class=\"label\">CHAPTER 1</p>\n<h1 class=\"chapter\">The Windmills</h1>"));
        assert!(chapter.contains("<p class=\"first\">First <em>line</em> here.</p>"));
        assert!(chapter.contains("<p>Second <strong>bold</strong> line.</p>"));
        assert!(chapter.contains(
            "<p class=\"break\" role=\"separator\">*      *      *</p>\n<p class=\"first\">After the &lt;break&gt;.</p>"
        ));
        assert!(chapter.contains(
            "<h2 class=\"section\">A Scene</h2>\n<ul>\n<li>one</li>\n<li>two</li>\n</ul>\n<ol>\n<li>first</li>\n</ol>"
        ));

        assert!(file(&f, "OEBPS/text004.xhtml").contains("<h1 class=\"chapter\">Chapter 2</h1>"));

        let nav = file(&f, "OEBPS/nav.xhtml");
        assert!(nav.contains(
            "<a href=\"text002.xhtml\">Part One</a>\n<ol>\n<li><a href=\"text003.xhtml\">Chapter 1: The Windmills</a>"
        ));
        assert!(nav.contains("epub:type=\"bodymatter\" href=\"text001.xhtml\""));
        // Every link in the contents must be a file in the reading order (epubcheck RSC-011).
        for href in nav.split("href=\"").skip(1).map(|h| &h[..h.find('"').unwrap()]).filter(|h| h.ends_with(".xhtml")) {
            assert!(opf.contains(&format!("href=\"{href}\" media-type=\"application/xhtml+xml\"/>")), "{href}");
        }
    }

    #[test]
    fn follows_the_book_style() {
        let mut book = sample();
        book.style.chapter_heading = ChapterHeading::TitleOnly;
        book.style.first_line = FirstLine::FlushCaps;
        book.style.scene_break = SceneBreak::Blank;
        book.style.justify = true;
        book.style.heading_align = HeadingAlign::Left;
        let f = files(&build(&book, "2026-12-03T00:00:00Z").unwrap());
        let chapter = file(&f, "OEBPS/text003.xhtml");
        assert!(!chapter.contains("CHAPTER 1"));
        assert!(chapter.contains("<p class=\"first\">FIRST <em>LINE</em> HERE.</p>"));
        assert!(chapter.contains("<p class=\"break\" role=\"separator\">\u{a0}</p>"));
        let css = file(&f, "OEBPS/style.css");
        assert!(css.contains("text-align: justify"));
        assert!(css.contains("h1.chapter { font-size: 1.5em; text-align: left;"));
    }

    #[test]
    fn includes_the_cover_title_page_and_copyright() {
        let mut book = sample();
        book.front.cover = Some(base64::engine::general_purpose::STANDARD.encode([0xff, 0xd8, 0xff, 0xd9]));
        book.front.isbn = "978-0-00-000000-2".into();
        let f = files(&build(&book, "2026-12-03T00:00:00Z").unwrap());
        let opf = file(&f, "OEBPS/content.opf");
        assert!(opf.contains("properties=\"cover-image\""));
        assert!(opf.contains("urn:isbn:9780000000002"));
        assert!(opf.contains("<itemref idref=\"d0\"/>") && file(&f, "OEBPS/cover.xhtml").contains("images/cover.jpg"));
        assert_eq!(file(&f, "OEBPS/images/cover.jpg"), "<jpeg>");
        let title = file(&f, "OEBPS/title.xhtml");
        assert!(title.contains("<h1>The Mills &amp; the Plain</h1>") && title.contains("A Novel"));
        assert!(file(&f, "OEBPS/copyright.xhtml").contains("All rights reserved."));
    }

    #[test]
    fn the_identifier_is_stable_without_an_isbn() {
        let book = sample();
        let id = identifier(&book, "The Mills & the Plain");
        assert_eq!(id, identifier(&book, "The Mills & the Plain"));
        assert!(id.starts_with("urn:uuid:") && id.len() == 45, "{id}");
        assert_ne!(id, identifier(&book, "Another Book"));
    }
}
