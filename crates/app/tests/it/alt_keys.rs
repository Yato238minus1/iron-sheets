use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::path::PathBuf;
use std::time::Duration;

type H = Harness<'static, Slot>;

fn setup(name: &str, body: &str) -> (Fx, H, PathBuf) {
    setup_keys(name, body, &[])
}

fn setup_keys(name: &str, body: &str, keys: &[(&str, &str)]) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let path = fx.notes().join(name);
    std::fs::write(&path, body).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    for (id, k) in keys {
        o.config.keybindings.insert((*id).into(), vec![(*k).into()]);
    }
    let mut h = harness(o);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.get_all_by_label(name)
        .next()
        .expect("file in tree")
        .click();
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    (fx, h, path)
}

fn text(h: &mut H, p: &std::path::Path) -> String {
    h.state_mut()
        .app()
        .state
        .docs
        .get(p)
        .expect("doc")
        .text
        .clone()
}

fn select(h: &mut H, range: std::ops::Range<usize>) {
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(range);
    }
    settle(h);
}

fn cursor(h: &mut H) -> Option<std::ops::Range<usize>> {
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .and_then(|t| t.cursor.clone())
}

fn alt_press(h: &mut H, m: Modifiers, key: Key, typed: Option<&str>) -> Option<String> {
    let ev = &mut h.input_mut().events;
    ev.push(Event::ModifiersChanged(m));
    ev.push(Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: m,
    });
    if let Some(t) = typed {
        ev.push(Event::Text(t.into()));
    }
    ev.push(Event::Key {
        key,
        physical_key: Some(key),
        pressed: false,
        repeat: false,
        modifiers: m,
    });
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        });
    h.event(Event::ModifiersChanged(Modifiers::default()));
    settle(h);
    copied
}

#[test]
fn alt_up_down_move_lines() {
    let (_fx, mut h, p) = setup("M.md", "one\ntwo\nthree\n");
    select(&mut h, 5..5);
    alt_press(&mut h, Modifiers::ALT, Key::ArrowDown, None);
    assert_eq!(text(&mut h, &p), "one\nthree\ntwo\n");
    alt_press(&mut h, Modifiers::ALT, Key::ArrowUp, None);
    assert_eq!(text(&mut h, &p), "one\ntwo\nthree\n");
    select(&mut h, 5..5);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowDown);
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "one\nthree\ntwo\n");
}

#[test]
fn alt_shift_up_down_duplicate_lines_and_do_not_move() {
    let (_fx, mut h, p) = setup("D.md", "one\ntwo\nthree\n");
    select(&mut h, 5..5);
    alt_press(
        &mut h,
        Modifiers::ALT | Modifiers::SHIFT,
        Key::ArrowDown,
        None,
    );
    assert_eq!(text(&mut h, &p), "one\ntwo\ntwo\nthree\n");
    assert_eq!(cursor(&mut h), Some(9..9), "caret on the lower copy");
    alt_press(
        &mut h,
        Modifiers::ALT | Modifiers::SHIFT,
        Key::ArrowUp,
        None,
    );
    assert_eq!(text(&mut h, &p), "one\ntwo\ntwo\ntwo\nthree\n");
    assert_eq!(cursor(&mut h), Some(9..9), "caret stays on the upper copy");
    shot(&mut h, "alt-keys-duplicate");
}

#[test]
fn alt_x_cuts_alt_c_copies_and_no_character_leaks() {
    let (_fx, mut h, p) = setup("C.md", "alpha beta gamma\n");
    select(&mut h, 6..10);
    let copied = alt_press(&mut h, Modifiers::ALT, Key::C, Some("c"));
    assert_eq!(copied.as_deref(), Some("beta"));
    assert_eq!(
        text(&mut h, &p),
        "alpha beta gamma\n",
        "Alt+C neither edits nor types"
    );
    let cut = alt_press(&mut h, Modifiers::ALT, Key::X, Some("x"));
    assert_eq!(cut.as_deref(), Some("beta"));
    assert_eq!(
        text(&mut h, &p),
        "alpha  gamma\n",
        "selection removed, no x typed"
    );
    select(&mut h, 0..5);
    let altgr = Modifiers {
        alt: true,
        ctrl: true,
        command: true,
        ..Default::default()
    };
    alt_press(&mut h, altgr, Key::X, None);
    assert_eq!(text(&mut h, &p), "alpha  gamma\n");
}

#[test]
fn alt_x_and_alt_c_without_selection_take_the_whole_line() {
    let (_fx, mut h, p) = setup("L.md", "one\ntwo\nthree");
    select(&mut h, 5..5);
    let copied = alt_press(&mut h, Modifiers::ALT, Key::C, Some("c"));
    assert_eq!(copied.as_deref(), Some("two\n"));
    assert_eq!(text(&mut h, &p), "one\ntwo\nthree", "copy keeps the text");
    assert_eq!(cursor(&mut h), Some(5..5), "copy keeps the caret");
    let cut = alt_press(&mut h, Modifiers::ALT, Key::X, Some("x"));
    assert_eq!(cut.as_deref(), Some("two\n"));
    assert_eq!(text(&mut h, &p), "one\nthree", "line removed, no x typed");
    select(&mut h, 6..6);
    let last = alt_press(&mut h, Modifiers::ALT, Key::C, Some("c"));
    assert_eq!(
        last.as_deref(),
        Some("three\n"),
        "the last line gets a newline"
    );
    shot(&mut h, "alt-keys-cut-line");
}

#[test]
fn alt_binding_for_a_format_wins_and_types_nothing() {
    let (_fx, mut h, p) = setup_keys("F.md", "alpha beta\n", &[("editor.code", "Alt+C")]);
    select(&mut h, 6..10);
    let copied = alt_press(&mut h, Modifiers::ALT, Key::C, Some("c"));
    assert_eq!(copied, None, "the default Alt+C copy does not also run");
    assert_eq!(text(&mut h, &p), "alpha `beta`\n");
    shot(&mut h, "alt-keys-code-binding");
}

#[test]
fn alt_left_still_navigates_back() {
    let fx = Fx::new();
    for n in ["A.md", "B.md"] {
        std::fs::write(fx.notes().join(n), "x\n").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    let active = |h: &mut H| {
        h.state_mut()
            .app()
            .state
            .tabs
            .active_path()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
    };
    h.get_all_by_label("A.md").next().expect("A").click();
    settle(&mut h);
    h.get_all_by_label("B.md").next().expect("B").click();
    settle(&mut h);
    assert_eq!(active(&mut h).as_deref(), Some("B.md"));
    alt_press(&mut h, Modifiers::ALT, Key::ArrowLeft, None);
    assert_eq!(active(&mut h).as_deref(), Some("A.md"));
}

#[test]
fn alt_keys_work_in_typst_notes() {
    let (_fx, mut h, p) = setup("T.typ", "one\ntwo\n");
    select(&mut h, 0..3);
    let copied = alt_press(&mut h, Modifiers::ALT, Key::C, Some("c"));
    assert_eq!(copied.as_deref(), Some("one"));
    assert_eq!(text(&mut h, &p), "one\ntwo\n", "no c typed");
    select(&mut h, 0..0);
    alt_press(&mut h, Modifiers::ALT, Key::ArrowDown, None);
    assert_eq!(text(&mut h, &p), "two\none\n");
}

#[test]
fn ctrl_alt_keys_that_type_a_character_insert_it_and_run_nothing() {
    let (_fx, mut h, p) = setup("G.md", "x\n");
    let altgr = Modifiers {
        alt: true,
        ctrl: true,
        command: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    let mut want = String::new();
    for (key, ch) in [
        (Key::Num8, "["),
        (Key::Num9, "]"),
        (Key::Q, "@"),
        (Key::Minus, "\\"),
        (Key::Num7, "{"),
        (Key::Num0, "}"),
        (Key::E, "€"),
        (Key::Plus, "~"),
        (Key::Num2, "²"),
        (Key::OpenBracket, "["),
        (Key::Backslash, "\\"),
    ] {
        let tabs = h.state_mut().app().state.tabs.tabs.len();
        select(&mut h, want.len()..want.len());
        alt_press(&mut h, altgr, key, Some(ch));
        want.push_str(ch);
        assert_eq!(
            text(&mut h, &p),
            format!("{want}x\n"),
            "Ctrl+Alt+{key:?} types {ch}"
        );
        assert_eq!(
            h.state_mut().app().state.tabs.tabs.len(),
            tabs,
            "no command ran"
        );
    }
    shot(&mut h, "alt-keys-altgr");
}

const GERMAN_ALTGR: [(Key, Key, &str); 12] = [
    (Key::Q, Key::Q, "@"),
    (Key::OpenCurlyBracket, Key::Num7, "{"),
    (Key::OpenBracket, Key::Num8, "["),
    (Key::CloseBracket, Key::Num9, "]"),
    (Key::CloseCurlyBracket, Key::Num0, "}"),
    (Key::Backslash, Key::Minus, "\\"),
    (Key::CloseBracket, Key::CloseBracket, "~"),
    (Key::Pipe, Key::IntlBackslash, "|"),
    (Key::E, Key::E, "€"),
    (Key::Num2, Key::Num2, "²"),
    (Key::Num3, Key::Num3, "³"),
    (Key::M, Key::M, "µ"),
];

fn win_key(key: Key, physical: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: Some(physical),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn windows_altgr(h: &mut H, key: Key, physical: Key, typed: &str, held: bool) {
    let ev = &mut h.input_mut().events;
    ev.push(Event::ModifiersChanged(
        Modifiers::CTRL | Modifiers::COMMAND,
    ));
    ev.push(Event::ModifiersChanged(Modifiers::NONE));
    ev.push(win_key(Key::AltRight, Key::AltRight, true));
    if held {
        h.step();
    }
    let ev = &mut h.input_mut().events;
    ev.push(win_key(key, physical, true));
    ev.push(Event::Text(typed.into()));
    ev.push(win_key(key, physical, false));
    if held {
        h.step();
    }
    h.input_mut()
        .events
        .push(win_key(Key::AltRight, Key::AltRight, false));
    settle(h);
}

fn setup_view(name: &str, keys: &[(&str, &str)], mode: ViewMode) -> (Fx, H, PathBuf) {
    let (fx, mut h, p) = setup_keys(name, "x\n", keys);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(mode));
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    (fx, h, p)
}

#[test]
fn windows_altgr_types_german_characters_in_source_and_live() {
    for mode in [ViewMode::Source, ViewMode::Live] {
        for held in [false, true] {
            let (_fx, mut h, p) = setup_view("W.md", &[("tab.new", "Ctrl+Alt+Q")], mode);
            let tabs = h.state_mut().app().state.tabs.tabs.len();
            let mut want = String::new();
            for (key, physical, ch) in GERMAN_ALTGR {
                select(&mut h, want.len()..want.len());
                windows_altgr(&mut h, key, physical, ch, held);
                want.push_str(ch);
                assert_eq!(
                    text(&mut h, &p),
                    format!("{want}x\n"),
                    "{mode:?}: AltGr+{physical:?} types {ch}"
                );
            }
            assert_eq!(
                h.state_mut().app().state.tabs.tabs.len(),
                tabs,
                "{mode:?}: the Ctrl+Alt+Q binding did not run"
            );
            shot(&mut h, &format!("alt-keys-windows-altgr-{mode:?}"));
        }
    }
}

#[test]
fn windows_ctrl_alt_without_text_still_runs_its_shortcut() {
    let (_fx, mut h, p) = setup_view("S.md", &[("tab.new", "Ctrl+Alt+Q")], ViewMode::Source);
    let tabs = h.state_mut().app().state.tabs.tabs.len();
    let m = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::ALT;
    alt_press(&mut h, m, Key::Q, None);
    assert_eq!(text(&mut h, &p), "x\n");
    assert_eq!(h.state_mut().app().state.tabs.tabs.len(), tabs + 1);
    let (_fx, mut h, _p) = setup_view("S.md", &[("tab.new", "Ctrl+Alt+Q")], ViewMode::Live);
    let tabs = h.state_mut().app().state.tabs.tabs.len();
    h.input_mut()
        .events
        .push(win_key(Key::AltRight, Key::AltRight, true));
    h.step();
    let ev = &mut h.input_mut().events;
    ev.push(win_key(Key::Q, Key::Q, true));
    ev.push(win_key(Key::Q, Key::Q, false));
    h.step();
    h.input_mut()
        .events
        .push(win_key(Key::AltRight, Key::AltRight, false));
    settle(&mut h);
    assert_eq!(
        h.state_mut().app().state.tabs.tabs.len(),
        tabs + 1,
        "AltGr+Q without text is Ctrl+Alt+Q"
    );
}

#[test]
fn a_line_taken_whole_pastes_above_the_current_line() {
    let (_fx, mut h, p) = setup("P.md", "öne\ntwo\nthree");
    select(&mut h, 1..1);
    alt_press(&mut h, Modifiers::ALT, Key::X, Some("x"));
    select(&mut h, 7..7);
    h.event(Event::Paste("öne\r\n".into()));
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "two\nöne\nthree");
    assert_eq!(
        cursor(&mut h),
        Some(12..12),
        "the caret keeps its place in the line"
    );
    h.event(Event::Paste("öne".into()));
    settle(&mut h);
    assert_eq!(
        text(&mut h, &p),
        "two\nöne\nthröneee",
        "other text goes in at the caret"
    );
}

#[test]
fn a_whole_line_paste_undoes_to_its_caret_and_ends_with_the_next_copy() {
    let (_fx, mut h, p) = setup("P.md", "öne\ntwo\nthree");
    select(&mut h, 1..1);
    alt_press(&mut h, Modifiers::ALT, Key::C, Some("c"));
    settle(&mut h);
    select(&mut h, 7..7);
    h.event(Event::Paste("öne\n".into()));
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "öne\nöne\ntwo\nthree");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "öne\ntwo\nthree");
    assert_eq!(cursor(&mut h), Some(7..7), "back at the caret of the paste");
    select(&mut h, 0..5);
    h.event(Event::Copy);
    settle(&mut h);
    select(&mut h, 7..7);
    h.event(Event::Paste("öne\n".into()));
    settle(&mut h);
    assert_eq!(
        text(&mut h, &p),
        "öne\ntwöne\no\nthree",
        "the same text, selected, goes in at the caret"
    );
}

#[test]
fn a_whole_line_pasted_on_the_heading_below_a_fold_stays_visible() {
    use iron_sheets_app_core::fold::FoldOp;
    let (_fx, mut h, p) = setup("P.md", "x\n# A\na\n# B\nb\n");
    select(&mut h, 0..0);
    alt_press(&mut h, Modifiers::ALT, Key::C, Some("c"));
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::Fold(FoldOp::At(p.clone(), 2)));
    settle(&mut h);
    select(&mut h, 10..10);
    let heads = |h: &mut H| {
        let st = &h.state_mut().app().state;
        st.docs.get(&p).expect("doc").folds.heads().to_vec()
    };
    assert_eq!(heads(&mut h), [2]);
    h.event(Event::Paste("x\n".into()));
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "x\n# A\na\nx\n# B\nb\n");
    assert!(heads(&mut h).is_empty(), "the pasted line is shown");
}
