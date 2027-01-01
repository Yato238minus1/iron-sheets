use crate::common::*;
use egui::{Event, Key, Modifiers, PointerButton, ViewportId};
use iron_sheets::command::Command;
use iron_sheets_app_core::layout::{Area, DockOp};
use std::path::PathBuf;
use std::time::Duration;

type H = egui_kittest::Harness<'static, Slot>;

struct Win {
    h: H,
    tab: u64,
    vid: ViewportId,
    path: PathBuf,
    late: f64,
}

fn open(h: &mut H, path: PathBuf) {
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    settle(h);
}

fn start(fx: &Fx) -> Win {
    start_dt(fx, 0.25)
}

fn start_dt(fx: &Fx, dt: f32) -> Win {
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), dt);
    host_windows(&mut h);
    open(&mut h, fx.notes().join("Welcome.md"));
    let path = fx.notes().join("Ideas.md");
    open(&mut h, path.clone());
    let st = &mut h.state_mut().app().state;
    let tab = st.tabs.active_tab().map(|t| t.id).expect("tab");
    st.commands.push(Command::Dock(DockOp::NewWindow));
    h.step();
    let Some(Area::Window(id)) = area_of(&mut h, tab) else {
        panic!("the note moved into a window");
    };
    let vid = ViewportId::from_hash_of(("dock_window", id));
    let mut w = Win {
        h,
        tab,
        vid,
        path,
        late: 0.0,
    };
    pass(&mut w, vec![]);
    settle(&mut w.h);
    w
}

fn due(w: &Win) -> bool {
    w.h.output()
        .viewport_output
        .get(&w.vid)
        .is_some_and(|v| v.repaint_delay == Duration::ZERO)
}

fn shown(w: &Win) -> bool {
    w.h.output().viewport_output.contains_key(&w.vid)
}

fn pass(w: &mut Win, events: Vec<Event>) -> egui::FullOutput {
    pass_with(w, events, |_| {})
}

fn pass_with(
    w: &mut Win,
    events: Vec<Event>,
    set: fn(&mut egui::ViewportInfo),
) -> egui::FullOutput {
    let cb =
        w.h.output()
            .viewport_output
            .get(&w.vid)
            .and_then(|v| v.viewport_ui_cb.clone())
            .expect("the window is a deferred viewport");
    let mut input = window_input(w.vid, w.h.ctx.input(|i| i.time) + w.late, events);
    set(input.viewports.entry(w.vid).or_default());
    run_deferred(&mut w.h, &cb, input)
}

fn root_quiet(w: &mut Win) {
    for _ in 0..50 {
        let busy =
            w.h.output()
                .viewport_output
                .get(&ViewportId::ROOT)
                .is_some_and(|v| v.repaint_delay == Duration::ZERO);
        if !busy {
            return;
        }
        w.h.step();
    }
    panic!("the main window kept asking for frames");
}

fn wakes_main(out: &egui::FullOutput) -> bool {
    out.viewport_output
        .get(&ViewportId::ROOT)
        .is_some_and(|v| v.repaint_delay == Duration::ZERO)
}

fn text(w: &mut Win) -> String {
    let st = &w.h.state_mut().app().state;
    st.docs
        .get(&w.path)
        .map(|d| d.text.clone())
        .unwrap_or_default()
}

fn click_editor(w: &mut Win) {
    let at = egui::pos2(200.0, 200.0);
    for pressed in [true, false] {
        pass(
            w,
            vec![
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    w.h.step();
}

fn quiet_main(w: &mut Win) {
    for _ in wait_frames() {
        let before = iron_sheets::platform_egui::wakes(&w.h.ctx);
        w.h.step();
        if iron_sheets::platform_egui::wakes(&w.h.ctx) == before && !due(w) {
            return;
        }
        if due(w) {
            pass(w, vec![]);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("main frames kept repainting the window");
}

#[test]
fn an_idle_tab_window_costs_the_main_frame_no_pass() {
    let fx = Fx::new();
    let mut w = start(&fx);
    wait_until(&mut w.h, "session stored", |h| {
        background_work(h).is_empty() && h.state_mut().app().state.session_dirty_at.is_none()
    });
    quiet_main(&mut w);
    let (mut quiet, mut refreshes) = (0, 0);
    let start = iron_sheets::platform_egui::wakes(&w.h.ctx);
    let mut prev = [start, start];
    for i in 0..40 {
        w.h.event(Event::PointerMoved(egui::pos2(300.0 + i as f32, 300.0)));
        w.h.step();
        let now = iron_sheets::platform_egui::wakes(&w.h.ctx);
        let woke = prev[0] != now;
        prev = [prev[1], now];
        if due(&w) {
            refreshes += usize::from(!woke);
            pass(&mut w, vec![]);
        } else if !woke {
            quiet += 1;
        }
    }
    assert!(
        refreshes <= 2,
        "pointer moves in the main window repainted the tab window {refreshes} times"
    );
    assert!(
        quiet > 20,
        "too few frames without background wakes ({quiet})"
    );
    assert!(shown(&w), "the window stays open");
    pass(&mut w, vec![Event::PointerMoved(egui::pos2(100.0, 100.0))]);
    let moves = (0..10)
        .filter(|i| {
            let at = egui::pos2(120.0 + *i as f32 * 7.0, 150.0);
            root_quiet(&mut w);
            wakes_main(&pass(&mut w, vec![Event::PointerMoved(at)]))
        })
        .count();
    assert!(
        moves <= 1,
        "pointer moves in the window ran {moves} main frames"
    );
}

#[test]
fn typing_in_a_tab_window_reaches_the_main_state_and_is_saved() {
    let fx = Fx::new();
    let mut w = start(&fx);
    click_editor(&mut w);
    root_quiet(&mut w);
    let out = pass(&mut w, vec![Event::Text("Zq".into())]);
    assert!(
        text(&mut w).contains("Zq"),
        "typed in the window: {}",
        text(&mut w)
    );
    assert!(
        wakes_main(&out),
        "an edit in the window wakes the main window"
    );
    let p = w.path.clone();
    for _ in wait_frames() {
        w.h.step();
        if std::fs::read_to_string(&p).is_ok_and(|s| s.contains("Zq")) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the edit from the window was not saved");
}

#[test]
fn a_shortcut_in_a_tab_window_runs_in_the_main_window() {
    let fx = Fx::new();
    let mut w = start(&fx);
    root_quiet(&mut w);
    let out = pass(
        &mut w,
        vec![Event::Key {
            key: Key::O,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }],
    );
    assert!(wakes_main(&out));
    w.h.step();
    w.h.step();
    assert!(
        w.h.state_mut().app().state.palette.open,
        "Ctrl+O in the window opened Quick open"
    );
}

#[test]
fn a_background_result_repaints_the_tab_window() {
    let fx = Fx::new();
    let mut w = start(&fx);
    quiet_main(&mut w);
    iron_sheets::platform_egui::wake_root(&w.h.ctx);
    w.h.step();
    assert!(
        due(&w),
        "a worker result repaints the window after the main frame polled it"
    );
    pass(&mut w, vec![]);
    w.h.step();
    let st = &mut w.h.state_mut().app().state;
    st.commands.push(Command::CycleViewMode);
    w.h.step();
    assert!(due(&w), "a command repaints the window");
}

#[test]
fn a_tab_window_tab_goes_back_and_the_window_closes() {
    let fx = Fx::new();
    let mut w = start(&fx);
    let st = &mut w.h.state_mut().app().state;
    st.ui.dock.layout.show(w.tab);
    st.commands.push(Command::Dock(DockOp::To(Area::Main)));
    settle(&mut w.h);
    assert_eq!(area_of(&mut w.h, w.tab), Some(Area::Main));
    assert!(!shown(&w), "the empty window is gone");
}

#[test]
fn closing_a_tab_window_closes_its_saved_note() {
    let fx = Fx::new();
    let mut w = start(&fx);
    let cb =
        w.h.output()
            .viewport_output
            .get(&w.vid)
            .and_then(|v| v.viewport_ui_cb.clone())
            .expect("window");
    let mut input = window_input(w.vid, w.h.ctx.input(|i| i.time), vec![]);
    if let Some(v) = input.viewports.get_mut(&w.vid) {
        v.events.push(egui::ViewportEvent::Close);
    }
    root_quiet(&mut w);
    let out = run_deferred(&mut w.h, &cb, input);
    assert!(wakes_main(&out));
    settle(&mut w.h);
    let tab = w.tab;
    assert!(
        !w.h.state_mut()
            .app()
            .state
            .tabs
            .tabs
            .iter()
            .any(|t| t.id == tab)
    );
    assert!(!shown(&w));
}

#[test]
fn quitting_with_a_tab_window_open_saves_its_edit() {
    let fx = Fx::new();
    let mut w = start(&fx);
    w.h.state_mut().app().state.config.autosave_delay_ms = 60_000;
    click_editor(&mut w);
    pass(&mut w, vec![Event::Text("Qx".into())]);
    w.h.step();
    w.h.state_mut().app().on_quit();
    let saved = std::fs::read_to_string(&w.path).unwrap_or_default();
    assert!(saved.contains("Qx"), "{saved}");
}

struct LateWake(egui::Context, std::sync::Arc<std::sync::atomic::AtomicBool>);

impl iron_sheets_app_core::modules::Module for LateWake {
    fn id(&self) -> &'static str {
        "late_wake"
    }

    fn poll(&mut self) -> bool {
        if self.1.swap(false, std::sync::atomic::Ordering::Relaxed) {
            iron_sheets::platform_egui::wake_root(&self.0);
        }
        false
    }
}

#[test]
fn a_wake_after_the_polls_still_repaints_the_window_next_frame() {
    let fx = Fx::new();
    let mut w = start(&fx);
    let armed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ctx = w.h.ctx.clone();
    let st = &mut w.h.state_mut().app().state;
    let mut cx = iron_sheets_app_core::modules::ModuleCx {
        waker: &st.waker,
        commands: &mut st.commands,
    };
    st.modules
        .enable(Box::new(LateWake(ctx, armed.clone())), &mut cx);
    quiet_main(&mut w);
    armed.store(true, std::sync::atomic::Ordering::Relaxed);
    w.h.step();
    assert!(
        !due(&w),
        "the window does not repaint before the main frame polled what the wake announced"
    );
    w.h.step();
    assert!(
        due(&w),
        "a wake that landed after the main frame polled repaints the window in the next frame"
    );
}

#[test]
fn a_minimised_tab_window_gets_no_repaint_requests() {
    let fx = Fx::new();
    let mut w = start(&fx);
    let mut input = window_input(w.vid, w.h.ctx.input(|i| i.time), vec![]);
    if let Some(v) = input.viewports.get_mut(&w.vid) {
        v.minimized = Some(true);
    }
    let cb =
        w.h.output()
            .viewport_output
            .get(&w.vid)
            .and_then(|v| v.viewport_ui_cb.clone())
            .expect("window");
    quiet_main(&mut w);
    run_deferred(&mut w.h, &cb, input);
    iron_sheets::platform_egui::wake_root(&w.h.ctx);
    w.h.step();
    w.h.step();
    assert!(!due(&w), "a minimised window is not woken");
    assert!(shown(&w), "it stays open");
}

#[test]
fn typing_in_the_main_find_bar_repaints_the_tab_window() {
    let fx = Fx::new();
    let mut w = start(&fx);
    let main =
        w.h.state_mut()
            .app()
            .state
            .tabs
            .tabs
            .iter()
            .position(|t| t.id != w.tab)
            .expect("main tab");
    let st = &mut w.h.state_mut().app().state;
    st.commands.push(Command::ActivateTab(main));
    st.commands.push(Command::FindInNote);
    settle(&mut w.h);
    let field = egui::pos2(360.0, 80.0);
    w.h.event(Event::PointerMoved(field));
    for pressed in [true, false] {
        w.h.event(Event::PointerButton {
            pos: field,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        w.h.step();
    }
    quiet_main(&mut w);
    w.h.event(Event::Text("Wel".into()));
    w.h.step();
    assert!(
        due(&w),
        "a find query change repaints the window in the same frame"
    );
}

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn both(w: &mut Win, events: Vec<Event>) {
    let released = events.iter().cloned().filter_map(|mut e| match &mut e {
        Event::Key { pressed, .. } => {
            *pressed = false;
            Some(e)
        }
        _ => None,
    });
    let released = released.collect();
    pass(w, events);
    pass(w, released);
    for _ in 0..4 {
        w.h.step();
        pass(w, vec![]);
    }
}

#[test]
fn what_is_typed_after_ctrl_o_in_a_tab_window_never_reaches_the_note() {
    let fx = Fx::new();
    let mut w = start(&fx);
    click_editor(&mut w);
    let before = text(&mut w);
    pass(
        &mut w,
        vec![
            press(Key::O, Modifiers::COMMAND),
            press(Key::R, Modifiers::SHIFT),
            Event::Text("R".into()),
        ],
    );
    pass(&mut w, vec![Event::Text("e".into())]);
    w.h.step();
    pass(&mut w, vec![Event::Text("a".into())]);
    both(&mut w, vec![Event::Text("di".into())]);
    assert_eq!(text(&mut w), before, "typed into the note");
    let st = &w.h.state_mut().app().state;
    assert!(st.palette.open);
    assert_eq!(st.palette.query, "Readi", "no letter is lost");
    both(&mut w, vec![press(Key::Escape, Modifiers::NONE)]);
    assert!(!w.h.state_mut().app().state.palette.open, "Esc closes it");
    both(&mut w, vec![Event::Text("Zq".into())]);
    assert!(text(&mut w).contains("Zq"), "the note has the keys again");
    let _ = &fx;
}

#[test]
fn a_dialog_and_an_opened_note_stay_in_the_tab_window_that_asked() {
    let fx = Fx::new();
    let mut w = start(&fx);
    click_editor(&mut w);
    let before = text(&mut w);
    both(&mut w, vec![press(Key::N, Modifiers::COMMAND)]);
    both(&mut w, vec![Event::Text("FromWindow".into())]);
    assert_eq!(text(&mut w), before, "the name went into the note");
    both(&mut w, vec![press(Key::Enter, Modifiers::NONE)]);
    let made = fx.notes().join("FromWindow.md");
    for _ in wait_frames() {
        if made.exists() {
            break;
        }
        both(&mut w, vec![]);
    }
    assert!(w.h.state_mut().app().state.dialogs.current.is_none());
    both(&mut w, vec![press(Key::O, Modifiers::COMMAND)]);
    both(&mut w, vec![Event::Text("Reading".into())]);
    both(&mut w, vec![press(Key::Enter, Modifiers::NONE)]);
    let st = &w.h.state_mut().app().state;
    let tab = st.tabs.active_tab().expect("tab");
    assert_eq!(tab.path, fx.notes().join("Reading.md"));
    let id = tab.id;
    assert_eq!(area_of(&mut w.h, id), area_of(&mut w.h, w.tab));
}

fn has_text(shape: &egui::Shape, want: &str) -> bool {
    match shape {
        egui::Shape::Vec(v) => v.iter().any(|s| has_text(s, want)),
        egui::Shape::Text(t) => t.galley.text().contains(want),
        _ => false,
    }
}

fn draws(out: &egui::FullOutput, want: &str) -> bool {
    out.shapes.iter().any(|s| has_text(&s.shape, want))
}

fn main_window(w: &mut Win, focused: bool, window: egui::ViewportInfo) {
    let views = &mut w.h.input_mut().viewports;
    views.entry(ViewportId::ROOT).or_default().focused = Some(focused);
    views.insert(w.vid, window);
}

fn unfocused(minimized: bool) -> egui::ViewportInfo {
    egui::ViewportInfo {
        focused: Some(false),
        minimized: Some(minimized),
        ..Default::default()
    }
}

fn ask_for_a_name(w: &mut Win) {
    click_editor(w);
    both(w, vec![press(Key::N, Modifiers::COMMAND)]);
    both(w, vec![Event::Text("Report".into())]);
    assert!(draws(&pass(w, vec![]), "Create note"), "asked here");
    assert!(!draws(w.h.output(), "Create note"), "and only here");
}

fn main_menu_off(w: &Win) -> bool {
    use egui_kittest::kittest::{NodeT, Queryable};
    let node = w.h.query_all_by_label("File").next().expect("File menu");
    node.accesskit_node().is_disabled()
}

fn nothing_waits(w: &mut Win) {
    assert!(!main_menu_off(w), "the main window is not faded any more");
    let mut quiet = 0;
    for _ in wait_frames() {
        w.h.step();
        if due(w) {
            quiet = 0;
            pass(w, vec![]);
            std::thread::sleep(Duration::from_millis(5));
        } else {
            quiet += 1;
        }
        if quiet == 3 {
            return;
        }
    }
    panic!("the main window still looks after the question");
}

#[test]
fn a_question_answered_in_a_tab_window_leaves_nothing_behind() {
    let fx = Fx::new();
    let mut w = start(&fx);
    ask_for_a_name(&mut w);
    let out = pass(&mut w, vec![press(Key::Escape, Modifiers::NONE)]);
    let own = out.viewport_output.get(&w.vid).map(|v| v.repaint_delay);
    assert_eq!(own, Some(Duration::ZERO), "it asks for the next pass");
    for _ in 0..3 {
        w.h.step();
        root_quiet(&mut w);
        w.h.step();
        let out = pass(&mut w, vec![]);
        if !w.h.state_mut().app().state.ui.modal_shown {
            assert!(wakes_main(&out), "the main window is drawn again at once");
            break;
        }
    }
    assert!(!w.h.state_mut().app().state.ui.modal_shown);
    w.h.step();
    assert!(!main_menu_off(&w), "not faded in the next frame");
    quiet_main(&mut w);
    nothing_waits(&mut w);
}

#[test]
fn a_question_goes_with_the_keyboard_and_keeps_its_place() {
    let fx = Fx::new();
    let mut w = start(&fx);
    ask_for_a_name(&mut w);
    assert!(main_menu_off(&w), "the main window waits for the answer");
    for _ in 0..3 {
        pass_with(&mut w, vec![], |v| v.focused = Some(false));
    }
    main_window(&mut w, true, unfocused(false));
    w.h.step();
    assert!(due(&w), "the old window is drawn again");
    let old = pass_with(&mut w, vec![], |v| v.focused = Some(false));
    assert!(!draws(&old, "Create note"), "no copy stays there");
    for _ in 0..3 {
        w.h.step();
    }
    assert!(draws(w.h.output(), "Create note"));
    assert!(!main_menu_off(&w));
    w.h.event(Event::Text("2".into()));
    w.h.step();
    let st = &w.h.state_mut().app().state;
    let Some(iron_sheets_app_core::dialogs::Dialog::Prompt { value, .. }) = &st.dialogs.current
    else {
        panic!("the question is still open");
    };
    assert_eq!(value, "Report2", "the caret stays behind the typed name");
    for _ in 0..8 {
        pass_with(&mut w, vec![], |v| v.focused = Some(false));
        w.h.step();
    }
    assert!(!due(&w));
    w.h.key_press(Key::Escape);
    let mut drawn = false;
    for _ in 0..4 {
        w.h.step();
        drawn |= due(&w);
    }
    assert!(drawn, "the note's window is not faded any more");
}

#[test]
fn a_question_of_a_minimised_window_goes_to_the_main_window() {
    let fx = Fx::new();
    let mut w = start(&fx);
    ask_for_a_name(&mut w);
    main_window(&mut w, false, unfocused(true));
    for _ in 0..4 {
        w.h.step();
    }
    assert!(draws(w.h.output(), "Create note"));
    assert!(!main_menu_off(&w));
    w.h.key_press(Key::Escape);
    for _ in 0..8 {
        w.h.step();
    }
    for _ in 0..8 {
        w.h.step();
        pass_with(&mut w, vec![], |v| *v = unfocused(true));
    }
    nothing_waits(&mut w);
    let st = &mut w.h.state_mut().app().state;
    assert!(st.dialogs.current.is_none());
    st.commands.push(Command::QuickOpen);
    for _ in 0..4 {
        w.h.step();
    }
    let st = &w.h.state_mut().app().state;
    assert_eq!(st.ui.modals_at, ViewportId::ROOT);
    assert!(st.palette.open && st.ui.modal_shown, "asked while hidden");
}

#[test]
fn a_question_of_a_closed_window_goes_to_the_main_window() {
    let fx = Fx::new();
    let mut w = start(&fx);
    ask_for_a_name(&mut w);
    pass_with(&mut w, vec![], |v| {
        v.events.push(egui::ViewportEvent::Close);
    });
    for _ in 0..6 {
        w.h.step();
    }
    assert!(!shown(&w));
    assert!(draws(w.h.output(), "Create note"));
    assert!(!main_menu_off(&w));
    w.h.key_press(Key::Escape);
    for _ in 0..8 {
        w.h.step();
    }
    nothing_waits(&mut w);
}

#[test]
fn closing_a_window_of_deleted_notes_asks_once_for_all() {
    use iron_sheets_app_core::dialogs::Dialog;
    let fx = Fx::new();
    let mut w = start(&fx);
    let math = fx.notes().join("Math.md");
    open(&mut w.h, math.clone());
    let (tab, path) = (w.tab, w.path.clone());
    let st = &w.h.state_mut().app().state;
    let other = st.tabs.active_tab().map(|t| t.id).expect("tab");
    assert_eq!(area_of(&mut w.h, other), area_of(&mut w.h, tab));
    for p in [&path, &math] {
        std::fs::remove_file(p).expect("remove");
        let docs = &mut w.h.state_mut().app().state.docs;
        docs.get_mut(p).expect("doc").deleted = true;
    }
    pass_with(&mut w, vec![], |v| {
        v.events.push(egui::ViewportEvent::Close);
    });
    for _ in 0..6 {
        w.h.step();
    }
    let st = &w.h.state_mut().app().state;
    let Some(Dialog::Unsaved { message, .. }) = &st.dialogs.current else {
        panic!("asks");
    };
    assert!(message.ends_with("again:\nIdeas.md\nMath.md"), "{message}");
    assert!(st.status.msgs.iter().all(|m| !m.text.contains("kept")));
}

fn wheel_down(h: &mut H) {
    for y in [60.0, 90.0, 120.0, 150.0, 180.0] {
        h.event(Event::PointerMoved(egui::pos2(40.0, y)));
        for _ in 0..10 {
            h.event(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -60.0),
                modifiers: Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            });
            h.step();
        }
    }
    settle(h);
}

#[test]
fn every_button_can_be_reached_in_the_smallest_window() {
    use egui_kittest::kittest::Queryable;
    use iron_sheets_app_core::dialogs::Dialog;
    let fx = Fx::new();
    let lines = |n: usize| (0..n).map(|i| format!("Note {i}\n")).collect::<String>();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let path = fx.notes().join("Ideas.md");
    open(&mut h, path.clone());
    h.set_size(egui::vec2(320.0, 200.0));
    settle(&mut h);
    let ask = |c| (Some(c), None);
    let show = |d| (None, Some(d));
    type Ask = (Option<Command>, Option<Dialog>);
    let cases: Vec<(&str, Ask, &[&str])> = vec![
        (
            "move",
            ask(Command::MoveTo(vec![path])),
            &["Move to folder", "Move", "Cancel"],
        ),
        (
            "new_note",
            ask(Command::NewNote { dir: None }),
            &["New note", "Create note", "Cancel"],
        ),
        (
            "go_to_line",
            ask(Command::GoToLine),
            &["Go to line", "Go", "Cancel"],
        ),
        (
            "unsaved",
            show(Dialog::Unsaved {
                message: lines(20),
                save: vec![],
                discard: vec![],
            }),
            &["Unsaved changes", "Save", "Cancel", "Don't save"],
        ),
        (
            "confirm",
            show(Dialog::Confirm {
                title: "Question".into(),
                message: "Really?".into(),
                ok_label: "Do it".into(),
                on_ok: vec![],
                alt: vec![],
                dont_ask: None,
                details: lines(30),
                details_rows: 0,
                focus: true,
                safe: false,
                cancel_label: String::new(),
                link: None,
            }),
            &["Question", "Do it", "Cancel"],
        ),
        (
            "folder",
            show(Dialog::FolderBrowser {
                path_text: fx.notes().display().to_string(),
                dir: fx.notes(),
                error: None,
                listing: None,
            }),
            &["Select folder", "Cancel"],
        ),
    ];
    let room = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 200.0));
    let mut bad = Vec::new();
    for (name, (command, dialog), buttons) in cases {
        let st = &mut h.state_mut().app().state;
        st.commands.extend(command);
        if dialog.is_some() {
            st.dialogs.current = dialog;
        }
        settle(&mut h);
        shot(&mut h, &format!("smallest_{name}"));
        wheel_down(&mut h);
        shot(&mut h, &format!("smallest_{name}_end"));
        for b in buttons {
            let rects: Vec<_> = h.query_all_by_label(b).map(|n| n.rect()).collect();
            if !rects.iter().any(|r| room.contains_rect(*r)) {
                bad.push(format!("{name} {b}: {rects:?}"));
            }
        }
        h.key_press(Key::Escape);
        settle(&mut h);
        let st = &h.state_mut().app().state;
        assert!(st.dialogs.current.is_none(), "{name} stays open");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

fn away(v: &mut egui::ViewportInfo) {
    v.focused = Some(false);
}

fn at_main(w: &mut Win, events: Vec<Event>) {
    main_window(w, true, unfocused(false));
    for e in events {
        w.h.event(e);
    }
    for _ in 0..4 {
        w.h.step();
        pass_with(w, vec![], away);
    }
}

fn at_window(w: &mut Win, events: Vec<Event>) {
    main_window(
        w,
        false,
        egui::ViewportInfo {
            focused: Some(true),
            ..Default::default()
        },
    );
    both(w, vec![]);
    both(w, events);
}

fn alone(w: &mut Win, events: Vec<Event>) -> egui::FullOutput {
    w.late += 0.25;
    pass(w, events)
}

fn ask_in_main(w: &mut Win) {
    w.h.state_mut()
        .app()
        .state
        .commands
        .push(Command::NewNote { dir: None });
    at_main(w, vec![]);
    assert!(
        draws(w.h.output(), "Create note"),
        "asked in the main window"
    );
}

#[test]
fn a_note_of_the_main_window_picked_in_a_tab_window_gets_the_keys() {
    let fx = Fx::new();
    let mut w = start(&fx);
    click_editor(&mut w);
    at_window(&mut w, vec![press(Key::O, Modifiers::COMMAND)]);
    both(&mut w, vec![Event::Text("Welcome".into())]);
    both(&mut w, vec![press(Key::Enter, Modifiers::NONE)]);
    at_main(&mut w, vec![]);
    at_main(&mut w, vec![Event::Text("Zq".into())]);
    let st = &w.h.state_mut().app().state;
    let welcome = st.docs.get(&fx.notes().join("Welcome.md")).expect("note");
    assert!(welcome.text.contains("Zq"), "{}", welcome.text);
}

#[test]
fn a_question_in_the_main_window_leaves_the_caret_in_the_tab_window() {
    let fx = Fx::new();
    let mut w = start(&fx);
    click_editor(&mut w);
    at_window(&mut w, vec![Event::Text("Ab".into())]);
    assert!(text(&mut w).contains("Ab"));
    ask_in_main(&mut w);
    at_main(&mut w, vec![press(Key::Escape, Modifiers::NONE)]);
    assert!(w.h.state_mut().app().state.dialogs.current.is_none());
    at_window(&mut w, vec![Event::Text("Zq".into())]);
    assert!(text(&mut w).contains("AbZq"), "{}", text(&mut w));
}

#[cfg(all(unix, feature = "terminal"))]
#[test]
fn a_question_in_the_main_window_leaves_the_keys_to_a_terminal_in_a_tab_window() {
    let fx = Fx::new();
    let mut w = start(&fx);
    click_editor(&mut w);
    let st = &mut w.h.state_mut().app().state;
    st.config.terminal_shell = "/bin/sh".into();
    st.commands.push(Command::NewTerminal);
    at_window(&mut w, vec![]);
    let st = &w.h.state_mut().app().state;
    let term = st.tabs.active_tab().map(|t| t.id).expect("terminal");
    assert_eq!(area_of(&mut w.h, term), area_of(&mut w.h, w.tab));
    let screen = |w: &mut Win| {
        let st = &w.h.state_mut().app().state;
        let s = st.terms.get(term);
        s.map(|s| s.screen.text()).unwrap_or_default()
    };
    let shows = |w: &mut Win, want: &str| {
        wait_frames().into_iter().any(|_| {
            both(w, vec![]);
            std::thread::sleep(Duration::from_millis(5));
            screen(w).contains(want)
        })
    };
    for _ in wait_frames() {
        if !screen(&mut w).trim().is_empty() {
            break;
        }
        both(&mut w, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    both(&mut w, vec![Event::Text("ab".into())]);
    assert!(shows(&mut w, "ab"), "{}", screen(&mut w));
    ask_in_main(&mut w);
    at_main(&mut w, vec![press(Key::Escape, Modifiers::NONE)]);
    at_window(&mut w, vec![Event::Text("zq".into())]);
    assert!(shows(&mut w, "abzq"), "{}", screen(&mut w));
}

#[test]
fn a_tab_window_answers_while_the_main_window_gets_no_frames() {
    let fx = Fx::new();
    let mut w = start(&fx);
    ask_in_main(&mut w);
    let drawn = (0..3).any(|_| draws(&alone(&mut w, vec![]), "Create note"));
    assert!(drawn, "the window with the keyboard asks");
    alone(&mut w, vec![Event::Text("Report".into())]);
    alone(&mut w, vec![]);
    let st = &w.h.state_mut().app().state;
    let Some(iron_sheets_app_core::dialogs::Dialog::Prompt { value, .. }) = &st.dialogs.current
    else {
        panic!("the question is still open");
    };
    assert_eq!(value, "Report");
    alone(&mut w, vec![press(Key::Enter, Modifiers::NONE)]);
    let mut delay = None;
    for _ in 0..200 {
        let out = alone(&mut w, vec![]);
        delay = out.viewport_output.get(&w.vid).map(|v| v.repaint_delay);
    }
    assert!(
        delay.is_some_and(|d| d >= Duration::from_millis(100)),
        "it waits without drawing all the time: {delay:?}"
    );
    assert!(!w.h.state_mut().app().state.commands.is_empty());
    let made = fx.notes().join("Report.md");
    for _ in wait_frames() {
        if made.exists() {
            return;
        }
        both(&mut w, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the answer was lost");
}

#[test]
fn a_question_is_always_in_a_window_that_is_seen() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum At {
        Main,
        Note,
        Nowhere,
    }
    let fx = Fx::new();
    let mut bad = Vec::new();
    for asked in [At::Main, At::Note] {
        for keyboard in [At::Main, At::Note, At::Nowhere] {
            for (main, note) in [(true, true), (true, false), (false, true), (false, false)] {
                let mut w = start(&fx);
                match asked {
                    At::Main => ask_in_main(&mut w),
                    _ => ask_for_a_name(&mut w),
                }
                for (main, note) in [(main, note), (!main, !note), (true, false), (false, true)] {
                    let (mut in_main, mut in_note) = (false, false);
                    for _ in 0..8 {
                        if main {
                            let info = egui::ViewportInfo {
                                focused: Some(keyboard == At::Note),
                                ..Default::default()
                            };
                            main_window(&mut w, keyboard == At::Main, info);
                            w.h.step();
                            in_main = draws(w.h.output(), "Create note");
                        } else {
                            w.late += 0.25;
                        }
                        if note {
                            let set = if keyboard == At::Note {
                                |_: &mut _| {}
                            } else {
                                away
                            };
                            in_note = draws(&pass_with(&mut w, vec![], set), "Create note");
                        }
                    }
                    if (main || note) && in_main == in_note {
                        bad.push(format!(
                            "asked {asked:?}, keyboard {keyboard:?}, main {main}, note {note}: \
                             drawn {in_main} {in_note}"
                        ));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn a_visible_window_keeps_its_question_without_the_keyboard() {
    let fx = Fx::new();
    let mut w = start_dt(&fx, 0.05);
    ask_for_a_name(&mut w);
    main_window(&mut w, false, unfocused(false));
    let mut asked = 0;
    for _ in 0..80 {
        w.h.step();
        assert!(!draws(w.h.output(), "Create note"), "it stays there");
        if due(&w) {
            asked += 1;
            pass_with(&mut w, vec![], away);
        }
    }
    assert!(
        (8..=24).contains(&asked),
        "asked each 0.5 s, not in every frame: {asked}"
    );
}

#[test]
fn pasted_and_composed_text_after_ctrl_o_goes_to_the_palette() {
    let fx = Fx::new();
    let mut w = start(&fx);
    click_editor(&mut w);
    let before = text(&mut w);
    let events = vec![
        press(Key::O, Modifiers::COMMAND),
        Event::Paste("Rea".into()),
        Event::Ime(egui::ImeEvent::Commit("ding".into())),
    ];
    both(&mut w, events);
    assert_eq!(text(&mut w), before);
    assert_eq!(w.h.state_mut().app().state.palette.query, "Reading");
}

#[test]
fn the_focused_button_of_a_long_question_is_in_sight() {
    use egui_kittest::kittest::Queryable;
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(egui::vec2(320.0, 200.0));
    settle(&mut h);
    let message = (0..20).map(|i| format!("Note {i}\n")).collect();
    let st = &mut h.state_mut().app().state;
    st.dialogs.current = Some(iron_sheets_app_core::dialogs::Dialog::Unsaved {
        message,
        save: vec![],
        discard: vec![],
    });
    settle(&mut h);
    let room = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 200.0));
    for turn in 0..4 {
        let on: Vec<_> = ["Save", "Cancel", "Don't save"]
            .iter()
            .flat_map(|b| h.query_all_by_label(b))
            .filter(egui_kittest::Node::is_focused)
            .map(|n| n.rect())
            .collect();
        shot(&mut h, &format!("focused_button_smallest_{turn}"));
        assert_eq!(on.len(), 1, "a button has the focus");
        assert!(on.iter().all(|r| room.contains_rect(*r)), "{turn}: {on:?}");
        h.key_press(Key::Tab);
        settle(&mut h);
    }
}
