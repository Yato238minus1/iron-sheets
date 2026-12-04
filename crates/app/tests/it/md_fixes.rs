use crate::common::*;
use egui::Rect;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::md::BlockKind;
use iron_sheets_core::config::ViewMode;
use std::path::PathBuf;

type H = Harness<'static, Slot>;

fn open_split(fx: &Fx, text: &str, caret: bool) -> (H, PathBuf) {
    let p = fx.notes().join("A.md");
    std::fs::write(&p, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.preview_show_caret = caret;
    let mut h = harness(o);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    (h, p)
}

#[test]
fn an_empty_sub_bullet_is_a_bullet_not_a_heading() {
    let fx = Fx::new();
    let (mut h, p) = open_split(&fx, "- item\n  -\n- next\n\ntext\n", false);
    let (_, doc) = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .parsed(&p)
        .expect("parsed");
    assert!(
        !doc.blocks
            .iter()
            .any(|b| matches!(b.kind, BlockKind::Heading { .. })),
        "{doc:#?}"
    );
    assert_eq!(doc.blocks[1].containers.len(), 2);
    shot(&mut h, "u6-empty-subbullet");
}

fn caret(h: &mut H) -> Rect {
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, l)| l == "preview-caret")
        .map(|(r, _)| *r)
        .expect("a caret in the preview")
}

#[test]
fn a_trailing_space_keeps_the_preview_caret_on_its_row() {
    let fx = Fx::new();
    let text = "foo\nbar baz\n";
    let (mut h, _) = open_split(&fx, text, true);
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(3..3);
    }
    settle(&mut h);
    let before = caret(&mut h);
    h.get_by_role(Role::MultilineTextInput).type_text(" ");
    settle(&mut h);
    let after = caret(&mut h);
    assert!(
        (after.center().y - before.center().y).abs() < 1.0 && after.left() >= before.left() - 0.5,
        "the caret stays after foo: {before:?} -> {after:?}"
    );
    shot(&mut h, "u6-caret-trailing-space");
}

#[test]
fn ligature_arrows_in_a_task_bullet_do_not_trap_the_preview_caret() {
    let fx = Fx::new();
    let text = "- [x] also happens sometimes in source view ->\nwhen typing it \"jumps\" down a bit, but tries to\n";
    let p = fx.notes().join("A.md");
    std::fs::write(&p, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.preview_show_caret = true;
    o.config.module_ligatures = true;
    o.config.ligatures_in_preview = true;
    let mut h = harness(o);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);

    let before_arrow = text.find("->").expect("arrow");
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(before_arrow..before_arrow);
    }
    settle(&mut h);
    let at_arrow = caret(&mut h);

    let end = text.trim_end_matches('\n').len();
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(end..end);
    }
    settle(&mut h);
    let at_end = caret(&mut h);

    assert!(
        at_end.center().y > at_arrow.bottom() - 1.0,
        "preview caret must move past -> onto the next row: at_arrow={at_arrow:?}, at_end={at_end:?}"
    );
    shot(&mut h, "u6-caret-ligature-arrow");
}
