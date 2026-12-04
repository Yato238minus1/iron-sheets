//! Report chapters 4 + 5 - frame hygiene and measuring what users feel.
//!
//! The one demo you must feel: freeze the UI thread for 200 ms. In egui,
//! `update()` runs on the UI thread; blocking it stalls every pixel of the
//! app - which is exactly why the polling pattern (net.rs) exists.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Vec2};

use crate::cache::SwrCache;
use crate::hud::Stats;
use crate::net::Net;
use crate::skel;
use crate::theme;
use crate::toasts::{Kind, Toasts};

#[derive(Default)]
pub struct MetricsTab {
    freezes: u32,
}

pub fn draw(
    ui: &mut egui::Ui,
    me: &mut MetricsTab,
    stats: &mut Stats,
    net: &Net,
    cache: &SwrCache,
    toasts: &mut Toasts,
    now: f64,
) {
    skel::section(
        ui,
        "5. Measuring what users feel",
        "The HUD strip at the bottom is painted every frame from the same state machine as \
         everything else. Below: the frame-time history, the response-time bands, and a \
         stall you can feel.",
    );

    // ---- frame-time sparkline with the 16.7 ms budget line
    ui.group(|ui| {
        ui.strong("Frame time (last 240 frames)");
        skel::hint(ui, "the line at 16.7 ms is the 60 Hz budget - everything above it is felt");
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 110.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 6.0, Color32::WHITE);
        let budget_y = rect.bottom() - 8.0 - (16.7 / 60.0) * (rect.height() - 16.0);
        p.line_segment(
            [Pos2::new(rect.left() + 6.0, budget_y), Pos2::new(rect.right() - 6.0, budget_y)],
            egui::Stroke::new(1.0, theme::ACCENT_2),
        );
        p.text(
            Pos2::new(rect.left() + 8.0, budget_y - 9.0),
            Align2::LEFT_CENTER,
            "16.7 ms budget",
            FontId::proportional(10.0),
            theme::ACCENT_2,
        );
        let hist = stats.frame_hist();
        let start = hist.len().saturating_sub(120);
        if hist.len() > 1 {
            let n = hist.len() - start;
            let step = (rect.width() - 12.0) / (n.max(2) - 1) as f32;
            let pts: Vec<Pos2> = hist[start..]
                .iter()
                .enumerate()
                .map(|(k, ms)| {
                    let t = (ms / 60.0).clamp(0.0, 1.0);
                    Pos2::new(
                        rect.left() + 6.0 + k as f32 * step,
                        rect.bottom() - 8.0 - t * (rect.height() - 16.0),
                    )
                })
                .collect();
            p.add(egui::Shape::line(pts, egui::Stroke::new(1.5, theme::ACCENT)));
        }
    });

    ui.horizontal(|ui| {
        if ui.button("Freeze the UI thread for 200 ms").clicked() {
            // The honest way to feel jank: block update(). The whole app stops
            // painting for 200 ms; the HUD will show the spike and the jank
            // counter ticks. NEVER do blocking work inside update() in a real app.
            std::thread::sleep(std::time::Duration::from_millis(200));
            me.freezes += 1;
            toasts.push(now, Kind::Error, "That 200 ms stall was felt by every pixel - keep update() non-blocking");
        }
        ui.label(
            egui::RichText::new(format!("freezes: {}", me.freezes))
                .small()
                .color(theme::MUTED),
        );
        skel::hint(ui, "an immediate-mode app is one closure per frame - a sleep is a global freeze");
    });

    // ---- response-time bands (chapter 2) as a compact table
    ui.add_space(4.0);
    ui.group(|ui| {
        ui.strong("Response-time bands (Nielsen / Doherty)");
        egui::Grid::new("bands-grid").striped(true).show(ui, |ui| {
            ui.strong("band");
            ui.strong("what the user feels");
            ui.strong("required response");
            ui.end_row();
            let bands: [(&str, &str, &str); 5] = [
                ("0-100 ms", "outcome feels self-caused", "never show an indicator"),
                ("100-400 ms", "delay noticed but tolerable", "press states carry it"),
                ("400 ms-1 s", "conversation breaks (Doherty)", "skeletons justified"),
                ("1-10 s", "flow broken", "skeleton + honest progress, free navigation"),
                ("10 s+", "attention drifts away", "background task / notification / outbox"),
            ];
            for (a, b, c) in bands {
                ui.label(a);
                ui.label(b);
                ui.label(c);
                ui.end_row();
            }
        });
    });

    // ---- live stats recap
    ui.horizontal(|ui| {
        ui.label(format!("p75 latency: {:.0} ms", stats.p75()));
        ui.separator();
        ui.label(format!("cache hit: {:.0} %", cache.hit_ratio()));
        ui.separator();
        ui.label(format!("jank events: {}", stats.jank));
        ui.separator();
        ui.label(format!("queued writes: {}", net.queued_writes()));
        ui.separator();
        ui.label(format!(
            "in flight: {}",
            net.in_flight_count()
        ));
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.strong("egui notes");
        skel::mono(ui, "frame budget: update() must stay under 16.7 ms (8.3 ms at 120 Hz)");
        skel::mono(ui, "blocking is global: thread::sleep in any widget stalls the entire UI");
        skel::mono(ui, "async: worker threads -> channel -> drain once per frame (net::poll here)");
        skel::mono(ui, "metrics: fps, frame ms, p75, cache-hit ratio, jank counter - all local state");
        ui.label(
            egui::RichText::new("Repaint only while something is pending (ctx.request_repaint() \
                in main.rs) - otherwise egui idles at zero CPU, which is itself a feature.")
                .small()
                .color(theme::MUTED),
        );
    });
}
