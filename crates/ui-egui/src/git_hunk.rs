use crate::command::{Command, nth_line_start};
use crate::editor::features::EditorFrame;
use crate::state::AppState;
use egui::{Key, Modifiers, Rect, RichText, Sense, WidgetInfo, pos2, vec2};
use iron_sheets_app_core::git::{DiffKind, DiffMark, GitModule, HunkNav};
use iron_sheets_app_core::git_hunks::{STALE, revert_edit};
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::tr_noop;
use std::path::PathBuf;

const MAX_LINES: usize = 12;
const WIDTH: f32 = 520.0;
const UPDATING: &str = tr_noop!("Changes are being updated, try again in a moment");

struct Open {
    path: PathBuf,
    mark: DiffMark,
    version: u64,
    start: usize,
    anchor: Option<(Rect, Rect)>,
    old: Vec<String>,
    new: Vec<String>,
    old_n: usize,
    new_n: usize,
    new_file: bool,
    focus_frames: u8,
}

#[derive(Default)]
pub struct HunkPopup {
    open: Option<Open>,
    click: Option<(PathBuf, DiffMark)>,
    held: Option<Key>,
}

impl HunkPopup {
    pub fn shown(&self) -> Option<(&std::path::Path, DiffMark)> {
        self.open.as_ref().map(|o| (o.path.as_path(), o.mark))
    }
}

pub fn after_editor(state: &mut AppState, ti: usize, f: &EditorFrame<'_>) {
    let Some(path) = state.tabs.tabs.get(ti).map(|t| t.path.clone()) else {
        return;
    };
    let p = &mut state.ui.git_hunk;
    if let Some(m) = f.hunk_click {
        p.click = Some((path.clone(), m));
    }
    if let Some(o) = p.open.as_mut().filter(|o| o.path == path) {
        let text = state.docs.get(&path).map_or("", |d| d.text.as_str());
        if let Some(row) = f.at.caret_rect(o.start, text) {
            o.anchor = Some((row, f.viewport));
        }
    }
}

fn contains(m: &DiffMark, line: u32) -> bool {
    m.start <= line && line < m.end.max(m.start + 1)
}

fn pick(marks: &[DiffMark], nav: HunkNav, from: Option<u32>, caret: u32) -> Option<DiffMark> {
    let after = |p: u32| marks.iter().find(|m| m.start > p).or(marks.first());
    let before = |p: u32| marks.iter().rev().find(|m| m.start < p).or(marks.last());
    match (nav, from) {
        (HunkNav::Next, Some(p)) => after(p),
        (HunkNav::Prev, Some(p)) => before(p),
        (HunkNav::Next, None) => marks
            .iter()
            .find(|m| m.start > caret && !contains(m, caret))
            .or(marks.first()),
        (HunkNav::Prev, None) => marks
            .iter()
            .rev()
            .find(|m| m.start < caret && !contains(m, caret))
            .or(marks.last()),
        (HunkNav::At, _) => marks
            .iter()
            .find(|m| contains(m, caret))
            .or_else(|| after(caret.saturating_sub(1))),
    }
    .copied()
}

impl HunkPopup {
    fn navigate(&mut self, state: &mut AppState, path: PathBuf, nav: HunkNav) {
        let Some((marks, _, version)) = GitModule::of(state).and_then(|g| g.hunk_data(&path))
        else {
            self.open = None;
            return state
                .status
                .info(tr("No changes against the last commit in this note"));
        };
        let Some((text, doc_version)) = state.docs.get(&path).map(|d| (&d.text, d.version)) else {
            return;
        };
        if version != doc_version {
            return state.status.info(tr(UPDATING));
        }
        let caret = state
            .tabs
            .tabs
            .iter()
            .find(|t| t.path == path)
            .and_then(|t| t.cursor.as_ref())
            .map_or(0, |c| c.start.min(text.len()));
        let caret_line = text.as_bytes()[..caret]
            .iter()
            .filter(|&&b| b == b'\n')
            .count() as u32;
        let from = self
            .open
            .as_ref()
            .filter(|o| o.path == path)
            .map(|o| o.mark.start);
        if let Some(m) = pick(&marks, nav, from, caret_line) {
            self.open_mark(state, path, m, true);
        }
    }

    fn open_mark(&mut self, state: &mut AppState, path: PathBuf, mark: DiffMark, go: bool) {
        let (Some(doc), Some((_, old, version))) = (
            state.docs.get(&path),
            GitModule::of(state).and_then(|g| g.hunk_data(&path)),
        ) else {
            return;
        };
        if version != doc.version {
            return state.status.info(tr(UPDATING));
        }
        let take = |text: &str, from: u32, to: u32| -> (Vec<String>, usize) {
            let n = to.saturating_sub(from) as usize;
            (
                text.split('\n')
                    .skip(from as usize)
                    .take(n.min(MAX_LINES))
                    .map(str::to_string)
                    .collect(),
                n,
            )
        };
        let (new, new_n) = take(&doc.text, mark.start, mark.end);
        let (old_lines, old_n) = take(&old, mark.old_start, mark.old_end);
        let at = nth_line_start(&doc.text, mark.start);
        let version = doc.version;
        if go {
            if let Some(t) = state.tabs.tabs.iter_mut().find(|t| t.path == path) {
                t.pending_cursor = Some(at..at);
            }
        }
        self.open = Some(Open {
            path,
            mark,
            version,
            start: at,
            anchor: None,
            old: old_lines,
            new,
            old_n,
            new_n,
            new_file: old.is_empty(),
            focus_frames: 3,
        });
    }
}

pub fn show(ctx: &egui::Context, state: &mut AppState) {
    let mut p = std::mem::take(&mut state.ui.git_hunk);
    p.run(ctx, state);
    state.ui.git_hunk = p;
}

enum Act {
    Revert,
    Stage(bool),
    Nav(HunkNav),
    Close,
}

impl HunkPopup {
    fn give_back(&mut self, ctx: &egui::Context, state: &mut AppState) {
        if self.held.is_some_and(|k| ctx.input(|i| i.key_down(k))) {
            return;
        }
        self.held = None;
        state.focus_editor = true;
    }

    fn run(&mut self, ctx: &egui::Context, state: &mut AppState) {
        if self.held.is_some() {
            self.give_back(ctx, state);
        }
        if let Some((path, nav)) = GitModule::of_mut(state).and_then(GitModule::take_hunk_request) {
            self.navigate(state, path, nav);
        }
        if let Some((path, mark)) = self.click.take() {
            self.open_mark(state, path, mark, false);
        }
        let Some(mut o) = self.open.take() else {
            return;
        };
        let alive = state.active_path().as_deref() == Some(o.path.as_path())
            && state
                .docs
                .get(&o.path)
                .is_some_and(|d| d.version == o.version)
            && GitModule::of(state)
                .and_then(|g| g.hunk_data(&o.path))
                .is_some_and(|(marks, _, v)| v == o.version && marks.contains(&o.mark));
        if !alive {
            return;
        }
        let not_indexed = GitModule::of(state)
            .and_then(|g| g.snapshot().status_of(&o.path))
            .is_some_and(|s| {
                matches!(
                    s,
                    iron_sheets_app_core::git::GitFileStatus::Untracked
                        | iron_sheets_app_core::git::GitFileStatus::Ignored
                )
            });
        let read_only = state.docs.get(&o.path).is_none_or(|d| d.read_only);
        let sink = egui::Id::NULL.with("git_hunk_popup");
        let dialog = state.dialogs.current.is_some();
        let mut act = None;
        if !dialog {
            let has_focus = ctx.memory(|m| m.has_focus(sink)) || o.focus_frames > 0;
            if has_focus {
                ctx.input_mut(|i| {
                    for (key, a) in [
                        (Key::R, Act::Revert),
                        (Key::S, Act::Stage(true)),
                        (Key::U, Act::Stage(false)),
                        (Key::P, Act::Nav(HunkNav::Prev)),
                        (Key::N, Act::Nav(HunkNav::Next)),
                        (Key::Escape, Act::Close),
                    ] {
                        if act.is_none() && i.consume_key(Modifiers::NONE, key) {
                            act = Some(a);
                            self.held = Some(key);
                        }
                    }
                });
            }
        }
        let (anchor, view) = o.anchor.unwrap_or((
            Rect::from_min_size(pos2(40.0, 120.0), vec2(0.0, 20.0)),
            Rect::from_min_size(pos2(0.0, 80.0), vec2(WIDTH + 40.0, 400.0)),
        ));
        let pos = pos2(
            view.left() + 6.0,
            (anchor.bottom() + 2.0).clamp(view.top(), (view.bottom() - 120.0).max(view.top())),
        );
        let weak = ctx.global_style().visuals.weak_text_color();
        let mut pressed_outside = false;
        let resp = egui::Area::new(sink.with("area"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(WIDTH.min(view.width() - 12.0).max(260.0));
                    let r = ui.interact(ui.max_rect(), sink, Sense::focusable_noninteractive());
                    if o.focus_frames > 0 {
                        o.focus_frames -= 1;
                        r.request_focus();
                        ui.ctx().request_repaint();
                    }
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            sink,
                            egui::EventFilter {
                                escape: true,
                                ..Default::default()
                            },
                        );
                    });
                    r.widget_info(|| {
                        WidgetInfo::labeled(egui::Role::Group, true, tr("Change in the note"))
                    });
                    let m = o.mark;
                    let head = match m.kind {
                        DiffKind::Added => fill(
                            &trn("Added line {lines}", "Added lines {lines}", o.new_n),
                            &[("lines", &range_text(m.start, m.end))],
                        ),
                        DiffKind::Modified => fill(
                            &trn("Changed line {lines}", "Changed lines {lines}", o.new_n),
                            &[("lines", &range_text(m.start, m.end))],
                        ),
                        DiffKind::Deleted => fill(
                            &trn(
                                "Deleted {n} line after line {line}",
                                "Deleted {n} lines after line {line}",
                                o.old_n,
                            ),
                            &[("line", &m.start.to_string())],
                        ),
                    };
                    ui.strong(head);
                    let (red, green) = (
                        ui.visuals().error_fg_color,
                        crate::theme::git_green(ui.visuals()),
                    );
                    for (lines, total, sign, col) in
                        [(&o.old, o.old_n, "- ", red), (&o.new, o.new_n, "+ ", green)]
                    {
                        for l in lines {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{sign}{l}")).monospace().color(col),
                                )
                                .truncate(),
                            );
                        }
                        if total > lines.len() {
                            ui.label(
                                RichText::new(format!(
                                    "{sign}{}",
                                    trn("... {n} more line", "... {n} more lines", total - lines.len())
                                ))
                                .color(weak),
                            );
                        }
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for (text, a, enabled, tip) in [
                            (
                                tr("Revert hunk (R)"),
                                Act::Revert,
                                !read_only && !o.new_file,
                                if o.new_file {
                                    tr("The file is new: there is nothing to revert to")
                                } else {
                                    tr("Put the last commit's lines back in the note (Undo undoes it)")
                                },
                            ),
                            (
                                tr("Stage hunk (S)"),
                                Act::Stage(true),
                                !not_indexed,
                                if not_indexed {
                                    tr("The file is not in the index yet: stage the file first")
                                } else {
                                    tr("Add this change to the index, whatever else is staged")
                                },
                            ),
                            (
                                tr("Unstage hunk (U)"),
                                Act::Stage(false),
                                !not_indexed,
                                tr("Take this change out of the index again"),
                            ),
                            (
                                tr("Previous (P)"),
                                Act::Nav(HunkNav::Prev),
                                true,
                                tr("Previous change in this note"),
                            ),
                            (
                                tr("Next (N)"),
                                Act::Nav(HunkNav::Next),
                                true,
                                tr("Next change in this note"),
                            ),
                            (tr("Close (Esc)"), Act::Close, true, ""),
                        ] {
                            let b = ui.add_enabled(enabled, egui::Button::new(text));
                            let b = if tip.is_empty() {
                                b
                            } else {
                                b.on_hover_text(tip)
                            };
                            if b.clicked() {
                                act = Some(a);
                            }
                        }
                    });
                });
            });
        if ctx.input(|i| i.pointer.any_pressed()) {
            pressed_outside = ctx
                .pointer_interact_pos()
                .is_some_and(|p| !resp.response.rect.contains(p));
        }
        if pressed_outside && act.is_none() {
            return;
        }
        match act {
            None => self.open = Some(o),
            Some(Act::Nav(nav)) => {
                self.held = None;
                self.open = Some(o);
                let path = self
                    .open
                    .as_ref()
                    .map(|o| o.path.clone())
                    .unwrap_or_default();
                self.navigate(state, path, nav);
            }
            Some(Act::Close) => self.give_back(ctx, state),
            Some(Act::Stage(_)) if not_indexed => {
                self.held = None;
                self.open = Some(o);
                state
                    .status
                    .error(tr("The file is not in the index yet: stage the file first"));
            }
            Some(Act::Stage(stage)) => {
                state.commands.push(Command::GitHunk {
                    path: o.path,
                    mark: o.mark,
                    stage,
                });
                self.give_back(ctx, state);
            }
            Some(Act::Revert) => {
                self.give_back(ctx, state);
                let edit = state
                    .docs
                    .get(&o.path)
                    .zip(GitModule::of(state).and_then(|g| g.hunk_data(&o.path)))
                    .and_then(|(d, (_, old, _))| revert_edit(&d.text, &old, &o.mark));
                match edit {
                    Some((range, insert)) => {
                        let at = range.start;
                        state.commands.push(Command::ApplyEdit {
                            path: o.path,
                            range,
                            insert,
                            select: Some(at..at),
                        });
                    }
                    None => state.status.error(tr(STALE)),
                }
            }
        }
    }
}

fn range_text(start: u32, end: u32) -> String {
    if end <= start + 1 {
        format!("{}", start + 1)
    } else {
        format!("{}-{}", start + 1, end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(start: u32, end: u32) -> DiffMark {
        let kind = if start == end {
            DiffKind::Deleted
        } else {
            DiffKind::Modified
        };
        DiffMark {
            start,
            end,
            old_start: start,
            old_end: end.max(start + 1),
            kind,
        }
    }

    #[test]
    fn navigation_picks_the_change_at_the_caret_then_next_and_previous_and_wraps() {
        let marks = [m(2, 4), m(10, 10), m(20, 21)];
        assert_eq!(pick(&marks, HunkNav::At, None, 3), Some(marks[0]), "inside");
        assert_eq!(
            pick(&marks, HunkNav::At, None, 10),
            Some(marks[1]),
            "a deletion is at the line it sits before"
        );
        assert_eq!(
            pick(&marks, HunkNav::At, None, 12),
            Some(marks[2]),
            "between: the next one"
        );
        assert_eq!(
            pick(&marks, HunkNav::At, None, 30),
            Some(marks[0]),
            "past the last: wraps"
        );
        assert_eq!(
            pick(&marks, HunkNav::Next, None, 3),
            Some(marks[1]),
            "from the caret, not the one it is in"
        );
        assert_eq!(
            pick(&marks, HunkNav::Prev, None, 3),
            Some(marks[2]),
            "wraps to the last"
        );
        assert_eq!(pick(&marks, HunkNav::Next, Some(10), 0), Some(marks[2]));
        assert_eq!(pick(&marks, HunkNav::Next, Some(20), 0), Some(marks[0]));
        assert_eq!(pick(&marks, HunkNav::Prev, Some(10), 0), Some(marks[0]));
        assert_eq!(pick(&[], HunkNav::At, None, 0), None);
    }

    #[test]
    fn ranges() {
        assert_eq!(
            (range_text(0, 1), range_text(2, 5)),
            ("1".to_string(), "3-5".to_string())
        );
    }
}
