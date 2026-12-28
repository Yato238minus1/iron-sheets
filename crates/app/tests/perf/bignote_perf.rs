use crate::common::*;
use egui::Event;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;
type Frames = (Duration, Duration);

fn unit() -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < 100 * 1024 {
        s.push_str(&format!(
            "## Section {i}\n\nParagraph {i}: Lorem ipsum dolor sit amet, **consectetur** adipiscing elit, sed do eiusmod tempor [[Ideas]] and `code`, with inline math $x^{i} + y$ and a [link](https://example.org).\n\n- item one {i}\n- [ ] task {i}\n\n```rust\nfn main() {{ println!(\"{i}\"); }}\n```\n\n> quote {i} with a little more text in it\n\n"
        ));
        i += 1;
    }
    s
}

fn note_of(kb: usize) -> String {
    let base = unit();
    let mut s = String::new();
    while s.len() < kb * 1024 {
        s.push_str(&base);
    }
    s
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn stats(mut v: Vec<Duration>) -> String {
    v.sort();
    format!(
        "median {:.2} ms, p90 {:.2} ms, max {:.2} ms",
        ms(v[v.len() / 2]),
        ms(v[v.len() * 9 / 10]),
        ms(v[v.len() - 1])
    )
}

static ACCESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn frame(h: &mut H, events: Vec<Event>) -> Duration {
    let ctx = h.ctx.clone();
    let access = ACCESS.load(std::sync::atomic::Ordering::Relaxed);
    if !access {
        ctx.disable_accesskit();
    }
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1100.0, 720.0),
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

fn quiet(h: &mut H) {
    for _ in 0..30 {
        frame(h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn rss_mb() -> f64 {
    status_mb("VmRSS:")
}

pub(crate) fn status_mb(key: &str) -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kb = s
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<f64>().ok());
    kb.unwrap_or(0.0) / 1024.0
}

fn wheel(dy: f32) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    }
}

fn run(kb: usize) {
    let engine = "own";
    let fx = Fx::new();
    let opts = fx.opts(vec![fx.notes()]);
    let text = note_of(kb);
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, &text).expect("write");
    let small = fx.notes().join("Small.md");
    std::fs::write(&small, "# Small\n\nA short note.\n").expect("write");
    let mut h = harness(opts);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: small,
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    quiet(&mut h);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    let mode = if std::env::var_os("BIGNOTE_SPLIT").is_some() {
        ViewMode::Split
    } else {
        ViewMode::Source
    };
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(mode));
    let f1 = frame(&mut h, vec![]);
    let f2 = frame(&mut h, vec![]);
    let f3 = frame(&mut h, vec![]);
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] open: frame1 {:.2} ms, frame2 {:.2} ms, frame3 {:.2} ms, first two {:.2} ms",
        ms(f1),
        ms(f2),
        ms(f3),
        ms(f1 + f2)
    );
    let mut shown = Vec::new();
    let t = Instant::now();
    for _ in crate::common::wait_frames() {
        shown.push(frame(&mut h, vec![]));
        if h.state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .is_some_and(|t| t.cursor.is_some())
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let worst = shown.iter().copied().max().unwrap_or_default();
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] open: shown {} frames after the command, {:.1} ms wall-clock (loader included); the heaviest of them {:.2} ms",
        shown.len(),
        ms(t.elapsed()),
        ms(worst)
    );
    quiet(&mut h);
    let rss_open = rss_mb();
    let mut idle = Vec::new();
    for _ in 0..30 {
        idle.push(frame(&mut h, vec![]));
    }
    eprintln!("BIGNOTE {kb} KB [{engine}] idle frame: {}", stats(idle));
    let hover = Event::PointerMoved(egui::pos2(600.0, 400.0));
    frame(&mut h, vec![hover]);
    let mut sc = Vec::new();
    let mut next = Vec::new();
    for _ in 0..40 {
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        };
        sc.push(frame(&mut h, vec![wheel]));
        next.push(frame(&mut h, vec![]));
    }
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] scroll frame (the wheel event): {}",
        stats(sc.clone())
    );
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] scroll following frame (the offset moves, new rows are laid out): {}",
        stats(next.clone())
    );
    let step: Vec<Duration> = sc.iter().zip(&next).map(|(a, b)| *a + *b).collect();
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] scroll step (both frames): {}",
        stats(step)
    );
    let t = Instant::now();
    let steps = if std::env::var_os("BIGNOTE_QUICK").is_some() {
        20
    } else {
        (kb / 4).clamp(100, 1500)
    };
    for _ in 0..steps {
        frame(&mut h, vec![wheel(-60_000.0)]);
    }
    for _ in 0..30 {
        frame(&mut h, vec![]);
    }
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] scroll end to end: {} steps in {:.0} ms",
        steps,
        ms(t.elapsed())
    );
    quiet(&mut h);
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] RSS after open {rss_open:.0} MB, after scrolling to the end {:.0} MB",
        rss_mb()
    );
    for _ in 0..steps {
        frame(&mut h, vec![wheel(60_000.0)]);
    }
    quiet(&mut h);
    let mid = text.len() / 2;
    let mid = (0..=mid)
        .rev()
        .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
        .unwrap_or(0);
    let (mut jumps, mut tops) = (Vec::new(), Vec::new());
    for k in 0..40 {
        let b = if k % 2 == 0 { mid } else { 0 };
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(b..b);
        }
        jumps.push(frame(&mut h, vec![]));
        tops.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(30));
    }
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] pending-cursor jump frame (to the middle / to the top): {}",
        stats(jumps)
    );
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] following frame: {}",
        stats(tops)
    );
    let mid = text.len() / 2;
    let mid = (0..=mid)
        .rev()
        .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
        .unwrap_or(0);
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(mid..mid);
    }
    quiet(&mut h);
    let (mut keys, mut next) = (Vec::new(), Vec::new());
    for k in 0..40 {
        let c = if k % 6 == 5 { " " } else { "a" };
        keys.push(frame(&mut h, vec![Event::Text(c.to_string())]));
        next.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(30));
    }
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] keystroke frame: {}",
        stats(keys)
    );
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] following frame: {}",
        stats(next)
    );
    eprintln!(
        "BIGNOTE {kb} KB [{engine}] RSS after typing {:.0} MB",
        rss_mb()
    );
    let st = &mut h.state_mut().app().state;
    if let Some(s) = st
        .tabs
        .active_tab()
        .map(|t| t.id)
        .and_then(|id| st.ui.editor.stats(id))
    {
        eprintln!(
            "BIGNOTE {kb} KB [{engine}] after typing: {} rows, {} placeholders",
            s.rows, s.placeholders
        );
    }
}

fn open_for_typing(fx: &Fx, text: &str) -> H {
    open_for_typing_with(fx, text, |_| {})
}

fn open_for_typing_with(
    fx: &Fx,
    text: &str,
    f: impl FnOnce(&mut iron_sheets_core::config::AppConfig),
) -> H {
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.restore_session = false;
    opts.config.show_line_numbers = std::env::var_os("BIGNOTE_NUMBERS").is_some();
    f(&mut opts.config);
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, text).expect("write");
    let mut h = harness(opts);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    for _ in crate::common::wait_frames() {
        frame(&mut h, vec![]);
        if h.state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .is_some_and(|t| t.cursor.is_some())
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let mid = text.len() / 2;
    let mid = (0..=mid)
        .rev()
        .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
        .unwrap_or(0);
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(mid..mid);
    }
    quiet(&mut h);
    h
}

fn median(v: &[Duration]) -> f64 {
    let mut v = v.to_vec();
    v.sort();
    ms(v[v.len() / 2])
}

type Series = (Vec<Duration>, Vec<Duration>, Vec<Duration>);

fn keystrokes(kb: usize, n: usize) -> Series {
    keystrokes_in(&note_of(kb), n, |_| {})
}

fn keystrokes_in(
    text: &str,
    n: usize,
    f: impl FnOnce(&mut iron_sheets_core::config::AppConfig),
) -> Series {
    let fx = Fx::new();
    let mut h = open_for_typing_with(&fx, text, f);
    let mut out = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..n {
        let c = if k % 6 == 5 { " " } else { "a" };
        out.0.push(frame(&mut h, vec![Event::Text(c.to_string())]));
        out.1.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(20));
        out.2.push(frame(&mut h, vec![]));
    }
    let st = &mut h.state_mut().app().state;
    let len = st
        .tabs
        .active_tab()
        .and_then(|t| st.docs.get(&t.path))
        .map(|d| d.text.len());
    assert_eq!(
        len,
        Some(text.len() + n),
        "every keystroke reached the note"
    );
    out
}

#[test]
fn keystroke_100k() {
    let o = keystrokes(100, 120);
    eprintln!(
        "KEYSTROKE 100 KB own:    keystroke {:.2} ms, following {:.2} ms, idle {:.2} ms",
        median(&o.0),
        median(&o.1),
        median(&o.2)
    );
    if !cfg!(debug_assertions) {
        assert!(
            median(&o.0) <= 2.0,
            "100 KB keystroke median {:.2} ms is above 2 ms",
            median(&o.0)
        );
    }
}

#[test]
fn keystroke_undo_history_kept_100k() {
    let text = note_of(100);
    for round in 0..3 {
        for on in [false, true] {
            let o = keystrokes_in(&text, 120, |c| c.keep_undo_history = on);
            eprintln!(
                "KEYSTROKE 100 KB, keep undo history {}, round {round}: keystroke {:.2} ms, following {:.2} ms, idle {:.2} ms",
                if on { "on " } else { "off" },
                median(&o.0),
                median(&o.1),
                median(&o.2)
            );
        }
    }
}

#[test]
fn keystroke_indent_guides_100k() {
    let mut text = String::new();
    let mut i = 0;
    while text.len() < 100 * 1024 {
        text.push_str(&format!(
            "- item {i}\n  - child {i} with a few more words\n    - grandchild {i}\n      continuation of the grandchild {i}\n\t- tab child {i}\n\n```rust\nfn f{i}() {{\n    if x {{\n        y({i});\n    }}\n}}\n```\n\n"
        ));
        i += 1;
    }
    for round in 0..3 {
        for on in [false, true] {
            let o = keystrokes_in(&text, 120, |c| c.indent_guides = on);
            eprintln!(
                "KEYSTROKE 100 KB indented, guides {}, round {round}: keystroke {:.2} ms, following {:.2} ms, idle {:.2} ms",
                if on { "on " } else { "off" },
                median(&o.0),
                median(&o.1),
                median(&o.2)
            );
        }
    }
}

#[test]
fn keystroke_minimap() {
    for lines in [2_000, 100_000] {
        let text: String = (0..lines)
            .map(|i| match i % 9 {
                0 => format!("## Section {i}\n"),
                4 => format!("    indented `code` {i} and **bold** words\n"),
                8 => "\n".to_string(),
                _ => format!("Line {i} with a few words, a [[Link]] and $x^2$\n"),
            })
            .collect();
        for round in 0..2 {
            for on in [false, true] {
                let o = keystrokes_in(&text, 120, |c| c.minimap = on);
                eprintln!(
                    "KEYSTROKE {lines} lines ({} KB), minimap {}, round {round}: keystroke {:.2} ms, following {:.2} ms, idle {:.2} ms",
                    text.len() >> 10,
                    if on { "on " } else { "off" },
                    median(&o.0),
                    median(&o.1),
                    median(&o.2)
                );
            }
        }
    }
}

#[test]
fn keystroke_carets_100k() {
    use iron_sheets_app_core::editor::selection::{Sel, Selections};
    let text = note_of(100);
    let starts: Vec<usize> = text
        .match_indices('\n')
        .map(|(i, _)| i + 1)
        .filter(|&i| i < text.len())
        .collect();
    let mid = starts.len() / 2;
    let spread: Vec<usize> = starts
        .iter()
        .step_by(starts.len() / 200)
        .take(200)
        .copied()
        .collect();
    for (name, at) in [
        ("on screen", starts[mid..mid + 20].to_vec()),
        ("through the note", spread),
    ] {
        let fx = Fx::new();
        let mut h = open_for_typing(&fx, &text);
        let n = at.len();
        let sel = Selections::new(at.iter().map(|&b| Sel::new(b, b)).collect(), n / 2);
        h.state_mut()
            .app()
            .state
            .tabs
            .active_tab_mut()
            .expect("tab")
            .set_sel(sel);
        quiet(&mut h);
        let mut keys = Vec::new();
        for k in 0..60 {
            keys.push(frame(
                &mut h,
                vec![Event::Text(if k % 6 == 5 { " " } else { "a" }.to_string())],
            ));
            frame(&mut h, vec![]);
            std::thread::sleep(Duration::from_millis(20));
            frame(&mut h, vec![]);
        }
        let st = &mut h.state_mut().app().state;
        let len = st
            .tabs
            .active_tab()
            .and_then(|t| st.docs.get(&t.path))
            .map(|d| d.text.len());
        assert_eq!(
            len,
            Some(text.len() + 60 * n),
            "every caret typed every key"
        );
        eprintln!(
            "KEYSTROKE 100 KB, {n} carets {name}: keystroke {}",
            stats(keys)
        );
    }
}

#[test]
#[ignore]
fn keystroke_big() {
    let sizes: Vec<usize> = std::env::var("BIGNOTE_AB_KB")
        .ok()
        .and_then(|v| v.split(',').map(|x| x.parse().ok()).collect())
        .unwrap_or_else(|| vec![1024, 5 * 1024, 20 * 1024]);
    for kb in sizes {
        let o = keystrokes(kb, 60);
        eprintln!(
            "KEYSTROKE {kb} KB own:    keystroke {}; following {}; idle {}",
            stats(o.0.clone()),
            stats(o.1),
            stats(o.2)
        );
        if kb == 20 * 1024 && !cfg!(debug_assertions) {
            assert!(
                median(&o.0) <= 8.0,
                "20 MB keystroke median {:.2} ms is above the 8 ms gate",
                median(&o.0)
            );
        }
    }
}

#[test]
#[ignore]
fn own_with_accesskit() {
    ACCESS.store(true, std::sync::atomic::Ordering::Relaxed);
    for kb in [100, 500, 1024] {
        let fx = Fx::new();
        let mut h = open_for_typing(&fx, &note_of(kb));
        let (mut keys, mut idle) = (Vec::new(), Vec::new());
        for k in 0..60 {
            keys.push(frame(
                &mut h,
                vec![Event::Text(if k % 6 == 5 { " " } else { "a" }.to_string())],
            ));
            frame(&mut h, vec![]);
            std::thread::sleep(Duration::from_millis(20));
            idle.push(frame(&mut h, vec![]));
        }
        eprintln!(
            "OWN+ACCESSKIT {kb} KB: keystroke {}; idle {}",
            stats(keys),
            stats(idle)
        );
    }
    ACCESS.store(false, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
fn link_note(kb: usize) -> String {
    let mut s = String::from("# Links\n\n");
    let mut i = 0;
    while s.len() < kb * 1024 {
        s.push_str(&format!(
            "- [[Note {}]], [[Topic {i}|alias {i}]], [[Small#Heading]] and [web](https://example.org/{i})\n",
            i % 500
        ));
        i += 1;
    }
    s
}

#[cfg(target_os = "linux")]
#[test]
fn link_heavy_4m_memory() {
    let fx = Fx::new();
    let text = link_note(4 * 1024);
    let p = fx.notes().join("Links.md");
    std::fs::write(&p, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let mem = |what: &str| {
        eprintln!(
            "LINKNOTE 4 MB, {} links, {what}: RSS {:.0} MB, peak (VmHWM) {:.0} MB",
            text.matches("](").count() + text.matches("[[").count(),
            rss_mb(),
            status_mb("VmHWM:")
        );
    };
    mem("harness up");
    assert!(
        h.state_mut()
            .app()
            .state
            .indexer
            .wait_idle(Duration::from_secs(60)),
        "indexed"
    );
    quiet(&mut h);
    mem("indexed");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    for _ in crate::common::wait_frames() {
        frame(&mut h, vec![]);
        if h.state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .is_some_and(|t| t.cursor.is_some())
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    quiet(&mut h);
    mem("open in Source");
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    let mut quiet_for = 0;
    for _ in crate::common::wait_frames() {
        frame(&mut h, vec![]);
        let md = &h.state_mut().app().state.ui.md_preview;
        let idle = md.unlaid == 0
            && md.parse_count > 0
            && md.in_flight_decodes() == 0
            && md.in_flight_parses() == 0;
        quiet_for = if idle { quiet_for + 1 } else { 0 };
        if quiet_for >= 20 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(quiet_for >= 20, "preview settled");
    mem("Preview shown");
    for _ in 0..200 {
        frame(&mut h, vec![wheel(-60_000.0)]);
    }
    quiet(&mut h);
    mem("Preview scrolled to the end");
}

#[test]
fn bignote_1m() {
    run(1024);
}

#[test]
fn bignote_5m() {
    run(5 * 1024);
}

#[test]
#[ignore]
fn bignote_20m() {
    run(20 * 1024);
}

fn open_prefetch(kb: usize, mode: ViewMode) {
    let fx = Fx::new();
    let text = note_of(kb);
    let mut cold = Vec::new();
    let mut warm = Vec::new();
    let mut f12c: Vec<Frames> = Vec::new();
    let mut f12w: Vec<Frames> = Vec::new();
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
    quiet(&mut h);
    for i in 0..6 {
        let order = if std::env::var_os("BIGNOTE_WARM_FIRST").is_some() {
            [true, false]
        } else {
            [false, true]
        };
        for warm_run in order {
            let p = fx.notes().join(format!("N{i}{}.md", u8::from(warm_run)));
            std::fs::write(&p, format!("{text}\n{i}")).expect("write");
            if warm_run {
                let st = &mut h.state_mut().app().state;
                st.docs.prefetch.request(&p);
                st.docs.prefetch.wait_idle(Duration::from_secs(10));
                assert!(st.docs.prefetch.has(&p), "prefetched");
            }
            quiet(&mut h);
            h.state_mut().app().state.commands.push(Command::OpenPath {
                path: p,
                new_tab: true,
                line: None,
            });
            h.state_mut()
                .app()
                .state
                .commands
                .push(Command::SetViewMode(mode));
            let t = Instant::now();
            let a = frame(&mut h, vec![]);
            let b = frame(&mut h, vec![]);
            let d = t.elapsed();
            if warm_run { &mut f12w } else { &mut f12c }.push((a, b));
            if warm_run { &mut warm } else { &mut cold }.push(d);
            h.state_mut()
                .app()
                .state
                .commands
                .push(Command::CloseActiveTab);
            quiet(&mut h);
        }
    }
    let st = &mut h.state_mut().app().state;
    let (reads, hits) = st.docs.prefetch.counters();
    let med = |v: &[Frames]| {
        let mut a: Vec<f64> = v.iter().map(|x| ms(x.0)).collect();
        let mut b: Vec<f64> = v.iter().map(|x| ms(x.1)).collect();
        a.sort_by(f64::total_cmp);
        b.sort_by(f64::total_cmp);
        format!(
            "frame1 {:.2} ms, frame2 {:.2} ms",
            a[a.len() / 2],
            b[b.len() / 2]
        )
    };
    eprintln!(
        "BIGNOTE open {kb} KB {mode:?} cold frames: {}; prefetched frames: {}",
        med(&f12c),
        med(&f12w)
    );
    eprintln!("BIGNOTE open {kb} KB {mode:?} cold: {}", stats(cold));
    eprintln!(
        "BIGNOTE open {kb} KB {mode:?} prefetched: {} (worker reads {reads}, taken {hits})",
        stats(warm)
    );
}

#[test]
fn bignote_prefetch_open() {
    for mode in [ViewMode::Source, ViewMode::Split] {
        open_prefetch(100, mode);
        open_prefetch(1024, mode);
    }
}
