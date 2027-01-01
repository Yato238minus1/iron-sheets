use crate::command::{Command, asks_to_wait};
use crate::dialogs::Dialog;
use crate::i18n::{fill, tr, trn};
use crate::platform::Waker;
use crate::state::{AppState, CoreMut};
use iron_sheets_core::FileKind;
use iron_sheets_core::config::UpdateLinks;
use iron_sheets_core::index::Index;
use iron_sheets_core::ops;
use iron_sheets_core::relink::{self, Plan};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const SYNC_NOTES: usize = 1_000;
const WRITERS: usize = 16;
const NAMED: usize = 200;
const SLICE: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 8 });

type Kept = Arc<rustc_hash::FxHashSet<(PathBuf, String)>>;

#[derive(Debug, Clone)]
pub enum Over {
    No,
    Keep,
    Kept(PathBuf),
    Replace,
    Replaced(Kept),
    Restore(Kept),
}

pub enum Done {
    Planned(u64, Pending, Option<bool>, bool),
    PlannedMany(u64, Group, Plan),
    Cleared(u64, Pending, bool, bool, std::io::Result<()>),
    Crossed(u64, Crossed, Option<(Pending, bool, bool)>),
    Left(PathBuf, std::io::Result<()>),
    Rewritten(u64, Report),
    Details(PathBuf, PathBuf, String),
}

pub struct Crossed {
    from: PathBuf,
    to: PathBuf,
    copy: std::io::Result<ops::CopyForMove>,
}

pub struct Report {
    prefix: String,
    undo: Option<Command>,
    links: usize,
    notes: usize,
    failed: Vec<(PathBuf, String)>,
    written: Vec<PathBuf>,
    incomplete: bool,
}

pub struct Group {
    moves: Vec<(PathBuf, PathBuf)>,
    update: bool,
    dnd: bool,
    incomplete: bool,
}

pub(crate) struct Running {
    runtime: u64,
    left: std::vec::IntoIter<(PathBuf, PathBuf)>,
    update: bool,
    dnd: bool,
    incomplete: bool,
    plan: Plan,
    back: Vec<(PathBuf, PathBuf)>,
}

impl Running {
    pub(crate) fn left(&self) -> usize {
        self.left.len()
    }
}

pub struct Pending {
    from: PathBuf,
    to: PathBuf,
    plan: Arc<Plan>,
    incomplete: bool,
    over: Over,
    kept: Kept,
}

fn changed_range<'a>(old: &str, new: &'a str) -> (Range<usize>, &'a str) {
    let mut p = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(p) || !new.is_char_boundary(p) {
        p -= 1;
    }
    let max = old.len().min(new.len()) - p;
    let mut s = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - s) || !new.is_char_boundary(new.len() - s) {
        s -= 1;
    }
    (p..old.len() - s, &new[p..new.len() - s])
}

const INDEX_WAIT: Duration = Duration::from_secs(10);
const INDEX_WAIT_SHOWN: Duration = Duration::from_millis(500);

const SKIPPED: &str =
    crate::tr_noop!("a link was left unchanged: the new name has # | [ ] ^ or < >");

const TYPST_SKIPPED: &str = crate::tr_noop!(
    "a path was left unchanged: it is put together at run time or its file is now in another workspace folder"
);

const TYPST_UNCLOSED: &str = crate::tr_noop!(
    "its paths were left unchanged: a bracket, a quote, $ or ` in this note is not closed; undo, close it and move the file again"
);

fn skipped_text(note: &Path, unclosed: bool) -> String {
    let typst = FileKind::from_path(note) == FileKind::Typst;
    tr(match typst {
        true if unclosed => TYPST_UNCLOSED,
        true => TYPST_SKIPPED,
        false => SKIPPED,
    })
    .into()
}

fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn can_drop(from: &Path, dir: &Path) -> bool {
    from.parent() != Some(dir) && !dir.starts_with(from)
}

pub fn drop_moves<'a>(
    items: impl Iterator<Item = (&'a Path, &'a str)> + Clone,
    dir: &Path,
    links: Option<bool>,
) -> Vec<Command> {
    let low = |p: &Path| name_of(p).to_lowercase();
    let mut taken: rustc_hash::FxHashSet<String> = items
        .clone()
        .filter(|(p, _)| p.parent() == Some(dir))
        .map(|(_, name)| name.to_lowercase())
        .collect();
    let moving = items.filter(|(p, _)| can_drop(p, dir));
    let (first, again): (Vec<_>, Vec<_>) =
        moving.partition(|(_, name)| taken.insert(name.to_lowercase()));
    let mut to: Vec<_> = first.into_iter().map(|(p, n)| (p, dir.join(n))).collect();
    for (p, name) in again {
        let free = ops::free_path_but(&dir.join(name), p.is_dir(), |q| taken.contains(&low(q)));
        taken.insert(low(&free));
        to.push((p, free));
    }
    if to.len() > 1 {
        let moves = to.into_iter().map(|(from, to)| (from.into(), to));
        return vec![Command::MoveMany {
            moves: moves.collect(),
            links,
            dnd: true,
        }];
    }
    to.into_iter()
        .map(|(from, to)| Command::Move {
            from: from.to_path_buf(),
            to,
            links,
            dnd: true,
            over: Over::No,
        })
        .collect()
}

pub fn mv<U>(state: &mut AppState<U>, from: PathBuf, to: PathBuf, links: Option<bool>, dnd: bool) {
    mv_inner(&mut state.core_mut(), from, to, links, dnd, Over::No);
}

pub(crate) fn mv_inner(
    state: &mut CoreMut<'_>,
    from: PathBuf,
    mut to: PathBuf,
    links: Option<bool>,
    dnd: bool,
    mut over: Over,
) {
    if from == to {
        return;
    }
    if to.starts_with(&from) {
        return state.status.error(tr("Cannot move a folder into itself"));
    }
    let again = || Command::Move {
        from: from.clone(),
        to: to.clone(),
        links,
        dnd,
        over: over.clone(),
    };
    if waits_for_links(state, again) {
        return;
    }
    let asks = links.is_none()
        && !matches!(
            state.config.update_links,
            UpdateLinks::Always | UpdateLinks::Never
        );
    if asks && another_dialog(state) {
        return state.after_saves.push(again());
    }
    let asked = state.pending_move.take_if(|p| {
        let same = std::mem::discriminant(&p.over) == std::mem::discriminant(&over);
        p.from == from && p.to == to && links.is_some() && same
    });
    if let Some(p) = asked {
        return planned(state, p, links, dnd);
    }
    match &over {
        Over::Keep => {
            let free = ops::free_path(&to, from.is_dir());
            over = Over::Kept(std::mem::replace(&mut to, free));
        }
        Over::No if name_taken(state, &from, &to, links, dnd) => return,
        _ => {}
    }
    let incomplete = state.indexer.status().scanning || state.copies.index_behind;
    let index = state.indexer.index();
    let keep = links == Some(false)
        || (links.is_none() && state.config.update_links == UpdateLinks::Never);
    let plan = if keep {
        Some(Default::default())
    } else {
        index
            .try_read()
            .filter(|g| g.len() <= SYNC_NOTES)
            .map(|g| make_plan(&g, &from, &to, &over))
    };
    let pending = move |(plan, kept): (Plan, _), from, to, over| Pending {
        from,
        to,
        plan: Arc::new(plan),
        incomplete,
        over,
        kept: Arc::new(kept),
    };
    if let Some(plan) = plan {
        return planned(state, pending(plan, from, to, over), links, dnd);
    }
    state.status.info(moving(&from));
    let (tx, waker) = (state.relink_tx.clone(), state.waker.clone());
    let runtime = *state.runtime_gen;
    state.copies.moving += 1;
    std::thread::spawn(move || {
        let plan = make_plan(&index.read(), &from, &to, &over);
        let p = pending(plan, from, to, over);
        let _ = tx.send(Done::Planned(runtime, p, links, dnd));
        waker.wake();
    });
}

pub(crate) fn mv_many(
    state: &mut CoreMut<'_>,
    moves: Vec<(PathBuf, PathBuf)>,
    links: Option<bool>,
    dnd: bool,
) {
    let Some((first, _)) = moves.first() else {
        return;
    };
    let update = links.unwrap_or(state.config.update_links != UpdateLinks::Never);
    let text = moving(first);
    let group = Group {
        moves,
        update,
        dnd,
        incomplete: false,
    };
    if waits_for_links(state, || group.command()) {
        return;
    }
    let group = Group {
        incomplete: state.indexer.status().scanning || state.copies.index_behind,
        ..group
    };
    if !update {
        return planned_many(state, group, Plan::default());
    }
    let index = state.indexer.index();
    let small = index.try_read().filter(|g| g.len() <= SYNC_NOTES);
    if let Some(plan) = small.map(|g| Plan::build(&g, &group.moves)) {
        return planned_many(state, group, plan);
    }
    state.status.info(text);
    let (tx, waker) = (state.relink_tx.clone(), state.waker.clone());
    let runtime = *state.runtime_gen;
    state.copies.moving += 1;
    std::thread::spawn(move || {
        let plan = Plan::build(&index.read(), &group.moves);
        let _ = tx.send(Done::PlannedMany(runtime, group, plan));
        waker.wake();
    });
}

impl Group {
    fn command(&self) -> Command {
        Command::MoveMany {
            moves: self.moves.clone(),
            links: Some(self.update),
            dnd: self.dnd,
        }
    }
}

fn planned_many(state: &mut CoreMut<'_>, group: Group, plan: Plan) {
    let mut froms = group.moves.iter().map(|(from, _)| from);
    let saving = froms.find(|from| state.docs.saving_under(from));
    if saving.is_some_and(|from| crate::command::wait_for_saves(state, from, group.command()))
        || waits_for_links(state, || group.command())
    {
        return;
    }
    state.copies.moving += 1;
    state.copies.group = Some(Running {
        runtime: *state.runtime_gen,
        left: group.moves.into_iter(),
        update: group.update,
        dnd: group.dnd,
        incomplete: group.incomplete,
        plan,
        back: Vec::new(),
    });
    move_some(state);
}

fn move_some(state: &mut CoreMut<'_>) {
    let Some(mut run) = state.copies.group.take() else {
        return;
    };
    if state.copies.crossing.is_some() {
        state.copies.group = Some(run);
        return;
    }
    let start = Instant::now();
    let here = run.runtime == *state.runtime_gen;
    while let Some((from, to)) = run.left.as_slice().first().cloned() {
        if here && state.docs.saving_under(&from) {
            state.copies.group = Some(run);
            return;
        }
        run.left.next();
        if !here || name_taken(state, &from, &to, Some(run.update), run.dnd) {
            run.plan.stays(&from);
        } else if let Err(e) = rename_file(state, &from, &to, false) {
            if e.kind() == std::io::ErrorKind::CrossesDevices {
                cross(state, &from, &to, None);
                let rest = std::iter::once((from, to)).chain(run.left);
                run.left = rest.collect::<Vec<_>>().into_iter();
                state.copies.group = Some(run);
                return;
            }
            run.plan.stays(&from);
            cannot_move(state, from, &e);
        } else {
            moved(state, &from, &to, run.dnd);
            run.back.push((to, from));
        }
        if start.elapsed() >= SLICE && run.left() > 0 {
            state.copies.group = Some(run);
            state.waker.wake();
            return;
        }
    }
    state.copies.moving = state.copies.moving.saturating_sub(1);
    if !here {
        let text = tr("Not moved: the workspace changed meanwhile");
        state.status.error(text);
    }
    let Running {
        update,
        dnd,
        incomplete,
        plan,
        back,
        ..
    } = run;
    let Some((last, _)) = back.last() else {
        return;
    };
    if dnd && here {
        show_in_tree(state, last);
    }
    let done = Report {
        prefix: trn("Moved {n} item", "Moved {n} items", back.len()),
        undo: here.then_some(Command::MoveMany {
            moves: back,
            links: Some(update),
            dnd: false,
        }),
        links: 0,
        notes: 0,
        failed: Vec::new(),
        written: Vec::new(),
        incomplete,
    };
    update_links(state, Arc::new(plan), update, done);
}

fn another_dialog(state: &CoreMut<'_>) -> bool {
    let current = state.dialogs.current.as_ref();
    state.dialogs.picking || (current.is_some() && asks_to_wait(current).is_none())
}

pub fn waits_for_index<U>(state: &AppState<U>) -> bool {
    state.copies.index_wait.is_some() && !state.after_saves.is_empty()
}

pub(crate) fn waiting(after_saves: &[Command]) -> Option<&Path> {
    after_saves.iter().find_map(|c| match c {
        Command::Move { from, .. } => Some(from.as_path()),
        Command::MoveMany { moves, .. } => moves.first().map(|(from, _)| from.as_path()),
        _ => None,
    })
}

fn waits_for_links(state: &mut CoreMut<'_>, again: impl FnOnce() -> Command) -> bool {
    let relinking = state.copies.relinking() || state.copies.moving > 0;
    index_caught_up(state);
    if !relinking && !state.copies.index_behind {
        return false;
    }
    if relinking {
        let text = tr("Waiting until the links of the last move are updated…");
        state.status.info(text);
    } else {
        let since = state.copies.index_wait.get_or_insert_with(Instant::now);
        let waited = since.elapsed();
        if waited > INDEX_WAIT {
            return false;
        }
        if waited > INDEX_WAIT_SHOWN {
            let text = tr("Waiting until the index has read the last changes…");
            state.status.info(text);
        }
    }
    let again = again();
    if matches!(again, Command::Move { links: Some(_), .. }) {
        *state.pending_move = None;
    }
    state.after_saves.push(again);
    true
}

fn index_caught_up(state: &mut CoreMut<'_>) {
    if state.indexer.idle() {
        state.copies.index_behind = false;
        state.copies.index_wait = None;
    } else if state.indexer.status().scanning {
        state.copies.index_behind = true;
    }
}

fn moving(from: &Path) -> String {
    let name = from.file_name().unwrap_or_default().to_string_lossy();
    fill(tr("Moving {name}…"), &[("name", &name)])
}

fn tell_apart(from: &Path, to: &Path) {
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if time(from) == time(to)
        && let Ok(f) = std::fs::File::options().append(true).open(from)
    {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
}

fn name_taken(
    state: &mut CoreMut<'_>,
    from: &Path,
    to: &Path,
    links: Option<bool>,
    dnd: bool,
) -> bool {
    let Some(there) = ops::occupied(to) else {
        return false;
    };
    if ops::same_file(from, &there) {
        return dnd;
    }
    let clash = crate::command::Clash::new(from.to_path_buf(), there, Some((links, dnd)));
    crate::command::add_clash(state, clash);
    true
}

fn make_plan(
    index: &Index,
    from: &Path,
    to: &Path,
    over: &Over,
) -> (Plan, rustc_hash::FxHashSet<(PathBuf, String)>) {
    let mut plan = Plan::build(index, &[(from.into(), to.into())]);
    let mut kept = Default::default();
    match over {
        Over::Replace => kept = Plan::links_to(index, to),
        Over::Restore(links) => plan.leave(links),
        _ => {}
    }
    (plan, kept)
}

fn planned(state: &mut CoreMut<'_>, pending: Pending, links: Option<bool>, dnd: bool) {
    let Pending {
        from,
        to,
        plan,
        incomplete,
        over,
        kept,
    } = pending;
    let update = match links {
        Some(b) => b,
        None => match state.config.update_links {
            UpdateLinks::Never => false,
            UpdateLinks::Always => true,
            _ if plan.linking == 0 => true,
            _ => {
                let msg = trn(
                    "Update links in {n} note?",
                    "Update links in {n} notes?",
                    plan.linking,
                );
                let ok = Command::Move {
                    from: from.clone(),
                    to: to.clone(),
                    links: Some(true),
                    dnd,
                    over: over.clone(),
                };
                let alt = Command::Move {
                    from: from.clone(),
                    to: to.clone(),
                    links: Some(false),
                    dnd,
                    over: over.clone(),
                };
                spawn_preview(state, &from, &to, &plan);
                let rows = PREVIEW_ROWS * plan.linking.min(PREVIEW_NOTES)
                    + usize::from(plan.linking > PREVIEW_NOTES);
                *state.pending_move = Some(Pending {
                    from,
                    to,
                    plan,
                    incomplete,
                    over,
                    kept,
                });
                state.dialogs.confirm_choice(
                    tr("Update links"),
                    msg,
                    (tr("Update"), vec![ok]),
                    (tr("Don't update"), vec![alt]),
                    (
                        vec![Command::SetUpdateLinks(UpdateLinks::Always)],
                        vec![Command::SetUpdateLinks(UpdateLinks::Never)],
                    ),
                );
                if let Some(Dialog::Confirm {
                    details,
                    details_rows,
                    ..
                }) = &mut state.dialogs.current
                {
                    (*details, *details_rows) = (tr("Reading the notes…").into(), rows);
                }
                return;
            }
        },
    };
    match &over {
        Over::No if name_taken(state, &from, &to, Some(update), dnd) => return,
        Over::Kept(base) if ops::occupied(&to).is_some() => {
            return state.commands.push(Command::Move {
                from,
                to: base.clone(),
                links: Some(update),
                dnd,
                over: Over::Keep,
            });
        }
        _ => {}
    }
    let again = Command::Move {
        from: from.clone(),
        to: to.clone(),
        links: Some(update),
        dnd,
        over: over.clone(),
    };
    if waits_for_links(state, || again.clone()) {
        return;
    }
    let incomplete = incomplete || state.copies.index_behind;
    let replace = matches!(over, Over::Replace) && ops::occupied(&to).is_some();
    if replace && crate::command::refuse_replace(state, &from, &to) {
        return;
    }
    if crate::command::wait_for_saves(state, &from, again.clone())
        || (replace && crate::command::wait_for_saves(state, &to, again))
    {
        *state.pending_move = Some(Pending {
            from,
            to,
            plan,
            incomplete,
            over,
            kept,
        });
        return;
    }
    if replace {
        let (tx, waker, runtime) = (
            state.relink_tx.clone(),
            state.waker.clone(),
            *state.runtime_gen,
        );
        state.copies.moving += 1;
        std::thread::spawn(move || {
            let res = match std::fs::symlink_metadata(&from) {
                Ok(_) => {
                    tell_apart(&from, &to);
                    ops::trash(&to)
                }
                Err(e) => Err(e),
            };
            let p = Pending {
                from,
                to,
                plan,
                incomplete,
                over: Over::Replaced(kept.clone()),
                kept,
            };
            let _ = tx.send(Done::Cleared(runtime, p, update, dnd, res));
            waker.wake();
        });
        return;
    }
    let replaced = matches!(over, Over::Replaced(_));
    if let Err(e) = rename_file(state, &from, &to, replaced) {
        if e.kind() == std::io::ErrorKind::CrossesDevices {
            let (a, b) = (from.clone(), to.clone());
            let p = Pending {
                from,
                to,
                plan,
                incomplete,
                over,
                kept,
            };
            return cross(state, &a, &b, Some((p, update, dnd)));
        }
        if replaced {
            state.commands.push(Command::RestoreFromTrash(vec![to]));
        }
        return cannot_move(state, from, &e);
    }
    let reload = replaced && state.docs.get(&from).is_none();
    if replaced && !reload {
        state.docs.discard(&to);
    }
    moved(state, &from, &to, dnd);
    if dnd {
        show_in_tree(state, &to);
    }
    if reload {
        state.docs.reload_discarding(&to, state.waker.clone());
    }
    let parent = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
    let prefix = if parent(&from) == parent(&to) {
        fill(
            tr("Renamed {from} to {to}"),
            &[("from", &name_of(&from)), ("to", &name_of(&to))],
        )
    } else {
        fill(
            tr("Moved {name} to {folder}"),
            &[
                ("name", &name_of(&from)),
                ("folder", &name_of(&parent(&to))),
            ],
        )
    };
    let undo = match over {
        Over::Restore(_) => {
            let old = Command::RestoreFromTrash(vec![from]);
            state.commands.push(old);
            None
        }
        over => Some(Command::Move {
            from: to,
            to: from,
            links: Some(update),
            dnd: false,
            over: match over {
                Over::Replaced(kept) => Over::Restore(kept),
                _ => Over::No,
            },
        }),
    };
    let done = Report {
        prefix,
        undo,
        links: 0,
        notes: 0,
        failed: Vec::new(),
        written: Vec::new(),
        incomplete,
    };
    update_links(state, plan, update, done);
}

fn cross(state: &mut CoreMut<'_>, from: &Path, to: &Path, single: Option<(Pending, bool, bool)>) {
    state.copies.crossed = None;
    state.copies.crossing = Some(moving(from));
    state.copies.moving += 1;
    let (tx, waker, runtime) = (
        state.relink_tx.clone(),
        state.waker.clone(),
        *state.runtime_gen,
    );
    let (from, to) = (from.to_path_buf(), to.to_path_buf());
    std::thread::spawn(move || {
        let copy = catch_unwind(AssertUnwindSafe(|| ops::CopyForMove::new(&from, &to)))
            .unwrap_or_else(|_| Err(std::io::Error::other(tr("internal error"))));
        let _ = tx.send(Done::Crossed(runtime, Crossed { from, to, copy }, single));
        waker.wake();
    });
}

fn leave_original(state: &mut CoreMut<'_>, from: &Path) {
    state.copies.moving += 1;
    let (tx, waker, from) = (
        state.relink_tx.clone(),
        state.waker.clone(),
        from.to_path_buf(),
    );
    std::thread::spawn(move || {
        let res = catch_unwind(|| ops::trash(&from))
            .unwrap_or_else(|_| Err(std::io::Error::other(tr("internal error"))));
        let _ = tx.send(Done::Left(from, res));
        waker.wake();
    });
}

fn change_place(state: &mut CoreMut<'_>, from: &Path, to: &Path) -> std::io::Result<()> {
    let ours = |c: &mut Crossed| c.from == from && c.to == to;
    if let Some(c) = state.copies.crossed.take_if(ours) {
        c.copy?.take_place()?;
        leave_original(state, from);
        return Ok(());
    }
    #[cfg(test)]
    if let Some(d) = &state.copies.other_drive
        && from.starts_with(d) != to.starts_with(d)
    {
        return Err(std::io::ErrorKind::CrossesDevices.into());
    }
    ops::rename(from, to)
}

fn rename_file(
    state: &mut CoreMut<'_>,
    from: &Path,
    to: &Path,
    replaced: bool,
) -> std::io::Result<()> {
    let part = |t: &PathBuf| from.starts_with(t) || to.starts_with(t) || t.starts_with(from);
    if state.copies.trashing.iter().any(part) {
        let text = tr("a delete is still running there, try again");
        return Err(std::io::Error::other(text));
    }
    let only_copy = |d: &&crate::docs::Doc| {
        let shown = !d.kind.is_viewed() && state.tabs.is_open(&d.path);
        let gone = d.deleted && !replaced && shown;
        d.path.starts_with(to) && !d.path.starts_with(from) && (d.is_dirty() || gone)
    };
    if let Some(d) = state.docs.iter().find(only_copy) {
        let name = state.workspace.display_path(&d.path);
        return Err(std::io::Error::other(fill(
            tr("the open note {name} has unsaved text, save or close it first"),
            &[("name", &name)],
        )));
    }
    change_place(state, from, to)
}

fn cannot_move(state: &mut CoreMut<'_>, from: PathBuf, error: &std::io::Error) {
    state.status.error_with(
        fill(
            tr("Cannot move {name}: {error}"),
            &[
                ("name", &name_of(&from)),
                ("error", &crate::command::error_text(&error.to_string())),
            ],
        ),
        crate::tr_noop!("Reveal in file manager"),
        Command::RevealInFileManager(from),
    );
}

fn moved(state: &mut CoreMut<'_>, from: &Path, to: &Path, dnd: bool) {
    state.docs.rename(from, to);
    crate::change_history::record(
        state,
        crate::change_history::FileEvent::Renamed(from.into(), to.into()),
    );
    state.tabs.rename_path(from, to);
    if !dnd {
        crate::command::focus_editor_on(state, to);
    }
    let parent = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
    state.tree.invalidate(&parent(from));
    state.tree.invalidate(&parent(to));
    state.indexer.file_changed(from.into());
    state.indexer.file_changed(to.into());
    state.copies.index_behind = true;
    state.modules.on_save(from);
    state.modules.on_save(to);
}

fn show_in_tree(state: &mut CoreMut<'_>, to: &Path) {
    state.tree.reveal(to);
    *state.reveal_request = Some(to.into());
}

fn update_links(state: &mut CoreMut<'_>, plan: Arc<Plan>, update: bool, mut done: Report) {
    let mut closed = Vec::new();
    if update && plan.unread > 0 {
        done.prefix.push_str(". ");
        done.prefix.push_str(&trn(
            "Links in {n} online-only note not checked",
            "Links in {n} online-only notes not checked",
            plan.unread,
        ));
    }
    if update {
        for old in &plan.notes {
            match state.docs.get_mut(&plan.new_of(old)) {
                Some(doc) if !doc.read_only => {
                    let r = relink::rewrite(&doc.text, old, &plan);
                    if r.skipped > 0 {
                        let why = skipped_text(old, r.unclosed);
                        done.failed.push((doc.path.clone(), why));
                    }
                    if let Some(text) = r.text {
                        let (range, insert) = changed_range(&doc.text, &text);
                        if doc.apply_edit(range, insert) {
                            doc.indexed_version = doc.version;
                            state.indexer.update_from_text(&doc.path, doc.shared_text());
                            done.links += r.links;
                            done.notes += 1;
                        } else {
                            done.failed
                                .push((doc.path.clone(), tr("could not edit").into()));
                        }
                    }
                }
                Some(doc) => done.failed.push((doc.path.clone(), tr("read-only").into())),
                None => closed.push(old.clone()),
            }
        }
    }
    if closed.is_empty() {
        return finish(state, done);
    }
    let left = state.copies.start_relink(closed.len());
    let (tx, waker) = (state.relink_tx.clone(), state.waker.clone());
    let runtime = *state.runtime_gen;
    std::thread::spawn(move || {
        let write = |note: &Path| relink::rewrite_file(note, &plan);
        let results = rewrite_all(&closed, &write, &left, &*waker);
        for (old, res) in closed.iter().zip(results) {
            match res {
                Ok(r) => {
                    if r.skipped > 0 {
                        let why = skipped_text(old, r.unclosed);
                        done.failed.push((plan.new_of(old), why));
                    }
                    if r.links > 0 {
                        (done.links, done.notes) = (done.links + r.links, done.notes + 1);
                        done.written.push(plan.new_of(old));
                    }
                }
                Err(e) => done.failed.push((plan.new_of(old), e.to_string())),
            }
        }
        let _ = tx.send(Done::Rewritten(runtime, done));
        waker.wake();
    });
}

type Rewrite = std::io::Result<relink::Rewrite>;

fn rewrite_all(
    notes: &[PathBuf],
    write: &(dyn Fn(&Path) -> Rewrite + Sync),
    left: &AtomicUsize,
    waker: &dyn Waker,
) -> Vec<Rewrite> {
    let next = AtomicUsize::new(0);
    let results: Vec<OnceLock<Rewrite>> = notes.iter().map(|_| OnceLock::new()).collect();
    let work = |wakes: bool| {
        let mut woken = Instant::now();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(note) = notes.get(i) else { break };
            let done = catch_unwind(AssertUnwindSafe(|| write(note)));
            let _ = results[i]
                .set(done.unwrap_or_else(|_| Err(std::io::Error::other(tr("internal error")))));
            left.fetch_sub(1, Ordering::Relaxed);
            if wakes && woken.elapsed() > Duration::from_millis(100) {
                woken = Instant::now();
                waker.wake();
            }
        }
    };
    std::thread::scope(|s| {
        for i in 0..WRITERS.min(notes.len()) {
            let work = &work;
            s.spawn(move || work(i == 0));
        }
    });
    results
        .into_iter()
        .filter_map(OnceLock::into_inner)
        .collect()
}

const PREVIEW_NOTES: usize = 8;
const PREVIEW_ROWS: usize = 7;
const PREVIEW_READS: usize = 12;
const PREVIEW_BYTES: u64 = 256 * 1024;

fn clip(s: &str) -> String {
    match s.char_indices().nth(160) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

fn spawn_preview(state: &CoreMut<'_>, from: &Path, to: &Path, plan: &Arc<Plan>) {
    let open: Vec<(PathBuf, Option<String>)> = plan
        .notes
        .iter()
        .take(PREVIEW_READS)
        .map(|p| (p.clone(), state.docs.get(p).map(|d| d.text.clone())))
        .collect();
    let roots = state.workspace.roots.clone();
    let (tx, waker, plan) = (state.relink_tx.clone(), state.waker.clone(), plan.clone());
    let (from, to) = (from.to_path_buf(), to.to_path_buf());
    std::thread::spawn(move || {
        let text = preview(&open, &roots, &plan);
        let _ = tx.send(Done::Details(from, to, text));
        waker.wake();
    });
}

fn preview(notes: &[(PathBuf, Option<String>)], roots: &[PathBuf], plan: &Plan) -> String {
    let mut out = String::new();
    let mut shown = 0;
    for (old, open) in notes {
        if shown == PREVIEW_NOTES {
            break;
        }
        let loaded;
        let text = match open {
            Some(t) => t.as_str(),
            None if std::fs::metadata(old)
                .is_ok_and(|m| iron_sheets_core::tree::online_only(&m)) =>
            {
                continue;
            }
            None => match iron_sheets_core::textio::load_text_bounded(old, PREVIEW_BYTES) {
                Ok(l) => {
                    loaded = l.text;
                    loaded.as_str()
                }
                Err(_) => continue,
            },
        };
        let lines = relink::changed_lines(text, old, plan);
        if lines.is_empty() {
            continue;
        }
        shown += 1;
        let rel = roots
            .iter()
            .find_map(|r| old.strip_prefix(r).ok())
            .unwrap_or(old);
        out.push_str(&format!("{}\n", rel.display()));
        for (n, a, b) in &lines {
            out.push_str(&format!("  {n}: {}\n  → {}\n", clip(a), clip(b)));
        }
    }
    if plan.linking > shown && shown > 0 {
        out.push_str(&trn(
            "… and {n} more note",
            "… and {n} more notes",
            plan.linking - shown,
        ));
    }
    out.trim_end().to_string()
}

pub fn poll<U>(state: &mut AppState<U>) {
    poll_inner(&mut state.core_mut());
}

pub(crate) fn poll_inner(state: &mut CoreMut<'_>) {
    index_caught_up(state);
    move_some(state);
    let mut held = Vec::new();
    while let Ok(done) = state.relink_rx.try_recv() {
        if matches!(
            done,
            Done::Planned(..)
                | Done::PlannedMany(..)
                | Done::Cleared(..)
                | Done::Crossed(..)
                | Done::Left(..)
        ) {
            state.copies.moving = state.copies.moving.saturating_sub(1);
        }
        let mut done = match done {
            Done::Planned(runtime, ..) | Done::PlannedMany(runtime, ..)
                if runtime != *state.runtime_gen =>
            {
                state
                    .status
                    .error(tr("Not moved: the workspace changed meanwhile"));
                continue;
            }
            Done::Cleared(_, p, _, _, Err(e)) => {
                state.status.error(fill(
                    tr("Cannot replace {name}: {error}"),
                    &[("name", &name_of(&p.to)), ("error", &e.to_string())],
                ));
                continue;
            }
            Done::Cleared(runtime, p, update, dnd, Ok(())) => {
                if runtime != *state.runtime_gen {
                    state.commands.push(Command::RestoreFromTrash(vec![p.to]));
                    state
                        .status
                        .error(tr("Not moved: the workspace changed meanwhile"));
                    continue;
                }
                let event = crate::change_history::FileEvent::Trashed(p.to.clone());
                crate::change_history::record(state, event);
                planned(state, p, Some(update), dnd);
                continue;
            }
            Done::Crossed(runtime, crossed, single) => {
                state.copies.crossing = None;
                let here = runtime == *state.runtime_gen;
                state.copies.crossed = here.then_some(crossed);
                match single {
                    Some((p, update, dnd)) if here => planned(state, p, Some(update), dnd),
                    Some((p, ..)) => {
                        if matches!(p.over, Over::Replaced(_)) {
                            state.commands.push(Command::RestoreFromTrash(vec![p.to]));
                        }
                        let text = tr("Not moved: the workspace changed meanwhile");
                        state.status.error(text);
                    }
                    None => move_some(state),
                }
                continue;
            }
            Done::Left(from, res) => {
                if let Some(dir) = from.parent() {
                    state.tree.invalidate(dir);
                }
                state.indexer.file_changed(from.clone());
                state.modules.on_save(&from);
                if let Err(e) = res {
                    state.status.error_with(
                        fill(
                            tr("{name} is moved, but the original is still there: {error}"),
                            &[
                                ("name", &name_of(&from)),
                                ("error", &crate::command::error_text(&e.to_string())),
                            ],
                        ),
                        crate::tr_noop!("Reveal in file manager"),
                        Command::RevealInFileManager(from),
                    );
                }
                continue;
            }
            Done::Planned(..) if another_dialog(state) => {
                held.push(done);
                continue;
            }
            Done::PlannedMany(_, group, plan) => {
                if let Some((first, _)) = group.moves.first() {
                    state.status.clear(&moving(first));
                }
                planned_many(state, group, plan);
                continue;
            }
            Done::Planned(_, p, links, dnd) => {
                state.status.clear(&moving(&p.from));
                planned(state, p, links, dnd);
                continue;
            }
            Done::Details(from, to, text) => {
                if state
                    .pending_move
                    .as_ref()
                    .is_some_and(|p| p.from == from && p.to == to)
                {
                    state.dialogs.set_details(text);
                }
                continue;
            }
            Done::Rewritten(runtime, mut r) => {
                state.copies.relinked();
                if runtime != *state.runtime_gen {
                    r.undo = None;
                }
                r
            }
        };
        for p in std::mem::take(&mut done.written) {
            state.indexer.file_changed(p.clone());
            match state.docs.get(&p).map(super::super::docs::Doc::is_dirty) {
                Some(false) => state.docs.reload_async(&p, state.waker.clone()),
                Some(true) => done.failed.push((
                    p,
                    tr("opened and edited meanwhile; its file changed on disk").into(),
                )),
                None => {}
            }
        }
        finish(state, done);
    }
    state.copies.moving += held.len();
    for done in held {
        let _ = state.relink_tx.send(done);
    }
}

fn finish(state: &mut CoreMut<'_>, done: Report) {
    state.copies.index_behind |= done.links > 0;
    if !done.failed.is_empty() {
        let mut list: Vec<String> = done
            .failed
            .iter()
            .take(NAMED)
            .map(|(p, e)| format!("{} ({e})", name_of(p)))
            .collect();
        if let more @ 1.. = done.failed.len() - list.len() {
            list.push(trn("… and {n} more note", "… and {n} more notes", more));
        }
        let text = fill(
            &trn(
                "Could not update links in {n} note: {list}",
                "Could not update links in {n} notes: {list}",
                done.failed.len(),
            ),
            &[("list", &list.join(", "))],
        );
        state.copies.failed = Some(text.clone());
        state.status.error(text);
    }
    let unchecked = done
        .incomplete
        .then(|| tr("Links not checked: still indexing").to_string());
    let updated = (done.links > 0).then(|| {
        fill(
            tr("Updated {links} in {notes}"),
            &[
                ("links", &trn("{n} link", "{n} links", done.links)),
                ("notes", &trn("{n} note", "{n} notes", done.notes)),
            ],
        )
    });
    let text = [
        Some(done.prefix).filter(|p| !p.is_empty()),
        updated,
        unchecked,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(". ");
    if !text.is_empty() {
        state.notify(text, done.undo.map(|c| (tr("Undo"), c)), 8);
    }
}

#[cfg(test)]
mod group_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_range_is_minimal_and_on_char_boundaries() {
        assert_eq!(changed_range("a [[old]] b", "a [[new]] b"), (4..7, "new"));
        assert_eq!(changed_range("x", "x"), (1..1, ""));
        assert_eq!(changed_range("aäb", "aöb"), (1..3, "ö"));
        assert_eq!(changed_range("abab", "ab"), (2..4, ""));
    }

    #[test]
    fn drop_rules() {
        let p = Path::new;
        assert!(!can_drop(p("/r/a/x.md"), p("/r/a")));
        assert!(!can_drop(p("/r/a"), p("/r/a")));
        assert!(!can_drop(p("/r/a"), p("/r/a/b")));
        assert!(can_drop(p("/r/a"), p("/r/ab")));
        assert!(can_drop(p("/r/a/x.md"), p("/r/b")));
    }

    #[test]
    fn a_move_waits_for_the_index_with_a_message_but_not_for_ever() {
        let (_t, mut st) = crate::test_support::state_with(&[("a.md", ""), ("b.md", "")]);
        assert!(st.indexer.wait_idle(Duration::from_secs(10)));
        let index = st.indexer.index();
        let stuck = index.read();
        let (a, b) = (st.vault_path("a.md"), st.vault_path("b.md"));
        let (c, d) = (st.vault_path("c.md"), st.vault_path("d.md"));
        mv(&mut st, a, c.clone(), Some(false), false);
        assert!(c.exists());
        let again = |st: &mut AppState, waited: u64| {
            st.after_saves.clear();
            st.copies.index_wait = Instant::now().checked_sub(Duration::from_secs(waited));
            mv(st, b.clone(), d.clone(), Some(false), false);
        };
        again(&mut st, 2);
        assert!(b.exists() && st.after_saves.len() == 1);
        let text = &st.status.current().unwrap().text;
        assert_eq!(text, "Waiting until the index has read the last changes…");
        again(&mut st, 11);
        assert!(d.exists() && st.after_saves.is_empty());
        let text = &st.notice.as_ref().unwrap().text;
        assert!(
            text.ends_with("Links not checked: still indexing"),
            "{text}"
        );
        drop(stuck);
        assert!(st.indexer.wait_idle(Duration::from_secs(10)));
        poll(&mut st);
        assert!(!st.copies.index_behind && st.copies.index_wait.is_none());
    }

    fn pump(st: &mut AppState) {
        for _ in 0..200 {
            poll(st);
            if st.notice.is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn a_move_during_a_scan_waits_and_then_updates_the_links() {
        let (_t, mut st) = crate::test_support::state_with(&[("old.md", "x"), ("a.md", "[[old]]")]);
        st.config.update_links = UpdateLinks::Always;
        let (old, new) = (st.vault_path("old.md"), st.vault_path("new.md"));
        let index = st.indexer.index();
        let stuck = index.read();
        st.indexer.rescan();
        mv(&mut st, old.clone(), new.clone(), None, false);
        assert!(old.exists() && st.after_saves.len() == 1);
        drop(stuck);
        assert!(st.indexer.wait_idle(Duration::from_secs(10)));
        st.after_saves.clear();
        mv(&mut st, old, new.clone(), None, false);
        assert!(new.exists());
        pump(&mut st);
        let linked = std::fs::read_to_string(st.vault_path("a.md")).unwrap();
        assert_eq!(linked, "[[new]]");
        let text = &st.notice.as_ref().unwrap().text;
        assert!(!text.contains("not checked"), "{text}");
    }

    #[test]
    fn move_rewrites_open_and_closed_notes() {
        let files = [
            ("old.md", "x"),
            ("open.md", "see [[old]]"),
            ("closed.md", "\u{feff}a [[old|al]]\r\n"),
            ("sub/keep.md", "none"),
        ];
        let (_t, mut st) = crate::test_support::state_with(&files);
        let (old, new) = (st.vault_path("old.md"), st.vault_path("sub/new.md"));
        st.config.update_links = UpdateLinks::Always;
        st.docs.open(&st.vault_path("open.md")).unwrap();
        mv(&mut st, old.clone(), new.clone(), None, true);
        assert!(new.exists() && !old.exists());
        pump(&mut st);
        let open = st.docs.get(&st.vault_path("open.md")).unwrap();
        assert_eq!(open.text, "see [[new]]");
        assert!(open.is_dirty(), "edited through the buffer, not on disk");
        assert_eq!(
            std::fs::read(st.vault_path("open.md")).unwrap(),
            b"see [[old]]"
        );
        assert_eq!(
            std::fs::read(st.vault_path("closed.md")).unwrap(),
            b"\xEF\xBB\xBFa [[new|al]]\r\n"
        );
        let n = st.notice.as_ref().unwrap();
        assert_eq!(n.text, "Moved old.md to sub. Updated 2 links in 2 notes");
        assert!(n.action.is_some());
    }

    #[test]
    fn a_big_workspace_plans_a_move_off_the_ui_thread() {
        let (_t, mut st) = crate::test_support::state_with_many(SYNC_NOTES + 1);
        let (old, new) = (
            st.vault_path("f000/Note Ünï 00000.md"),
            st.vault_path("new.md"),
        );
        let linking = st.vault_path("f001/Note Ünï 00001.md");
        std::fs::write(&linking, "[[Note Ünï 00000]]").unwrap();
        st.indexer.file_changed(linking.clone());
        assert!(st.indexer.wait_idle(std::time::Duration::from_secs(10)));
        st.config.update_links = UpdateLinks::Always;
        mv(&mut st, old.clone(), new.clone(), None, false);
        assert!(old.exists(), "the plan comes first");
        assert_eq!(
            st.status.current().map(|m| m.text.as_str()),
            Some("Moving Note Ünï 00000.md…")
        );
        pump(&mut st);
        assert!(new.exists() && !old.exists());
        assert_eq!(std::fs::read_to_string(&linking).unwrap(), "[[new]]");
        st.notice = None;
        assert!(st.indexer.wait_idle(std::time::Duration::from_secs(10)));
        mv(&mut st, new, old.clone(), Some(false), false);
        assert!(old.exists(), "no links to update, no plan");
    }

    #[test]
    fn the_moving_line_goes_when_the_links_question_opens() {
        let (_t, mut st) = crate::test_support::state_with_many(SYNC_NOTES + 1);
        let old = st.vault_path("f000/Note \u{dc}n\u{ef} 00000.md");
        let linking = st.vault_path("f001/Note \u{dc}n\u{ef} 00001.md");
        std::fs::write(&linking, "[[Note \u{dc}n\u{ef} 00000]]").unwrap();
        st.indexer.file_changed(linking);
        assert!(st.indexer.wait_idle(std::time::Duration::from_secs(10)));
        st.config.update_links = UpdateLinks::Ask;
        let new = st.vault_path("new.md");
        mv(&mut st, old.clone(), new, None, false);
        assert!(st.status.current().is_some());
        let t = std::time::Instant::now();
        while st.dialogs.current.is_none() {
            assert!(t.elapsed() < std::time::Duration::from_secs(10));
            std::thread::sleep(std::time::Duration::from_millis(1));
            poll(&mut st);
        }
        assert!(st.status.current().is_none(), "nothing moves yet");
        assert!(old.exists());
    }

    #[test]
    fn a_planned_move_checks_the_state_it_lands_in() {
        let (_t, mut st) = crate::test_support::state_with_many(SYNC_NOTES + 1);
        st.config.update_links = UpdateLinks::Always;
        let old = st.vault_path("f000/Note \u{dc}n\u{ef} 00000.md");
        let new = st.vault_path("new.md");
        let plan = |st: &mut AppState| {
            mv(st, old.clone(), new.clone(), None, false);
            let t = std::time::Instant::now();
            while st.relink_rx.is_empty() {
                assert!(t.elapsed() < std::time::Duration::from_secs(10));
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        plan(&mut st);
        st.runtime_gen += 1;
        poll(&mut st);
        assert!(old.exists(), "the workspace is another one now");
        assert!(st.status.current().is_some() && st.relink_rx.is_empty());
        plan(&mut st);
        st.dialogs
            .confirm("Other", "question".into(), "OK", Vec::new());
        poll(&mut st);
        assert!(old.exists(), "waits for the open dialog");
        st.dialogs.current = None;
        poll(&mut st);
        assert!(new.exists() && !old.exists());
    }

    #[test]
    #[ignore = "perf measurement"]
    fn ui_thread_time_of_a_move_and_a_search_at_50k_notes() {
        let (_t, mut st) = crate::test_support::state_with_many(50_000);
        let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
        st.config.update_links = UpdateLinks::Always;
        let mut m = crate::sidebar::search_model::SearchModel::default();
        m.query = "N1".into();
        let search = [(); 3].map(|()| {
            let t = std::time::Instant::now();
            m.start(&st);
            ms(t)
        });
        let t = std::time::Instant::now();
        let (from, to) = (st.vault_path("f000"), st.vault_path("g000"));
        mv(&mut st, from, to.clone(), None, true);
        let started = ms(t);
        let mut poll_ms = 0f64;
        while st.notice.is_none() {
            assert!(t.elapsed() < std::time::Duration::from_secs(30));
            let p = std::time::Instant::now();
            poll(&mut st);
            poll_ms = poll_ms.max(ms(p));
            std::thread::sleep(std::time::Duration::from_micros(100));
        }
        assert!(to.exists());
        println!(
            "PERF 50k notes: search start {search:.2?} ms, move of a folder: UI thread {started:.2} ms, longest poll {poll_ms:.2} ms, done after {:.1} ms",
            ms(t)
        );
    }

    #[test]
    fn failed_link_updates_are_listed_in_the_order_of_the_paths() {
        let files: Vec<(String, &str)> = (10..90)
            .map(|i| (format!("n{i}.md"), "[[old]]"))
            .chain([("old.md".into(), "x")])
            .collect();
        let refs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (&**p, *t)).collect();
        let (_t, mut st) = crate::test_support::state_with(&refs);
        for n in [80, 30, 60, 50, 40] {
            let p = st.vault_path(&format!("n{n}.md"));
            let mut only = std::fs::metadata(&p).unwrap().permissions();
            only.set_readonly(true);
            std::fs::set_permissions(&p, only).unwrap();
        }
        st.config.update_links = UpdateLinks::Always;
        let (old, new) = (st.vault_path("old.md"), st.vault_path("new.md"));
        mv(&mut st, old, new, None, false);
        pump(&mut st);
        let text = st.status.current().unwrap().text.clone();
        let at = [30, 40, 50, 60, 80].map(|n| text.find(&format!("n{n}.md")).expect("named"));
        assert!(at.is_sorted(), "{text}");
        assert_eq!(
            st.notice.as_ref().unwrap().text,
            "Renamed old.md to new.md. Updated 75 links in 75 notes"
        );
    }

    #[test]
    fn a_panic_while_a_link_is_updated_is_an_error_of_that_note() {
        let notes = ["a.md", "b.md", "c.md"].map(PathBuf::from);
        let write = |p: &Path| match p.to_str() {
            Some("b.md") => panic!("odd note"),
            _ => Ok(relink::Rewrite::default()),
        };
        let left = AtomicUsize::new(3);
        let done = rewrite_all(&notes, &write, &left, &crate::test_support::NoopWaker);
        assert!(done.len() == 3 && done[1].is_err() && done[2].is_ok());
        assert_eq!(left.into_inner(), 0);
    }

    #[test]
    #[ignore = "perf measurement; set TMPDIR to a folder on a real disk"]
    fn time_to_update_the_links_of_2000_notes() {
        let files: Vec<(String, String)> = (0..2_000)
            .map(|i| {
                (
                    format!("f{:02}/n{i}.md", i % 50),
                    format!("# N{i}\n\n[[old]]\n"),
                )
            })
            .collect();
        let mut refs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (&**p, &**t)).collect();
        refs.push(("old.md", "x"));
        let (_t, mut st) = crate::test_support::state_with(&refs);
        st.config.update_links = UpdateLinks::Always;
        let (old, new) = (st.vault_path("old.md"), st.vault_path("new.md"));
        let t = std::time::Instant::now();
        mv(&mut st, old, new, None, false);
        while st.notice.is_none() {
            assert!(t.elapsed() < std::time::Duration::from_secs(300));
            std::thread::sleep(std::time::Duration::from_millis(1));
            poll(&mut st);
        }
        println!(
            "PERF links of 2,000 notes: {:.2} s ({})",
            t.elapsed().as_secs_f64(),
            st.notice.as_ref().map_or("", |n| &n.text)
        );
    }

    #[test]
    fn ask_never_and_refused_moves() {
        let (_t, mut st) = crate::test_support::state_with(&[
            ("old.md", "x"),
            ("a.md", "[[old]]"),
            ("d/x.md", ""),
        ]);
        let (old, new) = (st.vault_path("old.md"), st.vault_path("d/new.md"));
        mv(&mut st, old.clone(), new.clone(), None, false);
        assert!(
            matches!(
                &st.dialogs.current,
                Some(crate::dialogs::Dialog::Confirm { alt, .. }) if !alt.is_empty()
            ),
            "asks first"
        );
        assert!(old.exists(), "nothing moved before the answer");
        st.dialogs.current = None;
        st.config.update_links = UpdateLinks::Never;
        mv(&mut st, old, new, None, false);
        assert_eq!(
            std::fs::read_to_string(st.vault_path("a.md")).unwrap(),
            "[[old]]"
        );
        let d = st.vault_path("d");
        mv(&mut st, d.clone(), d.join("x.md"), None, false);
        assert!(d.exists());
    }

    #[test]
    fn a_long_list_of_failures_ends_with_their_number() {
        let (_t, mut st) = crate::test_support::state_with(&[]);
        let failed = (0..NAMED + 3).map(|i| (format!("n{i}.md").into(), "boom".into()));
        let done = Report {
            prefix: String::new(),
            undo: None,
            links: 0,
            notes: 0,
            failed: failed.collect(),
            written: vec![],
            incomplete: false,
        };
        finish(&mut st.core_mut(), done);
        let text = &st.status.current().unwrap().text;
        assert!(text.contains("in 203 notes") && text.contains("n199.md (boom)"));
        assert!(text.ends_with("… and 3 more notes") && !text.contains("n200.md"));
    }

    #[cfg(windows)]
    #[test]
    fn a_rename_names_the_online_only_notes_it_could_not_check() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_t, mut st) = crate::test_support::state_with(&[("old.md", "x"), ("far.md", "")]);
        let far = st.vault_path("far.md");
        std::fs::remove_file(&far).unwrap();
        let mut offline = std::fs::OpenOptions::new();
        offline.write(true).create_new(true).attributes(0x1000);
        std::io::Write::write_all(&mut offline.open(&far).unwrap(), b"[[old]]").unwrap();
        st.indexer.file_changed(far);
        assert!(st.indexer.wait_idle(Duration::from_secs(10)));
        st.config.update_links = UpdateLinks::Always;
        let (old, new) = (st.vault_path("old.md"), st.vault_path("new.md"));
        mv(&mut st, old, new, None, false);
        pump(&mut st);
        assert_eq!(
            st.notice.as_ref().unwrap().text,
            "Renamed old.md to new.md. Links in 1 online-only note not checked"
        );
    }

    #[test]
    fn unchecked_index_and_failures_are_reported() {
        let (_t, mut st) = crate::test_support::state_with(&[("a.md", "x")]);
        let done = Report {
            prefix: String::new(),
            undo: None,
            links: 0,
            notes: 0,
            failed: vec![(PathBuf::from("/v/n.md"), "boom".into())],
            written: vec![],
            incomplete: true,
        };
        finish(&mut st.core_mut(), done);
        assert_eq!(
            st.notice.as_ref().unwrap().text,
            "Links not checked: still indexing"
        );
        assert!(st.status.current().unwrap().text.contains("n.md (boom)"));
    }

    #[test]
    fn open_note_is_reloaded_or_reported_after_a_background_rewrite() {
        let (_t, mut st) = crate::test_support::state_with(&[
            ("old.md", "x"),
            ("c.md", "[[old]]"),
            ("d.md", "[[old]]"),
        ]);
        let (c, d) = (st.vault_path("c.md"), st.vault_path("d.md"));
        st.config.update_links = UpdateLinks::Always;
        let (old, new) = (st.vault_path("old.md"), st.vault_path("new.md"));
        mv(&mut st, old, new, None, false);
        pump(&mut st);
        st.docs.open(&c).unwrap();
        st.docs.open(&d).unwrap();
        st.docs.get_mut(&d).unwrap().apply_edit(0..0, "z");
        let done = Report {
            prefix: String::new(),
            undo: None,
            links: 1,
            notes: 2,
            failed: vec![],
            written: vec![c.clone(), d.clone()],
            incomplete: false,
        };
        std::fs::write(&c, "[[new]]").unwrap();
        st.relink_tx
            .send(Done::Rewritten(st.runtime_gen, done))
            .unwrap();
        poll(&mut st);
        let t = std::time::Instant::now();
        while st.docs.reloading() > 0 {
            assert!(t.elapsed() < std::time::Duration::from_secs(10));
            let failed = st.docs.poll_reloads(&st.waker.clone()).failed;
            assert!(failed.is_empty());
        }
        assert_eq!(st.docs.get(&c).unwrap().text, "[[new]]");
        assert!(
            st.docs.get(&d).unwrap().text.starts_with('z'),
            "unsaved edits are kept"
        );
        assert!(st.status.current().unwrap().text.contains("d.md"));
    }

    #[test]
    fn answer_uses_the_plan_of_the_question_and_same_path_is_silent() {
        let (_t, mut st) = crate::test_support::state_with(&[
            ("old.md", "x"),
            ("a.md", "[[old]]"),
            ("d/x.md", ""),
        ]);
        let (old, new) = (st.vault_path("old.md"), st.vault_path("d/new.md"));
        mv(&mut st, old.clone(), new.clone(), None, false);
        assert!(st.pending_move.is_some());
        mv(&mut st, old.clone(), new, Some(true), false);
        assert!(st.pending_move.is_none() && st.status.current().is_none());
        mv(&mut st, old.clone(), old, None, false);
        assert!(st.status.current().is_none());
    }

    #[test]
    fn the_ask_dialog_reads_the_change_preview_off_the_ui_thread() {
        let (_t, mut st) =
            crate::test_support::state_with(&[("old.md", "x"), ("a.md", "see [[old]] here")]);
        let (old, new) = (st.vault_path("old.md"), st.vault_path("new.md"));
        mv(&mut st, old, new, None, false);
        let details = |st: &AppState| match &st.dialogs.current {
            Some(crate::dialogs::Dialog::Confirm { details, .. }) => details.clone(),
            _ => String::new(),
        };
        assert_eq!(details(&st), "Reading the notes…");
        let t = std::time::Instant::now();
        while details(&st) == "Reading the notes…" && t.elapsed().as_secs() < 5 {
            poll(&mut st);
            std::thread::yield_now();
        }
        assert_eq!(
            details(&st),
            "a.md\n  1: see [[old]] here\n  → see [[new]] here"
        );
    }
}
