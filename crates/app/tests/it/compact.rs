use crate::common::*;
use egui::{Event, Rect, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::dialogs::Dialog;
use iron_sheets::state::{AppState, SidebarView};
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn ready(fx: &Fx) -> H {
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.theme = iron_sheets_core::config::ThemePref::Dark;
    let mut h = harness(o);
    wait(&mut h, "index", |h| {
        h.state_mut().app().state.indexer.index().read().len() >= 8
    });
    settle(&mut h);
    h
}

fn wait(h: &mut H, what: &str, f: impl Fn(&mut H) -> bool) {
    let t = Instant::now();
    while !f(h) {
        assert!(
            t.elapsed() < Duration::from_secs(15),
            "timeout waiting for {what}"
        );
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn open(h: &mut H, path: std::path::PathBuf, view: ViewMode) {
    st(h).commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    st(h).commands.push(Command::SetViewMode(view));
    settle(h);
}

fn control_in<'a>(h: &'a H, name: &'a str, area: Rect) -> egui_kittest::Node<'a> {
    h.query_all_by_label(name)
        .find(|n| {
            matches!(n.accesskit_node().role(), Role::Button | Role::CheckBox)
                && area.contains_rect(n.rect())
        })
        .unwrap_or_else(|| {
            panic!(
                "no control named {name:?} inside {area:?}: {:?}",
                h.query_all_by_label(name)
                    .map(|n| n.rect())
                    .collect::<Vec<_>>()
            )
        })
}

fn control<'a>(h: &'a H, name: &'a str) -> egui_kittest::Node<'a> {
    control_in(h, name, Rect::EVERYTHING)
}

fn labels(h: &H) -> Vec<String> {
    h.query_all_by(|a| a.role() == Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect()
}

fn has_tooltip_in(h: &mut H, name: &'static str, text: &str, area: Rect) {
    h.event(Event::PointerGone);
    for _ in 0..3 {
        h.step();
    }
    let before = labels(h);
    control_in(h, name, area).hover();
    for _ in 0..4 {
        h.step();
    }
    let tip: Vec<String> = labels(h)
        .into_iter()
        .filter(|l| !before.contains(l))
        .collect();
    assert!(
        tip.iter().any(|l| l.contains(text)),
        "{name}: tooltip {tip:?} lacks {text:?}"
    );
    h.event(Event::PointerGone);
    for _ in 0..3 {
        h.step();
    }
}

fn has_tooltip(h: &mut H, name: &'static str, text: &str) {
    has_tooltip_in(h, name, text, Rect::EVERYTHING);
}

fn one_line_inside(h: &H, names: &[&str], area: Rect, what: &str) {
    let mut top: Option<f32> = None;
    for name in names {
        let r = control_in(h, name, area).rect();
        assert!(
            r.width() >= 18.0 && r.height() >= 18.0,
            "{what}: {name} is too small to click: {r:?}"
        );
        assert!(
            area.contains_rect(r),
            "{what}: {name} leaves its area {area:?}: {r:?}"
        );
        if let Some(t) = top {
            assert!(
                (t - r.top()).abs() < 1.0,
                "{what}: {name} wrapped onto another line: {r:?}"
            );
        } else {
            top = Some(r.top());
        }
    }
}

fn toggled_in(h: &H, name: &str, area: Rect) -> Option<egui::accesskit::Toggled> {
    control_in(h, name, area).accesskit_node().toggled()
}

fn toggled(h: &H, name: &str) -> Option<egui::accesskit::Toggled> {
    toggled_in(h, name, Rect::EVERYTHING)
}

#[cfg(feature = "git")]
fn has_git() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(feature = "git")]
fn git(dir: &std::path::Path, args: &[&str]) {
    let _ = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output();
}

#[test]
fn tab_strip_toolbar_is_one_row_of_named_icon_buttons() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    open(&mut h, fx.notes().join("Welcome.md"), ViewMode::Split);
    let names = ["New tab", "Source", "Split", "Preview", "Sync"];
    for size in [vec2(1100.0, 720.0), vec2(900.0, 600.0)] {
        h.set_size(size);
        wait_background_idle(&mut h);
        let window = Rect::from_min_size(egui::Pos2::ZERO, size);
        one_line_inside(&h, &names, window, "tab bar");
        for name in names {
            assert!(
                control(&h, name).rect().width() < 30.0,
                "{name} is an icon button, not text"
            );
        }
        let _ = shot(
            &mut h,
            &format!("compact_tabstrip_{}x{}", size.x as u32, size.y as u32),
        );
        has_tooltip(&mut h, "New tab", "Ctrl+T");
        has_tooltip(&mut h, "Split", "side by side");
        has_tooltip(&mut h, "Sync", "Synchronized scrolling");
    }
    assert_eq!(toggled(&h, "Sync"), Some(egui::accesskit::Toggled::True));
    control(&h, "Sync").click();
    settle(&mut h);
    assert_eq!(toggled(&h, "Sync"), Some(egui::accesskit::Toggled::False));
    assert!(!st(&mut h).config.sync_scroll);
}

#[test]
fn sidebar_toolbars_are_icons_with_names_and_tooltips() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    let side = Rect::from_min_max(egui::pos2(0.0, 60.0), egui::pos2(268.0, 690.0));

    assert!(
        control(&h, "Name, asc.").rect().width() < 30.0,
        "the sort order is an icon"
    );
    has_tooltip(&mut h, "Name, asc.", "Sort: Name, asc.");
    control(&h, "Name, asc.").click();
    settle(&mut h);
    h.get_by_label("Date modified");
    let _ = shot(&mut h, "compact_files_sort_menu");
    h.key_press(egui::Key::Escape);
    settle(&mut h);

    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Search));
    settle(&mut h);
    one_line_inside(&h, &["Aa", "W"], side, "search options");
    has_tooltip(&mut h, "Aa", "Match case");
    has_tooltip(&mut h, "W", "Whole word");
    assert_eq!(toggled(&h, "Aa"), Some(egui::accesskit::Toggled::False));
    let _ = shot(&mut h, "compact_search_panel");
    control(&h, "Aa").click();
    settle(&mut h);
    assert_eq!(
        toggled(&h, "Aa"),
        Some(egui::accesskit::Toggled::True),
        "the state is reported, not painted only"
    );

    #[cfg(feature = "calendar")]
    calendar_header_is_icons(&mut h, side);
}

#[cfg(feature = "calendar")]
fn calendar_header_is_icons(h: &mut H, side: Rect) {
    st(h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Calendar));
    settle(h);
    one_line_inside(
        h,
        &[
            "Previous month (Page Up)",
            "Next month (Page Down)",
            "Today",
        ],
        side,
        "calendar header",
    );
    has_tooltip(h, "Today", "Today");
    has_tooltip(h, "Next month (Page Down)", "Page Down");
    let _ = shot(h, "compact_calendar_header");
    control(h, "Next month (Page Down)").click();
    settle(h);
    control(h, "Today").click();
    settle(h);
    let _ = shot(h, "compact_calendar_today");
}

#[cfg(feature = "git")]
#[test]
fn git_toolbar_keeps_what_fits_and_hides_the_rest_behind_more() {
    let fx = Fx::new();
    if !has_git() {
        return;
    }
    git(&fx.notes(), &["init", "-b", "main"]);
    let mut h = ready(&fx);
    let side = |w: f32| Rect::from_min_max(egui::pos2(0.0, 60.0), egui::pos2(w + 8.0, 690.0));
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Git));
    wait(&mut h, "Git panel", |h| {
        h.query_by_label("Commit (0)").is_some()
    });
    settle(&mut h);

    let row = [
        "Commit (0)",
        "Stage all",
        "Push",
        "Pull",
        "Branches...",
        "More Git actions",
    ];
    one_line_inside(&h, &row, side(260.0), "Git toolbar at 260 px");
    assert!(
        h.query_by_label("Fetch").is_none() && h.query_by_label("Remotes...").is_none(),
        "the last two are behind \"…\""
    );
    has_tooltip(&mut h, "Push", "git push");
    has_tooltip(&mut h, "Branches...", "branch");
    let _ = shot(&mut h, "compact_git_toolbar_260");
    control(&h, "More Git actions").click();
    settle(&mut h);
    h.get_by_label("Fetch");
    h.get_by_label("Remotes...");
    h.get_by_label("Stash...");
    let _ = shot(&mut h, "compact_git_toolbar_260_more_open");
    h.key_press(egui::Key::Escape);
    settle(&mut h);

    st(&mut h).config.sidebar_width = 420.0;
    settle(&mut h);
    let all = [
        "Commit (0)",
        "Stage all",
        "Push",
        "Pull",
        "Branches...",
        "Fetch",
        "Remotes...",
        "More Git actions",
    ];
    one_line_inside(&h, &all, side(420.0), "Git toolbar at 420 px");
    control(&h, "More Git actions").click();
    settle(&mut h);
    h.get_by_label("Stash...");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    has_tooltip(&mut h, "Remotes...", "remotes");
    let _ = shot(&mut h, "compact_git_toolbar_420");

    st(&mut h).config.sidebar_width = 140.0;
    settle(&mut h);
    one_line_inside(
        &h,
        &["Commit (0)", "More Git actions"],
        side(140.0),
        "Git toolbar at 140 px",
    );
    assert!(h.query_by_label("Push").is_none());
    let _ = shot(&mut h, "compact_git_toolbar_140");
}

#[cfg(feature = "typst")]
#[test]
fn typst_toolbar_is_icons_with_names_and_tooltips() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    open(&mut h, fx.journal().join("Report.typ"), ViewMode::Preview);
    wait(&mut h, "the page viewer is shown", |h| {
        h.query_by_label("Fit width").is_some()
    });
    settle(&mut h);
    let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 720.0));
    let names = ["Fit width", "100%", "Zoom out", "Zoom in"];
    one_line_inside(&h, &names, window, "Typst toolbar");
    assert_eq!(
        toggled(&h, "Fit width"),
        Some(egui::accesskit::Toggled::True),
        "fit width is the default"
    );
    has_tooltip(&mut h, "Fit width", "Fit");
    has_tooltip(&mut h, "100%", "Actual size");
    control(&h, "100%").click();
    settle(&mut h);
    assert_eq!(toggled(&h, "100%"), Some(egui::accesskit::Toggled::True));
    assert_eq!(
        toggled(&h, "Fit width"),
        Some(egui::accesskit::Toggled::False)
    );
    let _ = shot(&mut h, "compact_typst_toolbar");
}

#[cfg(feature = "excalidraw")]
#[test]
fn excalidraw_toolbar_is_one_row_of_icons() {
    let fx = Fx::new();
    let p = fx.notes().join("draw.excalidraw");
    std::fs::write(&p, r##"{"type":"excalidraw","elements":[{"id":"r1","type":"rectangle","x":10,"y":10,"width":100,"height":60,"strokeColor":"#1e1e1e"}]}"##)
        .expect("write drawing");
    let mut h = ready(&fx);
    open(&mut h, p, ViewMode::Preview);
    wait(&mut h, "drawing rendered", |h| {
        h.state_mut().app().state.ui.excalidraw_preview.in_flight() == 0
            && h.query_by_label("Fit").is_some()
    });
    settle(&mut h);
    let names = ["Fit", "100%", "Zoom out", "+", "Source", "Edit externally"];
    for size in [vec2(1100.0, 720.0), vec2(900.0, 600.0)] {
        h.set_size(size);
        wait_background_idle(&mut h);
        let top = control(&h, "New tab").rect().bottom();
        let bar = Rect::from_min_max(egui::pos2(270.0, top), egui::pos2(size.x, size.y));
        one_line_inside(&h, &names, bar, "Excalidraw toolbar");
    }
    assert_eq!(
        toggled_in(&h, "Fit", Rect::EVERYTHING),
        Some(egui::accesskit::Toggled::True)
    );
    let top = control(&h, "New tab").rect().bottom();
    let bar = Rect::from_min_max(egui::pos2(270.0, top), egui::pos2(1100.0, 720.0));
    has_tooltip_in(&mut h, "Edit externally", "default app", bar);
    has_tooltip_in(&mut h, "Source", "Ctrl+E", bar);
    let _ = shot(&mut h, "compact_excalidraw_toolbar");
}

#[cfg(feature = "kanban")]
#[test]
fn kanban_add_buttons_are_icons() {
    let fx = Fx::new();
    std::fs::write(
        fx.notes().join("board.md"),
        "---\nkanban-plugin: basic\n---\n",
    )
    .expect("write board");
    let mut h = ready(&fx);
    open(&mut h, fx.notes().join("board.md"), ViewMode::Preview);
    let add_lane = h.get_by_label("Add lane");
    assert!(add_lane.rect().width() < 30.0, "an icon");
    has_tooltip(&mut h, "Add lane", "Add lane");
    let _ = shot(&mut h, "compact_kanban_empty_board");
    std::fs::write(
        fx.notes().join("board.md"),
        "---\nkanban-plugin: basic\n---\n\n## Todo\n\n- [ ] first\n\n## Doing\n\n- [ ] second\n",
    )
    .expect("write board");
    wait(&mut h, "lanes shown", |h| {
        h.query_all_by_label("Add card").count() == 2
    });
    for n in h.query_all_by_label("Add card") {
        assert!(n.rect().width() < 30.0, "an icon: {:?}", n.rect());
    }
    has_tooltip(&mut h, "Add card", "Add card");
    let _ = shot(&mut h, "compact_kanban_board");
}

#[cfg(feature = "typst")]
#[test]
fn symbols_panel_buttons_are_icons() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Symbols));
    settle(&mut h);
    let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 720.0));
    one_line_inside(
        &h,
        &["Clear", "Undo stroke", "Redo stroke"],
        window,
        "symbol panel",
    );
    let _ = shot(&mut h, "compact_symbols_panel");
}

#[cfg(feature = "git")]
#[test]
fn remotes_dialog_rows_use_icon_actions() {
    let fx = Fx::new();
    if !has_git() {
        return;
    }
    git(&fx.notes(), &["init", "-b", "main"]);
    let bare = fx.dir.path().join("remote.git");
    std::fs::create_dir_all(&bare).expect("mkdir");
    git(&bare, &["init", "--bare", "-b", "main"]);
    git(
        &fx.notes(),
        &["remote", "add", "origin", bare.to_string_lossy().as_ref()],
    );
    let mut h = ready(&fx);
    wait(&mut h, "repository scanned", |h| {
        iron_sheets_app_core::git::GitModule::of(&h.state().app.as_ref().unwrap().state)
            .is_some_and(|g| {
                g.snapshot().availability == iron_sheets_app_core::git::GitAvailability::Ready
            })
    });
    st(&mut h).commands.push(Command::Module {
        id: "git.remotes",
        path: fx.notes(),
        arg: String::new(),
    });
    wait(&mut h, "remote row", |h| {
        h.query_by_label("Fetch origin").is_some()
    });
    settle(&mut h);
    let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 720.0));
    let row = [
        "Fetch origin",
        "Rename remote origin",
        "Remove remote origin",
    ];
    one_line_inside(&h, &row, window, "remote row");
    for name in row {
        assert!(control(&h, name).rect().width() < 30.0, "{name} is an icon");
        has_tooltip(&mut h, name, name);
    }
    let _ = shot(&mut h, "compact_git_remotes_dialog");
    let title = h.get_by_label_contains("Remotes of").rect();
    let fetch = control(&h, "Fetch origin").rect();
    assert!(title.bottom() <= fetch.top(), "{title:?} over {fetch:?}");
    h.set_size(vec2(320.0, 200.0));
    settle(&mut h);
    let _ = shot(&mut h, "smallest_git_remotes");
    let small = Rect::from_min_size(egui::Pos2::ZERO, vec2(320.0, 200.0));
    for name in row.into_iter().chain(["Remote URL"]) {
        let r = h.get_by_label(name).rect();
        let across = small.x_range();
        assert!(
            across.contains(r.left()) && across.contains(r.right()),
            "{name}: {r:?}"
        );
    }
    for y in [60.0, 100.0, 140.0, 180.0] {
        h.event(egui::Event::PointerMoved(egui::pos2(40.0, y)));
        for _ in 0..10 {
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -60.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            });
            h.step();
        }
    }
    settle(&mut h);
    let _ = shot(&mut h, "smallest_git_remotes_end");
    let close = h.get_by_label("Close").rect();
    assert!(small.contains_rect(close), "{close:?}");
}

#[test]
fn folder_browser_go_is_an_icon() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    st(&mut h).dialogs.current = Some(Dialog::FolderBrowser {
        path_text: fx.notes().display().to_string(),
        dir: fx.notes(),
        error: None,
        listing: None,
    });
    wait(&mut h, "folder listing", |h| {
        h.query_all_by_label("Projects")
            .any(|n| n.rect().top() > 150.0)
    });
    let below_menu = Rect::from_min_max(egui::pos2(0.0, 40.0), egui::pos2(1100.0, 720.0));
    one_line_inside(&h, &["Go"], below_menu, "folder browser");
    assert!(
        control_in(&h, "Go", below_menu).rect().width() < 30.0,
        "an icon: {:?}",
        control_in(&h, "Go", below_menu).rect()
    );
    has_tooltip_in(&mut h, "Go", "Go to this folder", below_menu);
    let _ = shot(&mut h, "compact_dialog_folder_browser");
}
