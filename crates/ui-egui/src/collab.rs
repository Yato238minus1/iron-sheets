use crate::aux_window::AuxSpec;
use crate::state::AppState;
use egui::Context;
use iron_sheets_app_core::collab::session::{self, Collab, Conn, Op, Session};
use iron_sheets_app_core::collab::wire;
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::tr_noop;
use iron_sheets_core::config::AuxWindowGeom;
use std::path::Path;

const SPEC: AuxSpec<'static> = AuxSpec {
    id: "collab",
    title: tr_noop!("Shared notes"),
    default_size: egui::vec2(480.0, 460.0),
    min_size: egui::vec2(360.0, 240.0),
};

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
    let mut out: Vec<Op> = Vec::new();
    let spec = AuxSpec {
        title: tr(SPEC.title),
        ..SPEC
    };
    let shown = crate::aux_window::show(ctx, &spec, &mut geom, focus, |ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| content(ui, st, &mut out));
    });
    if shown.close {
        st.collab.panel = false;
        ctx.request_repaint();
    }
    if shown.geom_changed {
        st.config.collab_window = Some(geom);
        st.touch_config();
    }
    st.commands.extend(out.into_iter().map(Command::Collab));
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn dot(ui: &mut egui::Ui, [r, g, b]: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 4.0, egui::Color32::from_rgb(r, g, b));
}

fn people(ui: &mut egui::Ui, c: &Collab, s: &Session, me: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("People:"));
        dot(ui, wire::color_of(c.me));
        ui.label(fill(tr("You ({me})"), &[("me", me)]));
        for p in &s.peers {
            dot(
                ui,
                wire::peer_color(p.id, c.me, s.peers.iter().map(|q| q.id)),
            );
            ui.label(&p.name);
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
    });
}

fn content(ui: &mut egui::Ui, st: &mut AppState, out: &mut Vec<Op>) {
    let me = session::my_name(&st.config);
    let c = &mut st.collab;
    if c.sessions.is_empty() {
        ui.weak(tr(
            "No shared notes. \"Share note\" (File menu) shares the open note; paste a ticket below to join one.",
        ));
    }
    for s in &c.sessions {
        ui.horizontal(|ui| {
            ui.strong(file_name(&s.path));
            ui.weak(if s.host {
                tr("Hosting: you share this note")
            } else {
                tr("Joined: a copy of someone else's note")
            });
        });
        ui.weak(s.path.display().to_string());
        let (text, retry) = match &s.conn {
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
        };
        if retry {
            ui.colored_label(ui.visuals().warn_fg_color, text);
        } else {
            ui.label(text);
        }
        if matches!(s.conn, Conn::Connected | Conn::Waiting) {
            people(ui, c, s, &me);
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
                out.push(Op::Retry(s.id));
            }
            let (label, tip) = if s.host {
                (
                    tr("Stop sharing"),
                    tr("Everyone who joined is disconnected"),
                )
            } else {
                (
                    tr("Leave"),
                    tr("Closes the copy and deletes it from the shared folder"),
                )
            };
            if ui.button(label).on_hover_text(tip).clicked() {
                out.push(Op::Stop(s.id));
            }
        });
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
        ui.separator();
    }
    ui.label(tr("Join a shared note: paste its ticket"));
    let r = ui.add(
        egui::TextEdit::singleline(&mut c.join_text)
            .hint_text("iron-sheets-share-1-...")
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
        out.push(Op::Join(c.join_text.clone()));
    }
    if let Some(e) = &c.join_error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
}

pub fn session_of<'a>(st: &'a AppState, path: &Path) -> Option<&'a Session> {
    st.collab
        .sessions
        .iter()
        .find(|s| s.path == path)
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
