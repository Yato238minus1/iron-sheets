use crate::common::*;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::state::{AppState, SidebarView};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn ready(fx: &Fx, pane: f32, f: impl FnOnce(&mut iron_sheets_core::config::AppConfig)) -> H {
    let git = |args: &[&str]| {
        let _ = std::process::Command::new("git")
            .current_dir(fx.notes())
            .args(args)
            .output();
    };
    git(&["init", "-b", "main"]);
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.theme = iron_sheets_core::config::ThemePref::Dark;
    o.config.sidebar_width = pane;
    f(&mut o.config);
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 720.0));
    let t = Instant::now();
    while st(&mut h).indexer.index().read().len() < 8 {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(10), "index timeout");
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut h);
    settle(&mut h);
    h
}

const NAMES: &[&str] = &[
    "Files",
    "Search",
    "Outline",
    "Links",
    "Symbols",
    "Git",
    "Calendar",
    "History",
    #[cfg(feature = "plugins")]
    "Plugins",
    #[cfg(feature = "collab")]
    "Live collaboration",
    #[cfg(feature = "graph")]
    "Graph",
];

fn in_header(n: &egui_kittest::Node<'_>, pane: f32) -> bool {
    n.rect().top() > 30.0 && n.rect().top() < 62.0 && n.rect().left() < pane
}

fn header_shows_text(h: &H, pane: f32, text: &str) -> bool {
    h.query_all_by(|a| a.label().as_deref() == Some(text) || a.value().as_deref() == Some(text))
        .find(|n| n.accesskit_node().role() != egui::Role::Button && in_header(n, pane))
        .is_some()
}

fn header(h: &H) -> Vec<&'static str> {
    let mut v: Vec<_> = NAMES
        .iter()
        .filter_map(|n| {
            h.query_all_by_label(n)
                .find(|b| b.rect().top() < 70.0)
                .map(|b| (b.rect().left(), *n))
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.into_iter().map(|(_, n)| n).collect()
}

#[test]
fn header_fits_what_it_can_and_the_rest_is_in_the_more_menu() {
    let fx = Fx::new();
    for pane in [140.0, 200.0, 260.0, 400.0] {
        let mut h = ready(&fx, pane, |_| {});
        let shown = header(&h);
        let more = h.query_by_label("More views");
        eprintln!("SIDEBAR {pane}: {shown:?} more={}", more.is_some());
        assert!(
            shown.contains(&"Files"),
            "the current view has a button at {pane}"
        );
        for n in h
            .query_all_by_label("More views")
            .chain(NAMES.iter().flat_map(|n| h.query_all_by_label(n)))
            .filter(|n| n.rect().top() < 70.0)
        {
            assert!(
                n.rect().right() <= pane + 1.0,
                "{pane}: inside the pane: {:?}",
                n.rect()
            );
            assert!(
                n.rect().height() >= 18.0 && n.rect().width() >= 18.0,
                "{pane}: a usable pointer target: {:?}",
                n.rect()
            );
        }
        for n in h
            .query_all_by_role(egui::Role::Button)
            .filter(|n| in_header(n, pane))
        {
            assert!(
                n.rect().width() < 30.0,
                "{pane}: a text button in the header: {:?}",
                n.rect()
            );
        }
        for name in NAMES {
            assert!(
                !header_shows_text(&h, pane, name),
                "{pane}: {name} written as text in the header"
            );
        }
        assert_eq!(
            more.is_some(),
            shown.len() < NAMES.len(),
            "{pane}: a More button exactly when a view is left out"
        );
        let _ = shot(&mut h, &format!("compact_sidebar_header_{pane}"));
    }
    let mut h = ready(&fx, 260.0, |_| {});
    assert_eq!(
        header(&h),
        NAMES[..7],
        "the core views are usable at the default width"
    );
    assert_eq!(
        h.query_by_label("More views").is_some(),
        NAMES.len() > 7,
        "the optional views are in the More menu at the default width"
    );
    assert!(h.get_by_label("Files").rect().width() < 30.0, "icon-only");
    h.get_by_label("Files").hover();
    for _ in 0..4 {
        h.step();
    }
    assert!(
        h.query_by_label("File tree").is_some(),
        "the hint is in the tooltip"
    );
    assert_eq!(
        h.query_all_by_label("Files").count(),
        2,
        "the tooltip names the view"
    );
    let _ = shot(&mut h, "compact_sidebar_header_260_tooltip");
    h.event(egui::Event::PointerGone);
    h.step();
    h.step();
    assert!(
        h.query_by_label("File tree").is_none(),
        "the tooltip leaves with the pointer"
    );
    let h = ready(&fx, 140.0, |_| {});
    let hide = h
        .query_by_label("Hide sidebar")
        .is_some_and(|b| b.rect().top() < 70.0);
    let more = h.query_by_label("More views").is_some();
    assert!(
        header(&h).len() + usize::from(more) + usize::from(hide) >= 4
            && header(&h).len() < NAMES.len(),
        "four buttons fit the row at 140: {:?}, More {more}, Hide sidebar {hide}",
        header(&h)
    );
    let h = ready(&fx, 600.0, |_| {});
    assert_eq!(header(&h), NAMES);
    assert!(h.query_by_label("More views").is_none());
    assert!(
        h.get_by_label("Files").rect().width() < 30.0,
        "icons at every width: no label mode"
    );
}

#[test]
fn the_current_view_stays_visible_when_it_is_in_the_more_menu() {
    let fx = Fx::new();
    let mut h = ready(&fx, 140.0, |_| {});
    assert!(!header(&h).contains(&"Calendar"));
    h.get_by_label("More views").click();
    settle(&mut h);
    let _ = shot(&mut h, "sidebar_more_open");
    h.get_by_label("Calendar").hover();
    h.step();
    h.get_by_label("Calendar").click();
    settle(&mut h);
    assert_eq!(st(&mut h).sidebar_view, SidebarView::Calendar);
    assert!(
        header(&h).contains(&"Calendar"),
        "the selection is never hidden: {:?}",
        header(&h)
    );
    for _ in 0..3 {
        h.step();
        assert!(!wants_immediate_repaint(&h), "quiet once settled");
    }
}

#[test]
fn hidden_views_leave_the_header_but_stay_reachable() {
    let fx = Fx::new();
    let mut h = ready(&fx, 600.0, |c| {
        c.sidebar_views = vec!["search".into(), "-outline".into()]
    });
    let shown = header(&h);
    assert_eq!(&shown[..2], ["Search", "Files"], "the configured order");
    assert!(!shown.contains(&"Outline"), "hidden");
    assert!(
        iron_sheets::command::all_commands()
            .iter()
            .any(|c| c.id == "view.outline"),
        "still a command (palette, View menu)"
    );
    st(&mut h)
        .commands
        .push(iron_sheets::command::Command::SetSidebarView(
            SidebarView::Outline,
        ));
    settle(&mut h);
    assert!(
        header(&h).contains(&"Outline"),
        "the current view is shown even when hidden"
    );
    st(&mut h)
        .commands
        .push(iron_sheets::command::Command::SetSidebarView(
            SidebarView::Files,
        ));
    settle(&mut h);
    assert!(!header(&h).contains(&"Outline"));
}

#[test]
fn settings_reorder_and_hide_the_views() {
    let fx = Fx::new();
    let mut h = ready(&fx, 600.0, |_| {});
    st(&mut h).settings.open = true;
    st(&mut h).settings.search = "Sidebar views".into();
    settle(&mut h);
    h.get_by_label("Move Links up").click();
    settle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Outline")
        .click();
    settle(&mut h);
    let _ = shot(&mut h, "sidebar_views_settings");
    assert_eq!(
        st(&mut h).config.sidebar_views[..4],
        ["files", "search", "links", "-outline"]
    );
    assert!(!header(&h).contains(&"Outline"));
    assert_eq!(&header(&h)[..3], ["Files", "Search", "Links"]);
}
