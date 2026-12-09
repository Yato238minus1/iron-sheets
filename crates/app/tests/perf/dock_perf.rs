use crate::common::*;
use crate::general::{frame, quiet, stats};
use iron_sheets::command::Command;

#[test]
fn dock_idle_frame_three_leaves_sixty_tabs() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for k in 0..60 {
        let p = fx.notes().join(format!("Tab note {k:02}.md"));
        std::fs::write(&p, "text\n").expect("write");
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        h.step();
    }
    settle(&mut h);
    let ids: Vec<u64> = h.state_mut().app().state.tabs.tabs.iter().map(|t| t.id).collect();
    for id in [ids[0], ids[1]] {
        h.state_mut().app().state.ui.dock.split_off(id);
        settle(&mut h);
    }
    assert_eq!(h.state_mut().app().state.ui.dock.leaves(), 3);
    quiet(&mut h);
    let idle: Vec<_> = (0..300).map(|_| frame(&mut h, vec![])).collect();
    println!("dock idle frame, 3 leaves / 60 tabs: {}", stats(idle));
}
