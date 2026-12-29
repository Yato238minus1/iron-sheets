use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::AppState;

type H = Harness<'static, Slot>;

fn texts(h: &H, part: &str) -> Vec<(String, egui::Rect)> {
    h.query_all_by(|_| true)
        .filter_map(|n| {
            let a = n.accesskit_node();
            let t = a.label().or_else(|| a.value()).unwrap_or_default();
            (!t.is_empty() && t.contains(part)).then(|| (t, n.rect()))
        })
        .collect()
}

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

#[test]
fn every_toast_has_a_close_button_that_dismisses_it_at_once() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).notify("Plain toast", None, 60);
    settle(&mut h);
    h.get_by_label("Plain toast");
    shot(&mut h, "toast_close_plain");
    h.get_by_label("Close notification").click();
    settle(&mut h);
    assert!(st(&mut h).notice.is_none(), "closed at once");
    assert!(h.query_by_label("Plain toast").is_none());
    st(&mut h).notify("Toast with action", Some(("Undo", Command::NewTab)), 60);
    settle(&mut h);
    h.get_by_label("Undo");
    let n = st(&mut h).tabs.tabs.len();
    h.get_by_label("Close notification").click();
    settle(&mut h);
    assert!(st(&mut h).notice.is_none());
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        n,
        "closing does not run the action"
    );
}

#[test]
fn a_toast_moves_right_while_an_error_with_an_action_shows() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).status.error_with(
        "Cannot move to trash: denied",
        "Reveal in file manager",
        Command::NewTab,
    );
    st(&mut h).notify("Moved x to trash", None, 60);
    settle(&mut h);
    shot(&mut h, "toast_beside_error_action");
    let toast = h.get_by_label("Moved x to trash").rect();
    let action = h.get_by_label("Reveal in file manager").rect();
    assert!(toast.left() > action.right(), "{toast:?} {action:?}");
}

#[cfg(feature = "updater")]
#[test]
fn the_update_notice_has_a_close_button_too() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).update.visible = true;
    st(&mut h).update.phase = iron_sheets_app_core::update::Phase::Failed("offline".into());
    settle(&mut h);
    h.get_by_label("Update failed: offline");
    shot(&mut h, "toast_close_update");
    h.get_by_label("Close notification").click();
    settle(&mut h);
    assert!(!st(&mut h).update.visible);
    assert!(h.query_by_label("Update failed: offline").is_none());
}

#[test]
fn about_offers_the_readme_link() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::About);
    settle(&mut h);
    h.get_by_label_contains(&format!("iron sheets {}", env!("CARGO_PKG_VERSION")));
    h.get_by_label("Open README");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close");
    shot(&mut h, "about_readme");
}

#[test]
fn destructive_confirms_focus_cancel_and_name_the_action() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::AskClearUndoHistories);
    settle(&mut h);
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
            .is_focused()
    );
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert!(st(&mut h).dialogs.current.is_none());
    st(&mut h).commands.push(Command::DeleteWorkspace);
    settle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Delete workspace");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
            .is_focused()
    );
}

fn trash_open_note(keep: bool) -> (Fx, H, usize) {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.confirm_trash = false;
    o.config.keep_tab_on_delete = keep;
    let mut h = harness(o);
    let path = fx.notes().join("Ideas.md");
    for p in [fx.notes().join("Welcome.md"), path.clone()] {
        st(&mut h).commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        settle(&mut h);
    }
    let n = st(&mut h).tabs.tabs.len();
    st(&mut h)
        .commands
        .push(Command::Trash { path: path.clone() });
    settle(&mut h);
    assert!(!path.exists(), "moved to trash");
    (fx, h, n)
}

#[test]
fn a_deleted_open_note_leaves_an_empty_tab_when_the_setting_is_on() {
    let (_fx, mut h, n) = trash_open_note(true);
    assert_eq!(st(&mut h).tabs.tabs.len(), n, "the tab stays open");
    assert!(
        st(&mut h).tabs.active_is_empty(),
        "it shows the new-tab page"
    );
    h.get_by_label("Start typing to begin an untitled note.");
    shot(&mut h, "deleted_keeps_empty_tab");
}

#[test]
fn a_deleted_open_note_closes_its_tab_when_the_setting_is_off() {
    let (_fx, mut h, n) = trash_open_note(false);
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        n - 1,
        "today's behaviour: the tab closes"
    );
}

#[test]
fn help_menu_opens_the_regex_cheat_sheet() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.get_by_label("Help").click();
    settle(&mut h);
    h.get_by_label("Regex help").click();
    settle(&mut h);
    assert!(st(&mut h).ui.regex_help);
    h.get_by_label_contains("(A)A");
    h.get_by_label("backreference: rejected as an error");
    shot(&mut h, "regex_help");
    h.get_by_label("Close").click();
    settle(&mut h);
    assert!(!st(&mut h).ui.regex_help);
}

fn hover_until_dates(h: &mut H) {
    for _ in 0..8 {
        h.step();
    }
    let t0 = std::time::Instant::now();
    while texts(h, "Modified: ").is_empty() && t0.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
}

#[test]
fn hovering_a_tree_row_shows_its_dates() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.get_by_label("Ideas.md").hover();
    hover_until_dates(&mut h);
    shot(&mut h, "tree_row_dates");
    let modified = texts(&h, "Modified: ").pop().map(|t| t.0);
    let modified = modified.expect("modified date in the tooltip");
    assert!(modified.contains("Modified: 20"), "{modified}");
    h.get_by_label("Projects").hover();
    hover_until_dates(&mut h);
    assert!(!texts(&h, "Modified: ").is_empty(), "folders too");
}

#[cfg(feature = "quotes")]
fn newtab_quote_and_recent(size: egui::Vec2, name: &str, fits: bool) {
    let fx = Fx::new();
    let file = fx.journal().join("quotes.txt");
    let long = "Quote: a rather long sentence that wraps over several lines when the window gets narrow, so that it needs real room below the list of recent notes - Author";
    std::fs::write(&file, format!("{long}\n")).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.newtab_quotes_file = file.display().to_string();
    let mut h = harness(o);
    h.set_size(size);
    for n in [
        "Welcome.md",
        "Ideas.md",
        "Reading.md",
        "Math.md",
        "Projects/Plan.md",
    ] {
        st(&mut h).commands.push(Command::OpenPath {
            path: fx.notes().join(n),
            new_tab: true,
            line: None,
        });
        settle(&mut h);
    }
    st(&mut h).commands.push(Command::CloseAllTabs);
    settle(&mut h);
    let t0 = std::time::Instant::now();
    while h.query_all_by_label_contains("Quote: ").next().is_none() && t0.elapsed().as_secs() < 10 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    settle(&mut h);
    let all = texts(&h, "");
    let (quote_text, quote) = all
        .iter()
        .find(|(t, _)| t.starts_with("Quote: "))
        .cloned()
        .expect("quote shown");
    let recent = h.get_by_label("Recent notes").rect();
    let page: Vec<egui::Rect> = all
        .iter()
        .filter(|(t, r)| {
            !quote_text.contains(t.as_str())
                && t != "— Author"
                && r.left() > 280.0
                && r.top() >= recent.top()
        })
        .map(|(_, r)| *r)
        .collect();
    assert!(page.len() >= 6, "recent notes listed: {page:?}");
    for r in &page {
        assert!(
            !r.intersects(quote),
            "{name}: quote {quote:?} overlaps {r:?}"
        );
    }
    let last = page.iter().map(egui::Rect::bottom).fold(0.0, f32::max);
    assert!(quote.top() >= last, "{name}: quote below the list");
    shot(&mut h, name);
    if fits {
        h.get_by_label_contains("Quote: ").scroll_down();
        settle(&mut h);
        assert_eq!(
            h.get_by_label_contains("Quote: ").rect(),
            quote,
            "{name}: everything fits, so the page does not scroll"
        );
    }
    h.get_by_label_contains("Quote: ").scroll_to_me();
    settle(&mut h);
    shot(&mut h, &format!("{name}_scrolled"));
}

#[cfg(feature = "quotes")]
#[test]
fn newtab_quote_never_overlaps_recent_notes_small_window() {
    newtab_quote_and_recent(egui::vec2(620.0, 420.0), "newtab_quote_small", false);
}

#[cfg(feature = "quotes")]
#[test]
fn newtab_quote_never_overlaps_recent_notes_normal_window() {
    newtab_quote_and_recent(egui::vec2(1100.0, 720.0), "newtab_quote_normal", true);
}

#[test]
fn a_status_error_offers_its_next_action() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    wait_background_idle(&mut h);
    st(&mut h)
        .status
        .error_with("Cannot open x.md: gone", "Retry", Command::About);
    settle(&mut h);
    shot(&mut h, "status_error_retry");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Retry")
        .click();
    settle(&mut h);
    assert!(st(&mut h).dialogs.current.is_some(), "the action ran");
    assert!(st(&mut h).status.current().is_none(), "the error is gone");
}

#[test]
fn using_a_toast_ends_the_same_error_in_the_status_bar() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let text = "Cannot copy a.png";
    st(&mut h).status.error(text);
    st(&mut h).notify(text, Some(("Retry", Command::NewTab)), 60);
    settle(&mut h);
    h.get_by_label("Retry").click();
    settle(&mut h);
    assert!(st(&mut h).status.current().is_none(), "answered");
    assert_eq!(st(&mut h).status.msgs.len(), 1, "can be read again");
}

#[test]
fn recent_messages_can_be_read_again_and_their_actions_run() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let note = fx.notes().join("Welcome.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: note.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h).focus_editor = true;
    settle(&mut h);
    let before = st(&mut h).docs.get(&note).unwrap().text.clone();
    let open = |h: &mut H| {
        st(h).commands.push(Command::CommandPalette);
        settle(h);
        h.event(egui::Event::Text("show recent messages".into()));
        settle(h);
        h.key_press(egui::Key::Enter);
        settle(h);
        assert!(st(h).status.listed);
    };
    let press = |h: &mut H, key| {
        h.key_press(key);
        settle(h);
    };
    open(&mut h);
    h.get_by_label("No messages yet.");
    press(&mut h, egui::Key::Escape);
    assert!(!st(&mut h).status.listed);

    let names: Vec<String> = (0..600).map(|i| format!("Note {i}.md (gone)")).collect();
    let links = format!("Could not update links in 600 notes: {}", names.join(", "));
    let status = &mut st(&mut h).status;
    status.error(links.as_str());
    status.error_with("Cannot open x.md: gone", "Retry", Command::About);
    status.info("Copied b.png");
    settle(&mut h);
    let (links, gone) = (format!("Error: {links}"), "Error: Cannot open x.md: gone");
    h.get_by_label("Copied b.png");
    assert!(h.query_by_label(gone).is_none(), "the newest one shows");
    let copied = st(&mut h).status.msgs.last_mut().expect("message");
    copied.until = std::time::Instant::now();
    settle(&mut h);
    h.get_by_label(gone);
    h.get_by_label("Dismiss error").click();
    settle(&mut h);
    assert!(h.query_by_label(gone).is_none());

    open(&mut h);
    shot(&mut h, "recent_messages");
    let top = |h: &H, label: &str| h.get_by_label(label).rect().top();
    let first = top(&h, gone);
    assert!(first < top(&h, &links), "newest first");
    press(&mut h, egui::Key::PageDown);
    shot(&mut h, "recent_messages_page_down");
    assert!(top(&h, &links) < first, "scrolled by keyboard");
    press(&mut h, egui::Key::PageUp);
    press(&mut h, egui::Key::Enter);
    assert!(st(&mut h).dialogs.current.is_some(), "the action ran");
    assert!(!st(&mut h).status.listed);
    press(&mut h, egui::Key::Escape);

    st(&mut h).status.error(links.as_str());
    open(&mut h);
    press(&mut h, egui::Key::Enter);
    let s = st(&mut h);
    assert!(
        !s.status.listed,
        "no action in sight: Enter closes the list"
    );
    assert!(s.dialogs.current.is_none());
    assert_eq!(s.docs.get(&note).unwrap().text, before);
}
