use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::AppState;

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

fn tab_rect(h: &H, title: &str) -> egui::Rect {
    h.query_all_by_role(egui::Role::Tab)
        .find(|n| n.accesskit_node().label().is_some_and(|l| l == title))
        .map(|n| n.rect())
        .unwrap_or_else(|| panic!("tab {title}"))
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

fn press(h: &mut H, at: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn drag_to(h: &mut H, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    press(h, from, true);
    for k in 1..=12 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 12.0)));
        h.step();
    }
    h.step();
}

fn drag(h: &mut H, from: Pos2, to: Pos2) {
    drag_to(h, from, to);
    press(h, to, false);
    settle(h);
}

fn leaf_rect(h: &mut H, id: u64) -> egui::Rect {
    let dock = &st(h).ui.dock;
    dock.state
        .find_tab(&id)
        .and_then(|p| dock.state.leaf(p.node_path()).ok().map(|l| l.rect))
        .expect("leaf")
}

fn new_tab_buttons(h: &H) -> Vec<egui::Rect> {
    let mut v: Vec<egui::Rect> = h.query_all_by_label("New tab").map(|n| n.rect()).collect();
    v.sort_by(|a, b| a.left().total_cmp(&b.left()));
    v
}

#[test]
fn a_new_pane_starts_its_tabs_at_the_left() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in ["Welcome.md", "Ideas.md", "Reading.md"] {
        open_note(&mut h, n);
    }
    let welcome = tab_id(&mut h, "Welcome.md");
    let main = leaf_rect(&mut h, welcome);
    let from = tab_rect(&h, "Reading.md").center();
    drag(
        &mut h,
        from,
        egui::pos2(main.right() - main.width() * 0.1, main.center().y),
    );
    assert_eq!(st(&mut h).ui.dock.leaves(), 2, "the drag split the area");
    shot(&mut h, "tabs_dock_new_pane");
    let plus = new_tab_buttons(&h);
    assert_eq!(plus.len(), 2, "one new-tab button per pane: {plus:?}");
    let (w, r) = (tab_rect(&h, "Welcome.md"), tab_rect(&h, "Reading.md"));
    let gap_main = w.left() - plus[0].right();
    let gap_new = r.left() - plus[1].right();
    eprintln!("gap main {gap_main} new {gap_new} plus {plus:?} w {w:?} r {r:?}");
    assert!(
        (gap_new - gap_main).abs() < 2.0,
        "the new pane's first tab sits as close to its controls as the main pane's: {gap_new} vs {gap_main}"
    );
}

#[test]
fn a_sidebar_view_pane_in_the_main_area_starts_its_tab_at_the_left() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    let welcome = tab_id(&mut h, "Welcome.md");
    let leaf = leaf_rect(&mut h, welcome);
    let from = h
        .query_all_by_label("Outline")
        .find(|n| n.accesskit_node().role() == egui::Role::Button)
        .map(|n| n.rect().center())
        .expect("outline strip icon");
    drag(
        &mut h,
        from,
        egui::pos2(leaf.right() - 20.0, leaf.center().y),
    );
    assert_eq!(st(&mut h).ui.dock.leaves(), 2);
    shot(&mut h, "tabs_dock_outline_pane");
    let outline = tab_rect(&h, "Outline panel");
    let oleaf = leaf_rect(&mut h, iron_sheets::state::SidebarView::Outline.tab_id());
    assert!(
        outline.left() - oleaf.left() < 10.0,
        "the outline tab starts at its pane's left: {outline:?} in {oleaf:?}"
    );
    let plus = new_tab_buttons(&h);
    assert_eq!(plus.len(), 1);
    let w = tab_rect(&h, "Welcome.md");
    assert!(
        (w.left() - plus[0].right()).abs() < 2.0,
        "the note pane keeps its controls left of its tabs: {w:?} {plus:?}"
    );
}

#[test]
fn an_overflowing_pane_does_not_push_the_tabs_of_another_pane() {
    let fx = Fx::new();
    let names: Vec<String> = (0..12)
        .map(|k| format!("A rather long note name {k:02}.md"))
        .collect();
    for n in &names {
        std::fs::write(fx.notes().join(n), "text\n").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    open_note(&mut h, "Ideas.md");
    let welcome = tab_id(&mut h, "Welcome.md");
    st(&mut h).ui.dock.split_off(welcome);
    settle(&mut h);
    for n in &names {
        open_note(&mut h, n);
    }
    assert_eq!(st(&mut h).ui.dock.leaves(), 2);
    assert_eq!(
        h.query_all_by_label("Open tabs").count(),
        1,
        "one pane overflows"
    );
    shot(&mut h, "tabs_dock_overflow_other_pane");
    let plus = new_tab_buttons(&h);
    let w = tab_rect(&h, "Welcome.md");
    let right_plus = plus
        .iter()
        .find(|p| p.left() > w.left() - 200.0 && p.right() <= w.left() + 1.0)
        .copied()
        .expect("plus of the welcome pane");
    assert!(
        (w.left() - right_plus.right()).abs() < 2.0,
        "the quiet pane's tab sits right after its own controls: {w:?} {right_plus:?}"
    );
}

fn wheel(h: &mut H, at: Pos2, dy: f32) {
    h.event(Event::PointerMoved(at));
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    for _ in 0..20 {
        h.step();
    }
    settle(h);
}

#[test]
fn the_wheel_scrolls_an_overflowing_tab_strip_between_its_controls() {
    let fx = Fx::new();
    let names: Vec<String> = (0..12)
        .map(|k| format!("A rather long note name {k:02}.md"))
        .collect();
    for n in &names {
        std::fs::write(fx.notes().join(n), "text\n").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in &names {
        open_note(&mut h, n);
    }
    let menu = h.get_by_label("Open tabs").rect();
    let last = tab_rect(&h, &names[11]);
    wheel(&mut h, last.center(), 4000.0);
    let first = tab_rect(&h, &names[0]);
    shot(&mut h, "tabs_dock_wheel_start");
    assert!(
        (first.left() - menu.right()).abs() < 6.0,
        "scrolled to the start, the first tab sits right after the controls: {first:?} {menu:?}"
    );
    wheel(&mut h, first.center(), -4000.0);
    let modes = h.get_by_label("Source").rect();
    let last = tab_rect(&h, &names[11]);
    assert!(
        last.right() <= modes.left() + 1.0 && last.right() > modes.left() - 12.0,
        "scrolled to the end, the last tab ends at the view controls: {last:?} {modes:?}"
    );
}

fn names_in_dock_order(h: &mut H) -> Vec<String> {
    let s = st(h);
    s.ui.dock
        .order()
        .iter()
        .filter_map(|id| s.tabs.tabs.iter().find(|t| t.id == *id))
        .filter_map(|t| t.path.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect()
}

#[test]
fn a_dragged_tab_shows_where_it_will_be_inserted() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in ["Welcome.md", "Ideas.md", "Reading.md", "Math.md"] {
        open_note(&mut h, n);
    }
    assert!(st(&mut h).ui.dock.drop_marker.is_none());
    let i = tab_rect(&h, "Ideas.md");
    let from = tab_rect(&h, "Math.md").center();
    drag_to(&mut h, from, egui::pos2(i.center().x - 10.0, i.center().y));
    let m = st(&mut h)
        .ui
        .dock
        .drop_marker
        .expect("a marker while dragging over the strip");
    shot(&mut h, "tabs_dock_insert_marker");
    assert!(
        (m.x - i.left()).abs() < 3.0,
        "the marker sits before Ideas: {m:?} {i:?}"
    );
    press(&mut h, egui::pos2(i.center().x - 10.0, i.center().y), false);
    settle(&mut h);
    assert!(
        st(&mut h).ui.dock.drop_marker.is_none(),
        "gone after the drop"
    );
    let order = names_in_dock_order(&mut h);
    assert_eq!(order, ["Welcome.md", "Math.md", "Ideas.md", "Reading.md"]);

    let (w2, r2) = (tab_rect(&h, "Welcome.md"), tab_rect(&h, "Reading.md"));
    drag_to(
        &mut h,
        w2.center(),
        egui::pos2(r2.center().x + 10.0, r2.center().y),
    );
    let m = st(&mut h).ui.dock.drop_marker.expect("marker");
    shot(&mut h, "tabs_dock_insert_marker_right");
    assert!(
        (m.x - r2.right()).abs() < 3.0,
        "moving right over Reading puts the tab after it: {m:?} {r2:?}"
    );
    press(
        &mut h,
        egui::pos2(r2.center().x + 10.0, r2.center().y),
        false,
    );
    settle(&mut h);
    let order = names_in_dock_order(&mut h);
    assert_eq!(order, ["Math.md", "Ideas.md", "Reading.md", "Welcome.md"]);
}

fn wheel_x(h: &mut H, at: Pos2, dx: f32) {
    h.event(Event::PointerMoved(at));
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(dx, 0.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    for _ in 0..20 {
        h.step();
    }
    settle(h);
}

#[cfg(feature = "pdf-view")]
fn wait_pdf(h: &mut H) {
    let t0 = std::time::Instant::now();
    while t0.elapsed() < std::time::Duration::from_secs(12) {
        h.step();
        if st(h).ui.pdf_preview.in_flight() == 0 && h.query_by_label("/ 2").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    settle(h);
}

#[cfg(feature = "pdf-view")]
#[test]
fn a_zoomed_pdf_keeps_its_sideways_scroll_across_tab_switches_and_a_restart() {
    let fx = Fx::new();
    let pages = [
        ("Wide one", (0.25, 0.55, 0.90)),
        ("Wide two", (0.85, 0.35, 0.25)),
    ];
    let guide = fx.notes().join("Wide.pdf");
    std::fs::write(&guide, crate::pdf::test_pdf_bytes(&pages, [1800.0, 900.0])).expect("pdf");
    let x_of = |h: &mut H| {
        st(h)
            .tabs
            .tabs
            .iter()
            .find(|t| t.path.ends_with("Wide.pdf"))
            .and_then(|t| t.pdf)
            .map_or(-1.0, |v| v.x)
    };
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    open_note(&mut h, "Welcome.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: guide,
        new_tab: true,
        line: None,
    });
    wait_pdf(&mut h);
    h.get_by_label("100%").click();
    wait_pdf(&mut h);
    assert_eq!(x_of(&mut h), 0.0);
    wheel_x(&mut h, egui::pos2(700.0, 400.0), -400.0);
    let x = x_of(&mut h);
    assert!(x > 100.0, "scrolled sideways: {x}");
    shot(&mut h, "tabs_dock_pdf_x_before");
    let ids: Vec<u64> = st(&mut h).tabs.tabs.iter().map(|t| t.id).collect();
    st(&mut h).commands.push(Command::ActivateTab(0));
    settle(&mut h);
    st(&mut h).commands.push(Command::ActivateTab(1));
    wait_pdf(&mut h);
    assert!(
        (x_of(&mut h) - x).abs() < 1.0,
        "kept across a tab switch: {} vs {x}",
        x_of(&mut h)
    );
    assert_eq!(ids.len(), 2);
    st(&mut h).flush_session();
    drop(h);

    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    wait_pdf(&mut h);
    for _ in 0..5 {
        h.step();
    }
    settle(&mut h);
    shot(&mut h, "tabs_dock_pdf_x_after");
    let after = x_of(&mut h);
    assert!(
        (after - x).abs() < 1.0,
        "restored after a restart: {after} vs {x}"
    );
    let vp = st(&mut h)
        .tabs
        .active_tab()
        .map(|t| t.id)
        .and_then(|id| st(&mut h).ui.pdf_preview.last_viewport(id));
    assert!(
        vp.is_some_and(|v| (v.min.x - x).abs() < 1.0),
        "the view itself is scrolled: {vp:?}"
    );
}

#[test]
fn unwrapped_editor_and_wide_preview_table_keep_their_sideways_scroll_after_a_restart() {
    let fx = Fx::new();
    let long = "word ".repeat(120);
    let cells: Vec<String> = (0..14).map(|k| format!("column number {k}")).collect();
    let table = format!(
        "| {} |\n|{}\n| {} |\n",
        cells.join(" | "),
        "---|".repeat(14),
        cells.join(" | ")
    );
    std::fs::write(
        fx.notes().join("Wide.md"),
        format!("# Wide\n\n{table}\n{long}\n"),
    )
    .expect("write");
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.editor_wrap = false;
    let mut h = harness(opts);
    open_note(&mut h, "Wide.md");
    st(&mut h).commands.push(Command::SetViewMode(
        iron_sheets_core::config::ViewMode::Split,
    ));
    settle(&mut h);
    let id = tab_id(&mut h, "Wide.md");
    let ed = leaf_rect(&mut h, id);
    wheel_x(&mut h, egui::pos2(ed.left() + 150.0, 140.0), -300.0);
    let tab = |h: &mut H| {
        st(h)
            .tabs
            .active_tab()
            .map(|t| (t.editor_scroll.clone(), t.preview_scroll.clone()))
            .expect("tab")
    };
    let (e, _) = tab(&mut h);
    assert!(e.x > 50.0, "the editor scrolled sideways: {}", e.x);
    let table_at = egui::pos2(ed.right() - 150.0, 160.0);
    wheel_x(&mut h, table_at, -250.0);
    let (e, p) = tab(&mut h);
    assert!(
        p.blocks_x.len() == 1 && p.blocks_x[0].1 > 50.0,
        "one table scrolled: {:?}",
        p.blocks_x
    );
    shot(&mut h, "tabs_dock_wide_before");
    st(&mut h).flush_session();
    drop(h);

    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.editor_wrap = false;
    let mut h = harness(opts);
    settle(&mut h);
    let (e2, p2) = tab(&mut h);
    shot(&mut h, "tabs_dock_wide_after");
    assert!(
        e2.force_x.is_none() && (e2.x - e.x).abs() < 1.0,
        "editor x restored: {} vs {}",
        e2.x,
        e.x
    );
    assert_eq!(p2.blocks_x, p.blocks_x, "the table's x is restored");
}

#[cfg(not(windows))]
#[test]
fn a_tree_item_dragged_out_of_the_window_points_to_copy_as_file() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let row = h
        .query_all_by_label("Ideas.md")
        .map(|n| n.rect())
        .find(|r| r.left() < 260.0)
        .expect("tree row");
    drag_to(&mut h, row.center(), egui::pos2(-60.0, row.center().y));
    let msg = st(&mut h).status.current().map(|m| m.text.clone());
    press(&mut h, egui::pos2(-60.0, row.center().y), false);
    settle(&mut h);
    assert!(
        msg.as_deref().is_some_and(|m| m.contains("Copy as file")),
        "the status names the alternative: {msg:?}"
    );
    assert!(!st(&mut h).ui.files.dragging(), "the drag ended");
}

#[test]
fn clicking_a_tab_in_a_scrolled_strip_keeps_the_strip_where_it_is() {
    let fx = Fx::new();
    let names: Vec<String> = (0..20)
        .map(|k| format!("A rather long note name {k:02}.md"))
        .collect();
    for n in &names {
        std::fs::write(fx.notes().join(n), "text\n").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in &names {
        open_note(&mut h, n);
    }
    let last = tab_rect(&h, &names[19]);
    wheel(&mut h, last.center(), 900.0);
    let menu = h.get_by_label("Open tabs").rect();
    let target = names
        .iter()
        .map(|n| (n, tab_rect(&h, n)))
        .find(|(_, r)| r.left() > menu.right() + 40.0)
        .map(|(n, _)| n.clone())
        .expect("a visible tab");
    let before = tab_rect(&h, &target);
    assert!(
        tab_rect(&h, &names[0]).left() < menu.right(),
        "the strip is scrolled, not at its start"
    );
    let at = before.center() - egui::vec2(15.0, 0.0);
    h.event(Event::PointerMoved(at));
    h.step();
    press(&mut h, at, true);
    press(&mut h, at, false);
    settle(&mut h);
    assert_eq!(st(&mut h).tabs.active_tab().map(|t| t.id), Some(tab_id(&mut h, &target)));
    let after = tab_rect(&h, &target);
    assert!(
        (after.left() - before.left()).abs() < 1.0,
        "the clicked tab stays where it was: {before:?} -> {after:?}"
    );
}
