//! Recent-projects list, persisted as JSON in the platform config dir.

use std::path::PathBuf;

const MAX_RECENTS: usize = 10;

/// The app's folder in the platform config dir. The app was called Novelist
/// before; the first time this runs, that folder (saved API key and recent
/// books) is moved over so nothing is lost.
pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|base| config_dir_in(&base))
}

fn config_dir_in(base: &std::path::Path) -> PathBuf {
    let dir = base.join("Wordmill");
    let old = base.join("Novelist");
    if !dir.exists() && old.is_dir() {
        // Renaming fails across volumes; copying the few small files is enough.
        if std::fs::rename(&old, &dir).is_err() {
            let _ = copy_dir(&old, &dir);
        }
    }
    dir
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn recents_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("recents.json"))
}

pub fn load() -> Vec<PathBuf> {
    let Some(path) = recents_path() else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(&path) else { return Vec::new() };
    serde_json::from_str::<Vec<PathBuf>>(&text).unwrap_or_default()
}

pub fn save(paths: &[PathBuf]) {
    let Some(path) = recents_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(paths) {
        let _ = std::fs::write(&path, json);
    }
}

/// Add `path` to the front of the list, deduplicated, capped at MAX_RECENTS.
pub fn push(paths: &mut Vec<PathBuf>, path: PathBuf) {
    paths.retain(|p| p != &path);
    paths.insert(0, path);
    paths.truncate(MAX_RECENTS);
    save(paths);
}

/// Remove `path` from the list and persist.
pub fn remove(paths: &mut Vec<PathBuf>, path: &PathBuf) {
    paths.retain(|p| p != path);
    save(paths);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_novelist_folder_moves_to_wordmill() {
        let base = std::env::temp_dir().join(format!("wordmill-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Novelist")).unwrap();
        std::fs::write(base.join("Novelist").join("recents.json"), "[]").unwrap();

        let dir = config_dir_in(&base);
        assert_eq!(dir, base.join("Wordmill"));
        assert!(dir.join("recents.json").exists());
        assert!(!base.join("Novelist").exists());

        // An existing Wordmill folder is never overwritten.
        std::fs::create_dir_all(base.join("Novelist")).unwrap();
        std::fs::write(base.join("Novelist").join("recents.json"), "old").unwrap();
        config_dir_in(&base);
        assert_eq!(std::fs::read_to_string(dir.join("recents.json")).unwrap(), "[]");
        let _ = std::fs::remove_dir_all(&base);
    }
}
