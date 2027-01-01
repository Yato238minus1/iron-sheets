use crate::command::Command;
use crate::i18n::{fill, tr, trn};
use crate::state::{AppState, CoreMut};
use crossbeam_channel::{Receiver, bounded};
use iron_sheets_core::config::UntitledUnit;
use iron_sheets_core::instance::{self, Claims, Hold, IdleNote, Limit, Lock, Start};
use iron_sheets_core::paths::AppDirs;
use iron_sheets_core::untitled::number_of;
use iron_sheets_core::workspace::{Session, TabState, Workspace, WorkspaceStore};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

const OPEN_AT_ONCE: usize = 10;

pub(crate) const BUSY_WAIT: Duration = Duration::from_millis(if cfg!(test) { 1000 } else { 100 });

#[derive(Default)]
pub struct Instance {
    pub session_elsewhere: bool,
    pub unread: bool,
    pub(crate) save_told: bool,
    pub(crate) claims: Claims,
    pub(crate) skipped: Vec<TabState>,
    trashing: Vec<u32>,
    session: Option<Lock>,
    shown: Option<Lock>,
    takeover_told: bool,
    pub(crate) parked: HashMap<String, Session>,
    start: Start,
    checking: Option<Receiver<Vec<IdleNote>>>,
    due: Vec<IdleNote>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleAnswer {
    Open,
    Keep,
    Trash,
}

impl Instance {
    pub(crate) fn new(dirs: &AppDirs, counts: bool) -> Instance {
        let start = if counts {
            instance::start(&dirs.locks())
        } else {
            Start::default()
        };
        Instance {
            claims: Claims::new(dirs.locks(), start.count),
            start,
            ..Instance::default()
        }
    }

    pub fn idle_checked(&self) -> bool {
        self.checking.is_none()
    }

    pub(crate) fn enter(
        &mut self,
        store: &WorkspaceStore,
        name: &str,
    ) -> std::io::Result<Option<Workspace>> {
        self.session = None;
        self.shown = None;
        self.shown = store.hold_shown(name);
        self.takeover_told = false;
        self.unread = false;
        let hold = store.hold_session(name);
        self.session_elsewhere = matches!(hold, Hold::Taken);
        let stored = store.load_checked(name);
        if stored.is_err() {
            self.session_elsewhere = true;
            self.unread = true;
        } else if let Hold::Mine(f) = hold {
            self.session = Some(f);
        }
        stored
    }

    pub(crate) fn enter_at_start(
        &mut self,
        store: &WorkspaceStore,
        name: &str,
    ) -> std::io::Result<Option<Workspace>> {
        let until = Instant::now() + BUSY_WAIT;
        let mut stored = self.enter(store, name);
        while self.session_elsewhere
            && !self.unread
            && !self.open_elsewhere(store, name, name)
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(10));
            stored = self.enter(store, name);
        }
        stored
    }

    pub fn elsewhere_note(&self) -> &'static str {
        if self.unread {
            return tr(
                "The file of this workspace cannot be read. The tabs of this window are not kept.",
            );
        }
        tr("This workspace is also open in another window. The tabs of this window are not kept.")
    }

    pub fn stop_showing(&mut self) {
        self.shown = None;
    }

    pub(crate) fn open_elsewhere(
        &mut self,
        store: &WorkspaceStore,
        name: &str,
        current: &str,
    ) -> bool {
        if name != current {
            return store.shown_elsewhere(name);
        }
        self.shown = None;
        let taken = store.shown_elsewhere(name);
        self.shown = store.hold_shown(name);
        taken
    }

    pub(crate) fn take_soon(&mut self, n: u32, until: Instant) -> bool {
        while !self.claims.take(n) {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }
}

pub(crate) fn claim(state: &mut CoreMut<'_>, path: &Path) -> bool {
    number_of(&state.tabs.untitled_dir, path).is_none_or(|n| state.instance.claims.take(n))
}

pub(crate) fn keep_claim(state: &mut CoreMut<'_>, path: &Path) {
    let n = number_of(&state.tabs.untitled_dir, path);
    state.instance.trashing.extend(n);
}

pub(crate) fn release_claim(state: &mut CoreMut<'_>, path: &Path) {
    let n = number_of(&state.tabs.untitled_dir, path);
    let held = &mut state.instance.trashing;
    if let Some(i) = held.iter().position(|x| Some(*x) == n) {
        held.swap_remove(i);
    }
}

pub(crate) fn may_open(state: &mut CoreMut<'_>, path: &Path) -> bool {
    let free = state.tabs.is_open(path) || claim(state, path);
    if !free {
        state
            .status
            .error(tr("This untitled note is open in another window"));
    }
    free
}

fn note_text(path: &Path, first_line: &str) -> String {
    let title = crate::command::untitled_title(path);
    match first_line {
        "" => title,
        line => format!("{title}: {line}"),
    }
}

pub(crate) fn ask_parked(state: &mut CoreMut<'_>) {
    let dir = &state.tabs.untitled_dir;
    let mut left = Vec::new();
    for (name, session) in &state.instance.parked {
        for t in &session.tabs {
            let text = std::fs::metadata(&t.path).is_ok_and(|m| m.len() > 0);
            if number_of(dir, &t.path).is_some() && text {
                let line = instance::first_line(&t.path).unwrap_or_default();
                left.push((name.clone(), note_text(&t.path, &line)));
            }
        }
    }
    left.sort();
    let Some((first, _)) = left.first().cloned() else {
        state.commands.push(Command::QuitNow);
        return;
    };
    let notes: Vec<String> = left.iter().map(|(w, n)| format!("{w}: {n}")).collect();
    state.dialogs.confirm_safe(
        tr("Untitled notes in other workspaces"),
        tr("This window leaves untitled notes in workspaces it showed before. They stay on disk and are offered at the next start.").into(),
        &fill(tr("Open workspace \"{name}\""), &[("name", &first)]),
        vec![Command::SwitchWorkspace(first.clone())],
    );
    state
        .dialogs
        .also(tr("Quit anyway"), vec![Command::QuitNow]);
    state.dialogs.set_details(notes.join("\n"));
}

pub(crate) fn join_sessions(stored: Session, mut here: Session) -> Session {
    if stored.tabs.is_empty() {
        let mut closed = stored.closed;
        closed.append(&mut here.closed);
        return Session { closed, ..here };
    }
    let mut all = stored;
    let known = |t: &TabState| {
        let same = |s: &TabState| (&s.path, &s.url, &s.pane) == (&t.path, &t.url, &t.pane);
        all.tabs.iter().any(same)
    };
    here.tabs.retain(|t| !known(t));
    here.closed.retain(|c| !all.closed.contains(c));
    all.tabs.append(&mut here.tabs);
    all.closed.append(&mut here.closed);
    all
}

pub(crate) fn tell_unread(state: &mut CoreMut<'_>, name: &str, e: &std::io::Error) {
    state.dialogs.confirm_safe(
        tr("Workspace cannot be read"),
        fill(
            tr("The file of workspace \"{name}\" cannot be read: {error}. It is left as it is."),
            &[("name", name), ("error", &e.to_string())],
        ),
        tr("Try again"),
        vec![Command::SwitchWorkspace(name.into())],
    );
    if e.kind() == std::io::ErrorKind::InvalidData {
        state.dialogs.also(
            tr("Start empty, keep a copy"),
            vec![Command::ResetWorkspace(name.into())],
        );
    }
}

pub fn focused<U>(st: &mut AppState<U>) {
    if let Some(Ok(s)) = &st.link_server {
        s.prefer();
    }
    st.docs.verify_all();
    let name = st.workspace.name.clone();
    if st.instance.session_elsewhere
        && !st.instance.unread
        && !st.instance.takeover_told
        && matches!(st.store.hold_session(&name), Hold::Mine(_))
    {
        st.instance.takeover_told = true;
        st.core_mut().notify(
            tr("The other window of this workspace is closed. Its tabs can be opened here."),
            Some((tr("Open its tabs"), Command::SwitchWorkspace(name))),
            20,
        );
    }
}

pub fn check_idle_notes<U>(st: &mut AppState<U>) {
    let max = u64::from(st.config.untitled_keep);
    let Some(start) = st.instance.start.count else {
        return;
    };
    if !st.instance.start.first {
        return;
    }
    let limit = (max > 0).then_some(match st.config.untitled_keep_unit {
        UntitledUnit::Starts => Limit::Starts(max),
        UntitledUnit::Days => Limit::Days(max),
    });
    let store = st.config.restore_session.then(|| st.store.clone());
    let (dir, locks) = (st.tabs.untitled_dir.clone(), st.dirs.locks());
    let waker = st.waker.clone();
    let (tx, rx) = bounded(1);
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-untitled".into())
        .spawn(move || {
            let listed = store.map_or(Ok(HashMap::new()), |s| s.untitled_tabs(&dir));
            let _ = tx.send(instance::idle_notes(
                &dir,
                &locks,
                start,
                limit,
                listed.as_ref().ok(),
            ));
            waker.wake();
        });
    st.instance.checking = spawned.is_ok().then_some(rx);
}

pub fn poll<U>(st: &mut AppState<U>) {
    if let Some(rx) = &st.instance.checking {
        match rx.try_recv() {
            Ok(due) => (st.instance.due, st.instance.checking) = (due, None),
            Err(crossbeam_channel::TryRecvError::Empty) => {}
            Err(crossbeam_channel::TryRecvError::Disconnected) => st.instance.checking = None,
        }
    }
    if st.instance.due.is_empty() || st.dialogs.current.is_some() || st.palette.open {
        return;
    }
    let (lost, unused): (Vec<_>, Vec<_>) = std::mem::take(&mut st.instance.due)
        .into_iter()
        .partition(|n| n.lost);
    let only_lost = !lost.is_empty();
    let due = if only_lost {
        st.instance.due = unused;
        lost
    } else {
        unused
    };
    let limit = st.config.untitled_keep as usize;
    let since = match st.config.untitled_keep_unit {
        UntitledUnit::Starts => trn("{n} app start", "{n} app starts", limit),
        UntitledUnit::Days => trn("{n} day", "{n} days", limit),
    };
    let names: Vec<String> = due
        .iter()
        .map(|n| {
            let text = note_text(&n.path, &n.first_line);
            match &n.workspace {
                Some(w) => format!("{w}: {text}"),
                None => text,
            }
        })
        .collect();
    let answer = |a| vec![Command::IdleNotes(a, due.clone())];
    let (title, message) = if only_lost {
        (
            tr("Untitled notes found"),
            tr("These untitled notes are in no saved session, for example after a crash. Open them?").to_string(),
        )
    } else {
        (
            tr("Unused untitled notes"),
            fill(
                tr(
                    "These untitled notes were not opened or changed for {time}. Move them to the trash?",
                ),
                &[("time", &since)],
            ),
        )
    };
    st.dialogs
        .confirm_safe(title, message, tr("Open"), answer(IdleAnswer::Open));
    st.dialogs.also(tr("Keep"), answer(IdleAnswer::Keep));
    st.dialogs
        .also(tr("Move to trash"), answer(IdleAnswer::Trash));
    st.dialogs.cancel_label(tr("Ask at the next start"));
    st.dialogs.set_details(names.join("\n"));
}

pub(crate) fn answer(state: &mut CoreMut<'_>, answer: IdleAnswer, notes: Vec<IdleNote>) {
    if answer == IdleAnswer::Open && notes.len() > OPEN_AT_ONCE {
        state.status.info(fill(
            tr("Opened the first {n}; the others are offered at the next start"),
            &[("n", &OPEN_AT_ONCE.to_string())],
        ));
    }
    for (i, note) in notes.into_iter().enumerate() {
        let Some(n) = number_of(&state.tabs.untitled_dir, &note.path) else {
            continue;
        };
        match answer {
            IdleAnswer::Open if i >= OPEN_AT_ONCE => {}
            IdleAnswer::Open => state.commands.push(Command::OpenPath {
                path: note.path,
                new_tab: true,
                line: None,
            }),
            IdleAnswer::Keep if note.workspace.is_none() => state.instance.claims.mark_kept(n),
            IdleAnswer::Keep => {
                state.instance.claims.take(n);
            }
            IdleAnswer::Trash => {
                let unchanged = std::fs::metadata(&note.path)
                    .and_then(|m| m.modified())
                    .is_ok_and(|m| m == note.modified);
                if unchanged && !state.tabs.is_open(&note.path) && state.instance.claims.take(n) {
                    crate::command::trash_untitled(state, &note.path);
                }
            }
        }
    }
}

pub(crate) fn sync_claims(state: &mut CoreMut<'_>) {
    let dir = &state.tabs.untitled_dir;
    let parked = state.instance.parked.values().flat_map(|s| &s.tabs);
    let open: Vec<u32> = state
        .tabs
        .tabs
        .iter()
        .map(|t| &t.path)
        .chain(parked.map(|t| &t.path))
        .chain(state.docs.iter().map(|d| &d.path))
        .filter_map(|p| number_of(dir, p))
        .chain(state.instance.trashing.iter().copied())
        .collect();
    for n in &open {
        state.instance.claims.take(*n);
    }
    state.instance.claims.keep_only(|n| open.contains(&n));
}

pub(crate) fn window_args(name: &str) -> [OsString; 3] {
    [
        crate::restart::NEW_WINDOW.into(),
        "--workspace".into(),
        name.into(),
    ]
}

pub(crate) fn open_window(state: &mut CoreMut<'_>, name: &str) {
    if name == state.workspace.name {
        state.flush_session();
    }
    state.save_config_now();
    let started = match std::env::current_exe().map(crate::restart::existing) {
        Ok(Some(exe)) => start_program(&exe, &window_args(name)).map_err(|e| e.to_string()),
        Ok(None) => Err(tr("the program file is gone").to_string()),
        Err(e) => Err(e.to_string()),
    };
    if let Err(e) = started {
        state.status.error(fill(
            tr("Cannot open a new window: {error}"),
            &[("error", &e)],
        ));
    }
}

fn start_program(exe: &Path, args: &[OsString]) -> std::io::Result<()> {
    #[cfg(test)]
    if let Ok(mut l) = crate::opener::LAUNCHED.lock() {
        l.extend(args.iter().cloned());
    }
    if !crate::opener::allowed() {
        return Ok(());
    }
    let mut child = std::process::Command::new(exe).args(args).spawn()?;
    let _ = std::thread::Builder::new()
        .name("iron-sheets-window".into())
        .spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod safety;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod two_processes;
#[cfg(test)]
mod two_states;
