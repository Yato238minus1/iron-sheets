use crate::common::*;
use egui::Event;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::settings::{self, Section, SettingsUi};
use iron_sheets_app_core::i18n::tr;
use std::cell::RefCell;
use std::time::Duration;

type H = Harness<'static, Slot>;

fn open_settings(h: &mut H, s: Section) {
    let st = &mut h.state_mut().app().state;
    st.settings.open = true;
    st.settings.section = s;
    settle(h);
}

fn wheel(h: &mut H, at: egui::Pos2, dy: f32) {
    h.event(Event::PointerMoved(at));
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    for _ in 0..8 {
        h.step();
    }
}

fn top_of(h: &H, label: &str, exact: bool) -> Option<f32> {
    let nodes: Vec<_> = if exact {
        h.query_all_by_value(label).collect()
    } else {
        h.query_all_by_label_contains(label).collect()
    };
    nodes
        .into_iter()
        .map(|n| n.rect())
        .filter(|r| r.left() > 270.0)
        .map(|r| r.top())
        .reduce(f32::min)
}

#[test]
fn every_settings_page_scrolls_with_the_wheel() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for s in Section::ALL {
        open_settings(&mut h, s);
        let probe = if s == Section::Keyboard {
            let km = &h.state_mut().app().state.keymap;
            first_bound(km)
        } else {
            let items = settings::visible_items(&SettingsUi::default(), s);
            let Some((_, first)) = items.first() else {
                continue;
            };
            if items
                .iter()
                .filter(|(h, i)| !settings::in_more(s, h, i.label))
                .count()
                < 8
            {
                continue;
            }
            tr(first.label).to_string()
        };
        let before = top_of(&h, &probe, s == Section::Keyboard)
            .unwrap_or_else(|| panic!("{s:?}: {probe} shown"));
        wheel(&mut h, egui::pos2(600.0, 420.0), -400.0);
        let after = top_of(&h, &probe, s == Section::Keyboard);
        if s == Section::Keyboard {
            shot(&mut h, "settings_scrolled_keyboard");
        }
        assert!(
            after.is_none_or(|a| a < before - 50.0),
            "{s:?}: page did not scroll ({before} -> {after:?})"
        );
        if s == Section::Editor {
            shot(&mut h, "settings_scrolled_editor");
        }
        wheel(&mut h, egui::pos2(600.0, 420.0), 4000.0);
    }
}

#[derive(Default)]
struct NativeAux {
    events: Vec<Event>,
    tree: Vec<(String, f64, f64, f64)>,
    frames: usize,
    size: Option<egui::Vec2>,
    again: bool,
    main_asked: usize,
}

thread_local! {
    static NATIVE: RefCell<NativeAux> = RefCell::default();
}

const AUX_SIZE: egui::Vec2 = egui::vec2(760.0, 560.0);

fn render_native(h: &mut H) {
    let vid = iron_sheets::aux_window::viewport_id("settings");
    let Some(cb) = h
        .output()
        .viewport_output
        .get(&vid)
        .and_then(|v| v.viewport_ui_cb.clone())
    else {
        return;
    };
    let ctx = h.ctx.clone();
    let size = NATIVE.with(|n| n.borrow().size).unwrap_or(AUX_SIZE);
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    let info = egui::ViewportInfo {
        inner_rect: Some(rect),
        outer_rect: Some(rect),
        focused: Some(true),
        native_pixels_per_point: Some(1.0),
        ..Default::default()
    };
    let input = egui::RawInput {
        viewport_id: vid,
        viewports: std::iter::once((vid, info)).collect(),
        screen_rect: Some(rect),
        events: NATIVE.with(|n| std::mem::take(&mut n.borrow_mut().events)),
        time: Some(ctx.input(|i| i.time)),
        focused: true,
        ..Default::default()
    };
    let woken = iron_sheets::platform_egui::wakes(&ctx);
    let mut out = ctx.run_ui(input, |ui| cb(ui));
    out.textures_delta.clear();
    let by_worker = iron_sheets::platform_egui::wakes(&ctx) != woken;
    let again = out
        .viewport_output
        .get(&vid)
        .is_some_and(|v| v.repaint_delay == Duration::ZERO);
    let main_asked = out
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .is_some_and(|v| v.repaint_delay == Duration::ZERO)
        && !by_worker;
    let tree = out
        .platform_output
        .accesskit_update
        .map(|u| {
            u.nodes
                .iter()
                .filter_map(|(_, n)| {
                    let b = n.bounds()?;
                    let text = n.value().or(n.label())?.to_string();
                    Some((text, b.x0, b.y0, b.y1))
                })
                .collect()
        })
        .unwrap_or_default();
    NATIVE.with(|n| {
        let mut n = n.borrow_mut();
        n.tree = tree;
        n.frames += 1;
        n.again = again;
        n.main_asked += usize::from(main_asked);
    });
}

fn repaint_requested(h: &H) -> bool {
    let vid = iron_sheets::aux_window::viewport_id("settings");
    h.output()
        .viewport_output
        .get(&vid)
        .is_some_and(|v| v.repaint_delay == Duration::ZERO)
}

fn nstep(h: &mut H) -> bool {
    let woken = iron_sheets::platform_egui::wakes(&h.ctx);
    h.step();
    let asked = repaint_requested(h) && iron_sheets::platform_egui::wakes(&h.ctx) == woken;
    let input = NATIVE.with(|n| {
        let n = n.borrow();
        n.again || !n.events.is_empty()
    });
    if asked || input {
        render_native(h);
    }
    asked
}

fn nsettle(h: &mut H) {
    for _ in 0..8 {
        nstep(h);
    }
    for _ in wait_frames() {
        if !h.state_mut().app().state.ui.newtab.loading_lists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
        nstep(h);
    }
    for _ in 0..4 {
        nstep(h);
    }
}

fn open_native(h: &mut H, s: Section) {
    settings::with_lent(&mut h.state_mut().app().state, |st| {
        st.settings.open = true;
        st.settings.section = s;
    });
    nsettle(h);
}

fn native_top(label: &str) -> Option<f64> {
    NATIVE.with(|n| {
        n.borrow()
            .tree
            .iter()
            .filter(|(t, x, _, _)| t == label && *x > 125.0)
            .map(|(_, _, y, _)| *y)
            .reduce(f64::min)
    })
}

fn native_wheel(h: &mut H, dy: f32) {
    native_wheel_at(h, egui::pos2(500.0, 380.0), dy);
}

fn native_wheel_at(h: &mut H, at: egui::Pos2, dy: f32) {
    NATIVE.with(|n| {
        n.borrow_mut().events.extend([
            Event::PointerMoved(at),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, dy),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            },
        ]);
    });
    nsettle(h);
}

#[test]
fn every_settings_page_scrolls_in_the_separate_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx.set_embed_viewports(false);
    for s in Section::ALL {
        open_native(&mut h, s);
        let probe = if s == Section::Keyboard {
            settings::with_lent(&mut h.state_mut().app().state, |st| {
                let km = &st.keymap;
                first_bound(km)
            })
        } else {
            let items = settings::visible_items(&SettingsUi::default(), s);
            if items
                .iter()
                .filter(|(h, i)| !settings::in_more(s, h, i.label))
                .count()
                < 8
            {
                continue;
            }
            tr(items[0].0).to_string()
        };
        assert!(
            NATIVE.with(|n| n.borrow().frames) > 0,
            "separate window shown"
        );
        let before = native_top(&probe).unwrap_or_else(|| {
            panic!(
                "{s:?}: {probe} shown {:?}",
                NATIVE.with(|n| n.borrow().tree.clone())
            )
        });
        native_wheel(&mut h, -400.0);
        let after = native_top(&probe);
        assert!(
            after.is_none_or(|a| a < before - 50.0),
            "{s:?}: page did not scroll ({before} -> {after:?})"
        );
        native_wheel(&mut h, 4000.0);
    }
}

fn fullscreen_sent(h: &H) -> Option<bool> {
    h.output()
        .viewport_output
        .get(&egui::ViewportId::ROOT)?
        .commands
        .iter()
        .find_map(|c| match c {
            egui::ViewportCommand::Fullscreen(on) => Some(*on),
            _ => None,
        })
}

fn press_f11(h: &mut H) -> Option<bool> {
    h.input_mut().events.push(Event::Key {
        key: egui::Key::F11,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    fullscreen_sent(h)
}

#[test]
fn f11_toggles_fullscreen_of_the_main_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    assert_eq!(press_f11(&mut h), Some(true));
    h.input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .fullscreen = Some(true);
    assert_eq!(
        press_f11(&mut h),
        Some(false),
        "F11 again leaves fullscreen"
    );
}

fn exclude_rows(h: &mut H) {
    let st = &mut h.state_mut().app().state;
    st.settings.open = true;
    st.settings.search = "Exclude patterns".into();
    settle(h);
}

fn replace_text(h: &mut H, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.step();
    h.event(Event::Text(text.into()));
    h.step();
}

#[test]
fn list_items_are_edited_in_place_enter_commits_escape_cancels() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    exclude_rows(&mut h);
    h.get_all_by_value("node_modules")
        .next()
        .expect("item text")
        .click();
    settle(&mut h);
    replace_text(&mut h, "Edit node_modules", "vendor/**");
    shot(&mut h, "settings_list_edit");
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert_eq!(st.config.exclude_globs, ["vendor/**", "__pycache__"]);
    assert!(st.settings.editing.is_none());
    assert!(st.settings.open);
    h.get_by_label("Edit __pycache__").click();
    settle(&mut h);
    replace_text(&mut h, "Edit __pycache__", "zzz");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert_eq!(
        st.config.exclude_globs,
        ["vendor/**", "__pycache__"],
        "Esc cancels"
    );
    assert!(st.settings.editing.is_none());
    assert!(st.settings.open, "Esc only ends the edit");
    assert!(h.query_by_label("Edit __pycache__").is_some());
}

fn palette_on(h: &mut H, query: &str) {
    let st = &mut h.state_mut().app().state;
    st.commands
        .push(iron_sheets::command::Command::CommandPalette);
    settle(h);
    h.state_mut().app().state.palette.query = query.into();
    h.state_mut().app().state.palette.query_changed();
    settle(h);
}

fn status_has(h: &H, text: &str) -> bool {
    h.query_all_by_value(text).next().is_some()
        || h.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn a_shortcut_is_set_in_the_command_palette() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    palette_on(&mut h, ">cycle view");
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Enter);
    settle(&mut h);
    assert!(h.state_mut().app().state.palette.rebind.is_some());
    assert!(status_has(&h, "Press the new shortcut"));
    shot(&mut h, "palette_rebind_waiting");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::J);
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert!(st.palette.open, "the palette stays open");
    assert_eq!(
        st.config.keybindings["view.cycle"],
        vec!["Ctrl+J".to_string()]
    );
    assert!(status_has(&h, "Ctrl+J set for"));
    shot(&mut h, "palette_rebind_done");
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Enter);
    settle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::T);
    settle(&mut h);
    assert!(status_has(&h, "Conflict: Ctrl+T"), "conflicts are shown");
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Enter);
    settle(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert!(st.palette.open, "Esc only cancels the capture");
    assert!(st.settings.recording.is_none());
    assert_eq!(
        st.config.keybindings["view.cycle"],
        vec!["Ctrl+T".to_string()]
    );
}

#[test]
fn the_palette_row_menu_removes_and_resets_shortcuts() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let indexer = &h.state_mut().app().state.indexer;
    indexer.wait_idle(std::time::Duration::from_secs(30));
    palette_on(&mut h, ">cycle view");
    wait_background_idle(&mut h);
    let row = h
        .get_all_by_label_contains("Next view mode")
        .find(|n| n.rect().top() > 60.0)
        .map(|n| n.rect().center())
        .expect("command row");
    for pressed in [true, false] {
        h.event(Event::PointerMoved(row));
        h.event(Event::PointerButton {
            pos: row,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    shot(&mut h, "palette_row_menu");
    h.get_by_label("Remove shortcuts").click();
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    let c = st.keymap.index_of("view.cycle").expect("id");
    assert!(st.keymap.bindings[c].is_empty());
    assert!(st.palette.open);
    assert!(status_has(&h, "removed"));
}

#[test]
fn an_open_settings_window_grows_no_state_while_it_sits_in_the_background() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx.set_embed_viewports(false);
    for s in [Section::Files, Section::Keyboard] {
        open_native(&mut h, s);
        for _ in 0..20 {
            nstep(&mut h);
        }
        let probe = |h: &mut H| {
            let n = h.ctx.data(egui::util::IdTypeMap::len);
            settings::with_lent(&mut h.state_mut().app().state, |st| {
                (
                    n,
                    st.config_gen,
                    st.settings.path_states.len(),
                    st.settings.lines_text.len(),
                )
            })
        };
        let before = probe(&mut h);
        for _ in 0..300 {
            nstep(&mut h);
        }
        assert_eq!(probe(&mut h), before, "{s:?}");
    }
}

fn three_excludes(h: &mut H) {
    exclude_rows(h);
    h.state_mut().app().state.config.exclude_globs = ["a", "b", "c"].map(String::from).to_vec();
    settle(h);
}

fn excludes(h: &mut H) -> Vec<String> {
    h.state_mut().app().state.config.exclude_globs.clone()
}

#[test]
fn an_edit_survives_a_click_on_another_rows_button() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    three_excludes(&mut h);
    h.get_by_label("Edit a").click();
    settle(&mut h);
    replace_text(&mut h, "Edit a", "a2");
    h.get_by_label("Remove c").click();
    settle(&mut h);
    assert_eq!(excludes(&mut h), ["a2", "b"], "edit above, remove below");

    three_excludes(&mut h);
    h.get_by_label("Edit c").click();
    settle(&mut h);
    replace_text(&mut h, "Edit c", "c2");
    h.get_by_label("Remove a").click();
    settle(&mut h);
    assert_eq!(excludes(&mut h), ["b", "c2"], "edit below, remove above");

    three_excludes(&mut h);
    h.get_by_label("Edit c").click();
    settle(&mut h);
    replace_text(&mut h, "Edit c", "c2");
    h.get_by_label("Edit a").click();
    settle(&mut h);
    assert_eq!(
        excludes(&mut h),
        ["a", "b", "c2"],
        "starting another edit keeps this one"
    );
    let st = &h.state_mut().app().state;
    assert!(st.settings.editing.as_ref().is_some_and(|e| e.orig == "a"));
}

#[test]
fn text_in_a_list_field_is_kept_when_settings_closes() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    three_excludes(&mut h);
    let close = |h: &mut H| {
        h.state_mut().app().state.settings.open = false;
        settle(h);
    };
    h.get_by_label("Edit a").click();
    settle(&mut h);
    replace_text(&mut h, "Edit a", "a2");
    close(&mut h);
    assert_eq!(excludes(&mut h), ["a2", "b", "c"], "an edited entry");

    exclude_rows(&mut h);
    h.get_by_role_and_label(egui::Role::TextInput, "Exclude patterns")
        .focus();
    settle(&mut h);
    h.event(Event::Text("new".into()));
    settle(&mut h);
    assert_eq!(excludes(&mut h).len(), 3, "still being typed");
    close(&mut h);
    assert_eq!(excludes(&mut h), ["a2", "b", "c", "new"], "an added entry");
}

fn longest_section() -> (Section, &'static str) {
    Section::ALL
        .into_iter()
        .filter(|s| *s != Section::Keyboard)
        .map(|s| (s, settings::headings(s)))
        .max_by_key(|(_, h)| h.len())
        .and_then(|(s, h)| Some((s, *h.last()?)))
        .expect("a section with headings")
}

#[test]
fn the_topic_list_scrolls_in_a_short_settings_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(egui::vec2(1100.0, 400.0));
    let (s, last) = longest_section();
    open_settings(&mut h, s);
    let jump = format!("Jump to {}", tr(last));
    let bottom = |h: &H| h.get_by_label(&jump).rect().bottom();
    let window_bottom = h
        .get_all_by_label("Settings")
        .map(|n| n.rect().bottom())
        .fold(0.0_f32, f32::max);
    assert!(
        bottom(&h) > window_bottom,
        "{} below {window_bottom}: test needs a short window",
        bottom(&h)
    );
    wheel(&mut h, egui::pos2(230.0, 250.0), -2000.0);
    shot(&mut h, "settings_topics_scrolled");
    assert!(
        bottom(&h) <= window_bottom,
        "last topic visible: {} <= {window_bottom}",
        bottom(&h)
    );
    h.get_by_label(&jump).click();
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert_eq!((st.settings.section, st.settings.current), (s, Some(last)));
}

#[test]
fn the_topic_list_scrolls_in_a_short_separate_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    NATIVE.with(|n| n.borrow_mut().size = Some(egui::vec2(760.0, 300.0)));
    h.ctx.set_embed_viewports(false);
    let (s, last) = longest_section();
    open_native(&mut h, s);
    let jump = format!("Jump to {}", tr(last));
    let find = |jump: &str| {
        NATIVE.with(|n| {
            n.borrow()
                .tree
                .iter()
                .find(|(t, _, _, _)| t == jump)
                .map(|&(_, x, y0, y1)| (x, y0, y1))
        })
    };
    let (_, _, y1) = find(&jump).expect("last topic laid out");
    assert!(y1 > 300.0, "{y1}: test needs a short window");
    native_wheel_at(&mut h, egui::pos2(60.0, 150.0), -2000.0);
    let (x, y0, y1) = find(&jump).expect("last topic laid out");
    assert!(y1 <= 300.0, "last topic visible: {y1}");
    let at = egui::pos2(x as f32 + 10.0, ((y0 + y1) / 2.0) as f32);
    NATIVE.with(|n| {
        n.borrow_mut().events.extend([
            Event::PointerMoved(at),
            Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
    });
    nstep(&mut h);
    NATIVE.with(|n| {
        n.borrow_mut().events.push(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
    });
    nsettle(&mut h);
    let place = settings::with_lent(&mut h.state_mut().app().state, |st| {
        (st.settings.section, st.settings.current)
    });
    assert_eq!(place, (s, Some(last)));
    NATIVE.with(|n| n.borrow_mut().size = None);
}

fn click_native(h: &mut H, label: &str) {
    let (x, y0, y1) = NATIVE
        .with(|n| {
            n.borrow()
                .tree
                .iter()
                .filter(|(t, _, _, _)| t == label)
                .map(|&(_, x, y0, y1)| (x, y0, y1))
                .max_by(|a, b| a.1.total_cmp(&b.1))
        })
        .unwrap_or_else(|| panic!("{label} shown in the separate window"));
    let at = egui::pos2(x as f32 + 6.0, ((y0 + y1) / 2.0) as f32);
    for pressed in [true, false] {
        NATIVE.with(|n| {
            n.borrow_mut().events.extend([
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        });
        nstep(h);
    }
    nsettle(h);
}

fn line_numbers(h: &mut H) -> (bool, bool, bool, u64) {
    settings::with_lent(&mut h.state_mut().app().state, |st| {
        (
            st.config.show_line_numbers,
            st.config_global.show_line_numbers,
            st.workspace.settings.contains_key("show_line_numbers"),
            st.config_gen,
        )
    })
}

#[test]
fn an_edit_in_the_separate_window_reaches_the_config_and_its_scope() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx.set_embed_viewports(false);
    open_native(&mut h, Section::Editor);
    settings::with_lent(&mut h.state_mut().app().state, |st| {
        st.settings.search = "Show line numbers".into();
    });
    nsettle(&mut h);
    let (on, global, pinned, gen0) = line_numbers(&mut h);
    assert_eq!((on, global, pinned), (on, on, false));
    click_native(&mut h, tr("Show line numbers"));
    let (now, global, pinned, gen1) = line_numbers(&mut h);
    assert_eq!((now, global, pinned), (!on, !on, false), "all workspaces");
    assert!(gen1 > gen0, "the main frame applied the edit");

    settings::with_lent(&mut h.state_mut().app().state, |st| {
        st.settings.scope_workspace = true;
    });
    nsettle(&mut h);
    click_native(&mut h, tr("Show line numbers"));
    let (now, global, pinned, _) = line_numbers(&mut h);
    assert_eq!(
        (now, global, pinned),
        (on, !on, true),
        "this workspace only"
    );
}

#[test]
fn the_separate_window_repaints_for_main_changes_and_not_for_typing() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx.set_embed_viewports(false);
    wait_until(&mut h, "new tab lists", |h| {
        !h.state_mut().app().state.ui.newtab.loading_lists()
    });
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    open_native(&mut h, Section::Editor);
    let plain = "# Welcome\n\nStart".len();
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(plain..plain);
    }
    at_rest(&mut h);
    let frames = NATIVE.with(|n| n.borrow().frames);
    let len = |h: &mut H| {
        let st = &h.state_mut().app().state;
        st.tabs
            .active_path()
            .and_then(|p| st.docs.get(p))
            .map_or(0, |d| d.text.len())
    };
    let l0 = len(&mut h);
    let generation = |h: &mut H| {
        let st = &h.state_mut().app().state;
        st.indexer.index().read().generation()
    };
    let mut seen = [generation(&mut h); 2];
    let (mut asked, mut reindex_frames) = (0, 0);
    for i in 0..60 {
        if i < 30 {
            h.event(Event::Text("a".into()));
        }
        let before = NATIVE.with(|n| n.borrow().frames);
        let ask = nstep(&mut h);
        let now = generation(&mut h);
        if seen[0] == now {
            asked += usize::from(ask);
        } else {
            reindex_frames += NATIVE.with(|n| n.borrow().frames) - before;
        }
        seen = [seen[1], now];
    }
    assert_eq!(len(&mut h), l0 + 30, "the keys reached the editor");
    assert_eq!(asked, 0, "typing and idle frames leave Settings alone");
    assert_eq!(NATIVE.with(|n| n.borrow().frames), frames + reindex_frames);
    for _ in wait_frames() {
        if h.state_mut().app().state.docs.dirty_paths().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
        nstep(&mut h);
    }
    wait_until(&mut h, "the edit saved and indexed", |h| {
        background_work(h).is_empty()
    });
    let mut asked = false;
    for _ in wait_frames() {
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetSetting {
                label: "Show line numbers",
                value: None,
            });
        let woken = iron_sheets::platform_egui::wakes(&h.ctx);
        asked = nstep(&mut h);
        if asked || iron_sheets::platform_egui::wakes(&h.ctx) == woken {
            break;
        }
    }
    assert!(asked, "a palette toggle repaints Settings");
    assert!(NATIVE.with(|n| n.borrow().frames) > frames);
}

#[test]
fn a_shortcut_is_recorded_in_the_separate_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx.set_embed_viewports(false);
    open_native(&mut h, Section::Keyboard);
    let gen0 = h.state_mut().app().state.config_gen;
    settings::with_lent(&mut h.state_mut().app().state, |st| {
        st.settings.recording = st.keymap.index_of("view.sync");
    });
    for pressed in [true, false] {
        NATIVE.with(|n| {
            n.borrow_mut().events.push(Event::Key {
                key: egui::Key::F7,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            });
        });
        nstep(&mut h);
    }
    nsettle(&mut h);
    let (recording, saved, gen1) = settings::with_lent(&mut h.state_mut().app().state, |st| {
        (
            st.settings.recording,
            st.config.keybindings.get("view.sync").cloned(),
            st.config_gen,
        )
    });
    assert_eq!(recording, None);
    assert!(
        saved.is_some_and(|b| b.iter().any(|k| k.contains("F7"))),
        "bound and saved"
    );
    assert!(gen1 > gen0, "the main frame saw the new binding");
    assert!(
        NATIVE.with(|n| n.borrow().tree.iter().any(|t| t.0.contains("Ctrl+F7"))),
        "the window shows it"
    );
}

fn config_saved(h: &mut H) {
    let start = std::time::Instant::now();
    loop {
        let dirty = settings::with_lent(&mut h.state_mut().app().state, |st| {
            st.config_dirty_at.is_some()
        });
        let wakes = iron_sheets::platform_egui::wakes(&h.ctx);
        std::thread::sleep(Duration::from_millis(30));
        nsettle(h);
        let quiet = !dirty && iron_sheets::platform_egui::wakes(&h.ctx) == wakes;
        if quiet || start.elapsed().as_secs() > 10 {
            break;
        }
    }
}

fn at_rest(h: &mut H) {
    for _ in wait_frames() {
        nstep(h);
        let idle = background_work(h).is_empty();
        let mut told = true;
        settings::with_lent(&mut h.state_mut().app().state, |st| {
            told = st.session_dirty_at.is_some() || st.status.current().is_some();
        });
        if idle && !told {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    nsettle(h);
}

fn main_asked() -> usize {
    NATIVE.with(|n| n.borrow().main_asked)
}

#[test]
fn an_old_status_message_does_not_wake_the_main_window_from_settings() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx.set_embed_viewports(false);
    h.state_mut().app().state.status.info("Saved");
    settle(&mut h);
    open_native(&mut h, Section::General);
    at_rest(&mut h);
    let asked = main_asked();
    for i in 0..10 {
        NATIVE.with(|n| {
            n.borrow_mut()
                .events
                .push(Event::PointerMoved(egui::pos2(300.0, 100.0 + i as f32)));
        });
        nstep(&mut h);
    }
    assert_eq!(
        main_asked(),
        asked,
        "Settings input leaves the main window idle"
    );
}

#[test]
fn no_settings_page_keeps_reporting_changes() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx.set_embed_viewports(false);
    settle(&mut h);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    wait_background_idle(&mut h);
    for s in Section::ALL {
        open_native(&mut h, s);
        nsettle(&mut h);
        config_saved(&mut h);
        let asked = main_asked();
        let gen0 = settings::with_lent(&mut h.state_mut().app().state, |st| st.config_gen);
        let mut repaints = 0;
        for _ in 0..6 {
            NATIVE.with(|n| n.borrow_mut().again = true);
            repaints += usize::from(nstep(&mut h));
        }
        let gen1 = settings::with_lent(&mut h.state_mut().app().state, |st| st.config_gen);
        assert_eq!(
            main_asked(),
            asked,
            "{s:?} wakes the main window on idle passes"
        );
        assert_eq!(repaints, 0, "{s:?} repaints Settings on idle passes");
        assert_eq!(gen1, gen0, "{s:?} changes the config on idle passes");
    }
}

#[test]
fn an_empty_quote_list_does_not_keep_waking_the_main_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx.set_embed_viewports(false);
    {
        let st = &mut h.state_mut().app().state;
        st.config.newtab_quotes = true;
        st.config.newtab_quotes_file = fx.notes().join("missing-quotes.txt").display().to_string();
        st.touch_config();
    }
    settle(&mut h);
    open_native(&mut h, Section::Appearance);
    settings::with_lent(&mut h.state_mut().app().state, |st| {
        st.settings.search = "New-tab quote".into();
    });
    nsettle(&mut h);
    assert!(
        NATIVE.with(|n| n
            .borrow()
            .tree
            .iter()
            .any(|(t, ..)| t.contains("New-tab quote"))),
        "the quote row is shown"
    );
    let quiet = wait_frames().take(200).any(|_| {
        let asked = main_asked();
        for _ in 0..6 {
            NATIVE.with(|n| n.borrow_mut().again = true);
            nstep(&mut h);
        }
        main_asked() == asked
    });
    assert!(quiet, "the main window is woken again and again");
}

fn first_bound(km: &iron_sheets::keymap::Keymap) -> String {
    settings::keyboard_groups(km, "", settings::KbShow::default())
        .into_iter()
        .find_map(|r| match r {
            settings::KbRow::Cmd(i) => Some(tr(km.entries[i].title).to_string()),
            settings::KbRow::Group(_) => None,
        })
        .unwrap_or_default()
}
