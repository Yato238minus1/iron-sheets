use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn steps(h: &mut H, ms: u64) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn note(tail: &str) -> String {
    let mut s = String::new();
    for i in 0..200 {
        s.push_str(&format!(
            "## Heading {i}\n\nParagraph {i} with a little text.\n\n- item a\n- item b\n\n"
        ));
    }
    s.push_str(tail);
    s
}

fn open(view: ViewMode, text: &str) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let path = fx.notes().join("Long.md");
    std::fs::write(&path, text).expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(egui::vec2(1100.0, 700.0));
    st(&mut h).commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h).commands.push(Command::SetViewMode(view));
    steps(&mut h, 800);
    wait_background_idle(&mut h);
    assert_eq!(st(&mut h).tabs.active_tab().expect("tab").view, view);
    (fx, h, path)
}

fn wheel_over(h: &mut H, x: f32, dy: f32) {
    h.event(Event::PointerMoved(egui::pos2(x, 400.0)));
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    steps(h, 600);
    wait_background_idle(h);
}

struct Caret {
    offset: f32,
    viewport: f32,
    top: f32,
    bottom: f32,
}

fn caret(h: &mut H, path: &std::path::Path) -> Caret {
    let s = st(h);
    let text = s.docs.get(path).expect("doc").text.clone();
    let t = s.tabs.active_tab().expect("tab");
    let at = t.cursor.clone().expect("caret").end.min(text.len());
    let line = text[..at].matches('\n').count() as f32;
    let m = &t.editor_scroll.map;
    Caret {
        offset: t.editor_scroll.offset,
        viewport: t.editor_scroll.viewport_h,
        top: m.y_for_line(line),
        bottom: m
            .y_for_line(line + 1.0)
            .max(m.y_for_line(line) + m.y_for_line(1.0) - m.y_for_line(0.0)),
    }
}

fn click_on_last_visible_line(h: &mut H) {
    let r = h.get_by_role(Role::MultilineTextInput).rect();
    let pos = egui::pos2(r.min.x + 200.0, r.max.y - 30.0);
    h.hover_at(pos);
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    steps(h, 300);
}

fn never_scrolls_back(what: &str, n: usize, start: f32, offs: &[f32]) {
    let mut prev = start;
    for (i, &o) in offs.iter().enumerate() {
        assert!(
            o >= prev - 1.0,
            "press {n}: {what} scrolled back at frame {i}: {prev} -> {o} ({offs:?})"
        );
        prev = o;
    }
}

fn new_paragraphs_reveal_without_overshoot(h: &mut H, path: &std::path::Path, presses: usize) {
    let pane = |h: &mut H| st(h).tabs.active_tab().expect("tab").preview_scroll.offset;
    for n in 0..presses {
        let (start, pstart) = (caret(h, path).offset, pane(h));
        h.key_press(Key::Enter);
        h.key_press(Key::Enter);
        h.event(Event::Text(format!("New paragraph {n} with some words.")));
        let (mut offs, mut poffs) = (Vec::new(), Vec::new());
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(500) {
            h.step();
            let c = caret(h, path);
            assert!(
                c.top >= c.offset - 0.5 && c.bottom <= c.offset + c.viewport + 0.5,
                "press {n}, frame {}: caret line {}..{} not inside the view {}..{}",
                offs.len(),
                c.top,
                c.bottom,
                c.offset,
                c.offset + c.viewport
            );
            offs.push(c.offset);
            poffs.push(pane(h));
            std::thread::sleep(Duration::from_millis(5));
        }
        never_scrolls_back("editor", n, start, &offs);
        never_scrolls_back("preview", n, pstart, &poffs);
    }
}

#[test]
fn enter_on_the_last_visible_line_after_scrolling_the_preview() {
    let (_fx, mut h, path) = open(ViewMode::Split, &note(""));
    assert!(st(&mut h).config.sync_scroll, "precondition: sync on");
    wheel_over(&mut h, 900.0, -4000.0);
    let off = caret(&mut h, &path).offset;
    assert!(
        off > 500.0,
        "precondition: the preview drove the editor to {off}"
    );
    click_on_last_visible_line(&mut h);
    new_paragraphs_reveal_without_overshoot(&mut h, &path, 8);
    shot(&mut h, "u7-split-enter");
}

fn enter_at_the_end(view: ViewMode, name: &str) {
    let (_fx, mut h, path) = open(view, &note(""));
    let len = st(&mut h).docs.get(&path).expect("doc").text.len();
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(len..len);
    steps(&mut h, 300);
    h.get_by_role(Role::MultilineTextInput).focus();
    steps(&mut h, 100);
    new_paragraphs_reveal_without_overshoot(&mut h, &path, 8);
    shot(&mut h, name);
}

#[test]
fn enter_at_the_end_in_source_view() {
    enter_at_the_end(ViewMode::Source, "u7-source-enter");
}

#[test]
fn enter_at_the_end_in_split_view() {
    enter_at_the_end(ViewMode::Split, "u7-split-end-enter");
}

#[test]
fn deleting_lines_while_the_preview_is_near_its_end_does_not_yank_the_editor() {
    let tail: String = (0..120)
        .map(|i| format!("[r{i}]: https://example.org/{i}\n"))
        .collect();
    let (_fx, mut h, path) = open(ViewMode::Split, &note(&tail));
    wheel_over(&mut h, 900.0, -40000.0);
    wheel_over(&mut h, 900.0, 250.0);
    let (eo, emax, po, pmax) = {
        let t = st(&mut h).tabs.active_tab().expect("tab");
        let (e, p) = (&t.editor_scroll, &t.preview_scroll);
        (e.offset, e.max_offset(), p.offset, p.max_offset())
    };
    assert!(
        po > pmax - 400.0 && po < pmax - 1.0 && eo < emax - 1000.0,
        "precondition: preview just above its end ({po} of {pmax}), editor well above its end ({eo} of {emax})"
    );
    click_on_last_visible_line(&mut h);
    let before = caret(&mut h, &path).offset;
    for _ in 0..24 {
        h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowUp);
    }
    h.key_press(Key::Backspace);
    let mut offs = Vec::new();
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(500) {
        h.step();
        offs.push(caret(&mut h, &path).offset);
        std::thread::sleep(Duration::from_millis(5));
    }
    shot(&mut h, "u7-shrink");
    for o in offs.iter().copied() {
        assert!(
            (o - before).abs() <= 400.0,
            "editor moved from {before}: {offs:?}"
        );
    }
}
