use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn wait(h: &mut H, what: &str, f: impl Fn(&mut AppState) -> bool) {
    let t = Instant::now();
    loop {
        h.step();
        if f(st(h)) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timeout waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ready(opts: iron_sheets::AppOptions) -> H {
    let mut h = harness(opts);
    wait(&mut h, "index", |s| s.indexer.index().read().len() >= 8);
    h
}

fn typ(h: &mut H, text: &str) {
    h.event(Event::Text(text.into()));
    settle(h);
}

fn active_name(h: &mut H) -> Option<String> {
    st(h)
        .tabs
        .active_path()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
}

fn view(h: &mut H, v: SidebarView) {
    st(h).commands.push(Command::SetSidebarView(v));
    settle(h);
}

fn open(h: &mut H, p: std::path::PathBuf) {
    st(h).commands.push(Command::OpenPath {
        path: p,
        new_tab: false,
        line: None,
    });
    settle(h);
}

#[test]
fn quick_switcher_opens_note_by_partial_name() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes(), fx.journal()]));
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    settle(&mut h);
    assert!(st(&mut h).palette.open);
    shot(&mut h, "panels-01-palette-empty");
    typ(&mut h, "ta");
    typ(&mut h, "sks");
    shot(&mut h, "panels-02-palette-query");
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(active_name(&mut h).as_deref(), Some("Tasks.md"));
    assert!(!st(&mut h).palette.open);
}

#[test]
fn enter_opens_what_is_typed_when_it_is_pressed() {
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let text = |t: &str| Event::Text(t.into());
    for extra in [0, 2_500] {
        for (typed, frame) in [
            ("", vec![text("tasks"), key(Key::Enter)]),
            ("tasksx", vec![key(Key::Backspace), key(Key::Enter)]),
            (
                "task",
                vec![
                    Event::Ime(egui::ImeEvent::Commit("s".into())),
                    key(Key::Enter),
                ],
            ),
            ("tasks", vec![key(Key::Enter), text("Hello")]),
        ] {
            let fx = Fx::new();
            for i in 0..extra {
                std::fs::write(fx.notes().join(format!("bulk {i:04}.md")), "x\n").expect("write");
            }
            let mut h = ready(fx.opts(vec![fx.notes()]));
            wait(&mut h, "scan", |s| !s.indexer.status().scanning);
            h.key_press_modifiers(Modifiers::COMMAND, Key::O);
            settle(&mut h);
            if !typed.is_empty() {
                typ(&mut h, typed);
            }
            let what = format!("{extra} {typed:?} {frame:?}");
            h.input_mut().events.extend(frame);
            wait(&mut h, &what, |s| {
                !s.palette.open && s.tabs.active_path().is_some()
            });
            assert_eq!(active_name(&mut h).as_deref(), Some("Tasks.md"), "{what}");
        }
    }
}

#[test]
fn quick_open_finds_a_folder_and_shows_it_in_the_tree() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes()]));
    view(&mut h, SidebarView::Outline);
    st(&mut h).commands.push(Command::QuickOpen);
    settle(&mut h);
    typ(&mut h, "projects");
    let projects = fx.notes().join("Projects");
    assert_eq!(
        st(&mut h).palette.rows()[0].kind,
        iron_sheets_app_core::palette_model::RowKind::Folder(projects.clone())
    );
    shot(&mut h, "quickopen_folder");
    h.key_press(Key::Enter);
    settle(&mut h);
    settle(&mut h);
    assert!(!st(&mut h).palette.open);
    assert_eq!(st(&mut h).sidebar_view, SidebarView::Files);
    assert!(st(&mut h).tree.is_expanded(&projects));
    assert!(
        h.get_all_by_label("Projects").any(|n| n.is_focused()),
        "the folder row has the keyboard focus"
    );
    shot(&mut h, "quickopen_folder_revealed");
}

#[test]
fn quick_open_finds_a_note_the_index_scan_has_not_reached() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes()]));
    let idx = st(&mut h).indexer.index();
    let guard = idx.write();
    let fresh = fx.notes().join("Fresh idea.md");
    std::fs::write(&fresh, "# Fresh\n").expect("write");
    {
        let s = st(&mut h);
        s.tree.invalidate(&fx.notes());
        s.indexer.rescan();
        s.commands.push(Command::QuickOpen);
    }
    settle(&mut h);
    typ(&mut h, "fresh");
    assert!(
        st(&mut h).indexer.status().scanning,
        "the scan waits for our lock"
    );
    h.get_by_label_contains("Indexing...");
    assert_eq!(st(&mut h).palette.selected_file(), Some(fresh.as_path()));
    assert_eq!(st(&mut h).palette.rows()[0].hint, "not indexed");
    shot(&mut h, "quickopen_indexing");
    h.key_press(Key::Enter);
    drop(guard);
    settle(&mut h);
    wait(&mut h, "opened", |s| {
        s.tabs.active_path() == Some(fresh.as_path())
    });
}

#[test]
fn quick_switcher_create_row_creates_note() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes()]));
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    settle(&mut h);
    typ(&mut h, "Brand New Idea");
    for _ in wait_frames() {
        if h.query_by_label_contains("Create note 'Brand New Idea'")
            .is_some()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    h.get_by_label_contains("Create note 'Brand New Idea'");
    shot(&mut h, "panels-03-palette-create");
    h.key_press(Key::ArrowUp);
    h.key_press(Key::Enter);
    settle(&mut h);
    wait(&mut h, "created note", |s| {
        s.tabs
            .active_path()
            .is_some_and(|p| p.file_stem().is_some_and(|n| n == "Brand New Idea"))
    });
}

#[test]
fn command_palette_runs_command() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes()]));
    let before = st(&mut h).config.sidebar_visible;
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    settle(&mut h);
    typ(&mut h, "toggle sidebar");
    shot(&mut h, "panels-04-command-palette");
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_ne!(st(&mut h).config.sidebar_visible, before);
}

#[test]
fn palette_prefix_switches_to_commands() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes()]));
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    settle(&mut h);
    typ(&mut h, ">toggle sidebar");
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(!st(&mut h).palette.open);
}

#[test]
fn fuzzy_rank_10k_notes_is_fast() {
    let items: Vec<String> = (0..10_000)
        .map(|i| {
            format!(
                "folder{}/sub{}/Note number {i} about topic{}.md",
                i % 50,
                i % 7,
                i % 13
            )
        })
        .collect();
    let mut worst = 0.0f64;
    for q in ["note", "nn7", "fld3 topic1", "zzz"] {
        let t = Instant::now();
        let n = iron_sheets_core::fuzzy::fuzzy_rank(q, items.iter().map(|s| ((), s.as_str())), 100)
            .len();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!("fuzzy_rank 10k notes, query {q:?}: {ms:.2} ms ({n} results)");
        worst = worst.max(ms);
    }
    let per = worst;
    assert!(per < 200.0, "ranking far too slow");
}

#[test]
fn search_finds_word_in_several_files_and_click_opens_hit() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes(), fx.journal()]));
    view(&mut h, SidebarView::Search);
    typ(&mut h, "plan");
    wait(&mut h, "search finished", |s| s.ui.search.status_finished());
    settle(&mut h);
    shot(&mut h, "panels-05-search");
    let (hits, files) = st(&mut h).ui.search.counts();
    assert!(hits >= 5 && files >= 4, "hits {hits} files {files}");
    h.get_by_label_contains("hits in");
    h.get_by_label("6: See [[Plan]].").click();
    settle(&mut h);
    assert_eq!(active_name(&mut h).as_deref(), Some("Tasks.md"));
    wait(&mut h, "cursor", |s| {
        s.tabs.active_tab().is_some_and(|t| t.cursor.is_some())
    });
    let s = st(&mut h);
    let path = s
        .tabs
        .active_path()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    let text = s
        .docs
        .get(&path)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    let start = s
        .tabs
        .active_tab()
        .and_then(|t| t.cursor.clone())
        .map_or(0, |c| c.start);
    assert_eq!(
        text[..start].matches('\n').count(),
        5,
        "cursor on line index 5"
    );
}

#[test]
fn search_finds_the_unsaved_text_of_two_open_notes() {
    let fx = Fx::new();
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.autosave = false;
    let mut h = ready(opts);
    let (ideas, plan) = (
        fx.notes().join("Ideas.md"),
        fx.notes().join("Projects").join("Plan.md"),
    );
    open(&mut h, plan.clone());
    st(&mut h).commands.push(Command::OpenPath {
        path: ideas.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    for p in [&ideas, &plan] {
        let d = st(&mut h).docs.get_mut(p).expect("open doc");
        assert!(d.apply_edit(0..0, "Unsaved zebracorn line\n"));
    }
    view(&mut h, SidebarView::Search);
    typ(&mut h, "zebracorn");
    wait(&mut h, "search finished", |s| s.ui.search.status_finished());
    settle(&mut h);
    shot(&mut h, "search_unsaved");
    assert_eq!(st(&mut h).ui.search.counts(), (2, 2));
    for p in [&ideas, &plan] {
        let disk = std::fs::read_to_string(p).unwrap();
        assert!(!disk.contains("zebracorn"), "still unsaved");
    }
}

#[test]
fn search_empty_query_clears_and_toggle_works() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::GlobalSearch {
        query: Some("Older".into()),
    });
    settle(&mut h);
    wait(&mut h, "search finished", |s| s.ui.search.status_finished());
    assert_eq!(st(&mut h).ui.search.counts(), (2, 1));
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    settle(&mut h);
    assert_eq!(st(&mut h).ui.search.counts(), (0, 0));
    assert!(st(&mut h).ui.search.query.is_empty());
}

#[test]
fn outline_lists_headings_and_click_scrolls() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes()]));
    open(&mut h, fx.notes().join("Reading.md"));
    view(&mut h, SidebarView::Outline);
    h.get_by_label("Reading");
    h.get_by_label("Books");
    shot(&mut h, "panels-06-outline");
    h.get_by_label("Papers").click();
    settle(&mut h);
    wait(&mut h, "cursor", |s| {
        s.tabs
            .active_tab()
            .and_then(|t| t.cursor.clone())
            .is_some_and(|c| c.start > 0)
    });
    let s = st(&mut h);
    let path = s
        .tabs
        .active_path()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    let text = s
        .docs
        .get(&path)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    let start = s
        .tabs
        .active_tab()
        .and_then(|t| t.cursor.clone())
        .map_or(0, |c| c.start);
    assert!(text[start..].starts_with("## Papers"));
    settle(&mut h);
    shot(&mut h, "panels-07-outline-cursor");
}

#[test]
fn links_panel_lists_backlinks_outgoing_and_tags() {
    let fx = Fx::new();
    let mut h = ready(fx.opts(vec![fx.notes(), fx.journal()]));
    open(&mut h, fx.notes().join("Projects").join("Plan.md"));
    view(&mut h, SidebarView::Links);
    let t = Instant::now();
    loop {
        h.step();
        if h.query_by_label_contains("Tasks \u{2014} line").is_some() {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "backlinks never appeared"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    h.get_by_label("Welcome \u{2014} line 3");
    h.get_by_label("Old \u{2014} line 3");
    h.get_by_label("Link to Welcome \u{2014} line 3");
    h.get_by_label_contains("Backlinks (");
    h.get_by_label_contains("Outgoing (1)");
    shot(&mut h, "panels-08-links");
}

#[test]
fn search_all_finds_a_word_inside_a_note_and_opens_it_at_the_line() {
    let fx = Fx::new();
    let note = fx.notes().join("Zoo visit.md");
    std::fs::write(&note, "# Zoo\n\nfirst line\nwe saw a quokkaphant today\n").expect("write");
    let mut h = ready(fx.opts(vec![fx.notes()]));
    wait(&mut h, "indexed", |s| {
        s.indexer.index().read().by_path(&note).is_some()
    });
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::O);
    settle(&mut h);
    assert!(st(&mut h).palette.open);
    typ(&mut h, "quokkaphant");
    wait(&mut h, "content hit", |s| {
        s.palette.rows().first().is_some_and(|r| {
            matches!(
                r.kind,
                iron_sheets_app_core::palette_model::RowKind::Hit { .. }
            )
        })
    });
    settle(&mut h);
    h.get_by_label("Zoo visit.md:4");
    h.get_by_label_contains("1 hit in 1 file");
    shot(&mut h, "search_all_content_hit");
    h.key_press(Key::Enter);
    wait(&mut h, "opened at the hit", |s| {
        s.tabs.active_path() == Some(note.as_path())
            && !s.is_active_tab_loading()
            && s.tabs.active_tab().is_some_and(|t| t.hit.is_some())
    });
    let s = st(&mut h);
    assert!(!s.palette.open);
    let t = s.tabs.active_tab().expect("tab");
    let range = t.hit.as_ref().expect("hit").range.clone();
    let text = &s.docs.get(&t.path).expect("doc").text;
    assert_eq!(&text[range], "quokkaphant");
    shot(&mut h, "search_all_opened");
}
