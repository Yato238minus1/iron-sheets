use crate::common::*;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

type H = egui_kittest::Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

#[test]
fn every_old_engine_value_shows_the_view_with_a_screen_reader() {
    for engine in ["legacy", "auto", "own"] {
        let fx = Fx::new();
        let p = fx.notes().join("Small.md");
        std::fs::write(&p, "# Small\n\nsome text\n").unwrap();
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.editor_engine = engine.into();
        o.config.restore_session = false;
        let mut h = harness(o);
        st(&mut h).indexer.wait_idle(Duration::from_secs(10));
        st(&mut h).commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st(&mut h)
            .commands
            .push(Command::SetViewMode(ViewMode::Source));
        settle(&mut h);
        let id = st(&mut h).tabs.active_tab().expect("tab").id;
        assert_eq!(
            st(&mut h).ui.editor.layout_text(id),
            Some("# Small\n\nsome text\n"),
            "{engine}: the view laid the note out"
        );
        assert!(st(&mut h).ui.editor.caret_rect(id, 0).is_some(), "{engine}");
        assert_eq!(
            st(&mut h).config.editor_engine,
            engine,
            "the field still loads and stays"
        );
    }
}

#[test]
fn settings_have_no_editor_engine_row() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = iron_sheets::settings::Section::Editor;
    settle(&mut h);
    assert!(
        h.query_by_label("Editor font").is_some(),
        "the Editor section is shown"
    );
    assert!(h.query_by_label("Editor engine").is_none());
}
