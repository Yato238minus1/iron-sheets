//! Report section 3.4 - caching with stale-while-revalidate.
//!
//! The profile feed renders from `SwrCache` on the first frame; a background
//! revalidation (which returns generation N+1 data) swaps in silently when it
//! lands. Mount logic runs once per navigation - never per frame.

use eframe::egui;

use crate::cache::SwrCache;
use crate::net::{Net, Tag};
use crate::skel;
use crate::theme;
use crate::toasts::{Kind, Toasts};

pub struct SwrTab {
    /// Request id of the in-flight revalidation (dedup: only one per key).
    pub inflight: Option<u64>,
    /// Generation currently visible on screen (from the cache entry).
    shown_gen: Option<usize>,
    /// Set on a successful swap; drives the 1 s "updated" flash.
    pub updated_flash: Option<f64>,
    /// false = user "navigated away".
    pub mounted: bool,
    /// Set on remount: the SWR mount decision runs exactly once.
    needs_mount: bool,
}

impl Default for SwrTab {
    fn default() -> Self {
        Self {
            inflight: None,
            shown_gen: None,
            updated_flash: None,
            mounted: false,
            needs_mount: true,
        }
    }
}

impl SwrTab {
    pub fn on_fetch_done(
        &mut self,
        ok: bool,
        gen: usize,
        now: f64,
        cache: &mut SwrCache,
        toasts: &mut Toasts,
    ) {
        self.inflight = None;
        if ok {
            let old_gen = cache.put("profile", gen, now);
            if self.shown_gen.is_some() && Some(old_gen) != self.shown_gen {
                self.updated_flash = Some(now);
                toasts.push(
                    now,
                    Kind::Success,
                    "Revalidated - fresh data swapped in silently",
                );
            }
        } else {
            toasts.push(
                now,
                Kind::Error,
                "Revalidation failed - stale cache stays on screen (that is the point)",
            );
        }
    }
}

/// Mount = the whole SWR pattern (report Figure 5), executed once per visit.
fn mount(me: &mut SwrTab, cache: &mut SwrCache, net: &mut Net, now: f64) {
    if me.inflight.is_some() {
        return; // dedup: never two fetches for one key in flight
    }
    let stale = cache.is_stale("profile", now);
    if cache.has("profile") {
        cache.record(true);
        me.shown_gen = Some(cache.peek("profile").unwrap().gen);
        // T = 0 + epsilon: revalidation fires after the paint decision.
        me.inflight = Some(net.spawn(now, Tag::ProfileFetch));
        let _ = stale;
    } else {
        cache.record(false);
        // Cold miss: the only case where a skeleton is justified on this screen.
        me.inflight = Some(net.spawn(now, Tag::ProfileFetch));
    }
    me.mounted = true;
}

pub fn draw(
    ui: &mut egui::Ui,
    me: &mut SwrTab,
    net: &mut Net,
    cache: &mut SwrCache,
    _toasts: &mut Toasts,
    now: f64,
) {
    skel::section(
        ui,
        "3.4 Caching + stale-while-revalidate",
        "Navigate away, come back, and the profile paints on the first frame from the cache \
         while a background revalidation (newer data) swaps in silently. The TTL slider \
         changes when the badge says stale - rendering never waits for it.",
    );

    ui.horizontal(|ui| {
        if me.mounted {
            if ui.button("Navigate away").clicked() {
                me.mounted = false;
                me.inflight = None;
            }
            theme::badge(ui, "MOUNTED", theme::OK);
        } else if ui.button("Back to profile").clicked() {
            me.needs_mount = true;
        }
        if me.mounted && me.inflight.is_none() && ui.small_button("force revalidate").clicked() {
            me.inflight = Some(net.spawn(now, Tag::ProfileFetch));
        }
        ui.add(
            egui::Slider::new(&mut cache.ttl_s, 1.0..=30.0)
                .text("TTL")
                .suffix(" s"),
        );
        ui.label(
            egui::RichText::new(format!(
                "mounts: {} hits / {} misses  |  revalidations: {}",
                cache.hits, cache.misses, cache.revalidations
            ))
            .small()
            .color(theme::MUTED),
        );
    });

    ui.add_space(6.0);

    if !me.mounted {
        ui.group(|ui| {
            ui.label("You are 'on another screen'. Press 'Back to profile' to remount - \
                first remount = cache miss, any later one = instant render + revalidate.");
        });
        return;
    }

    if me.needs_mount {
        mount(me, cache, net, now);
        me.needs_mount = false;
    }

    if cache.has("profile") {
        let entry = cache.peek("profile").unwrap();
        me.shown_gen = Some(entry.gen);
        ui.horizontal(|ui| {
            if cache.is_stale("profile", now) {
                theme::badge(ui, "STALE (still rendered)", theme::WARN);
            } else {
                theme::badge(ui, "FRESH", theme::OK);
            }
            if me.inflight.is_some() {
                ui.spinner();
                theme::badge(ui, "revalidating", theme::ICON);
            }
            if let Some(t0) = me.updated_flash {
                if now - t0 < 1.0 {
                    theme::badge(ui, "updated", theme::ACCENT);
                }
            }
            ui.label(
                egui::RichText::new(format!("generation {}", entry.gen))
                    .small()
                    .color(theme::MUTED),
            );
        });
        for post in &entry.feed {
            crate::tabs::render_post_row(ui, post);
        }
    } else {
        // Cold load: skeleton mirrors the rows that will arrive.
        for _ in 0..4 {
            skel::skel_post_row(ui, now);
        }
        skel::hint(ui, "cold miss: this skeleton only ever shows on the first visit");
    }

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.strong("egui notes");
        skel::mono(ui, "render     : cache.peek() -> paint feed on frame 1 (no loading state)");
        skel::mono(ui, "revalidate : net.spawn(ProfileFetch) after paint -> on_fetch_done -> cache.put()");
        skel::mono(ui, "swap       : cache.put() bumps generation; keys stable, no scroll jump");
        skel::mono(ui, "dedup      : `if inflight.is_some() { return }` - one fetch per key, ever");
        ui.label(
            egui::RichText::new("Set loss to 100% to watch revalidation fail while the stale \
                feed keeps the screen useful. That is offline resilience by construction.")
                .small()
                .color(theme::MUTED),
        );
    });
}
