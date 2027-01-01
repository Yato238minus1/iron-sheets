use crate::preview::markdown::{
    D2Exported as Exported, D2Format as Format, D2Request, export_d2, note_files,
};
use crate::state::AppState;
use d2_rs_core::CancellationToken;
use iron_sheets_app_core::child;
use iron_sheets_app_core::d2::{self, source_at};
use iron_sheets_app_core::i18n::{fill, tr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const EXIT: Duration = Duration::from_secs(2);
const MAX_NAMED: usize = 3;

#[derive(Default)]
pub struct D2Export {
    form: Option<Form>,
    last: Format,
    running: Option<Running>,
    asked: bool,
}

struct Form {
    note: PathBuf,
    source: String,
    ffmpeg: Option<PathBuf>,
}

struct Running {
    done: Receiver<Option<Result<Exported, String>>>,
    cancel: CancellationToken,
    picked: Arc<AtomicBool>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl D2Export {
    pub fn running(&self) -> bool {
        self.running.is_some()
    }

    pub fn finish(&mut self) {
        if let Some(r) = self.running.take() {
            r.cancel.cancel();
            if r.picked.load(Ordering::Relaxed) {
                let _ = r.done.recv_timeout(EXIT);
            }
        }
    }
}

pub fn handles(state: &AppState) -> bool {
    state.config.render_d2
        && state.tabs.active_path().is_some_and(|p| {
            iron_sheets_core::FileKind::from_path(p) == iron_sheets_core::FileKind::D2
        })
}

pub fn open(state: &mut AppState) {
    if state.ui.d2_export.running.is_some() {
        state.ui.d2_export.asked = true;
        return;
    }
    let source = state.tabs.active_tab().and_then(|t| {
        let doc = state.docs.get(&t.path)?;
        let caret = t.cursor.clone().unwrap_or_default().start;
        let source = source_at(&doc.text, doc.kind, caret)?;
        Some((t.path.clone(), source.text))
    });
    let Some((note, source)) = source else {
        state.status.info(tr("No D2 diagram at the caret"));
        return;
    };
    state.ui.d2_export.form = Some(Form {
        note,
        source,
        ffmpeg: child::find("ffmpeg"),
    });
}

fn label(f: Format) -> &'static str {
    match f {
        Format::Svg => "SVG",
        Format::Png => "PNG",
        Format::Gif => "GIF",
        Format::Pdf => "PDF",
        Format::Pptx => "PowerPoint",
        Format::Text => tr("Plain text"),
        Format::Mp4 => "MP4",
        Format::Webm => "WebM",
    }
}

fn hint(f: Format) -> &'static str {
    match f {
        Format::Svg => tr("Moves when the diagram sets animate-interval; else one file per board"),
        Format::Png | Format::Text => tr("One file per board"),
        Format::Gif | Format::Mp4 | Format::Webm => tr("Plays all boards and moving edges"),
        Format::Pdf | Format::Pptx => tr("One page per board, with links"),
    }
}

pub fn show(ctx: &egui::Context, state: &mut AppState) {
    poll(state);
    let me = &mut state.ui.d2_export;
    if let Some(r) = me.running.as_ref().filter(|_| me.asked) {
        me.asked = still_asked(ctx, r);
        return;
    }
    let Some(form) = &me.form else {
        return;
    };
    if me.last.is_video() && form.ffmpeg.is_none() {
        me.last = Format::default();
    }
    let (mut go, mut close) = (false, false);
    let resp = egui::Modal::new(egui::Id::NULL.with("iron_sheets_d2_export")).show(ctx, |ui| {
        ui.heading(tr("Export D2 diagram"));
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for f in Format::ALL {
                if !f.is_video() || form.ffmpeg.is_some() {
                    ui.radio_value(&mut me.last, f, label(f));
                }
            }
        });
        ui.add_space(4.0);
        ui.weak(hint(me.last));
        if form.ffmpeg.is_none() {
            ui.weak(tr("MP4 and WebM need ffmpeg, which was not found"));
        }
        ui.separator();
        ui.horizontal(|ui| {
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            go = ui.button(tr("Export...")).clicked() || enter;
            close = ui.button(tr("Cancel")).clicked();
        });
    });
    if close || resp.should_close() {
        me.form = None;
    } else if go {
        start(state);
    }
}

fn still_asked(ctx: &egui::Context, running: &Running) -> bool {
    let (mut stop, mut close) = (false, false);
    let id = egui::Id::NULL.with("iron_sheets_d2_export_stop");
    let resp = egui::Modal::new(id).show(ctx, |ui| {
        ui.label(tr("A diagram is still being exported"));
        ui.horizontal(|ui| {
            stop = ui.button(tr("Stop the export")).clicked();
            close = ui.button(tr("Close")).clicked();
        });
    });
    if stop {
        running.cancel.cancel();
    }
    !(stop || close || resp.should_close())
}

fn free(note: &Path, ext: &str) -> PathBuf {
    let dir = note.parent().unwrap_or(Path::new(""));
    let stem = note.file_stem().unwrap_or_default().to_string_lossy();
    iron_sheets_core::textio::unique_path(dir, &stem, ext)
}

fn pick(dialog: rfd::FileDialog, note: &Path, ext: &str) -> Option<PathBuf> {
    let fallback = free(note, ext);
    if !iron_sheets_app_core::opener::allowed() {
        return Some(fallback);
    }
    let started = Instant::now();
    let mut d = dialog
        .set_title(tr("Export"))
        .set_file_name(fallback.file_name().unwrap_or_default().to_string_lossy())
        .add_filter(ext.to_uppercase(), &[ext]);
    if let Some(dir) = note.parent() {
        d = d.set_directory(dir);
    }
    match d.save_file() {
        Some(p) if p.extension().is_none() => Some(free(&p, ext)),
        None if started.elapsed().as_millis() < 150 => Some(fallback),
        p => p,
    }
}

fn with_missing(note: Option<String>, missing: Vec<String>, format: Format) -> Option<String> {
    if missing.is_empty() || format == Format::Text {
        return note;
    }
    let mut names = missing[..missing.len().min(MAX_NAMED)].join(", ");
    if missing.len() > MAX_NAMED {
        names += ", ...";
    }
    let text = tr("Not in the file, because they are not loaded: {names}");
    let missing = fill(text, &[("names", &names)]);
    Some(
        note.into_iter()
            .chain([missing])
            .collect::<Vec<_>>()
            .join(". "),
    )
}

fn start(state: &mut AppState) {
    let Some(form) = state.ui.d2_export.form.take() else {
        return;
    };
    let format = state.ui.d2_export.last;
    let loaded = state.ui.md_preview.images_mut().web_pictures(&form.note);
    let files = note_files(&form.note, &state.indexer.index(), loaded);
    let cancel = CancellationToken::default();
    let defaults = iron_sheets_app_core::d2::own::Defaults::of(&state.config);
    let (tx, done) = channel();
    let (waker, stop) = (state.waker.clone(), cancel.clone());
    let picked = Arc::new(AtomicBool::new(false));
    let chosen = picked.clone();
    let dialog = crate::dialogs::file_dialog();
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-d2-export".into())
        .stack_size(d2::STACK)
        .spawn(move || {
            let out = pick(dialog, &form.note, format.extension());
            chosen.store(true, Ordering::Relaxed);
            let result = out.map(|out| {
                let made = export_d2(&D2Request {
                    source: form.source,
                    files: files.clone(),
                    format,
                    defaults,
                    out,
                    ffmpeg: form.ffmpeg,
                    cancel: stop,
                });
                made.map(|made| Exported {
                    note: with_missing(made.note, files.missing(), format),
                    ..made
                })
            });
            let _ = tx.send(result);
            waker.wake();
        });
    match spawned {
        Ok(_) => {
            state.ui.d2_export.running = Some(Running {
                done,
                cancel,
                picked,
            });
            state.status.info(tr("Exporting the diagram..."));
        }
        Err(e) => failed(state, &e.to_string()),
    }
}

fn failed(state: &mut AppState, error: &str) {
    let text = fill(tr("Export failed: {error}"), &[("error", error)]);
    state.status.error(text);
}

fn poll(state: &mut AppState) {
    use std::sync::mpsc::TryRecvError;
    let me = &mut state.ui.d2_export;
    let Some(r) = &me.running else {
        return;
    };
    let result = match r.done.try_recv() {
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => Some(Err(tr("the export stopped").to_string())),
        Ok(r) => r,
    };
    let stopped = r.cancel.error().is_some();
    (me.running, me.asked) = (None, false);
    match result.filter(|r| r.is_ok() || !stopped) {
        None => state.status.info(tr("Export cancelled")),
        Some(Err(e)) => failed(state, e.lines().next().unwrap_or_default()),
        Some(Ok(Exported { files, note })) => {
            let path = files.first().map(|p| p.display().to_string());
            let path = path.unwrap_or_default();
            let text = match files.len() {
                0 | 1 => fill(tr("Exported: {path}"), &[("path", &path)]),
                n => fill(
                    tr("Exported {n} files: {path} and next to it"),
                    &[("n", &n.to_string()), ("path", &path)],
                ),
            };
            let parts: Vec<String> = [text].into_iter().chain(note).collect();
            state.status.info(parts.join(". "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quitting_waits_for_an_export_but_not_for_its_save_dialog() {
        for (picked, waits) in [(false, false), (true, true)] {
            let (_open, done) = channel();
            let mut export = D2Export {
                running: Some(Running {
                    done,
                    cancel: CancellationToken::default(),
                    picked: Arc::new(AtomicBool::new(picked)),
                }),
                ..Default::default()
            };
            let start = Instant::now();
            export.finish();
            assert_eq!(start.elapsed() >= EXIT, waits);
        }
    }

    #[test]
    fn a_name_without_an_extension_never_replaces_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let logo = dir.path().join("logo");
        assert_eq!(free(&logo, "svg"), dir.path().join("logo.svg"));
        std::fs::write(dir.path().join("logo.svg"), "old").unwrap();
        assert_eq!(free(&logo, "svg"), dir.path().join("logo 1.svg"));
    }
}
