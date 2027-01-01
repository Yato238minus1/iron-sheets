use super::*;

#[derive(Debug, Clone)]
pub struct Source {
    path: PathBuf,
    tab: u64,
    version: u64,
    range: Range<usize>,
    text: String,
}

enum Done {
    #[cfg(feature = "calendar")]
    Template(Source, Result<String, String>),
    Extracted(Source, PathBuf, std::io::Result<PathBuf>),
}

#[derive(Default)]
pub struct NoteJobs(Arc<parking_lot::Mutex<Vec<Done>>>);

fn spawn(state: &mut CoreMut<'_>, work: impl FnOnce() -> Done + Send + 'static) {
    let (jobs, waker) = (state.note_jobs.0.clone(), state.waker.clone());
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-note".into())
        .spawn(move || {
            let done = work();
            jobs.lock().push(done);
            waker.wake();
        });
    if let Err(e) = spawned {
        state.status.error(e.to_string());
    }
}

fn source(state: &mut CoreMut<'_>) -> Option<Source> {
    let tab = state.tabs.active_tab()?;
    let doc = state.docs.get(&tab.path)?;
    if doc.read_only {
        state.status.error(tr("This note is read-only"));
        return None;
    }
    let n = doc.text.len();
    let fix = |b| crate::editor::floor_boundary(&doc.text, b);
    let range = tab
        .cursor
        .as_ref()
        .map_or(n..n, |r| fix(r.start)..fix(r.end));
    Some(Source {
        path: tab.path.clone(),
        tab: tab.id,
        version: doc.version,
        text: doc.text[range.clone()].to_string(),
        range,
    })
}

#[cfg(feature = "calendar")]
pub(super) fn pick_template(state: &mut CoreMut<'_>) {
    if source(state).is_none() {
        return;
    }
    let (root, _) = crate::calendar::daily_root(state.config, &state.workspace.roots);
    let Some(root) = root else {
        return state
            .status
            .error(tr("Add a folder to the workspace first"));
    };
    match crate::calendar::template_dir(state.config, root) {
        Ok(dir) => {
            let label = dir.strip_prefix(root).ok().filter(|p| *p != Path::new(""));
            let label = label.unwrap_or(&dir).display().to_string();
            state.palette.begin_templates(dir, label);
        }
        Err(e) => state.status.error(e),
    }
}

#[cfg(feature = "calendar")]
pub(super) fn insert_template(state: &mut CoreMut<'_>, template: PathBuf) {
    let Some(at) = source(state) else {
        return;
    };
    let note = at.path.clone();
    spawn(state, move || {
        let text = crate::calendar::read_template(&template).and_then(|t| {
            let t = iron_sheets_core::textio::decode_text_lf(t.into_bytes())
                .ok_or_else(|| tr("Template: not a text file").to_string())?;
            if t.is_empty() {
                return Err(tr("Template: the file is empty").to_string());
            }
            let today = crate::calendar::Ymd::today();
            Ok(crate::calendar::filled(&t, &note, today))
        });
        Done::Template(at, text)
    });
}

#[cfg(feature = "calendar")]
fn finish_template(state: &mut CoreMut<'_>, at: Source, text: Result<String, String>) {
    let text = match text {
        Ok(t) => t,
        Err(e) => return state.status.error(e),
    };
    let unchanged = state.tabs.active_tab().is_some_and(|t| {
        t.id == at.tab
            && t.cursor.as_ref().is_none_or(|c| *c == at.range)
            && state.docs.get(&t.path).is_some_and(|d| {
                d.version == at.version && d.text.get(at.range.clone()) == Some(&at.text)
            })
    });
    if !unchanged || !edit::replace(state, &at.path, at.range, text) {
        state.status.error(tr(
            "Template not inserted: the note changed or was closed meanwhile",
        ));
    }
}

pub(super) fn extract_prompt(state: &mut CoreMut<'_>) {
    if state.dialogs.current.is_some() {
        return;
    }
    let several = state
        .tabs
        .active_tab()
        .is_some_and(|t| t.sel.ranges().len() > 1);
    if several {
        return state
            .status
            .info(tr("Extract needs one selection, not several"));
    }
    let Some(source) = source(state) else {
        return;
    };
    if source.range.is_empty() {
        return state.status.info(tr("Select the text to extract first"));
    }
    let Some(dir) = state.default_note_dir() else {
        return state
            .status
            .error(tr("Add a folder to the workspace first"));
    };
    let want = Some(dir.clone());
    let action = PromptAction::Extract { dir, source };
    files::name_prompt(state, want, tr("Untitled"), action);
    state.dialogs.set_hint(tr("Untitled"), None);
}

pub fn link_name_problem(name: &str) -> Option<(String, Vec<Range<usize>>)> {
    if let Some(problem) = files::name_problem(name, false) {
        return Some(problem);
    }
    let stem = note_name(name);
    let mut at: Vec<Range<usize>> = stem
        .match_indices(['[', ']', '#', '^'])
        .map(|(i, c)| i..i + c.len())
        .collect();
    if at.is_empty() && FileKind::from_path(Path::new(stem)).is_note() {
        at.extend(stem.rfind('.').map(|i| i..stem.len()));
    }
    let bad: Vec<&str> = at.iter().map(|r| &stem[r.clone()]).collect();
    (!at.is_empty()).then(|| {
        let text = fill(
            tr("Not allowed in a name: {chars}"),
            &[("chars", &bad.join(" "))],
        );
        (text, at)
    })
}

fn note_name(typed: &str) -> &str {
    typed
        .rsplit_once('.')
        .filter(|(_, e)| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
        .map_or(typed, |(stem, _)| stem)
}

fn cannot_create(state: &mut CoreMut<'_>, dir: &Path, error: &str) {
    state.status.error_with(
        fill(tr("Cannot create note: {error}"), &[("error", error)]),
        crate::tr_noop!("Reveal in file manager"),
        Command::RevealInFileManager(dir.to_path_buf()),
    );
}

pub(super) fn extract(state: &mut CoreMut<'_>, dir: PathBuf, source: Source, name: &str) {
    if let Some((why, _)) = link_name_problem(name) {
        return cannot_create(state, &dir, &why);
    }
    let stem = note_name(name).to_string();
    spawn(state, move || {
        let made = ops::create_note(&dir, &stem, "md", &source.text).and_then(|p| {
            std::fs::OpenOptions::new()
                .write(true)
                .open(&p)?
                .sync_all()?;
            Ok(p)
        });
        Done::Extracted(source, dir.join(format!("{stem}.md")), made)
    });
}

fn finish_extract(
    state: &mut CoreMut<'_>,
    source: Source,
    wanted: PathBuf,
    made: std::io::Result<PathBuf>,
) {
    let dir = parent_of(&wanted);
    let path = match made {
        Ok(p) => p,
        Err(e) => return cannot_create(state, &dir, &write_error_text(&e.to_string())),
    };
    state.tree.invalidate(&dir);
    state.indexer.file_changed(path.clone());
    crate::change_history::record(
        state,
        crate::change_history::FileEvent::Created(path.clone()),
    );
    state.modules.on_save(&path);
    let link =
        crate::editor::wiki_model::dropped_link(&state.indexer.index().read(), &path, &source.path);
    let range = state
        .docs
        .get(&source.path)
        .filter(|_| state.tabs.tabs.iter().any(|t| t.id == source.tab))
        .and_then(|d| {
            let at = d.map_selections(source.version, &Selections::single(source.range.clone()))?;
            let at = at.primary_range();
            (d.text.get(at.clone()) == Some(source.text.as_str())).then_some(at)
        });
    let shown = path.display().to_string();
    let replaced = match (range, link) {
        (Some(range), Some(link)) => edit::replace(state, &source.path, range, link),
        _ => false,
    };
    if !replaced {
        return state.status.error(fill(
            tr("{path} was created, but the selection was not replaced: the note changed meanwhile"),
            &[("path", &shown)],
        ));
    }
    if path == wanted {
        state
            .status
            .info(fill(tr("Created {path}"), &[("path", &shown)]));
    } else {
        files::tell_name_taken(state, &wanted, &path);
    }
}

pub fn poll_note_jobs<U>(state: &mut AppState<U>) {
    let state = &mut state.core_mut();
    let done = std::mem::take(&mut *state.note_jobs.0.lock());
    for job in done {
        match job {
            #[cfg(feature = "calendar")]
            Done::Template(at, text) => finish_template(state, at, text),
            Done::Extracted(source, wanted, made) => finish_extract(state, source, wanted, made),
        }
    }
}
