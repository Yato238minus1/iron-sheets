use crate::common::*;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::scrollsync::Part;
use iron_sheets::state::AppState;
use iron_sheets_core::config::{SyncAlign, ViewMode};
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = egui_kittest::Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn thesis() -> String {
    let mut s =
        "#set page(width: 300pt, height: 220pt, margin: 30pt, header: context {\n".to_string();
    s.push_str("  query(selector(heading).before(here())).last(default: [Thesis])\n})\n");
    for i in 0..30 {
        s.push_str(&format!("#let setting{i} = {i}\n"));
    }
    s.push_str("#outline()\n#pagebreak()\n= Start\nThe introduction.\n\n#include \"ch.typ\"\n\n");
    for i in 0..20 {
        s.push_str(&format!("= Section {i}\n\nText of section {i}.\n\n"));
        s.push_str(&format!(
            "#figure(rect(height: 50pt)[F{i}], placement: top, caption: [Figure {i}])\n\n"
        ));
        s.push_str(&format!("{}\n\n", "One long line of the text. ".repeat(30)));
    }
    s.push_str("#include \"ch.typ\"\n");
    s
}

fn chapter(rows: usize) -> String {
    (0..rows).map(|i| format!("Chapter row {i}.\n\n")).collect()
}

fn open(text: &str) -> (Fx, H, PathBuf) {
    open_one(text, &chapter(40), "thesis.typ")
}

fn open_one(text: &str, ch: &str, name: &str) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let p = fx.notes().join(name);
    std::fs::write(fx.notes().join("thesis.typ"), text).expect("write");
    std::fs::write(fx.notes().join("ch.typ"), ch).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    let mode = Command::SetViewMode(ViewMode::Split);
    st(&mut h).commands.push(mode);
    rest(&mut h);
    (fx, h, p)
}

fn compiled(s: &AppState) -> bool {
    let Some(tab) = s.tabs.active_tab() else {
        return false;
    };
    if s.typst.warming().is_some() || s.typst.compiles_pending() > 0 {
        return false;
    }
    s.ui.typst_preview.up_to_date(tab.id, &s.docs, &s.typst) && !tab.preview_scroll.map.is_empty()
}

fn rest(h: &mut H) {
    let t = Instant::now();
    let (mut quiet, mut last) = (0, (0.0, 0.0));
    while quiet < 25 {
        h.step();
        let now = at(h);
        let still = compiled(st(h)) && now == last && background_work(h).is_empty();
        quiet = if still { quiet + 1 } else { 0 };
        last = now;
        assert!(t.elapsed() < Duration::from_secs(60), "never rests");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn at(h: &mut H) -> (f32, f32) {
    let t = st(h).tabs.active_tab().expect("tab");
    (t.editor_scroll.shown, t.preview_scroll.shown)
}

fn range(h: &mut H) -> (f32, f32) {
    let t = st(h).tabs.active_tab().expect("tab");
    (t.editor_scroll.max_offset(), t.preview_scroll.max_offset())
}

fn ends(h: &mut H) -> [(f32, f32); 2] {
    let (e, p) = range(h);
    let t = st(h).tabs.active_tab().expect("tab");
    let s = &t.preview_scroll;
    match s.part {
        Part::Between(from, to) => {
            let top = from.min(p);
            [(0.0, top), (e, (to - s.viewport_h).clamp(top, p))]
        }
        _ => [(0.0, 0.0), (e, p)],
    }
}

fn wheel(h: &mut H, over_editor: bool, by: f32) {
    let size = h.ctx.content_rect().size();
    let x = if over_editor { 0.45 } else { 0.8 };
    wheel_at(h, egui::pos2(size.x * x, size.y * 0.5), by);
}

fn wheel_at(h: &mut H, to: egui::Pos2, by: f32) {
    h.event(egui::Event::PointerMoved(to));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -by),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
}

fn put_caret(h: &mut H, at: usize) {
    let tab = st(h).tabs.active_tab_mut().expect("tab");
    tab.pending_cursor = Some(at..at);
    rest(h);
}

fn y_of(h: &mut H, line: usize) -> f32 {
    let t = st(h).tabs.active_tab().expect("tab");
    t.preview_scroll.map.y_for_line(line as f32) - t.preview_scroll.shown
}

fn line_of(text: &str, what: &str) -> usize {
    text[..text.find(what).expect("in the text")]
        .matches('\n')
        .count()
}

fn scroll_through(h: &mut H, over_editor: bool, down: bool, step: f32) -> f32 {
    scroll_while(h, over_editor, down, step, |_, _| ())
}

fn scroll_while(
    h: &mut H,
    over_editor: bool,
    down: bool,
    step: f32,
    mut meanwhile: impl FnMut(&mut H, usize),
) -> f32 {
    let by = if down { step } else { -step };
    let name = format!("editor {over_editor}, down {down}");
    let (mut last, mut still) = (at(h), 0);
    let (mut frames, mut worst) = (0, 0.0f32);
    while still < 12 {
        meanwhile(h, frames);
        wheel(h, over_editor, by);
        let now = at(h);
        let (e, p) = (now.0 - last.0, now.1 - last.1);
        let back = if down { e.min(p) } else { -e.max(p) };
        assert!(back > -1.0, "{name}: goes back, {last:?} -> {now:?}");
        let (own, other) = if over_editor { (e, p) } else { (p, e) };
        worst = worst.max(other.abs() / own.abs().max(step));
        still = if now == last { still + 1 } else { 0 };
        last = now;
        frames += 1;
        assert!(frames < 20_000, "{name}: never ends");
    }
    let end = ends(h)[usize::from(down)];
    assert!(
        (last.0 - end.0).abs() < 1.5 && (last.1 - end.1).abs() < 1.5,
        "{name}: both reach the end {end:?}, not {last:?}"
    );
    worst
}

#[test]
fn both_panes_scroll_a_whole_project_without_going_back() {
    let (_fx, mut h, _) = open(&thesis());
    for over_editor in [true, false] {
        for down in [true, false] {
            scroll_through(&mut h, over_editor, down, 24.0);
        }
    }
}

fn pages(chapter: bool) -> String {
    let mut s = "#set page(width: 300pt, height: 220pt, margin: 30pt)\n".to_string();
    for i in 0..60 {
        s.push_str(&format!("Paragraph {i} of the first part.\n\n"));
    }
    if chapter {
        s.push_str("#include \"ch.typ\"\n\n");
    }
    for i in 0..60 {
        s.push_str(&format!("Paragraph {i} of the last part.\n\n"));
    }
    s
}

#[test]
fn small_steps_move_the_other_pane_in_small_steps() {
    let (_fx, mut h, _) = open(&pages(false));
    for over_editor in [true, false] {
        for down in [true, false] {
            let worst = scroll_through(&mut h, over_editor, down, 6.0);
            println!("editor {over_editor}, down {down}: {worst} times as far");
            let most = if over_editor { 10.0 } else { 5.0 };
            assert!(worst < most, "editor {over_editor}, down {down}: {worst}");
        }
    }
}

#[test]
fn pages_that_an_edit_adds_are_synced_too() {
    let (_fx, mut h, p) = open(&pages(false));
    let more: String = (0..200).map(|i| format!("Added {i}.\n\n")).collect();
    let d = st(&mut h).docs.get_mut(&p).expect("doc");
    let end = d.text.len();
    assert!(d.apply_edit(end..end, &more));
    let last = d.text.matches('\n').count() - 2;
    rest(&mut h);
    let map = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .preview_scroll
        .map
        .clone();
    let max = range(&mut h).1;
    let y = map.y_for_line(last as f32);
    assert!(
        y > max,
        "the last line is at {y}, the last screen starts at {max}"
    );
}

#[test]
fn a_compile_that_ends_while_scrolling_past_an_include_moves_nothing_else() {
    let (_fx, mut h, p) = open(&pages(true));
    for over_editor in [true, false] {
        for down in [true, false] {
            let version = |h: &mut H| {
                let s = st(h);
                let id = s.tabs.active_tab().map(|t| t.id).expect("tab");
                let id = s.ui.typst_preview.doc_id(id).expect("doc");
                s.typst.document(id).map(|d| d.version).unwrap_or_default()
            };
            let before = version(&mut h);
            let mut ended = None;
            let worst = scroll_while(&mut h, over_editor, down, 6.0, |h, frame| {
                if frame == 200 {
                    let d = st(h).docs.get_mut(&p).expect("doc");
                    let at = d.text.len();
                    assert!(d.apply_edit(at..at, "Words at the far end.\n\n"));
                }
                if frame > 200 && ended.is_none() {
                    std::thread::sleep(Duration::from_millis(4));
                    ended = (version(h) > before).then_some(frame);
                }
            });
            println!(
                "editor {over_editor}, down {down}: {worst} times as far, compiled at {ended:?}"
            );
            assert!(ended.is_some(), "the compile ended while scrolling");
            let most = if over_editor { 150.0 } else { 5.0 };
            assert!(worst < most, "editor {over_editor}, down {down}: {worst}");
        }
    }
}

#[cfg(feature = "pdf-view")]
fn first_page(h: &mut H) -> egui::Rect {
    let s = st(h);
    let tab = s.tabs.active_tab().expect("tab").id;
    s.ui.pdf_preview.tab_page_rect(tab, 0).expect("painted")
}

#[cfg(feature = "pdf-view")]
fn clicked_line(h: &mut H, text: &str, pos: egui::Pos2) -> usize {
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(pos));
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    let t = Instant::now();
    let head = loop {
        rest(h);
        let head = st(h).tabs.active_tab().expect("tab").sel.primary().head;
        if head > 0 {
            break head;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "the click answers");
    };
    text[..head].matches('\n').count()
}

#[test]
fn the_same_line_is_at_the_top_of_both_panes() {
    let text = thesis();
    let (_fx, mut h, _) = open(&text);
    #[cfg(feature = "pdf-view")]
    let page = first_page(&mut h);
    for what in ["= Section 3\n", "= Section 9\n", "= Section 12\n"] {
        let line = line_of(&text, what);
        let t = st(&mut h).tabs.active_tab_mut().expect("tab");
        let y = t.editor_scroll.map.y_for_line(line as f32);
        t.editor_scroll.force = Some(y - 8.0);
        t.preview_scroll.follow = None;
        rest(&mut h);
        wheel(&mut h, true, 8.0);
        rest(&mut h);
        let off = y_of(&mut h, line);
        assert!(off.abs() < 30.0, "{what:?} is {off} px from the top");
        shot(&mut h, "typst-sync-section-12");
        #[cfg(feature = "pdf-view")]
        {
            let clicked = {
                let x = page.left() + page.width() * 0.15;
                clicked_line(&mut h, &text, egui::pos2(x, page.top() + off))
            };
            assert!(
                (line..=line + 2).contains(&clicked),
                "the page shows line {clicked} at the top, not {line}"
            );
            put_caret(&mut h, 0);
        }
    }
}

#[test]
fn the_preview_follows_the_caret_and_stays_there() {
    let text = "#set page(width: 300pt, height: 220pt, margin: 30pt)\n".to_string()
        + &(0..12)
            .map(|i| format!("Page {i} text.\n#pagebreak()\n"))
            .collect::<String>()
        + "The end.\n";
    let (_fx, mut h, _) = open(&text);
    let (e0, p0) = at(&mut h);
    assert_eq!(p0, 0.0);
    let line = line_of(&text, "Page 7");
    put_caret(&mut h, text.find("Page 7").expect("page 7") + 2);
    let (e1, p1) = at(&mut h);
    assert_eq!(e1, e0, "the whole file is in view");
    let y = y_of(&mut h, line);
    let view = st(&mut h)
        .tabs
        .active_tab()
        .map(|t| t.preview_scroll.viewport_h);
    assert!(
        p1 > 100.0 && y > 0.0 && Some(y) < view,
        "page 7 shows: offset {p1}, line at {y}"
    );
    put_caret(&mut h, text.find("Page 7").expect("page 7") + 4);
    assert_eq!(
        at(&mut h).1,
        p1,
        "a caret move inside the view moves nothing"
    );
    shot(&mut h, "typst-sync-caret");
}

#[test]
fn typing_moves_no_line_of_the_preview_even_while_it_does_not_compile() {
    let text = thesis();
    let (_fx, mut h, p) = open(&text);
    let what = "= Section 9\n";
    put_caret(&mut h, text.find(what).expect("section") + what.len());
    let line = line_of(&text, what);
    let start = y_of(&mut h, line);
    let insert = |h: &mut H, t: &str| {
        let s = st(h);
        let tab = s.tabs.active_tab().expect("tab");
        let at = tab.sel.primary().head;
        s.commands.push(Command::ApplyEdit {
            path: p.clone(),
            range: at..at,
            insert: t.into(),
            select: Some(at + t.len()..at + t.len()),
        });
        let mut worst = 0.0f32;
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(700) {
            h.step();
            worst = worst.max((y_of(h, line) - start).abs());
            std::thread::sleep(Duration::from_millis(5));
        }
        worst
    };
    for t in ["\n\nNew text.\n\n", "$x + \n\n", "\n\n\n", "y$\n\n"] {
        let moved = insert(&mut h, t);
        assert!(moved < 3.0, "after {t:?} the heading moved {moved} px");
    }
    rest(&mut h);
    let s = st(&mut h);
    let id = s.tabs.active_tab().map(|t| t.id).expect("tab");
    let id = s.ui.typst_preview.doc_id(id).expect("doc");
    assert!(s.typst.document(id).is_some_and(|d| d.ok));
}

#[test]
fn the_sync_button_couples_and_uncouples_a_typst_note() {
    let (_fx, mut h, _) = open(&thesis());
    h.get_by_label("Sync").click();
    rest(&mut h);
    let (e0, p0) = at(&mut h);
    wheel(&mut h, true, 900.0);
    rest(&mut h);
    let (e1, p1) = at(&mut h);
    assert!(e1 > e0 + 300.0 && p1 == p0, "{e0} {p0} -> {e1} {p1}");
    h.get_by_label("Sync").click();
    rest(&mut h);
    let (e2, p2) = at(&mut h);
    assert!(e2 == e1 && p2 > p1, "the preview comes to the editor");
}

#[test]
fn a_settled_typst_note_asks_for_no_frame() {
    let (_fx, mut h, _) = open(&pages(false));
    st(&mut h).config.animations = true;
    h.ctx.all_styles_mut(|s| s.animation_time = 0.1);
    h.ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    rest(&mut h);
    let views = &h.output().viewport_output;
    let next = views.values().map(|v| v.repaint_delay).min();
    assert!(
        next >= Some(Duration::from_secs(1)),
        "{next:?}: {:?}",
        h.ctx.repaint_causes()
    );
}

fn settled_note_is_quiet(h: &mut H, what: &str) {
    h.ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    rest(h);
    let views = &h.output().viewport_output;
    let next = views.values().map(|v| v.repaint_delay).min();
    assert!(
        next >= Some(Duration::from_secs(1)),
        "{what}: {next:?}: {:?}",
        h.ctx.repaint_causes()
    );
}

#[test]
fn a_note_at_its_end_asks_for_no_frame_with_any_alignment() {
    for align in [SyncAlign::Top, SyncAlign::Bottom, SyncAlign::Caret] {
        let (_fx, mut h, _) = open(&pages(false));
        st(&mut h).config.sync_align = align;
        for by in [700.0, 90_000.0] {
            wheel(&mut h, true, by);
            for _ in 0..200 {
                h.step();
            }
            settled_note_is_quiet(&mut h, &format!("{align:?} after {by}"));
        }
        let (e, p) = at(&mut h);
        let (max_e, max_p) = range(&mut h);
        assert!((e - max_e).abs() < 1.5, "{align:?}: {e} of {max_e}");
        assert!(max_p - p < 700.0, "{align:?}: {p} of {max_p}");
    }
}

#[test]
fn a_chapter_scrolls_from_its_first_to_its_last_place_in_the_book() {
    for align in [SyncAlign::Top, SyncAlign::Bottom] {
        let (_fx, mut h, _) = open_one(&pages(true), &chapter(150), "ch.typ");
        st(&mut h).config.sync_align = align;
        rest(&mut h);
        let [(_, top), (_, end)] = ends(&mut h);
        let (_, max) = range(&mut h);
        assert!(top > 500.0 && end > top + 500.0 && end + 500.0 < max);
        assert!(
            (at(&mut h).1 - top).abs() < 1.5,
            "the chapter shows at once: {} of {top}",
            at(&mut h).1
        );
        for down in [true, false] {
            let worst = scroll_while(&mut h, true, down, 24.0, |h, _| {
                let p = at(h).1;
                assert!(p > top - 1.5 && p < end + 1.5, "{p} leaves {top}..{end}");
            });
            println!("{align:?}, down {down}: {worst} times as far");
        }
        shot(&mut h, "typst-sync-chapter-top");
        wheel(&mut h, false, 200.0);
        rest(&mut h);
        assert!(at(&mut h).0 > 0.0, "the preview takes the editor along");
        wheel(&mut h, false, 90_000.0);
        rest(&mut h);
        let (e, p) = at(&mut h);
        let (max_e, max_p) = range(&mut h);
        assert!(
            (e - max_e).abs() < 1.5 && (p - max_p).abs() < 1.5,
            "the book scrolls on past the chapter: {e} {p}"
        );
    }
}

#[test]
fn a_short_chapter_stays_on_the_screen() {
    let long = format!("{}{}", "// a remark\n".repeat(200), chapter(3));
    let (_fx, mut h, _) = open_one(&pages(true), &long, "ch.typ");
    let [(_, top), (_, end)] = ends(&mut h);
    assert_eq!(top, end);
    for down in [true, false] {
        scroll_while(&mut h, true, down, 24.0, |h, _| {
            assert!((at(h).1 - top).abs() < 1.5, "{} not {top}", at(h).1);
        });
    }
}

#[test]
fn an_error_in_another_file_leaves_a_chapter_where_it_is() {
    let (fx, mut h, p) = open_one(&pages(true), &chapter(150), "ch.typ");
    wheel(&mut h, true, 600.0);
    rest(&mut h);
    let before = (at(&mut h), ends(&mut h));
    let main = fx.notes().join("thesis.typ");
    std::fs::write(&main, pages(true) + "#nosuchfunction()\n").expect("write");
    let d = st(&mut h).docs.get_mut(&p).expect("doc");
    let end = d.text.len();
    assert!(d.apply_edit(end..end, "// x\n"));
    let t = Instant::now();
    loop {
        rest(&mut h);
        let s = st(&mut h);
        let id = s.tabs.active_tab().map(|t| t.id).expect("tab");
        let id = s.ui.typst_preview.doc_id(id).expect("doc");
        if s.typst.document(id).is_some_and(|d| !d.ok) {
            break;
        }
        s.indexer.file_changed(main.clone());
        assert!(t.elapsed() < Duration::from_secs(30), "the error arrives");
    }
    let now = at(&mut h);
    assert!((now.1 - before.0.1).abs() < 1.5, "{now:?}, not {before:?}");
    assert_eq!(ends(&mut h)[0], before.1[0]);
    for down in [true, false] {
        scroll_through(&mut h, true, down, 24.0);
    }
}

#[test]
fn a_chapter_included_twice_follows_the_copy_on_the_screen() {
    let text = pages(true) + "#include \"ch.typ\"\n\n" + &"Last words.\n\n".repeat(60);
    let (_fx, mut h, _) = open_one(&text, &chapter(100), "ch.typ");
    let [(_, first), (_, first_end)] = ends(&mut h);
    assert!((at(&mut h).1 - first).abs() < 1.5, "opens with the first");
    let mut second = first;
    for _ in 0..4000 {
        wheel(&mut h, false, 40.0);
        second = ends(&mut h)[0].1;
        if second > first_end {
            break;
        }
    }
    assert!(second > first_end, "the second copy takes over");
    rest(&mut h);
    wheel(&mut h, false, 700.0);
    rest(&mut h);
    let [(_, top), (_, end)] = ends(&mut h);
    for down in [true, false] {
        scroll_while(&mut h, true, down, 24.0, |h, _| {
            let p = at(h).1;
            assert!(p > top - 1.5 && p < end + 1.5, "{p} leaves {top}..{end}");
        });
    }
    assert_eq!(top, second);
}

#[test]
fn a_compile_that_adds_pages_above_keeps_the_text_in_view_while_scrolling() {
    let (_fx, mut h, p) = open(&pages(false));
    for _ in 0..40 {
        wheel(&mut h, true, 40.0);
    }
    rest(&mut h);
    let total = range(&mut h).1;
    let more: String = "Words above.\n\n".repeat(80);
    let mut grew = None;
    let line = |h: &mut H| {
        let t = st(h).tabs.active_tab().expect("tab");
        let (e, p) = (&t.editor_scroll, &t.preview_scroll);
        let (el, pl) = (e.map.line_for_y(e.shown), p.map.line_for_y(p.shown));
        (el - pl).abs()
    };
    let start = pages(false).find("Paragraph 0").expect("start");
    let d = st(&mut h).docs.get_mut(&p).expect("doc");
    assert!(d.apply_edit(start..start, &more));
    for frame in 0..1500 {
        wheel(&mut h, true, 3.0);
        std::thread::sleep(Duration::from_millis(2));
        if grew.is_none() && range(&mut h).1 > total + 500.0 {
            grew = Some(frame);
        }
        let end = range(&mut h).0;
        if grew.is_some_and(|g| frame > g + 60) || at(&mut h).0 > end - 900.0 {
            break;
        }
        if grew.is_some() {
            let off = line(&mut h);
            assert!(off < 6.0, "frame {frame}: {off} lines apart");
        }
    }
    assert!(grew.is_some(), "the compile ended while scrolling");
}

#[test]
fn the_preview_moves_again_when_the_wheel_turns_after_a_click_in_it() {
    let (_fx, mut h, _) = open(&pages(false));
    wheel(&mut h, true, 700.0);
    rest(&mut h);
    let size = h.ctx.content_rect().size();
    let pos = egui::pos2(size.x * 0.75, size.y * 0.5);
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(pos));
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    let head = |h: &mut H| st(h).tabs.active_tab().expect("tab").sel.primary().head;
    let t = Instant::now();
    while head(&mut h) == 0 {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        assert!(t.elapsed() < Duration::from_secs(20), "the click answers");
    }
    let before = at(&mut h);
    for _ in 0..10 {
        wheel(&mut h, true, 40.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    let now = at(&mut h);
    assert!(now.0 > before.0 + 100.0, "{before:?} -> {now:?}");
    assert!(now.1 > before.1 + 30.0, "{before:?} -> {now:?}");
}

#[test]
fn the_caret_shows_when_its_text_moves_to_a_page_that_is_new() {
    let head = "#set page(width: 300pt, height: 220pt, margin: 30pt)\nStart.\n\nHere.\n";
    let text = head.to_string() + &"// a remark\n".repeat(300);
    let (_fx, mut h, p) = open(&text);
    let caret = head.find("Here").expect("here") + 4;
    put_caret(&mut h, caret);
    let more = "\n#pagebreak()\n".repeat(9) + "New page.";
    let to = caret + more.len();
    st(&mut h).commands.push(Command::ApplyEdit {
        path: p,
        range: caret..caret,
        insert: more,
        select: Some(to..to),
    });
    rest(&mut h);
    let (_, now) = at(&mut h);
    let max = range(&mut h).1;
    assert!(max > 1000.0 && now > max - 700.0, "{now} of {max}");
}

fn also_open(h: &mut H, path: PathBuf) -> u64 {
    st(h).commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    settle(h);
    st(h).commands.push(Command::SetViewMode(ViewMode::Split));
    rest(h);
    st(h).tabs.active_tab().expect("tab").id
}

fn edit(h: &mut H, path: &std::path::Path, what: &str, new: &str) {
    let d = st(h).docs.get_mut(path).expect("doc");
    let at = d.text.find(what).expect("in the text");
    assert!(d.apply_edit(at..at + what.len(), new));
    rest(h);
}

fn wheel_in(h: &mut H, tab: u64, by: f32) {
    let pane = st(h).ui.dock.group_rect(tab).expect("pane");
    let to = pane.left_center() + egui::vec2(pane.width() * 0.2, 0.0);
    wheel_at(h, to, by);
    rest(h);
}

fn stays_at(h: &mut H, y: f32, what: &str) {
    let now = at(h).1;
    assert!(
        (now - y).abs() < 1.5,
        "{what}: the preview went from {y} to {now}"
    );
}

#[test]
fn an_imported_file_leaves_the_preview_where_it_is() {
    let template = "#let conf(doc) = {\n  set page(width: 300pt, height: 220pt, margin: 30pt, header: [My thesis])\n  doc\n}\n#let note(b) = [*Note:* #b]\n".to_string()
        + &"// a remark\n".repeat(150);
    let text = "#import \"ch.typ\": conf, note\n#show: conf\n".to_string()
        + &(0..150)
            .map(|i| format!("Paragraph {i}. #note[{i}]\n\n"))
            .collect::<String>();
    let (fx, mut h, _) = open_one(&text, &template, "thesis.typ");
    let path = fx.notes().join("ch.typ");
    also_open(&mut h, path.clone());
    assert_eq!(
        st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .preview_scroll
            .part,
        Part::Nowhere
    );
    wheel(&mut h, false, 2000.0);
    rest(&mut h);
    let (e, y) = at(&mut h);
    assert!(y > 1000.0 && e == 0.0, "{e} {y}");
    for by in [300.0, 90_000.0, -90_000.0] {
        wheel(&mut h, true, by);
        rest(&mut h);
        stays_at(&mut h, y, "wheel");
    }
    for at in [60, template.len() / 2] {
        put_caret(&mut h, at);
        stays_at(&mut h, y, "caret");
    }
    edit(&mut h, &path, "*Note:*", "*Hint:*");
    stays_at(&mut h, y, "compile");
}

#[test]
fn a_chapter_that_is_taken_out_leaves_the_preview_where_it_is() {
    let (fx, mut h, p) = open_one(&pages(true), &chapter(150), "ch.typ");
    let main = fx.notes().join("thesis.typ");
    let chapter_tab = st(&mut h).tabs.active_tab().expect("tab").id;
    let main_tab = also_open(&mut h, main.clone());
    let show = |h: &mut H, tab: u64| {
        let i = st(h).tabs.tabs.iter().position(|t| t.id == tab);
        st(h).commands.push(Command::ActivateTab(i.expect("tab")));
        rest(h);
    };
    show(&mut h, chapter_tab);
    let part = |h: &mut H| st(h).tabs.active_tab().expect("tab").preview_scroll.part;
    for lines in [600.0, 0.0] {
        wheel(&mut h, true, if lines > 0.0 { -90_000.0 } else { 90_000.0 });
        rest(&mut h);
        wheel(&mut h, true, if lines > 0.0 { lines } else { -90_000.0 });
        rest(&mut h);
        let y = at(&mut h).1;
        assert!(y > 500.0);
        show(&mut h, main_tab);
        edit(&mut h, &main, "#include", "// #include");
        show(&mut h, chapter_tab);
        assert_eq!(part(&mut h), Part::Nowhere);
        let left = y.min(range(&mut h).1);
        stays_at(&mut h, left, "the include is a remark");
        show(&mut h, main_tab);
        edit(&mut h, &main, "// #include", "#include");
        show(&mut h, chapter_tab);
        stays_at(&mut h, y, "it is back");
        wheel(&mut h, true, if lines > 0.0 { -90_000.0 } else { 90_000.0 });
        rest(&mut h);
        wheel(&mut h, true, if lines > 0.0 { lines } else { -90_000.0 });
        rest(&mut h);
        let top = ends(&mut h)[0].1;
        let all = st(&mut h).docs.get(&p).expect("doc").text.clone();
        edit(&mut h, &p, &all, "// nothing\n");
        assert_eq!(part(&mut h), Part::Nowhere);
        let (now, max) = (at(&mut h).1, range(&mut h).1);
        assert!(
            now > top.min(max) - 1.5 && now < y + 1.5,
            "the chapter was at {top}, the preview went from {y} to {now}"
        );
        edit(&mut h, &p, "// nothing\n", &all);
        let t = Instant::now();
        while !matches!(part(&mut h), Part::Between(..)) {
            h.step();
            std::thread::sleep(Duration::from_millis(5));
            assert!(t.elapsed() < Duration::from_secs(20), "the text is back");
        }
    }
}

#[cfg(feature = "pdf-view")]
#[test]
fn a_jump_into_the_second_copy_takes_the_editor_to_the_line_it_shows() {
    let text = pages(true) + "#include \"ch.typ\"\n\n" + &"Last words.\n\n".repeat(60);
    let (_fx, mut h, _) = open_one(&text, &chapter(150), "ch.typ");
    let first_end = ends(&mut h)[1].1;
    let s = st(&mut h);
    let tab = s.tabs.active_tab().expect("tab");
    let id = s.ui.typst_preview.doc_id(tab.id).expect("doc");
    let snap = s.typst.document(id).expect("compiled");
    let copy = &snap.files[&tab.path][1];
    let page = copy[copy.len() / 2].page as usize + 1;
    h.get_by_label("Page number").click();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Page number").type_text(&page.to_string());
    h.key_press(egui::Key::Enter);
    rest(&mut h);
    let (e, p) = at(&mut h);
    let [(_, top), (max, end)] = ends(&mut h);
    assert!(
        top > first_end && p > top && p < end,
        "page {page}: {p} in {top}..{end}"
    );
    assert!(e > 100.0 && e < max - 100.0, "{e} of {max}");
    let t = st(&mut h).tabs.active_tab().expect("tab");
    let line = t.editor_scroll.map.line_for_y(e);
    let shown = t.preview_scroll.map.line_for_y(p);
    assert!(
        (line - shown).abs() < 8.0,
        "line {line}, page shows {shown}"
    );
}

#[cfg(feature = "pdf-view")]
#[test]
fn a_jump_before_the_new_pages_are_in_takes_the_editor_along_once_they_are() {
    let text = pages(true) + "#include \"ch.typ\"\n\nLast words.\n";
    let (fx, mut h, _) = open_one(&text, &chapter(150), "ch.typ");
    let first_page = |h: &mut H| {
        let s = st(h);
        let tab = s.tabs.active_tab().expect("tab");
        let id = s.ui.typst_preview.doc_id(tab.id).expect("doc");
        let snap = s.typst.document(id).expect("compiled");
        (snap.files[&tab.path][1][0].page, snap.pages.len())
    };
    let (copy, count) = first_page(&mut h);
    h.get_by_label("Page number").click();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Page number").type_text(&count.to_string());
    h.step();
    let more = text.replacen('\n', &("\n".to_owned() + &"#pagebreak()\n".repeat(9)), 1);
    std::fs::write(fx.notes().join("thesis.typ"), more).expect("write");
    for _ in wait_frames() {
        if first_page(&mut h).0 != copy {
            break;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    h.key_press(egui::Key::Enter);
    rest(&mut h);
    let (e, p) = at(&mut h);
    let t = st(&mut h).tabs.active_tab().expect("tab");
    let line = t.editor_scroll.map.line_for_y(e);
    let shown = t.preview_scroll.map.line_for_y(p);
    assert!(
        (line - shown).abs() < 12.0,
        "line {line}, page shows {shown}"
    );
}

#[test]
fn typing_after_a_scroll_in_the_preview_leaves_the_text_where_it_is() {
    let text = pages(false);
    let (_fx, mut h, p) = open(&text);
    put_caret(&mut h, text.len() - 1);
    let at_line = text.find("Paragraph 56 of the last").expect("line");
    put_caret(&mut h, at_line);
    wheel(&mut h, false, -20.0);
    rest(&mut h);
    let before = at(&mut h).0;
    for new in ["New words.", "More words."] {
        h.key_press(egui::Key::Enter);
        h.key_press(egui::Key::Enter);
        h.event(egui::Event::Text(new.into()));
        rest(&mut h);
        let s = st(&mut h);
        assert!(s.docs.get(&p).expect("doc").text.contains(new), "not typed");
        assert_eq!(at(&mut h).0, before, "after {new}");
    }
}

#[test]
fn the_reading_place_outside_the_chapter_survives_a_change_of_the_view() {
    let (_fx, mut h, _) = open_one(&pages(true), &chapter(150), "ch.typ");
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    rest(&mut h);
    wheel(&mut h, false, 90_000.0);
    rest(&mut h);
    wheel(&mut h, false, -300.0);
    rest(&mut h);
    let along = |h: &mut H| at(h).1 / range(h).1;
    let before = along(&mut h);
    assert!(before > 0.9);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    rest(&mut h);
    let now = along(&mut h);
    assert!((now - before).abs() < 0.02, "{before} -> {now}");
}

#[test]
fn main_file_and_chapter_keep_their_places_in_tabs_and_side_by_side() {
    let (fx, mut h, _) = open_one(&pages(true), &chapter(150), "ch.typ");
    let first = st(&mut h).tabs.active_tab().expect("tab").id;
    let second = also_open(&mut h, fx.notes().join("thesis.typ"));
    std::thread::sleep(Duration::from_millis(350));
    rest(&mut h);
    wheel(&mut h, true, 500.0);
    rest(&mut h);
    let main = at(&mut h);
    assert!(
        main.0 > 400.0 && main.1 > 500.0 && main.1 < 1500.0,
        "{main:?}"
    );
    let show = |h: &mut H, tab: u64| {
        let i = st(h).tabs.tabs.iter().position(|t| t.id == tab);
        st(h).commands.push(Command::ActivateTab(i.expect("tab")));
        rest(h);
        std::thread::sleep(Duration::from_millis(350));
        rest(h);
        at(h)
    };
    let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1.5 && (a.1 - b.1).abs() < 1.5;
    let came = show(&mut h, first);
    let top = ends(&mut h)[0].1;
    assert!(
        near(came, (0.0, top)),
        "the chapter comes into view: {came:?}"
    );
    wheel(&mut h, true, 400.0);
    rest(&mut h);
    let chapter = at(&mut h);
    for _ in 0..2 {
        let (a, b) = (show(&mut h, second), show(&mut h, first));
        assert!(
            near(a, (main.0, chapter.1)),
            "the page stays: {a:?} {chapter:?}"
        );
        assert!(near(b, chapter), "{b:?} {chapter:?}");
    }
    h.set_size(egui::vec2(2400.0, 900.0));
    rest(&mut h);
    split_off(st(&mut h), second);
    rest(&mut h);
    let of = |h: &mut H, tab: u64| {
        let t = st(h).tabs.tabs.iter().find(|t| t.id == tab).expect("tab");
        let top = match t.preview_scroll.part {
            Part::Between(from, _) => from,
            _ => 0.0,
        };
        (t.editor_scroll.shown, t.preview_scroll.shown, top)
    };
    show(&mut h, first);
    let still = of(&mut h, second);
    shot(&mut h, "typst-sync-two-panes");
    wheel_in(&mut h, first, -90_000.0);
    let now = of(&mut h, first);
    assert!(near((now.0, now.1), (0.0, now.2)), "{now:?}");
    wheel_in(&mut h, first, 300.0);
    let down = of(&mut h, first);
    assert!(
        down.0 > 200.0 && down.1 > now.1 + 200.0,
        "{now:?} -> {down:?}"
    );
    assert_eq!(of(&mut h, second), still, "the other pane stays");
    wheel_in(&mut h, second, 200.0);
    let main = of(&mut h, second);
    assert!(main.1 > still.1 + 100.0, "{still:?} -> {main:?}");
    assert_eq!(of(&mut h, first), down, "and the first one stays too");
}

#[test]
fn a_chapter_keeps_its_line_when_the_window_or_the_zoom_changes() {
    let (_fx, mut h, _) = open_one(&pages(true), &chapter(150), "ch.typ");
    wheel(&mut h, true, 900.0);
    rest(&mut h);
    let lines = |h: &mut H| {
        let t = st(h).tabs.active_tab().expect("tab");
        let (e, p) = (&t.editor_scroll, &t.preview_scroll);
        (e.map.line_for_y(e.shown), p.map.line_for_y(p.shown))
    };
    let start = lines(&mut h);
    let same = |h: &mut H, what: &str| {
        let (e, p) = lines(h);
        assert!(
            (e - start.0).abs() < 3.0 && (p - start.1).abs() < 3.0,
            "{what}: {start:?} -> {e} {p}"
        );
    };
    h.set_size(egui::vec2(900.0, 640.0));
    rest(&mut h);
    same(&mut h, "smaller");
    h.set_size(egui::vec2(1500.0, 900.0));
    rest(&mut h);
    same(&mut h, "larger");
    for command in [Command::ZoomIn, Command::ZoomIn, Command::ZoomReset] {
        st(&mut h).commands.push(command);
        rest(&mut h);
        same(&mut h, "zoom");
    }
}
