use super::*;
use crate::i18n::trn;
use crate::sidebar::moves::Over;
use std::ops::Range;

pub(super) fn apply_trash_result(state: &mut CoreMut<'_>, path: PathBuf, res: std::io::Result<()>) {
    crate::instances::release_claim(state, &path);
    let shut = state.copies.trashing.remove(&path).unwrap_or_default();
    match res {
        Ok(()) => {
            crate::change_history::record(
                state,
                crate::change_history::FileEvent::Trashed(path.clone()),
            );
            state.tree.invalidate(&parent_of(&path));
            state.tabs.forget(|p| p.starts_with(&path));
            state.modules.on_save(&path);
            state.indexer.file_changed(path.clone());
            if !state.tabs.is_untitled(&path) {
                state.copies.trashed.push(path);
            } else if state.notice.as_ref().is_none_or(|n| n.action.is_none()) {
                state.notify(moved_to_trash(&[path]), None, 4);
            }
        }
        Err(e) => {
            let msg = fill(
                tr("Cannot move to trash: {error}"),
                &[("error", &error_text(&e.to_string()))],
            );
            if std::fs::symlink_metadata(&path).is_ok() {
                let open = |t: &super::copy::ShutTab| state.tabs.is_open(&t.3.path);
                let back: Vec<_> = shut.into_iter().filter(|t| !open(t)).collect();
                for (id, at, view, tab) in back.into_iter().rev() {
                    state.tabs.put_back(id, at, view, tab);
                }
                state.status.error_with(
                    msg,
                    crate::tr_noop!("Reveal in file manager"),
                    Command::RevealInFileManager(path),
                );
            } else {
                state.status.error(msg);
            }
        }
    }
    let mut queued = state.commands.iter().chain(state.after_saves.iter());
    if *state.pending_trash > 0
        || queued.any(|c| matches!(c, Command::TrashConfirmed(_) | Command::TrashUnsaved(_)))
    {
        return;
    }
    let gone = std::mem::take(&mut state.copies.trashed);
    if !gone.is_empty() {
        let text = moved_to_trash(&gone);
        let undo = Command::RestoreFromTrash(gone);
        state.notify(text, Some((tr("Undo"), undo)), 8);
    }
}

fn moved_to_trash(paths: &[PathBuf]) -> String {
    match paths {
        [path] => fill(
            tr("Moved {name} to trash"),
            &[("name", &super::copy::name_of(path))],
        ),
        _ => crate::i18n::trn(
            "Moved {n} item to trash",
            "Moved {n} items to trash",
            paths.len(),
        ),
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
    let gone: Vec<PathBuf> = state
        .tree
        .focuses()
        .iter()
        .filter(|f| f.starts_with(dir))
        .cloned()
        .collect();
    for f in gone {
        state.tree.remove_focus(&f);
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
    super::view::poll_open_errors(state);
    state.copies.trash = None;
    while let Ok((path, res)) = state.trash_rx.try_recv() {
        *state.pending_trash = state.pending_trash.saturating_sub(1);
        apply_trash_result(state, path, res);
    }
}

pub(super) fn new_note_prompt(state: &mut CoreMut<'_>, dir: Option<PathBuf>) {
    let Some(dir) = dir.or_else(|| state.default_note_dir()) else {
        return state.commands.push(Command::StartUntitled {
            text: String::new(),
        });
    };
    let want = Some(dir.clone());
    name_prompt(state, want, tr("Untitled"), PromptAction::NewNote { dir });
}

pub(super) fn name_prompt(
    state: &mut CoreMut<'_>,
    want: Option<PathBuf>,
    hint: &str,
    action: PromptAction,
) {
    let (dirs, sel) = super::save::folder_choices(state, want);
    state
        .dialogs
        .prompt_in_folders(tr("New note"), tr("Name"), "", action, dirs, sel);
    let list = note_ext_list(&state.config.note_exts);
    let last = clean_ext(&state.config.note_ext);
    let sel = list
        .iter()
        .position(|e| Some(e) == last.as_ref())
        .unwrap_or(0);
    state.dialogs.set_hint(hint, Some((list, sel)));
}

pub(super) fn note_ext_list(exts: &[String]) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for e in exts {
        if let Some(e) = clean_ext(e).filter(|e| !list.contains(e)) {
            list.push(e);
        }
    }
    if list.is_empty() {
        list.push("md".into());
    }
    list
}

pub fn name_problem(name: &str, nested: bool) -> Option<(String, Vec<Range<usize>>)> {
    let bad = |c: char| {
        c.is_control()
            || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')
            || (!nested && matches!(c, '/' | '\\'))
    };
    let at: Vec<Range<usize>> = name
        .char_indices()
        .filter(|&(_, c)| bad(c))
        .map(|(i, c)| i..i + c.len_utf8())
        .collect();
    if !at.is_empty() {
        let mut chars: Vec<String> = Vec::new();
        for r in &at {
            let c = format!("\"{}\"", name[r.clone()].escape_default());
            if !chars.contains(&c) {
                chars.push(c);
            }
        }
        return Some((
            fill(
                tr("Not allowed in a name: {chars}"),
                &[("chars", &chars.join(" "))],
            ),
            at,
        ));
    }
    if name.trim().is_empty() {
        return None;
    }
    let mut start = 0;
    for part in name.split(['/', '\\']) {
        let range = start..start + part.len();
        start = range.end + 1;
        let stem = part.split('.').next().unwrap_or("").trim_end();
        let up = stem.to_ascii_uppercase();
        let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&up.as_str())
            || (up.len() == 4
                && (up.starts_with("COM") || up.starts_with("LPT"))
                && up.ends_with(|c: char| c.is_ascii_digit()));
        let msg = if part.trim().is_empty() {
            tr("A folder name in the path is empty")
        } else if part == "." || part == ".." {
            tr("\".\" and \"..\" are not names")
        } else if reserved {
            tr("Reserved name on Windows")
        } else if part.ends_with(['.', ' ']) {
            let end = part.trim_end_matches(['.', ' ']).len();
            return Some((
                tr("A name must not end with a dot or a space").into(),
                std::iter::once(range.start + end..range.end).collect(),
            ));
        } else {
            continue;
        };
        let range = match range.start {
            _ if !range.is_empty() => range,
            a if a < name.len() => a..a + 1,
            a => a.saturating_sub(1)..a,
        };
        return Some((msg.into(), std::iter::once(range).collect()));
    }
    None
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
    if !remember
        && !state
            .config
            .note_exts
            .iter()
            .any(|x| clean_ext(x).as_ref() == Some(&e))
    {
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
        Some(parent) => {
            state.dialogs.prompt(
                tr("New folder"),
                tr("Folder name"),
                "",
                PromptAction::NewFolder { parent },
            );
            state.dialogs.set_hint(tr("New folder"), None);
        }
        None => no_folder(state),
    }
}

fn no_folder(state: &mut CoreMut<'_>) {
    state.status.error_with(
        tr("Add a folder to the workspace first"),
        crate::tr_noop!("Add folder..."),
        Command::AddRootDialog,
    );
}

pub(super) fn move_prompt(state: &mut CoreMut<'_>, paths: Vec<PathBuf>) {
    if state.workspace.roots.is_empty() {
        return no_folder(state);
    }
    let (mut dirs, _) = super::save::folder_choices(state, None);
    dirs.retain(|(_, d)| paths.iter().any(|p| crate::sidebar::moves::can_drop(p, d)));
    if dirs.is_empty() {
        return state
            .status
            .info(tr("There is no other folder to move it to"));
    }
    let what = match paths.as_slice() {
        [one] => one.file_name().unwrap_or_default().to_string_lossy().into(),
        many => trn("{n} item", "{n} items", many.len()),
    };
    let label = fill(tr("Move {name} to:"), &[("name", &what)]);
    let dir = PathBuf::new();
    let action = PromptAction::MoveTo { paths, dir };
    let title = tr("Move to folder");
    state
        .dialogs
        .prompt_in_folders(title, &label, "", action, dirs, 0);
}

pub(super) fn move_into(state: &mut CoreMut<'_>, paths: &[PathBuf], dir: &Path) {
    let names: Vec<_> = paths
        .iter()
        .map(|p| p.file_name().unwrap_or_default().to_string_lossy())
        .collect();
    let items = paths.iter().zip(&names).map(|(p, n)| (p.as_path(), &**n));
    let moves = crate::sidebar::moves::drop_moves(items, dir, None);
    state.commands.extend(moves);
}

pub(super) fn rename_prompt(state: &mut CoreMut<'_>, path: PathBuf) {
    let is_dir = state.docs.get(&path).is_none() && !state.tabs.is_open(&path) && path.is_dir();
    let v = if is_dir {
        path.file_name().map(|s| s.to_string_lossy().into_owned())
    } else {
        FileKind::note_stem(&path).map(std::borrow::Cow::into_owned)
    };
    let action = PromptAction::Rename { path: path.clone() };
    prompt_for_name(state, &path, is_dir, &v.unwrap_or_default(), action);
}

pub(super) fn prompt_for_name(
    state: &mut CoreMut<'_>,
    path: &Path,
    is_dir: bool,
    v: &str,
    action: PromptAction,
) {
    let mut list = note_ext_list(&state.config.note_exts);
    let sel = (!is_dir && !FileKind::is_excalidraw_md(path))
        .then(|| {
            path.extension()
                .and_then(|e| clean_ext(&e.to_string_lossy()))
        })
        .flatten()
        .map(|e| {
            list.iter()
                .position(|l| l.eq_ignore_ascii_case(&e))
                .unwrap_or_else(|| {
                    list.push(e);
                    list.len() - 1
                })
        });
    state
        .dialogs
        .prompt(tr("Rename"), tr("New name"), v, action);
    if let Some(sel) = sel {
        state.dialogs.set_hint("", Some((list, sel)));
    }
}

pub(super) fn trash(state: &mut CoreMut<'_>, paths: Vec<PathBuf>) {
    let msg = match paths.as_slice() {
        [] => return,
        [path] => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            fill(tr("Move \"{name}\" to the trash?"), &[("name", &name)])
        }
        _ => crate::i18n::trn(
            "Move {n} item to the trash?",
            "Move {n} items to the trash?",
            paths.len(),
        ),
    };
    let confirmed = paths.into_iter().map(Command::TrashConfirmed).collect();
    if state.config.confirm_trash {
        state.dialogs.confirm_dont_ask(
            tr("Move to trash"),
            msg,
            tr("Move to trash"),
            confirmed,
            vec![Command::SetConfirmTrash(false)],
        );
    } else {
        state.commands.extend(confirmed);
    }
}

pub(super) fn trash_confirmed(state: &mut CoreMut<'_>, path: PathBuf, discard: bool) {
    let again = if discard {
        Command::TrashUnsaved(path.clone())
    } else {
        Command::TrashConfirmed(path.clone())
    };
    let asked = state.dialogs.current.as_ref();
    if state.dialogs.picking || (asked.is_some() && super::asks_to_wait(asked).is_none()) {
        return state.after_saves.push(again);
    }
    if super::save::wait_for_saves(state, &path, again)
        || (!discard && super::save::cannot_save_below(state, &path))
    {
        return;
    }
    let mut shut = Vec::new();
    for j in (0..state.tabs.tabs.len()).rev() {
        if state.tabs.tabs[j].path.starts_with(&path) {
            let (id, view) = (state.tabs.tabs[j].id, state.tabs.tabs[j].view);
            shut.push((id, j, view, state.tabs.as_closed(j)));
            if state.config.keep_tab_on_delete {
                state.tabs.blank(j);
            } else {
                do_close(state, j, true);
            }
        }
    }
    let docs = state.docs.iter().map(|d| d.path.clone());
    let gone: Vec<PathBuf> = docs.filter(|p| p.starts_with(&path)).collect();
    for p in gone {
        state.docs.remove(&p);
    }
    state.tabs.forget(|p| p.starts_with(&path));
    let kept = state.copies.trashing.entry(path.clone()).or_default();
    kept.extend(shut);
    send_to_trash(state, path);
}

pub(crate) fn trash_untitled(state: &mut CoreMut<'_>, path: &Path) {
    crate::instances::keep_claim(state, path);
    send_to_trash(state, path.to_path_buf());
}

pub(super) fn finish_trash(state: &mut CoreMut<'_>) {
    while *state.pending_trash > 0
        && let Ok((path, res)) = state
            .trash_rx
            .recv_timeout(std::time::Duration::from_secs(10))
    {
        *state.pending_trash -= 1;
        apply_trash_result(state, path, res);
    }
}

fn send_to_trash(state: &mut CoreMut<'_>, path: PathBuf) {
    *state.pending_trash += 1;
    state.copies.trashing.entry(path.clone()).or_default();
    if state.copies.trash.is_none() {
        state.copies.trash = start_trash(state);
    }
    let unsent = match &state.copies.trash {
        Some(jobs) => jobs.send(path).err().map(|e| e.0),
        None => Some(path),
    };
    if let Some(path) = unsent {
        *state.pending_trash = state.pending_trash.saturating_sub(1);
        let res = ops::trash(&path);
        apply_trash_result(state, path, res);
    }
}

fn start_trash(state: &CoreMut<'_>) -> Option<crossbeam_channel::Sender<PathBuf>> {
    let (jobs, paths) = crossbeam_channel::unbounded::<PathBuf>();
    let (tx, waker) = (state.trash_tx.clone(), state.waker.clone());
    let work = move || {
        for p in paths {
            let res = std::panic::catch_unwind(|| ops::trash(&p))
                .unwrap_or_else(|_| Err(std::io::Error::other(tr("internal error"))));
            let _ = tx.send((p, res));
            waker.wake();
        }
    };
    let thread = std::thread::Builder::new().name("iron-sheets-trash".into());
    thread.spawn(work).ok().map(|_| jobs)
}

pub(super) fn reveal(state: &mut CoreMut<'_>, p: PathBuf) {
    if !crate::opener::allowed() {
        return;
    }
    state.status.info(tr("Opening the file manager..."));
    let failed = tr("Cannot open file manager: {error}");
    view::in_background(state, failed, None, move || select_in_file_manager(&p));
}

#[cfg(windows)]
fn select_in_file_manager(p: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    let p: PathBuf = p.components().collect();
    let wide: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` ends in NUL and outlives the calls; the item list is freed once, and COM is closed only when this
    // thread's own start of it succeeded.
    let shown = unsafe {
        let com = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let item = ILCreateFromPathW(wide.as_ptr());
        let shown =
            !item.is_null() && SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0) >= 0;
        if !item.is_null() {
            ILFree(item);
        }
        if com >= 0 {
            CoUninitialize();
        }
        shown
    };
    if shown {
        return Ok(());
    }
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
fn select_in_file_manager(p: &Path) -> std::io::Result<()> {
    if show_items(p) {
        return Ok(());
    }
    crate::opener::launch(parent_of(p))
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
fn select_in_file_manager(p: &Path) -> std::io::Result<()> {
    crate::opener::launch(parent_of(p))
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
    let p = p.to_path_buf();
    view::in_background(state, &cannot_open(&p, "{error}"), None, move || {
        std::fs::metadata(&p).and_then(|_| crate::opener::launch(&p))
    });
}

pub(super) fn create_note(state: &mut CoreMut<'_>, dir: &Path, value: &str) {
    let p = Path::new(value);
    let known = |e: &str| {
        matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "typ")
            || iron_sheets_core::FileKind::from_ext(e) == iron_sheets_core::FileKind::D2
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
            focus_editor_on(state, &path);
            state.tree.reveal(&path);
            tell_name_taken(state, &dir.join(format!("{stem}.{ext}")), &path);
            *state.reveal_request = Some(path);
        }
        Err(e) => state.status.error_with(
            fill(
                tr("Cannot create note: {error}"),
                &[("error", &write_error_text(&e.to_string()))],
            ),
            crate::tr_noop!("Reveal in file manager"),
            Command::RevealInFileManager(dir.to_path_buf()),
        ),
    }
}

pub(super) fn tell_name_taken(state: &mut CoreMut<'_>, wanted: &Path, made: &Path) {
    if wanted == made || wanted.file_stem().is_some_and(|s| s == tr("Untitled")) {
        return;
    }
    let old = ops::occupied(wanted).unwrap_or_else(|| wanted.to_path_buf());
    let (name, new) = (super::copy::name_of(&old), super::copy::name_of(made));
    let text = fill(
        tr("{name} already exists, so the new note is {new}"),
        &[("name", &name), ("new", &new)],
    );
    let open = Command::OpenPath {
        path: old,
        new_tab: false,
        line: None,
    };
    state.notify(text, Some((tr("Open the existing note"), open)), 12);
}

pub(super) fn create_folder(state: &mut CoreMut<'_>, parent: &Path, value: &str) {
    match ops::create_dir(parent, value) {
        Ok(p) => {
            state.tree.set_expanded(parent, true);
            state.tree.invalidate(parent);
            state.modules.on_save(&p);
        }
        Err(e) => state.status.error_with(
            fill(
                tr("Cannot create folder: {error}"),
                &[("error", &write_error_text(&e.to_string()))],
            ),
            crate::tr_noop!("Reveal in file manager"),
            Command::RevealInFileManager(parent.to_path_buf()),
        ),
    }
}

pub(super) fn rename(state: &mut CoreMut<'_>, path: PathBuf, value: String) {
    let is_dir = state.docs.get(&path).is_none() && !state.tabs.is_open(&path) && path.is_dir();
    if let Some(name) = full_name(state, &path, is_dir, value) {
        let to = parent_of(&path).join(&name);
        crate::sidebar::moves::mv_inner(state, path, to, None, false, Over::No);
    }
}

pub(super) fn full_name(
    state: &mut CoreMut<'_>,
    path: &Path,
    is_dir: bool,
    mut name: String,
) -> Option<String> {
    if !is_dir {
        if FileKind::is_excalidraw_md(path) {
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
        return None;
    }
    Some(name)
}

pub(crate) fn focus_editor_on(state: &mut CoreMut<'_>, path: &Path) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if state.docs.get(&path).is_some()
        && state.tabs.active_tab().is_some_and(|t| {
            t.path == path
                && match t.view {
                    ViewMode::Preview => false,
                    ViewMode::Split => t.split_modes != (ViewMode::Preview, ViewMode::Preview),
                    ViewMode::Source | ViewMode::Live => true,
                }
        })
    {
        *state.focus_editor = true;
    }
}
