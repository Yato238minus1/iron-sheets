use super::*;
use iron_sheets_core::config::by_others;
use iron_sheets_core::index::lexical;

pub(super) fn open_path(state: &mut CoreMut<'_>, path: PathBuf, new_tab: bool, line: Option<u32>) {
    let _ = open_path_ex(state, path, new_tab, line, false);
}

pub(super) fn go_to_line_prompt(state: &mut CoreMut<'_>) {
    let Some(path) = state.active_path() else {
        return;
    };
    let Some(doc) = state.docs.get_mut(&path) else {
        return;
    };
    let label = fill(
        tr("Line number (1 to {last})"),
        &[("last", &doc.line_index().lines().to_string())],
    );
    let action = PromptAction::GoToLine { path };
    state.dialogs.prompt(tr("Go to line"), &label, "", action);
}

pub(super) fn open_hit(
    state: &mut CoreMut<'_>,
    path: PathBuf,
    new_tab: bool,
    line: u32,
    hit: (u32, String),
) {
    let Some(i) = open_path_ex(state, path, new_tab, Some(line), false) else {
        return;
    };
    let path = state.tabs.tabs[i].path.clone();
    match state.docs.get(&path) {
        Some(d) => mark_hit(state.tabs, i, &d.text, d.version, line, hit),
        None => state.tabs.tabs[i].pending_hit = Some(hit),
    }
}

fn mark_hit(
    tabs: &mut Tabs,
    i: usize,
    text: &str,
    version: u64,
    line: u32,
    (col, want): (u32, String),
) {
    let r = crate::tabs::hit_range(text, line, col, &want);
    tabs.mark_hit(i, r.clone(), r.start..r.start, version);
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

fn as_already_open(state: &CoreMut<'_>, path: PathBuf) -> PathBuf {
    if !cfg!(windows) || state.tabs.find(&path).is_some() {
        return path;
    }
    let tabs = state.tabs.tabs.iter().map(|t| &t.path);
    tabs.chain(state.docs.iter().map(|d| &d.path))
        .find(|open| ops::same_file(open, &path))
        .cloned()
        .unwrap_or(path)
}

pub(super) fn open_path_ex(
    state: &mut CoreMut<'_>,
    path: PathBuf,
    new_tab: bool,
    line: Option<u32>,
    sync: bool,
) -> Option<usize> {
    let path = as_already_open(state, lexical(&std::path::absolute(&path).unwrap_or(path)));
    if sync && path.is_dir() {
        state.status.error(fill(
            tr("{path} is a folder"),
            &[("path", &path.display().to_string())],
        ));
        return None;
    }
    if !crate::instances::may_open(state, &path) {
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
    let (ready_ok, failed) = match ready {
        Ok(ready) => (ready, None),
        Err(e) => (false, Some(e.to_string())),
    };
    match &failed {
        Some(e) => state.status.error(cannot_open(&path, e)),
        None if !ready_ok => state.docs.prefetch.request_open(&path, state.waker.clone()),
        None => {}
    }
    let new_tab = new_tab || failed.is_some();
    let active = state.tabs.active_path().map(Path::to_path_buf);
    let take_over = failed.is_none()
        && active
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
    state.tabs.tabs[o.index].pending_hit = None;
    state.tabs.tabs[o.index].pending_block = None;
    state.tabs.tabs[o.index].load_error = failed;
    if let Some(l) = line {
        state.tabs.tabs[o.index].drop_restore();
        match state.docs.get(&path) {
            Some(doc) => {
                put_cursor_on_line(&mut state.tabs.tabs[o.index], &doc.text, l);
            }
            None => state.tabs.tabs[o.index].pending_line = Some(l),
        }
    }
    Some(o.index)
}

pub fn open_shown<U>(state: &mut AppState<U>, i: usize) {
    let t = &mut state.tabs.tabs[i];
    let taking_over = t.replaced.is_some() || t.replaced_hist.is_some();
    if t.is_empty() || taking_over || t.load_error.is_some() || state.docs.get(&t.path).is_some() {
        return;
    }
    match state.docs.take_open(&t.path) {
        Some(Ok(_)) => {}
        Some(Err(e)) => t.load_error = Some(e.to_string()),
        None => {
            let path = t.path.clone();
            if !state.is_active_tab_loading() {
                state.docs.prefetch.request_open(&path, state.waker.clone());
            }
        }
    }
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
        state.indexer.file_changed(p.clone());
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
                let error = e.to_string();
                state.status.error(cannot_open(&path, &error));
                let t = &mut state.tabs.tabs[i];
                let (view, line, hit) = (t.view, t.pending_line.take(), t.pending_hit.take());
                let kept = if let Some((old_pos, old, view)) = t.replaced_hist.take() {
                    t.restore_history_entry(old_pos, old, view);
                    true
                } else if let Some((old, view)) = t.replaced.take() {
                    t.pop_replaced_history();
                    t.path = old;
                    t.view = view;
                    t.reset_panes();
                    state.tabs.recall(i);
                    true
                } else {
                    false
                };
                let at = if kept {
                    state.tabs.open(&path, true, false, view).index
                } else {
                    i
                };
                let t = &mut state.tabs.tabs[at];
                (t.pending_line, t.pending_hit) = (line, hit);
                t.load_error = Some(error);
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
    jump_to_block(state, i);
    if let (Some(l), Some(doc)) = (
        state.tabs.tabs[i].pending_line.take(),
        state.docs.get(&path),
    ) {
        match state.tabs.tabs[i].pending_hit.take() {
            Some(hit) => mark_hit(state.tabs, i, &doc.text, doc.version, l, hit),
            None => {
                put_cursor_on_line(&mut state.tabs.tabs[i], &doc.text, l);
            }
        }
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

fn open_markdown<'a>(docs: &'a crate::docs::DocStore, path: &Path) -> Option<&'a crate::docs::Doc> {
    docs.get(path).filter(|d| d.kind == FileKind::Markdown)
}

pub(super) fn open_link(
    state: &mut CoreMut<'_>,
    note: &str,
    heading: Option<&str>,
    from: Option<PathBuf>,
    new_tab: bool,
) {
    let mut found: Option<(PathBuf, Option<u32>)> = None;
    let mut missing = None;
    let block = heading
        .and_then(|h| h.trim().strip_prefix('^'))
        .map(str::trim)
        .filter(|b| !b.is_empty());
    if note.trim().is_empty() {
        found = from.clone().map(|f| (f, None));
    }
    let live = found
        .as_ref()
        .is_some_and(|(p, _)| open_markdown(state.docs, p).is_some());
    if !note.trim().is_empty() || (found.is_some() && heading.is_some() && !live) {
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
                    files::open_external(state, &p);
                    return;
                }
                found = Some((p, None));
            }
        }
        if let (Some((path, line)), Some(h), None) = (found.as_mut(), heading, block) {
            if open_markdown(state.docs, path).is_some() {
            } else if let Some(meta) = g.by_path(path).and_then(|id| g.get(id)) {
                let titles: Vec<&str> = meta.headings.iter().map(|x| x.text.as_str()).collect();
                *line =
                    iron_sheets_md::model::heading_index(&titles, h).map(|i| meta.headings[i].line);
                if line.is_none() && names_a_heading(meta, h) {
                    missing = Some(fill(
                        tr("Heading \"{heading}\" not found in {name}"),
                        &[("heading", h.trim()), ("name", &meta.stem)],
                    ));
                }
            }
        }
    }
    if let (Some((path, line)), Some(h), None) = (found.as_mut(), heading, block)
        && let Some(doc) = open_markdown(state.docs, path)
    {
        let heads = iron_sheets_core::links::scan_markdown(&doc.text).headings;
        let titles: Vec<&str> = heads.iter().map(|x| x.text.as_str()).collect();
        *line = iron_sheets_md::model::heading_index(&titles, h).map(|i| heads[i].line);
        if line.is_none() && !h.trim().is_empty() {
            missing = Some(fill(
                tr("Heading \"{heading}\" not found in {name}"),
                &[
                    ("heading", h.trim()),
                    ("name", &super::untitled_title(path)),
                ],
            ));
        }
    }
    if let Some(text) = missing {
        state.status.info(text);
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
        Some((path, line)) => {
            let block = block.filter(|_| FileKind::from_path(&path) == FileKind::Markdown);
            if let Some(i) = open_path_ex(state, path, new_tab, line, false)
                && let Some(id) = block
            {
                state.tabs.tabs[i].pending_block = Some(id.to_string());
                jump_to_block(state, i);
            }
        }
        None => {
            let name = note.rsplit(['/', '\\']).next().unwrap_or(note).trim();
            if name.is_empty() {
                return;
            }
            let Some((folder, _)) = new_link_dir(state.workspace, saved(state, from.as_deref()))
            else {
                state.status.error_with(
                    tr("Add a folder to the workspace first"),
                    crate::tr_noop!("Add folder..."),
                    Command::AddRootDialog,
                );
                return;
            };
            let (stem, ext) = link_file(name);
            state.dialogs.confirm(
                tr("Create note"),
                fill(
                    tr("Note '{name}' does not exist. Create {file} in {folder}?"),
                    &[
                        ("name", name),
                        ("file", &format!("{stem}.{ext}")),
                        ("folder", &folder),
                    ],
                ),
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

fn jump_to_block(state: &mut CoreMut<'_>, i: usize) {
    let tab = &mut state.tabs.tabs[i];
    let Some(doc) = state.docs.get(&tab.path) else {
        return;
    };
    let Some(id) = tab.pending_block.take() else {
        return;
    };
    match iron_sheets_md::model::block_line(&doc.text, &id) {
        Some(l) => {
            tab.drop_restore();
            put_cursor_on_line(tab, &doc.text, l);
        }
        None => {
            let name = super::untitled_title(&tab.path);
            state.status.info(fill(
                tr("Block \"^{id}\" not found in {name}"),
                &[("id", &id), ("name", &name)],
            ));
        }
    }
}

fn names_a_heading(meta: &iron_sheets_core::index::NoteMeta, fragment: &str) -> bool {
    let f = fragment.trim();
    let page = meta.kind == FileKind::Typst
        && iron_sheets_core::links::parse_pdf_fragment(f)
            .page
            .is_some();
    matches!(meta.kind, FileKind::Markdown | FileKind::Typst)
        && meta.size <= iron_sheets_core::index::MAX_NOTE_BYTES
        && !f.is_empty()
        && !f.starts_with('^')
        && !page
}

fn link_file(name: &str) -> (&str, &str) {
    let p = Path::new(name);
    match (
        p.file_stem().and_then(|s| s.to_str()),
        p.extension().and_then(|e| e.to_str()),
    ) {
        (Some(stem), Some(ext))
            if matches!(
                iron_sheets_core::kind::FileKind::from_ext(ext),
                iron_sheets_core::kind::FileKind::Markdown
                    | iron_sheets_core::kind::FileKind::Typst
                    | iron_sheets_core::kind::FileKind::D2
            ) =>
        {
            (stem, ext)
        }
        _ => (name, "md"),
    }
}

fn saved<'a>(state: &CoreMut<'_>, from: Option<&'a Path>) -> Option<&'a Path> {
    from.filter(|p| !state.tabs.is_untitled(p))
}

pub fn new_link_dir(ws: &Workspace, from: Option<&Path>) -> Option<(String, PathBuf)> {
    let dir = from
        .map(parent_of)
        .filter(|d| d.is_dir())
        .or_else(|| ws.roots.first().cloned())?;
    let label = super::save::save_folders(ws, std::iter::once(dir.as_path()))
        .into_iter()
        .find(|(_, p)| *p == dir)
        .map_or_else(|| dir.display().to_string(), |(l, _)| l);
    Some((label, dir))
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
    let Some((_, dir)) = new_link_dir(state.workspace, saved(state, from)) else {
        state.status.error_with(
            tr("Add a folder to the workspace first"),
            crate::tr_noop!("Add folder..."),
            Command::AddRootDialog,
        );
        return;
    };
    if let Some((why, _)) = files::name_problem(&format!("{name}.md"), false) {
        state
            .status
            .error(fill(tr("Cannot create note: {error}"), &[("error", &why)]));
        return;
    }
    let (stem, ext) = link_file(name);
    match ops::create_note(&dir, stem, ext, "") {
        Ok(p) => {
            state.tree.invalidate(&dir);
            state.indexer.file_changed(p.clone());
            crate::change_history::record(
                state,
                crate::change_history::FileEvent::Created(p.clone()),
            );
            state.status.info(fill(
                tr("Created {path}"),
                &[("path", &p.display().to_string())],
            ));
            open_created(state, p, new_tab);
        }
        Err(e) => state.status.error(fill(
            tr("Cannot create note: {error}"),
            &[("error", &write_error_text(&e.to_string()))],
        )),
    }
}

pub(super) fn open_url(state: &mut CoreMut<'_>, url: &str) {
    let l = url.to_ascii_lowercase();
    if l.starts_with("http://") || l.starts_with("https://") || l.starts_with("mailto:") {
        let url = url.to_string();
        let copy = Command::CopyText(url.clone());
        view::in_background(
            state,
            tr("Cannot open URL: {error}"),
            Some(copy),
            move || crate::opener::launch(&url),
        );
    } else {
        state
            .status
            .error(tr("Only http, https and mailto links can be opened"));
    }
}

const INLINE_PAGES: bool = cfg!(any(windows, target_os = "linux"));

fn open_remote(url: &str, from: &Path, in_app: bool) -> Command {
    #[cfg(feature = "webview")]
    if in_app {
        return if INLINE_PAGES {
            Command::ShowRemote {
                url: url.to_string(),
                from: from.to_path_buf(),
            }
        } else {
            Command::OpenWeb {
                url: url.to_string(),
                new_tab: true,
            }
        };
    }
    let _ = (from, in_app);
    Command::OpenUrl(url.to_string())
}

fn is_http(state: &mut CoreMut<'_>, url: &str) -> bool {
    let l = url.trim_start().to_ascii_lowercase();
    let ok = l.starts_with("http://") || l.starts_with("https://");
    if !ok {
        state
            .status
            .error(tr("Only http and https content can be loaded"));
    }
    ok
}

fn shortened(url: &str) -> std::borrow::Cow<'_, str> {
    let n = url.chars().count();
    if n <= 200 {
        return url.into();
    }
    let head: String = url.chars().take(140).collect();
    let tail: String = url.chars().skip(n - 50).collect();
    format!("{head}\u{2026}{tail}").into()
}

fn ask_remote(
    state: &mut CoreMut<'_>,
    (url, from): (&str, &Path),
    message: &str,
    labels: [&str; 3],
    load: Command,
) {
    let host = shortened(iron_sheets_md::url_host(url));
    let title = tr("Load remote content?");
    let message = fill(message, &[("url", &shortened(url)), ("host", &host)]);
    if by_others(&state.dirs.shared_dir(), from) {
        state.dialogs.confirm(title, message, labels[0], vec![load]);
        return;
    }
    let dir = from.parent().unwrap_or(from).to_path_buf();
    state.dialogs.confirm_alt(
        title,
        message,
        labels[0],
        vec![load.clone()],
        labels[1],
        vec![Command::TrustRemote { dir, on: true }, load.clone()],
    );
    state
        .dialogs
        .also(labels[2], vec![Command::TrustRemoteWorkspace, load]);
}

pub(super) fn load_remote(state: &mut CoreMut<'_>, url: &str, from: &Path) {
    if !is_http(state, url) {
        return;
    }
    let in_app = cfg!(feature = "webview") && state.config.module_webview;
    let open = open_remote(url, from, in_app);
    if state.config.remote_trusted(state.dirs, from) {
        state.commands.push(open);
        return;
    }
    if in_app && INLINE_PAGES {
        let labels = [
            tr("Load"),
            tr("Trust this folder and load"),
            tr("Trust this workspace and load"),
        ];
        let message = tr("Load {url}? Nothing from {host} is loaded until you do.");
        ask_remote(state, (url, from), message, labels, open);
        return;
    }
    let (message, ok) = if in_app {
        (
            tr("Open {url}? Nothing from {host} is loaded until you do."),
            tr("Open"),
        )
    } else {
        (
            tr("Open {url} in the browser? Nothing from {host} is loaded until you do."),
            tr("Open in browser"),
        )
    };
    let labels = [
        ok,
        tr("Trust this folder and open"),
        tr("Trust this workspace and open"),
    ];
    ask_remote(state, (url, from), message, labels, open);
}

#[cfg(feature = "remote-images")]
pub(super) fn load_remote_image(state: &mut CoreMut<'_>, url: &str, from: &Path, consent: Consent) {
    if !is_http(state, url) {
        return;
    }
    if consent != Consent::Given && state.remote_images.get(url).is_some() {
        return;
    }
    if consent == Consent::Given || state.config.remote_trusted(state.dirs, from) {
        state
            .remote_images
            .load(url, &state.dirs.cache, state.waker);
        return;
    }
    if consent == Consent::Auto {
        return;
    }
    ask_remote(
        state,
        (url, from),
        tr("Load the image {url}? Nothing from {host} is loaded until you do."),
        [
            tr("Load"),
            tr("Trust this folder and load"),
            tr("Trust this workspace and load"),
        ],
        Command::LoadRemoteImage {
            url: url.to_string(),
            from: from.to_path_buf(),
            consent: Consent::Given,
        },
    );
}

pub(super) fn trust_remote_workspace(state: &mut CoreMut<'_>) {
    state.route_config(false);
    state.config.trust_remote = true;
    state.route_config(true);
    state.touch_config();
    state.status.info(tr(
        "Remote content in this workspace loads without asking (Settings > Preview)",
    ));
}

pub(super) fn trust_remote(state: &mut CoreMut<'_>, dir: &Path, on: bool) {
    let dir = lexical(&std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()));
    let shared = state.dirs.shared_dir();
    if on && by_others(&shared, &dir) {
        state.status.info(tr(
            "Notes shared by others always ask before they load remote content",
        ));
        return;
    }
    let name = dir.to_string_lossy().into_owned();
    let list = &mut state.config.trusted_folders;
    let had = list.len();
    if on {
        if iron_sheets_core::config::trusted_by(list, &dir).is_none() {
            list.push(name.clone());
        }
    } else {
        list.retain(|f| !iron_sheets_core::config::trusted_folder_matches(&name, f, cfg!(windows)));
    }
    if list.len() != had {
        state.touch_config();
    }
    let msg = if on {
        tr("Remote content in {folder} opens without asking (Settings > Preview)")
    } else if state.config.remote_trusted(state.dirs, &dir) {
        tr("{folder} is still trusted: \"Trust remote content\" or a parent folder trusts it")
    } else {
        tr("Remote content in {folder} asks again before it opens")
    };
    state.status.info(fill(msg, &[("folder", &name)]));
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
    if !crate::instances::may_open(state, &target) {
        return;
    }
    autosave_active(state);
    if target.as_os_str().is_empty() {
        if let Some((_, old, _)) = state.tabs.go_history(back) {
            release_doc(state, &old);
        }
        return;
    }
    let ready_ok = match state.docs.take_open(&target) {
        Some(Ok(_)) => true,
        Some(Err(_)) => {
            open_path(state, target, true, None);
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
