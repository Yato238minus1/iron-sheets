use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::core::dialogs::Dialog;
use iron_sheets::state::AppState;
use std::path::{Path, PathBuf};
use std::time::Duration;

type H = egui_kittest::Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn row(h: &H, label: &str) -> Pos2 {
    h.get_all_by_label(label)
        .find(|n| n.accesskit_node().role() == Role::TreeItem)
        .unwrap_or_else(|| panic!("tree row {label}"))
        .rect()
        .center()
}

fn click(h: &mut H, pos: Pos2, modifiers: Modifiers) {
    h.event(Event::PointerMoved(pos));
    h.event(Event::ModifiersChanged(modifiers));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        });
        h.step();
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    settle(h);
}

fn right_click(h: &mut H, pos: Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

fn wait_for(h: &mut H, p: &Path) {
    let t0 = std::time::Instant::now();
    while !p.exists() && t0.elapsed() < Duration::from_secs(10) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(h);
    assert!(p.exists(), "{}", p.display());
}

fn selected(h: &H, label: &str) -> bool {
    h.get_all_by_label(label)
        .find(|n| n.accesskit_node().role() == Role::TreeItem)
        .is_some_and(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
}

fn confirm_message(h: &mut H) -> Option<(String, usize)> {
    match &st(h).dialogs.current {
        Some(Dialog::Confirm { message, on_ok, .. }) => Some((message.clone(), on_ok.len())),
        _ => None,
    }
}

#[test]
fn ctrl_click_marks_rows_then_ctrl_c_and_ctrl_v_copy_them_into_the_focused_folder() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    let tabs = st(&mut h).tabs.tabs.len();
    let (ideas, reading) = (row(&h, "Ideas.md"), row(&h, "Reading.md"));
    click(&mut h, ideas, Modifiers::COMMAND);
    click(&mut h, reading, Modifiers::COMMAND);
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        tabs,
        "Ctrl+click marks, opens nothing"
    );
    assert!(selected(&h, "Ideas.md") && selected(&h, "Reading.md"));
    assert!(!selected(&h, "Math.md"));
    shot(&mut h, "tree_select_marked");
    h.event(Event::Copy);
    settle(&mut h);
    let projects = row(&h, "Projects");
    click(&mut h, projects, Modifiers::NONE);
    assert!(!selected(&h, "Ideas.md"), "a plain click clears the marks");
    h.event(Event::Paste("anything".into()));
    settle(&mut h);
    let to = fx.notes().join("Projects");
    wait_for(&mut h, &to.join("Ideas.md"));
    wait_for(&mut h, &to.join("Reading.md"));
    assert!(fx.notes().join("Ideas.md").exists(), "a copy, not a move");
    h.key_press_modifiers(Modifiers::COMMAND, Key::V);
    settle(&mut h);
    h.get_by_label("Decide for each one");
    shot(&mut h, "tree_paste_names_taken");
    h.get_by_label("Keep both").click();
    settle(&mut h);
    wait_for(&mut h, &to.join("Ideas (2).md"));
    shot(&mut h, "tree_select_pasted");
}

#[test]
fn the_context_menu_copies_and_pastes_into_the_row_folder() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    let math = row(&h, "Math.md");
    right_click(&mut h, math);
    assert!(
        h.get_by_label("Paste Ctrl+V")
            .accesskit_node()
            .is_disabled(),
        "greyed while the tree clipboard is empty"
    );
    h.get_by_label("Copy Ctrl+C").click();
    settle(&mut h);
    let day = row(&h, "2024-01-02.md");
    right_click(&mut h, day);
    shot(&mut h, "tree_select_menu_paste");
    h.get_by_label("Paste Ctrl+V").click();
    wait_for(&mut h, &fx.journal().join("Math.md"));
}

#[test]
fn shift_click_and_shift_arrows_select_a_range_that_enter_opens_and_delete_trashes_at_once() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    let ideas = row(&h, "Ideas.md");
    click(&mut h, ideas, Modifiers::NONE);
    let reading = row(&h, "Reading.md");
    click(&mut h, reading, Modifiers::SHIFT);
    let between = |h: &mut H, a: &str, b: &str| -> Vec<PathBuf> {
        let rows = st(h).tree.rows();
        let at = |n: &str| rows.iter().position(|r| r.entry.name == n).expect("row");
        rows[at(a)..=at(b)]
            .iter()
            .filter(|r| !r.is_root)
            .map(|r| r.entry.path.clone())
            .collect()
    };
    let want = between(&mut h, "Ideas.md", "Reading.md");
    assert!(want.len() >= 3, "{want:?}");
    assert!(selected(&h, "Math.md"), "inside the range");
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    settle(&mut h);
    let want = between(&mut h, "Ideas.md", "Welcome.md");
    assert!(selected(&h, "Welcome.md"), "Shift+Down extends");
    shot(&mut h, "tree_select_range");
    h.key_press(Key::Delete);
    settle(&mut h);
    let (msg, n) = confirm_message(&mut h).expect("one confirmation");
    assert_eq!(n, want.len(), "{msg}");
    assert!(msg.contains(&want.len().to_string()), "{msg}");
    shot(&mut h, "tree_select_trash_confirm");
    st(&mut h).dialogs.current = None;
    st(&mut h).focus_sidebar = true;
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    let open: Vec<PathBuf> = st(&mut h)
        .tabs
        .tabs
        .iter()
        .map(|t| t.path.clone())
        .collect();
    for p in want.iter().filter(|p| p.is_file()) {
        assert!(open.contains(p), "{} open in {open:?}", p.display());
    }
    let welcome = row(&h, "Welcome.md");
    click(&mut h, welcome, Modifiers::COMMAND);
    click(&mut h, welcome, Modifiers::COMMAND);
    assert!(selected(&h, "Welcome.md"));
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(!selected(&h, "Ideas.md"), "Esc clears the marks");
    h.key_press(Key::Delete);
    settle(&mut h);
    let (msg, n) = confirm_message(&mut h).expect("confirmation");
    assert_eq!(n, 1, "{msg}");
    assert!(msg.contains("Welcome.md"), "{msg}");
    st(&mut h).dialogs.current = None;
}

#[test]
fn dragging_a_marked_row_moves_the_whole_selection_into_the_folder() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    let (ideas, reading) = (row(&h, "Ideas.md"), row(&h, "Reading.md"));
    click(&mut h, ideas, Modifiers::COMMAND);
    click(&mut h, reading, Modifiers::COMMAND);
    let to = row(&h, "Projects");
    h.event(Event::PointerMoved(reading));
    h.step();
    h.event(Event::PointerButton {
        pos: reading,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for i in 1..=10 {
        h.event(Event::PointerMoved(
            reading + (to - reading) * (i as f32 / 10.0),
        ));
        h.step();
    }
    shot(&mut h, "tree_select_drag");
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    let dir = fx.notes().join("Projects");
    wait_for(&mut h, &dir.join("Ideas.md"));
    wait_for(&mut h, &dir.join("Reading.md"));
    assert!(!fx.notes().join("Ideas.md").exists(), "moved");
    assert!(!fx.notes().join("Reading.md").exists(), "moved");
}

#[test]
fn a_closed_folder_known_to_be_empty_says_so_without_being_opened() {
    let fx = Fx::new();
    std::fs::create_dir_all(fx.notes().join("Empty")).expect("mkdir");
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    let desc = |h: &H, label: &str| {
        h.get_all_by_label(label)
            .find(|n| n.accesskit_node().role() == Role::TreeItem)
            .and_then(|n| n.accesskit_node().description())
    };
    assert_eq!(desc(&h, "Empty"), None, "never listed: nothing special");
    let at = row(&h, "Empty");
    click(&mut h, at, Modifiers::NONE);
    click(&mut h, at, Modifiers::NONE);
    let projects = row(&h, "Projects");
    click(&mut h, projects, Modifiers::NONE);
    let projects = row(&h, "Projects");
    click(&mut h, projects, Modifiers::NONE);
    assert_eq!(desc(&h, "Empty").as_deref(), Some("empty folder"));
    assert_eq!(desc(&h, "Projects"), None);
    shot(&mut h, "tree_empty_folder");
}

#[test]
fn the_tree_scrolls_past_its_last_row_to_free_space() {
    let fx = Fx::new();
    for i in 0..60 {
        std::fs::write(fx.journal().join(format!("zz_{i:02}.md")), "x").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    let first = row(&h, "Welcome.md");
    h.event(Event::PointerMoved(first));
    for _ in 0..20 {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        h.step();
    }
    settle(&mut h);
    let last = h
        .get_all_by_label("zz_59.md")
        .find(|n| n.accesskit_node().role() == Role::TreeItem)
        .expect("last row")
        .rect();
    let below = h
        .query_all_by_role(Role::TreeItem)
        .map(|n| n.rect().bottom())
        .fold(0.0_f32, f32::max);
    assert_eq!(below, last.bottom(), "the last row is the lowest");
    shot(&mut h, "tree_free_space");
    assert!(
        720.0 - last.bottom() > 3.0 * last.height(),
        "free space below the last row: {last:?}"
    );
}

#[test]
fn plain_arrows_drop_the_selection_and_moved_items_leave_it() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    let (ideas, math) = (row(&h, "Ideas.md"), row(&h, "Math.md"));
    click(&mut h, ideas, Modifiers::COMMAND);
    click(&mut h, math, Modifiers::COMMAND);
    assert!(selected(&h, "Ideas.md") && selected(&h, "Math.md"));
    h.key_press(Key::ArrowDown);
    settle(&mut h);
    assert!(!selected(&h, "Ideas.md"), "a plain arrow clears the marks");
    h.key_press(Key::Delete);
    settle(&mut h);
    let (msg, n) = confirm_message(&mut h).expect("confirmation");
    assert_eq!(n, 1, "only the focused row: {msg}");
    assert!(msg.contains("Reading.md"), "{msg}");
    st(&mut h).dialogs.current = None;

    let (ideas, math) = (row(&h, "Ideas.md"), row(&h, "Math.md"));
    click(&mut h, ideas, Modifiers::COMMAND);
    click(&mut h, math, Modifiers::COMMAND);
    let gone = fx.notes().join("Ideas.md");
    st(&mut h)
        .commands
        .push(iron_sheets::command::Command::Move {
            from: gone,
            to: fx.notes().join("Projects").join("Ideas.md"),
            links: Some(false),
            dnd: false,
            over: iron_sheets::core::sidebar::moves::Over::No,
        });
    wait_for(&mut h, &fx.notes().join("Projects").join("Ideas.md"));
    st(&mut h).focus_sidebar = true;
    let math = row(&h, "Math.md");
    click(&mut h, math, Modifiers::COMMAND);
    click(&mut h, math, Modifiers::COMMAND);
    h.key_press(Key::Delete);
    settle(&mut h);
    let (msg, _) = confirm_message(&mut h).expect("confirmation");
    assert!(
        !msg.contains("Ideas"),
        "a moved item is no longer selected: {msg}"
    );
    st(&mut h).dialogs.current = None;
}

#[test]
fn dragging_a_marked_file_inside_a_marked_folder_moves_the_folder_whole() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    st(&mut h)
        .tree
        .set_expanded(&fx.notes().join("Projects"), true);
    settle(&mut h);
    let projects = row(&h, "Projects");
    click(&mut h, projects, Modifiers::COMMAND);
    let plan = row(&h, "Plan.md");
    click(&mut h, plan, Modifiers::COMMAND);
    let to = row(&h, "2024-01-01.md");
    h.event(Event::PointerMoved(plan));
    h.step();
    h.event(Event::PointerButton {
        pos: plan,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for i in 1..=10 {
        h.event(Event::PointerMoved(plan + (to - plan) * (i as f32 / 10.0)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    let moved = fx.journal().join("Projects").join("Plan.md");
    wait_until(&mut h, "the move", |h| {
        if let Some(Dialog::Confirm { on_ok, .. }) = st(h).dialogs.current.take() {
            st(h).commands.extend(on_ok);
        }
        moved.exists()
    });
    settle(&mut h);
    assert!(
        !fx.journal().join("Plan.md").exists(),
        "not pulled out of its folder"
    );
}
