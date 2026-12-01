//! ElevenLabs account access: API key storage, the voice list, and playback
//! of each voice's preview sample.
//!
//! Network calls run on background threads; results arrive as [`Event`]s that
//! the UI polls each frame. Preview samples are public MP3 files, so playing
//! them uses no credits.

use eframe::egui;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

const API: &str = "https://api.elevenlabs.io";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Voice {
    pub voice_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub labels: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub preview_url: Option<String>,
}

impl Voice {
    /// Short descriptor from the voice's labels, e.g. "american, male, middle aged".
    pub fn summary(&self) -> String {
        ["accent", "gender", "age", "descriptive", "use_case"]
            .iter()
            .filter_map(|k| self.labels.get(*k).and_then(|v| v.as_str()))
            .filter(|s| !s.is_empty())
            .map(|s| s.replace('_', " "))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn matches(&self, filter: &str) -> bool {
        let f = filter.trim().to_lowercase();
        f.is_empty()
            || self.name.to_lowercase().contains(&f)
            || self.summary().to_lowercase().contains(&f)
            || self.description.as_deref().is_some_and(|d| d.to_lowercase().contains(&f))
    }
}

#[derive(Deserialize)]
struct VoicePage {
    voices: Vec<Voice>,
    #[serde(default)]
    has_more: bool,
    #[serde(default)]
    next_page_token: Option<String>,
}

fn key_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Novelist").join("elevenlabs.key"))
}

/// Where the key is stored, for display.
pub fn key_location() -> String {
    key_path().map_or_else(|| "(no config folder)".into(), |p| p.display().to_string())
}

/// The page where users create API keys.
pub const KEYS_URL: &str = "https://elevenlabs.io/app/developers/api-keys";

/// One row of ElevenLabs' "Create API Key" form that Novelist relies on.
pub struct Permission {
    /// The endpoint group as labelled in the form.
    pub endpoint: &'static str,
    /// The level to choose.
    pub level: &'static str,
    /// What Novelist uses it for.
    pub used_for: &'static str,
    /// Needed by features that exist today, as opposed to planned ones.
    pub required: bool,
}

/// The least a Novelist key needs. Everything else in the form can stay at
/// "No Access".
pub const PERMISSIONS: &[Permission] = &[
    Permission {
        endpoint: "Voices",
        level: "Read",
        used_for: "Listing your voices and their samples in Audio Setup",
        required: true,
    },
    Permission {
        endpoint: "Text to Speech",
        level: "Access",
        used_for: "Generating audio from your book (not built yet; add it when that arrives)",
        required: false,
    },
];

/// Environment variable read by the ElevenLabs CLI and SDKs.
pub const KEY_ENV: &str = "ELEVENLABS_API_KEY";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    None,
    /// Saved by Novelist in the config folder.
    Saved,
    /// Taken from `ELEVENLABS_API_KEY`.
    Environment,
}

/// The saved key, or else `ELEVENLABS_API_KEY`.
pub fn load_key() -> (String, KeySource) {
    let saved = key_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.trim().to_string());
    pick_key(saved, std::env::var(KEY_ENV).ok())
}

fn pick_key(saved: Option<String>, env: Option<String>) -> (String, KeySource) {
    match (saved.filter(|s| !s.is_empty()), env.map(|e| e.trim().to_string()).filter(|e| !e.is_empty())) {
        (Some(k), _) => (k, KeySource::Saved),
        (None, Some(k)) => (k, KeySource::Environment),
        (None, None) => (String::new(), KeySource::None),
    }
}

/// Store the key in the user's config folder, readable only by them. An
/// empty key deletes the file.
pub fn save_key(key: &str) -> std::io::Result<()> {
    let path = key_path().ok_or_else(|| std::io::Error::other("no config folder"))?;
    if key.trim().is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, key.trim())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn describe(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(401) => "ElevenLabs didn't accept this API key. Check it was copied in full.".into(),
        ureq::Error::StatusCode(403) => {
            "This key isn't allowed to list voices. On ElevenLabs, edit the key and set Voices to Read.".into()
        }
        ureq::Error::StatusCode(c) => format!("ElevenLabs returned HTTP {c}"),
        e => e.to_string(),
    }
}

/// Every voice in the account, following pagination.
pub fn fetch_voices(key: &str) -> Result<Vec<Voice>, String> {
    let mut out = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut req = ureq::get(format!("{API}/v2/voices")).header("xi-api-key", key).query("page_size", "100");
        if let Some(t) = &token {
            req = req.query("next_page_token", t);
        }
        let page: VoicePage = req.call().map_err(describe)?.body_mut().read_json().map_err(describe)?;
        out.extend(page.voices);
        match page.next_page_token {
            Some(t) if page.has_more && !t.is_empty() => token = Some(t),
            _ => break,
        }
    }
    out.sort_by_key(|v| v.name.to_lowercase());
    Ok(out)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    ureq::get(url)
        .call()
        .map_err(describe)?
        .body_mut()
        .with_config()
        .limit(20 * 1024 * 1024)
        .read_to_vec()
        .map_err(describe)
}

pub enum Event {
    Voices(Result<Vec<Voice>, String>),
    Preview { voice_id: String, result: Result<Vec<u8>, String> },
}

/// Runs requests off the UI thread and wakes the UI when they finish.
pub struct Client {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    ctx: egui::Context,
}

impl Client {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = channel();
        Self { tx, rx, ctx }
    }

    fn spawn(&self, job: impl FnOnce() -> Event + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    pub fn load_voices(&self, key: String) {
        self.spawn(move || Event::Voices(fetch_voices(&key)));
    }

    pub fn fetch_preview(&self, voice_id: String, url: String) {
        self.spawn(move || Event::Preview { result: download(&url), voice_id });
    }

    pub fn poll(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

/// Plays one sample at a time on the default output device.
#[derive(Default)]
pub struct Player {
    sink: Option<rodio::MixerDeviceSink>,
    current: Option<rodio::Player>,
}

impl Player {
    pub fn play(&mut self, mp3: Vec<u8>) -> Result<(), String> {
        if self.sink.is_none() {
            let mut sink = rodio::DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string())?;
            sink.log_on_drop(false);
            self.sink = Some(sink);
        }
        let sink = self.sink.as_ref().unwrap();
        let source = rodio::Decoder::try_from(std::io::Cursor::new(mp3)).map_err(|e| e.to_string())?;
        let player = rodio::Player::connect_new(sink.mixer());
        player.append(source);
        // Replacing the previous player stops whatever was playing.
        self.current = Some(player);
        Ok(())
    }

    pub fn stop(&mut self) {
        self.current = None;
    }

    pub fn is_playing(&self) -> bool {
        self.current.as_ref().is_some_and(|p| !p.empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_key_wins_over_environment() {
        let s = |v: &str| Some(v.to_string());
        assert_eq!(pick_key(s("abc"), s("env")), ("abc".into(), KeySource::Saved));
        assert_eq!(pick_key(s(""), s(" env ")), ("env".into(), KeySource::Environment));
        assert_eq!(pick_key(None, s("  ")), (String::new(), KeySource::None));
    }

    #[test]
    fn parses_voice_page_and_summarises_labels() {
        let json = r#"{"voices":[{"voice_id":"abc","name":"Brian","category":"premade",
            "labels":{"accent":"american","gender":"male","age":"middle_aged","use_case":"narration","extra":5},
            "preview_url":"https://example.com/b.mp3"}],"has_more":false,"total_count":1,"next_page_token":null}"#;
        let page: VoicePage = serde_json::from_str(json).unwrap();
        let v = &page.voices[0];
        assert_eq!(v.summary(), "american, male, middle aged, narration");
        assert!(v.matches("NARR"));
        assert!(v.matches("brian"));
        assert!(!v.matches("british"));
        assert!(!page.has_more);
    }
}
