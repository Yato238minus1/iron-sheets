use crate::common::*;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets::core::sidebar::search_model::SearchRow;
use iron_sheets::state::{AppState, SidebarView};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn lines(h: &mut H) -> Vec<String> {
    let m = &st(h).ui.search.model;
    let text = |r: &SearchRow| match *r {
        SearchRow::File(g) => m.group(g).name.clone(),
        SearchRow::Hit(g, i) => format!("  {}", m.group(g).hits[i].line_text),
    };
    m.rows().iter().map(text).collect()
}

fn selected(h: &mut H) -> String {
    let row = st(h).ui.search.selected().expect("selected");
    lines(h)[row].clone()
}

fn until(h: &mut H, what: &str, done: impl Fn(&[String]) -> bool) {
    let t = Instant::now();
    loop {
        h.step();
        let now = lines(h);
        if done(&now) {
            return;
        }
        assert!(!now.is_empty(), "{what}: the results never go away");
        assert!(t.elapsed() < Duration::from_secs(20), "{what}: {now:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn started(files: usize) -> (Fx, H) {
    let fx = Fx::new();
    for n in 0..files {
        let text = format!("# N\n\nneedle {n}\n");
        std::fs::write(fx.notes().join(format!("n{n:03}.md")), text).expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    assert!(st(&mut h).indexer.wait_idle(Duration::from_secs(20)));
    let query = Some("needle".into());
    st(&mut h).commands.push(Command::GlobalSearch { query });
    until_found(&mut h, files);
    settle(&mut h);
    (fx, h)
}

fn until_found(h: &mut H, files: usize) {
    let t = Instant::now();
    while st(h).ui.search.counts() != (files, files) || !st(h).ui.search.status_finished() {
        assert!(t.elapsed() < Duration::from_secs(20), "found");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn results_follow_the_notes_and_keep_the_selection() {
    let (fx, mut h) = started(6);
    let note = |n: &str| fx.notes().join(n);
    st(&mut h).ui.search.set_selected(Some(7));
    assert_eq!(selected(&mut h), "  needle 3");

    let open = note("n001.md");
    st(&mut h).config.autosave = false;
    st(&mut h).commands.push(Command::OpenPath {
        path: open.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let doc = st(&mut h).docs.get_mut(&open).expect("open");
    assert!(doc.apply_edit(0..0, "a new needle\n"));
    until(&mut h, "typed, not saved", |l| {
        l.contains(&"  a new needle".into())
    });
    assert_eq!(selected(&mut h), "  needle 3");

    std::fs::write(note("n002.md"), "# N\n\nneedle changed outside\n").expect("write");
    until(&mut h, "changed outside", |l| {
        l.contains(&"  needle changed outside".into()) && !l.contains(&"  needle 2".into())
    });
    std::fs::write(note("a new one.md"), "needle in a new note\n").expect("write");
    until(&mut h, "added", |l| {
        l.contains(&"  needle in a new note".into())
    });
    std::fs::remove_file(note("n000.md")).expect("remove");
    until(&mut h, "deleted", |l| !l.contains(&"n000.md".into()));
    st(&mut h).commands.push(Command::Move {
        from: note("n005.md"),
        to: note("z.md"),
        links: Some(true),
        dnd: false,
        over: iron_sheets::core::sidebar::moves::Over::No,
    });
    until(&mut h, "renamed", |l| {
        l.contains(&"z.md".into()) && !l.contains(&"n005.md".into())
    });
    assert_eq!(selected(&mut h), "  needle 3");

    std::fs::remove_file(note("n003.md")).expect("remove");
    until(&mut h, "selected one deleted", |l| {
        !l.contains(&"n003.md".into())
    });
    assert_eq!(selected(&mut h), "  needle 4", "the next one");
    shot(&mut h, "search_fresh");
}

#[test]
fn the_rows_in_view_stay_when_results_above_come_and_go() {
    let (fx, mut h) = started(300);
    st(&mut h).ui.search.set_selected(Some(301));
    let at = egui::pos2(120.0, 400.0);
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -6000.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    settle(&mut h);
    let shown = |h: &mut H| {
        use egui_kittest::kittest::{NodeT, Queryable};
        let all = h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with("3: needle")));
        all.map(|n| {
            (
                n.accesskit_node().label().unwrap_or_default(),
                n.rect().top(),
            )
        })
        .collect::<Vec<_>>()
    };
    let before = shown(&mut h);
    assert!(before.len() > 5 && before[0].0 != "3: needle 0");
    for n in 0..3 {
        std::fs::write(fx.notes().join(format!("a{n}.md")), "needle needle\n").expect("write");
    }
    until(&mut h, "added above", |l| {
        l[0] == "a0.md" && l[6] == "a2.md"
    });
    settle(&mut h);
    let after = shown(&mut h);
    let same = |a: &(String, f32)| {
        let there = after.iter().find(|b| b.0 == a.0);
        there.is_some_and(|b| (a.1 - b.1).abs() < 1.0)
    };
    assert!(
        before[1..before.len() - 1].iter().all(same),
        "{before:?}\n{after:?}"
    );
}

#[test]
fn a_hidden_search_does_not_run() {
    let (fx, mut h) = started(3);
    let view = |h: &mut H, v| {
        st(h).commands.push(Command::SetSidebarView(v));
        settle(h);
    };
    view(&mut h, SidebarView::Files);
    let rev = st(&mut h).ui.search.rev();
    std::fs::write(fx.notes().join("n001.md"), "needle later\n").expect("write");
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1500) {
        h.step();
        assert!(st(&mut h).ui.search.status_finished());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(st(&mut h).ui.search.rev(), rev);
    view(&mut h, SidebarView::Search);
    until(&mut h, "shown again", |l| {
        l.contains(&"  needle later".into())
    });
}

#[test]
fn enter_held_on_a_result_does_not_type_into_the_opened_note() {
    let (fx, mut h) = started(3);
    let enter = |pressed| egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    h.event(enter(true));
    settle(&mut h);
    for _ in 0..5 {
        h.event(enter(true));
        h.step();
    }
    let path = st(&mut h).active_path().expect("a note is open");
    assert!(path.starts_with(fx.notes()));
    let text = |h: &mut H| st(h).docs.get(&path).expect("loaded").text.clone();
    let before = std::fs::read_to_string(&path).expect("read");
    assert_eq!(text(&mut h), before);
    h.event(enter(false));
    h.step();
    for _ in 0..3 {
        h.event(enter(true));
        h.step();
    }
    assert_eq!(
        text(&mut h).len(),
        before.len() + 3,
        "a new press types, and repeats"
    );
}
