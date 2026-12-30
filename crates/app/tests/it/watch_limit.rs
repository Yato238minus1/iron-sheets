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
