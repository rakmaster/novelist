//! Preferences that apply to every book: the editor's font size and
//! manuscript layout, the theme, spellcheck, the Format tab's preview and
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
    pub format_device: Device,
    pub format_text: TextSize,
    pub format_thumbnails: bool,
    pub pdf_size: PageSize,
    pub pdf_chapters_on_right: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font_size: 20.0,
            manuscript_layout: true,
            theme: Theme::System,
            spellcheck: true,
            format_device: Device::default(),
            format_text: TextSize::default(),
            format_thumbnails: true,
            pdf_size: PageSize::default(),
            pdf_chapters_on_right: false,
        }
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
            format_device: Device::Tablet,
            format_text: TextSize::Large,
            format_thumbnails: false,
            pdf_size: PageSize::Trim6x9,
            pdf_chapters_on_right: true,
        };
        assert_eq!(Settings::from_json(&serde_json::to_string(&s).unwrap()), s);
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
