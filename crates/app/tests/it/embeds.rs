use super::own_editor::{H, caret, open, st};
use crate::common::*;
use egui::{Event, Key, Modifiers, Pos2};
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TARGET: &str = "# Target\n\nfirst line\nsecond line\n";

fn text_of(h: &mut H, p: &Path) -> String {
    st(h)
        .docs
        .get(p)
        .map(|d| d.text.clone())
        .unwrap_or_default()
}

fn view_of(h: &mut H, name: &str) -> Option<(u64, Option<std::ops::Range<usize>>)> {
    st(h)
        .ui
        .editor
        .embed_views()
        .into_iter()
        .find(|v| v.1.ends_with(name))
        .map(|v| (v.0, v.2))
}

fn in_box(h: &mut H, id: u64, b: usize) -> Pos2 {
    st(h)
        .ui
        .editor
        .caret_rect(id, b)
        .expect("the box laid its note out")
        .center()
}

fn click(h: &mut H, at: Pos2) {
    super::own_editor::click(h, at);
    settle(h);
}

fn typed(h: &mut H, t: &str) {
    h.event(Event::Text(t.into()));
    settle(h);
}

fn live(h: &mut H, at: usize) {
    st(h).commands.push(Command::SetViewMode(ViewMode::Live));
    if let Some(t) = st(h).tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at);
    }
    settle(h);
}

fn until(h: &mut H, mut cond: impl FnMut(&mut H) -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(30) {
        if cond(h) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    cond(h)
}

#[test]
fn a_live_embed_box_edits_the_embedded_note_and_hands_the_caret_back() {
    let fx = Fx::new();
    let target = fx.notes().join("Target.md");
    std::fs::write(&target, TARGET).expect("write");
    let host_text = "top\n\n![[Target]]\n\nafter\n";
    let mut h = open(&fx, "Host.md", host_text, true);
    let host = fx.notes().join("Host.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: target.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    let end = TARGET.find("second line").unwrap_or(0) + "second line".len();
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(end..end);
    }
    settle(&mut h);
    st(&mut h).commands.push(Command::OpenPath {
        path: host.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    live(&mut h, 0);
    assert!(
        until(&mut h, |h| view_of(h, "Target.md").is_some()),
        "the box shows a view of the note"
    );
    settle(&mut h);
    wait_background_idle(&mut h);
    shot(&mut h, "embed_live");
    let (id, _) = view_of(&mut h, "Target.md").expect("view");
    let first = TARGET.find("first").unwrap_or(0);
    let at = in_box(&mut h, id, first + 2);
    click(&mut h, at);
    assert_eq!(
        st(&mut h).ui.editor.focused_embed(),
        Some(target.as_path()),
        "the box has the keyboard"
    );
    typed(&mut h, "XY");
    assert_eq!(text_of(&mut h, &target), TARGET.replace("first", "fiXYrst"));
    assert_eq!(text_of(&mut h, &host), host_text, "the host is untouched");
    assert!(st(&mut h).docs.get(&host).is_some_and(|d| !d.is_dirty()));
    assert_eq!(
        st(&mut h).ui.editor.layout_text(id),
        Some(TARGET.replace("first", "fiXYrst").as_str()),
        "the box shows the edit"
    );
    shot(&mut h, "embed_live_editing");
    assert!(
        until(&mut h, |_| std::fs::read_to_string(&target).ok()
            == Some(TARGET.replace("first", "fiXYrst"))),
        "saved to disk"
    );
    let other = st(&mut h)
        .tabs
        .tabs
        .iter()
        .position(|t| t.path == target)
        .expect("target tab");
    st(&mut h).commands.push(Command::ActivateTab(other));
    settle(&mut h);
    assert_eq!(
        st(&mut h).tabs.tabs[other].cursor,
        Some(end + 2..end + 2),
        "mapped, not clamped"
    );
    st(&mut h).commands.push(Command::OpenPath {
        path: host.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let at = in_box(&mut h, id, first);
    click(&mut h, at);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(text_of(&mut h, &target), TARGET);
    assert_eq!(text_of(&mut h, &host), host_text);
    h.key_press(Key::Escape);
    settle(&mut h);
    let block = host_text.find("![[").unwrap_or(0);
    assert_eq!(st(&mut h).ui.editor.focused_embed(), None);
    assert_eq!(
        st(&mut h).tabs.active_tab().and_then(|t| t.cursor.clone()),
        Some(block..block)
    );
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(block - 1..block - 1);
    }
    settle(&mut h);
    h.key_press(Key::ArrowDown);
    settle(&mut h);
    assert_eq!(
        st(&mut h).ui.editor.focused_embed(),
        Some(target.as_path()),
        "Down went into the box"
    );
    assert_eq!(view_of(&mut h, "Target.md").and_then(|v| v.1), Some(0..0));
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    assert_eq!(
        st(&mut h).ui.editor.focused_embed(),
        None,
        "Up at the first line left the box"
    );
    assert_eq!(
        st(&mut h).tabs.active_tab().and_then(|t| t.cursor.clone()),
        Some(block - 1..block - 1)
    );
}

#[test]
fn nested_embeds_are_editable_down_to_the_depth_setting_and_stop_at_a_cycle() {
    let fx = Fx::new();
    let n = |s: &str| fx.notes().join(format!("{s}.md"));
    std::fs::write(n("B"), "b text\n\n![[C]]\n").expect("write");
    std::fs::write(n("C"), "c text\n\n![[A]]\n").expect("write");
    let mut h = open(&fx, "A.md", "a text\n\n![[B]]\n", true);
    live(&mut h, 0);
    assert!(
        until(&mut h, |h| view_of(h, "C.md").is_some()),
        "B's box holds a box of C"
    );
    settle(&mut h);
    wait_background_idle(&mut h);
    shot(&mut h, "embed_nested");
    assert_eq!(
        st(&mut h).ui.editor.embed_views().len(),
        2,
        "C embeds A, which is above it: a line, no view"
    );
    let (c, _) = view_of(&mut h, "C.md").expect("C");
    let at = in_box(&mut h, c, 1);
    click(&mut h, at);
    typed(&mut h, "Z");
    assert_eq!(text_of(&mut h, &n("C")), "cZ text\n\n![[A]]\n");
    st(&mut h).config.embed_edit_depth = 1;
    let at = in_box(&mut h, c, 1);
    click(&mut h, at);
    typed(&mut h, "Q");
    assert_eq!(
        text_of(&mut h, &n("C")),
        "cZ text\n\n![[A]]\n",
        "read-only at depth 2"
    );
    let (b, _) = view_of(&mut h, "B.md").expect("B");
    let at = in_box(&mut h, b, 1);
    click(&mut h, at);
    typed(&mut h, "Q");
    assert_eq!(text_of(&mut h, &n("B")), "bQ text\n\n![[C]]\n");
}

#[test]
fn boxes_stop_at_the_depth_limit() {
    let fx = Fx::new();
    for i in 1..=6 {
        std::fs::write(
            fx.notes().join(format!("N{i}.md")),
            format!("n{i}\n\n![[N{}]]\n", i + 1),
        )
        .expect("write");
    }
    let mut h = open(&fx, "N0.md", "n0\n\n![[N1]]\n", true);
    live(&mut h, 0);
    assert!(until(&mut h, |h| view_of(h, "N4.md").is_some()));
    settle(&mut h);
    assert_eq!(
        st(&mut h).ui.editor.embed_views().len(),
        4,
        "four levels of boxes, the fifth is a line"
    );
}

#[test]
fn a_heading_embed_edits_its_section_only() {
    let fx = Fx::new();
    let target = fx.notes().join("Parts.md");
    let text = "# One\none body\n# Two\ntwo body\n# Three\nthree body\n";
    std::fs::write(&target, text).expect("write");
    let mut h = open(&fx, "Host.md", "top\n\n![[Parts#Two]]\n", true);
    live(&mut h, 0);
    assert!(until(&mut h, |h| view_of(h, "Parts.md")
        .and_then(|v| v.1)
        .is_some()));
    settle(&mut h);
    shot(&mut h, "embed_heading");
    let (id, sel) = view_of(&mut h, "Parts.md").expect("view");
    let two = text.find("# Two").unwrap_or(0);
    assert_eq!(sel, Some(two..two), "the pane starts at the heading");
    let end = text.find("two body").unwrap_or(0) + "two body".len();
    let at = in_box(&mut h, id, end);
    click(&mut h, at);
    typed(&mut h, "!");
    h.key_press(Key::Delete);
    settle(&mut h);
    assert_eq!(
        text_of(&mut h, &target),
        text.replace("two body", "two body!")
    );
}

#[test]
fn ctrl_d_in_a_heading_embed_stays_in_its_section_and_esc_collapses_before_leaving() {
    let fx = Fx::new();
    let target = fx.notes().join("Parts.md");
    let text = "# A\nfoo\n# B\nfoo foo\n# C\nfoo\n";
    std::fs::write(&target, text).expect("write");
    let mut h = open(&fx, "Host.md", "top\n\n![[Parts#B]]\n", true);
    live(&mut h, 0);
    assert!(until(&mut h, |h| view_of(h, "Parts.md")
        .and_then(|v| v.1)
        .is_some()));
    settle(&mut h);
    let (id, _) = view_of(&mut h, "Parts.md").expect("view");
    let at = in_box(&mut h, id, 17);
    click(&mut h, at);
    h.key_press_modifiers(Modifiers::COMMAND, Key::D);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::D);
    settle(&mut h);
    typed(&mut h, "X");
    assert_eq!(text_of(&mut h, &target), "# A\nfoo\n# B\nX X\n# C\nfoo\n");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert_eq!(
        st(&mut h).ui.editor.focused_embed(),
        Some(target.as_path()),
        "still in the box"
    );
    typed(&mut h, "Y");
    assert_eq!(
        text_of(&mut h, &target),
        "# A\nfoo\n# B\nXY X\n# C\nfoo\n",
        "one caret left, the primary"
    );
    h.key_press(Key::Escape);
    settle(&mut h);
    assert_eq!(st(&mut h).ui.editor.focused_embed(), None);
}

#[test]
fn source_view_shows_a_box_below_the_embed_line_unless_switched_off() {
    let fx = Fx::new();
    let target = fx.notes().join("Target.md");
    std::fs::write(&target, TARGET).expect("write");
    let host_text = "top\n![[Target]]\nafter\n";
    let mut h = open(&fx, "Host.md", host_text, true);
    assert!(until(&mut h, |h| view_of(h, "Target.md").is_some()));
    settle(&mut h);
    wait_background_idle(&mut h);
    shot(&mut h, "embed_source");
    let (line, after) = (
        host_text.find("![[").unwrap_or(0),
        host_text.find("after").unwrap_or(0),
    );
    let row = caret(&mut h, after).height();
    let tall = caret(&mut h, after).top() - caret(&mut h, line).top();
    assert!(
        tall > 4.0 * row,
        "the box below the line: {tall} vs a row of {row}"
    );
    assert!(
        caret(&mut h, line + 4).left() > caret(&mut h, line).left() + 1.0,
        "the line's source shows"
    );
    let (id, _) = view_of(&mut h, "Target.md").expect("view");
    let at = in_box(&mut h, id, TARGET.find("second").unwrap_or(0));
    click(&mut h, at);
    typed(&mut h, "2nd ");
    assert_eq!(
        text_of(&mut h, &target),
        TARGET.replace("second", "2nd second")
    );
    assert_eq!(text_of(&mut h, &fx.notes().join("Host.md")), host_text);
    st(&mut h).config.embed_in_source = false;
    settle(&mut h);
    let tall = caret(&mut h, after).top() - caret(&mut h, line).top();
    assert!(tall < 1.5 * row, "no box: {tall}");
}

#[test]
fn missing_notes_cycles_and_loading_have_their_own_states() {
    let fx = Fx::new();
    let mut h = open(&fx, "Self.md", "top\n\n![[Nowhere]]\n\n![[Self]]\n", true);
    live(&mut h, 0);
    assert!(
        st(&mut h).ui.editor.embed_views().is_empty(),
        "no view for a missing note or the note itself"
    );
    shot(&mut h, "embed_states");
    let later = fx.notes().join("Later.md");
    std::fs::write(&later, TARGET).expect("write");
    st(&mut h).indexer.update_from_text(&later, TARGET);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).docs.prefetch.set_open_paused(true);
    let p: PathBuf = fx.notes().join("Self.md");
    if let Some(d) = st(&mut h).docs.get_mut(&p) {
        d.apply_edit(0..0, "![[Later]]\n");
    }
    settle(&mut h);
    shot(&mut h, "embed_loading");
    assert!(view_of(&mut h, "Later.md").is_none());
    st(&mut h).docs.prefetch.set_open_paused(false);
    assert!(
        until(&mut h, |h| view_of(h, "Later.md").is_some()),
        "shown once read"
    );
}

fn ctrl_click(h: &mut H, at: Pos2) {
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::COMMAND,
        });
        h.step();
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    settle(h);
}

#[test]
fn save_after_leaving_a_box_saves_the_active_note_and_source_links_stay_out_of_the_box() {
    let fx = Fx::new();
    let target = fx.notes().join("Target.md");
    std::fs::write(&target, TARGET).expect("write");
    let host_text = "top\n![[Target]]\nafter\n";
    let mut h = open(&fx, "Host.md", host_text, true);
    let host = fx.notes().join("Host.md");
    st(&mut h).config.autosave = false;
    assert!(until(&mut h, |h| view_of(h, "Target.md").is_some()));
    settle(&mut h);
    let (id, _) = view_of(&mut h, "Target.md").expect("view");
    let line = host_text.find("![[").unwrap_or(0);
    let below_link = Pos2::new(
        caret(&mut h, line + 5).center().x,
        in_box(&mut h, id, TARGET.find("first").unwrap_or(0)).y,
    );
    ctrl_click(&mut h, below_link);
    assert!(
        st(&mut h).tabs.active_tab().is_some_and(|t| t.path == host),
        "the host still shows Host.md"
    );
    assert_eq!(st(&mut h).tabs.tabs.len(), 1, "no tab opened for the link");
    if let Some(d) = st(&mut h).docs.get_mut(&host) {
        d.apply_edit(0..0, "H");
    }
    let at = in_box(&mut h, id, 2);
    click(&mut h, at);
    typed(&mut h, "T");
    assert_eq!(st(&mut h).ui.editor.focused_embed(), Some(target.as_path()));
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    assert!(
        until(&mut h, |_| std::fs::read_to_string(&host)
            .is_ok_and(|t| t.starts_with("Htop"))),
        "Ctrl+S saved the host"
    );
    assert!(
        st(&mut h)
            .docs
            .get(&target)
            .is_some_and(iron_sheets::docs::Doc::is_dirty),
        "the embedded note was not saved"
    );
}

#[test]
fn undo_in_a_heading_box_stays_in_its_section() {
    let fx = Fx::new();
    let target = fx.notes().join("Parts.md");
    let text = "# One\none body\n# Two\ntwo body\n";
    std::fs::write(&target, text).expect("write");
    let mut h = open(&fx, "Host.md", "top\n\n![[Parts#Two]]\n", true);
    live(&mut h, 0);
    assert!(until(&mut h, |h| view_of(h, "Parts.md")
        .and_then(|v| v.1)
        .is_some()));
    settle(&mut h);
    if let Some(d) = st(&mut h).docs.get_mut(&target) {
        d.apply_edit(0..0, "X");
    }
    let (id, _) = view_of(&mut h, "Parts.md").expect("view");
    let end = text.len();
    let at = in_box(&mut h, id, end);
    click(&mut h, at);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(text_of(&mut h, &target), format!("X{text}"));
}

#[test]
fn a_preview_embed_of_a_closed_note_appears_after_its_worker_parse() {
    let fx = Fx::new();
    let closed = fx.notes().join("Closed.md");
    std::fs::write(
        &closed,
        "# Closed\n\n[inner](https://inner.test)\n\nbody text\n",
    )
    .expect("write");
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "top\n\n![[Closed]]\n\nafter\n").expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    st(&mut h).commands.push(Command::OpenPath {
        path: host,
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    assert!(until(&mut h, |h| st(h)
        .ui
        .md_preview
        .hits
        .iter()
        .any(|(_, l)| l == "link:https://inner.test")));
    assert!(
        st(&mut h).docs.get(&closed).is_none(),
        "the embedded note stays closed"
    );
    let embed = st(&mut h)
        .ui
        .md_preview
        .block_rects
        .iter()
        .find(|(i, _)| *i == 1)
        .map(|(_, r)| *r)
        .expect("embed block painted");
    assert!(
        embed.height() > 60.0,
        "the whole box, not the link row: {embed:?}"
    );
    shot(&mut h, "preview_embed_worker");
}

#[test]
fn an_unreadable_embed_recovers_when_its_file_changes() {
    let fx = Fx::new();
    let bad = fx.notes().join("Bad.md");
    std::fs::write(&bad, b"\0 binary bytes").expect("write");
    let mut h = open(&fx, "Host.md", "top\n\n![[Bad]]\n\nend\n", true);
    live(&mut h, 0);
    assert!(
        until(&mut h, |h| view_of(h, "Bad.md").is_some()),
        "the box tried to read the note"
    );
    assert!(st(&mut h).docs.get(&bad).is_none(), "the read failed");
    shot(&mut h, "embed_unreadable");
    std::fs::write(&bad, TARGET).expect("write");
    assert!(
        until(&mut h, |h| st(h).docs.get(&bad).is_some()),
        "the watcher's change report reads the note again without Retry"
    );
    settle(&mut h);
    shot(&mut h, "embed_recovers");
}

#[test]
fn the_caret_on_an_embed_line_is_one_text_row_tall() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Target.md"), TARGET).expect("write");
    let host_text = "top\n\n![[Target]]\n\nafter\n";
    let at = host_text.find("Target").unwrap_or(0);
    let mut h = open(&fx, "Host.md", host_text, true);
    for mode in [ViewMode::Source, ViewMode::Live] {
        st(&mut h).commands.push(Command::SetViewMode(mode));
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(at..at);
        }
        settle(&mut h);
        assert!(
            until(&mut h, |h| view_of(h, "Target.md").is_some()),
            "{mode:?}: box shown"
        );
        settle(&mut h);
        let id = st(&mut h).tabs.active_tab().map(|t| t.id).expect("tab");
        let rect = |h: &mut H, b| st(h).ui.editor.caret_rect(id, b).expect("caret");
        let (plain, embed) = (rect(&mut h, 1), rect(&mut h, at));
        shot(&mut h, &format!("embed_caret_{mode:?}"));
        assert!(
            embed.height() <= plain.height() + 1.0,
            "{mode:?}: embed caret {embed:?} vs plain {plain:?}"
        );
    }
}

#[cfg(feature = "pdf-view")]
#[test]
fn an_embed_with_text_on_the_next_line_is_still_a_box_in_preview() {
    let fx = Fx::new();
    std::fs::write(
        fx.notes().join("x.typ"),
        "#set page(width: 10cm, height: 4cm, fill: rgb(\"#ffe0b0\"))\n= Typst page\n",
    )
    .expect("typ");
    std::fs::write(fx.notes().join("Note.md"), TARGET).expect("note");
    for (name, text) in [
        ("Typ.md", "![[x.typ]]\ntest\n"),
        ("Md.md", "![[Note]]\ntext\n"),
    ] {
        let p = fx.notes().join(name);
        std::fs::write(&p, text).expect("write");
        let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
        st(&mut h).commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st(&mut h)
            .commands
            .push(Command::SetViewMode(ViewMode::Preview));
        settle(&mut h);
        let typ = fx.notes().join("x.typ");
        assert!(
            until(&mut h, |h| name != "Typ.md"
                || st(h).ui.pdf_preview.typ_page_textures(&typ) > 0),
            "{name}: the page box renders"
        );
        wait_background_idle(&mut h);
        settle(&mut h);
        shot(&mut h, &format!("embed-then-text-{name}"));
        let pv = &st(&mut h).ui.md_preview;
        let rect = |i: usize| pv.block_rects.iter().find(|(k, _)| *k == i).map(|x| x.1);
        let (Some(embed), Some(below)) = (rect(0), rect(1)) else {
            panic!("{name}: two blocks painted: {:?}", pv.block_rects);
        };
        assert!(embed.height() > 40.0, "{name}: box {embed:?}");
        assert!(
            below.min.y >= embed.max.y - 0.5,
            "{name}: {embed:?} {below:?}"
        );
    }
}

fn mod_click(h: &mut H, at: Pos2, button: egui::PointerButton, mods: Modifiers) {
    h.event(Event::ModifiersChanged(mods));
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: mods,
        });
        h.step();
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    settle(h);
}

#[cfg(feature = "pdf-view")]
fn page_tip(h: &mut H, at: Pos2) -> bool {
    h.event(Event::PointerMoved(at));
    for _ in 0..8 {
        h.step();
    }
    egui_kittest::kittest::Queryable::query_all_by_label_contains(&*h, "Ctrl+click to open")
        .next()
        .is_some()
}

#[cfg(feature = "pdf-view")]
fn active_ends(h: &mut H, name: &str) -> bool {
    st(h).tabs.active_path().is_some_and(|p| p.ends_with(name))
}

#[cfg(feature = "pdf-view")]
#[test]
fn a_plain_click_on_an_embedded_page_does_not_open_it_ctrl_click_does() {
    let fx = Fx::new();
    let typ = fx.notes().join("Doc.typ");
    std::fs::write(
        &typ,
        "#set page(width: 10cm, height: 6cm, fill: rgb(\"#ffe0b0\"))\n= One\n#pagebreak()\n= Two\n",
    )
    .expect("typ");
    let text = "# Host\n\n![[Doc.typ#page=2]]\n\nafter\n";
    let at = text.find("![[").expect("embed");
    let mut h = open(&fx, "Host.md", text, true);
    let host = fx.notes().join("Host.md");
    let primary = egui::PointerButton::Primary;
    for mode in [ViewMode::Preview, ViewMode::Source, ViewMode::Live] {
        st(&mut h).commands.push(Command::OpenPath {
            path: host.clone(),
            new_tab: false,
            line: None,
        });
        st(&mut h).commands.push(Command::SetViewMode(mode));
        settle(&mut h);
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(0..0);
        }
        settle(&mut h);
        assert!(
            until(&mut h, |h| st(h).ui.pdf_preview.typ_page_textures(&typ) > 0),
            "{mode:?}: page renders"
        );
        settle(&mut h);
        let page = match mode {
            ViewMode::Preview => st(&mut h)
                .ui
                .md_preview
                .hits
                .iter()
                .find(|(_, k)| k == "pdf-embed")
                .map(|(r, _)| r.center())
                .expect("pdf-embed hit"),
            ViewMode::Source => {
                let line = caret(&mut h, at);
                egui::pos2(
                    line.left() + 80.0,
                    line.bottom() + 2.0 * line.height() + 40.0,
                )
            }
            _ => {
                let line = caret(&mut h, at);
                egui::pos2(line.left() + 80.0, line.top() + 120.0)
            }
        };
        let tip = page_tip(&mut h, page);
        shot(&mut h, &format!("embed-page-tip-{mode:?}"));
        assert!(tip, "{mode:?}: tooltip at {page:?}");
        mod_click(&mut h, page, primary, Modifiers::NONE);
        for _ in 0..10 {
            h.step();
        }
        assert!(
            active_ends(&mut h, "Host.md"),
            "{mode:?}: a plain click stays"
        );
        shot(&mut h, &format!("embed-page-plain-click-{mode:?}"));
        if mode != ViewMode::Preview {
            assert_eq!(
                super::own_editor::sel(&mut h).0,
                at..at,
                "caret on the embed line"
            );
            if let Some(t) = st(&mut h).tabs.active_tab_mut() {
                t.pending_cursor = Some(0..0);
            }
            settle(&mut h);
        }
        let tabs = st(&mut h).tabs.tabs.len();
        if mode == ViewMode::Preview {
            mod_click(&mut h, page, egui::PointerButton::Middle, Modifiers::NONE);
            assert!(
                until(&mut h, |h| active_ends(h, "Doc.typ")),
                "middle click opens"
            );
            assert_eq!(st(&mut h).tabs.tabs.len(), tabs + 1, "in a new tab");
            continue;
        }
        mod_click(&mut h, page, primary, Modifiers::COMMAND);
        assert!(
            until(&mut h, |h| active_ends(h, "Doc.typ")),
            "{mode:?}: Ctrl+click opens"
        );
        assert_eq!(st(&mut h).tabs.tabs.len(), tabs, "{mode:?}: in this tab");
    }
    let img = fx.notes().join("Img.md");
    std::fs::write(&img, "# Img\n\n![](Doc.typ#page=2)\n\nafter\n").expect("write");
    st(&mut h).commands.push(Command::OpenPath {
        path: img,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    settle(&mut h);
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    settle(&mut h);
    let page = {
        let line = caret(&mut h, 7);
        egui::pos2(line.left() + 80.0, line.top() + 120.0)
    };
    let tip = page_tip(&mut h, page);
    shot(&mut h, "embed-page-tip-live-image");
    assert!(tip, "live image page: tooltip at {page:?}");
    mod_click(&mut h, page, primary, Modifiers::NONE);
    assert!(
        active_ends(&mut h, "Img.md"),
        "live image page: a plain click stays"
    );
    assert_eq!(
        super::own_editor::sel(&mut h).0,
        7..7,
        "caret on the embed line, as for the wiki form"
    );
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    settle(&mut h);
    let tabs = st(&mut h).tabs.tabs.len();
    mod_click(&mut h, page, primary, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(
        until(&mut h, |h| active_ends(h, "Doc.typ")),
        "live image page: Ctrl+Shift+click opens"
    );
    assert_eq!(st(&mut h).tabs.tabs.len(), tabs + 1, "in one new tab");
}

fn span(h: &mut H, mode: ViewMode, after: usize) -> Option<(f32, f32)> {
    if mode == ViewMode::Preview {
        let pv = &st(h).ui.md_preview;
        let rect = |i: usize| {
            pv.block_rects
                .iter()
                .find(|(k, _)| *k == i)
                .map(|(_, r)| *r)
        };
        return Some((rect(0)?.top(), rect(1)?.height()));
    }
    let id = super::own_editor::tab_id(h);
    let e = &st(h).ui.editor;
    let (first, below) = (e.caret_rect(id, 0)?, e.caret_rect(id, after)?);
    Some((first.top(), below.top() - first.top()))
}

fn fold_rect(h: &H, label: &str) -> Option<egui::Rect> {
    egui_kittest::kittest::Queryable::query_by_label(h, label).map(|n| n.rect())
}

fn show_host(h: &mut H, host: &Path, mode: ViewMode) {
    st(h).commands.push(Command::OpenPath {
        path: host.to_path_buf(),
        new_tab: false,
        line: None,
    });
    st(h).commands.push(Command::SetViewMode(mode));
    settle(h);
    if let Some(t) = st(h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    settle(h);
}

#[cfg(feature = "pdf-view")]
const TYP: &str =
    "#set page(width: 10cm, height: 6cm, fill: rgb(\"#ffe0b0\"))\n= One\n#pagebreak()\n= Two\n";

#[cfg(feature = "pdf-view")]
#[test]
fn every_embed_folds_to_its_title_row_and_back_in_each_view() {
    use iron_sheets_core::config::TypstEmbed;
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Target.md"), TARGET).expect("write");
    std::fs::write(fx.notes().join("Doc.typ"), TYP).expect("typ");
    std::fs::write(
        fx.notes().join("Paper.pdf"),
        super::pdf::test_pdf_bytes(&[("Paper page", (0.3, 0.5, 0.9))], [300.0, 200.0]),
    )
    .expect("pdf");
    let mut h = open(&fx, "Start.md", "start\n", true);
    let cases = [
        ("Target", "Target.md", TypstEmbed::Pages, "note"),
        ("Doc.typ#page=2", "Doc.typ", TypstEmbed::Pages, "typst-page"),
        ("Paper.pdf", "Paper.pdf", TypstEmbed::Pages, "pdf"),
        ("Doc.typ", "Doc.typ", TypstEmbed::Source, "typst-source"),
    ];
    let (typ_path, pdf_path) = (fx.notes().join("Doc.typ"), fx.notes().join("Paper.pdf"));
    for (link, file, typ, kind) in cases {
        st(&mut h).config.typst_embed = typ;
        let loaded = |h: &mut H| match kind {
            "typst-page" => st(h).ui.pdf_preview.typ_page_textures(&typ_path) > 0,
            "pdf" => st(h).ui.pdf_preview.cached_page_textures(&pdf_path) > 0,
            _ => true,
        };
        let host = fx.notes().join(format!("Host-{kind}.md"));
        let text = format!("top\n\n![[{link}]]\n\nafter\n");
        std::fs::write(&host, &text).expect("host");
        let after = text.find("after").unwrap_or(0);
        let (collapse, expand) = (format!("Collapse {file}"), format!("Expand {file}"));
        for mode in [ViewMode::Preview, ViewMode::Source, ViewMode::Live] {
            show_host(&mut h, &host, mode);
            let ready = until(&mut h, |h| {
                loaded(h)
                    && span(h, mode, after).is_some_and(|s| s.1 > 100.0)
                    && fold_rect(h, &collapse).is_some()
            });
            settle(&mut h);
            let open = span(&mut h, mode, after);
            assert!(
                ready,
                "{kind} {mode:?}: expanded with a fold control: {open:?}"
            );
            let Some((top, open)) = open else { continue };
            shot(&mut h, &format!("embed-fold-{kind}-{mode:?}-open"));
            let r = fold_rect(&h, &collapse).expect("collapse control");
            mod_click(
                &mut h,
                r.center(),
                egui::PointerButton::Primary,
                Modifiers::NONE,
            );
            let shut = until(&mut h, |h| fold_rect(h, &expand).is_some());
            settle(&mut h);
            shot(&mut h, &format!("embed-fold-{kind}-{mode:?}-closed"));
            let (top2, closed) = span(&mut h, mode, after).expect("laid out");
            assert!(shut, "{kind} {mode:?}: the control turns into Expand");
            assert!(
                closed + 50.0 < open,
                "{kind} {mode:?}: collapsed to the title row: {closed} vs {open}"
            );
            assert!(
                (top - top2).abs() < 0.5,
                "{kind} {mode:?}: content above stays: {top} {top2}"
            );
            assert!(
                active_ends(&mut h, &format!("Host-{kind}.md")),
                "{kind} {mode:?}: the fold click opens nothing"
            );
            let r = fold_rect(&h, &expand).expect("expand control");
            mod_click(
                &mut h,
                r.center(),
                egui::PointerButton::Primary,
                Modifiers::NONE,
            );
            let back = until(&mut h, |h| {
                span(h, mode, after).is_some_and(|s| (s.1 - open).abs() < 1.0)
            });
            assert!(
                back,
                "{kind} {mode:?}: expands again: {:?} vs {open}",
                span(&mut h, mode, after)
            );
        }
    }
}

#[test]
fn collapsed_mode_starts_every_pane_folded() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Target.md"), TARGET).expect("write");
    let text = "top\n\n![[Target]]\n\nafter\n";
    let after = text.find("after").unwrap_or(0);
    let mut h = open(&fx, "Start.md", "start\n", true);
    st(&mut h).config.embed_mode = iron_sheets_core::config::EmbedMode::Collapsed;
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, text).expect("host");
    for mode in [ViewMode::Preview, ViewMode::Source, ViewMode::Live] {
        show_host(&mut h, &host, mode);
        assert!(
            until(&mut h, |h| fold_rect(h, "Expand Target.md").is_some()),
            "{mode:?}: starts collapsed"
        );
        settle(&mut h);
        let (_, closed) = span(&mut h, mode, after).expect("laid out");
        shot(&mut h, &format!("embed-collapsed-mode-{mode:?}"));
        let r = fold_rect(&h, "Expand Target.md").expect("expand control");
        mod_click(
            &mut h,
            r.center(),
            egui::PointerButton::Primary,
            Modifiers::NONE,
        );
        assert!(
            until(&mut h, |h| span(h, mode, after)
                .is_some_and(|s| s.1 > closed + 50.0)),
            "{mode:?}: started as the title row only: {closed} vs {:?}",
            span(&mut h, mode, after)
        );
        let r = fold_rect(&h, "Collapse Target.md").expect("collapse control");
        mod_click(
            &mut h,
            r.center(),
            egui::PointerButton::Primary,
            Modifiers::NONE,
        );
    }
}

#[cfg(feature = "pdf-view")]
#[test]
fn size_settings_change_the_embed_boxes() {
    let fx = Fx::new();
    let long: String = (0..60).map(|i| format!("line {i}\n\n")).collect();
    std::fs::write(fx.notes().join("Long.md"), &long).expect("write");
    std::fs::write(fx.notes().join("Doc.typ"), TYP).expect("typ");
    let mut h = open(&fx, "Start.md", "start\n", true);
    let host = fx.notes().join("Host.md");
    let text = "top\n\n![[Long]]\n\nafter\n";
    std::fs::write(&host, text).expect("host");
    let after = text.find("after").unwrap_or(0);
    let pages = fx.notes().join("Pages.md");
    let ptext = "top\n\n![[Doc.typ]]\n\nafter\n";
    std::fs::write(&pages, ptext).expect("pages");
    let pafter = ptext.find("after").unwrap_or(0);
    let measure = |h: &mut H, path: &Path, mode: ViewMode, at: usize| {
        show_host(h, path, mode);
        until(h, |h| span(h, mode, at).is_some_and(|s| s.1 > 100.0));
        for _ in 0..3 {
            settle(h);
        }
        span(h, mode, at).map_or(0.0, |s| s.1)
    };
    for mode in [ViewMode::Source, ViewMode::Preview] {
        let tall = measure(&mut h, &host, mode, after);
        st(&mut h).config.embed_max_rows = 8;
        let short = measure(&mut h, &host, mode, after);
        assert!(
            short + 100.0 < tall,
            "{mode:?}: max rows caps the box: {short} vs {tall}"
        );
        st(&mut h).config.embed_max_rows = 40;
        let natural = measure(&mut h, &pages, mode, pafter);
        st(&mut h).config.page_embed_height = 400;
        let high = measure(&mut h, &pages, mode, pafter);
        shot(&mut h, &format!("embed-page-height-400-{mode:?}"));
        assert!(
            high > natural + 100.0,
            "{mode:?}: the default height grows the page: {high} vs {natural}"
        );
        st(&mut h).config.page_embed_width = 30;
        let narrow = measure(&mut h, &pages, mode, pafter);
        shot(&mut h, &format!("embed-page-width-30-{mode:?}"));
        assert!(
            narrow + 100.0 < high,
            "{mode:?}: the width cap shrinks the page: {narrow} vs {high}"
        );
        st(&mut h).config.page_embed_width = 100;
        st(&mut h).config.page_embed_height = 0;
    }
}

#[cfg(feature = "pdf-view")]
#[test]
fn a_preview_page_embed_has_a_title_row_that_opens_on_ctrl_click() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Doc.typ"), TYP).expect("typ");
    let text = "top\n\n![[Doc.typ#page=2]]\n\nafter\n";
    let mut h = open(&fx, "Start.md", "start\n", true);
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, text).expect("host");
    show_host(&mut h, &host, ViewMode::Preview);
    let title = |h: &mut H| {
        st(h)
            .ui
            .md_preview
            .hits
            .iter()
            .find(|(_, k)| k.starts_with("pdf-embed-title:"))
            .cloned()
    };
    assert!(
        until(&mut h, |h| title(h)
            .is_some_and(|t| t.1.contains("Page 2 of 2"))),
        "title: {:?}",
        title(&mut h)
    );
    let (r, t) = title(&mut h).expect("title");
    assert!(t.contains("\u{BB} Doc.typ \u{203A} Page 2 of 2"), "{t}");
    shot(&mut h, "embed-page-title-preview");
    let at = egui::pos2(r.center().x + 40.0, r.center().y);
    mod_click(&mut h, at, egui::PointerButton::Primary, Modifiers::NONE);
    assert!(
        active_ends(&mut h, "Host.md"),
        "a plain click on the title opens nothing"
    );
    mod_click(&mut h, at, egui::PointerButton::Primary, Modifiers::COMMAND);
    assert!(
        until(&mut h, |h| active_ends(h, "Doc.typ")),
        "Ctrl+click on the title opens the file"
    );
}

fn fold_rects(h: &H, label: &str) -> Vec<egui::Rect> {
    let mut v: Vec<egui::Rect> = egui_kittest::kittest::Queryable::query_all_by_label(h, label)
        .map(|n| n.rect())
        .collect();
    v.sort_by(|a, b| a.top().total_cmp(&b.top()));
    v
}

fn click_at(h: &mut H, at: Pos2) {
    mod_click(h, at, egui::PointerButton::Primary, Modifiers::NONE);
}

#[test]
fn two_identical_embeds_fold_one_at_a_time_and_settle() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Target.md"), TARGET).expect("write");
    let text = "top\n\n![[Target]]\n\n![[Target]]\n\nafter\n";
    let first = text.find("![[").unwrap_or(0);
    let second = text.rfind("![[").unwrap_or(0);
    let after = text.find("after").unwrap_or(0);
    let mut h = open(&fx, "Start.md", "start\n", true);
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, text).expect("host");
    for mode in [ViewMode::Source, ViewMode::Live] {
        show_host(&mut h, &host, mode);
        assert!(
            until(&mut h, |h| fold_rects(h, "Collapse Target.md").len() == 2),
            "{mode:?}: two open boxes"
        );
        settle(&mut h);
        let r = fold_rects(&h, "Collapse Target.md")[0];
        click_at(&mut h, r.center());
        settle(&mut h);
        settle(&mut h);
        shot(&mut h, &format!("embed-fold-twin-{mode:?}"));
        wait_background_idle(&mut h);
        let folded = caret(&mut h, second).top() - caret(&mut h, first).top();
        let open = caret(&mut h, after).top() - caret(&mut h, second).top();
        assert!(
            folded + 50.0 < open,
            "{mode:?}: only the first folded: {folded} vs {open}"
        );
        assert_eq!(fold_rects(&h, "Expand Target.md").len(), 1, "{mode:?}");
        let r = fold_rects(&h, "Expand Target.md")[0];
        click_at(&mut h, r.center());
    }
}

#[test]
fn folding_an_embed_inside_an_embed_folds_only_that_one_in_preview() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("B.md"), "# B\n\nbody of b\n\nmore of b\n").expect("b");
    std::fs::write(fx.notes().join("A.md"), "# A\n\n![[B]]\n").expect("a");
    let text = "top\n\n![[B]]\n\n![[A]]\n\nafter\n";
    let mut h = open(&fx, "Start.md", "start\n", true);
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, text).expect("host");
    show_host(&mut h, &host, ViewMode::Preview);
    assert!(
        until(&mut h, |h| fold_rects(h, "Collapse B.md").len() == 2),
        "top-level and nested B"
    );
    settle(&mut h);
    let height = |h: &mut H, i: usize| {
        st(h)
            .ui
            .md_preview
            .block_rects
            .iter()
            .find(|(k, _)| *k == i)
            .map_or(0.0, |(_, r)| r.height())
    };
    let (b0, a0) = (height(&mut h, 1), height(&mut h, 2));
    let nested = fold_rects(&h, "Collapse B.md")[1];
    click_at(&mut h, nested.center());
    settle(&mut h);
    shot(&mut h, "embed-fold-nested-preview");
    let (b1, a1) = (height(&mut h, 1), height(&mut h, 2));
    assert!(
        (b1 - b0).abs() < 0.5,
        "top-level B stays open: {b0} -> {b1}"
    );
    assert!(a1 + 20.0 < a0, "A shrinks by its folded B: {a0} -> {a1}");
    let shut = fold_rects(&h, "Expand B.md");
    assert!(
        shut.len() == 1 && shut[0].top() > nested.top() - 1.0,
        "the nested one is folded: {shut:?}"
    );
}

#[test]
fn a_selection_on_the_embed_line_stays_on_that_line() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Target.md"), TARGET).expect("write");
    let host_text = "top\n\n![[Target]]\n\nafter\n";
    let mut h = open(&fx, "Host.md", host_text, true);
    let at = host_text.find("Target").unwrap_or(0);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    assert!(
        until(&mut h, |h| view_of(h, "Target.md").is_some()),
        "the box shows a view of the note"
    );
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at + "Target".len());
    }
    settle(&mut h);
    until(&mut h, |_| false);
    shot(&mut h, "embed_line_selection");
    let line = caret(&mut h, at + 3);
    let want = h.ctx.global_style().visuals.selection.bg_fill;
    let ppp = h.ctx.pixels_per_point();
    let img = h.render().expect("render");
    let x = (line.center().x * ppp) as u32;
    let near = |y: f32| {
        let p = img.get_pixel(x, (y * ppp) as u32).0;
        (i32::from(p[0]) - i32::from(want.r())).abs()
            + (i32::from(p[1]) - i32::from(want.g())).abs()
            + (i32::from(p[2]) - i32::from(want.b())).abs()
            <= 24
    };
    assert!(near(line.center().y), "the selected word is highlighted");
    let below = (1..=4)
        .map(|k| line.max.y + k as f32 * line.height())
        .filter(|&y| near(y))
        .count();
    assert_eq!(below, 0, "no selection colour inside the embed box");
}

#[test]
fn callouts_in_an_embed_fold_and_a_changed_default_keeps_folded_embeds() {
    use iron_sheets_core::config::EmbedMode;
    let fx = Fx::new();
    std::fs::write(
        fx.notes().join("C.md"),
        "> [!note]- Zu\n> eins\n>\n> zwei\n>\n> drei\n\nEnde\n",
    )
    .expect("c");
    std::fs::write(
        fx.notes().join("D.md"),
        "> [!note]- Zu\n> vier\n>\n> fünf ^id\n",
    )
    .expect("d");
    let mut h = open(&fx, "Start.md", "start\n", true);
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "top\n\n![[C]]\n\nafter\n").expect("host");
    show_host(&mut h, &host, ViewMode::Preview);
    assert!(until(&mut h, |h| fold_rects(h, "Collapse C.md").len() == 1));
    settle(&mut h);
    let rect = |h: &mut H| {
        st(h)
            .ui
            .md_preview
            .block_rects
            .iter()
            .find(|(k, _)| *k == 1)
            .map(|(_, r)| *r)
            .expect("the embed is shown")
    };
    shot(&mut h, "def2-embed-callout-folded");
    let shut = rect(&mut h);
    click_at(&mut h, shut.left_top() + egui::vec2(50.0, 45.0));
    settle(&mut h);
    shot(&mut h, "def2-embed-callout-open");
    let open = rect(&mut h).height();
    assert!(
        open > shut.height() + 60.0,
        "three lines more: {} -> {open}",
        shut.height()
    );
    let arrow = fold_rects(&h, "Collapse C.md")[0];
    click_at(&mut h, arrow.center());
    settle(&mut h);
    assert_eq!(fold_rects(&h, "Expand C.md").len(), 1);
    st(&mut h).config.embed_mode = EmbedMode::Collapsed;
    settle(&mut h);
    assert_eq!(
        fold_rects(&h, "Expand C.md").len(),
        1,
        "a folded embed stays folded when folded becomes the default"
    );
    st(&mut h).config.embed_mode = EmbedMode::Inline;
    let part = fx.notes().join("Part.md");
    let height = |h: &mut H, text: &str| {
        std::fs::write(&part, text).expect("part");
        st(h).docs.reload(&part).ok();
        show_host(h, &part, ViewMode::Preview);
        settle(h);
        rect(h).height()
    };
    let (some, none) = (
        height(&mut h, "top\n\n![[D#^id]]\n\nafter\n"),
        height(&mut h, "top\n\n![[D#^no]]\n\nafter\n"),
    );
    shot(&mut h, "def2-embed-callout-part-missing");
    height(&mut h, "top\n\n![[D#^id]]\n\nafter\n");
    shot(&mut h, "def2-embed-callout-part");
    assert!(some > 45.0, "the block is shown: {some} (missing: {none})");
}
