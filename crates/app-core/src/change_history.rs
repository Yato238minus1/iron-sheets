use crate::command::Command;
use crate::editor::history::{StepView, UndoPlan, one_edit, plan_undo, reconstruct, wall_ms};
use crate::editor::selection::Selections;
use crate::editor::transaction::{Origin, Transaction};
use crate::i18n::{fill, tr};
use crate::platform::Waker;
use crate::state::{AppState, CoreMut};
use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::FileKind;
use iron_sheets_core::watch::FsEvent;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const JOURNAL: &str = "journal";
const ROTATED: &str = "journal-";
const KEEP_ROTATED: usize = 2;
const ROTATE_AT: u64 = 10 * 1024 * 1024;
const FRAME_MAGIC: [u8; 4] = *b"ISJ2";
const FRAME_HEAD: usize = 12;
const DEDUP_MS: u64 = 5000;
const DIFF_LINES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileEvent {
    Created(PathBuf),
    Renamed(PathBuf, PathBuf),
    Trashed(PathBuf),
    Removed(PathBuf),
    Restored(PathBuf),
}

impl FileEvent {
    pub fn path(&self) -> &Path {
        match self {
            FileEvent::Created(p)
            | FileEvent::Trashed(p)
            | FileEvent::Removed(p)
            | FileEvent::Restored(p) => p,
            FileEvent::Renamed(_, to) => to,
        }
    }

    fn touches(&self, p: &Path) -> bool {
        match self {
            FileEvent::Renamed(from, to) => from == p || to == p,
            e => e.path() == p,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub at_ms: u64,
    pub event: FileEvent,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LoadState {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed(String),
}

#[derive(Debug, Clone)]
pub(crate) struct PlanReq {
    path: PathBuf,
    step: usize,
    version: u64,
    closure: bool,
}

enum Job {
    Plan(PlanReq, Vec<Arc<Transaction>>),
    Append(JournalEntry),
    Load(u64),
    Clear,
    Restore(PathBuf),
}

enum Msg {
    Planned(PlanReq, Option<UndoPlan>),
    Loaded(u64, Result<Vec<JournalEntry>, String>),
    Restored(PathBuf, Result<(), String>),
}

pub struct Journal {
    dir: PathBuf,
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Msg>>,
    entries: Vec<JournalEntry>,
    since_load: usize,
    epoch: u64,
    pub state: LoadState,
    pub restoring: usize,
    pub planning: usize,
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

pub fn encode_frame(e: &JournalEntry) -> Option<Vec<u8>> {
    let body = postcard::to_stdvec(e).ok()?;
    let mut out = FRAME_MAGIC.to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&crc32(&body).to_le_bytes());
    out.extend_from_slice(&body);
    Some(out)
}

fn frame_at(bytes: &[u8]) -> Option<(JournalEntry, usize)> {
    let head = bytes.get(..FRAME_HEAD)?;
    if head[..4] != FRAME_MAGIC {
        return None;
    }
    let n = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let crc = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
    let body = bytes.get(FRAME_HEAD..FRAME_HEAD.checked_add(n)?)?;
    if crc32(body) != crc {
        return None;
    }
    Some((postcard::from_bytes(body).ok()?, FRAME_HEAD + n))
}

pub fn decode_frames(bytes: &[u8]) -> Vec<JournalEntry> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + FRAME_HEAD <= bytes.len() {
        match frame_at(&bytes[i..]) {
            Some((e, n)) => {
                out.push(e);
                i += n;
            }
            None => i += 1,
        }
    }
    out
}

fn rotated(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(ROTATED))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn append(dir: &Path, e: &JournalEntry) -> std::io::Result<()> {
    let Some(frame) = encode_frame(e) else {
        return Ok(());
    };
    std::fs::create_dir_all(dir)?;
    let file = dir.join(JOURNAL);
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > ROTATE_AT) {
        let name = format!("{ROTATED}{:016}-{}", wall_ms(), std::process::id());
        match std::fs::rename(&file, dir.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let old = rotated(dir);
        for p in &old[..old.len().saturating_sub(KEEP_ROTATED)] {
            let _ = std::fs::remove_file(p);
        }
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(&frame)
}

fn load(dir: &Path) -> Result<Vec<JournalEntry>, String> {
    let mut out = Vec::new();
    for p in rotated(dir).into_iter().chain([dir.join(JOURNAL)]) {
        match std::fs::read(&p) {
            Ok(b) => out.extend(decode_frames(&b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(out)
}

fn clear_files(dir: &Path) {
    for p in rotated(dir).into_iter().chain([dir.join(JOURNAL)]) {
        let _ = std::fs::remove_file(p);
    }
}

impl Journal {
    pub fn new(dir: PathBuf) -> Journal {
        Journal {
            dir,
            tx: None,
            rx: None,
            entries: Vec::new(),
            since_load: 0,
            epoch: 0,
            state: LoadState::Idle,
            restoring: 0,
            planning: 0,
        }
    }

    pub fn entries(&self) -> &[JournalEntry] {
        &self.entries
    }

    fn send(&mut self, job: Job, waker: &Arc<dyn Waker>) {
        if self.tx.is_none() {
            let (tx, jobs) = unbounded::<Job>();
            let (done, rx) = unbounded();
            let (dir, w) = (self.dir.clone(), waker.clone());
            let spawned = std::thread::Builder::new()
                .name("iron-sheets-journal".into())
                .spawn(move || {
                    for job in jobs {
                        let msg = match job {
                            Job::Plan(req, steps) => {
                                let plan = plan_undo(&steps, req.step);
                                Msg::Planned(req, plan)
                            }
                            Job::Append(e) => {
                                let _ = append(&dir, &e);
                                continue;
                            }
                            Job::Load(epoch) => Msg::Loaded(epoch, load(&dir)),
                            Job::Clear => {
                                clear_files(&dir);
                                continue;
                            }
                            Job::Restore(p) => {
                                let r = iron_sheets_core::ops::restore_from_trash(&p)
                                    .map_err(|e| e.to_string());
                                Msg::Restored(p, r)
                            }
                        };
                        if done.send(msg).is_err() {
                            return;
                        }
                        w.wake();
                    }
                });
            if spawned.is_err() {
                return;
            }
            self.tx = Some(tx);
            self.rx = Some(rx);
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(job);
        }
    }

    pub fn record(&mut self, event: FileEvent, waker: &Arc<dyn Waker>) {
        let e = JournalEntry {
            at_ms: wall_ms(),
            event,
        };
        self.entries.push(e.clone());
        self.send(Job::Append(e), waker);
    }

    pub fn load(&mut self, waker: &Arc<dyn Waker>) {
        if self.state == LoadState::Idle {
            self.state = LoadState::Loading;
            self.since_load = self.entries.len();
            self.send(Job::Load(self.epoch), waker);
        }
    }

    pub fn retry(&mut self, waker: &Arc<dyn Waker>) {
        if matches!(self.state, LoadState::Failed(_)) {
            self.state = LoadState::Idle;
            self.load(waker);
        }
    }

    pub fn clear(&mut self, waker: &Arc<dyn Waker>) {
        self.epoch += 1;
        self.entries.clear();
        self.since_load = 0;
        self.state = match self.state {
            LoadState::Loading | LoadState::Ready => LoadState::Ready,
            _ => LoadState::Idle,
        };
        self.send(Job::Clear, waker);
    }

    fn plan(&mut self, req: PlanReq, steps: Vec<Arc<Transaction>>, waker: &Arc<dyn Waker>) {
        self.planning += 1;
        self.send(Job::Plan(req, steps), waker);
    }

    pub fn restore(&mut self, path: PathBuf, waker: &Arc<dyn Waker>) {
        self.restoring += 1;
        self.send(Job::Restore(path), waker);
    }

    fn recently(&self, p: &Path, now: u64) -> bool {
        self.entries
            .iter()
            .rev()
            .take_while(|e| now.saturating_sub(e.at_ms) < DEDUP_MS)
            .any(|e| e.event.touches(p))
    }

    #[cfg(test)]
    fn wait(&mut self) -> Option<Msg> {
        self.rx
            .as_ref()?
            .recv_timeout(std::time::Duration::from_secs(10))
            .ok()
    }

    fn take_loaded(&mut self, epoch: u64, r: Result<Vec<JournalEntry>, String>) {
        if epoch != self.epoch {
            return;
        }
        match r {
            Ok(mut v) => {
                v.extend(self.entries.drain(self.since_load.min(self.entries.len())..));
                self.entries = v;
                self.state = LoadState::Ready;
            }
            Err(e) => self.state = LoadState::Failed(e),
        }
    }
}

fn is_note_file(p: &Path) -> bool {
    !p.file_name()
        .and_then(|n| n.to_str())
        .is_none_or(|n| n.starts_with('.'))
        && !matches!(FileKind::from_path(p), FileKind::Other)
}

pub fn on_fs<U>(state: &mut AppState<U>, evs: &[FsEvent]) {
    let now = wall_ms();
    for e in evs {
        if let FsEvent::Removed(p) = e {
            if is_note_file(p)
                && state.workspace.root_of(p).is_some()
                && !state.journal.recently(p, now)
            {
                state
                    .journal
                    .record(FileEvent::Removed(p.clone()), &state.waker);
            }
        }
    }
}

pub(crate) fn record(state: &mut CoreMut<'_>, event: FileEvent) {
    state.journal.record(event, state.waker);
}

pub fn poll<U>(state: &mut AppState<U>) {
    let Some(rx) = state.journal.rx.clone() else {
        return;
    };
    while let Ok(m) = rx.try_recv() {
        match m {
            Msg::Planned(req, plan) => {
                state.journal.planning = state.journal.planning.saturating_sub(1);
                finish_plan(&mut state.core_mut(), req, plan);
            }
            Msg::Loaded(epoch, r) => state.journal.take_loaded(epoch, r),
            Msg::Restored(p, r) => {
                state.journal.restoring = state.journal.restoring.saturating_sub(1);
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match r {
                    Ok(()) => {
                        if let Some(dir) = p.parent() {
                            state.tree.invalidate(dir);
                        }
                        state.indexer.file_changed(p.clone());
                        state.journal.record(FileEvent::Restored(p.clone()), &state.waker);
                        state
                            .status
                            .info(fill(tr("Restored {name} from the trash"), &[("name", &name)]));
                    }
                    Err(e) => state.status.error(fill(
                        tr("Cannot restore {name}: {error}"),
                        &[("name", &name), ("error", &e)],
                    )),
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Redo(usize),
    Now,
    Undo(usize),
    Dropped(u64),
}

pub fn row_count(redo: usize, undo: usize, dropped: bool) -> usize {
    redo + 1 + undo + dropped as usize
}

pub fn row_at(i: usize, redo: usize, undo: usize, dropped: Option<u64>) -> Option<Row> {
    if i < redo {
        return Some(Row::Redo(i));
    }
    if i == redo {
        return Some(Row::Now);
    }
    let j = i - redo - 1;
    if j < undo {
        return Some(Row::Undo(undo - 1 - j));
    }
    dropped.filter(|_| j == undo).map(Row::Dropped)
}

pub fn origin_label(o: Origin) -> &'static str {
    match o {
        Origin::Typing | Origin::Ime => tr("Typing"),
        Origin::Paste => tr("Paste"),
        Origin::Command => tr("Command"),
        Origin::Replace => tr("Replace"),
        Origin::Undo => tr("Undo/redo"),
        Origin::SelectiveUndo => tr("Undo of an earlier step"),
        Origin::Remote(_) => tr("Collaborator"),
    }
}

pub struct Summary {
    pub added: usize,
    pub removed: usize,
    pub snippet: String,
}

fn short(s: &str, n: usize) -> String {
    let flat: String = s
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .take(n + 1)
        .collect();
    if flat.chars().count() > n {
        let cut: String = flat.chars().take(n).collect();
        format!("{cut}…")
    } else {
        flat
    }
}

pub fn summary(s: &StepView<'_>) -> Summary {
    let added = s.inverse.edits.iter().map(|e| e.range.len()).sum();
    let removed = s.inverse.edits.iter().map(|e| e.insert.len()).sum();
    let snippet = s
        .inverse
        .edits
        .iter()
        .find(|e| !e.insert.trim().is_empty())
        .map(|e| short(e.insert.trim(), 40))
        .unwrap_or_default();
    Summary {
        added,
        removed,
        snippet,
    }
}

pub fn ago(now_ms: u64, at_ms: u64) -> String {
    let s = now_ms.saturating_sub(at_ms) / 1000;
    let (n, unit) = match s {
        0..60 => return tr("<1 min ago").to_string(),
        60..3600 => (s / 60, tr("min")),
        3600..86400 => (s / 3600, tr("h")),
        _ => (s / 86400, tr("d")),
    };
    fill(
        tr("{n} {unit} ago"),
        &[("n", &n.to_string()), ("unit", unit)],
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct StepDiff {
    pub line: usize,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub more: bool,
    pub before: Arc<str>,
    pub after: Arc<str>,
}

fn lines_of(text: &str, a: usize, b: usize) -> (usize, Vec<String>, bool) {
    let start = text[..a].rfind('\n').map_or(0, |i| i + 1);
    let end = text[b..].find('\n').map_or(text.len(), |i| b + i);
    let all: Vec<&str> = text[start..end].split('\n').collect();
    let more = all.len() > DIFF_LINES;
    let line = text[..start].matches('\n').count() + 1;
    (
        line,
        all.into_iter().take(DIFF_LINES).map(str::to_owned).collect(),
        more,
    )
}

pub fn step_diff(before: String, after: String) -> StepDiff {
    let (line, removed, added, more) = match one_edit(&before, &after, Origin::Command) {
        Some(tx) => {
            let e = &tx.edits[0];
            let (line, removed, m1) = lines_of(&before, e.range.start, e.range.end);
            let end = e.range.start + e.insert.len();
            let (_, added, m2) = lines_of(&after, e.range.start, end);
            (line, removed, added, m1 || m2)
        }
        None => (1, Vec::new(), Vec::new(), false),
    };
    StepDiff {
        line,
        removed,
        added,
        more,
        before: before.into(),
        after: after.into(),
    }
}

pub fn spawn_diff(
    text: Arc<str>,
    newer: Vec<Arc<Transaction>>,
    waker: Arc<dyn Waker>,
) -> Receiver<Option<StepDiff>> {
    let (tx, rx) = unbounded();
    let run = move || {
        let d = reconstruct(&text, &newer).map(|(b, a)| step_diff(b, a));
        let _ = tx.send(d);
        waker.wake();
    };
    let _ = std::thread::Builder::new()
        .name("iron-sheets-step-diff".into())
        .spawn(run);
    rx
}

pub(crate) fn selective_undo(
    state: &mut CoreMut<'_>,
    path: &Path,
    step: usize,
    version: u64,
    closure: bool,
) {
    let Some(doc) = state.docs.get(path) else {
        return;
    };
    if doc.version != version {
        state
            .status
            .error(tr("The note changed meanwhile: pick the step again"));
        return;
    }
    let Some(steps) = doc.history().map(|h| h.undo_steps()) else {
        state
            .status
            .error(tr("This step can no longer be undone"));
        return;
    };
    let req = PlanReq {
        path: path.to_path_buf(),
        step,
        version,
        closure,
    };
    state.journal.plan(req, steps, state.waker);
}

fn finish_plan(state: &mut CoreMut<'_>, req: PlanReq, plan: Option<UndoPlan>) {
    let PlanReq {
        path,
        step,
        version,
        closure,
    } = req;
    let path = path.as_path();
    if state.docs.get(path).is_none_or(|d| d.version != version) {
        state
            .status
            .error(tr("The note changed meanwhile: pick the step again"));
        return;
    }
    let Some(plan) = plan else {
        state
            .status
            .error(tr("This step can no longer be undone"));
        return;
    };
    if plan.steps.len() > 1 && !closure {
        let later = plan.steps.len() - 1;
        let msg = fill(
            tr("Later edits ({n}) changed the same text. Undo this step together with them? Nothing else changes."),
            &[("n", &later.to_string())],
        );
        state.dialogs.confirm(
            tr("Undo an earlier step"),
            msg,
            tr("Undo all of them"),
            vec![Command::SelectiveUndo {
                path: path.to_path_buf(),
                step,
                version,
                closure: true,
            }],
        );
        return;
    }
    let Some(doc) = state.docs.get_mut(path) else {
        return;
    };
    match doc.apply_undo_plan(&plan) {
        Ok(Some(tx)) => {
            let at = tx.edits[0].range.start + tx.edits[0].insert.len();
            if let Some(i) = state.tabs.find(path) {
                state.tabs.tabs[i].pending_cursor = Some(at..at);
            }
            state.status.info(if plan.steps.len() > 1 {
                fill(
                    tr("Undid {n} steps"),
                    &[("n", &plan.steps.len().to_string())],
                )
            } else {
                tr("Undid the step").to_string()
            });
        }
        Ok(None) => state.status.info(tr("Nothing to undo: the text is unchanged")),
        Err(e) => state.status.error(fill(
            tr("Edit refused: {error}"),
            &[("error", &e.to_string())],
        )),
    }
}

pub(crate) fn restore_tx(
    state: &mut CoreMut<'_>,
    path: &Path,
    version: u64,
    text: &str,
) -> Option<Transaction> {
    let doc = state.docs.get(path)?;
    if doc.version != version {
        state
            .status
            .error(tr("The note changed meanwhile: pick the step again"));
        return None;
    }
    let mut tx = one_edit(&doc.text, text, Origin::Replace)?;
    let at = tx.edits[0].range.start + tx.edits[0].insert.len();
    tx.select = Some(Selections::caret(at));
    state.status.info(tr("Restored this version"));
    Some(tx)
}

pub(crate) fn redo_steps(state: &mut CoreMut<'_>, path: &Path, version: u64, count: usize) {
    let Some(doc) = state.docs.get_mut(path) else {
        return;
    };
    if doc.version != version {
        return;
    }
    let mut at = None;
    for _ in 0..count {
        match doc.redo() {
            Some(a) => {
                at = a
                    .tx
                    .and_then(|t| t.edits.first().map(|e| e.range.start + e.insert.len()))
            }
            None => break,
        }
    }
    if let (Some(at), Some(i)) = (at, state.tabs.find(path)) {
        state.tabs.tabs[i].pending_cursor = Some(at..at);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ages_start_at_minutes() {
        crate::i18n::isolate_thread();
        assert_eq!(super::ago(59_999, 0), "<1 min ago");
        assert_eq!(super::ago(60_000, 0), "1 min ago");
        assert_eq!(super::ago(7_200_000, 0), "2 h ago");
    }

    use super::*;

    fn entry(at_ms: u64, p: &str) -> JournalEntry {
        JournalEntry {
            at_ms,
            event: FileEvent::Trashed(p.into()),
        }
    }

    #[test]
    fn frames_resync_past_a_torn_frame_in_the_middle_and_at_the_tail() {
        let d = tempfile::tempdir().expect("tmp");
        let (a, b, c) = (entry(1, "a.md"), entry(2, "b.md"), entry(3, "c.md"));
        append(d.path(), &a).expect("append");
        let mut bytes = std::fs::read(d.path().join(JOURNAL)).expect("read");
        let torn = encode_frame(&b).expect("frame");
        bytes.extend_from_slice(&torn[..torn.len() - 3]);
        std::fs::write(d.path().join(JOURNAL), &bytes).expect("write torn");
        append(d.path(), &c).expect("append after a torn frame");
        let mut all = std::fs::read(d.path().join(JOURNAL)).expect("read");
        assert_eq!(decode_frames(&all), [a.clone(), c.clone()], "torn frame in the middle skipped");
        let mut flipped = encode_frame(&b).expect("frame");
        let last = flipped.len() - 1;
        flipped[last] ^= 0xff;
        all.extend_from_slice(&flipped);
        all.extend_from_slice(b"ISJ");
        assert_eq!(decode_frames(&all), [a, c], "a bad checksum and a torn tail are dropped");
    }

    #[test]
    fn rotation_uses_unique_names_keeps_two_and_loads_in_order() {
        let d = tempfile::tempdir().expect("tmp");
        for i in 0..4 {
            let mut big = Vec::new();
            while big.len() as u64 <= ROTATE_AT {
                big.extend(encode_frame(&entry(i, "x.md")).expect("frame"));
            }
            std::fs::write(d.path().join(JOURNAL), &big).expect("big");
            append(d.path(), &entry(100 + i, "y.md")).expect("rotates");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(rotated(d.path()).len(), KEEP_ROTATED, "never overwritten, oldest pruned");
        let v = load(d.path()).expect("load");
        assert_eq!(v.last(), Some(&entry(103, "y.md")));
        assert_eq!(v.first().map(|e| e.at_ms), Some(2), "older rotations first");
        clear_files(d.path());
        assert_eq!(load(d.path()), Ok(Vec::new()));
    }

    #[test]
    fn a_failed_load_waits_for_retry_and_clear_drops_a_load_in_flight() {
        let d = tempfile::tempdir().expect("tmp");
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let mut j = Journal::new(d.path().to_path_buf());
        j.state = LoadState::Failed("x".into());
        j.load(&waker);
        assert!(j.tx.is_none(), "no read is sent while failed");
        j.retry(&waker);
        let Some(Msg::Loaded(epoch, r)) = j.wait() else {
            panic!("loaded");
        };
        j.take_loaded(epoch, r);
        assert_eq!(j.state, LoadState::Ready);
        j.record(FileEvent::Created("x.md".into()), &waker);
        j.state = LoadState::Idle;
        j.load(&waker);
        j.clear(&waker);
        let Some(Msg::Loaded(epoch, r)) = j.wait() else {
            panic!("loaded");
        };
        j.take_loaded(epoch, r);
        assert!(j.entries().is_empty(), "the load sent before the clear is ignored");
        j.state = LoadState::Idle;
        j.load(&waker);
        let Some(Msg::Loaded(epoch, r)) = j.wait() else {
            panic!("loaded");
        };
        j.take_loaded(epoch, r);
        assert!(j.entries().is_empty(), "the file is gone too");
    }

    #[test]
    fn rows_list_redo_then_now_then_undo_newest_first() {
        let rows: Vec<_> = (0..6).map(|i| row_at(i, 2, 2, Some(9))).collect();
        assert_eq!(
            rows,
            [
                Some(Row::Redo(0)),
                Some(Row::Redo(1)),
                Some(Row::Now),
                Some(Row::Undo(1)),
                Some(Row::Undo(0)),
                Some(Row::Dropped(9))
            ]
        );
        assert_eq!(row_count(2, 2, true), 6);
        assert_eq!(row_at(5, 2, 2, None), None);
    }

    #[test]
    fn step_diff_shows_whole_changed_lines() {
        let d = step_diff("a\nbc\nd".into(), "a\nbXc\nd".into());
        assert_eq!((d.line, d.removed, d.added), (2, vec!["bc".into()], vec!["bXc".into()]));
        let d = step_diff("a\n".into(), "a\nnew\n".into());
        assert_eq!((d.line, d.removed.len(), d.added), (2, 1, vec!["new".into(), "".into()]));
    }

    #[test]
    fn journal_records_loads_and_merges_without_duplicates() {
        let d = tempfile::tempdir().expect("tmp");
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let mut j = Journal::new(d.path().to_path_buf());
        j.record(FileEvent::Created("x.md".into()), &waker);
        j.load(&waker);
        j.record(FileEvent::Trashed("x.md".into()), &waker);
        let Some(Msg::Loaded(epoch, r)) = j.wait() else {
            panic!("loaded");
        };
        j.take_loaded(epoch, r);
        assert_eq!(j.state, LoadState::Ready);
        let ev: Vec<_> = j.entries().iter().map(|e| e.event.clone()).collect();
        assert_eq!(
            ev,
            [
                FileEvent::Created("x.md".into()),
                FileEvent::Trashed("x.md".into())
            ]
        );
        assert!(j.recently(Path::new("x.md"), wall_ms()));
        assert!(!j.recently(Path::new("y.md"), wall_ms()));
    }
}
