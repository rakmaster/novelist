//! The writer's contact details for the title page of Word and ODT manuscripts.
//! They belong to the writer, not a book, so they're kept with the app's
//! settings and every manuscript uses them. All optional.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contact {
    /// For a writer who publishes under a pen name; the byline still uses
    /// the book's author.
    pub legal_name: String,
    /// One line per line of the address.
    pub address: String,
    pub phone: String,
    pub email: String,
}

impl Contact {
    /// The lines at the top left of the title page: the legal name (or the
    /// author when it's empty), then whichever details are filled in.
    pub fn title_page_lines(&self, author: &str) -> Vec<String> {
        let name = match self.legal_name.trim() {
            "" => author.trim(),
            n => n,
        };
        std::iter::once(name)
            .chain(self.address.lines())
            .chain([self.phone.as_str(), self.email.as_str()])
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()
    }

    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = path() else { return };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(&path, json);
        }
    }
}

fn path() -> Option<std::path::PathBuf> {
    crate::recents::config_dir().map(|d| d.join("contact.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_name_then_the_details_that_are_filled_in() {
        let c = Contact {
            address: "12 Mill Lane\n\nLa Mancha".into(),
            email: "ana@example.com".into(),
            ..Contact::default()
        };
        assert_eq!(
            c.title_page_lines("Ana Cervantes"),
            ["Ana Cervantes", "12 Mill Lane", "La Mancha", "ana@example.com"]
        );
        let pen = Contact { legal_name: "Ana Saavedra".into(), ..Contact::default() };
        assert_eq!(pen.title_page_lines("Ana Cervantes"), ["Ana Saavedra"]);
        assert!(Contact::default().title_page_lines("").is_empty());
    }
}
