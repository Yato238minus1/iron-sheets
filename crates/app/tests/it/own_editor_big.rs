use crate::common::*;
use egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, Role, TouchPhase, vec2};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::path::PathBuf;
use std::time::Duration;

type H = egui_kittest::Harness<'static, Slot>;

fn st(h: &mut H) -> &mut iron_sheets::state::AppState {
    &mut h.state_mut().app().state
}

fn mixed_note(mb: usize) -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < mb << 20 {
        s.push_str(&format!(
            "## Section {i} — Überschrift « numéro {i} »\n\nParagraph {i}: Lorem ipsum **dolor** sit amet, *consectetur* adipiscing — déjà vu, naïve, Ångström — with [[Ideas]] and `code` and a [link](https://example.org).\n\n日本語のテキスト行 {i}：今日はいい天気です。中文文本第 {i} 行，包含一些常见的词语。한국어 텍스트 {i}번째 줄입니다。\n\n- item one {i} — élément numéro un\n- [ ] tâche {i} à faire — 任务 {i}\n\n```rust\nfn main() {{ println!(\"{i}\"); }}\n```\n\n> quote {i} with a little more text in it — « citation » 引用 文引用 {i}\n\n| a | b |\n|---|---|\n| {i} | 2 |\n\n"
        ));
        i += 1;
    }
    s.push_str("THE END — 终点 — fin\n");
    s
}

fn wheel(dy: f32) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        modifiers: Modifiers::NONE,
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
    }
}

fn open(text: &str, f: impl FnOnce(&mut iron_sheets_core::config::AppConfig)) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, text).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.restore_session = false;
    f(&mut o.config);
    let mut h = harness_dt(o, 0.05);
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    (fx, h, p)
}

fn tab_id(h: &mut H) -> u64 {
    st(h).tabs.active_tab().expect("tab").id
}

fn placeholders(h: &mut H) -> usize {
    let id = tab_id(h);
    st(h).ui.editor.stats(id).expect("stats").placeholders
}

fn caret(h: &mut H, byte: usize) -> egui::Rect {
    let id = tab_id(h);
    st(h)
        .ui
        .editor
        .caret_rect(id, byte)
        .expect("the view laid the caret's unit out")
}

fn sel(h: &mut H) -> (std::ops::Range<usize>, bool) {
    let t = st(h).tabs.active_tab().expect("tab");
    let s = t.sel.primary();
    (s.range(), s.head >= s.anchor)
}

fn frames(h: &mut H, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

fn render(h: &mut H) -> image::RgbaImage {
    let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    h.render().expect("render")
}

fn assert_no_blank_bands(img: &image::RgbaImage, what: &str, top: u32, bottom: u32) {
    let (w, hgt) = img.dimensions();
    let bg = *img.get_pixel(w - 4, hgt - 60);
    let differs = |p: &image::Rgba<u8>| {
        p.0[..3]
            .iter()
            .zip(&bg.0[..3])
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .sum::<i32>()
            > 120
    };
    let (x0, x1) = (290, w.min(1000));
    let mut y = top;
    while y + 80 < hgt.min(bottom) {
        let ink = (y..y + 80)
            .step_by(2)
            .flat_map(|yy| (x0..x1).step_by(2).map(move |xx| (xx, yy)))
            .filter(|&(xx, yy)| differs(img.get_pixel(xx, yy)))
            .count();
        assert!(
            ink > 30,
            "{what}: band at y={y} is blank ({ink} ink pixels)"
        );
        y += 80;
    }
}

fn ink(img: &image::RgbaImage, top: u32, hgt: u32) -> usize {
    let (w, _) = img.dimensions();
    let bg = *img.get_pixel(w - 4, img.height() - 60);
    let differs = |p: &image::Rgba<u8>| {
        p.0[..3]
            .iter()
            .zip(&bg.0[..3])
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .sum::<i32>()
            > 120
    };
    (top..top + hgt)
        .step_by(2)
        .flat_map(|yy| (290..w.min(1000)).step_by(2).map(move |xx| (xx, yy)))
        .filter(|&(xx, yy)| differs(img.get_pixel(xx, yy)))
        .count()
}

#[test]
fn own_editor_opens_a_big_mixed_note_with_placeholders_and_paints_while_scrolling() {
    let text = mixed_note(2);
    assert!(text.len() > 2 << 20);
    let (fx, mut h, p) = open(&text, |_| {});
    let p0 = placeholders(&mut h);
    assert!(p0 > 10_000, "most of the note is estimated at open: {p0}");
    let img = render(&mut h);
    assert_no_blank_bands(&img, "top after open", 120, img.height());
    shot(&mut h, "own_big_top");
    h.event(Event::PointerMoved(egui::pos2(600.0, 400.0)));
    h.step();
    for k in 0..24 {
        h.event(wheel(-900.0));
        frames(&mut h, 2);
        assert_no_blank_bands(&render(&mut h), "while scrolling", 120, img.height());
        if k == 12 {
            shot(&mut h, "own_big_mid");
        }
    }
    let (p1, off) = (
        placeholders(&mut h),
        st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .editor_scroll
            .offset,
    );
    assert!(off > 10_000.0, "scrolled down: {off}");
    assert!(
        p1 < p0,
        "the units that came into view were laid out: {p0} -> {p1}"
    );
    let mut last = off;
    for _ in 0..60 {
        frames(&mut h, 1);
        let now = st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .editor_scroll
            .offset;
        if (now - last).abs() < 0.01 {
            break;
        }
        last = now;
    }
    let r = h.get_by_role(Role::MultilineTextInput).rect();
    let img = render(&mut h);
    let dy = (120..400)
        .step_by(8)
        .find(|dy| ink(&img, (r.top() + *dy as f32 - 4.0) as u32, 8) > 150)
        .unwrap_or(120);
    let pos = egui::pos2(r.left() + 90.0, r.top() + dy as f32);
    h.hover_at(pos);
    h.step();
    for down in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: down,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    let (got, _) = sel(&mut h);
    assert_eq!(got.len(), 0, "a click places the caret");
    let c = caret(&mut h, got.start);
    assert!(
        (c.center().y - pos.y).abs() <= 9.0 && (c.left() - pos.x).abs() <= 9.0,
        "caret {c:?} at the char boundary nearest the click {pos:?}"
    );
    assert_eq!(
        st(&mut h).tabs.active_tab().expect("tab").cursor,
        Some(got),
        "Tab::cursor mirrors the selection"
    );
    assert_eq!(
        st(&mut h).docs.get(&p).expect("doc").text,
        text,
        "nothing changed"
    );
    let _ = fx;
}

#[test]
fn own_editor_single_line_note_is_laid_out_in_chunks() {
    let mut text = String::new();
    while text.len() < 5 << 20 {
        text.push_str("Lorem ipsum dolor sit amet, déjà vu naïve Ångström 日本語のテキスト 中文文本 👍🏽 family 👨‍👩‍👧‍👦 stops. ");
    }
    for wrap in [true, false] {
        let (fx, mut h, _) = open(&text, move |c| c.editor_wrap = wrap);
        let r = h.get_by_role(Role::MultilineTextInput).rect();
        let img = render(&mut h);
        assert!(
            ink(&img, r.top() as u32 + 2, 14) > 300,
            "wrap {wrap}: text painted in the first row"
        );
        assert_no_blank_bands(
            &img,
            &format!("wrap {wrap}: single line"),
            120,
            img.height(),
        );
        shot(
            &mut h,
            if wrap {
                "own_single_line_wrap"
            } else {
                "own_single_line_no_wrap"
            },
        );
        let mid = (0..text.len() / 2)
            .rev()
            .find(|&i| text.is_char_boundary(i))
            .unwrap_or(0);
        st(&mut h)
            .tabs
            .active_tab_mut()
            .expect("tab")
            .pending_cursor = Some(mid..mid);
        frames(&mut h, 10);
        let c = caret(&mut h, mid);
        assert!(
            r.contains_rect(c),
            "wrap {wrap}: the caret is in view: {c:?} in {r:?}"
        );
        let img = render(&mut h);
        assert_no_blank_bands(
            &img,
            &format!("wrap {wrap}: middle of the line"),
            120,
            img.height(),
        );
        shot(
            &mut h,
            if wrap {
                "own_single_line_wrap_mid"
            } else {
                "own_single_line_no_wrap_mid"
            },
        );
        let other = text[..mid].rfind(' ').map_or(mid, |i| i + 1);
        let c2 = caret(&mut h, other);
        h.hover_at(c2.center());
        h.step();
        for down in [true, false] {
            h.event(Event::PointerButton {
                pos: c2.center(),
                button: egui::PointerButton::Primary,
                pressed: down,
                modifiers: Modifiers::NONE,
            });
            h.step();
        }
        frames(&mut h, 20);
        assert_eq!(
            sel(&mut h).0,
            other..other,
            "wrap {wrap}: hit-test inside a chunk"
        );
        for _ in 0..3 {
            for down in [true, false] {
                h.event(Event::PointerButton {
                    pos: c2.center(),
                    button: egui::PointerButton::Primary,
                    pressed: down,
                    modifiers: Modifiers::NONE,
                });
                h.step();
            }
        }
        assert_eq!(
            sel(&mut h),
            (0..text.len(), true),
            "wrap {wrap}: the whole line is one line"
        );
        assert_eq!(st(&mut h).docs.iter().next().expect("doc").text, text);
        let _ = fx;
    }
}

#[test]
fn own_editor_find_bar_highlights_and_navigates() {
    let text = (0..60)
        .map(|i| format!("line {i}: alpha beta gamma, alpha again and beta\n"))
        .collect::<String>();
    let (fx, mut h, _) = open(&text, |_| {});
    st(&mut h).find_request = true;
    settle(&mut h);
    let field = h
        .get_all_by_role(Role::TextInput)
        .next()
        .expect("find field");
    field.type_text("beta");
    settle(&mut h);
    h.get_by_label("1/120");
    h.key_press(Key::Enter);
    settle(&mut h);
    let beta = |n: usize| text.match_indices("beta").nth(n).expect("match").0;
    assert_eq!(
        sel(&mut h),
        (beta(1)..beta(1) + 4, true),
        "the second match is selected"
    );
    let c = caret(&mut h, beta(1));
    let r = h.get_by_role(Role::MultilineTextInput).rect();
    assert!(r.contains_rect(c), "scrolled to the match: {c:?} in {r:?}");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    settle(&mut h);
    assert_eq!(sel(&mut h), (beta(0)..beta(0) + 4, true));
    let img = render(&mut h);
    shot(&mut h, "own_find");
    let at = |h: &mut H, b: usize| {
        let c = caret(h, b);
        (c.left() as u32 + 4, c.center().y as u32)
    };
    let (mx, my) = at(&mut h, beta(0) + 1);
    let (nx, ny) = at(&mut h, beta(0) + 12);
    let m = img.get_pixel(mx, my).0;
    let n = img.get_pixel(nx, ny).0;
    assert_ne!(
        m, n,
        "the match is painted differently from the text next to it"
    );
    h.get_by_label("Replace…").click();
    settle(&mut h);
    assert!(
        h.query_by_label("Replace all").is_some() && h.query_by_label("Replace").is_some(),
        "the replace controls are shown"
    );
    h.get_by_label("Replace all").click();
    settle(&mut h);
    let replaced = st(&mut h).docs.iter().next().expect("doc").text.clone();
    assert!(
        !replaced.contains("beta") && replaced.len() < text.len(),
        "every match was replaced"
    );
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(
        st(&mut h).docs.iter().next().expect("doc").text,
        text,
        "one Ctrl+Z undoes the replace"
    );
    let open_after_replace_click = h.query_by_label("Find in note").is_some();
    h.get_by_label("Aa").click();
    settle(&mut h);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(
        open_after_replace_click,
        "the bar stays open after Replace all"
    );
    assert!(
        h.query_by_label("Find in note").is_none(),
        "Escape closes the bar"
    );
    let _ = fx;
}

#[test]
fn own_editor_narrow_window_and_wrap_off() {
    let text = (0..80)
        .map(|i| format!("line {i} of a note with a rather long line of text that wraps when the window is narrow, and some **markup** and 日本語.\n"))
        .collect::<String>();
    let (_fx, mut h, _) = open(&text, |_| {});
    h.set_size(vec2(600.0, 400.0));
    settle(&mut h);
    let img = render(&mut h);
    assert_no_blank_bands(&img, "narrow", 100, img.height());
    shot(&mut h, "own_narrow");
    let (_fx, mut h, _) = open(&text, |c| c.editor_wrap = false);
    let img = render(&mut h);
    assert_no_blank_bands(&img, "wrap off", 100, img.height());
    let r = h.get_by_role(Role::MultilineTextInput).rect();
    assert!(
        ink(&img, r.top() as u32 + 2, 14) > 400,
        "the long row is painted whole"
    );
    shot(&mut h, "own_wrap_off");
}

#[test]
#[ignore]
fn own_editor_twenty_mb_note_opens_scrolls_and_takes_clicks() {
    let text = mixed_note(20);
    let t0 = std::time::Instant::now();
    let (fx, mut h, p) = open(&text, |_| {});
    eprintln!(
        "OWN20 open (incl. indexing wait and settle): {:?}, {} lines, {} bytes",
        t0.elapsed(),
        text.matches('\n').count() + 1,
        text.len()
    );
    let p0 = placeholders(&mut h);
    let lines = text.matches('\n').count() + 1;
    assert!(
        p0 > lines / 2,
        "most of the note is estimated at open: {p0} of {lines}"
    );
    let img = render(&mut h);
    assert_no_blank_bands(&img, "20 MB top after open", 120, img.height());
    shot(&mut h, "own_20mb_top");
    h.event(Event::PointerMoved(egui::pos2(600.0, 400.0)));
    h.step();
    let mut t = std::time::Instant::now();
    for k in 0..40 {
        h.event(wheel(-9000.0));
        frames(&mut h, 2);
        let t1 = std::time::Instant::now();
        let img = render(&mut h);
        assert_no_blank_bands(&img, "20 MB while scrolling", 120, img.height());
        if k == 20 {
            shot(&mut h, "own_20mb_mid");
        }
        t += t1.elapsed();
    }
    let _ = t;
    let off = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .offset;
    assert!(off > 100_000.0, "scrolled down: {off}");
    let r = h.get_by_role(Role::MultilineTextInput).rect();
    for (dx, dy) in [(90.0, 120.0), (300.0, 40.0), (500.0, 300.0), (30.0, 500.0)] {
        let pos = egui::pos2(r.left() + dx, r.top() + dy);
        h.hover_at(pos);
        h.step();
        for down in [true, false] {
            h.event(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: down,
                modifiers: Modifiers::NONE,
            });
            h.step();
        }
        let (got, _) = sel(&mut h);
        let c = caret(&mut h, got.start);
        assert!(
            got.is_empty() && (c.center().y - pos.y).abs() <= 9.0,
            "click {pos:?}: caret {c:?}"
        );
    }
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(text.len() - 5..text.len() - 5);
    frames(&mut h, 10);
    assert!(
        r.contains_rect(caret(&mut h, text.len() - 5)),
        "the end is in view"
    );
    shot(&mut h, "own_20mb_end");
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(0..0);
    frames(&mut h, 10);
    assert!(r.contains_rect(caret(&mut h, 0)), "the top is in view");
    assert_eq!(st(&mut h).docs.get(&p).expect("doc").text, text);
    let _ = fx;
}
