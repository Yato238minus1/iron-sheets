use super::net::{self, Events, Link, NetEvent, Transport};
use super::wire::{self, Frame, Incoming, Presence, Ticket};
use super::{CollabError, MAX_SHARED_BYTES, MAX_UPDATE_BYTES};
use crate::command::Command;
use crate::docs::DocStore;
use crate::i18n::{fill, tr, trn};
use crate::state::AppState;
use crossbeam_channel::Receiver;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yrs::updates::encoder::Encode;

mod blobs;
mod talk;
use blobs::Blobs;
pub use talk::{
    ChatMsg, Comment, Draft, MAX_CHAT, MAX_COMMENTS, MAX_PDF_BYTES, MAX_REPLIES, MAX_SESSION_NOTES,
    PLACE_BUDGET, PdfKey, TALK_PER_SEC, pdf_comments, pdf_key, pdf_key_failed, pdf_session,
};

pub const PRESENCE_EVERY: Duration = Duration::from_millis(50);
pub const MAX_FOLDER_FILES: usize = 500;
const MAX_DIRS: usize = 2000;
const PACE: Duration = Duration::from_millis(20);
const SV_BUDGET: usize = net::MAX_QUEUED - wire::MAX_FRAME;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    pub rel: String,
    pub path: PathBuf,
}

#[derive(Debug)]
pub struct Peer {
    pub id: u64,
    pub name: String,
    pub color: [u8; 3],
    pub item: Option<u32>,
    pub top: Option<u32>,
    pub sel: Option<(usize, usize)>,
    pub version: u64,
    pub host: bool,
    sticky: Option<(yrs::StickyIndex, yrs::StickyIndex)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Share,
    ShareFile(PathBuf),
    ShareFolder(PathBuf),
    ShareActiveFolder,
    PickFolder,
    OpenPanel,
    Join(String),
    JoinLink(String),
    Retry(u64),
    Stop(u64),
    Keep(u64),
    StopActive,
    StopPath(PathBuf),
    CopyLink(u64),
    Follow(u64, u64),
    Unfollow,
    Chat(u64, String),
    StartComment,
    CommentPdf(PathBuf, Vec<(u32, [f32; 4])>, bool),
    PostComment,
    CancelComment,
    Reply(u64, u64, String),
    Resolve(u64, u64),
    ShowComment(u64, u64),
    TakeBack(PathBuf, Arc<crate::editor::transaction::Transaction>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conn {
    Connecting,
    Waiting,
    Connected,
    PeerLeft(String),
    Ended,
    Failed(String),
}

pub struct Session {
    pub id: u64,
    pub path: PathBuf,
    pub host: bool,
    pub folder: bool,
    pub items: Vec<Item>,
    pub skipped: usize,
    pub truncated: bool,
    pub conn: Conn,
    pub ticket: Option<String>,
    pub password: Option<String>,
    note: [u8; 16],
    token: [u8; 16],
    key: [u8; 32],
    addr: Vec<u8>,
    link: Option<Box<dyn Link>>,
    rx: Option<Receiver<NetEvent>>,
    remotes: Vec<Remote>,
    owners: std::collections::HashMap<u64, [u8; 32]>,
    pub peers: Vec<Peer>,
    inbox: Vec<Presence>,
    taken: Option<Instant>,
    sent: Option<Sent>,
    refused: bool,
    joined: bool,
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
    blobs: Blobs,
    roots: Vec<GuestRoot>,
    next_item: u32,
    pub chat: std::collections::VecDeque<ChatMsg>,
    pub unread: usize,
    pub comments: Vec<Comment>,
    pub comments_gen: u64,
    chat_seq: u64,
    talk: (Instant, usize),
    undone: Vec<(
        String,
        PathBuf,
        Arc<crate::editor::transaction::Transaction>,
    )>,
}

struct Leaving {
    clean: std::thread::JoinHandle<blobs::Cleaned>,
    name: String,
    path: PathBuf,
    dirs: Vec<PathBuf>,
    roots: Vec<GuestRoot>,
}

struct GuestRoot {
    workspace: String,
    dir: PathBuf,
    share: String,
    shown: bool,
}

struct Pending {
    link: u64,
    item: u32,
    author: u64,
    update: yrs::Update,
    reverted: Option<(Vec<u64>, String)>,
}

struct Remote {
    link: u64,
    answered: Vec<u32>,
    wanted: std::collections::VecDeque<(u32, Vec<u8>)>,
    blobs: std::collections::VecDeque<usize>,
    blob_sent: bool,
    id: Option<u64>,
    who: [u8; 32],
    talk: (Instant, usize),
}

struct Sent {
    at: Instant,
    item: Option<u32>,
    top: Option<u32>,
    sel: Option<(usize, usize)>,
    version: u64,
    name: String,
    color: [u8; 3],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Following {
    pub session: u64,
    pub peer: u64,
    pub name: String,
    opened: Option<u32>,
    opened_at: Option<Instant>,
    on_note: bool,
    seen: Option<(Option<u32>, Option<u32>)>,
    caret: bool,
}

#[derive(Default)]
pub struct Collab {
    pub sessions: Vec<Session>,
    pub join_text: String,
    pub join_password: String,
    pub join_error: Option<String>,
    pub join_focus: bool,
    pub join_confirm: bool,
    pub password: String,
    pub ask_end: Vec<u64>,
    pub follow: Option<Following>,
    pub transport: Option<Arc<dyn Transport>>,
    pub me: u64,
    pub picking: Option<Receiver<Option<PathBuf>>>,
    pub draft: Option<Draft>,
    pub focus: Option<u64>,
    pub chat_input: std::collections::HashMap<u64, String>,
    pub reply_input: String,
    pub pdf_keys: talk::PdfKeys,
    next_id: u64,
    leaving: Vec<Leaving>,
    key: [u8; 32],
}

pub fn my_name(config: &iron_sheets_core::config::AppConfig) -> String {
    if config.collab_name.trim().is_empty() && config.collab_seed != 0 {
        return format!("Guest {:04X}", config.collab_seed & 0xFFFF);
    }
    wire::clean_name(&config.collab_name)
}

pub fn my_color(config: &iron_sheets_core::config::AppConfig) -> [u8; 3] {
    crate::settings_model::parse_rgb(&config.collab_color).unwrap_or_else(|| auto_color(config))
}

pub fn auto_color(config: &iron_sheets_core::config::AppConfig) -> [u8; 3] {
    wire::color_of(config.collab_seed)
}

pub fn ensure_seed(config: &mut iron_sheets_core::config::AppConfig) -> bool {
    if config.collab_seed != 0 {
        return false;
    }
    config.collab_seed = wire::random().map_or(1, u64::from_le_bytes).max(1);
    true
}

impl Session {
    fn start(&mut self, t: &dyn Transport, waker: Arc<dyn crate::platform::Waker>) {
        let (tx, rx) = crossbeam_channel::unbounded();
        self.link = None;
        self.forget_peer();
        self.blobs.waker = Some(waker.clone());
        self.conn = Conn::Connecting;
        let ev = Events { tx, waker };
        let auth = wire::Auth {
            note: self.note,
            token: self.token,
            password: self.password.clone(),
        };
        self.link = Some(if self.host {
            t.listen(self.key, auth, ev)
        } else {
            t.dial(&self.addr, self.key, Some(auth), ev)
        });
        self.rx = Some(rx);
    }

    fn new(path: PathBuf, host: bool, folder: bool) -> Session {
        Session {
            id: 0,
            path,
            host,
            folder,
            items: Vec::new(),
            skipped: 0,
            truncated: false,
            conn: Conn::Connecting,
            ticket: None,
            password: None,
            note: [0; 16],
            token: [0; 16],
            key: [0; 32],
            addr: Vec::new(),
            link: None,
            rx: None,
            remotes: Vec::new(),
            owners: Default::default(),
            peers: Vec::new(),
            inbox: Vec::new(),
            taken: None,
            sent: None,
            refused: false,
            joined: false,
            files: Vec::new(),
            dirs: Vec::new(),
            blobs: Blobs::default(),
            roots: Vec::new(),
            next_item: 0,
            chat: Default::default(),
            unread: 0,
            comments: Vec::new(),
            comments_gen: 0,
            chat_seq: 0,
            talk: (Instant::now(), 0),
            undone: Vec::new(),
        }
    }

    pub fn item_of(&self, path: &Path) -> Option<&Item> {
        self.items.iter().find(|i| i.path == path)
    }

    fn item(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn peers_in(&self, item: u32) -> impl Iterator<Item = &Peer> {
        self.peers.iter().filter(move |p| p.item == Some(item))
    }

    pub fn name(&self) -> String {
        name(&self.path)
    }

    pub fn blobs(&self) -> usize {
        self.blobs.list.len()
    }

    pub fn blob_names(&self) -> impl Iterator<Item = &str> {
        self.blobs.list.iter().map(|b| b.rel.as_str())
    }

    fn take_written(&mut self, written: Vec<blobs::Wrote>, status: &mut crate::state::Status) {
        let mut bad = Vec::new();
        for w in written {
            self.send(Frame::Took);
            match w.done {
                Ok(p) if self.blobs.list.iter().any(|b| b.path == p) => {}
                Ok(path) => {
                    self.blobs.list.push(blobs::Blob { rel: w.rel, path });
                }
                Err(e) => bad.push(format!("{}: {e}", w.rel)),
            }
        }
        self.not_taken(&bad, status);
    }

    fn not_taken(&mut self, bad: &[String], status: &mut crate::state::Status) {
        let Some(first) = bad.first() else {
            return;
        };
        self.skipped += bad.len();
        status.error(fill(
            tr("{name}: {n} files not taken in, first: {first}"),
            &[
                ("name", &self.name()),
                ("n", &bad.len().to_string()),
                ("first", first),
            ],
        ));
    }

    fn push_item(&mut self, rel: String, path: PathBuf) -> u32 {
        let id = self.next_item;
        self.next_item += 1;
        self.items.push(Item { id, rel, path });
        id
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

    fn take_presence(&mut self, link: u64, mut p: Presence, me: u64, docs: &mut DocStore) {
        if p.id == me {
            return;
        }
        if self.host {
            p.host = false;
            if !self.claim(link, Some(p.id)) {
                return;
            }
            self.send_except(Some(link), &Frame::Presence(p.clone()));
        }
        for it in &self.items {
            if let Some(d) = docs.get_mut(&it.path) {
                d.history.name_peer(p.id, &p.name);
            }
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

    fn manifest(&self) -> Frame {
        Frame::Files(self.items.iter().map(|i| (i.id, i.rel.clone())).collect())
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
    if !st.config.module_collab {
        if matches!(op, Op::JoinLink(_) | Op::Join(_)) {
            st.status.error(tr(
                "This link joins a live share: turn on Live collaboration in Settings > Extensions first",
            ));
        }
        return None;
    }
    match op {
        Op::OpenPanel => {
            open_panel(st);
            st.collab.join_focus = true;
        }
        Op::Share => match active_real(st) {
            Some(p) => share_file(st, p),
            None => st
                .status
                .error(tr("Cannot share: save the note as a file first")),
        },
        Op::ShareFile(p) => share_file(st, p),
        Op::ShareFolder(p) => share_folder(st, p),
        Op::ShareActiveFolder => {
            match active_real(st).and_then(|p| p.parent().map(Path::to_path_buf)) {
                Some(p) => share_folder(st, p),
                None => st
                    .status
                    .error(tr("Cannot share: save the note as a file first")),
            }
        }
        op @ (Op::PickFolder | Op::CopyLink(_)) => {
            return Some(Command::Collab(op));
        }
        Op::JoinLink(ticket) => {
            let c = &mut st.collab;
            if c.join_text != ticket {
                c.join_password.clear();
            }
            (c.join_text, c.join_error) = (ticket, None);
            (c.join_focus, c.join_confirm) = (true, true);
            open_panel(st);
        }
        Op::Join(ticket) => {
            open_panel(st);
            let password = std::mem::take(&mut st.collab.join_password);
            match join(st, &ticket, Some(&password)) {
                Ok(()) => {
                    st.collab.join_text.clear();
                    st.collab.join_error = None;
                }
                Err(e) => {
                    st.collab.join_text = wire::ticket_text(&ticket);
                    st.collab.join_password = password;
                    st.collab.join_error = Some(e);
                }
            }
        }
        Op::Retry(id) => retry(st, id),
        Op::Stop(id) => stop(st, id),
        Op::Keep(id) => keep(st, id),
        Op::StopPath(p) => match st
            .collab
            .sessions
            .iter()
            .find(|s| s.host && (s.path == p || (!s.folder && s.item_of(&p).is_some())))
        {
            Some(s) => stop(st, s.id),
            None => st.status.error(tr("The active note is not shared")),
        },
        Op::Follow(session, peer) => follow(st, session, peer),
        Op::Unfollow => unfollow(st, None),
        Op::StopActive => match active_session(st).map(|s| s.id) {
            Some(id) => stop(st, id),
            None => st.status.error(tr("The active note is not shared")),
        },
        Op::Chat(id, text) => talk::chat(st, id, &text),
        Op::StartComment if active_pdf(st) => return Some(Command::Collab(Op::StartComment)),
        Op::StartComment => talk::start_comment(st),
        Op::CommentPdf(path, rects, highlight) => talk::comment_pdf(st, &path, rects, highlight),
        Op::PostComment => talk::post_draft(st),
        Op::CancelComment => st.collab.draft = None,
        Op::Reply(s, id, text) => talk::reply(st, s, id, &text),
        Op::Resolve(s, id) => talk::resolve(st, s, id),
        Op::ShowComment(_, id) => {
            open_panel(st);
            st.collab.focus = Some(id);
        }
        Op::TakeBack(path, step) => take_back(st, &path, &step),
    }
    None
}

fn take_back<U>(
    st: &mut AppState<U>,
    path: &Path,
    step: &Arc<crate::editor::transaction::Transaction>,
) {
    crate::change_history::undo_step_of(&mut st.core_mut(), path, step.clone(), false);
}

fn active_pdf<U>(st: &AppState<U>) -> bool {
    st.tabs.active_path().is_some_and(|p| {
        iron_sheets_core::FileKind::from_path(p) == iron_sheets_core::FileKind::Pdf
    })
}

fn open_panel<U>(st: &mut AppState<U>) {
    st.commands
        .push(Command::SetSidebarView(crate::state::SidebarView::Collab));
}

fn take_password<U>(st: &mut AppState<U>) -> Option<String> {
    let p = std::mem::take(&mut st.collab.password);
    Some(p.trim().to_string()).filter(|p| !p.is_empty())
}

pub fn link_of(s: &Session) -> Option<String> {
    s.ticket.as_deref().map(wire::join_link)
}

fn active_real<U>(st: &AppState<U>) -> Option<PathBuf> {
    st.tabs
        .active_path()
        .filter(|p| !st.tabs.is_untitled(p))
        .map(PathBuf::from)
}

pub fn session_of<'a>(c: &'a Collab, path: &Path) -> Option<&'a Session> {
    c.sessions.iter().find(|s| s.item_of(path).is_some())
}

pub fn active_session<U>(st: &AppState<U>) -> Option<&Session> {
    session_of(&st.collab, st.tabs.active_path()?)
}

pub fn stop<U>(st: &mut AppState<U>, id: u64) {
    if let Some(i) = st.collab.sessions.iter().position(|s| s.id == id) {
        let s = st.collab.sessions.remove(i);
        forget(st, id);
        leave(st, s);
    }
}

fn turn_off<U>(st: &mut AppState<U>) {
    let ends = |s: &Session| s.host || (!s.joined && s.files.is_empty());
    let sessions = st.collab.sessions.iter().map(|s| (s.id, ends(s)));
    for (id, end) in sessions.collect::<Vec<_>>() {
        if end { stop(st, id) } else { keep(st, id) }
    }
    let c = &mut st.collab;
    (c.picking, c.draft, c.focus, c.join_error) = (None, None, None, None);
    c.join_text.clear();
    c.join_password.clear();
    if let Some(t) = c.transport.take() {
        let close = move || t.shutdown(EXIT_BUDGET);
        let thread = std::thread::Builder::new().name("iron-sheets-share-end".into());
        if let Err(e) = thread.spawn(close) {
            st.status.error(fill(
                tr("Cannot stop: {error}"),
                &[("error", &e.to_string())],
            ));
        }
    }
}

pub const EXIT_BUDGET: Duration = Duration::from_millis(300);

pub fn shutdown<U>(st: &mut AppState<U>, budget: Duration) {
    let mut hosting = false;
    for s in std::mem::take(&mut st.collab.sessions) {
        if s.host {
            s.send(Frame::Ended(None));
            hosting = true;
        }
    }
    if hosting && let Some(t) = &st.collab.transport {
        t.shutdown(budget);
    }
}

fn forget<U>(st: &mut AppState<U>, id: u64) {
    st.collab.ask_end.retain(|&a| a != id);
    if st.collab.draft.as_ref().is_some_and(|d| d.session == id) {
        st.collab.draft = None;
    }
    st.collab.chat_input.remove(&id);
    if st.collab.follow.as_ref().is_some_and(|f| f.session == id) {
        st.collab.follow = None;
    }
}

fn keep<U>(st: &mut AppState<U>, id: u64) {
    let Some(i) = st.collab.sessions.iter().position(|s| s.id == id) else {
        return;
    };
    let s = st.collab.sessions.remove(i);
    forget(st, id);
    for it in &s.items {
        if let Some(d) = st.docs.get_mut(&it.path) {
            d.unshare();
        }
    }
    st.status.info(fill(
        tr("{name}: your copy stays in {path}"),
        &[("name", &s.name()), ("path", &s.path.display().to_string())],
    ));
}

fn leave<U>(st: &mut AppState<U>, mut s: Session) {
    if s.host {
        s.send(Frame::Ended(None));
    }
    for it in &s.items {
        if let Some(d) = st.docs.get_mut(&it.path) {
            d.unshare();
        }
        if s.host {
            let tabs = &st.tabs;
            st.docs.close_if_unused(&it.path, |p| tabs.is_open(p));
        }
    }
    if s.host {
        return;
    }
    let written = s.blobs.written();
    s.take_written(written, &mut st.status);
    let images = s.blobs.list.iter().map(|b| &b.path).chain(&s.blobs.past);
    for f in s.files.iter().chain(images) {
        st.docs.discard(f);
        for _ in st.tabs.tabs.iter().filter(|t| t.path == *f) {
            st.commands.push(Command::CloseTabByPath {
                path: f.clone(),
                discard: true,
            });
        }
    }
    for f in &s.files {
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
    let writers = s.blobs.stop();
    let (name, path) = (s.name(), s.path);
    if writers.is_empty() {
        return left(st, s.dirs, &s.roots);
    }
    let waker = st.waker.clone();
    let clean = std::thread::Builder::new()
        .name("iron-sheets-share-clean".into())
        .spawn(move || {
            let mut out = blobs::Cleaned::default();
            for t in writers.into_iter().filter_map(|w| w.join().ok()) {
                t.delete(&mut out);
            }
            waker.wake();
            out
        });
    match clean {
        Ok(clean) => st.collab.leaving.push(Leaving {
            clean,
            name,
            path,
            dirs: s.dirs,
            roots: s.roots,
        }),
        Err(e) => st
            .status
            .error(failed(tr("cannot delete {path}: {error}"), &path, &e)),
    }
}

fn finish_leaving<U>(st: &mut AppState<U>) {
    while let Some(i) = st.collab.leaving.iter().position(|l| l.clean.is_finished()) {
        let mut l = st.collab.leaving.remove(i);
        let done = l.clean.join().unwrap_or_default();
        l.dirs.extend(done.dirs);
        left(st, l.dirs, &l.roots);
        if done.kept > 0 {
            st.status.info(fill(
                &trn(
                    "{name}: {n} file you changed stays in {path}",
                    "{name}: {n} files you changed stay in {path}",
                    done.kept,
                ),
                &[("name", &l.name), ("path", &l.path.display().to_string())],
            ));
        }
        if let Some((p, e)) = done.failed {
            st.status
                .error(failed(tr("cannot delete {path}: {error}"), &p, &e));
        }
    }
}

fn left<U>(st: &mut AppState<U>, mut dirs: Vec<PathBuf>, shown: &[GuestRoot]) {
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in &dirs {
        let _ = std::fs::remove_dir(d);
    }
    let _ = std::fs::remove_dir(st.dirs.shared_dir());
    let gone = |r: &PathBuf| {
        shown
            .iter()
            .any(|g| g.dir == *r && g.workspace == st.workspace.name)
            && !r.exists()
    };
    let gone = st.workspace.roots.iter().filter(|r| gone(r)).cloned();
    st.commands.extend(gone.map(Command::RemoveRoot));
}

const MAX_HIDDEN_ROOTS: usize = 50;

fn remember_removed_roots<U>(st: &mut AppState<U>) {
    let hidden = &mut st.config.collab_hidden_roots;
    let mut changed = false;
    for s in &mut st.collab.sessions {
        for g in s
            .roots
            .iter_mut()
            .filter(|g| g.workspace == st.workspace.name)
        {
            let shown = st.workspace.roots.contains(&g.dir);
            if shown == g.shown {
                continue;
            }
            g.shown = shown;
            hidden.retain(|h| *h != g.share);
            if !shown {
                hidden.push(g.share.clone());
                let over = hidden.len().saturating_sub(MAX_HIDDEN_ROOTS);
                hidden.drain(..over);
            }
            changed = true;
        }
    }
    if changed {
        st.touch_config();
    }
}

fn open_shared(docs: &mut DocStore, tabs: &crate::tabs::Tabs, path: &Path) -> Result<(), String> {
    let was_open = docs.get(path).is_some();
    if !was_open && !fits(path) {
        return Err(CollabError::TooLarge.to_string());
    }
    let doc = match docs.get_mut(path) {
        Some(d) => d,
        None => docs.open(path).map_err(|e| e.to_string())?,
    };
    if doc.is_shared() {
        return Ok(());
    }
    let r = doc.share().map_err(|e| e.to_string());
    if r.is_err() && !was_open {
        docs.close_if_unused(path, |p| tabs.is_open(p));
    }
    r
}

fn fits(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_SHARED_BYTES as u64)
}

fn share_file<U>(st: &mut AppState<U>, path: PathBuf) {
    open_panel(st);
    if session_of(&st.collab, &path).is_some() {
        return;
    }
    if !shareable(&path) {
        return st
            .status
            .error(cannot_share(tr("only text notes can be shared")));
    }
    if let Err(e) = open_shared(&mut st.docs, &st.tabs, &path) {
        return st.status.error(cannot_share(&e));
    }
    let mut s = Session::new(path.clone(), true, false);
    s.push_item(name(&path), path);
    host(st, s);
}

fn host<U>(st: &mut AppState<U>, mut s: Session) {
    let short = st.collab.password.trim().chars().count();
    let ids = if (1..wire::MIN_PASSWORD).contains(&short) {
        Err(fill(
            tr("the password needs at least {n} characters"),
            &[("n", &wire::MIN_PASSWORD.to_string())],
        ))
    } else {
        transport(&mut st.collab)
            .and_then(|t| Ok((t, wire::random()?, wire::random()?, wire::random()?)))
    };
    match ids {
        Ok((t, note, token, key)) => {
            (s.note, s.token, s.key) = (note, token, key);
            s.password = take_password(st);
            s.start(&*t, st.waker.clone());
            add(st, s);
        }
        Err(e) => {
            for it in &s.items {
                if let Some(d) = st.docs.get_mut(&it.path) {
                    d.unshare();
                }
                let tabs = &st.tabs;
                st.docs.close_if_unused(&it.path, |p| tabs.is_open(p));
            }
            st.status.error(cannot_share(&e));
        }
    }
}

pub struct Scan {
    pub found: Vec<(String, PathBuf)>,
    blobs: Vec<blobs::Blob>,
    pub skipped: usize,
    pub truncated: bool,
}

fn scan_folder(root: &Path, limit: usize) -> Scan {
    let mut scan = Scan {
        found: Vec::new(),
        blobs: Vec::new(),
        skipped: 0,
        truncated: false,
    };
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<(PathBuf, std::fs::Metadata)> = rd
            .flatten()
            .filter_map(|e| Some((e.path(), e.metadata().ok()?)))
            .collect();
        entries.sort_by(|a, b| b.0.cmp(&a.0));
        for (p, m) in entries {
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_none_or(|n| n.starts_with('.'))
            {
                continue;
            }
            if m.is_dir() {
                stack.push(p);
            } else if m.is_file() && blobs::sendable(&p) {
                match wire::rel_of(root, &p) {
                    Some(rel)
                        if m.len() <= wire::MAX_BLOB as u64
                            && scan.blobs.len() < blobs::MAX_BLOBS =>
                    {
                        scan.blobs.push(blobs::Blob { rel, path: p });
                    }
                    _ => scan.skipped += 1,
                }
            } else if m.is_file() && shareable(&p) {
                match wire::rel_of(root, &p) {
                    Some(_) if m.len() > MAX_SHARED_BYTES as u64 => scan.skipped += 1,
                    Some(rel) => scan.found.push((rel, p)),
                    None => scan.skipped += 1,
                }
                if scan.found.len() >= limit {
                    scan.truncated = true;
                    scan.found.sort();
                    return scan;
                }
            }
        }
    }
    scan.found.sort();
    scan
}

pub fn shareable(p: &Path) -> bool {
    !iron_sheets_core::FileKind::from_path(p).is_viewed()
}

fn share_folder<U>(st: &mut AppState<U>, dir: PathBuf) {
    open_panel(st);
    if st
        .collab
        .sessions
        .iter()
        .any(|s| s.host && s.folder && s.path == dir)
    {
        return;
    }
    let scan = scan_folder(&dir, MAX_FOLDER_FILES);
    let mut s = Session::new(dir.clone(), true, true);
    (s.skipped, s.truncated) = (scan.skipped, scan.truncated);
    s.blobs.list = scan.blobs;
    for (rel, path) in scan.found {
        if session_of(&st.collab, &path).is_some()
            || open_shared(&mut st.docs, &st.tabs, &path).is_err()
        {
            s.skipped += 1;
        } else {
            s.push_item(rel, path);
        }
    }
    if s.items.is_empty() {
        return st.status.error(cannot_share(&fill(
            tr("no text files in {folder}"),
            &[("folder", &name(&dir))],
        )));
    }
    if s.skipped > 0 || s.truncated {
        st.status.info(fill(
            tr("{name}: some files are not shared (binary, too large, already shared, unsafe name or over the limit of {max})"),
            &[("name", &name(&dir)), ("max", &MAX_FOLDER_FILES.to_string())],
        ));
    }
    host(st, s);
}

fn scratch_name(path: &Path) -> bool {
    let n = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let lower = n.to_ascii_lowercase();
    n.ends_with('~')
        || n == "4913"
        || (n.starts_with('#') && n.ends_with('#'))
        || [
            ".swp",
            ".swx",
            ".swo",
            ".tmp",
            ".bak",
            ".part",
            ".crdownload",
        ]
        .iter()
        .any(|e| lower.ends_with(e))
}

pub fn fs_rescan<U>(st: &mut AppState<U>) {
    let hosted = st.collab.sessions.iter().filter(|s| s.host && s.folder);
    for dir in hosted.map(|s| s.path.clone()).collect::<Vec<_>>() {
        share_new_files(st, &dir);
    }
}

fn share_new_files<U>(st: &mut AppState<U>, dir: &Path) {
    let scan = scan_folder(dir, MAX_FOLDER_FILES);
    let known = |p: &Path| {
        let mut hosted = st.collab.sessions.iter().filter(|s| s.host && s.folder);
        hosted.any(|s| s.item_of(p).is_some() || s.blobs.list.iter().any(|b| b.path == p))
    };
    let files = scan.found.into_iter().map(|(_, p)| p);
    let new: Vec<PathBuf> = files
        .chain(scan.blobs.into_iter().map(|b| b.path))
        .filter(|p| !known(p))
        .collect();
    for p in new {
        fs_changed(st, &p);
    }
}

pub fn fs_changed<U>(st: &mut AppState<U>, path: &Path) {
    let arrived = |s: &Session| {
        s.host
            && s.folder
            && path != s.path
            && wire::rel_of(&s.path, path)
                .is_some_and(|r| !r.split('/').any(|c| c.starts_with('.')))
            && !s.items.iter().any(|i| i.path.starts_with(path))
    };
    if st.collab.sessions.iter().any(arrived)
        && std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
    {
        return share_new_files(st, path);
    }
    if blobs::sendable(path) {
        for s in st.collab.sessions.iter_mut().filter(|s| s.host && s.folder) {
            s.blob_changed(path);
        }
        return;
    }
    let Some(i) =
        st.collab.sessions.iter().position(|s| {
            s.host && s.folder && path.starts_with(&s.path) && s.item_of(path).is_none()
        })
    else {
        return;
    };
    let s = &st.collab.sessions[i];
    if s.items.len() >= MAX_FOLDER_FILES
        || scratch_name(path)
        || !shareable(path)
        || !fits(path)
        || session_of(&st.collab, path).is_some()
    {
        return;
    }
    let Some(rel) =
        wire::rel_of(&s.path, path).filter(|r| !r.split('/').any(|c| c.starts_with('.')))
    else {
        return;
    };
    if open_shared(&mut st.docs, &st.tabs, path).is_err() {
        return;
    }
    let s = &mut st.collab.sessions[i];
    let id = s.push_item(rel.clone(), path.to_path_buf());
    s.send(Frame::Files(vec![(id, rel)]));
}

fn cannot_share(error: &str) -> String {
    fill(tr("Cannot share: {error}"), &[("error", error)])
}

fn add<U>(st: &mut AppState<U>, mut s: Session) {
    if ensure_seed(&mut st.config) {
        st.touch_config();
    }
    let c = &mut st.collab;
    if c.me == 0 {
        c.me = wire::random().map_or(1, u64::from_le_bytes);
    }
    c.next_id += 1;
    s.id = c.next_id;
    c.sessions.push(s);
}

fn join<U>(st: &mut AppState<U>, ticket: &str, password: Option<&str>) -> Result<(), String> {
    let t = Ticket::parse(ticket)?;
    let ticket = wire::ticket_text(ticket);
    let password = password.map(str::trim).filter(|p| !p.is_empty());
    if t.password && password.is_none() {
        return Err(tr("This share needs a password: enter it and press Join").into());
    }
    if st
        .collab
        .sessions
        .iter()
        .any(|s| !s.host && s.note == t.note && !matches!(s.conn, Conn::Failed(_)))
    {
        return Err(tr("this note is already joined").into());
    }
    let net = transport(&mut st.collab)?;
    if st.collab.key == [0; 32] {
        st.collab.key = wire::random()?;
    }
    let dir = st.dirs.shared_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| failed(tr("cannot create {path}: {error}"), &dir, &e))?;
    let share = if t.folder {
        t.name.as_str()
    } else {
        wire::split_ext(&t.name).0
    };
    let root = wire::create_guest_dir(&dir, share)
        .map_err(|e| failed(tr("cannot create a folder in {path}: {error}"), &dir, &e))?;
    let mut s = if t.folder {
        Session::new(root.clone(), false, true)
    } else {
        let path = wire::create_guest_file(&root, &t.name).map_err(|e| {
            let _ = std::fs::remove_dir(&root);
            failed(tr("cannot create a file in {path}: {error}"), &root, &e)
        })?;
        let joined = match st.docs.open(&path) {
            Ok(doc) => doc.join().map_err(|e| e.to_string()),
            Err(e) => Err(failed(tr("cannot open {path}: {error}"), &path, &e)),
        };
        if let Err(e) = joined {
            st.docs.remove(&path);
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_dir(&root);
            return Err(e);
        }
        let mut s = Session::new(path.clone(), false, false);
        s.push_item(t.name.clone(), path.clone());
        s.files.push(path.clone());
        st.commands.push(Command::OpenPath {
            path,
            new_tab: true,
            line: None,
        });
        s
    };
    (s.ticket, s.note, s.token, s.addr) = (Some(ticket), t.note, t.token, t.addr);
    s.key = st.collab.key;
    s.password = password.filter(|_| t.password).map(str::to_string);
    s.dirs.push(root.clone());
    let share = wire::clean_name(share);
    let hidden = st.config.collab_hidden_roots.contains(&share);
    if !hidden && st.workspace.root_of(&root).is_none() {
        let at = st.commands.len() - usize::from(!t.folder);
        st.commands.insert(at, Command::AddRoot(root.clone()));
    }
    if hidden {
        st.notify(
            fill(
                tr("{name} is not in the file list: you removed a shared folder of this name before"),
                &[("name", &share)],
            ),
            Some((tr("Add folder"), Command::AddRoot(root.clone()))),
            20,
        );
    }
    s.roots.push(GuestRoot {
        workspace: st.workspace.name.clone(),
        dir: root,
        share,
        shown: false,
    });
    s.start(&*net, st.waker.clone());
    add(st, s);
    Ok(())
}

fn failed(template: &str, p: &Path, e: &dyn std::fmt::Display) -> String {
    fill(
        template,
        &[
            ("path", &p.display().to_string()),
            ("error", &e.to_string()),
        ],
    )
}

fn make_parents(root: &Path, path: &Path, made: &mut Vec<PathBuf>) -> Result<(), String> {
    let inside = path.strip_prefix(root).map_err(|e| e.to_string())?;
    let mut dir = root.to_path_buf();
    for c in inside.parent().into_iter().flat_map(Path::components) {
        dir.push(c);
        if made.len() >= MAX_DIRS && !dir.exists() {
            return Err(tr("too many files").into());
        }
        match std::fs::create_dir(&dir) {
            Ok(()) => made.push(dir.clone()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && dir.is_dir() => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

fn new_file(root: &Path, path: &Path, made: &mut Vec<PathBuf>) -> Result<(), String> {
    let before = made.len();
    let r = make_parents(root, path, made)
        .and_then(|()| wire::create_new_file(path).map_err(|e| e.to_string()));
    if r.is_err() {
        for d in made.drain(before..).rev() {
            let _ = std::fs::remove_dir(d);
        }
    }
    r
}

fn guest_file(s: &mut Session, docs: &mut DocStore, id: u32, rel: &str) -> Result<(), String> {
    let path = wire::guest_path(&s.path, rel).ok_or_else(|| format!("bad path {rel:?}"))?;
    new_file(&s.path, &path, &mut s.dirs)?;
    s.files.push(path.clone());
    docs.open(&path)
        .map_err(|e| e.to_string())?
        .join()
        .map_err(|e| e.to_string())?;
    s.items.push(Item {
        id,
        rel: rel.to_string(),
        path,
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
    if s.items.iter().all(|it| {
        st.docs
            .get(&it.path)
            .is_some_and(super::super::docs::Doc::is_shared)
    }) {
        return s.start(&*t, st.waker.clone());
    }
    if s.host {
        let fresh = (|| Ok::<_, String>((wire::random()?, wire::random()?)))().and_then(|ids| {
            for it in &s.items {
                open_shared(&mut st.docs, &st.tabs, &it.path)
                    .map_err(|e| format!("{}: {e}", name(&it.path)))?;
            }
            Ok(ids)
        });
        match fresh {
            Ok((note, token)) => {
                (s.note, s.token, s.ticket) = (note, token, None);
                s.start(&*t, st.waker.clone());
            }
            Err(e) => s.fail(e),
        }
    } else if let Some(ticket) = s.ticket.clone() {
        let password = s.password.clone();
        match join(st, &ticket, password.as_deref()) {
            Ok(()) => {
                let mut old = st.collab.sessions.remove(i);
                let written = old.blobs.written();
                old.take_written(written, &mut st.status);
                let images = std::mem::take(&mut old.blobs.list);
                old.blobs.past.extend(images.into_iter().map(|b| b.path));
                if let Some(n) = st.collab.sessions.last_mut() {
                    n.roots.append(&mut old.roots);
                    n.blobs.stopped = old.blobs.stop();
                    n.blobs.past = old.blobs.past;
                    n.files.extend(old.files);
                    n.joined |= old.joined;
                    n.dirs.splice(0..0, old.dirs);
                }
            }
            Err(e) => st.collab.sessions[i].fail(e),
        }
    }
}

pub fn poll<U>(st: &mut AppState<U>) -> Option<Duration> {
    if !st.config.module_collab {
        turn_off(st);
    }
    talk::poll_keys(&mut st.collab);
    remember_removed_roots(st);
    finish_leaving(st);
    if let Some(rx) = &st.collab.picking
        && let Ok(picked) = rx.try_recv()
    {
        st.collab.picking = None;
        if let Some(dir) = picked {
            share_folder(st, dir);
        }
    }
    let mut notices: Vec<(String, u64)> = Vec::new();
    let mut undone = Vec::new();
    let mut gone: Vec<u64> = Vec::new();
    let mut refused: Vec<(u64, String)> = Vec::new();
    let me = Me {
        id: st.collab.me,
        config: &st.config,
        tabs: &st.tabs,
    };
    let mut next = (!st.collab.leaving.is_empty()).then_some(PACE);
    for s in &mut st.collab.sessions {
        let before = s.conn.clone();
        if let Some(d) = poll_one(s, &mut st.docs, &mut st.status, &me) {
            next = Some(next.map_or(d, |n| n.min(d)));
        }
        s.joined |= s.conn == Conn::Connected;
        undone.append(&mut s.undone);
        if std::mem::take(&mut s.refused)
            && !s.joined
            && let Conn::Failed(why) = &s.conn
        {
            refused.push((s.id, why.clone()));
            continue;
        }
        if s.conn != before {
            match &s.conn {
                Conn::Ended => {
                    st.status.info(fill(
                        tr("{name}: the host stopped sharing"),
                        &[("name", &name(&s.path))],
                    ));
                    gone.push(s.id);
                }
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
    for (text, path, step) in undone {
        st.notify(
            text,
            Some((tr("Take back"), Command::Collab(Op::TakeBack(path, step)))),
            20,
        );
    }
    for id in gone {
        match st.config.collab_on_end.as_str() {
            "delete" => stop(st, id),
            "keep" => keep(st, id),
            _ => st.collab.ask_end.push(id),
        }
    }
    for (id, why) in refused {
        let Some(s) = st.collab.sessions.iter().find(|s| s.id == id) else {
            continue;
        };
        let ticket = s.ticket.clone().unwrap_or_default();
        stop(st, id);
        open_panel(st);
        (st.collab.join_text, st.collab.join_error) = (ticket, Some(why));
    }
    if let Some(d) = follow_step(st) {
        next = Some(next.map_or(d, |n| n.min(d)));
    }
    next
}

struct Me<'a> {
    id: u64,
    config: &'a iron_sheets_core::config::AppConfig,
    tabs: &'a crate::tabs::Tabs,
}

fn ended(s: &Session, docs: &DocStore) -> Vec<(u32, String)> {
    s.items
        .iter()
        .filter_map(|it| {
            let why = match docs.get(&it.path) {
                Some(d) if d.is_shared() => return None,
                None => tr("the note was closed").to_string(),
                Some(d) => d.collab_ended().map_or(
                    tr("sharing ended").to_string(),
                    std::string::ToString::to_string,
                ),
            };
            Some((
                it.id,
                if s.folder {
                    format!("{}: {why}", it.rel)
                } else {
                    why
                },
            ))
        })
        .collect()
}

fn drop_item(s: &mut Session, docs: &mut DocStore, id: u32) -> Option<Item> {
    let i = s.items.iter().position(|it| it.id == id)?;
    let it = s.items.remove(i);
    if let Some(d) = docs.get_mut(&it.path) {
        d.unshare();
    }
    s.clear_comments(|c| c.item() != Some(id));
    s.peers
        .iter_mut()
        .filter(|p| p.item == Some(id))
        .for_each(|p| {
            (p.item, p.sel, p.top) = (None, None, None);
        });
    Some(it)
}

fn poll_one(
    s: &mut Session,
    docs: &mut DocStore,
    status: &mut crate::state::Status,
    me: &Me<'_>,
) -> Option<Duration> {
    let mut updates: Vec<Pending> = Vec::new();
    let events: Vec<NetEvent> =
        s.rx.as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
    let written = s.blobs.written();
    s.take_written(written, status);
    if s.conn == Conn::Ended {
        return None;
    }
    let gone = ended(s, docs);
    let failed = matches!(s.conn, Conn::Failed(_));
    if s.folder && !failed && !gone.is_empty() && gone.len() < s.items.len() {
        for (id, why) in gone {
            drop_item(s, docs, id);
            if s.host {
                s.send(Frame::Ended(Some(id)));
            }
            status.info(fill(
                tr("{name}: no longer shared: {reason}"),
                &[("name", &name(&s.path)), ("reason", &why)],
            ));
        }
    } else if let Some((_, why)) = gone.into_iter().next() {
        if !failed {
            if s.host {
                s.send(Frame::Ended(None));
            }
            s.fail(why);
        }
        return None;
    }
    let sv_of = |docs: &DocStore, it: &Item| {
        docs.get(&it.path)
            .and_then(|d| d.collab_state_vector().ok())
    };
    for ev in events {
        match ev {
            NetEvent::Listening(addr) => {
                s.ticket = Some(
                    Ticket {
                        note: s.note,
                        token: s.token,
                        folder: s.folder,
                        password: s.password.is_some(),
                        name: name(&s.path),
                        addr,
                    }
                    .encode(),
                );
                s.conn = Conn::Waiting;
            }
            NetEvent::Connected(p, who) if !s.host => {
                s.forget_peer();
                s.clear_comments(|_| false);
                s.remotes.push(Remote {
                    link: p,
                    answered: Vec::new(),
                    wanted: Default::default(),
                    blobs: Default::default(),
                    blob_sent: false,
                    id: None,
                    who,
                    talk: (Instant::now(), 0),
                });
                for it in &s.items {
                    if let Some(sv) = sv_of(docs, it) {
                        s.send(Frame::Sv(it.id, sv));
                    }
                }
            }
            NetEvent::Connected(p, who) => {
                s.remotes.push(Remote {
                    link: p,
                    answered: Vec::new(),
                    wanted: Default::default(),
                    blobs: (0..s.blobs.list.len()).collect(),
                    blob_sent: false,
                    id: None,
                    who,
                    talk: (Instant::now(), 0),
                });
                s.conn = Conn::Connected;
                s.sent = None;
                status.info(fill(
                    tr("{name}: a peer joined"),
                    &[("name", &name(&s.path))],
                ));
                s.send_to(p, &s.manifest());
                for it in &s.items {
                    if let Some(sv) = sv_of(docs, it) {
                        s.send_to(p, &Frame::Sv(it.id, sv));
                    }
                }
                let known = s.peers.iter().map(|q| Presence {
                    id: q.id,
                    name: q.name.clone(),
                    color: q.color,
                    item: q.item,
                    top: q.top,
                    sel: q.sticky.clone(),
                    host: q.host,
                });
                for q in known.chain(s.inbox.iter().cloned()) {
                    s.send_to(p, &Frame::Presence(q));
                }
                s.send_comments_to(p);
            }
            NetEvent::Frame(p, f) if s.remotes.iter().any(|r| r.link == p) => match f {
                Incoming::Sv(i, _) if s.remote(p).is_some_and(|r| r.answered.contains(&i)) => {}
                Incoming::Sv(i, sv) => {
                    if s.item(i).is_none() {
                        continue;
                    }
                    if let Some(r) = s.remote(p) {
                        r.answered.push(i);
                        r.wanted.push_back((i, sv));
                    }
                    if !s.host && s.conn != Conn::Connected {
                        s.conn = Conn::Connected;
                        status.info(fill(
                            tr("{name}: connected to the host"),
                            &[("name", &name(&s.path))],
                        ));
                    }
                }
                Incoming::Files(list) if !s.host && s.folder => {
                    let mut bad = Vec::new();
                    for (i, rel) in list {
                        if s.item(i).is_some() || s.items.len() >= MAX_FOLDER_FILES {
                            continue;
                        }
                        match guest_file(s, docs, i, &rel) {
                            Ok(()) => {
                                if let Some(sv) = s.item(i).and_then(|it| sv_of(docs, it)) {
                                    s.send(Frame::Sv(i, sv));
                                }
                            }
                            Err(e) => bad.push(format!("{rel}: {e}")),
                        }
                    }
                    s.not_taken(&bad, status);
                    if s.conn != Conn::Connected {
                        s.conn = Conn::Connected;
                        status.info(fill(
                            tr("{name}: connected to the host"),
                            &[("name", &name(&s.path))],
                        ));
                    }
                }
                Incoming::File(rel, bytes) if !s.host && s.folder => {
                    if !s.blobs.write(&s.path, rel, bytes) {
                        s.fail(
                            tr("the host sends files faster than this computer can store them")
                                .into(),
                        );
                        return None;
                    }
                }
                Incoming::Took if s.host => {
                    if let Some(r) = s.remote(p) {
                        r.blob_sent = false;
                    }
                }
                Incoming::Update(i, from, update) if s.item(i).is_some() => {
                    let author = if s.host {
                        s.remote(p).and_then(|r| r.id).unwrap_or(0)
                    } else {
                        from
                    };
                    updates.push(Pending {
                        link: p,
                        item: i,
                        author,
                        update,
                        reverted: None,
                    });
                }
                Incoming::Reverted(r) if !s.host && s.item(r.item).is_some() => {
                    updates.push(Pending {
                        link: p,
                        item: r.item,
                        author: r.by,
                        update: r.update,
                        reverted: Some((r.targets, r.what)),
                    });
                }
                Incoming::Refused(why) if !s.host => {
                    s.refused = [wire::WRONG_PASSWORD, wire::TOO_MANY].contains(&why.as_str());
                    s.fail(fill(
                        tr("the host refused: {reason}"),
                        &[("reason", &refusal(&why))],
                    ));
                }
                Incoming::Ended(None) if !s.host => {
                    for it in &s.items {
                        if let Some(d) = docs.get_mut(&it.path) {
                            d.unshare();
                        }
                    }
                    s.link = None;
                    s.rx = None;
                    s.forget_peer();
                    s.clear_comments(|_| false);
                    s.conn = Conn::Ended;
                    return None;
                }
                Incoming::Ended(Some(i)) if !s.host => {
                    if let Some(it) = drop_item(s, docs, i) {
                        status.info(fill(
                            tr("{name}: the host stopped sharing {file}"),
                            &[("name", &name(&s.path)), ("file", &it.rel)],
                        ));
                    }
                }
                Incoming::Presence(q) if s.conn == Conn::Connected => {
                    s.take_presence(p, q, me.id, docs);
                }
                Incoming::Chat(n) if s.conn == Conn::Connected => {
                    s.take_talk(p, Frame::Chat(n), me);
                }
                Incoming::Comment(op) if s.conn == Conn::Connected => {
                    s.take_talk(p, Frame::Comment(op), me);
                }
                Incoming::Left(id) if !s.host => {
                    s.peers.retain(|q| q.id != id);
                    s.inbox.retain(|q| q.id != id);
                }
                Incoming::Hello { .. }
                | Incoming::Update(..)
                | Incoming::Files(_)
                | Incoming::File(..)
                | Incoming::Took
                | Incoming::Refused(_)
                | Incoming::Presence(_)
                | Incoming::Left(_)
                | Incoming::Ended(_)
                | Incoming::Chat(_)
                | Incoming::Comment(_)
                | Incoming::Reverted(_) => {}
            },
            NetEvent::Frame(..) => {}
            NetEvent::Presence(p, slot) => {
                let newest = slot.lock().take();
                if let Some(q) = newest
                    .filter(|_| s.conn == Conn::Connected && s.remotes.iter().any(|r| r.link == p))
                {
                    s.take_presence(p, q, me.id, docs);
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
    let mut edited: Vec<u32> = Vec::new();
    let mut updates = updates.into_iter().peekable();
    while let Some(mut first) = updates.next() {
        let (i, author, link) = (first.item, first.author, first.link);
        let reverted = first.reverted.take();
        let mut run = vec![first];
        while reverted.is_none()
            && let Some(n) =
                updates.next_if(|n| n.item == i && n.author == author && n.reverted.is_none())
        {
            run.push(n);
        }
        edited.push(i);
        let relay: Vec<(u64, Vec<u8>)> = run
            .iter()
            .filter(|u| s.host && s.remotes.iter().any(|r| r.link != u.link))
            .map(|u| (u.link, u.update.encode_v1()))
            .collect();
        let mut run: Vec<yrs::Update> = run.into_iter().map(|u| u.update).collect();
        let u = if run.len() == 1 {
            run.remove(0)
        } else {
            yrs::Update::merge_updates(run)
        };
        let Some(path) = s.item(i).map(|it| it.path.clone()) else {
            continue;
        };
        let Some(doc) = docs.get_mut(&path) else {
            continue;
        };
        let applied = match reverted {
            None => doc.collab_apply(u, author),
            Some((targets, what)) => {
                let mine = targets.contains(&me.id);
                doc.collab_apply_reverted(u, author, targets).map(|step| {
                    if let Some(step) = step.filter(|_| mine)
                        && s.remote(link)
                            .is_some_and(|r| talk::allow(&mut r.talk, Instant::now()))
                    {
                        let text = fill(
                            tr("{name} undid your change in {note}: {what}"),
                            &[
                                ("name", &s.known(author).0),
                                ("note", &name(&path)),
                                ("what", &what),
                            ],
                        );
                        s.undone.push((text, path.clone(), step));
                    }
                })
            }
        };
        match applied {
            Err(e) if !doc.is_shared() => {
                s.fail(e.to_string());
                return None;
            }
            Err(e) => status.error(format!("{}: {e}", name(&path))),
            Ok(()) => {
                for (from, b) in relay {
                    s.send_except(Some(from), &Frame::Update(i, author, b));
                }
            }
        }
    }
    let placing = s.place_comments(docs);
    let waiting = answer(s, docs, status) || placing;
    let waiting = s.send_blobs() || waiting;
    let connected = s.conn == Conn::Connected;
    for it in &s.items {
        let own = docs
            .get_mut(&it.path)
            .map(|d| {
                d.collab_set_me(me.id);
                for p in &s.peers {
                    d.history.name_peer(p.id, &p.name);
                }
                d.collab_take_out()
            })
            .unwrap_or_default();
        if connected {
            for o in own {
                s.send(match o.reverted {
                    None => Frame::Update(it.id, me.id, o.update),
                    Some((targets, what)) => Frame::Reverted(wire::Reverted {
                        item: it.id,
                        by: me.id,
                        targets,
                        what,
                        update: o.update,
                    }),
                });
            }
        }
    }
    if !connected {
        return waiting.then_some(PACE);
    }
    let now = Instant::now();
    let mut next = waiting.then_some(PACE);
    if !s.inbox.is_empty() {
        match s.taken.map(|t| t + PRESENCE_EVERY).filter(|&d| d > now) {
            Some(d) => next = Some(d - now),
            None => {
                s.taken = Some(now);
                for p in std::mem::take(&mut s.inbox) {
                    let peer = Peer {
                        id: p.id,
                        name: p.name,
                        color: p.color,
                        item: p.item.filter(|&i| s.items.iter().any(|it| it.id == i)),
                        top: p.top,
                        sel: None,
                        version: u64::MAX,
                        host: p.host,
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
    for r in &mut s.peers {
        let Some(doc) = r
            .item
            .and_then(|i| s.items.iter().find(|it| it.id == i))
            .and_then(|it| docs.get(&it.path))
            .filter(|d| d.version != r.version)
        else {
            continue;
        };
        let fresh = r.item.is_some_and(|i| edited.contains(&i));
        let mapped = (!fresh).then(|| map(doc, r.sel, r.version)).flatten();
        r.sel = mapped.or_else(|| {
            r.sticky
                .as_ref()
                .and_then(|(a, h)| Some((doc.collab_resolve(a)?, doc.collab_resolve(h)?)))
        });
        r.version = doc.version;
    }
    let mine = local_sel(me.tabs, &s.items, docs);
    let color = my_color(me.config);
    let item = mine.map(|m| m.0);
    let top = mine.and_then(|m| m.2);
    let doc = mine
        .and_then(|(i, ..)| s.item(i))
        .and_then(|it| docs.get(&it.path));
    let sel = mine.and_then(|m| m.1);
    let due = match &s.sent {
        None => Some(now),
        Some(l) => {
            let moved = l.item != item
                || l.top != top
                || doc.is_some_and(|d| map(d, l.sel, l.version) != sel)
                || l.name != me.config.collab_name
                || l.color != color;
            moved.then_some(l.at + PRESENCE_EVERY)
        }
    };
    match due {
        Some(d) if d <= now => {
            let sticky = doc
                .zip(sel)
                .and_then(|(doc, (a, h))| Some((doc.collab_sticky(a)?, doc.collab_sticky(h)?)));
            s.send(Frame::Presence(Presence {
                id: me.id,
                name: my_name(me.config),
                color,
                item,
                top,
                sel: sticky,
                host: s.host,
            }));
            s.sent = Some(Sent {
                at: now,
                item,
                top,
                sel,
                version: doc.map_or(0, |d| d.version),
                name: me.config.collab_name.clone(),
                color,
            });
        }
        Some(d) => next = Some(next.map_or(d - now, |n: Duration| n.min(d - now))),
        None => {}
    }
    next
}

fn answer(s: &mut Session, docs: &DocStore, status: &mut crate::state::Status) -> bool {
    let mut waiting = false;
    for ri in 0..s.remotes.len() {
        let link = s.remotes[ri].link;
        while !s.remotes[ri].wanted.is_empty() {
            if s.link.as_ref().map_or(0, |l| l.queued(link)) > SV_BUDGET {
                waiting = true;
                break;
            }
            let Some((i, sv)) = s.remotes[ri].wanted.pop_front() else {
                break;
            };
            let Some(it) = s.item(i) else { continue };
            let label = if s.folder {
                it.rel.clone()
            } else {
                name(&s.path)
            };
            let Some(doc) = docs.get(&it.path) else {
                continue;
            };
            match doc.collab_diff(&sv) {
                Ok(d) if d.len() > MAX_UPDATE_BYTES => {
                    let why =
                        crate::tr_noop!("the note with its edit history is too large to send");
                    if s.host {
                        s.send_to(link, &Frame::Refused(why.into()));
                    }
                    status.error(format!("{label}: {}", tr(why)));
                }
                Ok(d) => s.send_to(link, &Frame::Update(i, 0, d)),
                Err(e) => status.error(format!("{label}: {e}")),
            }
        }
    }
    waiting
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

type Mine = (u32, Option<(usize, usize)>, Option<u32>);

fn local_sel(tabs: &crate::tabs::Tabs, items: &[Item], docs: &DocStore) -> Option<Mine> {
    let item = |p: &Path| items.iter().find(|it| it.path == p).map(|it| it.id);
    let active = tabs.active_tab().filter(|t| item(&t.path).is_some());
    let t = active.or_else(|| tabs.tabs.iter().find(|t| item(&t.path).is_some()))?;
    let id = item(&t.path)?;
    let sel = docs
        .get(&t.path)
        .and_then(|d| d.map_selections(t.sel_version, &t.sel))
        .map(|s| (s.primary().anchor, s.primary().head));
    Some((id, sel, active.and_then(top_line)))
}

pub fn top_line(t: &crate::tabs::Tab) -> Option<u32> {
    let (a, b) = (&t.editor_scroll, &t.preview_scroll);
    let (first, second) = if t.view == iron_sheets_core::config::ViewMode::Preview {
        (b, a)
    } else {
        (a, b)
    };
    let pane = [first, second].into_iter().find(|p| !p.map.is_empty())?;
    Some(pane.map.line_for_y(pane.shown).max(0.0) as u32)
}

fn refusal(why: &str) -> String {
    match why {
        wire::WRONG_PASSWORD => tr("wrong password").into(),
        wire::TOO_MANY => tr("too many wrong passwords: wait a minute and try again").into(),
        wire::NOT_A_HELLO => {
            tr("the host runs an older version of iron sheets: both sides need the same version")
                .into()
        }
        wire::OLD_PEER => {
            tr("this share needs a newer version of iron sheets: update it to join").into()
        }
        _ => why.to_string(),
    }
}

fn follow<U>(st: &mut AppState<U>, session: u64, peer: u64) {
    let Some(p) = st
        .collab
        .sessions
        .iter()
        .find(|s| s.id == session)
        .and_then(|s| s.peers.iter().find(|p| p.id == peer))
    else {
        return;
    };
    st.status.info(fill(
        tr("Following {name}: scroll or press Esc to stop"),
        &[("name", &p.name)],
    ));
    st.collab.follow = Some(Following {
        session,
        peer,
        name: p.name.clone(),
        opened: None,
        opened_at: Some(Instant::now()),
        on_note: false,
        seen: None,
        caret: false,
    });
}

pub fn unfollow<U>(st: &mut AppState<U>, why: Option<&str>) {
    if let Some(f) = st.collab.follow.take() {
        st.status.info(fill(
            why.unwrap_or(tr("Stopped following {name}")),
            &[("name", &f.name)],
        ));
    }
}

pub const FOLLOW_OPEN_WAIT: Duration = Duration::from_secs(2);

fn follow_step<U>(st: &mut AppState<U>) -> Option<Duration> {
    let f = st.collab.follow.as_mut()?;
    let peer = st
        .collab
        .sessions
        .iter()
        .find(|s| s.id == f.session && matches!(s.conn, Conn::Connected))
        .and_then(|s| {
            let p = s.peers.iter().find(|p| p.id == f.peer)?;
            let at = p.item.and_then(|i| Some((i, s.item(i)?.path.clone())));
            Some((at, p.top, p.sel.map(|(_, h)| h)))
        });
    let Some((at, top, head)) = peer else {
        unfollow(st, Some(tr("{name} left: stopped following")));
        return None;
    };
    let (item, path) = at?;
    let active = st.tabs.active_tab().map(|t| t.path.clone());
    if active.as_deref() != Some(path.as_path()) {
        if f.on_note && f.opened == Some(item) {
            unfollow(st, None);
            return None;
        }
        if f.opened != Some(item) {
            (f.opened, f.opened_at, f.on_note) = (Some(item), Some(Instant::now()), false);
            st.commands.push(Command::OpenPath {
                path,
                new_tab: false,
                line: None,
            });
            return Some(FOLLOW_OPEN_WAIT);
        }
        let waited = f.opened_at.map_or(Duration::ZERO, |t| t.elapsed());
        if waited >= FOLLOW_OPEN_WAIT {
            st.status.error(fill(
                tr("Stopped following: could not open {file}"),
                &[("file", &name(&path))],
            ));
            st.collab.follow = None;
            return None;
        }
        return Some(FOLLOW_OPEN_WAIT.saturating_sub(waited));
    }
    let caret = head.and_then(|h| Some(st.docs.get_mut(&path)?.line_index().line_of(h) as u32));
    let t = st.tabs.active_tab_mut()?;
    if !f.on_note {
        (f.opened, f.on_note) = (Some(item), true);
        (t.editor_scroll.touched, t.preview_scroll.touched) = (false, false);
    } else if t.editor_scroll.touched || t.preview_scroll.touched {
        unfollow(st, None);
        return None;
    }
    f.caret = match f.seen {
        None => top.is_none(),
        Some((_, c)) if c != caret => true,
        Some((t, _)) if t != top => false,
        Some(_) => f.caret,
    };
    f.seen = Some((top, caret));
    let caret = caret.filter(|_| f.caret);
    let (mut moved, mut waiting) = (false, false);
    for (pane, on) in [&mut t.editor_scroll, &mut t.preview_scroll]
        .into_iter()
        .zip(shown_panes(t.view))
    {
        if !on || pane.force.is_some() {
            continue;
        }
        match follow_offset(pane, top, caret) {
            Some(y) if (y - pane.shown).abs() > 1.0 => {
                pane.force = Some(y);
                moved = true;
            }
            Some(_) => {}
            None => waiting = true,
        }
    }
    if moved {
        Some(Duration::ZERO)
    } else {
        let early = f.opened_at.is_some_and(|t| t.elapsed() < FOLLOW_OPEN_WAIT);
        (waiting && early).then_some(PACE)
    }
}

fn shown_panes(view: iron_sheets_core::config::ViewMode) -> [bool; 2] {
    use iron_sheets_core::config::ViewMode;
    match view {
        ViewMode::Preview => [false, true],
        ViewMode::Split => [true, true],
        _ => [true, false],
    }
}

pub fn follow_offset(
    pane: &crate::scrollsync::PaneScroll,
    top: Option<u32>,
    caret: Option<u32>,
) -> Option<f32> {
    if pane.map.is_empty() || pane.viewport_h <= 0.0 {
        return None;
    }
    let mut y = top.map_or(pane.shown, |l| pane.map.y_for_line(l as f32));
    if let Some(c) = caret.map(|c| c as f32) {
        let (a, b) = (pane.map.y_for_line(c), pane.map.y_for_line(c + 1.0));
        if a < y || b > y + pane.viewport_h {
            y = a - pane.viewport_h / 3.0;
        }
    }
    Some(y.clamp(0.0, pane.max_offset()))
}

fn name(p: &std::path::Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests;
