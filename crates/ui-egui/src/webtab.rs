use crate::state::AppState;
#[cfg(not(windows))]
use {
    crate::command::Command,
    crate::icons::Icon,
    egui::{Id, RichText},
    iron_sheets_app_core::webview::protocol::is_web_url,
    iron_sheets_app_core::webview::{Phase, WebOp},
    iron_sheets_app_core::{i18n::tr, tr_noop},
};

#[cfg(not(windows))]
const HELP: &str = tr_noop!(
    "The browser is iron-sheets itself started with --webview-helper (IRON_SHEETS_WEBVIEW names another helper program). It needs WebKitGTK 4.1 on Linux and the WebView2 runtime on Windows."
);

pub fn show(ui: &mut egui::Ui, state: &mut AppState, i: usize) {
    #[cfg(windows)]
    crate::webtab_win::show(ui, state, i);
    #[cfg(not(windows))]
    show_helper(ui, state, i);
}

#[cfg(not(windows))]
fn show_helper(ui: &mut egui::Ui, state: &mut AppState, i: usize) {
    let t = &state.tabs.tabs[i];
    let (tab, url, title) = t
        .web
        .as_ref()
        .map_or((t.id, String::new(), String::new()), |w| {
            (t.id, w.url.clone(), w.title.clone())
        });
    let page = state.web.page(tab);
    let mut out: Vec<Command> = Vec::new();
    let web = |op| Command::Web { tab, op };
    let start = page.is_none() && is_web_url(&url);
    if start {
        out.push(web(WebOp::Open(url.clone())));
    }
    let phase = page.map_or(start.then_some(Phase::Starting), |p| Some(p.phase.clone()));
    let loading = page.is_some_and(|p| p.loading);
    if let Some(p) = page.filter(|p| p.phase == Phase::Starting) {
        ui.ctx()
            .request_repaint_after(state.web.start_timeout.saturating_sub(p.started.elapsed()));
    }
    let ready = phase == Some(Phase::Ready);
    let windowed = page
        .and_then(|p| p.windowed.clone())
        .or_else(|| (!cfg!(target_os = "linux")).then(String::new));

    ui.horizontal(|ui| {
        for (icon, name, op) in [
            (Icon::Left, tr("Back"), WebOp::Back),
            (Icon::Right, tr("Forward"), WebOp::Forward),
            (Icon::Reset, tr("Reload"), WebOp::Reload),
        ] {
            if ui
                .add_enabled_ui(ready, |ui| {
                    crate::icons::flat_button(ui, icon, name).on_hover_text(name)
                })
                .inner
                .clicked()
            {
                out.push(web(op));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let has_url = !url.is_empty();
            if ui
                .add_enabled_ui(has_url, |ui| {
                    crate::icons::flat_button(ui, Icon::External, tr("Open in system browser"))
                        .on_hover_text(tr("Open in system browser"))
                })
                .inner
                .clicked()
            {
                out.push(web(WebOp::External));
            }
            if windowed.is_some()
                && ui
                    .add_enabled_ui(ready, |ui| {
                        crate::icons::flat_button(ui, Icon::Window, tr("Show window"))
                            .on_hover_text(tr("Show the browser window"))
                    })
                    .inner
                    .clicked()
            {
                out.push(web(WebOp::Focus));
            }
            let edit = Id::NULL.with(("web_address", state.runtime_gen, tab));
            let buf = edit.with("text");
            let mut text = if ui.memory(|m| m.has_focus(edit)) {
                ui.data(|d| d.get_temp::<String>(buf))
                    .unwrap_or_else(|| url.clone())
            } else {
                url.clone()
            };
            let r = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .id(edit)
                    .hint_text(tr("Web address"))
                    .desired_width(ui.available_width()),
            );
            if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(buf, text.clone()));
            } else {
                ui.data_mut(|d| d.remove::<String>(buf));
            }
            if r.lost_focus()
                && ui.input(|inp| inp.key_pressed(egui::Key::Enter))
                && !text.trim().is_empty()
            {
                out.push(web(WebOp::Open(text)));
            }
            let first = edit.with("focused");
            if !has_url && !ui.data(|d| d.get_temp::<bool>(first).unwrap_or(false)) {
                r.request_focus();
                ui.data_mut(|d| d.insert_temp(first, true));
            }
        });
    });
    ui.separator();

    #[cfg(target_os = "linux")]
    if ready && windowed.is_none() {
        page_view(
            ui,
            state,
            tab,
            if title.is_empty() { &url } else { &title },
            &url,
            loading,
        );
        state.commands.extend(out);
        return;
    }
    ui.vertical_centered(|ui| {
        ui.set_max_width(460.0);
        ui.add_space((ui.available_height() * 0.18).min(120.0));
        let button =
            |ui: &mut egui::Ui, label: &str| ui.add_sized([260.0, 28.0], egui::Button::new(label));
        match &phase {
            None => {
                ui.label(RichText::new(tr("Browser tab")).heading());
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr(
                        "Type a web address and press Enter. The page opens in a separate window.",
                    ))
                    .weak(),
                );
                if !state.config.web_recent.is_empty() {
                    ui.add_space(14.0);
                    ui.label(RichText::new(tr("Recent")).weak());
                    for u in &state.config.web_recent {
                        if ui.link(u).clicked() {
                            out.push(web(WebOp::Open(u.clone())));
                        }
                    }
                }
            }
            Some(Phase::Starting) => {
                ui.label(RichText::new(tr("Starting browser...")).heading());
                ui.add_space(4.0);
                ui.label(RichText::new(&url).weak());
            }
            Some(Phase::Ready) => {
                ui.label(RichText::new(if title.is_empty() { &url } else { &title }).heading());
                ui.add_space(4.0);
                ui.label(RichText::new(&url).weak());
                ui.label(if loading {
                    tr("Loading...")
                } else {
                    tr("Loaded")
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr("The page is shown in a separate browser window.")).weak(),
                );
                if let Some(why) = windowed.as_ref().filter(|w| !w.is_empty()) {
                    ui.label(RichText::new(why).weak());
                }
                ui.add_space(10.0);
                if button(ui, tr("Show window")).clicked() {
                    out.push(web(WebOp::Focus));
                }
                if button(ui, tr("Open in system browser")).clicked() {
                    out.push(web(WebOp::External));
                }
            }
            Some(Phase::Missing(why) | Phase::Stopped(why)) => {
                let missing = matches!(phase, Some(Phase::Missing(_)));
                ui.label(
                    RichText::new(if missing {
                        tr("Browser helper missing")
                    } else {
                        why.as_str()
                    })
                    .heading(),
                );
                ui.add_space(4.0);
                if missing {
                    ui.label(RichText::new(why).weak());
                    ui.label(RichText::new(tr(HELP)).weak());
                }
                ui.add_space(10.0);
                let retry = button(
                    ui,
                    if missing {
                        tr("Retry")
                    } else {
                        tr("Reopen window")
                    },
                );
                if ui.memory(|m| m.focused().is_none()) {
                    retry.request_focus();
                }
                if retry.clicked() {
                    out.push(web(WebOp::Open(url.clone())));
                }
                if button(ui, tr("Open in system browser")).clicked() {
                    out.push(web(WebOp::External));
                }
                if button(ui, tr("Close tab")).clicked() {
                    out.push(Command::CloseTab(i));
                }
            }
        }
    });
    state.commands.extend(out);
}

#[cfg(target_os = "linux")]
fn page_view(
    ui: &mut egui::Ui,
    state: &mut AppState,
    tab: u64,
    title: &str,
    url: &str,
    loading: bool,
) {
    use crate::tiles::{self, Tiled};
    use egui::{Event, ImeEvent, Key, PointerButton};
    use iron_sheets_app_core::webview::protocol::{ALT, CTRL, SHIFT, ToHelper};
    let rect = ui.available_rect_before_wrap();
    let ppp = ui.ctx().pixels_per_point();
    let origin = egui::pos2(
        (rect.min.x * ppp).round() / ppp,
        (rect.min.y * ppp).round() / ppp,
    );
    let to_px = |p: egui::Pos2| ((p.x - origin.x) * ppp, (p.y - origin.y) * ppp);
    let px = |v: f32| (v * ppp).round().max(1.0) as u32;
    state.web.resize(
        tab,
        px(rect.max.x - origin.x),
        px(rect.max.y - origin.y),
        ppp,
    );
    let frame = state.web.take_frame(tab);
    let Some(p) = state.web.page_mut(tab) else {
        return;
    };
    let mut tex = p
        .view
        .as_ref()
        .and_then(|v| v.downcast_ref::<Tiled<egui::TextureHandle>>())
        .cloned();
    if let Some(f) = frame {
        let size = [f.w as usize, f.h as usize];
        let side = ui.ctx().input(|i| i.max_texture_side);
        let nearest = egui::TextureOptions::NEAREST;
        for ([x, y, w, h], rgba) in f.patches {
            let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &rgba);
            match &mut tex {
                Some(t) if t.size == size => {
                    let rects = t.parts.iter().map(|(r, _)| *r);
                    for (i, at, part) in tiles::cut(img, [x as usize, y as usize], rects) {
                        t.parts[i].1.set_partial(at, part, nearest);
                    }
                }
                _ if img.resolution() == size => {
                    tex = Some(tiles::split(img, side).load(ui.ctx(), "web-page", nearest))
                }
                _ => {}
            }
        }
        p.view = tex.clone().map(|t| Box::new(t) as Box<dyn std::any::Any>);
    }
    let (menu, cursor) = (p.menu.clone(), p.cursor.clone());
    if let Some(t) = p.copied.take() {
        ui.ctx().copy_text(t);
    }

    let id = Id::NULL.with(("web_page", state.runtime_gen, tab));
    let resp = ui.interact(rect, id, egui::Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Document, true, tr("Web page")));
    match &tex {
        Some(t) => {
            let [w, h] = t.size;
            t.paint(
                &ui.painter_at(rect),
                egui::Rect::from_min_size(origin, egui::vec2(w as f32, h as f32) / ppp),
            );
        }
        None => {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((rect.height() * 0.18).min(120.0));
                    ui.label(RichText::new(title).heading());
                    ui.add_space(4.0);
                    ui.label(RichText::new(url).weak());
                    ui.label(if loading {
                        tr("Loading...")
                    } else {
                        tr("Loaded")
                    });
                });
            });
        }
    }

    let mods = |m: &egui::Modifiers| if m.shift { SHIFT } else { 0 } | if m.ctrl || m.command { CTRL } else { 0 } | if m.alt { ALT } else { 0 };
    let key = |k: &str| id.with(k);
    let mut msgs = Vec::new();
    let focused = resp.has_focus();
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
    }
    let mut held = ui.data(|d| d.get_temp::<u32>(key("held"))).unwrap_or(0);
    let mut inside = ui
        .data(|d| d.get_temp::<bool>(key("inside")))
        .unwrap_or(false);
    let (events, hover, now_mods) =
        ui.input(|i| (i.events.clone(), i.pointer.hover_pos(), i.modifiers));
    let on_page =
        |pos: egui::Pos2| rect.contains(pos) && ui.ctx().layer_id_at(pos) == Some(ui.layer_id());
    let menu_open = menu.is_some() || resp.context_menu_opened();
    let mut preedit = ui
        .data(|d| d.get_temp::<String>(key("preedit")))
        .unwrap_or_default();
    let mut caret = ui
        .data(|d| d.get_temp::<egui::Pos2>(key("caret")))
        .unwrap_or(rect.min);
    let mut editable = ui
        .data(|d| d.get_temp::<bool>(key("editable")))
        .unwrap_or(false);
    let mut clicked = false;
    for ev in &events {
        match ev {
            Event::PointerMoved(pos) => {
                let now = on_page(*pos);
                if now || held != 0 {
                    let (x, y) = to_px(*pos);
                    msgs.push(ToHelper::Move {
                        x,
                        y,
                        mods: mods(&now_mods),
                    });
                } else if inside {
                    msgs.push(ToHelper::Leave);
                }
                inside = now;
            }
            Event::PointerGone if inside => {
                inside = false;
                msgs.push(ToHelper::Leave);
            }
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            } => {
                let b = match button {
                    PointerButton::Primary => 1,
                    PointerButton::Middle => 2,
                    PointerButton::Secondary => {
                        if *pressed && !menu_open && on_page(*pos) {
                            resp.request_focus();
                        }
                        continue;
                    }
                    _ => continue,
                };
                let (x, y) = to_px(*pos);
                if *pressed && !menu_open && on_page(*pos) {
                    held |= 1 << b;
                    (caret, editable, clicked) = (*pos, cursor == "text", true);
                    preedit.clear();
                    resp.request_focus();
                    msgs.push(ToHelper::Button {
                        x,
                        y,
                        button: b,
                        down: true,
                        mods: mods(modifiers),
                    });
                } else if !*pressed && held & (1 << b) != 0 {
                    held &= !(1 << b);
                    msgs.push(ToHelper::Button {
                        x,
                        y,
                        button: b,
                        down: false,
                        mods: mods(modifiers),
                    });
                }
            }
            Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } if inside && !menu_open => {
                let steps = match unit {
                    egui::MouseWheelUnit::Line => *delta,
                    egui::MouseWheelUnit::Point => *delta / 40.0,
                    egui::MouseWheelUnit::Page => *delta * 10.0,
                };
                let (x, y) = to_px(hover.unwrap_or(origin));
                msgs.push(ToHelper::Wheel {
                    x,
                    y,
                    dx: -steps.x,
                    dy: -steps.y,
                    mods: mods(modifiers),
                });
            }
            Event::Key {
                key: k,
                pressed,
                modifiers,
                ..
            } if focused && !menu_open => {
                let named = matches!(
                    k,
                    Key::Enter
                        | Key::Tab
                        | Key::Backspace
                        | Key::Escape
                        | Key::Delete
                        | Key::Insert
                        | Key::Home
                        | Key::End
                        | Key::PageUp
                        | Key::PageDown
                        | Key::ArrowUp
                        | Key::ArrowDown
                        | Key::ArrowLeft
                        | Key::ArrowRight
                        | Key::F1
                        | Key::F2
                        | Key::F3
                        | Key::F4
                        | Key::F5
                        | Key::F6
                        | Key::F7
                        | Key::F8
                        | Key::F9
                        | Key::F10
                        | Key::F11
                        | Key::F12
                );
                let shortcut =
                    (modifiers.ctrl || modifiers.alt) && !matches!(k, Key::C | Key::X | Key::V);
                if named || shortcut {
                    msgs.push(ToHelper::Key {
                        key: k.name().into(),
                        down: *pressed,
                        mods: mods(modifiers),
                    });
                }
            }
            Event::Text(t) | Event::Paste(t) if focused && !menu_open => {
                msgs.push(ToHelper::Text { text: t.clone() })
            }
            Event::Ime(ImeEvent::Commit(t)) if focused => {
                preedit.clear();
                if !t.is_empty() && t != "\n" && t != "\r" {
                    msgs.push(ToHelper::Text { text: t.clone() });
                }
            }
            Event::Ime(ImeEvent::Preedit { text, .. }) if focused => preedit.clone_from(text),
            #[allow(deprecated)]
            Event::Ime(ImeEvent::Disabled) => preedit.clear(),
            Event::Copy if focused => msgs.push(ToHelper::Copy { cut: false }),
            Event::Cut if focused => msgs.push(ToHelper::Copy { cut: true }),
            _ => {}
        }
    }
    ui.data_mut(|d| {
        d.insert_temp(key("held"), held);
        d.insert_temp(key("inside"), inside);
        d.insert_temp(key("caret"), caret);
        d.insert_temp(key("editable"), editable);
    });
    if inside {
        ui.ctx().set_cursor_icon(match cursor.as_str() {
            "pointer" => egui::CursorIcon::PointingHand,
            "text" => egui::CursorIcon::Text,
            _ => egui::CursorIcon::Default,
        });
    }

    if menu.is_none() {
        ui.data_mut(|d| d.remove::<usize>(key("menu")));
    }
    if let Some((items, r)) = menu {
        let pick = |j: usize| items.get(j).is_some_and(|i| i.enabled && !i.group);
        const MENU_H: f32 = 320.0;
        let first = ui.data(|d| d.get_temp::<usize>(key("menu"))).is_none();
        let mut hl = ui
            .data(|d| d.get_temp::<usize>(key("menu")))
            .unwrap_or_else(|| items.iter().position(|i| i.selected).unwrap_or(0));
        let (down, up, enter, esc) = ui.input_mut(|i| {
            let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
            (
                k(Key::ArrowDown),
                k(Key::ArrowUp),
                k(Key::Enter),
                k(Key::Escape),
            )
        });
        if down {
            hl = (hl + 1..items.len()).find(|&j| pick(j)).unwrap_or(hl);
        }
        if up {
            hl = (0..hl).rev().find(|&j| pick(j)).unwrap_or(hl);
        }
        let mut choice = if esc {
            Some(None)
        } else if enter && pick(hl) {
            Some(Some(hl as u32))
        } else {
            None
        };
        let at = origin + egui::vec2(r[0] as f32, r[1] as f32 + r[3] as f32) / ppp;
        let area = egui::Area::new(key("menu_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(r[2] as f32 / ppp);
                    let row_h = ui.spacing().interact_size.y;
                    let mut area = egui::ScrollArea::vertical().max_height(MENU_H);
                    if down || up || first {
                        area = area.vertical_scroll_offset(
                            (hl as f32 * (row_h + ui.spacing().item_spacing.y) - MENU_H / 2.0)
                                .max(0.0),
                        );
                    }
                    area.show_rows(ui, row_h, items.len(), |ui, rows| {
                        for j in rows {
                            let it = &items[j];
                            let label = if it.group {
                                RichText::new(&it.label).weak()
                            } else {
                                RichText::new(&it.label)
                            };
                            let row = ui.add_enabled(
                                it.enabled && !it.group,
                                egui::Button::selectable(j == hl, label)
                                    .min_size(egui::vec2(0.0, row_h)),
                            );
                            if row.clicked() {
                                choice = Some(Some(j as u32));
                            }
                        }
                    });
                });
            });
        if choice.is_none()
            && ui.input(|i| i.pointer.any_pressed())
            && !area.response.contains_pointer()
        {
            choice = Some(None);
        }
        if let Some(index) = choice {
            msgs.push(ToHelper::MenuSelect { index });
            if let Some(p) = state.web.page_mut(tab) {
                p.menu = None;
            }
            ui.data_mut(|d| d.remove::<usize>(key("menu")));
        } else {
            ui.data_mut(|d| d.insert_temp(key("menu"), hl));
        }
    }

    if resp.secondary_clicked() {
        let link = state.web.page(tab).and_then(|p| p.link.clone());
        ui.data_mut(|d| d.insert_temp(key("ctx_link"), link));
    }
    let mut cmds = Vec::new();
    resp.context_menu(|ui| {
        let web = |op| Command::Web { tab, op };
        let item = |ui: &mut egui::Ui, name: &str| {
            let picked = ui.button(name).clicked();
            if picked {
                resp.request_focus();
            }
            picked
        };
        for (name, op) in [
            (tr("Back"), WebOp::Back),
            (tr("Forward"), WebOp::Forward),
            (tr("Reload"), WebOp::Reload),
        ] {
            if item(ui, name) {
                cmds.push(web(op));
            }
        }
        ui.separator();
        if item(ui, tr("Copy")) {
            msgs.push(ToHelper::Copy { cut: false });
        }
        if item(ui, tr("Select all")) {
            msgs.extend([true, false].map(|down| ToHelper::Key {
                key: "A".into(),
                down,
                mods: CTRL,
            }));
        }
        if let Some(l) = ui
            .data(|d| d.get_temp::<Option<String>>(key("ctx_link")))
            .flatten()
        {
            ui.separator();
            if item(ui, tr("Open link in new browser tab")) {
                cmds.push(Command::OpenWeb {
                    url: l.clone(),
                    new_tab: true,
                });
            }
            if item(ui, tr("Open link in system browser")) {
                cmds.push(web(WebOp::ExternalLink(l.clone())));
            }
            if item(ui, tr("Copy link address")) {
                ui.ctx().copy_text(l);
            }
        }
        ui.separator();
        if item(ui, tr("Open page in system browser")) {
            cmds.push(web(WebOp::External));
        }
    });
    if !resp.context_menu_opened() {
        ui.data_mut(|d| d.remove::<Option<String>>(key("ctx_link")));
    }
    state.commands.extend(cmds);

    let keys = ui.memory(|m| m.has_focus(id));
    if ui.data(|d| d.get_temp::<bool>(key("had"))).unwrap_or(false) != keys {
        msgs.push(ToHelper::FocusPage { focus: keys });
        ui.data_mut(|d| d.insert_temp(key("had"), keys));
    }
    let caret = egui::Rect::from_center_size(
        caret,
        egui::vec2(1.0, ui.text_style_height(&egui::TextStyle::Body)),
    );
    if keys && editable {
        ui.output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect,
                cursor_rect: caret,
                should_interrupt_composition: clicked,
            })
        });
    } else {
        preedit.clear();
    }
    if preedit.is_empty() {
        ui.data_mut(|d| d.remove::<String>(key("preedit")));
    } else {
        let color = ui.visuals().text_color();
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &preedit,
            0.0,
            egui::TextFormat {
                font_id: egui::TextStyle::Body.resolve(ui.style()),
                color,
                underline: egui::Stroke::new(1.0, color),
                ..Default::default()
            },
        );
        egui::Area::new(key("preedit_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(caret.min)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(job));
            });
        ui.data_mut(|d| d.insert_temp(key("preedit"), preedit));
    }
    for m in msgs {
        state.web.send(tab, m);
    }
}

pub fn child_bounds(
    rect: egui::Rect,
    to_global: Option<egui::emath::TSTransform>,
    pixels_per_point: f32,
) -> (i32, i32, u32, u32) {
    let r = to_global.map_or(rect, |t| t.mul_rect(rect)) * pixels_per_point;
    let (x0, y0) = (r.min.x.round() as i32, r.min.y.round() as i32);
    let (x1, y1) = (r.max.x.round() as i32, r.max.y.round() as i32);
    (
        x0,
        y0,
        x1.saturating_sub(x0).max(1) as u32,
        y1.saturating_sub(y0).max(1) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::child_bounds;
    use egui::emath::TSTransform;
    use egui::{Rect, pos2, vec2};

    #[test]
    fn the_child_window_covers_the_tab_in_physical_pixels() {
        let tab = Rect::from_min_max(pos2(200.0, 64.5), pos2(900.0, 700.0));
        assert_eq!(child_bounds(tab, None, 1.0), (200, 65, 700, 635));
        assert_eq!(
            child_bounds(tab, None, 1.5 * 1.25),
            (375, 121, 1313, 1192),
            "display scale times the app's zoom, not the display scale alone"
        );
        let a = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.3, 50.0));
        let b = Rect::from_min_max(pos2(100.3, 0.0), pos2(200.0, 50.0));
        let (ax, _, aw, _) = child_bounds(a, None, 1.5);
        let (bx, _, bw, _) = child_bounds(b, None, 1.5);
        assert_eq!(ax + aw as i32, bx, "neighbours share an edge without gap");
        assert_eq!(bx + bw as i32, 300);
        let moved = TSTransform::from_translation(vec2(10.0, 20.0));
        assert_eq!(child_bounds(tab, Some(moved), 1.0), (210, 85, 700, 635));
        assert_eq!(
            child_bounds(Rect::from_min_size(pos2(5.0, 5.0), vec2(0.0, 0.0)), None, 2.0),
            (10, 10, 1, 1)
        );
    }
}
