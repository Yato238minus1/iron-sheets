use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn open_note(h: &mut H, name: &str) {
    let p = st(h).workspace.roots[0].join(name);
    st(h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    settle(h);
}

fn has_tab(h: &H, title: &str) -> bool {
    h.query_all_by_label(title)
        .any(|n| n.accesskit_node().role() == egui::Role::Tab)
}

fn tab_rect(h: &H, title: &str) -> egui::Rect {
    let unsaved = format!("{title} (unsaved)");
    h.query_all_by_role(egui::Role::Tab)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == title || l == unsaved)
        })
        .map(|n| n.rect())
        .unwrap_or_else(|| panic!("tab {title}"))
}

fn core_ids(h: &mut H) -> Vec<u64> {
    st(h).tabs.tabs.iter().map(|t| t.id).collect()
}

fn click(h: &mut H, at: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

fn text_of(h: &mut H, name: &str) -> String {
    let p = st(h).workspace.roots[0].join(name);
    st(h)
        .docs
        .get(&p)
        .map(|d| d.text.clone())
        .unwrap_or_default()
}

#[test]
fn dock_follows_the_core_and_splits_into_two_leaves() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    open_note(&mut h, "Ideas.md");
    let ids = core_ids(&mut h);
    assert_eq!(ids.len(), 2, "two tabs: {ids:?}");
    assert_eq!(
        st(&mut h).ui.dock.order(),
        ids,
        "both tabs are in the dock, in the core's order"
    );
    assert!(
        has_tab(&h, "Welcome.md") && has_tab(&h, "Ideas.md"),
        "both dock tabs are drawn"
    );
    shot(&mut h, "dock_two_tabs");
    let (welcome_r, ideas_r) = (tab_rect(&h, "Welcome.md"), tab_rect(&h, "Ideas.md"));
    for (name, right_of_tabs) in [
        ("Back (Alt+Left)", false),
        ("New tab", false),
        ("Live", true),
        ("Split", true),
        ("Sync", true),
    ] {
        let r = h.get_by_label(name).rect();
        assert!(
            (r.center().y - welcome_r.center().y).abs() < 4.0,
            "{name} in the tab bar row: {r:?} vs {welcome_r:?}"
        );
        if right_of_tabs {
            assert!(r.left() > ideas_r.right(), "{name} right of the tabs");
        } else {
            assert!(r.right() <= welcome_r.left(), "{name} left of the tabs");
        }
    }
    let autosave = std::mem::replace(&mut st(&mut h).config.autosave, false);
    let ideas = st(&mut h)
        .tabs
        .active_tab()
        .map(|t| t.path.clone())
        .expect("tab");
    st(&mut h).commands.push(Command::ApplyEdit {
        path: ideas,
        range: 0..0,
        insert: "x".into(),
        select: None,
    });
    h.step();
    h.step();
    settle(&mut h);
    assert!(
        has_tab(&h, "Ideas.md (unsaved)"),
        "accessible name says unsaved"
    );
    st(&mut h).config.autosave = autosave;

    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    let welcome = ids[0];
    st(&mut h).ui.dock.split_off(welcome);
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.leaves(), 2);
    assert_eq!(
        core_ids(&mut h),
        st(&mut h).ui.dock.order(),
        "core follows the dock's order"
    );
    assert_eq!(
        st(&mut h)
            .tabs
            .active_tab()
            .map(|t| t.path.file_name().map(|n| n.to_string_lossy().into_owned())),
        Some(Some("Ideas.md".into()))
    );
    assert_eq!(
        h.query_all_by_label("New tab").count(),
        2,
        "one new-tab button per leaf"
    );
    shot(&mut h, "dock_split");

    click(&mut h, egui::pos2(900.0, 500.0));
    assert_eq!(
        st(&mut h).tabs.active_tab().map(|t| t.id),
        Some(welcome),
        "a click in the other leaf activates its tab"
    );
    assert_eq!(st(&mut h).ui.dock.leaves(), 2, "the split stays");

    let i = st(&mut h)
        .tabs
        .tabs
        .iter()
        .position(|t| t.id != welcome)
        .expect("ideas");
    st(&mut h).commands.push(Command::CloseTab(i));
    settle(&mut h);
    assert_eq!(core_ids(&mut h), vec![welcome]);
    assert_eq!(
        st(&mut h).ui.dock.order(),
        vec![welcome],
        "the dock follows the core's close"
    );
    assert_eq!(st(&mut h).ui.dock.focused(), Some(welcome));
    assert!(!has_tab(&h, "Ideas.md"));
    shot(&mut h, "dock_after_close");
}

#[test]
fn tab_menu_free_space_and_empty_page() {
    let fx = Fx::new();
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.02);
    for n in ["Welcome.md", "Ideas.md", "Reading.md"] {
        open_note(&mut h, n);
    }
    assert_eq!(core_ids(&mut h).len(), 3);
    let last = tab_rect(&h, "Reading.md");
    let free = egui::pos2(last.right() + 80.0, last.center().y);
    h.event(Event::PointerMoved(free));
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: free,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            h.step();
        }
    }
    settle(&mut h);
    assert_eq!(
        core_ids(&mut h).len(),
        4,
        "double-click on free space opens a tab"
    );
    assert!(st(&mut h).tabs.active_is_empty());
    h.get_by_label("Close Welcome.md");
    let at = tab_rect(&h, "Welcome.md").center();
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    for item in [
        "Close",
        "Close others",
        "Close tabs to the right",
        "Close all",
        "Copy path",
        "Reveal in file manager",
    ] {
        assert!(h.query_by_label(item).is_some(), "menu item {item}");
    }
    shot(&mut h, "dock_tab_menu");
    h.get_by_label("Close others").click();
    settle(&mut h);
    assert_eq!(core_ids(&mut h).len(), 1);
    assert!(has_tab(&h, "Welcome.md"));
    st(&mut h).commands.push(Command::CloseActiveTab);
    settle(&mut h);
    assert!(st(&mut h).tabs.active_is_empty());
    assert!(
        h.query_by_label("Start typing to begin an untitled note.")
            .is_some(),
        "empty page"
    );
    assert!(has_tab(&h, "New tab"));
    shot(&mut h, "dock_empty");
}

#[test]
fn typing_in_the_own_view_survives_tab_switch_and_split() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.editor_engine = "own".into();
    let mut h = harness(o);
    open_note(&mut h, "Welcome.md");
    open_note(&mut h, "Ideas.md");
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    let before = text_of(&mut h, "Ideas.md");
    click(&mut h, egui::pos2(700.0, 300.0));
    h.event(Event::Text("zq1".into()));
    settle(&mut h);
    let after = text_of(&mut h, "Ideas.md");
    assert!(
        after.contains("zq1") && after.len() == before.len() + 3,
        "typed into Ideas"
    );
    let at = tab_rect(&h, "Welcome.md").center();
    click(&mut h, at);
    let at = tab_rect(&h, "Ideas.md").center();
    click(&mut h, at);
    h.event(Event::Text("zq2".into()));
    settle(&mut h);
    assert!(
        text_of(&mut h, "Ideas.md").contains("zq2"),
        "focus came back with the tab"
    );
    let welcome = st(&mut h).tabs.tabs[0].id;
    st(&mut h).ui.dock.split_off(welcome);
    settle(&mut h);
    h.event(Event::Text("zq3".into()));
    settle(&mut h);
    assert!(
        text_of(&mut h, "Ideas.md").contains("zq3"),
        "focus survives the split"
    );
    assert!(!text_of(&mut h, "Welcome.md").contains("zq3"));
    click(&mut h, egui::pos2(950.0, 400.0));
    h.event(Event::Text("zq4".into()));
    settle(&mut h);
    assert!(
        text_of(&mut h, "Welcome.md").contains("zq4"),
        "the other leaf's note took the keyboard"
    );
    shot(&mut h, "dock_split_typing");
}

#[test]
fn a_split_comes_back_after_a_restart() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in ["Welcome.md", "Ideas.md", "Reading.md"] {
        open_note(&mut h, n);
    }
    let welcome = core_ids(&mut h)[0];
    st(&mut h).ui.dock.split_off(welcome);
    settle(&mut h);
    let names = |h: &mut H| {
        st(h)
            .tabs
            .tabs
            .iter()
            .map(|t| {
                t.path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
    };
    let before = names(&mut h);
    assert_eq!(before, ["Ideas.md", "Reading.md", "Welcome.md"]);
    h.state_mut().app().on_quit();
    drop(h);

    let mut h = harness(fx.opts(vec![fx.notes()]));
    assert_eq!(names(&mut h), before, "tab order");
    let ids = core_ids(&mut h);
    let s = st(&mut h);
    assert_eq!(s.ui.dock.leaves(), 2, "the split is back");
    let leaf_of = |id: u64| s.ui.dock.state.find_tab(&id).map(|p| p.node_path());
    assert_eq!(
        leaf_of(ids[0]),
        leaf_of(ids[1]),
        "Ideas and Reading share a leaf"
    );
    assert_ne!(leaf_of(ids[0]), leaf_of(ids[2]), "Welcome in its own leaf");
    assert!(
        has_tab(&h, "Welcome.md") && has_tab(&h, "Reading.md"),
        "both leaves draw their tab"
    );
    shot(&mut h, "dock_split_restored");
}

fn drag(h: &mut H, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=12 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 12.0)));
        h.step();
    }
    h.step();
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    settle(h);
}

fn tab_id(h: &mut H, name: &str) -> u64 {
    st(h)
        .tabs
        .tabs
        .iter()
        .find(|t| t.path.file_name().is_some_and(|n| n == name))
        .map(|t| t.id)
        .expect("tab")
}

#[test]
fn overflowing_tab_bar_has_the_open_tabs_menu_and_shows_the_active_tab() {
    let fx = Fx::new();
    let names: Vec<String> = (0..16)
        .map(|k| format!("A rather long note name {k:02}.md"))
        .collect();
    for n in &names {
        std::fs::write(fx.notes().join(n), "text\n").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, &names[0]);
    open_note(&mut h, &names[1]);
    assert!(
        h.query_by_label("Open tabs").is_none(),
        "no menu while the tabs fit"
    );
    for n in &names[2..] {
        open_note(&mut h, n);
    }
    let menu = h.get_by_label("Open tabs").rect();
    let modes = h.get_by_label("Source").rect();
    let in_view = |r: egui::Rect| r.left() >= menu.right() - 1.0 && r.right() <= modes.left() + 1.0;
    let last = tab_rect(&h, &names[15]);
    assert!(
        in_view(last),
        "the newest (active) tab is scrolled into view: {last:?}, menu {menu:?}, modes {modes:?}"
    );
    assert!(
        !in_view(tab_rect(&h, &names[0])),
        "the first tab is scrolled out"
    );
    shot(&mut h, "dock_overflow");
    let others: Vec<egui::Rect> = h.query_all_by_label(&names[0]).map(|n| n.rect()).collect();
    h.get_by_label("Open tabs").click();
    settle(&mut h);
    let entries: Vec<_> = h
        .query_all_by_label(&names[0])
        .filter(|n| !others.contains(&n.rect()))
        .collect();
    assert_eq!(entries.len(), 1, "the menu lists the first tab");
    entries[0].hover();
    shot(&mut h, "dock_overflow_menu");
    h.query_all_by_label(&names[0])
        .find(|n| !others.contains(&n.rect()))
        .expect("entry")
        .click();
    settle(&mut h);
    assert_eq!(
        st(&mut h).tabs.active_tab().map(|t| t.id),
        Some(tab_id(&mut h, &names[0])),
        "the menu activates the tab"
    );
    let first = tab_rect(&h, &names[0]);
    assert!(
        in_view(first),
        "the activated tab scrolled into view: {first:?}"
    );
    assert!(!in_view(tab_rect(&h, &names[15])));
}

#[test]
fn a_tab_dropped_on_a_leaf_body_joins_it_and_outside_the_dock_becomes_a_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in ["Welcome.md", "Ideas.md", "Reading.md"] {
        open_note(&mut h, n);
    }
    let welcome = tab_id(&mut h, "Welcome.md");
    st(&mut h).ui.dock.split_off(welcome);
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.leaves(), 2);
    let dock = &st(&mut h).ui.dock;
    let right = dock
        .state
        .find_tab(&welcome)
        .and_then(|p| dock.state.leaf(p.node_path()).ok().map(|l| l.rect))
        .expect("leaf");
    let to = egui::pos2(
        right.left() + right.width() * 0.25,
        right.center().y + right.height() * 0.2,
    );
    let from = tab_rect(&h, "Ideas.md").center();
    drag(&mut h, from, to);
    let ideas = tab_id(&mut h, "Ideas.md");
    let dock = &st(&mut h).ui.dock;
    let (pw, pi) = (
        dock.state.find_tab(&welcome).expect("w"),
        dock.state.find_tab(&ideas).expect("i"),
    );
    assert_eq!(
        pw.node_path(),
        pi.node_path(),
        "Ideas joined Welcome's leaf"
    );
    assert_eq!(dock.leaves(), 2, "no new split");
    shot(&mut h, "dock_body_drop");
    let from = tab_rect(&h, "Reading.md").center();
    drag(&mut h, from, egui::pos2(40.0, 400.0));
    let reading = tab_id(&mut h, "Reading.md");
    assert_eq!(
        st(&mut h).ui.dock.windows(),
        1,
        "a release over the sidebar makes a window"
    );
    assert!(
        !st(&mut h)
            .ui
            .dock
            .state
            .find_tab(&reading)
            .expect("r")
            .surface
            .is_main(),
        "Reading is in a window"
    );
    assert!(
        st(&mut h).tabs.tabs.iter().any(|t| t.id == reading),
        "still open in the core"
    );
    move_window_away(&mut h, "Reading.md - iron sheets");
    let from = tab_rect(&h, "Ideas.md").center();
    drag(&mut h, from, egui::pos2(-60.0, 400.0));
    assert_eq!(st(&mut h).ui.dock.windows(), 2);
    assert!(
        !st(&mut h)
            .ui
            .dock
            .state
            .find_tab(&ideas)
            .expect("i")
            .surface
            .is_main(),
        "Ideas is in a window"
    );
    move_window_away(&mut h, "Ideas.md - iron sheets");
    let from = tab_rect(&h, "Welcome.md").center();
    drag(&mut h, from, egui::pos2(-60.0, 400.0));
    assert_eq!(st(&mut h).ui.dock.windows(), 3);
    assert!(
        !st(&mut h)
            .ui
            .dock
            .state
            .find_tab(&welcome)
            .expect("w")
            .surface
            .is_main(),
        "Welcome is in a window"
    );
    let main: Vec<u64> = st(&mut h)
        .ui
        .dock
        .state
        .main_surface()
        .tabs()
        .copied()
        .collect();
    assert_eq!(main.len(), 1);
    assert!(
        st(&mut h)
            .tabs
            .tabs
            .iter()
            .any(|t| t.id == main[0] && t.is_empty()),
        "an empty tab in the main area"
    );
    shot(&mut h, "dock_drag_out_window");
}

fn move_window_away(h: &mut H, title: &str) {
    let w = h.get_by_label(title).rect();
    let at = egui::pos2(w.center().x, w.top() + 8.0);
    drag(h, at, at + egui::vec2(480.0, 520.0));
}

fn right_click(h: &mut H, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

#[test]
fn a_tab_moves_to_a_window_through_the_menu_and_back() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in ["Welcome.md", "Ideas.md", "Reading.md"] {
        open_note(&mut h, n);
    }
    let ideas = tab_id(&mut h, "Ideas.md");
    let at = tab_rect(&h, "Ideas.md").center();
    right_click(&mut h, at);
    assert!(
        h.query_by_label("Move to main window").is_none(),
        "only in a window"
    );
    h.get_by_label("Move to new window").click();
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.windows(), 1);
    assert!(
        !st(&mut h)
            .ui
            .dock
            .state
            .find_tab(&ideas)
            .expect("ideas")
            .surface
            .is_main(),
        "Ideas is in the window"
    );
    assert!(has_tab(&h, "Ideas.md"), "the window draws its tab");
    let at = tab_rect(&h, "Ideas.md").center();
    click(&mut h, at);
    assert_eq!(st(&mut h).tabs.active_tab().map(|t| t.id), Some(ideas));
    shot(&mut h, "dock_window_menu");
    let at = tab_rect(&h, "Ideas.md").center();
    right_click(&mut h, at);
    assert!(
        h.get_by_label("Move to new window")
            .accesskit_node()
            .is_disabled(),
        "disabled for a window's only tab"
    );
    h.get_by_label("Move to main window").click();
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.windows(), 0);
    assert!(
        st(&mut h)
            .ui
            .dock
            .state
            .find_tab(&ideas)
            .expect("ideas")
            .surface
            .is_main()
    );
    assert_eq!(
        st(&mut h).tabs.active_tab().map(|t| t.id),
        Some(ideas),
        "it stays active in the main area"
    );
    assert_eq!(st(&mut h).tabs.tabs.len(), 3);
    let from = tab_rect(&h, "Reading.md").center();
    let to = egui::pos2(-60.0, 400.0);
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=12 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 12.0)));
        h.step();
    }
    h.key_press(egui::Key::Escape);
    h.step();
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.windows(), 0, "Escape cancelled the drag");
    let r = tab_rect(&h, "Reading.md");
    drag(&mut h, r.center(), egui::pos2(r.center().x, r.top() - 15.0));
    assert_eq!(
        st(&mut h).ui.dock.windows(),
        0,
        "released inside the app window"
    );
}

#[test]
fn a_tab_dropped_on_the_new_window_target_becomes_a_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in ["Welcome.md", "Ideas.md", "Reading.md"] {
        open_note(&mut h, n);
    }
    let ideas = tab_id(&mut h, "Ideas.md");
    assert!(
        st(&mut h).ui.dock.window_zones().is_empty(),
        "no target without a drag"
    );
    let from = tab_rect(&h, "Ideas.md").center();
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=6 {
        h.event(Event::PointerMoved(from + egui::vec2(0.0, 12.0 * k as f32)));
        h.step();
    }
    let zone = *st(&mut h)
        .ui
        .dock
        .window_zones()
        .first()
        .expect("a target while dragging");
    for k in 1..=6 {
        h.event(Event::PointerMoved(
            from + egui::vec2(0.0, 72.0)
                + (zone.center() - from - egui::vec2(0.0, 72.0)) * (k as f32 / 6.0),
        ));
        h.step();
    }
    h.step();
    assert!(
        h.query_by_label("Release to open in a new window")
            .is_some(),
        "the hint at the pointer"
    );
    shot(&mut h, "dock_new_window_target");
    h.event(Event::PointerButton {
        pos: zone.center(),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.windows(), 1);
    assert!(
        !st(&mut h)
            .ui
            .dock
            .state
            .find_tab(&ideas)
            .expect("ideas")
            .surface
            .is_main(),
        "Ideas is in a window"
    );
    assert!(
        st(&mut h).ui.dock.window_zones().is_empty(),
        "the targets go with the drag"
    );
    assert!(
        h.query_by_label("Release to open in a new window")
            .is_none()
    );
}

#[test]
fn a_drop_on_another_leafs_target_keeps_what_that_leaf_shows() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in ["Welcome.md", "Ideas.md", "Reading.md", "Math.md"] {
        open_note(&mut h, n);
    }
    let (ideas, reading, math) = (
        tab_id(&mut h, "Ideas.md"),
        tab_id(&mut h, "Reading.md"),
        tab_id(&mut h, "Math.md"),
    );
    {
        let d = &mut st(&mut h).ui.dock;
        d.split_off(reading);
        let p = d.state.find_tab(&math).expect("math");
        let _ = d.state.remove_tab(p);
        let b = d.state.find_tab(&reading).expect("reading");
        let leaf = d.state.leaf_mut(b.node_path()).expect("leaf B");
        leaf.tabs.push(math);
    }
    let w = tab_rect(&h, "Welcome.md").center();
    click(&mut h, w);
    {
        let d = &mut st(&mut h).ui.dock;
        let b = d.state.find_tab(&reading).expect("reading");
        d.state.leaf_mut(b.node_path()).expect("leaf B").active.0 = 0;
    }
    settle(&mut h);
    let shows = |h: &mut H, tab: u64| {
        let d = &st(h).ui.dock.state;
        let p = d.find_tab(&tab).expect("tab");
        let l = d.leaf(p.node_path()).expect("leaf");
        l.tabs[l.active.0]
    };
    assert_eq!(shows(&mut h, reading), reading);
    let from = tab_rect(&h, "Ideas.md").center();
    let right = tab_rect(&h, "Reading.md").left();
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=6 {
        h.event(Event::PointerMoved(from + egui::vec2(0.0, 12.0 * k as f32)));
        h.step();
    }
    let zone = *st(&mut h)
        .ui
        .dock
        .window_zones()
        .iter()
        .find(|z| z.left() > right)
        .expect("leaf B's target");
    for k in 1..=6 {
        h.event(Event::PointerMoved(
            from + egui::vec2(0.0, 72.0)
                + (zone.center() - from - egui::vec2(0.0, 72.0)) * (k as f32 / 6.0),
        ));
        h.step();
    }
    h.step();
    h.event(Event::PointerButton {
        pos: zone.center(),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    settle(&mut h);
    assert!(
        !st(&mut h)
            .ui
            .dock
            .state
            .find_tab(&ideas)
            .expect("ideas")
            .surface
            .is_main(),
        "Ideas is in a window"
    );
    assert_eq!(
        shows(&mut h, reading),
        reading,
        "leaf B still shows Reading"
    );
}

#[test]
fn an_unfocused_pane_keeps_its_view_mode_with_the_setting() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    open_note(&mut h, "Ideas.md");
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    let welcome = core_ids(&mut h)[0];
    st(&mut h).ui.dock.split_off(welcome);
    settle(&mut h);
    let editors = |h: &H| h.query_all_by_role(egui::Role::MultilineTextInput).count();
    assert_eq!(
        editors(&h),
        1,
        "off: the unfocused Welcome shows its preview"
    );
    st(&mut h).config.unfocused_keep_mode = true;
    settle(&mut h);
    assert_eq!(editors(&h), 2, "on: it keeps its editor");
    let (ideas0, welcome0) = (text_of(&mut h, "Ideas.md"), text_of(&mut h, "Welcome.md"));
    for _ in 0..5 {
        h.step();
    }
    h.event(Event::Text("Z".into()));
    settle(&mut h);
    assert_eq!(
        text_of(&mut h, "Welcome.md"),
        welcome0,
        "the unfocused note is untouched"
    );
    assert_ne!(
        text_of(&mut h, "Ideas.md"),
        ideas0,
        "the focused note got the key"
    );
    shot(&mut h, "dock_unfocused_keeps_mode");
}

#[test]
fn split_halves_take_their_own_modes() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.split_each_half = true;
    let mut h = harness(o);
    open_note(&mut h, "Ideas.md");
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    let editors = |h: &H| h.query_all_by_role(egui::Role::MultilineTextInput).count();
    assert_eq!(editors(&h), 1, "Source | Preview");
    let p = h.get_by_label("Left half: Live").rect().center();
    click(&mut h, p);
    assert_eq!(
        st(&mut h).tabs.active_tab().map(|t| t.split_modes.0),
        Some(ViewMode::Live)
    );
    assert_eq!(
        st(&mut h).tabs.active_tab().map(|t| t.view),
        Some(ViewMode::Split),
        "the tab stays in Split"
    );
    let p = h.get_by_label("Left half: Source").rect().center();
    click(&mut h, p);
    let p = h.get_by_label("Right half: Source").rect().center();
    click(&mut h, p);
    assert_eq!(editors(&h), 2, "Source | Source: two editors");
    shot(&mut h, "split_halves");
    let ideas0 = text_of(&mut h, "Ideas.md");
    let r = h
        .query_all_by_role(egui::Role::MultilineTextInput)
        .map(|n| n.rect())
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .expect("right editor");
    click(&mut h, r.center());
    for _ in 0..5 {
        h.step();
    }
    h.event(Event::Text("Q".into()));
    settle(&mut h);
    assert_eq!(
        text_of(&mut h, "Ideas.md").matches('Q').count(),
        ideas0.matches('Q').count() + 1,
        "one Q typed, not two"
    );
}
