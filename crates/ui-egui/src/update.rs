use crate::command::Command;
use crate::state::AppState;
use egui::{Ui, pos2};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::update::{Op, Phase};

pub fn notice(ui: &Ui, state: &AppState, out: &mut Vec<Command>) {
    let u = &state.update;
    if !u.visible {
        return;
    }
    let version = u.release.as_ref().map_or("", |r| r.version.as_str());
    let retry = if u.release.is_some() {
        Op::Install
    } else {
        Op::Check
    };
    let (text, actions): (String, Vec<(&str, Op)>) = match &u.phase {
        Phase::Idle => return,
        Phase::Checking => (tr("Checking for updates…").into(), vec![]),
        Phase::Available => (
            fill(tr("Update available: {version}"), &[("version", version)]),
            vec![
                if u.installable {
                    (tr("Download & install"), Op::Install)
                } else {
                    (tr("Open release page"), Op::Install)
                },
                (tr("Release notes"), Op::Notes),
                (tr("Later"), Op::Later),
            ],
        ),
        Phase::Downloading(p) => (
            fill(
                tr("Downloading update {version}: {percent}%"),
                &[("version", version), ("percent", &p.to_string())],
            ),
            vec![],
        ),
        Phase::Ready(_) => (
            fill(tr("Update {version} is installed"), &[("version", version)]),
            vec![(tr("Restart now"), Op::Restart), (tr("Later"), Op::Later)],
        ),
        Phase::Failed(e) => (
            fill(tr("Update failed: {error}"), &[("error", e)]),
            vec![(tr("Retry"), retry), (tr("Later"), Op::Later)],
        ),
    };
    let ctx = ui.ctx();
    egui::Area::new(egui::Id::NULL.with("update_notice"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(ui.max_rect().right() - 8.0, ui.max_rect().top() - 8.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(text);
                    for (label, op) in actions {
                        if ui.button(label).clicked() {
                            out.push(Command::Update(op));
                        }
                    }
                    if crate::statusbar::close_toast(ui) {
                        out.push(Command::Update(Op::Later));
                    }
                });
            });
        });
}
