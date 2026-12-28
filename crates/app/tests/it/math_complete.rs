use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::{MathSyntax, ViewMode};
use std::path::{Path, PathBuf};
use std::time::Duration;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut iron_sheets::AppState {
    &mut h.state_mut().app().state
}

fn setup(text: &str, on: bool) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let p = fx.notes().join("M.md");
    std::fs::write(&p, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.math_syntax = MathSyntax::Auto;
    o.config.math_autocomplete = on;
    let mut h = harness(o);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    (fx, h, p)
}

fn at(h: &mut H, b: usize) {
    if let Some(t) = st(h).tabs.active_tab_mut() {
        t.pending_cursor = Some(b..b);
    }
    settle(h);
}

fn typ(h: &mut H, s: &str) {
    for c in s.chars() {
        h.event(Event::Text(c.to_string()));
        h.step();
    }
    settle(h);
}

fn key(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

fn text(h: &mut H, p: &Path) -> String {
    st(h).docs.get(p).expect("doc").text.clone()
}

#[test]
fn typst_prefix_opens_the_popup_and_tab_fills_the_snippet() {
    let (_fx, mut h, p) = setup("Formula $x + $ end\n", true);
    at(&mut h, "Formula $x + ".len());
    typ(&mut h, "fra");
    assert!(
        h.query_by_label_contains("frac").is_some(),
        "popup lists frac"
    );
    shot(&mut h, "math-complete-typst");
    key(&mut h, Modifiers::NONE, Key::Tab);
    assert_eq!(text(&mut h, &p), "Formula $x + frac(, )$ end\n");
    typ(&mut h, "a");
    key(&mut h, Modifiers::NONE, Key::Tab);
    typ(&mut h, "2");
    key(&mut h, Modifiers::NONE, Key::Tab);
    typ(&mut h, " y");
    assert_eq!(text(&mut h, &p), "Formula $x + frac(a, 2) y$ end\n");
}

#[test]
fn tab_after_or_beside_the_snippet_keeps_its_meaning() {
    use iron_sheets_app_core::editor::selection::{Sel, Selections};
    let start = "- ü $x + $ end\n- zwei\n";
    let accept = || {
        let (fx, mut h, p) = setup(start, true);
        at(&mut h, "- ü $x + ".len());
        typ(&mut h, "fra");
        key(&mut h, Modifiers::NONE, Key::Tab);
        assert_eq!(text(&mut h, &p), "- ü $x + frac(, )$ end\n- zwei\n");
        (fx, h, p)
    };
    let (_fx, mut h, p) = accept();
    for _ in 0..3 {
        key(&mut h, Modifiers::NONE, Key::ArrowRight);
    }
    key(&mut h, Modifiers::NONE, Key::Tab);
    let t = text(&mut h, &p);
    assert!(t.starts_with(['\t', ' ']), "past the end: {t:?}");

    let (_fx, mut h, p) = accept();
    key(&mut h, Modifiers::COMMAND, Key::Z);
    let t = text(&mut h, &p);
    key(&mut h, Modifiers::NONE, Key::Tab);
    assert_ne!(text(&mut h, &p), t, "after undo");

    let (_fx, mut h, p) = setup("ü $x + $\nzwei\n", true);
    at(&mut h, "ü $x + ".len());
    typ(&mut h, "fra");
    key(&mut h, Modifiers::NONE, Key::Tab);
    let inside = "ü $x + frac(".len();
    let two = Selections::new(vec![Sel::new(inside, inside), Sel::new(22, 22)], 0);
    st(&mut h).tabs.active_tab_mut().expect("tab").set_sel(two);
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::Tab);
    let t = text(&mut h, &p);
    let tab = |l: &str| l.contains('\t') || l.contains("  ");
    assert_eq!(t.lines().filter(|l| tab(l)).count(), 2, "{t:?}");
    let tab = st(&mut h).tabs.active_tab().expect("tab");
    assert_eq!(tab.sel.ranges().len(), 2);

    let (_fx, mut h, p) = accept();
    let first = "- ü".len();
    st(&mut h)
        .docs
        .get_mut(&p)
        .expect("doc")
        .apply_edit(0..0, "\t");
    settle(&mut h);
    key(&mut h, Modifiers::SHIFT, Key::Tab);
    let t = text(&mut h, &p);
    assert_eq!(&t[..first], "- ü", "Shift+Tab at the first stop outdents");
}

#[test]
fn latex_command_shows_glyphs_and_escape_closes() {
    let (_fx, mut h, p) = setup("Formula $\\beta + $ end\n", true);
    at(&mut h, "Formula $\\beta + ".len());
    typ(&mut h, "\\alp");
    assert!(
        h.query_by_label_contains("\\alpha").is_some(),
        "popup lists \\alpha"
    );
    shot(&mut h, "math-complete-latex");
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(
        h.query_by_label_contains("\\alpha").is_none(),
        "Esc closes it"
    );
    typ(&mut h, "h");
    assert!(
        h.query_by_label_contains("\\alpha").is_none(),
        "stays closed for this word"
    );
    assert_eq!(text(&mut h, &p), "Formula $\\beta + \\alph$ end\n");
}

#[test]
fn outside_math_or_switched_off_no_popup() {
    let (_fx, mut h, _p) = setup("Plain text\n", true);
    at(&mut h, "Plain text".len());
    typ(&mut h, " fra");
    assert!(
        h.query_by_label_contains("frac").is_none(),
        "no math, no popup"
    );
    let (_fx, mut h, p) = setup("Formula $x + $ end\n", false);
    at(&mut h, "Formula $x + ".len());
    typ(&mut h, "fra");
    assert!(h.query_by_label_contains("frac").is_none(), "setting off");
    key(&mut h, Modifiers::NONE, Key::Tab);
    assert!(text(&mut h, &p).contains("fra"), "Tab keeps its meaning");
}

#[test]
fn formulas_are_highlighted_in_source_and_on_the_live_caret_line() {
    let note = "Typst $frac(a, 2) + alpha_i^2 + \"txt\"$ and LaTeX $\\frac{x}{12} + \\beta_{k}$.\n\n$$\nsum_(k=0)^n x_k + integral_0^1 f(x) dif x\n$$\n\n```math\n\\sqrt{a^2 + b^2} % note\n```\n";
    let (_fx, mut h, _p) = setup(note, true);
    shot(&mut h, "math-highlight-source");
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    at(&mut h, "Typst $frac".len());
    shot(&mut h, "math-highlight-live");
}

#[test]
fn shift_tab_goes_back_a_stop_and_shift_enter_does_not_accept() {
    let (_fx, mut h, p) = setup("Formula $x + $ end\n", true);
    at(&mut h, "Formula $x + ".len());
    typ(&mut h, "fra");
    key(&mut h, Modifiers::NONE, Key::Tab);
    assert_eq!(text(&mut h, &p), "Formula $x + frac(, )$ end\n");
    key(&mut h, Modifiers::NONE, Key::Tab);
    typ(&mut h, "2");
    key(&mut h, Modifiers::SHIFT, Key::Tab);
    typ(&mut h, "1");
    assert_eq!(
        text(&mut h, &p),
        "Formula $x + frac(1, 2)$ end\n",
        "Shift+Tab went back to $1"
    );

    let (_fx, mut h, p) = setup("Formula $x + $ end\n", true);
    at(&mut h, "Formula $x + ".len());
    typ(&mut h, "fra");
    assert!(h.query_by_label_contains("frac").is_some());
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    assert!(
        !text(&mut h, &p).contains("frac"),
        "Shift+Enter does not accept"
    );
}
