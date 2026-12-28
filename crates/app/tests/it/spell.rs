use crate::common::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::editor::highlight::SQUIGGLE;
use iron_sheets_app_core::modules::{Module, SPELL};
use iron_sheets_app_core::spell::{SpellModule, WordMenu};
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn setup(text: &str) -> (Fx, H, PathBuf) {
    setup_with(text, None, true)
}

fn setup_with(text: &str, limit_kb: Option<u32>, spell: bool) -> (Fx, H, PathBuf) {
    setup_dicts(text, limit_kb, spell, &[])
}

fn setup_dicts(
    text: &str,
    limit_kb: Option<u32>,
    spell: bool,
    extra: &[(&str, &[u8])],
) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let dicts = fx.dir.path().join("dicts");
    std::fs::create_dir_all(&dicts).expect("dicts dir");
    for (name, bytes) in extra {
        std::fs::write(dicts.join(name), bytes).expect("extra dictionary");
    }
    std::fs::write(
        dicts.join("en_X.aff"),
        "SET UTF-8\nSFX S Y 1\nSFX S 0 s .\n",
    )
    .expect("aff");
    std::fs::write(dicts.join("en_X.dic"), "17\nthe\nquick\nbrown\nfox/S\njumps\nover\nlazy\ndog/S\nhello\nworld\nnote\nis\nquiet\nand\nare\nnot\nchecked\n")
        .expect("dic");
    let path = fx.notes().join("Spelling.md");
    std::fs::write(&path, text).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_spell = spell;
    if let Some(kb) = limit_kb {
        o.config.highlight_limit_kb = kb;
    }
    o.config.spell_dirs = vec![dicts.to_string_lossy().into_owned()];
    let mut h = harness(o);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.get_all_by_label("Spelling.md")
        .next()
        .expect("file in tree")
        .click();
    settle(&mut h);
    (fx, h, path)
}

fn word_menu(h: &mut H, word: &str) -> WordMenu {
    let st = &h.state().app.as_ref().expect("app").state;
    let text = st
        .tabs
        .active_path()
        .and_then(|p| st.docs.get(p))
        .map(|d| d.text.clone())
        .unwrap_or_default();
    let free = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
    let m = spell(h);
    text.match_indices(word)
        .map(|(i, _)| i)
        .filter(|&i| {
            free(text[..i].chars().next_back()) && free(text[i + word.len()..].chars().next())
        })
        .map(|i| m.word_menu(&text, i..i + word.len()))
        .find(|r| *r != WordMenu::Fine)
        .unwrap_or(WordMenu::Fine)
}

fn spell(h: &mut H) -> &SpellModule {
    h.state()
        .app
        .as_ref()
        .expect("app")
        .state
        .modules
        .get::<SpellModule>(SPELL)
        .expect("spell module is on")
}

fn until(h: &mut H, what: &str, done: impl Fn(&mut H) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
}

fn red_pixels(h: &mut H, name: &str) -> usize {
    let p = shot(h, name);
    let img = image::open(p).expect("png").to_rgba8();
    img.pixels().filter(|p| p.0 == SQUIGGLE.to_array()).count()
}

fn right_click_word(h: &mut H) {
    let r = h.get_by_role(Role::MultilineTextInput).rect();
    let pos = r.min + egui::vec2(36.0, 8.0);
    h.hover_at(pos);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    settle(h);
}

fn button<'a>(h: &'a H, label: &str) -> Option<egui_kittest::Node<'a>> {
    h.query_all_by_role(Role::Button)
        .find(|n| n.accesskit_node().label().is_some_and(|l| l == label))
}

const NOTE: &str =
    "quikc the brown fox\n\n`quikc` and 42 and https://quikc.example are not checked\n";

#[test]
fn a_word_added_to_the_workspace_is_kept_apart_from_the_personal_list() {
    let (fx, mut h, _) = setup(NOTE);
    until(&mut h, "the squiggle", |h| {
        word_menu(h, "quikc") != WordMenu::Fine
    });
    right_click_word(&mut h);
    until(&mut h, "the menu", |h| {
        button(h, "Add to workspace dictionary").is_some()
    });
    shot(&mut h, "spell_menu_workspace");
    h.get_by_label("Add to workspace dictionary").click();
    settle(&mut h);
    until(&mut h, "the squiggle to go", |h| {
        spell(h).in_flight() == 0 && word_menu(h, "quikc") == WordMenu::Fine
    });
    let state = &h.state_mut().app().state;
    let list = state.store.words_file(&state.workspace.name);
    assert_eq!(std::fs::read_to_string(list).expect("words"), "quikc\n");
    assert!(!fx.dirs().config.join("spell-words.txt").exists());
}

#[test]
fn a_misspelled_word_is_underlined_and_the_menu_offers_suggestions_and_add() {
    let (fx, mut h, p) = setup(NOTE);
    until(&mut h, "the squiggle", |h| {
        word_menu(h, "quikc") != WordMenu::Fine
    });
    settle(&mut h);
    let with = red_pixels(&mut h, "spell_squiggle");
    assert!(with >= 8, "an underline under quikc: {with} red pixels");

    right_click_word(&mut h);
    until(&mut h, "the suggestions", |h| {
        h.query_by_label_contains("Add to dictionary").is_some()
    });
    assert!(button(&h, "quick").is_some(), "suggestion for quikc");
    assert!(
        h.query_by_label_contains("Select all").is_some(),
        "the usual entries are still there"
    );
    shot(&mut h, "spell_menu");

    h.get_by_label_contains("Add to dictionary").click();
    settle(&mut h);
    until(&mut h, "the squiggle to go", |h| {
        spell(h).in_flight() == 0 && word_menu(h, "quikc") == WordMenu::Fine
    });
    settle(&mut h);
    let without = red_pixels(&mut h, "spell_added");
    assert!(
        without < with / 2,
        "the underline is gone after adding the word: {without} vs {with}"
    );
    assert_eq!(
        std::fs::read_to_string(fx.dirs().config.join("spell-words.txt"))
            .expect("personal dictionary"),
        "quikc\n"
    );
    assert_eq!(
        h.state_mut().app().state.docs.get(&p).expect("doc").text,
        NOTE,
        "the note itself is untouched"
    );
}

#[test]
fn a_latin1_dictionary_and_hyphenated_words_are_checked() {
    let (_fx, mut h, _p) = setup_dicts(
        "M\u{e4}dchen \u{fc}ber die Stra\u{df}e\n\nwell-known M\u{e4}dchn and well-knwon\n",
        None,
        true,
        &[
            ("de_L.aff", b"SET ISO8859-1\nTRY esianrtolcdugmphbyfvkw\n"),
            ("de_L.dic", b"4\nM\xE4dchen\n\xFCber\ndie\nStra\xDFe\n"),
            ("en_W.aff", b"SET UTF-8\n"),
            ("en_W.dic", b"2\nwell\nknown\n"),
        ],
    );
    until(&mut h, "the squiggles", |h| {
        spell(h).in_flight() == 0
            && word_menu(h, "M\u{e4}dchn") != WordMenu::Fine
            && word_menu(h, "knwon") != WordMenu::Fine
    });
    settle(&mut h);
    assert!(
        spell(&mut h)
            .langs()
            .is_some_and(|l| l.iter().any(|l| l.id == "de_L"
                && matches!(
                    l.state,
                    iron_sheets_app_core::spell::LangState::Loaded { .. }
                ))),
        "{:?}",
        spell(&mut h).langs()
    );
    for w in [
        "M\u{e4}dchen",
        "\u{fc}ber",
        "Stra\u{df}e",
        "well",
        "known",
        "well-known",
    ] {
        assert_eq!(word_menu(&mut h, w), WordMenu::Fine, "{w} is right");
    }
    let n = red_pixels(&mut h, "spell_latin1");
    assert!(n >= 16, "two underlines: {n} red pixels");
}

#[test]
fn an_abbreviation_the_dictionary_lists_with_its_dot_is_not_underlined() {
    let (_fx, mut h, _p) = setup_dicts(
        "bzw. usw. quikc z. B. bzwx.\n",
        None,
        true,
        &[
            ("de_A.aff", b"SET UTF-8\n"),
            ("de_A.dic", b"2\nbzw.\nusw.\n"),
        ],
    );
    until(&mut h, "the squiggles", |h| {
        spell(h).in_flight() == 0
            && word_menu(h, "quikc") != WordMenu::Fine
            && word_menu(h, "bzwx") != WordMenu::Fine
    });
    settle(&mut h);
    for w in ["bzw", "usw"] {
        assert_eq!(word_menu(&mut h, w), WordMenu::Fine, "{w}. is right");
    }
    let n = red_pixels(&mut h, "spell_abbreviation");
    assert!(n >= 16, "quikc and bzwx are underlined: {n} red pixels");
}

#[test]
fn choosing_a_suggestion_replaces_the_word() {
    let (_fx, mut h, p) = setup(NOTE);
    until(&mut h, "the squiggle", |h| {
        word_menu(h, "quikc") != WordMenu::Fine
    });
    settle(&mut h);
    right_click_word(&mut h);
    until(&mut h, "the suggestions", |h| {
        h.query_by_label_contains("Add to dictionary").is_some()
    });
    button(&h, "quick").expect("suggestion").click();
    settle(&mut h);
    let text = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&p)
        .expect("doc")
        .text
        .clone();
    assert!(text.starts_with("quick the brown fox\n"), "{text:?}");
}

fn long_note() -> String {
    format!(
        "quikc the brown fox\n\n{}",
        (0..200)
            .map(|i| format!("the quick brown fox jumps over the lazy dog {i}\n\n"))
            .collect::<String>()
    )
}

#[test]
fn squiggles_also_work_in_the_exact_and_the_big_note_layout() {
    for (limit, what) in [(None, "exact incremental"), (Some(4), "big highlighted")] {
        let (_fx, mut h, _p) = setup_with(&long_note(), limit, true);
        until(&mut h, "the squiggle", |h| {
            word_menu(h, "quikc") != WordMenu::Fine
        });
        settle(&mut h);
        let n = red_pixels(
            &mut h,
            &format!("spell_squiggle_{}", what.split(' ').next().unwrap_or("x")),
        );
        assert!(n >= 8, "{what}: an underline under quikc, {n} red pixels");
        let cached = spell(&mut h).cached();
        assert!(
            (1..150).contains(&cached),
            "{what}: {cached} paragraphs checked"
        );
    }
}

#[test]
fn the_menu_offers_no_spelling_for_a_word_in_a_code_span() {
    let (_fx, mut h, p) = setup("`quikc` the brown fox\n\nquikc is the note\n");
    until(&mut h, "the squiggle", |h| {
        word_menu(h, "quikc") != WordMenu::Fine
    });
    settle(&mut h);
    right_click_word(&mut h);
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    assert!(
        h.query_by_label_contains("Select all").is_some(),
        "the menu is open"
    );
    assert!(
        h.query_by_label_contains("Add to dictionary").is_none()
            && h.query_by_label_contains("suggestions").is_none()
    );
    assert!(button(&h, "quick").is_none());
    shot(&mut h, "spell_menu_code_span");
    assert!(
        h.state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .expect("doc")
            .text
            .starts_with("`quikc`")
    );
}

#[test]
fn turning_spell_check_on_underlines_the_open_note_without_editing() {
    for (note, limit, what) in [
        (NOTE.to_string(), None, "whole"),
        (long_note(), None, "exact"),
        (long_note(), Some(4), "big"),
    ] {
        let (_fx, mut h, _p) = setup_with(&note, limit, false);
        settle(&mut h);
        let st = &mut h.state_mut().app().state;
        st.config.module_spell = true;
        iron_sheets_app_core::settings_model::apply(st, false);
        until(&mut h, "the squiggle", |h| {
            word_menu(h, "quikc") != WordMenu::Fine
        });
        settle(&mut h);
        let n = red_pixels(&mut h, &format!("spell_switched_on_{what}"));
        assert!(
            n >= 8,
            "{what}: an underline without editing, {n} red pixels"
        );
    }
}

#[test]
#[ignore]
fn bench_spell_keystroke_frames() {
    let note: String = (0..1200)
        .map(|i| {
            format!("the quick brown fox jumps over the lazy dog {i} and hello world is quiet\n\n")
        })
        .collect();
    for spell_on in [false, true] {
        let (_fx, mut h, _p) = setup_with(&note, None, spell_on);
        if spell_on {
            until(&mut h, "the first results", |h| {
                spell(h).cached() > 0 && spell(h).in_flight() == 0
            });
        }
        settle(&mut h);
        let mid = note.len() / 2;
        let mid = (0..=mid)
            .rev()
            .find(|&i| note.is_char_boundary(i) && note[..i].ends_with(' '))
            .unwrap_or(0);
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(mid..mid);
        }
        settle(&mut h);
        let mut keys = Vec::new();
        for k in 0..40 {
            h.event(egui::Event::Text(if k % 6 == 5 { " " } else { "a" }.into()));
            let t = Instant::now();
            h.step();
            keys.push(t.elapsed().as_secs_f64() * 1000.0);
            std::thread::sleep(Duration::from_millis(30));
        }
        keys.sort_by(f64::total_cmp);
        settle(&mut h);
        if spell_on {
            until(&mut h, "the check after typing", |h| {
                spell(h).in_flight() == 0
            });
        }
        settle(&mut h);
        let mut idle = Vec::new();
        for _ in 0..20 {
            let t = Instant::now();
            h.step();
            idle.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        idle.sort_by(f64::total_cmp);
        eprintln!(
            "SPELL {} 100 KB: keystroke frame median {:.2} ms (min {:.2}, max {:.2}); idle frame median {:.2} ms; immediate repaint wanted when idle: {}; paragraphs checked {}",
            if spell_on { "on " } else { "off" },
            keys[keys.len() / 2],
            keys[0],
            keys[keys.len() - 1],
            idle[idle.len() / 2],
            wants_immediate_repaint(&h),
            if spell_on { spell(&mut h).cached() } else { 0 }
        );
    }
}

#[test]
fn the_squiggle_is_wavy() {
    let (_fx, mut h, _p) = setup(NOTE);
    until(&mut h, "the squiggle", |h| {
        word_menu(h, "quikc") != WordMenu::Fine
    });
    settle(&mut h);
    let p = shot(&mut h, "spell_wavy");
    let img = image::open(p).expect("png").to_rgba8();
    let mut rows: Vec<u32> = img
        .enumerate_pixels()
        .filter(|(_, _, p)| p.0 == SQUIGGLE.to_array())
        .map(|(_, y, _)| y)
        .collect();
    let n = rows.len();
    rows.sort_unstable();
    rows.dedup();
    assert!(n >= 8, "a squiggle under quikc: {n} red pixels");
    assert!(
        rows.len() >= 3
            && rows
                .last()
                .zip(rows.first())
                .is_some_and(|(b, a)| b - a <= 4),
        "the squiggle goes up and down over a few pixel rows: {rows:?}"
    );
}

#[test]
fn typing_in_a_paragraph_keeps_its_squiggles() {
    let text = "quikc the brown fox\n";
    let (_fx, mut h, p) = setup(text);
    until(&mut h, "the squiggle", |h| {
        word_menu(h, "quikc") != WordMenu::Fine
    });
    settle(&mut h);
    let end = text.trim_end().len();
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(end..end);
    }
    settle(&mut h);
    let mut missing = Vec::new();
    for (k, c) in " jumps".chars().enumerate() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
        if red_pixels(&mut h, &format!("spell_typing_{k}")) < 8 {
            missing.push(k);
        }
    }
    assert!(
        h.state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .expect("doc")
            .text
            .starts_with("quikc the brown fox jumps"),
        "the keys reached the editor"
    );
    assert!(
        missing.is_empty(),
        "the squiggle under quikc vanished on keystrokes {missing:?}"
    );
}

fn checked(h: &mut H) {
    until(h, "the check", |h| {
        spell(h).cached() > 0 && spell(h).in_flight() == 0
    });
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    settle(h);
}

fn scope(h: &mut H, on: bool) {
    let st = &mut h.state_mut().app().state;
    st.config.spell_quotes = on;
    st.config.spell_quote_callouts = on;
    iron_sheets_app_core::settings_model::apply(st, false);
}

#[test]
fn quotations_and_quote_callouts_are_not_underlined_unless_switched_on() {
    use iron_sheets_core::config::ViewMode;
    for (i, (note, view)) in [
        ("the fox\n\nthe \"quikc and the\" fox\n", ViewMode::Source),
        (
            "the fox\n\nthe \u{201c}quikc\u{201d} fox\n",
            ViewMode::Source,
        ),
        (
            "the fox\n\n> [!QUOTE] The fox\n> the quikc fox\n",
            ViewMode::Source,
        ),
        ("the fox\n\nthe \"quikc and the\" fox\n", ViewMode::Live),
        (
            "the fox\n\n> [!QUOTE] The fox\n> the quikc fox\n",
            ViewMode::Live,
        ),
        ("the fox\n\n> [!quote]\n> the quikc fox\n", ViewMode::Live),
    ]
    .into_iter()
    .enumerate()
    {
        let (_fx, mut h, _p) = setup(note);
        h.state_mut()
            .app()
            .state
            .commands
            .push(iron_sheets::command::Command::SetViewMode(view));
        settle(&mut h);
        checked(&mut h);
        let n = red_pixels(&mut h, &format!("spell_quoted_default_{i}"));
        assert_eq!(n, 0, "{note:?} {view:?}: not underlined by default");
        scope(&mut h, true);
        until(&mut h, &format!("{note:?} {view:?} flagged"), |h| {
            word_menu(h, "quikc") != WordMenu::Fine
        });
        checked(&mut h);
        let n = red_pixels(&mut h, &format!("spell_quoted_on_{i}"));
        assert!(
            n >= 8,
            "{note:?} {view:?}: underlined when on, {n} red pixels"
        );
    }
}

#[test]
fn the_callout_type_word_is_not_underlined() {
    let (_fx, mut h, _p) = setup("the fox\n\n> [!QUOTE] The fox\n> the fox\n");
    scope(&mut h, true);
    checked(&mut h);
    assert_eq!(red_pixels(&mut h, "spell_callout_type"), 0);
}

fn type_over(h: &mut H, path: &std::path::Path, what: &str, with: &str) {
    let text = h
        .state_mut()
        .app()
        .state
        .docs
        .get(path)
        .expect("doc")
        .text
        .clone();
    let at = text.find(what).expect("text");
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at + what.len());
    }
    settle(h);
    h.event(egui::Event::Text(with.into()));
    settle(h);
}

#[test]
fn editing_a_callout_header_rechecks_its_body() {
    use iron_sheets_core::config::ViewMode;
    for view in [ViewMode::Source, ViewMode::Live] {
        let (_fx, mut h, p) =
            setup("the fox\n\n> [!note] The fox\n> the quikc fox\n> the brwn fox\n\nthe fox\n");
        h.state_mut()
            .app()
            .state
            .commands
            .push(iron_sheets::command::Command::SetViewMode(view));
        settle(&mut h);
        checked(&mut h);
        assert!(
            red_pixels(&mut h, "spell_callout_note") >= 16,
            "{view:?}: a note callout is checked"
        );
        type_over(&mut h, &p, "[!note]", "[!quote]");
        checked(&mut h);
        assert_eq!(
            red_pixels(&mut h, &format!("spell_callout_to_quote_{view:?}")),
            0,
            "{view:?}: the body of the new quote callout is skipped"
        );
        type_over(&mut h, &p, "[!quote]", "[!note]");
        checked(&mut h);
        assert!(
            red_pixels(&mut h, &format!("spell_callout_back_{view:?}")) >= 16,
            "{view:?}: back to note, the body is checked again"
        );
        type_over(&mut h, &p, "[!note] The fox", "[!quote] The fox");
        checked(&mut h);
        assert_eq!(red_pixels(&mut h, "spell_callout_quote_again"), 0);
        type_over(&mut h, &p, "> the brwn", "\n> the brwn");
        checked(&mut h);
        let red = red_pixels(&mut h, &format!("spell_callout_split_{view:?}"));
        assert!(
            red >= 8,
            "{view:?}: a blank line ends the callout, the quote below it is checked: {red}"
        );
    }
}

#[test]
fn the_new_spell_and_math_rows_are_in_settings() {
    let (_fx, mut h, _p) = setup("the fox\n");
    let st = &mut h.state_mut().app().state;
    st.settings.open = true;
    st.settings.search = "Check spelling".into();
    settle(&mut h);
    shot(&mut h, "settings_spell_quotes");
    for label in [
        "Check spelling inside quotation marks",
        "Check spelling in quote callouts",
    ] {
        h.query_all_by(|n| {
            n.role() == Role::CheckBox && n.label().is_some_and(|l| l.trim() == label)
        })
        .next()
        .unwrap_or_else(|| panic!("{label} row"))
        .click();
        settle(&mut h);
    }
    let c = &h.state_mut().app().state.config;
    assert!(
        c.spell_quotes && c.spell_quote_callouts,
        "both were off by default"
    );
    h.state_mut().app().state.settings.search = "partly formatted".into();
    settle(&mut h);
    shot(&mut h, "settings_spell_join");
    h.query_all_by(|n| {
        n.role() == Role::CheckBox
            && n.label()
                .is_some_and(|l| l.trim() == "Check partly formatted words whole")
    })
    .next()
    .expect("partly formatted row")
    .click();
    settle(&mut h);
    assert!(
        !h.state_mut().app().state.config.spell_join_formatted,
        "on by default, the click switches it off"
    );
    h.state_mut().app().state.settings.search = "Fallback math".into();
    settle(&mut h);
    shot(&mut h, "settings_math_fallback");
    assert!(
        h.query_all_by(|n| n
            .label()
            .is_some_and(|l| l.contains("Fallback math syntax for empty blocks")))
            .next()
            .is_some()
    );
}

fn caret_at(h: &mut H, at: usize) {
    let st = &mut h.state_mut().app().state;
    if let Some(t) = st.tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at);
    }
    settle(h);
}

fn fix_key(h: &mut H, m: egui::Modifiers) {
    h.key_press_modifiers(m, egui::Key::Period);
    settle(h);
}

fn text_of(h: &mut H, p: &std::path::Path) -> String {
    h.state_mut()
        .app()
        .state
        .docs
        .get(p)
        .map(|d| d.text.clone())
        .unwrap_or_default()
}

#[test]
fn ctrl_period_opens_the_suggestions_for_the_word_before_the_caret_keyboard_first() {
    let note = "quikc the brwn fox and the dog\n";
    let (_fx, mut h, p) = setup(note);
    until(&mut h, "the squiggles", |h| {
        word_menu(h, "brwn") != WordMenu::Fine && word_menu(h, "quikc") != WordMenu::Fine
    });
    let st = &h.state().app.as_ref().expect("app").state;
    let i = st
        .keymap
        .index_of("edit.spell_fix")
        .expect("a keymap entry");
    assert_eq!(st.keymap.hint(i), "Ctrl+Period");
    caret_at(&mut h, note.find("and").expect("and") + 1);
    let altgr = egui::Modifiers {
        alt: true,
        ctrl: true,
        command: true,
        ..Default::default()
    };
    let ev = &mut h.input_mut().events;
    ev.push(egui::Event::ModifiersChanged(altgr));
    for pressed in [true, false] {
        ev.push(egui::Event::Key {
            key: egui::Key::Period,
            physical_key: Some(egui::Key::Period),
            pressed,
            repeat: false,
            modifiers: altgr,
        });
        if pressed {
            ev.push(egui::Event::Text("·".into()));
        }
    }
    h.step();
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::default()));
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Add to dictionary").is_none(),
        "AltGr+. that types a character is typing, not the spelling key"
    );
    let typed = "quikc the brwn fox a·nd the dog\n";
    assert_eq!(text_of(&mut h, &p), typed);
    caret_at(&mut h, typed.find(" a·nd").expect("a·nd"));
    fix_key(&mut h, egui::Modifiers::COMMAND);
    until(&mut h, "the suggestions", |h| button(h, "brown").is_some());
    settle(&mut h);
    shot(&mut h, "spell_fix_popup");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label_contains("Add to dictionary").is_none());
    assert_eq!(text_of(&mut h, &p), typed, "Esc changes nothing");
    fix_key(&mut h, egui::Modifiers::COMMAND);
    until(&mut h, "the suggestions again", |h| {
        button(h, "brown").is_some()
    });
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(text_of(&mut h, &p), "quikc the brown fox a·nd the dog\n");
    h.event(egui::Event::Text("!".into()));
    settle(&mut h);
    assert_eq!(
        text_of(&mut h, &p),
        "quikc the brown! fox a·nd the dog\n",
        "the caret is back in the editor after the fixed word"
    );
}

fn open_fix(h: &mut H) {
    fix_key(h, egui::Modifiers::COMMAND);
    until(h, "the suggestions", |h| button(h, "brown").is_some());
    settle(h);
}

#[test]
fn the_spelling_popup_closed_by_a_click_elsewhere_leaves_the_focus_there() {
    let note = "the brwn fox\n";
    let (_fx, mut h, p) = setup(note);
    until(&mut h, "the squiggle", |h| {
        word_menu(h, "brwn") != WordMenu::Fine
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(iron_sheets::command::Command::SetSidebarView(
            iron_sheets::state::SidebarView::Search,
        ));
    settle(&mut h);
    caret_at(&mut h, note.len() - 1);
    open_fix(&mut h);
    h.query_all_by_role(Role::TextInput)
        .find(|n| n.rect().left() < 260.0)
        .expect("the search field")
        .click();
    settle(&mut h);
    assert!(button(&h, "brown").is_none(), "the popup closed");
    h.event(egui::Event::Text("zz".into()));
    settle(&mut h);
    assert_eq!(
        text_of(&mut h, &p),
        note,
        "the typing went to the search field"
    );
}

#[test]
fn ctrl_period_in_preview_view_is_dropped_not_kept_for_later() {
    let note = "the brwn fox\n";
    let (_fx, mut h, _p) = setup(note);
    until(&mut h, "the squiggle", |h| {
        word_menu(h, "brwn") != WordMenu::Fine
    });
    caret_at(&mut h, note.len() - 1);
    let set_view = |h: &mut H, v| {
        h.state_mut()
            .app()
            .state
            .commands
            .push(iron_sheets::command::Command::SetViewMode(v));
        settle(h);
    };
    set_view(&mut h, iron_sheets_core::config::ViewMode::Preview);
    fix_key(&mut h, egui::Modifiers::COMMAND);
    set_view(&mut h, iron_sheets_core::config::ViewMode::Source);
    for _ in 0..20 {
        h.step();
    }
    settle(&mut h);
    assert!(h.query_by_label_contains("Add to dictionary").is_none());
}

#[test]
fn the_spelling_popup_goes_away_when_the_text_changes_under_it() {
    let note = "the brwn fox brwn\n";
    let (_fx, mut h, p) = setup(note);
    until(&mut h, "the squiggle", |h| {
        word_menu(h, "brwn") != WordMenu::Fine
    });
    caret_at(&mut h, note.len() - 1);
    open_fix(&mut h);
    let st = &mut h.state_mut().app().state;
    assert!(
        st.docs
            .get_mut(&p)
            .expect("doc")
            .apply_edit(0..0, "the brwn ")
    );
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(
        text_of(&mut h, &p),
        "the brwn the brwn fox brwn\n",
        "the old range now covers another word: nothing is replaced"
    );
}
