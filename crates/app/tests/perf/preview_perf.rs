use crate::common::*;
use egui::Event;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn big_note(mb: usize) -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < mb << 20 {
        s.push_str(&format!(
            "## Section {i}\n\nParagraph {i}: Lorem ipsum **dolor** sit amet, *consectetur* adipiscing [[Ideas]] and `code` with $x^{i}$ and a [link](https://example.org).\n\n- item one {i}\n- [ ] task {i}\n\n```rust\nfn main() {{ println!(\"{i}\"); }}\n```\n\n> quote {i} with a little more text\n\n| a | b |\n|---|---|\n| {i} | 2 |\n\n"
        ));
        i += 1;
    }
    s.push_str("THE END\n");
    s
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn frame(h: &mut H, events: Vec<Event>, width: f32) -> Duration {
    let ctx = h.ctx.clone();
    ctx.disable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 720.0),
        )),
        events,
        predicted_dt: 1.0 / 60.0,
        ..Default::default()
    };
    let slot = h.state_mut();
    let t = Instant::now();
    let mut out = ctx.run_ui(input, |ui| slot.app().frame(ui));
    let _ = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
    let d = t.elapsed();
    out.textures_delta.clear();
    ctx.enable_accesskit();
    d
}

fn med(mut v: Vec<Duration>) -> String {
    v.sort();
    format!(
        "med {:.2} p90 {:.2} max {:.2}",
        ms(v[v.len() / 2]),
        ms(v[v.len() * 9 / 10]),
        ms(v[v.len() - 1])
    )
}

fn settle_laid(h: &mut H) -> (usize, Duration) {
    let t = Instant::now();
    let mut n = 0;
    for _ in crate::common::wait_frames() {
        frame(h, vec![], 1100.0);
        n += 1;
        let a = &mut h.state_mut().app().state;
        if a.ui.md_preview.unlaid == 0 && a.ui.md_preview.laid_total > 0 {
            break;
        }
    }
    (n, t.elapsed())
}

fn measure(mb: usize, mode: ViewMode) {
    measure_text(&format!("{mb} MB"), &big_note(mb), mode);
}

fn html_note(mb: usize) -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < mb << 20 {
        s.push_str(&format!(
            "## Part {i}\n\n<p align=\"center\">Centred paragraph {i} that is long enough to wrap over more than one row of the preview, with <b>bold</b>, <span style=\"color:red\">colour</span> and <abbr title=\"t\">ABBR</abbr> inline.</p>\n\n<details>\n<summary>More {i}</summary>\n\nHidden text {i}\n\n</details>\n\n<ul><li>one {i}</li><li>two</li><li>three</li></ul>\n\n<table>\n<caption>Table {i}</caption>\n<tr><th colspan=\"2\">AB</th><th>C</th></tr>\n<tr><td rowspan=\"2\">x{i}</td><td>1</td><td>2</td></tr>\n<tr><td>3</td><td>4</td></tr>\n</table>\n\n<div align=\"right\">\n\n```\ncode {i}\n```\n\n</div>\n\n"
        ));
        i += 1;
    }
    s.push_str("THE END\n");
    s
}

#[test]
fn preview_html_heavy_note() {
    let text = html_note(1);
    let mut v: Vec<Duration> = (0..5)
        .map(|_| {
            let t = Instant::now();
            std::hint::black_box(iron_sheets::md::parse(&text));
            t.elapsed()
        })
        .collect();
    v.sort();
    eprintln!("[html 1 MB] md parse med {:.1} ms", ms(v[2]));
    measure_text("html 1 MB", &text, ViewMode::Preview);
}

fn measure_text(mb: &str, text: &str, mode: ViewMode) {
    let fx = Fx::new();
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(mode));
    for _ in 0..10 {
        frame(&mut h, vec![], 1100.0);
    }
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(mode));
    let t = Instant::now();
    let mut first = Duration::ZERO;
    for k in crate::common::wait_frames() {
        let d = frame(&mut h, vec![], 1100.0);
        if k < 3 {
            first += d;
        }
        if k >= 3
            && h.state_mut().app().state.ui.md_preview.frames_shown > 0
            && h.state_mut().app().state.ui.md_preview.parse_count > 0
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let first_view = t.elapsed();
    let (n, laid) = settle_laid(&mut h);
    let mut steady = Vec::new();
    for _ in 0..30 {
        steady.push(frame(&mut h, vec![], 1100.0));
    }
    frame(
        &mut h,
        vec![Event::PointerMoved(egui::pos2(900.0, 400.0))],
        1100.0,
    );
    let mut wheel = Vec::new();
    for _ in 0..60 {
        wheel.push(frame(
            &mut h,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -120.0),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
                source: egui::MouseWheelSource::Unknown,
            }],
            1100.0,
        ));
    }
    let mut jumps = Vec::new();
    for frac in [0.5f32, 0.999] {
        let tab = h
            .state_mut()
            .app()
            .state
            .tabs
            .active_tab_mut()
            .expect("tab");
        let total = tab.preview_scroll.content_h;
        tab.preview_scroll.force = Some(total * frac);
        let mut v = Vec::new();
        for _ in 0..4 {
            v.push(frame(&mut h, vec![], 1100.0));
            std::thread::sleep(Duration::from_millis(5));
        }
        jumps.push(format!(
            "{frac}: {}",
            v.iter()
                .map(|d| format!("{:.1}", ms(*d)))
                .collect::<Vec<_>>()
                .join("/")
        ));
    }
    let mid = text.len() / 2;
    let mid = (0..=mid)
        .rev()
        .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
        .unwrap_or(0);
    let mut edit = Vec::new();
    let mut after = Vec::new();
    for k in 0..10 {
        h.state_mut().app().state.commands.push(Command::ApplyEdit {
            path: p.clone(),
            range: mid + k..mid + k,
            insert: "a".into(),
            select: None,
        });
        edit.push(frame(&mut h, vec![], 1100.0));
        std::thread::sleep(Duration::from_millis(250));
        after.push(frame(&mut h, vec![], 1100.0));
        after.push(frame(&mut h, vec![], 1100.0));
    }
    let md = &h.state_mut().app().state.ui.md_preview;
    eprintln!(
        "[{mb} {mode:?}] first3frames {:.1} ms, to-first-parse {:.1} ms, full-lay {} frames/{:.0} ms (unlaid left {})",
        ms(first),
        ms(first_view),
        n,
        ms(laid),
        md.unlaid
    );
    eprintln!("[{mb} {mode:?}] steady {}", med(steady));
    eprintln!("[{mb} {mode:?}] wheel {}", med(wheel));
    eprintln!("[{mb} {mode:?}] jumps {}", jumps.join(" | "));
    eprintln!(
        "[{mb} {mode:?}] edit frame {}; after-edit frames {}",
        med(edit),
        med(after)
    );
}

#[test]
fn preview_1mb_preview() {
    measure(1, ViewMode::Preview);
}
#[test]
fn preview_1mb_split() {
    measure(1, ViewMode::Split);
}
#[test]
fn preview_5mb_preview() {
    measure(5, ViewMode::Preview);
}
#[test]
fn preview_5mb_split() {
    measure(5, ViewMode::Split);
}

fn timed_frame(h: &mut H, events: Vec<Event>, time: f64) -> Duration {
    let ctx = h.ctx.clone();
    ctx.disable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1100.0, 720.0),
        )),
        events,
        time: Some(time),
        predicted_dt: 1.0 / 60.0,
        ..Default::default()
    };
    let slot = h.state_mut();
    let t = Instant::now();
    let mut out = ctx.run_ui(input, |ui| slot.app().frame(ui));
    let _ = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
    let d = t.elapsed();
    out.textures_delta.clear();
    ctx.enable_accesskit();
    d
}

#[test]
fn preview_1mb_click_and_double_click_frames() {
    let fx = Fx::new();
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, big_note(1)).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    settle_laid(&mut h);
    let mut t = 100.0;
    let mut step = |h: &mut H, ev: Vec<Event>| {
        t += 1.0 / 60.0;
        timed_frame(h, ev, t)
    };
    for _ in 0..10 {
        step(&mut h, vec![]);
    }
    let md = &h.state_mut().app().state.ui.md_preview;
    let (_, r) = *md
        .block_rects
        .iter()
        .find(|(_, r)| r.top() > 200.0 && r.height() < 40.0)
        .expect("a short block");
    let at = egui::pos2(r.min.x + 3.0, r.center().y);
    let btn = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    step(&mut h, vec![Event::PointerMoved(at)]);
    let (mut idle, mut click, mut double, mut clear) = (vec![], vec![], vec![], vec![]);
    for _ in 0..15 {
        idle.push(step(&mut h, vec![]));
        click.push(step(&mut h, vec![btn(true)]) + step(&mut h, vec![btn(false)]));
        double.push(step(&mut h, vec![btn(true)]) + step(&mut h, vec![btn(false)]));
        for _ in 0..30 {
            step(&mut h, vec![]);
        }
        clear.push(step(&mut h, vec![btn(true)]) + step(&mut h, vec![btn(false)]));
        for _ in 0..30 {
            step(&mut h, vec![]);
        }
    }
    eprintln!(
        "[1 MB click] idle frame {}; click press+release {}; double-click press+release {}; clearing click {}",
        med(idle),
        med(click),
        med(double),
        med(clear)
    );
}

#[cfg(feature = "typst")]
fn para_note() -> String {
    let mut s = String::from("# Full width\n\n");
    for i in 0..6 {
        s.push_str(&format!("Paragraph {i}: Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat, duis aute irure dolor in reprehenderit.\n\n"));
    }
    s.push_str("| a | b |\n|---|---|\n| 1 | 2 |\n\n```\ncode block\n```\n");
    s
}

fn quiet(h: &mut H) -> bool {
    for _ in crate::common::wait_frames() {
        h.step();
        if !h
            .output()
            .viewport_output
            .values()
            .any(|v| v.repaint_delay == Duration::ZERO)
        {
            return true;
        }
    }
    false
}

#[cfg(feature = "typst")]
fn ink_span(img: &image::RgbaImage, x0: u32) -> (u32, u32) {
    let (w, hgt) = img.dimensions();
    let mut counts = std::collections::HashMap::new();
    for y in (140..520.min(hgt - 40)).step_by(2) {
        *counts.entry(*img.get_pixel(w / 2, y)).or_insert(0) += 1;
        *counts.entry(*img.get_pixel(w - 30, y)).or_insert(0) += 1;
    }
    let bg = counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(px, _)| px)
        .expect("pixels");
    let (mut lo, mut hi) = (w, 0);
    for y in (140..520.min(hgt - 40)).step_by(2) {
        for x in x0.max(24)..w - 24 {
            if img.get_pixel(x, y) != &bg {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
    }
    (lo, hi)
}

#[cfg(feature = "typst")]
#[test]
fn preview_full_width_option() {
    let fx = Fx::new();
    let p = fx.notes().join("Wide.md");
    std::fs::write(&p, para_note()).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(egui::vec2(1600.0, 720.0));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    h.state_mut().app().state.config.sidebar_visible = false;
    assert!(quiet(&mut h), "quiet after open");
    let narrow = shot(&mut h, "preview_capped_1600");
    let a = ink_span(&image::open(&narrow).expect("png").to_rgba8(), 0);
    h.state_mut().app().state.config.preview_full_width = true;
    let laid0 = h.state_mut().app().state.ui.md_preview.laid_total;
    assert!(quiet(&mut h), "quiet after the option changed");
    let laid1 = h.state_mut().app().state.ui.md_preview.laid_total;
    let wide = shot(&mut h, "preview_full_width_1600");
    let b = ink_span(&image::open(&wide).expect("png").to_rgba8(), 0);
    eprintln!(
        "ink span capped {a:?}, full width {b:?}; blocks laid by the switch: {}",
        laid1 - laid0
    );
    assert!(
        b.1 - b.0 > a.1 - a.0 + 300,
        "full width must be much wider: {a:?} vs {b:?}"
    );
    assert!(
        laid1 - laid0 < 20,
        "switching re-lays out once, not per frame"
    );
    let l = h.state_mut().app().state.ui.md_preview.laid_total;
    for _ in 0..10 {
        h.step();
    }
    assert_eq!(h.state_mut().app().state.ui.md_preview.laid_total, l);
    assert!(quiet(&mut h));
}

#[test]
fn preview_goes_quiet_after_big_note_and_edit() {
    let fx = Fx::new();
    let text = big_note(1);
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(60) {
        h.step();
        let m = &h.state_mut().app().state.ui.md_preview;
        if m.parse_count > 0 && m.unlaid == 0 {
            break;
        }
    }
    assert!(quiet(&mut h), "quiet after the idle layout");
    let mid = text.len() / 2;
    let mid = (0..=mid)
        .rev()
        .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
        .unwrap_or(0);
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: p,
        range: mid..mid,
        insert: "zz".into(),
        select: None,
    });
    let before = h.state_mut().app().state.ui.md_preview.parse_count;
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10)
        && h.state_mut().app().state.ui.md_preview.parse_count == before
    {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(quiet(&mut h), "quiet after the edit");
    let m = &h.state_mut().app().state.ui.md_preview;
    assert_eq!(
        m.unlaid, 0,
        "edit left nothing unlaid except what the idle pass finished"
    );
}

#[test]
fn display_math_frames() {
    let fx = Fx::new();
    let mut text = String::new();
    for i in 0..300 {
        text.push_str(&format!("Paragraph {i} with some text.\n\n$$\nA_{i} + B^2 = sum_(k=0)^{i} k + frac({i}, k+1)\n$$\n\n"));
    }
    let p = fx.notes().join("Math.md");
    std::fs::write(&p, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(60)
        && h.state_mut().app().state.ui.md_preview.textures_painted < 8
    {
        frame(&mut h, vec![], 1100.0);
        std::thread::sleep(Duration::from_millis(10));
    }
    settle_laid(&mut h);
    let mut steady = Vec::new();
    for _ in 0..60 {
        steady.push(frame(&mut h, vec![], 1100.0));
    }
    let (a, b) = (egui::pos2(400.0, 120.0), egui::pos2(800.0, 650.0));
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut h, vec![Event::PointerMoved(a)], 1100.0);
    frame(&mut h, vec![button(a, true)], 1100.0);
    let mut drag = Vec::new();
    for k in 1..=60 {
        drag.push(frame(
            &mut h,
            vec![Event::PointerMoved(a.lerp(b, k as f32 / 60.0))],
            1100.0,
        ));
    }
    frame(&mut h, vec![button(b, false)], 1100.0);
    let mut selected = Vec::new();
    for _ in 0..60 {
        selected.push(frame(&mut h, vec![], 1100.0));
    }
    eprintln!(
        "[display math] painted {} formulas",
        h.state_mut().app().state.ui.md_preview.textures_painted
    );
    eprintln!("[display math] steady {}", med(steady));
    eprintln!("[display math] drag-select {}", med(drag));
    eprintln!("[display math] with selection {}", med(selected));
}

#[test]
fn preview_media_note_ui_thread() {
    let fx = Fx::new();
    let n = fx.notes();
    let mut note = String::from("# Media\n\n");
    for i in 0..20 {
        image::RgbaImage::new(64, 24)
            .save(n.join(format!("img{i}.png")))
            .expect("png");
        note.push_str(&format!("![[img{i}.png]]\n\n"));
    }
    let para = "Embedded paragraph with **bold**, *italic*, `code` and a [[Link]].\n\n";
    for i in 0..5 {
        std::fs::write(
            n.join(format!("Emb{i}.md")),
            para.repeat(100 * 1024 / para.len()),
        )
        .expect("embed");
        note.push_str(&format!("![[Emb{i}]]\n\n"));
    }
    let art = "| a -> b | c => d | ---- | <== | != | // ~~ |\n";
    note.push_str(&format!("```\n{}```\n", art.repeat(50 * 1024 / art.len())));
    let p = n.join("Media.md");
    std::fs::write(&p, &note).expect("write");
    let mut h = harness(fx.opts(vec![n]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    for _ in 0..10 {
        frame(&mut h, vec![], 1100.0);
    }
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let mut frames = Vec::new();
    let mut quiet_for = 0;
    for _ in crate::common::wait_frames() {
        frames.push(frame(&mut h, vec![], 1100.0));
        let md = &h.state_mut().app().state.ui.md_preview;
        let idle = md.unlaid == 0
            && md.parsed(&p).is_some()
            && md.in_flight_decodes() == 0
            && md.in_flight_parses() == 0;
        quiet_for = if idle { quiet_for + 1 } else { 0 };
        if quiet_for >= 20 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(quiet_for >= 20, "the note never came to rest");
    let total: Duration = frames.iter().sum();
    let max = frames.iter().max().copied().unwrap_or_default();
    eprintln!(
        "[media note] {} frames, UI thread total {:.1} ms, max frame {:.1} ms, frames > 8 ms: {}",
        frames.len(),
        ms(total),
        ms(max),
        frames.iter().filter(|d| ms(**d) > 8.0).count()
    );
}

#[test]
fn preview_caret_1mb() {
    let fx = Fx::new();
    let text = big_note(1);
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    for _ in crate::common::wait_frames() {
        frame(&mut h, vec![], 1100.0);
        let md = &h.state_mut().app().state.ui.md_preview;
        if md.parsed(&p).is_some() && md.unlaid == 0 && md.in_flight_parses() == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    all_laid(&mut h, &p);
    let at = text.len() - 20;
    let mut res = Vec::new();
    for on in [false, true, false, true] {
        let st = &mut h.state_mut().app().state;
        st.config.preview_show_caret = on;
        let tab = st.tabs.active_tab_mut().expect("tab");
        tab.cursor = Some(at..at);
        tab.preview_scroll.force = Some(tab.preview_scroll.content_h);
        for _ in 0..20 {
            frame(&mut h, vec![], 1100.0);
        }
        let mut v = Vec::new();
        for _ in 0..60 {
            v.push(frame(&mut h, vec![], 1100.0));
        }
        let painted = h
            .state_mut()
            .app()
            .state
            .ui
            .md_preview
            .hits
            .iter()
            .any(|(_, l)| l == "preview-caret");
        let tab = h.state_mut().app().state.tabs.active_tab().expect("tab");
        assert_eq!(
            painted, on,
            "caret painted: cursor {:?} offset {} of {}",
            tab.cursor, tab.preview_scroll.offset, tab.preview_scroll.content_h
        );
        res.push(format!("caret {on}: {}", med(v)));
    }
    eprintln!("[caret 1 MB] {}", res.join(" | "));
}

#[cfg(feature = "font-lilex")]
#[test]
fn preview_long_literal_code() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.editor_font = "lilex".into();
    let mut h = harness(o);
    let art = "| a -> b | c => d | ---- | <== | != | // ~~ |\n";
    for kb in [15usize, 104] {
        let mut lay = Vec::new();
        let mut steady = Vec::new();
        for run in 0..5 {
            let p = fx.notes().join(format!("Code{kb}_{run}.md"));
            let body = art.repeat(kb * 1024 / art.len());
            std::fs::write(&p, format!("# Code\n\n```\n// run {run}\n{body}```\n")).expect("write");
            let st = &mut h.state_mut().app().state;
            st.commands.push(Command::OpenPath {
                path: p,
                new_tab: false,
                line: None,
            });
            st.commands.push(Command::SetViewMode(ViewMode::Preview));
            st.perf.timers.remove("md.layout");
            settle(&mut h);
            let t = h
                .state_mut()
                .app()
                .state
                .perf
                .timers
                .get("md.layout")
                .copied();
            lay.push(t.map_or(0.0, |t| t.max_ms));
            for _ in 0..20 {
                steady.push(frame(&mut h, vec![], 1100.0));
            }
        }
        lay.sort_by(f32::total_cmp);
        eprintln!(
            "[long code {kb} KB] layout max ms per open {lay:?} (median {:.2}); steady {}",
            lay[lay.len() / 2],
            med(steady)
        );
    }
}

#[test]
fn find_in_preview_2000_row_table() {
    let mut text = String::from("# Table\n\n| a | b | c |\n|-|-|-|\n");
    for i in 0..2000 {
        text.push_str(&format!("| value {i} | sample here | the {i} line |\n"));
    }
    find_in_preview("2000-row table", &text);
}

#[test]
fn find_in_preview_5000_line_code_block() {
    let mut text = String::from("# Code\n\n```rs\n");
    for i in 0..5000 {
        text.push_str(&format!(
            "let value_{i} = sample(e, here) + 1; // the line\n"
        ));
    }
    text.push_str("```\n");
    find_in_preview("5000-line code block", &text);
}

fn find_in_preview(what: &str, text: &str) {
    let fx = Fx::new();
    let p = fx.notes().join("Code.md");
    std::fs::write(&p, text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    let st = &mut h.state_mut().app().state;
    st.indexer.wait_idle(Duration::from_secs(10));
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    settle_laid(&mut h);
    let base: Vec<Duration> = (0..30).map(|_| frame(&mut h, vec![], 1100.0)).collect();
    h.state_mut().app().state.commands.push(Command::FindInNote);
    for _ in 0..5 {
        frame(&mut h, vec![], 1100.0);
    }
    frame(&mut h, vec![Event::Text("e".into())], 1100.0);
    for _ in 0..50 {
        frame(&mut h, vec![], 1100.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    let idle: Vec<Duration> = (0..30).map(|_| frame(&mut h, vec![], 1100.0)).collect();
    let wheel = || Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -400.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    };
    let mut scroll = Vec::new();
    for _ in 0..30 {
        h.event(Event::PointerMoved(egui::pos2(700.0, 400.0)));
        scroll.push(frame(
            &mut h,
            vec![Event::PointerMoved(egui::pos2(700.0, 400.0)), wheel()],
            1100.0,
        ));
    }
    let hits = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .filter(|(_, k)| k.starts_with("find"))
        .count();
    eprintln!(
        "[find in preview, {what}, query e] no find {}; find idle {}; find scrolling {}; find hits {hits}",
        med(base),
        med(idle),
        med(scroll)
    );
}

fn layout_max(h: &mut H) -> f32 {
    let perf = &mut h.state_mut().app().state.perf;
    let t = perf.timers.remove("md.layout");
    t.map_or(0.0, |t| t.max_ms)
}

fn huge_paragraph(text: &str, at: usize, label: &str) {
    let fx = Fx::new();
    let p = fx.notes().join("Huge.md");
    std::fs::write(&p, text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    let mut open = Vec::new();
    for _ in crate::common::wait_frames() {
        open.push(frame(&mut h, vec![], 1100.0));
        let md = &h.state_mut().app().state.ui.md_preview;
        if md.parsed(&p).is_some() && md.unlaid == 0 && md.in_flight_parses() == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    all_laid(&mut h, &p);
    let first = layout_max(&mut h);
    let blocks = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .parsed(&p)
        .map_or(0, |(_, d)| d.blocks.len());
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(at..at);
    for _ in 0..20 {
        frame(&mut h, vec![], 1100.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    layout_max(&mut h);
    let (mut typed, mut relayout, mut lay) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..30 {
        let c = ["a", "l", "p", " "][i % 4];
        typed.push(frame(&mut h, vec![Event::Text(c.into())], 1100.0));
        let mut m = Duration::ZERO;
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(15));
            m = m.max(frame(&mut h, vec![], 1100.0));
        }
        relayout.push(m);
        lay.push(Duration::from_secs_f32(layout_max(&mut h) / 1000.0));
    }
    eprintln!(
        "[huge paragraph, {label}] {blocks} blocks; first layout {first:.2} ms; key frame {}; max of the 6 frames after a key {}; md.layout per key {}",
        med(typed),
        med(relayout),
        med(lay)
    );
}

#[test]
fn huge_paragraph_frames() {
    let mut line = String::from("# One line\n\n");
    let mut i = 0;
    while line.len() < 300 * 1024 {
        line.push_str(&format!("w{i:05} "));
        i += 1;
    }
    line.push_str("\n\nAfter.\n");
    let at = line.find("w00010").unwrap_or(0);
    huge_paragraph(&line, at, "one 300 KB line");
    let mut spans = String::from("# Code spans\n\n");
    let mut i = 0;
    while spans.len() < 300 * 1024 {
        spans.push_str(&format!(
            "line {i:05} with some words and `a code\nspan` across lines\n"
        ));
        i += 1;
    }
    spans.push_str("\nAfter.\n");
    let at = spans.find("line 00010").unwrap_or(0);
    huge_paragraph(&spans, at, "300 KB, code spans across lines");
}

#[test]
fn wide_table_with_one_pipe_rows() {
    let columns = 1000;
    let mut text = format!("|{}\n|{}\n", "a|".repeat(columns), "-|".repeat(columns));
    text.push_str(&"a|\n".repeat(500));
    let fx = Fx::new();
    let p = fx.notes().join("Wide.md");
    std::fs::write(&p, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let memory = crate::bignote_perf::status_mb("VmHWM:");
    let (t, mut worst) = (Instant::now(), Duration::ZERO);
    for _ in crate::common::wait_frames() {
        worst = worst.max(frame(&mut h, vec![], 1100.0));
        let md = &h.state_mut().app().state.ui.md_preview;
        if md.parsed(&p).is_some() && md.unlaid == 0 && md.in_flight_parses() == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let shown = t.elapsed();
    all_laid(&mut h, &p);
    eprintln!(
        "[wide table, {} bytes] shown after {:.0} ms, longest frame {:.1} ms, peak memory +{:.0} MB, blocks {}",
        text.len(),
        ms(shown),
        ms(worst),
        crate::bignote_perf::status_mb("VmHWM:") - memory,
        h.state_mut()
            .app()
            .state
            .ui
            .md_preview
            .parsed(&p)
            .map_or(0, |d| d.1.blocks.len())
    );
}

fn all_laid(h: &mut egui_kittest::Harness<'static, Slot>, p: &std::path::Path) {
    let md = &h.state_mut().app().state.ui.md_preview;
    assert!(
        md.parsed(p).is_some() && md.unlaid == 0 && md.in_flight_parses() == 0,
        "the wait ended before the note was laid out"
    );
}

fn opened_big_note(mode: ViewMode) {
    let fx = Fx::new();
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, big_note(5)).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.default_view = mode;
    let mut h = harness(o);
    let indexer = &h.state_mut().app().state.indexer;
    indexer.wait_idle(Duration::from_secs(10));
    for _ in 0..30 {
        frame(&mut h, vec![], 1100.0);
    }
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    let t = Instant::now();
    let (mut loaded, mut text, mut whole, mut heaviest) = (None, None, None, Duration::ZERO);
    let mut waiting = Vec::new();
    for _ in crate::common::wait_frames() {
        let took = frame(&mut h, vec![], 1100.0);
        heaviest = heaviest.max(took);
        let st = &h.state_mut().app().state;
        let md = &st.ui.md_preview;
        let at = Some(t.elapsed());
        loaded = loaded.or(at.filter(|_| st.docs.get(&p).is_some()));
        text = text.or(at.filter(|_| !md.block_rects.is_empty()));
        whole = whole.or(at.filter(|_| md.parse_count > 0));
        if loaded.is_some() && whole.is_none() {
            waiting.push(took);
        }
        if whole.is_some() && md.unlaid == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let laid = t.elapsed();
    for _ in 0..100 {
        frame(&mut h, vec![], 1100.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    let at = |d: Option<Duration>| ms(d.expect("reached"));
    eprintln!(
        "[5 MB {mode:?} opened] loaded {:.1} first text {:.1} whole note {:.1} laid out {:.0} ms, longest frame {:.1} ms, frames before the whole {} | anon {:.0} MB, RSS {:.0} MB",
        at(loaded),
        at(text),
        at(whole),
        ms(laid),
        ms(heaviest),
        med(waiting),
        crate::bignote_perf::status_mb("RssAnon:"),
        crate::bignote_perf::status_mb("VmRSS:"),
    );
}

#[test]
fn opened_5mb_preview() {
    opened_big_note(ViewMode::Preview);
}

#[test]
fn opened_5mb_split() {
    opened_big_note(ViewMode::Split);
}
