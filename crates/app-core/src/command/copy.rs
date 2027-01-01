use super::clash::Clash;
use super::{autosave_path_inner, save_path_inner, wait_for_saves};
use crate::command::Command;
use crate::dialogs::Dialog;
use crate::docs::Doc;
use crate::i18n::{fill, tr, trn};
use crate::sidebar::moves::waiting;
use crate::state::{AppState, CoreMut};
use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::config::ViewMode;
use iron_sheets_core::workspace::ClosedTab;
use iron_sheets_core::{FileKind, ops, typst_paths};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopyHow {
    Drop,
    Paste,
    Keep,
    Replace,
    Named(String),
}

pub struct Done {
    dir: PathBuf,
    how: CopyHow,
    copied: Vec<PathBuf>,
    replaced: Vec<PathBuf>,
    clashes: Vec<Clash>,
    failed: Vec<(PathBuf, String)>,
    left_out: Vec<PathBuf>,
    link_into: Option<(PathBuf, usize)>,
}

pub(crate) type ShutTab = (u64, usize, ViewMode, ClosedTab);

pub(super) type OpenError = (String, Option<Command>);

pub struct CopyJobs {
    pub(super) clashes: Vec<Clash>,
    pub(crate) trashed: Vec<PathBuf>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    pub(super) open_errors: (Sender<OpenError>, Receiver<OpenError>),
    pending: usize,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    relinking: usize,
    links_left: Arc<AtomicUsize>,
    pub(crate) index_behind: bool,
    pub(crate) index_wait: Option<Instant>,
    pub(super) leave: bool,
    pub(crate) failed: Option<String>,
    pub(crate) moving: usize,
    pub(crate) group: Option<crate::sidebar::moves::Running>,
    pub(crate) crossing: Option<String>,
    pub(crate) crossed: Option<crate::sidebar::moves::Crossed>,
    #[cfg(test)]
    pub(crate) other_drive: Option<PathBuf>,
    pub(crate) trash: Option<Sender<PathBuf>>,
    pub(crate) trashing: rustc_hash::FxHashMap<PathBuf, Vec<ShutTab>>,
}

impl Default for CopyJobs {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        CopyJobs {
            clashes: Vec::new(),
            trashed: Vec::new(),
            tx,
            rx,
            open_errors: unbounded(),
            pending: 0,
            done: Arc::default(),
            total: Arc::default(),
            relinking: 0,
            links_left: Arc::default(),
            index_behind: false,
            index_wait: None,
            leave: false,
            failed: None,
            moving: 0,
            group: None,
            crossing: None,
            crossed: None,
            #[cfg(test)]
            other_drive: None,
            trash: None,
            trashing: Default::default(),
        }
    }
}

impl CopyJobs {
    pub fn busy(&self) -> bool {
        self.pending > 0
    }

    pub(crate) fn relinking(&self) -> bool {
        self.relinking > 0
    }

    pub(crate) fn start_relink(&mut self, notes: usize) -> Arc<AtomicUsize> {
        self.relinking += 1;
        self.links_left.fetch_add(notes, Ordering::Relaxed);
        self.links_left.clone()
    }

    pub(crate) fn relinked(&mut self) {
        self.relinking = self.relinking.saturating_sub(1);
        if self.relinking == 0 {
            self.links_left.store(0, Ordering::Relaxed);
        }
    }

    pub fn progress_text(&self) -> Option<String> {
        if self.busy() {
            let total = self.total.load(Ordering::Relaxed).max(1);
            let pct = (self.done.load(Ordering::Relaxed).min(total) * 100 / total).to_string();
            return Some(fill(tr("Copying files… {percent}%"), &[("percent", &pct)]));
        }
        if self.crossing.is_some() {
            return self.crossing.clone();
        }
        let left = |text, n: usize| Some(fill(text, &[("n", &n.to_string())]));
        if let Some(group) = &self.group {
            return left(tr("Moving files… {n} left"), group.left());
        }
        if self.trashing.len() > 1 {
            return left(tr("Moving to the trash… {n} left"), self.trashing.len());
        }
        let left = self.links_left.load(Ordering::Relaxed);
        self.relinking().then(|| {
            trn(
                "Updating links… {n} note left",
                "Updating links… {n} notes left",
                left,
            )
        })
    }
}

pub(super) fn name_of(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

pub(super) fn copy_into(
    state: &mut CoreMut<'_>,
    dir: PathBuf,
    paths: Vec<PathBuf>,
    how: CopyHow,
    link_into: Option<(PathBuf, usize)>,
) {
    if paths.is_empty() || (link_into.is_none() && !flush(state, &dir, &paths, &how)) {
        return;
    }
    let jobs = &mut *state.copies;
    jobs.pending += 1;
    let (tx, done, total, waker) = (
        jobs.tx.clone(),
        jobs.done.clone(),
        jobs.total.clone(),
        state.waker.clone(),
    );
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-copy".into())
        .spawn(move || {
            total.fetch_add(
                paths.iter().map(|p| ops::copy_size(p)).sum(),
                Ordering::Relaxed,
            );
            waker.wake();
            let mut last = Instant::now();
            let mut out = Done {
                dir,
                how,
                copied: Vec::new(),
                replaced: Vec::new(),
                clashes: Vec::new(),
                failed: Vec::new(),
                left_out: Vec::new(),
                link_into,
            };
            if let Err(e) = std::fs::create_dir_all(&out.dir) {
                out.failed = paths.into_iter().map(|p| (p, e.to_string())).collect();
                let _ = tx.send(out);
                waker.wake();
                return;
            }
            ops::clear_leftovers(&out.dir);
            for p in paths {
                let mut tick = |n| {
                    done.fetch_add(n, Ordering::Relaxed);
                    if last.elapsed() > Duration::from_millis(100) {
                        last = Instant::now();
                        waker.wake();
                    }
                };
                let before = out.copied.len();
                if let Err(e) = copy_one(&p, &mut out, &mut tick) {
                    out.failed.push((p, e.to_string()));
                } else if out.copied.len() > before {
                    ops::links_left_out(&p, &mut out.left_out);
                }
            }
            let _ = tx.send(out);
            waker.wake();
        });
    if let Err(e) = spawned {
        state.copies.pending -= 1;
        state.status.error(fill(
            tr("Cannot copy: {error}"),
            &[("error", &e.to_string())],
        ));
    }
}

fn flush(state: &mut CoreMut<'_>, dir: &Path, paths: &[PathBuf], how: &CopyHow) -> bool {
    let again = Command::CopyInto {
        dir: dir.to_path_buf(),
        paths: paths.to_vec(),
        how: how.clone(),
    };
    if paths
        .iter()
        .any(|p| wait_for_saves(state, p, again.clone()))
    {
        return false;
    }
    let mut dirty = state.docs.dirty_paths();
    dirty.retain(|d| paths.iter().any(|p| d.starts_with(p)));
    dirty.iter().all(|d| autosave_path_inner(state, d))
}

pub(super) fn duplicate(state: &mut CoreMut<'_>, path: PathBuf) {
    let Some(dir) = path.parent().map(Path::to_path_buf) else {
        return;
    };
    if wait_for_saves(state, &path, Command::Duplicate(path.clone())) {
        return;
    }
    if state.docs.get(&path).is_some_and(Doc::is_dirty) && !save_path_inner(state, &path, false) {
        return;
    }
    copy_into(state, dir, vec![path], CopyHow::Keep, None);
}

fn copy_one(p: &Path, out: &mut Done, tick: &mut dyn FnMut(u64)) -> std::io::Result<()> {
    let name = match &out.how {
        CopyHow::Named(name) => name.clone(),
        _ => name_of(p),
    };
    let to = out.dir.join(&name);
    let there = ops::occupied(&to).filter(|t| !out.copied.contains(t));
    let itself = there.as_ref().is_some_and(|t| ops::same_file(p, t));
    match (&out.how, there) {
        (CopyHow::Drop, Some(_)) if itself => return Ok(()),
        (CopyHow::Drop | CopyHow::Paste | CopyHow::Named(_), Some(to)) if !itself => {
            out.clashes.push(Clash::new(p.to_path_buf(), to, None));
            return Ok(());
        }
        (CopyHow::Replace, Some(to)) if !itself => {
            ops::copy_over(p, &to, tick)?;
            out.replaced.push(to.clone());
            out.copied.push(to);
        }
        _ => out.copied.push(ops::copy_as(p, &out.dir, &name, tick)?),
    }
    Ok(())
}

pub fn poll_copies<U>(state: &mut AppState<U>) {
    poll_copies_inner(&mut state.core_mut());
}

const QUIT_WAIT: Duration = Duration::from_secs(1);

pub fn finish_jobs<U>(state: &mut AppState<U>) {
    jobs_finished(&mut state.core_mut());
}

fn working(state: &CoreMut<'_>) -> bool {
    let jobs = &*state.copies;
    let moving = jobs.relinking() || jobs.moving > 0 || *state.pending_trash > 0;
    !jobs.leave && (jobs.busy() || moving || state.journal.restoring > 0)
}

fn unfinished(state: &CoreMut<'_>) -> bool {
    working(state) || (!state.copies.leave && waiting(state.after_saves).is_some())
}

fn jobs_finished(state: &mut CoreMut<'_>) -> bool {
    let end = Instant::now() + QUIT_WAIT;
    while working(state) {
        while let Ok(d) = state.copies.rx.try_recv() {
            landed(state, d);
        }
        if state.after_saves.is_empty() {
            super::save::poll_saves_inner(state);
        }
        crate::sidebar::moves::poll_inner(state);
        super::files::poll_trash_inner(state);
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    !unfinished(state)
}

pub(super) fn wait_for_jobs(state: &mut CoreMut<'_>, go_on: Command) -> bool {
    state.copies.failed = None;
    let asked = state.dialogs.current.is_some();
    let done = jobs_finished(state);
    if !asked && state.dialogs.current.is_some() {
        return false;
    }
    if done {
        return !tell_failed(state, &go_on);
    }
    state.dialogs.confirm_safe(
        tr("Not finished yet"),
        waiting_text(state),
        tr("Quit anyway"),
        vec![Command::LeaveJobs, go_on],
    );
    false
}

fn waiting_text(state: &CoreMut<'_>) -> String {
    let progress = state.copies.progress_text();
    let other = match (state.journal.restoring, waiting(state.after_saves)) {
        (0, Some(p)) => fill(tr("{name} is not moved yet."), &[("name", &name_of(p))]),
        (0, None) => tr("A file is still being moved.").into(),
        _ => tr("Restoring from the trash…").into(),
    };
    format!(
        "{}\n{}",
        progress.unwrap_or(other),
        tr(
            "The window closes by itself when this is done. If you quit now, the rest is left undone: files are not copied, links keep the old name."
        )
    )
}

fn tell_failed(state: &mut CoreMut<'_>, go_on: &Command) -> bool {
    let Some(why) = state.copies.failed.take() else {
        return false;
    };
    let title = tr("Not finished yet");
    let go_on = vec![go_on.clone()];
    let message = tr("Not everything could be done.").into();
    state
        .dialogs
        .confirm_safe(title, message, tr("Quit anyway"), go_on);
    state.dialogs.set_details(why);
    true
}

pub(crate) fn asks_to_wait(dialog: Option<&Dialog>) -> Option<&Command> {
    match dialog {
        Some(Dialog::Confirm { on_ok, .. }) => match on_ok.as_slice() {
            [Command::LeaveJobs, go_on] => Some(go_on),
            _ => None,
        },
        _ => None,
    }
}

fn poll_quit(state: &mut CoreMut<'_>) {
    let idle = state.commands.is_empty() && state.after_saves.is_empty();
    if let Some(go_on) = asks_to_wait(state.dialogs.current.as_ref()).cloned() {
        if unfinished(state) || !idle {
            let text = waiting_text(state);
            if let Some(Dialog::Confirm { message, .. }) = &mut state.dialogs.current {
                *message = text;
            }
            return;
        }
        state.dialogs.current = None;
        if !tell_failed(state, &go_on) {
            state.commands.push(go_on);
        }
        state.waker.wake();
    } else if idle && state.dialogs.current.is_none() && !state.dialogs.picking && !*state.quit_ok {
        state.copies.leave = false;
    }
}

fn poll_copies_inner(state: &mut CoreMut<'_>) {
    while let Ok(d) = state.copies.rx.try_recv() {
        landed(state, d);
    }
    poll_quit(state);
    super::clash::poll(state);
}

fn landed(state: &mut CoreMut<'_>, d: Done) {
    let jobs = &mut *state.copies;
    jobs.pending = jobs.pending.saturating_sub(1);
    if jobs.pending == 0 {
        jobs.done.store(0, Ordering::Relaxed);
        jobs.total.store(0, Ordering::Relaxed);
    }
    state.copies.clashes.extend(d.clashes);
    if d.copied.is_empty() && d.failed.is_empty() {
        return;
    }
    state.tree.invalidate(&d.dir);
    for p in d.replaced {
        let event = crate::change_history::FileEvent::Trashed(p.clone());
        crate::change_history::record(state, event);
        state.docs.reload_async(&p, state.waker.clone());
    }
    for p in &d.copied {
        state.indexer.file_changed(p.clone());
        state.modules.on_save(p);
    }
    if let Some((doc, at)) = &d.link_into {
        let links: Vec<String> = d
            .copied
            .iter()
            .map(|p| link_to(p, doc, &state.workspace.roots))
            .collect();
        insert_links(state, doc, *at, &links);
    } else if let Some(last) = d.copied.last() {
        state.tree.reveal(last);
        *state.reveal_request = Some(last.clone());
    }
    let folder = name_of(&d.dir);
    match d.failed.first() {
        None => {
            let mut text = fill(
                &trn(
                    "Copied {n} item into {folder}",
                    "Copied {n} items into {folder}",
                    d.copied.len(),
                ),
                &[("folder", &folder)],
            );
            if let Some(link) = d.left_out.first() {
                let left_out = trn(
                    "{n} link to another place was left out: {name}",
                    "{n} links to other places were left out: {name}, …",
                    d.left_out.len(),
                );
                text = format!("{text}. {}", fill(&left_out, &[("name", &name_of(link))]));
            }
            state.status.info(text);
        }
        Some((p, e)) => {
            let msg = fill(
                tr("Cannot copy {name} into {folder}: {error}"),
                &[("name", &name_of(p)), ("folder", &folder), ("error", e)],
            );
            state.copies.failed = Some(msg.clone());
            state.status.error(msg.clone());
            let retry = Command::CopyInto {
                dir: d.dir.clone(),
                paths: d.failed.iter().map(|(p, _)| p.clone()).collect(),
                how: d.how.clone(),
            };
            state.notify(msg, Some((tr("Retry"), retry)), 10);
        }
    }
}

fn is_embed(p: &Path) -> bool {
    matches!(
        FileKind::from_path(p),
        FileKind::Image | FileKind::Svg | FileKind::D2 | FileKind::Excalidraw
    )
}

fn link_to(p: &Path, doc: &Path, roots: &[PathBuf]) -> String {
    if FileKind::from_path(doc) == FileKind::Typst {
        return typst_paths::reference(p, doc, roots);
    }
    format!("{}[[{}]]", if is_embed(p) { "!" } else { "" }, name_of(p))
}

fn original_link(p: &Path, doc: &Path) -> String {
    if FileKind::from_path(doc) == FileKind::Typst {
        return typst_paths::original(p);
    }
    let url = p.display().to_string().replace('\\', "/");
    format!(
        "{}[{}](<{url}>)",
        if is_embed(p) { "!" } else { "" },
        name_of(p)
    )
}

fn insert_links(state: &mut CoreMut<'_>, doc: &Path, at: usize, links: &[String]) {
    if links.is_empty() {
        return;
    }
    let Some(d) = state.docs.get_mut(doc).filter(|d| !d.read_only) else {
        return state
            .status
            .error(tr("The note is gone or read-only: link not inserted"));
    };
    let at = crate::editor::floor_boundary(&d.text, at.min(d.text.len()));
    let mut text = links.join(" ");
    if d.kind == FileKind::Typst {
        text = typst_paths::placed(&d.text, at..at, &text, links.len());
    }
    let end = at + text.len();
    if d.apply_edit(at..at, &text) {
        if let Some(t) = state.tabs.tabs.iter_mut().find(|t| t.path == doc) {
            t.pending_cursor = Some(end..end);
        }
    } else {
        state.status.error(tr("The link could not be inserted"));
    }
}

pub(super) fn drop_folders(state: &mut CoreMut<'_>, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    let add: Vec<Command> = paths.iter().cloned().map(Command::AddRoot).collect();
    if !state.config.confirm_drop_folder {
        state.commands.extend(add);
        return;
    }
    let names: Vec<String> = paths.iter().map(|p| name_of(p)).collect();
    let msg = fill(
        &trn(
            "Add the folder {names} to the workspace?",
            "Add the folders {names} to the workspace?",
            paths.len(),
        ),
        &[("names", &names.join(", "))],
    );
    state.dialogs.confirm_dont_ask(
        tr("Add to workspace"),
        msg,
        tr("Add"),
        add,
        vec![Command::SetConfirmDropFolder(false)],
    );
}

pub(super) fn drop_external(
    state: &mut CoreMut<'_>,
    doc: PathBuf,
    at: usize,
    paths: Vec<PathBuf>,
    copy: Option<bool>,
) {
    use iron_sheets_core::config::DropExternal;
    let (dirs, files): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| p.is_dir());
    drop_folders(state, dirs);
    if files.is_empty() {
        return;
    }
    let copy = copy.or(match state.config.drop_external {
        DropExternal::Ask => None,
        DropExternal::Copy => Some(true),
        DropExternal::Link => Some(false),
    });
    match copy {
        Some(true) => {
            let (dir, warn) = attachment_dir(state.config, &doc, &state.workspace.roots);
            if let Some(w) = warn {
                state.status.info(w);
            }
            copy_into(state, dir, files, CopyHow::Keep, Some((doc, at)));
        }
        Some(false) => {
            let links: Vec<String> = files.iter().map(|p| original_link(p, &doc)).collect();
            insert_links(state, &doc, at, &links);
        }
        None => {
            if state.dialogs.current.is_some() {
                return;
            }
            let (dir, _) = attachment_dir(state.config, &doc, &state.workspace.roots);
            let names: Vec<String> = files.iter().map(|p| name_of(p)).collect();
            let msg = fill(
                &trn(
                    "Copy {names} into {folder} and link it, or link the original file?",
                    "Copy {names} into {folder} and link them, or link the original files?",
                    files.len(),
                ),
                &[("names", &names.join(", ")), ("folder", &name_of(&dir))],
            );
            let cmd = |copy| Command::DropExternal {
                doc: doc.clone(),
                at,
                paths: files.clone(),
                copy: Some(copy),
            };
            state.dialogs.confirm_choice(
                tr("Add to workspace"),
                msg,
                (tr("Copy into workspace"), vec![cmd(true)]),
                (tr("Link the original"), vec![cmd(false)]),
                (
                    vec![Command::SetDropExternal(DropExternal::Copy)],
                    vec![Command::SetDropExternal(DropExternal::Link)],
                ),
            );
        }
    }
}

pub fn attachment_dir(
    cfg: &iron_sheets_core::config::AppConfig,
    note: &Path,
    roots: &[PathBuf],
) -> (PathBuf, Option<&'static str>) {
    use iron_sheets_core::config::AttachmentMode;
    use std::path::Component;
    let base = note.parent().unwrap_or_else(|| Path::new(""));
    let default = base.join("assets");
    match cfg.attachment_mode {
        AttachmentMode::Same => (base.to_path_buf(), None),
        AttachmentMode::Root => (
            roots
                .iter()
                .find(|r| note.starts_with(r))
                .cloned()
                .unwrap_or_else(|| base.to_path_buf()),
            None,
        ),
        AttachmentMode::Folder => {
            let f = crate::settings_model::expand_home(cfg.attachment_folder.trim());
            if f.is_absolute() {
                (f, None)
            } else {
                (
                    default,
                    Some(tr(
                        "The attachment folder must be an absolute path; using assets",
                    )),
                )
            }
        }
        AttachmentMode::Subfolder => {
            let sub = cfg.attachment_subfolder.trim();
            let p = Path::new(sub);
            if sub.is_empty() {
                (default, None)
            } else if p.components().all(|c| matches!(c, Component::Normal(_))) {
                (base.join(p), None)
            } else {
                (
                    default,
                    Some(tr("Invalid attachment subfolder name; using assets")),
                )
            }
        }
    }
}
