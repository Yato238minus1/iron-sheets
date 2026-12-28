use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::{MathSyntax, ThemePref, ViewMode};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn glyphs(h: &mut H) -> Vec<Rect> {
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .filter(|(_, l)| l == "math-glyph")
        .map(|(r, _)| *r)
        .collect()
}

fn open(fx: &Fx, syntax: MathSyntax, text: &str) -> H {
    let p = fx.notes().join("A.md");
    std::fs::write(&p, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = ThemePref::Light;
    o.config.math_syntax = syntax;
    let mut h = harness_dt(o, 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(40) && glyphs(&mut h).is_empty() {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    settle(&mut h);
    h
}

fn drag(h: &mut H, a: Pos2, b: Pos2) {
    h.event(Event::PointerMoved(a));
    h.step();
    h.event(Event::PointerButton {
        pos: a,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=6 {
        h.event(Event::PointerMoved(a.lerp(b, k as f32 / 6.0)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: b,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn copy(h: &mut H) -> Option<String> {
    h.event(Event::Copy);
    h.step();
    h.output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
}

#[test]
fn dragging_over_part_of_a_formula_selects_and_copies_those_symbols() {
    let fx = Fx::new();
    let mut h = open(
        &fx,
        MathSyntax::Typst,
        "# Math\n\n$$\nA + B = C\n$$\n\nafter\n",
    );
    let g = glyphs(&mut h);
    assert_eq!(g.len(), 5, "A + B = C");
    drag(
        &mut h,
        g[1].center() - egui::vec2(g[1].width() / 4.0, 0.0),
        g[3].center() + egui::vec2(g[3].width() / 4.0, 0.0),
    );
    let p = shot(&mut h, "math-select-part");
    eprintln!("{}", p.display());
    assert_eq!(copy(&mut h).as_deref(), Some("+ B ="));
    let c = g[0].center();
    h.event(Event::PointerMoved(c));
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: c,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            h.step();
        }
    }
    assert_eq!(copy(&mut h).as_deref(), Some("$$A + B = C$$"));
}

#[test]
fn latex_symbols_copy_as_the_characters_shown() {
    let fx = Fx::new();
    let mut h = open(&fx, MathSyntax::Latex, "$$\\alpha + \\beta = C + D$$\n");
    let g = glyphs(&mut h);
    assert!(g.len() >= 5);
    drag(
        &mut h,
        g[0].center() - egui::vec2(g[0].width() / 4.0, 0.0),
        g[2].center() + egui::vec2(g[2].width() / 4.0, 0.0),
    );
    assert_eq!(copy(&mut h).as_deref(), Some("α+β"));
}

#[test]
fn the_pointer_is_a_text_caret_over_formula_symbols() {
    let fx = Fx::new();
    let mut h = open(
        &fx,
        MathSyntax::Typst,
        "# Math\n\n$$\nA + B = C\n$$\n\nafter\n",
    );
    let g = glyphs(&mut h);
    let icon = |h: &mut H, p: Pos2| {
        h.event(Event::PointerMoved(p));
        h.step();
        h.step();
        h.output().platform_output.cursor_icon
    };
    assert_eq!(
        icon(&mut h, g[0].center()),
        egui::CursorIcon::Text,
        "over `A`"
    );
    let gap = egui::pos2((g[0].right() + g[1].left()) / 2.0, g[0].center().y);
    assert!(!g.iter().any(|r| r.contains(gap)), "between `A` and `+`");
    assert_eq!(
        icon(&mut h, gap),
        egui::CursorIcon::Default,
        "between symbols"
    );
}

#[test]
fn copy_works_after_the_editor_had_the_keyboard() {
    for mode in [ViewMode::Split, ViewMode::Preview] {
        let fx = Fx::new();
        let mut h = open(
            &fx,
            MathSyntax::Typst,
            "# Math\n\n$$\nA + B = C\n$$\n\nafter\n",
        );
        {
            let st = &mut h.state_mut().app().state;
            st.commands.push(Command::SetViewMode(ViewMode::Source));
        }
        settle(&mut h);
        let ed = egui::pos2(600.0, 300.0);
        h.event(Event::PointerMoved(ed));
        h.event(Event::PointerButton {
            pos: ed,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.event(Event::PointerButton {
            pos: ed,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        settle(&mut h);
        assert!(
            h.ctx.memory(|m| m.focused().is_some()),
            "the editor has the keyboard"
        );
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetViewMode(mode));
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) && glyphs(&mut h).len() < 5 {
            h.step();
            std::thread::sleep(Duration::from_millis(15));
        }
        settle(&mut h);
        let g = glyphs(&mut h);
        assert_eq!(g.len(), 5, "{mode:?}");
        drag(
            &mut h,
            g[0].left_center() + egui::vec2(1.0, 0.0),
            g[0].right_center() - egui::vec2(1.0, 0.0),
        );
        assert_eq!(copy(&mut h).as_deref(), Some("A"), "{mode:?}");
    }
}

#[test]
fn the_preview_shows_the_editors_caret() {
    let fx = Fx::new();
    let text = "# Math\n\nhello **world** end\n\ntest $NN ^ #sym.ZZ$ t\n\n| a | bb |\n|---|---|\n| 1 | 22 |\n\n$$\nA + B = C\n$$\n\n$$\n\\frac{x}{y}\n$$\n\n$$\nC \\pmatrix{u\\\\v}\n$$\n\n";
    let p = fx.notes().join("A.md");
    std::fs::write(&p, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.preview_show_caret = true;
    let mut h = harness_dt(o, 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Split));
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(40) && glyphs(&mut h).len() < 5 {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    settle(&mut h);
    let caret_at = |h: &mut H, at: usize| -> Rect {
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(at..at);
        }
        settle(h);
        h.state_mut()
            .app()
            .state
            .ui
            .md_preview
            .hits
            .iter()
            .find(|(_, l)| l == "preview-caret")
            .map(|(r, _)| *r)
            .expect("a caret in the preview")
    };
    let a = caret_at(&mut h, text.find("world").unwrap_or(0) + 3);
    let b = caret_at(&mut h, text.find("world").unwrap_or(0));
    assert!(
        a.left() > b.left() + 10.0 && (a.center().y - b.center().y).abs() < 1.0,
        "three chars further on the same row: {a:?} {b:?}"
    );
    let f = caret_at(&mut h, text.find("$ t").unwrap_or(0) + 1);
    let t = caret_at(&mut h, text.find("$ t").unwrap_or(0) + 3);
    let before = caret_at(&mut h, text.find("$NN").unwrap_or(0));
    assert!(
        f.left() > before.left() + 5.0 && t.left() > f.left() + 8.0,
        "before {before:?} after the formula {f:?} after t {t:?}"
    );
    let n = caret_at(&mut h, text.find("NN").unwrap_or(0) + 1);
    assert!(
        n.width() < 3.0 && (n.left() - before.left()).abs() < 4.0,
        "in NN {n:?} before {before:?}"
    );
    let mid = caret_at(&mut h, text.find("#sym").unwrap_or(0));
    assert!(
        mid.width() < 3.0 && mid.left() > before.left() + 4.0 && mid.left() < f.left() - 4.0,
        "before {before:?} before ZZ {mid:?} after the formula {f:?}"
    );
    let c = caret_at(&mut h, text.find("22").unwrap_or(0) + 1);
    let one = caret_at(&mut h, text.find("| 1").unwrap_or(0) + 3);
    assert!(
        c.left() > one.left() && (c.center().y - one.center().y).abs() < 2.0,
        "cell 22 is right of cell 1: {c:?} {one:?}"
    );
    let g = glyphs(&mut h);
    let m = caret_at(&mut h, text.find("B =").unwrap_or(0));
    assert!(
        m.left() >= g[1].right() - 1.0 && m.left() <= g[2].left() + 1.0,
        "between + and B: {m:?} vs {:?} {:?}",
        g[1],
        g[2]
    );
    let x = caret_at(&mut h, text.find("x}").unwrap_or(0) + 1);
    assert!(
        x.width() < 3.0 && (x.left() - g[5].right()).abs() < 2.0,
        "after x: {x:?} vs {:?}",
        g[5]
    );
    let y = caret_at(&mut h, text.find("{y}").unwrap_or(0) + 1);
    assert!(
        (y.right() - g[6].left()).abs() < 2.0,
        "before y: {y:?} vs {:?}",
        g[6]
    );
    let title = caret_at(&mut h, 2);
    let blank = caret_at(&mut h, text.find("\n\nhello").unwrap_or(0) + 1);
    assert!(
        blank.left() > title.left() && (blank.center().y - title.center().y).abs() < 1.0,
        "{blank:?} {title:?}"
    );
    let head = caret_at(&mut h, text.find("bb").unwrap_or(0) + 2);
    let delim = caret_at(&mut h, text.find("|---|").unwrap_or(0) + 6);
    assert_eq!(delim, head);
    let end = caret_at(&mut h, text.len());
    let right = glyphs(&mut h)
        .iter()
        .filter(|r| end.y_range().contains(r.center().y))
        .map(egui::Rect::right)
        .fold(f32::MIN, f32::max);
    assert!((end.left() - right).abs() < 2.0, "{end:?} vs {right}");
    let u = caret_at(&mut h, text.find("u\\").unwrap_or(0) + 1);
    let v = caret_at(&mut h, text.find("v}").unwrap_or(0) + 1);
    assert!(
        u.center().y < v.center().y
            && (u.left() - v.left()).abs() < 2.0
            && v.left() < end.left() - 3.0,
        "u {u:?} v {v:?} end {end:?}"
    );
    let before_u = caret_at(&mut h, text.find("{u").unwrap_or(0) + 1);
    let before_v = caret_at(&mut h, text.find("\\\\v").unwrap_or(0) + 2);
    assert!(
        (before_u.center().y - u.center().y).abs() < 2.0
            && before_u.left() < u.left() - 3.0
            && (before_v.center().y - v.center().y).abs() < 2.0
            && before_v.left() < v.left() - 3.0,
        "before u {before_u:?} u {u:?}, before v {before_v:?} v {v:?}"
    );
    shot(&mut h, "preview_caret");
}

#[test]
fn formulas_are_labelled_with_their_syntax() {
    let fx = Fx::new();
    let p = fx.notes().join("A.md");
    std::fs::write(&p, "$$\nA + B\n$$\n\nx $\\frac{1}{2}$ and $a b$ y\n").expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.math_badge_block = true;
    o.config.math_badge_inline = true;
    let mut h = harness_dt(o, 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let badges = |h: &mut H| -> Vec<String> {
        let mut v: Vec<String> = h
            .state_mut()
            .app()
            .state
            .ui
            .md_preview
            .hits
            .iter()
            .filter_map(|(_, l)| l.strip_prefix("math-badge ").map(str::to_owned))
            .collect();
        v.sort();
        v
    };
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(40) && badges(&mut h).len() < 3 {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    settle(&mut h);
    assert_eq!(badges(&mut h), ["L", "T", "Typst"]);
    shot(&mut h, "math_badges");
    h.state_mut().app().state.config.math_syntax = MathSyntax::Typst;
    settle(&mut h);
    assert!(badges(&mut h).is_empty(), "{:?}", badges(&mut h));
    h.state_mut().app().state.config.math_badge_auto_only = false;
    settle(&mut h);
    assert!(
        badges(&mut h).contains(&"Typst".to_owned()),
        "{:?}",
        badges(&mut h)
    );
    let st = &mut h.state_mut().app().state;
    st.config.math_syntax = MathSyntax::Auto;
    st.config.math_badge_auto_only = true;
    st.commands.push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    assert!(h.state_mut().app().state.ui.editor.math_labels.is_empty());
    h.state_mut().app().state.config.math_badge_source = true;
    settle(&mut h);
    let mut src: Vec<String> = h
        .state_mut()
        .app()
        .state
        .ui
        .editor
        .math_labels
        .iter()
        .map(|(_, l)| l.clone())
        .collect();
    src.sort();
    assert_eq!(src, ["L", "T", "Typst"]);
    shot(&mut h, "math_badges_source");
}
