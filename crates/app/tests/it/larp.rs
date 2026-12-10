use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::{Command, hidden};
use iron_sheets::state::AppState;
use iron_sheets_app_core::modules::LARP;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn wait_galaxy(h: &mut H) {
    st(h).indexer.wait_idle(Duration::from_secs(10));
    let t0 = Instant::now();
    loop {
        h.step();
        if st(h).ui.galaxy.builder.latest.is_some() && !st(h).ui.galaxy.builder.in_flight {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "galaxy graph did not finish building"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..4 {
        h.step();
    }
}

#[test]
fn larp_mode_defaults_off_and_hides_galaxy_command() {
    let fx = Fx::new();
    let o = fx.opts(vec![fx.notes(), fx.journal()]);
    let mut h = harness(o);
    assert!(!st(&mut h).config.module_larp);
    assert!(!st(&mut h).modules.enabled(LARP));
    assert!(hidden(&st(&mut h).config, "larp.galaxy"));
    assert!(h.query_by_label_contains("Galaxy graph").is_none());
    assert!(!wants_immediate_repaint(&h));
}

#[test]
fn enabling_larp_mode_opens_galaxy_tab_and_opens_selected_note() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.module_larp = true;
    let mut h = harness(o);
    assert!(st(&mut h).modules.enabled(LARP));
    assert!(!hidden(&st(&mut h).config, "larp.galaxy"));
    assert!(h.query_by_label_contains("Galaxy graph").is_some());

    st(&mut h).commands.push(Command::OpenGalaxy);
    wait_galaxy(&mut h);

    let g = st(&mut h).ui.galaxy.builder.latest.clone().expect("graph");
    assert!(g.nodes.len() >= 10);
    assert!(g.edges.len() >= 5);

    let hub_idx = g.hub_order[0];
    let hub_label = g.nodes[hub_idx].label.clone();
    st(&mut h).ui.galaxy.selected = Some(hub_idx);
    st(&mut h).ui.galaxy.paused = true;
    for _ in 0..4 {
        h.step();
    }
    assert!(
        !wants_immediate_repaint(&h),
        "paused galaxy frame must not spin idle repaints"
    );
    assert!(h.query_by_label(&hub_label).is_some());
    assert!(h.query_by_label_contains("Open note").is_some());

    let shot_path = shot(&mut h, "larp_galaxy");
    assert!(shot_path.exists());

    let hub_path = g.nodes[hub_idx].path.clone();
    h.get_by_label_contains("Open note").click();
    settle(&mut h);
    assert_eq!(st(&mut h).tabs.active_path(), Some(hub_path.as_path()));
}

#[test]
fn professional_mode_turns_larp_mode_off_and_restores_it() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.module_larp = true;
    let mut h = harness(o);
    st(&mut h).commands.push(Command::OpenGalaxy);
    wait_galaxy(&mut h);

    st(&mut h).commands.push(Command::ToggleProfessional);
    for _ in 0..6 {
        h.step();
    }
    assert!(!st(&mut h).modules.enabled(LARP));
    assert!(hidden(&st(&mut h).config, "larp.galaxy"));
    assert!(st(&mut h).config.module_larp, "saved config stays true");
    assert!(
        h.query_by_label_contains("Larp mode is off while professional mode is on")
            .is_some()
    );
    assert!(
        !wants_immediate_repaint(&h),
        "disabled galaxy tab must not request repaints"
    );
    let _ = shot(&mut h, "larp_galaxy_professional_off");

    st(&mut h).commands.push(Command::ToggleProfessional);
    for _ in 0..6 {
        h.step();
    }
    assert!(st(&mut h).modules.enabled(LARP));
    assert!(!hidden(&st(&mut h).config, "larp.galaxy"));
    assert!(h.query_by_label_contains("Reset view").is_some());

    st(&mut h).ui.galaxy.paused = true;
    h.get_by_label_contains("Classic").click();
    for _ in 0..4 {
        h.step();
    }
    assert!(st(&mut h).config.larp_galaxy_classic);
    let classic_shot = shot(&mut h, "larp_galaxy_classic");
    assert!(classic_shot.exists());
}

#[test]
fn galaxy_solar_systems_mode_groups_clusters_and_morphs_cleanly() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.module_larp = true;
    let mut h = harness(o);
    st(&mut h).commands.push(Command::OpenGalaxy);
    wait_galaxy(&mut h);

    let g = st(&mut h).ui.galaxy.builder.latest.clone().expect("graph");
    assert!(!g.solar_systems.is_empty(), "expected cluster solar systems");

    st(&mut h).ui.galaxy.paused = true;
    h.get_by_label_contains("Solar systems").click();
    for _ in 0..25 {
        h.step();
    }
    assert!(st(&mut h).config.larp_galaxy_solar_systems);
    assert!(
        (st(&mut h).ui.galaxy.solar_mix - 1.0).abs() < 0.05 || !st(&mut h).config.animations,
        "solar_mix was {}",
        st(&mut h).ui.galaxy.solar_mix
    );
    st(&mut h).ui.galaxy.solar_mix = 1.0;
    st(&mut h).ui.galaxy.selected = Some(g.solar_systems[0].sun_idx);
    for _ in 0..4 {
        h.step();
    }
    assert!(
        !wants_immediate_repaint(&h),
        "settled paused solar system view must not spin idle repaints"
    );
    assert!(h.query_by_label("Sun").is_some());
    let shot_path = shot(&mut h, "larp_galaxy_solar_systems");
    assert!(shot_path.exists());
}

#[test]
fn larp_typewriter_mode_hides_chrome_illuminates_writing_and_exits_cleanly() {
    let fx = Fx::new();
    let long_note = fx.notes().join("Draft.md");
    let mut body = String::from("# Evening Draft\n\n");
    for i in 1..=26 {
        body.push_str(&format!(
            "Line {i:02}: Quiet words appear beneath the warm desk lamp in the middle of the night.\n\n"
        ));
    }
    std::fs::write(&long_note, &body).expect("write draft");

    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.module_larp = true;
    o.config.animations = false;
    let mut h = harness(o);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: long_note,
        new_tab: true,
        line: None,
    });
    settle(&mut h);

    assert!(h.query_by_label("File").is_some());
    assert!(h.query_by_label("Workspace").is_some());

    let at = body.len() * 3 / 4;
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at);
    }
    st(&mut h).commands.push(Command::ToggleLarpTypewriter);
    for _ in 0..8 {
        h.step();
    }

    assert!(st(&mut h).config.larp_typewriter_active());
    assert!(
        h.query_by_label("File").is_none(),
        "menu bar should be hidden in typewriter mode"
    );
    assert!(
        h.query_by_label("Workspace").is_none(),
        "menu bar items should be hidden in typewriter mode"
    );
    assert!(
        st(&mut h).ui.editor.last_caret_pos.is_some(),
        "centered editor should report active caret position"
    );
    assert!(
        !wants_immediate_repaint(&h),
        "idle typewriter frame must not spin repaints"
    );

    let shot_path = shot(&mut h, "larp_typewriter");
    assert!(shot_path.exists());

    h.key_press(egui::Key::Escape);
    for _ in 0..6 {
        h.step();
    }
    assert!(!st(&mut h).config.larp_typewriter);
    assert!(
        h.query_by_label("File").is_some(),
        "Esc should restore workspace chrome"
    );

    st(&mut h).commands.push(Command::ToggleLarpTypewriter);
    for _ in 0..4 {
        h.step();
    }
    assert!(st(&mut h).config.larp_typewriter_active());
    st(&mut h).commands.push(Command::ToggleProfessional);
    for _ in 0..4 {
        h.step();
    }
    assert!(!st(&mut h).config.larp_typewriter_active());
    assert!(st(&mut h).config.larp_typewriter);
    assert!(h.query_by_label("File").is_some());
}

#[test]
fn larp_typewriter_empty_note_centers_caret_and_light() {
    let fx = Fx::new();
    let empty_note = fx.notes().join("Blank.md");
    std::fs::write(&empty_note, "").expect("write blank");

    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.module_larp = true;
    o.config.animations = false;
    let mut h = harness(o);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: empty_note,
        new_tab: true,
        line: None,
    });
    settle(&mut h);

    st(&mut h).commands.push(Command::ToggleLarpTypewriter);
    for _ in 0..8 {
        h.step();
    }

    let view_h = h.ctx.viewport_rect().height();
    let pos = st(&mut h)
        .ui
        .editor
        .last_caret_pos
        .expect("empty note should still report caret position");
    let ratio = pos.y / view_h.max(1.0);
    assert!(
        (0.45..=0.70).contains(&ratio),
        "expected empty typewriter caret centered near 58%, got y={} ratio={ratio:.3}",
        pos.y
    );
    assert!(
        !wants_immediate_repaint(&h),
        "idle empty typewriter frame must not spin repaints"
    );
    let shot_path = shot(&mut h, "larp_typewriter_empty");
    assert!(shot_path.exists());
}

#[test]
fn larp_typewriter_auto_focuses_editor_for_immediate_typing() {
    let fx = Fx::new();
    let note = fx.notes().join("AutoFocus.md");
    std::fs::write(&note, "").expect("write note");

    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.module_larp = true;
    o.config.animations = false;
    let mut h = harness(o);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: note.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);

    h.ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    for _ in 0..3 {
        h.step();
    }

    st(&mut h).commands.push(Command::ToggleLarpTypewriter);
    for _ in 0..4 {
        h.step();
    }
    assert!(
        !wants_immediate_repaint(&h),
        "auto-focused idle typewriter frame must not spin repaints"
    );

    h.event(egui::Event::Text("Hello typewriter".into()));
    for _ in 0..4 {
        h.step();
    }

    let text = st(&mut h)
        .docs
        .get(&note)
        .expect("doc loaded")
        .text
        .clone();
    assert_eq!(
        text, "Hello typewriter",
        "typing immediately after entering Typewriter mode should insert into the note without clicking"
    );
}
