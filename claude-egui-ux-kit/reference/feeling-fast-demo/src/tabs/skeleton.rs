//! Report section 3.1 - Skeleton UI, with the spinner/blank comparison.

use eframe::egui;

use crate::demo_data::generate_feed;
use crate::net::{Net, Tag};
use crate::skel;
use crate::theme;
use crate::toasts::{Kind, Toasts};

#[derive(PartialEq, Clone, Copy, Default)]
pub enum Mode {
    #[default]
    Skeleton,
    Spinner,
    Blank,
}

#[derive(Default)]
pub struct SkeletonTab {
    pub mode: Mode,
    /// Some((request id, started_at)) while a feed fetch is in flight.
    pub pending: Option<(u64, f64)>,
    pub feed: Option<Vec<crate::demo_data::Post>>,
    arrived_at: Option<f64>,
    last_wait_ms: Option<f32>,
    loads: u32,
}

impl SkeletonTab {
    pub fn on_complete(&mut self, id: u64, ok: bool, now: f64, toasts: &mut Toasts) {
        if let Some((pid, started)) = self.pending {
            if pid == id {
                self.pending = None;
                self.last_wait_ms = Some(((now - started) * 1000.0) as f32);
                if ok {
                    self.feed = Some(generate_feed(0xC0_FFEE, self.loads as usize));
                    self.arrived_at = Some(now);
                    toasts.push(now, Kind::Success, "Feed loaded - content fades in over 200 ms");
                } else {
                    self.feed = None;
                    toasts.push(now, Kind::Error, "Feed failed - tap Load feed to retry");
                }
            }
        }
    }
}

pub fn draw(
    ui: &mut egui::Ui,
    me: &mut SkeletonTab,
    net: &mut Net,
    _toasts: &mut Toasts,
    now: f64,
) {
    skel::section(
        ui,
        "3.1 Skeleton UI",
        "Same rules as the report: mirror the final layout, reveal after ~300 ms, calm \
         shimmer, cross-fade on arrival. Compare the three loading treatments below - \
         they differ only in what is painted while the request runs.",
    );

    ui.horizontal(|ui| {
        ui.label("treatment:");
        ui.selectable_value(&mut me.mode, Mode::Skeleton, "skeleton (3.1)");
        ui.selectable_value(&mut me.mode, Mode::Spinner, "spinner");
        ui.selectable_value(&mut me.mode, Mode::Blank, "blank");
    });

    ui.horizontal(|ui| {
        let loading = me.pending.is_some();
        if ui.add_enabled(!loading, egui::Button::new("Load feed")).clicked() {
            let id = net.spawn(now, Tag::FeedLoad);
            me.pending = Some((id, now));
            me.loads += 1;
            me.arrived_at = None;
        }
        if loading {
            theme::badge(ui, "IN FLIGHT", theme::ICON);
        }
        if let Some(ms) = me.last_wait_ms {
            ui.label(
                egui::RichText::new(format!("last load: {:.0} ms", ms))
                    .small()
                    .color(theme::MUTED),
            );
        }
    });

    ui.add_space(8.0);

    if let Some((_, started)) = me.pending {
        let waited = now - started;
        match me.mode {
            Mode::Skeleton => {
                if waited > 0.3 {
                    for _ in 0..4 {
                        skel::skel_post_row(ui, now);
                    }
                    skel::hint(
                        ui,
                        "skeleton visible (wait > 300 ms rule); geometry mirrors the rows \
                         below, so nothing jumps on arrival",
                    );
                } else {
                    skel::hint(
                        ui,
                        &format!(
                            "waiting {:.0} ms before showing any indicator (the 300 ms rule)",
                            (0.3 - waited) * 1000.0
                        ),
                    );
                }
            }
            Mode::Spinner => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading...");
                });
                skel::hint(
                    ui,
                    "spinner shows instantly and says nothing about what is coming",
                );
            }
            Mode::Blank => {
                skel::hint(ui, "nothing shown - the screen just sits dead (the worst band)");
            }
        }
        ui.add_space(6.0);
        return;
    }

    if let Some(feed) = &me.feed {
        for post in feed {
            crate::tabs::render_post_row(ui, post);
        }
        let alpha = match me.arrived_at {
            Some(t0) => ((1.0 - (now - t0) / 0.2).clamp(0.0, 1.0)) as f32,
            None => 0.0,
        };
        skel::veil(ui, alpha);
        skel::hint(
            ui,
            "content painted directly from app state; the veil is the 200 ms cross-fade",
        );
    } else {
        ui.label("No feed yet. Press 'Load feed' - with high latency you will see the treatment you picked.");
    }

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.strong("egui notes");
        skel::mono(ui, "state: SkeletonTab { pending: Option<(u64, f64)>, feed, arrived_at }");
        skel::mono(ui, "frame  : poll net -> on_complete() swaps feed -> painter draws rows");
        skel::mono(
            ui,
            "rule   : `if wait > 0.3 { skeleton }` - indicators are gated, never unconditional",
        );
        ui.label(
            egui::RichText::new("No cache here on purpose: this tab shows the cold-load case. \
                The SWR tab shows how repeat visits skip the wait entirely.")
                .small()
                .color(theme::MUTED),
        );
    });
}
