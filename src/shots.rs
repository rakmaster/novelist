//! Screenshot mode for the website: `Wordmill --screenshots <folder>` opens a
//! sample book (adapted from the windmill episode of *Don Quixote*, which is
//! in the public domain), steps through each feature screen and saves one PNG
//! per screen into the folder. The app drives itself; nothing is saved to the
//! user's recent files or settings.

use crate::elevenlabs::Voice;
use crate::model::{AudioEdit, AudioRule, Book, CopyrightTemplate, NodeId, NodeKind, Stability, VoiceMode};
use eframe::egui;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The screens captured, in order. Each name is the PNG file name the
/// website's Features page expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    Edit,
    Format,
    FrontMatter,
    Characters,
    Background,
    Spellcheck,
    Audio,
    History,
    Settings,
    Focus,
}

impl Shot {
    pub const ALL: [Shot; 10] = [
        Shot::Edit,
        Shot::Format,
        Shot::FrontMatter,
        Shot::Characters,
        Shot::Background,
        Shot::Spellcheck,
        Shot::Audio,
        Shot::History,
        Shot::Settings,
        Shot::Focus,
    ];

    pub fn file(self) -> &'static str {
        match self {
            Shot::Edit => "edit",
            Shot::Format => "format",
            Shot::FrontMatter => "front-matter",
            Shot::Characters => "characters",
            Shot::Background => "background",
            Shot::Spellcheck => "spellcheck",
            Shot::Audio => "audio",
            Shot::History => "history",
            Shot::Settings => "settings",
            Shot::Focus => "focus",
        }
    }
}

/// Frames to let a screen settle (layout, textures, scrolling) before capture.
pub const SETTLE: u32 = 24;

/// `egui` temp-data key: set by the driver to ask the editor where the first
/// misspelled word is drawn; the editor answers under [`SPELL_POS`].
pub const SPELL_PROBE: &str = "shots_spell_probe";
pub const SPELL_POS: &str = "shots_spell_pos";

/// A pending pointer event for `raw_input_hook`.
#[derive(Clone, Copy)]
pub enum Inject {
    Press(egui::Pos2),
    Release(egui::Pos2),
}

/// Where a screenshot's outcome lands once egui has taken it.
type Capture = Arc<Mutex<Option<Result<PathBuf, String>>>>;

pub struct Shots {
    pub dir: PathBuf,
    /// Index into [`Shot::ALL`].
    pub step: usize,
    /// Frames since this step's screen was set up.
    pub frame: u32,
    /// Set once the capture for this step was requested; holds the outcome
    /// when the screenshot callback has run.
    pub capture: Option<Capture>,
    pub inject: Option<Inject>,
    pub ids: SampleIds,
    pub saved: Vec<PathBuf>,
}

impl Shots {
    pub fn new(dir: PathBuf, ids: SampleIds) -> Self {
        Self { dir, step: 0, frame: 0, capture: None, inject: None, ids, saved: Vec::new() }
    }

    pub fn current(&self) -> Option<Shot> {
        Shot::ALL.get(self.step).copied()
    }
}

/// `--screenshots <dir>` from the command line, if given.
pub fn from_args() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--screenshots" {
            return Some(PathBuf::from(args.next().unwrap_or_else(|| "screenshots".into())));
        }
        if let Some(dir) = a.strip_prefix("--screenshots=") {
            return Some(PathBuf::from(dir));
        }
    }
    None
}

/// Save a captured frame as PNG.
pub fn save_png(img: &egui::ColorImage, path: &std::path::Path) -> Result<(), String> {
    let [w, h] = img.size;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for c in &img.pixels {
        rgba.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
    }
    image::save_buffer(path, &rgba, w as u32, h as u32, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

/// The sections, characters and notes each screen shows.
#[derive(Clone, Copy, Debug)]
pub struct SampleIds {
    pub mills: NodeId,
    pub quixote: NodeId,
    pub plain: NodeId,
}

const PROLOGUE: &str = "\
In a village of La Mancha, whose name I have no wish to recall, there lived not long ago one of those gentlemen who keep a lance in the rack, an old shield, a lean horse and a greyhound for the hunt.
He was nearly fifty, of a hardy habit, spare and gaunt-featured, a very early riser and a great lover of the chase. In his idle hours, which were most of the year, he gave himself up to reading books of chivalry with such ardour that he forgot the hunt and even the management of his property.";

const RIDES_OUT: &str = "\
One morning before dawn, on one of the hottest days of July, he armed himself in his full armour, mounted Rocinante, took up his lance and rode out through the back gate of the yard without telling anyone.
He was well pleased to see with what ease he had made a beginning of his grand purpose. But scarcely did he find himself upon the open plain than a terrible thought struck him: he had never been dubbed a knight.
“Who knows,” said Don Quixote to himself, “whether, in time to come, some sage will write the true history of my famous deeds?”
* * *
He persuaded a labourer, a neighbour of his and an honest man, to leave his home and serve him as squire. The neighbour, whose name was Sancho Panza, set out riding his ass with a pair of saddlebags and a leather bottle.
“Mind, your worship,” said Sancho Panza, “not to forget the island you promised me, for I will be equal to governing it, be it ever so big.”";

const MILLS: &str = "\
At that moment they came in sight of thirty or forty windmills standing on the plain, and as soon as the knight saw them he turned to his squire.
“Fortune is arranging matters for us better than we could have hoped,” said Don Quixote. “Look there, friend Sancho Panza, where thirty or more monstrous gaints present themselves. I mean to engage them in battle and slay every one.”
“What giants?” asked Sancho Panza.
“Those you see there, with the long arms. Some have them nearly two leagues long.”
“Look, your worship,” said Sancho. “What we see there are not giants but windmills, and what seem to be their arms are the sails that turn the millstone.”
“It is easy to see,” replied Don Quixote, “that you are not used to this business of adventures. If you are afraid, go aside and pray, while I engage them in fierce and unequal combat.”
So saying, he gave the spur to his steed Rocinante, heedless of the cries his squire sent after him.
“Fly not, cowards and vile beings,” he shouted, “for a single knight attacks you!”
A slight breeze at this moment sprang up, and the great sails began to move.
“Though ye flourish more arms than the giant Briareus,” said Don Quixote, “ye have to reckon with me.”
He charged at Rocinante’s fullest gallop and fell upon the first mill that stood in front of him. The wind whirled the sail round with such force that it shivered the lance to pieces, sweeping with it horse and rider, who went rolling over the plain in a sorry condition.
Sancho hastened to his assistance as fast as his ass could go.
“God bless me!” said Sancho. “Did I not tell your worship to mind what you were about, for they were only windmills?”
“Hush, friend Sancho,” replied Don Quixote. “The fortunes of war more than any other are liable to frequent fluctuations. That same sage Frestón has turned these giants into mills to rob me of the glory of vanquishing them.”
“God order it as he may,” said Sancho Panza, and helping him to rise got him up again on Rocinante.";

const FRIARS: &str = "\
Two friars of the order of St. Benedict appeared on the road, mounted on two dromedaries, for the mules they rode were not much smaller. They wore travelling spectacles and carried sunshades.
“Either I am mistaken,” said Don Quixote to his squire, “or this is going to be the most famous adventure that has ever been seen.”
“This will be worse than the windmills,” said Sancho. “Look, señor, those are friars of St. Benedict.”
“I have told thee already, Sancho,” replied Don Quixote, “that on the subject of adventures thou knowest little.”";

const INN: &str = "\
Toward evening they reached an inn, which Don Quixote at once took for a castle with its four turrets and pinnacles of shining silver, its drawbridge and deep moat.
The innkeeper, who was a very fat man and therefore a very peaceful one, came out to meet them and could hardly keep from laughing at the figure before him.";

/// Build the sample book and return it with the ids the screens use.
pub fn sample_book() -> (Book, SampleIds) {
    let mut b = Book::default();
    b.roots.clear();
    b.title = "Don Quixote".into();
    b.author = "Miguel de Cervantes".into();
    b.custom_words = vec!["Briareus".into(), "Frestón".into()];

    let section = |b: &mut Book, parent: Option<NodeId>, title: &str, kind: NodeKind, body: &str, synopsis: &str| {
        let id = b.add_child(parent, title).expect("parent exists");
        b.set_kind(id, kind);
        let n = b.find_mut(id).expect("just added");
        n.body = body.into();
        n.synopsis = synopsis.into();
        id
    };
    section(&mut b, None, "Prologue", NodeKind::Matter, PROLOGUE, "The gentleman of La Mancha and his books.");
    let one = section(&mut b, None, "Part One: The Road", NodeKind::Part, "", "The first sally.");
    section(&mut b, Some(one), "The Knight Rides Out", NodeKind::Chapter, RIDES_OUT, "He arms himself and takes a squire.");
    let mills = section(
        &mut b,
        Some(one),
        "The Mills of Montiel",
        NodeKind::Chapter,
        MILLS,
        "Giants on the plain. Sancho sees windmills.",
    );
    section(&mut b, Some(one), "The Friars on the Road", NodeKind::Chapter, FRIARS, "Two friars, mistaken for enchanters.");
    let two = section(&mut b, None, "Part Two: The Inn", NodeKind::Part, "", "A castle, or an inn.");
    section(&mut b, Some(two), "A Castle with Four Turrets", NodeKind::Chapter, INN, "The innkeeper keeps a straight face.");

    // Characters.
    let quixote = b.add_character("Don Quixote");
    let splash = include_bytes!("../assets/splash.jpg");
    {
        let c = b.find_character_mut(quixote).unwrap();
        c.aliases = "Quixote, the knight, his master, Alonso Quixano".into();
        c.role = "Protagonist".into();
        c.description = "Nearly fifty, tall, lean and leathery, in his great-grandfather’s armour \
                         and a pasteboard visor. Rides the bony Rocinante."
            .into();
        c.synopsis = "A country gentleman who has read so many books of chivalry that he sets out \
                      to become a knight-errant, righting wrongs that mostly aren’t there."
            .into();
        c.notes = "Speaks in the high style of his books. Never doubts himself for long; every \
                   defeat is the work of enchanters."
            .into();
        c.image = crop_portrait(splash, [400, 470, 400, 400]);
        c.voice_id = "voice-rafael".into();
        c.voice_direction = "proud, theatrical, old-fashioned".into();
    }
    let sancho = b.add_character("Sancho Panza");
    {
        let c = b.find_character_mut(sancho).unwrap();
        c.aliases = "Sancho, his squire, the squire".into();
        c.role = "Squire".into();
        c.description = "A short, round labourer with a long beard, riding his ass with saddlebags \
                         and a leather bottle."
            .into();
        c.synopsis = "A neighbour who follows the knight for the promise of an island to govern.".into();
        c.notes = "Practical, fond of proverbs and of his dinner. Sees windmills where his master sees giants.".into();
        c.voice_id = "voice-tomas".into();
        c.voice_direction = "earthy, warm, plain-spoken".into();
    }
    let dulcinea = b.add_character("Dulcinea del Toboso");
    {
        let c = b.find_character_mut(dulcinea).unwrap();
        c.aliases = "Dulcinea, Aldonza Lorenzo".into();
        c.role = "Lady (imagined)".into();
        c.description = "A farm girl from El Toboso whom the knight has never spoken to.".into();
    }

    // Background notes.
    let world = |b: &mut Book, cat: &str, name: &str, aliases: &str, desc: &str, notes: &str| {
        let id = b.add_world_entry(cat, name);
        let e = b.find_world_mut(id).unwrap();
        e.aliases = aliases.into();
        e.description = desc.into();
        e.notes = notes.into();
        id
    };
    world(&mut b, "Locations", "La Mancha", "", "Dry high plain south of Madrid: wheat, vines, sheep and windmills.", "");
    let plain = world(
        &mut b,
        "Locations",
        "The Plain of Montiel",
        "Montiel, Campo de Montiel, the plain",
        "Open, windy country of scrub and stubble where the windmills stand in a long row on the ridge.",
        "Morning light, wind rising after dawn. The mills have four lattice sails and conical caps.",
    );
    world(&mut b, "Locations", "El Toboso", "Toboso", "Village of Dulcinea, the lady of the knight’s imagination.", "");
    world(&mut b, "Locations", "The Inn", "the castle", "A roadside inn the knight takes for a castle.", "");
    world(&mut b, "Animals", "Rocinante", "", "The knight’s horse: all skin and bone, named after four days’ thought.", "");
    world(&mut b, "Animals", "Dapple", "Sancho’s ass", "Sancho’s grey donkey, much loved.", "");
    world(&mut b, "Themes & Motifs", "Giants and windmills", "", "What the knight sees versus what is there.", "");
    world(&mut b, "Timeline", "The first sally", "", "July. Rides out alone before dawn; returns beaten.", "");
    world(&mut b, "Research", "Ormsby translation", "", "John Ormsby’s 1885 English translation, the basis of this sample.", "");

    // Front matter.
    b.front.subtitle = "A sample book for Wordmill".into();
    b.front.publisher = "Wordmill Samples".into();
    // The adaptation is the project's own; the 1885 translation it draws on is public domain.
    b.front.copyright = CopyrightTemplate::CreativeCommons;
    b.front.copyright_holder = "The Wordmill project".into();
    b.front.edition = "Sample edition".into();
    b.front.fiction_notice = false;
    b.front.cover = crate::portrait::encode_cover(splash).ok();

    // Audio: full cast, with a guessed speaker left to review.
    b.audio.narrator_voice_id = "voice-elena".into();
    b.audio.mode = VoiceMode::Cast;
    b.audio.stability = Stability::Natural;
    b.audio.rules = vec![AudioRule { find: "Quixote".into(), say: "Kee-HO-tay".into(), ..AudioRule::default() }];
    let n = b.find_mut(mills).unwrap();
    n.audio_section.before = "[long pause]".into();
    n.audio_edits.push(AudioEdit {
        printed: "\u{201C}What giants?\u{201D} asked Sancho Panza.".into(),
        spoken: "[confused] \u{201C}What\u{2026} giants?\u{201D} asked Sancho Panza.".into(),
    });

    (b, SampleIds { mills, quixote, plain })
}

/// Save the sample book to a temporary folder with two earlier versions, so
/// the History screen has something to compare. Returns the book file and
/// the file name of the version to show.
pub fn sample_history(book: &Book, ids: SampleIds) -> Result<(PathBuf, String), String> {
    let folder = std::env::temp_dir().join(format!("wordmill-screenshots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join("Don Quixote.novel");
    std::fs::write(&path, serde_json::to_string_pretty(book).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let dir = crate::versions::dir_for(&path).ok_or("no versions folder")?;

    // The first draft: plainer windmill scene, a letter that was later cut,
    // and no friars yet.
    let mut draft = book.clone();
    let mills = draft.find_mut(ids.mills).unwrap();
    mills.body = mills
        .body
        .replace("Fortune is arranging matters for us better than we could have hoped", "Luck is with us today")
        .replace("monstrous gaints present themselves", "huge giants stand")
        .replace(" A slight breeze at this moment sprang up, and the great sails began to move.\n", "\n")
        .replace("heedless of the cries his squire sent after him", "ignoring his squire");
    let friars = draft.flatten().into_iter().map(|(id, _, _)| id).find(|id| {
        draft.find(*id).is_some_and(|n| n.title == "The Friars on the Road")
    });
    if let Some(f) = friars {
        draft.remove(f);
    }
    let part_one = draft.roots.iter().find(|n| n.title.starts_with("Part One")).map(|n| n.id);
    if let Some(letter) = draft.add_child(part_one, "A Letter to Dulcinea") {
        draft.find_mut(letter).unwrap().body =
            "That night the knight composed a letter to his lady, which Sancho promised to deliver.".into();
    }
    let now = crate::versions::now();
    let day = 86_400;
    let first = crate::versions::save_at(&dir, &draft, "First draft", false, now - 9 * day)?;
    let mut later = book.clone();
    later.find_mut(ids.mills).unwrap().body = book.find(ids.mills).unwrap().body.replace("gaints", "giants");
    crate::versions::save_at(&dir, &later, "", true, now - day)?;
    Ok((path, first.file))
}

/// A square portrait cut from `bytes` at `[x, y, w, h]`.
fn crop_portrait(bytes: &[u8], [x, y, w, h]: [u32; 4]) -> Option<String> {
    let img = image::load_from_memory(bytes).ok()?;
    let mut png = Vec::new();
    img.crop_imm(x, y, w, h)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    crate::portrait::encode(&png).ok()
}

/// Voices shown in the pickers, standing in for an ElevenLabs account.
pub fn sample_voices() -> Vec<Voice> {
    let voice = |id: &str, name: &str, labels: &[(&str, &str)]| Voice {
        voice_id: id.into(),
        name: name.into(),
        description: None,
        labels: labels.iter().map(|(k, v)| (k.to_string(), serde_json::Value::String(v.to_string()))).collect(),
        preview_url: None,
    };
    vec![
        voice("voice-elena", "Elena", &[("accent", "castilian"), ("gender", "female"), ("age", "middle aged")]),
        voice("voice-rafael", "Rafael", &[("accent", "castilian"), ("gender", "male"), ("age", "old")]),
        voice("voice-tomas", "Tomás", &[("accent", "andalusian"), ("gender", "male"), ("age", "middle aged")]),
        voice("voice-ines", "Inés", &[("accent", "castilian"), ("gender", "female"), ("age", "young")]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_book_has_what_the_screens_need() {
        let (b, ids) = sample_book();
        assert!(b.find(ids.mills).is_some_and(|n| n.body.contains("gaints")));
        assert!(b.characters.iter().any(|c| c.id == ids.quixote && c.image.is_some()));
        assert!(b.world.iter().any(|e| e.id == ids.plain));
        let secs = crate::audio::build(&b);
        let mills = secs.iter().find(|s| s.id == ids.mills).unwrap();
        let s = crate::audio::stats(std::slice::from_ref(mills));
        assert!(s.dialogue > 10 && s.guessed >= 1, "{s:?}");
        let n = b.find(ids.mills).unwrap();
        assert!(n.body.lines().any(|l| l.trim() == n.audio_edits[0].printed), "rewrite must match a paragraph");
    }
}
