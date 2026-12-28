use crate::common::*;
use crate::general::{frame, stats};
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

#[test]
fn d2_animated_edges_frame_time_shown_and_scrolled_away() {
    let fx = Fx::new();
    let chain: String = (0..12)
        .map(|i| format!("n{i} -> n{}: {{style.animated: true}}\n", i + 1))
        .collect();
    let filler: String = (0..150).map(|i| format!("line {i}\n\n")).collect();
    let p = fx.notes().join("anim.md");
    std::fs::write(&p, format!("# A\n\n```d2\n{chain}```\n\n{filler}")).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.render_d2 = true;
    o.config.d2_autoplay = true;
    let mut h = harness(o);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let t = Instant::now();
    let shown = |h: &mut crate::common::Slot| {
        let hits = &h.app().state.ui.md_preview.hits;
        hits.iter().any(|(_, l)| l == "diagram") && hits.iter().any(|(_, l)| l == "diagram-text")
    };
    while !shown(h.state_mut()) && t.elapsed() < Duration::from_secs(60) {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(shown(h.state_mut()), "the diagram renders");
    let animating = |h: &egui_kittest::Harness<'static, Slot>| {
        h.ctx
            .repaint_causes()
            .iter()
            .any(|c| c.file.ends_with("play.rs") || c.file.ends_with("platform_egui.rs"))
    };
    let mut on = Vec::new();
    let mut moved = false;
    for _ in 0..60 {
        on.push(frame(&mut h, vec![]));
        moved |= animating(&h);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(moved, "the edges move");
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .preview_scroll
        .force = Some(1.0e6);
    for _ in 0..10 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!shown(h.state_mut()), "scrolled away");
    let mut off = Vec::new();
    for _ in 0..60 {
        off.push(frame(&mut h, vec![]));
    }
    assert!(
        !animating(&h),
        "no animation repaints off screen: {:?}",
        h.ctx.repaint_causes()
    );
    eprintln!(
        "[d2, 12 animated edges, preview] frame shown {}; scrolled away {}",
        stats(on),
        stats(off)
    );
}

fn live_frames(note: &str, file: &str) -> Vec<Duration> {
    let fx = Fx::new();
    let p = fx.notes().join("live.md");
    std::fs::write(&p, note).expect("write");
    std::fs::write(fx.notes().join("anim.d2"), file).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.render_d2 = true;
    o.config.d2_autoplay = true;
    let mut h = harness(o);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Live));
    let t = Instant::now();
    let shown = |h: &mut crate::common::Slot| h.app().state.ui.editor.live_painted == 1;
    while !shown(h.state_mut()) && t.elapsed() < Duration::from_secs(60) {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(shown(h.state_mut()), "the diagram renders");
    (0..120)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(5));
            frame(&mut h, vec![])
        })
        .collect()
}

#[test]
fn d2_live_view_frame_time_of_a_fence_and_of_a_file() {
    let chain: String = (0..12)
        .map(|i| format!("n{i} -> n{}: {{style.animated: true}}\n", i + 1))
        .collect();
    let fence = live_frames(&format!("intro\n\n```d2\n{chain}```\n"), "x");
    let file = live_frames("intro\n\n![[anim.d2]]\n", &chain);
    let long = format!("{chain}{}", "# a comment that is not drawn\n".repeat(1900));
    let long = live_frames("intro\n\n![[anim.d2]]\n", &long);
    eprintln!(
        "[d2, 12 animated edges, Live] fence {}; file {}; file of 58 kB {}",
        stats(fence),
        stats(file),
        stats(long)
    );
}

fn icon_frames(animations: bool) -> Vec<Duration> {
    let fx = Fx::new();
    let p = fx.notes().join("icons.md");
    std::fs::write(
        &p,
        "# I\n\n```d2\ndirection: right\napi: Pricing API\ncache: \"Price cache\\n200 ms\" {width: 120}\ndb: \"Catalog DB\\n1200 ms\" {width: 120}\napi -> db: {icon.style.animated: 1200ms}\napi -> cache: {icon.style.animated: 200ms}\n```\n",
    )
    .expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.render_d2 = true;
    o.config.d2_autoplay = true;
    o.config.animations = animations;
    let mut h = harness(o);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let t = Instant::now();
    let shown = |h: &mut crate::common::Slot| {
        h.app()
            .state
            .ui
            .md_preview
            .hits
            .iter()
            .any(|(_, l)| l == "diagram-text")
    };
    while !shown(h.state_mut()) && t.elapsed() < Duration::from_secs(60) {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(shown(h.state_mut()), "the diagram renders");
    for _ in 0..10 {
        frame(&mut h, vec![]);
    }
    (0..120)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(5));
            frame(&mut h, vec![])
        })
        .collect()
}

#[test]
fn d2_two_moving_icons_frame_time() {
    let still = icon_frames(false);
    let moving = icon_frames(true);
    eprintln!(
        "[d2, 2 moving icons, preview] animations off {}; on {}",
        stats(still),
        stats(moving)
    );
}

#[test]
fn d2_tour_with_transitions_frame_time_playing_and_paused() {
    let steps: String = (0..10)
        .map(|i| format!("  {i}: {{ n{i} -> n{} }}\n", i + 1))
        .collect();
    let note = format!(
        "```d2\nvars: {{d2-config: {{animate-interval: 1000; animate-duration: 500}}}}\nstart\nsteps: {{\n{steps}}}\n```\n"
    );
    let fx = Fx::new();
    let p = fx.notes().join("tour.md");
    std::fs::write(&p, note).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.render_d2 = true;
    o.config.d2_autoplay = true;
    let mut h = harness(o);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let t = Instant::now();
    let bar = |h: &mut crate::common::Slot| {
        let hits = &h.app().state.ui.md_preview.hits;
        hits.iter().any(|(_, l)| l == "diagram-scrub")
    };
    while !bar(h.state_mut()) && t.elapsed() < Duration::from_secs(60) {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(bar(h.state_mut()), "the tour plays");
    let run = |h: &mut egui_kittest::Harness<'static, Slot>| -> Vec<Duration> {
        (0..240)
            .map(|_| {
                std::thread::sleep(Duration::from_millis(5));
                frame(h, vec![])
            })
            .collect()
    };
    let playing = run(&mut h);
    let hits = &h.state_mut().app().state.ui.md_preview.hits;
    let pause = hits.iter().find(|(_, l)| l == "diagram-board-play");
    let pos = pause.map(|(r, _)| r.center()).expect("pause");
    frame(&mut h, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let click = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut h, vec![click]);
    }
    let paused = run(&mut h);
    eprintln!(
        "[d2, tour of 11 boards, preview] playing {}; paused {}",
        stats(playing),
        stats(paused)
    );
}
