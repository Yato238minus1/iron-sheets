use crate::docs::DocStore;
use crate::editor::transaction::{Assoc, map_pos};
use crate::platform::Waker;
use crate::state::AppState;
use crate::tabs::Tabs;
use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use regex::{Regex, RegexBuilder};
use std::borrow::Cow;
use std::hash::BuildHasher;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const MAX_MATCHES: usize = 200_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub b: Range<usize>,
    pub c: Range<usize>,
}

pub fn scan(text: &str, query: &str, case: bool) -> Vec<Match> {
    let mut out = Vec::new();
    if query.is_empty() {
        return out;
    }
    let (hay, needle);
    let (h, n): (&str, &str) = if case {
        (text, query)
    } else {
        hay = text.to_ascii_lowercase();
        needle = query.to_ascii_lowercase();
        (&hay, &needle)
    };
    let (mut last_b, mut last_c) = (0usize, 0usize);
    for (b, _) in h.match_indices(n) {
        if out.len() >= MAX_MATCHES {
            break;
        }
        last_c += text[last_b..b].chars().count();
        last_b = b;
        let len_c = text[b..b + n.len()].chars().count();
        out.push(Match {
            b: b..b + n.len(),
            c: last_c..last_c + len_c,
        });
    }
    out
}

pub fn scan_regex(text: &str, re: &Regex) -> Vec<Match> {
    let mut out = Vec::new();
    let (mut last_b, mut last_c) = (0usize, 0usize);
    for m in re
        .find_iter(text)
        .filter(|m| !m.is_empty())
        .take(MAX_MATCHES)
    {
        last_c += text[last_b..m.start()].chars().count();
        last_b = m.start();
        let len_c = m.as_str().chars().count();
        out.push(Match {
            b: m.range(),
            c: last_c..last_c + len_c,
        });
    }
    out
}

fn short_error(full: &str) -> String {
    let l = full.lines().last().unwrap_or(full);
    l.strip_prefix("error: ").unwrap_or(l).to_string()
}

type Compiled = Result<Regex, (String, String)>;

fn compile(query: &str, case: bool) -> Compiled {
    RegexBuilder::new(query)
        .case_insensitive(!case)
        .multi_line(true)
        .size_limit(1 << 20)
        .dfa_size_limit(1 << 20)
        .build()
        .map_err(|e| (short_error(&e.to_string()), e.to_string()))
}

static BUSY: AtomicUsize = AtomicUsize::new(0);

pub fn busy() -> bool {
    BUSY.load(Ordering::Acquire) > 0
}

struct Busy;

impl Busy {
    fn new() -> Busy {
        BUSY.fetch_add(1, Ordering::AcqRel);
        Busy
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    tab: u64,
    version: u64,
    case: bool,
    regex: bool,
    query: String,
    scope: Option<Range<usize>>,
}

struct Job {
    key: Key,
    text: String,
    re: Option<Compiled>,
    _busy: Busy,
}

struct Done {
    key: Key,
    matches: Vec<Match>,
    re: Option<Compiled>,
    #[cfg(test)]
    compiled: bool,
}

fn in_scope(mut matches: Vec<Match>, scope: &Option<Range<usize>>) -> Vec<Match> {
    if let Some(r) = scope {
        matches.retain(|m| m.b.start >= r.start && m.b.end <= r.end);
    }
    matches
}

fn work(job: &Job) -> Done {
    let key = job.key.clone();
    if !key.regex {
        let matches = in_scope(scan(&job.text, &key.query, key.case), &key.scope);
        return Done {
            key,
            matches,
            re: None,
            #[cfg(test)]
            compiled: false,
        };
    }
    #[cfg(test)]
    let compiled = job.re.is_none();
    let re = job
        .re
        .clone()
        .unwrap_or_else(|| compile(&key.query, key.case));
    let matches = in_scope(
        re.as_ref()
            .map(|r| scan_regex(&job.text, r))
            .unwrap_or_default(),
        &key.scope,
    );
    Done {
        key,
        matches,
        re: Some(re),
        #[cfg(test)]
        compiled,
    }
}

fn worker(rx: Receiver<Job>, tx: Sender<Done>, waker: Arc<dyn Waker>) {
    while let Ok(job) = rx.recv() {
        let sent = tx.send(work(&job)).is_ok();
        drop(job);
        if !sent {
            return;
        }
        waker.wake();
    }
}

struct Worker {
    tx: Sender<Job>,
    rx: Receiver<Done>,
}

fn start(waker: Arc<dyn Waker>) -> Option<Worker> {
    let (tx, jrx) = unbounded();
    let (dtx, rx) = unbounded();
    std::thread::Builder::new()
        .name("iron-sheets-find".into())
        .spawn(move || worker(jrx, dtx, waker))
        .ok()?;
    Some(Worker { tx, rx })
}

#[derive(Clone)]
pub struct Highlighter {
    query: String,
    case: bool,
    re: Option<Regex>,
}

impl Highlighter {
    pub fn key(&self) -> u64 {
        rustc_hash::FxBuildHasher.hash_one((&self.query, self.case, self.re.is_some()))
    }

    pub fn chars(&self, text: &str) -> Vec<Range<usize>> {
        let found = match &self.re {
            Some(re) => scan_regex(text, re),
            None => scan(text, &self.query, self.case),
        };
        found.into_iter().map(|m| m.c).collect()
    }
}

#[derive(Default)]
pub struct FindModel {
    pub open: bool,
    pub show_replace: bool,
    tab: u64,
    pub query: String,
    pub replace: String,
    pub case: bool,
    pub regex: bool,
    scope: Option<(Range<usize>, u64)>,
    taken: Option<String>,
    parked: Option<(Range<usize>, u64)>,
    compiled: Option<(String, bool, Compiled)>,
    #[cfg(test)]
    compiles: usize,
    matches: Vec<Match>,
    cur: usize,
    placed: bool,
    select_from: Option<(usize, u64)>,
    shown: Option<Key>,
    sent: Option<Key>,
    replaced: Option<(usize, Key)>,
    worker: Option<Worker>,
}

fn follow((mut r, v): (Range<usize>, u64), doc: &crate::docs::Doc) -> Option<(Range<usize>, u64)> {
    for edits in doc.changes_since(v)? {
        let at = |p, a| map_pos(edits.iter().cloned(), p, a);
        let start = at(r.start, Assoc::Before);
        r = start..at(r.end, Assoc::After).max(start);
    }
    let n = doc.text.len();
    Some((r.start.min(n)..r.end.min(n), doc.version))
}

impl FindModel {
    pub fn open_for(&mut self, tab_id: u64, selection: Option<(Range<usize>, &str)>, version: u64) {
        let on_match = self.open
            && self.tab == tab_id
            && selection
                .as_ref()
                .is_some_and(|(r, _)| self.current().is_some_and(|m| m.b == *r));
        if self.tab != tab_id {
            self.clear_scope();
        }
        if let Some((r, s)) = selection.filter(|(_, s)| !s.is_empty() && !on_match) {
            if s.contains('\n') {
                self.scope = Some((r, version));
                self.parked = None;
            } else {
                self.query = if self.regex {
                    regex::escape(s)
                } else {
                    s.to_string()
                };
                self.taken = Some(s.to_string());
            }
        }
        self.open = true;
        self.show_replace = false;
        self.tab = tab_id;
        self.placed = false;
        self.shown = None;
        self.select_from = None;
    }

    pub fn open_replace_for(
        &mut self,
        tab_id: u64,
        selection: Option<(Range<usize>, &str)>,
        version: u64,
    ) {
        self.open_for(tab_id, selection, version);
        self.show_replace = true;
    }

    pub fn shown_for(&self, tab_id: u64) -> bool {
        self.open && self.tab == tab_id
    }

    pub fn close(&mut self) {
        self.open = false;
        self.show_replace = false;
        self.matches.clear();
        self.shown = None;
        self.placed = false;
        self.select_from = None;
        self.clear_scope();
    }

    pub fn search_from(&mut self, at: usize, version: u64) {
        self.shown = None;
        self.placed = false;
        self.select_from = Some((at, version));
    }

    pub fn toggle_case(&mut self) {
        self.case = !self.case;
        self.placed = false;
    }

    pub fn toggle_regex(&mut self) {
        let as_taken = |regex: bool, s: &str| {
            if regex {
                regex::escape(s)
            } else {
                s.to_string()
            }
        };
        if let Some(raw) = self
            .taken
            .take()
            .filter(|t| self.query == as_taken(self.regex, t))
        {
            self.query = as_taken(!self.regex, &raw);
            self.taken = Some(raw);
        }
        self.regex = !self.regex;
        self.placed = false;
    }

    pub fn scope(&self) -> Option<Range<usize>> {
        self.scope.as_ref().map(|s| s.0.clone())
    }

    pub fn toggle_scope(&mut self, selection: Option<Range<usize>>, version: u64) {
        self.scope = match self.scope.take() {
            Some(on) => {
                self.parked = Some(on);
                None
            }
            None => self
                .parked
                .take()
                .or_else(|| selection.filter(|r| !r.is_empty()).map(|r| (r, version))),
        };
        self.placed = false;
    }

    pub fn clear_scope(&mut self) {
        self.scope = None;
        self.parked = None;
    }

    pub fn track_scope(&mut self, doc: &crate::docs::Doc) {
        self.scope = self.scope.take().and_then(|s| follow(s, doc));
        self.parked = self.parked.take().and_then(|s| follow(s, doc));
    }

    pub fn error(&self) -> Option<&str> {
        self.compile_error().map(|e| e.0.as_str())
    }

    pub fn error_detail(&self) -> Option<&str> {
        self.compile_error().map(|e| e.1.as_str())
    }

    fn compile_error(&self) -> Option<&(String, String)> {
        self.compiled
            .as_ref()
            .filter(|(q, case, _)| {
                self.regex && !self.query.is_empty() && *q == self.query && *case == self.case
            })?
            .2
            .as_ref()
            .err()
    }

    fn regex_ref(&self) -> Option<&Regex> {
        self.compiled.as_ref()?.2.as_ref().ok()
    }

    pub fn highlighter(&self) -> Option<Highlighter> {
        if !self.open || self.query.is_empty() {
            return None;
        }
        let re = if self.regex {
            let (q, case, re) = self.compiled.as_ref()?;
            if *q != self.query || *case != self.case {
                return None;
            }
            Some(re.as_ref().ok()?.clone())
        } else {
            None
        };
        Some(Highlighter {
            query: self.query.clone(),
            case: self.case,
            re,
        })
    }

    pub fn matches(&self) -> &[Match] {
        &self.matches
    }

    pub fn current_index(&self) -> usize {
        self.cur
    }

    pub fn current(&self) -> Option<&Match> {
        self.matches.get(self.cur)
    }

    fn is_current(&self, key: Option<&Key>, version: u64) -> bool {
        key.is_some_and(|k| {
            k.tab == self.tab
                && k.version == version
                && k.case == self.case
                && k.regex == self.regex
                && k.query == self.query
                && k.scope == self.scope()
        })
    }

    pub fn stale(&self, version: u64) -> bool {
        !self.is_current(self.shown.as_ref(), version)
    }

    pub fn refresh(
        &mut self,
        text: &str,
        version: u64,
        from: usize,
        waker: &Arc<dyn Waker>,
    ) -> bool {
        let selected = self.receive(from);
        if self.sent.is_some() || !self.stale(version) {
            return selected;
        }
        let key = Key {
            version,
            case: self.case,
            regex: self.regex,
            tab: self.tab,
            query: self.query.clone(),
            scope: self.scope(),
        };
        let re = self
            .compiled
            .as_ref()
            .filter(|(q, case, _)| *q == self.query && *case == self.case)
            .map(|c| c.2.clone());
        if self.query.is_empty() || (self.regex && re.as_ref().is_some_and(Result::is_err)) {
            let done = Done {
                key,
                matches: Vec::new(),
                re: None,
                #[cfg(test)]
                compiled: false,
            };
            return self.apply(done, from) | selected;
        }
        if self.worker.is_none() {
            self.worker = start(waker.clone());
        }
        let job = Job {
            key: key.clone(),
            text: text.to_owned(),
            re,
            _busy: Busy::new(),
        };
        let job = match &self.worker {
            Some(w) => match w.tx.send(job) {
                Ok(()) => {
                    self.sent = Some(key);
                    return selected;
                }
                Err(e) => e.0,
            },
            None => job,
        };
        self.worker = None;
        let done = work(&job);
        self.apply(done, from) | selected
    }

    fn receive(&mut self, from: usize) -> bool {
        let mut selected = false;
        while let Some(r) = self.worker.as_ref().map(|w| w.rx.try_recv()) {
            match r {
                Ok(done) => {
                    if self.sent.as_ref() == Some(&done.key) {
                        self.sent = None;
                    }
                    if done.key.tab == self.tab {
                        selected |= self.apply(done, from);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.sent = None;
                }
            }
        }
        selected
    }

    fn apply(&mut self, done: Done, from: usize) -> bool {
        let k = &done.key;
        let same = k.case == self.case
            && k.regex == self.regex
            && k.query == self.query
            && k.scope == self.scope();
        #[cfg(test)]
        {
            self.compiles += usize::from(done.compiled);
        }
        if let Some(re) = done.re {
            self.compiled = Some((k.query.clone(), k.case, re));
        }
        self.matches = done.matches;
        let select = same && self.select_from.is_some_and(|(_, v)| k.version >= v);
        let at = if select {
            self.select_from.take().map(|s| s.0)
        } else if (same && !self.placed) || self.cur >= self.matches.len() {
            Some(from)
        } else {
            None
        };
        if let Some(at) = at {
            self.cur = self
                .matches
                .iter()
                .position(|m| m.b.start >= at)
                .unwrap_or(0);
        }
        self.placed |= same;
        self.shown = Some(done.key);
        select
    }

    fn replacement(&self, text: &str, m: &Match) -> Option<Cow<'_, str>> {
        if !self.regex {
            return Some(Cow::Borrowed(&self.replace));
        }
        let caps = self.regex_ref()?.captures_at(text, m.b.start)?;
        if caps.get(0)?.range() != m.b {
            return None;
        }
        let mut s = String::new();
        caps.expand(&self.replace, &mut s);
        Some(Cow::Owned(s))
    }

    pub fn go(&mut self, step: isize) -> Option<Range<usize>> {
        let n = self.matches.len();
        if n == 0 {
            return None;
        }
        self.replaced = None;
        self.cur = (self.cur as isize + step).rem_euclid(n as isize) as usize;
        self.current().map(|m| m.b.clone())
    }

    fn replaced(&self) -> Option<usize> {
        let (n, key) = self.replaced.as_ref()?;
        let now = self.shown.as_ref()?;
        let scope = now.scope.clone();
        let same = *now
            == Key {
                scope,
                ..key.clone()
            };
        same.then_some(*n)
    }

    pub fn no_match(&self) -> bool {
        !self.query.is_empty()
            && self.error().is_none()
            && self.matches.is_empty()
            && self.replaced().is_none()
    }

    pub fn label(&self) -> String {
        if self.query.is_empty() {
            "-/-".to_string()
        } else if self.error().is_some() {
            crate::i18n::tr("bad regex").to_string()
        } else if let Some(n) = self.replaced() {
            let text = if n < MAX_MATCHES {
                crate::i18n::tr("{n} replaced")
            } else {
                crate::i18n::tr("{n} replaced, more remain")
            };
            crate::i18n::fill(text, &[("n", &n.to_string())])
        } else if self.matches.is_empty() {
            crate::i18n::tr("No matches").to_string()
        } else {
            format!("{}/{}", self.cur + 1, self.matches.len())
        }
    }

    pub fn select_current<U>(&self, state: &mut AppState<U>, ti: usize) -> bool {
        let (Some(m), Some(shown), Some(tab)) = (
            self.matches.get(self.cur),
            self.shown.as_ref(),
            state.tabs.tabs.get_mut(ti),
        ) else {
            return false;
        };
        let Some(steps) = state
            .docs
            .get(&tab.path)
            .and_then(|d| d.changes_since(shown.version))
        else {
            return false;
        };
        let mut r = m.b.clone();
        for edits in steps {
            let at = |p, a| map_pos(edits.iter().cloned(), p, a);
            let start = at(r.start, Assoc::After);
            r = start..at(r.end, Assoc::Before).max(start);
        }
        tab.pending_cursor = Some(r);
        true
    }

    pub fn replace_current<U>(&self, state: &mut AppState<U>, ti: usize) -> bool {
        self.replace_current_parts(&mut state.tabs, &mut state.docs, ti)
    }

    fn replace_current_parts(&self, tabs: &mut Tabs, docs: &mut DocStore, ti: usize) -> bool {
        let Some(m) = self.matches.get(self.cur).cloned() else {
            return false;
        };
        let Some(path) = tabs.tabs.get(ti).map(|t| t.path.clone()) else {
            return false;
        };
        let Some(doc) = docs
            .get_mut(&path)
            .filter(|d| !d.read_only && !self.stale(d.version))
        else {
            return false;
        };
        let Some(rep) = self.replacement(&doc.text, &m) else {
            return false;
        };
        let at = m.b.start + rep.len();
        let ok = doc.apply_edit(m.b.clone(), &rep);
        if ok {
            tabs.tabs[ti].pending_cursor = Some(at..at);
        }
        ok
    }

    pub fn replace_and_select_next<U>(&mut self, state: &mut AppState<U>, ti: usize) -> bool {
        self.replace_and_select_next_parts(&mut state.tabs, &mut state.docs, ti)
    }

    fn replace_and_select_next_parts(
        &mut self,
        tabs: &mut Tabs,
        docs: &mut DocStore,
        ti: usize,
    ) -> bool {
        if !self.replace_current_parts(tabs, docs, ti) {
            return false;
        }
        let tab = &tabs.tabs[ti];
        let at = tab.pending_cursor.as_ref().map_or(0, |r| r.start);
        if let Some(d) = docs.get(&tab.path) {
            self.search_from(at, d.version);
        }
        true
    }

    pub fn replace_all<U>(&mut self, state: &mut AppState<U>, ti: usize) -> bool {
        self.replace_all_parts(&mut state.tabs, &mut state.docs, ti)
    }

    fn replace_all_parts(&mut self, tabs: &mut Tabs, docs: &mut DocStore, ti: usize) -> bool {
        let (Some(first), Some(last)) = (self.matches.first(), self.matches.last()) else {
            return false;
        };
        let (s, e) = (first.b.start, last.b.end);
        let Some(path) = tabs.tabs.get(ti).map(|t| t.path.clone()) else {
            return false;
        };
        let Some(doc) = docs.get_mut(&path) else {
            return false;
        };
        if doc.read_only || self.stale(doc.version) {
            return false;
        }
        let mut new = String::with_capacity(e - s);
        let mut at = s;
        for m in &self.matches {
            let Some(rep) = self.replacement(&doc.text, m) else {
                return false;
            };
            new.push_str(&doc.text[at..m.b.start]);
            new.push_str(&rep);
            at = m.b.end;
        }
        if doc.apply_edit(s..e, &new) {
            tabs.tabs[ti].pending_cursor = Some(s..s);
            let version = doc.version;
            let key = self.shown.clone().map(|k| Key { version, ..k });
            self.replaced = key.map(|k| (self.matches.len(), k));
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn sync(f: &mut FindModel, text: &str, version: u64, from: usize) -> bool {
        let w: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut selected = f.refresh(text, version, from, &w);
        while f.stale(version) {
            assert!(Instant::now() < deadline, "the find worker answers");
            std::thread::sleep(Duration::from_millis(1));
            selected |= f.refresh(text, version, from, &w);
        }
        selected
    }

    #[test]
    fn the_highlighter_finds_the_same_text_in_any_string() {
        let mut f = FindModel {
            query: "Ab".into(),
            open: true,
            ..Default::default()
        };
        let h = f.highlighter().expect("plain");
        assert_eq!(h.chars("xé ab AB"), [3..5, 6..8]);
        f.case = true;
        assert_eq!(f.highlighter().expect("case").chars("ab AB Ab"), vec![6..8]);
        f.regex = true;
        f.case = false;
        f.query = "a+b".into();
        assert!(f.highlighter().is_none(), "no compiled regex yet");
        sync(&mut f, "aab", 1, 0);
        assert_eq!(f.highlighter().expect("regex").chars("é AAB b"), vec![2..5]);
        f.query = "(".into();
        sync(&mut f, "aab", 2, 0);
        assert!(f.highlighter().is_none(), "bad regex");
        f.close();
        f.query = "ab".into();
        f.regex = false;
        assert!(f.highlighter().is_none(), "closed");
    }

    #[test]
    fn matches_come_from_the_worker_and_stay_until_new_ones_arrive() {
        let mut f = FindModel {
            query: "ab".into(),
            ..Default::default()
        };
        sync(&mut f, "ab ab", 1, 0);
        assert_eq!(f.matches().len(), 2);
        let w: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        f.refresh("ab ab ab", 2, 0, &w);
        assert!(f.stale(2) && f.sent.is_some());
        assert_eq!(f.matches().len(), 2, "the old matches stay meanwhile");
        sync(&mut f, "ab ab ab", 2, 0);
        assert_eq!((f.matches().len(), f.stale(2)), (3, false));
        f.refresh("ab ab ab", 2, 0, &w);
        assert!(f.sent.is_none(), "same text and query: no job");
        f.query = "a".into();
        f.refresh("ab ab ab", 2, 0, &w);
        assert!(f.stale(2), "a new query is stale until the worker answers");
        sync(&mut f, "ab ab ab", 2, 0);
        assert_eq!(f.matches().len(), 3);
    }

    #[test]
    fn a_new_query_selects_the_first_match_from_where_it_started() {
        let mut f = FindModel {
            query: "x".into(),
            ..Default::default()
        };
        sync(&mut f, "x x x", 1, 0);
        f.search_from(1, 1);
        assert!(sync(&mut f, "x x x", 1, 4), "the result asks to select");
        assert_eq!(f.current_index(), 1, "from the search start, not the caret");
        assert!(!sync(&mut f, "x x x", 1, 4));
    }

    #[test]
    fn scan_counts_chars_and_bytes() {
        let m = scan("aé ab AB", "ab", false);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].b, 4..6);
        assert_eq!(m[0].c, 3..5);
        assert_eq!(scan("aé ab AB", "ab", true).len(), 1);
    }

    #[test]
    fn scan_edge_cases() {
        assert!(scan("abc", "", false).is_empty());
        assert_eq!(scan("aaaa", "aa", true).len(), 2, "non-overlapping");
        assert!(scan("abc", "x", false).is_empty());
        assert_eq!(scan("\u{c9}", "\u{e9}", false).len(), 0);
    }

    #[test]
    fn refresh_current_and_wrap() {
        let mut f = FindModel {
            query: "ab".into(),
            ..Default::default()
        };
        let text = "ab x ab y AB";
        sync(&mut f, text, 1, 3);
        assert_eq!(f.matches().len(), 3);
        assert_eq!(f.current_index(), 1, "first match at or after the cursor");
        assert_eq!(f.label(), "2/3");
        assert_eq!(f.go(1), Some(10..12));
        assert_eq!(f.go(1), Some(0..2), "wraps forward");
        assert_eq!(f.go(-1), Some(10..12), "wraps backward");
        sync(&mut f, text, 1, 0);
        assert_eq!(f.current_index(), 2);
        sync(&mut f, "ab ab ab", 2, 0);
        assert_eq!(f.matches().len(), 3);
        assert_eq!(f.current_index(), 2);
        sync(&mut f, "ab", 3, 0);
        assert_eq!(
            f.current_index(),
            0,
            "index past the end resets to the cursor match"
        );
    }

    #[test]
    fn case_toggle_and_labels() {
        let mut f = FindModel::default();
        assert_eq!(f.label(), "-/-");
        f.query = "AB".into();
        sync(&mut f, "ab AB", 1, 0);
        assert_eq!(f.matches().len(), 2);
        f.toggle_case();
        sync(&mut f, "ab AB", 1, 0);
        assert_eq!(f.matches().len(), 1);
        f.query = "zz".into();
        sync(&mut f, "ab AB", 1, 0);
        assert_eq!(f.label(), "No matches");
        assert!(f.no_match());
        assert_eq!(f.go(1), None);
    }

    #[test]
    fn open_for_takes_one_line_selection() {
        let mut f = FindModel {
            query: "q".into(),
            ..Default::default()
        };
        f.open_for(7, Some((0..3, "a\nb")), 1);
        assert_eq!(f.query, "q", "a multi-line selection keeps the query");
        assert_eq!(
            f.scope(),
            Some(0..3),
            "a multi-line selection scopes the search"
        );
        f.open_for(7, Some((4..8, "word")), 1);
        assert_eq!(f.query, "word", "a new selection replaces the query");
        assert_eq!(f.scope(), Some(0..3), "and keeps the scope");
        f.open_for(8, Some((0..4, "word")), 1);
        assert_eq!(f.query, "word");
        assert!(f.shown_for(8) && !f.shown_for(7));
        f.close();
        assert!(!f.shown_for(8));
        assert!(f.matches().is_empty());
    }

    #[test]
    fn reopening_on_the_current_match_keeps_a_regex_query() {
        let mut f = rx("a+");
        f.open_for(1, None, 1);
        sync(&mut f, "x aaa", 1, 0);
        f.open_for(1, Some((2..5, "aaa")), 1);
        assert_eq!(f.query, "a+");
    }

    #[test]
    fn a_selection_in_regex_mode_is_escaped() {
        let mut f = rx("");
        f.open_for(1, Some((0..9, r"a.b\(c[*")), 1);
        assert_eq!(f.query, r"a\.b\\\(c\[\*");
        sync(&mut f, r"a.b\(c[* axb\(c[*", 1, 0);
        assert_eq!(f.matches().len(), 1);
    }

    #[test]
    fn a_taken_selection_follows_the_regex_toggle_both_ways() {
        let mut f = FindModel::default();
        f.open_for(1, Some((0..3, "a.b")), 1);
        assert_eq!(f.query, "a.b");
        f.toggle_regex();
        assert_eq!(f.query, r"a\.b");
        f.toggle_regex();
        assert_eq!(f.query, "a.b");
        f.toggle_regex();
        f.query.push('x');
        f.toggle_regex();
        assert_eq!(f.query, r"a\.bx", "an edited query stays as typed");
    }

    #[test]
    fn the_scope_limits_matches_and_follows_edits() {
        let mut f = FindModel {
            query: "a".into(),
            ..Default::default()
        };
        f.toggle_scope(Some(2..5), 1);
        sync(&mut f, "a a a a", 1, 0);
        assert_eq!(
            f.matches().iter().map(|m| m.b.start).collect::<Vec<_>>(),
            [2, 4]
        );
        f.toggle_scope(Some(0..1), 1);
        assert_eq!(f.scope(), None, "the toggle turns it off");
        sync(&mut f, "a a a a", 1, 0);
        assert_eq!(f.matches().len(), 4);
        f.toggle_scope(Some(3..3), 1);
        assert_eq!(
            f.scope(),
            Some(2..5),
            "toggling on again brings the last range back"
        );
        f.toggle_scope(None, 1);
        f.close();
        f.toggle_scope(Some(3..3), 1);
        assert_eq!(f.scope(), None, "an empty selection gives no scope");
    }

    fn rx(query: &str) -> FindModel {
        FindModel {
            query: query.into(),
            regex: true,
            case: true,
            ..Default::default()
        }
    }

    #[test]
    fn regex_offsets_in_bytes_and_chars() {
        let mut f = rx(r"b+");
        sync(&mut f, "\u{e9}\u{e9} bb x b", 1, 0);
        assert_eq!(f.matches()[0], Match { b: 5..7, c: 3..5 });
        assert_eq!(f.matches()[1], Match { b: 10..11, c: 8..9 });
    }

    #[test]
    fn regex_case_multiline_and_empty_matches() {
        let mut f = rx("^ab");
        sync(&mut f, "ab\nxab\nab", 1, 0);
        assert_eq!(f.matches().len(), 2, "^ is per line");
        f.case = false;
        f.query = "AB$".into();
        sync(&mut f, "ab\nabx\nAb", 1, 0);
        assert_eq!(f.matches().len(), 2, "case-insensitive, $ per line");
        let mut f = rx("a*");
        sync(&mut f, "baab", 1, 0);
        assert_eq!(f.matches().len(), 1, "empty matches skipped");
        assert_eq!(f.matches()[0].b, 1..3);
        let mut f = rx("^");
        sync(&mut f, "a\nb", 1, 0);
        assert!(f.matches().is_empty());
        assert_eq!(f.error(), None);
    }

    #[test]
    fn invalid_regex_reports_and_matches_nothing() {
        let mut f = rx("(ab");
        sync(&mut f, "(ab ab", 1, 0);
        assert!(f.matches().is_empty());
        assert!(f.error().is_some_and(|e| !e.contains('\n')));
        assert!(f.error_detail().is_some());
        assert_eq!(f.label(), "bad regex");
        f.query.clear();
        sync(&mut f, "(ab ab", 1, 0);
        assert_eq!(f.error(), None, "a cleared query shows no stale error");
        f.query = "(ab".into();
        sync(&mut f, "(ab ab", 1, 0);
        f.toggle_regex();
        sync(&mut f, "(ab ab", 1, 0);
        assert_eq!(
            (f.error(), f.matches().len()),
            (None, 1),
            "plain mode: literal"
        );
    }

    #[test]
    fn compiled_regex_is_reused_across_versions() {
        let mut f = rx("a+");
        sync(&mut f, "aa", 1, 0);
        sync(&mut f, "aa a", 2, 0);
        assert_eq!((f.compiles, f.matches().len()), (1, 2));
        f.toggle_case();
        sync(&mut f, "aa a", 2, 0);
        assert_eq!(f.compiles, 2);
    }

    mod with_state {
        use super::*;
        use crate::test_support::{activate_tab, state_with};

        fn setup(text: &str) -> (tempfile::TempDir, AppState) {
            let (d, mut state) = state_with(&[("n.md", text)]);
            activate_tab(&mut state, "n.md");
            let p = state.vault_path("n.md");
            state.docs.open(&p).expect("open");
            (d, state)
        }

        fn text<U>(state: &AppState<U>) -> String {
            state
                .docs
                .get(&state.vault_path("n.md"))
                .expect("doc")
                .text
                .clone()
        }

        fn model<U>(state: &AppState<U>, query: &str, replace: &str) -> FindModel {
            let mut f = FindModel {
                query: query.into(),
                replace: replace.into(),
                ..Default::default()
            };
            let doc = state.docs.get(&state.vault_path("n.md")).expect("doc");
            sync(&mut f, &doc.text, doc.version, 0);
            f
        }

        #[test]
        fn select_and_replace_current() {
            let (_d, mut state) = setup("one two one two");
            let f = model(&state, "two", "2");
            assert!(f.select_current(&mut state, 0));
            assert_eq!(state.tabs.tabs[0].pending_cursor, Some(4..7));
            assert!(f.replace_current(&mut state, 0));
            assert_eq!(text(&state), "one 2 one two");
            assert_eq!(state.tabs.tabs[0].pending_cursor, Some(5..5));
            assert!(!f.select_current(&mut state, 9), "no such tab");
            assert!(!f.replace_current(&mut state, 9));
        }

        #[test]
        fn replace_and_select_next_moves_on() {
            let (_d, mut state) = setup("a a a");
            let mut f = model(&state, "a", "aa");
            assert!(f.replace_and_select_next(&mut state, 0));
            assert_eq!(text(&state), "aa a a");
            assert_eq!(state.tabs.tabs[0].pending_cursor, Some(2..2));
            assert!(
                !f.replace_current(&mut state, 0),
                "stale matches replace nothing"
            );
            assert!(
                settle(&mut f, &state),
                "the next match is selected once found"
            );
            assert!(f.select_current(&mut state, 0));
            assert_eq!(state.tabs.tabs[0].pending_cursor, Some(3..4));
            assert!(!f.replace_and_select_next(&mut state, 9));
        }

        #[test]
        fn a_stale_match_is_selected_where_it_moved() {
            let (_d, mut state) = setup("one two");
            let f = model(&state, "two", "");
            let p = state.vault_path("n.md");
            state
                .docs
                .get_mut(&p)
                .expect("doc")
                .apply_edit(0..0, "zero ");
            assert!(f.select_current(&mut state, 0));
            assert_eq!(state.tabs.tabs[0].pending_cursor, Some(9..12));
        }

        #[test]
        fn replace_all_tells_when_it_stopped_at_the_limit() {
            let (_d, mut state) = setup(&"a".repeat(MAX_MATCHES + 1));
            let mut f = model(&state, "a", "b");
            assert!(f.replace_all(&mut state, 0));
            settle(&mut f, &state);
            assert_eq!(f.label(), "200000 replaced, more remain");
            assert!(text(&state).ends_with("ba"));
        }

        #[test]
        fn replace_all_is_one_edit() {
            let (_d, mut state) = setup("a-b-a-b-a");
            let mut f = model(&state, "a", "xyz");
            let v0 = state
                .docs
                .get(&state.vault_path("n.md"))
                .expect("doc")
                .version;
            assert!(f.replace_all(&mut state, 0));
            assert_eq!(text(&state), "xyz-b-xyz-b-xyz");
            settle(&mut f, &state);
            assert_eq!(f.label(), "3 replaced");
            assert!(!f.no_match());
            f.query = "nothing".into();
            settle(&mut f, &state);
            assert_eq!(f.label(), "No matches");
            let v1 = state
                .docs
                .get(&state.vault_path("n.md"))
                .expect("doc")
                .version;
            assert_eq!(v1, v0 + 1, "a single version bump, a single undo step");
            assert_eq!(state.tabs.tabs[0].pending_cursor, Some(0..0));
            let mut none = model(&state, "nothing", "x");
            assert!(!none.replace_all(&mut state, 0));
            let mut longer = model(&state, "xyz", "xyzs");
            assert!(longer.replace_all(&mut state, 0));
            settle(&mut longer, &state);
            assert_eq!(longer.label(), "3 replaced");
            longer.go(1);
            assert_eq!(longer.label(), "2/3");
        }

        fn settle<U>(f: &mut FindModel, state: &AppState<U>) -> bool {
            let doc = state.docs.get(&state.vault_path("n.md")).expect("doc");
            sync(f, &doc.text, doc.version, 0)
        }

        fn rmodel<U>(state: &AppState<U>, query: &str, replace: &str, regex: bool) -> FindModel {
            let mut f = FindModel {
                query: query.into(),
                replace: replace.into(),
                regex,
                case: true,
                ..Default::default()
            };
            let doc = state.docs.get(&state.vault_path("n.md")).expect("doc");
            sync(&mut f, &doc.text, doc.version, 0);
            f
        }

        #[test]
        fn regex_replace_expands_groups() {
            let (_d, mut state) = setup("k1=v1 k2=v2");
            let mut f = rmodel(&state, r"(?P<k>k\d)=(v\d)", "$2=${k} $$", true);
            assert!(f.replace_current(&mut state, 0));
            assert_eq!(text(&state), "v1=k1 $ k2=v2");
            settle(&mut f, &state);
            let v0 = state
                .docs
                .get(&state.vault_path("n.md"))
                .expect("doc")
                .version;
            assert!(f.replace_all(&mut state, 0));
            assert_eq!(text(&state), "v1=k1 $ v2=k2 $");
            assert_eq!(
                state
                    .docs
                    .get(&state.vault_path("n.md"))
                    .expect("doc")
                    .version,
                v0 + 1
            );
        }

        #[test]
        fn regex_replace_next_and_stale_match() {
            let (_d, mut state) = setup("a1 a2");
            let mut f = rmodel(&state, r"a(\d)", "<$1>", true);
            assert!(f.replace_and_select_next(&mut state, 0));
            assert_eq!(text(&state), "<1> a2");
            settle(&mut f, &state);
            assert!(f.select_current(&mut state, 0));
            assert_eq!(state.tabs.tabs[0].pending_cursor, Some(4..6));
            let p = state.vault_path("n.md");
            state.docs.get_mut(&p).expect("doc").apply_edit(0..0, "zz");
            assert!(!f.replace_current(&mut state, 0));
            assert_eq!(text(&state), "zz<1> a2");
        }

        #[test]
        fn plain_replace_keeps_dollar_literal() {
            let (_d, mut state) = setup("(a)");
            let mut f = rmodel(&state, "(a)", "$1", false);
            assert!(f.replace_all(&mut state, 0));
            assert_eq!(text(&state), "$1");
        }

        #[test]
        fn replace_all_stays_in_the_scope_after_an_edit() {
            let (_d, mut state) = setup("a a a a");
            let mut f = model(&state, "a", "b");
            let p = state.vault_path("n.md");
            let v = state.docs.get(&p).expect("doc").version;
            f.toggle_scope(Some(2..5), v);
            state.docs.get_mut(&p).expect("doc").apply_edit(0..0, "zz");
            f.track_scope(state.docs.get(&p).expect("doc"));
            assert_eq!(f.scope(), Some(4..7));
            settle(&mut f, &state);
            assert!(f.replace_all(&mut state, 0));
            assert_eq!(text(&state), "zza b b a");
        }

        #[test]
        fn a_reload_without_a_change_log_drops_the_scope() {
            let (_d, mut state) = setup("a a a a");
            let mut f = model(&state, "a", "b");
            let p = state.vault_path("n.md");
            let v = state.docs.get(&p).expect("doc").version;
            f.toggle_scope(Some(2..5), v);
            std::fs::write(&p, "zz a a a a").expect("write");
            state.docs.reload(&p).expect("reload");
            f.track_scope(state.docs.get(&p).expect("doc"));
            assert_eq!(f.scope(), None);
        }

        #[test]
        fn read_only_documents_are_not_edited() {
            let (_d, mut state) = setup("aaa");
            let mut f = model(&state, "a", "b");
            let p = state.vault_path("n.md");
            state.docs.get_mut(&p).expect("doc").read_only = true;
            assert!(!f.replace_current(&mut state, 0));
            assert!(!f.replace_all(&mut state, 0));
            assert_eq!(text(&state), "aaa");
        }
    }
}
