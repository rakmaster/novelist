//! Saved versions of a book ("manuscript versions").
//!
//! Versions live in a `<book> versions` folder beside the `.novel` file. Each
//! version is a complete `.novel` file that opens on its own, and
//! `index.json` lists them with a name, time and word count so the History
//! view doesn't have to read every file. If the index is missing or damaged
//! it is rebuilt from the files.
//!
//! Automatic versions keep the book as it was on disk before the first save
//! of each day; the newest [`KEEP_AUTOMATIC`] are kept. Named versions are
//! never deleted automatically.

use crate::model::{Book, FORMAT_VERSION, Node, NodeId, parse_book};
use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};
use similar::{Algorithm, ChangeTag, DiffOp, TextDiff};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Automatic versions kept per book.
pub const KEEP_AUTOMATIC: usize = 30;
const INDEX: &str = "index.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionInfo {
    /// File name inside the versions folder.
    pub file: String,
    /// Empty for automatic versions.
    #[serde(default)]
    pub name: String,
    /// Seconds since the Unix epoch.
    pub created: i64,
    #[serde(default)]
    pub automatic: bool,
    #[serde(default)]
    pub words: usize,
}

impl VersionInfo {
    pub fn label(&self) -> String {
        if self.name.trim().is_empty() {
            if self.automatic { "Before the day\u{2019}s first save".into() } else { "Unnamed version".into() }
        } else {
            self.name.clone()
        }
    }

    pub fn when(&self) -> String {
        match Local.timestamp_opt(self.created, 0).single() {
            Some(t) => t.format("%-d %b %Y, %H:%M").to_string(),
            None => String::new(),
        }
    }

    fn local(&self) -> Option<DateTime<Local>> {
        Local.timestamp_opt(self.created, 0).single()
    }
}

/// `<folder>/<stem> versions` for a book at `<folder>/<stem>.novel`.
pub fn dir_for(book: &Path) -> Option<PathBuf> {
    let stem = book.file_stem()?.to_string_lossy().to_string();
    Some(book.parent()?.join(format!("{stem} versions")))
}

/// Versions in `dir`, newest first. An empty list when there are none.
pub fn list(dir: &Path) -> Vec<VersionInfo> {
    let mut v = read_index(dir).unwrap_or_else(|| rebuild_index(dir));
    v.retain(|i| dir.join(&i.file).exists());
    v.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.file.cmp(&a.file)));
    v
}

fn read_index(dir: &Path) -> Option<Vec<VersionInfo>> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(INDEX)).ok()?).ok()
}

/// Read every `.novel` file in `dir` to recover the list. Names come from the
/// file name, after the timestamp.
fn rebuild_index(dir: &Path) -> Vec<VersionInfo> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let path = e.path();
        if path.extension().is_none_or(|x| x != "novel") {
            continue;
        }
        let file = e.file_name().to_string_lossy().to_string();
        let words = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| parse_book(&s).ok())
            .map_or(0, |(b, _)| b.total_word_count());
        let created = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        let stem = file.trim_end_matches(".novel");
        // "2026-12-02 101500 auto" or "2026-12-02 101500 Before the rewrite"
        let rest = stem.splitn(3, ' ').nth(2).unwrap_or("").to_string();
        let automatic = rest == "auto";
        out.push(VersionInfo { file, name: if automatic { String::new() } else { rest }, created, automatic, words });
    }
    out
}

fn write_index(dir: &Path, list: &[VersionInfo]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(INDEX), json).map_err(|e| e.to_string())
}

/// A file-name-safe version name.
fn file_safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { ' ' })
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect()
}

/// Store `json` (a whole book) as a new version.
fn store(dir: &Path, json: &str, name: &str, automatic: bool, words: usize, now: i64) -> Result<VersionInfo, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let stamp = Local
        .timestamp_opt(now, 0)
        .single()
        .map_or_else(|| now.to_string(), |t| t.format("%Y-%m-%d %H%M%S").to_string());
    let label = if automatic { "auto".to_string() } else { file_safe(name) };
    let label = if label.is_empty() { "version".to_string() } else { label };
    let mut file = format!("{stamp} {label}.novel");
    let mut n = 2;
    while dir.join(&file).exists() {
        file = format!("{stamp} {label} {n}.novel");
        n += 1;
    }
    std::fs::write(dir.join(&file), json).map_err(|e| format!("Could not save the version: {e}"))?;
    let info = VersionInfo { file, name: name.trim().to_string(), created: now, automatic, words };
    // Without an index, `list` rebuilds it from the files, which now
    // include this one.
    let mut all = list(dir);
    all.retain(|i| i.file != info.file);
    all.insert(0, info.clone());
    prune(dir, &mut all);
    write_index(dir, &all)?;
    Ok(info)
}

/// Delete automatic versions beyond the newest [`KEEP_AUTOMATIC`].
fn prune(dir: &Path, all: &mut Vec<VersionInfo>) {
    let mut autos = 0;
    all.retain(|v| {
        if !v.automatic {
            return true;
        }
        autos += 1;
        if autos <= KEEP_AUTOMATIC {
            return true;
        }
        let _ = std::fs::remove_file(dir.join(&v.file));
        false
    });
}

pub fn now() -> i64 {
    Local::now().timestamp()
}

/// Save `book` (as it is in memory) as a named version.
pub fn save_named(dir: &Path, book: &Book, name: &str) -> Result<VersionInfo, String> {
    save_at(dir, book, name, false, now())
}

/// Save `book` as a version made at `time`; used directly by screenshot mode.
pub fn save_at(dir: &Path, book: &Book, name: &str, automatic: bool, time: i64) -> Result<VersionInfo, String> {
    let mut b = book.clone();
    b.format_version = FORMAT_VERSION;
    let json = serde_json::to_string_pretty(&b).map_err(|e| e.to_string())?;
    store(dir, &json, name, automatic, book.total_word_count(), time)
}

/// Before the first save of the day, keep the file as it is on disk as an
/// automatic version. Does nothing if there is no file yet or today already
/// has one. Returns the version made, if any.
pub fn auto_before_save(book_path: &Path, now: i64) -> Result<Option<VersionInfo>, String> {
    let Some(dir) = dir_for(book_path) else { return Ok(None) };
    let Ok(json) = std::fs::read_to_string(book_path) else { return Ok(None) };
    let today = Local.timestamp_opt(now, 0).single().map(|t| t.date_naive());
    if list(&dir).iter().any(|v| v.automatic && v.local().map(|t| t.date_naive()) == today) {
        return Ok(None);
    }
    let words = parse_book(&json).map_or(0, |(b, _)| b.total_word_count());
    store(&dir, &json, "", true, words, now).map(Some)
}

pub fn load(dir: &Path, v: &VersionInfo) -> Result<Book, String> {
    let json = std::fs::read_to_string(dir.join(&v.file)).map_err(|e| format!("Could not read the version: {e}"))?;
    parse_book(&json).map(|(b, _)| b)
}

pub fn delete(dir: &Path, v: &VersionInfo) -> Result<(), String> {
    std::fs::remove_file(dir.join(&v.file)).map_err(|e| e.to_string())?;
    let mut all = list(dir);
    all.retain(|i| i.file != v.file);
    write_index(dir, &all)
}

pub fn rename(dir: &Path, v: &VersionInfo, name: &str) -> Result<(), String> {
    let mut all = list(dir);
    for i in all.iter_mut().filter(|i| i.file == v.file) {
        i.name = name.trim().to_string();
        i.automatic = false;
    }
    write_index(dir, &all)
}

// ---------- comparing ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Same,
    Changed,
    /// Only in the current book.
    Added,
    /// Only in the saved version.
    Removed,
}

#[derive(Clone, Debug)]
pub struct SectionDiff {
    pub id: NodeId,
    /// Current title, or the version's for removed sections.
    pub title: String,
    pub old_title: Option<String>,
    pub status: Status,
    /// Its place in the outline changed.
    pub moved: bool,
    pub words_added: usize,
    pub words_removed: usize,
    /// Word-level diff of the section text, old to new.
    pub text: Vec<(ChangeTag, String)>,
    /// Synopsis changed.
    pub synopsis_changed: bool,
}

impl SectionDiff {
    pub fn differs(&self) -> bool {
        self.status != Status::Same || self.moved
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub changed: usize,
    pub added: usize,
    pub removed: usize,
    pub moved: usize,
    pub words_added: usize,
    pub words_removed: usize,
}

pub fn summarize(diffs: &[SectionDiff]) -> Summary {
    let mut s = Summary::default();
    for d in diffs {
        match d.status {
            Status::Changed => s.changed += 1,
            Status::Added => s.added += 1,
            Status::Removed => s.removed += 1,
            Status::Same => {}
        }
        s.moved += usize::from(d.moved);
        s.words_added += d.words_added;
        s.words_removed += d.words_removed;
    }
    s
}

/// Word-level diff, keeping whitespace with the words so the pieces join
/// back into the original text.
pub fn word_diff(old: &str, new: &str) -> Vec<(ChangeTag, String)> {
    let diff = TextDiff::configure().algorithm(Algorithm::Patience).diff_words(old, new);
    let mut out: Vec<(ChangeTag, String)> = Vec::new();
    for c in diff.iter_all_changes() {
        let v = c.value();
        match out.last_mut() {
            Some((tag, s)) if *tag == c.tag() => s.push_str(v),
            _ => out.push((c.tag(), v.to_string())),
        }
    }
    out
}

/// A word diff split into paragraphs (at line breaks), each marked as
/// changed or not, so long unchanged stretches can be folded away.
pub fn paragraphs(parts: &[(ChangeTag, String)]) -> Vec<(bool, Vec<(ChangeTag, String)>)> {
    let mut out: Vec<(bool, Vec<(ChangeTag, String)>)> = vec![(false, Vec::new())];
    for (tag, s) in parts {
        let mut pieces = s.split('\n').peekable();
        while let Some(piece) = pieces.next() {
            let cur = out.last_mut().unwrap();
            if !piece.is_empty() {
                cur.1.push((*tag, piece.to_string()));
                cur.0 |= *tag != ChangeTag::Equal && !piece.trim().is_empty();
            }
            if pieces.peek().is_some() {
                // A deleted or inserted line break changes both paragraphs.
                if *tag != ChangeTag::Equal {
                    cur.0 = true;
                }
                out.push((*tag != ChangeTag::Equal, Vec::new()));
            }
        }
    }
    out.retain(|(changed, p)| *changed || p.iter().any(|(_, s)| !s.trim().is_empty()));
    out
}

fn count_words(parts: &[(ChangeTag, String)], tag: ChangeTag) -> usize {
    parts.iter().filter(|(t, _)| *t == tag).map(|(_, s)| s.split_whitespace().count()).sum()
}

/// Every section in either book, in the current outline order, with removed
/// sections placed after the section they followed in the old version.
pub fn compare(old: &Book, new: &Book) -> Vec<SectionDiff> {
    let old_ids: Vec<NodeId> = old.flatten().into_iter().map(|(id, _, _)| id).collect();
    let new_ids: Vec<NodeId> = new.flatten().into_iter().map(|(id, _, _)| id).collect();
    let old_parent = parents(old);
    let new_parent = parents(new);

    // Sections present in both whose order changed: the ones the diff of the
    // shared id sequences can't keep in place.
    let shared_old: Vec<NodeId> = old_ids.iter().copied().filter(|id| new_parent.contains_key(id)).collect();
    let shared_new: Vec<NodeId> = new_ids.iter().copied().filter(|id| old_parent.contains_key(id)).collect();
    let mut reordered: std::collections::HashSet<NodeId> = std::collections::HashSet::new();
    for op in similar::capture_diff_slices(Algorithm::Myers, &shared_old, &shared_new) {
        if let DiffOp::Insert { new_index, new_len, .. } | DiffOp::Replace { new_index, new_len, .. } = op {
            reordered.extend(shared_new[new_index..new_index + new_len].iter().copied());
        }
    }

    let diff_of = |id: NodeId| -> SectionDiff {
        let (o, n) = (old.find(id), new.find(id));
        let text = word_diff(o.map_or("", |n| &n.body), n.map_or("", |n| &n.body));
        let status = match (o, n) {
            (None, _) => Status::Added,
            (_, None) => Status::Removed,
            (Some(o), Some(n)) if o.body != n.body || o.title != n.title || o.synopsis != n.synopsis => Status::Changed,
            _ => Status::Same,
        };
        let moved = o.is_some()
            && n.is_some()
            && (old_parent.get(&id) != new_parent.get(&id) || reordered.contains(&id));
        SectionDiff {
            id,
            title: n.or(o).map(|n| n.title.clone()).unwrap_or_default(),
            old_title: o.zip(n).filter(|(o, n)| o.title != n.title).map(|(o, _)| o.title.clone()),
            status,
            moved,
            words_added: count_words(&text, ChangeTag::Insert),
            words_removed: count_words(&text, ChangeTag::Delete),
            synopsis_changed: o.zip(n).is_some_and(|(o, n)| o.synopsis != n.synopsis),
            text,
        }
    };

    let mut out: Vec<SectionDiff> = new_ids.iter().map(|&id| diff_of(id)).collect();
    // Removed sections go after their old predecessor (or first).
    for (i, &id) in old_ids.iter().enumerate() {
        if new_parent.contains_key(&id) {
            continue;
        }
        let after = old_ids[..i].iter().rev().find_map(|p| out.iter().position(|d| d.id == *p));
        let at = after.map_or(0, |p| p + 1);
        out.insert(at, diff_of(id));
    }
    out
}

/// Parent of every section (`None` for top-level ones).
fn parents(book: &Book) -> HashMap<NodeId, Option<NodeId>> {
    fn walk(nodes: &[Node], parent: Option<NodeId>, out: &mut HashMap<NodeId, Option<NodeId>>) {
        for n in nodes {
            out.insert(n.id, parent);
            walk(&n.children, Some(n.id), out);
        }
    }
    let mut out = HashMap::new();
    walk(&book.roots, None, &mut out);
    out
}

/// Bring one section back from `old` into `book`: its text, title, synopsis,
/// kind and audio notes. A section that has since been removed is put back
/// under its old parent (or at the end) without its old children. Returns
/// false if the version doesn't have it.
pub fn restore_section(book: &mut Book, old: &Book, id: NodeId) -> bool {
    let Some(o) = old.find(id) else { return false };
    if let Some(n) = book.find_mut(id) {
        n.title = o.title.clone();
        n.synopsis = o.synopsis.clone();
        n.body = o.body.clone();
        n.kind = o.kind;
        n.audio_speakers = o.audio_speakers.clone();
        n.audio_edits = o.audio_edits.clone();
        n.audio_section = o.audio_section.clone();
        return true;
    }
    let mut node = o.clone();
    node.children.clear();
    node.audio = None;
    // Put it back after the section it followed in the version, if that
    // section is still here; otherwise at the end of its old parent.
    let old_parent = parents(old).get(&id).copied().flatten().filter(|p| book.find(*p).is_some());
    let siblings: Vec<NodeId> = match old_parent.and_then(|p| old.find(p)) {
        Some(p) => p.children.iter().map(|c| c.id).collect(),
        None => old.roots.iter().map(|c| c.id).collect(),
    };
    let pos = siblings.iter().position(|s| *s == id).unwrap_or(0);
    let before = siblings[..pos].iter().rev().find(|s| book.find(**s).is_some()).copied();
    book.insert_node(old_parent, before, node)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wordmill-versions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn book() -> (Book, NodeId, NodeId, NodeId) {
        let mut b = Book::default();
        b.roots.clear();
        let a = b.add_child(None, "One").unwrap();
        let c = b.add_child(None, "Two").unwrap();
        let d = b.add_child(None, "Three").unwrap();
        b.find_mut(a).unwrap().body = "The rain fell on the roofs.".into();
        b.find_mut(c).unwrap().body = "She ran.".into();
        b.find_mut(d).unwrap().body = "The end.".into();
        (b, a, c, d)
    }

    #[test]
    fn named_versions_are_listed_and_load() {
        let dir = temp_dir("named");
        let (b, a, ..) = book();
        let v = save_named(&dir, &b, "First draft: done!").unwrap();
        assert_eq!(v.name, "First draft: done!");
        assert!(v.file.ends_with(" First draft done.novel"), "{}", v.file);
        let all = list(&dir);
        assert_eq!(all, vec![v.clone()]);
        assert_eq!(load(&dir, &v).unwrap().find(a).unwrap().body, "The rain fell on the roofs.");
        rename(&dir, &v, "Draft 1").unwrap();
        assert_eq!(list(&dir)[0].label(), "Draft 1");
        delete(&dir, &list(&dir)[0]).unwrap();
        assert!(list(&dir).is_empty());
    }

    #[test]
    fn index_is_rebuilt_from_the_files() {
        let dir = temp_dir("rebuild");
        let (b, ..) = book();
        save_named(&dir, &b, "Kept").unwrap();
        std::fs::remove_file(dir.join(INDEX)).unwrap();
        let all = list(&dir);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Kept");
        assert_eq!(all[0].words, b.total_word_count());
    }

    #[test]
    fn automatic_versions_once_a_day_and_pruned() {
        let dir = temp_dir("auto");
        let path = dir.join("Book.novel");
        let (b, ..) = book();
        // No file yet: nothing to keep.
        assert_eq!(auto_before_save(&path, 1_000_000).unwrap(), None);
        std::fs::write(&path, serde_json::to_string(&b).unwrap()).unwrap();
        let day = 86_400;
        let t0 = Local.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap().timestamp();
        assert!(auto_before_save(&path, t0).unwrap().is_some());
        assert_eq!(auto_before_save(&path, t0 + 60).unwrap(), None, "one per day");
        let vdir = dir_for(&path).unwrap();
        save_named(&vdir, &b, "Named").unwrap();
        for i in 1..=KEEP_AUTOMATIC as i64 + 5 {
            assert!(auto_before_save(&path, t0 + i * day).unwrap().is_some());
        }
        let all = list(&vdir);
        assert_eq!(all.iter().filter(|v| v.automatic).count(), KEEP_AUTOMATIC);
        assert!(all.iter().any(|v| v.name == "Named"), "named versions are never pruned");
        let files = std::fs::read_dir(&vdir).unwrap().filter(|e| {
            e.as_ref().unwrap().path().extension().is_some_and(|x| x == "novel")
        });
        assert_eq!(files.count(), KEEP_AUTOMATIC + 1);
    }

    #[test]
    fn compare_finds_changes_additions_removals_and_moves() {
        let (old, a, c, d) = book();
        let mut new = old.clone();
        new.find_mut(a).unwrap().body = "The cold rain fell on the roofs.".into();
        new.remove(c);
        let e = new.add_child(None, "Four").unwrap();
        new.find_mut(e).unwrap().body = "New words here.".into();
        new.move_up(d); // Three before One? only one step: [One, Three, Four] -> [Three, One, Four]
        let diffs = compare(&old, &new);
        let by_id = |id| diffs.iter().find(|x| x.id == id).unwrap();
        assert_eq!(by_id(a).status, Status::Changed);
        assert_eq!((by_id(a).words_added, by_id(a).words_removed), (1, 0));
        assert_eq!(by_id(c).status, Status::Removed);
        assert_eq!(by_id(e).status, Status::Added);
        assert_eq!(by_id(e).words_added, 3);
        assert!(by_id(d).moved || by_id(a).moved);
        let s = summarize(&diffs);
        assert_eq!((s.changed, s.added, s.removed), (1, 1, 1));
        // Removed "Two" sits after "One", which it followed.
        let order: Vec<_> = diffs.iter().map(|x| x.title.as_str()).collect();
        let one = order.iter().position(|t| *t == "One").unwrap();
        assert_eq!(order[one + 1], "Two");
        // Same books: nothing differs.
        assert!(compare(&old, &old).iter().all(|x| !x.differs()));
    }

    #[test]
    fn word_diff_rebuilds_both_texts() {
        let parts = word_diff("a quick brown fox", "a slow brown dog");
        let old: String = parts.iter().filter(|(t, _)| *t != ChangeTag::Insert).map(|(_, s)| s.as_str()).collect();
        let new: String = parts.iter().filter(|(t, _)| *t != ChangeTag::Delete).map(|(_, s)| s.as_str()).collect();
        assert_eq!((old.as_str(), new.as_str()), ("a quick brown fox", "a slow brown dog"));
    }

    #[test]
    fn paragraphs_mark_only_the_changed_ones() {
        let parts = word_diff("One stays.\nTwo goes here.\nThree stays.", "One stays.\nTwo went here.\nThree stays.");
        let p = paragraphs(&parts);
        let flags: Vec<bool> = p.iter().map(|(c, _)| *c).collect();
        assert_eq!(flags, [false, true, false]);
        let text = |i: usize| p[i].1.iter().map(|(_, s)| s.as_str()).collect::<String>();
        assert_eq!(text(0), "One stays.");
    }

    #[test]
    fn restore_section_brings_back_text_and_removed_sections() {
        let (old, a, c, _) = book();
        let mut cur = old.clone();
        cur.find_mut(a).unwrap().body = "Rewritten.".into();
        cur.remove(c);
        assert!(restore_section(&mut cur, &old, a));
        assert_eq!(cur.find(a).unwrap().body, "The rain fell on the roofs.");
        assert!(restore_section(&mut cur, &old, c));
        let order: Vec<_> = cur.roots.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(order, ["One", "Two", "Three"]);
        assert!(!restore_section(&mut cur, &old, 9999));
    }
}
