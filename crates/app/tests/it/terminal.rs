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
    wait_background_idle(&mut h);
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
    wait_for(h, "the shell prompt", |h| {
        st(h)
            .terms
            .get(tab)
            .is_some_and(|s| s.phase == Phase::Running && !s.screen.text().trim().is_empty())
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
    wait_background_idle(&mut h);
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
    st(h)
        .terms
        .get(tab)
        .is_some_and(iron_sheets_app_core::terminal::Session::busy)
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
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
            .is_focused(),
        "Enter keeps the program running"
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close")
        .click_accesskit();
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

#[test]
fn closing_all_tabs_asks_once_while_a_terminal_is_busy() {
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    let tab = open_terminal(&mut h);
    type_line(&mut h, "sleep 30");
    wait_for(&mut h, "sleep in the foreground", |h| busy(h, tab));
    st(&mut h).commands.push(Command::CloseAllTabs);
    h.step();
    h.step();
    assert!(h.query_all_by_label("Close terminal?").count() > 0);
    assert!(st(&mut h).tabs.tabs.iter().any(|t| t.id == tab));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close")
        .click_accesskit();
    wait_for(&mut h, "the tabs to close", |h| {
        !st(h).tabs.tabs.iter().any(|t| t.id == tab)
    });
}

#[test]
fn a_program_that_asks_for_the_mouse_gets_clicks_and_the_wheel() {
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    let tab = open_terminal(&mut h);
    type_line(
        &mut h,
        r"stty -echo -icanon; printf '\033[?1000h\033[?1006h'; echo ready; dd bs=1 count=28 2>/dev/null | tr '\033' E; echo",
    );
    wait_for(&mut h, "mouse mode", |h| {
        st(h)
            .terms
            .get(tab)
            .is_some_and(|s| s.screen.mouse.sgr && s.screen.text().lines().any(|l| l == "ready"))
    });
    let at = egui::pos2(600.0, 300.0);
    h.input_mut().events.push(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    wait_for(&mut h, "the reports", |h| {
        let t = screen(h, tab);
        t.contains("E[<0;") && t.contains('m') && t.contains("E[<64;")
    });
}

fn button(h: &mut H, at: egui::Pos2, button: egui::PointerButton, pressed: bool) {
    h.input_mut().events.push(Event::PointerButton {
        pos: at,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn shift(h: &mut H, on: bool) {
    let m = if on {
        Modifiers::SHIFT
    } else {
        Modifiers::NONE
    };
    h.input_mut().events.push(Event::ModifiersChanged(m));
    h.step();
}

#[test]
fn every_button_a_program_saw_go_down_goes_up_again() {
    use egui::PointerButton::{Primary, Secondary};
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    let tab = open_terminal(&mut h);
    type_line(
        &mut h,
        r"stty -echo -icanon; printf '\033[?1002h\033[?1006h'; echo ready; cat -v",
    );
    wait_for(&mut h, "mouse mode", |h| {
        let on = st(h).terms.get(tab).is_some_and(|s| s.screen.mouse.sgr);
        on && screen(h, tab).lines().any(|l| l == "ready")
    });
    let at = egui::pos2(600.0, 300.0);
    h.input_mut().events.push(Event::PointerMoved(at));
    h.step();
    button(&mut h, at, Primary, true);
    shift(&mut h, true);
    button(&mut h, at, Primary, false);
    shift(&mut h, false);
    button(&mut h, at, Primary, true);
    button(&mut h, at, Secondary, true);
    button(&mut h, at, Primary, false);
    button(&mut h, at, Secondary, false);
    let seen = |h: &mut H| -> Vec<String> {
        let t = screen(h, tab).replace('\n', "");
        let t = t.split_once("ready").map_or("", |(_, t)| t).to_owned();
        t.split("^[[<")
            .skip(1)
            .map(|r| {
                let b = r.split(';').next().unwrap_or("");
                let end = r.find(['M', 'm']).map_or("", |i| &r[i..=i]);
                format!("{b}{end}")
            })
            .collect()
    };
    let t = Instant::now();
    while seen(&mut h).len() < 6 && t.elapsed() < Duration::from_secs(3) {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(seen(&mut h), ["0M", "0m", "0M", "2M", "0m", "2m"]);
}

#[test]
fn a_button_held_while_the_program_stops_listening_is_forgotten() {
    use egui::PointerButton::Primary;
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    let tab = open_terminal(&mut h);
    type_line(
        &mut h,
        r"on() { printf '\033[?1003h\033[?1006h'; }; stty -echo -icanon; on; dd bs=1 count=1 >/dev/null 2>&1; printf '\033[?1003l\033[?1006l'; sleep 1; on; cat -v",
    );
    let mode = |h: &mut H, want: bool| {
        wait_for(h, "the mode", |h| {
            let s = st(h).terms.get(tab);
            s.is_some_and(|s| s.screen.mouse.sgr == want)
        });
    };
    mode(&mut h, true);
    let at = egui::pos2(600.0, 300.0);
    h.input_mut().events.push(Event::PointerMoved(at));
    button(&mut h, at, Primary, true);
    mode(&mut h, false);
    button(&mut h, at, Primary, false);
    mode(&mut h, true);
    h.input_mut()
        .events
        .push(Event::PointerMoved(at + vec2(60.0, 0.0)));
    h.step();
    wait_for(&mut h, "a move", |h| screen(h, tab).contains("^[[<3"));
    let t = screen(&mut h, tab);
    assert!(t.contains("^[[<35;") && !t.contains("^[[<32;"), "{t}");
}

#[test]
fn the_tab_is_named_by_the_shell_until_the_title_is_empty() {
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    open_terminal(&mut h);
    assert!(h.query_all_by_label("Terminal").count() > 0);
    type_line(
        &mut h,
        r"printf '\033]0;b\303\274cher \342\200\256bauen\007'",
    );
    wait_for(&mut h, "the title", |h| {
        h.query_all_by_label("bücher bauen").count() > 0
    });
    let _ = shot(&mut h, "terminal_title");
    type_line(&mut h, r"printf '\033]0;\007'");
    wait_for(&mut h, "the fixed name", |h| {
        h.query_all_by_label("bücher bauen").count() == 0
            && h.query_all_by_label("Terminal").count() > 0
    });
}

#[test]
fn hiding_a_terminal_releases_the_button_held_in_it() {
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    let tab = open_terminal(&mut h);
    type_line(
        &mut h,
        r"stty -echo -icanon; printf '\033[?1002h\033[?1006h'; echo ready; cat -v",
    );
    wait_for(&mut h, "mouse mode", |h| {
        let on = st(h).terms.get(tab).is_some_and(|s| s.screen.mouse.sgr);
        on && screen(h, tab).lines().any(|l| l == "ready")
    });
    let at = egui::pos2(600.0, 300.0);
    h.input_mut().events.push(Event::PointerMoved(at));
    button(&mut h, at, egui::PointerButton::Primary, true);
    st(&mut h).commands.push(Command::NewTab);
    for _ in 0..3 {
        h.step();
    }
    assert_ne!(active_tab(&mut h), tab);
    let back = st(&mut h).tabs.tabs.iter().position(|t| t.id == tab);
    st(&mut h)
        .commands
        .push(Command::ActivateTab(back.expect("still open")));
    wait_for(&mut h, "the release", |h| {
        let t = screen(h, tab).replace('\n', "");
        t.contains("^[[<0;") && t.trim_end().ends_with('m')
    });
}

#[test]
fn a_note_opened_from_the_palette_takes_the_keys_from_a_terminal_beside_it() {
    let fx = Fx::new();
    let long = fx.notes().join("Long.md");
    std::fs::write(&long, "line\n\n".repeat(300)).expect("note");
    let mut h = ready(&fx, "/bin/sh");
    st(&mut h).config.default_view = iron_sheets_core::config::ViewMode::Preview;
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let note = active_tab(&mut h);
    let term = open_terminal(&mut h);
    split_off(st(&mut h), note);
    settle(&mut h);
    let i = st(&mut h).tabs.tabs.iter().position(|t| t.id == term);
    st(&mut h)
        .commands
        .push(Command::ActivateTab(i.expect("tab")));
    settle(&mut h);
    let ctx = h.ctx.clone();
    assert!(iron_sheets::terminal::focused(&ctx, st(&mut h)));
    st(&mut h).commands.push(Command::QuickOpen);
    settle(&mut h);
    h.event(Event::Text("Long".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    wait_background_idle(&mut h);
    assert_eq!(st(&mut h).active_path(), Some(long));
    h.key_press(Key::PageDown);
    settle(&mut h);
    let tab = st(&mut h).tabs.active_tab().expect("tab");
    assert!(tab.preview_scroll.offset > 100.0, "PageDown scrolls");
}

#[test]
fn quitting_asks_while_a_terminal_is_busy() {
    let fx = Fx::new();
    let mut h = ready(&fx, "/bin/sh");
    let tab = open_terminal(&mut h);
    type_line(&mut h, "sleep 30");
    wait_for(&mut h, "sleep in the foreground", |h| busy(h, tab));
    for answer in ["Cancel", "Quit"] {
        st(&mut h).commands.push(Command::Quit);
        wait_for(&mut h, "the question", |h| {
            h.query_all_by_label("Quit Iron Sheets?").count() > 0
        });
        assert!(!st(&mut h).quit_ok && busy(&mut h, tab), "{answer}");
        h.get_by_role_and_label(egui::accesskit::Role::Button, answer)
            .click_accesskit();
        settle(&mut h);
    }
    wait_for(&mut h, "the app to quit", |h| st(h).quit_ok);
}
