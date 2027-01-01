use super::own_editor::{caret, click, open, open_dt, sel, st};
use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;

const NOTE: &str =
    "# Title\n\n**bold** and [[Other|alias]] and `code`\n- [ ] task\n- [x] done\n> quoted\n\n---\n";

fn width(h: &mut super::own_editor::H, a: usize, b: usize) -> f32 {
    caret(h, b).left() - caret(h, a).left()
}

#[test]
fn live_preview_conceals_outside_the_caret_line_and_swaps_with_the_caret() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Other.md"), "# Other\n").expect("write");
    let mut h = open(&fx, "Live.md", NOTE, true);
    let adv = width(&mut h, 0, 1);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    settle(&mut h);
    let l3 = NOTE.find("**bold**").unwrap_or(0);
    let and = l3 + "**bold** ".len();
    assert!(width(&mut h, 0, 2) > adv, "`# ` is shown on the caret line");
    let concealed = width(&mut h, l3, and);
    assert!(
        (concealed - 5.0 * adv).abs() < 1.5 * adv,
        "`**` hidden: {concealed} vs 5 chars of {adv}"
    );
    shot(&mut h, "live_top");
    h.key_press(Key::ArrowDown);
    h.key_press(Key::ArrowDown);
    settle(&mut h);
    let head = st(&mut h)
        .tabs
        .active_tab()
        .and_then(|t| t.cursor.clone())
        .map_or(0, |c| c.start);
    assert!(
        (l3..NOTE[l3..].find('\n').map_or(NOTE.len(), |e| l3 + e)).contains(&head),
        "the caret is in the bold line: {head}"
    );
    assert!(
        width(&mut h, 0, 2) < 0.5 * adv,
        "`# ` concealed once the caret left the heading"
    );
    let raw = width(&mut h, l3, and);
    assert!(
        (raw - 9.0 * adv).abs() < 0.5 * adv,
        "`**bold** ` in full on the caret line: {raw} vs 9 chars of {adv}"
    );
    shot(&mut h, "live_mid");
    assert_eq!(
        st(&mut h)
            .docs
            .get(&fx.notes().join("Live.md"))
            .map(|d| d.text.clone())
            .as_deref(),
        Some(NOTE),
        "display only"
    );
    h.key_press(Key::ArrowUp);
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    let alias = NOTE.find("alias").unwrap_or(0) + 2;
    let at = caret(&mut h, alias).center();
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    h.event(Event::PointerMoved(at));
    h.step();
    h.event(Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::COMMAND,
    });
    h.step();
    h.event(Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::COMMAND,
    });
    h.step();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    settle(&mut h);
    let active = st(&mut h)
        .tabs
        .active_tab()
        .map(|t| t.path.clone())
        .unwrap_or_default();
    assert!(
        active.ends_with("Other.md"),
        "Ctrl+click on the concealed link opened it: {active:?}"
    );
}

fn open_live(fx: &Fx, text: &str, at: usize, dt: f32) -> super::own_editor::H {
    let mut h = open_dt(fx, "Live2.md", text, true, dt);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at);
    }
    settle(&mut h);
    h
}

#[test]
fn a_double_click_on_a_rendered_line_selects_the_word_under_the_pointer() {
    let fx = Fx::new();
    let text = "top\n\n**bold** and [[Other|alias]] and x\n";
    let mut h = open_live(&fx, text, 0, 0.02);
    for _ in 0..20 {
        h.step();
    }
    let second = text.rfind(" and ").unwrap_or(0) + 2;
    let at = caret(&mut h, second).center();
    click(&mut h, at);
    click(&mut h, at);
    let and = text.rfind(" and ").unwrap_or(0) + 1;
    assert_eq!(
        sel(&mut h).0,
        and..and + 3,
        "the word that was under the pointer"
    );
}

#[test]
fn a_reload_that_adds_lines_above_the_caret_moves_the_source_line_with_the_caret() {
    let fx = Fx::new();
    let text = "**x**\n**y**\n";
    let mut h = open_live(&fx, text, 6, 0.25);
    let adv = width(&mut h, 6, 7);
    assert!(adv > 1.0);
    let p = fx.notes().join("Live2.md");
    std::fs::write(&p, format!("**z**\n{text}")).expect("write");
    let _ = st(&mut h).docs.reload(&p);
    settle(&mut h);
    assert!(
        width(&mut h, 6, 11) > 4.0 * adv,
        "the caret line `**x**` shows its source"
    );
    assert!(
        width(&mut h, 12, 17) < 2.0 * adv,
        "`**y**` is rendered: {} vs {adv}",
        width(&mut h, 12, 17)
    );
}

#[test]
fn a_press_on_a_rendered_line_puts_the_caret_there_and_selects_nothing_while_held() {
    let fx = Fx::new();
    let text = "top\n\n**bold** and [[Other|alias]] and x\n";
    let mut h = open_live(&fx, text, 0, 0.02);
    let and = text.rfind(" and ").unwrap_or(0) + 2;
    let at = caret(&mut h, and).center();
    h.hover_at(at);
    h.step();
    h.event(Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(
        sel(&mut h).0,
        and..and,
        "held: the caret at the pressed byte, nothing selected"
    );
    h.event(Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    assert_eq!(
        sel(&mut h).0,
        and..and,
        "released: still the caret at the pressed byte"
    );
}

fn wait_for(
    h: &mut super::own_editor::H,
    secs: u64,
    what: &str,
    cond: impl Fn(&mut super::own_editor::H) -> bool,
) {
    let t = std::time::Instant::now();
    while !cond(h) {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(secs),
            "timeout: {what}"
        );
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn edit_source(h: &mut super::own_editor::H) {
    let r = h.get_by_label("Edit source").rect();
    click(h, r.center());
    settle(h);
}

fn live_painted(h: &mut super::own_editor::H) -> usize {
    st(h).ui.editor.live_painted
}

#[cfg(feature = "typst")]
#[test]
fn a_display_formula_is_rendered_until_the_caret_enters_it() {
    let fx = Fx::new();
    let text = "top\n\n$$\nx^2 + y^2 = z^2\n$$\n\nend\n";
    let (start, body, end) = (
        text.find("$$").unwrap_or(0),
        text.find("x^2").unwrap_or(0),
        text.find("end").unwrap_or(0),
    );
    let mut h = open_live(&fx, text, 0, 0.05);
    wait_for(&mut h, 40, "the formula is rendered", |h| {
        live_painted(h) > 0
    });
    settle(&mut h);
    let line = caret(&mut h, 0).height();
    assert!(
        caret(&mut h, body).height() < 1.0,
        "the formula's source lines are concealed"
    );
    let block = caret(&mut h, start).height();
    assert!(
        block > line,
        "the formula's row is as tall as the formula: {block} vs a line of {line}"
    );
    shot(&mut h, "live2_math");
    let at = caret(&mut h, start).left_top() + egui::vec2(60.0, block / 2.0);
    click(&mut h, at);
    settle(&mut h);
    assert_eq!(
        sel(&mut h).0,
        0..0,
        "a click on the formula changes nothing"
    );
    assert!(live_painted(&mut h) > 0, "the formula stays rendered");
    edit_source(&mut h);
    assert_eq!(
        sel(&mut h).0,
        start..start,
        "its \"edit source\" button puts the caret at its first byte"
    );
    assert!(
        caret(&mut h, body).height() >= line * 0.9,
        "its source shows"
    );
    assert_eq!(live_painted(&mut h), 0, "and the formula is not painted");
    shot(&mut h, "live2_math_caret");
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(end..end);
    }
    settle(&mut h);
    assert!(
        caret(&mut h, body).height() < 1.0,
        "rendered again once the caret left"
    );
    h.key_press(Key::ArrowUp);
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    let head = sel(&mut h).0.start;
    assert!(
        (start..end).contains(&head),
        "Up from below enters the formula: {head}"
    );
    assert!(
        caret(&mut h, body).height() >= line * 0.9,
        "and shows its source"
    );
}

#[test]
fn an_image_line_shows_the_image_until_the_caret_enters_it() {
    let fx = Fx::new();
    std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png")).expect("copy");
    let text = "top\n\n![a picture](pic.png)\n\n![[pic.png|32]]\n\n![gone](missing.png)\n\nend\n";
    let (md, wiki, gone) = (
        text.find("![a").unwrap_or(0),
        text.find("![[").unwrap_or(0),
        text.find("![gone").unwrap_or(0),
    );
    let mut h = open_live(&fx, text, 0, 0.05);
    wait_for(&mut h, 10, "both images are decoded and painted", |h| {
        live_painted(h) >= 2
    });
    let line = caret(&mut h, 0).height();
    assert!(
        (caret(&mut h, md).height() - 56.0).abs() < 1.5,
        "the image's row: {}",
        caret(&mut h, md).height()
    );
    assert!(
        (caret(&mut h, wiki).height() - 32.0).abs() < 1.5,
        "the sized embed's row: {}",
        caret(&mut h, wiki).height()
    );
    assert!(
        (caret(&mut h, gone).height() - line).abs() < 1.0,
        "a missing image shows its source line"
    );
    shot(&mut h, "live2_image");
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(md + 2..md + 2);
    }
    settle(&mut h);
    assert!(
        (caret(&mut h, md).height() - line).abs() < 1.0,
        "the caret's image line shows its source"
    );
}

#[cfg(feature = "mermaid")]
#[test]
fn a_mermaid_fence_shows_its_diagram_until_the_caret_enters_it() {
    let fx = Fx::new();
    let text = "top\n\n```mermaid\nflowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C[Done]\n```\n\n```mermaid\nthis is not a diagram\n```\n\nend\n";
    let (start, body, bad) = (
        text.find("```").unwrap_or(0),
        text.find("flowchart").unwrap_or(0),
        text.find("this is").unwrap_or(0),
    );
    let mut h = open_live(&fx, text, 0, 0.05);
    wait_for(&mut h, 40, "both diagrams are done", |h| {
        live_painted(h) > 0 && caret(h, bad).height() > 1.0
    });
    settle(&mut h);
    let line = caret(&mut h, 0).height();
    assert!(
        caret(&mut h, body).height() < 1.0,
        "the diagram's source lines are concealed"
    );
    let block = caret(&mut h, start).height();
    assert!(
        block > 3.0 * line,
        "the fence's row is as tall as the diagram: {block} vs a line of {line}"
    );
    assert!(
        (caret(&mut h, bad).height() - line).abs() < 1.0,
        "a broken diagram shows its source"
    );
    shot(&mut h, "live2_mermaid");
    let at = caret(&mut h, start).left_top() + egui::vec2(20.0, block / 2.0);
    click(&mut h, at);
    settle(&mut h);
    assert_eq!(
        sel(&mut h).0,
        0..0,
        "a click on the diagram changes nothing"
    );
    edit_source(&mut h);
    assert_eq!(
        sel(&mut h).0,
        start..start,
        "its \"edit source\" button puts the caret at its first byte"
    );
    assert!(
        caret(&mut h, body).height() >= line * 0.9,
        "its source shows"
    );
    assert_eq!(live_painted(&mut h), 0, "and the diagram is not painted");
    shot(&mut h, "live2_mermaid_caret");
}

#[cfg(feature = "d2")]
#[test]
fn a_d2_fence_shows_its_diagram_in_live_preview() {
    let fx = Fx::new();
    let text = "top\n\n```d2\nserver -> db: queries\ndb.shape: cylinder\n```\n\nend\n";
    let (start, body) = (
        text.find("```").unwrap_or(0),
        text.find("server").unwrap_or(0),
    );
    let mut h = open_live(&fx, text, 0, 0.05);
    wait_for(&mut h, 60, "the diagram is rendered", |h| {
        live_painted(h) > 0
    });
    settle(&mut h);
    let line = caret(&mut h, 0).height();
    assert!(
        caret(&mut h, body).height() < 1.0,
        "the source is concealed"
    );
    assert!(caret(&mut h, start).height() > 3.0 * line);
    shot(&mut h, "live2_d2");
}

#[cfg(all(feature = "mermaid", not(feature = "d2")))]
#[test]
fn without_the_d2_feature_a_d2_fence_is_code() {
    let fx = Fx::new();
    let text = "top\n\n```d2\nserver -> db\n```\n\nend\n";
    let mut h = open_live(&fx, text, 0, 0.25);
    let line = caret(&mut h, 0).height();
    let body = text.find("server").unwrap_or(0);
    assert!(
        (caret(&mut h, body).height() - line).abs() < 1.0,
        "the d2 source shows as code"
    );
    assert_eq!(live_painted(&mut h), 0);
}

#[cfg(not(feature = "mermaid"))]
#[test]
fn without_the_mermaid_feature_a_mermaid_fence_is_code() {
    let fx = Fx::new();
    let text = "top\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\nend\n";
    let mut h = open_live(&fx, text, 0, 0.25);
    let line = caret(&mut h, 0).height();
    let body = text.find("flowchart").unwrap_or(0);
    assert!(
        (caret(&mut h, body).height() - line).abs() < 1.0,
        "the diagram's source shows as code"
    );
    assert_eq!(live_painted(&mut h), 0);
}

#[test]
fn a_code_block_hides_its_fences_until_the_caret_enters_it() {
    let fx = Fx::new();
    let text = "top\n\n```rust\nfn main() {}\n```\n\nend\n";
    let (open, body) = (text.find("```").unwrap_or(0), text.find("fn").unwrap_or(0));
    let mut h = open_live(&fx, text, 0, 0.25);
    let adv = width(&mut h, 0, 1);
    let line = caret(&mut h, 0).height();
    assert!(
        width(&mut h, open, open + 7) < 0.5 * adv,
        "the opening fence is concealed"
    );
    assert!(
        (caret(&mut h, open).height() - line).abs() < 1.0,
        "and keeps a row"
    );
    assert!(
        (width(&mut h, body, body + 2) - 2.0 * adv).abs() < 0.5 * adv,
        "the body shows as it is"
    );
    shot(&mut h, "live2_code");
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(body..body);
    }
    settle(&mut h);
    assert!(
        width(&mut h, open, open + 7) > 6.0 * adv,
        "the caret in the block shows its fences"
    );
}

#[test]
fn a_task_item_shows_its_box_without_a_bullet() {
    let fx = Fx::new();
    let text = "top\n- [ ] task\n- item\n";
    let mut h = open_live(&fx, text, 0, 0.25);
    let adv = width(&mut h, 0, 1);
    let (l, t) = (
        text.find("- [").unwrap_or(0),
        text.find("task").unwrap_or(0),
    );
    let w = width(&mut h, l, t);
    assert!(
        (w - 2.0 * adv).abs() < 0.6 * adv,
        "`☐ ` before the text: {w} vs 2 chars of {adv}"
    );
    let i = text.find("- item").unwrap_or(0);
    assert!(
        (width(&mut h, i, i + 2) - 2.0 * adv).abs() < 0.6 * adv,
        "a plain item keeps its bullet"
    );
}

#[test]
fn a_block_at_the_end_of_the_note_shows_its_source_for_a_caret_at_the_text_end() {
    let fx = Fx::new();
    let text = "top\n\n```\nx\n```\n";
    let open = text.find("```").unwrap_or(0);
    let mut h = open_live(&fx, text, 0, 0.25);
    let adv = width(&mut h, 0, 1);
    let line = caret(&mut h, 0).height();
    assert!(
        width(&mut h, open, open + 3) < 0.5 * adv,
        "the fence is concealed"
    );
    assert!(
        caret(&mut h, text.len()).height() >= line * 0.9,
        "the row after the final line break keeps its height"
    );
    let below = caret(&mut h, 0).left_top() + egui::vec2(10.0, 300.0);
    click(&mut h, below);
    settle(&mut h);
    assert_eq!(
        sel(&mut h).0,
        text.len()..text.len(),
        "a click below the text: the caret at its end"
    );
    assert!(
        width(&mut h, open, open + 3) > 2.0 * adv,
        "the block it touches shows its source"
    );
    assert!(
        caret(&mut h, text.len()).height() >= line * 0.9,
        "and the caret has a row"
    );
}

#[test]
fn the_pointer_is_a_text_caret_over_the_text_in_live_and_source() {
    let fx = Fx::new();
    let text = "top\n\nplain words here\n";
    let mut h = open_live(&fx, text, 0, 0.02);
    for mode in [ViewMode::Live, ViewMode::Source] {
        st(&mut h).commands.push(Command::SetViewMode(mode));
        settle(&mut h);
        let at = caret(&mut h, text.find("words").unwrap_or(0) + 2).center();
        h.hover_at(at);
        h.step();
        h.step();
        assert_eq!(
            h.output().platform_output.cursor_icon,
            egui::CursorIcon::Text,
            "{mode:?}"
        );
    }
}

#[test]
fn a_table_stays_a_grid_while_the_caret_edits_a_cell() {
    let fx = Fx::new();
    let text = "top\n\n| Name | Qty | Note |\n|:-----|----:|:----:|\n| apple | 3 | **ripe** |\n| pear | 10 | - |\n| plum | 1. | `a\\|b` |\n\nend\n";
    let path = fx.notes().join("Live2.md");
    let doc = |h: &mut super::own_editor::H| {
        st(h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let at = |s: &str| text.find(s).unwrap_or(0);
    let (head, pear, ripe, end) = (at("| Name"), at("pear"), at("**ripe**"), at("end"));
    let mut h = open_live(&fx, text, 0, 0.25);
    let adv = width(&mut h, 0, 1);
    let line = caret(&mut h, 0).height();
    let left = caret(&mut h, 0).left();
    assert!(
        caret(&mut h, head).height() > line + 4.0,
        "a grid row is taller than a line: {} vs {line}",
        caret(&mut h, head).height()
    );
    assert!(
        live_painted(&mut h) >= 5,
        "the rows are painted: {}",
        live_painted(&mut h)
    );
    assert!(
        (width(&mut h, ripe, ripe + 8) - 4.0 * adv).abs() < 0.5 * adv,
        "`**` concealed in a cell"
    );
    shot(&mut h, "live3_table");
    let row = caret(&mut h, at("| pear"));
    click(&mut h, egui::pos2(left + 6.0 + 1.25 * adv, row.center().y));
    settle(&mut h);
    assert_eq!(
        sel(&mut h).0,
        pear + 1..pear + 1,
        "the caret at the byte under the pointer"
    );
    assert!(caret(&mut h, head).height() > line + 4.0, "the grid stays");
    assert!(
        (caret(&mut h, pear + 1).left() - (left + 6.0 + adv)).abs() < 0.5 * adv,
        "the caret is drawn in the cell"
    );
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(ripe + 3..ripe + 3);
    }
    settle(&mut h);
    let w = width(&mut h, ripe, ripe + 2);
    assert!(
        (w - 2.0 * adv).abs() < 0.5 * adv,
        "the caret's cell shows its source: `**` is {w} wide, a char {adv}"
    );
    assert!(
        caret(&mut h, ripe + 8).top() > caret(&mut h, ripe).top(),
        "and wraps"
    );
    assert!(caret(&mut h, head).height() > line + 4.0, "the grid stays");
    shot(&mut h, "live3_table_caret");
    h.event(Event::Text("x".into()));
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        text.replacen("**ripe**", "**rxipe**", 1),
        "typing edits the cell, nothing else"
    );
    assert_eq!(sel(&mut h).0, ripe + 4..ripe + 4);
    assert!(caret(&mut h, head).height() > line + 4.0, "still a grid");
    shot(&mut h, "live3_table_typed");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(doc(&mut h), text, "undone");
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(pear..pear);
    }
    settle(&mut h);
    h.key_press(Key::ArrowLeft);
    settle(&mut h);
    assert_eq!(
        sel(&mut h).0,
        ripe + 8..ripe + 8,
        "Left from `pear`: the end of `**ripe**`"
    );
    h.key_press(Key::ArrowRight);
    settle(&mut h);
    assert_eq!(sel(&mut h).0, pear..pear, "and Right back");
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    assert_eq!(
        sel(&mut h).0,
        at("apple")..at("apple"),
        "Up: the cell above"
    );
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    let c = sel(&mut h).0.start;
    assert!(
        (at("Name")..at("Name") + 4).contains(&c),
        "Up again: the header, the delimiter row skipped: {c}"
    );
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    assert_eq!(
        sel(&mut h).0.start,
        head - 1,
        "Up from the header: out of the table"
    );
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(ripe..pear);
    }
    settle(&mut h);
    let hh = caret(&mut h, head).height();
    assert!(
        hh > line + 4.0,
        "still a grid: {hh} vs {line} sel {:?}",
        sel(&mut h)
    );
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(end..end);
    }
    settle(&mut h);
    assert!(
        caret(&mut h, head).height() > line + 4.0,
        "a grid again once the caret left"
    );
    let row = caret(&mut h, at("| pear"));
    click(
        &mut h,
        egui::pos2(
            left + 5.0 * adv + 12.0 + 6.0 + adv + 0.25 * adv,
            row.center().y,
        ),
    );
    settle(&mut h);
    assert_eq!(sel(&mut h).0, at("10")..at("10"), "a right-aligned cell");
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(end..end);
    }
    settle(&mut h);
    h.key_press(Key::ArrowUp);
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    let c = sel(&mut h).0.start;
    assert!(
        (at("plum")..at("plum") + 4).contains(&c),
        "Up from below enters the last row's cell under the caret: {c}"
    );
}

#[test]
fn tab_enter_and_esc_in_a_table_and_leaving_pads_it() {
    let fx = Fx::new();
    let text = "top\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nend\n";
    let path = fx.notes().join("Live2.md");
    let doc = |h: &mut super::own_editor::H| {
        st(h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let one = text.find('1').unwrap_or(0);
    let mut h = open_live(&fx, text, one + 1, 0.25);
    h.key_press(Key::Tab);
    settle(&mut h);
    assert_eq!(
        sel(&mut h).0.start,
        text.find('2').unwrap_or(0) + 1,
        "Tab: the next cell"
    );
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    settle(&mut h);
    assert_eq!(sel(&mut h).0.start, one + 1, "Shift+Tab: back");
    h.key_press(Key::Tab);
    h.key_press(Key::Tab);
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        "top\n\n| a   | b   |\n| --- | --- |\n| 1   | 2   |\n|     |     |\n\nend\n",
        "Tab past the last cell: a new row"
    );
    h.event(Event::Text("z".into()));
    h.key_press(Key::Enter);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    settle(&mut h);
    let typed = doc(&mut h);
    assert_eq!(
        typed,
        "top\n\n| a   | b   |\n| --- | --- |\n| 1   | 2   |\n| z   |     |\n| <br>    |     |\n\nend\n",
        "Enter in the last row: a new row; Shift+Enter: `<br>`"
    );
    shot(&mut h, "live3_table_keys");
    h.key_press(Key::Escape);
    settle(&mut h);
    let padded = "top\n\n| a    | b   |\n| ---- | --- |\n| 1    | 2   |\n| z    |     |\n| <br> |     |\n\nend\n";
    assert_eq!(doc(&mut h), padded, "leaving pads the table");
    assert_eq!(
        sel(&mut h).0.start,
        padded.find("\n\nend").unwrap_or(0) + 1,
        "Esc: the line below the table"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(doc(&mut h), typed, "one Ctrl+Z takes the padding back");
}

#[test]
fn a_table_key_held_back_while_the_note_is_emptied_runs_and_the_view_goes_idle() {
    let fx = Fx::new();
    let text = "a | b\n--|--\n1 | 2\n";
    let path = fx.notes().join("Live2.md");
    let mut h = open_live(&fx, text, text.find('1').unwrap_or(0) + 1, 0.25);
    for (key, modifiers) in [
        (Key::A, Modifiers::COMMAND),
        (Key::Backspace, Modifiers::NONE),
        (Key::Enter, Modifiers::NONE),
    ] {
        h.input_mut().events.push(Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
    }
    h.step();
    settle(&mut h);
    let doc = st(&mut h)
        .docs
        .get(&path)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    assert_eq!(doc, "\n", "the held-back Enter ran on the empty note");
    wait_background_idle(&mut h);
}

#[test]
fn a_cell_keeps_its_pipes_and_a_table_at_the_note_end_is_left_by_esc() {
    let fx = Fx::new();
    let text = "top\n\n| ab | c |\n|---|---|\n| 1 | 2 |\n";
    let path = fx.notes().join("Live2.md");
    let doc = |h: &mut super::own_editor::H| {
        st(h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let ab = text.find("ab").unwrap_or(0);
    let mut h = open_live(&fx, text, ab + 2, 0.25);
    for _ in 0..3 {
        h.key_press(Key::Backspace);
        settle(&mut h);
    }
    assert_eq!(
        doc(&mut h),
        "top\n\n|  | c |\n|---|---|\n| 1 | 2 |\n",
        "the third Backspace stops at the cell's start"
    );
    assert_eq!(sel(&mut h).0, ab..ab);
    let one = text.find('1').unwrap_or(0) - 2;
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(one + 1..one + 1);
    }
    settle(&mut h);
    h.event(Event::Paste("x\ny\n".into()));
    settle(&mut h);
    h.event(Event::Text("|".into()));
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        "top\n\n|  | c |\n|---|---|\n| 1x<br>y\\| | 2 |\n"
    );
    h.key_press(Key::Escape);
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        "top\n\n|           | c   |\n| --------- | --- |\n| 1x<br>y\\| | 2   |\n",
        "left and padded"
    );
    assert_eq!(
        sel(&mut h).0.start,
        doc(&mut h).len(),
        "the caret at the text's end"
    );
}

#[test]
fn keys_in_the_frame_of_an_edit_use_the_edited_text() {
    let fx = Fx::new();
    let text = "top\n\n| ab | c |\n|---|---|\n| 1 | 2 |\n\nend\n";
    let path = fx.notes().join("Live2.md");
    let doc = |h: &mut super::own_editor::H| {
        st(h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let ab = text.find("ab").unwrap_or(0);
    let mut h = open_live(&fx, text, ab + 2, 0.25);
    let frame = |h: &mut super::own_editor::H, events: Vec<Event>| {
        h.input_mut().events.extend(events);
        h.step();
        settle(h);
    };
    let key = |key: Key, modifiers: Modifiers| {
        [true, false].map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
    };
    frame(
        &mut h,
        [
            vec![Event::Text("xy".into())],
            key(Key::Backspace, Modifiers::NONE).to_vec(),
        ]
        .concat(),
    );
    assert_eq!(
        doc(&mut h),
        text.replacen("ab", "abx", 1),
        "only the `y` deleted"
    );
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(ab + 3..ab + 3);
    }
    settle(&mut h);
    frame(
        &mut h,
        [
            vec![Event::Text("x".into())],
            key(Key::Backspace, Modifiers::NONE).to_vec(),
        ]
        .concat(),
    );
    assert_eq!(
        doc(&mut h),
        text.replacen("ab", "abx", 1),
        "only the `x` deleted"
    );
    let text = doc(&mut h);
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(3..3);
    }
    settle(&mut h);
    frame(
        &mut h,
        vec![Event::Text("q".into()), Event::Paste("1|2\n3".into())],
    );
    frame(
        &mut h,
        [
            vec![Event::Text("r".into())],
            key(Key::Enter, Modifiers::SHIFT).to_vec(),
        ]
        .concat(),
    );
    let padded = "| abx | c   |\n| --- | --- |\n| 1   | 2   |";
    let expect = text.replacen("top", "topq1|2\n3r\n", 1).replacen(
        "| abx | c |\n|---|---|\n| 1 | 2 |",
        padded,
        1,
    );
    assert_eq!(
        doc(&mut h),
        expect,
        "above the table: a plain paste and line break (the table edited above is padded on leaving)"
    );
}

#[test]
fn another_note_in_the_view_is_not_padded_for_the_table_edited_before() {
    let fx = Fx::new();
    let text = "top\n\n| ab | c |\n|---|---|\n| 1 | 2 |\n\nend\n";
    let other = fx.notes().join("Other.md");
    let b = "top\n\n| x |   y |\n|---|---|\n| 1 | 2 |\n\nend\n";
    std::fs::write(&other, b).expect("write");
    let ab = text.find("ab").unwrap_or(0);
    let mut h = open_live(&fx, text, ab + 2, 0.25);
    h.event(Event::Text("z".into()));
    settle(&mut h);
    st(&mut h).commands.push(Command::OpenPath {
        path: other.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    settle(&mut h);
    for at in [0, b.len() - 2] {
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(at..at);
        }
        settle(&mut h);
    }
    let d = st(&mut h)
        .docs
        .get(&other)
        .map(|d| (d.text.clone(), d.is_dirty()));
    assert_eq!(d, Some((b.to_string(), false)), "untouched");
}

#[test]
fn table_commands_and_the_context_menu_edit_the_table_at_the_caret() {
    use egui_kittest::kittest::Queryable;
    use iron_sheets::command::{Align, TableOp as Op};
    let fx = Fx::new();
    let text = "top\n\n| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n";
    let path = fx.notes().join("Live2.md");
    let doc = |h: &mut super::own_editor::H| {
        st(h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let three = text.find('3').unwrap_or(0);
    let mut h = open_live(&fx, text, three, 0.25);
    st(&mut h)
        .commands
        .push(Command::Table(Op::InsertCol { right: false }));
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        "top\n\n|     | a   | b   |\n| --- | --- | --- |\n|     | 1   | 2   |\n|     | 3   | 4   |\n",
        "a column left"
    );
    st(&mut h)
        .commands
        .push(Command::Table(Op::Align(Align::Center)));
    settle(&mut h);
    assert!(doc(&mut h).contains("| :-: |"), "centred: {}", doc(&mut h));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(doc(&mut h), text, "one undo step each");
    let p = caret(&mut h, three).center();
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Cut").is_some(),
        "the menu is open"
    );
    h.get_by_label_contains("Table").click();
    settle(&mut h);
    h.get_by_label_contains("Delete row").click();
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        "top\n\n| a   | b   |\n| --- | --- |\n| 1   | 2   |\n",
        "the row deleted"
    );
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    settle(&mut h);
    let before = doc(&mut h);
    st(&mut h).commands.push(Command::Table(Op::DeleteRow));
    settle(&mut h);
    assert_eq!(doc(&mut h), before);
}

#[test]
fn a_numbered_task_item_shows_a_box_that_toggles() {
    let fx = Fx::new();
    let text = "top\n1. [ ] first\n";
    let path = fx.notes().join("Live2.md");
    let mut h = open_live(&fx, text, 0, 0.25);
    let open = text.find('[').unwrap_or(0);
    let (a, b) = (caret(&mut h, open), caret(&mut h, open + 1));
    click(
        &mut h,
        egui::pos2((a.left() + b.left()) / 2.0, a.center().y),
    );
    settle(&mut h);
    assert_eq!(
        st(&mut h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .as_deref(),
        Some("top\n1. [x] first\n")
    );
}

#[test]
fn a_click_on_a_task_box_toggles_it_and_undo_reverts_it() {
    let fx = Fx::new();
    let text = "top\n- [ ] task\n* [x] done\n";
    let path = fx.notes().join("Live2.md");
    let doc = |h: &mut super::own_editor::H| {
        st(h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let mut h = open_live(&fx, text, 0, 0.25);
    shot(&mut h, "live2_task_boxes");
    let box_at = |h: &mut super::own_editor::H, open: usize| {
        let (a, b) = (caret(h, open), caret(h, open + 1));
        egui::pos2((a.left() + b.left()) / 2.0, a.center().y)
    };
    let p = box_at(&mut h, text.find("[ ]").unwrap_or(0));
    click(&mut h, p);
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        "top\n- [x] task\n* [x] done\n",
        "the box is checked"
    );
    assert_eq!(sel(&mut h).0, 0..0, "the caret did not move");
    let p = box_at(&mut h, text.find("[x]").unwrap_or(0));
    click(&mut h, p);
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        "top\n- [x] task\n* [ ] done\n",
        "a checked box too"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        "top\n- [x] task\n* [x] done\n",
        "one undo step per toggle"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(doc(&mut h), text, "undone");
    let t = text.find("task").unwrap_or(0) + 2;
    let p = caret(&mut h, t).center();
    click(&mut h, p);
    settle(&mut h);
    assert_eq!(
        (sel(&mut h).0, doc(&mut h).as_str()),
        (t..t, text),
        "a press on the text places the caret"
    );
}

#[test]
fn a_press_on_brackets_that_are_no_task_box_toggles_nothing() {
    let fx = Fx::new();
    let text =
        "top\n- [a] note\n-[ ] x\n1.[ ] y\n\npara\n\n    - [ ] indented\n\n```\n- [ ] code\n```\n";
    let path = fx.notes().join("Live2.md");
    let mut h = open_live(&fx, text, 0, 0.25);
    let opens: Vec<usize> = ["[a]", "-[ ] x", "1.[ ]", "- [ ] indented", "- [ ] code"]
        .iter()
        .map(|k| text.find(k).unwrap_or(0) + k.find('[').unwrap_or(0))
        .collect();
    for open in opens {
        let p = caret(&mut h, open).center();
        click(&mut h, p);
        settle(&mut h);
        assert_eq!(
            st(&mut h)
                .docs
                .get(&path)
                .map(|d| d.text.clone())
                .as_deref(),
            Some(text),
            "at {open}"
        );
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(0..0);
        }
        settle(&mut h);
    }
}

#[test]
fn a_callout_shows_its_type_as_a_label_until_the_caret_enters_its_line() {
    let fx = Fx::new();
    let text = "top\n\n> [!warning]- Careful\n> body **text**\n\nend\n";
    let open = text.find("[!").unwrap_or(0);
    let mut h = open_live(&fx, text, 0, 0.25);
    let adv = width(&mut h, 0, 1);
    assert!(width(&mut h, open, open + 2) < 0.5 * adv, "`[!` hidden");
    assert!(
        (width(&mut h, open + 2, open + 9) - 7.0 * adv).abs() < 0.5 * adv,
        "the type shows"
    );
    assert!(
        width(&mut h, open + 9, open + 11) < 0.5 * adv,
        "`]-` hidden"
    );
    shot(&mut h, "live3_callout");
    let title = text.find("Careful").unwrap_or(0);
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(title..title);
    }
    settle(&mut h);
    let w = width(&mut h, open, open + 11);
    assert!(
        w > 10.5 * adv,
        "the caret's line shows its source: {w} vs 11 chars of {adv}"
    );
    let body = text.find("**text").unwrap_or(0);
    assert!(
        width(&mut h, body, body + 2) < 0.5 * adv,
        "the other lines stay rendered"
    );
    shot(&mut h, "live3_callout_caret");
}

#[test]
fn a_wide_table_wraps_its_widest_cells() {
    let fx = Fx::new();
    let long = "many words in one cell ".repeat(12);
    let text = format!("top\n\n| key | text |\n|---|---|\n| a | {long}|\n\nend\n");
    let row = text.find("| a").unwrap_or(0);
    let mut h = open_live(&fx, &text, 0, 0.25);
    let line = caret(&mut h, 0).height();
    let r = caret(&mut h, row);
    assert!(
        r.height() > 2.0 * line,
        "the long cell wraps: its row is {} tall, a line {line}",
        r.height()
    );
    shot(&mut h, "live3_table_wide");
}

#[cfg(feature = "typst")]
#[test]
fn inline_formulas_are_rendered_until_the_caret_enters_their_line() {
    let fx = Fx::new();
    let text = "top\n\nsee $x^2 + 1$ and $a/b$ here\n\nbad $\\frac{a$ one\n\nend\n";
    let (f, bad) = (
        text.find("$x").unwrap_or(0),
        text.find("$\\frac").unwrap_or(0),
    );
    let mut h = open_live(&fx, text, 0, 0.05);
    wait_for(&mut h, 40, "the formulas are rendered", |h| {
        live_painted(h) >= 2
    });
    settle(&mut h);
    let adv = width(&mut h, 0, 1);
    let gap = width(&mut h, f, f + 1);
    assert!(
        gap > 2.0 * adv,
        "the formula's `$` is a gap as wide as the formula: {gap} vs a char of {adv}"
    );
    assert!(
        width(&mut h, f + 1, f + 9) < 0.5 * adv,
        "the rest of its source is concealed"
    );
    shot(&mut h, "live3_math_inline");
    assert!(
        width(&mut h, bad, bad + 9) > 8.5 * adv,
        "a failed formula shows its source"
    );
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(f + 3..f + 3);
    }
    settle(&mut h);
    let w = width(&mut h, f, f + 9);
    assert!(
        w > 8.5 * adv,
        "the caret's line shows the source: {w} vs 9 chars of {adv}"
    );
    assert_eq!(live_painted(&mut h), 0, "and no formula is painted");
    shot(&mut h, "live3_math_inline_caret");
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    settle(&mut h);
    assert!(
        width(&mut h, f, f + 1) > 2.0 * adv,
        "rendered again once the caret left"
    );
}

#[test]
fn front_matter_is_a_properties_block_until_the_caret_enters_it() {
    let fx = Fx::new();
    let text = "---\ntitle: Demo note\ntags: [a, b]\n---\n\n# Body\n\ntext\n";
    let (title, close, end) = (
        text.find("Demo").unwrap_or(0),
        text.find("---\n\n").unwrap_or(0),
        text.find("text\n").unwrap_or(0),
    );
    let mut h = open_live(&fx, text, end, 0.25);
    let line = caret(&mut h, end).height();
    assert!(
        caret(&mut h, 0).height() < 0.5 * line,
        "the opening `---` is a thin row: {} vs a line of {line}",
        caret(&mut h, 0).height()
    );
    assert!(
        caret(&mut h, close).height() < 0.5 * line,
        "and the closing one"
    );
    assert!(
        caret(&mut h, title).height() >= 0.9 * line,
        "the properties are rows of text"
    );
    shot(&mut h, "live3_front_matter");
    let at = caret(&mut h, title).center();
    click(&mut h, at);
    settle(&mut h);
    assert!(
        (title..title + 9).contains(&sel(&mut h).0.start),
        "the click put the caret in the value: {:?}",
        sel(&mut h).0
    );
    assert!(
        caret(&mut h, 0).height() >= 0.9 * line,
        "a caret in it shows its source"
    );
    shot(&mut h, "live3_front_matter_caret");
}

#[test]
fn a_note_opens_with_its_front_matter_as_a_properties_block() {
    let fx = Fx::new();
    let text = "---\ntitle: Demo note\n---\n\ntext\n";
    let p = fx.notes().join("Fm.md");
    std::fs::write(&p, text).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.25);
    st(&mut h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    settle(&mut h);
    assert_eq!(sel(&mut h).0, 0..0, "the caret starts at the note's start");
    let line = caret(&mut h, text.find("text").unwrap_or(0)).height();
    assert!(
        caret(&mut h, 0).height() < 0.5 * line,
        "the front matter is a properties block: {} vs a line of {line}",
        caret(&mut h, 0).height()
    );
    shot(&mut h, "live3_front_matter_open");
    h.key_press(Key::ArrowDown);
    settle(&mut h);
    assert!(
        caret(&mut h, 0).height() >= 0.9 * line,
        "a key move into it shows its source"
    );
}

#[test]
fn inline_html_tags_are_hidden_and_their_text_styled() {
    let fx = Fx::new();
    let text = "intro\n\npress <kbd>Ctrl</kbd>+<kbd>C</kbd> and x<sup>2</sup>\n\nend\n";
    let (open, end) = (
        text.find("<kbd>").unwrap_or(0),
        text.find("end\n").unwrap_or(0),
    );
    let mut h = open_live(&fx, text, end, 0.25);
    let tag_w = caret(&mut h, open + 5).left() - caret(&mut h, open).left();
    assert!(tag_w.abs() < 2.0, "`<kbd>` takes no room: {tag_w}");
    shot(&mut h, "live_inline_html");
    let at = caret(&mut h, open + 6).center();
    click(&mut h, at);
    settle(&mut h);
    let tag_w = caret(&mut h, open + 5).left() - caret(&mut h, open).left();
    assert!(
        tag_w > 20.0,
        "with the caret on the line the tag shows: {tag_w}"
    );
    shot(&mut h, "live_inline_html_caret");
}

#[test]
fn a_tables_edit_source_button_shows_its_markdown_until_the_caret_leaves() {
    let fx = Fx::new();
    let text = "top\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nend\n";
    let (head, end) = (text.find("| a").unwrap_or(0), text.find("end").unwrap_or(0));
    let mut h = open_live(&fx, text, 0, 0.25);
    let line = caret(&mut h, 0).height();
    assert!(caret(&mut h, head).height() > line + 4.0, "a grid row");
    edit_source(&mut h);
    assert_eq!(sel(&mut h).0, head..head, "the caret at the table's start");
    assert!(
        (caret(&mut h, head).height() - line).abs() < 1.0,
        "its rows are source lines"
    );
    shot(&mut h, "live_table_source");
    let at = caret(&mut h, end).center();
    click(&mut h, at);
    settle(&mut h);
    assert!(
        caret(&mut h, head).height() > line + 4.0,
        "a grid again once the caret left"
    );
}

#[test]
fn table_plus_buttons_and_the_row_menu_edit_the_table() {
    let fx = Fx::new();
    let text = "top\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nend\n";
    let path = fx.notes().join("Live2.md");
    let doc = |h: &mut super::own_editor::H| {
        st(h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let mut h = open_live(&fx, text, 0, 0.25);
    let by = |h: &mut super::own_editor::H, name: &str| h.get_by_label(name).rect().center();
    let hover = |h: &mut super::own_editor::H, at: usize| {
        let c = caret(h, at).center();
        h.hover_at(c);
        h.step();
        h.step();
    };
    hover(&mut h, text.find("| a").unwrap_or(0) + 2);
    shot(&mut h, "live_table_controls");
    let p = by(&mut h, "Add column");
    click(&mut h, p);
    settle(&mut h);
    assert!(
        doc(&mut h).contains("| a   | b   |     |"),
        "a third column: {:?}",
        doc(&mut h)
    );
    let p = by(&mut h, "Add row");
    click(&mut h, p);
    settle(&mut h);
    let t = doc(&mut h);
    assert_eq!(
        t.lines().filter(|l| l.starts_with('|')).count(),
        4,
        "a new row: {t:?}"
    );
    let one = t.find("| 1").unwrap_or(0) + 2;
    hover(&mut h, one);
    let p = by(&mut h, "Row");
    click(&mut h, p);
    let p = by(&mut h, "Clear row");
    click(&mut h, p);
    settle(&mut h);
    assert!(
        !doc(&mut h).contains('1'),
        "the row is cleared: {:?}",
        doc(&mut h)
    );
}

#[test]
fn the_column_menu_deletes_a_column() {
    let fx = Fx::new();
    let text = "top\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nend\n";
    let path = fx.notes().join("Live2.md");
    let mut h = open_live(&fx, text, 0, 0.25);
    let c = caret(&mut h, text.find("| b").unwrap_or(0) + 2).center();
    h.hover_at(c);
    h.step();
    h.step();
    let p = h.get_by_label("Column").rect().center();
    click(&mut h, p);
    let p = h.get_by_label("Delete column").rect().center();
    click(&mut h, p);
    settle(&mut h);
    let t = st(&mut h)
        .docs
        .get(&path)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    assert!(
        t.contains("| a   |\n") && !t.contains('b') && !t.contains('2'),
        "column b is gone: {t:?}"
    );
}

#[test]
fn a_block_of_cells_is_selected_copied_cleared_and_typed_over() {
    let fx = Fx::new();
    let text = "top\n\n| a | b | c |\n|---|---|---|\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n\nend\n";
    let path = fx.notes().join("Live2.md");
    let doc = |h: &mut super::own_editor::H| {
        st(h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let mut h = open_live(&fx, text, 0, 0.25);
    let line = caret(&mut h, 0).height();
    let head = text.find("| a").unwrap_or(0);
    super::own_editor::drag_bytes(
        &mut h,
        text.find('2').unwrap_or(0),
        text.find('6').unwrap_or(0),
    );
    settle(&mut h);
    assert!(caret(&mut h, head).height() > line + 4.0, "still a grid");
    shot(&mut h, "live_table_block");
    let copied = super::own_editor::copy_key(&mut h, Modifiers::COMMAND, Key::C);
    assert_eq!(copied, "2\t3\n5\t6");
    h.key_press(Key::Delete);
    settle(&mut h);
    let t = doc(&mut h);
    assert!(
        t.contains("| 1   |     |     |") && t.contains("| 4   |     |     |"),
        "the block is empty: {t:?}"
    );
    super::own_editor::drag_bytes(&mut h, t.find('1').unwrap_or(0), t.find('4').unwrap_or(0));
    settle(&mut h);
    h.event(egui::Event::Text("z".into()));
    settle(&mut h);
    let t = doc(&mut h);
    assert!(!t.contains('1') && t.contains("| z"), "typed over: {t:?}");
}

#[test]
fn undoing_a_plus_keeps_the_grid() {
    let fx = Fx::new();
    let text = "top\n\n| test | 123  |\n| ---- | ---- |\n| bla  | test |\n| bla  |      |\n\nend\n";
    let path = fx.notes().join("Live2.md");
    let mut h = open_live(&fx, text, 0, 0.25);
    let line = caret(&mut h, 0).height();
    let head = text.find("| test").unwrap_or(0);
    let c = caret(&mut h, text.find("bla").unwrap_or(0) + 1).center();
    click(&mut h, c);
    settle(&mut h);
    for name in ["Add column", "Add row"] {
        let c = caret(&mut h, head + 2).center();
        h.hover_at(c);
        h.step();
        h.step();
        let p = h.get_by_label(name).rect().center();
        click(&mut h, p);
        settle(&mut h);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
        let t = st(&mut h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default();
        assert_eq!(t, text, "{name}: undone");
        assert!(
            caret(&mut h, head).height() > line + 4.0,
            "{name}: still a grid, sel {:?}",
            sel(&mut h)
        );
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        settle(&mut h);
        assert!(
            caret(&mut h, head).height() > line + 4.0,
            "{name}: still a grid after a 2nd undo, sel {:?}",
            sel(&mut h)
        );
    }
}

#[test]
fn grips_drag_rows_and_columns() {
    let fx = Fx::new();
    let text = "top\n\n| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\nend\n";
    let path = fx.notes().join("Live2.md");
    let doc = |h: &mut super::own_editor::H| {
        st(h)
            .docs
            .get(&path)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let mut h = open_live(&fx, text, 0, 0.25);
    let drag = |h: &mut super::own_editor::H,
                from: egui::Pos2,
                to: egui::Pos2,
                shot_name: Option<&str>| {
        h.event(Event::PointerMoved(from));
        h.step();
        h.event(Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.step();
        for k in 1..=8 {
            h.event(Event::PointerMoved(from.lerp(to, k as f32 / 8.0)));
            h.step();
        }
        if let Some(n) = shot_name {
            shot(h, n);
        }
        h.event(Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        h.step();
        settle(h);
    };
    let three = caret(&mut h, text.find('3').unwrap_or(0)).center();
    h.hover_at(three);
    h.step();
    h.step();
    let g = h.get_by_label("Row").rect().center();
    let one = caret(&mut h, text.find('1').unwrap_or(0));
    drag(
        &mut h,
        g,
        egui::pos2(g.x, one.top() + 1.0),
        Some("live_table_drag"),
    );
    let t = doc(&mut h);
    assert!(
        t.find("| 3").unwrap_or(0) < t.find("| 1").unwrap_or(0),
        "row 3 moved up: {t:?}"
    );
    let a = caret(&mut h, t.find('a').unwrap_or(0)).center();
    h.hover_at(a);
    h.step();
    h.step();
    let g = h.get_by_label("Column").rect().center();
    let b = caret(&mut h, t.find('b').unwrap_or(0)).center();
    drag(&mut h, g, egui::pos2(b.x + 40.0, g.y), None);
    let t = doc(&mut h);
    assert!(
        t.starts_with("top\n\n| b"),
        "column a moved to the end: {t:?}"
    );
}

#[cfg(feature = "typst")]
#[test]
fn a_formula_in_a_heading_renders_at_the_headings_size() {
    let fx = Fx::new();
    let text = "top\n\n# Title $x^2$ end\n\nbody $x^2$ here\n\nend\n";
    let (hf, bf) = (text.find("$x").unwrap_or(0), text.rfind("$x").unwrap_or(0));
    let mut h = open_live(&fx, text, 0, 0.05);
    wait_for(&mut h, 40, "both formulas are rendered", |h| {
        live_painted(h) >= 2
    });
    settle(&mut h);
    let (head, body) = (width(&mut h, hf, hf + 1), width(&mut h, bf, bf + 1));
    assert!(
        head > 1.3 * body,
        "the heading's formula is wider by the heading's size: {head} vs {body}"
    );
    shot(&mut h, "live_heading_formula");
}

#[test]
fn kbd_is_drawn_as_a_keycap() {
    let fx = Fx::new();
    let text = "intro\n\npress <kbd>Ctrl</kbd>+<kbd>C</kbd> to copy\n\nend\n";
    let mut h = open_live(&fx, text, text.len(), 0.25);
    shot(&mut h, "live_kbd");
}

#[test]
fn insert_table_adds_a_three_by_two_grid_at_the_caret() {
    let fx = Fx::new();
    let text = "Some text\n";
    let path = fx.notes().join("Live2.md");
    let mut h = open_live(&fx, text, text.len(), 0.25);
    st(&mut h).commands.push(Command::InsertTable);
    settle(&mut h);
    let t = st(&mut h)
        .docs
        .get(&path)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    assert_eq!(
        t,
        "Some text\n\n|   |   |   |\n| --- | --- | --- |\n|   |   |   |\n"
    );
    assert_eq!(
        st(&mut h).tabs.active_tab().and_then(|t| t.cursor.clone()),
        Some(13..13),
        "the caret is in the first header cell"
    );
    assert!(
        live_painted(&mut h) >= 2,
        "drawn as a grid: {}",
        live_painted(&mut h)
    );
    shot(&mut h, "live_insert_table");
}

#[test]
fn a_row_dragged_to_the_pane_edge_scrolls_and_drops_beyond_the_first_screen() {
    let fx = Fx::new();
    let mut text = String::from("top\n\n| id | v |\n|---|---|\n");
    for i in 0..120 {
        text.push_str(&format!("| r{i} | {i} |\n"));
    }
    text.push_str("\nend\n");
    let path = fx.notes().join("Live2.md");
    let mut h = open_live(&fx, &text, 0, 1.0 / 60.0);
    let row = caret(&mut h, text.find("r0").unwrap_or(0)).center();
    h.hover_at(row);
    h.step();
    h.step();
    let g = h.get_by_label("Row").rect().center();
    h.event(Event::PointerMoved(g));
    h.step();
    h.event(Event::PointerButton {
        pos: g,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    let bottom = egui::pos2(g.x, 715.0);
    for k in 1..=8 {
        h.event(Event::PointerMoved(g.lerp(bottom, k as f32 / 8.0)));
        h.step();
    }
    for _ in 0..60 {
        h.event(Event::PointerMoved(bottom));
        h.step();
    }
    let scrolled = st(&mut h)
        .tabs
        .active_tab()
        .map_or(0.0, |t| t.editor_scroll.offset);
    assert!(
        scrolled > 300.0,
        "the pane scrolled while dragging: {scrolled}"
    );
    shot(&mut h, "live_table_drag_scroll");
    let drop = egui::pos2(g.x, 400.0);
    h.event(Event::PointerMoved(drop));
    h.step();
    h.event(Event::PointerButton {
        pos: drop,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    settle(&mut h);
    let t = st(&mut h)
        .docs
        .get(&path)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    let (moved, r40) = (t.find("| r0 ").unwrap_or(0), t.find("| r40 ").unwrap_or(0));
    assert!(moved > r40, "row r0 landed beyond the first screen: {t}");
}
