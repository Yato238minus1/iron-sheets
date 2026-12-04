//! Report section 3.2 - immediate feedback + optimistic UI with rollback.

use eframe::egui;

use crate::net::{Net, Tag};
use crate::skel;
use crate::theme;
use crate::toasts::{Kind, Toasts};

pub struct LikeItem {
    pub post: crate::demo_data::Post,
    pub liked: bool,
    /// Some((request id, previous count, previous liked)) while reconciling.
    pub pending: Option<(u64, u32, bool)>,
}

pub struct Msg {
    pub id: u64,
    pub text: String,
    pub req: Option<u64>,
    pub sent_at: Option<f64>,
    pub failed: bool,
}

#[derive(Default)]
pub struct OptimisticTab {
    pub items: Vec<LikeItem>,
    pub fail_next: bool,
    pub draft: String,
    pub msgs: Vec<Msg>,
    pub next_msg: u64,
}

impl OptimisticTab {
    pub fn any_pending(&self) -> bool {
        self.items.iter().any(|i| i.pending.is_some())
            || self.msgs.iter().any(|m| m.req.is_some())
    }

    pub fn on_like_done(
        &mut self,
        idx: usize,
        req: u64,
        ok: bool,
        now: f64,
        toasts: &mut Toasts,
    ) {
        if let Some(item) = self.items.get_mut(idx) {
            // The rollback payload lives in `pending` - it was captured on click.
            if let Some((pending_req, prev, prev_liked)) = item.pending {
                if pending_req == req {
                    item.pending = None;
                    if ok {
                        // Server truth matched the optimistic bump - nothing to repaint.
                        toasts.push(now, Kind::Success, "Like reconciled with server");
                    } else {
                        // Rollback is the pattern: restore previous state, explain it.
                        item.post.likes = prev;
                        item.liked = prev_liked;
                        toasts.push(now, Kind::Error, "Like failed - rolled back (tap again to retry)");
                    }
                }
            }
        }
    }

    pub fn on_msg_done(&mut self, msg: u64, ok: bool, now: f64, toasts: &mut Toasts) {
        if let Some(m) = self.msgs.iter_mut().find(|m| m.id == msg) {
            if m.req.is_some() {
                m.req = None;
                if ok {
                    m.sent_at = Some(now);
                    toasts.push(now, Kind::Success, "Message acknowledged by server");
                } else {
                    m.failed = true;
                    toasts.push(now, Kind::Error, "Message rejected - tap retry to send again");
                }
            }
        }
    }
}

pub fn draw(
    ui: &mut egui::Ui,
    me: &mut OptimisticTab,
    net: &mut Net,
    _toasts: &mut Toasts,
    now: f64,
) {
    skel::section(
        ui,
        "3.2 Immediate feedback + optimistic UI",
        "The like count changes on the frame you click - the network cannot make it feel \
         slow because the UI never waits for it. The discipline is in the exit: reconcile \
         on success, roll back visibly on failure, retry on demand.",
    );

    if me.items.is_empty() {
        me.items = crate::demo_data::generate_feed(0x51CE, 0)
            .into_iter()
            .take(4)
            .map(|post| LikeItem { post, liked: false, pending: None })
            .collect();
    }

    ui.horizontal(|ui| {
        ui.toggle_value(&mut me.fail_next, "fail next write");
        skel::hint(ui, "forces the next like to fail so you can watch the rollback path");
    });

    ui.add_space(4.0);
    for (idx, item) in me.items.iter_mut().enumerate() {
        let pending_like = item.pending.is_some();
        ui.horizontal(|ui| {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::click());
            let fill = if pending_like {
                theme::ICON
            } else if item.liked {
                theme::ACCENT_2
            } else {
                theme::CARD
            };
            ui.painter().circle_filled(rect.center(), 16.0, fill);
            // A tiny painted heart (two circles + triangle) - no widget needed.
            let p = ui.painter();
            let c = if item.liked || pending_like {
                egui::Color32::WHITE
            } else {
                theme::MUTED
            };
            let (x, y) = (rect.center().x, rect.center().y - 1.0);
            p.circle_filled(egui::Pos2::new(x - 4.0, y - 3.0), 4.5, c);
            p.circle_filled(egui::Pos2::new(x + 4.0, y - 3.0), 4.5, c);
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::Pos2::new(x - 8.0, y - 1.0),
                    egui::Pos2::new(x + 8.0, y - 1.0),
                    egui::Pos2::new(x, y + 9.0),
                ],
                c,
                egui::Stroke::NONE,
            ));
            if resp.clicked() {
                // 1. Optimistic local mutation - applied on this very frame.
                let (prev, prev_liked) = (item.post.likes, item.liked);
                item.liked = !item.liked;
                item.post.likes = if item.liked { prev + 1 } else { prev.saturating_sub(1) };
                // 2. Fire the write; the req id doubles as the idempotency key.
                let id = net.spawn(now, Tag::Like { idx, prev });
                item.pending = Some((id, prev, prev_liked));
            }
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(&item.post.author).strong());
                ui.label(
                    egui::RichText::new(&item.post.body)
                        .size(12.0)
                        .color(theme::MUTED),
                );
                ui.horizontal(|ui| {
                    ui.label(format!("{} likes", item.post.likes));
                    if pending_like {
                        ui.spinner();
                        theme::badge(ui, "reconciling", theme::ICON);
                    }
                });
            });
        });
        ui.separator();
    }

    ui.add_space(8.0);
    skel::section(ui, "Messages: optimistic send, offline-safe", "");

    ui.horizontal(|ui| {
        let mut send_clicked = false;
        let field = ui.add(
            egui::TextEdit::singleline(&mut me.draft)
                .hint_text("type a message - it appears instantly")
                .desired_width(ui.available_width() - 90.0),
        );
        if ui.button("Send").clicked() {
            send_clicked = true;
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            send_clicked = true;
        }
        if send_clicked && !me.draft.trim().is_empty() {
            me.next_msg += 1;
            let id = me.next_msg;
            me.msgs.push(Msg {
                id,
                text: me.draft.drain(..).collect(),
                req: Some(net.spawn(now, Tag::Send { msg: id })),
                sent_at: None,
                failed: false,
            });
        }
    });

    for m in me.msgs.iter_mut() {
        ui.horizontal(|ui| {
            match (m.req.is_some(), m.failed) {
                (true, _) => {
                    skel::dot(ui, theme::WARN);
                    skel::hint(
                        ui,
                        if net.offline {
                            "queued (offline) - will send when online"
                        } else {
                            "sending..."
                        },
                    );
                }
                (false, false) => {
                    skel::dot(ui, theme::OK);
                    skel::hint(ui, "sent");
                }
                (false, true) => {
                    skel::dot(ui, theme::ACCENT_2);
                    skel::hint(ui, "failed");
                }
            }
            ui.label(&m.text);
            if m.failed && m.req.is_none() {
                if ui.small_button("retry").clicked() {
                    // Retry reuses the same message id: idempotent on the server.
                    m.failed = false;
                    m.req = Some(net.spawn(now, Tag::Send { msg: m.id }));
                }
            }
        });
    }

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.strong("egui notes");
        skel::mono(ui, "like : mutate state on click -> net.spawn(Like{idx, prev}) -> rollback in on_like_done");
        skel::mono(ui, "send : msgs.push(Pending) -> req id routes the ack back to this row");
        skel::mono(ui, "offline: writes are held inside Net (outbox) and resume on reconnect");
        ui.label(
            egui::RichText::new("In production the request id doubles as the idempotency \
                key, so a retried write can never double-apply.")
                .small()
                .color(theme::MUTED),
        );
    });
}
