use super::MAX_DIFF_BYTES;
use super::model::{Branch, Commit, HISTORY_LIMIT, RemoteInfo, Stash};
use super::ops::blob;
use super::process::{GIT_TIMEOUT, capture, git_cmd, output};
use super::safety::{config_refusal, strip_userinfo};
use std::path::Path;

pub(super) fn remote_display(git_bin: &str, repo: &Path) -> Option<String> {
    let up = output(git_cmd(git_bin, repo).args([
        "rev-parse",
        "--abbrev-ref",
        "--symbolic-full-name",
        "@{u}",
    ]))
    .ok()
    .filter(|o| o.status.success());
    let up = up
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let name = up.split_once('/').map_or("origin", |(n, _)| n);
    let o = output(git_cmd(git_bin, repo).args(["remote", "get-url", name]))
        .ok()
        .filter(|o| o.status.success())?;
    let url = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (!url.is_empty()).then(|| strip_userinfo(&url))
}

pub(super) fn list_branches(git_bin: &str, repo: &Path) -> Result<Vec<Branch>, String> {
    let out = capture(
        git_cmd(git_bin, repo).args([
            "for-each-ref",
            "--count=2000",
            "--format=%(HEAD)\t%(refname:short)\t%(contents:subject)",
            "refs/heads",
        ]),
        GIT_TIMEOUT,
    )?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let (head, name) = (f.next()?, f.next()?);
            Some(Branch {
                name: name.to_string(),
                current: head == "*",
                subject: f.next().unwrap_or_default().to_string(),
            })
        })
        .collect())
}

pub(super) fn head_message(git_bin: &str, repo: &Path) -> Result<String, String> {
    if let Some(e) = config_refusal(git_bin, repo) {
        return Err(e);
    }
    capture(
        git_cmd(git_bin, repo).args(["log", "-1", "--format=%B"]),
        GIT_TIMEOUT,
    )
    .map(|t| t.trim_end().to_string())
}

pub(super) fn list_stashes(git_bin: &str, repo: &Path) -> Result<Vec<Stash>, String> {
    if let Some(e) = config_refusal(git_bin, repo) {
        return Err(e);
    }
    let out = capture(
        git_cmd(git_bin, repo).args(["stash", "list", "--format=%H\t%gs"]),
        GIT_TIMEOUT,
    )?;
    Ok(out
        .lines()
        .enumerate()
        .filter_map(|(index, l)| {
            let (oid, message) = l.split_once('\t')?;
            Some(Stash {
                index,
                oid: oid.to_string(),
                message: message.to_string(),
            })
        })
        .collect())
}

pub(super) fn list_history(git_bin: &str, repo: &Path, rel: &str) -> Result<Vec<Commit>, String> {
    if let Some(e) = config_refusal(git_bin, repo) {
        return Err(e);
    }
    let log = capture(
        git_cmd(git_bin, repo)
            .args([
                "--literal-pathspecs",
                "log",
                "--follow",
                "--no-ext-diff",
                "--no-textconv",
                "--date=short",
                "--name-only",
                "-z",
            ])
            .arg(format!("-n{HISTORY_LIMIT}"))
            .arg("--format=%x1e%H%x09%h%x09%ad%x09%s")
            .args(["--", rel]),
        GIT_TIMEOUT,
    );
    let out = match log {
        Ok(out) => out,
        Err(e) => {
            let unborn =
                output(git_cmd(git_bin, repo).args(["rev-parse", "-q", "--verify", "HEAD"]))
                    .is_ok_and(|o| !o.status.success());
            return if unborn { Ok(Vec::new()) } else { Err(e) };
        }
    };
    Ok(out
        .split('\x1e')
        .filter_map(|rec| {
            let (head, rest) = rec.split_once('\0')?;
            let mut f = head.splitn(4, '\t');
            let (hash, short, date, subject) = (f.next()?, f.next()?, f.next()?, f.next()?);
            let path = rest
                .trim_start_matches('\n')
                .split('\0')
                .next()
                .filter(|n| !n.is_empty())
                .unwrap_or(rel);
            Some(Commit {
                hash: hash.into(),
                short: short.into(),
                date: date.into(),
                subject: subject.into(),
                path: path.into(),
            })
        })
        .collect())
}

pub(super) fn show_version(
    git_bin: &str,
    repo: &Path,
    hash: &str,
    rel: &str,
) -> Result<String, String> {
    if hash.is_empty() || hash.starts_with('-') || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(crate::i18n::fill(
            crate::i18n::tr("'{hash}' is not a commit"),
            &[("hash", hash)],
        ));
    }
    let g = || git_cmd(git_bin, repo);
    let spec = format!("{hash}:{rel}");
    let size = capture(g().args(["cat-file", "-s"]).arg(&spec), GIT_TIMEOUT)?;
    if size
        .trim()
        .parse::<usize>()
        .map_or(true, |n| n > MAX_DIFF_BYTES)
    {
        return Err(crate::i18n::tr("This version is larger than 2 MiB and is not shown").into());
    }
    blob(&g, &spec).map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub(super) fn list_remotes(git_bin: &str, repo: &Path) -> Result<Vec<RemoteInfo>, String> {
    let out = capture(git_cmd(git_bin, repo).args(["remote", "-v"]), GIT_TIMEOUT)?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let (name, rest) = l.split_once('\t')?;
            let url = rest.strip_suffix(" (fetch)")?;
            Some(RemoteInfo {
                name: name.to_string(),
                url: strip_userinfo(url),
            })
        })
        .collect())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::git::model::GitOp;
    use crate::git::ops::run_op;
    use crate::git::test_util::*;
    use std::process::{Command, Stdio};

    #[cfg(unix)]
    fn fast_commits(bin: &str, repo: &Path, file: &str, n: usize) {
        use std::io::Write as _;
        let mut stream = String::new();
        for i in 0..n {
            let msg = format!("c{i}");
            stream += &format!(
                "commit refs/heads/main\ncommitter T <t@example.com> {} +0000\ndata {}\n{msg}\nM 100644 inline {file}\ndata {}\n{i}\n\n",
                1_700_000_000 + i,
                msg.len(),
                i.to_string().len() + 1
            );
        }
        let mut c = Command::new(bin)
            .current_dir(repo)
            .args(["fast-import", "--quiet"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin
            .take()
            .unwrap()
            .write_all(stream.as_bytes())
            .unwrap();
        assert!(c.wait().unwrap().success());
        g(bin, repo, &["reset", "--hard", "-q"]);
    }

    #[cfg(unix)]
    #[test]
    fn file_history_follows_renames_is_capped_and_shows_old_versions_unfiltered() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        let body = "line one\nline two\nline three\nline four\nline five\n";
        std::fs::write(repo.join("old.md"), body).unwrap();
        commit_all(&bin, &repo, "add old");
        std::fs::write(repo.join("other.md"), "x\n").unwrap();
        commit_all(&bin, &repo, "unrelated");
        g(&bin, &repo, &["mv", "old.md", "new.md"]);
        commit_all(&bin, &repo, "rename");
        std::fs::write(repo.join("new.md"), format!("{body}line six\n")).unwrap();
        commit_all(&bin, &repo, "extend");

        let h = list_history(&bin, &repo, "new.md").unwrap();
        assert_eq!(
            h.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
            ["extend", "rename", "add old"],
            "follows the rename, skips the unrelated commit"
        );
        assert_eq!(
            h.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(),
            ["new.md", "new.md", "old.md"],
            "the name at that commit"
        );
        assert!(
            h[0].short.len() >= 7 && h[0].hash.starts_with(&h[0].short) && h[0].date.len() == 10,
            "{:?}",
            h[0]
        );
        assert_eq!(
            show_version(&bin, &repo, &h[2].hash, &h[2].path).unwrap(),
            body
        );
        assert!(
            show_version(&bin, &repo, &h[2].hash, "new.md").is_err(),
            "not there yet: git's line, no panic"
        );
        assert!(
            show_version(&bin, &repo, "--output=x", "a")
                .unwrap_err()
                .contains("not a commit")
        );
        assert!(show_version(&bin, &repo, "xyz", "a").is_err());
        assert!(list_history(&bin, &repo, "nope.md").unwrap().is_empty());

        let big = tmp.path().join("big");
        new_repo(&bin, &big, true);
        fast_commits(&bin, &big, "n.md", HISTORY_LIMIT + 5);
        let h = list_history(&bin, &big, "n.md").unwrap();
        assert_eq!(h.len(), HISTORY_LIMIT);
        assert_eq!(
            h[0].subject,
            format!("c{}", HISTORY_LIMIT + 4),
            "newest first"
        );
    }

    #[cfg(unix)]
    #[test]
    fn file_history_is_refused_for_a_repo_config_that_runs_programs() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join("a.md"), "x\n").unwrap();
        commit_all(&bin, &repo, "one");
        let marker = tmp.path().join("pwned");
        g(
            &bin,
            &repo,
            &[
                "config",
                "gpg.program",
                &format!("touch {}; false", marker.display()),
            ],
        );
        g(&bin, &repo, &["config", "log.showSignature", "true"]);
        let err = list_history(&bin, &repo, "a.md").unwrap_err();
        assert!(
            err.contains("gpg.program") && err.ends_with("run git in a terminal"),
            "{err}"
        );
        assert!(!marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn head_message_and_stash_list_never_run_a_repo_gpg_program() {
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
        let marker = tmp.path().join("pwned");
        g(
            &bin,
            &repo,
            &[
                "config",
                "gpg.program",
                &format!("touch {}; false", marker.display()),
            ],
        );
        g(&bin, &repo, &["config", "log.showSignature", "true"]);
        let err = list_stashes(&bin, &repo).unwrap_err();
        assert!(
            err.contains("gpg.program") && err.ends_with("run git in a terminal"),
            "{err}"
        );
        let err = head_message(&bin, &repo).unwrap_err();
        assert!(err.contains("gpg.program"), "{err}");
        assert!(!marker.exists());
        g(&bin, &repo, &["config", "--unset", "gpg.program"]);
        g(&bin, &repo, &["config", "gpg.program", "true"]);
        let out = capture(
            git_cmd(&bin, &repo).args(["log", "-1", "--format=%G?"]),
            GIT_TIMEOUT,
        );
        assert!(out.is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn history_of_an_oddly_named_file_opens_its_version_and_a_huge_blob_is_refused_by_size() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(bin) = isolated_git(tmp.path()) else {
            return;
        };
        let repo = tmp.path().join("repo");
        new_repo(&bin, &repo, true);
        std::fs::write(repo.join(" a \"b\".md"), "v1\n").unwrap();
        commit_all(&bin, &repo, "one");
        std::fs::write(repo.join(" a \"b\".md"), "v2\n").unwrap();
        commit_all(&bin, &repo, "two");
        let h = list_history(&bin, &repo, " a \"b\".md").unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h[1].path, " a \"b\".md", "no quoting, no trimmed spaces");
        assert_eq!(
            show_version(&bin, &repo, &h[1].hash, &h[1].path).unwrap(),
            "v1\n"
        );
        std::fs::write(repo.join("big.md"), vec![b'x'; MAX_DIFF_BYTES + 1]).unwrap();
        commit_all(&bin, &repo, "big");
        let h = list_history(&bin, &repo, "big.md").unwrap();
        assert_eq!(
            show_version(&bin, &repo, &h[0].hash, "big.md"),
            Err("This version is larger than 2 MiB and is not shown".into())
        );
    }
}
