use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::path::Path;

type H = egui_kittest::Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn text(h: &mut H, s: &str) {
    h.event(Event::Text(s.into()));
    settle(h);
}

fn key(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

fn wait(h: &mut H, what: &str, cond: impl Fn(&mut H) -> bool) {
    for _ in wait_frames() {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timeout: {what}");
}

fn open_as(h: &mut H, path: &Path, mode: ViewMode) {
    st(h).commands.push(Command::OpenPath {
        path: path.to_path_buf(),
        new_tab: true,
        line: None,
    });
    st(h).commands.push(Command::SetViewMode(mode));
    settle(h);
    wait_background_idle(h);
}

fn body(h: &mut H) -> String {
    let p = st(h).tabs.active_path().expect("a tab").to_path_buf();
    st(h).docs.get(&p).expect("doc").text.clone()
}

fn select(h: &mut H, r: std::ops::Range<usize>) {
    st(h).tabs.active_tab_mut().expect("tab").pending_cursor = Some(r);
    settle(h);
}

fn marked(h: &mut H) -> String {
    let mut t = body(h);
    let at = st(h).tabs.active_tab().expect("tab").sel.primary().head;
    t.insert(at, '‸');
    t
}

const TABLE: &str = "x | y\n\n| a | b |\n| - | - |\n| c | d |\n\n```\n| p | q |\n| - | - |\n```\n";

#[test]
fn tab_in_a_source_table_goes_from_cell_to_cell() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, TABLE).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Source);
    let at = |s: &str| TABLE.find(s).expect("in the note");
    let shift = Modifiers::SHIFT;
    select(&mut h, at("a |")..at("a |"));
    for want in ["b‸", "c‸", "d‸"] {
        key(&mut h, Modifiers::NONE, Key::Tab);
        assert!(marked(&mut h).contains(want), "{}", marked(&mut h));
    }
    key(&mut h, shift, Key::Tab);
    assert!(marked(&mut h).contains("c‸"));
    assert_eq!(body(&mut h), TABLE, "only the caret moved");
    key(&mut h, Modifiers::NONE, Key::Tab);
    key(&mut h, Modifiers::NONE, Key::Tab);
    text(&mut h, "new");
    let t = body(&mut h);
    assert!(t.contains("| c   | d   |\n| new    |     |\n\n```"), "{t}");
    shot(&mut h, "writing_source_table");
    key(&mut h, Modifiers::COMMAND, Key::Z);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(body(&mut h), TABLE, "the typing and the row: two steps");
    for (r, want) in [
        (at("x |")..at("x |"), "  x | y\n"),
        (at("| p")..at("| p"), "  | p | q |"),
        (
            at("| a")..at("| c") + 1,
            "  | a | b |\n  | - | - |\n  | c | d |",
        ),
    ] {
        select(&mut h, r);
        key(&mut h, Modifiers::NONE, Key::Tab);
        let t = body(&mut h);
        assert!(t.contains(want), "{t}");
        key(&mut h, Modifiers::COMMAND, Key::Z);
        assert_eq!(body(&mut h), TABLE);
    }
}

fn run_from_palette(h: &mut H, query: &str) {
    st(h).commands.push(Command::CommandPalette);
    settle(h);
    text(h, query);
    shot(h, &format!("writing_palette_{}", query.replace(' ', "_")));
    key(h, Modifiers::NONE, Key::Enter);
    assert!(!st(h).palette.open);
}

#[test]
fn the_palette_formats_the_note_that_had_the_keyboard() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "one two\n\nthree\n\n![[Part]]\n").expect("write");
    let part = fx.notes().join("Part.md");
    std::fs::write(&part, "inner words\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Live);
    select(&mut h, 4..7);
    run_from_palette(&mut h, "bold");
    assert!(
        body(&mut h).starts_with("one **two**\n"),
        "{}",
        body(&mut h)
    );
    text(&mut h, "2");
    assert!(
        body(&mut h).starts_with("one **2**\n"),
        "the keyboard is back"
    );
    key(&mut h, Modifiers::COMMAND, Key::Z);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert!(body(&mut h).starts_with("one two\n"));
    select(&mut h, 9..9);
    for want in ["- [ ] three", "- [x] three", "- [ ] three"] {
        run_from_palette(&mut h, "checkbox");
        assert!(body(&mut h).contains(want), "{}", body(&mut h));
    }
    text(&mut h, "1");
    assert!(body(&mut h).contains("- [ ] 1three"), "the caret stays");

    let views = st(&mut h).ui.editor.embed_views();
    let id = views.first().expect("the box").0;
    let at = st(&mut h).ui.editor.caret_rect(id, 3).expect("laid out");
    h.event(Event::PointerMoved(at.center()));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    let before = body(&mut h);
    key(&mut h, Modifiers::COMMAND, Key::A);
    run_from_palette(&mut h, "italic");
    assert_eq!(body(&mut h), before);
    let inner = st(&mut h).docs.get(&part).expect("part").text.clone();
    assert!(inner.starts_with('*'), "{inner}");
}

#[test]
fn a_typst_error_shows_in_source_view_and_a_click_goes_there() {
    let fx = Fx::new();
    let main = fx.notes().join("main.typ");
    std::fs::write(&main, "= Title\n\nText\n\n#nope\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &main, ViewMode::Source);
    let errors = |h: &mut H, n: &str| h.query_by_label(n).is_some();
    wait(&mut h, "the error", |h| errors(h, "1 error"));
    shot(&mut h, "writing_typst_error");
    h.get_by_label("1 error").click();
    settle(&mut h);
    assert!(marked(&mut h).contains("\n#‸nope"), "{}", marked(&mut h));
    for _ in 0..4 {
        key(&mut h, Modifiers::NONE, Key::Delete);
    }
    text(&mut h, "strong[yes]");
    wait(&mut h, "no error", |h| !errors(h, "1 error"));
    let part = fx.notes().join("part.typ");
    std::fs::write(&part, "Fine\n\n#gone\n").expect("write");
    text(&mut h, "\n#include \"part.typ\"\n");
    wait(&mut h, "the error of the part", |h| errors(h, "1 error"));
    h.get_by_label("1 error").click();
    settle(&mut h);
    wait_background_idle(&mut h);
    assert_eq!(st(&mut h).tabs.active_path(), Some(part.as_path()));
    assert!(marked(&mut h).contains("\n#‸gone"), "{}", marked(&mut h));
}

#[test]
fn a_big_typst_note_is_checked_only_beside_its_pages() {
    let fx = Fx::new();
    let main = fx.notes().join("big.typ");
    std::fs::write(&main, format!("#nope\n{}", "// filler\n".repeat(20_000))).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &main, ViewMode::Split);
    wait(&mut h, "the error", |h| {
        h.query_by_label("1 error").is_some()
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    assert!(h.query_by_label("1 error").is_none(), "no old number");
}

#[test]
fn a_note_is_duplicated_with_its_unsaved_text_beside_it() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "first\n").expect("write");
    let taken = fx.notes().join("Host (2).md");
    std::fs::write(&taken, "other\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Source);
    text(&mut h, "new ");
    run_from_palette(&mut h, "duplicate");
    wait(&mut h, "the copy", |h| !st(h).copies.busy());
    settle(&mut h);
    shot(&mut h, "writing_duplicate");
    let read = |p: &Path| std::fs::read_to_string(p).expect("read");
    let mut notes: Vec<_> = std::fs::read_dir(fx.notes())
        .expect("dir")
        .flatten()
        .map(|e| e.path())
        .collect();
    notes.retain(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("Host"))
            && *p != host
    });
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(read(&taken), "other\n");
    let copy = notes.iter().find(|p| **p != taken).expect("the copy");
    assert_eq!(read(copy), "new first\n", "{copy:?}");
    assert!(copy.ends_with("Host (3).md"), "{copy:?}");
}

#[test]
fn a_table_row_typed_with_its_pipes_in_live_preview_keeps_its_cells() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "\n\nend\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Live);
    let enter = |h: &mut H| key(h, Modifiers::NONE, Key::Enter);
    let typed = |h: &mut H, s: &str| s.chars().for_each(|c| text(h, &c.to_string()));
    typed(&mut h, "| Name | Qty |");
    enter(&mut h);
    typed(&mut h, "| --- | --- |");
    enter(&mut h);
    typed(&mut h, "| apple | 3 |");
    shot(&mut h, "writing_live_row");
    let t = marked(&mut h);
    assert!(!t.contains('\\'), "{t}");
    let cells: Vec<_> = (t.lines().nth(2).expect("row").split('|'))
        .map(|c| c.trim().replace('‸', ""))
        .collect();
    assert_eq!(cells, ["", "apple", "3", ""], "{t}");
    key(&mut h, Modifiers::NONE, Key::Tab);
    typed(&mut h, "pear");
    key(&mut h, Modifiers::NONE, Key::Tab);
    typed(&mut h, "4");
    let t = marked(&mut h);
    let row = t.lines().nth(3).expect("a new row");
    assert!(row.starts_with("| pear ") && row.contains("| 4‸"), "{t}");
    let at = body(&mut h).find("ple").expect("apple");
    select(&mut h, at..at);
    typed(&mut h, "|");
    assert!(body(&mut h).contains("ap\\|ple"), "a pipe inside a cell");
}

fn push(h: &mut H, cmds: impl IntoIterator<Item = Command>) {
    st(h).commands.extend(cmds);
    settle(h);
}

fn halves(h: &mut H, l: ViewMode, r: ViewMode) {
    st(h).config.split_each_half = true;
    st(h).tabs.active_tab_mut().expect("tab").split_modes = (l, r);
    push(h, [Command::SetViewMode(ViewMode::Split)]);
}

fn rest(h: &mut H) {
    let start = std::time::Instant::now();
    while start.elapsed().as_millis() < 1500 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn split_without_pages_still_counts_typst_errors() {
    for narrow in [true, false] {
        let fx = Fx::new();
        let main = fx.notes().join("main.typ");
        std::fs::write(&main, "#nope\n").expect("write");
        let mut h = harness(fx.opts(vec![fx.notes()]));
        if narrow {
            h.set_size(egui::vec2(600.0, 700.0));
        }
        open_as(&mut h, &main, ViewMode::Split);
        if !narrow {
            halves(&mut h, ViewMode::Source, ViewMode::Source);
        }
        assert!(!st(&mut h).tabs.active_tab().expect("tab").split_shown.1);
        let count = |h: &mut H| h.query_by_label("1 error").is_some();
        wait(&mut h, "the error", |h| count(h));
        select(&mut h, 0..5);
        text(&mut h, "fine");
        wait(&mut h, "no error", |h| !count(h));
        text(&mut h, "\n#gone");
        wait(&mut h, "the new error", |h| count(h));
    }
}

#[test]
fn a_palette_action_works_in_the_half_that_had_the_keyboard() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "one two\n\nthree\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Source);
    select(&mut h, 0..3);
    halves(&mut h, ViewMode::Source, ViewMode::Source);
    let right = st(&mut h).tabs.active_tab().expect("tab").id | 1 << 62;
    let at = (st(&mut h).ui.editor.caret_rect(right, 11)).expect("the right half");
    for pressed in [true, false] {
        h.event(Event::PointerMoved(at.center()));
        h.event(Event::PointerButton {
            pos: at.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    run_from_palette(&mut h, "checkbox");
    assert_eq!(body(&mut h), "one two\n\n- [ ] three\n");
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    settle(&mut h);
    run_from_palette(&mut h, "checkbox");
    assert_ne!(body(&mut h), "one two\n\n- [ ] three\n");
    assert!(
        body(&mut h).starts_with("one two\n"),
        "right, although the search field had the keyboard"
    );
    text(&mut h, "X");
    assert!(body(&mut h).contains('X'));
    assert!(
        body(&mut h).starts_with("one two\n"),
        "the keyboard is right"
    );
}

#[test]
fn a_palette_action_never_waits_for_an_editor() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "one two\n").expect("write");
    let other = fx.notes().join("Other.md");
    std::fs::write(&other, "other\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Source);
    select(&mut h, 0..3);
    let refused = |h: &mut H| {
        let m = st(h).status.current().map(|m| m.text.clone());
        assert_eq!(m.as_deref(), Some("Editor: bold is not available here"));
    };
    let source = || Command::SetViewMode(ViewMode::Source);
    h.set_size(egui::vec2(600.0, 700.0));
    halves(&mut h, ViewMode::Preview, ViewMode::Preview);
    run_from_palette(&mut h, "bold");
    refused(&mut h);
    push(&mut h, [source()]);
    assert_eq!(body(&mut h), "one two\n");

    halves(&mut h, ViewMode::Preview, ViewMode::Preview);
    push(&mut h, [Command::EditorKey("editor.bold")]);
    push(&mut h, [source()]);
    assert_eq!(body(&mut h), "one two\n", "refused when it runs, too");

    let bold = || Command::EditorKey("editor.bold");
    let open = |path: &Path, new_tab| Command::OpenPath {
        path: path.to_path_buf(),
        new_tab,
        line: None,
    };
    for (cmds, back) in [
        (vec![bold(), open(&other, false)], open(&host, false)),
        (vec![bold(), open(&other, true)], open(&host, true)),
        (vec![open(&other, true), bold()], open(&host, true)),
        (
            vec![bold(), Command::SetViewMode(ViewMode::Preview)],
            source(),
        ),
    ] {
        select(&mut h, 0..3);
        push(&mut h, cmds);
        refused(&mut h);
        push(&mut h, [back]);
        assert_eq!(st(&mut h).tabs.active_path(), Some(host.as_path()));
        assert_eq!(body(&mut h), "one two\n");
        let text = |h: &mut H| st(h).docs.get(&other).map(|d| d.text.clone());
        assert!(text(&mut h).is_none_or(|t| t == "other\n"));
    }
    select(&mut h, 0..3);
    st(&mut h).docs.get_mut(&host).expect("doc").read_only = true;
    run_from_palette(&mut h, "bold");
    assert_eq!(body(&mut h), "one two\n");
    let m = st(&mut h).status.current().map(|m| m.text.clone());
    assert_eq!(m.as_deref(), Some("The note is read-only"));
}

#[test]
fn source_view_does_not_compile_a_book_for_a_chapter() {
    let fx = Fx::new();
    let main = fx.notes().join("book.typ");
    std::fs::write(&main, "= Book\n#include \"part.typ\"\n").expect("write");
    let part = fx.notes().join("part.typ");
    std::fs::write(&part, "#nope\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &part, ViewMode::Source);
    rest(&mut h);
    assert_eq!(st(&mut h).typst.compiles(), 0, "the book was never shown");
    let count = |h: &mut H| h.query_by_label("1 error").is_some();
    assert!(!count(&mut h));
    open_as(&mut h, &main, ViewMode::Split);
    wait(&mut h, "the book", |h| count(h));
    open_as(&mut h, &part, ViewMode::Source);
    wait(&mut h, "the chapter", |h| count(h));
    select(&mut h, 0..5);
    text(&mut h, "fine");
    wait(&mut h, "no error", |h| !count(h));
}

#[test]
fn source_view_stops_after_a_result_with_very_many_pages() {
    let fx = Fx::new();
    let main = fx.notes().join("many.typ");
    std::fs::write(&main, "#for i in range(150) [ #i #pagebreak() ]\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &main, ViewMode::Source);
    wait(&mut h, "one compile", |h| st(h).typst.compiles() > 0);
    wait_background_idle(&mut h);
    let before = st(&mut h).typst.compiles();
    select(&mut h, 0..0);
    text(&mut h, "#nope\n");
    rest(&mut h);
    assert_eq!(st(&mut h).typst.compiles(), before);
    let count = |h: &mut H| h.query_by_label("1 error").is_some();
    push(&mut h, [Command::SetViewMode(ViewMode::Split)]);
    wait(&mut h, "the error beside the pages", |h| count(h));
    push(&mut h, [Command::SetViewMode(ViewMode::Source)]);
    assert!(!count(&mut h), "no old number");
}
