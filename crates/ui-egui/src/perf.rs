pub use iron_sheets_app_core::perf::*;

pub fn show_overlay(perf: &Perf, ctx: &egui::Context) {
    if !perf.overlay {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_secs(1));
    egui::Area::new(egui::Id::NULL.with("perf_overlay"))
        .anchor(egui::Align2::RIGHT_BOTTOM, [-8.0, -28.0])
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.monospace(format!("fps: {} (last second)", perf.fps()));
                ui.monospace(format!(
                    "frame cpu: last {:.2} ms, avg {:.2} ms",
                    perf.last_frame_ms, perf.avg_frame_ms
                ));
                let busy: Vec<String> = perf
                    .inflight
                    .iter()
                    .filter(|(_, n)| *n > 0)
                    .map(|(w, n)| format!("{w} {n}"))
                    .collect();
                ui.monospace(format!(
                    "in flight: {}",
                    if busy.is_empty() {
                        "none".to_string()
                    } else {
                        busy.join(", ")
                    }
                ));
                for (name, t) in &perf.timers {
                    ui.monospace(format!(
                        "{name}: last {:.2} avg {:.2} max {:.2} ms (n={})",
                        t.last_ms, t.avg_ms, t.max_ms, t.count
                    ));
                }
            });
        });
}

pub fn collect_inflight(st: &mut crate::state::AppState) {
    let saves = st
        .tabs
        .tabs
        .iter()
        .filter(|t| st.docs.is_saving(&t.path))
        .count();
    let search = usize::from(!st.ui.search.query.is_empty() && !st.ui.search.status_finished());
    let loads = usize::from(st.is_active_tab_loading()) + usize::from(!st.docs.prefetch.is_idle());
    let reloads = st.docs.reloading();
    #[cfg(feature = "typst")]
    let typst = usize::from(st.typst.warming().is_some());
    #[cfg(feature = "typst")]
    let compiles = st.typst.compiles_pending();
    #[cfg(feature = "typst")]
    let maths = st.typst.maths_pending();
    #[cfg(not(feature = "typst"))]
    let (typst, compiles, maths) = (0, 0, 0);
    let code_hl = crate::preview::markdown::codehl::SyntectHighlighter::shared(&st.waker);
    let syntax = usize::from(code_hl.is_loading());
    let code_runs = code_hl.in_flight();
    let fonts = usize::from(
        st.ui
            .fonts_loading
            .load(std::sync::atomic::Ordering::Acquire),
    );
    #[cfg(all(feature = "excalidraw", feature = "typst"))]
    let drawings = st.ui.excalidraw_preview.in_flight() + st.ui.to_math.in_flight();
    #[cfg(all(
        any(feature = "excalidraw", feature = "svg"),
        not(all(feature = "excalidraw", feature = "typst"))
    ))]
    let drawings = st.ui.excalidraw_preview.in_flight();
    #[cfg(not(any(feature = "excalidraw", feature = "svg")))]
    let drawings = 0;
    #[cfg(feature = "pdf-view")]
    let pdfs = st.ui.pdf_preview.in_flight();
    #[cfg(not(feature = "pdf-view"))]
    let pdfs = 0;
    let decodes = st.ui.image_preview.in_flight()
        + drawings
        + pdfs
        + st.ui.md_preview.in_flight_decodes()
        + st.ui.newtab.in_flight_decodes();
    let md_parses = st.ui.md_preview.in_flight_parses();
    let git_scans = st.modules.in_flight();
    #[cfg(feature = "graph")]
    let graph = usize::from(st.ui.graph.busy());
    #[cfg(not(feature = "graph"))]
    let graph = 0;
    st.perf.inflight = vec![
        ("open/prefetch loads", loads),
        ("reload reads", reloads),
        ("saves", saves),
        ("index scans", usize::from(st.indexer.status().scanning)),
        ("search", search),
        ("link opens", usize::from(st.pending_link.is_some())),
        ("typst warm-up", typst),
        ("typst compiles", compiles),
        ("formulas", maths),
        ("syntax load", syntax),
        ("code highlights", code_runs),
        ("system fonts", fonts),
        ("image/mermaid decodes", decodes),
        ("md parses", md_parses),
        ("git scans", git_scans),
        ("graph layout", graph),
        ("undo history loads", st.docs.undo_loads_pending()),
        (
            "file history",
            usize::from(
                st.journal.state == iron_sheets_app_core::change_history::LoadState::Loading,
            ) + st.journal.restoring
                + st.journal.planning,
        ),
    ];
    #[cfg(feature = "office")]
    st.perf
        .inflight
        .push(("spreadsheet loads", st.ui.sheets.in_flight()));
}
