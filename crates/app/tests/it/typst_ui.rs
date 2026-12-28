use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

const DOC: &str = "#set page(width: 12cm, height: 7cm, margin: 1cm)\n= Page one\nSome text on the first page.\n\nMore text here.\n#pagebreak()\n= Page two\n$ sum_(i=1)^n i = (n(n+1))/2 $\n\nA paragraph.\n#pagebreak()\n= Page three\nLast page with *bold* and _italic_.\n";

fn wait(h: &mut H, secs: u64, mut f: impl FnMut(&mut H) -> bool) -> bool {
    let t0 = Instant::now();
    loop {
        h.step();
        if f(h) {
            return true;
        }
        if t0.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn setup() -> (Fx, H) {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Doc.typ"), DOC).expect("write doc");
    let h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    (fx, h)
}

fn open_doc(h: &mut H) {
    h.get_all_by_label("Doc.typ")
        .next()
        .expect("Doc.typ in tree")
        .click();
    settle(h);
}

fn snapshot_pages(h: &mut H) -> Option<(usize, bool, usize)> {
    let st = &h.state_mut().app().state;
    let id = st.ui.typst_preview.doc_id(st.tabs.active_tab()?.id)?;
    st.typst
        .document(id)
        .map(|s| (s.pages.len(), s.ok, s.diagnostics.len()))
}

fn textures(h: &mut H) -> usize {
    let st = &h.state_mut().app().state;
    let pdf = st
        .tabs
        .active_tab()
        .map_or(0, |t| st.ui.pdf_preview.cached_page_textures(&t.path));
    st.ui.typst_preview.texture_count() + pdf
}

#[test]
fn three_pages_render_and_scroll_map() {
    let (_fx, mut h) = setup();
    let t0 = Instant::now();
    open_doc(&mut h);
    assert!(
        wait(&mut h, 60, |h| snapshot_pages(h)
            .is_some_and(|s| s.0 == 3 && s.1)),
        "three pages compiled"
    );
    let compiled = t0.elapsed();
    assert!(
        wait(&mut h, 60, |h| textures(h) >= 3),
        "visible page textures are uploaded"
    );
    eprintln!(
        "open -> compiled {compiled:?}, -> first texture {:?}",
        t0.elapsed()
    );
    shot(&mut h, "typst-01-three-pages");
    let st = &mut h.state_mut().app().state;
    let tab = st.tabs.active_tab().expect("tab");
    let map = &tab.preview_scroll.map;
    assert!(!map.is_empty());
    let n_lines = DOC.lines().count() as u32 + 1;
    let mut last = -1.0f32;
    for l in 0..=n_lines {
        let y = map.y_for_line(l as f32);
        assert!(y >= last, "monotonic at line {l}: {y} < {last}");
        last = y;
    }
    assert!(map.y_for_line(n_lines as f32) > map.y_for_line(0.0) + 100.0);
    assert!(
        tab.preview_scroll.content_h > tab.preview_scroll.viewport_h,
        "three pages scroll"
    );
}

#[test]
fn error_keeps_old_pages_and_diagnostic_click_moves_cursor() {
    let (fx, mut h) = setup();
    open_doc(&mut h);
    assert!(wait(&mut h, 60, |h| snapshot_pages(h)
        .is_some_and(|s| s.0 == 3 && s.1)
        && textures(h) >= 3));
    let path = fx.notes().join("Doc.typ");
    {
        let st = &mut h.state_mut().app().state;
        let end = st.docs.get(&path).expect("doc").text.len();
        st.commands.push(Command::ApplyEdit {
            path: path.clone(),
            range: end..end,
            insert: "\n#unknownfn(1)\n".into(),
            select: None,
        });
    }
    assert!(
        wait(&mut h, 60, |h| snapshot_pages(h)
            .is_some_and(|s| !s.1 && s.2 > 0)),
        "compile fails with a diagnostic"
    );
    settle(&mut h);
    assert_eq!(
        snapshot_pages(&mut h).map(|s| s.0),
        Some(3),
        "old pages are kept"
    );
    assert!(textures(&mut h) >= 1, "old textures still drawn");
    h.get_by_label_contains("compile failed");
    shot(&mut h, "typst-02-error-keeps-pages");
    h.get_by_label_contains("unknown variable").click();
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    let text = &st.docs.get(&path).expect("doc").text;
    let line_start = text.find("#unknownfn").expect("inserted");
    let line_end = line_start + "#unknownfn(1)".len();
    let cur = st
        .tabs
        .active_tab()
        .and_then(|t| t.cursor.clone())
        .expect("cursor");
    assert!(
        (line_start..=line_end).contains(&cur.start),
        "cursor {cur:?} not on the error line {line_start}..{line_end}"
    );
}

fn drag(h: &mut H, pts: &[egui::Pos2]) {
    use egui::{Event, Modifiers, PointerButton};
    h.event(Event::PointerMoved(pts[0]));
    h.step();
    h.event(Event::PointerButton {
        pos: pts[0],
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for p in &pts[1..] {
        h.event(Event::PointerMoved(*p));
        h.step();
    }
    let last = *pts.last().expect("points");
    h.event(Event::PointerButton {
        pos: last,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    h.step();
}

fn line(a: egui::Pos2, b: egui::Pos2, n: usize) -> Vec<egui::Pos2> {
    (0..=n)
        .map(|i| a + (b - a) * (i as f32 / n as f32))
        .collect()
}

fn open_symbols(h: &mut H) -> egui::Rect {
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetSidebarView(
            iron_sheets::state::SidebarView::Symbols,
        ));
    assert!(
        wait(h, 120, |h| h
            .state_mut()
            .app()
            .state
            .ui
            .symbols
            .recognizer_ready()),
        "recognizer built"
    );
    settle(h);
    h.state_mut()
        .app()
        .state
        .ui
        .symbols
        .canvas_rect
        .expect("canvas drawn")
}

#[test]
fn draw_plus_finds_plus() {
    let (_fx, mut h) = setup();
    open_doc(&mut h);
    let r = open_symbols(&mut h);
    let c = r.center();
    let s = r.width() * 0.3;
    drag(
        &mut h,
        &line(c - egui::vec2(s, 0.0), c + egui::vec2(s, 0.0), 12),
    );
    drag(
        &mut h,
        &line(c - egui::vec2(0.0, s), c + egui::vec2(0.0, s), 12),
    );
    let ok = wait(&mut h, 20, |h| {
        h.state_mut()
            .app()
            .state
            .ui
            .symbols
            .candidate_names()
            .iter()
            .any(|n| n == "plus")
    });
    let names = h.state_mut().app().state.ui.symbols.candidate_names();
    shot(&mut h, "typst-03-draw-plus");
    assert!(ok, "plus among candidates: {names:?}");
}

#[test]
fn draw_arrow_and_insert() {
    let (fx, mut h) = setup();
    open_doc(&mut h);
    let r = open_symbols(&mut h);
    let c = r.center();
    let s = r.width() * 0.32;
    let (l, rt) = (c - egui::vec2(s, 0.0), c + egui::vec2(s, 0.0));
    drag(&mut h, &line(l, rt, 14));
    let mut head = line(rt + egui::vec2(-s * 0.5, -s * 0.5), rt, 8);
    head.extend(line(rt, rt + egui::vec2(-s * 0.5, s * 0.5), 8));
    drag(&mut h, &head);
    let ok = wait(&mut h, 20, |h| {
        h.state_mut()
            .app()
            .state
            .ui
            .symbols
            .candidate_names()
            .iter()
            .any(|n| n == "arrow.r")
    });
    let names = h.state_mut().app().state.ui.symbols.candidate_names();
    shot(&mut h, "typst-04-draw-arrow");
    assert!(ok, "arrow.r among candidates: {names:?}");
    h.get_all_by_label("\u{2192}")
        .next()
        .expect("arrow button")
        .click();
    settle(&mut h);
    let path = fx.notes().join("Doc.typ");
    let st = &mut h.state_mut().app().state;
    let t = &st.docs.get(&path).expect("doc").text;
    assert!(
        t.contains("#sym.arrow"),
        "inserted: {:?} cands {:?}",
        &t[t.len().saturating_sub(40)..],
        st.ui.symbols.candidate_names()
    );
}

#[test]
fn search_arrow_lists_matches() {
    let (_fx, mut h) = setup();
    open_doc(&mut h);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetSidebarView(
            iron_sheets::state::SidebarView::Symbols,
        ));
    settle(&mut h);
    h.get_by_label("Search symbols by name").click();
    settle(&mut h);
    h.get_by_label("Search symbols by name").type_text("arrow");
    settle(&mut h);
    let names = h.state_mut().app().state.ui.symbols.filtered_names();
    let q = h.state_mut().app().state.ui.symbols.query.clone();
    let tail = {
        let st = &h.state_mut().app().state;
        let t = &st.docs.get(&_fx.notes().join("Doc.typ")).expect("doc").text;
        t[t.len().saturating_sub(30)..].to_string()
    };
    let q = format!("{q} / doc end {tail:?}");
    assert!(
        names.len() > 10 && names[0].contains("arrow"),
        "q={q:?} {:?}",
        &names[..names.len().min(5)]
    );
    assert!(names.iter().any(|n| n == "arrow.r"));
    shot(&mut h, "typst-05-search-arrow");
}

#[test]
fn compiling_indicator_shows_while_the_preview_is_behind() {
    let (fx, mut h) = setup();
    open_doc(&mut h);
    assert!(wait(&mut h, 60, |h| snapshot_pages(h)
        .is_some_and(|s| s.0 == 3 && s.1)
        && textures(h) >= 3));
    assert!(
        h.query_by_label("compiling...").is_none(),
        "idle preview shows no indicator"
    );
    let path = fx.notes().join("Doc.typ");
    {
        let st = &mut h.state_mut().app().state;
        let end = st.docs.get(&path).expect("doc").text.len();
        st.commands.push(Command::ApplyEdit {
            path,
            range: end..end,
            insert: "\n#range(200000).fold(0, (a, b) => a + b)\n".into(),
            select: None,
        });
    }
    assert!(
        wait(&mut h, 60, |h| h.query_by_label("compiling...").is_some()),
        "indicator while the edit is not compiled yet"
    );
    shot(&mut h, "typst-02-compiling");
    assert!(
        wait(&mut h, 60, |h| h.query_by_label("compiling...").is_none()),
        "indicator goes away when the compile is shown"
    );
}

#[test]
fn a_page_taller_than_the_texture_side_is_drawn_to_its_bottom() {
    let fx = Fx::new();
    let doc = "#set page(width: 300pt, height: 4000pt, margin: 10pt)\nTop of the page\n#place(bottom, rect(width: 100%, height: 400pt, fill: rgb(\"#d02020\")))\n";
    std::fs::write(fx.notes().join("Doc.typ"), doc).expect("write doc");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_doc(&mut h);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(
            iron_sheets_core::config::ViewMode::Preview,
        ));
    settle(&mut h);
    assert!(
        wait(&mut h, 60, |h| snapshot_pages(h)
            .is_some_and(|s| s.0 == 1 && s.1)
            && textures(h) >= 1),
        "the tall page is uploaded"
    );
    let at = h.ctx.content_rect().center();
    h.event(egui::Event::PointerMoved(at));
    for _ in 0..20 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -4000.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        h.step();
    }
    assert!(wait(&mut h, 30, |h| textures(h) >= 1));
    settle(&mut h);
    let img = {
        let _g = GPU_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        h.render().expect("render")
    };
    let red = img
        .pixels()
        .filter(|p| p[0] > 180 && p[1] < 80 && p[2] < 80)
        .count();
    assert!(
        red > 20_000,
        "the bottom of the page is drawn: {red} red pixels"
    );
    shot(&mut h, "typst_tall_page");
}

#[test]
fn the_preview_is_the_pdf_viewer_with_find_jump_and_no_blank_frame() {
    let (fx, mut h) = setup();
    open_doc(&mut h);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(
            iron_sheets_core::config::ViewMode::Preview,
        ));
    assert!(wait(&mut h, 60, |h| textures(h) >= 3), "pages shown");
    let path = fx.notes().join("Doc.typ");
    let id = h
        .state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .map(|t| t.id)
        .expect("tab");
    h.state_mut().app().state.commands.push(Command::FindInNote);
    settle(&mut h);
    h.event(egui::Event::Text("page".into()));
    assert!(
        wait(&mut h, 30, |h| h
            .state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .tab_find_state(id)
            .is_some_and(|f| f.1 >= 3 && !f.2)),
        "find runs over the compiled pages"
    );
    shot(&mut h, "typst-pdf-find");
    h.event(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    settle(&mut h);
    let page = h
        .state_mut()
        .app()
        .state
        .ui
        .pdf_preview
        .tab_page_rect(id, 0)
        .expect("page one on screen");
    let at = page.min + egui::vec2(page.width() * 0.2, page.height() * 0.2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    assert!(
        wait(&mut h, 30, |h| h
            .state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .and_then(|t| t.pending_cursor.clone().or(t.cursor.clone()))
            .is_some_and(
                |c| c.start > 0 && c.start < DOC.find("#pagebreak").unwrap_or(0)
            )),
        "a click on page one moves the cursor into its source"
    );
    h.get_by_label("Copy link to page").click();
    h.step();
    assert!(
        h.state_mut()
            .app()
            .state
            .status
            .msgs
            .iter()
            .any(|m| m.text.contains("[[Doc.typ#page=")),
        "the page link keeps the .typ extension"
    );
    h.state_mut().app().state.commands.push(Command::OpenLink {
        note: "Doc.typ".into(),
        heading: Some("page=2".into()),
        from: None,
        new_tab: false,
    });
    assert!(
        wait(&mut h, 30, |h| h
            .query_by_label("Page number")
            .and_then(|n| n.value())
            .as_deref()
            == Some("2")),
        "a page link to a .typ opens its preview at that page"
    );
    {
        let st = &mut h.state_mut().app().state;
        let end = st.docs.get(&path).expect("doc").text.len();
        st.commands.push(Command::ApplyEdit {
            path,
            range: end..end,
            insert: "\nOne more line.\n".into(),
            select: None,
        });
    }
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(5) {
        h.step();
        assert!(textures(&mut h) >= 1, "an edit never blanks the preview");
        std::thread::sleep(Duration::from_millis(5));
    }
    shot(&mut h, "typst-pdf-after-edit");
}

const MD: &str = "---\ntags: [x]\n---\n# Markdown via Typst\n\nSome *italic*, **bold**, ~~gone~~ and `code` with a [[Doc.typ|link]] and a [[Missing]] one.\nSpecial: # $5 @me <tag> a_b 1. x // not a comment /* nor this */ [x] ~ \\ end.\n\n> [!warning] Careful\n> Body of the callout.\n\n- one\n- two\n  1. nested\n- [x] done\n- [ ] open\n\n| A | B |\n|:-|-:|\n| 1 | 2 |\n\nInline $x^2$ and display:\n\n$$\n\\frac{a}{b} + \\sum_{i=1}^n i\n$$\n\n```rust\nfn main() {}\n```\n\nA note[^1].\n\n[^1]: The footnote.\n\n---\n\n![[picture.png]]\n";

#[test]
fn a_broken_formula_does_not_fail_the_markdown_preview() {
    let (fx, mut h) = setup();
    let md = fx.notes().join("Bad.md");
    std::fs::write(&md, "# Top\n\nText $foo$ and $#`$ here.\n\nTail words\n").expect("write md");
    {
        let st = &mut h.state_mut().app().state;
        st.config.md_preview_engine = iron_sheets_core::config::MdPreviewEngine::Typst;
        st.config.math_syntax = iron_sheets_core::config::MathSyntax::Typst;
        st.indexer.wait_idle(Duration::from_secs(10));
        st.commands.push(Command::OpenPath {
            path: md.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(
            iron_sheets_core::config::ViewMode::Split,
        ));
    }
    assert!(
        wait(&mut h, 60, |h| snapshot_pages(h).is_some()),
        "the note compiles"
    );
    assert!(
        snapshot_pages(&mut h).is_some_and(|s| s.1),
        "failing formulas are shown as code, the note still compiles"
    );
    assert!(
        wait(&mut h, 20, |h| h
            .state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .page_text(&md, 0)
            .is_some_and(
                |t| t.text.contains("Tail words") && t.text.contains("foo")
            )),
        "the rest of the note is on the page"
    );
}

#[test]
fn a_link_to_one_of_two_headings_on_a_line_compiles() {
    let (fx, mut h) = setup();
    let path = fx.notes().join("Two.md");
    std::fs::write(
        &path,
        "[[#A]] and [[#B|b]]\n\n<ul><li><h2>A</h2></li><li><h2>B</h2></li></ul>\n\n# A\n",
    )
    .expect("write md");
    let st = &mut h.state_mut().app().state;
    st.config.md_preview_engine = iron_sheets_core::config::MdPreviewEngine::Typst;
    st.commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(
        iron_sheets_core::config::ViewMode::Split,
    ));
    assert!(
        wait(&mut h, 60, |h| snapshot_pages(h).is_some_and(|s| s.1)),
        "compiles without errors"
    );
    wait_background_idle(&mut h);
}

#[test]
fn a_markdown_note_previews_through_typst_when_chosen() {
    let (fx, mut h) = setup();
    std::fs::write(fx.notes().join("Md.md"), MD).expect("write md");
    {
        let st = &mut h.state_mut().app().state;
        st.config.md_preview_engine = iron_sheets_core::config::MdPreviewEngine::Typst;
        st.indexer.wait_idle(Duration::from_secs(10));
        st.commands.push(Command::OpenPath {
            path: fx.notes().join("Md.md"),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(
            iron_sheets_core::config::ViewMode::Split,
        ));
    }
    assert!(
        wait(&mut h, 60, |h| snapshot_pages(h).is_some()),
        "the note compiles"
    );
    let diags: Vec<String> = {
        let st = &h.state_mut().app().state;
        let id = st
            .tabs
            .active_tab()
            .and_then(|t| st.ui.typst_preview.doc_id(t.id))
            .expect("a document");
        st.typst
            .document(id)
            .map(|s| s.diagnostics.iter().map(|d| d.message.clone()).collect())
            .unwrap_or_default()
    };
    assert!(
        snapshot_pages(&mut h).is_some_and(|s| s.1),
        "the converted note compiles without errors: {diags:?}"
    );
    assert!(wait(&mut h, 60, |h| textures(h) >= 1), "pages shown");
    let md = fx.notes().join("Md.md");
    assert!(
        wait(&mut h, 20, |h| h
            .state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .page_text(&md, 0)
            .is_some_and(|t| [
                "done",
                "open",
                "nested",
                "Careful",
                "The footnote"
            ]
            .iter()
            .all(|w| t.text.contains(w)))),
        "every block reaches the page: {:?}",
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .page_text(&md, 0)
            .map(|t| t.text.clone())
    );
    wait_background_idle(&mut h);
    shot(&mut h, "md-via-typst");
    let id = h
        .state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .map(|t| t.id)
        .expect("tab");
    let page = h
        .state_mut()
        .app()
        .state
        .ui
        .pdf_preview
        .tab_page_rect(id, 0)
        .expect("page on screen");
    let text = h
        .state_mut()
        .app()
        .state
        .ui
        .pdf_preview
        .page_text(&md, 0)
        .expect("page text");
    let word = text
        .text
        .find("Body of the callout")
        .expect("callout text on the page");
    let r = text
        .chars
        .iter()
        .find(|c| c.byte_start == word)
        .expect("glyph of the callout text")
        .rect;
    let at = iron_sheets::pdf::text::PageText::rect_to_screen(r, page, text.page_size_pt).center();
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    let callout = MD.find("> [!warning]").unwrap_or(0);
    assert!(
        wait(&mut h, 30, |h| h
            .state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .and_then(|t| t.pending_cursor.clone().or(t.cursor.clone()))
            .is_some_and(|c| c.start > callout)),
        "a click on the page moves the cursor to that block of the Markdown source"
    );
}

#[test]
fn the_export_window_offers_every_format_with_its_options() {
    let (_fx, mut h) = setup();
    open_doc(&mut h);
    h.state_mut().app().state.commands.push(Command::Export);
    settle(&mut h);
    for f in ["PDF", "PNG images", "SVG", "HTML", "Markdown", "Plain text"] {
        assert!(h.query_by_label(f).is_some(), "format {f}");
    }
    assert!(
        h.query_by_label("Page range").is_some(),
        "PDF has a page range"
    );
    h.get_by_label("PNG images").click();
    settle(&mut h);
    assert!(h.query_by_label("Resolution (ppi)").is_some());
    h.get_by_label("Page range").click();
    shot(&mut h, "typst-export-window");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(
        h.query_by_label("Plain text").is_none(),
        "Esc closes the window"
    );
}

fn click_at(h: &mut H, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

#[test]
fn an_include_written_later_and_a_change_on_disk_reach_the_open_preview() {
    let fx = Fx::new();
    let main = fx.notes().join("Main.typ");
    let part = fx.notes().join("Part.typ");
    std::fs::write(&main, "Alone\n").expect("main");
    std::fs::write(&part, "Part text\n").expect("part");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: part,
        new_tab: false,
        line: None,
    });
    st.commands.push(Command::SetViewMode(
        iron_sheets_core::config::ViewMode::Split,
    ));
    assert!(
        wait(&mut h, 60, |h| snapshot_pages(h) == Some((1, true, 0))),
        "previewed alone"
    );
    let save = |h: &mut H, text: &str| {
        std::fs::write(&main, text).expect("write main");
        h.state_mut().app().state.indexer.file_changed(main.clone());
    };
    save(&mut h, "One\n#pagebreak()\n#include \"Part.typ\"\n");
    assert!(
        wait(&mut h, 30, |h| snapshot_pages(h) == Some((2, true, 0))),
        "the file that includes it now is the document: {:?}",
        snapshot_pages(&mut h)
    );
    settle(&mut h);
    save(
        &mut h,
        "One\n#pagebreak()\nTwo\n#pagebreak()\n#include \"Part.typ\"\n",
    );
    assert!(
        wait(&mut h, 30, |h| snapshot_pages(h) == Some((3, true, 0))),
        "a change on disk compiles again: {:?}",
        snapshot_pages(&mut h)
    );
}

#[test]
fn a_click_jumps_into_included_files_and_leaves_the_focus_alone() {
    let fx = Fx::new();
    let main = fx.notes().join("Main.typ");
    let chapter = fx.notes().join("Chapter.typ");
    std::fs::write(
        &main,
        "#set page(width: 12cm, height: 7cm, margin: 1cm)\nIntro text on page one.\n#pagebreak()\n#include \"Chapter.typ\"\n",
    )
    .expect("write main");
    std::fs::write(
        &chapter,
        "Chapter text on page two.\n\nMore chapter text.\n",
    )
    .expect("write chapter");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: main.clone(),
            new_tab: false,
            line: None,
        });
        st.commands.push(Command::SetViewMode(
            iron_sheets_core::config::ViewMode::Split,
        ));
    }
    assert!(
        wait(&mut h, 60, |h| snapshot_pages(h)
            .is_some_and(|s| s.0 == 2 && s.1)
            && textures(h) >= 2),
        "two pages compiled and shown"
    );
    settle(&mut h);
    let id = h
        .state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .map(|t| t.id)
        .expect("tab");
    let page = |h: &mut H, n: usize| {
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .tab_page_rect(id, n)
            .expect("page on screen")
    };
    let one = page(&mut h, 0);
    click_at(
        &mut h,
        one.min + egui::vec2(one.width() * 0.3, one.height() * 0.18),
    );
    let intro = "#set page(width: 12cm, height: 7cm, margin: 1cm)\n".len();
    assert!(
        wait(&mut h, 30, |h| h
            .state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .and_then(|t| t.cursor.clone())
            .is_some_and(|c| c.start > intro && c.start < intro + 24)),
        "a click on page one places the caret on the intro line"
    );
    h.step();
    shot(&mut h, "typst-jump-flash");
    settle(&mut h);
    assert!(
        h.ctx.memory(egui::Memory::focused).is_none(),
        "the jump moves the caret without taking the focus from the preview"
    );
    let two = page(&mut h, 1);
    click_at(
        &mut h,
        two.min + egui::vec2(two.width() * 0.3, two.height() * 0.18),
    );
    assert!(
        wait(&mut h, 30, |h| h
            .state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .is_some_and(|t| t.path == chapter)),
        "a click on included text opens the included file"
    );
    settle(&mut h);
    let st = &h.state_mut().app().state;
    let t = st.tabs.active_tab().expect("tab");
    let at = t
        .cursor
        .clone()
        .or(t.pending_cursor.clone())
        .expect("caret");
    assert_eq!(
        at.start, 0,
        "the caret is on the clicked line of the included file"
    );
    assert!(
        st.tabs.tabs.iter().any(|t| t.path == main),
        "the main file stays open in its own tab"
    );
}

#[test]
fn image_sizes_reach_the_typst_pages_and_the_preview() {
    let (fx, mut h) = setup();
    let md = fx.notes().join("Sized.md");
    image::RgbaImage::from_fn(200, 100, |x, y| {
        image::Rgba([(x % 200) as u8, (y * 2) as u8, 90, 255])
    })
    .save(fx.notes().join("picture.png"))
    .expect("save png");
    std::fs::write(
        &md,
        "![[picture.png|3000x300]]\n\n![[picture.png|60]]\n\nx <img src=\"picture.png\" height=\"30\"> y <img src=\"picture.png\" width=\"40%\"> z\n\nTail\n",
    )
    .expect("write md");
    st_open(
        &mut h,
        &md,
        iron_sheets_core::config::MdPreviewEngine::Typst,
    );
    assert!(
        wait(&mut h, 60, |h| snapshot_pages(h).is_some_and(|s| s.1)),
        "the note compiles"
    );
    assert!(wait(&mut h, 60, |h| textures(h) >= 1), "pages shown");
    shot(&mut h, "def2-image-sizes-typst");
    st_open(
        &mut h,
        &md,
        iron_sheets_core::config::MdPreviewEngine::Builtin,
    );
    settle(&mut h);
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(1) {
        h.step();
    }
    shot(&mut h, "def2-image-sizes-builtin");
}

fn st_open(h: &mut H, path: &std::path::Path, engine: iron_sheets_core::config::MdPreviewEngine) {
    let st = &mut h.state_mut().app().state;
    st.config.md_preview_engine = engine;
    st.indexer.wait_idle(Duration::from_secs(10));
    st.commands.push(Command::OpenPath {
        path: path.to_path_buf(),
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(
        iron_sheets_core::config::ViewMode::Split,
    ));
}
