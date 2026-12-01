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
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
        used_for: "Generate audio: turning sections into MP3s (uses credits)",
        required: true,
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

/// Readable message for a failed API call, using ElevenLabs' own error
/// detail when the body has one.
fn api_error(status: u16, body: &str, need: &str) -> String {
    let detail = serde_json::from_str::<serde_json::Value>(body).ok().and_then(|v| {
        let d = &v["detail"];
        d["message"].as_str().or_else(|| d.as_str()).map(str::to_string)
    });
    match (status, detail) {
        (401, Some(d)) if d.to_lowercase().contains("quota") || d.to_lowercase().contains("credit") => {
            format!("Not enough credits: {d}")
        }
        (401, _) => "ElevenLabs didn't accept this API key. Check it in Settings \u{2192} Audio service.".into(),
        (403, _) => format!("This key isn't allowed to {need}. Edit the key on ElevenLabs to allow it."),
        (429, _) => "ElevenLabs is busy or your plan's limit was reached. Try again shortly.".into(),
        (_, Some(d)) => format!("ElevenLabs error {status}: {d}"),
        _ => format!("ElevenLabs returned HTTP {status}"),
    }
}

/// Generate one Text to Dialogue request; returns MP3 bytes.
pub fn text_to_dialogue(key: &str, req: &crate::audio::Request) -> Result<Vec<u8>, String> {
    let mut resp = ureq::post(format!("{API}/v1/text-to-dialogue"))
        .config()
        .http_status_as_error(false)
        .build()
        .header("xi-api-key", key)
        .query("output_format", "mp3_44100_128")
        .send_json(req)
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if status >= 400 {
        let body = resp.body_mut().read_to_string().unwrap_or_default();
        return Err(api_error(status, &body, "generate speech (set Text to Speech to Access)"));
    }
    resp.body_mut().with_config().limit(200 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())
}

pub enum Event {
    Voices(Result<Vec<Voice>, String>),
    Preview { voice_id: String, result: Result<Vec<u8>, String> },
    /// `done` of `total` requests for a section have finished.
    Progress { section: crate::model::NodeId, done: usize, total: usize },
    /// A section finished; the MP3 was written to the job's path.
    Generated { section: crate::model::NodeId, result: Result<(), String> },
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

    /// Generate a section's requests in order, join the MP3 parts and write
    /// them to `path`. Setting `cancel` stops before the next request.
    pub fn generate(
        &self,
        key: String,
        section: crate::model::NodeId,
        reqs: Vec<crate::audio::Request>,
        path: PathBuf,
        cancel: Arc<AtomicBool>,
    ) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let total = reqs.len();
            let mut audio = Vec::new();
            let mut result = Ok(());
            for (i, r) in reqs.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    result = Err("Cancelled".to_string());
                    break;
                }
                match text_to_dialogue(&key, r) {
                    // MP3 is a stream of independent frames, so parts can be
                    // joined end to end.
                    Ok(bytes) => audio.extend_from_slice(&bytes),
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
                let _ = tx.send(Event::Progress { section, done: i + 1, total });
                ctx.request_repaint();
            }
            if result.is_ok() {
                result = write_atomic(&path, &audio).map_err(|e| format!("Could not save {}: {e}", path.display()));
            }
            let _ = tx.send(Event::Generated { section, result });
            ctx.request_repaint();
        });
    }

    pub fn poll(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

/// Write via a temporary file so a failed write never leaves half an MP3.
fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("mp3.part");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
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
    fn api_errors_are_readable() {
        assert!(api_error(401, r#"{"detail":{"status":"quota_exceeded","message":"This request exceeds your quota."}}"#, "x")
            .starts_with("Not enough credits"));
        assert!(api_error(403, "", "generate speech").contains("generate speech"));
        assert_eq!(api_error(422, r#"{"detail":"bad voice"}"#, "x"), "ElevenLabs error 422: bad voice");
        assert_eq!(api_error(500, "oops", "x"), "ElevenLabs returned HTTP 500");
    }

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
