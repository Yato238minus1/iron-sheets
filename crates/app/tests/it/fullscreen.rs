use crate::common::*;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

fn note() -> String {
    let mut s = String::new();
    for i in 0..300 {
        s.push_str(&format!(
            "## Section {i}\n\nParagraph {i}: Lorem ipsum dolor sit amet, **consectetur** adipiscing elit, sed do eiusmod tempor [[Ideas]] and `code` with some more words to wrap.\n\n- item one {i}\n- [ ] task {i}\n\n> quote {i}\n\n"
        ));
    }
    s
}

fn diff(a: &image::RgbaImage, b: &image::RgbaImage) -> (usize, [u32; 4]) {
    let mut bb = [u32::MAX, u32::MAX, 0, 0];
    let mut n = 0;
    for (x, y, p) in a.enumerate_pixels() {
        if b.get_pixel(x, y) != p {
            n += 1;
            bb = [bb[0].min(x), bb[1].min(y), bb[2].max(x), bb[3].max(y)];
        }
    }
    (n, bb)
}

#[test]
fn a_preview_dragged_to_a_width_ends_up_as_one_opened_at_that_width() {
    let fx = Fx::new();
    let p = fx.notes().join("Long.md");
    std::fs::write(&p, note()).expect("write");
    let open = |size: egui::Vec2| {
        let mut h = harness(fx.opts(vec![fx.notes()]));
        h.set_size(size);
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
        settle(&mut h);
        h
    };
    let height = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let t0 = Instant::now();
        let mut quiet = Instant::now();
        while quiet.elapsed() < Duration::from_millis(400) {
            h.step();
            if h.state_mut().app().state.ui.md_preview.unlaid > 0 {
                quiet = Instant::now();
            }
            assert!(t0.elapsed() < Duration::from_secs(60), "never laid out");
        }
        let st = &h.state_mut().app().state;
        st.tabs.active_tab().expect("tab").preview_scroll.content_h
    };
    let narrow = height(&mut open(egui::vec2(700.0, 720.0)));
    let mut h = open(egui::vec2(1000.0, 720.0));
    let wide = height(&mut h);
    assert!(narrow > wide + 1000.0, "{narrow} {wide}");
    for (from, to, want) in [(1000.0, 700.0, narrow), (700.0, 1000.0, wide)] {
        for k in 1..=30 {
            let w = from + (to - from) * k as f32 / 30.0;
            h.set_size(egui::vec2(w, 720.0));
            h.step();
        }
        let got = height(&mut h);
        assert!((got - want).abs() < 1.0, "{got} {want}");
    }
}

fn resize(view: ViewMode, wheel: bool, laid_out: bool) -> (usize, Vec<String>) {
    let fx = Fx::new();
    let p = fx.notes().join("Long.md");
    std::fs::write(&p, note()).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 1.0 / 60.0);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: Some(400),
    });
    st.commands.push(Command::SetViewMode(view));
    let steps = if laid_out { 60 } else { 12 };
    for _ in 0..steps {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    if laid_out {
        settle(&mut h);
    }
    if view == ViewMode::Preview {
        let t = h.state_mut().app().state.tabs.active_tab_mut();
        t.expect("tab").preview_scroll.force = Some(9000.0);
        h.step();
    }
    if wheel {
        h.event(egui::Event::PointerMoved(egui::pos2(500.0, 300.0)));
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, -3.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        for _ in 0..60 {
            h.step();
        }
        settle(&mut h);
    }
    h.set_size(egui::vec2(1600.0, 1000.0));
    let mut log = Vec::new();
    let mut prev: Option<image::RgbaImage> = None;
    let mut last_change = 0;
    for f in 0..1000 {
        let t = Instant::now();
        h.step();
        let unlaid = h.state_mut().app().state.ui.md_preview.unlaid;
        let ms = t.elapsed().as_secs_f32() * 1e3;
        std::thread::sleep(Duration::from_millis(5));
        let img = h.render().expect("render");
        let (d, bb) = prev.as_ref().map_or((0, [0; 4]), |p| diff(p, &img));
        if d > 1000 {
            last_change = f;
        }
        let sc = h
            .state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .map(|t| {
                let (e, p) = (&t.editor_scroll, &t.preview_scroll);
                format!(
                    "unlaid {unlaid} ed off {:.0} force {:?} follow {:?} | pv off {:.2} h {:.0} force {:?} follow {:?}",
                    e.offset, e.force, e.follow, p.offset, p.content_h, p.force, p.follow
                )
            })
            .unwrap_or_default();
        log.push(format!("{f}: {ms:.1} ms, {d} px changed in {bb:?} {sc}"));
        if f == 30 {
            shot(&mut h, &format!("fullscreen-{view:?}-{wheel}"));
        }
        prev = Some(img);
        if f >= 60 && unlaid == 0 {
            break;
        }
    }
    (last_change, log)
}

#[test]
fn fullscreen_resize_settles_in_a_few_frames() {
    let mut fails = Vec::new();
    for (view, wheel, laid_out) in [
        (ViewMode::Split, false, true),
        (ViewMode::Split, true, true),
        (ViewMode::Split, false, false),
        (ViewMode::Preview, false, false),
    ] {
        let (last, log) = resize(view, wheel, laid_out);
        println!(
            "{view:?}, wheel {wheel}, laid out {laid_out}:\n{}",
            log.join("\n")
        );
        if last > 3 {
            fails.push((view, wheel, laid_out, last));
        }
    }
    assert!(
        fails.is_empty(),
        "the window keeps changing after a resize: {fails:?}"
    );
}

#[test]
fn a_restored_split_tab_keeps_the_preview_on_the_editor_line() {
    let fx = Fx::new();
    let p = fx.notes().join("Long.md");
    std::fs::write(&p, note()).expect("write");
    let store = iron_sheets_core::workspace::WorkspaceStore::new(&fx.dirs());
    let mut ws = iron_sheets_core::workspace::Workspace::new("restored");
    ws.add_root(&fx.notes());
    ws.session.tabs = vec![iron_sheets_core::workspace::TabState {
        path: p,
        view: ViewMode::Split,
        scroll: 6000.0,
        cursor: note().find("Section 40\n").unwrap_or(0) as u32,
        split_ratio: 0.5,
        split_modes: (ViewMode::Source, ViewMode::Preview),
        ..Default::default()
    }];
    ws.session.active = Some(0);
    store.save(&ws).expect("save");
    let mut o = fx.opts(vec![]);
    o.workspace = Some("restored".into());
    let mut h = harness_dt(o, 1.0 / 60.0);
    for _ in 0..60 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut h);
    let st = &h.state_mut().app().state;
    let t = st.tabs.active_tab().expect("tab");
    let (e, pv) = (&t.editor_scroll, &t.preview_scroll);
    let (el, pl) = (e.map.line_for_y(e.offset), pv.map.line_for_y(pv.offset));
    assert!(el > 100.0, "the editor scroll was restored: line {el}");
    assert!(
        (el - pl).abs() < 6.0,
        "editor line {el}, preview line {pl}, follow {:?}",
        pv.follow
    );
}
