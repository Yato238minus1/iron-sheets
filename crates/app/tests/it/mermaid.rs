use crate::common::*;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::{ThemePref, ViewMode};
use std::time::Duration;

type H = Harness<'static, Slot>;

const NOTE: &str = "# Diagrams\n\n```mermaid\nflowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C[Done]\n  B -->|no| A\n```\n\n```mermaid\nsequenceDiagram\n  Alice->>Bob: Hello\n  Bob-->>Alice: Hi\n```\n\n```mermaid\nthis is not a diagram\n```\n";

fn open(on: bool) -> (Fx, H) {
    let fx = Fx::new();
    let p = fx.notes().join("M.md");
    std::fs::write(&p, NOTE).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = ThemePref::Dark;
    o.config.render_mermaid = on;
    let mut h = harness_dt(o, 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(50));
    }
    (fx, h)
}

fn heights(h: &mut H) -> Vec<f32> {
    let mut v: Vec<_> = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .block_rects
        .iter()
        .map(|(i, r)| (*i, r.height()))
        .collect();
    v.sort_by_key(|(i, _)| *i);
    v.into_iter().map(|(_, h)| h).collect()
}

#[test]
fn diagrams_render_and_errors_fall_back() {
    let (_fx, mut h) = open(true);
    let hs = heights(&mut h);
    assert_eq!(hs.len(), 4, "{hs:?}");
    assert!(hs[1] > 90.0 && hs[2] > 90.0, "{hs:?}");
    shot(&mut h, "mermaid-dark");
    let on_err = hs[3];
    let (_fx2, mut off) = open(false);
    let hs_off = heights(&mut off);
    shot(&mut off, "mermaid-off");
    assert!(on_err > hs_off[3] + 8.0, "{on_err} vs {hs_off:?}");
}

const ONE: &str = "# Diagram\n\nText above.\n\n```mermaid\nflowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C[Done]\n```\n\nText below.\n";

fn open_one() -> (Fx, H) {
    let fx = Fx::new();
    let p = fx.notes().join("One.md");
    std::fs::write(&p, ONE).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = ThemePref::Dark;
    let mut h = harness_dt(o, 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    for _ in 0..200 {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
        if heights(&mut h).get(2).is_some_and(|x| *x > 60.0) && idle(&mut h) {
            break;
        }
    }
    (fx, h)
}

fn idle(h: &mut H) -> bool {
    background_work(h).is_empty()
}

fn rects(h: &mut H) -> Vec<egui::Rect> {
    let mut v = h.state_mut().app().state.ui.md_preview.block_rects.clone();
    v.sort_by_key(|(i, _)| *i);
    v.into_iter().map(|(_, r)| r).collect()
}

fn started(h: &mut H) -> usize {
    h.state_mut().app().state.ui.md_preview.images_started()
}

#[test]
fn toggling_the_sidebar_keeps_the_diagram_without_a_new_render() {
    let (_fx, mut h) = open_one();
    let before = started(&mut h);
    let w0 = rects(&mut h)[2].width();
    for k in 0..2 {
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::ToggleSidebar);
        for f in 0..30 {
            h.step();
            std::thread::sleep(Duration::from_millis(10));
            let r = rects(&mut h);
            assert!(
                r.len() == 4 && r[2].height() > 60.0,
                "toggle {k} frame {f}: {r:?}"
            );
            assert!(
                !prev_hits(&mut h).iter().any(|l| l == "diagram-blank"),
                "toggle {k} frame {f}: the diagram background without its image"
            );
        }
    }
    shot(&mut h, "mermaid-sidebar-toggled");
    assert_eq!(
        started(&mut h),
        before,
        "a width change started a new render"
    );
    assert!(w0 > 60.0);
}

#[test]
fn zooming_keeps_the_diagram_under_the_text_above_in_every_frame() {
    let fx = Fx::new();
    let p = fx.notes().join("Long.md");
    let filler = "Some filler line of text in a paragraph.\n\n".repeat(30);
    let above = "Some filler line of text in a paragraph.\n\n".repeat(40);
    std::fs::write(&p, format!("{above}{ONE}{filler}")).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = ThemePref::Dark;
    let mut h = harness_dt(o, 1.0 / 60.0);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let diagram = |h: &mut H| {
        let r = rects(h);
        r.iter().copied().find(|r| r.height() > 60.0)
    };
    for _ in 0..300 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
        if diagram(&mut h).is_some() && idle(&mut h) {
            break;
        }
    }
    h.event(egui::Event::PointerMoved(egui::pos2(680.0, 400.0)));
    for _ in 0..200 {
        if diagram(&mut h).is_some_and(|d| d.top() < 450.0) && idle(&mut h) {
            break;
        }
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -60.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..30 {
        h.step();
    }
    let d = diagram(&mut h).expect("diagram painted");
    shot(&mut h, "mermaid-zoom-start");
    let img = render(&mut h);
    let bg = img.get_pixel(d.min.x as u32 + 3, d.min.y as u32 + 3).0;
    let before = started(&mut h);
    let mut rerender = false;
    for (k, cmd) in [Some(1.15f32), None, Some(1.15), None, Some(1.0 / 1.15)]
        .into_iter()
        .enumerate()
    {
        let st = &mut h.state_mut().app().state;
        match cmd {
            Some(_) => {}
            None if k == 1 => st.commands.push(Command::ZoomIn),
            None => st.commands.push(Command::ZoomOut),
        }
        for f in 0..25 {
            if let Some(z) = cmd.filter(|_| f < 6) {
                h.event(egui::Event::Zoom(z));
            }
            h.step();
            std::thread::sleep(Duration::from_millis(16));
            let hits = h.state_mut().app().state.ui.md_preview.hits.clone();
            let Some(d) = hits.iter().find(|(_, l)| l == "diagram").map(|(r, _)| *r) else {
                panic!("zoom {k} frame {f}: the fence is not drawn as a diagram: {hits:?}");
            };
            assert!(
                !prev_hits(&mut h).iter().any(|l| l == "diagram-blank"),
                "zoom {k} frame {f}: the diagram background without its image"
            );
            let img = render(&mut h);
            let ppp = h.ctx.pixels_per_point();
            let inside = d.expand(2.0);
            let mut stray = 0;
            for y in 0..img.height() {
                for x in 0..img.width() {
                    let q = egui::pos2(x as f32 / ppp, y as f32 / ppp);
                    if !inside.contains(q) && img.get_pixel(x, y).0 == bg {
                        stray += 1;
                    }
                }
            }
            if stray > 200 {
                shot(&mut h, &format!("mermaid-zoom-stray-{k}-{f}"));
            }
            assert!(
                stray <= 200,
                "zoom {k} frame {f}: {stray} pixels of the diagram background outside {d:?}"
            );
            if started(&mut h) > before {
                rerender = true;
            }
        }
    }
    assert!(rerender, "the zoom never crossed a pending re-render");
}

fn render(h: &mut H) -> image::RgbaImage {
    let _g = GPU_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    h.render().expect("render")
}

fn prev_hits(h: &mut H) -> Vec<String> {
    let m = &h.state_mut().app().state.ui.md_preview;
    m.hits.iter().map(|(_, l)| l.clone()).collect()
}

fn many_diagrams() -> String {
    let chain = |n: usize, dir: &str| {
        let mut s = format!("```mermaid\nflowchart {dir}\n");
        for k in 0..n {
            s.push_str(&format!(
                "  N{k}[Step {k}] --> N{}[Step {}]\n",
                k + 1,
                k + 1
            ));
        }
        s.push_str("```\n\n");
        s
    };
    let filler = "A paragraph of filler text between the diagrams.\n\n".repeat(12);
    let mut s = String::from("# Many\n\n");
    for (n, dir) in [
        (4, "TD"),
        (16, "TD"),
        (5, "LR"),
        (9, "TD"),
        (3, "LR"),
        (14, "TD"),
    ] {
        s.push_str(&filler);
        s.push_str(&chain(n, dir));
    }
    s.push_str(&filler);
    s
}

fn open_many(jump_to_end: bool, view: ViewMode, tail: usize) -> (Fx, H, std::path::PathBuf) {
    let fx = Fx::new();
    let p = fx.notes().join("Many.md");
    let tail = "A paragraph after the last diagram.\n\n".repeat(tail);
    std::fs::write(&p, many_diagrams() + &tail).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = ThemePref::Dark;
    let mut h = harness_dt(o, 1.0 / 60.0);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(view));
    let x = if view == ViewMode::Split {
        300.0
    } else {
        550.0
    };
    if jump_to_end {
        for _ in wait_frames() {
            h.step();
            if h.state_mut()
                .app()
                .state
                .ui
                .md_preview
                .tops_of(&p)
                .is_some()
            {
                break;
            }
        }
        let st = &mut h.state_mut().app().state;
        st.tabs.active_tab_mut().expect("tab").preview_scroll.force = Some(1e6);
        for _ in 0..3 {
            h.step();
        }
    } else {
        wait_quiet_frames(&mut h, 5);
    }
    h.event(egui::Event::PointerMoved(egui::pos2(x, 400.0)));
    (fx, h, p)
}

fn wheel(h: &mut H, dy: f32) {
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
}

fn shown(h: &mut H) -> (f32, f32, f32) {
    let st = &h.state_mut().app().state;
    let s = &st.tabs.active_tab().expect("tab").preview_scroll;
    (s.shown, s.viewport_h, s.content_h)
}

#[derive(Default)]
struct Watch {
    sizes: std::collections::HashMap<usize, egui::Vec2>,
    texts: std::collections::HashMap<usize, usize>,
    last: Vec<(usize, egui::Rect)>,
    strict: bool,
    pace: Duration,
    finish_work: bool,
}

fn check_frame(h: &mut H, p: &std::path::Path, w: &mut Watch, what: &str) {
    let (top, vh, _) = shown(h);
    let m = &h.state_mut().app().state.ui.md_preview;
    let tops = m.tops_of(p).expect("tops").to_vec();
    let mut painted = m.block_rects.clone();
    painted.sort_by_key(|(i, _)| *i);
    let blank = m.hits.iter().any(|(_, l)| l == "diagram-blank");
    let diagrams: Vec<egui::Rect> = m
        .hits
        .iter()
        .filter(|(_, l)| l == "diagram")
        .map(|(r, _)| *r)
        .collect();
    let labels = |d: &egui::Rect| {
        m.hits
            .iter()
            .filter(|(r, l)| l == "diagram-text" && d.contains_rect(*r))
            .count()
    };
    let texts: std::collections::HashMap<usize, usize> = painted
        .iter()
        .filter_map(|(i, r)| Some((*i, labels(diagrams.iter().find(|d| r.contains_rect(**d))?))))
        .collect();
    let last = std::mem::replace(&mut w.last, painted.clone());
    if !w.strict {
        for (i, r) in &painted {
            if let Some(d) = diagrams.iter().find(|d| r.contains_rect(**d)) {
                w.sizes.insert(*i, d.size());
                w.texts.insert(*i, texts[i]);
            }
        }
        return;
    }
    let want: Vec<usize> = (0..tops.len())
        .filter(|&i| tops[i] < top + vh - 1.0 && tops.get(i + 1).is_none_or(|n| *n > top + 1.0))
        .collect();
    let missing: Vec<usize> = want
        .iter()
        .copied()
        .filter(|i| !painted.iter().any(|(k, _)| k == i))
        .collect();
    let clip = painted.first().map(|(i, r)| {
        let y = r.top() - tops[*i] + top;
        y..y + vh
    });
    let moves: Vec<(usize, f32)> = painted
        .iter()
        .filter_map(|(i, r)| {
            let (_, o) = last.iter().find(|(k, _)| k == i)?;
            let c = clip.clone()?;
            (r.bottom() > c.start && r.top() < c.end && o.bottom() > c.start && o.top() < c.end)
                .then(|| (*i, r.top() - o.top()))
        })
        .collect();
    let spread = moves.iter().map(|m| m.1).fold(f32::MIN, f32::max)
        - moves.iter().map(|m| m.1).fold(f32::MAX, f32::min);
    let steady = !w.sizes.is_empty();
    let bad = !missing.is_empty() || blank || (steady && moves.len() > 1 && spread > 0.5);
    if bad {
        shot(h, &format!("mermaid-scroll-fail-{what}"));
    }
    assert!(
        missing.is_empty(),
        "{what}: blocks {missing:?} of {want:?} not painted"
    );
    assert!(
        !blank,
        "{what}: a diagram painted its background without the image"
    );
    assert!(
        !steady || moves.len() < 2 || spread <= 0.5,
        "{what}: visible blocks moved against each other: {moves:?}"
    );
    for (i, r) in &painted {
        let Some(size) = w.sizes.get(i) else { continue };
        let Some(d) = diagrams.iter().find(|d| r.contains_rect(**d)) else {
            shot(h, &format!("mermaid-scroll-fail-{what}"));
            panic!("{what}: block {i} is not painted as a diagram");
        };
        assert!(
            (d.size() - *size).length() < 0.5,
            "{what}: block {i} diagram {:?}, final {size:?}",
            d.size()
        );
        assert_eq!(texts.get(i), w.texts.get(i), "{what}: block {i} labels");
    }
}

fn scroll_through(h: &mut H, p: &std::path::Path, w: &mut Watch, dy: f32, what: &str) {
    w.last.clear();
    for f in 0..2000 {
        let (top, vh, content) = shown(h);
        let done = if dy < 0.0 {
            top + vh >= content - 1.0
        } else {
            top <= 0.5
        };
        if done && f > 0 {
            break;
        }
        wheel(h, dy);
        h.step();
        std::thread::sleep(w.pace);
        check_frame(h, p, w, &format!("{what}-{f}"));
        let finish = w.finish_work;
        for _ in wait_frames().take_while(|_| finish) {
            if background_work(h).is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
            h.step();
            check_frame(h, p, w, &format!("{what}-{f}-work"));
        }
        if !w.strict {
            wait_quiet_frames(h, 2);
            check_frame(h, p, w, what);
        }
    }
}

fn warm(h: &mut H, p: &std::path::Path) -> Watch {
    let mut w = Watch::default();
    scroll_through(h, p, &mut w, -300.0, "warm-down");
    scroll_through(h, p, &mut w, 300.0, "warm-up");
    assert_eq!(w.sizes.len(), 6, "{:?}", w.sizes);
    w.strict = true;
    w
}

#[test]
fn scrolling_away_and_back_keeps_every_diagram_painted_at_its_size() {
    let (_fx, mut h, p) = open_many(false, ViewMode::Preview, 0);
    let mut w = warm(&mut h, &p);
    let before = started(&mut h);
    for dy in [-60.0, 60.0, -240.0, 240.0] {
        scroll_through(&mut h, &p, &mut w, dy, &format!("strict{dy}"));
    }
    assert_eq!(started(&mut h), before, "scrolling started a render");
}

#[test]
fn scrolling_up_from_the_end_paints_every_block_in_every_frame() {
    let (_fx, mut h, p) = open_many(true, ViewMode::Preview, 0);
    let mut w = Watch {
        strict: true,
        pace: Duration::from_millis(16),
        ..Default::default()
    };
    for dy in [60.0, -60.0] {
        scroll_through(&mut h, &p, &mut w, dy, &format!("from-end{dy}"));
    }
}

#[test]
fn scrolling_the_editor_in_split_keeps_every_preview_diagram_painted() {
    let (_fx, mut h, p) = open_many(false, ViewMode::Split, 0);
    let mut w = warm(&mut h, &p);
    for dy in [-60.0, 60.0, -240.0, 240.0] {
        scroll_through(&mut h, &p, &mut w, dy, &format!("split{dy}"));
    }
}

#[test]
fn diagrams_unloaded_off_screen_are_back_before_they_scroll_in() {
    let (_fx, mut h, p) = open_many(false, ViewMode::Preview, 0);
    let mut w = warm(&mut h, &p);
    h.state_mut().app().state.ui.md_preview.keep_textures(1);
    w.finish_work = true;
    scroll_through(&mut h, &p, &mut w, -60.0, "unloaded-down");
}

#[test]
fn heights_are_final_once_every_diagram_has_rendered() {
    let (_fx, mut h, p) = open_many(false, ViewMode::Preview, 0);
    let idle = shown(&mut h).2;
    warm(&mut h, &p);
    let seen = shown(&mut h).2;
    assert!(
        (idle - seen).abs() < 1.0,
        "content height {idle} with every render done, {seen} after scrolling through"
    );
}

#[test]
fn diagrams_finishing_above_the_end_of_a_note_move_nothing_on_screen() {
    let (_fx, mut h, p) = open_many(true, ViewMode::Preview, 30);
    let mut w = Watch {
        strict: true,
        ..Default::default()
    };
    let rest = |h: &mut H| h.state_mut().app().state.ui.md_preview.block_rects.clone();
    let mut last = rest(&mut h);
    for f in 0..120 {
        h.step();
        std::thread::sleep(Duration::from_millis(16));
        check_frame(&mut h, &p, &mut w, &format!("end-idle-{f}"));
        let now = rest(&mut h);
        let moved: Vec<_> = now
            .iter()
            .filter_map(|(i, r)| {
                let (_, o) = last.iter().find(|(k, _)| k == i)?;
                ((r.top() - o.top()).abs() > 0.5).then_some((*i, r.top() - o.top()))
            })
            .collect();
        if !moved.is_empty() {
            shot(&mut h, &format!("mermaid-end-moved-{f}"));
        }
        assert!(
            moved.is_empty(),
            "frame {f}: blocks on screen moved {moved:?}"
        );
        last = now;
    }
}
