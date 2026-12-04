//! Lightweight Markdown-style inline formatting stored directly in chapter text:
//! `**bold**`, `*italic*`, `__underline__`, `#`/`##`/`###` heading lines,
//! `-`/`1.` list lines, and `[[inline notes]]` that are the writer's own and
//! never print, export or count as words.

use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub heading: u8,
    /// True for list item lines.
    pub list: bool,
    /// True for the formatting characters themselves (shown dimmed).
    pub marker: bool,
    /// Inside an inline note, `[[...]]`, brackets included.
    pub note: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Unordered,
    Ordered,
}

/// Split `text` into consecutive styled byte ranges covering the whole string.
pub fn spans(text: &str) -> Vec<(Range<usize>, Style)> {
    let mut out: Vec<(Range<usize>, Style)> = Vec::new();
    let mut push = |range: Range<usize>, style: Style| {
        if range.is_empty() {
            return;
        }
        if let Some((r, s)) = out.last_mut()
            && *s == style && r.end == range.start {
                r.end = range.end;
                return;
            }
        out.push((range, style));
    };

    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let heading = heading_level(line);
        let list = list_marker(line);
        let base = Style {
            heading,
            list: list.is_some(),
            ..Style::default()
        };
        let mut cur = base;
        let mut i = 0;
        if heading > 0 {
            let n = heading as usize + 1;
            push(line_start..line_start + n, Style { marker: true, ..base });
            i = n;
        } else if let Some((_, n)) = list {
            push(line_start..line_start + n, Style { marker: true, ..base });
            i = n;
        }
        let bytes = line.as_bytes();
        let mut seg_start = i;
        while i < bytes.len() {
            let rest = &bytes[i..];
            if rest.starts_with(NOTE_OPEN.as_bytes()) {
                // A note runs to its `]]`, or to the end of the line while
                // it's still being typed. Formatting inside it is left alone.
                push(line_start + seg_start..line_start + i, cur);
                let body = i + NOTE_OPEN.len();
                let close = line[body..].find(NOTE_CLOSE).map(|p| body + p);
                let end = close.unwrap_or(line.trim_end_matches(['\n', '\r']).len().max(body));
                let note = Style { note: true, ..base };
                push(line_start + i..line_start + body, Style { marker: true, ..note });
                push(line_start + body..line_start + end, note);
                i = match close {
                    Some(c) => {
                        push(line_start + c..line_start + c + NOTE_CLOSE.len(), Style { marker: true, ..note });
                        c + NOTE_CLOSE.len()
                    }
                    None => end,
                };
                seg_start = i;
                continue;
            }
            let (len, toggle): (usize, fn(&mut Style)) = if rest.starts_with(b"**") {
                (2, |s| s.bold = !s.bold)
            } else if rest.starts_with(b"__") {
                (2, |s| s.underline = !s.underline)
            } else if rest[0] == b'*' {
                (1, |s| s.italic = !s.italic)
            } else {
                i += 1;
                continue;
            };
            push(line_start + seg_start..line_start + i, cur);
            let mut m = cur;
            m.marker = true;
            push(line_start + i..line_start + i + len, m);
            toggle(&mut cur);
            i += len;
            seg_start = i;
        }
        push(line_start + seg_start..line_start + line.len(), cur);
        line_start += line.len();
    }
    out
}

pub const NOTE_OPEN: &str = "[[";
pub const NOTE_CLOSE: &str = "]]";

/// Byte ranges of the inline notes in `text`, brackets included. A note
/// stays on its line: an unclosed `[[` runs to the end of the line.
pub fn notes(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        let mut from = 0;
        while let Some(p) = content[from..].find(NOTE_OPEN) {
            let a = from + p;
            let body = a + NOTE_OPEN.len();
            let b = content[body..].find(NOTE_CLOSE).map_or(content.len(), |q| body + q + NOTE_CLOSE.len());
            out.push(line_start + a..line_start + b);
            from = b;
        }
        line_start += line.len();
    }
    out
}

/// What a note says, without its brackets or surrounding spaces.
pub fn note_text(text: &str, range: Range<usize>) -> &str {
    let t = &text[range];
    let t = t.strip_prefix(NOTE_OPEN).unwrap_or(t);
    t.strip_suffix(NOTE_CLOSE).unwrap_or(t).trim()
}

/// True if any of `notes` overlaps `range`.
pub fn in_note(notes: &[Range<usize>], range: &Range<usize>) -> bool {
    notes.iter().any(|n| n.start < range.end && range.start < n.end)
}

/// `text` as readers see it: notes removed along with a space beside them,
/// and lines that held nothing but notes dropped altogether.
pub fn strip_notes(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains(NOTE_OPEN) {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (content, ending) = line.split_at(line.trim_end_matches(['\n', '\r']).len());
        let ranges = notes(content);
        if ranges.is_empty() {
            out.push_str(line);
            continue;
        }
        let mut kept = String::with_capacity(content.len());
        let mut at = 0;
        for r in ranges {
            kept.push_str(&content[at..r.start]);
            at = r.end;
            // "said [[x]] hi" -> "said hi"; "[[x]] He" -> "He".
            if kept.ends_with(' ') || kept.trim().is_empty() {
                while content[at..].starts_with(' ') {
                    at += 1;
                }
            }
            // "said [[x]]." -> "said."
            if content[at..].starts_with(['.', ',', ';', ':', '!', '?', ')', '\u{201D}']) {
                kept.truncate(kept.trim_end_matches(' ').len());
            }
        }
        kept.push_str(&content[at..]);
        let kept = kept.trim_end();
        // Nothing left but markers: a note-only line, heading or list item.
        if kept.trim_matches(|c: char| c == ' ' || c == '#' || c == '-' || c == '*').is_empty() {
            continue;
        }
        out.push_str(kept);
        out.push_str(ending);
    }
    out.into()
}

fn heading_level(line: &str) -> u8 {
    for (n, p) in [(3u8, "### "), (2, "## "), (1, "# ")] {
        if line.starts_with(p) {
            return n;
        }
    }
    0
}

const INDENT: &str = "    ";

fn indent_len(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// Return the list kind and byte length (including any leading indent) of a
/// `- ` or `N. ` marker.
fn list_marker(line: &str) -> Option<(ListKind, usize)> {
    let ind = indent_len(line);
    let rest = &line[ind..];
    if rest.starts_with("- ") {
        return Some((ListKind::Unordered, ind + 2));
    }
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && rest[digits..].starts_with(". ") {
        Some((ListKind::Ordered, ind + digits + 2))
    } else {
        None
    }
}

/// A line that marks a scene break: a lone `#`, or `***` / `* * *` as many
/// writers type it. The Format tab and exports draw it in the Book style.
pub fn is_scene_break(line: &str) -> bool {
    matches!(line.trim(), "#" | "***" | "* * *")
}

/// True if the line containing char position `pos` is a list item.
pub fn is_list_line(text: &str, pos: usize) -> bool {
    let b = char_to_byte(text, pos);
    let start = text[..b].rfind('\n').map_or(0, |p| p + 1);
    let end = text[b..].find('\n').map_or(text.len(), |p| b + p);
    list_marker(&text[start..end]).is_some()
}

/// Indent (or outdent) every list line touched by `sel`. Returns the new
/// char selection.
pub fn shift_list_indent(text: &mut String, sel: Range<usize>, outdent: bool) -> Range<usize> {
    let a = char_to_byte(text, sel.start);
    let b = char_to_byte(text, sel.end);
    let start = text[..a].rfind('\n').map_or(0, |p| p + 1);
    let end = text[b..].find('\n').map_or(text.len(), |p| b + p);
    let region = text[start..end].to_string();
    let mut first_delta = 0i64;
    let mut total = 0i64;
    let new_region = region
        .split('\n')
        .enumerate()
        .map(|(i, l)| {
            let (out, delta) = if list_marker(l).is_none() {
                (l.to_string(), 0)
            } else if outdent {
                let cut = if l.starts_with('\t') {
                    1
                } else {
                    l.bytes().take(INDENT.len()).take_while(|c| *c == b' ').count()
                };
                (l[cut..].to_string(), -(cut as i64))
            } else {
                (format!("{INDENT}{l}"), INDENT.len() as i64)
            };
            if i == 0 {
                first_delta = delta;
            }
            total += delta;
            out
        })
        .collect::<Vec<_>>()
        .join("\n");
    let line_start_char = byte_to_char(text, start) as i64;
    text.replace_range(start..end, &new_region);
    let s = (sel.start as i64 + first_delta).max(line_start_char) as usize;
    let e = ((sel.end as i64 + total).max(s as i64)) as usize;
    s..e
}

fn char_to_byte(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map_or(s.len(), |(b, _)| b)
}

fn byte_to_char(s: &str, b: usize) -> usize {
    s[..b].chars().count()
}

/// Normalise body text to standard manuscript conventions: no tabs or leading
/// spaces (indentation is applied by the editor), single spaces between
/// words and sentences, no trailing spaces, and no blank lines between
/// paragraphs. Scene breaks should be a lone `#` line.
pub fn clean_manuscript(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            let l = l.replace('\t', INDENT);
            let keep = if list_marker(&l).is_some() { indent_len(&l) } else { 0 };
            format!("{}{}", &l[..keep], l.split_whitespace().collect::<Vec<_>>().join(" "))
        })
        .filter(|l| !l.trim().is_empty())
        .collect();
    lines.join("\n")
}

/// Toggle an inline marker (`**`, `*`, `__`) around the char range `sel`.
/// Returns the new char selection.
pub fn toggle_inline(text: &mut String, sel: Range<usize>, marker: &str) -> Range<usize> {
    let mlen = marker.chars().count();
    let (a, b) = (char_to_byte(text, sel.start), char_to_byte(text, sel.end));
    let wrapped = a >= marker.len()
        && text[..a].ends_with(marker)
        && text[b..].starts_with(marker)
        && !(marker == "*" && (text[..a].ends_with("**") && text[b..].starts_with("**")));
    if wrapped {
        text.replace_range(b..b + marker.len(), "");
        text.replace_range(a - marker.len()..a, "");
        sel.start - mlen..sel.end - mlen
    } else {
        text.insert_str(b, marker);
        text.insert_str(a, marker);
        sel.start + mlen..sel.end + mlen
    }
}

/// Wrap the char range `sel` in a note, or unwrap the note the cursor is in.
/// With nothing selected, insert an empty note with the cursor inside.
/// Returns the new char selection.
pub fn toggle_note(text: &mut String, sel: Range<usize>) -> Range<usize> {
    let (a, b) = (char_to_byte(text, sel.start), char_to_byte(text, sel.end));
    let inside = |n: &Range<usize>| {
        let closed = text[n.clone()].ends_with(NOTE_CLOSE);
        // A bare cursor must be strictly inside, so a note just typed isn't undone.
        if a == b { n.start < a && (a < n.end || !closed) } else { n.start <= a && b <= n.end }
    };
    if let Some(n) = notes(text).into_iter().find(inside) {
        let closed = text[n.clone()].ends_with(NOTE_CLOSE) && n.len() >= NOTE_OPEN.len() + NOTE_CLOSE.len();
        let inner_start = byte_to_char(text, n.start);
        let inner_len = byte_to_char(text, n.end) - inner_start - NOTE_OPEN.len() - if closed { NOTE_CLOSE.len() } else { 0 };
        if closed {
            text.replace_range(n.end - NOTE_CLOSE.len()..n.end, "");
        }
        text.replace_range(n.start..n.start + NOTE_OPEN.len(), "");
        return inner_start..inner_start + inner_len;
    }
    // A note stays on one line.
    let b = text[a..b].find('\n').map_or(b, |p| a + p);
    let end = sel.start + text[a..b].chars().count();
    text.insert_str(b, NOTE_CLOSE);
    text.insert_str(a, NOTE_OPEN);
    let open = NOTE_OPEN.chars().count();
    sel.start + open..end + open
}

/// Set the heading level (0 = plain) of every line touched by `sel`; toggles
/// off when the first line already has that level.
pub fn toggle_heading(text: &mut String, sel: Range<usize>, level: u8) -> Range<usize> {
    let a = char_to_byte(text, sel.start);
    let b = char_to_byte(text, sel.end);
    let start = text[..a].rfind('\n').map_or(0, |p| p + 1);
    let end = text[b..].find('\n').map_or(text.len(), |p| b + p);
    let region = text[start..end].to_string();
    let first_level = heading_level(&region);
    let target = if first_level == level { 0 } else { level };

    let new_region: Vec<String> = region
        .split('\n')
        .map(|l| {
            let lv = heading_level(l);
            let body = &l[if lv > 0 { lv as usize + 1 } else { 0 }..];
            if target > 0 {
                format!("{} {}", "#".repeat(target as usize), body)
            } else {
                body.to_string()
            }
        })
        .collect();
    let new_region = new_region.join("\n");
    let new_end_char = byte_to_char(text, start) + new_region.chars().count();
    text.replace_range(start..end, &new_region);
    let s = sel.start.min(new_end_char);
    s..new_end_char.max(s)
}

/// Turn every line touched by `sel` into a list item, or remove that list
/// marker when the first non-blank line already has the requested kind.
/// Numbered lists are renumbered from 1 across the touched non-blank lines.
pub fn toggle_list(text: &mut String, sel: Range<usize>, kind: ListKind) -> Range<usize> {
    let a = char_to_byte(text, sel.start);
    let b = char_to_byte(text, sel.end);
    let start = text[..a].rfind('\n').map_or(0, |p| p + 1);
    let end = text[b..].find('\n').map_or(text.len(), |p| b + p);
    let region = text[start..end].to_string();
    let lines: Vec<&str> = region.split('\n').collect();
    let first_kind = lines
        .iter()
        .find(|l| !l.trim().is_empty())
        .and_then(|l| list_marker(l))
        .map(|(k, _)| k);
    let target = if first_kind == Some(kind) { None } else { Some(kind) };
    let mut counts: Vec<(usize, usize)> = Vec::new();

    let new_region = lines
        .iter()
        .map(|l| {
            let ind = indent_len(l);
            let indent = &l[..ind];
            let body = list_marker(l).map_or(&l[ind..], |(_, len)| &l[len..]);
            match target {
                Some(ListKind::Unordered) if lines.len() == 1 || !l.trim().is_empty() => {
                    format!("{indent}- {body}")
                }
                Some(ListKind::Ordered) if lines.len() == 1 || !l.trim().is_empty() => {
                    while counts.last().is_some_and(|c| c.0 > ind) {
                        counts.pop();
                    }
                    match counts.last_mut() {
                        Some(c) if c.0 == ind => c.1 += 1,
                        _ => counts.push((ind, 1)),
                    }
                    format!("{indent}{}. {body}", counts.last().unwrap().1)
                }
                Some(_) => (*l).to_string(),
                None => format!("{indent}{body}"),
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let new_end_char = byte_to_char(text, start) + new_region.chars().count();
    text.replace_range(start..end, &new_region);
    let s = sel.start.min(new_end_char);
    s..new_end_char.max(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inline_styles() {
        let sp = spans("a **b** *c*");
        let bold: Vec<_> = sp.iter().filter(|(_, s)| s.bold && !s.marker).collect();
        assert_eq!(bold.len(), 1);
        assert_eq!(bold[0].0, 4..5);
        assert!(sp.iter().any(|(r, s)| s.italic && !s.marker && r == &(9..10)));
    }

    #[test]
    fn spans_cover_everything() {
        let t = "# H\nsome **x** and\n*y*";
        let sp = spans(t);
        assert_eq!(sp.first().unwrap().0.start, 0);
        assert_eq!(sp.last().unwrap().0.end, t.len());
        for w in sp.windows(2) {
            assert_eq!(w[0].0.end, w[1].0.start);
        }
    }

    #[test]
    fn toggle_wraps_and_unwraps() {
        let mut t = String::from("hello world");
        let sel = toggle_inline(&mut t, 0..5, "**");
        assert_eq!(t, "**hello** world");
        assert_eq!(sel, 2..7);
        let sel = toggle_inline(&mut t, sel, "**");
        assert_eq!(t, "hello world");
        assert_eq!(sel, 0..5);
    }

    #[test]
    fn cleans_manuscript_spacing() {
        let t = "\tIndented  line.  Two spaces. \n\n\n    Next paragraph\t\n#\n\nAfter break.\n";
        assert_eq!(
            clean_manuscript(t),
            "Indented line. Two spaces.\nNext paragraph\n#\nAfter break."
        );
        assert_eq!(clean_manuscript(""), "");
    }

    #[test]
    fn heading_toggle() {
        let mut t = String::from("Title\nbody");
        toggle_heading(&mut t, 0..0, 1);
        assert_eq!(t, "# Title\nbody");
        toggle_heading(&mut t, 0..0, 2);
        assert_eq!(t, "## Title\nbody");
        toggle_heading(&mut t, 0..0, 2);
        assert_eq!(t, "Title\nbody");
    }

    #[test]
    fn list_toggle_and_conversion() {
        let mut t = String::from("one\ntwo\nthree");
        toggle_list(&mut t, 0..7, ListKind::Unordered);
        assert_eq!(t, "- one\n- two\nthree");
        toggle_list(&mut t, 0..7, ListKind::Ordered);
        assert_eq!(t, "1. one\n2. two\nthree");
        toggle_list(&mut t, 0..7, ListKind::Ordered);
        assert_eq!(t, "one\ntwo\nthree");
    }

    #[test]
    fn list_indent_and_outdent() {
        let mut t = String::from("- a\n- b");
        let sel = shift_list_indent(&mut t, 5..5, false);
        assert_eq!(t, "- a\n    - b");
        assert_eq!(sel, 9..9);
        assert!(is_list_line(&t, 9));
        shift_list_indent(&mut t, 9..9, true);
        assert_eq!(t, "- a\n- b");
        assert_eq!(clean_manuscript("- a\n\t- b\ntext  x"), "- a\n    - b\ntext x");
    }

    #[test]
    fn list_markers_are_styled() {
        let sp = spans("- bullet\n12. number");
        assert!(sp.iter().any(|(r, s)| s.list && s.marker && r == &(0..2)));
        assert!(sp.iter().any(|(r, s)| s.list && s.marker && r == &(9..13)));
    }

    #[test]
    fn notes_are_found_and_styled() {
        let t = "He **left** [[check *date*]] early.\nOpen [[unclosed";
        let n = notes(t);
        assert_eq!(n.len(), 2);
        assert_eq!(&t[n[0].clone()], "[[check *date*]]");
        assert_eq!(&t[n[1].clone()], "[[unclosed");
        assert_eq!(note_text(t, n[0].clone()), "check *date*");
        let sp = spans(t);
        // Inside the note, `*` is text, not italics.
        assert!(sp.iter().any(|(r, s)| s.note && !s.marker && !s.italic && &t[r.clone()] == "check *date*"));
        assert!(sp.iter().any(|(r, s)| s.note && s.marker && &t[r.clone()] == "]]"));
        assert!(sp.iter().any(|(r, s)| s.note && !s.marker && &t[r.clone()] == "unclosed"));
        assert!(sp.iter().any(|(r, s)| s.bold && &t[r.clone()] == "left"));
    }

    #[test]
    fn stripping_notes_leaves_clean_text() {
        assert_eq!(strip_notes("He said [[fix]] hello."), "He said hello.");
        assert_eq!(strip_notes("[[fix]] He said."), "He said.");
        assert_eq!(strip_notes("He said hello [[fix]]."), "He said hello.");
        assert_eq!(strip_notes("One.\n[[a whole line]]\nTwo."), "One.\nTwo.");
        assert_eq!(strip_notes("## [[title idea]]\nText"), "Text");
        assert_eq!(strip_notes("Plain text."), "Plain text.");
        assert_eq!(strip_notes("Keep\n#\n[[x]]"), "Keep\n#\n");
    }

    #[test]
    fn toggling_a_note() {
        let mut t = String::from("He left early.");
        let sel = toggle_note(&mut t, 3..7);
        assert_eq!(t, "He [[left]] early.");
        assert_eq!(sel, 5..9);
        let sel = toggle_note(&mut t, 6..6);
        assert_eq!(t, "He left early.");
        assert_eq!(sel, 3..7);
        let sel = toggle_note(&mut t, 14..14);
        assert_eq!(t, "He left early.[[]]");
        assert_eq!(sel, 16..16);
        // Right after a finished note, a new one starts instead.
        let mut t = String::from("A [[b]]");
        toggle_note(&mut t, 7..7);
        assert_eq!(t, "A [[b]][[]]");
    }
}
