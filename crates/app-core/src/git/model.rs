use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GitFileStatus {
    Modified,
    Added,
    Untracked,
    Deleted,
    Conflict,
    Ignored,
}

impl GitFileStatus {
    pub(super) fn folder_rank(self) -> u8 {
        match self {
            GitFileStatus::Conflict => 5,
            GitFileStatus::Modified => 4,
            GitFileStatus::Added => 3,
            GitFileStatus::Deleted => 2,
            GitFileStatus::Untracked => 1,
            GitFileStatus::Ignored => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitAvailability {
    #[default]
    NotARepo,
    Ready,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeEntry {
    pub rel: String,
    pub orig: Option<String>,
    pub x: u8,
    pub y: u8,
}

impl ChangeEntry {
    pub fn staged(&self) -> bool {
        !matches!(self.x, b'.' | b'?' | b'U')
    }

    pub fn unstaged(&self) -> bool {
        self.y != b'.'
    }

    pub fn letter(&self, staged: bool) -> char {
        let c = if staged { self.x } else { self.y };
        c as char
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSnapshot {
    pub repo_root: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub branch: String,
    pub detached: bool,
    pub unborn: bool,
    pub head_oid: Option<String>,
    pub dirty_count: usize,
    pub files: FxHashMap<PathBuf, GitFileStatus>,
    pub dirs: FxHashMap<PathBuf, GitFileStatus>,
    pub changes: Vec<ChangeEntry>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub aliases: Vec<(PathBuf, PathBuf)>,
    pub identity: (String, String),
}

impl RepoSnapshot {
    pub fn branch_display(&self) -> String {
        if self.detached {
            match &self.head_oid {
                Some(oid) => format!("HEAD ({})", &oid[..oid.len().min(7)]),
                None => crate::i18n::tr("HEAD (detached)").into(),
            }
        } else if self.branch.is_empty() {
            "HEAD".into()
        } else {
            self.branch.clone()
        }
    }

    pub fn sync_text(&self) -> String {
        let parts = [
            (self.ahead, crate::i18n::tr("ahead {n}")),
            (self.behind, crate::i18n::tr("behind {n}")),
        ];
        parts
            .iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, w)| crate::i18n::fill(w, &[("n", &n.to_string())]))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn match_len(&self, path: &Path) -> Option<usize> {
        let mut best = path
            .starts_with(&self.repo_root)
            .then(|| self.repo_root.as_os_str().len());
        for (alias, _) in &self.aliases {
            if path.starts_with(alias) {
                let len = alias.as_os_str().len();
                if best.is_none_or(|b| len > b) {
                    best = Some(len);
                }
            }
        }
        best
    }

    pub(super) fn translate_to_repo<'a>(&self, path: &'a Path) -> Option<Cow<'a, Path>> {
        let mut best_len = if path.starts_with(&self.repo_root) {
            Some(self.repo_root.as_os_str().len())
        } else {
            None
        };
        let mut best_alias: Option<&(PathBuf, PathBuf)> = None;
        for pair @ (alias, _) in &self.aliases {
            if path.starts_with(alias) {
                let len = alias.as_os_str().len();
                if best_len.is_none_or(|b| len > b) {
                    best_len = Some(len);
                    best_alias = Some(pair);
                }
            }
        }
        best_len?;
        let Some((alias, target)) = best_alias else {
            return Some(Cow::Borrowed(path));
        };
        let rel = path.strip_prefix(alias).ok()?;
        if rel.as_os_str().is_empty() {
            Some(Cow::Owned(target.clone()))
        } else {
            Some(Cow::Owned(target.join(rel)))
        }
    }

    pub(super) fn status_of(&self, path: &Path) -> Option<GitFileStatus> {
        let translated = self.translate_to_repo(path)?;
        let path = translated.as_ref();
        if let Some(&st) = self.files.get(path) {
            return Some(st);
        }
        let mut cur = path.parent();
        while let Some(p) = cur {
            if !p.starts_with(&self.repo_root) {
                break;
            }
            if let Some(&st) = self.files.get(p) {
                if matches!(st, GitFileStatus::Untracked | GitFileStatus::Ignored) {
                    return Some(st);
                }
            }
            if p == self.repo_root {
                break;
            }
            cur = p.parent();
        }
        self.dirs.get(path).copied()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitSnapshot {
    pub availability: GitAvailability,
    pub repos: Vec<RepoSnapshot>,
    pub root_to_repo: FxHashMap<PathBuf, usize>,
    pub old_git: Option<String>,
    pub unreadable: Vec<(PathBuf, String)>,
}

impl GitSnapshot {
    pub fn status_of(&self, path: &Path) -> Option<GitFileStatus> {
        let repo = self.repo_for_path(path)?;
        repo.status_of(path)
    }

    pub fn repo_for_path(&self, path: &Path) -> Option<&RepoSnapshot> {
        self.repos
            .iter()
            .filter_map(|r| r.match_len(path).map(|len| (len, r)))
            .max_by_key(|(len, _)| *len)
            .map(|(_, r)| r)
    }

    pub fn active_repo(
        &self,
        active_path: Option<&Path>,
        roots: &[PathBuf],
    ) -> Option<&RepoSnapshot> {
        if let Some(p) = active_path {
            if let Some(r) = self.repo_for_path(p) {
                return Some(r);
            }
        }
        for r in roots {
            if let Some(&idx) = self.root_to_repo.get(r) {
                if let Some(repo) = self.repos.get(idx) {
                    return Some(repo);
                }
            }
        }
        self.repos.first()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffMark {
    pub start: u32,
    pub end: u32,
    pub old_start: u32,
    pub old_end: u32,
    pub kind: DiffKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitOp {
    Stage(String),
    Unstage {
        rel: String,
        orig: Option<String>,
    },
    StageAll,
    Commit(String),
    Push,
    Pull,
    Init,
    Discard(String),
    UndoDiscard(Option<String>),
    Switch(String),
    StashSwitch {
        branch: String,
        untracked: bool,
    },
    NewBranch(String),
    DeleteBranch(String),
    RemoteAdd {
        name: String,
        url: String,
    },
    RemoteRemove(String),
    RemoteRename {
        from: String,
        to: String,
    },
    Fetch(Option<String>),
    Hunk {
        rel: String,
        orig: Option<String>,
        mark: DiffMark,
        text: String,
        stage: bool,
    },
    StashSave {
        message: String,
        untracked: bool,
    },
    StashApply {
        index: usize,
        oid: String,
    },
    StashPop {
        index: usize,
        oid: String,
    },
    StashDrop {
        index: usize,
        oid: String,
    },
    Amend(String),
}

impl GitOp {
    pub fn label(&self) -> &'static str {
        match self {
            GitOp::Stage(_) => crate::tr_noop!("Stage"),
            GitOp::Unstage { .. } => crate::tr_noop!("Unstage"),
            GitOp::StageAll => crate::tr_noop!("Stage all"),
            GitOp::Commit(_) => crate::tr_noop!("Commit"),
            GitOp::Push => crate::tr_noop!("Push"),
            GitOp::Pull => crate::tr_noop!("Pull"),
            GitOp::Init => crate::tr_noop!("Init"),
            GitOp::Discard(_) => crate::tr_noop!("Discard"),
            GitOp::UndoDiscard(_) => crate::tr_noop!("Undo discard"),
            GitOp::Switch(_) => crate::tr_noop!("Switch branch"),
            GitOp::StashSwitch { .. } => crate::tr_noop!("Stash and switch"),
            GitOp::NewBranch(_) => crate::tr_noop!("New branch"),
            GitOp::DeleteBranch(_) => crate::tr_noop!("Delete branch"),
            GitOp::RemoteAdd { .. } => crate::tr_noop!("Add remote"),
            GitOp::RemoteRemove(_) => crate::tr_noop!("Remove remote"),
            GitOp::RemoteRename { .. } => crate::tr_noop!("Rename remote"),
            GitOp::Fetch(_) => crate::tr_noop!("Fetch"),
            GitOp::Hunk { stage: true, .. } => crate::tr_noop!("Stage hunk"),
            GitOp::Hunk { stage: false, .. } => crate::tr_noop!("Unstage hunk"),
            GitOp::StashSave { .. } => crate::tr_noop!("Stash"),
            GitOp::StashApply { .. } => crate::tr_noop!("Apply stash"),
            GitOp::StashPop { .. } => crate::tr_noop!("Pop stash"),
            GitOp::StashDrop { .. } => crate::tr_noop!("Drop stash"),
            GitOp::Amend(_) => crate::tr_noop!("Amend"),
        }
    }
}

pub(super) fn is_long(label: &str) -> bool {
    matches!(
        label,
        "Commit"
            | "Amend"
            | "Push"
            | "Pull"
            | "Fetch"
            | "Init"
            | "Stash"
            | "Stash and switch"
            | "Apply stash"
            | "Pop stash"
            | "Drop stash"
    )
}

pub(super) fn is_quiet(label: &str) -> bool {
    matches!(label, "Stage" | "Unstage" | "Stage all")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    pub index: usize,
    pub oid: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub short: String,
    pub date: String,
    pub subject: String,
    pub path: String,
}

pub const HISTORY_LIMIT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitDialog {
    Branches(PathBuf),
    Remotes(PathBuf),
    Stashes(PathBuf),
    History(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkNav {
    At,
    Next,
    Prev,
}

#[derive(Debug, Clone)]
pub struct OpOutcome {
    pub serial: u64,
    pub repo_root: PathBuf,
    pub op: &'static str,
    pub result: Result<String, String>,
}
