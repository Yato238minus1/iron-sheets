use crate::common::*;
use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use std::path::Path;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn ready(fx: &Fx) -> H {
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    h
}

fn type_text(h: &mut H, text: &str) {
    h.event(Event::Text(text.into()));
    settle(h);
}

fn enter(h: &mut H) {
    h.key_press(Key::Enter);
    settle(h);
}

fn wait_open(h: &mut H, p: &Path) {
    let t0 = std::time::Instant::now();
    while st(h).active_path().as_deref() != Some(p) && t0.elapsed().as_secs() < 10 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    settle(h);
}

fn typing_goes_into(h: &mut H, p: &Path, name: &str) {
    wait_open(h, p);
    type_text(h, "zq");
    let s = st(h);
    let text = s.docs.get(p).map(|d| d.text.clone()).unwrap_or_default();
    assert!(
        text.contains("zq"),
        "{name}: typing right after creating the note reaches the editor, got {text:?}"
    );
}

fn name_and_type(h: &mut H, dir: &Path, name: &str) {
    type_text(h, name);
    enter(h);
    typing_goes_into(h, &dir.join(format!("{name}.md")), name);
}

#[test]
fn ctrl_n_then_the_name_popup_leaves_the_caret_in_the_new_note() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    settle(&mut h);
    name_and_type(&mut h, &fx.notes(), "ByKey");
    let _ = shot(&mut h, "new_note_focus_key");
}

#[test]
fn the_palette_new_note_leaves_the_caret_in_the_new_note() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    st(&mut h).commands.push(Command::CommandPalette);
    settle(&mut h);
    type_text(&mut h, "New note");
    enter(&mut h);
    name_and_type(&mut h, &fx.notes(), "ByPalette");
}

#[test]
fn the_tree_menu_new_note_leaves_the_caret_in_the_new_note() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    let pos = h.get_by_label("Welcome.md").rect().center();
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    h.get_by_label("New note here...").click();
    settle(&mut h);
    name_and_type(&mut h, &fx.notes(), "ByTree");
}

#[test]
fn the_new_tab_page_buttons_leave_the_caret_in_the_new_note() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    st(&mut h).commands.push(Command::NewTab);
    settle(&mut h);
    enter(&mut h);
    name_and_type(&mut h, &fx.notes(), "ByNewTab");

    st(&mut h).commands.push(Command::NewTab);
    settle(&mut h);
    h.get_by_label("Empty note (start typing)").click();
    settle(&mut h);
    let p = st(&mut h).active_path().expect("untitled note");
    typing_goes_into(&mut h, &p, "untitled");
}

#[cfg(feature = "calendar")]
#[test]
fn the_daily_note_leaves_the_caret_in_the_note() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    st(&mut h).commands.push(Command::OpenDaily(None));
    let t = iron_sheets_app_core::calendar::Ymd::today();
    let p = fx
        .notes()
        .join("Daily")
        .join(format!("{:04}-{:02}-{:02}.md", t.y, t.m, t.d));
    let t0 = std::time::Instant::now();
    while !p.is_file() && t0.elapsed().as_secs() < 10 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    typing_goes_into(&mut h, &p, "daily");
}

#[test]
fn renaming_the_open_note_leaves_the_caret_in_it() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    let from = fx.notes().join("Math.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: from.clone(),
        new_tab: false,
        line: None,
    });
    wait_open(&mut h, &from);
    st(&mut h).commands.push(Command::Rename { path: from });
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    type_text(&mut h, "Renamed");
    enter(&mut h);
    typing_goes_into(&mut h, &fx.notes().join("Renamed.md"), "rename");
    let _ = shot(&mut h, "rename_focus");
}

#[test]
fn saving_an_untitled_note_under_a_name_leaves_the_caret_in_it() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    st(&mut h).commands.push(Command::NewTab);
    settle(&mut h);
    h.get_by_label("Empty note (start typing)").click();
    settle(&mut h);
    type_text(&mut h, "draft ");
    let path = st(&mut h).active_path().expect("untitled note");
    st(&mut h).commands.push(Command::SaveAs {
        path,
        after: iron_sheets::dialogs::AfterSave::Nothing,
    });
    settle(&mut h);
    type_text(&mut h, "Saved");
    enter(&mut h);
    typing_goes_into(&mut h, &fx.notes().join("Saved.md"), "save as");
}

#[test]
fn a_new_note_in_a_preview_tab_takes_no_keyboard_focus() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    st(&mut h).config.default_view = iron_sheets_core::config::ViewMode::Preview;
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    settle(&mut h);
    type_text(&mut h, "InPreview");
    enter(&mut h);
    let p = fx.notes().join("InPreview.md");
    wait_open(&mut h, &p);
    assert!(
        !st(&mut h).focus_editor,
        "no focus request waits for an editor"
    );
}

#[test]
fn escape_from_the_palette_and_from_dialogs_gives_the_keyboard_back_to_the_note() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    let p = fx.notes().join("Math.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: false,
        line: None,
    });
    wait_open(&mut h, &p);
    type_text(&mut h, "a");
    for (i, open) in [
        Command::QuickOpen,
        Command::CommandPalette,
        Command::NewNote { dir: None },
        Command::Rename { path: p.clone() },
        Command::Trash {
            path: fx.notes().join("Ideas.md"),
        },
        Command::RecentMessages,
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("{open:?}");
        st(&mut h).commands.push(open);
        settle(&mut h);
        h.key_press(Key::Escape);
        settle(&mut h);
        let word = format!("typed{i}");
        type_text(&mut h, &word);
        let text = st(&mut h)
            .docs
            .get(&p)
            .map(|d| d.text.clone())
            .unwrap_or_default();
        assert!(text.contains(&word), "{name}: got {text:?}");
    }
}

#[test]
fn escape_from_a_rename_leaves_the_keyboard_on_the_tree_row() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    h.get_by_label("Ideas.md").focus();
    settle(&mut h);
    for key in [Key::F2, Key::Delete] {
        h.key_press(key);
        settle(&mut h);
        assert!(st(&mut h).dialogs.current.is_some(), "{key:?} asks");
        h.key_press(Key::Escape);
        settle(&mut h);
        assert!(st(&mut h).dialogs.current.is_none());
        assert!(h.get_by_label("Ideas.md").is_focused(), "after {key:?}");
    }
}

#[test]
fn a_note_opened_from_the_palette_gets_the_keyboard_wherever_it_was_before() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    let math = fx.notes().join("Math.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: math.clone(),
        new_tab: false,
        line: None,
    });
    wait_open(&mut h, &math);
    for (from_tree, name) in [(false, "Ideas"), (true, "Reading")] {
        if from_tree {
            h.get_by_label("Welcome.md").focus();
            settle(&mut h);
        }
        h.key_press_modifiers(Modifiers::COMMAND, Key::O);
        settle(&mut h);
        type_text(&mut h, name);
        enter(&mut h);
        typing_goes_into(&mut h, &fx.notes().join(format!("{name}.md")), name);
    }
}

#[test]
fn a_reading_view_opened_from_the_palette_gets_the_keys_and_not_the_tree_row() {
    let fx = Fx::new();
    let long = fx.notes().join("Long.md");
    std::fs::write(&long, "line\n\n".repeat(300)).expect("note");
    let mut h = ready(&fx);
    st(&mut h).config.default_view = iron_sheets_core::config::ViewMode::Preview;
    let offset = |h: &mut H| st(h).tabs.active_tab().expect("tab").preview_scroll.offset;
    for again in [false, true] {
        h.get_by_label("Ideas.md").focus();
        settle(&mut h);
        h.key_press_modifiers(Modifiers::COMMAND, Key::O);
        settle(&mut h);
        type_text(&mut h, "Long");
        enter(&mut h);
        wait_open(&mut h, &long);
        let before = offset(&mut h);
        h.key_press(Key::Space);
        settle(&mut h);
        assert_eq!(st(&mut h).active_path(), Some(long.clone()), "{again}");
        assert!(offset(&mut h) > before + 100.0, "Space scrolls, {again}");
        h.key_press(Key::Delete);
        settle(&mut h);
        assert!(st(&mut h).dialogs.current.is_none(), "Delete, {again}");
    }
    h.get_by_label("Ideas.md").focus();
    settle(&mut h);
    st(&mut h).commands.push(Command::CommandPalette);
    settle(&mut h);
    type_text(&mut h, "Toggle sidebar");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(
        h.get_by_label("Ideas.md").is_focused(),
        "nothing was opened"
    );
}

#[test]
fn an_alias_finds_its_note_in_quick_open_and_completion() {
    let fx = Fx::new();
    let aliased = fx.notes().join("Reading.md");
    std::fs::write(&aliased, "---\naliases: [Bookshelf]\n---\n").expect("note");
    let other = fx.notes().join("Math.md");
    let mut h = ready(&fx);
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    settle(&mut h);
    type_text(&mut h, "Booksh");
    let t0 = std::time::Instant::now();
    while st(&mut h).palette.rows().is_empty() && t0.elapsed().as_secs() < 10 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    settle(&mut h);
    shot(&mut h, "alias-01-quick-open");
    enter(&mut h);
    wait_open(&mut h, &aliased);
    assert_eq!(st(&mut h).active_path().as_deref(), Some(aliased.as_path()));
    st(&mut h).commands.push(Command::OpenPath {
        path: other.clone(),
        new_tab: false,
        line: None,
    });
    wait_open(&mut h, &other);
    type_text(&mut h, "[[Booksh");
    shot(&mut h, "alias-02-wiki-popup");
    enter(&mut h);
    let text = st(&mut h).docs.get(&other).expect("doc").text.clone();
    assert!(text.contains("[[Reading|Bookshelf]]"), "{text}");
}
