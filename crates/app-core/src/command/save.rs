use super::*;

pub fn after_save<U>(state: &mut AppState<U>, path: &Path) {
    after_save_parts(
        &mut state.docs,
        &mut state.indexer,
        &mut state.modules,
        path,
    );
}

pub(super) fn after_save_parts(
    docs: &mut DocStore,
    indexer: &mut Indexer,
    modules: &mut crate::modules::Registry,
    path: &Path,
) {
    if let Some(d) = docs.get_mut(path) {
        d.indexed_version = d.version;
    }
    indexer.file_changed(path.to_path_buf());
    modules.on_save(path);
}

fn cannot_save(path: &Path, error: &str) -> String {
    fill(
        tr("Cannot save {path}: {error}"),
        &[("path", &path.display().to_string()), ("error", error)],
    )
}

pub fn save_path<U>(state: &mut AppState<U>, path: &Path, announce: bool) -> bool {
    save_path_inner(&mut state.core_mut(), path, announce)
}

pub(super) fn save_path_inner(state: &mut CoreMut<'_>, path: &Path, announce: bool) -> bool {
    match state.docs.save(path) {
        Ok(true) => {
            after_save_parts(state.docs, state.indexer, state.modules, path);
            if announce {
                state.status.info(tr("Saved"));
            }
            true
        }
        Ok(false) => true,
        Err(e) => {
            state.status.error(cannot_save(path, &e.to_string()));
            false
        }
    }
}

pub fn save_path_async<U>(state: &mut AppState<U>, path: &Path, announce: bool) {
    save_path_async_parts(&mut state.docs, &state.waker, path, announce);
}

pub(super) fn save_path_async_parts(
    docs: &mut DocStore,
    waker: &Arc<dyn Waker>,
    path: &Path,
    announce: bool,
) {
    docs.save_async(path, true, announce, waker);
}

pub fn fix_cursors<U>(state: &mut AppState<U>, path: &Path) {
    fix_cursors_parts(&state.docs, &mut state.tabs, path);
}

pub(super) fn fix_cursors_parts(docs: &DocStore, tabs: &mut Tabs, path: &Path) {
    let Some(doc) = docs.get(path) else { return };
    let text = &doc.text;
    let fix = |r: &mut Option<std::ops::Range<usize>>| {
        if let Some(r) = r {
            r.start = crate::editor::floor_boundary(text, r.start);
            r.end = crate::editor::floor_boundary(text, r.end).max(r.start);
        }
    };
    for t in tabs.tabs.iter_mut().filter(|t| t.path == path) {
        fix(&mut t.cursor);
        fix(&mut t.pending_cursor);
    }
}

pub fn save_one<U>(state: &mut AppState<U>, p: &Path) {
    save_one_parts(&mut state.core_mut(), p.to_path_buf());
}

pub(super) fn save_one_parts(state: &mut CoreMut<'_>, p: PathBuf) {
    if state.tabs.is_untitled(&p) {
        state.commands.push(Command::SaveAs {
            path: p,
            after: AfterSave::Nothing,
        });
    } else if state.docs.get(&p).is_some_and(|d| d.read_only) {
        state
            .status
            .error(tr("This file was opened read-only (invalid UTF-8)"));
    } else {
        if let Some(d) = state.docs.get_mut(&p) {
            d.mark_unsaved_if_clean_when_deleted();
        }
        save_path_async_parts(state.docs, state.waker, &p, true);
    }
}

pub fn autosave_path<U>(state: &mut AppState<U>, path: &Path) -> bool {
    autosave_path_inner(&mut state.core_mut(), path)
}

pub(super) fn autosave_path_inner(state: &mut CoreMut<'_>, path: &Path) -> bool {
    if state.docs.get(path).is_some_and(|d| d.autosave_blocked()) {
        return true;
    }
    save_path_inner(state, path, false)
}

pub fn autosave_async<U>(state: &mut AppState<U>, path: &Path) {
    autosave_async_parts(&mut state.docs, &state.waker, path);
}

pub(super) fn autosave_async_parts(docs: &mut DocStore, waker: &Arc<dyn Waker>, path: &Path) {
    if !docs.get(path).is_some_and(|d| d.autosave_blocked()) {
        docs.save_async(path, false, false, waker);
    }
}

pub fn save_all_async<U>(state: &mut AppState<U>) {
    save_all_async_inner(&mut state.core_mut());
}

pub(super) fn save_all_async_inner(state: &mut CoreMut<'_>) {
    for p in state.docs.dirty_paths() {
        autosave_async_parts(state.docs, state.waker, &p);
    }
}

pub fn poll_saves<U>(state: &mut AppState<U>) {
    poll_saves_inner(&mut state.core_mut());
}

pub(super) fn poll_saves_inner(state: &mut CoreMut<'_>) {
    for f in state.docs.poll_saves() {
        if let Some(e) = &f.hist_error {
            state.status.error(fill(
                tr("Cannot store the undo history: {error}"),
                &[("error", e)],
            ));
        }
        match f.error {
            None => {
                if f.reloaded {
                    fix_cursors_parts(state.docs, state.tabs, &f.path);
                }
                if !state.docs.get(&f.path).is_some_and(|d| d.is_dirty()) {
                    after_save_parts(state.docs, state.indexer, state.modules, &f.path);
                }
                if f.announce {
                    state.status.info(tr("Saved"));
                }
            }
            Some(e) => state.status.error(cannot_save(&f.path, &e)),
        }
    }
}

pub fn save_all<U>(state: &mut AppState<U>) {
    save_all_inner(&mut state.core_mut());
}

pub(super) fn save_all_inner(state: &mut CoreMut<'_>) {
    for p in state.docs.dirty_paths() {
        autosave_path_inner(state, &p);
    }
}

pub fn save_all_force<U>(state: &mut AppState<U>) {
    save_all_force_inner(&mut state.core_mut());
}

pub(super) fn save_all_force_inner(state: &mut CoreMut<'_>) {
    for p in state.docs.dirty_paths() {
        save_path_inner(state, &p, false);
    }
}

pub fn suggested_name<U>(state: &AppState<U>, path: &Path) -> String {
    suggested_name_parts(&state.docs, path)
}

pub(super) fn suggested_name_parts(docs: &DocStore, path: &Path) -> String {
    let first = docs
        .get(path)
        .and_then(|d| d.text.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or("");
    let cleaned: String = first
        .trim_start_matches(['#', '>', '-', '*', ' '])
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .take(40)
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim().to_string();
    if cleaned.is_empty() {
        "Untitled".into()
    } else {
        cleaned
    }
}

pub(super) fn save_target(dir: &Path, value: &str) -> Result<PathBuf, String> {
    use std::path::Component;
    let value = value.trim().replace('\\', "/");
    let mut target = dir.to_path_buf();
    let parts: Vec<&str> = value.split('/').collect();
    for (k, part) in parts.iter().enumerate() {
        let part = part.trim();
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.contains('\0')
            || !matches!(
                Path::new(part).components().next(),
                Some(Component::Normal(_))
            )
        {
            return Err(tr("Invalid name").into());
        }
        if k + 1 < parts.len() {
            target.push(part);
        } else {
            let p = Path::new(part);
            let ext_ok = p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "typ")
            });
            target.push(if ext_ok {
                part.to_string()
            } else {
                format!("{part}.md")
            });
        }
    }
    if !target.parent().is_some_and(Path::is_dir) {
        return Err(tr("The folder does not exist").into());
    }
    Ok(target)
}

pub(super) fn save_untitled_as(state: &mut CoreMut<'_>, from: &Path, to: &Path, after: AfterSave) {
    if !state.tabs.is_untitled(from) {
        return;
    }
    if std::fs::symlink_metadata(to).is_ok() {
        state.status.error(fill(
            tr("{path} already exists; pick another name"),
            &[("path", &to.display().to_string())],
        ));
        return;
    }
    let Ok(doc) = state.docs.open(from) else {
        state.status.error(tr("Cannot read the untitled note"));
        return;
    };
    if doc.text.is_empty() {
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(to);
        if let Err(e) = made {
            state.status.error(cannot_save(to, &e.to_string()));
            return;
        }
        let _ = std::fs::remove_file(from);
    } else {
        if !save_path_inner(state, from, false) {
            return;
        }
        if let Err(e) = iron_sheets_core::untitled::move_file(from, to) {
            state.status.error(cannot_save(to, &e.to_string()));
            return;
        }
    }
    if matches!(
        &state.dialogs.current,
        Some(Dialog::Prompt { action: PromptAction::SaveUntitled { path, .. }, .. }) if path == from
    ) {
        state.dialogs.current = None;
    }
    state.docs.rename(from, to);
    state.tabs.rename_path(from, to);
    if let Some(d) = state.docs.get_mut(to) {
        d.mark_saved();
        d.indexed_version = d.version;
        d.disk_mtime = std::fs::metadata(to).and_then(|m| m.modified()).ok();
        d.save_error = None;
    }
    let dir = parent_of(to);
    state.tree.invalidate(&dir);
    state.indexer.file_changed(to.to_path_buf());
    state.modules.on_save(to);
    state.tree.reveal(to);
    *state.reveal_request = Some(to.to_path_buf());
    state.status.info(fill(
        tr("Saved as {path}"),
        &[("path", &to.display().to_string())],
    ));
    match after {
        AfterSave::Nothing => {}
        AfterSave::CloseTab => {
            if let Some(i) = state.tabs.find(to) {
                do_close(state, i, false);
            }
        }
        AfterSave::Quit => state.commands.push(Command::Quit),
    }
}

pub(super) fn untitled_with_text(state: &CoreMut<'_>) -> Vec<PathBuf> {
    state
        .tabs
        .tabs
        .iter()
        .filter(|t| {
            state.tabs.is_untitled(&t.path)
                && state.docs.get(&t.path).is_some_and(|d| !d.text.is_empty())
        })
        .map(|t| t.path.clone())
        .collect()
}

pub(super) fn autosave_active(state: &mut CoreMut<'_>) {
    if state.config.autosave {
        if let Some(a) = state.active_path() {
            autosave_async_parts(state.docs, state.waker, &a);
        }
    }
}

pub(super) fn prompt_save_as(
    state: &mut CoreMut<'_>,
    platform: &mut dyn Platform,
    path: PathBuf,
    after: AfterSave,
) {
    if !state.tabs.is_untitled(&path) {
        return;
    }
    let want = state
        .tabs
        .active_path()
        .filter(|p| state.workspace.root_of(p).is_some())
        .and_then(Path::parent)
        .or(state.tree.focus())
        .map(Path::to_path_buf);
    if let Some(i) = state.tabs.find(&path) {
        execute_core(state, platform, Command::ActivateTab(i));
    }
    let name = suggested_name_parts(state.docs, &path);
    let dirs: Vec<(String, PathBuf)> = if state.workspace.roots.is_empty() {
        save_as_dirs(std::env::current_dir())
    } else {
        let index = state.indexer.index();
        let ix = index.try_read_for(std::time::Duration::from_millis(20));
        let mut known: rustc_hash::FxHashSet<&Path> = state
            .tree
            .rows()
            .iter()
            .filter(|r| r.entry.is_dir && !r.skeleton)
            .map(|r| r.entry.path.as_path())
            .chain(want.as_deref())
            .collect();
        if let Some(ix) = &ix {
            known.extend(ix.files().filter_map(|f| f.path.parent()));
        }
        save_folders(state.workspace, known.into_iter())
    };
    let sel = want
        .and_then(|w| dirs.iter().position(|(_, p)| *p == w))
        .unwrap_or(0);
    let dir = dirs.get(sel).map(|d| d.1.clone()).unwrap_or_default();
    state.dialogs.prompt_in_folders(
        tr("Save note as"),
        tr("Name (add .typ for a Typst note)"),
        &name,
        PromptAction::SaveUntitled { path, dir, after },
        dirs,
        sel,
    );
}

pub(super) fn save_folders<'a>(
    ws: &Workspace,
    dirs: impl Iterator<Item = &'a Path>,
) -> Vec<(String, PathBuf)> {
    let mut seen: std::collections::BTreeMap<(usize, Vec<String>), PathBuf> = ws
        .roots
        .iter()
        .enumerate()
        .map(|(i, r)| ((i, Vec::new()), r.clone()))
        .collect();
    for d in dirs {
        let Some(i) = ws.root_of(d) else { continue };
        let root = &ws.roots[i];
        for a in d.ancestors().take_while(|a| *a != root.as_path()) {
            let Ok(rel) = a.strip_prefix(root) else { break };
            let key = (
                i,
                rel.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect(),
            );
            if seen.contains_key(&key) {
                break;
            }
            seen.insert(key, a.to_path_buf());
        }
    }
    let labels: Vec<String> = (0..ws.roots.len()).map(|i| ws.root_label(i)).collect();
    seen.into_iter()
        .map(|((i, rel), p)| {
            let label = if rel.is_empty() {
                labels[i].clone()
            } else {
                format!("{}/{}", labels[i], rel.join("/"))
            };
            (label, p)
        })
        .collect()
}

pub(super) fn save_as_dirs(cwd: std::io::Result<PathBuf>) -> Vec<(String, PathBuf)> {
    if let Ok(d) = cwd {
        return vec![(tr("Current folder").into(), d)];
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty());
    home.map(|h| (tr("Home folder").into(), PathBuf::from(h)))
        .into_iter()
        .collect()
}

pub(super) fn reload(state: &mut CoreMut<'_>, p: PathBuf) {
    if let Err(e) = state.docs.reload(&p) {
        state.status.error(fill(
            tr("Cannot reload: {error}"),
            &[("error", &e.to_string())],
        ));
    } else {
        fix_cursors_parts(state.docs, state.tabs, &p);
        state.indexer.file_changed(p);
    }
}

pub(super) fn save_again(state: &mut CoreMut<'_>, p: &Path) {
    match state.docs.get_mut(p) {
        Some(d)
            if d.read_only
                || matches!(
                    d.kind,
                    iron_sheets_core::FileKind::Image | iron_sheets_core::FileKind::Pdf
                ) =>
        {
            state.status.error(tr("This file cannot be written back"))
        }
        Some(d) => {
            d.mark_unsaved_if_clean();
            state.docs.save_async(p, true, true, state.waker);
        }
        None => {}
    }
}

pub(super) fn keep_mine(state: &mut CoreMut<'_>, p: &Path) {
    if let Some(d) = state.docs.get_mut(p) {
        d.external_change = false;
        d.disk_mtime = std::fs::metadata(p).and_then(|m| m.modified()).ok();
    }
}

pub(super) fn quit(state: &mut CoreMut<'_>) {
    if state.config.autosave {
        save_all_inner(state);
    }
    let keep_untitled = state.config.restore_session;
    let at_risk = if keep_untitled {
        Vec::new()
    } else {
        untitled_with_text(state)
    };
    let unsaved = state
        .docs
        .dirty_paths()
        .iter()
        .any(|p| !state.tabs.is_untitled(p));
    if !unsaved && at_risk.is_empty() {
        state.commands.push(Command::QuitNow);
    } else {
        let mut save = vec![Command::SaveAll];
        save.push(match at_risk.first() {
            Some(p) => Command::SaveAs {
                path: p.clone(),
                after: AfterSave::Quit,
            },
            None => Command::Quit,
        });
        let message = if at_risk.is_empty() {
            tr("You have unsaved changes. Save before quitting?")
        } else {
            tr(
                "Untitled notes are not kept because \"Restore session\" is off. Save before quitting?",
            )
        };
        state.dialogs.current = Some(Dialog::Unsaved {
            message: message.into(),
            save,
            discard: vec![Command::QuitNow],
        });
    }
}

pub(super) fn quit_now(state: &mut CoreMut<'_>, platform: &mut dyn Platform) {
    let untitled: Vec<usize> = (0..state.tabs.tabs.len())
        .filter(|&i| state.tabs.is_untitled(&state.tabs.tabs[i].path))
        .collect();
    if state.config.restore_session {
        for i in untitled {
            let p = state.tabs.tabs[i].path.clone();
            save_path_inner(state, &p, false);
        }
    } else {
        for i in untitled.into_iter().rev() {
            do_close(state, i, true);
        }
    }
    *state.quit_ok = true;
    platform.close_window();
}
