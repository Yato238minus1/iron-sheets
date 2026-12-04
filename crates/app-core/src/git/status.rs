use super::discovery::posix_rel_to_path;
use super::model::{ChangeEntry, GitFileStatus, RepoSnapshot};
use super::process::{git_cmd, output};
use super::safety::filter_overrides;
use rustc_hash::FxHashMap;
use std::io;
use std::path::{Path, PathBuf};

pub(super) fn run_status(
    git_bin: &str,
    repo_root: &Path,
    git_dir: &Path,
    common_dir: &Path,
) -> io::Result<RepoSnapshot> {
    let out = output(
        git_cmd(git_bin, repo_root)
            .args(filter_overrides(git_bin, repo_root)?)
            .args([
                "status",
                "--porcelain=v2",
                "-z",
                "--branch",
                "--ignored=matching",
                "--ignore-submodules=all",
            ]),
    )?;
    if !out.status.success() {
        return Err(io::Error::other("git status failed"));
    }
    Ok(parse_porcelain_v2(
        repo_root,
        git_dir,
        common_dir,
        &out.stdout,
    ))
}

fn map_xy(x: u8, y: u8) -> GitFileStatus {
    if x == b'U' || y == b'U' || (x == b'A' && y == b'A') || (x == b'D' && y == b'D') {
        GitFileStatus::Conflict
    } else if y == b'D' || (x == b'D' && y == b'.') {
        GitFileStatus::Deleted
    } else if x == b'A' {
        GitFileStatus::Added
    } else {
        GitFileStatus::Modified
    }
}

#[derive(Default)]
struct Entries {
    files: FxHashMap<PathBuf, GitFileStatus>,
    dirs: FxHashMap<PathBuf, GitFileStatus>,
    dirty_count: usize,
    changes: Vec<ChangeEntry>,
}

impl Entries {
    fn insert(&mut self, repo_root: &Path, rel_posix: &str, st: GitFileStatus) {
        let rel_trimmed = rel_posix.trim_end_matches('/');
        if rel_trimmed.is_empty() {
            return;
        }
        let abs = posix_rel_to_path(repo_root, rel_trimmed);
        self.files.insert(abs.clone(), st);
        if st != GitFileStatus::Ignored {
            self.dirty_count += 1;
            let mut cur = abs.parent();
            while let Some(p) = cur {
                if !p.starts_with(repo_root) {
                    break;
                }
                let replace = self
                    .dirs
                    .get(p)
                    .is_none_or(|prev| st.folder_rank() > prev.folder_rank());
                if replace {
                    self.dirs.insert(p.to_path_buf(), st);
                }
                if p == repo_root {
                    break;
                }
                cur = p.parent();
            }
        }
    }

    fn changed(&mut self, repo_root: &Path, xy: &str, path: &str, orig: Option<&str>) {
        let b = xy.as_bytes();
        let st = if b.len() >= 2 {
            map_xy(b[0], b[1])
        } else {
            GitFileStatus::Modified
        };
        if b.len() >= 2 {
            self.changes.push(ChangeEntry {
                rel: path.to_string(),
                orig: orig.map(str::to_string),
                x: b[0],
                y: b[1],
            });
        }
        self.insert(repo_root, path, st);
    }
}

fn parse_porcelain_v2(
    repo_root: &Path,
    git_dir: &Path,
    common_dir: &Path,
    bytes: &[u8],
) -> RepoSnapshot {
    let mut branch = String::new();
    let mut detached = false;
    let mut unborn = false;
    let mut head_oid: Option<String> = None;
    let (mut upstream, mut ahead, mut behind) = (None, 0u32, 0u32);
    let mut e = Entries::default();

    let mut iter = bytes.split(|&b| b == 0);
    while let Some(raw) = iter.next() {
        if raw.is_empty() {
            continue;
        }
        let s = String::from_utf8_lossy(raw);
        if let Some(rest) = s.strip_prefix("# branch.oid ") {
            if rest == "(initial)" {
                unborn = true;
                head_oid = None;
            } else {
                unborn = false;
                head_oid = Some(rest.to_string());
            }
        } else if let Some(rest) = s.strip_prefix("# branch.head ") {
            if rest == "(detached)" {
                detached = true;
                branch = "HEAD".into();
            } else {
                detached = false;
                branch = rest.to_string();
            }
        } else if let Some(rest) = s.strip_prefix("# branch.upstream ") {
            upstream = Some(rest.to_string());
        } else if let Some(rest) = s.strip_prefix("# branch.ab ") {
            let n = |t: Option<&str>, sign: char| {
                t.and_then(|t| t.strip_prefix(sign))
                    .and_then(|t| t.parse().ok())
                    .unwrap_or(0)
            };
            let mut it = rest.split(' ');
            (ahead, behind) = (n(it.next(), '+'), n(it.next(), '-'));
        } else if s.starts_with('#') {
            continue;
        } else if let Some(rest) = s.strip_prefix("1 ") {
            let mut parts = rest.splitn(8, ' ');
            let Some(xy) = parts.next() else { continue };
            for _ in 0..6 {
                parts.next();
            }
            let Some(path) = parts.next() else { continue };
            e.changed(repo_root, xy, path, None);
        } else if let Some(rest) = s.strip_prefix("2 ") {
            let mut parts = rest.splitn(9, ' ');
            let Some(xy) = parts.next() else {
                let _ = iter.next();
                continue;
            };
            for _ in 0..7 {
                parts.next();
            }
            let path = parts.next();
            let orig = iter.next().map(String::from_utf8_lossy);
            if let Some(path) = path {
                e.changed(repo_root, xy, path, orig.as_deref());
            }
        } else if let Some(rest) = s.strip_prefix("u ") {
            let mut parts = rest.splitn(10, ' ');
            for _ in 0..9 {
                parts.next();
            }
            if let Some(path) = parts.next() {
                e.changes.push(ChangeEntry {
                    rel: path.to_string(),
                    orig: None,
                    x: b'U',
                    y: b'U',
                });
                e.insert(repo_root, path, GitFileStatus::Conflict);
            }
        } else if let Some(path) = s.strip_prefix("? ") {
            e.changes.push(ChangeEntry {
                rel: path.to_string(),
                orig: None,
                x: b'?',
                y: b'?',
            });
            e.insert(repo_root, path, GitFileStatus::Untracked);
        } else if let Some(path) = s.strip_prefix("! ") {
            e.insert(repo_root, path, GitFileStatus::Ignored);
        }
    }

    RepoSnapshot {
        repo_root: repo_root.to_path_buf(),
        git_dir: git_dir.to_path_buf(),
        common_dir: common_dir.to_path_buf(),
        branch,
        detached,
        unborn,
        head_oid,
        dirty_count: e.dirty_count,
        files: e.files,
        dirs: e.dirs,
        changes: e.changes,
        upstream,
        ahead,
        behind,
        aliases: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_v2_parses_branch_unborn_detached_renames_conflicts_and_ignored() {
        let repo = Path::new("/tmp/repo");
        let gd = Path::new("/tmp/repo/.git");
        let mut raw = Vec::new();
        for tok in [
            "# branch.oid 0123456789abcdef0123456789abcdef01234567",
            "# branch.head main",
            "# branch.upstream origin/main",
            "# branch.ab +2 -1",
            "1 .M N... 100644 100644 100644 111 111 notes/mod.md",
            "1 A. N... 000000 100644 100644 000 111 notes/added.md",
            "1 .D N... 100644 100644 000000 111 000 notes/del.md",
            "2 R. N... 100644 100644 100644 111 111 R100 notes/new name.md",
            "notes/old name.md",
            "u UU N... 100644 100644 100644 100644 111 222 333 conflict/both.md",
            "? untracked dir/",
            "! secret/",
            "! tmp/ignored.tmp",
        ] {
            raw.extend_from_slice(tok.as_bytes());
            raw.push(0);
        }
        let snap = parse_porcelain_v2(repo, gd, gd, &raw);
        assert_eq!(snap.branch_display(), "main");
        assert!(!snap.detached && !snap.unborn);
        assert_eq!(
            (
                snap.upstream.as_deref(),
                snap.ahead,
                snap.behind,
                snap.sync_text().as_str()
            ),
            (Some("origin/main"), 2, 1, "ahead 2, behind 1")
        );
        assert_eq!(
            snap.head_oid.as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(snap.dirty_count, 6);
        assert_eq!(
            snap.status_of(&repo.join("notes/mod.md")),
            Some(GitFileStatus::Modified)
        );
        assert_eq!(
            snap.status_of(&repo.join("notes/added.md")),
            Some(GitFileStatus::Added)
        );
        assert_eq!(
            snap.status_of(&repo.join("notes/del.md")),
            Some(GitFileStatus::Deleted)
        );
        assert_eq!(
            snap.status_of(&repo.join("notes/new name.md")),
            Some(GitFileStatus::Modified)
        );
        assert_eq!(snap.status_of(&repo.join("notes/old name.md")), None);
        assert_eq!(
            snap.changes
                .iter()
                .map(|c| c.orig.as_deref())
                .collect::<Vec<_>>(),
            [None, None, None, Some("notes/old name.md"), None, None],
            "a rename keeps its old path"
        );
        assert_eq!(
            snap.status_of(&repo.join("conflict/both.md")),
            Some(GitFileStatus::Conflict)
        );
        assert_eq!(
            snap.status_of(&repo.join("untracked dir/child.md")),
            Some(GitFileStatus::Untracked)
        );
        assert_eq!(
            snap.status_of(&repo.join("secret/key.txt")),
            Some(GitFileStatus::Ignored)
        );
        assert_eq!(
            snap.status_of(&repo.join("tmp/ignored.tmp")),
            Some(GitFileStatus::Ignored)
        );
        assert_eq!(
            snap.status_of(&repo.join("notes")),
            Some(GitFileStatus::Modified)
        );
        assert_eq!(
            snap.status_of(&repo.join("conflict")),
            Some(GitFileStatus::Conflict)
        );
        assert_eq!(snap.status_of(repo), Some(GitFileStatus::Conflict));
        assert_eq!(snap.status_of(&repo.join("tmp")), None);

        let mut unborn_raw = Vec::new();
        for tok in ["# branch.oid (initial)", "# branch.head main"] {
            unborn_raw.extend_from_slice(tok.as_bytes());
            unborn_raw.push(0);
        }
        let unborn = parse_porcelain_v2(repo, gd, gd, &unborn_raw);
        assert!(unborn.unborn && !unborn.detached && unborn.head_oid.is_none());
        assert_eq!(unborn.branch_display(), "main");

        let mut det_raw = Vec::new();
        for tok in ["# branch.oid abcdef1234567890", "# branch.head (detached)"] {
            det_raw.extend_from_slice(tok.as_bytes());
            det_raw.push(0);
        }
        let det = parse_porcelain_v2(repo, gd, gd, &det_raw);
        assert!(det.detached && !det.unborn);
        assert_eq!(det.branch_display(), "HEAD (abcdef1)");
    }
}
