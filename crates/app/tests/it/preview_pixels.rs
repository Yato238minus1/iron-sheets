use crate::common::*;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::path::Path;

type H = egui_kittest::Harness<'static, Slot>;

fn prev(h: &mut H) -> &mut iron_sheets::preview::markdown::MarkdownPreview {
    &mut h.state_mut().app().state.ui.md_preview
}

fn laid(h: &mut H) {
    settle(h);
    for _ in wait_frames() {
        if prev(h).unlaid == 0 && !prev(h).block_rects.is_empty() {
            break;
        }
        h.step();
    }
    settle(h);
}

fn open(fx: &Fx, text: &str, ppp: f32, font: f32, top_space: f32) -> H {
    let p = fx.notes().join("Bars.md");
    std::fs::write(&p, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.preview_font_size = font;
    o.config.top_space = top_space;
    o.config.ui_zoom = ppp;
    let mut h = harness(o);
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    let st = &mut h.state_mut().app().state;
    st.indexer.wait_idle(std::time::Duration::from_secs(30));
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    laid(&mut h);
    wait_background_idle(&mut h);
    assert_eq!(h.ctx.pixels_per_point(), ppp);
    h
}

const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

#[test]
fn bars_and_tints_have_no_seam_between_two_paragraphs() {
    let mut seams = Vec::new();
    for (name, note) in [
        ("quote", "> aaa\n>\n> aaa\n\n"),
        ("callout", "> [!note]\n> aaa\n>\n> aaa\n\n"),
        ("nested", "> > aaa\n> >\n> > aaa\n\n"),
        (
            "callout in a quote",
            "> > [!tip]\n> > aaa\n> >\n> > aaa\n\n",
        ),
        ("callout in a list", "- > [!tip]\n  > aaa\n  >\n  > aaa\n\n"),
    ] {
        let text: String = (1..=6)
            .map(|n| format!("{} a\n\n{note}", "#".repeat(n)))
            .collect();
        for ppp in SCALES {
            for font in [14.0, 15.0, 17.0] {
                let fx = Fx::new();
                let mut h = open(&fx, &text, ppp, font, 0.0);
                let rects = prev(&mut h).block_rects.clone();
                let img = h.render().expect("render");
                let mut pairs = 0;
                for (a, b) in rects.windows(2).map(|w| (w[0].1, w[1].1)) {
                    let gap = b.top() - a.bottom();
                    let (y0, y1) = (
                        ((a.bottom() - 2.0) * ppp) as u32,
                        ((b.top() + 2.0) * ppp) as u32,
                    );
                    if gap <= 0.0 || y1 as f32 > img.height() as f32 - 100.0 * ppp {
                        continue;
                    }
                    let x = |v: f32| (v * ppp) as u32;
                    let inside =
                        (x(a.left() + 1.0)..x(a.right() - 1.0).min(img.width())).filter(|&x| {
                            *img.get_pixel(x, y0) == *img.get_pixel(x, y1)
                                && *img.get_pixel(x, y0) != *img.get_pixel(1, y0)
                        });
                    let tinted: Vec<u32> = inside.collect();
                    if tinted.is_empty() {
                        continue;
                    }
                    pairs += 1;
                    let broken = |y: &u32| {
                        tinted
                            .iter()
                            .any(|&x| img.get_pixel(x, *y) != img.get_pixel(x, y0))
                    };
                    if let Some(y) = (y0..=y1).find(broken) {
                        seams.push(format!(
                            "{name}, scale {ppp}, font {font}: row {y} in {y0}..{y1}"
                        ));
                    }
                }
                assert!(pairs > 0, "{name}: nothing compared");
            }
        }
    }
    assert!(
        seams.is_empty(),
        "{} seams:\n{}",
        seams.len(),
        seams.join("\n")
    );
}

#[test]
fn the_bar_of_a_quote_in_an_embedded_note_has_no_seam() {
    for ppp in SCALES {
        for font in [14.0, 15.0, 17.0] {
            let fx = Fx::new();
            std::fs::write(fx.notes().join("In.md"), "a\n\n> aaa\n>\n> aaa\n>\n> aaa\n")
                .expect("write");
            let mut h = open(&fx, "a\n\n![[In]]\n", ppp, font, 0.0);
            let bar = h.state_mut().app().state.ui.theme.preview.quote_bar;
            let mut on: Vec<(u32, u32)> = Vec::new();
            wait_until(&mut h, "the embedded quote", |h| {
                let img = h.render().expect("render");
                on = img
                    .enumerate_pixels()
                    .filter(|(.., p)| p.0 == bar.to_array())
                    .map(|(x, y, _)| (x, y))
                    .collect();
                !on.is_empty()
            });
            let x = on.iter().map(|p| p.0).min().expect("a bar") + 1;
            let ys: Vec<u32> = on.iter().filter(|p| p.0 == x).map(|p| p.1).collect();
            let (y0, y1) = (ys[0], ys[ys.len() - 1]);
            assert!(y1 - y0 > 40, "{y0} {y1}");
            assert_eq!(
                ys.len() as u32,
                y1 - y0 + 1,
                "scale {ppp}, font {font}: a row is missing"
            );
        }
    }
}

fn off_the_pixels(h: &mut H, p: &Path, ppp: f32) -> Vec<f32> {
    let tops = prev(h).tops_of(p).expect("tops");
    assert!(tops.len() > 20);
    let px = tops.iter().map(|t| t * ppp);
    px.filter(|t| (t - t.round()).abs() > 0.01).collect()
}

#[test]
fn every_block_starts_on_a_whole_pixel_at_every_scale() {
    let text: String = (1..=30)
        .map(|n| format!("{} a\n\nb\n\n> c\n\n", "#".repeat(n % 6 + 1)))
        .collect();
    for ppp in SCALES {
        let fx = Fx::new();
        let p = fx.notes().join("Bars.md");
        let mut h = open(&fx, &text, ppp, 15.0, 0.13);
        assert_eq!(off_the_pixels(&mut h, &p, ppp), [0.0f32; 0], "scale {ppp}");
        let size = h.ctx.content_rect().size();
        for less in [37.0, 74.0, 111.0] {
            h.set_size(egui::vec2(size.x, size.y - less));
            h.step();
            h.step();
            assert_eq!(
                off_the_pixels(&mut h, &p, ppp),
                [0.0f32; 0],
                "scale {ppp}, {less} lower"
            );
        }
    }
}
