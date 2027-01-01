use crate::common::*;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;

fn open_missing() -> (Fx, egui_kittest::Harness<'static, Slot>, std::path::PathBuf) {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let missing = fx.notes().join("Nope.md");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: missing.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    (fx, h, missing)
}

#[test]
fn failed_open_shows_panel_and_enter_retries() {
    let (_fx, mut h, missing) = open_missing();
    h.step();
    assert!(
        h.state_mut().app().state.tabs.find(&missing).is_some(),
        "tab stays"
    );
    assert!(
        !h.state_mut().app().state.is_active_tab_loading(),
        "failed is not loading"
    );
    h.get_by_label("Can't open Nope.md");
    h.get_by_label("Reveal in file manager");
    h.get_by_label("Close");
    let p = shot(&mut h, "open_failed");
    eprintln!("screenshot {}", p.display());
    std::fs::write(&missing, "# Now here\n").expect("write");
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert!(
        st.docs
            .get(&missing)
            .is_some_and(|d| d.text.contains("Now here")),
        "retry loaded the note"
    );
    assert!(
        st.tabs
            .find(&missing)
            .is_some_and(|i| st.tabs.tabs[i].load_error.is_none())
    );
}

#[test]
fn failed_open_closes_with_button_and_escape() {
    let (_fx, mut h, missing) = open_missing();
    h.step();
    h.get_by_label("Close").click();
    settle(&mut h);
    assert!(
        h.state_mut().app().state.tabs.find(&missing).is_none(),
        "Close button closes"
    );
    let (_fx, mut h, missing) = open_missing();
    h.step();
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(
        h.state_mut().app().state.tabs.find(&missing).is_none(),
        "Esc closes"
    );
}

#[test]
fn failed_open_offers_the_default_app_only_for_an_existing_file() {
    let (_fx, mut h, _) = open_missing();
    h.step();
    assert!(
        h.query_by_label("Open in default app").is_none(),
        "a missing file has nothing to open"
    );
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let bin = fx.notes().join("blob.md");
    std::fs::write(&bin, [0u8, 159, 146, 150, 0, 1, 2]).expect("write");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: bin.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    leave_clicks_queued(&mut h);
    h.get_by_label("Open in default app").click();
    h.step();
    assert!(
        h.state_mut()
            .app()
            .state
            .commands
            .iter()
            .any(|c| matches!(c, Command::OpenExternal(p) if *p == bin)),
        "Open in default app hands the file to the OS"
    );
}

fn push(h: &mut egui_kittest::Harness<'static, Slot>, cmd: Command) {
    h.state_mut().app().state.commands.push(cmd);
    settle(h);
}

#[test]
fn a_failed_open_in_the_current_tab_gets_its_own_tab_and_keeps_the_note() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let (note, missing) = (fx.notes().join("Ideas.md"), fx.notes().join("Nope.md"));
    let open = |path: &std::path::Path| Command::OpenPath {
        path: path.to_path_buf(),
        new_tab: false,
        line: Some(1),
    };
    push(&mut h, open(&note));
    push(&mut h, open(&missing));
    h.get_by_label("Can't open Nope.md");
    h.get_by_label("Retry");
    let st = &mut h.state_mut().app().state;
    assert_eq!(st.tabs.active_path(), Some(missing.as_path()));
    let i = st.tabs.find(&note).expect("the note keeps its tab");
    assert_eq!(st.tabs.tabs[i].history.last(), Some(&note));
    shot(&mut h, "open_failed_new_tab");
    std::fs::write(&missing, "# Now here\nline\n").expect("write");
    push(&mut h, open(&note));
    push(&mut h, open(&missing));
    let st = &h.state_mut().app().state;
    assert!(st.docs.get(&missing).is_some(), "opening it again retries");
}
