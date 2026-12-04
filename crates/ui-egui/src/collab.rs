use crate::state::AppState;
use egui::Context;
use iron_sheets_app_core::collab::session::{self, Conn, Op};
use iron_sheets_app_core::collab::wire;
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr};

pub fn show(ctx: &Context, st: &mut AppState) {
    if !st.collab.panel {
        return;
    }
    let mut open = true;
    let mut out: Vec<Op> = Vec::new();
    let me = session::my_name(&st.config);
    let c = &mut st.collab;
    egui::Window::new(tr("Shared notes")).id(egui::Id::unique("collab_window")).open(&mut open).collapsible(false).default_width(460.0).show(ctx, |ui| {
        if c.sessions.is_empty() {
            ui.weak(tr("No shared notes. \"Share note\" (File menu) shares the open note; paste a ticket below to join one."));
        }
        for s in &c.sessions {
            let name = s.path.file_name().map_or_else(|| s.path.display().to_string(), |n| n.to_string_lossy().into_owned());
            ui.horizontal(|ui| {
                ui.strong(name);
                ui.weak(if s.host { tr("shared by you") } else { tr("joined") });
            });
            let (text, retry) = match &s.conn {
                Conn::Connecting if s.host => (tr("Starting the network...").to_string(), false),
                Conn::Connecting => (tr("Connecting to the host...").to_string(), false),
                Conn::Waiting => (tr("Waiting for someone to join with the ticket").to_string(), false),
                Conn::Connected => (tr("Connected: edits sync live").to_string(), false),
                Conn::PeerLeft(why) => (fill(tr("The host left ({why}). Edits made now are merged on reconnect."), &[("why", &why.clone())]), true),
                Conn::Failed(why) => (fill(tr("Failed: {why}"), &[("why", &why.clone())]), true),
            };
            if retry {
                ui.colored_label(ui.visuals().warn_fg_color, text);
            } else {
                ui.label(text);
            }
            if s.conn == Conn::Connected {
                ui.horizontal_wrapped(|ui| {
                    let you = (wire::color_of(c.me), fill(tr("You ({me})"), &[("me", &me.clone())]));
                    for (col, who) in [you].into_iter().chain(s.remote.as_ref().map(|r| (wire::peer_color(r.id, c.me), r.name.clone()))) {
                        let [r, g, b] = col;
                        let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4.0, egui::Color32::from_rgb(r, g, b));
                        ui.label(who);
                    }
                    if s.remote.is_none() {
                        ui.weak(tr("(the other side has not said who it is yet)"));
                    }
                });
            }
            ui.horizontal(|ui| {
                if let Some(t) = s.ticket.as_deref().filter(|_| s.host && matches!(s.conn, Conn::Waiting | Conn::Connected)) {
                    if ui.button(tr("Copy ticket")).on_hover_text(tr("Send it to the person you want to edit with")).clicked() {
                        ui.ctx().copy_text(t.to_string());
                    }
                }
                if retry && ui.button(tr("Retry")).clicked() {
                    out.push(Op::Retry(s.id));
                }
                if ui.button(if s.host { tr("Stop sharing") } else { tr("Leave") }).clicked() {
                    out.push(Op::Stop(s.id));
                }
            });
            if let Some(t) = s.ticket.as_deref().filter(|_| s.host && matches!(s.conn, Conn::Waiting | Conn::Connected)) {
                let mut t = t;
                ui.add(egui::TextEdit::singleline(&mut t).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                ui.weak(tr(
                    "The ticket is a password: whoever has it can edit this note while you share it (one person at a time; a newer join takes over). It holds your IP addresses. Stop sharing is the only way to revoke it; Retry keeps it valid.",
                ));
            }
            ui.separator();
        }
        ui.label(tr("Join a shared note: paste its ticket"));
        let r = ui.add(egui::TextEdit::singleline(&mut c.join_text).hint_text("iron-sheets-share-1-...").desired_width(f32::INFINITY));
        if c.join_focus {
            r.request_focus();
            c.join_focus = false;
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.add_enabled(!c.join_text.trim().is_empty(), egui::Button::new(tr("Join"))).clicked() || enter) && !c.join_text.trim().is_empty() {
            out.push(Op::Join(c.join_text.clone()));
        }
        if let Some(e) = &c.join_error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    });
    st.collab.panel = open;
    st.commands.extend(out.into_iter().map(Command::Collab));
}
