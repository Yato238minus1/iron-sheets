use super::{Collab, Conn, Me, Session, map, name};
use crate::collab::wire::{self, Anchor, CommentOp, Frame, Note};
use crate::docs::DocStore;
use crate::i18n::{fill, tr};
use crate::state::AppState;
use crossbeam_channel::Receiver;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MAX_CHAT: usize = 500;
pub const MAX_COMMENTS: usize = 100;
pub const MAX_REPLIES: usize = 50;
pub const MAX_SESSION_NOTES: usize = 2000;
pub const TALK_PER_SEC: usize = 10;
pub const MAX_PDF_BYTES: u64 = 256 * 1024 * 1024;
pub const PLACE_BUDGET: Duration = Duration::from_millis(2);

#[derive(Debug, Clone)]
pub struct ChatMsg {
    pub seq: u64,
    pub note: Note,
    pub mine: bool,
}

#[derive(Debug, Clone)]
pub struct Comment {
    pub id: u64,
    pub anchor: Anchor,
    pub thread: Vec<Note>,
    pub range: Option<(usize, usize)>,
    pub line: Option<usize>,
    pub version: u64,
}

#[derive(Debug, Clone)]
pub struct Draft {
    pub session: u64,
    pub anchor: Anchor,
    pub quote: String,
    pub text: String,
    pub focus: bool,
}

pub enum PdfKey {
    Hashing(Receiver<Option<[u8; 32]>>),
    Ready([u8; 32]),
    Failed,
}

impl Collab {
    pub fn unread(&self) -> usize {
        self.sessions.iter().map(|s| s.unread).sum()
    }

    pub fn mark_read(&mut self) {
        for s in &mut self.sessions {
            s.unread = 0;
        }
    }
}

impl Comment {
    pub fn item(&self) -> Option<u32> {
        match &self.anchor {
            Anchor::Text(i, ..) => Some(*i),
            Anchor::Pdf(..) => None,
        }
    }

    pub fn author(&self) -> u64 {
        self.thread.first().map_or(0, |n| n.from)
    }

    pub fn pdf(&self) -> Option<&[u8; 32]> {
        match &self.anchor {
            Anchor::Pdf(k, _) => Some(k),
            Anchor::Text(..) => None,
        }
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn my_note<U>(st: &AppState<U>, text: &str) -> Note {
    Note {
        from: st.collab.me,
        name: super::my_name(&st.config),
        color: super::my_color(&st.config),
        at: now_ms(),
        text: wire::clean_text(text),
    }
}

fn checked_text(status: &mut crate::state::Status, text: &str) -> Option<String> {
    let text = wire::clean(text);
    if text.len() > wire::MAX_TEXT {
        status.error(fill(
            tr("The text is too long (at most {n} bytes)"),
            &[("n", &wire::MAX_TEXT.to_string())],
        ));
        return None;
    }
    Some(text)
}

fn same_place(a: &Anchor, b: &Anchor) -> bool {
    match (a, b) {
        (Anchor::Text(x, ..), Anchor::Text(y, ..)) => x == y,
        (Anchor::Pdf(x, _), Anchor::Pdf(y, _)) => x == y,
        _ => false,
    }
}

impl Session {
    fn notes(&self) -> usize {
        self.comments.iter().map(|c| c.thread.len()).sum()
    }

    pub(super) fn push_chat(&mut self, mut note: Note, mine: bool) {
        note.at = note.at.min(now_ms());
        self.chat_seq += 1;
        if self.chat.len() >= MAX_CHAT {
            self.chat.pop_front();
        }
        self.chat.push_back(ChatMsg {
            seq: self.chat_seq,
            note,
            mine,
        });
        if !mine {
            self.unread += 1;
        }
    }

    pub fn may_resolve(&self, id: u64, who: u64) -> bool {
        self.host || self.comments.iter().any(|c| c.id == id && c.author() == who)
    }

    fn check_comment(&self, op: &CommentOp) -> Result<(), &'static str> {
        let find = |id: &u64| {
            self.comments
                .iter()
                .find(|c| c.id == *id)
                .ok_or(crate::tr_noop!("no such comment"))
        };
        match op {
            CommentOp::New(id, anchor, _) => {
                if self.comments.iter().any(|c| c.id == *id) {
                    return Err("duplicate");
                }
                if let Anchor::Text(i, ..) = anchor
                    && self.item(*i).is_none()
                {
                    return Err("unknown note");
                }
                if self
                    .comments
                    .iter()
                    .filter(|c| same_place(&c.anchor, anchor))
                    .count()
                    >= MAX_COMMENTS
                    || self.notes() >= MAX_SESSION_NOTES
                {
                    return Err(crate::tr_noop!("too many comments on this file"));
                }
            }
            CommentOp::Reply(id, note) => {
                if find(id)?.thread.len() > MAX_REPLIES || self.notes() >= MAX_SESSION_NOTES {
                    return Err(crate::tr_noop!("too many replies"));
                }
                if note.text.is_empty() {
                    return Err("empty");
                }
            }
            CommentOp::Resolve(id) => {
                find(id)?;
            }
        }
        Ok(())
    }

    pub(super) fn apply_comment(&mut self, op: &CommentOp) -> Result<(), &'static str> {
        self.check_comment(op)?;
        self.comments_gen += 1;
        match op {
            CommentOp::New(id, anchor, note) => {
                let mut note = note.clone();
                note.at = note.at.min(now_ms());
                self.comments.push(Comment {
                    id: *id,
                    anchor: anchor.clone(),
                    thread: vec![note],
                    range: None,
                    line: None,
                    version: u64::MAX,
                });
            }
            CommentOp::Reply(id, note) => {
                let mut note = note.clone();
                note.at = note.at.min(now_ms());
                if let Some(c) = self.comments.iter_mut().find(|c| c.id == *id) {
                    c.thread.push(note);
                }
            }
            CommentOp::Resolve(id) => self.comments.retain(|c| c.id != *id),
        }
        Ok(())
    }

    pub(super) fn clear_comments(&mut self, keep: impl Fn(&Comment) -> bool) {
        self.comments.retain(keep);
        self.comments_gen += 1;
    }

    fn guest_send(&mut self, status: &mut crate::state::Status, f: Frame) -> bool {
        if let Frame::Comment(op) = &f
            && let Err(why) = self.check_comment(op)
        {
            status.error(tr(why));
            return false;
        }
        if !allow(&mut self.talk, Instant::now()) {
            status.error(fill(
                tr("Slow down: at most {n} messages or comments a second"),
                &[("n", &TALK_PER_SEC.to_string())],
            ));
            return false;
        }
        self.send_talk(f);
        true
    }

    pub(super) fn send_talk(&self, frame: Frame) {
        if self.conn == Conn::Connected {
            self.send(frame);
        }
    }

    fn known(&self, id: u64) -> (String, [u8; 3]) {
        self.inbox
            .iter()
            .find(|p| p.id == id)
            .map(|p| (p.name.clone(), p.color))
            .or_else(|| {
                self.peers
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| (p.name.clone(), p.color))
            })
            .unwrap_or_else(|| (wire::clean_name(""), wire::color_of(id)))
    }

    pub(super) fn take_talk(&mut self, link: u64, mut f: Frame, me: &Me<'_>) {
        let author = match &mut f {
            Frame::Chat(n) | Frame::Comment(CommentOp::New(_, _, n) | CommentOp::Reply(_, n)) => {
                Some(n)
            }
            _ => None,
        };
        let from = author.as_ref().map(|n| n.from);
        if self.host {
            if from == Some(me.id) || !self.claim(link, from) {
                return;
            }
            let Some(r) = self.remote(link) else { return };
            if !allow(&mut r.talk, Instant::now()) {
                return;
            }
            let who = r.id;
            if let (Some(n), Some(id)) = (author, who) {
                (n.name, n.color) = self.known(id);
            }
            if let Frame::Comment(CommentOp::Resolve(c)) = &f
                && !who.is_some_and(|w| self.may_resolve_as_guest(*c, w))
            {
                return;
            }
        }
        let mine = from == Some(me.id);
        let ok = match &f {
            Frame::Chat(n) if !n.text.is_empty() => {
                self.push_chat(n.clone(), mine);
                true
            }
            Frame::Comment(op) => self.apply_comment(op).is_ok(),
            _ => false,
        };
        if ok && self.host {
            self.send(f);
        }
    }

    fn may_resolve_as_guest(&self, id: u64, who: u64) -> bool {
        self.comments.iter().any(|c| c.id == id && c.author() == who)
    }

    pub(super) fn claim(&mut self, link: u64, id: Option<u64>) -> bool {
        let Some(id) = id else {
            return self.remote(link).is_some();
        };
        if self.remotes.iter().any(|r| r.link != link && r.id == Some(id)) {
            return false;
        }
        let Some(r) = self.remote(link) else { return false };
        if r.id.is_some_and(|x| x != id) {
            return false;
        }
        r.id = Some(id);
        true
    }

    pub(super) fn send_comments_to(&self, link: u64) {
        for c in &self.comments {
            let mut t = c.thread.iter();
            let Some(first) = t.next() else { continue };
            self.send_to(
                link,
                &Frame::Comment(CommentOp::New(c.id, c.anchor.clone(), first.clone())),
            );
            for n in t {
                self.send_to(link, &Frame::Comment(CommentOp::Reply(c.id, n.clone())));
            }
        }
    }

    pub(super) fn place_comments(&mut self, docs: &mut DocStore) -> bool {
        let start = Instant::now();
        let mut pending = false;
        for c in &mut self.comments {
            let Anchor::Text(i, a, b) = &c.anchor else {
                continue;
            };
            let Some(doc) = self
                .items
                .iter()
                .find(|it| it.id == *i)
                .and_then(|it| docs.get_mut(&it.path))
                .filter(|d| d.version != c.version)
            else {
                continue;
            };
            let mut range = map(doc, c.range, c.version);
            if range.is_none() {
                if start.elapsed() >= PLACE_BUDGET {
                    pending = true;
                    continue;
                }
                range = doc
                    .collab_resolve(a)
                    .zip(doc.collab_resolve(b))
                    .map(|(x, y)| (x.min(y), x.max(y)));
            }
            c.range = range;
            c.line = range.map(|(x, _)| doc.line_index().line_of(x));
            c.version = doc.version;
        }
        pending
    }
}

fn allow(t: &mut (Instant, usize), now: Instant) -> bool {
    if now.saturating_duration_since(t.0) >= Duration::from_secs(1) {
        *t = (now, 0);
    }
    t.1 += 1;
    t.1 <= TALK_PER_SEC
}

fn live(st: &mut crate::state::Status, s: &Session) -> bool {
    let ok = s.conn == Conn::Connected;
    if !ok {
        st.error(tr("Cannot send: not connected to anyone in this share yet"));
    }
    ok
}

pub(super) fn chat<U>(st: &mut AppState<U>, id: u64, text: &str) {
    let Some(text) = checked_text(&mut st.status, text).filter(|t| !t.is_empty()) else {
        return;
    };
    let note = my_note(st, &text);
    let Some(s) = st.collab.sessions.iter_mut().find(|s| s.id == id) else {
        return;
    };
    if !live(&mut st.status, s) {
        return;
    }
    if s.host {
        s.send_talk(Frame::Chat(note.clone()));
        s.push_chat(note, true);
    } else if !s.guest_send(&mut st.status, Frame::Chat(note)) {
        return;
    }
    st.collab.chat_input.remove(&id);
}

pub(super) fn start_comment<U>(st: &mut AppState<U>) {
    let Some(t) = st.tabs.active_tab() else {
        return;
    };
    let path = t.path.clone();
    let Some(s) = super::session_of(&st.collab, &path) else {
        return st
            .status
            .error(tr("Comments need a shared note: share it or join a share first"));
    };
    let (sid, item) = (s.id, s.item_of(&path).map(|i| i.id));
    let range = st
        .docs
        .get(&path)
        .and_then(|d| d.map_selections(t.sel_version, &t.sel))
        .map(|s| s.primary().range());
    let anchor = item.zip(range.filter(|r| !r.is_empty())).and_then(|(i, r)| {
        let d = st.docs.get(&path)?;
        Some((
            Anchor::Text(i, d.collab_sticky(r.start)?, d.collab_sticky(r.end)?),
            d.text.get(r)?.chars().take(120).collect(),
        ))
    });
    let Some((anchor, quote)) = anchor else {
        return st
            .status
            .error(tr("Select the text to comment on first"));
    };
    draft(st, sid, anchor, quote);
}

fn draft<U>(st: &mut AppState<U>, session: u64, anchor: Anchor, quote: String) {
    let quote: String = quote.chars().take(120).collect();
    st.collab.draft = Some(Draft {
        session,
        anchor,
        quote,
        text: String::new(),
        focus: true,
    });
    super::open_panel(st);
}

pub(super) fn comment_pdf<U>(
    st: &mut AppState<U>,
    path: &Path,
    mut rects: Vec<(u32, [f32; 4])>,
    highlight: bool,
) {
    rects.truncate(wire::MAX_RECTS);
    let waker = st.waker.clone();
    let key = pdf_key(&mut st.collab, path, &waker);
    let (Some(key), Some(sid)) = (key, pdf_session(&st.collab, path)) else {
        return st.status.error(if pdf_session(&st.collab, path).is_none() {
            tr("Cannot comment on this PDF: share or join exactly one share, or put the PDF in the shared folder")
        } else if pdf_key_failed(&st.collab, path) {
            tr("Cannot comment on this PDF: it could not be read or is larger than 256 MB")
        } else {
            tr("Still reading the PDF: try again in a moment")
        });
    };
    if rects.is_empty() {
        return st.status.error(tr("Select the text to comment on first"));
    }
    let anchor = Anchor::Pdf(key, rects);
    if highlight {
        post(st, sid, anchor, String::new());
    } else {
        draft(st, sid, anchor, name(path));
    }
}

pub(super) fn post_draft<U>(st: &mut AppState<U>) {
    let Some(d) = st.collab.draft.take() else {
        return;
    };
    post(st, d.session, d.anchor, d.text);
}

fn post<U>(st: &mut AppState<U>, session: u64, anchor: Anchor, text: String) {
    let Some(text) = checked_text(&mut st.status, &text) else {
        return;
    };
    let note = my_note(st, &text);
    let Some(id) = wire::random().ok().map(u64::from_le_bytes) else {
        return;
    };
    let Some(s) = st.collab.sessions.iter_mut().find(|s| s.id == session) else {
        return;
    };
    send_comment(&mut st.status, s, CommentOp::New(id, anchor, note));
}

fn send_comment(status: &mut crate::state::Status, s: &mut Session, op: CommentOp) -> bool {
    if !s.host {
        return live(status, s) && s.guest_send(status, Frame::Comment(op));
    }
    match s.apply_comment(&op) {
        Ok(()) => {
            s.send_talk(Frame::Comment(op));
            true
        }
        Err(why) => {
            status.error(tr(why));
            false
        }
    }
}

pub(super) fn reply<U>(st: &mut AppState<U>, session: u64, id: u64, text: &str) {
    let Some(text) = checked_text(&mut st.status, text).filter(|t| !t.is_empty()) else {
        return;
    };
    let note = my_note(st, &text);
    let Some(s) = st.collab.sessions.iter_mut().find(|s| s.id == session) else {
        return;
    };
    if send_comment(&mut st.status, s, CommentOp::Reply(id, note)) {
        st.collab.reply_input.clear();
    }
}

pub(super) fn resolve<U>(st: &mut AppState<U>, session: u64, id: u64) {
    let me = st.collab.me;
    if let Some(s) = st.collab.sessions.iter_mut().find(|s| s.id == session) {
        if !s.may_resolve(id, me) {
            return st
                .status
                .error(tr("Only the comment's author or the host can resolve it"));
        }
        send_comment(&mut st.status, s, CommentOp::Resolve(id));
    }
    if st.collab.focus == Some(id) {
        st.collab.focus = None;
    }
}

pub fn pdf_key(
    c: &mut Collab,
    path: &Path,
    waker: &std::sync::Arc<dyn crate::platform::Waker>,
) -> Option<[u8; 32]> {
    match c.pdf_keys.get(path) {
        Some(PdfKey::Ready(k)) => return Some(*k),
        Some(_) => return None,
        None => {}
    }
    let (tx, rx) = crossbeam_channel::bounded(1);
    let (p, w) = (path.to_path_buf(), waker.clone());
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-pdf-key".into())
        .spawn(move || {
            let _ = tx.send(hash_file(&p));
            w.wake();
        });
    c.pdf_keys.insert(
        path.to_path_buf(),
        match spawned {
            Ok(_) => PdfKey::Hashing(rx),
            Err(_) => PdfKey::Failed,
        },
    );
    None
}

fn hash_file(p: &Path) -> Option<[u8; 32]> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?;
    if f.metadata().ok()?.len() > MAX_PDF_BYTES {
        return None;
    }
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0; 64 * 1024];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => ctx.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    ctx.finish().as_ref().try_into().ok()
}

pub(super) fn poll_keys(c: &mut Collab) {
    for k in c.pdf_keys.values_mut() {
        if let PdfKey::Hashing(rx) = k
            && let Ok(r) = rx.try_recv()
        {
            *k = r.map_or(PdfKey::Failed, PdfKey::Ready);
        }
    }
}

pub fn pdf_key_failed(c: &Collab, path: &Path) -> bool {
    matches!(c.pdf_keys.get(path), Some(PdfKey::Failed))
}

pub fn pdf_session(c: &Collab, path: &Path) -> Option<u64> {
    let live = || {
        c.sessions
            .iter()
            .filter(|s| matches!(s.conn, Conn::Connected | Conn::Waiting))
    };
    live()
        .find(|s| s.folder && path.starts_with(&s.path))
        .or_else(|| {
            let mut l = live();
            let one = l.next();
            l.next().is_none().then_some(one).flatten()
        })
        .map(|s| s.id)
}

pub fn pdf_comments<'a>(
    c: &'a Collab,
    key: &'a [u8; 32],
) -> impl Iterator<Item = (&'a Session, &'a Comment)> + 'a {
    c.sessions.iter().flat_map(move |s| {
        s.comments
            .iter()
            .filter(move |cm| cm.pdf() == Some(key))
            .map(move |cm| (s, cm))
    })
}

pub type PdfKeys = std::collections::HashMap<PathBuf, PdfKey>;
