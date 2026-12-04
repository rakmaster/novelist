//! Story bible: facts on Characters and Background entries, the sections
//! each one appears in (named in the text, or marked by the writer), and a
//! map of appearances across the book.

use std::collections::HashMap;

use eframe::egui::{self, vec2, Align2, FontId, Sense, Stroke};

use super::App;
use crate::model::{Book, Fact, NodeId, NodeKind};
use crate::search::Match;

/// Where a character or entry turns up in one section.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Appearance {
    pub node: NodeId,
    /// Times the text names them.
    pub mentions: usize,
    /// The first of those, to jump to.
    pub first: Option<Match>,
    /// Marked by the writer as present.
    pub tagged: bool,
}

/// Sections where `id` is named (`mentions`) or marked, in outline order.
pub(super) fn appearances(book: &Book, mentions: &[Match], id: NodeId) -> Vec<Appearance> {
    let mut named: HashMap<NodeId, (usize, Match)> = HashMap::new();
    for m in mentions {
        named.entry(m.node).or_insert((0, m.clone())).0 += 1;
    }
    let mut out = Vec::new();
    for (node, _, _) in book.flatten() {
        let tagged = book.find(node).is_some_and(|n| n.appearing.contains(&id));
        let (mentions, first) = match named.remove(&node) {
            Some((c, m)) => (c, Some(m)),
            None => (0, None),
        };
        if mentions > 0 || tagged {
            out.push(Appearance { node, mentions, first, tagged });
        }
    }
    out
}

/// What to do after a click in a list or the map.
pub(super) enum Jump {
    /// Go to a mention in the text.
    Mention(Match),
    /// Open a section that only has them marked.
    Section(NodeId),
}

impl Appearance {
    fn jump(&self) -> Jump {
        match &self.first {
            Some(m) => Jump::Mention(m.clone()),
            None => Jump::Section(self.node),
        }
    }
}

/// "1.2  The Mills of Montiel" labels for sections, from the outline.
pub(super) fn section_labels(book: &Book) -> HashMap<NodeId, String> {
    let nums = book.chapter_numbers();
    book.flatten()
        .into_iter()
        .map(|(id, _, _)| {
            let title = book.find(id).map(|n| n.title.trim()).unwrap_or("");
            let title = if title.is_empty() { "(untitled)" } else { title };
            let label = match nums.get(&id) {
                Some(n) if !n.is_empty() => format!("{n}. {title}"),
                _ => title.to_string(),
            };
            (id, label)
        })
        .collect()
}

/// The "Appears in" list on a character or entry.
pub(super) fn appearances_ui(
    ui: &mut egui::Ui,
    list: &[Appearance],
    labels: &HashMap<NodeId, String>,
    empty: &str,
) -> Option<Jump> {
    ui.heading("Appears in");
    if list.is_empty() {
        ui.weak(empty);
        return None;
    }
    let mentions: usize = list.iter().map(|a| a.mentions).sum();
    let plural = |n: usize, w: &str| if n == 1 { format!("1 {w}") } else { format!("{n} {w}s") };
    ui.label(format!("{} \u{b7} {}", plural(list.len(), "section"), plural(mentions, "mention")));
    let mut jump = None;
    for a in list {
        ui.horizontal(|ui| {
            let label = labels.get(&a.node).map(String::as_str).unwrap_or("(untitled)");
            if ui.link(label).clicked() {
                jump = Some(a.jump());
            }
            if a.mentions > 0 {
                ui.weak(format!("\u{d7}{}", a.mentions));
            }
            if a.tagged {
                ui.weak(if a.mentions == 0 { "marked, not named" } else { "marked" })
                    .on_hover_text("You marked them as in this section.");
            }
        });
    }
    jump
}

/// The editable list of facts. Returns true if anything changed.
pub(super) fn facts_ui(ui: &mut egui::Ui, facts: &mut Vec<Fact>) -> bool {
    let mut changed = false;
    ui.label(egui::RichText::new("Facts").weak().small())
        .on_hover_text("Short facts to keep straight, such as eyes: grey, age: 50 or capital: Varindria.");
    let mut remove = None;
    let width = ui.available_width();
    for (i, f) in facts.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut f.key).hint_text("eyes").desired_width(130.0));
            changed |= r.changed();
            let r = ui.add(egui::TextEdit::singleline(&mut f.value).hint_text("grey").desired_width((width - 180.0).max(80.0)));
            changed |= r.changed();
            if ui.small_button("\u{d7}").on_hover_text("Remove this fact").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        facts.remove(i);
        changed = true;
    }
    if ui.small_button("+ Fact").clicked() {
        facts.push(Fact::default());
        changed = true;
    }
    changed
}

/// (id, name) pairs for a menu.
pub(super) type Names = Vec<(NodeId, String)>;

/// Characters and Background entries, as (id, name) lists for menus.
pub(super) fn cast(book: &Book) -> (Names, Names) {
    let name = |n: &str| if n.trim().is_empty() { "(unnamed)".to_string() } else { n.trim().to_string() };
    (
        book.characters.iter().map(|c| (c.id, name(&c.name))).collect(),
        book.world.iter().map(|e| (e.id, name(&e.name))).collect(),
    )
}

/// Checkboxes to mark who and what is in a section. Returns a change.
pub(super) fn appearing_menu(
    ui: &mut egui::Ui,
    people: &[(NodeId, String)],
    places: &[(NodeId, String)],
    current: &[NodeId],
) -> Option<(NodeId, bool)> {
    if people.is_empty() && places.is_empty() {
        ui.weak("Add characters or Background entries first.");
        return None;
    }
    ui.weak("Mark who and what is in this section,\neven where the text doesn't name them.");
    let mut out = None;
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        for (title, list) in [("Characters", people), ("Background", places)] {
            if list.is_empty() {
                continue;
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new(title).small().weak());
            for (id, name) in list {
                let mut on = current.contains(id);
                if ui.checkbox(&mut on, name).changed() {
                    out = Some((*id, on));
                }
            }
        }
    });
    out
}

/// Short text for the header button: "Sancho, The Inn" or "Sancho +2".
pub(super) fn appearing_summary(people: &[(NodeId, String)], places: &[(NodeId, String)], ids: &[NodeId]) -> Option<String> {
    let name = |id: &NodeId| people.iter().chain(places).find(|(i, _)| i == id).map(|(_, n)| n.as_str());
    let names: Vec<&str> = ids.iter().filter_map(name).collect();
    match names.len() {
        0 => None,
        1 | 2 => Some(names.join(", ")),
        n => Some(format!("{} +{}", names[0], n - 1)),
    }
}

/// Runs of at least this many sections without a character, between their
/// first and last appearance, are drawn on the map as a gap.
const GAP: usize = 5;

/// Gaps of `GAP` or more columns between the first and last `true`.
fn gaps(present: &[bool]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut last: Option<usize> = None;
    for (i, &p) in present.iter().enumerate() {
        if p {
            if let Some(l) = last
                && i - l > GAP
            {
                out.push(l + 1..i);
            }
            last = Some(i);
        }
    }
    out
}

/// Which list the map shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MapOf {
    Characters,
    Background,
}

impl App {
    /// A grid of who appears where: a row per character (or entry), a
    /// column per section in book order. Dots are mentions, growing with
    /// how many; rings are sections where they're marked but not named.
    pub(super) fn appearances_map(&mut self, ui: &mut egui::Ui, of: MapOf) {
        let book = &self.book;
        let cols: Vec<NodeId> = book
            .flatten()
            .into_iter()
            .map(|(id, _, _)| id)
            .filter(|id| book.find(*id).is_some_and(|n| n.kind() != NodeKind::Part))
            .collect();
        let rows: Vec<(NodeId, String, String)> = match of {
            MapOf::Characters => book.characters.iter().map(|c| (c.id, c.name.clone(), c.role.clone())).collect(),
            MapOf::Background => book.world.iter().map(|e| (e.id, e.name.clone(), e.category.clone())).collect(),
        };
        ui.heading("Appearances");
        ui.weak(
            "Each column is a section, in book order. A dot means the text names them there, bigger for more \
             mentions. A ring means you marked them as in the section. Click a dot to go there.",
        );
        ui.add_space(6.0);
        if rows.is_empty() || cols.is_empty() {
            ui.weak(match of {
                MapOf::Characters => "Add characters and some sections to see where they appear.",
                MapOf::Background => "Add Background entries and some sections to see where they appear.",
            });
            return;
        }
        let labels = section_labels(book);
        let nums = book.chapter_numbers();
        let mentions = self.mention_cache.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
        let grid: Vec<Vec<Option<Appearance>>> = rows
            .iter()
            .map(|(id, _, _)| {
                let list = appearances(book, mentions.get(id).map(Vec::as_slice).unwrap_or(&[]), *id);
                let mut by: HashMap<NodeId, Appearance> = list.into_iter().map(|a| (a.node, a)).collect();
                cols.iter().map(|c| by.remove(c)).collect()
            })
            .collect();

        let name_w = 170.0;
        let cell = 22.0;
        let head_h = 24.0;
        let text = ui.visuals().text_color();
        let weak = ui.visuals().weak_text_color();
        let accent = ui.visuals().selection.stroke.color;
        let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let mut jump = None;
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            let size = vec2(name_w + cell * cols.len() as f32 + 8.0, head_h + cell * rows.len() as f32 + 8.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let p = ui.painter_at(rect);
            let origin = rect.min;
            // Column numbers, with the section title on hover.
            for (ci, c) in cols.iter().enumerate() {
                let x = origin.x + name_w + cell * (ci as f32 + 0.5);
                let num = nums.get(c).cloned().unwrap_or_else(|| "\u{b7}".into());
                p.text(egui::pos2(x, origin.y + head_h * 0.5), Align2::CENTER_CENTER, num, FontId::proportional(10.0), weak);
                let col = egui::Rect::from_center_size(egui::pos2(x, origin.y + head_h * 0.5), vec2(cell, head_h));
                ui.interact(col, ui.scope_id().with(("col", ci)), Sense::hover())
                    .on_hover_text(labels.get(c).cloned().unwrap_or_default());
            }
            for (ri, (_, name, sub)) in rows.iter().enumerate() {
                let y = origin.y + head_h + cell * (ri as f32 + 0.5);
                if ri % 2 == 0 {
                    let band = egui::Rect::from_min_size(egui::pos2(origin.x, y - cell * 0.5), vec2(size.x - 8.0, cell));
                    p.rect_filled(band, 0.0, line.gamma_multiply(0.18));
                }
                let name = if name.trim().is_empty() { "(unnamed)" } else { name.trim() };
                let name_rect = egui::Rect::from_min_size(egui::pos2(origin.x, y - cell * 0.5), vec2(name_w - 8.0, cell));
                p.with_clip_rect(name_rect).text(
                    egui::pos2(origin.x + 4.0, y),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(12.5),
                    text,
                );
                if !sub.trim().is_empty() {
                    ui.interact(name_rect, ui.scope_id().with(("name", ri)), Sense::hover())
                        .on_hover_text(format!("{name} \u{b7} {}", sub.trim()));
                }
                let present: Vec<bool> = grid[ri].iter().map(Option::is_some).collect();
                for g in gaps(&present) {
                    let x0 = origin.x + name_w + cell * (g.start as f32 + 0.15);
                    let x1 = origin.x + name_w + cell * (g.end as f32 - 0.15);
                    p.line_segment([egui::pos2(x0, y), egui::pos2(x1, y)], Stroke::new(1.0, weak.gamma_multiply(0.5)));
                    let span = egui::Rect::from_min_max(egui::pos2(x0, y - cell * 0.4), egui::pos2(x1, y + cell * 0.4));
                    ui.interact(span, ui.scope_id().with(("gap", ri, g.start)), Sense::hover())
                        .on_hover_text(format!("Not in the next {} sections", g.len()));
                }
                for (ci, a) in grid[ri].iter().enumerate() {
                    let Some(a) = a else { continue };
                    let center = egui::pos2(origin.x + name_w + cell * (ci as f32 + 0.5), y);
                    if a.mentions > 0 {
                        let r = (3.0 + (a.mentions as f32).sqrt() * 1.4).min(8.0);
                        p.circle_filled(center, r, accent);
                    } else {
                        p.circle_stroke(center, 4.5, Stroke::new(1.5, accent));
                    }
                    let hit = egui::Rect::from_center_size(center, vec2(cell, cell));
                    let id = ui.scope_id().with(("cell", ri, ci));
                    let resp = ui.interact(hit, id, Sense::click());
                    if resp.clicked() {
                        jump = Some(a.jump());
                    }
                    let section = labels.get(&a.node).cloned().unwrap_or_default();
                    let what = match (a.mentions, a.tagged) {
                        (0, _) => "marked as here".to_string(),
                        (1, t) => format!("1 mention{}", if t { ", marked" } else { "" }),
                        (n, t) => format!("{n} mentions{}", if t { ", marked" } else { "" }),
                    };
                    resp.on_hover_text(format!("{name}\n{section}\n{what}"));
                }
            }
        });
        if let Some(j) = jump {
            self.follow(j);
        }
    }

    /// Go to a mention, or open a section where they're only marked.
    pub(super) fn follow(&mut self, j: Jump) {
        match j {
            Jump::Mention(m) => {
                self.selected = Some(m.node);
                self.goto_match(&m);
            }
            Jump::Section(id) => {
                self.show_text();
                self.selected = Some(id);
                self.scroll_request = Some(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearances_combine_mentions_and_marks_in_book_order() {
        let mut b = Book::default();
        let one = b.roots[0].id;
        let two = b.add_child(None, "Two").unwrap();
        let three = b.add_child(None, "Three").unwrap();
        let sancho = b.add_character("Sancho");
        b.set_appearing(two, sancho, true);
        b.set_appearing(three, sancho, true);
        let m = |node, at| Match { node, range: at..at + 6 };
        let mentions = vec![m(three, 0), m(one, 4), m(three, 20)];
        let got = appearances(&b, &mentions, sancho);
        let shape: Vec<(NodeId, usize, bool)> = got.iter().map(|a| (a.node, a.mentions, a.tagged)).collect();
        assert_eq!(shape, vec![(one, 1, false), (two, 0, true), (three, 2, true)]);
        assert_eq!(got[2].first, Some(m(three, 0)));
    }

    #[test]
    fn gaps_only_between_appearances() {
        let t = true;
        let f = false;
        assert_eq!(gaps(&[f, f, t, f, f, f, f, f, t, f, f, f, f, f, f]), vec![3..8]);
        assert!(gaps(&[t, f, f, f, f, t]).is_empty());
        assert!(gaps(&[t, f, f, f, f, f, f]).is_empty());
    }

    #[test]
    fn summary_of_who_is_here() {
        let mut b = Book::default();
        let a = b.add_character("Sancho");
        let c = b.add_character("Dulcinea");
        let inn = b.add_world_entry("Place", "The Inn");
        let (people, places) = cast(&b);
        assert_eq!(appearing_summary(&people, &places, &[]), None);
        assert_eq!(appearing_summary(&people, &places, &[a, inn]).as_deref(), Some("Sancho, The Inn"));
        assert_eq!(appearing_summary(&people, &places, &[a, c, inn]).as_deref(), Some("Sancho +2"));
    }
}
