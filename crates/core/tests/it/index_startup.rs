use iron_sheets_core::index::{IndexHandle, Indexer};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn make_tree(root: &Path, dirs: usize, notes: usize) {
    for d in 0..dirs {
        let dir = root
            .join(format!("a{:02}", d / 100))
            .join(format!("b{:02}", (d / 10) % 10))
            .join(format!("c{}", d % 10));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for n in 0..notes / dirs {
            let i = d * (notes / dirs) + n;
            std::fs::write(
                dir.join(format!("note-{i:05}.md")),
                format!(
                    "# Note {i}\n\nSee [[note-{:05}]] #tag{}\n\n## Part\n",
                    (i + 1) % notes,
                    i % 7
                ),
            )
            .expect("write");
        }
    }
}

fn poll_reader(
    h: IndexHandle,
    stop: Arc<AtomicBool>,
    t0: Instant,
) -> std::thread::JoinHandle<(Option<Duration>, Duration)> {
    std::thread::spawn(move || {
        let (mut queryable, mut max_hold, mut blocked_since) =
            (None, Duration::ZERO, None::<Instant>);
        while !stop.load(Ordering::Relaxed) {
            match h.index().try_read() {
                Some(g) => {
                    blocked_since = None;
                    if queryable.is_none() && !g.is_empty() {
                        queryable = Some(t0.elapsed());
                    }
                }
                None => {
                    let b = *blocked_since.get_or_insert_with(Instant::now);
                    max_hold = max_hold.max(b.elapsed());
                }
            }
            std::hint::spin_loop();
        }
        (queryable, max_hold)
    })
}

#[test]
fn reader_sees_a_held_write_lock() {
    let t = tempfile::tempdir().expect("tempdir");
    let ix = Indexer::spawn(vec![t.path().to_path_buf()], None, Arc::new(|| {}));
    assert!(ix.wait_idle(Duration::from_secs(10)));
    let stop = Arc::new(AtomicBool::new(false));
    let reader = poll_reader(ix.handle(), stop.clone(), Instant::now());
    std::thread::sleep(Duration::from_millis(10));
    {
        let a = ix.index();
        let _g = a.write();
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_millis(10));
    stop.store(true, Ordering::Relaxed);
    let (_, hold) = reader.join().expect("reader");
    assert!(hold >= Duration::from_millis(15), "saw only {hold:?}");
}

#[test]
fn cold_scan_is_queryable_while_it_still_runs() {
    let t = tempfile::tempdir().expect("tempdir");
    make_tree(t.path(), 60, 6000);
    let ix = Indexer::spawn(vec![t.path().to_path_buf()], None, Arc::new(|| {}));
    let h = ix.handle();
    let t0 = Instant::now();
    let seen = loop {
        if let Some(g) = h.index().try_read()
            && !g.is_empty()
        {
            break (g.len(), h.status().scanning && h.partial());
        }
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "index never became queryable"
        );
        std::thread::sleep(Duration::from_micros(100));
    };
    assert!(
        seen.1 && seen.0 < 6000,
        "first visible state: {} of 6000 notes, scanning and partial={}",
        seen.0,
        seen.1
    );
    assert!(ix.wait_idle(Duration::from_secs(60)));
    assert_eq!(ix.index().read().len(), 6000);
    assert!(!ix.partial(), "complete: search may run");
}

struct Run {
    queryable_ms: f64,
    done_ms: f64,
    max_hold_us: f64,
}

fn run(root: &Path, cache: &Path) -> Run {
    let t0 = Instant::now();
    let ix = Indexer::spawn(
        vec![root.to_path_buf()],
        Some(cache.to_path_buf()),
        Arc::new(|| {}),
    );
    let stop = Arc::new(AtomicBool::new(false));
    let reader = poll_reader(ix.handle(), stop.clone(), t0);
    while ix.status().scanning {
        std::thread::sleep(Duration::from_micros(200));
    }
    let done = t0.elapsed();
    assert!(ix.wait_idle(Duration::from_secs(60)), "index cache written");
    stop.store(true, Ordering::Relaxed);
    let (q, hold) = reader.join().expect("reader");
    Run {
        queryable_ms: q.unwrap_or(done).as_secs_f64() * 1e3,
        done_ms: done.as_secs_f64() * 1e3,
        max_hold_us: hold.as_secs_f64() * 1e6,
    }
}

#[test]
#[ignore = "perf measurement"]
fn cold_and_warm_index_20k() {
    let t = tempfile::tempdir().expect("tempdir");
    let root = match std::env::var_os("IS_BENCH_ROOT") {
        Some(r) => std::path::PathBuf::from(r),
        None => {
            let root = t.path().join("vault");
            make_tree(&root, 2000, 20_000);
            root
        }
    };
    let cache = t.path().join("idx.bin");
    for (label, n) in [("cold", 1), ("warm", 3)] {
        let runs: Vec<Run> = (0..n).map(|_| run(&root, &cache)).collect();
        for r in &runs {
            println!(
                "PERF index {label}: queryable {:.1} ms, done {:.1} ms, max lock hold {:.0} us",
                r.queryable_ms, r.done_ms, r.max_hold_us
            );
        }
    }
    let note = notes_in(&root).pop().expect("a note");
    for i in 0..3 {
        std::fs::write(&note, format!("# Changed {i}\n\n{}", "x".repeat(i))).expect("write");
        let r = run(&root, &cache);
        println!(
            "PERF index one changed note: queryable {:.1} ms, done {:.1} ms, max lock hold {:.0} us",
            r.queryable_ms, r.done_ms, r.max_hold_us
        );
    }
}

#[test]
fn a_rescan_with_one_changed_note_keeps_the_names_and_ids_of_the_others() {
    let t = tempfile::tempdir().expect("tempdir");
    let root = t.path().join("vault");
    make_tree(&root, 2, 20);
    let notes = notes_in(&root);
    let ix = indexed(&root);
    let h = ix.handle();
    let ids = || -> Vec<_> {
        let g = h.index().read();
        notes.iter().map(|p| g.by_path(p)).collect()
    };
    let (before, names) = (ids(), h.index().read().name_generation());
    std::fs::write(&notes[3], "# Another title\n\n[[note-00001]]\n").expect("write");
    ix.rescan();
    assert!(ix.wait_idle(Duration::from_secs(60)));
    assert_eq!(ids(), before);
    assert_eq!(h.index().read().name_generation(), names);
    let title = |p: &Path| {
        let g = h.index().read();
        g.by_path(p)
            .and_then(|id| g.get(id))
            .and_then(|m| m.title.as_deref().map(String::from))
    };
    assert_eq!(title(&notes[3]).as_deref(), Some("Another title"));
    assert!(title(&notes[4]).is_some_and(|t| t.starts_with("Note ")));

    let generation = || h.index().read().generation();
    let before = generation();
    std::fs::write(&notes[3], "# Another title\n\n[[note-00001]] and more\n").expect("write");
    ix.rescan();
    assert!(ix.wait_idle(Duration::from_secs(60)));
    assert!(generation() > before, "embeds look at their files again");

    std::fs::remove_file(&notes[5]).expect("remove");
    std::fs::write(root.join("new.md"), "# New\n").expect("write");
    ix.rescan();
    assert!(ix.wait_idle(Duration::from_secs(60)));
    assert_eq!(title(&notes[5]), None);
    assert_eq!(title(&root.join("new.md")).as_deref(), Some("New"));
    assert_eq!(h.index().read().len(), 20);
}

#[test]
#[ignore = "perf measurement"]
fn offline_bulk_add_of_20k_non_notes() {
    let t = tempfile::tempdir().expect("tempdir");
    let root = t.path().join("vault");
    make_tree(&root, 20, 200);
    let cache = t.path().join("idx.bin");
    run(&root, &cache);
    for d in 0..100 {
        let dir = root.join("img").join(format!("d{d:02}"));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for i in 0..200 {
            std::fs::write(dir.join(format!("p{i:03}.png")), b"x").expect("write");
        }
    }
    for label in ["bulk add", "unchanged"] {
        let r = run(&root, &cache);
        println!(
            "PERF index 20k non-notes {label}: done {:.1} ms, max lock hold {:.0} us",
            r.done_ms, r.max_hold_us
        );
    }
}

fn indexed(root: &Path) -> Indexer {
    let ix = Indexer::spawn(vec![root.to_path_buf()], None, Arc::new(|| {}));
    assert!(ix.wait_idle(Duration::from_secs(60)));
    ix
}

fn max_hold_while(ix: &Indexer, act: impl FnOnce()) -> (f64, f64) {
    let stop = Arc::new(AtomicBool::new(false));
    let reader = poll_reader(ix.handle(), stop.clone(), Instant::now());
    std::thread::sleep(Duration::from_millis(5));
    let t = Instant::now();
    act();
    assert!(ix.wait_idle(Duration::from_secs(60)));
    let done = t.elapsed().as_secs_f64() * 1e3;
    stop.store(true, Ordering::Relaxed);
    let (_, hold) = reader.join().expect("reader");
    (done, hold.as_secs_f64() * 1e6)
}

fn notes_in(dir: &Path) -> Vec<std::path::PathBuf> {
    let (mut out, mut todo) = (Vec::new(), vec![dir.to_path_buf()]);
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).expect("read_dir").flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out
}

#[test]
#[ignore = "perf measurement"]
fn outside_changes_of_5000_notes() {
    let t = tempfile::tempdir().expect("tempdir");
    let (vault, other) = (t.path().join("vault"), t.path().join("other"));
    make_tree(&vault, 100, 10_000);
    make_tree(&other, 50, 5_000);
    let ix = indexed(&vault);
    let sub = vault.join("new");
    std::fs::rename(&other, &sub).expect("rename");
    for label in ["appears", "unchanged"] {
        let (done, hold) = max_hold_while(&ix, || ix.file_changed(sub.clone()));
        println!(
            "PERF subtree of 5000 notes {label}: done {done:.1} ms, max lock hold {hold:.0} us"
        );
    }
    assert_eq!(ix.index().read().len(), 15_000);
    let paths = notes_in(&sub);
    for (i, p) in paths.iter().enumerate() {
        std::fs::write(p, format!("# Changed {i}\n\nSee [[note-00001]]\n")).expect("write");
    }
    let (done, hold) = max_hold_while(&ix, || {
        paths.iter().for_each(|p| ix.file_changed(p.clone()));
    });
    println!("PERF burst of 5000 changed notes: done {done:.1} ms, max lock hold {hold:.0} us");
    std::fs::remove_dir_all(&sub).expect("remove");
    let (done, hold) = max_hold_while(&ix, || ix.file_changed(sub.clone()));
    println!("PERF subtree of 5000 notes removed: done {done:.1} ms, max lock hold {hold:.0} us");
    assert_eq!(ix.index().read().len(), 10_000);
}

#[test]
#[ignore = "timing: run alone on two cores, for example with start /affinity 5"]
fn frames_during_a_scan() {
    let t = tempfile::tempdir().expect("tempdir");
    make_tree(t.path(), 200, 20_000);
    let work = |n: u64| (0..n).fold(1u64, |a, i| std::hint::black_box(a * 31 + i));
    let t0 = Instant::now();
    std::hint::black_box(work(5_000_000));
    let frame = (5_000_000.0 * 0.004 / t0.elapsed().as_secs_f64()) as u64;
    for run in 0..5 {
        if run == 3 {
            iron_sheets_core::window_thread::prefer_this_thread();
        }
        let t0 = Instant::now();
        let ix = Indexer::spawn(vec![t.path().to_path_buf()], None, Arc::new(|| {}));
        let mut ms = Vec::new();
        while !ix.wait_idle(Duration::from_micros(1)) {
            let t0 = Instant::now();
            std::thread::sleep(Duration::from_millis(12));
            std::hint::black_box(work(frame));
            ms.push(t0.elapsed().as_secs_f64() * 1e3);
            assert!(t0.elapsed() < Duration::from_secs(60));
        }
        let scan = t0.elapsed();
        ms.sort_by(f64::total_cmp);
        let at = |p: usize| ms.get(ms.len() * p / 100).copied().unwrap_or(0.0);
        println!(
            "run {run}, window thread preferred {}: {} frames of 12 ms pause and 4 ms work: median {:.1}, p95 {:.1}, p99 {:.1} ms; scan {scan:?}",
            run > 2,
            ms.len(),
            at(50),
            at(95),
            at(99)
        );
    }
}
