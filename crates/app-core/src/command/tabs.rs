use super::*;
use crate::docs::Doc;

pub(super) fn release_doc(state: &mut CoreMut<'_>, path: &Path) {
    let tabs = &*state.tabs;
    state.docs.close_if_unused(path, |p| tabs.is_open(p));
}

pub(super) fn drop_untitled(state: &mut CoreMut<'_>, path: &Path) {
    if state.tabs.is_open(path) || !state.tabs.is_untitled(path) {
        return;
    }
    let ours = state.docs.get(path).is_some_and(|d| !d.external_change);
    let saving = state.docs.is_saving(path);
    state.docs.discard(path);
    if saving {
        crate::instances::keep_claim(state, path);
        state
            .after_saves
            .push(Command::DropUntitled(path.to_path_buf()));
    } else {
        drop_file(state, path, ours);
    }
}

pub(super) fn drop_written(state: &mut CoreMut<'_>, path: &Path) {
    if state.docs.is_saving(path) {
        state
            .after_saves
            .push(Command::DropUntitled(path.to_path_buf()));
        return;
    }
    crate::instances::release_claim(state, path);
    if state.docs.get(path).is_none() && !state.tabs.is_open(path) {
        drop_file(state, path, true);
    }
}

fn drop_file(state: &mut CoreMut<'_>, path: &Path, ours: bool) {
    if !crate::instances::claim(state, path) {
        return;
    }
    match iron_sheets_core::untitled::remove_empty(path) {
        Ok(false) if ours => files::trash_untitled(state, path),
        Ok(_) => {}
        Err(e) => state.status.error_with(
            fill(
                tr("Cannot delete {path}: {error}"),
                &[
                    ("path", &path.display().to_string()),
                    ("error", &e.to_string()),
                ],
            ),
            crate::tr_noop!("Reveal in file manager"),
            Command::RevealInFileManager(path.to_path_buf()),
        ),
    }
}

pub(super) fn close_tabs(state: &mut CoreMut<'_>, pick: impl Fn(usize) -> bool) {
    let mut skipped = 0;
    let stays: Vec<PathBuf> = (0..state.tabs.tabs.len())
        .filter(|&j| !pick(j))
        .map(|j| state.tabs.tabs[j].path.clone())
        .collect();
    let mut gone = Vec::new();
    for j in (0..state.tabs.tabs.len()).rev().filter(|&j| pick(j)) {
        let p = state.tabs.tabs[j].path.clone();
        if !stays.contains(&p) && state.docs.get(&p).is_some_and(Doc::is_last_copy) {
            gone.push(p);
            continue;
        }
        if state.tabs.is_untitled(&p) {
            if untitled_is_empty(state, &p)
                || (state.docs.get(&p).is_none() && state.tabs.tabs[j].load_error.is_some())
            {
                do_close(state, j, true);
            } else {
                if state.docs.get(&p).is_none() {
                    state.docs.prefetch.request_open(&p, state.waker.clone());
                }
                skipped += 1;
            }
            continue;
        }
        if state.config.autosave {
            autosave_path_inner(state, &p);
        }
        let twice = state.tabs.tabs.iter().filter(|t| t.path == p).count() > 1;
        if !twice && state.docs.get(&p).is_some_and(Doc::is_dirty) {
            skipped += 1;
        } else {
            do_close(state, j, false);
        }
    }
    if skipped > 0 {
        state.status.info(crate::i18n::trn(
            "{n} tab with unsaved changes was kept",
            "{n} tabs with unsaved changes were kept",
            skipped,
        ));
    }
    if !gone.is_empty() {
        gone.sort();
        let close = |discard| {
            let close = |path: &PathBuf| Command::CloseTabByPath {
                path: path.clone(),
                discard,
            };
            gone.iter().map(close).collect()
        };
        let (save, discard) = (close(false), close(true));
        gone.dedup();
        let mut message = tr("Save before closing?").to_string();
        save::add_deleted(state, &mut message, &gone);
        state.dialogs.current = Some(Dialog::Unsaved {
            message,
            save,
            discard,
        });
    }
}

pub(super) fn untitled_is_empty(state: &mut CoreMut<'_>, path: &Path) -> bool {
    if !state.tabs.is_untitled(path) {
        return false;
    }
    if state.docs.get(path).is_none()
        && let Some(Err(e)) = state.docs.take_open(path)
    {
        let msg = e.to_string();
        state
            .tabs
            .tabs
            .iter_mut()
            .filter(|t| t.path == path)
            .for_each(|t| t.load_error = Some(msg.clone()));
    }
    state.docs.get(path).is_some_and(|d| d.text.is_empty())
}

pub(super) fn request_close(state: &mut CoreMut<'_>, i: usize) {
    let Some(path) = state.tabs.tabs.get(i).map(|t| t.path.clone()) else {
        return;
    };
    if path.as_os_str().is_empty() {
        do_close(state, i, false);
        return;
    }
    if state.tabs.is_untitled(&path) {
        if untitled_is_empty(state, &path) {
            do_close(state, i, true);
        } else if state.docs.get(&path).is_none() {
            if state.tabs.tabs[i].load_error.is_some() {
                do_close(state, i, true);
            } else {
                state.docs.prefetch.request_open(&path, state.waker.clone());
                state.status.info(tr("Still loading note…"));
            }
        } else {
            state.dialogs.current = Some(Dialog::Unsaved {
                message: fill(
                    tr("Save \"{name}\" before closing?"),
                    &[("name", &untitled_title(&path))],
                ),
                save: vec![Command::SaveAs {
                    path: path.clone(),
                    after: AfterSave::CloseTab,
                }],
                discard: vec![Command::CloseTabByPath {
                    path,
                    discard: true,
                }],
            });
        }
        return;
    }
    if state.config.autosave {
        autosave_path_inner(state, &path);
    }
    let twice = state.tabs.tabs.iter().filter(|t| t.path == path).count() > 1;
    let gone = state.docs.get(&path).is_some_and(Doc::is_last_copy);
    if !twice && (gone || state.docs.get(&path).is_some_and(Doc::is_dirty)) {
        let question = if gone {
            tr("{name} was deleted on disk. Save it again before closing?")
        } else {
            tr("Save changes to {name}?")
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        state.dialogs.current = Some(Dialog::Unsaved {
            message: fill(question, &[("name", &name)]),
            save: vec![Command::CloseTabByPath {
                path: path.clone(),
                discard: false,
            }],
            discard: vec![Command::CloseTabByPath {
                path,
                discard: true,
            }],
        });
        return;
    }
    do_close(state, i, false);
}

pub fn untitled_title(path: &Path) -> String {
    let stem = path.file_stem().map(|n| n.to_string_lossy());
    let stem = stem.unwrap_or_default();
    match stem.strip_prefix("Untitled-") {
        Some(n) => format!("{}-{n}", tr("Untitled")),
        None => stem.into_owned(),
    }
}

pub(super) fn do_close(state: &mut CoreMut<'_>, i: usize, discard: bool) {
    let closed = state.tabs.close(i);
    if state.tabs.ensure_one() {
        *state.focus_empty_page = true;
    }
    if let Some(path) = closed.filter(|p| !p.as_os_str().is_empty()) {
        if state.tabs.is_untitled(&path) {
            drop_untitled(state, &path);
            return;
        }
        if discard && !state.tabs.is_open(&path) {
            state.docs.remove(&path);
        }
        release_doc(state, &path);
    }
}

pub(super) fn new_tab(state: &mut CoreMut<'_>) {
    autosave_active(state);
    state.tabs.new_empty();
    *state.focus_empty_page = true;
}

pub(super) fn start_untitled(state: &mut CoreMut<'_>, text: &str) {
    autosave_active(state);
    state.start_untitled(text);
}

pub(super) fn activate(state: &mut CoreMut<'_>, i: usize) {
    if i < state.tabs.tabs.len() && state.tabs.active != Some(i) {
        autosave_active(state);
        state.tabs.active = Some(i);
    }
}

pub(super) fn cycle(state: &mut CoreMut<'_>, next: bool) {
    let n = state.tabs.tabs.len();
    if n == 0 {
        return;
    }
    let i = match (state.tabs.active, next) {
        (None, true) => 0,
        (None, false) => n - 1,
        (Some(a), true) => (a + 1) % n,
        (Some(a), false) => (a + n - 1) % n,
    };
    if state.tabs.active != Some(i) {
        activate(state, i);
    }
}

pub(super) fn close_by_path(state: &mut CoreMut<'_>, path: &Path, discard: bool) {
    if !discard {
        if let Some(d) = state.docs.get_mut(path) {
            d.mark_unsaved_if_clean_when_deleted();
        }
        if !save_path_inner(state, path, false) {
            return;
        }
    }
    if let Some(i) = state.tabs.find(path) {
        do_close(state, i, discard);
    }
}
