use crate::common::*;
use crate::general::stats;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_app_core::terminal::Phase;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn frame(h: &mut H, events: Vec<Event>) -> (Duration, bool) {
    let ctx = h.ctx.clone();
    ctx.disable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1700.0, 1100.0),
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
    let again = out
        .viewport_output
        .values()
        .any(|v| v.repaint_delay == Duration::ZERO);
    ctx.enable_accesskit();
    (d, again)
}

fn key(k: Key, m: Modifiers) -> Event {
    Event::Key {
        key: k,
        physical_key: Some(k),
        pressed: true,
        repeat: false,
        modifiers: m,
    }
}

fn run(h: &mut H, n: usize, gap_ms: u64) -> (Vec<Duration>, usize) {
    let mut times = Vec::new();
    let mut again = 0;
    for _ in 0..n {
        let (d, a) = frame(h, vec![]);
        times.push(d);
        again += usize::from(a);
        std::thread::sleep(Duration::from_millis(gap_ms));
    }
    (times, again)
}

#[test]
fn terminal_idle_and_output_flood_frames() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.terminal_shell = "/bin/sh".into();
    let mut h = harness(o);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::NewTerminal);
    let t = Instant::now();
    loop {
        frame(&mut h, vec![]);
        let st = &mut h.state_mut().app().state;
        let tab = st.tabs.active_tab().map_or(0, |t| t.id);
        if st.terms.get(tab).is_some_and(|s| s.phase == Phase::Running) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "shell did not start");
        std::thread::sleep(Duration::from_millis(5));
    }
    let size = {
        let st = &mut h.state_mut().app().state;
        let tab = st.tabs.active_tab().map_or(0, |t| t.id);
        st.terms
            .get(tab)
            .map_or((0, 0), |s| (s.screen.cols, s.screen.rows))
    };
    for _ in 0..40 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (idle, idle_again) = run(&mut h, 300, 2);
    println!(
        "terminal idle frame, {}x{} cells: {}, {idle_again} of 300 frames asked for another",
        size.0,
        size.1,
        stats(idle)
    );
    frame(
        &mut h,
        vec![
            Event::Text("yes 'flood 0123456789 abcdefghijklmnopqrstuvwxyz ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789 abcdefghijklmnopqrstuvwxyz ABCDEFGHIJKLMNOPQRSTUVWXYZ'".into()),
            key(Key::Enter, Modifiers::NONE),
        ],
    );
    let wall = Instant::now();
    let (flood, flood_again) = run(&mut h, 300, 4);
    println!(
        "terminal `yes` flood frame, {}x{} cells: {}, {flood_again} of 300 frames asked for another, {:.2} s for 300 frames",
        size.0,
        size.1,
        stats(flood),
        wall.elapsed().as_secs_f64()
    );
    frame(&mut h, vec![key(Key::C, Modifiers::CTRL)]);
    let t = Instant::now();
    loop {
        frame(&mut h, vec![]);
        let st = &mut h.state_mut().app().state;
        let tab = st.tabs.active_tab().map_or(0, |t| t.id);
        let text = st
            .terms
            .get(tab)
            .map(|s| s.screen.text())
            .unwrap_or_default();
        if !text
            .lines()
            .rev()
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .starts_with("flood")
        {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "Ctrl+C did not stop the flood"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
