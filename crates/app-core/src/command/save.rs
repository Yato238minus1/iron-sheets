use super::*;
use crate::docs::Doc;
use crate::state::StatusMsg;
use std::io;
use std::time::{Duration, Instant};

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
        &[
            ("path", &path.display().to_string()),
            ("error", &write_error_text(error)),
        ],
    )
}

fn changed_text(d: &Doc) -> String {
    let text = tr("{name} changed on disk and is not saved any more");
    fill(text, &[("name", &super::copy::name_of(&d.path))])
}

pub fn stuck_text(d: &Doc) -> Option<String> {
    let text = if !d.is_stuck() {
        return None;
    } else if d.deleted {
        tr("{name} was deleted on disk and is not saved any more")
    } else if d.external_change {
        return Some(changed_text(d));
    } else {
        return d.save_error.as_ref().map(|e| cannot_save(&d.path, e));
    };
    Some(fill(text, &[("name", &super::copy::name_of(&d.path))]))
}

const GONE_GRACE: Duration = Duration::from_secs(1);

pub fn tell_stuck<U>(state: &mut AppState<U>) -> Option<Duration> {
    if state.journal.pairing > 0 {
        return None;
    }
    let mut wait: Option<Duration> = None;
    let mut news: Vec<(PathBuf, String)> = Vec::new();
    for d in state.docs.iter_mut() {
        let blocked = d.autosave_blocked();
        if !d.deleted {
            d.gone_since = None;
        } else if blocked && !d.told_stuck {
            let since = d.gone_since.get_or_insert_with(Instant::now);
            let left = GONE_GRACE.saturating_sub(since.elapsed());
            if !left.is_zero() {
                wait = Some(wait.map_or(left, |w| w.min(left)));
                continue;
            }
        }
        if blocked && !d.told_stuck {
            news.extend(stuck_text(d).map(|text| (d.path.clone(), text)));
        }
        d.told_stuck = blocked;
    }
    news.sort();
    for (path, text) in news {
        if state.tabs.active_path() == Some(path.as_path()) {
            state.status.error(text);
        } else {
            let show = Command::OpenPath {
                path: path.clone(),
                new_tab: true,
                line: None,
            };
            state.status.error_with(text, crate::tr_noop!("Show"), show);
        }
        state.status.about(path);
    }
    let docs = &state.docs;
    let solved = |p: &Path| docs.get(p).is_some_and(|d| !d.is_stuck());
    state.status.end(|m| m.note.as_deref().is_some_and(solved));
    let deleted = |p: &Path| docs.get(p).filter(|d| d.deleted).map(changed_text);
    let outdated = |m: &StatusMsg| m.note.as_deref().and_then(deleted) == Some(m.text.clone());
    state.status.end(outdated);
    wait
}

pub fn rescue<U>(state: &mut AppState<U>) -> String {
    let state = &mut state.core_mut();
    let unsaved = |d: &&Doc| {
        let ours = !d.read_only && !d.kind.is_viewed() && !d.text.is_empty();
        ours && d.would_lose_text()
    };
    let notes = state.docs.iter().filter(unsaved);
    let notes: Vec<_> = notes.map(|d| (d.path.clone(), d.text.clone())).collect();
    let (mut kept, mut lost) = (Vec::new(), String::new());
    for (path, text) in notes {
        let to = state.next_untitled();
        let dir = std::fs::create_dir_all(&state.tabs.untitled_dir);
        match dir.and_then(|()| iron_sheets_core::textio::write_new(&to, text.as_bytes())) {
            Ok(()) => kept.push(path),
            Err(e) => {
                lost.push('\n');
                lost.push_str(&cannot_save(&path, &e.to_string()));
            }
        }
    }
    let mut message = String::new();
    if !kept.is_empty() {
        message.push_str(tr(
            "Unsaved text is kept as untitled notes, offered at the next start:",
        ));
        add_names(state, &mut message, kept.iter());
    }
    message + &lost
}

pub(super) fn needs_another_place(error: &io::Error, windows: bool) -> bool {
    match error.kind() {
        io::ErrorKind::PermissionDenied => !windows || error.raw_os_error().is_none(),
        io::ErrorKind::ReadOnlyFilesystem | io::ErrorKind::NotFound => true,
        _ => false,
    }
}

fn save_failed(state: &mut CoreMut<'_>, path: &Path, error: &io::Error) {
    let msg = cannot_save(path, &error.to_string());
    if let Some(d) = state.docs.get_mut(path).filter(|d| d.external_change) {
        d.told_stuck = true;
        state.status.error(msg);
        state.status.about(path.to_path_buf());
        return;
    }
    let (label, cmd) = if needs_another_place(error, cfg!(windows)) {
        let save_as = Command::SaveAs {
            path: path.to_path_buf(),
            after: AfterSave::Nothing,
        };
        (crate::tr_noop!("Save as..."), save_as)
    } else {
        (crate::tr_noop!("Retry"), Command::SaveAll)
    };
    state.status.error_with(msg, label, cmd);
    state.status.about(path.to_path_buf());
}

pub fn save_path<U>(state: &mut AppState<U>, path: &Path, announce: bool) -> bool {
    save_path_inner(&mut state.core_mut(), path, announce)
}

pub(super) fn save_path_inner(state: &mut CoreMut<'_>, path: &Path, announce: bool) -> bool {
    if state.docs.is_saving(path) {
        state.docs.save_async(path, true, announce, state.waker);
        return true;
    }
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
            save_failed(state, path, &e);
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
    } else if let Some(d) = state.docs.get(&p).filter(|d| d.read_only) {
        state.status.error(if d.kind.is_viewed() {
            tr("This file cannot be written back")
        } else {
            tr("This file was opened read-only (invalid UTF-8)")
        });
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
    if state
        .docs
        .get(path)
        .is_some_and(super::super::docs::Doc::autosave_blocked)
    {
        return true;
    }
    save_path_inner(state, path, false)
}

pub fn autosave_async<U>(state: &mut AppState<U>, path: &Path) {
    autosave_async_parts(&mut state.docs, &state.waker, path);
}

pub(super) fn autosave_async_parts(docs: &mut DocStore, waker: &Arc<dyn Waker>, path: &Path) {
    if !docs
        .get(path)
        .is_some_and(super::super::docs::Doc::autosave_blocked)
    {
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
    let finished = state.docs.poll_saves();
    if !finished.is_empty() || !state.docs.any_saving() {
        let newer = |c: &Command| {
            matches!(
                c,
                Command::Move { links: None, .. } | Command::MoveMany { .. }
            )
        };
        let at = state.commands.iter().position(newer);
        let at = at.unwrap_or(state.commands.len());
        state.commands.splice(at..at, state.after_saves.drain(..));
    }
    for f in finished {
        if let Some(e) = &f.hist_error {
            state.status.error(fill(
                tr("Cannot store the undo history: {error}"),
                &[("error", e)],
            ));
        }
        match f.error {
            None => {
                if !state
                    .docs
                    .get(&f.path)
                    .is_some_and(super::super::docs::Doc::is_dirty)
                {
                    after_save_parts(state.docs, state.indexer, state.modules, &f.path);
                }
                if f.announce {
                    state.status.info(tr("Saved"));
                }
            }
            Some(e) => {
                let conflict = |d: &Doc| d.external_change;
                let known = f.repeated || state.docs.get(&f.path).is_some_and(conflict);
                if f.announce || f.reopen || !known {
                    save_failed(state, &f.path, &e);
                }
                if f.reopen {
                    state.commands.push(Command::OpenPath {
                        path: f.path,
                        new_tab: true,
                        line: None,
                    });
                }
            }
        }
    }
    for p in state.docs.written_after_leaving() {
        release_doc(state, &p);
    }
}

pub(crate) fn wait_for_saves(state: &mut CoreMut<'_>, path: &Path, cmd: Command) -> bool {
    if !state.docs.saving_under(path) {
        return false;
    }
    state.after_saves.push(cmd);
    state.status.info(tr("Waiting for a save to finish..."));
    true
}

pub fn save_all<U>(state: &mut AppState<U>) {
    save_all_inner(&mut state.core_mut());
}

pub(super) fn save_all_inner(state: &mut CoreMut<'_>) {
    for p in state.docs.dirty_paths() {
        autosave_path_inner(state, &p);
    }
}

pub(super) fn save_all_in_background(state: &mut CoreMut<'_>) {
    for p in state.docs.dirty_paths() {
        save_path_async_parts(state.docs, state.waker, &p, true);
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
        tr("Untitled").into()
    } else {
        cleaned
    }
}

pub(super) fn save_target(dir: &Path, value: &str, exts: &[String]) -> Result<PathBuf, String> {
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
                    || iron_sheets_core::FileKind::from_ext(e) == iron_sheets_core::FileKind::D2
                    || exts.iter().any(|x| x.eq_ignore_ascii_case(e))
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

fn write_copy(state: &mut CoreMut<'_>, from: &Path, to: &Path) -> bool {
    let doc = match state.docs.open(from) {
        Ok(d) => d,
        Err(e) => {
            state.status.error(cannot_save(to, &e.to_string()));
            return false;
        }
    };
    if doc.read_only {
        state
            .status
            .error(tr("This file was opened read-only (invalid UTF-8)"));
        return false;
    }
    let bytes = iron_sheets_core::textio::encode_text(&doc.text, doc.line_ending, doc.bom);
    if let Err(e) = iron_sheets_core::textio::write_new(to, &bytes) {
        state.status.error(cannot_save(to, &e.to_string()));
        return false;
    }
    let i = state
        .tabs
        .active
        .filter(|&i| state.tabs.tabs.get(i).is_some_and(|t| t.path == from))
        .or_else(|| state.tabs.find(from));
    if let Some(t) = i.and_then(|i| state.tabs.tabs.get_mut(i)) {
        t.path = to.to_path_buf();
        for h in t.history.iter_mut().filter(|h| *h == from) {
            *h = to.to_path_buf();
        }
    }
    state.docs.rename(from, to);
    if state.tabs.is_open(from) {
        if let Err(e) = state.docs.open(from) {
            state.status.error(fill(
                tr("Cannot open {path}: {error}"),
                &[
                    ("path", &from.display().to_string()),
                    ("error", &error_text(&e.to_string())),
                ],
            ));
        }
    }
    true
}

pub(super) fn save_untitled_as(state: &mut CoreMut<'_>, from: &Path, to: &Path, after: AfterSave) {
    let untitled =
        state.tabs.is_untitled(from) && !state.docs.get(from).is_some_and(|d| d.external_change);
    if !untitled && !state.tabs.is_open(from) {
        return;
    }
    let deferred = Command::SaveAsTo {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        after,
    };
    if state.docs.is_saving(from) && wait_for_saves(state, from, deferred) {
        return;
    }
    if std::fs::symlink_metadata(to).is_ok()
        || state.docs.get(to).is_some_and(|d| !d.gives_way())
        || state.tabs.is_open(to)
    {
        state.status.error(fill(
            tr("{path} already exists; pick another name"),
            &[("path", &to.display().to_string())],
        ));
        return;
    }
    let mut moved = false;
    if untitled {
        let Ok(doc) = state.docs.open(from) else {
            state.status.error(tr("Cannot read the untitled note"));
            return;
        };
        let empty = doc.text.is_empty();
        moved = save_path_inner(state, from, false);
        if moved && empty {
            let made = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(to);
            if let Err(e) = made {
                state.status.error(cannot_save(to, &e.to_string()));
                return;
            }
            let _ = iron_sheets_core::untitled::remove_empty(from);
        } else if moved {
            if let Err(e) = iron_sheets_core::untitled::move_file(from, to) {
                state.status.error(cannot_save(to, &e.to_string()));
                return;
            }
        }
    }
    if !moved && !write_copy(state, from, to) {
        return;
    }
    if matches!(
        &state.dialogs.current,
        Some(Dialog::Prompt { action: PromptAction::SaveUntitled { path, .. }, .. }) if path == from
    ) {
        state.dialogs.current = None;
    }
    if moved {
        state.docs.rename(from, to);
        state.tabs.rename_path(from, to);
    }
    if let Some(d) = state.docs.get_mut(to) {
        d.mark_saved();
        d.indexed_version = d.version;
        d.disk_mtime = std::fs::metadata(to).and_then(|m| m.modified()).ok();
        d.save_error = None;
        d.external_change = false;
        d.deleted = false;
    }
    let dir = parent_of(to);
    state.tree.invalidate(&dir);
    state.indexer.file_changed(to.to_path_buf());
    state.modules.on_save(to);
    state.tree.reveal(to);
    *state.reveal_request = Some(to.to_path_buf());
    let saved = fill(
        tr("Saved as {path}"),
        &[("path", &to.display().to_string())],
    );
    if state.workspace.root_of(to).is_some()
        || matches!(after, AfterSave::Quit)
        || !fits_as_root(&dir, home_dir().as_deref())
    {
        state.status.info(saved);
    } else {
        let add = (tr("Add its folder"), Command::AddRoot(dir));
        state.notify(saved, Some(add), 10);
    }
    match after {
        AfterSave::Nothing => super::focus_editor_on(state, to),
        AfterSave::CloseTab => {
            if let Some(i) = state.tabs.find(to) {
                do_close(state, i, false);
            }
        }
        AfterSave::Quit => state.commands.push(Command::Quit),
    }
}

fn has_text(docs: &DocStore, path: &Path) -> bool {
    match docs.get(path) {
        Some(d) => !d.text.is_empty(),
        None => match std::fs::metadata(path) {
            Ok(m) => m.len() > 0,
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        },
    }
}

pub(super) fn untitled_with_text(state: &CoreMut<'_>) -> Vec<PathBuf> {
    state
        .tabs
        .tabs
        .iter()
        .filter(|t| state.tabs.is_untitled(&t.path) && has_text(state.docs, &t.path))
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
    let untitled = state.tabs.is_untitled(&path);
    if !untitled && !state.tabs.is_open(&path) {
        if state.docs.get(&path).is_none() {
            return;
        }
        open_path(state, path.clone(), true, None);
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
    if untitled {
        let hint = suggested_name_parts(state.docs, &path);
        let dir = PathBuf::new();
        let action = PromptAction::SaveUntitled { path, dir, after };
        super::files::name_prompt(state, want, &hint, action);
        return;
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
    let ext = path.extension().map(|s| s.to_string_lossy().into_owned());
    let (name, exts): (_, Vec<_>) = (stem.unwrap_or_default(), ext.into_iter().collect());
    let (dirs, sel) = folder_choices(state, want);
    let dir = dirs.get(sel).map(|d| d.1.clone()).unwrap_or_default();
    state.dialogs.prompt_in_folders(
        tr("Save note as"),
        tr("Name"),
        "",
        PromptAction::SaveUntitled { path, dir, after },
        dirs,
        sel,
    );
    state
        .dialogs
        .set_hint(&name, (!exts.is_empty()).then_some((exts, 0)));
}

pub(super) fn folder_choices(
    state: &mut CoreMut<'_>,
    want: Option<PathBuf>,
) -> (Vec<(String, PathBuf)>, usize) {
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
    (dirs, sel)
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

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

pub(super) fn fits_as_root(dir: &Path, home: Option<&Path>) -> bool {
    dir.parent().is_some() && home.is_none_or(|h| !h.starts_with(dir))
}

pub(super) fn save_as_dirs(cwd: std::io::Result<PathBuf>) -> Vec<(String, PathBuf)> {
    let home = home_dir();
    let cwd = cwd.ok().filter(|d| Some(d) != home.as_ref());
    home.map(|h| (tr("Home folder").into(), h))
        .into_iter()
        .chain(cwd.map(|d| (tr("Current folder").into(), d)))
        .collect()
}

pub(super) fn reload(state: &mut CoreMut<'_>, p: PathBuf) {
    state.docs.reload_discarding(&p, state.waker.clone());
}

pub(super) fn save_again(state: &mut CoreMut<'_>, p: &Path) {
    match state.docs.get_mut(p) {
        Some(d) if d.read_only || d.kind.is_viewed() => {
            state.status.error(tr("This file cannot be written back"));
        }
        Some(d) => {
            d.mark_unsaved_if_clean();
            state.docs.save_async(p, true, true, state.waker);
        }
        None => {}
    }
}

pub(super) fn keep_mine(state: &mut CoreMut<'_>, p: &Path) {
    if state.docs.get(p).is_some_and(|d| d.external_change) {
        state.docs.keep_mine(p, state.waker.clone());
    } else {
        state.status.info(tr("This note did not change on disk"));
    }
}

fn session_kept(state: &CoreMut<'_>) -> bool {
    state.config.restore_session && !state.instance.session_elsewhere
}

fn note_line(state: &CoreMut<'_>, path: &Path) -> String {
    if !state.tabs.is_untitled(path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        return name.unwrap_or_default();
    }
    let title = untitled_title(path);
    let text = state.docs.get(path).map(|d| d.text.as_str());
    match text.and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty())) {
        Some(l) => format!("{title}: {}", l.chars().take(60).collect::<String>()),
        None => title,
    }
}

fn add_names<'a>(
    state: &CoreMut<'_>,
    message: &mut String,
    mut notes: impl Iterator<Item = &'a PathBuf>,
) {
    for p in notes.by_ref().take(10) {
        message.push('\n');
        message.push_str(&note_line(state, p));
    }
    if notes.next().is_some() {
        message.push_str("\n…");
    }
}

fn cannot_save_now(state: &mut CoreMut<'_>, path: &Path) -> bool {
    !save_path_inner(state, path, false) || state.docs.get(path).is_some_and(Doc::is_dirty)
}

pub(super) fn cannot_save_below(state: &mut CoreMut<'_>, path: &Path) -> bool {
    let ours = |d: &&mut Doc| d.path.starts_with(path) && !d.read_only && !d.kind.is_viewed();
    for d in state.docs.iter_mut().filter(ours) {
        d.mark_unsaved_if_clean_when_deleted();
    }
    let mut unsaved = state.docs.dirty_paths();
    unsaved.retain(|p| p.starts_with(path));
    unsaved.retain(|p| cannot_save_now(state, p));
    unsaved.sort();
    let Some(first) = unsaved.first() else {
        return false;
    };
    let mut message = tr("These notes could not be saved. Save your text under another name before moving them to the trash?").to_string();
    add_names(state, &mut message, unsaved.iter());
    state.dialogs.current = Some(Dialog::Unsaved {
        message,
        save: vec![Command::SaveAs {
            path: first.clone(),
            after: AfterSave::Nothing,
        }],
        discard: vec![Command::TrashUnsaved(path.to_path_buf())],
    });
    true
}

fn is_stuck(docs: &DocStore, path: &Path) -> bool {
    docs.get(path)
        .is_some_and(|d| d.external_change || d.save_error.is_some())
}

pub(super) fn has_unsaved(state: &CoreMut<'_>) -> bool {
    !state.docs.dirty_paths().is_empty() || state.docs.iter().any(Doc::is_last_copy)
}

fn last_copies(state: &CoreMut<'_>) -> Vec<PathBuf> {
    let listed = |d: &Doc| d.is_dirty() && is_stuck(state.docs, &d.path);
    let gone = |d: &&Doc| d.is_last_copy() && !listed(d);
    let mut gone: Vec<_> = state
        .docs
        .iter()
        .filter(gone)
        .map(|d| d.path.clone())
        .collect();
    gone.sort();
    gone
}

pub(super) fn add_deleted(state: &CoreMut<'_>, message: &mut String, gone: &[PathBuf]) {
    if !gone.is_empty() {
        message.push('\n');
        message.push_str(tr("Deleted on disk; \"Save\" writes them again:"));
        add_names(state, message, gone.iter());
    }
}

fn save_with(state: &CoreMut<'_>, gone: Vec<PathBuf>) -> Vec<Command> {
    let clean = |p: &PathBuf| state.docs.get(p).is_some_and(|d| !d.is_dirty());
    let again = gone.into_iter().filter(clean).map(Command::SaveAgain);
    std::iter::once(Command::SaveAllNow).chain(again).collect()
}

pub(super) fn ask_unsaved(
    state: &mut CoreMut<'_>,
    question: &str,
    go_on: Command,
    discard: Command,
) {
    let gone = last_copies(state);
    let mut dirty = state.docs.dirty_paths();
    dirty.retain(|p| !gone.contains(p));
    dirty.sort_by_key(|p| (!is_stuck(state.docs, p), p.clone()));
    let mut message = question.to_string();
    add_names(state, &mut message, dirty.iter());
    add_deleted(state, &mut message, &gone);
    let next = match dirty.into_iter().next().filter(|p| is_stuck(state.docs, p)) {
        Some(path) => {
            message.push('\n');
            message.push_str(&fill(
                tr("{name} was changed elsewhere or cannot be saved; \"Save\" opens it."),
                &[("name", &note_line(state, &path))],
            ));
            Command::OpenPath {
                path,
                new_tab: true,
                line: None,
            }
        }
        None => go_on,
    };
    let mut save = save_with(state, gone);
    save.push(next);
    state.dialogs.current = Some(Dialog::Unsaved {
        message,
        save,
        discard: vec![discard],
    });
}

pub(super) fn quit(state: &mut CoreMut<'_>) {
    state.instance.save_told = false;
    if state.config.autosave {
        save_all_inner(state);
    }
    if !super::copy::wait_for_jobs(state, Command::Quit) {
        return;
    }
    if state.config.autosave {
        save_all_inner(state);
    }
    state.docs.flush();
    let kept = session_kept(state);
    let mut at_risk = if kept {
        Vec::new()
    } else {
        untitled_with_text(state)
    };
    let loaded: Vec<PathBuf> = state.docs.iter().map(|d| d.path.clone()).collect();
    at_risk.extend(loaded.into_iter().filter(|p| {
        state.tabs.is_untitled(p) && (kept || !state.tabs.is_open(p)) && cannot_save_now(state, p)
    }));
    let gone = last_copies(state);
    let mut dirty = state.docs.dirty_paths();
    dirty.retain(|p| !gone.contains(p));
    let unsaved: Vec<&PathBuf> = dirty
        .iter()
        .filter(|p| !state.tabs.is_untitled(p))
        .collect();
    let conflict = |p: &Path| state.docs.get(p).is_some_and(|d| d.external_change);
    let (stuck, others): (Vec<&PathBuf>, Vec<_>) =
        unsaved.iter().partition(|p| is_stuck(state.docs, p));
    at_risk.extend(stuck.into_iter().cloned());
    at_risk.sort_by_key(|p| !conflict(p));
    let Some(first) = at_risk.first() else {
        if unsaved.is_empty() && gone.is_empty() {
            crate::instances::ask_parked(state);
        } else {
            let question = if unsaved.is_empty() {
                tr("Save before quitting?")
            } else {
                tr("You have unsaved changes. Save before quitting?")
            };
            let mut message = question.to_string();
            add_names(state, &mut message, unsaved.into_iter());
            add_deleted(state, &mut message, &gone);
            let mut save = save_with(state, gone);
            save.push(Command::Quit);
            state.dialogs.current = Some(Dialog::Unsaved {
                message,
                save,
                discard: vec![Command::QuitNow],
            });
        }
        return;
    };
    let mut message = if conflict(first) {
        tr("Another program or window changed these notes. Save yours under another name before quitting?")
    } else if kept || is_stuck(state.docs, first) {
        tr("These notes could not be saved. Save them somewhere else before quitting?")
    } else if !state.config.restore_session {
        tr("Untitled notes are not kept because \"Restore session\" is off. Save before quitting?")
    } else {
        tr("The untitled notes of this window are not kept. Save before quitting?")
    }
    .to_string();
    add_names(state, &mut message, at_risk.iter());
    if !others.is_empty() {
        message.push('\n');
        message.push_str(tr("Also unsaved:"));
        add_names(state, &mut message, others.into_iter());
    }
    add_deleted(state, &mut message, &gone);
    let mut save = save_with(state, gone);
    if !state.tabs.is_open(first) {
        save.push(Command::OpenPath {
            path: first.clone(),
            new_tab: true,
            line: None,
        });
    }
    save.push(Command::SaveAs {
        path: first.clone(),
        after: AfterSave::Quit,
    });
    state.dialogs.current = Some(Dialog::Unsaved {
        message,
        save,
        discard: vec![Command::QuitNow],
    });
}

pub(super) fn quit_now(state: &mut CoreMut<'_>, platform: &mut dyn Platform) {
    if !super::copy::wait_for_jobs(state, Command::QuitNow) {
        return;
    }
    if !state.instance.save_told && !state.flush_session() {
        state.instance.save_told = true;
        super::workspace::ask_unstored(state, tr("Quit anyway"), Command::QuitNow);
        return;
    }
    state.docs.drop_chains();
    state.docs.flush();
    if !session_kept(state) {
        for i in (0..state.tabs.tabs.len()).rev() {
            if state.tabs.is_untitled(&state.tabs.tabs[i].path) {
                do_close(state, i, true);
            }
        }
        files::finish_trash(state);
    }
    state.instance.stop_showing();
    *state.quit_ok = true;
    platform.close_window();
}
