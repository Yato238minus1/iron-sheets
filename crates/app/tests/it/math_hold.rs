use crate::common::*;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::{MathSyntax, ViewMode};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

const NOTE: &str = "# Held\n\nInline $a + b$ here.\n\n$$ x + y $$\n\nEnd.\n";

fn st(h: &mut H) -> &mut iron_sheets::AppState {
    &mut h.state_mut().app().state
}

fn open(fx: &Fx, mode: ViewMode) -> (H, PathBuf) {
    let p = fx.notes().join("Held.md");
    std::fs::write(&p, NOTE).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.math_syntax = MathSyntax::Typst;
    let mut h = harness(o);
    st(&mut h).commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h).commands.push(Command::SetViewMode(mode));
    settle(&mut h);
    (h, p)
}

fn run_until(h: &mut H, secs: u64, mut done: impl FnMut(&mut H) -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(secs) {
        h.step();
        if done(h) {
            settle(h);
            return true;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    false
}

fn edit(h: &mut H, p: &Path, from: &str, to: &str) {
    let d = st(h).docs.get_mut(p).expect("doc");
    let at = d.text.find(from).expect("text to edit");
    assert!(d.apply_edit(at..at + from.len(), to));
}

fn painted(h: &mut H) -> usize {
    h.state_mut().app().state.ui.md_preview.textures_painted
}

fn error_lines(h: &mut H) -> usize {
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .filter(|(_, k)| k == "math-error")
        .count()
}

#[test]
fn preview_keeps_the_last_render_with_the_error() {
    let fx = Fx::new();
    let (mut h, p) = open(&fx, ViewMode::Preview);
    assert!(
        run_until(&mut h, 40, |h| painted(h) == 2),
        "both formulas render"
    );
    shot(&mut h, "math-hold-before");
    edit(&mut h, &p, "x + y $$", "x + y + frac(1, $$");
    edit(&mut h, &p, "a + b$", "a + b + frac($");
    assert!(
        run_until(&mut h, 40, |h| error_lines(h) == 2),
        "the block shows its error line, the inline formula its badge"
    );
    for _ in 0..20 {
        h.step();
    }
    assert_eq!(painted(&mut h), 2, "both old renders stay visible");
    assert_eq!(error_lines(&mut h), 2);
    shot(&mut h, "math-hold-error");

    edit(&mut h, &p, "End.", "New $$ y + frac( $$");
    for _ in 0..80 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        painted(&mut h),
        2,
        "a formula without an earlier render shows only its error"
    );
    shot(&mut h, "math-hold-new-error");

    edit(&mut h, &p, "x + y + frac(1, $$", "x + y + frac(1, 2) $$");
    assert!(
        run_until(&mut h, 40, |h| error_lines(h) == 1 && painted(h) == 2),
        "the fixed formula drops its error line, the inline one keeps its badge"
    );
}

#[test]
fn a_formula_inserted_before_another_does_not_borrow_its_render() {
    let fx = Fx::new();
    let (mut h, p) = open(&fx, ViewMode::Preview);
    assert!(run_until(&mut h, 40, |h| painted(h) == 2), "both render");
    edit(
        &mut h,
        &p,
        "Inline $a + b$",
        "Inline $a + b + frac($ $a + b$",
    );
    let borrowed = run_until(&mut h, 4, |h| painted(h) > 2);
    shot(&mut h, "math-hold-inserted-before");
    assert!(!borrowed, "the new formula borrowed a render");
    assert_eq!(
        painted(&mut h),
        2,
        "a + b and the block render, the new formula borrows nothing"
    );
}

#[test]
fn an_edited_copy_of_a_repeated_formula_keeps_its_render() {
    for mode in [ViewMode::Preview, ViewMode::Live] {
        let fx = Fx::new();
        let (mut h, p) = open(&fx, mode);
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(0..0);
        }
        edit(&mut h, &p, "Inline $a + b$", "Inline $a + b$ and $a + b$");
        settle(&mut h);
        let shown = |h: &mut H| match mode {
            ViewMode::Preview => painted(h),
            _ => h.state_mut().app().state.ui.editor.live_painted,
        };
        assert!(
            run_until(&mut h, 40, |h| shown(h) == 3),
            "{mode:?}: all render"
        );
        edit(&mut h, &p, "Inline $a + b$", "Inline $a + b + frac($");
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(0..0);
        }
        for _ in 0..100 {
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        settle(&mut h);
        shot(&mut h, &format!("math-hold-repeated-{mode:?}"));
        assert_eq!(
            shown(&mut h),
            3,
            "{mode:?}: the edited copy keeps its render"
        );
    }
}

#[test]
fn live_keeps_the_last_render_with_an_error_badge() {
    let fx = Fx::new();
    let (mut h, p) = open(&fx, ViewMode::Live);
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    let live = |h: &mut H| h.state_mut().app().state.ui.editor.live_painted;
    assert!(
        run_until(&mut h, 40, |h| live(h) == 2),
        "both formulas render live"
    );
    edit(&mut h, &p, "x + y $$", "x + y + frac(1, $$");
    edit(&mut h, &p, "a + b$", "a + b + frac($");
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    for _ in 0..100 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(&mut h);
    assert_eq!(live(&mut h), 2, "the held renders stay painted");
    shot(&mut h, "math-hold-live");
}

fn error_rects(h: &mut H) -> Vec<egui::Rect> {
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .filter(|(_, k)| k == "math-error")
        .map(|(r, _)| *r)
        .collect()
}

#[test]
fn typing_in_a_broken_formula_keeps_its_geometry() {
    let fx = Fx::new();
    let (mut h, p) = open(&fx, ViewMode::Preview);
    assert!(
        run_until(&mut h, 40, |h| painted(h) == 2),
        "both formulas render"
    );
    edit(&mut h, &p, "x + y $$", "x + y + frac(1, $$");
    assert!(
        run_until(&mut h, 40, |h| error_lines(h) == 1),
        "held with its error"
    );
    let rects = error_rects(&mut h);
    for c in ["a", "b", " ", "c"] {
        edit(&mut h, &p, " $$", &format!("{c} $$"));
        for _ in 0..6 {
            h.step();
            assert_eq!(
                painted(&mut h),
                2,
                "the held render stays while it re-renders"
            );
            assert_eq!(error_rects(&mut h), rects, "same place, same size");
        }
    }
}

#[test]
fn a_formula_wider_than_a_texture_is_drawn() {
    let note = format!("# Wide\n\n$$ {}x $$\n\nEnd.\n", "x + ".repeat(2000));
    for mode in [ViewMode::Preview, ViewMode::Live] {
        let fx = Fx::new();
        let p = fx.notes().join("Wide.md");
        std::fs::write(&p, &note).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.math_syntax = MathSyntax::Typst;
        let mut h = harness(o);
        st(&mut h).commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st(&mut h).commands.push(Command::SetViewMode(mode));
        settle(&mut h);
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(0..0);
        }
        let shown = |h: &mut H| match mode {
            ViewMode::Preview => painted(h),
            _ => h.state_mut().app().state.ui.editor.live_painted,
        };
        assert!(
            run_until(&mut h, 60, |h| shown(h) == 1),
            "{mode:?}: the formula is drawn"
        );
        shot(&mut h, &format!("math-wide-{mode:?}"));
    }
}
