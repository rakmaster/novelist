//! The Plot tab: the book's plotlines as a grid, sections down the side and
//! one column per plotline. A filled cell means the section moves that
//! plotline forward, with a short note of how. Clicking an empty cell puts
//! the section in the plotline; clicking a filled one edits its note.
//! Plotline colours come from their place in the list, as POV colours do.

use super::*;
use crate::model::{Book, Node, NodeKind};
use std::collections::BTreeMap;

/// Muted colours for plotlines, one per plotline in list order.
const PLOT_COLORS: [Color32; 8] = [
    Color32::from_rgb(0xB8, 0x55, 0x38),
    Color32::from_rgb(0x3E, 0x8F, 0x9C),
    Color32::from_rgb(0x8E, 0x6C, 0xB0),
    Color32::from_rgb(0xB0, 0x86, 0x22),
    Color32::from_rgb(0x5E, 0x8C, 0x4E),
    Color32::from_rgb(0x4F, 0x6F, 0xA8),
    Color32::from_rgb(0xB0, 0x5A, 0x80),
    Color32::from_rgb(0x7A, 0x6A, 0x5C),
];

/// The colour a plotline has in the grid, on cards and in the outline.
pub(super) fn plotline_color(book: &Book, id: NodeId) -> Option<Color32> {
    book.plotlines.iter().position(|p| p.id == id).map(|i| PLOT_COLORS[i % PLOT_COLORS.len()])
}

/// A plotline as the menus offer it: id, display name and colour.
pub(super) type PlotChoice = (NodeId, String, Color32);

pub(super) fn plot_choices(book: &Book) -> Vec<PlotChoice> {
    book.plotlines
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let name = if p.name.trim().is_empty() { "(unnamed)".to_string() } else { p.name.clone() };
            (p.id, name, PLOT_COLORS[i % PLOT_COLORS.len()])
        })
        .collect()
}

/// Tick the plotlines a section moves forward. Returns the one changed.
pub(super) fn plotlines_menu(
    ui: &mut egui::Ui,
    choices: &[PlotChoice],
    current: &BTreeMap<NodeId, String>,
) -> Option<(NodeId, bool)> {
    if choices.is_empty() {
        ui.weak("Add plotlines in the Plot tab, then choose which ones this section moves forward.");
        return None;
    }
    let mut changed = None;
    for (id, name, color) in choices {
        let mut on = current.contains_key(id);
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, *color);
            if ui.checkbox(&mut on, name).changed() {
                changed = Some((*id, on));
            }
        });
    }
    changed
}

/// A row of the grid: a part's heading, or a section.
#[derive(Debug)]
enum GridRow {
    Part { title: String },
    Section { id: NodeId, label: String, synopsis: String, plot: BTreeMap<NodeId, String>, dim: bool },
}

fn grid_rows(book: &Book, filter: &Filter) -> Vec<GridRow> {
    fn walk(nodes: &[Node], nums: &HashMap<NodeId, String>, filter: &Filter, out: &mut Vec<GridRow>) {
        for n in nodes {
            let title = if n.title.trim().is_empty() { "(untitled)".to_string() } else { n.title.trim().to_string() };
            if n.kind() == NodeKind::Part {
                out.push(GridRow::Part { title });
            } else {
                let label = match nums.get(&n.id) {
                    Some(num) if !num.is_empty() => format!("{num} \u{b7} {title}"),
                    _ => title,
                };
                out.push(GridRow::Section {
                    id: n.id,
                    label,
                    synopsis: n.synopsis.trim().to_string(),
                    plot: n.plot.clone(),
                    dim: !filter.matches(n),
                });
            }
            walk(&n.children, nums, filter, out);
        }
    }
    let mut out = Vec::new();
    walk(&book.roots, &book.chapter_numbers(), filter, &mut out);
    out
}

/// What the writer did in the grid this frame.
enum PlotAct {
    Add,
    StartRename(NodeId),
    Rename(NodeId, String),
    Describe(NodeId, String),
    Move(NodeId, isize),
    Delete(NodeId),
    Toggle(NodeId, NodeId, bool),
    StartNote(NodeId, NodeId),
    Note(NodeId, NodeId, String),
}

const LABEL_W: f32 = 240.0;
const COL_W: f32 = 200.0;
const ROW_H: f32 = 66.0;
const PART_H: f32 = 32.0;
const HEAD_H: f32 = 34.0;
const GAP: f32 = 6.0;

/// A plotline's cell colour: a light wash of its colour on the page.
fn wash(v: &egui::Visuals, c: Color32) -> Color32 {
    let base = v.extreme_bg_color;
    let t = if v.dark_mode { 0.30 } else { 0.16 };
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(m(base.r(), c.r()), m(base.g(), c.g()), m(base.b(), c.b()))
}

impl App {
    pub(super) fn plot_tab(&mut self, ui: &mut egui::Ui) {
        let mut outline = Vec::new();
        let mut acts = Vec::new();
        let choices = plot_choices(&self.book);
        let counts = self.book.plotline_counts();
        let descriptions: HashMap<NodeId, String> =
            self.book.plotlines.iter().map(|p| (p.id, p.description.clone())).collect();
        egui::Panel::top("plot_toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(f) = self.outline_filter_ui(ui) {
                    outline.push(OutlineAction::Filter(f));
                }
                self.match_note(ui);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("+ Plotline").on_hover_text("Add a plotline: a thread of the story").clicked() {
                        acts.push(PlotAct::Add);
                    }
                });
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if choices.is_empty() {
                self.plot_empty(ui, &mut acts);
                return;
            }
            let rows = grid_rows(&self.book, &self.outline_filter);
            let width = LABEL_W + COL_W * choices.len() as f32 + 8.0;
            // The plotline names stay put while the grid scrolls down under them.
            egui::ScrollArea::horizontal()
                .id_salt("plot_head")
                .horizontal_scroll_offset(self.plot_scroll_x)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .scroll_source(egui::scroll_area::ScrollSource::NONE)
                .show(ui, |ui| self.plot_header(ui, width, &choices, &counts, &descriptions, &mut acts));
            ui.separator();
            let out = egui::ScrollArea::both().id_salt("plot_body").auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for row in &rows {
                    self.plot_row(ui, row, width, &choices, &mut outline, &mut acts);
                }
                ui.add_space(24.0);
            });
            if (out.state.clamped_offset().x - self.plot_scroll_x).abs() > 0.5 {
                self.plot_scroll_x = out.state.clamped_offset().x;
                ui.ctx().request_repaint();
            }
        });
        for a in outline {
            self.apply(a);
        }
        for a in acts {
            self.plot_apply(a);
        }
    }

    fn plot_empty(&self, ui: &mut egui::Ui, acts: &mut Vec<PlotAct>) {
        ui.add_space(60.0);
        ui.vertical_centered(|ui| {
            ui.set_max_width(460.0);
            ui.label(egui::RichText::new("Plotlines").size(17.0).strong());
            ui.add_space(6.0);
            ui.weak(
                "A plotline is one thread of your story, such as the main quest, a romance or a mystery, \
                 running through many sections. Add one, then click the grid wherever a section moves it forward.",
            );
            ui.add_space(12.0);
            if ui.button("Add a plotline").clicked() {
                acts.push(PlotAct::Add);
            }
        });
    }

    fn plot_header(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        choices: &[PlotChoice],
        counts: &HashMap<NodeId, usize>,
        descriptions: &HashMap<NodeId, String>,
        acts: &mut Vec<PlotAct>,
    ) {
        let (row, _) = ui.allocate_exact_size(vec2(width, HEAD_H), Sense::hover());
        let v = ui.visuals().clone();
        ui.painter().text(
            egui::pos2(row.left() + 8.0, row.center().y),
            Align2::LEFT_CENTER,
            "Sections",
            FontId::proportional(11.0),
            v.weak_text_color(),
        );
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        for (i, (id, name, color)) in choices.iter().enumerate() {
            let rect = egui::Rect::from_min_size(
                egui::pos2(row.left() + LABEL_W + COL_W * i as f32 + GAP / 2.0, row.top()),
                vec2(COL_W - GAP, HEAD_H),
            );
            if let Some((rid, text, fresh)) = &mut self.plot_rename
                && rid == id
            {
                let resp = ui.put(rect.shrink2(vec2(0.0, 4.0)), egui::TextEdit::singleline(text).hint_text("Plotline name"));
                if *fresh {
                    resp.request_focus();
                    *fresh = false;
                }
                if resp.lost_focus() {
                    if !escape {
                        acts.push(PlotAct::Rename(*id, text.clone()));
                    }
                    self.plot_rename = None;
                }
                continue;
            }
            let resp = ui.interact(rect, ui.scope_id().with(("plot_head", id)), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, 6.0, v.widgets.hovered.bg_fill);
            }
            ui.painter().circle_filled(egui::pos2(rect.left() + 10.0, rect.center().y), 5.0, *color);
            let n = counts.get(id).copied().unwrap_or(0);
            let count = ui.painter().layout_no_wrap(n.to_string(), FontId::proportional(11.0), v.weak_text_color());
            let name_w = rect.width() - 30.0 - count.size().x - 8.0;
            let mut job = egui::text::LayoutJob::single_section(
                name.clone(),
                egui::TextFormat { font_id: FontId::proportional(13.0), color: v.strong_text_color(), ..Default::default() },
            );
            job.wrap.max_width = name_w;
            job.wrap.max_rows = 1;
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(egui::pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0), galley, v.text_color());
            ui.painter().galley(
                egui::pos2(rect.right() - 6.0 - count.size().x, rect.center().y - count.size().y / 2.0),
                count,
                v.weak_text_color(),
            );
            let hover = match descriptions.get(id).map(|d| d.trim()).filter(|d| !d.is_empty()) {
                Some(d) => format!("{name}\n{d}\n\nClick for options"),
                None => format!("{name}\n\nClick for options"),
            };
            let resp = resp.on_hover_text(hover);
            egui::Popup::menu(&resp).show(|ui| {
                ui.set_min_width(220.0);
                if ui.button("Rename\u{2026}").clicked() {
                    acts.push(PlotAct::StartRename(*id));
                    ui.close();
                }
                ui.weak("What it's about");
                let mut d = descriptions.get(id).cloned().unwrap_or_default();
                if ui
                    .add(egui::TextEdit::multiline(&mut d).desired_rows(3).desired_width(220.0).hint_text("A line or two"))
                    .changed()
                {
                    acts.push(PlotAct::Describe(*id, d));
                }
                ui.separator();
                if ui.add_enabled(i > 0, egui::Button::new("Move left")).clicked() {
                    acts.push(PlotAct::Move(*id, -1));
                }
                if ui.add_enabled(i + 1 < choices.len(), egui::Button::new("Move right")).clicked() {
                    acts.push(PlotAct::Move(*id, 1));
                }
                ui.separator();
                if ui.button("Delete plotline").on_hover_text("Its notes go too. Edit \u{2192} Undo brings it back.").clicked() {
                    acts.push(PlotAct::Delete(*id));
                    ui.close();
                }
            });
        }
    }

    fn plot_row(
        &mut self,
        ui: &mut egui::Ui,
        row: &GridRow,
        width: f32,
        choices: &[PlotChoice],
        outline: &mut Vec<OutlineAction>,
        acts: &mut Vec<PlotAct>,
    ) {
        let v = ui.visuals().clone();
        let (id, label, synopsis, plot, dim) = match row {
            GridRow::Part { title } => {
                let (rect, _) = ui.allocate_exact_size(vec2(width, PART_H), Sense::hover());
                let g = ui.painter().text(
                    egui::pos2(rect.left() + 8.0, rect.bottom() - 8.0),
                    Align2::LEFT_BOTTOM,
                    title,
                    FontId::proportional(13.0),
                    v.strong_text_color(),
                );
                ui.painter().hline(
                    g.right() + 10.0..=rect.right(),
                    g.center().y,
                    Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color),
                );
                return;
            }
            GridRow::Section { id, label, synopsis, plot, dim } => (*id, label, synopsis, plot, *dim),
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
        let mut p = ui.painter_at(rect);
        if dim {
            p.set_opacity(0.4);
        }
        // The section's name: click to select, double-click to open in Edit.
        let name_rect = egui::Rect::from_min_size(rect.min + vec2(0.0, GAP / 2.0), vec2(LABEL_W - GAP, ROW_H - GAP));
        let resp = ui.interact(name_rect, ui.scope_id().with(("plot_name", id)), Sense::click());
        if self.selected == Some(id) && self.front.is_none() {
            p.rect_filled(name_rect, 6.0, v.selection.bg_fill.gamma_multiply(0.5));
        } else if resp.hovered() {
            p.rect_filled(name_rect, 6.0, v.widgets.hovered.bg_fill);
        }
        let inner = name_rect.shrink2(vec2(8.0, 7.0));
        let mut job = egui::text::LayoutJob::single_section(
            label.clone(),
            egui::TextFormat { font_id: FontId::proportional(13.0), color: v.strong_text_color(), ..Default::default() },
        );
        job.wrap.max_width = inner.width();
        job.wrap.max_rows = 2;
        let head = p.layout_job(job);
        let head_h = head.size().y;
        p.galley(inner.min, head, v.text_color());
        if !synopsis.is_empty() && head_h < 20.0 {
            let mut job = egui::text::LayoutJob::single_section(
                synopsis.clone(),
                egui::TextFormat {
                    font_id: FontId::new(12.0, FontFamily::Name(editor::SERIF.into())),
                    color: v.weak_text_color(),
                    italics: true,
                    ..Default::default()
                },
            );
            job.wrap.max_width = inner.width();
            job.wrap.max_rows = 2;
            p.galley(egui::pos2(inner.left(), inner.top() + head_h + 2.0), p.layout_job(job), v.weak_text_color());
        }
        if resp.clicked() {
            outline.push(OutlineAction::Select(id));
        }
        if resp.double_clicked() {
            outline.push(OutlineAction::Open(id));
        }
        resp.on_hover_text(if synopsis.is_empty() {
            "Double-click to open".to_string()
        } else {
            format!("{synopsis}\n\nDouble-click to open")
        });

        // One cell per plotline.
        for (i, (pid, pname, color)) in choices.iter().enumerate() {
            let cell = egui::Rect::from_min_size(
                egui::pos2(rect.left() + LABEL_W + COL_W * i as f32 + GAP / 2.0, rect.top() + GAP / 2.0),
                vec2(COL_W - GAP, ROW_H - GAP),
            );
            if let Some((s, pl, text, fresh)) = &mut self.plot_edit
                && *s == id
                && pl == pid
            {
                let edit = egui::TextEdit::multiline(text)
                    .font(FontId::proportional(12.0))
                    .hint_text(format!("What happens to \u{201C}{pname}\u{201D} here"))
                    .margin(egui::Margin::symmetric(8, 6));
                let resp = ui.put(cell, edit);
                if *fresh {
                    resp.request_focus();
                    *fresh = false;
                }
                if resp.lost_focus() {
                    acts.push(PlotAct::Note(id, *pid, text.clone()));
                    self.plot_edit = None;
                }
                continue;
            }
            let resp = ui.interact(cell, ui.scope_id().with(("plot_cell", id, pid)), Sense::click());
            match plot.get(pid) {
                Some(note) => {
                    p.rect_filled(cell, 6.0, wash(&v, *color));
                    let bar = egui::Rect::from_min_size(cell.min, vec2(3.0, cell.height()));
                    p.rect_filled(bar, egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, *color);
                    if resp.hovered() {
                        p.rect_stroke(cell, 6.0, Stroke::new(1.0, color.gamma_multiply(0.7)), egui::StrokeKind::Inside);
                    }
                    let inner = cell.shrink2(vec2(10.0, 7.0));
                    let (text, col) = if note.trim().is_empty() {
                        (if resp.hovered() { "Add a note" } else { "" }.to_string(), v.weak_text_color())
                    } else {
                        (note.trim().to_string(), v.text_color())
                    };
                    let mut job = egui::text::LayoutJob::single_section(
                        text,
                        egui::TextFormat { font_id: FontId::proportional(12.0), color: col, ..Default::default() },
                    );
                    job.wrap.max_width = inner.width();
                    job.wrap.max_rows = 3;
                    p.galley(inner.min, p.layout_job(job), col);
                    if resp.clicked() {
                        acts.push(PlotAct::StartNote(id, *pid));
                    }
                    let resp = if note.trim().is_empty() { resp } else { resp.on_hover_text(note.trim()) };
                    resp.context_menu(|ui| {
                        if ui.button("Edit note").clicked() {
                            acts.push(PlotAct::StartNote(id, *pid));
                            ui.close();
                        }
                        if ui.button(format!("Take out of \u{201C}{pname}\u{201D}")).clicked() {
                            acts.push(PlotAct::Toggle(id, *pid, false));
                            ui.close();
                        }
                    });
                }
                None => {
                    if resp.hovered() {
                        p.rect_stroke(cell, 6.0, Stroke::new(1.0, color.gamma_multiply(0.6)), egui::StrokeKind::Inside);
                        p.text(cell.center(), Align2::CENTER_CENTER, "+", FontId::proportional(16.0), *color);
                    } else {
                        p.rect_filled(cell, 6.0, v.faint_bg_color);
                    }
                    if resp.clicked() {
                        acts.push(PlotAct::Toggle(id, *pid, true));
                        acts.push(PlotAct::StartNote(id, *pid));
                    }
                    resp.on_hover_text(format!("Put this section in \u{201C}{pname}\u{201D}"));
                }
            }
        }
    }

    fn plot_apply(&mut self, a: PlotAct) {
        match a {
            PlotAct::Add => {
                self.snapshot();
                let name = format!("Plotline {}", self.book.plotlines.len() + 1);
                let id = self.book.add_plotline(&name);
                self.plot_rename = Some((id, name, true));
                self.dirty = true;
            }
            PlotAct::StartRename(id) => {
                if let Some(p) = self.book.plotlines.iter().find(|p| p.id == id) {
                    self.plot_rename = Some((id, p.name.clone(), true));
                }
            }
            PlotAct::Rename(id, name) => {
                let name = name.trim().to_string();
                if !name.is_empty() && self.book.plotlines.iter().any(|p| p.id == id && p.name != name) {
                    self.snapshot();
                    if let Some(p) = self.book.plotlines.iter_mut().find(|p| p.id == id) {
                        p.name = name;
                    }
                    self.dirty = true;
                }
            }
            PlotAct::Describe(id, text) => {
                if let Some(p) = self.book.plotlines.iter_mut().find(|p| p.id == id) {
                    p.description = text;
                    self.dirty = true;
                }
            }
            PlotAct::Move(id, by) => self.structural(|b| b.move_plotline(id, by)),
            PlotAct::Delete(id) => {
                self.structural(|b| b.remove_plotline(id));
                if self.outline_filter == Filter::Plotline(id) {
                    self.outline_filter = Filter::All;
                }
            }
            PlotAct::Toggle(s, p, on) => self.structural(|b| b.set_in_plotline(s, p, on)),
            PlotAct::StartNote(s, p) => {
                let note = self.book.find(s).and_then(|n| n.plot.get(&p)).cloned().unwrap_or_default();
                self.plot_edit = Some((s, p, note, true));
            }
            PlotAct::Note(s, p, text) => {
                let text = text.trim_end().to_string();
                if self.book.find(s).and_then(|n| n.plot.get(&p)).is_some_and(|old| *old != text) {
                    self.snapshot();
                    if let Some(n) = self.book.find_mut(s) {
                        n.plot.insert(p, text);
                    }
                    self.dirty = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_lists_parts_as_headings_and_dims_unmatched_sections() {
        let mut b = Book::default();
        let first = b.roots[0].id;
        b.remove(first);
        let part = b.add_child(None, "Part One").unwrap();
        b.set_kind(part, NodeKind::Part);
        let one = b.add_child(Some(part), "Departure").unwrap();
        let scene = b.add_child(Some(one), "At the inn").unwrap();
        let quest = b.add_plotline("Quest");
        b.set_in_plotline(scene, quest, true);
        let rows = grid_rows(&b, &Filter::Plotline(quest));
        let shape: Vec<String> = rows
            .iter()
            .map(|r| match r {
                GridRow::Part { title } => format!("part {title}"),
                GridRow::Section { label, dim, plot, .. } => format!("{label} dim={dim} plots={}", plot.len()),
            })
            .collect();
        assert_eq!(shape, vec!["part Part One", "1 \u{b7} Departure dim=true plots=0", "1.1 \u{b7} At the inn dim=false plots=1"]);
    }

    #[test]
    fn plotline_colours_follow_list_order() {
        let mut b = Book::default();
        let a = b.add_plotline("A");
        let c = b.add_plotline("B");
        assert_eq!(plotline_color(&b, a), Some(PLOT_COLORS[0]));
        assert_eq!(plotline_color(&b, c), Some(PLOT_COLORS[1]));
        b.move_plotline(c, -1);
        assert_eq!(plotline_color(&b, c), Some(PLOT_COLORS[0]));
        assert_eq!(plotline_color(&b, 999), None);
    }
}
