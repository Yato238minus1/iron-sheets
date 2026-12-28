use super::own_editor::{H, caret, click, click_at, own_opts, sel, st};
use crate::common::*;
use egui::Role;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::{SourceCodeBg, ViewMode};
use std::time::Duration;

const LONG: &str = "A long paragraph that wraps over several rows even in a wide pane, with enough words to go on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on and on.";

fn note() -> String {
    format!("# Readable\n\n{LONG}\n\n```rust\nfn main() {{}}\n```\n\nshort\n")
}

fn open(fx: &Fx, mode: ViewMode, code_bg: SourceCodeBg) -> H {
    let p = fx.notes().join("Readable.md");
    std::fs::write(&p, note()).expect("write note");
    let mut o = own_opts(fx);
    o.config.sidebar_visible = false;
    o.config.editor_readable_width = true;
    o.config.source_code_bg = code_bg;
    let mut h = harness(o);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st(&mut h).commands.push(Command::SetViewMode(mode));
    settle(&mut h);
    h
}

fn editor_rect(h: &H) -> egui::Rect {
    h.get_by_role(Role::MultilineTextInput).rect()
}

fn widest_right(h: &mut H, from: usize, to: usize) -> f32 {
    (from..to)
        .step_by(7)
        .map(|b| caret(h, b).right())
        .fold(f32::MIN, f32::max)
}

#[test]
fn source_view_wraps_in_a_centred_column_and_clicks_hit_it() {
    let fx = Fx::new();
    let mut h = open(&fx, ViewMode::Source, SourceCodeBg::Text);
    shot(&mut h, "readable_source");
    let pane = editor_rect(&h);
    let long = note().find(LONG).expect("long");
    let x0 = caret(&mut h, long).left();
    let right = widest_right(&mut h, long, long + LONG.len());
    assert!(right - x0 <= 902.0 && right - x0 > 700.0, "{x0} {right}");
    let (left_m, right_m) = (x0 - pane.left(), pane.right() - (x0 + 900.0));
    assert!(left_m > 30.0, "{pane:?} {x0}");
    assert!((left_m - right_m).abs() < 24.0, "{left_m} {right_m}");

    let b = long + 40;
    click_at(&mut h, b);
    settle(&mut h);
    assert_eq!(sel(&mut h).0, b..b);
    let y = caret(&mut h, long).center().y;
    click(&mut h, egui::pos2(pane.left() + 5.0, y));
    settle(&mut h);
    assert_eq!(sel(&mut h).0, long..long);

    st(&mut h).config.show_line_numbers = true;
    settle(&mut h);
    click_at(&mut h, b);
    settle(&mut h);
    assert_eq!(sel(&mut h).0, b..b);
    let y = caret(&mut h, long).center().y;
    click(&mut h, egui::pos2(pane.left() + 5.0, y));
    settle(&mut h);
    assert_eq!(sel(&mut h).0, long..long, "left of the line numbers too");
    st(&mut h).config.show_line_numbers = false;

    st(&mut h).config.preview_full_width = true;
    settle(&mut h);
    let x_full = caret(&mut h, long).left();
    assert!(
        x_full < x0 - 30.0,
        "full width drops the inset: {x_full} {x0}"
    );
}

#[test]
fn live_and_split_editors_use_the_readable_column() {
    let fx = Fx::new();
    let mut h = open(&fx, ViewMode::Live, SourceCodeBg::Text);
    shot(&mut h, "readable_live");
    let pane = editor_rect(&h);
    let long = note().find(LONG).expect("long");
    let x0 = caret(&mut h, long).left();
    assert!(x0 - pane.left() > 30.0, "{pane:?} {x0}");
    let b = long + 25;
    click_at(&mut h, b);
    settle(&mut h);
    assert_eq!(sel(&mut h).0, b..b);

    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    shot(&mut h, "readable_split");
    let x = caret(&mut h, long).left();
    assert!(
        x - editor_rect(&h).left() < 30.0,
        "split half is narrower than 900 px"
    );
}

#[test]
fn source_code_block_background_fills_the_whole_line() {
    let fx = Fx::new();
    let text = note();
    let fence = text.find("fn main").expect("code");
    let short = text.find("short").expect("short");
    let sample = |h: &mut H, b: usize| {
        let c = caret(h, b);
        let x = (c.left() + 600.0) as u32;
        let y = c.center().y as u32;
        let img = {
            let _g = GPU_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            h.render().expect("render")
        };
        (
            img.get_pixel(x, y).0,
            img.get_pixel(x, (caret(h, short).center().y) as u32).0,
        )
    };
    let mut h = open(&fx, ViewMode::Source, SourceCodeBg::Line);
    shot(&mut h, "readable_code_whole_line");
    let (code, plain) = sample(&mut h, fence);
    assert_ne!(code, plain, "whole line paints behind the code row");
    let mut h = open(&fx, ViewMode::Source, SourceCodeBg::Text);
    let (code, plain) = sample(&mut h, fence);
    assert_eq!(code, plain, "text-only leaves the rest of the row bare");
}
