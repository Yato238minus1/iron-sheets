use crate::common::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::settings::Section;
use iron_sheets::state::AppState;
use iron_sheets_app_core::modules::{Module, SPELL};
use iron_sheets_app_core::spell::{SpellModule, WordList, WordMenu};
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn word_menu(h: &mut H, word: &str) -> WordMenu {
    let st = &*st(h);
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

fn spell(h: &mut H) -> &mut SpellModule {
    st(h)
        .modules
        .get_mut::<SpellModule>(SPELL)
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

fn flagged(h: &mut H, word: &str) -> bool {
    word_menu(h, word) != WordMenu::Fine
}

fn checked_again(h: &mut H, what: &str) {
    until(h, what, |h| {
        spell(h).cached() > 0 && spell(h).in_flight() == 0
    });
    settle(h);
}

fn setup(text: &str) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let dicts = fx.dir.path().join("dicts");
    std::fs::create_dir_all(&dicts).expect("dicts dir");
    std::fs::write(dicts.join("en_X.aff"), "SET UTF-8\n").expect("aff");
    std::fs::write(dicts.join("en_X.dic"), "3\nthe\nbrown\nfox\n").expect("dic");
    let path = fx.notes().join("Spelling.md");
    std::fs::write(&path, text).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_spell = true;
    o.config.spell_dirs = vec![dicts.to_string_lossy().into_owned()];
    let mut h = harness(o);
    h.set_size(egui::vec2(1100.0, 1300.0));
    st(&mut h).commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    (fx, h, path)
}

fn open_spell_settings(h: &mut H) {
    st(h).commands.push(Command::OpenSettings);
    settle(h);
    st(h).settings.section = Section::Extensions;
    st(h).settings.jump = Some("Spell check");
    settle(h);
}

#[cfg(feature = "spell-download")]
#[test]
fn a_downloaded_dictionary_is_used_and_a_failed_download_offers_retry() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let (fx, mut h, _) = setup("zebra the brown fox\n");
    until(&mut h, "zebra flagged", |h| flagged(h, "zebra"));
    let online = Arc::new(AtomicBool::new(false));
    let on = online.clone();
    spell(&mut h).set_fetch(Arc::new(move |url: &str| {
        if !on.load(Ordering::SeqCst) {
            return Err("offline".into());
        }
        Ok(if url.ends_with(".aff") {
            b"SET UTF-8\n".to_vec()
        } else {
            b"1\nzebra\n".to_vec()
        })
    }));
    open_spell_settings(&mut h);
    h.query_all_by_role(Role::ComboBox)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("Download dictionaries"))
        })
        .expect("language selector")
        .click();
    settle(&mut h);
    h.get_by_label("English (US) (en_US)").click();
    settle(&mut h);
    until(&mut h, "failed state", |h| {
        h.query_by_label_contains("Download of en_US failed")
            .is_some()
    });
    settle(&mut h);
    shot(&mut h, "spell_download_failed");
    assert!(h.query_by_label_contains("offline").is_some());
    online.store(true, Ordering::SeqCst);
    h.get_by_label("Retry").click();
    let dir = spell(&mut h).dict_dir().expect("dictionary folder");
    until(&mut h, "en_US loaded", |h| {
        spell(h)
            .langs()
            .is_some_and(|l| l.iter().any(|l| l.id == "en_US"))
    });
    assert!(dir.join("en_US.dic").is_file() && dir.join("en_US.aff").is_file());
    assert!(dir.starts_with(fx.dirs().config));
    checked_again(&mut h, "recheck with en_US");
    assert!(!flagged(&mut h, "zebra"));
    assert!(h.query_by_label("en_US (downloaded)").is_some());
    assert!(h.query_by_label_contains("Download of en_US").is_none());
    shot(&mut h, "spell_download_installed");
    h.get_by_label("Remove").click();
    until(&mut h, "en_US removed", |h| {
        spell(h)
            .langs()
            .is_some_and(|l| !l.iter().any(|l| l.id == "en_US"))
    });
    assert!(!dir.join("en_US.dic").exists());
}

#[test]
fn the_personal_word_list_is_shown_and_edited_in_settings() {
    let (fx, mut h, _) = setup("quikc the brown fox\n");
    until(&mut h, "quikc flagged", |h| flagged(h, "quikc"));
    open_spell_settings(&mut h);
    let list = fx.dirs().config.join("spell-words.txt");
    assert!(
        h.query_by_label(&list.display().to_string()).is_some(),
        "the file path is shown"
    );
    assert!(h.query_by_label("No words added yet.").is_some());
    shot(&mut h, "spell_words_empty");
    assert!(
        h.query_by_label_contains("With forms: the word, a slash and the endings")
            .is_some(),
        "the entry syntax for a word with its forms is explained"
    );
    let field = h
        .query_all_by_role(Role::TextInput)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("Personal word list"))
        })
        .expect("add field of the word list");
    field.scroll_to_me();
    settle(&mut h);
    let field = h
        .query_all_by_role(Role::TextInput)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("Personal word list"))
        })
        .expect("add field of the word list");
    field.click();
    settle(&mut h);
    h.event(egui::Event::Text("quikc/s,er".into()));
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    until(&mut h, "word saved", |_| {
        std::fs::read_to_string(&list).is_ok_and(|t| t.lines().any(|l| l == "quikc/s,er"))
    });
    checked_again(&mut h, "recheck with the word list");
    assert!(!flagged(&mut h, "quikc"));
    until(&mut h, "word listed", |h| {
        spell(h)
            .words(WordList::Everywhere)
            .is_some_and(|w| w == ["quikc/s,er"])
    });
    settle(&mut h);
    shot(&mut h, "spell_words_added");
    h.get_by_label("Remove quikc/s,er").click();
    settle(&mut h);
    until(&mut h, "word removed from file", |_| {
        std::fs::read_to_string(&list).is_ok_and(|t| !t.contains("quikc"))
    });
    until(&mut h, "quikc flagged again", |h| flagged(h, "quikc"));
    settle(&mut h);
    shot(&mut h, "spell_words_removed");
}

#[test]
fn a_word_typed_before_quitting_is_saved_while_a_dictionary_loads() {
    let (fx, mut h, _) = setup("the fox\n");
    checked_again(&mut h, "the first check");
    let slow = fx.dir.path().join("slow");
    std::fs::create_dir_all(&slow).expect("dir");
    std::fs::write(slow.join("big.aff"), "SET UTF-8\n").expect("aff");
    let words: String = (0..200_000).map(|i| format!("word{i}\n")).collect();
    std::fs::write(slow.join("big.dic"), format!("200000\n{words}")).expect("dic");
    let s = st(&mut h);
    s.config
        .spell_dirs
        .push(slow.to_string_lossy().into_owned());
    iron_sheets_app_core::settings_model::apply(s, true);
    s.settings
        .lines_text
        .insert("    Personal word list", "quikc".into());
    h.state_mut().app().on_quit();
    let list = fx.dirs().config.join("spell-words.txt");
    assert_eq!(std::fs::read_to_string(list).expect("list"), "quikc\n");
}

#[test]
fn a_dictionary_folder_without_a_dictionary_says_so_next_to_it() {
    let (fx, mut h, _) = setup("the fox\n");
    let empty = fx.dir.path().join("empty-dicts");
    std::fs::create_dir_all(&empty).expect("dir");
    let mut dirs = st(&mut h).config.spell_dirs.clone();
    dirs.push(empty.to_string_lossy().into_owned());
    st(&mut h).config.spell_dirs = dirs;
    iron_sheets_app_core::settings_model::apply(st(&mut h), true);
    open_spell_settings(&mut h);
    until(&mut h, "the folder hint", |h| {
        h.query_all_by_label("no dictionary used from this folder")
            .count()
            == 1
    });
    shot(&mut h, "spell-folder-without-dictionary");
}
