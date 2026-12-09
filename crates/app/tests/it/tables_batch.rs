use super::own_editor::{H, caret, click, drag_bytes, open, open_dt, sel, st};
use crate::common::*;
use egui::{Event, Key, Modifiers, Pos2, Rect};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;

fn doc(h: &mut H) -> String {
    let p = st(h)
        .tabs
        .active_tab()
        .map(|t| t.path.clone())
        .unwrap_or_default();
    st(h).docs.get(&p).map(|d| d.text.clone()).unwrap_or_default()
}

fn live_at(fx: &Fx, text: &str, at: usize) -> H {
    live_dt(fx, text, at, 0.25)
}

fn live_dt(fx: &Fx, text: &str, at: usize, dt: f32) -> H {
    let mut h = open_dt(fx, "T.md", text, true, dt);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at);
    }
    settle(&mut h);
    h
}

fn editor_rect(h: &mut H) -> Rect {
    h.query_all_by_role(egui::accesskit::Role::MultilineTextInput)
        .map(|n| n.rect())
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .unwrap_or(Rect::NOTHING)
}

fn is_grid(h: &mut H, row: usize) -> bool {
    let line = caret(h, 0).height();
    caret(h, row).height() > line + 4.0
}

fn double_click(h: &mut H, at: Pos2) {
    click(h, at);
    click(h, at);
    settle(h);
}

fn render(h: &mut H) -> image::RgbaImage {
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    h.render().expect("render")
}

const T3: &str = "top\n\n| a | b | c |\n|---|---|---|\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n\nend\n";

#[test]
fn a_double_click_in_a_cell_selects_the_word_and_keeps_the_grid_unless_the_setting_is_on() {
    let fx = Fx::new();
    let text = "top\n\n| alpha beta | c |\n|---|---|\n| 1 | 2 |\n\nend\n";
    let (head, beta) = (
        text.find("| alpha").unwrap_or(0),
        text.find("beta").unwrap_or(0),
    );
    let mut h = live_dt(&fx, text, 0, 0.02);
    assert!(
        !st(&mut h).config.table_dblclick_source,
        "the setting is off by default"
    );
    let at = caret(&mut h, beta + 2).center();
    double_click(&mut h, at);
    assert_eq!(sel(&mut h).0, beta..beta + 4, "the word under the pointer");
    assert!(is_grid(&mut h, head), "the table stays a grid");
    shot(&mut h, "tables_dblclick_word");
    let end = text.find("end").unwrap_or(0);
    let p = caret(&mut h, end).center();
    click(&mut h, p);
    settle(&mut h);
    let at = caret(&mut h, beta + 2).center();
    click(&mut h, at);
    click(&mut h, at);
    settle(&mut h);
    assert!(
        is_grid(&mut h, head) && sel(&mut h).0.end <= text.find(" |").map_or(0, |e| e.max(beta + 4)),
        "a click that egui counts as the third selects the cell, not the row: {:?}",
        sel(&mut h)
    );
    let c = text.find(" c ").unwrap_or(0) + 3;
    let at = caret(&mut h, c).center() + egui::vec2(6.0, 0.0);
    double_click(&mut h, at);
    assert!(is_grid(&mut h, head), "a double click on a cell's padding keeps the grid");
    let p = caret(&mut h, end).center();
    click(&mut h, p);
    settle(&mut h);
    st(&mut h).config.table_dblclick_source = true;
    let at = caret(&mut h, beta + 2).center();
    double_click(&mut h, at);
    assert!(
        !is_grid(&mut h, head),
        "with the setting on, a double click shows the table's source"
    );
}

#[test]
fn selecting_text_in_a_cell_paints_no_selection_at_the_tables_left_edge() {
    let fx = Fx::new();
    let text = "top\n\n| first cell with a long text in it | second |\n|---|---|\n| 1 | 2 |\n\nend\n";
    let (fst, sec) = (
        text.find("first").unwrap_or(0),
        text.find("second").unwrap_or(0),
    );
    let mut h = live_at(&fx, text, sec + 3);
    let row = caret(&mut h, text.find("| first").unwrap_or(0));
    let first = caret(&mut h, fst);
    let ppp = h.ctx.pixels_per_point();
    let edge = |img: &image::RgbaImage| {
        let mut px = Vec::new();
        for y in (row.top() + 1.0) as i32..(row.bottom() - 1.0) as i32 {
            for x in (row.left() - 4.0) as i32..(first.left() - 1.0) as i32 {
                px.push(img.get_pixel((x as f32 * ppp) as u32, (y as f32 * ppp) as u32).0);
            }
        }
        px
    };
    let before = edge(&render(&mut h));
    for (r, name) in [(sec + 1..sec + 5, "second"), (fst + 1..fst + 34, "first")] {
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(r.clone());
        }
        settle(&mut h);
        assert_eq!(sel(&mut h).0, r, "selected in the {name} cell");
        assert!(is_grid(&mut h, text.find("| first").unwrap_or(0)));
        shot(&mut h, &format!("tables_cell_selection_{name}"));
        let after = edge(&render(&mut h));
        let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
        assert_eq!(
            changed, 0,
            "selecting in the {name} cell changed {changed} pixels at the table's left edge"
        );
    }
}

#[test]
fn a_wide_table_in_a_narrow_pane_keeps_its_buttons_inside_the_pane() {
    let fx = Fx::new();
    let long = "words in a long cell ".repeat(4);
    let text = format!(
        "top\n\n| key | {long}| more {long}|\n|---|---|---|\n| a | {long}| b |\n\nend\n"
    );
    let mut h = live_at(&fx, &text, 0);
    h.set_size(egui::vec2(640.0, 720.0));
    settle(&mut h);
    let pane = editor_rect(&mut h);
    let head = text.find("| key").unwrap_or(0) + 2;
    let at = caret(&mut h, head).center();
    h.hover_at(at);
    h.step();
    h.step();
    shot(&mut h, "tables_narrow_controls");
    for name in ["Add column", "Edit source", "Row"] {
        if name == "Row" {
            let body = text.find("| a").unwrap_or(0) + 2;
            let at = caret(&mut h, body).center();
            h.hover_at(at);
            h.step();
            h.step();
        }
        let r = h.get_by_label(name).rect();
        assert!(
            r.right() <= pane.right() + 0.5 && r.left() >= pane.left(),
            "{name} at {r:?} inside the pane {pane:?}"
        );
    }
    let p = h.get_by_label("Add column").rect().center();
    click(&mut h, p);
    settle(&mut h);
    assert!(
        doc(&mut h).lines().nth(2).is_some_and(|l| l.matches('|').count() == 5),
        "the button works: {:?}",
        doc(&mut h)
    );
}

fn cleared(t: &str) -> bool {
    t.contains("| 1   |     |     |") && t.contains("| 4   |     |     |")
}

#[test]
fn delete_and_backspace_clear_a_block_of_cells_however_it_was_selected() {
    let (two, six) = (T3.find('2').unwrap_or(0), T3.find('6').unwrap_or(0));
    for (how, key) in [
        ("drag", Key::Delete),
        ("reverse drag", Key::Delete),
        ("drag", Key::Backspace),
        ("shift click", Key::Delete),
        ("shift arrows", Key::Delete),
    ] {
        let fx = Fx::new();
        let mut h = live_at(&fx, T3, if how == "shift arrows" { two } else { 0 });
        match how {
            "drag" => drag_bytes(&mut h, two, six + 1),
            "reverse drag" => drag_bytes(&mut h, six + 1, two),
            "shift click" => {
                let a = caret(&mut h, two).center();
                click(&mut h, a);
                settle(&mut h);
                let b = caret(&mut h, six + 1).center();
                h.event(Event::ModifiersChanged(Modifiers::SHIFT));
                h.hover_at(b);
                h.step();
                for down in [true, false] {
                    h.event(Event::PointerButton {
                        pos: b,
                        button: egui::PointerButton::Primary,
                        pressed: down,
                        modifiers: Modifiers::SHIFT,
                    });
                    h.step();
                }
                h.event(Event::ModifiersChanged(Modifiers::NONE));
            }
            _ => {
                h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
            }
        }
        settle(&mut h);
        h.key_press(key);
        settle(&mut h);
        let t = doc(&mut h);
        let ok = match how {
            "shift arrows" => t.contains("| 1   |     | 3   |") && t.contains("| 4   |     | 6   |"),
            _ => cleared(&t),
        };
        assert!(ok, "{how} + {key:?}: {t:?}");
    }
}

#[test]
fn arrow_down_and_a_click_below_a_table_at_the_note_end_open_a_new_line() {
    let fx = Fx::new();
    let text = "top\n\n| a | b |\n|---|---|\n| 1 | 2 |";
    let one = text.find('1').unwrap_or(0);
    let mut h = live_at(&fx, text, one);
    assert_eq!(doc(&mut h), text, "opening adds nothing");
    h.key_press(Key::ArrowDown);
    settle(&mut h);
    let t = doc(&mut h);
    assert!(t.ends_with("|\n"), "a line after the table: {t:?}");
    assert_eq!(sel(&mut h).0, t.len()..t.len(), "the caret on it");
    h.event(Event::Text("x".into()));
    settle(&mut h);
    assert!(doc(&mut h).ends_with("|\nx"), "{:?}", doc(&mut h));
    shot(&mut h, "tables_down_new_line");

    let fx = Fx::new();
    let mut h = live_at(&fx, text, one);
    let below = egui::pos2(editor_rect(&mut h).center().x, caret(&mut h, one).bottom() + 80.0);
    click(&mut h, below);
    settle(&mut h);
    let t = doc(&mut h);
    assert!(t.ends_with("|\n"), "a click below adds the line: {t:?}");
    assert_eq!(sel(&mut h).0, t.len()..t.len());
    let row = text.find("| a").unwrap_or(0);
    assert!(is_grid(&mut h, row), "the table stays a grid");

    let fx = Fx::new();
    let with_nl = format!("{text}\n");
    let mut h = live_at(&fx, &with_nl, one);
    h.key_press(Key::ArrowDown);
    settle(&mut h);
    assert_eq!(doc(&mut h), with_nl, "a line is already there");
    assert_eq!(sel(&mut h).0, with_nl.len()..with_nl.len());
}

#[test]
fn leaving_an_embed_box_on_the_last_line_downwards_opens_a_new_line() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Target.md"), "# Target\n\nfirst\nsecond\n").expect("w");
    let text = "top\n![[Target]]";
    let mut h = open(&fx, "Host.md", text, true);
    for _ in 0..20 {
        h.step();
    }
    settle(&mut h);
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(text.len()..text.len());
    }
    settle(&mut h);
    for _ in 0..8 {
        h.key_press(Key::ArrowDown);
        settle(&mut h);
    }
    let host = fx.notes().join("Host.md");
    let t = st(&mut h)
        .docs
        .get(&host)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    assert_eq!(t, format!("{text}\n"), "a new last line below the box");
    assert_eq!(sel(&mut h).0, t.len()..t.len(), "the caret on it");
    h.event(Event::Text("x".into()));
    settle(&mut h);
    let t = st(&mut h)
        .docs
        .get(&host)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    assert_eq!(t, format!("{text}\nx"));
    assert_eq!(
        st(&mut h)
            .docs
            .get(&fx.notes().join("Target.md"))
            .map(|d| d.text.clone())
            .unwrap_or_default(),
        "# Target\n\nfirst\nsecond\n",
        "the embedded note is untouched"
    );
    shot(&mut h, "tables_embed_new_line");

    let fx = Fx::new();
    std::fs::write(fx.notes().join("Target.md"), "# Target\n\nfirst\nsecond\n").expect("w");
    let mut h = open(&fx, "Host.md", text, true);
    for _ in 0..20 {
        h.step();
    }
    settle(&mut h);
    let r = editor_rect(&mut h);
    let below = egui::pos2(r.center().x, r.bottom() - 40.0);
    click(&mut h, below);
    settle(&mut h);
    let host = fx.notes().join("Host.md");
    let t = st(&mut h)
        .docs
        .get(&host)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    assert_eq!(t, format!("{text}\n"), "a click below the box opens the line");
    assert_eq!(sel(&mut h).0, t.len()..t.len());
}

fn caret_band(h: &mut H) -> Option<f32> {
    let want = h.ctx.global_style().visuals.text_cursor.stroke.color;
    let same = |c: egui::Color32| {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        let [wr, wg, wb, _] = want.to_srgba_unmultiplied();
        a > 2
            && (r as i32 - wr as i32).abs() < 16
            && (g as i32 - wg as i32).abs() < 16
            && (b as i32 - wb as i32).abs() < 16
    };
    fn walk(s: &egui::Shape, f: &mut dyn FnMut(&egui::Shape)) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, f)),
            s => f(s),
        }
    }
    let mut shapes = Vec::new();
    for c in &h.output().shapes {
        walk(&c.shape, &mut |s| shapes.push(s.clone()));
    }
    let line = shapes.iter().find_map(|s| match s {
        egui::Shape::LineSegment { points, stroke }
            if same(stroke.color) && points[0].x == points[1].x && points[1].y - points[0].y > 8.0 =>
        {
            Some(Rect::from_two_pos(points[0], points[1]))
        }
        _ => None,
    })?;
    let band = line.expand2(egui::vec2(3.0, 0.0));

    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut add = |a: f32, b: f32| {
        let (a, b) = (a.max(band.left()), b.min(band.right()));
        if a < b {
            (lo, hi) = (lo.min(a), hi.max(b));
        }
    };
    for s in &shapes {
        match s {
            egui::Shape::LineSegment { points, stroke }
                if same(stroke.color) && band.contains(points[0]) =>
            {
                add(points[0].x - stroke.width / 2.0, points[0].x + stroke.width / 2.0);
            }
            egui::Shape::Mesh(m)
                if m.vertices
                    .iter()
                    .any(|v| same(v.color) && band.y_range().contains(v.pos.y)) =>
            {
                let xs = m.vertices.iter().map(|v| v.pos.x);
                let l = xs.clone().fold(f32::INFINITY, f32::min);
                let r = xs.fold(f32::NEG_INFINITY, f32::max);
                add(l, r);
            }
            _ => {}
        }
    }
    (lo <= hi).then_some(hi - lo)
}

#[test]
fn the_caret_keeps_its_width_while_it_moves_types_and_trails() {
    let fx = Fx::new();
    let text = "plain words here\n中文 text\n# Head x\n\n| a b | c |\n|---|---|\n| 1 | 2 |\n\nend\n";
    let mut h = open_dt(&fx, "C.md", text, true, 1.0 / 60.0);
    let width = h.ctx.global_style().visuals.text_cursor.stroke.width;
    let at = caret(&mut h, 6).center();
    click(&mut h, at);
    let mut seen = 0;
    let mut check = |h: &mut H, what: &str| {
        for f in 0..14 {
            h.step();
            if let Some(w) = caret_band(h) {
                seen += 1;
                assert!(
                    (w - width).abs() < 0.01,
                    "{what}, frame {f}: the caret band is {w} wide, not {width}"
                );
            }
        }
    };
    check(&mut h, "after a click");
    h.event(Event::Text("x".into()));
    check(&mut h, "after typing");
    h.event(Event::Text("y".into()));
    h.step();
    h.event(Event::Text("z".into()));
    check(&mut h, "after fast typing");
    h.key_press(Key::ArrowRight);
    check(&mut h, "after ArrowRight");
    h.key_press(Key::End);
    check(&mut h, "at the line end");
    h.key_press(Key::ArrowDown);
    check(&mut h, "after ArrowDown");
    h.key_press(Key::Home);
    check(&mut h, "before a wide char");
    h.key_press(Key::Enter);
    check(&mut h, "after Enter");
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    let a = doc(&mut h).find("a b").unwrap_or(0) + 1;
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(a..a);
    }
    check(&mut h, "in a live table cell");
    h.key_press(Key::ArrowRight);
    check(&mut h, "moving in a cell");
    let x = doc(&mut h).find("Head x").unwrap_or(0) + 5;
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(x..x);
    }
    check(&mut h, "on a live heading");
    assert!(seen > 40, "the caret was measured in {seen} frames");
}

const RICH: &str = "<html><body><!--StartFragment--><h2>Title</h2><p>Some <b>bold</b> text</p>\
<table><tr><th>Name</th><th>Qty</th></tr><tr><td>apple</td><td>3</td></tr></table><!--EndFragment--></body></html>";

#[test]
fn ctrl_v_pastes_rich_html_as_markdown_and_ctrl_shift_v_as_plain_text() {
    let fx = Fx::new();
    let text = "top\n\n";
    let mut h = open(&fx, "R.md", text, true);
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(text.len()..text.len());
    }
    settle(&mut h);
    st(&mut h).ui.editor.clip_html = Some(|| Some(RICH.to_string()));
    h.event(Event::Paste("Title\nSome bold text\nName\tQty\napple\t3".into()));
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        "top\n\n## Title\n\nSome **bold** text\n\n| Name | Qty |\n| --- | --- |\n| apple | 3 |"
    );
    h.event(Event::Text("\n".into()));
    h.key_press(Key::Enter);
    settle(&mut h);
    let before = doc(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::V);
    h.event(Event::Paste("Title plain".into()));
    settle(&mut h);
    assert_eq!(
        doc(&mut h),
        format!("{before}Title plain"),
        "Ctrl+Shift+V: the clipboard's plain text"
    );
    st(&mut h).ui.editor.clip_html = Some(|| {
        Some("<div><span style=\"color:red\">fn</span> main()</div>".to_string())
    });
    h.event(Event::Paste("\nfn main()".into()));
    settle(&mut h);
    assert!(
        doc(&mut h).ends_with("Title plain\nfn main()"),
        "HTML without structure (an editor's coloured code) pastes as plain text: {:?}",
        doc(&mut h)
    );
}

#[test]
fn markdown_pasted_as_plain_text_in_live_mode_becomes_a_table_and_a_heading() {
    let fx = Fx::new();
    let text = "top\n\nabc\n\nend\n";
    let abc = text.find("abc").unwrap_or(0) + 3;
    let mut h = live_at(&fx, text, abc);
    h.event(Event::Paste("| a | b |\n|---|---|\n| 1 | 2 |".into()));
    settle(&mut h);
    let t = doc(&mut h);
    assert_eq!(t, "top\n\nabc\n| a | b |\n|---|---|\n| 1 | 2 |\n\nend\n");
    let end = t.find("end").unwrap_or(0);
    let p = caret(&mut h, end).center();
    click(&mut h, p);
    settle(&mut h);
    assert!(is_grid(&mut h, t.find("| a").unwrap_or(0)), "a grid");
    let e = doc(&mut h).find("end").unwrap_or(0) + 3;
    if let Some(tab) = st(&mut h).tabs.active_tab_mut() {
        tab.pending_cursor = Some(e..e);
    }
    settle(&mut h);
    h.event(Event::Paste("## Heading".into()));
    settle(&mut h);
    assert!(doc(&mut h).ends_with("end\n## Heading\n"), "{:?}", doc(&mut h));
    shot(&mut h, "tables_paste_markdown_live");

    let fx = Fx::new();
    let mut h = live_at(&fx, T3, T3.find('2').unwrap_or(0) + 1);
    h.event(Event::Paste("| x | y |\n|---|---|\n| p | q |\n".into()));
    settle(&mut h);
    let t = doc(&mut h);
    assert!(
        t.contains("| 1   | x   | y   |") && t.contains("| 4   | p   | q   |"),
        "a table pasted into a cell fills the cells: {t:?}"
    );
    let x = t.find('x').unwrap_or(0) + 1;
    if let Some(tab) = st(&mut h).tabs.active_tab_mut() {
        tab.pending_cursor = Some(x..x);
    }
    settle(&mut h);
    h.event(Event::Paste("## h".into()));
    settle(&mut h);
    let t = doc(&mut h);
    assert!(t.contains("| x## h"), "a heading pasted into a cell stays in the cell: {t:?}");
}

#[test]
fn rich_html_is_not_converted_in_code_in_source_table_rows_or_when_it_is_stale() {
    let fx = Fx::new();
    let text = "```\ncode\n```\n| a | b |\n|---|---|\nend\n";
    let mut h = open(&fx, "R2.md", text, true);
    st(&mut h).ui.editor.clip_html = Some(|| Some(RICH.to_string()));
    let plain = "Title\nSome bold text\nName\tQty\napple\t3";
    for at in [text.find("code").unwrap_or(0), text.find("| a").unwrap_or(0) + 2] {
        let before = doc(&mut h);
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(at..at);
        }
        settle(&mut h);
        h.event(Event::Paste(plain.into()));
        settle(&mut h);
        let now = doc(&mut h);
        assert!(
            now.contains(plain) && !now.contains("## Title") && now.len() == before.len() + plain.len(),
            "pasted as plain text at {at}: {now:?}"
        );
    }
    let e = doc(&mut h).len();
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(e..e);
    }
    settle(&mut h);
    h.event(Event::Paste("something else entirely".into()));
    settle(&mut h);
    assert!(
        doc(&mut h).ends_with("end\nsomething else entirely"),
        "HTML that does not match the plain text is ignored: {:?}",
        doc(&mut h)
    );
}
