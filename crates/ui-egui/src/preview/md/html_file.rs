use super::{DEBOUNCE, MarkdownPreview, loading_skeleton};
use crate::command::Command;
use crate::state::AppState;
use crossbeam_channel::{Receiver, TryRecvError};
use iron_sheets_app_core::i18n::{fill, tr};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_BYTES: usize = 8 << 20;

#[derive(Default)]
pub(crate) struct Conv {
    md: Option<(u64, Arc<str>)>,
    job: Option<(u64, Receiver<String>)>,
    failed: Option<u64>,
    edited: Option<(u64, Instant)>,
}

impl Conv {
    fn poll(&mut self) {
        let Some((v, rx)) = &self.job else { return };
        match rx.try_recv() {
            Ok(md) => {
                self.md = Some((*v, md.into()));
                self.job = None;
            }
            Err(TryRecvError::Disconnected) => {
                self.failed = Some(*v);
                self.job = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    fn due(&mut self, version: u64, now: Instant) -> Option<Duration> {
        if self.job.is_some()
            || self.failed == Some(version)
            || self.md.as_ref().is_some_and(|m| m.0 == version)
        {
            return None;
        }
        if self.md.is_none() {
            return Some(Duration::ZERO);
        }
        let since = match self.edited {
            Some((v, t)) if v == version => t,
            _ => {
                self.edited = Some((version, now));
                now
            }
        };
        Some(DEBOUNCE.saturating_sub(now.saturating_duration_since(since)))
    }

    fn start(&mut self, ctx: &egui::Context, text: String, version: u64) {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-html".into())
            .spawn(move || {
                let _ = tx.send(iron_sheets_md::html_file_to_markdown(&text));
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => self.job = Some((version, rx)),
            Err(_) => self.failed = Some(version),
        }
    }
}

impl MarkdownPreview {
    pub fn show_html(&mut self, ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) {
        let Some(tab) = state.tabs.tabs.get(tab_index) else {
            return;
        };
        let (path, tab_id) = (tab.path.clone(), tab.id);
        self.html.retain(|p, _| state.docs.get(p).is_some());
        let Some(doc) = state.docs.get(&path) else {
            loading_skeleton(ui, state.config.animations_on(state.system_animations));
            return;
        };
        let big = (doc.text.len() > MAX_BYTES).then_some(doc.text.len() >> 20);
        let c = self.html.entry(path.clone()).or_default();
        c.poll();
        match c.due(doc.version, Instant::now()).filter(|_| big.is_none()) {
            Some(Duration::ZERO) => c.start(ui.ctx(), doc.text.clone(), doc.version),
            Some(wait) => ui.ctx().request_repaint_after(wait),
            None => {}
        }
        let failed = c.failed == Some(doc.version);
        let md = c.md.clone();
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(tr("Open in browser")).clicked() {
                state.commands.push(Command::OpenExternal(path.clone()));
            }
            ui.weak(tr(
                "Simplified preview: no scripts, styles or remote content",
            ));
        });
        if let Some(mb) = big {
            ui.label(fill(
                tr("Too large for the simplified preview ({size} MB); open it in the browser"),
                &[("size", &mb.to_string())],
            ));
            return;
        }
        if failed {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr("The preview could not be built; Source view shows the file"),
            );
        }
        match md {
            None if failed => {}
            None => loading_skeleton(ui, state.config.animations_on(state.system_animations)),
            Some((_, md)) if md.trim().is_empty() => {
                ui.label(tr("No text in this page; Source view shows the file"));
            }
            Some((v, md)) => {
                let mut scroll = std::mem::take(&mut state.tabs.tabs[tab_index].preview_scroll);
                self.show_doc(
                    ui,
                    state,
                    &path,
                    tab_id,
                    Some((&md, v)),
                    &mut scroll,
                    false,
                    None,
                );
                if let Some(t) = state.tabs.tabs.get_mut(tab_index) {
                    t.preview_scroll = scroll;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_dead_worker_fails_that_version_once_and_typing_waits_for_a_pause() {
        let mut c = Conv::default();
        let t0 = Instant::now();
        assert_eq!(
            c.due(1, t0),
            Some(Duration::ZERO),
            "the first render starts at once"
        );
        let (tx, rx) = crossbeam_channel::bounded::<String>(1);
        c.job = Some((1, rx));
        drop(tx);
        c.poll();
        assert_eq!(c.failed, Some(1));
        assert_eq!(c.due(1, t0), None, "no restart every frame");
        c.md = Some((1, Arc::from("# old")));
        assert_eq!(c.due(2, t0), Some(DEBOUNCE), "an edit waits");
        assert_eq!(c.due(2, t0 + DEBOUNCE / 2), Some(DEBOUNCE / 2));
        assert_eq!(c.due(2, t0 + DEBOUNCE), Some(Duration::ZERO));
        assert_eq!(
            c.due(3, t0 + DEBOUNCE),
            Some(DEBOUNCE),
            "a newer edit waits again"
        );
    }
}
