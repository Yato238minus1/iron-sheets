//! Frame-driven fake network. Models latency, jitter, packet loss and offline
//! mode without threads: requests carry a completion deadline and `poll()`
//! (called once per frame) returns everything that finished since last frame.
//!
//! In a production egui app, replace this with worker threads / tokio tasks
//! that send results over `std::sync::mpsc` or `crossbeam`, and drain the
//! channel here in exactly the same place (`App::update` -> `route`).

use eframe::egui;

#[derive(Clone, Debug)]
pub enum Tag {
    /// Skeleton tab: load the demo feed.
    FeedLoad,
    /// Optimistic tab: like a post. `prev` = like count before the optimistic bump,
    /// needed for the rollback path.
    Like { idx: usize, prev: u32 },
    /// Optimistic tab: send a chat message.
    Send { msg: u64 },
    /// SWR tab: revalidate the profile cache entry.
    ProfileFetch,
    /// Prefetch tab: prefetch route content on hover intent.
    Prefetch { route: usize },
    /// Offline tab: a queued note that must be synced.
    Note { idx: usize },
}

impl Tag {
    /// Writes are queued while offline (outbox semantics); reads just fail.
    pub fn is_write(&self) -> bool {
        matches!(
            self,
            Tag::Like { .. } | Tag::Send { .. } | Tag::Note { .. }
        )
    }

    pub fn label(&self) -> &'static str {
        match self {
            Tag::FeedLoad => "GET /feed",
            Tag::Like { .. } => "POST /like",
            Tag::Send { .. } => "POST /message",
            Tag::ProfileFetch => "GET /profile",
            Tag::Prefetch { .. } => "GET /route (prefetch)",
            Tag::Note { .. } => "POST /note",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Completed {
    pub id: u64,
    pub tag: Tag,
    pub ok: bool,
    /// Server-side "generation": each fetch gets a newer version of the data,
    /// which makes stale-while-revalidate swaps visible.
    pub gen: usize,
    pub latency_ms: f32,
}

struct InFlight {
    id: u64,
    tag: Tag,
    start: f64,
    duration_s: f32,
    gen: usize,
    will_fail: bool,
}

/// A write that was spawned while offline. It sits in the outbox and starts
/// its countdown the moment connectivity "returns".
struct Held {
    id: u64,
    tag: Tag,
    gen: usize,
}

pub struct Net {
    pub latency_ms: f32,
    pub jitter_ms: f32,
    pub loss_pct: f32,
    pub offline: bool,
    next_id: u64,
    next_gen: usize,
    rng: u64,
    in_flight: Vec<InFlight>,
    held: Vec<Held>,
    ready: Vec<Completed>,
}

impl Net {
    pub fn new() -> Self {
        Self {
            latency_ms: 700.0,
            jitter_ms: 250.0,
            loss_pct: 5.0,
            offline: false,
            next_id: 1,
            next_gen: 0,
            rng: 0x5EED_C0DE_D00D_1,
            in_flight: Vec::new(),
            held: Vec::new(),
            ready: Vec::new(),
        }
    }

    fn next_rand(&mut self) -> f32 {
        // xorshift64* - deterministic, no rand dependency needed.
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        let v = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f32;
        v / ((1u64 << 53) as f32)
    }

    /// Issue a request. Returns the request id immediately - the UI applies
    /// its optimistic update right away and reconciles when the id completes.
    pub fn spawn(&mut self, now: f64, tag: Tag) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let write = tag.is_write();

        // Offline: reads fail instantly (no route to the server);
        // writes are captured locally and held in the outbox.
        if self.offline {
            if write {
                self.next_gen += 1;
                self.held.push(Held { id, tag, gen: self.next_gen });
            } else {
                self.ready.push(Completed {
                    id,
                    tag,
                    ok: false,
                    gen: 0,
                    latency_ms: 0.0,
                });
            }
            return id;
        }

        let dur_ms = (self.latency_ms
            + (self.next_rand() - 0.5) * 2.0 * self.jitter_ms)
        .max(5.0);
        let will_fail = self.next_rand() * 100.0 < self.loss_pct;
        self.next_gen += 1;
        self.in_flight.push(InFlight {
            id,
            tag,
            start: now,
            duration_s: dur_ms / 1000.0,
            gen: self.next_gen,
            will_fail,
        });
        id
    }

    /// Returns every request that finished since the previous frame.
    pub fn poll(&mut self, now: f64) -> Vec<Completed> {
        // Offline -> online: the outbox drains; each held write starts now.
        if !self.offline && !self.held.is_empty() {
            let held = std::mem::take(&mut self.held);
            for h in held {
                let dur_ms = (self.latency_ms
                    + (self.next_rand() - 0.5) * 2.0 * self.jitter_ms)
                .max(5.0);
                let will_fail = self.next_rand() * 100.0 < self.loss_pct;
                self.in_flight.push(InFlight {
                    id: h.id,
                    tag: h.tag,
                    start: now,
                    duration_s: dur_ms / 1000.0,
                    gen: h.gen,
                    will_fail,
                });
            }
        }

        let mut finished = Vec::new();
        self.in_flight.retain(|r| {
            if now - r.start >= r.duration_s as f64 {
                finished.push(Completed {
                    id: r.id,
                    tag: r.tag.clone(),
                    ok: !r.will_fail,
                    gen: r.gen,
                    latency_ms: r.duration_s * 1000.0,
                });
                false
            } else {
                true
            }
        });
        finished.extend(self.ready.drain(..));
        finished
    }

    pub fn has_activity(&self) -> bool {
        !self.in_flight.is_empty()
    }

    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }

    pub fn queued_writes(&self) -> usize {
        self.held.len()
    }
}

/// Top-of-window simulator controls. The sliders re-state the report's point:
/// the app cannot remove the RTT - it can only decide what the user sees
/// while it elapses.
pub fn sim_panel(ui: &mut egui::Ui, net: &mut Net) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.strong("network simulator");
        ui.separator();
        ui.add(
            egui::Slider::new(&mut net.latency_ms, 0.0..=3000.0)
                .text("latency")
                .suffix(" ms"),
        );
        ui.add(
            egui::Slider::new(&mut net.jitter_ms, 0.0..=1000.0)
                .text("jitter")
                .suffix(" ms"),
        );
        ui.add(
            egui::Slider::new(&mut net.loss_pct, 0.0..=50.0)
                .text("loss")
                .suffix(" %"),
        );
        ui.toggle_value(&mut net.offline, "offline");
        if net.offline {
            theme::badge(ui, "OFFLINE", theme::ACCENT_2);
        }
    });
    ui.add_space(2.0);
}

use crate::theme;
