use super::windows::WINDOW_MIN;
use super::*;
use iron_sheets_core::config::ViewMode;

fn tabs(names: &[&str]) -> Tabs {
    let mut t = Tabs::default();
    for n in names {
        t.open(&PathBuf::from(n), true, false, ViewMode::Source);
    }
    t
}

fn docked(names: &[&str]) -> (Dock, Tabs, Vec<TabId>) {
    let (mut d, mut t) = (Dock::default(), tabs(names));
    d.follow_tabs(&mut t);
    let ids = t.tabs.iter().map(|t| t.id).collect();
    (d, t, ids)
}

#[test]
fn the_dock_follows_the_core_only_when_the_core_moves() {
    let (mut d, mut t, ids) = docked(&["a", "b", "c"]);
    assert_eq!(d.layout.focused_tab(), Some(ids[2]));
    t.active = Some(0);
    d.follow_tabs(&mut t);
    assert_eq!(d.layout.focused_tab(), Some(ids[0]));
    d.layout.show(ids[1]);
    d.follow_tabs(&mut t);
    assert_eq!(
        d.layout.focused_tab(),
        Some(ids[1]),
        "a click is not undone"
    );
    d.dock_view(SidebarView::Outline, Area::Main);
    d.follow_tabs(&mut t);
    let outline = SidebarView::Outline.tab_id();
    assert_eq!(d.layout.focused_tab(), Some(outline), "nor is a moved view");
    let opened = t.open(&PathBuf::from("n"), true, false, ViewMode::Source);
    let n = t.tabs[opened.index].id;
    d.follow_tabs(&mut t);
    assert_eq!(d.layout.focused_tab(), Some(n));
    assert_eq!(d.layout.note_order(), [ids[0], n, ids[1], ids[2]]);
}

#[test]
fn closes_go_through_the_core_highest_index_first_one_dirty_at_a_time() {
    let t = tabs(&["a", "b", "c"]);
    let (a, b, c) = (t.tabs[0].id, t.tabs[1].id, t.tabs[2].id);
    let (out, kept) = close_commands(&t, &[a, c, a], |_| false);
    assert_eq!(kept, 0);
    assert!(
        matches!(out[..], [Command::CloseTab(2), Command::CloseTab(0)]),
        "{out:?}"
    );
    let (out, kept) = close_commands(&t, &[a, b, c], |id| id != b);
    assert_eq!(kept, 1);
    assert!(
        matches!(out[..], [Command::CloseTab(2), Command::CloseTab(1)]),
        "{out:?}"
    );
}

#[test]
fn a_lone_sidebar_view_is_switched_and_a_docked_one_is_shown_where_it_is() {
    let (mut d, _, _) = docked(&["a"]);
    let (files, outline) = (SidebarView::Files, SidebarView::Outline);
    d.follow_view(files);
    assert_eq!(d.layout.tabs_in(Area::Left), [files.tab_id()]);
    d.follow_view(outline);
    assert_eq!(d.layout.tabs_in(Area::Left), [outline.tab_id()]);
    d.dock_view(files, Area::Left);
    assert_eq!(d.layout.tabs_in(Area::Left).len(), 2, "one group, two tabs");
    d.dock_view(outline, Area::Right);
    d.show_view(outline);
    assert_eq!(d.layout.area_of(outline.tab_id()), Some(Area::Right));
    d.layout.remove(files.tab_id());
    d.show_view(files);
    assert_eq!(
        d.layout.tabs_in(Area::Left),
        [files.tab_id()],
        "an empty sidebar takes a view again"
    );
}

#[test]
fn every_area_and_window_geometry_round_trips() {
    let (mut d, _, ids) = docked(&["a", "b", "x", "y"]);
    d.dock_view(SidebarView::Files, Area::Left);
    d.dock_view(SidebarView::Outline, Area::Right);
    let g = |width: f32, x: Option<f32>| AuxWindowGeom {
        width,
        height: 400.0,
        x,
        y: x,
        open: false,
    };
    for (tab, geom) in [(ids[2], g(600.0, Some(50.0))), (ids[3], g(700.0, None))] {
        d.layout.move_tabs(&[tab], Place::NewWindow, 0.5);
        let Some(Area::Window(id)) = d.layout.area_of(tab) else {
            panic!("window")
        };
        d.windows.push(Native::new(id, geom, true));
    }
    let l = d.export();
    assert_eq!(l.geoms, [g(600.0, Some(50.0)), g(700.0, None)]);
    let mut back = Dock::default();
    back.restore(&l);
    assert_eq!(back.export(), l);
    let mut old = Dock::default();
    old.restore(&DockLayout {
        geoms: vec![g(10.0, Some(1e9))],
        ..l
    });
    let sizes: Vec<_> = old.windows.iter().map(|n| (n.size, n.pos)).collect();
    let smallest = WINDOW_MIN.max(egui::vec2(10.0, 400.0));
    assert_eq!(sizes, [(smallest, None), (WINDOW_SIZE, None)]);
    assert_eq!(
        old.export().geoms[0].x,
        None,
        "an unused position is not saved"
    );
}

#[test]
fn the_light_tab_bar_sits_behind_the_active_tab() {
    let ctx = egui::Context::default();
    ctx.set_theme(egui::ThemePreference::Light);
    ctx.all_styles_mut(|st| {
        st.visuals = egui::Visuals::light();
        crate::theme::adjust_visuals(&mut st.visuals, false);
    });
    let l = look::look(&ctx.global_style(), false, false);
    assert_ne!(l.bar, l.active.fill);
    assert_eq!(l.inactive.fill, l.bar);
    assert_eq!(l.inactive.outline, egui::Color32::TRANSPARENT);
}

#[test]
fn a_drop_looks_at_the_window_used_last_first() {
    let (mut d, _, ids) = docked(&["a", "b", "x", "y"]);
    for tab in [ids[2], ids[3]] {
        d.layout.move_tabs(&[tab], Place::NewWindow, 0.5);
        let Some(Area::Window(id)) = d.layout.area_of(tab) else {
            panic!("window")
        };
        d.windows.push(Native::new(id, geom_of(WINDOW_SIZE), true));
    }
    let (old, new, main) = (d.windows[0].vid, d.windows[1].vid, ViewportId::ROOT);
    assert_eq!(d.front_to_back(), [new, old, main], "newest first at start");
    for v in [main, new, old] {
        d.track_stack(|w| w == v);
    }
    assert_eq!(d.front_to_back(), [old, new, main]);
    d.track_stack(|w| w == main);
    d.track_stack(|_| false);
    assert_eq!(d.front_to_back(), [main, old, new]);
}

#[test]
fn a_drag_ends_when_the_layout_is_replaced() {
    let (mut d, _, ids) = docked(&["a", "b"]);
    d.start_drag(&Context::default(), vec![ids[0]], "a".into());
    let empty = || DockNode::Leaf {
        tabs: Vec::new(),
        active: 0,
    };
    d.restore(&DockLayout {
        main: empty(),
        sidebar: None,
        right: None,
        windows: Vec::new(),
        geoms: Vec::new(),
        trees: Vec::new(),
    });
    assert!(!d.dragging());
}
