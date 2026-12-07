use super::MAX_UPDATE_BYTES;
use super::net::{self, Events, Link, NetEvent, Transport};
use super::wire::{self, Frame, Incoming, Presence, Ticket};
use crate::command::Command;
use crate::i18n::{fill, tr};
use crate::state::AppState;
use crossbeam_channel::Receiver;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yrs::updates::encoder::Encode;

pub const PRESENCE_EVERY: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub struct Peer {
    pub id: u64,
    pub name: String,
    pub sel: Option<(usize, usize)>,
    pub version: u64,
    sticky: Option<(yrs::StickyIndex, yrs::StickyIndex)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Share,
    OpenPanel,
    Join(String),
    Retry(u64),
    Stop(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Conn {
    Connecting,
    Waiting,
    Connected,
    PeerLeft(String),
    Failed(String),
}

pub struct Session {
    pub id: u64,
    pub path: PathBuf,
    pub host: bool,
    pub conn: Conn,
    pub ticket: Option<String>,
    note: [u8; 16],
    token: [u8; 16],
    key: [u8; 32],
    addr: Vec<u8>,
    link: Option<Box<dyn Link>>,
    rx: Option<Receiver<NetEvent>>,
    remotes: Vec<Remote>,
    pub peers: Vec<Peer>,
    inbox: Vec<Presence>,
    taken: Option<Instant>,
    sent: Option<Sent>,
    files: Vec<PathBuf>,
}

struct Remote {
    link: u64,
    sv_answered: bool,
    id: Option<u64>,
}

struct Sent {
    at: Instant,
    sel: Option<(usize, usize)>,
    version: u64,
    name: String,
}

#[derive(Default)]
pub struct Collab {
    pub sessions: Vec<Session>,
    pub panel: bool,
    pub join_text: String,
    pub join_error: Option<String>,
    pub join_focus: bool,
    pub transport: Option<Arc<dyn Transport>>,
    pub me: u64,
    next_id: u64,
    added_root: Option<(String, PathBuf)>,
}

pub fn my_name(config: &iron_sheets_core::config::AppConfig) -> String {
    wire::clean_name(&config.collab_name)
}

impl Session {
    fn start(&mut self, t: &dyn Transport, waker: Arc<dyn crate::platform::Waker>) {
        let (tx, rx) = crossbeam_channel::unbounded();
        self.link = None;
        self.forget_peer();
        self.conn = Conn::Connecting;
        let ev = Events { tx, waker };
        self.link = Some(if self.host {
            t.listen(
                self.key,
                wire::Auth {
                    note: self.note,
                    token: self.token,
                },
                ev,
            )
        } else {
            t.dial(&self.addr, ev)
        });
        self.rx = Some(rx);
    }

    fn new(path: PathBuf, host: bool) -> Session {
        Session {
            id: 0,
            path,
            host,
            conn: Conn::Connecting,
            ticket: None,
            note: [0; 16],
            token: [0; 16],
            key: [0; 32],
            addr: Vec::new(),
            link: None,
            rx: None,
            remotes: Vec::new(),
            peers: Vec::new(),
            inbox: Vec::new(),
            taken: None,
            sent: None,
            files: Vec::new(),
        }
    }

    fn send_to(&self, link: u64, frame: &Frame) {
        if let Some(l) = &self.link {
            l.send(link, frame);
        }
    }

    fn send_except(&self, skip: Option<u64>, frame: &Frame) {
        for r in self.remotes.iter().filter(|r| Some(r.link) != skip) {
            self.send_to(r.link, frame);
        }
    }

    fn send(&self, frame: Frame) {
        self.send_except(None, &frame);
    }

    fn remote(&mut self, link: u64) -> Option<&mut Remote> {
        self.remotes.iter_mut().find(|r| r.link == link)
    }

    fn take_presence(&mut self, link: u64, p: Presence, me: u64) {
        if p.id == me {
            return;
        }
        if self.host {
            let Some(r) = self.remote(link) else { return };
            if r.id.is_some_and(|id| id != p.id) {
                return;
            }
            r.id = Some(p.id);
            self.send_except(Some(link), &Frame::Presence(p.clone()));
        }
        match self.inbox.iter_mut().find(|q| q.id == p.id) {
            Some(q) => *q = p,
            None => self.inbox.push(p),
        }
    }

    fn drop_remote(&mut self, link: u64) {
        let Some(i) = self.remotes.iter().position(|r| r.link == link) else {
            return;
        };
        let gone = self.remotes.remove(i).id;
        if let Some(id) = gone.filter(|&id| !self.remotes.iter().any(|r| r.id == Some(id))) {
            self.peers.retain(|p| p.id != id);
            self.inbox.retain(|p| p.id != id);
            self.send(Frame::Left(id));
        }
    }

    fn fail(&mut self, why: String) {
        self.link = None;
        self.rx = None;
        self.forget_peer();
        self.conn = Conn::Failed(why);
    }

    fn forget_peer(&mut self) {
        self.remotes.clear();
        self.peers.clear();
        self.inbox.clear();
        (self.taken, self.sent) = (None, None);
    }
}

fn transport(c: &mut Collab) -> Result<Arc<dyn Transport>, String> {
    if let Some(t) = &c.transport {
        return Ok(t.clone());
    }
    let t: Arc<dyn Transport> = Arc::new(net::Iroh::new(false).map_err(|e| {
        fill(
            tr("cannot start networking: {error}"),
            &[("error", &e.to_string())],
        )
    })?);
    c.transport = Some(t.clone());
    Ok(t)
}

pub fn execute<U>(st: &mut AppState<U>, cmd: Command) -> Option<Command> {
    let Command::Collab(op) = cmd else {
        return Some(cmd);
    };
    match op {
        Op::OpenPanel => {
            st.collab.panel = true;
            st.collab.join_focus = true;
        }
        Op::Share => share(st),
        Op::Join(ticket) => {
            st.collab.panel = true;
            match join(st, &ticket) {
                Ok(()) => {
                    st.collab.join_text.clear();
                    st.collab.join_error = None;
                }
                Err(e) => st.collab.join_error = Some(e),
            }
        }
        Op::Retry(id) => retry(st, id),
        Op::Stop(id) => {
            if let Some(i) = st.collab.sessions.iter().position(|s| s.id == id) {
                let s = st.collab.sessions.remove(i);
                leave(st, s);
            }
        }
    }
    None
}

fn leave<U>(st: &mut AppState<U>, s: Session) {
    if let Some(d) = st.docs.get_mut(&s.path) {
        d.unshare();
    }
    if s.host {
        return;
    }
    for f in &s.files {
        st.docs.remove(f);
        for _ in st.tabs.tabs.iter().filter(|t| t.path == *f) {
            st.commands.push(Command::CloseTabByPath {
                path: f.clone(),
                discard: true,
            });
        }
        if let Err(e) = std::fs::remove_file(f)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            st.status.error(fill(
                tr("cannot delete {path}: {error}"),
                &[
                    ("path", &f.display().to_string()),
                    ("error", &e.to_string()),
                ],
            ));
        }
    }
    let Some((workspace, dir)) = st.collab.added_root.clone() else {
        return;
    };
    if workspace == st.workspace.name && std::fs::remove_dir(&dir).is_ok() {
        st.collab.added_root = None;
        if let Some(i) = st.workspace.roots.iter().position(|r| *r == dir) {
            st.commands.push(Command::RemoveRoot(i));
        }
    }
}

fn share<U>(st: &mut AppState<U>) {
    let Some(path) = st
        .tabs
        .active_path()
        .filter(|p| !st.tabs.is_untitled(p))
        .map(PathBuf::from)
    else {
        return st
            .status
            .error(tr("Cannot share: save the note as a file first"));
    };
    st.collab.panel = true;
    if st.collab.sessions.iter().any(|s| s.path == path) {
        return;
    }
    let Some(doc) = st.docs.get_mut(&path) else {
        return st
            .status
            .error(tr("Cannot share: the note is still loading"));
    };
    if let Err(e) = doc.share() {
        return st.status.error(cannot_share(&e.to_string()));
    }
    let started = (|| -> Result<Session, String> {
        let t = transport(&mut st.collab)?;
        let mut s = Session::new(path.clone(), true);
        (s.note, s.token, s.key) = (wire::random()?, wire::random()?, wire::random()?);
        s.start(&*t, st.waker.clone());
        Ok(s)
    })();
    match started {
        Ok(s) => add(&mut st.collab, s),
        Err(e) => {
            if let Some(d) = st.docs.get_mut(&path) {
                d.unshare();
            }
            st.status.error(cannot_share(&e));
        }
    }
}

fn cannot_share(error: &str) -> String {
    fill(tr("Cannot share: {error}"), &[("error", error)])
}

fn add(c: &mut Collab, mut s: Session) {
    if c.me == 0 {
        c.me = wire::random().map(u64::from_le_bytes).unwrap_or(1);
    }
    c.next_id += 1;
    s.id = c.next_id;
    c.sessions.push(s);
}

fn join<U>(st: &mut AppState<U>, ticket: &str) -> Result<(), String> {
    let t = Ticket::parse(ticket)?;
    if st
        .collab
        .sessions
        .iter()
        .any(|s| !s.host && s.note == t.note && !matches!(s.conn, Conn::Failed(_)))
    {
        return Err(tr("this note is already joined").into());
    }
    let net = transport(&mut st.collab)?;
    let dir = st.dirs.config.join("shared");
    let failed = |template: &str, p: &std::path::Path, e: &dyn std::fmt::Display| {
        fill(
            template,
            &[
                ("path", &p.display().to_string()),
                ("error", &e.to_string()),
            ],
        )
    };
    std::fs::create_dir_all(&dir)
        .map_err(|e| failed(tr("cannot create {path}: {error}"), &dir, &e))?;
    let path = wire::create_guest_file(&dir, &t.name)
        .map_err(|e| failed(tr("cannot create a file in {path}: {error}"), &dir, &e))?;
    let joined = match st.docs.open(&path) {
        Ok(doc) => doc.join().map_err(|e| e.to_string()),
        Err(e) => Err(failed(tr("cannot open {path}: {error}"), &path, &e)),
    };
    if let Err(e) = joined {
        st.docs.remove(&path);
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    let mut s = Session::new(path.clone(), false);
    (s.ticket, s.note, s.token, s.addr) =
        (Some(ticket.trim().to_string()), t.note, t.token, t.addr);
    s.files.push(path.clone());
    s.start(&*net, st.waker.clone());
    add(&mut st.collab, s);
    if !st
        .workspace
        .roots
        .iter()
        .any(|r| dir.starts_with(r) || r.starts_with(&dir))
    {
        st.collab.added_root = Some((st.workspace.name.clone(), dir.clone()));
        st.commands.push(Command::AddRoot(dir));
    }
    st.commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    Ok(())
}

fn retry<U>(st: &mut AppState<U>, id: u64) {
    let Some(i) = st.collab.sessions.iter().position(|s| s.id == id) else {
        return;
    };
    let t = match transport(&mut st.collab) {
        Ok(t) => t,
        Err(e) => {
            return st
                .status
                .error(fill(tr("Cannot retry: {error}"), &[("error", &e)]));
        }
    };
    let s = &mut st.collab.sessions[i];
    if st.docs.get(&s.path).is_some_and(|d| d.is_shared()) {
        return s.start(&*t, st.waker.clone());
    }
    if s.host {
        let fresh = (|| Ok::<_, String>((wire::random()?, wire::random()?)))().and_then(|ids| {
            let d = st.docs.get_mut(&s.path).ok_or(tr("the note is not open"))?;
            d.share().map_err(|e| e.to_string()).map(|()| ids)
        });
        match fresh {
            Ok((note, token)) => {
                (s.note, s.token, s.ticket) = (note, token, None);
                s.start(&*t, st.waker.clone());
            }
            Err(e) => s.fail(e),
        }
    } else if let Some(ticket) = s.ticket.clone() {
        match join(st, &ticket) {
            Ok(()) => {
                let old = st.collab.sessions.remove(i);
                if let Some(n) = st.collab.sessions.last_mut() {
                    n.files.extend(old.files);
                }
            }
            Err(e) => st.collab.sessions[i].fail(e),
        }
    }
}

pub fn poll<U>(st: &mut AppState<U>) -> Option<Duration> {
    let mut notices: Vec<(String, u64)> = Vec::new();
    let me = (st.collab.me, &st.config, &st.tabs);
    let mut next: Option<Duration> = None;
    for s in &mut st.collab.sessions {
        let before = s.conn.clone();
        if let Some(d) = poll_one(s, &mut st.docs, &mut st.status, me) {
            next = Some(next.map_or(d, |n| n.min(d)));
        }
        if s.conn != before {
            match &s.conn {
                Conn::Failed(why) => notices.push((
                    fill(
                        tr("{name} could not sync: {reason}"),
                        &[("name", &name(&s.path)), ("reason", why)],
                    ),
                    s.id,
                )),
                Conn::PeerLeft(why) => notices.push((
                    fill(
                        tr("{name}: the host left ({reason})"),
                        &[("name", &name(&s.path)), ("reason", why)],
                    ),
                    s.id,
                )),
                _ => {}
            }
        }
    }
    match notices.len() {
        0 => {}
        1 => {
            let (text, id) = notices.remove(0);
            st.notify(
                text,
                Some((tr("Retry"), Command::Collab(Op::Retry(id)))),
                10,
            );
        }
        _ => {
            let text = notices
                .into_iter()
                .map(|(t, _)| t)
                .collect::<Vec<_>>()
                .join("; ");
            st.notify(text, Some((tr("Show"), Command::Collab(Op::OpenPanel))), 10);
        }
    }
    next
}

type Me<'a> = (
    u64,
    &'a iron_sheets_core::config::AppConfig,
    &'a crate::tabs::Tabs,
);

fn poll_one(
    s: &mut Session,
    docs: &mut crate::docs::DocStore,
    status: &mut crate::state::Status,
    me: Me<'_>,
) -> Option<Duration> {
    let mut updates = Vec::new();
    let events: Vec<NetEvent> =
        s.rx.as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
    if !docs.get(&s.path).is_some_and(|d| d.is_shared()) {
        if !matches!(s.conn, Conn::Failed(_)) {
            let why = match docs.get(&s.path) {
                None => tr("the note was closed").to_string(),
                Some(d) => d
                    .collab_ended()
                    .map_or(tr("sharing ended").to_string(), |e| e.to_string()),
            };
            s.fail(why);
        }
        return None;
    }
    let doc = docs.get_mut(&s.path)?;
    for ev in events {
        match ev {
            NetEvent::Listening(addr) => {
                let name = s
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                s.ticket = Some(
                    Ticket {
                        note: s.note,
                        token: s.token,
                        name,
                        addr,
                    }
                    .encode(),
                );
                s.conn = Conn::Waiting;
            }
            NetEvent::Connected(p) if !s.host => {
                s.forget_peer();
                s.remotes.push(Remote {
                    link: p,
                    sv_answered: false,
                    id: None,
                });
                s.send(Frame::Hello {
                    version: wire::VERSION,
                    note: s.note,
                    token: s.token,
                });
                if let Ok(sv) = doc.collab_state_vector() {
                    s.send(Frame::Sv(sv));
                }
            }
            NetEvent::Connected(p) => {
                s.remotes.push(Remote {
                    link: p,
                    sv_answered: false,
                    id: None,
                });
                s.conn = Conn::Connected;
                s.sent = None;
                status.info(fill(
                    tr("{name}: a peer joined"),
                    &[("name", &name(&s.path))],
                ));
                if let Ok(sv) = doc.collab_state_vector() {
                    s.send_to(p, &Frame::Sv(sv));
                }
                let known = s.peers.iter().map(|q| Presence {
                    id: q.id,
                    name: q.name.clone(),
                    sel: q.sticky.clone(),
                });
                for q in known.chain(s.inbox.iter().cloned()) {
                    s.send_to(p, &Frame::Presence(q));
                }
            }
            NetEvent::Frame(p, f) if s.remotes.iter().any(|r| r.link == p) => match f {
                Incoming::Sv(_) if s.remote(p).is_some_and(|r| r.sv_answered) => {}
                Incoming::Sv(sv) => {
                    if let Some(r) = s.remote(p) {
                        r.sv_answered = true;
                    }
                    match doc.collab_diff(&sv) {
                        Ok(d) if d.len() > MAX_UPDATE_BYTES => {
                            let why = crate::tr_noop!(
                                "the note with its edit history is too large to send"
                            );
                            if s.host {
                                s.send_to(p, &Frame::Refused(why.into()));
                            }
                            status.error(format!("{}: {}", name(&s.path), tr(why)));
                        }
                        Ok(d) => s.send_to(p, &Frame::Update(d)),
                        Err(e) => status.error(format!("{}: {e}", name(&s.path))),
                    }
                    if !s.host && s.conn != Conn::Connected {
                        s.conn = Conn::Connected;
                        status.info(fill(
                            tr("{name}: connected to the host"),
                            &[("name", &name(&s.path))],
                        ));
                    }
                }
                Incoming::Update(u) => updates.push((p, u)),
                Incoming::Refused(why) if !s.host => {
                    s.fail(fill(tr("the host refused: {reason}"), &[("reason", &why)]))
                }
                Incoming::Presence(q) if s.conn == Conn::Connected => s.take_presence(p, q, me.0),
                Incoming::Left(id) if !s.host => {
                    s.peers.retain(|q| q.id != id);
                    s.inbox.retain(|q| q.id != id);
                }
                Incoming::Hello { .. }
                | Incoming::Refused(_)
                | Incoming::Presence(_)
                | Incoming::Left(_) => {}
            },
            NetEvent::Frame(..) => {}
            NetEvent::Presence(p, slot) => {
                let newest = slot.lock().take();
                if let Some(q) = newest
                    .filter(|_| s.conn == Conn::Connected && s.remotes.iter().any(|r| r.link == p))
                {
                    s.take_presence(p, q, me.0);
                }
            }
            NetEvent::Closed(p, why) if s.remotes.iter().any(|r| r.link == p) => {
                if s.host {
                    s.drop_remote(p);
                    status.info(fill(
                        tr("{name}: the peer left ({reason})"),
                        &[("name", &name(&s.path)), ("reason", &why)],
                    ));
                    if s.remotes.is_empty() {
                        s.forget_peer();
                        s.conn = Conn::Waiting;
                    }
                } else {
                    s.forget_peer();
                    s.link = None;
                    s.rx = None;
                    s.conn = Conn::PeerLeft(why);
                }
            }
            NetEvent::Closed(..) => {}
            NetEvent::Failed(why) => s.fail(why),
        }
    }
    let remote_edit = !updates.is_empty();
    if remote_edit {
        let relay: Vec<(u64, Vec<u8>)> = updates
            .iter()
            .filter(|(p, _)| s.host && s.remotes.iter().any(|r| r.link != *p))
            .map(|(p, u)| (*p, u.encode_v1()))
            .collect();
        let mut updates: Vec<yrs::Update> = updates.into_iter().map(|(_, u)| u).collect();
        let u = if updates.len() == 1 {
            updates.remove(0)
        } else {
            yrs::Update::merge_updates(updates)
        };
        match doc.collab_apply(u) {
            Err(e) if !doc.is_shared() => {
                s.fail(e.to_string());
                return None;
            }
            Err(e) => status.error(format!("{}: {e}", name(&s.path))),
            Ok(()) => {
                for (from, b) in relay {
                    s.send_except(Some(from), &Frame::Update(b));
                }
            }
        }
    }
    let own = doc.collab_take_updates();
    if s.conn != Conn::Connected {
        return None;
    }
    for u in own {
        s.send(Frame::Update(u));
    }
    let now = Instant::now();
    let mut next = None;
    if !s.inbox.is_empty() {
        match s.taken.map(|t| t + PRESENCE_EVERY).filter(|&d| d > now) {
            Some(d) => next = Some(d - now),
            None => {
                s.taken = Some(now);
                for p in std::mem::take(&mut s.inbox) {
                    let peer = Peer {
                        id: p.id,
                        name: p.name,
                        sel: None,
                        version: u64::MAX,
                        sticky: p.sel,
                    };
                    match s.peers.iter_mut().find(|q| q.id == peer.id) {
                        Some(q) => *q = peer,
                        None => s.peers.push(peer),
                    }
                }
            }
        }
    }
    for r in s.peers.iter_mut().filter(|r| r.version != doc.version) {
        let mapped = (!remote_edit).then(|| map(doc, r.sel, r.version)).flatten();
        r.sel = mapped.or_else(|| {
            r.sticky
                .as_ref()
                .and_then(|(a, h)| Some((doc.collab_resolve(a)?, doc.collab_resolve(h)?)))
        });
        r.version = doc.version;
    }
    let (id, config, tabs) = me;
    let sel = local_sel(tabs, &s.path, doc);
    let due = match &s.sent {
        None => Some(now),
        Some(l) => (map(doc, l.sel, l.version) != sel || l.name != config.collab_name)
            .then_some(l.at + PRESENCE_EVERY),
    };
    match due {
        Some(d) if d <= now => {
            let sticky =
                sel.and_then(|(a, h)| Some((doc.collab_sticky(a)?, doc.collab_sticky(h)?)));
            s.send(Frame::Presence(Presence {
                id,
                name: my_name(config),
                sel: sticky,
            }));
            s.sent = Some(Sent {
                at: now,
                sel,
                version: doc.version,
                name: config.collab_name.clone(),
            });
        }
        Some(d) => next = Some(next.map_or(d - now, |n: Duration| n.min(d - now))),
        None => {}
    }
    next
}

fn map(doc: &crate::docs::Doc, sel: Option<(usize, usize)>, since: u64) -> Option<(usize, usize)> {
    let (a, h) = sel?;
    let s = doc.map_selections(
        since,
        &crate::editor::selection::Selections::new(
            vec![crate::editor::selection::Sel::new(a, h)],
            0,
        ),
    )?;
    Some((s.primary().anchor, s.primary().head))
}

fn local_sel(
    tabs: &crate::tabs::Tabs,
    path: &Path,
    doc: &crate::docs::Doc,
) -> Option<(usize, usize)> {
    let t = tabs
        .active_tab()
        .filter(|t| t.path == path)
        .or_else(|| tabs.tabs.iter().find(|t| t.path == path))?;
    let p = *doc.map_selections(t.sel_version, &t.sel)?.primary();
    Some((p.anchor, p.head))
}

fn name(p: &std::path::Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests;
