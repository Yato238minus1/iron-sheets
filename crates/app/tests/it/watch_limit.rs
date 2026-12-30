use crate::common::*;
use egui_kittest::kittest::Queryable;

#[test]
fn watch_limit_notice_is_persistent_and_offers_rescan() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    wait_background_idle(&mut h);
    assert!(
        h.query_by_label("File watching limit reached").is_none(),
        "no notice while watching works"
    );

    h.state_mut().app().state.watch_limit_forced = true;
    settle(&mut h);
    for _ in 0..40 {
        h.step();
    }
    assert!(h.query_by_label("File watching limit reached").is_some());
    shot(&mut h, "watch-limit-notice");

    wait_background_idle(&mut h);
    h.get_by_label("Rescan").click();
    wait_until(&mut h, "the Rescan command ran", |h| {
        let status = &h.state_mut().app().state.status;
        status
            .current()
            .is_some_and(|m| m.text.contains("Rescanning"))
    });
}

#[test]
fn a_file_made_before_its_folder_is_watched_shows_up() {
    use iron_sheets_core::watch::Watcher;
    let fx = Fx::new();
    let notes = fx.notes();
    let mut h = harness(fx.opts(vec![notes.clone()]));
    wait_until(&mut h, "files watched", |h| {
        let watcher = &h.state_mut().app().state.watcher;
        watcher.as_ref().is_some_and(Watcher::registered)
    });
    wait_background_idle(&mut h);
    let watch = |h: &mut egui_kittest::Harness<'static, Slot>, roots: &[std::path::PathBuf]| {
        let watcher = &mut h.state_mut().app().state.watcher;
        watcher.as_mut().expect("watcher").set_roots(roots);
    };
    watch(&mut h, &[]);
    std::thread::sleep(std::time::Duration::from_millis(500));
    let early = notes.join("Early bird.md");
    std::fs::write(&early, "x").expect("write");
    watch(&mut h, &[notes]);
    let shown = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let index = h.state_mut().app().state.indexer.index();
        let indexed = index.read().has_file(&early);
        (
            indexed,
            h.query_all_by_label("Early bird.md").next().is_some(),
        )
    };
    let start = std::time::Instant::now();
    loop {
        let at = shown(&mut h);
        if at == (true, true) {
            break;
        }
        assert!(start.elapsed().as_secs() < 20, "in (index, tree): {at:?}");
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
