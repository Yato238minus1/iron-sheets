use crate::common::*;
use iron_sheets::command::Command;
use std::time::Duration;

#[test]
fn opening_uses_the_prefetched_text_and_never_a_stale_one() {
    let fx = Fx::new();
    let a = fx.notes().join("A.md");
    let b = fx.notes().join("B.md");
    std::fs::write(&a, "# A\n\nalpha\n").expect("write");
    std::fs::write(&b, "# B\n\nbeta\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    {
        let st = &mut h.state_mut().app().state;
        st.docs.prefetch.request(&a);
        st.docs.prefetch.wait_idle(Duration::from_secs(30));
        st.docs.prefetch.request(&b);
        st.docs.prefetch.wait_idle(Duration::from_secs(30));
        assert!(st.docs.prefetch.has(&a) && st.docs.prefetch.has(&b));
        std::fs::write(&b, "# B\n\nbeta changed\n").expect("write");
        st.commands.push(Command::OpenPath {
            path: a.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::OpenPath {
            path: b.clone(),
            new_tab: true,
            line: None,
        });
    }
    settle(&mut h);
    for _ in wait_frames() {
        let docs = &h.state_mut().app().state.docs;
        if docs.checks_pending() + docs.reloading() == 0 {
            break;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    let st = &mut h.state_mut().app().state;
    assert_eq!(
        st.docs.get(&a).map(|d| d.text.as_str()),
        Some("# A\n\nalpha\n")
    );
    assert_eq!(
        st.docs.get(&b).map(|d| d.text.as_str()),
        Some("# B\n\nbeta changed\n"),
        "the changed file is read again"
    );
    let (reads, _) = st.docs.prefetch.counters();
    assert!(
        (3..=5).contains(&reads),
        "A and B prefetched, B read again, and each at most once more when its change is reported late: {reads}"
    );
    assert_eq!(st.docs.sync_loads, 0, "nothing is read on the UI thread");
}
