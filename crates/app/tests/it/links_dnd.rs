use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::Queryable;
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::dialogs::Dialog;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

type H = egui_kittest::Harness<'static, Slot>;

fn setup() -> (Fx, H) {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let notes = fx.notes();
    let st = &mut h.state_mut().app().state;
    for d in [
        notes.clone(),
        notes.join("Projects"),
        notes.join("Projects/Archive"),
    ] {
        st.tree.set_expanded(&d, true);
    }
    settle(&mut h);
    wait_background_idle(&mut h);
    (fx, h)
}

fn center(h: &H, label: &str) -> Pos2 {
    h.get_by_label(label).rect().center()
}

fn button(h: &mut H, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn drag_to(h: &mut H, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    button(h, from, true);
    for i in 1..=8 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 8.0)));
        h.step();
    }
    h.step();
}

fn wait_for(h: &mut H, what: &str, mut done: impl FnMut(&mut H) -> bool) {
    for _ in wait_frames() {
        h.step();
        if done(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let st = &h.state_mut().app().state;
    let notice = st.notice.as_ref().map(|n| &n.text);
    let told: Vec<_> = st.status.msgs.iter().map(|m| &m.text).collect();
    let asked = match &st.dialogs.current {
        Some(Dialog::Confirm {
            message, details, ..
        }) => Some((message, details)),
        _ => None,
    };
    panic!("timed out: {what}, {notice:?}, {told:?}, {asked:?}");
}

fn read_details(h: &mut H) {
    wait_for(h, "details", |h| {
        !matches!(&h.state_mut().app().state.dialogs.current,
            Some(Dialog::Confirm { details, .. }) if details == "Reading the notes…")
    });
}

#[test]
fn drag_moves_a_note_and_updates_links_then_undo() {
    let (fx, mut h) = setup();
    let (plan, archive) = (
        fx.notes().join("Projects/Plan.md"),
        fx.notes().join("Projects/Archive"),
    );
    let (src, dst) = (center(&h, "Plan.md"), center(&h, "Archive"));
    drag_to(&mut h, src, dst);
    shot(&mut h, "links_dnd_mid_drag");
    button(&mut h, dst, false);
    settle(&mut h);
    h.get_by_label("Update links in 1 note?");
    assert!(plan.exists());
    read_details(&mut h);
    h.get_by_label("Update").click();
    wait_for(&mut h, "notice", |h| {
        h.state_mut()
            .app()
            .state
            .notice
            .as_ref()
            .is_some_and(|n| n.text.contains("Updated"))
    });
    assert!(!plan.exists() && archive.join("Plan.md").exists());
    let welcome = std::fs::read_to_string(fx.notes().join("Welcome.md")).unwrap();
    assert!(
        welcome.contains("[[Projects/Archive/Plan]]") && welcome.contains("[[Ideas]]"),
        "{welcome}"
    );
    let text = h
        .state_mut()
        .app()
        .state
        .notice
        .as_ref()
        .map(|n| n.text.clone())
        .unwrap();
    assert_eq!(text, "Moved Plan.md to Archive. Updated 1 link in 1 note");
    shot(&mut h, "links_dnd_after_drop");
    wait_for(&mut h, "index", |h| {
        let ix = h.state_mut().app().state.indexer.index();
        let g = ix.read();
        g.by_path(&fx.notes().join("Welcome.md"))
            .and_then(|id| g.get(id))
            .is_some_and(|m| m.links.iter().any(|l| l.target == "Projects/Archive/Plan"))
    });
    h.state_mut().app().state.commands.push(Command::Move {
        from: archive.join("Plan.md"),
        to: plan.clone(),
        links: Some(true),
        dnd: false,
        over: iron_sheets::core::sidebar::moves::Over::No,
    });
    wait_for(&mut h, "undo", |_| {
        std::fs::read_to_string(fx.notes().join("Welcome.md"))
            .unwrap()
            .contains("[[Projects/Plan]]")
    });
    assert!(plan.exists());
}

#[test]
fn refused_and_cancelled_drops_do_nothing() {
    let (fx, mut h) = setup();
    let plan = fx.notes().join("Projects/Plan.md");
    let (src, own) = (center(&h, "Plan.md"), center(&h, "Projects"));
    drag_to(&mut h, src, own);
    button(&mut h, own, false);
    settle(&mut h);
    assert!(plan.exists() && h.query_by_label("Update links in 1 note?").is_none());
    let (src, sub) = (center(&h, "Projects"), center(&h, "Archive"));
    drag_to(&mut h, src, sub);
    button(&mut h, sub, false);
    settle(&mut h);
    assert!(
        fx.notes().join("Projects/Archive").is_dir()
            && !fx.notes().join("Projects/Archive/Projects").exists()
    );
    let (src, dst) = (center(&h, "Plan.md"), center(&h, "Archive"));
    drag_to(&mut h, src, dst);
    h.key_press(egui::Key::Escape);
    h.step();
    button(&mut h, dst, false);
    settle(&mut h);
    assert!(plan.exists() && h.query_by_label("Update links in 1 note?").is_none());
}

#[test]
fn click_and_middle_click_on_rows_still_work() {
    let (_fx, mut h) = setup();
    let p = center(&h, "Reading.md");
    h.event(Event::PointerMoved(p));
    h.step();
    button(&mut h, p, true);
    button(&mut h, p, false);
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert_eq!(
        st.active_path()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .as_deref(),
        Some("Reading.md")
    );
    let p = center(&h, "Ideas.md");
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: PointerButton::Middle,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    assert_eq!(
        h.state_mut().app().state.tabs.tabs.len(),
        2,
        "middle click opens a new tab"
    );
}

#[test]
fn drag_that_ends_while_the_tree_is_hidden_is_forgotten() {
    let (fx, mut h) = setup();
    let plan = fx.notes().join("Projects/Plan.md");
    let (src, dst) = (center(&h, "Plan.md"), center(&h, "Archive"));
    drag_to(&mut h, src, dst);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::ToggleSidebar);
    settle(&mut h);
    button(&mut h, dst, false);
    settle(&mut h);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::ToggleSidebar);
    settle(&mut h);
    h.event(Event::PointerMoved(dst + egui::vec2(2.0, 0.0)));
    settle(&mut h);
    assert!(
        plan.exists() && !fx.notes().join("Projects/Archive/Plan.md").exists(),
        "no drop after the tree comes back"
    );
}

#[test]
fn a_small_movement_with_the_button_down_is_a_click_not_a_drag() {
    let (fx, mut h) = setup();
    let p = center(&h, "Reading.md");
    h.event(Event::PointerMoved(p));
    h.step();
    button(&mut h, p, true);
    for dx in [3.0, 6.5, 7.0] {
        h.event(Event::PointerMoved(p + egui::vec2(dx, 1.0)));
        h.step();
    }
    assert!(
        !h.state_mut().app().state.ui.files.dragging(),
        "no drag below the threshold"
    );
    button(&mut h, p + egui::vec2(7.0, 1.0), false);
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert_eq!(
        st.active_path(),
        Some(fx.notes().join("Reading.md")),
        "the note opened"
    );
}

#[test]
fn drop_on_a_file_row_inside_a_folder_moves_into_that_folder() {
    let (fx, mut h) = setup();
    let plan = fx.notes().join("Projects/Plan.md");
    let (src, row) = (center(&h, "Plan.md"), center(&h, "Older.md"));
    drag_to(&mut h, src, row);
    shot(&mut h, "links_dnd_block_highlight");
    button(&mut h, row, false);
    settle(&mut h);
    read_details(&mut h);
    h.get_by_label("Update").click();
    wait_for(&mut h, "move", |_| {
        fx.notes().join("Projects/Archive/Plan.md").exists()
    });
    assert!(!plan.exists());
}

fn active_name(h: &mut H) -> Option<String> {
    h.state_mut()
        .app()
        .state
        .active_path()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
}

#[cfg(unix)]
#[test]
fn quitting_during_a_link_update_asks_and_goes_on_by_itself() {
    let (fx, mut h) = setup();
    let (reading, slow) = (fx.notes().join("Reading.md"), fx.notes().join("slow.md"));
    let st = &mut h.state_mut().app().state;
    st.watcher = None;
    std::fs::write(&slow, "[[Reading]]").expect("write");
    st.indexer.file_changed(slow.clone());
    assert!(st.indexer.wait_idle(Duration::from_secs(10)));
    std::fs::remove_file(&slow).expect("remove");
    let fifo = std::process::Command::new("mkfifo").arg(&slow).status();
    assert!(fifo.expect("mkfifo").success());
    st.commands.push(Command::Move {
        from: reading,
        to: fx.notes().join("Later.md"),
        links: Some(true),
        dnd: false,
        over: iron_sheets_app_core::sidebar::moves::Over::No,
    });
    st.commands.push(Command::Quit);
    wait_for(&mut h, "the question", |h| {
        h.query_by_label("Quit anyway").is_some()
    });
    settle(&mut h);
    shot(&mut h, "quit_during_link_update");
    assert!(!h.state_mut().app().state.quit_ok);
    std::fs::write(&slow, "").expect("the update ends");
    wait_for(&mut h, "the quit", |h| h.state_mut().app().state.quit_ok);
}

#[test]
fn a_release_away_from_the_pressed_row_is_not_a_click() {
    let (fx, mut h) = setup();
    let label = h.state_mut().app().state.workspace.root_label(0);
    let root = center(&h, &label);
    drag_to(&mut h, root, root + egui::vec2(0.0, 100.0));
    button(&mut h, root + egui::vec2(0.0, 100.0), false);
    settle(&mut h);
    assert!(
        h.state_mut().app().state.tree.is_expanded(&fx.notes()),
        "the root stayed open"
    );
    let (a, b) = (center(&h, "Reading.md"), center(&h, "Ideas.md"));
    h.event(Event::PointerMoved(a));
    h.step();
    button(&mut h, a, true);
    h.event(Event::PointerMoved(b));
    h.step();
    button(&mut h, b, false);
    settle(&mut h);
    assert_eq!(active_name(&mut h), None, "nothing opened");
    let (src, own) = (center(&h, "Plan.md"), center(&h, "Projects"));
    drag_to(&mut h, src, own);
    button(&mut h, own, false);
    settle(&mut h);
    assert_eq!(active_name(&mut h), None, "a refused drop opens nothing");
}

#[test]
fn the_empty_space_below_the_rows_is_no_drop_target() {
    let (fx, mut h) = setup();
    let src = center(&h, "Plan.md");
    let below = egui::pos2(src.x, 600.0);
    drag_to(&mut h, src, below);
    button(&mut h, below, false);
    settle(&mut h);
    assert!(
        fx.notes().join("Projects/Plan.md").exists()
            && h.query_by_label("Update links in 1 note?").is_none()
    );
}

#[test]
fn dragging_a_note_over_the_editor_shows_the_link_as_ghost_text_and_drop_inserts_it() {
    for view in [ViewMode::Source, ViewMode::Live] {
        let (fx, mut h) = setup();
        h.ctx
            .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        let welcome = fx.notes().join("Welcome.md");
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: welcome.clone(),
            new_tab: false,
            line: None,
        });
        st.commands.push(Command::SetViewMode(view));
        settle(&mut h);
        let at = "# Welcome\n\nStart".len();
        let tab = h.state_mut().app().state.tabs.active_tab().expect("tab").id;
        let target = h
            .state_mut()
            .app()
            .state
            .ui
            .editor
            .caret_rect(tab, at)
            .expect("caret")
            .center();
        let src = center(&h, "Reading.md");
        drag_to(&mut h, src, target);
        for _ in 0..3 {
            h.event(Event::PointerMoved(target));
            h.step();
        }
        let ghost = h
            .state_mut()
            .app()
            .state
            .ui
            .editor
            .drop_ghost()
            .map(|(t, a, s)| (t, a, s.to_string()));
        assert_eq!(
            ghost,
            Some((tab, at, "[[Reading]]".to_string())),
            "{view:?}"
        );
        assert!(
            !h.state_mut().app().state.ui.files.drag_name_tag(),
            "over the text only the ghost shows, no name tag"
        );
        for (i, p) in [src, src, target, target, target].into_iter().enumerate() {
            h.event(Event::PointerMoved(p));
            h.step();
            if i == 1 {
                assert!(
                    h.state_mut().app().state.ui.files.drag_name_tag(),
                    "over the tree the name tag shows"
                );
            }
        }
        shot(&mut h, &format!("links_dnd_ghost_{view:?}"));
        let ghost_at = |h: &mut H| {
            h.state_mut()
                .app()
                .state
                .ui
                .editor
                .drop_ghost()
                .map(|g| g.1)
        };
        let caret_x = |h: &mut H, b: usize| {
            h.state_mut()
                .app()
                .state
                .ui
                .editor
                .caret_rect(tab, b)
                .expect("caret")
                .center()
        };
        let next = caret_x(&mut h, at + 1);
        h.event(Event::PointerMoved(next));
        h.step();
        assert_eq!(
            ghost_at(&mut h),
            Some(at + 1),
            "one char right: one step, the ghost is not in the way"
        );
        let back = caret_x(&mut h, at);
        h.event(Event::PointerMoved(back));
        h.step();
        assert_eq!(ghost_at(&mut h), Some(at), "one char back: one step");
        let left = caret_x(&mut h, at - 1);
        h.event(Event::PointerMoved(left));
        h.step();
        assert_eq!(ghost_at(&mut h), Some(at - 1), "one char left: one step");
        let mut seen = Vec::new();
        for _ in 0..4 {
            h.event(Event::PointerMoved(target + egui::vec2(160.0, 0.0)));
            h.step();
            seen.push(ghost_at(&mut h));
        }
        assert!(
            seen[0] != Some(at) && seen.windows(2).all(|w| w[0] == w[1]),
            "it follows the pointer and holds still: {seen:?}"
        );
        for _ in 0..3 {
            h.event(Event::PointerMoved(target));
            h.step();
        }
        assert_eq!(ghost_at(&mut h), Some(at));
        let text = |h: &mut H| {
            h.state_mut()
                .app()
                .state
                .docs
                .get(&welcome)
                .map(|d| d.text.clone())
                .unwrap_or_default()
        };
        assert!(
            !text(&mut h).contains("[[Reading]]"),
            "nothing inserted while dragging"
        );
        button(&mut h, target, false);
        settle(&mut h);
        assert_eq!(
            text(&mut h),
            "# Welcome\n\nStart[[Reading]] with [[Projects/Plan]] and [[Ideas]].\n\n- [ ] task one\n- [x] task two\n",
            "{view:?}"
        );
        assert!(h.state_mut().app().state.ui.editor.drop_ghost().is_none());
    }
}

#[test]
fn the_ghost_shows_in_either_editor_of_a_split_view() {
    let (fx, mut h) = setup();
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    let st = &mut h.state_mut().app().state;
    st.config.split_each_half = true;
    st.commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    let t = st.tabs.active_tab_mut().expect("tab");
    t.split_modes = (ViewMode::Source, ViewMode::Source);
    let tab = t.id;
    st.commands.push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    let at = "# ".len();
    for (pane, n) in [(tab, 1), (tab | 1 << 62, 2)] {
        let target = h
            .state_mut()
            .app()
            .state
            .ui
            .editor
            .caret_rect(pane, at)
            .expect("both editors are shown")
            .center();
        let src = center(&h, "Reading.md");
        drag_to(&mut h, src, target);
        for _ in 0..3 {
            h.event(Event::PointerMoved(target));
            h.step();
        }
        let ghost = h
            .state_mut()
            .app()
            .state
            .ui
            .editor
            .drop_ghost()
            .map(|g| (g.0, g.1));
        assert_eq!(ghost, Some((pane, at)), "pane {n}");
        shot(&mut h, &format!("links_dnd_ghost_split_{n}"));
        button(&mut h, target, false);
        settle(&mut h);
        let text = h
            .state_mut()
            .app()
            .state
            .docs
            .get(&fx.notes().join("Welcome.md"))
            .map(|d| d.text.clone())
            .unwrap_or_default();
        assert!(
            text.starts_with(&format!("# {}Welcome", "[[Reading]]".repeat(n))),
            "{text}"
        );
    }
}

#[test]
fn the_buttons_of_the_link_question_stay_in_place_when_its_preview_arrives() {
    let (_fx, mut h) = setup();
    let (src, dst) = (center(&h, "Plan.md"), center(&h, "Archive"));
    drag_to(&mut h, src, dst);
    button(&mut h, dst, false);
    settle(&mut h);
    read_details(&mut h);
    settle(&mut h);
    let at = |h: &H| ["Update", "Don't update", "Cancel"].map(|l| h.get_by_label(l).rect());
    let after = at(&h);
    h.state_mut()
        .app()
        .state
        .dialogs
        .set_details("Reading the notes…".into());
    settle(&mut h);
    assert_eq!(at(&h), after);
    shot(&mut h, "links_dnd_question");
    let line = "some words ".repeat(20);
    let text = format!(
        "Projects/Tasks.md\n  120: {}…\n  → [[Archive/Plan]]",
        &line[..160]
    );
    for text in [text.as_str(), ""] {
        h.state_mut().app().state.dialogs.set_details(text.into());
        settle(&mut h);
        assert_eq!(at(&h), after);
        if !text.is_empty() {
            let new = h.get_by_label_contains("→").rect();
            let below = h.get_by_label("Always use this option").rect();
            assert!(new.bottom() <= below.top(), "{new:?} {below:?}");
            shot(&mut h, "links_dnd_question_long");
        }
    }
}
