//! Splits the book into e-reader screens for the Format tab preview.
//!
//! An EPUB reflows to the reader's screen and font size, so these pages are
//! one example device, not fixed pages. What does carry over to every reader
//! is where pages break on purpose: the cover, title page and copyright each
//! get a screen, and parts and chapters always start on a fresh one.

use crate::editor::{SANS_BOLD, SERIF, SERIF_BOLD};
use crate::format;
use crate::model::{Book, BodyFont, ChapterHeading, FirstLine, HeadingAlign, Node, NodeId, NodeKind, SceneBreak};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align, Color32, FontFamily, FontId, Galley, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// Text and paper colours. Pages stay light in dark mode, like a real reader.
pub const PAPER: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const INK: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x1E);
const FAINT: Color32 = Color32::from_rgb(0x6C, 0x6C, 0x70);

/// Publishing convention for quoting a book's length.
pub const WORDS_PER_PAGE: usize = 250;

pub fn estimated_pages(words: usize) -> usize {
    words.div_ceil(WORDS_PER_PAGE)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Device {
    Phone,
    #[default]
    Ereader,
    Tablet,
}

impl Device {
    pub const ALL: [Device; 3] = [Device::Phone, Device::Ereader, Device::Tablet];

    pub fn label(self) -> &'static str {
        match self {
            Device::Phone => "Phone",
            Device::Ereader => "E-reader",
            Device::Tablet => "Tablet",
        }
    }

    /// Screen size in points at 100% zoom.
    fn page(self) -> Vec2 {
        match self {
            Device::Phone => vec2(330.0, 590.0),
            Device::Ereader => vec2(372.0, 500.0),
            Device::Tablet => vec2(480.0, 640.0),
        }
    }

    fn margin(self) -> Vec2 {
        match self {
            Device::Phone => vec2(18.0, 26.0),
            Device::Ereader => vec2(28.0, 30.0),
            Device::Tablet => vec2(44.0, 44.0),
        }
    }

    fn font(self) -> f32 {
        match self {
            Device::Phone => 14.5,
            Device::Ereader => 14.0,
            Device::Tablet => 15.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl TextSize {
    pub const ALL: [TextSize; 3] = [TextSize::Small, TextSize::Medium, TextSize::Large];

    pub fn label(self) -> &'static str {
        match self {
            TextSize::Small => "Small text",
            TextSize::Medium => "Medium text",
            TextSize::Large => "Large text",
        }
    }

    fn scale(self) -> f32 {
        match self {
            TextSize::Small => 0.85,
            TextSize::Medium => 1.0,
            TextSize::Large => 1.25,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKind {
    Cover,
    Title,
    Copyright,
    /// Book text; the page number counts from the first chapter.
    Body(usize),
}

/// Part of one laid-out text block that sits on a page. Coordinates are
/// relative to the page's text area.
pub struct Frag {
    pub galley: Arc<Galley>,
    /// Centred galleys have x = 0 in the middle of the text column.
    pub centered: bool,
    /// Top of this fragment on the page.
    pub y: f32,
    /// Galley y where this fragment starts, and its height.
    pub from: f32,
    pub height: f32,
}

pub struct Page {
    pub kind: PageKind,
    pub frags: Vec<Frag>,
    /// The outline section this page shows, for jumping back to the editor.
    pub section: Option<NodeId>,
}

pub struct Layout {
    pub page: Vec2,
    pub margin: Vec2,
    pub pages: Vec<Page>,
    pub body_pages: usize,
}

impl Layout {
    pub fn text_width(&self) -> f32 {
        self.page.x - 2.0 * self.margin.x
    }
}

/// Everything the layout depends on, so it's only redone when something changes.
pub fn key(book: &Book, device: Device, size: TextSize, pixels_per_point: f32) -> u64 {
    fn nodes(ns: &[Node], h: &mut DefaultHasher) {
        ns.len().hash(h);
        for n in ns {
            n.title.hash(h);
            n.body.hash(h);
            n.kind().hash(h);
            nodes(&n.children, h);
        }
    }
    let mut h = DefaultHasher::new();
    book.title.hash(&mut h);
    book.author.hash(&mut h);
    book.front.hash(&mut h);
    book.style.hash(&mut h);
    nodes(&book.roots, &mut h);
    device.hash(&mut h);
    size.hash(&mut h);
    pixels_per_point.to_bits().hash(&mut h);
    crate::model::current_year().hash(&mut h);
    h.finish()
}

/// One block of text to place: a paragraph, heading or ornament.
struct Block {
    galley: Arc<Galley>,
    centered: bool,
    space_before: f32,
    /// Start a new page; `top` is how far down the first line sits.
    new_page: Option<f32>,
    /// Don't leave this block at the bottom of a page without what follows.
    keep_with_next: bool,
    section: Option<NodeId>,
}

struct Builder<'a> {
    ctx: &'a egui::Context,
    width: f32,
    height: f32,
    size: f32,
    font: BodyFont,
    style: crate::model::BookStyle,
    blocks: Vec<Block>,
}

impl Builder<'_> {
    fn family(&self, bold: bool) -> FontFamily {
        match (self.font, bold) {
            (BodyFont::Serif, false) => FontFamily::Name(SERIF.into()),
            (BodyFont::Serif, true) => FontFamily::Name(SERIF_BOLD.into()),
            (BodyFont::Sans, false) => FontFamily::Proportional,
            (BodyFont::Sans, true) => FontFamily::Name(SANS_BOLD.into()),
        }
    }

    fn line_height(&self) -> f32 {
        self.size * 1.45
    }

    fn fmt(&self, size: f32, bold: bool, color: Color32) -> TextFormat {
        TextFormat {
            font_id: FontId::new(size, self.family(bold)),
            color,
            line_height: Some(size * 1.45),
            ..Default::default()
        }
    }

    fn galley(&self, mut job: LayoutJob, centered: bool) -> Arc<Galley> {
        job.wrap.max_width = self.width;
        job.halign = if centered { Align::Center } else { Align::LEFT };
        self.ctx.fonts_mut(|f| f.layout_job(job))
    }

    fn push(&mut self, job: LayoutJob, centered: bool, space_before: f32, section: Option<NodeId>) -> &mut Block {
        let galley = self.galley(job, centered);
        self.blocks.push(Block { galley, centered, space_before, new_page: None, keep_with_next: false, section });
        self.blocks.last_mut().unwrap()
    }

    fn simple(&self, text: &str, size: f32, bold: bool, color: Color32, spacing: f32) -> LayoutJob {
        let mut job = LayoutJob::default();
        let mut f = self.fmt(size, bold, color);
        f.extra_letter_spacing = spacing;
        job.append(text, 0.0, f);
        job
    }

    /// A paragraph of body text with its inline bold/italic/underline.
    fn paragraph(&self, line: &str, indent: bool, caps: bool, justify: bool) -> LayoutJob {
        let mut job = LayoutJob { justify, ..Default::default() };
        let mut first = true;
        // Opening words in capitals: up to the third space of visible text.
        let mut caps_left = if caps { 3 } else { 0 };
        for (range, st) in format::spans(line) {
            let mut text = line[range].to_string();
            if st.marker {
                if st.list && text.trim_start().starts_with('-') {
                    text = "\u{2022}  ".into();
                } else if st.list {
                    // Keep "1. " numbers.
                } else {
                    continue;
                }
            }
            if caps_left > 0 {
                let mut out = String::new();
                for c in text.chars() {
                    if caps_left > 0 {
                        if c == ' ' {
                            caps_left -= 1;
                        }
                        out.extend(c.to_uppercase());
                    } else {
                        out.push(c);
                    }
                }
                text = out;
            }
            let mut f = self.fmt(self.size, st.bold, INK);
            f.italics = st.italic;
            if st.underline {
                f.underline = Stroke::new(1.0, INK);
            }
            let lead = if first && indent { self.size * 1.5 } else { 0.0 };
            first = false;
            job.append(&text, lead, f);
        }
        job
    }

    fn chapter_heading(&mut self, node: &Node, number: Option<&String>, opener: bool) {
        let centered = self.style.heading_align == HeadingAlign::Center;
        let id = Some(node.id);
        let top = self.height * 0.14;
        let title = node.title.trim();
        let label = number.map(|n| format!("Chapter {n}"));
        let title_says_number = label.as_ref().is_some_and(|l| title.eq_ignore_ascii_case(l) || title.starts_with(l.as_str()));
        let (small, big) = match (self.style.chapter_heading, label) {
            (_, None) => (None, Some(title.to_string())),
            (ChapterHeading::TitleOnly, Some(_)) => (None, Some(title.to_string())),
            (ChapterHeading::NumberOnly, Some(l)) => (None, Some(if title_says_number { title.to_string() } else { l })),
            (ChapterHeading::NumberAndTitle, Some(_)) if title_says_number || title.is_empty() => {
                (None, Some(if title.is_empty() { format!("Chapter {}", number.unwrap()) } else { title.to_string() }))
            }
            (ChapterHeading::NumberAndTitle, Some(l)) => (Some(l.to_uppercase()), Some(title.to_string())),
        };
        let mut first = true;
        if let Some(s) = small {
            let job = self.simple(&s, self.size * 0.8, false, FAINT, 2.0);
            let b = self.push(job, centered, 0.0, id);
            if opener {
                b.new_page = Some(top);
            }
            b.keep_with_next = true;
            first = false;
        }
        if let Some(t) = big.filter(|t| !t.is_empty()) {
            let job = self.simple(&t, self.size * 1.5, true, INK, 0.0);
            let space = if first { 0.0 } else { self.size * 0.3 };
            let b = self.push(job, centered, space, id);
            if opener && first {
                b.new_page = Some(top);
            }
            b.keep_with_next = true;
        }
    }

    fn body(&mut self, node: &Node) {
        let id = Some(node.id);
        let lh = self.line_height();
        let mut fresh = true; // next paragraph follows a heading or break
        let mut space = self.size * 1.6;
        for line in node.body.lines() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            if t == "#" {
                let sym = self.style.scene_break.symbol();
                if self.style.scene_break == SceneBreak::Blank {
                    space = lh;
                } else {
                    let job = self.simple(sym, self.size, false, INK, 0.0);
                    self.push(job, true, lh * 0.5, id);
                    space = lh * 0.5;
                }
                fresh = true;
                continue;
            }
            let level = t.bytes().take_while(|&b| b == b'#').count();
            if (1..=3).contains(&level) && t.as_bytes().get(level) == Some(&b' ') {
                let job = self.simple(t[level + 1..].trim(), self.size * 1.1, true, INK, 0.0);
                self.push(job, false, lh, id).keep_with_next = true;
                fresh = true;
                space = lh * 0.3;
                continue;
            }
            let indent = !fresh || self.style.first_line == FirstLine::Indent;
            let caps = fresh && self.style.first_line == FirstLine::FlushCaps;
            let job = self.paragraph(line.trim_end(), indent, caps, self.style.justify);
            self.push(job, false, space, id);
            fresh = false;
            space = 0.0;
        }
    }

    fn walk(&mut self, nodes: &[Node], opener: bool, numbers: &HashMap<NodeId, String>) {
        for n in nodes {
            let kind = n.kind();
            match kind {
                NodeKind::Part => {
                    let centered = self.style.heading_align == HeadingAlign::Center;
                    let job = self.simple(n.title.trim(), self.size * 1.7, true, INK, 0.0);
                    let top = self.height * 0.36;
                    let b = self.push(job, centered, 0.0, Some(n.id));
                    b.new_page = Some(top);
                    self.body(n);
                    self.walk(&n.children, true, numbers);
                }
                _ if opener => {
                    let number = (kind == NodeKind::Chapter).then(|| numbers.get(&n.id)).flatten();
                    self.chapter_heading(n, number, true);
                    if self.blocks.last().is_none_or(|b| b.new_page.is_none() && b.section != Some(n.id)) {
                        // Untitled section: still start a new page.
                        let job = self.simple(" ", self.size, false, INK, 0.0);
                        self.push(job, false, 0.0, Some(n.id)).new_page = Some(self.height * 0.14);
                    }
                    self.body(n);
                    self.walk(&n.children, false, numbers);
                }
                _ => {
                    if !n.title.trim().is_empty() {
                        let job = self.simple(n.title.trim(), self.size * 1.15, true, INK, 0.0);
                        let lh = self.line_height();
                        self.push(job, false, lh * 1.2, Some(n.id)).keep_with_next = true;
                    }
                    self.body(n);
                    self.walk(&n.children, false, numbers);
                }
            }
        }
    }
}

/// Lay out the whole book: three front-matter screens, then the text.
pub fn paginate(ctx: &egui::Context, book: &Book, device: Device, text: TextSize) -> Layout {
    let page = device.page();
    let margin = device.margin();
    let width = page.x - 2.0 * margin.x;
    let height = page.y - 2.0 * margin.y;
    let mut b = Builder {
        ctx,
        width,
        height,
        size: device.font() * text.scale(),
        font: book.style.body_font,
        style: book.style,
        blocks: Vec::new(),
    };
    let mut pages = vec![Page { kind: PageKind::Cover, frags: Vec::new(), section: None }];
    pages.push(title_page(&b, book));
    pages.push(copyright_page(&b, book));

    b.walk(&book.roots, true, &book.chapter_numbers());
    let body = place(&b.blocks, height, b.line_height());
    let body_pages = body.len();
    pages.extend(body);
    Layout { page, margin, pages, body_pages }
}

fn title_page(b: &Builder, book: &Book) -> Page {
    let mut frags = Vec::new();
    let mut put = |job: LayoutJob, y: f32| {
        let g = b.galley(job, true);
        let height = g.rect.height();
        frags.push(Frag { galley: g, centered: true, y, from: 0.0, height });
        height
    };
    let mut y = b.height * 0.22;
    y += put(b.simple(book.title.trim(), b.size * 2.0, true, INK, 0.0), y);
    if !book.front.subtitle.trim().is_empty() {
        y += b.size * 0.6;
        put(b.simple(book.front.subtitle.trim(), b.size * 1.1, false, FAINT, 0.0), y);
    }
    if !book.author.trim().is_empty() {
        put(b.simple(book.author.trim(), b.size * 1.2, false, INK, 1.0), b.height * 0.58);
    }
    if !book.front.publisher.trim().is_empty() {
        let job = b.simple(book.front.publisher.trim(), b.size * 0.8, false, FAINT, 1.0);
        let g = b.galley(job, true);
        let h = g.rect.height();
        frags.push(Frag { galley: g, centered: true, y: b.height - h, from: 0.0, height: h });
    }
    Page { kind: PageKind::Title, frags, section: None }
}

fn copyright_page(b: &Builder, book: &Book) -> Page {
    let mut job = b.simple(&book.copyright_text(), b.size * 0.72, false, INK, 0.0);
    job.sections.iter_mut().for_each(|s| s.format.line_height = Some(b.size * 0.72 * 1.4));
    let g = b.galley(job, false);
    let h = g.rect.height().min(b.height);
    // Sits at the foot of the page, as in most printed books.
    let y = (b.height - h).max(0.0);
    Page { kind: PageKind::Copyright, frags: vec![Frag { galley: g, centered: false, y, from: 0.0, height: h }], section: None }
}

/// Flow blocks onto pages, splitting paragraphs between rows. Avoids a lone
/// first line at the foot of a page (orphan) and a lone last line at the top
/// of the next (widow), and keeps headings with the text below them.
fn place(blocks: &[Block], height: f32, line_height: f32) -> Vec<Page> {
    let mut pages: Vec<Page> = Vec::new();
    let mut y = 0.0;
    let mut open = false;
    let new_page = |pages: &mut Vec<Page>, section: Option<NodeId>| {
        let n = pages.len() + 1;
        pages.push(Page { kind: PageKind::Body(n), frags: Vec::new(), section });
    };
    for (bi, b) in blocks.iter().enumerate() {
        if let Some(top) = b.new_page {
            new_page(&mut pages, b.section);
            open = true;
            y = top;
        } else if !open {
            new_page(&mut pages, b.section);
            open = true;
            y = 0.0;
        } else if y > 0.0 {
            y += b.space_before;
        }
        if b.keep_with_next {
            // This block plus a few lines of what follows must fit.
            let next_h = blocks.get(bi + 1).filter(|n| n.new_page.is_none()).map_or(0.0, |n| {
                n.space_before + n.galley.rows.get(1).or(n.galley.rows.first()).map_or(0.0, |r| r.max_y())
            });
            if y > 0.0 && y + b.galley.rect.height() + next_h > height && b.new_page.is_none() {
                new_page(&mut pages, b.section);
                y = 0.0;
            }
        }
        let rows = &b.galley.rows;
        let n = rows.len();
        let mut i = 0;
        while i < n {
            let top = rows[i].min_y();
            let mut k = i;
            while k < n && y + (rows[k].max_y() - top) <= height + 0.5 {
                k += 1;
            }
            let fit = k - i;
            let at_top = y <= line_height * 0.01 || pages.last().is_none_or(|p| p.frags.is_empty());
            if fit == 0 || (i == 0 && fit == 1 && n > 1 && !at_top) {
                if at_top {
                    k = i + 1; // taller than a page: place it anyway
                } else {
                    new_page(&mut pages, b.section);
                    y = 0.0;
                    continue;
                }
            } else if k < n && n - k == 1 && fit >= 3 {
                k -= 1; // carry a line over so the last line isn't alone
            }
            let bottom = rows[k - 1].max_y();
            let page = pages.last_mut().unwrap();
            if page.section.is_none() {
                page.section = b.section;
            }
            page.frags.push(Frag {
                galley: b.galley.clone(),
                centered: b.centered,
                y,
                from: top,
                height: bottom - top,
            });
            y += bottom - top;
            i = k;
            if i < n {
                new_page(&mut pages, b.section);
                y = 0.0;
            }
        }
    }
    pages
}

/// Paint a page at full size. `rect` is the whole page including margins.
pub fn paint_page(painter: &egui::Painter, rect: Rect, layout: &Layout, page: &Page, cover: Option<&egui::TextureHandle>) {
    painter.rect_filled(rect, 2.0, PAPER);
    painter.rect_stroke(rect, 2.0, Stroke::new(1.0, Color32::from_gray(200)), egui::StrokeKind::Outside);
    if page.kind == PageKind::Cover {
        paint_cover(painter, rect, cover, 14.0);
        return;
    }
    let origin = rect.min + layout.margin;
    let width = layout.text_width();
    for f in &page.frags {
        let x = if f.centered { width / 2.0 } else { 0.0 };
        let pos = pos2(origin.x + x, origin.y + f.y - f.from);
        let clip = Rect::from_min_size(pos2(rect.left(), origin.y + f.y - 1.0), vec2(rect.width(), f.height + 2.0));
        painter.with_clip_rect(clip.intersect(painter.clip_rect())).galley(pos, f.galley.clone(), INK);
    }
    if let PageKind::Body(n) = page.kind {
        let pos = pos2(rect.center().x, rect.bottom() - layout.margin.y * 0.55);
        painter.text(pos, egui::Align2::CENTER_CENTER, n.to_string(), FontId::proportional(10.0), FAINT);
    }
}

/// Paint a small sketch of a page: grey bars where the lines are.
pub fn paint_thumb(painter: &egui::Painter, rect: Rect, layout: &Layout, page: &Page, cover: Option<&egui::TextureHandle>) {
    painter.rect_filled(rect, 1.0, PAPER);
    if page.kind == PageKind::Cover {
        paint_cover(painter, rect, cover, 8.0);
        return;
    }
    let s = rect.width() / layout.page.x;
    let origin = rect.min + layout.margin * s;
    let width = layout.text_width();
    let bar = Color32::from_gray(170);
    for f in &page.frags {
        for r in &f.galley.rows {
            if r.min_y() < f.from - 0.5 || r.max_y() > f.from + f.height + 0.5 {
                continue;
            }
            let rr = r.rect_without_leading_space();
            if rr.width() < 1.0 {
                continue;
            }
            let x0 = if f.centered { width / 2.0 + rr.left() } else { rr.left() };
            let thick = (r.height() * 0.45 * s).clamp(1.0, 4.0);
            let y = origin.y + (f.y + r.min_y() - f.from + r.height() * 0.5) * s;
            let a = pos2(origin.x + x0 * s, y - thick / 2.0);
            painter.rect_filled(Rect::from_min_size(a, vec2(rr.width() * s, thick)), 0.0, bar);
        }
    }
}

fn paint_cover(painter: &egui::Painter, rect: Rect, cover: Option<&egui::TextureHandle>, font: f32) {
    match cover {
        Some(tex) => {
            let size = tex.size_vec2();
            let scale = (rect.width() / size.x).min(rect.height() / size.y);
            let r = Rect::from_center_size(rect.center(), size * scale);
            painter.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            painter.rect_filled(rect.shrink(1.0), 1.0, Color32::from_rgb(0xEE, 0xEC, 0xF6));
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Cover", FontId::proportional(font), FAINT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(book: &Book) -> Layout {
        let ctx = egui::Context::default();
        crate::editor::install_fonts(&ctx);
        let mut out = None;
        let mut full = ctx.run_ui(Default::default(), |ui| {
            out = Some(paginate(ui.ctx(), book, Device::Ereader, TextSize::Medium));
        });
        full.textures_delta.clear();
        out.unwrap()
    }

    fn sample() -> Book {
        let mut b = Book::default();
        let first = b.roots[0].id;
        b.find_mut(first).unwrap().body = "word ".repeat(1500);
        let second = b.add_child(None, "Chapter 2").unwrap();
        b.find_mut(second).unwrap().body = "Short.".into();
        b
    }

    #[test]
    fn front_matter_then_numbered_pages() {
        let l = layout(&sample());
        assert_eq!(l.pages[0].kind, PageKind::Cover);
        assert_eq!(l.pages[1].kind, PageKind::Title);
        assert_eq!(l.pages[2].kind, PageKind::Copyright);
        assert_eq!(l.pages[3].kind, PageKind::Body(1));
        assert_eq!(l.body_pages, l.pages.len() - 3);
        assert!(l.body_pages > 2);
    }

    #[test]
    fn each_chapter_starts_a_new_page() {
        let b = sample();
        let second = b.roots[1].id;
        let l = layout(&b);
        let last = l.pages.last().unwrap();
        // The short second chapter sits alone on the final page.
        assert_eq!(last.section, Some(second));
        assert!(l.pages.iter().filter(|p| p.section == Some(second)).count() == 1);
    }

    #[test]
    fn text_fits_inside_the_page() {
        let l = layout(&sample());
        let h = l.page.y - 2.0 * l.margin.y;
        for p in &l.pages[3..] {
            for f in &p.frags {
                assert!(f.y + f.height <= h + 1.0, "fragment overflows: {} + {} > {h}", f.y, f.height);
            }
        }
    }

    #[test]
    fn estimate_uses_250_words_a_page() {
        assert_eq!(estimated_pages(0), 0);
        assert_eq!(estimated_pages(250), 1);
        assert_eq!(estimated_pages(251), 2);
    }
}
