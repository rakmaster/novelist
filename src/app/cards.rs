//! The Cards tab: the outline as index cards, grouped under their parts, in
//! book order. Each card shows its number, title, synopsis, point of view,
//! labels and word count, with a stripe coloured by status, POV or plotline. Cards are
//! dragged to reorder, and the outline filter dims the cards that don't
//! match rather than hiding them, so the shape of the whole book stays in
//! view.

use super::*;
use crate::model::{Node, NodeKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CardSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl CardSize {
    const ALL: [CardSize; 3] = [CardSize::Small, CardSize::Medium, CardSize::Large];

    fn label(self) -> &'static str {
        match self {
            CardSize::Small => "S",
            CardSize::Medium => "M",
            CardSize::Large => "L",
        }
    }

    fn size(self) -> egui::Vec2 {
        match self {
            CardSize::Small => vec2(180.0, 58.0),
            CardSize::Medium => vec2(214.0, 132.0),
            CardSize::Large => vec2(260.0, 188.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ColorBy {
    #[default]
    Status,
    Pov,
    /// The stripe is split between the plotlines the section is in.
    Plotlines,
}

/// Muted colours for points of view, one per character in list order.
const POV_COLORS: [Color32; 8] = [
    Color32::from_rgb(0x8E, 0x6C, 0xB0),
    Color32::from_rgb(0x3E, 0x9C, 0x8F),
    Color32::from_rgb(0xC2, 0x6B, 0x4F),
    Color32::from_rgb(0x5F, 0x86, 0x9A),
    Color32::from_rgb(0xB0, 0x8D, 0x2E),
    Color32::from_rgb(0xA8, 0x5C, 0x86),
    Color32::from_rgb(0x6C, 0x8F, 0x4A),
    Color32::from_rgb(0x7A, 0x6A, 0x5C),
];

/// The colour a point-of-view character has on cards and in the header row.
pub(super) fn pov_color(book: &crate::model::Book, pov: NodeId) -> Option<Color32> {
    book.characters.iter().position(|c| c.id == pov).map(|i| POV_COLORS[i % POV_COLORS.len()])
}

struct Card {
    id: NodeId,
    number: String,
    title: String,
    synopsis: String,
    status: Option<crate::model::Status>,
    pov: Option<NodeId>,
    labels: Vec<String>,
    /// Plotlines the section is in, in the book's plotline order.
    plot: Vec<NodeId>,
    words: usize,
    chapter: bool,
    dim: bool,
}

/// The cards under one part, or the sections that sit outside any part.
struct Group {
    part: Option<(NodeId, String)>,
    cards: Vec<Card>,
}

fn collect(book: &crate::model::Book, filter: &Filter) -> Vec<Group> {
    let nums = book.chapter_numbers();
    let card = |n: &Node| Card {
        id: n.id,
        number: nums.get(&n.id).cloned().unwrap_or_default(),
        title: n.title.trim().to_string(),
        synopsis: n.synopsis.trim().to_string(),
        status: n.status,
        pov: n.pov,
        labels: n.labels.clone(),
        plot: book.plotlines.iter().map(|p| p.id).filter(|p| n.plot.contains_key(p)).collect(),
        words: n.word_count(),
        chapter: n.kind() == NodeKind::Chapter,
        dim: !filter.matches(n),
    };
    // Every section below a node, parts included only through their children.
    fn flatten(nodes: &[Node], card: &dyn Fn(&Node) -> Card, out: &mut Vec<Card>) {
        for n in nodes {
            if n.kind() != NodeKind::Part {
                out.push(card(n));
            }
            flatten(&n.children, card, out);
        }
    }
    let mut groups: Vec<Group> = Vec::new();
    for n in &book.roots {
        if n.kind() == NodeKind::Part {
            let mut cards = Vec::new();
            flatten(&n.children, &card, &mut cards);
            groups.push(Group { part: Some((n.id, n.title.trim().to_string())), cards });
        } else {
            if groups.last().is_none_or(|g| g.part.is_some()) {
                groups.push(Group { part: None, cards: Vec::new() });
            }
            let g = groups.last_mut().unwrap();
            g.cards.push(card(n));
            flatten(&n.children, &card, &mut g.cards);
        }
    }
    groups
}

impl App {
    fn stripe_color(&self, card: &Card, v: &egui::Visuals) -> Color32 {
        let none = v.widgets.noninteractive.bg_stroke.color;
        match self.card_color_by {
            ColorBy::Status => card.status.map_or(none, status::color),
            ColorBy::Pov => card.pov.and_then(|p| pov_color(&self.book, p)).unwrap_or(none),
            ColorBy::Plotlines => card.plot.first().and_then(|p| plot::plotline_color(&self.book, *p)).unwrap_or(none),
        }
    }

    /// The Cards tab: the outline on the left and the cards beside it.
    pub(super) fn cards_tab(&mut self, ui: &mut egui::Ui) {
        // Read the drag before the outline runs: it ends drags on release.
        let dragged: Option<NodeId> = egui::DragAndDrop::payload::<NodeId>(ui.ctx()).map(|p| *p);
        let mut acts = Vec::new();
        egui::Panel::left("outline")
            .default_size(280.0)
            .min_size(200.0)
            .show(ui, |ui| acts = self.outline_ui(ui, false));
        egui::Panel::top("cards_toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.weak("Card size");
                for s in CardSize::ALL {
                    if ui.selectable_label(self.card_size == s, s.label()).clicked() {
                        self.card_size = s;
                    }
                }
                ui.separator();
                ui.weak("Color by");
                let name = match self.card_color_by {
                    ColorBy::Status => "Status",
                    ColorBy::Pov => "Point of view",
                    ColorBy::Plotlines => "Plotlines",
                };
                ui.menu_button(name, |ui| {
                    for (c, label) in
                        [(ColorBy::Status, "Status"), (ColorBy::Pov, "Point of view"), (ColorBy::Plotlines, "Plotlines")]
                    {
                        if ui.add(egui::Button::selectable(self.card_color_by == c, label)).clicked() {
                            self.card_color_by = c;
                            ui.close();
                        }
                    }
                });
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.add_space(4.0);
                self.cards_ui(ui, dragged, &mut acts);
            });
        });
        // Return opens the selected section, when nothing is being typed in.
        let typing = ui.ctx().memory(|m| m.focused().is_some());
        if !typing && ui.input(|i| i.key_pressed(Key::Enter)) && let Some(id) = self.selected {
            acts.push(OutlineAction::Open(id));
        }
        for a in acts {
            self.apply(a);
        }
    }

    fn cards_ui(&self, ui: &mut egui::Ui, dragged: Option<NodeId>, acts: &mut Vec<OutlineAction>) {
        let released = ui.input(|i| i.pointer.any_released());
        let groups = collect(&self.book, &self.outline_filter);
        if groups.is_empty() {
            ui.weak("Add a section in the outline and it appears here as a card.");
            return;
        }
        for g in &groups {
            if let Some((part, title)) = &g.part {
                self.part_header(ui, *part, title, &g.cards, dragged, released, acts);
            } else if groups.len() > 1 {
                ui.add_space(6.0);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                for c in &g.cards {
                    self.card_ui(ui, c, dragged, released, acts);
                }
                let size = self.card_size.size();
                let (rect, resp) = ui.allocate_exact_size(vec2(size.x * 0.6, size.y.min(58.0)), Sense::click());
                let v = ui.visuals();
                let color = if resp.hovered() { v.text_color() } else { v.weak_text_color() };
                ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, color.gamma_multiply(0.6)), egui::StrokeKind::Inside);
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, "+ New card", FontId::proportional(13.0), color);
                if resp.clicked() {
                    acts.push(match (&g.part, g.cards.last()) {
                        (Some((part, _)), _) => OutlineAction::AddChild(*part),
                        (None, Some(last)) => OutlineAction::AddAfter(last.id),
                        (None, None) => OutlineAction::AddRoot,
                    });
                }
            });
            ui.add_space(16.0);
        }
    }

    /// A part's heading with its totals. Dropping a card on it moves the
    /// section to the end of that part.
    #[allow(clippy::too_many_arguments)]
    fn part_header(
        &self,
        ui: &mut egui::Ui,
        part: NodeId,
        title: &str,
        cards: &[Card],
        dragged: Option<NodeId>,
        released: bool,
        acts: &mut Vec<OutlineAction>,
    ) {
        let chapters = cards.iter().filter(|c| c.chapter).count();
        let words: usize = cards.iter().map(|c| c.words).sum();
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
        let v = ui.visuals();
        let over = dragged.is_some() && ui.ctx().pointer_interact_pos().is_some_and(|p| rect.contains(p));
        if over {
            let accent = v.selection.stroke.color;
            ui.painter().rect_filled(rect, 4.0, accent.gamma_multiply(0.12));
            ui.painter().rect_stroke(rect, 4.0, Stroke::new(2.0, accent), egui::StrokeKind::Inside);
        }
        let name = if title.is_empty() { "(untitled part)" } else { title };
        let g = ui.painter().text(
            egui::pos2(rect.left() + 2.0, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(15.0),
            v.strong_text_color(),
        );
        let chapters = if chapters == 1 { "1 chapter".to_string() } else { format!("{chapters} chapters") };
        ui.painter().text(
            egui::pos2(g.right() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            format!("{chapters} \u{b7} {} words", fmt_thousands(words)),
            FontId::proportional(12.0),
            v.weak_text_color(),
        );
        if resp.clicked() {
            acts.push(OutlineAction::Select(part));
        }
        if let Some(src) = dragged
            && over
            && released
            && src != part
        {
            acts.push(OutlineAction::Drop(src, part, DropPos::Inside));
        }
    }

    fn card_ui(&self, ui: &mut egui::Ui, c: &Card, dragged: Option<NodeId>, released: bool, acts: &mut Vec<OutlineAction>) {
        let size = self.card_size.size();
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let v = ui.visuals().clone();
        let selected = self.selected == Some(c.id) && self.front.is_none();
        let moving = dragged == Some(c.id);
        let mut p = ui.painter_at(rect.expand(6.0));
        if c.dim || moving {
            p.set_opacity(0.35);
        }
        // The card itself.
        p.rect_filled(rect, 2.0, v.extreme_bg_color);
        let border = if selected {
            Stroke::new(2.0, v.selection.stroke.color)
        } else if resp.hovered() && dragged.is_none() {
            Stroke::new(1.0, v.widgets.hovered.bg_stroke.color)
        } else {
            Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color)
        };
        let stripe = egui::Rect::from_min_size(rect.min, vec2(rect.width(), 4.0));
        p.rect_filled(stripe, egui::CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, self.stripe_color(c, &v));
        // With plotlines, the stripe is shared out between them.
        if self.card_color_by == ColorBy::Plotlines && c.plot.len() > 1 {
            let w = rect.width() / c.plot.len() as f32;
            for (i, pl) in c.plot.iter().enumerate().skip(1) {
                if let Some(col) = plot::plotline_color(&self.book, *pl) {
                    let seg = egui::Rect::from_min_size(rect.min + vec2(w * i as f32, 0.0), vec2(w, 4.0));
                    let ne = if i + 1 == c.plot.len() { 2 } else { 0 };
                    p.rect_filled(seg, egui::CornerRadius { nw: 0, ne, sw: 0, se: 0 }, col);
                }
            }
        }
        p.rect_stroke(rect, 2.0, border, egui::StrokeKind::Inside);

        let inner = rect.shrink2(vec2(10.0, 8.0));
        let mut y = inner.top() + 4.0;
        let title = if c.title.is_empty() { "(untitled)" } else { c.title.as_str() };
        let heading = if c.number.is_empty() { title.to_string() } else { format!("{} \u{b7} {title}", c.number) };
        let head = p.layout(heading, FontId::proportional(13.5), v.strong_text_color(), inner.width());
        let head_rows = 2;
        let head_h = head.rows.iter().take(head_rows).map(|r| r.height()).sum::<f32>();
        p.with_clip_rect(egui::Rect::from_min_max(egui::pos2(inner.left(), y), egui::pos2(inner.right(), y + head_h)).intersect(rect))
            .galley(egui::pos2(inner.left(), y), head, v.text_color());
        y += head_h + 4.0;

        let footer_h = 16.0;
        if self.card_size != CardSize::Small {
            let serif = FontId::new(13.0, FontFamily::Name(editor::SERIF.into()));
            let (text, color) = if c.synopsis.is_empty() {
                ("No synopsis yet".to_string(), v.weak_text_color().gamma_multiply(0.8))
            } else {
                (c.synopsis.clone(), v.weak_text_color())
            };
            let mut job = egui::text::LayoutJob::single_section(
                text,
                egui::TextFormat { font_id: serif, color, italics: true, ..Default::default() },
            );
            job.wrap.max_width = inner.width();
            job.wrap.max_rows = (((inner.bottom() - footer_h - 4.0 - y) / 17.0).floor() as usize).max(1);
            job.wrap.break_anywhere = false;
            let syn = p.layout_job(job);
            p.galley(egui::pos2(inner.left(), y), syn, color);
        }

        // Footer: point of view, labels and words, in small grey type.
        let pov = self.book.pov_name(c.pov).map(|n| n.split_whitespace().next().unwrap_or(n).to_string());
        let mut parts = Vec::new();
        if let Some(n) = pov {
            parts.push(format!("POV {n}"));
        }
        match c.labels.len() {
            0 => {}
            1 => parts.push(c.labels[0].clone()),
            n => parts.push(format!("{n} labels")),
        }
        parts.push(format!("{} words", fmt_thousands(c.words)));
        let foot = p.layout(parts.join(" \u{b7} "), FontId::proportional(11.0), v.weak_text_color(), f32::INFINITY);
        let foot_pos = egui::pos2(inner.left(), inner.bottom() - foot.size().y);
        p.with_clip_rect(inner).galley(foot_pos, foot, v.weak_text_color());

        // Selecting, opening and dragging.
        if resp.clicked() {
            acts.push(OutlineAction::Select(c.id));
        }
        if resp.double_clicked() {
            acts.push(OutlineAction::Open(c.id));
        }
        if resp.drag_started() {
            egui::DragAndDrop::set_payload(ui.ctx(), c.id);
            acts.push(OutlineAction::Select(c.id));
        }
        if let Some(src) = dragged
            && src != c.id
            && let Some(pos) = ui.ctx().pointer_interact_pos().filter(|p| rect.expand2(vec2(6.0, 6.0)).contains(*p))
        {
            // Cards run left to right, so the near half decides the side.
            let before = pos.x < rect.center().x;
            let x = if before { rect.left() - 6.0 } else { rect.right() + 6.0 };
            ui.painter().rect_filled(
                egui::Rect::from_center_size(egui::pos2(x, rect.center().y), vec2(3.0, rect.height())),
                1.5,
                v.selection.stroke.color,
            );
            if released {
                acts.push(OutlineAction::Drop(src, c.id, if before { DropPos::Before } else { DropPos::After }));
            }
        }
        if !c.synopsis.is_empty() {
            resp.clone().on_hover_text(format!("{}\n\nDouble-click to open", c.synopsis));
        } else {
            resp.clone().on_hover_text("Double-click to open");
        }
        resp.context_menu(|ui| {
            if ui.button("Open in Edit").clicked() {
                acts.push(OutlineAction::Open(c.id));
                ui.close();
            }
            ui.separator();
            self.section_menus(ui, c.id, acts);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Book;

    #[test]
    fn cards_group_under_parts_in_book_order() {
        let mut b = Book::default();
        let first = b.roots[0].id;
        b.remove(first);
        let pro = b.add_child(None, "Prologue").unwrap();
        b.set_kind(pro, NodeKind::Front);
        let p1 = b.add_child(None, "Part One").unwrap();
        b.set_kind(p1, NodeKind::Part);
        let c1 = b.add_child(Some(p1), "One").unwrap();
        let s1 = b.add_child(Some(c1), "A scene").unwrap();
        let c2 = b.add_child(Some(p1), "Two").unwrap();
        let p2 = b.add_child(None, "Part Two").unwrap();
        b.set_kind(p2, NodeKind::Part);
        let c3 = b.add_child(Some(p2), "Three").unwrap();
        b.find_mut(c2).unwrap().status = Some(crate::model::Status::Done);
        let groups = collect(&b, &Filter::Status(Some(crate::model::Status::Done)));
        let shape: Vec<(Option<NodeId>, Vec<NodeId>)> =
            groups.iter().map(|g| (g.part.as_ref().map(|p| p.0), g.cards.iter().map(|c| c.id).collect())).collect();
        assert_eq!(shape, vec![(None, vec![pro]), (Some(p1), vec![c1, s1, c2]), (Some(p2), vec![c3])]);
        // The filter dims, it doesn't remove.
        let dims: Vec<bool> = groups[1].cards.iter().map(|c| c.dim).collect();
        assert_eq!(dims, vec![true, true, false]);
    }
}
