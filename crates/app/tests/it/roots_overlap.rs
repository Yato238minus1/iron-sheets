use crate::common::*;
use egui::Event;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn wait(h: &mut H, what: &str, f: impl Fn(&mut AppState) -> bool) {
    let t = Instant::now();
    loop {
        h.step();
        if f(st(h)) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timeout waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn tree_count(h: &mut H, name: &str) -> usize {
    st(h)
        .tree
        .rows()
        .iter()
        .filter(|r| !r.skeleton && r.entry.name == name)
        .count()
}

#[test]
fn a_nested_root_shows_twice_but_counts_searches_and_opens_once() {
    let fx = Fx::new();
    let projects = fx.notes().join("Projects");
    let tasks = projects.join("Tasks.md");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    wait(&mut h, "index", |s| {
        s.indexer.index().read().len() == 8 && !s.indexer.status().scanning
    });
    st(&mut h).commands.push(Command::AddRoot(projects.clone()));
    settle(&mut h);
    assert_eq!(st(&mut h).workspace.roots, [fx.notes(), projects.clone()]);
    st(&mut h).tree.set_expanded(&projects, true);
    settle(&mut h);
    wait(&mut h, "rescan", |s| {
        !s.indexer.status().scanning && s.indexer.index().read().roots().len() == 2
    });
    assert_eq!(
        tree_count(&mut h, "Projects"),
        2,
        "a root row and a folder row"
    );
    assert_eq!(tree_count(&mut h, "Tasks.md"), 2);
    assert_eq!(st(&mut h).indexer.index().read().len(), 8, "not doubled");
    assert_eq!(st(&mut h).indexer.status().notes, 8);

    for _ in 0..2 {
        st(&mut h).commands.push(Command::OpenPath {
            path: tasks.clone(),
            new_tab: true,
            line: None,
        });
        settle(&mut h);
    }
    assert_eq!(
        st(&mut h)
            .tabs
            .tabs
            .iter()
            .filter(|t| t.path == tasks)
            .count(),
        1,
        "one tab per path"
    );

    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Search));
    settle(&mut h);
    h.event(Event::Text("second".into()));
    wait(&mut h, "search", |s| s.ui.search.status_finished());
    settle(&mut h);
    assert_eq!(st(&mut h).ui.search.counts(), (1, 1), "one hit in one file");
    shot(&mut h, "roots-overlap-search");

    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Files));
    st(&mut h).commands.push(Command::PromptSubmit(
        iron_sheets::dialogs::PromptAction::Rename { path: tasks },
        "Todo.md".into(),
    ));
    settle(&mut h);
    let todo = projects.join("Todo.md");
    assert!(todo.is_file());
    assert_eq!(tree_count(&mut h, "Tasks.md"), 0);
    assert_eq!(tree_count(&mut h, "Todo.md"), 2, "both places renamed");
    assert_eq!(
        st(&mut h)
            .tabs
            .tabs
            .iter()
            .filter(|t| t.path == todo)
            .count(),
        1
    );
    wait(&mut h, "reindex", |s| {
        s.indexer.index().read().by_path(&todo).is_some()
    });
    assert_eq!(st(&mut h).indexer.index().read().len(), 8);
    shot(&mut h, "roots-overlap-tree");

    let outer = st(&mut h).workspace.roots[0].clone();
    st(&mut h).commands.push(Command::RemoveRoot(outer));
    settle(&mut h);
    wait(&mut h, "outer removed", |s| {
        !s.indexer.status().scanning && s.indexer.index().read().roots() == [projects.clone()]
    });
    assert_eq!(st(&mut h).indexer.index().read().len(), 4);
}
