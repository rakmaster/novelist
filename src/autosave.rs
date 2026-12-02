//! When to save a book automatically, and how to write it safely.

use std::path::Path;

/// Seconds a book may have unsaved changes before Wordmill saves it.
pub const DELAY_SECS: f64 = 10.0;
/// After a failed automatic save, wait this long before trying again.
pub const RETRY_SECS: f64 = 60.0;

/// Times, in seconds since the app started, that decide the next automatic save.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timer {
    /// When the book last went from saved to changed.
    changed_at: Option<f64>,
    /// No automatic save before this, after one has failed.
    retry_at: f64,
}

impl Timer {
    /// Call once a frame. Returns true when the book should be saved now, or
    /// otherwise how many seconds until it next might be (to wake the UI).
    pub fn tick(&mut self, dirty: bool, now: f64, lost_focus: bool) -> Result<bool, f64> {
        if !dirty {
            self.changed_at = None;
            return Ok(false);
        }
        let due = *self.changed_at.get_or_insert(now) + DELAY_SECS;
        let at = if lost_focus { now } else { due }.max(self.retry_at);
        if now >= at { Ok(true) } else { Err(at - now) }
    }

    pub fn failed(&mut self, now: f64) {
        self.retry_at = now + RETRY_SECS;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Write through a temporary file beside the book and rename it into place,
/// so a crash or power cut mid-save never leaves a half-written book.
pub fn write_atomically(path: &Path, contents: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".saving");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_once_the_delay_has_passed() {
        let mut t = Timer::default();
        assert_eq!(t.tick(true, 100.0, false), Err(DELAY_SECS));
        assert_eq!(t.tick(true, 105.0, false), Err(5.0));
        assert_eq!(t.tick(true, 110.0, false), Ok(true));
    }

    #[test]
    fn the_delay_counts_from_the_first_unsaved_change() {
        let mut t = Timer::default();
        t.tick(true, 0.0, false).ok();
        t.tick(false, 20.0, false).ok();
        assert_eq!(t.tick(true, 30.0, false), Err(DELAY_SECS));
    }

    #[test]
    fn saves_at_once_when_the_window_loses_focus() {
        let mut t = Timer::default();
        t.tick(true, 0.0, false).ok();
        assert_eq!(t.tick(true, 1.0, true), Ok(true));
    }

    #[test]
    fn a_saved_book_is_never_due() {
        assert_eq!(Timer::default().tick(false, 1000.0, true), Ok(false));
    }

    #[test]
    fn waits_before_retrying_a_failed_save() {
        let mut t = Timer::default();
        t.tick(true, 0.0, false).ok();
        t.failed(10.0);
        assert_eq!(t.tick(true, 11.0, true), Err(RETRY_SECS - 1.0));
        assert_eq!(t.tick(true, 10.0 + RETRY_SECS, false), Ok(true));
    }

    #[test]
    fn writes_replace_the_book_and_leave_no_temporary_file() {
        let dir = std::env::temp_dir().join(format!("wordmill-autosave-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let book = dir.join("Book.novel");

        write_atomically(&book, "first").unwrap();
        write_atomically(&book, "second").unwrap();

        assert_eq!(std::fs::read_to_string(&book).unwrap(), "second");
        assert!(!dir.join("Book.novel.saving").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
