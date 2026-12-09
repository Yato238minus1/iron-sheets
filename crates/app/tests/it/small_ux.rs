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
    assert_eq!(st(&mut h).tabs.tabs.len(), n, "closing does not run the action");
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
    h.get_by_label(&format!("iron sheets {}", env!("CARGO_PKG_VERSION")));
    h.get_by_label("README");
    shot(&mut h, "about_readme");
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
    st(&mut h).commands.push(Command::Trash { path: path.clone() });
    settle(&mut h);
    assert!(!path.exists(), "moved to trash");
    (fx, h, n)
}

#[test]
fn a_deleted_open_note_leaves_an_empty_tab_when_the_setting_is_on() {
    let (_fx, mut h, n) = trash_open_note(true);
    assert_eq!(st(&mut h).tabs.tabs.len(), n, "the tab stays open");
    assert!(st(&mut h).tabs.active_is_empty(), "it shows the new-tab page");
    h.get_by_label("Start typing to begin an untitled note.");
    shot(&mut h, "deleted_keeps_empty_tab");
}

#[test]
fn a_deleted_open_note_closes_its_tab_when_the_setting_is_off() {
    let (_fx, mut h, n) = trash_open_note(false);
    assert_eq!(st(&mut h).tabs.tabs.len(), n - 1, "today's behaviour: the tab closes");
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
    for n in ["Welcome.md", "Ideas.md", "Reading.md", "Math.md", "Projects/Plan.md"] {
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
        .filter(|(t, r)| !quote_text.contains(t.as_str()) && r.left() > 280.0 && r.top() >= recent.top())
        .map(|(_, r)| *r)
        .collect();
    assert!(page.len() >= 6, "recent notes listed: {page:?}");
    for r in &page {
        assert!(!r.intersects(quote), "{name}: quote {quote:?} overlaps {r:?}");
    }
    let last = page.iter().map(|r| r.bottom()).fold(0.0, f32::max);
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
