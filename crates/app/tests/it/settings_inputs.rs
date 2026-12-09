use crate::common::*;
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_app_core::dialogs::Pick;
use iron_sheets_app_core::modules::{Module, VLINKS};
use iron_sheets_app_core::vlinks::VLinks;
use iron_sheets_core::config::ViewMode;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn until(h: &mut H, what: &str, done: impl Fn(&mut H) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
}

fn decorated(h: &mut H, path: &Path, line: &str) -> usize {
    let mut out = Vec::new();
    if let Some(m) = st(h).modules.get::<VLinks>(VLINKS) {
        m.decorate(path, line, &[], &mut out);
    }
    out.len()
}

fn vlinks_fx(folders: &[&str]) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let host = fx.journal().join("Mentions.md");
    std::fs::write(&host, "# Mentions\n\nI read the plan and my ideas.\n").expect("write");
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.module_vlinks = true;
    o.config.vlinks_folders = folders.iter().map(|s| s.to_string()).collect();
    let mut h = harness(o);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: host.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    until(&mut h, "the dictionary", |h| {
        st(h)
            .modules
            .get::<VLinks>(VLINKS)
            .is_some_and(|m| m.dict().is_some() && m.in_flight() == 0)
    });
    settle(&mut h);
    (fx, h, host)
}

const LINE: &str = "I read the plan and my ideas.";

#[test]
fn only_these_folders_with_no_matching_folder_links_nothing() {
    let (_fx, mut h, host) = vlinks_fx(&[]);
    assert_eq!(decorated(&mut h, &host, LINE), 2, "empty list links all");
    for f in [&["nomatch"][..], &["/"], &["Projects"], &["nomatch", "/"]] {
        let (_fx, mut h, host) = vlinks_fx(f);
        let want = usize::from(f == ["Projects"]);
        assert_eq!(decorated(&mut h, &host, LINE), want, "{f:?}");
    }
}

fn folders(h: &mut H) -> Vec<String> {
    st(h).config.vlinks_folders.clone()
}

fn add_entry(h: &mut H, text: &str) {
    h.get_by_role_and_label(Role::TextInput, "    Only these folders")
        .click();
    h.step();
    h.get_by_role_and_label(Role::TextInput, "    Only these folders")
        .type_text(text);
    h.step();
    h.key_press(Key::Enter);
    settle(h);
}

#[test]
fn folder_lists_are_items_with_remove_buttons_and_folder_hints() {
    let (fx, mut h, host) = vlinks_fx(&[]);
    {
        let s = st(&mut h);
        s.settings.open = true;
        s.settings.search = "Only these folders".into();
    }
    settle(&mut h);
    add_entry(&mut h, "Project");
    assert_eq!(folders(&mut h), ["Project"]);
    h.get_by_label("not in this workspace");
    shot(&mut h, "settings_inputs_did_you_mean");
    h.get_by_label("Did you mean Projects?").click();
    settle(&mut h);
    assert_eq!(folders(&mut h), ["Projects"]);
    assert!(h.query_by_label("not in this workspace").is_none());
    add_entry(&mut h, "nomatch");
    assert_eq!(folders(&mut h), ["Projects", "nomatch"]);
    shot(&mut h, "settings_inputs_list");
    h.get_by_label("Remove nomatch").click();
    settle(&mut h);
    assert_eq!(folders(&mut h), ["Projects"]);

    st(&mut h)
        .settings
        .start_browse("    Only these folders")
        .send(Pick::Folder(fx.notes().join("Projects").join("Archive")))
        .expect("send");
    settle(&mut h);
    assert_eq!(folders(&mut h), ["Projects", "Projects/Archive"]);
    assert!(st(&mut h).settings.browse.is_none());
    shot(&mut h, "settings_inputs_browsed");

    st(&mut h).config.newtab_images =
        vec![fx.dir.path().join("missing.png").display().to_string()];
    st(&mut h).settings.search = "background image".into();
    settle(&mut h);
    h.get_by_label("does not exist");
    h.get_by_label("Browse…");
    shot(&mut h, "settings_inputs_path");

    st(&mut h).settings.open = false;
    settle(&mut h);
    until(&mut h, "the scoped dictionary", |h| {
        decorated(h, &host, LINE) == 1
    });
}
