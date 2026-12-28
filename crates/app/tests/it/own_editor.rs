use crate::common::*;
use egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, vec2};
use egui::{PointerButton, Pos2, Rect, Role};
use egui_kittest::kittest::Queryable;
use iron_sheets::AppOptions;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

pub(crate) type H = egui_kittest::Harness<'static, Slot>;

const NOTE: &str = "# Heading\n\nSome **bold** text, a [link](https://example.org) and a wiki link [[Ideas]].\n\n- item one\n- item two with `code`\n\nA long paragraph that wraps over several rows when the pane is narrow, with enough words to go on and on and on and on and on and on and on and on and on and on and on and on and on.\n\nLast line.\n";

pub(crate) fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

pub(crate) fn own_opts(fx: &Fx) -> AppOptions {
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.restore_session = false;
    o
}

pub(crate) fn open_dt(fx: &Fx, name: &str, text: &str, source: bool, dt: f32) -> H {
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
    if source {
        st(&mut h)
            .commands
            .push(Command::SetViewMode(ViewMode::Source));
    }
    settle(&mut h);
    wait_background_idle(&mut h);
    h
}

pub(crate) fn open(fx: &Fx, name: &str, text: &str, source: bool) -> H {
    open_dt(fx, name, text, source, 0.25)
}

pub(crate) fn tab_id(h: &mut H) -> u64 {
    st(h).tabs.active_tab().expect("tab").id
}

pub(crate) fn caret(h: &mut H, byte: usize) -> Rect {
    let id = tab_id(h);
    st(h)
        .ui
        .editor
        .caret_rect(id, byte)
        .expect("the view laid the caret's unit out")
}

pub(crate) fn sel(h: &mut H) -> (std::ops::Range<usize>, bool) {
    let t = st(h).tabs.active_tab().expect("tab");
    let s = t.sel.primary();
    (s.range(), s.head >= s.anchor)
}

pub(crate) fn click_at(h: &mut H, byte: usize) {
    let c = caret(h, byte);
    click(h, c.center());
}

pub(crate) fn drag_bytes(h: &mut H, a: usize, b: usize) {
    let (from, to) = (caret(h, a), caret(h, b));
    drag(h, from.center(), to.center());
}

pub(crate) fn press(h: &mut H, pos: Pos2, down: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: down,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

pub(crate) fn click(h: &mut H, pos: Pos2) {
    h.hover_at(pos);
    h.step();
    press(h, pos, true);
    press(h, pos, false);
    h.step();
}

pub(crate) fn drag(h: &mut H, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.step();
    press(h, from, true);
    for i in 1..=8 {
        let p = from + (to - from) * (i as f32 / 8.0);
        h.event(Event::PointerMoved(p));
        h.step();
    }
    press(h, to, false);
    h.step();
}

pub(crate) fn copy_key(h: &mut H, m: Modifiers, k: Key) -> String {
    h.event(Event::ModifiersChanged(m));
    h.step();
    h.event(Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: m,
    });
    h.step();
    let out = copied(h);
    h.event(Event::Key {
        key: k,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: m,
    });
    h.step();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.step();
    out
}

pub(crate) fn copied(h: &H) -> String {
    h.output()
        .platform_output
        .commands
        .iter()
        .rev()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .next()
        .unwrap_or_default()
}

pub(crate) fn frames(h: &mut H, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

#[test]
fn own_editor_paints_a_small_note_and_the_mouse_selects() {
    let fx = Fx::new();
    let mut h = open(&fx, "Own.md", NOTE, true);
    let r = h.get_by_role(Role::MultilineTextInput).rect();
    assert!(r.width() > 300.0 && r.height() > 200.0, "{r:?}");
    let c0 = caret(&mut h, 0);
    assert!(
        r.contains(c0.min),
        "caret at the top of the view: {c0:?} in {r:?}"
    );
    shot(&mut h, "own_small_caret");
    let c = caret(&mut h, 15);
    click(&mut h, c.center());
    assert_eq!(sel(&mut h), (15..15, true));
    assert_eq!(caret(&mut h, 15), c, "the caret did not move");
    let (a, b) = (caret(&mut h, 2), caret(&mut h, 8));
    drag(&mut h, a.center(), b.center());
    assert_eq!(sel(&mut h), (2..8, true));
    shot(&mut h, "own_small_selection");
    drag(&mut h, b.center(), a.center());
    assert_eq!(sel(&mut h), (2..8, false));
    assert_eq!(
        st(&mut h)
            .docs
            .get(&fx.notes().join("Own.md"))
            .expect("doc")
            .text,
        NOTE
    );
}

#[test]
fn own_editor_survives_a_note_reloaded_empty() {
    let fx = Fx::new();
    let mut h = open(&fx, "Own.md", NOTE, true);
    let path = fx.notes().join("Own.md");
    let far = caret(&mut h, NOTE.len() / 2).center();
    std::fs::write(&path, "").expect("write");
    st(&mut h).docs.reload(&path).expect("reload");
    frames(&mut h, 3);
    click(&mut h, far);
    click(&mut h, far);
    frames(&mut h, 2);
    assert_eq!(sel(&mut h).0, 0..0);
    assert_eq!(
        copy_key(&mut h, Modifiers::COMMAND, Key::C),
        "",
        "a bare caret copies nothing"
    );
}

fn editor_rect(h: &mut H) -> Rect {
    h.get_by_role(Role::MultilineTextInput).rect()
}

fn byte_of_line(text: &str, line: usize) -> usize {
    text.match_indices('\n')
        .nth(line - 1)
        .map_or(0, |(i, _)| i + 1)
}

fn shift(h: &mut H, on: bool) {
    h.event(Event::ModifiersChanged(if on {
        Modifiers::SHIFT
    } else {
        Modifiers::NONE
    }));
    h.step();
}

#[test]
fn own_editor_shift_click_double_click_and_triple_click() {
    let fx = Fx::new();
    let mut h = open_dt(&fx, "Own.md", NOTE, true, 0.02);
    click_at(&mut h, 15);
    shift(&mut h, true);
    click_at(&mut h, 30);
    assert_eq!(sel(&mut h), (15..30, true), "shift-click forward");
    click_at(&mut h, 5);
    assert_eq!(
        sel(&mut h),
        (5..15, false),
        "shift-click back: from the anchor to the other side"
    );
    shift(&mut h, false);
    frames(&mut h, 20);
    let bold = NOTE.find("**bold**").expect("bold");
    let c = caret(&mut h, bold + 4);
    click(&mut h, c.center());
    assert_eq!(
        sel(&mut h),
        (bold + 4..bold + 4, true),
        "the first click only moves the caret"
    );
    click(&mut h, c.center());
    assert_eq!(
        sel(&mut h),
        (bold + 2..bold + 6, true),
        "double-click selects the word, not the markup"
    );
    let base = caret(&mut h, bold + 4).center();
    click(&mut h, base);
    press(&mut h, base, true);
    for i in 1..=6 {
        let p = base + vec2(0.0, 18.0 + i as f32 * 3.0);
        h.event(Event::PointerMoved(p));
        h.step();
    }
    press(&mut h, base + vec2(0.0, 36.0), false);
    h.step();
    let (r, _) = sel(&mut h);
    assert!(
        r.start <= bold + 2 && r.end > bold + 20,
        "extends over words and lines: {r:?}"
    );
    shot(&mut h, "own_small_word_drag");
    frames(&mut h, 20);
    let at = NOTE.find("**bold**").expect("line");
    let c = caret(&mut h, at + 3);
    for _ in 0..3 {
        click(&mut h, c.center());
    }
    let (r, _) = sel(&mut h);
    assert_eq!(
        &NOTE[r], "Some **bold** text, a [link](https://example.org) and a wiki link [[Ideas]].",
        "triple-click selects the whole line, without its line break"
    );
    shot(&mut h, "own_small_triple");
    assert_eq!(
        st(&mut h)
            .docs
            .get(&fx.notes().join("Own.md"))
            .expect("doc")
            .text,
        NOTE,
        "the mouse never edits"
    );
}

#[test]
fn own_editor_copy_select_all_and_read_only_notes_stay_as_they_are() {
    let fx = Fx::new();
    let mut h = open(&fx, "Own.md", NOTE, true);
    let path = fx.notes().join("Own.md");
    drag_bytes(&mut h, 2, 8);
    assert_eq!(sel(&mut h), (2..8, true));
    assert_eq!(copy_key(&mut h, Modifiers::COMMAND, Key::C), &NOTE[2..8]);
    h.event(Event::Copy);
    h.step();
    assert_eq!(copied(&h), &NOTE[2..8]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    frames(&mut h, 5);
    assert_eq!(sel(&mut h), (0..NOTE.len(), true));
    assert_eq!(
        copy_key(&mut h, Modifiers::COMMAND, Key::Insert),
        NOTE,
        "Ctrl+Insert copies too"
    );
    st(&mut h).docs.get_mut(&path).expect("doc").read_only = true;
    click_at(&mut h, 15);
    drag_bytes(&mut h, 2, 8);
    assert_eq!(
        copy_key(&mut h, Modifiers::COMMAND, Key::X),
        &NOTE[2..8],
        "Ctrl+X copies"
    );
    assert_eq!(st(&mut h).docs.get(&path).expect("doc").text, NOTE);
    for key in [
        Key::A,
        Key::Enter,
        Key::Backspace,
        Key::Tab,
        Key::Delete,
        Key::Z,
    ] {
        if key == Key::Z {
            h.key_press_modifiers(Modifiers::COMMAND, key);
        } else {
            h.key_press(key);
        }
        h.event(Event::Text("typed ".into()));
        h.event(Event::Paste("pasted".into()));
        h.step();
        frames(&mut h, 2);
    }
    let src = h
        .get_all_by_label("Reading.md")
        .next()
        .expect("row")
        .rect()
        .center();
    let to = editor_rect(&mut h).min + vec2(4.0, 40.0);
    h.event(Event::PointerMoved(src));
    h.step();
    press(&mut h, src, true);
    for i in 1..=8 {
        h.event(Event::PointerMoved(src + (to - src) * (i as f32 / 8.0)));
        h.step();
    }
    press(&mut h, to, false);
    settle(&mut h);
    assert_eq!(
        st(&mut h).docs.get(&path).expect("doc").text,
        NOTE,
        "no key, paste or drop changed the note"
    );
    assert!(
        !st(&mut h).docs.get(&path).expect("doc").is_dirty(),
        "not even marked dirty"
    );
}

fn hit_trip(h: &mut H, text: &str, what: &str) {
    let mut byte = 0;
    let mut clusters = 0;
    let mut rects = 0;
    while byte < text.len() {
        let r = caret(h, byte);
        rects += 1;
        click(h, r.center());
        let got = sel(h).0.start;
        if got != byte {
            clusters += 1;
            let back = caret(h, got);
            assert!(
                (back.left() - r.left()).abs() <= 1.0 && (back.top() - r.top()).abs() <= 1.0,
                "{what}: click at the caret of byte {byte} {r:?} selected {got} ({back:?})"
            );
        }
        byte += text[byte..].chars().next().expect("char").len_utf8();
    }
    assert!(
        clusters > 0 && rects > 150,
        "{what}: {rects} positions, {clusters} inside a cluster"
    );
}

const MIXED: &str = "alpha beta 12345 ?!.,\ncafé naïve résumé déjà vu Ångström\n日本語のテキスト行 中文文本 한국어\nfamily 👨‍👩‍👧‍👦 and skin 👍🏻 flags 🏳️‍🌈 hearts ❤️\ncombining e\u{301} a\u{308} n\u{323} and q\u{0303}\ntabs\there\tand\tthere\tend\nA long line that wraps over several rows in a window of eleven hundred points: lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. 日本語 も 折り返す。 👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍👍\nlast";

#[test]
fn own_editor_hit_test_round_trips_at_two_zooms() {
    for ppp in [1.0, 1.75] {
        let fx = Fx::new();
        let p = fx.notes().join("Mixed.md");
        std::fs::write(&p, MIXED).expect("write");
        let mut o = own_opts(&fx);
        o.config.editor_font = "hack".into();
        let mut h = harness_dt(o, 0.2);
        h.ctx.set_pixels_per_point(ppp);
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
        wait_background_idle(&mut h);
        shot(&mut h, &format!("own_mixed_ppp_{ppp}"));
        hit_trip(&mut h, MIXED, &format!("ppp {ppp}"));
        let end = MIXED.len();
        click_at(&mut h, end);
        assert_eq!(sel(&mut h), (end..end, true), "the text end");
        let r = editor_rect(&mut h);
        click(&mut h, egui::pos2(r.left() + 50.0, r.bottom() - 3.0));
        assert_eq!(sel(&mut h), (end..end, true), "below the text: its end");
        let (from, to) = (
            caret(&mut h, end).center(),
            egui::pos2(r.left() + 50.0, r.top() - 40.0),
        );
        drag(&mut h, from, to);
        assert_eq!(
            sel(&mut h),
            (0..end, false),
            "dragged above the text: from its start"
        );
    }
}

fn long_note() -> String {
    (0..400)
        .map(|i| format!("line {i} of a long note with a little text to fill the row\n"))
        .collect()
}

#[test]
fn own_editor_pending_cursor_scrolls_far_lines_into_view_and_the_bottom_is_exact() {
    let fx = Fx::new();
    let text = long_note();
    let mut h = open(&fx, "Long.md", &text, true);
    assert_eq!(sel(&mut h), (0..0, true), "the caret starts at the top");
    assert!(
        st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .editor_scroll
            .offset
            < 1.0
    );
    for line in [300, 5, 399, 120, 200] {
        let b = byte_of_line(&text, line);
        st(&mut h)
            .tabs
            .active_tab_mut()
            .expect("tab")
            .pending_cursor = Some(b..b);
        frames(&mut h, 8);
        assert_eq!(sel(&mut h), (b..b, true));
        let (c, r) = (caret(&mut h, b), editor_rect(&mut h));
        assert!(
            r.contains_rect(c),
            "line {line}: the caret is in view: {c:?} in {r:?}"
        );
        if !matches!(line, 5 | 399) {
            assert!(
                (c.center().y - r.center().y).abs() < 2.0,
                "line {line}: centred: {c:?} vs {r:?}"
            );
        }
    }
    shot(&mut h, "own_long_pending");
    let e = &mut st(&mut h).tabs.active_tab_mut().expect("tab").editor_scroll;
    e.force = Some(1e9);
    frames(&mut h, 8);
    let e = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .clone();
    assert!(
        (e.offset - e.max_offset()).abs() < 0.6,
        "offset {} vs max {}",
        e.offset,
        e.max_offset()
    );
    let (r, last) = (editor_rect(&mut h), caret(&mut h, text.len()));
    assert!(
        (last.bottom() - r.bottom()).abs() <= 1.5,
        "last row bottom {} vs viewport bottom {}",
        last.bottom(),
        r.bottom()
    );
    shot(&mut h, "own_long_bottom");
    let (fx, text2) = (Fx::new(), text.trim_end_matches('\n').to_string());
    let mut h = open(&fx, "Long2.md", &text2, true);
    assert_eq!(
        st(&mut h)
            .docs
            .get(&fx.notes().join("Long2.md"))
            .expect("doc2")
            .text,
        text2
    );
    let e = &mut st(&mut h).tabs.active_tab_mut().expect("tab").editor_scroll;
    e.force = Some(1e9);
    frames(&mut h, 8);
    let e = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .clone();
    assert!(
        (e.offset - e.max_offset()).abs() < 0.6,
        "offset {} vs max {}",
        e.offset,
        e.max_offset()
    );
    let (r, last) = (editor_rect(&mut h), caret(&mut h, text2.len()));
    assert!(
        (last.bottom() - r.bottom()).abs() <= 1.5,
        "no trailing break: {} vs {} (offset {}, max {})",
        last.bottom(),
        r.bottom(),
        e.offset,
        e.max_offset()
    );
    let (fx, text) = (Fx::new(), long_note());
    let mut h = open(&fx, "Long.md", &text, true);
    h.event(Event::PointerMoved(egui::pos2(600.0, 400.0)));
    h.step();
    for _ in 0..6 {
        h.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, -200.0),
            modifiers: Modifiers::NONE,
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
        });
        h.step();
    }
    frames(&mut h, 4);
    let off = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .offset;
    assert!(off > 500.0, "scrolled down: {off}");
}

#[test]
fn own_editor_fills_its_scroll_map_in_source_view_and_syncs_with_the_preview() {
    let fx = Fx::new();
    let text = long_note();
    let mut h = open(&fx, "Long.md", &text, true);
    let (e, r) = {
        let t = st(&mut h).tabs.active_tab().expect("tab");
        (
            t.editor_scroll.clone(),
            h.get_by_role(Role::MultilineTextInput).rect(),
        )
    };
    assert!(
        !e.map.is_empty(),
        "the editor's map is filled in Source view too"
    );
    for line in [1usize, 7, 120] {
        let b = byte_of_line(&text, line);
        st(&mut h)
            .tabs
            .active_tab_mut()
            .expect("tab")
            .pending_cursor = Some(b..b);
        frames(&mut h, 8);
        let c = caret(&mut h, b);
        let e = st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .editor_scroll
            .clone();
        let y = c.top() - r.top() + e.offset;
        let (there, back) = (e.map.line_for_y(y), e.map.y_for_line(line as f32));
        assert!(
            (there - line as f32).abs() < 0.01,
            "line {line} starts at content y {y}: the map says line {there}"
        );
        assert!((back - y).abs() < 0.5, "y of line {line}: {back} vs {y}");
    }
    let mut o = own_opts(&fx);
    o.config.sync_scroll = false;
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 700.0));
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Long.md"),
        new_tab: true,
        line: None,
    });
    let t0 = std::time::Instant::now();
    while t0.elapsed() < Duration::from_millis(800) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let tab = st(&mut h).tabs.active.unwrap();
    st(&mut h).tabs.tabs[tab].editor_scroll.force = Some(6000.0);
    let t0 = std::time::Instant::now();
    while t0.elapsed() < Duration::from_millis(300) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let (eo, po) = (
        st(&mut h).tabs.tabs[tab].editor_scroll.offset,
        st(&mut h).tabs.tabs[tab].preview_scroll.offset,
    );
    assert!(
        eo > 5000.0 && po < 100.0,
        "precondition: editor {eo}, preview {po}"
    );
    st(&mut h).commands.push(Command::ToggleSyncScroll);
    let t0 = std::time::Instant::now();
    while t0.elapsed() < Duration::from_millis(600) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let t = &st(&mut h).tabs.tabs[tab];
    let (el, pl) = (
        t.editor_scroll.map.line_for_y(t.editor_scroll.offset),
        t.preview_scroll.map.line_for_y(t.preview_scroll.offset),
    );
    assert!(
        (el - pl).abs() < 8.0,
        "preview at source line {pl}, editor at {el}"
    );
    shot(&mut h, "own_sync_enabled");
}

#[test]
fn own_editor_keeps_the_preview_coupled_across_resizes() {
    let fx = Fx::new();
    let mut text = String::new();
    for i in 0..300 {
        text.push_str(&format!("## Section {i}\n\nParagraph {i}: lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.\n\n- item a\n- item b\n\n"));
    }
    let note = fx.notes().join("Long.md");
    std::fs::write(&note, &text).expect("write");
    let mut o = own_opts(&fx);
    o.config.theme = iron_sheets_core::config::ThemePref::Dark;
    let mut h = harness(o);
    h.set_size(vec2(1300.0, 800.0));
    let t0 = std::time::Instant::now();
    while st(&mut h).indexer.index().read().len() < 8 {
        h.step();
        assert!(t0.elapsed() < Duration::from_secs(10), "index");
        std::thread::sleep(Duration::from_millis(5));
    }
    st(&mut h).commands.push(Command::OpenPath {
        path: note,
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    assert!(st(&mut h).config.sync_scroll);
    h.event(Event::PointerMoved(Pos2::new(560.0, 400.0)));
    h.step();
    for _ in 0..60 {
        if st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .editor_scroll
            .offset
            >= st(&mut h)
                .tabs
                .active_tab()
                .expect("tab")
                .editor_scroll
                .max_offset()
                / 2.0
        {
            break;
        }
        h.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, -600.0),
            modifiers: Modifiers::NONE,
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
        });
        h.step();
    }
    settle(&mut h);
    let coupling = |h: &mut H| {
        let t = st(h).tabs.active_tab().expect("tab");
        let (e, p) = (&t.editor_scroll, &t.preview_scroll);
        let line = e.map.line_for_y(e.offset);
        (
            p.follow_offset(
                iron_sheets_app_core::scrollsync::Follow::Line(line),
                p.max_offset(),
            ),
            p.offset,
            line,
        )
    };
    let (_want, got, line) = coupling(&mut h);
    assert!(
        line > 100.0 && got > 500.0,
        "scrolled to the middle: line {line}, preview {got}"
    );
    let (line0, tol) = (line, 120.0);
    for (w, hgt) in [
        (800.0, 700.0),
        (1900.0, 900.0),
        (900.0, 600.0),
        (2560.0, 1080.0),
    ] {
        h.set_size(vec2(w, hgt));
        wait_background_idle(&mut h);
        frames(&mut h, 10);
        assert_eq!(
            st(&mut h).tabs.active_tab().expect("tab").view,
            ViewMode::Split
        );
        let (want, got, line) = coupling(&mut h);
        assert!(
            (line - line0).abs() < 40.0,
            "{w}: the editor keeps its place: line {line} vs {line0}"
        );
        assert!(
            got > 500.0,
            "{w}: the preview did not jump back to the top ({got})"
        );
        assert!(
            (want - got).abs() <= tol,
            "{w}x{hgt}: preview {got} vs map {want} (line {line})"
        );
    }
    shot(&mut h, "own_sync_after_resizes");
}

pub(crate) fn idle_3s(h: &mut H) -> (u32, u32) {
    for _ in 0..60 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let (mut now, mut timed) = (0, 0);
    for _ in 0..180 {
        h.step();
        if wants_immediate_repaint(h) {
            now += 1;
        } else if h
            .output()
            .viewport_output
            .values()
            .any(|v| v.repaint_delay != Duration::MAX)
        {
            timed += 1;
        }
    }
    (now, timed)
}

#[test]
fn own_editor_idle_repaints_only_for_the_blink() {
    for numbers in [false, true] {
        let fx = Fx::new();
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.show_line_numbers = numbers;
        let mut h = harness_dt(o, 1.0 / 60.0);
        st(&mut h).indexer.wait_idle(Duration::from_secs(10));
        st(&mut h).commands.push(Command::OpenPath {
            path: fx.notes().join("Welcome.md"),
            new_tab: true,
            line: None,
        });
        st(&mut h)
            .commands
            .push(Command::SetViewMode(ViewMode::Source));
        settle(&mut h);
        h.get_by_role(Role::MultilineTextInput).click();
        let (id, nav_gen) = {
            let t = st(&mut h).tabs.active_tab().expect("tab");
            (t.id, t.nav_gen)
        };
        assert!(
            h.ctx
                .memory(|m| m.has_focus(egui::Id::NULL.with(("editor", id, nav_gen)))),
            "the editor has the focus"
        );
        let r = idle_3s(&mut h);
        eprintln!(
            "OWN idle 3 s, line numbers {numbers}: {r:?} (frames repainting at once, timed wakeups)"
        );
        assert!(r.0 < 10, "a blink only asks for timed frames: {r:?}");
    }
}

#[test]
fn own_editor_drag_autoscrolls_near_the_edges_and_stops_on_release() {
    let fx = Fx::new();
    let text = long_note();
    let mut h = open_dt(&fx, "Long.md", &text, true, 0.05);
    let r = editor_rect(&mut h);
    let (l30, l40) = (byte_of_line(&text, 30), byte_of_line(&text, 40));
    let from = caret(&mut h, l30).center();
    h.hover_at(from);
    h.step();
    press(&mut h, from, true);
    assert_eq!(sel(&mut h).0, l30..l30);
    let offset = |h: &mut H| st(h).tabs.active_tab().expect("tab").editor_scroll.offset;
    let below = egui::pos2(from.x, r.bottom() + 20.0);
    h.event(Event::PointerMoved(below));
    h.step();
    let before = offset(&mut h);
    frames(&mut h, 20);
    let (after, picked) = (offset(&mut h), sel(&mut h));
    assert!(
        after > before + 200.0,
        "dragging below the pane scrolls it down: {before} -> {after}"
    );
    assert_eq!(picked.0.start, l30, "the anchor stays");
    assert!(
        picked.0.end > l40 && picked.1,
        "the selection grows down to the pointer's row: {:?}",
        picked.0
    );
    shot(&mut h, "own_drag_autoscroll");
    let above = egui::pos2(from.x, r.top() - 20.0);
    h.event(Event::PointerMoved(above));
    h.step();
    frames(&mut h, 20);
    let (up, picked) = (offset(&mut h), sel(&mut h));
    assert!(
        up + 200.0 < after,
        "dragging above the pane scrolls it up: {after} -> {up}"
    );
    assert_eq!(
        (picked.0.end, !picked.1),
        (l30, true),
        "now its head is at the end (l30) and it extends upwards: {picked:?}"
    );
    press(&mut h, above, false);
    let (off, picked) = (offset(&mut h), sel(&mut h));
    frames(&mut h, 20);
    assert_eq!(
        (offset(&mut h), sel(&mut h)),
        (off, picked),
        "no autoscroll without a button held"
    );
}

#[test]
fn alt_click_drag_and_double_click_add_selections() {
    let fx = Fx::new();
    let text = "alpha beta gamma delta\n";
    let mut h = open_dt(&fx, "Multi.md", text, true, 0.02);
    frames(&mut h, 20);
    click_at(&mut h, 0);
    let alt = |h: &mut H, on: bool| {
        h.event(Event::ModifiersChanged(if on {
            Modifiers::ALT
        } else {
            Modifiers::NONE
        }));
        h.step();
    };
    let ranges = |h: &mut H| {
        st(h)
            .tabs
            .active_tab()
            .expect("tab")
            .sel
            .ranges()
            .iter()
            .map(iron_sheets_app_core::editor::selection::Sel::range)
            .collect::<Vec<_>>()
    };
    alt(&mut h, true);
    drag_bytes(&mut h, 6, 10);
    alt(&mut h, false);
    assert_eq!(ranges(&mut h), vec![0..0, 6..10]);
    for _ in 0..20 {
        h.step();
    }
    alt(&mut h, true);
    let d = caret(&mut h, 19).center();
    click(&mut h, d);
    click(&mut h, d);
    alt(&mut h, false);
    assert_eq!(ranges(&mut h), vec![0..0, 6..10, 17..22]);
    for _ in 0..20 {
        h.step();
    }
    alt(&mut h, true);
    drag_bytes(&mut h, 11, 19);
    alt(&mut h, false);
    assert_eq!(ranges(&mut h), vec![0..0, 6..10, 11..22]);
}
