pub mod protocol;

use crate::command::Command;
use crate::i18n::{fill, tr};
use crate::platform::Waker;
use crate::state::AppState;
use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use protocol::{FromHelper, ToHelper};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const RECENT_MAX: usize = 10;

pub const MAX_EMBEDS: usize = 8;

pub const EMBED_ARG: &str = "--embed";

const EMBED_ID: u64 = 1 << 63;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbedKey {
    pub tab: u64,
    pub note: PathBuf,
    pub url: String,
    pub nth: usize,
}

struct Embed {
    key: EmbedKey,
    id: u64,
    seen: u64,
    text: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebOp {
    Open(String),
    Back,
    Forward,
    Reload,
    Focus,
    External,
    ExternalLink(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Ready,
    Missing(String),
    Stopped(String),
}

pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub patches: Vec<([u32; 4], Vec<u8>)>,
}

pub struct Page {
    pub phase: Phase,
    pub loading: bool,
    frame: Option<Frame>,
    pub cursor: String,
    pub link: Option<String>,
    pub menu: Option<(Vec<protocol::MenuItem>, [i32; 4])>,
    pub windowed: Option<String>,
    pub copied: Option<String>,
    size: Option<(u32, u32, f32)>,
    framed: bool,
    pub view: Option<Box<dyn std::any::Any + Send>>,
    pub started: Instant,
    stdin: Option<Sender<String>>,
    outbox: Vec<ToHelper>,
    error: Option<String>,
    closed: bool,
    slot: usize,
    alive: bool,
    rx: Receiver<Ev>,
}

enum Ev {
    Started(Sender<String>),
    Failed(String),
    Msg(FromHelper),
    Frame(Frame),
    BadFrame,
    Exited(Option<i32>),
}

pub struct Browser {
    pub helper: Option<PathBuf>,
    pub start_timeout: Duration,
    pub shown: Arc<rustc_hash::FxHashSet<(PathBuf, String)>>,
    data_dir: PathBuf,
    pages: Vec<(u64, Page)>,
    draining: Vec<(usize, Receiver<Ev>)>,
    runtime_gen: u64,
    embeds: Vec<Embed>,
    last_embed: u64,
    frame: u64,
}

impl Browser {
    pub fn new(data_dir: PathBuf) -> Browser {
        Browser {
            helper: None,
            start_timeout: Duration::from_secs(10),
            shown: Default::default(),
            data_dir,
            pages: Vec::new(),
            draining: Vec::new(),
            runtime_gen: 0,
            embeds: Vec::new(),
            last_embed: 0,
            frame: 0,
        }
    }

    pub fn page(&self, tab: u64) -> Option<&Page> {
        self.pages.iter().find(|(id, _)| *id == tab).map(|(_, p)| p)
    }

    pub fn page_mut(&mut self, tab: u64) -> Option<&mut Page> {
        self.pages
            .iter_mut()
            .find(|(id, _)| *id == tab)
            .map(|(_, p)| p)
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn send(&mut self, tab: u64, m: ToHelper) {
        if let Some(p) = self.page_mut(tab) {
            send(p, m);
        }
    }

    pub fn resize(&mut self, tab: u64, w: u32, h: u32, scale: f32) {
        if let Some(p) = self.page_mut(tab).filter(|p| p.size != Some((w, h, scale))) {
            p.size = Some((w, h, scale));
            send(p, ToHelper::Resize { w, h, scale });
        }
    }

    pub fn take_frame(&mut self, tab: u64) -> Option<Frame> {
        let p = self.page_mut(tab)?;
        let f = p.frame.take()?;
        send(p, ToHelper::FrameDone);
        Some(f)
    }

    pub fn embed(&mut self, key: EmbedKey) -> u64 {
        let seen = self.frame;
        if let Some(e) = self.embeds.iter_mut().find(|e| e.key == key) {
            e.seen = seen;
            return e.id;
        }
        self.last_embed += 1;
        let id = EMBED_ID | self.last_embed;
        self.embeds.push(Embed {
            key,
            id,
            seen,
            text: None,
        });
        id
    }

    pub fn embed_pages(&self) -> usize {
        let embedded = |(id, _): &&(u64, Page)| id & EMBED_ID != 0;
        self.pages.iter().filter(embedded).count()
    }

    pub fn end(&mut self, page: u64) {
        if let Some(i) = self.pages.iter().position(|(id, _)| *id == page) {
            let (_, p) = self.pages.swap_remove(i);
            self.drain(p);
        }
    }

    fn open(&mut self, tab: u64, url: &str, waker: &Arc<dyn Waker>) {
        if cfg!(windows) {
            return;
        }
        let msg = ToHelper::Open {
            url: url.to_string(),
        };
        match self.page_mut(tab) {
            Some(p) if matches!(p.phase, Phase::Starting | Phase::Ready) => send(p, msg),
            _ => {
                self.end(tab);
                let taken = |n: usize| {
                    self.pages.iter().any(|(_, p)| p.alive && p.slot == n)
                        || self.draining.iter().any(|(s, _)| *s == n)
                };
                let slot = (0..).find(|n| !taken(*n)).unwrap_or(0);
                let p = start(
                    self.helper.clone(),
                    &self.data_dir.join(slot.to_string()),
                    slot,
                    msg,
                    (tab & EMBED_ID != 0).then_some(EMBED_ARG),
                    waker.clone(),
                );
                self.pages.push((tab, p));
            }
        }
    }

    fn prune_draining(&mut self) {
        self.draining.retain(|(_, rx)| {
            loop {
                match rx.try_recv() {
                    Ok(Ev::Exited(_) | Ev::Failed(_)) | Err(TryRecvError::Disconnected) => {
                        break false;
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break true,
                }
            }
        });
    }

    fn drain(&mut self, p: Page) {
        if p.alive {
            self.draining.push((p.slot, p.rx));
        }
    }
}

pub const HELPER_ARG: &str = "--webview-helper";

const WINDOWED_ARG: &str = "--windowed";

pub fn run_embeds<U>(st: &mut AppState<U>) {
    let b = &mut st.web;
    if b.embeds.is_empty() {
        return;
    }
    let frame = b.frame;
    b.frame += 1;
    let mut gone = Vec::new();
    b.embeds.retain_mut(|e| {
        let mut wanted = || {
            let t = st.tabs.tabs.iter().find(|t| t.id == e.key.tab)?;
            let note = st.docs.get(&t.path).filter(|_| t.path == e.key.note);
            if let Some(d) = note.filter(|d| e.text != Some(d.version)) {
                e.text = Some(d.version);
                let url = &e.key.url;
                let address = url.split(['?', '&', '#']).next().unwrap_or(url);
                return Some(d.text.contains(address));
            }
            Some(true)
        };
        let keep = wanted() == Some(true)
            && (e.seen == frame || b.pages.iter().any(|(id, _)| *id == e.id));
        if !keep {
            gone.push(e.id);
        }
        keep
    });
    for id in gone {
        b.end(id);
    }
    let waiting: Vec<(u64, String)> = (b.embeds.iter())
        .filter(|e| b.page(e.id).is_none())
        .map(|e| (e.id, e.key.url.clone()))
        .collect();
    for (id, url) in waiting {
        if b.embed_pages() >= MAX_EMBEDS {
            let hidden = (0..b.embeds.len()).filter(|&i| b.embeds[i].seen != frame);
            let Some(i) = hidden.min_by_key(|&i| b.embeds[i].seen) else {
                break;
            };
            let old = b.embeds.remove(i);
            b.end(old.id);
        }
        b.open(id, &url, &st.waker);
        st.waker.wake();
    }
}

pub fn wants_origin(url: &str) -> bool {
    let host = iron_sheets_md::url_host(url).to_ascii_lowercase();
    ["youtube.com", "youtube-nocookie.com"].iter().any(|d| {
        host.strip_suffix(d)
            .is_some_and(|h| h.is_empty() || h.ends_with('.'))
    })
}

pub fn framed(url: &str) -> String {
    let src = url
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;");
    format!(
        "<!doctype html><style>html,body,iframe{{margin:0;border:0;width:100%;height:100%;display:block;overflow:hidden}}</style>\
         <script>addEventListener('message',e=>{{if(typeof e.data==='number')window.ipc.postMessage(String(e.data))}})</script>\
         <iframe allow=\"fullscreen; encrypted-media; picture-in-picture\" allowfullscreen src=\"{src}\"></iframe>"
    )
}

pub fn default_helper() -> (PathBuf, Option<&'static str>) {
    if let Some(p) = std::env::var_os("IRON_SHEETS_WEBVIEW").filter(|p| !p.is_empty()) {
        return (p.into(), None);
    }
    let exe = (std::env::current_exe().ok()).and_then(crate::restart::existing);
    let exe = if cfg!(target_os = "linux") {
        exe.unwrap_or_else(|| PathBuf::from("/proc/self/exe"))
    } else {
        exe.unwrap_or_else(|| PathBuf::from("iron-sheets"))
    };
    (exe, Some(HELPER_ARG))
}

fn start(
    helper: Option<PathBuf>,
    data_dir: &Path,
    slot: usize,
    first: ToHelper,
    arg: Option<&'static str>,
    waker: Arc<dyn Waker>,
) -> Page {
    let (tx, rx) = unbounded();
    let (windowed, embed) = (arg == Some(WINDOWED_ARG), arg == Some(EMBED_ARG));
    let page = |phase, alive| Page {
        phase,
        loading: false,
        started: Instant::now(),
        stdin: None,
        outbox: vec![first.clone()],
        error: None,
        closed: false,
        slot,
        alive,
        rx: rx.clone(),
        frame: None,
        cursor: String::new(),
        link: None,
        menu: None,
        windowed: windowed.then(|| tr("The page could not be painted in the tab").to_string()),
        copied: None,
        size: None,
        framed: false,
        view: None,
    };
    let data_dir = data_dir.to_path_buf();
    let run = move || {
        let send = |e: Ev| {
            let _ = tx.send(e);
            waker.wake();
        };
        let (path, mode) = helper.map_or_else(default_helper, |p| (p, None));
        let mut cmd = std::process::Command::new(&path);
        cmd.args(mode)
            .args(arg)
            .arg("--data-dir")
            .arg(&data_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && mode.is_some() => {
                return send(Ev::Failed(fill(
                    tr("The app binary cannot be started as the browser helper ({path})"),
                    &[("path", &path.display().to_string())],
                )));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return send(Ev::Failed(fill(
                    tr("No browser helper at {path}"),
                    &[("path", &path.display().to_string())],
                )));
            }
            Err(e) => {
                return send(Ev::Failed(fill(
                    tr("Cannot start the browser helper {path}: {error}"),
                    &[
                        ("path", &path.display().to_string()),
                        ("error", &e.to_string()),
                    ],
                )));
            }
        };
        if let Some(mut w) = child.stdin.take() {
            let (ltx, lrx) = unbounded::<String>();
            let writer = std::thread::Builder::new()
                .name("webview-writer".into())
                .spawn(move || {
                    for l in lrx {
                        if w.write_all(l.as_bytes()).is_err() {
                            break;
                        }
                    }
                });
            if writer.is_ok() {
                send(Ev::Started(ltx));
            }
        }
        let mut shm = None;
        if let Some(out) = child.stdout.take() {
            let (mut r, mut buf) = (BufReader::new(out), Vec::new());
            while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
                match protocol::decode(&String::from_utf8_lossy(&buf)) {
                    Some(FromHelper::Frame {
                        shm: path,
                        w,
                        h,
                        rects,
                    }) => match shm_path(&path).and_then(|p| read_frame(p, w, h, &rects)) {
                        Some(f) => {
                            shm = Some(PathBuf::from(path));
                            send(Ev::Frame(f));
                        }
                        None => send(Ev::BadFrame),
                    },
                    Some(
                        FromHelper::Title { .. }
                        | FromHelper::Url { .. }
                        | FromHelper::Loading { .. },
                    ) if embed => {}
                    Some(m) => send(Ev::Msg(m)),
                    None => {}
                }
                buf.clear();
            }
        }
        let code = child.wait().ok().and_then(|s| s.code());
        if let Some(p) = shm {
            let _ = std::fs::remove_file(p);
        }
        send(Ev::Exited(code));
    };
    match std::thread::Builder::new()
        .name("webview-helper".into())
        .spawn(run)
    {
        Ok(_) => page(Phase::Starting, true),
        Err(e) => page(
            Phase::Missing(fill(
                tr("Cannot start the browser helper: {error}"),
                &[("error", &e.to_string())],
            )),
            false,
        ),
    }
}

fn shm_path(path: &str) -> Option<&Path> {
    let p = Path::new(path);
    let name = p.file_name()?.to_str()?;
    (name.starts_with("iron-sheets-web-")
        && name.ends_with(".shm")
        && p.parent() == Some(protocol::shm_dir().as_path()))
    .then_some(p)
}

#[cfg(unix)]
fn read_frame(path: &Path, w: u32, h: u32, rects: &[[u32; 4]]) -> Option<Frame> {
    use std::os::unix::fs::FileExt;
    const MAX: u32 = 16384;
    let area: u64 = rects
        .iter()
        .map(|r| u64::from(r[2]) * u64::from(r[3]))
        .sum();
    if w == 0
        || h == 0
        || w > MAX
        || h > MAX
        || rects.len() > 1024
        || area > u64::from(w) * u64::from(h)
    {
        return None;
    }
    let f = std::fs::File::open(path).ok()?;
    let stride = w as usize * 4;
    let mut patches = Vec::with_capacity(rects.len());
    for &[x, y, rw, rh] in rects {
        if rw == 0 || rh == 0 || x.checked_add(rw)? > w || y.checked_add(rh)? > h {
            return None;
        }
        let mut rows = vec![0u8; stride * rh as usize];
        f.read_exact_at(&mut rows, u64::from(y) * stride as u64)
            .ok()?;
        let mut rgba = Vec::with_capacity(rw as usize * rh as usize * 4);
        for row in rows.chunks_exact(stride) {
            for px in row[x as usize * 4..(x + rw) as usize * 4]
                .as_chunks::<4>()
                .0
            {
                rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
        }
        patches.push(([x, y, rw, rh], rgba));
    }
    Some(Frame { w, h, patches })
}

#[cfg(not(unix))]
fn read_frame(_: &Path, _: u32, _: u32, _: &[[u32; 4]]) -> Option<Frame> {
    None
}

fn send(p: &mut Page, m: ToHelper) {
    match &p.stdin {
        Some(w) => {
            if w.send(protocol::encode(&m)).is_err() {
                p.stdin = None;
            }
        }
        None if p.phase == Phase::Starting => p.outbox.push(m),
        None => {}
    }
}

fn ended(p: &mut Page, code: Option<i32>) -> Phase {
    let code_s = code.map_or_else(
        || tr("killed").to_string(),
        |c| fill(tr("exit code {code}"), &[("code", &c.to_string())]),
    );
    let why = p.error.take();
    if let Phase::Missing(_) = p.phase {
        return p.phase.clone();
    }
    if p.phase == Phase::Starting {
        return Phase::Missing(why.unwrap_or_else(|| match code {
            Some(127) => tr("The browser helper could not load a library: on Linux it needs WebKitGTK 4.1 (libwebkit2gtk-4.1)").into(),
            _ => fill(
                tr("The browser helper ended before its window opened ({code})"),
                &[("code", &code_s)],
            ),
        }));
    }
    if p.closed || code == Some(0) {
        Phase::Stopped(tr("Browser window closed").into())
    } else {
        Phase::Stopped(match why {
            Some(w) => fill(
                tr("Browser window crashed ({code}): {reason}"),
                &[("code", &code_s), ("reason", &w)],
            ),
            None => fill(tr("Browser window crashed ({code})"), &[("code", &code_s)]),
        })
    }
}

pub fn poll<U>(st: &mut AppState<U>) {
    let b = &mut st.web;
    let tabs = &mut st.tabs;
    let gone = b.runtime_gen != st.runtime_gen || !st.config.module_webview;
    b.runtime_gen = st.runtime_gen;
    if gone {
        b.embeds.clear();
    }
    for (_, p) in b
        .pages
        .extract_if(.., |(id, _)| {
            gone || (*id & EMBED_ID == 0
                && !tabs.tabs.iter().any(|t| t.id == *id && t.web.is_some()))
        })
        .collect::<Vec<_>>()
    {
        b.drain(p);
    }
    b.prune_draining();
    let timeout = b.start_timeout;
    for (id, p) in &mut b.pages {
        let embed = *id & EMBED_ID != 0;
        if p.phase == Phase::Starting && p.started.elapsed() >= timeout {
            p.phase = Phase::Missing(fill(
                tr("The browser helper did not open its window in {seconds} s"),
                &[("seconds", &timeout.as_secs_f32().to_string())],
            ));
            p.stdin = None;
        }
        while let Ok(ev) = p.rx.try_recv() {
            let web = tabs
                .tabs
                .iter_mut()
                .find(|t| t.id == *id)
                .and_then(|t| t.web.as_mut());
            match ev {
                Ev::Started(w) => {
                    p.stdin = Some(w);
                    for m in std::mem::take(&mut p.outbox) {
                        send(p, m);
                    }
                }
                Ev::Failed(why) => {
                    p.alive = false;
                    p.phase = Phase::Missing(why);
                }
                Ev::Msg(FromHelper::Ready) => p.phase = Phase::Ready,
                Ev::Msg(FromHelper::Url { url }) => {
                    p.error = None;
                    if let Some(w) = web.filter(|_| protocol::is_web_url(&url)) {
                        w.url = url;
                    }
                }
                Ev::Msg(FromHelper::Title { title }) => {
                    if let Some(w) = web {
                        w.title = title;
                    }
                }
                Ev::Msg(FromHelper::Loading { loading }) => {
                    if loading {
                        p.error = None;
                    }
                    p.loading = loading;
                }
                Ev::Msg(FromHelper::Error { message }) => {
                    if p.phase == Phase::Ready {
                        st.status
                            .error(fill(tr("Browser: {message}"), &[("message", &message)]));
                    }
                    p.error = Some(message);
                }
                Ev::Msg(FromHelper::Closed) => p.closed = true,
                Ev::Frame(f) => {
                    p.framed = true;
                    p.frame = Some(f);
                }
                Ev::BadFrame => send(p, ToHelper::Repaint),
                Ev::Msg(FromHelper::Frame { .. }) => {}
                Ev::Msg(FromHelper::Cursor { cursor, link }) => {
                    (p.cursor, p.link) = (cursor, link.filter(|l| protocol::is_offered_link(l)));
                }
                Ev::Msg(FromHelper::Menu { items, rect }) => p.menu = Some((items, rect)),
                Ev::Msg(FromHelper::MenuClosed) => p.menu = None,
                Ev::Msg(FromHelper::Copied { text }) => p.copied = Some(text),
                Ev::Msg(FromHelper::Windowed { reason }) if embed => {
                    p.phase = Phase::Missing(reason);
                    p.stdin = None;
                }
                Ev::Msg(FromHelper::Windowed { reason }) => p.windowed = Some(reason),
                Ev::Msg(FromHelper::Popup { url }) => {
                    if protocol::is_web_url(&url) {
                        st.commands.push(Command::OpenWeb { url, new_tab: true });
                    }
                }
                Ev::Exited(None)
                    if !embed
                        && !p.framed
                        && matches!(p.phase, Phase::Starting | Phase::Ready)
                        && p.windowed.is_none()
                        && b.helper.is_none() =>
                {
                    let url = web.map(|w| w.url.clone()).unwrap_or_default();
                    let dir = b.data_dir.join(p.slot.to_string());
                    *p = start(
                        None,
                        &dir,
                        p.slot,
                        ToHelper::Open { url },
                        Some(WINDOWED_ARG),
                        st.waker.clone(),
                    );
                }
                Ev::Exited(code) => {
                    p.alive = false;
                    p.stdin = None;
                    p.loading = false;
                    p.phase = ended(p, code);
                }
            }
        }
    }
}

pub(crate) fn execute<U>(st: &mut AppState<U>, cmd: Command) -> Option<Command> {
    if !st.config.module_webview {
        return match cmd {
            Command::OpenWeb { url, .. } | Command::ShowRemote { url, .. } => {
                protocol::is_web_url(&url).then_some(Command::OpenUrl(url))
            }
            Command::Web { .. } => None,
            c => Some(c),
        };
    }
    match cmd {
        Command::OpenUrl(u) if st.config.web_links_in_tab && protocol::is_web_url(&u) => {
            open_tab(st, &u, false);
        }
        Command::OpenWeb { url, new_tab } => open_tab(st, &url, new_tab),
        Command::ShowRemote { url, from } => {
            Arc::make_mut(&mut st.web.shown).insert((from, url));
        }
        Command::Web {
            tab,
            op: WebOp::Open(url),
        } => {
            if let Some(url) = checked(st, &url) {
                navigate(st, tab, url);
            }
        }
        Command::Web {
            tab,
            op: WebOp::External,
        } => {
            return st
                .tabs
                .tabs
                .iter()
                .find(|t| t.id == tab)
                .and_then(|t| t.web.as_ref())
                .filter(|w| !w.url.is_empty())
                .map(|w| Command::OpenUrl(w.url.clone()));
        }
        Command::Web {
            op: WebOp::ExternalLink(url),
            ..
        } => return protocol::is_web_url(&url).then_some(Command::OpenUrl(url)),
        Command::Web { tab, op } => {
            let m = match op {
                WebOp::Back => ToHelper::Back,
                WebOp::Forward => ToHelper::Forward,
                WebOp::Reload => ToHelper::Reload,
                WebOp::Focus => ToHelper::Focus,
                WebOp::Open(_) | WebOp::External | WebOp::ExternalLink(_) => return None,
            };
            if let Some(p) = st.web.page_mut(tab) {
                send(p, m);
            }
        }
        c => return Some(c),
    }
    None
}

fn checked<U>(st: &mut AppState<U>, url: &str) -> Option<String> {
    let template = st.config.web_search.template(&st.config.web_search_url);
    address(url, template).map_err(|e| st.status.error(e)).ok()
}

pub fn address(input: &str, search: &str) -> Result<String, String> {
    let s = input.trim();
    if let Ok(u) = normalize(s) {
        return Ok(u);
    }
    if s.is_empty() || has_scheme(s) {
        return normalize(s);
    }
    let Some((head, tail)) = search
        .split_once("%s")
        .filter(|_| protocol::is_web_url(search) && !search.contains(char::is_whitespace))
    else {
        return Err(
            tr("Set a search address with %s for the search words in Settings, General").into(),
        );
    };
    Ok(format!("{head}{}{tail}", encode_query(s)))
}

fn has_scheme(s: &str) -> bool {
    const KNOWN: [&str; 8] = [
        "javascript",
        "data",
        "file",
        "mailto",
        "ftp",
        "about",
        "blob",
        "view-source",
    ];
    !s.contains(char::is_whitespace)
        && s.split_once(':').is_some_and(|(scheme, rest)| {
            scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                && (rest.starts_with("//") || KNOWN.iter().any(|k| scheme.eq_ignore_ascii_case(k)))
        })
}

fn encode_query(q: &str) -> String {
    let mut out = String::with_capacity(q.len() * 3);
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn open_tab<U>(st: &mut AppState<U>, url: &str, new_tab: bool) {
    let url = if url.trim().is_empty() {
        None
    } else {
        match checked(st, url) {
            Some(u) => Some(u),
            None => return,
        }
    };
    if st.config.autosave {
        if let Some(a) = st.active_path() {
            crate::command::autosave_async(st, &a);
        }
    }
    let i = st.tabs.open_web("", new_tab);
    let id = st.tabs.tabs[i].id;
    if let Some(u) = url {
        navigate(st, id, u);
    }
}

fn navigate<U>(st: &mut AppState<U>, tab: u64, url: String) {
    let Some(w) = st
        .tabs
        .tabs
        .iter_mut()
        .find(|t| t.id == tab)
        .and_then(|t| t.web.as_mut())
    else {
        return;
    };
    let new = w.url != url;
    w.url = url.clone();
    st.web.open(tab, &url, &st.waker);
    if !new {
        return;
    }
    w.title.clear();
    let short = url.split(['?', '#']).next().unwrap_or(&url).to_string();
    let r = &mut st.config.web_recent;
    r.retain(|u| *u != short);
    r.insert(0, short);
    r.truncate(RECENT_MAX);
    st.config_dirty_at = Some(Instant::now());
}

pub fn normalize(input: &str) -> Result<String, String> {
    let s = input.trim();
    if protocol::is_web_url(s) {
        return Ok(s.to_string());
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or("");
    let (v6, (name, port)) = match host.strip_prefix('[') {
        Some(r) => (true, r.split_once(']').unwrap_or(("", ""))),
        None => (
            false,
            host.find(':').map_or((host, ""), |i| host.split_at(i)),
        ),
    };
    let port_ok = port.is_empty()
        || port
            .strip_prefix(':')
            .is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    let (name_ok, local) = if v6 {
        name.parse::<std::net::Ipv6Addr>()
            .map_or((false, false), |ip| (true, ip.is_loopback()))
    } else {
        let local = name == "localhost"
            || name
                .parse::<std::net::Ipv4Addr>()
                .is_ok_and(|ip| ip.is_loopback());
        (
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '.' || c == '-')
                && (name.contains('.') || local),
            local,
        )
    };
    let bare = !s.contains(char::is_whitespace) && name_ok && port_ok;
    if bare {
        Ok(format!("{}://{s}", if local { "http" } else { "https" }))
    } else {
        Err(fill(
            tr("Not a web address: {address} (only http and https pages open in a browser tab)"),
            &[("address", s)],
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_normalized_and_other_schemes_refused() {
        assert_eq!(normalize(" https://a.b/c ").as_deref(), Ok("https://a.b/c"));
        assert_eq!(
            normalize("example.org/x?y=1").as_deref(),
            Ok("https://example.org/x?y=1")
        );
        assert_eq!(
            normalize("localhost:8080").as_deref(),
            Ok("http://localhost:8080")
        );
        assert_eq!(
            normalize("127.0.0.1:3000/x").as_deref(),
            Ok("http://127.0.0.1:3000/x")
        );
        assert_eq!(
            normalize("127.example.org").as_deref(),
            Ok("https://127.example.org"),
            "a name, not a loopback address"
        );
        assert_eq!(normalize("[::1]:8080").as_deref(), Ok("http://[::1]:8080"));
        assert_eq!(
            normalize("[2001:db8::1]").as_deref(),
            Ok("https://[2001:db8::1]")
        );
        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
            "mailto:a@b.c",
            "two words.org",
            "notes",
            "a.b:x",
            "foo.bar:",
            "[::1",
            "[zz]:1",
            "[::1]x",
        ] {
            assert!(normalize(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn words_go_to_the_search_engine_and_addresses_stay() {
        let brave = "https://search.brave.com/search?q=%s";
        let a = |s: &str| address(s, brave);
        assert_eq!(a("example.org").as_deref(), Ok("https://example.org"));
        assert_eq!(a("localhost:3000").as_deref(), Ok("http://localhost:3000"));
        assert_eq!(a("10.0.0.1/x").as_deref(), Ok("https://10.0.0.1/x"));
        assert_eq!(
            a("notes").as_deref(),
            Ok("https://search.brave.com/search?q=notes")
        );
        assert_eq!(
            a("  rust egui & wry 100% ").as_deref(),
            Ok("https://search.brave.com/search?q=rust+egui+%26+wry+100%25")
        );
        assert_eq!(
            a("two words.org").as_deref(),
            Ok("https://search.brave.com/search?q=two+words.org")
        );
        assert_eq!(
            a("c++: größe?").as_deref(),
            Ok("https://search.brave.com/search?q=c%2B%2B%3A+gr%C3%B6%C3%9Fe%3F")
        );
        assert_eq!(
            a("a/b#c").as_deref(),
            Ok("https://search.brave.com/search?q=a%2Fb%23c")
        );
        for refused in [
            "",
            "   ",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,x",
            "mailto:a@b.c",
            "ftp://x.org",
            "gopher://x.org",
            "About:blank",
            "view-source:https://x.org",
            "blob:https://x.org/1",
        ] {
            assert!(a(refused).is_err(), "{refused}");
        }
        assert_eq!(
            a("std::mem::take").as_deref(),
            Ok("https://search.brave.com/search?q=std%3A%3Amem%3A%3Atake")
        );
        assert_eq!(
            a("foo:bar").as_deref(),
            Ok("https://search.brave.com/search?q=foo%3Abar")
        );
        assert_eq!(
            address("x y", "https://s.example/find?q=%s&lang=de").as_deref(),
            Ok("https://s.example/find?q=x+y&lang=de")
        );
        for bad in ["", "https://s.example/?q=", "file:///%s", "s.example/?q=%s"] {
            assert!(address("x", bad).is_err(), "template {bad}");
        }
        assert_eq!(
            address("example.org", "").as_deref(),
            Ok("https://example.org")
        );
    }

    #[test]
    fn the_address_bar_uses_the_configured_engine() {
        let (_d, mut st) = crate::test_support::state_with(&[]);
        st.config.web_search = iron_sheets_core::config::SearchEngine::DuckDuckGo;
        assert_eq!(
            checked(&mut st, "hello world").as_deref(),
            Some("https://duckduckgo.com/?q=hello+world")
        );
        st.config.web_search = iron_sheets_core::config::SearchEngine::Custom;
        st.config.web_search_url = "no placeholder".into();
        assert_eq!(checked(&mut st, "hello"), None);
        assert!(st.status.current().is_some_and(|m| m.error));
        assert_eq!(
            checked(&mut st, "example.org").as_deref(),
            Some("https://example.org")
        );
    }

    #[test]
    fn only_web_links_go_to_the_system_browser() {
        let (_d, mut st) = crate::test_support::state_with(&[]);
        let ext = |st: &mut AppState, u: &str| {
            execute(
                st,
                Command::Web {
                    tab: 1,
                    op: WebOp::ExternalLink(u.into()),
                },
            )
        };
        assert!(
            matches!(ext(&mut st, "https://a.b/c"), Some(Command::OpenUrl(u)) if u == "https://a.b/c")
        );
        for bad in ["javascript:alert(1)", "file:///etc/passwd", "mailto:a@b.c"] {
            assert!(ext(&mut st, bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_youtube_gets_an_origin() {
        assert!(wants_origin("https://www.youtube.com/embed/x"));
        assert!(wants_origin("https://youtube-nocookie.com/embed/x"));
        assert!(!wants_origin("https://notyoutube.com/embed/x"));
        assert!(!wants_origin("https://example.org/?youtube.com"));
    }

    #[test]
    fn an_address_cannot_leave_its_attribute() {
        let page = framed("https://youtube.com/embed/x?a=1&b=\"><script>1</script>");
        assert!(page.contains("a=1&amp;b=&quot;>&lt;script>1&lt;/script>\"></iframe>"));
    }

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) {}
    }

    #[cfg(unix)]
    fn wait_for(p: &mut Page, until: impl Fn(&Page) -> bool) {
        let t = Instant::now();
        while !until(p) && t.elapsed() < std::time::Duration::from_secs(10) {
            if let Ok(Ev::Exited(c)) = p.rx.recv_timeout(std::time::Duration::from_secs(10)) {
                p.phase = ended(p, c);
            }
        }
    }

    #[test]
    #[cfg(not(windows))]
    fn a_data_folder_stays_taken_until_its_helper_exits() {
        let mut b = Browser::new(PathBuf::from("data"));
        b.helper = Some(PathBuf::from("/nonexistent/iron-sheets-webview"));
        let w: Arc<dyn Waker> = Arc::new(NoWake);
        b.open(1, "https://a", &w);
        let (_, p) = b.pages.remove(0);
        b.drain(p);
        b.open(2, "https://b", &w);
        assert_eq!(b.page(2).map(|p| p.slot), Some(1));
        let t = Instant::now();
        while !b.draining.is_empty() && t.elapsed() < Duration::from_secs(10) {
            b.prune_draining();
            std::thread::sleep(Duration::from_millis(5));
        }
        b.open(3, "https://c", &w);
        assert_eq!(b.page(3).map(|p| p.slot), Some(0));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_default_helper_is_the_running_binary() {
        if std::env::var_os("IRON_SHEETS_WEBVIEW").is_some() {
            return;
        }
        let (exe, arg) = default_helper();
        assert_eq!(arg, Some(HELPER_ARG));
        let out = std::process::Command::new(exe)
            .arg("--list")
            .output()
            .expect("spawn");
        assert!(
            String::from_utf8_lossy(&out.stdout)
                .contains("the_default_helper_is_the_running_binary")
        );
    }

    #[test]
    #[cfg(unix)]
    fn frames_are_read_as_rgba_and_checked() {
        let path =
            protocol::shm_dir().join(format!("iron-sheets-web-test-{}.shm", std::process::id()));
        let px: Vec<u8> = (0..2u8)
            .flat_map(|y| (0..3u8).flat_map(move |x| [x, y, 9, 255]))
            .collect();
        std::fs::write(&path, &px).expect("write");
        let p = shm_path(path.to_str().expect("utf-8")).expect("a frame file");
        let f = read_frame(p, 3, 2, &[[1, 0, 2, 2]]).expect("frame");
        assert_eq!((f.w, f.h), (3, 2));
        assert_eq!(
            f.patches,
            vec![(
                [1, 0, 2, 2],
                vec![9, 0, 1, 255, 9, 0, 2, 255, 9, 1, 1, 255, 9, 1, 2, 255]
            )]
        );
        assert!(read_frame(p, 3, 2, &[[2, 0, 2, 1]]).is_none());
        assert!(read_frame(p, 3, 3, &[[0, 2, 1, 1]]).is_none());
        assert!(
            read_frame(p, 3, 2, &[[0, 0, 3, 2], [0, 0, 1, 1]]).is_none(),
            "more pixels than the page"
        );
        assert!(
            shm_path("/home/me/.ssh/id_ed25519").is_none()
                && shm_path("/x/iron-sheets-web-1.txt").is_none()
        );
        assert!(
            shm_path("/home/me/iron-sheets-web-1.shm").is_none(),
            "only in the frame folder"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_missing_helper_is_reported_with_its_path() {
        let mut p = start(
            Some(PathBuf::from("/nonexistent/iron-sheets-webview")),
            Path::new(""),
            0,
            ToHelper::Reload,
            None,
            Arc::new(NoWake),
        );
        assert_eq!(p.phase, Phase::Starting);
        match p.rx.recv_timeout(std::time::Duration::from_secs(10)) {
            Ok(Ev::Failed(why)) => {
                assert!(why.contains("/nonexistent/iron-sheets-webview"), "{why}");
            }
            _ => panic!("expected Failed"),
        }
        send(&mut p, ToHelper::Back);
        assert_eq!(p.outbox, vec![ToHelper::Reload, ToHelper::Back]);
    }

    #[test]
    #[cfg(unix)]
    fn an_exit_before_the_window_is_missing_after_it_stopped() {
        let mut p = start(
            Some(PathBuf::from("false")),
            Path::new(""),
            0,
            ToHelper::Reload,
            None,
            Arc::new(NoWake),
        );
        wait_for(&mut p, |p| p.phase != Phase::Starting);
        assert!(
            matches!(&p.phase, Phase::Missing(w) if w.contains("exit code 1")),
            "{:?}",
            p.phase
        );
        let mut p = start(
            Some(PathBuf::from("false")),
            Path::new(""),
            0,
            ToHelper::Reload,
            None,
            Arc::new(NoWake),
        );
        p.phase = Phase::Ready;
        p.error = Some("boom".into());
        assert_eq!(
            ended(&mut p, Some(3)),
            Phase::Stopped("Browser window crashed (exit code 3): boom".into())
        );
        p.phase = Phase::Ready;
        p.closed = true;
        assert_eq!(
            ended(&mut p, Some(1)),
            Phase::Stopped("Browser window closed".into())
        );
    }
}
