use crate::common::*;
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use std::path::PathBuf;
use std::time::Duration;

type H = Harness<'static, Slot>;

fn setup(name: &str, text: &str) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let path = fx.notes().join(name);
    std::fs::write(&path, text).expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.get_all_by_label(name)
        .next()
        .expect("file in tree")
        .click();
    settle(&mut h);
    (fx, h, path)
}

fn text(h: &mut H, p: &std::path::Path) -> String {
    h.state_mut()
        .app()
        .state
        .docs
        .get(p)
        .expect("doc")
        .text
        .clone()
}

fn select(h: &mut H, range: std::ops::Range<usize>) {
    let st = &mut h.state_mut().app().state;
    if let Some(t) = st.tabs.active_tab_mut() {
        t.pending_cursor = Some(range);
    }
    settle(h);
}

fn key(h: &mut H, k: Key) {
    h.key_press(k);
    settle(h);
}

fn key_mod(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

#[test]
fn enter_continues_list_and_empty_item_removes_marker() {
    let (_fx, mut h, p) = setup("T.md", "");
    h.get_by_role(Role::MultilineTextInput).type_text("- a");
    settle(&mut h);
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &p), "- a\n- ");
    key(&mut h, Key::Enter);
    let t = text(&mut h, &p);
    assert!(
        !t.contains("- \n") && !t.ends_with("- "),
        "marker removed: {t:?}"
    );
    assert!(t.starts_with("- a\n"), "{t:?}");
}

#[test]
fn tab_indents_and_ctrl_shift_b_wraps() {
    let (_fx, mut h, p) = setup("T.md", "- a\n");
    select(&mut h, 3..3);
    key(&mut h, Key::Tab);
    let t = text(&mut h, &p);
    assert!(t.starts_with(' ') || t.starts_with('\t'), "indented: {t:?}");
    assert!(t.contains("- a"), "{t:?}");
    key_mod(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(text(&mut h, &p), "- a\n", "shift+tab outdents");

    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::ApplyEdit {
            path: p.clone(),
            range: 0..4,
            insert: "hello world".into(),
            select: Some(0..5),
        });
    }
    settle(&mut h);
    key_mod(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::B);
    assert_eq!(text(&mut h, &p), "**hello** world");
    key_mod(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::B);
    assert_eq!(
        text(&mut h, &p),
        "hello world",
        "second Ctrl+Shift+B unwraps"
    );
}

#[test]
fn wikilink_autocomplete_inserts_link() {
    let (_fx, mut h, p) = setup("T.md", "");
    h.get_by_role(Role::MultilineTextInput).type_text("[[Id");
    settle(&mut h);
    assert!(
        h.get_all_by_label("Ideas").count() >= 1,
        "popup lists Ideas"
    );
    shot(&mut h, "editor-02-wiki-popup");
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &p), "[[Ideas]]");
    h.get_by_role(Role::MultilineTextInput).type_text("!");
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "[[Ideas]]!");
}

#[test]
fn markdown_link_autocomplete_inserts_a_relative_path() {
    let (fx, mut h, _) = setup("T.md", "");
    std::fs::create_dir_all(fx.notes().join("sub")).expect("mkdir");
    let sub = fx.notes().join("sub").join("S.md");
    std::fs::write(&sub, "").expect("write note");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: sub.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput)
        .type_text("see [it](../Ide");
    settle(&mut h);
    assert!(
        h.get_all_by_label("Ideas").count() >= 1,
        "popup lists Ideas"
    );
    shot(&mut h, "editor-md-link-popup");
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &sub), "see [it](../Ideas.md)");
    h.get_by_role(Role::MultilineTextInput).type_text("!");
    settle(&mut h);
    assert_eq!(text(&mut h, &sub), "see [it](../Ideas.md)!");
}

#[test]
fn wikilink_autocomplete_offers_files_and_replaces_the_whole_target() {
    let (fx, mut h, p) = setup("T.md", "");
    std::fs::write(fx.notes().join("app-tests-native-paths-untested.md"), "").expect("write note");
    let img = fx
        .notes()
        .join("assets")
        .join("Pasted image 20261202232834.png");
    std::fs::create_dir_all(img.parent().expect("parent")).expect("mkdir");
    std::fs::write(&img, b"png").expect("write image");
    let indexed = |h: &mut H| {
        let idx = h.state_mut().app().state.indexer.index();
        idx.read().files().any(|f| f.path == img)
    };
    for _ in wait_frames() {
        h.step();
        if indexed(&mut h) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(indexed(&mut h), "the image is indexed");
    h.get_by_role(Role::MultilineTextInput)
        .type_text("![[Pasted i");
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Pasted image 20261202232834.png")
            .is_some(),
        "popup lists the image"
    );
    shot(&mut h, "u5b-popup");
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &p), "![[Pasted image 20261202232834.png]]");
    select(&mut h, 4..9);
    h.get_by_role(Role::MultilineTextInput).type_text("a");
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "![[Pa image 20261202232834.png]]");
    shot(&mut h, "u5b-inside-link");
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &p), "![[Pasted image 20261202232834.png]]");
}

#[test]
fn heading_completion_offers_subheadings_and_searches_all_notes() {
    let (fx, mut h, p) = setup("T.md", "");
    std::fs::write(
        fx.notes().join("Guide.md"),
        "# Setup\n## Install\n### Windows\n# Use\n## Install\n",
    )
    .expect("write note");
    let st = &h.state_mut().app().state;
    st.indexer.rescan();
    assert!(st.indexer.wait_idle(Duration::from_secs(30)), "indexed");
    h.get_by_role(Role::MultilineTextInput)
        .type_text("[[Guide#Setup#");
    settle(&mut h);
    assert!(h.query_by_label_contains("Windows").is_some());
    shot(&mut h, "heading-subheadings");
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &p), "[[Guide#Setup#Install]]");
    select(&mut h, 0..23);
    h.get_by_role(Role::MultilineTextInput)
        .type_text("[[##inst");
    settle(&mut h);
    shot(&mut h, "heading-search");
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &p), "[[Guide#Use#Install]]");
}

#[test]
fn wikilink_autocomplete_stays_fast_over_50k_files() {
    let fx = Fx::new();
    let big = fx.notes().join("build");
    for d in 0..50 {
        let dir = big.join(format!("d{d:02}"));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for i in 0..1000 {
            std::fs::write(dir.join(format!("libcrate_{d}_{i}.rlib")), "").expect("write file");
        }
    }
    std::fs::create_dir_all(fx.notes().join("assets")).expect("mkdir");
    std::fs::write(fx.notes().join("assets").join("Pasted image 1.png"), b"png")
        .expect("write image");
    let p = fx.notes().join("T.md");
    std::fs::write(&p, "").expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &h.state_mut().app().state;
    assert!(st.indexer.wait_idle(Duration::from_secs(120)), "indexed");
    assert!(st.indexer.index().read().file_count() > 50_000);
    h.get_all_by_label("T.md")
        .next()
        .expect("file in tree")
        .click();
    settle(&mut h);
    let mut worst = Duration::ZERO;
    let mut step = |h: &mut H| {
        let t = std::time::Instant::now();
        h.step();
        worst = worst.max(t.elapsed());
    };
    for c in ["[", "[", "P", "a", "s"] {
        h.get_by_role(Role::MultilineTextInput).type_text(c);
        step(&mut h);
        step(&mut h);
    }
    let t = std::time::Instant::now();
    let shown = |h: &H| h.query_by_label_contains("Pasted image 1.png").is_some();
    while !shown(&h) && t.elapsed() < Duration::from_secs(30) {
        step(&mut h);
        std::thread::sleep(Duration::from_millis(2));
    }
    println!(
        "PERF wiki e2e 50k: worst step {worst:?}, ready {:?}",
        t.elapsed()
    );
    assert!(shown(&h), "popup lists the image in {:?}", text(&mut h, &p));
    assert!(worst < Duration::from_millis(100), "worst step {worst:?}");
    shot(&mut h, "u5c-popup");
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &p), "[[Pasted image 1.png]]");
}

#[test]
fn tag_autocomplete_inserts_existing_tag() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Tagged.md"), "text #project\n").expect("write note");
    let path = fx.notes().join("T.md");
    std::fs::write(&path, "").expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.get_all_by_label("T.md")
        .next()
        .expect("file in tree")
        .click();
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).type_text("#pr");
    settle(&mut h);
    assert!(
        h.get_all_by_label_contains("#project").count() >= 1,
        "popup lists #project"
    );
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &path), "#project");
}

#[test]
fn callouts_front_matter_emoji_and_snippets_complete_in_the_popup() {
    let fx = Fx::new();
    let path = fx.notes().join("T.md");
    std::fs::write(&path, "").expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.get_all_by_label("T.md")
        .next()
        .expect("file in tree")
        .click();
    settle(&mut h);
    let step = |h: &mut H, typed: &str, name: &str, want: &str| {
        h.get_by_role(Role::MultilineTextInput).type_text(typed);
        settle(h);
        shot(h, name);
        key(h, Key::Enter);
        assert_eq!(text(h, &path), want);
    };
    let h = &mut h;
    step(h, "/front", "complete_snippet", "---\ntags: \n---\n");
    step(h, "a", "complete_plain_enter", "---\ntags: a\n\n---\n");
    let head = "---\ntags: a\naliases: \n---\n";
    step(h, "al", "complete_key", head);
    key(h, Key::ArrowDown);
    key(h, Key::ArrowDown);
    step(
        h,
        "so :smil",
        "complete_emoji",
        &format!("{head}so :smile:"),
    );
    key(h, Key::Enter);
    let want = format!("{head}so :smile:\n> [!warning]");
    step(h, "> [!wa", "complete_callout", &want);
}

#[test]
fn tag_popup_needs_an_arrow_key_before_enter_accepts() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Tagged.md"), "#meetings\n").expect("write note");
    let path = fx.notes().join("T.md");
    std::fs::write(&path, "").expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.get_all_by_label("T.md")
        .next()
        .expect("file in tree")
        .click();
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput)
        .type_text("#meeting");
    settle(&mut h);
    key(&mut h, Key::Enter);
    assert_eq!(
        text(&mut h, &path),
        "#meeting\n",
        "Enter is a newline, not the fuzzy match"
    );
    let t0 = std::time::Instant::now();
    while !h
        .state_mut()
        .app()
        .state
        .indexer
        .index()
        .read()
        .all_tags()
        .iter()
        .any(|(t, _)| t == "meeting")
    {
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "T.md never reindexed"
        );
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).type_text("#meeti");
    settle(&mut h);
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(text(&mut h, &path), "#meeting\n#meetings");
}

#[test]
fn find_navigates_and_replaces() {
    let (_fx, mut h, p) = setup("T.md", "foo bar foo baz foo\n");
    h.state_mut().app().state.find_request = true;
    settle(&mut h);
    let q = h
        .get_all_by_role(Role::TextInput)
        .next()
        .expect("find field");
    q.type_text("foo");
    settle(&mut h);
    h.get_by_label("1/3");
    shot(&mut h, "editor-03-find");
    key(&mut h, Key::Enter);
    h.get_by_label("2/3");
    key_mod(&mut h, Modifiers::SHIFT, Key::Enter);
    h.get_by_label("1/3");
    key(&mut h, Key::F3);
    h.get_by_label("2/3");
    assert!(h.query_by_label("Replace all").is_none());
    h.get_by_label("Show/hide replace").click();
    settle(&mut h);
    let r = h
        .get_all_by_role(Role::TextInput)
        .nth(1)
        .expect("replace field");
    r.click();
    settle(&mut h);
    h.get_all_by_role(Role::TextInput)
        .nth(1)
        .expect("replace field")
        .type_text("X");
    settle(&mut h);
    h.get_by_label("Replace all").click();
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "X bar X baz X\n");
    key(&mut h, Key::Escape);
    assert!(h.query_by_label("Replace all").is_none());
}

#[test]
fn highlighted_screenshots() {
    let md = "---\ntitle: Demo\n---\n# Heading one\n\nSome **bold**, *italic*, ~~strike~~ and `code` with a [link](https://example.org).\nA wiki link [[Ideas|alias]] and a #tag, math $a^2+b^2$.\n\n> quote\n\n- [ ] task\n- item\n\n```rust\nfn main() {}\n```\n\n<!-- comment -->\n";
    let (_fx, mut h, _p) = setup("Demo.md", md);
    shot(&mut h, "editor-01-highlight-md");
    let typ = "= Heading\n#let x = 3\nSome *strong* and _emph_ text, $x^2 + y$ and #strong[call].\n// comment\n#let s = \"string\"\n";
    let (_fx2, mut h2, _p2) = setup("Demo.typ", typ);
    shot(&mut h2, "editor-04-highlight-typ");
}

#[test]
fn layout_time_100kb() {
    let block = "# Heading\n\nSome **bold** and *italic* text with `code`, a [[Wiki|alias]] and [l](http://x.y).\n\n- item $a^2$\n- item two\n\n```rs\nlet x = 1;\n```\n\n";
    let mut s = String::new();
    while s.len() < 100 * 1024 {
        s.push_str(block);
    }
    let style = iron_sheets::theme::Theme::default().editor;
    let md = || {
        iron_sheets::editor::highlight::layout(
            &s,
            iron_sheets_core::FileKind::Markdown,
            &style,
            800.0,
        )
    };
    drop(md());
    let t = std::time::Instant::now();
    let n = 10;
    for _ in 0..n {
        std::hint::black_box(md());
    }
    let per = t.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
    println!("layout() 100 KB markdown: {per:.2} ms ({} bytes)", s.len());
}

fn wide(fx: &Fx, text: &str) -> H {
    let mut h = super::own_editor::open(fx, "Wide.md", text, true);
    h.state_mut().app().state.config.editor_wrap = false;
    settle(&mut h);
    h
}

fn jump_to(h: &mut H, at: usize) {
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(at..at);
    settle(h);
}

#[test]
fn a_jump_beside_the_unwrapped_pane_scrolls_by_the_least() {
    use super::own_editor::caret;
    let fx = Fx::new();
    let long = "word ".repeat(200);
    let text = format!("{}{long}\nend\n", "short line\n".repeat(150));
    let line = text.find(&long).expect("long line");
    let mut h = wide(&fx, &text);
    let pane = h.get_by_role(Role::MultilineTextInput).rect();
    jump_to(&mut h, line);
    let x0 = caret(&mut h, line).left();
    let w = (caret(&mut h, line + 10).left() - x0) / 10.0;
    let cols = ((pane.right() - x0) / w) as usize + 5;
    jump_to(&mut h, 0);
    assert!(caret(&mut h, 0).left() >= pane.left() - 1.0);
    jump_to(&mut h, line + cols);
    let c = caret(&mut h, line + cols);
    assert!(
        c.right() <= pane.right() && c.left() > pane.right() - 120.0,
        "the caret comes in at the right edge, not in the middle: {c:?} in {pane:?}"
    );
    jump_to(&mut h, line + cols + 2);
    let c = caret(&mut h, line + cols + 2);
    assert!(
        c.right() <= pane.right() && c.left() > pane.right() - 120.0,
        "a step beside the edge scrolls a little: {c:?} in {pane:?}"
    );
    jump_to(&mut h, line + 2);
    let c = caret(&mut h, line + 2);
    assert!(
        c.left() >= pane.left() && c.left() < pane.left() + 120.0,
        "back to the start shows it at the left edge: {c:?} in {pane:?}"
    );
}

#[test]
fn the_unwrapped_width_shrinks_after_deleting_the_longest_line() {
    use super::own_editor::caret;
    let fx = Fx::new();
    let text = format!("short\n{}\nshort line\n", "w".repeat(3000));
    let mut h = wide(&fx, &text);
    let pane = h.get_by_role(Role::MultilineTextInput).rect();
    h.event(egui::Event::PointerMoved(pane.center()));
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(-20_000.0, 0.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    };
    h.event(wheel.clone());
    settle(&mut h);
    assert!(
        caret(&mut h, 0).left() < pane.left() - 1000.0,
        "the long line scrolls the pane sideways"
    );
    let p = fx.notes().join("Wide.md");
    if let Some(d) = h.state_mut().app().state.docs.get_mut(&p) {
        d.apply_edit(6..3007, "");
    }
    settle(&mut h);
    h.event(wheel);
    settle(&mut h);
    assert!(
        caret(&mut h, 0).left() >= pane.left() - 1.0,
        "without the long line there is nothing to scroll to: {:?} in {pane:?}",
        caret(&mut h, 0)
    );
}

#[test]
fn link_completion_does_not_open_on_caret_navigation_and_ctrl_space_opens_it() {
    let fx = Fx::new();
    let path = fx.notes().join("LinkNav.md");
    std::fs::write(&path, "See [[Id]] here.\nLine two\n").expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    select(&mut h, 0..0);

    for _ in 0..8 {
        key(&mut h, Key::ArrowRight);
        assert!(
            h.query_by_label("Ideas").is_none(),
            "arrow navigation through [[Id]] must not open completion"
        );
    }
    key(&mut h, Key::Home);
    assert!(h.query_by_label("Ideas").is_none());
    key(&mut h, Key::End);
    assert!(h.query_by_label("Ideas").is_none());
    key(&mut h, Key::ArrowDown);
    assert!(h.query_by_label("Ideas").is_none());
    shot(&mut h, "link-complete-no-popup-on-move");

    select(&mut h, 8..8);
    assert!(
        h.query_by_label("Ideas").is_none(),
        "placing caret inside existing link must not open completion"
    );
    key_mod(&mut h, Modifiers::COMMAND, Key::Space);
    assert!(
        h.query_by_label("Ideas").is_some(),
        "Ctrl+Space opens completion inside existing link"
    );
    assert_eq!(
        text(&mut h, &path),
        "See [[Id]] here.\nLine two\n",
        "Ctrl+Space must not insert a space"
    );
    shot(&mut h, "link-complete-ctrl-space");
    key(&mut h, Key::Escape);
    assert!(h.query_by_label("Ideas").is_none());

    select(
        &mut h,
        "See [[Id]] here.\nLine two\n".len().."See [[Id]] here.\nLine two\n".len(),
    );
    h.get_by_role(Role::MultilineTextInput).type_text("[[Re");
    settle(&mut h);
    assert!(
        h.query_by_label("Reading").is_some(),
        "typing [[ opens completion"
    );
    shot(&mut h, "link-complete-on-type");
    key(&mut h, Key::Enter);
    assert_eq!(
        text(&mut h, &path),
        "See [[Id]] here.\nLine two\n[[Reading]]"
    );
}

#[test]
fn link_completion_settings_and_ctrl_n_p_navigation() {
    let fx = Fx::new();
    let path = fx.notes().join("CompleteCfg.md");
    std::fs::write(&path, "\nsecond line\n").expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);

    h.state_mut().app().state.config.completion_on_type = false;
    select(&mut h, 0..0);
    h.get_by_role(Role::MultilineTextInput).type_text("[[Pl");
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Plan").is_none(),
        "completion_on_type=false prevents auto-open"
    );
    key_mod(&mut h, Modifiers::COMMAND, Key::Space);
    assert!(
        h.query_by_label_contains("Plan").is_some(),
        "Ctrl+Space opens completion even when completion_on_type=false"
    );
    let tabs_before = h.state_mut().app().state.tabs.tabs.len();
    key_mod(&mut h, Modifiers::COMMAND, Key::N);
    assert_eq!(h.state_mut().app().state.tabs.tabs.len(), tabs_before);
    assert_eq!(
        h.state_mut().app().state.ui.editor_features.wiki_selected(),
        Some(1)
    );
    shot(&mut h, "link-complete-ctrl-n-p");
    key_mod(&mut h, Modifiers::COMMAND, Key::P);
    assert!(!h.state_mut().app().state.palette.open);
    assert_eq!(
        h.state_mut().app().state.ui.editor_features.wiki_selected(),
        Some(0)
    );

    h.state_mut().app().state.config.completion_arrow_keys = false;
    key(&mut h, Key::ArrowDown);
    assert!(
        h.query_by_label_contains("Plan").is_none(),
        "ArrowDown with completion_arrow_keys=false dismisses popup"
    );
    h.get_by_role(Role::MultilineTextInput).type_text("X");
    settle(&mut h);
    assert_eq!(text(&mut h, &path), "[[Pl\nsecoXnd line\n");

    select(&mut h, 4..4);
    key_mod(&mut h, Modifiers::COMMAND, Key::Space);
    assert!(h.query_by_label_contains("Plan").is_some());
    let editor_rect = h.get_by_role(Role::MultilineTextInput).rect();
    let outside = egui::pos2(editor_rect.right() - 20.0, editor_rect.bottom() - 20.0);
    h.event(egui::Event::PointerMoved(outside));
    h.event(egui::Event::PointerButton {
        pos: outside,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.event(egui::Event::PointerButton {
        pos: outside,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Plan").is_none(),
        "clicking outside popup dismisses it"
    );
}

#[test]
fn completion_prefetch_stays_idle_and_opens_wiki_popup_on_first_frame() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Tagged.md"), "#project\n").expect("write tagged");
    let many = fx.notes().join("z_many");
    std::fs::create_dir_all(&many).expect("mkdir");
    for i in 0..600 {
        std::fs::write(many.join(format!("z_{i:04}.txt")), "").expect("write file");
    }
    let path = fx.notes().join("T.md");
    std::fs::write(&path, "").expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    assert!(
        h.state_mut()
            .app()
            .state
            .indexer
            .wait_idle(Duration::from_secs(20)),
        "indexed"
    );
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let t = std::time::Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        let warm = {
            let st = &h.state_mut().app().state;
            st.ui.editor_features.wiki_warm(&st.indexer)
        };
        if warm {
            break;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        {
            let st = &h.state_mut().app().state;
            st.ui.editor_features.wiki_warm(&st.indexer)
        },
        "prefetch warms completion cache in background"
    );
    wait_quiet_frames(&mut h, 20);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    h.event(egui::Event::Text("[[".into()));
    h.step();
    assert!(
        h.query_by_label_contains("Listing files...").is_none(),
        "warm cache must never flash Listing files..."
    );
    assert_eq!(
        h.state_mut().app().state.ui.editor_features.wiki_selected(),
        Some(0),
        "popup model is populated synchronously on the very first frame"
    );
    h.step();
    assert!(
        h.query_by_label_contains("Plan").is_some(),
        "popup items are visible immediately"
    );
    shot(&mut h, "completion-prefetch-instant");
    key(&mut h, Key::Enter);
    assert!(text(&mut h, &path).starts_with("[["));
    h.get_by_role(Role::MultilineTextInput).type_text(" #pr");
    settle(&mut h);
    assert!(
        h.query_by_label_contains("#project").is_some(),
        "tag completion reuses prefetched tags"
    );
}

#[test]
fn esc_closes_the_link_popup_and_typing_goes_on() {
    let (_fx, mut h, p) = setup("T.md", "");
    h.get_by_role(Role::MultilineTextInput).type_text("[[Id");
    settle(&mut h);
    assert!(
        h.get_all_by_label("Ideas").count() >= 1,
        "the popup is open"
    );
    key(&mut h, Key::Escape);
    assert_eq!(h.query_all_by_label("Ideas").count(), 0, "Esc closes it");
    h.event(egui::Event::Text("x".into()));
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "[[Idx");
}
