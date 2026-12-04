//! Overview tab: maps each report section to the egui mechanism shown in
//! this playground, with pointers to the exact module that implements it.

use eframe::egui;

use crate::skel;
use crate::theme;
use crate::toasts::{Kind, Toasts};

pub fn draw(ui: &mut egui::Ui, toasts: &mut Toasts, now: f64) {
    skel::section(
        ui,
        "Feeling Fast, in egui",
        "A living adaptation of the perceived-performance report. egui is immediate-mode, \
         so every pattern is a small state machine that runs inside update() - no widget \
         tree, no re-renders, just what you paint per frame.",
    );

    let w = ui.available_width() - 12.0;

    skel::card(
        ui,
        w,
        "Skeleton UI",
        "While a request is in flight, paint gray placeholders that mirror the final row \
         geometry (skel::skel_post_row vs tabs::render_post_row). Reveal only after 300 ms, \
         shimmer once per 1.6 s, cross-fade over 200 ms. Toggle skeleton vs spinner vs blank \
         and feel the difference.",
        "3.1 - tabs/skeleton.rs",
    );
    skel::card(
        ui,
        w,
        "Immediate feedback + optimistic UI",
        "Likes apply to local state on the very frame you click, then reconcile. On failure \
         the like count rolls back and a toast explains it. Send a message while offline: it \
         appears instantly and is queued until connectivity returns.",
        "3.2 - tabs/optimistic.rs",
    );
    skel::card(
        ui,
        w,
        "Caching + stale-while-revalidate",
        "The profile screen renders from cache on the first frame and revalidates in the \
         background; fresh data swaps in silently with an 'updated' flash. Watch the cache \
         hit ratio climb in the HUD below.",
        "3.4 - cache.rs + tabs/swr.rs",
    );
    skel::card(
        ui,
        w,
        "Lazy loading",
        "egui gives you windowing for free: ScrollArea::show_rows paints only the visible \
         slice of 10,000 rows. The cost we simulate is materialization (decode), with a \
         prefetch-distance slider - exactly like a native list.",
        "3.3 - tabs/lazy.rs",
    );
    skel::card(
        ui,
        w,
        "Prefetching",
        "Hover a route for 150 ms and its content starts loading before you click. Open a \
         prefetched route and the wait is zero; open a cold one and you pay the full latency. \
         The log shows what each navigation cost.",
        "3.5 - tabs/prefetch.rs",
    );
    skel::card(
        ui,
        w,
        "Offline-first",
        "Flip the offline toggle and keep working. Notes render instantly, writes are held in \
         an outbox inside net::Net, and they drain automatically when you go back online. \
         Reads fail honestly - no fake progress.",
        "3.6 - tabs/offline.rs + net.rs",
    );
    skel::card(
        ui,
        w,
        "Metrics",
        "The HUD strip below shows fps, frame time, p75 latency, cache-hit ratio and jank \
         events, painted in the same closure as everything else. The Metrics tab lets you \
         freeze the UI thread for 200 ms to feel exactly what jank means here.",
        "5 - hud.rs + tabs/metrics.rs",
    );

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.strong("Try this first");
        ui.label(
            "Drag the latency slider in the simulator bar up to 3000 ms, then visit the \
             Skeleton tab and press 'Load feed'. Now switch to Optimistic and like a post - \
             it still feels instant. That asymmetry is the whole report.",
        );
        if ui.button("Surprise me with a toast").clicked() {
            toasts.push(
                now,
                Kind::Info,
                "Toasts live in toasts.rs - rollbacks use them too",
            );
        }
    });

    ui.add_space(4.0);
    ui.label(
        egui::RichText::new("Palette and badges follow the report's steel-blue cascade; \
            egui::Style is configured once in theme::apply().")
            .small()
            .color(theme::MUTED),
    );
}
