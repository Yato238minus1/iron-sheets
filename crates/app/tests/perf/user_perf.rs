use crate::bignote_perf::status_mb;
use crate::common::*;
use crate::general::{frame, quiet, stats};
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

fn note(i: usize, kb: usize) -> String {
    let mut s = format!("# Note {i}\n\n");
    let mut k = 0;
    while s.len() < kb << 10 {
        s.push_str(&format!(
            "## Part {k}\n\nSome *plain* text about topic{} with [[N{}]] and `code`.\n\n- one\n- two\n\n",
            (i + k) % 97,
            (i + 1) % 20
        ));
        k += 1;
    }
    s
}

#[test]
fn switching_between_20_open_notes() {
    for mode in [ViewMode::Source, ViewMode::Preview, ViewMode::Split] {
        let fx = Fx::new();
        let paths: Vec<_> = (0..20)
            .map(|i| fx.notes().join(format!("N{i}.md")))
            .collect();
        for (i, p) in paths.iter().enumerate() {
            std::fs::write(p, note(i, 20)).expect("write");
        }
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.default_view = mode;
        let mut h = harness(o);
        quiet(&mut h);
        let start = status_mb("VmRSS:");
        for p in &paths {
            h.state_mut().app().state.commands.push(Command::OpenPath {
                path: p.clone(),
                new_tab: true,
                line: None,
            });
            quiet(&mut h);
        }
        let opened = status_mb("VmRSS:");
        let tabs = h.state_mut().app().state.tabs.tabs.len();
        assert!(tabs >= 20, "{tabs} tabs");
        let (mut switch, mut next) = (Vec::new(), Vec::new());
        for k in 0..60 {
            let st = &mut h.state_mut().app().state;
            st.commands.push(Command::ActivateTab((k * 7) % tabs));
            switch.push(frame(&mut h, vec![]));
            for _ in 0..3 {
                next.push(frame(&mut h, vec![]));
                std::thread::sleep(Duration::from_millis(3));
            }
        }
        eprintln!(
            "USER switch between {tabs} tabs, {mode:?}: switch frame {}; next 3 {}; RSS {start:.0} MB -> {opened:.0} MB",
            stats(switch),
            stats(next)
        );
    }
}

#[test]
fn searching_5000_notes() {
    let fx = Fx::new();
    for i in 0..5000 {
        let dir = fx.notes().join(format!("d{:02}", i % 50));
        std::fs::create_dir_all(&dir).expect("dir");
        let mut t = note(i, 2);
        if i % 100 == 0 {
            t.push_str("a needle here\n");
        }
        std::fs::write(dir.join(format!("S{i}.md")), t).expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &h.state_mut().app().state;
    assert!(st.indexer.wait_idle(Duration::from_secs(60)), "indexed");
    quiet(&mut h);
    for query in ["needle", "topic1", "nothing-has-this"] {
        for run in 0..3 {
            let st = &mut h.state_mut().app().state;
            st.commands.push(Command::GlobalSearch {
                query: Some(String::new()),
            });
            quiet(&mut h);
            let st = &mut h.state_mut().app().state;
            st.commands.push(Command::GlobalSearch {
                query: Some(query.into()),
            });
            let (t, mut frames, mut first) = (Instant::now(), Vec::new(), None);
            for _ in wait_frames() {
                frames.push(frame(&mut h, vec![]));
                let s = &h.state_mut().app().state.ui.search.model;
                if s.query == query && s.counts().0 > 0 {
                    first.get_or_insert(t.elapsed());
                }
                if s.query == query && s.status_finished() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            let s = &h.state_mut().app().state.ui.search.model;
            eprintln!(
                "USER search {query:?} in 5000 notes, run {run}: {:?} hits/files, first {first:.1?}, done {:.1?}; frames {}",
                s.counts(),
                t.elapsed(),
                stats(frames)
            );
        }
    }
}
