use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets_core::config::{AppConfig, D2Layout, ThemePref, ViewMode};
use std::time::Duration;

type H = Harness<'static, Slot>;

const NOTE: &str = "# D2\n\n```d2\ndirection: right\nserver: Web Server\ndb: Database {shape: cylinder}\nserver -> db: queries\n```\n\n```mermaid\nflowchart LR\n  A[Mermaid] --> B[Next]\n```\n\n```diagram\ndirection: right\nclient -> server: stays code\n```\n\n```d2\nx: {\n```\n";

fn open(theme: ThemePref, d2: bool) -> (Fx, H) {
    open_note(NOTE, theme, d2, |h| heights(h).len() == 5)
}

fn open_note(note: &str, theme: ThemePref, d2: bool, ready: fn(&mut H) -> bool) -> (Fx, H) {
    open_with(note, theme, d2, true, ready)
}

fn open_with(
    note: &str,
    theme: ThemePref,
    d2: bool,
    animations: bool,
    ready: fn(&mut H) -> bool,
) -> (Fx, H) {
    let set = |c: &mut AppConfig| {
        c.animations = animations;
        c.theme = theme;
        c.render_d2 = d2;
        c.d2_autoplay = true;
    };
    open_set(note, set, ready)
}

fn open_set(note: &str, set: impl FnOnce(&mut AppConfig), ready: fn(&mut H) -> bool) -> (Fx, H) {
    let fx = Fx::new();
    let p = fx.notes().join("D.md");
    std::fs::write(&p, note).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    set(&mut o.config);
    let mut h = harness_dt(o, 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    for _ in 0..300 {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
        if ready(&mut h) && background_work(&mut h).is_empty() {
            break;
        }
    }
    for _ in 0..5 {
        h.step();
    }
    (fx, h)
}

fn heights(h: &mut H) -> Vec<f32> {
    let mut v: Vec<_> = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .block_rects
        .iter()
        .map(|(i, r)| (*i, r.height()))
        .collect();
    v.sort_by_key(|(i, _)| *i);
    v.into_iter().map(|(_, h)| h).collect()
}

fn count(h: &mut H, label: &str) -> usize {
    let st = &mut h.state_mut().app().state;
    st.ui
        .md_preview
        .hits
        .iter()
        .filter(|(_, l)| l == label)
        .count()
}

#[test]
fn d2_fences_render_a_diagram_fence_stays_code_and_a_broken_one_shows_its_error() {
    let (_fx, mut h) = open(ThemePref::Dark, true);
    let hs = heights(&mut h);
    shot(&mut h, "d2-dark");
    assert_eq!(hs.len(), 5, "{hs:?}");
    assert!(hs[1] > 100.0 && hs[2] > 40.0, "two diagrams: {hs:?}");
    let (_fx2, mut off) = open(ThemePref::Dark, false);
    let hs_off = heights(&mut off);
    shot(&mut off, "d2-off");
    assert!(
        (hs[3] - hs_off[3]).abs() < 1.0,
        "```diagram is a code block either way: {hs:?} vs {hs_off:?}"
    );
    assert!(
        hs[4] > hs_off[4] + 8.0,
        "the broken block carries its error: {hs:?} vs {hs_off:?}"
    );
    assert_eq!(count(&mut h, "diagram"), 2);
    assert!(
        count(&mut h, "diagram-text") >= 5,
        "labels are text: {}",
        count(&mut h, "diagram-text")
    );
}

#[test]
fn without_the_setting_d2_fences_are_code_and_mermaid_still_renders() {
    let (_fx, mut off) = open(ThemePref::Light, false);
    let hs = heights(&mut off);
    assert_eq!(hs.len(), 5, "{hs:?}");
    assert_eq!(count(&mut off, "diagram"), 1);
    let (_fx2, mut on) = open(ThemePref::Light, true);
    shot(&mut on, "d2-light");
    let on_hs = heights(&mut on);
    assert_eq!(count(&mut on, "diagram"), 2);
    assert!(
        hs[1] < on_hs[1] && (hs[2] - on_hs[2]).abs() < 1.0,
        "the d2 block is code, the Mermaid block the same picture: {hs:?} vs {on_hs:?}"
    );
}

const BOARDS: &str = "# Boards\n\n```d2\na -> b: {style.animated: true}\nlayers: {\n  detail: {\n    x -> y -> z\n  }\n}\nsteps: {\n  one: { s1; s2 }\n}\n```\n\n";

fn repaint_delay(h: &H) -> Duration {
    h.output()
        .viewport_output
        .values()
        .map(|v| v.repaint_delay)
        .min()
        .unwrap_or(Duration::MAX)
}

fn until(h: &mut H, what: &str, cond: impl Fn(&mut H) -> bool) {
    for _ in 0..300 {
        h.step();
        if cond(h) && background_work(h).is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let hits = h.state_mut().app().state.ui.md_preview.hits.clone();
    panic!("timed out: {what}: {:?} {hits:?}", background_work(h));
}

fn hit(h: &mut H, label: &str) -> egui::Rect {
    let hits = &h.state_mut().app().state.ui.md_preview.hits;
    let found = hits.iter().find(|(_, l)| l == label).map(|(r, _)| *r);
    found.unwrap_or_else(|| panic!("{label} in {hits:?}"))
}

fn run(h: &mut H, secs: f32) {
    for _ in 0..(secs / 0.05).round() as usize {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn of_test(name: &str) -> String {
    let thread = std::thread::current();
    let test = thread.name().unwrap_or("d2").replace("::", "-");
    format!("{test}-{name}")
}

fn frames_in(h: &mut H, secs: f32) -> usize {
    let mut seen: Vec<Vec<image::Rgba<u8>>> = vec![];
    for i in 0..(secs / 0.05).round() as usize {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
        let now = diagram_pixels(h, &of_test(&(i % 2).to_string()));
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    seen.len() - 1
}

fn moves(h: &mut H, what: &str) {
    moves_in(h, what, |h| diagram_pixels(h, &of_test("moves")));
}

fn moves_in(h: &mut H, what: &str, part: fn(&mut H) -> Vec<image::Rgba<u8>>) {
    let mut last = part(h);
    let mut changes = 0;
    for _ in 0..600 {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
        let now = part(h);
        if now != last {
            (last, changes) = (now, changes + 1);
        }
        if changes == 3 {
            return;
        }
    }
    panic!("{what} does not move");
}

fn position(h: &H) -> f64 {
    let all = h.get_all_by_label("Position");
    let mut all = all.filter_map(|n| n.accesskit_node().numeric_value());
    let first = all.next().expect("a position");
    assert!(all.all(|p| p == first), "one place everywhere");
    first
}

fn play_third_board(h: &mut H) -> f64 {
    let line = hit(h, "diagram-scrub");
    click_at(h, line.min.lerp(line.max, 0.7));
    until(h, "the third board", |h| board_text(h) == 3);
    h.get_by_label("Play the boards").click();
    run(h, 0.2);
    h.get_by_label("Pause");
    let at = position(h);
    assert!((68.0..80.0).contains(&at), "{at}");
    at
}

fn scroll_away(h: &mut H) {
    let tab = h.state_mut().app().state.tabs.active_tab_mut();
    tab.expect("tab").preview_scroll.force = Some(1.0e6);
    until(h, "scrolled away", |h| count(h, "diagram") == 0);
}

fn click_at(h: &mut H, pos: egui::Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

fn still(h: &mut H, what: &str) {
    until(h, "session stored", |h| {
        h.state_mut().app().state.session_dirty_at.is_none()
    });
    run(h, 0.3);
    assert!(
        repaint_delay(h) > Duration::from_millis(100),
        "{what}: no repaints, {:?} {:?}",
        repaint_delay(h),
        h.ctx.repaint_causes()
    );
    assert_eq!(frames_in(h, 0.3), 0, "{what}: the picture holds still");
}

#[test]
fn animated_edges_move_only_while_shown_and_the_bar_switches_boards() {
    let filler: String = (0..120).map(|i| format!("line {i}\n\n")).collect();
    let note = format!("{BOARDS}{filler}");
    let (_fx, mut h) = open_note(&note, ThemePref::Light, true, |h| {
        count(h, "diagram-text") == 2
    });
    assert_eq!(count(&mut h, "diagram"), 1);
    assert_eq!(count(&mut h, "diagram-board-1"), 1, "the bar is shown");
    moves(&mut h, "the animated edge");
    for (button, labels) in [
        ("Next board", 3),
        ("Next board", 4),
        ("Previous board", 3),
        ("Previous board", 2),
    ] {
        h.get_by_label(button).click();
        until(&mut h, button, |h| count(h, "diagram-text") == labels);
        shot(&mut h, &format!("d2-board-{labels}"));
    }
    scroll_away(&mut h);
    run(&mut h, 0.3);
    assert!(
        repaint_delay(&h) > Duration::from_millis(100),
        "no repaints off screen: {:?}",
        h.ctx.repaint_causes()
    );
}

const TOUR: &str = "# Tour\n\n```d2\nvars: {d2-config: {animate-interval: 1000; animate-duration: 400}}\na: Aaa\nsteps: {\n  1: { b: Bbb }\n  2: { c: Ccc }\n}\n```\n\n";

fn board_text(h: &mut H) -> usize {
    count(h, "diagram-text")
}

#[test]
fn a_tour_plays_by_itself_and_stops_for_pause_boards_and_the_line() {
    let filler: String = (0..120).map(|i| format!("line {i}\n\n")).collect();
    let note = format!("{TOUR}{filler}");
    let (_fx, mut h) = open_note(&note, ThemePref::Light, true, |h| {
        count(h, "diagram-scrub") == 1
    });
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..90 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
        seen.insert(board_text(&mut h));
    }
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        [1, 2, 3],
        "all boards"
    );
    shot(&mut h, "d2-tour-playing");
    h.get_by_label("Pause").click();
    run(&mut h, 0.2);
    still(&mut h, "paused");
    h.get_by_label("Play the boards").click();
    run(&mut h, 0.2);
    h.get_by_label("Pause");
    let line = hit(&mut h, "diagram-scrub");
    click_at(&mut h, line.right_center() - egui::vec2(3.0, 0.0));
    until(&mut h, "the last board", |h| board_text(h) == 3);
    h.get_by_label("Play the boards");
    click_at(&mut h, line.left_center() + egui::vec2(3.0, 0.0));
    until(&mut h, "the first board", |h| board_text(h) == 1);
    h.get_by_label("Next board").click();
    until(&mut h, "the second board", |h| board_text(h) == 2);
    still(&mut h, "a board by hand");
    h.get_by_label("Position").focus();
    run(&mut h, 0.15);
    h.key_press(egui::Key::ArrowRight);
    until(&mut h, "the arrow key", |h| board_text(h) == 3);
    assert!(
        h.get_by_label("Position").is_focused(),
        "the line keeps the keys"
    );
    run(&mut h, 0.2);
    shot(&mut h, "d2-tour-focus");
    h.get_by_label("Play the boards").click();
    run(&mut h, 0.2);
    scroll_away(&mut h);
    run(&mut h, 0.3);
    assert!(repaint_delay(&h) > Duration::from_millis(100), "off screen");
}

fn rewrite(fx: &Fx, h: &mut H, note: &str) {
    let path = fx.notes().join("D.md");
    let st = &mut h.state_mut().app().state;
    let doc = st.docs.get_mut(&path).expect("doc");
    let end = doc.text.len();
    assert!(doc.apply_edit(0..end, note));
}

#[test]
fn an_edit_during_playback_keeps_the_board_and_a_deleted_board_goes_to_the_start() {
    let (fx, mut h) = open_note(TOUR, ThemePref::Light, true, |h| {
        count(h, "diagram-scrub") == 1
    });
    h.get_by_label("Next board").click();
    until(&mut h, "a board", |h| board_text(h) != 1);
    while board_text(&mut h) != 3 {
        h.get_by_label("Next board").click();
        run(&mut h, 0.3);
    }
    rewrite(&fx, &mut h, &TOUR.replace("c: Ccc", "c: Ccc; d: Ddd"));
    until(&mut h, "the edit", |h| board_text(h) == 4);
    h.get_by_label("Play the boards");
    rewrite(&fx, &mut h, &TOUR.replace("  2: { c: Ccc }\n", ""));
    until(&mut h, "the main board", |h| board_text(h) == 1);
}

fn slow_tour() -> String {
    TOUR.replace("interval: 1000", "interval: 4000")
}

#[test]
fn an_edit_or_another_theme_leaves_a_running_film_where_it_is() {
    let slow = slow_tour();
    let (fx, mut h) = open_note(&slow, ThemePref::Light, true, |h| {
        count(h, "diagram-scrub") == 1
    });
    let goes_on = |h: &mut H, from: f64| {
        let now = position(h);
        h.get_by_label("Pause");
        assert!(now > from && now < from + 25.0, "{from} {now}");
        until(h, "the first board comes by itself", |h| board_text(h) == 1);
        h.get_by_label("Pause");
    };
    let at = play_third_board(&mut h);
    rewrite(&fx, &mut h, &slow.replace("c: Ccc", "c: Ccc; d: Ddd"));
    until(&mut h, "the edit", |h| board_text(h) == 4);
    goes_on(&mut h, at);
    rewrite(&fx, &mut h, &slow);
    let at = play_third_board(&mut h);
    let shade = |h: &mut H| {
        let px = diagram_pixels(h, "d2-tour-theme");
        px.iter().map(|p| u64::from(p.0[1])).sum::<u64>() / px.len() as u64
    };
    assert!(shade(&mut h) > 180);
    h.state_mut().app().state.config.theme = ThemePref::Dark;
    until(&mut h, "dark", |h| shade(h) < 100);
    assert_eq!(board_text(&mut h), 3);
    goes_on(&mut h, at);
    assert!(shade(&mut h) < 100);
    play_third_board(&mut h);
    rewrite(&fx, &mut h, &slow.replace("  2: { c: Ccc }\n", ""));
    until(&mut h, "the main board", |h| board_text(h) == 1);
    h.get_by_label("Pause");
    until(&mut h, "and it plays on", |h| board_text(h) == 2);
}

const LAYER: &str = "# Layer\n\n```d2\nvars: {d2-config: {animate-interval: 1000; animate-duration: 400}}\na: Aaa {link: layers.x}\nlayers: {\n  x: {\n    b: Bbb; c: Ccc\n    steps: {\n      1: { d: Ddd }\n    }\n  }\n}\n```\n";

#[test]
fn a_click_on_a_board_link_plays_that_layer_round_until_the_tour_is_asked_for() {
    let (_fx, mut h) = open_note(LAYER, ThemePref::Light, true, |h| {
        count(h, "diagram-scrub") == 1
    });
    until(&mut h, "the main board", |h| board_text(h) == 1);
    let hits = h.state_mut().app().state.ui.md_preview.hits.clone();
    let link = hits.iter().find(|(_, l)| l.starts_with("diagram-link:"));
    let (link, _) = link.expect("a link");
    click_at(&mut h, link.left_top() + egui::vec2(6.0, 6.0));
    until(&mut h, "the layer", |h| board_text(h) == 2);
    let seen = |h: &mut H, steps: usize| {
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..steps {
            h.step();
            std::thread::sleep(Duration::from_millis(10));
            seen.insert(board_text(h));
        }
        seen.into_iter().collect::<Vec<_>>()
    };
    assert_eq!(seen(&mut h, 100), [2, 3], "only the boards of the layer");
    h.get_by_label("Pause").click();
    run(&mut h, 0.2);
    still(&mut h, "paused in the layer");
    h.get_by_label("Play the boards").click();
    until(&mut h, "the whole tour", |h| board_text(h) == 1);
}

#[test]
fn a_diagram_can_stand_in_the_middle() {
    let note = "```d2\na -> b\n```\n\n```d2\nvars: {d2-config: {center: true}}\na -> b\n```\n";
    let (_fx, mut h) = open_note(note, ThemePref::Light, true, |h| count(h, "diagram") == 2);
    let md = &h.state_mut().app().state.ui.md_preview;
    let pictures = md.hits.iter().filter(|(_, l)| l == "diagram");
    let x: Vec<f32> = pictures.map(|(r, _)| r.center().x).collect();
    let page = md.block_rects[1].1.center().x;
    assert!(
        x[0] < page - 40.0 && (x[1] - page).abs() < 1.0,
        "{x:?} {page}"
    );
}

#[test]
fn boards_without_an_interval_wait_for_play() {
    let note = "```d2\na: Aaa\nlayers: {\n  x: { b: Bbb; c: Ccc }\n}\n```\n";
    let (_fx, mut h) = open_note(note, ThemePref::Dark, true, |h| board_text(h) == 1);
    still(&mut h, "nothing plays by itself");
    assert_eq!(count(&mut h, "diagram-scrub"), 0);
    h.get_by_label("Play the boards").click();
    until(&mut h, "it plays", |h| count(h, "diagram-scrub") == 1);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..60 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
        seen.insert(board_text(&mut h));
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn without_animations_boards_are_turned_by_hand_only() {
    let (_fx, mut h) = open_with(TOUR, ThemePref::Light, true, false, |h| board_text(h) == 1);
    still(&mut h, "animations off");
    assert!(h.query_by_label("Pause").is_none());
    assert!(h.query_by_label("Play the boards").is_none());
    h.get_by_label("Next board").click();
    until(&mut h, "by hand", |h| board_text(h) == 2);
    still(&mut h, "after a board by hand");
}

const LINKS: &str = "```d2\na: Inside {link: layers.x}\nb: Tip {tooltip: Explained}\nc: Elsewhere {link: \"[[Alpha]]\"}\na -> b: go {tooltip: Why}\nlayers: {\n  x: { up: Up {link: _}; more: More }\n}\n```\n";

#[test]
fn shapes_and_connections_carry_links_tooltips_and_boards() {
    let (_fx, mut h) = open_note(LINKS, ThemePref::Light, true, |h| board_text(h) == 4);
    let tip = hit(&mut h, "diagram-spot:Explained");
    h.event(egui::Event::PointerMoved(
        tip.left_top() + egui::vec2(6.0, 6.0),
    ));
    run(&mut h, 1.0);
    h.get_by_label_contains("Explained");
    shot(&mut h, "d2-tooltip");
    assert_eq!(count(&mut h, "diagram-spot:Why"), 1, "a connection has one");
    let label = |h: &mut H| {
        let hits = &h.state_mut().app().state.ui.md_preview.hits;
        let l = hits.iter().find(|(_, l)| l.starts_with("diagram-link:"));
        l.map(|(r, _)| *r).expect("link")
    };
    let a = label(&mut h);
    click_at(&mut h, a.left_top() + egui::vec2(6.0, 6.0));
    let mut poses = vec![];
    for i in 0..16 {
        run(&mut h, 0.05);
        poses.push(diagram_pixels(&mut h, &format!("d2-zoom-{i}")));
    }
    poses.dedup();
    assert!(
        poses.len() > 4,
        "the linked board zooms in: {}",
        poses.len()
    );
    until(&mut h, "the linked board", |h| board_text(h) == 2);
    run(&mut h, 1.0);
    let up = label(&mut h);
    click_at(&mut h, up.left_top() + egui::vec2(6.0, 6.0));
    until(&mut h, "back", |h| board_text(h) == 4);
    run(&mut h, 1.0);
    still(&mut h, "after the zoom");
}

fn open_viewer(h: &mut H) {
    let pic = hit(h, "diagram");
    h.event(egui::Event::PointerMoved(pic.center()));
    h.step();
    h.step();
    let full = hit(h, "view-fullscreen");
    click_at(h, full.center());
    run(h, 0.3);
    h.get_by_label("Zoom in");
}

#[test]
fn a_click_beside_the_buttons_of_the_viewers_bar_does_not_close_it() {
    let (_fx, mut h) = open_note(&slow_tour(), ThemePref::Light, true, |h| {
        count(h, "diagram-scrub") == 1
    });
    open_viewer(&mut h);
    let all = h.get_all_by_label("Next board").collect::<Vec<_>>();
    let name = all.last().expect("a button").rect().right_center() + egui::vec2(60.0, 0.0);
    for (up, open) in [(0.0, true), (40.0, false)] {
        click_at(&mut h, name - egui::vec2(0.0, up));
        run(&mut h, 0.1);
        assert_eq!(h.query_by_label("Zoom in").is_some(), open, "{up} above");
    }
}

#[test]
fn tab_goes_from_the_picture_to_the_buttons_of_the_viewers_bar() {
    let note = "```d2\na: Aaa\nlayers: {\n  x: { b: Bbb }\n}\n```\n";
    let (_fx, mut h) = open_note(note, ThemePref::Light, true, |h| board_text(h) == 1);
    let pic = hit(&mut h, "diagram");
    h.event(egui::Event::PointerMoved(pic.center()));
    h.step();
    h.step();
    let window = hit(&mut h, "view-window");
    click_at(&mut h, window.center());
    run(&mut h, 0.3);
    let all = h.get_all_by_label("Previous board").collect::<Vec<_>>();
    assert_eq!(all.len(), 2, "in the note and in the window");
    all[1].focus();
    run(&mut h, 0.1);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    run(&mut h, 0.1);
    let focused = h.ctx.memory(egui::Memory::focused).expect("a focus");
    let area = h.ctx.read_response(focused).expect("on screen").rect;
    assert!(area.height() > 200.0, "the picture, not the bar: {area:?}");
}

#[test]
fn the_viewer_has_the_bar_and_plays_on_the_same_place() {
    let (_fx, mut h) = open_note(&slow_tour(), ThemePref::Light, true, |h| {
        count(h, "diagram-scrub") == 1
    });
    let at = play_third_board(&mut h);
    open_viewer(&mut h);
    let now = position(&h);
    assert!(now > at && now < at + 25.0, "{at} {now}");
    let press = |h: &mut H, label: &str| {
        let all = h.get_all_by_label(label).collect::<Vec<_>>();
        all.last().expect("a button").click();
        run(h, 0.3);
    };
    press(&mut h, "Pause");
    let a = image::open(shot(&mut h, "d2-viewer-tour")).expect("png");
    run(&mut h, 0.4);
    let b = image::open(shot(&mut h, "d2-viewer-tour-later")).expect("png");
    assert!(a == b, "paused in the viewer");
    assert!(repaint_delay(&h) > Duration::from_millis(100));
    press(&mut h, "Play the boards");
    until(&mut h, "the first board", |h| position(h) < 30.0);
    press(&mut h, "Pause");
    let c = image::open(shot(&mut h, "d2-viewer-tour-start")).expect("png");
    assert!(a != c, "another board in the viewer");
}

fn below_the_bar(h: &mut H) -> Vec<image::Rgba<u8>> {
    let button = h
        .get_all_by_label("Next board")
        .next()
        .expect("a bar")
        .rect();
    let img = image::open(shot(h, &of_test("live")))
        .expect("png")
        .into_rgba8();
    let k = img.width() as f32 / h.ctx.content_rect().width();
    let (x, y) = ((button.min.x * k) as u32, ((button.max.y + 6.0) * k) as u32);
    let (w, h) = ((280.0 * k) as u32, (90.0 * k) as u32);
    let part = image::imageops::crop_imm(&img, x, y, w, h);
    part.to_image().pixels().copied().collect()
}

fn press(h: &mut H, label: &str) {
    h.get_by_label(label).click();
    h.step();
    h.hover_at(egui::pos2(900.0, 600.0));
    run(h, 0.1);
}

#[test]
fn a_tour_plays_in_live_preview_and_can_be_paused_there() {
    let note = format!("intro\n\n{TOUR}");
    let (_fx, mut h) = open_note(&note, ThemePref::Light, true, |h| {
        count(h, "diagram-scrub") == 1
    });
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::SetViewMode(ViewMode::Live));
    until(&mut h, "the bar", |h| h.query_by_label("Pause").is_some());
    moves_in(&mut h, "a tour in the editor", below_the_bar);
    press(&mut h, "Pause");
    run(&mut h, 0.3);
    let paused = below_the_bar(&mut h);
    run(&mut h, 0.3);
    assert!(paused == below_the_bar(&mut h), "paused");
    press(&mut h, "Next board");
    h.get_by_label("Play the boards");
    until(&mut h, "another board", |h| below_the_bar(h) != paused);
}

#[test]
fn boards_by_hand_and_the_play_button_work_in_live_preview() {
    let note = "intro\n\n```d2\na: Aaa\nsteps: {\n  1: { b: Bbb }\n  2: { c: Ccc }\n}\n```\n\n";
    let (_fx, mut h) = open_note(note, ThemePref::Light, true, |h| board_text(h) == 1);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::SetViewMode(ViewMode::Live));
    until(&mut h, "the bar", |h| {
        h.query_by_label("Next board").is_some()
    });
    run(&mut h, 0.3);
    let bar = h.get_by_label("Next board").rect();
    let edit = h.get_by_label("Edit source").rect();
    assert!(edit.min.y >= bar.max.y, "not over the name of the board");
    let first = below_the_bar(&mut h);
    press(&mut h, "Next board");
    until(&mut h, "another board", |h| below_the_bar(h) != first);
    press(&mut h, "Previous board");
    until(&mut h, "the first board", |h| below_the_bar(h) == first);
    press(&mut h, "Play the boards");
    until(&mut h, "it plays", |h| h.query_by_label("Pause").is_some());
    until(&mut h, "and moves", |h| below_the_bar(h) != first);
    h.ctx.all_styles_mut(|s| s.animation_time = 0.0);
    until(&mut h, "no film", |h| h.query_by_label("Pause").is_none());
    run(&mut h, 0.3);
    let still = below_the_bar(&mut h);
    run(&mut h, 0.5);
    assert!(still == below_the_bar(&mut h));
}

#[test]
fn two_equal_diagrams_in_live_preview_both_have_working_buttons() {
    let one = "```d2\na: Aaa\nsteps: {\n  1: { b: Bbb }\n}\n```\n\n";
    let note = format!("intro\n\n{one}{one}");
    let (_fx, mut h) = open_note(&note, ThemePref::Light, true, |h| board_text(h) == 2);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::SetViewMode(ViewMode::Live));
    let both = |h: &H| h.query_all_by_label("Next board").count();
    until(&mut h, "two bars", |h| both(h) == 2);
    run(&mut h, 0.3);
    for i in 0..2 {
        let before = below_the_bar(&mut h);
        let button = h.get_all_by_label("Next board").nth(i).expect("a button");
        let at = button.rect().center();
        click_at(&mut h, at);
        h.hover_at(egui::pos2(900.0, 600.0));
        until(&mut h, "its board", |h| below_the_bar(h) != before);
    }
}

#[test]
fn an_import_that_appears_or_changes_is_drawn_again_in_live_preview() {
    let note = "intro\n\n```d2\na: Aaa\n...@part\n```\n\n";
    let (fx, mut h) = open_note(note, ThemePref::Light, true, |h| {
        !h.state_mut().app().state.ui.md_preview.hits.is_empty()
    });
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::SetViewMode(ViewMode::Live));
    run(&mut h, 0.5);
    assert!(h.query_by_label("Next board").is_none());
    let part = fx.notes().join("part.d2");
    std::fs::write(&part, "steps: {1: {b}}\n").expect("write");
    until(&mut h, "the import", |h| {
        h.query_by_label("Next board").is_some()
    });
    std::fs::write(&part, "c\n").expect("write");
    until(&mut h, "its new text", |h| {
        h.query_by_label("Next board").is_none()
    });
}

#[test]
fn with_animations_off_the_dashes_stand_still() {
    let (_fx, mut h) = open_with(BOARDS, ThemePref::Light, true, false, |h| {
        count(h, "diagram-text") == 2
    });
    still(&mut h, "dashes");
    shot(&mut h, "d2-animated-off");
}

#[test]
fn a_film_is_given_back_half_a_minute_after_it_was_last_shown() {
    let (_fx, mut h) = open_note(TOUR, ThemePref::Light, true, |h| {
        count(h, "diagram-scrub") == 1
    });
    let films = |h: &H| {
        let textures = h.ctx.tex_manager();
        let textures = textures.read();
        let of_films = |t: &egui::epaint::textures::TextureMeta| t.name.starts_with("diagram-play");
        textures.allocated().filter(|(_, t)| of_films(t)).count()
    };
    until(&mut h, "a frame", |h| films(h) == 1);
    let steps = |h: &mut H, seconds: usize| (0..seconds * 20).for_each(|_| h.step());
    steps(&mut h, 35);
    assert_eq!(films(&h), 1, "it is on screen");
    let mode = |h: &mut H, mode| {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::SetViewMode(mode));
    };
    mode(&mut h, ViewMode::Source);
    steps(&mut h, 20);
    assert_eq!(films(&h), 1, "the way back is quick");
    steps(&mut h, 15);
    assert_eq!(films(&h), 0);
    mode(&mut h, ViewMode::Preview);
    until(&mut h, "it plays again", |h| films(h) == 1);
    h.get_by_label("Pause");
}

#[test]
fn a_view_button_keeps_its_click_from_the_shape_under_it() {
    let note = "```d2\nvars: {d2-config: {pad: 0}}\ndirection: right\na -> b\nb: {link: layers.x; width: 80}\nlayers: {\n  x: { c; d; e }\n}\n```\n";
    let (_fx, mut h) = open_note(note, ThemePref::Light, true, |h| board_text(h) == 2);
    let pic = hit(&mut h, "diagram");
    h.event(egui::Event::PointerMoved(pic.center()));
    run(&mut h, 0.1);
    let full = hit(&mut h, "view-fullscreen");
    let shape = hit(&mut h, "diagram-link:");
    let at = full.center_bottom() - egui::vec2(0.0, 2.0);
    assert!(shape.contains(at), "{shape:?} {at:?}");
    click_at(&mut h, at);
    run(&mut h, 2.0);
    until(&mut h, "the viewer", |h| {
        h.query_by_label("Zoom in").is_some()
    });
    assert_eq!(board_text(&mut h), 2, "the board stays");
}

const ICONS: &str = "# Icons\n\n```d2\ndirection: right\napi: Pricing API\ncache: \"Price cache\\n200 ms\" {width: 120}\ndb: \"Catalog DB\\n1200 ms\" {width: 120}\napi -> db: {icon.style.animated: 1200ms}\napi -> cache: {icon.style.animated: 200ms}\n```\n\n";

fn diagram_pixels(h: &mut H, name: &str) -> Vec<image::Rgba<u8>> {
    let r = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, l)| l == "diagram")
        .map(|(r, _)| *r)
        .expect("diagram");
    let img = image::open(shot(h, name)).expect("png").into_rgba8();
    let ppp = img.width() as f32 / h.ctx.content_rect().width();
    let (x0, y0) = ((r.min.x * ppp) as u32, (r.min.y * ppp) as u32);
    let (x1, y1) = ((r.max.x * ppp) as u32, (r.max.y * ppp) as u32);
    (y0..y1.min(img.height()))
        .flat_map(|y| (x0..x1.min(img.width())).map(move |x| (x, y)))
        .map(|(x, y)| *img.get_pixel(x, y))
        .collect()
}

#[test]
fn connection_icons_move_along_their_edges_in_preview_and_viewer() {
    let (_fx, mut h) = open_note(ICONS, ThemePref::Light, true, |h| {
        count(h, "diagram-text") == 1
    });
    moves(&mut h, "the icon");
    open_viewer(&mut h);
    let a = image::open(shot(&mut h, "d2-icons-viewer")).expect("png");
    run(&mut h, 0.3);
    let b = image::open(shot(&mut h, "d2-icons-viewer-later")).expect("png");
    assert!(a != b, "the icons move in the viewer");
}

#[test]
fn with_animations_off_connection_icons_stand_still() {
    let (_fx, mut h) = open_with(ICONS, ThemePref::Light, true, false, |h| {
        count(h, "diagram-text") == 1
    });
    still(&mut h, "icons");
    shot(&mut h, "d2-icons-off");
}

fn caret_line(fx: &Fx, h: &mut H) -> Option<usize> {
    let p = fx.notes().join("D.md");
    let st = &mut h.state_mut().app().state;
    let text = st.docs.get(&p)?.text.clone();
    let c = st.tabs.active_tab()?.cursor.clone()?;
    Some(text[..c.start.min(text.len())].matches('\n').count())
}

#[test]
fn the_caret_finds_the_shape_and_a_click_finds_the_line() {
    let note = "# C\n\n```d2\nbox: Box {\n  in: Inner\n  shape: hexagon\n}\nother: Other\nbox.in -> other\n```\n";
    let (fx, mut h) = open_note(note, ThemePref::Light, true, |h| {
        count(h, "diagram-text") == 3
    });
    let st = &mut h.state_mut().app().state;
    st.config.preview_show_caret = true;
    st.commands.push(Command::SetViewMode(ViewMode::Split));
    run(&mut h, 0.6);
    let edge = hit(&mut h, "diagram-edge:8");
    click_at(&mut h, edge.center());
    until(&mut h, "the connection's line", |h| {
        caret_line(&fx, h) == Some(8)
    });
    let texts: Vec<egui::Rect> = {
        let hits = &h.state_mut().app().state.ui.md_preview.hits;
        let texts = hits.iter().filter(|(_, l)| l == "diagram-text");
        texts.map(|(r, _)| *r).collect()
    };
    let lowest = texts
        .iter()
        .copied()
        .max_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .expect("text");
    click_at(&mut h, lowest.left_center() - egui::vec2(8.0, 0.0));
    until(&mut h, "the shape's line", |h| {
        caret_line(&fx, h) == Some(7)
    });
    until(&mut h, "a mark on the shape", |h| {
        let hits = &h.state_mut().app().state.ui.md_preview.hits;
        hits.iter()
            .any(|(r, l)| l == "preview-caret" && r.expand(2.0).intersects(lowest))
    });
    shot(&mut h, "d2-caret");
}

#[test]
fn a_diagram_that_only_moves_waits_for_play_and_can_be_paused() {
    let note = "```d2\na -> b: {style.animated: true}\n```\n\n```d2\na -> b\n```\n";
    let light = |c: &mut AppConfig| c.theme = ThemePref::Light;
    let (_fx, mut h) = open_set(note, light, |h| count(h, "diagram") == 2);
    still(&mut h, "before play");
    assert_eq!(
        count(&mut h, "diagram-board-play"),
        1,
        "only where it moves"
    );
    assert_eq!(count(&mut h, "diagram-board-1"), 0, "no boards to turn");
    shot(&mut h, "d2-play-button");
    h.get_by_label("Play").click();
    moves(&mut h, "after play");
    shot(&mut h, "d2-pause-button");
    h.get_by_label("Pause").click();
    run(&mut h, 0.2);
    still(&mut h, "after pause");
}

#[test]
fn a_moving_picture_waits_for_play_and_moves_in_preview_live_and_viewer() {
    let gif = "R0lGODlhAgABAJEAANwAAAAA3P///wAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQEFAAAACwAAAAAAgABAAACAgQKACH5BAQUAAAALAAAAAACAAEAAAICTAoAOw==";
    let note = format!(
        "intro\n\n```d2\na: \"\" {{shape: image; icon: \"data:image/gif;base64,{gif}\"}}\n```\n"
    );
    let light = |c: &mut AppConfig| c.theme = ThemePref::Light;
    let (_fx, mut h) = open_set(&note, light, |h| count(h, "diagram-board-play") == 1);
    still(&mut h, "before play");
    shot(&mut h, "d2-moving-picture");
    h.get_by_label("Play").click();
    moves(&mut h, "the picture");
    let part = |h: &mut H| {
        let img = image::open(shot(h, &of_test("viewer"))).expect("png");
        img.into_rgba8().pixels().copied().collect()
    };
    open_viewer(&mut h);
    moves_in(&mut h, "the picture in the viewer", part);
    h.key_press(egui::Key::Escape);
    run(&mut h, 0.3);
    h.get_by_label("Pause").click();
    run(&mut h, 0.3);
    still(&mut h, "after pause");
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::SetViewMode(ViewMode::Live));
    until(&mut h, "the bar", |h| h.query_by_label("Play").is_some());
    h.get_by_label("Play").click();
    moves_in(&mut h, "the picture in Live", part);
    shot(&mut h, "d2-moving-picture-live");
}

#[test]
fn a_tour_waits_for_play_and_starts_with_the_autoplay_setting() {
    let (_fx, mut h) = open_set(TOUR, |_| {}, |h| count(h, "diagram-scrub") == 1);
    still(&mut h, "before play");
    assert_eq!(board_text(&mut h), 1, "the first board");
    h.get_by_label("Play the boards").click();
    until(&mut h, "the second board", |h| board_text(h) == 2);
    h.get_by_label("Pause").click();
    run(&mut h, 0.2);
    still(&mut h, "after pause");
    h.state_mut().app().state.config.d2_autoplay = true;
    until(&mut h, "autoplay", |h| h.query_by_label("Pause").is_some());
    until(&mut h, "the third board", |h| board_text(h) == 3);
}

#[test]
fn the_defaults_for_layout_theme_and_sketch_are_drawn_but_the_diagram_wins() {
    let own = "```d2\nvars: {d2-config: {layout-engine: elk; theme-id: 0; sketch: false}}\na -> b -> c; a -> c\n```\n";
    let free = "```d2\na -> b -> c; a -> c\n```\n";
    for (note, changes) in [(free, true), (own, false)] {
        let light = |c: &mut AppConfig| c.theme = ThemePref::Light;
        let (_fx, mut h) = open_set(note, light, |h| count(h, "diagram") == 1);
        let mut last = diagram_pixels(&mut h, &of_test("start"));
        type Set = fn(&mut AppConfig);
        let sets: [(&str, Set); 3] = [
            ("layout", |c| c.d2_layout = D2Layout::Dagre),
            ("theme", |c| c.d2_theme = "300".into()),
            ("sketch", |c| c.d2_sketch = true),
        ];
        for (name, set) in sets {
            set(&mut h.state_mut().app().state.config);
            let mut now = Vec::new();
            for _ in 0..100 {
                run(&mut h, 0.1);
                if !changes && !h.state_mut().app().state.ui.md_preview.images_mut().busy() {
                    run(&mut h, 0.1);
                    now = diagram_pixels(&mut h, &of_test(name));
                    break;
                }
                now = diagram_pixels(&mut h, &of_test(name));
                if now != last {
                    break;
                }
            }
            assert_eq!(now != last, changes, "{name}, {note}");
            last = now;
        }
    }
}

#[test]
fn the_settings_page_lists_the_d2_rows() {
    let (_fx, mut h) = open_set("# D\n", |_| {}, |_| true);
    let st = &mut h.state_mut().app().state;
    st.settings.open = true;
    st.settings.section = iron_sheets_app_core::settings_model::Section::Preview;
    st.settings.search = "D2".into();
    run(&mut h, 0.5);
    for row in ["Autoplay D2 animations", "D2 animation speed"] {
        assert!(h.query_all_by_label_contains(row).next().is_some(), "{row}");
    }
    shot(&mut h, "d2-settings");
}

#[test]
fn one_click_stops_a_line_that_moves_by_itself_and_the_next_starts_the_boards() {
    let note =
        "```d2\na: Aaa\na -> a2: {style.animated: true}\nlayers: {\n  x: { b: Bbb }\n}\n```\n";
    let (_fx, mut h) = open_note(note, ThemePref::Dark, true, |h| board_text(h) == 2);
    moves(&mut h, "the line moves by itself");
    h.get_by_label("Pause").click();
    run(&mut h, 0.2);
    still(&mut h, "one click stops the line");
    h.get_by_label("Play the boards").click();
    until(&mut h, "the other board", |h| board_text(h) == 1);
    h.get_by_label("Pause").click();
    run(&mut h, 0.2);
    still(&mut h, "after pause");
    h.get_by_label("Play the boards").click();
    until(&mut h, "the first board again", |h| board_text(h) == 2);
}
