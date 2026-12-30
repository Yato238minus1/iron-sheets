use crate::common::*;
use egui::{Event, ImeEvent, Key};
use iron_sheets::command::Command;
use iron_sheets::sidebar::files::focused_row;
use std::path::PathBuf;

type H = egui_kittest::Harness<'static, Slot>;

fn type_text(h: &mut H, text: &str) {
    h.event(Event::Text(text.into()));
    h.run_steps(2);
}

fn pause(h: &mut H) {
    h.run_steps(24);
}

fn on(h: &H) -> Option<String> {
    focused_row(&h.ctx).map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
}

fn active(h: &mut H) -> Option<PathBuf> {
    h.state_mut().app().state.active_path()
}

#[test]
fn typing_on_the_tree_selects_the_next_row_that_starts_with_it() {
    let fx = Fx::new();
    let notes = fx.notes();
    for n in ["kale", "Kiwi", "kiwi pie", "kumquat", "yak"] {
        std::fs::write(notes.join(format!("{n}.md")), "x\n").expect("write");
    }
    for n in 0..200 {
        std::fs::write(notes.join(format!("m{n:03}.md")), "x\n").expect("write");
    }
    let mut h = harness_dt(fx.opts(vec![notes.clone()]), 0.05);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::FocusSidebar);
    settle(&mut h);
    assert!(on(&h).is_some(), "the tree has the keyboard");
    for want in ["kale.md", "Kiwi.md", "kiwi pie.md", "kumquat.md", "kale.md"] {
        type_text(&mut h, "K");
        assert_eq!(on(&h).as_deref(), Some(want));
    }
    pause(&mut h);
    type_text(&mut h, "k");
    type_text(&mut h, "u");
    assert_eq!(on(&h).as_deref(), Some("kumquat.md"));

    pause(&mut h);
    type_text(&mut h, "kiwi");
    assert_eq!(on(&h).as_deref(), Some("Kiwi.md"));
    h.key_press(Key::Space);
    type_text(&mut h, " ");
    type_text(&mut h, "p");
    assert_eq!(on(&h).as_deref(), Some("kiwi pie.md"));
    assert_eq!(
        active(&mut h),
        None,
        "a space inside the text opens nothing"
    );

    pause(&mut h);
    h.event(Event::Ime(ImeEvent::Commit("y".into())));
    h.run_steps(3);
    assert_eq!(on(&h).as_deref(), Some("yak.md"), "scrolled into view");

    pause(&mut h);
    h.key_press(Key::Space);
    settle(&mut h);
    assert_eq!(
        active(&mut h),
        Some(notes.join("yak.md")),
        "Space still opens"
    );
}
