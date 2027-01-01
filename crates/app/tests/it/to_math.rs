use crate::common::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use std::path::Path;
use std::time::{Duration, Instant};

const DRAWING: &str = r##"{
  "type": "excalidraw",
  "version": 2,
  "elements": [
    {"id": "a", "type": "text", "x": 100, "y": 100, "width": 20, "height": 25, "text": "a", "fontSize": 20},
    {"id": "bar", "type": "freedraw", "x": 90, "y": 135, "width": 40, "height": 0, "points": [[0,0],[20,0],[40,0]]},
    {"id": "b", "type": "text", "x": 100, "y": 145, "width": 20, "height": 25, "text": "b", "fontSize": 20},
    {"id": "e1", "type": "freedraw", "x": 160, "y": 128, "width": 30, "height": 0, "points": [[0,0],[15,0],[30,0]]},
    {"id": "e2", "type": "freedraw", "x": 160, "y": 140, "width": 30, "height": 0, "points": [[0,0],[15,0],[30,0]]},
    {"id": "c", "type": "text", "x": 210, "y": 122, "width": 20, "height": 25, "text": "c", "fontSize": 20},
    {"id": "far", "type": "rectangle", "x": 400, "y": 300, "width": 40, "height": 40}
  ],
  "appState": {"viewBackgroundColor": "#ffffff"}
}
"##;

type H = egui_kittest::Harness<'static, Slot>;

fn wait(h: &mut H, what: &str, mut cond: impl FnMut(&mut H) -> bool) {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(20) {
        h.step();
        if cond(h) {
            settle(h);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for: {what}");
}

fn result(h: &mut H) -> Option<String> {
    h.state_mut().app().state.ui.to_math.typst()
}

fn screen(h: &mut H, p: [f32; 2]) -> Pos2 {
    h.state_mut()
        .app()
        .state
        .ui
        .to_math
        .frame
        .expect("viewer frame")
        .to_screen(p)
}

fn drag(h: &mut H, pts: &[Pos2]) {
    h.event(Event::PointerMoved(pts[0]));
    h.step();
    h.event(Event::PointerButton {
        pos: pts[0],
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for &p in &pts[1..] {
        h.event(Event::PointerMoved(p));
        h.step();
    }
    let last = pts[pts.len() - 1];
    h.event(Event::PointerButton {
        pos: last,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn click(h: &mut H, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
}

fn copied(h: &mut H) -> Option<String> {
    for _ in 0..5 {
        let got = h
            .output()
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(s) => Some(s.clone()),
                _ => None,
            });
        if got.is_some() {
            return got;
        }
        h.step();
    }
    None
}

fn open(fx: &Fx, name: &str) -> (H, std::path::PathBuf) {
    let p = fx.notes().join(name);
    std::fs::write(&p, DRAWING).expect("write drawing");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    wait(&mut h, "drawing rendered", |h| {
        h.state_mut().app().state.docs.get(&p).is_some()
            && h.state_mut().app().state.ui.excalidraw_preview.in_flight() == 0
            && h.query_by_label("To math").is_some()
    });
    settle(&mut h);
    (h, p)
}

fn convert_rect(h: &mut H, a: [f32; 2], b: [f32; 2]) {
    h.get_by_label("To math").click();
    settle(h);
    h.get_by_label("Rectangle").click();
    settle(h);
    let (a, b) = (screen(h, a), screen(h, b));
    drag(h, &[a, Pos2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0), b]);
}

fn doc(h: &mut H, p: &Path) -> String {
    h.state_mut()
        .app()
        .state
        .docs
        .get(p)
        .map(|d| d.text.clone())
        .unwrap_or_default()
}

#[test]
fn all_strokes_convert_and_copy_only_the_math() {
    let fx = Fx::new();
    let (mut h, _) = open(&fx, "Formula.excalidraw");
    let info = iron_sheets::command::all_commands()
        .iter()
        .find(|c| c.id == "excalidraw.to_math")
        .expect("palette command");
    assert!(
        (info.make)(&h.state_mut().app().state.tabs).is_some(),
        "palette offers the command on a drawing"
    );
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::ExcalidrawToMath);
    wait(&mut h, "recognised", |h| result(h).is_some());
    assert_eq!(
        result(&mut h).as_deref(),
        Some("- ="),
        "All reads strokes only, not typed text"
    );
    h.key_press(Key::Escape);
    settle(&mut h);
    convert_rect(&mut h, [80.0, 90.0], [250.0, 180.0]);
    wait(&mut h, "recognised with text", |h| {
        result(h).as_deref() == Some("frac(a, b) = c")
    });
    assert!(h.query_by_label("Insert into drawing").is_some());
    shot(&mut h, "to-math-dialog");
    h.state_mut().app().state.ui.to_math.latex = Some(false);
    h.event(Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    assert_eq!(copied(&mut h).as_deref(), Some("frac(a, b) = c"));
    settle(&mut h);
    assert!(
        !h.state_mut().app().state.ui.to_math.open,
        "Enter copies and closes"
    );

    convert_rect(&mut h, [80.0, 90.0], [250.0, 180.0]);
    wait(&mut h, "recognised again", |h| {
        result(h).is_some() && h.state_mut().app().state.ui.to_math.open
    });
    h.get_by_label("LaTeX").click();
    h.step();
    h.get_by_label("Copy").click();
    h.step();
    let got = copied(&mut h).expect("copied");
    assert_eq!(got, "\\frac{a}{b} = c");
    assert!(!got.contains('$') && !got.ends_with('\n'));
}

#[test]
fn rectangle_lasso_and_click_select_parts_of_the_drawing() {
    let fx = Fx::new();
    let (mut h, _) = open(&fx, "Parts.excalidraw");
    h.get_by_label("To math").click();
    settle(&mut h);
    assert!(h.query_by_label("Rectangle").is_some());
    let (a, b) = (screen(&mut h, [80.0, 90.0]), screen(&mut h, [140.0, 180.0]));
    drag(
        &mut h,
        &[a, Pos2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0), b],
    );
    wait(&mut h, "rectangle result", |h| result(h).is_some());
    assert_eq!(result(&mut h).as_deref(), Some("frac(a, b)"));
    settle(&mut h);
    shot(&mut h, "to-math-rectangle");
    h.key_press(Key::Escape);
    settle(&mut h);

    h.get_by_label("To math").click();
    settle(&mut h);
    h.get_by_label("Lasso").click();
    settle(&mut h);
    let loop_pts: Vec<Pos2> = [
        [200.0, 110.0],
        [245.0, 110.0],
        [245.0, 160.0],
        [200.0, 160.0],
        [200.0, 112.0],
    ]
    .iter()
    .map(|p| screen(&mut h, *p))
    .collect();
    drag(&mut h, &loop_pts);
    wait(&mut h, "lasso result", |h| {
        result(h).as_deref() == Some("c")
    });
    h.key_press(Key::Escape);
    settle(&mut h);

    h.get_by_label("To math").click();
    settle(&mut h);
    h.get_by_label("Click elements").click();
    settle(&mut h);
    for p in [[175.0, 128.0], [175.0, 140.0]] {
        let s = screen(&mut h, p);
        click(&mut h, s);
    }
    assert_eq!(h.state_mut().app().state.ui.to_math.selected.len(), 2);
    shot(&mut h, "to-math-click-selected");
    h.get_by_label("Convert").click();
    wait(&mut h, "click result", |h| {
        result(h).as_deref() == Some("=")
    });
    h.key_press(Key::Escape);
    settle(&mut h);

    h.get_by_label("To math").click();
    settle(&mut h);
    let (a, b) = (
        screen(&mut h, [300.0, 200.0]),
        screen(&mut h, [380.0, 260.0]),
    );
    drag(&mut h, &[a, b]);
    wait(&mut h, "nothing state", |h| {
        h.query_by_label("Nothing recognised").is_some()
    });
    shot(&mut h, "to-math-nothing");
}

#[test]
fn insert_into_a_note_under_a_heading_and_into_the_drawing() {
    let fx = Fx::new();
    let (mut h, p) = open(&fx, "Insert.excalidraw");
    let before = doc(&mut h, &p);
    convert_rect(&mut h, [80.0, 90.0], [250.0, 180.0]);
    wait(&mut h, "recognised", |h| {
        result(h).is_some() && h.query_by_label("Insert into note...").is_some()
    });
    h.get_by_label("Insert into note...").click();
    settle(&mut h);
    h.get_by_label("Note:").click();
    h.step();
    h.event(Event::Text("Reading".into()));
    settle(&mut h);
    h.get_all_by_label("Reading.md")
        .last()
        .expect("suggestion")
        .click();
    settle(&mut h);
    h.get_by_role(egui::accesskit::Role::ComboBox).click();
    settle(&mut h);
    h.get_by_label("Books").click();
    settle(&mut h);
    shot(&mut h, "to-math-note-picker");
    h.get_by_label("Insert").click();
    let note = fx.notes().join("Reading.md");
    wait(&mut h, "note edited", |h| doc(h, &note).contains("$$"));
    assert_eq!(
        doc(&mut h, &note),
        "# Reading\n\n## Books\n\nA list with a [link](https://example.org).\n\n$$\n\\frac{a}{b} = c\n$$\n\n## Papers\n\nNone yet.\n"
    );
    assert_eq!(
        h.state_mut().app().state.tabs.active_path(),
        Some(note.as_path()),
        "the note opens at the insertion"
    );
    settle(&mut h);
    shot(&mut h, "to-math-inserted-into-note");

    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: false,
        line: None,
    });
    wait(&mut h, "drawing back", |h| {
        h.query_by_label("To math").is_some()
    });
    convert_rect(&mut h, [80.0, 90.0], [250.0, 180.0]);
    wait(&mut h, "recognised again", |h| {
        result(h).is_some() && h.query_by_label("Insert into drawing").is_some()
    });
    h.state_mut().app().state.ui.to_math.latex = Some(false);
    h.get_by_label("Insert into drawing").click();
    wait(&mut h, "text element added", |h| {
        doc(h, &p).len() > before.len()
    });
    let after = doc(&mut h, &p);
    let cut = before.find("}\n  ],").expect("end of elements") + 1;
    assert_eq!(&after[..cut], &before[..cut]);
    assert!(after.ends_with(&before[cut..]));
    assert!(after.contains("\"text\":\"frac(a, b) = c\""), "{after}");
    assert!(after.contains("\"id\":\"math"), "{after}");
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(800) {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    wait(&mut h, "re-rendered", |h| {
        h.state_mut().app().state.ui.excalidraw_preview.in_flight() == 0
    });
    shot(&mut h, "to-math-inserted-into-drawing");

    convert_rect(&mut h, [80.0, 90.0], [300.0, 260.0]);
    wait(&mut h, "re-convert", |h| {
        h.state_mut().app().state.ui.to_math.open && result(h).is_some()
    });
    assert_eq!(
        result(&mut h).as_deref(),
        Some("frac(a, b) = c"),
        "the inserted source text is not read back"
    );
}

fn failed(h: &mut H) -> bool {
    let tm = &h.state_mut().app().state.ui.to_math;
    let ok = tm.open && !tm.is_working() && tm.typst().is_none();
    ok && h.query_by_label_contains("Recognition failed").is_some()
}

#[test]
fn a_broken_drawing_fails_once_and_retry_reads_it_again() {
    let fx = Fx::new();
    let p = fx.notes().join("Broken.excalidraw");
    std::fs::write(&p, "{\"type\":\"excalidraw\",\"elements\":5}").expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    wait(&mut h, "toolbar", |h| h.query_by_label("To math").is_some());
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::ExcalidrawToMath);
    wait(&mut h, "failed state", failed);
    shot(&mut h, "to-math-failed");
    for _ in 0..30 {
        h.step();
    }
    let tm = &h.state_mut().app().state.ui.to_math;
    assert_eq!(tm.parses, 1, "a failed parse is not retried every frame");
    assert!(tm.mode.is_none());
    h.get_by_label("Recognise again").click();
    wait(&mut h, "parsed again", |h| {
        h.state_mut().app().state.ui.to_math.parses == 2
    });
    wait(&mut h, "failed again", failed);
    for _ in 0..30 {
        h.step();
    }
    assert_eq!(h.state_mut().app().state.ui.to_math.parses, 2);
}

#[test]
fn the_keyboard_presses_the_focused_button_and_escape_closes_at_once() {
    let fx = Fx::new();
    let (mut h, p) = open(&fx, "Keys.excalidraw");
    let before = doc(&mut h, &p);
    let recognised = |h: &mut H| {
        convert_rect(h, [80.0, 90.0], [250.0, 180.0]);
        wait(h, "recognised", |h| {
            result(h).is_some() && h.query_by_label("Insert into drawing").is_some()
        });
    };
    recognised(&mut h);
    h.get_by_label("Insert into drawing").focus();
    settle(&mut h);
    h.key_press(Key::Enter);
    wait(&mut h, "inserted by Enter", |h| {
        doc(h, &p).len() > before.len()
    });

    h.get_by_label("To math").click();
    settle(&mut h);
    h.get_by_label("All").focus();
    settle(&mut h);
    h.key_press(Key::Enter);
    wait(&mut h, "the dialog", |h| {
        h.state_mut().app().state.ui.to_math.open
    });
    settle(&mut h);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(!h.state_mut().app().state.ui.to_math.open);
}
