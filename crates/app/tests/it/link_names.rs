use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;

type H = Harness<'static, Slot>;

const HOST: &str = "[md](My%20Note%202.md#Sec%201) and ![[img 1.png]]\n\n# Host\n\nWiki: [[My Note 2#Sec 1]], [[v1.2 notes]], [[2024-01-01]], [[doc file.pdf]] and [[img 1.png]].\n\nMarkdown: [md](My%20Note%202.md#Sec%201) and [angle](<v1.2 notes.md>).\n\n![[My Pics/img 1.png#x|120]]\n";

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn vault(fx: &Fx) {
    let n = fx.notes();
    std::fs::write(
        n.join("My Note 2.md"),
        "# My Note 2\n\nFirst.\n\n## Sec 1\n\nTarget text.\n",
    )
    .expect("write");
    std::fs::write(n.join("v1.2 notes.md"), "# v1.2\n\nVersion notes.\n").expect("write");
    std::fs::write(n.join("2024-01-01.md"), "# New year\n").expect("write");
    std::fs::write(n.join("doc file.pdf"), "%PDF-1.4\n").expect("write");
    std::fs::create_dir_all(n.join("My Pics")).expect("mkdir");
    std::fs::copy(
        fx.journal().join("picture.png"),
        n.join("My Pics").join("img 1.png"),
    )
    .expect("copy");
}

fn open(fx: &Fx, mode: ViewMode) -> H {
    vault(fx);
    let p = fx.notes().join("Host.md");
    std::fs::write(&p, HOST).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    st(&mut h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st(&mut h).commands.push(Command::SetViewMode(mode));
    settle(&mut h);
    wait(&mut h, "index", |h| {
        let s = st(h);
        !s.indexer.partial() && !s.indexer.status().scanning
    });
    h
}

fn wait(h: &mut H, what: &str, cond: impl Fn(&mut H) -> bool) {
    for _ in 0..800 {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timeout: {what}");
}

fn popup_ready(h: &mut H) -> bool {
    st(h).ui.page_popup.is_open() && h.query_by_label_contains("Loading").is_none()
}

fn hover_ctrl(h: &mut H, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    wait(h, "popup", popup_ready);
    for _ in 0..20 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn leave(h: &mut H) {
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.event(Event::PointerMoved(egui::pos2(1050.0, 700.0)));
    wait(h, "popup closed", |h| !st(h).ui.page_popup.is_open());
}

fn assert_found(h: &mut H, what: &str) {
    for missing in ["Note not found", "No preview for this file type"] {
        assert!(
            h.query_by_label_contains(missing).is_none(),
            "{what}: popup says {missing}"
        );
    }
}

fn assert_note_shown(h: &mut H) {
    assert!(
        !st(h).ui.page_popup.preview_rect().0.block_rects.is_empty(),
        "the popup shows the note"
    );
}

fn link_hit(h: &mut H, tip: &str) -> egui::Rect {
    st(h)
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, l)| l.strip_prefix("link:") == Some(tip))
        .map(|(r, _)| *r)
        .unwrap_or_else(|| panic!("no live link {tip}: {:?}", st(h).ui.md_preview.hits))
}

#[test]
fn preview_resolves_names_with_spaces_digits_and_files() {
    let fx = Fx::new();
    let mut h = open(&fx, ViewMode::Preview);
    wait(&mut h, "images painted", |h| {
        st(h).ui.md_preview.hits.iter().any(|(_, l)| l == "image")
    });
    let dead: Vec<String> = st(&mut h)
        .ui
        .md_preview
        .hits
        .iter()
        .filter(|(_, l)| l.ends_with("(not found)"))
        .map(|(_, l)| l.clone())
        .collect();
    assert!(dead.is_empty(), "dead links: {dead:?}");
    shot(&mut h, "u4-preview");
    let img = link_hit(&mut h, "img 1.png");
    hover_ctrl(&mut h, img.center());
    assert_found(&mut h, "wiki link to an image");
    shot(&mut h, "u4-popup-image");
    leave(&mut h);
    let md = link_hit(&mut h, "My%20Note%202.md#Sec%201");
    hover_ctrl(&mut h, md.center());
    assert_found(&mut h, "markdown link");
    assert_note_shown(&mut h);
    leave(&mut h);
    let pdf = link_hit(&mut h, "doc file.pdf");
    hover_ctrl(&mut h, pdf.center());
    assert!(h.query_by_label_contains("Note not found").is_none());
    assert!(h.query_by_label_contains("No preview for this file type").is_none());
}

fn caret_pos(h: &mut H, byte: usize) -> Pos2 {
    let id = st(h).tabs.active_tab().expect("tab").id;
    st(h)
        .ui
        .editor
        .caret_rect(id, byte)
        .expect("laid out")
        .center()
        + egui::vec2(3.0, 0.0)
}

fn ctrl_click(h: &mut H, pos: Pos2) {
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::COMMAND,
        });
        h.step();
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    settle(h);
}

fn active_name(h: &mut H) -> String {
    st(h)
        .tabs
        .active_path()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[test]
fn source_view_ctrl_hover_and_click_follow_markdown_and_embed_links() {
    let fx = Fx::new();
    let mut h = open(&fx, ViewMode::Source);
    let md = caret_pos(&mut h, HOST.find("Note%202").expect("md"));
    hover_ctrl(&mut h, md);
    assert_found(&mut h, "source markdown link");
    assert_note_shown(&mut h);
    shot(&mut h, "u4-popup-source-markdown");
    leave(&mut h);
    let bang = caret_pos(&mut h, HOST.find("![[img").expect("embed"));
    hover_ctrl(&mut h, bang);
    assert_found(&mut h, "source image embed");
    shot(&mut h, "u4-popup-source-image");
    h.event(Event::PointerMoved(md));
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    h.step();
    ctrl_click(&mut h, md);
    wait(&mut h, "My Note 2 opened", |h| {
        active_name(h) == "My Note 2.md"
    });
}
