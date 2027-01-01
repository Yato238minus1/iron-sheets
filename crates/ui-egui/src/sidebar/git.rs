use super::outline::{Jump, panel_keys, reveal};
use crate::command::Command;
use crate::icons::Icon;
use crate::state::AppState;
use crate::theme::{RowKind, focus_ring, row_text_color, selected_bg};
use egui::{Align2, Id, Key, Modifiers, Sense, WidgetInfo, pos2, vec2};
use iron_sheets_app_core::git::{
    GitAvailability, GitModule, GitSnapshot, OpOutcome, RepoSnapshot, posix_rel_to_path,
};
use iron_sheets_app_core::i18n::{fill, tr};
use rustc_hash::FxHashMap;
use std::path::PathBuf;
use std::sync::Arc;

const ROW_H: f32 = 22.0;
const BTN_W: f32 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Row {
    Repo(usize),
    Section {
        repo: usize,
        staged: bool,
        n: usize,
    },
    File {
        repo: usize,
        entry: usize,
        staged: bool,
    },
}

pub(crate) fn counts(repo: &iron_sheets_app_core::git::RepoSnapshot) -> (usize, usize) {
    repo.changes.iter().fold((0, 0), |(s, u), c| {
        (s + usize::from(c.staged()), u + usize::from(c.unstaged()))
    })
}

pub(crate) fn repo_label(repo_root: &std::path::Path, roots: &[PathBuf]) -> String {
    let root = roots
        .iter()
        .filter(|r| repo_root.starts_with(r))
        .max_by_key(|r| r.as_os_str().len());
    let name = |p: &std::path::Path| {
        p.file_name().map_or_else(
            || p.to_string_lossy().into_owned(),
            |n| n.to_string_lossy().into_owned(),
        )
    };
    let Some(root) = root else {
        return name(repo_root);
    };
    let rel: Vec<String> = repo_root
        .strip_prefix(root)
        .iter()
        .flat_map(|r| r.components())
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    std::iter::once(name(root))
        .chain(rel)
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn build_rows(snap: &GitSnapshot, hidden: &[PathBuf]) -> Vec<Row> {
    let mut rows = Vec::new();
    let shown = snap
        .repos
        .iter()
        .filter(|r| !hidden.contains(&r.repo_root))
        .count();
    for (r, repo) in snap.repos.iter().enumerate() {
        if hidden.contains(&repo.repo_root) {
            continue;
        }
        if shown > 1 || !snap.root_to_repo.values().any(|&i| i == r) {
            rows.push(Row::Repo(r));
        }
        for staged in [true, false] {
            let n = if staged {
                counts(repo).0
            } else {
                counts(repo).1
            };
            if n == 0 {
                continue;
            }
            rows.push(Row::Section { repo: r, staged, n });
            rows.extend(
                repo.changes
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| if staged { c.staged() } else { c.unstaged() })
                    .map(|(entry, _)| Row::File {
                        repo: r,
                        entry,
                        staged,
                    }),
            );
        }
    }
    rows
}

pub(crate) fn step_file(rows: &[Row], from: Option<usize>, step: isize) -> Option<usize> {
    let mut i = from.map_or(if step > 0 { -1 } else { rows.len() as isize }, |f| {
        f as isize
    });
    loop {
        i += step.signum();
        if i < 0 || i >= rows.len() as isize {
            return None;
        }
        if matches!(rows[i as usize], Row::File { .. }) {
            return Some(i as usize);
        }
    }
}

fn no_repo(
    ui: &mut egui::Ui,
    state: &mut AppState,
    snap: &GitSnapshot,
    scanning: bool,
    take_focus: bool,
    last: Option<&OpOutcome>,
) {
    ui.add_space(8.0);
    let mut roots = state.workspace.roots.clone();
    if roots.is_empty() {
        ui.weak(tr("Add a folder to the workspace to use Git."));
        return;
    }
    if scanning {
        ui.weak(tr("Scanning for repositories..."));
        return;
    }
    roots.retain(|r| snap.unreadable.iter().all(|(u, _)| u != r));
    if roots.is_empty() {
        return;
    }
    let w = &state.workspace.git;
    if !w.include.is_empty() || !w.exclude.is_empty() {
        ui.weak(tr(
            "No repository in the folders this workspace looks in (Settings, Extensions, Git).",
        ));
        return;
    }
    ui.label(tr(
        "The folders of this workspace are not Git repositories.",
    ));
    ui.add_space(4.0);
    let busy: Vec<bool> = roots
        .iter()
        .map(|r| GitModule::of(state).is_some_and(|g| g.busy(r).is_some()))
        .collect();
    let mut out = Vec::new();
    for (i, root) in roots.iter().enumerate() {
        let name = root.file_name().map_or_else(
            || root.to_string_lossy().into_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        ui.horizontal_wrapped(|ui| {
            ui.strong(&name).on_hover_text(root.to_string_lossy());
            if busy[i] {
                ui.add(egui::Spinner::new().size(12.0));
                ui.weak(tr("Initializing..."));
                return;
            }
            let b = ui
                .button(tr("Initialize repository"))
                .on_hover_text(tr("git init in this folder"));
            b.widget_info(|| {
                WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    fill(
                        tr("Initialize repository in {name}"),
                        &[("name", &name.clone())],
                    ),
                )
            });
            if take_focus && i == 0 {
                b.request_focus();
            }
            if b.clicked() {
                out.push(Command::Module {
                    id: "git.init",
                    path: root.clone(),
                    arg: String::new(),
                });
            }
        });
    }
    if let Some(o) = last.filter(|o| o.op == "Init") {
        if let Err(e) = &o.result {
            ui.add(
                egui::Label::new(egui::RichText::new(e).color(ui.visuals().error_fg_color)).wrap(),
            );
        }
    }
    state.commands.extend(out);
}

fn ask_discard(state: &mut AppState, path: PathBuf, letter: char, is_dir: bool) {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut msg = fill(
        match letter {
            '?' if is_dir => {
                tr("Delete the untracked folder {name}? Ignored files inside it stay.")
            }
            '?' => tr("Delete the untracked file {name}?"),
            'D' => tr(
                "Bring back the deleted file {name}? It returns to its last staged or committed version.",
            ),
            _ => tr(
                "Discard the changes in {name}? The file goes back to its last staged or committed version.",
            ),
        },
        &[("name", &name)],
    );
    if letter != 'D' {
        msg.push('\n');
        msg += &fill(
            tr("A copy is kept first in {folder} (Undo is offered afterwards)."),
            &[(
                "folder",
                &iron_sheets_app_core::git::discard_backup_folder()
                    .display()
                    .to_string(),
            )],
        );
    }
    if state
        .docs
        .iter()
        .any(|d| d.path.starts_with(&path) && d.is_dirty())
    {
        msg.push('\n');
        msg += tr(
            "The note has unsaved edits in the editor; it will report that the file changed on disk.",
        );
    }
    let (title, ok) = if letter == 'D' {
        (tr("Bring back deleted file"), tr("Bring back"))
    } else {
        (tr("Discard changes"), tr("Discard"))
    };
    state.dialogs.confirm_safe(
        title,
        msg,
        ok,
        vec![Command::Module {
            id: "git.discard",
            path,
            arg: String::new(),
        }],
    );
}

#[derive(Default)]
pub struct GitPanel {
    snap: Option<Arc<GitSnapshot>>,
    rows: Vec<Row>,
    counts: Vec<(usize, usize)>,
    msgs: FxHashMap<PathBuf, String>,
    amend: FxHashMap<PathBuf, Option<String>>,
    amend_err: Option<String>,
    sel: Option<usize>,
    cur: usize,
    seen_serial: u64,
    scroll_y: f32,
    view_h: f32,
    scroll_to: Option<f32>,
    hidden: Vec<PathBuf>,
    picked: bool,
    picked_over: Option<Option<PathBuf>>,
    follow: bool,
    moved: bool,
}

impl GitPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState) {
        let take_focus = std::mem::take(&mut state.focus_sidebar);
        let Some(git) = GitModule::of(state) else {
            ui.add_space(8.0);
            ui.weak(tr("Git is off (Settings, Modules)."));
            return;
        };
        let snap = Arc::clone(git.snapshot());
        let last = git.last_outcome().cloned();
        if let Some(v) = &snap.old_git {
            ui.label(
                egui::RichText::new(fill(
                    tr("Your git {version} is old; update it yourself if you see problems."),
                    &[("version", v)],
                ))
                .small()
                .weak(),
            );
        }
        for (folder, why) in &snap.unreadable {
            let why = why.strip_prefix("fatal: ").unwrap_or(why);
            let text = fill(
                tr("Git cannot read {name}: {error}"),
                &[
                    ("name", &repo_label(folder, &state.workspace.roots)),
                    ("error", why),
                ],
            );
            let text = egui::RichText::new(text).color(ui.visuals().warn_fg_color);
            ui.add(egui::Label::new(text).wrap());
        }
        match snap.availability {
            GitAvailability::Unavailable => {
                ui.add_space(8.0);
                ui.weak(tr(
                    "The git program was not found. Install git to use this panel.",
                ));
                return;
            }
            GitAvailability::NotARepo => {
                let scanning = git.scanning();
                no_repo(ui, state, &snap, scanning, take_focus, last.as_ref());
                return;
            }
            GitAvailability::Ready => {}
        }
        if self.snap.as_ref().is_none_or(|s| !Arc::ptr_eq(s, &snap))
            || self.hidden != state.workspace.git.hidden_repos
        {
            self.hidden.clone_from(&state.workspace.git.hidden_repos);
            self.refresh(&snap, state);
        }
        if let Some(o) = &last {
            if o.serial != self.seen_serial {
                self.seen_serial = o.serial;
                if matches!(o.op, "Commit" | "Amend") && o.result.is_ok() {
                    self.msgs.remove(&o.repo_root);
                    self.amend.remove(&o.repo_root);
                }
            }
        }
        self.pick_repo(&snap, state);
        let Some(repo) = snap
            .repos
            .get(self.cur)
            .filter(|r| !self.hidden.contains(&r.repo_root))
        else {
            ui.add_space(8.0);
            ui.weak(tr(
                "Every repository of this workspace is hidden (Settings, Extensions, Git).",
            ));
            return;
        };
        let (busy, remote) = GitModule::of(state).map_or((None, None), |g| {
            (
                g.busy(&repo.repo_root),
                g.remote_of(&repo.repo_root).map(str::to_string),
            )
        });
        let mut out = Vec::new();
        let root = repo.repo_root.clone();
        let (staged_n, unstaged_n) = self.counts.get(self.cur).copied().unwrap_or_default();

        ui.horizontal(|ui| {
            ui.strong(repo_label(&repo.repo_root, &state.workspace.roots));
            ui.weak(repo.branch_display());
            let sync = repo.sync_text();
            if !sync.is_empty() {
                ui.weak(sync).on_hover_text(match repo.upstream.as_deref() {
                    Some(u) => fill(tr("Ahead of / behind {upstream}"), &[("upstream", u)]),
                    None => tr("Ahead of / behind its upstream").to_string(),
                });
            }
        });
        let (mut commit, amending, amend_ready) = self.commit_box(ui, state, repo, busy);
        let msg = self.msgs.get(&root).map_or("", String::as_str);
        let can_commit = busy.is_none()
            && if amending {
                amend_ready && !msg.trim().is_empty()
            } else {
                staged_n > 0
            };
        let (clicked, commit_clicked) = actions_row(
            ui,
            busy,
            remote.as_deref(),
            staged_n,
            unstaged_n,
            can_commit,
            amending,
        );
        commit |= commit_clicked;
        if let Some(id) = clicked {
            out.push(Command::Module {
                id,
                path: root.clone(),
                arg: String::new(),
            });
        }
        if commit && busy.is_none() && (!amending || amend_ready) {
            out.push(Command::Module {
                id: if amending { "git.amend" } else { "git.commit" },
                path: root,
                arg: msg.to_string(),
            });
        }
        status_line(ui, busy, last.as_ref());
        ui.separator();

        if self.rows.is_empty() {
            ui.weak(tr("Working tree clean. Nothing to commit."));
            state.commands.extend(out);
            return;
        }

        let pid = egui::Id::NULL.with("git_keys");
        if take_focus {
            ui.memory_mut(|m| m.request_focus(pid));
        }
        let (pid_focused, ask) = self.keys(ui, state, &snap, pid, &mut out);
        let ask = self
            .list(
                ui,
                &state.workspace.roots,
                &snap,
                pid,
                pid_focused,
                &mut out,
            )
            .or(ask);
        if let Some((path, letter, is_dir)) = ask {
            ask_discard(state, path, letter, is_dir);
        }
        state.commands.extend(out);
    }

    fn refresh(&mut self, snap: &Arc<GitSnapshot>, state: &mut AppState) {
        let key = self
            .sel
            .and_then(|i| self.rows.get(i))
            .and_then(|r| match (r, &self.snap) {
                (
                    Row::File {
                        repo,
                        entry,
                        staged,
                    },
                    Some(old),
                ) => Some((
                    *repo,
                    old.repos.get(*repo)?.changes.get(*entry)?.rel.clone(),
                    *staged,
                )),
                _ => None,
            });
        self.rows = build_rows(snap, &self.hidden);
        self.counts = snap.repos.iter().map(counts).collect();
        self.sel = key.and_then(|(r, rel, staged)| {
            let at = |side: bool| {
                self.rows.iter().position(
                    |row| matches!(row, Row::File { repo, entry, staged: st } if *repo == r && *st == side && snap.repos[r].changes[*entry].rel == rel),
                )
            };
            let stays = at(staged);
            self.moved = stays.is_none() && std::mem::take(&mut self.follow);
            stays.or_else(|| at(!staged))
        });
        self.snap = Some(Arc::clone(snap));
        for r in &snap.repos {
            state.commands.push(Command::Module {
                id: "git.remote",
                path: r.repo_root.clone(),
                arg: String::new(),
            });
        }
    }

    fn pick_repo(&mut self, snap: &GitSnapshot, state: &AppState) {
        let active = state.active_path();
        if std::mem::take(&mut self.picked) {
            self.picked_over = Some(active.clone());
        }
        if let Some(Row::File { repo, .. }) = self.sel.and_then(|i| self.rows.get(i)) {
            self.cur = *repo;
            self.picked_over = None;
        } else if self.sel.is_none() && self.cur == 0 && self.picked_over.as_ref() != Some(&active)
        {
            if let Some(r) = snap.active_repo(active.as_deref(), &state.workspace.roots) {
                self.cur = snap
                    .repos
                    .iter()
                    .position(|x| x.repo_root == r.repo_root)
                    .unwrap_or(0);
            }
        }
        self.cur = self.cur.min(snap.repos.len().saturating_sub(1));
        if snap
            .repos
            .get(self.cur)
            .is_some_and(|r| self.hidden.contains(&r.repo_root))
        {
            self.cur = snap
                .repos
                .iter()
                .position(|r| !self.hidden.contains(&r.repo_root))
                .unwrap_or(self.cur);
        }
    }

    fn commit_box(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut AppState,
        repo: &RepoSnapshot,
        busy: Option<&str>,
    ) -> (bool, bool, bool) {
        if self.amend.get(&repo.repo_root) == Some(&None) {
            match GitModule::of_mut(state).and_then(|g| g.take_head_message(&repo.repo_root)) {
                Some(Ok(head)) => {
                    let before = std::mem::replace(
                        self.msgs.entry(repo.repo_root.clone()).or_default(),
                        head,
                    );
                    self.amend.insert(repo.repo_root.clone(), Some(before));
                }
                Some(Err(e)) => {
                    self.amend.remove(&repo.repo_root);
                    self.amend_err = Some(e);
                }
                None => {}
            }
        }
        let amending = self.amend.contains_key(&repo.repo_root);
        let amend_ready = matches!(self.amend.get(&repo.repo_root), Some(Some(_)));
        let msg_id = egui::Id::NULL.with("git_commit_msg");
        let msg = self.msgs.entry(repo.repo_root.clone()).or_default();
        let msg_focused = ui.memory(|m| m.has_focus(msg_id));
        let commit = msg_focused && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        if msg_focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            state.focus_editor = true;
        }
        let r = ui.add_enabled(
            !matches!(busy, Some("Commit" | "Amend")) && (!amending || amend_ready),
            egui::TextEdit::multiline(msg)
                .id(msg_id)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text(tr("Commit message (Ctrl+Enter to commit)")),
        );
        crate::theme::name_field(&r, tr("Commit message"));
        let (name, email) =
            iron_sheets_app_core::git::identity(&state.config, &state.workspace.git);
        let name = if name.is_empty() {
            repo.identity.0.as_str()
        } else {
            name
        };
        let email = if email.is_empty() {
            repo.identity.1.as_str()
        } else {
            email
        };
        let author = match (name.is_empty(), email.is_empty()) {
            (true, true) => tr("No Git author set").to_string(),
            (false, true) => fill(tr("Commits as {name}"), &[("name", name)]),
            (true, false) => fill(tr("Commits as {name}"), &[("name", &format!("<{email}>"))]),
            _ => fill(
                tr("Commits as {name} <{email}>"),
                &[("name", name), ("email", email)],
            ),
        };
        ui.label(egui::RichText::new(author).small().weak())
            .on_hover_text(tr("Set the author in Settings, Extensions, Git"));
        let mut tick = amending;
        let pushed = repo.upstream.is_some() && repo.ahead == 0;
        ui.add_enabled(
            busy.is_none() && !repo.unborn,
            egui::Checkbox::new(&mut tick, tr("Amend last commit")),
        )
        .on_hover_text(tr("Change the last commit (git commit --amend)"));
        if tick != amending {
            if tick {
                self.amend.insert(repo.repo_root.clone(), None);
                self.amend_err = None;
                state.commands.push(Command::Module {
                    id: "git.head_message",
                    path: repo.repo_root.clone(),
                    arg: String::new(),
                });
            } else if let Some(Some(before)) = self.amend.remove(&repo.repo_root) {
                *msg = before;
            } else {
                self.amend.remove(&repo.repo_root);
            }
        }
        if let Some(e) = &self.amend_err {
            ui.add(
                egui::Label::new(egui::RichText::new(e).color(ui.visuals().error_fg_color)).wrap(),
            );
        } else if amending && !amend_ready {
            ui.weak(tr("Loading the last commit's message..."));
        } else if amending && pushed {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(match repo.upstream.as_deref() {
                        Some(u) => fill(
                            tr("The last commit is already on {upstream}: amending it needs a force push."),
                            &[("upstream", u)],
                        ),
                        None => tr("The last commit is already on the upstream: amending it needs a force push.").to_string(),
                    })
                    .color(ui.visuals().warn_fg_color),
                )
                .wrap(),
            );
        }
        (commit, amending, amend_ready)
    }

    fn keys(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut AppState,
        snap: &GitSnapshot,
        pid: Id,
        out: &mut Vec<Command>,
    ) -> (bool, Option<(PathBuf, char, bool)>) {
        let nav = panel_keys(ui, pid);
        let pid_focused = ui.memory(|m| m.has_focus(pid));
        let space = pid_focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space));
        let del = pid_focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete));
        let gap = ui.spacing().item_spacing.y;
        let page = ((self.view_h / (ROW_H + gap)).floor() as usize).max(1);
        let next = match (nav.jump, nav.step) {
            (Some(Jump::Home), _) => step_file(&self.rows, None, 1),
            (Some(Jump::End), _) => step_file(&self.rows, None, -1),
            (Some(j), _) => {
                let d = if j == Jump::PageDown { 1 } else { -1 };
                let mut at = self.sel;
                for _ in 0..page {
                    match step_file(&self.rows, at, d) {
                        Some(i) => at = Some(i),
                        None => break,
                    }
                }
                at
            }
            (None, s) if s != 0 => step_file(&self.rows, self.sel, s)
                .or(self.sel)
                .or_else(|| step_file(&self.rows, None, s)),
            _ => None,
        };
        if let Some(i) = next {
            self.sel = Some(i);
            self.scroll_to = reveal(i, ROW_H, gap, self.scroll_y, self.view_h);
        }
        if let Some(i) = self.sel.filter(|_| std::mem::take(&mut self.moved)) {
            self.scroll_to = reveal(i, ROW_H, gap, self.scroll_y, self.view_h);
        }
        let mut ask = None;
        if let Some(Row::File {
            repo,
            entry,
            staged,
        }) = self.sel.and_then(|i| self.rows.get(i)).copied()
        {
            if space {
                out.push(toggle_cmd(snap, repo, entry, staged));
                self.follow = true;
            }
            if del && can_discard(snap, repo, entry, staged) {
                let (path, is_dir) = file_path(snap, repo, entry);
                let letter = snap.repos[repo].changes[entry].letter(staged);
                ask = Some((path, letter, is_dir));
            }
            if nav.enter {
                let (path, is_dir) = file_path(snap, repo, entry);
                if !is_dir {
                    out.push(Command::OpenPath {
                        path,
                        new_tab: false,
                        line: None,
                    });
                }
            }
        }
        if nav.esc {
            state.focus_editor = true;
        }
        (pid_focused, ask)
    }

    fn list(
        &mut self,
        ui: &mut egui::Ui,
        roots: &[PathBuf],
        snap: &GitSnapshot,
        pid: Id,
        pid_focused: bool,
        out: &mut Vec<Command>,
    ) -> Option<(PathBuf, char, bool)> {
        let mut area = egui::ScrollArea::vertical()
            .id_salt("git_rows")
            .auto_shrink(false);
        if let Some(y) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let mut ask = None;
        let mut clicked = None;
        let mut pick_repo = None;
        let cur = self.cur;
        let sel_stroke = ui.visuals().selection.stroke;
        let ring = egui::Stroke::new((sel_stroke.width + 1.0).max(2.0), sel_stroke.color);
        let sel = self.sel;
        let rows = &self.rows;
        let res = area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
            let font = egui::TextStyle::Body.resolve(ui.style());
            for i in range {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                match rows[i] {
                    Row::Repo(r) => {
                        let p = ui.painter().with_clip_rect(rect);
                        let rp = &snap.repos[r];
                        let (label, sync) = (repo_label(&rp.repo_root, roots), rp.sync_text());
                        resp.widget_info(|| {
                            WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                fill(tr("Repository {name}"), &[("name", &label.clone())]),
                            )
                        });
                        if r == cur {
                            p.rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
                        }
                        focus_ring(ui, rect, &resp);
                        let head = format!(
                            "{label}  {} {sync} ({})",
                            rp.branch_display(),
                            rp.dirty_count
                        );
                        p.text(
                            pos2(rect.left() + 4.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            head,
                            font.clone(),
                            ui.visuals().strong_text_color(),
                        );
                        if resp.clicked() {
                            pick_repo = Some(r);
                        }
                    }
                    Row::Section { staged, n, .. } => {
                        let t = format!(
                            "{} ({n})",
                            if staged {
                                tr("Staged Changes")
                            } else {
                                tr("Changes")
                            }
                        );
                        ui.painter().with_clip_rect(rect).text(
                            pos2(rect.left() + 10.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            t,
                            font.clone(),
                            ui.visuals().weak_text_color(),
                        );
                    }
                    Row::File {
                        repo,
                        entry,
                        staged,
                    } => {
                        let current = sel == Some(i);
                        if current {
                            crate::theme::active_row(&resp, Some(pid));
                        }
                        let Some(click) = file_row(
                            ui,
                            snap,
                            (repo, entry, staged),
                            rect,
                            &resp,
                            current,
                            (pid_focused && current).then_some(ring),
                        ) else {
                            continue;
                        };
                        match click {
                            FileClick::Discard(path, letter, is_dir) => {
                                ask = Some((path, letter, is_dir));
                            }
                            FileClick::Toggle => out.push(toggle_cmd(snap, repo, entry, staged)),
                            FileClick::Open(path) => {
                                out.extend(path.map(|path| Command::OpenPath {
                                    path,
                                    new_tab: false,
                                    line: None,
                                }));
                            }
                        }
                        clicked = Some(i);
                    }
                }
            }
        });
        if pid_focused && self.sel.is_none() {
            ui.painter().rect_stroke(
                res.inner_rect.shrink(1.0),
                crate::theme::tokens::RADIUS,
                ring,
                egui::StrokeKind::Inside,
            );
        }
        self.scroll_y = res.state.clamped_offset().y;
        self.view_h = res.inner_rect.height();
        if let Some(i) = clicked {
            (self.sel, self.follow) = (Some(i), false);
            ui.memory_mut(|m| m.request_focus(pid));
        }
        if let Some(r) = pick_repo {
            (self.cur, self.sel) = (r, None);
            self.picked = true;
            ui.memory_mut(|m| m.request_focus(pid));
        }
        ask
    }
}

fn actions_row(
    ui: &mut egui::Ui,
    busy: Option<&str>,
    remote: Option<&str>,
    staged_n: usize,
    unstaged_n: usize,
    can_commit: bool,
    amending: bool,
) -> (Option<&'static str>, bool) {
    let remote_tip = |template: &str, cmd: &str| {
        remote.map_or_else(
            || cmd.to_string(),
            |u| format!("{}\n({cmd})", fill(template, &[("upstream", u)])),
        )
    };
    let items: [(&str, Icon, &str, bool, &'static str); 6] = [
        (
            tr("Stage all"),
            Icon::Stage,
            tr("Stage every change"),
            unstaged_n > 0 && busy.is_none(),
            "git.stage_all",
        ),
        (
            tr("Push"),
            Icon::Push,
            tr("git push; needs an upstream branch"),
            busy.is_none(),
            "git.push",
        ),
        (
            tr("Pull"),
            Icon::Pull,
            "git pull --ff-only",
            busy.is_none(),
            "git.pull",
        ),
        (
            tr("Branches..."),
            Icon::GitBranch,
            tr("Switch, create or delete a branch"),
            true,
            "git.branches",
        ),
        (
            tr("Fetch"),
            Icon::Fetch,
            tr("git fetch --all: update the remote branches, change no file"),
            busy.is_none(),
            "git.fetch",
        ),
        (
            tr("Remotes..."),
            Icon::Remotes,
            tr("List, add, rename or remove remotes"),
            true,
            "git.remotes",
        ),
    ];
    let mut clicked: Option<&'static str> = None;
    let mut commit = false;
    ui.horizontal(|ui| {
        let b = ui.add_enabled(
            can_commit,
            egui::Button::new(if amending {
                tr("Amend").to_string()
            } else {
                fill(tr("Commit ({n})"), &[("n", &staged_n.to_string())])
            }),
        );
        commit = b
            .on_hover_text(tr(
                "Commit the staged files (Ctrl+Enter in the message box)",
            ))
            .on_disabled_hover_text(if busy.is_some() {
                tr("Another Git operation is running")
            } else if amending {
                tr("Enter a message")
            } else {
                tr("Nothing is staged")
            })
            .clicked();
        let (gap, icon_w, more_w) = (
            ui.spacing().item_spacing.x,
            ui.spacing().interact_size.y,
            crate::icons::tab_width(ui),
        );
        let (avail, widths) = (ui.available_width(), [icon_w; 6]);
        let all = crate::icons::fit_row(avail, 0.0, &widths, gap, more_w);
        let shown = if all == items.len() {
            crate::icons::fit_row(avail - more_w - gap, 0.0, &widths, gap, more_w)
        } else {
            all
        };
        let tip = |id: &str, hint: &str| match id {
            "git.push" => remote_tip(tr("Push to {upstream}"), hint),
            "git.pull" => remote_tip(tr("Pull from {upstream}"), hint),
            _ => hint.to_string(),
        };
        for (label, icon, hint, enabled, id) in items.iter().take(shown) {
            let r = ui
                .add_enabled_ui(*enabled, |ui| {
                    crate::icons::icon_button(ui, *icon, label).on_hover_ui(|ui| {
                        ui.label(tip(id, hint));
                    })
                })
                .inner;
            if !*enabled {
                r.clone().on_disabled_hover_text(if busy.is_some() {
                    tr("Another Git operation is running")
                } else {
                    tr("Nothing left to stage")
                });
            }
            if r.clicked() {
                clicked = Some(id);
            }
        }
        crate::anim::icon_menu(
            ui,
            Id::NULL.with("git_panel_more"),
            Icon::More,
            tr("More Git actions"),
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                let r = ui
                    .add_enabled(busy.is_none(), egui::Button::new(tr("Stash...")))
                    .on_hover_text(tr("Save, apply, pop or drop stashes (git stash)"));
                if r.on_disabled_hover_text(tr("Another Git operation is running"))
                    .clicked()
                {
                    clicked = Some("git.stashes");
                    ui.close();
                }
                for (label, _, hint, enabled, id) in items.iter().skip(shown) {
                    let r = ui
                        .add_enabled(*enabled, egui::Button::new(*label))
                        .on_hover_ui(|ui| {
                            ui.label(tip(id, hint));
                        });
                    if r.on_disabled_hover_text(if busy.is_some() {
                        tr("Another Git operation is running")
                    } else {
                        tr("Nothing left to stage")
                    })
                    .clicked()
                    {
                        clicked = Some(id);
                        ui.close();
                    }
                }
            },
        )
        .0
        .on_hover_text(tr("More Git actions"));
    });
    (clicked, commit)
}

fn status_line(ui: &mut egui::Ui, busy: Option<&'static str>, last: Option<&OpOutcome>) {
    if let Some(op) = busy {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(12.0));
            ui.weak(format!("{}...", tr(op)));
        });
    } else if let Some(Err(e)) = last.map(|o| &o.result) {
        ui.add(egui::Label::new(egui::RichText::new(e).color(ui.visuals().error_fg_color)).wrap());
        if let Some(op @ ("Push" | "Pull")) = last.map(|o| o.op) {
            ui.weak(fill(
                tr("Run `git {command}` in a terminal."),
                &[("command", &op.to_lowercase())],
            ));
        }
    }
}

fn file_path(snap: &GitSnapshot, repo: usize, entry: usize) -> (PathBuf, bool) {
    let r = &snap.repos[repo];
    let rel = &r.changes[entry].rel;
    (
        posix_rel_to_path(&r.repo_root, rel.trim_end_matches('/')),
        rel.ends_with('/'),
    )
}

fn toggle_cmd(snap: &GitSnapshot, repo: usize, entry: usize, staged: bool) -> Command {
    let id = if staged { "git.unstage" } else { "git.stage" };
    Command::Module {
        id,
        path: file_path(snap, repo, entry).0,
        arg: String::new(),
    }
}

fn can_discard(snap: &GitSnapshot, repo: usize, entry: usize, staged: bool) -> bool {
    let c = &snap.repos[repo].changes[entry];
    !staged && (!c.rel.ends_with('/') || c.y == b'?') && c.y != b'U'
}

enum FileClick {
    Discard(PathBuf, char, bool),
    Toggle,
    Open(Option<PathBuf>),
}

fn file_row(
    ui: &egui::Ui,
    snap: &GitSnapshot,
    (repo, entry, staged): (usize, usize, bool),
    rect: egui::Rect,
    resp: &egui::Response,
    current: bool,
    ring: Option<egui::Stroke>,
) -> Option<FileClick> {
    let p = ui.painter().with_clip_rect(rect);
    let c = &snap.repos[repo].changes[entry];
    let (path, is_dir) = file_path(snap, repo, entry);
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        + if is_dir { "/" } else { "" };
    let dir = path
        .parent()
        .and_then(|d| d.strip_prefix(&snap.repos[repo].repo_root).ok())
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    let letter = c.letter(staged);
    let btn = egui::Rect::from_min_size(pos2(rect.right() - BTN_W, rect.top()), vec2(BTN_W, ROW_H));
    let bresp = ui.interact(btn, resp.id.with("toggle"), Sense::click());
    let verb = if staged {
        tr("Unstage {name}")
    } else {
        tr("Stage {name}")
    };
    let discardable = can_discard(snap, repo, entry, staged);
    let dbtn = egui::Rect::from_min_size(
        pos2(rect.right() - 2.0 * BTN_W, rect.top()),
        vec2(BTN_W, ROW_H),
    );
    let dresp = discardable.then(|| ui.interact(dbtn, resp.id.with("discard"), Sense::click()));
    if let Some(d) = &dresp {
        d.widget_info(|| {
            WidgetInfo::labeled(
                egui::Role::Button,
                true,
                fill(tr("Discard {name}"), &[("name", &name)]),
            )
        });
    }
    resp.widget_info(|| {
        WidgetInfo::selected(
            egui::Role::Button,
            true,
            current,
            format!(
                "{name} {letter} {}",
                if staged {
                    tr("staged")
                } else {
                    tr("not staged")
                }
            ),
        )
    });
    bresp.widget_info(|| {
        WidgetInfo::labeled(egui::Role::Button, true, fill(verb, &[("name", &name)]))
    });
    if current {
        p.rect_filled(rect, 2.0, selected_bg(ui.visuals()));
    } else if resp.hovered() {
        p.rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if let Some(ring) = ring {
        p.rect_stroke(
            rect.shrink(1.0),
            crate::theme::tokens::RADIUS,
            ring,
            egui::StrokeKind::Inside,
        );
    } else {
        focus_ring(ui, rect, resp);
    }
    let green = crate::theme::git_green(ui.visuals());
    let col = match letter {
        'A' | '?' => green,
        'D' | 'U' => ui.visuals().error_fg_color,
        _ => ui.visuals().warn_fg_color,
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    p.text(
        pos2(rect.left() + 14.0, rect.center().y),
        Align2::CENTER_CENTER,
        letter,
        font.clone(),
        col,
    );
    let kind = if current {
        RowKind::Active
    } else {
        RowKind::Normal
    };
    let name_w = p
        .text(
            pos2(rect.left() + 28.0, rect.center().y),
            Align2::LEFT_CENTER,
            &name,
            font.clone(),
            row_text_color(ui.visuals(), kind, resp.hovered()),
        )
        .width();
    if !dir.is_empty() {
        p.text(
            pos2(rect.left() + 34.0 + name_w, rect.center().y),
            Align2::LEFT_CENTER,
            dir,
            font,
            ui.visuals().weak_text_color(),
        );
    }
    if resp.hovered() || bresp.hovered() || current {
        p.rect_filled(
            btn.shrink2(vec2(2.0, 2.0)),
            3.0,
            if bresp.hovered() {
                ui.visuals().widgets.hovered.bg_fill
            } else {
                ui.visuals().widgets.inactive.weak_bg_fill
            },
        );
        crate::icons::paint(
            &p,
            btn,
            if staged { Icon::Minus } else { Icon::Plus },
            ui.visuals().strong_text_color(),
        );
    }
    if let (Some(d), true) = (
        &dresp,
        resp.hovered()
            || bresp.hovered()
            || current
            || dresp.as_ref().is_some_and(egui::Response::hovered),
    ) {
        p.rect_filled(
            dbtn.shrink2(vec2(2.0, 2.0)),
            3.0,
            if d.hovered() {
                ui.visuals().widgets.hovered.bg_fill
            } else {
                ui.visuals().widgets.inactive.weak_bg_fill
            },
        );
        crate::icons::paint(
            &p,
            dbtn.shrink(4.0),
            Icon::Undo,
            ui.visuals().error_fg_color,
        );
    }
    let click = if dresp.as_ref().is_some_and(egui::Response::clicked) {
        Some(FileClick::Discard(path, letter, is_dir))
    } else if bresp.clicked() {
        Some(FileClick::Toggle)
    } else if resp.clicked() {
        Some(FileClick::Open((!is_dir).then_some(path)))
    } else {
        None
    };
    if bresp.hovered() {
        bresp.on_hover_text(verb);
    }
    if let Some(d) = dresp.filter(egui::Response::hovered) {
        d.on_hover_text(match letter {
            '?' if is_dir => tr("Delete this untracked folder (a copy is kept)"),
            '?' => tr("Delete this untracked file (a copy is kept)"),
            'D' => tr("Bring back the deleted file"),
            _ => tr("Discard the changes (a copy is kept)"),
        });
    }
    click
}

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_app_core::git::{ChangeEntry, RepoSnapshot};

    fn repo(name: &str, ch: &[(&str, u8, u8)]) -> RepoSnapshot {
        let root = PathBuf::from("/r").join(name);
        RepoSnapshot {
            repo_root: root.clone(),
            git_dir: root.join(".git"),
            common_dir: root.join(".git"),
            branch: "main".into(),
            detached: false,
            unborn: false,
            head_oid: None,
            dirty_count: ch.len(),
            files: Default::default(),
            dirs: Default::default(),
            changes: ch
                .iter()
                .map(|(rel, x, y)| ChangeEntry {
                    rel: rel.to_string(),
                    orig: None,
                    x: *x,
                    y: *y,
                })
                .collect(),
            upstream: None,
            ahead: 0,
            behind: 0,
            aliases: Vec::new(),
            identity: Default::default(),
        }
    }

    #[test]
    fn rows_group_by_repo_and_split_staged_from_unstaged() {
        let at_root = |names: &[usize]| {
            names
                .iter()
                .map(|&i| (PathBuf::from("/r").join(["a", "b"][i]), i))
                .collect()
        };
        let one = GitSnapshot {
            availability: GitAvailability::Ready,
            repos: vec![repo(
                "a",
                &[
                    ("x.md", b'M', b'M'),
                    ("y.md", b'.', b'M'),
                    ("z.md", b'?', b'?'),
                ],
            )],
            root_to_repo: at_root(&[0]),
            old_git: None,
            unreadable: Vec::new(),
        };
        let rows = build_rows(&one, &[]);
        assert_eq!(
            rows,
            [
                Row::Section {
                    repo: 0,
                    staged: true,
                    n: 1
                },
                Row::File {
                    repo: 0,
                    entry: 0,
                    staged: true
                },
                Row::Section {
                    repo: 0,
                    staged: false,
                    n: 3
                },
                Row::File {
                    repo: 0,
                    entry: 0,
                    staged: false
                },
                Row::File {
                    repo: 0,
                    entry: 1,
                    staged: false
                },
                Row::File {
                    repo: 0,
                    entry: 2,
                    staged: false
                },
            ],
            "no repo header with one repo at a workspace folder; MM shows on both sides"
        );
        let nested = GitSnapshot {
            root_to_repo: Default::default(),
            ..one
        };
        assert_eq!(
            build_rows(&nested, &[])[0],
            Row::Repo(0),
            "a lone repo below a workspace folder gets its path header"
        );
        let two = GitSnapshot {
            availability: GitAvailability::Ready,
            repos: vec![repo("a", &[]), repo("b", &[("q.md", b'A', b'.')])],
            ..Default::default()
        };
        let rows = build_rows(&two, &[]);
        assert_eq!(rows[0], Row::Repo(0));
        assert_eq!(rows[1], Row::Repo(1));
        assert_eq!(rows.len(), 4);
        assert_eq!(step_file(&rows, None, 1), Some(3));
        assert_eq!(step_file(&rows, Some(3), 1), None);
        assert_eq!(step_file(&rows, None, -1), Some(3));
        assert_eq!(step_file(&rows, Some(3), -1), None, "headers are skipped");
        let rows = build_rows(&two, &[PathBuf::from("/r/a")]);
        assert_eq!(
            rows,
            [
                Row::Repo(1),
                Row::Section {
                    repo: 1,
                    staged: true,
                    n: 1
                },
                Row::File {
                    repo: 1,
                    entry: 0,
                    staged: true
                },
            ],
            "a hidden repo has no rows; the one left keeps its header as it is not at a workspace folder"
        );
    }

    #[test]
    fn repo_header_shows_the_path_below_the_workspace_folder() {
        let roots = [PathBuf::from("/w/notes"), PathBuf::from("/w/notes/deep")];
        assert_eq!(
            repo_label(std::path::Path::new("/w/notes"), &roots),
            "notes"
        );
        assert_eq!(
            repo_label(std::path::Path::new("/w/notes/projects/foo"), &roots),
            "notes/projects/foo"
        );
        assert_eq!(
            repo_label(std::path::Path::new("/w/notes/deep/x"), &roots),
            "deep/x",
            "the innermost workspace folder leads"
        );
        assert_eq!(
            repo_label(std::path::Path::new("/elsewhere/repo"), &roots),
            "repo"
        );
    }
}
