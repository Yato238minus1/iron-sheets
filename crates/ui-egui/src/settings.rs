use crate::keymap::{Captured, FIXED_KEYS};
use crate::keys::Shortcut;
use crate::keys::format_shortcut;
pub use crate::settings_model::*;
use crate::state::AppState;
use crate::theme_model::{Rgba, contrast_ratio, format_hex};
use egui::{Color32, RichText};
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::tr_noop;
use iron_sheets_core::config::{AppConfig, MathSyntax, ViewMode};

pub fn handle_recording(state: &mut AppState, ctx: &egui::Context) -> bool {
    let waiting = kb_search(ctx).waiting;
    if state.settings.recording.is_none() && !waiting {
        if crate::keys_egui::capture_pending(ctx).is_some() {
            crate::keys_egui::reset_capture(ctx);
        }
        return false;
    }
    let from_palette = state.palette.rebind.is_some();
    if crate::aux_window::is_native(ctx)
        && (ctx.viewport_id() == egui::ViewportId::ROOT) != from_palette
    {
        return false;
    }
    if waiting {
        match crate::keys_egui::capture(ctx) {
            Captured::Nothing => {}
            Captured::Cancelled => set_kb_search(ctx, KbSearch::default()),
            Captured::Key(sc) => set_kb_search(
                ctx,
                KbSearch {
                    waiting: false,
                    found: Some(sc),
                },
            ),
        }
        return true;
    }
    handle_captured(state, crate::keys_egui::capture(ctx))
}

#[derive(Clone, Copy, Default)]
struct KbSearch {
    waiting: bool,
    found: Option<Shortcut>,
}

fn kb_search_id() -> egui::Id {
    egui::Id::unique("settings_kb_search")
}

fn kb_search(ctx: &egui::Context) -> KbSearch {
    ctx.data(|d| d.get_temp(kb_search_id())).unwrap_or_default()
}

fn set_kb_search(ctx: &egui::Context, s: KbSearch) {
    ctx.data_mut(|d| d.insert_temp(kb_search_id(), s));
}

fn opened_key() -> egui::Id {
    egui::Id::unique("settings_opened")
}

const SPEC: crate::aux_window::AuxSpec<'static> = crate::aux_window::AuxSpec {
    id: "settings",
    title: tr_noop!("Settings"),
    default_size: egui::vec2(760.0, 560.0),
    min_size: egui::vec2(520.0, 320.0),
};

fn sync_open(state: &mut AppState, open: bool) {
    let cur = state.config.settings_window;
    if cur.is_some_and(|g| g.open) != open {
        let mut g = cur.unwrap_or_default();
        g.open = open;
        state.config.settings_window = Some(g);
        state.touch_config();
    }
}

pub fn show(ctx: &egui::Context, state: &mut AppState) {
    if !state.settings.open {
        state.settings.browse = None;
        state.settings.editing = None;
        state.settings.edits_done.clear();
        sync_open(state, false);
        crate::aux_window::reset(ctx, &SPEC);
        if ctx.data(|d| d.get_temp::<bool>(opened_key())).is_some() {
            ctx.data_mut(|d| d.remove::<bool>(opened_key()));
        }
        if kb_search(ctx).waiting || kb_search(ctx).found.is_some() {
            set_kb_search(ctx, KbSearch::default());
        }
        return;
    }
    sync_open(state, true);
    let just_opened = ctx.data(|d| d.get_temp::<bool>(opened_key())).is_none();
    if just_opened {
        ctx.data_mut(|d| d.insert_temp(opened_key(), true));
        state.settings.snippet_list = None;
    }
    let focus = std::mem::take(&mut state.settings.focus_request);
    let mut geom = state.config.settings_window.unwrap_or_default();
    let mut ui_state = std::mem::take(&mut state.settings);
    let mut changed = false;
    let spec = crate::aux_window::AuxSpec {
        title: tr(SPEC.title),
        ..SPEC
    };
    let shown = crate::aux_window::show(ctx, &spec, &mut geom, focus, |ui| {
        if !ui.ctx().embed_viewports() {
            let mut tmp = std::mem::take(&mut ui_state);
            std::mem::swap(&mut state.settings, &mut tmp);
            handle_recording(state, ui.ctx());
            std::mem::swap(&mut state.settings, &mut tmp);
            ui_state = tmp;
        }
        content(ui, state, &mut ui_state, &mut changed, just_opened);
    });
    if shown.close {
        ui_state.open = false;
        ui_state.recording = None;
        changed = true;
        ctx.request_repaint();
    }
    state.settings = ui_state;
    if shown.geom_changed {
        state.config.settings_window = Some(geom);
        state.config_dirty_at = Some(std::time::Instant::now());
    }
    if changed {
        state.touch_config();
        apply(state, false);
    }
}

fn content(
    ui: &mut egui::Ui,
    state: &mut AppState,
    ui_state: &mut SettingsUi,
    changed: &mut bool,
    focus_search: bool,
) {
    ui.visuals_mut().text_cursor.blink = false;
    if !ui.ctx().embed_viewports() {
        nav_keys(ui.ctx(), ui_state, state.config.mouse_nav_buttons);
    }
    if focus_search {
        ui_state.path_states.clear();
    }
    match poll_browse(ui_state, &mut state.config, &state.workspace.roots) {
        Ok(c) => *changed |= c,
        Err(e) => state.status.error(e),
    }
    if ui_state.editing.is_some()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        ui_state.editing = None;
    }
    let clear_on_esc = !ui_state.search.is_empty()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if clear_on_esc {
        ui_state.search.clear();
    }
    if state.config.professional {
        ui.label(
            RichText::new(tr(
                "Professional mode is on: appearance settings apply when you turn it off",
            ))
            .weak(),
        );
    }
    ui.horizontal(|ui| {
        let l = ui.label(tr("Search settings"));
        let r = ui.add(
            egui::TextEdit::singleline(&mut ui_state.search)
                .id(search_id())
                .hint_text(tr("Search all settings"))
                .desired_width(260.0),
        );
        let r = r.labelled_by(l.id);
        if focus_search || clear_on_esc {
            r.request_focus();
        }
        if !ui_state.search.is_empty()
            && crate::icons::icon_button(ui, crate::icons::Icon::Close, tr("Clear"))
                .on_hover_text(tr("Clear the search"))
                .clicked()
        {
            ui_state.search.clear();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(tr("Reset all"))
                .on_hover_text(tr("Reset every option and shortcut to its default"))
                .clicked()
            {
                reset_all(state);
                ui_state.lines_text.clear();
                *changed = true;
            }
        });
    });
    ui.separator();
    egui::Panel::left("settings_sections")
        .resizable(false)
        .exact_size(120.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("settings_sections_scroll")
                .auto_shrink(false)
                .show(ui, |ui| sections_list(ui, ui_state));
        });
    egui::CentralPanel::default().show(ui, |ui| {
        let searching = !ui_state.search.trim().is_empty();
        nav_bar(ui, ui_state, searching);
        if (searching || ui_state.section != Section::Keyboard) && kb_search(ui.ctx()).waiting {
            set_kb_search(ui.ctx(), KbSearch::default());
        }
        if !searching && ui_state.section == Section::Keyboard {
            keyboard_section(ui, state, ui_state);
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let mut shown = 0;
                let view_top = ui.clip_rect().top() + 8.0;
                let mut current: Option<&'static str> = None;
                let now = ui.input(|i| i.time);
                let (mut last, mut last_head): (Option<Section>, Option<&str>) = (None, None);
                let sel_section = ui_state.section;
                let visible = visible_items(ui_state, sel_section);
                for (head, it) in visible {
                    if searching && last != Some(it.section) {
                        ui.add_space(6.0);
                        ui.heading(tr(it.section.title()));
                        last = Some(it.section);
                        last_head = None;
                    }
                    if last_head != Some(head) {
                        ui.add_space(if last_head.is_some() { 12.0 } else { 4.0 });
                        let flash_bg = ui.painter().add(egui::Shape::Noop);
                        let r = if head == it.label {
                            ui.separator()
                        } else {
                            let r =
                                ui.label(egui::RichText::new(tr(head)).strong().size(
                                    ui.style().text_styles[&egui::TextStyle::Body].size * 1.15,
                                ));
                            ui.separator();
                            r
                        };
                        if ui_state.jump == Some(head) {
                            r.scroll_to_me(Some(egui::Align::TOP));
                            ui_state.jump = None;
                        }
                        if current.is_none() || r.rect.top() <= view_top {
                            current = Some(head);
                        }
                        if let Some((_, t)) = ui_state.flash.filter(|f| f.0 == head) {
                            let k = (1.0 - (now - t) / FLASH_SECS).clamp(0.0, 1.0) as f32;
                            if k > 0.0 {
                                let bottom = r
                                    .rect
                                    .bottom()
                                    .max(r.rect.top() + 1.6 * ui.spacing().interact_size.y);
                                let band = egui::Rect::from_x_y_ranges(
                                    ui.max_rect().x_range(),
                                    r.rect.top() - 4.0..=bottom + 4.0,
                                );
                                let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.6 * k);
                                ui.painter()
                                    .set(flash_bg, egui::Shape::rect_filled(band, 4.0, fill));
                                ui.ctx().request_repaint();
                            } else {
                                ui_state.flash = None;
                            }
                        }
                        last_head = Some(head);
                    }
                    shown += 1;
                    *changed |= item_row(ui, state, ui_state, it);
                    let here = (if searching { it.section } else { sel_section }, head);
                    also_links(ui, ui_state, it.label, here);
                }
                if ui.rect_contains_pointer(ui.clip_rect())
                    && ui.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO)
                {
                    ui_state.hold = false;
                }
                if ui_state.jump.is_none() && !ui_state.hold && !searching {
                    ui_state.current = current;
                }
                if searching {
                    if shown == 0 {
                        ui.label(tr("No matching option"));
                    }
                    let kb = matching_commands(&ui_state.search);
                    if kb > 0
                        && ui
                            .link(trn(
                                "{n} matching shortcut in Keyboard",
                                "{n} matching shortcuts in Keyboard",
                                kb,
                            ))
                            .clicked()
                    {
                        ui_state.kb_filter = ui_state.search.trim().to_string();
                        ui_state.go(Section::Keyboard, None, ui.input(|i| i.time));
                    }
                }
            });
    });
    ui_state.edits_done.clear();
}

fn sections_list(ui: &mut egui::Ui, ui_state: &mut SettingsUi) {
    let sec_focus_id = egui::Id::NULL.with("settings_pending_sec_focus");
    let pending_focus: Option<usize> = ui.data_mut(|d| d.remove_temp(sec_focus_id));
    let mut any_focused = None;
    for (idx, s) in Section::ALL.iter().copied().enumerate() {
        let sel = ui_state.search.trim().is_empty() && ui_state.section == s;
        let resp = ui.selectable_label(sel, tr(s.title()));
        if pending_focus == Some(idx) {
            resp.request_focus();
        }
        if resp.has_focus() {
            any_focused = Some(idx);
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resp.id,
                    egui::EventFilter {
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
        }
        if resp.clicked() {
            ui_state.go(s, None, ui.input(|i| i.time));
            resp.request_focus();
        }
        if sel && s != Section::Keyboard {
            for h in iron_sheets_app_core::settings_model::headings(s) {
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    let here = ui_state.current == Some(h);
                    let r = ui.add(
                        egui::Button::selectable(here, egui::RichText::new(tr(h)).small())
                            .frame_when_inactive(false)
                            .wrap(),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Link,
                            true,
                            fill(tr("Jump to {heading}"), &[("heading", tr(h))]),
                        )
                    });
                    if r.clicked() {
                        ui_state.go(s, Some(h), ui.input(|i| i.time));
                    }
                });
            }
        }
    }
    if let Some(cur) = any_focused {
        let n = Section::ALL.len();
        let (down, up, home, end) = ui.input_mut(|i| {
            let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
            (
                k(egui::Key::ArrowDown),
                k(egui::Key::ArrowUp),
                k(egui::Key::Home),
                k(egui::Key::End),
            )
        });
        let next = if down {
            Some((cur + 1).min(n - 1))
        } else if up {
            Some(cur.saturating_sub(1))
        } else if home {
            Some(0)
        } else if end {
            Some(n - 1)
        } else {
            None
        };
        if let Some(target) = next {
            ui_state.section = Section::ALL[target];
            ui_state.search.clear();
            ui.data_mut(|d| d.insert_temp(sec_focus_id, target));
        }
    }
}

const FLASH_SECS: f64 = 1.0;

fn search_id() -> egui::Id {
    egui::Id::unique("settings_search")
}

pub fn nav_keys(ctx: &egui::Context, ui_state: &mut SettingsUi, mouse: bool) {
    let (side_back, side_fwd) = ctx.input(|i| {
        (
            mouse && i.pointer.button_pressed(egui::PointerButton::Extra1),
            mouse && i.pointer.button_pressed(egui::PointerButton::Extra2),
        )
    });
    let typing = ctx.text_edit_focused()
        && !(ui_state.search.is_empty() && ctx.memory(|m| m.focused()) == Some(search_id()));
    if ui_state.recording.is_some() || kb_search(ctx).waiting {
        return;
    }
    let (back, fwd, now) = ctx.input_mut(|i| {
        (
            side_back || !typing && i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft),
            side_fwd || !typing && i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight),
            i.time,
        )
    });
    if back {
        ui_state.go_back(now);
    } else if fwd {
        ui_state.go_forward(now);
    }
}

fn nav_bar(ui: &mut egui::Ui, ui_state: &mut SettingsUi, searching: bool) {
    ui.horizontal(|ui| {
        let now = ui.input(|i| i.time);
        let arrow = |ui: &mut egui::Ui, on: bool, icon, name, hint| {
            ui.add_enabled_ui(on, |ui| {
                crate::icons::icon_button(ui, icon, tr(name)).on_hover_text(tr(hint))
            })
            .inner
            .clicked()
        };
        let (b, f) = (!ui_state.back.is_empty(), !ui_state.fwd.is_empty());
        if arrow(
            ui,
            b,
            crate::icons::Icon::Left,
            tr_noop!("Back"),
            tr_noop!("Back (Alt+Left)"),
        ) {
            ui_state.go_back(now);
        }
        if arrow(
            ui,
            f,
            crate::icons::Icon::Right,
            tr_noop!("Forward"),
            tr_noop!("Forward (Alt+Right)"),
        ) {
            ui_state.go_forward(now);
        }
        if !searching {
            let place = match ui_state.current {
                Some(h) if ui_state.section != Section::Keyboard => {
                    format!("{} › {}", tr(ui_state.section.title()), tr(h))
                }
                _ => tr(ui_state.section.title()).to_string(),
            };
            ui.label(RichText::new(place).strong());
        }
    });
}

const ZOOM_LABEL: &str = "UI zoom";

fn lenient_number(s: &str) -> Option<f64> {
    let t: String = s
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            ',' => '.',
            '−' => '-',
            c => c,
        })
        .collect();
    let end = t
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+'))))
        .map_or(t.len(), |(i, _)| i);
    t[..end].parse().ok()
}

fn zoom_value(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    label: egui::Id,
) -> bool {
    let buf_id = ui.scope_id().with("ui_zoom_drag");
    let held: Option<f32> = ui.data(|d| d.get_temp(buf_id));
    let mut v = held.unwrap_or(*value);
    let r = ui
        .add(
            egui::DragValue::new(&mut v)
                .range(range)
                .speed(0.005)
                .fixed_decimals(2)
                .custom_parser(lenient_number),
        )
        .labelled_by(label);
    let mut changed = false;
    if r.dragged() {
        ui.data_mut(|d| d.insert_temp(buf_id, v));
    } else {
        if held.is_some() {
            ui.data_mut(|d| d.remove::<f32>(buf_id));
        }
        if held.is_some() || r.changed() {
            let v = (v * 100.0).round() / 100.0;
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                changed = true;
            }
        }
    }
    changed
}

fn view_label(v: ViewMode) -> &'static str {
    match v {
        ViewMode::Source => tr("Source"),
        ViewMode::Live => tr("Live"),
        ViewMode::Split => tr("Split"),
        ViewMode::Preview => tr("Preview"),
    }
}

pub fn rgb_row(ui: &mut egui::Ui, value: &mut String, auto: Color32, label: egui::Id) -> bool {
    let set = iron_sheets_app_core::settings_model::parse_rgb(value)
        .map(|[r, g, b]| Color32::from_rgb(r, g, b));
    let mut c = set.unwrap_or(auto);
    let r =
        egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque)
            .labelled_by(label);
    let mut changed = false;
    if r.changed() {
        *value = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        changed = true;
    }
    if set.is_none() {
        ui.weak(tr("automatic"));
    } else if ui
        .small_button(tr("Automatic"))
        .on_hover_text(tr("Use a colour picked for you"))
        .clicked()
    {
        value.clear();
        changed = true;
    }
    changed
}

fn color_row(ui: &mut egui::Ui, cfg: &mut AppConfig, key: &'static str) -> bool {
    let mut changed = false;
    let hc = cfg.high_contrast;
    for dark in [true, false] {
        let name = if dark { tr("Dark") } else { tr("Light") };
        let model = crate::theme::Theme::model_for(cfg, dark, hc);
        let Some(shown) = model.color_of(key) else {
            continue;
        };
        let pend_id = ui.scope_id().with(("color_pending", key, dark));
        let pending: Option<Color32> = ui.data(|d| d.get_temp(pend_id));
        let mut c = pending.unwrap_or_else(|| crate::theme::color32(shown));
        ui.label(name);
        let r = egui::color_picker::color_edit_button_srgba(
            ui,
            &mut c,
            egui::color_picker::Alpha::Opaque,
        );
        r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                fill(tr("{theme} colour"), &[("theme", name)]),
            )
        });
        if r.changed() {
            ui.data_mut(|d| d.insert_temp(pend_id, c));
        } else if pending.is_some() && !ui.input(|i| i.pointer.any_down()) {
            ui.data_mut(|d| d.remove::<Color32>(pend_id));
            let hex = format_hex(Rgba::rgb(c.r(), c.g(), c.b()));
            let map = if dark {
                &mut cfg.colors_dark
            } else {
                &mut cfg.colors_light
            };
            if map.get(key) != Some(&hex) {
                map.insert(key.to_string(), hex);
                changed = true;
            }
        }
        let map = if dark {
            &mut cfg.colors_dark
        } else {
            &mut cfg.colors_light
        };
        if map.contains_key(key)
            && ui
                .small_button(tr("Reset"))
                .on_hover_text(fill(
                    tr("Back to the {theme} theme's own colour"),
                    &[("theme", name)],
                ))
                .clicked()
        {
            map.remove(key);
            changed = true;
        }
        if !matches!(key, "accent" | "editor_bg") {
            let m = crate::theme::Theme::model_for(cfg, dark, hc);
            let ratio = contrast_ratio(m.color_of(key).unwrap_or(Rgba::BLACK), m.ui.panel_fill);
            if ratio < 3.0 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    fill(
                        tr("low contrast ({ratio}:1)"),
                        &[("ratio", &format!("{ratio:.1}"))],
                    ),
                );
            }
        }
        ui.add_space(8.0);
    }
    changed
}

fn combo_icon(
    id: &'static str,
) -> impl FnOnce(&egui::Ui, egui::Rect, &egui::style::WidgetVisuals, bool) + 'static {
    move |ui, rect, visuals, open| {
        let t = crate::anim::bool_t(
            ui,
            egui::Id::NULL.with(("combo_chevron", id)),
            open,
            crate::anim::Group::Menus,
        );
        crate::anim::arrow(ui.painter(), rect.center(), t, visuals.fg_stroke.color);
    }
}

fn also_links(
    ui: &mut egui::Ui,
    ui_state: &mut SettingsUi,
    label: &'static str,
    here: (iron_sheets_app_core::settings_model::Section, &'static str),
) {
    let others: Vec<_> = iron_sheets_app_core::settings_model::places(label)
        .into_iter()
        .filter(|p| *p != here)
        .collect();
    if others.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.add_space(20.0);
        for (s, h) in others {
            let place = format!("{} › {}", tr(s.title()), tr(h));
            let text = fill(tr("Also in {place}"), &[("place", &place)]);
            if ui.link(RichText::new(text).small()).clicked() {
                ui_state.go(s, Some(h), ui.input(|i| i.time));
            }
        }
    });
}

fn item_row(ui: &mut egui::Ui, state: &mut AppState, ui_state: &mut SettingsUi, it: &Item) -> bool {
    let mut changed = false;
    let cfg = &mut state.config;
    ui.horizontal_wrapped(|ui| {
        let label = if it.restart {
            fill(
                tr("{label} (applies after restart)"),
                &[("label", tr(it.label))],
            )
        } else {
            tr(it.label).to_string()
        };
        let lab = match &it.kind {
            Kind::Bool(f) => {
                let r = ui.checkbox(f(cfg), label).on_hover_text(tr(it.help));
                changed |= r.changed();
                None
            }
            _ => Some(ui.label(label)),
        };
        let Some(lab) = lab else { return };
        let lab = lab.on_hover_text(tr(it.help));
        match &it.kind {
            Kind::Bool(_) => {}
            Kind::F32(f, lo, hi) if it.label == ZOOM_LABEL => {
                changed |= zoom_value(ui, f(cfg), *lo..=*hi, lab.id);
            }
            Kind::F32(f, lo, hi) => {
                let r = ui
                    .add(
                        egui::DragValue::new(f(cfg))
                            .range(*lo..=*hi)
                            .speed(((*hi - *lo) / 200.0).max(0.005))
                            .max_decimals(2)
                            .custom_parser(lenient_number),
                    )
                    .labelled_by(lab.id);
                changed |= r.changed();
            }
            Kind::U32(f, lo, hi) => {
                let speed = ((*hi - *lo) as f64 / 200.0).max(1.0);
                let r = ui
                    .add(
                        egui::DragValue::new(f(cfg))
                            .range(*lo..=*hi)
                            .speed(speed)
                            .custom_parser(lenient_number),
                    )
                    .labelled_by(lab.id);
                changed |= r.changed();
            }
            Kind::Slider(f, lo, hi) => {
                let r = ui
                    .add(egui::Slider::new(f(cfg), *lo..=*hi))
                    .labelled_by(lab.id);
                changed |= r.drag_stopped() || (r.changed() && !r.dragged());
            }
            Kind::DailyRoot => {
                let cur = if cfg.daily_root.is_empty() {
                    tr("First folder").to_string()
                } else {
                    cfg.daily_root.clone()
                };
                egui::ComboBox::from_id_salt("opt_dailyroot")
                    .icon(combo_icon("opt_dailyroot"))
                    .selected_text(cur)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(cfg.daily_root.is_empty(), tr("First folder"))
                            .clicked()
                        {
                            cfg.daily_root.clear();
                            changed = true;
                        }
                        for r in &state.workspace.roots {
                            let s = r.to_string_lossy();
                            if ui
                                .selectable_label(cfg.daily_root == *s, s.as_ref())
                                .clicked()
                            {
                                cfg.daily_root = s.into_owned();
                                changed = true;
                            }
                        }
                    })
                    .response
                    .labelled_by(lab.id);
            }
            Kind::Theme => {
                let cur = if cfg.theme_file.is_empty() {
                    tr("Default").to_string()
                } else {
                    ui_state
                        .theme
                        .as_ref()
                        .map_or_else(|| cfg.theme_file.clone(), |t| t.name.clone())
                };
                let r = egui::ComboBox::from_id_salt("opt_theme")
                    .icon(combo_icon("opt_theme"))
                    .selected_text(cur)
                    .show_ui(ui, |ui| {
                        let list = ui_state
                            .theme_list
                            .get_or_insert_with(|| iron_sheets_core::themes::list(&state.dirs));
                        if ui
                            .selectable_label(cfg.theme_file.is_empty(), tr("Default"))
                            .clicked()
                        {
                            cfg.theme_file.clear();
                            changed = true;
                        }
                        for (id, name) in list.iter() {
                            if ui.selectable_label(cfg.theme_file == *id, name).clicked() {
                                cfg.theme_file = id.clone();
                                changed = true;
                            }
                        }
                    });
                if r.inner.is_none() {
                    ui_state.theme_list = None;
                }
                r.response.labelled_by(lab.id);
                if ui
                    .small_button(tr("Themes"))
                    .on_hover_text(tr(
                        "Open the folder with your theme files in the file manager",
                    ))
                    .clicked()
                {
                    state
                        .commands
                        .push(iron_sheets_app_core::command::Command::OpenThemesFolder);
                }
            }
            Kind::Snippets => {
                let list = ui_state
                    .snippet_list
                    .get_or_insert_with(|| iron_sheets_core::themes::list_snippets(&state.dirs));
                let missing: Vec<String> = cfg
                    .snippets
                    .iter()
                    .filter(|id| !list.contains(id))
                    .cloned()
                    .collect();
                if list.is_empty() && missing.is_empty() {
                    ui.weak(tr("none in the snippets folder"));
                }
                for id in list.iter().chain(&missing) {
                    let mut on = cfg.snippets.contains(id);
                    let label = if missing.contains(id) {
                        fill(tr("{id} (missing)"), &[("id", &id.clone())])
                    } else {
                        id.clone()
                    };
                    if ui.checkbox(&mut on, label).changed() {
                        cfg.snippets.retain(|s| s != id);
                        if on {
                            cfg.snippets.push(id.clone());
                            cfg.snippets.sort();
                        }
                        changed = true;
                    }
                }
                if ui
                    .small_button(tr("Snippets"))
                    .on_hover_text(tr(
                        "Open the folder with your snippet files in the file manager",
                    ))
                    .clicked()
                {
                    state
                        .commands
                        .push(iron_sheets_app_core::command::Command::OpenSnippetsFolder);
                }
                if ui
                    .small_button(tr("Reload"))
                    .on_hover_text(tr("Read the theme and snippet files again"))
                    .clicked()
                {
                    state
                        .commands
                        .push(iron_sheets_app_core::command::Command::ReloadThemes);
                }
            }
            Kind::View => {
                let (cur, live) = (cfg.default_view, cfg.module_live);
                egui::ComboBox::from_id_salt("opt_view")
                    .icon(combo_icon("opt_view"))
                    .selected_text(view_label(cur))
                    .show_ui(ui, |ui| {
                        for v in [
                            ViewMode::Source,
                            ViewMode::Live,
                            ViewMode::Split,
                            ViewMode::Preview,
                        ]
                        .into_iter()
                        .filter(|&v| v != ViewMode::Live || live)
                        {
                            changed |= ui
                                .selectable_value(&mut cfg.default_view, v, view_label(v))
                                .changed();
                        }
                    })
                    .response
                    .labelled_by(lab.id);
            }
            Kind::MathSyntax => {
                egui::ComboBox::from_id_salt("opt_mathsyntax")
                    .icon(combo_icon("opt_mathsyntax"))
                    .selected_text(format!("{:?}", cfg.math_syntax))
                    .show_ui(ui, |ui| {
                        for v in [MathSyntax::Auto, MathSyntax::Typst, MathSyntax::Latex] {
                            changed |= ui
                                .selectable_value(&mut cfg.math_syntax, v, format!("{v:?}"))
                                .changed();
                        }
                    })
                    .response
                    .labelled_by(lab.id);
            }
            Kind::Choice(f, list) => {
                let cur = f(cfg).id().to_owned();
                let list: Vec<_> = list
                    .iter()
                    .filter(|(id, _)| cfg!(feature = "font-lilex") || *id != "lilex")
                    .collect();
                let text = list
                    .iter()
                    .find(|(id, _)| *id == cur)
                    .map_or(list[0].1, |(_, l)| *l);
                egui::ComboBox::from_id_salt(it.label)
                    .icon(combo_icon(it.label))
                    .selected_text(tr(text))
                    .show_ui(ui, |ui| {
                        for (id, label) in list.iter().copied() {
                            if ui.selectable_label(cur == *id, tr(label)).clicked() && cur != *id {
                                f(cfg).set_id(id);
                                changed = true;
                            }
                        }
                    })
                    .response
                    .labelled_by(lab.id);
            }
            Kind::Text(f) => {
                let r = ui
                    .add(
                        egui::TextEdit::singleline(f(cfg))
                            .hint_text(tr("none"))
                            .desired_width(260.0),
                    )
                    .labelled_by(lab.id);
                if r.lost_focus() {
                    changed = true;
                }
            }
            Kind::Path(f, k) => {
                let r = ui
                    .add(
                        egui::TextEdit::singleline(f(cfg))
                            .hint_text(tr("none"))
                            .desired_width(260.0),
                    )
                    .labelled_by(lab.id);
                if r.lost_focus() {
                    changed = true;
                }
                browse_button(
                    ui,
                    ui_state,
                    it.label,
                    *k,
                    &state.workspace.roots,
                    &mut state.status,
                );
                let cur = f(cfg).clone();
                let at = Places {
                    base: &state.dirs.config,
                    roots: &state.workspace.roots,
                    index: &state.indexer,
                };
                if let Some(n) = (!r.has_focus())
                    .then(|| path_hint(ui, ui_state, &at, &cur, *k))
                    .flatten()
                {
                    *f(cfg) = n;
                    changed = true;
                }
            }
            Kind::Action(button, cmd) => {
                if ui
                    .button(tr(button))
                    .labelled_by(lab.id)
                    .clicked()
                {
                    state.commands.push(cmd());
                }
            }
            Kind::Rgb(f) => {
                #[cfg(feature = "collab")]
                let auto = {
                    changed |= iron_sheets_app_core::collab::session::ensure_seed(cfg);
                    let [r, g, b] = iron_sheets_app_core::collab::session::auto_color(cfg);
                    Color32::from_rgb(r, g, b)
                };
                #[cfg(not(feature = "collab"))]
                let auto = Color32::GRAY;
                changed |= rgb_row(ui, f(cfg), auto, lab.id);
            }
            Kind::Color(key) => {
                changed |= color_row(ui, cfg, key);
            }
            Kind::SidebarViews => {
                ui.vertical(|ui| {
                    let layout =
                        iron_sheets_app_core::settings_model::sidebar_layout(&cfg.sidebar_views);
                    for (i, &(v, shown)) in layout.iter().enumerate() {
                        let name = crate::sidebar::label(v);
                        ui.horizontal(|ui| {
                            let mut on = shown;
                            if ui.checkbox(&mut on, name).changed() {
                                iron_sheets_app_core::settings_model::set_sidebar_view_shown(
                                    &mut cfg.sidebar_views,
                                    v,
                                    on,
                                );
                                changed = true;
                            }
                            for (delta, icon, dir, ok) in [
                                (-1, crate::icons::Icon::Up, tr("Move {name} up"), i > 0),
                                (
                                    1,
                                    crate::icons::Icon::Down,
                                    tr("Move {name} down"),
                                    i + 1 < layout.len(),
                                ),
                            ] {
                                let r = ui
                                    .add_enabled_ui(ok, |ui| {
                                        crate::icons::button(
                                            ui,
                                            icon,
                                            &fill(dir, &[("name", name)]),
                                        )
                                    })
                                    .inner;
                                if r.clicked() {
                                    iron_sheets_app_core::settings_model::move_sidebar_view(
                                        &mut cfg.sidebar_views,
                                        v,
                                        delta,
                                    );
                                    changed = true;
                                }
                            }
                        });
                    }
                });
            }
            Kind::Lines(f, pk) => {
                let at = Places {
                    base: &state.dirs.config,
                    roots: &state.workspace.roots,
                    index: &state.indexer,
                };
                ui.vertical(|ui| {
                    let (mut remove, mut hint) = (None, None);
                    for e in f(cfg).iter() {
                        ui.horizontal(|ui| {
                            if ui_state.editing.as_ref().is_some_and(|x| x.is(it.label, e)) {
                                let lost = edit_text(ui, &mut ui_state.editing, e);
                                let browsed = pk.is_some_and(|k| {
                                    browse_button(
                                        ui,
                                        ui_state,
                                        it.label,
                                        k,
                                        at.roots,
                                        &mut state.status,
                                    )
                                });
                                if lost && !browsed && ui_state.browse.is_none() {
                                    ui_state.finish_edit();
                                }
                                return;
                            }
                            if item_text(ui, e) {
                                ui_state.start_edit(it.label, e);
                            }
                            let tip = fill(tr("Remove {item}"), &[("item", e)]);
                            if crate::icons::button(ui, crate::icons::Icon::Close, &tip).clicked() {
                                remove = Some(e.clone());
                            }
                            if let Some(n) = pk.and_then(|k| path_hint(ui, ui_state, &at, e, k)) {
                                hint = Some(LineEdit {
                                    text: n,
                                    ..LineEdit::new(it.label, e)
                                });
                            }
                        });
                    }
                    let list = f(cfg);
                    for e in ui_state.take_done(it.label).iter().chain(&hint) {
                        changed |= commit_line(list, e);
                    }
                    if let Some(r) = remove {
                        changed |= remove_line(list, &r);
                    }
                    ui.horizontal(|ui| {
                        let text = ui_state.lines_text.entry(it.label).or_default();
                        let r = ui
                            .add(
                                egui::TextEdit::singleline(text)
                                    .hint_text(tr("Add, then press Enter"))
                                    .desired_width(220.0),
                            )
                            .labelled_by(lab.id);
                        if r.lost_focus() {
                            let text = std::mem::take(text);
                            let (enter, esc) = ui.input(|i| {
                                (
                                    i.key_pressed(egui::Key::Enter),
                                    i.key_pressed(egui::Key::Escape),
                                )
                            });
                            if !esc {
                                changed |= add_line(f(cfg), &text);
                            }
                            if enter {
                                r.request_focus();
                            }
                        }
                        if let Some(k) = pk {
                            browse_button(ui, ui_state, it.label, *k, at.roots, &mut state.status);
                        }
                    });
                });
            }
            #[cfg(feature = "spell")]
            Kind::SpellLangs => {
                use iron_sheets_app_core::spell::{LangState, SpellModule};
                let langs = state
                    .modules
                    .get::<SpellModule>(iron_sheets_app_core::modules::SPELL)
                    .map(|m| m.langs().map(<[_]>::to_vec));
                ui.vertical(|ui| match langs {
                    None => {
                        ui.weak(tr("Turn Spell check on to see the dictionaries."));
                    }
                    Some(None) => {
                        ui.weak(tr("Searching the folders..."));
                    }
                    Some(Some(l)) if l.is_empty() => {
                        ui.weak(tr("No dictionary found in these folders."));
                    }
                    Some(Some(l)) => {
                        for lang in l {
                            let mut on = lang.state != LangState::Off;
                            let note = match &lang.state {
                                LangState::Failed(e) => {
                                    fill(tr(" (not usable: {error})"), &[("error", &e.clone())])
                                }
                                LangState::Loaded { ms } if *ms > 0 => {
                                    fill(tr(" ({ms} ms to load)"), &[("ms", &ms.to_string())])
                                }
                                _ => String::new(),
                            };
                            if ui.checkbox(&mut on, format!("{}{note}", lang.id)).changed() {
                                let off = &mut cfg.spell_langs_off;
                                off.retain(|i| *i != lang.id);
                                if !on {
                                    off.push(lang.id.clone());
                                }
                                changed = true;
                            }
                        }
                    }
                });
            }
            #[cfg(feature = "spell-download")]
            Kind::SpellDownload => {
                changed |= spell_download_row(
                    ui,
                    &mut state.modules,
                    &mut state.commands,
                    &mut cfg.spell_langs_off,
                    lab.id,
                );
            }
            #[cfg(feature = "spell")]
            Kind::SpellWords => {
                spell_words_row(
                    ui,
                    &mut state.modules,
                    &mut state.commands,
                    (ui_state, it.label),
                    lab.id,
                );
            }
            #[cfg(feature = "plugins")]
            Kind::Plugins => {
                changed |= plugins_row(
                    ui,
                    cfg,
                    &state.modules,
                    &mut state.commands,
                    &state.dirs,
                    &mut state.status,
                );
            }
        }
    });
    if !it.help.is_empty() {
        ui.label(RichText::new(tr(it.help)).small().weak());
    }
    if let Some(ex) = iron_sheets_app_core::settings_model::example(it.label, &state.config)
        .or_else(|| attachment_example(it.label, state))
    {
        ui.label(RichText::new(ex).small());
    }
    ui.add_space(4.0);
    changed
}

fn item_text(ui: &mut egui::Ui, text: &str) -> bool {
    let r = ui
        .add(egui::Label::new(text).sense(egui::Sense::click()))
        .on_hover_text(tr("Click to edit"));
    let tip = fill(tr("Edit {item}"), &[("item", text)]);
    r.clicked() || crate::icons::button(ui, crate::icons::Icon::Edit, &tip).clicked()
}

fn edit_text(ui: &mut egui::Ui, editing: &mut Option<LineEdit>, old: &str) -> bool {
    let Some(e) = editing.as_mut() else {
        return false;
    };
    let r = ui.add(egui::TextEdit::singleline(&mut e.text).desired_width(260.0));
    r.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::TextInput,
            true,
            fill(tr("Edit {item}"), &[("item", old)]),
        )
    });
    if e.fresh {
        r.request_focus();
        e.fresh = false;
    }
    r.lost_focus()
}

fn browse_button(
    ui: &mut egui::Ui,
    ui_state: &mut SettingsUi,
    label: &'static str,
    kind: PathKind,
    roots: &[std::path::PathBuf],
    status: &mut iron_sheets_app_core::state::Status,
) -> bool {
    let r = ui
        .add_enabled(ui_state.browse.is_none(), egui::Button::new(tr("Browse…")))
        .on_hover_text(tr("Choose with the system file dialog"));
    if !r.clicked() {
        return false;
    }
    let start = matches!(kind, PathKind::WsFile | PathKind::WsFolder)
        .then(|| roots.first().cloned())
        .flatten();
    let folder = matches!(kind, PathKind::Folder | PathKind::WsFolder);
    let tx = ui_state.start_browse(label);
    let title = tr(label).trim().to_string();
    if let Err(e) = crate::dialogs::pick_path(folder, title, start, ui.ctx().clone(), tx) {
        ui_state.browse = None;
        status.error(fill(
            tr("Cannot open the file dialog: {error}"),
            &[("error", &e.to_string())],
        ));
    }
    true
}

struct Places<'a> {
    base: &'a std::path::Path,
    roots: &'a [std::path::PathBuf],
    index: &'a iron_sheets_core::index::Indexer,
}

fn refresh_folders(ui_state: &mut SettingsUi, index: &iron_sheets_core::index::Indexer) {
    let index = index.index();
    let Some(ix) = index.try_read() else { return };
    let g = ix.generation();
    if ui_state.folders.as_ref().is_some_and(|(old, _)| *old == g) {
        return;
    }
    ui_state.folders = Some((g, note_folders(ix.notes().map(|m| m.rel.as_str()))));
    ui_state.path_states.clear();
}

fn path_hint(
    ui: &mut egui::Ui,
    ui_state: &mut SettingsUi,
    at: &Places<'_>,
    entry: &str,
    kind: PathKind,
) -> Option<String> {
    if kind == PathKind::WsFolder {
        refresh_folders(ui_state, at.index);
    }
    let folders = ui_state
        .folders
        .as_ref()
        .map_or(&[][..], |(_, f)| f.as_slice());
    let st = ui_state
        .path_states
        .entry((entry.to_string(), kind))
        .or_insert_with(|| path_state(entry, kind, at.base, at.roots, folders))
        .clone();
    let warn = ui.visuals().warn_fg_color;
    match st {
        PathState::Ok => None,
        PathState::Missing => {
            ui.colored_label(warn, RichText::new(tr("does not exist")).small());
            None
        }
        PathState::Outside(near) => {
            ui.colored_label(warn, RichText::new(tr("not in this workspace")).small());
            let near = near?;
            let text = fill(tr("Did you mean {folder}?"), &[("folder", &near)]);
            ui.link(RichText::new(text).small())
                .clicked()
                .then_some(near)
        }
    }
}

fn attachment_example(label: &str, state: &AppState) -> Option<String> {
    if !label.starts_with("Attachment") {
        return None;
    }
    let note = state.tabs.active_path().filter(|p| {
        iron_sheets_core::FileKind::from_path(p) == iron_sheets_core::FileKind::Markdown
    })?;
    let roots = &state.workspace.roots;
    let (dir, warn) =
        crate::editor::features::paste_image::attachment_dir(&state.config, note, roots);
    let rel = |p: &std::path::Path| {
        roots
            .iter()
            .find_map(|r| p.strip_prefix(r).ok())
            .unwrap_or(p)
            .display()
            .to_string()
    };
    let mut out = fill(
        tr("Pasting into {note} saves {path}"),
        &[
            ("note", &rel(note)),
            ("path", &rel(&dir.join("Pasted image 20261206120000.png"))),
        ],
    );
    if let Some(w) = warn {
        out.push_str(" (");
        out.push_str(w);
        out.push(')');
    }
    Some(out)
}

#[cfg(feature = "plugins")]
#[derive(Clone)]
enum PickedPlugin {
    File(std::path::PathBuf),
    Unavailable,
    Cancelled,
}

#[cfg(feature = "plugins")]
#[derive(Clone, Default)]
struct PluginInstallUi {
    rx: Option<crossbeam_channel::Receiver<PickedPlugin>>,
    feedback: Option<Result<String, String>>,
}

#[cfg(feature = "spell")]
fn spell_module(
    modules: &mut iron_sheets_app_core::modules::Registry,
) -> Option<&mut iron_sheets_app_core::spell::SpellModule> {
    modules.get_mut(iron_sheets_app_core::modules::SPELL)
}

#[cfg(feature = "spell")]
fn path_actions(
    ui: &mut egui::Ui,
    commands: &mut Vec<crate::command::Command>,
    path: &std::path::Path,
    open: bool,
) {
    use crate::command::Command;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(path.display().to_string())
                .small()
                .monospace(),
        );
        if open && ui.button(tr("Open file")).clicked() {
            commands.push(Command::OpenExternal(path.to_path_buf()));
        }
        if ui.button(tr("Reveal in file manager")).clicked() {
            commands.push(Command::RevealInFileManager(path.to_path_buf()));
        }
    });
}

#[cfg(feature = "spell-download")]
fn spell_download_row(
    ui: &mut egui::Ui,
    modules: &mut iron_sheets_app_core::modules::Registry,
    commands: &mut Vec<crate::command::Command>,
    off: &mut Vec<String>,
    label: egui::Id,
) -> bool {
    use iron_sheets_app_core::spell::{Fetching, download};
    let mut changed = false;
    ui.vertical(|ui| {
        let Some(sp) = spell_module(modules) else {
            ui.weak(tr("Turn Spell check on to download dictionaries."));
            return;
        };
        let Some(dir) = sp.dict_dir() else { return };
        let own =
            |l: &&iron_sheets_app_core::spell::LangInfo| l.dic.parent() == Some(dir.as_path());
        path_actions(ui, commands, &dir, false);
        let langs = sp.langs().unwrap_or_default().to_vec();
        let busy: Vec<String> = sp.fetches().iter().map(|(id, _)| id.clone()).collect();
        let mut install = None;
        let mut remove = None;
        egui::ComboBox::from_id_salt("spell_download")
            .selected_text(tr("Choose a language…"))
            .height(320.0)
            .show_ui(ui, |ui| {
                for e in download::CATALOG {
                    let have = langs.iter().filter(own).any(|l| l.id == e.id)
                        || busy.iter().any(|b| b == e.id);
                    let r = ui.add_enabled(
                        !have,
                        egui::Button::selectable(false, format!("{} ({})", e.name, e.id)),
                    );
                    if r.clicked() {
                        install = Some(e.id.to_string());
                    }
                }
            })
            .response
            .labelled_by(label);
        for (id, f) in sp.fetches() {
            ui.horizontal_wrapped(|ui| match f {
                Fetching::Running => {
                    ui.spinner();
                    ui.label(fill(tr("Downloading {id}…"), &[("id", id)]));
                }
                Fetching::Removing => {
                    ui.spinner();
                    ui.label(fill(tr("Removing {id}…"), &[("id", id)]));
                }
                Fetching::Failed(e) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        fill(
                            tr("Download of {id} failed: {error}"),
                            &[("id", id), ("error", e)],
                        ),
                    );
                    if ui.button(tr("Retry")).clicked() {
                        install = Some(id.clone());
                    }
                }
            });
        }
        for l in langs.iter().filter(own) {
            ui.horizontal(|ui| {
                ui.label(fill(tr("{id} (downloaded)"), &[("id", &l.id)]));
                let idle = !busy.contains(&l.id);
                if ui
                    .add_enabled(idle, egui::Button::new(tr("Remove")))
                    .clicked()
                {
                    remove = Some(l.id.clone());
                }
            });
        }
        if let Some(id) = install {
            changed = off.contains(&id);
            off.retain(|i| *i != id);
            sp.install(&id);
        }
        if let Some(id) = remove {
            sp.uninstall(&id);
        }
    });
    changed
}

#[cfg(feature = "spell")]
fn spell_words_row(
    ui: &mut egui::Ui,
    modules: &mut iron_sheets_app_core::modules::Registry,
    commands: &mut Vec<crate::command::Command>,
    (ui_state, item): (&mut SettingsUi, &'static str),
    label: egui::Id,
) {
    ui.vertical(|ui| {
        let Some(sp) = spell_module(modules) else {
            ui.weak(tr("Turn Spell check on to edit the word list."));
            return;
        };
        if let Some(p) = sp.words_path() {
            let exists = sp.words().is_some_and(|w| !w.is_empty());
            path_actions(ui, commands, p, exists);
        }
        let mut remove: Option<String> = None;
        match sp.words() {
            None => {
                ui.weak(tr("Reading the word list..."));
            }
            Some([]) => {
                ui.weak(tr("No words added yet."));
            }
            Some(words) => {
                let row_h = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical()
                    .id_salt("spell_words")
                    .max_height(row_h * 8.0)
                    .show_rows(ui, row_h, words.len(), |ui, rows| {
                        for w in &words[rows] {
                            ui.horizontal(|ui| {
                                if ui_state.editing.as_ref().is_some_and(|x| x.is(item, w)) {
                                    if edit_text(ui, &mut ui_state.editing, w) {
                                        ui_state.finish_edit();
                                    }
                                    return;
                                }
                                if item_text(ui, w) {
                                    ui_state.start_edit(item, w);
                                }
                                let tip = fill(tr("Remove {item}"), &[("item", w)]);
                                if crate::icons::button(ui, crate::icons::Icon::Close, &tip)
                                    .clicked()
                                {
                                    remove = Some(w.clone());
                                }
                            });
                        }
                    });
            }
        }
        for e in ui_state.take_done(item) {
            if e.orig != e.text.trim() {
                sp.remove_word(&e.orig);
                for w in e.text.split_whitespace() {
                    sp.add_word(w);
                }
            }
        }
        if let Some(w) = remove {
            sp.remove_word(&w);
        }
        let text = ui_state.lines_text.entry(item).or_default();
        let r = ui
            .add(
                egui::TextEdit::singleline(text)
                    .hint_text(tr("Add, then press Enter"))
                    .desired_width(220.0),
            )
            .labelled_by(label);
        if r.lost_focus() {
            let (enter, esc) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if !esc {
                for w in std::mem::take(text).split_whitespace() {
                    sp.add_word(w);
                }
            }
            text.clear();
            if enter {
                r.request_focus();
            }
        }
        ui.weak(tr(
            "With forms: the word, a slash and the endings, e.g. zeilenbasiert/e,es,en,er,em",
        ));
    });
}

#[cfg(feature = "plugins")]
fn plugins_row(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    modules: &iron_sheets_app_core::modules::Registry,
    commands: &mut Vec<crate::command::Command>,
    dirs: &iron_sheets_core::paths::AppDirs,
    status: &mut iron_sheets_app_core::state::Status,
) -> bool {
    use iron_sheets_app_core::plugins::{PluginHost, PluginState};
    use iron_sheets_core::config::PluginGrant;
    let run = |id: String| crate::command::Command::Plugin {
        id: id.into(),
        arg: String::new(),
    };
    let mut changed = false;
    let install_id = egui::Id::NULL.with("plugins_install_ui");
    let mut install: PluginInstallUi = ui
        .ctx()
        .data(|d| d.get_temp(install_id))
        .unwrap_or_default();
    let host = modules.get::<PluginHost>(iron_sheets_app_core::modules::PLUGINS);
    if let Some(rx) = &install.rx {
        match rx.try_recv() {
            Ok(PickedPlugin::File(path)) => {
                install.rx = None;
                match iron_sheets_core::plugins::install_plugin(&path, dirs) {
                    Ok(m) => {
                        let msg = fill(tr("Installed plugin {name}"), &[("name", &m.name)]);
                        status.info(msg.clone());
                        install.feedback = Some(Ok(msg));
                        if host.is_some() {
                            commands.push(run("@reload".into()));
                        }
                    }
                    Err(e) => {
                        let msg = fill(tr("Cannot install plugin: {error}"), &[("error", &e)]);
                        status.error(msg.clone());
                        install.feedback = Some(Err(msg));
                    }
                }
            }
            Ok(PickedPlugin::Unavailable) => {
                install.rx = None;
                let msg = tr(
                    "No native file dialog available; drop plugin.toml or .wasm onto the window",
                )
                .to_string();
                status.info(msg.clone());
                install.feedback = Some(Err(msg));
            }
            Ok(PickedPlugin::Cancelled) | Err(crossbeam_channel::TryRecvError::Disconnected) => {
                install.rx = None;
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {}
        }
    }

    let dir = iron_sheets_core::plugins::plugins_dir(dirs);
    ui.vertical(|ui| {
        if let Some(host) = host {
            match host.plugins() {
                None => {
                    ui.weak(tr("Reading the plugins folder..."));
                }
                Some([]) => {
                    ui.weak(fill(
                        tr("No plugins in {path}"),
                        &[("path", &dir.display().to_string())],
                    ));
                }
                Some(list) => {
                    for p in list {
                        let id = p.id();
                        let plugin_state = host.state(p);
                        ui.separator();
                        ui.horizontal(|ui| {
                            let version = p.manifest.as_ref().map_or("", |m| m.version.as_str());
                            ui.strong(format!("{} {version}", p.name()));
                            let what = match &plugin_state {
                                PluginState::New => tr("not approved").to_string(),
                                PluginState::Enabled => tr("enabled").to_string(),
                                PluginState::Disabled => tr("disabled").to_string(),
                                PluginState::Failed(e) => {
                                    fill(tr("failed: {reason}"), &[("reason", e)])
                                }
                                PluginState::Slow(ms) => {
                                    fill(tr("slow: {ms} ms per call"), &[("ms", &ms.to_string())])
                                }
                            };
                            ui.label(what);
                        });
                        ui.horizontal_wrapped(|ui| {
                            if let Ok(m) = &p.manifest {
                                let want = m.permissions;
                                let g = cfg.plugins.get(&id).copied();
                                if plugin_state == PluginState::New {
                                    let asks = [
                                        (want.read, tr("read")),
                                        (want.write, tr("write")),
                                        (want.visual, tr("visual")),
                                    ]
                                    .into_iter()
                                    .filter_map(|(on, s)| on.then_some(s))
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                    if !asks.is_empty() {
                                        ui.label(fill(
                                            tr("wants: {permissions}"),
                                            &[("permissions", &asks)],
                                        ));
                                    }
                                    if ui.button(tr("Enable")).clicked() {
                                        let grant = PluginGrant {
                                            enabled: true,
                                            read: want.read,
                                            write: want.write,
                                            visual: want.visual,
                                        };
                                        cfg.plugins.insert(id.clone(), grant);
                                        changed = true;
                                    }
                                    if ui.button(tr("Ignore")).clicked() {
                                        let old = g.unwrap_or_default();
                                        cfg.plugins.insert(
                                            id.clone(),
                                            PluginGrant {
                                                enabled: false,
                                                ..old
                                            },
                                        );
                                        changed = true;
                                    }
                                } else if let Some(g) = g {
                                    let mut n = g;
                                    ui.checkbox(&mut n.enabled, tr("Enabled"));
                                    if want.read || n.read {
                                        ui.checkbox(&mut n.read, tr("read notes"));
                                    }
                                    if want.write || n.write {
                                        ui.checkbox(&mut n.write, tr("write notes"));
                                    }
                                    if want.visual || n.visual {
                                        ui.checkbox(&mut n.visual, tr("visual effects"));
                                    }
                                    if n != g {
                                        cfg.plugins.insert(id.clone(), n);
                                        changed = true;
                                    }
                                }
                            }
                            if p.failed.is_some() && ui.button(tr("Retry")).clicked() {
                                commands.push(run(format!("{id}/@retry")));
                            }
                            if ui.button(tr("Open folder")).clicked() {
                                commands.push(crate::command::Command::OpenExternal(p.dir.clone()));
                            }
                        });
                        for line in &p.log {
                            ui.label(RichText::new(line).small().monospace().weak());
                        }
                        if !p.settings.is_empty() {
                            ui.indent(egui::Id::NULL.with(("plugin_settings", &id)), |ui| {
                                let mut last_group = String::new();
                                for (idx, item) in p.settings.iter().enumerate() {
                                    if !item.group.is_empty() && item.group != last_group {
                                        if idx > 0 {
                                            ui.add_space(4.0);
                                        }
                                        ui.weak(&item.group);
                                        last_group.clone_from(&item.group);
                                    }
                                    if let Some(mut on) = item.checked {
                                        if ui.checkbox(&mut on, &item.label).changed() {
                                            commands.push(run(format!("{id}/{}", item.cmd)));
                                        }
                                    } else if let Some(val) = &item.value {
                                        ui.horizontal(|ui| {
                                            ui.label(&item.label);
                                            if ui.button(val).clicked() {
                                                commands.push(run(format!("{id}/{}", item.cmd)));
                                            }
                                        });
                                    } else if let Some(btn) = &item.button {
                                        ui.horizontal(|ui| {
                                            ui.label(&item.label);
                                            if ui.button(btn).clicked() {
                                                commands.push(run(format!("{id}/{}", item.cmd)));
                                            }
                                        });
                                    }
                                }
                            });
                        }
                    }
                    ui.separator();
                }
            }
        } else {
            ui.weak(tr("Turn Plugins on to load them."));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    install.rx.is_none(),
                    egui::Button::new(tr("Install plugin…")),
                )
                .clicked()
            {
                let (tx, rx) = crossbeam_channel::bounded(1);
                let ctx = ui.ctx().clone();
                let title = tr("Install plugin").to_string();
                let filter_all = tr("Plugin (plugin.toml, *.wasm)").to_string();
                let spawned = std::thread::Builder::new()
                    .name("iron-sheets-plugin-pick".into())
                    .spawn(move || {
                        let started = std::time::Instant::now();
                        let picked = rfd::FileDialog::new()
                            .set_title(title)
                            .add_filter(filter_all, &["toml", "wasm"])
                            .add_filter("plugin.toml", &["toml"])
                            .add_filter("WebAssembly", &["wasm"])
                            .pick_file();
                        let msg = match picked {
                            Some(p) => PickedPlugin::File(p),
                            None if started.elapsed().as_millis() < 150 => {
                                PickedPlugin::Unavailable
                            }
                            None => PickedPlugin::Cancelled,
                        };
                        let _ = tx.send(msg);
                        ctx.request_repaint();
                    });
                match spawned {
                    Ok(_) => install.rx = Some(rx),
                    Err(e) => {
                        let msg = fill(
                            tr("Cannot install plugin: {error}"),
                            &[("error", &e.to_string())],
                        );
                        status.error(msg.clone());
                        install.feedback = Some(Err(msg));
                    }
                }
            }
            if host.is_some() && ui.button(tr("Reload")).clicked() {
                commands.push(run("@reload".into()));
            }
            if ui.button(tr("Open plugins folder")).clicked() {
                commands.push(run("@folder".into()));
            }
        });
        if let Some(fb) = &install.feedback {
            match fb {
                Ok(msg) => {
                    ui.label(RichText::new(msg).small());
                }
                Err(msg) => {
                    ui.colored_label(ui.visuals().error_fg_color, RichText::new(msg).small());
                }
            }
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(install_id, install));
    changed
}

const COL_CMD: f32 = 220.0;
const COL_KEYS: f32 = 250.0;
const COL_REC: f32 = 170.0;

fn cell(ui: &mut egui::Ui, w: f32, h: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(w, h),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(egui::vec2(w, h));
            add(ui);
        },
    );
}

fn keyboard_section(ui: &mut egui::Ui, state: &mut AppState, ui_state: &mut SettingsUi) {
    let mut search = kb_search(ui.ctx());
    ui.horizontal(|ui| {
        let l = ui.label(tr("Filter commands"));
        ui.add(egui::TextEdit::singleline(&mut ui_state.kb_filter).desired_width(220.0))
            .labelled_by(l.id);
        let pending = search
            .waiting
            .then(|| crate::keys_egui::capture_pending(ui.ctx()))
            .flatten()
            .map(|sc| format!("{}…", format_shortcut(&sc)));
        let text = match &pending {
            Some(p) => p.as_str(),
            None if search.waiting => tr("Press a shortcut (Esc cancels)"),
            None => tr("Find by shortcut"),
        };
        if ui
            .selectable_label(search.waiting, text)
            .on_hover_text(tr(
                "Press a key combination to list the commands bound to it",
            ))
            .clicked()
        {
            crate::keys_egui::reset_capture(ui.ctx());
            search = KbSearch {
                waiting: !search.waiting,
                found: None,
            };
        }
        if ui.button(tr("Reset all shortcuts")).clicked() {
            reset_all_bindings(state);
            ui_state.note = tr("All shortcuts reset to their defaults").into();
        }
    });
    if let Some(sc) = search.found {
        ui.horizontal(|ui| {
            ui.label(fill(
                tr("Commands bound to {shortcut}"),
                &[("shortcut", &format_shortcut(&sc))],
            ));
            if ui.small_button(tr("Clear")).clicked() {
                search.found = None;
            }
        });
    }
    set_kb_search(ui.ctx(), search);
    if !state.keymap.conflicts.is_empty() {
        let km = &state.keymap;
        for (sc, ids) in &km.conflicts {
            let names: Vec<&str> = ids.iter().map(|&i| tr(km.entries[i].title)).collect();
            ui.colored_label(
                Color32::from_rgb(220, 140, 30),
                fill(
                    tr("Conflict: {shortcut} is used by {commands}"),
                    &[("shortcut", &sc.clone()), ("commands", &names.join(", "))],
                ),
            );
        }
    }
    if !ui_state.note.is_empty() {
        ui.label(RichText::new(&ui_state.note).small());
    }
    for (k, what) in FIXED_KEYS {
        ui.label(
            RichText::new(fill(
                tr("Fixed: {key} - {action}"),
                &[("key", k), ("action", tr(what))],
            ))
            .small()
            .weak(),
        );
    }
    ui.separator();
    let rows = match search.found {
        Some(sc) => state.keymap.others_with(&sc, usize::MAX),
        None => keyboard_rows(&state.keymap, &ui_state.kb_filter),
    };
    let row_h = ui.spacing().interact_size.y + 6.0;
    ui.horizontal(|ui| {
        for (w, t) in [
            (COL_CMD, tr("Command")),
            (COL_KEYS, tr("Shortcut")),
            (COL_REC, ""),
        ] {
            cell(ui, w, ui.spacing().interact_size.y, |ui| {
                ui.label(RichText::new(t).strong());
            });
        }
    });
    if rows.is_empty() {
        ui.label(tr("No matching command"));
    }
    let mut remove: Option<(usize, usize)> = None;
    let mut reset: Option<usize> = None;
    let mut record: Option<usize> = None;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(
        ui,
        row_h,
        rows.len(),
        |ui, range| {
            for &i in &rows[range] {
                let e = &state.keymap.entries[i];
                ui.horizontal(|ui| {
                    ui.set_min_height(row_h);
                    cell(ui, COL_CMD, row_h, |ui| {
                        ui.add(egui::Label::new(tr(e.title)).truncate());
                    });
                    let conflict = state.keymap.in_conflict(i);
                    cell(ui, COL_KEYS, row_h, |ui| {
                        for (bi, b) in state.keymap.bindings[i].iter().enumerate() {
                            let t = format_shortcut(b);
                            let txt = if conflict {
                                RichText::new(&t).color(Color32::from_rgb(220, 140, 30))
                            } else {
                                RichText::new(&t)
                            };
                            ui.label(txt);
                            if crate::icons::button(
                                ui,
                                crate::icons::Icon::Close,
                                &fill(
                                    tr("Remove {shortcut} from {command}"),
                                    &[("shortcut", &t), ("command", tr(e.title))],
                                ),
                            )
                            .clicked()
                            {
                                remove = Some((i, bi));
                            }
                        }
                        if state.keymap.bindings[i].is_empty() {
                            ui.label(RichText::new(tr("unbound")).weak());
                        }
                    });
                    cell(ui, COL_REC, row_h, |ui| {
                        let recording = ui_state.recording == Some(i);
                        let pending = recording
                            .then(|| crate::keys_egui::capture_pending(ui.ctx()))
                            .flatten()
                            .map(|sc| format!("{}…", format_shortcut(&sc)));
                        let rb = ui.selectable_label(
                            recording,
                            match &pending {
                                Some(p) => p.as_str(),
                                None if recording => tr("Press keys (Esc cancels)"),
                                None => tr("Record"),
                            },
                        );
                        if rb
                            .on_hover_text(fill(
                                tr("Record a shortcut for {command}"),
                                &[("command", tr(e.title))],
                            ))
                            .clicked()
                        {
                            record = Some(i);
                        }
                        if !state.keymap.is_default(i)
                            && ui
                                .small_button(tr("Reset"))
                                .on_hover_text(fill(
                                    tr("Reset {command} to its default"),
                                    &[("command", tr(e.title))],
                                ))
                                .clicked()
                        {
                            reset = Some(i);
                        }
                    });
                });
            }
        },
    );
    if let Some(i) = record {
        crate::keys_egui::reset_capture(ui.ctx());
        toggle_recording(ui_state, i);
    }
    if let Some((i, bi)) = remove {
        remove_binding(state, i, bi);
    }
    if let Some(i) = reset {
        reset_binding(state, i);
    }
}

#[cfg(test)]
mod lenient_tests {
    #[test]
    fn numbers_are_read_as_people_type_them() {
        let n = super::lenient_number;
        assert_eq!(
            [
                n("1,5"),
                n(" 1.25 "),
                n("100 ms"),
                n("1.5x"),
                n("14pt"),
                n("−2"),
                n("1 000")
            ],
            [
                Some(1.5),
                Some(1.25),
                Some(100.0),
                Some(1.5),
                Some(14.0),
                Some(-2.0),
                Some(1000.0)
            ]
        );
        assert_eq!([n("abc"), n(""), n("ms")], [None, None, None]);
    }
}
