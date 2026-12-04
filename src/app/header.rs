//! The row above a section's title in the Edit view: its type, icon buttons
//! for status, point of view, labels, who's here and plotlines, and a one-line summary
//! of them all: "Chapter - Status: Done - POV: Sancho - Labels: 2".

use eframe::egui::{self, vec2, Color32, Rect, Sense, Stroke};

use super::{bible, labels, outline_filter, plot, status};
use crate::icons::{self, Icon};
use crate::model::{Node, NodeId, NodeKind};

/// The book-wide lists the menus offer.
pub(super) struct Choices<'a> {
    pub povs: &'a [(NodeId, String)],
    pub labels: &'a [(String, usize)],
    pub people: &'a [(NodeId, String)],
    pub places: &'a [(NodeId, String)],
    /// The section's POV character's colour, as on the cards.
    pub pov_color: Option<Color32>,
    pub plotlines: &'a [plot::PlotChoice],
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// A button face like every other button (light amber), or, when the value
/// has a colour of its own, a light wash of that colour: (fill, edge, icon).
fn face(ui: &egui::Ui, color: Option<Color32>, resp: &egui::Response) -> (Color32, Color32, Color32) {
    let v = ui.visuals();
    let state = if resp.is_pointer_button_down_on() {
        &v.widgets.active
    } else if resp.hovered() {
        &v.widgets.hovered
    } else {
        &v.widgets.inactive
    };
    let Some(c) = color else {
        return (state.weak_bg_fill, state.bg_stroke.color, v.text_color());
    };
    let deeper = if resp.is_pointer_button_down_on() { 0.14 } else if resp.hovered() { 0.08 } else { 0.0 };
    if v.dark_mode {
        let base = v.panel_fill;
        (mix(base, c, 0.38 + deeper), mix(base, c, 0.65), mix(c, Color32::WHITE, 0.35))
    } else {
        (mix(Color32::WHITE, c, 0.24 + deeper), mix(Color32::WHITE, c, 0.6), mix(c, Color32::BLACK, 0.28))
    }
}

/// A button with a line icon that opens a menu, coloured by `color` when
/// the value has one.
fn icon_menu(ui: &mut egui::Ui, icon: Icon, color: Option<Color32>, hover: &str, menu: impl FnOnce(&mut egui::Ui)) {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 24.0), Sense::click());
    let (fill, edge, ink) = face(ui, color, &resp);
    let radius = ui.visuals().widgets.inactive.corner_radius;
    ui.painter().rect(rect, radius, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(15.0, 15.0)), icon, ink);
    let resp = resp.on_hover_text(hover);
    egui::Popup::menu(&resp).show(menu);
}

/// Draw the row for `node`. Returns true if anything changed.
pub(super) fn header_row(ui: &mut egui::Ui, node: &mut Node, c: &Choices) -> bool {
    let mut changed = false;
    let weak = ui.visuals().weak_text_color();
    let pov_name = node.pov.and_then(|p| c.povs.iter().find(|(id, _)| *id == p)).map(|(_, n)| n.clone());
    let here: Vec<&str> = node
        .appearing
        .iter()
        .filter_map(|id| c.people.iter().chain(c.places).find(|(i, _)| i == id).map(|(_, n)| n.as_str()))
        .collect();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        // Type: what it's set to, or "Set Type" while it's only guessed from the title.
        let type_text = match node.kind {
            Some(k) => k.label(),
            None => "Set Type",
        };
        ui.menu_button(type_text, |ui| {
            let kind = node.kind();
            for (k, label) in NodeKind::CHOICES {
                if ui.radio(node.kind.is_some() && kind == k, label).clicked() {
                    node.kind = Some(k);
                    changed = true;
                    ui.close();
                }
            }
        });
        ui.add_space(4.0);
        icon_menu(ui, Icon::Status, node.status.map(status::color), "Status: Draft, Revised or Done", |ui| {
            if let Some(s) = status::status_menu(ui, node.status) {
                node.status = s;
                changed = true;
            }
        });
        icon_menu(ui, Icon::Pov, c.pov_color, "Point of view", |ui| {
            if let Some(p) = outline_filter::pov_menu(ui, c.povs, node.pov) {
                node.pov = p;
                changed = true;
            }
        });
        icon_menu(ui, Icon::Label, None, "Labels: words of your own, to filter the outline by", |ui| {
            let salt = egui::Id::unique(("header_labels", node.id));
            if let Some(change) = labels::labels_menu(ui, salt, c.labels, &node.labels) {
                changed |= labels::apply(node, c.labels, change);
            }
        });
        icon_menu(ui, Icon::Characters, None, "Who\u{2019}s here: characters and places in this section", |ui| {
            if let Some((who, on)) = bible::appearing_menu(ui, c.people, c.places, &node.appearing) {
                if on {
                    node.appearing.push(who);
                } else {
                    node.appearing.retain(|a| *a != who);
                }
                changed = true;
            }
        });
        // Parts are headings in the Plot grid, so only sections join plotlines.
        let plotted = !c.plotlines.is_empty() && node.kind() != NodeKind::Part;
        if plotted {
            // Coloured by the first plotline the section is in.
            let color = c.plotlines.iter().find(|(id, _, _)| node.plot.contains_key(id)).map(|(_, _, col)| *col);
            icon_menu(ui, Icon::Plotline, color, "Plotlines this section moves forward", |ui| {
                if let Some((id, on)) = plot::plotlines_menu(ui, c.plotlines, &node.plot) {
                    if on {
                        node.plot.entry(id).or_default();
                    } else {
                        node.plot.remove(&id);
                    }
                    changed = true;
                }
            });
        }
        ui.add_space(6.0);
        let none = "None".to_string();
        let count = |n: usize| if n == 0 { none.clone() } else { n.to_string() };
        let mut summary = format!(
            "{} - Status: {} - POV: {} - Labels: {} - Here: {}",
            node.kind().label(),
            node.status.map_or(none.clone(), |s| s.label().to_string()),
            pov_name.clone().unwrap_or_else(|| none.clone()),
            count(node.labels.len()),
            count(here.len()),
        );
        let plots: Vec<&str> =
            c.plotlines.iter().filter(|(id, _, _)| node.plot.contains_key(id)).map(|(_, n, _)| n.as_str()).collect();
        if plotted {
            summary += &format!(" - Plotlines: {}", count(plots.len()));
        }
        let mut details = Vec::new();
        if !node.labels.is_empty() {
            details.push(format!("Labels: {}", node.labels.join(", ")));
        }
        if !here.is_empty() {
            details.push(format!("Here: {}", here.join(", ")));
        }
        if !plots.is_empty() {
            details.push(format!("Plotlines: {}", plots.join(", ")));
        }
        let resp = ui.add(egui::Label::new(egui::RichText::new(summary).small().color(weak)).truncate().sense(Sense::hover()));
        if !details.is_empty() {
            resp.on_hover_text(details.join("\n"));
        }
    });
    changed
}

impl super::App {
    /// Status, Point of view, Labels, Who's here and Plotlines submenus for a section's
    /// right-click menu, in the outline and on cards.
    pub(super) fn section_menus(&self, ui: &mut egui::Ui, id: NodeId, acts: &mut Vec<super::OutlineAction>) {
        use super::OutlineAction;
        let Some(n) = self.book.find(id) else { return };
        ui.menu_button("Status", |ui| {
            if let Some(s) = status::status_menu(ui, n.status) {
                acts.push(OutlineAction::SetStatus(id, s));
            }
        });
        ui.menu_button("Point of view", |ui| {
            if let Some(p) = outline_filter::pov_menu(ui, &outline_filter::pov_choices(&self.book), n.pov) {
                acts.push(OutlineAction::SetPov(id, p));
            }
        });
        ui.menu_button("Labels", |ui| {
            let salt = egui::Id::unique(("section_labels", id));
            if let Some(c) = labels::labels_menu(ui, salt, &self.book.labels(), &n.labels) {
                acts.push(OutlineAction::Label(id, c));
            }
        });
        ui.menu_button("Who\u{2019}s here", |ui| {
            let (people, places) = bible::cast(&self.book);
            if let Some((who, on)) = bible::appearing_menu(ui, &people, &places, &n.appearing) {
                acts.push(OutlineAction::Appearing(id, who, on));
            }
        });
        if n.kind() == NodeKind::Part {
            return;
        }
        ui.menu_button("Plotlines", |ui| {
            if let Some((plotline, on)) = plot::plotlines_menu(ui, &plot::plot_choices(&self.book), &n.plot) {
                acts.push(OutlineAction::Plot(id, plotline, on));
            }
        });
    }
}
