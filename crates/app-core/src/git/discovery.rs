use super::model::{GitAvailability, GitSnapshot, RepoSnapshot};
use super::process::{git_cmd, output};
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
    GitMissing,
}

fn probe_repo(git_bin: &str, ws_root: &Path) -> ProbeResult {
    if std::env::var_os("GIT_DIR").is_none() && !has_dot_git_ancestor(ws_root) {
        return ProbeResult::NotARepo;
    }
    let out = match output(git_cmd(git_bin, ws_root).args([
        "rev-parse",
        "--show-toplevel",
        "--absolute-git-dir",
        "--git-common-dir",
        "--show-prefix",
    ])) {
        Ok(o) => o,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return ProbeResult::GitMissing,
        Err(_) => return ProbeResult::NotARepo,
    };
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

fn walk_for_repos(
    start: (PathBuf, String, usize),
    excludes: &ExcludeSet,
    found: &mut Vec<PathBuf>,
    visited: &mut usize,
) {
    let mut stack = vec![start];
    while let Some((dir, rel, depth)) = stack.pop() {
        *visited += 1;
        if *visited > MAX_WALK_DIRS {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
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
            if std::fs::symlink_metadata(child.join(".git")).is_ok() {
                found.push(child);
            } else if depth + 1 < NESTED_DEPTH {
                stack.push((child, child_rel, depth + 1));
            }
        }
    }
}

pub(super) fn find_nested_repos(roots: &[PathBuf], excludes: &ExcludeSet) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut visited = 0usize;
    for root in roots {
        walk_for_repos(
            (root.clone(), String::new(), 0),
            excludes,
            &mut found,
            &mut visited,
        );
    }
    found.sort();
    found.truncate(MAX_NESTED);
    found
}

fn repos_in_untracked(
    snap: &GitSnapshot,
    from: &[PathBuf],
    roots: &[PathBuf],
    excludes: &ExcludeSet,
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
            if name.starts_with('.') || excludes.matches(&rel, name) {
                continue;
            }
            if std::fs::symlink_metadata(dir.join(".git")).is_ok() {
                found.push(dir);
            } else {
                walk_for_repos((dir, rel, 1), excludes, &mut found, visited);
            }
        }
    }
    found
}

pub(super) fn add_repos_in_untracked(
    git_bin: &str,
    roots: &[PathBuf],
    excludes: &ExcludeSet,
    nested: &mut Vec<PathBuf>,
    mut snap: GitSnapshot,
    unavailable_latched: &mut bool,
) -> GitSnapshot {
    let mut from = nested.clone();
    let keep_all = FxHashSet::default();
    let mut visited = 0usize;
    while !from.is_empty() && nested.len() < MAX_NESTED && visited <= MAX_WALK_DIRS {
        let mut found = repos_in_untracked(&snap, &from, roots, excludes, &mut visited);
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
    nested: &[PathBuf],
    reuse: Option<(&GitSnapshot, &FxHashSet<PathBuf>)>,
    unavailable_latched: &mut bool,
) -> GitSnapshot {
    let mut repos: Vec<RepoSnapshot> = Vec::new();
    let mut root_to_repo: FxHashMap<PathBuf, usize> = FxHashMap::default();
    let mut repo_index: FxHashMap<PathBuf, usize> = FxHashMap::default();

    for (r, is_root) in roots
        .iter()
        .map(|r| (r, true))
        .chain(nested.iter().map(|r| (r, false)))
    {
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
            ProbeResult::Repo {
                repo_root,
                git_dir,
                common_dir,
                alias,
            } => {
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
                    Err(_) => {}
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
        let mut got: Vec<String> = find_nested_repos(std::slice::from_ref(&root), &ex)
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
        let nested = find_nested_repos(std::slice::from_ref(&root), &ExcludeSet::default());
        let snap = scan_roots(
            &bin,
            std::slice::from_ref(&root),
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
        let nested = find_nested_repos(std::slice::from_ref(&root), &ExcludeSet::default());
        assert_eq!(nested, [root.join("wt")]);
        let mut latched = false;
        let snap = scan_roots(
            &bin,
            std::slice::from_ref(&root),
            &nested,
            None,
            &mut latched,
        );
        assert_eq!(snap.availability, GitAvailability::Ready);
        assert_eq!(snap.repos.len(), 1);
        assert_eq!(snap.repos[0].repo_root, root.join("wt"));
        assert!(snap.root_to_repo.is_empty());
        assert_eq!(
            scan_roots(&bin, std::slice::from_ref(&root), &[], None, &mut latched).availability,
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
        let mut nested = find_nested_repos(std::slice::from_ref(&root), &ExcludeSet::default());
        assert_eq!(nested, std::slice::from_ref(&a), "the walk stops at a");
        let mut latched = false;
        let snap = scan_roots(
            &bin,
            std::slice::from_ref(&root),
            &nested,
            None,
            &mut latched,
        );
        let snap = add_repos_in_untracked(
            &bin,
            std::slice::from_ref(&root),
            &ExcludeSet::default(),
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
        let nested = find_nested_repos(std::slice::from_ref(&root), &ExcludeSet::default());
        let mut latched = false;
        let first = scan_roots(&bin, &[], &nested, None, &mut latched);
        assert!(first.repos.iter().all(|r| r.changes.is_empty()));
        for sub in ["a", "b"] {
            std::fs::write(root.join(sub).join("n.md"), "2\n").unwrap();
        }
        let touched: FxHashSet<PathBuf> = [root.join("a")].into_iter().collect();
        let second = scan_roots(&bin, &[], &nested, Some((&first, &touched)), &mut latched);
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
            dirty(&scan_roots(&bin, &[], &nested, None, &mut latched), "b"),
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
        let t = Instant::now();
        let found = find_nested_repos(
            std::slice::from_ref(&root),
            &ExcludeSet::new(&["node_modules", "__pycache__"]),
        );
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "nested repo walk: {} folders, {} repos, {ms:.1} ms",
            10 + 100 + 4900,
            found.len()
        );
        assert_eq!(found.len(), 9);
        assert!(ms < 500.0, "{ms} ms");
    }
}
