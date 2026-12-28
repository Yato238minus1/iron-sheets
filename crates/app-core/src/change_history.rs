use crate::command::Command;
use crate::editor::history::{StepView, UndoPlan, one_edit, plan_undo, reconstruct, wall_ms};
use crate::editor::selection::Selections;
use crate::editor::transaction::{Origin, Transaction};
use crate::i18n::{fill, tr, trn};
use crate::platform::Waker;
use crate::state::{AppState, CoreMut};
use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::FileKind;
use iron_sheets_core::watch::FsEvent;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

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

    fn leaves(&self) -> impl Iterator<Item = (&Path, bool)> {
        let (gone, there) = match self {
            FileEvent::Renamed(from, to) => (Some(from), Some(to)),
            FileEvent::Trashed(p) | FileEvent::Removed(p) => (Some(p), None),
            FileEvent::Created(p) | FileEvent::Restored(p) => (None, Some(p)),
        };
        let there = there.into_iter().map(|p| (p.as_path(), true));
        there.chain(gone.map(|p| (p.as_path(), false)))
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
    target: Arc<Transaction>,
    tries: u8,
}

const REPLANS: u8 = 20;

type Stamp = Option<(u64, u64)>;
const LATE: Duration = Duration::from_secs(2);

enum Job {
    Plan(PlanReq, Vec<Arc<Transaction>>),
    Fs(Vec<(PathBuf, Stamp)>, Vec<PathBuf>),
    Check(Vec<PathBuf>),
    Append(JournalEntry),
    Load(u64),
    Clear,
    Restore(Vec<PathBuf>),
}

enum Msg {
    Planned(PlanReq, Option<UndoPlan>),
    Fs(Vec<FileEvent>),
    Missing(FxHashSet<PathBuf>),
    Loaded(u64, Result<Vec<JournalEntry>, String>),
    Restored(Vec<(PathBuf, Result<(), String>)>),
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
    pub(crate) pairing: usize,
    after_save: Vec<(PathBuf, PathBuf)>,
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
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
            pairing: 0,
            after_save: Vec::new(),
        }
    }

    pub fn entries(&self) -> &[JournalEntry] {
        &self.entries
    }

    fn send(&mut self, job: Job, waker: &Arc<dyn Waker>) -> bool {
        if self.tx.is_none() {
            let (tx, jobs) = unbounded::<Job>();
            let (done, rx) = unbounded();
            let (dir, w) = (self.dir.clone(), waker.clone());
            let spawned = std::thread::Builder::new()
                .name("iron-sheets-journal".into())
                .spawn(move || {
                    let mut late = Late::new();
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
                            Job::Fs(removed, created) => {
                                Msg::Fs(pair_fs(removed, created, &mut late))
                            }
                            Job::Check(mut paths) => {
                                paths.retain(|p| matches!(p.try_exists(), Ok(false)));
                                Msg::Missing(paths.into_iter().collect())
                            }
                            Job::Load(epoch) => Msg::Loaded(epoch, load(&dir)),
                            Job::Clear => {
                                clear_files(&dir);
                                continue;
                            }
                            Job::Restore(paths) => {
                                let done = iron_sheets_core::ops::restore_all_from_trash(&paths);
                                let done = done.into_iter().map(|r| r.map_err(|e| e.to_string()));
                                Msg::Restored(paths.into_iter().zip(done).collect())
                            }
                        };
                        if done.send(msg).is_err() {
                            return;
                        }
                        w.wake();
                    }
                });
            if spawned.is_err() {
                return false;
            }
            self.tx = Some(tx);
            self.rx = Some(rx);
        }
        self.tx.as_ref().is_some_and(|tx| tx.send(job).is_ok())
    }

    pub fn record(&mut self, event: FileEvent, waker: &Arc<dyn Waker>) {
        let e = JournalEntry {
            at_ms: wall_ms(),
            event,
        };
        self.entries.push(e.clone());
        self.send(Job::Append(e), waker);
    }

    pub fn check(&mut self, paths: Vec<PathBuf>, waker: &Arc<dyn Waker>) {
        if !paths.is_empty() {
            self.send(Job::Check(paths), waker);
        }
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

    pub fn restore(&mut self, paths: Vec<PathBuf>, waker: &Arc<dyn Waker>) {
        self.restoring += 1;
        self.send(Job::Restore(paths), waker);
    }

    fn known(&self, now: u64) -> FxHashMap<&Path, bool> {
        let mut known = FxHashMap::default();
        let fresh = |e: &&JournalEntry| now.saturating_sub(e.at_ms) < DEDUP_MS;
        for e in self.entries.iter().rev().take_while(fresh) {
            for (p, there) in e.event.leaves() {
                known.entry(p).or_insert(there);
            }
        }
        known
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
                v.extend(
                    self.entries
                        .drain(self.since_load.min(self.entries.len())..),
                );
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

fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    Some((iron_sheets_core::index::mtime_ms_of(&m), m.len()))
}

type Late = Vec<(PathBuf, Stamp, Instant)>;

fn pair_fs(
    removed: Vec<(PathBuf, Stamp)>,
    created: Vec<PathBuf>,
    late: &mut Late,
) -> Vec<FileEvent> {
    late.retain(|(a, _, at)| at.elapsed() < LATE && !a.exists());
    let earlier = late.len();
    let mut listed: FxHashSet<PathBuf> = late.iter().map(|(a, ..)| a.clone()).collect();
    let removed = removed
        .into_iter()
        .filter(|(a, _)| listed.insert(a.clone()));
    late.extend(removed.map(|(a, s)| (a, s, Instant::now())));
    let mut seen = FxHashSet::default();
    let created: Vec<(PathBuf, Stamp)> = created
        .into_iter()
        .filter(|p| seen.insert(p.clone()))
        .filter_map(|p| stamp(&p).map(|s| (p, Some(s))))
        .collect();
    let mut to = vec![None; late.len()];
    let mut from = vec![None; created.len()];
    for (stamped, names) in [(true, 2), (true, 1), (false, 2), (false, 1), (true, 0)] {
        let key = |p: &'_ Path, s: Stamp| {
            let name: PathBuf = p.components().rev().take(names).collect();
            (s.filter(|_| stamped), name)
        };
        let mut alike: FxHashMap<_, [Vec<usize>; 2]> = FxHashMap::default();
        for (i, (a, s, _)) in late.iter().enumerate() {
            if to[i].is_none() && s.is_some() == stamped {
                alike.entry(key(a, *s)).or_default()[0].push(i);
            }
        }
        for (i, (b, s)) in created.iter().enumerate() {
            if from[i].is_none() {
                alike.entry(key(b, *s)).or_default()[1].push(i);
            }
        }
        for pair in alike.into_values() {
            if let [[a], [b]] = pair.each_ref().map(Vec::as_slice) {
                (to[*a], from[*b]) = (Some(*b), Some(*a));
            }
        }
    }
    let renamed = |a: usize, b: usize| FileEvent::Renamed(late[a].0.clone(), created[b].0.clone());
    let mut out = Vec::new();
    for (i, to) in to.iter().enumerate() {
        match to {
            Some(b) => out.push(renamed(i, *b)),
            None if i >= earlier => out.push(FileEvent::Removed(late[i].0.clone())),
            None => {}
        }
    }
    let new = created.iter().zip(&from).filter(|(_, from)| from.is_none());
    out.extend(new.map(|((p, _), _)| FileEvent::Created(p.clone())));
    let mut paired = to.iter().map(Option::is_some);
    late.retain(|(_, s, _)| paired.next() == Some(false) && s.is_some());
    out
}

pub fn on_fs<U>(state: &mut AppState<U>, evs: &[FsEvent]) {
    let known = state.journal.known(wall_ms());
    let paths = |gone: bool| {
        evs.iter().filter_map(move |e| match e {
            FsEvent::Removed(p) if gone => Some(p),
            FsEvent::Changed(p) if !gone => Some(p),
            _ => None,
        })
    };
    let ours = |p: &Path| is_note_file(p) && state.workspace.root_of(p).is_some();
    let news = |p: &&PathBuf, there| ours(p) && known.get(p.as_path()) != Some(&there);
    let mut removed: Vec<&PathBuf> = paths(true).filter(|p| news(p, false)).collect();
    let mut changed: Vec<PathBuf> = paths(false).filter(|p| news(p, true)).cloned().collect();
    let gone: FxHashSet<&Path> = paths(true).map(PathBuf::as_path).collect();
    let open: BTreeSet<&PathBuf> = state.tabs.tabs.iter().map(|t| &t.path).collect();
    for p in open
        .into_iter()
        .filter(|p| !gone.contains(p.as_path()) && ours(p))
    {
        let mut dirs = p.ancestors().skip(1);
        if let Some(Ok(rest)) = dirs.find(|d| gone.contains(d)).map(|d| p.strip_prefix(d)) {
            let folders = paths(false).filter(|d| !is_note_file(d));
            changed.extend(folders.map(|d| d.join(rest)));
            removed.push(p);
        }
    }
    if removed.is_empty() && changed.is_empty() {
        return;
    }
    let settled = !state.indexer.status().scanning && !state.indexer.partial();
    let index = state.indexer.index();
    let ix = index.try_read().filter(|_| settled);
    let removed = removed
        .into_iter()
        .map(|p| {
            let meta = ix.as_ref().and_then(|ix| ix.get(ix.by_path(p)?));
            (p.clone(), meta.map(|m| (m.mtime_ms, m.size)))
        })
        .collect();
    match &ix {
        Some(ix) => changed.retain(|p| !ix.has_file(p)),
        None => changed.clear(),
    }
    drop(ix);
    if state.journal.send(Job::Fs(removed, changed), &state.waker) {
        state.journal.pairing += 1;
    }
}

fn follow<U>(state: &mut AppState<U>, from: &Path, to: &Path) {
    #[cfg(feature = "collab")]
    let shared = state
        .docs
        .get(from)
        .is_some_and(crate::docs::Doc::is_shared);
    #[cfg(not(feature = "collab"))]
    let shared = false;
    let taken = state.docs.get(to).is_some_and(|d| !d.gives_way());
    if shared || state.tabs.is_open(to) || taken {
        return state.docs.move_history(from, to);
    }
    let open = state.tabs.is_open(from);
    state.docs.rename(from, to);
    state.tabs.rename_path(from, to);
    state.status.end(|m| m.note.as_deref() == Some(from));
    if let Some(d) = state.docs.get_mut(to) {
        (d.deleted, d.disk_mtime) = (false, None);
        state.docs.verify(to);
    }
    if open {
        let [from, to] = [from, to].map(|p| state.workspace.display_path(p));
        state.status.info(fill(
            tr("{from} is now {to}: another program renamed or moved it"),
            &[("from", &from), ("to", &to)],
        ));
    }
}

pub(crate) fn record(state: &mut CoreMut<'_>, event: FileEvent) {
    state.journal.record(event, state.waker);
}

fn follow_after_save<U>(state: &mut AppState<U>, from: PathBuf, to: PathBuf) {
    if state.docs.is_saving(&from) {
        state.journal.after_save.push((from, to));
    } else if from.exists() {
        state.docs.move_history(&from, &to);
    } else {
        follow(state, &from, &to);
    }
}

pub fn poll<U>(state: &mut AppState<U>) {
    for (from, to) in std::mem::take(&mut state.journal.after_save) {
        follow_after_save(state, from, to);
    }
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
            Msg::Missing(gone) => state.tabs.forget(|p| gone.contains(p)),
            Msg::Fs(v) => {
                state.journal.pairing = state.journal.pairing.saturating_sub(1);
                for e in v {
                    match &e {
                        FileEvent::Renamed(a, b) if state.docs.is_saving(a) => {
                            state.journal.after_save.push((a.clone(), b.clone()));
                        }
                        FileEvent::Renamed(a, b) => follow(state, a, b),
                        _ => {}
                    }
                    state.journal.record(e, &state.waker);
                }
            }
            Msg::Restored(done) => {
                state.journal.restoring = state.journal.restoring.saturating_sub(1);
                let mut back = Vec::new();
                for (p, r) in done {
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
                            state.journal.record(FileEvent::Restored(p), &state.waker);
                            back.push(name);
                        }
                        Err(e) => {
                            let text = fill(
                                tr("Cannot restore {name}: {error}"),
                                &[("name", &name), ("error", &e)],
                            );
                            state.copies.failed = Some(text.clone());
                            state.status.error(text);
                        }
                    }
                }
                match back.as_slice() {
                    [] => {}
                    [name] => state.status.info(fill(
                        tr("Restored {name} from the trash"),
                        &[("name", name)],
                    )),
                    _ => state.status.info(trn(
                        "Restored {n} item from the trash",
                        "Restored {n} items from the trash",
                        back.len(),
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
    redo + 1 + undo + usize::from(dropped)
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

pub fn author(o: Origin) -> Option<u64> {
    match o {
        Origin::Remote(p) => Some(p),
        _ => None,
    }
}

pub fn step_label(
    h: &crate::editor::history::History,
    s: &StepView<'_>,
    me: Option<u64>,
) -> String {
    let who = |id| h.peer_name(id).unwrap_or(tr("Collaborator")).to_string();
    let names = || {
        s.undid
            .iter()
            .map(|&t| who(t))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match (s.origin, s.undid) {
        (Origin::Remote(p), []) => who(p),
        (o, []) => origin_label(o).to_string(),
        (Origin::Remote(p), t) if me.is_some_and(|m| t.contains(&m)) => {
            fill(tr("{who} undid your change"), &[("who", &who(p))])
        }
        (Origin::Remote(p), [t]) => fill(
            tr("{who} undid {name}'s change"),
            &[("who", &who(p)), ("name", &who(*t))],
        ),
        (Origin::Remote(p), _) => fill(
            tr("{who} undid changes by {names}"),
            &[("who", &who(p)), ("names", &names())],
        ),
        (_, [t]) => fill(tr("You undid {name}'s change"), &[("name", &who(*t))]),
        (_, _) => fill(tr("You undid changes by {names}"), &[("names", &names())]),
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

#[cfg(feature = "collab")]
fn what(undo: &Transaction) -> String {
    let sm = summary(&StepView {
        inverse: undo,
        origin: Origin::Undo,
        at_ms: 0,
        undid: &[],
    });
    let what = format!("+{} -{}", sm.removed, sm.added);
    if sm.snippet.is_empty() {
        what
    } else {
        format!("{what} \"{}\"", sm.snippet)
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

#[derive(Debug, Clone, PartialEq, Eq)]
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
        all.into_iter()
            .take(DIFF_LINES)
            .map(str::to_owned)
            .collect(),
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
    match doc.history().and_then(|h| h.undo_tx(step)) {
        Some(target) => plan_step(state, path, target, closure, 0),
        None => state.status.error(tr("This step can no longer be undone")),
    }
}

pub(crate) fn undo_step_of(
    state: &mut CoreMut<'_>,
    path: &Path,
    target: Arc<Transaction>,
    closure: bool,
) {
    plan_step(state, path, target, closure, 0);
}

fn plan_step(
    state: &mut CoreMut<'_>,
    path: &Path,
    target: Arc<Transaction>,
    closure: bool,
    tries: u8,
) {
    let Some(doc) = state.docs.get(path) else {
        return;
    };
    let Some((step, steps)) = doc
        .history()
        .and_then(|h| Some((h.position_of(&target)?, h.undo_steps())))
    else {
        state.status.error(tr("This step can no longer be undone"));
        return;
    };
    if !doc.may_undo_step(step) {
        state.status.error(tr(
            "In a shared note you can undo only your own changes and take back what the host undid of them",
        ));
        return;
    }
    let req = PlanReq {
        path: path.to_path_buf(),
        step,
        version: doc.version,
        closure,
        target,
        tries,
    };
    state.journal.plan(req, steps, state.waker);
}

fn finish_plan(state: &mut CoreMut<'_>, req: PlanReq, plan: Option<UndoPlan>) {
    let PlanReq {
        path,
        step: _,
        version,
        closure,
        target,
        tries,
    } = req;
    let path = path.as_path();
    let Some(doc) = state.docs.get(path) else {
        return;
    };
    if doc.version != version {
        if tries < REPLANS {
            return plan_step(state, path, target, closure, tries + 1);
        }
        state
            .status
            .error(tr("The note changed meanwhile: pick the step again"));
        return;
    }
    let Some(plan) = plan else {
        state.status.error(tr("This step can no longer be undone"));
        return;
    };
    if !plan.steps.iter().all(|&k| doc.may_undo_step(k)) {
        state.status.error(tr(
            "Later changes by others touched the same text: undo is not possible without undoing theirs",
        ));
        return;
    }
    if plan.steps.len() > 1 && !closure {
        let later = plan.steps.len() - 1;
        let msg = fill(
            tr(
                "Later edits ({n}) changed the same text. Undo this step together with them? Nothing else changes.",
            ),
            &[("n", &later.to_string())],
        );
        state.dialogs.confirm(
            tr("Undo an earlier step"),
            msg,
            tr("Undo all of them"),
            vec![Command::UndoStepOf {
                path: path.to_path_buf(),
                step: target,
                closure: true,
            }],
        );
        return;
    }
    let Some(doc) = state.docs.get_mut(path) else {
        return;
    };
    let mut undid: Vec<u64> = plan
        .steps
        .iter()
        .filter_map(|&k| author(doc.history()?.undo_step(k)?.origin))
        .collect();
    undid.sort_unstable();
    undid.dedup();
    match doc.apply_undo_plan(&plan) {
        Ok(Some(tx)) => {
            if !undid.is_empty() {
                #[cfg(feature = "collab")]
                if let Some(what) = doc.history.last_step().map(|t| what(&t)) {
                    doc.collab_mark_reverted(undid.clone(), what);
                }
                doc.history.mark_undid(undid);
            }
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
        Ok(None) => state
            .status
            .info(tr("Nothing to undo: the text is unchanged")),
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
                at =
                    a.tx.and_then(|t| t.edits.first().map(|e| e.range.start + e.insert.len()));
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
    fn steps_name_their_author_and_whose_change_was_undone() {
        use crate::editor::history::{History, Saved, SavedGroup};
        use crate::editor::transaction::Origin;
        crate::i18n::isolate_thread();
        let g = |origin, peer, undid| SavedGroup {
            edits: vec![(0, 0, "x".into())],
            origin,
            at_ms: 0,
            restore: None,
            other: None,
            peer,
            undid,
        };
        let mut h = History::default();
        h.import(
            Saved {
                undo: vec![
                    g(0, 0, vec![]),
                    g(6, 2, vec![]),
                    g(6, 9, vec![]),
                    g(7, 0, vec![2]),
                    g(6, 1, vec![2]),
                    g(6, 1, vec![3]),
                    g(6, 1, vec![2, 3]),
                    g(6, 1, vec![2, 9]),
                    g(7, 0, vec![2, 1]),
                ],
                redo: Vec::new(),
                peers: vec![(1, "Hana".into()), (2, "Bob".into()), (3, "Cleo".into())],
            },
            std::time::Instant::now(),
        );
        let labels: Vec<String> = (0..9)
            .map(|k| super::step_label(&h, &h.undo_step(k).expect("step"), Some(3)))
            .collect();
        assert_eq!(
            labels,
            [
                "Typing",
                "Bob",
                "Collaborator",
                "You undid Bob's change",
                "Hana undid Bob's change",
                "Hana undid your change",
                "Hana undid your change",
                "Hana undid changes by Bob, Collaborator",
                "You undid changes by Bob, Hana"
            ]
        );
        assert_eq!(super::author(Origin::Remote(2)), Some(2));
        assert_eq!(super::author(Origin::Paste), None);
    }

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
        assert_eq!(
            decode_frames(&all),
            [a.clone(), c.clone()],
            "torn frame in the middle skipped"
        );
        let mut flipped = encode_frame(&b).expect("frame");
        let last = flipped.len() - 1;
        flipped[last] ^= 0xff;
        all.extend_from_slice(&flipped);
        all.extend_from_slice(b"ISJ");
        assert_eq!(
            decode_frames(&all),
            [a, c],
            "a bad checksum and a torn tail are dropped"
        );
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
        assert_eq!(
            rotated(d.path()).len(),
            KEEP_ROTATED,
            "never overwritten, oldest pruned"
        );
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
        assert!(
            j.entries().is_empty(),
            "the load sent before the clear is ignored"
        );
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
        assert_eq!(
            (d.line, d.removed, d.added),
            (2, vec!["bc".into()], vec!["bXc".into()])
        );
        let d = step_diff("a\n".into(), "a\nnew\n".into());
        assert_eq!(
            (d.line, d.removed.len(), d.added),
            (2, 1, vec!["new".into(), "".into()])
        );
    }

    #[test]
    fn files_created_or_renamed_by_another_program_are_journaled_and_keep_their_history() {
        let (d, mut state) = crate::test_support::state_with_roots(
            &["notes"],
            &[("a.md", "hello"), ("keep.md", "x"), ("pic.png", "png")],
        );
        let root = d.path().join("notes");
        let (a, b, c, keep) = (
            root.join("a.md"),
            root.join("b.md"),
            root.join("c.md"),
            root.join("keep.md"),
        );
        let hist = state.docs.undo_dir().expect("undo on").to_path_buf();
        state.docs.open(&a).expect("open");
        state.docs.get_mut(&a).expect("doc").apply_edit(0..0, "1");
        assert!(state.docs.save(&a).expect("save"));
        state.docs.remove(&a);
        state.indexer.file_changed(a.clone());
        assert!(state.indexer.wait_idle(std::time::Duration::from_secs(10)));
        assert!(crate::undo_store::sidecar(&hist, &a).exists());
        std::fs::rename(&a, &b).expect("rename outside");
        std::fs::rename(root.join("pic.png"), root.join("sub.png")).expect("rename outside");
        std::fs::write(&c, "new").expect("create outside");
        std::fs::write(&keep, "changed").expect("change outside");
        on_fs(
            &mut state,
            &[
                FsEvent::Removed(a.clone()),
                FsEvent::Removed(root.join("pic.png")),
                FsEvent::Changed(b.clone()),
                FsEvent::Changed(root.join("sub.png")),
                FsEvent::Changed(c.clone()),
                FsEvent::Changed(keep),
            ],
        );
        let t0 = std::time::Instant::now();
        while state.journal.entries().is_empty() && t0.elapsed().as_secs() < 10 {
            poll(&mut state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let ev: Vec<_> = state
            .journal
            .entries()
            .iter()
            .map(|e| e.event.clone())
            .collect();
        assert_eq!(
            ev,
            [
                FileEvent::Renamed(a.clone(), b.clone()),
                FileEvent::Removed(root.join("pic.png")),
                FileEvent::Created(root.join("sub.png")),
                FileEvent::Created(c),
            ]
        );
        let t0 = std::time::Instant::now();
        while !crate::undo_store::sidecar(&hist, &b).exists() && t0.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(
            crate::undo_store::sidecar(&hist, &b).exists(),
            "history follows"
        );
    }

    fn wait_pairing(state: &mut AppState) {
        let (n, t0) = (state.journal.entries().len(), std::time::Instant::now());
        while state.journal.entries().len() == n {
            assert!(t0.elapsed().as_secs() < 10, "the events are answered");
            poll(state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        while state.docs.checks_pending() + state.docs.reloading() > 0 {
            assert!(t0.elapsed().as_secs() < 20, "the files are read");
            state.docs.poll_saves();
            let waker = state.waker.clone();
            state.docs.poll_reloads(&waker);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn outside(state: &mut AppState, removed: &Path, changed: &Path) {
        for d in state.docs.iter_mut() {
            d.deleted |= d.path.starts_with(removed);
        }
        let evs = [
            FsEvent::Removed(removed.to_path_buf()),
            FsEvent::Changed(changed.to_path_buf()),
        ];
        on_fs(state, &evs);
        crate::command::tell_stuck(state);
        wait_pairing(state);
        crate::command::tell_stuck(state);
        for p in [removed, changed] {
            state.indexer.file_changed(p.to_path_buf());
        }
        assert!(state.indexer.wait_idle(std::time::Duration::from_secs(10)));
    }

    #[test]
    fn an_open_note_follows_renames_and_moved_folders_of_another_program() {
        let (_d, mut state) = crate::test_support::state_with(&[("dir/a.md", "hello")]);
        let steps = ["dir/a.md", "dir/typo.md", "dir/b.md", "dir/a.md"];
        crate::test_support::activate_tab(&mut state, steps[0]);
        let first = state.vault_path(steps[0]);
        state.docs.open(&first).expect("open");
        state.docs.wait_undo();
        state
            .docs
            .get_mut(&first)
            .expect("doc")
            .apply_edit(0..0, "1");
        for w in steps.windows(2) {
            let [from, to] = [w[0], w[1]].map(|r| state.vault_path(r));
            std::fs::rename(&from, &to).expect("rename outside");
            outside(&mut state, &from, &to);
            assert_eq!(state.tabs.active_path(), Some(to.as_path()));
            assert!(!state.docs.get(&to).expect("followed").deleted);
        }
        let [dir, moved] = ["dir", "moved"].map(|r| state.vault_path(r));
        std::fs::rename(&dir, &moved).expect("move outside");
        outside(&mut state, &dir, &moved);
        let now = moved.join("a.md");
        assert_eq!(state.tabs.active_path(), Some(now.as_path()));
        assert!(
            state.status.msgs.iter().all(|m| !m.error),
            "nothing is called deleted"
        );
        assert!(state.docs.save(&now).expect("save"));
        assert_eq!(std::fs::read_to_string(&now).expect("read"), "1hello");
        let doc = state.docs.get_mut(&now).expect("doc");
        assert!(doc.undo().is_some());
        assert_eq!(doc.text, "hello");
    }

    fn renamed_outside() -> (tempfile::TempDir, AppState, [PathBuf; 2]) {
        let (d, mut state) = crate::test_support::state_with(&[("a.md", "hello")]);
        let [a, b] = ["a.md", "b.md"].map(|r| state.vault_path(r));
        crate::test_support::activate_tab(&mut state, "a.md");
        state.docs.open(&a).expect("open");
        state.docs.wait_undo();
        state.docs.get_mut(&a).expect("doc").apply_edit(0..0, "1");
        std::fs::rename(&a, &b).expect("rename outside");
        (d, state, [a, b])
    }

    fn followed_in_silence(state: &mut AppState, [a, b]: &[PathBuf; 2]) {
        crate::command::tell_stuck(state);
        let doc = state.docs.get(b).expect("followed");
        assert!(!doc.deleted && doc.text == "1hello");
        assert_eq!(state.tabs.active_path(), Some(b.as_path()));
        let told: Vec<_> = state
            .status
            .msgs
            .iter()
            .filter(|m| m.error)
            .map(|m| &m.text)
            .collect();
        assert!(told.is_empty(), "{told:?}");
        assert!(!a.exists(), "nothing is written to the old place");
    }

    #[test]
    fn a_check_that_finds_the_file_gone_before_the_events_tells_nothing() {
        let (_d, mut state, ab) = renamed_outside();
        state.docs.verify(&ab[0]);
        while state.docs.checks_pending() > 0 {
            state.docs.poll_saves();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(state.docs.get(&ab[0]).expect("doc").deleted);
        crate::command::tell_stuck(&mut state);
        crate::command::autosave_async(&mut state, &ab[0]);
        outside(&mut state, &ab[0], &ab[1]);
        followed_in_silence(&mut state, &ab);
    }

    #[test]
    fn a_note_followed_after_it_was_called_deleted_ends_the_message() {
        let (_d, mut state, ab) = renamed_outside();
        state.docs.get_mut(&ab[0]).expect("doc").deleted = true;
        on_fs(&mut state, &[FsEvent::Removed(ab[0].clone())]);
        wait_pairing(&mut state);
        let wait = crate::command::tell_stuck(&mut state).expect("waits");
        std::thread::sleep(wait);
        crate::command::tell_stuck(&mut state);
        assert!(state.status.current().is_some_and(|m| m.error));
        state.indexer.file_changed(ab[0].clone());
        assert!(state.indexer.wait_idle(std::time::Duration::from_secs(10)));
        on_fs(&mut state, &[FsEvent::Changed(ab[1].clone())]);
        wait_pairing(&mut state);
        crate::command::tell_stuck(&mut state);
        assert!(state.docs.get(&ab[1]).is_some());
        let now = Instant::now();
        let shown = |m: &&crate::state::StatusMsg| m.error && m.until > now;
        assert!(!state.status.msgs.iter().any(|m| shown(&m)));
    }

    #[test]
    fn equal_notes_moved_together_follow_by_name_or_not_at_all() {
        for (new, followed, batches) in [
            (["x/b.md", "x/a.md"], true, 2),
            (["x/q.md", "x/p.md"], false, 2),
            (["x/b.md", "x/a.md"], true, 1),
            (["x/q.md", "x/p.md"], false, 1),
        ] {
            let files = [("d/a.md", "same"), ("d/b.md", "same"), ("x/z.md", "")];
            let (_d, mut state) = crate::test_support::state_with(&files);
            let old = ["d/a.md", "d/b.md"].map(|r| state.vault_path(r));
            let new = new.map(|r| state.vault_path(r));
            let at = std::time::SystemTime::now();
            for p in &old {
                let f = std::fs::File::options().write(true).open(p);
                f.and_then(|f| f.set_modified(at)).expect("same time");
                state.indexer.file_changed(p.clone());
            }
            assert!(state.indexer.wait_idle(std::time::Duration::from_secs(10)));
            for p in &old {
                state.docs.open(p).expect("open");
            }
            state.docs.wait_undo();
            for (p, to) in old.iter().zip([&new[1], &new[0]]) {
                let own = p.file_stem().expect("stem").to_string_lossy();
                let doc = state.docs.get_mut(p).expect("doc");
                doc.apply_edit(0..0, &own);
                std::fs::rename(p, to).expect("move outside");
            }
            let gone = old.clone().map(FsEvent::Removed);
            let there = new.clone().map(FsEvent::Changed);
            if batches == 1 {
                on_fs(&mut state, &[gone, there].concat());
                wait_pairing(&mut state);
            } else {
                on_fs(&mut state, &gone);
                wait_pairing(&mut state);
                on_fs(&mut state, &there);
                wait_pairing(&mut state);
            }
            let (now, texts) = (
                if followed {
                    [&new[1], &new[0]]
                } else {
                    [&old[0], &old[1]]
                },
                ["asame", "bsame"],
            );
            for (p, text) in now.into_iter().zip(texts) {
                assert_eq!(
                    state.docs.get(p).map(|d| d.text.as_str()),
                    Some(text),
                    "{p:?}"
                );
            }
        }
    }

    fn batch(state: &mut AppState, evs: &[FsEvent]) {
        on_fs(state, evs);
        let t0 = Instant::now();
        while state.journal.pairing > 0 {
            assert!(t0.elapsed().as_secs() < 10, "the events are answered");
            poll(state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn a_note_removed_twice_with_its_folder_is_still_followed() {
        for together in [true, false] {
            let (_d, mut state) =
                crate::test_support::state_with(&[("d/a.md", "hello"), ("x/z.md", "")]);
            let [a, dir, to] = ["d/a.md", "d", "x/a.md"].map(|r| state.vault_path(r));
            crate::test_support::activate_tab(&mut state, "d/a.md");
            state.docs.open(&a).expect("open");
            state.docs.wait_undo();
            state.docs.get_mut(&a).expect("doc").apply_edit(0..0, "1");
            std::fs::rename(&a, &to).expect("move outside");
            std::fs::remove_dir(&dir).expect("remove outside");
            batch(&mut state, &[FsEvent::Removed(a.clone())]);
            let (gone, new) = (FsEvent::Removed(dir), FsEvent::Changed(to.clone()));
            if together {
                batch(&mut state, &[gone, new]);
            } else {
                batch(&mut state, &[gone]);
                batch(&mut state, &[new]);
            }
            assert_eq!(
                state.tabs.active_path(),
                Some(to.as_path()),
                "one batch: {together}"
            );
            assert_eq!(state.docs.get(&to).expect("followed").text, "1hello");
        }
    }

    #[test]
    fn equal_notes_of_one_name_follow_their_renamed_folder() {
        let files = [("d/x/index.md", "same"), ("d/y/index.md", "same")];
        let (_d, mut state) = crate::test_support::state_with(&files);
        let at = std::time::SystemTime::now();
        let old = files.map(|(r, _)| state.vault_path(r));
        for p in &old {
            let f = std::fs::File::options().write(true).open(p);
            f.and_then(|f| f.set_modified(at)).expect("same time");
            state.indexer.file_changed(p.clone());
            state.docs.open(p).expect("open");
        }
        assert!(state.indexer.wait_idle(std::time::Duration::from_secs(10)));
        state.docs.wait_undo();
        let new = ["n/x/index.md", "n/y/index.md"].map(|r| state.vault_path(r));
        for (p, text) in old.iter().zip(["x", "y"]) {
            state.docs.get_mut(p).expect("doc").apply_edit(0..0, text);
        }
        std::fs::rename(state.vault_path("d"), state.vault_path("n")).expect("rename outside");
        let gone = old.map(FsEvent::Removed);
        let there = new.clone().map(FsEvent::Changed);
        batch(&mut state, &[gone, there].concat());
        for (p, text) in new.iter().zip(["xsame", "ysame"]) {
            assert_eq!(state.docs.get(p).map(|d| d.text.as_str()), Some(text));
        }
    }

    #[test]
    fn a_note_that_is_being_saved_is_followed_after_the_save_if_its_old_file_is_gone() {
        for written_again in [false, true] {
            let (_d, mut state, [a, b]) = renamed_outside();
            if !written_again {
                std::fs::rename(&b, &a).expect("not yet renamed");
            }
            let waker = state.waker.clone();
            state.docs.save_async(&a, true, false, &waker);
            let t0 = Instant::now();
            while std::fs::read_to_string(&a).ok().as_deref() != Some("1hello") {
                assert!(t0.elapsed().as_secs() < 10, "saved");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            if !written_again {
                std::fs::rename(&a, &b).expect("rename outside");
            }
            follow_after_save(&mut state, a.clone(), b.clone());
            poll(&mut state);
            assert_eq!(state.tabs.active_path(), Some(a.as_path()), "waits");
            while state.docs.is_saving(&a) {
                assert!(t0.elapsed().as_secs() < 10, "the save ends");
                state.docs.poll_saves();
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            poll(&mut state);
            let now = if written_again { &a } else { &b };
            assert_eq!(state.tabs.active_path(), Some(now.as_path()));
            assert_eq!(state.docs.get(now).expect("doc").text, "1hello");
        }
    }

    #[test]
    fn a_rename_whose_new_file_arrives_a_batch_later_is_followed() {
        let (_d, mut state, ab) = renamed_outside();
        state.docs.get_mut(&ab[0]).expect("doc").deleted = true;
        on_fs(&mut state, &[FsEvent::Removed(ab[0].clone())]);
        wait_pairing(&mut state);
        crate::command::tell_stuck(&mut state);
        state.indexer.file_changed(ab[0].clone());
        assert!(state.indexer.wait_idle(std::time::Duration::from_secs(10)));
        on_fs(&mut state, &[FsEvent::Changed(ab[1].clone())]);
        wait_pairing(&mut state);
        followed_in_silence(&mut state, &ab);
    }

    #[test]
    fn a_file_that_only_looks_like_the_renamed_note_is_never_overwritten() {
        for dirty in [false, true] {
            let (_d, mut state) = crate::test_support::state_with(&[("a.md", "mine")]);
            let [a, b, c] = ["a.md", "b.md", "gone.md"].map(|r| state.vault_path(r));
            crate::test_support::activate_tab(&mut state, "a.md");
            state.docs.open(&a).expect("open");
            state.docs.wait_undo();
            if dirty {
                state.docs.get_mut(&a).expect("doc").apply_edit(0..0, "1");
            }
            let at = std::fs::metadata(&a)
                .and_then(|m| m.modified())
                .expect("time");
            std::fs::write(&b, "else").expect("write");
            std::fs::File::options()
                .write(true)
                .open(&b)
                .and_then(|f| f.set_modified(at))
                .expect("same time");
            std::fs::remove_file(&a).expect("remove");
            outside(&mut state, &a, &b);
            let doc = state.docs.get(&b).expect("followed");
            assert_eq!(doc.external_change, dirty, "a conflict, not a silent save");
            assert_eq!(doc.text, if dirty { "1mine" } else { "else" });
            let _ = state.docs.save(&b);
            assert_eq!(std::fs::read_to_string(&b).expect("read"), "else");
            std::fs::remove_file(&b).expect("remove");
            outside(&mut state, &b, &c);
            assert!(state.docs.get(&b).expect("doc").deleted);
            if let Some(wait) = crate::command::tell_stuck(&mut state) {
                std::thread::sleep(wait);
                crate::command::tell_stuck(&mut state);
            }
            let why = if dirty { "changed" } else { "was deleted" };
            let errors = || state.status.msgs.iter().filter(|m| m.error);
            assert_eq!(errors().count(), 1);
            assert!(errors().all(|m| m.text.contains(why)), "told once");
        }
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
        let known = |p| j.known(wall_ms()).get(Path::new(p)).copied();
        assert_eq!(known("x.md"), Some(false), "it can come back");
        assert_eq!(known("y.md"), None);
    }

    #[cfg(feature = "collab")]
    const BOB: u64 = 0xb0b;
    #[cfg(feature = "collab")]
    const CLEO: u64 = 0xc1e0;

    #[cfg(feature = "collab")]
    fn shared_note(
        text: &str,
    ) -> (
        tempfile::TempDir,
        crate::state::AppState,
        std::path::PathBuf,
        [crate::docs::Doc; 2],
    ) {
        crate::i18n::isolate_thread();
        let (d, mut st) = crate::test_support::state_with(&[("n.md", text)]);
        let path = st.vault_path("n.md");
        let host = st.docs.open(&path).expect("open");
        host.share().expect("share");
        let guests = [(); 2].map(|()| {
            let mut g = crate::docs::Doc::scratch("");
            g.join().expect("join");
            let sv = g.collab_state_vector().expect("sv");
            g.collab_receive(&host.collab_diff(&sv).expect("diff"))
                .expect("sync");
            g.collab_take_updates();
            g
        });
        (d, st, path, guests)
    }

    #[cfg(feature = "collab")]
    fn edit(
        st: &mut crate::state::AppState,
        path: &Path,
        g: &mut [crate::docs::Doc; 2],
        who: usize,
        at: usize,
        s: &str,
    ) {
        assert!(g[who].apply_edit(at..at, s));
        let id = [BOB, CLEO][who];
        for u in g[who].collab_take_updates() {
            let host = st.docs.get_mut(path).expect("host");
            host.collab_receive_from(&u, id).expect("host");
            g[1 - who].collab_receive_from(&u, id).expect("relay");
        }
    }

    #[cfg(feature = "collab")]
    fn last_step(st: &crate::state::AppState, path: &Path) -> usize {
        st.docs
            .get(path)
            .and_then(|d| d.history())
            .map_or(0, |h| h.undo_groups() - 1)
    }

    #[cfg(feature = "collab")]
    fn settle(st: &mut crate::state::AppState, path: &Path, want: &str) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while st.docs.get(path).is_none_or(|d| d.text != want) {
            assert!(
                std::time::Instant::now() < end,
                "{:?}",
                st.status.msgs.iter().map(|m| &m.text).collect::<Vec<_>>()
            );
            super::poll(st);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[cfg(feature = "collab")]
    #[test]
    fn an_undo_still_lands_when_a_peers_edit_arrives_while_it_is_planned() {
        let (_d, mut st, path, mut g) = shared_note("one two three");
        edit(&mut st, &path, &mut g, 0, 3, " B");
        let (k, v) = (
            last_step(&st, &path),
            st.docs.get(&path).expect("doc").version,
        );
        super::selective_undo(&mut st.core_mut(), &path, k, v, false);
        edit(&mut st, &path, &mut g, 1, 15, "!");
        settle(&mut st, &path, "one two three!");
    }

    #[cfg(feature = "collab")]
    #[test]
    fn an_undo_that_also_reverts_a_later_step_names_every_author() {
        let (_d, mut st, path, mut g) = shared_note("one two");
        edit(&mut st, &path, &mut g, 0, 3, " B");
        edit(&mut st, &path, &mut g, 1, 4, "C");
        assert_eq!(st.docs.get(&path).expect("doc").text, "one CB two");
        let k = last_step(&st, &path) - 1;
        let v = st.docs.get(&path).expect("doc").version;
        super::selective_undo(&mut st.core_mut(), &path, k, v, true);
        settle(&mut st, &path, "one two");
        let doc = st.docs.get_mut(&path).expect("doc");
        let h = doc.history().expect("history");
        let s = h.undo_step(h.undo_groups() - 1).expect("step");
        assert_eq!(s.undid, [BOB, CLEO]);
        let sent = doc.collab_take_out().pop().and_then(|o| o.reverted);
        assert_eq!(sent.map(|(t, _)| t), Some(vec![BOB, CLEO]));
    }
}
