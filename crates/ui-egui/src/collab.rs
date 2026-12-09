use crate::aux_window::AuxSpec;
use crate::state::AppState;
use egui::{Color32, Context};
use iron_sheets_app_core::collab::session::{self, Conn, Op, Peer, Session};
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::platform::{Platform, Waker};
use iron_sheets_app_core::tr_noop;
use iron_sheets_core::config::AuxWindowGeom;
use std::path::Path;
use std::sync::Arc;

const SPEC: AuxSpec<'static> = AuxSpec {
    id: "collab",
    title: tr_noop!("Live collaboration"),
    default_size: egui::vec2(520.0, 560.0),
    min_size: egui::vec2(360.0, 260.0),
};

pub fn frontend(st: &mut AppState, platform: &mut dyn Platform, waker: &Arc<dyn Waker>, op: Op) {
    match op {
        Op::CopyTicket => match session::ticket_to_copy(st) {
            Some(t) => {
                platform.clipboard_set(&t);
                st.status.info(tr(
                    "Ticket copied: send it to the people you want to edit with",
                ));
            }
            None => st
                .status
                .error(tr("Nothing is shared yet: share a note or a folder first")),
        },
        Op::PickFolder if st.collab.picking.is_none() => {
            let (tx, rx) = crossbeam_channel::bounded(1);
            let w = waker.clone();
            let spawned = std::thread::Builder::new()
                .name("iron-sheets-pick".into())
                .spawn(move || {
                    let r = rfd::FileDialog::new()
                        .set_title(tr("Share folder"))
                        .pick_folder();
                    let _ = tx.send(r);
                    w.wake();
                });
            match spawned {
                Ok(_) => st.collab.picking = Some(rx),
                Err(e) => st.status.error(fill(
                    tr("Cannot open the folder dialog: {error}"),
                    &[("error", &e.to_string())],
                )),
            }
        }
        _ => {}
    }
}

pub fn show(ctx: &Context, st: &mut AppState) {
    if !st.collab.panel {
        crate::aux_window::reset(ctx, &SPEC);
        return;
    }
    let focus = st.collab.join_focus;
    let mut geom = st.config.collab_window.unwrap_or(AuxWindowGeom {
        width: SPEC.default_size.x,
        height: SPEC.default_size.y,
        ..AuxWindowGeom::default()
    });
    let mut out: Vec<Command> = Vec::new();
    let spec = AuxSpec {
        title: tr(SPEC.title),
        ..SPEC
    };
    let mut config_changed = false;
    let shown = crate::aux_window::show(ctx, &spec, &mut geom, focus, |ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                config_changed = content(ui, st, &mut out);
            });
    });
    if shown.close {
        st.collab.panel = false;
        ctx.request_repaint();
    }
    if shown.geom_changed {
        st.config.collab_window = Some(geom);
        st.config_dirty_at = Some(std::time::Instant::now());
    }
    if config_changed {
        st.touch_config();
    }
    st.commands.extend(out);
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

pub fn color32([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn dot(ui: &mut egui::Ui, c: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color32(c));
}

fn me_section(ui: &mut egui::Ui, st: &mut AppState) -> bool {
    let mut changed = false;
    ui.strong(tr("You"));
    egui::Grid::new("collab_me")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            let l = ui.label(tr("Name shown to collaborators"));
            let r = ui
                .add(
                    egui::TextEdit::singleline(&mut st.config.collab_name)
                        .hint_text("Guest")
                        .desired_width(200.0),
                )
                .labelled_by(l.id);
            changed |= r.changed();
            ui.end_row();
            let l = ui.label(tr("Your caret colour"));
            changed |= session::ensure_seed(&mut st.config);
            let auto = color32(session::auto_color(&st.config));
            ui.horizontal(|ui| {
                changed |= crate::settings::rgb_row(ui, &mut st.config.collab_color, auto, l.id);
            });
            ui.end_row();
            ui.label("");
            changed |= ui
                .checkbox(
                    &mut st.config.collab_caret_anim,
                    tr("Animate other people's carets"),
                )
                .on_hover_text(tr(
                    "Off: collaborators' carets do not glide or blink; your own caret keeps its animation",
                ))
                .changed();
            ui.end_row();
        });
    changed
}

fn actions(ui: &mut egui::Ui, st: &AppState, out: &mut Vec<Command>) {
    let active = st
        .tabs
        .active_path()
        .filter(|p| !st.tabs.is_untitled(p))
        .map(Path::to_path_buf);
    ui.horizontal_wrapped(|ui| {
        let tip = active.as_deref().map(file_name).unwrap_or_default();
        if ui
            .add_enabled(active.is_some(), egui::Button::new(tr("Share this note")))
            .on_hover_text(&tip)
            .clicked()
        {
            out.push(Command::Collab(Op::Share));
        }
        let folder = active
            .as_deref()
            .and_then(Path::parent)
            .map(file_name)
            .unwrap_or_default();
        if ui
            .add_enabled(
                active.is_some(),
                egui::Button::new(tr("Share this note's folder")),
            )
            .on_hover_text(&folder)
            .clicked()
        {
            out.push(Command::Collab(Op::ShareActiveFolder));
        }
        if ui
            .add_enabled(
                st.collab.picking.is_none(),
                egui::Button::new(tr("Share folder...")),
            )
            .clicked()
        {
            out.push(Command::Collab(Op::PickFolder));
        }
    });
}

fn status(s: &Session) -> (String, bool) {
    match &s.conn {
        Conn::Connecting if s.host => (tr("Starting the network...").to_string(), false),
        Conn::Connecting => (tr("Connecting to the host...").to_string(), false),
        Conn::Waiting => (
            tr("Waiting for someone to join with the ticket").to_string(),
            false,
        ),
        Conn::Connected => (tr("Connected: edits sync live").to_string(), false),
        Conn::PeerLeft(why) => (
            fill(
                tr("The host left ({why}). Edits made now are merged on reconnect."),
                &[("why", why)],
            ),
            true,
        ),
        Conn::Failed(why) => (fill(tr("Failed: {why}"), &[("why", why)]), true),
    }
}

fn line_of(st: &AppState, path: &Path, at: usize) -> Option<usize> {
    let text = &st.docs.get(path)?.text;
    Some(text.get(..at)?.matches('\n').count())
}

fn peer_row(ui: &mut egui::Ui, st: &AppState, s: &Session, p: &Peer, out: &mut Vec<Command>) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        dot(ui, p.color);
        ui.label(&p.name);
        let item = p.item.and_then(|i| s.items.iter().find(|it| it.id == i));
        match item {
            Some(it) => {
                let mut where_ = it.rel.clone();
                let line = p.sel.and_then(|(_, h)| line_of(st, &it.path, h));
                if let Some(l) = line {
                    where_ = fill(
                        tr("{file}, line {line}"),
                        &[("file", &it.rel), ("line", &(l + 1).to_string())],
                    );
                }
                ui.weak(where_);
                if ui
                    .small_button(tr("Go to"))
                    .on_hover_text(fill(tr("Show {name}'s caret"), &[("name", &p.name)]))
                    .clicked()
                {
                    out.push(Command::OpenPath {
                        path: it.path.clone(),
                        new_tab: false,
                        line: line.and_then(|l| u32::try_from(l).ok()),
                    });
                }
            }
            None => {
                ui.weak(tr("no shared note open"));
            }
        }
    });
}

fn session_ui(ui: &mut egui::Ui, st: &AppState, s: &Session, out: &mut Vec<Command>) {
    ui.horizontal(|ui| {
        ui.strong(file_name(&s.path));
        let kind = match (s.host, s.folder) {
            (true, false) => tr("Hosting: you share this note"),
            (true, true) => tr("Hosting: you share this folder"),
            (false, false) => tr("Joined: a copy of someone else's note"),
            (false, true) => tr("Joined: a copy of someone else's folder"),
        };
        ui.weak(kind);
    });
    ui.weak(s.path.display().to_string());
    if s.folder {
        let mut line = trn("{n} note", "{n} notes", s.items.len());
        if s.skipped > 0 {
            line.push_str(", ");
            line.push_str(&trn("{n} skipped", "{n} skipped", s.skipped));
        }
        if s.truncated {
            line.push_str(", ");
            line.push_str(&fill(
                tr("stopped at the limit of {max}"),
                &[("max", &session::MAX_FOLDER_FILES.to_string())],
            ));
        }
        ui.weak(line);
    }
    let (text, retry) = status(s);
    if retry {
        ui.colored_label(ui.visuals().warn_fg_color, text);
    } else {
        ui.label(text);
    }
    if matches!(s.conn, Conn::Connected | Conn::Waiting) {
        let me = session::my_name(&st.config);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            dot(ui, session::my_color(&st.config));
            ui.label(fill(tr("You ({me})"), &[("me", &me)]));
        });
        for p in &s.peers {
            peer_row(ui, st, s, p, out);
        }
        match (&s.conn, s.peers.is_empty()) {
            (Conn::Waiting, _) => {
                ui.weak(tr("nobody has joined yet"));
            }
            (Conn::Connected, true) => {
                ui.weak(tr("(the others have not said who they are yet)"));
            }
            _ => {}
        }
    }
    let ticket = s
        .ticket
        .as_deref()
        .filter(|_| s.host && matches!(s.conn, Conn::Waiting | Conn::Connected));
    ui.horizontal(|ui| {
        if let Some(t) = ticket
            && ui
                .button(tr("Copy ticket"))
                .on_hover_text(tr("Send it to the people you want to edit with"))
                .clicked()
        {
            ui.ctx().copy_text(t.to_string());
        }
        if retry && ui.button(tr("Retry")).clicked() {
            out.push(Command::Collab(Op::Retry(s.id)));
        }
        let (label, tip) = if s.host {
            (
                tr("Stop sharing"),
                tr("Everyone who joined is disconnected"),
            )
        } else if s.folder {
            (
                tr("Leave"),
                tr("Closes the copies and deletes the folder from the shared folder"),
            )
        } else {
            (
                tr("Leave"),
                tr("Closes the copy and deletes it from the shared folder"),
            )
        };
        if ui.button(label).on_hover_text(tip).clicked() {
            out.push(Command::Collab(Op::Stop(s.id)));
        }
    });
    if s.folder {
        egui::CollapsingHeader::new(tr("Notes in this share"))
            .id_salt(("collab_items", s.id))
            .show(ui, |ui| {
                for it in s.items.iter().take(200) {
                    let n = s.peers_in(it.id).count();
                    ui.horizontal(|ui| {
                        if ui.link(&it.rel).clicked() {
                            out.push(Command::OpenPath {
                                path: it.path.clone(),
                                new_tab: false,
                                line: None,
                            });
                        }
                        for p in s.peers_in(it.id) {
                            dot(ui, p.color);
                        }
                        if n > 0 {
                            ui.weak(trn("{n} here", "{n} here", n));
                        }
                    });
                }
                if s.items.len() > 200 {
                    ui.weak(trn("and {n} more", "and {n} more", s.items.len() - 200));
                }
            });
    }
    if let Some(mut t) = ticket {
        ui.add(
            egui::TextEdit::singleline(&mut t)
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Monospace),
        );
        ui.weak(tr(
            "The ticket is a password: everyone who has it can join and edit this note while you share it. It holds your IP addresses. Stop sharing is the only way to revoke it; Retry keeps it valid.",
        ));
    }
}

fn content(ui: &mut egui::Ui, st: &mut AppState, out: &mut Vec<Command>) -> bool {
    let changed = me_section(ui, st);
    ui.separator();
    ui.strong(tr("Share"));
    actions(ui, st, out);
    if st.collab.picking.is_some() {
        ui.weak(tr("Choose the folder in the system file dialog"));
    }
    ui.separator();
    ui.strong(tr("Active shares"));
    if st.collab.sessions.is_empty() {
        ui.weak(tr(
            "Nothing is shared. Share a note or a folder above, or paste a ticket below to join one.",
        ));
    }
    for s in &st.collab.sessions {
        session_ui(ui, st, s, out);
        ui.separator();
    }
    let c = &mut st.collab;
    ui.strong(tr("Join a share"));
    ui.label(tr("Join a shared note or folder: paste its ticket"));
    let r = ui.add(
        egui::TextEdit::singleline(&mut c.join_text)
            .hint_text("iron-sheets-share-2-...")
            .desired_width(f32::INFINITY),
    );
    if c.join_focus {
        r.request_focus();
        c.join_focus = false;
    }
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let ready = !c.join_text.trim().is_empty();
    if (ui
        .add_enabled(ready, egui::Button::new(tr("Join")))
        .clicked()
        || enter)
        && ready
    {
        out.push(Command::Collab(Op::Join(c.join_text.clone())));
    }
    if let Some(e) = &c.join_error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
    changed
}

pub fn session_of<'a>(st: &'a AppState, path: &Path) -> Option<&'a Session> {
    session::session_of(&st.collab, path)
        .filter(|_| st.docs.get(path).is_some_and(|d| d.is_shared()))
}

pub fn tab_tip(st: &AppState, path: &Path) -> Option<String> {
    let s = session_of(st, path)?;
    let names: Vec<&str> = s.peers.iter().map(|p| p.name.as_str()).collect();
    let role = if s.host {
        tr("Shared live by you")
    } else {
        tr("Joined live")
    };
    Some(if names.is_empty() {
        role.to_string()
    } else {
        fill(
            tr("{role}, with {names}"),
            &[("role", role), ("names", &names.join(", "))],
        )
    })
}
