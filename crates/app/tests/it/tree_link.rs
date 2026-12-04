use crate::common::*;
use egui_kittest::Harness;
use iron_sheets::state::{AppState, SidebarView};
use iron_sheets_app_core::command::Command;
use iron_sheets_core::config::{AppConfig, ViewMode};
use std::path::Path;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn ready(fx: &Fx, f: impl FnOnce(&mut AppConfig)) -> H {
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.theme = iron_sheets_core::config::ThemePref::Dark;
    o.config.default_view = ViewMode::Source;
    f(&mut o.config);
    let mut h = harness(o);
    let t = Instant::now();
    while st(&mut h).indexer.index().read().len() < 8 {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(10), "index timeout");
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut h);
    h
}

fn header_has(h: &H, name: &str) -> bool {
    use egui_kittest::kittest::Queryable;
    h.query_all_by_label(name)
        .any(|b| b.rect().top() < 70.0 && b.rect().left() < 300.0)
}

#[test]
fn files_view_can_be_hidden_and_the_app_starts_on_the_first_shown_view() {
    let fx = Fx::new();
    let mut h = ready(&fx, |c| c.sidebar_views = vec!["-files".into()]);
    assert_eq!(st(&mut h).sidebar_view, SidebarView::Search);
    assert!(
        !header_has(&h, "Files"),
        "hidden Files has no header button"
    );
    assert!(header_has(&h, "Search"));
    shot(&mut h, "u2-files-hidden");
}

#[test]
fn all_views_hidden_keeps_the_tree_as_the_current_view() {
    let fx = Fx::new();
    let all: Vec<String> = SidebarView::ALL
        .iter()
        .map(|v| format!("-{}", v.id()))
        .collect();
    let mut h = ready(&fx, |c| c.sidebar_views = all);
    assert_eq!(
        st(&mut h).sidebar_view,
        SidebarView::Files,
        "all hidden: the tree stays as the current view"
    );
    shot(&mut h, "u2-all-hidden");
}

fn caret(h: &mut H, at: usize) {
    if let Some(t) = st(h).tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at);
    }
    settle(h);
    settle(h);
}

fn link_row(h: &mut H) -> Option<std::path::PathBuf> {
    st(h).ui.files.link_row().map(Path::to_path_buf)
}

#[test]
fn link_under_the_caret_is_outlined_in_the_tree() {
    let fx = Fx::new();
    let mut h = ready(&fx, |c| c.tree_highlight_link = true);
    let welcome = fx.notes().join("Welcome.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: welcome.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    let text = st(&mut h).docs.get(&welcome).expect("doc").text.clone();
    let plan = text.find("Projects/Plan").expect("plan link") + 3;
    let ideas = text.find("[[Ideas").expect("ideas link") + 4;
    let projects = fx.notes().join("Projects");
    assert!(!st(&mut h).tree.is_expanded(&projects));

    caret(&mut h, plan);
    assert_eq!(
        link_row(&mut h),
        Some(projects.clone()),
        "collapsed: folder"
    );
    assert!(
        !st(&mut h).tree.is_expanded(&projects),
        "the highlight does not expand"
    );
    shot(&mut h, "u2-link-folder");

    caret(&mut h, ideas);
    assert_eq!(link_row(&mut h), Some(fx.notes().join("Ideas.md")));
    shot(&mut h, "u2-link-file");

    st(&mut h).tree.set_expanded(&projects, true);
    caret(&mut h, plan);
    assert_eq!(link_row(&mut h), Some(projects.join("Plan.md")));
    shot(&mut h, "u2-link-expanded");

    caret(&mut h, 2);
    assert_eq!(link_row(&mut h), None, "no link under the caret");

    caret(&mut h, plan);
    assert!(link_row(&mut h).is_some());
    st(&mut h).commands.push(Command::NewTab);
    settle(&mut h);
    assert_eq!(link_row(&mut h), None, "an empty tab has no link");
    st(&mut h).commands.push(Command::OpenPath {
        path: welcome,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    caret(&mut h, plan);
    assert!(link_row(&mut h).is_some());
    st(&mut h).config.tree_highlight_link = false;
    settle(&mut h);
    assert_eq!(link_row(&mut h), None, "off");
}
