use super::own_editor::{caret, click, frames, own_opts, sel, st};
use crate::common::*;
use egui::{Event, Id, Key, Modifiers, Rect, Shape};
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;

type H = egui_kittest::Harness<'static, Slot>;

fn open(fx: &Fx, name: &str, text: &str, mode: ViewMode, dt: f32) -> H {
    let path = fx.notes().join(name);
    std::fs::write(&path, text).expect("write");
    let mut h = harness_dt(own_opts(fx), dt);
    st(&mut h)
        .indexer
        .wait_idle(std::time::Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    st(&mut h).commands.push(Command::SetViewMode(mode));
    settle(&mut h);
    wait_background_idle(&mut h);
    h
}

fn put_caret(h: &mut H, at: usize) {
    st(h).tabs.active_tab_mut().expect("tab").pending_cursor = Some(at..at);
    frames(h, 12);
}

fn typed(h: &mut H, s: &str) {
    for c in s.chars() {
        h.event(Event::Text(c.to_string()));
        h.step();
    }
}

fn body(h: &mut H) -> String {
    let p = st(h).tabs.active_path().expect("a tab").to_path_buf();
    st(h).docs.get(&p).expect("doc").text.clone()
}

fn list_rect(h: &mut H, id: &str) -> Rect {
    for _ in wait_frames() {
        h.step();
        let layer = egui::LayerId::new(egui::Order::Foreground, Id::NULL.with(id));
        let shown = h.ctx.memory(|m| m.areas().visible_last_frame(&layer));
        if let Some(r) = h.ctx.memory(|m| m.area_rect(Id::NULL.with(id)))
            && shown
            && r.height() > 40.0
        {
            frames(h, 3);
            return h
                .ctx
                .memory(|m| m.area_rect(Id::NULL.with(id)))
                .unwrap_or(r);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no list {id}");
}

#[test]
fn a_completion_list_never_covers_the_line_being_written() {
    let filler = "A line of the note.\n\n".repeat(60);
    for (name, mode, text, id) in [
        ("Host.md", ViewMode::Live, "see [[", "wiki_popup"),
        ("Host.md", ViewMode::Source, "x $al", "math_popup"),
        ("host.typ", ViewMode::Source, "#te", "typst_complete"),
    ] {
        let fx = Fx::new();
        let mut h = open(&fx, name, &filler, mode, 0.05);
        put_caret(&mut h, filler.len());
        typed(&mut h, text);
        let list = list_rect(&mut h, id);
        let line = caret(&mut h, filler.len() + text.len());
        assert!(line.top() > 500.0, "the last line is low in the window");
        assert!(
            list.bottom() <= line.top() && list.bottom() > line.top() - 10.0,
            "{id}: {list:?} is right above {line:?}"
        );
        shot(&mut h, &format!("writing_day_{id}"));
        put_caret(&mut h, 0);
        typed(&mut h, text);
        let list = list_rect(&mut h, id);
        let line = caret(&mut h, text.len());
        assert!(
            list.top() >= line.bottom(),
            "{id}: below when there is room"
        );
    }
}

fn filled(h: &H, color: egui::Color32) -> Vec<Rect> {
    fn walk(s: &Shape, color: egui::Color32, out: &mut Vec<Rect>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, color, out)),
            Shape::Rect(r) if r.fill == color => out.push(r.rect),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for s in &h.output().shapes {
        walk(&s.shape, color, &mut out);
    }
    out
}

#[test]
fn a_find_hit_is_marked_where_its_words_stand_when_the_line_wraps() {
    let fx = Fx::new();
    let text = "wooden along harbour and ".repeat(12);
    let mut h = open(&fx, "Wrap.md", &text, ViewMode::Source, 0.05);
    let hits: Vec<usize> = text.match_indices("harbour").map(|m| m.0).collect();
    let row = |h: &mut H, at: usize| caret(h, at + 1).top();
    let mut wrapped = None;
    for k in 0..40 {
        h.set_size(egui::vec2(900.0 - 9.0 * k as f32, 720.0));
        frames(&mut h, 4);
        wrapped = hits
            .iter()
            .copied()
            .find(|&at| row(&mut h, at - 2) < row(&mut h, at));
        if wrapped.is_some() {
            break;
        }
    }
    let at = wrapped.expect("a hit that starts a row");
    for query in ["harbour", "along harbour"] {
        h.key_press_modifiers(Modifiers::COMMAND, Key::F);
        frames(&mut h, 4);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        frames(&mut h, 2);
        h.event(Event::Text(query.into()));
        settle(&mut h);
        let mut marks = filled(&h, egui::Color32::from_rgba_unmultiplied(255, 210, 0, 80));
        marks.extend(filled(
            &h,
            egui::Color32::from_rgba_unmultiplied(255, 140, 0, 110),
        ));
        let (a, b) = (caret(&mut h, at + 1), caret(&mut h, at + 6));
        for c in [a, b] {
            assert!(
                marks.iter().any(|m| m.contains(c.center())),
                "{query}: {c:?} is marked: {marks:?}"
            );
        }
        shot(&mut h, &format!("writing_day_find_{}", query.len()));
    }
}

#[test]
fn a_double_click_on_any_part_of_a_word_selects_that_word() {
    let fx = Fx::new();
    let text = "- first second don't\n\nend\n";
    let mut h = open(&fx, "Words.md", text, ViewMode::Live, 0.02);
    put_caret(&mut h, text.len());
    for word in ["first", "second", "don't"] {
        let at = text.find(word).expect("in the note");
        for (byte, dx) in [(at, 1.0), (at + word.len(), -1.0)] {
            frames(&mut h, 40);
            let pos = caret(&mut h, byte).center() + egui::vec2(dx, 0.0);
            click(&mut h, pos);
            click(&mut h, pos);
            assert_eq!(&text[sel(&mut h).0], word);
        }
    }
}

#[test]
fn a_completion_list_leaves_the_line_free_in_a_low_window() {
    let fx = Fx::new();
    let filler = "A line of the note.\n".repeat(60);
    let mut h = open(&fx, "low.typ", &filler, ViewMode::Source, 0.05);
    put_caret(&mut h, 0);
    for height in [500.0, 420.0, 360.0, 300.0] {
        h.set_size(egui::vec2(1100.0, height));
        frames(&mut h, 4);
        for row in 0..12 {
            let at = 20 * row;
            if caret(&mut h, at).bottom() > height - 40.0 {
                break;
            }
            put_caret(&mut h, at);
            typed(&mut h, "#te");
            let list = list_rect(&mut h, "typst_complete");
            let line = caret(&mut h, at + 3);
            assert!(
                list.bottom() <= line.top() || list.top() >= line.bottom(),
                "{height}, row {row}: {list:?} covers {line:?}"
            );
            if height == 300.0 && row == 5 {
                shot(&mut h, "writing_day_low_window");
            }
            h.key_press(Key::Escape);
            frames(&mut h, 2);
            for _ in 0..3 {
                h.key_press(Key::Backspace);
                h.step();
            }
        }
    }
}

#[test]
fn a_completion_list_grows_again_after_it_was_short() {
    let fx = Fx::new();
    let mut h = open(&fx, "Grow.md", "x ", ViewMode::Source, 0.05);
    put_caret(&mut h, 2);
    typed(&mut h, "$al");
    let full = list_rect(&mut h, "math_popup").height();
    typed(&mut h, "ph");
    let short = list_rect(&mut h, "math_popup").height();
    assert!(short < full, "{short} {full}");
    h.key_press(Key::Backspace);
    h.key_press(Key::Backspace);
    frames(&mut h, 4);
    assert_eq!(list_rect(&mut h, "math_popup").height(), full);
}

#[test]
fn a_find_hit_in_a_hidden_link_address_has_a_mark_in_live() {
    let fx = Fx::new();
    let text = "harbour one\n\nsee [the page](https://x.org/harbour) now\n";
    let mut h = open(&fx, "Hidden.md", text, ViewMode::Live, 0.05);
    put_caret(&mut h, 0);
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    frames(&mut h, 4);
    h.event(Event::Text("harbour".into()));
    settle(&mut h);
    let line = caret(&mut h, text.find("see").expect("in the note") + 1);
    let marks = filled(&h, egui::Color32::from_rgba_unmultiplied(255, 210, 0, 80));
    assert!(
        marks
            .iter()
            .any(|m| m.width() >= 2.0 && m.y_range().contains(line.center().y)),
        "{line:?}: {marks:?}"
    );
    shot(&mut h, "writing_day_find_hidden");
}

#[test]
fn list_items_pasted_into_a_new_item_join_its_list() {
    let fx = Fx::new();
    for (mode, clip) in [ViewMode::Live, ViewMode::Source]
        .into_iter()
        .flat_map(|m| [false, true].map(|c| (m, c)))
    {
        let mut h = open(&fx, "List.md", "- a\n  - b\n- z\n", mode, 0.05);
        if !clip {
            st(&mut h).ui.editor.clip_html = None;
        }
        put_caret(&mut h, "- a\n  - b".len());
        h.key_press(Key::Enter);
        frames(&mut h, 3);
        h.event(Event::Paste("- c\r\n- d".into()));
        settle(&mut h);
        assert_eq!(body(&mut h), "- a\n  - b\n  - c\n  - d\n- z\n");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        frames(&mut h, 5);
        assert_eq!(body(&mut h), "- a\n  - b\n  - \n- z\n", "one step back");
        std::fs::remove_file(fx.notes().join("List.md")).expect("remove");
    }
}
