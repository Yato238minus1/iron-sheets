use crate::bignote_perf::status_mb;
use crate::common::*;
use crate::general::{frame, quiet, stats};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets::state::SidebarView;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn press(key: Key, modifiers: Modifiers) -> Vec<Event> {
    let mut v = vec![Event::ModifiersChanged(modifiers)];
    v.extend([true, false].map(|pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }));
    v.push(Event::ModifiersChanged(Modifiers::NONE));
    v
}

fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::ModifiersChanged(modifiers),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        },
    ]
}

fn click(h: &mut H, pos: Pos2, modifiers: Modifiers) -> Vec<Duration> {
    let mut v = vec![frame(h, vec![Event::PointerMoved(pos)])];
    v.push(frame(h, button(pos, true, modifiers)));
    v.push(frame(h, button(pos, false, modifiers)));
    v.push(frame(h, vec![Event::ModifiersChanged(Modifiers::NONE)]));
    v
}

fn row(h: &mut H, label: &str) -> Pos2 {
    h.step();
    while h.query_all_by_label(label).next().is_none() {
        frame(h, vec![Event::PointerMoved(egui::pos2(100.0, 400.0))]);
        frame(h, wheel(300.0));
        quiet(h);
        h.step();
    }
    h.get_all_by_label(label)
        .find(|n| n.accesskit_node().role() == Role::TreeItem)
        .unwrap_or_else(|| panic!("tree row {label}"))
        .rect()
        .center()
}

fn wheel(down: f32) -> Vec<Event> {
    vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -down),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    }]
}

fn frames(h: &mut H, n: usize, events: impl Fn(usize) -> Vec<Event>) -> String {
    let one = |k| {
        std::thread::sleep(Duration::from_millis(2));
        frame(h, events(k))
    };
    stats((0..n).map(one).collect())
}

fn until(h: &mut H, what: &str, done: impl Fn(&mut H) -> bool) -> String {
    let (t, mut v) = (Instant::now(), Vec::new());
    for _ in wait_frames() {
        v.push(frame(h, vec![]));
        if done(h) {
            return format!("after {:.1} ms, frames {}", ms(t.elapsed()), stats(v));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("{what}: never done");
}

fn say(what: &str, text: &str) {
    eprintln!("BIG {what}: {text}");
}

struct Big {
    fx: Fx,
    flat: PathBuf,
    hub: PathBuf,
    big: PathBuf,
}

fn big_workspace() -> Big {
    let fx = Fx::new();
    let words = "Some words of an ordinary note about topics.\n".repeat(30);
    for (root, first) in [(fx.notes(), 0), (fx.journal(), 100)] {
        for d in first..first + 100 {
            let dir = root.join(format!("d{d:03}"));
            std::fs::create_dir_all(&dir).expect("mkdir");
            for n in 0..60 {
                let hub = if n < 20 { "See [[Hub]] here.\n" } else { "" };
                let text = format!(
                    "# N {n}\n\n[[n{d:03}-{:03}]] [[n{:03}-{n:03}|other]] [[missing {n}]] #t{} #area/{}\n\n{hub}{words}",
                    (n + 1) % 60,
                    (d + 1) % 200,
                    n % 50,
                    d % 40,
                );
                std::fs::write(dir.join(format!("n{d:03}-{n:03}.md")), text).expect("write");
            }
        }
    }
    let flat = fx.notes().join("flat");
    std::fs::create_dir_all(&flat).expect("mkdir");
    for n in 0..5000 {
        let text = format!("# F {n}\n\n[[f{:04}]]\n", (n + 1) % 5000);
        std::fs::write(flat.join(format!("f{n:04}.md")), text).expect("write");
    }
    let hub = fx.notes().join("Hub.md");
    std::fs::write(&hub, "# Hub\n\nThe middle of it all.\n").expect("write");
    let big = fx.notes().join("Everything.md");
    let links: String = (0..3000)
        .map(|n| format!("- [[n{:03}-{:03}]]\n", n % 200, n % 60))
        .collect();
    std::fs::write(&big, format!("# Everything\n\n{links}")).expect("write");
    Big { fx, flat, hub, big }
}

fn started(b: &Big) -> H {
    let mut h = harness(b.fx.opts(vec![b.fx.notes(), b.fx.journal()]));
    let idle = st(&mut h).indexer.wait_idle(Duration::from_secs(60));
    assert!(idle, "indexed");
    quiet(&mut h);
    h
}

fn open(h: &mut H, path: &Path, new_tab: bool) -> String {
    let path = path.to_path_buf();
    st(h).commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab,
        line: None,
    });
    until(h, "open", |h| {
        st(h).tabs.active_path() == Some(&path) && !st(h).is_active_tab_loading()
    })
}

#[test]
fn big_start() {
    let b = big_workspace();
    let mb = status_mb("VmRSS:");
    for run in ["cold", "warm", "warm", "warm"] {
        let mut o = b.fx.opts(vec![b.fx.notes(), b.fx.journal()]);
        o.index_start_timeout = Duration::from_secs(1);
        let t = Instant::now();
        let mut h = harness(o);
        let built = ms(t.elapsed());
        let tree = until(&mut h, "tree", |h| !st(h).tree.has_pending_loads());
        let index = until(&mut h, "index", |h| {
            !st(h).indexer.status().scanning && st(h).indexer.idle()
        });
        let n = st(&mut h).indexer.index().read().len();
        say(
            "start",
            &format!(
                "{run}: harness {built:.1} ms, tree {tree}, index {index}, {n} notes, +{:.0} MB",
                status_mb("VmRSS:") - mb
            ),
        );
        st(&mut h).flush_session_async();
        quiet(&mut h);
    }
}

#[test]
fn big_palette() {
    let b = big_workspace();
    let mut h = started(&b);
    for (what, open, query) in [
        ("quick open", Command::QuickOpen, "n042-07"),
        ("quick open, no hit", Command::QuickOpen, "zzqqxx"),
        ("quick open, tags", Command::QuickOpen, "#area/3"),
        ("commands", Command::CommandPalette, "toggle"),
    ] {
        for run in 0..3 {
            st(&mut h).commands.push(open.clone());
            let shown = until(&mut h, what, |h| {
                st(h).palette.open && !st(h).palette.rows().is_empty()
            });
            let mut keys = Vec::new();
            for c in query.chars() {
                keys.push(frame(&mut h, vec![Event::Text(c.into())]));
                for _ in 0..12 {
                    std::thread::sleep(Duration::from_millis(2));
                    keys.push(frame(&mut h, vec![]));
                }
            }
            let rows = st(&mut h).palette.rows().len();
            say(
                what,
                &format!(
                    "run {run}: shown {shown}; typing {}; {rows} rows",
                    stats(keys)
                ),
            );
            frame(&mut h, press(Key::Escape, Modifiers::NONE));
            quiet(&mut h);
        }
    }
}

#[test]
fn big_search() {
    let b = big_workspace();
    let mut h = started(&b);
    for (query, run) in ["ordinary", "Hub", "nothing-has-this"]
        .into_iter()
        .flat_map(|q| (0..3).map(move |r| (q, r)))
    {
        st(&mut h)
            .commands
            .push(Command::GlobalSearch { query: None });
        quiet(&mut h);
        frame(&mut h, press(Key::A, Modifiers::COMMAND));
        let mut typed = Vec::new();
        for c in query.chars() {
            typed.push(frame(&mut h, vec![Event::Text(c.into())]));
            for _ in 0..10 {
                std::thread::sleep(Duration::from_millis(6));
                typed.push(frame(&mut h, vec![]));
            }
        }
        assert_eq!(st(&mut h).ui.search.model.query, query);
        let done = until(&mut h, "search", |h| {
            st(h).ui.search.model.status_finished()
        });
        let counts = st(&mut h).ui.search.model.counts();
        frame(&mut h, vec![Event::PointerMoved(egui::pos2(100.0, 400.0))]);
        let scroll = frames(&mut h, 60, |_| wheel(500.0));
        let down = frames(&mut h, 60, |_| press(Key::ArrowDown, Modifiers::NONE));
        say(
            "search",
            &format!(
                "{query:?} run {run}: {counts:?}; typing {}; done {done}; wheel {scroll}; arrow {down}",
                stats(typed)
            ),
        );
    }
}

#[test]
fn big_search_typing() {
    let b = big_workspace();
    let mut h = started(&b);
    let note = b.fx.notes().join("d000").join("n000-000.md");
    open(&mut h, &note, false);
    for query in ["ordinary", "typed"] {
        let query = Some(query.to_string());
        st(&mut h).commands.push(Command::GlobalSearch { query });
        frame(&mut h, vec![]);
        until(&mut h, "search", |h| {
            st(h).ui.search.model.status_finished()
        });
        st(&mut h).focus_editor = true;
        quiet(&mut h);
        for pause in [10, 63, 100] {
            let (mut keys, mut rest) = (Vec::new(), Vec::new());
            for (n, c) in "typed words ".chars().cycle().take(120).enumerate() {
                keys.push(frame(&mut h, vec![Event::Text(c.into())]));
                let wait = if n % 12 == 11 { pause } else { 10 };
                for _ in 0..wait {
                    std::thread::sleep(Duration::from_millis(8));
                    rest.push(frame(&mut h, vec![]));
                }
            }
            let counts = st(&mut h).ui.search.model.counts();
            say(
                "typing with results",
                &format!(
                    "{counts:?}, a word then {} ms: keys {}; between {}",
                    pause * 8,
                    stats(keys),
                    stats(rest)
                ),
            );
        }
    }
}

fn mark_flat(h: &mut H, b: &Big, first: usize, last: usize) -> Vec<Duration> {
    st(h).tree.set_expanded(&b.flat, true);
    until(h, "folder", |h| !st(h).tree.has_pending_loads());
    let name = format!("f{first:04}.md");
    let first = b.flat.join(&name);
    st(h).commands.push(Command::RevealInTree(first));
    quiet(h);
    let at = row(h, &name);
    click(h, at, Modifiers::NONE);
    let name = format!("f{last:04}.md");
    let end = b.flat.join(&name);
    st(h).commands.push(Command::RevealInTree(end));
    quiet(h);
    let at = row(h, &name);
    click(h, at, Modifiers::SHIFT)
}

#[test]
fn big_tree_marks() {
    let b = big_workspace();
    let mut h = started(&b);
    for count in [500, 1000, 4900] {
        let mark = mark_flat(&mut h, &b, 0, count - 1);
        say(
            "tree marks",
            &format!("{count}: shift click {}", stats(mark)),
        );
        say(
            "tree marks",
            &format!("{count}: idle {}", frames(&mut h, 60, |_| vec![])),
        );
        frame(&mut h, vec![Event::PointerMoved(egui::pos2(100.0, 400.0))]);
        let up = frames(&mut h, 60, |_| wheel(-200.0));
        say("tree marks", &format!("{count}: wheel {up}"));
        for n in 0..3 {
            std::fs::write(b.flat.join(format!("z{count}-{n}.md")), "x\n").expect("write");
            let gen_ = st(&mut h).tree.rows_gen();
            let took = until(&mut h, "new file", |h| st(h).tree.rows_gen() != gen_);
            say(
                "tree marks",
                &format!("{count}: a new file from outside {took}"),
            );
        }
        quiet(&mut h);
        let from = egui::pos2(100.0, 400.0);
        let mut drag = vec![frame(&mut h, button(from, true, Modifiers::NONE))];
        for k in 0..30 {
            let y = 400.0 - 5.0 * k as f32;
            drag.push(frame(
                &mut h,
                vec![Event::PointerMoved(egui::pos2(100.0, y))],
            ));
        }
        say(
            "tree marks",
            &format!("{count}: drag over the tree {}", stats(drag)),
        );
        frame(&mut h, press(Key::Escape, Modifiers::NONE));
        frame(&mut h, button(from, false, Modifiers::NONE));
        quiet(&mut h);
    }
}

#[test]
fn big_tree_delete_and_move() {
    let b = big_workspace();
    let mut h = started(&b);
    mark_flat(&mut h, &b, 0, 999);
    quiet(&mut h);
    let ask = frame(&mut h, press(Key::Delete, Modifiers::NONE));
    let asked = frames(&mut h, 5, |_| vec![]);
    say(
        "tree delete",
        &format!("1000: key {:.1} ms, question {asked}", ms(ask)),
    );
    let dialog = st(&mut h).dialogs.current.take();
    let Some(iron_sheets::core::dialogs::Dialog::Confirm { on_ok, .. }) = dialog else {
        panic!("a question");
    };
    st(&mut h).commands.extend(on_ok);
    let first = b.flat.join("f0000.md");
    let last = b.flat.join("f0999.md");
    let done = until(&mut h, "deleted", |h| {
        !first.exists()
            && !last.exists()
            && !st(h).has_pending_trash()
            && !st(h).tree.has_pending_loads()
    });
    say("tree delete", &format!("1000: done {done}"));
    say(
        "tree delete",
        &format!("1000: after {}", frames(&mut h, 200, |_| vec![])),
    );

    let menu = {
        mark_flat(&mut h, &b, 1000, 1999);
        let at = row(&mut h, "f1999.md");
        frame(&mut h, vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            let secondary = Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(&mut h, vec![secondary]);
        }
        frames(&mut h, 5, |_| vec![])
    };
    say("tree menu", &format!("1000 marked: open menu {menu}"));
    frame(&mut h, press(Key::Escape, Modifiers::NONE));
    quiet(&mut h);

    let to = b.fx.journal().join("d100");
    let moves: Vec<_> = (1000..2000)
        .map(|n| format!("f{n:04}.md"))
        .map(|n| (b.flat.join(&n), to.join(&n)))
        .collect();
    let end = moves[999].1.clone();
    st(&mut h).commands.push(Command::MoveMany {
        moves,
        links: Some(true),
        dnd: true,
    });
    let done = until(&mut h, "moved", |_| end.exists());
    say("tree move", &format!("1000 marked: {done}"));
    say(
        "tree move",
        &format!("1000: after {}", frames(&mut h, 300, |_| vec![])),
    );
}

#[test]
fn big_tree_new_file() {
    let b = big_workspace();
    let mut h = started(&b);
    st(&mut h).tree.set_expanded(&b.flat, true);
    until(&mut h, "folder", |h| !st(h).tree.has_pending_loads());
    let end = b.flat.join("f4900.md");
    st(&mut h).commands.push(Command::RevealInTree(end));
    quiet(&mut h);
    let idle = frames(&mut h, 60, |_| vec![]);
    say("tree new file", &format!("idle {idle}"));
    for n in 0..5 {
        std::fs::write(b.flat.join(format!("a{n}.md")), "x\n").expect("write");
        let gen_ = st(&mut h).tree.rows_gen();
        let took = until(&mut h, "new file", |h| st(h).tree.rows_gen() != gen_);
        say("tree new file", &format!("above the view {took}"));
    }
}

#[test]
fn big_tree_edits() {
    let b = big_workspace();
    let mut h = started(&b);
    st(&mut h).tree.set_expanded(&b.flat, true);
    until(&mut h, "folder", |h| !st(h).tree.has_pending_loads());
    let notes = b.fx.notes();
    let note = notes.join("d050/n050-030.md");
    open(&mut h, &note, false);
    for run in 0..3 {
        let reveal = if run % 2 == 0 {
            b.flat.join("f4900.md")
        } else {
            note.clone()
        };
        st(&mut h).commands.push(Command::RevealInTree(reveal));
        say("tree reveal", &frames(&mut h, 40, |_| vec![]));
    }
    for run in 0..3 {
        let (from, to) = (
            b.flat.join(format!("f{:04}.md", 100 + run)),
            b.flat.join(format!("renamed{run}.md")),
        );
        st(&mut h).commands.push(Command::Move {
            from,
            to: to.clone(),
            links: Some(true),
            dnd: false,
            over: iron_sheets::core::sidebar::moves::Over::No,
        });
        let shown = until(&mut h, "renamed", |h| {
            to.exists() && st(h).tree.rows().iter().any(|r| r.entry.path == to)
        });
        say(
            "tree rename",
            &format!("in the folder of 5000: shown {shown}"),
        );
        quiet(&mut h);
    }
    let to = notes.join("Middle.md");
    st(&mut h).commands.push(Command::Move {
        from: b.hub.clone(),
        to: to.clone(),
        links: Some(true),
        dnd: false,
        over: iron_sheets::core::sidebar::moves::Over::No,
    });
    let moved = until(&mut h, "renamed", |_| to.exists());
    let last = b.fx.journal().join("d199/n199-019.md");
    let rewritten = until(&mut h, "links", |h| {
        let said = st(h).notice.as_ref().map(|n| n.text.clone());
        said.is_some_and(|t| t.contains("4000"))
    });
    assert!(
        std::fs::read_to_string(&last)
            .expect("read")
            .contains("[[Middle]]")
    );
    let after = frames(&mut h, 300, |_| vec![]);
    say(
        "rename with 4000 links",
        &format!("moved {moved}; links {rewritten}; after {after}"),
    );
}

#[test]
fn big_outside() {
    let b = big_workspace();
    let mut h = started(&b);
    let hub = b.hub.clone();
    open(&mut h, &hub, false);
    for view in [SidebarView::Files, SidebarView::Links] {
        st(&mut h).commands.push(Command::SetSidebarView(view));
        quiet(&mut h);
        st(&mut h).tree.set_expanded(&b.flat, true);
        until(&mut h, "folder", |h| !st(h).tree.has_pending_loads());
        for (what, dir, name) in [("changed", 0, "n"), ("new", 1, "x")] {
            let before = st(&mut h).indexer.index().read().generation();
            for n in 0..1000 {
                let d = n / 20;
                let dir = if dir == 0 {
                    b.fx.notes().join(format!("d{d:03}"))
                } else {
                    b.flat.clone()
                };
                let p = dir.join(format!("{name}{d:03}-{:03}.md", n % 20));
                std::fs::write(p, format!("# New {view:?}\n\n[[Hub]] and [[f0001]] {n}\n"))
                    .expect("write");
            }
            let seen = until(&mut h, "seen", |h| {
                st(h).indexer.index().read().generation() != before && st(h).indexer.idle()
            });
            let after = frames(&mut h, 400, |_| vec![]);
            say(
                "outside",
                &format!("{view:?}, 1000 {what}: index {seen}; after {after}"),
            );
        }
    }
}

#[test]
fn big_links_view() {
    let b = big_workspace();
    let mut h = started(&b);
    let (hub, big) = (b.hub.clone(), b.big.clone());
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Links));
    quiet(&mut h);
    for run in 0..3 {
        for (what, note) in [("hub", &hub), ("3000 outgoing", &big)] {
            let opened = open(&mut h, note, false);
            let ready = until(&mut h, "links", |h| {
                let m = &st(h).ui.links.model;
                !m.is_pending() && m.rows().len() > 3000
            });
            frame(&mut h, vec![Event::PointerMoved(egui::pos2(100.0, 400.0))]);
            let idle = frames(&mut h, 60, |_| vec![]);
            let scroll = frames(&mut h, 60, |_| wheel(500.0));
            say(
                "links view",
                &format!(
                    "{what} run {run}: open {opened}; links {ready}; idle {idle}; wheel {scroll}"
                ),
            );
        }
    }
    for view in [
        SidebarView::Links,
        SidebarView::Outline,
        SidebarView::History,
        SidebarView::Tags,
        SidebarView::Files,
    ] {
        st(&mut h).commands.push(Command::SetSidebarView(view));
        st(&mut h).focus_editor = true;
        quiet(&mut h);
        for (what, text) in [("words", "plain words "), ("a link", "[[Hub]] x")] {
            let mut v = Vec::new();
            for c in text.chars() {
                v.push(frame(&mut h, vec![Event::Text(c.into())]));
                for _ in 0..8 {
                    std::thread::sleep(Duration::from_millis(5));
                    v.push(frame(&mut h, vec![]));
                }
            }
            let after = frames(&mut h, 400, |_| vec![]);
            say(
                "typing beside",
                &format!("{view:?}, {what}: {}; after {after}", stats(v)),
            );
        }
    }
}

#[test]
fn big_tabs() {
    let b = big_workspace();
    let mut h = started(&b);
    let mb = status_mb("VmRSS:");
    let notes: Vec<_> = (0..50)
        .map(|n| b.fx.notes().join(format!("d{n:03}/n{n:03}-001.md")))
        .collect();
    let mut opened = Vec::new();
    for n in &notes {
        st(&mut h).commands.push(Command::OpenPath {
            path: n.clone(),
            new_tab: true,
            line: None,
        });
        for _ in 0..6 {
            opened.push(frame(&mut h, vec![]));
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    say(
        "tabs",
        &format!(
            "50 opened: {}, +{:.0} MB",
            stats(opened),
            status_mb("VmRSS:") - mb
        ),
    );
    quiet(&mut h);
    let mut switched = Vec::new();
    for _ in 0..100 {
        st(&mut h).commands.push(Command::NextTab);
        switched.push(frame(&mut h, vec![]));
        switched.push(frame(&mut h, vec![]));
    }
    say("tabs", &format!("switched: {}", stats(switched)));
    say("tabs", &format!("idle: {}", frames(&mut h, 60, |_| vec![])));
    let mut closed = Vec::new();
    for _ in 0..40 {
        st(&mut h).commands.push(Command::CloseActiveTab);
        closed.push(frame(&mut h, vec![]));
        closed.push(frame(&mut h, vec![]));
    }
    say("tabs", &format!("closed: {}", stats(closed)));
}

#[test]
fn big_wiki_completion() {
    let b = big_workspace();
    let mut h = started(&b);
    let note = b.fx.notes().join("d050/n050-030.md");
    open(&mut h, &note, false);
    st(&mut h).focus_editor = true;
    quiet(&mut h);
    for run in 0..3 {
        for text in ["[[n042-07", "[[zzqqxx", "#area/3"] {
            frame(&mut h, press(Key::End, Modifiers::COMMAND));
            frame(&mut h, press(Key::Enter, Modifiers::NONE));
            let mut v = Vec::new();
            for c in text.chars() {
                v.push(frame(&mut h, vec![Event::Text(c.into())]));
                for _ in 0..10 {
                    std::thread::sleep(Duration::from_millis(3));
                    v.push(frame(&mut h, vec![]));
                }
            }
            say("completion", &format!("{text:?} run {run}: {}", stats(v)));
            frame(&mut h, press(Key::Escape, Modifiers::NONE));
            quiet(&mut h);
        }
    }
}
