use crate::command::Command;
use crate::i18n::{fill, tr, trn};
use crate::state::{AppState, CoreMut};
use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::ops;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub struct Done {
    dir: PathBuf,
    copied: Vec<PathBuf>,
    failed: Vec<(PathBuf, String)>,
}

pub struct CopyJobs {
    tx: Sender<Done>,
    rx: Receiver<Done>,
    pending: usize,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
}

impl Default for CopyJobs {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        CopyJobs {
            tx,
            rx,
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

fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

pub(super) fn copy_into(state: &mut CoreMut<'_>, dir: PathBuf, paths: Vec<PathBuf>) {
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
                copied: Vec::new(),
                failed: Vec::new(),
            };
            for p in paths {
                let mut tick = |n| {
                    done.fetch_add(n, Ordering::Relaxed);
                    if last.elapsed() > Duration::from_millis(100) {
                        last = Instant::now();
                        waker.wake();
                    }
                };
                match ops::copy_into(&p, &out.dir, &mut tick) {
                    Ok(to) => out.copied.push(to),
                    Err(e) => out.failed.push((p, e.to_string())),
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

pub fn poll_copies<U>(state: &mut AppState<U>) {
    poll_copies_inner(&mut state.core_mut());
}

fn poll_copies_inner(state: &mut CoreMut<'_>) {
    while let Ok(d) = state.copies.rx.try_recv() {
        let jobs = &mut *state.copies;
        jobs.pending = jobs.pending.saturating_sub(1);
        if jobs.pending == 0 {
            jobs.done.store(0, Ordering::Relaxed);
            jobs.total.store(0, Ordering::Relaxed);
        }
        state.tree.invalidate(&d.dir);
        for p in &d.copied {
            state.indexer.file_changed(p.clone());
            state.modules.on_save(p);
        }
        if let Some(last) = d.copied.last() {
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
                };
                state.notify(msg, Some((tr("Retry"), retry)), 10);
            }
        }
    }
}
