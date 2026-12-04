//! Report section 3.6 - offline-first notes with an outbox.
//!
//! Notes render instantly from local state; the write is held inside
//! `net::Net` while offline (the outbox) and drains automatically on
//! reconnect. Reads while offline fail honestly - no fake progress.

use eframe::egui;

use crate::net::{Net, Tag};
use crate::skel;
use crate::theme;
use crate::toasts::{Kind, Toasts};

pub struct Note {
    pub idx: usize,
    pub text: String,
    /// Outbox binding: the held request id while queued / sending.
    pub req: Option<u64>,
    pub sent_at: Option<f64>,
    pub failed: bool,
}

#[derive(Default)]
pub struct OfflineTab {
    pub notes: Vec<Note>,
    pub draft: String,
    pub next: usize,
}

impl OfflineTab {
    pub fn any_pending(&self) -> bool {
        self.notes.iter().any(|n| n.req.is_some())
    }

    pub fn on_note_done(&mut self, idx: usize, ok: bool, now: f64, toasts: &mut Toasts) {
        if let Some(n) = self.notes.iter_mut().find(|n| n.idx == idx) {
            if n.req.is_some() {
                n.req = None;
                if ok {
                    n.sent_at = Some(now);
                    toasts.push(now, Kind::Success, "Note synced with server");
                } else {
                    n.failed = true;
                    toasts.push(now, Kind::Error, "Note sync failed - tap retry");
                }
            }
        }
    }
}

pub fn draw(
    ui: &mut egui::Ui,
    me: &mut OfflineTab,
    net: &mut Net,
    _toasts: &mut Toasts,
    now: f64,
) {
    skel::section(
        ui,
        "3.6 Offline-first (outbox pattern)",
        "The app reads and writes only against local state. Writes spawned offline are held \
         in the outbox and drain when connectivity returns - the UI acknowledged them the \
         moment you pressed the button. Flip 'offline' in the simulator bar and keep working.",
    );

    ui.horizontal(|ui| {
        ui.toggle_value(&mut net.offline, "offline (same toggle as the simulator bar)");
        let queued = me.notes.iter().filter(|n| n.req.is_some()).count();
        if net.offline {
            theme::badge(ui, &format!("outbox: {} queued", queued), theme::WARN);
        } else if queued > 0 {
            ui.spinner();
            theme::badge(ui, &format!("draining: {}", queued), theme::ICON);
        } else {
            theme::badge(ui, "synced", theme::OK);
        }
    });

    ui.horizontal(|ui| {
        let mut add = false;
        let field = ui.add(
            egui::TextEdit::singleline(&mut me.draft)
                .hint_text("write a note - it is captured locally, acknowledged instantly")
                .desired_width(ui.available_width() - 110.0),
        );
        if ui.button("Add note").clicked() {
            add = true;
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            add = true;
        }
        if add && !me.draft.trim().is_empty() {
            let idx = me.next;
            me.next += 1;
            // Local write first (source of truth), then attempt the sync.
            me.notes.push(Note {
                idx,
                text: me.draft.drain(..).collect(),
                req: Some(net.spawn(now, Tag::Note { idx })),
                sent_at: None,
                failed: false,
            });
        }
    });

    ui.add_space(4.0);
    for n in me.notes.iter_mut() {
        ui.horizontal(|ui| {
            match (n.req.is_some(), n.failed) {
                (true, _) => {
                    skel::dot(ui, theme::WARN);
                    skel::hint(
                        ui,
                        if net.offline {
                            "queued - will send when online"
                        } else {
                            "syncing..."
                        },
                    );
                }
                (false, false) => {
                    skel::dot(ui, theme::OK);
                    skel::hint(ui, "synced");
                }
                (false, true) => {
                    skel::dot(ui, theme::ACCENT_2);
                    skel::hint(ui, "sync failed");
                }
            }
            ui.label(&n.text);
            if n.failed && n.req.is_none() {
                if ui.small_button("retry").clicked() {
                    n.failed = false;
                    n.req = Some(net.spawn(now, Tag::Note { idx: n.idx }));
                }
            }
        });
    }
    if me.notes.is_empty() {
        skel::hint(ui, "no notes yet - go offline first, then write one and watch the badge");
    }

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.strong("egui notes");
        skel::mono(ui, "local DB is source of truth: notes live in OfflineTab, server is eventual");
        skel::mono(ui, "outbox: Net::spawn() while offline pushes into held[]; poll() drains on reconnect");
        skel::mono(ui, "honest reads: GETs fail instantly offline - no fake progress bars");
        skel::mono(ui, "conflicts: for this demo last-write-wins; real apps need a policy per entity");
        ui.label(
            egui::RichText::new("Production mapping: WatermelonDB/Realm/op-sqlite + queue \
                table (React Native), drift/Isar + workmanager (Flutter), service workers + \
                IndexedDB (web). The UI code above stays identical.")
                .small()
                .color(theme::MUTED),
        );
    });
}
