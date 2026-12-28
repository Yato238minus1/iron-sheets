use crate::docs::Doc;
use crate::editor::buffer::LineIndex;
use crate::i18n::{Lang, fill, tr, trn};
use crate::state::StatusMsg;
use iron_sheets_core::index::IndexStatus;
use std::borrow::Cow;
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

#[derive(Default)]
pub struct StatusBarModel {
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

    pub fn position_text(&self) -> &str {
        &self.pos_text
    }

    pub fn ln_col(&self) -> (usize, usize) {
        self.ln_col
    }

    pub fn counts_text(&self) -> &str {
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
