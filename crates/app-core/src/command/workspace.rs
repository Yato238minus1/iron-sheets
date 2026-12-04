use super::*;

pub(super) fn switch_workspace(state: &mut CoreMut<'_>, name: &str, force: bool) {
    if name == state.workspace.name {
        return;
    }
    if !force {
        if state.config.autosave {
            save_all_inner(state);
        }
        if !state.docs.dirty_paths().is_empty() {
            state.dialogs.current = Some(Dialog::Unsaved {
                message: tr("Save changes before switching workspace?").into(),
                save: vec![Command::SaveAll, Command::SwitchWorkspace(name.into())],
                discard: vec![Command::SwitchWorkspaceForce(name.into())],
            });
            return;
        }
    }
    let ws = if name == "Default" {
        state
            .store
            .load(name)
            .unwrap_or_else(|| Workspace::new(name))
    } else {
        match state.store.load(name) {
            Some(w) => w,
            None => {
                state.status.error(fill(
                    tr("Workspace \"{name}\" not found"),
                    &[("name", name)],
                ));
                return;
            }
        }
    };
    state.load_workspace(ws);
    state
        .status
        .info(fill(tr("Workspace \"{name}\""), &[("name", name)]));
}

pub(super) fn add_root(state: &mut CoreMut<'_>, path: &Path) {
    let r = state.workspace.add_root(path);
    match r {
        AddRoot::Added => {
            sync_roots(state);
            if let Some(root) = state.workspace.roots.last().cloned() {
                state.tree.set_expanded(&root, true);
            }
            state.flush_session_async();
            state.config.last_workspace = Some(state.workspace.name.clone());
            state.touch_config();
            state.status.info(fill(
                tr("Added {path}"),
                &[("path", &path.display().to_string())],
            ));
        }
        AddRoot::AlreadyPresent => state.status.info(tr("Folder is already in the workspace")),
        AddRoot::Nested => state
            .status
            .error(tr("Folder overlaps with a folder already in the workspace")),
        AddRoot::NotADirectory => state.status.error(fill(
            tr("{path} is not a folder"),
            &[("path", &path.display().to_string())],
        )),
    }
}

pub(super) fn sync_roots(state: &mut CoreMut<'_>) {
    let roots = state.workspace.roots.clone();
    state.tree.set_roots(roots.clone());
    state.indexer.set_roots(roots.clone());
    if let Some(w) = state.watcher.as_mut() {
        w.set_roots(&roots);
    }
    state.modules.set_roots(&roots);
}

pub(super) fn add_root_by_path(state: &mut CoreMut<'_>) {
    let start = state
        .default_note_dir()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    state.dialogs.folder_browser(&start);
}

pub(super) fn remove_root(state: &mut CoreMut<'_>, i: usize) {
    let Some(path) = state.workspace.roots.get(i).cloned() else {
        return;
    };
    let expanded = state
        .tree
        .expanded()
        .into_iter()
        .filter(|p| p.starts_with(&path))
        .collect();
    let name = state.workspace.root_label(i);
    state.workspace.remove_root(i);
    *state.removed_root = Some(RemovedRoot {
        workspace: state.workspace.name.clone(),
        idx: i,
        path,
        expanded,
    });
    sync_roots(state);
    state.flush_session_async();
    state.notify(
        fill(tr("Removed {name} from workspace"), &[("name", &name)]),
        Some((tr("Undo"), Command::UndoRemoveRoot)),
        8,
    );
}

pub(super) fn undo_remove_root(state: &mut CoreMut<'_>) {
    *state.notice = None;
    let Some(r) = state
        .removed_root
        .take()
        .filter(|r| r.workspace == state.workspace.name)
    else {
        return state.status.info(tr("Nothing to undo"));
    };
    match state.workspace.insert_root(r.idx, &r.path) {
        AddRoot::Added => {
            sync_roots(state);
            state
                .tree
                .set_expanded(&r.path, r.expanded.contains(&r.path));
            for p in &r.expanded {
                state.tree.set_expanded(p, true);
            }
            state.flush_session_async();
        }
        AddRoot::AlreadyPresent => state
            .status
            .info(tr("The folder is already in the workspace")),
        AddRoot::Nested => state
            .status
            .error(tr("Folder overlaps with a folder already in the workspace")),
        AddRoot::NotADirectory => state.status.error(fill(
            tr("{path} is no longer a folder"),
            &[("path", &r.path.display().to_string())],
        )),
    }
}

pub(super) fn delete_prompt(state: &mut CoreMut<'_>) {
    let n = state.workspace.name.clone();
    state.dialogs.confirm(
        tr("Delete workspace"),
        fill(
            tr("Delete workspace \"{name}\"? Your files are not touched."),
            &[("name", &n)],
        ),
        tr("Delete"),
        vec![Command::DeleteWorkspaceConfirmed(n)],
    );
}

pub(super) fn delete_confirmed(state: &mut CoreMut<'_>, n: String) {
    if n == state.workspace.name {
        if state.config.autosave {
            save_all_inner(state);
        }
        if !state.docs.dirty_paths().is_empty() {
            state.dialogs.current = Some(Dialog::Unsaved {
                message: tr("Save changes before deleting this workspace?").into(),
                save: vec![
                    Command::SaveAll,
                    Command::DeleteWorkspaceConfirmed(n.clone()),
                ],
                discard: vec![Command::DeleteWorkspaceForce(n)],
            });
            return;
        }
    }
    state.commands.push(Command::DeleteWorkspaceForce(n));
}

pub(super) fn delete_force(state: &mut CoreMut<'_>, n: &str) {
    state.cancel_pending_workspace(n);
    if let Err(e) = state.store.delete(n) {
        state.status.error(fill(
            tr("Cannot delete workspace: {error}"),
            &[("error", &e.to_string())],
        ));
        return;
    }
    state.invalidate_workspace_list();
    if n == state.workspace.name {
        let next = state
            .store
            .list()
            .into_iter()
            .next()
            .and_then(|x| state.store.load(&x))
            .unwrap_or_else(|| Workspace::new("Default"));
        state.workspace.name = String::new();
        state.load_workspace(next);
    }
}

pub(super) fn rescan(state: &mut CoreMut<'_>) {
    state.indexer.rescan();
    if let Some(w) = &*state.watcher {
        w.resync();
    }
    state.tree.invalidate_all();
    state
        .modules
        .on_fs_event(&[iron_sheets_core::watch::FsEvent::Rescan]);
    state.status.info(tr("Rescanning..."));
}

pub(super) fn create(state: &mut CoreMut<'_>, value: String) {
    state.wait_persist_idle();
    if state.store.list().contains(&value) || value == state.workspace.name {
        state.status.error(tr("A workspace with that name exists"));
        return;
    }
    let ws = Workspace::new(value.clone());
    if let Err(e) = state.store.save(&ws) {
        state.status.error(fill(
            tr("Cannot create workspace: {error}"),
            &[("error", &e.to_string())],
        ));
        return;
    }
    state.invalidate_workspace_list();
    state.commands.push(Command::SwitchWorkspace(value));
}

pub(super) fn rename(state: &mut CoreMut<'_>, value: String) {
    let old = state.workspace.name.clone();
    state.flush_session();
    state.flush_tree_cache();
    match state.store.rename(&old, &value) {
        Ok(()) => {
            state.workspace.name = value.clone();
            state.config.last_workspace = Some(value);
            state.touch_config();
            state.invalidate_workspace_list();
            *state.rename_restart = true;
        }
        Err(e) => state.status.error(fill(
            tr("Cannot rename workspace: {error}"),
            &[("error", &e.to_string())],
        )),
    }
}
