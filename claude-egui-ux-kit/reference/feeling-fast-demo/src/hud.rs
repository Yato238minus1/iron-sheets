//! Always-on metrics strip (report chapter 5) + per-frame stats collector.

use eframe::egui::{self};

use crate::cache::SwrCache;
use crate::net::Net;
use crate::theme;

#[derive(Default)]
pub struct Stats {
    /// last 240 frame durations in ms
    frame_hist: Vec<f32>,
    /// last 200 completed request latencies in ms
    latencies: Vec<f32>,
    pub jank: u32,
    fps: f32,
}

impl Stats {
    pub fn push_frame(&mut self, dt: f32) {
        if dt > 0.0 {
            let fps = 1.0 / dt;
            self.fps = if self.fps == 0.0 {
                fps
            } else {
                self.fps * 0.9 + fps * 0.1
            };
            self.frame_hist.push(dt * 1000.0);
            if self.frame_hist.len() > 240 {
                self.frame_hist.remove(0);
            }
            if dt > 0.05 {
                self.jank += 1;
            }
        }
    }

    pub fn push_latency(&mut self, ms: f32) {
        self.latencies.push(ms);
        if self.latencies.len() > 200 {
            self.latencies.remove(0);
        }
    }

    pub fn fps(&self) -> f32 {
        self.fps
    }

    pub fn frame_ms(&self) -> f32 {
        self.frame_hist.last().copied().unwrap_or(0.0)
    }

    pub fn frame_hist(&self) -> &[f32] {
        &self.frame_hist
    }

    /// 75th percentile latency - the report's "measure the tail" lesson.
    pub fn p75(&self) -> f32 {
        if self.latencies.is_empty() {
            return 0.0;
        }
        let mut v = self.latencies.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let idx = ((v.len() as f32 * 0.75) as usize).min(v.len() - 1);
        v[idx]
    }
}

fn chip(ui: &mut egui::Ui, label: &str, value: String, color: egui::Color32) {
    ui.label(egui::RichText::new(label).small().color(theme::MUTED));
    ui.label(egui::RichText::new(value).strong().size(12.5).color(color));
    ui.separator();
}

pub fn draw(ui: &mut egui::Ui, stats: &mut Stats, net: &Net, cache: &SwrCache) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        chip(ui, "fps", format!("{:.0}", stats.fps()), if stats.fps() > 45.0 {
            theme::OK
        } else {
            theme::WARN
        });
        chip(
            ui,
            "frame",
            format!("{:.1} ms", stats.frame_ms()),
            if stats.frame_ms() < 17.0 { theme::OK } else { theme::ACCENT_2 },
        );
        chip(ui, "p75 latency", format!("{:.0} ms", stats.p75()), theme::MID);
        chip(ui, "cache hit", format!("{:.0} %", cache.hit_ratio()), theme::ACCENT);
        chip(ui, "in flight", format!("{}", net.in_flight_count()), theme::MID);
        chip(ui, "jank events", format!("{}", stats.jank), if stats.jank == 0 { theme::OK } else { theme::ACCENT_2 });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new("immediate-mode UI: this bar is painted in the same closure as every tab")
                    .small()
                    .color(theme::MUTED),
            );
        });
    });
    ui.add_space(4.0);
}
