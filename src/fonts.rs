//! The book typefaces: Crimson Text (serif) and Noto Sans, each in regular,
//! bold, italic and bold italic. The Format tab lays text out with them and
//! PDF export embeds the same files, so the two always match. Both are under
//! the SIL Open Font License (assets/fonts/OFL-*.txt), which allows embedding
//! them in books that are sold.

use eframe::egui::{self, FontFamily};

use crate::model::BodyFont;

pub const SERIF: &str = "serif";
pub const SERIF_BOLD: &str = "serif-bold";
pub const SERIF_ITALIC: &str = "serif-italic";
pub const SERIF_BOLD_ITALIC: &str = "serif-bold-italic";
pub const SANS: &str = "sans";
pub const SANS_BOLD: &str = "sans-bold";
pub const SANS_ITALIC: &str = "sans-italic";
pub const SANS_BOLD_ITALIC: &str = "sans-bold-italic";

/// Each typeface's egui family name and font file.
pub const FACES: [(&str, &[u8]); 8] = [
    (SERIF, include_bytes!("../assets/fonts/CrimsonText-Regular.ttf")),
    (SERIF_BOLD, include_bytes!("../assets/fonts/CrimsonText-Bold.ttf")),
    (SERIF_ITALIC, include_bytes!("../assets/fonts/CrimsonText-Italic.ttf")),
    (SERIF_BOLD_ITALIC, include_bytes!("../assets/fonts/CrimsonText-BoldItalic.ttf")),
    (SANS, include_bytes!("../assets/fonts/NotoSans-Regular.ttf")),
    (SANS_BOLD, include_bytes!("../assets/fonts/NotoSans-Bold.ttf")),
    (SANS_ITALIC, include_bytes!("../assets/fonts/NotoSans-Italic.ttf")),
    (SANS_BOLD_ITALIC, include_bytes!("../assets/fonts/NotoSans-BoldItalic.ttf")),
];

/// The family name for book text in this font and style.
pub fn book_face(font: BodyFont, bold: bool, italic: bool) -> &'static str {
    match (font, bold, italic) {
        (BodyFont::Serif, false, false) => SERIF,
        (BodyFont::Serif, true, false) => SERIF_BOLD,
        (BodyFont::Serif, false, true) => SERIF_ITALIC,
        (BodyFont::Serif, true, true) => SERIF_BOLD_ITALIC,
        (BodyFont::Sans, false, false) => SANS,
        (BodyFont::Sans, true, false) => SANS_BOLD,
        (BodyFont::Sans, false, true) => SANS_ITALIC,
        (BodyFont::Sans, true, true) => SANS_BOLD_ITALIC,
    }
}

pub fn book_family(font: BodyFont, bold: bool, italic: bool) -> FontFamily {
    FontFamily::Name(book_face(font, bold, italic).into())
}

/// The font file behind a family name, if it's one of the book typefaces.
pub fn file(family: &FontFamily) -> Option<&'static [u8]> {
    let FontFamily::Name(name) = family else { return None };
    FACES.iter().find(|(n, _)| *n == name.as_ref()).map(|(_, bytes)| *bytes)
}

/// Register every typeface with egui, each falling back to the UI font for
/// characters it lacks.
pub fn install(fonts: &mut egui::FontDefinitions) {
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, bytes) in FACES {
        fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_static(bytes)));
        let mut list = vec![name.to_string()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), list);
    }
}
