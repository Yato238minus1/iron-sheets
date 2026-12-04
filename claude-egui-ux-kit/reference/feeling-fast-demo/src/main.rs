//! "Feeling Fast" - perceived-performance UX patterns adapted to egui.
//!
//! Every tab demonstrates one pattern from the report and names the source
//! section, e.g. `3.1 Skeleton UI`. The core idea in egui terms:
//!
//! * egui is immediate-mode: `update()` runs every frame, so state (cache,
//!   pending requests, timestamps) lives in your app struct and the UI is a
//!   pure function of that state. There is no "widget tree" to patch.
//! * Async work must never run inside `update()`: the `net::Net` here fakes a
//!   network with frame-driven timers; in a real app you poll a channel that
//!   worker threads fill. The UI logic stays exactly the same.

pub mod cache;
pub mod demo_data;
pub mod hud;
pub mod net;
pub mod skel;
pub mod tabs;
pub mod theme;
pub mod toasts;

use eframe::egui;

use net::{Net, Tag};
use tabs::{
    home, lazy::LazyTab, metrics::MetricsTab, offline::OfflineTab,
    optimistic::OptimisticTab, prefetch::PrefetchTab, skeleton::SkeletonTab,
    swr::SwrTab,
};
use toasts::Toasts;

#[derive(PartialEq, Clone, Copy)]
enum TabSel {
    Home,
    Skeleton,
    Optimistic,
    Swr,
    Lazy,
    Prefetch,
    Offline,
    Metrics,
}

const TABS: [(TabSel, &str); 8] = [
    (TabSel::Home, "Overview"),
    (TabSel::Skeleton, "3.1 Skeleton"),
    (TabSel::Optimistic, "3.2 Optimistic"),
    (TabSel::Swr, "3.4 Cache / SWR"),
    (TabSel::Lazy, "3.3 Lazy"),
    (TabSel::Prefetch, "3.5 Prefetch"),
    (TabSel::Offline, "3.6 Offline"),
    (TabSel::Metrics, "5. Metrics"),
];

struct App {
    net: Net,
    cache: cache::SwrCache,
    toasts: Toasts,
    stats: hud::Stats,
    tab: TabSel,
    skel: SkeletonTab,
    opt: OptimisticTab,
    swr: SwrTab,
    lazy: LazyTab,
    pf: PrefetchTab,
    off: OfflineTab,
    metrics: MetricsTab,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        Self {
            net: Net::new(),
            cache: cache::SwrCache::new(),
            toasts: Toasts::new(),
            stats: hud::Stats::default(),
            tab: TabSel::Home,
            skel: SkeletonTab::default(),
            opt: OptimisticTab::default(),
            swr: SwrTab::default(),
            lazy: LazyTab::default(),
            pf: PrefetchTab::default(),
            off: OfflineTab::default(),
            metrics: MetricsTab::default(),
        }
    }

    /// Route one completed (or failed) fake request to the tab that owns it.
    fn route(&mut self, c: net::Completed, now: f64) {
        self.stats.push_latency(c.latency_ms);
        match c.tag {
            Tag::FeedLoad => {
                self.skel.on_complete(c.id, c.ok, now, &mut self.toasts)
            }
            Tag::Like { idx, prev: _ } => {
                self.opt.on_like_done(idx, c.id, c.ok, now, &mut self.toasts)
            }
            Tag::Send { msg } => self
                .opt
                .on_msg_done(msg, c.ok, now, &mut self.toasts),
            Tag::ProfileFetch => self.swr.on_fetch_done(
                c.ok,
                c.gen,
                now,
                &mut self.cache,
                &mut self.toasts,
            ),
            Tag::Prefetch { route } => self.pf.on_prefetch_done(route, c.ok, now),
            Tag::Note { idx } => self
                .off
                .on_note_done(idx, c.ok, now, &mut self.toasts),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let dt = ctx.input(|i| i.unstable_dt);
        self.stats.push_frame(dt);

        // Advance the fake network and hand completions to their owners.
        for c in self.net.poll(now) {
            self.route(c, now);
        }

        let App {
            net,
            cache,
            toasts,
            stats,
            tab,
            skel,
            opt,
            swr,
            lazy,
            pf,
            off,
            metrics,
        } = self;

        // ---- top: shared network simulator (latency / jitter / loss / offline)
        egui::Panel::top("pp-sim").default_size(58.0).show(ui, |ui| {
            net::sim_panel(ui, net);
        });

        // ---- bottom: always-on metrics strip (chapter 5 lives here)
        egui::Panel::bottom("pp-hud").default_size(48.0).show(ui, |ui| {
            hud::draw(ui, stats, net, cache);
        });

        // ---- central: tab bar + active pattern tab
        egui::CentralPanel::default_margins().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 4.0);
                for (sel, name) in TABS {
                    let sel_ = *tab == sel;
                    let text = if sel_ {
                        egui::RichText::new(name).strong()
                    } else {
                        egui::RichText::new(name)
                    };
                    if ui.add(egui::Button::new(text).small().fill(if sel_ {
                        theme::ACCENT
                    } else {
                        theme::CARD
                    })).clicked()
                    {
                        *tab = sel;
                    }
                }
            });
            ui.add_space(6.0);
            ui.separator();

            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                match *tab {
                    TabSel::Home => home::draw(ui, toasts, now),
                    TabSel::Skeleton => tabs::skeleton::draw(ui, skel, net, toasts, now),
                    TabSel::Optimistic => tabs::optimistic::draw(ui, opt, net, toasts, now),
                    TabSel::Swr => tabs::swr::draw(ui, swr, net, cache, toasts, now),
                    TabSel::Lazy => tabs::lazy::draw(ui, lazy, now),
                    TabSel::Prefetch => tabs::prefetch::draw(ui, pf, net, toasts, now),
                    TabSel::Offline => tabs::offline::draw(ui, off, net, toasts, now),
                    TabSel::Metrics => tabs::metrics::draw(ui, metrics, stats, net, cache, toasts, now),
                }
            });
        });

        // ---- floating toasts (top-right), drawn last
        toasts::draw(&ctx, toasts, now);

        // Immediate-mode rule of thumb: repaint while anything is mid-flight,
        // otherwise egui idles at zero CPU.
        let animating = !toasts.items.is_empty()
            || net.has_activity()
            || skel.pending.is_some()
            || opt.any_pending()
            || swr.inflight.is_some()
            || pf.any_prefetching()
            || off.any_pending()
            || matches!(*tab, TabSel::Skeleton | TabSel::Lazy | TabSel::Swr);
        if animating {
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 800.0])
            .with_title("Feeling Fast - egui perceived-performance playground"),
        ..Default::default()
    };
    eframe::run_native(
        "feeling-fast-egui",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
