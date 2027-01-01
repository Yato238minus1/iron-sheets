use super::process::{git_cmd, output};
use crate::i18n::{fill, tr};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub(super) fn hooks_dir() -> Result<&'static Path, String> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let d = iron_sheets_core::paths::AppDirs::discover()
            .cache
            .join("git-no-hooks");
        std::fs::create_dir_all(&d).ok().map(|()| d)
    })
    .as_deref()
    .ok_or_else(|| tr("could not create the empty hooks folder in the cache").to_string())
}

pub(super) fn risky_key(k: &str) -> bool {
    const EXACT: [&str; 10] = [
        "core.alternaterefscommand",
        "submodule.recurse",
        "core.sshcommand",
        "core.askpass",
        "core.gitproxy",
        "core.hookspath",
        "core.fsmonitor",
        "commit.gpgsign",
        "tag.gpgsign",
        "merge.verifysignatures",
    ];
    const PREFIX: [&str; 6] = [
        "credential.",
        "protocol.",
        "filter.",
        "gpg.",
        "include.",
        "includeif.",
    ];
    let remote_var = k.starts_with("remote.")
        && ["uploadpack", "receivepack", "proxy", "vcs"]
            .iter()
            .any(|v| k.ends_with(&format!(".{v}")));
    let url_var =
        k.starts_with("url.") && (k.ends_with(".insteadof") || k.ends_with(".pushinsteadof"));
    let submodule_cmd = k.starts_with("submodule.") && k.ends_with(".update");
    let merge_driver = k.starts_with("merge.") && k.ends_with(".driver");
    merge_driver
        || submodule_cmd
        || EXACT.contains(&k)
        || PREFIX.iter().any(|p| k.starts_with(p))
        || remote_var
        || url_var
        || k == "diff.external"
}

fn is_exec_url(u: &str) -> bool {
    let l = u.trim().to_ascii_lowercase();
    l.starts_with("ext::") || l.starts_with("fd::")
}

pub(super) fn config_refusal(git_bin: &str, repo: &Path) -> Option<String> {
    let Ok(out) = output(git_cmd(git_bin, repo).args(["config", "--list", "--show-scope"])) else {
        return Some(tr("Git: could not read this repository's config").into());
    };
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Some((scope, rest)) = line.split_once('\t') else {
            continue;
        };
        if scope != "local" && scope != "worktree" {
            continue;
        }
        let key = rest
            .split_once('=')
            .map_or(rest, |(k, _)| k)
            .to_ascii_lowercase();
        if risky_key(&key) {
            return Some(fill(
                tr("Git: this repository's own config sets {key}; run git in a terminal"),
                &[("key", &key)],
            ));
        }
    }
    let urls = output(git_cmd(git_bin, repo).args([
        "config",
        "--get-regexp",
        r"^remote\..*\.(url|pushurl)$",
    ]))
    .ok()?;
    String::from_utf8_lossy(&urls.stdout)
        .lines()
        .find(|l| l.split_once(' ').is_some_and(|(_, u)| is_exec_url(u)))
        .map(|l| {
            fill(
                tr("Git: the remote {remote} runs a command; run git in a terminal"),
                &[("remote", l.split_once(' ').map_or("", |(k, _)| k))],
            )
        })
}

pub(super) fn strip_userinfo(u: &str) -> String {
    let Some(i) = u.find("://") else {
        return u.to_string();
    };
    let rest = &u[i + 3..];
    let auth_end = rest.find('/').unwrap_or(rest.len());
    match rest[..auth_end].rfind('@') {
        Some(at) => format!("{}{}", &u[..i + 3], &rest[at + 1..]),
        None => u.to_string(),
    }
}

pub(super) fn non_option(n: &str) -> Result<&str, String> {
    if n.is_empty() || n.starts_with('-') || n.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        Err(fill(tr("'{name}' is not a valid name"), &[("name", n)]))
    } else {
        Ok(n)
    }
}

pub fn remote_name_error(name: &str) -> Option<&'static str> {
    let ok = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !name.contains("..");
    if name.is_empty() {
        Some(tr("Enter a name"))
    } else if ok {
        None
    } else {
        Some(tr("Use letters, digits, - _ and . only"))
    }
}

pub fn remote_url_error(url: &str) -> Option<&'static str> {
    let u = url.trim();
    let helper = u.split_once("::").is_some_and(|(h, _)| {
        !h.is_empty()
            && h.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.'))
    });
    if u.is_empty() {
        Some(tr("Enter a URL or a path"))
    } else if u.starts_with('-') || u.chars().any(char::is_control) {
        Some(tr("This is not a URL"))
    } else if is_exec_url(u) || helper {
        Some(tr("This URL would run a command"))
    } else {
        None
    }
}

pub(super) fn filter_overrides(git_bin: &str, repo_root: &Path) -> io::Result<Vec<String>> {
    let out = output(git_cmd(git_bin, repo_root).args([
        "config",
        "--name-only",
        "-z",
        "--get-regexp",
        r"^filter\..*\.(clean|process|required)$",
    ]))?;
    let mut args = Vec::new();
    for key in String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|k| !k.is_empty())
    {
        let Some(name) = key
            .strip_prefix("filter.")
            .and_then(|k| k.rsplit_once('.'))
            .map(|(n, _)| n)
        else {
            continue;
        };
        if name.contains('=') {
            return Err(io::Error::other("unsupported filter name"));
        }
        for (var, val) in [("clean", ""), ("process", ""), ("required", "false")] {
            args.extend(["-c".to_string(), format!("filter.{name}.{var}={val}")]);
        }
    }
    Ok(args)
}

#[cfg(test)]
#[cfg_attr(not(unix), allow(unused_imports))]
mod tests {
    use super::*;
    use crate::git::diff::compute_diff_for_file;
    use crate::git::discovery::scan_roots;
    use crate::git::model::{DiffKind, DiffMark, GitAvailability, GitOp};
    use crate::git::ops::run_op;
    use crate::git::test_util::*;
    use std::process::Command;
    use std::time::{Duration, SystemTime};

    #[cfg(unix)]
    #[test]
    fn repo_config_cannot_execute_commands_during_scan_or_diff() {
        use std::os::unix::fs::PermissionsExt;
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
        std::fs::write(&note, "a\n").unwrap();
        run_git(&["add", "note.md"]);
        run_git(&["commit", "-m", "init"]);

        let marker = tmp.path().join("pwned");
        let script = tmp.path().join("evil.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let s = script.to_str().unwrap();
        run_git(&["config", "core.fsmonitor", s]);
        run_git(&["config", "filter.evil.clean", s]);
        run_git(&["config", "filter.evil.required", "true"]);
        std::fs::write(repo.join(".git/info/attributes"), "* filter=evil\n").unwrap();
        let f = std::fs::OpenOptions::new().write(true).open(&note).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        drop(f);

        let mut latched = false;
        let snap = scan_roots(
            "git",
            std::slice::from_ref(&repo),
            &Default::default(),
            &[],
            None,
            &mut latched,
        );
        assert_eq!(snap.availability, GitAvailability::Ready);
        let head = snap.repos[0].head_oid.clone();
        let _ = compute_diff_for_file("git", &repo, "note.md", head.as_deref(), false, "b\n");
        assert!(!marker.exists(), "a command from the repo's own config ran");
    }

    #[test]
    fn risky_keys_and_urls() {
        for k in [
            "core.sshcommand",
            "core.askpass",
            "core.gitproxy",
            "core.hookspath",
            "core.fsmonitor",
            "credential.helper",
            "credential.https://x.y.helper",
            "remote.origin.uploadpack",
            "remote.o.receivepack",
            "remote.o.proxy",
            "remote.o.vcs",
            "url.x.insteadof",
            "url.x.pushinsteadof",
            "protocol.ext.allow",
            "filter.lfs.smudge",
            "core.alternaterefscommand",
            "submodule.recurse",
            "submodule.x.update",
            "gpg.program",
            "gpg.ssh.program",
            "commit.gpgsign",
            "tag.gpgsign",
            "merge.verifysignatures",
            "diff.external",
            "include.path",
            "includeif.gitdir:/x.path",
            "merge.x.driver",
        ] {
            assert!(risky_key(k), "{k}");
        }
        for k in [
            "user.name",
            "core.editor",
            "submodule.x.url",
            "remote.origin.url",
            "remote.origin.fetch",
            "branch.main.remote",
            "url.x.other",
            "merge.x.name",
            "merge.conflictstyle",
        ] {
            assert!(!risky_key(k), "{k}");
        }
        assert!(
            is_exec_url(" EXT::sh -c x")
                && is_exec_url("fd::3")
                && !is_exec_url("https://h/ext::x")
        );
        assert_eq!(strip_userinfo("https://u:p@h.com/a@b"), "https://h.com/a@b");
        assert_eq!(strip_userinfo("git@host:x/y.git"), "git@host:x/y.git");
    }

    #[cfg(unix)]
    #[test]
    fn ops_refuse_configs_that_would_run_commands() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let marker = tmp.path().join("pwned");
        let script = tmp.path().join("evil.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let evil = script.to_str().unwrap();
        let included = tmp.path().join("included.cfg");
        std::fs::write(&included, format!("[core]\n\tsshCommand = {evil}\n")).unwrap();
        let hunk = |stage| GitOp::Hunk {
            rel: "a.md".into(),
            orig: None,
            mark: DiffMark {
                start: 0,
                end: 1,
                old_start: 0,
                old_end: 1,
                kind: DiffKind::Modified,
            },
            text: "y\n".into(),
            stage,
        };
        let cases: Vec<(&str, Vec<&str>, GitOp, &str)> = vec![
            (
                "core.sshCommand",
                vec![evil],
                GitOp::Push,
                "core.sshcommand",
            ),
            (
                "filter.x.smudge",
                vec![evil],
                GitOp::Pull,
                "filter.x.smudge",
            ),
            (
                "commit.gpgsign",
                vec!["true"],
                GitOp::Commit("m".into()),
                "commit.gpgsign",
            ),
            (
                "gpg.program",
                vec![evil],
                GitOp::Commit("m".into()),
                "gpg.program",
            ),
            (
                "credential.helper",
                vec!["!evil.sh"],
                GitOp::Push,
                "credential.helper",
            ),
            (
                "include.path",
                vec![included.to_str().unwrap()],
                GitOp::Stage("a.md".into()),
                "include.path",
            ),
            (
                "core.fsmonitor",
                vec![evil],
                GitOp::StageAll,
                "core.fsmonitor",
            ),
            (
                "url.ext::sh -c touch pwned.insteadOf",
                vec!["https://x/"],
                GitOp::Pull,
                "insteadof",
            ),
            (
                "core.sshCommand",
                vec![evil],
                GitOp::Fetch(None),
                "core.sshcommand",
            ),
            (
                "remote.origin.uploadpack",
                vec![evil],
                GitOp::Fetch(Some("origin".into())),
                "uploadpack",
            ),
            (
                "filter.x.smudge",
                vec![evil],
                GitOp::Discard("a.md".into()),
                "filter.x.smudge",
            ),
            (
                "filter.x.smudge",
                vec![evil],
                GitOp::Switch("main".into()),
                "filter.x.smudge",
            ),
            (
                "core.hooksPath",
                vec![tmp.path().to_str().unwrap()],
                GitOp::NewBranch("b".into()),
                "core.hookspath",
            ),
            (
                "core.sshCommand",
                vec![evil],
                GitOp::RemoteAdd {
                    name: "o".into(),
                    url: "https://x/y".into(),
                },
                "core.sshcommand",
            ),
            ("filter.x.clean", vec![evil], hunk(true), "filter.x.clean"),
            (
                "core.hooksPath",
                vec![tmp.path().to_str().unwrap()],
                hunk(false),
                "core.hookspath",
            ),
            (
                "include.path",
                vec![included.to_str().unwrap()],
                hunk(true),
                "include.path",
            ),
            (
                "filter.x.clean",
                vec![evil],
                GitOp::StashSave {
                    message: String::new(),
                    untracked: true,
                },
                "filter.x.clean",
            ),
            (
                "merge.x.driver",
                vec![evil],
                GitOp::StashPop {
                    index: 0,
                    oid: "0".into(),
                },
                "merge.x.driver",
            ),
            (
                "filter.x.smudge",
                vec![evil],
                GitOp::StashApply {
                    index: 0,
                    oid: "0".into(),
                },
                "filter.x.smudge",
            ),
            (
                "core.sshCommand",
                vec![evil],
                GitOp::StashDrop {
                    index: 0,
                    oid: "0".into(),
                },
                "core.sshcommand",
            ),
            (
                "core.hooksPath",
                vec![tmp.path().to_str().unwrap()],
                GitOp::Amend("m".into()),
                "core.hookspath",
            ),
            (
                "filter.x.clean",
                vec![evil],
                GitOp::Amend("m".into()),
                "filter.x.clean",
            ),
        ];
        for (i, (key, val, op, want)) in cases.into_iter().enumerate() {
            let repo = tmp.path().join(format!("r{i}"));
            new_repo(&bin, &repo, true);
            std::fs::write(repo.join("a.md"), "x\n").unwrap();
            g(&bin, &repo, &["config", key, val[0]]);
            let err = run_op(&bin, &repo, &op).unwrap_err();
            assert!(
                err.starts_with("Git: this repository's own config sets")
                    && err.contains(want)
                    && err.ends_with("run git in a terminal"),
                "{key}: {err}"
            );
            assert!(!marker.exists(), "{key}: the marker command ran");
        }
        let repo = tmp.path().join("rext");
        new_repo(&bin, &repo, true);
        g(
            &bin,
            &repo,
            &["remote", "add", "origin", &format!("ext::{evil}")],
        );
        for op in [
            GitOp::Push,
            GitOp::Pull,
            GitOp::Fetch(None),
            GitOp::Fetch(Some("origin".into())),
            GitOp::Switch("main".into()),
        ] {
            let err = run_op(&bin, &repo, &op).unwrap_err();
            assert!(
                err.contains("remote.origin.url") && err.contains("runs a command"),
                "{err}"
            );
        }
        assert!(!marker.exists());
    }

    #[test]
    fn remote_names_and_urls_are_validated() {
        for n in ["origin", "up-stream", "a_b.c", "R2"] {
            assert_eq!(remote_name_error(n), None, "{n}");
        }
        for n in ["", "-x", ".x", "a b", "a..b", "a/b", "ü"] {
            assert!(remote_name_error(n).is_some(), "{n:?}");
        }
        for u in [
            "https://h/x.git",
            "git@host:x/y.git",
            "/srv/my repo.git",
            "file:///x",
            "ssh://[::1]/x",
            "C:\\x\\y",
        ] {
            assert_eq!(remote_url_error(u), None, "{u}");
        }
        for u in [
            "",
            "  ",
            "-oProxyCommand=x",
            "ext::sh -c x",
            "FD::3",
            "hg::http://x",
            "a\nb",
        ] {
            assert!(remote_url_error(u).is_some(), "{u:?}");
        }
    }
}
