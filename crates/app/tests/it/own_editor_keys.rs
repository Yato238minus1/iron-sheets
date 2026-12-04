use crate::common::*;
use crate::own_editor::{H, click_at, frames, own_opts, st};
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_app_core::editor::selection::Selections;
use iron_sheets_core::config::ViewMode;
use std::ops::Range;
use std::time::Duration;

const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};
const SHIFT: Modifiers = Modifiers::SHIFT;
const ALT: Modifiers = Modifiers::ALT;
const CTRL_SHIFT: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    shift: true,
    ..Modifiers::NONE
};
const NONE: Modifiers = Modifiers::NONE;

fn open_with(fx: &Fx, name: &str, text: &str, dt: f32) -> H {
    let p = fx.notes().join(name);
    std::fs::write(&p, text).expect("write note");
    let mut h = harness_dt(own_opts(fx), dt);
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    h
}

fn path(fx: &Fx, name: &str) -> std::path::PathBuf {
    fx.notes().join(name)
}

fn text(h: &mut H, p: &std::path::Path) -> String {
    st(h).docs.get(p).expect("doc").text.clone()
}

fn sel2(h: &mut H) -> (usize, usize) {
    let s = *st(h).tabs.active_tab().expect("tab").sel.primary();
    (s.anchor, s.head)
}

fn select(h: &mut H, r: Range<usize>) {
    st(h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .set_sel(Selections::single(r));
    frames(h, 2);
}

fn key(h: &mut H, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::ModifiersChanged(m));
    h.input_mut().events.push(Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: m,
    });
    h.step();
    h.event(Event::Key {
        key: k,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: m,
    });
    h.step();
    h.event(Event::ModifiersChanged(NONE));
    h.step();
}

fn typed(h: &mut H, s: &str) {
    h.event(Event::Text(s.into()));
    h.step();
}

fn pause(h: &mut H, secs: f32) {
    for _ in 0..(secs / 0.4).ceil() as usize {
        h.step();
    }
}

#[test]
fn own_editor_moves_the_caret_by_char_word_line_and_document() {
    let fx = Fx::new();
    let mut h = open_with(&fx, "Nav.md", "one two.three\nsecond  line\n\nlast", 0.25);
    let p = path(&fx, "Nav.md");
    let len = text(&mut h, &p).len();
    select(&mut h, 0..0);
    key(&mut h, Key::ArrowRight, NONE);
    assert_eq!(sel2(&mut h), (1, 1));
    key(&mut h, Key::ArrowRight, CTRL);
    assert_eq!(sel2(&mut h), (3, 3), "Ctrl+Right: to the end of the word");
    key(&mut h, Key::ArrowRight, CTRL_SHIFT);
    assert_eq!(
        sel2(&mut h),
        (3, 7),
        "Shift extends from the old caret; `.` splits words"
    );
    key(&mut h, Key::ArrowLeft, NONE);
    assert_eq!(
        sel2(&mut h),
        (3, 3),
        "Left collapses a selection to its start"
    );
    key(&mut h, Key::End, NONE);
    assert_eq!(sel2(&mut h), (13, 13), "End: the end of the row");
    key(&mut h, Key::ArrowDown, NONE);
    assert_eq!(
        sel2(&mut h),
        (26, 26),
        "Down: the row below, as far right as it goes"
    );
    key(&mut h, Key::Home, SHIFT);
    assert_eq!(
        sel2(&mut h),
        (26, 14),
        "Shift+Home selects back to the row start, the head on the left"
    );
    key(&mut h, Key::End, CTRL);
    assert_eq!(sel2(&mut h), (len, len), "Ctrl+End");
    key(&mut h, Key::Home, CTRL);
    assert_eq!(sel2(&mut h), (0, 0), "Ctrl+Home");
    key(&mut h, Key::A, Modifiers::COMMAND);
    assert_eq!(sel2(&mut h), (0, len), "Ctrl+A");
    select(&mut h, 4..4);
    key(&mut h, Key::ArrowUp, NONE);
    assert_eq!(
        sel2(&mut h),
        (0, 0),
        "Up on the first row: the start of the text"
    );
}

fn wrapped_note() -> String {
    format!(
        "{}\nshort\n{}\nend",
        "wordy ".repeat(60).trim_end(),
        "tail ".repeat(10).trim_end()
    )
}

#[test]
fn own_editor_keeps_the_goal_column_and_moves_by_visual_rows() {
    let fx = Fx::new();
    let note = wrapped_note();
    let mut h = open_with(&fx, "Rows.md", &note, 0.25);
    let (a, b) = (
        note.find("short").expect("short"),
        note.find("tail").expect("tail"),
    );
    select(&mut h, b + 10..b + 10);
    key(&mut h, Key::ArrowUp, NONE);
    assert_eq!(
        sel2(&mut h),
        (a + 5, a + 5),
        "the short line ends before the column"
    );
    key(&mut h, Key::ArrowDown, NONE);
    assert_eq!(
        sel2(&mut h),
        (b + 10, b + 10),
        "and the column is back below it"
    );
    key(&mut h, Key::ArrowDown, NONE);
    key(&mut h, Key::ArrowDown, NONE);
    let end = note.len();
    assert_eq!(
        sel2(&mut h),
        (end, end),
        "Down on the last row: the end of the text"
    );

    let para = a - 1;
    click_at(&mut h, 3);
    key(&mut h, Key::End, NONE);
    let (_, row_end) = sel2(&mut h);
    assert!(
        row_end > 20 && row_end < para,
        "End stops at the end of the first row, not the paragraph: {row_end}"
    );
    key(&mut h, Key::End, NONE);
    assert_eq!(sel2(&mut h).1, row_end, "End again stays");
    key(&mut h, Key::Home, NONE);
    assert_eq!(
        sel2(&mut h).1,
        0,
        "Home from the end of a wrapped row goes to the start of that row, not the row above"
    );
    key(&mut h, Key::ArrowDown, NONE);
    let (_, d) = sel2(&mut h);
    assert_eq!(d, row_end, "Down from column 0: column 0 of the next row");
    for _ in 0..3 {
        key(&mut h, Key::ArrowRight, NONE);
    }
    key(&mut h, Key::Home, NONE);
    assert_eq!(
        sel2(&mut h).1,
        row_end,
        "Home on the second row goes to its start (the first row's end)"
    );
    key(&mut h, Key::ArrowLeft, NONE);
    key(&mut h, Key::ArrowRight, NONE);
    key(&mut h, Key::Home, NONE);
    assert_eq!(
        sel2(&mut h).1,
        row_end,
        "Right onto a wrap point shows the caret on the next row"
    );
    key(&mut h, Key::End, SHIFT);
    assert_eq!(
        sel2(&mut h).0,
        row_end,
        "Shift+End extends from the row start"
    );

    select(&mut h, 3..3);
    h.input_mut().events.push(Event::Text("z".into()));
    h.input_mut().events.push(Event::Key {
        key: Key::ArrowDown,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    });
    h.step();
    frames(&mut h, 2);
    let (_, at) = sel2(&mut h);
    assert!(
        text(&mut h, &path(&fx, "Rows.md")).starts_with("worzdy"),
        "typed"
    );
    assert!(
        at > row_end - 3 && at < row_end + 8,
        "and then moved one row down: {at} (row end {row_end})"
    );
}

#[test]
fn own_editor_pages_by_the_height_of_the_pane() {
    let fx = Fx::new();
    let note: String = (0..300).map(|i| format!("line {i}\n")).collect();
    let mut h = open_with(&fx, "Page.md", &note, 0.25);
    select(&mut h, 0..0);
    key(&mut h, Key::PageDown, NONE);
    let (_, down) = sel2(&mut h);
    let line = |b: usize| note[..b].matches('\n').count();
    let rows = line(down);
    assert!((15..60).contains(&rows), "a page of rows: {rows}");
    let offset = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .offset;
    assert!(offset > 100.0, "the pane scrolled with the caret: {offset}");
    key(&mut h, Key::PageDown, SHIFT);
    let (anchor, head) = sel2(&mut h);
    assert_eq!(anchor, down, "Shift+PageDown extends");
    assert!(line(head) > 2 * rows - 3, "{} vs {}", line(head), rows);
    key(&mut h, Key::PageUp, NONE);
    key(&mut h, Key::PageUp, NONE);
    assert!(line(sel2(&mut h).1) <= 3, "back at the top");
}

#[test]
fn own_editor_pages_through_a_big_note_without_a_key_being_lost() {
    let fx = Fx::new();
    let note: String = (0..60_000)
        .map(|i| format!("line {i} lorem ipsum dolor sit amet, consectetur adipiscing elit\n"))
        .collect();
    let mut h = open_with(&fx, "BigPage.md", &note, 0.25);
    select(&mut h, 0..0);
    let line = |b: usize| note[..b].matches('\n').count();
    let mut last = 0;
    for n in 0..60 {
        key(&mut h, Key::PageDown, NONE);
        let now = line(sel2(&mut h).1);
        assert!(now >= last + 10, "page {n}: line {last} -> {now}");
        last = now;
    }
    for n in 0..5 {
        key(&mut h, Key::PageUp, NONE);
        let now = line(sel2(&mut h).1);
        assert!(now + 10 <= last, "page up {n}: {last} -> {now}");
        last = now;
    }
}

#[test]
fn own_editor_tab_line_moves_formatting_and_auto_close() {
    let fx = Fx::new();
    let p = path(&fx, "Keys.md");
    let mut h = open_with(&fx, "Keys.md", "- a\nplain\nlast", 0.25);
    select(&mut h, 3..3);
    key(&mut h, Key::Tab, NONE);
    assert_eq!(
        (text(&mut h, &p).as_str(), sel2(&mut h)),
        ("  - a\nplain\nlast", (5, 5)),
        "Tab indents a list item"
    );
    key(&mut h, Key::Tab, SHIFT);
    assert_eq!(
        text(&mut h, &p),
        "- a\nplain\nlast",
        "Shift+Tab outdents it"
    );
    select(&mut h, 7..7);
    key(&mut h, Key::Tab, NONE);
    assert_eq!(
        text(&mut h, &p),
        "- a\npla  in\nlast",
        "no list: the default inserts tab-width spaces"
    );
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(
        (text(&mut h, &p).as_str(), sel2(&mut h)),
        ("- a\nplain\nlast", (7, 7)),
        "undo takes it back, caret where it was"
    );
    select(&mut h, 6..6);
    key(&mut h, Key::ArrowDown, ALT);
    assert_eq!(text(&mut h, &p), "- a\nlast\nplain");
    key(&mut h, Key::ArrowUp, ALT);
    assert_eq!(text(&mut h, &p), "- a\nplain\nlast");
    assert_eq!(sel2(&mut h), (6, 6), "the caret travels with the line");
    key(&mut h, Key::ArrowDown, Modifiers::ALT | SHIFT);
    assert_eq!(
        (text(&mut h, &p).as_str(), sel2(&mut h)),
        ("- a\nplain\nplain\nlast", (12, 12))
    );
    key(&mut h, Key::ArrowUp, CTRL_SHIFT);
    assert_eq!(
        text(&mut h, &p),
        "- a\nplain\nplain\nlast",
        "moving a line over its copy changes nothing visible"
    );
    key(&mut h, Key::ArrowUp, CTRL_SHIFT);
    assert_eq!(
        text(&mut h, &p),
        "plain\n- a\nplain\nlast",
        "the caret's line went on up"
    );
    key(&mut h, Key::ArrowDown, CTRL_SHIFT);
    assert_eq!(text(&mut h, &p), "- a\nplain\nplain\nlast");
    select(&mut h, 4..9);
    key(&mut h, Key::B, CTRL_SHIFT);
    assert_eq!(
        (text(&mut h, &p).as_str(), sel2(&mut h)),
        ("- a\n**plain**\nplain\nlast", (6, 11))
    );
    key(&mut h, Key::B, CTRL_SHIFT);
    assert_eq!(text(&mut h, &p), "- a\nplain\nplain\nlast", "again: off");
    select(&mut h, 4..9);
    key(&mut h, Key::K, CTRL);
    assert_eq!(text(&mut h, &p), "- a\n[plain]()\nplain\nlast");
    select(&mut h, 4..5);
    key(&mut h, Key::X, ALT);
    assert_eq!(text(&mut h, &p).as_bytes()[4], b'p', "the `[` is gone");
}

#[test]
fn own_editor_closes_brackets_and_types_over_the_closer() {
    let fx = Fx::new();
    let p = path(&fx, "Close.md");
    let mut h = open_with(&fx, "Close.md", "x ", 0.25);
    select(&mut h, 2..2);
    typed(&mut h, "(");
    assert_eq!((text(&mut h, &p).as_str(), sel2(&mut h)), ("x ()", (3, 3)));
    typed(&mut h, "a");
    typed(&mut h, ")");
    assert_eq!(
        (text(&mut h, &p).as_str(), sel2(&mut h)),
        ("x (a)", (5, 5)),
        "the closer is typed over"
    );
    typed(&mut h, " [");
    key(&mut h, Key::Backspace, NONE);
    assert_eq!(
        text(&mut h, &p),
        "x (a) ",
        "Backspace between an empty pair takes both"
    );
    select(&mut h, 3..4);
    typed(&mut h, "\"");
    assert_eq!(text(&mut h, &p), "x (\"a\") ", "a selection is wrapped");
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(text(&mut h, &p), "x (a) ");
}

#[test]
fn own_editor_undo_groups_typing_by_time_caret_jumps_and_origin() {
    let fx = Fx::new();
    let p = path(&fx, "Undo.md");
    let mut h = open_with(&fx, "Undo.md", "", 0.4);
    let undo = |h: &mut H| key(h, Key::Z, Modifiers::COMMAND);
    for c in ["a", "b", "c", "d", "e", "f"] {
        typed(&mut h, c);
    }
    assert_eq!(text(&mut h, &p), "abcdef");
    pause(&mut h, 1.6);
    typed(&mut h, "g");
    typed(&mut h, "h");
    key(&mut h, Key::ArrowLeft, NONE);
    typed(&mut h, "X");
    assert_eq!(text(&mut h, &p), "abcdefgXh");
    click_at(&mut h, 9);
    typed(&mut h, "Y");
    assert_eq!(text(&mut h, &p), "abcdefgXhY");
    undo(&mut h);
    assert_eq!(text(&mut h, &p), "abcdefgXh", "after the click: Y alone");
    undo(&mut h);
    assert_eq!(
        text(&mut h, &p),
        "abcdefgh",
        "after the caret move: X alone"
    );
    undo(&mut h);
    assert_eq!(text(&mut h, &p), "abcdef", "after the pause: gh");
    undo(&mut h);
    assert_eq!(text(&mut h, &p), "", "the first group");
    undo(&mut h);
    assert_eq!(text(&mut h, &p), "", "nothing more");
    key(&mut h, Key::Z, Modifiers::COMMAND | SHIFT);
    assert_eq!(text(&mut h, &p), "abcdef");
    key(&mut h, Key::Y, Modifiers::COMMAND);
    assert_eq!(text(&mut h, &p), "abcdefgh");
    typed(&mut h, "!");
    key(&mut h, Key::Y, Modifiers::COMMAND);
    assert!(
        text(&mut h, &p).ends_with('!') && !text(&mut h, &p).contains('X'),
        "{}",
        text(&mut h, &p)
    );
}

#[test]
fn own_editor_command_and_find_replace_edits_are_in_the_same_history() {
    let fx = Fx::new();
    let p = path(&fx, "Hist.md");
    let mut h = open_with(&fx, "Hist.md", "alpha beta", 0.25);
    click_at(&mut h, 10);
    typed(&mut h, "!");
    st(&mut h).commands.push(Command::ApplyEdit {
        path: p.clone(),
        range: 0..5,
        insert: "ALPHA".into(),
        select: None,
    });
    frames(&mut h, 3);
    assert_eq!(text(&mut h, &p), "ALPHA beta!");
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(text(&mut h, &p), "alpha beta!", "the command alone");
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(text(&mut h, &p), "alpha beta", "then the typing");
    key(&mut h, Key::Y, Modifiers::COMMAND);
    key(&mut h, Key::Y, Modifiers::COMMAND);
    assert_eq!(text(&mut h, &p), "ALPHA beta!");
}

const CTRL_ALT: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    alt: true,
    ..Modifiers::NONE
};

fn carets(h: &mut H) -> (Vec<usize>, usize) {
    let s = &st(h).tabs.active_tab().expect("tab").sel;
    (
        s.ranges().iter().map(|s| s.head).collect(),
        s.primary_index(),
    )
}

#[test]
fn own_editor_adds_carets_below_and_edits_and_moves_them_all() {
    let fx = Fx::new();
    let p = path(&fx, "Multi.md");
    let mut h = open_with(&fx, "Multi.md", "alpha\nbeta\ngamma\n", 0.25);
    select(&mut h, 2..2);
    key(&mut h, Key::ArrowDown, CTRL_ALT);
    key(&mut h, Key::ArrowDown, CTRL_ALT);
    assert_eq!(
        carets(&mut h),
        (vec![2, 8, 13], 2),
        "one caret per line, the newest is the primary"
    );
    typed(&mut h, "X");
    typed(&mut h, "Y");
    assert_eq!(text(&mut h, &p), "alXYpha\nbeXYta\ngaXYmma\n");
    shot(&mut h, "multi_cursor_typed");
    key(&mut h, Key::Backspace, NONE);
    assert_eq!(text(&mut h, &p), "alXpha\nbeXta\ngaXmma\n");
    key(&mut h, Key::End, NONE);
    assert_eq!(carets(&mut h).0, vec![6, 12, 19]);
    key(&mut h, Key::Home, SHIFT);
    typed(&mut h, "Z");
    assert_eq!(text(&mut h, &p), "Z\nZ\nZ\n");
    for _ in 0..3 {
        key(&mut h, Key::Z, CTRL);
    }
    assert_eq!(text(&mut h, &p), "alpha\nbeta\ngamma\n");
    assert_eq!(
        carets(&mut h),
        (vec![2, 8, 13], 2),
        "undo brings all carets back"
    );
    key(&mut h, Key::Escape, NONE);
    assert_eq!(carets(&mut h), (vec![13], 0));
}

#[test]
fn own_editor_selects_next_occurrences_and_types_over_them() {
    let fx = Fx::new();
    let p = path(&fx, "Next.md");
    let mut h = open_with(&fx, "Next.md", "foo bar\nfoo baz foobar foo\n", 0.25);
    select(&mut h, 1..1);
    key(&mut h, Key::D, CTRL);
    assert_eq!(
        st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .sel
            .primary()
            .range(),
        0..3,
        "the word under the caret"
    );
    key(&mut h, Key::D, CTRL);
    key(&mut h, Key::D, CTRL);
    assert_eq!(
        carets(&mut h),
        (vec![3, 11, 26], 2),
        "whole words only: `foobar` is skipped"
    );
    shot(&mut h, "multi_cursor_next");
    typed(&mut h, "qux");
    assert_eq!(text(&mut h, &p), "qux bar\nqux baz foobar qux\n");
    h.event(Event::ModifiersChanged(ALT));
    click_at(&mut h, 8);
    h.event(Event::ModifiersChanged(NONE));
    h.step();
    assert_eq!(carets(&mut h), (vec![3, 8, 11, 26], 1));
    key(&mut h, Key::Escape, NONE);
    assert_eq!(carets(&mut h), (vec![8], 0));
}

#[test]
fn select_all_occurrences_and_undo_last_cursor() {
    let fx = Fx::new();
    let mut h = open_with(&fx, "Occ.md", "cat dog cat bird cat\n", 0.25);
    let ranges = |h: &mut H| {
        st(h)
            .tabs
            .active_tab()
            .expect("tab")
            .sel
            .ranges()
            .iter()
            .map(|s| s.range())
            .collect::<Vec<_>>()
    };
    select(&mut h, 1..1);
    key(&mut h, Key::D, CTRL);
    assert_eq!(
        ranges(&mut h),
        vec![0..3],
        "Ctrl+D on a caret selects its word"
    );
    key(&mut h, Key::L, CTRL_SHIFT);
    assert_eq!(ranges(&mut h), vec![0..3, 8..11, 17..20]);
    key(&mut h, Key::U, CTRL);
    assert_eq!(ranges(&mut h), vec![0..3], "back to before Ctrl+Shift+L");
    key(&mut h, Key::U, CTRL);
    assert_eq!(ranges(&mut h), vec![1..1], "and before Ctrl+D");
    key(&mut h, Key::U, CTRL);
    assert_eq!(ranges(&mut h), vec![1..1], "nothing left to undo");
}
