use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::SidebarView;
use iron_sheets_core::config::ViewMode;

type H = Harness<'static, Slot>;

fn show_tags(h: &mut H) {
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetSidebarView(SidebarView::Tags));
    settle(h);
}

fn wait_label(h: &mut H, label: &str) {
    wait_until(h, label, |h| h.query_by_label(label).is_some());
}

fn assert_tag_search(h: &mut H, query: &str) {
    settle(h);
    let s = &h.state_mut().app().state;
    assert_eq!(s.sidebar_view, SidebarView::Search);
    assert_eq!(s.ui.search.model.query, query);
}

#[test]
fn tags_view_lists_counts_opens_the_search_and_follows_edits() {
    let fx = Fx::new();
    let root = fx.dir.path().join("tagged");
    std::fs::create_dir_all(&root).expect("mkdir");
    let long = "project/a-very-long-nested-tag-name-that-cannot-fit-the-sidebar-at-all";
    let a = root.join("A.md");
    std::fs::write(&a, format!("# A\n\n#alpha #beta #{long}\n")).expect("write");
    std::fs::write(root.join("B.md"), "# B\n\n#alpha\n").expect("write");
    let mut h = harness(fx.opts(vec![root]));
    show_tags(&mut h);
    wait_label(&mut h, "#alpha (2)");
    wait_label(&mut h, "#beta (1)");
    wait_label(&mut h, &format!("#{long} (1)"));
    shot(&mut h, "tags_view");

    h.key_press(Key::Enter);
    assert_tag_search(&mut h, "#alpha");

    show_tags(&mut h);
    h.key_press(Key::ArrowDown);
    h.step();
    h.key_press(Key::Enter);
    assert_tag_search(&mut h, "#beta");

    show_tags(&mut h);
    h.get_by_label("#beta (1)").click();
    assert_tag_search(&mut h, "#beta");

    let s = &mut h.state_mut().app().state;
    s.commands.push(Command::OpenPath {
        path: a,
        new_tab: true,
        line: None,
    });
    s.commands.push(Command::SetViewMode(ViewMode::Source));
    show_tags(&mut h);
    h.get_by_label("Note editor").click();
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("\n#gamma\n".into()));
    wait_label(&mut h, "#gamma (1)");
}

#[test]
fn tags_view_without_tags_says_so() {
    let fx = Fx::new();
    let root = fx.dir.path().join("plain");
    std::fs::create_dir_all(&root).expect("mkdir");
    std::fs::write(root.join("A.md"), "# A\n\nNothing here.\n").expect("write");
    let mut h = harness(fx.opts(vec![root]));
    show_tags(&mut h);
    wait_label(&mut h, "No tags in this workspace yet.");
}
