use crate::common::*;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;

type H = Harness<'static, Slot>;

fn open(fx: &Fx, file: &str, text: &str) -> H {
    let p = fx.notes().join(file);
    std::fs::write(&p, text).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    settle(&mut h);
    settle(&mut h);
    h
}

fn rects(h: &mut H) -> Vec<egui::Rect> {
    let mut v = h.state_mut().app().state.ui.md_preview.block_rects.clone();
    v.sort_by_key(|(k, _)| *k);
    v.into_iter().map(|(_, r)| r).collect()
}

#[test]
fn a_blank_line_between_list_items_gives_paragraph_spacing() {
    let fx = Fx::new();
    let note = "- a\n- b\n\n- c\n\n- d\n  - x\n\n  - y\n\n* s\n\n* t\n\n1. one\n\n2. two\n3. three\n\nPara one\n\nPara two\n";
    let mut h = open(&fx, "Lists.md", note);
    shot(&mut h, "p5-list-spacing");
    let r = rects(&mut h);
    let gap = |i: usize| r[i].min.y - r[i - 1].max.y;
    let para = gap(r.len() - 1);
    let tight = gap(1);
    assert!(tight < para * 0.6, "tight {tight} para {para}");
    for i in [2, 3, 5, 7, 9] {
        assert!(
            (gap(i) - para).abs() < 1.5,
            "block {i}: {} vs {para}",
            gap(i)
        );
    }
    for i in [4, 10] {
        assert!(
            (gap(i) - tight).abs() < 1.5,
            "block {i}: {} vs {tight}",
            gap(i)
        );
    }
}

#[test]
fn bullets_follow_their_char_and_markers_scale_with_the_text() {
    let fx = Fx::new();
    let mut note = String::from(
        "- dash\n  - dash 2\n* star\n  * star 2\n+ plus\n  + plus 2\n\n- ## Heading item\n\n",
    );
    note.push_str(
        "9. nine\n10. ten\n\nbreak\n\n998. a\n999. b\n1000. c\n\nbreak\n\n1. ## Heading number\n",
    );
    let mut h = open(&fx, "Bullets.md", &note);
    shot(&mut h, "p5-bullets");
    h.state_mut().app().state.config.preview_font_size = 26.0;
    settle(&mut h);
    shot(&mut h, "p5-bullets-big");
}

#[test]
fn the_stuck_table_header_text_is_selectable_by_drag() {
    use egui::{Event, Modifiers, PointerButton, pos2};
    let fx = Fx::new();
    let mut t = String::from("# Long table\n\n| num | value |\n|-|-|\n");
    for i in 0..400 {
        t.push_str(&format!("| {i} | row{i} |\n"));
    }
    let mut h = open(&fx, "Table.md", &t);
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .preview_scroll
        .force = Some(3_000.0);
    settle(&mut h);
    let bar = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, k)| k == "table-sticky-header")
        .map(|(r, _)| *r)
        .expect("stuck header");
    let (from, to) = (
        pos2(bar.min.x + 6.0, bar.center().y),
        pos2(bar.max.x - 4.0, bar.center().y),
    );
    let press = |h: &mut H, pos, pressed| {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    };
    h.event(Event::PointerMoved(from));
    h.step();
    press(&mut h, from, true);
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.step();
    }
    press(&mut h, to, false);
    shot(&mut h, "p5-sticky-header-selection");
    h.event(Event::Copy);
    h.step();
    let t = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .expect("copy");
    assert!(t.contains("value") && !t.contains("row"), "{t:?}");
}

fn image_meshes(h: &mut H) -> Vec<egui::Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<egui::Rect>) {
        match s {
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                out.push(m.calc_bounds());
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut v = Vec::new();
    h.output()
        .shapes
        .iter()
        .for_each(|c| walk(&c.shape, &mut v));
    v
}

#[test]
fn an_image_file_tab_zooms_pans_and_resets_like_the_viewer() {
    use egui::{Event, Modifiers, PointerButton};
    let fx = Fx::new();
    let p = fx.notes().join("pic.png");
    image::RgbaImage::from_fn(300, 200, |x, _| {
        image::Rgba([(x % 255) as u8, 90, 160, 255])
    })
    .save(&p)
    .expect("png");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    for _ in wait_frames() {
        h.step();
        if !image_meshes(&mut h).is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    settle(&mut h);
    h.step();
    let r0 = image_meshes(&mut h)[0];
    let c = r0.center();
    h.event(Event::PointerMoved(c));
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 200.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    settle(&mut h);
    h.step();
    let r1 = image_meshes(&mut h)[0];
    assert!(r1.width() > r0.width() * 1.2, "zoomed: {r0:?} -> {r1:?}");
    shot(&mut h, "p5-image-file-zoomed");
    let press = |h: &mut H, pos, pressed| {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    };
    press(&mut h, c, true);
    for k in 1..=4 {
        h.event(Event::PointerMoved(c + egui::vec2(10.0 * k as f32, 0.0)));
        h.step();
    }
    press(&mut h, c + egui::vec2(40.0, 0.0), false);
    h.step();
    let r2 = image_meshes(&mut h)[0];
    assert!(
        r2.center().x > r1.center().x + 20.0,
        "panned: {r1:?} -> {r2:?}"
    );
    let d = c + egui::vec2(40.0, 0.0);
    for _ in 0..2 {
        press(&mut h, d, true);
        press(&mut h, d, false);
    }
    h.step();
    let r3 = image_meshes(&mut h)[0];
    assert!(
        (r3.width() - r0.width()).abs() < 1.0 && (r3.center() - r0.center()).length() < 1.0,
        "reset: {r0:?} vs {r3:?}"
    );
}

const HTML_NOTE: &str = "<details>\n<summary>More info</summary>\n\nHidden **body**\n\nsecond hidden\n\n</details>\n\n<details open><summary>Open one</summary>\nVisible body\n</details>\n\n<ul>\n<li>html item</li>\n<li>second <b>item</b></li>\n</ul>\n\n<ol start=\"5\"><li>five</li><li>six</li></ol>\n\n<table>\n<tr><th>Name</th><th align=\"right\">Qty</th></tr>\n<tr><td>Apple</td><td align=\"right\">3</td></tr>\n</table>\n\n<p align=\"center\">centered text</p>\n\n<p align=\"right\">right text</p>\n\nText <span style=\"color:#e04040\">red</span> <font color=\"green\">green</font> <small>small print</small> <abbr title=\"HyperText Markup Language\">HTML</abbr> and <q>a quote</q>.\n\n<table>\n<caption>Spans</caption>\n<tr><th colspan=\"2\">Both columns</th><th>C</th></tr>\n<tr><td rowspan=\"2\">two rows</td><td>1</td><td>2</td></tr>\n<tr><td>3</td><td>4</td></tr>\n</table>\n";

#[test]
fn inline_html_details_lists_tables_align_and_styles() {
    use egui::{Event, Modifiers, PointerButton};
    let fx = Fx::new();
    let mut h = open(&fx, "Html.md", HTML_NOTE);
    shot(&mut h, "p5-html-closed");
    let body_h = |h: &mut H| rects(h)[1].height();
    assert!(body_h(&mut h) < 1.0, "closed details hide their body");
    let r0 = rects(&mut h)[0];
    let at = egui::pos2(r0.min.x + 20.0, r0.min.y + 6.0);
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    assert!(body_h(&mut h) > 5.0, "a click on the summary opens it");
    shot(&mut h, "p5-html-open");
}

#[test]
fn html_items_on_one_line_copy_on_their_own_lines_and_carry_the_caret() {
    use egui::{Event, Modifiers, PointerButton};
    let fx = Fx::new();
    let text = "<ul><li>One</li><li>Two</li></ul>\n";
    let mut h = open(&fx, "OneLine.md", text);
    let r = rects(&mut h);
    let (from, to) = (
        egui::pos2(r[0].min.x + 26.0, r[0].center().y),
        egui::pos2(r[1].min.x + 60.0, r[1].center().y),
    );
    h.event(Event::PointerMoved(from));
    h.step();
    let press = |h: &mut H, pos, pressed| {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    };
    press(&mut h, from, true);
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.step();
    }
    press(&mut h, to, false);
    h.event(Event::Copy);
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .expect("copy");
    assert_eq!(copied, "- One\n- Two");
    h.state_mut().app().state.config.preview_show_caret = true;
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    for (word, blk) in [("One", 0), ("Two", 1)] {
        let at = text.find(word).expect(word) + 1;
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(at..at);
        }
        settle(&mut h);
        let r = rects(&mut h)[blk];
        let c = h
            .state_mut()
            .app()
            .state
            .ui
            .md_preview
            .hits
            .iter()
            .find(|(_, l)| l == "preview-caret")
            .map(|(r, _)| *r)
            .expect("a caret in the preview");
        assert!(
            r.expand(1.0).contains(c.center()),
            "caret in {word}: {c:?} not in {r:?}"
        );
    }
}

fn text_rows(h: &mut H) -> Vec<egui::Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<egui::Rect>) {
        match s {
            egui::Shape::Text(t) => {
                for r in &t.galley.rows {
                    if r.row.glyphs.iter().any(|g| !g.chr.is_whitespace()) {
                        out.push(r.rect().translate(t.pos.to_vec2()));
                    }
                }
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut v = Vec::new();
    h.output()
        .shapes
        .iter()
        .for_each(|c| walk(&c.shape, &mut v));
    v
}

#[test]
fn aligned_html_centres_every_wrapped_row_and_whole_boxes() {
    let fx = Fx::new();
    let long = "word ".repeat(60);
    let note = format!(
        "<p align=\"center\">{long}end</p>\n\n<div align=\"right\">\n\n```\ncode\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n</div>\n"
    );
    let mut h = open(&fx, "Align.md", &note);
    shot(&mut h, "p5-html-align");
    let r = rects(&mut h);
    let rows = text_rows(&mut h);
    let inside = |b: egui::Rect| -> Vec<egui::Rect> {
        rows.iter()
            .copied()
            .filter(|x| b.contains(x.center()))
            .collect()
    };
    let para = inside(r[0]);
    assert!(para.len() >= 2, "the paragraph wraps: {para:?}");
    let mid = r[0].center().x;
    let spread = para
        .iter()
        .map(|x| (x.center().x - mid).abs())
        .fold(0.0f32, f32::max);
    assert!(spread < 4.0, "each row is centred on {mid}: {para:?}");
    for (k, what) in [(1, "code"), (2, "table")] {
        let xs = inside(r[k]);
        let right = xs.iter().map(|x| x.max.x).fold(0.0f32, f32::max);
        assert!(
            !xs.is_empty() && right > r[k].max.x - 40.0,
            "the {what} box sits at the right edge: {xs:?} in {:?}",
            r[k]
        );
    }
}
