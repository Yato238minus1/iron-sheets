use crate::common::*;
use crate::general::{frame, stats};
use egui::Event;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use std::time::{Duration, Instant};

fn complex_svg(kb: usize) -> String {
    let mut s = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 1200" width="1600" height="1200">
<defs>
  <linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#1971c2"/><stop offset="1" stop-color="#ffc9c9"/></linearGradient>
  <filter id="blur"><feGaussianBlur stdDeviation="2"/></filter>
</defs>
"##,
    );
    let mut i = 0usize;
    while s.len() < kb << 10 {
        let (x, y) = ((i * 37) % 1500, (i * 53) % 1100);
        s.push_str(&format!(
            "<g transform=\"translate({x} {y}) rotate({r})\" opacity=\"0.8\">\n  <path d=\"M0 0 C 20 -30, 60 -30, 80 0 S 140 30, 160 0 L 160 40 Q 80 80 0 40 Z\" fill=\"url(#g)\" stroke=\"#1e1e1e\" stroke-width=\"1.5\"/>\n  <circle cx=\"30\" cy=\"20\" r=\"8\" fill=\"#2f9e44\"{f}/>\n  <text x=\"10\" y=\"60\" font-size=\"12\">item {i}</text>\n</g>\n",
            r = i % 360,
            f = if i.is_multiple_of(50) { " filter=\"url(#blur)\"" } else { "" },
        ));
        i += 1;
    }
    s.push_str("</svg>\n");
    s
}

#[test]
fn svg_200kb_typing_and_render() {
    let fx = Fx::new();
    let text = complex_svg(200);
    let p = fx.notes().join("big.svg");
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
    let t = Instant::now();
    let mut opened = Duration::ZERO;
    for k in 0..3 {
        frame(&mut h, vec![]);
        if k == 1 {
            opened = t.elapsed();
        }
    }
    let ready = |h: &mut crate::common::Slot| {
        let p = &h.app().state.ui.excalidraw_preview;
        p.in_flight() == 0 && p.textures() == 1
    };
    while !ready(h.state_mut()) && t.elapsed() < Duration::from_secs(30) {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(ready(h.state_mut()), "no picture");
    let first_render = t.elapsed();
    let mid = text[text.len() / 2..]
        .find("item ")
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
    let t = Instant::now();
    let mut started = false;
    while t.elapsed() < Duration::from_secs(30) {
        frame(&mut h, vec![]);
        let busy = h.state_mut().app().state.ui.excalidraw_preview.in_flight() > 0;
        if busy {
            started = true;
        } else if started {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(started && ready(h.state_mut()), "not drawn again");
    let rerender = t.elapsed();
    eprintln!(
        "[200 KB .svg, split] open 2 frames {:.2} ms; first render ready {:.0} ms; key frame {}; next frame {}; re-render after typing (incl. 300 ms debounce) {:.0} ms",
        opened.as_secs_f64() * 1e3,
        first_render.as_secs_f64() * 1e3,
        stats(typed),
        stats(after),
        rerender.as_secs_f64() * 1e3
    );
    h.step();
    for _ in 0..3 {
        h.get_by_label("+").click();
        h.step();
    }
    h.step();
    assert!(h.query_by_label("195%").is_some(), "zoomed in three times");
    let t = Instant::now();
    let mut started = false;
    while t.elapsed() < Duration::from_secs(30) {
        frame(&mut h, vec![]);
        let busy = h.state_mut().app().state.ui.excalidraw_preview.in_flight() > 0;
        if started && !busy {
            break;
        }
        started |= busy;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(started && ready(h.state_mut()), "no sharp picture");
    eprintln!(
        "[200 KB .svg] sharp picture after a zoom (incl. 250 ms pause) {:.0} ms",
        t.elapsed().as_secs_f64() * 1e3
    );
}
