use super::*;

pub(super) fn switch_workspace(state: &mut CoreMut<'_>, name: &str, discard: bool, unstored: bool) {
    if name == state.workspace.name && !state.instance.session_elsewhere {
        return;
    }
    if !discard {
        if state.config.autosave {
            save_all_inner(state);
        }
        state.docs.flush();
        if save::has_unsaved(state) {
            save::ask_unsaved(
                state,
                tr("Save changes before switching workspace?"),
                Command::SwitchWorkspace(name.into()),
                Command::SwitchWorkspaceForce(name.into()),
            );
            return;
        }
    } else {
        state.docs.drop_chains();
    }
    let ws = match state.store.load_checked(name) {
        Ok(Some(w)) => w,
        Ok(None) if name == "Default" => Workspace::new(name),
        Ok(None) => {
            state.status.error(fill(
                tr("Workspace \"{name}\" not found"),
                &[("name", name)],
            ));
            return;
        }
        Err(e) => return crate::instances::tell_unread(state, name, &e),
    };
    if !unstored && !state.flush_session() {
        ask_unstored(
            state,
            tr("Switch anyway"),
            Command::SwitchWorkspaceUnstored(name.into()),
        );
        return;
    }
    state.load_workspace(ws);
    if !state.instance.session_elsewhere {
        state
            .status
            .info(fill(tr("Workspace \"{name}\""), &[("name", name)]));
    }
}

pub(super) fn ask_unstored(state: &mut CoreMut<'_>, label: &str, go_on: Command) {
    state.dialogs.confirm_safe(
        tr("Workspace not saved"),
        fill(
            tr("The folders and tabs of workspace \"{name}\" could not be saved. Going on loses their latest changes; your notes are not touched."),
            &[("name", &state.workspace.name)],
        ),
        label,
        vec![go_on],
    );
}

pub(super) fn reset(state: &mut CoreMut<'_>, name: String) {
    match state.store.reset_broken(&name) {
        Ok(()) => state.commands.push(Command::SwitchWorkspace(name)),
        Err(e) => {
            crate::instances::tell_unread(state, &name, &e);
            if let Some(Dialog::Confirm { message, .. }) = &mut state.dialogs.current {
                *message = fill(
                    tr(
                        "Cannot keep a copy and start empty: {error}. The file of workspace \"{name}\" is left as it is.",
                    ),
                    &[("name", &name), ("error", &e.to_string())],
                );
            }
        }
    }
}

pub(super) fn list(state: &mut CoreMut<'_>, new_window: bool) {
    state.refresh_workspace_list();
    let mut names = state.workspace_names().to_vec();
    let current = state.workspace.name.clone();
    if !names.contains(&current) {
        names.insert(0, current.clone());
    }
    state.palette.begin_workspaces(names, current, new_window);
}

fn open_elsewhere(state: &mut CoreMut<'_>, name: &str) -> bool {
    let taken = state
        .instance
        .open_elsewhere(state.store, name, &state.workspace.name);
    if taken {
        state.status.error(tr(
            "The workspace is open in another window; close that one first",
        ));
    }
    taken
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

pub(super) fn remove_root(state: &mut CoreMut<'_>, root: &Path) {
    let Some(i) = state.workspace.roots.iter().position(|r| r == root) else {
        return;
    };
    let path = root.to_path_buf();
    let expanded = state
        .tree
        .expanded()
        .into_iter()
        .filter(|p| p.starts_with(&path))
        .collect();
    let name = state.workspace.root_label(i);
    let label = state.workspace.remove_root(i);
    *state.removed_root = Some(RemovedRoot {
        workspace: state.workspace.name.clone(),
        idx: i,
        path,
        label,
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

pub(super) fn rename_root_prompt(state: &mut CoreMut<'_>, i: usize) {
    let Some(root) = state.workspace.roots.get(i).cloned() else {
        return;
    };
    let folder = Workspace::folder_name(&root);
    let value = state.workspace.labels.get(&root).unwrap_or(&folder).clone();
    state.dialogs.prompt(
        tr("Rename folder in workspace"),
        tr("Name shown in the workspace (the folder on disk keeps its name)"),
        &value,
        PromptAction::RenameRoot { root },
    );
    state.dialogs.set_hint(&folder, None);
}

pub(super) fn set_root_label(state: &mut CoreMut<'_>, root: &Path, label: &str) {
    let Some(i) = state.workspace.roots.iter().position(|r| r == root) else {
        return;
    };
    state.workspace.set_root_label(i, label);
    state.flush_session_async();
}

pub(super) fn move_root(state: &mut CoreMut<'_>, from: usize, to: usize) {
    if !state.workspace.move_root(from, to) {
        return;
    }
    let roots = state.workspace.roots.clone();
    let at = to.min(roots.len() - 1);
    state.tree.set_roots(roots.clone());
    state.indexer.reorder_roots(roots.clone());
    state.modules.set_roots(&roots);
    state.flush_session_async();
    let name = state.workspace.root_label(at);
    state.notify(
        fill(tr("Moved {name}"), &[("name", &name)]),
        Some((tr("Undo"), Command::MoveRoot { from: at, to: from })),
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
            if let Some(l) = r.label {
                state.workspace.labels.insert(r.path.clone(), l);
            }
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
        AddRoot::NotADirectory => state.status.error(fill(
            tr("{path} is no longer a folder"),
            &[("path", &r.path.display().to_string())],
        )),
    }
}

pub(super) fn delete_prompt(state: &mut CoreMut<'_>) {
    let n = state.workspace.name.clone();
    state.dialogs.confirm_safe(
        tr("Delete workspace"),
        fill(
            tr("Delete workspace \"{name}\"? Your files are not touched."),
            &[("name", &n)],
        ),
        tr("Delete workspace"),
        vec![Command::DeleteWorkspaceConfirmed(n)],
    );
}

pub(super) fn delete_confirmed(state: &mut CoreMut<'_>, n: String) {
    if n == state.workspace.name {
        if state.config.autosave {
            save_all_inner(state);
        }
        state.docs.flush();
        if save::has_unsaved(state) {
            save::ask_unsaved(
                state,
                tr("Save changes before deleting this workspace?"),
                Command::DeleteWorkspaceConfirmed(n.clone()),
                Command::DeleteWorkspaceForce(n),
            );
            return;
        }
    }
    state.commands.push(Command::DeleteWorkspaceForce(n));
}

pub(super) fn delete_force(state: &mut CoreMut<'_>, n: &str) {
    if open_elsewhere(state, n) {
        return;
    }
    state.cancel_pending_workspace(n);
    state.instance.parked.remove(n);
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
    state.docs.verify_all();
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
    if state.instance.session_elsewhere {
        state.status.error(state.instance.elsewhere_note());
        return;
    }
    let old = state.workspace.name.clone();
    if open_elsewhere(state, &old) {
        return;
    }
    if !state.flush_session() {
        return;
    }
    state.flush_tree_cache();
    match state.store.rename(&old, &value) {
        Ok(()) => {
            state.workspace.name = value.clone();
            state.workspace_renamed();
            crate::settings_model::apply_inner(state, false);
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
