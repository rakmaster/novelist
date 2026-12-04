//! The Story checks window: name variants and fact mismatches found by
//! `story_checks`, with a way to see each in the text, fix it, or say it
//! isn't a mistake.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use eframe::egui;

use super::App;
use crate::model::NodeId;
use crate::story_checks::{self, Finding};

/// What the writer chose to do with a finding.
enum Act {
    Show(String),
    AddAlias(NodeId, String),
    Dismiss(String),
    RestoreAll,
}

impl App {
    fn entity_label(&self, id: NodeId) -> String {
        let name = self
            .book
            .characters
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.trim())
            .or_else(|| self.book.world.iter().find(|e| e.id == id).map(|e| e.name.trim()))
            .unwrap_or("");
        if name.is_empty() { "(unnamed)".into() } else { name.to_string() }
    }

    /// The checks, worked out again only when the text, names, facts or
    /// dismissals change.
    fn story_findings(&mut self) -> Vec<Finding> {
        self.refresh_mentions();
        let mut h = DefaultHasher::new();
        self.mention_cache.as_ref().map(|(s, _)| *s).hash(&mut h);
        for c in &self.book.characters {
            c.facts.hash(&mut h);
        }
        for e in &self.book.world {
            e.facts.hash(&mut h);
        }
        self.book.dismissed_checks.hash(&mut h);
        self.book.custom_words.hash(&mut h);
        let sig = h.finish();
        if let Some((s, f)) = &self.checks_cache
            && *s == sig
        {
            return f.clone();
        }
        let mentions = self.mention_cache.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
        let found = story_checks::check(&self.book, Some(&self.spell), &mentions);
        self.checks_cache = Some((sig, found.clone()));
        found
    }

    pub(super) fn story_checks_window(&mut self, ctx: &egui::Context) {
        let findings = self.story_findings();
        let labels: HashMap<NodeId, String> = findings
            .iter()
            .map(|f| match f {
                Finding::Variant { entity, .. } | Finding::Fact { entity, .. } => *entity,
            })
            .map(|id| (id, self.entity_label(id)))
            .collect();
        let sections = super::bible::section_labels(&self.book);
        let dismissed = self.book.dismissed_checks.len();
        let mut open = self.checks_open;
        let mut act = None;
        egui::Window::new("Story checks")
            .open(&mut open)
            .collapsible(false)
            .default_width(440.0)
            .default_pos(ctx.content_rect().right_top() + egui::vec2(-470.0, 90.0))
            .default_height(480.0)
            .show(ctx, |ui| {
                ui.weak(
                    "Places where the text disagrees with the names and facts in Characters and Background. \
                     Nothing changes unless you choose to.",
                );
                ui.add_space(6.0);
                let variants: Vec<&Finding> = findings.iter().filter(|f| matches!(f, Finding::Variant { .. })).collect();
                let facts: Vec<&Finding> = findings.iter().filter(|f| matches!(f, Finding::Fact { .. })).collect();
                if findings.is_empty() {
                    ui.label("Nothing to check. Names are spelled the same throughout, and the text agrees with your facts.");
                }
                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                    for (title, list) in [("Name variants", &variants), ("Facts", &facts)] {
                        if list.is_empty() {
                            continue;
                        }
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(format!("{title} ({})", list.len())).strong());
                        for f in list.iter() {
                            ui.add_space(4.0);
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let key = f.key();
                                let places = f.places();
                                let first = places.first().and_then(|m| sections.get(&m.node)).cloned().unwrap_or_default();
                                let where_ = match places.len() {
                                    1 => format!("in {first}"),
                                    n => format!("in {n} places, first in {first}"),
                                };
                                match f {
                                    Finding::Variant { word, entity, name, .. } => {
                                        let who = labels.get(entity).cloned().unwrap_or_default();
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(egui::RichText::new(format!("\u{201C}{word}\u{201D}")).strong());
                                            ui.label("looks like");
                                            ui.label(egui::RichText::new(name).strong());
                                            if who != *name {
                                                ui.weak(format!("({who})"));
                                            }
                                        });
                                        ui.weak(where_);
                                        ui.horizontal(|ui| {
                                            if ui.button("Show").clicked() {
                                                act = Some(Act::Show(key.clone()));
                                            }
                                            if ui
                                                .button("Add as other name")
                                                .on_hover_text(format!("Add \u{201C}{word}\u{201D} to {who}\u{2019}s other names"))
                                                .clicked()
                                            {
                                                act = Some(Act::AddAlias(*entity, word.clone()));
                                            }
                                            if ui.button("Not a mistake").clicked() {
                                                act = Some(Act::Dismiss(key.clone()));
                                            }
                                        });
                                    }
                                    Finding::Fact { entity, fact, found, .. } => {
                                        let who = labels.get(entity).cloned().unwrap_or_default();
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(egui::RichText::new(&who).strong());
                                            ui.label(format!("\u{b7} {}: {}", fact.key.trim(), fact.value.trim()));
                                        });
                                        ui.label(format!("The text says \u{201C}{found}\u{201D}"));
                                        ui.weak(where_);
                                        ui.horizontal(|ui| {
                                            if ui.button("Show").clicked() {
                                                act = Some(Act::Show(key.clone()));
                                            }
                                            if ui.button("Not a mistake").clicked() {
                                                act = Some(Act::Dismiss(key.clone()));
                                            }
                                        });
                                    }
                                }
                            });
                        }
                    }
                });
                if dismissed > 0 {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.weak(if dismissed == 1 {
                            "1 check marked not a mistake.".to_string()
                        } else {
                            format!("{dismissed} checks marked not a mistake.")
                        });
                        if ui.link("Show them again").clicked() {
                            act = Some(Act::RestoreAll);
                        }
                    });
                }
            });
        self.checks_open = open;
        match act {
            Some(Act::Show(key)) => {
                if let Some(f) = findings.iter().find(|f| f.key() == key) {
                    let places = f.places();
                    let step = self.checks_step.entry(key).or_insert(0);
                    let i = *step % places.len().max(1);
                    *step += 1;
                    if let Some(m) = places.get(i).cloned() {
                        self.selected = Some(m.node);
                        self.goto_match(&m);
                        self.message =
                            if places.len() > 1 { format!("Place {} of {}", i + 1, places.len()) } else { String::new() };
                    }
                }
            }
            Some(Act::AddAlias(id, word)) => {
                self.snapshot();
                let add = |aliases: &mut String| {
                    if aliases.trim().is_empty() {
                        *aliases = word.clone();
                    } else {
                        aliases.push_str(", ");
                        aliases.push_str(&word);
                    }
                };
                if let Some(c) = self.book.find_character_mut(id) {
                    add(&mut c.aliases);
                } else if let Some(e) = self.book.find_world_mut(id) {
                    add(&mut e.aliases);
                }
                self.dirty = true;
            }
            Some(Act::Dismiss(key)) => {
                self.book.dismissed_checks.push(key);
                self.dirty = true;
            }
            Some(Act::RestoreAll) => {
                self.book.dismissed_checks.clear();
                self.dirty = true;
            }
            None => {}
        }
    }
}
