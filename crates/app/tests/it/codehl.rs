use crate::common::*;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::{ThemePref, ViewMode};
use std::time::Duration;

type H = Harness<'static, Slot>;

const NOTE: &str = "# Code\n\n```rust\nfn main() {\n    let s = \"hi\"; // greet\n    println!(\"{}\", 42);\n}\n```\n\n```bash\nif [ -n \"$X\" ]; then\n  echo \"set\" # note\nfi\n```\n\n```abap\nDATA lv_count TYPE i.\n\" counter\nlv_count = 5.\nWRITE 'done'.\n```\n\n```nosuchlang\nplain text here\n```\n";

fn open(on: bool, dark: bool) -> (Fx, H) {
    open_in(on, dark, ViewMode::Preview)
}

fn open_in(on: bool, dark: bool, view: ViewMode) -> (Fx, H) {
    let fx = Fx::new();
    let p = fx.notes().join("C.md");
    std::fs::write(&p, NOTE).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = if dark {
        ThemePref::Dark
    } else {
        ThemePref::Light
    };
    o.config.module_codehl = on;
    let mut h = harness_dt(o, 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(view));
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(25));
    }
    (fx, h)
}

fn colors(p: &std::path::Path) -> usize {
    let img = image::open(p).expect("png").to_rgba8();
    img.pixels()
        .map(|p| p.0)
        .collect::<std::collections::HashSet<_>>()
        .len()
}

#[test]
fn blocks_are_coloured_and_the_module_switch_works() {
    for dark in [true, false] {
        let name = if dark { "dark" } else { "light" };
        let (_fx, mut on) = open(true, dark);
        let a = colors(&shot(&mut on, &format!("codehl-{name}")));
        let (_fx2, mut off) = open(false, dark);
        let b = colors(&shot(&mut off, &format!("codehl-{name}-off")));
        assert!(a > b + 50, "{name}: on {a} colours vs off {b}");
    }
}

#[test]
fn source_view_is_coloured_like_the_preview() {
    let mut counts = Vec::new();
    for on in [true, false] {
        let (_fx, mut h) = open_in(on, true, ViewMode::Split);
        let name = if on {
            "codehl-source"
        } else {
            "codehl-source-off"
        };
        counts.push(colors(&shot(&mut h, name)));
    }
    assert!(
        counts[0] > counts[1] + 50,
        "on {} colours vs off {}",
        counts[0],
        counts[1]
    );
}

#[test]
fn big_note_source_view_colours_the_visible_block() {
    let mut note = String::new();
    for i in 0..12000 {
        note.push_str(&format!(
            "Paragraph {i} of filler text to make the note big enough.\n\n"
        ));
        if i % 300 == 150 {
            note.push_str("```rust\nfn block() {\n\n    let s = \"hi\"; // greet\n    println!(\"{}\", 42);\n}\n```\n\n");
        }
    }
    assert!(note.len() > 400_000);
    let mut counts = Vec::new();
    for on in [true, false] {
        let fx = Fx::new();
        let p = fx.notes().join("Big.md");
        std::fs::write(&p, &note).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.module_codehl = on;
        let mut h = harness_dt(o, 0.05);
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Source));
        for _ in 0..10 {
            h.step();
        }
        let at = note.find("println").expect("block") + 3;
        h.state_mut()
            .app()
            .state
            .tabs
            .active_tab_mut()
            .expect("tab")
            .pending_cursor = Some(at..at);
        for _ in 0..40 {
            h.step();
            std::thread::sleep(Duration::from_millis(25));
        }
        counts.push(colors(&shot(
            &mut h,
            if on {
                "codehl-big-source"
            } else {
                "codehl-big-source-off"
            },
        )));
    }
    assert!(
        counts[0] > counts[1] + 50,
        "on {} colours vs off {}",
        counts[0],
        counts[1]
    );
}

#[test]
fn editor_colours_rust_and_python_fences() {
    let fx = Fx::new();
    let p = fx.notes().join("Fences.md");
    std::fs::write(&p, "# Fences\n\n```rust\nfn main() {\n    let s = \"hi\"; // greet\n    println!(\"{}\", 42);\n}\n```\n\n```python\ndef greet(name):\n    # say hello\n    return f\"hi {name}\" + str(42)\n```\n").expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Source));
    for _ in 0..3 {
        h.step();
    }
    let plain = colors(&shot(&mut h, "codehl-fences-first"));
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(25));
    }
    let coloured = colors(&shot(&mut h, "codehl-fences-editor"));
    assert!(
        coloured > plain + 50,
        "plain {plain} colours, then {coloured}"
    );
}

fn open_file(name: &str, text: &str, on: bool, view: ViewMode) -> (Fx, H) {
    let fx = Fx::new();
    let p = fx.notes().join(name);
    std::fs::write(&p, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_codehl = on;
    let mut h = harness_dt(o, 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(view));
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(25));
    }
    (fx, h)
}

const RS: &str = "use std::fmt;\n\n/// A point.\nstruct Point {\n    x: i32,\n}\n\nfn main() {\n    let s = \"hi\"; // greet\n    println!(\"{} {}\", s, 42);\n}\n";

#[test]
fn code_files_open_highlighted_in_the_source_view() {
    let (_fx, mut on) = open_file("main.rs", RS, true, ViewMode::Source);
    let a = colors(&shot(&mut on, "codehl-file-rs"));
    let (_fx2, mut off) = open_file("main.rs", RS, false, ViewMode::Source);
    let b = colors(&shot(&mut off, "codehl-file-rs-off"));
    assert!(a > b + 50, "on {a} colours vs off {b}");
    let st = &mut on.state_mut().app().state;
    let t = st.tabs.active_tab().expect("tab");
    assert!(st.docs.get(&t.path).is_some_and(|d| !d.read_only));
    for (name, text) in [
        ("conf.toml", "[package]\nname = \"x\" # c\nversion = 1\n"),
        ("run.py", "def f(x):\n    # c\n    return \"s\" + str(42)\n"),
        ("tool", "#!/bin/sh\nif [ -n \"$X\" ]; then echo \"x\"; fi # c\n"),
    ] {
        let (_fx, mut h) = open_file(name, text, true, ViewMode::Live);
        let (_fx2, mut p) = open_file(name, text, false, ViewMode::Live);
        let a = colors(&shot(&mut h, &format!("codehl-file-{name}")));
        let b = colors(&shot(&mut p, &format!("codehl-file-{name}-off")));
        assert!(a > b + 20, "{name}: on {a} colours vs off {b}");
    }
}

#[test]
fn typing_in_a_code_file_keeps_its_colours() {
    let (_fx, mut h) = open_file("main.rs", RS, true, ViewMode::Source);
    let before = colors(&shot(&mut h, "codehl-file-type-before"));
    let st = &mut h.state_mut().app().state;
    let path = st.tabs.active_tab().expect("tab").path.clone();
    let at = RS.find("42").expect("42");
    st.commands.push(Command::ApplyEdit {
        path: path.clone(),
        range: at..at,
        insert: "1 + ".into(),
        select: None,
    });
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(25));
    }
    let after = colors(&shot(&mut h, "codehl-file-type-after"));
    let (_fx2, mut off) = open_file("main.rs", RS, false, ViewMode::Source);
    let plain = colors(&shot(&mut off, "codehl-file-type-off"));
    assert!(
        before > plain + 50 && after > plain + 50,
        "before {before}, after {after}, plain {plain}"
    );
    assert!(
        h.state_mut()
            .app()
            .state
            .docs
            .get(&path)
            .is_some_and(|d| d.text.contains("1 + 42"))
    );
}

fn unit_colors(h: &mut H, byte: usize) -> Vec<egui::Color32> {
    let st = &mut h.state_mut().app().state;
    let tab = st.tabs.active_tab().expect("tab").id;
    st.ui.editor.unit_colors(tab, byte)
}

fn edit_and_wait(h: &mut H, at: usize, insert: &str) {
    let st = &mut h.state_mut().app().state;
    let path = st.tabs.active_tab().expect("tab").path.clone();
    st.commands.push(Command::ApplyEdit {
        path,
        range: at..at,
        insert: insert.into(),
        select: None,
    });
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn an_edit_recolours_the_following_lines_of_its_block() {
    let (_fx, mut h) = open_file("main.rs", RS, true, ViewMode::Source);
    let println = RS.find("println").expect("println");
    let before = unit_colors(&mut h, println);
    assert!(before.len() > 2, "coloured: {before:?}");
    edit_and_wait(&mut h, RS.find("    let s").expect("let"), "/*");
    let after = unit_colors(&mut h, println + 2);
    shot(&mut h, "codehl-file-block-comment");
    assert_eq!(after.len(), 1, "the line below is all comment now: {after:?}");
}

#[test]
fn adding_a_shebang_recolours_every_line() {
    let text = "x = 1 # c\nif [ -n \"$X\" ]; then echo \"x\"; fi\n";
    let (_fx, mut h) = open_file("tool", text, true, ViewMode::Source);
    let line2 = text.find("if").expect("if");
    assert!(unit_colors(&mut h, line2).len() <= 1, "no language yet");
    edit_and_wait(&mut h, 0, "#!/bin/sh\n");
    let c = unit_colors(&mut h, line2 + "#!/bin/sh\n".len());
    assert!(c.len() > 2, "coloured after the shebang: {c:?}");
}
