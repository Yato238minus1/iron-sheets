use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn still(mut o: iron_sheets::AppOptions) -> H {
    o.config.graph_animate = false;
    harness(o)
}

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn wait(h: &mut H, what: &str, done: impl Fn(&mut AppState) -> bool) {
    let t0 = Instant::now();
    while !done(st(h)) {
        assert!(t0.elapsed() < Duration::from_secs(20), "timed out: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn open_graph(h: &mut H) {
    st(h).commands.push(Command::OpenGraph);
    settle(h);
    assert!(
        st(h).ui.dock.in_main(SidebarView::Graph),
        "graph is a main dock tab"
    );
    wait(h, "graph settled", |s| {
        s.ui.graph.graph().is_some_and(|g| !g.nodes.is_empty()) && !s.ui.graph.busy()
    });
    settle(h);
}

fn names(h: &mut H) -> Vec<String> {
    let mut v: Vec<String> = st(h)
        .ui
        .graph
        .graph()
        .map(|g| g.nodes.iter().map(|n| n.label.clone()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

fn at(h: &mut H, p: &Path) -> Pos2 {
    st(h).ui.graph.screen_of(p).expect("node on screen")
}

fn click(h: &mut H, p: Pos2, modifiers: Modifiers) {
    h.event(Event::PointerMoved(p));
    h.event(Event::ModifiersChanged(modifiers));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        });
        h.step();
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

fn open_note(h: &mut H, path: PathBuf) {
    st(h).commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: false,
        line: None,
    });
    wait(h, "note open", move |s| s.docs.get(&path).is_some());
}

#[test]
fn global_graph_hover_and_click_open_notes() {
    let fx = Fx::new();
    for (name, text) in [
        ("Alpha.md", "#project\n[[Welcome]] [[Beta]]\n"),
        ("Beta.md", "#project\n[[Plan]]\n"),
        ("Gamma.md", "#idea\n[[Ideas]] [[Alpha]]\n"),
        ("Delta.md", "#idea/sub\n[[Gamma]]\n"),
    ] {
        std::fs::write(fx.notes().join(name), text).expect("write");
    }
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.graph_groups = vec!["path:journal #e15759".into()];
    let mut h = still(o);
    open_graph(&mut h);
    let n = names(&mut h);
    for want in ["Welcome", "Ideas", "Plan", "2024-01-01"] {
        assert!(n.iter().any(|x| x == want), "{want} in {n:?}");
    }
    assert!(
        n.iter().any(|x| x == "Math"),
        "orphans are shown by default"
    );
    shot(&mut h, "graph_global");
    wait_background_idle(&mut h);

    let ideas = fx.notes().join("Ideas.md");
    let p = at(&mut h, &ideas);
    h.event(Event::PointerMoved(p));
    h.step();
    h.step();
    assert_eq!(st(&mut h).ui.graph.hovered(), Some(ideas.as_path()));
    shot(&mut h, "graph_hover");

    let tabs = st(&mut h).tabs.tabs.len();
    click(&mut h, p, Modifiers::NONE);
    let want = ideas.clone();
    wait(&mut h, "click opens Ideas", move |s| {
        s.tabs.active_tab().is_some_and(|t| t.path == want)
    });
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        tabs,
        "plain click reuses the tab"
    );

    let plan = fx.notes().join("Projects/Plan.md");
    let p = at(&mut h, &plan);
    click(&mut h, p, Modifiers::COMMAND);
    let want = plan.clone();
    wait(&mut h, "ctrl+click opens Plan in a new tab", move |s| {
        s.tabs.tabs.iter().any(|t| t.path == want)
    });
    assert_eq!(st(&mut h).tabs.tabs.len(), tabs + 1);
}

#[test]
fn local_graph_shows_the_active_note_and_its_neighbours() {
    let fx = Fx::new();
    let mut h = still(fx.opts(vec![fx.notes(), fx.journal()]));
    st(&mut h).config.graph_local = true;
    open_note(&mut h, fx.notes().join("Welcome.md"));
    open_graph(&mut h);
    assert_eq!(names(&mut h), ["Ideas", "Plan", "Welcome"]);
    st(&mut h).config.graph_depth = 2;
    wait(&mut h, "depth 2", |s| {
        s.ui.graph.graph().is_some_and(|g| g.nodes.len() > 3) && !s.ui.graph.busy()
    });
    settle(&mut h);
    let n = names(&mut h);
    assert!(
        n.iter().any(|x| x == "Tasks") && n.iter().any(|x| x == "2024-01-01"),
        "{n:?}"
    );
    shot(&mut h, "graph_local");
}

#[test]
fn designed_states_and_toggles() {
    let fx = Fx::new();
    let mut h = still(fx.opts(vec![]));
    st(&mut h).commands.push(Command::OpenGraph);
    wait(&mut h, "empty state", |s| {
        s.ui.graph.graph().is_some() && !s.indexer.status().scanning
    });
    settle(&mut h);
    assert!(
        h.query_all_by_label_contains("No folders in this workspace: add one")
            .next()
            .is_some(),
        "empty workspace state"
    );
    shot(&mut h, "graph_empty_workspace");

    let fx = Fx::new();
    std::fs::write(
        fx.notes().join("Dangling.md"),
        "[[Ghost]] and [[Welcome]]\n",
    )
    .expect("write");
    let mut h = still(fx.opts(vec![fx.notes()]));
    open_graph(&mut h);
    st(&mut h).config.graph_orphans = false;
    wait(&mut h, "orphans hidden", |s| {
        s.ui.graph
            .graph()
            .is_some_and(|g| !g.nodes.iter().any(|n| n.label == "Math"))
    });
    st(&mut h).config.graph_attachments = true;
    wait(&mut h, "missing note shown", |s| {
        s.ui.graph
            .graph()
            .is_some_and(|g| g.nodes.iter().any(|n| n.label == "Ghost"))
    });
}

#[test]
fn switching_workspace_shows_the_new_workspace_not_the_old_one() {
    let fx = Fx::new();
    let mut h = still(fx.opts(vec![fx.notes()]));
    open_graph(&mut h);
    assert!(names(&mut h).iter().any(|n| n == "Welcome"));
    st(&mut h)
        .commands
        .push(Command::SwitchWorkspaceForce("Default".into()));
    settle(&mut h);
    st(&mut h).commands.push(Command::AddRoot(fx.journal()));
    settle(&mut h);
    st(&mut h).commands.push(Command::OpenGraph);
    settle(&mut h);
    wait(&mut h, "journal graph", |s| {
        s.ui.graph
            .graph()
            .is_some_and(|g| g.nodes.iter().any(|n| n.label == "2024-01-01"))
            && !s.ui.graph.busy()
    });
    let n = names(&mut h);
    assert!(
        !n.iter().any(|x| x == "Welcome"),
        "old workspace gone: {n:?}"
    );
}

#[test]
fn a_rebuild_mid_drag_pins_the_dragged_note_without_a_panic() {
    let fx = Fx::new();
    let mut h = still(fx.opts(vec![fx.notes(), fx.journal()]));
    open_note(&mut h, fx.notes().join("Welcome.md"));
    open_graph(&mut h);
    let ideas = fx.notes().join("Ideas.md");
    let p = at(&mut h, &ideas);
    h.event(Event::PointerMoved(p));
    h.step();
    h.step();
    assert_eq!(st(&mut h).ui.graph.hovered(), Some(ideas.as_path()));
    h.event(Event::PointerButton {
        pos: p,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..6 {
        h.event(Event::PointerMoved(p + egui::vec2(4.0 * k as f32, 0.0)));
        h.step();
    }
    st(&mut h).config.graph_local = true;
    wait(&mut h, "graph shrank", |s| {
        s.ui.graph.graph().is_some_and(|g| g.nodes.len() == 3)
    });
    for k in 6..12 {
        h.event(Event::PointerMoved(p + egui::vec2(4.0 * k as f32, 0.0)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: p + egui::vec2(44.0, 0.0),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    wait(&mut h, "settled", |s| !s.ui.graph.busy());
    settle(&mut h);
    let g = &st(&mut h).ui.graph;
    assert!(g.is_pinned(&ideas), "the dragged note is pinned");
    let others = g.graph().map(|gr| {
        gr.nodes
            .iter()
            .filter(|n| n.path != ideas && g.is_pinned(&n.path))
            .count()
    });
    assert_eq!(others, Some(0), "no other note pinned");
    shot(&mut h, "graph_pinned");
}

fn tab_id(h: &mut H, p: &Path) -> u64 {
    st(h)
        .tabs
        .tabs
        .iter()
        .find(|t| t.path == p)
        .map(|t| t.id)
        .expect("tab")
}

fn shown_in_focused_group(h: &mut H) -> Option<u64> {
    st(h).ui.dock.layout.focused_tab()
}

#[test]
fn a_click_in_the_docked_graph_brings_the_note_to_the_front_and_focuses_its_group() {
    let fx = Fx::new();
    let mut h = still(fx.opts(vec![fx.notes()]));
    let (welcome, reading) = (fx.notes().join("Welcome.md"), fx.notes().join("Reading.md"));
    open_note(&mut h, welcome.clone());
    st(&mut h).commands.push(Command::OpenPath {
        path: reading,
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    open_graph(&mut h);
    let w = tab_id(&mut h, &welcome);
    let gid = SidebarView::Graph.tab_id();
    st(&mut h).ui.dock.layout.place_beside(gid, w, true);
    settle(&mut h);
    st(&mut h).ui.dock.show_view(SidebarView::Graph);
    settle(&mut h);
    assert_eq!(
        st(&mut h).ui.dock.leaves(),
        1,
        "graph is a tab beside the notes"
    );
    assert_eq!(shown_in_focused_group(&mut h), Some(gid));

    let p = at(&mut h, &welcome);
    click(&mut h, p, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        shown_in_focused_group(&mut h),
        Some(w),
        "the background note tab comes to the front"
    );
    shot(&mut h, "graph_click_fronts_background_tab");

    st(&mut h).ui.dock.show_view(SidebarView::Graph);
    settle(&mut h);
    let ideas = fx.notes().join("Ideas.md");
    let p = at(&mut h, &ideas);
    click(&mut h, p, Modifiers::NONE);
    let want = ideas.clone();
    wait(&mut h, "Ideas open", move |s| {
        s.tabs.active_tab().is_some_and(|t| t.path == want)
    });
    settle(&mut h);
    let active = st(&mut h).tabs.active_tab().map(|t| t.id);
    assert_eq!(
        shown_in_focused_group(&mut h),
        active,
        "a note opened in the current tab comes to the front too"
    );
}

fn canvas(h: &H) -> egui::Rect {
    h.query_all_by_label_contains("Graph:")
        .next()
        .map(|n| n.rect())
        .expect("graph canvas")
}

fn nodes_outside(h: &mut H, r: egui::Rect) -> Vec<String> {
    let nodes: Vec<(String, PathBuf)> = st(h)
        .ui
        .graph
        .graph()
        .map(|g| {
            g.nodes
                .iter()
                .map(|n| (n.label.clone(), n.path.clone()))
                .collect()
        })
        .unwrap_or_default();
    nodes
        .into_iter()
        .filter(|(_, p)| !st(h).ui.graph.screen_of(p).is_some_and(|s| r.contains(s)))
        .map(|(l, _)| l)
        .collect()
}

#[test]
fn the_graph_moved_back_from_the_dock_to_the_sidebar_still_draws() {
    move_graph_to_sidebar(true);
}

#[test]
fn an_unzoomed_graph_moved_to_the_sidebar_fits_the_narrow_pane() {
    move_graph_to_sidebar(false);
}

fn move_graph_to_sidebar(zoom: bool) {
    let fx = Fx::new();
    let mut h = still(fx.opts(vec![fx.notes()]));
    open_note(&mut h, fx.notes().join("Welcome.md"));
    open_graph(&mut h);
    let r = canvas(&h);
    if zoom {
        h.event(Event::PointerMoved(r.center()));
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 120.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        for _ in 0..10 {
            h.step();
        }
    }
    settle(&mut h);
    let dock = canvas(&h);
    let hidden = nodes_outside(&mut h, dock);
    let tab = h
        .query_all_by_label("Graph panel")
        .find(|n| n.accesskit_node().role() == egui::Role::Tab)
        .map(|n| n.rect())
        .expect("graph tab");
    let files = h
        .query_all_by_label("Files")
        .find(|n| n.accesskit_node().role() == egui::Role::Button)
        .map(|n| n.rect())
        .expect("files icon");
    let (from, to) = (tab.center(), files.center() + egui::vec2(60.0, 250.0));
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
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    settle(&mut h);
    assert!(!st(&mut h).ui.dock.in_main(SidebarView::Graph), "moved");
    wait(&mut h, "graph settled", |s| {
        s.ui.graph.graph().is_some_and(|g| !g.nodes.is_empty()) && !s.ui.graph.busy()
    });
    settle(&mut h);
    shot(
        &mut h,
        if zoom {
            "graph_back_in_sidebar"
        } else {
            "graph_fit_in_sidebar"
        },
    );
    let side = canvas(&h);
    assert!(side.width() > 50.0 && side.height() > 50.0, "{side:?}");
    if !zoom {
        assert_eq!(nodes_outside(&mut h, side), Vec::<String>::new());
        return;
    }
    assert_eq!(
        nodes_outside(&mut h, side),
        hidden,
        "what was in view in the dock is in view in the sidebar {side:?}"
    );
}

#[test]
fn the_graph_moves_only_while_its_window_has_the_focus() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.graph_animate = true;
    let mut h = harness(o);
    st(&mut h).commands.push(Command::OpenGraph);
    wait(&mut h, "graph settled", |s| {
        s.ui.graph.graph().is_some_and(|g| !g.nodes.is_empty()) && !s.ui.graph.busy()
    });
    let note = fx.notes().join("Ideas.md");
    let moves = |h: &mut H| {
        let was = at(h, &note);
        for _ in 0..40 {
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        at(h, &note) != was
    };
    assert!(moves(&mut h), "it moves in the focused window");
    h.input_mut().focused = false;
    let t = Instant::now();
    while moves(&mut h) {
        assert!(t.elapsed() < Duration::from_secs(20), "it never rests");
    }
    assert!(!moves(&mut h), "it stays at rest");
    h.input_mut().focused = true;
    let t = Instant::now();
    while !moves(&mut h) {
        assert!(t.elapsed() < Duration::from_secs(20), "it never wakes");
    }
}
