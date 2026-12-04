//! Focus mode: the current section alone, full screen, with no outline,
//! rail, toolbars or status bar. Its title and synopsis stay at the top and
//! the text scrolls beneath them. ⇧⌘F (or View → Focus mode) goes in
//! and out; Esc also leaves.

use super::*;

/// How long the "how to leave" hint stays on screen after entering.
const HINT_SECONDS: f64 = 4.0;

pub(super) struct Focus {
    /// The window was already full screen, so leaving focus mode keeps it so.
    was_fullscreen: bool,
    since: f64,
}

impl Focus {
    /// Focus mode in the window as it is, without the hint: screenshots are
    /// taken at a fixed window size.
    pub(super) fn for_screenshot() -> Self {
        Focus { was_fullscreen: true, since: f64::NEG_INFINITY }
    }
}

impl App {
    /// Focus mode needs a section of text to show: the Text side of Edit
    /// with a section selected (not the front matter).
    fn can_focus(&self) -> bool {
        self.tab == Tab::Edit
            && self.side == Side::Text
            && self.front.is_none()
            && self.selected.is_some_and(|id| self.book.find(id).is_some())
    }

    pub(super) fn toggle_focus(&mut self, ctx: &egui::Context) {
        match self.focus.take() {
            Some(f) => {
                if !f.was_fullscreen {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
            }
            None => {
                if !self.can_focus() {
                    self.message = "Select a section in the outline to write in focus mode.".into();
                    return;
                }
                let was_fullscreen = ctx.input(|i| i.viewport().fullscreen).unwrap_or(false);
                if !was_fullscreen {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                }
                self.focus = Some(Focus { was_fullscreen, since: ctx.input(|i| i.time) });
            }
        }
    }

    pub(super) fn focus_ui(&mut self, ui: &mut egui::Ui, fmt: Option<FormatCmd>) {
        let ctx = ui.ctx().clone();
        // Esc leaves, unless it's closing a menu, ending a rename or
        // dismissing the end-of-sprint celebration first.
        let esc = ctx.input(|i| i.key_pressed(Key::Escape)) && self.sprint_done.is_none();
        if esc && !egui::Popup::is_any_open(&ctx) || !self.can_focus() {
            self.toggle_focus(&ctx);
            return;
        }
        let fmt = self.fmt_focus.zip(fmt);
        let fill = ui.visuals().panel_fill;
        // The section's title and synopsis stay pinned at the top, a reminder
        // of what the section is for, while the text scrolls beneath them.
        let (title, synopsis) = self
            .selected
            .and_then(|id| self.book.find(id))
            .map(|n| (n.title.trim().to_string(), n.synopsis.trim().to_string()))
            .unwrap_or_default();
        let column = self.font_size * 39.0;
        egui::Panel::top("focus_heading")
            .frame(egui::Frame::NONE.fill(fill).inner_margin(egui::Margin { left: 24, right: 24, top: 40, bottom: 12 }))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.set_max_width(column.min(ui.available_width()));
                    let bold = FontFamily::Name(editor::SERIF_BOLD.into());
                    let name = if title.is_empty() { "Untitled" } else { title.as_str() };
                    ui.label(egui::RichText::new(name).font(FontId::new(self.font_size * 1.4, bold)));
                    if !synopsis.is_empty() {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(&synopsis).italics().color(ui.visuals().weak_text_color()));
                    }
                    ui.add_space(8.0);
                    ui.separator();
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(fill).inner_margin(egui::Margin { left: 24, right: 24, top: 0, bottom: 24 }))
            .show(ui, |ui| self.document_ui(ui, &[], fmt, true));

        self.sprint_corner(ui);
        let Some(f) = &self.focus else { return };
        let shown = ctx.input(|i| i.time) - f.since;
        if shown < HINT_SECONDS {
            let fade = (1.0 - (shown / HINT_SECONDS).powi(3)) as f32;
            let rect = ctx.content_rect();
            let color = ui.visuals().weak_text_color().gamma_multiply(fade);
            ui.painter().text(
                egui::pos2(rect.center().x, rect.top() + 20.0),
                Align2::CENTER_CENTER,
                "Esc or ⇧⌘F leaves focus mode",
                FontId::proportional(13.0),
                color,
            );
            ctx.request_repaint();
        }
    }
}
