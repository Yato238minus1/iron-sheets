use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_app_core::sidebar::search_model::SearchRow;
use std::path::PathBuf;

type H = egui_kittest::Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn text(h: &mut H, s: &str) {
    h.event(Event::Text(s.into()));
    settle(h);
}

fn key(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

fn focused(h: &H) -> String {
    h.query_all_by(|n| n.is_focused() && n.label().is_some())
        .find_map(|n| n.accesskit_node().label())
        .unwrap_or_default()
}

fn first_start(roots: Vec<PathBuf>, fx: &Fx) -> H {
    let mut o = fx.opts(roots);
    o.workspace = None;
    harness(o)
}

#[test]
fn the_first_start_works_with_the_keyboard_alone() {
    let fx = Fx::new();
    let mut h = first_start(vec![], &fx);
    assert_eq!(focused(&h), "Add folder...");
    shot(&mut h, "first_use_start");
    key(&mut h, Modifiers::NONE, Key::Tab);
    assert_eq!(focused(&h), "Add folder by path...");
    key(&mut h, Modifiers::NONE, Key::Tab);
    key(&mut h, Modifiers::NONE, Key::Enter);
    let tab = st(&mut h).tabs.active_path().map(PathBuf::from);
    assert!(tab.is_some_and(|p| st(&mut h).tabs.is_untitled(&p)));
    text(&mut h, "my first words");
    assert_eq!(
        st(&mut h).docs.iter().next().expect("doc").text,
        "my first words"
    );
}

#[test]
fn notes_are_deleted_one_after_the_other_with_the_keyboard() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::FocusSidebar);
    settle(&mut h);
    for _ in 0..2 {
        key(&mut h, Modifiers::NONE, Key::ArrowDown);
    }
    for (name, next) in [
        ("Ideas.md", "Math.md"),
        ("Math.md", "Reading.md"),
        ("Reading.md", "Welcome.md"),
        ("Welcome.md", "Projects"),
    ] {
        assert_eq!(focused(&h), name);
        key(&mut h, Modifiers::NONE, Key::Delete);
        key(&mut h, Modifiers::NONE, Key::Enter);
        wait_background_idle(&mut h);
        settle(&mut h);
        assert!(!fx.notes().join(name).exists());
        assert_eq!(focused(&h), next);
    }
    shot(&mut h, "first_use_deleted_by_keyboard");
}

fn tree_of(fx: &Fx, files: &[&str]) -> (H, PathBuf) {
    let root = fx.dir.path().join("many");
    for f in files {
        let p = root.join(f);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(p, "text").expect("write");
    }
    let mut h = harness(fx.opts(vec![root.clone()]));
    st(&mut h).commands.push(Command::FocusSidebar);
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    (h, root)
}

fn delete_row(h: &mut H, answer: Key) {
    key(h, Modifiers::NONE, Key::Delete);
    key(h, Modifiers::NONE, answer);
    wait_background_idle(h);
    settle(h);
}

#[test]
fn after_deleting_marked_notes_the_keyboard_is_on_the_next_one() {
    for (down, extend) in [(0, Key::ArrowDown), (2, Key::ArrowUp)] {
        let fx = Fx::new();
        let names = ["A.md", "B.md", "C.md", "D.md", "E.md", "F.md"];
        let (mut h, root) = tree_of(&fx, &names);
        for _ in 0..down {
            key(&mut h, Modifiers::NONE, Key::ArrowDown);
        }
        for _ in 0..2 {
            key(&mut h, Modifiers::SHIFT, extend);
        }
        delete_row(&mut h, Key::Enter);
        let left = names.map(|n| root.join(n).exists());
        assert_eq!(left, [false, false, false, true, true, true]);
        assert_eq!(focused(&h), "D.md", "{extend:?}");
    }
}

#[test]
fn after_deleting_more_rows_than_fit_the_next_one_is_scrolled_to() {
    let fx = Fx::new();
    let names: Vec<String> = (10..99).map(|i| format!("n{i}.md")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut h, root) = tree_of(&fx, &names);
    for _ in 1..50 {
        key(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    }
    assert!(st(&mut h).ui.files.visible_rows() < 50);
    delete_row(&mut h, Key::Enter);
    assert_eq!(std::fs::read_dir(&root).expect("dir").count(), 39);
    assert_eq!(focused(&h), "n60.md");
    shot(&mut h, "first_use_deleted_long_range");
}

#[test]
fn a_click_elsewhere_during_a_delete_keeps_the_keyboard_out_of_the_tree() {
    let fx = Fx::new();
    let (mut h, root) = tree_of(&fx, &["A.md", "B.md"]);
    st(&mut h).config.confirm_trash = false;
    st(&mut h).tree.set_async_paused(true);
    h.key_press(Key::Delete);
    for _ in wait_frames() {
        h.step();
        if !root.join("A.md").exists() && !st(&mut h).has_pending_trash() {
            break;
        }
    }
    assert_eq!(focused(&h), "A.md", "the row waits for the tree");
    let blank = egui::pos2(900.0, 600.0);
    h.event(Event::PointerMoved(blank));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: blank,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    st(&mut h).tree.set_async_paused(false);
    wait_background_idle(&mut h);
    settle(&mut h);
    assert!(h.query_by_label("A.md").is_none());
    assert_eq!(focused(&h), "");
    key(&mut h, Modifiers::NONE, Key::Delete);
    assert!(root.join("B.md").exists());
}

#[test]
fn after_the_only_note_of_a_folder_the_keyboard_is_on_the_next_row() {
    let fx = Fx::new();
    let (mut h, root) = tree_of(&fx, &["Sub/Only.md", "Z.md"]);
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(focused(&h), "Only.md");
    delete_row(&mut h, Key::Enter);
    assert!(!root.join("Sub/Only.md").exists());
    assert_eq!(focused(&h), "Z.md");
}

#[test]
fn a_delete_that_did_not_happen_moves_no_keyboard_later() {
    let gone_on_disk = |h: &mut H, root: &std::path::Path| {
        std::fs::remove_file(root.join("A.md")).expect("still there");
        st(h).tree.invalidate(root);
        wait_background_idle(h);
        settle(h);
        assert!(h.query_by_label("A.md").is_none());
        assert_ne!(focused(h), "B.md");
    };
    let fx = Fx::new();
    let (mut h, root) = tree_of(&fx, &["A.md", "B.md"]);
    assert_eq!(focused(&h), "A.md");
    delete_row(&mut h, Key::Escape);
    gone_on_disk(&mut h, &root);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path, m| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).expect("chmod");
        };
        let fx = Fx::new();
        let (mut h, root) = tree_of(&fx, &["A.md", "B.md"]);
        mode(&root, 0o555);
        delete_row(&mut h, Key::Enter);
        mode(&root, 0o755);
        gone_on_disk(&mut h, &root);
    }
}

#[test]
fn every_tab_stop_has_a_name() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let first = focused(&h);
    for _ in 0..60 {
        key(&mut h, Modifiers::NONE, Key::Tab);
        let at = focused(&h);
        assert!(!at.is_empty(), "a stop that shows nothing");
        if at == first {
            return;
        }
    }
    panic!("Tab does not come round");
}

#[test]
fn a_search_typed_before_the_folder_was_added_finds_its_notes() {
    let fx = Fx::new();
    let mut h = first_start(vec![], &fx);
    key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    text(&mut h, "older");
    wait_background_idle(&mut h);
    assert!(h.query_by_label_contains("No results for").is_none());
    h.get_by_label("No folders in this workspace yet.");
    shot(&mut h, "first_use_search_without_folder");
    st(&mut h).commands.push(Command::AddRoot(fx.notes()));
    for _ in wait_frames() {
        h.step();
        if h.query_by_label("2 hits in 1 file").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    shot(&mut h, "first_use_search_after_folder");
    h.get_by_label("2 hits in 1 file");

    let second = fx.dir.path().join("second");
    std::fs::create_dir(&second).expect("mkdir");
    let slow_to_index = "alpha [[other]] #tag\n".repeat(40_000);
    for i in 0..32 {
        let text = format!("older\n{slow_to_index}");
        std::fs::write(second.join(format!("{i}.md")), text).expect("write");
    }
    let selected = |h: &mut H| {
        let m = &st(h).ui.search.model;
        let row = m.selected().and_then(|i| m.rows().get(i).copied())?;
        let SearchRow::Hit(g, hit) = row else {
            return None;
        };
        Some((m.group(g).name.clone(), hit))
    };
    let second_hit = Some(("Older.md".to_string(), 1));
    st(&mut h).commands.push(Command::AddRoot(second));
    st(&mut h).search_request = Some("older".into());
    let mut old_ones = false;
    for _ in wait_frames() {
        h.step();
        assert!(h.query_by_label("indexing workspace...").is_none());
        let scanning = st(&mut h).indexer.status().scanning;
        if scanning && !old_ones && h.query_by_label("2 hits in 1 file").is_some() {
            old_ones = true;
            st(&mut h).ui.search.model.set_selected(Some(2));
        }
        if h.query_by_label("34 hits in 33 files").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.get_by_label("34 hits in 33 files");
    assert!(old_ones, "the first folder is searched at once");
    settle(&mut h);
    assert_eq!(selected(&mut h), second_hit);
    shot(&mut h, "first_use_search_second_folder");
}

#[test]
fn a_new_note_with_a_taken_name_says_so_and_offers_the_old_one() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    key(&mut h, Modifiers::COMMAND, Key::N);
    text(&mut h, "Welcome");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(fx.notes().join("Welcome 1.md").is_file());
    let rows: Vec<String> = (st(&mut h).tree.rows().iter())
        .map(|r| r.entry.name.clone())
        .collect();
    let at = |n: &str| rows.iter().position(|r| r == n);
    assert!(at("Welcome.md") < at("Welcome 1.md"), "{rows:?}");
    h.get_by_label_contains("Welcome.md already exists, so the new note is Welcome 1.md");
    shot(&mut h, "first_use_name_taken");
    h.get_by_label("Open the existing note").click();
    settle(&mut h);
    let active = st(&mut h).tabs.active_path().map(PathBuf::from);
    assert_eq!(active, Some(fx.notes().join("Welcome.md")));

    for _ in 0..2 {
        st(&mut h).notice = None;
        key(&mut h, Modifiers::COMMAND, Key::N);
        key(&mut h, Modifiers::NONE, Key::Enter);
    }
    assert!(fx.notes().join("Untitled 1.md").is_file());
    assert!(st(&mut h).notice.is_none(), "no name was asked for");
}

#[test]
fn a_file_that_does_not_open_says_why_in_the_language_of_the_app() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Data.md"), [0u8, 159, 146, 150, 0, 1]).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.language = "de".into();
    iron_sheets_app_core::i18n::isolate_thread();
    let mut h = harness(o);
    let why = [
        ("Gone.md", "existiert nicht (mehr)"),
        ("Data.md", "keine Textdatei, nicht geöffnet"),
    ];
    for (name, why) in why {
        st(&mut h).commands.push(Command::OpenPath {
            path: fx.notes().join(name),
            new_tab: false,
            line: None,
        });
        settle(&mut h);
        wait_background_idle(&mut h);
        shot(&mut h, &format!("first_use_{name}"));
        h.get_by_label(why);
        let said = st(&mut h).status.current().map(|m| m.text.clone());
        assert!(said.is_some_and(|s| s.ends_with(why)));
    }
}

#[test]
fn everyday_words_find_their_setting() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    key(&mut h, Modifiers::COMMAND, Key::Comma);
    for (words, row) in [
        ("bigger", "Editor font size"),
        ("size font", "Editor font size"),
        ("dark theme", "Dark mode"),
        ("auto save", "Autosave"),
        ("backup", "Export settings"),
        ("word count", "Status bar: word and character count"),
        ("date format", "Daily note name"),
        ("image folder", "Attachment location"),
    ] {
        key(&mut h, Modifiers::COMMAND, Key::A);
        text(&mut h, words);
        assert!(
            h.query_all_by_label_contains(row).next().is_some(),
            "{words}: {row}"
        );
    }
    shot(&mut h, "first_use_settings_words");
    key(&mut h, Modifiers::COMMAND, Key::A);
    text(&mut h, "hotkey");
    shot(&mut h, "first_use_settings_hotkey");
    h.get_by_label("Open settings: Keyboard").click();
    settle(&mut h);
    assert!(h.get_all_by_role(Role::TextInput).count() > 0);
    assert_eq!(
        st(&mut h).settings.section,
        iron_sheets::settings::Section::Keyboard
    );
}
