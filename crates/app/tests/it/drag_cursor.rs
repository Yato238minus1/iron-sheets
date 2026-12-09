use crate::common::*;
use egui::{CursorIcon, Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

type H = Harness<'static, Slot>;

const NOTE: &str = "# Drag\n\nSome text with a [[Welcome]] link and [a web link](https://example.org) here.\n\n$$\nA + B = C\n$$\n\nMore text below the formula.\n";

fn open(view: ViewMode) -> (Fx, H) {
    let fx = Fx::new();
    let path = fx.notes().join("Drag.md");
    std::fs::write(&path, NOTE).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.show_line_numbers = true;
    let mut h = harness(o);
    let st = &mut h.state_mut().app().state;
    st.indexer.wait_idle(Duration::from_secs(10));
    st.commands.push(Command::OpenPath {
        path,
        new_tab: false,
        line: None,
    });
    st.commands.push(Command::SetViewMode(view));
    settle(&mut h);
    (fx, h)
}

fn icon(h: &H) -> CursorIcon {
    h.output().platform_output.cursor_icon
}

fn button(h: &mut H, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

#[test]
fn the_pointer_stays_a_text_cursor_while_drag_selecting() {
    for view in [ViewMode::Source, ViewMode::Live] {
        let (_fx, mut h) = open(view);
        let editor = h.get_by_label("Note editor").rect();
        let tree = h
            .get_all_by_label("Welcome.md")
            .next()
            .expect("tree row")
            .rect();
        let tab_close = h.query_all_by_label("Close").next().map(|n| n.rect());
        let start = editor.min + egui::vec2(60.0, 50.0);
        h.event(Event::PointerMoved(start));
        h.step();
        button(&mut h, start, true);
        let mut stops = vec![
            ("text", start + egui::vec2(80.0, 0.0)),
            ("gutter", egui::pos2(editor.left() + 4.0, start.y + 20.0)),
            (
                "below the text",
                egui::pos2(editor.center().x, editor.bottom() - 10.0),
            ),
            ("sidebar row", tree.center()),
            (
                "sidebar edge",
                egui::pos2((tree.right() + editor.left()) / 2.0, tree.center().y),
            ),
            (
                "outside the editor",
                egui::pos2(editor.right() + 2.0, editor.top() - 30.0),
            ),
        ];
        stops.push(("the wiki link", start + egui::vec2(175.0, 0.0)));
        stops.push(("the formula", start + egui::vec2(362.0, 36.0)));
        if let Some(r) = tab_close {
            stops.push(("tab close button", r.center()));
        }
        for (what, p) in stops {
            h.event(Event::PointerMoved(p));
            h.step();
            h.step();
            assert_eq!(icon(&h), CursorIcon::Text, "{view:?}: dragging over {what}");
        }
        shot(&mut h, &format!("drag_cursor_{view:?}"));
        button(&mut h, tree.center(), false);
        h.event(Event::PointerMoved(tree.center()));
        h.step();
        h.step();
        assert_ne!(
            icon(&h),
            CursorIcon::Text,
            "{view:?}: after the drag the tree row has its own cursor"
        );
        let sel = h
            .state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .and_then(|t| t.cursor.clone())
            .expect("selection");
        assert!(sel.end > sel.start, "{view:?}: the drag selected text");
    }
}
