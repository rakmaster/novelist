use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub type NodeId = u64;

/// What an outline item is. A `Part` only divides the book (title and
/// synopsis, no text); `Front` and `Back` matter are unnumbered sections
/// before and after the story; everything else is a `Chapter`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NodeKind {
    #[default]
    Chapter,
    Part,
    /// Unnumbered, before the story: a foreword, prelude or prologue.
    /// Books saved before format 11 stored all such sections as "Matter";
    /// `parse_book` turns those after the first chapter into `Back`.
    #[serde(alias = "Matter")]
    Front,
    /// Unnumbered, after the story: an epilogue, afterword or acknowledgements.
    Back,
}

impl NodeKind {
    pub fn label(self) -> &'static str {
        match self {
            NodeKind::Chapter => "Chapter",
            NodeKind::Part => "Part",
            NodeKind::Front => "Front matter",
            NodeKind::Back => "Back matter",
        }
    }

    /// Every kind with a description, for the menus that set it.
    pub const CHOICES: [(NodeKind, &'static str); 4] = [
        (NodeKind::Chapter, "Chapter"),
        (NodeKind::Part, "Part (divider, no text)"),
        (NodeKind::Front, "Front matter (foreword, prologue\u{2026}, unnumbered)"),
        (NodeKind::Back, "Back matter (epilogue, afterword\u{2026}, unnumbered)"),
    ];
}

fn is_number_word(w: &str) -> bool {
    let lw = w.to_lowercase();
    !w.is_empty()
        && (w.chars().all(|c| c.is_ascii_digit())
            || w.chars().all(|c| "IVXLCivxlc".contains(c))
            || ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"]
                .contains(&lw.as_str()))
}

/// Guess the kind from the title, for books saved before kinds existed.
fn infer_kind(title: &str) -> NodeKind {
    let mut words = title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    let first = words.next().unwrap_or("").to_lowercase();
    match first.as_str() {
        "part" if words.next().is_some_and(is_number_word) => NodeKind::Part,
        "prelude" | "prologue" | "interlude" | "foreword" | "preface" | "introduction" | "dedication" => NodeKind::Front,
        "epilogue" | "afterword" | "acknowledgments" | "acknowledgements" => NodeKind::Back,
        _ => NodeKind::Chapter,
    }
}

/// One outline item. Its `title` and `synopsis` are the outline entry; its
/// `body` is the manuscript text of that section. Because the manuscript is
/// derived from the outline tree, the two can never diverge.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub title: String,
    #[serde(default)]
    pub synopsis: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub children: Vec<Node>,
    #[serde(default)]
    pub collapsed: bool,
    /// `None` (older files) means: infer from the title.
    #[serde(default)]
    pub kind: Option<NodeKind>,
    /// Speakers chosen by hand in the Audio view, keyed by the paragraph's
    /// trimmed text. Editing a paragraph orphans its entry, so it falls back
    /// to automatic attribution; see `prune_audio_speakers`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub audio_speakers: BTreeMap<String, Speaker>,
    /// The last audio generated for this section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<SectionAudio>,
    /// Audio-only rewrites of paragraphs. Unlike `audio_speakers` these are
    /// never pruned: an edited paragraph leaves its rewrite stale for review.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_edits: Vec<AudioEdit>,
    /// Spoken title and lead-in/lead-out for this section's audio.
    #[serde(default, skip_serializing_if = "SectionSpeech::is_empty")]
    pub audio_section: SectionSpeech,
    /// Where the writer is with this section, if they track it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    /// The character whose point of view the section is told from: the id
    /// of an entry in `Book::characters`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pov: Option<NodeId>,
    /// Free-form labels the writer gives the section, such as "flashback".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// Characters and Background entries the writer has marked as present
    /// in the section, whether or not the text names them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appearing: Vec<NodeId>,
    /// The plotlines this section moves forward, keyed by plotline id, each
    /// with a short note of what happens to that plotline here (may be empty).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plot: BTreeMap<NodeId, String>,
}

/// A thread of the story that runs through several sections, such as the
/// main quest or a subplot. Its colour comes from its place in the list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plotline {
    pub id: NodeId,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// A label as it should be stored: trimmed, and spelled the way the book
/// already spells it if it's in use in any case. `None` if it's blank.
pub fn canonical_label(existing: &[(String, usize)], label: &str) -> Option<String> {
    let label = label.trim();
    if label.is_empty() {
        return None;
    }
    let lower = label.to_lowercase();
    Some(existing.iter().find(|(l, _)| l.to_lowercase() == lower).map_or_else(|| label.to_string(), |(l, _)| l.clone()))
}

impl Node {
    /// Add an already-canonical label. Returns true if it was new here.
    pub fn add_label(&mut self, label: String) -> bool {
        if self.has_label(&label) {
            return false;
        }
        self.labels.push(label);
        true
    }

    /// Returns true if the section had the label, in any case.
    pub fn remove_label(&mut self, label: &str) -> bool {
        let before = self.labels.len();
        let lower = label.to_lowercase();
        self.labels.retain(|l| l.to_lowercase() != lower);
        self.labels.len() != before
    }

    pub fn has_label(&self, label: &str) -> bool {
        let label = label.to_lowercase();
        self.labels.iter().any(|l| l.to_lowercase() == label)
    }
}

/// How far along a section is. Optional: most sections may have none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Draft,
    Revised,
    Done,
}

impl Status {
    pub const ALL: [Status; 3] = [Status::Draft, Status::Revised, Status::Done];

    pub fn label(self) -> &'static str {
        match self {
            Status::Draft => "Draft",
            Status::Revised => "Revised",
            Status::Done => "Done",
        }
    }
}

/// How one paragraph should be performed in the audiobook, when it differs
/// from the printed text: audio tags, emphasis, extra punctuation and so on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioEdit {
    /// The trimmed printed paragraph this was written for (the same key as
    /// `Node::audio_speakers`).
    pub printed: String,
    /// What is sent to the voice instead.
    pub spoken: String,
}

/// Section-level audio text. Empty fields mean "automatic" or "nothing".
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct SectionSpeech {
    /// Replaces the spoken title, e.g. "Chapter Twelve. The Crossing."
    pub title: String,
    /// Spoken by the narrator before the title, e.g. "[long pause]".
    pub before: String,
    /// Spoken by the narrator after the last line.
    pub after: String,
}

impl SectionSpeech {
    pub fn is_empty(&self) -> bool {
        self.title.trim().is_empty()
            && self.before.trim().is_empty()
            && self.after.trim().is_empty()
    }
}

/// A generated audio file, and a fingerprint of what produced it so edits
/// can mark it out of date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionAudio {
    /// File name inside the book's audio folder.
    pub file: String,
    /// `audio::fingerprint` of the requests it was generated from.
    pub fingerprint: String,
}

/// Who voices a dialogue paragraph, when set by hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Speaker {
    Narrator,
    Character(NodeId),
}

/// A short fact about a character or Background entry, such as
/// "eyes: grey" or "capital: Varindria".
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fact {
    pub key: String,
    pub value: String,
}

/// A person in the story. `aliases` is a comma-separated list of other names
/// or nicknames that also count as mentions of this character.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Character {
    pub id: NodeId,
    pub name: String,
    #[serde(default)]
    pub aliases: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub synopsis: String,
    #[serde(default)]
    pub notes: String,
    /// Portrait as base64-encoded JPEG (see `portrait::encode`).
    #[serde(default)]
    pub image: Option<String>,
    /// ElevenLabs voice ID for this character in full-cast audio exports.
    #[serde(default)]
    pub voice_id: String,
    /// Delivery direction for audio exports, sent as an audio tag such as
    /// `[gravelly, low, slow]`.
    #[serde(default)]
    pub voice_direction: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<Fact>,
}

fn default_genre() -> String {
    crate::templates::DEFAULT_GENRE.into()
}

fn name_terms(name: &str, aliases: &str) -> Vec<String> {
    std::iter::once(name)
        .chain(aliases.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

impl Character {
    /// The name followed by every alias, trimmed and non-empty.
    pub fn terms(&self) -> Vec<String> {
        name_terms(&self.name, &self.aliases)
    }
}

/// A world-building entry (a nation, guild, god, magic rule, ...) filed under a
/// free-form `category`. `aliases` works like `Character::aliases`, e.g. the
/// regional names of a god.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorldEntry {
    pub id: NodeId,
    pub category: String,
    pub name: String,
    #[serde(default)]
    pub aliases: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<Fact>,
}

impl WorldEntry {
    pub fn terms(&self) -> Vec<String> {
        name_terms(&self.name, &self.aliases)
    }
}

/// How dialogue is voiced in an audio-script export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceMode {
    /// One narrator voice performs every character, guided by audio tags.
    #[default]
    Narrator,
    /// Characters with a voice ID get their own voice; others use the narrator.
    Cast,
}

/// ElevenLabs' stability modes. Lower stability follows audio tags more
/// closely but can drift; higher is steadier but largely ignores them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stability {
    Creative,
    #[default]
    Natural,
    Robust,
}

impl Stability {
    pub const ALL: [Stability; 3] = [Stability::Creative, Stability::Natural, Stability::Robust];

    /// The value sent as `settings.stability`.
    pub fn value(self) -> f32 {
        match self {
            Stability::Creative => 0.0,
            Stability::Natural => 0.5,
            Stability::Robust => 1.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Stability::Creative => "Creative",
            Stability::Natural => "Natural",
            Stability::Robust => "Robust",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Stability::Creative => "Most expressive and follows voice directions closely, but can drift or misread lines.",
            Stability::Natural => "Balanced and closest to the original voice. ElevenLabs' default.",
            Stability::Robust => "Very steady and consistent, but largely ignores voice directions.",
        }
    }
}

fn default_audio_model() -> String {
    "eleven_v4".into()
}

/// Book-level settings for ElevenLabs audio-script export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioSettings {
    #[serde(default)]
    pub narrator_voice_id: String,
    #[serde(default)]
    pub mode: VoiceMode,
    #[serde(default = "default_audio_model")]
    pub model_id: String,
    #[serde(default)]
    pub stability: Stability,
    /// Pronunciation and emphasis rules applied to all automatically spoken
    /// text (not to hand-written audio versions).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<AudioRule>,
}

fn yes() -> bool {
    true
}

/// "Say `find` as `say`" in the audiobook, e.g. Siobhan -> shi-VAWN.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioRule {
    pub find: String,
    pub say: String,
    #[serde(default = "yes")]
    pub whole_word: bool,
    #[serde(default)]
    pub case_sensitive: bool,
}

impl Default for AudioRule {
    fn default() -> Self {
        Self {
            find: String::new(),
            say: String::new(),
            whole_word: true,
            case_sensitive: false,
        }
    }
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            narrator_voice_id: String::new(),
            mode: VoiceMode::default(),
            model_id: default_audio_model(),
            stability: Stability::default(),
            rules: Vec::new(),
        }
    }
}

/// Which copyright notice the Copyright page uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CopyrightTemplate {
    #[default]
    AllRightsReserved,
    CreativeCommons,
    PublicDomain,
    /// The text in `FrontMatter::copyright_custom`, as written.
    Custom,
}

impl CopyrightTemplate {
    pub const ALL: [CopyrightTemplate; 4] = [
        CopyrightTemplate::AllRightsReserved,
        CopyrightTemplate::CreativeCommons,
        CopyrightTemplate::PublicDomain,
        CopyrightTemplate::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CopyrightTemplate::AllRightsReserved => "All rights reserved",
            CopyrightTemplate::CreativeCommons => "Creative Commons (CC BY 4.0)",
            CopyrightTemplate::PublicDomain => "Public domain (CC0)",
            CopyrightTemplate::Custom => "Custom text",
        }
    }
}

/// The three permanent pages at the front of every book. They live outside the
/// outline so they can't be deleted or moved, and their words aren't counted.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct FrontMatter {
    /// Cover image as base64-encoded JPEG (see `portrait::encode_cover`).
    pub cover: Option<String>,
    pub subtitle: String,
    pub publisher: String,
    pub copyright: CopyrightTemplate,
    /// Empty means the current year.
    pub copyright_year: String,
    /// Empty means the author.
    pub copyright_holder: String,
    pub isbn: String,
    pub edition: String,
    /// "This is a work of fiction..." paragraph.
    pub fiction_notice: bool,
    pub copyright_custom: String,
}

impl Default for FrontMatter {
    fn default() -> Self {
        Self {
            cover: None,
            subtitle: String::new(),
            publisher: String::new(),
            copyright: CopyrightTemplate::default(),
            copyright_year: String::new(),
            copyright_holder: String::new(),
            isbn: String::new(),
            edition: String::new(),
            fiction_notice: true,
            copyright_custom: String::new(),
        }
    }
}

/// The year now, from the system clock (UTC).
pub fn current_year() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Civil-from-days (Howard Hinnant), year only.
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + i64::from(month <= 2)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BodyFont {
    #[default]
    Serif,
    Sans,
}

/// What a chapter opening shows above the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChapterHeading {
    /// "Chapter 3" over the title (the number line is left out when the
    /// title already says "Chapter 3").
    #[default]
    NumberAndTitle,
    TitleOnly,
    NumberOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HeadingAlign {
    #[default]
    Center,
    Left,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SceneBreak {
    #[default]
    Asterisks,
    Dots,
    Tilde,
    Blank,
}

impl SceneBreak {
    pub const ALL: [SceneBreak; 4] = [SceneBreak::Asterisks, SceneBreak::Dots, SceneBreak::Tilde, SceneBreak::Blank];

    pub fn symbol(self) -> &'static str {
        match self {
            SceneBreak::Asterisks => "*      *      *",
            SceneBreak::Dots => "\u{2022}   \u{2022}   \u{2022}",
            SceneBreak::Tilde => "~",
            SceneBreak::Blank => "",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SceneBreak::Asterisks => "* * *",
            SceneBreak::Dots => "\u{2022} \u{2022} \u{2022}",
            SceneBreak::Tilde => "~",
            SceneBreak::Blank => "Blank line",
        }
    }
}

/// How the first paragraph of a chapter or scene starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FirstLine {
    /// Flush left; later paragraphs indented (the usual novel style).
    #[default]
    Flush,
    /// Flush left with the opening words in capitals.
    FlushCaps,
    /// Indented like every other paragraph.
    Indent,
}

/// The look of the published book, used by the Format tab and EPUB export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct BookStyle {
    pub body_font: BodyFont,
    pub chapter_heading: ChapterHeading,
    pub heading_align: HeadingAlign,
    pub scene_break: SceneBreak,
    pub first_line: FirstLine,
    pub justify: bool,
}

impl BookStyle {
    /// The lines over a chapter opening: a small label such as "CHAPTER 3"
    /// and the heading itself. `number` is the chapter's display number;
    /// parts and front/back matter have none.
    pub fn chapter_heading(&self, title: &str, number: Option<&str>) -> (Option<String>, Option<String>) {
        let label = number.map(|n| format!("Chapter {n}"));
        let title_says_number = label.as_ref().is_some_and(|l| title.eq_ignore_ascii_case(l) || title.starts_with(l.as_str()));
        match (self.chapter_heading, label) {
            (_, None) | (ChapterHeading::TitleOnly, Some(_)) => (None, Some(title.to_string())),
            (ChapterHeading::NumberOnly, Some(l)) => (None, Some(if title_says_number { title.to_string() } else { l })),
            (ChapterHeading::NumberAndTitle, Some(l)) if title.is_empty() => (None, Some(l)),
            (ChapterHeading::NumberAndTitle, Some(_)) if title_says_number => (None, Some(title.to_string())),
            (ChapterHeading::NumberAndTitle, Some(l)) => (Some(l.to_uppercase()), Some(title.to_string())),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropPos {
    Before,
    After,
    Inside,
}

/// The `.novel` format this build writes. Bump it whenever a release adds
/// data an older Wordmill would drop on save.
/// 1: everything before audio text. 2: audio rules, rewrites, section speech.
/// 3: the book-length target. 4: the writing log. 5: the target date.
/// 6: section status. 7: section point of view. 8: section labels.
/// 9: facts and who's here. 10: dismissed story checks. 11: front and back
/// matter. 12: plotlines.
pub const FORMAT_VERSION: u32 = 12;

/// Optional writing goals for a book. Each is off until the author sets it,
/// and they only ever describe what has been written, never what hasn't.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Goals {
    /// How long the author means the book to be, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_words: Option<u32>,
    /// When the author would like to reach the target, as YYYY-MM-DD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<String>,
    /// Whether the author keeps a writing log for this book.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub log_on: bool,
    /// Words added and removed per day, oldest first. Days with no changes
    /// have no entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub log: Vec<LogDay>,
}

/// One day in the writing log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogDay {
    /// The local date, as YYYY-MM-DD.
    pub date: String,
    pub added: u32,
    pub removed: u32,
}

/// What the pace estimate says, given a target and a date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// About this many words a day, over this many days counting today.
    PerDay { words: u32, days: u32 },
    Reached,
    /// The date is before today.
    Passed,
}

impl Goals {
    pub fn deadline_date(&self) -> Option<chrono::NaiveDate> {
        chrono::NaiveDate::parse_from_str(self.deadline.as_deref()?, "%Y-%m-%d").ok()
    }

    /// A rough daily pace to reach the target by the date, or `None` without
    /// both. Rounded, because it's an estimate, not a quota.
    pub fn pace(&self, words: usize, today: chrono::NaiveDate) -> Option<Pace> {
        let target = self.target_words.filter(|t| *t > 0)? as u64;
        let due = self.deadline_date()?;
        let words = words as u64;
        if words >= target {
            return Some(Pace::Reached);
        }
        if due < today {
            return Some(Pace::Passed);
        }
        let days = (due - today).num_days() as u64 + 1;
        let per_day = (target - words).div_ceil(days);
        let step = match per_day {
            0..=20 => 1,
            21..=999 => 10,
            _ => 50,
        };
        let rounded = (per_day + step / 2) / step * step;
        Some(Pace::PerDay { words: rounded.max(1).min(u32::MAX as u64) as u32, days: days.min(u32::MAX as u64) as u32 })
    }

    /// How far `words` is toward the target, as a whole percentage. It keeps
    /// counting past 100.
    pub fn percent(&self, words: usize) -> Option<u32> {
        let target = self.target_words.filter(|t| *t > 0)?;
        Some((words as u64 * 100 / target as u64).min(u32::MAX as u64) as u32)
    }
}

fn format_v1() -> u32 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Book {
    /// Format of the file this was read from; set to `FORMAT_VERSION` on save.
    #[serde(default = "format_v1")]
    pub format_version: u32,
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub roots: Vec<Node>,
    #[serde(default)]
    pub custom_words: Vec<String>,
    #[serde(default)]
    pub characters: Vec<Character>,
    #[serde(default)]
    pub world: Vec<WorldEntry>,
    /// Novel type; selects the suggested background categories.
    #[serde(default = "default_genre")]
    pub genre: String,
    #[serde(default)]
    pub audio: AudioSettings,
    #[serde(default)]
    pub front: FrontMatter,
    #[serde(default)]
    pub style: BookStyle,
    #[serde(default)]
    pub goals: Goals,
    /// Story checks the writer has said aren't mistakes (see `story_checks`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dismissed_checks: Vec<String>,
    /// The book's plotlines, in the order they're shown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plotlines: Vec<Plotline>,
    next_id: NodeId,
}

impl Default for Book {
    fn default() -> Self {
        let mut book = Book {
            format_version: FORMAT_VERSION,
            title: "Untitled Novel".into(),
            author: String::new(),
            roots: Vec::new(),
            custom_words: Vec::new(),
            characters: Vec::new(),
            world: Vec::new(),
            genre: default_genre(),
            audio: AudioSettings::default(),
            front: FrontMatter::default(),
            style: BookStyle::default(),
            goals: Goals::default(),
            dismissed_checks: Vec::new(),
            plotlines: Vec::new(),
            next_id: 1,
        };
        book.add_child(None, "Chapter 1");
        book
    }
}

/// Parse a `.novel` file. The flag is true when the file was written by a
/// newer Wordmill, so saving over it could drop data this build doesn't know.
pub fn parse_book(json: &str) -> Result<(Book, bool), String> {
    let mut book: Book = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let newer = book.format_version > FORMAT_VERSION;
    if book.format_version < 11 {
        book.split_matter();
    }
    Ok((book, newer))
}

impl Node {
    pub fn kind(&self) -> NodeKind {
        self.kind.unwrap_or_else(|| infer_kind(&self.title))
    }

    /// Drop hand-set speakers whose paragraph no longer exists in the body.
    pub fn prune_audio_speakers(&mut self) {
        if self.audio_speakers.is_empty() {
            return;
        }
        let body = crate::format::strip_notes(&self.body);
        let paras: std::collections::HashSet<&str> = body.lines().map(str::trim).collect();
        self.audio_speakers.retain(|k, _| paras.contains(k.as_str()));
    }

    pub fn word_count(&self) -> usize {
        count_words(&self.body)
    }

    pub fn total_word_count(&self) -> usize {
        self.word_count() + self.children.iter().map(Node::total_word_count).sum::<usize>()
    }

    fn contains(&self, id: NodeId) -> bool {
        self.id == id || self.children.iter().any(|c| c.contains(id))
    }
}

/// If `line` starts with `word` followed by a number/roman numeral, return the
/// text after the word (e.g. "Chapter 12: X" -> ": X" after skipping the number).
fn strip_numbered<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(word)?;
    if !rest.starts_with(' ') {
        return None;
    }
    let rest = rest.trim_start();
    let end = rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    let numeral = &rest[..end];
    let ok = numeral.chars().all(|c| c.is_ascii_digit())
        || numeral.chars().all(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C'));
    ok.then_some(if word == "Part" { rest } else { &rest[end..] })
}

/// Words a reader would see: inline notes don't count.
pub fn count_words(text: &str) -> usize {
    crate::format::strip_notes(text).split_whitespace().count()
}

fn find_in(nodes: &[Node], id: NodeId) -> Option<&Node> {
    for n in nodes {
        if n.id == id {
            return Some(n);
        }
        if let Some(f) = find_in(&n.children, id) {
            return Some(f);
        }
    }
    None
}

fn path_in(nodes: &[Node], id: NodeId, path: &mut Vec<usize>) -> bool {
    for (i, n) in nodes.iter().enumerate() {
        path.push(i);
        if n.id == id || path_in(&n.children, id, path) {
            return true;
        }
        path.pop();
    }
    false
}

impl Book {
    pub fn find(&self, id: NodeId) -> Option<&Node> {
        find_in(&self.roots, id)
    }

    pub fn add_character(&mut self, name: &str) -> NodeId {
        let id = self.next_id;
        self.next_id += 1;
        self.characters.push(Character { id, name: name.into(), ..Character::default() });
        id
    }

    pub fn add_world_entry(&mut self, category: &str, name: &str) -> NodeId {
        let id = self.next_id;
        self.next_id += 1;
        self.world.push(WorldEntry {
            id,
            category: category.into(),
            name: name.into(),
            ..WorldEntry::default()
        });
        id
    }

    /// Add one empty entry per suggested category of the book's genre that has
    /// no entries yet. Returns how many were added.
    pub fn add_starter_entries(&mut self) -> usize {
        let mut added = 0;
        for (cat, _) in crate::templates::genre(&self.genre).categories {
            let exists = self.world.iter().any(|e| e.category.eq_ignore_ascii_case(cat));
            if !exists {
                self.add_world_entry(cat, cat);
                added += 1;
            }
        }
        added
    }

    pub fn find_world_mut(&mut self, id: NodeId) -> Option<&mut WorldEntry> {
        self.world.iter_mut().find(|e| e.id == id)
    }

    pub fn find_character_mut(&mut self, id: NodeId) -> Option<&mut Character> {
        self.characters.iter_mut().find(|c| c.id == id)
    }

    pub fn find_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        let path = self.path_of(id)?;
        let (last, parents) = path.split_last()?;
        Some(&mut self.list_mut(parents)[*last])
    }

    fn path_of(&self, id: NodeId) -> Option<Vec<usize>> {
        let mut p = Vec::new();
        path_in(&self.roots, id, &mut p).then_some(p)
    }

    /// The sibling list that contains the node at `parent_path` + index; for an
    /// empty path this is the root list.
    fn list_mut(&mut self, parent_path: &[usize]) -> &mut Vec<Node> {
        let mut list = &mut self.roots;
        for &i in parent_path {
            list = &mut list[i].children;
        }
        list
    }

    fn new_node(&mut self, title: &str) -> Node {
        let id = self.next_id;
        self.next_id += 1;
        Node {
            id,
            title: title.into(),
            synopsis: String::new(),
            body: String::new(),
            children: Vec::new(),
            collapsed: false,
            kind: None,
            audio_speakers: BTreeMap::new(),
            audio_edits: Vec::new(),
            audio_section: SectionSpeech::default(),
            audio: None,
            status: None,
            pov: None,
            labels: Vec::new(),
            appearing: Vec::new(),
            plot: BTreeMap::new(),
        }
    }

    /// Give a section a label. Labels are trimmed, and one already used in
    /// the book (in any case) is reused as written there, so "Flashback"
    /// and "flashback" stay one label. Returns true if the section changed.
    pub fn add_label(&mut self, id: NodeId, label: &str) -> bool {
        let Some(label) = canonical_label(&self.labels(), label) else { return false };
        self.find_mut(id).is_some_and(|n| n.add_label(label))
    }

    /// Returns true if the section had the label.
    pub fn remove_label(&mut self, id: NodeId, label: &str) -> bool {
        self.find_mut(id).is_some_and(|n| n.remove_label(label))
    }

    /// Every label used in the book, alphabetically, with how many sections
    /// have it.
    pub fn labels(&self) -> Vec<(String, usize)> {
        fn walk(nodes: &[Node], out: &mut BTreeMap<String, (String, usize)>) {
            for n in nodes {
                for l in &n.labels {
                    out.entry(l.to_lowercase()).or_insert_with(|| (l.clone(), 0)).1 += 1;
                }
                walk(&n.children, out);
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.roots, &mut out);
        out.into_values().collect()
    }

    /// Returns true if the point of view changed.
    pub fn set_pov(&mut self, id: NodeId, pov: Option<NodeId>) -> bool {
        match self.find_mut(id) {
            Some(n) if n.pov != pov => {
                n.pov = pov;
                true
            }
            _ => false,
        }
    }

    /// The name of a section's point-of-view character, if it has one.
    pub fn pov_name(&self, pov: Option<NodeId>) -> Option<&str> {
        let id = pov?;
        self.characters.iter().find(|c| c.id == id).map(|c| c.name.as_str())
    }

    /// Delete a character, and clear it as the point of view of any section.
    pub fn remove_character(&mut self, id: NodeId) {
        self.characters.retain(|c| c.id != id);
        self.forget(id);
    }

    pub fn add_plotline(&mut self, name: &str) -> NodeId {
        let id = self.next_id;
        self.next_id += 1;
        self.plotlines.push(Plotline { id, name: name.into(), description: String::new() });
        id
    }

    /// Delete a plotline and take every section out of it, notes and all.
    pub fn remove_plotline(&mut self, id: NodeId) -> bool {
        let before = self.plotlines.len();
        self.plotlines.retain(|p| p.id != id);
        fn clear(nodes: &mut [Node], id: NodeId) {
            for n in nodes {
                n.plot.remove(&id);
                clear(&mut n.children, id);
            }
        }
        clear(&mut self.roots, id);
        self.plotlines.len() != before
    }

    /// Move a plotline one place left (`-1`) or right (`1`) in the list.
    pub fn move_plotline(&mut self, id: NodeId, by: isize) -> bool {
        let Some(i) = self.plotlines.iter().position(|p| p.id == id) else { return false };
        let j = i as isize + by;
        if j < 0 || j as usize >= self.plotlines.len() {
            return false;
        }
        self.plotlines.swap(i, j as usize);
        true
    }

    /// Put a section in a plotline (keeping any note it had) or take it out.
    pub fn set_in_plotline(&mut self, section: NodeId, plotline: NodeId, on: bool) -> bool {
        if !self.plotlines.iter().any(|p| p.id == plotline) {
            return false;
        }
        let Some(n) = self.find_mut(section) else { return false };
        if on && n.kind() == NodeKind::Part {
            return false;
        }
        match (on, n.plot.contains_key(&plotline)) {
            (true, false) => {
                n.plot.insert(plotline, String::new());
                true
            }
            (false, true) => {
                n.plot.remove(&plotline);
                true
            }
            _ => false,
        }
    }

    /// How many sections each plotline has, by plotline id.
    pub fn plotline_counts(&self) -> HashMap<NodeId, usize> {
        fn walk(nodes: &[Node], out: &mut HashMap<NodeId, usize>) {
            for n in nodes {
                for id in n.plot.keys() {
                    *out.entry(*id).or_default() += 1;
                }
                walk(&n.children, out);
            }
        }
        let mut out = HashMap::new();
        walk(&self.roots, &mut out);
        out
    }

    /// Delete a Background entry and untag it from every section.
    pub fn remove_world_entry(&mut self, id: NodeId) {
        self.world.retain(|e| e.id != id);
        self.forget(id);
    }

    /// Clear a deleted character or entry from POVs and appearances.
    fn forget(&mut self, id: NodeId) {
        fn clear(nodes: &mut [Node], id: NodeId) {
            for n in nodes {
                if n.pov == Some(id) {
                    n.pov = None;
                }
                n.appearing.retain(|a| *a != id);
                clear(&mut n.children, id);
            }
        }
        clear(&mut self.roots, id);
    }

    /// Books before format 11 had one "Matter" kind for every unnumbered
    /// section. It reads as `Front`; those after the first chapter become
    /// `Back`. Only sections with the kind set by hand are touched; the
    /// rest are inferred from their titles.
    fn split_matter(&mut self) {
        fn walk(nodes: &mut [Node], seen_chapter: &mut bool) {
            for n in nodes {
                if n.kind() == NodeKind::Chapter {
                    *seen_chapter = true;
                } else if *seen_chapter && n.kind == Some(NodeKind::Front) {
                    n.kind = Some(NodeKind::Back);
                }
                walk(&mut n.children, seen_chapter);
            }
        }
        walk(&mut self.roots, &mut false);
    }

    /// Mark whether a character or Background entry appears in a section.
    /// Returns true if that changed anything.
    pub fn set_appearing(&mut self, section: NodeId, who: NodeId, on: bool) -> bool {
        let Some(n) = self.find_mut(section) else { return false };
        let has = n.appearing.contains(&who);
        if on && !has {
            n.appearing.push(who);
        } else if !on && has {
            n.appearing.retain(|a| *a != who);
        } else {
            return false;
        }
        true
    }

    /// How many sections are told from each character's point of view, and
    /// how many have none.
    pub fn pov_counts(&self) -> HashMap<Option<NodeId>, usize> {
        fn walk(nodes: &[Node], out: &mut HashMap<Option<NodeId>, usize>) {
            for n in nodes {
                *out.entry(n.pov).or_default() += 1;
                walk(&n.children, out);
            }
        }
        let mut out = HashMap::new();
        walk(&self.roots, &mut out);
        out
    }

    /// Returns true if the status changed.
    pub fn set_status(&mut self, id: NodeId, status: Option<Status>) -> bool {
        match self.find_mut(id) {
            Some(n) if n.status != status => {
                n.status = status;
                true
            }
            _ => false,
        }
    }

    /// How many sections have each status, and how many have none.
    pub fn status_counts(&self) -> HashMap<Option<Status>, usize> {
        fn walk(nodes: &[Node], out: &mut HashMap<Option<Status>, usize>) {
            for n in nodes {
                *out.entry(n.status).or_default() += 1;
                walk(&n.children, out);
            }
        }
        let mut out = HashMap::new();
        walk(&self.roots, &mut out);
        out
    }

    /// Returns true if the kind changed.
    pub fn set_kind(&mut self, id: NodeId, kind: NodeKind) -> bool {
        match self.find_mut(id) {
            Some(n) if n.kind() != kind || n.kind.is_none() => {
                n.kind = Some(kind);
                // Parts are headings in the Plot grid, not plotline beats.
                if kind == NodeKind::Part {
                    n.plot.clear();
                }
                true
            }
            _ => false,
        }
    }

    /// Display numbers for chapters only: top-level chapters (including those
    /// inside a Part) count 1, 2, 3... through the whole book; chapters nested
    /// under a chapter are "N.M". Parts and front/back matter get no entry.
    pub fn chapter_numbers(&self) -> HashMap<NodeId, String> {
        fn walk(nodes: &[Node], parent: Option<&str>, counter: &mut usize, out: &mut HashMap<NodeId, String>) {
            let mut sub = 0;
            for n in nodes {
                if n.kind() == NodeKind::Chapter {
                    let label = match parent {
                        Some(p) => {
                            sub += 1;
                            format!("{p}.{sub}")
                        }
                        None => {
                            *counter += 1;
                            counter.to_string()
                        }
                    };
                    out.insert(n.id, label.clone());
                    walk(&n.children, Some(&label), counter, out);
                } else {
                    walk(&n.children, None, counter, out);
                }
            }
        }
        let mut out = HashMap::new();
        walk(&self.roots, None, &mut 0, &mut out);
        out
    }

    /// Append a new item as the last child of `parent` (or as a top-level item).
    pub fn add_child(&mut self, parent: Option<NodeId>, title: &str) -> Option<NodeId> {
        let node = self.new_node(title);
        let id = node.id;
        match parent {
            None => self.roots.push(node),
            Some(p) => {
                let n = self.find_mut(p)?;
                n.collapsed = false;
                n.children.push(node);
            }
        }
        Some(id)
    }

    /// Keep new ids above any `other` has used, so sections created after a
    /// restore never reuse an id that meant a different section before.
    pub fn keep_ids_after(&mut self, other: &Book) {
        self.next_id = self.next_id.max(other.next_id);
    }

    /// Put an existing node back into the outline under `parent` (top level
    /// when `None`), directly after the sibling `after`, or first when `after`
    /// is `None` or not a sibling. Used to restore a section from a saved
    /// version; the node keeps its id, which must not be in the book.
    pub fn insert_node(&mut self, parent: Option<NodeId>, after: Option<NodeId>, node: Node) -> bool {
        if self.find(node.id).is_some() {
            return false;
        }
        self.next_id = self.next_id.max(node.id + 1);
        let list = match parent {
            None => &mut self.roots,
            Some(p) => match self.find_mut(p) {
                Some(n) => &mut n.children,
                None => return false,
            },
        };
        let at = after.and_then(|a| list.iter().position(|n| n.id == a)).map_or(0, |i| i + 1);
        list.insert(at, node);
        true
    }

    /// Insert a new item directly after `id`, at the same level.
    pub fn add_sibling_after(&mut self, id: NodeId, title: &str) -> Option<NodeId> {
        let path = self.path_of(id)?;
        let node = self.new_node(title);
        let new_id = node.id;
        let (last, parents) = path.split_last()?;
        self.list_mut(parents).insert(last + 1, node);
        Some(new_id)
    }

    /// Remove an item together with all of its sub-items.
    pub fn remove(&mut self, id: NodeId) -> Option<Node> {
        let path = self.path_of(id)?;
        let (last, parents) = path.split_last()?;
        Some(self.list_mut(parents).remove(*last))
    }

    pub fn move_up(&mut self, id: NodeId) -> bool {
        let Some(path) = self.path_of(id) else { return false };
        let (&i, parents) = path.split_last().unwrap();
        if i == 0 {
            return false;
        }
        self.list_mut(parents).swap(i, i - 1);
        true
    }

    pub fn move_down(&mut self, id: NodeId) -> bool {
        let Some(path) = self.path_of(id) else { return false };
        let (&i, parents) = path.split_last().unwrap();
        let list = self.list_mut(parents);
        if i + 1 >= list.len() {
            return false;
        }
        list.swap(i, i + 1);
        true
    }

    /// Make the item the last child of its previous sibling.
    pub fn indent(&mut self, id: NodeId) -> bool {
        let Some(path) = self.path_of(id) else { return false };
        let (&i, parents) = path.split_last().unwrap();
        if i == 0 {
            return false;
        }
        let list = self.list_mut(parents);
        let node = list.remove(i);
        let prev = &mut list[i - 1];
        prev.collapsed = false;
        prev.children.push(node);
        true
    }

    /// Make the item a sibling placed right after its parent.
    pub fn outdent(&mut self, id: NodeId) -> bool {
        let Some(path) = self.path_of(id) else { return false };
        if path.len() < 2 {
            return false;
        }
        let (&i, parents) = path.split_last().unwrap();
        let node = self.list_mut(parents).remove(i);
        let (&pi, grand) = parents.split_last().unwrap();
        self.list_mut(grand).insert(pi + 1, node);
        true
    }

    /// Move an entire section (item + descendants) relative to `target`.
    /// Returns false if the move is invalid (onto itself or its own subtree).
    pub fn move_to(&mut self, id: NodeId, target: NodeId, pos: DropPos) -> bool {
        if id == target {
            return false;
        }
        match self.find(id) {
            Some(n) if !n.children.iter().any(|c| c.contains(target)) => {}
            _ => return false,
        }
        if self.find(target).is_none() {
            return false;
        }
        let Some(node) = self.remove(id) else { return false };
        let tpath = self.path_of(target).expect("target outside moved subtree");
        match pos {
            DropPos::Inside => {
                let (last, parents) = tpath.split_last().unwrap();
                let t = &mut self.list_mut(parents)[*last];
                t.collapsed = false;
                t.children.push(node);
            }
            DropPos::Before | DropPos::After => {
                let (last, parents) = tpath.split_last().unwrap();
                let at = if pos == DropPos::Before { *last } else { last + 1 };
                self.list_mut(parents).insert(at, node);
            }
        }
        true
    }

    /// Depth-first manuscript order: (id, depth, outline number like "2.1").
    pub fn flatten(&self) -> Vec<(NodeId, usize, String)> {
        fn walk(nodes: &[Node], depth: usize, prefix: &str, out: &mut Vec<(NodeId, usize, String)>) {
            for (i, n) in nodes.iter().enumerate() {
                let num = if prefix.is_empty() {
                    format!("{}", i + 1)
                } else {
                    format!("{prefix}.{}", i + 1)
                };
                out.push((n.id, depth, num.clone()));
                walk(&n.children, depth + 1, &num, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.roots, 0, "", &mut out);
        out
    }

    /// Words in the outline sections only; the cover, title page and
    /// copyright page are not counted.
    pub fn total_word_count(&self) -> usize {
        self.roots.iter().map(Node::total_word_count).sum()
    }

    /// The Copyright page text for the chosen template.
    pub fn copyright_text(&self) -> String {
        let f = &self.front;
        if f.copyright == CopyrightTemplate::Custom {
            return f.copyright_custom.clone();
        }
        let year = match f.copyright_year.trim() {
            "" => current_year().to_string(),
            y => y.to_string(),
        };
        let holder = match (f.copyright_holder.trim(), self.author.trim()) {
            ("", "") => "the author",
            ("", a) => a,
            (h, _) => h,
        };
        let mut out = match f.copyright {
            CopyrightTemplate::AllRightsReserved => format!(
                "Copyright \u{a9} {year} {holder}\nAll rights reserved.\n\n\
                 No part of this book may be reproduced in any form or by any means without written \
                 permission from the copyright holder, except for brief quotations in a review."
            ),
            CopyrightTemplate::CreativeCommons => format!(
                "Copyright \u{a9} {year} {holder}\n\n\
                 This work is licensed under the Creative Commons Attribution 4.0 International License. \
                 To view a copy of this license, visit creativecommons.org/licenses/by/4.0/."
            ),
            CopyrightTemplate::PublicDomain => format!(
                "{holder} has dedicated this work to the public domain ({year}) under CC0 1.0 Universal. \
                 You may copy, modify and distribute it without asking permission."
            ),
            CopyrightTemplate::Custom => unreachable!(),
        };
        if f.fiction_notice {
            out.push_str(
                "\n\nThis is a work of fiction. Names, characters, places and incidents are the products \
                 of the author's imagination or are used fictitiously. Any resemblance to actual persons, \
                 living or dead, or to actual events is coincidental.",
            );
        }
        let mut tail = Vec::new();
        if !f.isbn.trim().is_empty() {
            tail.push(format!("ISBN {}", f.isbn.trim()));
        }
        if !f.publisher.trim().is_empty() {
            tail.push(format!("Published by {}", f.publisher.trim()));
        }
        if !f.edition.trim().is_empty() {
            tail.push(f.edition.trim().to_string());
        }
        if !tail.is_empty() {
            out.push_str("\n\n");
            out.push_str(&tail.join("\n"));
        }
        out
    }

    /// Append sections parsed from a plain-text outline. Recognised lines:
    /// `Prelude ...: synopsis`, `Part I: Title (Chapters 1-7)` (becomes a parent
    /// of the chapters that follow) and `Chapter N: Title: synopsis` (or
    /// `Chapter N: Title. synopsis`). Other lines extend the previous synopsis.
    /// Returns the number of sections added.
    pub fn import_outline(&mut self, text: &str) -> usize {
        let untouched = self.roots.len() == 1
            && self.roots[0].body.is_empty()
            && self.roots[0].synopsis.is_empty()
            && self.roots[0].children.is_empty()
            && self.roots[0].title == "Chapter 1";
        if untouched {
            self.roots.clear();
        }

        let mut added = 0;
        let mut part: Option<NodeId> = None;
        let mut last: Option<NodeId> = None;
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (parent, title, synopsis, kind) = if let Some(rest) = strip_numbered(line, "Part") {
                let head = rest.split_once(':').map_or(rest, |(_, t)| t).trim();
                let head = match head.rfind('(') {
                    Some(i) if head.ends_with(')') => head[..i].trim(),
                    _ => head,
                };
                let roman = line["Part".len()..].trim_start().split(':').next().unwrap_or("").trim();
                (None, format!("Part {roman}: {head}"), String::new(), NodeKind::Part)
            } else if let Some(rest) = strip_numbered(line, "Chapter") {
                let rest = rest.trim_start_matches([':', '.', ' ']);
                let cut = [rest.find(": "), rest.find(". ")].into_iter().flatten().min();
                let (t, s) = match cut {
                    Some(i) => (rest[..i].trim(), rest[i + 2..].trim()),
                    None => (rest.trim_end_matches('.'), ""),
                };
                (part, t.to_string(), s.to_string(), NodeKind::Chapter)
            } else if line.starts_with("Prelude") {
                let (t, s) = line.split_once(':').unwrap_or((line, ""));
                (None, t.trim().to_string(), s.trim().to_string(), NodeKind::Front)
            } else {
                if let Some(n) = last.and_then(|id| self.find_mut(id)) {
                    if !n.synopsis.is_empty() {
                        n.synopsis.push(' ');
                    }
                    n.synopsis.push_str(line);
                }
                continue;
            };
            let Some(id) = self.add_child(parent, &title) else { continue };
            if let Some(n) = self.find_mut(id) {
                n.synopsis = synopsis;
                n.kind = Some(kind);
            }
            if kind == NodeKind::Part {
                part = Some(id);
            } else if parent.is_none() {
                part = None;
            }
            last = Some(id);
            added += 1;
        }
        added
    }

    pub fn to_markdown(&self) -> String {
        fn walk(nodes: &[Node], depth: usize, out: &mut String) {
            for n in nodes {
                out.push_str(&"#".repeat((depth + 1).min(6)));
                out.push(' ');
                out.push_str(&n.title);
                out.push_str("\n\n");
                let body = crate::format::strip_notes(&n.body);
                if !body.trim().is_empty() {
                    out.push_str(body.trim_end());
                    out.push_str("\n\n");
                }
                walk(&n.children, depth + 1, out);
            }
        }
        let mut out = format!("# {}\n\n", self.title);
        if !self.author.is_empty() {
            out.push_str(&format!("*by {}*\n\n", self.author));
        }
        walk(&self.roots, 1, &mut out);
        out
    }

    pub fn to_plain_text(&self) -> String {
        fn strip(s: &str) -> String {
            s.lines()
                .map(|l| l.trim_start_matches('#').trim_start())
                .collect::<Vec<_>>()
                .join("\n")
                .replace("**", "")
                .replace("__", "")
                .replace('*', "")
        }
        fn walk(nodes: &[Node], out: &mut String) {
            for n in nodes {
                out.push_str(&n.title);
                out.push_str("\n\n");
                let body = crate::format::strip_notes(&n.body);
                if !body.trim().is_empty() {
                    out.push_str(&strip(body.trim_end()));
                    out.push_str("\n\n");
                }
                walk(&n.children, out);
            }
        }
        let mut out = format!("{}\n", self.title);
        if !self.author.is_empty() {
            out.push_str(&format!("by {}\n", self.author));
        }
        out.push('\n');
        walk(&self.roots, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn notes_never_export() {
        let mut b = Book::default();
        let id = b.roots[0].id;
        b.find_mut(id).unwrap().body = "He left [[why?]] early.\n[[Fix the ending]]\nThe end.".into();
        for out in [b.to_markdown(), b.to_plain_text()] {
            assert!(out.contains("He left early.\nThe end."), "{out}");
            assert!(!out.contains("[["));
        }
        let blocks = crate::manuscript::blocks(&b.find(id).unwrap().body);
        assert_eq!(blocks.len(), 2);
    }

    use super::*;

    fn titles(b: &Book) -> Vec<String> {
        b.flatten()
            .iter()
            .map(|(id, d, _)| format!("{}{}", "-".repeat(*d), b.find(*id).unwrap().title))
            .collect()
    }

    fn sample() -> (Book, [NodeId; 5]) {
        let mut b = Book { roots: vec![], ..Book::default() };
        let a = b.add_child(None, "A").unwrap();
        let a1 = b.add_child(Some(a), "A1").unwrap();
        let a2 = b.add_child(Some(a), "A2").unwrap();
        let bb = b.add_child(None, "B").unwrap();
        let c = b.add_child(None, "C").unwrap();
        let _ = (a1, a2);
        (b, [a, a1, a2, bb, c])
    }

    #[test]
    fn move_down_moves_whole_section() {
        let (mut b, [a, ..]) = sample();
        assert!(b.move_down(a));
        assert_eq!(titles(&b), ["B", "A", "-A1", "-A2", "C"]);
    }

    #[test]
    fn indent_outdent() {
        let (mut b, [_, _, _, bb, _]) = sample();
        assert!(b.indent(bb));
        assert_eq!(titles(&b), ["A", "-A1", "-A2", "-B", "C"]);
        assert!(b.outdent(bb));
        assert_eq!(titles(&b), ["A", "-A1", "-A2", "B", "C"]);
    }

    #[test]
    fn move_to_positions() {
        let (mut b, [a, a1, _, _, c]) = sample();
        assert!(b.move_to(c, a, DropPos::Before));
        assert_eq!(titles(&b), ["C", "A", "-A1", "-A2", "B"]);
        assert!(b.move_to(a, c, DropPos::Inside));
        assert_eq!(titles(&b), ["C", "-A", "--A1", "--A2", "B"]);
        assert!(b.move_to(a1, c, DropPos::After));
        assert_eq!(titles(&b), ["C", "-A", "--A2", "A1", "B"]);
    }

    #[test]
    fn cannot_move_into_own_subtree() {
        let (mut b, [a, a1, ..]) = sample();
        assert!(!b.move_to(a, a1, DropPos::Inside));
        assert!(!b.move_to(a, a, DropPos::After));
        assert_eq!(titles(&b), ["A", "-A1", "-A2", "B", "C"]);
    }

    #[test]
    fn kinds_and_chapter_numbers() {
        let mut b = Book::default();
        b.roots.clear();
        b.import_outline(
            "Prelude (The Docks): Dan Dan.\nPart I: Seeds (Chapters 1-2)\nChapter 1: A. x\nChapter 2: B. y\nPart II: Shadows\nChapter 3: C. z",
        );
        let kinds: Vec<_> = b.flatten().iter().map(|(id, _, _)| b.find(*id).unwrap().kind()).collect();
        use NodeKind::*;
        assert_eq!(kinds, [Front, Part, Chapter, Chapter, Part, Chapter]);
        let nums = b.chapter_numbers();
        let ids: Vec<_> = b.flatten().iter().map(|(id, _, _)| *id).collect();
        assert!(!nums.contains_key(&ids[0]) && !nums.contains_key(&ids[1]));
        assert_eq!(nums[&ids[2]], "1");
        assert_eq!(nums[&ids[3]], "2");
        assert_eq!(nums[&ids[5]], "3");
    }

    #[test]
    fn old_matter_splits_into_front_and_back() {
        let json = r#"{"format_version":10,"title":"A","next_id":5,"roots":[
            {"id":1,"title":"Foreword","kind":"Matter"},
            {"id":2,"title":"One"},
            {"id":3,"title":"Afterword","kind":"Matter"},
            {"id":4,"title":"Interlude"}]}"#;
        let (b, _) = parse_book(json).unwrap();
        let kinds: Vec<NodeKind> = [1, 2, 3, 4].iter().map(|id| b.find(*id).unwrap().kind()).collect();
        assert_eq!(kinds, vec![NodeKind::Front, NodeKind::Chapter, NodeKind::Back, NodeKind::Front]);
        // Saved again, it says so plainly.
        let out = serde_json::to_string(&b).unwrap();
        assert!(out.contains(r#""kind":"Back""#) && !out.contains("Matter"));
        // A format 11 book keeps what it says.
        let eleven = out.replace(r#""kind":"Back""#, r#""kind":"Front""#).replace(r#""format_version":10"#, r#""format_version":11"#);
        let (b, _) = parse_book(&eleven).unwrap();
        assert_eq!(b.find(3).unwrap().kind(), NodeKind::Front);
    }

    #[test]
    fn legacy_titles_infer_kind() {
        let mut b = Book::default();
        let id = b.add_child(None, "Part II: Shadows").unwrap();
        let id2 = b.add_child(None, "Epilogue").unwrap();
        let id3 = b.add_child(None, "Part of the Plan").unwrap();
        assert_eq!(b.find(id).unwrap().kind(), NodeKind::Part);
        assert_eq!(b.find(id2).unwrap().kind(), NodeKind::Back);
        assert_eq!(b.find(id3).unwrap().kind(), NodeKind::Chapter);
        assert!(b.set_kind(id3, NodeKind::Part));
        assert!(!b.set_kind(id3, NodeKind::Part));
    }

    #[test]
    fn manuscript_follows_outline() {
        let (mut b, [a, _, _, bb, _]) = sample();
        b.find_mut(a).unwrap().body = "alpha".into();
        b.find_mut(bb).unwrap().body = "beta".into();
        b.move_to(bb, a, DropPos::Before);
        let md = b.to_markdown();
        assert!(md.find("beta").unwrap() < md.find("alpha").unwrap());
    }

    #[test]
    fn imports_outline_text() {
        let mut b = Book::default();
        let n = b.import_outline(
            "Prelude (The Docks, at Night): Dan Dan inspects barrels.\n\
             Part I: Seeds of Power (Chapters 1–7)\n\
             Chapter 1: Market Street: Paris visits the market.\n\
             Chapter 2: Whispers of War. Marvan and Langmar talk.\n\
             Part II: Shadows & Syndicate (Chapters 11–17)\n\
             Chapter 12: Into the Underbelly. Paris gravitates.",
        );
        assert_eq!(n, 6);
        assert_eq!(
            titles(&b),
            [
                "Prelude (The Docks, at Night)",
                "Part I: Seeds of Power",
                "-Market Street",
                "-Whispers of War",
                "Part II: Shadows & Syndicate",
                "-Into the Underbelly"
            ]
        );
        let id = b.roots[1].children[1].id;
        assert_eq!(b.find(id).unwrap().synopsis, "Marvan and Langmar talk.");
    }

    #[test]
    fn remove_and_counts() {
        let (mut b, [a, _, _, bb, _]) = sample();
        b.find_mut(bb).unwrap().body = "one two three".into();
        assert_eq!(b.total_word_count(), 3);
        b.remove(a);
        assert_eq!(titles(&b), ["B", "C"]);
    }

    #[test]
    fn copyright_text_fills_in_from_title_page() {
        let mut b = Book { author: "Jane Writer".into(), ..Book::default() };
        b.front.copyright_year = "2026".into();
        b.front.isbn = "978-0-00-000000-0".into();
        let t = b.copyright_text();
        assert!(t.starts_with("Copyright \u{a9} 2026 Jane Writer\nAll rights reserved."));
        assert!(t.contains("work of fiction"));
        assert!(t.ends_with("ISBN 978-0-00-000000-0"));
        b.front.fiction_notice = false;
        assert!(!b.copyright_text().contains("work of fiction"));
        b.front.copyright = CopyrightTemplate::Custom;
        b.front.copyright_custom = "Mine.".into();
        assert_eq!(b.copyright_text(), "Mine.");
    }

    #[test]
    fn older_files_get_default_front_matter_and_style() {
        let json = r#"{"title":"Old","roots":[],"next_id":1}"#;
        let b: Book = serde_json::from_str(json).unwrap();
        assert!(b.front.fiction_notice);
        assert!(b.front.cover.is_none());
        assert_eq!(b.style, BookStyle::default());
    }

    #[test]
    fn length_target_progress() {
        let mut g = Goals::default();
        assert_eq!(g.percent(40_000), None, "off unless set");
        g.target_words = Some(80_000);
        assert_eq!(g.percent(0), Some(0));
        assert_eq!(g.percent(40_000), Some(50));
        assert_eq!(g.percent(79_999), Some(99));
        assert_eq!(g.percent(96_000), Some(120), "keeps counting past the target");
        g.target_words = Some(0);
        assert_eq!(g.percent(10), None);
    }

    #[test]
    fn length_target_is_saved_only_when_set() {
        let mut b = Book::default();
        let json = serde_json::to_string(&b).unwrap();
        assert!(!json.contains("target_words"));
        b.goals.target_words = Some(90_000);
        let (back, _) = parse_book(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back.goals.target_words, Some(90_000));
        assert!(!serde_json::to_string(&back).unwrap().contains("log"));
        assert!(!serde_json::to_string(&back).unwrap().contains("deadline"));
    }

    #[test]
    fn reads_books_saved_by_each_0_6_release() {
        let book = |v: u32, root: &str, extra: &str| {
            format!(
                r#"{{"format_version":{v},"title":"A","next_id":9,"characters":[{{"id":5,"name":"Mara"{facts}}}],
                "world":[{{"id":6,"category":"Place","name":"Inn"}}],"roots":[{root}]{extra}}}"#,
                facts = if v >= 9 { r#","facts":[{"key":"eyes","value":"grey"}]"# } else { "" },
            )
        };
        // 0.6.1: format 6, status.
        let (b, newer) = parse_book(&book(6, r#"{"id":1,"title":"One","status":"done"}"#, "")).unwrap();
        assert!(!newer);
        assert_eq!(b.find(1).unwrap().status, Some(Status::Done));
        // 0.6.2: format 7, point of view.
        let (b, _) = parse_book(&book(7, r#"{"id":1,"title":"One","pov":5}"#, "")).unwrap();
        assert_eq!(b.pov_name(b.find(1).unwrap().pov), Some("Mara"));
        // 0.6.4: format 8, labels.
        let (b, _) = parse_book(&book(8, r#"{"id":1,"title":"One","labels":["battle"]}"#, "")).unwrap();
        assert!(b.find(1).unwrap().has_label("Battle"));
        // 0.6.7: format 9, facts and who's here.
        let (b, _) = parse_book(&book(9, r#"{"id":1,"title":"One","appearing":[5,6]}"#, "")).unwrap();
        assert_eq!(b.find(1).unwrap().appearing, vec![5, 6]);
        assert_eq!(b.characters[0].facts[0].value, "grey");
        // 0.6.8: format 10, dismissed story checks; "Matter" still splits.
        let (b, _) = parse_book(&book(
            10,
            r#"{"id":1,"title":"Prelude","kind":"Matter"},{"id":2,"title":"One"},{"id":3,"title":"Coda","kind":"Matter"}"#,
            r#","dismissed_checks":["variant:5:Mra"]"#,
        ))
        .unwrap();
        assert_eq!(b.dismissed_checks, vec!["variant:5:Mra".to_string()]);
        assert_eq!(b.find(1).unwrap().kind(), NodeKind::Front);
        assert_eq!(b.find(3).unwrap().kind(), NodeKind::Back);
        // 0.6.9: format 11, front and back matter stored as set.
        let (b, _) = parse_book(&book(11, r#"{"id":1,"title":"One"},{"id":2,"title":"Coda","kind":"Front"}"#, "")).unwrap();
        assert_eq!(b.find(2).unwrap().kind(), NodeKind::Front);
        // A book from a newer Wordmill is flagged.
        let (_, newer) = parse_book(&book(FORMAT_VERSION + 1, "", "")).unwrap();
        assert!(newer);
    }

    #[test]
    fn plotlines_are_saved_reordered_and_forgotten() {
        let mut b = Book::default();
        let one = b.roots[0].id;
        let two = b.add_child(None, "Two").unwrap();
        let quest = b.add_plotline("Main quest");
        let island = b.add_plotline("Sancho's island");
        assert!(b.set_in_plotline(one, quest, true));
        assert!(!b.set_in_plotline(one, quest, true), "already in it");
        assert!(b.set_in_plotline(two, quest, true));
        assert!(b.set_in_plotline(two, island, true));
        assert!(!b.set_in_plotline(two, 999, true), "no such plotline");
        // Parts are headings, not beats: they can't join, and becoming one leaves.
        let part = b.add_child(None, "Three").unwrap();
        assert!(b.set_in_plotline(part, quest, true));
        b.set_kind(part, NodeKind::Part);
        assert!(b.find(part).unwrap().plot.is_empty());
        assert!(!b.set_in_plotline(part, quest, true));
        b.find_mut(two).unwrap().plot.insert(island, "the promise".into());
        assert_eq!(b.plotline_counts()[&quest], 2);
        // Saved and read back.
        let json = serde_json::to_string(&b).unwrap();
        let (back, _) = parse_book(&json).unwrap();
        assert_eq!(back.plotlines, b.plotlines);
        assert_eq!(back.find(two).unwrap().plot[&island], "the promise");
        // Reordering moves the column; it can't go past either end.
        assert!(b.move_plotline(island, -1));
        assert!(!b.move_plotline(island, -1));
        assert_eq!(b.plotlines[0].id, island);
        // Taking a section out drops its note; deleting a plotline clears it everywhere.
        assert!(b.set_in_plotline(two, island, false));
        assert!(b.set_in_plotline(two, island, true));
        assert_eq!(b.find(two).unwrap().plot[&island], "");
        assert!(b.remove_plotline(quest));
        assert!(b.find(one).unwrap().plot.is_empty());
        assert!(!b.find(two).unwrap().plot.contains_key(&quest));
        // A book without plotlines doesn't mention them.
        let json = serde_json::to_string(&Book::default()).unwrap();
        assert!(!json.contains("plot"));
    }

    #[test]
    fn reads_books_saved_by_each_0_5_release() {
        // 0.4.x: format 2, no goals.
        let (b, newer) = parse_book(r#"{"format_version":2,"title":"A","roots":[],"next_id":1}"#).unwrap();
        assert!(!newer);
        assert_eq!(b.goals, Goals::default());
        // 0.5.2: format 3, a length target.
        let (b, newer) =
            parse_book(r#"{"format_version":3,"title":"A","roots":[],"next_id":1,"goals":{"target_words":80000}}"#).unwrap();
        assert!(!newer);
        assert_eq!(b.goals.target_words, Some(80_000));
        // 0.5.3: format 4, the writing log.
        let (b, _) = parse_book(
            r#"{"format_version":4,"title":"A","roots":[],"next_id":1,
                "goals":{"log_on":true,"log":[{"date":"2026-12-04","added":652,"removed":31}]}}"#,
        )
        .unwrap();
        assert!(b.goals.log_on);
        assert_eq!(b.goals.log, vec![LogDay { date: "2026-12-04".into(), added: 652, removed: 31 }]);
        // 0.5.4 and 0.5.5: format 5, the target date.
        let (b, newer) = parse_book(
            r#"{"format_version":5,"title":"A","roots":[],"next_id":1,
                "goals":{"target_words":80000,"deadline":"2027-03-31"}}"#,
        )
        .unwrap();
        assert!(!newer);
        assert_eq!(b.goals.deadline_date(), chrono::NaiveDate::from_ymd_opt(2027, 3, 31));
        // A date that doesn't parse is ignored rather than refusing the book.
        let (b, _) = parse_book(
            r#"{"format_version":5,"title":"A","roots":[],"next_id":1,"goals":{"target_words":1,"deadline":"soon"}}"#,
        )
        .unwrap();
        assert_eq!(b.goals.pace(0, chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()), None);
    }

    #[test]
    fn section_status_is_saved_only_when_set() {
        let mut b = Book::default();
        let a = b.add_child(None, "One").unwrap();
        let c = b.add_child(None, "Two").unwrap();
        assert!(!serde_json::to_string(&b).unwrap().contains("status"));
        assert!(b.set_status(a, Some(Status::Revised)));
        assert!(!b.set_status(a, Some(Status::Revised)));
        let json = serde_json::to_string(&b).unwrap();
        assert!(json.contains(r#""status":"revised""#));
        let (back, _) = parse_book(&json).unwrap();
        assert_eq!(back.find(a).unwrap().status, Some(Status::Revised));
        assert_eq!(back.find(c).unwrap().status, None);
        let counts = back.status_counts();
        assert_eq!(counts.get(&Some(Status::Revised)), Some(&1));
        assert_eq!(counts.get(&Some(Status::Done)), None);
    }

    #[test]
    fn point_of_view_is_saved_and_cleared_with_its_character() {
        let mut b = Book::default();
        let s = b.add_child(None, "One").unwrap();
        let other = b.add_child(None, "Two").unwrap();
        let sancho = b.add_character("Sancho");
        assert!(!serde_json::to_string(&b).unwrap().contains("pov"));
        assert!(b.set_pov(s, Some(sancho)));
        assert!(!b.set_pov(s, Some(sancho)));
        let (back, _) = parse_book(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back.find(s).unwrap().pov, Some(sancho));
        assert_eq!(back.pov_name(Some(sancho)), Some("Sancho"));
        assert_eq!(back.pov_counts().get(&Some(sancho)), Some(&1));
        assert_eq!(back.find(other).unwrap().pov, None);
        b.remove_character(sancho);
        assert!(b.characters.is_empty());
        assert_eq!(b.find(s).unwrap().pov, None);
        assert_eq!(b.pov_name(Some(sancho)), None);
    }

    #[test]
    fn labels_are_shared_across_sections_whatever_their_case() {
        let mut b = Book::default();
        let a = b.add_child(None, "One").unwrap();
        let c = b.add_child(None, "Two").unwrap();
        assert!(!serde_json::to_string(&b).unwrap().contains("labels"));
        assert!(b.add_label(a, "  Flashback "));
        assert!(!b.add_label(a, "flashback"));
        assert!(b.add_label(c, "FLASHBACK"));
        assert!(b.add_label(c, "battle"));
        assert!(!b.add_label(c, "   "));
        assert_eq!(b.find(c).unwrap().labels, vec!["Flashback".to_string(), "battle".to_string()]);
        assert_eq!(b.labels(), vec![("battle".to_string(), 1), ("Flashback".to_string(), 2)]);
        let (back, _) = parse_book(&serde_json::to_string(&b).unwrap()).unwrap();
        assert!(back.find(a).unwrap().has_label("FLASHBACK"));
        assert!(b.remove_label(a, "FLASHBACK"));
        assert!(!b.remove_label(a, "flashback"));
        assert_eq!(b.labels(), vec![("battle".to_string(), 1), ("Flashback".to_string(), 1)]);
    }

    #[test]
    fn facts_and_appearances_are_saved_and_forgotten() {
        let mut b = Book::default();
        let s = b.roots[0].id;
        assert!(!serde_json::to_string(&b).unwrap().contains("appearing"));
        let sancho = b.add_character("Sancho");
        let inn = b.add_world_entry("Place", "The Inn");
        b.find_character_mut(sancho).unwrap().facts.push(Fact { key: "mount".into(), value: "donkey".into() });
        assert!(b.set_appearing(s, sancho, true));
        assert!(!b.set_appearing(s, sancho, true));
        assert!(b.set_appearing(s, inn, true));
        let (back, _) = parse_book(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back.find(s).unwrap().appearing, vec![sancho, inn]);
        assert_eq!(back.characters.iter().find(|c| c.id == sancho).unwrap().facts[0].value, "donkey");
        b.remove_world_entry(inn);
        assert_eq!(b.find(s).unwrap().appearing, vec![sancho]);
        b.remove_character(sancho);
        assert!(b.find(s).unwrap().appearing.is_empty());
    }

    #[test]
    fn pace_estimate() {
        let day = |m, d| chrono::NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        let mut g = Goals { target_words: Some(80_000), ..Goals::default() };
        assert_eq!(g.pace(10_000, day(12, 4)), None);
        g.deadline = Some("2026-12-31".into());
        // 70,000 words over 28 days, counting today, is 2,500 a day.
        assert_eq!(g.pace(10_000, day(12, 4)), Some(Pace::PerDay { words: 2_500, days: 28 }));
        // Rounded to a friendly number: 70,000 / 27 is 2,592.6.
        assert_eq!(g.pace(10_000, day(12, 5)), Some(Pace::PerDay { words: 2_600, days: 27 }));
        assert_eq!(g.pace(79_990, day(12, 31)), Some(Pace::PerDay { words: 10, days: 1 }));
        assert_eq!(g.pace(80_000, day(12, 4)), Some(Pace::Reached));
        assert_eq!(g.pace(10_000, chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()), Some(Pace::Passed));
        g.target_words = None;
        assert_eq!(g.pace(10_000, day(12, 4)), None);
    }

    #[test]
    fn format_version_is_read_and_newer_files_are_detected() {
        let (old, newer) = parse_book(r#"{"title":"Old","roots":[],"next_id":1}"#).unwrap();
        assert_eq!(old.format_version, 1);
        assert!(!newer);
        let json = format!(
            r#"{{"format_version":{},"title":"New","roots":[],"next_id":1}}"#,
            FORMAT_VERSION + 1
        );
        assert!(parse_book(&json).unwrap().1);
        let b = Book::default();
        assert_eq!(b.format_version, FORMAT_VERSION);
        assert!(
            serde_json::to_string(&b)
                .unwrap()
                .contains(&format!("\"format_version\":{FORMAT_VERSION}"))
        );
    }

    #[test]
    fn audio_text_round_trips_and_rules_default_to_whole_word() {
        let mut b = Book::default();
        let id = b.roots[0].id;
        let n = b.find_mut(id).unwrap();
        n.audio_edits.push(AudioEdit {
            printed: "It was mine.".into(),
            spoken: "It was \"mine\".".into(),
        });
        n.audio_section.before = "[long pause]".into();
        let json = serde_json::to_string(&b).unwrap();
        let back: Book = serde_json::from_str(&json).unwrap();
        let n = back.find(id).unwrap();
        assert_eq!(n.audio_edits.len(), 1);
        assert_eq!(n.audio_section.before, "[long pause]");
        let r: AudioRule = serde_json::from_str(r#"{"find":"Siobhan","say":"shi-VAWN"}"#).unwrap();
        assert!(r.whole_word && !r.case_sensitive);
        // Nothing extra is written for books without audio text.
        assert!(
            !serde_json::to_string(&Book::default())
                .unwrap()
                .contains("audio_edits")
        );
    }

    #[test]
    fn front_matter_words_are_not_counted() {
        let mut b = Book::default();
        b.front.subtitle = "many words here".into();
        b.front.copyright_custom = "and here too".into();
        assert_eq!(b.total_word_count(), 0);
    }

    /// A book saved by Wordmill 0.2.0 (the sample book, without its images)
    /// opens with everything in place, and every export can handle it.
    #[test]
    fn opens_a_book_saved_by_0_2_0() {
        let json = include_str!("../tests/fixtures/book-0.2.0.novel");
        let (book, newer) = parse_book(json).unwrap();
        assert!(!newer);
        let (sample, _) = crate::shots::sample_book();
        assert_eq!(book.title, sample.title);
        assert_eq!(book.author, sample.author);
        let outline = |b: &Book| {
            b.flatten().into_iter().map(|(id, depth, _)| (b.find(id).unwrap().title.clone(), depth)).collect::<Vec<_>>()
        };
        assert_eq!(outline(&book), outline(&sample));
        for (id, _, _) in sample.flatten() {
            let (a, b) = (sample.find(id).unwrap(), book.find(id).unwrap());
            assert_eq!((&a.body, &a.synopsis, a.kind), (&b.body, &b.synopsis, b.kind), "{}", a.title);
        }
        assert_eq!(book.characters.len(), sample.characters.len());
        assert_eq!(book.world.len(), sample.world.len());
        assert_eq!(book.style, sample.style);

        // Saving and reopening keeps it the same.
        let again = parse_book(&serde_json::to_string(&book).unwrap()).unwrap().0;
        assert_eq!(serde_json::to_value(&again).unwrap(), serde_json::to_value(&book).unwrap());

        let contact = crate::contact::Contact::default();
        assert!(crate::epub::build(&book, "2026-12-03T00:00:00Z").is_ok());
        assert!(crate::docx::build(&book, &contact, "2026-12-03T00:00:00Z").is_ok());
        assert!(crate::odt::build(&book, &contact, "2026-12-03T00:00:00Z").is_ok());
        assert!(!book.to_markdown().is_empty());
    }
}
