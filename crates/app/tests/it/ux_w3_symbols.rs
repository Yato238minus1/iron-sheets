use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

const DOC: &str = "#set page(width: 12cm, height: 7cm, margin: 1cm)\n= Page one\nSome text on the first page.\n\nMore text here.\n#pagebreak()\n= Page two\n$ sum_(i=1)^n i = (n(n+1))/2 $\n\nA paragraph.\n#pagebreak()\n= Page three\nLast page with *bold* and _italic_.\n";

fn wait(h: &mut H, secs: u64, mut f: impl FnMut(&mut H) -> bool) -> bool {
    let t0 = Instant::now();
    loop {
        h.step();
        if f(h) {
            return true;
        }
        if t0.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn setup() -> (Fx, H) {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Doc.typ"), DOC).expect("write doc");
    let h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    (fx, h)
}

fn open_doc(h: &mut H) {
    h.get_all_by_label("Doc.typ")
        .next()
        .expect("Doc.typ in tree")
        .click();
    settle(h);
}

fn drag(h: &mut H, pts: &[egui::Pos2]) {
    use egui::{Event, Modifiers, PointerButton};
    h.event(Event::PointerMoved(pts[0]));
    h.step();
    h.event(Event::PointerButton {
        pos: pts[0],
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for p in &pts[1..] {
        h.event(Event::PointerMoved(*p));
        h.step();
    }
    let last = *pts.last().expect("points");
    h.event(Event::PointerButton {
        pos: last,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    h.step();
}

fn line(a: egui::Pos2, b: egui::Pos2, n: usize) -> Vec<egui::Pos2> {
    (0..=n)
        .map(|i| a + (b - a) * (i as f32 / n as f32))
        .collect()
}

fn open_symbols(h: &mut H) -> egui::Rect {
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetSidebarView(
            iron_sheets::state::SidebarView::Symbols,
        ));
    assert!(
        wait(h, 120, |h| h
            .state_mut()
            .app()
            .state
            .ui
            .symbols
            .recognizer_ready()),
        "recognizer built"
    );
    settle(h);
    h.state_mut()
        .app()
        .state
        .ui
        .symbols
        .canvas_rect
        .expect("canvas drawn")
}

#[test]
fn symbol_insert_follows_typst_math_mode() {
    let fx = Fx::new();
    let src = "// costs $5\nText $ a  $ end\n";
    let path = fx.notes().join("Math.typ");
    std::fs::write(&path, src).expect("write doc");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.get_all_by_label("Math.typ")
        .next()
        .expect("Math.typ in tree")
        .click();
    settle(&mut h);
    open_symbols(&mut h);
    let insert_at = |h: &mut H, at: usize| -> String {
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.cursor = Some(at..at);
        }
        let doc = |h: &mut H| {
            h.state_mut()
                .app()
                .state
                .docs
                .get(&path)
                .expect("doc")
                .text
                .clone()
        };
        let before = doc(h);
        h.get_by_label("Search symbols by name").click();
        settle(h);
        h.get_by_label("Search symbols by name").type_text("arrow");
        settle(h);
        h.key_press(egui::Key::ArrowDown);
        settle(h);
        h.key_press(egui::Key::Enter);
        settle(h);
        let after = doc(h);
        h.state_mut().app().state.ui.symbols.query.clear();
        settle(h);
        assert_eq!(after[..at], before[..at], "{after:?}");
        assert!(after.ends_with(&before[at..]), "{after:?}");
        after[at..after.len() - (before.len() - at)].to_string()
    };
    let in_math = src.find("a  ").expect("formula") + 2;
    let got = insert_at(&mut h, in_math);
    assert!(
        got.starts_with("arrow") && !got.contains('#'),
        "in math: {got:?}"
    );
    let end = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&path)
        .expect("doc")
        .text
        .len()
        - 1;
    let got = insert_at(&mut h, end);
    assert!(got.starts_with("#sym.arrow"), "after the formula: {got:?}");
    shot(&mut h, "symbols_in_math");
}

#[test]
fn no_match_state_is_designed() {
    let (_fx, mut h) = setup();
    open_doc(&mut h);
    let r = open_symbols(&mut h);
    let mut pts = Vec::new();
    for i in 0..70 {
        let t = i as f32 * 0.45;
        let x =
            r.center().x + r.width() * 0.38 * (t * 1.7).sin() + r.width() * 0.08 * (t * 5.3).cos();
        let y = r.center().y
            + r.height() * 0.38 * (t * 2.3).cos()
            + r.height() * 0.08 * (t * 6.1).sin();
        pts.push(egui::pos2(x, y));
    }
    drag(&mut h, &pts);
    assert!(
        wait(&mut h, 20, |h| h
            .state_mut()
            .app()
            .state
            .ui
            .symbols
            .answered()),
        "recognizer answered scribble"
    );
    settle(&mut h);
    assert!(
        h.state_mut()
            .app()
            .state
            .ui
            .symbols
            .candidate_names()
            .is_empty(),
        "chaotic scribble must yield no candidates"
    );
    shot(&mut h, "ux-w3-06-symbols-no-match");
    assert!(
        h.query_by_label_contains("No match. Try drawing larger or adding strokes.")
            .is_some()
    );
    assert!(h.query_by_label_contains("Thinking").is_none());
}

#[test]
fn symbol_search_grid_keyboard_nav() {
    let (fx, mut h) = setup();
    open_doc(&mut h);
    open_symbols(&mut h);
    let search = h.get_by_label("Search symbols by name");
    search.click();
    settle(&mut h);
    h.get_by_label("Search symbols by name").type_text("arrow");
    settle(&mut h);
    let filtered = h.state_mut().app().state.ui.symbols.filtered_names();
    assert!(filtered.len() >= 3, "filtered={filtered:?}");
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    shot(&mut h, "ux-w3-08-symbols-grid-keyboard");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(
        h.state_mut().app().state.ui.symbols.query.is_empty(),
        "Escape clears symbol search query"
    );
    h.get_by_label("Search symbols by name").type_text("arrow");
    settle(&mut h);
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let path = fx.notes().join("Doc.typ");
    let t = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&path)
        .expect("doc")
        .text
        .clone();
    assert!(t.contains("#sym."), "expected inserted symbol in {t:?}");
}

#[test]
fn keyboard_selects_candidate_and_enter_inserts() {
    let (fx, mut h) = setup();
    open_doc(&mut h);
    let r = open_symbols(&mut h);
    let c = r.center();
    let s = r.width() * 0.3;
    drag(
        &mut h,
        &line(c - egui::vec2(s, 0.0), c + egui::vec2(s, 0.0), 12),
    );
    drag(
        &mut h,
        &line(c - egui::vec2(0.0, s), c + egui::vec2(0.0, s), 12),
    );
    assert!(wait(&mut h, 20, |h| h
        .state_mut()
        .app()
        .state
        .ui
        .symbols
        .candidate_names()
        .first()
        .is_some_and(|n| n == "plus")));
    settle(&mut h);
    let names = h.state_mut().app().state.ui.symbols.candidate_names();
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    shot(&mut h, "ux-w3-07-symbols-keyboard");
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let path = fx.notes().join("Doc.typ");
    let st = &mut h.state_mut().app().state;
    let t = st.docs.get(&path).expect("doc").text.clone();
    assert!(
        t.contains(&format!("#sym.{}", names[1])),
        "inserted second candidate {:?}: {:?}",
        names[1],
        t
    );
}

#[test]
fn escape_clears_the_drawing() {
    let (_fx, mut h) = setup();
    open_doc(&mut h);
    let r = open_symbols(&mut h);
    let c = r.center();
    let s = r.width() * 0.3;
    drag(
        &mut h,
        &line(c - egui::vec2(s, 0.0), c + egui::vec2(s, 0.0), 12),
    );
    assert!(wait(&mut h, 20, |h| !h
        .state_mut()
        .app()
        .state
        .ui
        .symbols
        .candidate_names()
        .is_empty()));
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(
        h.state_mut()
            .app()
            .state
            .ui
            .symbols
            .candidate_names()
            .is_empty()
    );
}

#[test]
fn a_rotated_arrow_is_recognised_and_the_toolbar_is_one_row() {
    let (_fx, mut h) = setup();
    open_doc(&mut h);
    let r = open_symbols(&mut h);
    let c = r.center();
    let s = r.width() * 0.3;
    let (sin, cos) = 20f32.to_radians().sin_cos();
    let at = |x: f32, y: f32| c + egui::vec2(x * cos - y * sin, x * sin + y * cos) * s;
    let poly = |pts: &[(f32, f32)]| -> Vec<egui::Pos2> {
        pts.windows(2)
            .flat_map(|w| line(at(w[0].0, w[0].1), at(w[1].0, w[1].1), 8))
            .collect()
    };
    drag(&mut h, &poly(&[(-1.0, 0.0), (1.0, 0.0)]));
    drag(&mut h, &poly(&[(0.6, -0.4), (1.0, 0.0), (0.6, 0.4)]));
    assert!(
        wait(&mut h, 20, |h| !h
            .state_mut()
            .app()
            .state
            .ui
            .symbols
            .candidate_names()
            .is_empty()),
        "candidates for the arrow"
    );
    settle(&mut h);
    let names = h.state_mut().app().state.ui.symbols.candidate_names();
    assert!(
        names.iter().take(5).any(|n| n == "arrow.r"),
        "arrow.r in the top 5 for an arrow drawn 20 degrees off: {names:?}"
    );
    let rects: Vec<egui::Rect> = ["Clear", "Undo stroke", "Redo stroke"]
        .iter()
        .map(|l| h.get_by_label(l).rect())
        .collect();
    for w in rects.windows(2) {
        assert!(
            (w[0].center().y - w[1].center().y).abs() < 0.5,
            "toolbar buttons share one row: {rects:?}"
        );
    }
    shot(&mut h, "symbols_rotated_arrow_toolbar");
}

#[test]
fn a_symbol_in_an_empty_formula_uses_the_fallback_syntax() {
    use iron_sheets_core::config::MathFallback;
    let fx = Fx::new();
    let src = "Some text.\n\n$$\n\n$$\n";
    let path = fx.notes().join("Empty.md");
    std::fs::write(&path, src).expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.get_all_by_label("Empty.md")
        .next()
        .expect("Empty.md in tree")
        .click();
    settle(&mut h);
    open_symbols(&mut h);
    let at = src.find("$$\n\n").expect("block") + 3;
    let insert = |h: &mut H| -> String {
        let text = |h: &mut H| {
            h.state_mut()
                .app()
                .state
                .docs
                .get(&path)
                .expect("doc")
                .text
                .clone()
        };
        let before = text(h);
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.cursor = Some(at..at);
        }
        h.get_by_label("Search symbols by name").click();
        settle(h);
        h.get_by_label("Search symbols by name").type_text("alpha");
        settle(h);
        h.key_press(egui::Key::ArrowDown);
        settle(h);
        h.key_press(egui::Key::Enter);
        settle(h);
        let after = text(h);
        h.state_mut().app().state.ui.symbols.query.clear();
        h.state_mut()
            .app()
            .state
            .docs
            .get_mut(&path)
            .expect("doc")
            .apply_edit(0..after.len(), &before);
        settle(h);
        after[at..after.len() - (before.len() - at)].to_string()
    };
    let got = insert(&mut h);
    assert!(got.starts_with('\\'), "LaTeX by default: {got:?}");
    shot(&mut h, "symbols_empty_formula_latex");
    h.state_mut().app().state.config.math_empty_syntax = MathFallback::Typst;
    let got = insert(&mut h);
    assert!(
        got.to_lowercase().starts_with("alpha") && !got.contains('#'),
        "Typst when chosen: {got:?}"
    );
}
