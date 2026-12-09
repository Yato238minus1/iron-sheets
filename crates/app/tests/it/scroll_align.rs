use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::{SyncAlign, ViewMode};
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

fn mixed_note(sections: usize) -> String {
    let mut s = String::new();
    for i in 0..sections {
        s.push_str(&format!(
            "# Heading {i}\n\nParagraph {i} with enough words to make the preview taller than the editor.\n\n> Blockquote {i} adding vertical space in preview.\n\n"
        ));
    }
    s
}

fn open_split(text: &str, align: SyncAlign) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let path = fx.notes().join("Align.md");
    std::fs::write(&path, text).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.sync_align = align;
    o.config.preview_show_caret = true;
    o.config.sidebar_visible = false;
    o.config.editor_font_size = 13.0;
    o.config.preview_font_size = 26.0;
    let mut h = harness(o);
    h.set_size(egui::vec2(1100.0, 720.0));
    st(&mut h).commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    steps(&mut h, 700);
    settle(&mut h);
    assert_eq!(st(&mut h).tabs.active_tab().expect("tab").view, ViewMode::Split);
    (fx, h, path)
}

fn wheel_over(h: &mut H, pos: egui::Pos2, dy: f32) {
    h.event(Event::PointerMoved(pos));
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    steps(h, 450);
}

fn click_at(h: &mut H, pos: egui::Pos2) {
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

fn alignment_fractions(h: &mut H) -> (f32, f32, f32, f32) {
    let t = st(h).tabs.active_tab().expect("tab");
    let e = &t.editor_scroll;
    let p = &t.preview_scroll;
    let anchor = e.anchor.expect("editor anchor");
    let line = e.map.line_for_y(e.offset + anchor);
    let e_frac = anchor / e.viewport_h;
    let p_y = p.map.y_for_line(line);
    let p_frac = (p_y - p.offset) / p.viewport_h;
    (e_frac, p_frac, e.offset, p.offset)
}

#[test]
fn caret_align_syncs_preview_to_caret_viewport_fraction() {
    let (_fx, mut h, path) = open_split(&mixed_note(80), SyncAlign::Caret);
    let mid = st(&mut h).docs.get(&path).expect("doc").text.len() / 2;
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    steps(&mut h, 500);

    let ed_rect = h.get_by_role(Role::MultilineTextInput).rect();
    let target_pos = egui::pos2(ed_rect.left() + 80.0, ed_rect.top() + ed_rect.height() * 0.72);
    click_at(&mut h, target_pos);
    let (ef0, pf0, eo0, po0) = alignment_fractions(&mut h);
    assert!(
        (ef0 - 0.72).abs() < 0.08,
        "clicked near 72% of editor viewport: ef0={ef0}"
    );
    assert!(
        (ef0 - pf0).abs() < 0.04,
        "preview aligned to caret fraction after click: ef0={ef0}, pf0={pf0}"
    );

    h.get_by_role(Role::MultilineTextInput).focus();
    for _ in 0..8 {
        h.key_press(Key::ArrowUp);
        steps(&mut h, 60);
    }
    steps(&mut h, 350);

    let (ef1, pf1, eo1, po1) = alignment_fractions(&mut h);
    assert!(
        ef1 < ef0 - 0.1,
        "ArrowUp moved caret up in viewport: {ef0} -> {ef1}"
    );
    assert!(
        (eo1 - eo0).abs() < 1.0,
        "editor did not need to scroll: {eo0} -> {eo1}"
    );
    assert!(
        po1 < po0 - 20.0,
        "preview scrolled to follow caret move even without editor scroll: {po0} -> {po1}"
    );
    assert!(
        (ef1 - pf1).abs() < 0.04,
        "preview kept caret line at same viewport fraction: ef1={ef1}, pf1={pf1}"
    );
    let _ = shot(&mut h, "scroll-align-caret");

    steps(&mut h, 200);
    let (_, _, eo2, po2) = alignment_fractions(&mut h);
    assert!((eo2 - eo1).abs() < 0.5 && (po2 - po1).abs() < 0.5);

    st(&mut h).config.sync_align = SyncAlign::Top;
    st(&mut h).tabs.active_tab_mut().expect("tab").resync = true;
    steps(&mut h, 400);
    let (el, pl) = {
        let t = st(&mut h).tabs.active_tab().expect("tab");
        (
            t.editor_scroll.map.line_for_y(t.editor_scroll.offset),
            t.preview_scroll.map.line_for_y(t.preview_scroll.offset),
        )
    };
    assert!(
        (el - pl).abs() < 3.0,
        "Top mode aligns top lines: editor={el}, preview={pl}"
    );
    let _ = shot(&mut h, "scroll-align-top");
}

#[cfg(feature = "pdf-view")]
fn filler(tag: &str, n: usize) -> String {
    (0..n)
        .map(|i| format!("{tag} filler paragraph {i} with a few words.\n\n"))
        .collect()
}

#[cfg(feature = "pdf-view")]
fn block_box(h: &mut H, path: &std::path::Path, line: u32) -> (f32, f32, f32, f32) {
    let m = &st(h).ui.md_preview;
    let (_, doc) = m.parsed(path).expect("parsed");
    let i = doc
        .blocks
        .iter()
        .position(|b| b.lines.start == line)
        .expect("block at line");
    let lines = doc.blocks[i].lines.clone();
    let top = m.tops_of(path).expect("tops")[i];
    let ht = m
        .block_rects
        .iter()
        .find(|(j, _)| *j == i)
        .map_or(0.0, |(_, r)| r.height());
    (top, ht, lines.start as f32, lines.end as f32)
}

#[cfg(feature = "pdf-view")]
#[test]
fn split_view_keeps_tall_blocks_and_embeds_aligned() {
    let fx = Fx::new();
    let typ = fx.notes().join("x.typ");
    std::fs::write(&typ, "= Title\n\nText\n").expect("typ");
    std::fs::write(
        fx.notes().join("Other.md"),
        "# Other\n\nFirst line of other.\n\nSecond paragraph.\n\nThird paragraph.\n\n$$\nE = m c^2\n$$\n",
    )
    .expect("other");
    let mut text = filler("A", 30);
    let mut marks = Vec::new();
    for (tag, block) in [
        ("typ", "![[x.typ]]"),
        (
            "mermaid",
            "```mermaid\nflowchart TD\n  A --> B\n  B --> C\n  C --> D\n  D --> E\n```",
        ),
        (
            "math",
            "$$\n\\sum_{i=0}^{n} \\frac{a_i}{b_i}\n\\int_0^1 x^2 \\, dx\n$$",
        ),
        ("note", "![[Other]]"),
    ] {
        marks.push((tag, text.lines().count() as u32));
        text.push_str(block);
        text.push_str("\n\n");
        text.push_str(&filler(tag, 30));
    }
    let path = fx.notes().join("Align.md");
    std::fs::write(&path, &text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.sidebar_visible = false;
    let mut h = harness(o);
    h.set_size(egui::vec2(1100.0, 720.0));
    st(&mut h).commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    steps(&mut h, 700);
    settle(&mut h);
    let line_px = st(&mut h).config.preview_font_size * 1.5;
    let mut report = Vec::new();
    let mut worst = 0.0f32;
    for (tag, line) in marks {
        for frac in [0.0f32, 0.5] {
            let mut off = (0.0, 0.0, 0.0);
            for _ in 0..12 {
                let (_, _, s, e) = block_box(&mut h, &path, line);
                let t = st(&mut h).tabs.active_tab_mut().expect("tab");
                let m = &t.editor_scroll.map;
                let row = m.y_for_line(s) - m.y_for_line(s - 1.0);
                let boxed = matches!(tag, "typ" | "note");
                let ys = m.y_for_line(s) + if boxed { row } else { 0.0 };
                let ye = m.y_for_line(e);
                t.editor_scroll.force = Some(ys + frac * (ye - ys));
                steps(&mut h, 100);
                st(&mut h)
                    .tabs
                    .active_tab_mut()
                    .expect("tab")
                    .resync = true;
                steps(&mut h, 400);
                if tag == "typ" {
                    for _ in 0..400 {
                        if st(&mut h).ui.pdf_preview.typ_page_textures(&typ) > 0 {
                            break;
                        }
                        steps(&mut h, 20);
                    }
                }
                let (top, ht, _, _) = block_box(&mut h, &path, line);
                let po = st(&mut h).tabs.active_tab().expect("tab").preview_scroll.offset;
                off = (po - (top + frac * ht), top, ht);
                if off.0.abs() < line_px {
                    break;
                }
            }
            report.push(format!(
                "{tag} at {frac}: preview off by {:.1}px (box top {:.0}, height {:.0})",
                off.0, off.1, off.2
            ));
            worst = worst.max(off.0.abs() / line_px);
            let _ = shot(&mut h, &format!("scroll-align-{tag}-{}", (frac * 100.0) as u32));
        }
    }
    eprintln!("{}", report.join("\n"));
    assert!(worst < 1.0, "worst misalignment {worst} lines:\n{}", report.join("\n"));
}

#[test]
fn caret_align_composes_with_typewriter_and_preview_wheel_scroll() {
    let (_fx, mut h, path) = open_split(&mixed_note(80), SyncAlign::Caret);
    st(&mut h).config.end_space = 0.5;
    st(&mut h).config.typewriter = true;
    st(&mut h).config.typewriter_height = 0.5;
    let mid = st(&mut h).docs.get(&path).expect("doc").text.len() / 2;
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    steps(&mut h, 400);

    h.get_by_role(Role::MultilineTextInput).focus();
    h.key_press(Key::ArrowDown);
    steps(&mut h, 400);

    let (ef, pf, _, _) = alignment_fractions(&mut h);
    assert!(
        (ef - 0.5).abs() < 0.04,
        "typewriter centered caret at 0.5: ef={ef}"
    );
    assert!(
        (pf - 0.5).abs() < 0.04,
        "preview aligned caret line at 0.5: pf={pf}"
    );
    let _ = shot(&mut h, "scroll-align-typewriter");

    let ed_before = st(&mut h).tabs.active_tab().expect("tab").editor_scroll.offset;
    let ed_rect = h.get_by_role(Role::MultilineTextInput).rect();
    let preview_pos = egui::pos2(ed_rect.right() + 180.0, ed_rect.center().y);
    wheel_over(&mut h, preview_pos, -600.0);
    let ed_after = st(&mut h).tabs.active_tab().expect("tab").editor_scroll.offset;
    assert!(
        ed_after - ed_before > 100.0,
        "preview wheel scroll drove editor: {ed_before} -> {ed_after}"
    );
    steps(&mut h, 250);
    let ed_held = st(&mut h).tabs.active_tab().expect("tab").editor_scroll.offset;
    assert!(
        (ed_held - ed_after).abs() < 1.0,
        "no coast-back or feedback loop after preview scroll: {ed_after} -> {ed_held}"
    );

    h.key_press(Key::ArrowDown);
    steps(&mut h, 400);
    let (ef2, pf2, _, _) = alignment_fractions(&mut h);
    assert!(
        (ef2 - 0.5).abs() < 0.04 && (pf2 - 0.5).abs() < 0.04,
        "next caret move re-centers typewriter and preview at 0.5: ef2={ef2}, pf2={pf2}"
    );
}
