use crate::common::*;
use egui::Event;
use iron_sheets::command::Command;
use iron_sheets_core::config::{MathSyntax, ViewMode};
use std::time::Duration;

type H = egui_kittest::Harness<'static, Slot>;

fn st(h: &mut H) -> &mut iron_sheets::AppState {
    &mut h.state_mut().app().state
}

fn open(fx: &Fx, syntax: MathSyntax, text: &str, at: usize) -> H {
    let path = fx.notes().join("Jump.md");
    std::fs::write(&path, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.math_syntax = syntax;
    let mut h = harness_dt(o, 0.016);
    st(&mut h).commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    wait_background_idle(&mut h);
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(at..at);
    for _ in 0..12 {
        h.step();
    }
    h
}

fn below(h: &mut H, block: usize) -> f32 {
    let mut rects = st(h).ui.md_preview.block_rects.iter();
    rects.find(|r| r.0 == block).expect("on screen").1.top()
}

fn said_error(h: &mut H) -> bool {
    let hits = &st(h).ui.md_preview.hits;
    hits.iter().any(|(_, k)| k.ends_with("-error"))
}

fn key(c: char) -> Event {
    if c != '\n' {
        return Event::Text(c.to_string());
    }
    Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn type_and_watch(
    syntax: MathSyntax,
    (name, before, typed, after): (&str, &str, &str, &str),
) -> Vec<(char, Vec<f32>)> {
    let fx = Fx::new();
    let text = format!("{before}{after}\n\nBelow one.\n\nBelow two.\n");
    let block = before.matches("\n\n").count() + 1;
    let mut h = open(&fx, syntax, &text, before.len());
    let mut last = below(&mut h, block);
    let still = if before.contains("```") { 110 } else { 5 };
    let mut out = Vec::new();
    for c in typed.chars() {
        h.event(key(c));
        let mut moves = vec![last];
        let mut quiet = 0;
        for _ in wait_frames() {
            h.step();
            let now = below(&mut h, block);
            if (now - last).abs() > 0.01 {
                moves.push(now);
                last = now;
            }
            let idle = background_work(&mut h).is_empty();
            quiet = if idle { quiet + 1 } else { 0 };
            if quiet > still {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        println!("{name} {c:?}: {moves:?}");
        out.push((c, moves));
    }
    assert!(
        !name.starts_with("un") || said_error(&mut h),
        "{name}: the error shows"
    );
    if name.ends_with("tight") {
        let hits = &st(&mut h).ui.md_preview.hits;
        let mut errors = hits.iter().filter(|(_, k)| k.ends_with("-error"));
        assert!(
            errors.all(|(r, _)| r.width() <= 14.0),
            "{name}: a badge, not a line over the content"
        );
    }
    shot(&mut h, &format!("typing-jump-{name}"));
    out
}

#[test]
fn what_is_below_a_formula_moves_once_per_key_and_only_for_its_new_height() {
    let words = "Some words of the note.\n\n".repeat(40);
    let (start, rest) = (format!("{words}$$ x + y"), format!(" $$\n\n{words}"));
    for case in [
        ("display", "Top\n\n$$ x + y", " + z^2 + frac(1, 2)", " $$"),
        ("inline", "Top $x + y", " + frac(1, 2)", "$ more"),
        ("first", "Top\n\n$$ ", "alpha + (b", " $$"),
        ("scrolled", &start, " + z^2 + frac(1, 2)", &rest),
        ("latex", "Top\n\n$$ ", "\\frac{a}{b}", " $$"),
    ] {
        for (c, moves) in type_and_watch(MathSyntax::Auto, case) {
            assert!(moves.len() <= 2, "{}, {c:?}: {moves:?}", case.0);
        }
    }
}

#[test]
fn an_unfinished_formula_or_diagram_moves_nothing_below() {
    for case in [
        ("unfinished", "Top\n\n$$ frac(1, 2) + x", " + frac(1", " $$"),
        (
            "unfinished-mermaid",
            "Top\n\n```mermaid\ngraph TD\nA-->B\nB-",
            "-",
            "\n```",
        ),
        (
            "unfinished-tight",
            "Top\n\n- $$ frac(1, 2) + x",
            " + frac(1",
            " $$\n- next item",
        ),
        (
            "unfinished-mermaid-tight",
            "Top\n\n- ```mermaid\n  graph TD\n  A-->B\n  B-",
            "-",
            "\n  ```\n- next item",
        ),
    ] {
        for (c, moves) in type_and_watch(MathSyntax::Typst, case) {
            assert_eq!(moves.len(), 1, "{}, {c:?}: {moves:?}", case.0);
        }
    }
}

#[cfg(feature = "d2")]
#[test]
fn an_unfinished_d2_block_moves_nothing_below() {
    let case = ("unfinished-d2", "Top\n\n```d2\na -> b\nb", "{", "\n```");
    for (c, moves) in type_and_watch(MathSyntax::Typst, case) {
        assert_eq!(moves.len(), 1, "{c:?}: {moves:?}");
    }
}

fn typed_without_a_picture(name: &str, before: &str, fails: &str, renders: &str) {
    let typed = format!("{fails}{renders}");
    let keys = type_and_watch(MathSyntax::Typst, (name, before, &typed, "\n```"));
    for (i, (c, moves)) in keys.iter().enumerate() {
        let line = i > 0 && keys[i - 1].0 == '\n' && moves.len() == 2 && moves[1] > moves[0];
        let still = moves.len() == 1 || line;
        let once = i >= fails.len() && moves.len() == 2;
        assert!(still || once, "{name}, {c:?}: {moves:?}");
    }
    if let Some((_, first)) = keys.get(fails.len()) {
        assert_eq!(first.len(), 2, "{name}: the picture arrives: {first:?}");
    }
}

#[test]
fn a_mermaid_block_typed_from_nothing_moves_only_for_new_lines_and_pictures() {
    let empty = "Top\n\n```mermaid\n";
    typed_without_a_picture("new-mermaid", empty, "grap", "h TD\nA-->B");
    typed_without_a_picture("new-lines", empty, "gra\np\n", "");
}

#[cfg(feature = "d2")]
#[test]
fn a_d2_block_without_a_picture_moves_only_for_new_lines_and_the_first_one() {
    typed_without_a_picture("new-d2", "Top\n\n```d2\na: {", "b\nc", "}");
}
