use crate::common::*;
use egui::{Event, Key, Modifiers};
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;

type H = egui_kittest::Harness<'static, Slot>;

const NOTE: &str = "intro\nmove me\noutro\n";

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn text(h: &mut H, s: &str) {
    h.event(Event::Text(s.into()));
    settle(h);
}

fn key(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

fn source(h: &mut H, fx: &Fx) -> String {
    let p = fx.notes().join("Source.md");
    st(h).docs.get(&p).expect("doc").text.clone()
}

fn open_with_second_line_selected(fx: &Fx) -> H {
    std::fs::write(fx.notes().join("Source.md"), NOTE).expect("source");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Source.md"),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    wait_background_idle(&mut h);
    key(&mut h, Modifiers::COMMAND, Key::Home);
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    key(&mut h, Modifiers::SHIFT, Key::End);
    h
}

fn from_palette(h: &mut H, query: &str, title: &str) {
    st(h).commands.push(Command::CommandPalette);
    settle(h);
    text(h, query);
    assert_eq!(st(h).palette.rows()[0].name, title);
    key(h, Modifiers::NONE, Key::Enter);
}

#[test]
fn the_selection_is_extracted_into_a_new_note_from_the_palette() {
    let fx = Fx::new();
    let mut h = open_with_second_line_selected(&fx);
    from_palette(
        &mut h,
        "extract sel",
        "Extract selection into a new note...",
    );
    text(&mut h, "Moved");
    shot(&mut h, "extract_name");
    key(&mut h, Modifiers::NONE, Key::Enter);
    wait_until(&mut h, "the link", |h| source(h, &fx).contains("[[Moved]]"));
    settle(&mut h);
    assert_eq!(source(&mut h, &fx), "intro\n[[Moved]]\noutro\n");
    let made = std::fs::read_to_string(fx.notes().join("Moved.md")).expect("new note");
    assert_eq!(made, "move me");
    shot(&mut h, "extract_done");
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(source(&mut h, &fx), NOTE, "one undo step");
}

#[cfg(feature = "calendar")]
#[test]
fn a_template_is_picked_and_inserted_from_the_palette() {
    let fx = Fx::new();
    let dir = fx.notes().join("Templates");
    std::fs::create_dir_all(&dir).expect("templates");
    std::fs::write(dir.join("Meeting.md"), "## Meeting in {{title}}").expect("template");
    std::fs::write(dir.join("Review.md"), "## Review").expect("template");
    let mut h = open_with_second_line_selected(&fx);
    from_palette(&mut h, "insert templ", "Insert template...");
    wait_until(&mut h, "the templates", |h| st(h).palette.rows().len() == 2);
    settle(&mut h);
    shot(&mut h, "template_picker");
    text(&mut h, "meet");
    key(&mut h, Modifiers::NONE, Key::Enter);
    wait_until(&mut h, "the template", |h| {
        source(h, &fx).contains("Meeting")
    });
    settle(&mut h);
    assert_eq!(source(&mut h, &fx), "intro\n## Meeting in Source\noutro\n");
    shot(&mut h, "template_done");
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(source(&mut h, &fx), NOTE, "one undo step");
}
