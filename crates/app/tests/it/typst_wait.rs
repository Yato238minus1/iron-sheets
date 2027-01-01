use crate::common::*;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;

#[test]
fn first_render_shows_a_page_placeholder() {
    let fx = Fx::new();
    let p = fx.notes().join("Wait.typ");
    std::fs::write(
        &p,
        "= Wait\nSome text.\n#for _ in range(3000) { for _ in range(3000) {} }\n",
    )
    .expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "the compiling... cue", |h| {
        h.query_by_label("compiling...").is_some()
    });
    let waiting = {
        let st = &h.state_mut().app().state;
        st.tabs.active_tab().is_some_and(|t| {
            st.ui
                .typst_preview
                .doc_id(t.id)
                .and_then(|d| st.typst.document(d))
                .is_none()
        })
    };
    let s = shot(&mut h, "typst_first_render_placeholder");
    eprintln!(
        "waiting for first snapshot: {waiting}; screenshot {}",
        s.display()
    );
    assert!(waiting, "test needs the first compile to still be running");
    assert!(
        h.query_by_label("compiling...").is_some(),
        "initial compile shows compiling... cue"
    );
}
