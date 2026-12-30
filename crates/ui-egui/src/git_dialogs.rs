use crate::command::Command;
use crate::sidebar::outline::reveal;
use crate::state::AppState;
use egui::{Align2, Key, Modifiers, Sense, WidgetInfo, pos2, vec2};
use iron_sheets_app_core::git::{
    Branch, Commit, GitDialog, GitModule, RemoteInfo, Stash, remote_name_error, remote_url_error,
};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::fuzzy::fuzzy_rank;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ROW_H: f32 = 24.0;
const LIST_H: f32 = 288.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PRow {
    Create(String),
    Branch(usize),
}

pub(crate) fn picker_rows(list: &[Branch], query: &str) -> Vec<PRow> {
    let q = query.trim();
    let mut rows: Vec<PRow> = if q.is_empty() {
        let mut v: Vec<usize> = (0..list.len()).collect();
        v.sort_by_key(|&i| !list[i].current);
        v.into_iter().map(PRow::Branch).collect()
    } else {
        fuzzy_rank(
            q,
            list.iter().enumerate().map(|(i, b)| (i, b.name.as_str())),
            200,
        )
        .into_iter()
        .map(|(i, _)| PRow::Branch(i))
        .collect()
    };
    if !q.is_empty() && !list.iter().any(|b| b.name == q) {
        rows.push(PRow::Create(q.to_string()));
    }
    rows
}

struct Picker {
    root: PathBuf,
    query: String,
    sel: usize,
    focus: bool,
    scroll_y: f32,
    scroll_to: Option<f32>,
    error: Option<String>,
}

struct Remotes {
    root: PathBuf,
    name: String,
    url: String,
    rename: Option<(String, String)>,
    base_serial: u64,
    seen_serial: u64,
    focus: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SRow {
    Stash(usize),
    Save,
}

pub(crate) fn stash_rows(list: &[Stash], query: &str) -> Vec<SRow> {
    let q = query.trim();
    let mut rows: Vec<SRow> = if q.is_empty() {
        (0..list.len()).map(SRow::Stash).collect()
    } else {
        fuzzy_rank(
            q,
            list.iter()
                .enumerate()
                .map(|(i, s)| (i, s.message.as_str())),
            200,
        )
        .into_iter()
        .map(|(i, _)| SRow::Stash(i))
        .collect()
    };
    rows.push(SRow::Save);
    rows
}

struct Stashes {
    root: PathBuf,
    query: String,
    untracked: bool,
    sel: usize,
    focus: bool,
    scroll_y: f32,
    scroll_to: Option<f32>,
}

struct History {
    path: PathBuf,
    sel: usize,
    scroll_y: f32,
    scroll_to: Option<f32>,
    open: Option<String>,
    lines: Option<(String, Vec<(usize, usize)>)>,
}

#[derive(Default)]
pub struct GitDialogs {
    picker: Option<Picker>,
    remotes: Option<Remotes>,
    stashes: Option<Stashes>,
    history: Option<History>,
}

fn repo_name(root: &Path) -> String {
    root.file_name().map_or_else(
        || root.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn named_button(
    ui: &mut egui::Ui,
    icon: crate::icons::Icon,
    name: String,
    enabled: bool,
) -> egui::Response {
    let r = ui
        .add_enabled_ui(enabled, |ui| {
            crate::icons::icon_button(ui, icon, &name).on_hover_text(&name)
        })
        .inner;
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, name.clone()));
    r
}

impl GitDialogs {
    pub fn show(&mut self, ctx: &egui::Context, state: &mut AppState) {
        if let Some(d) = GitModule::of_mut(state).and_then(GitModule::take_dialog) {
            match d {
                GitDialog::Branches(root) => {
                    self.picker = Some(Picker {
                        root,
                        query: String::new(),
                        sel: 0,
                        focus: true,
                        scroll_y: 0.0,
                        scroll_to: None,
                        error: None,
                    });
                }
                GitDialog::Stashes(root) => {
                    self.stashes = Some(Stashes {
                        root,
                        query: String::new(),
                        untracked: false,
                        sel: 0,
                        focus: true,
                        scroll_y: 0.0,
                        scroll_to: None,
                    });
                }
                GitDialog::History(path) => {
                    self.history = Some(History {
                        path,
                        sel: 0,
                        scroll_y: 0.0,
                        scroll_to: None,
                        open: None,
                        lines: None,
                    });
                }
                GitDialog::Remotes(root) => {
                    let serial = GitModule::of(state)
                        .and_then(|g| g.last_outcome())
                        .map_or(0, |o| o.serial);
                    self.remotes = Some(Remotes {
                        root,
                        name: String::new(),
                        url: String::new(),
                        rename: None,
                        base_serial: serial,
                        seen_serial: serial,
                        focus: true,
                    });
                }
            }
        }
        if let Some(mut p) = self.picker.take() {
            if show_picker(&mut p, ctx, state) {
                self.picker = Some(p);
            }
        }
        if let Some(mut r) = self.remotes.take() {
            if show_remotes(&mut r, ctx, state) {
                self.remotes = Some(r);
            }
        }
        if let Some(mut d) = self.stashes.take() {
            if show_stashes(&mut d, ctx, state) {
                self.stashes = Some(d);
            }
        }
        if let Some(mut d) = self.history.take() {
            if show_history(&mut d, ctx, state) {
                self.history = Some(d);
            }
        }
    }

    pub fn is_open(&self) -> bool {
        self.picker.is_some()
            || self.remotes.is_some()
            || self.stashes.is_some()
            || self.history.is_some()
    }
}

fn show_picker(p: &mut Picker, ctx: &egui::Context, state: &mut AppState) -> bool {
    let list = GitModule::of(state).and_then(|g| g.branches(&p.root));
    let items: &[Branch] = match &list {
        Some(Ok(l)) => l,
        _ => &[],
    };
    let rows = picker_rows(items, &p.query);
    let current = items.iter().find(|b| b.current).map(|b| b.name.clone());
    p.sel = p.sel.min(rows.len().saturating_sub(1));
    let screen_h = ctx.content_rect().height();
    let top_gap = 70.0_f32.min(screen_h * 0.1);
    let list_h = LIST_H.min((screen_h - top_gap - 100.0).max(ROW_H * 2.0));

    let (mut enter, mut delete) = (false, false);
    if state.dialogs.current.is_none() {
        let before = p.sel;
        ctx.input_mut(|i| {
            enter = i.consume_key(Modifiers::NONE, Key::Enter);
            delete = i.consume_key(Modifiers::ALT, Key::Delete);
            let last = rows.len().saturating_sub(1);
            for (key, to) in [
                (Key::ArrowDown, (p.sel + 1).min(last)),
                (Key::ArrowUp, p.sel.saturating_sub(1)),
                (Key::PageDown, (p.sel + 8).min(last)),
                (Key::PageUp, p.sel.saturating_sub(8)),
                (Key::Home, 0),
                (Key::End, last),
            ] {
                if i.consume_key(Modifiers::NONE, key) {
                    p.sel = to;
                }
            }
        });
        if p.sel != before {
            let gap = ctx.global_style().spacing.item_spacing.y;
            p.scroll_to = reveal(p.sel, ROW_H, gap, p.scroll_y, list_h).or(p.scroll_to);
        }
    }

    let id = egui::Id::NULL.with("iron_sheets_git_branches");
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, top_gap));
    let mut clicked: Option<(usize, bool)> = None;
    let resp = egui::Modal::new(id).area(area).show(ctx, |ui| {
        ui.set_width(520.0_f32.min((ctx.content_rect().width() - 40.0).max(120.0)));
        let hint = fill(
            tr("Switch branch of {repo}, or type a new branch name"),
            &[("repo", &repo_name(&p.root))],
        );
        let r = ui.add(
            egui::TextEdit::singleline(&mut p.query)
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(6, 6)),
        );
        crate::theme::name_field(&r, tr("Branch"));
        if std::mem::take(&mut p.focus) {
            r.request_focus();
        }
        if r.changed() {
            p.sel = 0;
            p.scroll_to = Some(0.0);
            p.error = None;
        }
        ui.add_space(4.0);
        match &list {
            None => {
                ui.weak(tr("Loading branches..."));
                return;
            }
            Some(Err(e)) => {
                ui.colored_label(ui.visuals().error_fg_color, e.as_str());
                return;
            }
            Some(Ok(l)) if l.is_empty() && p.query.trim().is_empty() => {
                ui.weak(tr(
                    "No branches yet: commit first, then branches appear here.",
                ));
                return;
            }
            Some(Ok(_)) => {}
        }
        if let Some(e) = &p.error {
            ui.colored_label(ui.visuals().error_fg_color, e.as_str());
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt("git_branch_list")
            .max_height(list_h)
            .auto_shrink([false, true]);
        if let Some(y) = p.scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let sel = p.sel;
        let out = area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
            for i in range {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let label = match &rows[i] {
                    PRow::Create(n) => fill(tr("Create branch {name}"), &[("name", n)]),
                    PRow::Branch(b) => items[*b].name.clone(),
                };
                resp.widget_info(|| {
                    WidgetInfo::selected(egui::Role::Button, true, i == sel, &label)
                });
                if i == sel {
                    crate::theme::active_row(&resp, Some(r.id));
                }
                crate::theme::focus_ring(ui, rect, &resp);
                if i == sel {
                    ui.painter()
                        .rect_filled(rect, 3.0, crate::theme::selected_bg(ui.visuals()));
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                let font = egui::TextStyle::Body.resolve(ui.style());
                let kind = if i == sel {
                    crate::theme::RowKind::Active
                } else {
                    crate::theme::RowKind::Normal
                };
                let col = crate::theme::row_text_color(ui.visuals(), kind, resp.hovered());
                let weak = ui.visuals().weak_text_color();
                let painter = ui.painter().with_clip_rect(rect);
                match &rows[i] {
                    PRow::Create(n) => {
                        let label = match current.as_deref() {
                            Some(c) => fill(
                                tr("Create branch {name} from {current}"),
                                &[("name", n), ("current", c)],
                            ),
                            None => fill(tr("Create branch {name}"), &[("name", n)]),
                        };
                        painter.text(
                            pos2(rect.left() + 8.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            font,
                            col,
                        );
                    }
                    PRow::Branch(b) => {
                        let br = &items[*b];
                        let name_w = painter
                            .text(
                                pos2(rect.left() + 8.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                &br.name,
                                font.clone(),
                                col,
                            )
                            .width();
                        let mut x = rect.left() + 16.0 + name_w;
                        if br.current {
                            x += painter
                                .text(
                                    pos2(x, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    "current",
                                    font,
                                    ui.visuals().selection.stroke.color,
                                )
                                .width()
                                + 8.0;
                        }
                        painter.text(
                            pos2(x, rect.center().y),
                            Align2::LEFT_CENTER,
                            &br.subject,
                            egui::TextStyle::Small.resolve(ui.style()),
                            weak,
                        );
                        if !br.current && (resp.hovered() || i == sel) {
                            let btn = egui::Rect::from_min_size(
                                pos2(rect.right() - ROW_H, rect.top()),
                                vec2(ROW_H, ROW_H),
                            );
                            let b_resp = ui.interact(btn, resp.id.with("del"), Sense::click());
                            b_resp.widget_info(|| {
                                WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    fill(tr("Delete branch {name}"), &[("name", &br.name)]),
                                )
                            });
                            painter.rect_filled(
                                btn.shrink(2.0),
                                3.0,
                                if b_resp.hovered() {
                                    ui.visuals().widgets.hovered.bg_fill
                                } else {
                                    ui.visuals().widgets.inactive.weak_bg_fill
                                },
                            );
                            crate::icons::paint(
                                &painter,
                                btn,
                                crate::icons::Icon::Trash,
                                ui.visuals().error_fg_color,
                            );
                            if b_resp.clicked() {
                                clicked = Some((i, true));
                                continue;
                            }
                        }
                    }
                }
                if resp.clicked() {
                    clicked = Some((i, false));
                }
            }
        });
        p.scroll_y = out.state.clamped_offset().y;
        ui.add_space(2.0);
        ui.weak(tr(
            "Enter: switch or create   Alt+Delete: delete a merged branch   Esc: close",
        ));
    });

    let act = clicked
        .or_else(|| (enter && !rows.is_empty()).then_some((p.sel, false)))
        .or_else(|| (delete && !rows.is_empty()).then_some((p.sel, true)));
    let Some((i, del)) = act else {
        return !resp.should_close();
    };
    match (&rows[i], del) {
        (PRow::Create(n), false) => state.commands.push(Command::Module {
            id: "git.branch_new",
            path: p.root.clone(),
            arg: String::from(n),
        }),
        (PRow::Branch(b), false) if !items[*b].current => state.commands.push(Command::Module {
            id: "git.switch",
            path: p.root.clone(),
            arg: String::from(&items[*b].name),
        }),
        (PRow::Branch(b), true) if items[*b].current => {
            p.error = Some(
                tr("The current branch cannot be deleted: switch to another one first").into(),
            );
            p.sel = i;
            return true;
        }
        (PRow::Branch(b), true) => {
            let name = items[*b].name.clone();
            let msg = fill(
                tr(
                    "Delete the branch {name}? Only a fully merged branch can be deleted (git branch -d); git says no otherwise.",
                ),
                &[("name", &name)],
            );
            state.dialogs.confirm_safe(
                tr("Delete branch"),
                msg,
                tr("Delete"),
                vec![Command::Module {
                    id: "git.branch_delete",
                    path: p.root.clone(),
                    arg: name,
                }],
            );
            p.sel = i;
            return true;
        }
        _ => {}
    }
    false
}

fn show_remotes(r: &mut Remotes, ctx: &egui::Context, state: &mut AppState) -> bool {
    let list: Option<Result<Arc<[RemoteInfo]>, String>> =
        GitModule::of(state).and_then(|g| g.remote_list(&r.root));
    let (busy, last) = GitModule::of(state).map_or((None, None), |g| {
        (g.busy(&r.root), g.last_outcome().cloned())
    });
    if let Some(o) = last.as_ref().filter(|o| o.serial > r.seen_serial) {
        r.seen_serial = o.serial;
        if o.result.is_ok() {
            match o.op {
                "Add remote" => (r.name, r.url) = (String::new(), String::new()),
                "Rename remote" => r.rename = None,
                _ => {}
            }
        }
    }
    let note = last.filter(|o| {
        o.serial > r.base_serial
            && matches!(
                o.op,
                "Add remote" | "Remove remote" | "Rename remote" | "Fetch"
            )
    });
    let id = egui::Id::NULL.with("iron_sheets_git_remotes");
    let mut out: Vec<Command> = Vec::new();
    let mut close = false;
    let resp = egui::Modal::new(id).show(ctx, |ui| {
        let room = ctx.content_rect().height();
        ui.set_max_height(room);
        ui.set_width(560.0_f32.min((ctx.content_rect().width() - 40.0).max(160.0)));
        ui.heading(fill(tr("Remotes of {repo}"), &[("repo", &repo_name(&r.root))]));
        ui.add_space(4.0);
        let fetching = busy == Some("Fetch");
        crate::dialogs::scrolled(ui, room, |ui| {
        match &list {
            None => {
                ui.weak(tr("Loading remotes..."));
            }
            Some(Err(e)) => {
                ui.colored_label(ui.visuals().error_fg_color, e.as_str());
            }
            Some(Ok(l)) if l.is_empty() => {
                ui.weak(tr("No remotes yet. Add one below."));
            }
            Some(Ok(l)) => {
                let row_h = ui.spacing().interact_size.y;
                let url_w = (ui.available_width() - 200.0).clamp(40.0, 220.0);
                egui::ScrollArea::vertical().id_salt("git_remote_list").max_height(row_h * 6.0 + 20.0).auto_shrink([false, true]).show_rows(
                    ui,
                    row_h,
                    l.len(),
                    |ui, range| {
                        for i in range {
                            let rm = &l[i];
                            ui.horizontal(|ui| {
                                ui.add_sized([90.0, row_h], egui::Label::new(egui::RichText::new(&rm.name).strong()).truncate());
                                ui.add_sized([url_w, row_h], egui::Label::new(egui::RichText::new(&rm.url).weak()).truncate()).on_hover_text(&rm.url);
                                if named_button(ui, crate::icons::Icon::Fetch, fill(tr("Fetch {name}"), &[("name", &rm.name)]), !fetching && busy.is_none()).clicked() {
                                    out.push(Command::Module { id: "git.fetch", path: r.root.clone(), arg: String::from(&rm.name) });
                                }
                                if named_button(ui, crate::icons::Icon::Edit, fill(tr("Rename remote {name}"), &[("name", &rm.name)]), busy.is_none()).clicked() {
                                    r.rename = Some((rm.name.clone(), rm.name.clone()));
                                }
                                if named_button(ui, crate::icons::Icon::Trash, fill(tr("Remove remote {name}"), &[("name", &rm.name)]), busy.is_none()).clicked() {
                                    let msg = fill(
                                        tr("Remove the remote {name}? Its remote-tracking branches are deleted from this repository; the server is not touched."),
                                        &[("name", &rm.name)],
                                    );
                                    state.dialogs.confirm_safe(
                                        tr("Remove remote"),
                                        msg,
                                        tr("Remove"),
                                        vec![Command::Module { id: "git.remote_remove", path: r.root.clone(), arg: String::from(&rm.name) }],
                                    );
                                }
                            });
                        }
                    },
                );
            }
        }
        let mut cancel_rename = false;
        if let Some((from, to)) = &mut r.rename {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(fill(tr("Rename {name} to"), &[("name", from)]));
                let te = ui.add(egui::TextEdit::singleline(to).desired_width(140.0));
                crate::theme::name_field(&te, tr("New remote name"));
                let err = remote_name_error(to);
                let go = ui.add_enabled(err.is_none() && to != from, egui::Button::new(tr("Rename to this name"))).clicked()
                    || (te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && err.is_none());
                if go {
                    out.push(Command::Module { id: "git.remote_rename", path: r.root.clone(), arg: format!("{from}\0{to}") });
                }
                if ui.button(tr("Cancel rename")).clicked() {
                    cancel_rename = true;
                }
                if let (Some(e), false) = (err, to.is_empty()) {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
            });
        }
        if cancel_rename {
            r.rename = None;
        }
        ui.separator();
        ui.strong(tr("New remote"));
        let (name_err, url_err) = (remote_name_error(&r.name), remote_url_error(&r.url));
        let mut submit = false;
        let url_w = (ui.available_width() - 60.0).min(260.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Name"));
            let n = ui.add(egui::TextEdit::singleline(&mut r.name).hint_text("origin").desired_width(110.0));
            crate::theme::name_field(&n, tr("Remote name"));
            if std::mem::take(&mut r.focus) {
                n.request_focus();
            }
            ui.label("URL");
            let u = ui.add(egui::TextEdit::singleline(&mut r.url).hint_text("https://host/user/repo.git").desired_width(url_w));
            crate::theme::name_field(&u, tr("Remote URL"));
            submit = u.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        });
        for (typed, err) in [(!r.name.is_empty(), name_err), (!r.url.trim().is_empty(), url_err)] {
            if let (true, Some(e)) = (typed, err) {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
        }
        ui.horizontal_wrapped(|ui| {
            let ok = name_err.is_none() && url_err.is_none() && busy.is_none();
            if ui.add_enabled(ok, egui::Button::new(tr("Add remote"))).clicked() || (submit && ok) {
                out.push(Command::Module { id: "git.remote_add", path: r.root.clone(), arg: format!("{}\0{}", r.name, r.url.trim()) });
            }
            if ui
                .add_enabled(busy.is_none() && list.as_ref().is_some_and(|l| l.as_ref().is_ok_and(|l| !l.is_empty())), egui::Button::new(tr("Fetch all")))
                .on_hover_text("git fetch --all")
                .clicked()
            {
                out.push(Command::Module { id: "git.fetch", path: r.root.clone(), arg: String::new() });
            }
            if ui.button(tr("Close")).clicked() {
                close = true;
            }
            if fetching {
                ui.add(egui::Spinner::new().size(12.0));
                ui.weak(tr("Fetching..."));
            }
        });
        match &note {
            Some(o) => match &o.result {
                Ok(t) => {
                    ui.weak(t);
                }
                Err(e) => {
                    ui.add(egui::Label::new(egui::RichText::new(e).color(ui.visuals().error_fg_color)).wrap());
                    if o.op == "Fetch" {
                        ui.weak(tr("If it asks for a password, run `git fetch` in a terminal."));
                    }
                }
            },
            None => {
                ui.weak("");
            }
        }
        });
    });
    state.commands.extend(out);
    !(close || resp.should_close())
}

fn list_keys(
    ctx: &egui::Context,
    sel: &mut usize,
    len: usize,
    scroll_y: f32,
    list_h: f32,
) -> Option<f32> {
    let before = *sel;
    let last = len.saturating_sub(1);
    ctx.input_mut(|i| {
        for (key, to) in [
            (Key::ArrowDown, (*sel + 1).min(last)),
            (Key::ArrowUp, sel.saturating_sub(1)),
            (Key::PageDown, (*sel + 8).min(last)),
            (Key::PageUp, sel.saturating_sub(8)),
            (Key::Home, 0),
            (Key::End, last),
        ] {
            if i.consume_key(Modifiers::NONE, key) {
                *sel = to;
            }
        }
    });
    if *sel == before {
        return None;
    }
    let gap = ctx.global_style().spacing.item_spacing.y;
    reveal(*sel, ROW_H, gap, scroll_y, list_h)
}

fn list_row(ui: &mut egui::Ui, selected: bool, name: &str) -> (egui::Rect, egui::Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, name));
    crate::theme::focus_ring(ui, rect, &resp);
    if selected {
        ui.painter()
            .rect_filled(rect, 3.0, crate::theme::selected_bg(ui.visuals()));
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    (rect, resp)
}

fn show_stashes(d: &mut Stashes, ctx: &egui::Context, state: &mut AppState) -> bool {
    let list = GitModule::of(state).and_then(|g| g.stash_list(&d.root));
    let items: &[Stash] = match &list {
        Some(Ok(l)) => l,
        _ => &[],
    };
    let rows = stash_rows(items, &d.query);
    d.sel = d.sel.min(rows.len() - 1);
    let screen_h = ctx.content_rect().height();
    let top_gap = 70.0_f32.min(screen_h * 0.1);
    let list_h = LIST_H.min((screen_h - top_gap - 140.0).max(ROW_H * 2.0));
    let loaded = matches!(list, Some(Ok(_)));

    let (mut enter, mut pop, mut drop) = (false, false, false);
    if state.dialogs.current.is_none() {
        ctx.input_mut(|i| {
            pop = i.consume_key(Modifiers::COMMAND, Key::Enter);
            enter = i.consume_key(Modifiers::NONE, Key::Enter);
            drop = i.consume_key(Modifiers::ALT, Key::Delete);
        });
        d.scroll_to = list_keys(ctx, &mut d.sel, rows.len(), d.scroll_y, list_h).or(d.scroll_to);
    }
    let id = egui::Id::NULL.with("iron_sheets_git_stashes");
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, top_gap));
    let mut clicked: Option<usize> = None;
    let mut retry = false;
    let resp = egui::Modal::new(id).area(area).show(ctx, |ui| {
        ui.set_width(520.0_f32.min((ctx.content_rect().width() - 40.0).max(120.0)));
        let hint = fill(
            tr("Stashes of {repo}: filter, or type a message for a new stash"),
            &[("repo", &repo_name(&d.root))],
        );
        let r = ui.add(
            egui::TextEdit::singleline(&mut d.query)
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(6, 6)),
        );
        crate::theme::name_field(&r, tr("Stash"));
        if std::mem::take(&mut d.focus) {
            r.request_focus();
        }
        if r.changed() {
            d.sel = 0;
            d.scroll_to = Some(0.0);
        }
        if ui
            .checkbox(&mut d.untracked, tr("Include untracked files"))
            .on_hover_text("git stash push --include-untracked")
            .clicked()
        {
            r.request_focus();
        }
        ui.add_space(4.0);
        match &list {
            None => {
                ui.weak(tr("Loading stashes..."));
                return;
            }
            Some(Err(e)) => {
                ui.add(
                    egui::Label::new(egui::RichText::new(e).color(ui.visuals().error_fg_color))
                        .wrap(),
                );
                retry = ui.button(tr("Retry")).clicked();
                return;
            }
            Some(Ok(l)) if l.is_empty() => {
                ui.weak(tr("No stashes yet."));
            }
            Some(Ok(_)) => {}
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt("git_stash_list")
            .max_height(list_h)
            .auto_shrink([false, true]);
        if let Some(y) = d.scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let sel = d.sel;
        let out = area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
            for i in range {
                let label = match &rows[i] {
                    SRow::Save if d.query.trim().is_empty() => {
                        tr("Stash the current changes").to_string()
                    }
                    SRow::Save => fill(
                        tr("Stash the current changes as {message}"),
                        &[("message", d.query.trim())],
                    ),
                    SRow::Stash(s) => {
                        format!("stash@{{{}}} {}", items[*s].index, items[*s].message)
                    }
                };
                let (rect, resp) = list_row(ui, i == sel, &label);
                if i == sel {
                    crate::theme::active_row(&resp, Some(r.id));
                }
                let kind = if i == sel {
                    crate::theme::RowKind::Active
                } else {
                    crate::theme::RowKind::Normal
                };
                let col = crate::theme::row_text_color(ui.visuals(), kind, resp.hovered());
                let font = egui::TextStyle::Body.resolve(ui.style());
                let painter = ui.painter().with_clip_rect(rect);
                match &rows[i] {
                    SRow::Save => {
                        painter.text(
                            pos2(rect.left() + 8.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            font,
                            col,
                        );
                    }
                    SRow::Stash(s) => {
                        let w = painter
                            .text(
                                pos2(rect.left() + 8.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                format!("stash@{{{}}}", items[*s].index),
                                egui::TextStyle::Small.resolve(ui.style()),
                                ui.visuals().weak_text_color(),
                            )
                            .width();
                        painter.text(
                            pos2(rect.left() + 16.0 + w, rect.center().y),
                            Align2::LEFT_CENTER,
                            &items[*s].message,
                            font,
                            col,
                        );
                    }
                }
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
        d.scroll_y = out.state.clamped_offset().y;
        ui.add_space(2.0);
        ui.weak(tr(
            "Enter: apply (keeps it)   Ctrl+Enter: pop   Alt+Delete: drop   Esc: close",
        ));
    });
    if retry {
        state.commands.push(Command::Module {
            id: "git.stashes",
            path: d.root.clone(),
            arg: String::new(),
        });
        return true;
    }
    let act = clicked.or_else(|| ((enter || pop || drop) && loaded).then_some(d.sel));
    let Some(i) = act else {
        return !resp.should_close();
    };
    let (id, extra) = match &rows[i] {
        SRow::Save if !(enter || clicked.is_some()) => return true,
        SRow::Save => (
            "git.stash_save",
            format!("{}\0{}", u8::from(d.untracked), d.query.trim()),
        ),
        SRow::Stash(s) if drop => {
            let st = &items[*s];
            let msg = fill(
                tr(
                    "Drop stash@{{index}} ({message})? Its changes are gone for good unless you still have the commit id {id}.",
                ),
                &[
                    ("index", &st.index.to_string()),
                    ("message", &st.message),
                    ("id", &st.oid[..st.oid.len().min(12)]),
                ],
            );
            state.dialogs.confirm_safe(
                tr("Drop stash"),
                msg,
                tr("Drop"),
                vec![Command::Module {
                    id: "git.stash_drop",
                    path: d.root.clone(),
                    arg: format!("{}\0{}", st.index, st.oid),
                }],
            );
            d.sel = i;
            return true;
        }
        SRow::Stash(s) => (
            if pop && clicked.is_none() {
                "git.stash_pop"
            } else {
                "git.stash_apply"
            },
            format!("{}\0{}", items[*s].index, items[*s].oid),
        ),
    };
    state.commands.push(Command::Module {
        id,
        path: d.root.clone(),
        arg: extra,
    });
    false
}

fn line_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut at = 0;
    text.split_inclusive('\n')
        .map(|l| {
            let r = (at, at + l.trim_end_matches(['\n', '\r']).len());
            at += l.len();
            r
        })
        .collect()
}

fn show_history(d: &mut History, ctx: &egui::Context, state: &mut AppState) -> bool {
    let list = GitModule::of(state).and_then(|g| g.file_history(&d.path));
    let items: &[Commit] = match &list {
        Some(Ok(l)) => l,
        _ => &[],
    };
    let name = d
        .path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let screen_h = ctx.content_rect().height();
    let top_gap = 50.0_f32.min(screen_h * 0.08);
    let list_h = (screen_h - top_gap - 150.0).clamp(ROW_H * 3.0, 420.0);
    let loaded = matches!(list, Some(Ok(_)));
    let ask = |d: &History, hash: &str| Command::Module {
        id: "git.show",
        path: d.path.clone(),
        arg: String::from(hash),
    };

    let (mut enter, mut back_key) = (false, false);
    if state.dialogs.current.is_none() {
        ctx.input_mut(|i| {
            enter = i.consume_key(Modifiers::NONE, Key::Enter);
            back_key = d.open.is_some() && i.consume_key(Modifiers::NONE, Key::Escape);
        });
        if d.open.is_none() {
            d.scroll_to =
                list_keys(ctx, &mut d.sel, items.len(), d.scroll_y, list_h).or(d.scroll_to);
        }
    }
    d.sel = d.sel.min(items.len().saturating_sub(1));
    let id = egui::Id::NULL.with("iron_sheets_git_history");
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, top_gap));
    let mut clicked: Option<usize> = None;
    let (mut retry, mut back) = (false, back_key);
    let resp = egui::Modal::new(id).area(area).show(ctx, |ui| {
        ui.set_width(640.0_f32.min((ctx.content_rect().width() - 40.0).max(160.0)));
        ui.horizontal(|ui| {
            ui.heading(fill(tr("History of {name}"), &[("name", &name.clone())]));
        });
        let open = d.open.clone().and_then(|h| items.iter().find(|c| c.hash == h).cloned());
        if let Some(c) = open {
            ui.horizontal(|ui| {
                back = ui.button(tr("Back to the list")).clicked() || back;
                ui.weak(format!("{} {}  {}", c.short, c.date, c.subject));
            });
            ui.weak(tr("Read-only: this version is not written to disk."));
            match GitModule::of(state).and_then(|g| g.version_text(&d.path, &c.hash)) {
                None => {
                    ui.weak(tr("Loading this version..."));
                }
                Some(Err(e)) => {
                    ui.add(egui::Label::new(egui::RichText::new(e).color(ui.visuals().error_fg_color)).wrap());
                    retry = ui.button(tr("Retry")).clicked();
                }
                Some(Ok(text)) if text.is_empty() => {
                    ui.weak(tr("This version is empty."));
                }
                Some(Ok(text)) => {
                    if d.lines.as_ref().is_none_or(|(h, _)| h != &c.hash) {
                        d.lines = Some((c.hash.clone(), line_ranges(&text)));
                    }
                    let ranges = d.lines.as_ref().map_or(&[][..], |(_, r)| r);
                    let font = egui::TextStyle::Monospace.resolve(ui.style());
                    let row_h = ui.fonts_mut(|f| f.row_height(&font));
                    egui::ScrollArea::both().id_salt("git_version_text").max_height(list_h).auto_shrink([false, true]).show_rows(
                        ui,
                        row_h,
                        ranges.len(),
                        |ui, range| {
                            for i in range {
                                let (a, b) = ranges[i];
                                ui.add(egui::Label::new(egui::RichText::new(&text[a..b]).font(font.clone())).extend());
                            }
                        },
                    );
                }
            }
            return;
        }
        match &list {
            None => {
                ui.weak(tr("Loading history..."));
                return;
            }
            Some(Err(e)) => {
                ui.add(egui::Label::new(egui::RichText::new(e).color(ui.visuals().error_fg_color)).wrap());
                retry = ui.button(tr("Retry")).clicked();
                return;
            }
            Some(Ok(l)) if l.is_empty() => {
                ui.weak(tr("No commits touch this file yet."));
                return;
            }
            Some(Ok(_)) => {}
        }
        let mut area = egui::ScrollArea::vertical().id_salt("git_history_list").max_height(list_h).auto_shrink([false, true]);
        if let Some(y) = d.scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let sel = d.sel;
        let out = area.show_rows(ui, ROW_H, items.len(), |ui, range| {
            for i in range {
                let c = &items[i];
                let (rect, resp) = list_row(ui, i == sel, &format!("{} {} {}", c.subject, c.short, c.date));
                let kind = if i == sel { crate::theme::RowKind::Active } else { crate::theme::RowKind::Normal };
                let col = crate::theme::row_text_color(ui.visuals(), kind, resp.hovered());
                let painter = ui.painter().with_clip_rect(rect);
                let small = egui::TextStyle::Small.resolve(ui.style());
                painter.text(pos2(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, &c.date, small.clone(), ui.visuals().weak_text_color());
                painter.text(pos2(rect.right() - 84.0, rect.center().y), Align2::RIGHT_CENTER, &c.short, small, ui.visuals().weak_text_color());
                let text_clip = egui::Rect::from_min_max(rect.min, pos2(rect.right() - 150.0, rect.bottom()));
                ui.painter().with_clip_rect(text_clip).text(
                    pos2(rect.left() + 8.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    &c.subject,
                    egui::TextStyle::Body.resolve(ui.style()),
                    col,
                );
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
        d.scroll_y = out.state.clamped_offset().y;
        ui.add_space(2.0);
        ui.weak(fill(tr("Enter: open that version, read-only   Esc: close   Newest {n} commits, renames followed"), &[("n", &iron_sheets_app_core::git::HISTORY_LIMIT.to_string())]));
    });
    if retry {
        let cmd = match &d.open {
            Some(h) => ask(d, h),
            None => Command::Module {
                id: "git.history",
                path: d.path.clone(),
                arg: String::new(),
            },
        };
        state.commands.push(cmd);
        return true;
    }
    if back {
        d.open = None;
        return true;
    }
    if d.open.is_none() {
        if let Some(i) = clicked.or_else(|| (enter && loaded && !items.is_empty()).then_some(d.sel))
        {
            d.sel = i;
            d.open = Some(items[i].hash.clone());
            state.commands.push(ask(d, &items[i].hash));
            return true;
        }
    }
    !resp.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(name: &str, current: bool) -> Branch {
        Branch {
            name: name.into(),
            current,
            subject: String::new(),
        }
    }

    #[test]
    fn picker_rows_put_current_first_and_offer_create_only_for_new_names() {
        let list = [b("alpha", false), b("main", true), b("feature-x", false)];
        assert_eq!(
            picker_rows(&list, ""),
            [PRow::Branch(1), PRow::Branch(0), PRow::Branch(2)]
        );
        assert_eq!(
            picker_rows(&list, "  "),
            picker_rows(&list, ""),
            "blank is empty"
        );
        assert_eq!(
            picker_rows(&list, "feat"),
            [PRow::Branch(2), PRow::Create("feat".into())]
        );
        assert_eq!(picker_rows(&list, "main"), [PRow::Branch(1)]);
        assert_eq!(picker_rows(&list, "zzz"), [PRow::Create("zzz".into())]);
        assert_eq!(picker_rows(&[], "x"), [PRow::Create("x".into())]);
    }

    #[test]
    fn stash_rows_end_with_the_save_row_and_filter_by_message() {
        let s = |i: usize, m: &str| Stash {
            index: i,
            oid: "0".into(),
            message: m.into(),
        };
        let list = [s(0, "On main: wip header"), s(1, "On main: experiment")];
        assert_eq!(
            stash_rows(&list, ""),
            [SRow::Stash(0), SRow::Stash(1), SRow::Save]
        );
        assert_eq!(stash_rows(&list, "exper"), [SRow::Stash(1), SRow::Save]);
        assert_eq!(stash_rows(&[], ""), [SRow::Save], "no stashes: Enter saves");
    }

    #[test]
    fn line_ranges_drop_line_breaks_and_keep_blank_and_last_lines() {
        let t = "a

last";
        let r: Vec<&str> = line_ranges(t).iter().map(|&(a, b)| &t[a..b]).collect();
        assert_eq!(r, ["a", "", "last"]);
        assert!(line_ranges("").is_empty());
    }
}
