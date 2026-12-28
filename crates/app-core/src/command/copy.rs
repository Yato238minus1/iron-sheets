use super::clash::Clash;
use crate::command::Command;
use crate::i18n::{fill, tr, trn};
use crate::state::{AppState, CoreMut};
use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::ops;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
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
    link_into: Option<(PathBuf, usize)>,
}

pub(super) type OpenError = (String, Option<Command>);

pub struct CopyJobs {
    pub(super) clashes: Vec<Clash>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    pub(super) open_errors: (Sender<OpenError>, Receiver<OpenError>),
    pending: usize,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
}

impl Default for CopyJobs {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        CopyJobs {
            clashes: Vec::new(),
            tx,
            rx,
            open_errors: unbounded(),
            pending: 0,
            done: Arc::default(),
            total: Arc::default(),
        }
    }
}

impl CopyJobs {
    pub fn busy(&self) -> bool {
        self.pending > 0
    }

    pub fn progress_text(&self) -> Option<String> {
        if !self.busy() {
            return None;
        }
        let total = self.total.load(Ordering::Relaxed).max(1);
        let pct = (self.done.load(Ordering::Relaxed).min(total) * 100 / total).to_string();
        Some(fill(tr("Copying files… {percent}%"), &[("percent", &pct)]))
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
    if paths.is_empty() {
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
                if let Err(e) = copy_one(&p, &mut out, &mut tick) {
                    out.failed.push((p, e.to_string()));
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

const QUIT_WAIT: Duration = Duration::from_secs(10);

pub(super) fn finish_copies(state: &mut CoreMut<'_>) {
    let end = Instant::now() + QUIT_WAIT;
    while state.copies.busy()
        && let Ok(d) = state.copies.rx.recv_deadline(end)
    {
        landed(state, d);
    }
}

fn poll_copies_inner(state: &mut CoreMut<'_>) {
    while let Ok(d) = state.copies.rx.try_recv() {
        landed(state, d);
    }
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
        let links: Vec<String> = d.copied.iter().map(|p| wiki_link(p)).collect();
        insert_links(state, doc, *at, &links.join(" "));
    } else if let Some(last) = d.copied.last() {
        state.tree.reveal(last);
        *state.reveal_request = Some(last.clone());
    }
    let folder = name_of(&d.dir);
    match d.failed.first() {
        None => state.status.info(fill(
            &trn(
                "Copied {n} item into {folder}",
                "Copied {n} items into {folder}",
                d.copied.len(),
            ),
            &[("folder", &folder)],
        )),
        Some((p, e)) => {
            let msg = fill(
                tr("Cannot copy {name} into {folder}: {error}"),
                &[("name", &name_of(p)), ("folder", &folder), ("error", e)],
            );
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
        iron_sheets_core::FileKind::from_path(p),
        iron_sheets_core::FileKind::Image
            | iron_sheets_core::FileKind::Svg
            | iron_sheets_core::FileKind::Excalidraw
    )
}

fn wiki_link(p: &Path) -> String {
    format!("{}[[{}]]", if is_embed(p) { "!" } else { "" }, name_of(p))
}

fn original_link(p: &Path) -> String {
    let url = p.display().to_string().replace('\\', "/");
    format!(
        "{}[{}](<{url}>)",
        if is_embed(p) { "!" } else { "" },
        name_of(p)
    )
}

fn insert_links(state: &mut CoreMut<'_>, doc: &Path, at: usize, text: &str) {
    if text.is_empty() {
        return;
    }
    let Some(d) = state.docs.get_mut(doc).filter(|d| !d.read_only) else {
        return state
            .status
            .error(tr("The note is gone or read-only: link not inserted"));
    };
    let at = crate::editor::floor_boundary(&d.text, at.min(d.text.len()));
    let end = at + text.len();
    if d.apply_edit(at..at, text) {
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
            let links: Vec<String> = files.iter().map(|p| original_link(p)).collect();
            insert_links(state, &doc, at, &links.join(" "));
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
