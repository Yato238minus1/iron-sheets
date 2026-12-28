use crate::command::Command;
use crate::i18n::{fill, tr, trn};
use crate::state::{AppState, CoreMut};
use iron_sheets_core::config::UpdateLinks;
use iron_sheets_core::index::Index;
use iron_sheets_core::ops;
use iron_sheets_core::relink::{self, Plan};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SYNC_NOTES: usize = 1_000;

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
    Cleared(u64, Pending, bool, bool, std::io::Result<()>),
    Rewritten(Report),
    Details(PathBuf, PathBuf, String),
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

const SKIPPED: &str =
    crate::tr_noop!("a link was left unchanged: the new name has # | [ ] ^ or < >");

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
    let asked = state.pending_move.take().filter(|p| {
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
        Over::No if dnd && name_taken(state, &from, &to, links) => return,
        _ => {}
    }
    let incomplete = state.indexer.status().scanning;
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
    std::thread::spawn(move || {
        let plan = make_plan(&index.read(), &from, &to, &over);
        let p = pending(plan, from, to, over);
        let _ = tx.send(Done::Planned(runtime, p, links, dnd));
        waker.wake();
    });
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

fn name_taken(state: &mut CoreMut<'_>, from: &Path, to: &Path, links: Option<bool>) -> bool {
    let Some(there) = ops::occupied(to) else {
        return false;
    };
    if !ops::same_file(from, &there) {
        let clash = crate::command::Clash::new(from.to_path_buf(), there, Some(links));
        crate::command::add_clash(state, clash);
    }
    true
}

fn make_plan(
    index: &Index,
    from: &Path,
    to: &Path,
    over: &Over,
) -> (Plan, rustc_hash::FxHashSet<(PathBuf, String)>) {
    let mut plan = Plan::build(index, from, to);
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
                set_details(state, tr("Reading the notes…").to_string());
                return;
            }
        },
    };
    match &over {
        Over::No if dnd && name_taken(state, &from, &to, Some(update)) => return,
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
    let res = if replaced && state.docs.get(&to).is_some_and(crate::docs::Doc::is_dirty) {
        Err(std::io::Error::other(tr(
            "it has unsaved changes, save or close it first",
        )))
    } else {
        ops::rename(&from, &to)
    };
    if let Err(e) = res {
        if replaced {
            state.commands.push(Command::RestoreFromTrash(to));
        }
        return state.status.error_with(
            fill(tr("Cannot move: {error}"), &[("error", &e.to_string())]),
            crate::tr_noop!("Reveal in file manager"),
            Command::RevealInFileManager(from),
        );
    }
    let reload = replaced && state.docs.get(&from).is_none();
    if replaced && !reload {
        state.docs.remove(&to);
    }
    state.docs.rename(&from, &to);
    if reload {
        state.docs.reload_discarding(&to, state.waker.clone());
    }
    crate::change_history::record(
        state,
        crate::change_history::FileEvent::Renamed(from.clone(), to.clone()),
    );
    state.tabs.rename_path(&from, &to);
    if !dnd {
        crate::command::focus_editor_on(state, &to);
    }
    let parent = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
    state.tree.invalidate(&parent(&from));
    state.tree.invalidate(&parent(&to));
    state.indexer.file_changed(from.clone());
    state.indexer.file_changed(to.clone());
    state.modules.on_save(&from);
    state.modules.on_save(&to);
    let mut done = Report {
        prefix: String::new(),
        undo: None,
        links: 0,
        notes: 0,
        failed: Vec::new(),
        written: Vec::new(),
        incomplete,
    };
    if dnd {
        state.tree.set_expanded(&parent(&to), true);
        state.tree.reveal(&to);
        *state.reveal_request = Some(to.clone());
        done.prefix = fill(
            tr("Moved {name} to {folder}"),
            &[
                ("name", &name_of(&from)),
                ("folder", &name_of(&parent(&to))),
            ],
        );
        done.undo = Some(Command::Move {
            from: to,
            to: from,
            links: Some(update),
            dnd: false,
            over: match over {
                Over::Replaced(kept) => Over::Restore(kept),
                _ => Over::No,
            },
        });
    } else if let Over::Restore(_) = over {
        state.commands.push(Command::RestoreFromTrash(from));
    }
    let mut closed = Vec::new();
    if update {
        for old in &plan.notes {
            match state.docs.get_mut(&plan.new_of(old)) {
                Some(doc) if !doc.read_only => {
                    let r = relink::rewrite(&doc.text, old, &plan);
                    if r.skipped > 0 {
                        done.failed.push((doc.path.clone(), tr(SKIPPED).into()));
                    }
                    if let Some(text) = r.text {
                        let (range, insert) = changed_range(&doc.text, &text);
                        if doc.apply_edit(range, insert) {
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
    let (tx, waker) = (state.relink_tx.clone(), state.waker.clone());
    std::thread::spawn(move || {
        for old in closed {
            match relink::rewrite_file(&old, &plan) {
                Ok((n, skipped)) => {
                    if skipped > 0 {
                        done.failed.push((plan.new_of(&old), tr(SKIPPED).into()));
                    }
                    if n > 0 {
                        (done.links, done.notes) = (done.links + n, done.notes + 1);
                        done.written.push(plan.new_of(&old));
                    }
                }
                Err(e) => done.failed.push((plan.new_of(&old), e.to_string())),
            }
        }
        let _ = tx.send(Done::Rewritten(done));
        waker.wake();
    });
}

const PREVIEW_NOTES: usize = 8;
const PREVIEW_READS: usize = 12;
const PREVIEW_BYTES: u64 = 256 * 1024;

fn clip(s: &str) -> String {
    match s.char_indices().nth(160) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

fn set_details(state: &mut CoreMut<'_>, text: String) {
    if let Some(crate::dialogs::Dialog::Confirm { details, .. }) = state.dialogs.current.as_mut() {
        *details = text;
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

fn poll_inner(state: &mut CoreMut<'_>) {
    let mut held = Vec::new();
    while let Ok(done) = state.relink_rx.try_recv() {
        let mut done = match done {
            Done::Planned(runtime, ..) if runtime != *state.runtime_gen => {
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
                    state.commands.push(Command::RestoreFromTrash(p.to));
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
            Done::Planned(..) if state.dialogs.current.is_some() => {
                held.push(done);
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
                    set_details(state, text);
                }
                continue;
            }
            Done::Rewritten(r) => r,
        };
        for p in std::mem::take(&mut done.written) {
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
    for done in held {
        let _ = state.relink_tx.send(done);
    }
}

fn finish(state: &mut CoreMut<'_>, done: Report) {
    if !done.failed.is_empty() {
        let list: Vec<String> = done
            .failed
            .iter()
            .take(3)
            .map(|(p, e)| format!("{} ({e})", name_of(p)))
            .collect();
        let more = if done.failed.len() > 3 { ", ..." } else { "" };
        state.status.error(fill(
            &trn(
                "Could not update links in {n} note: {list}",
                "Could not update links in {n} notes: {list}",
                done.failed.len(),
            ),
            &[("list", &format!("{}{more}", list.join(", ")))],
        ));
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
        st.relink_tx.send(Done::Rewritten(done)).unwrap();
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
