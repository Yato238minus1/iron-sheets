//! Report section 3.3 - lazy loading.
//!
//! egui already gives you windowing: `ScrollArea::show_rows` hands you only
//! the visible row range, so 10,000 rows cost the same as 20. What we simulate
//! here is the *other* half of lazy loading - per-row materialization cost
//! (image decode, row build) plus a prefetch distance, exactly like a native
//! collection view. Rows materialize the first time they enter the window
//! plus the prefetch distance, and show a shimmer until their "decode" lands.

use std::collections::HashMap;

use eframe::egui::{self, Align2, FontId, Vec2};

use crate::skel;
use crate::theme;

const TOTAL_ROWS: usize = 10_000;
const ROW_H: f32 = 46.0;

#[derive(Clone, Copy)]
struct Mat {
    born: f64,
    decode_ms: f32,
    ready: bool,
}

pub struct LazyTab {
    pub decode_ms: f32,
    pub prefetch_rows: usize,
    mat: HashMap<usize, Mat>,
}

impl Default for LazyTab {
    fn default() -> Self {
        Self {
            decode_ms: 120.0,
            prefetch_rows: 6,
            mat: HashMap::new(),
        }
    }
}

pub fn draw(ui: &mut egui::Ui, me: &mut LazyTab, now: f64) {
    skel::section(
        ui,
        "3.3 Lazy loading",
        "The list below has 10,000 rows, but egui paints only the ~20 on screen \
         (ScrollArea::show_rows). The simulated cost is decode: a row shimmers until its \
         materialization timer lands, like an image decoding off-thread. Tune the prefetch \
         distance so rows are ready *just before* they scroll in.",
    );

    ui.horizontal(|ui| {
        ui.add(
            egui::Slider::new(&mut me.decode_ms, 0.0..=400.0)
                .text("decode time")
                .suffix(" ms"),
        );
        ui.add(
            egui::Slider::new(&mut me.prefetch_rows, 0..=30)
                .text("prefetch distance")
                .suffix(" rows"),
        );
        theme::badge(ui, &format!("materialized: {}", me.mat.len()), theme::ICON);
        skel::hint(ui, "only rows that entered the window (plus prefetch) ever decode");
    });
    ui.add_space(4.0);

    // Register materialization for visible + prefetch rows before painting.
    // (Done via a pre-pass below inside show_rows' closure - egui hands us
    // the exact visible range, the honest equivalent of an IntersectionObserver.)

    egui::ScrollArea::vertical().auto_shrink(false).show_rows(
        ui,
        ROW_H,
        TOTAL_ROWS,
        |ui, rows| {
            // Prefetch window: the next N rows below the viewport.
            let hi = (rows.end + me.prefetch_rows).min(TOTAL_ROWS);
            for i in rows.clone().chain(rows.end..hi) {
                let m = me.mat.entry(i).or_insert(Mat {
                    born: now,
                    decode_ms: me.decode_ms,
                    ready: false,
                });
                if !m.ready && now - m.born >= m.decode_ms as f64 / 1000.0 {
                    m.ready = true;
                }
            }
            for i in rows.clone() {
                let width = ui.available_width();
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(width, ROW_H - 6.0), egui::Sense::hover());
                let m = me.mat.get(&i).copied();
                let p = ui.painter();
                match m {
                    Some(m) if m.ready => {
                        let hue = (i * 47) as f32 % 360.0;
                        p.rect_filled(
                            egui::Rect::from_min_size(
                                rect.left_top() + Vec2::new(6.0, 5.0),
                                Vec2::new(46.0, 30.0),
                            ),
                            6.0,
                            theme::hue_color(hue),
                        );
                        p.text(
                            rect.left_center() + Vec2::new(62.0, 0.0),
                            Align2::LEFT_CENTER,
                            format!(
                                "Item #{} - decoded in {:.0} ms (row {} of {})",
                                i, m.decode_ms, i, TOTAL_ROWS
                            ),
                            FontId::proportional(12.5),
                            theme::TEXT,
                        );
                    }
                    _ => {
                        p.rect_filled(rect, 6.0, skel::shimmer(now, 1.6));
                        p.text(
                            rect.left_center() + Vec2::new(12.0, 0.0),
                            Align2::LEFT_CENTER,
                            format!("Item #{} - decoding...", i),
                            FontId::proportional(11.5),
                            theme::MID,
                        );
                    }
                }
            }
            ui.add_space(8.0);
            skel::hint(
                ui,
                "scroll fast with decode = 400 ms and prefetch = 0: you will see shimmer \
                 reach the rows before they are ready. Then raise prefetch and watch it vanish.",
            );
        },
    );

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.strong("egui notes");
        skel::mono(ui, "windowing: ScrollArea::show_rows(ui, ROW_H, 10_000) -> visible Range<usize>");
        skel::mono(ui, "materialize: rows.entering(range+prefetch).or_insert(born, decode_ms)");
        skel::mono(ui, "decode-ready: now - born >= decode_ms -> swap shimmer for content");
        ui.label(
            egui::RichText::new("Route-level code splitting (React.lazy / deferred components) \
                has no direct egui equivalent - binaries ship all screens - but the same idea \
                maps to deferring heavy work until after the first frame.")
                .small()
                .color(theme::MUTED),
        );
    });
}
