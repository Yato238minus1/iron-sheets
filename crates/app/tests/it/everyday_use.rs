use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use iron_sheets_core::config::ViewMode;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

fn wait(h: &mut H, what: &str, cond: impl Fn(&mut H) -> bool) {
    for _ in wait_frames() {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timeout: {what}");
}

fn open_as(h: &mut H, path: &Path, mode: ViewMode) {
    st(h).commands.push(Command::OpenPath {
        path: path.to_path_buf(),
        new_tab: true,
        line: None,
    });
    st(h).commands.push(Command::SetViewMode(mode));
    settle(h);
    wait_background_idle(h);
}

fn active(h: &mut H) -> PathBuf {
    st(h).tabs.active_path().expect("a tab").to_path_buf()
}

fn active_text(h: &mut H) -> String {
    let p = active(h);
    st(h).docs.get(&p).expect("doc").text.clone()
}

fn paste_picture(h: &mut H) {
    let img = egui::ColorImage::filled([120, 90], egui::Color32::from_rgb(200, 40, 40));
    h.event(Event::PasteImage(Arc::new(img)));
    settle(h);
}

#[test]
fn a_picture_pasted_into_an_untitled_note_is_there_after_saving() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let cmd = Command::StartUntitled {
        text: String::new(),
    };
    st(&mut h).commands.push(cmd.clone());
    settle(&mut h);
    text(&mut h, "Holiday");
    paste_picture(&mut h);
    shot(&mut h, "everyday_paste_untitled");
    h.get_by_label("Save as...").click();
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::Enter);
    let holiday = fx.notes().join("Holiday.md");
    wait(&mut h, "saved under the new name", |h| active(h) == holiday);
    wait(&mut h, "the picture", |h| {
        active_text(h).contains("Holiday![[Pasted image ")
    });
    shot(&mut h, "everyday_paste_saved");

    st(&mut h).commands.push(cmd);
    settle(&mut h);
    text(&mut h, "Later");
    paste_picture(&mut h);
    paste_picture(&mut h);
    h.get_by_label_contains("only the last picture");
    text(&mut h, " and more");
    h.get_by_label_contains("The note has changed");
    let from = active(&mut h);
    st(&mut h).commands.push(Command::SaveAsTo {
        from,
        to: fx.notes().join("Later.md"),
        after: iron_sheets_app_core::dialogs::AfterSave::Nothing,
    });
    settle(&mut h);
    wait_background_idle(&mut h);
    assert_eq!(active_text(&mut h), "Later and more", "typed on since then");
}

fn links(h: &mut H) -> Vec<String> {
    let hits = &st(h).ui.md_preview.hits;
    let links = hits.iter().filter_map(|(_, l)| l.strip_prefix("link:"));
    links.map(str::to_string).collect()
}

#[test]
fn links_to_files_that_do_not_exist_look_missing_until_they_do() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    let outside = fx.dir.path().join("outside.md");
    std::fs::write(&outside, "text").expect("write");
    let body = "[a](missing.md#Part) [b](Welcome.md) [c](../outside.md) [d](Projects/) \
        [e](https://example.org) [f](#here) [g](tel:123) [h](old%20name.md)\n\n\
        ![[missing.png]]\n\nword ![](gone.png) and [[Nowhere]] and ![[missing.png]]\n";
    std::fs::write(&host, body).expect("write");
    std::fs::write(fx.notes().join("old name.md"), "text").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Preview);
    let mut want = [
        "missing.md#Part (not found)",
        "Welcome.md",
        "../outside.md",
        "Projects/",
        "https://example.org",
        "#here",
        "tel:123",
        "old%20name.md",
        "missing.png (not found)",
        "gone.png (not found)",
        "Nowhere (not found)",
        "missing.png (not found)",
    ];
    wait(&mut h, "missing links", |h| links(h) == want);
    shot(&mut h, "everyday_missing_links");
    for made in ["missing.md", "Nowhere.md"] {
        let made = fx.notes().join(made);
        std::fs::write(&made, "text").expect("write");
        st(&mut h).indexer.file_changed(made);
    }
    (want[0], want[10]) = ("missing.md#Part", "Nowhere");
    wait(&mut h, "found links", |h| links(h) == want);
    let gone = fx.notes().join("Welcome.md");
    std::fs::remove_file(&gone).expect("remove");
    st(&mut h).indexer.file_changed(gone);
    want[1] = "Welcome.md (not found)";
    wait(&mut h, "a deleted note", |h| links(h) == want);
}

#[test]
fn a_link_to_a_file_the_index_does_not_know_follows_the_file() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "[a](.cfg/h.md)\n\n[b](../out.md)\n").expect("write");
    let files = [fx.notes().join(".cfg/h.md"), fx.dir.path().join("out.md")];
    std::fs::create_dir(fx.notes().join(".cfg")).expect("mkdir");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Preview);
    let gone = [".cfg/h.md (not found)", "../out.md (not found)"];
    let there = [".cfg/h.md", "../out.md"];
    wait(&mut h, "missing links", |h| links(h) == gone);
    for _ in 0..2 {
        for f in &files {
            std::fs::write(f, "text").expect("write");
            st(&mut h).ui.md_preview.file_changed(f);
        }
        wait(&mut h, "found links", |h| links(h) == there);
        for f in &files {
            std::fs::remove_file(f).expect("remove");
            st(&mut h).ui.md_preview.file_changed(f);
        }
        wait(&mut h, "missing again", |h| links(h) == gone);
    }
}

#[test]
fn the_links_in_a_table_follow_the_files_after_other_cells_were_edited() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    std::fs::write(
        &host,
        "| a | b |\n|-|-|\n| [[Nowhere]] | one |\n| [x](Welcome.md) | two |\n",
    )
    .expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Preview);
    let edit = |h: &mut H, word: &str, new: &str| {
        let at = active_text(h).find(word).expect("the cell");
        let path = active(h);
        st(h).commands.push(Command::ApplyEdit {
            path,
            range: at..at + word.len(),
            insert: new.into(),
            select: None,
        });
        settle(h);
    };
    let gone = ["Nowhere (not found)", "Welcome.md"];
    wait(&mut h, "a missing link", |h| links(h) == gone);
    edit(&mut h, "one", "first");
    assert_eq!(links(&mut h), gone);
    let made = fx.notes().join("Nowhere.md");
    std::fs::write(&made, "text").expect("write");
    st(&mut h).indexer.file_changed(made);
    wait(&mut h, "a found link", |h| {
        links(h) == ["Nowhere", "Welcome.md"]
    });
    edit(&mut h, "Welcome.md", "gone.md");
    wait(&mut h, "the edited link", |h| {
        links(h) == ["Nowhere", "gone.md (not found)"]
    });
}

fn popup(h: &mut H) -> bool {
    st(h).ui.page_popup.is_open()
}

#[test]
fn the_page_preview_opens_over_the_link_only_and_goes_with_its_tab() {
    let fx = Fx::new();
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "first line\nsee [[Welcome]]").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &host, ViewMode::Source);
    let id = st(&mut h).tabs.active_tab().expect("tab").id;
    let at = |h: &mut H, b| st(h).ui.editor.caret_rect(id, b).expect("laid out");
    let (link, end) = (at(&mut h, 18).center(), at(&mut h, 26).center());
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    for off in [egui::vec2(0.0, 300.0), egui::vec2(200.0, 0.0)] {
        h.event(Event::PointerMoved(end + off));
        settle(&mut h);
        wait_background_idle(&mut h);
        assert!(!popup(&mut h), "{off:?}");
    }
    h.event(Event::PointerMoved(link));
    wait(&mut h, "popup", popup);
    settle(&mut h);
    shot(&mut h, "everyday_page_preview");
    h.event(Event::PointerMoved(link + egui::vec2(20.0, 60.0)));
    settle(&mut h);
    assert!(popup(&mut h), "stays while the pointer is on it");
    st(&mut h).commands.push(Command::NewTab);
    settle(&mut h);
    assert!(!popup(&mut h));
}

#[test]
fn the_find_bar_says_what_is_wrong_with_a_regular_expression() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_as(&mut h, &fx.notes().join("Welcome.md"), ViewMode::Source);
    key(&mut h, Modifiers::COMMAND, Key::F);
    h.get_by_label("Regular expression").click();
    settle(&mut h);
    h.get_by_label("Find in note").click();
    settle(&mut h);
    text(&mut h, "(task");
    shot(&mut h, "everyday_bad_regex");
    h.get_by_label("unclosed group");
}

fn focused_search_row(h: &mut H) -> Option<String> {
    let m = &st(h).ui.search.model;
    let row = m.selected().and_then(|i| m.rows().get(i).copied())?;
    let iron_sheets_app_core::sidebar::search_model::SearchRow::Hit(g, _) = row else {
        return None;
    };
    let line = m.group(g).name.clone();
    let on_row = h
        .query_all_by(|n| n.is_focused() && n.role() != Role::TextInput)
        .next()
        .is_some();
    on_row.then_some(line)
}

#[test]
fn a_repeated_search_keeps_the_keyboard_on_its_result_and_shows_it() {
    let fx = Fx::new();
    let (first, second) = (fx.dir.path().join("zz"), fx.dir.path().join("more"));
    for (dir, sub) in [(&first, "z"), (&second, "a")] {
        std::fs::create_dir_all(dir.join(sub)).expect("mkdir");
        for i in 0..60 {
            std::fs::write(dir.join(sub).join(format!("{sub}{i:02}.md")), "needle").expect("write");
        }
    }
    let mut h = harness(fx.opts(vec![first]));
    wait_background_idle(&mut h);
    key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    text(&mut h, "needle");
    wait(&mut h, "results", |h| {
        h.query_by_label("60 hits in 60 files").is_some()
    });
    settle(&mut h);
    let header = st(&mut h).ui.search.model.group(0).name.clone();
    for _ in 0..2 {
        h.get_all_by_label_contains(&header)
            .next()
            .expect("header")
            .click();
        settle(&mut h);
    }
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(focused_search_row(&mut h).as_deref(), Some("z00.md"));
    st(&mut h).commands.push(Command::AddRoot(second));
    wait(&mut h, "all results", |h| {
        h.query_by_label("120 hits in 120 files").is_some()
    });
    settle(&mut h);
    shot(&mut h, "everyday_search_repeated");
    assert_eq!(focused_search_row(&mut h).as_deref(), Some("z00.md"));
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(focused_search_row(&mut h).as_deref(), Some("z01.md"));
}

#[test]
fn a_search_panel_opened_during_indexing_finds_the_new_folder_too() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    wait_background_idle(&mut h);
    let second = fx.dir.path().join("second");
    std::fs::create_dir(&second).expect("mkdir");
    let slow = "alpha [[other]] #tag\n".repeat(40_000);
    for i in 0..32 {
        std::fs::write(second.join(format!("{i}.md")), format!("older\n{slow}")).expect("write");
    }
    st(&mut h).commands.push(Command::AddRoot(second));
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Search));
    st(&mut h).search_request = Some("older".into());
    let early = std::cell::Cell::new(false);
    wait(&mut h, "both folders", |h| {
        let scanning = st(h).indexer.status().scanning;
        early.set(early.get() || scanning && h.query_by_label("2 hits in 1 file").is_some());
        h.query_by_label("34 hits in 33 files").is_some()
    });
    assert!(early.get(), "searched before the folder was indexed");
}

fn note(fx: &Fx, name: &str, text: &str) -> PathBuf {
    let p = fx.dir.path().join("vault").join(name);
    std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
    std::fs::write(&p, text).expect("write");
    p
}

#[test]
fn replace_all_from_the_palette_says_how_many() {
    let fx = Fx::new();
    let n = note(&fx, "n.md", "red red\n\nred");
    let mut h = harness(fx.opts(vec![fx.dir.path().join("vault")]));
    open_as(&mut h, &n, ViewMode::Source);
    st(&mut h).commands.push(Command::CommandPalette);
    settle(&mut h);
    text(&mut h, "replace");
    assert_eq!(st(&mut h).palette.rows()[0].name, "Find and replace");
    key(&mut h, Modifiers::NONE, Key::Enter);
    text(&mut h, "blue");
    h.get_by_label("Find in note").click();
    settle(&mut h);
    text(&mut h, "red");
    wait(&mut h, "matches", |h| h.query_by_label("1/3").is_some());
    h.get_by_label("Replace all").click();
    wait(&mut h, "count", |h| {
        h.query_by_label("3 replaced").is_some()
    });
    assert_eq!(active_text(&mut h), "blue blue\n\nblue");
    shot(&mut h, "everyday_replaced");
}

#[test]
fn both_notes_side_by_side_are_there_after_a_restart() {
    let fx = Fx::new();
    let left = note(&fx, "left.md", "text on the left");
    let right = note(&fx, "right.md", "text on the right");
    let opts = |roots| {
        let mut o = fx.opts(roots);
        o.workspace = Some("mine".into());
        o
    };
    let mut h = harness(opts(vec![fx.dir.path().join("vault")]));
    wait_background_idle(&mut h);
    open_as(&mut h, &left, ViewMode::Preview);
    open_as(&mut h, &right, ViewMode::Preview);
    let id = st(&mut h).tabs.active_tab().expect("tab").id;
    split_off(st(&mut h), id);
    settle(&mut h);
    st(&mut h).commands.push(Command::Quit);
    settle(&mut h);
    drop(h);
    let mut h = harness(opts(vec![]));
    wait(&mut h, "both notes", |h| {
        [&left, &right].map(|p| st(h).docs.get(p).is_some()) == [true; 2]
    });
    wait_background_idle(&mut h);
    settle(&mut h);
    assert!(h.query_by_label("Loading...").is_none());
    shot(&mut h, "everyday_restart_split");
}

#[test]
fn settings_lead_to_a_shortcut_and_do_not_warn_about_the_default_daily_folder() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    wait_background_idle(&mut h);
    st(&mut h).commands.push(Command::OpenSettings);
    settle(&mut h);
    text(&mut h, "daily notes folder");
    assert!(h.query_by_label("not in this workspace").is_none());
    key(&mut h, Modifiers::COMMAND, Key::A);
    text(&mut h, "shortcut bold");
    h.get_by_label("1 matching shortcut in Keyboard").click();
    settle(&mut h);
    h.get_by_label("Editor: bold");
}
