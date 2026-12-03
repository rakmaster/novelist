//! Preferences that apply to every book: the editor's font size and
//! manuscript layout, the theme, spelling and grammar checking, the Format tab's preview and
//! the PDF export choices. Saved as JSON in the config folder whenever one
//! changes, and read at startup.

use eframe::egui::ThemePreference;
use serde::{Deserialize, Serialize};

use crate::pages::{Device, TextSize};
use crate::pdf::PageSize;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub font_size: f32,
    pub manuscript_layout: bool,
    pub theme: Theme,
    pub spellcheck: bool,
    pub grammar: bool,
    /// Grammar rules the author turned off, by Harper's name for them.
    pub grammar_off: Vec<String>,
    pub format_device: Device,
    pub format_text: TextSize,
    pub format_thumbnails: bool,
    pub pdf_size: PageSize,
    pub pdf_chapters_on_right: bool,
    /// The Settings window's last topic and the size of its content.
    pub settings_topic: Topic,
    pub settings_size: [f32; 2],
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font_size: 20.0,
            manuscript_layout: true,
            theme: Theme::System,
            spellcheck: true,
            grammar: true,
            grammar_off: Vec::new(),
            format_device: Device::default(),
            format_text: TextSize::default(),
            format_thumbnails: true,
            pdf_size: PageSize::default(),
            pdf_chapters_on_right: false,
            settings_topic: Topic::default(),
            settings_size: [860.0, 560.0],
        }
    }
}

/// A page of the Settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    #[default]
    Editor,
    Grammar,
    Appearance,
    Manuscripts,
    Export,
    AudioService,
}

impl Topic {
    pub const ALL: [Topic; 6] =
        [Topic::Editor, Topic::Grammar, Topic::Appearance, Topic::Manuscripts, Topic::Export, Topic::AudioService];

    pub fn title(self) -> &'static str {
        match self {
            Topic::Editor => "Editor",
            Topic::Grammar => "Grammar",
            Topic::Appearance => "Appearance",
            Topic::Manuscripts => "Manuscripts",
            Topic::Export => "Export",
            Topic::AudioService => "Audio service",
        }
    }

    /// Words a search for this topic's settings might use.
    pub fn keywords(self) -> &'static str {
        match self {
            Topic::Editor => "font size text manuscript layout double spacing indent spelling spellcheck dictionary",
            Topic::Grammar => "grammar checking harper checks rules punctuation underline blue",
            Topic::Appearance => "theme dark light system colors mode",
            Topic::Manuscripts => "contact title page legal name pen name address phone email word odt agent",
            Topic::Export => "pdf page size trim print letter a4 chapters right-hand",
            Topic::AudioService => "audio elevenlabs api key voices connection audiobook",
        }
    }

    pub fn matches(self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        q.is_empty()
            || q.split_whitespace().all(|w| self.title().to_lowercase().contains(w) || self.keywords().contains(w))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl From<ThemePreference> for Theme {
    fn from(t: ThemePreference) -> Self {
        match t {
            ThemePreference::System => Theme::System,
            ThemePreference::Light => Theme::Light,
            ThemePreference::Dark => Theme::Dark,
        }
    }
}

impl From<Theme> for ThemePreference {
    fn from(t: Theme) -> Self {
        match t {
            Theme::System => ThemePreference::System,
            Theme::Light => ThemePreference::Light,
            Theme::Dark => ThemePreference::Dark,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        path().and_then(|p| std::fs::read_to_string(p).ok()).map(|json| Self::from_json(&json)).unwrap_or_default()
    }

    /// Settings from a saved file. Missing entries take their defaults, and a
    /// file that can't be read at all gives the defaults.
    fn from_json(json: &str) -> Self {
        let mut s: Settings = serde_json::from_str(json).unwrap_or_default();
        if !s.font_size.is_finite() {
            s.font_size = Settings::default().font_size;
        }
        s.font_size = s.font_size.clamp(12.0, 36.0);
        let [w, h] = s.settings_size;
        s.settings_size = if w.is_finite() && h.is_finite() {
            [w.clamp(560.0, 2400.0), h.clamp(360.0, 1600.0)]
        } else {
            Settings::default().settings_size
        };
        s
    }

    pub fn save(&self) {
        let Some(path) = path() else { return };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = crate::autosave::write_atomically(&path, &json);
        }
    }
}

fn path() -> Option<std::path::PathBuf> {
    crate::recents::config_dir().map(|d| d.join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let s = Settings {
            font_size: 24.0,
            manuscript_layout: false,
            theme: Theme::Dark,
            spellcheck: false,
            grammar: false,
            grammar_off: vec!["RepeatedWords".into()],
            format_device: Device::Tablet,
            format_text: TextSize::Large,
            format_thumbnails: false,
            pdf_size: PageSize::Trim6x9,
            pdf_chapters_on_right: true,
            settings_topic: Topic::AudioService,
            settings_size: [900.0, 600.0],
        };
        assert_eq!(Settings::from_json(&serde_json::to_string(&s).unwrap()), s);
    }

    #[test]
    fn topics_match_searches_for_their_settings() {
        assert!(Topic::Editor.matches("font"));
        assert!(Topic::Manuscripts.matches("Pen name"));
        assert!(Topic::AudioService.matches("eleven"));
        assert!(Topic::Export.matches(""));
        assert!(Topic::Grammar.matches("punctuation"));
        assert!(!Topic::Appearance.matches("pdf"));
        assert!(Topic::ALL.iter().all(|t| t.matches(t.title())));
    }

    #[test]
    fn reads_settings_saved_by_0_4_1() {
        let json = r#"{
  "font_size": 18.0,
  "manuscript_layout": false,
  "theme": "dark",
  "spellcheck": false,
  "format_device": "Phone",
  "format_text": "Medium",
  "format_thumbnails": true,
  "pdf_size": "Letter",
  "pdf_chapters_on_right": false,
  "settings_topic": "audio_service",
  "settings_size": [900.0, 600.0]
}"#;
        let s = Settings::from_json(json);
        assert_eq!((s.font_size, s.manuscript_layout, s.theme, s.spellcheck), (18.0, false, Theme::Dark, false));
        assert_eq!(s.settings_topic, Topic::AudioService);
        assert!(s.grammar, "grammar checking is on for people upgrading");
        assert!(s.grammar_off.is_empty());
    }

    #[test]
    fn missing_or_bad_entries_fall_back_to_defaults() {
        let s = Settings::from_json(r#"{"font_size": 99, "theme": "light"}"#);
        assert_eq!(s.font_size, 36.0);
        assert_eq!(s.theme, Theme::Light);
        assert!(s.manuscript_layout && s.spellcheck);
        assert_eq!(Settings::from_json("not json"), Settings::default());
        assert_eq!(Settings::from_json(r#"{"theme": "sepia"}"#), Settings::default());
    }
}
