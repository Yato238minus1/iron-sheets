use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut iron_sheets::AppState {
    &mut h.state_mut().app().state
}

fn setup(files: &[(&str, &str)]) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    for (name, text) in files {
        std::fs::write(fx.notes().join(name), text).expect("write");
    }
    let p = fx.notes().join(files[0].0);
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    st(&mut h).commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    (fx, h, p)
}

fn at(h: &mut H, b: usize) {
    if let Some(t) = st(h).tabs.active_tab_mut() {
        t.pending_cursor = Some(b..b);
    }
    settle(h);
}

fn typ(h: &mut H, s: &str) {
    for c in s.chars() {
        h.event(Event::Text(c.to_string()));
        h.step();
    }
}

fn wait(h: &mut H, what: &str, mut f: impl FnMut(&mut H) -> bool) {
    let t0 = Instant::now();
    while !f(h) {
        assert!(t0.elapsed() < Duration::from_secs(60), "timed out: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn caret_pos(h: &mut H, byte: usize) -> egui::Pos2 {
    let id = st(h).tabs.active_tab().expect("tab").id;
    st(h)
        .ui
        .editor
        .caret_rect(id, byte)
        .expect("laid out")
        .center()
        + egui::vec2(3.0, 0.0)
}

fn ctrl_click(h: &mut H, pos: egui::Pos2) {
    h.event(Event::PointerMoved(pos));
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::COMMAND,
        });
        h.step();
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

fn caret(h: &mut H) -> Option<usize> {
    let t = st(h).tabs.active_tab()?;
    t.pending_cursor
        .clone()
        .or(t.cursor.clone())
        .map(|c| c.start)
}

fn text(h: &mut H, p: &Path) -> String {
    st(h).docs.get(p).expect("doc").text.clone()
}

#[test]
fn typing_after_hash_offers_typst_completions_and_enter_accepts() {
    let (_fx, mut h, p) = setup(&[("C.typ", "#let mine = 1\n\n")]);
    at(&mut h, "#let mine = 1\n".len());
    typ(&mut h, "#ima");
    wait(&mut h, "the popup lists image", |h| {
        h.query_by_label_contains("image").is_some()
    });
    shot(&mut h, "typst-complete-popup");
    h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    settle(&mut h);
    let t = text(&mut h, &p);
    assert!(t.starts_with("#let mine = 1\n#image("), "{t:?}");
    assert!(
        h.query_by_label_contains("image")
            .is_none_or(|_| !t.contains("#imageimage")),
        "accepting closes the popup"
    );
    let end = text(&mut h, &p).len();
    at(&mut h, end);
    typ(&mut h, "#mi");
    wait(&mut h, "own bindings are offered", |h| {
        h.query_by_label_contains("mine").is_some()
    });
    h.key_press_modifiers(Modifiers::NONE, Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label_contains("mine").is_none(), "Esc closes it");
    typ(&mut h, "n");
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        h.query_by_label_contains("mine").is_none(),
        "stays closed for this word"
    );
    let t = text(&mut h, &p);
    assert!(t.ends_with("\n#min"), "{t:?}");
}

#[test]
fn ctrl_space_opens_completion_and_ctrl_click_goes_to_the_definition() {
    let (fx, mut h, p) = setup(&[
        (
            "D.typ",
            "#import \"lib.typ\": helper\n#let mine = 1\n#mine and #helper(2)\n",
        ),
        ("lib.typ", "// tools\n#let helper(x) = x\n"),
    ]);
    let src = text(&mut h, &p);
    at(&mut h, src.len());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Space);
    wait(&mut h, "Ctrl+Space lists something", |h| {
        h.query_by_label_contains("heading").is_some()
    });
    h.key_press_modifiers(Modifiers::NONE, Key::Escape);
    settle(&mut h);

    let use_at = src.find("#mine and").expect("use") + 2;
    let pos = caret_pos(&mut h, use_at);
    ctrl_click(&mut h, pos);
    let def = "#import \"lib.typ\": helper\n#let ".len();
    wait(&mut h, "Ctrl+click moves the caret to `#let mine`", |h| {
        st(h).tabs.active_tab().and_then(|t| t.cursor.clone()) == Some(def..def)
    });
    h.step();
    shot(&mut h, "typst-goto-definition");

    let pos = caret_pos(&mut h, src.find("#helper(").expect("helper") + 3);
    ctrl_click(&mut h, pos);
    let lib = fx.notes().join("lib.typ");
    wait(
        &mut h,
        "Ctrl+click on an imported name opens its file",
        |h| st(h).tabs.active_tab().is_some_and(|t| t.path == lib),
    );
    settle(&mut h);
    assert_eq!(
        caret(&mut h),
        Some("// tools\n#let ".len()),
        "on the defined name"
    );
}

#[test]
fn hovering_a_function_shows_its_documentation() {
    let (_fx, mut h, p) = setup(&[("H.typ", "Some text #image(\"a.png\") more\n")]);
    let src = text(&mut h, &p);
    let pos = caret_pos(&mut h, src.find("image").expect("image") + 2);
    h.event(Event::PointerMoved(pos));
    wait(&mut h, "a tooltip with the image docs", |h| {
        h.query_by_label_contains("raster or vector graphic")
            .is_some()
    });
    shot(&mut h, "typst-hover-tooltip");
}

fn idle(h: &mut H) {
    for _ in 0..60 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn one_letter_and_enter_types_a_newline_and_the_setting_turns_typing_triggers_off() {
    let (_fx, mut h, p) = setup(&[("M.typ", "\n")]);
    at(&mut h, 0);
    typ(&mut h, "$ a + b");
    idle(&mut h);
    h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    settle(&mut h);
    let t = text(&mut h, &p);
    assert!(t.starts_with("$ a + b\n"), "{t:?}");
    st(&mut h).config.completion_on_type = false;
    typ(&mut h, "#ima");
    idle(&mut h);
    assert!(
        h.query_by_label_contains("image").is_none(),
        "no list while typing with the setting off"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Space);
    wait(&mut h, "Ctrl+Space still opens it", |h| {
        h.query_by_label_contains("image").is_some()
    });
}

#[test]
fn path_completions_stay_open_inside_the_string() {
    let (_fx, mut h, p) = setup(&[("I.typ", "\n"), ("chapter.typ", "Hi\n")]);
    at(&mut h, 0);
    typ(&mut h, "#include \"");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Space);
    let in_tree = h.query_all_by_label_contains("chapter.typ").count();
    wait(&mut h, "the file is offered", |h| {
        h.query_all_by_label_contains("chapter.typ").count() > in_tree
    });
    typ(&mut h, "ch");
    idle(&mut h);
    assert!(
        h.query_all_by_label_contains("chapter.typ").count() > in_tree,
        "typing inside the string keeps the list"
    );
    h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    settle(&mut h);
    let t = text(&mut h, &p);
    assert!(t.starts_with("#include \"chapter.typ\""), "{t:?}");
}

#[test]
fn typing_a_path_in_image_offers_files_of_that_kind_and_enter_accepts() {
    let (fx, mut h, p) = setup(&[("Main.typ", "\n"), ("lib.typ", "")]);
    std::fs::create_dir_all(fx.notes().join("img")).expect("dir");
    std::fs::write(fx.notes().join("img").join("a.png"), "").expect("write");
    at(&mut h, 0);
    typ(&mut h, "#image(\"im");
    wait(&mut h, "the popup lists the image", |h| {
        h.query_by_label_contains("\"img/a.png\"").is_some()
    });
    assert!(
        h.query_by_label_contains("\"lib.typ\"").is_none(),
        "only images"
    );
    shot(&mut h, "typst-complete-path");
    h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    settle(&mut h);
    let t = text(&mut h, &p);
    assert!(t.starts_with("#image(\"img/a.png\")"), "{t:?}");
}

#[test]
fn accepting_a_folder_keeps_the_list_open_inside_it_and_a_typed_folder_restricts_it() {
    let (fx, mut h, p) = setup(&[("P.typ", "#let a = 1\n\n\n")]);
    for f in ["im gs/deep/in.png", "im gs/one.png", "imother.png"] {
        let f = fx.notes().join(f);
        std::fs::create_dir_all(f.parent().expect("parent")).expect("mkdir");
        std::fs::write(f, "x").expect("write");
    }
    at(&mut h, "#let a = 1\n".len());
    typ(&mut h, "#image(\"im");
    let shows = |h: &mut H, l: &str| h.query_all_by_label_contains(l).next().is_some();
    wait(&mut h, "the folder is offered", |h| {
        shows(h, "im gs/folder")
    });
    assert!(shows(&mut h, "\"imother.png"));
    shot(&mut h, "typst-path-folder");
    h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    settle(&mut h);
    let t = text(&mut h, &p);
    assert!(t.contains("#image(\"im gs/"), "{t:?}");
    assert!(!t.contains("#image(\"im gs/\"\""), "{t:?}");
    assert!(shows(&mut h, "im gs/one.png"), "the list stays open");
    assert!(shows(&mut h, "im gs/deep/"), "with the folders inside");
    assert!(!shows(&mut h, "\"imother.png"), "and nothing from outside");
    shot(&mut h, "typst-path-inside-folder");
    typ(&mut h, "one");
    settle(&mut h);
    assert!(!shows(&mut h, "deep"));
    h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    settle(&mut h);
    let t = text(&mut h, &p);
    assert!(
        t.starts_with("#let a = 1\n#image(\"im gs/one.png\")\n"),
        "{t:?}"
    );
    assert!(!shows(&mut h, "deep"), "a file ends it");
    let end = t.len();
    at(&mut h, end);
    typ(&mut h, "#image(\"im gs/");
    wait(&mut h, "a typed folder opens the list", |h| {
        shows(h, "gs/deep/folder")
    });
    assert!(!shows(&mut h, "\"imother.png"));
    let row = h.get_by_label_contains("gs/deep/folder").rect().center();
    h.event(Event::PointerMoved(row));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: row,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    let t = text(&mut h, &p);
    assert!(t.contains("\"im gs/deep/"), "{t:?}");
    assert!(shows(&mut h, "deep/in.png"), "a click keeps it open too");
}

#[test]
fn tab_walks_the_placeholders_of_an_accepted_snippet() {
    let (_fx, mut h, p) = setup(&[("S.typ", "\n")]);
    at(&mut h, 0);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Space);
    wait(&mut h, "Ctrl+Space lists something", |h| {
        h.query_by_label_contains("heading").is_some()
    });
    typ(&mut h, "term");
    wait(&mut h, "the term list item", |h| {
        h.query_by_label_contains("term list item").is_some()
    });
    h.key_press_modifiers(Modifiers::NONE, Key::Enter);
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "/ term: description\n");
    typ(&mut h, "größe");
    h.key_press_modifiers(Modifiers::NONE, Key::Tab);
    settle(&mut h);
    typ(&mut h, "2");
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "/ größe: 2\n");
    h.key_press_modifiers(Modifiers::NONE, Key::Tab);
    settle(&mut h);
    assert_ne!(text(&mut h, &p), "/ größe: 2\n", "Tab indents again");
}
