use crate::common::*;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;

#[test]
fn do_not_show_again_skips_the_dialog_next_time() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let (a, b) = (fx.notes().join("Gone1.md"), fx.notes().join("Gone2.md"));
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::Trash { path: a });
    settle(&mut h);
    shot(&mut h, "trash_dialog");
    h.get_by_label("Do not show again").click();
    h.step();
    h.get_by_role_and_label(egui::Role::Button, "Move to trash")
        .click();
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert!(!st.config.confirm_trash, "choice stored in the config");
    assert!(st.dialogs.current.is_none());
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::Trash { path: b });
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert!(st.dialogs.current.is_none(), "no dialog the second time");
    assert!(
        st.status
            .current()
            .is_some_and(|m| m.text.starts_with("Cannot move to trash")),
        "the move was attempted"
    );
}

fn wait_for(
    h: &mut egui_kittest::Harness<'static, Slot>,
    what: &str,
    done: impl Fn(&iron_sheets::state::AppState) -> bool,
) {
    let t0 = std::time::Instant::now();
    while !done(&h.state_mut().app().state) {
        assert!(t0.elapsed().as_secs() < 20, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
    settle(h);
}

#[test]
fn f2_and_delete_ask_and_can_be_undone_like_a_drag() {
    use egui::{Key, Modifiers};
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut().app().state.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let note = |n: &str| fx.notes().join(n);
    let before = std::fs::read_to_string(note("Welcome.md")).expect("read");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: note("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.key_press(Key::F2);
    settle(&mut h);
    h.event(egui::Event::Text("Math".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    wait_until(&mut h, "the question", |h| {
        h.query_by_label_contains("\"Math.md\" already exists in")
            .is_some()
    });
    shot(&mut h, "f2_name_taken");
    h.get_by_label("Keep both").click();
    wait_for(&mut h, "renamed", |st| st.notice.is_some());
    assert!(note("Math (2).md").exists() && !note("Ideas.md").exists());
    shot(&mut h, "f2_undo");
    h.get_by_label("Undo").click();
    let ideas = note("Ideas.md");
    wait_for(&mut h, "undone", |st| ideas.exists() && st.notice.is_some());
    assert!(!note("Math (2).md").exists());
    let after = std::fs::read_to_string(note("Welcome.md")).expect("read");
    assert_eq!(after, before, "the links are back as well");

    let names = ["Ideas.md", "Math.md", "Reading.md"];
    for name in names {
        let row = h
            .get_all_by_label(name)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::TreeItem)
            .expect("tree row");
        row.click_modifiers(Modifiers::COMMAND);
        settle(&mut h);
    }
    h.state_mut().app().state.notice = None;
    h.key_press(Key::Delete);
    settle(&mut h);
    h.get_by_role_and_label(egui::Role::Button, "Move to trash")
        .click();
    wait_for(&mut h, "in the trash", |st| st.notice.is_some());
    assert!(names.iter().all(|n| !note(n).exists()));
    h.get_by_label("Moved 3 items to trash");
    shot(&mut h, "delete_undo");
    h.get_by_label("Undo").click();
    let paths = names.map(note);
    wait_for(&mut h, "restored", |_| paths.iter().all(|p| p.exists()));
}
