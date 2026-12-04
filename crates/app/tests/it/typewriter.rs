use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::{Command, all_commands};
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn steps(h: &mut H, ms: u64) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn long_note(lines: usize) -> String {
    let mut s = String::new();
    for i in 0..lines {
        s.push_str(&format!(
            "## Section {i}\n\nParagraph {i} with enough words to fill space.\n\n"
        ));
    }
    s
}

fn open_split(text: &str) -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    let path = fx.notes().join("Typewriter.md");
    std::fs::write(&path, text).expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(egui::vec2(1100.0, 720.0));
    st(&mut h).config.sidebar_visible = false;
    st(&mut h).commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    steps(&mut h, 600);
    assert_eq!(st(&mut h).tabs.active_tab().expect("tab").view, ViewMode::Split);
    (fx, h, path)
}

fn wheel_over(h: &mut H, pos: egui::Pos2, dy: f32) {
    h.event(Event::PointerMoved(pos));
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    steps(h, 400);
}

fn caret_viewport_y(h: &mut H) -> (f32, f32) {
    let ed_rect = h.get_by_role(Role::MultilineTextInput).rect();
    let s = st(h);
    let t = s.tabs.active_tab().expect("tab");
    let head = t.sel.primary().head;
    let r = s
        .ui
        .editor
        .caret_rect(t.id, head)
        .expect("caret rect");
    (r.center().y - ed_rect.top(), ed_rect.height())
}

#[test]
fn end_space_adds_scrollable_space_in_editor_and_preview() {
    let (_fx, mut h, _path) = open_split(&long_note(80));
    let ed_rect = h.get_by_role(Role::MultilineTextInput).rect();

    let (ec0, emax0, pc0, pmax0, evh, pvh) = {
        let t = st(&mut h).tabs.active_tab().expect("tab");
        (
            t.editor_scroll.content_h,
            t.editor_scroll.max_offset(),
            t.preview_scroll.content_h,
            t.preview_scroll.max_offset(),
            t.editor_scroll.viewport_h,
            t.preview_scroll.viewport_h,
        )
    };
    assert!(emax0 > 100.0 && pmax0 > 100.0);

    st(&mut h).config.end_space = 0.5;
    steps(&mut h, 400);

    let (ec1, emax1, pc1, pmax1) = {
        let t = st(&mut h).tabs.active_tab().expect("tab");
        (
            t.editor_scroll.content_h,
            t.editor_scroll.max_offset(),
            t.preview_scroll.content_h,
            t.preview_scroll.max_offset(),
        )
    };
    assert!(
        ((ec1 - ec0) - evh * 0.5).abs() < 4.0,
        "editor content_h grew by ~0.5*vh: {ec0} -> {ec1} (vh={evh})"
    );
    assert!(
        ((pc1 - pc0) - pvh * 0.5).abs() < 4.0,
        "preview content_h grew by ~0.5*vh: {pc0} -> {pc1} (vh={pvh})"
    );
    assert!(emax1 > emax0 + evh * 0.45 && pmax1 > pmax0 + pvh * 0.45);

    wheel_over(&mut h, ed_rect.center(), -40000.0);
    let (eo, po) = {
        let t = st(&mut h).tabs.active_tab().expect("tab");
        (t.editor_scroll.offset, t.preview_scroll.offset)
    };
    assert!(
        (eo - emax1).abs() < 4.0,
        "editor scrolled to bottom with end_space: {eo} vs {emax1}"
    );
    assert!(
        (po - pmax1).abs() < 4.0,
        "preview synced to bottom with end_space: {po} vs {pmax1}"
    );

    wheel_over(&mut h, ed_rect.center(), 250.0);
    let (line_e, line_p) = {
        let t = st(&mut h).tabs.active_tab().expect("tab");
        (
            t.editor_scroll.map.line_for_y(t.editor_scroll.offset),
            t.preview_scroll.map.line_for_y(t.preview_scroll.offset),
        )
    };
    assert!(
        (line_e - line_p).abs() < 6.0,
        "scrollsync stays aligned near bottom with end_space: editor line {line_e} vs preview line {line_p}"
    );

    wheel_over(&mut h, ed_rect.center(), -40000.0);
    let _ = shot(&mut h, "typewriter-end-space");
}

#[test]
fn typewriter_command_centers_caret_and_respects_manual_scroll() {
    let (_fx, mut h, path) = open_split(&long_note(80));
    st(&mut h).config.end_space = 0.5;
    st(&mut h).config.typewriter_height = 0.5;
    steps(&mut h, 200);

    let mid = {
        let text = &st(&mut h).docs.get(&path).expect("doc").text;
        text.len() / 2
    };
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    steps(&mut h, 300);
    h.get_by_role(Role::MultilineTextInput).focus();
    steps(&mut h, 100);

    let info = all_commands()
        .iter()
        .find(|c| c.id == "view.typewriter")
        .expect("view.typewriter");
    assert!(info.shortcut.is_none());
    let cmd = (info.make)(&st(&mut h).tabs).expect("cmd");
    st(&mut h).commands.push(cmd);
    steps(&mut h, 200);
    assert!(st(&mut h).config.typewriter);
    assert!(!st(&mut h).status.msgs.is_empty());

    h.key_press(Key::ArrowDown);
    steps(&mut h, 250);
    let (cy, vh) = caret_viewport_y(&mut h);
    assert!(
        (cy - vh * 0.5).abs() < 6.0,
        "ArrowDown centers caret at 0.5*vh: cy={cy}, target={}",
        vh * 0.5
    );

    h.key_press(Key::Enter);
    h.event(Event::Text("Typewriter line".into()));
    steps(&mut h, 250);
    let (cy, vh) = caret_viewport_y(&mut h);
    assert!(
        (cy - vh * 0.5).abs() < 6.0,
        "typing keeps caret centered at 0.5*vh: cy={cy}, target={}",
        vh * 0.5
    );
    let _ = shot(&mut h, "typewriter-centered");

    let ed_rect = h.get_by_role(Role::MultilineTextInput).rect();
    let before_manual = st(&mut h).tabs.active_tab().expect("tab").editor_scroll.offset;
    wheel_over(&mut h, ed_rect.center(), 220.0);
    let after_manual = st(&mut h).tabs.active_tab().expect("tab").editor_scroll.offset;
    assert!(
        before_manual - after_manual > 80.0,
        "manual wheel scroll moves viewport: {before_manual} -> {after_manual}"
    );
    steps(&mut h, 200);
    let held = st(&mut h).tabs.active_tab().expect("tab").editor_scroll.offset;
    assert!(
        (held - after_manual).abs() < 1.0,
        "manual scroll stays respected until next caret move or edit: {after_manual} -> {held}"
    );
    let _ = shot(&mut h, "typewriter-manual-scroll");

    st(&mut h).config.typewriter_height = 0.25;
    h.key_press(Key::ArrowDown);
    steps(&mut h, 250);
    let (cy, vh) = caret_viewport_y(&mut h);
    assert!(
        (cy - vh * 0.25).abs() < 6.0,
        "next caret move uses typewriter_height=0.25: cy={cy}, target={}",
        vh * 0.25
    );
    let _ = shot(&mut h, "typewriter-height-quarter");
}

#[test]
fn typewriter_does_not_fight_preview_scrollsync_or_pending_cursor() {
    let (_fx, mut h, path) = open_split(&long_note(80));
    st(&mut h).config.end_space = 0.5;
    st(&mut h).config.typewriter = true;
    st(&mut h).config.typewriter_height = 0.5;
    let mid = st(&mut h).docs.get(&path).expect("doc").text.len() / 2;
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    steps(&mut h, 300);
    h.get_by_role(Role::MultilineTextInput).focus();
    h.key_press(Key::ArrowDown);
    steps(&mut h, 300);

    let ed_before = st(&mut h).tabs.active_tab().expect("tab").editor_scroll.offset;
    let ed_rect = h.get_by_role(Role::MultilineTextInput).rect();
    let preview_pos = egui::pos2(ed_rect.right() + 150.0, ed_rect.center().y);
    wheel_over(&mut h, preview_pos, 300.0);
    let ed_after = st(&mut h).tabs.active_tab().expect("tab").editor_scroll.offset;
    assert!(
        ed_before - ed_after > 50.0,
        "scrolling preview drives editor without typewriter fighting it: {ed_before} -> {ed_after}"
    );

    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(0..0);
    steps(&mut h, 300);
    let ed_top = st(&mut h).tabs.active_tab().expect("tab").editor_scroll.offset;
    assert!(
        ed_top < 20.0,
        "pending_cursor jump to top is not overridden by typewriter: {ed_top}"
    );
}
