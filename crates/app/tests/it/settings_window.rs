use crate::common::*;
use egui::Event;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::settings::{self, Section, SettingsUi};
use iron_sheets_app_core::i18n::tr;
use std::cell::RefCell;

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
            tr(km.entries[settings::keyboard_rows(km, "")[0]].title).to_string()
        } else {
            let items = settings::visible_items(&SettingsUi::default(), s);
            let Some((_, first)) = items.first() else {
                continue;
            };
            if items.len() < 8 {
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
}

thread_local! {
    static NATIVE: RefCell<NativeAux> = RefCell::default();
}

const AUX_SIZE: egui::Vec2 = egui::vec2(760.0, 560.0);

fn native_viewports() {
    egui::Context::set_immediate_viewport_renderer(|ctx, mut vp| {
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
            viewport_id: vp.ids.this,
            viewports: std::iter::once((vp.ids.this, info)).collect(),
            screen_rect: Some(rect),
            events: NATIVE.with(|n| std::mem::take(&mut n.borrow_mut().events)),
            time: Some(ctx.input(|i| i.time)),
            focused: true,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| (vp.viewport_ui_cb)(ui));
        out.textures_delta.clear();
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
        });
    });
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
        ])
    });
    for _ in 0..8 {
        h.step();
    }
}

#[test]
fn every_settings_page_scrolls_in_the_separate_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    native_viewports();
    h.ctx.set_embed_viewports(false);
    for s in Section::ALL {
        let st = &mut h.state_mut().app().state;
        st.settings.open = true;
        st.settings.section = s;
        settle(&mut h);
        let probe = if s == Section::Keyboard {
            let km = &h.state_mut().app().state.keymap;
            tr(km.entries[settings::keyboard_rows(km, "")[0]].title).to_string()
        } else {
            let items = settings::visible_items(&SettingsUi::default(), s);
            if items.len() < 8 {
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
    palette_on(&mut h, ">cycle view");
    let row = h
        .get_all_by_label_contains("Cycle")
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
    native_viewports();
    h.ctx.set_embed_viewports(false);
    for s in [Section::Files, Section::Keyboard] {
        open_settings(&mut h, s);
        for _ in 0..20 {
            h.step();
        }
        let probe = |h: &mut H| {
            let n = h.ctx.data(|d| d.len());
            let st = &h.state_mut().app().state;
            (
                n,
                st.config_gen,
                st.settings.path_states.len(),
                st.settings.lines_text.len(),
            )
        };
        let before = probe(&mut h);
        for _ in 0..300 {
            h.step();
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
    native_viewports();
    NATIVE.with(|n| n.borrow_mut().size = Some(egui::vec2(760.0, 300.0)));
    h.ctx.set_embed_viewports(false);
    let (s, last) = longest_section();
    open_settings(&mut h, s);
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
        ])
    });
    h.step();
    NATIVE.with(|n| {
        n.borrow_mut().events.push(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        })
    });
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert_eq!((st.settings.section, st.settings.current), (s, Some(last)));
    NATIVE.with(|n| n.borrow_mut().size = None);
}
