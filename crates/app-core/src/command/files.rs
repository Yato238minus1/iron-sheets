use super::*;

pub(super) fn apply_trash_result(state: &mut CoreMut<'_>, path: PathBuf, res: std::io::Result<()>) {
    match res {
        Ok(()) => {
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

pub(super) fn hide_folder(state: &mut CoreMut<'_>, dir: &Path) {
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
        state.status.error(fill(
            tr("Cannot hide {pattern}: add a pattern in Settings > Exclude patterns"),
            &[("pattern", &pat)],
        ));
        return;
    }
    if state.config.exclude_globs.contains(&pat) {
        return;
    }
    if state.tree.focus().is_some_and(|f| f.starts_with(dir)) {
        state.tree.set_focus(None);
    }
    state.config.exclude_globs.push(pat.clone());
    state.touch_config();
    crate::settings_model::apply_inner(state, false);
    state.status.info(fill(
        tr("Hidden: {pattern} (Settings > Exclude patterns)"),
        &[("pattern", &pat)],
    ));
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
    match dir.or_else(|| state.default_note_dir()) {
        Some(dir) => state.dialogs.prompt(
            tr("New note"),
            tr("Name (add .typ for a Typst note)"),
            "Untitled",
            PromptAction::NewNote { dir },
        ),
        None => state
            .status
            .error(tr("Add a folder to the workspace first")),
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
            do_close(state, j, true);
            state.docs.remove(&p);
        }
    }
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
    let dir = if p.is_dir() { p } else { parent_of(&p) };
    if let Err(e) = open::that_detached(dir) {
        state.status.error(fill(
            tr("Cannot open file manager: {error}"),
            &[("error", &e.to_string())],
        ));
    }
}

pub(super) fn open_external(state: &mut CoreMut<'_>, p: &Path) {
    if let Err(e) = open::that_detached(p) {
        state.status.error(cannot_open(p, &e.to_string()));
    }
}

pub(super) fn create_note(state: &mut CoreMut<'_>, dir: &Path, value: &str) {
    let p = Path::new(value);
    let (stem, ext) = match p.extension().and_then(|e| e.to_str()) {
        Some(e) if matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "typ") => (
            p.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            e.to_string(),
        ),
        _ => (value.to_string(), "md".to_string()),
    };
    let init = if ext == "typ" { "= Title\n\n" } else { "" };
    match ops::create_note(dir, &stem, &ext, init) {
        Ok(path) => {
            state.tree.invalidate(dir);
            state.indexer.file_changed(path.clone());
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
