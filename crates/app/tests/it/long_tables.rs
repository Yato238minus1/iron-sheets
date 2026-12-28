use crate::common::*;
use iron_sheets::command::Command;
use iron_sheets_core::config::{ThemePref, ViewMode};
use std::time::Duration;

type H = egui_kittest::Harness<'static, Slot>;

fn open(fx: &Fx, text: &str, set: impl Fn(&mut iron_sheets_core::config::AppConfig)) -> H {
    let path = fx.notes().join("T.md");
    std::fs::write(&path, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.default_view = ViewMode::Preview;
    set(&mut o.config);
    let mut h = harness(o);
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    let st = &mut h.state_mut().app().state;
    st.indexer.wait_idle(Duration::from_secs(10));
    st.commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    wait_background_idle(&mut h);
    settle(&mut h);
    h
}

fn hits(h: &mut H, kind: &str) -> usize {
    let hits = &h.state_mut().app().state.ui.md_preview.hits;
    hits.iter().filter(|(_, k)| k == kind).count()
}

fn step(h: &mut H) {
    h.step();
    std::thread::sleep(Duration::from_millis(5));
}

#[test]
fn pictures_in_table_rows_are_there_when_the_wheel_brings_them_into_view() {
    let fx = Fx::new();
    let mut text = "Text above the table.\n\n".repeat(30) + "| n | picture |\n|-|-|\n";
    for i in 0..60_u8 {
        image::RgbImage::from_pixel(900, 600, image::Rgb([4 * i, 90, 200]))
            .save(fx.notes().join(format!("p{i}.png")))
            .expect("png");
        text.push_str(&format!("| {i} | ![[p{i}.png]] |\n"));
    }
    let mut h = open(&fx, &text, |_| {});
    h.event(egui::Event::PointerMoved(egui::pos2(700.0, 400.0)));
    let mut seen = 0;
    for k in 0..60 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        for _ in 0..12 {
            step(&mut h);
            assert_eq!(hits(&mut h, "slot-blank"), 0, "wheel step {k}");
            seen += hits(&mut h, "slot");
        }
    }
    assert!(seen > 500, "pictures were on screen: {seen}");
    let made = h.state_mut().app().state.ui.md_preview.images_started();
    assert!((10..45).contains(&made), "not all pictures at once: {made}");
    let tab = h.state_mut().app().state.tabs.active_tab_mut();
    tab.expect("tab").preview_scroll.force = Some(11_000.0);
    h.step();
    h.step();
    assert!(hits(&mut h, "slot-blank") > 0, "far away: a placeholder");
    shot(&mut h, "long_table_picture_placeholder");
    for _ in wait_frames() {
        step(&mut h);
        if hits(&mut h, "slot-blank") == 0 {
            break;
        }
    }
    assert!(hits(&mut h, "slot-blank") == 0 && hits(&mut h, "slot") > 0);
}

#[test]
fn a_link_written_into_a_cell_while_the_index_is_busy_is_marked_missing_later() {
    let fx = Fx::new();
    let mut h = open(&fx, "| a | b |\n|-|-|\n| one | two |\n\nword\n", |_| {});
    let index = h.state_mut().app().state.indexer.index();
    let edit = |h: &mut H, word: &str, new: &str| {
        let st = &mut h.state_mut().app().state;
        let path = st.tabs.active_path().expect("path").to_path_buf();
        let at = st.docs.get(&path).and_then(|d| d.text.find(word));
        let at = at.expect("the word");
        st.commands.push(Command::ApplyEdit {
            path,
            range: at..at + word.len(),
            insert: new.into(),
            select: None,
        });
    };
    let links = |h: &mut H| {
        let hits = &h.state_mut().app().state.ui.md_preview.hits;
        let links = hits.iter().filter_map(|(_, k)| k.strip_prefix("link:"));
        links.map(str::to_string).collect::<Vec<_>>()
    };
    {
        let _busy = index.write();
        edit(&mut h, "word", "[[Lost]]");
        edit(&mut h, "one", "[[Gone]]");
        for _ in 0..5 {
            h.step();
        }
        assert_eq!(links(&mut h), ["Gone", "Lost"], "not known yet");
    }
    edit(&mut h, "two", "2");
    settle(&mut h);
    wait_background_idle(&mut h);
    settle(&mut h);
    assert_eq!(links(&mut h), ["Gone (not found)", "Lost (not found)"]);
}

#[test]
fn a_table_after_a_change_of_the_settings_looks_like_after_a_fresh_start() {
    let mut text = String::from("| Name | **Remark** | `code` |\n|-|:-:|-:|\n");
    for i in 0..20 {
        text.push_str(&format!(
            "| Name {i} | some *words* about [[Ideas]] | `x{i}` and <kbd>K</kbd> |\n"
        ));
    }
    let table = |h: &mut H| {
        settle(h);
        wait_background_idle(h);
        settle(h);
        let rects = &h.state_mut().app().state.ui.md_preview.block_rects;
        let r = rects.first().expect("the table").1 * h.ctx.pixels_per_point();
        let img = h.render().expect("render");
        let (x, y) = (r.min.x as u32, r.min.y as u32);
        let w = (r.width() as u32).min(img.width() - x);
        let hh = (r.height() as u32).min(img.height() - 40 - y);
        image::imageops::crop_imm(&img, x, y, w, hh).to_image()
    };
    let (dark, light) = (ThemePref::Dark, ThemePref::Light);
    let steps = [
        (light, 15.0, 1.0),
        (light, 19.0, 1.0),
        (dark, 19.0, 1.0),
        (dark, 13.0, 1.0),
        (dark, 13.0, 1.5),
    ];
    let fx = Fx::new();
    let mut h = open(&fx, &text, |c| c.theme = dark);
    for (theme, size, zoom) in steps {
        let set = |c: &mut iron_sheets_core::config::AppConfig| {
            (c.theme, c.preview_font_size, c.ui_zoom) = (theme, size, zoom);
        };
        set(&mut h.state_mut().app().state.config);
        let changed = table(&mut h);
        let fx = Fx::new();
        let fresh = table(&mut open(&fx, &text, set));
        assert_eq!(changed.dimensions(), fresh.dimensions());
        let pairs = changed.pixels().zip(fresh.pixels());
        let off = pairs.map(|(a, b)| (0..4).map(|k| a[k].abs_diff(b[k])).max());
        let off: Vec<_> = off.flatten().filter(|d| *d > 0).collect();
        println!("{theme:?} {size} {zoom}: off by {off:?}");
        let wrong = off.iter().filter(|d| **d > 1).count();
        assert_eq!(wrong, 0, "{theme:?} {size} {zoom}");
    }
}

#[test]
fn a_broken_picture_in_an_embedded_note_does_not_look_like_loading() {
    let fx = Fx::new();
    let bad = fx.notes().join("bad.png");
    image::RgbImage::new(300, 200).save(&bad).expect("png");
    let whole = std::fs::read(&bad).expect("read");
    std::fs::write(&bad, &whole[..whole.len() / 2]).expect("write");
    std::fs::write(fx.notes().join("E.md"), "see ![](bad.png) here\n").expect("write");
    let mut h = open(&fx, "![[E]]\n", |_| {});
    for _ in 0..40 {
        step(&mut h);
    }
    assert_eq!(hits(&mut h, "slot-blank"), 0);
}
