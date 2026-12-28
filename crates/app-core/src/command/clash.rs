use super::copy::{CopyHow, name_of};
use super::*;
use crate::i18n::trn;
use crate::sidebar::moves::Over;
use iron_sheets_core::config::NameConflict;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clash {
    from: PathBuf,
    to: PathBuf,
    moved: Option<(Option<bool>, bool)>,
    files: bool,
    alone: bool,
    rename: bool,
}

impl Clash {
    pub(crate) fn new(from: PathBuf, to: PathBuf, moved: Option<(Option<bool>, bool)>) -> Clash {
        Clash {
            files: !from.is_dir() && !to.is_dir(),
            from,
            to,
            moved,
            alone: false,
            rename: false,
        }
    }

    fn remembers(&self) -> bool {
        self.moved.is_none_or(|(_, dnd)| dnd)
    }
}

fn go(state: &mut CoreMut<'_>, group: Vec<Clash>, over: &Over, how: CopyHow) {
    let mut copies = Vec::new();
    let mut dir = PathBuf::new();
    for c in group {
        match c.moved {
            Some((links, dnd)) => state.commands.push(Command::Move {
                from: c.from,
                to: c.to,
                links,
                dnd,
                over: over.clone(),
            }),
            None => {
                dir = parent_of(&c.to);
                copies.push(c.from);
            }
        }
    }
    if !copies.is_empty() {
        state.commands.push(Command::CopyInto {
            dir,
            paths: copies,
            how,
        });
    }
}

pub(crate) fn add(state: &mut CoreMut<'_>, clash: Clash) {
    state.copies.clashes.push(clash);
    state.waker.wake();
}

pub(super) fn poll(state: &mut CoreMut<'_>) {
    let moving = state.copies.group.is_some();
    if moving || state.dialogs.current.is_some() || state.copies.clashes.is_empty() {
        return;
    }
    if !state.commands.is_empty() {
        state.waker.wake();
        return;
    }
    let first = state.copies.clashes.remove(0);
    if first.rename {
        return prompt(state, first);
    }
    let mut group = vec![first];
    if !group[0].alone {
        let (same, rest) = std::mem::take(&mut state.copies.clashes)
            .into_iter()
            .partition(|c| {
                let a = &group[0];
                (c.files, c.alone, c.rename, c.remembers(), c.to.parent())
                    == (a.files, a.alone, a.rename, a.remembers(), a.to.parent())
            });
        state.copies.clashes = rest;
        group.extend::<Vec<Clash>>(same);
    }
    match state.config.name_conflict {
        NameConflict::Ask => ask(state, group),
        _ if !group[0].remembers() => ask(state, group),
        NameConflict::Replace if !group[0].files => ask(state, group),
        c => answer(state, group, Some(c)),
    }
}

fn ask(state: &mut CoreMut<'_>, group: Vec<Clash>) {
    let folder = name_of(&parent_of(&group[0].to));
    let names: Vec<String> = group.iter().map(|c| name_of(&c.to)).collect();
    let mut message = match names.as_slice() {
        [name] => fill(
            tr("\"{name}\" already exists in {folder}."),
            &[("name", name), ("folder", &folder)],
        ),
        _ => fill(
            &trn(
                "{n} name already exists in {folder}.",
                "{n} names already exist in {folder}.",
                names.len(),
            ),
            &[("folder", &folder)],
        ),
    };
    let files = group[0].files;
    if files {
        message.push(' ');
        message.push_str(tr("Replace moves the old file to the trash."));
    }
    let many = group.len() > 1;
    let choice = |c| vec![Command::AnswerClash(group.clone(), Some(c))];
    let remember = |c| vec![Command::SetNameConflict(c)];
    state.dialogs.confirm_dont_ask(
        tr("Name already exists"),
        message,
        tr("Keep both"),
        choice(NameConflict::Keep),
        remember(NameConflict::Keep),
    );
    if files {
        state.dialogs.also_remember(
            tr("Replace"),
            choice(NameConflict::Replace),
            remember(NameConflict::Replace),
        );
    }
    state.dialogs.also_remember(
        tr("Rename"),
        choice(NameConflict::Rename),
        remember(NameConflict::Rename),
    );
    if !group[0].remembers()
        && let Some(Dialog::Confirm { dont_ask, .. }) = &mut state.dialogs.current
    {
        *dont_ask = None;
    }
    if many {
        state.dialogs.set_link(
            tr("Decide for each one"),
            vec![Command::AnswerClash(group.clone(), None)],
        );
        state.dialogs.set_details(names.join("\n"));
    }
}

pub(super) fn answer(state: &mut CoreMut<'_>, group: Vec<Clash>, how: Option<NameConflict>) {
    match how {
        None | Some(NameConflict::Ask) => {
            if matches!(&state.dialogs.current, Some(Dialog::Confirm { link: Some((_, c)), .. })
                if matches!(c.as_slice(), [Command::AnswerClash(g, None)] if *g == group))
            {
                state.dialogs.current = None;
            }
            let each = group.into_iter().map(|c| Clash { alone: true, ..c });
            state.copies.clashes.splice(0..0, each);
        }
        Some(NameConflict::Rename) => {
            let each = group.into_iter().map(|c| Clash { rename: true, ..c });
            state.copies.clashes.splice(0..0, each);
        }
        Some(NameConflict::Keep) => go(state, group, &Over::Keep, CopyHow::Keep),
        Some(NameConflict::Replace) => {
            let mut taken: Vec<PathBuf> = Vec::new();
            let mut replace = Vec::new();
            for c in group {
                if refuse_replace(state, &c.from, &c.to) {
                    continue;
                }
                if c.moved.is_some() && taken.contains(&c.to) {
                    go(state, vec![c], &Over::Keep, CopyHow::Keep);
                } else {
                    taken.push(c.to.clone());
                    replace.push(c);
                }
            }
            go(state, replace, &Over::Replace, CopyHow::Replace);
        }
    }
    state.waker.wake();
}

#[cfg(feature = "collab")]
fn shared(state: &CoreMut<'_>, path: &Path) -> bool {
    state
        .docs
        .get(path)
        .is_some_and(super::super::docs::Doc::is_shared)
}

#[cfg(not(feature = "collab"))]
fn shared(_: &CoreMut<'_>, _: &Path) -> bool {
    false
}

pub(crate) fn refuse_replace(state: &mut CoreMut<'_>, from: &Path, to: &Path) -> bool {
    let why = if from.is_dir() || to.is_dir() {
        tr("Folders are never replaced")
    } else if state
        .docs
        .get(to)
        .is_some_and(super::super::docs::Doc::is_dirty)
    {
        tr("it has unsaved changes, save or close it first")
    } else if shared(state, to) {
        tr("it is shared live, stop sharing it first")
    } else {
        return false;
    };
    state.status.error(fill(
        tr("Cannot replace {name}: {error}"),
        &[("name", &name_of(to)), ("error", why)],
    ));
    true
}

fn prompt(state: &mut CoreMut<'_>, c: Clash) {
    let is_dir = c.from.is_dir();
    let free = ops::free_path(&c.to, is_dir);
    let value = if is_dir {
        name_of(&free)
    } else {
        FileKind::note_stem(&free).map_or_else(|| name_of(&free), std::borrow::Cow::into_owned)
    };
    let path = c.to.clone();
    files::prompt_for_name(state, &path, is_dir, &value, PromptAction::Clash(c));
}

pub(super) fn named(state: &mut CoreMut<'_>, mut c: Clash, value: String) {
    let is_dir = c.from.is_dir();
    let Some(name) = files::full_name(state, &c.to, is_dir, value) else {
        return;
    };
    c.to.set_file_name(&name);
    go(state, vec![c], &Over::No, CopyHow::Named(name));
}

#[cfg(test)]
mod tests;
