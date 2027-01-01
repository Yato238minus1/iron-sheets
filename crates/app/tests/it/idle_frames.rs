use crate::common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::SidebarView;
use iron_sheets_core::config::{AppConfig, ViewMode};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type H = egui_kittest::Harness<'static, Slot>;

const WATCHED: Duration = Duration::from_secs(2);
const BLINK_CHANGES: usize = 4;

fn frames_shown(h: &mut H) -> usize {
    let due = Arc::new(Mutex::new(None::<Instant>));
    let asked = due.clone();
    h.ctx.set_request_repaint_callback(move |info| {
        if let Some(at) = Instant::now().checked_add(info.delay) {
            let mut due = asked.lock().unwrap();
            *due = Some(due.map_or(at, |d| d.min(at)));
        }
    });
    let (start, clock) = (Instant::now(), h.ctx.input(|i| i.time));
    let step = |h: &mut H| {
        h.input_mut().time = Some(clock + start.elapsed().as_secs_f64());
        h.step();
    };
    step(h);
    let mut frames = 0;
    while start.elapsed() < WATCHED {
        let ready = due.lock().unwrap().take_if(|d| *d <= Instant::now());
        if ready.is_some() {
            step(h);
            frames += 1;
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    h.input_mut().time = None;
    frames
}

fn settles_at(h: &mut H, what: &str, most: usize) {
    let mut seen = Vec::new();
    for _ in 0..15 {
        seen.push(frames_shown(h));
        if seen.last().is_some_and(|n| *n <= most) {
            eprintln!("IDLE {what}: {seen:?} frames in {WATCHED:?}");
            return;
        }
    }
    let why = h.ctx.repaint_causes();
    panic!("{what}: {seen:?} frames in {WATCHED:?}, at most {most} expected: {why:?}");
}

fn open(name: &str, text: &str, view: ViewMode, set: impl FnOnce(&mut AppConfig)) -> (Fx, H) {
    let fx = Fx::new();
    let path = fx.notes().join(name);
    std::fs::write(&path, text).unwrap();
    let mut o = fx.opts(vec![fx.notes()]);
    set(&mut o.config);
    let mut h = harness_dt(o, 1.0 / 60.0);
    show(&mut h, &path, view);
    (fx, h)
}

fn show(h: &mut H, path: &Path, view: ViewMode) {
    let commands = &mut h.state_mut().app().state.commands;
    commands.push(Command::OpenPath {
        path: path.into(),
        new_tab: true,
        line: None,
    });
    commands.push(Command::SetViewMode(view));
    settle(h);
    wait_background_idle_but_for_the_caret(h);
}

fn wait_background_idle_but_for_the_caret(h: &mut H) {
    for _ in wait_frames() {
        h.step();
        if background_work(h).is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("still busy: {:?}", background_work(h));
}

fn focus_editor(h: &mut H) {
    h.get_by_role(Role::MultilineTextInput).click();
    h.step();
}

fn window_focus(h: &mut H, on: bool) {
    h.input_mut().focused = on;
    h.event(egui::Event::WindowFocused(on));
    h.step();
}

fn long_text() -> String {
    "## Part\n\nSome text with a [[Welcome]] link that is long enough to wrap in the pane.\n\n- a\n- b\n\n"
        .repeat(1_000)
}

#[test]
fn a_focused_editor_paints_only_the_caret_blink() {
    for (name, text, view) in [
        ("One.md", "one line\n".to_string(), ViewMode::Source),
        ("One.md", "one line\n".to_string(), ViewMode::Live),
        ("Big.md", long_text(), ViewMode::Source),
        ("Big.md", long_text(), ViewMode::Split),
    ] {
        let (_fx, mut h) = open(name, &text, view, |_| {});
        focus_editor(&mut h);
        settles_at(&mut h, &format!("{name} {view:?}"), 2 * BLINK_CHANGES + 1);
    }
}

#[test]
fn a_blink_without_animation_is_one_frame_a_change() {
    for off in [(|c| c.anim_caret = false) as fn(&mut AppConfig), |c| {
        c.animations = false;
    }] {
        let (_fx, mut h) = open("One.md", "one line\n", ViewMode::Source, off);
        focus_editor(&mut h);
        settles_at(&mut h, "caret animation off", BLINK_CHANGES + 1);
    }
}

#[test]
fn nothing_is_painted_without_a_blinking_caret() {
    let (_fx, mut h) = open("One.md", "one line\n", ViewMode::Source, |_| {});
    h.ctx
        .all_styles_mut(|s| s.visuals.text_cursor.blink = false);
    focus_editor(&mut h);
    settles_at(&mut h, "blink off", 0);
    h.ctx.all_styles_mut(|s| s.visuals.text_cursor.blink = true);
    window_focus(&mut h, false);
    settles_at(&mut h, "window without focus", 0);

    let (_fx, mut h) = open("Big.md", &long_text(), ViewMode::Preview, |_| {});
    settles_at(&mut h, "preview", 0);
}

#[test]
fn sidebar_views_paint_nothing_when_idle() {
    let (_fx, mut h) = open("One.md", "# One\n\nline\n", ViewMode::Source, |_| {});
    window_focus(&mut h, false);
    for view in [
        SidebarView::Files,
        #[cfg(feature = "calendar")]
        SidebarView::Calendar,
        SidebarView::Outline,
        SidebarView::Search,
        SidebarView::Links,
        SidebarView::Tags,
    ] {
        let state = &mut h.state_mut().app().state;
        state.commands.push(Command::SetSidebarView(view));
        settle(&mut h);
        settles_at(&mut h, &format!("{view:?}"), 0);
    }
}

#[cfg(feature = "typst")]
#[test]
fn a_typst_note_paints_nothing_when_idle() {
    let text = "= Title\n\nSome text $x^2$.\n\n#lorem(200)\n";
    let (_fx, mut h) = open("Note.typ", text, ViewMode::Split, |_| {});
    window_focus(&mut h, false);
    settles_at(&mut h, "typst", 0);
}

#[cfg(all(feature = "terminal", unix))]
#[test]
fn an_open_terminal_paints_nothing_when_idle() {
    let set = |c: &mut AppConfig| c.terminal_shell = "/bin/sh".into();
    let (_fx, mut h) = open("One.md", "one line\n", ViewMode::Source, set);
    let state = &mut h.state_mut().app().state;
    state.commands.push(Command::NewTerminal);
    settle(&mut h);
    settles_at(&mut h, "terminal", 0);
}

#[test]
fn a_notice_stays_while_the_pointer_or_the_keyboard_is_on_it() {
    let (_fx, mut h) = open("Note.md", "text\n", ViewMode::Preview, |_| {});
    let notify = |h: &mut H, text: &str| {
        let undo = Some(("Undo", Command::UndoRemoveRoot));
        h.state_mut().app().state.notify(text, undo, 600);
        h.run_steps(3);
    };
    let run_out = |h: &mut H| {
        let n = h.state_mut().app().state.notice.as_mut();
        n.expect("notice").until = Instant::now();
        h.run_steps(3);
    };
    let text = |h: &mut H| {
        let n = h.state_mut().app().state.notice.as_ref();
        n.map(|n| n.text.clone())
    };
    let rest = |h: &mut H| {
        let n = h.state_mut().app().state.notice.as_ref();
        let left = n.expect("notice").until - Instant::now();
        assert!(
            left > Duration::from_secs(1) && left <= Duration::from_secs(2),
            "{left:?}"
        );
    };

    notify(&mut h, "Moved it");
    let at = h.get_by_label("Moved it").rect().center();
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(3);
    run_out(&mut h);
    assert_eq!(
        text(&mut h).as_deref(),
        Some("Moved it"),
        "under the pointer"
    );
    settles_at(&mut h, "notice under the pointer", 0);
    notify(&mut h, "Moved again");
    assert_eq!(text(&mut h).as_deref(), Some("Moved again"), "replaced");
    run_out(&mut h);
    h.event(egui::Event::PointerGone);
    h.run_steps(3);
    rest(&mut h);
    run_out(&mut h);
    assert_eq!(text(&mut h), None, "gone once the rest of the time is over");

    notify(&mut h, "Moved it");
    h.get_by_label("Undo").focus();
    h.run_steps(3);
    run_out(&mut h);
    assert_eq!(text(&mut h).as_deref(), Some("Moved it"), "button focused");
    settles_at(&mut h, "notice with keyboard focus", 0);
    let focused = h.ctx.memory(egui::Memory::focused).expect("focus");
    h.ctx.memory_mut(|m| m.surrender_focus(focused));
    h.run_steps(3);
    rest(&mut h);
}
