use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::AppOptions;
use iron_sheets::command::{Command, all_commands};
use iron_sheets::keymap::Keymap;
use iron_sheets::keys::{Shortcut, parse_shortcut};
use iron_sheets::settings::{self, Section};
use iron_sheets_core::config::{AppConfig, ViewMode};
use std::time::Duration;

type H = Harness<'static, Slot>;

fn open_note(h: &mut H, name: &str) -> std::path::PathBuf {
    let p = h.state_mut().app().state.workspace.roots[0].join(name);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    settle(h);
    p
}

fn view(h: &mut H) -> ViewMode {
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .expect("tab")
        .view
}

fn bind(h: &mut H, id: &str, keys: &[&str]) {
    let st = &mut h.state_mut().app().state;
    let i = st.keymap.index_of(id).expect("command id");
    let v: Vec<Shortcut> = keys
        .iter()
        .map(|k| parse_shortcut(k).expect("shortcut"))
        .collect();
    settings::set_bindings(st, i, &v);
}

fn restart_opts(fx: &Fx) -> AppOptions {
    let mut o = AppOptions::new(fx.dirs());
    o.paths = vec![fx.notes()];
    o.workspace = Some("test".into());
    o
}

#[test]
fn rebound_shortcut_runs_the_command_and_old_one_does_not() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    let v0 = view(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    settle(&mut h);
    assert_ne!(view(&mut h), v0, "default Ctrl+E cycles the view");
    let v1 = view(&mut h);
    bind(&mut h, "view.cycle", &["Ctrl+J"]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    settle(&mut h);
    assert_eq!(view(&mut h), v1, "old shortcut is gone");
    h.key_press_modifiers(Modifiers::COMMAND, Key::J);
    settle(&mut h);
    assert_ne!(view(&mut h), v1, "new shortcut works");
    let cfg = &h.state_mut().app().state.config;
    assert_eq!(cfg.keybindings.len(), 1);
    assert_eq!(cfg.keybindings["view.cycle"], vec!["Ctrl+J".to_string()]);
    bind(&mut h, "view.cycle", &["Ctrl+E"]);
    assert!(h.state_mut().app().state.config.keybindings.is_empty());
}

#[test]
fn recording_captures_next_key_and_reports_conflicts() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    {
        let st = &mut h.state_mut().app().state;
        st.settings.open = true;
        st.settings.section = Section::Keyboard;
        st.settings.recording = st.keymap.index_of("view.sync");
    }
    settle(&mut h);
    let v0 = view(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    settle(&mut h);
    assert_eq!(view(&mut h), v0);
    let st = &h.state_mut().app().state;
    assert!(st.settings.recording.is_none());
    assert_eq!(st.keymap.conflicts.len(), 1, "{:?}", st.keymap.conflicts);
    assert!(
        st.settings.note.starts_with("Conflict"),
        "{}",
        st.settings.note
    );
    assert!(
        h.get_all_by_label_contains("Conflict: Ctrl+E")
            .next()
            .is_some()
    );
    shot(&mut h, "settings_keyboard_conflict");
    {
        let st = &mut h.state_mut().app().state;
        st.settings.recording = st.keymap.index_of("view.sync");
    }
    h.key_press(Key::A);
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert!(
        st.settings.note.contains("needs Ctrl or Alt"),
        "{}",
        st.settings.note
    );
    assert_eq!(
        st.keymap.bindings[st.keymap.index_of("view.sync").expect("id")].len(),
        1
    );
}

#[test]
fn recording_waits_until_every_key_is_released() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    let entry = {
        let st = &mut h.state_mut().app().state;
        st.settings.open = true;
        st.settings.section = Section::Keyboard;
        st.settings.kb_filter = "synchronized".into();
        st.settings.recording = st.keymap.index_of("view.sync");
        st.settings.recording.expect("id")
    };
    settle(&mut h);
    let ctrl_k = parse_shortcut("Ctrl+K").expect("shortcut");
    let key = |h: &mut H, pressed, modifiers| {
        h.event(Event::Key {
            key: Key::K,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        });
        settle(h);
    };
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    key(&mut h, true, Modifiers::COMMAND);
    {
        let st = &h.state_mut().app().state;
        assert_eq!(st.settings.recording, Some(entry), "held keys do not commit");
        assert!(!st.keymap.bindings[entry].contains(&ctrl_k));
    }
    assert!(h.get_all_by_label_contains("Ctrl+K…").next().is_some());
    shot(&mut h, "u3-recording-pending");
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    settle(&mut h);
    assert_eq!(h.state_mut().app().state.settings.recording, Some(entry));
    key(&mut h, false, Modifiers::NONE);
    let st = &h.state_mut().app().state;
    assert!(st.settings.recording.is_none());
    assert!(
        st.keymap.bindings[entry].contains(&ctrl_k),
        "Ctrl released before K still records Ctrl+K: {:?}",
        st.keymap.bindings[entry]
    );
    shot(&mut h, "u3-recorded");
}

#[test]
fn mouse_back_button_follows_its_setting() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let a = open_note(&mut h, "Welcome.md");
    let b = fx.notes().join("B.md");
    std::fs::write(&b, "b").expect("write");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: b.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let back = |h: &mut H| {
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: egui::pos2(300.0, 300.0),
                button: egui::PointerButton::Extra1,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        settle(h);
        h.state_mut()
            .app()
            .state
            .tabs
            .active_path()
            .map(|p| p.to_path_buf())
    };
    h.state_mut().app().state.config.mouse_nav_buttons = false;
    assert_eq!(back(&mut h), Some(b), "off: the button does nothing");
    h.state_mut().app().state.config.mouse_nav_buttons = true;
    assert_eq!(back(&mut h), Some(a), "on: the button goes back");
}

#[test]
fn settings_persist_across_restart() {
    let fx = Fx::new();
    {
        let mut h = harness(fx.opts(vec![fx.notes()]));
        bind(&mut h, "file.save", &["Ctrl+Alt+S", "F9"]);
        let st = &mut h.state_mut().app().state;
        st.config.editor_font_size = 19.0;
        st.config.exclude_globs = vec!["*.bak".into()];
        st.save_config_now();
    }
    let mut h = harness(restart_opts(&fx));
    let st = &h.state_mut().app().state;
    assert_eq!(st.config.editor_font_size, 19.0);
    assert_eq!(st.config.exclude_globs, vec!["*.bak".to_string()]);
    let i = st.keymap.index_of("file.save").expect("id");
    assert_eq!(st.keymap.bindings[i].len(), 2);
    assert_eq!(
        st.keymap.hint(
            all_commands()
                .iter()
                .position(|c| c.id == "file.save")
                .expect("cmd")
        ),
        "Ctrl+Alt+S"
    );
}

#[test]
fn broken_config_falls_back_to_defaults_with_a_message() {
    let fx = Fx::new();
    std::fs::create_dir_all(&fx.dirs().config).expect("mkdir");
    std::fs::write(AppConfig::file(&fx.dirs()), b"{ this is not json").expect("write");
    let mut h = harness(restart_opts(&fx));
    let st = &h.state_mut().app().state;
    assert_eq!(
        st.config.autosave_delay_ms,
        AppConfig::default().autosave_delay_ms
    );
    assert!(st.keymap.conflicts.is_empty());
    let msg = st
        .status
        .current()
        .map(|m| m.text.clone())
        .unwrap_or_default();
    assert!(msg.contains("not valid JSON"), "{msg:?}");
    std::fs::write(AppConfig::file(&fx.dirs()), br#"{"autosave": "maybe", "editor_font_size": 17.0, "keybindings": {"file.save": ["Bogus+"]}}"#)
        .expect("write");
    let mut h = harness(restart_opts(&fx));
    let st = &h.state_mut().app().state;
    assert_eq!(st.config.editor_font_size, 17.0);
    assert!(st.config.autosave);
    assert!(!st.keymap.warnings.is_empty());
}

#[test]
fn autosave_off_keeps_the_document_dirty() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let p = open_note(&mut h, "Ideas.md");
    h.state_mut().app().state.config.autosave = false;
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: p.clone(),
        range: 0..0,
        insert: "EDIT ".into(),
        select: None,
    });
    settle(&mut h);
    std::thread::sleep(Duration::from_millis(300));
    h.run_steps(3);
    assert!(
        h.state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .expect("doc")
            .is_dirty()
    );
    assert!(
        !std::fs::read_to_string(&p)
            .expect("read")
            .starts_with("EDIT")
    );
    h.state_mut().app().state.config.autosave = true;
    let t0 = std::time::Instant::now();
    while !std::fs::read_to_string(&p)
        .expect("read")
        .starts_with("EDIT")
    {
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "autosave did not write"
        );
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn wrap_off_makes_long_lines_one_row() {
    let fx = Fx::new();
    let long = format!("# Long\n\n{}\n", "word ".repeat(6000));
    std::fs::write(fx.notes().join("Long.md"), &long).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Long.md");
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .view = ViewMode::Source;
    settle(&mut h);
    let wrapped = h
        .state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .content_h;
    h.state_mut().app().state.config.editor_wrap = false;
    settle(&mut h);
    let flat = h
        .state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .content_h;
    assert!(wrapped > flat * 2.0, "wrapped {wrapped} flat {flat}");
}

#[test]
fn files_options_hide_non_notes_and_excluded_folders() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("data.bin"), b"x").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    assert!(h.query_by_label("data.bin").is_some());
    assert!(h.query_by_label("Projects").is_some());
    {
        let st = &mut h.state_mut().app().state;
        st.config.show_other_files = false;
        st.config.exclude_globs = vec!["Projects".into()];
    }
    settings::apply(&mut h.state_mut().app().state, false);
    settle(&mut h);
    assert!(h.query_by_label("data.bin").is_none());
    assert!(h.query_by_label("Projects").is_none());
    assert!(h.query_by_label("Welcome.md").is_some());
}

#[test]
fn settings_window_sections_and_search() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    settle(&mut h);
    assert!(
        h.state_mut().app().state.settings.open,
        "Ctrl+, opens settings"
    );
    h.get_by_label("Autosave");
    shot(&mut h, "settings_general");
    for s in [
        Section::Editor,
        Section::Preview,
        Section::Typst,
        Section::Files,
        Section::Keyboard,
    ] {
        h.state_mut().app().state.settings.section = s;
        settle(&mut h);
        shot(&mut h, &format!("settings_{}", s.title().to_lowercase()));
    }
    {
        let st = &mut h.state_mut().app().state;
        st.settings.search = "font".into();
    }
    settle(&mut h);
    h.get_by_label("Editor font size");
    h.get_by_label("Preview font size");
    assert!(h.query_by_label("Autosave").is_none());
    shot(&mut h, "settings_search");
    assert_eq!(settings::matching_items("zzzz"), 0);
    assert!(settings::matching_items("") >= 18);
    h.state_mut().app().state.settings.search.clear();
    h.state_mut().app().state.settings.section = Section::General;
    settle(&mut h);
    let before = h.state_mut().app().state.config.autosave;
    h.get_by_label("Autosave").click();
    settle(&mut h);
    assert_ne!(h.state_mut().app().state.config.autosave, before);
}

#[test]
fn keymap_dispatch_cost_old_vs_new() {
    let ctx = egui::Context::default();
    let km = Keymap::defaults();
    let legacy = |ctx: &egui::Context| -> usize {
        let mut order: Vec<&iron_sheets::command::CommandInfo> = all_commands()
            .iter()
            .filter(|c| c.shortcut.is_some())
            .collect();
        order.sort_by_key(|c| {
            std::cmp::Reverse(c.shortcut.map_or(0, |s| {
                s.mods.alt as u32 + s.mods.ctrl as u32 + s.mods.shift as u32 + s.mods.command as u32
            }))
        });
        let mut n = 0;
        for info in order {
            if let Some(s) = info.shortcut {
                if ctx.input_mut(|i| {
                    i.consume_shortcut(&iron_sheets::keys_egui::shortcut_to_egui(&s))
                }) {
                    n += 1;
                }
            }
        }
        n
    };
    let press = |k: Key, m: Modifiers| egui::RawInput {
        events: vec![Event::Key {
            key: k,
            physical_key: Some(k),
            pressed: true,
            repeat: false,
            modifiers: m,
        }],
        ..Default::default()
    };
    let n = 2000;
    let mut results = Vec::new();
    for (name, input) in [
        ("no key", None),
        ("Ctrl+S", Some(press(Key::S, Modifiers::COMMAND))),
    ] {
        let (mut t_old, mut t_new) = (Duration::ZERO, Duration::ZERO);
        let (mut hit_old, mut hit_new) = (0, 0);
        for _ in 0..n {
            let raw = input.clone().unwrap_or_default();
            ctx.run_ui(raw, |ui| {
                let t = std::time::Instant::now();
                hit_new += iron_sheets::keys_egui::dispatch(&km, ui.ctx()).len();
                t_new += t.elapsed();
            })
            .drop_without_applying_deltas();
            let raw = input.clone().unwrap_or_default();
            ctx.run_ui(raw, |ui| {
                let t = std::time::Instant::now();
                hit_old += legacy(ui.ctx());
                t_old += t.elapsed();
            })
            .drop_without_applying_deltas();
        }
        assert_eq!(hit_old, hit_new, "{name}: same commands fire");
        results.push(format!(
            "{name}: old {:.2} us, new {:.2} us per frame",
            t_old.as_secs_f64() * 1e6 / n as f64,
            t_new.as_secs_f64() * 1e6 / n as f64
        ));
    }
    println!("DISPATCH {}", results.join(" | "));
}

#[test]
fn settings_headings_are_marked_while_scrolling_and_flash_on_a_jump() {
    fn st(h: &mut H) -> &mut iron_sheets::state::AppState {
        &mut h.state_mut().app().state
    }
    let fx = Fx::new();
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = Section::Appearance;
    settle(&mut h);
    assert_eq!(
        st(&mut h).settings.current,
        Some("Theme"),
        "the first heading at the top"
    );
    let p = h.get_by_label("Jump to Animations").rect().center();
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(
        st(&mut h).settings.current,
        Some("Animations"),
        "marked at once"
    );
    assert!(
        st(&mut h)
            .settings
            .flash
            .is_some_and(|f| f.0 == "Animations"),
        "and flashing"
    );
    shot(&mut h, "settings_jump_flash");
    settle(&mut h);
    assert_eq!(
        st(&mut h).settings.current,
        Some("Animations"),
        "still there once scrolled"
    );
    let over = h.get_by_label("Animation speed").rect().center();
    h.event(Event::PointerMoved(over));
    for _ in 0..10 {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 400.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        h.step();
    }
    settle(&mut h);
    assert_eq!(
        st(&mut h).settings.current,
        Some("Theme"),
        "back at the top"
    );
}

fn frames_in_3s(h: &mut H) -> usize {
    let mut n = 0;
    for _ in 0..180 {
        let due = h
            .output()
            .viewport_output
            .values()
            .any(|v| v.repaint_delay <= Duration::from_secs_f32(1.0 / 60.0));
        h.step();
        n += usize::from(due);
    }
    n
}

#[test]
fn an_open_settings_window_adds_no_idle_frames() {
    let fx = Fx::new();
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 1.0 / 60.0);
    open_note(&mut h, "Welcome.md");
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    h.get_by_role(egui::Role::MultilineTextInput).type_text("x");
    settle(&mut h);
    let editor = frames_in_3s(&mut h);
    h.state_mut().app().state.settings.open = true;
    settle(&mut h);
    let t = std::time::Instant::now();
    while h
        .state()
        .app
        .as_ref()
        .is_some_and(|a| a.state.config_dirty_at.is_some())
    {
        assert!(t.elapsed() < Duration::from_secs(10), "config saved");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    frames_in_3s(&mut h);
    let settings = frames_in_3s(&mut h);
    eprintln!(
        "IDLE frames in 3 s: editor focused (caret blink) {editor}, Settings open and focused {settings}"
    );
    assert!(
        settings == 0,
        "an idle Settings window asks for no frames: {settings}"
    );
}

#[test]
fn typst_settings_are_on_the_typst_page_and_link_to_their_home() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(egui::vec2(1100.0, 800.0));
    open_note(&mut h, "Welcome.md");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    settle(&mut h);
    h.state_mut().app().state.settings.section = Section::Typst;
    settle(&mut h);
    assert!(h.query_all_by_label_contains("Typst in Markdown notes").count() >= 1);
    h.get_by_label_contains("Render math in Markdown");
    shot(&mut h, "settings_typst_mirrors");
    h.query_all_by_label_contains("Also in Preview › Math")
        .next()
        .expect("link")
        .click();
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert_eq!(st.settings.section, Section::Preview);
    assert_eq!(st.settings.current, Some("Math"));
    shot(&mut h, "settings_typst_jumped_home");
}

#[test]
fn settings_history_breadcrumb_and_grouped_caret_rows() {
    fn st(h: &mut H) -> &mut iron_sheets::state::AppState {
        &mut h.state_mut().app().state
    }
    fn at(h: &mut H) -> (Section, Option<&'static str>) {
        let s = &st(h).settings;
        (s.section, s.current)
    }
    let fx = Fx::new();
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    st(&mut h).settings.open = true;
    settle(&mut h);
    h.get_by_label("Appearance").click();
    settle(&mut h);
    h.get_by_label("Jump to Animations").click();
    settle(&mut h);
    assert_eq!(at(&mut h), (Section::Appearance, Some("Animations")));
    h.get_by_label("Appearance › Animations");
    h.get_by_label("Caret trail");
    h.get_by_label("Caret glide (ms)");
    shot(&mut h, "settings_nav_animations");
    h.get_all_by_label("Also in Editor › Caret")
        .next()
        .expect("caret rows link to the Editor page")
        .click();
    settle(&mut h);
    assert_eq!(at(&mut h), (Section::Editor, Some("Caret")));
    h.get_by_label("Editor › Caret");
    shot(&mut h, "settings_nav_link");
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
    settle(&mut h);
    assert_eq!(
        at(&mut h),
        (Section::Appearance, Some("Animations")),
        "Alt+Left goes back"
    );
    assert!(
        st(&mut h)
            .tabs
            .active_tab()
            .is_none_or(|t| !t.can_forward()),
        "the note history is left alone"
    );
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowRight);
    settle(&mut h);
    assert_eq!(at(&mut h), (Section::Editor, Some("Caret")), "Alt+Right");
    h.get_by_label("Back").click();
    settle(&mut h);
    assert_eq!(
        at(&mut h),
        (Section::Appearance, Some("Animations")),
        "Back button"
    );
    shot(&mut h, "settings_nav_back");
    let over = h.get_by_label("Animation speed").rect().center();
    h.event(Event::PointerMoved(over));
    for _ in 0..10 {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 400.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        h.step();
    }
    settle(&mut h);
    assert_eq!(at(&mut h), (Section::Appearance, Some("Theme")));
    h.get_by_label("Appearance › Theme");
    shot(&mut h, "settings_nav_scrolled");
    st(&mut h).settings.search = "caret".into();
    settle(&mut h);
    h.get_by_label("Search settings").focus();
    settle(&mut h);
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
    settle(&mut h);
    assert_eq!(
        st(&mut h).settings.search,
        "caret",
        "Alt+Left in a typed search stays in the field"
    );
    st(&mut h).settings.search.clear();
    settle(&mut h);
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowRight);
    settle(&mut h);
    assert_eq!(
        at(&mut h),
        (Section::Editor, Some("Caret")),
        "an empty search field lets Alt+Right through"
    );
    let side = |h: &mut H, button| {
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: egui::pos2(300.0, 300.0),
                button,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        settle(h);
    };
    side(&mut h, egui::PointerButton::Extra1);
    assert_eq!(
        at(&mut h),
        (Section::Appearance, Some("Theme")),
        "mouse back button"
    );
    side(&mut h, egui::PointerButton::Extra2);
    assert_eq!(
        at(&mut h),
        (Section::Editor, Some("Caret")),
        "mouse forward button"
    );
    st(&mut h).config.mouse_nav_buttons = false;
    side(&mut h, egui::PointerButton::Extra1);
    assert_eq!(
        at(&mut h),
        (Section::Editor, Some("Caret")),
        "the mouse buttons setting turns it off"
    );
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(!st(&mut h).settings.open, "Esc closes");
}
