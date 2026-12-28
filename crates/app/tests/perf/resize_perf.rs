use crate::common::*;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

type H = egui_kittest::Harness<'static, Slot>;

fn frame(h: &mut H, size: egui::Vec2) -> Duration {
    let ctx = h.ctx.clone();
    ctx.disable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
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

fn stats(mut v: Vec<Duration>) -> String {
    v.sort();
    let ms = |i: usize| v[i].as_secs_f64() * 1e3;
    format!(
        "med {:.2} p90 {:.2} max {:.2} ms",
        ms(v.len() / 2),
        ms(v.len() * 9 / 10),
        ms(v.len() - 1)
    )
}

fn drag(name: &str, notes: &[(&str, String)], mode: ViewMode, panes: bool) {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for (file, text) in notes {
        let path = fx.notes().join(file);
        std::fs::write(&path, text).expect("write");
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path,
            new_tab: true,
            line: None,
        });
        h.step();
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::SetViewMode(mode));
        h.step();
    }
    if panes {
        let ids: Vec<u64> = h
            .state_mut()
            .app()
            .state
            .tabs
            .tabs
            .iter()
            .map(|t| t.id)
            .collect();
        for id in &ids[1..] {
            split_off(&mut h.state_mut().app().state, *id);
            h.step();
        }
    }
    wait_background_idle(&mut h);
    let base = egui::vec2(1400.0, 800.0);
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(1) {
        frame(&mut h, base);
        std::thread::sleep(Duration::from_millis(4));
    }
    let still: Vec<_> = (0..60).map(|_| frame(&mut h, base)).collect();
    let mut wide = Vec::new();
    let mut tall = Vec::new();
    for k in 0..120 {
        let d = 7.0 * (k as f32 - 60.0).abs();
        wide.push(frame(&mut h, base - egui::vec2(420.0 - d, 0.0)));
        std::thread::sleep(Duration::from_millis(4));
    }
    for k in 0..60 {
        let d = 7.0 * (k as f32 - 30.0).abs();
        tall.push(frame(&mut h, base - egui::vec2(0.0, 210.0 - d)));
        std::thread::sleep(Duration::from_millis(4));
    }
    let after: Vec<_> = (0..30).map(|_| frame(&mut h, base)).collect();
    println!(
        "resize {name} {mode:?}: still {}; width {}; height {}; after {}",
        stats(still),
        stats(wide),
        stats(tall),
        stats(after)
    );
}

fn mixed(kb: usize) -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < kb << 10 {
        s.push_str(&format!(
            "## Section {i}\n\nParagraph {i}: Lorem ipsum **dolor** sit amet, *consectetur* adipiscing elit, sed do eiusmod tempor [[Ideas]] incididunt ut labore et dolore `code` magna aliqua, $x^{i}$ and a [link](https://example.org) that wraps over a few rows of text in every pane.\n\n- item one {i}\n- [ ] task {i}\n\n```rust\nfn main() {{ println!(\"{i}\"); }}\n```\n\n| a | b | c |\n|---|---|---|\n| {i} | a longer cell that has to wrap when narrow | 3 |\n\n"
        ));
        i += 1;
    }
    s
}

fn diagrams() -> String {
    (0..12)
        .map(|i| format!("Text {i}\n\n```mermaid\nflowchart LR\n  A{i}[Start] --> B{{Choice}} --> C[End]\n```\n\n"))
        .collect()
}

fn typst(pages: usize) -> String {
    (0..pages)
        .map(|i| format!("= Chapter {i}\n#lorem(400)\n$ sum_(k=0)^n k = {i} $\n#pagebreak()\n"))
        .collect()
}

#[test]
fn resizing_the_window() {
    let one = |name: &str, file: &str, text: String, mode| {
        drag(name, &[(file, text)], mode, false);
    };
    one("empty", "E.md", String::new(), ViewMode::Source);
    one("100 KB", "Big.md", mixed(100), ViewMode::Source);
    one("100 KB", "Big.md", mixed(100), ViewMode::Live);
    one("100 KB", "Big.md", mixed(100), ViewMode::Preview);
    one("100 KB", "Big.md", mixed(100), ViewMode::Split);
    one("5 MB", "Big.md", mixed(5120), ViewMode::Source);
    one("5 MB", "Big.md", mixed(5120), ViewMode::Preview);
    one("5 MB", "Big.md", mixed(5120), ViewMode::Split);
    one("12 diagrams", "D.md", diagrams(), ViewMode::Preview);
    one("Typst 30 pages", "T.typ", typst(30), ViewMode::Preview);
    one("Typst 30 pages", "T.typ", typst(30), ViewMode::Split);
    let three = ["A.md", "B.md", "C.md"].map(|n| (n, mixed(100)));
    drag("3 panes 100 KB", &three, ViewMode::Split, true);
}
