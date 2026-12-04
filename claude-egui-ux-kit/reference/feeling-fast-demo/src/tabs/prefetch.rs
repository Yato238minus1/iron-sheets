//! Report section 3.5 - prefetching on intent.
//!
//! Hover a route for 150 ms and its content starts loading before you click.
//! Opening then depends on where the prefetch was: done (zero wait), in
//! flight (partial wait), or not started (full latency). The log records what
//! every navigation cost - the evidence that prefetch pays.

use eframe::egui;

use crate::demo_data::generate_feed;
use crate::net::{Net, Tag};
use crate::skel;
use crate::theme;
use crate::toasts::{Kind, Toasts};

#[derive(Clone, Copy)]
pub enum Pf {
    InFlight(u64, f64), // request id, spawned at
    Done(usize),        // content generation
}

#[derive(Default)]
pub struct RouteState {
    pub pf: Option<Pf>,
    hover_since: Option<f64>,
    /// Set when this route's content is on screen.
    opened_gen: Option<usize>,
    opened_at: Option<f64>,
    wait_ms: Option<f32>,
}

impl RouteState {
    pub fn is_ready(&self) -> bool {
        matches!(self.pf, Some(Pf::Done(_)))
    }
}

pub struct PrefetchTab {
    pub routes: Vec<RouteState>,
    pub active: Option<usize>,
    log: Vec<String>,
}

impl Default for PrefetchTab {
    fn default() -> Self {
        Self {
            routes: (0..5).map(|_| RouteState::default()).collect(),
            active: None,
            log: Vec::new(),
        }
    }
}

impl PrefetchTab {
    pub fn any_prefetching(&self) -> bool {
        self.routes
            .iter()
            .any(|r| matches!(r.pf, Some(Pf::InFlight(_, _))))
    }

    pub fn on_prefetch_done(&mut self, route: usize, ok: bool, now: f64) {
        if let Some(r) = self.routes.get_mut(route) {
            if let Some(Pf::InFlight(_id, _spawned)) = r.pf {
                if ok {
                    let gen = (now * 1000.0) as usize;
                    r.pf = Some(Pf::Done(gen));
                    if r.opened_gen.is_none() && r.opened_at.is_some() {
                        let waited = ((now - r.opened_at.unwrap_or(now)) * 1000.0) as f32;
                        r.opened_gen = Some(gen);
                        r.wait_ms = Some(waited);
                        push_log(
                            &mut self.log,
                            format!(
                                "route {} opened after prefetch landed: waited {:.0} ms",
                                route, waited
                            ),
                        );
                    }
                    push_log(&mut self.log, format!("prefetch finished: route {}", route));
                } else {
                    r.pf = None;
                    push_log(
                        &mut self.log,
                        format!("prefetch failed: route {} (will cold-load)", route),
                    );
                }
            }
        }
    }
}

/// Borrow-free logging helper (field-level borrows stay disjoint).
fn push_log(log: &mut Vec<String>, line: impl Into<String>) {
    log.push(line.into());
    if log.len() > 12 {
        log.remove(0);
    }
}

pub fn draw(
    ui: &mut egui::Ui,
    me: &mut PrefetchTab,
    net: &mut Net,
    toasts: &mut Toasts,
    now: f64,
) {
    skel::section(
        ui,
        "3.5 Prefetching on intent",
        "Hover a route for 150 ms: its fetch starts before the click. Open it and compare \
         the wait with a cold route. Prefetching pays latency before it is owed - and the \
         log proves it in milliseconds.",
    );

    if ui.button("Reset session").clicked() {
        push_log(&mut me.log, "session reset - all prefetch state dropped");
        me.routes = (0..5).map(|_| RouteState::default()).collect();
        me.active = None;
    }
    ui.add_space(4.0);

    let names = ["Dashboard", "Activity", "Team", "Billing", "Settings"];

    ui.columns(2, |cols| {
        // ---- left: route list with hover-intent prefetch
        cols[0].group(|ui| {
            ui.strong("Routes");
            ui.add_space(2.0);
            for (i, name) in names.iter().enumerate() {
                let state = &mut me.routes[i];
                let active = me.active == Some(i);
                ui.horizontal(|ui| {
                    let label = if active {
                            egui::RichText::new(*name).strong()
                        } else {
                            egui::RichText::new(*name)
                        };
                    let resp = ui.add(
                        egui::Button::new(label)
                            .fill(if active { theme::ACCENT } else { theme::CARD }),
                    );
                    if state.is_ready() {
                        theme::badge(ui, "ready", theme::OK);
                    } else if let Some(Pf::InFlight(_, _)) = state.pf {
                        ui.spinner();
                    }
                    if resp.hovered() {
                        if state.hover_since.is_none() {
                            state.hover_since = Some(now);
                        } else if state.pf.is_none()
                            && !active
                            && now - state.hover_since.unwrap() > 0.15
                        {
                            let id = net.spawn(now, Tag::Prefetch { route: i });
                            state.pf = Some(Pf::InFlight(id, now));
                            push_log(&mut me.log, format!(
                                "hover intent on '{}' (150 ms) -> prefetch started",
                                name
                            ));
                        }
                    } else {
                        state.hover_since = None;
                    }
                    if resp.clicked() {
                        me.active = Some(i);
                        state.opened_at = Some(now);
                        match state.pf {
                            Some(Pf::Done(gen)) => {
                                state.opened_gen = Some(gen);
                                state.wait_ms = Some(0.0);
                                push_log(&mut me.log, format!(
                                    "opened '{}' : PREFETCH HIT - 0 ms wait",
                                    name
                                ));
                                toasts.push(
                                    now,
                                    Kind::Success,
                                    "Prefetch hit - content was already here",
                                );
                            }
                            Some(Pf::InFlight(_, _)) => {
                                push_log(&mut me.log, format!(
                                    "opened '{}' : prefetch in flight - skeleton until it lands",
                                    name
                                ));
                            }
                            None => {
                                // Cold: user beats the intent window. Start now.
                                let id = net.spawn(now, Tag::Prefetch { route: i });
                                state.pf = Some(Pf::InFlight(id, now));
                                push_log(&mut me.log, format!(
                                    "opened '{}' : COLD - paid the full latency",
                                    name
                                ));
                            }
                        }
                    }
                });
            }
            ui.add_space(4.0);
            skel::hint(
                ui,
                "hover a route briefly, then click it. Then try clicking one you never hovered.",
            );
        });

        // ---- right: opened route detail
        cols[1].group(|ui| {
            ui.strong("Detail");
            ui.add_space(2.0);
            match me.active {
                None => {
                    skel::hint(ui, "click a route to open it");
                }
                Some(i) => {
                    let state = &mut me.routes[i];
                    let gen_ready = state.opened_gen;
                    match gen_ready {
                        Some(gen) => {
                            if let Some(w) = state.wait_ms {
                                let hit = w < 1.0;
                                theme::badge(
                                    ui,
                                    if hit { "prefetch hit" } else { "opened after wait" },
                                    if hit { theme::OK } else { theme::WARN },
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "waited {:.0} ms for content",
                                        w
                                    ))
                                    .small()
                                    .color(theme::MUTED),
                                );
                            }
                            for post in generate_feed(1000 + i as u64, gen)
                                .iter()
                                .take(3)
                            {
                                ui.horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(26.0, 26.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        rect.center(),
                                        13.0,
                                        theme::hue_color(post.hue),
                                    );
                                    ui.label(&post.author);
                                    ui.label(
                                        egui::RichText::new(&post.body)
                                            .size(11.5)
                                            .color(theme::MUTED),
                                    );
                                });
                            }
                        }
                        None => {
                            // Opened while prefetch in flight (or cold): skeleton.
                            for _ in 0..3 {
                                skel::skel_post_row(ui, now);
                            }
                            if let Some(t0) = state.opened_at {
                                skel::hint(
                                    ui,
                                    &format!(
                                        "waiting... {:.0} ms elapsed (a done prefetch would be 0)",
                                        (now - t0) * 1000.0
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        });
    });

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.strong("Navigation log");
        for line in &me.log {
            skel::mono(ui, line);
        }
        if me.log.is_empty() {
            skel::hint(ui, "hover + open routes to record what each navigation cost");
        }
    });
}
