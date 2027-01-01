use super::model::{GitAvailability, GitSnapshot, RepoSnapshot};
use super::process::{GIT_TIMEOUT, error_line, git_cmd, output, run};
use super::status::run_status;
use iron_sheets_core::glob::ExcludeSet;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};

const MAX_SYMLINK_HOPS: usize = 16;
const NESTED_DEPTH: usize = 4;
const MAX_NESTED: usize = 64;
const MAX_WALK_DIRS: usize = 20_000;

fn strip_verbatim_prefix(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let mut out = PathBuf::new();
        let mut comps = p.components();
        if let Some(Component::Prefix(pre)) = comps.next() {
            match pre.kind() {
                Prefix::VerbatimDisk(d) => out.push(format!("{}:", d as char)),
                Prefix::VerbatimUNC(srv, share) => {
                    let mut unc = OsString::from(r"\\");
                    unc.push(srv);
                    unc.push(r"\");
                    unc.push(share);
                    out.push(unc);
                }
                Prefix::Verbatim(s) => out.push(s),
                _ => out.push(pre.as_os_str()),
            }
        }
        for c in comps {
            out.push(c.as_os_str());
        }
        out
    }
    #[cfg(not(windows))]
    {
        p.to_path_buf()
    }
}

pub(super) fn resolve_symlinks(path: &Path) -> PathBuf {
    let base = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
    };
    let mut queue: VecDeque<OsString> = base
        .components()
        .map(|c| c.as_os_str().to_os_string())
        .collect();
    let mut resolved = PathBuf::new();
    let mut hops = 0usize;
    while let Some(part) = queue.pop_front() {
        if part == "." {
            continue;
        }
        if part == ".." {
            if matches!(
                resolved.components().next_back(),
                Some(Component::Normal(_))
            ) {
                resolved.pop();
            } else if !resolved.has_root() {
                resolved.push(&part);
            }
            continue;
        }
        resolved.push(&part);
        let is_normal = {
            let mut cs = Path::new(&part).components();
            matches!(cs.next(), Some(Component::Normal(_))) && cs.next().is_none()
        };
        if is_normal && hops < MAX_SYMLINK_HOPS {
            if let Ok(target) = std::fs::read_link(&resolved) {
                hops += 1;
                let target = strip_verbatim_prefix(&target);
                if target.is_absolute() {
                    resolved.clear();
                } else {
                    resolved.pop();
                }
                for c in target.components().rev() {
                    queue.push_front(c.as_os_str().to_os_string());
                }
            }
        }
    }
    resolved
}

pub(super) fn has_dot_git_ancestor(root: &Path) -> bool {
    if root.ancestors().any(|anc| anc.join(".git").exists()) {
        return true;
    }
    let resolved = resolve_symlinks(root);
    resolved != root && resolved.ancestors().any(|anc| anc.join(".git").exists())
}

pub(super) fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else {
                    out.push(comp);
                }
            }
            c => out.push(c),
        }
    }
    out
}

pub fn posix_rel_to_path(repo_root: &Path, rel_posix: &str) -> PathBuf {
    let mut p = repo_root.to_path_buf();
    for seg in rel_posix.split('/') {
        if !seg.is_empty() && seg != "." {
            p.push(seg);
        }
    }
    p
}

pub(super) fn path_to_posix_rel(repo_root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(repo_root).ok()?;
    let mut out = String::new();
    for comp in rel.components() {
        if let Component::Normal(s) = comp {
            if !out.is_empty() {
                out.push('/');
            }
            out.push_str(&s.to_string_lossy());
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn derive_repo_root(ws_root: &Path, show_toplevel: &str, show_prefix: &str) -> PathBuf {
    let ws_norm = normalize_path(ws_root);
    let prefix_segs: Vec<&str> = show_prefix
        .trim_end_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if prefix_segs.is_empty() {
        return ws_norm;
    }
    let comps: Vec<_> = ws_norm.components().collect();
    if comps.len() >= prefix_segs.len() {
        let tail = &comps[comps.len() - prefix_segs.len()..];
        let matches = tail
            .iter()
            .zip(&prefix_segs)
            .all(|(c, seg)| matches!(c, Component::Normal(os) if os.to_string_lossy() == *seg));
        if matches {
            let mut root = ws_norm;
            for _ in 0..prefix_segs.len() {
                root.pop();
            }
            if resolve_symlinks(&root) == resolve_symlinks(Path::new(show_toplevel)) {
                return root;
            }
        }
    }
    normalize_path(Path::new(show_toplevel))
}

enum ProbeResult {
    Repo {
        repo_root: PathBuf,
        git_dir: PathBuf,
        common_dir: PathBuf,
        alias: Option<(PathBuf, PathBuf)>,
    },
    NotARepo,
    Unreadable(String),
    GitMissing,
}

fn probe_repo(git_bin: &str, ws_root: &Path) -> ProbeResult {
    let marked = has_dot_git_ancestor(ws_root);
    if std::env::var_os("GIT_DIR").is_none() && !marked {
        return ProbeResult::NotARepo;
    }
    let mut cmd = git_cmd(git_bin, ws_root);
    cmd.args([
        "rev-parse",
        "--show-toplevel",
        "--absolute-git-dir",
        "--git-common-dir",
        "--is-inside-work-tree",
        "--show-prefix",
    ]);
    let out = match run(&mut cmd, GIT_TIMEOUT, true) {
        Ok(o) => o,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return ProbeResult::GitMissing,
        Err(e) if marked => return ProbeResult::Unreadable(e.to_string()),
        Err(_) => return ProbeResult::NotARepo,
    };
    if !out.status.success() && marked {
        return ProbeResult::Unreadable(error_line(&out));
    }
    if !out.status.success() {
        return ProbeResult::NotARepo;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut lines = stdout.lines().map(|l| l.trim_end_matches('\r'));
    let Some(toplevel) = lines.next() else {
        return ProbeResult::NotARepo;
    };
    let Some(abs_git_dir) = lines.next() else {
        return ProbeResult::NotARepo;
    };
    let Some(common_raw) = lines.next() else {
        return ProbeResult::NotARepo;
    };
    if lines.next() != Some("true") {
        return ProbeResult::NotARepo;
    }
    let show_prefix = lines.next().unwrap_or("");
    let resolved_ws = resolve_symlinks(ws_root);
    let repo_root = derive_repo_root(ws_root, toplevel, show_prefix);
    let ws_norm = normalize_path(ws_root);
    let real_subdir = posix_rel_to_path(&repo_root, show_prefix);
    let alias = (ws_norm != real_subdir).then_some((ws_norm, real_subdir));
    let git_dir = normalize_path(Path::new(abs_git_dir));
    let common_path = Path::new(common_raw);
    let common_dir = if common_path.is_relative() {
        normalize_path(&resolved_ws.join(common_path))
    } else {
        normalize_path(common_path)
    };
    ProbeResult::Repo {
        repo_root,
        git_dir,
        common_dir,
        alias,
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct RepoFilter {
    include: Vec<PathBuf>,
    exclude: Vec<PathBuf>,
    fold: bool,
}

impl RepoFilter {
    pub(super) fn new(roots: &[PathBuf], include: &[String], exclude: &[String]) -> Self {
        let resolve = |list: &[String]| -> Vec<PathBuf> {
            let mut out = Vec::new();
            for e in list.iter().map(|e| e.trim()) {
                if Path::new(e).is_absolute() {
                    out.push(normalize_path(Path::new(e)));
                    continue;
                }
                let rel = e.replace('\\', "/");
                if rel.trim_matches('/').is_empty() {
                    continue;
                }
                out.extend(
                    roots
                        .iter()
                        .map(|r| normalize_path(&posix_rel_to_path(r, &rel))),
                );
            }
            out
        };
        RepoFilter {
            include: resolve(include),
            exclude: resolve(exclude),
            fold: cfg!(windows),
        }
    }

    fn under(&self, p: &Path, base: &Path) -> bool {
        if self.fold {
            let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
            low(p).starts_with(low(base))
        } else {
            p.starts_with(base)
        }
    }

    fn excluded(&self, p: &Path) -> bool {
        self.exclude.iter().any(|e| self.under(p, e))
    }

    pub(super) fn allows(&self, repo_root: &Path) -> bool {
        !self.excluded(repo_root)
            && (self.include.is_empty() || self.include.iter().any(|i| self.under(repo_root, i)))
    }

    pub(super) fn may_descend(&self, dir: &Path) -> bool {
        !self.excluded(dir)
            && (self.include.is_empty()
                || self
                    .include
                    .iter()
                    .any(|i| self.under(dir, i) || self.under(i, dir)))
    }
}

fn walk_for_repos(
    start: (PathBuf, String, usize),
    excludes: &ExcludeSet,
    filter: &RepoFilter,
    found: &mut Vec<PathBuf>,
    visited: &mut usize,
) {
    let mut stack = vec![start];
    while let Some((dir, rel, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let entries: Vec<_> = entries.flatten().collect();
        if depth > 0 && entries.iter().any(|e| e.file_name() == ".git") && filter.allows(&dir) {
            found.push(dir);
            continue;
        }
        *visited += 1;
        if *visited > MAX_WALK_DIRS {
            return;
        }
        for e in entries {
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let child_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if name.starts_with('.') || excludes.matches(&child_rel, &name) {
                continue;
            }
            let child = e.path();
            if !filter.may_descend(&child) {
                continue;
            }
            if depth + 1 < NESTED_DEPTH {
                stack.push((child, child_rel, depth + 1));
            } else if std::fs::symlink_metadata(child.join(".git")).is_ok() && filter.allows(&child)
            {
                found.push(child);
            }
        }
    }
}

pub(super) fn find_nested_repos(
    roots: &[PathBuf],
    excludes: &ExcludeSet,
    filter: &RepoFilter,
) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut visited = 0usize;
    for root in roots.iter().filter(|r| filter.may_descend(r)) {
        walk_for_repos(
            (root.clone(), String::new(), 0),
            excludes,
            filter,
            &mut found,
            &mut visited,
        );
    }
    found.sort();
    found.dedup();
    found.truncate(MAX_NESTED);
    found
}

fn repos_in_untracked(
    snap: &GitSnapshot,
    from: &[PathBuf],
    roots: &[PathBuf],
    excludes: &ExcludeSet,
    filter: &RepoFilter,
    visited: &mut usize,
) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for repo in snap.repos.iter().filter(|r| from.contains(&r.repo_root)) {
        for c in repo
            .changes
            .iter()
            .filter(|c| c.x == b'?' && c.rel.ends_with('/'))
        {
            let dir = posix_rel_to_path(&repo.repo_root, &c.rel);
            let Some(rel) = roots.iter().find_map(|r| path_to_posix_rel(r, &dir)) else {
                continue;
            };
            let name = rel.rsplit('/').next().unwrap_or_default();
            if name.starts_with('.') || excludes.matches(&rel, name) || !filter.may_descend(&dir) {
                continue;
            }
            if std::fs::symlink_metadata(dir.join(".git")).is_ok() && filter.allows(&dir) {
                found.push(dir);
            } else {
                walk_for_repos((dir, rel, 1), excludes, filter, &mut found, visited);
            }
        }
    }
    found
}

pub(super) fn add_repos_in_untracked(
    git_bin: &str,
    roots: &[PathBuf],
    excludes: &ExcludeSet,
    filter: &RepoFilter,
    nested: &mut Vec<PathBuf>,
    mut snap: GitSnapshot,
    unavailable_latched: &mut bool,
) -> GitSnapshot {
    let mut from = nested.clone();
    let keep_all = FxHashSet::default();
    let mut visited = 0usize;
    while !from.is_empty() && nested.len() < MAX_NESTED && visited <= MAX_WALK_DIRS {
        let mut found = repos_in_untracked(&snap, &from, roots, excludes, filter, &mut visited);
        found.sort();
        found.dedup();
        found.retain(|p| !nested.contains(p));
        found.truncate(MAX_NESTED - nested.len());
        if found.is_empty() {
            break;
        }
        nested.extend(found.iter().cloned());
        nested.sort();
        snap = scan_roots(
            git_bin,
            roots,
            filter,
            nested,
            Some((&snap, &keep_all)),
            unavailable_latched,
        );
        from = found;
    }
    snap
}

pub(super) fn scan_roots(
    git_bin: &str,
    roots: &[PathBuf],
    filter: &RepoFilter,
    nested: &[PathBuf],
    reuse: Option<(&GitSnapshot, &FxHashSet<PathBuf>)>,
    unavailable_latched: &mut bool,
) -> GitSnapshot {
    let mut repos: Vec<RepoSnapshot> = Vec::new();
    let mut root_to_repo: FxHashMap<PathBuf, usize> = FxHashMap::default();
    let mut repo_index: FxHashMap<PathBuf, usize> = FxHashMap::default();
    let mut unreadable = Vec::new();

    for (r, is_root) in roots
        .iter()
        .map(|r| (r, true))
        .chain(nested.iter().map(|r| (r, false)))
    {
        if is_root && !filter.may_descend(r) {
            continue;
        }
        if let Some((prev, touched)) = reuse {
            let at = if is_root {
                prev.root_to_repo.get(r).copied()
            } else {
                prev.repos.iter().position(|x| x.repo_root == *r)
            };
            if let Some(old) = at
                .and_then(|i| prev.repos.get(i))
                .filter(|o| !touched.contains(&o.repo_root))
            {
                let idx = *repo_index.entry(old.repo_root.clone()).or_insert_with(|| {
                    repos.push(old.clone());
                    repos.len() - 1
                });
                if is_root {
                    root_to_repo.insert(r.clone(), idx);
                }
                continue;
            }
        }
        match probe_repo(git_bin, r) {
            ProbeResult::GitMissing => {
                *unavailable_latched = true;
                return GitSnapshot {
                    availability: GitAvailability::Unavailable,
                    ..Default::default()
                };
            }
            ProbeResult::NotARepo => {}
            ProbeResult::Unreadable(e) => unreadable.push((r.clone(), e)),
            ProbeResult::Repo {
                repo_root,
                git_dir,
                common_dir,
                alias,
            } => {
                if !filter.allows(&repo_root) {
                    continue;
                }
                if let Some(&idx) = repo_index.get(&repo_root) {
                    if let Some(a) = alias {
                        if !repos[idx].aliases.contains(&a) {
                            repos[idx].aliases.push(a);
                        }
                    }
                    if is_root {
                        root_to_repo.insert(r.clone(), idx);
                    }
                    continue;
                }
                match run_status(git_bin, &repo_root, &git_dir, &common_dir) {
                    Ok(mut snap) => {
                        if let Some(a) = alias {
                            snap.aliases.push(a);
                        }
                        let idx = repos.len();
                        repo_index.insert(repo_root, idx);
                        if is_root {
                            root_to_repo.insert(r.clone(), idx);
                        }
                        repos.push(snap);
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        *unavailable_latched = true;
                        return GitSnapshot {
                            availability: GitAvailability::Unavailable,
                            ..Default::default()
                        };
                    }
                    Err(e) => unreadable.push((r.clone(), e.to_string())),
                }
            }
        }
    }

    let roots_of: Vec<PathBuf> = repos.iter().map(|r| r.repo_root.clone()).collect();
    for parent in &mut repos {
        for inner in roots_of.iter().filter(|i| **i != parent.repo_root) {
            if let Some(rel) = path_to_posix_rel(&parent.repo_root, inner) {
                let before = parent.changes.len();
                parent
                    .changes
                    .retain(|c| c.rel.trim_end_matches('/') != rel);
                parent.dirty_count = parent
                    .dirty_count
                    .saturating_sub(before - parent.changes.len());
            }
        }
    }

    let availability = if repos.is_empty() {
        GitAvailability::NotARepo
    } else {
        GitAvailability::Ready
    };
    GitSnapshot {
        availability,
        repos,
        root_to_repo,
        old_git: None,
        unreadable,
    }
}

#[cfg(test)]
#[cfg_attr(not(unix), allow(unused_imports))]
mod tests {
    use super::*;
    use crate::git::model::GitFileStatus;
    use crate::git::test_util::*;
    use std::time::Instant;

    #[test]
    fn path_normalization_and_derive_repo_root() {
        let root = Path::new("/tmp/symlink_ws/notes");
        let p = posix_rel_to_path(root, "sub/dir/file.md");
        assert_eq!(p, root.join("sub").join("dir").join("file.md"));
        assert_eq!(
            path_to_posix_rel(root, &p).as_deref(),
            Some("sub/dir/file.md")
        );

        let fallback = derive_repo_root(
            Path::new("/tmp/non_matching_ws/sub/notes"),
            "/real/target/repo",
            "sub/notes/",
        );
        assert_eq!(fallback, PathBuf::from("/real/target/repo"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let tmp = tempfile::tempdir().unwrap();
            let real_repo = tmp.path().join("real_repo");
            std::fs::create_dir_all(real_repo.join("sub/notes")).unwrap();
            let link_parent = tmp.path().join("symlink_ws");
            symlink(&real_repo, &link_parent).unwrap();
            let real_str = real_repo.to_string_lossy();

            let derived = derive_repo_root(&link_parent.join("sub/notes"), &real_str, "sub/notes/");
            assert_eq!(derived, normalize_path(&link_parent));

            let direct = derive_repo_root(&link_parent, &real_str, "");
            assert_eq!(direct, normalize_path(&link_parent));

            let outside = tmp.path().join("outside");
            std::fs::create_dir_all(&outside).unwrap();
            let outside_sub = outside.join("notes");
            symlink(real_repo.join("sub/notes"), &outside_sub).unwrap();
            let same_leaf = derive_repo_root(&outside_sub, &real_str, "sub/notes/");
            assert_eq!(same_leaf, normalize_path(&real_repo));
        }
    }

    fn dirs_with_git(root: &Path, repos: &[&str]) {
        for r in repos {
            std::fs::create_dir_all(root.join(r).join(".git")).unwrap();
        }
    }

    #[test]
    fn nested_repo_search_is_bounded_skips_hidden_excluded_and_linked_folders_and_nests() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ws");
        dirs_with_git(
            &root,
            &[
                "a",
                "a/b/c",
                "q/r/s",
                "x/y/z/w",
                "x/y/z/w/v",
                "node_modules/p",
                ".hidden/q",
                "skip/me",
                "dir/plain/../ok",
            ],
        );
        std::fs::create_dir_all(root.join("plain/deeper")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("a"), root.join("link")).unwrap();
        let ex = ExcludeSet::new(&["node_modules", "skip/me"]);
        let mut got: Vec<String> =
            find_nested_repos(std::slice::from_ref(&root), &ex, &RepoFilter::default())
                .iter()
                .map(|p| {
                    p.strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect();
        got.sort();
        assert_eq!(
            got,
            ["a", "dir/ok", "q/r/s", "x/y/z/w"],
            "the root itself, hidden, excluded (by name and by path), too deep, linked and repo-internal folders are left out"
        );
    }

    #[test]
    fn repo_filter_resolves_folders_and_keeps_only_included_minus_excluded() {
        let a = std::path::absolute("ws_a").unwrap();
        let b = std::path::absolute("ws_b").unwrap();
        let out = std::path::absolute("elsewhere").unwrap();
        let roots = [a.clone(), b.clone()];
        let none = RepoFilter::new(&roots, &[], &[]);
        assert!(none.allows(&a) && none.may_descend(&out));
        let f = RepoFilter::new(
            &roots,
            &[
                "proj".into(),
                out.to_string_lossy().into_owned(),
                " ".into(),
            ],
            &["proj\\vendor".into()],
        );
        assert!(f.allows(&a.join("proj")) && f.allows(&b.join("proj").join("x")));
        assert!(f.allows(&out.join("r")));
        assert!(
            !f.allows(&a),
            "a repo above an included folder is not inside it"
        );
        assert!(
            f.may_descend(&a),
            "the walk passes through on its way to proj"
        );
        assert!(!f.may_descend(&a.join("other")));
        assert!(!f.allows(&a.join("proj").join("vendor").join("lib")));
        assert!(!f.may_descend(&b.join("proj").join("vendor")));
        let ex = RepoFilter::new(&roots, &[], &[a.to_string_lossy().into_owned()]);
        assert!(!ex.allows(&a.join("r")) && !ex.may_descend(&a) && ex.allows(&b));
        let mut folded = RepoFilter::new(&roots, &["Notes".into()], &["Notes\\Vendor".into()]);
        folded.fold = true;
        assert!(folded.allows(&a.join("notes").join("x")));
        assert!(!folded.allows(&a.join("notes").join("vendor")));
        assert!(folded.may_descend(&a) && !folded.may_descend(&a.join("NOTES").join("VENDOR")));
    }

    #[test]
    fn a_repo_under_nested_roots_is_found_once() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ws");
        dirs_with_git(&root, &["keep/r"]);
        let roots = [root.clone(), root.join("keep")];
        let found = find_nested_repos(&roots, &ExcludeSet::default(), &RepoFilter::default());
        assert_eq!(found, [root.join("keep/r")]);
    }

    #[test]
    fn the_walk_never_enters_excluded_or_unrelated_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ws");
        dirs_with_git(&root, &["keep/r", "big/r1", "big/sub/r2", "side/r3"]);
        for i in 0..50 {
            std::fs::create_dir_all(root.join("big").join(format!("d{i}"))).unwrap();
        }
        let roots = std::slice::from_ref(&root);
        let walk = |f: &RepoFilter| {
            let (mut found, mut visited) = (Vec::new(), 0);
            walk_for_repos(
                (root.clone(), String::new(), 0),
                &ExcludeSet::default(),
                f,
                &mut found,
                &mut visited,
            );
            found.sort();
            let rel: Vec<String> = found
                .iter()
                .map(|p| {
                    p.strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect();
            (rel, visited)
        };
        let (all, all_visited) = walk(&RepoFilter::default());
        assert_eq!(all, ["big/r1", "big/sub/r2", "keep/r", "side/r3"]);
        let (some, visited) = walk(&RepoFilter::new(roots, &[], &["big".into()]));
        assert_eq!(some, ["keep/r", "side/r3"]);
        assert_eq!(
            (all_visited, visited),
            (55, 3),
            "big/ and its 50 folders are never read"
        );
        let (only, visited) = walk(&RepoFilter::new(roots, &["keep".into()], &[]));
        assert_eq!(only, ["keep/r"]);
        assert_eq!(visited, 2, "only the root and keep/ are read");
        let excluded_root = RepoFilter::new(roots, &[], &[root.to_string_lossy().into_owned()]);
        assert!(find_nested_repos(roots, &ExcludeSet::default(), &excluded_root).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn nested_repos_have_their_own_status_and_leave_the_parent_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let root = tmp.path().join("ws");
        new_repo(&bin, &root, true);
        std::fs::write(root.join("top.md"), "t\n").unwrap();
        for sub in ["notes/proj", "other"] {
            new_repo(&bin, &root.join(sub), true);
            std::fs::write(root.join(sub).join("n.md"), "1\n").unwrap();
            g(&bin, &root.join(sub), &["add", "."]);
            g(&bin, &root.join(sub), &["commit", "-qm", "c"]);
            std::fs::write(root.join(sub).join("n.md"), "2\n").unwrap();
        }
        std::fs::create_dir_all(root.join("plain")).unwrap();
        std::fs::write(root.join("plain/p.md"), "p\n").unwrap();
        let mut latched = false;
        let nested = find_nested_repos(
            std::slice::from_ref(&root),
            &ExcludeSet::default(),
            &RepoFilter::default(),
        );
        let snap = scan_roots(
            &bin,
            std::slice::from_ref(&root),
            &Default::default(),
            &nested,
            None,
            &mut latched,
        );
        assert_eq!(snap.availability, GitAvailability::Ready);
        let mut roots: Vec<_> = snap
            .repos
            .iter()
            .map(|r| {
                r.repo_root
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        roots.sort();
        assert_eq!(roots, ["", "notes/proj", "other"]);
        assert_eq!(
            snap.root_to_repo.len(),
            1,
            "only the workspace folder maps to a repo"
        );
        for (f, repo) in [("notes/proj/n.md", "notes/proj"), ("other/n.md", "other")] {
            assert_eq!(
                snap.repo_for_path(&root.join(f)).unwrap().repo_root,
                root.join(repo)
            );
            assert_eq!(
                snap.status_of(&root.join(f)),
                Some(GitFileStatus::Modified),
                "{f}"
            );
        }
        assert_eq!(
            snap.status_of(&root.join("plain/p.md")),
            Some(GitFileStatus::Untracked)
        );
        let parent = &snap.repos[0];
        let rels: Vec<&str> = parent.changes.iter().map(|c| c.rel.as_str()).collect();
        assert_eq!(rels, ["notes/", "plain/", "top.md"]);
        assert_eq!(parent.dirty_count, 3, "the count follows the list");
    }

    #[test]
    fn a_repo_whose_work_tree_is_another_folder_is_not_used() {
        let tmp = tempfile::tempdir().unwrap();
        let (repo, other) = (tmp.path().join("repo"), tmp.path().join("other"));
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let git = |args: &[&str]| {
            let done = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output();
            done.is_ok_and(|o| o.status.success())
        };
        if !git(&["init", "-q"]) {
            return;
        }
        let used = |p: &Path| matches!(probe_repo("git", p), ProbeResult::Repo { .. });
        assert!(used(&repo) && used(&repo.join("sub")));
        assert!(git(&["config", "core.worktree", "../../repo"]));
        assert!(used(&repo), "as in a submodule");
        assert!(git(&["config", "core.worktree", "../../other"]));
        assert!(!used(&repo) && !used(&repo.join("sub")));
    }

    #[cfg(unix)]
    #[test]
    fn a_workspace_with_no_repo_at_the_top_still_lists_the_repos_below_and_a_gitfile_counts() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let (root, main) = (tmp.path().join("ws"), tmp.path().join("main"));
        new_repo(&bin, &main, true);
        std::fs::write(main.join("a.md"), "a\n").unwrap();
        g(&bin, &main, &["add", "."]);
        g(&bin, &main, &["commit", "-qm", "c"]);
        std::fs::create_dir_all(&root).unwrap();
        g(
            &bin,
            &main,
            &["worktree", "add", "-q", root.join("wt").to_str().unwrap()],
        );
        assert!(
            root.join("wt/.git").is_file(),
            "a linked worktree has a .git file"
        );
        let nested = find_nested_repos(
            std::slice::from_ref(&root),
            &ExcludeSet::default(),
            &RepoFilter::default(),
        );
        assert_eq!(nested, [root.join("wt")]);
        let mut latched = false;
        let snap = scan_roots(
            &bin,
            std::slice::from_ref(&root),
            &Default::default(),
            &nested,
            None,
            &mut latched,
        );
        assert_eq!(snap.availability, GitAvailability::Ready);
        assert_eq!(snap.repos.len(), 1);
        assert_eq!(snap.repos[0].repo_root, root.join("wt"));
        assert!(snap.root_to_repo.is_empty());
        assert_eq!(
            scan_roots(
                &bin,
                std::slice::from_ref(&root),
                &RepoFilter::default(),
                &[],
                None,
                &mut latched
            )
            .availability,
            GitAvailability::NotARepo
        );
    }

    #[cfg(unix)]
    #[test]
    fn repos_inside_a_found_repos_untracked_folders_are_found_too() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let root = tmp.path().join("ws");
        let a = root.join("a");
        new_repo(&bin, &a, true);
        std::fs::create_dir_all(a.join("notes")).unwrap();
        std::fs::write(a.join("notes/t.md"), "t\n").unwrap();
        std::fs::write(a.join(".gitignore"), "ignored/\n").unwrap();
        g(&bin, &a, &["add", "."]);
        g(&bin, &a, &["commit", "-qm", "c"]);
        for sub in [
            "b/c",
            "notes/deep",
            "ignored/r",
            ".hidden/r",
            "b/c/d/e",
            "x1/x2/x3/x4/x5",
        ] {
            new_repo(&bin, &a.join(sub), true);
            std::fs::write(a.join(sub).join("n.md"), "1\n").unwrap();
        }
        let mut nested = find_nested_repos(
            std::slice::from_ref(&root),
            &ExcludeSet::default(),
            &RepoFilter::default(),
        );
        assert_eq!(nested, std::slice::from_ref(&a), "the walk stops at a");
        let mut latched = false;
        let snap = scan_roots(
            &bin,
            std::slice::from_ref(&root),
            &Default::default(),
            &nested,
            None,
            &mut latched,
        );
        let snap = add_repos_in_untracked(
            &bin,
            std::slice::from_ref(&root),
            &ExcludeSet::default(),
            &RepoFilter::default(),
            &mut nested,
            snap,
            &mut latched,
        );
        let rel = |p: &PathBuf| p.strip_prefix(&a).unwrap().to_string_lossy().into_owned();
        let mut found: Vec<String> = nested.iter().map(rel).collect();
        found.sort();
        assert_eq!(found, ["", "b/c", "b/c/d/e", "notes/deep"]);
        let mut listed: Vec<String> = snap.repos.iter().map(|r| rel(&r.repo_root)).collect();
        listed.sort();
        assert_eq!(listed, found, "each found repo has its own status");
        for sub in ["b/c", "notes/deep", "b/c/d/e"] {
            assert_eq!(
                snap.status_of(&a.join(sub).join("n.md")),
                Some(GitFileStatus::Untracked),
                "{sub}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_partial_scan_runs_git_only_for_the_touched_repos() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let root = tmp.path().join("ws");
        for sub in ["a", "b"] {
            new_repo(&bin, &root.join(sub), true);
            std::fs::write(root.join(sub).join("n.md"), "1\n").unwrap();
            g(&bin, &root.join(sub), &["add", "."]);
            g(&bin, &root.join(sub), &["commit", "-qm", "c"]);
        }
        let nested = find_nested_repos(
            std::slice::from_ref(&root),
            &ExcludeSet::default(),
            &RepoFilter::default(),
        );
        let mut latched = false;
        let first = scan_roots(
            &bin,
            &[],
            &RepoFilter::default(),
            &nested,
            None,
            &mut latched,
        );
        assert!(first.repos.iter().all(|r| r.changes.is_empty()));
        for sub in ["a", "b"] {
            std::fs::write(root.join(sub).join("n.md"), "2\n").unwrap();
        }
        let touched: FxHashSet<PathBuf> = [root.join("a")].into_iter().collect();
        let second = scan_roots(
            &bin,
            &[],
            &RepoFilter::default(),
            &nested,
            Some((&first, &touched)),
            &mut latched,
        );
        let dirty = |s: &GitSnapshot, n: &str| {
            s.repos
                .iter()
                .find(|r| r.repo_root == root.join(n))
                .map(|r| r.changes.len())
        };
        assert_eq!(
            (dirty(&second, "a"), dirty(&second, "b")),
            (Some(1), Some(0)),
            "only a was asked again"
        );
        assert_eq!(
            dirty(
                &scan_roots(
                    &bin,
                    &[],
                    &RepoFilter::default(),
                    &nested,
                    None,
                    &mut latched
                ),
                "b"
            ),
            Some(1),
            "a full scan sees both"
        );
    }

    #[test]
    fn nested_repo_search_over_five_thousand_folders_is_fast() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ws");
        let mut n = 0;
        for a in 0..10 {
            for b in 0..10 {
                for c in 0..49 {
                    let d = root.join(format!("a{a}/b{b}/c{c}"));
                    std::fs::create_dir_all(&d).unwrap();
                    std::fs::write(d.join("n.md"), "x").unwrap();
                    n += 1;
                    if n % 500 == 0 {
                        std::fs::create_dir(d.join(".git")).unwrap();
                    }
                }
            }
        }
        fn plain_walk(dir: &Path) -> usize {
            let folders = std::fs::read_dir(dir).unwrap().flatten();
            let folders = folders.filter(|e| e.file_type().unwrap().is_dir());
            folders.map(|e| 1 + plain_walk(&e.path())).sum()
        }
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let (mut plain, mut search) = (f64::MAX, f64::MAX);
        for _ in 0..5 {
            let t = Instant::now();
            assert_eq!(plain_walk(&root), 10 + 100 + 4900 + 9);
            plain = plain.min(ms(t));
            let t = Instant::now();
            let found = find_nested_repos(
                std::slice::from_ref(&root),
                &ExcludeSet::new(&["node_modules", "__pycache__"]),
                &RepoFilter::default(),
            );
            search = search.min(ms(t));
            assert_eq!(found.len(), 9);
        }
        eprintln!("nested repo walk: 5010 folders, {search:.1} ms, plain walk {plain:.1} ms");
        assert!(search < 3.0 * plain, "{search} ms, plain walk {plain} ms");
    }
}
