use crate::bignote_perf::status_mb;
use crate::common::*;
use crate::general::{frame, note_100k, quiet, stats};
use egui::Event;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use iron_sheets_core::watch::FsEvent;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn key(key: egui::Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        })
        .to_vec()
}

fn wheel(down: f32) -> Vec<Event> {
    vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -down),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    }]
}

fn frames(h: &mut H, n: usize, events: impl Fn(usize) -> Vec<Event>) -> String {
    stats((0..n).map(|k| frame(h, events(k))).collect())
}

fn until(h: &mut H, what: &str, done: impl Fn(&mut H) -> bool) -> (Duration, String) {
    let (t, mut v) = (Instant::now(), Vec::new());
    for _ in wait_frames() {
        v.push(frame(h, vec![]));
        if done(h) {
            return (t.elapsed(), stats(v));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("{what}: never done");
}

fn many_files(fx: &Fx) -> (Vec<PathBuf>, PathBuf) {
    let mut dirs = Vec::new();
    for d in 0..150 {
        let dir = fx.notes().join(format!("d{d:03}"));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for n in 0..100 {
            let hit = if n == 50 { "a needle here\n" } else { "" };
            std::fs::write(
                dir.join(format!("n{d:03}-{n:03}.md")),
                format!(
                    "# N {n}\n\n[[n{d:03}-000]] #t{}\n\n{hit}{}",
                    n % 5,
                    "Some words of an ordinary note about topics.\n".repeat(40)
                ),
            )
            .expect("write");
        }
        dirs.push(dir);
    }
    let flat = fx.notes().join("flat");
    std::fs::create_dir_all(&flat).expect("mkdir");
    for n in 0..5000 {
        std::fs::write(flat.join(format!("f{n:04}.md")), format!("# F {n}\n")).expect("write");
    }
    (dirs, flat)
}

#[test]
fn a_workspace_of_20000_files() {
    let fx = Fx::new();
    let (dirs, flat) = many_files(&fx);
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &h.state_mut().app().state;
    assert!(st.indexer.wait_idle(Duration::from_secs(60)), "indexed");
    quiet(&mut h);
    let loaded = |h: &mut H| !h.state_mut().app().state.tree.has_pending_loads();
    let rows = |h: &mut H| h.state_mut().app().state.tree.rows().len();
    h.state_mut().app().state.tree.set_expanded(&flat, true);
    let (t, f) = until(&mut h, "folder", loaded);
    eprintln!("FEEL tree: folder of 5000 shown after {:.1} ms, {f}", ms(t));
    quiet(&mut h);
    for d in &dirs {
        h.state_mut().app().state.tree.set_expanded(d, true);
    }
    let (t, f) = until(&mut h, "150 folders", loaded);
    eprintln!(
        "FEEL tree: 150 more folders open after {:.1} ms, {f}; rows {}",
        ms(t),
        rows(&mut h)
    );
    let t = Instant::now();
    let settle: Vec<_> = (0..150)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(10));
            frame(&mut h, vec![])
        })
        .collect();
    eprintln!(
        "FEEL tree: the {:.1} s after it: {}",
        t.elapsed().as_secs_f64(),
        stats(settle)
    );
    eprintln!(
        "FEEL tree: all open, idle {}",
        frames(&mut h, 100, |_| vec![])
    );
    frame(&mut h, vec![Event::PointerMoved(egui::pos2(100.0, 400.0))]);
    eprintln!(
        "FEEL tree: all open, wheel {}",
        frames(&mut h, 100, |_| wheel(300.0))
    );
    let mut toggles = Vec::new();
    for k in 0..10 {
        let tree = &mut h.state_mut().app().state.tree;
        tree.set_expanded(&dirs[1], k % 2 == 1);
        toggles.push(frame(&mut h, vec![]));
        quiet(&mut h);
    }
    eprintln!("FEEL tree: one folder toggled {}", stats(toggles));
    let mut opened = Vec::new();
    for k in 0..10 {
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: dirs[k * 10].join(format!("n{:03}-007.md", k * 10)),
            new_tab: false,
            line: None,
        });
        opened.push(frame(&mut h, vec![]));
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(3));
            opened.push(frame(&mut h, vec![]));
        }
    }
    eprintln!("FEEL tree: note opened, row revealed {}", stats(opened));

    for (what, files) in [
        (
            "1000 changed in 150 folders",
            dirs.iter()
                .flat_map(|d| {
                    let n = d
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    (0..7).map(move |i| d.join(format!("n{}-{i:03}.md", &n[1..])))
                })
                .take(1000)
                .collect::<Vec<_>>(),
        ),
        (
            "1000 changed in the folder of 5000",
            (0..1000)
                .map(|n| flat.join(format!("f{n:04}.md")))
                .collect(),
        ),
        (
            "1000 new in the folder of 5000",
            (0..1000)
                .map(|n| flat.join(format!("g{n:04}.md")))
                .collect(),
        ),
    ] {
        for f in &files {
            std::fs::write(f, "# Changed\n\nnew [[text]]\n").expect("write");
        }
        let evs = files.iter().cloned().map(FsEvent::Changed).collect();
        let t = Instant::now();
        iron_sheets::App::handle_fs(&mut h.state_mut().app().state, evs);
        let handled = t.elapsed();
        let after: Vec<_> = (0..300)
            .map(|_| {
                std::thread::sleep(Duration::from_millis(3));
                frame(&mut h, vec![])
            })
            .collect();
        eprintln!(
            "FEEL burst: {what}: handled {:.1} ms, 300 frames after {}",
            ms(handled),
            stats(after)
        );
    }

    let st = &h.state_mut().app().state;
    assert!(st.indexer.wait_idle(Duration::from_secs(60)), "indexed");
    quiet(&mut h);
    for run in 0..3 {
        h.state_mut().app().state.commands.push(Command::QuickOpen);
        let shown = |h: &mut H| !h.state_mut().app().state.palette.rows().is_empty();
        let (t, f) = until(&mut h, "quick open", shown);
        let mut keys = Vec::new();
        let mut waits = Vec::new();
        for c in "n042-07".chars() {
            let t = Instant::now();
            keys.push(frame(&mut h, vec![Event::Text(c.into())]));
            let names = |h: &mut H| {
                let p = &h.state_mut().app().state.palette;
                p.rows().iter().map(|r| r.name.clone()).collect::<Vec<_>>()
            };
            let (mut seen, mut at) = (names(&mut h), t.elapsed());
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(1));
                keys.push(frame(&mut h, vec![]));
                let now = names(&mut h);
                if now != seen {
                    (seen, at) = (now, t.elapsed());
                }
            }
            waits.push(at);
        }
        let p = &h.state_mut().app().state.palette;
        let first = p.rows().first().map(|r| r.name.clone());
        eprintln!(
            "FEEL quick open, run {run}: rows after {:.1} ms, {f}; key until its rows {}; frames {}; first {first:?}",
            ms(t),
            stats(waits),
            stats(keys)
        );
        frame(&mut h, key(egui::Key::Escape));
        quiet(&mut h);
    }
    for query in ["needle", "ordinary", "nothing-has-this"] {
        for run in 0..3 {
            for q in ["", query] {
                let st = &mut h.state_mut().app().state;
                st.commands.push(Command::GlobalSearch {
                    query: Some(q.into()),
                });
                if q.is_empty() {
                    quiet(&mut h);
                }
            }
            let (t, mut v, mut first) = (Instant::now(), Vec::new(), None);
            for _ in wait_frames() {
                v.push(frame(&mut h, vec![]));
                let s = &h.state_mut().app().state.ui.search.model;
                if s.query == query && s.counts().0 > 0 {
                    first.get_or_insert(t.elapsed());
                }
                if s.query == query && s.status_finished() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            let done = t.elapsed();
            let after = frames(&mut h, 60, |_| vec![]);
            let s = &h.state_mut().app().state.ui.search.model;
            eprintln!(
                "FEEL search {query:?}, run {run}: {:?} hits/files, first {first:.1?}, done {done:.1?}; frames {}; after {after}",
                s.counts(),
                stats(v)
            );
        }
    }
}

fn mixed_note(i: usize, kb: usize) -> String {
    let mut s = format!("# Mixed {i}\n\n");
    let mut k = 0;
    while s.len() < kb << 10 {
        s.push_str(&format!(
            "## Part {k}\n\nSome *plain* text about topic{k} with [[Mixed{}]], $x_{k}^{i} + alpha$ and `code`.\n\n![[pic{i}_{}.png]]\n\n$$\nsum_(k=0)^{k} x_k^{i} / {}\n$$\n\n```rust\nfn part{k}(x: u32) -> u32 {{\n    let y = x * {i}; // note\n    y + 1\n}}\n```\n\n| a | b |\n|-|-|\n| {k} | $y^{k}$ |\n\n- [ ] task\n\n",
            (i + 1) % 10,
            k % 5,
            k + 1
        ));
        k += 1;
    }
    s
}

#[test]
fn ten_mixed_notes_switched_and_typed_in() {
    for mode in [
        ViewMode::Source,
        ViewMode::Live,
        ViewMode::Preview,
        ViewMode::Split,
    ] {
        let fx = Fx::new();
        let mut paths = Vec::new();
        for i in 0..10u8 {
            for k in 0..5u8 {
                let img = image::RgbImage::from_fn(1600, 1000, |x, y| {
                    image::Rgb([(x / 7) as u8, (y / 5) as u8, i * 20 + k])
                });
                img.save(fx.notes().join(format!("pic{i}_{k}.png")))
                    .expect("png");
            }
            let p = fx.notes().join(format!("Mixed{i}.md"));
            std::fs::write(&p, mixed_note(usize::from(i), 20)).expect("write");
            paths.push(p);
        }
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.default_view = mode;
        let mut h = harness(o);
        quiet(&mut h);
        let start = (status_mb("VmRSS:"), status_mb("RssAnon:"));
        let mut opening = Vec::new();
        for p in &paths {
            h.state_mut().app().state.commands.push(Command::OpenPath {
                path: p.clone(),
                new_tab: true,
                line: None,
            });
            for _ in 0..60 {
                opening.push(frame(&mut h, vec![]));
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let opened = (status_mb("VmRSS:"), status_mb("RssAnon:"));
        let tabs = h.state_mut().app().state.tabs.tabs.len();
        let (mut switch, mut next) = (Vec::new(), Vec::new());
        for k in 0..60 {
            let st = &mut h.state_mut().app().state;
            st.commands.push(Command::ActivateTab((k * 7) % tabs));
            switch.push(frame(&mut h, vec![]));
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(3));
                next.push(frame(&mut h, vec![]));
            }
        }
        eprintln!(
            "FEEL mixed {mode:?}: opening frames {}; switch {}; next 5 {}; RSS/anon {:.0}/{:.0} -> {:.0}/{:.0} MB",
            stats(opening),
            stats(switch),
            stats(next),
            start.0,
            start.1,
            opened.0,
            opened.1
        );
        let path = h.state_mut().app().state.active_path().expect("a note");
        let text = std::fs::read_to_string(&path).expect("read");
        let mid = text[text.len() / 2..]
            .find("plain* text")
            .map_or(0, |k| text.len() / 2 + k + 7);
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(mid..mid);
        }
        quiet(&mut h);
        let (mut keys, mut rest) = (Vec::new(), Vec::new());
        for k in 0..60 {
            if mode == ViewMode::Preview {
                h.state_mut().app().state.commands.push(Command::ApplyEdit {
                    path: path.clone(),
                    range: mid + k..mid + k,
                    insert: "a".into(),
                    select: None,
                });
                keys.push(frame(&mut h, vec![]));
            } else {
                keys.push(frame(&mut h, vec![Event::Text("a".into())]));
            }
            for _ in 0..if k % 6 == 5 { 60 } else { 12 } {
                std::thread::sleep(Duration::from_millis(4));
                rest.push(frame(&mut h, vec![]));
            }
        }
        eprintln!(
            "FEEL mixed {mode:?}: key {}; frames between {}",
            stats(keys),
            stats(rest)
        );
        let st = &h.state_mut().app().state;
        assert!(st.docs.get(&path).is_some_and(|d| d.version > 30), "typed");
    }
}

#[test]
fn links_to_5000_missing_files() {
    let missing: String = (0..5000)
        .map(|i| format!("Line {i} links to [a file](gone/file{i}.md) that is not there.\n\n"))
        .collect();
    let there = missing.replace("](gone/", "](https://example.org/");
    for mode in [ViewMode::Preview, ViewMode::Split] {
        for (what, text) in [("missing", &missing), ("web", &there)] {
            let fx = Fx::new();
            let p = fx.notes().join("Links.md");
            std::fs::write(&p, text).expect("write");
            let mut o = fx.opts(vec![fx.notes()]);
            o.config.default_view = mode;
            let mut h = harness(o);
            let st = &h.state_mut().app().state;
            assert!(st.indexer.wait_idle(Duration::from_secs(60)), "indexed");
            quiet(&mut h);
            h.state_mut().app().state.commands.push(Command::OpenPath {
                path: p.clone(),
                new_tab: true,
                line: None,
            });
            let (t, mut v, mut rest) = (Instant::now(), Vec::new(), 0);
            for _ in wait_frames() {
                v.push(frame(&mut h, vec![]));
                let md = &h.state_mut().app().state.ui.md_preview;
                let done = md.parsed(&p).is_some() && md.unlaid == 0;
                rest = if done { rest + 1 } else { 0 };
                if rest > 50 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            let laid = t.elapsed();
            let total: Duration = v.iter().sum();
            let steady = frames(&mut h, 100, |_| vec![]);
            frame(&mut h, vec![Event::PointerMoved(egui::pos2(900.0, 400.0))]);
            let scrolled = frames(&mut h, 100, |_| wheel(120.0));
            eprintln!(
                "FEEL 5000 {what} links {mode:?}: laid out {:.0} ms in {} frames, {:.0} ms of work, {}; steady {steady}; wheel {scrolled}",
                ms(laid),
                v.len(),
                ms(total),
                stats(v)
            );
        }
    }
}

#[test]
fn wheel_right_after_opening_5mb_in_split() {
    let mut text = String::new();
    while text.len() < 5 << 20 {
        text.push_str(&note_100k());
    }
    for run in 0..3 {
        let fx = Fx::new();
        let p = fx.notes().join("Big.md");
        std::fs::write(&p, &text).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.default_view = ViewMode::Split;
        let mut h = harness(o);
        quiet(&mut h);
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        let shown = |h: &mut H| {
            !h.state_mut()
                .app()
                .state
                .ui
                .md_preview
                .block_rects
                .is_empty()
        };
        let (t, f) = until(&mut h, "text", shown);
        frame(&mut h, vec![Event::PointerMoved(egui::pos2(900.0, 400.0))]);
        let mut parts = Vec::new();
        for _ in 0..4 {
            let v = (0..60).map(|_| {
                std::thread::sleep(Duration::from_millis(4));
                frame(&mut h, wheel(120.0))
            });
            parts.push(stats(v.collect()));
        }
        eprintln!(
            "FEEL 5 MB Split, run {run}: text after {:.1} ms, {f}; wheel, 60 frames each: {}",
            ms(t),
            parts.join(" | ")
        );
    }
}

fn long_table(rows: usize) -> String {
    let mut s = String::from(
        "# Data\n\n| Id | Name | Amount | Date | Link | Remark |\n|-|:-|-:|:-:|-|-|\n",
    );
    for i in 0..rows {
        s.push_str(&format!(
            "| {i} | Item *{i}* | {}.50 | 2026-0{}-11 | [[Ideas]] | some words about item {i} |\n",
            i * 7,
            i % 9 + 1
        ));
    }
    s.push_str("\nAfter the table.\n");
    s
}

fn long_code(rows: usize) -> String {
    let mut s = String::from("# Code\n\n```rust\n");
    for i in 0..rows {
        s.push_str(&format!(
            "    let value_{i} = compute(\"text {i}\", {i} + 1); // remark {i}\n"
        ));
    }
    s.push_str("```\n\nAfter the code.\n");
    s
}

#[test]
fn a_long_table_opened_scrolled_and_typed_in() {
    opened_scrolled_and_typed_in(&[
        ("table of 200 rows", long_table(200)),
        ("table of 1000 rows", long_table(1000)),
        ("table of 5000 rows", long_table(5000)),
    ]);
}

#[test]
fn a_long_code_block_opened_scrolled_and_typed_in() {
    opened_scrolled_and_typed_in(&[
        ("code of 1000 lines", long_code(1000)),
        ("code of 5000 lines", long_code(5000)),
        ("code of 50000 lines", long_code(50_000)),
    ]);
}

fn opened_scrolled_and_typed_in(notes: &[(&str, String)]) {
    for (what, text) in notes {
        for mode in [ViewMode::Preview, ViewMode::Split, ViewMode::Live] {
            let fx = Fx::new();
            let p = fx.notes().join("Long.md");
            std::fs::write(&p, text).expect("write");
            let mut o = fx.opts(vec![fx.notes()]);
            o.config.default_view = mode;
            let mut h = harness(o);
            let st = &h.state_mut().app().state;
            assert!(st.indexer.wait_idle(Duration::from_secs(60)), "indexed");
            quiet(&mut h);
            let before = status_mb("RssAnon:");
            h.state_mut().app().state.commands.push(Command::OpenPath {
                path: p.clone(),
                new_tab: true,
                line: None,
            });
            let open: Vec<_> = (0..150)
                .map(|_| {
                    std::thread::sleep(Duration::from_millis(3));
                    frame(&mut h, vec![])
                })
                .collect();
            let steady = frames(&mut h, 60, |_| vec![]);
            frame(&mut h, vec![Event::PointerMoved(egui::pos2(900.0, 400.0))]);
            let scrolled = frames(&mut h, 100, |_| wheel(300.0));
            let mid = text[text.len() / 2..]
                .find(if text.contains("some words") {
                    "some words"
                } else {
                    "remark"
                })
                .map_or(0, |k| text.len() / 2 + k + 3);
            if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
                t.pending_cursor = Some(mid..mid);
            }
            quiet(&mut h);
            let (mut keys, mut rest) = (Vec::new(), Vec::new());
            for k in 0..30 {
                let events = if mode == ViewMode::Preview {
                    h.state_mut().app().state.commands.push(Command::ApplyEdit {
                        path: p.clone(),
                        range: mid + k..mid + k,
                        insert: "a".into(),
                        select: None,
                    });
                    vec![]
                } else {
                    vec![Event::Text("a".into())]
                };
                keys.push(frame(&mut h, events));
                for _ in 0..if k % 5 == 4 { 60 } else { 12 } {
                    std::thread::sleep(Duration::from_millis(4));
                    rest.push(frame(&mut h, vec![]));
                }
            }
            rest.sort();
            let slow: Duration = rest.iter().filter(|d| ms(**d) > 8.0).sum();
            eprintln!(
                "FEEL {what} {mode:?}: opening {}; steady {steady}; wheel {scrolled}; key {}; between {}, over 8 ms {} times, {:.0} ms in all; anon +{:.0} MB",
                stats(open),
                stats(keys),
                stats(rest.clone()),
                rest.iter().filter(|d| ms(**d) > 8.0).count(),
                ms(slow),
                status_mb("RssAnon:") - before
            );
            let st = &h.state_mut().app().state;
            assert!(st.docs.get(&p).is_some_and(|d| d.version > 20), "typed");
        }
    }
}

#[test]
fn a_table_of_60_pictures_scrolled() {
    let fx = Fx::new();
    let mut text = String::from("| n | picture |\n|-|-|\n");
    for i in 0..60_u32 {
        image::RgbImage::from_fn(900, 600, |x, y| {
            image::Rgb([(x * i) as u8, (y + i) as u8, (x ^ y) as u8])
        })
        .save(fx.notes().join(format!("p{i}.png")))
        .expect("png");
        text.push_str(&format!("| {i} | ![[p{i}.png]] |\n"));
    }
    let path = fx.notes().join("Pictures.md");
    std::fs::write(&path, &text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.default_view = ViewMode::Preview;
    let mut h = harness(o);
    quiet(&mut h);
    let before = status_mb("RssAnon:");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    let slow_frames = |h: &mut H, n: usize, events: &dyn Fn(usize) -> Vec<Event>| {
        let v = (0..n).map(|k| {
            std::thread::sleep(Duration::from_millis(5));
            frame(h, events(k))
        });
        stats(v.collect())
    };
    let opening = slow_frames(&mut h, 200, &|_| vec![]);
    let at_rest = h.state_mut().app().state.ui.md_preview.images_started();
    let steady = frames(&mut h, 60, |_| vec![]);
    frame(&mut h, vec![Event::PointerMoved(egui::pos2(900.0, 400.0))]);
    let wheel = slow_frames(&mut h, 400, &|k| match k % 4 {
        0 => wheel(120.0),
        _ => vec![],
    });
    eprintln!(
        "FEEL table of 60 pictures Preview: opening {opening}; steady {steady}; wheel {wheel}; pictures at rest {at_rest}, at the end {}; anon +{:.0} MB",
        h.state_mut().app().state.ui.md_preview.images_started(),
        status_mb("RssAnon:") - before
    );
}
