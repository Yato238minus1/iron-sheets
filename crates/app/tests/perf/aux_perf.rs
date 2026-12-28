use crate::common::*;
use crate::general::{quiet, stats};
use egui::Event;
use iron_sheets::command::Command;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

type H = egui_kittest::Harness<'static, Slot>;

fn native(ctx: &egui::Context, aux_runs: Rc<Cell<usize>>) {
    ctx.set_embed_viewports(false);
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut vp| {
        aux_runs.set(aux_runs.get() + 1);
        let input = aux_input(vp.ids.this, ctx.input(|i| i.time));
        let mut out = ctx.run_ui(input, |ui| (vp.viewport_ui_cb)(ui));
        out.textures_delta.clear();
        let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
    });
}

fn aux_input(id: egui::ViewportId, time: f64) -> egui::RawInput {
    egui::RawInput {
        viewport_id: id,
        viewports: std::iter::once((id, egui::ViewportInfo::default())).collect(),
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(760.0, 560.0),
        )),
        time: Some(time),
        ..Default::default()
    }
}

struct Frame {
    main: Duration,
    aux: Option<Duration>,
    cb: Option<std::sync::Arc<egui::DeferredViewportUiCallback>>,
}

fn frame(h: &mut H, events: Vec<Event>) -> Frame {
    let ctx = h.ctx.clone();
    ctx.disable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1100.0, 720.0),
        )),
        events,
        predicted_dt: 1.0 / 60.0,
        ..Default::default()
    };
    let slot = h.state_mut();
    let t = Instant::now();
    let mut out = ctx.run_ui(input, |ui| slot.app().frame(ui));
    let _ = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
    let main = t.elapsed();
    out.textures_delta.clear();
    let vid = iron_sheets::aux_window::viewport_id("settings");
    let cb = out
        .viewport_output
        .get(&vid)
        .and_then(|v| v.viewport_ui_cb.clone());
    let due: Vec<_> = out
        .viewport_output
        .iter()
        .filter(|(_, v)| v.repaint_delay == Duration::ZERO)
        .filter_map(|(id, v)| Some((*id, v.viewport_ui_cb.clone()?)))
        .collect();
    let aux = (!due.is_empty()).then(|| {
        let t = Instant::now();
        for (id, cb) in due {
            let out = run_deferred(h, &cb, aux_input(id, ctx.input(|i| i.time)));
            let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
        }
        t.elapsed()
    });
    ctx.enable_accesskit();
    Frame { main, aux, cb }
}

fn report(mode: &str, what: &str, frames: Vec<Frame>, imm: usize) {
    let n = frames.len();
    let deferred: Vec<Duration> = frames.iter().filter_map(|f| f.aux).collect();
    let aux = (imm + deferred.len()) as f32 / n as f32;
    let aux_ms = if deferred.is_empty() {
        String::new()
    } else {
        format!(" (deferred pass {})", stats(deferred))
    };
    println!(
        "{mode}: {what} main frame {}; aux passes per main frame {aux:.2}{aux_ms}",
        stats(frames.into_iter().map(|f| f.main).collect()),
    );
}

#[test]
fn settings_window_cost_per_main_frame() {
    for mode in ["closed", "embedded", "native"] {
        let fx = Fx::new();
        let mut h = harness(fx.opts(vec![fx.notes()]));
        let runs = Rc::new(Cell::new(0));
        if mode == "native" {
            native(&h.ctx, runs.clone());
        }
        let p = fx.notes().join("Welcome.md");
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        settle(&mut h);
        if mode != "closed" {
            h.state_mut()
                .app()
                .state
                .commands
                .push(Command::OpenSettings);
        }
        for _ in 0..20 {
            frame(&mut h, vec![]);
        }
        quiet(&mut h);
        let r0 = runs.get();
        let idle: Vec<_> = (0..200).map(|_| frame(&mut h, vec![])).collect();
        let r1 = runs.get();
        report(&format!("settings {mode}"), "idle", idle, r1 - r0);
        let moves: Vec<_> = (0..200)
            .map(|i| {
                let pos = egui::pos2(300.0 + (i % 50) as f32, 300.0);
                frame(&mut h, vec![Event::PointerMoved(pos)])
            })
            .collect();
        let r2 = runs.get();
        report(&format!("settings {mode}"), "pointer-move", moves, r2 - r1);
        if mode == "embedded" {
            continue;
        }
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(0..0);
        }
        quiet(&mut h);
        let len = |h: &mut H| {
            let st = &h.state_mut().app().state;
            st.tabs
                .active_path()
                .and_then(|p| st.docs.get(p))
                .map_or(0, |d| d.text.len())
        };
        let l0 = len(&mut h);
        let r3 = runs.get();
        let keys: Vec<_> = (0..200)
            .map(|_| frame(&mut h, vec![Event::Text("a".into())]))
            .collect();
        let r4 = runs.get();
        assert!(
            len(&mut h) >= l0 + 200,
            "{mode}: the keys reached the editor"
        );
        report(&format!("settings {mode}"), "keystroke", keys, r4 - r3);
        if mode == "native" {
            let vid = iron_sheets::aux_window::viewport_id("settings");
            let cb = frame(&mut h, vec![])
                .cb
                .expect("deferred Settings viewport");
            let ctx = h.ctx.clone();
            let own: Vec<_> = (0..100)
                .map(|i| {
                    let mut input = aux_input(vid, ctx.input(|i| i.time));
                    input.events = vec![Event::PointerMoved(egui::pos2(300.0, 100.0 + i as f32))];
                    let t = Instant::now();
                    let mut out = ctx.run_ui(input, |ui| cb(ui));
                    out.textures_delta.clear();
                    let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
                    t.elapsed()
                })
                .collect();
            println!(
                "settings native: Settings pass on its own input {}",
                stats(own)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn settings_sections_cost_and_idle_repaints() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::OpenSettings);
    settle(&mut h);
    for s in iron_sheets::settings::Section::ALL {
        h.state_mut().app().state.settings.section = s;
        settle(&mut h);
        quiet(&mut h);
        let idle: Vec<_> = (0..100).map(|_| frame(&mut h, vec![]).main).collect();
        h.step();
        h.step();
        let delay = h
            .output()
            .viewport_output
            .values()
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX);
        println!(
            "settings {s:?}: idle main frame {}; next repaint in {delay:?}",
            stats(idle)
        );
    }
    for q in ["e", "font size", "nothing like this"] {
        h.state_mut().app().state.settings.search = q.into();
        settle(&mut h);
        quiet(&mut h);
        let idle: Vec<_> = (0..200).map(|_| frame(&mut h, vec![]).main).collect();
        println!("settings search {q:?}: main frame {}", stats(idle));
    }
}

fn step_until(h: &mut H, what: &str, cond: impl Fn(&mut H) -> bool) {
    for _ in wait_frames() {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out: {what}");
}

fn hit(h: &mut H, label: &str) -> Option<egui::Rect> {
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, l)| l == label)
        .map(|(r, _)| *r)
}

fn click(h: &mut H, pos: egui::Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

fn open_viewer(h: &mut H, label: &str) {
    step_until(h, label, |h| hit(h, label).is_some());
    let r = hit(h, label).expect("painted");
    h.event(Event::PointerMoved(r.center()));
    step_until(h, "view buttons", |h| hit(h, "view-window").is_some());
    let b = hit(h, "view-window").expect("button");
    click(h, b.center());
}

#[test]
fn viewer_and_tab_windows_cost_per_main_frame() {
    use iron_sheets_app_core::layout::DockOp;
    for kind in ["closed", "image", "diagram", "tab"] {
        if kind == "diagram" && !cfg!(feature = "mermaid") {
            continue;
        }
        let fx = Fx::new();
        std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png")).expect("copy");
        let p = fx.notes().join("Host.md");
        std::fs::write(
            &p,
            "# T\n\n![[pic.png]]\n\n```mermaid\nflowchart LR\n  A[Start] --> B[Docs]\n```\n\nafter\n",
        )
        .expect("write");
        let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
        let open = |h: &mut H, path: std::path::PathBuf, new_tab: bool| {
            h.state_mut().app().state.commands.push(Command::OpenPath {
                path,
                new_tab,
                line: None,
            });
            settle(h);
        };
        open(&mut h, p.clone(), true);
        if kind == "tab" {
            host_windows(&mut h);
            open(&mut h, fx.notes().join("Ideas.md"), true);
            h.state_mut()
                .app()
                .state
                .commands
                .push(Command::Dock(DockOp::NewWindow));
            for _ in 0..10 {
                frame(&mut h, vec![]);
            }
            open(&mut h, p, false);
            let st = &h.state_mut().app().state;
            let area = |id| st.ui.dock.layout.area_of(id);
            let ids: Vec<_> = st.tabs.tabs.iter().map(|t| t.id).collect();
            assert!(
                ids.iter()
                    .any(|&t| area(t).is_some_and(iron_sheets_app_core::layout::Area::is_window))
            );
            assert!(
                st.tabs
                    .active_tab()
                    .is_some_and(|t| area(t.id) == Some(iron_sheets_app_core::layout::Area::Main)),
                "the note stays in the main window"
            );
        }
        step_until(&mut h, "image", |h| hit(h, "image").is_some());
        if cfg!(feature = "mermaid") {
            step_until(&mut h, "diagram", |h| hit(h, "diagram").is_some());
        }
        match kind {
            "image" => open_viewer(&mut h, "image"),
            "diagram" => open_viewer(&mut h, "diagram"),
            _ => {}
        }
        settle(&mut h);
        let prev = &h.state_mut().app().state.ui.md_preview;
        assert_eq!(prev.image_win.is_some(), kind == "image", "{kind}");
        assert_eq!(prev.diagram_win.is_some(), kind == "diagram", "{kind}");
        let runs = Rc::new(Cell::new(0));
        native(&h.ctx, runs.clone());
        for _ in 0..20 {
            frame(&mut h, vec![]);
        }
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(0..0);
        }
        quiet(&mut h);
        let r0 = runs.get();
        let idle: Vec<_> = (0..200).map(|_| frame(&mut h, vec![])).collect();
        let r1 = runs.get();
        report(kind, "idle", idle, r1 - r0);
        let moves: Vec<_> = (0..200)
            .map(|i| {
                let pos = egui::pos2(200.0 + (i % 50) as f32, 300.0);
                frame(&mut h, vec![Event::PointerMoved(pos)])
            })
            .collect();
        let r2 = runs.get();
        report(kind, "pointer-move", moves, r2 - r1);
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(0..0);
        }
        quiet(&mut h);
        let r3 = runs.get();
        let keys: Vec<_> = (0..200)
            .map(|_| frame(&mut h, vec![Event::Text("a".into())]))
            .collect();
        let r4 = runs.get();
        if kind == "tab" {
            let passes = keys.iter().filter(|f| f.aux.is_some()).count();
            assert!(
                r4 == r3 && passes < 50,
                "tab: typing in the main window repaints the tab window only for worker results ({passes} of 200)"
            );
        } else {
            assert!(
                r4 == r3 && keys.iter().all(|f| f.aux.is_none()),
                "{kind}: typing in the main window runs no window pass"
            );
        }
        report(kind, "keystroke", keys, r4 - r3);
        let st = &h.state_mut().app().state;
        let typed = st
            .tabs
            .active_path()
            .and_then(|p| st.docs.get(p))
            .map_or(0, |d| d.text.matches('a').count());
        assert!(
            typed >= 200,
            "{kind}: the keys reached the editor ({typed})"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn settings_changed_only_frame_cost() {
    for changed_only in [false, true] {
        let fx = Fx::new();
        let mut h = harness(fx.opts(vec![fx.notes()]));
        {
            let st = &mut h.state_mut().app().state;
            st.config.caret_trail_opacity = 0.9;
            st.commands.push(Command::OpenSettings);
        }
        for _ in 0..20 {
            frame(&mut h, vec![]);
        }
        h.state_mut().app().state.settings.changed_only = changed_only;
        for _ in 0..20 {
            frame(&mut h, vec![]);
        }
        quiet(&mut h);
        let moves: Vec<_> = (0..200)
            .map(|i| {
                let pos = egui::pos2(300.0 + (i % 50) as f32, 300.0);
                frame(&mut h, vec![Event::PointerMoved(pos)])
            })
            .collect();
        report(
            &format!("settings changed_only={changed_only}"),
            "pointer-move",
            moves,
            0,
        );
    }
}
