use crate::format::{self, ListKind, Style};
use crate::grammar::{self, Found, GrammarChecker};
use crate::model::{Node, NodeId};
use crate::search::{self, Query};
use crate::spell::SpellChecker;
use eframe::egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{self, Align, Color32, FontFamily, FontId, Id, Key, Modifiers, Stroke, TextBuffer};
use std::ops::Range;

/// Word's "double" line spacing is about 2 x 1.15 of the font size.
const DOUBLE_SPACING: f32 = 2.3;
const SINGLE_SPACING: f32 = 1.45;
/// Standard manuscript: 0.5" first-line indent at 12 pt = 3 em.
const INDENT_EM: f32 = 3.0;
/// Standard manuscript: 6.5" text column at 12 pt = 39 em.
const COLUMN_EM: f32 = 39.0;

pub use crate::fonts::{SERIF, SERIF_BOLD};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatCmd {
    Bold,
    Italic,
    Underline,
    Heading(u8),
    UnorderedList,
    OrderedList,
    Note,
}

pub enum SpellAction {
    Ignore(String),
    Add(String),
    /// Ignore a grammar issue for this session: its rule and flagged text.
    IgnoreGrammar((String, String)),
    /// Turn off one of the grammar rules.
    GrammarRuleOff(String),
}

pub struct Env<'a> {
    pub spell: Option<&'a SpellChecker>,
    pub grammar: Option<&'a GrammarChecker>,
    pub spell_actions: &'a mut Vec<SpellAction>,
    pub query: Option<&'a Query>,
    pub current: Option<(NodeId, Range<usize>)>,
    /// The egui text-edit ID targeted by a pending format command.
    pub fmt: Option<(Id, FormatCmd)>,
    pub goto: Option<(NodeId, usize)>,
    pub font_size: f32,
    /// Standard manuscript layout: double-spaced, first-line indent, 6.5" column.
    pub manuscript: bool,
    pub last_focus: &'a mut Option<NodeId>,
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    crate::theme::add_system_ui_font(&mut fonts);
    crate::fonts::install(&mut fonts);
    ctx.set_fonts(fonts);
}

fn serif(bold: bool, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(if bold { SERIF_BOLD } else { SERIF }.into()))
}

fn contains(list: &[Range<usize>], pos: usize) -> bool {
    let i = list.partition_point(|r| r.end <= pos);
    list.get(i).is_some_and(|r| r.start <= pos)
}

/// Spelling and grammar checkers for a text, if they're on.
#[derive(Clone, Copy, Default)]
struct Checks<'a> {
    spell: Option<&'a SpellChecker>,
    grammar: Option<&'a GrammarChecker>,
}

/// Spelling is underlined in red and grammar in blue, as most editors do.
const SPELLING_RED: Color32 = Color32::from_rgb(220, 50, 50);
const GRAMMAR_BLUE: Color32 = Color32::from_rgb(40, 110, 225);

/// How editor text looks: its size, its colours (`weak` for the formatting
/// markers) and whether it's in manuscript layout.
#[derive(Clone, Copy)]
struct Look {
    size: f32,
    color: Color32,
    weak: Color32,
    manuscript: bool,
    /// Behind inline notes: a sticky-note amber.
    note: Color32,
}

/// The fill behind inline notes, in light or dark mode.
pub fn note_fill(visuals: &egui::Visuals) -> Color32 {
    if visuals.dark_mode { Color32::from_rgb(0x4A, 0x3F, 0x24) } else { Color32::from_rgb(0xF7, 0xEB, 0xC6) }
}

fn build_job(
    text: &str,
    wrap: f32,
    look: Look,
    highlights: &[Range<usize>],
    current: Option<&Range<usize>>,
) -> LayoutJob {
    let Look { size, color, weak, manuscript, note } = look;
    let spans = format::spans(text);
    let span_ranges: Vec<Range<usize>> = spans.iter().map(|s| s.0.clone()).collect();
    let mut points = vec![0, text.len()];
    for r in span_ranges.iter().chain(highlights) {
        points.push(r.start);
        points.push(r.end);
    }
    // Break sections at paragraph starts so each can carry the first-line indent.
    points.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    points.sort_unstable();
    points.dedup();

    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let si = span_ranges.partition_point(|r| r.end <= a);
        let style: Style = spans.get(si).map(|s| s.1).unwrap_or_default();
        let scale = match style.heading {
            1 => 1.7,
            2 => 1.4,
            3 => 1.2,
            _ => 1.0,
        };
        let mut fmt = TextFormat {
            // Notes are set in the interface font so they read as yours, not the book's.
            font_id: if style.note {
                FontId::proportional(size * scale * 0.9)
            } else {
                serif(style.bold || style.heading > 0, size * scale)
            },
            color: if style.marker { weak } else { color },
            italics: style.italic,
            line_height: Some(size * scale * if manuscript && style.heading == 0 { DOUBLE_SPACING } else { SINGLE_SPACING }),
            ..Default::default()
        };
        let para_start = a == 0 || text.as_bytes()[a - 1] == b'\n';
        let indent = if manuscript && para_start && style.heading == 0 && !style.list {
            size * INDENT_EM
        } else {
            0.0
        };
        if style.note {
            fmt.background = note;
        }
        if style.underline && !style.marker {
            fmt.underline = Stroke::new(1.0, color);
        }
        if current.is_some_and(|c| c.start <= a && a < c.end) {
            fmt.background = Color32::from_rgb(255, 150, 40);
            fmt.color = Color32::BLACK;
        } else if contains(highlights, a) {
            fmt.background = Color32::from_rgba_unmultiplied(255, 220, 0, 120);
        }
        if style.marker && style.list && text[a..b].trim_start().starts_with('-') {
            job.append(&text[a..b].replacen('-', "\u{2022}", 1), indent, fmt);
        } else {
            job.append(&text[a..b], indent, fmt);
        }
    }
    job
}

/// A misspelled word or a grammar issue, for the right-click menu.
#[derive(Clone)]
enum Flag {
    Spelling(Range<usize>),
    Grammar(Found),
}

impl Flag {
    fn range(&self) -> &Range<usize> {
        match self {
            Flag::Spelling(r) => r,
            Flag::Grammar(f) => &f.range,
        }
    }
}

/// Everything flagged in `text`, spelling first so it wins where both apply.
fn flags(text: &str, checks: Checks) -> Vec<Flag> {
    let spelling = checks.spell.map(|s| s.misspellings(text)).unwrap_or_default().into_iter().map(Flag::Spelling);
    let grammar = checks.grammar.map(|g| g.issues(text)).unwrap_or_default().into_iter().map(Flag::Grammar);
    spelling.chain(grammar).collect()
}

/// Char ranges to underline and their colours. Spelling wins where a word
/// has both, and overlapping grammar issues keep the first.
fn marks(text: &str, checks: Checks) -> Vec<(Range<usize>, Color32)> {
    let chars = |r: Range<usize>| byte_to_char(text, r.start)..byte_to_char(text, r.end);
    let mut out: Vec<(Range<usize>, Color32)> = Vec::new();
    for f in flags(text, checks) {
        let color = match f {
            Flag::Spelling(_) => SPELLING_RED,
            Flag::Grammar(_) => GRAMMAR_BLUE,
        };
        let r = chars(f.range().clone());
        if !out.iter().any(|(o, _)| o.start < r.end && r.start < o.end) {
            out.push((r, color));
        }
    }
    out
}

/// Draw `marks` a little below the baseline of their words. egui's own
/// underline sits at the bottom of the line, which in double spacing is
/// nearer the next line than the word it marks.
fn paint_marks(ui: &egui::Ui, galley: &egui::Galley, origin: egui::Pos2, marks: &[(Range<usize>, Color32)], size: f32) {
    if marks.is_empty() {
        return;
    }
    let painter = ui.painter();
    let drop = (size * 0.2).max(2.0);
    let mut first = 0; // char index of the row's first glyph
    for row in &galley.rows {
        let n = row.glyphs.len();
        for (r, color) in marks {
            let (s, e) = (r.start.max(first), r.end.min(first + n));
            if s >= e {
                continue;
            }
            let (a, b) = (&row.glyphs[s - first], &row.glyphs[e - 1 - first]);
            let y = origin.y + row.pos.y + a.pos.y + drop;
            let x0 = origin.x + row.pos.x + a.pos.x;
            let x1 = origin.x + row.pos.x + b.pos.x + b.advance_width;
            painter.hline(x0..=x1, y, Stroke::new(1.5, *color));
        }
        first += row.char_count_including_newline().0;
    }
}

fn byte_to_char(s: &str, b: usize) -> usize {
    s[..b.min(s.len())].chars().count()
}

fn char_to_byte(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map_or(s.len(), |(b, _)| b)
}

/// Apply a formatting command to the selection stored for text edit `id`.
/// Returns true because every command changes the text, restores the resulting
/// selection, and gives focus back to that edit.
pub fn apply_format(ui: &egui::Ui, id: Id, text: &mut String, cmd: FormatCmd) -> bool {
    let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
    let sel = state
        .cursor
        .char_range()
        .map(|r| {
            let [a, b] = r.sorted_cursors();
            a.index.0..b.index.0
        })
        .unwrap_or(0..0);
    let new = match cmd {
        FormatCmd::Bold => format::toggle_inline(text, sel, "**"),
        FormatCmd::Italic => format::toggle_inline(text, sel, "*"),
        FormatCmd::Underline => format::toggle_inline(text, sel, "__"),
        FormatCmd::Heading(l) => format::toggle_heading(text, sel, l),
        FormatCmd::UnorderedList => format::toggle_list(text, sel, ListKind::Unordered),
        FormatCmd::OrderedList => format::toggle_list(text, sel, ListKind::Ordered),
        FormatCmd::Note => format::toggle_note(text, sel),
    };
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(new.start), CCursor::new(new.end))));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
    true
}

/// Tab / Shift+Tab on a list line nests / un-nests the selected list items.
/// Returns true if the key was handled and the text changed.
fn list_tab(ui: &egui::Ui, id: Id, text: &mut String) -> bool {
    if !ui.memory(|m| m.has_focus(id)) || !ui.input(|i| i.key_pressed(Key::Tab)) {
        return false;
    }
    let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
    let sel = state
        .cursor
        .char_range()
        .map(|r| {
            let [a, b] = r.sorted_cursors();
            a.index.0..b.index.0
        })
        .unwrap_or(0..0);
    if !format::is_list_line(text, sel.start) {
        return false;
    }
    let outdent = ui.input(|i| i.modifiers.shift);
    ui.input_mut(|i| {
        i.consume_key(Modifiers::NONE, Key::Tab);
        i.consume_key(Modifiers::SHIFT, Key::Tab);
    });
    let new = format::shift_list_indent(text, sel, outdent);
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(new.start), CCursor::new(new.end))));
    state.store(ui.ctx(), id);
    true
}

/// Finder-style renaming. A title shows as plain text; double-clicking it, or
/// choosing Rename from its menu, turns it into a framed text box with the
/// whole title selected. Return or clicking away keeps the change, and Esc
/// puts the old title back. The text being typed is kept in egui's memory
/// under the title's rename id.
#[derive(Clone, Default)]
struct RenameState {
    text: String,
    /// Focus and selection have been requested.
    started: bool,
    /// The box has had focus, so losing it now means the author is done.
    had_focus: bool,
}

pub enum Renamed {
    Editing,
    Done(String),
    Cancelled,
}

pub fn start_rename(ctx: &egui::Context, id: Id, current: &str) {
    ctx.data_mut(|d| d.insert_temp(id, RenameState { text: current.to_string(), started: false, had_focus: false }));
}

pub fn is_renaming(ctx: &egui::Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<RenameState>(id).is_some())
}

/// The text box for a title being renamed (see [`start_rename`]).
pub fn rename_field(ui: &mut egui::Ui, id: Id, font: FontId) -> Renamed {
    let Some(mut st) = ui.data(|d| d.get_temp::<RenameState>(id)) else { return Renamed::Cancelled };
    let edit_id = id.with("edit");
    let resp = ui.add(
        egui::TextEdit::singleline(&mut st.text).id(edit_id).font(font).desired_width(ui.available_width()),
    );
    let finish = |ui: &egui::Ui, r: Renamed| {
        ui.data_mut(|d| d.remove::<RenameState>(id));
        r
    };
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return finish(ui, Renamed::Cancelled);
    }
    if !st.started {
        // First frame: take focus and select the whole title, as Finder does.
        resp.request_focus();
        let mut state = TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
        let end = st.text.chars().count();
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(end))));
        state.store(ui.ctx(), edit_id);
        st.started = true;
    } else if resp.has_focus() {
        st.had_focus = true;
    } else if st.had_focus {
        return finish(ui, Renamed::Done(st.text));
    }
    ui.data_mut(|d| d.insert_temp(id, st));
    Renamed::Editing
}

/// A heading the author can rename, such as a section title. It has no box,
/// so it reads as a heading, but shows it can be edited: a faint rule under
/// it at rest, a light box on hover, and an outline while typing.
pub fn editable_heading(ui: &mut egui::Ui, edit: egui::TextEdit) -> egui::Response {
    let backdrop = ui.painter().add(egui::Shape::Noop);
    let resp = ui.add(edit.frame(egui::Frame::NONE).margin(egui::Margin::symmetric(6, 2)));
    let v = ui.visuals();
    let rect = resp.rect;
    let radius = egui::CornerRadius::same(4);
    let shape = if resp.has_focus() {
        egui::Shape::rect_stroke(rect, radius, v.selection.stroke, egui::StrokeKind::Inside)
    } else if resp.hovered() {
        egui::epaint::RectShape::new(
            rect,
            radius,
            v.faint_bg_color,
            v.widgets.hovered.bg_stroke,
            egui::StrokeKind::Inside,
        )
        .into()
    } else {
        let y = rect.bottom() - 0.5;
        egui::Shape::hline(rect.left()..=rect.right(), y, Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color))
    };
    ui.painter().set(backdrop, shape);
    resp
}

/// A multiline text edit using the same visual formatting as manuscript text.
pub fn styled_multiline(
    ui: &mut egui::Ui,
    id: Id,
    text: &mut String,
    size: f32,
    rows: usize,
    hint: &str,
) -> egui::WidgetAtomResponse {
    let tabbed = list_tab(ui, id, text);
    let look =
        Look {
            size,
            color: ui.visuals().text_color(),
            weak: ui.visuals().weak_text_color(),
            manuscript: false,
            note: note_fill(ui.visuals()),
        };
    let mut layouter = |ui: &egui::Ui, text: &dyn TextBuffer, wrap: f32| {
        let job = build_job(text.as_str(), wrap, look, &[], None);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let mut out = egui::TextEdit::multiline(text)
        .id(id)
        .font(serif(false, size))
        .hint_text(hint)
        .desired_rows(rows)
        .desired_width(f32::INFINITY)
        .lock_focus(true)
        .layouter(&mut layouter)
        .show(ui)
        .response;
    if tabbed {
        out.mark_changed();
    }
    out
}

/// Draw the multiline body editor of a section. Returns true if text changed.
pub fn body_editor(
    ui: &mut egui::Ui,
    node: &mut Node,
    env: &mut Env,
    min_rows: usize,
    fmt_focus: &mut Option<Id>,
) -> bool {
    let id = Id::unique(("body", node.id));
    let mut changed = false;

    if let Some((_, cmd)) = env.fmt.take_if(|(target, _)| *target == id) {
        changed |= apply_format(ui, id, &mut node.body, cmd);
    }
    changed |= list_tab(ui, id, &mut node.body);

    let spell = env.spell;
    let checks = Checks { spell, grammar: env.grammar };
    let query = env.query;
    let current = env.current.as_ref().filter(|(n, _)| *n == node.id).map(|(_, r)| r.clone());
    let look = Look {
        size: env.font_size,
        color: ui.visuals().text_color(),
        weak: ui.visuals().weak_text_color(),
        manuscript: env.manuscript,
        note: note_fill(ui.visuals()),
    };

    let mut layouter = |ui: &egui::Ui, text: &dyn TextBuffer, wrap: f32| {
        let t = text.as_str();
        let hl = query.map(|q| search::find_in_text(t, q)).unwrap_or_default();
        let job = build_job(t, wrap, look, &hl, current.as_ref());
        ui.fonts_mut(|f| f.layout_job(job))
    };

    // Indentation comes from the paragraph style, never from tab characters.
    if ui.memory(|m| m.has_focus(id)) {
        ui.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Tab);
            i.consume_key(Modifiers::SHIFT, Key::Tab);
        });
    }

    let width = if look.manuscript { (look.size * COLUMN_EM).min(ui.available_width()) } else { f32::INFINITY };
    let out = egui::TextEdit::multiline(&mut node.body)
        .id(id)
        .font(serif(false, look.size))
        .desired_width(width)
        .desired_rows(min_rows)
        .lock_focus(true)
        .layouter(&mut layouter)
        .show(ui);

    paint_marks(ui, &out.galley, out.galley_pos, &marks(&node.body, checks), look.size);

    // Screenshot mode asks where the first misspelled word is drawn.
    if let Some(spell) = spell
        && ui.ctx().data(|d| d.get_temp::<bool>(Id::unique(crate::shots::SPELL_PROBE))).unwrap_or(false)
        && let Some(r) = spell.misspellings(&node.body).first()
    {
        let c = CCursor::new(byte_to_char(&node.body, r.start) + 1);
        let rect = out.galley.pos_from_cursor(c).translate(out.galley_pos.to_vec2());
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique(crate::shots::SPELL_POS), rect.center()));
    }

    let menu_id = id.with("spell_menu");
    let menu_open = out.response.context_menu_opened();
    let mut menu: Option<Flag> = None;
    if (spell.is_some() || env.grammar.is_some()) && (out.response.secondary_clicked() || menu_open) {
        let flags = flags(&node.body, checks);
        if out.response.secondary_clicked() {
            menu = out.response.interact_pointer_pos().and_then(|pos| {
                let rel = pos - out.galley_pos;
                let rel = egui::pos2(rel.x, rel.y);
                if !out.galley.rows.iter().any(|row| row.rect_without_leading_space().contains(rel)) {
                    return None;
                }
                let char_index = out.galley.cursor_from_pos(rel.to_vec2()).index.0;
                let byte = char_to_byte(&node.body, char_index);
                let previous = char_index.checked_sub(1).map(|i| char_to_byte(&node.body, i));
                let at = |r: &Range<usize>| {
                    (r.start <= byte && byte < r.end) || previous.is_some_and(|p| r.start <= p && p < r.end)
                };
                flags.iter().find(|f| at(f.range())).cloned()
            });
            match &menu {
                Some(flag) => ui.memory_mut(|m| {
                    m.data.insert_temp(menu_id, flag.range().clone());
                }),
                None => ui.memory_mut(|m| {
                    m.data.remove::<Range<usize>>(menu_id);
                }),
            }
        } else {
            let remembered = ui.memory(|m| m.data.get_temp::<Range<usize>>(menu_id));
            menu = remembered.and_then(|r| flags.into_iter().find(|f| *f.range() == r));
            if menu.is_none() {
                ui.memory_mut(|m| m.data.remove::<Range<usize>>(menu_id));
            }
        }
    }

    match menu {
        Some(Flag::Spelling(range)) => {
            let word = node.body[range.clone()].to_string();
            let suggestions = spell.map(|s| s.suggest(&word)).unwrap_or_default();
            out.response.context_menu(|ui| {
                ui.label(egui::RichText::new(&word).strong());
                ui.separator();
                if suggestions.is_empty() {
                    ui.weak("No suggestions");
                } else {
                    for s in suggestions {
                        if ui.button(&s).clicked() {
                            node.body.replace_range(range.clone(), &s);
                            changed = true;
                            ui.close();
                        }
                    }
                }
                ui.separator();
                if ui.button("Ignore for this session").clicked() {
                    env.spell_actions.push(SpellAction::Ignore(word.clone()));
                    ui.close();
                }
                if ui.button("Add to dictionary").clicked() {
                    env.spell_actions.push(SpellAction::Add(word.clone()));
                    ui.close();
                }
            });
        }
        Some(Flag::Grammar(found)) => {
            let key = found.key(&node.body);
            out.response.context_menu(|ui| {
                ui.set_max_width(320.0);
                ui.label(egui::RichText::new(grammar::rule_title(&found.issue.rule)).strong());
                ui.label(&found.issue.message);
                ui.separator();
                if found.issue.fixes.is_empty() {
                    ui.weak("No suggested fix");
                }
                for (label, with) in &found.issue.fixes {
                    if ui.button(label).clicked() {
                        node.body.replace_range(found.range.clone(), with);
                        changed = true;
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Ignore for this session").clicked() {
                    env.spell_actions.push(SpellAction::IgnoreGrammar(key.clone()));
                    ui.close();
                }
                if ui
                    .button("Turn off this check")
                    .on_hover_text("Turn it back on in Settings → Grammar")
                    .clicked()
                {
                    env.spell_actions.push(SpellAction::GrammarRuleOff(found.issue.rule.clone()));
                    ui.close();
                }
            });
        }
        None => {}
    }

    if out.response.has_focus() {
        *env.last_focus = Some(node.id);
        *fmt_focus = Some(id);
    }
    if let Some((_, byte)) = env.goto.take_if(|(n, _)| *n == node.id) {
        let c = CCursor::new(byte_to_char(&node.body, byte));
        let rect = out.galley.pos_from_cursor(c).translate(out.galley_pos.to_vec2());
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
    changed || out.response.changed()
}
