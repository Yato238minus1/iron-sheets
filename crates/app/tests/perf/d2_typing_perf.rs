use crate::common::*;
use crate::general::{frame, quiet, stats};
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

fn typing(name: &str, text: &str, caret: usize) {
    typing_with(name, text, caret, true);
}

fn typing_with(name: &str, text: &str, caret: usize, lists: bool) {
    let fx = Fx::new();
    let p = fx.notes().join(name);
    std::fs::write(&p, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.completion_on_type = lists;
    let mut h = harness(o);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Source));
    quiet(&mut h);
    let st = &mut h.state_mut().app().state;
    st.tabs.active_tab_mut().expect("tab").pending_cursor = Some(caret..caret);
    quiet(&mut h);
    let (mut typed, mut after) = (Vec::new(), Vec::new());
    for i in 0..60 {
        let key = if i % 8 == 7 { " " } else { "a" };
        typed.push(frame(&mut h, vec![egui::Event::Text(key.into())]));
        for _ in 0..4 {
            after.push(frame(&mut h, vec![]));
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    eprintln!(
        "[{name}] key frame {}; frames after {}",
        stats(typed),
        stats(after)
    );
}

#[test]
fn d2_typing_in_2000_lines() {
    let rows: String = (0..2000)
        .map(|i| format!("n{i} -> n{}: step {i}\n", i + 1))
        .collect();
    let at = rows.find("n1000 ->").expect("row");
    typing("plain.txt", &rows, at);
    typing("graph.d2", &rows, at);
    typing_with("nolist.d2", &rows, at, false);
    let r = format!("# N\n\n```rust\n{rows}```\n");
    typing("rust.md", &r, at + 14);
    let (a, b) = rows.split_at(at);
    let head = format!("# N\n\n```d2\n{a}");
    typing("fence.md", &format!("{head}{b}```\n"), head.len());
}
