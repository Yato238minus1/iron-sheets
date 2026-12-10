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
        Command::RegisterAppLinks => {
            register(st);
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
    #[cfg(feature = "collab")]
    {
        let ticket = crate::collab::wire::ticket_text(url);
        if ticket != url.trim() {
            (st.collab.join_text, st.collab.join_error) = (ticket.to_string(), None);
            return Some(Command::Collab(crate::collab::session::Op::OpenPanel));
        }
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
        st.status
            .info(tr("The link names a heading and a line: it opens at the heading"));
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
        Err(Unresolved::NoFile(p)) => {
            let shown = p.display().to_string();
            let action = p
                .ancestors()
                .skip(1)
                .find(|a| a.is_dir())
                .map(|d| (tr("Show folder"), Command::RevealInFileManager(d.to_path_buf())));
            st.notify(
                fill(
                    tr("The linked file does not exist here: {path}"),
                    &[("path", &shown)],
                ),
                action,
                12,
            );
            None
        }
    }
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

fn register<U>(st: &mut AppState<U>) {
    if st.link_registration.is_some() {
        return;
    }
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            st.status.error(fill(
                tr("Could not register iron-sheets links: {error}"),
                &[("error", &e.to_string())],
            ));
            return;
        }
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let waker = st.waker.clone();
    std::thread::spawn(move || {
        let _ = tx.send(register_with_os(&exe));
        waker.wake();
    });
    st.link_registration = Some(rx);
}

pub fn poll<U>(st: &mut AppState<U>) {
    let Some(rx) = &st.link_registration else {
        return;
    };
    let r = match rx.try_recv() {
        Ok(r) => r,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => Err(tr("the worker stopped").to_string()),
    };
    st.link_registration = None;
    match r {
        Ok(()) => st
            .status
            .info(tr("iron-sheets links now open in this program")),
        Err(e) => st.status.error(fill(
            tr("Could not register iron-sheets links: {error}"),
            &[("error", &e)],
        )),
    }
}

#[cfg(target_os = "linux")]
fn register_with_os(exe: &Path) -> Result<(), String> {
    use std::path::PathBuf;
    use std::process::{Command as Proc, Stdio};
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
        })
        .ok_or_else(|| tr("no home folder").to_string())?;
    let dir = data.join("applications");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(DESKTOP_FILE), desktop_entry(exe)?).map_err(|e| e.to_string())?;
    let st = Proc::new("xdg-mime")
        .args(["default", DESKTOP_FILE, "x-scheme-handler/iron-sheets"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("xdg-mime: {e}"))?;
    if !st.success() {
        return Err(format!("xdg-mime: {st}"));
    }
    let _ = Proc::new("update-desktop-database")
        .arg(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

#[cfg(windows)]
fn register_with_os(exe: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command as Proc, Stdio};
    for args in reg_commands(exe) {
        let out = Proc::new("reg")
            .args(&args)
            .stdin(Stdio::null())
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("reg: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "reg: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn register_with_os(_: &Path) -> Result<(), String> {
    Err(tr("not supported on this system").to_string())
}

pub fn desktop_entry(exe: &Path) -> Result<String, String> {
    let path = exe
        .to_str()
        .filter(|p| !p.contains(['\n', '\r']))
        .ok_or_else(|| tr("the program's path cannot be written into a desktop entry").to_string())?;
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
    let target = format!("\"{}\" {OPEN_ARG} \"%1\"", exe.display());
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
        let i = st
            .tabs
            .push_tab(note.clone(), iron_sheets_core::config::ViewMode::Source, true);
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
                assert_eq!((path, line), (note.clone(), Some(2)))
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

    #[cfg(feature = "collab")]
    #[test]
    fn a_join_link_fills_the_join_field_and_joins_only_on_request() {
        let (_dir, mut st) = state_with_roots(&["Notes"], &[]);
        let mut clip = Clip::default();
        let cmd = execute(
            &mut st,
            &mut clip,
            Command::OpenUrl("iron-sheets://join?ticket=iron-sheets-share-2-00".into()),
        );
        assert!(matches!(
            cmd,
            Some(Command::Collab(crate::collab::session::Op::OpenPanel))
        ));
        assert_eq!(st.collab.join_text, "iron-sheets-share-2-00");
        assert!(st.collab.sessions.is_empty());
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
        assert!(open(&mut st, &mut clip, "iron-sheets://open?root=Notes&path=gone.md").is_none());
        let n = st.notice.take().expect("notice");
        assert!(n.text.contains("gone.md"), "{}", n.text);
        assert!(matches!(n.action, Some((_, Command::RevealInFileManager(_)))));
        assert!(open(&mut st, &mut clip, "iron-sheets://open?root=Notes&path=../x.md").is_none());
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
    fn the_os_registration_points_at_this_program() {
        let e = desktop_entry(Path::new("/opt/iron sheets/bin/iron-sheets")).unwrap();
        assert!(
            e.contains("\nExec=\"/opt/iron sheets/bin/iron-sheets\" --open-link %u\n"),
            "{e}"
        );
        assert!(e.contains("\nMimeType=x-scheme-handler/iron-sheets;\n"));
        assert!(e.contains("\nNoDisplay=true\n"));
        let odd = desktop_entry(Path::new("/x/100%$a")).unwrap();
        assert!(odd.contains("Exec=\"/x/100%%\\\\$a\" --open-link %u"), "{odd}");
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
}
