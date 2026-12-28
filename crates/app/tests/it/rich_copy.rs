use crate::common::*;
use egui::{Event, Modifiers, PointerButton, pos2};
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets::preview::markdown::rich::{Rich, Sink};
use iron_sheets_core::config::ViewMode;
use std::sync::{Arc, Mutex};

type H = Harness<'static, Slot>;
type Got = Arc<Mutex<Vec<Rich>>>;

const NOTE: &str = "# Title\n\nSome **bold** and [web](https://example.org) $x^2$\n\n```mermaid\ngraph TD\nA-->B\n```\n\n```rust\nfn main() {}\n```\n\n![pic](p.png)\n\nlast [local](/home/me/x.md) line\n";

fn open(note: &str) -> (Fx, H, Got) {
    let fx = Fx::new();
    image::RgbaImage::from_pixel(60, 30, image::Rgba([200, 10, 10, 255]))
        .save(fx.notes().join("p.png"))
        .expect("png");
    let p = fx.notes().join("Rich.md");
    std::fs::write(&p, note).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    settle(&mut h);
    wait_background_idle(&mut h);
    (fx, h, Got::default())
}

fn button(h: &mut H, pos: egui::Pos2, pressed: bool) {
    h.event(Event::PointerMoved(pos));
    h.step();
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn rect(h: &mut H, i: usize) -> egui::Rect {
    let st = &mut h.state_mut().app().state;
    let r = &st.ui.md_preview.block_rects;
    r.iter().find(|(k, _)| *k == i).expect("painted").1
}

fn select(h: &mut H, from: usize, to: usize) {
    let (a, b) = (rect(h, from), rect(h, to));
    button(h, a.min + egui::vec2(1.0, 2.0), true);
    let end = pos2(b.max.x + 300.0, b.max.y - 2.0);
    h.event(Event::PointerMoved(end));
    h.step();
    button(h, end, false);
}

fn listen(h: &mut H, got: &Got) {
    let got = got.clone();
    h.state_mut().app().state.ui.md_preview.rich.sink = Some(Sink {
        room: || 32 << 20,
        upgrade: Arc::new(move |r, _| {
            got.lock().expect("lock").push(r);
            Ok(true)
        }),
    });
}

fn texts(h: &H) -> Vec<String> {
    let c = h.output().platform_output.commands.iter();
    c.filter_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    })
    .collect()
}

fn copied(h: &mut H, got: &Got) -> Rich {
    let now = texts(h);
    for _ in wait_frames() {
        h.step();
        assert_eq!(texts(h), Vec::<String>::new(), "the text is set once");
        if !h.state_mut().app().state.ui.md_preview.rich.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut got = got.lock().expect("lock");
    assert_eq!(got.len(), 1);
    let r = got.remove(0);
    assert_eq!(now, [&*r.plain], "the text is there at once");
    r
}

#[test]
fn a_preview_selection_is_copied_as_html_with_pictures_and_the_same_text() {
    let (fx, mut h, got) = open(NOTE);

    select(&mut h, 0, 5);
    h.event(Event::Copy);
    h.step();
    let before = texts(&h);
    assert_eq!(before.len(), 1, "without a rich clipboard: text as ever");
    listen(&mut h, &got);
    h.event(Event::Copy);
    h.step();
    let r = copied(&mut h, &got);
    assert_eq!(r.plain, before[0], "plain text is unchanged");
    let html = &r.html;
    let has = |s: &str| assert!(html.contains(s), "{s} in {}", &html[..html.len().min(3000)]);
    has("<h1>Title</h1>");
    has("<strong>bold</strong>");
    has("<a href=\"https://example.org\">web</a>");
    has("width=\"60\" height=\"30\" alt=\"pic\">");
    has("last local line</p>");
    if cfg!(feature = "typst") {
        has("alt=\"$x^2$\"");
    }
    if cfg!(feature = "codehl") {
        has("<span style=\"color:#cf222e\">fn</span>");
    }
    let pictures =
        1 + usize::from(cfg!(feature = "typst")) + usize::from(cfg!(feature = "mermaid"));
    assert_eq!(html.matches("src=\"data:image/").count(), pictures);
    assert!(!html.contains("/home/") && !html.contains("file:"));
    assert!(!html.contains(&*fx.notes().to_string_lossy()));
    assert!(r.png.is_none());
}

#[test]
fn one_selected_picture_offers_the_picture_itself() {
    let (_fx, mut h, got) = open("text\n\n![pic](p.png)\n\nmore\n");
    listen(&mut h, &got);
    let r = rect(&mut h, 1);
    button(&mut h, r.min + egui::vec2(20.0, 3.0), true);
    h.event(Event::PointerMoved(r.min + egui::vec2(30.0, 27.0)));
    h.step();
    button(&mut h, r.min + egui::vec2(30.0, 27.0), false);
    h.event(Event::Copy);
    h.step();
    let r = copied(&mut h, &got);
    let png = image::load_from_memory(&r.png.expect("png")).expect("read");
    assert_eq!((png.width(), png.height()), (60, 30));
    assert!(r.html.contains("alt=\"pic\">"), "{}", r.html);
    assert_eq!(r.plain, "pic");
}

#[test]
fn the_command_copies_the_whole_note_with_its_source_as_text() {
    let (_fx, mut h, got) = open("- a\n- **b**\n");
    listen(&mut h, &got);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::CopyRich);
    h.step();
    let r = copied(&mut h, &got);
    assert!(
        r.html
            .ends_with("<ul><li>a</li><li><strong>b</strong></li></ul>"),
        "{}",
        r.html
    );
    assert_eq!(r.plain, "- a\n- **b**\n");
}

#[test]
fn an_empty_note_leaves_the_clipboard_alone_and_says_so() {
    let (_fx, mut h, got) = open("\n");
    listen(&mut h, &got);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::CopyRich);
    h.step();
    assert_eq!(texts(&h), Vec::<String>::new());
    let st = &h.state_mut().app().state;
    let said = st.status.current().map(|m| m.text.as_str());
    assert_eq!(said, Some("Nothing to copy: the note is empty"));
    assert!(!st.ui.md_preview.rich.busy());
}
