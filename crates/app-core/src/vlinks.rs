use crate::command::Command;
use crate::modules::{Deco, DecoStyle, Module, ModuleCx, VLINKS};
use crate::platform::Waker;
use crate::state::CoreMut;
use aho_corasick::{AhoCorasick, Input, MatchKind};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use iron_sheets_core::config::{AppConfig, VlinkWords};
use iron_sheets_core::index::{Index, NoteMeta};
use iron_sheets_md::highlight::Tok;
use parking_lot::RwLock;
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};
use std::any::Any;
use std::borrow::Cow;
use std::cell::RefCell;
use std::hash::BuildHasher;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const DEBOUNCE: Duration = Duration::from_millis(250);
const MAX_LINES: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Opts {
    pub case_sensitive: bool,
    pub words: VlinkWords,
    pub self_links: bool,
    pub headings: bool,
    pub min_len: u32,
    pub exclude: Vec<String>,
    pub folders: Vec<String>,
    pub exclude_folders: Vec<String>,
}

impl Opts {
    pub fn of(c: &AppConfig) -> Opts {
        Opts {
            case_sensitive: c.vlinks_case_sensitive,
            words: c.vlinks_words,
            self_links: c.vlinks_self_links,
            headings: c.vlinks_headings,
            min_len: c.vlinks_min_len,
            exclude: c.vlinks_exclude.clone(),
            folders: c.vlinks_folders.clone(),
            exclude_folders: c.vlinks_exclude_folders.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub note: String,
    pub heading: Option<String>,
    pub path: PathBuf,
}

impl Target {
    pub fn link(&self, text: &str) -> String {
        let mut t = self.note.clone();
        if let Some(h) = &self.heading {
            t.push('#');
            t.push_str(h);
        }
        if text == t {
            format!("[[{t}]]")
        } else {
            format!("[[{t}|{text}]]")
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub range: Range<usize>,
    pub target: u32,
}

pub struct Dict {
    pub generation: u64,
    pub key: u64,
    ac: Option<AhoCorasick>,
    targets: Vec<Target>,
    case_sensitive: bool,
    words: VlinkWords,
    self_links: bool,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn fold(s: &str) -> Cow<'_, str> {
    if !s.chars().any(char::is_uppercase) {
        return Cow::Borrowed(s);
    }
    Cow::Owned(
        s.chars()
            .map(|c| {
                let mut l = c.to_lowercase();
                match (l.next(), l.next()) {
                    (Some(x), None) if x.len_utf8() == c.len_utf8() => x,
                    _ => c,
                }
            })
            .collect(),
    )
}

fn folder(f: &str) -> String {
    f.trim().replace('\\', "/").trim_matches('/').to_string()
}

fn in_scope(rel: &str, o: &Opts) -> bool {
    let rel = rel.replace('\\', "/");
    let under = |f: &String| {
        let f = folder(f);
        !f.is_empty() && rel.strip_prefix(&f).is_some_and(|r| r.starts_with('/'))
    };
    (o.folders.iter().all(|f| folder(f).is_empty()) || o.folders.iter().any(under))
        && !o.exclude_folders.iter().any(under)
}

pub fn collect<'a>(
    notes: impl Iterator<Item = &'a NoteMeta>,
    o: &Opts,
) -> (Vec<String>, Vec<Target>) {
    let all: Vec<&NoteMeta> = notes.filter(|m| m.kind.is_note()).collect();
    let mut stems: FxHashMap<String, u32> = FxHashMap::default();
    for m in &all {
        *stems.entry(fold(&m.stem).into_owned()).or_default() += 1;
    }
    let notes: Vec<(&NoteMeta, String)> = all
        .into_iter()
        .filter(|m| in_scope(&m.rel, o))
        .map(|m| {
            let name = if stems.get(&*fold(&m.stem)) == Some(&1) {
                m.stem.clone()
            } else {
                m.rel.replace('\\', "/")
            };
            (m, name)
        })
        .collect();
    let excluded: FxHashSet<String> = o
        .exclude
        .iter()
        .map(|w| fold(w.trim()).into_owned())
        .collect();
    let mut seen: FxHashSet<String> = FxHashSet::default();
    let (mut pats, mut targets) = (Vec::new(), Vec::new());
    let mut add = |text: &str, m: &NoteMeta, note: &str, heading: Option<&str>| {
        let text = text.trim();
        if text.chars().count() < o.min_len.max(1) as usize
            || text.contains(['|', '[', ']', '#'])
            || excluded.contains(&*fold(text))
        {
            return;
        }
        let key = if o.case_sensitive {
            text.to_string()
        } else {
            fold(text).into_owned()
        };
        if seen.insert(key.clone()) {
            pats.push(key);
            targets.push(Target {
                note: note.to_string(),
                heading: heading.map(String::from),
                path: m.path.clone(),
            });
        }
    };
    for (m, note) in &notes {
        add(&m.stem, m, note, None);
    }
    for (m, note) in &notes {
        for text in m.title.iter().chain(&m.aliases) {
            add(text, m, note, None);
        }
    }
    if o.headings {
        for (m, note) in &notes {
            for h in &m.headings {
                add(&h.text, m, note, Some(&h.text));
            }
        }
    }
    (pats, targets)
}

impl Dict {
    pub fn new(pats: Vec<String>, targets: Vec<Target>, o: &Opts, generation: u64) -> Dict {
        let key = FxBuildHasher.hash_one((
            &pats,
            &targets,
            o.case_sensitive,
            o.words.as_str(),
            o.self_links,
        ));
        let ac = if pats.is_empty() {
            None
        } else {
            AhoCorasick::builder()
                .match_kind(MatchKind::LeftmostLongest)
                .build(&pats)
                .ok()
        };
        Dict {
            generation,
            key,
            ac,
            targets,
            case_sensitive: o.case_sensitive,
            words: o.words,
            self_links: o.self_links,
        }
    }

    pub fn build<'a>(notes: impl Iterator<Item = &'a NoteMeta>, o: &Opts, generation: u64) -> Dict {
        let (pats, targets) = collect(notes, o);
        Dict::new(pats, targets, o, generation)
    }

    pub fn len(&self) -> usize {
        self.targets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    pub fn target(&self, i: u32) -> Option<&Target> {
        self.targets.get(i as usize)
    }

    fn bounds_ok(&self, text: &str, r: &Range<usize>) -> bool {
        let before = || !text[..r.start].chars().next_back().is_some_and(is_word);
        let after = || !text[r.end..].chars().next().is_some_and(is_word);
        match self.words {
            VlinkWords::Whole => before() && after(),
            VlinkWords::Start => before(),
            VlinkWords::Any => true,
        }
    }

    pub fn find(&self, text: &str, skip: &[Range<usize>], note: &Path, out: &mut Vec<Hit>) {
        let Some(ac) = &self.ac else { return };
        let hay = if self.case_sensitive {
            Cow::Borrowed(text)
        } else {
            fold(text)
        };
        let mut at = 0;
        'next: while at < hay.len() {
            let Some(mut m) = ac.find(Input::new(hay.as_ref()).span(at..hay.len())) else {
                break;
            };
            let start = m.start();
            let left = matches!(self.words, VlinkWords::Any)
                || !text[..start].chars().next_back().is_some_and(is_word);
            while left && !skip.iter().any(|s| s.start <= start && start < s.end) {
                let r = m.range();
                if self.bounds_ok(text, &r)
                    && !skip.iter().any(|s| s.start < r.end && r.start < s.end)
                {
                    if !self.self_links && self.targets[m.pattern().as_usize()].path == note {
                        break;
                    }
                    at = r.end;
                    out.push(Hit {
                        range: r,
                        target: m.pattern().as_u32(),
                    });
                    continue 'next;
                }
                match ac.find(Input::new(hay.as_ref()).span(start..r.end - 1)) {
                    Some(s) if s.start() == start => m = s,
                    _ => break,
                }
            }
            at = start + text[start..].chars().next().map_or(1, char::len_utf8);
        }
    }

    fn find_line(&self, line: &str, skip: &[Range<usize>], note: &Path, out: &mut Vec<Hit>) {
        let marks = marks(line);
        if marks.is_empty() {
            return self.find(line, skip, note, out);
        }
        let text = strip(line, &marks);
        let to = |p: usize| {
            p - marks
                .iter()
                .map(|m| m.end.min(p).saturating_sub(m.start))
                .sum::<usize>()
        };
        let skip: Vec<Range<usize>> = skip.iter().map(|s| to(s.start)..to(s.end)).collect();
        let back = |p: usize, start: bool| {
            let mut removed = 0;
            for m in &marks {
                let at = m.start - removed;
                if at > p || (at == p && !start) {
                    break;
                }
                removed += m.len();
            }
            p + removed
        };
        let from = out.len();
        self.find(&text, &skip, note, out);
        for h in &mut out[from..] {
            h.range = back(h.range.start, true)..back(h.range.end, false);
        }
    }
}

fn marks(line: &str) -> Vec<Range<usize>> {
    let emph = |b: Option<&u8>| matches!(b, Some(b'*' | b'_' | b'~' | b'='));
    let b = line.as_bytes();
    if !b.iter().any(|c| emph(Some(c))) {
        return Vec::new();
    }
    let mut spans = Vec::new();
    iron_sheets_md::highlight::highlight(line, &mut spans);
    let mut out: Vec<Range<usize>> = Vec::new();
    for s in spans {
        if s.tok != Tok::MarkupPunct || !emph(b.get(s.range.start)) {
            continue;
        }
        for i in s.range {
            match out.last_mut() {
                Some(l) if l.end == i && b.get(l.start) == b.get(i) => l.end = i + 1,
                _ => out.push(i..i + 1),
            }
        }
    }
    out
}

fn strip(line: &str, marks: &[Range<usize>]) -> String {
    let mut s = String::with_capacity(line.len());
    let mut at = 0;
    for m in marks {
        s.push_str(&line[at..m.start]);
        at = m.end;
    }
    s.push_str(&line[at..]);
    s
}

fn link_edit(
    line: &str,
    hit: Range<usize>,
    link: impl FnOnce(&str) -> String,
) -> (Range<usize>, String, usize) {
    let marks = marks(line);
    let inside = |m: &Range<usize>| hit.start <= m.start && m.end <= hit.end;
    let (mut heads, mut tails) = (Vec::new(), Vec::new());
    let mut open: Vec<&Range<usize>> = Vec::new();
    for m in &marks {
        match open.last() {
            Some(&o) if line[o.clone()] == line[m.clone()] => {
                open.pop();
                match (inside(o), inside(m)) {
                    (false, true) => heads.push((o, m)),
                    (true, false) => tails.push((o, m)),
                    _ => {}
                }
            }
            _ => open.push(m),
        }
    }
    let empty = |a: usize, b: usize| {
        line[a..b]
            .char_indices()
            .all(|(i, c)| c.is_whitespace() || marks.iter().any(|m| m.contains(&(a + i))))
    };
    let start = heads
        .iter()
        .map(|(o, _)| o.start)
        .min()
        .unwrap_or(hit.start);
    let end = tails.iter().map(|(_, c)| c.end).max().unwrap_or(hit.end);
    let (mut out, mut closers, mut at) = (String::new(), String::new(), start);
    for (o, c) in heads.iter().rev() {
        if empty(o.end, hit.start) {
            out.push_str(&line[at..o.start]);
            at = o.end;
        } else {
            closers.insert_str(0, &line[(*c).clone()]);
        }
    }
    out.push_str(&line[at..hit.start]);
    out.insert_str(out.trim_end().len(), &closers);
    let inner: Vec<Range<usize>> = marks
        .iter()
        .filter(|m| inside(m))
        .map(|m| m.start - hit.start..m.end - hit.start)
        .collect();
    out.push_str(&link(&strip(&line[hit.clone()], &inner)));
    let caret = out.len();
    let (mut tail, mut openers, mut at) = (String::new(), String::new(), hit.end);
    for (o, c) in &tails {
        if empty(hit.end, c.start) {
            tail.push_str(&line[at..c.start]);
            at = c.end;
        } else {
            openers.insert_str(0, &line[(*o).clone()]);
        }
    }
    tail.push_str(&line[at..end]);
    tail.insert_str(tail.len() - tail.trim_start().len(), &openers);
    out.push_str(&tail);
    (start..end, out, caret)
}

pub fn convert_edit(path: &Path, text: &str, hit: Range<usize>, t: &Target) -> Command {
    let (ls, line) = line_at(text, hit.start);
    let (r, insert, caret) = link_edit(line, hit.start - ls..hit.end - ls, |s| t.link(s));
    let start = ls + r.start;
    Command::ApplyEdit {
        path: path.to_path_buf(),
        range: start..ls + r.end,
        insert,
        select: Some(start + caret..start + caret),
    }
}

pub fn line_at(text: &str, at: usize) -> (usize, &str) {
    let at = crate::editor::floor_boundary(text, at.min(text.len()));
    let s = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let e = text[at..].find('\n').map_or(text.len(), |i| at + i);
    (s, &text[s..e])
}

struct Job {
    index: Arc<RwLock<Index>>,
    opts: Opts,
    generation: u64,
}

fn worker(rx: Receiver<Job>, tx: Sender<Arc<Dict>>, waker: Arc<dyn Waker>) {
    while let Ok(mut job) = rx.recv() {
        loop {
            match rx.recv_timeout(DEBOUNCE) {
                Ok(j) => job = j,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let (pats, targets) = collect(job.index.read().notes(), &job.opts);
        let dict = Dict::new(pats, targets, &job.opts, job.generation);
        if tx.send(Arc::new(dict)).is_err() {
            return;
        }
        waker.wake();
    }
}

type Lines = FxHashMap<u64, (u64, Arc<[Hit]>)>;

#[derive(Default)]
pub struct VLinks {
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Arc<Dict>>>,
    opts: Opts,
    opts_gen: u64,
    sent: u64,
    fed: Option<(usize, u64, u64)>,
    dict: Option<Arc<Dict>>,
    got: u64,
    swaps: u64,
    cleared: std::cell::Cell<u64>,
    lines: RefCell<Lines>,
    notice: Option<String>,
}

fn line_key(path: &Path, text: &str) -> u64 {
    FxBuildHasher.hash_one((path, text))
}

impl VLinks {
    pub fn configure(&mut self, opts: Opts) {
        if opts != self.opts {
            self.opts = opts;
            self.opts_gen += 1;
        }
    }

    pub fn feed(&mut self, index: &Arc<RwLock<Index>>) {
        let Some(tx) = &self.tx else { return };
        let Some(g) = index.try_read().map(|ix| ix.generation()) else {
            return;
        };
        let key = (Arc::as_ptr(index) as usize, g, self.opts_gen);
        if self.fed == Some(key) {
            return;
        }
        self.fed = Some(key);
        self.sent += 1;
        let _ = tx.send(Job {
            index: index.clone(),
            opts: self.opts.clone(),
            generation: self.sent,
        });
    }

    pub fn dict(&self) -> Option<&Arc<Dict>> {
        self.dict.as_ref()
    }

    pub fn hit_at(&self, path: &Path, line: &str, col: usize) -> Option<(Range<usize>, Target)> {
        let d = self.dict.as_ref()?;
        let cached = self
            .lines
            .borrow()
            .get(&line_key(path, line))
            .map(|(_, h)| h.clone());
        let hits = cached?;
        let h = hits
            .iter()
            .find(|h| h.range.start <= col && col < h.range.end)?;
        Some((h.range.clone(), d.target(h.target)?.clone()))
    }

    pub fn link_in(&self, path: &Path, text: &str, at: usize) -> Option<(Range<usize>, Target)> {
        let (ls, line) = line_at(text, at);
        self.hit_at(path, line, at.min(text.len()) - ls)
            .map(|(r, t)| (ls + r.start..ls + r.end, t))
    }
}

impl Module for VLinks {
    fn id(&self) -> &'static str {
        VLINKS
    }

    fn start(&mut self, cx: &mut ModuleCx) {
        if self.tx.is_some() {
            return;
        }
        let (jtx, jrx) = unbounded();
        let (dtx, drx) = unbounded();
        let waker = cx.waker.clone();
        match std::thread::Builder::new()
            .name("iron-sheets-vlinks".into())
            .spawn(move || worker(jrx, dtx, waker))
        {
            Ok(_) => {
                self.tx = Some(jtx);
                self.rx = Some(drx);
            }
            Err(e) => {
                self.notice = Some(crate::i18n::fill(
                    crate::i18n::tr("Virtual links: cannot start its thread: {error}"),
                    &[("error", &e.to_string())],
                ))
            }
        }
    }

    fn poll(&mut self) -> bool {
        let Some(d) = self.rx.as_ref().and_then(|rx| rx.try_iter().last()) else {
            return false;
        };
        self.got = d.generation;
        if self.dict.as_ref().is_some_and(|o| o.key == d.key) {
            return false;
        }
        self.dict = Some(d);
        self.lines.get_mut().clear();
        self.swaps += 1;
        true
    }

    fn in_flight(&self) -> usize {
        usize::from(self.tx.is_some() && self.got != self.sent)
    }

    fn decorate(
        &self,
        path: &Path,
        text: &str,
        skip: &[Range<usize>],
        out: &mut Vec<Deco>,
    ) -> bool {
        let Some(d) = &self.dict else { return false };
        let key = line_key(path, text);
        let sk = FxBuildHasher.hash_one(skip);
        let mut lines = self.lines.borrow_mut();
        let hits = match lines.get(&key) {
            Some((s, h)) if *s == sk => h.clone(),
            _ => {
                let mut v = Vec::new();
                d.find_line(text, skip, path, &mut v);
                let h: Arc<[Hit]> = v.into();
                if lines.len() >= MAX_LINES {
                    lines.clear();
                    self.cleared.set(self.cleared.get() + 1);
                }
                lines.insert(key, (sk, h.clone()));
                h
            }
        };
        out.extend(hits.iter().map(|h| Deco {
            range: h.range.clone(),
            style: DecoStyle::Underline,
        }));
        false
    }

    fn epoch(&self) -> u64 {
        self.swaps + self.cleared.get()
    }

    fn generation(&self) -> u64 {
        self.swaps + self.cleared.get() + 1
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

pub fn feed<U>(st: &mut crate::state::AppState<U>) {
    if let Some(m) = st.modules.get_mut::<VLinks>(VLINKS) {
        m.feed(&st.indexer.index());
    }
}

pub(crate) fn convert(state: &mut CoreMut<'_>) {
    let Some(tab) = state.tabs.active_tab() else {
        return;
    };
    let (path, at) = (tab.path.clone(), tab.cursor.as_ref().map_or(0, |r| r.start));
    let Some(doc) = state.docs.get(&path) else {
        return;
    };
    let hit = state.modules.get::<VLinks>(VLINKS).and_then(|m| {
        m.link_in(&path, &doc.text, at)
            .or_else(|| m.link_in(&path, &doc.text, at.checked_sub(1)?))
    });
    let Some((range, t)) = hit else {
        return state
            .status
            .info(crate::i18n::tr("No virtual link at the caret"));
    };
    let edit = convert_edit(&path, &doc.text, range, &t);
    state.commands.insert(0, edit);
}

#[cfg(test)]
mod tests;
