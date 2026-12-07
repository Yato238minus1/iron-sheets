use crate::common::*;
use egui::{Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;

type H = egui_kittest::Harness<'static, Slot>;

fn note() -> String {
    let mut s = String::new();
    for i in 0..400 {
        s.push_str(&format!("## Heading {i}\n\n"));
        for w in 0..20 + (i * 37) % 160 {
            s.push_str(&format!("word{w} "));
        }
        s.push_str("\n\n");
        if i % 3 == 0 {
            s.push_str("```rust\n");
            for l in 0..(i % 9 + 2) {
                s.push_str(&format!("let x{l} = {l};\n"));
            }
            s.push_str("```\n\n");
        }
        if i % 4 == 1 {
            s.push_str("- one\n- two\n  - three\n\n> a quote line\n\n");
        }
    }
    s
}

fn open(view: ViewMode) -> (Fx, H) {
    let fx = Fx::new();
    let p = fx.notes().join("Long.md");
    std::fs::write(&p, note()).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 1.0 / 60.0);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(view));
    settle(&mut h);
    (fx, h)
}

fn offset(h: &mut H) -> (f32, f32, f32) {
    let s = &h
        .state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll;
    (s.force.unwrap_or(s.offset), s.content_h, s.viewport_h)
}

fn wheel(h: &mut H, at: Pos2, dy: f32) {
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
}

fn to_bottom(h: &mut H, at: Pos2) {
    for _ in 0..40 {
        wheel(h, at, -100_000.0);
        h.step();
    }
    settle(h);
    for _ in 0..30 {
        h.step();
    }
}

fn press(h: &mut H, at: Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn drag_up(view: ViewMode, name: &str) {
    let (_fx, mut h) = open(view);
    let pane = h
        .get_by_role(egui::accesskit::Role::MultilineTextInput)
        .rect();
    to_bottom(&mut h, pane.center());
    let (off0, content, vh) = offset(&mut h);
    assert!(off0 > 1000.0, "scrolled to the bottom: {off0} of {content}");
    let thumb_h = (vh * vh / content).max(18.0);
    let x = pane.right() - 6.0;
    let top = pane.top() + vh - thumb_h / 2.0 - 2.0;
    h.event(egui::Event::PointerMoved(pos2(x, top)));
    h.step();
    press(&mut h, pos2(x, top), true);
    let mut offs = vec![];
    let mut y = top;
    for k in 0..60 {
        y = top - vh * 0.5 * (k + 1) as f32 / 60.0;
        h.event(egui::Event::PointerMoved(pos2(x, y)));
        h.step();
        offs.push(offset(&mut h).0);
        if k == 30 {
            shot(&mut h, &format!("{name}_mid"));
        }
    }
    let last = offset(&mut h).0;
    press(&mut h, pos2(x, y), false);
    for _ in 0..30 {
        h.step();
    }
    let after = offset(&mut h).0;
    shot(&mut h, &format!("{name}_after"));
    eprintln!("{name}: pane {pane:?} off0 {off0} offsets {offs:?} last {last} after {after}");
    for w in offs.windows(2) {
        assert!(
            w[1] <= w[0] + 1.0,
            "{name}: the offset moves up while the thumb is dragged up: {offs:?}"
        );
    }
    assert!(
        off0 - last > vh,
        "{name}: the drag moved the view up: {off0} -> {last}"
    );
    assert!(
        (after - last).abs() < vh / 2.0,
        "{name}: no jump after release: {last} -> {after}"
    );
}

#[test]
fn scrollbar_drag_up_source() {
    drag_up(ViewMode::Source, "scroll_up_source");
}

#[test]
fn scrollbar_drag_up_split() {
    drag_up(ViewMode::Split, "scroll_up_split");
}

fn wheel_up(view: ViewMode, name: &str) {
    let (_fx, mut h) = open(view);
    let pane = h
        .get_by_role(egui::accesskit::Role::MultilineTextInput)
        .rect();
    to_bottom(&mut h, pane.center());
    let (off0, _, vh) = offset(&mut h);
    let mut offs = vec![off0];
    for _ in 0..60 {
        wheel(&mut h, pane.center(), 120.0);
        h.step();
        offs.push(offset(&mut h).0);
    }
    for _ in 0..30 {
        h.step();
    }
    let after = offset(&mut h).0;
    eprintln!("{name}: offsets {offs:?} after {after}");
    let stuck = offs.windows(2).filter(|w| w[1] >= w[0] - 0.5).count();
    assert!(
        stuck < 10,
        "{name}: the wheel keeps moving the view up: {offs:?}"
    );
    assert!(
        off0 - after > vh,
        "{name}: the wheel moved the view up: {off0} -> {after}"
    );
}

#[test]
fn wheel_up_source() {
    wheel_up(ViewMode::Source, "wheel_up_source");
}

#[test]
fn wheel_up_split() {
    wheel_up(ViewMode::Split, "wheel_up_split");
}
