use crate::common::*;
use crate::own_editor::{H, click_at, copied, frames, idle_3s, open, own_opts, st};
use egui::{Event, ImeEvent, Key, Modifiers, Role};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_app_core::docs::count_text;
use iron_sheets_app_core::editor::action::{self, EditAction, Motion};
use iron_sheets_app_core::editor::selection::Selections;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

const NOTE: &str = "- item\nplain text\nhello world\n";

fn path(fx: &Fx, name: &str) -> std::path::PathBuf {
    fx.notes().join(name)
}

fn text(h: &mut H, p: &std::path::Path) -> String {
    st(h).docs.get(p).expect("doc").text.clone()
}

fn sel2(h: &mut H) -> (usize, usize) {
    let s = *st(h).tabs.active_tab().expect("tab").sel.primary();
    (s.anchor, s.head)
}

fn select(h: &mut H, r: std::ops::Range<usize>) {
    st(h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .set_sel(Selections::single(r));
    frames(h, 2);
}

fn typed(h: &mut H, s: &str) {
    h.event(Event::Text(s.into()));
    h.step();
}

fn key(h: &mut H, k: Key, m: Modifiers) {
    h.event(Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: m,
    });
    h.step();
    h.event(Event::Key {
        key: k,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: m,
    });
    h.step();
}

fn ime(h: &mut H, e: ImeEvent) {
    h.event(Event::Ime(e));
    h.step();
}

fn preedit(h: &mut H, t: &str) {
    ime(
        h,
        ImeEvent::Preedit {
            text: t.into(),
            active_range_chars: Some(0..t.chars().count()),
        },
    );
}

fn invariants(h: &mut H, p: &std::path::Path) {
    let id = st(h).tabs.active_tab().expect("tab").id;
    let d = st(h).docs.get(p).expect("doc");
    let (t, counts) = (d.text.clone(), d.counts());
    assert_eq!(
        counts,
        count_text(&t),
        "word and char counts follow the edits"
    );
    let layout = st(h).ui.editor.layout_text(id).map(str::to_owned);
    if !t.is_empty() {
        assert_eq!(
            layout.as_deref(),
            Some(t.as_str()),
            "the layout is of the text in the document"
        );
    }
}

#[test]
fn own_editor_types_deletes_breaks_lines_and_pastes() {
    let fx = Fx::new();
    let p = path(&fx, "Edit.md");
    let mut h = open(&fx, "Edit.md", NOTE, true);
    let v0 = st(&mut h).docs.get(&p).expect("doc").version;
    assert!(!st(&mut h).docs.get(&p).expect("doc").is_dirty());

    click_at(&mut h, 6);
    typed(&mut h, "s");
    assert_eq!(text(&mut h, &p), NOTE.replacen("item", "items", 1));
    assert_eq!(sel2(&mut h), (7, 7));
    assert!(
        st(&mut h).docs.get(&p).expect("doc").is_dirty(),
        "an edit marks the note unsaved"
    );
    assert_eq!(st(&mut h).docs.get(&p).expect("doc").version, v0 + 1);
    invariants(&mut h, &p);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(text(&mut h, &p), "- items\n- \nplain text\nhello world\n");
    assert_eq!(sel2(&mut h), (10, 10));
    typed(&mut h, "two");
    assert_eq!(
        text(&mut h, &p),
        "- items\n- two\nplain text\nhello world\n"
    );
    key(&mut h, Key::Backspace, Modifiers::NONE);
    assert_eq!(
        (text(&mut h, &p), sel2(&mut h)),
        (
            "- items\n- tw\nplain text\nhello world\n".to_string(),
            (12, 12)
        )
    );
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert_eq!(
        (text(&mut h, &p), sel2(&mut h)),
        (
            "- items\n- twplain text\nhello world\n".to_string(),
            (12, 12)
        )
    );
    invariants(&mut h, &p);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(
        text(&mut h, &p),
        "- items\n- tw\n- plain text\nhello world\n"
    );
    let plain = text(&mut h, &p).find("plain").expect("plain");
    select(&mut h, plain..plain + 5);
    typed(&mut h, "é");
    assert_eq!(text(&mut h, &p), "- items\n- tw\n- é text\nhello world\n");
    assert_eq!(sel2(&mut h), (plain + 2, plain + 2));
    invariants(&mut h, &p);
    let hello = text(&mut h, &p).find("hello world").expect("hello") + 11;
    select(&mut h, hello..hello);
    key(&mut h, Key::Backspace, Modifiers::CTRL);
    assert_eq!(text(&mut h, &p), "- items\n- tw\n- é text\nhello \n");
    let end = text(&mut h, &p).len() - 1;
    select(&mut h, end..end);
    h.event(Event::Paste("a\r\nb\rc".into()));
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "- items\n- tw\n- é text\nhello a\nb\nc\n");
    invariants(&mut h, &p);
    let at = text(&mut h, &p).find("é text").expect("é");
    select(&mut h, at..at + "é text\n".len());
    h.event(Event::Cut);
    h.step();
    assert_eq!(copied(&h), "é text\n");
    assert_eq!(text(&mut h, &p), "- items\n- tw\n- hello a\nb\nc\n");
    invariants(&mut h, &p);
    shot(&mut h, "own_edit_typed");
}

#[test]
fn own_editor_undo_and_redo_go_through_the_history() {
    let fx = Fx::new();
    let p = path(&fx, "Undo.md");
    let mut h = open(&fx, "Undo.md", "abc\n", true);
    st(&mut h).config.autosave = false;
    click_at(&mut h, 3);
    for c in ["d", "e", "f"] {
        typed(&mut h, c);
    }
    assert_eq!(text(&mut h, &p), "abcdef\n");
    h.event(Event::Paste("PASTE".into()));
    settle(&mut h);
    assert_eq!(text(&mut h, &p), "abcdefPASTE\n");
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(
        (text(&mut h, &p), sel2(&mut h)),
        ("abcdef\n".to_string(), (6, 6)),
        "undo takes the paste, the caret goes back"
    );
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(
        (text(&mut h, &p), sel2(&mut h)),
        ("abc\n".to_string(), (3, 3)),
        "then the typing, all of it"
    );
    invariants(&mut h, &p);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(text(&mut h, &p), "abc\n", "nothing left to undo");
    assert!(
        !st(&mut h).docs.get(&p).expect("doc").is_dirty(),
        "back at the saved text is clean"
    );
    key(&mut h, Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(text(&mut h, &p), "abcdef\n");
    key(&mut h, Key::Y, Modifiers::COMMAND);
    assert_eq!(text(&mut h, &p), "abcdefPASTE\n");
    assert_eq!(sel2(&mut h), (11, 11));
    invariants(&mut h, &p);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    typed(&mut h, "x");
    key(&mut h, Key::Y, Modifiers::COMMAND);
    assert_eq!(text(&mut h, &p), "abcdefx\n");
}

#[test]
fn own_editor_ime_composes_outside_the_buffer_and_commits_as_one_step() {
    let fx = Fx::new();
    let p = path(&fx, "Ime.md");
    let mut h = open(&fx, "Ime.md", "alpha beta\n", true);
    click_at(&mut h, 5);
    let v0 = st(&mut h).docs.get(&p).expect("doc").version;
    let rect0 = h
        .output()
        .platform_output
        .ime
        .expect("the focused view tells the platform where the caret is")
        .cursor_rect;
    select(&mut h, 0..5);
    preedit(&mut h, "");
    ime(&mut h, ImeEvent::Commit(String::new()));
    assert_eq!(
        (text(&mut h, &p), sel2(&mut h)),
        ("alpha beta\n".to_string(), (0, 5))
    );
    assert!(
        st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .composition
            .is_none()
    );
    select(&mut h, 5..5);
    preedit(&mut h, "に");
    preedit(&mut h, "にほ");
    let c = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .composition
        .clone()
        .expect("composing");
    assert_eq!((c.at, c.text.as_str()), (5, "にほ"));
    assert_eq!(text(&mut h, &p), "alpha beta\n");
    assert_eq!(
        st(&mut h).docs.get(&p).expect("doc").version,
        v0,
        "the buffer is not touched while composing"
    );
    let rect1 = h
        .output()
        .platform_output
        .ime
        .expect("ime output while composing")
        .cursor_rect;
    assert!(
        rect1.min.x > rect0.min.x + 10.0,
        "the caret is behind the preedit: {rect0:?} -> {rect1:?}"
    );
    key(&mut h, Key::Backspace, Modifiers::NONE);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(text(&mut h, &p), "alpha beta\n");
    h.hover_at(egui::pos2(700.0, 500.0));
    h.step();
    shot(&mut h, "own_edit_ime_preedit");
    preedit(&mut h, "");
    assert!(
        st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .composition
            .is_none()
    );
    assert_eq!(text(&mut h, &p), "alpha beta\n");
    preedit(&mut h, "に");
    preedit(&mut h, "にほん");
    ime(&mut h, ImeEvent::Commit("日本".into()));
    assert_eq!(
        (text(&mut h, &p), sel2(&mut h)),
        ("alpha日本 beta\n".to_string(), (11, 11))
    );
    assert_eq!(
        st(&mut h).docs.get(&p).expect("doc").version,
        v0 + 1,
        "one change for the whole composition"
    );
    assert!(
        st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .composition
            .is_none()
    );
    invariants(&mut h, &p);
    shot(&mut h, "own_edit_ime_committed");
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(
        (text(&mut h, &p), sel2(&mut h)),
        ("alpha beta\n".to_string(), (5, 5))
    );
    select(&mut h, 6..10);
    ime(&mut h, ImeEvent::Commit("ベータ".into()));
    assert_eq!(text(&mut h, &p), "alpha ベータ\n");
    preedit(&mut h, "x");
    click_at(&mut h, 2);
    assert!(
        st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .composition
            .is_none(),
        "a caret jump ends the composition"
    );
}

#[test]
fn own_editor_ime_underlines_the_preedit() {
    let fx = Fx::new();
    let mut h = open(&fx, "Ime2.md", "plain line\nnext\n", true);
    click_at(&mut h, 5);
    let before = h.render().expect("render");
    h.hover_at(egui::pos2(700.0, 500.0));
    preedit(&mut h, "nihon");
    let during = h.render().expect("render");
    let diff = before
        .pixels()
        .zip(during.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert!(diff > 40, "the preedit shows ({diff} pixels differ)");
    let _ = shot(&mut h, "own_edit_ime_underline");
}

#[test]
fn own_editor_edits_map_the_selections_of_other_tabs_and_survive_commands() {
    let fx = Fx::new();
    let p = path(&fx, "Two.md");
    let mut h = open(&fx, "Two.md", NOTE, true);
    let id = st(&mut h).tabs.tabs.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    let mut t2 = iron_sheets_app_core::tabs::Tab::new(id, p.clone());
    t2.set_sel(Selections::single(10..15));
    st(&mut h).tabs.tabs.push(t2);
    click_at(&mut h, 0);
    typed(&mut h, "ab");
    assert_eq!(
        st(&mut h).tabs.tabs[1].sel.primary_range(),
        12..17,
        "mapped through the typing"
    );
    assert_eq!(st(&mut h).tabs.tabs[1].cursor, Some(12..17));
    st(&mut h).commands.push(Command::ApplyEdit {
        path: p.clone(),
        range: 0..2,
        insert: "XYZ".into(),
        select: None,
    });
    frames(&mut h, 3);
    assert_eq!(text(&mut h, &p), format!("XYZ{}", &text(&mut h, &p)[3..]));
    invariants(&mut h, &p);
    typed(&mut h, "!");
    assert!(text(&mut h, &p).starts_with("XYZ!") || text(&mut h, &p).contains('!'));
    invariants(&mut h, &p);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    invariants(&mut h, &p);
}

#[test]
fn own_editor_edit_sequences_agree_with_a_string_reference() {
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % n
        }
    }
    const START: &str = "# T\n\n- one\n- two é字\n\nlast line 😀 x\n";
    for seed in 1..=3u64 {
        let fx = Fx::new();
        let p = path(&fx, "Prop.md");
        let mut h = open(&fx, "Prop.md", START, true);
        click_at(&mut h, 0);
        let mut r = Lcg(seed * 7919);
        let mut model = START.to_string();
        let mut msel = Selections::caret(0);
        for step in 0..120 {
            let act = match r.next(12) {
                0..=3 => {
                    let t = ["a", "é", "字", "😀", " ", "xy", "."][r.next(7)];
                    typed(&mut h, t);
                    EditAction::Insert(t.into())
                }
                4 => {
                    key(&mut h, Key::Backspace, Modifiers::NONE);
                    EditAction::Delete {
                        motion: Motion::Char,
                        forward: false,
                    }
                }
                5 => {
                    key(&mut h, Key::Delete, Modifiers::NONE);
                    EditAction::Delete {
                        motion: Motion::Char,
                        forward: true,
                    }
                }
                6 => {
                    key(&mut h, Key::Backspace, Modifiers::CTRL);
                    EditAction::Delete {
                        motion: Motion::Word,
                        forward: false,
                    }
                }
                7 => {
                    key(&mut h, Key::Delete, Modifiers::CTRL);
                    EditAction::Delete {
                        motion: Motion::Word,
                        forward: true,
                    }
                }
                8 | 9 => {
                    key(&mut h, Key::Enter, Modifiers::NONE);
                    EditAction::Newline
                }
                10 => {
                    h.event(Event::Paste("p\r\nq".into()));
                    settle(&mut h);
                    EditAction::Paste("p\r\nq".into())
                }
                _ => {
                    let len = model.len();
                    let (a, b) = (r.next(len + 1), r.next(len + 1));
                    let (a, b) = (action_floor(&model, a), action_floor(&model, b));
                    msel = Selections::single(a.min(b)..a.max(b));
                    st(&mut h)
                        .tabs
                        .active_tab_mut()
                        .expect("tab")
                        .set_sel(msel.clone());
                    h.step();
                    h.event(Event::Cut);
                    h.step();
                    EditAction::Cut
                }
            };
            if let Some(tx) = action::plan(&model, &msel, &act, true) {
                for e in tx.edits.iter().rev() {
                    model.replace_range(e.range.clone(), &e.insert);
                }
                msel = tx.select.clone().unwrap_or(msel);
            }
            assert_eq!(text(&mut h, &p), model, "seed {seed} step {step}: {act:?}");
            assert_eq!(
                st(&mut h).tabs.active_tab().expect("tab").sel,
                msel,
                "seed {seed} step {step}: {act:?}"
            );
            if step % 10 == 0 {
                invariants(&mut h, &p);
            }
        }
        invariants(&mut h, &p);
        let end = model.clone();
        for _ in 0..400 {
            key(&mut h, Key::Z, Modifiers::COMMAND);
        }
        assert_eq!(text(&mut h, &p), START, "seed {seed}: undone");
        invariants(&mut h, &p);
        for _ in 0..400 {
            key(&mut h, Key::Y, Modifiers::COMMAND);
        }
        assert_eq!(text(&mut h, &p), end, "seed {seed}: redone");
        invariants(&mut h, &p);
    }
}

fn action_floor(t: &str, mut b: usize) -> usize {
    while !t.is_char_boundary(b) {
        b -= 1;
    }
    b
}

#[test]
fn own_editor_edits_nothing_in_a_read_only_note_and_pastes_stay_below_the_cap() {
    let fx = Fx::new();
    let p = path(&fx, "Ro.md");
    let mut h = open(&fx, "Ro.md", NOTE, true);
    click_at(&mut h, 3);
    st(&mut h).docs.get_mut(&p).expect("doc").read_only = true;
    typed(&mut h, "x");
    key(&mut h, Key::Backspace, Modifiers::NONE);
    preedit(&mut h, "に");
    assert_eq!(text(&mut h, &p), NOTE);
    assert!(
        st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .composition
            .is_none(),
        "no composition in a read-only note"
    );
    st(&mut h).docs.get_mut(&p).expect("doc").read_only = false;
    h.event(Event::Paste("x".repeat(action::MAX_PASTE + 1)));
    settle(&mut h);
    assert_eq!(text(&mut h, &p), NOTE);
    assert!(
        st(&mut h)
            .status
            .current()
            .is_some_and(|m| m.error && m.text.contains("Paste refused")),
        "an error in the status bar"
    );
}

#[test]
fn own_editor_idle_after_typing_equals_idle_before() {
    let fx = Fx::new();
    let mut o = own_opts(&fx);
    o.config.autosave = false;
    let mut h = harness_dt(o, 1.0 / 60.0);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    wait_background_idle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    let still = idle_3s(&mut h);
    typed(&mut h, "a");
    typed(&mut h, "b");
    for d in st(&mut h).docs.iter_mut() {
        d.indexed_version = d.version;
    }
    let first = h.output().platform_output.ime.map(|i| i.cursor_rect);
    let r = idle_3s(&mut h);
    let last = h.output().platform_output.ime.map(|i| i.cursor_rect);
    assert_eq!(
        first, last,
        "the caret rect handed to the platform does not change while idle"
    );
    assert!(
        last.is_some(),
        "and it is handed over every frame (an absent output turns the input method off)"
    );
    assert_eq!(r, still, "typing leaves no repaint behind");
    eprintln!("OWN idle after typing: {r:?} (before typing {still:?})");
}

#[test]
fn own_editor_composition_ends_with_the_focus_and_keys_follow_the_current_state() {
    let fx = Fx::new();
    let p = path(&fx, "Focus.md");
    let mut h = open(&fx, "Focus.md", "alpha beta\n", true);
    click_at(&mut h, 5);
    let composing = |h: &mut H| st(h).tabs.active_tab().expect("tab").composition.is_some();
    preedit(&mut h, "x");
    assert!(composing(&mut h));
    h.ctx
        .memory_mut(|m| m.request_focus(egui::Id::NULL.with("some other widget")));
    frames(&mut h, 2);
    assert!(
        !composing(&mut h),
        "a composition does not survive the loss of the focus"
    );
    click_at(&mut h, 5);
    key(&mut h, Key::Backspace, Modifiers::NONE);
    assert_eq!(
        text(&mut h, &p),
        "alph beta\n",
        "Backspace deletes: nothing swallows it"
    );
    preedit(&mut h, "y");
    assert!(composing(&mut h));
    h.event(Event::WindowFocused(false));
    frames(&mut h, 2);
    assert!(!composing(&mut h));
    h.event(Event::WindowFocused(true));
    frames(&mut h, 2);
    click_at(&mut h, 4);
    preedit(&mut h, "z");
    st(&mut h).commands.push(Command::OpenPath {
        path: path(&fx, "Ideas.md"),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    st(&mut h).commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    assert!(
        st(&mut h).tabs.tabs.iter().all(|t| t.composition.is_none()),
        "no composition stays behind a tab switch"
    );
    click_at(&mut h, 4);
    preedit(&mut h, "q");
    h.event(Event::Ime(ImeEvent::Preedit {
        text: String::new(),
        active_range_chars: None,
    }));
    h.event(Event::Key {
        key: Key::Backspace,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    assert_eq!(text(&mut h, &p), "alp beta\n");
    preedit(&mut h, "w");
    #[allow(deprecated)]
    ime(&mut h, ImeEvent::Disabled);
    assert!(!composing(&mut h));
}

#[test]
fn own_editor_typing_burst_on_a_big_note_patches_the_layout_text_in_place() {
    let fx = Fx::new();
    let big = "word another word, some **bold** text and `code`.\n".repeat(20_000);
    let p = path(&fx, "Burst.md");
    let mut h = open(&fx, "Burst.md", &big, true);
    click_at(&mut h, 3);
    for _ in 0..30 {
        typed(&mut h, "a");
    }
    assert_eq!(text(&mut h, &p).len(), big.len() + 30);
    let id = st(&mut h).tabs.active_tab().expect("tab").id;
    let (in_place, copied) = st(&mut h).ui.editor.hint_patches(id).expect("layout");
    assert_eq!(copied, 0, "no keystroke copied the whole text");
    assert!(
        in_place >= 25,
        "the burst patched the text in place ({in_place})"
    );
    invariants(&mut h, &p);
}
