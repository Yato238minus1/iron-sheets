use crate::docs::Doc;
use crate::editor::buffer::LineIndex;
use crate::editor::selection::Sel;
use crate::i18n::{Lang, fill, tr, trn};
use crate::state::StatusMsg;
use iron_sheets_core::index::IndexStatus;
use std::borrow::Cow;
use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocBadge {
    ReadOnly,
    SaveFailed,
    Saving,
    Unsaved,
    Saved,
    Draft,
}

impl DocBadge {
    pub fn of(doc: &Doc) -> DocBadge {
        if doc.read_only {
            DocBadge::ReadOnly
        } else if doc.save_error.is_some() {
            DocBadge::SaveFailed
        } else if doc.is_dirty() {
            DocBadge::Unsaved
        } else {
            DocBadge::Saved
        }
    }

    pub fn of_note(doc: &Doc, untitled: bool) -> DocBadge {
        match DocBadge::of(doc) {
            DocBadge::Saved | DocBadge::Unsaved if untitled => DocBadge::Draft,
            b => b,
        }
    }

    pub fn saving(self, in_flight: bool) -> DocBadge {
        match self {
            DocBadge::Saved | DocBadge::Unsaved | DocBadge::Draft if in_flight => DocBadge::Saving,
            b => b,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            DocBadge::ReadOnly => tr("Read-only"),
            DocBadge::SaveFailed => tr("Save failed"),
            DocBadge::Saving => tr("Saving…"),
            DocBadge::Unsaved => tr("Unsaved"),
            DocBadge::Saved => tr("Saved"),
            DocBadge::Draft => tr("Draft"),
        }
    }

    pub fn is_error(self) -> bool {
        self == DocBadge::SaveFailed
    }
}

pub fn message_text(m: &StatusMsg) -> Cow<'_, str> {
    if m.error {
        Cow::Owned(fill(tr("Error: {message}"), &[("message", &m.text)]))
    } else {
        Cow::Borrowed(m.text.as_str())
    }
}

pub const WATCH_LIMIT_LABEL: &str = crate::tr_noop!("File watching limit reached");
pub const WATCH_LIMIT_TIP: &str =
    crate::tr_noop!("Some changes go unnoticed: raise fs.inotify.max_user_watches, then Rescan");

pub fn activity_text(
    link_pending: bool,
    typst: Option<&'static str>,
    syntax_loading: bool,
) -> Option<&'static str> {
    if link_pending {
        Some(tr("Opening link…"))
    } else if typst.is_some() {
        typst
    } else if syntax_loading {
        Some(tr("Loading syntax highlighting…"))
    } else {
        None
    }
}

pub fn line_col(text: &str, lines: &LineIndex, cursor: usize) -> (usize, usize) {
    let cur = crate::editor::floor_boundary(text, cursor);
    let ln = lines.line_of(cur);
    (ln + 1, text[lines.start_of(ln)..cur].chars().count() + 1)
}

const SELECTION_STEP: usize = 256 * 1024;

#[derive(Default)]
struct Selected {
    ranges: Vec<Range<usize>>,
    at: (usize, usize),
    words: usize,
    chars: usize,
    text: String,
}

#[derive(Default)]
pub struct StatusBarModel {
    selected: Selected,
    lang: Option<Lang>,
    path: PathBuf,
    version: u64,
    words: usize,
    chars: usize,
    counts_text: String,
    cursor_key: (usize, u64),
    ln_col: (usize, usize),
    pos_text: String,
    index_key: Option<IndexStatus>,
    index_text: String,
}

impl StatusBarModel {
    pub fn update(&mut self, path: &Path, doc: &mut Doc, cursor_start: Option<usize>) {
        self.sync_lang();
        let version = doc.version;
        if self.path != path || self.version != version {
            self.path = path.to_path_buf();
            self.version = version;
            (self.words, self.chars) = doc.counts();
            self.counts_text = format!(
                "{}, {}",
                trn("{n} word", "{n} words", self.words),
                trn("{n} char", "{n} chars", self.chars)
            );
            self.cursor_key = (usize::MAX, 0);
            self.selected = Selected::default();
        }
        let cur = cursor_start.unwrap_or(0);
        if self.cursor_key != (cur, version) {
            self.cursor_key = (cur, version);
            let (text, lines) = doc.text_and_lines();
            self.ln_col = line_col(text, lines, cur);
            self.pos_text = fill(
                tr("Ln {line}, Col {col}"),
                &[
                    ("line", &self.ln_col.0.to_string()),
                    ("col", &self.ln_col.1.to_string()),
                ],
            );
        }
    }

    pub fn update_selection(&mut self, doc: &Doc, sel: &[Sel]) -> bool {
        let live = || sel.iter().filter(|s| !s.is_empty()).map(Sel::range);
        let s = &mut self.selected;
        if !s.ranges.iter().cloned().eq(live()) {
            *s = Selected {
                ranges: live().collect(),
                ..Default::default()
            };
        }
        if s.ranges.is_empty() || !s.text.is_empty() {
            return false;
        }
        if s.ranges.len() == 1 && s.ranges[0] == (0..doc.text.len()) {
            (s.words, s.chars) = (self.words, self.chars);
        } else {
            let text = doc.text.as_str();
            let floor = |at| crate::editor::floor_boundary(text, at);
            let mut budget = SELECTION_STEP;
            while let Some(r) = s.ranges.get(s.at.0) {
                let (first, end) = (floor(r.start), floor(r.end));
                let from = first.max(s.at.1);
                let to = floor(end.min(from + budget));
                if to <= from && from < end {
                    return true;
                }
                let part = &text[from..to];
                let (words, chars) = crate::docs::count_text(part);
                let split = from > first
                    && !text[..from].ends_with(char::is_whitespace)
                    && !part.starts_with(char::is_whitespace);
                s.words += words - usize::from(split);
                s.chars += chars;
                budget -= to - from;
                if to < end {
                    s.at.1 = to;
                    return true;
                }
                s.at = (s.at.0 + 1, 0);
            }
        }
        let (words, chars) = (s.words.to_string(), s.chars.to_string());
        s.text = format!(
            "{}, {}",
            fill(
                &trn("{sel} of {n} word", "{sel} of {n} words", self.words),
                &[("sel", &words)]
            ),
            fill(
                &trn("{sel} of {n} char", "{sel} of {n} chars", self.chars),
                &[("sel", &chars)]
            )
        );
        false
    }

    pub fn position_text(&self) -> &str {
        &self.pos_text
    }

    pub fn ln_col(&self) -> (usize, usize) {
        self.ln_col
    }

    pub fn counts_text(&self) -> &str {
        if !self.selected.text.is_empty() {
            return &self.selected.text;
        }
        &self.counts_text
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.words, self.chars)
    }

    fn sync_lang(&mut self) {
        let lang = Some(crate::i18n::current());
        if self.lang != lang {
            self.lang = lang;
            self.path = PathBuf::new();
            self.index_key = None;
        }
    }

    pub fn index_text(&mut self, st: IndexStatus) -> &str {
        self.sync_lang();
        if self.index_key != Some(st) {
            self.index_key = Some(st);
            self.index_text = if st.failed {
                tr("index failed: Rescan").to_string()
            } else if st.scanning {
                trn(
                    "indexing... ({n} file)",
                    "indexing... ({n} files)",
                    st.files as usize,
                )
            } else {
                trn("{n} note", "{n} notes", st.notes as usize)
            };
        }
        &self.index_text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docs::DocStore;

    fn doc(text: &str) -> (tempfile::TempDir, PathBuf, DocStore) {
        let d = tempfile::tempdir().expect("tempdir");
        let p = d.path().join("n.md");
        std::fs::write(&p, text).expect("write");
        let mut s = DocStore::default();
        s.open(&p).expect("open");
        (d, p, s)
    }

    #[test]
    fn counts_and_position() {
        let (_d, p, mut s) = doc("hello wörld\nsecond line here\n");
        let mut m = StatusBarModel::default();
        m.update(&p, s.get_mut(&p).expect("doc"), Some(0));
        assert_eq!(m.counts_text(), "5 words, 29 chars");
        assert_eq!(m.position_text(), "Ln 1, Col 1");
        m.update(&p, s.get_mut(&p).expect("doc"), Some(14));
        assert_eq!(m.position_text(), "Ln 2, Col 2");
        m.update(&p, s.get_mut(&p).expect("doc"), Some(8));
        assert_eq!(m.ln_col(), (1, 8));
        s.get_mut(&p).expect("doc").apply_edit(0..0, "x ");
        m.update(&p, s.get_mut(&p).expect("doc"), None);
        assert_eq!(m.counts(), (6, 31));
        assert_eq!(m.position_text(), "Ln 1, Col 1");
    }

    fn line_col_scan(text: &str, cursor: usize) -> (usize, usize) {
        let upto = &text[..crate::editor::floor_boundary(text, cursor)];
        (
            upto.matches('\n').count() + 1,
            upto.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1,
        )
    }

    #[test]
    fn line_col_matches_the_scan() {
        for text in [
            "",
            "a",
            "\n",
            "\n\n",
            "ab\r\ncd\r\n",
            "hé wörld\n日本語\n\nlast 🦀 line",
            "x\ny\n",
        ] {
            let idx = LineIndex::new(text);
            for cur in 0..=text.len() + 2 {
                assert_eq!(
                    line_col(text, &idx, cur),
                    line_col_scan(text, cur),
                    "{text:?} at {cur}"
                );
            }
        }
    }

    #[test]
    fn counts_are_cached_per_path_and_version() {
        let (_d, p, mut s) = doc("a b c");
        let mut m = StatusBarModel::default();
        m.update(&p, s.get_mut(&p).expect("doc"), Some(0));
        let ptr = m.counts_text().as_ptr();
        m.update(&p, s.get_mut(&p).expect("doc"), Some(0));
        assert_eq!(
            ptr,
            m.counts_text().as_ptr(),
            "no rebuild when nothing changed"
        );
    }

    #[test]
    fn selection_counts_beside_the_totals() {
        let (_d, p, mut s) = doc("one two three\nfour five");
        let mut m = StatusBarModel::default();
        m.update(&p, s.get_mut(&p).expect("doc"), Some(0));
        let d = s.get(&p).expect("doc");
        assert!(!m.update_selection(d, &[Sel::new(0, 0)]));
        assert_eq!(m.counts_text(), "5 words, 23 chars");
        assert!(!m.update_selection(d, &[Sel::new(13, 4)]));
        assert_eq!(m.counts_text(), "2 of 5 words, 9 of 23 chars");
        let ptr = m.counts_text().as_ptr();
        assert!(!m.update_selection(d, &[Sel::new(13, 4)]));
        assert_eq!(ptr, m.counts_text().as_ptr());
        assert!(!m.update_selection(d, &[Sel::new(0, 3), Sel::new(14, 18)]));
        assert_eq!(m.counts_text(), "2 of 5 words, 7 of 23 chars");
        assert!(!m.update_selection(d, &[Sel::new(0, 999)]));
        assert_eq!(m.counts_text(), "5 of 5 words, 23 of 23 chars");
        s.get_mut(&p).expect("doc").apply_edit(0..0, "zero ");
        m.update(&p, s.get_mut(&p).expect("doc"), Some(0));
        assert_eq!(m.counts_text(), "6 words, 28 chars");
    }

    #[test]
    fn a_large_selection_is_counted_over_several_frames() {
        let text = "wörd ".repeat(200_000);
        let (_d, p, mut s) = doc(&text);
        let mut m = StatusBarModel::default();
        m.update(&p, s.get_mut(&p).expect("doc"), Some(0));
        let d = s.get(&p).expect("doc");
        let part = &[Sel::new(2, d.text.len() - 1)];
        let mut frames = 1;
        while m.update_selection(d, part) {
            assert_eq!(m.counts_text(), "200000 words, 1000000 chars");
            frames += 1;
        }
        assert_eq!(frames, d.text.len().div_ceil(SELECTION_STEP));
        let (words, chars) = crate::docs::count_text(&d.text[1..d.text.len() - 1]);
        assert_eq!(
            m.counts_text(),
            format!("{words} of 200000 words, {chars} of 1000000 chars")
        );
        assert!(!m.update_selection(d, &[Sel::new(0, d.text.len())]));
        assert!(m.counts_text().starts_with("200000 of 200000 words"));
    }

    #[test]
    fn badges() {
        let (_d, p, mut s) = doc("x");
        assert_eq!(DocBadge::of(s.get(&p).expect("doc")), DocBadge::Saved);
        s.get_mut(&p).expect("doc").apply_edit(0..0, "y");
        assert_eq!(DocBadge::of(s.get(&p).expect("doc")), DocBadge::Unsaved);
        assert_eq!(
            DocBadge::of_note(s.get(&p).expect("doc"), true),
            DocBadge::Draft
        );
        assert_eq!(
            DocBadge::of_note(s.get(&p).expect("doc"), false),
            DocBadge::Unsaved
        );
        let b = DocBadge::of(s.get(&p).expect("doc"));
        assert_eq!(b.saving(true).text(), "Saving…");
        assert_eq!(b.saving(false), b);
        s.get_mut(&p).expect("doc").save_error = Some("nope".into());
        assert_eq!(
            DocBadge::of(s.get(&p).expect("doc")).saving(true),
            DocBadge::SaveFailed
        );
        let b = DocBadge::of(s.get(&p).expect("doc"));
        assert_eq!(
            (b, b.text(), b.is_error()),
            (DocBadge::SaveFailed, "Save failed", true)
        );
        s.get_mut(&p).expect("doc").read_only = true;
        assert_eq!(DocBadge::of(s.get(&p).expect("doc")).text(), "Read-only");
    }

    #[test]
    fn activity_priority() {
        assert_eq!(activity_text(false, None, false), None);
        assert_eq!(
            activity_text(false, None, true),
            Some("Loading syntax highlighting…")
        );
        assert_eq!(
            activity_text(false, Some("Loading Typst fonts…"), true),
            Some("Loading Typst fonts…")
        );
        assert_eq!(
            activity_text(true, Some("Loading Typst fonts…"), true),
            Some("Opening link…")
        );
    }

    #[test]
    fn index_and_message_text() {
        let mut m = StatusBarModel::default();
        assert_eq!(
            m.index_text(IndexStatus {
                scanning: true,
                files: 12,
                notes: 3,
                ..Default::default()
            }),
            "indexing... (12 files)"
        );
        assert_eq!(
            m.index_text(IndexStatus {
                scanning: false,
                files: 12,
                notes: 3,
                last_scan_ms: 1.0,
                ..Default::default()
            }),
            "3 notes"
        );
        assert_eq!(
            m.index_text(IndexStatus {
                failed: true,
                ..Default::default()
            }),
            "index failed: Rescan"
        );
        let now = std::time::Instant::now();
        let ok = StatusMsg {
            text: "saved".into(),
            error: false,
            until: now,
            action: None,
            note: None,
        };
        let bad = StatusMsg {
            text: "boom".into(),
            error: true,
            until: now,
            action: None,
            note: None,
        };
        assert_eq!(message_text(&ok), "saved");
        assert!(matches!(message_text(&ok), Cow::Borrowed(_)));
        assert_eq!(message_text(&bad), "Error: boom");
    }
}
