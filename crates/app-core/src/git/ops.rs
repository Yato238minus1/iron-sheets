use super::MAX_DIFF_BYTES;
use super::backup::{discard, discard_backup_folder, undo_discard};
use super::discovery::has_dot_git_ancestor;
use super::model::{DiffMark, GitOp};
use super::process::{
    GIT_TIMEOUT, NET_TIMEOUT, WRITE_TIMEOUT, capture, capture_with, error_line, exec, git_cmd,
    output, run,
};
use super::safety::{
    config_refusal, filter_overrides, hooks_dir, non_option, remote_name_error, remote_url_error,
};
use crate::i18n::{fill, tr};
use std::io;
use std::path::Path;
use std::process::Command;

pub(super) fn identity_args(name: &str, email: &str) -> Vec<String> {
    [("user.name", name), ("user.email", email)]
        .into_iter()
        .map(|(k, v)| (k, v.trim().replace(char::is_control, "")))
        .filter(|(_, v)| !v.is_empty())
        .flat_map(|(k, v)| ["-c".to_string(), format!("{k}={v}")])
        .collect()
}

fn with_identity(c: &mut Command, ident: &[String]) {
    c.args(ident);
    for (key, vars) in [
        ("user.name=", ["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME"]),
        ("user.email=", ["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"]),
    ] {
        if ident.iter().any(|a| a.starts_with(key)) {
            for v in vars {
                c.env_remove(v);
            }
        }
    }
}

fn identity_error(git_bin: &str, repo: &Path, ident: &[String]) -> Option<String> {
    ["user.name", "user.email"].into_iter().find(|key| {
        let mut c = git_cmd(git_bin, repo);
        with_identity(&mut c, ident);
        !output(c.args(["config", "--get", key])).is_ok_and(|o| o.status.success() && !o.stdout.trim_ascii().is_empty())
    })
    .map(|key| {
        fill(tr("Git does not know who you are ({key} is not set). Run in a terminal: git config --global user.name \"Your Name\" and git config --global user.email you@example.com"), &[("key", key)])
    })
}

fn commit_filters(git_bin: &str, repo: &Path, ident: &[String]) -> Result<Vec<String>, String> {
    if let Some(e) = identity_error(git_bin, repo, ident) {
        return Err(e);
    }
    filter_overrides(git_bin, repo).map_err(|e| e.to_string())
}

fn check(refusal: Option<&'static str>) -> Result<(), String> {
    refusal.map_or(Ok(()), |e| Err(e.to_string()))
}

fn init(git_bin: &str, repo: &Path) -> Result<String, String> {
    if has_dot_git_ancestor(repo)
        || output(git_cmd(git_bin, repo).args(["rev-parse", "--git-dir"]))
            .is_ok_and(|o| o.status.success())
    {
        return Err(tr("This folder is already in a Git repository").into());
    }
    let template = format!("--template={}", hooks_dir()?.display());
    exec(
        git_cmd(git_bin, repo).args(["init", &template]),
        WRITE_TIMEOUT,
    )
}

#[cfg(test)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(super) fn run_op(git_bin: &str, repo: &Path, op: &GitOp) -> Result<String, String> {
    run_op_as(git_bin, repo, op, &[])
}

pub(super) fn run_op_as(
    git_bin: &str,
    repo: &Path,
    op: &GitOp,
    ident: &[String],
) -> Result<String, String> {
    if matches!(op, GitOp::Init) {
        return init(git_bin, repo);
    }
    if let Some(e) = config_refusal(git_bin, repo) {
        return Err(e);
    }
    let hooks = format!("core.hooksPath={}", hooks_dir()?.display());
    let git = || {
        let mut c = git_cmd(git_bin, repo);
        with_identity(&mut c, ident);
        c.args(["-c", &hooks, "--literal-pathspecs"]);
        c
    };
    let stash_git = || {
        let mut c = git_cmd(git_bin, repo);
        with_identity(&mut c, ident);
        c.args(["-c", &hooks]);
        c
    };
    let net = || {
        let mut c = git();
        c.env("GIT_ALLOW_PROTOCOL", "file:git:http:https:ssh");
        c
    };
    match op {
        GitOp::Stage(rel) => exec(git().args(["add", "--"]).arg(rel), WRITE_TIMEOUT)
            .map(|_| fill(tr("Staged {path}"), &[("path", rel)])),
        GitOp::StageAll => {
            let others = capture(
                git().args(["ls-files", "--others", "--exclude-standard", "-z"]),
                WRITE_TIMEOUT,
            )?;
            let inner_repos = others.split('\0').filter(|p| p.ends_with('/'));
            let mut add = stash_git();
            add.args(["add", "-A", "--", "."])
                .args(inner_repos.map(|p| format!(":(exclude,literal){p}")));
            exec(&mut add, WRITE_TIMEOUT).map(|_| tr("Staged all changes").into())
        }
        GitOp::Unstage { rel, orig } => {
            let filters = filter_overrides(git_bin, repo).map_err(|e| e.to_string())?;
            exec(
                git()
                    .args(filters)
                    .args(["reset", "-q", "--"])
                    .arg(rel)
                    .args(orig),
                WRITE_TIMEOUT,
            )
            .map(|_| fill(tr("Unstaged {path}"), &[("path", rel)]))
        }
        GitOp::Commit(msg) | GitOp::Amend(msg) => {
            let filters = commit_filters(git_bin, repo, ident)?;
            let mut c = git();
            c.args(filters)
                .args(["commit", "--no-gpg-sign", "--no-verify"]);
            if matches!(op, GitOp::Amend(_)) {
                c.arg("--amend");
            }
            exec(c.arg("-m").arg(msg), WRITE_TIMEOUT)
        }
        GitOp::StashSave { message, untracked } => stash_save(
            &stash_git,
            commit_filters(git_bin, repo, ident)?,
            message,
            *untracked,
        ),
        GitOp::StashApply { index, oid } => stash_apply(&stash_git, "apply", *index, oid),
        GitOp::StashPop { index, oid } => stash_apply(&stash_git, "pop", *index, oid),
        GitOp::StashDrop { index, oid } => {
            let r = stash_ref(&stash_git, *index, oid)?;
            exec(
                stash_git().args(["stash", "drop", "--quiet"]).arg(r),
                WRITE_TIMEOUT,
            )
            .map(|_| tr("Dropped the stash").into())
        }
        GitOp::Push => exec(net().arg("push"), NET_TIMEOUT).map(|_| tr("Pushed").into()),
        GitOp::Pull => exec(
            net().args([
                "-c",
                "merge.verifySignatures=false",
                "-c",
                "pull.rebase=false",
                "pull",
                "--ff-only",
                "--no-recurse-submodules",
            ]),
            NET_TIMEOUT,
        ),
        GitOp::Fetch(remote) => fetch(&net, remote.as_deref()),
        GitOp::Discard(rel) => discard(repo, rel, &discard_backup_folder(), &git),
        GitOp::UndoDiscard(stamp) => undo_discard(repo, &discard_backup_folder(), stamp.as_deref()),
        GitOp::Switch(name) => {
            switch(&git, name).map(|_| fill(tr("Switched to {branch}"), &[("branch", name)]))
        }
        GitOp::StashSwitch { branch, untracked } => {
            let name = non_option(branch)?;
            stash_save(
                &stash_git,
                commit_filters(git_bin, repo, ident)?,
                &format!("Before switching to {name}"),
                *untracked,
            )?;
            let kept = |why: String, error: &str| {
                fill(
                    tr("{error}; your changes stay in the stash: {why}"),
                    &[("error", error), ("why", &why)],
                )
            };
            let oid = capture(
                stash_git().args(["rev-parse", "--verify", "--quiet", "stash@{0}"]),
                GIT_TIMEOUT,
            )
            .map_err(|why| kept(why, tr("The switch did not run")))?;
            let done = if *untracked {
                tr("Stashed your changes, untracked files too, and switched to {branch}")
            } else {
                tr("Stashed your changes and switched to {branch}")
            };
            match switch(&git, name) {
                Ok(_) => Ok(fill(done, &[("branch", name)])),
                Err(e) => {
                    let back = stash_ref(&stash_git, 0, oid.trim()).and_then(|r| {
                        exec(
                            stash_git()
                                .args(["stash", "pop", "--index", "--quiet"])
                                .arg(r),
                            WRITE_TIMEOUT,
                        )
                    });
                    match back {
                        Ok(_)
                            if !*untracked
                                && (e.contains("would be overwritten")
                                    || e.contains("would be removed")) =>
                        {
                            run_op_as(
                                git_bin,
                                repo,
                                &GitOp::StashSwitch {
                                    branch: branch.clone(),
                                    untracked: true,
                                },
                                ident,
                            )
                        }
                        Ok(_) => Err(fill(tr("{error}; your changes are back"), &[("error", &e)])),
                        Err(p) => Err(kept(p, &e)),
                    }
                }
            }
        }
        GitOp::NewBranch(name) => {
            exec(
                git()
                    .args(["check-ref-format", "--branch"])
                    .arg(non_option(name)?),
                GIT_TIMEOUT,
            )?;
            exec(
                git()
                    .args(["switch", "--no-recurse-submodules", "-c"])
                    .arg(name),
                WRITE_TIMEOUT,
            )
            .map(|_| fill(tr("Created and switched to {branch}"), &[("branch", name)]))
        }
        GitOp::DeleteBranch(name) => exec(
            git().args(["branch", "-d", "--"]).arg(non_option(name)?),
            WRITE_TIMEOUT,
        )
        .map(|_| fill(tr("Deleted branch {branch}"), &[("branch", name)])),
        GitOp::RemoteAdd { name, url } => {
            check(remote_name_error(name))?;
            check(remote_url_error(url))?;
            exec(
                git()
                    .args(["remote", "add", "--"])
                    .arg(name)
                    .arg(url.trim()),
                WRITE_TIMEOUT,
            )
            .map(|_| fill(tr("Added remote {remote}"), &[("remote", name)]))
        }
        GitOp::RemoteRemove(name) => exec(
            git()
                .args(["remote", "remove", "--"])
                .arg(non_option(name)?),
            WRITE_TIMEOUT,
        )
        .map(|_| fill(tr("Removed remote {remote}"), &[("remote", name)])),
        GitOp::RemoteRename { from, to } => {
            check(remote_name_error(to))?;
            exec(
                git()
                    .args(["remote", "rename", "--"])
                    .arg(non_option(from)?)
                    .arg(to),
                WRITE_TIMEOUT,
            )
            .map(|_| {
                fill(
                    tr("Renamed remote {from} to {to}"),
                    &[("from", from), ("to", to)],
                )
            })
        }
        GitOp::Hunk {
            rel,
            orig,
            mark,
            text,
            stage,
        } => hunk_op(&git, rel, orig.as_deref(), mark, text, *stage),
        GitOp::Init => Err(tr("Init runs before the repository checks").into()),
    }
}

fn switch(git: &dyn Fn() -> Command, name: &str) -> Result<String, String> {
    exec(
        git()
            .args(["switch", "--no-guess", "--no-recurse-submodules", "--"])
            .arg(non_option(name)?),
        WRITE_TIMEOUT,
    )
}

fn stash_save(
    git: &dyn Fn() -> Command,
    filters: Vec<String>,
    message: &str,
    untracked: bool,
) -> Result<String, String> {
    let mut c = git();
    c.args(filters).args(["stash", "push"]);
    if untracked {
        c.arg("-u");
    }
    if !message.trim().is_empty() {
        c.arg("-m").arg(message.trim());
    }
    exec(&mut c, WRITE_TIMEOUT).and_then(|l| {
        if l.starts_with("No local changes") {
            Err(tr("No local changes to stash").into())
        } else {
            Ok(l)
        }
    })
}

fn fetch(net: &dyn Fn() -> Command, remote: Option<&str>) -> Result<String, String> {
    let mut c = net();
    c.args(["fetch", "--no-recurse-submodules"]);
    match remote {
        Some(r) => c.arg("--").arg(non_option(r)?),
        None => c.arg("--all"),
    };
    exec(&mut c, NET_TIMEOUT).map(|_| tr("Fetched").into())
}

fn stash_ref(git: &dyn Fn() -> Command, index: usize, oid: &str) -> Result<String, String> {
    let r = format!("stash@{{{index}}}");
    match capture(
        git().args(["rev-parse", "--verify", "--quiet"]).arg(&r),
        GIT_TIMEOUT,
    ) {
        Ok(cur) if cur.trim() == oid => Ok(r),
        _ => Err(tr("The stash list changed: reopen it").into()),
    }
}

fn stash_apply(
    git: &dyn Fn() -> Command,
    verb: &str,
    index: usize,
    oid: &str,
) -> Result<String, String> {
    let r = stash_ref(git, index, oid)?;
    let target = if verb == "apply" { oid } else { &r };
    let o = match run(git().args(["stash", verb]).arg(target), WRITE_TIMEOUT, true) {
        Ok(o) => o,
        Err(e) if e.kind() == io::ErrorKind::TimedOut => {
            return Err(tr("git timed out; check the working tree").into());
        }
        Err(e) => return Err(e.to_string()),
    };
    let out = String::from_utf8_lossy(&o.stdout);
    if o.status.success() {
        return Ok(if verb == "pop" {
            tr("Applied and dropped the stash")
        } else {
            tr("Applied the stash")
        }
        .into());
    }
    let err = String::from_utf8_lossy(&o.stderr);
    let mut why = out
        .lines()
        .find(|l| l.starts_with("CONFLICT"))
        .map_or_else(|| error_line(&o), str::to_string);
    if why.ends_with(':') {
        let file = err
            .lines()
            .skip_while(|l| l.trim() != why)
            .nth(1)
            .map(str::trim)
            .filter(|f| !f.is_empty());
        why = file.map_or_else(
            || why.trim_end_matches(':').to_string(),
            |f| format!("{} {f}", why.trim_end_matches(':')),
        );
    }
    Err(fill(tr("{why}. The stash is kept"), &[("why", &why)]))
}

pub(super) fn blob(git: &dyn Fn() -> Command, spec: &str) -> Result<Vec<u8>, String> {
    let o = run(git().args(["cat-file", "blob", spec]), GIT_TIMEOUT, true)
        .map_err(|e| e.to_string())?;
    match (o.status.success(), o.stdout.len() > MAX_DIFF_BYTES) {
        (false, _) => Err(error_line(&o)),
        (_, true) => {
            Err(tr("This note is too large for hunk staging; stage the whole file").into())
        }
        _ => Ok(o.stdout),
    }
}

fn hunk_op(
    git: &dyn Fn() -> Command,
    rel: &str,
    orig: Option<&str>,
    mark: &DiffMark,
    text: &str,
    stage: bool,
) -> Result<String, String> {
    use crate::git_hunks::{FileStyle, stage_blob, unstage_blob};
    if text.len() > MAX_DIFF_BYTES {
        return Err(tr("This note is too large for hunk staging; stage the whole file").into());
    }
    let listing = capture(
        git().args(["ls-files", "-s", "-z", "--"]).arg(rel),
        GIT_TIMEOUT,
    )?;
    let mut entries = listing.split('\0').filter(|e| !e.is_empty());
    let (Some(entry), None) = (entries.next(), entries.next()) else {
        return Err(tr("This file is not in the index, or it has conflicts").into());
    };
    let mut meta = entry.split_once('\t').map_or("", |(m, _)| m).split(' ');
    let (Some(mode @ ("100644" | "100755")), Some(oid), Some("0")) =
        (meta.next(), meta.next(), meta.next())
    else {
        return Err(tr("Only regular files that are not in conflict can be staged by hunk").into());
    };
    let index = blob(git, oid)?;
    let in_head = format!("HEAD:{}", orig.unwrap_or(rel));
    let new = if stage {
        let head = blob(git, &in_head).ok();
        stage_blob(&index, head.as_deref(), text, FileStyle::of(&index), mark)?
    } else {
        let head = blob(git, &in_head).map_err(|_| {
            tr("This file is not in the last commit: unstage the whole file").to_string()
        })?;
        unstage_blob(&index, &head, text, mark)?
    };
    let new_oid = capture_with(
        git().args(["hash-object", "-w", "--stdin", "--no-filters"]),
        WRITE_TIMEOUT,
        Some(new),
    )?;
    exec(
        git()
            .args(["update-index", "--cacheinfo", mode])
            .arg(new_oid.trim())
            .arg(rel),
        WRITE_TIMEOUT,
    )?;
    Ok(fill(
        if stage {
            tr("Staged hunk in {path}")
        } else {
            tr("Unstaged hunk in {path}")
        },
        &[("path", rel)],
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::git::diff::diff_lines;
    use crate::git::discovery::scan_roots;
    use crate::git::lists::{list_branches, list_remotes, list_stashes};
    use crate::git::model::{Branch, DiffKind, RemoteInfo};
    use crate::git::safety::risky_key;
    use crate::git::test_util::*;
    use std::io::Write;
    use std::process::Stdio;

    #[cfg(unix)]
    #[test]
    fn stage_unstage_commit_on_an_unborn_repo_and_odd_names() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("[x] a.md"), "one\n").unwrap();
        std::fs::write(repo.join("b.md"), "two\n").unwrap();

        assert_eq!(
            changes(&bin, &repo),
            [
                ("[x] a.md".into(), false, true),
                ("b.md".into(), false, true)
            ]
        );
        run_op(&bin, &repo, &GitOp::Stage("[x] a.md".into())).unwrap();
        assert_eq!(
            changes(&bin, &repo)[0],
            ("[x] a.md".into(), true, false),
            "a literal pathspec, not a glob"
        );
        run_op(
            &bin,
            &repo,
            &GitOp::Unstage {
                rel: "[x] a.md".into(),
                orig: None,
            },
        )
        .unwrap();
        assert_eq!(
            changes(&bin, &repo)[0],
            ("[x] a.md".into(), false, true),
            "unstaging works before the first commit"
        );

        run_op(&bin, &repo, &GitOp::StageAll).unwrap();
        let line = run_op(&bin, &repo, &GitOp::Commit("-first\n\nbody".into())).unwrap();
        assert!(line.starts_with("[main"), "{line}");
        assert_eq!(
            g(&bin, &repo, &["log", "-1", "--format=%B"]).trim(),
            "-first\n\nbody"
        );
        assert!(changes(&bin, &repo).is_empty());
        assert_eq!(
            run_op(&bin, &repo, &GitOp::Commit("again".into())),
            Err("Nothing staged to commit".into())
        );

        std::fs::write(repo.join("b.md"), "two\nthree\n").unwrap();
        run_op(&bin, &repo, &GitOp::Stage("b.md".into())).unwrap();
        std::fs::write(repo.join("b.md"), "two\nthree\nfour\n").unwrap();
        assert_eq!(changes(&bin, &repo), [("b.md".into(), true, true)]);
    }

    #[cfg(unix)]
    #[test]
    fn unstaging_a_rename_unstages_both_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("old.md"), "same text\n").unwrap();
        commit_all(&bin, &repo, "c");
        g(&bin, &repo, &["mv", "old.md", "new.md"]);
        let mut latched = false;
        let snap = scan_roots(
            &bin,
            std::slice::from_ref(&repo),
            &Default::default(),
            &[],
            None,
            &mut latched,
        );
        let entry = &snap.repos[0].changes[0];
        assert_eq!(
            (entry.rel.as_str(), entry.orig.as_deref(), entry.x),
            ("new.md", Some("old.md"), b'R')
        );
        run_op(
            &bin,
            &repo,
            &GitOp::Unstage {
                rel: "new.md".into(),
                orig: Some("old.md".into()),
            },
        )
        .unwrap();
        assert_eq!(
            changes(&bin, &repo),
            [
                ("old.md".into(), false, true),
                ("new.md".into(), false, true)
            ],
            "nothing stays staged"
        );
    }

    #[cfg(unix)]
    #[test]
    fn commit_is_refused_without_identity_and_never_runs_repo_hooks() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, false);
        std::fs::write(repo.join("a.md"), "x\n").unwrap();
        run_op(&bin, &repo, &GitOp::StageAll).unwrap();
        let err = run_op(&bin, &repo, &GitOp::Commit("msg".into())).unwrap_err();
        assert!(
            err.contains("user.name") && err.contains("git config --global"),
            "{err}"
        );
        assert!(
            Command::new(&bin)
                .current_dir(&repo)
                .args(["rev-parse", "--verify", "HEAD"])
                .output()
                .unwrap()
                .status
                .code()
                != Some(0),
            "nothing was committed"
        );
        let cfg = Command::new(&bin)
            .current_dir(&repo)
            .args(["config", "--get", "user.name"])
            .output()
            .unwrap();
        assert!(cfg.stdout.is_empty(), "we never set the identity");

        g(&bin, &repo, &["config", "user.name", "T"]);
        let err = run_op(&bin, &repo, &GitOp::Commit("msg".into())).unwrap_err();
        assert!(err.contains("user.email"), "{err}");
        g(&bin, &repo, &["config", "user.email", "t@example.com"]);
        let marker = tmp.path().join("hook-ran");
        let hook = repo.join(".git/hooks/pre-commit");
        std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        run_op(&bin, &repo, &GitOp::Commit("msg".into())).unwrap();
        assert!(!marker.exists(), "a hook from the repo ran");
    }

    #[test]
    fn identity_args_skip_empty_fields_and_strip_control_characters() {
        assert!(identity_args(" ", "").is_empty());
        assert_eq!(identity_args(" Ann\nB ", ""), ["-c", "user.name=AnnB"]);
        assert_eq!(
            identity_args("Ann", "a@x.org"),
            ["-c", "user.name=Ann", "-c", "user.email=a@x.org"]
        );
    }

    #[test]
    fn the_app_identity_drops_only_the_matching_author_env_vars() {
        let mut c = Command::new("git");
        c.env("GIT_AUTHOR_NAME", "Env")
            .env("GIT_AUTHOR_EMAIL", "env@x.org");
        with_identity(&mut c, &identity_args("Ann", ""));
        let envs: Vec<_> = c.get_envs().collect();
        assert!(envs.contains(&(std::ffi::OsStr::new("GIT_AUTHOR_NAME"), None)));
        assert!(envs.contains(&(std::ffi::OsStr::new("GIT_COMMITTER_NAME"), None)));
        assert!(envs.contains(&(
            std::ffi::OsStr::new("GIT_AUTHOR_EMAIL"),
            Some(std::ffi::OsStr::new("env@x.org"))
        )));
    }

    #[cfg(unix)]
    #[test]
    fn commit_uses_the_app_identity_without_writing_any_git_config() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, false);
        std::fs::write(repo.join("a.md"), "x\n").unwrap();
        run_op(&bin, &repo, &GitOp::StageAll).unwrap();
        let half = identity_args("", "ann@example.com");
        let err = run_op_as(&bin, &repo, &GitOp::Commit("m".into()), &half).unwrap_err();
        assert!(err.contains("user.name"), "{err}");
        let ident = identity_args("Ann Example", "ann@example.com");
        run_op_as(&bin, &repo, &GitOp::Commit("m".into()), &ident).unwrap();
        assert_eq!(
            g(&bin, &repo, &["log", "-1", "--format=%an <%ae>|%cn <%ce>"]).trim(),
            "Ann Example <ann@example.com>|Ann Example <ann@example.com>"
        );
        std::fs::write(repo.join("a.md"), "y\n").unwrap();
        run_op_as(
            &bin,
            &repo,
            &GitOp::StashSave {
                message: String::new(),
                untracked: false,
            },
            &ident,
        )
        .unwrap();
        let cfg = std::fs::read_to_string(repo.join(".git/config")).unwrap();
        assert!(!cfg.contains("Ann"), "{cfg}");
    }

    #[cfg(unix)]
    #[test]
    fn staging_refuses_a_clean_filter_from_the_repo_config() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("a.md"), "x\n").unwrap();
        g(
            &bin,
            &repo,
            &["config", "filter.evil.clean", "touch pwned; cat"],
        );
        let err = run_op(&bin, &repo, &GitOp::Stage("a.md".into())).unwrap_err();
        assert!(err.contains("filter.evil.clean"), "{err}");
        assert!(run_op(&bin, &repo, &GitOp::StageAll).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn stage_all_leaves_repositories_inside_the_folder_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("a.md"), "x\n").unwrap();
        std::fs::write(repo.join("old.md"), "x\n").unwrap();
        g(&bin, &repo, &["add", "old.md"]);
        g(&bin, &repo, &["commit", "-qm", "c"]);
        std::fs::remove_file(repo.join("old.md")).unwrap();
        for (inner, commit) in [("sub/[x] *in", true), ("empty", false)] {
            let dir = repo.join(inner);
            new_repo(&bin, &dir, true);
            std::fs::write(dir.join("n.md"), "1\n").unwrap();
            if commit {
                g(&bin, &dir, &["add", "."]);
                g(&bin, &dir, &["commit", "-qm", "c"]);
            }
        }
        std::fs::write(repo.join("sub/b.md"), "x\n").unwrap();
        run_op(&bin, &repo, &GitOp::StageAll).unwrap();
        let staged = g(&bin, &repo, &["ls-files"]);
        assert_eq!(staged.lines().collect::<Vec<_>>(), ["a.md", "sub/b.md"]);
    }

    #[cfg(unix)]
    #[test]
    fn push_and_pull_against_a_local_bare_repo_report_git_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let bare = tmp.path().join("remote.git");
        std::fs::create_dir_all(&bare).unwrap();
        g(&bin, &bare, &["init", "--bare", "-b", "main"]);
        let a = tmp.path().join("a");
        new_repo(&bin, &a, true);
        std::fs::write(a.join("n.md"), "1\n").unwrap();
        run_op(&bin, &a, &GitOp::StageAll).unwrap();
        run_op(&bin, &a, &GitOp::Commit("one".into())).unwrap();
        g(
            &bin,
            &a,
            &["remote", "add", "origin", bare.to_str().unwrap()],
        );
        let err = run_op(&bin, &a, &GitOp::Push).unwrap_err();
        assert!(
            err.starts_with("fatal:") && err.contains("upstream"),
            "first error line of git: {err}"
        );
        g(&bin, &a, &["push", "-u", "origin", "main"]);

        let b = tmp.path().join("b");
        g(
            &bin,
            tmp.path(),
            &["clone", bare.to_str().unwrap(), b.to_str().unwrap()],
        );
        g(&bin, &b, &["config", "user.name", "B"]);
        g(&bin, &b, &["config", "user.email", "b@example.com"]);
        std::fs::write(a.join("n.md"), "1\n2\n").unwrap();
        run_op(&bin, &a, &GitOp::StageAll).unwrap();
        run_op(&bin, &a, &GitOp::Commit("two".into())).unwrap();
        assert_eq!(run_op(&bin, &a, &GitOp::Push), Ok("Pushed".into()));
        run_op(&bin, &b, &GitOp::Pull).unwrap();
        assert_eq!(std::fs::read_to_string(b.join("n.md")).unwrap(), "1\n2\n");
        assert_eq!(
            run_op(&bin, &b, &GitOp::Pull),
            Ok("Already up to date.".into())
        );

        std::fs::write(a.join("a-only.md"), "a\n").unwrap();
        run_op(&bin, &a, &GitOp::StageAll).unwrap();
        run_op(&bin, &a, &GitOp::Commit("a".into())).unwrap();
        run_op(&bin, &a, &GitOp::Push).unwrap();
        std::fs::write(b.join("b-only.md"), "b\n").unwrap();
        run_op(&bin, &b, &GitOp::StageAll).unwrap();
        run_op(&bin, &b, &GitOp::Commit("b".into())).unwrap();
        let err = run_op(&bin, &b, &GitOp::Pull).unwrap_err();
        assert!(
            err.starts_with("fatal:") && err.contains("fast-forward"),
            "{err}"
        );
        let err = run_op(&bin, &b, &GitOp::Push).unwrap_err();
        assert!(
            err.starts_with("error:") && err.contains("failed to push"),
            "{err}"
        );

        g(
            &bin,
            &b,
            &[
                "remote",
                "set-url",
                "origin",
                tmp.path().join("missing.git").to_str().unwrap(),
            ],
        );
        assert!(
            run_op(&bin, &b, &GitOp::Pull)
                .unwrap_err()
                .starts_with("fatal:")
        );
    }

    #[cfg(unix)]
    #[test]
    fn init_makes_a_repo_with_no_template_hooks_and_refuses_inside_one() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let dir = tmp.path().join("notes");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let line = run_op(&bin, &dir, &GitOp::Init).unwrap();
        assert!(
            line.starts_with("Initialized empty Git repository"),
            "{line}"
        );
        assert!(dir.join(".git/HEAD").exists());
        assert_eq!(
            std::fs::read_dir(dir.join(".git/hooks")).map_or(0, std::iter::Iterator::count),
            0,
            "the empty template copies no hook"
        );
        for d in [&dir, &dir.join("sub")] {
            assert_eq!(
                run_op(&bin, d, &GitOp::Init),
                Err("This folder is already in a Git repository".into())
            );
        }
        assert!(!dir.join("sub/.git").exists());
    }

    #[cfg(unix)]
    fn eol(text: &str, crlf: bool) -> Vec<u8> {
        if crlf {
            text.replace('\n', "\r\n").into_bytes()
        } else {
            text.as_bytes().to_vec()
        }
    }

    #[cfg(unix)]
    fn index_oid(bin: &str, repo: &Path, file: &str) -> String {
        g(bin, repo, &["rev-parse", &format!(":{file}")])
            .trim()
            .to_string()
    }

    #[cfg(unix)]
    fn git_add_p(bin: &str, repo: &Path, file: &str, k: usize, hunks: usize) {
        let answers: String = (0..hunks)
            .map(|i| if i == k { "y\n" } else { "n\n" })
            .collect();
        let mut child = Command::new(bin)
            .current_dir(repo)
            .args(["add", "-p", "--", file])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(answers.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
    }

    #[cfg(unix)]
    fn stage_hunk_now(
        bin: &str,
        repo: &Path,
        file: &str,
        mark: &DiffMark,
        text: &str,
        stage: bool,
    ) -> Result<String, String> {
        run_op(
            bin,
            repo,
            &GitOp::Hunk {
                rel: file.into(),
                orig: None,
                mark: *mark,
                text: text.into(),
                stage,
            },
        )
    }

    #[cfg(unix)]
    #[test]
    fn stage_and_unstage_hunk_match_git_add_p_for_lf_and_crlf_files() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let base: String = (1..=40).map(|i| format!("line {i}\n")).collect();
        let edit = |f: &dyn Fn(&mut Vec<String>)| {
            let mut v: Vec<String> = base.lines().map(str::to_string).collect();
            f(&mut v);
            v.join("\n") + "\n"
        };
        let variants: Vec<(&str, String)> = vec![
            (
                "modify, delete, add at the end",
                edit(&|v| {
                    v[4] = "five!".into();
                    v.remove(19);
                    v.push("tail".into());
                }),
            ),
            (
                "add at the start, modify the last line",
                edit(&|v| {
                    v.insert(0, "head".into());
                    *v.last_mut().unwrap() = "last!".into();
                }),
            ),
            (
                "delete the first and the last line",
                edit(&|v| {
                    v.remove(0);
                    v.pop();
                }),
            ),
            (
                "no final newline in the buffer",
                edit(&|v| v[9] = "ten!".into())
                    .trim_end_matches('\n')
                    .to_string(),
            ),
            (
                "two lines in the middle replaced by three",
                edit(&|v| {
                    v.splice(14..16, ["a".to_string(), "b".into(), "c".into()]);
                    v[34] = "late".into();
                }),
            ),
        ];
        for crlf in [false, true] {
            for (n, (what, text)) in variants.iter().enumerate() {
                let repo = tmp.path().join(format!("r{n}{crlf}"));
                new_repo(&bin, &repo, true);
                std::fs::write(repo.join("f.md"), eol(&base, crlf)).unwrap();
                g(&bin, &repo, &["add", "."]);
                g(&bin, &repo, &["commit", "-qm", "base"]);
                let head_oid = index_oid(&bin, &repo, "f.md");
                std::fs::write(repo.join("f.md"), eol(text, crlf)).unwrap();
                let marks = diff_lines(&base, text);
                assert!(marks.len() >= 2, "{what}: {marks:?}");
                for (k, m) in marks.iter().enumerate() {
                    let ctx = format!("{what}, crlf {crlf}, hunk {k} {m:?}");
                    git_add_p(&bin, &repo, "f.md", k, marks.len());
                    let want = index_oid(&bin, &repo, "f.md");
                    g(&bin, &repo, &["reset", "-q"]);
                    stage_hunk_now(&bin, &repo, "f.md", m, text, true).unwrap();
                    assert_eq!(
                        index_oid(&bin, &repo, "f.md"),
                        want,
                        "{ctx}: same blob as git add -p"
                    );
                    assert!(
                        stage_hunk_now(&bin, &repo, "f.md", m, text, true).is_err(),
                        "{ctx}: staged twice"
                    );
                    stage_hunk_now(&bin, &repo, "f.md", m, text, false).unwrap();
                    assert_eq!(
                        index_oid(&bin, &repo, "f.md"),
                        head_oid,
                        "{ctx}: unstaged is HEAD again"
                    );
                    assert_eq!(
                        stage_hunk_now(&bin, &repo, "f.md", m, text, false),
                        Err("That change is not staged".into()),
                        "{ctx}"
                    );
                }
                for m in &marks {
                    stage_hunk_now(&bin, &repo, "f.md", m, text, true).unwrap();
                }
                g(&bin, &repo, &["diff", "--quiet"]);
                let staged = g(&bin, &repo, &["diff", "--cached", "--numstat"]);
                assert!(!staged.is_empty(), "{what}");
                for m in marks.iter().rev() {
                    stage_hunk_now(&bin, &repo, "f.md", m, text, false).unwrap();
                }
                assert_eq!(
                    index_oid(&bin, &repo, "f.md"),
                    head_oid,
                    "{what}, crlf {crlf}: all unstaged"
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn stage_hunk_follows_the_index_line_endings_under_autocrlf() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("r");
        new_repo(&bin, &repo, true);
        g(&bin, &repo, &["config", "core.autocrlf", "true"]);
        let base: String = (1..=30).map(|i| format!("l{i}\n")).collect();
        std::fs::write(repo.join("f.md"), eol(&base, true)).unwrap();
        g(&bin, &repo, &["add", "."]);
        g(&bin, &repo, &["commit", "-qm", "base"]);
        assert!(
            !g(&bin, &repo, &["cat-file", "-p", "HEAD:f.md"]).contains('\r'),
            "the blob is LF"
        );
        let text = base.replace("l3\n", "L3\n").replace("l25\n", "L25\n");
        std::fs::write(repo.join("f.md"), eol(&text, true)).unwrap();
        let marks = diff_lines(&base, &text);
        for (k, m) in marks.iter().enumerate() {
            git_add_p(&bin, &repo, "f.md", k, marks.len());
            let want = index_oid(&bin, &repo, "f.md");
            g(&bin, &repo, &["reset", "-q"]);
            stage_hunk_now(&bin, &repo, "f.md", m, &text, true).unwrap();
            assert_eq!(index_oid(&bin, &repo, "f.md"), want, "hunk {k}");
            g(&bin, &repo, &["reset", "-q"]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn stage_hunk_keeps_the_mode_works_on_partially_staged_and_unborn_files_and_refuses_stale_marks_and_unsuitable_files()
     {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("r");
        new_repo(&bin, &repo, true);
        let base: String = (1..=30).map(|i| format!("l{i}\n")).collect();
        let text: String = base.replace("l3\n", "L3\n").replace("l25\n", "L25\n");
        std::fs::write(repo.join("x.sh"), &base).unwrap();
        std::fs::set_permissions(repo.join("x.sh"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        g(&bin, &repo, &["add", "x.sh"]);
        std::fs::write(repo.join("x.sh"), &text).unwrap();
        let whole = DiffMark {
            start: 0,
            end: 31,
            old_start: 0,
            old_end: 0,
            kind: DiffKind::Added,
        };
        stage_hunk_now(&bin, &repo, "x.sh", &whole, &text, true).unwrap();
        assert_eq!(
            index_oid(&bin, &repo, "x.sh"),
            g(&bin, &repo, &["hash-object", "x.sh"]).trim()
        );
        assert_eq!(
            stage_hunk_now(&bin, &repo, "x.sh", &whole, &text, false),
            Err("This file is not in the last commit: unstage the whole file".into())
        );
        std::fs::write(repo.join("x.sh"), &base).unwrap();
        g(&bin, &repo, &["add", "x.sh"]);
        g(&bin, &repo, &["commit", "-qm", "base"]);
        std::fs::write(repo.join("x.sh"), &text).unwrap();
        let marks = diff_lines(&base, &text);
        assert_eq!(marks.len(), 2);
        stage_hunk_now(&bin, &repo, "x.sh", &marks[0], &text, true).unwrap();
        stage_hunk_now(&bin, &repo, "x.sh", &marks[1], &text, true).unwrap();
        assert_eq!(
            g(&bin, &repo, &["ls-files", "-s", "x.sh"])
                .split(' ')
                .next(),
            Some("100755"),
            "the exec bit stays"
        );
        assert_eq!(
            index_oid(&bin, &repo, "x.sh"),
            g(&bin, &repo, &["hash-object", "x.sh"]).trim()
        );
        stage_hunk_now(&bin, &repo, "x.sh", &marks[0], &text, false).unwrap();
        let cached = g(&bin, &repo, &["diff", "--cached", "-U0"]);
        assert!(
            cached.contains("+L25") && !cached.contains("+L3\n"),
            "{cached}"
        );
        let before = index_oid(&bin, &repo, "x.sh");
        assert_eq!(
            stage_hunk_now(&bin, &repo, "x.sh", &marks[0], &base, false),
            Err(crate::git_hunks::STALE.into())
        );
        let bogus = DiffMark {
            start: 9,
            end: 10,
            old_start: 9,
            old_end: 10,
            kind: DiffKind::Modified,
        };
        assert!(stage_hunk_now(&bin, &repo, "x.sh", &bogus, &text, true).is_err());
        assert_eq!(index_oid(&bin, &repo, "x.sh"), before);
        std::fs::write(repo.join("new.md"), "n\n").unwrap();
        assert!(
            stage_hunk_now(&bin, &repo, "new.md", &marks[0], "n\n", true)
                .unwrap_err()
                .contains("not in the index")
        );
        std::os::unix::fs::symlink("x.sh", repo.join("ln")).unwrap();
        g(&bin, &repo, &["add", "ln"]);
        assert!(
            stage_hunk_now(&bin, &repo, "ln", &marks[0], "x.sh", true)
                .unwrap_err()
                .contains("regular files")
        );
    }

    #[cfg(unix)]
    #[test]
    fn switch_create_delete_branches_and_git_refuses_a_dirty_switch() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("a.md"), "main\n").unwrap();
        commit_all(&bin, &repo, "first commit");
        let names = |r: &[Branch]| {
            r.iter()
                .map(|b| (b.name.clone(), b.current))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&list_branches(&bin, &repo).unwrap()),
            [("main".into(), true)]
        );
        assert_eq!(
            list_branches(&bin, &repo).unwrap()[0].subject,
            "first commit"
        );

        assert_eq!(
            run_op(&bin, &repo, &GitOp::NewBranch("feat/x".into())),
            Ok("Created and switched to feat/x".into())
        );
        std::fs::write(repo.join("a.md"), "feat\n").unwrap();
        commit_all(&bin, &repo, "feat");
        assert_eq!(
            names(&list_branches(&bin, &repo).unwrap()),
            [("feat/x".into(), true), ("main".into(), false)]
        );

        std::fs::write(repo.join("a.md"), "dirty\n").unwrap();
        let err = run_op(&bin, &repo, &GitOp::Switch("main".into())).unwrap_err();
        assert!(
            err.starts_with("error:") && err.contains("would be overwritten"),
            "{err}"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("a.md")).unwrap(),
            "dirty\n"
        );
        g(&bin, &repo, &["checkout", "--", "a.md"]);

        let marker = tmp.path().join("hook-ran");
        let hook = repo.join(".git/hooks/post-checkout");
        std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            run_op(&bin, &repo, &GitOp::Switch("main".into())),
            Ok("Switched to main".into())
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("a.md")).unwrap(),
            "main\n"
        );
        std::fs::write(repo.join("a.md"), "again\n").unwrap();
        run_op(&bin, &repo, &GitOp::Discard("a.md".into())).unwrap();
        run_op(&bin, &repo, &GitOp::NewBranch("other".into())).unwrap();
        assert!(!marker.exists(), "a post-checkout hook from the repo ran");
        run_op(&bin, &repo, &GitOp::Switch("main".into())).unwrap();

        for bad in ["", "-x", "--detach", "a b", "x\ny"] {
            assert!(
                run_op(&bin, &repo, &GitOp::Switch(bad.into()))
                    .unwrap_err()
                    .contains("not a valid name"),
                "{bad:?}"
            );
            assert!(
                run_op(&bin, &repo, &GitOp::NewBranch(bad.into())).is_err(),
                "{bad:?}"
            );
            assert!(
                run_op(&bin, &repo, &GitOp::DeleteBranch(bad.into())).is_err(),
                "{bad:?}"
            );
        }
        assert!(
            run_op(&bin, &repo, &GitOp::NewBranch("a..b".into()))
                .unwrap_err()
                .contains("not a valid branch name")
        );
        assert!(
            run_op(&bin, &repo, &GitOp::DeleteBranch("main".into()))
                .unwrap_err()
                .starts_with("error:")
        );
        assert_eq!(
            run_op(&bin, &repo, &GitOp::DeleteBranch("other".into())),
            Ok("Deleted branch other".into())
        );
        let err = run_op(&bin, &repo, &GitOp::DeleteBranch("feat/x".into())).unwrap_err();
        assert!(
            err.contains("not fully merged"),
            "unmerged branches need a terminal: {err}"
        );
        assert_eq!(
            names(&list_branches(&bin, &repo).unwrap()),
            [("feat/x".into(), false), ("main".into(), true)]
        );
    }

    #[cfg(unix)]
    #[test]
    fn stash_and_switch_stashes_switches_and_puts_the_changes_back_when_the_switch_fails() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        let read = |f: &str| std::fs::read_to_string(repo.join(f)).ok();
        std::fs::write(repo.join("a.md"), "main\n").unwrap();
        commit_all(&bin, &repo, "main");
        run_op(&bin, &repo, &GitOp::NewBranch("feat".into())).unwrap();
        std::fs::write(repo.join("a.md"), "feat\n").unwrap();
        std::fs::write(repo.join("n.md"), "feat note\n").unwrap();
        commit_all(&bin, &repo, "feat");
        run_op(&bin, &repo, &GitOp::Switch("main".into())).unwrap();
        let marker = tmp.path().join("hook-ran");
        for h in ["post-checkout", "reference-transaction", "pre-commit"] {
            let hook = repo.join(".git/hooks").join(h);
            std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let stash_switch = |branch: &str, untracked: bool| {
            run_op(
                &bin,
                &repo,
                &GitOp::StashSwitch {
                    branch: branch.into(),
                    untracked,
                },
            )
        };

        std::fs::write(repo.join("a.md"), "dirty\n").unwrap();
        assert!(run_op(&bin, &repo, &GitOp::Switch("feat".into())).is_err());
        assert_eq!(
            stash_switch("feat", false),
            Ok("Stashed your changes and switched to feat".into())
        );
        assert_eq!(list_branches(&bin, &repo).unwrap()[0].name, "feat");
        assert!(list_branches(&bin, &repo).unwrap()[0].current);
        assert_eq!(read("a.md").as_deref(), Some("feat\n"));
        let stashes = list_stashes(&bin, &repo).unwrap();
        assert_eq!(stashes.len(), 1);
        assert!(
            stashes[0].message.contains("feat"),
            "{}",
            stashes[0].message
        );

        std::fs::write(repo.join("a.md"), "dirty again\n").unwrap();
        run_op(&bin, &repo, &GitOp::Stage("a.md".into())).unwrap();
        std::fs::write(repo.join("a.md"), "dirty again\nand more\n").unwrap();
        let err = stash_switch("nope", false).unwrap_err();
        assert!(err.contains("your changes are back"), "{err}");
        assert_eq!(read("a.md").as_deref(), Some("dirty again\nand more\n"));
        assert_eq!(
            changes(&bin, &repo),
            [("a.md".into(), true, true)],
            "the staged part is staged again"
        );
        assert_eq!(
            list_stashes(&bin, &repo).unwrap().len(),
            1,
            "ours was popped"
        );
        assert!(
            stash_switch("-x", false)
                .unwrap_err()
                .contains("not a valid name")
        );
        assert_eq!(list_stashes(&bin, &repo).unwrap().len(), 1);

        run_op(
            &bin,
            &repo,
            &GitOp::Unstage {
                rel: "a.md".into(),
                orig: None,
            },
        )
        .unwrap();
        std::fs::write(repo.join("a.md"), "feat\n").unwrap();
        run_op(&bin, &repo, &GitOp::Switch("main".into())).unwrap();
        std::fs::write(repo.join("n.md"), "my own note\n").unwrap();
        let err = run_op(&bin, &repo, &GitOp::Switch("feat".into())).unwrap_err();
        assert!(err.contains("untracked"), "{err}");
        std::fs::write(repo.join("a.md"), "dirty and untracked\n").unwrap();
        assert_eq!(
            stash_switch("feat", false),
            Ok("Stashed your changes, untracked files too, and switched to feat".into())
        );
        assert_eq!(read("n.md").as_deref(), Some("feat note\n"));
        assert_eq!(list_stashes(&bin, &repo).unwrap().len(), 2);
        assert!(!marker.exists(), "a hook from the repo ran");
    }

    #[cfg(unix)]
    #[test]
    fn remotes_add_rename_remove_fetch_and_ahead_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let bare = tmp.path().join("remote.git");
        std::fs::create_dir_all(&bare).unwrap();
        g(&bin, &bare, &["init", "--bare", "-b", "main"]);
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        new_repo(&bin, &a, true);
        std::fs::write(a.join("n.md"), "1\n").unwrap();
        commit_all(&bin, &a, "one");
        assert_eq!(list_remotes(&bin, &a).unwrap(), []);
        let url = bare.to_str().unwrap();
        run_op(
            &bin,
            &a,
            &GitOp::RemoteAdd {
                name: "origin".into(),
                url: url.into(),
            },
        )
        .unwrap();
        assert!(
            run_op(
                &bin,
                &a,
                &GitOp::RemoteAdd {
                    name: "origin".into(),
                    url: url.into()
                }
            )
            .unwrap_err()
            .contains("already exists")
        );
        let cfg = g(&bin, &a, &["config", "--local", "--list"]);
        assert!(
            cfg.lines().any(|l| l.starts_with("remote.origin.url="))
                && !cfg
                    .lines()
                    .any(|l| risky_key(l.split('=').next().unwrap_or(""))),
            "{cfg}"
        );
        for (name, url, want) in [
            ("-x", url, "Use letters"),
            ("o2", "ext::sh -c touch pwned", "run a command"),
            ("o2", "-oFoo", "not a URL"),
        ] {
            let err = run_op(
                &bin,
                &a,
                &GitOp::RemoteAdd {
                    name: name.into(),
                    url: url.into(),
                },
            )
            .unwrap_err();
            assert!(err.contains(want), "{err}");
        }
        assert_eq!(list_remotes(&bin, &a).unwrap().len(), 1);
        g(
            &bin,
            &a,
            &[
                "remote",
                "set-url",
                "origin",
                "https://user:secret@example.com/x.git",
            ],
        );
        assert_eq!(
            list_remotes(&bin, &a).unwrap(),
            [RemoteInfo {
                name: "origin".into(),
                url: "https://example.com/x.git".into()
            }],
            "no credentials shown"
        );
        g(&bin, &a, &["remote", "set-url", "origin", url]);
        g(&bin, &a, &["push", "-u", "origin", "main"]);

        g(&bin, tmp.path(), &["clone", url, b.to_str().unwrap()]);
        g(&bin, &b, &["config", "user.name", "B"]);
        g(&bin, &b, &["config", "user.email", "b@example.com"]);
        std::fs::write(a.join("n.md"), "1\n2\n").unwrap();
        commit_all(&bin, &a, "two");
        run_op(&bin, &a, &GitOp::Push).unwrap();
        std::fs::write(b.join("local.md"), "l\n").unwrap();
        commit_all(&bin, &b, "local");
        let sync = |repo: &Path| {
            let mut latched = false;
            let r = scan_roots(
                &bin,
                std::slice::from_ref(&repo.to_path_buf()),
                &Default::default(),
                &[],
                None,
                &mut latched,
            )
            .repos
            .remove(0);
            (r.upstream.clone(), r.ahead, r.behind, r.sync_text())
        };
        assert_eq!(
            sync(&b),
            (Some("origin/main".into()), 1, 0, "ahead 1".into()),
            "behind is unknown until a fetch"
        );
        assert_eq!(run_op(&bin, &b, &GitOp::Fetch(None)), Ok("Fetched".into()));
        assert_eq!(
            sync(&b),
            (Some("origin/main".into()), 1, 1, "ahead 1, behind 1".into())
        );
        assert_eq!(
            run_op(&bin, &b, &GitOp::Fetch(Some("origin".into()))),
            Ok("Fetched".into())
        );
        assert!(
            run_op(&bin, &b, &GitOp::Fetch(Some("nope".into())))
                .unwrap_err()
                .starts_with("fatal:")
        );
        assert!(
            run_op(&bin, &b, &GitOp::Fetch(Some("--all".into())))
                .unwrap_err()
                .contains("not a valid name")
        );
        g(
            &bin,
            &b,
            &[
                "remote",
                "set-url",
                "origin",
                tmp.path().join("missing.git").to_str().unwrap(),
            ],
        );
        assert!(
            run_op(&bin, &b, &GitOp::Fetch(None))
                .unwrap_err()
                .starts_with("fatal:"),
            "an unreachable remote fails with a line"
        );

        run_op(
            &bin,
            &a,
            &GitOp::RemoteRename {
                from: "origin".into(),
                to: "up".into(),
            },
        )
        .unwrap();
        assert_eq!(list_remotes(&bin, &a).unwrap()[0].name, "up");
        assert_eq!(
            sync(&a).0.as_deref(),
            Some("up/main"),
            "branch tracking followed the rename"
        );
        assert!(
            run_op(
                &bin,
                &a,
                &GitOp::RemoteRename {
                    from: "up".into(),
                    to: "bad name".into()
                }
            )
            .is_err()
        );
        run_op(&bin, &a, &GitOp::RemoteRemove("up".into())).unwrap();
        assert_eq!(list_remotes(&bin, &a).unwrap(), []);
        assert!(run_op(&bin, &a, &GitOp::RemoteRemove("up".into())).is_err());
    }

    #[cfg(unix)]
    fn stash_of(bin: &str, repo: &Path, index: usize) -> GitOp {
        let l = list_stashes(bin, repo).unwrap();
        GitOp::StashApply {
            index,
            oid: l[index].oid.clone(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn stash_saves_lists_applies_pops_and_drops_with_and_without_untracked_files() {
        let tmp = tempfile::tempdir().unwrap();
        let Some((bin, repo)) = stash_repo(tmp.path()) else {
            return;
        };
        let read = |f: &str| std::fs::read_to_string(repo.join(f)).ok();

        run_op(
            &bin,
            &repo,
            &GitOp::StashSave {
                message: "  my wip ".into(),
                untracked: false,
            },
        )
        .unwrap();
        assert_eq!(
            (read("a.md").as_deref(), read("u.md").as_deref()),
            (Some("base\n"), Some("untracked\n")),
            "tracked edit stashed, untracked file left"
        );
        let list = list_stashes(&bin, &repo).unwrap();
        assert_eq!(list.len(), 1);
        assert!(
            list[0].message.ends_with("my wip") && list[0].message.starts_with("On main"),
            "{:?}",
            list[0]
        );

        run_op(&bin, &repo, &stash_of(&bin, &repo, 0)).unwrap();
        assert_eq!(read("a.md").as_deref(), Some("mine\n"));
        assert_eq!(list_stashes(&bin, &repo).unwrap().len(), 1);
        g(&bin, &repo, &["checkout", "--", "a.md"]);
        let GitOp::StashApply { index, oid } = stash_of(&bin, &repo, 0) else {
            unreachable!()
        };
        assert_eq!(
            run_op(&bin, &repo, &GitOp::StashPop { index, oid }),
            Ok("Applied and dropped the stash".into())
        );
        assert_eq!(read("a.md").as_deref(), Some("mine\n"));
        assert!(list_stashes(&bin, &repo).unwrap().is_empty());

        run_op(
            &bin,
            &repo,
            &GitOp::StashSave {
                message: "-u dash".into(),
                untracked: true,
            },
        )
        .unwrap();
        assert_eq!(
            (read("a.md").as_deref(), read("u.md")),
            (Some("base\n"), None)
        );
        let GitOp::StashApply { index, oid } = stash_of(&bin, &repo, 0) else {
            unreachable!()
        };
        assert!(
            list_stashes(&bin, &repo).unwrap()[0]
                .message
                .ends_with("-u dash")
        );
        assert_eq!(
            run_op(
                &bin,
                &repo,
                &GitOp::StashDrop {
                    index,
                    oid: "0".repeat(40)
                }
            ),
            Err("The stash list changed: reopen it".into())
        );
        assert_eq!(
            run_op(
                &bin,
                &repo,
                &GitOp::StashDrop {
                    index: 5,
                    oid: oid.clone()
                }
            ),
            Err("The stash list changed: reopen it".into())
        );
        run_op(
            &bin,
            &repo,
            &GitOp::StashPop {
                index,
                oid: oid.clone(),
            },
        )
        .unwrap();
        assert_eq!(read("u.md").as_deref(), Some("untracked\n"));
        assert!(list_stashes(&bin, &repo).unwrap().is_empty());
        assert_eq!(
            run_op(&bin, &repo, &GitOp::StashDrop { index: 0, oid }),
            Err("The stash list changed: reopen it".into())
        );

        run_op(
            &bin,
            &repo,
            &GitOp::StashSave {
                message: String::new(),
                untracked: false,
            },
        )
        .unwrap();
        let GitOp::StashApply { index, oid } = stash_of(&bin, &repo, 0) else {
            unreachable!()
        };
        run_op(&bin, &repo, &GitOp::StashDrop { index, oid }).unwrap();
        assert!(list_stashes(&bin, &repo).unwrap().is_empty());
        g(&bin, &repo, &["clean", "-fdq"]);
        assert_eq!(
            run_op(
                &bin,
                &repo,
                &GitOp::StashSave {
                    message: String::new(),
                    untracked: true
                }
            ),
            Err("No local changes to stash".into())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_stash_pop_that_conflicts_is_reported_and_the_stash_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let Some((bin, repo)) = stash_repo(tmp.path()) else {
            return;
        };
        run_op(
            &bin,
            &repo,
            &GitOp::StashSave {
                message: String::new(),
                untracked: false,
            },
        )
        .unwrap();
        std::fs::write(repo.join("a.md"), "theirs\n").unwrap();
        commit_all(&bin, &repo, "other");
        let GitOp::StashApply { index, oid } = stash_of(&bin, &repo, 0) else {
            unreachable!()
        };
        let err = run_op(&bin, &repo, &GitOp::StashPop { index, oid }).unwrap_err();
        assert!(
            err.contains("CONFLICT") && err.contains("a.md") && err.ends_with("The stash is kept"),
            "{err}"
        );
        assert_eq!(
            list_stashes(&bin, &repo).unwrap().len(),
            1,
            "the stash survives a conflicting pop"
        );
        g(&bin, &repo, &["checkout", "-f", "HEAD", "--", "a.md"]);
        g(&bin, &repo, &["reset", "-q", "--hard"]);
        std::fs::write(repo.join("a.md"), "dirty\n").unwrap();
        let GitOp::StashApply { index, oid } = stash_of(&bin, &repo, 0) else {
            unreachable!()
        };
        let err = run_op(&bin, &repo, &GitOp::StashApply { index, oid }).unwrap_err();
        assert!(
            err.ends_with("The stash is kept") && err.contains("a.md"),
            "{err}"
        );
        assert_eq!(list_stashes(&bin, &repo).unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn stash_and_amend_never_run_repo_hooks() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let Some((bin, repo)) = stash_repo(tmp.path()) else {
            return;
        };
        let marker = tmp.path().join("hook-ran");
        for h in [
            "reference-transaction",
            "pre-commit",
            "commit-msg",
            "post-commit",
            "post-checkout",
            "post-merge",
            "pre-auto-gc",
        ] {
            let hook = repo.join(".git/hooks").join(h);
            std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        run_op(
            &bin,
            &repo,
            &GitOp::StashSave {
                message: "x".into(),
                untracked: true,
            },
        )
        .unwrap();
        let GitOp::StashApply { index, oid } = stash_of(&bin, &repo, 0) else {
            unreachable!()
        };
        run_op(&bin, &repo, &GitOp::StashPop { index, oid }).unwrap();
        run_op(
            &bin,
            &repo,
            &GitOp::StashSave {
                message: "y".into(),
                untracked: false,
            },
        )
        .unwrap();
        let GitOp::StashApply { index, oid } = stash_of(&bin, &repo, 0) else {
            unreachable!()
        };
        run_op(&bin, &repo, &GitOp::StashDrop { index, oid }).unwrap();
        run_op(&bin, &repo, &GitOp::Amend("amended".into())).unwrap();
        assert!(!marker.exists(), "a hook from the repo ran");
    }

    #[cfg(unix)]
    #[test]
    fn amend_rewrites_the_last_message_keeps_the_parent_and_takes_staged_files() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("a.md"), "1\n").unwrap();
        commit_all(&bin, &repo, "first");
        std::fs::write(repo.join("a.md"), "2\n").unwrap();
        commit_all(&bin, &repo, "secnd");
        let parent = g(&bin, &repo, &["rev-parse", "HEAD~1"]);
        let old = g(&bin, &repo, &["rev-parse", "HEAD"]);
        std::fs::write(repo.join("b.md"), "new\n").unwrap();
        run_op(&bin, &repo, &GitOp::Stage("b.md".into())).unwrap();
        run_op(&bin, &repo, &GitOp::Amend("second\n\nbody".into())).unwrap();
        assert_eq!(
            g(&bin, &repo, &["log", "-1", "--format=%B"]).trim(),
            "second\n\nbody"
        );
        assert_eq!(
            g(&bin, &repo, &["rev-parse", "HEAD~1"]),
            parent,
            "still on top of the same parent"
        );
        assert_ne!(g(&bin, &repo, &["rev-parse", "HEAD"]), old);
        assert_eq!(g(&bin, &repo, &["rev-list", "--count", "HEAD"]).trim(), "2");
        assert!(
            g(&bin, &repo, &["show", "--name-only", "--format=", "HEAD"]).contains("b.md"),
            "the staged file joined the commit"
        );
        run_op(&bin, &repo, &GitOp::Amend("third".into())).unwrap();
        assert_eq!(
            g(&bin, &repo, &["log", "-1", "--format=%s"]).trim(),
            "third"
        );
        assert_eq!(
            capture(
                git_cmd(&bin, &repo).args(["log", "-1", "--format=%B"]),
                GIT_TIMEOUT
            )
            .map(|t| t.trim_end().to_string()),
            Ok("third".into())
        );
    }
}
