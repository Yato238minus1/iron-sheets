use crate::state::AppState;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Event, FontId, Key, Modifiers, Sense, Stroke, UiBuilder, pos2, vec2};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::terminal::{self as term, Cell, MouseMode, Phase};

const PAD: f32 = 4.0;

pub fn id_of(tab: u64) -> egui::Id {
    egui::Id::NULL.with(("terminal", tab))
}

pub fn focused(ctx: &egui::Context, state: &AppState) -> bool {
    ctx.memory(egui::Memory::focused).is_some_and(|f| {
        state
            .tabs
            .tabs
            .iter()
            .any(|t| t.term.is_some() && id_of(t.id) == f)
    })
}

pub fn key_bytes(key: Key, m: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    let ctrl = m.ctrl || m.command;
    let csi_mod = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(ctrl);
    let cursor = |c: u8| -> Vec<u8> {
        if csi_mod > 1 {
            format!("\x1b[1;{csi_mod}{}", c as char).into_bytes()
        } else if app_cursor {
            vec![0x1b, b'O', c]
        } else {
            vec![0x1b, b'[', c]
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if csi_mod > 1 {
            format!("\x1b[{n};{csi_mod}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    let ss3 = |c: u8| -> Vec<u8> {
        if csi_mod > 1 {
            format!("\x1b[1;{csi_mod}{}", c as char).into_bytes()
        } else {
            vec![0x1b, b'O', c]
        }
    };
    let alt = |b: u8| if m.alt { vec![0x1b, b] } else { vec![b] };
    Some(match key {
        Key::Enter => alt(b'\r'),
        Key::Backspace if ctrl => alt(0x08),
        Key::Backspace => alt(0x7f),
        Key::Tab if m.shift => b"\x1b[Z".to_vec(),
        Key::Tab => alt(b'\t'),
        Key::Escape => vec![0x1b],
        Key::ArrowUp => cursor(b'A'),
        Key::ArrowDown => cursor(b'B'),
        Key::ArrowRight => cursor(b'C'),
        Key::ArrowLeft => cursor(b'D'),
        Key::Home => cursor(b'H'),
        Key::End => cursor(b'F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => ss3(b'P'),
        Key::F2 => ss3(b'Q'),
        Key::F3 => ss3(b'R'),
        Key::F4 => ss3(b'S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        _ if !ctrl => return None,
        Key::Space | Key::Num2 => alt(0),
        Key::OpenBracket | Key::Num3 => alt(0x1b),
        Key::Backslash | Key::Num4 => alt(0x1c),
        Key::CloseBracket | Key::Num5 => alt(0x1d),
        Key::Num6 => alt(0x1e),
        Key::Minus | Key::Num7 | Key::Slash => alt(0x1f),
        Key::Num8 => alt(0x7f),
        k => {
            let name = k.name();
            let b = *name.as_bytes().first()?;
            if name.len() != 1 || !b.is_ascii_uppercase() {
                return None;
            }
            alt(b - b'A' + 1)
        }
    })
}

const CTRL_C_COPIES: bool = cfg!(windows);

pub fn clipboard_event(cut: bool, m: Modifiers, copies: bool) -> Option<Vec<u8>> {
    let letter = (m.ctrl || m.command) && !m.shift && !m.alt;
    match (cut, letter) {
        (false, true) if copies => None,
        (false, true) => Some(vec![0x03]),
        (true, true) => Some(vec![0x18]),
        (true, false) if m.shift => key_bytes(Key::Delete, m, false),
        _ => None,
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn to_rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, i: usize, interactive: bool) {
    let tab = state.tabs.tabs[i].id;
    let font = FontId::monospace(state.ui.theme.editor.font_id.size);
    let (cw, ch) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
    let (cw, ch) = (cw.max(1.0), ch.max(1.0));
    let full = ui.available_rect_before_wrap();
    let phase = state.terms.get(tab).map(|s| s.phase.clone());
    if let Some(Phase::Failed(err)) = &phase {
        failed(ui, state, tab, err);
        return;
    }
    let exited = match phase {
        Some(Phase::Exited(code)) => Some(code),
        _ => None,
    };
    let bar_h = if exited.is_some() { 32.0 } else { 0.0 };
    let rect = egui::Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - bar_h));
    let cols = ((rect.width() - 2.0 * PAD) / cw).floor().max(2.0) as usize;
    let rows = ((rect.height() - 2.0 * PAD) / ch).floor().max(1.0) as usize;
    let cell = (cw.round() as u16, ch.round() as u16);
    if state.terms.get(tab).is_none() {
        let s = term::spawn_for(state, tab, cols, rows, cell);
        state.terms.ensure(tab, || s);
    }
    let id = id_of(tab);
    if interactive && ui.is_enabled() {
        let frame = ui.ctx().cumulative_frame_nr();
        let seen = ui.data(|d| d.get_temp::<u64>(id.with("shown")));
        ui.data_mut(|d| d.insert_temp(id.with("shown"), frame));
        if seen.is_none_or(|f| f + 1 < frame) {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    let sense = if interactive {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, id, sense);
    let fg = state.ui.theme.editor.text;
    let bg = ui.visuals().extreme_bg_color;
    let sel_bg = state.ui.theme.editor.selection_bg;
    let Some(s) = state.terms.get_mut(tab) else {
        return;
    };
    s.update();
    s.resize(cols, rows, cell);
    let origin = rect.min + vec2(PAD, PAD);
    let at = |p: egui::Pos2| {
        let x = ((p.x - origin.x) / cw).max(0.0);
        let y = ((p.y - origin.y) / ch).max(0.0);
        (y as usize, x as usize, x.fract() >= 0.5)
    };
    let listens = interactive && exited.is_none() && s.screen.mouse.mode != MouseMode::Off;
    if !listens {
        s.release_buttons();
    }
    let to_program = listens && (s.pressed.0 != 0 || !ui.input(|i| i.modifiers.shift));
    if to_program {
        report_mouse(ui, &resp, s, |p| {
            let (r, c, _) = at(p);
            (r.min(rows - 1), c.min(cols - 1))
        });
    }
    if interactive {
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
        if !to_program && resp.double_clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let (r, c, _) = at(p);
                s.select_start(r, c, false, true);
            }
        } else if !to_program && resp.drag_started() {
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                let (r, c, right) = at(p);
                s.select_start(r, c, right, false);
            }
        } else if !to_program && resp.dragged() {
            if let Some(p) = resp.interact_pointer_pos() {
                let (r, c, right) = at(p);
                s.select_to(r, c, right);
            }
        } else if !to_program && resp.clicked() {
            s.clear_selection();
        }
        if resp.hovered() {
            let dy = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            let acc_id = id.with("wheel");
            let acc = ui.data_mut(|d| {
                let a = d.get_temp_mut_or_default::<f32>(acc_id);
                *a += dy;
                let lines = (*a / ch).trunc();
                *a -= lines * ch;
                lines as i32
            });
            if acc != 0 {
                let pointer = ui.input(|i| i.pointer.hover_pos());
                if let Some(p) = pointer.filter(|_| to_program) {
                    let (r, c, _) = at(p);
                    let b = if acc > 0 { 64 } else { 65 };
                    let one = s
                        .screen
                        .mouse
                        .report(b, true, r.min(rows - 1), c.min(cols - 1));
                    s.send_mouse(one.repeat(acc.unsigned_abs() as usize));
                } else if s.screen.alt_screen {
                    let k = if acc > 0 {
                        Key::ArrowUp
                    } else {
                        Key::ArrowDown
                    };
                    if let Some(b) = key_bytes(k, Modifiers::NONE, s.screen.app_cursor) {
                        s.write(b.repeat(acc.unsigned_abs() as usize));
                    }
                } else {
                    s.scroll(acc);
                }
            }
        }
    }
    let has_focus = resp.has_focus();
    let mut restart = false;
    if interactive && has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
        let (events, mods) = ui.input(|i| (i.events.clone(), i.modifiers));
        for e in events {
            match e {
                Event::Text(t) if exited.is_none() => {
                    if mods.alt && !mods.ctrl && t.chars().count() == 1 {
                        s.write(format!("\x1b{t}").into_bytes());
                    } else {
                        s.write(t.into_bytes());
                    }
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let ctrl_shift = (modifiers.ctrl || modifiers.command) && modifiers.shift;
                    if ctrl_shift && key == Key::C {
                        if let Some(t) = s.selection_text() {
                            ui.ctx().copy_text(t);
                            if CTRL_C_COPIES {
                                s.clear_selection();
                            }
                        }
                    } else if ctrl_shift && key == Key::V {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                    } else if exited.is_some() {
                        restart |= key == Key::Enter;
                    } else if let Some(b) = key_bytes(key, modifiers, s.screen.app_cursor) {
                        s.write(b);
                    }
                }
                Event::Copy | Event::Cut if exited.is_none() => {
                    let text = s.selection_text();
                    let copies = CTRL_C_COPIES && text.is_some();
                    if let Some(b) = clipboard_event(matches!(e, Event::Cut), mods, copies) {
                        s.write(b);
                    } else if let Some(t) = text {
                        ui.ctx().copy_text(t);
                        if CTRL_C_COPIES {
                            s.clear_selection();
                        }
                    }
                }
                Event::Paste(t) if exited.is_none() => s.paste(&t),
                _ => {}
            }
        }
    }
    s.refresh(to_rgb(fg), to_rgb(bg));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, bg);
    let screen = &s.screen;
    for r in 0..screen.rows {
        let row = screen.row(r);
        let y = origin.y + r as f32 * ch;
        let mut c0 = 0;
        while c0 < row.len() {
            let key = |c: &Cell| (c.fg, c.bg, c.flags & !term::SPACER);
            let mut c1 = c0 + 1;
            while c1 < row.len()
                && row[c0].flags & term::WIDE == 0
                && row[c1].flags & term::WIDE == 0
                && key(&row[c1]) == key(&row[c0])
            {
                c1 += 1;
            }
            paint_run(
                &painter,
                &font,
                &row[c0..c1],
                pos2(origin.x + c0 as f32 * cw, y),
                cw,
                ch,
                bg,
                sel_bg,
            );
            c0 = c1;
        }
    }
    if let Some((r, c)) = screen.cursor.filter(|_| exited.is_none()) {
        let cr = egui::Rect::from_min_size(
            pos2(origin.x + c as f32 * cw, origin.y + r as f32 * ch),
            vec2(cw, ch),
        );
        if has_focus {
            painter.rect_filled(cr, 0.0, fg);
            let ch_ = screen.row(r).get(c).map_or(' ', |x| x.c);
            if ch_ != ' ' {
                let g = painter.layout_no_wrap(ch_.to_string(), font.clone(), bg);
                painter.galley(cr.min, g, bg);
            }
        } else {
            painter.rect_stroke(cr, 0.0, Stroke::new(1.0, fg), egui::StrokeKind::Inside);
        }
    }
    if matches!(phase, None | Some(Phase::Starting)) {
        painter.text(
            origin,
            egui::Align2::LEFT_TOP,
            tr("Starting shell..."),
            font,
            ui.visuals().weak_text_color(),
        );
    }
    if let Some(code) = exited {
        let bar = egui::Rect::from_min_max(pos2(full.min.x, rect.max.y), full.max);
        ui.scope_builder(
            UiBuilder::new().max_rect(bar.shrink2(vec2(PAD, 2.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(match code {
                        Some(c) => fill(
                            tr("The shell exited with code {code}"),
                            &[("code", &c.to_string())],
                        ),
                        None => tr("The shell exited").to_string(),
                    });
                    restart |= ui.button(tr("Restart")).clicked();
                    ui.weak(tr("or press Enter"));
                });
            },
        );
    }
    if restart {
        state.terms.restart(tab);
        ui.ctx().request_repaint();
    }
}

const BUTTONS: [egui::PointerButton; 3] = [
    egui::PointerButton::Primary,
    egui::PointerButton::Middle,
    egui::PointerButton::Secondary,
];

fn report_mouse(
    ui: &egui::Ui,
    resp: &egui::Response,
    s: &mut term::Session,
    cell: impl Fn(egui::Pos2) -> (usize, usize),
) {
    let (mut held, mut last) = s.pressed;
    let mouse = s.screen.mouse;
    let mut out = Vec::new();
    let over = resp.contains_pointer();
    ui.input(|i| {
        let mods = |m: Modifiers| 8 * u8::from(m.alt) + 16 * u8::from(m.ctrl);
        for e in &i.events {
            match e {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                } => {
                    let Some(b) = BUTTONS.iter().position(|x| x == button) else {
                        continue;
                    };
                    let b = b as u8;
                    if if *pressed { !over } else { held & 1 << b == 0 } {
                        continue;
                    }
                    let (r, c) = cell(*pos);
                    out.extend(mouse.report(b + mods(*modifiers), *pressed, r, c));
                    held = held & !(1 << b) | u8::from(*pressed) << b;
                    last = Some((r, c));
                }
                Event::PointerMoved(pos) => {
                    let at = cell(*pos);
                    let wanted = match mouse.mode {
                        MouseMode::Moves => over || held != 0,
                        MouseMode::Drags => held != 0,
                        _ => false,
                    };
                    if wanted && last != Some(at) {
                        let b = 32 + (held.trailing_zeros() as u8).min(3) + mods(i.modifiers);
                        out.extend(mouse.report(b, true, at.0, at.1));
                        last = Some(at);
                    }
                }
                _ => {}
            }
        }
        for (b, button) in BUTTONS.iter().enumerate() {
            if held & 1 << b != 0 && !i.pointer.button_down(*button) {
                let (r, c) = last.unwrap_or_default();
                out.extend(mouse.report(b as u8, false, r, c));
                held &= !(1 << b);
            }
        }
    });
    s.pressed = (held, last);
    s.send_mouse(out);
}

#[allow(clippy::too_many_arguments)]
fn paint_run(
    painter: &egui::Painter,
    font: &FontId,
    run: &[Cell],
    at: egui::Pos2,
    cw: f32,
    ch: f32,
    bg: Color32,
    sel_bg: Color32,
) {
    let first = run[0];
    let cell_bg = if first.flags & term::SELECTED != 0 {
        sel_bg
    } else {
        rgb(first.bg)
    };
    if cell_bg != bg {
        painter.rect_filled(
            egui::Rect::from_min_size(at, vec2(cw * run.len() as f32, ch)),
            0.0,
            cell_bg,
        );
    }
    let text: String = run
        .iter()
        .filter(|c| c.flags & term::SPACER == 0)
        .map(|c| c.c)
        .collect();
    if text.trim().is_empty() && first.flags & (term::UNDERLINE | term::STRIKE) == 0 {
        return;
    }
    let fg = rgb(first.fg);
    let line = |on: bool| {
        if on {
            Stroke::new(1.0, fg)
        } else {
            Stroke::NONE
        }
    };
    let job = LayoutJob::single_section(
        text,
        TextFormat {
            font_id: font.clone(),
            color: fg,
            italics: first.flags & term::ITALIC != 0,
            underline: line(first.flags & term::UNDERLINE != 0),
            strikethrough: line(first.flags & term::STRIKE != 0),
            ..Default::default()
        },
    );
    let g = painter.layout_job(job);
    if first.flags & term::BOLD != 0 {
        painter.galley(at + vec2(0.6, 0.0), g.clone(), fg);
    }
    painter.galley(at, g, fg);
}

fn failed(ui: &mut egui::Ui, state: &mut AppState, tab: u64, err: &str) {
    let mut retry = false;
    ui.vertical_centered(|ui| {
        ui.set_max_width(460.0);
        ui.add_space((ui.available_height() * 0.18).min(120.0));
        ui.label(egui::RichText::new(tr("Could not start the shell")).heading());
        ui.add_space(4.0);
        ui.label(egui::RichText::new(err).weak());
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(tr(
                "Settings > Extensions > Terminal shell picks another program",
            ))
            .weak(),
        );
        ui.add_space(8.0);
        retry = ui.button(tr("Retry")).clicked();
    });
    if retry {
        state.terms.restart(tab);
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(key: Key, m: Modifiers) -> Option<Vec<u8>> {
        key_bytes(key, m, false)
    }

    #[test]
    fn printable_keys_are_left_to_text_events() {
        assert_eq!(k(Key::A, Modifiers::NONE), None);
        assert_eq!(k(Key::A, Modifiers::SHIFT), None);
        assert_eq!(k(Key::Num1, Modifiers::NONE), None);
    }

    #[test]
    fn control_letters_and_symbols() {
        assert_eq!(k(Key::C, Modifiers::CTRL), Some(vec![3]));
        assert_eq!(k(Key::D, Modifiers::CTRL), Some(vec![4]));
        assert_eq!(k(Key::L, Modifiers::CTRL), Some(vec![12]));
        assert_eq!(k(Key::W, Modifiers::CTRL), Some(vec![23]));
        assert_eq!(k(Key::Z, Modifiers::CTRL), Some(vec![26]));
        assert_eq!(k(Key::Space, Modifiers::CTRL), Some(vec![0]));
        assert_eq!(k(Key::OpenBracket, Modifiers::CTRL), Some(vec![0x1b]));
        assert_eq!(
            k(Key::C, Modifiers::CTRL | Modifiers::ALT),
            Some(vec![0x1b, 3])
        );
        assert_eq!(k(Key::F1, Modifiers::CTRL), Some(b"\x1b[1;5P".to_vec()));
    }

    #[test]
    fn editing_and_navigation_keys() {
        let n = Modifiers::NONE;
        assert_eq!(k(Key::Enter, n), Some(b"\r".to_vec()));
        assert_eq!(k(Key::Backspace, n), Some(vec![0x7f]));
        assert_eq!(k(Key::Tab, n), Some(b"\t".to_vec()));
        assert_eq!(k(Key::Tab, Modifiers::SHIFT), Some(b"\x1b[Z".to_vec()));
        assert_eq!(k(Key::Escape, n), Some(b"\x1b".to_vec()));
        assert_eq!(k(Key::ArrowUp, n), Some(b"\x1b[A".to_vec()));
        assert_eq!(k(Key::Home, n), Some(b"\x1b[H".to_vec()));
        assert_eq!(k(Key::End, n), Some(b"\x1b[F".to_vec()));
        assert_eq!(k(Key::PageUp, n), Some(b"\x1b[5~".to_vec()));
        assert_eq!(k(Key::PageDown, n), Some(b"\x1b[6~".to_vec()));
        assert_eq!(k(Key::Delete, n), Some(b"\x1b[3~".to_vec()));
        assert_eq!(k(Key::F1, n), Some(b"\x1bOP".to_vec()));
        assert_eq!(k(Key::F5, n), Some(b"\x1b[15~".to_vec()));
        assert_eq!(k(Key::F12, n), Some(b"\x1b[24~".to_vec()));
        assert_eq!(
            k(Key::ArrowLeft, Modifiers::CTRL),
            Some(b"\x1b[1;5D".to_vec())
        );
    }

    #[test]
    fn copy_and_cut_events_become_control_codes_only_for_ctrl_c_and_x() {
        for copies in [false, true] {
            let ev = |cut, m| clipboard_event(cut, m, copies);
            let interrupt = (!copies).then(|| vec![3]);
            assert_eq!(ev(false, Modifiers::CTRL), interrupt, "{copies}");
            assert_eq!(ev(true, Modifiers::CTRL), Some(vec![0x18]));
            assert_eq!(ev(false, Modifiers::NONE), None);
            assert_eq!(ev(true, Modifiers::NONE), None);
            assert_eq!(ev(true, Modifiers::SHIFT), Some(b"\x1b[3;2~".to_vec()));
        }
    }

    #[test]
    fn app_cursor_mode_switches_arrows_to_ss3() {
        assert_eq!(
            key_bytes(Key::ArrowUp, Modifiers::NONE, true),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            key_bytes(Key::Home, Modifiers::NONE, true),
            Some(b"\x1bOH".to_vec())
        );
        assert_eq!(
            key_bytes(Key::ArrowUp, Modifiers::SHIFT, true),
            Some(b"\x1b[1;2A".to_vec())
        );
    }

    #[test]
    fn only_ctrl_shift_and_tab_switching_bypass_the_terminal() {
        use crate::keys_egui::passes_terminal;
        use iron_sheets_app_core::keys::{Key as AppKey, Mods, Shortcut};
        let cs = Mods::COMMAND.plus(Mods::SHIFT);
        assert!(passes_terminal(&Shortcut::new(cs, AppKey::P)));
        assert!(passes_terminal(&Shortcut::new(Mods::CTRL, AppKey::Tab)));
        assert!(passes_terminal(&Shortcut::new(
            Mods::COMMAND,
            AppKey::Semicolon
        )));
        assert!(!passes_terminal(&Shortcut::new(cs, AppKey::C)));
        assert!(!passes_terminal(&Shortcut::new(Mods::COMMAND, AppKey::W)));
        assert!(!passes_terminal(&Shortcut::new(Mods::COMMAND, AppKey::P)));
        assert!(!passes_terminal(&Shortcut::new(Mods::NONE, AppKey::F11)));
    }
}
