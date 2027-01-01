use crate::common::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn text(h: &mut H) -> String {
    let p = st(h).active_path().expect("note");
    st(h).docs.get(&p).expect("doc").text.clone()
}

fn new_note(fx: &Fx, language: &str, text: &str, view: ViewMode) -> H {
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.language = language.into();
    iron_sheets_app_core::i18n::isolate_thread();
    let mut h = harness(o);
    settle(&mut h);
    st(&mut h).commands.push(Command::NewTab);
    settle(&mut h);
    let empty = iron_sheets_app_core::i18n::tr("Empty note (start typing)").to_string();
    h.get_by_label(&empty).click();
    settle(&mut h);
    h.event(Event::Paste(text.into()));
    settle(&mut h);
    let ti = st(&mut h).tabs.active.expect("tab");
    st(&mut h).tabs.tabs[ti].view = view;
    settle(&mut h);
    wait_background_idle(&mut h);
    h
}

fn hit(h: &mut H, has: &str) -> Rect {
    let hits = &st(h).ui.md_preview.hits;
    let found = hits.iter().find(|(_, l)| l.contains(has)).map(|(r, _)| *r);
    found.unwrap_or_else(|| panic!("{has} is not shown: {:?}", st(h).ui.md_preview.hits))
}

fn click(h: &mut H, pos: Pos2, modifiers: Modifiers) {
    h.event(Event::ModifiersChanged(modifiers));
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        });
        h.step();
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    settle(h);
}

const NOTE: &str = "Simple[^1], a complex footnote.[^longnote] and ^[an inline note].\n[[#test2]]\n\n## test2\n\n[^1]: Plain.\n\n[^longnote]: First paragraph of the footnote.\n\n    Second paragraph, still inside.\n\n[^never-used-anywhere]: Nobody points here.\n\n[^list]:\n\n    - a list\n\nUses[^list] and[^head].\n\n[^head]: # A heading\n";

#[test]
fn footnotes_show_their_number_beside_the_text() {
    let fx = Fx::new();
    let mut h = new_note(&fx, "en", NOTE, ViewMode::Preview);
    let _ = shot(&mut h, "footnotes_preview");
    for n in ["note-number:1.", "note-number:2.", "note-number:3."] {
        let r = hit(&mut h, n);
        assert!(r.width() < 26.0, "{n} fits before the text: {r:?}");
    }
    let unused = hit(&mut h, "note-number:n");
    assert!(unused.width() < 26.0, "a long name is cut: {unused:?}");
}

#[test]
fn a_click_goes_to_the_footnote_and_back() {
    let fx = Fx::new();
    let gap = "Filler paragraph.\n\n".repeat(80);
    let src = format!("Start[^long].\n\n{gap}[^long]: The end.\n\n{gap}");
    let mut h = new_note(&fx, "en", &src, ViewMode::Preview);
    let ti = st(&mut h).tabs.active.expect("tab");
    let r = hit(&mut h, "link:Footnote long");
    click(&mut h, r.center(), Modifiers::NONE);
    wait_quiet_frames(&mut h, 3);
    assert!(st(&mut h).tabs.tabs[ti].preview_scroll.offset > 500.0);
    let r = hit(&mut h, "note-number:1.");
    click(&mut h, r.center(), Modifiers::NONE);
    wait_quiet_frames(&mut h, 3);
    assert!(st(&mut h).tabs.tabs[ti].preview_scroll.offset < 20.0);
}

#[test]
fn links_inside_an_unsaved_note_stay_in_it() {
    let fx = Fx::new();
    let mut h = new_note(&fx, "de", NOTE, ViewMode::Source);
    let own = st(&mut h).active_path();
    let go = |h: &mut H, heading: &str| {
        st(h).commands.push(Command::OpenLink {
            note: String::new(),
            heading: Some(heading.into()),
            from: own.clone(),
            new_tab: false,
        });
        settle(h);
        assert_eq!(st(h).active_path(), own);
        assert!(st(h).dialogs.current.is_none(), "nothing to create");
    };
    go(&mut h, "test2");
    let src = text(&mut h);
    let at = |h: &mut H| st(h).tabs.active_tab().expect("tab").sel.primary().head;
    assert_eq!(at(&mut h), src.find("## test2").expect("heading"));
    go(&mut h, "gone");
    let said = st(&mut h)
        .status
        .current()
        .map(|m| m.text.clone())
        .unwrap_or_default();
    assert!(said.contains("Unbenannt-1"), "{said}");

    let ed = h.get_by_label("Notizeditor").rect();
    let x = ed.left() + 60.0;
    click(&mut h, egui::pos2(x, ed.top() + 32.0), Modifiers::COMMAND);
    assert_eq!(st(&mut h).active_path(), own);
    assert!(st(&mut h).dialogs.current.is_none(), "nothing to create");
    assert_eq!(at(&mut h), src.find("## test2").expect("heading"));

    st(&mut h).commands.push(Command::OpenLink {
        note: "Brand new".into(),
        heading: None,
        from: own.clone(),
        new_tab: false,
    });
    settle(&mut h);
    let _ = shot(&mut h, "footnotes_missing_note_de");
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(
        fx.notes().join("Brand new.md").is_file(),
        "in the workspace"
    );
}

#[test]
fn typing_in_a_new_note_offers_its_footnotes_and_headings() {
    let rest = "\n\n## test2\n\n[^longnote]: First paragraph.\n";
    for (typed, want) in [("a[^lo", "a[^longnote]"), ("[[#te", "[[#test2]]")] {
        let fx = Fx::new();
        let mut h = new_note(&fx, "en", rest, ViewMode::Split);
        let ti = st(&mut h).tabs.active.expect("tab");
        st(&mut h).tabs.tabs[ti].pending_cursor = Some(0..0);
        settle(&mut h);
        for c in typed.chars() {
            h.event(Event::Text(c.to_string()));
            h.step();
        }
        settle(&mut h);
        let _ = shot(&mut h, &format!("footnotes_popup_{}", want.len()));
        h.key_press(Key::Enter);
        settle(&mut h);
        assert_eq!(text(&mut h), format!("{want}{rest}"));
    }
}
