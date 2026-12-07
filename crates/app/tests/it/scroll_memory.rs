use crate::common::*;
use egui::Event;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::path::{Path, PathBuf};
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

fn open(h: &mut H, path: &Path) {
    st(h).commands.push(Command::OpenPath {
        path: path.to_path_buf(),
        new_tab: false,
        line: None,
    });
    steps(h, 1500);
}

fn top_line(h: &mut H, preview: bool) -> f32 {
    let t = st(h).tabs.active_tab().expect("tab");
    let p = if preview {
        &t.preview_scroll
    } else {
        &t.editor_scroll
    };
    assert!(!p.map.is_empty(), "pane has a line map");
    p.map.line_for_y(p.offset)
}

fn press_back(h: &mut H) {
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: egui::pos2(300.0, 300.0),
            button: egui::PointerButton::Extra1,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    steps(h, 1500);
}

fn fixture(view: ViewMode, typ: bool) -> (Fx, H, PathBuf, PathBuf) {
    let fx = Fx::new();
    std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png")).expect("copy");
    let mut text = String::new();
    for i in 0..120 {
        if typ {
            text.push_str(&format!("= Part {i}\n\nSome words for part {i}.\n\n"));
            continue;
        }
        text.push_str(&format!("## Part {i}\n\nSome words for part {i}.\n\n"));
        if i % 6 == 0 {
            text.push_str("![[pic.png]]\n\n");
        }
    }
    let a = fx.notes().join(if typ { "Long.typ" } else { "Long.md" });
    let b = fx.notes().join("Other.md");
    std::fs::write(&a, text).expect("write a");
    std::fs::write(&b, "# Other\n\nshort\n").expect("write b");
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.default_view = view;
    let mut h = harness(opts);
    h.set_size(egui::vec2(1100.0, 700.0));
    open(&mut h, &a);
    (fx, h, a, b)
}

fn scroll_down(h: &mut H, x: f32) {
    h.event(Event::PointerMoved(egui::pos2(x, 400.0)));
    h.step();
    for _ in 0..6 {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -700.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        h.step();
    }
    h.event(Event::PointerMoved(egui::pos2(x, 690.0)));
    steps(h, 800);
}

fn returns_to_the_same_place(view: ViewMode, x: f32, name: &str) {
    comes_back(view, x, name, false);
}

fn comes_back(view: ViewMode, x: f32, name: &str, typ: bool) {
    let (_fx, mut h, a, b) = fixture(view, typ);
    let preview = view == ViewMode::Preview;
    scroll_down(&mut h, x);
    let left = top_line(&mut h, preview);
    let left_preview = (view == ViewMode::Split).then(|| top_line(&mut h, true));
    shot(&mut h, &format!("scroll-memory-{name}-left"));
    assert!(
        left > 20.0,
        "{name}: scrolled into the note, top line {left}"
    );
    open(&mut h, &b);
    open(&mut h, &a);
    let back = top_line(&mut h, preview);
    shot(&mut h, &format!("scroll-memory-{name}-link"));
    assert!(
        (back - left).abs() < 1.5,
        "{name}: link back shows line {back}, left at {left}"
    );
    if let Some(lp) = left_preview {
        let bp = top_line(&mut h, true);
        assert!(
            (bp - lp).abs() < 1.5,
            "{name}: preview back at line {bp}, left at {lp}"
        );
    }
    open(&mut h, &b);
    st(&mut h).commands.push(Command::HistoryBack);
    steps(&mut h, 1500);
    assert_eq!(st(&mut h).tabs.active_path(), Some(a.as_path()));
    let hist = top_line(&mut h, preview);
    assert!(
        (hist - left).abs() < 1.5,
        "{name}: Back shows line {hist}, left at {left}"
    );
    open(&mut h, &b);
    press_back(&mut h);
    assert_eq!(st(&mut h).tabs.active_path(), Some(a.as_path()));
    let mouse = top_line(&mut h, preview);
    shot(&mut h, &format!("scroll-memory-{name}-mouse-back"));
    assert!(
        (mouse - left).abs() < 1.5,
        "{name}: mouse Back shows line {mouse}, left at {left}"
    );
    if let Some(lp) = left_preview {
        let bp = top_line(&mut h, true);
        assert!(
            (bp - lp).abs() < 1.5,
            "{name}: preview after mouse Back at line {bp}, left at {lp}"
        );
    }
}

#[test]
fn a_note_reopens_where_it_was_left_in_source_view() {
    returns_to_the_same_place(ViewMode::Source, 700.0, "source");
}

#[test]
fn a_note_reopens_where_it_was_left_in_split_view() {
    returns_to_the_same_place(ViewMode::Split, 450.0, "split");
}

#[test]
fn a_note_reopens_where_it_was_left_in_preview_view() {
    returns_to_the_same_place(ViewMode::Preview, 700.0, "preview");
}

#[test]
fn a_typst_note_comes_back_where_it_was_left_in_split_view() {
    comes_back(ViewMode::Split, 450.0, "typ-split", true);
}

#[test]
fn a_typst_note_comes_back_where_it_was_left_in_preview_view() {
    comes_back(ViewMode::Preview, 700.0, "typ-preview", true);
}
