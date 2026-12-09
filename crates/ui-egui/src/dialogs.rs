use iron_sheets_app_core::command::Command;
pub use iron_sheets_app_core::dialogs::*;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::platform::Waker;
use std::path::PathBuf;
use std::sync::Arc;

pub fn pick_folder(d: &mut Dialogs, waker: &Arc<dyn Waker>) {
    if d.picking {
        return;
    }
    d.picking = true;
    let (tx, ctx) = (d.tx.clone(), waker.clone());
    let started = std::time::Instant::now();
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-pick".into())
        .spawn(move || {
            let r = rfd::FileDialog::new()
                .set_title(tr("Add folder to workspace"))
                .pick_folder();
            let msg = match r {
                Some(p) => Pick::Folder(p),
                None if started.elapsed().as_millis() < 150 => Pick::Unavailable,
                None => Pick::Cancelled,
            };
            let _ = tx.send(msg);
            ctx.wake();
        });
    if spawned.is_err() {
        d.picking = false;
    }
}

pub fn pick_path(
    folder: bool,
    title: String,
    start: Option<PathBuf>,
    ctx: egui::Context,
    tx: crossbeam_channel::Sender<Pick>,
) -> std::io::Result<()> {
    let started = std::time::Instant::now();
    std::thread::Builder::new()
        .name("iron-sheets-pick".into())
        .spawn(move || {
            let mut d = rfd::FileDialog::new().set_title(title);
            if let Some(dir) = start {
                d = d.set_directory(dir);
            }
            let r = if folder {
                d.pick_folder()
            } else {
                d.pick_file()
            };
            let msg = match r {
                Some(p) if folder => Pick::Folder(p),
                Some(p) => Pick::Files(vec![p]),
                None if started.elapsed().as_millis() < 150 => Pick::Unavailable,
                None => Pick::Cancelled,
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        })?;
    Ok(())
}

pub fn classify_pick_files(res: Option<Vec<PathBuf>>, elapsed: std::time::Duration) -> Pick {
    match res {
        Some(v) => Pick::Files(v),
        None if elapsed.as_millis() < 150 => Pick::FilesUnavailable,
        None => Pick::Cancelled,
    }
}

pub fn pick_files(d: &mut Dialogs, waker: &Arc<dyn Waker>) {
    if d.picking {
        return;
    }
    d.picking = true;
    let (tx, ctx) = (d.tx.clone(), waker.clone());
    let started = std::time::Instant::now();
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-pick".into())
        .spawn(move || {
            let r = rfd::FileDialog::new().set_title("Open file").pick_files();
            let msg = classify_pick_files(r, started.elapsed());
            let _ = tx.send(msg);
            ctx.wake();
        });
    if spawned.is_err() {
        d.picking = false;
        let _ = d.tx.send(Pick::FilesUnavailable);
        waker.wake();
    }
}

pub fn pick_save(
    d: &mut Dialogs,
    waker: &Arc<dyn Waker>,
    from: PathBuf,
    after: AfterSave,
    name: &str,
    start: Option<PathBuf>,
) {
    if d.picking {
        return;
    }
    d.picking = true;
    let (tx, ctx) = (d.save_tx.clone(), waker.clone());
    let name = if name.contains('.') {
        name.to_string()
    } else {
        format!("{name}.md")
    };
    let started = std::time::Instant::now();
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-pick".into())
        .spawn(move || {
            let mut dlg = rfd::FileDialog::new()
                .set_title(tr("Save note as"))
                .set_file_name(name)
                .add_filter(tr("Notes"), &["md", "markdown", "typ"]);
            if let Some(dir) = start {
                dlg = dlg.set_directory(dir);
            }
            let r = dlg.save_file();
            let msg = match r {
                Some(mut to) => {
                    if to.extension().is_none() {
                        to.set_extension("md");
                    }
                    SavePick::To { from, to, after }
                }
                None if started.elapsed().as_millis() < 150 => {
                    SavePick::Unavailable { from, after }
                }
                None => SavePick::Cancelled,
            };
            let _ = tx.send(msg);
            ctx.wake();
        });
    if spawned.is_err() {
        d.picking = false;
    }
}

fn save_prompt_error<'a>(
    d: &'a mut Dialogs,
    from: &std::path::Path,
) -> Option<&'a mut Option<String>> {
    match &mut d.current {
        Some(Dialog::Prompt {
            action: PromptAction::SaveUntitled { path, .. },
            error,
            ..
        }) if path == from => Some(error),
        _ => None,
    }
}

pub fn poll_save(d: &mut Dialogs, out: &mut Vec<Command>) {
    while let Ok(p) = d.save_rx.try_recv() {
        d.picking = false;
        match p {
            SavePick::To { from, to, after } => out.push(Command::SaveAsTo { from, to, after }),
            SavePick::Unavailable { from, after } => {
                d.native_ok = false;
                match save_prompt_error(d, &from) {
                    Some(error) => {
                        *error = Some(
                            tr("No native file dialog available; pick a folder from the list")
                                .into(),
                        )
                    }
                    None => out.push(Command::SaveAs { path: from, after }),
                }
            }
            SavePick::Cancelled => {}
        }
    }
}

fn folder_browser_go(
    path_text: &str,
    dir: &mut PathBuf,
    error: &mut Option<String>,
    listing: &Option<(PathBuf, Vec<(String, PathBuf)>)>,
) -> bool {
    let p = PathBuf::from(path_text);
    if p.is_dir() {
        let matches_cached = listing.as_ref().is_some_and(|(d_cur, _)| d_cur == &p);
        *dir = p;
        *error = None;
        matches_cached
    } else {
        *error = Some(tr("Not a folder").into());
        false
    }
}

fn dlg_seen_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_dlg_seen")
}

fn fb_sel_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_fb_sel")
}

fn fb_scroll_y_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_fb_scroll_y")
}

fn fb_view_h_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_fb_view_h")
}

fn fb_painted_id() -> egui::Id {
    egui::Id::NULL.with("fb_painted_rows")
}

pub fn show(ctx: &egui::Context, d: &mut Dialogs, out: &mut Vec<Command>) {
    poll_save(d, out);
    let polled_dir = d.poll_dir_listing();
    let Some(mut dlg) = d.current.take() else {
        ctx.data_mut(|data| {
            data.remove::<u8>(dlg_seen_id());
            data.remove::<usize>(fb_sel_id());
        });
        return;
    };
    if let (
        Dialog::FolderBrowser {
            dir,
            error,
            listing,
            ..
        },
        Some((loaded_dir, res)),
    ) = (&mut dlg, polled_dir)
    {
        if loaded_dir == *dir {
            match res {
                Ok(subdirs) => *listing = Some((loaded_dir, subdirs)),
                Err(e) => {
                    *error = Some(e);
                    *listing = Some((loaded_dir, Vec::new()));
                }
            }
        }
    }
    let kind_tag: u8 = match &dlg {
        Dialog::Prompt { .. } => 1,
        Dialog::Confirm { .. } => 2,
        Dialog::Unsaved { .. } => 3,
        Dialog::FolderBrowser { .. } => 4,
    };
    let just_opened = ctx.data(|data| data.get_temp::<u8>(dlg_seen_id())) != Some(kind_tag);
    if just_opened {
        ctx.data_mut(|data| {
            data.insert_temp(dlg_seen_id(), kind_tag);
            data.remove::<usize>(fb_sel_id());
        });
    }
    let mut load = Load::default();
    let mut close = false;
    let mut browse = None;
    let title = match &dlg {
        Dialog::Prompt { title, .. } | Dialog::Confirm { title, .. } => title.clone(),
        Dialog::Unsaved { .. } => "Unsaved changes".into(),
        Dialog::FolderBrowser { .. } => "Select folder".into(),
    };
    let room = ctx.content_rect().shrink(6.0);
    let field_w = (room.width() - 60.0).clamp(80.0, 360.0);
    let list_h = (room.height() - 170.0).clamp(60.0, 260.0);
    let modal_id = egui::Id::NULL.with("iron_sheets_dialog");
    let area = egui::Modal::default_area(modal_id).anchor(
        egui::Align2::CENTER_CENTER,
        [0.0, -60.0_f32.min((room.height() / 6.0).max(0.0))],
    );
    let modal_resp = egui::Modal::new(modal_id).area(area).show(ctx, |ui| {
        ui.set_max_size(egui::vec2(
            (field_w + 80.0).min(room.width()),
            room.height(),
        ));
        ui.heading(&title);
        ui.separator();
        close = match &mut dlg {
            Dialog::Prompt {
                label,
                value,
                hint,
                ext,
                action,
                error,
                focus,
                dirs,
                dir_sel,
                dir_filter,
                dir_shown,
                ..
            } => {
                let can_browse = d.native_ok && matches!(action, PromptAction::SaveUntitled { .. });
                let mut picking = d.picking;
                let close = prompt(
                    ui,
                    (field_w, list_h),
                    label,
                    (value, hint, ext),
                    action,
                    error,
                    focus,
                    (dirs, dir_sel, dir_filter, dir_shown),
                    can_browse.then_some(&mut picking),
                    out,
                );
                if picking && !d.picking {
                    if let PromptAction::SaveUntitled { path, after, .. } = action {
                        let start = dirs.get(*dir_sel).map(|x| x.1.clone());
                        browse = Some((path.clone(), *after, value.trim().to_string(), start));
                    }
                }
                close
            }
            Dialog::Confirm {
                message,
                ok_label,
                on_ok,
                alt,
                dont_ask,
                focus,
                ..
            } => confirm(ui, message, ok_label, on_ok, alt, dont_ask, focus, out),
            Dialog::Unsaved {
                message,
                save,
                discard,
            } => unsaved(ui, message, save, discard, just_opened, out),
            Dialog::FolderBrowser {
                path_text,
                dir,
                error,
                listing,
            } => {
                let mut fb = FolderBrowser {
                    path_text,
                    dir,
                    error,
                    listing,
                    field_w,
                    list_h,
                    just_opened,
                };
                fb.show(ui, &mut load, out)
            }
        };
    });
    modal_resp
        .response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Dialog, true, &title));
    let backdrop_ignored =
        matches!(dlg, Dialog::Prompt { .. }) && modal_resp.backdrop_response.clicked();
    let esc = !backdrop_ignored && modal_resp.should_close();
    if let Some((from, after, name, start)) = browse {
        let waker: Arc<dyn Waker> = Arc::new(crate::platform_egui::EguiWaker(ctx.clone()));
        pick_save(d, &waker, from, after, &name, start);
    }
    if close || esc {
        if matches!(dlg, Dialog::FolderBrowser { .. }) {
            d.cancel_dir_listing();
        }
        ctx.data_mut(|data| {
            data.remove::<u8>(dlg_seen_id());
            data.remove::<usize>(fb_sel_id());
        });
    } else {
        if let Some(dir) = load.dir {
            let wake_ctx = ctx.clone();
            d.request_dir_listing(dir, Arc::new(move || wake_ctx.request_repaint()));
        } else if load.cancel {
            d.cancel_dir_listing();
        }
        d.current = Some(dlg);
    }
}

#[derive(Default)]
struct Load {
    dir: Option<PathBuf>,
    cancel: bool,
}

type DirPick<'a> = (
    &'a [(String, PathBuf)],
    &'a mut usize,
    &'a mut String,
    &'a mut Vec<usize>,
);

fn prompt_dirs_y_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_prompt_dirs_y")
}

#[allow(clippy::too_many_arguments)]
fn prompt(
    ui: &mut egui::Ui,
    (field_w, list_h): (f32, f32),
    label: &str,
    (value, hint, ext): (&mut String, &str, &mut Option<ExtPick>),
    action: &mut PromptAction,
    error: &mut Option<String>,
    focus: &mut bool,
    (dirs, dir_sel, dir_filter, dir_shown): DirPick<'_>,
    browse: Option<&mut bool>,
    out: &mut Vec<Command>,
) -> bool {
    let mut close = false;
    let mut enter = false;
    let mut blocked = false;
    let name_id = egui::Id::NULL.with("iron_sheets_prompt_name");
    if !dirs.is_empty() {
        let filter_id = egui::Id::NULL.with("iron_sheets_prompt_dir_filter");
        let sp = ui.spacing();
        let row_h = sp
            .interact_size
            .y
            .max(ui.text_style_height(&egui::TextStyle::Body) + 2.0 * sp.button_padding.y);
        let pitch = row_h + sp.item_spacing.y;
        let view_h = list_h.min(pitch * 8.0);
        let mut reveal = *focus;
        let typing = ui.memory(|m| m.has_focus(name_id) || m.has_focus(filter_id));
        if typing && !dir_shown.is_empty() {
            let (down, up) = ui.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                )
            });
            if down || up {
                let next = match dir_shown.iter().position(|&i| i == *dir_sel) {
                    None => 0,
                    Some(p) if down => (p + 1).min(dir_shown.len() - 1),
                    Some(p) => p.saturating_sub(1),
                };
                *dir_sel = dir_shown[next];
                reveal = true;
            }
        }
        ui.label(tr("Folder"));
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(dir_filter)
                    .id(filter_id)
                    .hint_text(tr("Filter folders"))
                    .desired_width((field_w - 90.0).clamp(80.0, 260.0)),
            );
            crate::theme::name_field(&r, tr("Filter folders"));
            if r.changed() {
                *dir_shown = filter_dirs(dirs, dir_filter);
                if !dir_filter.trim().is_empty() {
                    if let Some(&first) = dir_shown.first() {
                        *dir_sel = first;
                    }
                }
                reveal = true;
            }
            enter |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if let Some(picking) = browse {
                blocked = *picking;
                if ui
                    .add_enabled(!*picking, egui::Button::new(tr("Browse…")))
                    .on_hover_text(tr("Choose the place in the system file dialog"))
                    .clicked()
                {
                    *picking = true;
                }
            }
        });
        if dir_shown.is_empty() {
            ui.weak(tr("No folder matches the filter"));
        } else {
            let mut area = egui::ScrollArea::vertical()
                .id_salt("prompt_dirs")
                .max_height(view_h)
                .auto_shrink([false, true]);
            if reveal {
                let y = ui
                    .ctx()
                    .data(|d| d.get_temp::<f32>(prompt_dirs_y_id()))
                    .unwrap_or(0.0);
                if let Some(off) = dir_shown
                    .iter()
                    .position(|&i| i == *dir_sel)
                    .and_then(|row| crate::sidebar::outline::reveal(row, pitch, y, view_h))
                {
                    area = area.vertical_scroll_offset(off);
                }
            }
            let shown = area.show_rows(ui, row_h, dir_shown.len(), |ui, range| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                for &i in &dir_shown[range] {
                    let (name, path) = &dirs[i];
                    if ui
                        .selectable_label(i == *dir_sel, name.as_str())
                        .on_hover_text(path.display().to_string())
                        .clicked()
                    {
                        *dir_sel = i;
                    }
                }
            });
            ui.ctx()
                .data_mut(|d| d.insert_temp(prompt_dirs_y_id(), shown.state.clamped_offset().y));
        }
    }
    ui.label(label);
    let r = ui
        .horizontal(|ui| {
            let ext_w = if ext.is_some() { 80.0 } else { 0.0 };
            let r = ui.add(
                egui::TextEdit::singleline(value)
                    .id(name_id)
                    .hint_text(hint)
                    .desired_width((field_w - ext_w).clamp(60.0, 320.0)),
            );
            if let Some(x) = ext {
                ext_picker(ui, x, error, out);
            }
            r
        })
        .inner;
    crate::theme::name_field(&r, label);
    if *focus {
        r.request_focus();
        *focus = false;
    }
    if let Some(e) = error {
        ui.colored_label(ui.visuals().error_fg_color, e.as_str());
    }
    enter |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.horizontal(|ui| {
        if ui.button("OK").clicked() || enter {
            if blocked {
                *error = Some(tr("Finish or cancel the system file dialog first").into());
            } else if value.trim().is_empty() && hint.is_empty() {
                *error = Some(tr("Name must not be empty").into());
            } else if !dirs.is_empty() && !dir_shown.contains(dir_sel) {
                *error = Some(tr("No folder matches the filter").into());
            } else {
                if let (PromptAction::SaveUntitled { dir, .. }, Some((_, chosen))) =
                    (&mut *action, dirs.get(*dir_sel))
                {
                    *dir = chosen.clone();
                }
                if let Some(e) = ext.as_ref().and_then(|x| x.list.get(x.sel)) {
                    out.push(Command::NoteExt(e.clone()));
                }
                let name = match value.trim() {
                    "" => hint,
                    v => v,
                };
                out.push(Command::PromptSubmit(action.clone(), name.to_string()));
                close = true;
            }
        }
        if ui.button(tr("Cancel")).clicked() {
            close = true;
        }
    });
    close
}

fn ext_picker(
    ui: &mut egui::Ui,
    x: &mut ExtPick,
    error: &mut Option<String>,
    out: &mut Vec<Command>,
) {
    let shown = x.list.get(x.sel).map_or(String::new(), |e| format!(".{e}"));
    let r = egui::ComboBox::from_id_salt("iron_sheets_note_ext")
        .selected_text(shown)
        .width(64.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            for (i, e) in x.list.iter().enumerate() {
                if ui.selectable_label(i == x.sel, format!(".{e}")).clicked() {
                    x.sel = i;
                    ui.close();
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                let label = tr("Other extension");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut x.custom)
                        .hint_text(label)
                        .desired_width(110.0),
                );
                crate::theme::name_field(&r, label);
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let add = ui
                    .add_enabled(!x.custom.trim().is_empty(), egui::Button::new("+"))
                    .on_hover_text(tr("Add this extension to the list"));
                if add.clicked() || enter {
                    match iron_sheets_app_core::command::clean_ext(&x.custom) {
                        Some(e) => {
                            x.sel = x.list.iter().position(|l| *l == e).unwrap_or_else(|| {
                                x.list.push(e.clone());
                                x.list.len() - 1
                            });
                            out.push(Command::AddNoteExt(e));
                            x.custom.clear();
                            ui.close();
                        }
                        None => {
                            *error = Some(fill(
                                tr("Not a file extension: {ext}"),
                                &[("ext", x.custom.trim())],
                            ))
                        }
                    }
                }
            });
        });
    r.response
        .on_hover_text(tr("File extension"))
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("File extension")));
}

#[allow(clippy::too_many_arguments)]
fn confirm(
    ui: &mut egui::Ui,
    message: &str,
    ok_label: &str,
    on_ok: &mut Vec<Command>,
    alt: &mut Option<(String, Vec<Command>)>,
    dont_ask: &mut Option<(bool, Vec<Command>)>,
    focus: &mut bool,
    out: &mut Vec<Command>,
) -> bool {
    let mut close = false;
    ui.label(message);
    if let Some((checked, _)) = dont_ask {
        ui.checkbox(checked, tr("Do not show again"));
    }
    ui.horizontal(|ui| {
        let ok_r = ui.button(ok_label);
        if *focus {
            ok_r.request_focus();
            *focus = false;
        }
        if ok_r.clicked() {
            out.append(on_ok);
            if let Some((true, cmds)) = dont_ask {
                out.append(cmds);
            }
            close = true;
        }
        if let Some((label, cmds)) = alt {
            if ui.button(label.as_str()).clicked() {
                out.append(cmds);
                close = true;
            }
        }
        if ui.button(tr("Cancel")).clicked() {
            close = true;
        }
    });
    close
}

fn unsaved(
    ui: &mut egui::Ui,
    message: &str,
    save: &mut Vec<Command>,
    discard: &mut Vec<Command>,
    just_opened: bool,
    out: &mut Vec<Command>,
) -> bool {
    let mut close = false;
    ui.label(message);
    ui.horizontal(|ui| {
        let save_r = ui.button(tr("Save"));
        if just_opened {
            save_r.request_focus();
        }
        if save_r.clicked() {
            out.append(save);
            close = true;
        }
        if ui.button(tr("Discard")).clicked() {
            out.append(discard);
            close = true;
        }
        if ui.button(tr("Cancel")).clicked() {
            close = true;
        }
    });
    close
}

struct FolderBrowser<'a> {
    path_text: &'a mut String,
    dir: &'a mut PathBuf,
    error: &'a mut Option<String>,
    listing: &'a mut Option<(PathBuf, Vec<(String, PathBuf)>)>,
    field_w: f32,
    list_h: f32,
    just_opened: bool,
}

struct ListKeys {
    moved: bool,
    enter: bool,
}

impl FolderBrowser<'_> {
    fn show(&mut self, ui: &mut egui::Ui, load: &mut Load, out: &mut Vec<Command>) -> bool {
        let ctx = ui.ctx().clone();
        let fb_scroll_to_id = egui::Id::NULL.with("iron_sheets_fb_scroll_to");
        let path_id = egui::Id::NULL.with("fb_path_input");
        let fb_list_id = egui::Id::NULL.with("fb_list_keys");
        let (field_w, list_h) = (self.field_w, self.list_h);
        let is_loading = self
            .listing
            .as_ref()
            .is_none_or(|(d_cur, _)| d_cur != &*self.dir);
        if is_loading {
            load.dir = Some(self.dir.clone());
        }
        let subdirs: &[(String, PathBuf)] = if is_loading {
            &[]
        } else {
            self.listing.as_ref().map_or(&[], |(_, v)| v.as_slice())
        };
        let parent_opt = self.dir.parent().map(std::path::Path::to_path_buf);
        let has_parent = parent_opt.is_some();
        let n = if is_loading {
            0
        } else {
            usize::from(has_parent) + subdirs.len()
        };
        let row_h = (ui.text_style_height(&egui::TextStyle::Body) + 4.0).max(20.0);
        let mut fb_sel: Option<usize> = ctx.data(|data| data.get_temp(fb_sel_id()));
        let mut fb_scroll_to: Option<f32> =
            ctx.data_mut(|data| data.remove_temp::<f32>(fb_scroll_to_id));
        let fb_scroll_y: f32 = ctx
            .data(|data| data.get_temp(fb_scroll_y_id()))
            .unwrap_or(0.0);
        let fb_view_h: f32 = ctx
            .data(|data| data.get_temp(fb_view_h_id()))
            .unwrap_or(list_h);
        if n == 0 {
            fb_sel = None;
        } else if let Some(s) = fb_sel.as_mut() {
            *s = (*s).min(n - 1);
        }

        let mut move_focus_to_list = false;
        if ui.memory(|m| m.has_focus(path_id)) && !is_loading && n > 0 {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    path_id,
                    egui::EventFilter {
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            let (down, up) = ui.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                )
            });
            if down {
                fb_sel = Some(0);
                fb_scroll_to = Some(0.0);
                move_focus_to_list = true;
            } else if up {
                fb_sel = Some(n - 1);
                let top = (n - 1) as f32 * row_h;
                fb_scroll_to = Some((top + row_h - fb_view_h).max(0.0));
                move_focus_to_list = true;
            }
        }

        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(self.path_text)
                    .id(path_id)
                    .desired_width((field_w - 40.0).max(80.0)),
            );
            crate::theme::name_field(&r, tr("Folder path"));
            if self.just_opened {
                r.request_focus();
            }
            if ((r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                || crate::icons::icon_button(ui, crate::icons::Icon::Right, tr("Go"))
                    .on_hover_text(tr("Go to this folder"))
                    .clicked())
                && folder_browser_go(
                    self.path_text.as_str(),
                    self.dir,
                    self.error,
                    &*self.listing,
                )
            {
                load.dir = None;
                load.cancel = true;
            }
        });
        if move_focus_to_list {
            ui.memory_mut(|m| m.request_focus(fb_list_id));
        }
        if let Some(e) = &*self.error {
            ui.colored_label(ui.visuals().error_fg_color, e.as_str());
        }

        let mut go: Option<PathBuf> = None;
        let list_resp = ui.interact(
            egui::Rect::from_min_size(ui.cursor().min, egui::vec2(field_w, list_h)),
            fb_list_id,
            egui::Sense::focusable_noninteractive(),
        );
        let list_focused = list_resp.has_focus();
        if list_focused && !is_loading && n > 0 {
            fb_sel = fb_sel.or(Some(usize::from(has_parent && n > 1)));
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    fb_list_id,
                    egui::EventFilter {
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
            let page = ((fb_view_h / row_h).floor() as usize).max(1);
            let keys = list_keys(ui, n, page, &mut fb_sel, path_id);
            if keys.moved {
                fb_scroll_to = fb_sel
                    .and_then(|row| {
                        crate::sidebar::outline::reveal(row, row_h, fb_scroll_y, fb_view_h)
                    })
                    .or(fb_scroll_to);
            }
            if keys.enter {
                if let Some(row_i) = fb_sel {
                    if has_parent && row_i == 0 {
                        go = parent_opt.clone();
                    } else if let Some((_, p)) = subdirs.get(row_i - usize::from(has_parent)) {
                        go = Some(p.clone());
                    }
                }
            }
        }

        let mut area = egui::ScrollArea::vertical()
            .max_height(list_h)
            .id_salt("fb_list")
            .auto_shrink([false, false]);
        if let Some(y) = fb_scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let clicked = if is_loading {
            loading_list(ui, area, parent_opt.as_ref())
        } else {
            folder_rows(
                ui,
                area,
                row_h,
                n,
                fb_sel,
                list_focused,
                parent_opt.as_ref(),
                subdirs,
            )
        };
        go = clicked.or(go);

        if let Some(p) = go {
            *self.path_text = p.display().to_string();
            *self.dir = p;
            *self.error = None;
            load.dir = Some(self.dir.clone());
            fb_sel = None;
            ctx.data_mut(|data| data.insert_temp(fb_scroll_to_id, 0.0f32));
        }
        ctx.data_mut(|data| match fb_sel {
            Some(s) => {
                data.insert_temp(fb_sel_id(), s);
            }
            None => data.remove::<usize>(fb_sel_id()),
        });
        let mut close = false;
        ui.horizontal(|ui| {
            if ui.button(tr("Select this folder")).clicked() {
                out.push(Command::AddRoot(self.dir.clone()));
                close = true;
            }
            if ui.button(tr("Cancel")).clicked() {
                close = true;
            }
        });
        close
    }
}

fn list_keys(
    ui: &mut egui::Ui,
    n: usize,
    page: usize,
    sel: &mut Option<usize>,
    path_id: egui::Id,
) -> ListKeys {
    let (down, up, home, end, pgdn, pgup, enter) = ui.input_mut(|i| {
        let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
        (
            k(egui::Key::ArrowDown),
            k(egui::Key::ArrowUp),
            k(egui::Key::Home),
            k(egui::Key::End),
            k(egui::Key::PageDown),
            k(egui::Key::PageUp),
            k(egui::Key::Enter),
        )
    });
    let mut moved = false;
    let cur = sel.unwrap_or(0).min(n - 1);
    if down {
        *sel = Some((cur + 1).min(n - 1));
        moved = true;
    } else if up {
        if cur == 0 {
            ui.memory_mut(|m| m.request_focus(path_id));
        } else {
            *sel = Some(cur - 1);
            moved = true;
        }
    } else if home {
        *sel = Some(0);
        moved = true;
    } else if end {
        *sel = Some(n - 1);
        moved = true;
    } else if pgdn {
        *sel = Some((cur + page).min(n - 1));
        moved = true;
    } else if pgup {
        *sel = Some(cur.saturating_sub(page));
        moved = true;
    }
    ListKeys { moved, enter }
}

fn loading_list(
    ui: &mut egui::Ui,
    area: egui::ScrollArea,
    parent: Option<&PathBuf>,
) -> Option<PathBuf> {
    let mut go = None;
    ui.ctx()
        .data_mut(|data| data.insert_temp(fb_painted_id(), 0usize));
    area.show(ui, |ui| {
        if let Some(parent) = parent {
            if ui.selectable_label(false, "..").clicked() {
                go = Some(parent.clone());
            }
        }
        ui.weak(tr("Loading..."));
        let anim_on = ui.style().animation_time > 0.0;
        let fill = crate::skeleton::fill(ui, anim_on);
        let avail_w = ui.available_width().max(40.0);
        for frac in [0.55_f32, 0.72, 0.44] {
            let (r, _) = ui.allocate_exact_size(
                egui::vec2((avail_w * frac).max(24.0), 12.0),
                egui::Sense::hover(),
            );
            ui.painter().rect_filled(r, 3.0, fill);
            ui.add_space(4.0);
        }
    });
    go
}

#[allow(clippy::too_many_arguments)]
fn folder_rows(
    ui: &mut egui::Ui,
    area: egui::ScrollArea,
    row_h: f32,
    n: usize,
    sel: Option<usize>,
    list_focused: bool,
    parent: Option<&PathBuf>,
    subdirs: &[(String, PathBuf)],
) -> Option<PathBuf> {
    let mut go = None;
    let mut painted_rows = 0usize;
    let has_parent = parent.is_some();
    let sel_stroke = ui.visuals().selection.stroke;
    let ring_stroke = egui::Stroke::new((sel_stroke.width + 1.0).max(2.0), sel_stroke.color);
    let scroll_out = area.show_rows(ui, row_h, n, |ui, range| {
        painted_rows = range.len();
        for idx in range {
            let is_sel = sel == Some(idx);
            let (label, path) = if has_parent && idx == 0 {
                ("..", parent)
            } else if let Some((name, path)) = subdirs.get(idx - usize::from(has_parent)) {
                (name.as_str(), Some(path))
            } else {
                continue;
            };
            let resp = ui.selectable_label(is_sel, label);
            if list_focused && is_sel {
                ui.painter().rect_stroke(
                    resp.rect.shrink(1.0),
                    crate::theme::tokens::RADIUS,
                    ring_stroke,
                    egui::StrokeKind::Inside,
                );
            }
            if resp.clicked() {
                go = path.cloned();
            }
        }
    });
    ui.ctx().data_mut(|data| {
        data.insert_temp(fb_painted_id(), painted_rows);
        data.insert_temp(fb_scroll_y_id(), scroll_out.state.clamped_offset().y);
        data.insert_temp(fb_view_h_id(), scroll_out.inner_rect.height());
    });
    go
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDirGuard(PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn folder_browser_go_to_cached_dir_requests_cancel() {
        let base =
            std::env::temp_dir().join(format!("iron_sheets_fb_go_test_{}", std::process::id()));
        let _guard = TempDirGuard(base.clone());
        let cached = base.join("cached");
        let slow = base.join("slow");
        std::fs::create_dir_all(&cached).unwrap();
        std::fs::create_dir_all(&slow).unwrap();

        let mut dir = slow.clone();
        let mut error = Some("old error".into());
        let listing = Some((cached.clone(), vec![("sub".into(), cached.join("sub"))]));

        assert!(!folder_browser_go(
            &slow.to_string_lossy(),
            &mut dir,
            &mut error,
            &listing
        ));
        assert_eq!(dir, slow);
        assert_eq!(error, None);

        assert!(!folder_browser_go(
            &base.join("missing").to_string_lossy(),
            &mut dir,
            &mut error,
            &listing
        ));
        assert_eq!(dir, slow);
        assert_eq!(error.as_deref(), Some("Not a folder"));

        assert!(folder_browser_go(
            &cached.to_string_lossy(),
            &mut dir,
            &mut error,
            &listing
        ));
        assert_eq!(dir, cached);
        assert_eq!(error, None);
    }

    #[test]
    fn folder_browser_go_click_cancels_in_flight_listing() {
        let base =
            std::env::temp_dir().join(format!("iron_sheets_fb_ui_test_{}", std::process::id()));
        let _guard = TempDirGuard(base.clone());
        let cached = base.join("cached");
        let other = base.join("other");
        std::fs::create_dir_all(cached.join("sub")).unwrap();
        std::fs::create_dir_all(&other).unwrap();

        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let mut d = Dialogs::default();
        d.set_dir_listing_paused(true);
        d.current = Some(Dialog::FolderBrowser {
            path_text: cached.display().to_string(),
            dir: other,
            error: None,
            listing: Some((cached.clone(), vec![("sub".into(), cached.join("sub"))])),
        });
        let mut out = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };

        let mut go_center = None;
        for _ in 0..2 {
            let mut frame = ctx.run_ui(input.clone(), |ui| show(ui.ctx(), &mut d, &mut out));
            frame.textures_delta.clear();
            if let Some(u) = frame.platform_output.accesskit_update.as_ref() {
                if let Some(pos) = u.nodes.iter().find_map(|(_, n)| {
                    (n.label() == Some("Go"))
                        .then(|| n.bounds())
                        .flatten()
                        .map(|b| {
                            egui::pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32)
                        })
                }) {
                    go_center = Some(pos);
                }
            }
        }
        assert!(
            d.is_folder_browser_loading(),
            "other dir load must be active while paused"
        );
        let go_center = go_center.expect("Go button bounds");

        let mut click_input = input;
        click_input.events = vec![
            egui::Event::PointerMoved(go_center),
            egui::Event::PointerButton {
                pos: go_center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: go_center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let mut clicked = ctx.run_ui(click_input, |ui| show(ui.ctx(), &mut d, &mut out));
        clicked.textures_delta.clear();

        assert!(
            !d.is_folder_browser_loading(),
            "Go back to cached dir must cancel in-flight load"
        );
        let Some(Dialog::FolderBrowser {
            dir,
            error,
            listing,
            ..
        }) = &d.current
        else {
            panic!("FolderBrowser should remain open");
        };
        assert_eq!(dir, &cached);
        assert!(error.is_none());
        assert_eq!(listing.as_ref().map(|(p, _)| p), Some(&cached));
        d.set_dir_listing_paused(false);
    }

    #[test]
    fn classify_pick_files_detects_unavailable_portal() {
        use std::time::Duration;
        assert!(matches!(
            classify_pick_files(None, Duration::from_millis(20)),
            Pick::FilesUnavailable
        ));
        assert!(matches!(
            classify_pick_files(None, Duration::from_millis(300)),
            Pick::Cancelled
        ));
        let p = PathBuf::from("note.md");
        assert!(
            matches!(classify_pick_files(Some(vec![p.clone()]), Duration::from_millis(10)), Pick::Files(v) if v == vec![p])
        );
    }
}
