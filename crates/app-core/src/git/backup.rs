use super::discovery::posix_rel_to_path;
use super::process::{GIT_TIMEOUT, WRITE_TIMEOUT, capture, exec};
use crate::i18n::{fill, tr};
use rustc_hash::FxBuildHasher;
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

pub fn discard_backup_folder() -> PathBuf {
    iron_sheets_core::paths::AppDirs::discover()
        .cache
        .join("git-discard-backup")
}

const KEEP_BACKUPS: usize = 20;
const MAX_BACKUP_BYTES: u64 = 50 * 1024 * 1024;

fn backup_dir(base: &Path, repo: &Path) -> PathBuf {
    let h =
        FxBuildHasher.hash_one(std::path::absolute(repo).unwrap_or_else(|_| repo.to_path_buf()));
    base.join(format!("{h:016x}"))
}

fn repo_file(repo: &Path, rel: &str) -> Result<PathBuf, String> {
    let bad = rel.is_empty()
        || rel.split('/').any(|s| s == ".." || s.is_empty())
        || Path::new(rel).is_absolute()
        || rel.contains('\0');
    if bad {
        return Err(fill(
            tr("'{path}' is not a path inside the repository"),
            &[("path", rel)],
        ));
    }
    let mut p = repo.to_path_buf();
    for seg in rel.split('/') {
        p.push(seg);
        if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(fill(
                tr("{path} is reached through a symbolic link; use a terminal"),
                &[("path", rel)],
            ));
        }
    }
    Ok(p)
}

fn dir_size(d: &Path) -> u64 {
    std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            e.metadata().map_or(0, |m| {
                if m.is_dir() {
                    dir_size(&e.path())
                } else {
                    m.len()
                }
            })
        })
        .sum()
}

fn content_sig(p: &Path) -> String {
    match std::fs::read(p) {
        Ok(b) => format!("{:016x}", FxBuildHasher.hash_one(b)),
        Err(_) => "absent".into(),
    }
}

fn stamps_of(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

fn backup_files(base: &Path, repo: &Path, files: &[(&str, PathBuf)]) -> Result<PathBuf, String> {
    let dir = backup_dir(base, repo);
    std::fs::create_dir_all(&dir).map_err(|e| {
        fill(
            tr("could not make the backup folder: {error}"),
            &[("error", &e.to_string())],
        )
    })?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let newest = stamps_of(&dir)
        .last()
        .and_then(|p| p.file_name()?.to_str()?.parse::<u128>().ok());
    let stamp_dir = dir.join(format!("{:020}", newest.map_or(now, |n| now.max(n + 1))));
    for (rel, file) in files {
        let dest = posix_rel_to_path(&stamp_dir.join("files"), rel);
        let copied = dest
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::copy(file, &dest));
        if let Err(e) = copied {
            let _ = std::fs::remove_dir_all(&stamp_dir);
            return Err(fill(
                tr("could not back up {path}: {error}; nothing was discarded"),
                &[("path", rel), ("error", &e.to_string())],
            ));
        }
    }
    let mut stamps = stamps_of(&dir);
    let mut total: u64 = stamps.iter().map(|d| dir_size(d)).sum();
    while stamps.len() > 1 && (stamps.len() > KEEP_BACKUPS || total > MAX_BACKUP_BYTES) {
        let old = stamps.remove(0);
        total = total.saturating_sub(dir_size(&old));
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(stamp_dir)
}

fn backup_file(base: &Path, repo: &Path, rel: &str, file: &Path) -> Result<PathBuf, String> {
    let stamp_dir = backup_files(base, repo, &[(rel, file.to_path_buf())])?;
    Ok(posix_rel_to_path(&stamp_dir.join("files"), rel))
}

fn discard_folder(
    repo: &Path,
    rel: &str,
    base: &Path,
    git: &dyn Fn() -> Command,
) -> Result<String, String> {
    let list = |args: &[&str]| capture(git().args(args).arg("--").arg(rel), GIT_TIMEOUT);
    if !list(&["ls-files"])?.trim().is_empty() {
        return Err(fill(
            tr("{path} has files that Git tracks; discard them one by one"),
            &[("path", rel)],
        ));
    }
    let listed = list(&["ls-files", "--others", "--exclude-standard", "-z"])?;
    let mut files = Vec::new();
    let mut total = 0;
    for r in listed.split('\0').filter(|r| !r.is_empty()) {
        if r.ends_with('/') {
            return Err(fill(
                tr("{path} contains another Git repository; use a terminal"),
                &[("path", rel)],
            ));
        }
        let file = repo_file(repo, r)?;
        let Some(m) = std::fs::symlink_metadata(&file)
            .ok()
            .filter(std::fs::Metadata::is_file)
        else {
            return Err(fill(
                tr("{path} is not a regular file; use a terminal"),
                &[("path", r)],
            ));
        };
        total += m.len();
        if total > MAX_BACKUP_BYTES {
            return Err(fill(
                tr("{path} is over 50 MB, too large to back up; discard it in a terminal"),
                &[("path", rel)],
            ));
        }
        files.push((r, file));
    }
    if files.is_empty() {
        return Err(tr("That folder has no files to discard").into());
    }
    let stamp_dir = backup_files(base, repo, &files)?;
    let saved = stamp_dir.join("files");
    for (i, (r, file)) in files.iter().enumerate() {
        if let Err(e) = std::fs::remove_file(file) {
            let back = files[..i]
                .iter()
                .filter(|(r, file)| std::fs::copy(posix_rel_to_path(&saved, r), file).is_err())
                .count();
            if back > 0 {
                return Err(fill(
                    tr(
                        "could not delete {path}: {error}. Files already deleted could not be put back; their copies are in {backup}",
                    ),
                    &[
                        ("path", r),
                        ("error", &e.to_string()),
                        ("backup", &saved.display().to_string()),
                    ],
                ));
            }
            let _ = std::fs::remove_dir_all(&stamp_dir);
            return Err(fill(
                tr("could not delete {path}: {error}"),
                &[("path", r), ("error", &e.to_string())],
            ));
        }
    }
    let _ = std::fs::write(stamp_dir.join("after"), content_sig(&files[0].1));
    let folder = posix_rel_to_path(repo, rel);
    for (_, file) in &files {
        for dir in file
            .ancestors()
            .skip(1)
            .take_while(|d| d.starts_with(&folder))
        {
            let _ = std::fs::remove_dir(dir);
        }
    }
    Ok(fill(
        tr("Discarded {path}. Backup: {backup}"),
        &[
            ("path", rel),
            (
                "backup",
                &posix_rel_to_path(&saved, rel).display().to_string(),
            ),
        ],
    ))
}

pub(super) fn backup_stamp(text: &str, base: &Path) -> Option<String> {
    let path = Path::new(&text[text.find(&*base.to_string_lossy())?..]);
    path.strip_prefix(base)
        .ok()?
        .components()
        .nth(1)
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
}

pub(super) fn discard(
    repo: &Path,
    rel: &str,
    base: &Path,
    git: &dyn Fn() -> Command,
) -> Result<String, String> {
    let file = repo_file(repo, rel)?;
    let meta = std::fs::symlink_metadata(&file).ok();
    if let Some(m) = &meta {
        if m.is_dir() {
            return discard_folder(repo, rel, base, git);
        }
        if !m.is_file() {
            return Err(fill(
                tr("{path} is not a regular file; use a terminal"),
                &[("path", rel)],
            ));
        }
        if m.len() > MAX_BACKUP_BYTES {
            return Err(fill(
                tr("{path} is over 50 MB, too large to back up; discard it in a terminal"),
                &[("path", rel)],
            ));
        }
    }
    let tracked = !capture(git().args(["ls-files", "--"]).arg(rel), GIT_TIMEOUT)?
        .trim()
        .is_empty();
    let backup = meta
        .map(|_| backup_file(base, repo, rel, &file))
        .transpose()?;
    let result = if tracked {
        exec(
            git().args(["restore", "--worktree", "--"]).arg(rel),
            WRITE_TIMEOUT,
        )
        .map(|_| ())
    } else {
        std::fs::remove_file(&file).map_err(|e| e.to_string())
    };
    let stamp_dir = backup
        .as_ref()
        .and_then(|b| b.ancestors().nth(rel.split('/').count() + 1));
    if let Err(e) = result {
        if let Some(d) = stamp_dir {
            let _ = std::fs::remove_dir_all(d);
        }
        return Err(e);
    }
    if let Some(d) = stamp_dir {
        let _ = std::fs::write(d.join("after"), content_sig(&file));
    }
    Ok(match backup {
        Some(b) => fill(
            tr("Discarded {path}. Backup: {backup}"),
            &[("path", rel), ("backup", &b.display().to_string())],
        ),
        None => fill(tr("Discarded {path}"), &[("path", rel)]),
    })
}

pub(super) fn undo_discard(
    repo: &Path,
    base: &Path,
    stamp: Option<&str>,
) -> Result<String, String> {
    let dir = backup_dir(base, repo);
    let newest = match stamp {
        Some(s) if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) => {
            return Err(tr("Not a backup of this repository").into());
        }
        Some(s) => Some(dir.join(s)).filter(|p| p.is_dir()),
        None => stamps_of(&dir).pop(),
    };
    let Some(newest) = newest else {
        return Err(tr("No discarded file to restore").into());
    };
    let mut files = Vec::new();
    let mut todo = vec![newest.join("files")];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else {
                files.push(p);
            }
        }
    }
    if files.is_empty() {
        let _ = std::fs::remove_dir_all(&newest);
        return Err(tr("No discarded file to restore").into());
    }
    let after = std::fs::read_to_string(newest.join("after")).ok();
    let mut restore = Vec::new();
    let mut shown: Option<PathBuf> = None;
    for backup in &files {
        let under = backup
            .strip_prefix(newest.join("files"))
            .map_err(|e| e.to_string())?;
        let rel = under
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let target = repo_file(repo, &rel)?;
        let now = content_sig(&target);
        if after.as_ref().is_some_and(|a| *a != now) && now != content_sig(backup) {
            return Err(fill(
                tr(
                    "{path} changed since it was discarded; not overwriting it. The copy is {backup}",
                ),
                &[("path", &rel), ("backup", &backup.display().to_string())],
            ));
        }
        shown = Some(match shown {
            None => under.to_path_buf(),
            Some(s) => s
                .ancestors()
                .find(|a| under.starts_with(a))
                .map_or_else(PathBuf::new, Path::to_path_buf),
        });
        restore.push((rel, backup, target));
    }
    for (rel, backup, target) in &restore {
        target
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::copy(backup, target))
            .map_err(|e| {
                fill(
                    tr("could not restore {path}: {error}"),
                    &[("path", rel), ("error", &e.to_string())],
                )
            })?;
    }
    let _ = std::fs::remove_dir_all(&newest);
    let shown = shown
        .unwrap_or_default()
        .to_string_lossy()
        .replace('\\', "/");
    Ok(fill(tr("Restored {path}"), &[("path", &shown)]))
}

#[cfg(all(test, windows))]
mod folder_tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    fn git(repo: &Path) -> Command {
        let mut c = Command::new("git");
        c.current_dir(repo)
            .env("GIT_CONFIG_GLOBAL", "NUL")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        c
    }

    #[test]
    fn a_folder_discard_that_fails_loses_nothing_and_a_half_done_undo_can_be_repeated() {
        let tmp = tempfile::tempdir().unwrap();
        let (repo, base) = (tmp.path().join("repo"), tmp.path().join("backups"));
        std::fs::create_dir_all(repo.join("d")).unwrap();
        if !git(&repo)
            .args(["init", "-q"])
            .status()
            .is_ok_and(|s| s.success())
        {
            return;
        }
        let (a, b) = (repo.join("d/a.md"), repo.join("d/b.md"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let run = || discard(&repo, "d", &base, &|| git(&repo));

        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&b)
            .unwrap();
        let err = run().unwrap_err();
        assert!(err.contains("could not delete d/b.md"), "{err}");
        assert_eq!(std::fs::read(&a).unwrap(), b"a", "put back");
        assert!(stamps_of(&backup_dir(&base, &repo)).is_empty());
        drop(held);

        let big = repo.join("d/big.bin");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(MAX_BACKUP_BYTES + 1).unwrap();
        drop(f);
        assert!(run().unwrap_err().contains("50 MB"));
        assert!(a.exists() && b.exists() && big.exists());
        std::fs::remove_file(&big).unwrap();

        run().unwrap();
        assert!(!repo.join("d").exists());
        std::fs::create_dir_all(repo.join("d")).unwrap();
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "new").unwrap();
        let err = undo_discard(&repo, &base, None).unwrap_err();
        assert!(err.contains("d/b.md changed since"), "{err}");
        assert_eq!(std::fs::read(&b).unwrap(), b"new", "newer work stays");
        std::fs::remove_file(&b).unwrap();
        undo_discard(&repo, &base, None).unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), b"b");
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::git::process::git_cmd;
    use crate::git::safety::hooks_dir;
    use crate::git::test_util::*;

    #[cfg(unix)]
    fn discard_with(bin: &str, repo: &Path, rel: &str, base: &Path) -> Result<String, String> {
        let hooks = format!("core.hooksPath={}", hooks_dir().unwrap().display());
        let git = || {
            let mut c = git_cmd(bin, repo);
            c.args(["-c", &hooks, "--literal-pathspecs"]);
            c
        };
        discard(repo, rel, base, &git)
    }

    #[cfg(unix)]
    #[test]
    fn discard_backs_up_first_restores_and_undo_puts_it_back() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let (repo, base) = (tmp.path().join("repo"), tmp.path().join("backups"));
        new_repo(&bin, &repo, true);
        let odd: &[u8] = b"\xEF\xBB\xBFone\r\ntwo\r\n";
        for f in ["[x] a.md", "b.md", "gone.md"] {
            std::fs::write(repo.join(f), "orig\n").unwrap();
        }
        commit_all(&bin, &repo, "one");
        std::fs::write(repo.join("[x] a.md"), odd).unwrap();
        std::fs::write(repo.join("untracked.md"), "mine\n").unwrap();
        std::fs::remove_file(repo.join("gone.md")).unwrap();

        let msg = discard_with(&bin, &repo, "[x] a.md", &base).unwrap();
        assert_eq!(
            std::fs::read_to_string(repo.join("[x] a.md")).unwrap(),
            "orig\n",
            "a literal path, back to HEAD"
        );
        let backup = msg.split("Backup: ").nth(1).unwrap();
        assert!(
            Path::new(backup).starts_with(&base) && !Path::new(backup).starts_with(&repo),
            "outside the repo: {backup}"
        );
        assert_eq!(std::fs::read(backup).unwrap(), odd);
        discard_with(&bin, &repo, "untracked.md", &base).unwrap();
        assert!(!repo.join("untracked.md").exists());
        assert_eq!(
            discard_with(&bin, &repo, "gone.md", &base),
            Ok("Discarded gone.md".into()),
            "a deleted file needs no backup"
        );
        assert!(repo.join("gone.md").exists());
        assert!(changes(&bin, &repo).is_empty());

        assert_eq!(
            undo_discard(&repo, &base, None),
            Ok("Restored untracked.md".into())
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("untracked.md")).unwrap(),
            "mine\n"
        );
        assert_eq!(
            undo_discard(&repo, &base, None),
            Ok("Restored [x] a.md".into())
        );
        assert_eq!(std::fs::read(repo.join("[x] a.md")).unwrap(), odd);
        assert_eq!(
            undo_discard(&repo, &base, None),
            Err("No discarded file to restore".into())
        );

        std::fs::create_dir_all(repo.join("dir")).unwrap();
        assert!(
            discard_with(&bin, &repo, "dir", &base)
                .unwrap_err()
                .contains("folder")
        );
        assert!(
            discard_with(&bin, &repo, "../x", &base)
                .unwrap_err()
                .contains("not a path inside")
        );
        assert!(discard_with(&bin, &repo, "/etc/passwd", &base).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn discard_failure_keeps_no_backup_and_old_backups_are_pruned() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let (repo, base) = (tmp.path().join("repo"), tmp.path().join("backups"));
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("a.md"), "x\n").unwrap();
        commit_all(&bin, &repo, "one");
        g(&bin, &repo, &["checkout", "-q", "-b", "side"]);
        std::fs::write(repo.join("a.md"), "side\n").unwrap();
        commit_all(&bin, &repo, "side");
        g(&bin, &repo, &["checkout", "-q", "main"]);
        std::fs::write(repo.join("a.md"), "main\n").unwrap();
        commit_all(&bin, &repo, "main");
        let _ = Command::new(&bin)
            .current_dir(&repo)
            .args(["merge", "side"])
            .output();
        assert!(discard_with(&bin, &repo, "a.md", &base).is_err());
        assert!(
            std::fs::read_to_string(repo.join("a.md"))
                .unwrap()
                .contains("<<<<<<<")
        );
        assert_eq!(
            undo_discard(&repo, &base, None),
            Err("No discarded file to restore".into())
        );

        g(&bin, &repo, &["merge", "--abort"]);
        for i in 0..(KEEP_BACKUPS + 5) {
            std::fs::write(repo.join("a.md"), format!("edit {i}\n")).unwrap();
            discard_with(&bin, &repo, "a.md", &base).unwrap();
        }
        assert_eq!(
            std::fs::read_dir(backup_dir(&base, &repo)).unwrap().count(),
            KEEP_BACKUPS
        );
        assert_eq!(undo_discard(&repo, &base, None), Ok("Restored a.md".into()));
        assert_eq!(
            std::fs::read_to_string(repo.join("a.md")).unwrap(),
            format!("edit {}\n", KEEP_BACKUPS + 4),
            "the newest backup comes back first"
        );
    }

    #[cfg(unix)]
    #[test]
    fn discard_refuses_links_special_files_and_symlinked_parents_and_undo_keeps_newer_edits() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let (repo, base, outside) = (
            tmp.path().join("repo"),
            tmp.path().join("backups"),
            tmp.path().join("outside"),
        );
        new_repo(&bin, &repo, true);
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret"), "secret\n").unwrap();
        std::fs::write(repo.join("a.md"), "one\n").unwrap();
        commit_all(&bin, &repo, "one");

        symlink("/dev/zero", repo.join("zero")).unwrap();
        symlink(&outside, repo.join("linked")).unwrap();
        let fifo = repo.join("fifo");
        assert!(
            Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        for rel in ["zero", "fifo", "linked/secret"] {
            let err = discard_with(&bin, &repo, rel, &base).unwrap_err();
            assert!(
                err.contains("not a regular file") || err.contains("symbolic link"),
                "{rel}: {err}"
            );
        }
        assert_eq!(
            std::fs::read_to_string(outside.join("secret")).unwrap(),
            "secret\n"
        );
        assert!(!base.exists(), "no backup was made");
        assert!(
            repo_file(&repo, "linked/new.md").is_err(),
            "undo would write through the link too"
        );

        std::fs::write(repo.join("a.md"), "first edit\n").unwrap();
        let m1 = discard_with(&bin, &repo, "a.md", &base).unwrap();
        std::fs::write(repo.join("a.md"), "second edit\n").unwrap();
        discard_with(&bin, &repo, "a.md", &base).unwrap();
        let s1 = backup_stamp(&m1, &base).unwrap();
        assert_eq!(
            undo_discard(&repo, &base, Some(&s1)),
            Ok("Restored a.md".into()),
            "the first discard's backup, not the newest"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("a.md")).unwrap(),
            "first edit\n"
        );
        std::fs::write(repo.join("a.md"), "typed after\n").unwrap();
        let err = undo_discard(&repo, &base, None).unwrap_err();
        assert!(
            err.contains("changed since") && err.contains("backups"),
            "{err}"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("a.md")).unwrap(),
            "typed after\n"
        );
        assert!(undo_discard(&repo, &base, Some("../x")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn backup_stamps_keep_creation_order_when_the_clock_steps_back() {
        let tmp = tempfile::tempdir().unwrap();
        let (repo, base) = (tmp.path().join("repo"), tmp.path().join("b"));
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("f"), "x").unwrap();
        let dir = backup_dir(&base, &repo);
        std::fs::create_dir_all(dir.join(format!("{:020}", u128::from(u64::MAX)))).unwrap();
        let b = backup_file(&base, &repo, "f", &repo.join("f")).unwrap();
        let newest = stamps_of(&dir).pop().unwrap();
        assert!(
            b.starts_with(&newest)
                && newest
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .parse::<u128>()
                    .unwrap()
                    > u128::from(u64::MAX),
            "the new stamp sorts last"
        );
    }
}
