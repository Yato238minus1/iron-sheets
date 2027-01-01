use crate::state::AppState;
use egui::{Color32, Context};
use iron_sheets_app_core::collab::session::{self, Comment, Conn, Op, Peer, Session};
use iron_sheets_app_core::collab::wire;
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::platform::{Platform, Waker};
use std::path::Path;
use std::sync::Arc;

pub fn frontend(st: &mut AppState, platform: &mut dyn Platform, waker: &Arc<dyn Waker>, op: Op) {
    match op {
        Op::CopyLink(id) => {
            if let Some(l) = st
                .collab
                .sessions
                .iter()
                .find(|s| s.id == id)
                .and_then(session::link_of)
            {
                platform.clipboard_set(&l);
                st.status
                    .info(tr("Link copied: opening it offers to join the share"));
            }
        }
        #[cfg(feature = "pdf-view")]
        Op::StartComment => match active_pdf_rects(st) {
            Some((path, rects)) => st
                .commands
                .push(Command::Collab(Op::CommentPdf(path, rects, false))),
            None => st.status.error(tr("Select the text to comment on first")),
        },
        Op::PickFolder if st.collab.picking.is_none() => {
            let (tx, rx) = crossbeam_channel::bounded(1);
            let w = waker.clone();
            let dialog = crate::dialogs::file_dialog();
            let spawned = std::thread::Builder::new()
                .name("iron-sheets-pick".into())
                .spawn(move || {
                    let r = dialog.set_title(tr("Share folder")).pick_folder();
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

pub fn panel(ui: &mut egui::Ui, st: &mut AppState) {
    st.collab.mark_read();
    if std::mem::take(&mut st.focus_sidebar) {
        ui.memory_mut(egui::Memory::stop_text_input);
    }
    let mut out: Vec<Command> = Vec::new();
    let mut changed = false;
    egui::ScrollArea::vertical()
        .id_salt("collab_panel")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            changed = content(ui, st, &mut out);
        });
    if changed {
        st.touch_config();
    }
    st.commands.extend(out);
}

pub fn popups(ctx: &Context, st: &mut AppState) {
    if st.collab.follow.is_some()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        session::unfollow(st, None);
    }
    let Some(&id) = st.collab.ask_end.first() else {
        return;
    };
    let Some(s) = st.collab.sessions.iter().find(|s| s.id == id) else {
        st.collab.ask_end.remove(0);
        return;
    };
    let (name, folder) = (file_name(&s.path), s.folder);
    let mut choice: Option<bool> = None;
    let resp = egui::Modal::new(egui::Id::NULL.with(("collab_end", id))).show(ctx, |ui| {
        ui.set_width(420.0_f32.min((ctx.content_rect().width() - 40.0).max(160.0)));
        ui.heading(fill(
            tr("{name}: the host stopped sharing"),
            &[("name", &name)],
        ));
        ui.label(if folder {
            tr("Keep your copy of the folder as your own, or delete it?")
        } else {
            tr("Keep your copy of the note as your own, or delete it?")
        });
        ui.horizontal(|ui| {
            let keep = ui.button(tr("Keep my copy"));
            if ui.memory(|m| m.focused().is_none()) {
                keep.request_focus();
            }
            if keep.clicked() {
                choice = Some(true);
            }
            if ui.button(tr("Delete my copy")).clicked() {
                choice = Some(false);
            }
        });
    });
    if let Some(keep) = choice {
        st.commands.push(Command::Collab(if keep {
            Op::Keep(id)
        } else {
            Op::Stop(id)
        }));
        st.collab.ask_end.remove(0);
    } else if resp.should_close() {
        st.collab.ask_end.remove(0);
    }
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
    changed |= session::ensure_seed(&mut st.config);
    let hint = session::my_name(&st.config);
    ui.horizontal_wrapped(|ui| {
        let l = ui.label(tr("Name shown to collaborators"));
        let r = ui
            .add(
                egui::TextEdit::singleline(&mut st.config.collab_name)
                    .hint_text(hint)
                    .desired_width(ui.available_width().min(200.0)),
            )
            .labelled_by(l.id);
        changed |= r.changed();
    });
    ui.horizontal_wrapped(|ui| {
        let l = ui.label(tr("Your caret colour"));
        changed |= session::ensure_seed(&mut st.config);
        let auto = color32(session::auto_color(&st.config));
        changed |= crate::settings::rgb_row(ui, &mut st.config.collab_color, auto, l.id);
    });
    changed |= ui
        .checkbox(
            &mut st.config.collab_caret_anim,
            tr("Animate other people's carets"),
        )
        .on_hover_text(tr("Off: other people's carets do not animate"))
        .changed();
    changed
}

fn actions(ui: &mut egui::Ui, st: &mut AppState, out: &mut Vec<Command>) {
    ui.horizontal_wrapped(|ui| {
        let l = ui.label(tr("Password (optional)"));
        ui.add(
            egui::TextEdit::singleline(&mut st.collab.password)
                .password(true)
                .desired_width(ui.available_width().min(160.0)),
        )
        .labelled_by(l.id)
        .on_hover_text(tr(
            "Password for the next share; send it apart from the ticket",
        ));
    });
    let n = st.collab.password.trim().chars().count();
    if (1..wire::MIN_PASSWORD).contains(&n) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            fill(
                tr("the password needs at least {n} characters"),
                &[("n", &wire::MIN_PASSWORD.to_string())],
            ),
        );
    }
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
    ui.weak(tr(
        "Sharing a folder also sends the images and PDFs in it and its subfolders",
    ));
}

fn status(s: &Session) -> (String, bool) {
    match &s.conn {
        Conn::Connecting if s.host => (tr("Starting the network...").to_string(), false),
        Conn::Connecting => (tr("Connecting to the host...").to_string(), false),
        Conn::Waiting => (tr("Waiting for guests").to_string(), false),
        Conn::Connected => (tr("Connected").to_string(), false),
        Conn::Ended => (tr("Host stopped sharing").to_string(), false),
        Conn::PeerLeft(why) => (fill(tr("Host left ({why})"), &[("why", why)]), true),
        Conn::Failed(why) => (fill(tr("Failed: {why}"), &[("why", why)]), true),
    }
}

fn caret_of(st: &AppState, path: &Path, p: &Peer) -> Option<(u32, u32)> {
    use iron_sheets_app_core::editor::selection::{Sel, Selections};
    let doc = st.docs.get(path)?;
    let (a, h) = p.sel?;
    let sel = Selections::new(vec![Sel::new(a, h)], 0);
    let head = doc.map_selections(p.version, &sel)?.primary().head;
    let before = doc.text.get(..head)?;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    Some((
        u32::try_from(before.matches('\n').count()).ok()?,
        u32::try_from(before[start..].chars().count()).ok()?,
    ))
}

fn peer_row(ui: &mut egui::Ui, st: &AppState, s: &Session, p: &Peer, out: &mut Vec<Command>) {
    ui.horizontal_wrapped(|ui| {
        ui.add_space(12.0);
        let item = p.item.and_then(|i| s.items.iter().find(|it| it.id == i));
        let caret = item.and_then(|it| caret_of(st, &it.path, p));
        let line = caret.map(|c| c.0 as usize);
        let go = item.map(|it| match caret {
            Some((line, col)) => Command::OpenHit {
                path: it.path.clone(),
                new_tab: false,
                line,
                col,
                text: String::new(),
            },
            None => Command::OpenPath {
                path: it.path.clone(),
                new_tab: false,
                line: None,
            },
        });
        let tip = fill(tr("Show {name}'s caret"), &[("name", &p.name)]);
        let (rect, r) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::click());
        ui.painter()
            .circle_filled(rect.center(), 5.0, color32(p.color));
        if go.is_some() {
            let r = r
                .on_hover_text(&tip)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
            if r.clicked() {
                out.extend(go.clone());
            }
        }
        ui.label(&p.name);
        let following = st
            .collab
            .follow
            .as_ref()
            .is_some_and(|f| f.session == s.id && f.peer == p.id);
        if following {
            if ui
                .small_button(tr("Stop following"))
                .on_hover_text(tr("Or scroll yourself, or press Esc"))
                .clicked()
            {
                out.push(Command::Collab(Op::Unfollow));
            }
        } else if ui
            .small_button(tr("Follow"))
            .on_hover_text(fill(
                tr("Open the note {name} is on and scroll with them"),
                &[("name", &p.name)],
            ))
            .clicked()
        {
            out.push(Command::Collab(Op::Follow(s.id, p.id)));
        }
        match item {
            Some(it) => {
                let where_ = match line {
                    Some(l) => fill(
                        tr("{file}, line {line}"),
                        &[("file", &it.rel), ("line", &(l + 1).to_string())],
                    ),
                    None => it.rel.clone(),
                };
                if ui.link(where_).on_hover_text(&tip).clicked() {
                    out.extend(go);
                }
            }
            None => {
                ui.weak(tr("no shared note open"));
            }
        }
    });
}

fn session_ui(ui: &mut egui::Ui, st: &AppState, s: &Session, out: &mut Vec<Command>) {
    let kind = match (s.host, s.folder) {
        (true, false) => tr("Hosting note"),
        (true, true) => tr("Hosting folder"),
        (false, false) => tr("Joined note"),
        (false, true) => tr("Joined folder"),
    };
    let (text, retry) = status(s);
    ui.horizontal_wrapped(|ui| {
        ui.strong(file_name(&s.path))
            .on_hover_text(s.path.display().to_string());
        ui.weak(kind);
        if retry {
            ui.colored_label(ui.visuals().warn_fg_color, text);
        } else {
            ui.weak(text);
        }
        if s.host && s.password.is_some() {
            ui.weak(tr("Password protected"));
        }
    });
    if matches!(s.conn, Conn::Connected | Conn::Waiting) {
        for p in &s.peers {
            peer_row(ui, st, s, p, out);
        }
    }
    let ticket = s
        .ticket
        .as_deref()
        .filter(|_| s.host && matches!(s.conn, Conn::Waiting | Conn::Connected));
    if let Some(t) = ticket {
        ui.add(
            egui::Label::new(egui::RichText::new(t).monospace().weak())
                .truncate()
                .show_tooltip_when_elided(false),
        );
    }
    ui.horizontal_wrapped(|ui| {
        if ticket.is_some() {
            if ui
                .button(tr("Copy link"))
                .on_hover_text(tr("Copy a join link (iron-sheets://join)"))
                .clicked()
            {
                out.push(Command::Collab(Op::CopyLink(s.id)));
            }
            ui.weak(tr(
                "Anyone with the ticket can join and edit; it holds your IP addresses. Stop sharing revokes it.",
            ));
        }
        if retry && ui.button(tr("Retry")).clicked() {
            out.push(Command::Collab(Op::Retry(s.id)));
        }
        if s.conn == Conn::Ended {
            if ui.button(tr("Keep my copy")).clicked() {
                out.push(Command::Collab(Op::Keep(s.id)));
            }
            if ui.button(tr("Delete my copy")).clicked() {
                out.push(Command::Collab(Op::Stop(s.id)));
            }
            return;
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
    if !s.folder {
        return;
    }
    egui::CollapsingHeader::new(tr("Details"))
        .id_salt(("collab_details", s.id))
        .show(ui, |ui| {
            let mut line = trn("{n} note", "{n} notes", s.items.len());
            if s.blobs() > 0 {
                line.push_str(", ");
                line.push_str(&trn("{n} image or PDF", "{n} images and PDFs", s.blobs()));
            }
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
            for it in s.items.iter().take(200) {
                let n = s.peers_in(it.id).count();
                ui.horizontal_wrapped(|ui| {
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
            for rel in s.blob_names().take(200) {
                ui.weak(rel);
            }
            if s.blobs() > 200 {
                ui.weak(trn("and {n} more", "and {n} more", s.blobs() - 200));
            }
        });
}

fn section(
    ui: &mut egui::Ui,
    st: &mut AppState,
    key: &str,
    title: &str,
    body: impl FnOnce(&mut egui::Ui, &mut AppState),
) {
    let open = !st.config.collab_closed.iter().any(|k| k == key);
    let r = egui::CollapsingHeader::new(egui::RichText::new(title).strong())
        .id_salt(("collab_section", key))
        .open(Some(open))
        .show(ui, |ui| body(ui, st));
    if r.header_response.clicked() {
        if open {
            st.config.collab_closed.push(key.to_string());
        } else {
            st.config.collab_closed.retain(|k| k != key);
        }
        st.touch_config();
    }
}

fn content(ui: &mut egui::Ui, st: &mut AppState, out: &mut Vec<Command>) -> bool {
    let mut changed = false;
    if st.collab.join_focus {
        st.config.collab_closed.retain(|k| k != "join");
    }
    let seen_id = egui::Id::NULL.with("collab_sessions_seen");
    let n = st.collab.sessions.len();
    if n > ui.data(|d| d.get_temp::<usize>(seen_id)).unwrap_or(0) {
        st.config.collab_closed.retain(|k| k != "shares");
    }
    ui.data_mut(|d| d.insert_temp(seen_id, n));
    section(ui, st, "shares", tr("Active shares"), |ui, st| {
        if st.collab.sessions.is_empty() {
            ui.weak(tr("Nothing is shared"));
        }
        draft_ui(ui, st, out);
        let ids: Vec<u64> = st.collab.sessions.iter().map(|s| s.id).collect();
        for id in ids {
            if let Some(s) = st.collab.sessions.iter().find(|s| s.id == id) {
                session_ui(ui, st, s, out);
            }
            comments_ui(ui, st, id, out);
            chat_ui(ui, st, id, out);
            ui.separator();
        }
    });
    section(ui, st, "join", tr("Join a share"), |ui, st| {
        join_ui(ui, st, out);
    });
    section(ui, st, "share", tr("Share"), |ui, st| {
        actions(ui, st, out);
        if st.collab.picking.is_some() {
            ui.weak(tr("Choose the folder in the system file dialog"));
        }
    });
    section(ui, st, "you", tr("You"), |ui, st| {
        changed = me_section(ui, st);
    });
    changed
}

fn join_ui(ui: &mut egui::Ui, st: &mut AppState, out: &mut Vec<Command>) {
    let c = &mut st.collab;
    let l = ui.label(tr("Ticket or iron-sheets://join link"));
    let r = ui
        .add(
            egui::TextEdit::singleline(&mut c.join_text)
                .hint_text("iron-sheets-share-3-...")
                .desired_width(f32::INFINITY),
        )
        .labelled_by(l.id);
    if r.changed() {
        let t = wire::ticket_text(&c.join_text);
        if t != c.join_text {
            c.join_text = t;
        }
    }
    if c.join_focus {
        r.request_focus();
        c.join_focus = false;
    }
    let mut enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let ticket = wire::Ticket::parse(&c.join_text).ok();
    let confirm = std::mem::take(&mut c.join_confirm);
    if let Some(t) = &ticket {
        let kind = if t.folder {
            tr("a shared folder")
        } else {
            tr("a shared note")
        };
        ui.label(fill(
            tr("{name} ({kind}). Joining connects to its host and shares your IP address with them."),
            &[("name", &t.name.replace(char::is_control, " ")), ("kind", kind)],
        ));
    }
    let idle = confirm && ui.memory(|m| m.focused().is_none());
    let mut cancel = r.lost_focus();
    if ticket.as_ref().is_some_and(|t| t.password) {
        ui.horizontal_wrapped(|ui| {
            let l = ui.label(tr("Password"));
            let p = ui
                .add(
                    egui::TextEdit::singleline(&mut c.join_password)
                        .password(true)
                        .desired_width(160.0),
                )
                .labelled_by(l.id);
            if idle {
                p.request_focus();
            }
            cancel |= p.lost_focus();
            enter |= p.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
    }
    let ready = !c.join_text.trim().is_empty();
    let join = ui.add_enabled(ready, egui::Button::new(tr("Join")));
    if idle && ticket.as_ref().is_some_and(|t| !t.password) {
        join.request_focus();
    }
    if (cancel || join.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        c.join_text.clear();
        c.join_password.clear();
        c.join_error = None;
    } else if (join.clicked() || enter) && ready {
        out.push(Command::Collab(Op::Join(c.join_text.clone())));
    }
    if let Some(e) = &c.join_error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
}

pub fn session_of<'a>(st: &'a AppState, path: &Path) -> Option<&'a Session> {
    session::session_of(&st.collab, path).filter(|_| {
        st.docs
            .get(path)
            .is_some_and(iron_sheets_app_core::docs::Doc::is_shared)
    })
}

pub fn tab_tip(st: &AppState, path: &Path) -> Option<String> {
    session_of(st, path).map(source_tip)
}

pub fn source_tip(s: &Session) -> String {
    let share = file_name(&s.path);
    let mut tip = match s.peers.iter().find(|p| p.host) {
        _ if s.host => fill(tr("Shared live by you: {share}"), &[("share", &share)]),
        Some(h) => fill(
            tr("Shared live by {host}: {share}"),
            &[("host", &h.name), ("share", &share)],
        ),
        None => fill(tr("Joined live share: {share}"), &[("share", &share)]),
    };
    let others: Vec<&str> = s
        .peers
        .iter()
        .filter(|p| !p.host)
        .map(|p| p.name.as_str())
        .collect();
    if !others.is_empty() {
        tip.push('\n');
        tip.push_str(&fill(tr("With {names}"), &[("names", &others.join(", "))]));
    }
    tip
}

pub fn paint_link(ui: &egui::Ui, rect: egui::Rect, id: egui::Id, tip: &str) {
    crate::icons::paint(
        ui.painter(),
        rect,
        crate::icons::Icon::Link,
        ui.visuals().weak_text_color(),
    );
    let r = ui.interact(rect, id, egui::Sense::hover());
    r.on_hover_text(tip);
}

pub fn peer_colors(st: &AppState, path: &Path) -> Vec<[u8; 3]> {
    let Some(s) = session_of(st, path) else {
        return Vec::new();
    };
    let Some(item) = s.item_of(path).map(|i| i.id) else {
        return Vec::new();
    };
    s.peers_in(item).map(|p| p.color).take(4).collect()
}

pub fn paint_dots(painter: &egui::Painter, right_center: egui::Pos2, colors: &[[u8; 3]]) -> f32 {
    let step = 7.0;
    for (i, c) in colors.iter().enumerate() {
        let x = right_center.x - 3.0 - i as f32 * step;
        painter.circle_filled(egui::pos2(x, right_center.y), 3.0, color32(*c));
    }
    colors.len() as f32 * step
}

#[derive(Default)]
pub struct Marks {
    off: bool,
    sessions: Vec<(std::path::PathBuf, bool, bool)>,
    dots: Vec<(std::path::PathBuf, [u8; 3])>,
    tips: Vec<String>,
}

pub fn marks(st: &AppState) -> Marks {
    let mut m = Marks {
        off: !st.config.module_collab,
        ..Default::default()
    };
    for s in &st.collab.sessions {
        m.sessions.push((s.path.clone(), s.host, s.folder));
        m.tips.push(source_tip(s));
        for p in &s.peers {
            if let Some(it) = p.item.and_then(|i| s.items.iter().find(|it| it.id == i)) {
                m.dots.push((it.path.clone(), p.color));
            }
        }
    }
    m
}

impl Marks {
    pub fn dots(&self, path: &Path) -> Vec<[u8; 3]> {
        self.dots
            .iter()
            .filter(|d| d.0 == path)
            .map(|d| d.1)
            .take(4)
            .collect()
    }

    pub fn source(&self, path: &Path) -> Option<&str> {
        let i = self.sessions.iter().position(|(p, ..)| p == path)?;
        self.tips.get(i).map(String::as_str)
    }

    fn hosted(&self, path: &Path) -> bool {
        self.sessions.iter().any(|(p, host, _)| *host && p == path)
    }

    fn shared(&self, path: &Path) -> bool {
        self.sessions
            .iter()
            .any(|(p, _, folder)| p == path || (*folder && path.starts_with(p)))
    }
}

pub fn share_items(
    ui: &mut egui::Ui,
    m: &Marks,
    (path, is_dir): (&Path, bool),
    label: &str,
    out: &mut Vec<Command>,
) {
    if m.off {
        return;
    }
    if m.hosted(path) {
        if ui.button(tr("Stop sharing")).clicked() {
            out.push(Command::Collab(Op::StopPath(path.to_path_buf())));
            ui.close();
        }
    } else if (is_dir || session::shareable(path))
        && !m.shared(path)
        && ui
            .button(label)
            .on_hover_text(if is_dir {
                tr("Share this folder live")
            } else {
                tr("Share this note live")
            })
            .clicked()
    {
        out.push(Command::Collab(if is_dir {
            Op::ShareFolder(path.to_path_buf())
        } else {
            Op::ShareFile(path.to_path_buf())
        }));
        ui.close();
    }
}

pub fn edge_tags(
    ui: &mut egui::Ui,
    spots: &[(u64, &str, Color32, egui::Rect)],
    s: &mut iron_sheets_app_core::scrollsync::PaneScroll,
    area: egui::Rect,
    marks: bool,
) {
    use egui::{Rect, Sense, pos2, vec2};
    let painter = ui.painter_at(area);
    let mut x = [area.right() - 14.0; 2];
    for &(id, name, color, r) in spots {
        if marks && s.content_h > 0.0 {
            let y = area.top() + r.center().y / s.content_h * area.height();
            let mark = Rect::from_center_size(pos2(area.right() - 4.0, y), vec2(7.0, 3.0));
            painter.rect_filled(mark, 1.0, color);
        }
        let up = r.bottom() < s.offset;
        if !up && r.top() <= s.offset + s.viewport_h {
            continue;
        }
        let ink =
            if u32::from(color.r()) * 299 + u32::from(color.g()) * 587 + u32::from(color.b()) * 114
                > 150_000
            {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
        let font = egui::FontId::proportional(12.0);
        let g = painter.layout_no_wrap(name.to_string(), font, ink);
        let size = vec2(g.size().x + 22.0, g.size().y + 4.0);
        let side = usize::from(!up);
        let y = if up {
            area.top() + 4.0
        } else {
            area.bottom() - 4.0 - size.y
        };
        let chip = Rect::from_min_size(pos2(x[side] - size.x, y), size);
        x[side] = chip.left() - 4.0;
        let tip = fill(tr("Show {name}'s caret"), &[("name", name)]);
        let resp = ui
            .interact(chip, ui.scope_id().with(("peer_edge", id)), Sense::click())
            .on_hover_text(tip.clone())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip.clone()));
        painter.rect_filled(chip, 4.0, color);
        let (c, h) = (pos2(chip.left() + 9.0, chip.center().y), 4.0);
        let tri = if up {
            vec![
                pos2(c.x - h, c.y + h / 2.0),
                pos2(c.x + h, c.y + h / 2.0),
                pos2(c.x, c.y - h),
            ]
        } else {
            vec![
                pos2(c.x - h, c.y - h / 2.0),
                pos2(c.x + h, c.y - h / 2.0),
                pos2(c.x, c.y + h),
            ]
        };
        painter.add(egui::Shape::convex_polygon(tri, ink, egui::Stroke::NONE));
        painter.galley(pos2(chip.left() + 17.0, chip.top() + 2.0), g, ink);
        if resp.clicked() {
            s.force = Some((r.center().y - s.viewport_h / 2.0).clamp(0.0, s.max_offset()));
            s.touched = true;
            ui.ctx().request_repaint();
        }
    }
}

pub fn clock(at: u64) -> String {
    i64::try_from(at)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

fn send_on_enter(ui: &egui::Ui, id: egui::Id) -> bool {
    ui.memory(|m| m.has_focus(id))
        && ui.input_mut(|i| {
            !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
        })
}

fn header(ui: &mut egui::Ui, n: &wire::Note) {
    ui.horizontal(|ui| {
        dot(ui, n.color);
        ui.strong(&n.name);
        ui.weak(clock(n.at));
    });
}

const CHAT_GAP: f32 = 6.0;

fn chat_heights(ui: &egui::Ui, s: &Session, width: f32) -> std::sync::Arc<Vec<(u64, f32)>> {
    type Cache = (u32, std::sync::Arc<Vec<(u64, f32)>>);
    let id = egui::Id::NULL.with(("collab_chat_heights", s.id));
    let font = egui::TextStyle::Body.resolve(ui.style());
    let head = ui.spacing().interact_size.y;
    let mut v: Vec<(u64, f32)> = match ui.data(|d| d.get_temp::<Cache>(id)) {
        Some((w, v)) if w == width.to_bits() => (*v).clone(),
        _ => Vec::new(),
    };
    let first = s.chat.front().map_or(0, |m| m.seq);
    v.retain(|(seq, _)| *seq >= first);
    let last = v.last().map_or(0, |l| l.0);
    let painter = ui.painter();
    for m in s.chat.iter().filter(|m| m.seq > last) {
        let g = painter.layout(m.note.text.clone(), font.clone(), Color32::WHITE, width);
        v.push((m.seq, head + g.size().y + CHAT_GAP));
    }
    let v = std::sync::Arc::new(v);
    ui.data_mut(|d| d.insert_temp(id, (width.to_bits(), v.clone())));
    v
}

fn chat_ui(ui: &mut egui::Ui, st: &mut AppState, id: u64, out: &mut Vec<Command>) {
    let Some(s) = st.collab.sessions.iter().find(|s| s.id == id) else {
        return;
    };
    let live = s.conn == Conn::Connected;
    let title = if s.chat.is_empty() {
        tr("Chat").to_string()
    } else {
        fill(tr("Chat ({n})"), &[("n", &s.chat.len().to_string())])
    };
    egui::CollapsingHeader::new(title)
        .id_salt(("collab_chat", id))
        .default_open(true)
        .show(ui, |ui| {
            if s.chat.is_empty() {
                ui.weak(tr("No messages yet"));
            } else {
                chat_list(ui, s);
            }
            let input_id = egui::Id::NULL.with(("collab_chat_input", id));
            let send = send_on_enter(ui, input_id);
            let text = st.collab.chat_input.entry(id).or_default();
            let r = ui.add_enabled(
                live,
                egui::TextEdit::multiline(text)
                    .id(input_id)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text(if live {
                        tr("Message: Enter sends, Shift+Enter starts a new line")
                    } else {
                        tr("Chat opens when someone has joined")
                    }),
            );
            let n = text_size(ui, text);
            let clicked = ui
                .add_enabled(live && n > 0, egui::Button::new(tr("Send")))
                .clicked();
            if (send || clicked) && live && n > 0 && n <= wire::MAX_TEXT {
                out.push(Command::Collab(Op::Chat(id, text.clone())));
                r.request_focus();
            }
        });
}

fn text_size(ui: &mut egui::Ui, text: &str) -> usize {
    let n = wire::clean(text).len();
    if n > wire::MAX_TEXT {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            fill(
                tr("{n} of at most {max} bytes"),
                &[("n", &n.to_string()), ("max", &wire::MAX_TEXT.to_string())],
            ),
        );
    }
    n
}

fn chat_list(ui: &mut egui::Ui, s: &Session) {
    let width = (ui.available_width() - 16.0).max(40.0);
    let heights = chat_heights(ui, s, width);
    let total: f32 = heights.iter().map(|h| h.1).sum();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text_color = ui.visuals().text_color();
    let head = ui.spacing().interact_size.y;
    egui::ScrollArea::vertical()
        .id_salt(("collab_chat_list", s.id))
        .max_height(240.0)
        .stick_to_bottom(true)
        .auto_shrink([false, true])
        .show_viewport(ui, |ui, vp| {
            ui.set_height(total);
            let origin = ui.min_rect().min;
            let mut y = 0.0;
            for (m, &(_, h)) in s.chat.iter().zip(heights.iter()) {
                if y + h < vp.min.y {
                    y += h;
                    continue;
                }
                if y > vp.max.y {
                    break;
                }
                let top = origin + egui::vec2(0.0, y);
                let head_rect = egui::Rect::from_min_size(top, egui::vec2(width, head));
                ui.scope_builder(egui::UiBuilder::new().max_rect(head_rect), |ui| {
                    header(ui, &m.note);
                });
                let g = ui
                    .painter()
                    .layout(m.note.text.clone(), font.clone(), text_color, width);
                let body = egui::Rect::from_min_size(top + egui::vec2(0.0, head), g.size());
                ui.put(body, egui::Label::new(g).selectable(true));
                y += h;
            }
        });
}

fn quote_of(st: &AppState, s: &Session, c: &Comment) -> Option<(String, Option<Command>)> {
    match &c.anchor {
        wire::Anchor::Text(i, ..) => {
            let it = s.items.iter().find(|it| it.id == *i)?;
            let (a, b) = c.range?;
            let text = &st.docs.get(&it.path)?.text;
            let q: String = text.get(a..b)?.chars().take(80).collect();
            let line = c.line?;
            Some((
                fill(
                    tr("{file}, line {line}: {quote}"),
                    &[
                        ("file", &it.rel),
                        ("line", &(line + 1).to_string()),
                        ("quote", &q.replace('\n', " ")),
                    ],
                ),
                Some(Command::OpenPath {
                    path: it.path.clone(),
                    new_tab: false,
                    line: u32::try_from(line).ok(),
                }),
            ))
        }
        wire::Anchor::Pdf(_, rects) => {
            let page = rects.first()?.0 as usize;
            let label = fill(tr("PDF page {page}"), &[("page", &(page + 1).to_string())]);
            #[cfg(feature = "pdf-view")]
            let go = st.tabs.active_path().map(|p| Command::OpenPdf {
                path: p.to_path_buf(),
                page: Some(page),
                selection: None,
                new_tab: false,
            });
            #[cfg(not(feature = "pdf-view"))]
            let go = None;
            Some((label, go))
        }
    }
}

fn shown_here(st: &AppState, s: &Session, c: &Comment) -> bool {
    let Some(path) = st.tabs.active_path() else {
        return false;
    };
    match &c.anchor {
        wire::Anchor::Text(i, ..) => s.item_of(path).is_some_and(|it| it.id == *i),
        wire::Anchor::Pdf(k, _) => st
            .collab
            .pdf_keys
            .get(path)
            .is_some_and(|p| matches!(p, session::PdfKey::Ready(x) if x == k)),
    }
}

fn comments_ui(ui: &mut egui::Ui, st: &mut AppState, id: u64, out: &mut Vec<Command>) {
    let Some(s) = st.collab.sessions.iter().find(|s| s.id == id) else {
        return;
    };
    if s.comments.is_empty() {
        return;
    }
    let focus = st.collab.focus;
    let mut here: Vec<&Comment> = Vec::new();
    for c in &s.comments {
        if focus == Some(c.id) || shown_here(st, s, c) {
            here.push(c);
        }
    }
    let others = s.comments.len() - here.len();
    egui::CollapsingHeader::new(fill(
        tr("Comments ({n})"),
        &[("n", &s.comments.len().to_string())],
    ))
    .id_salt(("collab_comments", id))
    .default_open(true)
    .show(ui, |ui| {
        for c in here {
            comment_ui(ui, st, s, c, out);
        }
        if others > 0 {
            ui.weak(trn(
                "{n} more on other files of this share",
                "{n} more on other files of this share",
                others,
            ));
        }
    });
}

fn comment_ui(ui: &mut egui::Ui, st: &AppState, s: &Session, c: &Comment, out: &mut Vec<Command>) {
    let focused = st.collab.focus == Some(c.id);
    let frame = egui::Frame::group(ui.style()).stroke(if focused {
        egui::Stroke::new(1.5, color32(c.thread[0].color))
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke
    });
    let r = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut thread = c.thread.iter();
        if let Some(first) = thread.next() {
            header(ui, first);
            match quote_of(st, s, c) {
                Some((q, go)) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.weak(q);
                        if let Some(go) = go
                            && ui.small_button(tr("Go to")).clicked()
                        {
                            out.push(go);
                        }
                    });
                }
                None => {
                    ui.weak(tr("(the commented text is not here yet)"));
                }
            }
            if first.text.is_empty() {
                ui.weak(tr("Highlight"));
            } else {
                ui.label(&first.text);
            }
        }
        for n in thread {
            ui.indent(("reply", c.id, n.at, n.from), |ui| {
                header(ui, n);
                ui.label(&n.text);
            });
        }
        ui.horizontal_wrapped(|ui| {
            if !focused && ui.small_button(tr("Reply")).clicked() {
                out.push(Command::Collab(Op::ShowComment(s.id, c.id)));
            }
            if s.may_resolve(c.id, st.collab.me)
                && ui
                    .small_button(tr("Resolve"))
                    .on_hover_text(tr(
                        "Removes the comment for everyone (its author or the host can)",
                    ))
                    .clicked()
            {
                out.push(Command::Collab(Op::Resolve(s.id, c.id)));
            }
        });
    });
    if focused {
        r.response.scroll_to_me(Some(egui::Align::Center));
    }
}

fn reply_field(ui: &mut egui::Ui, st: &mut AppState, out: &mut Vec<Command>) {
    let Some(cid) = st.collab.focus else { return };
    let Some(sid) = st
        .collab
        .sessions
        .iter()
        .find(|s| s.comments.iter().any(|c| c.id == cid))
        .map(|s| s.id)
    else {
        return;
    };
    let id = egui::Id::NULL.with("collab_reply_input");
    let send = send_on_enter(ui, id);
    let text = &mut st.collab.reply_input;
    let mut esc = false;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::multiline(text)
                .id(id)
                .desired_rows(1)
                .desired_width(ui.available_width() - 80.0)
                .hint_text(tr("Reply: Enter sends")),
        );
        let clicked = ui.button(tr("Reply")).clicked();
        if (send || clicked) && !text.trim().is_empty() {
            out.push(Command::Collab(Op::Reply(sid, cid, text.clone())));
        }
        esc = r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
    });
    if esc {
        st.collab.focus = None;
    }
}

fn draft_ui(ui: &mut egui::Ui, st: &mut AppState, out: &mut Vec<Command>) {
    reply_field(ui, st, out);
    let Some(d) = st.collab.draft.as_mut() else {
        return;
    };
    ui.strong(tr("New comment"));
    ui.weak(&d.quote);
    let id = egui::Id::NULL.with("collab_draft_input");
    let send = send_on_enter(ui, id);
    let r = ui.add(
        egui::TextEdit::multiline(&mut d.text)
            .id(id)
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .hint_text(tr("Comment: Enter posts, Shift+Enter starts a new line")),
    );
    if std::mem::take(&mut d.focus) {
        r.request_focus();
    }
    let mut cancel = r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
    let n = text_size(ui, &d.text);
    ui.horizontal_wrapped(|ui| {
        let ready = n > 0 && n <= wire::MAX_TEXT;
        if (ui
            .add_enabled(ready, egui::Button::new(tr("Comment")))
            .clicked()
            || send)
            && ready
        {
            out.push(Command::Collab(Op::PostComment));
        }
        cancel |= ui.button(tr("Cancel")).clicked();
    });
    if cancel {
        out.push(Command::Collab(Op::CancelComment));
    }
    ui.separator();
}

pub fn comment_ranges<'a>(
    c: &'a session::Collab,
    note: &Path,
    doc: &iron_sheets_app_core::docs::Doc,
) -> Vec<(u64, &'a Comment, std::ops::Range<usize>)> {
    use iron_sheets_app_core::editor::selection::{Sel, Selections};
    let Some(s) = session::session_of(c, note) else {
        return Vec::new();
    };
    let Some(item) = s.item_of(note).map(|i| i.id) else {
        return Vec::new();
    };
    s.comments
        .iter()
        .filter(|cm| cm.item() == Some(item))
        .filter_map(|cm| {
            let (a, b) = cm.range?;
            let sel = doc.map_selections(cm.version, &Selections::new(vec![Sel::new(a, b)], 0))?;
            let r = sel.primary().range();
            (!r.is_empty()).then_some((s.id, cm, r))
        })
        .collect()
}

pub fn comment_tip(c: &Comment) -> String {
    let first = &c.thread[0];
    let mut t = if first.text.is_empty() {
        fill(tr("Highlight by {name}"), &[("name", &first.name)])
    } else {
        format!("{}: {}", first.name, first.text)
    };
    if c.thread.len() > 1 {
        t.push('\n');
        t.push_str(&trn("{n} reply", "{n} replies", c.thread.len() - 1));
    }
    t.push('\n');
    t.push_str(tr("Click to open the comment"));
    t
}

pub fn margin_marker(
    ui: &egui::Ui,
    id: egui::Id,
    at: egui::Pos2,
    color: Color32,
    tip: &str,
) -> Option<bool> {
    let rect = egui::Rect::from_min_size(at, egui::vec2(10.0, 9.0));
    if !ui.clip_rect().intersects(rect) {
        return None;
    }
    let p = ui.painter();
    p.rect_filled(rect, 2.0, color);
    p.add(egui::Shape::convex_polygon(
        vec![
            rect.left_bottom(),
            rect.left_bottom() + egui::vec2(4.0, 0.0),
            rect.left_bottom() + egui::vec2(0.0, 3.0),
        ],
        color,
        egui::Stroke::NONE,
    ));
    let r = ui.interact(rect.expand(2.0), id, egui::Sense::click());
    let clicked = r.clicked();
    r.on_hover_text(tip);
    Some(clicked)
}

pub fn badge(painter: &egui::Painter, rect: egui::Rect, n: usize) {
    if n == 0 {
        return;
    }
    let c = rect.right_top() + egui::vec2(-6.0, 6.0);
    painter.circle_filled(c, 6.5, Color32::from_rgb(220, 50, 50));
    painter.text(
        c,
        egui::Align2::CENTER_CENTER,
        if n > 9 {
            "9+".to_string()
        } else {
            n.to_string()
        },
        egui::FontId::proportional(9.0),
        Color32::WHITE,
    );
}

pub fn unread_tip(st: &AppState) -> Option<String> {
    let n = st.collab.unread();
    (n > 0).then(|| trn("{n} unread message", "{n} unread messages", n))
}

#[derive(Default)]
pub struct PdfCollab {
    pub path: std::path::PathBuf,
    pub marks: std::sync::Arc<[PdfMark]>,
    pub can: bool,
    pub out: Vec<Command>,
}

pub struct PdfMark {
    pub session: u64,
    pub id: u64,
    pub page: usize,
    pub rect: [f32; 4],
    pub color: [u8; 3],
    pub highlight: bool,
    pub first: bool,
    pub tip: std::sync::Arc<str>,
}

type MarksKey = ([u8; 32], Vec<(u64, u64)>);
pub type PdfMarksCache =
    rustc_hash::FxHashMap<std::path::PathBuf, (MarksKey, std::sync::Arc<[PdfMark]>)>;

pub fn pdf_collab(st: &mut AppState, path: &Path, cache: &mut PdfMarksCache) -> PdfCollab {
    if st.collab.sessions.is_empty() {
        cache.clear();
        return PdfCollab::default();
    }
    let waker = st.waker.clone();
    let marks = match session::pdf_key(&mut st.collab, path, &waker) {
        Some(k) => {
            let key: MarksKey = (
                k,
                st.collab
                    .sessions
                    .iter()
                    .map(|s| (s.id, s.comments_gen))
                    .collect(),
            );
            match cache.get(path).filter(|(have, _)| *have == key) {
                Some((_, m)) => m.clone(),
                None => {
                    let m = build_marks(&st.collab, &k);
                    cache.insert(path.to_path_buf(), (key, m.clone()));
                    m
                }
            }
        }
        None => std::sync::Arc::from([]),
    };
    PdfCollab {
        path: path.to_path_buf(),
        marks,
        can: session::pdf_session(&st.collab, path).is_some(),
        out: Vec::new(),
    }
}

fn build_marks(c: &session::Collab, k: &[u8; 32]) -> std::sync::Arc<[PdfMark]> {
    let mut marks = Vec::new();
    for (s, cm) in session::pdf_comments(c, k) {
        let wire::Anchor::Pdf(_, rects) = &cm.anchor else {
            continue;
        };
        let tip: std::sync::Arc<str> = comment_tip(cm).into();
        for (i, (page, rect)) in rects.iter().enumerate() {
            marks.push(PdfMark {
                session: s.id,
                id: cm.id,
                page: *page as usize,
                rect: *rect,
                color: cm.thread[0].color,
                highlight: cm.thread[0].text.is_empty(),
                first: i == 0,
                tip: tip.clone(),
            });
        }
    }
    marks.into()
}

#[cfg(feature = "pdf-view")]
pub fn pdf_rects(
    sel: crate::pdf::text::TextSelection,
    text_of: impl Fn(usize) -> Option<std::sync::Arc<crate::pdf::text::PageText>>,
) -> wire::Rects {
    let (a, b) = sel.ordered();
    let mut out = Vec::new();
    for page in a.page_idx..=b.page_idx {
        let Some(pt) = text_of(page) else { continue };
        let Some(range) = sel.page_char_range(page, pt.chars.len()) else {
            continue;
        };
        for r in pt.rects_for_char_range(range) {
            out.push((page as u32, r));
        }
    }
    out.truncate(wire::MAX_RECTS);
    out
}

#[cfg(feature = "pdf-view")]
fn active_pdf_rects(st: &AppState) -> Option<(std::path::PathBuf, wire::Rects)> {
    let t = st.tabs.active_tab()?;
    let sel = st
        .ui
        .pdf_preview
        .tab_selection(t.id)
        .filter(|s| !s.is_empty())?;
    let rects = pdf_rects(sel, |p| st.ui.pdf_preview.page_text(&t.path, p));
    (!rects.is_empty()).then(|| (t.path.clone(), rects))
}
