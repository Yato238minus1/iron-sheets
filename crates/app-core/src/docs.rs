use crate::editor::buffer::LineIndex;
use crate::editor::history::History;
use crate::editor::selection::Selections;
use crate::editor::transaction::{Assoc, EditError, Origin, Transaction};
use crate::platform::Waker;
use crate::saver::{self, Done, Expect, OnDisk, SaveDone, SaveJob, Saver, hash_text};
use crossbeam_channel::TryRecvError;
use iron_sheets_core::FileKind;
use iron_sheets_core::textio::{self, LineEnding};
use rustc_hash::{FxHashMap, FxHashSet};
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub struct Applied {
    pub version: u64,
    pub select: Option<Selections>,
    pub tx: Option<Transaction>,
}

static HIGHLIGHT_BIG_PARTIAL: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

pub fn highlight_big_partial() -> bool {
    HIGHLIGHT_BIG_PARTIAL.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_highlight_big_partial(on: bool) {
    HIGHLIGHT_BIG_PARTIAL.store(on, std::sync::atomic::Ordering::Relaxed);
}

static VERSION_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn fresh_version() -> u64 {
    VERSION_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed) << 24
}

pub(crate) const MAX_TEXT_BYTES: u64 = 64 * 1024 * 1024;

fn has_text(kind: FileKind) -> bool {
    kind == FileKind::Document || !kind.is_viewed()
}

pub(crate) fn load_file(
    path: &Path,
    kind: FileKind,
    stop: &crate::prefetch::Stop,
) -> io::Result<textio::LoadedText> {
    if !kind.is_viewed() {
        return Ok(textio::load_text_bounded(path, MAX_TEXT_BYTES)?);
    }
    let mtime = std::fs::metadata(path)?.modified().ok();
    #[cfg(feature = "office")]
    let text = if kind == FileKind::Document {
        iron_sheets_core::office::document::load(path, stop)
            .map_err(|e| io::Error::other(office_error(&e)))?
    } else {
        String::new()
    };
    #[cfg(not(feature = "office"))]
    let (text, _) = (String::new(), stop);
    Ok(textio::LoadedText {
        lossy: kind == FileKind::Document,
        text,
        line_ending: LineEnding::Lf,
        bom: false,
        mtime,
    })
}

#[cfg(feature = "office")]
pub fn office_error(e: &iron_sheets_core::office::Error) -> String {
    use crate::i18n::{fill, tr};
    use iron_sheets_core::office::Error;
    match e {
        Error::Io(e) => e.to_string(),
        Error::TooLarge => tr("The file is too large to show here").into(),
        Error::Encrypted => tr("The file is password-protected").into(),
        Error::Damaged(e) => fill(tr("The file is damaged: {error}"), &[("error", e)]),
    }
}

pub fn count_text(s: &str) -> (usize, usize) {
    count_text_raw(s)
}

pub(crate) fn count_text_raw(text: &str) -> (usize, usize) {
    (text.split_whitespace().count(), text.chars().count())
}

pub(crate) struct Derived {
    pub(crate) counts: (usize, usize),
    pub(crate) lines: LineIndex,
    pub(crate) hash: u64,
    pub(crate) back: Option<(u64, Option<Transaction>)>,
}

impl Derived {
    pub(crate) fn of(text: &str) -> Derived {
        Derived {
            counts: count_text_raw(text),
            lines: LineIndex::new(text),
            hash: hash_text(text),
            back: None,
        }
    }

    fn back_to(&mut self, version: u64, from: &str, to: &str) -> Option<Transaction> {
        match self.back.take() {
            Some((v, back)) if v == version => back,
            _ => edit_between(from, to),
        }
    }
}

fn line_window(text: &str, start: usize, end: usize) -> (usize, usize) {
    (
        text[..start].rfind('\n').map_or(0, |i| i + 1),
        text[end..].find('\n').map_or(text.len(), |i| end + i),
    )
}

pub fn count_delta(old: &str, new: &str, p: usize, s: usize) -> (isize, isize) {
    let (a, b) = line_window(old, p, old.len() - s);
    let e = (b + new.len()).wrapping_sub(old.len());
    let (ow, oc) = count_text(&old[a..b]);
    let (nw, nc) = count_text(&new[a..e]);
    (nw as isize - ow as isize, nc as isize - oc as isize)
}

#[derive(Clone, Copy, Default)]
struct Counts {
    version: u64,
    words: usize,
    chars: usize,
    full_runs: usize,
}

pub struct Doc {
    pub path: PathBuf,
    pub kind: FileKind,
    pub text: String,
    pub version: u64,
    pub saved_version: u64,
    saved_len: usize,
    saved_hash: u64,
    kept_over_unreadable: Option<SystemTime>,
    pub line_ending: LineEnding,
    pub bom: bool,
    pub read_only: bool,
    pub disk_mtime: Option<SystemTime>,
    pub last_edit: Instant,
    pub unsaved_since: Instant,
    pub edited_at: Option<Instant>,
    pub indexed_version: u64,
    pub external_change: bool,
    pub reloads: u32,
    pub deleted: bool,
    pub save_error: Option<String>,
    pub last_save_fail: Option<Instant>,
    pub(crate) told_stuck: bool,
    pub(crate) gone_since: Option<Instant>,
    pub(crate) leaving: bool,
    counts: std::cell::Cell<Counts>,
    shared: std::cell::Cell<Option<(u64, Arc<str>)>>,
    lines: (u64, LineIndex),
    pub(crate) history: History,
    history_at: u64,
    pub history_dropped: Option<u64>,
    changes: std::collections::VecDeque<Change>,
    pub folds: crate::fold::Folds,
    #[cfg(feature = "collab")]
    pub(crate) collab: Option<Box<crate::collab::Binding>>,
    #[cfg(feature = "collab")]
    pub(crate) collab_ended: Option<crate::collab::CollabError>,
    #[cfg(feature = "collab")]
    pub(crate) was_guest: bool,
}

type Change = (u64, Box<[(Range<usize>, usize)]>);

const CHANGE_LOG: usize = 64;
const SAVE_BACKOFF: Duration = Duration::from_secs(5);
const UNSAVED_MAX: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct ReloadPoll {
    pub reloaded: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, io::Error)>,
    pub kept: bool,
}

pub(crate) fn edit_between(from: &str, to: &str) -> Option<Transaction> {
    let (p, s) = iron_sheets_md::diff_texts(from, to);
    let (range, insert) = (p..from.len() - s, &to[p..to.len() - s]);
    (!range.is_empty() || !insert.is_empty()).then(|| Transaction::one(range, insert, Origin::Undo))
}

fn reload_doc(doc: &mut Doc, l: textio::LoadedText, mut derived: Derived) {
    #[cfg(feature = "collab")]
    let shared = doc.collab.is_some() && crate::collab::reload(doc, &l);
    #[cfg(not(feature = "collab"))]
    let shared = false;
    let hash = derived.hash;
    if !shared {
        let folded = doc.folds.marks(&doc.text);
        let old = std::mem::replace(&mut doc.text, l.text);
        doc.shared.take();
        let from = doc.version;
        if doc.read_only || l.lossy {
            doc.version += 1;
            if doc.history.undo_groups() + doc.history.redo_groups() > 0 {
                doc.history_dropped = Some(crate::editor::history::wall_ms());
            }
            doc.history.clear();
        } else if let Some(back) = derived.back_to(from, &doc.text, &old) {
            doc.version += 1;
            doc.record_replace(from, back);
        }
        doc.folds.unfold_all();
        doc.folds.restore(&doc.text, &folded);
        doc.seed(derived);
    }
    doc.line_ending = l.line_ending;
    doc.bom = l.bom;
    doc.read_only = l.lossy;
    doc.disk_mtime = l.mtime;
    doc.reloads += 1;
    doc.mark_saved_as(hash);
    doc.last_edit = Instant::now();
    doc.edited_at = None;
    doc.external_change = false;
    doc.deleted = false;
    doc.save_error = None;
}

impl Doc {
    pub fn counts(&self) -> (usize, usize) {
        let c = self.counts.get();
        if c.version == self.version {
            return (c.words, c.chars);
        }
        let (words, chars) = count_text(&self.text);
        self.counts.set(Counts {
            version: self.version,
            words,
            chars,
            full_runs: c.full_runs + 1,
        });
        (words, chars)
    }

    pub fn add_count_delta(&self, from: u64, delta: (isize, isize)) {
        let c = self.counts.get();
        if c.version == from {
            let (words, chars) = (
                c.words.saturating_add_signed(delta.0),
                c.chars.saturating_add_signed(delta.1),
            );
            self.counts.set(Counts {
                version: self.version,
                words,
                chars,
                ..c
            });
        }
    }

    pub fn full_count_runs(&self) -> usize {
        self.counts.get().full_runs
    }

    pub(crate) fn seed(&mut self, d: Derived) {
        let c = self.counts.get();
        self.counts.set(Counts {
            version: self.version,
            words: d.counts.0,
            chars: d.counts.1,
            full_runs: c.full_runs,
        });
        self.lines = (self.version, d.lines);
    }

    pub fn is_dirty(&self) -> bool {
        self.version != self.saved_version
    }

    pub fn mark_unsaved_if_clean(&mut self) {
        if !self.is_dirty() {
            self.saved_version = self.version.wrapping_sub(1);
        }
    }

    pub fn mark_unsaved_if_clean_when_deleted(&mut self) {
        if self.deleted {
            self.mark_unsaved_if_clean();
        }
    }

    pub fn is_last_copy(&self) -> bool {
        self.deleted
            && !self.read_only
            && !self.kind.is_viewed()
            && !self.text.is_empty()
            && std::fs::metadata(&self.path).is_err()
    }

    pub fn would_lose_text(&self) -> bool {
        self.is_dirty() || self.is_last_copy()
    }

    pub(crate) fn gives_way(&self) -> bool {
        self.leaving && !self.is_dirty()
    }

    pub fn autosave_blocked(&self) -> bool {
        self.external_change || self.deleted
    }

    pub fn autosave_wait(&self, delay: Duration, now: Instant) -> Option<Duration> {
        if !self.is_dirty() || self.read_only || self.autosave_blocked() {
            return None;
        }
        let left =
            |from: Instant, d: Duration| d.saturating_sub(now.saturating_duration_since(from));
        let pause = self.last_save_fail.map(|t| left(t, SAVE_BACKOFF));
        let limit = left(self.unsaved_since, delay.max(UNSAVED_MAX));
        Some(
            left(self.last_edit, delay)
                .min(limit)
                .max(pause.unwrap_or_default()),
        )
    }

    pub fn is_stuck(&self) -> bool {
        !self.read_only
            && !self.kind.is_viewed()
            && (self.autosave_blocked() || self.save_error.is_some())
    }

    pub fn line_index(&mut self) -> &LineIndex {
        if self.lines.0 != self.version {
            self.lines = (self.version, LineIndex::new(&self.text));
        }
        &self.lines.1
    }

    pub fn current_lines(&self) -> Option<&LineIndex> {
        (self.lines.0 == self.version).then_some(&self.lines.1)
    }

    pub fn text_and_lines(&mut self) -> (&str, &LineIndex) {
        self.line_index();
        (&self.text, &self.lines.1)
    }

    pub fn apply_edit(&mut self, range: Range<usize>, insert: &str) -> bool {
        self.apply(Transaction::one(range, insert, Origin::Command))
            .is_ok()
    }

    pub fn apply(&mut self, tx: Transaction) -> Result<Applied, EditError> {
        self.apply_at(tx, None, Instant::now())
    }

    pub fn apply_at(
        &mut self,
        tx: Transaction,
        before: Option<Selections>,
        now: Instant,
    ) -> Result<Applied, EditError> {
        self.apply_ref(&tx, before, now)
    }

    pub fn apply_ref(
        &mut self,
        tx: &Transaction,
        before: Option<Selections>,
        now: Instant,
    ) -> Result<Applied, EditError> {
        if self.read_only {
            return Err(EditError::ReadOnly);
        }
        #[cfg(feature = "collab")]
        if self.collab.is_some()
            && self.text.len() as isize + tx.delta() > crate::collab::MAX_SHARED_BYTES as isize
        {
            return Err(EditError::TooLarge);
        }
        let from = self.version;
        let inverse = self.apply_raw(tx)?;
        let noop = tx
            .edits
            .iter()
            .all(|e| e.range.is_empty() && e.insert.is_empty());
        if noop {
            if self.history_at == from {
                self.history_at = self.version;
            }
            return Ok(Applied {
                version: self.version,
                select: None,
                tx: None,
            });
        }
        #[cfg(feature = "collab")]
        if let Some(b) = self.collab.as_mut() {
            if b.len() as isize + tx.delta() == self.text.len() as isize {
                b.local(tx, now);
            } else {
                self.end_collab(crate::collab::CollabError::Ended(
                    crate::i18n::tr("the shared text and the note differ").into(),
                ));
            }
        }
        if matches!(tx.origin, Origin::Remote(_)) {
            return Ok(Applied {
                version: self.version,
                select: None,
                tx: None,
            });
        }
        self.record(from, tx, inverse, before, now);
        Ok(Applied {
            version: self.version,
            select: None,
            tx: None,
        })
    }

    pub(crate) fn record(
        &mut self,
        from: u64,
        tx: &Transaction,
        inverse: Transaction,
        before: Option<Selections>,
        now: Instant,
    ) {
        if self.history_at != from {
            self.history.clear();
        }
        self.history.record(tx, inverse, before, now);
        self.history_at = self.version;
    }

    pub fn map_selections(&self, since: u64, sel: &Selections) -> Option<Selections> {
        let mut out = sel.clone();
        for edits in self.changes_since(since)? {
            out = out
                .map_with(|p, a| crate::editor::transaction::map_pos(edits.iter().cloned(), p, a));
        }
        Some(out)
    }

    pub fn changes_since(
        &self,
        since: u64,
    ) -> Option<impl Iterator<Item = &[(Range<usize>, usize)]> + '_> {
        let i = if since == self.version {
            self.changes.len()
        } else {
            self.changes.iter().position(|c| c.0 == since)?
        };
        let steps = self.changes.range(i..);
        let whole = steps.clone().zip(since..).all(|(c, v)| c.0 == v)
            && since + steps.len() as u64 == self.version;
        whole.then(|| steps.map(|c| &*c.1))
    }

    pub fn changed_since(&self, since: u64) -> Option<Range<usize>> {
        let mut all: Option<Range<usize>> = None;
        for edits in self.changes_since(since)? {
            let at = |p, a| crate::editor::transaction::map_pos(edits.iter().cloned(), p, a);
            all = all.map(|r| at(r.start, Assoc::Before)..at(r.end, Assoc::After));
            let mut shift = 0isize;
            for (r, n) in edits {
                let s = r.start.saturating_add_signed(shift);
                all = Some(all.map_or(s..s + n, |a| a.start.min(s)..a.end.max(s + n)));
                shift += *n as isize - r.len() as isize;
            }
        }
        all
    }

    pub fn history(&self) -> Option<&History> {
        (self.history_at == self.version).then_some(&self.history)
    }

    #[cfg(not(feature = "collab"))]
    pub fn peer_id(&self) -> Option<u64> {
        None
    }

    pub fn may_undo_step(&self, k: usize) -> bool {
        #[cfg(feature = "collab")]
        if self.is_guest() {
            return self.history.undo_step(k).is_some_and(|s| {
                !matches!(s.origin, Origin::Remote(_))
                    || self.peer_id().is_some_and(|me| s.undid.contains(&me))
            });
        }
        let _ = k;
        true
    }

    pub fn undo_plan(&self, k: usize) -> Option<crate::editor::history::UndoPlan> {
        self.history()?.plan_undo(k)
    }

    pub fn apply_undo_plan(
        &mut self,
        plan: &crate::editor::history::UndoPlan,
    ) -> Result<Option<Transaction>, EditError> {
        let mut t = self.text.clone();
        for tx in &plan.txs {
            if !crate::editor::history::apply_to(&mut t, tx) {
                return Err(EditError::OutOfBounds);
            }
        }
        let Some(tx) = crate::editor::history::one_edit(&self.text, &t, Origin::SelectiveUndo)
        else {
            return Ok(None);
        };
        self.apply_ref(&tx, None, Instant::now())?;
        Ok(Some(tx))
    }

    pub fn close_history_group(&mut self) {
        #[cfg(feature = "collab")]
        if let Some(b) = self.collab.as_mut() {
            b.close_group();
        }
        self.history.close_group();
    }

    pub fn undo(&mut self) -> Option<Applied> {
        self.step_history(false)
    }

    pub fn redo(&mut self) -> Option<Applied> {
        self.step_history(true)
    }

    fn step_history(&mut self, redo: bool) -> Option<Applied> {
        if self.read_only {
            return None;
        }
        #[cfg(feature = "collab")]
        if self.collab.is_some() {
            return crate::collab::step(self, redo);
        }
        if self.history_at != self.version {
            self.history.clear();
            return None;
        }
        let mut history = std::mem::take(&mut self.history);
        let mut done = None;
        let select = history.step(redo, Instant::now(), |tx| {
            done = Some(tx.clone());
            self.apply_raw(tx).ok()
        });
        self.history = history;
        self.history_at = self.version;
        let text = &self.text;
        Some(Applied {
            version: self.version,
            select: select?.filter(|s| {
                s.ranges()
                    .iter()
                    .all(|r| text.is_char_boundary(r.anchor) && text.is_char_boundary(r.head))
            }),
            tx: done,
        })
    }

    pub(crate) fn apply_raw(&mut self, tx: &Transaction) -> Result<Transaction, EditError> {
        tx.validate(&self.text)?;
        let (Some(first), Some(last)) = (tx.edits.first(), tx.edits.last()) else {
            return Ok(tx.invert(&self.text));
        };
        let new_len = self.text.len() as isize + tx.delta();
        if new_len > u32::MAX as isize {
            return Err(EditError::TooLarge);
        }
        let inverse = tx.invert(&self.text);
        let (start, end) = (first.range.start, last.range.end);
        let from = self.version;
        let base = self.counts.get();
        let window = (base.version == from).then(|| line_window(&self.text, start, end));
        let before = window.map(|(a, b)| count_text(&self.text[a..b]));
        let index_current = self.lines.0 == from;
        if let [only] = &tx.edits[..] {
            self.text.replace_range(only.range.clone(), &only.insert);
        } else {
            let whole = end - start > self.text.len() / 2;
            let (from, to) = if whole {
                (0, self.text.len())
            } else {
                (start, end)
            };
            let mut out = String::with_capacity(((to - from) as isize + tx.delta()) as usize);
            let mut at = from;
            for e in &tx.edits {
                out.push_str(&self.text[at..e.range.start]);
                out.push_str(&e.insert);
                at = e.range.end;
            }
            out.push_str(&self.text[at..to]);
            if whole {
                self.text = out;
            } else {
                self.text.replace_range(from..to, &out);
            }
        }
        self.touch();
        if self.changes.len() == CHANGE_LOG {
            self.changes.pop_front();
        }
        let edits: Box<[(Range<usize>, usize)]> = tx
            .edits
            .iter()
            .map(|e| (e.range.clone(), e.insert.len()))
            .collect();
        self.folds.map(&inverse.edits, &self.text);
        self.changes.push_back((from, edits));
        if let (Some((a, b)), Some((ow, oc))) = (window, before) {
            let e = (b as isize + tx.delta()) as usize;
            let (nw, nc) = count_text(&self.text[a..e]);
            self.add_count_delta(from, (nw as isize - ow as isize, nc as isize - oc as isize));
        }
        if index_current {
            self.lines.1.apply(&tx.edits, &self.text);
            self.lines.0 = self.version;
        }
        Ok(inverse)
    }

    pub fn shared_text(&self) -> Arc<str> {
        let text = self
            .shared_now()
            .map_or_else(|| Arc::from(self.text.as_str()), |s| s.1);
        self.shared.set(Some((self.version, text.clone())));
        text
    }

    fn shared_now(&self) -> crate::prefetch::Base {
        let now = self.shared.take().filter(|s| s.0 == self.version);
        self.shared.set(now.clone());
        now
    }

    pub fn touch(&mut self) {
        self.shared.take();
        let now = Instant::now();
        if !self.is_dirty() {
            self.unsaved_since = now;
        }
        self.version += 1;
        if self.text.len() == self.saved_len && hash_text(&self.text) == self.saved_hash {
            self.saved_version = self.version;
        }
        self.last_edit = now;
        self.edited_at = Some(now);
    }

    pub(crate) fn mark_saved(&mut self) {
        self.mark_saved_as(hash_text(&self.text));
    }

    fn mark_saved_as(&mut self, hash: u64) {
        self.saved_version = self.version;
        self.saved_len = self.text.len();
        self.saved_hash = hash;
        self.kept_over_unreadable = None;
    }

    fn rewind(&mut self, text: &str) {
        if self.text != text {
            self.text = text.into();
            self.history.clear();
            self.folds.unfold_all();
            self.touch();
        }
    }

    fn record_replace(&mut self, from: u64, back: Transaction) {
        let forward = Transaction {
            edits: Vec::new(),
            select: None,
            origin: Origin::Replace,
        };
        self.record(from, &forward, back, None, Instant::now());
    }

    fn keep_over(&mut self, theirs: io::Result<(textio::LoadedText, Derived)>) {
        self.external_change = false;
        self.save_error = None;
        self.last_save_fail = None;
        let Ok((theirs, mut derived)) = theirs else {
            self.disk_mtime = std::fs::metadata(&self.path)
                .and_then(|m| m.modified())
                .ok();
            self.kept_over_unreadable = self.disk_mtime;
            return;
        };
        #[cfg(feature = "collab")]
        let shared = self.collab.is_some();
        #[cfg(not(feature = "collab"))]
        let shared = false;
        if !shared && let Some(to_mine) = derived.back_to(self.version, &theirs.text, &self.text) {
            let to_theirs = to_mine.invert(&theirs.text);
            self.record_replace(self.version, to_mine);
            self.record_replace(self.version, to_theirs);
        }
        self.mark_written(0, theirs.text.len(), derived.hash);
        self.disk_mtime = theirs.mtime;
    }

    fn expect(&self) -> Expect {
        Expect {
            unreadable: self.kept_over_unreadable,
            len: self.saved_len,
            hash: self.saved_hash,
        }
    }

    fn mark_written(&mut self, version: u64, len: usize, hash: u64) {
        self.saved_len = len;
        self.saved_hash = hash;
        self.kept_over_unreadable = None;
        if self.version == version || (self.text.len() == len && hash_text(&self.text) == hash) {
            self.saved_version = self.version;
        } else if self.saved_version == self.version {
            self.saved_version = self.version.wrapping_sub(1);
        }
        self.unsaved_since = Instant::now();
    }

    #[cfg(test)]
    pub(crate) fn scratch(text: &str) -> Doc {
        Doc::from_loaded(
            Path::new("n.md"),
            FileKind::Markdown,
            textio::LoadedText {
                text: text.into(),
                line_ending: LineEnding::Lf,
                bom: false,
                lossy: false,
                mtime: None,
            },
        )
    }

    fn empty_with_mtime(path: &Path, kind: FileKind, mtime: Option<SystemTime>) -> Doc {
        let mut d = Doc::from_loaded(
            path,
            kind,
            textio::LoadedText {
                text: String::new(),
                line_ending: LineEnding::Lf,
                bom: false,
                lossy: false,
                mtime,
            },
        );
        d.seed(Derived::of(""));
        d
    }

    fn from_loaded(path: &Path, kind: FileKind, l: textio::LoadedText) -> Doc {
        let version = fresh_version();
        let mut d = Doc {
            path: path.to_path_buf(),
            kind,
            text: l.text,
            version,
            saved_version: version,
            saved_len: 0,
            saved_hash: 0,
            kept_over_unreadable: None,
            line_ending: l.line_ending,
            bom: l.bom,
            read_only: l.lossy,
            disk_mtime: l.mtime,
            last_edit: Instant::now(),
            unsaved_since: Instant::now(),
            edited_at: None,
            indexed_version: version,
            external_change: false,
            reloads: 0,
            deleted: false,
            save_error: None,
            last_save_fail: None,
            told_stuck: false,
            gone_since: None,
            leaving: false,
            counts: Default::default(),
            shared: Default::default(),
            lines: (0, LineIndex::new("")),
            history: History::default(),
            history_at: version,
            history_dropped: None,
            changes: Default::default(),
            folds: Default::default(),
            #[cfg(feature = "collab")]
            collab: None,
            #[cfg(feature = "collab")]
            collab_ended: None,
            #[cfg(feature = "collab")]
            was_guest: false,
        };
        d.mark_saved();
        d
    }
}

#[derive(Default)]
pub struct DocStore {
    docs: FxHashMap<PathBuf, Doc>,
    pub untitled_dir: PathBuf,
    pub(crate) locks: PathBuf,
    pub(crate) folded: FxHashMap<PathBuf, Vec<crate::fold::Mark>>,
    pub loads: usize,
    pub sync_loads: usize,
    pub prefetch: crate::prefetch::Prefetch,
    saver: Saver,
    saving: FxHashMap<PathBuf, InFlight>,
    waker: Option<Arc<dyn Waker>>,
    closing: FxHashSet<PathBuf>,
    checks: std::collections::VecDeque<u64>,
    sync_saves: u64,
    finished: Vec<SaveFinished>,
    reloading: Vec<(PathBuf, Want)>,
    undo: Option<crate::undo_store::UndoStore>,
    pub(crate) undo_gate: crate::undo_store::Gate,
    hist_reported: FxHashSet<PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
enum Want {
    IfClean,
    Discard(u64, bool),
    KeepMine { save: bool },
}

#[derive(Default)]
struct InFlight {
    announce: bool,
    next: Option<Next>,
    started: Option<Instant>,
    check: bool,
    text: Arc<str>,
}

#[derive(Default)]
struct Next {
    wanted: Option<Arc<str>>,
    announce: bool,
}

pub struct SaveFinished {
    pub path: PathBuf,
    pub announce: bool,
    pub error: Option<io::Error>,
    pub repeated: bool,
    pub reopen: bool,
    pub hist_error: Option<String>,
}

impl DocStore {
    pub fn new(untitled_dir: PathBuf) -> DocStore {
        DocStore {
            untitled_dir,
            ..Default::default()
        }
    }

    pub fn is_untitled(&self, path: &Path) -> bool {
        iron_sheets_core::untitled::number_of(&self.untitled_dir, path).is_some()
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    pub fn get(&self, path: &Path) -> Option<&Doc> {
        self.docs.get(path)
    }

    pub fn get_mut(&mut self, path: &Path) -> Option<&mut Doc> {
        self.docs.get_mut(path)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Doc> {
        self.docs.values()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Doc> {
        self.docs.values_mut()
    }

    pub fn dirty_paths(&self) -> Vec<PathBuf> {
        self.docs
            .values()
            .filter(|d| d.is_dirty() && !self.closing.contains(&d.path))
            .map(|d| d.path.clone())
            .collect()
    }

    fn add(&mut self, path: &Path, mut doc: Doc) {
        if let Some(marks) = self.folded.remove(path) {
            doc.folds.restore(&doc.text, &marks);
        }
        self.docs.insert(path.to_path_buf(), doc);
    }

    fn drop_doc(&mut self, path: &Path) {
        if let Some(doc) = self.docs.remove(path)
            && !doc.folds.is_empty()
        {
            self.folded
                .insert(path.to_path_buf(), doc.folds.marks(&doc.text));
        }
    }

    pub fn fold_marks(&self, path: &Path) -> Vec<crate::fold::Mark> {
        match self.docs.get(path) {
            Some(d) => d.folds.marks(&d.text),
            None => self.folded.get(path).cloned().unwrap_or_default(),
        }
    }

    fn drop_if_replaced(&mut self, path: &Path) {
        let replaced = |d: &Doc| d.gives_way() && d.deleted && !d.is_last_copy();
        if self.docs.get(path).is_some_and(replaced) {
            self.drop_doc(path);
        }
    }

    pub fn open(&mut self, path: &Path) -> io::Result<&mut Doc> {
        self.drop_if_replaced(path);
        if !self.docs.contains_key(path) {
            let kind = FileKind::from_path(path);
            let doc = if kind.is_viewed() {
                self.prefetch.invalidate(path);
                Doc::from_loaded(path, kind, load_file(path, kind, &Default::default())?)
            } else if let Some((loaded, derived)) = self.prefetch.take_with_derived(path) {
                self.loads += 1;
                self.verify(path);
                let mut d = Doc::from_loaded(path, kind, loaded);
                d.seed(derived);
                d
            } else {
                self.prefetch.invalidate(path);
                match textio::load_text_bounded(path, MAX_TEXT_BYTES) {
                    Ok(loaded) => {
                        self.loads += 1;
                        self.sync_loads += 1;
                        Doc::from_loaded(path, kind, loaded)
                    }
                    Err(textio::BoundedLoadError::Io(e))
                        if e.kind() == io::ErrorKind::NotFound && self.is_untitled(path) =>
                    {
                        Doc::empty_with_mtime(path, kind, None)
                    }
                    Err(e) => return Err(e.into()),
                }
            };
            self.add(path, doc);
            self.request_undo(path);
        }
        self.closing.remove(path);
        match self.docs.get_mut(path) {
            Some(d) => {
                d.leaving = false;
                Ok(d)
            }
            None => Err(io::Error::other("document vanished")),
        }
    }

    pub fn take_open(&mut self, path: &Path) -> Option<io::Result<&mut Doc>> {
        self.drop_if_replaced(path);
        if let Some(d) = self.docs.get_mut(path) {
            d.leaving = false;
            self.closing.remove(path);
            return Some(
                self.docs
                    .get_mut(path)
                    .ok_or_else(|| io::Error::other("document vanished")),
            );
        }
        let res = self.prefetch.take_open_with_derived(path)?;
        let kind = FileKind::from_path(path);
        let doc = match res {
            Ok((loaded, derived)) => {
                if !kind.is_viewed() {
                    self.loads += 1;
                }
                let mut d = Doc::from_loaded(path, kind, loaded);
                d.seed(derived);
                d
            }
            Err(e)
                if !kind.is_viewed()
                    && e.kind() == io::ErrorKind::NotFound
                    && self.is_untitled(path) =>
            {
                Doc::empty_with_mtime(path, kind, None)
            }
            Err(e) => return Some(Err(e)),
        };
        self.add(path, doc);
        self.verify(path);
        self.request_undo(path);
        Some(
            self.docs
                .get_mut(path)
                .ok_or_else(|| io::Error::other("document vanished")),
        )
    }

    fn snapshot(&self, path: &Path) -> Option<SaveJob> {
        let doc = self.docs.get(path)?;
        if !doc.is_dirty() || doc.read_only || doc.kind.is_viewed() {
            return None;
        }
        let untitled = self.is_untitled(path);
        #[cfg(feature = "collab")]
        let shared = doc.was_guest;
        #[cfg(not(feature = "collab"))]
        let shared = false;
        let hist = self
            .undo
            .as_ref()
            .filter(|_| !untitled && !shared)
            .map(|u| {
                Box::new(crate::undo_store::HistJob {
                    gate: self.undo_gate.clone(),
                    epoch: self.undo_gate.epoch(),
                    file: crate::undo_store::sidecar(&u.dir, path),
                    saved: doc
                        .history()
                        .map(|h| h.export(crate::undo_store::limits()))
                        .unwrap_or_default(),
                })
            });
        Some(SaveJob {
            hist,
            path: path.to_path_buf(),
            text: doc.shared_text(),
            ending: doc.line_ending,
            bom: doc.bom,
            version: doc.version,
            mkdir: untitled,
            remove: untitled && doc.text.is_empty(),
            expect: (!shared).then(|| doc.expect()),
            locks: (!self.locks.as_os_str().is_empty()).then(|| self.locks.as_path().into()),
        })
    }

    fn apply_done(&mut self, d: SaveDone) -> io::Result<()> {
        let Some(doc) = self.docs.get_mut(&d.path) else {
            return d.result.map(|_| ());
        };
        match d.result {
            Ok(mtime) => {
                doc.disk_mtime = mtime;
                doc.line_ending = d.ending;
                doc.bom = d.bom;
                doc.mark_written(d.version, d.len, d.hash);
                doc.external_change = false;
                doc.deleted = false;
                doc.save_error = None;
                doc.last_save_fail = None;
                Ok(())
            }
            Err(e) => {
                doc.external_change |= d.conflict;
                doc.save_error = Some(e.to_string());
                doc.last_save_fail = Some(Instant::now());
                Err(e)
            }
        }
    }

    fn apply_told(&mut self, d: SaveDone) -> (Option<io::Error>, bool) {
        let before = self.docs.get(&d.path).and_then(|d| d.save_error.clone());
        let error = self.apply_done(d).err();
        let repeated = error
            .as_ref()
            .is_some_and(|e| before == Some(e.to_string()));
        (error, repeated)
    }

    fn finish_background(&mut self, d: SaveDone) {
        let path = d.path.clone();
        let flight = self.saving.remove(&path).unwrap_or_default();
        let hist_error = d
            .hist_error
            .clone()
            .filter(|_| self.hist_reported.insert(path.clone()));
        let (error, repeated) = self.apply_told(d);
        let failed = error.is_some();
        let closing = self.closing.contains(&path);
        self.finished.push(SaveFinished {
            path: path.clone(),
            announce: flight.announce,
            error,
            repeated,
            reopen: closing && failed,
            hist_error,
        });
        if let (false, Some(next), Some(w)) = (failed, flight.next, self.waker.clone()) {
            let force = next.wanted.is_some();
            if force || !self.docs.get(&path).is_some_and(Doc::autosave_blocked) {
                self.start_save(&path, force, next.announce, &w);
            }
        }
        if !self.saving.contains_key(&path) && self.closing.remove(&path) && !failed {
            self.drop_doc(&path);
        }
        if flight.check && self.docs.contains_key(&path) {
            self.verify(&path);
        }
    }

    pub fn verify(&mut self, path: &Path) {
        if let Some(flight) = self.saving.get_mut(path) {
            flight.check = true;
            return;
        }
        if let Some(w) = self.waker.clone() {
            let expect = self
                .docs
                .get(path)
                .filter(|d| !d.kind.is_viewed())
                .map(Doc::expect);
            if self.saver.check(path.to_path_buf(), expect, &w) {
                self.checks.push_back(self.sync_saves);
            }
        }
    }

    pub fn verify_all(&mut self) {
        let open: Vec<_> = self.docs.keys().cloned().collect();
        open.iter().for_each(|p| self.verify(p));
    }

    pub fn checks_pending(&self) -> usize {
        self.checks.len()
    }

    fn on_checked(&mut self, path: PathBuf, mtime: io::Result<SystemTime>, found: OnDisk) {
        let untitled = self.is_untitled(&path);
        let Some(doc) = self.docs.get_mut(&path) else {
            return;
        };
        #[cfg(feature = "collab")]
        if doc.is_guest() {
            return;
        }
        let m = match mtime {
            Ok(m) => m,
            Err(e) => {
                let gone = e.kind() == io::ErrorKind::NotFound;
                if gone && doc.disk_mtime.is_some() {
                    if !untitled {
                        doc.deleted = true;
                    } else if !doc.text.is_empty() {
                        doc.mark_unsaved_if_clean();
                    }
                }
                return;
            }
        };
        doc.deleted = false;
        let locked = matches!(found, OnDisk::Locked);
        if locked && (doc.is_dirty() || doc.disk_mtime == Some(m)) {
            return;
        }
        let changed = locked || matches!(found, OnDisk::Changed);
        if let OnDisk::Same(Some(style)) = found {
            doc.line_ending = style.ending.unwrap_or(doc.line_ending);
            doc.bom = style.bom;
        }
        if !changed && doc.external_change {
            doc.external_change = false;
            doc.save_error = None;
        }
        if doc.disk_mtime == Some(m) {
            if !changed || doc.kind.is_viewed() {
                return;
            }
            doc.disk_mtime = None;
        }
        if !changed || !has_text(doc.kind) {
            doc.disk_mtime = Some(m);
        } else if doc.is_dirty() {
            doc.external_change = true;
        } else if let Some(w) = self.waker.clone() {
            self.reload_async(&path, w);
        }
    }

    #[cfg(test)]
    pub(crate) fn changed_on_disk(&self, path: &Path) -> bool {
        let Some(doc) = self
            .docs
            .get(path)
            .filter(|_| !self.saving.contains_key(path))
        else {
            return false;
        };
        #[cfg(feature = "collab")]
        if doc.is_guest() {
            return false;
        }
        std::fs::metadata(path)
            .and_then(|m| m.modified())
            .is_ok_and(|m| doc.disk_mtime != Some(m))
    }

    pub fn set_waker(&mut self, waker: &Arc<dyn Waker>) {
        self.waker = Some(waker.clone());
    }

    pub fn cancel_reload(&mut self, path: &Path) {
        if self.reloading.iter().any(|r| r.0 == path) {
            self.reloading.retain(|r| r.0 != path);
            self.prefetch.invalidate(path);
        }
    }

    fn waits_for_keep(&mut self, path: &Path, then_save: bool) -> bool {
        match self.reloading.iter_mut().find(|r| r.0 == path) {
            Some((_, Want::KeepMine { save })) => {
                *save |= then_save;
                true
            }
            _ => false,
        }
    }

    pub fn save_async(&mut self, path: &Path, force: bool, announce: bool, waker: &Arc<dyn Waker>) {
        if !self.closing.contains(path) {
            self.start_save(path, force, announce, waker);
        }
    }

    fn start_save(&mut self, path: &Path, force: bool, announce: bool, waker: &Arc<dyn Waker>) {
        if self.waits_for_keep(path, force) {
            return;
        }
        if let Some(doc) = self.docs.get(path).filter(|d| d.is_dirty()) {
            let discarding = |r: &(PathBuf, Want)| {
                r.0 == path && matches!(r.1, Want::Discard(v, _) if v == doc.version)
            };
            if !force && self.reloading.iter().any(discarding) {
                return;
            }
            self.cancel_reload(path);
        }
        if let Some(flight) = self.saving.get_mut(path) {
            let next = flight.next.get_or_insert(Next::default());
            if force {
                next.wanted = self.docs.get(path).map(Doc::shared_text);
            }
            next.announce |= announce;
            return;
        }
        let Some(job) = self.snapshot(path) else {
            return;
        };
        let text = job.text.clone();
        self.waker = Some(waker.clone());
        match self.saver.send(job, waker) {
            Ok(()) => {
                self.saving.insert(
                    path.to_path_buf(),
                    InFlight {
                        announce,
                        next: None,
                        started: Some(Instant::now()),
                        check: false,
                        text,
                    },
                );
            }
            Err(job) => {
                self.not_saved(job.path, announce, false);
                waker.wake();
            }
        }
    }

    pub fn poll_saves(&mut self) -> Vec<SaveFinished> {
        self.poll_undo();
        loop {
            match self.saver.try_recv() {
                Ok(Done::Saved(d)) => self.finish_background(d),
                Ok(Done::Checked(p, m, found)) => {
                    if self.checks.pop_front() == Some(self.sync_saves) {
                        self.on_checked(p, m, found);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.reset_saver();
                    break;
                }
            }
        }
        std::mem::take(&mut self.finished)
    }

    pub fn is_saving(&self, path: &Path) -> bool {
        self.saving.contains_key(path)
    }

    pub fn saving_for(&self, path: &Path) -> Option<std::time::Duration> {
        self.saving
            .get(path)
            .map(|f| f.started.map_or(std::time::Duration::ZERO, |t| t.elapsed()))
    }

    fn not_saved(&mut self, path: PathBuf, announce: bool, reopen: bool) {
        let (error, repeated) = self.apply_told(SaveDone {
            path: path.clone(),
            version: 0,
            len: 0,
            hash: 0,
            ending: LineEnding::Lf,
            bom: false,
            hist_error: None,
            conflict: false,
            result: Err(io::Error::other(crate::i18n::tr(
                "the save thread is not running",
            ))),
        });
        self.finished.push(SaveFinished {
            path,
            announce,
            error,
            repeated,
            reopen,
            hist_error: None,
        });
    }

    fn reset_saver(&mut self) {
        self.saver = Saver::default();
        self.checks.clear();
        for (path, flight) in std::mem::take(&mut self.saving) {
            let closing = self.closing.remove(&path);
            self.not_saved(path, flight.announce, closing);
        }
        for p in std::mem::take(&mut self.closing) {
            self.drop_doc(&p);
        }
    }

    pub fn saving_under(&mut self, path: &Path) -> bool {
        let mut any = false;
        for (p, flight) in &mut self.saving {
            if p.starts_with(path) {
                flight.next.take_if(|n| n.wanted.is_none());
                any = true;
            }
        }
        any
    }

    pub fn flush(&mut self) {
        while !self.saving.is_empty() {
            match self.saver.recv() {
                Some(Done::Saved(d)) => self.finish_background(d),
                Some(Done::Checked(..)) => {
                    self.checks.pop_front();
                }
                None => {
                    self.reset_saver();
                    return;
                }
            }
        }
    }

    pub fn drop_chains(&mut self) {
        for flight in self.saving.values_mut() {
            flight.next = None;
        }
    }

    pub fn any_saving(&self) -> bool {
        !self.saving.is_empty()
    }

    pub fn save(&mut self, path: &Path) -> io::Result<bool> {
        if self.closing.contains(path) || self.waits_for_keep(path, true) {
            return Ok(false);
        }
        if let Some(flight) = self.saving.get_mut(path) {
            if !self.docs.get(path).is_some_and(Doc::is_dirty) {
                return Ok(false);
            }
            let next = flight.next.get_or_insert(Next::default());
            next.wanted = self.docs.get(path).map(Doc::shared_text);
            return Ok(true);
        }
        let Some(job) = self.snapshot(path) else {
            return Ok(false);
        };
        self.cancel_reload(path);
        self.sync_saves += 1;
        self.apply_done(saver::run(job)).map(|()| true)
    }

    pub fn reload(&mut self, path: &Path) -> io::Result<()> {
        let Some(doc) = self.docs.get_mut(path) else {
            return Ok(());
        };
        self.prefetch.invalidate(path);
        if !has_text(doc.kind) {
            doc.disk_mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            return Ok(());
        }
        let l = load_file(path, doc.kind, &Default::default())?;
        let derived = Derived::of(&l.text);
        self.loads += 1;
        reload_doc(doc, l, derived);
        Ok(())
    }

    pub fn reload_discarding(&mut self, path: &Path, waker: Arc<dyn Waker>) {
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        let conflict = match self.reloading.iter().find(|r| r.0 == path) {
            Some((_, Want::Discard(_, before))) => *before,
            _ => doc.external_change,
        };
        doc.external_change |= doc.is_dirty();
        let version = doc.version;
        if let Some(flight) = self.saving.get_mut(path) {
            flight.next = None;
        }
        self.request_reload(path, Want::Discard(version, conflict), waker);
    }

    pub fn keep_mine(&mut self, path: &Path, waker: Arc<dyn Waker>) {
        self.request_reload(path, Want::KeepMine { save: false }, waker);
    }

    pub fn reload_async(&mut self, path: &Path, waker: Arc<dyn Waker>) {
        self.request_reload(path, Want::IfClean, waker);
    }

    fn request_reload(&mut self, path: &Path, want: Want, waker: Arc<dyn Waker>) {
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        self.prefetch.invalidate(path);
        if !has_text(doc.kind) {
            self.waker = Some(waker);
            self.verify(path);
            return;
        }
        let base = doc.shared_now();
        match self.reloading.iter_mut().find(|r| r.0 == path) {
            Some(r) if want != Want::IfClean => r.1 = want,
            Some(_) => {}
            None => self.reloading.push((path.to_path_buf(), want)),
        }
        self.prefetch.request_reload(path, waker, base);
    }

    pub fn reloading(&self) -> usize {
        self.reloading.len()
    }

    pub fn poll_reloads(&mut self, waker: &Arc<dyn Waker>) -> ReloadPoll {
        let mut out = ReloadPoll::default();
        for (path, want) in std::mem::take(&mut self.reloading) {
            let Some(doc) = self.docs.get(&path) else {
                continue;
            };
            let forced = matches!(want, Want::Discard(v, _) if v == doc.version);
            let mine = matches!(want, Want::KeepMine { .. });
            if doc.is_dirty() && !forced && !mine {
                if let Some(doc) = self.docs.get_mut(&path) {
                    doc.external_change = true;
                }
                self.prefetch.invalidate(&path);
                out.kept = true;
                continue;
            }
            if self.saving.contains_key(&path) {
                self.prefetch.invalidate(&path);
                self.reloading.push((path, want));
                continue;
            }
            let known = doc.disk_mtime;
            match self.prefetch.take_open_with_derived(&path) {
                Some(Err(e))
                    if mine
                        && e.raw_os_error().is_some()
                        && e.kind() != io::ErrorKind::NotFound =>
                {
                    out.failed.push((path, e));
                }
                Some(read) if mine => {
                    if let Some(doc) = self.docs.get_mut(&path) {
                        doc.keep_over(read);
                    }
                    out.kept = true;
                    if want == (Want::KeepMine { save: true }) {
                        self.save_async(&path, true, true, waker);
                    }
                }
                Some(Ok((l, _))) if l.lossy && doc.is_dirty() => {
                    let e = crate::i18n::tr("the file is not valid UTF-8 text, your version stays");
                    out.failed.push((path, io::Error::other(e)));
                }
                Some(Ok((l, derived))) => {
                    let Some(doc) = self.docs.get_mut(&path) else {
                        continue;
                    };
                    if forced || known.is_none() || l.mtime != known {
                        self.loads += 1;
                        reload_doc(doc, l, derived);
                        out.reloaded.push(path);
                    }
                }
                Some(Err(e)) => {
                    if want == (Want::Discard(doc.version, false))
                        && let Some(doc) = self.docs.get_mut(&path)
                    {
                        doc.external_change = false;
                    }
                    out.failed.push((path, e));
                }
                None => {
                    if !self.prefetch.has_pending_open(&path) {
                        self.prefetch.request_open(&path, waker.clone());
                    }
                    self.reloading.push((path, want));
                }
            }
        }
        out
    }

    pub fn close_if_unused(&mut self, path: &Path, used: impl Fn(&Path) -> bool) {
        if used(path) {
            return;
        }
        self.prefetch.stop_document(path);
        #[cfg(feature = "collab")]
        if self.docs.get(path).is_some_and(Doc::is_shared) {
            return;
        }
        match self.docs.get_mut(path) {
            Some(d) if d.would_lose_text() => d.leaving = true,
            Some(_) => self.drop_doc(path),
            None => {}
        }
    }

    pub(crate) fn written_after_leaving(&self) -> Vec<PathBuf> {
        let done = |d: &&Doc| d.gives_way() && !d.deleted && !self.saving.contains_key(&d.path);
        let done = self.docs.values().filter(done);
        done.map(|d| d.path.clone()).collect()
    }

    pub fn discard(&mut self, path: &Path) {
        if let Some(flight) = self.saving.get_mut(path) {
            flight.next = None;
        }
        self.remove(path);
    }

    pub fn remove(&mut self, path: &Path) {
        if let Some(flight) = self.saving.get_mut(path) {
            flight.next.take_if(|n| n.wanted.is_none());
            let wanted = flight.next.as_ref().and_then(|n| n.wanted.as_ref());
            if let Some(doc) = self.docs.get_mut(path) {
                doc.rewind(wanted.unwrap_or(&flight.text));
            }
            self.closing.insert(path.to_path_buf());
        } else {
            self.drop_doc(path);
        }
        self.prefetch.forget(path);
        self.reloading.retain(|r| r.0 != path);
    }

    pub fn set_undo_dir(&mut self, dir: Option<PathBuf>, waker: &Arc<dyn Waker>) {
        if self.undo.as_ref().map(|u| &u.dir) != dir.as_ref() {
            self.undo = dir.map(|d| {
                crate::undo_store::UndoStore::new(d, self.undo_gate.clone(), waker.clone())
            });
        }
    }

    pub fn undo_dir(&self) -> Option<&Path> {
        self.undo.as_ref().map(|u| u.dir.as_path())
    }

    pub fn undo_loads_pending(&self) -> usize {
        self.undo.as_ref().map_or(0, |u| u.pending)
    }

    pub fn clear_undo_histories(&mut self, dir: PathBuf) -> Option<std::thread::JoinHandle<usize>> {
        for d in self.docs.values_mut() {
            d.history.clear();
            d.history_dropped = None;
        }
        self.clear_stored_undo(dir)
    }

    pub fn clear_stored_undo(&mut self, dir: PathBuf) -> Option<std::thread::JoinHandle<usize>> {
        self.undo_gate.bump();
        crate::undo_store::clear_in_background(dir, self.undo_gate.clone())
    }

    pub fn move_history(&mut self, from: &Path, to: &Path) {
        if let Some(u) = self.undo.as_mut() {
            u.rename(from, to);
        }
    }

    fn request_undo(&mut self, path: &Path) {
        let untitled = self.is_untitled(path);
        let (Some(u), Some(d)) = (self.undo.as_mut(), self.docs.get(path)) else {
            return;
        };
        if !untitled && !d.kind.is_viewed() {
            u.request(path, d.version, d.history.lost(), d.shared_text());
        }
    }

    fn poll_undo(&mut self) {
        while let Some(l) = self
            .undo
            .as_mut()
            .and_then(super::undo_store::UndoStore::try_recv)
        {
            self.install_undo(l);
        }
    }

    #[cfg(test)]
    pub(crate) fn wait_undo(&mut self) {
        while self.undo_loads_pending() > 0 {
            match self
                .undo
                .as_mut()
                .and_then(|u| u.recv_timeout(std::time::Duration::from_secs(5)))
            {
                Some(l) => self.install_undo(l),
                None => break,
            }
        }
    }

    fn install_undo(&mut self, l: crate::undo_store::Loaded) {
        let Some(doc) = self.docs.get_mut(&l.path) else {
            return;
        };
        if doc.version < l.version || doc.history_at != doc.version || doc.history.lost() != l.lost
        {
            return;
        }
        match l.outcome {
            crate::undo_store::Outcome::Fresh(saved) => doc.history.import(saved, Instant::now()),
            crate::undo_store::Outcome::Stale(at) => doc.history_dropped = Some(at),
            crate::undo_store::Outcome::Missing => {}
        }
    }

    pub fn rename(&mut self, from: &Path, to: &Path) {
        self.move_history(from, to);
        let moved: Vec<PathBuf> = self
            .folded
            .keys()
            .filter(|k| k.starts_with(from))
            .cloned()
            .collect();
        for k in moved {
            if let (Some(marks), Ok(rest)) = (self.folded.remove(&k), k.strip_prefix(from)) {
                self.folded.insert(to.join(rest), marks);
            }
        }
        let keys: Vec<PathBuf> = self
            .docs
            .keys()
            .filter(|k| k.starts_with(from))
            .cloned()
            .collect();
        for (p, _) in &mut self.reloading {
            if let Ok(rest) = p.strip_prefix(from) {
                *p = if rest.as_os_str().is_empty() {
                    to.to_path_buf()
                } else {
                    to.join(rest)
                };
            }
        }
        for k in keys {
            if let Some(mut d) = self.docs.remove(&k) {
                let new = if k == from {
                    to.to_path_buf()
                } else {
                    to.join(k.strip_prefix(from).unwrap_or(Path::new("")))
                };
                d.path = new.clone();
                let kind = FileKind::from_path(&new);
                if kind.is_viewed() == d.kind.is_viewed() {
                    d.kind = kind;
                } else if !d.is_dirty() {
                    continue;
                }
                self.docs.insert(new, d);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_without_a_pause_is_saved_after_ten_seconds() {
        let ms = Duration::from_millis;
        let mut d = Doc::scratch("a");
        let start = Instant::now();
        let mut type_at = |after: u64, delay: u64| {
            let first = !d.is_dirty();
            assert!(d.apply_edit(0..0, "x"));
            if first {
                d.unsaved_since = start;
            }
            d.last_edit = start + ms(after);
            let version = d.version;
            (d.autosave_wait(ms(delay), start + ms(after)), version)
        };
        for after in (0..10_000).step_by(500) {
            let wait = type_at(after, 1000).0.expect("unsaved");
            assert_eq!(wait, ms(1000.min(10_000 - after)));
        }
        let (due, version) = type_at(10_000, 1000);
        assert_eq!(due, Some(Duration::ZERO));
        assert_eq!(type_at(10_500, 60_000).0, Some(ms(49_500)), "a long delay");
        d.mark_written(version, 0, 0);
        assert!(d.is_dirty(), "edited while it was written");
        d.unsaved_since = start + ms(10_500);
        let wait = |d: &Doc, after| d.autosave_wait(ms(1000), start + ms(after));
        assert_eq!(wait(&d, 10_600), Some(ms(900)), "counts from the write");
        d.last_save_fail = Some(start + ms(20_500));
        assert_eq!(wait(&d, 20_600), Some(ms(4900)), "pause after a failure");
        d.external_change = true;
        assert_eq!(wait(&d, 90_000), None);
    }

    #[test]
    fn folds_find_their_heading_after_a_change_outside_and_a_rename() {
        let d = tempfile::tempdir().expect("tmp");
        let (dir, to) = (d.path().join("a"), d.path().join("b"));
        std::fs::create_dir(&dir).expect("dir");
        let note = dir.join("n.md");
        std::fs::write(&note, "# A\na\n# Ö\no\n").expect("write");
        let mut s = DocStore::default();
        let doc = s.open(&note).expect("open");
        let t = doc.text.clone();
        assert!(doc.folds.toggle(&t, doc.version, 6));
        std::fs::write(&note, "# A\na\n# New\nn\n# Ö\no\n").expect("write");
        s.reload(&note).expect("reload");
        assert_eq!(s.get(&note).expect("doc").folds.heads(), &[14]);
        s.remove(&note);
        std::fs::rename(&dir, &to).expect("rename");
        s.rename(&dir, &to);
        let note = to.join("n.md");
        assert_eq!(s.open(&note).expect("open").folds.heads(), &[14]);
        std::fs::write(&note, "# A\na\n# New\nn\n# P\no\n").expect("write");
        s.reload(&note).expect("reload");
        assert!(s.get(&note).expect("doc").folds.is_empty());
    }

    #[test]
    fn undo_history_survives_a_new_store_unless_the_file_changed_outside() {
        let d = tempfile::tempdir().expect("tmp");
        let (note, hist) = (d.path().join("n.md"), d.path().join("cache/history"));
        std::fs::write(&note, "a\r\nb").expect("write");
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let store = |dir: Option<PathBuf>| {
            let mut s = DocStore::new(d.path().join("untitled"));
            s.set_undo_dir(dir, &waker);
            s
        };
        let mut s = store(Some(hist.clone()));
        s.open(&note).expect("open");
        s.wait_undo();
        let doc = s.get_mut(&note).expect("doc");
        doc.apply_edit(0..0, "1").then_some(()).expect("edit");
        doc.apply_edit(4..4, "2").then_some(()).expect("edit");
        assert!(s.save(&note).expect("save"));
        assert!(crate::undo_store::sidecar(&hist, &note).exists());
        drop(s);

        let mut s = store(Some(hist.clone()));
        let doc = s.open(&note).expect("open");
        assert_eq!(doc.text, "1a\nb2");
        assert!(doc.undo().is_none(), "nothing before the load arrives");
        s.wait_undo();
        let doc = s.get_mut(&note).expect("doc");
        assert_eq!(doc.history.undo_groups(), 2);
        doc.undo().expect("undo");
        doc.undo().expect("undo");
        assert_eq!(doc.text, "a\nb");
        assert!(s.save(&note).expect("save"));
        drop(s);

        let mut s = store(Some(hist.clone()));
        s.open(&note).expect("open");
        s.wait_undo();
        let doc = s.get_mut(&note).expect("doc");
        assert_eq!(
            (doc.history.undo_groups(), doc.history.redo_groups()),
            (0, 2)
        );
        doc.redo().expect("redo after a restart");
        assert_eq!(doc.text, "1a\nb");
        assert!(s.save(&note).expect("save"));
        drop(s);

        std::fs::write(&note, "1a\nbX").expect("changed by another program");
        let mut s = store(Some(hist));
        s.open(&note).expect("open");
        s.wait_undo();
        let doc = s.get_mut(&note).expect("doc");
        assert_eq!(doc.history.undo_groups(), 0);
        assert!(doc.history_dropped.is_some());
        drop(s);

        let mut s = store(None);
        s.open(&note).expect("open");
        assert_eq!(s.undo_loads_pending(), 0, "off: nothing is loaded");
    }

    #[test]
    fn a_check_answered_before_our_own_sync_save_is_not_an_external_change() {
        let d = tempfile::tempdir().expect("tmp");
        let note = d.path().join("n.md");
        std::fs::write(&note, "one").expect("write");
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let mut s = DocStore::new(d.path().join("untitled"));
        s.set_waker(&waker);
        s.open(&note).expect("open");
        while s.checks_pending() > 0 {
            s.poll_saves();
        }
        s.verify(&note);
        std::thread::sleep(std::time::Duration::from_millis(50));
        s.get_mut(&note).expect("doc").apply_edit(0..0, "A");
        assert!(s.save(&note).expect("save"));
        s.get_mut(&note).expect("doc").apply_edit(0..0, "B");
        while s.checks_pending() > 0 {
            s.poll_saves();
        }
        assert!(!s.get(&note).expect("doc").external_change);
    }

    #[test]
    fn stored_steps_restore_their_selections_and_early_typing_keeps_the_stored_history() {
        use crate::editor::selection::Sel;
        let d = tempfile::tempdir().expect("tmp");
        let (note, hist) = (d.path().join("n.md"), d.path().join("cache/history"));
        std::fs::write(&note, "alpha beta").expect("write");
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let store = || {
            let mut s = DocStore::new(d.path().join("untitled"));
            s.set_undo_dir(Some(hist.clone()), &waker);
            s
        };
        let mut s = store();
        s.open(&note).expect("open");
        s.wait_undo();
        let doc = s.get_mut(&note).expect("doc");
        let mut tx = Transaction::one(6..10, "gamma", Origin::Command);
        tx.select = Some(Selections::caret(11));
        let before = Selections::new(vec![Sel::new(6, 10), Sel::new(0, 2)], 0);
        doc.apply_at(tx, Some(before.clone()), Instant::now())
            .expect("edit");
        assert!(s.save(&note).expect("save"));
        drop(s);

        let mut s = store();
        s.open(&note).expect("open");
        s.wait_undo();
        let doc = s.get_mut(&note).expect("doc");
        let undone = doc.undo().expect("undo");
        assert_eq!(doc.text, "alpha beta");
        assert_eq!(undone.select, Some(before));
        let redone = doc.redo().expect("redo");
        assert_eq!(redone.select, Some(Selections::caret(11)));
        drop(s);

        let mut s = store();
        let doc = s.open(&note).expect("open");
        assert!(
            doc.apply_edit(0..0, "X"),
            "typed before the history arrives"
        );
        s.wait_undo();
        let doc = s.get_mut(&note).expect("doc");
        assert_eq!(doc.history.undo_groups(), 2, "stored steps kept below");
        doc.undo().expect("undo the new edit");
        doc.undo().expect("undo the stored step");
        assert_eq!(doc.text, "alpha beta");
    }

    #[test]
    fn a_stored_selection_outside_the_text_is_not_restored() {
        use crate::editor::history::{Saved, SavedGroup, SavedSel};
        let mut d = Doc::scratch("ab");
        let sel = SavedSel {
            ranges: vec![(99, 99)],
            primary: 0,
        };
        d.history.import(
            Saved {
                undo: vec![SavedGroup {
                    edits: vec![(0, 1, String::new())],
                    origin: 0,
                    at_ms: 0,
                    restore: Some(sel),
                    other: None,
                    peer: 0,
                    undid: Vec::new(),
                }],
                redo: Vec::new(),
                peers: Vec::new(),
            },
            Instant::now(),
        );
        let a = d.undo().expect("undo");
        assert_eq!((d.text.as_str(), a.select), ("b", None));
    }

    #[test]
    fn clearing_removes_stored_histories_even_when_keeping_is_off_and_drops_late_writes() {
        let d = tempfile::tempdir().expect("tmp");
        let (note, hist) = (d.path().join("n.md"), d.path().join("cache/history"));
        std::fs::write(&note, "a").expect("write");
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let mut s = DocStore::new(d.path().join("untitled"));
        s.set_undo_dir(Some(hist.clone()), &waker);
        s.open(&note).expect("open");
        s.wait_undo();
        s.get_mut(&note).expect("doc").apply_edit(1..1, "b");
        let late = s.snapshot(&note).expect("job");
        assert!(s.save(&note).expect("save"));
        let file = crate::undo_store::sidecar(&hist, &note);
        assert!(file.exists());
        s.set_undo_dir(None, &waker);
        let h = s.clear_undo_histories(hist).expect("thread");
        assert_eq!(h.join().ok(), Some(1));
        assert!(!file.exists());
        assert_eq!(s.get(&note).map(|d| d.history.undo_groups()), Some(0));
        saver::run(late);
        assert!(
            !file.exists(),
            "a save queued before the clear writes no sidecar"
        );
    }

    #[test]
    fn selections_of_other_views_follow_edits_made_elsewhere() {
        use crate::editor::selection::Sel;
        let mut d = Doc::scratch("alpha beta gamma");
        let (since, other) = (
            d.version,
            Selections::new(vec![Sel::new(6, 10), Sel::new(11, 11)], 0),
        );
        d.apply_edit(0..0, ">> ").then_some(()).expect("before");
        d.apply_edit(10..10, "XY")
            .then_some(())
            .expect("inside beta");
        d.apply_edit(18..19, "").then_some(()).expect("after it");
        assert_eq!(d.text, ">> alpha bXYeta gama");
        let m = d.map_selections(since, &other).expect("mapped");
        assert_eq!(
            m.ranges()
                .iter()
                .map(|s| (s.anchor, s.head))
                .collect::<Vec<_>>(),
            [(9, 15), (16, 16)]
        );
        assert_eq!(
            &d.text[9..15],
            "bXYeta",
            "the selection still covers the word, with what was typed into it"
        );
        let v = d.version;
        d.undo().expect("undo");
        assert_eq!(
            d.map_selections(v, &Selections::caret(19))
                .map(|s| s.primary().head),
            Some(20)
        );
        d.version += 1;
        assert!(d.map_selections(since, &other).is_none());
        assert!(d.map_selections(d.version, &other).is_some());
    }

    #[test]
    fn a_tab_follows_edits_made_elsewhere_and_clamps_after_a_reload() {
        let mut d = Doc::scratch("one two three");
        let mut t = crate::tabs::Tab::new(1, d.path.clone());
        t.set_sel(Selections::single(4..7));
        t.follow(&d);
        d.apply_edit(0..0, "zero ").then_some(()).expect("edit");
        t.follow(&d);
        assert_eq!(
            (t.sel.primary_range(), t.cursor.clone()),
            (9..12, Some(9..12)),
            "\"two\" again"
        );
        t.cursor = Some(0..1);
        d.apply_edit(0..0, "x").then_some(()).expect("edit");
        t.follow(&d);
        assert_eq!(t.sel.primary_range(), 9..12);
        t.cursor = Some(9..12);
        d.text.truncate(5);
        d.version += 1;
        t.follow(&d);
        assert_eq!(t.sel.primary_range(), 5..5);
    }

    #[test]
    fn history_after_1000_single_char_edits_in_a_20mb_note_is_small() {
        let mut d = Doc::scratch(&"x".repeat(20 << 20));
        let t0 = Instant::now();
        for i in 0..1000usize {
            let tx = Transaction::one(10_000 + i..10_000 + i, "a", Origin::Typing);
            d.apply_at(tx, None, t0 + std::time::Duration::from_secs(2 * i as u64))
                .unwrap();
        }
        eprintln!(
            "HISTORY 20 MB note, 1000 single-char edits: {} groups, {} bytes (bound 32 MiB)",
            d.history.undo_groups(),
            d.history.undo_bytes()
        );
        assert_eq!(d.history.undo_groups(), 1000);
        assert!(
            d.history.undo_bytes() < 1 << 20,
            "{}",
            d.history.undo_bytes()
        );
    }

    #[test]
    fn versions_never_repeat_across_documents_or_reopens() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a.md"), t.path().join("b.md"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let mut s = DocStore::default();
        let va = s.open(&a).unwrap().version;
        let vb = s.open(&b).unwrap().version;
        assert_ne!(va, vb);
        s.get_mut(&a).unwrap().touch();
        s.remove(&a);
        let again = s.open(&a).unwrap();
        assert!(
            again.version != va && again.version != va + 1,
            "a reopened note must not look like the earlier state"
        );
        assert!(!again.is_dirty());
    }

    #[test]
    fn editing_back_to_the_saved_text_is_clean() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "hello\nworld").unwrap();
        let mut s = DocStore::default();
        let d = s.open(&p).unwrap();
        assert!(d.apply_edit(5..5, "!") && d.is_dirty());
        assert!(
            d.apply_edit(5..6, "") && !d.is_dirty(),
            "typed and deleted: back to the saved text"
        );
        assert!(d.apply_edit(0..1, "J") && d.is_dirty());
        assert!(d.apply_edit(0..1, "h") && !d.is_dirty());
        assert!(d.apply_edit(0..0, "x") && d.is_dirty());
        assert!(s.save(&p).unwrap());
        let d = s.get_mut(&p).unwrap();
        assert!(d.apply_edit(0..1, "") && d.is_dirty());
        assert!(d.apply_edit(0..0, "x") && !d.is_dirty());
    }

    #[test]
    fn a_save_job_shares_the_text_instead_of_copying_it() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "a").unwrap();
        let mut s = DocStore::default();
        assert!(s.open(&p).unwrap().apply_edit(0..0, "b"));
        let job = s.snapshot(&p).expect("job");
        assert!(std::ptr::eq(
            job.text.as_ptr(),
            s.get(&p).unwrap().shared_text().as_ptr()
        ));
    }

    #[test]
    fn shared_text_is_reused_until_the_text_changes() {
        let mut d = Doc::scratch("abc");
        let a = d.shared_text();
        assert!(Arc::ptr_eq(&a, &d.shared_text()));
        assert!(d.apply_edit(0..0, "x"));
        let b = d.shared_text();
        assert_eq!((&*a, &*b), ("abc", "xabc"));
        assert!(Arc::ptr_eq(&b, &d.shared_text()));
    }

    #[test]
    #[ignore = "timing probe: cargo test -p iron-sheets-app-core --release -- --ignored --nocapture"]
    fn hash_cost_on_5mb() {
        let text = "lorem ipsum dolor sit amet\n".repeat(190_000);
        let t = std::time::Instant::now();
        let h = (0..20).map(|_| hash_text(&text)).fold(0, |a, b| a ^ b);
        eprintln!(
            "{} bytes: {:?} per hash ({h})",
            text.len(),
            t.elapsed() / 20
        );
    }

    #[test]
    fn open_edit_save_reload() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, b"\xEF\xBB\xBFone\r\ntwo").unwrap();
        let mut s = DocStore::default();
        let d = s.open(&p).unwrap();
        assert_eq!(d.text, "one\ntwo");
        assert!(!d.is_dirty());
        assert!(d.apply_edit(3..3, "!"));
        assert!(d.is_dirty());
        assert!(!d.apply_edit(100..101, "x"));
        assert!(s.save(&p).unwrap());
        assert_eq!(std::fs::read(&p).unwrap(), b"\xEF\xBB\xBFone!\r\ntwo");
        assert!(!s.changed_on_disk(&p));
        std::fs::write(&p, "other").unwrap();
        s.reload(&p).unwrap();
        assert_eq!(s.get(&p).unwrap().text, "other");
        assert_eq!(s.loads, 2);
        s.close_if_unused(&p, |_| false);
        assert!(s.is_empty());
    }

    #[test]
    fn a_save_thread_that_cannot_start_is_reported_and_retried_not_written_inline() {
        struct NoopWaker;
        impl crate::platform::Waker for NoopWaker {
            fn wake(&self) {}
        }
        let waker: Arc<dyn crate::platform::Waker> = Arc::new(NoopWaker);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "hello").unwrap();
        let mut s = DocStore::default();
        assert!(s.open(&p).unwrap().apply_edit(0..0, "X"));
        s.saver.fail_spawn = true;
        s.save_async(&p, false, true, &waker);
        let f = s.poll_saves();
        assert_eq!(f.len(), 1);
        assert!(f[0].announce && f[0].error.is_some());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "hello");
        let d = s.get(&p).unwrap();
        assert!(d.is_dirty() && d.save_error.is_some() && d.last_save_fail.is_some());
        s.saver.fail_spawn = false;
        s.save_async(&p, false, false, &waker);
        let t0 = Instant::now();
        let mut f = Vec::new();
        while f.is_empty() && t0.elapsed() < std::time::Duration::from_secs(10) {
            f = s.poll_saves();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(f.len() == 1 && f[0].error.is_none());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "Xhello");
        assert!(!s.get(&p).unwrap().is_dirty());
    }

    #[test]
    fn a_sidecar_that_cannot_be_written_is_reported_once_per_note() {
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "hello").unwrap();
        let hist = t.path().join("history");
        std::fs::write(&hist, "a file, not a folder").unwrap();
        let mut s = DocStore::new(t.path().join("untitled"));
        s.set_undo_dir(Some(hist), &waker);
        s.open(&p).unwrap();
        s.wait_undo();
        let mut errors = 0;
        for i in 0..2 {
            assert!(s.get_mut(&p).unwrap().apply_edit(i..i, "X"));
            s.save_async(&p, false, false, &waker);
            let t0 = Instant::now();
            let mut f = Vec::new();
            while f.is_empty() && t0.elapsed() < std::time::Duration::from_secs(10) {
                f = s.poll_saves();
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert!(f.len() == 1 && f[0].error.is_none());
            errors += usize::from(f[0].hist_error.is_some());
        }
        assert_eq!(errors, 1);
    }

    #[test]
    fn a_stale_prefetched_text_is_replaced_after_the_background_check() {
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "one").unwrap();
        let mut s = DocStore::default();
        s.set_waker(&waker);
        s.prefetch.request(&p);
        s.prefetch.wait_idle(std::time::Duration::from_secs(5));
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&p, "changed outside").unwrap();
        assert_eq!(s.open(&p).unwrap().text, "one", "painted from the prefetch");
        let t0 = Instant::now();
        while s.get(&p).unwrap().text != "changed outside" && t0.elapsed().as_secs() < 10 {
            s.poll_saves();
            s.poll_reloads(&waker);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(s.get(&p).unwrap().text, "changed outside");
    }

    #[test]
    fn refuses_binary() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("b.md");
        std::fs::write(&p, b"ab\0cd").unwrap();
        assert!(DocStore::default().open(&p).is_err());
    }

    #[test]
    fn folder_rename_rekeys_docs() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("Notes");
        std::fs::create_dir(&a).unwrap();
        let p = a.join("a.md");
        std::fs::write(&p, "x").unwrap();
        let mut s = DocStore::default();
        s.open(&p).unwrap().apply_edit(0..0, "y");
        let to = t.path().join("Notes2");
        s.rename(&a, &to);
        let d = s.get(&to.join("a.md")).unwrap();
        assert!(d.is_dirty() && d.text == "yx" && d.path == to.join("a.md"));
        assert!(s.get(&p).is_none());
    }

    #[test]
    fn untitled_notes_are_empty_without_a_file_and_have_no_file_while_empty() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("untitled");
        let p = iron_sheets_core::untitled::path_for(&dir, 1);
        let mut s = DocStore::new(dir.clone());
        assert_eq!(s.open(&p).unwrap().text, "");
        assert!(!dir.exists() && s.loads == 0);
        assert!(s.open(&t.path().join("nope.md")).is_err());
        s.get_mut(&p).unwrap().apply_edit(0..0, "hi");
        assert!(s.save(&p).unwrap());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "hi");
        s.get_mut(&p).unwrap().apply_edit(0..2, "");
        assert!(s.save(&p).unwrap());
        assert!(!p.exists());
        assert!(!s.get(&p).unwrap().is_dirty());
    }

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % n
        }
    }

    fn piece(r: &mut Lcg) -> String {
        const BITS: [&str; 14] = [
            "a", "word", " ", "  ", "\n", "\n\n", "é", "字", "\u{a0}", "\u{2003}", "\t", "x y",
            "\r", "ab\ncd",
        ];
        (0..r.next(6)).map(|_| BITS[r.next(BITS.len())]).collect()
    }

    #[test]
    fn counts_follow_random_edits_exactly() {
        for seed in 0..60 {
            let mut r = Lcg(seed + 1);
            let mut doc = Doc::from_loaded(
                Path::new("n.md"),
                FileKind::Markdown,
                textio::LoadedText {
                    text: (0..r.next(40)).map(|_| piece(&mut r)).collect(),
                    line_ending: LineEnding::Lf,
                    bom: false,
                    lossy: false,
                    mtime: None,
                },
            );
            assert_eq!(doc.counts(), count_text(&doc.text));
            for step in 0..200 {
                let a = doc.text.floor_char_boundary(r.next(doc.text.len() + 1));
                let b = doc.text.floor_char_boundary(a + r.next(12));
                let ins = piece(&mut r);
                if step % 3 == 0 {
                    let from = doc.version;
                    let old = doc.text.clone();
                    doc.text.replace_range(a..b, &ins);
                    doc.touch();
                    let (p, s) = iron_sheets_md::diff_texts(&old, &doc.text);
                    doc.add_count_delta(from, count_delta(&old, &doc.text, p, s));
                } else if step % 7 == 1 {
                    let ins = if r.next(2) == 0 {
                        doc.text[a..b].chars().rev().collect()
                    } else {
                        ins
                    };
                    doc.text.replace_range(a..b, &ins);
                    doc.touch();
                    assert_eq!(
                        doc.counts(),
                        count_text(&doc.text),
                        "seed {seed} step {step}: unreported change"
                    );
                } else {
                    assert!(doc.apply_edit(a..b, &ins));
                }
                let c = doc.counts.get();
                assert_eq!(
                    c.version, doc.version,
                    "seed {seed} step {step}: counts were kept current"
                );
                assert_eq!(
                    (c.words, c.chars),
                    count_text(&doc.text),
                    "seed {seed} step {step}"
                );
            }
        }
    }

    #[test]
    fn counts_fall_back_to_a_full_count_when_stale() {
        let mut doc = Doc::from_loaded(
            Path::new("n.md"),
            FileKind::Markdown,
            textio::LoadedText {
                text: "a b".into(),
                line_ending: LineEnding::Lf,
                bom: false,
                lossy: false,
                mtime: None,
            },
        );
        assert_eq!(doc.counts(), (2, 3));
        doc.text.push_str(" c");
        doc.touch();
        doc.add_count_delta(doc.version - 1, (1, 2));
        assert_eq!(doc.counts(), (3, 5));
        doc.text.push_str(" d");
        doc.touch();
        assert_eq!(doc.counts(), (4, 7));
    }

    #[test]
    fn a_new_date_on_a_prefetched_note_is_no_conflict() {
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let d = tempfile::tempdir().expect("tmp");
        let note = d.path().join("n.md");
        std::fs::write(&note, "same").expect("write");
        let mut s = DocStore::new(d.path().join("untitled"));
        s.set_waker(&waker);
        s.prefetch.request_open(&note, waker.clone());
        s.prefetch.wait_idle(std::time::Duration::from_secs(30));
        std::fs::File::options()
            .write(true)
            .open(&note)
            .and_then(|f| f.set_modified(SystemTime::now() + Duration::from_secs(60)))
            .expect("mtime");
        let doc = s.take_open(&note).expect("ready").expect("ok");
        doc.apply_edit(0..0, "mine ");
        while s.checks_pending() > 0 {
            s.poll_saves();
            std::thread::sleep(Duration::from_millis(1));
        }
        let doc = s.get(&note).expect("doc");
        assert!(!doc.external_change && doc.is_dirty());
    }

    #[test]
    fn a_save_before_the_check_of_a_prefetched_note_keeps_the_newer_file() {
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        for in_background in [false, true] {
            let d = tempfile::tempdir().expect("tmp");
            let note = d.path().join("n.md");
            std::fs::write(&note, "old").expect("write");
            let mut s = DocStore::new(d.path().join("untitled"));
            s.set_waker(&waker);
            s.prefetch.request_open(&note, waker.clone());
            s.prefetch.wait_idle(std::time::Duration::from_secs(30));
            std::fs::write(&note, "newer").expect("changed by another program");
            let later = SystemTime::now() + Duration::from_secs(60);
            std::fs::File::options()
                .write(true)
                .open(&note)
                .and_then(|f| f.set_modified(later))
                .expect("mtime");
            let doc = s.take_open(&note).expect("ready").expect("ok");
            assert_eq!(doc.text, "old", "the prefetched text is shown");
            doc.apply_edit(0..0, "mine ");
            assert_eq!(s.checks_pending(), 1, "the check is not answered yet");
            if in_background {
                s.save_async(&note, false, false, &waker);
                s.flush();
            } else {
                assert!(s.save(&note).is_err(), "the save is refused");
            }
            assert_eq!(std::fs::read_to_string(&note).expect("read"), "newer");
            let doc = s.get(&note).expect("doc");
            assert!(doc.external_change && doc.is_dirty());
            assert_eq!(doc.text, "mine old");
        }
    }

    fn check_now(s: &mut DocStore, p: &Path) {
        s.verify(p);
        let t0 = Instant::now();
        while s.checks_pending() > 0 && t0.elapsed() < Duration::from_secs(10) {
            s.poll_saves();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(s.checks_pending(), 0);
    }

    #[test]
    fn an_outside_change_of_line_endings_or_bom_survives_the_next_save() {
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        let theirs: &[u8] = b"\xEF\xBB\xBFa\r\nb";
        for (checked, background) in [(true, false), (false, false), (false, true)] {
            for dirty in [false, true] {
                if !checked && !dirty {
                    continue;
                }
                std::fs::write(&p, "a\nb").unwrap();
                let mut s = DocStore::default();
                s.set_waker(&waker);
                s.open(&p).unwrap();
                if dirty {
                    assert!(s.get_mut(&p).unwrap().apply_edit(3..3, "c"));
                }
                std::fs::write(&p, theirs).unwrap();
                if checked {
                    check_now(&mut s, &p);
                    let d = s.get(&p).unwrap();
                    assert!(!d.external_change && d.is_dirty() == dirty);
                    assert_eq!((d.line_ending, d.bom), (LineEnding::Crlf, true));
                }
                if !dirty {
                    assert!(s.get_mut(&p).unwrap().apply_edit(3..3, "c"));
                }
                if background {
                    s.save_async(&p, false, false, &waker);
                    s.flush();
                } else {
                    s.save(&p).unwrap();
                }
                let got = std::fs::read(&p).unwrap();
                assert_eq!(
                    got, b"\xEF\xBB\xBFa\r\nbc",
                    "{checked} {background} {dirty}"
                );
                let d = s.get(&p).unwrap();
                assert!(!d.is_dirty() && !d.external_change);
                assert_eq!((d.line_ending, d.bom), (LineEnding::Crlf, true));
            }
        }
    }

    #[test]
    fn one_line_keeps_crlf_and_mixed_line_endings_do_not_reload() {
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        for bytes in [&b"a\r\nb"[..], b"a\r\nb\nc\r\n"] {
            std::fs::write(&p, bytes).unwrap();
            let mut s = DocStore::default();
            s.set_waker(&waker);
            let len = s.open(&p).unwrap().text.len();
            assert!(s.get_mut(&p).unwrap().apply_edit(1..len, ""));
            s.save(&p).unwrap();
            check_now(&mut s, &p);
            check_now(&mut s, &p);
            assert_eq!(s.reloading(), 0);
            assert_eq!(s.get(&p).unwrap().line_ending, LineEnding::Crlf);
        }
    }

    #[test]
    fn discarded_edits_stay_discarded_when_reopened_during_a_save() {
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        for discard in [false, true] {
            std::fs::write(&p, "base").unwrap();
            let mut s = DocStore::default();
            assert!(s.open(&p).unwrap().apply_edit(0..0, "saved "));
            s.save_async(&p, false, false, &waker);
            assert!(s.get_mut(&p).unwrap().apply_edit(0..0, "discarded "));
            if discard {
                s.discard(&p);
            } else {
                s.remove(&p);
            }
            assert_eq!(s.take_open(&p).unwrap().unwrap().text, "saved base");
            assert_eq!(s.open(&p).unwrap().text, "saved base");
            s.flush();
            assert!(!s.get(&p).unwrap().is_dirty());
            assert!(s.get_mut(&p).unwrap().undo().is_none());
            assert_eq!(std::fs::read_to_string(&p).unwrap(), "saved base");
        }
    }

    #[test]
    fn a_wanted_save_that_waits_for_another_is_written_after_closing() {
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "base").unwrap();
        for (discard, want) in [(false, "second first base"), (true, "first base")] {
            std::fs::write(&p, "base").unwrap();
            let mut s = DocStore::default();
            assert!(s.open(&p).unwrap().apply_edit(0..0, "first "));
            s.save_async(&p, true, false, &waker);
            assert!(s.get_mut(&p).unwrap().apply_edit(0..0, "second "));
            s.save_async(&p, true, false, &waker);
            assert!(s.get_mut(&p).unwrap().apply_edit(0..0, "discarded "));
            if discard {
                s.discard(&p);
            } else {
                s.remove(&p);
            }
            s.flush();
            assert_eq!(std::fs::read_to_string(&p).unwrap(), want);
            assert!(s.get(&p).is_none(), "closed after the last save");
        }
    }

    #[test]
    fn open_and_reload_clear_stale_open_results() {
        struct NoopWaker;
        impl crate::platform::Waker for NoopWaker {
            fn wake(&self) {}
        }

        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("note.md");
        std::fs::write(&p, "v1").unwrap();

        let mut s = DocStore::default();
        let waker: std::sync::Arc<dyn crate::platform::Waker> = std::sync::Arc::new(NoopWaker);
        s.prefetch.request_open(&p, waker.clone());
        s.prefetch.wait_idle(std::time::Duration::from_secs(30));

        std::fs::write(&p, "v2").unwrap();
        assert_eq!(s.open(&p).unwrap().text, "v2");
        assert!(
            s.prefetch.take_open(&p).is_none(),
            "synchronous open clears stale open_results"
        );

        s.prefetch.request_open(&p, waker);
        s.prefetch.wait_idle(std::time::Duration::from_secs(30));
        std::fs::write(&p, "v3").unwrap();
        s.reload(&p).unwrap();
        assert_eq!(s.get(&p).unwrap().text, "v3");
        assert!(
            s.prefetch.take_open(&p).is_none(),
            "reload clears stale open_results"
        );
    }

    #[test]
    fn request_open_and_hover_prefetch_seed_counts_without_full_recount() {
        struct NoopWaker;
        impl crate::platform::Waker for NoopWaker {
            fn wake(&self) {}
        }

        let t = tempfile::tempdir().unwrap();
        let waker: std::sync::Arc<dyn crate::platform::Waker> = std::sync::Arc::new(NoopWaker);

        let p_open = t.path().join("open.md");
        std::fs::write(&p_open, "hello wörld\nsecond   line\twith\u{a0}tabs\n").unwrap();
        let mut s = DocStore::default();
        s.prefetch.request_open(&p_open, waker);
        s.prefetch.wait_idle(std::time::Duration::from_secs(30));
        let doc = s.take_open(&p_open).expect("ready").expect("ok");
        assert_eq!(doc.full_count_runs(), 0);
        assert_eq!(
            doc.lines.0, doc.version,
            "the loader's line starts are current: no rebuild on the UI thread"
        );
        assert_eq!(doc.lines.1, LineIndex::new(&doc.text));
        let expected = count_text(&doc.text);
        assert_eq!(doc.counts(), expected);
        assert_eq!(
            doc.full_count_runs(),
            0,
            "Frame 1 doc.counts() must not run a full recount"
        );
        assert!(doc.apply_edit(0..0, "extra "));
        assert_eq!(doc.counts(), count_text(&doc.text));
        assert_eq!(doc.full_count_runs(), 0);

        let p_hover = t.path().join("hover.md");
        std::fs::write(&p_hover, "one two three\nfour").unwrap();
        s.prefetch.request(&p_hover);
        s.prefetch.wait_idle(std::time::Duration::from_secs(30));
        let doc = s.open(&p_hover).expect("ok");
        assert_eq!(doc.lines.0, doc.version);
        assert_eq!(doc.lines.1, LineIndex::new(&doc.text));
        assert_eq!(doc.counts(), count_text(&doc.text));
        assert_eq!(
            doc.full_count_runs(),
            0,
            "hover-prefetched open must also seed counts"
        );
    }

    #[test]
    fn open_and_take_open_preserve_error_strings_and_lossy_read_only() {
        struct NoopWaker;
        impl crate::platform::Waker for NoopWaker {
            fn wake(&self) {}
        }

        let t = tempfile::tempdir().unwrap();
        let waker: std::sync::Arc<dyn crate::platform::Waker> = std::sync::Arc::new(NoopWaker);
        let mut s = DocStore::default();

        let bin = t.path().join("bin.md");
        std::fs::write(&bin, b"abc\0def").unwrap();
        assert_eq!(
            s.open(&bin).err().expect("binary err").to_string(),
            "binary file, not opened"
        );
        s.prefetch.request_open(&bin, waker.clone());
        s.prefetch.wait_idle(std::time::Duration::from_secs(30));
        assert_eq!(
            s.take_open(&bin)
                .expect("ready")
                .err()
                .expect("binary err")
                .to_string(),
            "binary file, not opened"
        );

        let big = t.path().join("big.md");
        std::fs::File::create(&big)
            .unwrap()
            .set_len(MAX_TEXT_BYTES + 1)
            .unwrap();
        assert_eq!(
            s.open(&big).err().expect("big err").to_string(),
            "file is too large to open"
        );
        s.prefetch.request_open(&big, waker.clone());
        s.prefetch.wait_idle(std::time::Duration::from_secs(30));
        assert_eq!(
            s.take_open(&big)
                .expect("ready")
                .err()
                .expect("big err")
                .to_string(),
            "file is too large to open"
        );

        let bad_utf8 = t.path().join("bad_utf8.md");
        std::fs::write(&bad_utf8, b"hello \xFF world").unwrap();
        let sync_doc = s.open(&bad_utf8).expect("lossy opens read-only");
        assert!(sync_doc.read_only);
        assert_eq!(sync_doc.text, "hello \u{FFFD} world");

        let bad_utf8_async = t.path().join("bad_utf8_async.md");
        std::fs::write(&bad_utf8_async, b"hello \xFF async").unwrap();
        s.prefetch.request_open(&bad_utf8_async, waker.clone());
        s.prefetch.wait_idle(std::time::Duration::from_secs(30));
        let async_doc = s
            .take_open(&bad_utf8_async)
            .expect("ready")
            .expect("lossy opens read-only");
        assert!(async_doc.read_only);
        assert_eq!(async_doc.text, "hello \u{FFFD} async");
        assert_eq!(async_doc.counts(), count_text(&async_doc.text));
        assert_eq!(async_doc.full_count_runs(), 0);

        let missing = t.path().join("missing.md");
        assert_eq!(
            s.open(&missing).err().expect("missing err").kind(),
            io::ErrorKind::NotFound
        );
        s.prefetch.request_open(&missing, waker);
        s.prefetch.wait_idle(std::time::Duration::from_secs(30));
        assert_eq!(
            s.take_open(&missing)
                .expect("ready")
                .err()
                .expect("missing err")
                .kind(),
            io::ErrorKind::NotFound
        );

        let rel = t.path().join("reload.md");
        std::fs::write(&rel, "ok").unwrap();
        s.open(&rel).unwrap();
        std::fs::write(&rel, b"bad\0bin").unwrap();
        assert_eq!(
            s.reload(&rel).unwrap_err().to_string(),
            "binary file, not opened"
        );
        assert_eq!(s.get(&rel).unwrap().text, "ok");
        std::fs::File::create(&rel)
            .unwrap()
            .set_len(MAX_TEXT_BYTES + 1)
            .unwrap();
        assert_eq!(
            s.reload(&rel).unwrap_err().to_string(),
            "file is too large to open"
        );
        std::fs::write(&rel, b"lossy \xFF text").unwrap();
        s.reload(&rel).unwrap();
        assert!(s.get(&rel).unwrap().read_only);
    }

    #[test]
    fn a_dead_save_thread_is_told_and_the_note_stays_dirty() {
        let t = tempfile::tempdir().unwrap();
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        for closed in [false, true] {
            let p = t.path().join(format!("{closed}.md"));
            std::fs::write(&p, "old").unwrap();
            let mut s = DocStore::default();
            s.open(&p).unwrap().apply_edit(0..0, "new ");
            s.save_async(&p, true, false, &waker);
            if closed {
                s.remove(&p);
            }
            s.saver.die();
            let done = s.poll_saves();
            assert_eq!(done.len(), 1, "closed {closed}");
            assert!(done[0].error.is_some());
            assert_eq!(done[0].reopen, closed);
            let d = s.get(&p).expect("kept");
            assert!(d.is_dirty() && d.save_error.is_some());
            assert!(!s.any_saving());
        }
    }
}
