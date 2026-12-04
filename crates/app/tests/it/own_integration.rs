use crate::common::*;
use crate::own_editor::{H, caret, frames, idle_3s, own_opts, st};
use egui::accesskit::{Action, ActionData, ActionRequest, NodeId, Role, TreeId};
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

fn open_cfg(fx: &Fx, name: &str, text: &str, cfg: impl FnOnce(&mut iron_sheets::AppOptions)) -> H {
    let p = fx.notes().join(name);
    std::fs::write(&p, text).expect("write note");
    let mut o = own_opts(fx);
    cfg(&mut o);
    let mut h = harness_dt(o, 0.25);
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
    h
}

fn node_id<'t>(n: &impl NodeT<'t>) -> NodeId {
    NodeId((u128::from(n.accesskit_node().id()) >> 64) as u64)
}

fn jump(h: &mut H, byte: usize) {
    st(h).tabs.active_tab_mut().expect("tab").pending_cursor = Some(byte..byte);
    settle(h);
}

fn doc_text(h: &mut H) -> String {
    let s: &mut AppState = st(h);
    let path = s.tabs.active_tab().expect("tab").path.clone();
    s.docs.get(&path).expect("doc").text.clone()
}

fn painted_numbers(h: &mut H) -> Vec<(u32, f32)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match s {
            egui::Shape::Text(t) => out.push((t.galley.text().to_owned(), t.pos)),
            egui::Shape::Vec(v) => v.iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }
    let text_x = caret(h, 0).left();
    let mut all = Vec::new();
    for cs in &h.output().shapes {
        walk(&cs.shape, &mut all);
    }
    let mut v: Vec<(u32, f32)> = all
        .into_iter()
        .filter(|(_, p)| p.x < text_x)
        .filter_map(|(t, p)| Some((t.parse().ok()?, p.y)))
        .collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    v
}

const LONG: usize = 45_000;

fn long_line_note() -> (String, [usize; 5]) {
    let mut s = String::new();
    let mut starts = [0usize; 5];
    for (i, line) in ["first", "second", &"w".repeat(LONG), "fourth", "fifth"]
        .iter()
        .enumerate()
    {
        starts[i] = s.len();
        s.push_str(line);
        s.push('\n');
    }
    (s, starts)
}

#[test]
fn the_gutter_numbers_lines_not_chunks() {
    let fx = Fx::new();
    let (text, starts) = long_line_note();
    let mut h = open_cfg(&fx, "Gutter.md", &text, |o| {
        o.config.show_line_numbers = true
    });
    let top = painted_numbers(&mut h);
    assert_eq!(
        top.iter().map(|n| n.0).take(3).collect::<Vec<_>>(),
        [1, 2, 3],
        "the first lines: {top:?}"
    );
    jump(&mut h, starts[4]);
    frames(&mut h, 4);
    let below = painted_numbers(&mut h);
    let nums: Vec<u32> = below.iter().map(|n| n.0).collect();
    assert!(
        nums.ends_with(&[4, 5, 6]),
        "numbers after the long line: {nums:?}"
    );
    assert_eq!(
        nums.iter().filter(|&&n| n == 3).count(),
        usize::from(nums.contains(&3)),
        "line 3 is numbered at most once: {nums:?}"
    );
    for (n, y) in below.iter().filter(|n| n.0 <= 5) {
        let row = caret(&mut h, starts[*n as usize - 1]);
        assert!(
            (row.top() - y).abs() < 2.0,
            "number {n} is on the first row of its line: {} vs {y}",
            row.top()
        );
    }
    shot(&mut h, "own_s5_gutter_long_line");
    let fx2 = Fx::new();
    let mut plain = open_cfg(&fx2, "Plain.md", &text, |_| {});
    let x_plain = caret(&mut plain, 0).left();
    let x_gutter = {
        jump(&mut h, 0);
        caret(&mut h, 0).left()
    };
    assert!(
        x_gutter > x_plain + 8.0,
        "the gutter takes room: {x_gutter} vs {x_plain}"
    );
}

#[test]
fn the_scroll_map_follows_source_lines_past_a_long_line() {
    let fx = Fx::new();
    let (text, starts) = long_line_note();
    let mut h = open_cfg(&fx, "Map.md", &text, |_| {});
    jump(&mut h, starts[4]);
    frames(&mut h, 4);
    let map = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .map
        .clone();
    let top = caret(&mut h, 0).top();
    for (line, &b) in starts.iter().enumerate() {
        let y = caret(&mut h, b).top() - top;
        assert!(
            (map.y_for_line(line as f32) - y).abs() < 1.0,
            "line {line} (byte {b}) is at {y}, the map says {}",
            map.y_for_line(line as f32)
        );
    }
    let y4 = caret(&mut h, starts[4]).top() - top;
    assert!(
        (map.line_for_y(y4) - 4.0).abs() < 0.05,
        "line_for_y({y4}) = {}",
        map.line_for_y(y4)
    );
    assert!(
        map.line_for_y(y4 - 1.0) > 3.9 && map.line_for_y(y4 - 1.0) < 4.0,
        "just above line 4 is the end of line 3: {}",
        map.line_for_y(y4 - 1.0)
    );
}

#[test]
fn accesskit_lists_the_visible_text_runs_and_the_selection() {
    let fx = Fx::new();
    let text: String = (0..4000)
        .map(|i| format!("line {i} of a note that is long enough to need a window\n"))
        .collect();
    let mut h = open_cfg(&fx, "Access.md", &text, |_| {});
    let ed = h.get_by_role(Role::MultilineTextInput);
    let runs: Vec<_> = ed
        .children()
        .filter(|n| n.accesskit_node().role() == Role::TextRun)
        .collect();
    assert!(
        !runs.is_empty() && runs.len() < 120,
        "{} text runs",
        runs.len()
    );
    assert!(
        runs[0]
            .value()
            .is_some_and(|v| v.starts_with("line 0 of a note")),
        "the first run is the first line: {:?}",
        runs[0].value()
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    frames(&mut h, 3);
    let ed = h.get_by_role(Role::MultilineTextInput);
    let ids: Vec<NodeId> = ed
        .children()
        .filter(|n| n.accesskit_node().role() == Role::TextRun)
        .map(|n| node_id(&n))
        .collect();
    let selection = *ed
        .accesskit_node()
        .data()
        .text_selection()
        .expect("a selection is exposed");
    assert_eq!(
        selection.anchor.node, ids[0],
        "the selection starts at the first run"
    );
    assert_eq!(
        selection.focus.node,
        *ids.last().expect("runs"),
        "and is clamped to the last run in the window"
    );
    let id = node_id(&ed);
    jump(&mut h, 0);
    h.event(Event::AccessKitActionRequest(ActionRequest {
        action: Action::ReplaceSelectedText,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: Some(ActionData::Value("typed ".into())),
    }));
    frames(&mut h, 3);
    assert!(
        doc_text(&mut h).starts_with("typed line 0 of"),
        "ReplaceSelectedText inserted at the caret"
    );
    assert!(
        !h.get_by_role(Role::MultilineTextInput)
            .accesskit_node()
            .data()
            .is_read_only(),
        "editable"
    );
}

#[test]
fn accesskit_off_builds_no_text_window() {
    let fx = Fx::new();
    let p = fx.notes().join("NoAccess.md");
    std::fs::write(
        &p,
        (0..500).map(|i| format!("line {i}\n")).collect::<String>(),
    )
    .expect("write note");
    let ctx = egui::Context::default();
    ctx.disable_accesskit();
    let mut app = iron_sheets::App::new(&ctx, own_opts(&fx));
    app.state.indexer.wait_idle(Duration::from_secs(10));
    app.state.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    app.state
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    let frame = |app: &mut iron_sheets::App| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 720.0),
            )),
            predicted_dt: 1.0 / 60.0,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
    };
    for _ in 0..40 {
        frame(&mut app);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.state.ui.editor.cached_tabs(), 1, "the own view ran");
    assert_eq!(
        app.state.ui.editor.access_builds(&ctx),
        0,
        "no accessibility work while AccessKit is off"
    );
    ctx.enable_accesskit();
    for _ in 0..3 {
        frame(&mut app);
    }
    assert!(
        app.state.ui.editor.access_builds(&ctx) > 0,
        "and with a screen reader the window is built"
    );
}

#[test]
fn idle_prefetch_fills_and_the_sweep_lets_go_of_far_units() {
    let fx = Fx::new();
    let lines = 60_000usize;
    let text: String = (0..lines)
        .map(|i| format!("line {i}: some words to fill a row of the editor\n"))
        .collect();
    let mut h = open_cfg(&fx, "Sweep.md", &text, |_| {});
    let real = |h: &mut H| {
        let id = crate::own_editor::tab_id(h);
        let s = st(h).ui.editor.stats(id).expect("layout");
        lines - s.placeholders.min(lines)
    };
    for _ in 0..80 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let idle = real(&mut h);
    assert!(
        idle > 100 && idle < 2000,
        "idle frames lay the units around the viewport out: {idle}"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    for _ in 0..200 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let after = real(&mut h);
    assert!(
        after < 4000,
        "units far from the view were let go of: {after} are laid out"
    );
    assert!(after > 40, "and the ones around it are exact: {after}");
    let (now, _) = idle_3s(&mut h);
    assert!(
        now < 60,
        "idle again: only the caret's blink repaints: {now}"
    );
}

#[test]
fn ctrl_hover_and_ctrl_click_on_a_link_work_in_the_own_view() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Target.md"), "# Target\n\nIntro of the target note, long enough to show in the page preview.\n\n- one\n- two\n")
        .expect("write");
    let mut h = open_cfg(&fx, "Src.md", "Go to [[Target]] now\n", |_| {});
    let at = caret(&mut h, 8).center();
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    h.event(Event::PointerMoved(at));
    let mut open = false;
    for _ in 0..800 {
        h.step();
        open = st(&mut h).ui.page_popup.is_open();
        if open {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(open, "Ctrl+hover on the link opens the page preview");
    for _ in 0..100 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    shot(&mut h, "own_s5_link_hover");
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
    settle(&mut h);
    let active = st(&mut h).tabs.active_tab().expect("tab").path.clone();
    assert!(
        active.ends_with("Target.md"),
        "Ctrl+click opened the target: {active:?}"
    );
}

#[test]
fn a_middle_click_pastes_the_primary_selection_but_opens_a_link() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Target.md"), "# Target\n").expect("write");
    let mut h = open_cfg(&fx, "Mid.md", "alpha beta\nGo to [[Target]] now\n", |o| {
        o.config.middle_click_paste = true
    });
    let middle = |h: &mut H, p: egui::Pos2, text: &str| {
        h.event(Event::PointerMoved(p));
        h.step();
        h.event(Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Middle,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.event(Event::MiddleClickPaste {
            pos: p,
            text: text.into(),
        });
        h.step();
        h.event(Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Middle,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        settle(h);
    };
    let p = caret(&mut h, 5).center();
    middle(&mut h, p, "XY");
    assert!(
        doc_text(&mut h).starts_with("alphaXY beta\n"),
        "pasted at the pointer: {:?}",
        doc_text(&mut h)
    );
    let at = doc_text(&mut h).find("[[Target]]").expect("link") + 4;
    let p = caret(&mut h, at).center();
    let before = doc_text(&mut h);
    let tabs = st(&mut h).tabs.tabs.len();
    middle(&mut h, p, "ZZ");
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        tabs + 1,
        "the link opened in a new tab"
    );
    let mid = st(&mut h)
        .tabs
        .tabs
        .iter()
        .find(|t| t.path.ends_with("Mid.md"))
        .expect("tab")
        .path
        .clone();
    assert_eq!(
        st(&mut h).docs.get(&mid).expect("doc").text,
        before,
        "and the PRIMARY selection stayed out of the note"
    );
}

#[test]
fn a_middle_click_pastes_nothing_by_default() {
    let fx = Fx::new();
    let mut h = open_cfg(&fx, "Mid.md", "alpha beta\n", |_| {});
    let p = caret(&mut h, 5).center();
    h.event(Event::PointerMoved(p));
    h.step();
    h.event(Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Middle,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.event(Event::MiddleClickPaste {
        pos: p,
        text: "on, clear, copy".into(),
    });
    h.step();
    h.event(Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Middle,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    settle(&mut h);
    assert_eq!(doc_text(&mut h), "alpha beta\n");
}

#[test]
fn find_highlights_survive_typing_a_multibyte_char_before_a_match() {
    let fx = Fx::new();
    let mut h = open_cfg(&fx, "Find.md", "xbeta\néééééé beta line\n", |_| {});
    st(&mut h).find_request = true;
    settle(&mut h);
    h.get_all_by_role(Role::TextInput)
        .next()
        .expect("find field")
        .type_text("beta");
    settle(&mut h);
    st(&mut h).focus_editor = true;
    frames(&mut h, 2);
    for c in ["字", "é", "x"] {
        h.event(Event::Text(c.into()));
        h.step();
    }
    settle(&mut h);
    assert!(
        doc_text(&mut h).contains('字'),
        "typed: {:?}",
        doc_text(&mut h)
    );
}

#[test]
fn accesskit_replace_selected_text_leaves_a_read_only_note_alone() {
    let fx = Fx::new();
    let mut h = open_cfg(&fx, "Ro.md", "read only text\n", |_| {});
    let path = st(&mut h).tabs.active_tab().expect("tab").path.clone();
    st(&mut h).docs.get_mut(&path).expect("doc").read_only = true;
    frames(&mut h, 2);
    let ed = h.get_by_role(Role::MultilineTextInput);
    assert!(
        ed.accesskit_node().data().is_read_only(),
        "exposed as read-only"
    );
    let id = node_id(&ed);
    h.event(Event::AccessKitActionRequest(ActionRequest {
        action: Action::ReplaceSelectedText,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: Some(ActionData::Value("nope".into())),
    }));
    frames(&mut h, 3);
    assert_eq!(doc_text(&mut h), "read only text\n");
}
