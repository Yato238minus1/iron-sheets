use super::*;
use crate::dialogs::ExtPick;

pub(super) fn apply_trash_result(state: &mut CoreMut<'_>, path: PathBuf, res: std::io::Result<()>) {
    match res {
        Ok(()) => {
            crate::change_history::record(
                state,
                crate::change_history::FileEvent::Trashed(path.clone()),
            );
            state.tree.invalidate(&parent_of(&path));
            state.tabs.forget(&path);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            state.modules.on_save(&path);
            state.indexer.file_changed(path);
            if state.notice.as_ref().is_none_or(|n| n.action.is_none()) {
                state.notify(
                    fill(tr("Moved {name} to trash"), &[("name", &name)]),
                    None,
                    4,
                );
            }
        }
        Err(e) => state.status.error(fill(
            tr("Cannot move to trash: {error}"),
            &[("error", &e.to_string())],
        )),
    }
}

pub(super) fn hide_folder(state: &mut CoreMut<'_>, dir: &Path, exclude: bool) {
    let Some(rel) = state
        .workspace
        .root_of(dir)
        .and_then(|i| dir.strip_prefix(&state.workspace.roots[i]).ok())
    else {
        return;
    };
    let parts: Vec<_> = rel.iter().map(|c| c.to_string_lossy()).collect();
    if parts.is_empty() {
        return;
    }
    let pat = format!("/{}", parts.join("/"));
    if parts
        .iter()
        .any(|p| p.contains(['*', '?']) || p.trim() != p.as_ref())
    {
        let msg = if exclude {
            tr("Cannot exclude {pattern}: add a pattern in Settings > Exclude patterns")
        } else {
            tr("Cannot hide {pattern}: add a pattern in Settings > Hidden folders")
        };
        state.status.error(fill(msg, &[("pattern", &pat)]));
        return;
    }
    let list = if exclude {
        &mut state.config.exclude_globs
    } else {
        &mut state.config.tree_hide_globs
    };
    if list.contains(&pat) {
        return;
    }
    list.push(pat.clone());
    if state.tree.focus().is_some_and(|f| f.starts_with(dir)) {
        state.tree.set_focus(None);
    }
    state.touch_config();
    crate::settings_model::apply_inner(state, false);
    let msg = if exclude {
        tr("Excluded: {pattern} (Settings > Exclude patterns)")
    } else {
        tr("Hidden: {pattern} (Settings > Hidden folders)")
    };
    state.status.info(fill(msg, &[("pattern", &pat)]));
}

pub fn poll_trash<U>(state: &mut AppState<U>) {
    poll_trash_inner(&mut state.core_mut());
}

pub(super) fn poll_trash_inner(state: &mut CoreMut<'_>) {
    while let Ok((path, res)) = state.trash_rx.try_recv() {
        *state.pending_trash = state.pending_trash.saturating_sub(1);
        apply_trash_result(state, path, res);
    }
}

pub(super) fn new_note_prompt(state: &mut CoreMut<'_>, dir: Option<PathBuf>) {
    let Some(dir) = dir.or_else(|| state.default_note_dir()) else {
        state
            .status
            .error(tr("Add a folder to the workspace first"));
        return;
    };
    state.dialogs.prompt(
        tr("New note"),
        tr("Name"),
        "",
        PromptAction::NewNote { dir },
    );
    let mut list: Vec<String> = Vec::new();
    for e in &state.config.note_exts {
        if let Some(e) = clean_ext(e).filter(|e| !list.contains(e)) {
            list.push(e);
        }
    }
    if list.is_empty() {
        list.push("md".into());
    }
    let last = clean_ext(&state.config.note_ext);
    let sel = list.iter().position(|e| Some(e) == last.as_ref()).unwrap_or(0);
    if let Some(Dialog::Prompt { hint, ext, .. }) = &mut state.dialogs.current {
        *hint = "Untitled".into();
        *ext = Some(ExtPick {
            list,
            sel,
            custom: String::new(),
        });
    }
}

pub fn clean_ext(e: &str) -> Option<String> {
    let e = e.trim().trim_start_matches('.');
    (!e.is_empty()
        && !e.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        && !e.ends_with('.')
        && e.chars().count() <= 32)
    .then(|| e.to_string())
}

pub(super) fn note_ext(state: &mut CoreMut<'_>, ext: &str, remember: bool) {
    let Some(e) = clean_ext(ext) else {
        state.status.error(fill(
            tr("Not a file extension: {ext}"),
            &[("ext", ext.trim())],
        ));
        return;
    };
    let mut changed = false;
    if !remember && !state.config.note_exts.iter().any(|x| clean_ext(x).as_ref() == Some(&e)) {
        state.config.note_exts.push(e.clone());
        changed = true;
    }
    if remember && state.config.note_ext != e {
        state.config.note_ext = e;
        changed = true;
    }
    if changed {
        state.touch_config();
    }
}

pub(super) fn new_folder_prompt(state: &mut CoreMut<'_>, parent: Option<PathBuf>) {
    match parent.or_else(|| state.default_note_dir()) {
        Some(parent) => state.dialogs.prompt(
            tr("New folder"),
            tr("Folder name"),
            "New folder",
            PromptAction::NewFolder { parent },
        ),
        None => state
            .status
            .error(tr("Add a folder to the workspace first")),
    }
}

pub(super) fn rename_prompt(state: &mut CoreMut<'_>, path: PathBuf) {
    let is_dir = state.docs.get(&path).is_none() && !state.tabs.is_open(&path) && path.is_dir();
    let v = if is_dir {
        path.file_name().map(|s| s.to_string_lossy().into_owned())
    } else {
        FileKind::note_stem(&path).map(|s| s.into_owned())
    };
    let v = v.unwrap_or_default();
    state.dialogs.prompt(
        tr("Rename"),
        tr("New name"),
        &v,
        PromptAction::Rename { path },
    );
}

pub(super) fn trash(state: &mut CoreMut<'_>, path: PathBuf) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if state.config.confirm_trash {
        let msg = fill(tr("Move \"{name}\" to the trash?"), &[("name", &name)]);
        state.dialogs.confirm_dont_ask(
            tr("Move to trash"),
            msg,
            tr("Move to trash"),
            vec![Command::TrashConfirmed(path)],
            vec![Command::SetConfirmTrash(false)],
        );
    } else {
        state.commands.push(Command::TrashConfirmed(path));
    }
}

pub(super) fn trash_confirmed(state: &mut CoreMut<'_>, path: PathBuf) {
    state.docs.wait_saved_under(&path);
    for j in (0..state.tabs.tabs.len()).rev() {
        if state.tabs.tabs[j].path.starts_with(&path) {
            let p = state.tabs.tabs[j].path.clone();
            if state.config.keep_tab_on_delete {
                state.tabs.blank(j);
            } else {
                do_close(state, j, true);
            }
            state.docs.remove(&p);
        }
    }
    state.tabs.forget(&path);
    *state.pending_trash += 1;
    let tx = state.trash_tx.clone();
    let waker = state.waker.clone();
    let p = path.clone();
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-trash".into())
        .spawn(move || {
            let res = ops::trash(&p);
            let _ = tx.send((p, res));
            waker.wake();
        });
    if spawned.is_err() {
        *state.pending_trash = state.pending_trash.saturating_sub(1);
        let res = ops::trash(&path);
        apply_trash_result(state, path, res);
    }
}

pub(super) fn reveal(state: &mut CoreMut<'_>, p: PathBuf) {
    if let Err(e) = select_in_file_manager(p) {
        state.status.error(fill(
            tr("Cannot open file manager: {error}"),
            &[("error", &e.to_string())],
        ));
    }
}

#[cfg(windows)]
fn select_in_file_manager(p: PathBuf) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("explorer");
    if p.parent().is_some() {
        let mut arg = std::ffi::OsString::from("/select,\"");
        arg.push(p.as_os_str());
        arg.push("\"");
        cmd.raw_arg(arg);
    } else {
        cmd.arg(p.as_os_str());
    }
    cmd.spawn().map(drop)
}

#[cfg(target_os = "linux")]
fn select_in_file_manager(p: PathBuf) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("iron-sheets-reveal".into())
        .spawn(move || {
            if !show_items(&p) {
                let _ = open::that_detached(parent_of(&p));
            }
        })
        .map(drop)
}

#[cfg(target_os = "linux")]
fn show_items(p: &Path) -> bool {
    use std::process::{Command, Stdio};
    const FM: &str = "org.freedesktop.FileManager1";
    const OBJ: &str = "/org/freedesktop/FileManager1";
    const METHOD: &str = "org.freedesktop.FileManager1.ShowItems";
    let uri = file_uri(p);
    let run = |c: &mut Command| {
        c.stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
    };
    let dbus_send = run(Command::new("dbus-send").args([
        "--session",
        "--print-reply",
        &format!("--dest={FM}"),
        OBJ,
        METHOD,
        &format!("array:string:{uri}"),
        "string:",
    ]));
    match dbus_send {
        Ok(ok) => ok,
        Err(_) => run(Command::new("gdbus").args([
            "call",
            "--session",
            "--dest",
            FM,
            "--object-path",
            OBJ,
            "--method",
            METHOD,
            &format!("['{uri}']"),
            "",
        ]))
        .unwrap_or(false),
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn select_in_file_manager(p: PathBuf) -> std::io::Result<()> {
    open::that_detached(parent_of(&p))
}

#[cfg(unix)]
pub(super) fn file_uri(p: &Path) -> String {
    use std::fmt::Write;
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            s.push(b as char);
        } else {
            let _ = write!(s, "%{b:02X}");
        }
    }
    s
}

pub(super) fn open_external(state: &mut CoreMut<'_>, p: &Path) {
    if let Err(e) = open::that_detached(p) {
        state.status.error(cannot_open(p, &e.to_string()));
    }
}

pub(super) fn create_note(state: &mut CoreMut<'_>, dir: &Path, value: &str) {
    let p = Path::new(value);
    let known = |e: &str| {
        matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "typ")
            || state
                .config
                .note_exts
                .iter()
                .any(|x| clean_ext(x).is_some_and(|x| x.eq_ignore_ascii_case(e)))
    };
    let typed = p
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| known(e))
        .and_then(|e| Some((value.strip_suffix(e)?.strip_suffix('.')?, e)));
    let (stem, ext) = match typed {
        Some((stem, e)) => (stem.to_string(), e.to_string()),
        _ => (
            value.to_string(),
            clean_ext(&state.config.note_ext).unwrap_or_else(|| "md".into()),
        ),
    };
    let init = if ext == "typ" { "= Title\n\n" } else { "" };
    match ops::create_note(dir, &stem, &ext, init) {
        Ok(path) => {
            state.tree.invalidate(dir);
            state.indexer.file_changed(path.clone());
            crate::change_history::record(
                state,
                crate::change_history::FileEvent::Created(path.clone()),
            );
            state.modules.on_save(&path);
            open_created(state, path.clone(), false);
            state.tree.reveal(&path);
            *state.reveal_request = Some(path);
        }
        Err(e) => state.status.error(fill(
            tr("Cannot create note: {error}"),
            &[("error", &e.to_string())],
        )),
    }
}

pub(super) fn create_folder(state: &mut CoreMut<'_>, parent: &Path, value: &str) {
    match ops::create_dir(parent, value) {
        Ok(p) => {
            state.tree.set_expanded(parent, true);
            state.tree.invalidate(parent);
            state.modules.on_save(&p);
        }
        Err(e) => state.status.error(fill(
            tr("Cannot create folder: {error}"),
            &[("error", &e.to_string())],
        )),
    }
}

pub(super) fn rename(state: &mut CoreMut<'_>, path: PathBuf, value: String) {
    let is_dir = state.docs.get(&path).is_none() && !state.tabs.is_open(&path) && path.is_dir();
    let mut name = value;
    if !is_dir {
        if FileKind::is_excalidraw_md(&path) {
            if !name.to_ascii_lowercase().ends_with(".excalidraw.md")
                && Path::new(&name).extension().is_none()
            {
                name.push_str(".excalidraw.md");
            }
        } else if Path::new(&name).extension().is_none()
            && let Some(e) = path.extension()
        {
            name = format!("{name}.{}", e.to_string_lossy());
        }
    }
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        state.status.error(tr("Invalid name"));
        return;
    }
    let to = parent_of(&path).join(&name);
    crate::sidebar::moves::mv_inner(state, path, to, None, false);
}
