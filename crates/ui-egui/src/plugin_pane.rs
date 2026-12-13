use crate::command::Command;
use crate::state::AppState;
use egui::{Color32, FontId, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, WidgetInfo, vec2};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::modules::PLUGINS;
use iron_sheets_app_core::plugins::abi::Mark;
use iron_sheets_app_core::plugins::{PaneState, PanelModel, PluginHost};

pub fn title(state: &AppState, key: &str) -> Option<String> {
    let (plugin, pane) = key.split_once('/')?;
    state
        .modules
        .get::<PluginHost>(PLUGINS)?
        .pane_title(plugin, pane)
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, i: usize) {
    let Some(key) = state.tabs.tabs.get(i).and_then(|t| t.pane.clone()) else {
        return;
    };
    let (plugin, pane) = key.split_once('/').unwrap_or((&key, ""));
    let mut out = Vec::new();
    let review = || Command::Plugin {
        id: "@review".into(),
        arg: String::new(),
    };
    let Some(host) = state.modules.get_mut::<PluginHost>(PLUGINS) else {
        note(
            ui,
            tr("Plugins are turned off (Settings > Plugins)"),
            None,
            &mut out,
        );
        state.commands.extend(out);
        return;
    };
    host.ensure_pane(plugin, pane);
    let host = &*host;
    let ready = match host.pane(plugin, pane) {
        PaneState::Off => {
            note(
                ui,
                tr("Plugins stopped"),
                Some((
                    tr("Reload"),
                    Command::Plugin {
                        id: "@reload".into(),
                        arg: String::new(),
                    },
                )),
                &mut out,
            );
            None
        }
        PaneState::Loading => {
            note(ui, tr("Reading the plugins folder..."), None, &mut out);
            None
        }
        PaneState::Missing => {
            note(
                ui,
                &fill(tr("No plugin provides the pane {pane}"), &[("pane", &key)]),
                Some((tr("Settings > Plugins"), review())),
                &mut out,
            );
            None
        }
        PaneState::NotRunning => {
            note(
                ui,
                &fill(tr("Plugin {name} is not enabled"), &[("name", plugin)]),
                Some((tr("Settings > Plugins"), review())),
                &mut out,
            );
            None
        }
        PaneState::Failed(reason) => {
            note(
                ui,
                reason,
                Some((
                    tr("Retry"),
                    Command::Plugin {
                        id: format!("{plugin}/@retry").into(),
                        arg: String::new(),
                    },
                )),
                &mut out,
            );
            None
        }
        PaneState::Waiting => {
            note(ui, tr("Loading..."), None, &mut out);
            None
        }
        PaneState::Ready(m) => {
            if let Some(galaxy) = m.galaxy.clone() {
                Some(galaxy)
            } else {
                panel(ui, host, (plugin, pane), m, &mut out);
                None
            }
        }
    };
    state.commands.extend(out);
    if let Some(galaxy) = ready {
        crate::plugin_visual::galaxy::show(ui, state, &galaxy);
    }
}

fn note(ui: &mut egui::Ui, text: &str, action: Option<(&str, Command)>, out: &mut Vec<Command>) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.18).min(120.0));
        ui.weak(text);
        if let Some((label, cmd)) = action {
            if ui.button(label).clicked() {
                out.push(cmd);
            }
        }
    });
}

fn panel(
    ui: &mut egui::Ui,
    host: &PluginHost,
    (plugin, pane): (&str, &str),
    m: &PanelModel,
    out: &mut Vec<Command>,
) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.strong(&m.title);
    });
    ui.add_space(4.0);
    let rows_h = if m.rows.is_empty() {
        0.0
    } else {
        ui.spacing().interact_size.y + 12.0
    };
    if m.cols > 0 && !m.cells.is_empty() {
        let nrows = m.cells.len().div_ceil(m.cols);
        let avail = ui.available_size() - vec2(12.0, rows_h);
        let cell = (avail.x / m.cols as f32)
            .min(avail.y / nrows as f32)
            .floor()
            .max(8.0);
        let size = vec2(cell * m.cols as f32, cell * nrows as f32);
        let w = ui.available_width();
        let (outer, _) = ui.allocate_exact_size(vec2(w, size.y), Sense::hover());
        let rect = Rect::from_min_size(outer.center_top() - vec2(size.x / 2.0, 0.0), size);
        let id = egui::Id::NULL.with(("plugin_grid", plugin, pane));
        let resp = ui.interact(rect, id, Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(egui::Role::Grid, true, &m.title));
        let at = |p: egui::Pos2| {
            let c = ((p.x - rect.min.x) / cell).floor() as usize;
            let r = ((p.y - rect.min.y) / cell).floor() as usize;
            (c < m.cols)
                .then_some(r * m.cols + c)
                .filter(|&i| i < m.cells.len())
        };
        let mut focus: usize = ui
            .data(|d| d.get_temp(id))
            .unwrap_or(0)
            .min(m.cells.len() - 1);
        if resp.has_focus() {
            ui.memory_mut(|mem| {
                mem.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            let (dx, dy, enter) = ui.input_mut(|i| {
                let k =
                    |i: &mut egui::InputState, key| i.consume_key(Modifiers::NONE, key) as isize;
                (
                    k(i, Key::ArrowRight) - k(i, Key::ArrowLeft),
                    k(i, Key::ArrowDown) - k(i, Key::ArrowUp),
                    i.consume_key(Modifiers::NONE, Key::Enter),
                )
            });
            let c = (focus % m.cols) as isize + dx;
            let r = (focus / m.cols) as isize + dy;
            if (0..m.cols as isize).contains(&c) && (0..nrows as isize).contains(&r) {
                focus = ((r as usize) * m.cols + c as usize).min(m.cells.len() - 1);
            }
            if enter {
                out.extend(host.pane_cell_command(plugin, pane, focus));
            }
        }
        if resp.clicked() {
            if let Some(i) = resp.interact_pointer_pos().and_then(at) {
                focus = i;
                out.extend(host.pane_cell_command(plugin, pane, i));
            }
        }
        ui.data_mut(|d| d.insert_temp(id, focus));
        let hovered = resp.hover_pos().and_then(at);
        paint(
            ui,
            m,
            rect,
            cell,
            hovered,
            resp.has_focus().then_some(focus),
        );
    }
    if !m.rows.is_empty() {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(6.0);
            for (r, row) in m.rows.iter().enumerate() {
                let cmd = host.pane_row_command(plugin, pane, r);
                if ui
                    .add_enabled(cmd.is_some(), egui::Button::new(&row.text))
                    .clicked()
                {
                    out.extend(cmd);
                }
            }
        });
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn paint(
    ui: &egui::Ui,
    m: &PanelModel,
    rect: Rect,
    cell: f32,
    hovered: Option<usize>,
    focus: Option<usize>,
) {
    let painter = ui.painter_at(rect);
    let v = ui.visuals();
    let font = FontId::proportional((cell * 0.72).max(6.0));
    let shade = Color32::from_black_alpha(60);
    for (i, c) in m.cells.iter().enumerate() {
        let min = rect.min + vec2((i % m.cols) as f32 * cell, (i / m.cols) as f32 * cell);
        let r = Rect::from_min_size(min, vec2(cell, cell));
        if let Some(bg) = c.bg {
            painter.rect_filled(r, 0.0, rgb(bg));
        }
        if hovered == Some(i) {
            painter.rect_filled(r, 0.0, v.widgets.hovered.weak_bg_fill.gamma_multiply(0.5));
        }
        match c.mark {
            Some(Mark::Dot) => {
                painter.circle_filled(r.center(), cell * 0.15, shade);
            }
            Some(Mark::Ring) => {
                painter.circle_stroke(r.center(), cell * 0.44, Stroke::new(cell * 0.07, shade));
            }
            Some(Mark::Frame) => {
                painter.rect_stroke(
                    r.shrink(cell * 0.04),
                    0.0,
                    Stroke::new(cell * 0.07, shade),
                    StrokeKind::Inside,
                );
            }
            None => {}
        }
        if !c.text.is_empty() {
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                &c.text,
                font.clone(),
                c.fg.map_or(v.text_color(), rgb),
            );
        }
        if focus == Some(i) {
            painter.rect_stroke(r.shrink(1.0), 0.0, v.selection.stroke, StrokeKind::Inside);
        }
    }
}
