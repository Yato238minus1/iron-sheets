use super::diff::compute_diff_for_file;
use super::discovery::{add_repos_in_untracked, find_nested_repos, posix_rel_to_path, scan_roots};
use super::lists::{
    head_message, list_branches, list_history, list_remotes, list_stashes, remote_display,
    show_version,
};
use super::model::{
    Branch, Commit, DiffMark, GitAvailability, GitOp, GitSnapshot, RemoteInfo, RepoSnapshot, Stash,
};
use super::ops::run_op;
use crate::platform::Waker;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use iron_sheets_core::glob::ExcludeSet;
use rustc_hash::FxHashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

const STATUS_DEBOUNCE: Duration = Duration::from_millis(120);
const STATUS_MAX_LATENCY: Duration = Duration::from_millis(500);
const GIT_META_POLL: Duration = Duration::from_millis(400);

pub(super) enum WorkerCmd {
    SetRoots {
        roots: Vec<PathBuf>,
        scan_gen: u64,
    },
    Refresh {
        force_rediscover: bool,
        scan_gen: u64,
        paths: Option<Vec<PathBuf>>,
    },
    SetGitBin {
        bin: Option<String>,
        scan_gen: u64,
    },
    SetExcludes {
        excludes: ExcludeSet,
        scan_gen: u64,
    },
    Rewalk,
    ComputeDiff {
        repo_root: PathBuf,
        path: PathBuf,
        rel_posix: String,
        version: u64,
        head_oid: Option<String>,
        is_added: bool,
        text: String,
    },
    Op {
        repo_root: PathBuf,
        op: GitOp,
    },
    Remote {
        repo_root: PathBuf,
    },
    Branches {
        repo_root: PathBuf,
    },
    RemoteList {
        repo_root: PathBuf,
    },
    Stashes {
        repo_root: PathBuf,
    },
    History {
        repo_root: PathBuf,
        path: PathBuf,
        rel: String,
    },
    Show {
        repo_root: PathBuf,
        path: PathBuf,
        hash: String,
        rel: String,
    },
    HeadMessage {
        repo_root: PathBuf,
    },
}

pub(super) enum WorkerMsg {
    Snapshot {
        snap: GitSnapshot,
        scan_gen: u64,
    },
    ScanAck(u64),
    DiffDone {
        path: PathBuf,
        version: u64,
        head_oid: Option<String>,
        marks: Arc<[DiffMark]>,
        old: Arc<str>,
    },
    OpDone {
        repo_root: PathBuf,
        op: &'static str,
        result: Result<String, String>,
        switch_to: Option<String>,
    },
    Remote {
        repo_root: PathBuf,
        url: Option<String>,
    },
    Branches {
        repo_root: PathBuf,
        list: Result<Vec<Branch>, String>,
    },
    RemoteList {
        repo_root: PathBuf,
        list: Result<Vec<RemoteInfo>, String>,
    },
    Stashes {
        repo_root: PathBuf,
        list: Result<Vec<Stash>, String>,
    },
    History {
        path: PathBuf,
        list: Result<Vec<Commit>, String>,
    },
    Show {
        path: PathBuf,
        hash: String,
        text: Result<String, String>,
    },
    HeadMessage {
        repo_root: PathBuf,
        text: Result<String, String>,
    },
}

struct DecOnDrop(Arc<AtomicUsize>);
impl Drop for DecOnDrop {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, PartialEq, Eq)]
struct MetaSig {
    path: PathBuf,
    sig: Option<(Option<SystemTime>, u64)>,
}

fn stat_sig(path: &Path) -> Option<(Option<SystemTime>, u64)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok(), m.len()))
}

fn collect_repo_meta_sigs(repo: &RepoSnapshot) -> Vec<MetaSig> {
    let mut paths = vec![
        repo.git_dir.join("HEAD"),
        repo.git_dir.join("index"),
        repo.common_dir.join("packed-refs"),
        repo.repo_root.join(".gitignore"),
    ];
    if let Ok(head) = std::fs::read_to_string(repo.git_dir.join("HEAD")) {
        if let Some(ref_rel) = head.trim().strip_prefix("ref: ") {
            let ref_path = posix_rel_to_path(&repo.common_dir, ref_rel.trim());
            paths.push(ref_path);
        }
    }
    paths
        .into_iter()
        .map(|path| MetaSig {
            sig: stat_sig(&path),
            path,
        })
        .collect()
}

fn collect_all_meta_sigs(repos: &[RepoSnapshot]) -> Vec<Vec<MetaSig>> {
    repos.iter().map(collect_repo_meta_sigs).collect()
}

fn meta_changed(repos: &[RepoSnapshot], prev: &mut Vec<Vec<MetaSig>>) -> bool {
    if repos.len() != prev.len() {
        *prev = collect_all_meta_sigs(repos);
        return true;
    }
    for (repo, old_list) in repos.iter().zip(prev.iter()) {
        for old in old_list {
            if stat_sig(&old.path) != old.sig {
                *prev = collect_all_meta_sigs(repos);
                return true;
            }
        }
        let cur = collect_repo_meta_sigs(repo);
        if &cur != old_list {
            *prev = collect_all_meta_sigs(repos);
            return true;
        }
    }
    false
}

struct Worker {
    cmd_rx: Receiver<WorkerCmd>,
    msg_tx: Sender<WorkerMsg>,
    waker: Arc<dyn Waker>,
    scanning_flag: Arc<AtomicBool>,
    pending_diffs: Arc<AtomicUsize>,
    pending_ops: Arc<AtomicUsize>,
    roots: Vec<PathBuf>,
    excludes: ExcludeSet,
    nested: Option<Vec<PathBuf>>,
    git_bin: String,
    old_git: Option<Option<String>>,
    last_snap: GitSnapshot,
    meta_sigs: Vec<Vec<MetaSig>>,
    unavailable_latched: bool,
    dirty_first: Option<Instant>,
    dirty_last: Option<Instant>,
    pending_immediate: bool,
    latest_gen: u64,
    sent_gen: u64,
    full: bool,
    touched: Vec<PathBuf>,
    from_debounce: bool,
}

enum Wait {
    Cmd(WorkerCmd),
    TimedOut,
    Closed,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn worker_loop(
    cmd_rx: Receiver<WorkerCmd>,
    msg_tx: Sender<WorkerMsg>,
    waker: Arc<dyn Waker>,
    scanning_flag: Arc<AtomicBool>,
    pending_diffs: Arc<AtomicUsize>,
    pending_ops: Arc<AtomicUsize>,
    initial_roots: Vec<PathBuf>,
    initial_excludes: ExcludeSet,
    initial_bin: Option<String>,
    initial_gen: u64,
) {
    let mut w = Worker {
        cmd_rx,
        msg_tx,
        waker,
        scanning_flag,
        pending_diffs,
        pending_ops,
        pending_immediate: !initial_roots.is_empty(),
        roots: initial_roots,
        excludes: initial_excludes,
        nested: None,
        git_bin: initial_bin.unwrap_or_else(|| "git".into()),
        old_git: None,
        last_snap: GitSnapshot::default(),
        meta_sigs: Vec::new(),
        unavailable_latched: false,
        dirty_first: None,
        dirty_last: None,
        latest_gen: initial_gen,
        sent_gen: 0,
        full: true,
        touched: Vec::new(),
        from_debounce: false,
    };
    loop {
        if w.pending_immediate {
            w.scan();
        }
        let first_cmd = match w.wait() {
            Wait::Cmd(c) => c,
            Wait::TimedOut => continue,
            Wait::Closed => return,
        };
        let mut batch = vec![first_cmd];
        while let Ok(more) = w.cmd_rx.try_recv() {
            batch.push(more);
        }
        for c in batch {
            w.handle(c);
        }
    }
}

impl Worker {
    fn send(&self, msg: WorkerMsg) {
        let _ = self.msg_tx.send(msg);
        self.waker.wake();
    }

    fn scan(&mut self) {
        self.pending_immediate = false;
        let touched_repos: Option<FxHashSet<PathBuf>> =
            (self.from_debounce && !self.full && !self.touched.is_empty())
                .then(|| {
                    self.touched
                        .iter()
                        .map(|p| self.last_snap.repo_for_path(p).map(|r| r.repo_root.clone()))
                        .collect::<Option<_>>()
                })
                .flatten();
        (self.from_debounce, self.full) = (false, false);
        self.touched.clear();
        self.dirty_first = None;
        self.dirty_last = None;
        let gen_for_scan = self.latest_gen;
        self.scanning_flag.store(true, Ordering::Release);
        let walk = self.nested.is_none() && !self.unavailable_latched;
        if walk {
            self.nested = Some(find_nested_repos(&self.roots, &self.excludes));
        }
        let reuse = touched_repos.as_ref().map(|t| (&self.last_snap, t));
        let mut snap = scan_roots(
            &self.git_bin,
            &self.roots,
            self.nested.as_deref().unwrap_or_default(),
            reuse,
            &mut self.unavailable_latched,
        );
        if let (true, Some(nested)) = (walk, self.nested.as_mut()) {
            snap = add_repos_in_untracked(
                &self.git_bin,
                &self.roots,
                &self.excludes,
                nested,
                snap,
                &mut self.unavailable_latched,
            );
        }
        snap.old_git = self
            .old_git
            .get_or_insert_with(|| super::process::old_git(&self.git_bin))
            .clone();
        self.scanning_flag.store(false, Ordering::Release);
        self.meta_sigs = collect_all_meta_sigs(&snap.repos);
        if snap != self.last_snap {
            self.last_snap = snap.clone();
            self.sent_gen = gen_for_scan;
            self.send(WorkerMsg::Snapshot {
                snap,
                scan_gen: gen_for_scan,
            });
        } else if gen_for_scan > self.sent_gen {
            self.sent_gen = gen_for_scan;
            self.send(WorkerMsg::ScanAck(gen_for_scan));
        }
    }

    fn wait(&mut self) -> Wait {
        if let (Some(first), Some(last)) = (self.dirty_first, self.dirty_last) {
            let now = Instant::now();
            let deb = STATUS_DEBOUNCE.saturating_sub(now.saturating_duration_since(last));
            let max_rem = STATUS_MAX_LATENCY.saturating_sub(now.saturating_duration_since(first));
            return match self.cmd_rx.recv_timeout(deb.min(max_rem)) {
                Ok(c) => Wait::Cmd(c),
                Err(RecvTimeoutError::Timeout) => {
                    (self.pending_immediate, self.from_debounce) = (true, true);
                    Wait::TimedOut
                }
                Err(RecvTimeoutError::Disconnected) => Wait::Closed,
            };
        }
        if self.last_snap.availability == GitAvailability::Ready && !self.last_snap.repos.is_empty()
        {
            return match self.cmd_rx.recv_timeout(GIT_META_POLL) {
                Ok(c) => Wait::Cmd(c),
                Err(RecvTimeoutError::Timeout) => {
                    if !self.unavailable_latched
                        && meta_changed(&self.last_snap.repos, &mut self.meta_sigs)
                    {
                        self.pending_immediate = true;
                    }
                    Wait::TimedOut
                }
                Err(RecvTimeoutError::Disconnected) => Wait::Closed,
            };
        }
        match self.cmd_rx.recv() {
            Ok(c) => Wait::Cmd(c),
            Err(_) => Wait::Closed,
        }
    }

    fn handle(&mut self, cmd: WorkerCmd) {
        match cmd {
            WorkerCmd::SetRoots { roots, scan_gen } => {
                self.latest_gen = self.latest_gen.max(scan_gen);
                self.roots = roots;
                self.nested = None;
                self.unavailable_latched = false;
                self.pending_immediate = true;
            }
            WorkerCmd::SetExcludes { excludes, scan_gen } => {
                self.latest_gen = self.latest_gen.max(scan_gen);
                self.excludes = excludes;
                self.nested = None;
                self.pending_immediate = true;
            }
            WorkerCmd::Rewalk => self.nested = None,
            WorkerCmd::SetGitBin { bin, scan_gen } => {
                self.latest_gen = self.latest_gen.max(scan_gen);
                self.git_bin = bin.unwrap_or_else(|| "git".into());
                self.old_git = None;
                self.unavailable_latched = false;
                self.pending_immediate = true;
            }
            WorkerCmd::Refresh {
                force_rediscover,
                scan_gen,
                paths,
            } => self.refresh(force_rediscover, scan_gen, paths),
            WorkerCmd::Remote { repo_root } => {
                let url = remote_display(&self.git_bin, &repo_root);
                self.send(WorkerMsg::Remote { repo_root, url });
            }
            WorkerCmd::Branches { repo_root } => {
                let list = list_branches(&self.git_bin, &repo_root);
                self.send(WorkerMsg::Branches { repo_root, list });
            }
            WorkerCmd::RemoteList { repo_root } => {
                let list = list_remotes(&self.git_bin, &repo_root);
                self.send(WorkerMsg::RemoteList { repo_root, list });
            }
            WorkerCmd::Stashes { repo_root } => {
                let list = list_stashes(&self.git_bin, &repo_root);
                self.send(WorkerMsg::Stashes { repo_root, list });
            }
            WorkerCmd::HeadMessage { repo_root } => {
                let text = head_message(&self.git_bin, &repo_root);
                self.send(WorkerMsg::HeadMessage { repo_root, text });
            }
            WorkerCmd::Show {
                repo_root,
                path,
                hash,
                rel,
            } => {
                let text = show_version(&self.git_bin, &repo_root, &hash, &rel);
                self.send(WorkerMsg::Show { path, hash, text });
            }
            WorkerCmd::History {
                repo_root,
                path,
                rel,
            } => self.history(repo_root, path, rel),
            WorkerCmd::Op { repo_root, op } => self.op(repo_root, op),
            WorkerCmd::ComputeDiff {
                repo_root,
                path,
                rel_posix,
                version,
                head_oid,
                is_added,
                text,
            } => {
                let _dec = DecOnDrop(self.pending_diffs.clone());
                let (marks, old) = compute_diff_for_file(
                    &self.git_bin,
                    &repo_root,
                    &rel_posix,
                    head_oid.as_deref(),
                    is_added,
                    &text,
                );
                self.send(WorkerMsg::DiffDone {
                    path,
                    version,
                    head_oid,
                    marks: Arc::from(marks),
                    old: old.into(),
                });
            }
        }
    }

    fn refresh(&mut self, force_rediscover: bool, scan_gen: u64, paths: Option<Vec<PathBuf>>) {
        self.latest_gen = self.latest_gen.max(scan_gen);
        match paths {
            Some(p) => self.touched.extend(p),
            None => self.full = true,
        }
        if force_rediscover {
            self.unavailable_latched = false;
            self.nested = None;
            self.pending_immediate = true;
        } else if !self.unavailable_latched && !self.roots.is_empty() {
            let now = Instant::now();
            self.dirty_first.get_or_insert(now);
            self.dirty_last = Some(now);
        } else if self.latest_gen > self.sent_gen {
            self.sent_gen = self.latest_gen;
            self.send(WorkerMsg::ScanAck(self.latest_gen));
        }
    }

    fn history(&self, repo_root: PathBuf, path: PathBuf, rel: String) {
        let (bin, tx, wk, path_for_err) = (
            self.git_bin.clone(),
            self.msg_tx.clone(),
            self.waker.clone(),
            path.clone(),
        );
        let job = move || {
            let list = list_history(&bin, &repo_root, &rel);
            let _ = tx.send(WorkerMsg::History { path, list });
            wk.wake();
        };
        if std::thread::Builder::new()
            .name("iron-sheets-git-log".into())
            .spawn(job)
            .is_err()
        {
            self.send(WorkerMsg::History {
                path: path_for_err,
                list: Err(crate::i18n::tr("could not start git").into()),
            });
        }
    }

    fn op(&mut self, repo_root: PathBuf, op: GitOp) {
        let (label, bin, tx, wk, dec) = (
            op.label(),
            self.git_bin.clone(),
            self.msg_tx.clone(),
            self.waker.clone(),
            DecOnDrop(self.pending_ops.clone()),
        );
        let root = repo_root.clone();
        let job = move || {
            let _dec = dec;
            let result = run_op(&bin, &root, &op);
            let switch_to = match op {
                GitOp::Switch(b) => Some(b),
                _ => None,
            };
            let _ = tx.send(WorkerMsg::OpDone {
                repo_root: root,
                op: label,
                result,
                switch_to,
            });
            wk.wake();
        };
        if matches!(label, "Push" | "Pull" | "Fetch") {
            if let Err(e) = std::thread::Builder::new()
                .name("iron-sheets-git-net".into())
                .spawn(job)
            {
                self.send(WorkerMsg::OpDone {
                    repo_root,
                    op: label,
                    result: Err(crate::i18n::fill(
                        crate::i18n::tr("could not start git: {error}"),
                        &[("error", &e.to_string())],
                    )),
                    switch_to: None,
                });
            }
        } else {
            job();
            self.pending_immediate = true;
        }
    }
}
