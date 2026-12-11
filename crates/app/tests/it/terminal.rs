use crate::common::*;
use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_app_core::terminal::Phase;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn ready(fx: &Fx, shell: &str) -> H {
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = iron_sheets_core::config::ThemePref::Dark;
    o.config.terminal_shell = shell.into();
    let mut h = harness(o);
    h.set_size(vec2(1000.0, 640.0));
    settle(&mut h);
    h
}

fn active_tab(h: &mut H) -> u64 {
    st(h).tabs.active_tab().map_or(0, |t| t.id)
}

fn wait_for(h: &mut H, what: &str, done: impl Fn(&mut H) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.step();
}

fn screen(h: &mut H, tab: u64) -> String {
    st(h)
        .terms
        .get(tab)
        .map(|s| s.screen.text())
        .unwrap_or_default()
}

fn type_line(h: &mut H, text: &str) {
    h.input_mut().events.push(Event::Text(text.into()));
    h.key_press(Key::Enter);
}

fn open_terminal(h: &mut H) -> u64 {
    st(h).commands.push(Command::NewTerminal);
    h.step();
    let tab = active_tab(h);
    wait_for(h, "the shell", |h| {
        st(h)
            .terms
            .get(tab)
            .is_some_and(|s| s.phase == Phase::Running)
    });
    tab
}

#[test]
fn a_terminal_tab_runs_typed_commands_keeps_ctrl_w_and_closing_reaps_the_shell() {
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    let tabs_before = st(&mut h).tabs.tabs.len();
    let tab = open_terminal(&mut h);
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        tabs_before,
        "the blank tab became the terminal"
    );
    let cwd = st(&mut h).tabs.active_tab().and_then(|t| t.term.clone());
    assert!(cwd.is_some_and(|d| fx.notes().starts_with(&d) || d.starts_with(fx.notes())));
    type_line(&mut h, "echo $((6*7)); pwd");
    wait_for(&mut h, "42", |h| screen(h, tab).lines().any(|l| l == "42"));
    type_line(
        &mut h,
        r"printf '\033[1;31mbold red\033[0m \033[42mgreen back\033[0m \033[38;5;208m256 orange\033[0m \033[38;2;80;160;255mtruecolor\033[0m \033[4munderline\033[0m\n'",
    );
    wait_for(&mut h, "colours", |h| {
        screen(h, tab).contains("truecolor underline")
    });
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.step();
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        tabs_before,
        "Ctrl+W went to the shell"
    );
    for _ in 0..5 {
        h.step();
    }
    let _ = shot(&mut h, "terminal_running");
    for _ in 0..3 {
        h.step();
    }
    assert!(
        !wants_immediate_repaint(&h),
        "idle terminal keeps repainting"
    );
    let pid = st(&mut h).terms.get(tab).and_then(|s| s.pid).unwrap_or(0);
    assert!(pid > 0);
    st(&mut h).commands.push(Command::CloseActiveTab);
    h.step();
    h.step();
    assert!(st(&mut h).terms.get(tab).is_none());
    let proc_dir = PathBuf::from(format!("/proc/{pid}"));
    let t = Instant::now();
    while proc_dir.exists() && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!proc_dir.exists(), "shell {pid} survived its tab");
}

#[test]
fn an_exited_shell_shows_its_code_and_restarts() {
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    let tab = open_terminal(&mut h);
    let pid = st(&mut h).terms.get(tab).and_then(|s| s.pid);
    type_line(&mut h, "exit 3");
    wait_for(&mut h, "exit", |h| {
        st(h)
            .terms
            .get(tab)
            .is_some_and(|s| s.phase == Phase::Exited(Some(3)))
    });
    h.step();
    h.get_by_label("The shell exited with code 3");
    let _ = shot(&mut h, "terminal_exited");
    h.get_by_label("Restart").click();
    h.step();
    wait_for(&mut h, "the new shell", |h| {
        st(h)
            .terms
            .get(tab)
            .is_some_and(|s| s.phase == Phase::Running)
    });
    assert_ne!(st(&mut h).terms.get(tab).and_then(|s| s.pid), pid);
}

#[test]
fn a_shell_that_cannot_start_shows_the_error_and_retry() {
    let fx = Fx::new();
    let mut h = ready(&fx, "/nonexistent/iron-sheets-shell");
    st(&mut h).commands.push(Command::NewTerminal);
    h.step();
    let tab = active_tab(&mut h);
    wait_for(&mut h, "failure", |h| {
        st(h)
            .terms
            .get(tab)
            .is_some_and(|s| matches!(s.phase, Phase::Failed(_)))
    });
    h.step();
    h.get_by_label("Could not start the shell");
    h.get_by_label("Retry");
    let _ = shot(&mut h, "terminal_failed");
}

fn busy(h: &mut H, tab: u64) -> bool {
    st(h).terms.get(tab).is_some_and(|s| s.busy())
}

#[test]
fn copy_events_interrupt_only_with_ctrl_and_closing_a_busy_terminal_asks() {
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    let tab = open_terminal(&mut h);
    type_line(&mut h, "sleep 30");
    wait_for(&mut h, "sleep in the foreground", |h| busy(h, tab));
    h.input_mut().events.push(Event::Copy);
    h.step();
    std::thread::sleep(Duration::from_millis(300));
    h.step();
    assert!(
        busy(&mut h, tab),
        "a Copy key without Ctrl copies, it does not interrupt"
    );
    let ev = &mut h.input_mut().events;
    ev.push(Event::ModifiersChanged(Modifiers::CTRL));
    ev.push(Event::Copy);
    h.step();
    h.input_mut()
        .events
        .push(Event::ModifiersChanged(Modifiers::NONE));
    wait_for(&mut h, "Ctrl+C to end sleep", |h| !busy(h, tab));
    type_line(&mut h, "sleep 30");
    wait_for(&mut h, "sleep again", |h| busy(h, tab));
    let pid = st(&mut h).terms.get(tab).and_then(|s| s.pid).unwrap_or(0);
    st(&mut h).commands.push(Command::CloseActiveTab);
    h.step();
    h.step();
    assert!(h.query_all_by_label("Close terminal?").count() > 0);
    assert!(
        st(&mut h).tabs.tabs.iter().any(|t| t.id == tab),
        "kept until confirmed"
    );
    let _ = shot(&mut h, "terminal_close_busy");
    h.key_press(Key::Enter);
    wait_for(&mut h, "the tab to close", |h| {
        !st(h).tabs.tabs.iter().any(|t| t.id == tab)
    });
    let proc_dir = PathBuf::from(format!("/proc/{pid}"));
    let t = Instant::now();
    while proc_dir.exists() && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!proc_dir.exists(), "shell {pid} survived its tab");
}
