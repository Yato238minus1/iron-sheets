use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Rect, pos2};
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets::settings;
use iron_sheets_core::config::{ThemePref, ViewMode};

type H = Harness<'static, Slot>;

const NOTE: &str =
    "Body Hxy text\nsecond line\n\n$$\nH x y = sum_(i=1)^n i\n$$\n\ninline $H x y$ here\n";

fn open(theme: ThemePref) -> (Fx, H) {
    open_at(theme, 1.0, 1.0)
}

fn open_at(theme: ThemePref, native: f32, zoom: f32) -> (Fx, H) {
    let fx = Fx::new();
    let p = fx.notes().join("Look.md");
    std::fs::write(&p, NOTE).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = theme;
    o.config.ui_zoom = zoom;
    let mut h = harness_dt(o, 0.05);
    h.input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(native);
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
    for _ in 0..800 {
        h.step();
        if h.state_mut().app().state.ui.md_preview.textures_painted >= 2 {
            settle(&mut h);
            return (fx, h);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("math never rendered");
}

fn block_rect(h: &mut H, i: usize) -> Rect {
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .block_rects
        .iter()
        .find(|(k, _)| *k == i)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("block {i} not painted"))
}

fn images(h: &mut H) -> Vec<(Rect, [usize; 2])> {
    fn walk(s: &egui::Shape, out: &mut Vec<(Rect, egui::TextureId)>) {
        match s {
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                out.push((m.calc_bounds(), m.texture_id))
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
    let tm = h.ctx.tex_manager();
    let tm = tm.read();
    v.into_iter()
        .filter_map(|(r, id)| Some((r, tm.meta(id)?.resolution)))
        .collect()
}

fn ink(img: &image::RgbaImage, r: Rect, ppp: f32, text: egui::Color32) -> (f32, f32) {
    let r = Rect::from_min_max(
        (r.min.to_vec2() * ppp).to_pos2(),
        (r.max.to_vec2() * ppp).to_pos2(),
    );
    let lum = |p: [u8; 3]| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
    let bg = img.get_pixel(r.min.x as u32, r.min.y as u32).0;
    let (lb, lt) = (
        lum([bg[0], bg[1], bg[2]]),
        lum([text.r(), text.g(), text.b()]),
    );
    let (mut sum, mut n, mut full) = (0.0, 0usize, 0usize);
    for y in r.min.y as u32..r.max.y as u32 {
        for x in r.min.x as u32..r.max.x as u32 {
            let p = img.get_pixel(x, y).0;
            let c = (lum([p[0], p[1], p[2]]) - lb) / (lt - lb);
            if c > 0.1 {
                sum += c.min(1.0);
                n += 1;
                full += (c >= 0.9) as usize;
            }
        }
    }
    assert!(n > 20, "no ink in {r:?}");
    (sum / n as f32, full as f32 / n as f32)
}

fn render(h: &mut H, name: &str) -> image::RgbaImage {
    let p = shot(h, name);
    image::open(p).expect("png").to_rgba8()
}

#[test]
fn math_is_pixel_aligned_and_as_heavy_as_the_text() {
    for (theme, native, zoom, name) in [
        (ThemePref::Dark, 1.0, 1.0, "look_dark"),
        (ThemePref::Light, 1.0, 1.0, "look_light"),
        (ThemePref::Dark, 1.595, 1.0, "look_dark_1595"),
        (ThemePref::Light, 1.45, 1.1, "look_light_145_zoom"),
    ] {
        let (_fx, mut h) = open_at(theme, native, zoom);
        let ppp = h.ctx.pixels_per_point();
        assert!((ppp - native * zoom).abs() < 1e-3, "{name}: ppp {ppp}");
        let one_to_one = |r: &Rect, size: &[usize; 2]| {
            let px = |v: f32| v * ppp;
            (px(r.min.x) - px(r.min.x).round()).abs() < 1e-3
                && (px(r.min.y) - px(r.min.y).round()).abs() < 1e-3
                && (px(r.width()) - size[0] as f32).abs() < 1e-3
                && (px(r.height()) - size[1] as f32).abs() < 1e-3
        };
        for _ in 0..400 {
            if images(&mut h).iter().all(|(r, s)| one_to_one(r, s)) {
                break;
            }
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let imgs = images(&mut h);
        assert_eq!(imgs.len(), 2, "{imgs:?}");
        let text = h.state_mut().app().state.ui.theme.preview.text;
        let img = render(&mut h, name);
        let body = ink(&img, block_rect(&mut h, 0), ppp, text);
        let math = ink(&img, imgs[0].0.expand(1.0), ppp, text);
        eprintln!(
            "{name} (ppp {ppp}): body text (mean, full) {body:?}, display math {math:?}, rect {:?}",
            imgs[0].0
        );
        for (r, size) in &imgs {
            assert!(
                one_to_one(r, size),
                "{name}: {r:?} not on the pixel grid or not 1:1 for {size:?}"
            );
        }
        assert!(
            math.0 > body.0 - 0.12,
            "{name}: math lighter than text: {math:?} vs {body:?}"
        );
    }
}

#[test]
fn soft_breaks_show_as_line_breaks_unless_commonmark() {
    let (_fx, mut h) = open(ThemePref::Light);
    let two = block_rect(&mut h, 0).height();
    {
        let st = &mut h.state_mut().app().state;
        st.config.preview_soft_breaks = false;
        settings::apply(st, false);
    }
    settle(&mut h);
    let one = block_rect(&mut h, 0).height();
    shot(&mut h, "look_cm");
    assert!(
        two > one * 1.6,
        "line break as typed: {two} vs one line {one}"
    );
    let r = block_rect(&mut h, 0);
    let (a, b) = (
        pos2(r.min.x + 1.0, r.center().y),
        pos2(r.max.x - 1.0, r.center().y),
    );
    h.event(Event::PointerMoved(a));
    h.step();
    h.event(Event::PointerButton {
        pos: a,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=4 {
        h.event(Event::PointerMoved(a + (b - a) * (k as f32 / 4.0)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: b,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    assert_eq!(
        copied(&mut h).as_deref(),
        Some("Body Hxy text\nsecond line")
    );
}

#[test]
fn double_click_selects_a_display_formula_and_highlights_its_glyphs() {
    let (_fx, mut h) = open(ThemePref::Light);
    let r = block_rect(&mut h, 1);
    let p = pos2(r.center().x, r.min.y + 4.0);
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false, true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.step();
    shot(&mut h, "look_math_sel");
    let sel = h.ctx.global_style().visuals.selection.bg_fill;
    let glyphs = h.output().shapes.iter().filter(|c| matches!(&c.shape, egui::Shape::Rect(s) if s.fill == sel && r.contains_rect(s.rect))).count();
    assert!(glyphs >= 5, "selected glyphs are highlighted: {glyphs}");
    assert_eq!(copied(&mut h).as_deref(), Some("$$H x y = sum_(i=1)^n i$$"));
}

fn copied(h: &mut H) -> Option<String> {
    h.event(Event::Copy);
    h.step();
    h.output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
}

#[cfg(feature = "font-lilex")]
#[test]
#[ignore]
fn perf_literal_code_block_layout() {
    let line = "+-----+=====+::::+ |--->| <==> ~~~ ##### //// ****\n";
    for lines in [150, 2000] {
        let fx = Fx::new();
        let p = fx.notes().join("Art.md");
        std::fs::write(&p, format!("```\n{}```\n", line.repeat(lines))).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.editor_font = "lilex".into();
        let mut h = harness_dt(o, 0.05);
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
        for round in 0..3 {
            for in_code in [true, false] {
                {
                    let st = &mut h.state_mut().app().state;
                    st.config.ligatures_in_code = in_code;
                    settings::apply(st, false);
                }
                let t = std::time::Instant::now();
                h.step();
                let ms = t.elapsed().as_secs_f64() * 1e3;
                settle(&mut h);
                eprintln!(
                    "{lines} lines, round {round}: {} frame {ms:.1} ms",
                    if in_code { "ligating" } else { "literal" }
                );
            }
        }
    }
}
