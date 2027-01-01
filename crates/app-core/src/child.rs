use std::process::{Child, Command, Stdio};

pub(crate) fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    kill_group(child.id());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut kill = Command::new("taskkill");
        kill.args(["/T", "/F", "/PID"])
            .arg(child.id().to_string())
            .creation_flags(0x0800_0000);
        quietly(&mut kill);
    }
    let _ = child.kill();
}

#[cfg(unix)]
fn kill_group(id: u32) {
    let mut kill = Command::new("kill");
    quietly(kill.args(["-KILL", "--"]).arg(format!("-{id}")));
}

fn quietly(kill: &mut Command) {
    let _ = kill
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(any(feature = "d2", all(windows, feature = "office")))]
pub use fed::{Limits, find, run};

#[cfg(any(feature = "d2", all(windows, feature = "office")))]
mod fed {
    #[cfg(unix)]
    use super::kill_group;
    #[cfg(windows)]
    use super::kill_tree;
    use crate::i18n::{fill, tr};
    use std::io::{self, Read, Write};
    use std::path::PathBuf;
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, sync_channel};
    use std::time::{Duration, Instant};

    const GRACE: Duration = Duration::from_secs(2);
    const MAX_MESSAGE: usize = 64 << 10;

    #[derive(Clone, Copy, Debug)]
    pub struct Limits {
        pub timeout: Duration,
        pub output: usize,
    }

    pub fn find(name: &str) -> Option<PathBuf> {
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        std::env::split_paths(&std::env::var_os("PATH")?)
            .filter(|d| d.is_absolute())
            .map(|d| d.join(&file))
            .find(|p| p.is_file())
    }

    struct Family {
        child: Child,
        #[cfg(windows)]
        job: Option<std::os::windows::io::OwnedHandle>,
    }

    impl Family {
        #[cfg(unix)]
        fn of(child: Child) -> Self {
            Family { child }
        }

        #[cfg(unix)]
        fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
            use std::os::unix::process::ExitStatusExt;
            let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
            // SAFETY: all zero is a valid siginfo_t, and it lives through the call that fills it.
            let (info, id, status) = unsafe {
                let mut info: libc::siginfo_t = std::mem::zeroed();
                if libc::waitid(libc::P_PID, self.child.id(), &mut info, flags) != 0 {
                    return Err(io::Error::last_os_error());
                }
                (info, info.si_pid(), info.si_status())
            };
            let raw = match info.si_code {
                libc::CLD_EXITED => status << 8,
                _ => status,
            };
            Ok((id != 0).then(|| ExitStatus::from_raw(raw)))
        }

        #[cfg(windows)]
        fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
            self.child.try_wait()
        }

        #[cfg(windows)]
        fn of(child: Child) -> Self {
            use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
            use windows_sys::Win32::System::JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW,
            };
            // SAFETY: a new unnamed job; its handle is checked and owned by nobody else.
            let job = unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                (!job.is_null()).then(|| OwnedHandle::from_raw_handle(job))
            };
            // SAFETY: both handles are open for the whole call.
            let job = job.filter(|job| unsafe {
                AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) != 0
            });
            Family { child, job }
        }
    }

    impl Drop for Family {
        fn drop(&mut self) {
            #[cfg(unix)]
            kill_group(self.child.id());
            #[cfg(windows)]
            if let Some(job) = &self.job {
                // SAFETY: the job is open until this value is gone.
                unsafe {
                    windows_sys::Win32::System::JobObjects::TerminateJobObject(
                        std::os::windows::io::AsRawHandle::as_raw_handle(job),
                        1,
                    )
                };
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn drain(
        from: Option<impl Read + Send + 'static>,
        max: usize,
        full: &Arc<AtomicBool>,
    ) -> Receiver<Vec<u8>> {
        let (tx, rx) = sync_channel(1);
        let full = full.clone();
        if let Some(from) = from {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = from.take(max as u64 + 1).read_to_end(&mut buf);
                full.fetch_or(buf.len() > max, Ordering::Relaxed);
                let _ = tx.send(buf);
            });
        }
        rx
    }

    pub fn run(
        cmd: &mut Command,
        limits: Limits,
        cancelled: impl Fn() -> bool,
        input: impl FnOnce(&mut dyn Write) -> io::Result<()> + Send + 'static,
    ) -> Result<Vec<u8>, String> {
        let program = std::path::Path::new(cmd.get_program())
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let said = |text: &str, more: &str| fill(text, &[("program", &program), ("error", more)]);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| said(tr("{program} does not start: {error}"), &e.to_string()))?;
        let mut family = Family::of(child);
        let child = &mut family.child;
        let full = Arc::new(AtomicBool::new(false));
        let out = drain(child.stdout.take(), limits.output, &full);
        let err = drain(child.stderr.take(), MAX_MESSAGE, &Arc::default());
        let (fed_tx, fed) = sync_channel(1);
        if let Some(mut stdin) = child.stdin.take() {
            std::thread::spawn(move || {
                let _ = fed_tx.send(input(&mut stdin));
            });
        }
        let started = Instant::now();
        let status = loop {
            if let Some(s) = family.ended().map_err(|e| e.to_string())? {
                break s;
            }
            let why = if cancelled() {
                tr("Cancelled").to_string()
            } else if full.load(Ordering::Relaxed) {
                said(tr("{program} returned too much data"), "")
            } else if started.elapsed() > limits.timeout {
                said(tr("{program} took too long and was stopped"), "")
            } else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            #[cfg(windows)]
            if family.job.is_none() {
                kill_tree(&mut family.child);
            }
            return Err(why);
        };
        if let Ok(Err(e)) = fed.recv_timeout(GRACE)
            && e.kind() != io::ErrorKind::BrokenPipe
        {
            return Err(e.to_string());
        }
        if full.load(Ordering::Relaxed) {
            return Err(said(tr("{program} returned too much data"), ""));
        }
        if !status.success() {
            let text = err.recv_timeout(GRACE).unwrap_or_default();
            let text = String::from_utf8_lossy(&text);
            let line = text.lines().map(str::trim).find(|l| !l.is_empty());
            let line = line.map_or_else(|| status.to_string(), str::to_string);
            return Err(said(tr("{program}: {error}"), &line));
        }
        let late = |_| said(tr("{program} did not finish its output"), "");
        let bytes = out.recv_timeout(GRACE).map_err(late)?;
        if full.load(Ordering::Relaxed) {
            return Err(said(tr("{program} returned too much data"), ""));
        }
        Ok(bytes)
    }

    #[cfg(all(test, windows))]
    mod windows_tests {
        use super::*;
        use std::os::windows::process::CommandExt;

        #[test]
        fn a_slow_program_is_killed_with_its_children() {
            let dir = tempfile::tempdir().unwrap();
            let mark = dir.path().join("late");
            let mut c = Command::new("cmd");
            c.current_dir(dir.path()).raw_arg(
                r#"/c start /b cmd /c "ping -n 8 127.0.0.1 >nul & echo x >late" & ping -n 30 127.0.0.1 >nul"#,
            );
            let limits = Limits {
                timeout: Duration::from_millis(500),
                output: 1000,
            };
            let t = Instant::now();
            let e = run(&mut c, limits, || false, |_| Ok(())).unwrap_err();
            assert!(e.contains("too long"), "{e}");
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_secs(9).saturating_sub(t.elapsed()));
            assert!(!mark.exists());
        }
    }

    #[cfg(all(test, unix))]
    mod tests {
        use super::*;

        const SMALL: Limits = Limits {
            timeout: Duration::from_secs(20),
            output: 1000,
        };

        fn sh(script: &str, limits: Limits, input: &'static [u8]) -> Result<Vec<u8>, String> {
            let mut c = Command::new("sh");
            run(
                c.args(["-c", script]),
                limits,
                || false,
                |w| w.write_all(input),
            )
        }

        #[test]
        fn input_goes_in_and_output_comes_back() {
            assert_eq!(
                sh("cat; echo end", SMALL, b"a -> b "),
                Ok(b"a -> b end\n".to_vec())
            );
        }

        #[test]
        fn a_failure_shows_the_first_line_of_the_message() {
            let e = sh(
                "echo; echo 'err: 1:2 bad' >&2; echo more >&2; exit 3",
                SMALL,
                b"",
            );
            assert_eq!(e, Err("sh: err: 1:2 bad".into()));
        }

        #[test]
        fn too_much_output_stops_the_program() {
            let e = sh("yes", SMALL, b"").unwrap_err();
            assert!(e.contains("too much"), "{e}");
        }

        #[test]
        fn a_slow_program_is_killed_with_its_children() {
            let dir = tempfile::tempdir().unwrap();
            let mark = dir.path().join("late");
            let script = format!("(sleep 1; touch '{}') & sleep 30", mark.display());
            let limits = Limits {
                timeout: Duration::from_millis(200),
                ..SMALL
            };
            let t = Instant::now();
            let e = sh(&script, limits, b"").unwrap_err();
            assert!(e.contains("too long"), "{e}");
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1500));
            assert!(!mark.exists());
        }

        #[test]
        fn children_end_with_the_program_however_it_ends() {
            let dir = tempfile::tempdir().unwrap();
            for (i, end) in ["exit 0", "echo bad >&2; exit 1"].iter().enumerate() {
                let mark = dir.path().join(i.to_string());
                let quiet = "</dev/null >/dev/null 2>&1";
                let late = format!("(sleep 1; touch '{}') {quiet} & {end}", mark.display());
                assert_eq!(sh(&late, SMALL, b"").is_ok(), i == 0);
            }
            std::thread::sleep(Duration::from_millis(1500));
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        }

        #[test]
        fn an_ended_program_keeps_its_number_until_its_group_is_gone() {
            for (script, code, signal) in [("exit 3", Some(3), None), ("kill -9 $$", None, Some(9))]
            {
                use std::os::unix::process::{CommandExt, ExitStatusExt};
                let mut sh = Command::new("sh");
                sh.args(["-c", script]).process_group(0);
                let mut family = Family::of(sh.spawn().unwrap());
                let status = loop {
                    match family.ended().unwrap() {
                        Some(s) => break s,
                        None => std::thread::sleep(Duration::from_millis(5)),
                    }
                };
                assert_eq!((status.code(), status.signal()), (code, signal));
                assert!(family.ended().unwrap().is_some(), "not reaped yet");
            }
        }

        #[test]
        fn a_missing_program_is_named() {
            let mut c = Command::new("/no/such/d2");
            let e = run(&mut c, SMALL, || false, |_| Ok(())).unwrap_err();
            assert!(e.starts_with("d2 does not start"), "{e}");
            assert!(find("no-such-program-here").is_none());
            assert!(find("sh").is_some());
        }
    }
}
