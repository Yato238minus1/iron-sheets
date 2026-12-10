use crate::common::*;
use crate::general::{frame, quiet, stats};
use egui::Event;
use iron_sheets::command::Command;
use std::time::{Duration, Instant};

type H = egui_kittest::Harness<'static, Slot>;

const NOTES: usize = 5000;
const LINKS: usize = 4;

fn workspace(fx: &Fx) -> std::path::PathBuf {
    let dir = fx.dir.path().join("graph");
    std::fs::create_dir_all(&dir).expect("mkdir");
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    for i in 0..NOTES {
        let mut text = format!("#topic{}\n\n", i % 12);
        for _ in 0..LINKS {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            text.push_str(&format!("[[Note {}]] ", seed % NOTES as u64));
        }
        std::fs::write(dir.join(format!("Note {i}.md")), text).expect("write");
    }
    dir
}

fn st(h: &mut H) -> &mut iron_sheets::state::AppState {
    &mut h.state_mut().app().state
}

fn graph_ready(h: &mut H) {
    let t = Instant::now();
    loop {
        frame(h, vec![]);
        let g = &mut h.state_mut().app().state.ui.graph;
        if g.graph().is_some_and(|g| g.nodes.len() >= NOTES) && !g.busy() {
            return;
        }
        assert!(t.elapsed() < Duration::from_secs(120), "graph settles");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn graph_frames_5000_notes_20000_links() {
    let fx = Fx::new();
    let dir = workspace(&fx);
    let mut h = harness(fx.opts(vec![dir]));
    assert!(st(&mut h).indexer.wait_idle(Duration::from_secs(60)));
    quiet(&mut h);
    let before: Vec<_> = (0..200).map(|_| frame(&mut h, vec![])).collect();
    st(&mut h).commands.push(Command::OpenGraph);
    let t = Instant::now();
    let mut layout = Vec::new();
    while !st(&mut h)
        .ui
        .graph
        .graph()
        .is_some_and(|g| g.nodes.len() >= NOTES)
    {
        frame(&mut h, vec![]);
        assert!(t.elapsed() < Duration::from_secs(60), "first snapshot");
        std::thread::sleep(Duration::from_millis(2));
    }
    let first = t.elapsed();
    for _ in 0..100 {
        layout.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(5));
    }
    graph_ready(&mut h);
    let settle = t.elapsed();
    let edges = st(&mut h).ui.graph.graph().map_or(0, |g| g.edges.len());
    quiet(&mut h);
    let idle: Vec<_> = (0..200).map(|_| frame(&mut h, vec![])).collect();
    let center = {
        let g = &st(&mut h).ui.graph;
        let p = g.graph().map(|gr| gr.nodes[0].path.clone()).expect("node");
        g.screen_of(&p).expect("on screen")
    };
    let hover: Vec<_> = (0..200)
        .map(|k| {
            frame(
                &mut h,
                vec![Event::PointerMoved(
                    center + egui::vec2((k % 7) as f32, 0.0),
                )],
            )
        })
        .collect();
    let zoom: Vec<_> = (0..60)
        .map(|_| {
            frame(
                &mut h,
                vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 40.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                }],
            )
        })
        .collect();
    let zoomed: Vec<_> = (0..100).map(|_| frame(&mut h, vec![])).collect();
    println!(
        "graph {NOTES} notes / {edges} links: first snapshot {:.0} ms, settled {:.0} ms",
        first.as_secs_f64() * 1e3,
        settle.as_secs_f64() * 1e3
    );
    println!("  frame without the graph: {}", stats(before));
    println!("  frame while the layout runs: {}", stats(layout));
    println!("  frame settled, whole graph in view: {}", stats(idle));
    println!("  frame with pointer moves (hover): {}", stats(hover));
    println!("  frame while zooming in: {}", stats(zoom));
    println!("  frame zoomed in, labels: {}", stats(zoomed));
}
