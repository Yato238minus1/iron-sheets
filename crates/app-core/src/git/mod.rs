mod backup;
mod diff;
mod discovery;
mod lists;
mod model;
mod ops;
mod process;
mod safety;
mod status;
#[cfg(test)]
mod test_util;
mod worker;

pub use backup::discard_backup_folder;
pub use diff::diff_lines;
pub use discovery::posix_rel_to_path;
pub use model::{
    Branch, ChangeEntry, Commit, DiffKind, DiffMark, GitAvailability, GitDialog, GitFileStatus,
    GitOp, GitSnapshot, HISTORY_LIMIT, HunkNav, OpOutcome, RemoteInfo, RepoSnapshot, Stash,
};
pub use safety::{remote_name_error, remote_url_error};

use crate::command::Command as AppCommand;
use crate::i18n::{fill, tr};
use crate::modules::{GIT, Module, ModuleCx};
use crate::state::AppState;
use backup::backup_stamp;
use crossbeam_channel::{Receiver, Sender, unbounded};
use discovery::path_to_posix_rel;
use iron_sheets_core::glob::ExcludeSet;
use iron_sheets_core::watch::FsEvent;
use model::{is_long, is_quiet};
use parking_lot::Mutex;
use rustc_hash::{FxHashMap, FxHashSet};
use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use worker::{WorkerCmd, WorkerMsg, worker_loop};

pub const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;
const DIFF_DEBOUNCE: Duration = Duration::from_millis(150);
const MAX_CACHED_DIFFS: usize = 32;
const REWALK_AFTER: Duration = Duration::from_secs(30);

#[derive(Clone)]
struct CachedDiff {
    repo_root: PathBuf,
    version: u64,
    head_oid: Option<String>,
    marks: Arc<[DiffMark]>,
    old: Arc<str>,
    seq: u64,
}

#[derive(Default)]
struct DiffState {
    seq: u64,
    cache: FxHashMap<PathBuf, CachedDiff>,
    in_flight: FxHashMap<PathBuf, (u64, Option<String>)>,
}

pub struct GitModule {
    snapshot: Arc<GitSnapshot>,
    diff_state: Mutex<DiffState>,
    tx: Option<Sender<WorkerCmd>>,
    rx: Option<Receiver<WorkerMsg>>,
    roots: Vec<PathBuf>,
    excludes: ExcludeSet,
    folders: [Vec<String>; 2],
    identity: Vec<String>,
    last_walk: Instant,
    scanning_flag: Arc<AtomicBool>,
    pending_diffs: Arc<AtomicUsize>,
    git_bin_override: Option<String>,
    scan_req_gen: u64,
    scan_done_gen: u64,
    pending_ops: Arc<AtomicUsize>,
    busy: FxHashMap<PathBuf, &'static str>,
    remotes: FxHashMap<PathBuf, String>,
    remote_asked: FxHashMap<PathBuf, String>,
    branches: FxHashMap<PathBuf, Result<Arc<[Branch]>, String>>,
    remote_list: FxHashMap<PathBuf, Result<Arc<[RemoteInfo]>, String>>,
    stashes: FxHashMap<PathBuf, Result<Arc<[Stash]>, String>>,
    history: FxHashMap<PathBuf, Result<Arc<[Commit]>, String>>,
    version: Option<(PathBuf, String, Result<Arc<str>, String>)>,
    history_asked: FxHashSet<PathBuf>,
    head_message: Option<(PathBuf, Result<String, String>)>,
    dialog: Option<GitDialog>,
    hunk_request: Option<(PathBuf, HunkNav)>,
    last: Option<OpOutcome>,
    unreported: Vec<OpOutcome>,
    stash_offer: Option<(String, AppCommand)>,
    serial: u64,
}

impl Default for GitModule {
    fn default() -> Self {
        Self::new()
    }
}

impl GitModule {
    pub fn new() -> Self {
        GitModule {
            snapshot: Arc::new(GitSnapshot::default()),
            diff_state: Mutex::new(DiffState::default()),
            tx: None,
            rx: None,
            roots: Vec::new(),
            excludes: ExcludeSet::default(),
            folders: Default::default(),
            identity: Vec::new(),
            last_walk: Instant::now(),
            scanning_flag: Arc::new(AtomicBool::new(false)),
            pending_diffs: Arc::new(AtomicUsize::new(0)),
            git_bin_override: None,
            scan_req_gen: 0,
            scan_done_gen: 0,
            pending_ops: Arc::new(AtomicUsize::new(0)),
            busy: FxHashMap::default(),
            remotes: FxHashMap::default(),
            remote_asked: FxHashMap::default(),
            branches: FxHashMap::default(),
            remote_list: FxHashMap::default(),
            stashes: FxHashMap::default(),
            history: FxHashMap::default(),
            version: None,
            history_asked: FxHashSet::default(),
            head_message: None,
            dialog: None,
            hunk_request: None,
            last: None,
            unreported: Vec::new(),
            stash_offer: None,
            serial: 0,
        }
    }

    pub fn panel_shown<U>(state: &AppState<U>) -> bool {
        Self::of(state).is_some() && !state.workspace.roots.is_empty()
    }

    pub fn busy(&self, root: &Path) -> Option<&'static str> {
        self.busy.get(root).copied()
    }

    pub fn remote_of(&self, root: &Path) -> Option<&str> {
        self.remotes.get(root).map(String::as_str)
    }

    pub fn branches(&self, root: &Path) -> Option<Result<Arc<[Branch]>, String>> {
        self.branches.get(root).cloned()
    }

    pub fn remote_list(&self, root: &Path) -> Option<Result<Arc<[RemoteInfo]>, String>> {
        self.remote_list.get(root).cloned()
    }

    pub fn stash_list(&self, root: &Path) -> Option<Result<Arc<[Stash]>, String>> {
        self.stashes.get(root).cloned()
    }

    pub fn file_history(&self, path: &Path) -> Option<Result<Arc<[Commit]>, String>> {
        self.history.get(path).cloned()
    }

    pub fn version_text(&self, path: &Path, hash: &str) -> Option<Result<Arc<str>, String>> {
        self.version
            .as_ref()
            .filter(|(p, h, _)| p == path && h == hash)
            .map(|(_, _, t)| t.clone())
    }

    pub fn take_head_message(&mut self, root: &Path) -> Option<Result<String, String>> {
        self.head_message
            .take_if(|(r, _)| r == root)
            .map(|(_, t)| t)
    }

    pub fn take_dialog(&mut self) -> Option<GitDialog> {
        self.dialog.take()
    }

    pub fn take_hunk_request(&mut self) -> Option<(PathBuf, HunkNav)> {
        self.hunk_request.take()
    }

    pub fn scanning(&self) -> bool {
        self.scan_pending()
    }

    pub fn last_outcome(&self) -> Option<&OpOutcome> {
        self.last.as_ref()
    }

    fn record(&mut self, repo_root: PathBuf, op: &'static str, result: Result<String, String>) {
        self.serial += 1;
        let o = OpOutcome {
            serial: self.serial,
            repo_root,
            op,
            result,
        };
        self.unreported.push(o.clone());
        self.last = Some(o);
    }

    fn start_op(&mut self, kind: &str, path: &Path, payload: &str) {
        let snap = Arc::clone(&self.snapshot);
        let Some(label) = op_label(kind) else { return };
        if kind == "init" {
            return self.start_init(&snap, path, label);
        }
        let repo = if path.as_os_str().is_empty() {
            Err(tr("Open a note inside a repository first"))
        } else {
            snap.repo_for_path(path)
                .ok_or(tr("This folder is not in a Git repository"))
        };
        let repo = match repo {
            Ok(r) => r,
            Err(e) => {
                if kind != "remote" {
                    self.record(PathBuf::new(), label, Err(e.into()));
                }
                return;
            }
        };
        let root = repo.repo_root.clone();
        match kind {
            "remote" => {
                if let Some(tx) = &self.tx {
                    if self.remote_asked.get(&root) != Some(&repo.branch) {
                        self.remote_asked.insert(root.clone(), repo.branch.clone());
                        let _ = tx.send(WorkerCmd::Remote { repo_root: root });
                    }
                }
            }
            "branches" | "remotes" | "stashes" => self.open_list(kind, root, label),
            "head_message" => {
                if let Some(tx) = &self.tx {
                    let _ = tx.send(WorkerCmd::HeadMessage { repo_root: root });
                }
            }
            "history" | "show" => self.ask_file(kind, repo, path, payload, label),
            _ => match op_for(kind, repo, path, payload) {
                Some(op) => self.send_op(root, label, op),
                None => {
                    let why = if kind == "discard" {
                        tr("That file has no changes to discard")
                    } else {
                        tr("That file is not inside the repository")
                    };
                    self.record(root, label, Err(why.into()));
                }
            },
        }
    }

    fn start_init(&mut self, snap: &GitSnapshot, path: &Path, label: &'static str) {
        let root = self
            .roots
            .iter()
            .filter(|r| path.starts_with(r))
            .max_by_key(|r| r.as_os_str().len())
            .cloned();
        match root {
            None => self.record(
                PathBuf::new(),
                label,
                Err(tr("Open a note in the folder first").into()),
            ),
            Some(r) if snap.repo_for_path(&r).is_some() => self.record(
                r,
                label,
                Err(tr("This folder is already in a Git repository").into()),
            ),
            Some(r) => self.send_op(r, label, GitOp::Init),
        }
    }

    fn open_list(&mut self, kind: &str, root: PathBuf, label: &'static str) {
        let Some(tx) = &self.tx else {
            return self.record(root, label, Err(tr("Git is not running").into()));
        };
        let (cmd, dialog) = match kind {
            "branches" => (
                WorkerCmd::Branches {
                    repo_root: root.clone(),
                },
                GitDialog::Branches(root),
            ),
            "remotes" => (
                WorkerCmd::RemoteList {
                    repo_root: root.clone(),
                },
                GitDialog::Remotes(root),
            ),
            _ => (
                WorkerCmd::Stashes {
                    repo_root: root.clone(),
                },
                GitDialog::Stashes(root),
            ),
        };
        let _ = tx.send(cmd);
        self.dialog = Some(dialog);
    }

    fn ask_file(
        &mut self,
        kind: &str,
        repo: &RepoSnapshot,
        path: &Path,
        hash: &str,
        label: &'static str,
    ) {
        let root = repo.repo_root.clone();
        let Some(tx) = &self.tx else {
            return self.record(root, label, Err(tr("Git is not running").into()));
        };
        let Some(rel) = repo_rel(repo, path) else {
            return self.record(
                root,
                label,
                Err(tr("That file is not inside the repository").into()),
            );
        };
        let cmd = if kind == "history" {
            self.dialog = Some(GitDialog::History(path.to_path_buf()));
            if !self.history_asked.insert(path.to_path_buf()) {
                return;
            }
            self.history.remove(path);
            WorkerCmd::History {
                repo_root: root,
                path: path.to_path_buf(),
                rel,
            }
        } else {
            let at = self
                .history
                .get(path)
                .and_then(|h| h.as_ref().ok())
                .and_then(|h| h.iter().find(|c| c.hash == hash))
                .map_or(rel, |c| c.path.clone());
            self.version = None;
            WorkerCmd::Show {
                repo_root: root,
                path: path.to_path_buf(),
                hash: hash.to_string(),
                rel: at,
            }
        };
        let _ = tx.send(cmd);
    }

    pub fn hunk_op(&mut self, path: &Path, mark: DiffMark, text: String, stage: bool) {
        let label = if stage {
            crate::tr_noop!("Stage hunk")
        } else {
            crate::tr_noop!("Unstage hunk")
        };
        let snap = Arc::clone(&self.snapshot);
        let Some(repo) = snap.repo_for_path(path) else {
            return self.record(
                PathBuf::new(),
                label,
                Err(tr("This note is not in a Git repository").into()),
            );
        };
        match repo_rel(repo, path) {
            Some(rel) => self.send_op(
                repo.repo_root.clone(),
                label,
                GitOp::Hunk {
                    orig: renamed_from(repo, &rel),
                    rel,
                    mark,
                    text,
                    stage,
                },
            ),
            None => self.record(
                repo.repo_root.clone(),
                label,
                Err(tr("That file is not inside the repository").into()),
            ),
        }
    }

    fn send_op(&mut self, root: PathBuf, label: &'static str, op: GitOp) {
        let err = match &op {
            _ if self.busy.contains_key(&root) => Some(fill(
                tr("Wait for the running {op} to finish"),
                &[("op", tr(self.busy[&root]))],
            )),
            GitOp::Commit(m) | GitOp::Amend(m) if m.trim().is_empty() => {
                Some(tr("Enter a commit message first").into())
            }
            _ if self.tx.is_none() => Some(tr("Git is not running").into()),
            _ => None,
        };
        if let (None, Some(tx)) = (&err, &self.tx) {
            if is_long(label) {
                self.busy.insert(root.clone(), label);
            }
            self.pending_ops.fetch_add(1, Ordering::AcqRel);
            if tx
                .send(WorkerCmd::Op {
                    repo_root: root.clone(),
                    op,
                })
                .is_err()
            {
                self.pending_ops.fetch_sub(1, Ordering::AcqRel);
                self.busy.remove(&root);
                self.record(root, label, Err(tr("Git is not running").into()));
            }
        } else if let Some(e) = err {
            self.record(root, label, Err(e));
        }
    }

    fn bump_gen(&mut self) -> u64 {
        self.scan_req_gen = self.scan_req_gen.wrapping_add(1);
        self.scan_req_gen
    }

    fn scan_pending(&self) -> bool {
        self.scan_done_gen < self.scan_req_gen || self.scanning_flag.load(Ordering::Acquire)
    }

    pub fn of<U>(state: &AppState<U>) -> Option<&GitModule> {
        state.modules.get::<GitModule>(GIT)
    }

    pub fn of_mut<U>(state: &mut AppState<U>) -> Option<&mut GitModule> {
        state.modules.get_mut::<GitModule>(GIT)
    }

    pub fn snapshot(&self) -> &Arc<GitSnapshot> {
        &self.snapshot
    }

    pub fn set_excludes(&mut self, globs: &[String]) {
        let excludes = ExcludeSet::new(globs);
        if excludes != self.excludes {
            self.excludes = excludes;
            self.send_scope();
        }
    }

    pub fn set_repo_folders(&mut self, include: &[String], exclude: &[String]) {
        if self.folders != [include, exclude] {
            self.folders = [include.to_vec(), exclude.to_vec()];
            self.send_scope();
        }
    }

    pub fn stage_repo_folders(&mut self, include: &[String], exclude: &[String]) {
        self.folders = [include.to_vec(), exclude.to_vec()];
    }

    fn send_scope(&mut self) {
        if self.tx.is_some() {
            let scan_gen = self.bump_gen();
            if let Some(tx) = &self.tx {
                let _ = tx.send(WorkerCmd::SetExcludes {
                    excludes: self.excludes.clone(),
                    folders: self.folders.clone(),
                    scan_gen,
                });
            }
        }
    }

    pub fn set_identity(&mut self, name: &str, email: &str) {
        let args = ops::identity_args(name, email);
        if args != self.identity {
            self.identity = args.clone();
            if let Some(tx) = &self.tx {
                let _ = tx.send(WorkerCmd::SetIdentity(args));
            }
        }
    }

    pub fn set_git_bin_override(&mut self, bin: Option<String>) {
        self.git_bin_override = bin.clone();
        if self.tx.is_some() {
            let scan_gen = self.bump_gen();
            if let Some(tx) = &self.tx {
                let _ = tx.send(WorkerCmd::SetGitBin { bin, scan_gen });
            }
        }
    }

    pub fn diff_repaint_delay(
        &self,
        path: &Path,
        text_len: usize,
        is_dirty: bool,
        last_edit: Instant,
    ) -> Option<Duration> {
        if text_len > MAX_DIFF_BYTES || self.snapshot.availability != GitAvailability::Ready {
            return None;
        }
        let repo = self.snapshot.repo_for_path(path)?;
        let status = repo.status_of(path);
        if matches!(
            status,
            Some(GitFileStatus::Untracked | GitFileStatus::Ignored)
        ) {
            return None;
        }
        if is_dirty {
            return Some(DIFF_DEBOUNCE.saturating_sub(last_edit.elapsed()));
        }
        if status.is_some() || self.diff_state.lock().cache.contains_key(path) {
            return Some(Duration::ZERO);
        }
        None
    }

    pub fn hunk_data(&self, path: &Path) -> Option<(Arc<[DiffMark]>, Arc<str>, u64)> {
        self.diff_state
            .lock()
            .cache
            .get(path)
            .filter(|c| !c.marks.is_empty())
            .map(|c| (Arc::clone(&c.marks), Arc::clone(&c.old), c.version))
    }

    pub fn diff_marks(
        &self,
        path: &Path,
        version: u64,
        text_len: usize,
        is_dirty: bool,
        last_edit: Instant,
        text: impl FnOnce() -> String,
    ) -> (Arc<[DiffMark]>, Option<Duration>) {
        let empty = || Arc::from([]) as Arc<[DiffMark]>;
        if text_len > MAX_DIFF_BYTES || self.snapshot.availability != GitAvailability::Ready {
            let mut ds = self.diff_state.lock();
            ds.cache.remove(path);
            ds.in_flight.remove(path);
            return (empty(), None);
        }
        let Some(repo) = self.snapshot.repo_for_path(path) else {
            return (empty(), None);
        };
        let status = repo.status_of(path);
        if matches!(
            status,
            Some(GitFileStatus::Untracked | GitFileStatus::Ignored)
        ) {
            let mut ds = self.diff_state.lock();
            ds.cache.remove(path);
            ds.in_flight.remove(path);
            return (empty(), None);
        }
        if !is_dirty && status.is_none() {
            if !self.scan_pending() {
                let mut ds = self.diff_state.lock();
                ds.cache.remove(path);
                ds.in_flight.remove(path);
                return (empty(), None);
            }
            let ds = self.diff_state.lock();
            let marks = ds
                .cache
                .get(path)
                .filter(|c| c.repo_root == repo.repo_root && c.head_oid == repo.head_oid)
                .map_or_else(empty, |c| Arc::clone(&c.marks));
            return (marks, None);
        }
        let head_oid = repo.head_oid.clone();
        let mut ds = self.diff_state.lock();
        if let Some(c) = ds.cache.get(path) {
            if c.version == version && c.head_oid == head_oid && c.repo_root == repo.repo_root {
                return (Arc::clone(&c.marks), None);
            }
        }
        let prev_marks = ds
            .cache
            .get(path)
            .map_or_else(empty, |c| Arc::clone(&c.marks));
        if is_dirty {
            let elapsed = last_edit.elapsed();
            if elapsed < DIFF_DEBOUNCE {
                return (prev_marks, Some(DIFF_DEBOUNCE.saturating_sub(elapsed)));
            }
        }
        if ds
            .in_flight
            .get(path)
            .is_some_and(|(v, h)| *v == version && *h == head_oid)
        {
            return (prev_marks, None);
        }
        let Some(rel_posix) = repo_rel(repo, path) else {
            return (empty(), None);
        };
        let Some(tx) = &self.tx else {
            return (prev_marks, None);
        };
        let is_added = status == Some(GitFileStatus::Added) || (repo.unborn && status.is_some());
        let head_rel = renamed_from(repo, &rel_posix).unwrap_or(rel_posix);
        let text_owned = text();
        ds.in_flight
            .insert(path.to_path_buf(), (version, head_oid.clone()));
        self.pending_diffs.fetch_add(1, Ordering::AcqRel);
        if tx
            .send(WorkerCmd::ComputeDiff {
                repo_root: repo.repo_root.clone(),
                path: path.to_path_buf(),
                rel_posix: head_rel,
                version,
                head_oid,
                is_added,
                text: text_owned,
            })
            .is_err()
        {
            self.pending_diffs.fetch_sub(1, Ordering::AcqRel);
            ds.in_flight.remove(path);
        }
        (prev_marks, None)
    }

    fn on_msg(&mut self, msg: WorkerMsg) -> bool {
        match msg {
            WorkerMsg::Snapshot { snap, scan_gen } => {
                self.scan_done_gen = self.scan_done_gen.max(scan_gen);
                if *self.snapshot == snap {
                    return false;
                }
                let mut ds = self.diff_state.lock();
                ds.cache.retain(|_, c| {
                    snap.availability == GitAvailability::Ready
                        && snap
                            .repos
                            .iter()
                            .any(|r| r.repo_root == c.repo_root && r.head_oid == c.head_oid)
                });
                self.snapshot = Arc::new(snap);
                true
            }
            WorkerMsg::ScanAck(scan_gen) => {
                self.scan_done_gen = self.scan_done_gen.max(scan_gen);
                self.diff_state
                    .lock()
                    .cache
                    .keys()
                    .any(|p| self.snapshot.status_of(p).is_none())
            }
            WorkerMsg::Remote { repo_root, url } => {
                match url {
                    Some(u) => self.remotes.insert(repo_root, u),
                    None => self.remotes.remove(&repo_root),
                };
                true
            }
            WorkerMsg::Branches { repo_root, list } => {
                self.branches.insert(repo_root, list.map(Arc::from));
                true
            }
            WorkerMsg::RemoteList { repo_root, list } => {
                self.remote_list.insert(repo_root, list.map(Arc::from));
                true
            }
            WorkerMsg::Stashes { repo_root, list } => {
                self.stashes.insert(repo_root, list.map(Arc::from));
                true
            }
            WorkerMsg::History { path, list } => {
                self.history_asked.remove(&path);
                self.history.insert(path, list.map(Arc::from));
                true
            }
            WorkerMsg::Show { path, hash, text } => {
                self.version = Some((path, hash, text.map(Arc::from)));
                true
            }
            WorkerMsg::HeadMessage { repo_root, text } => {
                self.head_message = Some((repo_root, text));
                true
            }
            WorkerMsg::OpDone {
                repo_root,
                op,
                result,
                switch_to,
            } => {
                if let Some(branch) = switch_to {
                    self.stash_offer = result
                        .as_ref()
                        .err()
                        .and_then(|e| stash_switch_offer(e, &repo_root, &branch));
                }
                self.on_op_done(repo_root, op, result);
                true
            }
            WorkerMsg::DiffDone {
                path,
                version,
                head_oid,
                marks,
                old,
            } => self.on_diff_done(path, version, head_oid, marks, old),
        }
    }

    fn on_op_done(&mut self, repo_root: PathBuf, op: &'static str, result: Result<String, String>) {
        if is_long(op) {
            self.busy.remove(&repo_root);
        }
        if let Some(tx) = &self.tx {
            if self.branches.contains_key(&repo_root) {
                let _ = tx.send(WorkerCmd::Branches {
                    repo_root: repo_root.clone(),
                });
            }
            if self.remote_list.contains_key(&repo_root) {
                let _ = tx.send(WorkerCmd::RemoteList {
                    repo_root: repo_root.clone(),
                });
            }
            if self.stashes.contains_key(&repo_root) {
                let _ = tx.send(WorkerCmd::Stashes {
                    repo_root: repo_root.clone(),
                });
            }
        }
        if op == "Fetch" {
            let scan_gen = self.bump_gen();
            if let Some(tx) = &self.tx {
                let _ = tx.send(WorkerCmd::Refresh {
                    force_rediscover: false,
                    scan_gen,
                    paths: None,
                });
            }
        }
        self.record(repo_root, op, result);
    }

    fn on_diff_done(
        &mut self,
        path: PathBuf,
        version: u64,
        head_oid: Option<String>,
        marks: Arc<[DiffMark]>,
        old: Arc<str>,
    ) -> bool {
        let repo_root = self
            .snapshot
            .repo_for_path(&path)
            .map(|r| r.repo_root.clone())
            .unwrap_or_default();
        let mut ds = self.diff_state.lock();
        if ds
            .in_flight
            .get(&path)
            .is_some_and(|(v, h)| *v == version && *h == head_oid)
        {
            ds.in_flight.remove(&path);
        }
        let prev_same = ds.cache.get(&path).is_some_and(|c| c.marks == marks);
        ds.seq += 1;
        let seq = ds.seq;
        ds.cache.insert(
            path,
            CachedDiff {
                repo_root,
                version,
                head_oid,
                marks,
                old,
                seq,
            },
        );
        while ds.cache.len() > MAX_CACHED_DIFFS {
            let Some(oldest) = ds
                .cache
                .iter()
                .min_by_key(|(_, c)| c.seq)
                .map(|(p, _)| p.clone())
            else {
                break;
            };
            ds.cache.remove(&oldest);
        }
        !prev_same
    }
}

impl Module for GitModule {
    fn id(&self) -> &'static str {
        GIT
    }

    fn start(&mut self, cx: &mut ModuleCx) {
        if self.tx.is_some() {
            return;
        }
        let (cmd_tx, cmd_rx) = unbounded();
        let (msg_tx, msg_rx) = unbounded();
        let waker = cx.waker.clone();
        let scanning_flag = self.scanning_flag.clone();
        let pending_diffs = self.pending_diffs.clone();
        let pending_ops = self.pending_ops.clone();
        let initial_roots = self.roots.clone();
        let initial_scope = (
            self.excludes.clone(),
            self.folders.clone(),
            self.identity.clone(),
        );
        let initial_bin = self.git_bin_override.clone();
        let initial_gen = if !initial_roots.is_empty() {
            self.bump_gen()
        } else {
            0
        };
        match std::thread::Builder::new()
            .name("iron-sheets-git".into())
            .spawn(move || {
                worker_loop(
                    cmd_rx,
                    msg_tx,
                    waker,
                    scanning_flag,
                    pending_diffs,
                    pending_ops,
                    initial_roots,
                    initial_scope,
                    initial_bin,
                    initial_gen,
                );
            }) {
            Ok(_) => {
                self.tx = Some(cmd_tx);
                self.rx = Some(msg_rx);
            }
            Err(_) => {
                self.scan_done_gen = self.scan_req_gen;
                self.snapshot = Arc::new(GitSnapshot {
                    availability: GitAvailability::Unavailable,
                    ..Default::default()
                });
            }
        }
    }

    fn on_command(&mut self, id: &str, path: &Path, arg: &str, _cx: &mut ModuleCx) {
        match id.strip_prefix("git.") {
            Some(k @ ("hunk" | "hunk_next" | "hunk_prev")) if !path.as_os_str().is_empty() => {
                let nav = match k {
                    "hunk" => HunkNav::At,
                    "hunk_next" => HunkNav::Next,
                    _ => HunkNav::Prev,
                };
                self.hunk_request = Some((path.to_path_buf(), nav));
            }
            Some(kind) => self.start_op(kind, path, arg),
            None => {}
        }
    }

    fn on_save(&mut self, path: &Path) {
        if !self.roots.is_empty() && self.tx.is_some() {
            let scan_gen = self.bump_gen();
            if let Some(tx) = &self.tx {
                let _ = tx.send(WorkerCmd::Refresh {
                    force_rediscover: false,
                    scan_gen,
                    paths: Some(vec![path.to_path_buf()]),
                });
            }
        }
    }

    fn on_workspace_roots(&mut self, roots: &[PathBuf]) {
        self.roots = roots.to_vec();
        if self.tx.is_some() {
            let scan_gen = self.bump_gen();
            if let Some(tx) = &self.tx {
                let _ = tx.send(WorkerCmd::SetRoots {
                    roots: self.roots.clone(),
                    folders: self.folders.clone(),
                    scan_gen,
                });
            }
        }
    }

    fn on_focus_gained(&mut self) {
        if !self.roots.is_empty() && self.tx.is_some() {
            let scan_gen = self.bump_gen();
            if let Some(tx) = &self.tx {
                if self.last_walk.elapsed() > REWALK_AFTER {
                    self.last_walk = Instant::now();
                    let _ = tx.send(WorkerCmd::Rewalk);
                }
                let _ = tx.send(WorkerCmd::Refresh {
                    force_rediscover: false,
                    scan_gen,
                    paths: None,
                });
            }
        }
    }

    fn on_fs_event(&mut self, evs: &[FsEvent]) {
        if evs.is_empty() {
            return;
        }
        let force_rediscover = evs.iter().any(|e| matches!(e, FsEvent::Rescan));
        if !self.roots.is_empty() && self.tx.is_some() {
            let scan_gen = self.bump_gen();
            if let Some(tx) = &self.tx {
                let paths = evs.iter().map(|e| match e {
                    FsEvent::Changed(p) | FsEvent::Removed(p) => Some(p.clone()),
                    FsEvent::Rescan => None,
                });
                let _ = tx.send(WorkerCmd::Refresh {
                    force_rediscover,
                    scan_gen,
                    paths: paths.collect(),
                });
            }
        }
    }

    fn poll(&mut self) -> bool {
        let Some(rx) = self.rx.clone() else {
            return false;
        };
        let mut changed = false;
        while let Ok(msg) = rx.try_recv() {
            changed |= self.on_msg(msg);
        }
        changed
    }

    fn in_flight(&self) -> usize {
        usize::from(self.scanning_flag.load(Ordering::Acquire))
            + self.pending_diffs.load(Ordering::Acquire)
            + self.pending_ops.load(Ordering::Acquire)
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

fn op_label(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "stage" => crate::tr_noop!("Stage"),
        "unstage" => crate::tr_noop!("Unstage"),
        "stage_all" => crate::tr_noop!("Stage all"),
        "commit" => crate::tr_noop!("Commit"),
        "push" => crate::tr_noop!("Push"),
        "pull" => crate::tr_noop!("Pull"),
        "remote" => crate::tr_noop!("Remote"),
        "init" => crate::tr_noop!("Init"),
        "discard" => crate::tr_noop!("Discard"),
        "undo_discard" => crate::tr_noop!("Undo discard"),
        "switch" => crate::tr_noop!("Switch branch"),
        "stash_switch" => crate::tr_noop!("Stash and switch"),
        "branch_new" => crate::tr_noop!("New branch"),
        "branch_delete" => crate::tr_noop!("Delete branch"),
        "remote_add" => crate::tr_noop!("Add remote"),
        "remote_remove" => crate::tr_noop!("Remove remote"),
        "remote_rename" => crate::tr_noop!("Rename remote"),
        "fetch" => crate::tr_noop!("Fetch"),
        "branches" => crate::tr_noop!("Branches"),
        "remotes" => crate::tr_noop!("Remotes"),
        "stashes" => crate::tr_noop!("Stashes"),
        "stash_save" => crate::tr_noop!("Stash"),
        "stash_apply" => crate::tr_noop!("Apply stash"),
        "stash_pop" => crate::tr_noop!("Pop stash"),
        "stash_drop" => crate::tr_noop!("Drop stash"),
        "amend" => crate::tr_noop!("Amend"),
        "history" => crate::tr_noop!("History"),
        "show" => crate::tr_noop!("Show"),
        "head_message" => crate::tr_noop!("Amend"),
        _ => return None,
    })
}

fn stash_switch_offer(error: &str, repo_root: &Path, branch: &str) -> Option<(String, AppCommand)> {
    (error.contains("would be overwritten") || error.contains("would be removed")).then(|| {
        let untracked = u8::from(error.contains("untracked working tree files"));
        (
            fill(
                tr("Switching to {branch} would overwrite your changes"),
                &[("branch", branch)],
            ),
            AppCommand::Module {
                id: "git.stash_switch",
                path: repo_root.to_path_buf(),
                arg: format!("{untracked}\0{branch}"),
            },
        )
    })
}

fn repo_rel(repo: &RepoSnapshot, path: &Path) -> Option<String> {
    repo.translate_to_repo(path)
        .and_then(|p| path_to_posix_rel(&repo.repo_root, &p))
}

fn renamed_from(repo: &RepoSnapshot, rel: &str) -> Option<String> {
    repo.changes
        .iter()
        .find(|c| c.rel == rel && (c.x == b'R' || c.y == b'R'))
        .and_then(|c| c.orig.clone())
}

fn op_for(kind: &str, repo: &RepoSnapshot, path: &Path, payload: &str) -> Option<GitOp> {
    let rel = || repo_rel(repo, path);
    let (a, b) = payload.split_once('\0').unwrap_or((payload, ""));
    let stash_at = || a.parse().ok().map(|index| (index, b.to_string()));
    match kind {
        "stage" => rel().map(GitOp::Stage),
        "unstage" => rel().map(|rel| GitOp::Unstage {
            orig: repo
                .changes
                .iter()
                .find(|c| c.rel == rel && c.x == b'R')
                .and_then(|c| c.orig.clone()),
            rel,
        }),
        "stage_all" => Some(GitOp::StageAll),
        "commit" => Some(GitOp::Commit(payload.to_string())),
        "push" => Some(GitOp::Push),
        "discard" => rel()
            .filter(|r| {
                repo.changes
                    .iter()
                    .any(|c| c.rel.trim_end_matches('/') == r && c.unstaged())
            })
            .map(GitOp::Discard),
        "undo_discard" => Some(GitOp::UndoDiscard(
            (!payload.is_empty()).then(|| payload.to_string()),
        )),
        "switch" => Some(GitOp::Switch(payload.to_string())),
        "stash_switch" => Some(GitOp::StashSwitch {
            branch: b.to_string(),
            untracked: a == "1",
        }),
        "branch_new" => Some(GitOp::NewBranch(payload.to_string())),
        "branch_delete" => Some(GitOp::DeleteBranch(payload.to_string())),
        "remote_add" => Some(GitOp::RemoteAdd {
            name: a.to_string(),
            url: b.to_string(),
        }),
        "remote_remove" => Some(GitOp::RemoteRemove(payload.to_string())),
        "remote_rename" => Some(GitOp::RemoteRename {
            from: a.to_string(),
            to: b.to_string(),
        }),
        "fetch" => Some(GitOp::Fetch(
            (!payload.is_empty()).then(|| payload.to_string()),
        )),
        "stash_save" => Some(GitOp::StashSave {
            message: b.to_string(),
            untracked: a == "1",
        }),
        "stash_apply" => stash_at().map(|(index, oid)| GitOp::StashApply { index, oid }),
        "stash_pop" => stash_at().map(|(index, oid)| GitOp::StashPop { index, oid }),
        "stash_drop" => stash_at().map(|(index, oid)| GitOp::StashDrop { index, oid }),
        "amend" => Some(GitOp::Amend(payload.to_string())),
        "pull" => Some(GitOp::Pull),
        _ => None,
    }
}

pub fn identity<'a>(
    cfg: &'a iron_sheets_core::config::AppConfig,
    ws: &'a iron_sheets_core::workspace::WorkspaceGit,
) -> (&'a str, &'a str) {
    let pick = |w: &'a str, c: &'a str| {
        if w.trim().is_empty() {
            c.trim()
        } else {
            w.trim()
        }
    };
    (
        pick(&ws.name, &cfg.git_name),
        pick(&ws.email, &cfg.git_email),
    )
}

pub fn report<U>(state: &mut AppState<U>) {
    let Some(g) = GitModule::of_mut(state) else {
        return;
    };
    if g.unreported.is_empty() {
        return;
    }
    let mut offer = g.stash_offer.take();
    for o in std::mem::take(&mut g.unreported) {
        match o.result {
            Err(_)
                if o.op == "Switch branch"
                    && matches!(&offer, Some((_, AppCommand::Module { path, .. })) if *path == o.repo_root) =>
            {
                if let Some((text, cmd)) = offer.take() {
                    state.notify(text, Some((tr("Stash and switch"), cmd)), 20);
                }
            }
            Ok(t) if matches!(o.op, "Commit" | "Amend" | "Push" | "Pull" | "Init") => {
                state.status.info(format!("{}: {t}", tr(o.op)));
            }
            Ok(t) if o.op == "Discard" => {
                let undo =
                    backup_stamp(&t, &discard_backup_folder()).map(|stamp| AppCommand::Module {
                        id: "git.undo_discard",
                        path: o.repo_root.clone(),
                        arg: stamp,
                    });
                state.notify(t, undo.map(|u| (tr("Undo"), u)), 12);
            }
            Ok(_) if is_quiet(o.op) => {}
            Ok(t) => state.status.info(t),
            Err(e) if matches!(o.op, "Push" | "Pull") => {
                let dir = o.repo_root.file_name().map_or_else(String::new, |n| {
                    fill(tr(" in {folder}"), &[("folder", &n.to_string_lossy())])
                });
                state.status.error(fill(
                    tr("{op} failed: {error}. Run `git {command}` in a terminal{where}."),
                    &[
                        ("op", tr(o.op)),
                        ("error", e.trim_end_matches('.')),
                        ("command", &o.op.to_lowercase()),
                        ("where", &dir),
                    ],
                ));
            }
            Err(e) => state.status.error(fill(
                tr("{op} failed: {error}"),
                &[("op", tr(o.op)), ("error", &e)],
            )),
        }
    }
}

#[cfg(test)]
#[cfg_attr(not(unix), allow(unused_imports))]
mod tests {
    use super::discovery::{normalize_path, resolve_symlinks};
    use super::process::output;
    use super::test_util::*;
    use super::*;
    use crate::modules::{DEFS, Registry};
    use crate::platform::Waker;
    use iron_sheets_core::config::AppConfig;
    use std::io;
    use std::process::Command;

    #[test]
    fn turning_git_on_at_runtime_starts_with_the_folder_lists() {
        let (_d, mut state) = crate::test_support::state_with(&[]);
        state.config.module_git = false;
        crate::settings_model::apply(&mut state, false);
        assert!(!state.modules.enabled(GIT));
        state.modules.go_live(&mut ModuleCx {
            waker: &state.waker,
            commands: &mut state.commands,
        });
        state.workspace.git.exclude = vec!["vendor".into()];
        state.config.module_git = true;
        crate::settings_model::apply(&mut state, false);
        let g = GitModule::of(&state).expect("git on");
        assert_eq!(g.folders[1], vec!["vendor".to_string()]);
        assert_eq!(g.scan_req_gen, 1, "one scan, already with the folder lists");
    }

    #[test]
    fn disabled_module_costs_nothing_and_config_defaults_true() {
        assert!(AppConfig::default().module_git);
        let (legacy, _) = AppConfig::from_json(b"{}", "test");
        assert!(legacy.module_git);

        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut reg = Registry::default();
        let cfg = AppConfig {
            module_kanban: false,
            module_codehl: false,
            module_ligatures: false,
            module_git: false,
            module_calendar: false,
            module_plugins: false,
            ..Default::default()
        };
        assert!(!reg.sync(DEFS, &cfg, &mut cx));
        assert!(!reg.any());
        assert_eq!(reg.in_flight(), 0);
    }

    #[test]
    fn real_temp_repo_status_diff_commit_and_missing_git() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let non_git = tmp.path().join("plain");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&non_git).unwrap();

        let run_git = |args: &[&str]| {
            let out = Command::new("git")
                .current_dir(&repo)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        let note = repo.join("note.md");
        std::fs::write(&note, "line 1\nline 2\nline 3\n").unwrap();
        run_git(&["add", "note.md"]);
        run_git(&["commit", "-m", "init"]);

        std::fs::write(&note, "line 1\nline 2 modified\nline 3\nline 4\n").unwrap();
        let untracked = repo.join("new.md");
        std::fs::write(&untracked, "hello\n").unwrap();

        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.on_workspace_roots(&[repo.clone(), non_git.clone()]);
        m.start(&mut cx);

        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) {
            m.poll();
            if m.snapshot().availability == GitAvailability::Ready
                && m.snapshot()
                    .repos
                    .first()
                    .is_some_and(|r| r.dirty_count == 2)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let snap = m.snapshot();
        assert_eq!(snap.availability, GitAvailability::Ready);
        assert_eq!(snap.repos.len(), 1);
        assert_eq!(snap.repos[0].branch, "main");
        assert_eq!(snap.status_of(&note), Some(GitFileStatus::Modified));
        assert_eq!(snap.status_of(&untracked), Some(GitFileStatus::Untracked));
        assert_eq!(snap.status_of(&non_git), None);

        let past = Instant::now() - Duration::from_secs(1);
        let txt = std::fs::read_to_string(&note).unwrap();
        let _ = m.diff_marks(&note, 1, txt.len(), false, past, || txt.clone());
        let t1 = Instant::now();
        let mut got_marks = Arc::from([]) as Arc<[DiffMark]>;
        while t1.elapsed() < Duration::from_secs(30) {
            if m.poll() {
                let (marks, _) = m.diff_marks(&note, 1, txt.len(), false, past, || txt.clone());
                if !marks.is_empty() {
                    got_marks = marks;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            &*got_marks,
            &[
                DiffMark {
                    start: 1,
                    end: 2,
                    old_start: 1,
                    old_end: 2,
                    kind: DiffKind::Modified
                },
                DiffMark {
                    start: 3,
                    end: 4,
                    old_start: 3,
                    old_end: 3,
                    kind: DiffKind::Added
                },
            ]
        );
        assert_eq!(m.in_flight(), 0);

        run_git(&["add", "-A"]);
        run_git(&["commit", "-m", "second"]);
        let t2 = Instant::now();
        while t2.elapsed() < Duration::from_secs(30) {
            m.poll();
            if m.snapshot().repos[0].dirty_count == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(m.snapshot().repos[0].dirty_count, 0);

        m.set_git_bin_override(Some("/nonexistent/git-binary-for-test".into()));
        let t3 = Instant::now();
        while t3.elapsed() < Duration::from_secs(30) {
            m.poll();
            if m.snapshot().availability == GitAvailability::Unavailable {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(m.snapshot().availability, GitAvailability::Unavailable);
    }

    #[test]
    fn save_after_edit_preserves_diff_marks_until_scan_finishes_and_clears_on_revert() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let run_git = |args: &[&str]| {
            let out = Command::new("git")
                .current_dir(&repo)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        let note = repo.join("note.md");
        let orig = "line 1\nline 2\n";
        let edited = "line 1\nline 2 edited\n";
        std::fs::write(&note, orig).unwrap();
        run_git(&["add", "note.md"]);
        run_git(&["commit", "-m", "init"]);

        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);

        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) {
            m.poll();
            if m.snapshot().availability == GitAvailability::Ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(m.snapshot().availability, GitAvailability::Ready);
        assert_eq!(m.snapshot().status_of(&note), None);

        let past = Instant::now() - Duration::from_secs(1);
        let _ = m.diff_marks(&note, 1, edited.len(), true, past, || edited.into());
        let t1 = Instant::now();
        let mut cached = Arc::from([]) as Arc<[DiffMark]>;
        while t1.elapsed() < Duration::from_secs(30) {
            if m.poll() {
                let (marks, _) = m.diff_marks(&note, 1, edited.len(), true, past, || edited.into());
                if !marks.is_empty() {
                    cached = marks;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            &*cached,
            &[DiffMark {
                start: 1,
                end: 2,
                old_start: 1,
                old_end: 2,
                kind: DiffKind::Modified
            }]
        );

        std::fs::write(&note, edited).unwrap();
        m.on_save(&note);
        let (immediate_marks, _) =
            m.diff_marks(&note, 1, edited.len(), false, past, || edited.into());
        assert_eq!(
            &*immediate_marks,
            &[DiffMark {
                start: 1,
                end: 2,
                old_start: 1,
                old_end: 2,
                kind: DiffKind::Modified
            }]
        );

        let t2 = Instant::now();
        while t2.elapsed() < Duration::from_secs(30) {
            m.poll();
            if m.snapshot().status_of(&note) == Some(GitFileStatus::Modified) && !m.scan_pending() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(m.snapshot().status_of(&note), Some(GitFileStatus::Modified));
        let (post_scan_marks, _) =
            m.diff_marks(&note, 1, edited.len(), false, past, || edited.into());
        assert_eq!(
            &*post_scan_marks,
            &[DiffMark {
                start: 1,
                end: 2,
                old_start: 1,
                old_end: 2,
                kind: DiffKind::Modified
            }]
        );

        std::fs::write(&note, orig).unwrap();
        m.on_save(&note);
        let t3 = Instant::now();
        while t3.elapsed() < Duration::from_secs(30) {
            m.poll();
            if m.snapshot().status_of(&note).is_none() && !m.scan_pending() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(m.snapshot().status_of(&note), None);
        let (reverted_marks, _) = m.diff_marks(&note, 2, orig.len(), false, past, || orig.into());
        assert!(reverted_marks.is_empty());

        let _ = m.diff_marks(&note, 3, edited.len(), true, past, || edited.into());
        let t4 = Instant::now();
        while t4.elapsed() < Duration::from_secs(30) {
            if m.poll() {
                let (marks, _) = m.diff_marks(&note, 3, edited.len(), true, past, || edited.into());
                if !marks.is_empty() {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        m.on_save(&note);
        let mut ack_changed = false;
        let t5 = Instant::now();
        while t5.elapsed() < Duration::from_secs(30) {
            if m.poll() {
                ack_changed = true;
            }
            if !m.scan_pending() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            ack_changed,
            "ScanAck must report changed=true when stale diff cache entry needs clearing"
        );
        let (cleared_marks, _) = m.diff_marks(&note, 3, orig.len(), false, past, || orig.into());
        assert!(cleared_marks.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_subdir_workspace_roots_and_loop_bound() {
        use std::os::unix::fs::symlink;
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();

        let loop_a = base.join("loop_a");
        let loop_b = base.join("loop_b");
        symlink("loop_b", &loop_a).unwrap();
        symlink("loop_a", &loop_b).unwrap();
        let _ = resolve_symlinks(&loop_a);

        let repo_a = base.join("repoA");
        let sub1 = repo_a.join("sub1");
        let sub2 = repo_a.join("sub2");
        let deep_notes = repo_a.join("deep/notes");
        let secret = sub1.join("secret");
        std::fs::create_dir_all(&secret).unwrap();
        std::fs::create_dir_all(&sub2).unwrap();
        std::fs::create_dir_all(&deep_notes).unwrap();

        let run_git = |args: &[&str]| {
            let out = Command::new("git")
                .current_dir(&repo_a)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        std::fs::write(repo_a.join(".gitignore"), "secret/\n").unwrap();
        std::fs::write(sub1.join("a.md"), "one\ntwo\n").unwrap();
        std::fs::write(sub2.join("b.md"), "alpha\nbeta\n").unwrap();
        std::fs::write(deep_notes.join("n.md"), "deep1\ndeep2\n").unwrap();
        run_git(&["add", "."]);
        run_git(&["commit", "-m", "init"]);

        let edited_a = "one\nTWO\n";
        let edited_n = "deep1\nDEEP2\n";
        std::fs::write(sub1.join("a.md"), edited_a).unwrap();
        std::fs::write(sub2.join("b.md"), "alpha\nBETA\n").unwrap();
        std::fs::write(deep_notes.join("n.md"), edited_n).unwrap();
        std::fs::write(secret.join("k.md"), "ignored").unwrap();

        let link_rel = base.join("link_rel");
        let link_chain = base.join("link_chain");
        symlink(Path::new("repoA/sub1"), &link_rel).unwrap();
        symlink(&link_rel, &link_chain).unwrap();

        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let outside_sub1 = outside.join("sub1");
        symlink(Path::new("../repoA/sub1"), &outside_sub1).unwrap();

        let outside2_deep = base.join("outside2/deep");
        std::fs::create_dir_all(&outside2_deep).unwrap();
        let outside2_notes = outside2_deep.join("notes");
        symlink(Path::new("../../repoA/deep/notes"), &outside2_notes).unwrap();

        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        let roots = vec![
            link_chain.clone(),
            outside_sub1.clone(),
            outside2_notes.clone(),
            sub2.clone(),
        ];
        m.on_workspace_roots(&roots);
        m.start(&mut cx);

        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) {
            m.poll();
            if m.snapshot().availability == GitAvailability::Ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let snap = m.snapshot();
        assert_eq!(snap.availability, GitAvailability::Ready);
        assert_eq!(
            snap.repos.len(),
            1,
            "all symlinked subdirs and sibling subdir must deduplicate to 1 RepoSnapshot"
        );
        assert_eq!(
            snap.status_of(&link_chain.join("a.md")),
            Some(GitFileStatus::Modified)
        );
        assert_eq!(snap.status_of(&link_chain), Some(GitFileStatus::Modified));
        assert_eq!(
            snap.status_of(&link_chain.join("secret/k.md")),
            Some(GitFileStatus::Ignored)
        );
        assert_eq!(
            snap.status_of(&outside_sub1.join("a.md")),
            Some(GitFileStatus::Modified)
        );
        assert_eq!(snap.status_of(&outside_sub1), Some(GitFileStatus::Modified));
        assert_eq!(
            snap.status_of(&outside_sub1.join("secret/k.md")),
            Some(GitFileStatus::Ignored)
        );
        assert_eq!(
            snap.status_of(&outside2_notes.join("n.md")),
            Some(GitFileStatus::Modified)
        );
        assert_eq!(
            snap.status_of(&outside2_notes),
            Some(GitFileStatus::Modified)
        );
        assert_eq!(
            snap.status_of(&sub2.join("b.md")),
            Some(GitFileStatus::Modified)
        );
        assert!(
            snap.active_repo(Some(&link_chain.join("a.md")), &roots)
                .is_some()
        );
        assert!(
            snap.active_repo(Some(&outside_sub1.join("a.md")), &roots)
                .is_some()
        );
        assert!(
            snap.active_repo(Some(&outside2_notes.join("n.md")), &roots)
                .is_some()
        );

        let past = Instant::now() - Duration::from_secs(1);
        for (path, edited) in [
            (link_chain.join("a.md"), edited_a),
            (outside_sub1.join("a.md"), edited_a),
            (outside2_notes.join("n.md"), edited_n),
        ] {
            let _ = m.diff_marks(&path, 1, edited.len(), false, past, || edited.into());
            let t1 = Instant::now();
            let mut got = Arc::from([]) as Arc<[DiffMark]>;
            while t1.elapsed() < Duration::from_secs(30) {
                if m.poll() {
                    let (marks, _) =
                        m.diff_marks(&path, 1, edited.len(), false, past, || edited.into());
                    if !marks.is_empty() {
                        got = marks;
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(
                &*got,
                &[DiffMark {
                    start: 1,
                    end: 2,
                    old_start: 1,
                    old_end: 2,
                    kind: DiffKind::Modified
                }],
                "diff_marks failed for {}",
                path.display()
            );
        }

        let link_to_repo = base.join("link_to_repo");
        symlink(Path::new("repoA"), &link_to_repo).unwrap();
        let mut m2 = GitModule::new();
        m2.on_workspace_roots(std::slice::from_ref(&link_to_repo));
        m2.start(&mut cx);
        let t2 = Instant::now();
        while t2.elapsed() < Duration::from_secs(30) {
            m2.poll();
            if m2.snapshot().availability == GitAvailability::Ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let snap2 = m2.snapshot();
        assert_eq!(snap2.availability, GitAvailability::Ready);
        assert_eq!(snap2.repos.len(), 1);
        assert_eq!(snap2.repos[0].repo_root, normalize_path(&link_to_repo));
        let a_via_repo_link = link_to_repo.join("sub1/a.md");
        assert_eq!(
            snap2.status_of(&a_via_repo_link),
            Some(GitFileStatus::Modified)
        );
        let _ = m2.diff_marks(&a_via_repo_link, 1, edited_a.len(), false, past, || {
            edited_a.into()
        });
        let t3 = Instant::now();
        let mut got2 = Arc::from([]) as Arc<[DiffMark]>;
        while t3.elapsed() < Duration::from_secs(30) {
            if m2.poll() {
                let (marks, _) =
                    m2.diff_marks(&a_via_repo_link, 1, edited_a.len(), false, past, || {
                        edited_a.into()
                    });
                if !marks.is_empty() {
                    got2 = marks;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            &*got2,
            &[DiffMark {
                start: 1,
                end: 2,
                old_start: 1,
                old_end: 2,
                kind: DiffKind::Modified
            }]
        );
    }

    #[cfg(unix)]
    #[test]
    fn hung_git_times_out_and_drop_does_not_block() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let fake = tmp.path().join("git");
        std::fs::write(&fake, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t0 = Instant::now();
        let err = output(Command::new("sh").arg(&fake)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(t0.elapsed() < Duration::from_secs(20));

        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(fake.to_string_lossy().into_owned()));
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);
        let t1 = Instant::now();
        while m.in_flight() == 0 && t1.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(m.in_flight() > 0, "scan should be running the fake git");
        let t2 = Instant::now();
        drop(m);
        assert!(
            t2.elapsed() < Duration::from_millis(1000),
            "drop must not wait for the 2 s git timeout"
        );
    }

    #[test]
    fn head_blob_over_max_diff_bytes_skips_diff() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let run_git = |args: &[&str]| {
            let out = Command::new("git")
                .current_dir(&repo)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);

        let big = repo.join("big.md");
        let big_content = "0123456789abcdef0123456789abcdef\n".repeat((MAX_DIFF_BYTES / 33) + 100);
        assert!(big_content.len() > MAX_DIFF_BYTES);
        std::fs::write(&big, &big_content).unwrap();
        run_git(&["add", "big.md"]);
        run_git(&["commit", "-m", "big"]);

        let small = "small\n";
        std::fs::write(&big, small).unwrap();

        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);

        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) {
            m.poll();
            if m.snapshot().availability == GitAvailability::Ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(m.snapshot().status_of(&big), Some(GitFileStatus::Modified));

        let past = Instant::now() - Duration::from_secs(1);
        let _ = m.diff_marks(&big, 1, small.len(), false, past, || small.into());
        let t1 = Instant::now();
        while t1.elapsed() < Duration::from_secs(30) {
            m.poll();
            if m.in_flight() == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let (marks, _) = m.diff_marks(&big, 1, small.len(), false, past, || small.into());
        assert!(
            marks.is_empty(),
            ">2 MiB HEAD blob must skip diff even when buffer is small"
        );
    }

    #[cfg(unix)]
    #[test]
    fn module_runs_ops_on_the_worker_one_long_op_at_a_time() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        let note = repo.join("n.md");
        std::fs::write(&note, "x\n").unwrap();
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(bin.clone()));
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);
        let wait = |m: &mut GitModule, f: &dyn Fn(&GitModule) -> bool| {
            let t0 = Instant::now();
            while !f(m) && t0.elapsed() < Duration::from_secs(10) {
                m.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(f(m), "timeout");
        };
        wait(&mut m, &|m| {
            m.snapshot().availability == GitAvailability::Ready
        });

        m.on_command("git.commit", &repo, "   ", &mut cx);
        assert_eq!(
            m.last_outcome().unwrap().result,
            Err("Enter a commit message first".into())
        );
        assert!(
            m.busy(&repo).is_none() && m.in_flight() == 0,
            "nothing was sent"
        );

        m.on_command("git.stage", &note, "", &mut cx);
        wait(&mut m, &|m| {
            m.snapshot().repos[0]
                .changes
                .first()
                .is_some_and(super::model::ChangeEntry::staged)
        });
        m.on_command("git.commit", &repo, "first", &mut cx);
        assert_eq!(m.busy(&repo), Some("Commit"));
        for k in ["git.push", "git.stage", "git.stage_all"] {
            m.on_command(k, &note, "", &mut cx);
            assert_eq!(
                m.last_outcome().unwrap().result,
                Err("Wait for the running Commit to finish".into()),
                "{k} on a repo with a commit running"
            );
        }
        wait(&mut m, &|m| m.busy(&repo).is_none());
        let o = m.last_outcome().unwrap().clone();
        assert_eq!((o.op, o.result.is_ok()), ("Commit", true));
        wait(&mut m, &|m| {
            m.snapshot().repos[0].changes.is_empty() && m.in_flight() == 0
        });
        assert!(!m.unreported.is_empty());
        m.on_command("git.discard", &note, "", &mut cx);
        assert_eq!(
            m.last_outcome().unwrap().result,
            Err("That file has no changes to discard".into())
        );

        m.on_command("git.push", &repo, "", &mut cx);
        wait(&mut m, &|m| m.busy(&repo).is_none());
        assert!(
            m.last_outcome()
                .unwrap()
                .result
                .as_ref()
                .is_err_and(|e| e.starts_with("fatal:"))
        );

        m.on_command("git.push", Path::new(""), "", &mut cx);
        assert_eq!(
            m.last_outcome().unwrap().result,
            Err("Open a note inside a repository first".into())
        );
        m.on_command("git.stage", &tmp.path().join("elsewhere/x.md"), "", &mut cx);
        assert_eq!(
            m.last_outcome().unwrap().result,
            Err("This folder is not in a Git repository".into())
        );
        assert_eq!(m.in_flight(), 0);

        g(
            &bin,
            &repo,
            &[
                "remote",
                "add",
                "origin",
                "https://user:secret@example.com/x.git",
            ],
        );
        m.on_command("git.remote", &repo, "", &mut cx);
        wait(&mut m, &|m| m.remote_of(&repo).is_some());
        assert_eq!(m.remote_of(&repo), Some("https://example.com/x.git"));
    }

    #[cfg(unix)]
    #[test]
    fn module_offers_stash_and_switch_after_a_dirty_refusal_and_unstages_renames_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("a.md"), "main\n").unwrap();
        commit_all(&bin, &repo, "main");
        g(&bin, &repo, &["switch", "-qc", "feat"]);
        std::fs::write(repo.join("a.md"), "feat\n").unwrap();
        commit_all(&bin, &repo, "feat");
        g(&bin, &repo, &["switch", "-q", "main"]);
        std::fs::write(repo.join("a.md"), "dirty\n").unwrap();
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(bin.clone()));
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);
        wait_for(&mut m, &|m| {
            m.snapshot().availability == GitAvailability::Ready
        });

        m.on_command("git.switch", &repo, "feat", &mut cx);
        wait_for(&mut m, &|m| m.stash_offer.is_some());
        let Some((text, AppCommand::Module { id, path, arg })) = m.stash_offer.clone() else {
            panic!("no offer")
        };
        assert!(text.contains("feat"), "{text}");
        assert_eq!(
            (id, path.as_path(), arg.as_str()),
            ("git.stash_switch", repo.as_path(), "0\0feat")
        );
        m.on_command(id, &path, &arg, &mut cx);
        wait_for(&mut m, &|m| {
            m.last_outcome().is_some_and(|o| o.op == "Stash and switch")
        });
        assert_eq!(
            m.last_outcome().unwrap().result,
            Ok("Stashed your changes and switched to feat".into())
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("a.md")).unwrap(),
            "feat\n"
        );

        m.on_command("git.switch", &repo, "main", &mut cx);
        wait_for(&mut m, &|m| {
            m.last_outcome().is_some_and(|o| o.op == "Switch branch")
        });
        assert!(m.last_outcome().unwrap().result.is_ok());
        assert!(m.stash_offer.is_none(), "only a dirty refusal offers it");

        g(&bin, &repo, &["mv", "a.md", "b.md"]);
        m.on_save(&repo.join("b.md"));
        wait_for(&mut m, &|m| {
            m.snapshot().repos[0].changes.iter().any(|c| c.x == b'R')
        });
        m.on_command("git.unstage", &repo.join("b.md"), "", &mut cx);
        wait_for(&mut m, &|m| {
            let c = &m.snapshot().repos[0].changes;
            c.len() == 2 && c.iter().all(|c| !c.staged())
        });
    }

    #[cfg(unix)]
    #[test]
    fn background_git_never_writes_the_repository_and_names_an_old_git() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let Some(real) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&real, &repo, true);
        std::fs::write(repo.join("a.md"), "one\n").unwrap();
        std::fs::write(repo.join("b.md"), "two\n").unwrap();
        commit_all(&real, &repo, "base");
        std::fs::write(repo.join("b.md"), "changed\n").unwrap();
        std::fs::write(repo.join("new.md"), "new\n").unwrap();
        let a = std::fs::File::options()
            .write(true)
            .open(repo.join("a.md"))
            .unwrap();
        a.set_modified(std::time::SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        drop(a);
        let index = || std::fs::read(repo.join(".git").join("index")).unwrap();
        let before = index();
        let log = tmp.path().join("calls.log");
        let fake = tmp.path().join("git-logged");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nprintf '%s|%s\\n' \"${{GIT_OPTIONAL_LOCKS-unset}}\" \"$*\" >> '{}'\n\
                 if [ \"$1\" = --version ]; then echo 'git version 2.20.1.windows.1'; exit 0; fi\n\
                 exec '{real}' \"$@\"\n",
                log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        for _ in 0..100 {
            match Command::new(&fake).arg("--version").output() {
                Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => break,
            }
        }
        let _ = std::fs::remove_file(&log);
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(fake.to_string_lossy().into_owned()));
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);
        wait_for(&mut m, &|m| {
            m.snapshot().availability == GitAvailability::Ready
        });
        assert_eq!(m.snapshot().old_git.as_deref(), Some("2.20"));
        m.on_save(&repo.join("b.md"));
        m.on_focus_gained();
        let text = "changed\nmore\n";
        let _ = m.diff_marks(
            &repo.join("b.md"),
            1,
            text.len(),
            false,
            Instant::now() - Duration::from_secs(5),
            || text.to_string(),
        );
        wait_for(&mut m, &|m| !m.scanning() && m.in_flight() == 0);
        m.on_command("git.branches", &repo, "", &mut cx);
        m.on_command("git.stashes", &repo, "", &mut cx);
        wait_for(&mut m, &|m| {
            m.branches(&repo).is_some() && m.stash_list(&repo).is_some()
        });
        drop(m);
        assert!(index() == before, "the index was rewritten");
        let calls = std::fs::read_to_string(&log).unwrap();
        let calls: Vec<&str> = calls.lines().collect();
        assert_eq!(
            calls.iter().filter(|c| c.ends_with("|--version")).count(),
            1,
            "the version is asked once: {calls:#?}"
        );
        let runs: Vec<&&str> = calls
            .iter()
            .filter(|c| !c.ends_with("|--version"))
            .collect();
        assert!(runs.len() >= 4, "{calls:#?}");
        for c in runs {
            assert!(c.starts_with("0|"), "GIT_OPTIONAL_LOCKS=0: {c}");
            for flag in [
                "--no-optional-locks",
                "-c gc.auto=0",
                "-c maintenance.auto=false",
            ] {
                assert!(c.contains(flag), "{flag} missing: {c}");
            }
            let mut words = c
                .split(' ')
                .skip_while(|w| *w != "maintenance.auto=false")
                .skip(1);
            let mut sub = Vec::new();
            while let Some(w) = words.next() {
                match w {
                    "-c" => drop(words.next()),
                    w if w.starts_with('-') => {}
                    w => {
                        sub.push(w);
                        sub.extend(words.next());
                        break;
                    }
                }
            }
            let read_only = match sub[..] {
                ["stash", next] => next == "list",
                [first, ..] => matches!(
                    first,
                    "status"
                        | "rev-parse"
                        | "show"
                        | "diff"
                        | "log"
                        | "config"
                        | "for-each-ref"
                        | "branch"
                        | "remote"
                        | "ls-files"
                        | "cat-file"
                        | "rev-list"
                ),
                [] => false,
            };
            assert!(read_only, "a background call may write: {c}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn module_initialises_only_workspace_folders_and_the_snapshot_follows() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        new_repo(&bin, &b, true);
        std::fs::create_dir_all(&a).unwrap();
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(bin));
        m.on_workspace_roots(&[a.clone(), b.clone()]);
        m.start(&mut cx);
        wait_for(&mut m, &|m| {
            m.snapshot().availability == GitAvailability::Ready
        });
        m.on_command("git.init", &b, "", &mut cx);
        assert_eq!(
            m.last_outcome().unwrap().result,
            Err("This folder is already in a Git repository".into())
        );
        m.on_command("git.init", &tmp.path().join("elsewhere"), "", &mut cx);
        assert_eq!(
            m.last_outcome().unwrap().result,
            Err("Open a note in the folder first".into())
        );
        m.on_command("git.init", &a, "", &mut cx);
        assert_eq!(m.busy(&a), Some("Init"));
        wait_for(&mut m, &|m| {
            m.snapshot().repos.len() == 2 && m.busy(&a).is_none()
        });
        assert!(m.last_outcome().unwrap().result.is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn module_finds_nested_repos_after_start_honours_excludes_and_looks_again_on_focus() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let root = tmp.path().join("ws");
        for sub in ["one", "skipme/two"] {
            new_repo(&bin, &root.join(sub), true);
        }
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(bin.clone()));
        m.set_excludes(&["skipme".to_string()]);
        m.on_workspace_roots(std::slice::from_ref(&root));
        m.start(&mut cx);
        wait_for(&mut m, &|m| m.snapshot().repos.len() == 1);
        assert_eq!(m.snapshot().repos[0].repo_root, root.join("one"));
        new_repo(&bin, &root.join("three"), true);
        m.on_focus_gained();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            m.snapshot().repos.len(),
            1,
            "a focus gain within 30 s does not search again"
        );
        m.last_walk = Instant::now()
            .checked_sub(Duration::from_secs(31))
            .unwrap_or_else(Instant::now);
        m.on_focus_gained();
        wait_for(&mut m, &|m| m.snapshot().repos.len() == 2);
        m.set_excludes(&[]);
        wait_for(&mut m, &|m| m.snapshot().repos.len() == 3);
    }

    #[cfg(unix)]
    #[test]
    fn module_repo_folders_filter_the_scan_and_identity_reaches_commits() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let root = tmp.path().join("ws");
        for sub in ["one", "two", "vendor/three"] {
            new_repo(&bin, &root.join(sub), false);
        }
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(bin.clone()));
        m.set_repo_folders(&[], &["vendor".to_string()]);
        m.set_identity("Ann", "ann@example.com");
        m.on_workspace_roots(std::slice::from_ref(&root));
        m.start(&mut cx);
        wait_for(&mut m, &|m| m.snapshot().repos.len() == 2);
        m.set_repo_folders(&["two".to_string()], &[]);
        wait_for(&mut m, &|m| {
            m.snapshot().repos.len() == 1 && m.snapshot().repos[0].repo_root == root.join("two")
        });
        let two = root.join("two");
        std::fs::write(two.join("a.md"), "a\n").unwrap();
        m.on_command("git.stage_all", &two, "", &mut cx);
        m.on_command("git.commit", &two, "first", &mut cx);
        wait_for(&mut m, &|m| {
            m.last_outcome().is_some_and(|o| o.op == "Commit")
        });
        assert!(
            m.last_outcome().unwrap().result.is_ok(),
            "{:?}",
            m.last_outcome()
        );
        assert_eq!(
            g(&bin, &two, &["log", "-1", "--format=%an <%ae>"]).trim(),
            "Ann <ann@example.com>"
        );
        m.set_repo_folders(&[], &[]);
        wait_for(&mut m, &|m| m.snapshot().repos.len() == 3);
    }

    #[cfg(unix)]
    #[test]
    fn a_workspace_switch_scans_the_new_roots_with_their_own_folders_only() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        new_repo(&bin, &old.join("r"), false);
        for sub in ["keep", "vendor/skip"] {
            new_repo(&bin, &new.join(sub), false);
        }
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(bin));
        m.on_workspace_roots(std::slice::from_ref(&old));
        m.start(&mut cx);
        wait_for(&mut m, &|m| m.snapshot().repos.len() == 1);
        m.stage_repo_folders(&[], &["vendor".to_string()]);
        m.on_workspace_roots(std::slice::from_ref(&new));
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(3) {
            m.poll();
            assert!(
                m.snapshot()
                    .repos
                    .iter()
                    .all(|r| !r.repo_root.starts_with(new.join("vendor"))),
                "an excluded repo of the new workspace showed up"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let roots: Vec<_> = m
            .snapshot()
            .repos
            .iter()
            .map(|r| r.repo_root.clone())
            .collect();
        assert_eq!(roots, [new.join("keep")]);
    }

    #[test]
    fn the_diff_cache_keeps_the_newest_entries_only() {
        let mut m = GitModule::new();
        let (tx, rx) = unbounded();
        m.rx = Some(rx);
        let mark = DiffMark {
            start: 0,
            end: 1,
            old_start: 0,
            old_end: 1,
            kind: DiffKind::Modified,
        };
        for i in 0..40 {
            tx.send(WorkerMsg::DiffDone {
                path: PathBuf::from(format!("/n{i}.md")),
                version: 1,
                head_oid: None,
                marks: Arc::from([mark]),
                old: "x".into(),
            })
            .unwrap();
        }
        m.poll();
        let ds = m.diff_state.lock();
        assert_eq!(ds.cache.len(), MAX_CACHED_DIFFS);
        assert!(
            !ds.cache.contains_key(Path::new("/n0.md"))
                && ds.cache.contains_key(Path::new("/n39.md"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn module_stages_a_hunk_on_the_worker_and_reports_a_stale_one() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("r");
        new_repo(&bin, &repo, true);
        let base: String = (1..=20).map(|i| format!("l{i}\n")).collect();
        std::fs::write(repo.join("n.md"), &base).unwrap();
        g(&bin, &repo, &["add", "."]);
        g(&bin, &repo, &["commit", "-qm", "base"]);
        let text = base.replace("l2\n", "two\n");
        std::fs::write(repo.join("n.md"), &text).unwrap();
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(bin));
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);
        wait_for(&mut m, &|m| m.snapshot().repos.len() == 1);
        let note = repo.join("n.md");
        let mark = diff_lines(&base, &text)[0];
        m.hunk_op(&note, mark, text.clone(), true);
        wait_for(&mut m, &|m| {
            m.last_outcome().is_some_and(|o| o.op == "Stage hunk")
        });
        assert_eq!(
            m.last_outcome().unwrap().result,
            Ok("Staged hunk in n.md".into())
        );
        wait_for(&mut m, &|m| {
            m.snapshot().repos[0]
                .changes
                .iter()
                .any(super::model::ChangeEntry::staged)
        });
        m.hunk_op(&note, mark, text.replace("l3\n", "three\n"), false);
        wait_for(&mut m, &|m| {
            m.last_outcome().is_some_and(|o| o.op == "Unstage hunk")
        });
        assert_eq!(
            m.last_outcome().unwrap().result,
            Err(crate::git_hunks::STALE.into())
        );
        m.hunk_op(&tmp.path().join("elsewhere.md"), mark, text, true);
        assert_eq!(
            m.last_outcome().unwrap().result,
            Err("This note is not in a Git repository".into())
        );
    }

    #[cfg(unix)]
    #[test]
    fn module_lists_branches_and_remotes_for_the_dialogs() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("n.md"), "x\n").unwrap();
        commit_all(&bin, &repo, "one");
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(bin));
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);
        wait_for(&mut m, &|m| {
            m.snapshot().availability == GitAvailability::Ready
        });
        assert_eq!(m.take_dialog(), None);
        m.on_command("git.branches", &repo, "", &mut cx);
        assert_eq!(m.take_dialog(), Some(GitDialog::Branches(repo.clone())));
        wait_for(&mut m, &|m| m.branches(&repo).is_some());
        m.on_command("git.branch_new", &repo, "topic", &mut cx);
        wait_for(
            &mut m,
            &|m| matches!(m.branches(&repo), Some(Ok(l)) if l.iter().any(|b| b.name == "topic" && b.current)),
        );
        assert_eq!(m.last_outcome().unwrap().op, "New branch");
        m.on_command("git.remotes", &repo, "", &mut cx);
        assert_eq!(m.take_dialog(), Some(GitDialog::Remotes(repo.clone())));
        m.on_command(
            "git.remote_add",
            &repo,
            "origin\0https://example.com/x.git",
            &mut cx,
        );
        wait_for(
            &mut m,
            &|m| matches!(m.remote_list(&repo), Some(Ok(l)) if l.len() == 1),
        );
        m.on_command("git.fetch", &repo, "origin", &mut cx);
        assert_eq!(m.busy(&repo), Some("Fetch"), "fetch is a long op");
        wait_for(&mut m, &|m| m.busy(&repo).is_none());
        assert!(
            m.last_outcome().unwrap().result.is_err(),
            "no network in the test, git's line comes back"
        );
    }

    #[cfg(unix)]
    #[test]
    fn module_serves_stash_head_message_history_and_old_versions_through_commands() {
        let tmp = tempfile::tempdir().unwrap();
        let Some((bin, repo)) = stash_repo(tmp.path()) else {
            return;
        };
        std::fs::write(repo.join("a.md"), "base\n").unwrap();
        g(&bin, &repo, &["checkout", "--", "a.md"]);
        std::fs::write(repo.join("a.md"), "v2\n").unwrap();
        commit_all(&bin, &repo, "second\n\nbody line");
        std::fs::write(repo.join("a.md"), "dirty\n").unwrap();
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.set_git_bin_override(Some(bin));
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);
        wait_for(&mut m, &|m| {
            m.snapshot().availability == GitAvailability::Ready
        });
        let root = repo.clone();

        m.on_command("git.stashes", &root, "", &mut cx);
        assert_eq!(m.take_dialog(), Some(GitDialog::Stashes(repo.clone())));
        wait_for(
            &mut m,
            &|m| matches!(m.stash_list(&repo), Some(Ok(l)) if l.is_empty()),
        );
        m.on_command("git.stash_save", &root, "\0from the panel", &mut cx);
        wait_for(
            &mut m,
            &|m| matches!(m.stash_list(&repo), Some(Ok(l)) if l.len() == 1 && l[0].message.ends_with("from the panel")),
        );
        m.on_command("git.stash_drop", &root, "x\0y", &mut cx);
        assert!(m.last_outcome().unwrap().result.is_err());
        let Some(Ok(l)) = m.stash_list(&repo) else {
            panic!()
        };
        m.on_command("git.stash_pop", &root, &format!("0\0{}", l[0].oid), &mut cx);
        wait_for(
            &mut m,
            &|m| matches!(m.stash_list(&repo), Some(Ok(l)) if l.is_empty()),
        );
        assert_eq!(m.last_outcome().unwrap().op, "Pop stash");

        m.on_command("git.head_message", &root, "", &mut cx);
        wait_for(&mut m, &|m| m.head_message.is_some());
        assert_eq!(
            m.take_head_message(&repo),
            Some(Ok("second\n\nbody line".into()))
        );
        assert_eq!(m.take_head_message(&repo), None);

        let note = repo.join("a.md");
        m.on_command("git.history", &note, "", &mut cx);
        assert_eq!(m.take_dialog(), Some(GitDialog::History(note.clone())));
        assert!(
            m.file_history(&note).is_none(),
            "loading until the worker answers"
        );
        wait_for(&mut m, &|m| m.file_history(&note).is_some());
        let Some(Ok(h)) = m.file_history(&note) else {
            panic!()
        };
        assert_eq!(
            h.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
            ["second", "base"]
        );
        m.on_command("git.show", &note, &h[1].hash, &mut cx);
        wait_for(&mut m, &|m| m.version_text(&note, &h[1].hash).is_some());
        assert_eq!(m.version_text(&note, &h[1].hash), Some(Ok("base\n".into())));
        assert!(m.version_text(&note, &h[0].hash).is_none());
        assert_eq!(
            std::fs::read_to_string(&note).unwrap(),
            "dirty\n",
            "the working file is untouched"
        );
        m.on_command("git.history", &repo.join("elsewhere/none.md"), "", &mut cx);
        assert_eq!(
            m.take_dialog(),
            Some(GitDialog::History(repo.join("elsewhere/none.md")))
        );
    }

    #[test]
    fn a_renamed_note_keeps_its_change_marks_and_hunk_staging() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let run_git = |args: &[&str]| {
            let out = Command::new("git")
                .current_dir(&repo)
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        run_git(&["config", "core.autocrlf", "false"]);
        let orig: String = (1..=9).map(|i| format!("line {i}\n")).collect();
        let edited = orig.replace("line 2\n", "line two\n");
        std::fs::write(repo.join("old.md"), &orig).unwrap();
        run_git(&["add", "old.md"]);
        run_git(&["commit", "--no-gpg-sign", "-m", "init"]);
        run_git(&["mv", "old.md", "new.md"]);
        let note = repo.join("new.md");
        std::fs::write(&note, &edited).unwrap();

        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut m = GitModule::new();
        m.on_workspace_roots(std::slice::from_ref(&repo));
        m.start(&mut cx);
        let wait = |m: &mut GitModule, f: &dyn Fn(&GitModule) -> bool| {
            let t0 = Instant::now();
            while !f(m) && t0.elapsed() < Duration::from_secs(30) {
                m.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        wait(&mut m, &|m| {
            m.snapshot().availability == GitAvailability::Ready
        });
        let past = Instant::now() - Duration::from_secs(1);
        let _ = m.diff_marks(&note, 1, edited.len(), false, past, || edited.clone());
        wait(&mut m, &|m| m.pending_diffs.load(Ordering::Acquire) == 0);
        m.poll();
        let (marks, _) = m.diff_marks(&note, 1, edited.len(), false, past, || edited.clone());
        assert_eq!(marks.len(), 1, "{marks:?}");

        for (stage, want) in [(true, edited.as_str()), (false, orig.as_str())] {
            m.hunk_op(&note, marks[0], edited.clone(), stage);
            wait(&mut m, &|m| m.pending_ops.load(Ordering::Acquire) == 0);
            m.poll();
            let outcome = m.last_outcome().expect("ran").result.clone();
            assert!(outcome.is_ok(), "stage {stage}: {outcome:?}");
            assert_eq!(run_git(&["show", ":new.md"]), want, "stage {stage}");
        }
    }

    #[test]
    fn a_discard_without_a_backup_offers_no_undo() {
        let (_d, mut state) = crate::test_support::state_with(&[]);
        let kept = discard_backup_folder().join("0f").join("001").join("files");
        for (text, undo) in [
            (
                format!("Discarded a.md. Backup: {}", kept.join("a.md").display()),
                true,
            ),
            ("Discarded gone.md".to_string(), false),
        ] {
            state.notice = None;
            let g = GitModule::of_mut(&mut state).expect("git on");
            g.record(PathBuf::from("r"), "Discard", Ok(text));
            report(&mut state);
            let offered = state.notice.as_ref().is_some_and(|n| n.action.is_some());
            assert_eq!(offered, undo);
        }
    }
}
