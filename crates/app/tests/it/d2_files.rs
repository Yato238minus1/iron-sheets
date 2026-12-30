use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::{ThemePref, ViewMode};
use std::path::{Path, PathBuf};
use std::time::Duration;

type H = Harness<'static, Slot>;

const ARCH: &str = "direction: right\nnet: Network {\n  web -> db: queries\n}\nuser -> net.web\nlayers: {\n  inside: {\n    p -> q\n  }\n}\n";

fn start(files: &[(&str, &str)], d2: bool) -> (Fx, H) {
    let fx = Fx::new();
    for (name, text) in files {
        std::fs::write(fx.notes().join(name), text).expect("write");
    }
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = ThemePref::Light;
    o.config.render_d2 = d2;
    o.config.d2_autoplay = true;
    (fx, harness_dt(o, 0.05))
}

fn open(h: &mut H, p: PathBuf, view: ViewMode) {
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(view));
    rest(h);
}

fn rest(h: &mut H) {
    for _ in 0..4 {
        h.step();
    }
    for _ in 0..400 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
        if background_work(h).is_empty() {
            break;
        }
    }
    for _ in 0..5 {
        h.step();
    }
}

fn count(h: &mut H, label: &str) -> usize {
    let hits = &h.state_mut().app().state.ui.md_preview.hits;
    hits.iter().filter(|(_, l)| l == label).count()
}

fn wait_texts(h: &mut H, want: usize) {
    for _ in 0..500 {
        h.step();
        if count(h, "diagram-text") >= want {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{} texts, not {want}", count(h, "diagram-text"));
}

fn text(h: &mut H, p: &Path) -> String {
    let docs = &h.state_mut().app().state.docs;
    docs.get(p).map(|d| d.text.clone()).unwrap_or_default()
}

#[test]
fn a_d2_file_opens_as_source_split_and_picture() {
    let (fx, mut h) = start(&[("arch.d2", ARCH)], true);
    let p = fx.notes().join("arch.d2");
    open(&mut h, p.clone(), ViewMode::Split);
    let st = &h.state_mut().app().state;
    assert_eq!(st.docs.get(&p).map(|d| d.kind), Some(FileKind::D2));
    assert_eq!(text(&mut h, &p), ARCH);
    assert_eq!(count(&mut h, "diagram"), 1, "one picture for the file");
    assert!(count(&mut h, "diagram-text") >= 3);
    assert!(
        count(&mut h, "diagram-board-0") == 1,
        "the layer is a board"
    );
    shot(&mut h, "d2-file-split");
    let st = &mut h.state_mut().app().state;
    if let Some(d) = st.docs.get_mut(&p) {
        let at = d.text.find("layers").expect("layers");
        d.apply_edit(at..at, "extra -> user\n");
    }
    let before = count(&mut h, "diagram-text");
    wait_texts(&mut h, before + 1);
}

#[test]
fn a_d2_file_is_drawn_in_markdown_and_follows_its_changes() {
    let note =
        "# N\n\n![[arch.d2]]\n\ntext\n\n![pic](arch.d2)\n\n```d2\na -> b\n```\n\n[[arch.d2]]\n";
    let (fx, mut h) = start(
        &[
            ("arch.d2", "direction: right\none -> two\n"),
            ("N.md", note),
        ],
        true,
    );
    open(&mut h, fx.notes().join("N.md"), ViewMode::Preview);
    shot(&mut h, "d2-file-embeds");
    assert_eq!(count(&mut h, "diagram"), 3, "embed, picture and fence");
    let before = count(&mut h, "diagram-text");
    let p = fx.notes().join("arch.d2");
    std::fs::write(&p, "direction: right\none -> two -> three -> four\n").expect("write");
    wait_texts(&mut h, before + 4);
    rest(&mut h);
    assert_eq!(count(&mut h, "diagram"), 3);
    assert!(
        count(&mut h, "diagram-text") >= before + 4,
        "both pictures show the new file"
    );
}

fn until(h: &mut H, what: &str, mut done: impl FnMut(&mut H) -> bool) {
    for _ in 0..1500 {
        if done(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    shot(h, "d2-file-timeout");
    panic!("no {what}");
}

#[test]
fn a_d2_file_is_drawn_in_live_view_and_follows_its_changes() {
    let note = "intro\n\n![[arch.d2]]\n\n![pic](arch.d2)\n\nend\n";
    let (fx, mut h) = start(&[("arch.d2", "one -> two\n"), ("N.md", note)], true);
    let drawn = |n: usize| move |h: &mut H| h.state_mut().app().state.ui.editor.live_painted == n;
    open(&mut h, fx.notes().join("N.md"), ViewMode::Live);
    until(&mut h, "picture in both boxes", drawn(2));
    rest(&mut h);
    shot(&mut h, "d2-file-live");
    let p = fx.notes().join("arch.d2");
    std::fs::write(&p, "a: Aaa\nsteps: {\n  1: { b: Bbb }\n}\n").expect("write");
    until(&mut h, "bar with the boards of the new file", |h| {
        h.query_all_by_label("Next board").count() == 2
    });
    rest(&mut h);
    shot(&mut h, "d2-file-live-boards");
    std::fs::write(&p, "a: { shape: nothing }\n").expect("write");
    until(&mut h, "message in place of the pictures", drawn(0));
    rest(&mut h);
    shot(&mut h, "d2-file-live-error");
    std::fs::write(&p, "").expect("write");
    until(&mut h, "the emptied file", |h| {
        let docs = &h.state_mut().app().state.docs;
        docs.get(&p).is_some_and(|d| d.text.is_empty())
    });
    rest(&mut h);
    shot(&mut h, "d2-file-live-empty");
    std::fs::write(&p, "three -> four\n").expect("write");
    until(&mut h, "picture again", drawn(2));
    assert_eq!(text(&mut h, &fx.notes().join("N.md")), note);
}

#[test]
fn without_d2_pictures_live_view_shows_the_source_of_a_d2_file() {
    let files = [
        ("arch.d2", "one -> two\n"),
        ("N.md", "intro\n\n![[arch.d2]]\n"),
    ];
    let (fx, mut h) = start(&files, false);
    open(&mut h, fx.notes().join("N.md"), ViewMode::Live);
    until(&mut h, "view of the file", |h| {
        let editor = &h.state_mut().app().state.ui.editor;
        let views = editor.embed_views();
        let texts = views.iter().map(|v| editor.layout_text(v.0));
        texts.flatten().any(|t| t == "one -> two\n")
    });
    shot(&mut h, "d2-file-live-off");
}

#[test]
fn a_d2_link_opens_the_file_and_the_outline_lists_its_containers() {
    let (fx, mut h) = start(&[("arch.d2", ARCH), ("L.md", "[[arch.d2]]\n")], true);
    open(&mut h, fx.notes().join("L.md"), ViewMode::Preview);
    h.state_mut().app().state.commands.push(Command::OpenLink {
        note: "arch.d2".into(),
        heading: None,
        from: Some(fx.notes().join("L.md")),
        new_tab: true,
    });
    rest(&mut h);
    let st = &h.state_mut().app().state;
    let p = fx.notes().join("arch.d2");
    assert_eq!(st.tabs.active_path(), Some(p.as_path()));
    let heads = iron_sheets_app_core::d2::outline(ARCH);
    let names: Vec<&str> = heads.iter().map(|h| h.text.as_str()).collect();
    assert_eq!(names, ["net: Network", "layers.inside"]);
}

#[test]
fn newer_syntax_is_translated_and_what_cannot_be_drawn_is_named() {
    let note = "```d2\nx: { layout: grid; a; b; c; d }\n[p; q] -> x\n```\n\n```d2\na\nr: { shape: port }\n```\n";
    let (fx, mut h) = start(&[("N.md", note)], true);
    open(&mut h, fx.notes().join("N.md"), ViewMode::Preview);
    shot(&mut h, "d2-new-syntax");
    assert_eq!(count(&mut h, "diagram"), 1);
    assert_eq!(count(&mut h, "diagram-text"), 7);
}

fn source(h: &mut H, p: &Path, caret: usize) {
    open(h, p.to_path_buf(), ViewMode::Source);
    let st = &mut h.state_mut().app().state;
    if let Some(t) = st.tabs.active_tab_mut() {
        t.pending_cursor = Some(caret..caret);
    }
    rest(h);
    let tab = h.state_mut().app().state.tabs.active_tab().expect("tab");
    let id = egui::Id::NULL.with(("editor", tab.id, tab.nav_gen));
    h.ctx.memory_mut(|m| m.request_focus(id));
    rest(h);
}

fn typed(h: &mut H, text: &str) {
    h.input_mut().events.push(egui::Event::Text(text.into()));
    h.step();
}

fn shown(h: &mut H, label: &str) -> bool {
    for _ in 0..200 {
        h.step();
        if h.query_by_label_contains(label).is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn names_and_keywords_complete_in_a_file_and_in_a_fence() {
    let note = "# N\n\n```d2\nalpha: { beta }\nx -> \n```\n";
    let (fx, mut h) = start(&[("a.d2", "alpha: { beta }\nx -> "), ("N.md", note)], true);
    for (name, body) in [("a.d2", "alpha: { beta }\nx -> "), ("N.md", note)] {
        let p = fx.notes().join(name);
        source(&mut h, &p, body.find("x -> ").expect("x") + 5);
        typed(&mut h, "al");
        assert!(shown(&mut h, "alpha"), "{name}: the list opens");
        shot(&mut h, &format!("d2-complete-{}", &name[..1]));
        h.key_press(egui::Key::Enter);
        rest(&mut h);
        assert!(
            text(&mut h, &p).contains("x -> alpha"),
            "{name}: {}",
            text(&mut h, &p)
        );
    }
}

#[test]
fn enter_ends_the_line_unless_the_list_goes_on_with_the_word() {
    let files: Vec<(String, &str)> = [
        ("db\ndb2\nx -> ", "db"),
        ("ab_row\nx: 1\n", "row"),
        ("", "it's: sign in"),
        ("", "title: ${app} in"),
        ("", "a: Users [new] in"),
        ("", "a: \"see this; go d"),
        ("", "bob's: sign in"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (before, word))| (format!("e{i}.d2|{word}"), *before))
    .collect();
    for (name, before) in &files {
        let (name, word) = name.split_once('|').expect("a word");
        let (fx, mut h) = start(&[(name, before)], true);
        let p = fx.notes().join(name);
        source(&mut h, &p, before.len());
        for c in word.chars() {
            typed(&mut h, &c.to_string());
        }
        rest(&mut h);
        h.key_press(egui::Key::Enter);
        rest(&mut h);
        let got = text(&mut h, &p);
        assert!(got.starts_with(&format!("{before}{word}")), "{word}: {got}");
        let end = got[before.len() + word.len()..].trim_start_matches('"');
        assert!(end.starts_with('\n'), "{word}: {got}");
    }
}

#[test]
fn a_list_that_was_asked_for_stays_at_a_complete_name() {
    let before = "db\ndb2\nx -> db";
    let (fx, mut h) = start(&[("a.d2", before)], true);
    let p = fx.notes().join("a.d2");
    source(&mut h, &p, before.len());
    rest(&mut h);
    assert!(!shown(&mut h, "db2"), "nothing opens by itself");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Space);
    rest(&mut h);
    assert!(shown(&mut h, "db2"), "the list opens");
    h.key_press(egui::Key::Enter);
    rest(&mut h);
    assert_eq!(text(&mut h, &p), format!("{before}\n"));
}

#[test]
fn an_entry_that_only_holds_the_word_is_taken_after_an_arrow_key() {
    let before = "my_alpha\nx -> ";
    let (fx, mut h) = start(&[("a.d2", before)], true);
    let p = fx.notes().join("a.d2");
    source(&mut h, &p, before.len());
    typed(&mut h, "alp");
    assert!(shown(&mut h, "my_alpha"), "the list opens");
    h.key_press(egui::Key::ArrowDown);
    rest(&mut h);
    h.key_press(egui::Key::Enter);
    rest(&mut h);
    assert_eq!(text(&mut h, &p), "my_alpha\nx -> my_alpha");
}

#[test]
fn a_click_on_an_entry_of_the_list_takes_it() {
    let body = "alpha: { beta }\nx -> ";
    let (fx, mut h) = start(&[("a.d2", body)], true);
    let p = fx.notes().join("a.d2");
    source(&mut h, &p, body.len());
    typed(&mut h, "al");
    assert!(shown(&mut h, "alpha"), "the list opens");
    let at = h.get_by_label("alpha").rect().center();
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    rest(&mut h);
    assert_eq!(text(&mut h, &p), "alpha: { beta }\nx -> alpha");
    typed(&mut h, "s");
    rest(&mut h);
    assert!(
        text(&mut h, &p).ends_with("alphas"),
        "the editor keeps the focus"
    );
}

#[cfg(unix)]
#[test]
fn the_program_of_the_user_draws_in_live_view() {
    use std::os::unix::fs::PermissionsExt;
    let (fx, mut h) = start(&[("N.md", "# N\n\n```d2\na -> b\n```\n\nend\n")], true);
    let dir = tempfile::tempdir().expect("dir");
    let (program, ran) = (dir.path().join("d2"), dir.path().join("ran"));
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo v0.12.0; exit 0; fi\ncat > '{}'\nexit 1\n",
        ran.display()
    );
    std::fs::write(&program, script).expect("script");
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&program, mode).expect("mode");
    let config = &mut h.state_mut().app().state.config;
    config.d2_program = iron_sheets_core::config::D2ProgramUse::Always;
    config.d2_program_path = program.to_string_lossy().into_owned();
    open(&mut h, fx.notes().join("N.md"), ViewMode::Live);
    assert_eq!(wait_file(&mut h, &ran), b"a -> b\n");
}

#[test]
fn an_error_is_marked_in_the_source_and_goes_away() {
    let body = "a -> b\nc: { shape: nope }\n";
    let (fx, mut h) = start(&[("a.d2", body)], true);
    let p = fx.notes().join("a.d2");
    source(&mut h, &p, 0);
    let found = |h: &mut H| {
        let st = &h.state_mut().app().state;
        let v = st
            .docs
            .get(&fx.notes().join("a.d2"))
            .map_or(0, |d| d.version);
        st.ui.editor_features.d2_problems(v).len()
    };
    for _ in 0..100 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
        if found(&mut h) > 0 {
            break;
        }
    }
    assert_eq!(found(&mut h), 1);
    shot(&mut h, "d2-problem");
    let st = &mut h.state_mut().app().state;
    if let Some(d) = st.docs.get_mut(&p) {
        let at = d.text.find("nope").expect("nope");
        d.apply_edit(at..at + 4, "oval");
    }
    for _ in 0..60 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(found(&mut h), 0);
}

#[test]
fn format_sets_out_the_diagram_at_the_caret_in_one_undo_step() {
    let note = "```d2\na->b\n```\n\n> ```d2\n> c->d:{style.opacity:0.5}\n> ```\n";
    let (fx, mut h) = start(&[("N.md", note)], true);
    let p = fx.notes().join("N.md");
    source(&mut h, &p, note.find("->d").expect("d") + 2);
    h.state_mut().app().state.commands.push(Command::FormatD2);
    rest(&mut h);
    let want = "```d2\na->b\n```\n\n> ```d2\n> c -> d: {style.opacity: 0.5}\n> ```\n";
    assert_eq!(text(&mut h, &p), want);
    let caret = h
        .state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .and_then(|t| t.cursor.clone());
    assert_eq!(caret.map(|c| c.start), want.find("d: {"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    rest(&mut h);
    assert_eq!(text(&mut h, &p), note);
}

fn wait_file(h: &mut H, p: &Path) -> Vec<u8> {
    for _ in 0..800 {
        h.step();
        if let Ok(b) = std::fs::read(p) {
            for _ in 0..20 {
                h.step();
                std::thread::sleep(Duration::from_millis(5));
            }
            return b;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let status: Vec<String> = h
        .state_mut()
        .app()
        .state
        .status
        .msgs
        .iter()
        .map(|m| m.text.clone())
        .collect();
    panic!("{} is missing: {:?}", p.display(), status);
}

#[test]
fn export_writes_the_diagram_at_the_caret_in_the_chosen_format() {
    let note = "# N\n\n```d2\na -> b\n```\n\n```d2\nc -> d: {style.animated: true}\n```\n";
    let (fx, mut h) = start(&[("N.md", note), ("x.d2", ARCH)], true);
    let p = fx.notes().join("N.md");
    source(&mut h, &p, note.find("c ->").expect("c"));
    h.state_mut().app().state.commands.push(Command::ExportD2);
    rest(&mut h);
    h.get_by_label("GIF").click();
    rest(&mut h);
    shot(&mut h, "d2-export");
    h.get_by_label("SVG").click();
    rest(&mut h);
    h.key_press(egui::Key::Enter);
    let svg = wait_file(&mut h, &fx.notes().join("N.svg"));
    let svg = String::from_utf8_lossy(&svg).into_owned();
    assert!(svg.contains("animated-connection"), "the second fence");
    open(&mut h, fx.notes().join("x.d2"), ViewMode::Source);
    h.state_mut().app().state.commands.push(Command::Export);
    rest(&mut h);
    h.get_by_label("PDF").click();
    rest(&mut h);
    h.get_by_label("Export...").click();
    assert!(wait_file(&mut h, &fx.notes().join("x.pdf")).starts_with(b"%PDF"));
}

#[test]
fn an_export_that_nests_through_many_files_ends_with_a_message() {
    let part = |i: usize| {
        let (open, close) = ("a: {".repeat(120), "}".repeat(120));
        format!("{open}...@p{}{close}\n", i + 1)
    };
    let parts: Vec<(String, String)> = (0..60).map(|i| (format!("p{i}.d2"), part(i))).collect();
    let files: Vec<(&str, &str)> = parts.iter().map(|p| (&*p.0, &*p.1)).collect();
    let (fx, mut h) = start(&files, false);
    source(&mut h, &fx.notes().join("p0.d2"), 0);
    h.state_mut().app().state.commands.push(Command::ExportD2);
    rest(&mut h);
    h.get_by_label("SVG").click();
    rest(&mut h);
    h.get_by_label("Export...").click();
    let failed = |h: &mut H| {
        let msgs = &h.state_mut().app().state.status.msgs;
        msgs.iter().any(|m| m.text.starts_with("Export failed: "))
    };
    for _ in 0..800 {
        h.step();
        if failed(&mut h) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(failed(&mut h));
    assert!(!fx.notes().join("p0.svg").exists());
}

#[test]
fn a_running_export_can_be_stopped() {
    let steps: String = (0..40)
        .map(|i| format!("  {i}: {{a.label: n{i}}}\n"))
        .collect();
    let film = format!(
        "vars: {{d2-config: {{animate-interval: 5000; animate-duration: 3000}}}}\na: {{width: 2500; height: 2500}}\nsteps: {{\n{steps}}}\n"
    );
    let (fx, mut h) = start(&[("film.d2", &film)], false);
    source(&mut h, &fx.notes().join("film.d2"), 0);
    h.state_mut().app().state.commands.push(Command::ExportD2);
    rest(&mut h);
    h.get_by_label("GIF").click();
    rest(&mut h);
    h.get_by_label("Export...").click();
    h.step();
    h.state_mut().app().state.commands.push(Command::Quit);
    assert!(shown(&mut h, "still being exported"));
    shot(&mut h, "d2-export-quit");
    h.key_press(egui::Key::Escape);
    rest(&mut h);
    assert!(!h.state_mut().app().state.quit_ok);
    h.state_mut().app().state.commands.push(Command::ExportD2);
    assert!(shown(&mut h, "Stop the export"));
    shot(&mut h, "d2-export-stop");
    h.get_by_label("Stop the export").click();
    assert!((0..10).any(|_| shown(&mut h, "Export cancelled")));
    assert!(h.query_by_label("Stop the export").is_none());
    h.state_mut().app().state.commands.push(Command::ExportD2);
    rest(&mut h);
    h.get_by_label("Export...").click();
    h.step();
    h.state_mut().app().state.commands.push(Command::Quit);
    assert!(shown(&mut h, "still being exported"));
    h.get_by_label("Quit anyway").click();
    rest(&mut h);
    assert!(h.state_mut().app().state.quit_ok);
    assert!(!fx.notes().join("film.gif").exists());
}
