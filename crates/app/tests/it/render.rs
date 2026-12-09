use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::{ThemePref, ViewMode};
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn ready(fx: &Fx, theme: ThemePref, zoom: f32) -> H {
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.theme = theme;
    o.config.ui_zoom = zoom;
    let mut h = harness(o);
    let t = Instant::now();
    while st(&mut h).indexer.index().read().len() < 8 {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(10), "index timeout");
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut h);
    h
}

fn open_split(h: &mut H, p: PathBuf) {
    open_split_wait(h, p, 20)
}

fn open_split_wait(h: &mut H, p: PathBuf, wait: usize) {
    st(h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    settle(h);
    st(h).commands.push(Command::SetViewMode(ViewMode::Split));
    settle(h);
    for _ in 0..wait {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

const NOTE: &str = "# Theme check\n\nSome **bold** and *italic* text with `code` and a [[Ideas]] link.\n\n- item one\n- [ ] task\n\n> a quote\n\n```rust\nfn main() {}\n```\n\nInline math $a^2 + b^2 = c^2$ here.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";

fn diff_fraction(a: &image::RgbaImage, b: &image::RgbaImage) -> f64 {
    assert_eq!(a.dimensions(), b.dimensions());
    let (w, hgt) = a.dimensions();
    let mut n = 0u64;
    let mut total = 0u64;
    for y in 76..hgt.min(684) {
        for x in 270..w {
            total += 1;
            let (p, q) = (a.get_pixel(x, y).0, b.get_pixel(x, y).0);
            if p.iter()
                .zip(q.iter())
                .any(|(u, v)| (*u as i32 - *v as i32).abs() > 24)
            {
                n += 1;
            }
        }
    }
    n as f64 / total as f64
}

fn note_path(fx: &Fx) -> PathBuf {
    let p = fx.notes().join("ThemeCheck.md");
    std::fs::write(&p, NOTE).expect("write");
    p
}

fn render(h: &mut H, name: &str) -> image::RgbaImage {
    for _ in 0..3 {
        h.step();
    }
    shot(h, name);
    h.render().expect("render")
}

#[test]
fn theme_switch_matches_fresh_start() {
    for (from, to, tag) in [
        (ThemePref::Dark, ThemePref::Light, "dark-to-light"),
        (ThemePref::Light, ThemePref::Dark, "light-to-dark"),
    ] {
        let fx = Fx::new();
        let p = note_path(&fx);
        let mut fresh = ready(&fx, to, 1.0);
        open_split(&mut fresh, p.clone());
        let reference = render(&mut fresh, &format!("render-theme-{tag}-fresh"));
        drop(fresh);

        let fx2 = Fx::new();
        let p2 = note_path(&fx2);
        let mut h = ready(&fx2, from, 1.0);
        open_split(&mut h, p2);
        render(&mut h, &format!("render-theme-{tag}-before"));
        st(&mut h).config.theme = to;
        for _ in 0..20 {
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        let switched = render(&mut h, &format!("render-theme-{tag}-switched"));
        let d = diff_fraction(&reference, &switched);
        eprintln!("{tag}: differing pixels vs fresh start: {:.4}%", d * 100.0);
        assert!(
            d < 0.001,
            "{tag}: switched theme differs from a fresh start in {:.3}% of pixels",
            d * 100.0
        );
        st(&mut h).config.theme = from;
        for _ in 0..20 {
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        let back = render(&mut h, &format!("render-theme-{tag}-back"));
        let mut fresh_from = ready(&fx2, from, 1.0);
        open_split(&mut fresh_from, p);
        let reference_from = render(&mut fresh_from, &format!("render-theme-{tag}-fresh-from"));
        let d = diff_fraction(&reference_from, &back);
        eprintln!(
            "{tag} back: differing pixels vs fresh start: {:.4}%",
            d * 100.0
        );
        assert!(
            d < 0.001,
            "{tag} back: differs from a fresh start in {:.3}% of pixels",
            d * 100.0
        );
    }
}

fn mixed_note(sections: usize) -> String {
    let mut s = String::new();
    for i in 0..sections {
        s.push_str(&format!("## Section {i}\n\n"));
        s.push_str(&format!("Paragraph {i}: Lorem ipsum dolor sit amet, **consectetur** adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat, with `code` and a [link](https://example.org).\n\n"));
        match i % 5 {
            0 => s.push_str("```rust\nfn main() {\n    println!(\"hello\");\n    let x = 1;\n    let y = 2;\n}\n```\n\n"),
            1 => s.push_str("- item one\n- item two with some more words in it\n  - nested\n- [ ] task\n\n"),
            2 => s.push_str("![pic](pic.png)\n\n"),
            3 => s.push_str("$$\\int_0^1 x^2 dx = \\frac{1}{3}$$\n\n| a | b | c |\n|---|---|---|\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n\n"),
            _ => s.push_str("> a quote that goes on\n> over two lines\n\n1. first\n2. second\n\n---\n\n"),
        }
    }
    s
}

struct Trace {
    frames: Vec<(f32, f32)>,
    maps: Vec<(
        iron_sheets::scrollsync::ScrollMap,
        iron_sheets::scrollsync::ScrollMap,
    )>,
    driven: usize,
    editor_map: iron_sheets::scrollsync::ScrollMap,
    preview_map: iron_sheets::scrollsync::ScrollMap,
}

fn tab_scrolls(h: &mut H) -> (f32, f32) {
    let t = st(h).tabs.active_tab().expect("tab");
    (t.editor_scroll.shown, t.preview_scroll.shown)
}

fn tab_maps(
    h: &mut H,
) -> (
    iron_sheets::scrollsync::ScrollMap,
    iron_sheets::scrollsync::ScrollMap,
) {
    let t = st(h).tabs.active_tab().expect("tab");
    (t.editor_scroll.map.clone(), t.preview_scroll.map.clone())
}

fn tall_note(sections: usize) -> String {
    let mut s = String::new();
    for i in 0..sections {
        s.push_str(&format!("## Part {i}\n\nA short paragraph {i} before the picture, long enough to wrap onto a second line in the narrow preview column of this test.\n\n![tall](tall.png)\n\nText after the picture.\n\n$$\\int_0^1 x^{i} dx = \\frac{{1}}{{{i}+1}}$$\n\nAnd more text.\n\n"));
    }
    s
}

fn scroll_trace_note(
    over_editor: bool,
    step: f32,
    frames: usize,
    from_top: bool,
    warm: bool,
    note: String,
) -> Trace {
    let fx = Fx::new();
    std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png"))
        .expect("copy image");
    let mut tall = image::RgbaImage::new(120, 300);
    for (x, y, px) in tall.enumerate_pixels_mut() {
        *px = image::Rgba([(x * 2) as u8, (y % 256) as u8, 90, 255]);
    }
    tall.save(fx.notes().join("tall.png")).expect("tall png");
    let p = fx.notes().join("Mixed.md");
    std::fs::write(&p, note).expect("write");
    let mut h = ready(&fx, ThemePref::Light, 1.0);
    open_split_wait(&mut h, p, 0);
    let t0 = Instant::now();
    loop {
        h.step();
        let shown = !tab_maps(&mut h).1.is_empty();
        let m = &st(&mut h).ui.md_preview;
        let (parsed, laid) = (shown && m.in_flight_parses() == 0, m.unlaid == 0);
        if parsed && (!warm || (laid && background_work(&mut h).is_empty())) {
            break;
        }
        if t0.elapsed() > Duration::from_secs(30) {
            let bw = background_work(&mut h);
            let m = &st(&mut h).ui.md_preview;
            panic!(
                "preview never got ready: in flight {}, unlaid {}, busy {bw:?}",
                m.in_flight_parses(),
                m.unlaid
            );
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..2 {
        h.step();
    }
    let pos = if over_editor {
        egui::pos2(450.0, 300.0)
    } else {
        egui::pos2(900.0, 300.0)
    };
    h.event(egui::Event::PointerMoved(pos));
    h.step();
    if !from_top {
        let mid = st(&mut h)
            .tabs
            .active_tab()
            .expect("tab")
            .editor_scroll
            .max_offset()
            / 2.0;
        st(&mut h)
            .tabs
            .active_tab_mut()
            .expect("tab")
            .editor_scroll
            .force = Some(mid);
        for _ in 0..30 {
            h.step();
        }
    }
    let mut frames_v = Vec::new();
    let mut maps = Vec::new();
    for _ in 0..frames {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -step),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
        frames_v.push(tab_scrolls(&mut h));
        maps.push(tab_maps(&mut h));
    }
    for _ in 0..30 {
        h.step();
        frames_v.push(tab_scrolls(&mut h));
        maps.push(tab_maps(&mut h));
    }
    let (em, pm) = tab_maps(&mut h);
    Trace {
        frames: frames_v,
        maps,
        driven: frames,
        editor_map: em,
        preview_map: pm,
    }
}

fn analyse(t: &Trace, driver_is_editor: bool) -> (f32, f32, f32) {
    let mut max_ratio = 0.0f32;
    let mut max_step = 0.0f32;
    let mut max_d2 = 0.0f32;
    let mut prev_follow_step = 0.0f32;
    let mut d2s = Vec::new();
    let moved = |m0: &iron_sheets::scrollsync::ScrollMap,
                 m1: &iron_sheets::scrollsync::ScrollMap,
                 o0: f32,
                 o1: f32| o1 - m1.y_for_line(m0.line_for_y(o0));
    let start = 3.min(t.frames.len());
    for (w, m) in t.frames[start..].windows(2).zip(t.maps[start..].windows(2)) {
        let ((e0, p0), (e1, p1)) = (&m[0], &m[1]);
        let (em, pm) = (moved(e0, e1, w[0].0, w[1].0), moved(p0, p1, w[0].1, w[1].1));
        let (dd, df) = if driver_is_editor { (em, pm) } else { (pm, em) };
        max_step = max_step.max(df.abs());
        if dd.abs() > 0.5 {
            max_ratio = max_ratio.max((df / dd).abs());
        }
        max_d2 = max_d2.max((df - prev_follow_step).abs());
        d2s.push((df - prev_follow_step).abs());
        prev_follow_step = df;
    }
    d2s.sort_by(f32::total_cmp);
    eprintln!(
        "   step change p50 {:.2}, p90 {:.2}, p99 {:.2}",
        d2s[d2s.len() / 2],
        d2s[d2s.len() * 9 / 10],
        d2s[d2s.len() * 99 / 100]
    );
    (max_ratio, max_step, max_d2)
}

fn lag(t: &Trace, driver_is_editor: bool) -> (f32, f32) {
    let mut max = 0.0f32;
    let mut sum = 0.0f32;
    let mut n = 0;
    for (f, (em, pm)) in t.frames[3..t.driven].iter().zip(&t.maps[3..]) {
        let (dm, fm) = if driver_is_editor { (em, pm) } else { (pm, em) };
        let (d, fo) = if driver_is_editor {
            (f.0, f.1)
        } else {
            (f.1, f.0)
        };
        let want = dm.y_for_line(fm.line_for_y(fo));
        let e = (d - want).abs();
        if e > 1.0 && std::env::var_os("TRACE").is_some() {
            eprintln!("   error {e:.1} px at driver offset {d:.1}");
        }
        max = max.max(e);
        sum += e;
        n += 1;
    }
    (max, sum / n.max(1) as f32)
}

fn rest_error(t: &Trace, driver_is_editor: bool) -> f32 {
    let (dm, fm) = if driver_is_editor {
        (&t.editor_map, &t.preview_map)
    } else {
        (&t.preview_map, &t.editor_map)
    };
    let f = t.frames.last().expect("frames");
    let (d, fo) = if driver_is_editor {
        (f.0, f.1)
    } else {
        (f.1, f.0)
    };
    (dm.y_for_line(fm.line_for_y(fo)) - d).abs()
}

#[test]
fn scroll_sync_smoothness_report() {
    for (name, over_editor, warm, tall, sections) in [
        ("editor drives preview (warm)", true, true, false, 60),
        (
            "editor drives preview (cold, 800 sections)",
            true,
            false,
            false,
            800,
        ),
        ("preview drives editor (warm)", false, true, false, 60),
        ("tall blocks: editor drives preview", true, true, true, 40),
        ("tall blocks: preview drives editor", false, true, true, 40),
    ] {
        let t = scroll_trace_note(
            over_editor,
            6.0,
            500,
            false,
            warm,
            if tall {
                tall_note(sections)
            } else {
                mixed_note(sections)
            },
        );
        let (ratio, step, d2) = analyse(&t, over_editor);
        let (e, p) = *t.frames.last().expect("frames");
        let moved = (t.frames[0].0 - e).abs().max((t.frames[0].1 - p).abs());
        eprintln!(
            "{name}: max follower/driver step ratio {ratio:.2}, max follower step {step:.1} px, max step change {d2:.1} px (moved {moved:.0} px)"
        );
        {
            let off = |f: &(f32, f32)| if over_editor { (f.0, f.1) } else { (f.1, f.0) };
            let mut worst = (0.0f32, 0usize);
            for (i, w) in t.frames.windows(2).enumerate().skip(3) {
                let d = (off(&w[1]).1 - off(&w[0]).1).abs();
                if d > worst.0 {
                    worst = (d, i);
                }
            }
            let f = off(&t.frames[worst.1]);
            let line = if over_editor {
                t.editor_map.line_for_y(f.0)
            } else {
                t.preview_map.line_for_y(f.0)
            };
            eprintln!(
                "{name}: worst follower step {:.1} px at frame {} (source line {line:.1})",
                worst.0, worst.1
            );
        }
        let (lmax, lmean) = lag(&t, over_editor);
        eprintln!(
            "{name}: follower position error vs driver: max {lmax:.1} px, mean {lmean:.1} px, at rest {:.1} px",
            rest_error(&t, over_editor)
        );
        if std::env::var_os("SOFT").is_some() {
            continue;
        }
        if over_editor {
            let allowed = if warm { 1.0 } else { 100.0 };
            assert!(lmax <= allowed, "{name}: preview position error {lmax} px");
            assert!(
                rest_error(&t, over_editor) < 1.0,
                "{name}: preview rests off its target"
            );
            assert!(
                ratio < 25.0,
                "{name}: preview jumped {ratio}x the editor step"
            );
        } else {
            assert!(
                ratio < 4.0,
                "{name}: editor jumped {ratio}x the preview step"
            );
            assert!(
                lmax <= 3.0 && lmean < 0.5,
                "{name}: editor position error max {lmax} px, mean {lmean} px"
            );
        }
        if std::env::var_os("TRACE").is_some() {
            for (i, f) in t.frames.iter().enumerate() {
                eprintln!("{i} {:.1} {:.1}", f.0, f.1);
            }
        }
    }
}

fn caret_y(h: &mut H) -> (f32, f32, f32) {
    let t = st(h).tabs.active_tab().expect("tab");
    let e = &t.editor_scroll;
    (
        e.offset + e.anchor.unwrap_or(0.0),
        e.viewport_h,
        t.preview_scroll.viewport_h,
    )
}

fn typing_trace(align: iron_sheets_core::config::SyncAlign) -> (Trace, Vec<(f32, f32, f32)>) {
    let fx = Fx::new();
    std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png"))
        .expect("copy image");
    let p = fx.notes().join("Typing.md");
    std::fs::write(&p, mixed_note(60)).expect("write");
    let mut h = ready(&fx, ThemePref::Light, 1.0);
    st(&mut h).config.sync_align = align;
    open_split_wait(&mut h, p.clone(), 0);
    let t0 = Instant::now();
    while tab_maps(&mut h).1.is_empty() || !background_work(&mut h).is_empty() {
        h.step();
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "preview never got ready"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let text = st(&mut h).docs.get(&p).expect("doc").text.clone();
    let at = text.find("## Section 20").expect("section") - 2;
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(at..at);
    for _ in 0..30 {
        h.step();
    }
    let (e, vh) = {
        let t = st(&mut h).tabs.active_tab().expect("tab");
        (
            t.editor_scroll
                .map
                .y_for_line(text[..at].matches('\n').count() as f32),
            t.editor_scroll.viewport_h,
        )
    };
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .editor_scroll
        .force = Some(e - vh * 0.9);
    for _ in 0..30 {
        h.step();
    }
    h.get_by_role(egui::accesskit::Role::MultilineTextInput)
        .focus();
    h.step();
    let (mut frames, mut maps, mut carets) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..90 {
        if k < 60 {
            if k % 3 == 0 {
                h.key_press(egui::Key::Enter);
            }
            h.event(egui::Event::Text(format!("typed {k} ")));
        }
        h.step();
        frames.push(tab_scrolls(&mut h));
        maps.push(tab_maps(&mut h));
        carets.push(caret_y(&mut h));
    }
    let (em, pm) = tab_maps(&mut h);
    (
        Trace {
            frames,
            maps,
            driven: 60,
            editor_map: em,
            preview_map: pm,
        },
        carets,
    )
}

fn caret_error(t: &Trace, carets: &[(f32, f32, f32)], range: std::ops::Range<usize>) -> (f32, f32) {
    let mut v = Vec::new();
    for k in range {
        let ((e, p), (em, pm), (cy, evh, pvh)) = (t.frames[k], &t.maps[k], carets[k]);
        let line = em.line_for_y(cy);
        let want = (cy - e) / evh;
        let got = (pm.y_for_line(line) - p) / pvh;
        v.push(((want - got) * pvh).abs());
    }
    let max = v.iter().copied().fold(0.0, f32::max);
    (max, v.iter().sum::<f32>() / v.len().max(1) as f32)
}

#[test]
fn typing_sync_report() {
    use iron_sheets_core::config::SyncAlign;
    for align in [SyncAlign::Top, SyncAlign::Caret] {
        let (t, carets) = typing_trace(align);
        let (e0, e1) = (t.frames[0].0, t.frames[t.driven - 1].0);
        let n = t.frames.len();
        let ((lmax, lmean), rest) = match align {
            SyncAlign::Top => (lag(&t, true), rest_error(&t, true)),
            SyncAlign::Caret => (
                caret_error(&t, &carets, 3..t.driven),
                caret_error(&t, &carets, n - 1..n).0,
            ),
        };
        eprintln!(
            "typing, sync {align:?}: editor moved {:.0} px; preview position error max {lmax:.1} px, mean {lmean:.1} px, at rest {rest:.1} px",
            e1 - e0
        );
        if std::env::var_os("SOFT").is_some() {
            continue;
        }
        assert!(
            e1 - e0 > 100.0,
            "{align:?}: typing at the bottom scrolls the editor"
        );
        assert!(
            lmax <= 1.0,
            "{align:?}: preview lags the editor by {lmax} px while typing"
        );
        assert!(rest < 1.0, "{align:?}: preview rests off its target");
    }
}
