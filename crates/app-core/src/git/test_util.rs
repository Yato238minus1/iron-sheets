#![cfg_attr(not(unix), allow(unused_imports))]

use super::GitModule;
use super::discovery::scan_roots;
use super::model::GitOp;
use super::ops::run_op;
use crate::modules::Module;
use crate::platform::Waker;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub(super) struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

#[cfg(unix)]
pub(super) fn isolated_git(dir: &Path) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    Command::new("git").arg("--version").output().ok()?;
    let wrapper = dir.join("git-isolated");
    let script = "#!/bin/sh\nexport GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 XDG_CONFIG_HOME=/nonexistent HOME=/nonexistent\n\
                  unset GIT_AUTHOR_NAME GIT_AUTHOR_EMAIL GIT_COMMITTER_NAME GIT_COMMITTER_EMAIL EMAIL\nexec git \"$@\"\n";
    std::fs::write(&wrapper, script).ok()?;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).ok()?;
    for _ in 0..100 {
        match Command::new(&wrapper).arg("--version").output() {
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => break,
        }
    }
    Some(wrapper.to_string_lossy().into_owned())
}

#[cfg(unix)]
pub(super) fn g(bin: &str, dir: &Path, args: &[&str]) -> String {
    let out = Command::new(bin)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[cfg(unix)]
pub(super) fn new_repo(bin: &str, path: &Path, identity: bool) {
    std::fs::create_dir_all(path).unwrap();
    g(bin, path, &["init", "-b", "main"]);
    if identity {
        g(bin, path, &["config", "user.name", "Test"]);
        g(bin, path, &["config", "user.email", "test@example.com"]);
    }
}

#[cfg(unix)]
pub(super) fn changes(bin: &str, repo: &Path) -> Vec<(String, bool, bool)> {
    let mut latched = false;
    let snap = scan_roots(
        bin,
        std::slice::from_ref(&repo.to_path_buf()),
        &[],
        None,
        &mut latched,
    );
    snap.repos[0]
        .changes
        .iter()
        .map(|c| (c.rel.clone(), c.staged(), c.unstaged()))
        .collect()
}

#[cfg(unix)]
pub(super) fn commit_all(bin: &str, repo: &Path, msg: &str) {
    run_op(bin, repo, &GitOp::StageAll).unwrap();
    run_op(bin, repo, &GitOp::Commit(msg.into())).unwrap();
}

#[cfg(unix)]
pub(super) fn wait_for(m: &mut GitModule, f: &dyn Fn(&GitModule) -> bool) {
    let t0 = Instant::now();
    while !f(m) && t0.elapsed() < Duration::from_secs(10) {
        m.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(f(m), "timeout");
}

#[cfg(unix)]
pub(super) fn stash_repo(tmp: &Path) -> Option<(String, PathBuf)> {
    let bin = isolated_git(tmp)?;
    let repo = tmp.join("repo");
    new_repo(&bin, &repo, true);
    std::fs::write(repo.join("a.md"), "base\n").unwrap();
    commit_all(&bin, &repo, "base");
    std::fs::write(repo.join("a.md"), "mine\n").unwrap();
    std::fs::write(repo.join("u.md"), "untracked\n").unwrap();
    Some((bin, repo))
}
