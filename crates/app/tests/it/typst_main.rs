use crate::common::*;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::preview::typst::ExportFormat;
use iron_sheets_core::config::ViewMode;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = egui_kittest::Harness<'static, Slot>;

fn book(open_main: bool) -> (Fx, H, PathBuf, PathBuf) {
    let fx = Fx::new();
    let dir = fx.notes().join("book");
    std::fs::create_dir_all(dir.join("ch")).expect("dir");
    let main = dir.join("main.typ");
    std::fs::write(
        &main,
        "#set page(width: 200pt, height: 150pt)\n= Main\n#include \"ch/one.typ\"\n",
    )
    .expect("write");
    let ch = dir.join("ch").join("one.typ");
    std::fs::write(&ch, "Chapter on disk.\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    for p in [main.clone(), ch.clone()]
        .into_iter()
        .skip(usize::from(!open_main))
    {
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: p.clone(),
            new_tab: true,
            line: None,
        });
        let t = Instant::now();
        while h.state_mut().app().state.docs.get(&p).is_none() {
            assert!(t.elapsed() < Duration::from_secs(10), "{p:?} loads");
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    (fx, h, main, ch)
}

struct Snap {
    version: u64,
    ok: bool,
    width: f32,
    lines: Vec<u32>,
    errors: String,
}

fn snap(h: &mut H, version: u64) -> Snap {
    let t = Instant::now();
    loop {
        h.step();
        let st = &h.state_mut().app().state;
        let s = st
            .tabs
            .active_tab()
            .and_then(|t| st.typst.document(st.ui.typst_preview.doc_id(t.id)?))
            .filter(|s| s.version >= version);
        if let Some(s) = s {
            return Snap {
                version: s.version,
                ok: s.ok,
                width: s.pages.first().map_or(0.0, |p| p[0]),
                lines: st
                    .tabs
                    .active_path()
                    .and_then(|p| s.files.get(p))
                    .map_or_else(Vec::new, |a| a.iter().flatten().map(|a| a.line).collect()),
                errors: format!("{:?}", s.diagnostics),
            };
        }
        assert!(t.elapsed() < Duration::from_secs(30), "no snapshot");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn edit(h: &mut H, path: &std::path::Path, range: std::ops::Range<usize>, insert: &str) {
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: path.to_path_buf(),
        range,
        insert: insert.into(),
        select: None,
    });
}

#[test]
fn an_included_file_previews_its_main_with_the_unsaved_buffer() {
    let (_fx, mut h, _main, ch) = book(false);
    let s = snap(&mut h, 0);
    assert!(s.ok, "{}", s.errors);
    assert_eq!(s.width, 200.0, "the page setup of main.typ applies");
    edit(&mut h, &ch, 0..0, "\n\nEdited line.\n");
    let s = snap(&mut h, s.version + 1);
    assert!(
        s.lines.contains(&2),
        "anchors follow the buffer of the open file: {:?}",
        s.lines
    );
    shot(&mut h, "typst-main-of-include");
}

#[test]
fn an_edit_of_the_open_main_file_gives_the_included_preview_a_new_version() {
    let (_fx, mut h, main, _ch) = book(true);
    let before = snap(&mut h, 0);
    assert_eq!(before.width, 200.0);
    edit(&mut h, &main, 17..20, "300");
    let t = Instant::now();
    let s = loop {
        let s = snap(&mut h, 0);
        if s.width == 300.0 || t.elapsed() > Duration::from_secs(20) {
            break s;
        }
    };
    assert_eq!(s.width, 300.0, "the main file's edit shows");
    assert!(
        s.version > before.version,
        "a compile of new main text carries a new version (PDF and sync caches key on it)"
    );
}

#[test]
fn typing_in_an_included_file_is_debounced() {
    let (_fx, mut h, _main, ch) = book(false);
    let s = snap(&mut h, 0);
    edit(&mut h, &ch, 0..0, "x");
    h.step();
    std::thread::sleep(Duration::from_millis(300));
    let st = &h.state_mut().app().state;
    let now = st
        .tabs
        .active_tab()
        .and_then(|t| st.typst.document(st.ui.typst_preview.doc_id(t.id)?))
        .map_or(0, |s| s.version);
    assert_eq!(now, s.version, "no compile on the keystroke frame");
    let s = snap(&mut h, s.version + 1);
    assert!(s.ok, "{}", s.errors);
}

fn long_book() -> (Fx, H, PathBuf, PathBuf) {
    let (fx, mut h, main, ch) = book(true);
    let page = |n: usize| format!("= Main page {n}\nSome text of the main file.\n#pagebreak()\n");
    let text = format!(
        "#set page(width: 300pt, height: 200pt, margin: 30pt)\n{}#include \"ch/one.typ\"\n#pagebreak()\n{}",
        (1..=5).map(page).collect::<String>(),
        (6..=10).map(page).collect::<String>(),
    );
    let len = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&main)
        .map_or(0, |d| d.text.len());
    edit(&mut h, &main, 0..len, &text);
    h.step();
    let i = h
        .state_mut()
        .app()
        .state
        .tabs
        .find(&ch)
        .expect("chapter tab");
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::CloseTab(i));
    let t = Instant::now();
    loop {
        h.step();
        let st = &h.state_mut().app().state;
        let clean = st.docs.get(&main).is_some_and(|d| !d.is_dirty());
        let pages = active_snap(st).map_or(0, |s| s.len());
        let calm = st.typst.warming().is_none() && st.typst.compiles_pending() == 0;
        if clean && calm && pages == 12 && st.tabs.active_path() == Some(main.as_path()) {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "main compiles: {pages} pages"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    (fx, h, main, ch)
}

fn active_snap(st: &iron_sheets::state::AppState) -> Option<Vec<[f32; 2]>> {
    let id = st.ui.typst_preview.doc_id(st.tabs.active_tab()?.id)?;
    Some(st.typst.document(id)?.pages.clone())
}

fn scroll_to_page(h: &mut H, page: usize) -> egui::Rect {
    let t = Instant::now();
    let mut quiet = 0;
    loop {
        h.step();
        let st = &mut h.state_mut().app().state;
        let tab = st.tabs.active_tab_mut().expect("tab");
        let (id, s) = (tab.id, &mut tab.preview_scroll);
        let want = s.content_h / 12.0 * page as f32 - 60.0;
        if s.content_h > 1000.0 && (s.offset - want).abs() > 1.0 {
            s.force = Some(want);
            quiet = 0;
        }
        let busy = st.ui.pdf_preview.in_flight() > 0;
        let rect = st.ui.pdf_preview.tab_page_rect(id, page);
        quiet = if busy { 0 } else { quiet + 1 };
        if let Some(r) = rect.filter(|_| quiet > 5) {
            return r;
        }
        assert!(t.elapsed() < Duration::from_secs(30), "page {page} shows");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn click(h: &mut H, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

fn offset(h: &mut H) -> f32 {
    let st = &h.state_mut().app().state;
    st.tabs.active_tab().expect("tab").preview_scroll.offset
}

fn go(h: &mut H, cmd: Command, path: &std::path::Path) -> Duration {
    h.state_mut().app().state.commands.push(cmd);
    let t = Instant::now();
    loop {
        let frame = Instant::now();
        h.step();
        let took = frame.elapsed();
        if h.state_mut().app().state.tabs.active_path() == Some(path) {
            return took;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "{path:?} becomes active"
        );
    }
}

fn jump_to_chapter(h: &mut H, ch: &std::path::Path) -> f32 {
    let r = scroll_to_page(h, 5);
    let y = offset(h);
    let scale = r.width() / 300.0;
    click(h, r.min + egui::vec2(50.0, 36.0) * scale);
    let t = Instant::now();
    let mut worst = Duration::ZERO;
    while h.state_mut().app().state.tabs.active_path() != Some(ch) {
        let frame = Instant::now();
        h.step();
        worst = frame.elapsed();
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "the click opens the chapter"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    eprintln!(
        "typst jump: switch frame {:.2} ms",
        worst.as_secs_f64() * 1000.0
    );
    y
}

#[test]
fn a_jump_into_an_included_file_keeps_the_preview() {
    let (_fx, mut h, main, ch) = long_book();
    let r = scroll_to_page(&mut h, 5);
    assert!(r.width() > 100.0);
    let compiles = h.state_mut().app().state.typst.compiles();
    let y = jump_to_chapter(&mut h, &ch);
    let st = &h.state_mut().app().state;
    let tab = st.tabs.active_tab().expect("tab");
    let first = st.docs.get(&ch).is_some() && st.ui.pdf_preview.tab_page_rect(tab.id, 5).is_some();
    let id = tab.id;
    let t = Instant::now();
    while (0..12).all(|p| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.tab_page_rect(id, p).is_none()
    }) && t.elapsed() < Duration::from_secs(20)
    {
        h.step();
    }
    let extra = h.state_mut().app().state.typst.compiles() - compiles;
    eprintln!(
        "typst jump: on the first frame {first}, pages back after {:.1} ms, extra compiles {extra}, offset {} (was {y})",
        t.elapsed().as_secs_f64() * 1000.0,
        offset(&mut h)
    );
    let st = &h.state_mut().app().state;
    let tab = st.tabs.active_tab().expect("tab");
    assert!(first, "the page is there on the jump frame");
    assert!(
        st.docs.get(&ch).is_some(),
        "no loading skeleton on the jump frame"
    );
    assert!(
        st.ui.pdf_preview.tab_page_rect(tab.id, 5).is_some(),
        "the page is painted on the jump frame"
    );
    assert!(
        (offset(&mut h) - y).abs() < 1.0,
        "{} != {y}",
        offset(&mut h)
    );
    shot(&mut h, "typst-jump-keeps-preview");
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!((offset(&mut h) - y).abs() < 1.0, "it stays there");
    assert_eq!(
        h.state_mut().app().state.typst.compiles(),
        compiles,
        "a jump compiles nothing"
    );

    let r = scroll_to_page(&mut h, 8);
    assert!(r.width() > 100.0);
    let y = offset(&mut h);
    let back = Command::OpenPath {
        path: main.clone(),
        new_tab: true,
        line: None,
    };
    go(&mut h, back, &main);
    assert!(
        (offset(&mut h) - y).abs() < 1.0,
        "the main tab shows the same place"
    );
    assert_eq!(h.state_mut().app().state.typst.compiles(), compiles);
}

#[test]
fn an_unsaved_edit_of_an_included_file_shows_in_the_main_preview() {
    let (_fx, mut h, main, ch) = long_book();
    h.state_mut().app().state.config.autosave = false;
    jump_to_chapter(&mut h, &ch);
    edit(&mut h, &ch, 0..0, "#set page(width: 444pt)\n");
    let wide = |h: &mut H| {
        let st = &h.state_mut().app().state;
        active_snap(st).is_some_and(|s| s.iter().any(|p| p[0] == 444.0))
    };
    let back = Command::OpenPath {
        path: main.clone(),
        new_tab: true,
        line: None,
    };
    go(&mut h, back, &main);
    let t = Instant::now();
    while !wide(&mut h) {
        h.step();
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the buffer reaches the shared document"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        h.state_mut()
            .app()
            .state
            .docs
            .get(&ch)
            .is_some_and(iron_sheets::docs::Doc::is_dirty)
    );
}

#[test]
fn the_shared_document_lives_until_its_last_tab_closes() {
    let (_fx, mut h, main, ch) = long_book();
    let y = jump_to_chapter(&mut h, &ch);
    let compiles = h.state_mut().app().state.typst.compiles();
    let id = {
        let st = &h.state_mut().app().state;
        st.ui
            .typst_preview
            .doc_id(st.tabs.active_tab().expect("tab").id)
    }
    .expect("a document");
    let close = |h: &mut H, p: &std::path::Path| {
        let i = h.state_mut().app().state.tabs.find(p).expect("open");
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::CloseTab(i));
        settle(h);
    };
    close(&mut h, &ch);
    assert_eq!(
        h.state_mut().app().state.tabs.active_path(),
        Some(main.as_path())
    );
    assert!(
        (offset(&mut h) - y).abs() < 1.0,
        "the place outlives the tab"
    );
    assert_eq!(h.state_mut().app().state.typst.compiles(), compiles);
    assert!(h.state_mut().app().state.typst.document(id).is_some());
    close(&mut h, &main);
    let st = &h.state_mut().app().state;
    assert!(st.typst.document(id).is_none(), "the last tab frees it");
    assert_eq!(st.ui.pdf_preview.cached_page_textures(&main), 0);
}

#[test]
fn two_panes_on_one_root_keep_their_own_places() {
    let (_fx, mut h, main, ch) = long_book();
    let y = jump_to_chapter(&mut h, &ch);
    let compiles = h.state_mut().app().state.typst.compiles();
    let (m, c) = {
        let st = &mut h.state_mut().app().state;
        let id = |p| st.tabs.find(p).map(|i| st.tabs.tabs[i].id).expect("tab");
        let ids = (id(&main), id(&ch));
        for t in &mut st.tabs.tabs {
            t.view = ViewMode::Preview;
        }
        split_off(st, ids.1);
        ids
    };
    settle(&mut h);
    let at = |h: &mut H, id: u64| {
        let st = &h.state_mut().app().state;
        let t = st.tabs.tabs.iter().find(|t| t.id == id).expect("tab");
        let page = st.ui.pdf_preview.tab_page_rect(id, 5);
        (t.preview_scroll.offset, page.is_some())
    };
    let (main_at, _) = at(&mut h, m);
    assert!(
        at(&mut h, c).1,
        "the chapter's pane shows the clicked page (was at {y})"
    );
    let r = scroll_to_page(&mut h, 8);
    assert!(r.width() > 50.0);
    settle(&mut h);
    assert_eq!(at(&mut h, m).0, main_at, "the other pane stays");
    assert_ne!(at(&mut h, c).0, main_at);
    assert_eq!(h.state_mut().app().state.typst.compiles(), compiles);
    shot(&mut h, "typst-two-panes-one-root");
}

fn until(h: &mut H, what: &str, mut ok: impl FnMut(&mut H) -> bool) {
    let t = Instant::now();
    while !ok(h) {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn has_page(h: &mut H, width: f32) -> bool {
    active_snap(&h.state_mut().app().state).is_some_and(|s| s.iter().any(|p| p[0] == width))
}

fn is_active(h: &mut H, p: &std::path::Path) -> bool {
    let st = &h.state_mut().app().state;
    st.tabs.active_path() == Some(p) && st.docs.get(p).is_some()
}

fn open(h: &mut H, p: &std::path::Path, new_tab: bool) {
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.to_path_buf(),
        new_tab,
        line: None,
    });
    h.step();
    until(h, "the file opens", |h| is_active(h, p));
    h.step();
}

const WIDE: &str = "#set page(width: 444pt)\n";

#[test]
fn an_edit_saved_and_closed_without_a_preview_reaches_the_next_preview() {
    let (_fx, mut h, main, ch) = long_book();
    let st = &mut h.state_mut().app().state;
    st.config.default_view = ViewMode::Source;
    open(&mut h, &ch, true);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    h.step();
    edit(&mut h, &ch, 0..0, WIDE);
    h.step();
    until(&mut h, "autosave", |h| {
        let st = &h.state_mut().app().state;
        st.docs.get(&ch).is_some_and(|d| !d.is_dirty())
    });
    assert!(
        std::fs::read_to_string(&ch)
            .expect("read")
            .starts_with(WIDE)
    );
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::CloseActiveTab);
    until(&mut h, "main is back", |h| is_active(h, &main));
    until(&mut h, "the saved chapter shows", |h| has_page(h, 444.0));
}

#[test]
fn closing_a_chapter_with_discarded_edits_shows_the_file_on_disk() {
    let (_fx, mut h, main, ch) = long_book();
    h.state_mut().app().state.config.autosave = false;
    jump_to_chapter(&mut h, &ch);
    edit(&mut h, &ch, 0..0, WIDE);
    until(&mut h, "the edit shows", |h| has_page(h, 444.0));
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::CloseTabByPath {
            path: ch.clone(),
            discard: true,
        });
    until(&mut h, "main is back", |h| is_active(h, &main));
    until(&mut h, "the text on disk shows", |h| {
        active_snap(&h.state_mut().app().state).is_some() && !has_page(h, 444.0)
    });
}

#[test]
fn a_click_on_an_error_in_another_file_opens_it_there() {
    let (_fx, mut h, main, ch) = long_book();
    std::fs::write(&ch, "fine\n\n#nosuch()\n").expect("write");
    edit(&mut h, &main, 0..0, " ");
    let row = |h: &mut H| {
        h.query_all_by_label_contains("one.typ:3:")
            .next()
            .map(|n| n.rect().center())
    };
    until(&mut h, "the error names the chapter", |h| row(h).is_some());
    settle(&mut h);
    shot(&mut h, "typst-error-in-include");
    let at = row(&mut h).expect("row");
    click(&mut h, at);
    until(&mut h, "the click opens the chapter", |h| is_active(h, &ch));
    settle(&mut h);
    let st = &h.state_mut().app().state;
    let t = st.tabs.active_tab().expect("tab");
    assert_eq!(t.cursor.as_ref().map(|c| c.start), Some(6), "at its line");
}

#[test]
fn a_changed_image_data_or_function_file_refreshes_the_preview_once() {
    let (_fx, mut h, main, _ch) = book(true);
    let dir = main.with_file_name("");
    let at = |n: &str| dir.join(n);
    std::fs::write(at("w.csv"), "200\n").expect("csv");
    std::fs::write(at("lib.typ"), "#let tall = 150pt\n").expect("lib");
    let svg =
        |w: u32| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"10\"/>");
    std::fs::write(at("p.svg"), svg(10)).expect("svg");
    let text = "#import \"lib.typ\": tall\n#set page(width: float(csv(\"w.csv\").at(0).at(0)) * 1pt, height: tall, margin: 0pt)\n#context [#metadata(measure(image(\"p.svg\")).width) #if measure(image(\"p.svg\")).width > 50pt { pagebreak() } x]\n";
    let len = std::fs::read_to_string(&main).expect("main").len();
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: main.clone(),
        new_tab: true,
        line: None,
    });
    until(&mut h, "main is active", |h| is_active(h, &main));
    edit(&mut h, &main, 0..len, text);
    let pages = |h: &mut H| active_snap(&h.state_mut().app().state).unwrap_or_default();
    until(&mut h, "the first pages", |h| pages(h) == [[200.0, 150.0]]);
    settle(&mut h);
    std::fs::write(at("w.csv"), "300\n").expect("csv");
    until(&mut h, "the data file", |h| pages(h) == [[300.0, 150.0]]);
    std::fs::write(at("lib.typ"), "#let tall = 180pt\n").expect("lib");
    until(&mut h, "the functions", |h| pages(h) == [[300.0, 180.0]]);
    std::fs::write(at("p.svg"), svg(100)).expect("svg");
    until(&mut h, "the image", |h| pages(h).len() == 2);
    std::fs::remove_file(at("p.svg")).expect("remove");
    let failed = |h: &mut H| !snap(h, 0).ok;
    until(&mut h, "a missing image fails", failed);
    std::fs::write(at("p.svg"), svg(10)).expect("svg");
    until(&mut h, "the image is back", |h| pages(h).len() == 1);
    settle(&mut h);
    let compiles = h.state_mut().app().state.typst.compiles();
    std::fs::write(at("other.txt"), "not read\n").expect("other");
    for _ in 0..60 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    let after = h.state_mut().app().state.typst.compiles();
    assert_eq!(after, compiles, "nothing it reads changed");
    for p in [at("w.csv"), main.clone()] {
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: p.clone(),
            new_tab: true,
            line: None,
        });
        until(&mut h, "the tab", |h| is_active(h, &p));
    }
    let open = h.state_mut().app().state.docs.get(&at("w.csv")).is_some();
    assert!(open, "the data file is open too");
    std::fs::write(at("w.csv"), "250\n").expect("csv");
    until(&mut h, "an open data file", |h| {
        pages(h) == [[250.0, 180.0]]
    });
}

#[test]
fn a_renamed_main_file_is_found_again() {
    for keep_main_open in [false, true] {
        let (_fx, mut h, main, ch) = long_book();
        jump_to_chapter(&mut h, &ch);
        if !keep_main_open {
            let st = &mut h.state_mut().app().state;
            let i = st.tabs.find(&main).expect("main");
            st.commands.push(Command::CloseTab(i));
            settle(&mut h);
        }
        let new = main.with_file_name("book.typ");
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::PromptSubmit(
                iron_sheets::dialogs::PromptAction::Rename { path: main.clone() },
                "book.typ".into(),
            ));
        until(&mut h, "renamed", |_| new.exists() && !main.exists());
        settle(&mut h);
        h.state_mut()
            .app()
            .state
            .indexer
            .wait_idle(Duration::from_secs(10));
        settle(&mut h);
        assert!(is_active(&mut h, &ch));
        edit(&mut h, &ch, 0..0, "#set page(width: 555pt)\n");
        until(&mut h, "the edit compiles in the renamed main", |h| {
            let st = &h.state_mut().app().state;
            let ok = st
                .ui
                .typst_preview
                .doc_id(st.tabs.active_tab().expect("tab").id)
                .and_then(|d| st.typst.document(d))
                .is_some_and(|s| s.ok && s.pages.len() >= 12);
            ok && has_page(h, 555.0)
        });
    }
}

#[test]
fn opening_an_included_file_in_the_same_tab_keeps_the_preview() {
    let (_fx, mut h, main, ch) = long_book();
    scroll_to_page(&mut h, 5);
    let y = offset(&mut h);
    let compiles = h.state_mut().app().state.typst.compiles();
    h.state_mut().app().state.docs.prefetch.invalidate_all();
    let check = |h: &mut H, what: &str| {
        for _ in 0..30 {
            h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        let st = &h.state_mut().app().state;
        assert_eq!(st.tabs.tabs.len(), 1, "{what}: one tab");
        assert_eq!(st.typst.compiles(), compiles, "{what}: no compile");
        let at = offset(h);
        assert!((at - y).abs() < 1.0, "{what}: {at} != {y}");
    };
    open(&mut h, &ch, false);
    check(&mut h, "the chapter");
    h.state_mut().app().state.docs.prefetch.invalidate_all();
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::HistoryBack);
    h.step();
    until(&mut h, "back", |h| is_active(h, &main));
    check(&mut h, "back");
}

fn click_chapter(h: &mut H) {
    let r = scroll_to_page(h, 5);
    let scale = r.width() / 300.0;
    click(h, r.min + egui::vec2(50.0, 36.0) * scale);
}

#[test]
fn a_click_answered_after_leaving_the_tab_is_dropped() {
    let (fx, mut h, main, _ch) = long_book();
    click_chapter(&mut h);
    open(&mut h, &fx.notes().join("Welcome.md"), true);
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    open(&mut h, &main, true);
    let r = scroll_to_page(&mut h, 6);
    let scale = r.width() / 300.0;
    click(&mut h, r.min + egui::vec2(50.0, 38.0) * scale);
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
        assert!(is_active(&mut h, &main), "the old answer is not taken");
    }
    let st = &h.state_mut().app().state;
    let at = st
        .tabs
        .active_tab()
        .and_then(|t| t.cursor.clone())
        .expect("cursor")
        .start;
    let text = &st.docs.get(&main).expect("doc").text;
    let line = text[..at].matches('\n').count();
    assert_eq!(text.lines().nth(line), Some("= Main page 6"));
}

#[test]
fn a_click_whose_target_cannot_be_read_ends_in_a_failed_tab() {
    let (_fx, mut h, _main, ch) = long_book();
    scroll_to_page(&mut h, 5);
    std::fs::remove_file(&ch).expect("remove");
    click_chapter(&mut h);
    until(&mut h, "the failed tab", |h| {
        let st = &h.state_mut().app().state;
        st.tabs
            .active_tab()
            .is_some_and(|t| t.path == ch && t.load_error.is_some())
    });
}

#[test]
fn a_click_does_not_wait_long_for_a_slow_file() {
    let (_fx, mut h, _main, ch) = long_book();
    h.state_mut().app().state.docs.prefetch.invalidate_all();
    h.state_mut()
        .app()
        .state
        .docs
        .prefetch
        .set_open_paused(true);
    click_chapter(&mut h);
    until(&mut h, "the tab opens before the text is there", |h| {
        h.state_mut().app().state.tabs.active_path() == Some(ch.as_path())
    });
    let st = &h.state_mut().app().state;
    assert!(st.docs.get(&ch).is_none());
    let said = st
        .status
        .current()
        .is_some_and(|m| m.text.contains("one.typ"));
    assert!(said, "the status bar says what it waits for");
    h.state_mut()
        .app()
        .state
        .docs
        .prefetch
        .set_open_paused(false);
    until(&mut h, "the text comes", |h| is_active(h, &ch));
}

#[test]
fn two_exports_of_one_document_both_finish() {
    let (fx, mut h, main, ch) = long_book();
    jump_to_chapter(&mut h, &ch);
    let outs = [fx.notes().join("a.txt"), fx.notes().join("b.txt")];
    let ids = {
        let st = &h.state_mut().app().state;
        [&main, &ch].map(|p| st.tabs.tabs[st.tabs.find(p).expect("tab")].id)
    };
    for (id, out) in ids.into_iter().zip(&outs) {
        let p = &h.state_mut().app().state.ui.typst_preview;
        p.export(id, out.clone(), ExportFormat::Text);
    }
    h.step();
    let busy = |h: &mut H| ids.map(|id| h.state_mut().app().state.ui.typst_preview.exporting(id));
    assert_eq!(
        busy(&mut h),
        [true, true],
        "both tabs show the same document"
    );
    until(&mut h, "no export is left over", |h| {
        busy(h) == [false, false]
    });
    assert!(outs.iter().all(|o| o.is_file()));
}

#[test]
fn an_export_says_that_it_runs_and_how_it_ended() {
    let (fx, mut h, _main, _ch) = book(true);
    snap(&mut h, 0);
    settle(&mut h);
    let st = &h.state_mut().app().state;
    let id = st.tabs.active_tab().expect("tab").id;
    let good = fx.dir.path().join("out.pdf");
    let nowhere = fx.dir.path().join("missing").join("out.pdf");
    std::fs::write(&good, "old").expect("write");
    #[cfg(unix)]
    let old = std::fs::File::open(&good).expect("open");
    for (out, end) in [(&good, "Exported: "), (&nowhere, "Export failed: ")] {
        let pdf = ExportFormat::Pdf {
            standard: None,
            pages: None,
        };
        let p = &h.state_mut().app().state.ui.typst_preview;
        p.export(id, out.clone(), pdf);
        h.step();
        let over = !h.state_mut().app().state.ui.typst_preview.exporting(id);
        let mut told = over;
        until(&mut h, end, |h| {
            told |= h.query_by_label("Exporting...").is_some();
            h.query_by_label_contains(end).is_some()
        });
        assert!(told, "{end}");
        assert!(h.query_by_label("Exporting...").is_none());
        shot(&mut h, &format!("export-{}", out == &good));
    }
    let said = status(&mut h);
    let why = said.find("(os error").expect("the reason");
    assert!(why < said.find("out.pdf").expect("the path"), "{said}");
    assert!(std::fs::read(&good).expect("read").starts_with(b"%PDF"));
    #[cfg(unix)]
    assert_eq!(
        std::io::read_to_string(old).expect("read"),
        "old",
        "replaced by a rename, not written over"
    );
}

fn status(h: &mut H) -> String {
    let st = &h.state_mut().app().state;
    st.status
        .current()
        .map(|m| m.text.clone())
        .unwrap_or_default()
}

fn png(ppi: f32) -> ExportFormat {
    ExportFormat::Png { ppi, pages: None }
}

fn open_typst(fx: &Fx, name: &str, text: &str) -> (H, u64) {
    let note = fx.notes().join(name);
    std::fs::write(&note, text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &mut h.state_mut().app().state;
    st.config.md_preview_engine = iron_sheets_core::config::MdPreviewEngine::Typst;
    st.indexer.wait_idle(Duration::from_secs(10));
    open(&mut h, &note, true);
    let st = &mut h.state_mut().app().state;
    let id = st.tabs.active_tab().expect("tab").id;
    st.commands.push(Command::SetViewMode(ViewMode::Split));
    snap(&mut h, 0);
    (h, id)
}

#[test]
fn a_running_export_can_be_cancelled_in_the_status_bar() {
    const PAGES: usize = 200;
    let fx = Fx::new();
    let text = "A line of text.\n#pagebreak()\n".repeat(PAGES) + "End.\n";
    let (mut h, id) = open_typst(&fx, "Long.typ", &text);
    let dir = fx.dir.path().join("out");
    std::fs::create_dir(&dir).expect("dir");
    let p = &h.state_mut().app().state.ui.typst_preview;
    p.export(id, dir.join("page.png"), png(300.0));
    let files = || std::fs::read_dir(&dir).expect("dir").count();
    until(&mut h, "some pages are there", |_| files() > 1);
    shot(&mut h, "export-running");
    h.get_by_label("Cancel export").click();
    h.step();
    h.step();
    until(&mut h, "it ends", |h| {
        status(h).starts_with("Export cancelled")
    });
    let told = status(&mut h);
    shot(&mut h, "export-cancelled");
    let n = files();
    assert!(n < PAGES, "{n}");
    let said = format!("Export cancelled after {n} of {} files", PAGES + 1);
    assert_eq!(told, said);
    assert!(h.query_by_label("Cancel export").is_none());
    for f in std::fs::read_dir(&dir).expect("dir") {
        let bytes = std::fs::read(f.expect("entry").path()).expect("read");
        assert!(bytes.starts_with(b"\x89PNG") && bytes.ends_with(b"IEND\xaeB`\x82"));
    }
}

#[test]
fn an_export_after_a_cancelled_one_can_be_cancelled_too() {
    let fx = Fx::new();
    let (mut h, first) = open_typst(&fx, "First.typ", "One page.\n");
    let long = fx.notes().join("Long.typ");
    std::fs::write(&long, "A line of text.\n#pagebreak()\n".repeat(200)).expect("write");
    open(&mut h, &long, true);
    let tab = h.state_mut().app().state.tabs.active_tab();
    let second = tab.expect("tab").id;
    snap(&mut h, 0);
    let dir = fx.dir.path().join("out");
    std::fs::create_dir(&dir).expect("dir");
    let one = fx.dir.path().join("one.png");
    let p = &h.state_mut().app().state.ui.typst_preview;
    p.export(first, one.clone(), png(1200.0));
    until(&mut h, "the first runs", |h| {
        h.query_by_label("Cancel export").is_some()
    });
    h.get_by_label("Cancel export").click();
    until(&mut h, "it stops", |h| {
        h.state_mut().app().state.ui.typst_preview.export_stopping()
    });
    let p = &h.state_mut().app().state.ui.typst_preview;
    p.export(second, dir.join("page.png"), png(300.0));
    let files = || std::fs::read_dir(&dir).expect("dir").count();
    h.step();
    h.step();
    assert!(!one.exists() && files() == 0, "the first is in its step");
    assert!(h.query_by_label("Cancel export").is_some());
    until(&mut h, "the second writes", |_| files() > 1);
    h.get_by_label("Cancel export").click();
    until(&mut h, "it ends", |h| {
        status(h).starts_with("Export cancelled after")
    });
    assert!(files() < 200);
    assert!(!one.exists());
}

#[test]
fn an_export_names_the_pictures_it_did_not_find() {
    let fx = Fx::new();
    let text = "# Pics\n\n![](img/gone.png)\n\n![](img/gone.png) ![[lost.svg]]\n";
    let (mut h, id) = open_typst(&fx, "Pics.md", text);
    let out = fx.dir.path().join("pics.txt");
    let p = &h.state_mut().app().state.ui.typst_preview;
    p.export(id, out.clone(), ExportFormat::Text);
    until(&mut h, "it ends", |h| status(h).starts_with("Exported"));
    let want = format!(
        "Exported, 2 pictures not found (first: gone.png): {}",
        out.display()
    );
    assert_eq!(status(&mut h), want);
    shot(&mut h, "export-missing-pictures");
}

#[test]
fn an_edit_with_the_search_of_the_live_preview_open_does_not_move_it() {
    let (_fx, mut h, main, _ch) = long_book();
    let st = &mut h.state_mut().app().state;
    let id = st.tabs.active_tab().expect("tab").id;
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    scroll_to_page(&mut h, 1);
    h.state_mut().app().state.find_request = true;
    h.step();
    h.step();
    h.event(egui::Event::Text("Main page 3".into()));
    let found = |h: &mut H| {
        let pdf = &h.state_mut().app().state.ui.pdf_preview;
        pdf.tab_find_state(id).expect("search open")
    };
    until(&mut h, "found", |h| found(h) == (1, 1, false));
    let before = scroll_to_page(&mut h, 8);
    let text = |h: &mut H| {
        h.state_mut()
            .app()
            .state
            .docs
            .get(&main)
            .expect("doc")
            .text
            .clone()
    };
    let at = text(&mut h).find("Some text").expect("page 1");
    edit(&mut h, &main, at..at, "Main page 3. ");
    until(&mut h, "searched again", |h| found(h).1 == 2);
    for _ in 0..20 {
        h.step();
    }
    until(&mut h, "all is drawn", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    let pdf = &h.state_mut().app().state.ui.pdf_preview;
    assert_eq!(pdf.tab_page_rect(id, 8), Some(before));
}
