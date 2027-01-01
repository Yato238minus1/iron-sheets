use crate::common::*;
use egui::Event;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::{MathSyntax, ViewMode};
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

fn frame(h: &mut H, events: Vec<Event>) -> Duration {
    let ctx = h.ctx.clone();
    ctx.disable_accesskit();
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

fn med(mut v: Vec<Duration>) -> String {
    v.sort();
    format!(
        "med {:.2} p90 {:.2} max {:.2}",
        ms(v[v.len() / 2]),
        ms(v[v.len() * 9 / 10]),
        ms(v[v.len() - 1])
    )
}

fn wheel() -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -120.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    }
}

fn open(mb: usize, mode: ViewMode) -> (Fx, H, std::path::PathBuf, String) {
    let fx = Fx::new();
    let text = big_note(mb);
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    for _ in 0..10 {
        frame(&mut h, vec![]);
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
    for _ in 0..60 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    (fx, h, p, text)
}

fn measure(mb: usize, mode: ViewMode) {
    let (_fx, mut h, _p, text) = open(mb, mode);
    let tag = format!("[{mb} MB {mode:?}]");
    for _ in crate::common::wait_frames() {
        frame(&mut h, vec![]);
        let md = &h.state_mut().app().state.ui.md_preview;
        if mode != ViewMode::Split || (md.parse_count > 0 && md.unlaid == 0) {
            break;
        }
    }
    for _ in 0..200 {
        frame(&mut h, vec![]);
    }
    let steady: Vec<_> = (0..30).map(|_| frame(&mut h, vec![])).collect();
    frame(&mut h, vec![Event::PointerMoved(egui::pos2(500.0, 400.0))]);
    let wh: Vec<_> = (0..60).map(|_| frame(&mut h, vec![wheel()])).collect();
    let mut jumps = Vec::new();
    for frac in [0.5f32, 0.999] {
        let tab = h
            .state_mut()
            .app()
            .state
            .tabs
            .active_tab_mut()
            .expect("tab");
        let total = tab.editor_scroll.content_h;
        tab.editor_scroll.force = Some(total * frac);
        let v: Vec<_> = (0..4)
            .map(|_| {
                let d = frame(&mut h, vec![]);
                std::thread::sleep(Duration::from_millis(5));
                d
            })
            .collect();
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
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    for _ in 0..10 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (mut typed, mut after) = (Vec::new(), Vec::new());
    for _ in 0..20 {
        typed.push(frame(&mut h, vec![Event::Text("a".into())]));
        after.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(20));
    }
    let paste = "pasted line of text with some words in it\n".repeat(250);
    h.state_mut().app().state.ui.editor.clip_html = None;
    let mut pasted = Vec::new();
    let mut pafter = Vec::new();
    for _ in 0..5 {
        pasted.push(frame(&mut h, vec![Event::Paste(paste.clone())]));
        pafter.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(50));
    }
    eprintln!("{tag} steady {}", med(steady));
    eprintln!("{tag} wheel {}", med(wh));
    eprintln!("{tag} jumps {}", jumps.join(" | "));
    eprintln!("{tag} key frame {}; next frame {}", med(typed), med(after));
    eprintln!(
        "{tag} paste10k frame {}; next frame {}",
        med(pasted),
        med(pafter)
    );
}

#[test]
fn editor_1mb_source() {
    measure(1, ViewMode::Source);
}
#[test]
fn editor_1mb_split() {
    measure(1, ViewMode::Split);
}
#[test]
fn editor_5mb_source() {
    measure(5, ViewMode::Source);
}
#[test]
fn editor_5mb_split() {
    measure(5, ViewMode::Split);
}

fn click(at: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn editor_1mb_idle_with_selection() {
    let (_fx, mut h, _p, text) = open(1, ViewMode::Source);
    for _ in 0..100 {
        frame(&mut h, vec![]);
    }
    let at = |i: usize| {
        (0..=i)
            .rev()
            .find(|&b| text.is_char_boundary(b))
            .unwrap_or(0)
    };
    let (a, b) = (at(text.len() / 2), at(text.len() / 2 + 6000));
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(a..b);
    for _ in 0..20 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let idle: Vec<_> = (0..60).map(|_| frame(&mut h, vec![])).collect();
    eprintln!("[1 MB selection] idle frame {}", med(idle));
}

#[test]
fn editor_1mb_typing_with_find_open() {
    let (_fx, mut h, _p, _text) = open(1, ViewMode::Source);
    for _ in 0..100 {
        frame(&mut h, vec![]);
    }
    h.state_mut().app().state.find_request = true;
    for _ in 0..3 {
        frame(&mut h, vec![]);
    }
    frame(&mut h, vec![Event::Text("ipsum".into())]);
    for _ in 0..20 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(10));
    }
    let at = egui::pos2(600.0, 400.0);
    frame(&mut h, vec![Event::PointerMoved(at)]);
    frame(&mut h, vec![click(at, true)]);
    frame(&mut h, vec![click(at, false)]);
    for _ in 0..10 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (mut typed, mut after) = (Vec::new(), Vec::new());
    for _ in 0..30 {
        typed.push(frame(&mut h, vec![Event::Text("a".into())]));
        after.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(20));
    }
    let len = h
        .state_mut()
        .app()
        .state
        .docs
        .iter()
        .map(|d| d.text.len())
        .max();
    eprintln!(
        "[1 MB find open] key frame {}; next frame {}; text {len:?}",
        med(typed),
        med(after)
    );
}

#[test]
fn typing_loop() {
    let Some(secs) = std::env::var("EDITOR_PERF_LOOP")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
    else {
        return;
    };
    let (_fx, mut h, _p, text) = open(5, ViewMode::Source);
    let mid = text.len() / 2;
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    let t = Instant::now();
    while t.elapsed().as_secs() < secs {
        frame(&mut h, vec![Event::Text("a".into())]);
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn wiki_completion_cold_vs_prefetched_50k() {
    use egui_kittest::kittest::Queryable;
    let fx = Fx::new();
    let big = fx.notes().join("z_build");
    for d in 0..50 {
        let dir = big.join(format!("d{d:02}"));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for i in 0..1000 {
            std::fs::write(dir.join(format!("z_libcrate_{d}_{i}.rlib")), "").expect("write file");
        }
    }
    let p = fx.notes().join("T.md");
    std::fs::write(&p, "").expect("write note");

    let open_ready = |fx: &Fx| {
        let mut h = harness(fx.opts(vec![fx.notes()]));
        assert!(
            h.state_mut()
                .app()
                .state
                .indexer
                .wait_idle(Duration::from_secs(120)),
            "indexed"
        );
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: p.clone(),
            new_tab: false,
            line: None,
        });
        settle(&mut h);
        h.get_by_role(egui::Role::MultilineTextInput).click();
        settle(&mut h);
        h
    };

    let mut h_cold = open_ready(&fx);
    h_cold.state_mut().app().state.ui.editor_features = Default::default();
    let t_cold = Instant::now();
    let cold_first = frame(&mut h_cold, vec![Event::Text("[[".into())]);
    let mut cold_frames = 1usize;
    while h_cold
        .state_mut()
        .app()
        .state
        .ui
        .editor_features
        .wiki_selected()
        .is_none()
        && t_cold.elapsed() < Duration::from_secs(20)
    {
        frame(&mut h_cold, vec![]);
        cold_frames += 1;
        std::thread::sleep(Duration::from_millis(1));
    }
    let cold_ready = t_cold.elapsed();
    assert!(
        h_cold
            .state_mut()
            .app()
            .state
            .ui
            .editor_features
            .wiki_selected()
            .is_some()
    );
    drop(h_cold);

    let mut h_warm = open_ready(&fx);
    let t_warm = Instant::now();
    while t_warm.elapsed() < Duration::from_secs(20) {
        let warm = {
            let st = &h_warm.state_mut().app().state;
            st.ui.editor_features.wiki_warm(&st.indexer)
        };
        if warm {
            break;
        }
        frame(&mut h_warm, vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        {
            let st = &h_warm.state_mut().app().state;
            st.ui.editor_features.wiki_warm(&st.indexer)
        },
        "warmed"
    );
    let warm_first = frame(&mut h_warm, vec![Event::Text("[[".into())]);
    assert!(
        h_warm
            .state_mut()
            .app()
            .state
            .ui
            .editor_features
            .wiki_selected()
            .is_some(),
        "prefetched popup appears on first frame"
    );
    h_warm.step();
    assert!(h_warm.query_by_label_contains("Listing files...").is_none());
    assert!(h_warm.query_by_label_contains("Plan").is_some());
    eprintln!(
        "PERF wiki e2e 50k cold vs prefetched: cold first_frame {:.2} ms, ready {:.2} ms ({cold_frames} frames); prefetched first_frame {:.2} ms (1 frame, 0 extra)",
        ms(cold_first),
        ms(cold_ready),
        ms(warm_first),
    );
}

fn typing_at_end(mb: usize) {
    let (_fx, mut h, _p, text) = open(mb, ViewMode::Source);
    let end = text.len();
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(end..end);
    for _ in 0..10 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (mut typed, mut after) = (Vec::new(), Vec::new());
    for _ in 0..40 {
        typed.push(frame(&mut h, vec![Event::Text("a".into())]));
        after.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(20));
    }
    eprintln!(
        "[{mb} MB end of note] key frame {}; next frame {}",
        med(typed),
        med(after)
    );
}

#[test]
fn editor_1mb_typing_end() {
    typing_at_end(1);
}
#[test]
fn editor_5mb_typing_end() {
    typing_at_end(5);
}

fn many_lines_note(lines: usize) -> String {
    let mut s = String::with_capacity(lines * 20);
    for i in 0..lines {
        s.push_str(&format!("Line {i} with some words and `code`\n"));
    }
    s
}

fn typing_many_lines(lines: usize, pos: u8) {
    typing_spaced(lines, pos, [1.0; 3]);
}

fn typing_spaced(lines: usize, pos: u8, spacing: [f32; 3]) {
    let fx = Fx::new();
    let text = many_lines_note(lines);
    let p = fx.notes().join("Many.md");
    std::fs::write(&p, &text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    [
        o.config.line_spacing,
        o.config.heading_spacing,
        o.config.list_spacing,
    ] = spacing;
    let mut h = harness(o);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    for _ in 0..10 {
        frame(&mut h, vec![]);
    }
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
    for _ in 0..60 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let at = match pos {
        0 => 0,
        1 => text.len() / 2,
        _ => text.len(),
    };
    let at = (0..=at)
        .rev()
        .find(|&i| text.is_char_boundary(i))
        .unwrap_or(0);
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(at..at);
    for _ in 0..10 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (mut typed, mut after) = (Vec::new(), Vec::new());
    for _ in 0..40 {
        typed.push(frame(&mut h, vec![Event::Text("a".into())]));
        after.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(20));
    }
    eprintln!(
        "[{lines} lines, pos {pos}, spacing {spacing:?}] key frame {}; next frame {}",
        med(typed),
        med(after)
    );
}

#[test]
fn editor_100k_lines_typing_start() {
    typing_many_lines(100_000, 0);
}
#[test]
fn editor_100k_lines_typing_end() {
    typing_many_lines(100_000, 2);
}
#[test]
fn editor_line_spacing_typing() {
    for spacing in [[1.0; 3], [1.5, 1.0, 1.0], [1.5, 1.5, 1.5]] {
        typing_spaced(2_000, 1, spacing);
        typing_spaced(100_000, 2, spacing);
    }
}

fn typst_note(mb: usize) -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < mb << 20 {
        s.push_str(&format!(
            "= Section {i}\n\nSome *strong* and _emph_ text with `raw` and #link(\"https://x.org\")[link].\n\n- item one with $a^2 + b^2 = c^2$\n- item two\n\n#let f{i}(x, y: 2) = {{\n  let z = x + y * {i}\n  if z > 4 {{ [big #z] }} else {{ [small] }}\n}}\n\n#f{i}(3, y: 5)\n\n$ integral_0^oo e^(-x^2) dif x = sqrt(pi)/2 $\n\n"
        ));
        i += 1;
    }
    s
}

fn typing_typing_end(mb: usize) {
    typing_typst(mb, "a", "typst end of note");
}

fn typing_typst(mb: usize, keys: &str, what: &str) {
    let what = format!("{mb} MB {what}");
    typing_typst_in(typst_note(mb), ViewMode::Source, 60, keys, &what);
}

fn typing_typst_in(text: String, mode: ViewMode, wait: usize, keys: &str, what: &str) {
    let fx = Fx::new();
    let p = fx.notes().join("Big.typ");
    std::fs::write(&p, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    for _ in 0..10 {
        frame(&mut h, vec![]);
    }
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
    for _ in 0..wait {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let end = text.len();
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(end..end);
    for _ in 0..10 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (mut typed, mut after) = (Vec::new(), Vec::new());
    for c in keys.chars().cycle().take(40) {
        let key = if c == '\n' {
            Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }
        } else {
            Event::Text(c.to_string())
        };
        typed.push(frame(&mut h, vec![key]));
        after.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(20));
    }
    eprintln!(
        "[{what}] key frame {}; next frame {}",
        med(typed),
        med(after)
    );
}

#[test]
fn editor_typst_300kb_typing_with_completion() {
    typing_typst(0, "#imag ", "typst completion popup");
}

#[test]
fn editor_typst_100_pages_split_typing() {
    let text: String = (0..100)
        .map(|i| {
            format!(
                "= Chapter {i}\n\n{}#pagebreak()\n",
                "Some words.\n\n".repeat(15)
            )
        })
        .collect();
    let what = "typst split, 100 pages";
    typing_typst_in(text, ViewMode::Split, 1000, "a\n", what);
}

#[test]
fn editor_typst_1mb_typing_end() {
    typing_typing_end(1);
}
#[test]
fn editor_typst_300kb_typing_end() {
    typing_typing_end(0);
}
fn reload_cost(mb: usize) {
    let (_fx, mut h, p, text) = open(mb, ViewMode::Source);
    let (mut call, mut call_next) = (Vec::new(), Vec::new());
    let (mut wall, mut applied, mut applied_next) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..12 {
        let body = format!("{text}change {i}\n");
        std::fs::write(&p, &body).expect("write");
        std::thread::sleep(Duration::from_millis(4));
        let t0 = Instant::now();
        if i % 2 == 0 {
            h.state_mut().app().state.docs.reload(&p).expect("reload");
            call.push(t0.elapsed());
            call_next.push(frame(&mut h, vec![]));
        } else {
            let waker = h.state_mut().app().state.waker.clone();
            h.state_mut().app().state.docs.reload_async(&p, waker);
            let mut first = None;
            for _ in crate::common::wait_frames() {
                let f = frame(&mut h, vec![]);
                if h.state_mut()
                    .app()
                    .state
                    .docs
                    .get(&p)
                    .is_some_and(|d| d.text == body)
                {
                    first = Some(f);
                    break;
                }
            }
            applied.push(first.expect("reloaded"));
            wall.push(t0.elapsed());
            applied_next.push(frame(&mut h, vec![]));
        }
        for _ in 0..10 {
            frame(&mut h, vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let tag = format!("[{mb} MB reload]");
    eprintln!(
        "{tag} sync call {}; frame after {}",
        med(call),
        med(call_next)
    );
    eprintln!(
        "{tag} async wall {}; applying frame {}; frame after {}",
        med(wall),
        med(applied),
        med(applied_next)
    );
}

#[test]
fn reload_1mb() {
    reload_cost(1);
}

#[test]
fn reload_5mb() {
    reload_cost(5);
}
fn link_open_cost(text: &str, prefetched: bool) -> (usize, Duration, Duration) {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Hub.md"), "# Hub\n\nSee [[Big]].\n").expect("write");
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    for _ in 0..10 {
        frame(&mut h, vec![]);
    }
    if prefetched {
        let hub = fx.notes().join("Hub.md");
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: hub,
            new_tab: true,
            line: None,
        });
        for _ in crate::common::wait_frames() {
            frame(&mut h, vec![]);
            if h.state_mut().app().state.docs.prefetch.has(&p) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            h.state_mut().app().state.docs.prefetch.has(&p),
            "the link target was prefetched"
        );
    }
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    let t0 = Instant::now();
    let mut ui = Duration::ZERO;
    for loading in crate::common::wait_frames() {
        ui += frame(&mut h, vec![]);
        if h.state_mut().app().state.docs.get(&p).is_some() {
            return (loading, ui, t0.elapsed());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("never opened");
}

fn link_open(tag: &str, text: &str) {
    for prefetched in [false, true] {
        let mut rows: Vec<(usize, Duration, Duration)> = Vec::new();
        for _ in 0..7 {
            rows.push(link_open_cost(text, prefetched));
        }
        rows.sort_by_key(|r| r.1);
        let m = &rows[rows.len() / 2];
        eprintln!(
            "[link {tag}] {}: loading frames {}, UI thread until open {:.2} ms, wall {:.2} ms",
            if prefetched { "prefetched" } else { "cold" },
            m.0,
            ms(m.1),
            ms(m.2)
        );
    }
}

#[test]
fn link_open_20kb() {
    link_open("20 KB", &big_note(1)[..20_000]);
}

#[test]
fn link_open_1mb() {
    link_open("1 MB", &big_note(1));
}

fn rust_file(kb: usize) -> String {
    let mut s = String::from("use std::collections::HashMap;\n\n");
    let mut i = 0;
    while s.len() < kb << 10 {
        s.push_str(&format!(
            "/// Item {i}.\npub fn item_{i}(map: &mut HashMap<String, u32>) -> u32 {{\n    let key = \"k{i}\".to_string(); // key\n    *map.entry(key).or_insert({i}) + 42\n}}\n\n"
        ));
        i += 1;
    }
    s
}

fn typing_in_code(codehl: bool) -> (String, String, String) {
    let fx = Fx::new();
    let text = rust_file(250);
    let p = fx.notes().join("big.rs");
    std::fs::write(&p, &text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_codehl = codehl;
    let mut h = harness(o);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    for _ in 0..10 {
        frame(&mut h, vec![]);
    }
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    let t = Instant::now();
    let mut first = Vec::new();
    for _ in 0..3 {
        first.push(frame(&mut h, vec![]));
    }
    let opened = t.elapsed();
    for _ in 0..60 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let mid = text[text.len() / 2..]
        .find("+ 42")
        .map_or(text.len() / 2, |i| text.len() / 2 + i);
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    for _ in 0..20 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (mut typed, mut after) = (Vec::new(), Vec::new());
    for _ in 0..40 {
        typed.push(frame(&mut h, vec![Event::Text("1".into())]));
        after.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(20));
    }
    (
        format!("open 3 frames {:.2} ms", ms(opened)),
        med(typed),
        med(after),
    )
}

#[test]
fn code_file_250kb_typing() {
    for on in [false, true] {
        let (open, key, next) = typing_in_code(on);
        eprintln!(
            "[250 KB .rs, codehl {}] {open}; key frame {key}; next frame {next}",
            if on { "on" } else { "off" }
        );
    }
}

fn math_note() -> String {
    let mut s = String::from("# Formulas\n\n");
    for i in 0..150 {
        s.push_str(&format!(
            "Line {i} with $alpha_{i} + frac(a, {i})$ and $\\frac{{x}}{{{i}}} + \\beta^2$.\n\n$$ sum_(k=0)^{i} x_k^2 + integral_0^1 f(x) dif x $$\n\n"
        ));
    }
    s
}

fn typing_in_math(view: ViewMode, complete: bool) -> (String, String) {
    let fx = Fx::new();
    let text = math_note();
    let p = fx.notes().join("formulas.md");
    std::fs::write(&p, &text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.math_autocomplete = complete;
    let mut h = harness(o);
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
        .push(Command::SetViewMode(view));
    for _ in 0..60 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let mid = text[text.len() / 2..]
        .find("frac(a,")
        .map_or(text.len() / 2, |i| text.len() / 2 + i + 5);
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    for _ in 0..20 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (mut typed, mut after) = (Vec::new(), Vec::new());
    for i in 0..60 {
        let c = ["a", "l", "p", " "][i % 4];
        typed.push(frame(&mut h, vec![Event::Text(c.into())]));
        after.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(20));
    }
    (med(typed), med(after))
}

fn typing_in_display_math(
    lines: usize,
    syntax: MathSyntax,
    view: ViewMode,
    closed: bool,
) -> (String, String, f64, f64) {
    let fx = Fx::new();
    let mut text = String::from("# Open block\n\n$$\n");
    for i in 0..lines {
        text.push_str(&format!("x_{i} + sin alpha + frac(a, {i})\n"));
    }
    if closed {
        text.push_str("$$\n\nAfter the block.\n");
    }
    let p = fx.notes().join("open.md");
    std::fs::write(&p, &text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.minimap = true;
    o.config.math_syntax = syntax;
    let mut h = harness(o);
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
        .push(Command::SetViewMode(view));
    for _ in 0..60 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let mid = if closed {
        text.find("x_3 +").map_or(0, |i| i - 1)
    } else {
        text[text.len() / 2..]
            .find('\n')
            .map_or(text.len() / 2, |i| text.len() / 2 + i)
    };
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    for _ in 0..20 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (mut typed, mut after) = (Vec::new(), Vec::new());
    let (mut settled, mut peak) = (0.0, 0.0f64);
    for i in 0..40 {
        let c = ["a", "l", "p", " "][i % 4];
        typed.push(frame(&mut h, vec![Event::Text(c.into())]));
        after.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(20));
        peak = peak.max(rss_mb());
        if i == 10 {
            settled = rss_mb();
        }
    }
    (med(typed), med(after), settled, peak)
}

fn rss_mb() -> f64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let pages = s
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<f64>().ok());
    pages.unwrap_or(0.0) * 4096.0 / 1_048_576.0
}

#[test]
fn math_typing_after_an_unclosed_display_block() {
    for lines in [2_000, 100_000] {
        for syntax in [MathSyntax::Auto, MathSyntax::Typst] {
            let (key, next, ..) = typing_in_display_math(lines, syntax, ViewMode::Source, false);
            eprintln!(
                "[unclosed $$, {lines} lines below, minimap on, {syntax:?}] key frame {key}; next frame {next}"
            );
        }
    }
}

#[test]
fn math_typing_in_the_head_of_a_long_closed_display_block() {
    for lines in [3_000, 20_000] {
        for syntax in [MathSyntax::Auto, MathSyntax::Typst] {
            let (key, next, ..) = typing_in_display_math(lines, syntax, ViewMode::Source, true);
            eprintln!(
                "[closed $$ of {lines} lines, typing in its first 8 KiB, minimap on, {syntax:?}] key frame {key}; next frame {next}"
            );
        }
    }
}

#[test]
fn math_typing_after_an_unclosed_display_block_in_split_view() {
    let lines = 100_000;
    let (key, next, settled, peak) =
        typing_in_display_math(lines, MathSyntax::Auto, ViewMode::Split, false);
    eprintln!(
        "[unclosed $$, {lines} lines below, Split] key frame {key}; next frame {next}; rss after 10 keys {settled:.0} MB, peak {peak:.0} MB"
    );
    assert!(
        peak - settled < 100.0,
        "memory keeps growing while typing: {settled:.0} MB after 10 keys, {peak:.0} MB peak"
    );
}

#[test]
fn math_note_typing_in_a_formula() {
    for view in [ViewMode::Source, ViewMode::Live] {
        for complete in [false, true] {
            let (key, next) = typing_in_math(view, complete);
            eprintln!(
                "[math note 300 formulas, {view:?}, autocomplete {complete}] key frame {key}; next frame {next}"
            );
        }
    }
}

#[test]
fn heading_completion_key_to_list_50k() {
    use egui_kittest::kittest::Queryable;
    let fx = Fx::new();
    let big = fx.notes().join("z_notes");
    for d in 0..50 {
        let dir = big.join(format!("d{d:02}"));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for i in 0..1000 {
            std::fs::write(
                dir.join(format!("Note_{d}_{i}.md")),
                format!("# Alpha {d} {i}\n\n## Tasks\n\n# Beta {d} {i}\n\n## Chores {d} {i}\n"),
            )
            .expect("write note");
        }
    }
    let p = fx.notes().join("T.md");
    std::fs::write(&p, "").expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    assert!(
        h.state_mut()
            .app()
            .state
            .indexer
            .wait_idle(Duration::from_secs(300)),
        "indexed"
    );
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.get_by_role(egui::Role::MultilineTextInput).click();
    settle(&mut h);
    for (typed, last, want) in [
        ("[[Note_7_777", "#", "Chores 7 777"),
        ("[[Note_7_777#Beta 7 777", "#", "Chores 7 777"),
        ("[[#", "#Chores 7 777", "Chores 7 777"),
        ("[[#", "# Alpha 9 999", "Alpha 9 999"),
    ] {
        let mut ms_all = Vec::new();
        for _ in 0..5 {
            h.get_by_role(egui::Role::MultilineTextInput)
                .type_text(typed);
            for _ in 0..30 {
                h.step();
                std::thread::sleep(Duration::from_millis(10));
            }
            h.get_by_role(egui::Role::MultilineTextInput)
                .type_text(last);
            let t = Instant::now();
            let mut worst = Duration::ZERO;
            let mut found = false;
            while !found && t.elapsed() < Duration::from_secs(5) {
                let f = Instant::now();
                h.step();
                worst = worst.max(f.elapsed());
                found = h.query_all_by_label_contains(want).next().is_some()
                    && h.query_all_by_label_contains("Listing ").next().is_none();
                std::thread::sleep(Duration::from_millis(1));
            }
            ms_all.push(found.then(|| (ms(t.elapsed()), ms(worst))));
            h.key_press(egui::Key::Escape);
            h.step();
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.step();
            h.key_press(egui::Key::Backspace);
            settle(&mut h);
        }
        eprintln!(
            "PERF heading completion 50k {typed:?}+{last:?} (key to list ms, worst frame ms): {ms_all:?}"
        );
    }
}
