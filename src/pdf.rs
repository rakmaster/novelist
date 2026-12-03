//! PDF export: a reading copy (Letter or A4, with the cover) or a print-ready
//! interior for print-on-demand trim sizes (no cover, mirrored margins,
//! running heads). Pages are laid out by the same code as the Format tab,
//! with the same embedded fonts, so the PDF matches the preview's line
//! breaks and headings; only the page size and margins differ.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use eframe::egui::{self, FontFamily, FontId, Galley, TextFormat, text::LayoutJob, vec2};
use krilla::Document;
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule};
use krilla::text::{Font, TextDirection};

use crate::model::Book;
use crate::pages::{self, Page, PageKind};

const POINTS_PER_INCH: f32 = 72.0;

/// The page sizes on offer: two reading-copy sizes, and the common trim
/// sizes for print-on-demand novels (Amazon KDP, IngramSpark).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PageSize {
    #[default]
    Letter,
    A4,
    Trim5x8,
    Trim525x8,
    Trim55x85,
    Trim6x9,
}

impl PageSize {
    pub const ALL: [PageSize; 6] = [
        PageSize::Letter,
        PageSize::A4,
        PageSize::Trim5x8,
        PageSize::Trim525x8,
        PageSize::Trim55x85,
        PageSize::Trim6x9,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PageSize::Letter => "Letter, reading copy",
            PageSize::A4 => "A4, reading copy",
            PageSize::Trim5x8 => "5 × 8 in, print",
            PageSize::Trim525x8 => "5.25 × 8 in, print",
            PageSize::Trim55x85 => "5.5 × 8.5 in, print",
            PageSize::Trim6x9 => "6 × 9 in, print",
        }
    }

    pub fn is_print(self) -> bool {
        !matches!(self, PageSize::Letter | PageSize::A4)
    }
}

/// How a PDF is laid out. It's plain data, so a layout can later be saved
/// and offered as a template. Lengths are in inches, the font size in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfLayout {
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
    pub margin_top: f32,
    pub margin_bottom: f32,
    /// The margin at the spine. Without `mirrored`, it's the left margin.
    pub margin_inside: f32,
    pub margin_outside: f32,
    /// Swap the inside and outside margins on left-hand pages, as a printed
    /// book needs.
    pub mirrored: bool,
    pub cover: bool,
    /// The author on left-hand pages and the title on right-hand pages.
    pub running_heads: bool,
    pub page_numbers: bool,
    /// Add a blank page where needed so every part and chapter starts on a
    /// right-hand page.
    pub chapters_on_right: bool,
}

impl PdfLayout {
    /// The standard layout for a page size.
    pub fn new(size: PageSize) -> Self {
        let reading = |width, height| PdfLayout {
            width,
            height,
            font_size: 13.0,
            margin_top: 1.0,
            margin_bottom: 1.0,
            margin_inside: 1.0,
            margin_outside: 1.0,
            mirrored: false,
            cover: true,
            running_heads: false,
            page_numbers: true,
            chapters_on_right: false,
        };
        // Gutters suit a novel of 150 to 400 pages; Crimson Text is small on
        // the body, so it's set a little larger than a typical 11 pt.
        let print = |width, height, font_size, inside, outside| PdfLayout {
            width,
            height,
            font_size,
            margin_top: 0.75,
            margin_bottom: 0.75,
            margin_inside: inside,
            margin_outside: outside,
            mirrored: true,
            cover: false,
            running_heads: true,
            page_numbers: true,
            chapters_on_right: false,
        };
        match size {
            PageSize::Letter => reading(8.5, 11.0),
            PageSize::A4 => reading(8.27, 11.69),
            PageSize::Trim5x8 => print(5.0, 8.0, 11.5, 0.75, 0.5),
            PageSize::Trim525x8 => print(5.25, 8.0, 11.5, 0.75, 0.5),
            PageSize::Trim55x85 => print(5.5, 8.5, 12.0, 0.8, 0.55),
            PageSize::Trim6x9 => print(6.0, 9.0, 12.0, 0.875, 0.625),
        }
    }
}

/// Lay out the book and write it as a PDF.
pub fn export(ctx: &egui::Context, book: &Book, layout: &PdfLayout, path: &std::path::Path) -> std::io::Result<()> {
    std::fs::write(path, build(ctx, book, layout)?)
}

/// One physical page of the PDF.
enum Sheet<'a> {
    Cover,
    Page(&'a Page),
    Blank,
}

pub fn build(ctx: &egui::Context, book: &Book, layout: &PdfLayout) -> std::io::Result<Vec<u8>> {
    let pt = |inches: f32| inches * POINTS_PER_INCH;
    let page = vec2(pt(layout.width), pt(layout.height));
    // The text block is the same size on every page; only its left edge
    // moves when the margins are mirrored.
    let margin = vec2(
        pt(layout.margin_inside + layout.margin_outside) / 2.0,
        pt(layout.margin_top + layout.margin_bottom) / 2.0,
    );
    let laid = pages::paginate_page(ctx, book, page, margin, layout.font_size);
    let cover = layout
        .cover
        .then_some(book.front.cover.as_deref())
        .flatten()
        .and_then(|b64| base64::engine::general_purpose::STANDARD.decode(b64).ok())
        .and_then(|jpeg| Image::from_jpeg(jpeg.into(), true).ok());

    let mut sheets = Vec::new();
    for p in &laid.pages {
        match p.kind {
            PageKind::Cover if cover.is_some() => sheets.push(Sheet::Cover),
            PageKind::Cover => {}
            PageKind::Body(_) if layout.chapters_on_right && p.opens && sheets.len() % 2 == 1 => {
                sheets.push(Sheet::Blank);
                sheets.push(Sheet::Page(p));
            }
            _ => sheets.push(Sheet::Page(p)),
        }
    }

    let title = match book.title.trim() {
        "" => "Untitled",
        t => t,
    };
    let mut fonts = Fonts::default();
    let mut doc = Document::new();
    let size = PageSettings::from_wh(page.x, page.y).ok_or_else(|| invalid("page size"))?;
    let first_body = sheets.iter().position(|s| matches!(s, Sheet::Page(p) if matches!(p.kind, PageKind::Body(_))));
    let mut bookmarks = Vec::new();
    for (i, sheet) in sheets.iter().enumerate() {
        let mut pdf_page = doc.start_page_with(size.clone());
        let mut surface = pdf_page.surface();
        // Physical page 1 is a right-hand page.
        let recto = i % 2 == 0;
        let left = if layout.mirrored && !recto { layout.margin_outside } else { layout.margin_inside };
        let origin = (pt(left), pt(layout.margin_top));
        match sheet {
            Sheet::Cover => draw_cover(&mut surface, cover.clone().unwrap(), page.x, page.y),
            Sheet::Blank => {}
            Sheet::Page(p) => {
                for f in &p.frags {
                    let x = if f.centered { laid.text_width() / 2.0 } else { 0.0 };
                    draw_galley(
                        &mut surface,
                        &mut fonts,
                        &f.galley,
                        origin.0 + x,
                        origin.1 + f.y - f.from,
                        Some((f.from, f.height)),
                    );
                }
                if let (PageKind::Body(_), Some(first)) = (p.kind, first_body) {
                    let folio = i - first + 1;
                    if p.opens
                        && let Some(node) = p.section
                    {
                        bookmarks.push((node, i));
                    }
                    let center = origin.0 + laid.text_width() / 2.0;
                    let small = layout.font_size * 0.8;
                    if layout.page_numbers {
                        let g = line(ctx, &folio.to_string(), small, false, 0.0);
                        let y = page.y - pt(layout.margin_bottom) * 0.55 - g.rect.height() / 2.0;
                        draw_galley(&mut surface, &mut fonts, &g, center, y, None);
                    }
                    if layout.running_heads && !p.opens {
                        let head = if recto { title.to_uppercase() } else { book.author.trim().to_uppercase() };
                        let g = line(ctx, &head, small, false, 1.2);
                        let y = pt(layout.margin_top) * 0.5 - g.rect.height() / 2.0;
                        draw_galley(&mut surface, &mut fonts, &g, center, y, None);
                    }
                }
            }
        }
        surface.finish();
        pdf_page.finish();
    }

    let titles: HashMap<_, _> = crate::manuscript::openings(book)
        .iter()
        .flat_map(|o| std::iter::once(o).chain(&o.children))
        .map(|o| (o.id, o.contents_title.clone()))
        .collect();
    let mut outline = Outline::new();
    for (node, page_index) in bookmarks {
        if let Some(t) = titles.get(&node) {
            outline.push_child(OutlineNode::new(t.clone(), XyzDestination::new(page_index, Point::from_xy(0.0, 0.0))));
        }
    }
    doc.set_outline(outline);
    let mut meta = Metadata::new().title(title.to_string()).creator(format!("Wordmill {}", crate::VERSION));
    if !book.author.trim().is_empty() {
        meta = meta.authors(vec![book.author.trim().to_string()]);
    }
    doc.set_metadata(meta);
    doc.finish().map_err(|e| invalid(&format!("{e:?}")))
}

fn invalid(what: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, format!("couldn't write the PDF: {what}"))
}

/// A short centred line (page number or running head), laid out by egui
/// like the body text so it's drawn the same way.
fn line(ctx: &egui::Context, text: &str, size: f32, bold: bool, spacing: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: FontId::new(size, crate::fonts::book_family(crate::model::BodyFont::Serif, bold, false)),
            extra_letter_spacing: spacing,
            ..Default::default()
        },
    );
    job.halign = egui::Align::Center;
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// The cover image, scaled to fit the page and centred.
fn draw_cover(surface: &mut krilla::surface::Surface, image: Image, w: f32, h: f32) {
    let (iw, ih) = image.size();
    let scale = (w / iw as f32).min(h / ih as f32);
    let (dw, dh) = (iw as f32 * scale, ih as f32 * scale);
    surface.push_transform(&Transform::from_translate((w - dw) / 2.0, (h - dh) / 2.0));
    if let Some(size) = Size::from_wh(dw, dh) {
        surface.draw_image(image, size);
    }
    surface.pop();
}

/// Loaded PDF fonts, one per book typeface.
#[derive(Default)]
struct Fonts(HashMap<String, Option<Font>>);

impl Fonts {
    fn get(&mut self, family: &FontFamily) -> Option<Font> {
        let FontFamily::Name(name) = family else { return None };
        self.0
            .entry(name.to_string())
            .or_insert_with(|| crate::fonts::file(family).and_then(|bytes| Font::new(bytes.into(), 0)))
            .clone()
    }
}

/// Which section of the layout job each glyph came from. egui places glyphs
/// in text order, skipping newlines, but doesn't keep their section once
/// laid out.
fn glyph_sections(galley: &Galley) -> Vec<usize> {
    let job = &galley.job;
    let mut out = Vec::with_capacity(job.text.len());
    for (i, s) in job.sections.iter().enumerate() {
        out.extend(job.text[s.byte_range.start.0..s.byte_range.end.0].chars().filter(|&c| c != '\n').map(|_| i));
    }
    out
}

/// Draw a galley with its top-left at (x, y), in points. `clip` limits it
/// to the rows from galley y `from` for `height`, as a page fragment does.
fn draw_galley(
    surface: &mut krilla::surface::Surface,
    fonts: &mut Fonts,
    galley: &Galley,
    x: f32,
    y: f32,
    clip: Option<(f32, f32)>,
) {
    let sections = glyph_sections(galley);
    let black = Fill { paint: rgb::Color::new(0, 0, 0).into(), opacity: NormalizedF32::ONE, rule: FillRule::NonZero };
    surface.set_fill(Some(black));
    let mut index = 0;
    for placed in &galley.rows {
        let glyphs = &placed.row.glyphs;
        let first = index;
        index += glyphs.len();
        if let Some((from, height)) = clip
            && (placed.min_y() < from - 0.5 || placed.max_y() > from + height + 0.5)
        {
            continue;
        }
        // Draw whole words where one font runs, so the PDF's text can be
        // searched and copied; each word sits exactly where egui put it.
        let mut start = 0;
        while start < glyphs.len() {
            let section = sections.get(first + start).copied().unwrap_or(0);
            if glyphs[start].chr.is_whitespace() {
                start += 1;
                continue;
            }
            // Letter-spaced text goes glyph by glyph, since a drawn word
            // would lose the spacing egui added between its letters.
            let spaced = galley.job.sections.get(section).is_some_and(|s| s.format.extra_letter_spacing != 0.0);
            let mut end = start + 1;
            while end < glyphs.len()
                && !spaced
                && !glyphs[end].chr.is_whitespace()
                && sections.get(first + end).copied().unwrap_or(0) == section
            {
                end += 1;
            }
            let Some(format) = galley.job.sections.get(section).map(|s| &s.format) else { break };
            let g0 = &glyphs[start];
            let base_x = x + placed.pos.x + g0.pos.x;
            let base_y = y + placed.pos.y + g0.pos.y;
            let text: String = glyphs[start..end].iter().map(|g| g.chr).collect();
            if let Some(font) = fonts.get(&format.font_id.family) {
                surface.draw_text(
                    Point::from_xy(base_x, base_y),
                    font,
                    format.font_id.size,
                    &text,
                    false,
                    TextDirection::Auto,
                );
            }
            if format.underline.width > 0.0 {
                let last = &glyphs[end - 1];
                let right = x + placed.pos.x + last.pos.x + last.advance_width;
                let size = format.font_id.size;
                if let Some(rect) = Rect::from_xywh(base_x, base_y + size * 0.12, right - base_x, size * 0.05) {
                    let mut path = PathBuilder::new();
                    path.push_rect(rect);
                    if let Some(path) = path.finish() {
                        surface.draw_path(&path);
                    }
                }
            }
            start = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NodeKind;

    fn with_ctx<T>(f: impl FnOnce(&egui::Context) -> T) -> T {
        let ctx = egui::Context::default();
        crate::editor::install_fonts(&ctx);
        let mut f = Some(f);
        let mut out = None;
        let mut full = ctx.run_ui(Default::default(), |ui| {
            if let Some(f) = f.take() {
                out = Some(f(ui.ctx()));
            }
        });
        full.textures_delta.clear();
        out.unwrap()
    }

    fn sample() -> Book {
        let mut b = Book::default();
        b.title = "The Mills".into();
        b.author = "Ana Cervantes".into();
        let first = b.roots[0].id;
        b.find_mut(first).unwrap().body = "Some *italic* and **bold** words.  Two spaces. ".repeat(400);
        let second = b.add_child(None, "Chapter 2").unwrap();
        b.find_mut(second).unwrap().body = "Short.".into();
        b.find_mut(second).unwrap().kind = Some(NodeKind::Chapter);
        b
    }

    fn page_count(pdf: &[u8]) -> usize {
        let text = String::from_utf8_lossy(pdf);
        text.matches("/Type/Page").count() - text.matches("/Type/Pages").count()
    }

    #[test]
    fn glyphs_line_up_with_their_sections() {
        with_ctx(|ctx| {
            let laid = pages::paginate_page(ctx, &sample(), vec2(360.0, 576.0), vec2(45.0, 54.0), 11.5);
            let mut checked = 0;
            for p in &laid.pages {
                for f in &p.frags {
                    let glyphs: usize = f.galley.rows.iter().map(|r| r.row.glyphs.len()).sum();
                    assert_eq!(glyphs, glyph_sections(&f.galley).len(), "{:?}", f.galley.job.text);
                    checked += 1;
                }
            }
            assert!(checked > 10);
        });
    }

    #[test]
    fn a_print_interior_starts_the_text_on_a_right_hand_page() {
        let book = sample();
        let (reading, print, right) = with_ctx(|ctx| {
            let mut on_right = PdfLayout::new(PageSize::Trim5x8);
            on_right.chapters_on_right = true;
            (
                build(ctx, &book, &PdfLayout::new(PageSize::Letter)).unwrap(),
                build(ctx, &book, &PdfLayout::new(PageSize::Trim5x8)).unwrap(),
                build(ctx, &book, &on_right).unwrap(),
            )
        });
        assert!(reading.starts_with(b"%PDF-"));
        let text = String::from_utf8_lossy(&print);
        assert!(text.contains("/FontFile2"), "fonts are embedded");
        assert!(text.contains("/MediaBox[0 0 360 576]"));
        // Without a cover: title, copyright, then the text on page 3.
        let print_pages = page_count(&print);
        assert!(print_pages >= 5);
        // Starting chapter 2 on a right-hand page adds a blank at most.
        assert!((print_pages..=print_pages + 1).contains(&page_count(&right)));
        assert!(page_count(&reading) < print_pages, "Letter pages hold more text");
    }

    #[test]
    fn the_standard_layouts_fit_their_pages() {
        for size in PageSize::ALL {
            let l = PdfLayout::new(size);
            assert!(l.margin_inside + l.margin_outside < l.width / 2.0, "{size:?}");
            assert_eq!(l.mirrored, size.is_print());
            assert_eq!(l.cover, !size.is_print());
        }
    }
}
