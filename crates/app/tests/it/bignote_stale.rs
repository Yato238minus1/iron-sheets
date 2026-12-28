use crate::common::*;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_app_core::tabs::Restore;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

#[test]
fn reopened_note_is_parsed_again() {
    let fx = Fx::new();
    let p = fx.notes().join("Reopen.md");
    std::fs::write(&p, "# Old heading\n\n[old](https://old.test)\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    settle(&mut h);
    assert!(
        h.state_mut()
            .app()
            .state
            .ui
            .md_preview
            .hits
            .iter()
            .any(|(_, l)| l == "link:https://old.test"),
        "old text shown first"
    );
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::CloseActiveTab);
    settle(&mut h);
    std::fs::write(&p, "# New heading\n\n[new](https://new.test)\n").expect("write");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert_eq!(
        st.docs.get(&p).map(|d| d.text.clone()).as_deref(),
        Some("# New heading\n\n[new](https://new.test)\n")
    );
    let hits: Vec<&str> = st
        .ui
        .md_preview
        .hits
        .iter()
        .map(|(_, l)| l.as_str())
        .collect();
    assert!(
        hits.contains(&"link:https://new.test") && !hits.contains(&"link:https://old.test"),
        "{hits:?}"
    );
}

#[test]
fn stale_big_note_shows_updating_overlay_without_layout_shift() {
    let fx = Fx::new();
    let big = fx.notes().join("BigStale.md");
    let small = fx.notes().join("SmallClean.md");
    let big_body = "# Big Note\n\n".to_string()
        + &"Paragraph with **markdown** text and items.\n\n".repeat(5200);
    assert!(big_body.len() > 210 * 1024);
    std::fs::write(&big, &big_body).expect("write big");
    std::fs::write(&small, "# Small\n\nShort text.\n").expect("write small");

    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: small.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    settle(&mut h);
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: small,
        range: 0..0,
        insert: "Edit\n".into(),
        select: None,
    });
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Updating preview").is_none(),
        "small notes never show stale overlay"
    );

    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: big.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    settle(&mut h);
    let tops_before = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .tops_of(&big)
        .expect("tops")
        .to_vec();

    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .set_parse_paused(true);
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: big.clone(),
        range: 0..0,
        insert: "Top ".into(),
        select: None,
    });
    h.step();
    std::thread::sleep(Duration::from_millis(180));
    h.step();
    std::thread::sleep(Duration::from_millis(180));
    h.step();
    h.step();

    assert!(
        h.query_by_label_contains("Updating preview").is_some(),
        "stale cue must appear after 150ms"
    );
    let tops_during = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .tops_of(&big)
        .expect("tops")
        .to_vec();
    assert_eq!(
        tops_before, tops_during,
        "overlay must not shift preview block layout"
    );
    {
        let st = &mut h.state_mut().app().state;
        iron_sheets::perf::collect_inflight(st);
        assert_eq!(
            st.perf
                .inflight
                .iter()
                .find(|(k, _)| *k == "md parses")
                .map(|(_, v)| *v),
            Some(1)
        );
    }
    shot(&mut h, "md-updating-cue");

    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .set_parse_paused(false);
    let t0 = std::time::Instant::now();
    while h.state_mut().app().state.ui.md_preview.in_flight_parses() > 0
        && t0.elapsed() < Duration::from_secs(30)
    {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Updating preview").is_none(),
        "cue clears after parse finishes"
    );
    {
        let st = &mut h.state_mut().app().state;
        iron_sheets::perf::collect_inflight(st);
        assert_eq!(
            st.perf
                .inflight
                .iter()
                .find(|(k, _)| *k == "md parses")
                .map(|(_, v)| *v),
            Some(0)
        );
    }
    wait_background_idle(&mut h);
}

fn chapters() -> String {
    (0..12_000)
        .map(|i| {
            format!("## Chapter {i}\n\nText {i} with **bold** and [[Ideas]].\n\n- item {i}\n\n")
        })
        .collect()
}

fn open_with_the_parser_paused(
    fx: &Fx,
    mode: ViewMode,
    line: Option<u32>,
) -> (H, std::path::PathBuf) {
    let p = fx.notes().join("Chapters.md");
    std::fs::write(&p, chapters()).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.default_view = mode;
    let mut h = harness_dt(o, 0.05);
    settle(&mut h);
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .set_parse_paused(true);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line,
    });
    for _ in wait_frames() {
        h.step();
        let st = &h.state_mut().app().state;
        if st.ui.md_preview.in_flight_parses() > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..5 {
        h.step();
    }
    (h, p)
}

fn finish_the_parse(h: &mut H, p: &std::path::Path) {
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .set_parse_paused(false);
    for _ in wait_frames() {
        h.step();
        let md = &h.state_mut().app().state.ui.md_preview;
        if md.parsed(p).is_some() && md.unlaid == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

type H = egui_kittest::Harness<'static, Slot>;

#[test]
fn a_big_note_shows_its_start_before_the_whole_is_parsed() {
    for mode in [ViewMode::Preview, ViewMode::Split] {
        let fx = Fx::new();
        let (mut h, p) = open_with_the_parser_paused(&fx, mode, None);
        let rects = |h: &mut H| h.state_mut().app().state.ui.md_preview.block_rects.clone();
        let height = |h: &mut H| {
            let tab = h.state_mut().app().state.tabs.active_tab();
            tab.map_or(0.0, |t| t.preview_scroll.content_h)
        };
        let (first, guess) = (rects(&mut h), height(&mut h));
        assert!(first.len() > 5, "{mode:?}: {} blocks", first.len());
        let md = &h.state_mut().app().state.ui.md_preview;
        assert!(md.parsed(&p).is_none(), "only the start is parsed");
        shot(&mut h, &format!("big_note_start_{mode:?}"));
        finish_the_parse(&mut h, &p);
        assert_eq!(rects(&mut h), first, "{mode:?}: nothing moves");
        let real = height(&mut h);
        assert!(
            (0.8..1.25).contains(&(guess / real)),
            "{mode:?}: the scroll bar keeps its place: {guess} {real}"
        );
    }
}

#[test]
fn a_big_note_opened_further_down_waits_for_the_whole() {
    let fx = Fx::new();
    let (mut h, p) = open_with_the_parser_paused(&fx, ViewMode::Split, Some(20_000));
    let md = &h.state_mut().app().state.ui.md_preview;
    assert!(md.block_rects.is_empty(), "the start would jump away");
    finish_the_parse(&mut h, &p);
    let tab = h.state_mut().app().state.tabs.active_tab();
    assert!(tab.is_some_and(|t| t.preview_scroll.offset > 1000.0));
}

#[test]
fn typing_before_the_whole_note_is_parsed_updates_it() {
    let fx = Fx::new();
    let (mut h, p) = open_with_the_parser_paused(&fx, ViewMode::Preview, None);
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: p.clone(),
        range: 0..0,
        insert: "# Typed\n\n".into(),
        select: None,
    });
    for _ in 0..3 {
        h.step();
    }
    finish_the_parse(&mut h, &p);
    for _ in wait_frames() {
        h.step();
        let st = &h.state_mut().app().state;
        let doc = st.ui.md_preview.parsed(&p).map(|d| d.1);
        if doc.is_some_and(|d| d.find_heading("Typed").is_some()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the edit never reached the preview");
}

#[test]
fn a_jump_past_the_parsed_start_waits_and_then_lands() {
    let fx = Fx::new();
    let (mut h, p) = open_with_the_parser_paused(&fx, ViewMode::Preview, None);
    let to = |h: &mut H, y: f32| {
        let tab = h.state_mut().app().state.tabs.active_tab_mut();
        tab.expect("tab").preview_scroll.force = Some(y);
        h.step();
        h.step();
        h.state_mut().app().state.ui.md_preview.block_rects.len()
    };
    assert!(to(&mut h, 300.0) > 0, "still inside the start");
    assert_eq!(to(&mut h, 150_000.0), 0, "a placeholder, not an empty page");
    shot(&mut h, "big_note_jump_waits");
    finish_the_parse(&mut h, &p);
    let st = &h.state_mut().app().state;
    let offset = st
        .tabs
        .active_tab()
        .map_or(0.0, |t| t.preview_scroll.offset);
    assert!(offset > 100_000.0, "{offset}");
    assert!(!st.ui.md_preview.block_rects.is_empty());
}

#[test]
fn a_second_pane_further_down_does_not_show_the_start() {
    let fx = Fx::new();
    let (mut h, p) = open_with_the_parser_paused(&fx, ViewMode::Preview, None);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    let i = st.tabs.active.expect("tab");
    let id = st.tabs.tabs[i].id;
    st.tabs.tabs[i].path.clone_from(&p);
    st.tabs.tabs[i].view = ViewMode::Preview;
    st.tabs.tabs[i].restore = Some(Restore {
        editor: None,
        preview: Some(20_000.0),
        frames: 5,
        fresh: false,
    });
    st.tabs.tabs[i].preview_scroll = Default::default();
    split_off(st, id);
    let line = |h: &mut H| {
        let tabs = &h.state_mut().app().state.tabs.tabs;
        let s = &tabs
            .iter()
            .find(|t| t.id == id)
            .expect("tab")
            .preview_scroll;
        (s.map.is_empty(), s.map.line_for_y(s.offset))
    };
    for _ in 0..20 {
        h.step();
        assert!(line(&mut h).0, "the pane waits for its place");
    }
    shot(&mut h, "big_note_two_panes");
    finish_the_parse(&mut h, &p);
    settle(&mut h);
    let at = line(&mut h).1;
    assert!((at - 20_000.0).abs() < 10.0, "line {at}");
}
