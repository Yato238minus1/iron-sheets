use crate::command::Command;
use crate::i18n::{fill, tr};
use crate::platform::Platform;
use crate::state::AppState;
use crossbeam_channel::TryRecvError;
use iron_sheets_core::applink::{AppLink, LinkError, OPEN_ARG, Unresolved, is_app_link};
use std::path::Path;

pub const DESKTOP_FILE: &str = "iron-sheets-links.desktop";
pub const REG_KEY: &str = r"HKCU\Software\Classes\iron-sheets";

pub(crate) fn execute<U>(
    st: &mut AppState<U>,
    platform: &mut dyn Platform,
    cmd: Command,
) -> Option<Command> {
    match cmd {
        Command::OpenUrl(u) if is_app_link(&u) => open(st, &u),
        Command::CopyAppLink { path, at_caret } => {
            copy(st, platform, &path, at_caret);
            None
        }
        Command::AppLinks(job) => {
            start_job(st, job);
            None
        }
        c => Some(c),
    }
}

fn error_text(e: LinkError) -> &'static str {
    match e {
        LinkError::NotALink => tr("it does not start with iron-sheets://open?"),
        LinkError::NoRoot => tr("it names no workspace folder (root=)"),
        LinkError::NoPath => tr("it names no file (path=)"),
        LinkError::BadPath => tr("its path leaves the workspace folder"),
        LinkError::BadLine => tr("its line is not a number from 1 on"),
        LinkError::BadEncoding => tr("it is not correctly encoded"),
    }
}

fn open<U>(st: &mut AppState<U>, url: &str) -> Option<Command> {
    if let Some(ticket) = iron_sheets_core::applink::join_ticket(url) {
        return join(st, ticket);
    }
    if iron_sheets_core::applink::is_join_link(url) {
        st.status.error(fill(
            tr("Cannot open the iron-sheets link: {error}"),
            &[("error", tr("it is a join link without a ticket"))],
        ));
        return None;
    }
    let link = match AppLink::parse(url) {
        Ok(l) => l,
        Err(e) => {
            st.status.error(fill(
                tr("Cannot open the iron-sheets link: {error}"),
                &[("error", error_text(e))],
            ));
            return None;
        }
    };
    let new_tab = st.config.links_new_tab;
    if link.heading.is_some() && link.line.is_some() {
        st.status.info(tr(
            "The link names a heading and a line: it opens at the heading",
        ));
    }
    match link.resolve(&st.workspace.roots) {
        Ok(path) => Some(match link.heading {
            Some(h) => Command::OpenLink {
                note: String::new(),
                heading: Some(h),
                from: Some(path),
                new_tab,
            },
            None => Command::OpenPath {
                path,
                new_tab,
                line: link.line.map(|l| l - 1),
            },
        }),
        Err(Unresolved::NoRoot(root)) => {
            st.notify(
                fill(
                    tr("The link needs a workspace folder named {root}: add it, then open the link again"),
                    &[("root", &root)],
                ),
                Some((tr("Add folder"), Command::AddRootDialog)),
                12,
            );
            None
        }
        Err(Unresolved::NoFile(path)) => Some(Command::OpenPath {
            path,
            new_tab: true,
            line: link.line.map(|l| l - 1),
        }),
    }
}

#[cfg(feature = "collab")]
fn join<U>(st: &mut AppState<U>, ticket: String) -> Option<Command> {
    st.commands
        .push(Command::Collab(crate::collab::session::Op::JoinLink(
            ticket,
        )));
    None
}

#[cfg(not(feature = "collab"))]
fn join<U>(st: &mut AppState<U>, _: String) -> Option<Command> {
    st.status.error(tr(
        "This link joins a live share: this build of iron sheets has no live share",
    ));
    None
}

fn copy<U>(st: &mut AppState<U>, platform: &mut dyn Platform, path: &Path, at_caret: bool) {
    let Some(mut link) = AppLink::for_file(&st.workspace.roots, path) else {
        st.status.error(fill(
            tr("{path} is not in a workspace folder"),
            &[("path", &path.display().to_string())],
        ));
        return;
    };
    if at_caret {
        link.line = caret_line(st, path);
    }
    let url = link.to_url();
    platform.clipboard_set(&url);
    st.status.info(fill(tr("Copied {link}"), &[("link", &url)]));
}

fn caret_line<U>(st: &AppState<U>, path: &Path) -> Option<u32> {
    let tab = st
        .tabs
        .active_tab()
        .filter(|t| t.path == path)
        .or_else(|| st.tabs.tabs.iter().find(|t| t.path == path))?;
    let at = tab.cursor.as_ref()?.start;
    let text = &st.docs.get(path)?.text;
    let before = text.get(..at.min(text.len()))?;
    u32::try_from(before.matches('\n').count() + 1).ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkJob {
    Check,
    Register,
    Unregister,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkState {
    Here,
    Elsewhere(String),
    Off,
}

pub type LinkReply = (LinkJob, Result<LinkState, String>);

fn start_job<U>(st: &mut AppState<U>, job: LinkJob) {
    if st.link_registration.is_some() {
        return;
    }
    let (tx, rx) = crossbeam_channel::bounded(1);
    let waker = st.waker.clone();
    std::thread::spawn(move || {
        let r = program_file(std::env::current_exe()).and_then(|exe| {
            match job {
                LinkJob::Check => {}
                LinkJob::Register => register_with_os(&exe)?,
                LinkJob::Unregister => {
                    if may_unregister(&check_with_os(&exe)?)? {
                        unregister_with_os(&exe)?;
                    }
                }
            }
            check_with_os(&exe)
        });
        let _ = tx.send((job, r));
        waker.wake();
    });
    st.link_registration = Some(rx);
}

fn program_file(exe: std::io::Result<std::path::PathBuf>) -> Result<std::path::PathBuf, String> {
    crate::restart::existing(exe.map_err(|e| e.to_string())?)
        .ok_or_else(|| tr("the program file is gone").to_string())
}

fn may_unregister(now: &LinkState) -> Result<bool, String> {
    match now {
        LinkState::Here => Ok(true),
        LinkState::Off => Ok(false),
        LinkState::Elsewhere(other) => Err(fill(
            tr("registered for another program: {program}"),
            &[("program", other)],
        )),
    }
}

pub fn status_line<U>(st: &AppState<U>) -> Option<String> {
    if st.link_registration.is_some() {
        return Some(tr("checking…").to_string());
    }
    Some(match st.link_state.as_ref()? {
        Ok(LinkState::Here) => tr("Registered: iron-sheets links open in this program").to_string(),
        Ok(LinkState::Elsewhere(other)) => fill(
            tr("Registered for another program: {program}"),
            &[("program", other)],
        ),
        Ok(LinkState::Off) => tr("Not registered").to_string(),
        Err(e) => fill(tr("Failed: {error}"), &[("error", e)]),
    })
}

pub fn poll<U>(st: &mut AppState<U>) -> bool {
    if st.link_server.is_none() {
        let waker = st.waker.clone();
        let _ = std::fs::remove_file(st.dirs.cache.join("link-handoff"));
        st.link_server = Some(iron_sheets_core::handoff::serve(
            &st.dirs.handoff(),
            move || waker.wake(),
        ));
    }
    let links: Vec<String> = st
        .link_server
        .iter()
        .flatten()
        .flat_map(|s| s.links.try_iter())
        .collect();
    let raise = !links.is_empty();
    st.commands.extend(links.into_iter().map(|l| {
        if iron_sheets_core::applink::is_app_link(&l) {
            return Command::OpenUrl(l);
        }
        Command::OpenPath {
            path: l.into(),
            new_tab: true,
            line: None,
        }
    }));
    poll_registration(st);
    raise
}

fn poll_registration<U>(st: &mut AppState<U>) {
    let Some(rx) = &st.link_registration else {
        return;
    };
    let (job, r) = match rx.try_recv() {
        Ok(r) => r,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => {
            (LinkJob::Check, Err(tr("the worker stopped").to_string()))
        }
    };
    st.link_registration = None;
    match (&r, job) {
        (_, LinkJob::Check) => {}
        (Ok(_), LinkJob::Register) => st
            .status
            .info(tr("iron-sheets links now open in this program")),
        (Ok(_), LinkJob::Unregister) => st
            .status
            .info(tr("iron-sheets links are no longer registered")),
        (Err(e), LinkJob::Unregister) => st.status.error(fill(
            tr("Could not unregister iron-sheets links: {error}"),
            &[("error", e)],
        )),
        (Err(e), LinkJob::Register) => st.status.error(fill(
            tr("Could not register iron-sheets links: {error}"),
            &[("error", e)],
        )),
    }
    st.link_state = Some(r);
}

#[cfg(target_os = "linux")]
fn applications_dir() -> Result<std::path::PathBuf, String> {
    use std::path::PathBuf;
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .ok_or_else(|| tr("no home folder").to_string())?;
    Ok(data.join("applications"))
}

#[cfg(target_os = "linux")]
fn quiet(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::process::Stdio;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
}

#[cfg(target_os = "linux")]
fn register_with_os(exe: &Path) -> Result<(), String> {
    use std::process::Command as Proc;
    let dir = applications_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(DESKTOP_FILE), desktop_entry(exe)?).map_err(|e| e.to_string())?;
    let st = quiet(Proc::new("xdg-mime").args([
        "default",
        DESKTOP_FILE,
        "x-scheme-handler/iron-sheets",
    ]))
    .status()
    .map_err(|e| format!("xdg-mime: {e}"))?;
    if !st.success() {
        return Err(format!("xdg-mime: {st}"));
    }
    let _ = quiet(Proc::new("update-desktop-database").arg(&dir)).status();
    Ok(())
}

#[cfg(target_os = "linux")]
fn unregister_with_os(_: &Path) -> Result<(), String> {
    let dir = applications_dir()?;
    match std::fs::remove_file(dir.join(DESKTOP_FILE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    let _ = quiet(std::process::Command::new("update-desktop-database").arg(&dir)).status();
    Ok(())
}

#[cfg(target_os = "linux")]
fn check_with_os(exe: &Path) -> Result<LinkState, String> {
    use std::process::{Command as Proc, Stdio};
    let file = std::fs::read_to_string(applications_dir()?.join(DESKTOP_FILE)).ok();
    let default = Proc::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/iron-sheets"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    linux_state(file.as_deref(), default.as_deref(), &desktop_entry(exe)?)
}

#[cfg(windows)]
const CP_OEM: u32 = 1;

#[cfg(windows)]
fn console_text(bytes: &[u8], codepage: u32) -> String {
    use windows_sys::Win32::Globalization::MultiByteToWideChar;
    let len = i32::try_from(bytes.len()).unwrap_or(0);
    let mut wide = vec![0u16; bytes.len()];
    // SAFETY: both pointers are valid for the `len` units passed with them.
    let n =
        unsafe { MultiByteToWideChar(codepage, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), len) };
    String::from_utf16_lossy(&wide[..usize::try_from(n).unwrap_or(0)])
}

#[cfg(windows)]
fn reg(args: &[String]) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command as Proc, Stdio};
    Proc::new("reg")
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| format!("reg: {e}"))
}

#[cfg(windows)]
fn register_with_os(exe: &Path) -> Result<(), String> {
    for args in reg_commands(exe) {
        let out = reg(&args)?;
        if !out.status.success() {
            return Err(format!("reg: {}", console_text(&out.stderr, CP_OEM).trim()));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn unregister_with_os(exe: &Path) -> Result<(), String> {
    let out = reg(&reg_delete())?;
    if !out.status.success() && check_with_os(exe)? == LinkState::Here {
        return Err(format!("reg: {}", console_text(&out.stderr, CP_OEM).trim()));
    }
    Ok(())
}

#[cfg(windows)]
fn check_with_os(exe: &Path) -> Result<LinkState, String> {
    let out = reg(&reg_query())?;
    Ok(windows_state(
        out.status.success(),
        &console_text(&out.stdout, CP_OEM),
        exe,
    ))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn register_with_os(_: &Path) -> Result<(), String> {
    Err(tr("not supported on this system").to_string())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn unregister_with_os(_: &Path) -> Result<(), String> {
    Err(tr("not supported on this system").to_string())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn check_with_os(_: &Path) -> Result<LinkState, String> {
    Err(tr("not supported on this system").to_string())
}

pub fn linux_state(
    file: Option<&str>,
    default: Option<&str>,
    ours: &str,
) -> Result<LinkState, String> {
    let Some(default) = default.map(str::trim) else {
        return match file {
            Some(_) => Err(tr("xdg-mime not found").to_string()),
            None => Ok(LinkState::Off),
        };
    };
    if default.is_empty() {
        return Ok(LinkState::Off);
    }
    if default != DESKTOP_FILE {
        return Ok(LinkState::Elsewhere(default.to_string()));
    }
    Ok(match file {
        None => LinkState::Off,
        Some(f) if f == ours => LinkState::Here,
        Some(f) => LinkState::Elsewhere(
            f.lines()
                .find_map(|l| l.strip_prefix("Exec="))
                .unwrap_or(DESKTOP_FILE)
                .to_string(),
        ),
    })
}

pub fn windows_state(found: bool, query: &str, exe: &Path) -> LinkState {
    let value = query
        .lines()
        .find_map(|l| l.split_once("REG_SZ"))
        .map(|(_, v)| v.trim());
    match value {
        Some(v) if found && v == reg_target(exe) => LinkState::Here,
        Some(v) if found => LinkState::Elsewhere(v.to_string()),
        _ => LinkState::Off,
    }
}

fn reg_target(exe: &Path) -> String {
    format!("\"{}\" {OPEN_ARG} \"%1\"", exe.display())
}

pub fn reg_query() -> Vec<String> {
    vec![
        "query".into(),
        format!(r"{REG_KEY}\shell\open\command"),
        "/ve".into(),
    ]
}

pub fn reg_delete() -> Vec<String> {
    ["delete", REG_KEY, "/f"].map(String::from).to_vec()
}

pub fn desktop_entry(exe: &Path) -> Result<String, String> {
    let path = exe
        .to_str()
        .filter(|p| !p.contains(['\n', '\r']))
        .ok_or_else(|| {
            tr("the program's path cannot be written into a desktop entry").to_string()
        })?;
    let mut quoted = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(c);
            }
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=iron sheets links\nExec={quoted} {OPEN_ARG} %u\nNoDisplay=true\nTerminal=false\nMimeType=x-scheme-handler/iron-sheets;\n"
    ))
}

pub fn reg_commands(exe: &Path) -> Vec<Vec<String>> {
    let open = format!(r"{REG_KEY}\shell\open\command");
    let target = reg_target(exe);
    [
        vec!["add", REG_KEY, "/ve", "/d", "URL:iron-sheets link", "/f"],
        vec!["add", REG_KEY, "/v", "URL Protocol", "/d", "", "/f"],
        vec!["add", &open, "/ve", "/d", &target, "/f"],
    ]
    .into_iter()
    .map(|a| a.into_iter().map(String::from).collect())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::state_with_roots;
    use std::path::PathBuf;

    #[derive(Default)]
    struct Clip(Option<String>);
    impl Platform for Clip {
        fn waker(&self) -> std::sync::Arc<dyn crate::platform::Waker> {
            std::sync::Arc::new(crate::test_support::NoopWaker)
        }
        fn clipboard_set(&mut self, text: &str) {
            self.0 = Some(text.to_string());
        }
        fn close_window(&mut self) {}
        fn set_title(&mut self, _: &str) {}
    }

    #[test]
    fn copy_and_open_a_link_to_a_note_and_its_line() {
        let (dir, mut st) = state_with_roots(&["Notes"], &[]);
        let root = dir.path().join("Notes");
        let note = root.join("sub dir").join("Plan.md");
        std::fs::create_dir_all(note.parent().unwrap()).unwrap();
        std::fs::write(&note, "a\nb\nc\n").unwrap();
        let mut clip = Clip::default();
        let copy = |st: &mut crate::state::AppState, clip: &mut Clip, at_caret| {
            execute(
                st,
                clip,
                Command::CopyAppLink {
                    path: note.clone(),
                    at_caret,
                },
            )
        };
        assert!(copy(&mut st, &mut clip, false).is_none());
        assert_eq!(
            clip.0.as_deref(),
            Some("iron-sheets://open?root=Notes&path=sub%20dir/Plan.md")
        );
        st.docs.open(&note).unwrap();
        let i = st.tabs.push_tab(
            note.clone(),
            iron_sheets_core::config::ViewMode::Source,
            true,
        );
        st.tabs.active = Some(i);
        st.tabs.tabs[i].cursor = Some(4..4);
        copy(&mut st, &mut clip, true);
        let url = clip.0.clone().unwrap();
        assert_eq!(
            url,
            "iron-sheets://open?root=Notes&path=sub%20dir/Plan.md&line=3"
        );
        match execute(&mut st, &mut clip, Command::OpenUrl(url)) {
            Some(Command::OpenPath { path, line, .. }) => {
                assert_eq!((path, line), (note.clone(), Some(2)));
            }
            other => panic!("{other:?}"),
        }
        match execute(
            &mut st,
            &mut clip,
            Command::OpenUrl(
                "iron-sheets://open?root=Notes&path=sub%20dir/Plan.md&line=2#Goals".into(),
            ),
        ) {
            Some(Command::OpenLink {
                note: n,
                heading,
                from,
                ..
            }) => assert_eq!(
                (n.as_str(), heading.as_deref(), from),
                ("", Some("Goals"), Some(note.clone()))
            ),
            other => panic!("{other:?}"),
        }
        assert!(
            st.status
                .current()
                .is_some_and(|m| !m.error && m.text.contains("opens at the heading"))
        );
        let outside = dir.path().join("x.md");
        copy_outside(&mut st, &mut clip, outside);
        assert!(st.status.current().is_some_and(|m| m.error));
    }

    fn copy_outside(st: &mut crate::state::AppState, clip: &mut Clip, path: PathBuf) {
        clip.0 = None;
        execute(
            st,
            clip,
            Command::CopyAppLink {
                path,
                at_caret: false,
            },
        );
        assert_eq!(clip.0, None);
    }

    #[test]
    fn a_join_link_without_a_ticket_says_so() {
        let (_dir, mut st) = state_with_roots(&["Notes"], &[]);
        let mut clip = Clip::default();
        execute(
            &mut st,
            &mut clip,
            Command::OpenUrl("iron-sheets://join".into()),
        );
        assert!(
            st.status
                .current()
                .is_some_and(|m| m.error && m.text.contains("join link without a ticket"))
        );
    }

    #[test]
    fn a_join_link_asks_to_join_or_says_that_live_share_is_missing() {
        let (_dir, mut st) = state_with_roots(&["Notes"], &[]);
        st.commands.clear();
        let mut clip = Clip::default();
        let cmd = execute(
            &mut st,
            &mut clip,
            Command::OpenUrl("iron-sheets:join/?ticket=iron-sheets-share-3-%41b".into()),
        );
        assert!(cmd.is_none(), "{cmd:?}");
        #[cfg(feature = "collab")]
        assert!(matches!(
            st.commands.as_slice(),
            [Command::Collab(crate::collab::session::Op::JoinLink(t))] if t == "iron-sheets-share-3-Ab"
        ));
        #[cfg(not(feature = "collab"))]
        {
            assert!(
                st.status
                    .current()
                    .is_some_and(|m| m.error && m.text.contains("live share"))
            );
        }
    }

    #[test]
    fn a_link_that_cannot_open_says_why_and_offers_the_next_step() {
        let (_dir, mut st) = state_with_roots(&["Notes"], &[]);
        let mut clip = Clip::default();
        let open = |st: &mut crate::state::AppState, clip: &mut Clip, u: &str| {
            execute(st, clip, Command::OpenUrl(u.into()))
        };
        assert!(open(&mut st, &mut clip, "iron-sheets://open?root=Work&path=a.md").is_none());
        let n = st.notice.take().expect("notice");
        assert!(n.text.contains("Work"), "{}", n.text);
        assert!(matches!(n.action, Some((_, Command::AddRootDialog))));
        assert!(matches!(
            open(
                &mut st,
                &mut clip,
                "iron-sheets://open?root=Notes&path=gone.md&line=3"
            ),
            Some(Command::OpenPath { path, new_tab: true, line: Some(2) }) if path.ends_with("gone.md")
        ));
        assert!(
            open(
                &mut st,
                &mut clip,
                "iron-sheets://open?root=Notes&path=../x.md"
            )
            .is_none()
        );
        assert!(
            st.status
                .current()
                .is_some_and(|m| m.error && m.text.contains("leaves the workspace folder"))
        );
        assert!(matches!(
            open(&mut st, &mut clip, "https://x.org"),
            Some(Command::OpenUrl(_))
        ));
    }

    #[test]
    fn a_link_on_the_command_line_is_opened_not_taken_for_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Notes");
        std::fs::create_dir_all(&root).unwrap();
        let url = "iron-sheets://open?root=Notes&path=a.md";
        let mut opts = crate::state::AppOptions::new(iron_sheets_core::paths::AppDirs::at(
            &dir.path().join("home"),
        ));
        opts.paths = vec![root, PathBuf::from(url)];
        let st = crate::state::AppState::new(
            std::sync::Arc::new(crate::test_support::NoopWaker),
            opts,
            (),
        );
        assert_eq!(st.workspace.roots.len(), 1);
        assert!(
            st.commands
                .iter()
                .any(|c| matches!(c, Command::OpenUrl(u) if u == url))
        );
        assert!(
            !st.commands
                .iter()
                .any(|c| matches!(c, Command::OpenPath { .. }))
        );
    }

    #[test]
    fn a_link_handed_over_by_a_second_process_opens_here() {
        let dir = tempfile::tempdir().unwrap();
        let opts = crate::state::AppOptions::new(iron_sheets_core::paths::AppDirs::at(dir.path()));
        let mut st = crate::state::AppState::new(
            std::sync::Arc::new(crate::test_support::NoopWaker),
            opts,
            (),
        );
        st.commands.clear();
        assert!(!poll(&mut st));
        let url = "iron-sheets://open?root=Notes&path=a.md";
        let t0 = std::time::Instant::now();
        while !iron_sheets_core::handoff::hand_over(&st.dirs.handoff(), &[url]) {
            assert!(t0.elapsed().as_secs() < 5, "the link server never listened");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(poll(&mut st), "the window is raised");
        assert!(matches!(&st.commands[..], [Command::OpenUrl(u)] if u == url));
    }

    #[test]
    fn the_os_registration_points_at_this_program() {
        let e = desktop_entry(Path::new("/opt/iron sheets/bin/iron-sheets")).unwrap();
        assert!(
            e.contains("\nExec=\"/opt/iron sheets/bin/iron-sheets\" --open-link %u\n"),
            "{e}"
        );
        assert!(e.contains("\nMimeType=x-scheme-handler/iron-sheets;\n"));
        assert!(e.contains("\nNoDisplay=true\n"));
        let odd = desktop_entry(Path::new("/x/100%$a")).unwrap();
        assert!(
            odd.contains("Exec=\"/x/100%%\\\\$a\" --open-link %u"),
            "{odd}"
        );
        assert!(desktop_entry(Path::new("/x/a\nExec=evil")).is_err());
        let r = reg_commands(Path::new(r"C:\Apps\iron-sheets.exe"));
        assert_eq!(r.len(), 3);
        assert_eq!(r[0][..2], ["add", r"HKCU\Software\Classes\iron-sheets"]);
        assert!(r[1].windows(2).any(|w| w == ["/v", "URL Protocol"]));
        assert_eq!(
            r[2],
            [
                "add",
                r"HKCU\Software\Classes\iron-sheets\shell\open\command",
                "/ve",
                "/d",
                r#""C:\Apps\iron-sheets.exe" --open-link "%1""#,
                "/f"
            ]
        );
    }

    #[test]
    fn the_registration_state_is_read_from_the_os_answers() {
        let ours = desktop_entry(Path::new("/opt/iron-sheets")).unwrap();
        let other = ours.replace("/opt/iron-sheets", "/old/iron-sheets");
        let ok = |s| Ok::<LinkState, String>(s);
        let d = Some("iron-sheets-links.desktop\n");
        assert_eq!(linux_state(Some(&ours), d, &ours), ok(LinkState::Here));
        assert_eq!(linux_state(None, Some(""), &ours), ok(LinkState::Off));
        assert_eq!(
            linux_state(Some(&ours), Some(""), &ours),
            ok(LinkState::Off)
        );
        assert_eq!(linux_state(None, d, &ours), ok(LinkState::Off));
        assert_eq!(linux_state(None, None, &ours), ok(LinkState::Off));
        assert!(
            linux_state(Some(&ours), None, &ours).is_err_and(|e| e.contains("xdg-mime")),
            "a desktop file without xdg-mime is not reported as off"
        );
        assert_eq!(
            linux_state(Some(&ours), Some("browser.desktop\n"), &ours),
            ok(LinkState::Elsewhere("browser.desktop".into()))
        );
        assert_eq!(
            linux_state(Some(&other), Some("iron-sheets-links.desktop"), &ours),
            ok(LinkState::Elsewhere(
                "\"/old/iron-sheets\" --open-link %u".into()
            ))
        );
        let exe = Path::new(r"C:\Apps\iron-sheets.exe");
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Classes\\iron-sheets\\shell\\open\\command\r\n    (Standard)    REG_SZ    \"C:\\Apps\\iron-sheets.exe\" --open-link \"%1\"\r\n\r\n";
        assert_eq!(windows_state(true, out, exe), LinkState::Here);
        assert_eq!(windows_state(false, "", exe), LinkState::Off);
        assert_eq!(
            windows_state(true, out, Path::new(r"D:\x.exe")),
            LinkState::Elsewhere(r#""C:\Apps\iron-sheets.exe" --open-link "%1""#.into())
        );
        assert_eq!(
            reg_query(),
            ["query", &format!(r"{REG_KEY}\shell\open\command"), "/ve"]
        );
        assert_eq!(reg_delete(), ["delete", REG_KEY, "/f"]);
    }

    #[cfg(windows)]
    #[test]
    fn reg_output_in_the_console_code_page_keeps_umlauts() {
        let exe = Path::new(r"C:\Users\Jürgen\iron-sheets.exe");
        let out = b"    (Standard)    REG_SZ    \"C:\\Users\\J\x81rgen\\iron-sheets.exe\" --open-link \"%1\"\r\n";
        assert_eq!(
            windows_state(true, &console_text(out, 850), exe),
            LinkState::Here
        );
    }

    #[test]
    fn unregister_removes_only_this_programs_registration() {
        assert_eq!(may_unregister(&LinkState::Here), Ok(true));
        assert_eq!(may_unregister(&LinkState::Off), Ok(false));
        assert!(
            may_unregister(&LinkState::Elsewhere("other.exe".into()))
                .is_err_and(|e| e.contains("other.exe"))
        );
    }

    #[test]
    fn jobs_use_the_program_file_under_its_name_before_a_self_update() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("iron-sheets");
        std::fs::write(&exe, "").unwrap();
        let deleted = PathBuf::from(format!("{} (deleted)", exe.display()));
        assert_eq!(program_file(Ok(deleted)), Ok(exe));
        assert!(program_file(Ok(dir.path().join("gone"))).is_err());
        assert!(program_file(Err(std::io::Error::other("x"))).is_err());
    }

    #[test]
    fn the_settings_line_says_where_links_open() {
        let (_dir, mut st) = state_with_roots(&["Notes"], &[]);
        assert_eq!(status_line(&st), None);
        st.link_state = Some(Ok(LinkState::Here));
        assert!(status_line(&st).unwrap().contains("this program"));
        st.link_state = Some(Ok(LinkState::Elsewhere("other.desktop".into())));
        assert!(status_line(&st).unwrap().contains("other.desktop"));
        st.link_state = Some(Err("denied".into()));
        assert!(status_line(&st).unwrap().contains("denied"));
        st.link_state = Some(Ok(LinkState::Off));
        assert!(status_line(&st).unwrap().contains("Not registered"));
    }
}
