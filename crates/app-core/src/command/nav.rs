use super::*;

pub(super) fn open_path(state: &mut CoreMut<'_>, path: PathBuf, new_tab: bool, line: Option<u32>) {
    let _ = open_path_ex(state, path, new_tab, line, false);
}

#[cfg(feature = "pdf-view")]
pub(super) fn open_pdf(
    state: &mut CoreMut<'_>,
    path: PathBuf,
    new_tab: bool,
    page: Option<usize>,
    selection: Option<(usize, usize)>,
) {
    if let Some(idx) = open_path_ex(state, path, new_tab, None, false)
        && (page.is_some() || selection.is_some())
        && let Some(tab) = state.tabs.tabs.get_mut(idx)
    {
        tab.drop_restore();
        tab.pending_pdf = Some(crate::tabs::PdfTarget { page, selection });
        if FileKind::from_path(&tab.path) == FileKind::Typst
            && tab.view == iron_sheets_core::config::ViewMode::Source
        {
            tab.view = iron_sheets_core::config::ViewMode::Split;
        }
    }
}

pub(crate) fn open_created(state: &mut CoreMut<'_>, path: PathBuf, new_tab: bool) {
    let _ = open_path_ex(state, path, new_tab, None, true);
}

pub(super) fn open_path_ex(
    state: &mut CoreMut<'_>,
    path: PathBuf,
    new_tab: bool,
    line: Option<u32>,
    sync: bool,
) -> Option<usize> {
    let path = std::path::absolute(&path).unwrap_or(path);
    if sync && path.is_dir() {
        state.status.error(fill(
            tr("{path} is a folder"),
            &[("path", &path.display().to_string())],
        ));
        return None;
    }
    autosave_active(state);
    let ready = if sync {
        state.docs.open(&path).map(|_| true)
    } else {
        state
            .docs
            .take_open(&path)
            .map_or(Ok(false), |r| r.map(|_| true))
    };
    let ready_ok = matches!(ready, Ok(true));
    match ready {
        Err(e) => {
            state.status.error(cannot_open(&path, &e.to_string()));
            return None;
        }
        Ok(false) => state.docs.prefetch.request_open(&path, state.waker.clone()),
        Ok(true) => {}
    }
    let active = state.tabs.active_path().map(Path::to_path_buf);
    let take_over = active
        .as_deref()
        .is_some_and(|a| untitled_is_empty(state, a));
    let can_replace = match active.as_deref().and_then(|p| state.docs.get(p)) {
        Some(d) => {
            !(d.is_dirty() && !state.config.autosave)
                && !(state.tabs.is_untitled(&d.path) && !d.text.is_empty())
        }
        None => true,
    };
    let view = state.default_view_for(&path);
    let old_view = state.tabs.active_tab().map(|t| t.view);
    let o = state
        .tabs
        .open_ex(&path, new_tab, can_replace, view, take_over);
    if let (false, false, Some(old), Some(v)) = (ready_ok, take_over, o.released.clone(), old_view)
    {
        state.tabs.tabs[o.index].replaced = Some((old, v));
    }
    if let Some(old) = o.released {
        if state.tabs.is_untitled(&old) && !state.tabs.is_open(&old) && take_over {
            drop_untitled(state, &old);
        } else {
            release_doc(state, &old);
        }
    }
    if let Some(l) = line {
        state.tabs.tabs[o.index].drop_restore();
        match state.docs.get(&path) {
            Some(doc) => {
                let at = nth_line_start(&doc.text, l);
                state.tabs.tabs[o.index].pending_cursor = Some(at..at);
            }
            None => state.tabs.tabs[o.index].pending_line = Some(l),
        }
    }
    Some(o.index)
}

pub fn prefetch_restored_tabs<U>(state: &mut AppState<U>) -> bool {
    prefetch_restored_tabs_inner(&mut state.core_mut())
}

pub(super) fn prefetch_restored_tabs_inner(state: &mut CoreMut<'_>) -> bool {
    if state.is_active_tab_loading() || !state.docs.prefetch.is_idle() {
        return state
            .tabs
            .tabs
            .iter()
            .any(|t| !t.is_empty() && state.docs.get(&t.path).is_none());
    }
    state
        .tabs
        .tabs
        .iter()
        .filter(|t| !t.is_empty() && state.docs.get(&t.path).is_none())
        .any(|t| state.docs.prefetch.request_once(&t.path))
}

#[derive(Default)]
pub struct LinkPrefetch {
    note: Option<(PathBuf, u64, u64)>,
    queue: Vec<PathBuf>,
}

const LINK_PREFETCH_MAX: usize = 12;

fn link_targets(
    idx: &iron_sheets_core::index::Index,
    id: iron_sheets_core::index::NoteId,
    from: &Path,
) -> Vec<PathBuf> {
    let Some(meta) = idx.get(id) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = Vec::new();
    let links = meta
        .links
        .iter()
        .filter(|l| !l.embed)
        .chain(meta.links.iter().filter(|l| l.embed));
    for l in links {
        let found = match idx
            .resolve(&l.target, Some(from))
            .and_then(|id| idx.get(id))
        {
            Some(m) => Some(m.path.clone()),
            None => idx.resolve_file(&l.target, Some(from)),
        };
        if let Some(p) = found.filter(|p| !out.contains(p)) {
            out.push(p);
        }
        if out.len() == LINK_PREFETCH_MAX {
            break;
        }
    }
    out.reverse();
    out
}

pub fn prefetch_link_targets<U>(state: &mut AppState<U>) -> bool {
    let Some(path) = state
        .tabs
        .active_path()
        .filter(|p| !state.tabs.is_untitled(p))
    else {
        return false;
    };
    let Some(doc) = state.docs.get(path) else {
        return false;
    };
    let generation = state.indexer.index().try_read().map(|ix| ix.generation());
    let current = |note: &(PathBuf, u64, u64)| {
        note.0 == path && note.1 == doc.indexed_version && Some(note.2) == generation
    };
    if state.link_prefetch.note.as_ref().is_some_and(current)
        && state.link_prefetch.queue.is_empty()
    {
        return false;
    }
    if !state.docs.prefetch.is_idle() {
        return true;
    }
    if !state.link_prefetch.note.as_ref().is_some_and(current) {
        let index = state.indexer.index();
        let Some(idx) = index.try_read() else {
            return true;
        };
        let targets = idx
            .by_path(path)
            .map_or_else(Vec::new, |id| link_targets(&idx, id, path));
        state.link_prefetch.note =
            Some((path.to_path_buf(), doc.indexed_version, idx.generation()));
        state.link_prefetch.queue = targets;
    }
    while let Some(p) = state.link_prefetch.queue.pop() {
        if state.docs.prefetch.request_once(&p) {
            return true;
        }
    }
    false
}

pub fn poll_open<U>(state: &mut AppState<U>) -> bool {
    poll_open_inner(&mut state.core_mut())
}

fn poll_reloads(state: &mut CoreMut<'_>) -> bool {
    let poll = state.docs.poll_reloads(state.waker);
    for (p, e) in poll.failed {
        state.status.error(cannot_reload(&p, &e.to_string()));
    }
    for p in &poll.reloaded {
        fix_cursors_parts(state.docs, state.tabs, p);
    }
    poll.kept || !poll.reloaded.is_empty()
}

pub(super) fn poll_open_inner(state: &mut CoreMut<'_>) -> bool {
    if let Some(l) = state.pending_link.take() {
        if l.since.elapsed() >= LINK_GIVE_UP {
            state.status.error(fill(
                tr("Index busy: link to \"{note}\" not opened, click it again"),
                &[("note", &l.note)],
            ));
        } else {
            open_link(state, &l.note, l.heading.as_deref(), l.from, l.new_tab);
            if let Some(p) = state.pending_link.as_mut() {
                p.since = l.since;
            }
        }
    }
    let reloads = poll_reloads(state);
    let Some(i) = state
        .tabs
        .active
        .filter(|&i| state.tabs.tabs.get(i).is_some_and(|t| !t.is_empty()))
    else {
        return reloads;
    };
    if state.tabs.tabs[i].load_error.is_some() {
        return reloads;
    }
    let path = state.tabs.tabs[i].path.clone();
    if state.docs.get(&path).is_none() {
        match state.docs.take_open(&path) {
            Some(Ok(_)) => {}
            Some(Err(e)) => {
                state.status.error(cannot_open(&path, &e.to_string()));
                if let Some((old_pos, old, view)) = state.tabs.tabs[i].replaced_hist.take() {
                    state.tabs.tabs[i].restore_history_entry(old_pos, old, view);
                    return true;
                }
                if let Some((old, view)) = state.tabs.tabs[i].replaced.take() {
                    let t = &mut state.tabs.tabs[i];
                    t.pop_replaced_history();
                    t.path = old;
                    t.view = view;
                    t.reset_panes();
                    state.tabs.recall(i);
                    return true;
                }
                state.tabs.tabs[i].load_error = Some(e.to_string());
                return true;
            }
            None => {
                state.docs.prefetch.request_open(&path, state.waker.clone());
                return false;
            }
        }
    }
    state.tabs.tabs[i].replaced = None;
    state.tabs.tabs[i].replaced_hist = None;
    if let (Some(l), Some(doc)) = (
        state.tabs.tabs[i].pending_line.take(),
        state.docs.get(&path),
    ) {
        let at = nth_line_start(&doc.text, l);
        state.tabs.tabs[i].pending_cursor = Some(at..at);
    } else if state.tabs.tabs[i].pending_cursor.is_some() {
        fix_cursors_parts(state.docs, state.tabs, &path);
    }
    reloads
}

#[derive(Debug, Clone)]
pub struct PendingLink {
    pub(super) note: String,
    pub(super) heading: Option<String>,
    pub(super) from: Option<PathBuf>,
    pub(super) new_tab: bool,
    pub(super) since: std::time::Instant,
}

pub(super) const LINK_GIVE_UP: std::time::Duration = std::time::Duration::from_secs(3);

pub(super) fn open_link(
    state: &mut CoreMut<'_>,
    note: &str,
    heading: Option<&str>,
    from: Option<PathBuf>,
    new_tab: bool,
) {
    let mut found: Option<(PathBuf, Option<u32>)> = None;
    if note.trim().is_empty() {
        found = from.clone().map(|f| (f, None));
    }
    if !note.trim().is_empty() || (found.is_some() && heading.is_some()) {
        let idx = state.indexer.index();
        let Some(g) = idx.try_read() else {
            *state.pending_link = Some(PendingLink {
                note: note.to_string(),
                heading: heading.map(str::to_string),
                from,
                new_tab,
                since: std::time::Instant::now(),
            });
            return;
        };
        if !note.trim().is_empty() {
            if let Some(id) = g.resolve(note, from.as_deref()) {
                if let Some(meta) = g.get(id) {
                    found = Some((meta.path.clone(), None));
                }
            } else if let Some(p) = g.resolve_file(note, from.as_deref()) {
                if FileKind::from_path(&p) == FileKind::Other {
                    drop(g);
                    let _ = open::that_detached(&p);
                    return;
                }
                found = Some((p, None));
            }
        }
        if let (Some((path, line)), Some(h)) = (found.as_mut(), heading) {
            if let Some(meta) = g.by_path(path).and_then(|id| g.get(id)) {
                let want = h.trim().to_lowercase();
                *line = meta
                    .headings
                    .iter()
                    .find(|x| x.text.trim().to_lowercase() == want)
                    .map(|x| x.line);
            }
        }
    }
    match found {
        #[cfg(feature = "pdf-view")]
        Some((path, _))
            if FileKind::from_path(&path) == FileKind::Pdf
                || (FileKind::from_path(&path) == FileKind::Typst
                    && heading.is_some_and(|h| {
                        iron_sheets_core::links::parse_pdf_fragment(h)
                            .page
                            .is_some()
                    })) =>
        {
            let target = heading.map(iron_sheets_core::links::parse_pdf_fragment);
            open_pdf(
                state,
                path,
                new_tab,
                target.and_then(|t| t.page),
                target.and_then(|t| t.selection),
            );
        }
        Some((path, line)) => open_path(state, path, new_tab, line),
        None => {
            let name = note.rsplit(['/', '\\']).next().unwrap_or(note).trim();
            if name.is_empty() {
                return;
            }
            let dir = from
                .as_deref()
                .map(parent_of)
                .filter(|d| d.is_dir())
                .or_else(|| state.workspace.roots.first().cloned());
            if dir.is_none() {
                state
                    .status
                    .error(tr("Add a folder to the workspace first"));
                return;
            }
            state.dialogs.confirm(
                tr("Create note"),
                fill(tr("Note '{name}' does not exist."), &[("name", name)]),
                tr("Create"),
                vec![Command::CreateLinkedNote {
                    note: note.to_string(),
                    from,
                    new_tab,
                }],
            );
        }
    }
}

pub(super) fn create_linked_note(
    state: &mut CoreMut<'_>,
    note: &str,
    from: Option<&Path>,
    new_tab: bool,
) {
    let name = note.rsplit(['/', '\\']).next().unwrap_or(note).trim();
    if name.is_empty() {
        return;
    }
    let dir = from
        .map(parent_of)
        .filter(|d| d.is_dir())
        .or_else(|| state.workspace.roots.first().cloned());
    let Some(dir) = dir else {
        state
            .status
            .error(tr("Add a folder to the workspace first"));
        return;
    };
    match ops::create_note(&dir, name, "md", "") {
        Ok(p) => {
            state.tree.invalidate(&dir);
            state.indexer.file_changed(p.clone());
            crate::change_history::record(state, crate::change_history::FileEvent::Created(p.clone()));
            state.status.info(fill(
                tr("Created {path}"),
                &[("path", &p.display().to_string())],
            ));
            open_created(state, p, new_tab);
        }
        Err(e) => state.status.error(fill(
            tr("Cannot create note: {error}"),
            &[("error", &e.to_string())],
        )),
    }
}

pub(super) fn open_url(state: &mut CoreMut<'_>, url: &str) {
    let l = url.to_ascii_lowercase();
    if l.starts_with("http://") || l.starts_with("https://") || l.starts_with("mailto:") {
        if let Err(e) = open::that_detached(url) {
            state.status.error(fill(
                tr("Cannot open URL: {error}"),
                &[("error", &e.to_string())],
            ));
        }
    } else {
        state
            .status
            .error(tr("Only http, https and mailto links can be opened"));
    }
}

pub(super) fn history(state: &mut CoreMut<'_>, back: bool) {
    let Some((old_pos, old_view, target)) = state.tabs.active_tab().and_then(|t| {
        let target = if back {
            t.hist_pos.checked_sub(1).and_then(|i| t.history.get(i))
        } else {
            t.history.get(t.hist_pos + 1)
        };
        target.cloned().map(|p| (t.hist_pos, t.view, p))
    }) else {
        return;
    };
    autosave_active(state);
    let ready_ok = match state.docs.take_open(&target) {
        Some(Ok(_)) => true,
        Some(Err(e)) => {
            state.status.error(cannot_open(&target, &e.to_string()));
            return;
        }
        None => {
            state
                .docs
                .prefetch
                .request_open(&target, state.waker.clone());
            false
        }
    };
    if let Some((idx, old, _)) = state.tabs.go_history(back) {
        if ready_ok {
            fix_cursors_parts(state.docs, state.tabs, &target);
        } else {
            state.tabs.tabs[idx].replaced_hist = Some((old_pos, old.clone(), old_view));
        }
        release_doc(state, &old);
    }
}
