use crate::audio;
use crate::autosave;
use crate::elevenlabs::{self, Event, KeySource, Voice};
use crate::editor::{self, Env, FormatCmd, SpellAction};
use crate::format;
use crate::icons::{self, Icon};
use crate::pages;
#[cfg(target_os = "macos")]
use crate::macos_menu::{MenuAction, NativeMenu};
use crate::model::{
    BodyFont, Book, ChapterHeading, CopyrightTemplate, DropPos, FirstLine, HeadingAlign, NodeId, NodeKind, SceneBreak,
    Speaker, Stability, VoiceMode,
};
use crate::search::{self, Match, Query};
use crate::versions;
use crate::shots::{self, Inject, Shot, Shots};
use crate::grammar::GrammarChecker;
use crate::spell::SpellChecker;
use eframe::egui::{self, Align, Align2, Color32, FontFamily, FontId, Key, Sense, Stroke, vec2};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_UNDO: usize = 50;

/// Rename state for a section's title in the outline and above its text.
fn outline_rename_id(id: NodeId) -> egui::Id {
    egui::Id::unique(("outline_rename", id))
}

fn title_rename_id(id: NodeId) -> egui::Id {
    egui::Id::unique(("title_rename", id))
}

fn load_splash_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../assets/splash.jpg");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (img.width(), img.height());
    let max_w = 1920u32;
    let max_h = 1080u32;
    let (tw, th) = if w > max_w || h > max_h {
        let scale = (max_w as f32 / w as f32).min(max_h as f32 / h as f32);
        ((w as f32 * scale) as u32, (h as f32 * scale) as u32)
    } else {
        (w, h)
    };
    let resized = if tw != w || th != h {
        image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let color_image = egui::ColorImage::from_rgba_unmultiplied(
        [resized.width() as usize, resized.height() as usize],
        resized.as_raw(),
    );
    Some(ctx.load_texture("splash", color_image, egui::TextureOptions::LINEAR))
}

/// The two main tabs: writing the text, and seeing it as a finished book.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Edit,
    Cards,
    Format,
}

/// The permanent front-matter pages pinned above the outline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Front {
    Cover,
    TitlePage,
    Copyright,
}

impl Front {
    const ALL: [Front; 3] = [Front::Cover, Front::TitlePage, Front::Copyright];

    fn label(self) -> &'static str {
        match self {
            Front::Cover => "Cover",
            Front::TitlePage => "Title page",
            Front::Copyright => "Copyright",
        }
    }
}

/// The two halves of the Audio rail item.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AudioPage {
    Setup,
    Review,
}

/// A section being generated.
struct GenJob {
    section: NodeId,
    done: usize,
    total: usize,
    cancel: Arc<AtomicBool>,
    file: String,
    fingerprint: String,
}

/// Generation waiting for the user to accept the cost.
struct GenConfirm {
    sections: Vec<NodeId>,
    chars: usize,
    unreviewed: usize,
}

/// A section's generated audio, as shown in the Audio view.
enum GenState {
    /// No audio yet; maybe a failed attempt's message.
    None(Option<String>),
    Queued,
    Generating(usize, usize),
    Current(PathBuf),
    /// Audio exists but the text, voices or settings changed since.
    Stale(PathBuf, Option<String>),
}

/// The panel colour pulled `t` of the way toward the text colour: a slightly
/// darker shade in light mode and a lighter one in dark mode.
fn shade(v: &egui::Visuals, t: f32) -> Color32 {
    v.panel_fill.lerp_to_gamma(v.text_color(), t)
}

fn fmt_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(not(target_os = "macos"))]
fn webbrowser_open(dir: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(not(target_os = "windows"))]
    let cmd = "xdg-open";
    std::process::Command::new(cmd).arg(dir).spawn().map(|_| ())
}

/// State of the ElevenLabs connection, as shown in Audio Setup.
#[derive(Clone, PartialEq, Eq)]
enum Connection {
    /// No key, or the key was edited and not checked yet.
    Unchecked,
    Checking,
    Connected(usize),
    Failed(String),
}

/// The icon rail on the left of the Edit tab.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Text,
    Characters,
    World,
    Audio,
    History,
}

impl Side {
    const ALL: [Side; 5] = [Side::Text, Side::Characters, Side::World, Side::Audio, Side::History];

    fn label(self) -> &'static str {
        match self {
            Side::Text => "Text",
            Side::Characters => "Characters",
            Side::World => "Background",
            Side::Audio => "Audio setup",
            Side::History => "History",
        }
    }
}

/// How long the pointer rests on a rail icon before its name appears.
const RAIL_TOOLTIP_SECS: f64 = 3.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImportMode {
    Outline,
    Characters,
    World,
    Combined,
}

#[derive(Clone)]
enum Pending {
    New,
    Open,
    ImportDocument,
    Quit,
    /// Open a saved version as an unsaved copy.
    OpenVersion(Box<Book>, String),
}

enum OutlineAction {
    Filter(Filter),
    SetPov(NodeId, Option<NodeId>),
    Label(NodeId, labels::LabelChange),
    /// Mark a character or Background entry as in a section, or not.
    Appearing(NodeId, NodeId, bool),
    /// Select a section and show it in the Edit tab.
    Open(NodeId),
    SetStatus(NodeId, Option<crate::model::Status>),
    Select(NodeId),
    Toggle(NodeId),
    AddRoot,
    AddChild(NodeId),
    AddAfter(NodeId),
    Up(NodeId),
    Down(NodeId),
    Indent(NodeId),
    Outdent(NodeId),
    SetKind(NodeId, NodeKind),
    Rename(NodeId, String),
    Delete(NodeId),
    Drop(NodeId, NodeId, DropPos),
    Front(Front),
}

struct Row {
    id: NodeId,
    depth: usize,
    title: String,
    synopsis: String,
    has_children: bool,
    collapsed: bool,
    kind: NodeKind,
    /// Chapter number, empty for parts and front/back matter.
    label: String,
    status: Option<crate::model::Status>,
    pov: Option<NodeId>,
    labels: Vec<String>,
    /// Doesn't match the outline filter, so it's drawn faded.
    dim: bool,
}

#[derive(Default)]
struct FindState {
    open: bool,
    replace: bool,
    query: Query,
    with: String,
    current: usize,
    focus: bool,
    status: String,
}

mod focus;
mod goals;
mod sprint;
mod status;
mod outline_filter;
mod labels;
mod cards;
mod notes;
mod bible;
mod checks;
use outline_filter::Filter;
mod import_export;
mod preferences;

/// Book-wide attribution stats and flagged lines, keyed by a hash.
type AttributionCache = (u64, crate::audio::Stats, Vec<(NodeId, String)>);

/// A version being compared: its file, a hash of the current book, the
/// version itself and the section-by-section differences.
type Comparison = (String, u64, Arc<Book>, Arc<Vec<versions::SectionDiff>>);

pub struct App {
    book: Book,
    path: Option<PathBuf>,
    dirty: bool,
    selected: Option<NodeId>,
    /// A front-matter page chosen in the outline; shown instead of `selected`.
    front: Option<Front>,
    tab: Tab,
    audio_page: AudioPage,
    /// Rail icon under the pointer and when the pointer arrived.
    rail_hover: Option<(Side, f64)>,
    format_device: pages::Device,
    format_text: pages::TextSize,
    format_cache: Option<(u64, Arc<pages::Layout>)>,
    format_thumbs: bool,
    /// Page to scroll the Format view to.
    format_jump: Option<usize>,
    /// First page visible in the Format view.
    format_page: usize,
    /// Thumbnails visible last frame, and the page they last followed.
    thumb_range: std::ops::Range<usize>,
    thumb_followed: usize,
    cover_tex: Option<(u64, egui::TextureHandle)>,
    font_size: f32,
    manuscript_format: bool,
    spell: SpellChecker,
    spell_on: bool,
    grammar: GrammarChecker,
    grammar_on: bool,
    /// Grammar rules turned off in Settings or from the right-click menu.
    grammar_off: Vec<String>,
    spell_open: bool,
    /// The Story checks window.
    checks_open: bool,
    checks_cache: Option<(u64, Vec<crate::story_checks::Finding>)>,
    /// Which place each check's Show button goes to next.
    checks_step: HashMap<String, usize>,
    spell_suggestions: Option<(String, Vec<String>)>,
    import_open: bool,
    import_text: String,
    import_mode: ImportMode,
    settings_open: bool,
    /// Contact details for the title page of Word and ODT manuscripts.
    contact: crate::contact::Contact,
    pdf_open: bool,
    pdf_size: crate::pdf::PageSize,
    pdf_chapters_on_right: bool,
    /// Preferences as last saved, to notice when one changes.
    settings_saved: crate::settings::Settings,
    /// Book-wide attribution stats and flagged lines (section, paragraph),
    /// keyed by a hash of everything attribution depends on.
    audio_cache: Option<AttributionCache>,
    /// Position in the flagged-line list reached with Next/Previous.
    audio_flag: Option<usize>,
    /// Paragraph highlighted in the Audio view; scrolled to once when
    /// `audio_scroll` is set.
    audio_focus: Option<String>,
    audio_scroll: bool,
    /// Audio version being written: (section, printed paragraph, draft).
    audio_edit: Option<(NodeId, String, String)>,
    eleven: elevenlabs::Client,
    player: elevenlabs::Player,
    api_key: String,
    key_source: KeySource,
    /// Audio service chosen in Settings; on when a key exists at startup.
    audio_service_on: bool,
    /// The Settings window's topic, search text and content size.
    settings_topic: crate::settings::Topic,
    settings_search: String,
    settings_size: [f32; 2],
    audio_help_open: bool,
    gen_active: Option<GenJob>,
    gen_queue: VecDeque<NodeId>,
    gen_errors: HashMap<NodeId, String>,
    gen_confirm: Option<GenConfirm>,
    /// Folder of the most recent audio export this session.
    last_audio_export: Option<PathBuf>,
    connection: Connection,
    voices: Vec<Voice>,
    /// Voices are fetched automatically once per run when a key exists.
    voices_tried: bool,
    voice_filter: String,
    /// Downloaded preview samples by voice ID.
    previews: HashMap<String, Vec<u8>>,
    /// Voice whose sample is downloading and should play when it arrives.
    preview_wanted: Option<String>,
    playing: Option<String>,
    new_char_name: String,
    /// Character card to scroll to in Audio Setup.
    audio_setup_jump: Option<NodeId>,
    side: Side,
    selected_char: Option<NodeId>,
    selected_world: Option<NodeId>,
    spell_terms: Vec<String>,
    mention_cache: Option<(u64, HashMap<NodeId, Vec<Match>>)>,
    portraits: HashMap<NodeId, (u64, egui::TextureHandle)>,
    find: FindState,
    undo: Vec<Book>,
    scroll_request: Option<NodeId>,
    goto: Option<(NodeId, usize)>,
    last_focus: Option<NodeId>,
    /// Text edit that receives toolbar/native-menu formatting commands.
    fmt_focus: Option<egui::Id>,
    /// Focus mode: only the current section's text, full screen.
    focus: Option<focus::Focus>,
    /// Keeps today's writing-log entry current, when the book keeps a log.
    log: Option<crate::writing_log::Tracker>,
    sprint: Option<sprint::Sprint>,
    /// The end-of-sprint notice, until dismissed.
    sprint_done: Option<sprint::SprintDone>,
    /// The sprint length last chosen, in minutes.
    sprint_minutes: u32,
    /// Which sections the outline shows.
    /// Show the appearances map instead of one character or entry.
    bible_map: bool,
    outline_filter: Filter,
    card_size: cards::CardSize,
    card_color_by: cards::ColorBy,
    pending: Option<Pending>,
    allow_close: bool,
    autosave: autosave::Timer,
    /// Whether the window had focus last frame, to save when it loses it.
    was_focused: bool,
    message: String,
    last_title: String,
    launcher: bool,
    recents: Vec<PathBuf>,
    launcher_error: String,
    splash_texture: Option<egui::TextureHandle>,
    #[cfg(target_os = "macos")]
    native_menu: Option<NativeMenu>,
    /// Screenshot mode for the website (`--screenshots <dir>`).
    shots: Option<Shots>,
    history: History,
}

/// Saved versions of the open book, as shown in the History view.
#[derive(Default)]
struct History {
    /// Book file the list was read for.
    for_path: Option<PathBuf>,
    list: Vec<versions::VersionInfo>,
    /// File name of the version being compared.
    selected: Option<String>,
    /// (version file, hash of the current book, the version, its diff).
    compare: Option<Comparison>,
    new_name: String,
    show_same: bool,
    /// (version file, name being typed).
    renaming: Option<(String, String)>,
    confirm: Option<HistoryConfirm>,
    error: String,
}

#[derive(Clone, PartialEq, Eq)]
enum HistoryConfirm {
    RestoreBook,
    Delete,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shots_dir: Option<PathBuf>) -> Self {
        editor::install_fonts(&cc.egui_ctx);
        crate::theme::apply(&cc.egui_ctx);
        let book = Book::default();
        let selected = book.roots.first().map(|n| n.id);
        let (api_key, key_source) = elevenlabs::load_key();
        let mut app = Self {
            spell: SpellChecker::new(&book.custom_words),
            book,
            path: None,
            dirty: false,
            selected,
            front: None,
            tab: Tab::Edit,
            audio_page: AudioPage::Setup,
            rail_hover: None,
            format_device: pages::Device::default(),
            format_text: pages::TextSize::default(),
            format_cache: None,
            format_thumbs: true,
            format_jump: None,
            format_page: 0,
            thumb_range: 0..0,
            thumb_followed: 0,
            cover_tex: None,
            font_size: 20.0,
            manuscript_format: true,
            spell_on: true,
            grammar: GrammarChecker::new(Some(cc.egui_ctx.clone())),
            grammar_on: true,
            grammar_off: Vec::new(),
            spell_open: false,
            checks_open: false,
            checks_cache: None,
            checks_step: HashMap::new(),
            spell_suggestions: None,
            import_open: false,
            import_text: String::new(),
            import_mode: ImportMode::Combined,
            settings_open: false,
            audio_cache: None,
            audio_flag: None,
            audio_focus: None,
            audio_scroll: false,
            audio_edit: None,
            eleven: elevenlabs::Client::new(cc.egui_ctx.clone()),
            player: elevenlabs::Player::default(),
            api_key,
            key_source,
            audio_service_on: key_source != KeySource::None,
            settings_topic: crate::settings::Topic::default(),
            settings_search: String::new(),
            settings_size: crate::settings::Settings::default().settings_size,
            audio_help_open: false,
            gen_active: None,
            gen_queue: VecDeque::new(),
            gen_errors: HashMap::new(),
            gen_confirm: None,
            last_audio_export: None,
            connection: Connection::Unchecked,
            voices: Vec::new(),
            voices_tried: false,
            voice_filter: String::new(),
            previews: HashMap::new(),
            preview_wanted: None,
            playing: None,
            new_char_name: String::new(),
            audio_setup_jump: None,
            side: Side::Text,
            selected_char: None,
            selected_world: None,
            spell_terms: Vec::new(),
            mention_cache: None,
            portraits: HashMap::new(),
            find: FindState::default(),
            undo: Vec::new(),
            scroll_request: None,
            goto: None,
            last_focus: None,
            fmt_focus: None,
            focus: None,
            log: None,
            sprint: None,
            sprint_done: None,
            sprint_minutes: 25,
            outline_filter: Filter::All,
            bible_map: false,
            card_size: cards::CardSize::default(),
            card_color_by: cards::ColorBy::default(),
            pending: None,
            allow_close: false,
            autosave: autosave::Timer::default(),
            was_focused: true,
            message: String::new(),
            last_title: String::new(),
            launcher: true,
            recents: crate::recents::load(),
            contact: crate::contact::Contact::load(),
            pdf_open: false,
            pdf_size: crate::pdf::PageSize::default(),
            pdf_chapters_on_right: false,
            settings_saved: crate::settings::Settings::default(),
            launcher_error: String::new(),
            splash_texture: load_splash_texture(&cc.egui_ctx),
            #[cfg(target_os = "macos")]
            native_menu: None,
            shots: None,
            history: History::default(),
        };
        if let Some(dir) = shots_dir {
            app.start_shots(&cc.egui_ctx, dir);
        } else {
            app.apply_settings(&cc.egui_ctx, crate::settings::Settings::load());
        }
        app
    }

    // ---------- screenshot mode ----------

    /// Open the sample book with a stand-in ElevenLabs account, in light mode.
    fn start_shots(&mut self, ctx: &egui::Context, dir: PathBuf) {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("Cannot create {}: {e}", dir.display());
            std::process::exit(1);
        }
        let (book, ids) = shots::sample_book();
        let history = shots::sample_history(&book, ids);
        self.load_book(book, None);
        match history {
            Ok((path, version)) => {
                self.path = Some(path);
                self.history.selected = Some(version);
            }
            Err(e) => eprintln!("No sample history: {e}"),
        }
        self.voices = shots::sample_voices();
        self.connection = Connection::Connected(self.voices.len());
        self.api_key = "sample".into();
        self.audio_service_on = true;
        self.voices_tried = true;
        self.font_size = 17.0;
        ctx.set_theme(egui::ThemePreference::Light);
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(1280.0, 820.0)));
        self.shots = Some(Shots::new(dir, ids));
    }

    fn setup_shot(&mut self, shot: Shot, ids: shots::SampleIds) {
        self.tab = Tab::Edit;
        self.side = Side::Text;
        self.front = None;
        self.selected = Some(ids.mills);
        self.spell_open = false;
        self.checks_open = false;
        self.settings_open = false;
        self.focus = None;
        self.message.clear();
        match shot {
            Shot::Edit | Shot::Spellcheck => {}
            Shot::Format => {
                self.tab = Tab::Format;
                self.format_device = pages::Device::Ereader;
                self.format_thumbs = true;
            }
            Shot::FrontMatter => self.front = Some(Front::Copyright),
            Shot::Characters => {
                self.side = Side::Characters;
                self.selected_char = Some(ids.quixote);
            }
            Shot::Background => {
                self.side = Side::World;
                self.selected_world = Some(ids.plain);
            }
            Shot::Audio => {
                self.side = Side::Audio;
                self.audio_page = AudioPage::Review;
            }
            Shot::History => self.side = Side::History,
            Shot::Settings => self.open_settings(crate::settings::Topic::Editor),
            Shot::Focus => self.focus = Some(focus::Focus::for_screenshot()),
        }
    }

    /// One frame of screenshot mode: set up each screen, let it settle,
    /// capture it, then move on; close the window when all are saved.
    fn drive_shots(&mut self, ctx: &egui::Context) {
        let Some(mut sh) = self.shots.take() else { return };
        ctx.request_repaint();
        let finished = sh.capture.as_ref().and_then(|c| c.lock().ok()?.take());
        if let Some(result) = finished {
            match result {
                Ok(path) => {
                    eprintln!("Saved {}", path.display());
                    sh.saved.push(path);
                }
                Err(e) => eprintln!("Screenshot failed: {e}"),
            }
            sh.capture = None;
            sh.step += 1;
            sh.frame = 0;
            ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(shots::SPELL_PROBE)));
            egui::Popup::close_all(ctx);
        }
        match sh.current() {
            None if sh.capture.is_none() => {
                eprintln!("{} screenshots saved in {}", sh.saved.len(), sh.dir.display());
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                self.allow_close = true;
            }
            Some(shot) if sh.capture.is_none() => {
                if sh.frame == 0 {
                    self.setup_shot(shot, sh.ids);
                }
                if shot == Shot::Format && sh.frame == 6
                    && let Some((_, layout)) = &self.format_cache {
                        self.format_jump = layout.pages.iter().position(|p| p.section == Some(sh.ids.mills));
                    }
                if shot == Shot::Spellcheck {
                    if sh.frame == 4 {
                        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(shots::SPELL_PROBE), true));
                    }
                    if sh.frame == 8 {
                        match ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::unique(shots::SPELL_POS))) {
                            Some(pos) => sh.inject = Some(Inject::Press(pos)),
                            None => eprintln!("No misspelled word on screen to right-click"),
                        }
                    }
                }
                if sh.frame >= shots::SETTLE {
                    let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
                    let out = slot.clone();
                    let path = sh.dir.join(format!("{}.png", shot.file()));
                    ctx.request_screenshot(move |img| {
                        let r = shots::save_png(&img, &path).map(|()| path);
                        if let Ok(mut o) = out.lock() {
                            *o = Some(r);
                        }
                    });
                    sh.capture = Some(slot);
                }
                sh.frame += 1;
            }
            _ => {}
        }
        self.shots = Some(sh);
    }

    // ---------- document / file handling ----------

    fn load_book(&mut self, book: Book, path: Option<PathBuf>) {
        self.cancel_generation();
        self.gen_errors.clear();
        self.gen_confirm = None;
        self.spell = SpellChecker::new(&book.custom_words);
        self.spell_terms.clear();
        self.mention_cache = None;
        self.selected_char = book.characters.first().map(|c| c.id);
        self.selected_world = book.world.first().map(|e| e.id);
        self.selected = book.roots.first().map(|n| n.id);
        self.log = book
            .goals
            .log_on
            .then(|| crate::writing_log::Tracker::starting_now(&book));
        // A sprint belongs to the book it started in.
        self.sprint = None;
        self.sprint_done = None;
        self.book = book;
        self.path = path;
        self.dirty = false;
        self.autosave.reset();
        self.undo.clear();
        self.last_focus = None;
        self.fmt_focus = None;
        self.launcher = false;
        self.launcher_error.clear();
        self.front = None;
        self.format_cache = None;
        self.format_page = 0;
        self.cover_tex = None;
        self.history = History::default();
    }

    fn save(&mut self, force_dialog: bool) -> bool {
        // Only here, not on autosave: a paragraph being edited would lose its
        // hand-set speaker if pruned mid-edit...
        for (id, _, _) in self.book.flatten() {
            if let Some(n) = self.book.find_mut(id) {
                n.prune_audio_speakers();
            }
        }
        let path = match (&self.path, force_dialog) {
            (Some(p), false) => p.clone(),
            _ => match rfd::FileDialog::new()
                .add_filter("Novel", &["novel"])
                .set_file_name(format!("{}.novel", self.book.title))
                .save_file()
            {
                Some(p) => p,
                None => return false,
            },
        };
        let saved = self.write_book(path.clone(), false);
        if saved {
            crate::recents::push(&mut self.recents, path);
        }
        saved
    }

    /// Save a book that already has a file, without asking anything. Untitled
    /// books, and books from a newer Wordmill (opened without a path), still
    /// wait for Save.
    fn save_automatically(&mut self) -> bool {
        match self.path.clone() {
            Some(path) if self.shots.is_none() => self.write_book(path, true),
            _ => false,
        }
    }

    /// Save a few seconds after the book changes, and whenever the window
    /// loses focus.
    fn autosave(&mut self, ctx: &egui::Context) {
        let (now, focused) = ctx.input(|i| (i.time, i.viewport().focused.unwrap_or(true)));
        let lost_focus = self.was_focused && !focused;
        self.was_focused = focused;
        let can_save = self.path.is_some() && self.shots.is_none();
        match self.autosave.tick(self.dirty && can_save, now, lost_focus) {
            Ok(true) => {
                if !self.save_automatically() {
                    self.autosave.failed(now);
                }
            }
            Ok(false) => {}
            Err(wait) => ctx.request_repaint_after_secs(wait as f32),
        }
    }

    /// Bring today's writing-log entry up to date, if the book keeps a log.
    fn update_log(&mut self) {
        if !self.book.goals.log_on {
            // Undo can bring back the book from before the log was turned on.
            self.log = None;
        }
        if let Some(t) = &mut self.log {
            t.update(&mut self.book, crate::writing_log::today());
        }
    }

    fn write_book(&mut self, path: PathBuf, automatic: bool) -> bool {
        // Before the first save of the day, keep the file as it was.
        let auto_note = if self.path.as_ref() == Some(&path) {
            match versions::auto_before_save(&path, versions::now()) {
                Ok(Some(_)) => {
                    self.history.for_path = None;
                    " \u{b7} the earlier book is kept in History"
                }
                Ok(None) => "",
                Err(e) => {
                    self.history.error = e;
                    " \u{b7} couldn\u{2019}t keep a version (see History)"
                }
            }
        } else {
            ""
        };
        self.update_log();
        self.book.format_version = crate::model::FORMAT_VERSION;
        match serde_json::to_string_pretty(&self.book)
            .map_err(|e| e.to_string())
            .and_then(|s| autosave::write_atomically(&path, &s).map_err(|e| e.to_string()))
        {
            Ok(()) => {
                self.path = Some(path);
                self.dirty = false;
                let saved = if automatic { "Saved automatically" } else { "Saved" };
                self.message = format!("{saved}{auto_note}");
                true
            }
            Err(e) if automatic => {
                self.message = format!(
                    "Couldn\u{2019}t save automatically: {e}. Your changes are still here; use Save to try again."
                );
                false
            }
            Err(e) => {
                self.message = format!("Save failed: {e}");
                false
            }
        }
    }

    /// Read a book file. A file from a newer Wordmill opens without a path,
    /// so saving asks for a new file instead of overwriting it and dropping
    /// whatever this version doesn't understand.
    fn read_book(&mut self, path: &std::path::Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let (book, newer) = crate::model::parse_book(&text)?;
        self.load_book(book, Some(path.to_path_buf()));
        if newer {
            self.path = None;
            self.message = "This book was saved by a newer version of Wordmill. Some of it may not show here, \
                            and saving will ask for a new file so the original stays intact."
                .into();
        } else {
            self.message = "Opened".into();
        }
        Ok(())
    }

    fn open_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Novel", &["novel"]).pick_file() else {
            return;
        };
        match self.read_book(&path) {
            Ok(()) => crate::recents::push(&mut self.recents, path),
            Err(e) => self.message = format!("Open failed: {e}"),
        }
    }

    fn open_recent(&mut self, path: PathBuf) {
        match self.read_book(&path) {
            Ok(()) => crate::recents::push(&mut self.recents, path),
            Err(e) => {
                self.launcher_error = format!("Could not open {}: {}", path.display(), e);
                crate::recents::remove(&mut self.recents, &path);
            }
        }
    }

    fn request(&mut self, ctx: &egui::Context, action: Pending) {
        if self.dirty {
            self.save_automatically();
        }
        if self.dirty {
            self.pending = Some(action);
        } else {
            self.perform(ctx, action);
        }
    }

    fn perform(&mut self, ctx: &egui::Context, action: Pending) {
        match action {
            Pending::New => self.load_book(Book::default(), None),
            Pending::Open => self.open_dialog(),
            Pending::ImportDocument => self.import_document(),
            Pending::OpenVersion(book, label) => {
                self.load_book(*book, None);
                self.message = format!("Opened a copy of \u{201C}{label}\u{201D}. Save asks where to put it.");
            }
            Pending::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    // ---------- outline operations ----------

    fn snapshot(&mut self) {
        self.undo.push(self.book.clone());
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
    }

    fn undo_outline(&mut self) {
        if let Some(b) = self.undo.pop() {
            self.book = b;
            if self.selected.is_some_and(|s| self.book.find(s).is_none()) {
                self.selected = self.book.roots.first().map(|n| n.id);
            }
            self.dirty = true;
        }
    }

    fn apply(&mut self, a: OutlineAction) {
        match a {
            OutlineAction::Front(f) => self.front = Some(f),
            OutlineAction::Select(id) => {
                self.front = None;
                self.selected = Some(id);
                self.scroll_request = Some(id);
            }
            OutlineAction::Toggle(id) => {
                if let Some(n) = self.book.find_mut(id) {
                    n.collapsed = !n.collapsed;
                }
            }
            OutlineAction::AddRoot => {
                self.snapshot();
                let n = self.book.flatten().len() + 1;
                let new = self.book.add_child(None, &format!("Section {n}"));
                self.select_new(new);
            }
            OutlineAction::AddChild(id) => {
                self.snapshot();
                let new = self.book.add_child(Some(id), "New section");
                self.select_new(new);
            }
            OutlineAction::AddAfter(id) => {
                self.snapshot();
                let new = self.book.add_sibling_after(id, "New section");
                self.select_new(new);
            }
            OutlineAction::Up(id) => self.structural(|b| b.move_up(id)),
            OutlineAction::Down(id) => self.structural(|b| b.move_down(id)),
            OutlineAction::Indent(id) => self.structural(|b| b.indent(id)),
            OutlineAction::Outdent(id) => self.structural(|b| b.outdent(id)),
            OutlineAction::SetKind(id, kind) => self.structural(|b| b.set_kind(id, kind)),
            OutlineAction::SetStatus(id, s) => self.structural(|b| b.set_status(id, s)),
            OutlineAction::Filter(f) => self.outline_filter = f,
            OutlineAction::Open(id) => {
                self.front = None;
                self.selected = Some(id);
                self.scroll_request = Some(id);
                self.side = Side::Text;
                self.tab = Tab::Edit;
            }
            OutlineAction::SetPov(id, p) => self.structural(|b| b.set_pov(id, p)),
            OutlineAction::Appearing(id, who, on) => self.structural(|b| b.set_appearing(id, who, on)),
            OutlineAction::Label(id, change) => self.structural(|b| match change {
                labels::LabelChange::Add(l) => b.add_label(id, &l),
                labels::LabelChange::Remove(l) => b.remove_label(id, &l),
            }),
            OutlineAction::Rename(id, title) => {
                if let Some(n) = self.book.find_mut(id).filter(|n| n.title != title) {
                    n.title = title;
                    self.dirty = true;
                }
            }
            OutlineAction::Delete(id) => {
                let order = self.book.flatten();
                let idx = order.iter().position(|(i, _, _)| *i == id);
                self.snapshot();
                self.book.remove(id);
                self.dirty = true;
                if self.selected.is_some_and(|s| self.book.find(s).is_none()) {
                    let order = self.book.flatten();
                    self.selected = idx
                        .and_then(|i| order.get(i.min(order.len().saturating_sub(1))))
                        .map(|(i, _, _)| *i);
                }
            }
            OutlineAction::Drop(id, target, pos) => self.structural(|b| b.move_to(id, target, pos)),
        }
    }

    fn select_new(&mut self, id: Option<NodeId>) {
        if let Some(id) = id {
            self.selected = Some(id);
            self.scroll_request = Some(id);
            self.dirty = true;
        }
    }

    fn structural(&mut self, f: impl FnOnce(&mut Book) -> bool) {
        self.snapshot();
        if f(&mut self.book) {
            self.dirty = true;
            self.scroll_request = self.selected;
        } else {
            self.undo.pop();
        }
    }

    // ---------- find / replace ----------

    /// Show the text editor in the Edit tab.
    fn show_text(&mut self) {
        self.tab = Tab::Edit;
        self.side = Side::Text;
        self.front = None;
    }

    fn go_audio(&mut self, page: AudioPage) {
        self.tab = Tab::Edit;
        self.side = Side::Audio;
        self.audio_page = page;
    }

    fn goto_match(&mut self, m: &Match) {
        self.show_text();
        self.selected = Some(m.node);
        self.scroll_request = Some(m.node);
        self.goto = Some((m.node, m.range.start));
    }

    fn step_match(&mut self, matches: &[Match], forward: bool) {
        if matches.is_empty() {
            return;
        }
        let n = matches.len();
        self.find.current = if forward {
            (self.find.current + 1) % n
        } else {
            (self.find.current + n - 1) % n
        };
        let m = matches[self.find.current].clone();
        self.goto_match(&m);
    }

    fn find_bar(&mut self, ui: &mut egui::Ui, matches: &[Match]) {
        let mut next = false;
        let mut prev = false;
        let mut replace_one = false;
        let mut replace_all = false;
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label("Find:");
            let r = ui.add(egui::TextEdit::singleline(&mut self.find.query.needle).desired_width(220.0));
            if self.find.focus {
                r.request_focus();
                self.find.focus = false;
            }
            if r.changed() {
                self.find.current = 0;
                self.find.status.clear();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                if ui.input(|i| i.modifiers.shift) {
                    prev = true;
                } else {
                    next = true;
                }
                r.request_focus();
            }
            prev |= ui.button("◀").on_hover_text("Previous (Shift+Enter)").clicked();
            next |= ui.button("▶").on_hover_text("Next (Enter)").clicked();
            ui.checkbox(&mut self.find.query.case_sensitive, "Match case");
            ui.checkbox(&mut self.find.query.whole_word, "Whole word");
            ui.toggle_value(&mut self.find.replace, "Replace");
            let label = if self.find.query.needle.is_empty() {
                String::new()
            } else if matches.is_empty() {
                "No matches".into()
            } else {
                format!("{} of {}", self.find.current.min(matches.len() - 1) + 1, matches.len())
            };
            ui.weak(label);
            if ui.button("✕").clicked() {
                close = true;
            }
        });
        if self.find.replace {
            ui.horizontal(|ui| {
                ui.label("With:");
                ui.add(egui::TextEdit::singleline(&mut self.find.with).desired_width(220.0));
                replace_one = ui.button("Replace").clicked();
                replace_all = ui.button("Replace all").clicked();
                ui.weak(&self.find.status);
            });
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }

        if close {
            self.find.open = false;
        }
        if next {
            self.step_match(matches, true);
        }
        if prev {
            self.step_match(matches, false);
        }
        if replace_one && !matches.is_empty() {
            let i = self.find.current.min(matches.len() - 1);
            self.snapshot();
            search::replace_one(&mut self.book, &matches[i], &self.find.with.clone());
            self.dirty = true;
            self.find.status = "Replaced 1".into();
            // Matches shift after replacement; stay on the same index.
            let new = search::find_all(&self.book, &self.find.query);
            if !new.is_empty() {
                self.find.current = i.min(new.len() - 1);
                let m = new[self.find.current].clone();
                self.goto_match(&m);
            }
        }
        if replace_all && !matches.is_empty() {
            self.snapshot();
            let n = search::replace_all(&mut self.book, &self.find.query, &self.find.with.clone());
            self.dirty = true;
            self.find.status = format!("Replaced {n}");
            self.find.current = 0;
        }
    }

    // ---------- characters ----------

    /// (id, searchable names) for every character and world entry.
    fn tracked_terms(&self) -> Vec<(NodeId, Vec<String>)> {
        self.book
            .characters
            .iter()
            .map(|c| (c.id, c.terms()))
            .chain(self.book.world.iter().map(|e| (e.id, e.terms())))
            .collect()
    }

    fn sync_spell_names(&mut self) {
        let mut terms = Vec::new();
        for (_, names) in self.tracked_terms() {
            for t in names {
                for r in crate::spell::words(&t) {
                    terms.push(t[r].to_string());
                }
            }
        }
        terms.sort();
        terms.dedup();
        if terms != self.spell_terms {
            self.spell.set_extra(terms.clone());
            self.grammar.set_names(terms.clone());
            self.spell_terms = terms;
        }
    }

    fn refresh_mentions(&mut self) {
        let mut h = DefaultHasher::new();
        for (id, _, _) in self.book.flatten() {
            if let Some(n) = self.book.find(id) {
                n.body.hash(&mut h);
            }
        }
        let tracked = self.tracked_terms();
        tracked.hash(&mut h);
        let sig = h.finish();
        if self.mention_cache.as_ref().is_some_and(|(s, _)| *s == sig) {
            return;
        }
        let map = tracked
            .iter()
            .map(|(id, terms)| (*id, search::mentions(&self.book, terms)))
            .collect();
        self.mention_cache = Some((sig, map));
    }

    fn clean_manuscript_spacing(&mut self) {
        self.snapshot();
        let mut changed = 0;
        for (id, _, _) in self.book.flatten() {
            if let Some(n) = self.book.find_mut(id) {
                let cleaned = format::clean_manuscript(&n.body);
                if cleaned != n.body {
                    n.body = cleaned;
                    changed += 1;
                }
            }
        }
        if changed > 0 {
            self.dirty = true;
            self.message = format!("Cleaned spacing in {changed} sections");
        } else {
            self.undo.pop();
            self.message = "Spacing already clean".into();
        }
    }

    fn set_portrait(&mut self, id: NodeId, bytes: &[u8]) {
        match crate::portrait::encode(bytes) {
            Ok(b64) => {
                self.snapshot();
                if let Some(c) = self.book.find_character_mut(id) {
                    c.image = Some(b64);
                    self.dirty = true;
                    self.message = "Portrait updated".into();
                }
            }
            Err(e) => self.message = e,
        }
    }

    fn portrait_texture(&mut self, ctx: &egui::Context, id: NodeId) -> Option<egui::TextureHandle> {
        let Some(b64) = self.book.characters.iter().find(|c| c.id == id).and_then(|c| c.image.as_ref()) else {
            self.portraits.remove(&id);
            return None;
        };
        let mut h = DefaultHasher::new();
        b64.hash(&mut h);
        let sig = h.finish();
        if let Some((s, tex)) = self.portraits.get(&id)
            && *s == sig {
                return Some(tex.clone());
            }
        let img = crate::portrait::decode(b64)?;
        let tex = ctx.load_texture(format!("portrait-{id}"), img, egui::TextureOptions::LINEAR);
        self.portraits.insert(id, (sig, tex.clone()));
        Some(tex)
    }

    fn world_list_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Novel type:");
            let before = self.book.genre.clone();
            egui::ComboBox::from_id_salt("genre")
                .selected_text(self.book.genre.as_str())
                .show_ui(ui, |ui| {
                    for g in crate::templates::GENRES {
                        ui.selectable_value(&mut self.book.genre, g.name.to_string(), g.name);
                    }
                });
            if self.book.genre != before {
                self.dirty = true;
            }
        });
        if ui
            .button("Add starter categories")
            .on_hover_text("Adds an empty entry for each suggested category of this novel type")
            .clicked()
        {
            self.snapshot();
            let n = self.book.add_starter_entries();
            self.message = format!("Added {n} starter entries");
            self.dirty |= n > 0;
            if self.selected_world.is_none() {
                self.selected_world = self.book.world.first().map(|e| e.id);
            }
        }
        if ui.button("+ Entry").on_hover_text("Add an entry in the selected category").clicked() {
            let cat = self
                .selected_world
                .and_then(|id| self.book.world.iter().find(|e| e.id == id))
                .map(|e| e.category.clone())
                .unwrap_or_else(|| "General".into());
            self.snapshot();
            self.selected_world = Some(self.book.add_world_entry(&cat, "New entry"));
            self.bible_map = false;
            self.dirty = true;
        }
        ui.separator();
        if ui
            .selectable_label(self.bible_map, "\u{25a6}  Appearances map")
            .on_hover_text("Where each one appears across the book, section by section")
            .clicked()
        {
            self.bible_map = true;
        }
        if ui
            .button("Check story\u{2026}")
            .on_hover_text("Find names spelled differently and text that disagrees with your facts")
            .clicked()
        {
            self.checks_open = true;
        }
        let counts: HashMap<NodeId, usize> = self
            .mention_cache
            .as_ref()
            .map(|(_, m)| m.iter().map(|(k, v)| (*k, v.len())).collect())
            .unwrap_or_default();
        let mut cats: Vec<String> = Vec::new();
        for e in &self.book.world {
            if !cats.contains(&e.category) {
                cats.push(e.category.clone());
            }
        }
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for cat in &cats {
                let title = if cat.trim().is_empty() { "(no category)" } else { cat.as_str() };
                egui::CollapsingHeader::new(title).id_salt(("world-cat", cat)).default_open(true).show(ui, |ui| {
                    for e in self.book.world.iter().filter(|e| &e.category == cat) {
                        let n = counts.get(&e.id).copied().unwrap_or(0);
                        let name = if e.name.trim().is_empty() { "(unnamed)" } else { e.name.as_str() };
                        if ui
                            .selectable_label(!self.bible_map && self.selected_world == Some(e.id), format!("{name}   \u{b7}   {n}"))
                            .clicked()
                        {
                            clicked = Some(e.id);
                        }
                    }
                });
            }
        });
        if clicked.is_some() {
            self.selected_world = clicked;
            self.bible_map = false;
        }
    }

    fn world_ui(&mut self, ui: &mut egui::Ui, mut fmt: Option<(egui::Id, FormatCmd)>) {
        if self.bible_map {
            self.appearances_map(ui, bible::MapOf::Background);
            return;
        }
        let valid = self.selected_world.filter(|id| self.book.world.iter().any(|e| e.id == *id));
        let Some(id) = valid.or_else(|| self.book.world.first().map(|e| e.id)) else {
            ui.centered_and_justified(|ui| {
                ui.weak(
                    "No background notes yet. Choose a novel type and add starter categories, \
                     add an entry, or use File \u{2192} Import\u{2026}",
                )
            });
            return;
        };
        self.selected_world = Some(id);

        let matches = self
            .mention_cache
            .as_ref()
            .and_then(|(_, m)| m.get(&id))
            .cloned()
            .unwrap_or_default();
        let apps = bible::appearances(&self.book, &matches, id);
        let section_labels = bible::section_labels(&self.book);

        let mut suggestions: Vec<String> = crate::templates::genre(&self.book.genre)
            .categories
            .iter()
            .map(|(c, _)| c.to_string())
            .collect();
        for e in &self.book.world {
            if !e.category.trim().is_empty() && !suggestions.contains(&e.category) {
                suggestions.push(e.category.clone());
            }
        }

        let mut jump: Option<bible::Jump> = None;
        let mut delete = false;
        let mut find_it: Option<String> = None;
        let App { book, dirty, fmt_focus, font_size, .. } = self;
        let Some(e) = book.find_world_mut(id) else { return };

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.push_id(id, |ui| {
                ui.set_max_width(ui.available_width().min(780.0));
                let mut changed = false;
                ui.label(egui::RichText::new("Category").weak().small());
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut e.category).desired_width(ui.available_width() - 90.0));
                    if r.has_focus() {
                        *fmt_focus = None;
                    }
                    changed |= r.changed();
                    ui.menu_button("Pick\u{2026} \u{25be}", |ui| {
                        for s in &suggestions {
                            if ui.button(s).clicked() {
                                e.category = s.clone();
                                changed = true;
                                ui.close();
                            }
                        }
                    });
                });
                for (label, text, hint) in [
                    ("Name", &mut e.name, ""),
                    ("Other names (comma-separated; also counted as mentions)", &mut e.aliases, "e.g. regional names, nicknames"),
                ] {
                    ui.label(egui::RichText::new(label).weak().small());
                    let r = ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY));
                    if r.has_focus() {
                        *fmt_focus = None;
                    }
                    changed |= r.changed();
                }
                ui.add_space(4.0);
                changed |= bible::facts_ui(ui, &mut e.facts);
                let prompt = crate::templates::hint_for(&e.category).unwrap_or("");
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Description").weak().small());
                let description_id = egui::Id::unique(("world-description", id));
                if let Some((_, cmd)) = fmt.take_if(|(target, _)| *target == description_id) {
                    changed |= editor::apply_format(ui, description_id, &mut e.description, cmd);
                }
                let description = editor::styled_multiline(
                    ui,
                    description_id,
                    &mut e.description,
                    *font_size,
                    12,
                    prompt,
                );
                if description.has_focus() {
                    *fmt_focus = Some(description_id);
                }
                changed |= description.changed();

                ui.add_space(4.0);
                ui.label(egui::RichText::new("Notes").weak().small());
                let notes = ui.add(
                    egui::TextEdit::multiline(&mut e.notes)
                        .lock_focus(true)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY),
                );
                if notes.has_focus() {
                    *fmt_focus = None;
                }
                changed |= notes.changed();
                *dirty |= changed;

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Find in text").clicked() {
                        find_it = Some(e.name.clone());
                    }
                    if ui.button("Delete entry").clicked() {
                        delete = true;
                    }
                });
                ui.separator();
                jump = bible::appearances_ui(
                    ui,
                    &apps,
                    &section_labels,
                    "Not in the manuscript yet. Add other names if the text uses them, or mark sections it's in from the row above the text.",
                );
            });
        });

        if let Some(j) = jump {
            self.follow(j);
        }
        if let Some(name) = find_it {
            self.find.query.needle = name;
            self.find.query.case_sensitive = true;
            self.find.query.whole_word = true;
            self.find.current = 0;
            self.find.open = true;
            self.find.focus = true;
            self.show_text();
        }
        if delete {
            self.snapshot();
            self.book.remove_world_entry(id);
            self.selected_world = None;
            self.dirty = true;
        }
    }

    fn character_list_ui(&mut self, ui: &mut egui::Ui) {
        if ui.button("+ Character").clicked() {
            self.snapshot();
            let id = self.book.add_character("New character");
            self.selected_char = Some(id);
            self.bible_map = false;
            self.dirty = true;
        }
        ui.separator();
        if ui
            .selectable_label(self.bible_map, "\u{25a6}  Appearances map")
            .on_hover_text("Where each one appears across the book, section by section")
            .clicked()
        {
            self.bible_map = true;
        }
        if ui
            .button("Check story\u{2026}")
            .on_hover_text("Find names spelled differently and text that disagrees with your facts")
            .clicked()
        {
            self.checks_open = true;
        }
        let counts: HashMap<NodeId, usize> = self
            .mention_cache
            .as_ref()
            .map(|(_, m)| m.iter().map(|(k, v)| (*k, v.len())).collect())
            .unwrap_or_default();
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for c in &self.book.characters {
                let n = counts.get(&c.id).copied().unwrap_or(0);
                let name = if c.name.trim().is_empty() { "(unnamed)" } else { c.name.as_str() };
                let label = format!("{name}   \u{b7}   {n}");
                if ui.selectable_label(!self.bible_map && self.selected_char == Some(c.id), label).clicked() {
                    clicked = Some(c.id);
                }
            }
        });
        if clicked.is_some() {
            self.selected_char = clicked;
            self.bible_map = false;
        }
    }

    fn characters_ui(&mut self, ui: &mut egui::Ui) {
        if self.bible_map {
            self.appearances_map(ui, bible::MapOf::Characters);
            return;
        }
        let valid = self.selected_char.filter(|id| self.book.characters.iter().any(|c| c.id == *id));
        let Some(id) = valid.or_else(|| self.book.characters.first().map(|c| c.id)) else {
            ui.centered_and_justified(|ui| ui.weak("Add a character, or use File \u{2192} Import\u{2026}"));
            return;
        };
        self.selected_char = Some(id);

        let hovering_file = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        let dropped = ui.ctx().input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.first() {
            match file.bytes() {
                Ok(bytes) => self.set_portrait(id, &bytes),
                Err(e) => self.message = format!("Read failed: {e}"),
            }
        }
        let tex = self.portrait_texture(ui.ctx(), id);
        let mut choose_image = false;
        let mut remove_image = false;

        let matches = self
            .mention_cache
            .as_ref()
            .and_then(|(_, m)| m.get(&id))
            .cloned()
            .unwrap_or_default();
        let apps = bible::appearances(&self.book, &matches, id);
        let section_labels = bible::section_labels(&self.book);

        let mut jump: Option<bible::Jump> = None;
        let mut delete = false;
        let mut find_it: Option<String> = None;
        let App { book, dirty, .. } = self;
        let Some(c) = book.find_character_mut(id) else { return };

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.push_id(id, |ui| {
                ui.set_max_width(ui.available_width().min(780.0));
                let mut changed = false;
                ui.horizontal(|ui| {
                    match &tex {
                        Some(t) => {
                            ui.add(egui::Image::new(t).max_size(vec2(220.0, 260.0)).corner_radius(6.0));
                        }
                        None => {
                            let (rect, _) = ui.allocate_exact_size(vec2(160.0, 200.0), Sense::hover());
                            let color = if hovering_file {
                                ui.visuals().selection.stroke.color
                            } else {
                                ui.visuals().weak_text_color()
                            };
                            ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.5, color), egui::StrokeKind::Inside);
                            ui.painter().text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                "Drop a .jpg or .png\nportrait here",
                                FontId::proportional(14.0),
                                color,
                            );
                        }
                    }
                    ui.vertical(|ui| {
                        if ui.button("Choose image\u{2026}").clicked() {
                            choose_image = true;
                        }
                        if tex.is_some() && ui.button("Remove image").clicked() {
                            remove_image = true;
                        }
                        ui.weak("Or drag an image file onto this window.");
                    });
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Name").weak().small());
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut c.name).desired_width(f32::INFINITY))
                    .changed();
                ui.label(egui::RichText::new("Aliases / nicknames (comma-separated; also counted as mentions)").weak().small());
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut c.aliases).desired_width(f32::INFINITY))
                    .changed();
                ui.label(egui::RichText::new("Role").weak().small());
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut c.role).desired_width(f32::INFINITY))
                    .changed();
                ui.add_space(4.0);
                changed |= bible::facts_ui(ui, &mut c.facts);
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Voice direction (audio export, e.g. gravelly, low, slow)").weak().small());
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut c.voice_direction).desired_width(f32::INFINITY))
                    .changed();
                ui.label(egui::RichText::new("ElevenLabs voice ID (full-cast audio export)").weak().small());
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut c.voice_id).desired_width(f32::INFINITY))
                    .changed();
                for (label, text, rows) in [
                    ("Description", &mut c.description, 5),
                    ("Synopsis / arc", &mut c.synopsis, 5),
                    ("Notes", &mut c.notes, 4),
                ] {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(label).weak().small());
                    changed |= ui
                        .add(
                            egui::TextEdit::multiline(text)
                                .lock_focus(true)
                                .desired_rows(rows)
                                .desired_width(f32::INFINITY),
                        )
                        .changed();
                }
                *dirty |= changed;

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Find in text").clicked() {
                        find_it = Some(c.name.clone());
                    }
                    if ui.button("Delete character").clicked() {
                        delete = true;
                    }
                });
                ui.separator();
                jump = bible::appearances_ui(
                    ui,
                    &apps,
                    &section_labels,
                    "Not mentioned yet. Add nicknames under Aliases if the text uses them, or mark sections they're in from the row above the text.",
                );
            });
        });

        if choose_image
            && let Some(p) = rfd::FileDialog::new().add_filter("Image", &["jpg", "jpeg", "png"]).pick_file() {
                match std::fs::read(&p) {
                    Ok(bytes) => self.set_portrait(id, &bytes),
                    Err(e) => self.message = format!("Read failed: {e}"),
                }
            }
        if remove_image {
            self.snapshot();
            if let Some(c) = self.book.find_character_mut(id) {
                c.image = None;
            }
            self.dirty = true;
        }
        if let Some(j) = jump {
            self.follow(j);
        }
        if let Some(name) = find_it {
            self.find.query.needle = name;
            self.find.query.case_sensitive = true;
            self.find.query.whole_word = true;
            self.find.current = 0;
            self.find.open = true;
            self.find.focus = true;
            self.show_text();
        }
        if delete {
            self.snapshot();
            self.book.remove_character(id);
            self.selected_char = None;
            self.dirty = true;
        }
    }

    // ---------- outline panel ----------

    /// The outline rows to show. With a filter, sections that don't match
    /// are still listed, dimmed, so the whole book stays in view and can
    /// still be rearranged.
    fn visible_rows(&self) -> Vec<Row> {
        fn walk(nodes: &[crate::model::Node], depth: usize, nums: &HashMap<NodeId, String>, filter: &Filter, out: &mut Vec<Row>) {
            for n in nodes {
                out.push(Row {
                    id: n.id,
                    depth,
                    title: n.title.clone(),
                    synopsis: n.synopsis.clone(),
                    has_children: !n.children.is_empty(),
                    collapsed: n.collapsed,
                    kind: n.kind(),
                    label: nums.get(&n.id).cloned().unwrap_or_default(),
                    status: n.status,
                    pov: n.pov,
                    labels: n.labels.clone(),
                    dim: !filter.matches(n),
                });
                if !n.collapsed {
                    walk(&n.children, depth + 1, nums, filter, out);
                }
            }
        }
        let nums = self.book.chapter_numbers();
        let mut out = Vec::new();
        walk(&self.book.roots, 0, &nums, &self.outline_filter, &mut out);
        out
    }

    /// The section tree. With `pinned`, the permanent front-matter pages sit
    /// above it; they can be chosen but not moved, dropped onto or deleted.
    fn outline_ui(&self, ui: &mut egui::Ui, pinned: bool) -> Vec<OutlineAction> {
        let mut acts = Vec::new();
        let front = if pinned { self.front } else { None };
        let sel = if front.is_some() { None } else { self.selected };
        ui.horizontal(|ui| {
            if ui.button("+ Section").on_hover_text("Add top-level section").clicked() {
                acts.push(OutlineAction::AddRoot);
            }
            ui.add_enabled_ui(sel.is_some(), |ui| {
                let id = sel.unwrap_or(0);
                if ui.button("+ Sub").on_hover_text("Add sub-section").clicked() {
                    acts.push(OutlineAction::AddChild(id));
                }
            });
            if let Some(f) = self.outline_filter_ui(ui) {
                acts.push(OutlineAction::Filter(f));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(sel.is_some(), |ui| {
                    let id = sel.unwrap_or(0);
                    if ui.button("🗑").on_hover_text("Delete section").clicked() {
                        acts.push(OutlineAction::Delete(id));
                    }
                });
            });
        });
        self.match_note(ui);
        ui.separator();

        let dragged: Option<NodeId> = egui::DragAndDrop::payload::<NodeId>(ui.ctx()).map(|p| *p);
        let released = ui.input(|i| i.pointer.any_released());
        let rows = self.visible_rows();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if pinned {
                for f in Front::ALL {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                    let v = ui.visuals();
                    let on = front == Some(f);
                    if on {
                        ui.painter().rect_filled(rect, 3.0, v.selection.bg_fill);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, 3.0, v.widgets.hovered.weak_bg_fill);
                    }
                    let color = if on { v.selection.stroke.color } else { v.text_color() };
                    let icon = match f {
                        Front::Cover => Icon::Cover,
                        Front::TitlePage => Icon::TitlePage,
                        Front::Copyright => Icon::Copyright,
                    };
                    let icon_rect = egui::Rect::from_center_size(egui::pos2(rect.left() + 13.0, rect.center().y), vec2(15.0, 15.0));
                    icons::paint(ui.painter(), icon_rect, icon, if on { color } else { v.weak_text_color() });
                    ui.painter().text(
                        egui::pos2(rect.left() + 26.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        f.label(),
                        FontId::proportional(14.5),
                        color,
                    );
                    if resp.clicked() {
                        acts.push(OutlineAction::Front(f));
                    }
                    resp.on_hover_text("Part of every book. It can't be moved or deleted, and its words aren't counted.");
                }
                ui.add_space(2.0);
                ui.separator();
            }
            for row in &rows {
                let (rect, resp) = ui.allocate_exact_size(
                    vec2(ui.available_width(), 26.0),
                    Sense::click_and_drag(),
                );
                let is_sel = sel == Some(row.id);
                let visuals = ui.visuals();
                // The row being dragged stays in place, faded, so you can see
                // where it came from.
                let moving = dragged == Some(row.id);
                if moving {
                    ui.painter().rect_stroke(
                        rect.shrink(1.0),
                        3.0,
                        Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.6)),
                        egui::StrokeKind::Inside,
                    );
                } else if is_sel {
                    ui.painter().rect_filled(rect, 3.0, visuals.selection.bg_fill);
                } else if resp.hovered() && dragged.is_none() {
                    ui.painter().rect_filled(rect, 3.0, visuals.widgets.hovered.weak_bg_fill);
                }
                // Grip on the right edge of the hovered row: the usual sign
                // that a row can be picked up and moved.
                if resp.hovered() && dragged.is_none() {
                    let grip = egui::Rect::from_center_size(egui::pos2(rect.right() - 12.0, rect.center().y), vec2(14.0, 20.0));
                    let over = ui.ctx().pointer_hover_pos().is_some_and(|p| grip.contains(p));
                    let c = if over { visuals.text_color() } else { visuals.weak_text_color() };
                    for dx in [-2.5, 2.5] {
                        for dy in [-5.0, 0.0, 5.0] {
                            ui.painter().circle_filled(grip.center() + vec2(dx, dy), 1.4, c);
                        }
                    }
                    ui.ctx().set_cursor_icon(if over { egui::CursorIcon::Grab } else { egui::CursorIcon::Default });
                }
                let text_color = if moving || row.dim {
                    visuals.weak_text_color()
                } else if is_sel {
                    visuals.selection.stroke.color
                } else {
                    visuals.text_color()
                };
                let weak = visuals.weak_text_color();
                let x0 = rect.left() + 4.0 + row.depth as f32 * 16.0;
                let arrow = egui::Rect::from_min_size(egui::pos2(x0, rect.top()), vec2(16.0, rect.height()));
                let p = ui.painter().with_clip_rect(rect);
                if row.has_children {
                    p.text(
                        arrow.center(),
                        Align2::CENTER_CENTER,
                        if row.collapsed { "▶" } else { "▼" },
                        FontId::proportional(10.0),
                        weak,
                    );
                }
                let title = if row.title.trim().is_empty() { "(untitled)" } else { row.title.as_str() };
                let num_w = if row.label.is_empty() {
                    0.0
                } else {
                    p.text(
                        egui::pos2(x0 + 18.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        format!("{}.", row.label),
                        FontId::proportional(12.0),
                        weak,
                    )
                    .width()
                };
                // One sans-serif font throughout; parts stand out by colour
                // and a little extra size rather than a different typeface.
                let (title_font, title_color) = if row.kind == NodeKind::Part {
                    (FontId::proportional(15.0), if is_sel || row.dim { text_color } else { visuals.strong_text_color() })
                } else {
                    (FontId::proportional(14.5), text_color)
                };
                let rename = outline_rename_id(row.id);
                if editor::is_renaming(ui.ctx(), rename) {
                    let field = egui::Rect::from_min_max(
                        egui::pos2(x0 + 18.0 + num_w, rect.top() + 1.0),
                        egui::pos2(rect.right() - 4.0, rect.bottom() - 1.0),
                    );
                    let done = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
                            editor::rename_field(ui, rename, title_font.clone())
                        })
                        .inner;
                    if let editor::Renamed::Done(t) = done {
                        acts.push(OutlineAction::Rename(row.id, t));
                    }
                } else {
                    p.text(
                        egui::pos2(x0 + 22.0 + num_w, rect.center().y),
                        Align2::LEFT_CENTER,
                        title,
                        title_font,
                        title_color,
                    );
                }
                // The status dot sits at the right, clear of the drag grip.
                if let Some(s) = row.status {
                    let x = rect.right() - if resp.hovered() { 28.0 } else { 12.0 };
                    let c = egui::pos2(x, rect.center().y);
                    if row.dim {
                        ui.painter().circle_filled(c, 4.0, status::color(s).gamma_multiply(0.35));
                    } else {
                        status::paint_dot(ui.painter(), c, s);
                    }
                }
                if resp.double_clicked() && !resp.interact_pointer_pos().is_some_and(|pos| arrow.contains(pos)) {
                    editor::start_rename(ui.ctx(), rename, &row.title);
                }

                if resp.clicked() {
                    let on_arrow = resp
                        .interact_pointer_pos()
                        .is_some_and(|pos| arrow.contains(pos));
                    if on_arrow && row.has_children {
                        acts.push(OutlineAction::Toggle(row.id));
                    } else {
                        acts.push(OutlineAction::Select(row.id));
                    }
                }
                if resp.drag_started() {
                    egui::DragAndDrop::set_payload(ui.ctx(), row.id);
                    acts.push(OutlineAction::Select(row.id));
                }
                if let Some(src) = dragged {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if let Some(pos) = ui.ctx().pointer_interact_pos().filter(|p| rect.contains(*p)) {
                        let t = (pos.y - rect.top()) / rect.height();
                        let drop = if t < 0.28 {
                            DropPos::Before
                        } else if t > 0.72 {
                            DropPos::After
                        } else {
                            DropPos::Inside
                        };
                        let accent = ui.visuals().selection.stroke.color;
                        let stroke = Stroke::new(2.0, accent);
                        // The insertion line starts at this row's indent, so
                        // it shows the level the section will land at.
                        let x0 = rect.left() + 4.0 + row.depth as f32 * 16.0;
                        let line = |y: f32| {
                            ui.painter().circle_stroke(egui::pos2(x0 + 3.0, y), 3.0, stroke);
                            ui.painter().hline(x0 + 6.0..=rect.right(), y, stroke);
                        };
                        match drop {
                            _ if src == row.id => {}
                            DropPos::Before => line(rect.top()),
                            DropPos::After => line(rect.bottom()),
                            DropPos::Inside => {
                                ui.painter().rect_filled(rect, 3.0, accent.gamma_multiply(0.12));
                                ui.painter().rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Inside);
                            }
                        }
                        if released && src != row.id {
                            acts.push(OutlineAction::Drop(src, row.id, drop));
                        }
                    }
                }
                let mut hover = String::new();
                if let Some(s) = row.status {
                    hover += &format!("Status: {}\n", s.label());
                }
                if let Some(name) = self.book.pov_name(row.pov) {
                    hover += &format!("POV: {name}\n");
                }
                if !row.labels.is_empty() {
                    hover += &format!("Labels: {}\n", row.labels.join(", "));
                }
                if !hover.is_empty() {
                    hover.push('\n');
                }
                if !row.synopsis.trim().is_empty() {
                    hover += &format!("{}\n\n", row.synopsis.trim());
                }
                hover += "Double-click to rename";
                resp.clone().on_hover_text(hover);
                resp.context_menu(|ui| {
                    if ui.button("Rename").clicked() {
                        acts.push(OutlineAction::Select(row.id));
                        editor::start_rename(ui.ctx(), outline_rename_id(row.id), &row.title);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Add sub-section").clicked() {
                        acts.push(OutlineAction::AddChild(row.id));
                        ui.close();
                    }
                    if ui.button("Add section after").clicked() {
                        acts.push(OutlineAction::AddAfter(row.id));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Move up").clicked() {
                        acts.push(OutlineAction::Up(row.id));
                        ui.close();
                    }
                    if ui.button("Move down").clicked() {
                        acts.push(OutlineAction::Down(row.id));
                        ui.close();
                    }
                    if ui.button("Indent").clicked() {
                        acts.push(OutlineAction::Indent(row.id));
                        ui.close();
                    }
                    if ui.button("Outdent").clicked() {
                        acts.push(OutlineAction::Outdent(row.id));
                        ui.close();
                    }
                    ui.separator();
                    ui.menu_button("Status", |ui| {
                        if let Some(s) = status::status_menu(ui, row.status) {
                            acts.push(OutlineAction::SetStatus(row.id, s));
                        }
                    });
                    ui.menu_button("Point of view", |ui| {
                        if let Some(p) = outline_filter::pov_menu(ui, &outline_filter::pov_choices(&self.book), row.pov) {
                            acts.push(OutlineAction::SetPov(row.id, p));
                        }
                    });
                    ui.menu_button("Labels", |ui| {
                        let salt = egui::Id::unique(("outline_labels", row.id));
                        if let Some(c) = labels::labels_menu(ui, salt, &self.book.labels(), &row.labels) {
                            acts.push(OutlineAction::Label(row.id, c));
                        }
                    });
                    ui.menu_button("Who\u{2019}s here", |ui| {
                        let (people, places) = bible::cast(&self.book);
                        let current = self.book.find(row.id).map(|n| n.appearing.clone()).unwrap_or_default();
                        if let Some((who, on)) = bible::appearing_menu(ui, &people, &places, &current) {
                            acts.push(OutlineAction::Appearing(row.id, who, on));
                        }
                    });
                    ui.menu_button("Section type", |ui| {
                        for (label, kind) in [
                            ("Chapter", NodeKind::Chapter),
                            ("Part (divider, no text)", NodeKind::Part),
                            ("Front/back matter (unnumbered)", NodeKind::Matter),
                        ] {
                            if ui.radio(row.kind == kind, label).clicked() {
                                acts.push(OutlineAction::SetKind(row.id, kind));
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    if ui.button("Delete").clicked() {
                        acts.push(OutlineAction::Delete(row.id));
                        ui.close();
                    }
                });
            }
        });
        // A copy of the dragged row follows the pointer.
        if let (Some(src), Some(pos)) = (dragged, ui.ctx().pointer_hover_pos())
            && let Some(row) = rows.iter().find(|r| r.id == src) {
                let title = if row.title.trim().is_empty() { "(untitled)" } else { row.title.as_str() };
                egui::Area::new(ui.scope_id().with("outline_drag_ghost"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(pos + vec2(12.0, 6.0))
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
                            ui.label(egui::RichText::new(title).size(14.0));
                        });
                    });
            }
        if released && dragged.is_some() {
            egui::DragAndDrop::clear_payload(ui.ctx());
        }
        acts
    }

    // ---------- document area ----------

    /// The selected section: its type, title, synopsis and text. In focus mode
    /// only the text is shown.
    fn document_ui(&mut self, ui: &mut egui::Ui, matches: &[Match], fmt: Option<(egui::Id, FormatCmd)>, focus: bool) {
        let App {
            book,
            spell,
            spell_on,
            grammar,
            grammar_on,
            grammar_off,
            find,
            selected,
            font_size,
            manuscript_format,
            scroll_request,
            goto,
            last_focus,
            fmt_focus,
            dirty,
            ..
        } = self;

        let Some(id) = selected.filter(|s| book.find(*s).is_some()) else {
            ui.centered_and_justified(|ui| ui.weak("Add a section in the outline to start writing."));
            return;
        };

        let current = if find.open {
            matches.get(find.current).map(|m| (m.node, m.range.clone()))
        } else {
            None
        };
        let query = (find.open && !find.query.needle.is_empty()).then_some(&find.query);
        let mut spell_actions = Vec::new();
        let mut env = Env {
            spell: spell_on.then_some(&*spell),
            grammar: grammar_on.then_some(&*grammar),
            spell_actions: &mut spell_actions,
            query,
            current,
            fmt,
            goto: goto.take(),
            font_size: *font_size,
            manuscript: *manuscript_format,
            last_focus,
        };
        let chapter_nums = book.chapter_numbers();
        let povs = outline_filter::pov_choices(book);
        let all_labels = book.labels();
        let (people, places) = bible::cast(book);
        let mut new_selected = None;
        let serif_bold = FontFamily::Name(editor::SERIF_BOLD.into());

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(ui.available_width().min(780.0));
                {
                    let Some(node) = book.find_mut(id) else { return };
                    let top = ui.cursor().top();
                    let kind = node.kind();
                    if !focus {
                        ui.horizontal(|ui| {
                            let label = match kind {
                                NodeKind::Chapter => format!("Chapter {}", chapter_nums.get(&id).map_or("", String::as_str)),
                                NodeKind::Part => "Part divider".to_string(),
                                NodeKind::Matter => "Front/back matter".to_string(),
                            };
                            ui.weak(label);
                            ui.menu_button(egui::RichText::new("change type").small(), |ui| {
                                for (label, k) in [
                                    ("Chapter", NodeKind::Chapter),
                                    ("Part (divider, no text)", NodeKind::Part),
                                    ("Front/back matter (unnumbered)", NodeKind::Matter),
                                ] {
                                    if ui.radio(kind == k, label).clicked() {
                                        node.kind = Some(k);
                                        *dirty = true;
                                        ui.close();
                                    }
                                }
                            });
                            let status_text = match node.status {
                                Some(s) => egui::RichText::new(s.label()).small().color(status::color(s)),
                                None => egui::RichText::new("set status").small(),
                            };
                            ui.menu_button(status_text, |ui| {
                                if let Some(s) = status::status_menu(ui, node.status) {
                                    node.status = s;
                                    *dirty = true;
                                }
                            })
                            .response
                            .on_hover_text("Where this section is: Draft, Revised or Done");
                            let pov_name = node.pov.and_then(|p| povs.iter().find(|(id, _)| *id == p)).map(|(_, n)| n.as_str());
                            let pov_text = match pov_name {
                                Some(n) => egui::RichText::new(format!("POV: {n}")).small(),
                                None => egui::RichText::new("set POV").small(),
                            };
                            ui.menu_button(pov_text, |ui| {
                                if let Some(p) = outline_filter::pov_menu(ui, &povs, node.pov) {
                                    node.pov = p;
                                    *dirty = true;
                                }
                            })
                            .response
                            .on_hover_text("Whose point of view this section is told from");
                            let labels_text = if node.labels.is_empty() {
                                egui::RichText::new("add labels").small()
                            } else {
                                egui::RichText::new(labels::summary(&node.labels)).small()
                            };
                            ui.menu_button(labels_text, |ui| {
                                let salt = egui::Id::unique(("header_labels", id));
                                if let Some(c) = labels::labels_menu(ui, salt, &all_labels, &node.labels) {
                                    *dirty |= labels::apply(node, &all_labels, c);
                                }
                            })
                            .response
                            .on_hover_text("Words of your own for this section, to filter the outline by");
                            let here_text = match bible::appearing_summary(&people, &places, &node.appearing) {
                                Some(s) => egui::RichText::new(s).small(),
                                None => egui::RichText::new("who\u{2019}s here").small(),
                            };
                            ui.menu_button(here_text, |ui| {
                                if let Some((who, on)) = bible::appearing_menu(ui, &people, &places, &node.appearing) {
                                    if on {
                                        node.appearing.push(who);
                                    } else {
                                        node.appearing.retain(|a| *a != who);
                                    }
                                    *dirty = true;
                                }
                            })
                            .response
                            .on_hover_text("Characters and places in this section, even where the text doesn\u{2019}t name them");
                        });
                        let font = FontId::new(env.font_size * 1.9, serif_bold.clone());
                        let rename = title_rename_id(id);
                        if editor::is_renaming(ui.ctx(), rename) {
                            new_selected = Some(id);
                            *fmt_focus = None;
                            if let editor::Renamed::Done(t) = editor::rename_field(ui, rename, font) {
                                *dirty |= t != node.title;
                                node.title = t;
                            }
                        } else {
                            let (text, color) = if node.title.trim().is_empty() {
                                ("Untitled", ui.visuals().weak_text_color())
                            } else {
                                (node.title.as_str(), ui.visuals().text_color())
                            };
                            let t = ui
                                .horizontal(|ui| {
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(text).font(font).color(color))
                                            .sense(egui::Sense::click()),
                                    )
                                })
                                .inner
                                .on_hover_text("Double-click to rename");
                            if t.clicked() {
                                new_selected = Some(id);
                            }
                            if t.double_clicked() {
                                editor::start_rename(ui.ctx(), rename, &node.title);
                            }
                            t.context_menu(|ui| {
                                if ui.button("Rename").clicked() {
                                    editor::start_rename(ui.ctx(), rename, &node.title);
                                    ui.close();
                                }
                            });
                        }

                        {
                            ui.label(egui::RichText::new("Synopsis").weak().small());
                            let s = ui.add(
                                egui::TextEdit::multiline(&mut node.synopsis)
                                    .id(egui::Id::unique(("syn", id)))
                                    .hint_text("What happens in this section?")
                                    .lock_focus(true)
                                    .desired_rows(3)
                                    .desired_width(f32::INFINITY),
                            );
                            if s.has_focus() {
                                new_selected = Some(id);
                                *fmt_focus = None;
                            }
                            *dirty |= s.changed();
                        }
                    }
                    ui.add_space(6.0);
                    if scroll_request.take_if(|r| *r == id).is_some() {
                        let rect = egui::Rect::from_min_size(
                            egui::pos2(ui.max_rect().left(), top),
                            vec2(10.0, 20.0),
                        );
                        ui.scroll_to_rect(rect, Some(Align::TOP));
                    }
                    if kind == NodeKind::Part && node.body.trim().is_empty() {
                        ui.weak("A part only groups the chapters beneath it, so it has no text of its own.");
                    } else {
                        if kind == NodeKind::Part {
                            ui.colored_label(
                                Color32::from_rgb(200, 140, 40),
                                "This part contains text. Move it into a chapter, or change the type.",
                            );
                        }
                        let rows = if focus { 40 } else { 24 };
                        let before = env.last_focus.is_some_and(|f| f == id);
                        *dirty |= editor::body_editor(ui, node, &mut env, rows, fmt_focus);
                        if !before && env.last_focus.is_some_and(|f| f == id) {
                            new_selected = Some(id);
                        }
                    }
                }
            });
        });
        for action in spell_actions {
            match action {
                SpellAction::Ignore(word) => spell.add_word(&word),
                SpellAction::IgnoreGrammar(key) => grammar.ignore(key),
                SpellAction::GrammarRuleOff(rule) => {
                    if !grammar_off.contains(&rule) {
                        grammar_off.push(rule);
                        grammar.set_off_rules(grammar_off);
                    }
                }
                SpellAction::Add(word) => {
                    spell.add_word(&word);
                    if !book.custom_words.contains(&word) {
                        book.custom_words.push(word);
                        *dirty = true;
                    }
                }
            }
        }
        if let Some(s) = new_selected {
            *selected = Some(s);
        }
    }

    // ---------- window layout ----------

    /// The Edit and Format tabs, drawn as real tabs: the chosen one joins the
    /// content below it.
    fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let v = ui.visuals().clone();
        let line = Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color);
        let mut chosen = None;
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let mut x = row.left();
        for (tab, label) in [(Tab::Edit, "Edit"), (Tab::Cards, "Cards"), (Tab::Format, "Format")] {
            let on = self.tab == tab;
            let galley = ui.painter().layout_no_wrap(
                label.to_string(),
                FontId::proportional(13.0),
                if on { v.strong_text_color() } else { v.weak_text_color() },
            );
            let rect = egui::Rect::from_min_size(egui::pos2(x, row.top()), vec2(galley.size().x + 40.0, row.height()));
            let resp = ui.interact(rect, ui.scope_id().with(("tab", label)), Sense::click());
            let radius = egui::CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 };
            if on {
                ui.painter().rect_filled(rect, radius, v.panel_fill);
                ui.painter().rect_stroke(rect, radius, line, egui::StrokeKind::Inside);
                // Open the bottom edge so the tab runs into the page below.
                let gap = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 1.0, rect.bottom() - 1.5),
                    egui::pos2(rect.right() - 1.0, rect.bottom() + 0.5),
                );
                ui.painter().rect_filled(gap, 0.0, v.panel_fill);
            } else if resp.hovered() {
                ui.painter().rect_filled(rect.shrink2(vec2(2.0, 3.0)), 5.0, v.widgets.hovered.weak_bg_fill);
            }
            ui.painter().galley(rect.center() - galley.size() / 2.0, galley, v.text_color());
            if resp.clicked() {
                chosen = Some(tab);
            }
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label));
            if on {
                ui.painter().hline(row.left() - 10.0..=rect.left(), row.bottom() - 0.5, line);
                ui.painter().hline(rect.right()..=row.right() + 10.0, row.bottom() - 0.5, line);
            }
            x = rect.right() + 2.0;
        }
        if let Some(t) = chosen {
            self.tab = t;
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let words = self.book.total_word_count();
            let count = match self.book.goals.percent(words) {
                Some(pct) => format!(
                    "{} words · {} of {}",
                    fmt_thousands(words),
                    if pct == 0 && words > 0 { "under 1%".to_string() } else { format!("{pct}%") },
                    fmt_thousands(self.book.goals.target_words.unwrap_or(0) as usize)
                ),
                None => format!("{} words", fmt_thousands(words)),
            };
            let resp = ui
                .add(egui::Label::new(count).sense(Sense::click()))
                .on_hover_text(
                    "Words in your sections. The cover, title page and copyright page aren't counted. \
                     Click for a length target, a writing log and sprints.",
                );
            if self.sprint.is_some() {
                ui.separator();
            }
            if let Some(s) = self.sprint_status(ui)
                && s.clicked()
            {
                egui::Popup::toggle_id(ui.ctx(), egui::Popup::default_response_id(&resp));
            }
            egui::Popup::from_toggle_button_response(&resp)
                .align(egui::RectAlign::TOP_START)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| self.target_ui(ui));
            ui.label(format!("about {} pages", fmt_thousands(pages::estimated_pages(words))))
                .on_hover_text(format!(
                    "The usual estimate of {} words a page, so it doesn't change with screen size. \
                     The cover, title page and copyright page aren't counted.",
                    pages::WORDS_PER_PAGE
                ));
            if self.front.is_none()
                && let Some(n) = self.selected.and_then(|s| self.book.find(s)) {
                    ui.separator();
                    ui.label(format!("{} in section", fmt_thousands(n.word_count())));
                }
            self.notes_status(ui);
            ui.separator();
            ui.weak(
                self.path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "Unsaved".into()),
            );
            if !self.message.is_empty() {
                ui.separator();
                ui.weak(&self.message);
            }
        });
    }

    /// The book-length target, from clicking the word count. Optional and
    /// off by default; it only ever shows how far the book has come.
    /// Icons for Text, Characters, Background and Audio setup. Each name
    /// appears after the pointer has rested on it for a few seconds.
    fn rail_ui(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        let mut hovered = None;
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for side in Side::ALL {
                let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                let v = ui.visuals();
                let on = self.side == side;
                let accent = v.selection.stroke.color;
                if on {
                    ui.painter().rect_filled(rect, 7.0, accent.gamma_multiply(0.15));
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 7.0, v.widgets.hovered.weak_bg_fill);
                }
                let color = if on { accent } else { v.text_color() };
                let icon = match side {
                    Side::Text => Icon::Text,
                    Side::Characters => Icon::Characters,
                    Side::World => Icon::Background,
                    Side::Audio => Icon::Audio,
                    Side::History => Icon::History,
                };
                icons::paint(ui.painter(), rect.shrink(8.0), icon, color);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, side.label()));
                if resp.clicked() {
                    self.side = side;
                }
                if resp.hovered() {
                    hovered = Some(side);
                    match self.rail_hover {
                        Some((s, since)) if s == side => {
                            let waited = now - since;
                            if waited >= RAIL_TOOLTIP_SECS {
                                resp.show_tooltip_text(side.label());
                            } else {
                                ui.ctx().request_repaint_after_secs((RAIL_TOOLTIP_SECS - waited) as f32);
                            }
                        }
                        _ => {
                            self.rail_hover = Some((side, now));
                            ui.ctx().request_repaint_after_secs(RAIL_TOOLTIP_SECS as f32);
                        }
                    }
                }
            }
        });
        if hovered.is_none() {
            self.rail_hover = None;
        }
    }

    fn format_bar(ui: &mut egui::Ui) -> Option<FormatCmd> {
        let mut fmt = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(2.0);
            for (label, cmd, hover) in [
                (egui::RichText::new("B").strong(), FormatCmd::Bold, "Bold (Cmd/Ctrl+B)"),
                (egui::RichText::new("I").italics(), FormatCmd::Italic, "Italic (Cmd/Ctrl+I)"),
                (egui::RichText::new("U").underline(), FormatCmd::Underline, "Underline (Cmd/Ctrl+U)"),
            ] {
                if ui
                    .add(egui::Button::new(label).min_size(vec2(30.0, 24.0)))
                    .on_hover_text(hover)
                    .clicked()
                {
                    fmt = Some(cmd);
                }
            }
            ui.separator();
            egui::ComboBox::from_id_salt("fmt_heading")
                .selected_text("Heading")
                .width(96.0)
                .show_ui(ui, |ui| {
                    for (label, cmd) in [
                        ("Heading 1", FormatCmd::Heading(1)),
                        ("Heading 2", FormatCmd::Heading(2)),
                        ("Heading 3", FormatCmd::Heading(3)),
                    ] {
                        if ui.selectable_label(false, label).clicked() {
                            fmt = Some(cmd);
                        }
                    }
                });
            egui::ComboBox::from_id_salt("fmt_list")
                .selected_text("List")
                .width(96.0)
                .show_ui(ui, |ui| {
                    for (label, cmd) in [
                        ("\u{2022}  Bulleted list", FormatCmd::UnorderedList),
                        ("1.  Numbered list", FormatCmd::OrderedList),
                    ] {
                        if ui.selectable_label(false, label).clicked() {
                            fmt = Some(cmd);
                        }
                    }
                });
            ui.separator();
            if ui
                .add(egui::Button::new("Note").fill(crate::editor::note_fill(ui.visuals())).min_size(vec2(44.0, 24.0)))
                .on_hover_text(
                    "A note to yourself, in [[double brackets]]. Notes never print or export, \
                     and aren't counted as words. (Cmd/Ctrl+Shift+N)",
                )
                .clicked()
            {
                fmt = Some(FormatCmd::Note);
            }
        });
        fmt
    }

    fn edit_tab(&mut self, ui: &mut egui::Ui, mut fmt: Option<FormatCmd>) {
        let rail = shade(ui.visuals(), 0.025);
        egui::Panel::left("rail")
            .resizable(false)
            .exact_size(48.0)
            .frame(egui::Frame::NONE.fill(rail).inner_margin(egui::Margin::symmetric(0, 8)))
            .show(ui, |ui| self.rail_ui(ui));

        let mut acts = Vec::new();
        egui::Panel::left("outline").default_size(280.0).min_size(200.0).show(ui, |ui| match self.side {
            Side::Text => acts = self.outline_ui(ui, true),
            Side::Characters => self.character_list_ui(ui),
            Side::World => self.world_list_ui(ui),
            Side::Audio => match self.audio_page {
                AudioPage::Setup => {
                    let before = self.selected_char;
                    self.character_list_ui(ui);
                    if self.selected_char != before {
                        self.audio_setup_jump = self.selected_char;
                    }
                }
                AudioPage::Review => acts = self.outline_ui(ui, false),
            },
            Side::History => self.history_list_ui(ui),
        });
        // Return renames the selected section, as in Finder, when nothing is
        // being typed in.
        // The Return that ends a rename mustn't start another.
        let typing = ui.ctx().memory(|m| m.focused().is_some())
            || acts.iter().any(|a| matches!(a, OutlineAction::Rename(..)));
        if self.side == Side::Text
            && self.front.is_none()
            && !typing
            && ui.input(|i| i.key_pressed(Key::Enter))
            && let Some(id) = self.selected
            && let Some(n) = self.book.find(id)
        {
            editor::start_rename(ui.ctx(), outline_rename_id(id), &n.title);
        }
        for a in acts {
            // A new section starts with its name selected for typing, like a new folder.
            let added = matches!(a, OutlineAction::AddRoot | OutlineAction::AddChild(_) | OutlineAction::AddAfter(_));
            self.apply(a);
            if added && let Some(id) = self.selected && let Some(n) = self.book.find(id) {
                editor::start_rename(ui.ctx(), outline_rename_id(id), &n.title);
            }
        }

        let writing = (self.side == Side::Text && self.front.is_none()) || self.side == Side::World;
        if writing {
            let text = self.side == Side::Text;
            let mut enter_focus = false;
            egui::Panel::top("format_bar").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(c) = Self::format_bar(ui) {
                        fmt = Some(c);
                    }
                    if text {
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            enter_focus = ui
                                .button("Focus")
                                .on_hover_text("Write with only this section's text on screen (⇧⌘F)")
                                .clicked();
                        });
                    }
                });
            });
            if enter_focus {
                self.toggle_focus(ui.ctx());
            }
        }

        egui::CentralPanel::default().show(ui, |ui| {
            let matches = if self.find.open && !self.find.query.needle.is_empty() {
                search::find_all(&self.book, &self.find.query)
            } else {
                Vec::new()
            };
            if self.find.open {
                self.find_bar(ui, &matches);
                ui.separator();
            }
            let matches = if self.find.open && !self.find.query.needle.is_empty() {
                search::find_all(&self.book, &self.find.query)
            } else {
                Vec::new()
            };
            if !matches.is_empty() {
                self.find.current = self.find.current.min(matches.len() - 1);
            }
            if self.find.open && self.find.focus {
                self.show_text();
            }
            let fmt = self.fmt_focus.zip(fmt);
            match self.side {
                Side::Text => match self.front {
                    Some(f) => self.front_ui(ui, f),
                    None => self.document_ui(ui, &matches, fmt, false),
                },
                Side::Characters => self.characters_ui(ui),
                Side::World => self.world_ui(ui, fmt),
                Side::Audio => {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.audio_page, AudioPage::Setup, "Setup");
                        ui.selectable_value(&mut self.audio_page, AudioPage::Review, "Review and generate");
                    });
                    ui.separator();
                    match self.audio_page {
                        AudioPage::Setup => self.audio_setup_ui(ui),
                        AudioPage::Review => self.audio_ui(ui),
                    }
                }
                Side::History => self.history_ui(ui),
            }
        });
    }

    // ---------- history (saved versions) ----------

    fn history_dir(&self) -> Option<PathBuf> {
        versions::dir_for(self.path.as_ref()?)
    }

    /// Re-read the version list when the book file changes.
    fn refresh_history(&mut self) {
        if self.history.for_path == self.path {
            return;
        }
        self.history.for_path = self.path.clone();
        self.history.list = self.history_dir().map(|d| versions::list(&d)).unwrap_or_default();
        if !self.history.selected.as_ref().is_some_and(|s| self.history.list.iter().any(|v| &v.file == s)) {
            self.history.selected = None;
        }
        self.history.compare = None;
    }

    fn reload_history(&mut self) {
        self.history.for_path = None;
        self.refresh_history();
    }

    fn selected_version(&self) -> Option<versions::VersionInfo> {
        let s = self.history.selected.as_ref()?;
        self.history.list.iter().find(|v| &v.file == s).cloned()
    }

    /// Save the book as it is now as a named version.
    fn save_version(&mut self, name: &str) -> Option<versions::VersionInfo> {
        let dir = self.history_dir()?;
        match versions::save_named(&dir, &self.book, name) {
            Ok(v) => {
                self.history.error.clear();
                self.reload_history();
                Some(v)
            }
            Err(e) => {
                self.history.error = e;
                None
            }
        }
    }

    /// The list of versions, with a box to save a new one.
    fn history_list_ui(&mut self, ui: &mut egui::Ui) {
        self.refresh_history();
        ui.add_space(4.0);
        if self.history_dir().is_none() {
            ui.weak("Save the book to keep versions of it. They're kept in a folder next to the book file.");
            return;
        }
        ui.label(egui::RichText::new("Save a version").strong());
        let mut save = false;
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.history.new_name)
                .hint_text("Name, e.g. Before cutting Part Two")
                .desired_width(f32::INFINITY),
        );
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            save = true;
        }
        if ui.button("Save version").on_hover_text("Keep the book as it is now, including unsaved changes").clicked() {
            save = true;
        }
        if save {
            let name = std::mem::take(&mut self.history.new_name);
            if let Some(v) = self.save_version(&name) {
                self.message = format!("Saved version \u{201C}{}\u{201D}", v.label());
                self.history.selected = Some(v.file);
            }
        }
        if !self.history.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.history.error);
        }
        ui.separator();
        if self.history.list.is_empty() {
            ui.weak(
                "No versions yet. Wordmill also keeps one automatically: the book as it was before \
                 the first save of each day.",
            );
            return;
        }
        let now_words = self.book.total_word_count();
        let mut pick: Option<String> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for v in &self.history.list {
                let on = self.history.selected.as_ref() == Some(&v.file);
                let fill = if on { ui.visuals().selection.bg_fill.gamma_multiply(0.5) } else { Color32::TRANSPARENT };
                let resp = egui::Frame::new()
                    .fill(fill)
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(v.label()).strong());
                            if v.automatic {
                                ui.label(egui::RichText::new("automatic").small().weak());
                            }
                        });
                        let delta = now_words as i64 - v.words as i64;
                        let since = match delta {
                            0 => "same as now".to_string(),
                            d if d > 0 => format!("{} words added since", fmt_thousands(d as usize)),
                            d => format!("{} words cut since", fmt_thousands((-d) as usize)),
                        };
                        ui.weak(format!("{} \u{b7} {} words \u{b7} {since}", v.when(), fmt_thousands(v.words)));
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    pick = Some(v.file.clone());
                }
                ui.add_space(2.0);
            }
        });
        if let Some(p) = pick {
            if self.history.selected.as_ref() != Some(&p) {
                self.history.confirm = None;
                self.history.renaming = None;
            }
            self.history.selected = Some(p);
        }
    }

    /// Everything a comparison depends on in the current book.
    fn book_hash(&self) -> u64 {
        let mut h = DefaultHasher::new();
        for (id, depth, _) in self.book.flatten() {
            (id, depth).hash(&mut h);
            if let Some(n) = self.book.find(id) {
                (&n.title, &n.synopsis, &n.body).hash(&mut h);
            }
        }
        h.finish()
    }

    /// The selected version and its comparison with the book, recomputed
    /// only when either changes.
    fn history_compare(&mut self, v: &versions::VersionInfo) -> Result<(Arc<Book>, Arc<Vec<versions::SectionDiff>>), String> {
        let hash = self.book_hash();
        if let Some((file, h, old, diffs)) = &self.history.compare
            && *file == v.file
            && *h == hash
        {
            return Ok((old.clone(), diffs.clone()));
        }
        let old = match &self.history.compare {
            Some((file, _, old, _)) if *file == v.file => old.clone(),
            _ => {
                let dir = self.history_dir().ok_or("Save the book first.")?;
                Arc::new(versions::load(&dir, v)?)
            }
        };
        let diffs = Arc::new(versions::compare(&old, &self.book));
        self.history.compare = Some((v.file.clone(), hash, old.clone(), diffs.clone()));
        Ok((old, diffs))
    }

    /// Compare the selected version with the book as it is now.
    fn history_ui(&mut self, ui: &mut egui::Ui) {
        self.refresh_history();
        let Some(v) = self.selected_version() else {
            ui.centered_and_justified(|ui| {
                ui.weak(if self.history_dir().is_none() {
                    "Save the book to keep versions of it."
                } else {
                    "Choose a version to compare it with the book as it is now."
                })
            });
            return;
        };
        let (old, diffs) = match self.history_compare(&v) {
            Ok(x) => x,
            Err(e) => {
                ui.colored_label(ui.visuals().error_fg_color, format!("Couldn't open this version: {e}"));
                return;
            }
        };

        #[derive(Clone)]
        enum Act {
            RestoreBook,
            RestoreSection(NodeId, String),
            OpenCopy,
            Rename(String),
            Delete,
        }
        let mut act: Option<Act> = None;

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading(v.label());
            if v.automatic {
                ui.weak("automatic");
            }
        });
        ui.weak(format!(
            "Saved {} \u{b7} {} words then, {} now",
            v.when(),
            fmt_thousands(v.words),
            fmt_thousands(self.book.total_word_count())
        ));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Restore this version\u{2026}")
                .on_hover_text("Replace the whole book with this version")
                .clicked()
            {
                self.history.confirm = Some(HistoryConfirm::RestoreBook);
            }
            if ui.button("Open as a copy").on_hover_text("Open this version as a new, unsaved book").clicked() {
                act = Some(Act::OpenCopy);
            }
            if ui.button("Rename\u{2026}").clicked() {
                self.history.renaming = Some((v.file.clone(), v.name.clone()));
            }
            if ui.button("Delete\u{2026}").clicked() {
                self.history.confirm = Some(HistoryConfirm::Delete);
            }
        });

        // Inline confirmations and renaming.
        let warn = ui.visuals().warn_fg_color;
        if let Some((file, name)) = &mut self.history.renaming
            && *file == v.file
        {
            let mut done = None;
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(280.0));
                if (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) || ui.button("Rename").clicked() {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
            if let Some(ok) = done {
                if ok {
                    act = Some(Act::Rename(name.clone()));
                }
                self.history.renaming = None;
            }
        }
        if let Some(c) = self.history.confirm.clone() {
            egui::Frame::new().fill(warn.gamma_multiply(0.12)).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (text, yes) = match c {
                    HistoryConfirm::RestoreBook => (
                        "Replace the whole book with this version? The book as it is now is saved as a version \
                         first, and Undo also works.",
                        "Restore",
                    ),
                    HistoryConfirm::Delete => ("Delete this version? This can't be undone.", "Delete"),
                };
                ui.colored_label(warn, text);
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        act = Some(match c {
                            HistoryConfirm::RestoreBook => Act::RestoreBook,
                            HistoryConfirm::Delete => Act::Delete,
                        });
                        self.history.confirm = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.history.confirm = None;
                    }
                });
            });
        }
        ui.separator();

        // Summary.
        let s = versions::summarize(&diffs);
        let mut parts = Vec::new();
        for (n, one, many) in [
            (s.changed, "section changed", "sections changed"),
            (s.added, "added since", "added since"),
            (s.removed, "removed since", "removed since"),
            (s.moved, "moved", "moved"),
        ] {
            if n > 0 {
                parts.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        }
        let same = diffs.iter().filter(|d| !d.differs()).count();
        ui.horizontal_wrapped(|ui| {
            if parts.is_empty() {
                ui.label("The sections are the same as now.");
            } else {
                ui.label(parts.join(", "));
                ui.label(
                    egui::RichText::new(format!("+{}", fmt_thousands(s.words_added))).color(Color32::from_rgb(40, 150, 80)),
                );
                ui.label(
                    egui::RichText::new(format!("\u{2212}{}", fmt_thousands(s.words_removed)))
                        .color(ui.visuals().error_fg_color),
                );
                ui.weak("words since this version");
            }
            if same > 0 {
                ui.checkbox(&mut self.history.show_same, format!("Show unchanged ({same})"));
            }
        });
        ui.add_space(4.0);

        let size = 15.0;
        let text_color = ui.visuals().text_color();
        let weak = ui.visuals().weak_text_color();
        let added_bg = Color32::from_rgb(40, 160, 80).gamma_multiply(0.22);
        let removed_fg = ui.visuals().error_fg_color;
        let show_same = self.history.show_same;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(860.0));
            for d in diffs.iter().filter(|d| show_same || d.differs()) {
                egui::Frame::new()
                    .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                    .corner_radius(6.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(&d.title).strong().size(15.0));
                            let (badge, color) = match d.status {
                                versions::Status::Changed => ("changed", warn),
                                versions::Status::Added => ("added since", Color32::from_rgb(40, 150, 80)),
                                versions::Status::Removed => ("removed since", removed_fg),
                                versions::Status::Same => ("unchanged", weak),
                            };
                            ui.label(egui::RichText::new(badge).small().color(color));
                            if d.moved {
                                ui.label(egui::RichText::new("moved").small().color(warn));
                            }
                            if let Some(t) = &d.old_title {
                                ui.label(egui::RichText::new(format!("was \u{201C}{t}\u{201D}")).small().color(weak));
                            }
                            if d.synopsis_changed {
                                ui.label(egui::RichText::new("synopsis changed").small().color(weak));
                            }
                            if d.words_added + d.words_removed > 0 {
                                ui.label(
                                    egui::RichText::new(format!("+{} \u{2212}{}", d.words_added, d.words_removed))
                                        .small()
                                        .color(weak),
                                );
                            }
                            let can_restore =
                                matches!(d.status, versions::Status::Changed | versions::Status::Removed);
                            if can_restore {
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    let label = if d.status == versions::Status::Removed {
                                        "Put back"
                                    } else {
                                        "Restore this section"
                                    };
                                    if ui
                                        .small_button(label)
                                        .on_hover_text("Bring back this section as it was in the version")
                                        .clicked()
                                    {
                                        act = Some(Act::RestoreSection(d.id, d.title.clone()));
                                    }
                                });
                            }
                        });
                        if d.status == versions::Status::Same {
                            return;
                        }
                        let font = FontId::new(size, FontFamily::Name(editor::SERIF.into()));
                        let paras = versions::paragraphs(&d.text);
                        if paras.is_empty() {
                            ui.weak("No text.");
                        }
                        // Changed paragraphs in full; runs of unchanged ones
                        // folded into a single line.
                        let mut folded = 0;
                        let fold = |ui: &mut egui::Ui, n: &mut usize| {
                            if *n > 0 {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "\u{22EF} {n} unchanged paragraph{}",
                                        if *n == 1 { "" } else { "s" }
                                    ))
                                    .small()
                                    .color(weak),
                                );
                                *n = 0;
                            }
                        };
                        let show_all = d.status != versions::Status::Changed;
                        for (changed, parts) in &paras {
                            if !changed && !show_all {
                                folded += 1;
                                continue;
                            }
                            fold(ui, &mut folded);
                            let mut job = egui::text::LayoutJob::default();
                            job.wrap.max_width = ui.available_width();
                            for (tag, s) in parts {
                                let mut f =
                                    egui::TextFormat { font_id: font.clone(), color: text_color, ..Default::default() };
                                match tag {
                                    similar::ChangeTag::Equal => {}
                                    similar::ChangeTag::Insert => f.background = added_bg,
                                    similar::ChangeTag::Delete => {
                                        f.color = removed_fg;
                                        f.strikethrough = Stroke::new(1.0, removed_fg);
                                    }
                                }
                                job.append(s, 0.0, f);
                            }
                            ui.label(job);
                            ui.add_space(4.0);
                        }
                        fold(ui, &mut folded);
                    });
                ui.add_space(6.0);
            }
        });

        match act {
            Some(Act::RestoreBook) => {
                let before = format!("Before restoring \u{201C}{}\u{201D}", v.label());
                if self.save_version(&before).is_none() {
                    self.message = "Couldn't save the current book as a version, so nothing was restored.".into();
                    return;
                }
                self.snapshot();
                let mut restored = (*old).clone();
                restored.keep_ids_after(&self.book);
                // The log records what happened, so restoring an older book
                // keeps today's log, and the restore itself isn't counted.
                self.update_log();
                restored.goals.log_on = self.book.goals.log_on;
                restored.goals.log = std::mem::take(&mut self.book.goals.log);
                let current = std::mem::replace(&mut self.book, restored);
                if self.log.is_some() {
                    self.log = Some(crate::writing_log::Tracker::starting_now(&self.book));
                }
                // Nor does a running sprint count the restore as writing.
                if let Some(s) = &mut self.sprint {
                    s.rebase(&current, &self.book);
                }
                if self.selected.is_some_and(|s| self.book.find(s).is_none()) {
                    self.selected = self.book.roots.first().map(|n| n.id);
                }
                self.format_cache = None;
                self.mention_cache = None;
                self.audio_cache = None;
                self.dirty = true;
                self.message = format!(
                    "Restored \u{201C}{}\u{201D}. The book as it was is in History as \u{201C}{before}\u{201D}.",
                    v.label()
                );
            }
            Some(Act::RestoreSection(id, title)) => {
                self.snapshot();
                if versions::restore_section(&mut self.book, &old, id) {
                    self.dirty = true;
                    self.format_cache = None;
                    self.message = format!("Restored \u{201C}{title}\u{201D} from \u{201C}{}\u{201D}. Undo puts it back.", v.label());
                } else {
                    self.undo.pop();
                }
            }
            Some(Act::OpenCopy) => {
                let ctx = ui.ctx().clone();
                self.request(&ctx, Pending::OpenVersion(Box::new((*old).clone()), v.label()));
            }
            Some(Act::Rename(name)) => {
                if let Some(dir) = self.history_dir() {
                    match versions::rename(&dir, &v, &name) {
                        Ok(()) => self.reload_history(),
                        Err(e) => self.history.error = e,
                    }
                }
            }
            Some(Act::Delete) => {
                if let Some(dir) = self.history_dir() {
                    match versions::delete(&dir, &v) {
                        Ok(()) => {
                            self.history.selected = None;
                            self.reload_history();
                            self.message = format!("Deleted version \u{201C}{}\u{201D}", v.label());
                        }
                        Err(e) => self.history.error = e,
                    }
                }
            }
            None => {}
        }
    }

    // ---------- front matter ----------

    fn set_cover(&mut self, bytes: &[u8]) {
        match crate::portrait::encode_cover(bytes) {
            Ok(b64) => {
                self.snapshot();
                self.book.front.cover = Some(b64);
                self.dirty = true;
                self.message = "Cover updated".into();
            }
            Err(e) => self.message = e,
        }
    }

    fn cover_texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let Some(b64) = self.book.front.cover.as_ref() else {
            self.cover_tex = None;
            return None;
        };
        let mut h = DefaultHasher::new();
        b64.hash(&mut h);
        let sig = h.finish();
        if let Some((s, tex)) = &self.cover_tex
            && *s == sig {
                return Some(tex.clone());
            }
        let img = crate::portrait::decode(b64)?;
        let tex = ctx.load_texture("cover", img, egui::TextureOptions::LINEAR);
        self.cover_tex = Some((sig, tex.clone()));
        Some(tex)
    }

    fn front_ui(&mut self, ui: &mut egui::Ui, f: Front) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.add_space(8.0);
            ui.heading(f.label());
            ui.add_space(8.0);
            match f {
                Front::Cover => self.cover_ui(ui),
                Front::TitlePage => self.title_page_ui(ui),
                Front::Copyright => self.copyright_ui(ui),
            }
        });
    }

    fn cover_ui(&mut self, ui: &mut egui::Ui) {
        let dropped = ui.ctx().input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.first() {
            match file.bytes() {
                Ok(bytes) => self.set_cover(&bytes),
                Err(e) => self.message = format!("Read failed: {e}"),
            }
        }
        let tex = self.cover_texture(ui.ctx());
        let mut choose = false;
        let mut remove = false;
        ui.horizontal_top(|ui| {
            let size = vec2(200.0, 320.0);
            match &tex {
                Some(t) => {
                    ui.add(egui::Image::new(t).max_size(size).corner_radius(3.0));
                }
                None => {
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    let v = ui.visuals();
                    ui.painter().rect_stroke(
                        rect,
                        6.0,
                        Stroke::new(1.0, v.weak_text_color()),
                        egui::StrokeKind::Inside,
                    );
                    icons::paint(
                        ui.painter(),
                        egui::Rect::from_center_size(rect.center() - vec2(0.0, 18.0), vec2(30.0, 30.0)),
                        Icon::Cover,
                        v.weak_text_color(),
                    );
                    ui.painter().text(
                        rect.center() + vec2(0.0, 16.0),
                        Align2::CENTER_CENTER,
                        "Drop an image here\nor choose a file",
                        FontId::proportional(12.0),
                        v.weak_text_color(),
                    );
                    if resp.clicked() {
                        choose = true;
                    }
                }
            }
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.label("JPG or PNG. Stores recommend 1600 \u{d7} 2560 pixels (a 1 : 1.6 shape).");
                ui.weak("It's the ebook's cover and its first screen in Format.");
                ui.add_space(8.0);
                if ui.button("Choose image\u{2026}").clicked() {
                    choose = true;
                }
                if tex.is_some() && ui.button("Remove cover").clicked() {
                    remove = true;
                }
            });
        });
        if choose
            && let Some(path) = rfd::FileDialog::new().add_filter("Image", &["jpg", "jpeg", "png"]).pick_file() {
                match std::fs::read(&path) {
                    Ok(b) => self.set_cover(&b),
                    Err(e) => self.message = format!("Could not read image: {e}"),
                }
            }
        if remove {
            self.snapshot();
            self.book.front.cover = None;
            self.dirty = true;
        }
    }

    fn title_page_ui(&mut self, ui: &mut egui::Ui) {
        let book = &mut self.book;
        let mut changed = false;
        egui::Grid::new("title_page").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
            for (label, value, hint) in [
                ("Title", &mut book.title, "Your book's title"),
                ("Subtitle", &mut book.front.subtitle, "Optional"),
                ("Author", &mut book.author, "Name as it appears on the cover"),
                ("Publisher", &mut book.front.publisher, "Optional"),
            ] {
                ui.label(label);
                changed |= ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(360.0)).changed();
                ui.end_row();
            }
        });
        ui.add_space(8.0);
        ui.weak("The author's name also fills in the copyright notice.");
        self.dirty |= changed;
    }

    fn copyright_ui(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let before = self.book.front.copyright;
        ui.horizontal(|ui| {
            ui.label("Template");
            egui::ComboBox::from_id_salt("copyright_template")
                .selected_text(before.label())
                .width(240.0)
                .show_ui(ui, |ui| {
                    for t in CopyrightTemplate::ALL {
                        changed |= ui.selectable_value(&mut self.book.front.copyright, t, t.label()).changed();
                    }
                });
        });
        // Switching to custom text starts from the notice you had.
        if before != CopyrightTemplate::Custom
            && self.book.front.copyright == CopyrightTemplate::Custom
            && self.book.front.copyright_custom.trim().is_empty()
        {
            let mut tmp = self.book.clone();
            tmp.front.copyright = before;
            self.book.front.copyright_custom = tmp.copyright_text();
        }
        ui.add_space(8.0);
        let year_hint = crate::model::current_year().to_string();
        let author_hint = if self.book.author.trim().is_empty() { "The author".to_string() } else { self.book.author.clone() };
        let f = &mut self.book.front;
        if f.copyright == CopyrightTemplate::Custom {
            changed |= ui
                .add(egui::TextEdit::multiline(&mut f.copyright_custom).desired_rows(12).desired_width(f32::INFINITY))
                .changed();
        } else {
            egui::Grid::new("copyright_fields").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                for (label, value, hint) in [
                    ("Year", &mut f.copyright_year, year_hint.as_str()),
                    ("Copyright holder", &mut f.copyright_holder, author_hint.as_str()),
                    ("ISBN", &mut f.isbn, "Optional"),
                    ("Edition", &mut f.edition, "First edition"),
                ] {
                    ui.label(label);
                    changed |= ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(300.0)).changed();
                    ui.end_row();
                }
            });
            changed |= ui.checkbox(&mut f.fiction_notice, "Add \u{201c}This is a work of fiction\u{2026}\u{201d}").changed();
            ui.add_space(10.0);
            ui.label(egui::RichText::new("Preview").weak().small());
            let text = self.book.copyright_text();
            egui::Frame::group(ui.style()).inner_margin(12.0).show(ui, |ui| {
                ui.set_max_width(520.0);
                ui.label(text);
            });
        }
        self.dirty |= changed;
    }

    // ---------- Format tab ----------

    fn format_tab(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let key = pages::key(&self.book, self.format_device, self.format_text, ctx.pixels_per_point());
        if self.format_cache.as_ref().is_none_or(|(k, _)| *k != key) {
            let layout = pages::paginate(&ctx, &self.book, self.format_device, self.format_text);
            self.format_cache = Some((key, Arc::new(layout)));
        }
        let layout = self.format_cache.as_ref().unwrap().1.clone();
        let cover = self.cover_texture(&ctx);

        egui::Panel::top("format_toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("format_device")
                    .selected_text(self.format_device.label())
                    .show_ui(ui, |ui| {
                        for d in pages::Device::ALL {
                            ui.selectable_value(&mut self.format_device, d, d.label());
                        }
                    });
                egui::ComboBox::from_id_salt("format_text")
                    .selected_text(self.format_text.label())
                    .show_ui(ui, |ui| {
                        for t in pages::TextSize::ALL {
                            ui.selectable_value(&mut self.format_text, t, t.label());
                        }
                    });
                ui.label(format!(
                    "{} screens on this {}",
                    fmt_thousands(layout.body_pages),
                    self.format_device.label().to_lowercase()
                ))
                .on_hover_text(
                    "Ebooks reflow to each reader's screen and text size, so this count changes with the device. \
                     Chapters always start on a new screen. The cover, title page and copyright aren't counted.",
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::click());
                    let v = ui.visuals();
                    let on = self.format_thumbs;
                    let accent = v.selection.stroke.color;
                    if on {
                        ui.painter().rect_filled(rect, 5.0, accent.gamma_multiply(0.15));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, 5.0, v.widgets.hovered.weak_bg_fill);
                    }
                    let color = if on { accent } else { v.text_color() };
                    icons::paint(ui.painter(), rect.shrink(4.0), Icon::Thumbnails, color);
                    if resp.on_hover_text(if on { "Hide page thumbnails" } else { "Show page thumbnails" }).clicked() {
                        self.format_thumbs = !self.format_thumbs;
                    }
                });
            });
        });

        egui::Panel::left("book_style").resizable(false).exact_size(220.0).show(ui, |ui| self.book_style_ui(ui));

        if self.format_thumbs {
            egui::Panel::right("thumbs")
                .resizable(false)
                .exact_size(132.0)
                .show(ui, |ui| self.thumbs_ui(ui, &layout, cover.as_ref()));
        }

        let canvas = shade(ui.visuals(), 0.08);
        let mut open: Option<(Option<NodeId>, pages::PageKind)> = None;
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(canvas)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let gap = 28.0;
            let row_h = layout.page.y + gap;
            let mut area = egui::ScrollArea::vertical().id_salt("format_pages").auto_shrink(false);
            if let Some(i) = self.format_jump.take() {
                area = area.vertical_scroll_offset(i as f32 * row_h);
            }
            area.show_rows(ui, row_h, layout.pages.len(), |ui, range| {
                self.format_page = range.start;
                for i in range {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                    let rect = egui::Rect::from_center_size(
                        egui::pos2(row.center().x, row.top() + gap / 2.0 + layout.page.y / 2.0),
                        layout.page,
                    );
                    let page = &layout.pages[i];
                    pages::paint_page(ui.painter(), rect, &layout, page, cover.as_ref());
                    let resp = ui.interact(rect, ui.scope_id().with(("page", i)), Sense::click());
                    if resp.on_hover_text("Double-click to edit").double_clicked() {
                        open = Some((page.section, page.kind));
                    }
                }
            });
        });
        if let Some((section, kind)) = open {
            self.show_text();
            match kind {
                pages::PageKind::Cover => self.front = Some(Front::Cover),
                pages::PageKind::Title => self.front = Some(Front::TitlePage),
                pages::PageKind::Copyright => self.front = Some(Front::Copyright),
                pages::PageKind::Body(_) => {
                    if let Some(id) = section {
                        self.selected = Some(id);
                        self.scroll_request = Some(id);
                    }
                }
            }
        }
    }

    fn thumbs_ui(&mut self, ui: &mut egui::Ui, layout: &pages::Layout, cover: Option<&egui::TextureHandle>) {
        let w = 84.0;
        let h = w * layout.page.y / layout.page.x;
        let row_h = h + 30.0;
        let current = self.format_page;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = egui::ScrollArea::vertical().id_salt("format_thumbs").auto_shrink(false);
        // Follow the page view, but only when it moves, so the thumbnails
        // can still be scrolled on their own.
        if current != self.thumb_followed {
            self.thumb_followed = current;
            let r = &self.thumb_range;
            if !(r.start < current && current + 1 < r.end) {
                area = area.vertical_scroll_offset((current as f32 - 1.0).max(0.0) * row_h);
            }
        }
        let shown = area.show_rows(
            ui,
            row_h,
            layout.pages.len(),
            |ui, range| {
                for i in range {
                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let rect = egui::Rect::from_min_size(egui::pos2(row.center().x - w / 2.0, row.top() + 8.0), vec2(w, h));
                    let v = ui.visuals();
                    let page = &layout.pages[i];
                    pages::paint_thumb(ui.painter(), rect, layout, page, cover);
                    let on = i == current;
                    let stroke = if on {
                        Stroke::new(2.0, v.selection.stroke.color)
                    } else {
                        Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color)
                    };
                    ui.painter().rect_stroke(rect, 1.0, stroke, egui::StrokeKind::Outside);
                    let label = match page.kind {
                        pages::PageKind::Cover => "Cover".to_string(),
                        pages::PageKind::Title => "Title page".to_string(),
                        pages::PageKind::Copyright => "Copyright".to_string(),
                        pages::PageKind::Body(n) => n.to_string(),
                    };
                    ui.painter().text(
                        egui::pos2(row.center().x, rect.bottom() + 11.0),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(11.0),
                        if on { v.selection.stroke.color } else { v.weak_text_color() },
                    );
                    if resp.clicked() {
                        self.format_jump = Some(i);
                    }
                }
            },
        );
        let first = (shown.state.clamped_offset().y / row_h).floor().max(0.0) as usize;
        let count = (shown.inner_rect.height() / row_h).ceil() as usize;
        self.thumb_range = first..first + count;
    }

    fn book_style_ui(&mut self, ui: &mut egui::Ui) {
        let before = self.book.style;
        let st = &mut self.book.style;
        ui.add_space(6.0);
        ui.heading("Book style");
        ui.weak("How the published ebook looks.");
        ui.add_space(6.0);
        let combo = |ui: &mut egui::Ui, label: &str, id: &str, current: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
            ui.label(egui::RichText::new(label).small().weak());
            egui::ComboBox::from_id_salt(id).selected_text(current).width(190.0).show_ui(ui, |ui| add(ui));
            ui.add_space(4.0);
        };
        let font_label = |f: BodyFont| match f {
            BodyFont::Serif => "Serif (Crimson Text)",
            BodyFont::Sans => "Sans serif (Noto Sans)",
        };
        combo(ui, "Body font", "style_font", font_label(st.body_font), &mut |ui| {
            for f in [BodyFont::Serif, BodyFont::Sans] {
                ui.selectable_value(&mut st.body_font, f, font_label(f));
            }
        });
        let heading_label = |h: ChapterHeading| match h {
            ChapterHeading::NumberAndTitle => "Number and title",
            ChapterHeading::TitleOnly => "Title only",
            ChapterHeading::NumberOnly => "Number only",
        };
        combo(ui, "Chapter heading", "style_heading", heading_label(st.chapter_heading), &mut |ui| {
            for h in [ChapterHeading::NumberAndTitle, ChapterHeading::TitleOnly, ChapterHeading::NumberOnly] {
                ui.selectable_value(&mut st.chapter_heading, h, heading_label(h));
            }
        });
        let align_label = |a: HeadingAlign| match a {
            HeadingAlign::Center => "Centred",
            HeadingAlign::Left => "Left",
        };
        combo(ui, "Heading alignment", "style_align", align_label(st.heading_align), &mut |ui| {
            for a in [HeadingAlign::Center, HeadingAlign::Left] {
                ui.selectable_value(&mut st.heading_align, a, align_label(a));
            }
        });
        combo(ui, "Scene break", "style_break", st.scene_break.label(), &mut |ui| {
            for b in SceneBreak::ALL {
                ui.selectable_value(&mut st.scene_break, b, b.label());
            }
        });
        let first_label = |f: FirstLine| match f {
            FirstLine::Flush => "Flush left",
            FirstLine::FlushCaps => "Flush left, opening words in capitals",
            FirstLine::Indent => "Indented",
        };
        combo(ui, "First paragraph", "style_first", first_label(st.first_line), &mut |ui| {
            for f in [FirstLine::Flush, FirstLine::FlushCaps, FirstLine::Indent] {
                ui.selectable_value(&mut st.first_line, f, first_label(f));
            }
        });
        ui.checkbox(&mut st.justify, "Justify text");
        if self.book.style != before {
            self.dirty = true;
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("Export EPUB…").clicked() {
                self.export_epub();
            }
            if ui.button("Export PDF…").clicked() {
                self.pdf_open = true;
            }
        });
    }

    // ---------- dialogs ----------

    fn spelling_window(&mut self, ctx: &egui::Context) {
        let mut open = self.spell_open;
        let mut first: Option<(NodeId, std::ops::Range<usize>, String)> = None;
        for (id, _, _) in self.book.flatten() {
            if let Some(n) = self.book.find(id)
                && let Some(r) = self.spell.misspellings(&n.body).into_iter().next() {
                    first = Some((id, r.clone(), n.body[r].to_string()));
                    break;
                }
        }
        if self.spell_suggestions.as_ref().map(|s| &s.0) != first.as_ref().map(|f| &f.2) {
            self.spell_suggestions = first.as_ref().map(|f| (f.2.clone(), self.spell.suggest(&f.2)));
        }
        let mut replace_with: Option<String> = None;
        let mut ignore = false;
        let mut add = false;
        let mut show = false;
        egui::Window::new("Spelling").open(&mut open).collapsible(false).show(ctx, |ui| {
            match &first {
                None => {
                    ui.label("No spelling errors found.");
                }
                Some((id, range, word)) => {
                    let ctx_text = self
                        .book
                        .find(*id)
                        .map(|n| {
                            let a = n.body[..range.start].char_indices().rev().nth(30).map_or(0, |c| c.0);
                            let b = n.body[range.end..]
                                .char_indices()
                                .nth(30)
                                .map_or(n.body.len(), |c| range.end + c.0);
                            n.body[a..b].replace('\n', " ")
                        })
                        .unwrap_or_default();
                    ui.label(egui::RichText::new(word).strong().color(Color32::from_rgb(220, 50, 50)));
                    ui.weak(format!("…{ctx_text}…"));
                    ui.separator();
                    if let Some((_, sugg)) = &self.spell_suggestions {
                        if sugg.is_empty() {
                            ui.weak("No suggestions");
                        }
                        ui.horizontal_wrapped(|ui| {
                            for s in sugg {
                                if ui.button(s).clicked() {
                                    replace_with = Some(s.clone());
                                }
                            }
                        });
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ignore = ui.button("Ignore (session)").clicked();
                        add = ui.button("Add to dictionary").clicked();
                        show = ui.button("Show in text").clicked();
                    });
                }
            }
        });
        self.spell_open = open;
        if let Some((id, range, word)) = first {
            if let Some(w) = replace_with
                && let Some(n) = self.book.find_mut(id) {
                    n.body.replace_range(range.clone(), &w);
                    self.dirty = true;
                }
            if ignore {
                self.spell.add_word(&word);
            }
            if add {
                self.spell.add_word(&word);
                self.book.custom_words.push(word.clone());
                self.dirty = true;
            }
            if show {
                self.goto_match(&Match { node: id, range });
            }
        }
    }

    // ---------- audio setup ----------

    /// One-line ElevenLabs connection status. `short` is for Audio Setup,
    /// where setup instructions live elsewhere.
    fn connection_status(&self, ui: &mut egui::Ui, short: bool) {
        let green = Color32::from_rgb(40, 160, 80);
        let red = ui.visuals().error_fg_color;
        match &self.connection {
            _ if !self.audio_service_on && short => {
                ui.label("No audio service set up. Voices can still be typed in by ID.");
            }
            Connection::Unchecked if self.api_key.trim().is_empty() => {
                ui.label(if short {
                    "ElevenLabs isn't connected yet."
                } else {
                    "Not connected. Get a key from ElevenLabs, paste it above, then Save & check."
                });
            }
            Connection::Unchecked => {
                ui.label("ElevenLabs key not checked yet.");
            }
            Connection::Checking => {
                ui.spinner();
                ui.label("Checking the key and loading voices\u{2026}");
            }
            Connection::Connected(n) => {
                ui.colored_label(green, format!("\u{25CF} ElevenLabs connected \u{b7} {n} voices"));
            }
            Connection::Failed(e) => {
                ui.colored_label(red, format!("\u{2716} {e}"));
            }
        }
    }

    /// The Audio service section of Settings: choose a service and manage
    /// its account.
    fn audio_service_ui(&mut self, ui: &mut egui::Ui) {
        let mut load = false;
        ui.horizontal(|ui| {
            ui.label("Service");
            egui::ComboBox::from_id_salt("audio_service")
                .selected_text(if self.audio_service_on { "ElevenLabs" } else { "None" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.audio_service_on, false, "None");
                    ui.selectable_value(&mut self.audio_service_on, true, "ElevenLabs");
                });
        });
        if !self.audio_service_on {
            ui.weak("Add ElevenLabs to browse and preview voices from your account.");
            if self.key_source == KeySource::Saved {
                ui.weak("Your saved ElevenLabs key is kept. Choose ElevenLabs and click Forget to remove it.");
            }
            return;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("API key");
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.api_key)
                    .password(true)
                    .hint_text("Paste your ElevenLabs API key")
                    .desired_width(320.0),
            );
            if edit.changed() {
                self.connection = Connection::Unchecked;
            }
            let can_save = !self.api_key.trim().is_empty();
            if ui
                .add_enabled(can_save, egui::Button::new("Save & check"))
                .on_hover_text("Store the key on this computer and test it with ElevenLabs")
                .clicked()
            {
                match elevenlabs::save_key(&self.api_key) {
                    Ok(()) => {
                        self.key_source = KeySource::Saved;
                        load = true;
                    }
                    Err(e) => self.connection = Connection::Failed(format!("Could not save the key: {e}")),
                }
            }
            if self.key_source == KeySource::Saved && ui.button("Forget").clicked() {
                self.voices.clear();
                match elevenlabs::save_key("") {
                    Ok(()) => {
                        (self.api_key, self.key_source) = elevenlabs::load_key();
                        self.message = "Saved API key removed".into();
                        self.connection = Connection::Unchecked;
                        load = !self.api_key.is_empty();
                    }
                    Err(e) => self.connection = Connection::Failed(format!("Could not remove the key: {e}")),
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            self.connection_status(ui, false);
            if matches!(self.connection, Connection::Connected(_)) && ui.small_button("Reload voices").clicked() {
                load = true;
            }
        });
        match self.key_source {
            KeySource::Saved => {
                ui.weak(format!(
                    "Saved on this computer in {}, never in your book file.",
                    elevenlabs::key_location()
                ));
            }
            KeySource::Environment => {
                ui.weak(format!(
                    "Using the {} environment variable. Click Save & check to keep using it when \
                     Wordmill is opened from Finder or the Dock.",
                    elevenlabs::KEY_ENV
                ));
            }
            KeySource::None => {}
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .button("Get a key\u{2026}")
                .on_hover_text(elevenlabs::KEYS_URL)
                .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(elevenlabs::KEYS_URL));
            }
            ui.weak("Opens your ElevenLabs API keys page in your browser.");
        });
        egui::CollapsingHeader::new("How to make a key for Wordmill")
            .id_salt("eleven_key_help")
            .default_open(self.api_key.trim().is_empty())
            .show(ui, |ui| {
                ui.label(
                    "Give Wordmill its own restricted key, so it can only do what it needs \
                     and can be turned off without affecting anything else.",
                );
                ui.add_space(4.0);
                for step in [
                    "1. Click Get a key\u{2026}, then Create Key. Name it \u{201C}Wordmill\u{201D}.",
                    "2. Leave Restrict Key switched on. Every endpoint starts at No Access.",
                    "3. Change only the endpoints below. Leave everything else at No Access.",
                ] {
                    ui.label(step);
                }
                ui.add_space(4.0);
                egui::Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
                    egui::Grid::new("eleven_permissions").num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
                        ui.strong("Endpoint");
                        ui.strong("Set to");
                        ui.strong("Used for");
                        ui.end_row();
                        for p in elevenlabs::PERMISSIONS {
                            ui.label(p.endpoint);
                            if p.required {
                                ui.strong(p.level);
                            } else {
                                ui.label(format!("{} (later)", p.level));
                            }
                            ui.label(p.used_for);
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(4.0);
                for step in [
                    "4. Optional: under Usage Limits, set a credit limit to cap what the key can spend, \
                     and choose an Expire After date.",
                    "5. Keep \u{201C}Auto-disable if leaked\u{201D} switched on.",
                    "6. Click Create Key, copy the key (it's only shown once), paste it above and click \
                     Save & check.",
                ] {
                    ui.label(step);
                }
                ui.add_space(2.0);
                ui.weak(
                    "If the check says the key isn't allowed to list voices, edit the key on ElevenLabs \
                     and set Voices to Read.",
                );
            });
        if load {
            self.load_voices();
        }
    }


    /// Apply finished background requests and keep playback state current.
    fn poll_elevenlabs(&mut self) {
        for ev in self.eleven.poll() {
            match ev {
                Event::Voices(Ok(v)) => {
                    self.connection = Connection::Connected(v.len());
                    self.voices = v;
                }
                Event::Voices(Err(e)) => self.connection = Connection::Failed(e),
                Event::Progress { section, done, total } => {
                    if let Some(job) = self.gen_active.as_mut().filter(|j| j.section == section) {
                        job.done = done;
                        job.total = total;
                    }
                }
                Event::Generated { section, result } => {
                    let job = self.gen_active.take().filter(|j| j.section == section);
                    match result {
                        Ok(()) => {
                            if let (Some(job), Some(n)) = (job, self.book.find_mut(section)) {
                                n.audio = Some(crate::model::SectionAudio { file: job.file, fingerprint: job.fingerprint });
                                self.dirty = true;
                            }
                            self.message = "Audio generated".into();
                        }
                        Err(e) => {
                            if e == "Cancelled" {
                                self.gen_queue.clear();
                                self.message = "Generation cancelled".into();
                            } else {
                                // A failure (credits, key) would repeat for the rest.
                                self.gen_queue.clear();
                                self.message = format!("Audio generation failed: {e}");
                                self.gen_errors.insert(section, e);
                            }
                        }
                    }
                    self.start_next_generation();
                }
                Event::Preview { voice_id, result } => match result {
                    Ok(bytes) => {
                        self.previews.insert(voice_id.clone(), bytes);
                        if self.preview_wanted.as_deref() == Some(voice_id.as_str()) {
                            self.play_preview(&voice_id);
                        }
                    }
                    Err(e) => {
                        self.preview_wanted = None;
                        self.message = format!("Preview failed: {e}");
                    }
                },
            }
        }
        if self.playing.is_some() && !self.player.is_playing() {
            self.playing = None;
        }
    }

    fn load_voices(&mut self) {
        if self.api_key.trim().is_empty() {
            self.connection = Connection::Unchecked;
            return;
        }
        self.voices_tried = true;
        self.connection = Connection::Checking;
        self.eleven.load_voices(self.api_key.trim().to_string());
    }

    /// Play a voice's sample, downloading it first if needed. Pressing the
    /// button of the voice that is playing stops it.
    fn toggle_preview(&mut self, voice_id: &str) {
        if self.playing.as_deref() == Some(voice_id) {
            self.player.stop();
            self.playing = None;
            return;
        }
        if self.previews.contains_key(voice_id) {
            self.play_preview(voice_id);
            return;
        }
        let url = self.voices.iter().find(|v| v.voice_id == voice_id).and_then(|v| v.preview_url.clone());
        match url {
            Some(url) => {
                self.preview_wanted = Some(voice_id.to_string());
                self.eleven.fetch_preview(voice_id.to_string(), url);
            }
            None => self.message = "This voice has no preview sample.".into(),
        }
    }

    fn play_preview(&mut self, voice_id: &str) {
        self.preview_wanted = None;
        let Some(bytes) = self.previews.get(voice_id).cloned() else { return };
        match self.player.play(bytes) {
            Ok(()) => self.playing = Some(voice_id.to_string()),
            Err(e) => self.message = format!("Could not play preview: {e}"),
        }
    }

    /// A voice dropdown with search and per-voice preview, plus a preview
    /// button for the chosen voice. Returns (changed, voice to preview).
    fn voice_picker(
        ui: &mut egui::Ui,
        salt: impl std::hash::Hash + std::fmt::Debug,
        voice_id: &mut String,
        voices: &[Voice],
        filter: &mut String,
        playing: Option<&str>,
    ) -> (bool, Option<String>) {
        let mut changed = false;
        let mut preview = None;
        let play_icon = |id: &str| if playing == Some(id) { "\u{25A0}" } else { "\u{25B6}" };
        let current = voices.iter().find(|v| v.voice_id == *voice_id);
        let shown = match (current, voice_id.trim().is_empty()) {
            (Some(v), _) => v.name.clone(),
            (None, true) => "Not set".to_string(),
            (None, false) => format!("ID {}", voice_id.trim()),
        };
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt(("voice_picker", salt))
                .selected_text(shown)
                .width(240.0)
                .height(360.0)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    ui.set_min_width(380.0);
                    if voices.is_empty() {
                        ui.weak("Load voices to pick from your ElevenLabs account, or paste an ID below.");
                    } else {
                        ui.add(egui::TextEdit::singleline(filter).hint_text("Search name, accent, age\u{2026}"));
                        ui.separator();
                        if ui.selectable_label(voice_id.trim().is_empty(), "Not set").clicked() {
                            voice_id.clear();
                            changed = true;
                        }
                        for v in voices.iter().filter(|v| v.matches(filter)) {
                            ui.horizontal(|ui| {
                                let can_play = v.preview_url.is_some();
                                if ui
                                    .add_enabled(can_play, egui::Button::new(play_icon(&v.voice_id)).small())
                                    .on_hover_text("Play sample")
                                    .clicked()
                                {
                                    preview = Some(v.voice_id.clone());
                                }
                                let summary = v.summary();
                                let text = if summary.is_empty() {
                                    egui::RichText::new(&v.name)
                                } else {
                                    egui::RichText::new(format!("{}  \u{b7}  {summary}", v.name))
                                };
                                if ui.selectable_label(*voice_id == v.voice_id, text).clicked() {
                                    *voice_id = v.voice_id.clone();
                                    changed = true;
                                }
                            });
                        }
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("Voice ID").weak().small());
                    changed |= ui.add(egui::TextEdit::singleline(voice_id).desired_width(f32::INFINITY)).changed();
                });
            let can_play = current.is_some_and(|v| v.preview_url.is_some());
            if ui
                .add_enabled(can_play, egui::Button::new(play_icon(voice_id)))
                .on_hover_text("Play this voice's sample")
                .clicked()
            {
                preview = Some(voice_id.clone());
            }
            if let Some(v) = current {
                ui.weak(v.summary());
            }
        });
        (changed, preview)
    }

    fn audio_setup_ui(&mut self, ui: &mut egui::Ui) {
        if self.audio_service_on && !self.voices_tried && self.voices.is_empty() && !self.api_key.trim().is_empty() {
            self.load_voices();
        }
        let mut preview: Option<String> = None;
        let mut dirty = false;
        let mut add = false;
        let jump = self.audio_setup_jump.take();
        let playing = self.playing.clone();
        let section = |ui: &mut egui::Ui, title: &str| {
            ui.add_space(12.0);
            ui.heading(title);
            ui.add_space(4.0);
        };

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(820.0));

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                self.connection_status(ui, true);
                if ui.button("Audio service\u{2026}").on_hover_text("ElevenLabs account and API key, in Settings").clicked() {
                    self.open_settings(crate::settings::Topic::AudioService);
                }
                if ui.button("? Help").on_hover_text("Step-by-step guide to producing the audiobook").clicked() {
                    self.audio_help_open = true;
                }
            });

            section(ui, "Narration");
            let a = &mut self.book.audio;
            let before = a.clone();
            ui.horizontal(|ui| {
                ui.label("Narrator voice");
                let (c, p) = Self::voice_picker(
                    ui,
                    "narrator",
                    &mut a.narrator_voice_id,
                    &self.voices,
                    &mut self.voice_filter,
                    playing.as_deref(),
                );
                dirty |= c;
                preview = preview.take().or(p);
            });
            ui.horizontal(|ui| {
                ui.label("Model");
                ui.add(egui::TextEdit::singleline(&mut a.model_id).desired_width(140.0));
            });
            ui.horizontal(|ui| {
                ui.label("Stability");
                for s in Stability::ALL {
                    ui.selectable_value(&mut a.stability, s, s.label()).on_hover_text(s.help());
                }
            });
            ui.weak(a.stability.help());
            if a.stability == Stability::Robust && a.mode == VoiceMode::Narrator {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "One-narrator mode relies on voice directions; Natural or Creative will follow them better.",
                );
            }
            ui.radio_value(&mut a.mode, VoiceMode::Narrator, "One narrator performs every character")
                .on_hover_text("Each character's voice direction is sent as an audio tag, e.g. [gravelly, low].");
            ui.radio_value(&mut a.mode, VoiceMode::Cast, "Full cast: characters with a voice speak in it")
                .on_hover_text("Characters without a voice are performed by the narrator.");
            dirty |= *a != before;
            let cast_mode = a.mode == VoiceMode::Cast;

            section(ui, "Pronunciation and emphasis");
            ui.weak(
                "Applied to everything spoken automatically, in order. Paragraphs with their own audio \
                 version, and section titles or lead-ins you typed, are read exactly as written.",
            );
            let rules = &mut self.book.audio.rules;
            let mut remove: Option<usize> = None;
            if !rules.is_empty() {
                egui::Grid::new("audio_rules").num_columns(5).spacing([8.0, 4.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new("Find").weak().small());
                    ui.label(egui::RichText::new("Say as").weak().small());
                    ui.label("");
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                    for (i, r) in rules.iter_mut().enumerate() {
                        dirty |= ui
                            .add(egui::TextEdit::singleline(&mut r.find).hint_text("Siobhan").desired_width(180.0))
                            .changed();
                        dirty |= ui
                            .add(egui::TextEdit::singleline(&mut r.say).hint_text("shi-VAWN").desired_width(220.0))
                            .changed();
                        dirty |= ui
                            .checkbox(&mut r.whole_word, "Whole word")
                            .on_hover_text("Only match the whole word, not inside longer words")
                            .changed();
                        dirty |= ui.checkbox(&mut r.case_sensitive, "Match case").changed();
                        if ui.small_button("\u{2716}").on_hover_text("Remove this rule").clicked() {
                            remove = Some(i);
                        }
                        ui.end_row();
                    }
                });
            }
            if let Some(i) = remove {
                rules.remove(i);
                dirty = true;
            }
            if ui
                .button("+ Add rule")
                .on_hover_text("Respell a name, or add emphasis or a tag wherever a phrase appears")
                .clicked()
            {
                rules.push(crate::model::AudioRule::default());
                dirty = true;
            }

            section(ui, "Cast");
            if self.book.characters.is_empty() {
                ui.weak("No characters yet. Add one below, or on the Characters tab.");
            }
            for c in &mut self.book.characters {
                let resp = egui::Frame::group(ui.style()).inner_margin(8.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    dirty |= editor::editable_heading(
                        ui,
                        egui::TextEdit::singleline(&mut c.name)
                            .font(egui::TextStyle::Heading)
                            .hint_text("Name")
                            .desired_width(f32::INFINITY),
                    )
                    .changed();
                    ui.label(egui::RichText::new("Description").weak().small());
                    dirty |= ui
                        .add(
                            egui::TextEdit::multiline(&mut c.description)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY),
                        )
                        .changed();
                    ui.label(egui::RichText::new("Voice direction (how the narrator performs them)").weak().small());
                    dirty |= ui
                        .add(
                            egui::TextEdit::singleline(&mut c.voice_direction)
                                .hint_text("e.g. gravelly, low, slow")
                                .desired_width(f32::INFINITY),
                        )
                        .changed();
                    let voice_label = if cast_mode { "Voice" } else { "Voice (used in full-cast mode)" };
                    ui.label(egui::RichText::new(voice_label).weak().small());
                    let (ch, p) = Self::voice_picker(
                        ui,
                        ("char", c.id),
                        &mut c.voice_id,
                        &self.voices,
                        &mut self.voice_filter,
                        playing.as_deref(),
                    );
                    dirty |= ch;
                    preview = preview.take().or(p);
                });
                if jump == Some(c.id) {
                    resp.response.scroll_to_me(Some(Align::TOP));
                }
                ui.add_space(4.0);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.new_char_name)
                        .hint_text("New character name")
                        .desired_width(240.0),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.button("+ Add character").clicked() || enter {
                    add = true;
                }
            });
            ui.add_space(16.0);
        });

        self.dirty |= dirty;
        if let Some(id) = preview {
            self.toggle_preview(&id);
        }
        if add {
            let name = self.new_char_name.trim().to_string();
            let name = if name.is_empty() { "New character".to_string() } else { name };
            self.snapshot();
            let id = self.book.add_character(&name);
            self.selected_char = Some(id);
            self.audio_setup_jump = Some(id);
            self.new_char_name.clear();
            self.dirty = true;
        }
    }

    // ---------- audio generation ----------

    /// Folder beside the book file where generated audio is saved.
    fn audio_dir(&self) -> Option<PathBuf> {
        let p = self.path.as_ref()?;
        let stem = p.file_stem()?.to_string_lossy().to_string();
        Some(p.parent()?.join(format!("{stem} audio")))
    }

    fn section_state(&self, id: NodeId) -> GenState {
        if let Some(job) = self.gen_active.as_ref().filter(|j| j.section == id) {
            return GenState::Generating(job.done, job.total);
        }
        if self.gen_queue.contains(&id) {
            return GenState::Queued;
        }
        let failed = self.gen_errors.get(&id).cloned();
        let Some(node) = self.book.find(id) else { return GenState::None(failed) };
        let Some(rec) = &node.audio else { return GenState::None(failed) };
        let Some(path) = self.audio_dir().map(|d| d.join(&rec.file)).filter(|p| p.exists()) else {
            return GenState::None(failed);
        };
        let current = audio::section(&self.book, id)
            .map(|s| audio::fingerprint(&audio::requests(&self.book, &s)))
            .is_some_and(|fp| fp == rec.fingerprint);
        if current { GenState::Current(path) } else { GenState::Stale(path, failed) }
    }

    /// Check everything needed to generate, then ask for confirmation with
    /// the cost.
    fn request_generate(&mut self, ids: Vec<NodeId>) {
        if !self.audio_service_on || self.api_key.trim().is_empty() {
            self.message = "Connect ElevenLabs first: Settings \u{2192} Audio service.".into();
            self.open_settings(crate::settings::Topic::AudioService);
            return;
        }
        if self.audio_dir().is_none() {
            self.message = "Save the book first; audio is saved in a folder next to it.".into();
            return;
        }
        let mut sections = Vec::new();
        let mut chars = 0;
        for id in ids {
            let Some(sec) = audio::section(&self.book, id) else { continue };
            let reqs = audio::requests(&self.book, &sec);
            if sec.lines.is_empty() {
                continue;
            }
            if audio::missing_voice(&reqs) {
                self.message = "Choose a narrator voice in Audio Setup before generating.".into();
                self.go_audio(AudioPage::Setup);
                return;
            }
            chars += audio::char_count(&reqs);
            sections.push(id);
        }
        if sections.is_empty() {
            self.message = "Nothing to generate: those sections have no text, or their audio is up to date.".into();
            return;
        }
        self.refresh_audio_cache();
        let unreviewed = self
            .audio_cache
            .as_ref()
            .map_or(0, |(_, _, f)| f.iter().filter(|(id, _)| sections.contains(id)).count());
        self.gen_confirm = Some(GenConfirm { sections, chars, unreviewed });
    }

    fn start_next_generation(&mut self) {
        if self.gen_active.is_some() {
            return;
        }
        let Some(dir) = self.audio_dir() else {
            self.gen_queue.clear();
            return;
        };
        let order: Vec<NodeId> = self.book.flatten().into_iter().map(|(id, _, _)| id).collect();
        while let Some(id) = self.gen_queue.pop_front() {
            let Some(sec) = audio::section(&self.book, id) else { continue };
            let reqs = audio::requests(&self.book, &sec);
            if sec.lines.is_empty() || reqs.is_empty() {
                continue;
            }
            let index = order.iter().position(|o| *o == id).unwrap_or(0);
            let file = audio::audio_file_name(index, &sec.title);
            let cancel = Arc::new(AtomicBool::new(false));
            self.gen_errors.remove(&id);
            self.gen_active = Some(GenJob {
                section: id,
                done: 0,
                total: reqs.len(),
                cancel: cancel.clone(),
                file: file.clone(),
                fingerprint: audio::fingerprint(&reqs),
            });
            self.eleven.generate(self.api_key.trim().to_string(), id, reqs, dir.join(file), cancel);
            return;
        }
    }

    fn cancel_generation(&mut self) {
        self.gen_queue.clear();
        if let Some(job) = &self.gen_active {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Play or stop a section's generated audio.
    fn toggle_section_audio(&mut self, id: NodeId, path: &std::path::Path) {
        let key = format!("section:{id}");
        if self.playing.as_deref() == Some(key.as_str()) {
            self.player.stop();
            self.playing = None;
            return;
        }
        match std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| self.player.play(b)) {
            Ok(()) => self.playing = Some(key),
            Err(e) => self.message = format!("Could not play {}: {e}", path.display()),
        }
    }

    fn reveal(path: &std::path::Path) {
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
        #[cfg(not(target_os = "macos"))]
        if let Some(dir) = path.parent() {
            let _ = webbrowser_open(dir);
        }
    }

    fn generate_confirm_window(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.gen_confirm else { return };
        let mut go = false;
        let mut cancel = false;
        let n = c.sections.len();
        let dir = self.audio_dir().map(|d| d.display().to_string()).unwrap_or_default();
        egui::Modal::new(egui::Id::unique("generate_confirm")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(if n == 1 { "Generate audio for this section?" } else { "Generate audio?" });
            ui.add_space(6.0);
            ui.label(format!(
                "{n} section{} \u{b7} about {} characters. ElevenLabs bills roughly one credit per \
                 character, so this uses about {} credits.",
                if n == 1 { "" } else { "s" },
                fmt_thousands(c.chars),
                fmt_thousands(c.chars)
            ));
            if c.unreviewed > 0 {
                ui.add_space(4.0);
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    if c.unreviewed == 1 {
                        "1 paragraph still needs review (a guessed speaker or an out-of-date audio version). \
                         Check it first to avoid paying twice."
                            .to_string()
                    } else {
                        format!(
                            "{} paragraphs still need review (guessed speakers or out-of-date audio versions). \
                             Check them first to avoid paying twice.",
                            c.unreviewed
                        )
                    },
                );
            }
            ui.add_space(4.0);
            ui.weak(format!("MP3s are saved in {dir}"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Generate").clicked() {
                    go = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if go {
            let c = self.gen_confirm.take().unwrap();
            for id in c.sections {
                if !self.gen_queue.contains(&id) {
                    self.gen_queue.push_back(id);
                }
            }
            self.start_next_generation();
        } else if cancel || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.gen_confirm = None;
        }
    }

    // ---------- audio view ----------

    /// Recompute book-wide attribution only when text, hand-set speakers or
    /// character names change.
    fn refresh_audio_cache(&mut self) {
        let mut h = DefaultHasher::new();
        for (id, _, _) in self.book.flatten() {
            if let Some(n) = self.book.find(id) {
                n.title.hash(&mut h);
                n.body.hash(&mut h);
                n.audio_speakers.hash(&mut h);
                n.audio_edits.hash(&mut h);
            }
        }
        for c in &self.book.characters {
            (c.id, &c.name, &c.aliases).hash(&mut h);
        }
        let sig = h.finish();
        if self.audio_cache.as_ref().is_some_and(|(s, ..)| *s == sig) {
            return;
        }
        let sections = audio::build(&self.book);
        // Paragraphs to review, in reading order: guessed or missing
        // speakers, and audio versions written for an earlier text.
        let mut flagged: Vec<(NodeId, String)> = Vec::new();
        for sec in &sections {
            for l in &sec.lines {
                let Some(paragraph) = l.paragraph() else {
                    continue;
                };
                let guessed =
                    matches!(l, audio::Line::Dialogue { confidence, .. } if confidence.flagged());
                let stale = matches!(
                    sec.edits.get(paragraph),
                    Some(audio::EditState::Stale { .. })
                );
                let dup = flagged
                    .last()
                    .is_some_and(|(id, p)| *id == sec.id && p == paragraph);
                if (guessed || stale) && !dup {
                    flagged.push((sec.id, paragraph.to_string()));
                }
            }
        }
        self.audio_cache = Some((sig, audio::stats(&sections), flagged));
    }

    /// Shell loop that sends every exported request to Text to Dialogue and
    /// saves an MP3 beside it.
    fn generate_command(dir: Option<&std::path::Path>) -> String {
        let dir = dir.map_or("<export folder>".to_string(), |d| d.display().to_string());
        format!(
            "cd \"{dir}\"\n\
             for f in *.json; do\n  \
               curl --fail -sS -X POST https://api.elevenlabs.io/v1/text-to-dialogue \\\n    \
                 -H \"xi-api-key: $ELEVENLABS_API_KEY\" -H \"Content-Type: application/json\" \\\n    \
                 --data @\"$f\" -o \"${{f%.json}}.mp3\" && echo \"$f\"\n\
             done"
        )
    }

    /// Step-by-step audio workflow with live progress for each step.
    fn audio_help_window(&mut self, ctx: &egui::Context) {
        self.refresh_audio_cache();
        let flagged = self.audio_cache.as_ref().map_or(0, |(_, _, f)| f.len());
        let narrator_mode = self.book.audio.mode == VoiceMode::Narrator;
        let total = self.book.characters.len();
        let voiced = self
            .book
            .characters
            .iter()
            .filter(|c| if narrator_mode { !c.voice_direction.trim().is_empty() } else { !c.voice_id.trim().is_empty() })
            .count();
        let connected = matches!(self.connection, Connection::Connected(_));
        let narrator_set = !self.book.audio.narrator_voice_id.trim().is_empty();
        let exported = self.last_audio_export.clone();
        let with_text: Vec<NodeId> = self
            .book
            .flatten()
            .into_iter()
            .map(|(id, _, _)| id)
            .filter(|id| self.book.find(*id).is_some_and(|n| !n.body.trim().is_empty()))
            .collect();
        let generated = with_text.iter().filter(|id| matches!(self.section_state(**id), GenState::Current(_))).count();
        let with_text = with_text.len();

        #[derive(Clone, Copy)]
        enum Go {
            Settings,
            Setup,
            Characters,
            Review,
            Export,
            Copy,
        }
        let go: std::cell::Cell<Option<Go>> = std::cell::Cell::new(None);
        let green = Color32::from_rgb(40, 160, 80);
        let mut open = self.audio_help_open;

        egui::Window::new("Setting up audio")
            .open(&mut open)
            .collapsible(false)
            .default_width(620.0)
            .vscroll(true)
            .max_height(680.0)
            .show(ctx, |ui| {
                ui.label(
                    "Wordmill turns your book into a script for ElevenLabs. Work through these steps in order; \
                     each one shows its progress.",
                );
                ui.add_space(8.0);
                let step = |ui: &mut egui::Ui, n: usize, title: &str, done: Option<bool>, body: &dyn Fn(&mut egui::Ui)| {
                    ui.horizontal(|ui| {
                        let (mark, color) = match done {
                            Some(true) => ("\u{2714}", green),
                            Some(false) => ("\u{25CB}", ui.visuals().weak_text_color()),
                            None => ("\u{2022}", ui.visuals().weak_text_color()),
                        };
                        ui.colored_label(color, egui::RichText::new(mark).strong());
                        ui.strong(format!("{n}. {title}"));
                    });
                    ui.indent(("help_step", n), |ui| body(ui));
                    ui.add_space(8.0);
                };

                step(ui, 1, "Connect ElevenLabs", Some(connected), &|ui| {
                    ui.label(
                        "In Settings \u{2192} Audio service, choose ElevenLabs, create a restricted key \
                         (Voices: Read and Text to Speech: Access) and click Save & check.",
                    );
                    ui.weak("Optional: without it you can still paste voice IDs by hand.");
                    if ui.button("Open Audio service settings").clicked() {
                        go.set(Some(Go::Settings));
                    }
                });

                step(ui, 2, "Choose the narration", Some(narrator_set), &|ui| {
                    ui.label(
                        "In Audio Setup \u{2192} Narration, pick the narrator voice (\u{25B6} plays a sample), \
                         One narrator or Full cast, and Stability. Natural or Creative follow voice directions best.",
                    );
                    if ui.button("Open Audio Setup").clicked() {
                        go.set(Some(Go::Setup));
                    }
                });

                let what = if narrator_mode { "a voice direction" } else { "a voice" };
                step(ui, 3, "Give each character a voice", Some(total > 0 && voiced == total), &|ui| {
                    ui.label(format!("{voiced} of {total} characters have {what}."));
                    ui.label(if narrator_mode {
                        "One narrator: write a short direction per character, e.g. \u{201C}gravelly, low, slow\u{201D}. \
                         It's sent as an audio tag such as [gravelly, low, slow]."
                    } else {
                        "Full cast: pick a voice per character. Anyone without one is read by the narrator, \
                         using their voice direction."
                    });
                    ui.label(
                        "Add every name a character is called by (\u{201C}the captain\u{201D}, nicknames) as aliases \
                         on the Characters tab, so their lines are found.",
                    );
                    ui.horizontal(|ui| {
                        if ui.button("Open Audio Setup").clicked() {
                            go.set(Some(Go::Setup));
                        }
                        if ui.button("Open Characters").clicked() {
                            go.set(Some(Go::Characters));
                        }
                    });
                });

                step(ui, 4, "Check who says each line", Some(flagged == 0), &|ui| {
                    if flagged == 0 {
                        ui.label("Every dialogue line has a speaker.");
                    } else {
                        ui.label(format!("{flagged} paragraph{} still to review.", if flagged == 1 { "" } else { "s" }));
                    }
                    ui.label(
                        "In Editor \u{2192} Audio, click Next \u{25B6} to step through guessed lines. \
                         Click \u{2714} Confirm when the guess is right, or pick the speaker from the dropdown.",
                    );
                    if ui.button("Open the Audio review").clicked() {
                        go.set(Some(Go::Review));
                    }
                });

                step(ui, 5, "Export the script (optional)", None, &|ui| {
                    ui.label(
                        "Writes script.txt, a readable version to check or share, and the raw Text to Dialogue \
                         request files. Not needed to generate audio in Wordmill.",
                    );
                    if let Some(d) = &exported {
                        ui.weak(format!("Last exported to {}", d.display()));
                    }
                    if ui.button("Export\u{2026}").clicked() {
                        go.set(Some(Go::Export));
                    }
                });

                step(ui, 6, "Generate the audio", Some(generated > 0 && generated == with_text), &|ui| {
                    ui.label(format!("{generated} of {with_text} sections have up-to-date audio."));
                    ui.label(
                        "In Editor \u{2192} Audio, click Generate audio on a section, or Generate all\u{2026} for \
                         every section that has none or is out of date. You'll see the cost before anything is \
                         sent. MP3s are saved in a folder next to your book; play them with \u{25B6} Play.",
                    );
                    ui.label(
                        "Changing a section's text, speakers, voices or stability marks its audio out of date, \
                         so you know what to regenerate.",
                    );
                    if ui.button("Open the Audio review").clicked() {
                        go.set(Some(Go::Review));
                    }
                    egui::CollapsingHeader::new("Prefer Terminal?").id_salt("help_terminal").show(ui, |ui| {
                        ui.label("After Export, this sends every JSON file to ElevenLabs and saves an MP3 beside it.");
                        let cmd = Self::generate_command(exported.as_deref());
                        egui::Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(&cmd).monospace().small()).wrap());
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Copy command").clicked() {
                                go.set(Some(Go::Copy));
                            }
                            ui.weak("First run: export ELEVENLABS_API_KEY=your-key");
                        });
                    });
                });
            });

        self.audio_help_open = open;
        match go.get() {
            Some(Go::Settings) => {
                self.open_settings(crate::settings::Topic::AudioService);
            }
            Some(Go::Setup) => self.go_audio(AudioPage::Setup),
            Some(Go::Characters) => {
                self.tab = Tab::Edit;
                self.side = Side::Characters;
            }
            Some(Go::Review) => {
                self.go_audio(AudioPage::Review);
            }
            Some(Go::Export) => self.export_audio(),
            Some(Go::Copy) => {
                ctx.copy_text(Self::generate_command(self.last_audio_export.as_deref()));
                self.message = "Command copied".into();
            }
            None => {}
        }
    }

    /// Replace the audio version of paragraph `key` in section `id`
    /// (including a stale one re-attached to it); `None` or blank removes it.
    fn set_audio_edit(&mut self, id: NodeId, key: &str, spoken: Option<String>) {
        let Some(n) = self.book.find_mut(id) else {
            return;
        };
        let (map, _) = audio::resolve_edits(&crate::format::strip_notes(&n.body), &n.audio_edits);
        let was = match map.get(key) {
            Some(audio::EditState::Stale { was, .. }) => Some(was.clone()),
            _ => None,
        };
        n.audio_edits
            .retain(|e| e.printed != key && Some(&e.printed) != was.as_ref());
        if let Some(s) = spoken
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            n.audio_edits.push(crate::model::AudioEdit {
                printed: key.to_string(),
                spoken: s,
            });
        }
        self.dirty = true;
    }

    fn export_audio(&mut self) {
        let Some(dir) = rfd::FileDialog::new().set_title("Folder for the audio script").pick_folder() else {
            return;
        };
        self.message = match audio::export(&self.book, &dir) {
            Ok((s, files)) => {
                self.last_audio_export = Some(dir.clone());
                format!(
                "Exported audio script: {files} request files; {} of {} dialogue lines need review",
                    s.guessed + s.unknown,
                    s.dialogue
                )
            }
            Err(e) => format!("Audio export failed: {e}"),
        };
    }

    fn audio_ui(&mut self, ui: &mut egui::Ui) {
        use audio::{Confidence, Line};
        self.refresh_audio_cache();
        let (stats, flagged) = match &self.audio_cache {
            Some((_, s, f)) => (s.clone(), f.clone()),
            None => return,
        };

        // Mode summary, setup link and export.
        let mut export = false;
        let mut gen_all = false;
        let mut stop_all = false;
        let mut setup = false;
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let mode = match self.book.audio.mode {
                VoiceMode::Narrator => "One narrator",
                VoiceMode::Cast => "Full cast",
            };
            let narrator = self
                .voices
                .iter()
                .find(|v| v.voice_id == self.book.audio.narrator_voice_id)
                .map(|v| v.name.clone())
                .or_else(|| {
                    let id = self.book.audio.narrator_voice_id.trim();
                    (!id.is_empty()).then(|| format!("ID {id}"))
                })
                .unwrap_or_else(|| "not set".into());
            ui.label(format!("{mode} \u{b7} narrator: {narrator}"));
            if ui.button("Audio Setup\u{2026}").on_hover_text("Voices, API key and narration mode").clicked() {
                setup = true;
            }
            if ui.button("? Help").on_hover_text("Step-by-step guide to producing the audiobook").clicked() {
                self.audio_help_open = true;
            }
            if self.gen_active.is_some() || !self.gen_queue.is_empty() {
                let left = self.gen_queue.len() + usize::from(self.gen_active.is_some());
                ui.spinner();
                ui.label(format!("Generating \u{b7} {left} section{} left", if left == 1 { "" } else { "s" }));
                if ui.button("Stop").clicked() {
                    stop_all = true;
                }
            } else if ui
                .button("Generate all\u{2026}")
                .on_hover_text("Generate audio for every section that has none or is out of date")
                .clicked()
            {
                gen_all = true;
            }
            if ui
                .button("Export\u{2026}")
                .on_hover_text("Write script.txt and ElevenLabs Text to Dialogue request files to a folder")
                .clicked()
            {
                export = true;
            }
        });
        if setup {
            self.go_audio(AudioPage::Setup);
        }
        if stop_all {
            self.cancel_generation();
        }
        if gen_all {
            let ids: Vec<NodeId> = self
                .book
                .flatten()
                .into_iter()
                .map(|(id, _, _)| id)
                .filter(|id| matches!(self.section_state(*id), GenState::None(_) | GenState::Stale(..)))
                .collect();
            self.request_generate(ids);
        }

        // Review counter and navigation.
        let mut step: Option<isize> = None;
        ui.horizontal(|ui| {
            if flagged.is_empty() {
                ui.label(format!("All {} dialogue lines have a speaker.", stats.dialogue));
            } else {
                let pos = match self.audio_flag {
                    Some(i) if i < flagged.len() => format!("{} of ", i + 1),
                    _ => String::new(),
                };
                let n = flagged.len();
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{pos}{n} paragraph{} to review", if n == 1 { "" } else { "s" }),
                );
                if ui.button("\u{25C0} Previous").clicked() {
                    step = Some(-1);
                }
                if ui.button("Next \u{25B6}").clicked() {
                    step = Some(1);
                }
            }
        });
        if let Some(d) = step {
            let n = flagged.len() as isize;
            let i = match self.audio_flag {
                Some(i) if (i as isize) < n => (i as isize + d).rem_euclid(n),
                _ if d > 0 => 0,
                _ => n - 1,
            } as usize;
            let (id, para) = flagged[i].clone();
            self.audio_flag = Some(i);
            self.selected = Some(id);
            self.audio_focus = Some(para);
            self.audio_scroll = true;
        }

        ui.separator();

        if export {
            self.export_audio();
        }

        // Script of the selected section.
        let Some(sel) = self.selected else {
            ui.centered_and_justified(|ui| ui.weak("Select a section in the outline to review its audio script."));
            return;
        };
        let Some(sec) = audio::section(&self.book, sel) else { return };
        let names: Vec<(NodeId, String)> = self.book.characters.iter().map(|c| (c.id, c.name.clone())).collect();
        let name_of = |id: Option<NodeId>| {
            id.and_then(|id| names.iter().find(|(c, _)| *c == id)).map_or("Narrator".to_string(), |(_, n)| n.clone())
        };
        let warn = ui.visuals().warn_fg_color;
        let weak = ui.visuals().weak_text_color();
        let focus_fill = ui.visuals().selection.bg_fill.gamma_multiply(0.35);
        let flag_fill = warn.gamma_multiply(0.12);
        let focus = self.audio_focus.clone();
        let mut scroll = std::mem::take(&mut self.audio_scroll);
        let mut set: Option<(String, Option<Speaker>)> = None;
        let state = self.section_state(sel);
        let chars = audio::char_count(&audio::requests(&self.book, &sec));
        let playing_this = self.playing.as_deref() == Some(format!("section:{sel}").as_str());
        #[derive(Clone)]
        enum Act {
            Generate,
            Play(PathBuf),
            Reveal(PathBuf),
            Cancel,
        }
        let mut act: Option<Act> = None;
        enum EditAct {
            /// Open the editor for a paragraph with this draft.
            Start(String, String),
            Save(String, String),
            Cancel,
            /// Replace (or with `None`, remove) a paragraph's audio version.
            Set(String, Option<String>),
            DiscardOrphan(String),
        }
        let mut edit_act: Option<EditAct> = None;
        let mut editing = self.audio_edit.take();
        let mut speech = self
            .book
            .find(sel)
            .map(|n| n.audio_section.clone())
            .unwrap_or_default();
        let accent = ui.visuals().hyperlink_color;

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(860.0));
            ui.heading(&sec.title);
            if !sec.lines.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    let play_label = if playing_this { "\u{25A0} Stop" } else { "\u{25B6} Play" };
                    let gen_hover = format!("About {} characters (credits)", fmt_thousands(chars));
                    let err = |ui: &mut egui::Ui, e: &Option<String>| {
                        if let Some(e) = e {
                            ui.colored_label(ui.visuals().error_fg_color, format!("\u{2716} {e}"));
                        }
                    };
                    match &state {
                        GenState::None(e) => {
                            let label = if e.is_some() { "Try again" } else { "Generate audio" };
                            if ui.button(label).on_hover_text(gen_hover).clicked() {
                                act = Some(Act::Generate);
                            }
                            err(ui, e);
                        }
                        GenState::Queued => {
                            ui.weak("Queued for generation");
                            if ui.small_button("Stop").clicked() {
                                act = Some(Act::Cancel);
                            }
                        }
                        GenState::Generating(done, total) => {
                            ui.spinner();
                            ui.label(format!("Generating part {} of {total}\u{2026}", (done + 1).min(*total)));
                            if ui.small_button("Stop").clicked() {
                                act = Some(Act::Cancel);
                            }
                        }
                        GenState::Current(p) => {
                            ui.colored_label(Color32::from_rgb(40, 160, 80), "\u{2714} Audio up to date");
                            if ui.button(play_label).clicked() {
                                act = Some(Act::Play(p.clone()));
                            }
                            if ui.button("Show in Finder").clicked() {
                                act = Some(Act::Reveal(p.clone()));
                            }
                            if ui.small_button("Regenerate").on_hover_text(gen_hover).clicked() {
                                act = Some(Act::Generate);
                            }
                        }
                        GenState::Stale(p, e) => {
                            ui.colored_label(warn, "Out of date: the text, voices or settings changed since.");
                            if ui.button("Regenerate").on_hover_text(gen_hover).clicked() {
                                act = Some(Act::Generate);
                            }
                            if ui.button(play_label).on_hover_text("Play the old audio").clicked() {
                                act = Some(Act::Play(p.clone()));
                            }
                            err(ui, e);
                        }
                    }
                });
            }
            ui.add_space(6.0);
            // Section audio: spoken title, lead-in and lead-out.
            let custom = !speech.is_empty();
            egui::CollapsingHeader::new(if custom { "Section audio (customised)" } else { "Section audio" })
                .id_salt(("section_audio", sel))
                .default_open(custom)
                .show(ui, |ui| {
                    egui::Grid::new(("section_audio_grid", sel)).num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        let w = ui.available_width().max(200.0);
                        ui.label("Spoken title");
                        ui.add(egui::TextEdit::singleline(&mut speech.title).hint_text(&sec.title).desired_width(w));
                        ui.end_row();
                        ui.label("Before");
                        ui.add(
                            egui::TextEdit::singleline(&mut speech.before)
                                .hint_text("Said before the title, e.g. [long pause]")
                                .desired_width(w),
                        );
                        ui.end_row();
                        ui.label("After");
                        ui.add(
                            egui::TextEdit::singleline(&mut speech.after)
                                .hint_text("Said after the last line, e.g. [pause]")
                                .desired_width(w),
                        );
                        ui.end_row();
                    });
                    ui.weak("Read by the narrator exactly as typed; pronunciation rules don't apply here.");
                });
            ui.add_space(6.0);
            if sec.lines.is_empty() {
                ui.weak("This section has no text yet.");
            }
            let mut i = 0;
            while i < sec.lines.len() {
                let Some(paragraph) = sec.lines[i].paragraph() else {
                    if let Line::Heading(t) = &sec.lines[i] {
                        ui.label(egui::RichText::new(t).italics().color(weak));
                    }
                    i += 1;
                    continue;
                };
                let start = i;
                while i < sec.lines.len() && sec.lines[i].paragraph() == Some(paragraph) {
                    i += 1;
                }
                let group = &sec.lines[start..i];
                let dialogue = group.iter().find_map(|l| match l {
                    Line::Dialogue { speaker, confidence, .. } => Some((*speaker, *confidence)),
                    _ => None,
                });
                let edit = sec.edits.get(paragraph);
                let stale = matches!(edit, Some(audio::EditState::Stale { .. }));
                let editing_here =
                    editing.as_ref().is_some_and(|(id, key, _)| *id == sel && key == paragraph);
                let focused = focus.as_deref() == Some(paragraph);
                let fill = if focused {
                    focus_fill
                } else if stale || dialogue.is_some_and(|(_, c)| c.flagged()) {
                    flag_fill
                } else {
                    Color32::TRANSPARENT
                };
                let resp = egui::Frame::new()
                    .fill(fill)
                    .corner_radius(4.0)
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if let Some((speaker, confidence)) = dialogue {
                            ui.horizontal(|ui| {
                                let manual = confidence == Confidence::Manual;
                                let mut shown = name_of(speaker);
                                if confidence == Confidence::Guessed {
                                    shown.push_str(" (?)");
                                }
                                egui::ComboBox::from_id_salt(("audio_speaker", sel, paragraph))
                                    .selected_text(shown)
                                    .width(180.0)
                                    .show_ui(ui, |ui| {
                                        if ui.selectable_label(!manual, "Automatic").clicked() {
                                            set = Some((paragraph.to_string(), None));
                                        }
                                        if ui.selectable_label(manual && speaker.is_none(), "Narrator").clicked() {
                                            set = Some((paragraph.to_string(), Some(Speaker::Narrator)));
                                        }
                                        ui.separator();
                                        for (id, name) in &names {
                                            let on = manual && speaker == Some(*id);
                                            if ui.selectable_label(on, name).clicked() {
                                                set = Some((paragraph.to_string(), Some(Speaker::Character(*id))));
                                            }
                                        }
                                    });
                                if confidence.flagged() {
                                    // One click accepts the guess (or the narrator, when
                                    // no speaker was found) without opening the list.
                                    let keep = match speaker {
                                        Some(id) => Speaker::Character(id),
                                        None => Speaker::Narrator,
                                    };
                                    if ui
                                        .button(format!("\u{2714} Confirm {}", name_of(speaker)))
                                        .on_hover_text("Keep this speaker and clear the flag")
                                        .clicked()
                                    {
                                        set = Some((paragraph.to_string(), Some(keep)));
                                    }
                                }
                                let (badge, color) = match confidence {
                                    Confidence::Named => ("found in text", weak),
                                    Confidence::Guessed => ("guessed from the conversation", warn),
                                    Confidence::Unknown => ("no speaker found", warn),
                                    Confidence::Manual => ("set by you", weak),
                                };
                                ui.label(egui::RichText::new(badge).small().color(color));
                            });
                        }
                        if let Some((_, _, draft)) = editing.as_mut().filter(|_| editing_here) {
                                ui.label(egui::RichText::new("Audio version").small().strong());
                                ui.add(
                                    egui::TextEdit::multiline(draft)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(3)
                                        .hint_text(
                                            "How this paragraph should be performed: audio tags like [whispers], \
                                             \"quotes\" or CAPS for emphasis, extra punctuation for beats.",
                                        ),
                                );
                                ui.horizontal(|ui| {
                                    if ui.button("Save").clicked() {
                                        edit_act = Some(EditAct::Save(paragraph.to_string(), draft.clone()));
                                    }
                                    if ui.button("Cancel").clicked() {
                                        edit_act = Some(EditAct::Cancel);
                                    }
                                    if edit.is_some()
                                        && ui.button("Remove").on_hover_text("Use the printed text again").clicked()
                                    {
                                        edit_act = Some(EditAct::Set(paragraph.to_string(), None));
                                    }
                                    ui.weak("Only the audiobook uses this; the printed book is unchanged.");
                                });
                                ui.add_space(4.0);
                        }
                        match edit {
                            Some(audio::EditState::Active { spoken, aligned }) if !editing_here => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(egui::RichText::new("audio version").small().color(accent));
                                    if !aligned {
                                        ui.label(
                                            egui::RichText::new(
                                                "dialogue doesn't line up with the printed paragraph, \
                                                 so the narrator reads all of it",
                                            )
                                            .small()
                                            .color(warn),
                                        );
                                    }
                                    if ui.small_button("Edit").clicked() {
                                        edit_act = Some(EditAct::Start(paragraph.to_string(), spoken.clone()));
                                    }
                                    if ui.small_button("Remove").on_hover_text("Use the printed text again").clicked() {
                                        edit_act = Some(EditAct::Set(paragraph.to_string(), None));
                                    }
                                })
                                .response
                                .on_hover_text(format!("Printed: {}", audio::plain(paragraph)));
                            }
                            Some(audio::EditState::Stale { spoken, was }) if !editing_here => {
                                ui.colored_label(
                                    warn,
                                    "This paragraph changed after its audio version was written. \
                                     The printed text is used until you decide.",
                                );
                                ui.label(egui::RichText::new(format!("Was: {}", audio::plain(was))).small().color(weak));
                                ui.label(egui::RichText::new(format!("Audio version: {spoken}")).small());
                                ui.horizontal(|ui| {
                                    if ui
                                        .button("Keep audio version")
                                        .on_hover_text("Use it for the paragraph as it reads now")
                                        .clicked()
                                    {
                                        edit_act = Some(EditAct::Set(paragraph.to_string(), Some(spoken.clone())));
                                    }
                                    if ui.button("Edit").clicked() {
                                        edit_act = Some(EditAct::Start(paragraph.to_string(), spoken.clone()));
                                    }
                                    if ui.button("Discard").clicked() {
                                        edit_act = Some(EditAct::Set(paragraph.to_string(), None));
                                    }
                                });
                                ui.add_space(2.0);
                            }
                            _ => {}
                        }
                        for line in group {
                            match line {
                                Line::Narration { text, .. } => {
                                    ui.label(egui::RichText::new(text).color(weak));
                                }
                                Line::Dialogue { text, .. } => {
                                    ui.label(text);
                                }
                                Line::Heading(_) => {}
                            }
                        }
                    })
                    .response;
                if edit.is_none() && !editing_here && ui.rect_contains_pointer(resp.rect) {
                    let size = egui::vec2(104.0, 18.0);
                    let at = egui::pos2(resp.rect.right() - size.x - 4.0, resp.rect.top() + 3.0);
                    if ui
                        .put(egui::Rect::from_min_size(at, size), egui::Button::new("Edit for audio").small())
                        .on_hover_text("Write how this paragraph should be performed. Only the audiobook uses it.")
                        .clicked()
                    {
                        edit_act = Some(EditAct::Start(paragraph.to_string(), audio::plain(paragraph)));
                    }
                }
                if focused && scroll {
                    resp.scroll_to_me(Some(Align::Center));
                    scroll = false;
                }
            }
            if !sec.orphans.is_empty() {
                ui.add_space(10.0);
                ui.separator();
                ui.label(egui::RichText::new("Audio versions of deleted paragraphs").strong());
                ui.weak("Their paragraphs are gone and nothing similar was found, so they aren't used.");
                for o in &sec.orphans {
                    egui::Frame::new().fill(flag_fill).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new(format!("Was: {}", audio::plain(&o.printed))).small().color(weak));
                        ui.label(egui::RichText::new(&o.spoken).small());
                        if ui.small_button("Discard").clicked() {
                            edit_act = Some(EditAct::DiscardOrphan(o.printed.clone()));
                        }
                    });
                }
            }
        });

        self.audio_edit = editing;
        if let Some(n) = self
            .book
            .find_mut(sel)
            .filter(|n| n.audio_section != speech)
        {
            n.audio_section = speech;
            self.dirty = true;
        }
        match edit_act {
            Some(EditAct::Start(key, draft)) => {
                self.audio_edit = Some((sel, key.clone(), draft));
                self.audio_focus = Some(key);
            }
            Some(EditAct::Save(key, draft)) => {
                self.set_audio_edit(sel, &key, Some(draft));
                self.audio_edit = None;
            }
            Some(EditAct::Cancel) => self.audio_edit = None,
            Some(EditAct::Set(key, spoken)) => {
                self.set_audio_edit(sel, &key, spoken);
                self.audio_edit = None;
            }
            Some(EditAct::DiscardOrphan(printed)) => {
                if let Some(n) = self.book.find_mut(sel) {
                    n.audio_edits.retain(|e| e.printed != printed);
                    self.dirty = true;
                }
            }
            None => {}
        }

        match act {
            Some(Act::Generate) => self.request_generate(vec![sel]),
            Some(Act::Play(p)) => self.toggle_section_audio(sel, &p),
            Some(Act::Reveal(p)) => Self::reveal(&p),
            Some(Act::Cancel) => self.cancel_generation(),
            None => {}
        }
        if let Some((para, sp)) = set {
            // Keep Next/Previous in place when a flagged paragraph is fixed.
            if let (Some(k), Some(i)) = (flagged.iter().position(|(id, p)| *id == sel && *p == para), self.audio_flag)
                && k <= i {
                    self.audio_flag = Some(i.wrapping_sub(1));
                }
            if let Some(n) = self.book.find_mut(sel) {
                match sp {
                    Some(s) => {
                        n.audio_speakers.insert(para.clone(), s);
                    }
                    None => {
                        n.audio_speakers.remove(&para);
                    }
                }
                self.dirty = true;
            }
            self.audio_focus = Some(para);
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else { return };
        let mut choice: Option<u8> = None;
        egui::Window::new("Unsaved changes")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label("Save changes to the current novel first?");
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        choice = Some(0);
                    }
                    if ui.button("Don't save").clicked() {
                        choice = Some(1);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(2);
                    }
                });
            });
        match choice {
            Some(0) => {
                if self.save(false) {
                    self.pending = None;
                    self.perform(ctx, action);
                }
            }
            Some(1) => {
                self.pending = None;
                self.perform(ctx, action);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }

    /// The start screen, styled like the Wordmill website: parchment paper,
    /// ink text, rust accents, Crimson Text headings and the watercolor splash
    /// on a tilted paper card.
    fn launcher_ui(&mut self, ui: &mut egui::Ui) {
        use launcher_style::*;

        let screen = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(screen, 0.0, PAPER);
        painter.text(
            screen.left_bottom() + vec2(16.0, -12.0),
            Align2::LEFT_BOTTOM,
            format!("Version {}", crate::VERSION),
            FontId::proportional(11.0),
            INK_SOFT,
        );

        // Two columns like the site's hero; the image is dropped when narrow.
        let pad = (screen.width() * 0.05).clamp(28.0, 72.0);
        let content = screen.shrink2(vec2(pad, pad * 0.8));
        let wide = content.width() >= 720.0;
        let text_w = if wide { (content.width() * 0.46).clamp(300.0, 460.0) } else { content.width() };
        let text_rect = egui::Rect::from_min_size(content.min, vec2(text_w, content.height()));

        if wide && let Some(tex) = &self.splash_texture {
            let gap = (content.width() * 0.06).max(32.0);
            let area = egui::Rect::from_min_max(egui::pos2(text_rect.right() + gap, content.top()), content.max);
            // Contain, not cover: the title is painted into the artwork.
            let [iw, ih] = tex.size();
            let aspect = iw as f32 / ih as f32;
            let side_h = area.height().min(area.width() / aspect);
            let size = vec2(side_h * aspect, side_h) * 0.94;
            let img = egui::Rect::from_center_size(area.center(), size);

            // Paper card behind the image, turned 2° anticlockwise.
            let card = img.expand(12.0);
            let (s, c) = (-2.0_f32).to_radians().sin_cos();
            let center = card.center();
            let corners = [card.left_top(), card.right_top(), card.right_bottom(), card.left_bottom()].map(|p| {
                let d = p - center;
                center + vec2(d.x * c - d.y * s, d.x * s + d.y * c)
            });
            painter.add(egui::Shape::convex_polygon(corners.to_vec(), PAPER_DEEP, Stroke::NONE));
            painter.add(
                egui::epaint::Shadow { offset: [0, 20], blur: 48, spread: 0, color: INK.gamma_multiply(0.30) }
                    .as_shape(img, 2),
            );
            painter.image(
                tex.id(),
                img,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        let mut new_clicked = false;
        let mut open_clicked = false;
        let mut import_clicked = false;
        let mut to_open: Option<PathBuf> = None;
        let mut to_remove: Option<PathBuf> = None;

        ui.scope_builder(egui::UiBuilder::new().max_rect(text_rect), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.visuals_mut().override_text_color = Some(INK);

            ui.add_space((text_rect.height() * 0.08).min(48.0));
            ui.label(eyebrow("Novel-writing software", RUST));
            ui.add_space(14.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new("Write the whole book in one quiet window.")
                        .font(FontId::new(40.0, FontFamily::Name(editor::SERIF_BOLD.into())))
                        .line_height(Some(42.0))
                        .color(INK),
                )
                .wrap(),
            );
            ui.add_space(26.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                new_clicked = pill(ui, "New book", true).clicked();
                open_clicked = pill(ui, "Open\u{2026}", false).clicked();
                import_clicked = pill(ui, "Import\u{2026}", false)
                    .on_hover_text("Open a Word (.docx) or LibreOffice (.odt) manuscript as a new book")
                    .clicked();
            });

            ui.add_space(40.0);
            ui.label(eyebrow("Recent", RUST));
            ui.add_space(10.0);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0.0, INK.gamma_multiply(0.12));
            ui.add_space(8.0);

            if !self.launcher_error.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(&self.launcher_error).size(12.0).color(RUST_DEEP));
                ui.add_space(8.0);
            }

            if self.recents.is_empty() {
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Books you open will appear here.").size(13.0).color(INK_SOFT));
                return;
            }

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for path in &self.recents {
                    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled").to_string();
                    let dir = path.parent().map(|p| p.display().to_string()).unwrap_or_default();

                    let row_w = ui.available_width();
                    let (row, resp) = ui.allocate_exact_size(vec2(row_w, 50.0), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let hovered = resp.hovered() || ui.rect_contains_pointer(row);
                    let p = ui.painter();
                    if hovered {
                        p.rect_filled(row, 6.0, PAPER_DEEP);
                    }
                    let inner = row.shrink2(vec2(10.0, 7.0));
                    let text_w = inner.width() - 24.0;
                    let name_g = p.layout(
                        name,
                        FontId::new(18.0, FontFamily::Name(editor::SERIF_BOLD.into())),
                        INK,
                        text_w,
                    );
                    let dir_g = p.layout(truncate_middle(&dir, 64), FontId::proportional(11.5), INK_SOFT, text_w);
                    p.with_clip_rect(inner.intersect(p.clip_rect())).galley(inner.left_top(), name_g, INK);
                    p.with_clip_rect(inner.intersect(p.clip_rect())).galley(
                        egui::pos2(inner.left(), inner.bottom() - 14.0),
                        dir_g,
                        INK_SOFT,
                    );

                    let mut removed = false;
                    if hovered {
                        let x_rect = egui::Rect::from_center_size(egui::pos2(row.right() - 16.0, row.center().y), vec2(20.0, 20.0));
                        let x_resp = ui
                            .interact(x_rect, ui.scope_id().with(("rm", path)), Sense::click())
                            .on_hover_text("Remove from list");
                        ui.painter().text(
                            x_rect.center(),
                            Align2::CENTER_CENTER,
                            "\u{d7}",
                            FontId::proportional(16.0),
                            if x_resp.hovered() { RUST } else { INK_SOFT },
                        );
                        if x_resp.clicked() {
                            to_remove = Some(path.clone());
                            removed = true;
                        }
                    }
                    if resp.clicked() && !removed {
                        to_open = Some(path.clone());
                    }
                    resp.on_hover_text(path.display().to_string());
                    ui.add_space(2.0);
                }
            });
        });

        if new_clicked {
            self.load_book(Book::default(), None);
        } else if open_clicked {
            self.open_dialog();
        } else if import_clicked {
            self.import_document();
        } else if let Some(p) = to_remove {
            crate::recents::remove(&mut self.recents, &p);
        } else if let Some(p) = to_open {
            self.open_recent(p);
        }
    }
}

/// Colours and widgets for the start screen, taken from the website's
/// watercolor palette (parchment sky, ink, sail rust).
mod launcher_style {
    use eframe::egui::{self, Color32, FontId, Sense, Stroke, vec2};

    pub const PAPER: Color32 = Color32::from_rgb(0xF4, 0xEE, 0xE2);
    pub const PAPER_DEEP: Color32 = Color32::from_rgb(0xE9, 0xDF, 0xCB);
    pub const INK: Color32 = Color32::from_rgb(0x2B, 0x26, 0x22);
    pub const INK_SOFT: Color32 = Color32::from_rgb(0x5D, 0x55, 0x4C);
    pub const RUST: Color32 = Color32::from_rgb(0xA3, 0x46, 0x2A);
    pub const RUST_DEEP: Color32 = Color32::from_rgb(0x84, 0x37, 0x22);

    /// Small, spaced-out capitals above a heading.
    pub fn eyebrow(text: &str, color: Color32) -> egui::RichText {
        egui::RichText::new(text.to_uppercase()).size(12.0).extra_letter_spacing(2.2).color(color)
    }

    /// A rounded-full button: rust-filled for the main action, outlined otherwise.
    pub fn pill(ui: &mut egui::Ui, text: &str, primary: bool) -> egui::Response {
        let font = FontId::proportional(15.0);
        let galley = ui.painter().layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
        let size = vec2(galley.size().x + 48.0, 44.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let hover = resp.hovered();
        let p = ui.painter();
        let (fill, stroke, fg) = if primary {
            (if hover { RUST_DEEP } else { RUST }, Stroke::NONE, PAPER)
        } else {
            (Color32::TRANSPARENT, Stroke::new(1.0, INK.gamma_multiply(if hover { 0.4 } else { 0.15 })), INK)
        };
        if primary {
            p.add(
                egui::epaint::Shadow { offset: [0, 1], blur: 2, spread: 0, color: INK.gamma_multiply(0.15) }
                    .as_shape(rect, 22),
            );
        }
        p.rect(rect, 22.0, fill, stroke, egui::StrokeKind::Inside);
        p.galley(rect.center() - galley.size() / 2.0, galley, fg);
        if resp.has_focus() {
            p.rect_stroke(rect.expand(3.0), 25.0, Stroke::new(2.0, RUST), egui::StrokeKind::Outside);
        }
        resp
    }

    /// Shorten long folder paths from the middle, keeping both ends.
    pub fn truncate_middle(s: &str, max: usize) -> String {
        let n = s.chars().count();
        if n <= max {
            return s.to_string();
        }
        let keep = max.saturating_sub(1) / 2;
        let head: String = s.chars().take(keep).collect();
        let tail: String = s.chars().skip(n - keep).collect();
        format!("{head}\u{2026}{tail}")
    }
}

impl App {
    /// Dialogs and floating windows, drawn over whichever view is showing.
    fn windows(&mut self, ctx: &egui::Context) {
        self.sprint_done_window(ctx);
        if self.spell_open {
            self.spelling_window(ctx);
        }
        if self.checks_open {
            self.story_checks_window(ctx);
        }
        if self.import_open {
            self.import_window(ctx);
        }
        if self.audio_help_open {
            self.audio_help_window(ctx);
        }
        self.generate_confirm_window(ctx);
        if self.settings_open {
            self.settings_window(ctx);
        }
        if self.pdf_open {
            self.pdf_window(ctx);
        }
        self.confirm_window(ctx);
        if self.goto.is_some() || self.scroll_request.is_some() {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for App {
    /// In screenshot mode, keep the real pointer out so nothing is hovered,
    /// and feed in the right-click that opens the spelling menu.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(sh) = &mut self.shots else { return };
        raw.events.retain(|e| {
            !matches!(
                e,
                egui::Event::PointerMoved(_)
                    | egui::Event::PointerButton { .. }
                    | egui::Event::MouseWheel { .. }
                    | egui::Event::MouseMoved(_)
                    | egui::Event::Key { .. }
            )
        });
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        match sh.inject.take() {
            Some(Inject::Press(pos)) => {
                raw.events.push(egui::Event::PointerMoved(pos));
                raw.events.push(button(pos, true));
                sh.inject = Some(Inject::Release(pos));
            }
            Some(Inject::Release(pos)) => raw.events.push(button(pos, false)),
            None => {}
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drive_shots(&ctx);
        self.save_settings_if_changed(&ctx);
        self.tick_sprint(&ctx);
        let mut fmt: Option<FormatCmd> = None;

        #[cfg(target_os = "macos")]
        {
            if self.native_menu.is_none() {
                self.native_menu = Some(NativeMenu::new());
            }
            let menu = self.native_menu.as_ref().unwrap();
            menu.sync(self.spell_on, self.grammar_on, self.focus.is_some(), !self.undo.is_empty());
            for action in menu.poll() {
                match action {
                    MenuAction::New => self.request(&ctx, Pending::New),
                    MenuAction::Open => self.request(&ctx, Pending::Open),
                    MenuAction::Save => {
                        self.save(false);
                    }
                    MenuAction::SaveAs => {
                        self.save(true);
                    }
                    MenuAction::Import => self.import_open = true,
                    MenuAction::ImportDocument => self.request(&ctx, Pending::ImportDocument),
                    MenuAction::ExportEpub => self.export_epub(),
                    MenuAction::ExportDocx => self.export_docx(),
                    MenuAction::ExportOdt => self.export_odt(),
                    MenuAction::ExportPdf => self.pdf_open = true,
                    MenuAction::ExportMarkdown => self.export(true),
                    MenuAction::ExportText => self.export(false),
                    MenuAction::ExportAudio => {
                        self.go_audio(AudioPage::Review);
                    }
                    MenuAction::Quit => self.request(&ctx, Pending::Quit),
                    MenuAction::Undo => self.undo_outline(),
                    MenuAction::Find => {
                        self.find.open = true;
                        self.find.focus = true;
                    }
                    MenuAction::FindReplace => {
                        self.find.open = true;
                        self.find.replace = true;
                        self.find.focus = true;
                    }
                    MenuAction::CheckSpelling => self.spell_open = true,
                    MenuAction::CheckStory => self.checks_open = true,
                    MenuAction::ToggleSpell => self.spell_on = !self.spell_on,
                    MenuAction::ToggleGrammar => self.grammar_on = !self.grammar_on,
                    MenuAction::FocusMode => self.toggle_focus(&ctx),
                    MenuAction::Settings => self.settings_open = true,
                    MenuAction::Format(cmd) => fmt = Some(cmd),
                    MenuAction::CleanSpacing => {
                        self.clean_manuscript_spacing();
                    }
                }
            }
        }

        if self.launcher {
            self.launcher_ui(ui);
            return;
        }

        // Shortcuts
        let key = |k: Key| {
            ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k)))
        };
        if key(Key::S) {
            self.save(false);
        }
        if key(Key::O) {
            self.request(&ctx, Pending::Open);
        }
        // Before ⌘N, which would otherwise take ⇧⌘N too.
        if ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::N))
        }) {
            fmt = Some(FormatCmd::Note);
        }
        if key(Key::N) {
            self.request(&ctx, Pending::New);
        }
        if ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::F))
        }) {
            self.toggle_focus(&ctx);
        }
        if key(Key::F) {
            self.find.open = true;
            self.find.focus = true;
        }
        if key(Key::R) {
            self.find.open = true;
            self.find.replace = true;
            self.find.focus = true;
        }
        if key(Key::B) {
            fmt = Some(FormatCmd::Bold);
        }
        if key(Key::I) {
            fmt = Some(FormatCmd::Italic);
        }
        if key(Key::U) {
            fmt = Some(FormatCmd::Underline);
        }

        self.autosave(&ctx);
        if ctx.input(|i| i.viewport().close_requested())
            && self.dirty
            && !self.allow_close
            && !self.save_automatically()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }

        let title = format!(
            "{}{} — Wordmill",
            self.book.title,
            if self.dirty { " •" } else { "" }
        );
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }

        if self.focus.is_some() {
            self.sync_spell_names();
            self.focus_ui(ui, fmt);
            self.windows(&ctx);
            return;
        }

        // Menu bar (macOS uses the native menu instead)
        #[cfg(not(target_os = "macos"))]
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                #[cfg(not(target_os = "macos"))]
                ui.menu_button("File", |ui| {
                    if ui.button("New").clicked() {
                        self.request(&ctx, Pending::New);
                        ui.close();
                    }
                    if ui.button("Open…").clicked() {
                        self.request(&ctx, Pending::Open);
                        ui.close();
                    }
                    if ui.button("Save").clicked() {
                        self.save(false);
                        ui.close();
                    }
                    if ui.button("Save As…").clicked() {
                        self.save(true);
                        ui.close();
                    }
                    if ui.button("Import Word or ODT document…").clicked() {
                        self.request(&ctx, Pending::ImportDocument);
                        ui.close();
                    }
                    if ui.button("Import outline & notes…").clicked() {
                        self.import_open = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Export EPUB…").clicked() {
                        self.export_epub();
                        ui.close();
                    }
                    if ui.button("Export Word manuscript…").clicked() {
                        self.export_docx();
                        ui.close();
                    }
                    if ui.button("Export ODT manuscript…").clicked() {
                        self.export_odt();
                        ui.close();
                    }
                    if ui.button("Export PDF…").clicked() {
                        self.pdf_open = true;
                        ui.close();
                    }
                    if ui.button("Export Markdown…").clicked() {
                        self.export(true);
                        ui.close();
                    }
                    if ui.button("Export plain text…").clicked() {
                        self.export(false);
                        ui.close();
                    }
                    if ui.button("Audio script…").clicked() {
                        self.go_audio(AudioPage::Review);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        self.request(&ctx, Pending::Quit);
                        ui.close();
                    }
                });
                #[cfg(not(target_os = "macos"))]
                ui.menu_button("Edit", |ui| {
                    if ui
                        .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo outline change"))
                        .clicked()
                    {
                        self.undo_outline();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Find…").clicked() {
                        self.find.open = true;
                        self.find.focus = true;
                        ui.close();
                    }
                    if ui.button("Find & Replace…").clicked() {
                        self.find.open = true;
                        self.find.replace = true;
                        self.find.focus = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Check spelling…").clicked() {
                        self.spell_open = true;
                        ui.close();
                    }
                    if ui.button("Check story…").clicked() {
                        self.checks_open = true;
                        ui.close();
                    }
                    if ui
                        .button("Clean up manuscript spacing")
                        .on_hover_text("Remove tabs, leading and double spaces, and blank lines between paragraphs in every section")
                        .clicked()
                    {
                        self.clean_manuscript_spacing();
                        ui.close();
                    }
                    ui.checkbox(&mut self.spell_on, "Underline misspelled words");
                    ui.checkbox(&mut self.grammar_on, "Underline grammar problems");
                });
                ui.menu_button("View", |ui| {
                    if ui.button("Focus mode (Ctrl+Shift+F)").clicked() {
                        self.toggle_focus(ui.ctx());
                        ui.close();
                    }
                });
                #[cfg(not(target_os = "macos"))]
                if ui.button("Settings…").clicked() {
                    self.settings_open = true;
                }
            });
        });

        // Edit and Format tabs across the top of the window
        let strip = shade(ui.visuals(), 0.05);
        egui::Panel::top("tabs")
            .frame(egui::Frame::NONE.fill(strip).inner_margin(egui::Margin { left: 10, right: 10, top: 6, bottom: 0 }))
            .show_separator_line(false)
            .show(ui, |ui| self.tab_strip(ui));

        // Status bar
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));

        self.poll_elevenlabs();
        self.sync_spell_names();
        if self.side != Side::Text {
            self.refresh_mentions();
        }

        match self.tab {
            Tab::Edit => self.edit_tab(ui, fmt),
            Tab::Cards => self.cards_tab(ui),
            Tab::Format => self.format_tab(ui),
        }

        self.windows(&ctx);
    }

}
