use crate::i18n::{fill, tr};
use crossbeam_channel::Receiver;
use std::io;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

pub(super) fn git_cmd(git_bin: &str, cwd: &Path) -> Command {
    let mut cmd = Command::new(git_bin);
    cmd.arg("-C")
        .arg(cwd)
        .args([
            "--no-optional-locks",
            "-c",
            "core.quotePath=false",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "log.showSignature=false",
        ])
        .stdin(Stdio::null())
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("LC_ALL", "C");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

pub(super) const GIT_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_secs(10)
};
pub(super) const WRITE_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_secs(60)
};
pub(super) const NET_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_secs(120)
};
const PIPE_GRACE: Duration = Duration::from_secs(2);

pub(super) fn output(cmd: &mut Command) -> io::Result<Output> {
    run(cmd, GIT_TIMEOUT, false)
}

fn drain(r: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    if let Some(mut r) = r {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r.read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
    }
    rx
}

fn kill_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-KILL", "--"])
            .arg(format!("-{}", child.id()))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

pub(super) fn run(cmd: &mut Command, timeout: Duration, stderr: bool) -> io::Result<Output> {
    run_with(cmd, timeout, stderr, None)
}

fn run_with(
    cmd: &mut Command,
    timeout: Duration,
    stderr: bool,
    input: Option<Vec<u8>>,
) -> io::Result<Output> {
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(if stderr {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()?;
    if let (Some(mut stdin), Some(data)) = (child.stdin.take(), input) {
        std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
    }
    let (out_rx, err_rx) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let t0 = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if t0.elapsed() > timeout {
            kill_tree(&mut child);
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "git timed out"));
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    Ok(Output {
        status,
        stdout: out_rx.recv_timeout(PIPE_GRACE).unwrap_or_default(),
        stderr: err_rx.recv_timeout(PIPE_GRACE).unwrap_or_default(),
    })
}

pub(super) fn error_line(o: &Output) -> String {
    let err = String::from_utf8_lossy(&o.stderr);
    let mut lines = err.lines().map(str::trim).filter(|l| !l.is_empty());
    if let Some(l) = lines
        .clone()
        .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
        .or_else(|| lines.next())
    {
        return l.to_string();
    }
    let out = String::from_utf8_lossy(&o.stdout);
    let mut lines = out.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines
        .clone()
        .any(|l| l.contains("nothing to commit") || l.contains("no changes added"))
    {
        return tr("Nothing staged to commit").into();
    }
    lines.next().map_or_else(
        || {
            fill(
                tr("git exited with {status}"),
                &[("status", &o.status.to_string())],
            )
        },
        str::to_string,
    )
}

pub(super) fn exec(cmd: &mut Command, timeout: Duration) -> Result<String, String> {
    capture(cmd, timeout).map(|out| {
        out.lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or_default()
            .to_string()
    })
}

pub(super) fn capture(cmd: &mut Command, timeout: Duration) -> Result<String, String> {
    capture_with(cmd, timeout, None)
}

pub(super) fn capture_with(
    cmd: &mut Command,
    timeout: Duration,
    input: Option<Vec<u8>>,
) -> Result<String, String> {
    match run_with(cmd, timeout, true, input) {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).into_owned()),
        Ok(o) => Err(error_line(&o)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(tr("git was not found").into()),
        Err(e) if e.kind() == io::ErrorKind::TimedOut => Err(tr("git timed out").into()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn timeout_kills_the_process_group() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let fake = tmp.path().join("git");
        let pidfile = tmp.path().join("pid");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nsleep 30 &\necho $! > '{}'\nwait\n",
                pidfile.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let err = run(&mut Command::new(&fake), Duration::from_millis(500), true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        let pid = std::fs::read_to_string(&pidfile)
            .unwrap()
            .trim()
            .to_string();
        let t0 = Instant::now();
        while Command::new("kill")
            .args(["-0", &pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
            && t0.elapsed() < Duration::from_secs(3)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !Command::new("kill")
                .args(["-0", &pid])
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success(),
            "the grandchild survived the timeout"
        );
    }
}
