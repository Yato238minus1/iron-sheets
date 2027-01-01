use crate::command::Command;
use crate::docs::DocStore;
use crate::i18n::{fill, tr, trn};
use crate::platform::Waker;
use crate::state::AppState;
use iron_sheets_core::index::{IndexHandle, Indexer};
use iron_sheets_core::search::{JobError, OpenTexts, SearchHit, SearchJob, SearchQuery};
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MAX_HITS: usize = 5000;
pub const DEBOUNCE: Duration = Duration::from_millis(150);
pub const REFRESH: Duration = Duration::from_millis(500);
const BUSY: Duration = Duration::from_millis(50);

type Seen = (u64, u64);

pub struct Place {
    row: usize,
    path: Arc<Path>,
    hit: Option<(usize, String)>,
}

fn seen_now(indexer: &Indexer, docs: &DocStore) -> Option<Seen> {
    let unsaved = docs.iter().filter(|d| d.is_dirty());
    let typed = unsaved.map(|d| d.version).fold(0, u64::wrapping_add);
    Some((indexer.index().try_read()?.changes(), typed))
}

pub struct Group {
    pub path: Arc<Path>,
    pub name: String,
    pub dir: String,
    pub hits: Vec<SearchHit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchRow {
    File(usize),
    Hit(usize, usize),
}

pub struct HitText<'a> {
    pub text: &'a str,
    pub matched: Option<(usize, usize)>,
}

pub fn hit_text(hit: &SearchHit) -> HitText<'_> {
    let text = &hit.line_text;
    let lead = text.len() - text.trim_start().len();
    let s = (hit.match_range.start as usize).saturating_sub(lead);
    let e = (hit.match_range.end as usize).saturating_sub(lead);
    let t = text.trim_start();
    let (s, e) = (s.min(t.len()), e.min(t.len()));
    HitText {
        text: t,
        matched: (t.is_char_boundary(s) && t.is_char_boundary(e)).then_some((s, e)),
    }
}

#[derive(Default)]
pub struct SearchModel {
    pub query: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub max_hits: Option<usize>,
    error: Option<String>,
    job: Option<SearchJob>,
    pending_since: Option<Instant>,
    pending_after_scan: bool,
    after_scan: bool,
    again: bool,
    seen: Option<Seen>,
    searched: SearchQuery,
    changed: Option<(Seen, Instant)>,
    pending_handle: Option<(IndexHandle, Arc<dyn Fn() + Send + Sync>)>,
    pending_open: OpenTexts,
    groups: Vec<Group>,
    index: FxHashMap<Arc<Path>, usize>,
    rows: Vec<SearchRow>,
    total: usize,
    finished: bool,
    left_out: usize,
    sel: Option<usize>,
    rev: u64,
}

impl SearchModel {
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn search_query(&self) -> SearchQuery {
        SearchQuery {
            text: self.query.clone(),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
        }
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.total, self.groups.len())
    }

    pub fn status_finished(&self) -> bool {
        self.finished && self.pending_since.is_none() && !self.pending_after_scan
    }

    pub fn is_pending(&self) -> bool {
        self.pending_since.is_some()
    }

    fn limit(&self) -> usize {
        self.max_hits.unwrap_or(MAX_HITS)
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn rows(&self) -> &[SearchRow] {
        &self.rows
    }

    pub fn group(&self, g: usize) -> &Group {
        &self.groups[g]
    }

    pub fn selected(&self) -> Option<usize> {
        self.sel
    }

    pub fn set_selected(&mut self, row: Option<usize>) {
        self.sel = row;
    }

    fn clear(&mut self) {
        self.job = None;
        self.groups.clear();
        self.index.clear();
        self.rows.clear();
        self.total = 0;
        self.finished = false;
        self.left_out = 0;
        self.sel = None;
        self.again = false;
        self.rev += 1;
    }

    fn reset(&mut self) {
        if self.again {
            self.job = None;
            self.finished = false;
        } else {
            self.clear();
        }
    }

    pub fn start<U>(&mut self, state: &AppState<U>) {
        self.start_parts(&state.waker, &state.indexer, &state.docs);
    }

    fn files_to_narrow(&self, seen: Option<Seen>) -> Option<Arc<[PathBuf]>> {
        let (old, new) = (&self.searched, self.search_query());
        let plain = |q: &SearchQuery| !q.regex && !q.whole_word;
        let narrower = plain(old)
            && plain(&new)
            && old.case_sensitive == new.case_sensitive
            && !old.text.is_empty()
            && new.text.contains(&old.text);
        let complete = self.finished
            && self.left_out == 0
            && !self.after_scan
            && self.error.is_none()
            && self.total < self.limit()
            && seen.is_some()
            && self.seen == seen;
        (narrower && complete).then(|| self.groups.iter().map(|g| g.path.to_path_buf()).collect())
    }

    fn start_parts(&mut self, waker: &Arc<dyn Waker>, indexer: &Indexer, docs: &DocStore) {
        let w = waker.clone();
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || w.wake());
        let seen = seen_now(indexer, docs);
        let typed = self.pending_since.is_some();
        let narrowed = self.files_to_narrow(seen).filter(|_| typed);
        self.seen = seen;
        let ix_arc = indexer.index();
        let scanning = indexer.status().scanning;
        let open: OpenTexts = docs
            .iter()
            .filter(|d| d.is_dirty())
            .map(|d| (d.path.clone(), d.shared_text()))
            .collect();
        if let Some(paths) = narrowed.filter(|_| !scanning) {
            self.start_with(paths, open, notify);
        } else if let Some(ix) = ix_arc.try_read() {
            let paths = ix.searchable_paths();
            drop(ix);
            if (paths.is_empty() || indexer.partial()) && scanning {
                self.defer_after_scan(indexer.handle(), notify, open);
                return;
            }
            self.after_scan |= scanning;
            self.start_with(paths, open, notify);
        } else {
            self.defer_after_scan(indexer.handle(), notify, open);
        }
    }

    fn defer_after_scan(
        &mut self,
        handle: IndexHandle,
        notify: Arc<dyn Fn() + Send + Sync>,
        open: OpenTexts,
    ) {
        self.reset();
        self.pending_since = None;
        if self.query.is_empty() {
            self.pending_after_scan = false;
            self.pending_handle = None;
            return;
        }
        self.pending_after_scan = true;
        self.pending_handle = Some((handle, notify));
        self.pending_open = open;
    }

    pub fn start_with(
        &mut self,
        paths: Arc<[PathBuf]>,
        open: OpenTexts,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) {
        self.reset();
        self.pending_since = None;
        self.pending_after_scan = false;
        self.pending_handle = None;
        self.error = None;
        if self.query.is_empty() {
            return;
        }
        self.searched = self.search_query();
        self.job = Some(SearchJob::start(
            paths,
            open,
            self.searched.clone(),
            self.limit(),
            notify,
        ));
    }

    pub fn search_again_after_scan(&mut self) {
        self.after_scan = true;
    }

    pub fn query_edited(&mut self, now: Instant) {
        self.job = None;
        self.again = false;
        self.pending_after_scan = false;
        self.pending_handle = None;
        if self.query.is_empty() {
            self.clear();
            self.error = None;
            self.pending_since = None;
        } else {
            self.pending_since = Some(now);
        }
    }

    pub fn schedule<U>(
        &mut self,
        state: &AppState<U>,
        run_now: bool,
        now: Instant,
    ) -> Option<Duration> {
        self.schedule_parts(&state.waker, &state.indexer, &state.docs, run_now, now)
    }

    fn schedule_parts(
        &mut self,
        waker: &Arc<dyn Waker>,
        indexer: &Indexer,
        docs: &DocStore,
        run_now: bool,
        now: Instant,
    ) -> Option<Duration> {
        let scan_ended = self.after_scan && !indexer.status().scanning;
        self.after_scan &= !scan_ended;
        let started = self.pending_since.is_none() && !self.pending_after_scan;
        if run_now {
            self.again = false;
            self.start_parts(waker, indexer, docs);
        } else if scan_ended && started && !self.query.is_empty() {
            self.again = true;
            self.start_parts(waker, indexer, docs);
        } else if let Some(t) = self.pending_since {
            let el = now.saturating_duration_since(t);
            if el >= DEBOUNCE {
                self.start_parts(waker, indexer, docs);
            } else {
                return Some(DEBOUNCE.saturating_sub(el));
            }
        } else if self.pending_after_scan {
            let w = waker.clone();
            self.pending_handle = Some((indexer.handle(), Arc::new(move || w.wake())));
            if !indexer.status().scanning {
                self.start_parts(waker, indexer, docs);
                if self.pending_after_scan {
                    return Some(Duration::from_millis(16));
                }
            }
        }
        None
    }

    pub fn refresh<U>(&mut self, state: &AppState<U>, now: Instant) -> Option<Duration> {
        let done = self.finished && self.error.is_none() && !self.query.is_empty();
        if !done || self.pending_since.is_some() || self.pending_after_scan || self.after_scan {
            return None;
        }
        let seen = seen_now(&state.indexer, &state.docs).filter(|_| state.indexer.idle());
        let Some(seen) = seen else {
            return Some(BUSY);
        };
        if self.seen == Some(seen) {
            self.changed = None;
            return None;
        }
        let since = match self.changed {
            Some((s, since)) if s == seen => since,
            _ => now,
        };
        self.changed = Some((seen, since));
        let left = REFRESH.saturating_sub(now.saturating_duration_since(since));
        if !left.is_zero() {
            return Some(left);
        }
        self.again = true;
        self.start(state);
        None
    }

    pub fn place(&self, row: usize) -> Option<Place> {
        let (g, hit) = match *self.rows.get(row)? {
            SearchRow::File(g) => (g, None),
            SearchRow::Hit(g, h) => (g, Some((h, self.groups[g].hits[h].line_text.clone()))),
        };
        let path = self.groups[g].path.clone();
        Some(Place { row, path, hit })
    }

    pub fn find(&self, place: &Place) -> Option<usize> {
        let g = *self.index.get(&place.path)?;
        let file = self.rows.iter().position(|r| *r == SearchRow::File(g))?;
        let Some((h, line)) = &place.hit else {
            return Some(file);
        };
        let hits = &self.groups[g].hits;
        let same = (0..hits.len()).filter(|&i| hits[i].line_text == *line);
        let hit = same.min_by_key(|i| i.abs_diff(*h));
        Some(file + 1 + hit.unwrap_or_else(|| (*h).min(hits.len() - 1)))
    }

    fn nearest_hit(&self, row: usize) -> Option<usize> {
        let row = row.min(self.rows.len());
        let is_hit = |i: &usize| matches!(self.rows[*i], SearchRow::Hit(..));
        (row..self.rows.len())
            .find(is_hit)
            .or_else(|| (0..row).rev().find(is_hit))
    }

    pub fn poll(&mut self, roots: &[PathBuf]) {
        if self.pending_after_scan && self.job.is_none() {
            if let Some((handle, notify)) = self.pending_handle.clone() {
                let scanning = handle.status().scanning;
                if let Some(ix) = handle.index().try_read() {
                    let paths = ix.searchable_paths();
                    drop(ix);
                    if (!paths.is_empty() && !handle.partial()) || !scanning {
                        let open = std::mem::take(&mut self.pending_open);
                        self.after_scan |= scanning;
                        self.start_with(paths, open, notify);
                    }
                }
            }
        }
        let Some(job) = &self.job else { return };
        let done = job.finished();
        if self.again && !done {
            return;
        }
        if let Some(e) = job.failed().filter(|_| done) {
            self.error = Some(match e {
                JobError::Regex(e) => {
                    fill(tr("Invalid regular expression: {error}"), &[("error", &e)])
                }
                JobError::Crashed(e) => fill(tr("Search failed: {error}"), &[("error", &e)]),
            });
        }
        let new = job.poll();
        let changed = !new.is_empty();
        let finishing = self.again;
        self.finished |= done;
        let left_out = if done { job.left_out() } else { 0 };
        if !changed && !finishing {
            self.left_out = self.left_out.max(left_out);
            return;
        }
        let sel = self.sel.and_then(|row| self.place(row));
        if self.again {
            let job = self.job.take();
            self.clear();
            self.job = job;
            self.finished = done;
        }
        self.left_out = self.left_out.max(left_out);
        let first_rows = changed && self.rows.is_empty();
        let n = self.groups.len();
        for h in new {
            self.add_hit(h, roots);
        }
        if self.groups.len() > n {
            self.groups
                .sort_by(|a, b| (&a.dir, &a.name).cmp(&(&b.dir, &b.name)));
            self.index = (self.groups.iter().enumerate())
                .map(|(i, g)| (g.path.clone(), i))
                .collect();
        }
        self.rev += 1;
        self.rebuild();
        if let Some(place) = sel {
            self.sel = self.find(&place).or_else(|| self.nearest_hit(place.row));
        } else if first_rows || finishing {
            self.sel = self.nearest_hit(0);
        }
    }

    fn add_hit(&mut self, h: SearchHit, roots: &[PathBuf]) {
        self.total += 1;
        let gi = match self.index.get(&*h.path) {
            Some(&g) => g,
            None => {
                let rel = roots
                    .iter()
                    .filter(|r| h.path.starts_with(r))
                    .max_by_key(|r| r.components().count())
                    .and_then(|r| h.path.strip_prefix(r).ok())
                    .unwrap_or(&h.path);
                let name = rel
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let dir = rel
                    .parent()
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let at = self.groups.len();
                self.groups.push(Group {
                    path: h.path.clone(),
                    name,
                    dir,
                    hits: Vec::new(),
                });
                self.index.insert(h.path.clone(), at);
                at
            }
        };
        self.groups[gi].hits.push(h);
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        for (g, grp) in self.groups.iter().enumerate() {
            self.rows.push(SearchRow::File(g));
            for h in 0..grp.hits.len() {
                self.rows.push(SearchRow::Hit(g, h));
            }
        }
    }

    pub fn step_sel(&mut self, dir: isize) -> Option<usize> {
        let (mut n, mut pos) = (0usize, None);
        for (i, r) in self.rows.iter().enumerate() {
            if matches!(r, SearchRow::Hit(..)) {
                if self.sel == Some(i) {
                    pos = Some(n);
                }
                n += 1;
            }
        }
        if n == 0 {
            return None;
        }
        let np = match (pos, dir) {
            (None, d) if d > 0 => 0,
            (None, _) => n - 1,
            (Some(p), d) if d > 0 => (p + 1).min(n - 1),
            (Some(p), _) => p.saturating_sub(1),
        };
        let row = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r, SearchRow::Hit(..)))
            .nth(np)
            .map(|(i, _)| i)?;
        self.set_selected(Some(row));
        Some(row)
    }

    pub fn enter_row(&self) -> Option<usize> {
        self.sel.or_else(|| {
            self.rows
                .iter()
                .position(|r| matches!(r, SearchRow::Hit(..)))
        })
    }

    pub fn open_row(&self, row: usize, new_tab: bool) -> Option<Command> {
        Some(match self.rows.get(row)? {
            SearchRow::File(g) => Command::OpenPath {
                path: self.groups[*g].path.to_path_buf(),
                new_tab,
                line: None,
            },
            SearchRow::Hit(g, h) => {
                let hit = &self.groups[*g].hits[*h];
                Command::OpenHit {
                    path: self.groups[*g].path.to_path_buf(),
                    new_tab,
                    line: hit.line,
                    col: hit.col,
                    text: hit.matched().to_string(),
                }
            }
        })
    }

    pub fn status_text(&self) -> String {
        if self.query.is_empty() {
            tr("Type to search all notes").into()
        } else if let Some(e) = &self.error {
            e.clone()
        } else if self.pending_since.is_some() {
            "...".into()
        } else if self.pending_after_scan {
            tr("indexing workspace...").into()
        } else if self.total == 0 && (self.finished || self.again) {
            fill(tr("No results for '{query}'"), &[("query", &self.query)]) + &self.left_out_text()
        } else {
            let mut s = fill(
                tr("{hits} in {files}"),
                &[
                    ("hits", &trn("{n} hit", "{n} hits", self.total)),
                    ("files", &trn("{n} file", "{n} files", self.groups.len())),
                ],
            );
            if self.total >= self.limit() {
                s.push_str(&fill(
                    tr(" (limit of {n} reached)"),
                    &[("n", &self.limit().to_string())],
                ));
            }
            if !self.finished && !self.again {
                s.push_str(tr(", searching..."));
            }
            s + &self.left_out_text()
        }
    }

    fn left_out_text(&self) -> String {
        match self.left_out {
            0 => String::new(),
            n => trn(
                " ({n} online-only file not searched)",
                " ({n} online-only files not searched)",
                n,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn vault() -> tempfile::TempDir {
        let d = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(d.path().join("sub")).expect("mkdir");
        std::fs::write(d.path().join("b.md"), "alpha\nbeta alpha\n").expect("write");
        std::fs::write(d.path().join("sub").join("a.md"), "Alpha one\n").expect("write");
        std::fs::write(d.path().join("none.md"), "nothing\n").expect("write");
        d
    }

    fn run(m: &mut SearchModel, d: &tempfile::TempDir) {
        let paths = vec![
            d.path().join("b.md"),
            d.path().join("sub").join("a.md"),
            d.path().join("none.md"),
        ];
        m.start_with(paths.into(), Default::default(), Arc::new(|| {}));
        let roots = vec![d.path().to_path_buf()];
        let t0 = Instant::now();
        while !m.finished && t0.elapsed() < Duration::from_secs(10) {
            m.poll(&roots);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(m.finished, "search finished");
    }

    #[test]
    fn groups_rows_and_open_commands() {
        let d = vault();
        let mut m = SearchModel {
            query: "alpha".into(),
            case_sensitive: true,
            ..Default::default()
        };
        run(&mut m, &d);
        assert_eq!(
            m.counts(),
            (2, 1),
            "case sensitive: only b.md matches lowercase"
        );
        let mut m = SearchModel {
            query: "alpha".into(),
            ..Default::default()
        };
        run(&mut m, &d);
        assert_eq!(m.counts(), (3, 2));
        assert_eq!(
            m.rows(),
            &[
                SearchRow::File(0),
                SearchRow::Hit(0, 0),
                SearchRow::Hit(0, 1),
                SearchRow::File(1),
                SearchRow::Hit(1, 0)
            ]
        );
        assert_eq!(m.group(0).name, "b.md");
        assert_eq!(m.group(1).dir, "sub");
        assert_eq!(m.status_text(), "3 hits in 2 files");
        match m.open_row(2, true) {
            Some(Command::OpenHit {
                path,
                new_tab,
                line,
                col,
                text,
            }) => {
                assert_eq!(path, d.path().join("b.md"));
                assert!(new_tab);
                assert_eq!((line, col, text.as_str()), (1, 5, "alpha"));
            }
            other => panic!("unexpected {other:?}"),
        }
        match m.open_row(3, false) {
            Some(Command::OpenPath { line, .. }) => assert_eq!(line, None),
            other => panic!("unexpected {other:?}"),
        }
        assert!(m.open_row(99, false).is_none());
    }

    #[test]
    fn typing_on_searches_only_the_files_that_had_hits() {
        let d = vault();
        let done = || {
            let mut m = SearchModel {
                query: "alp".into(),
                ..Default::default()
            };
            run(&mut m, &d);
            m.seen = Some((1, 1));
            m.query = "alpha o".into();
            m
        };
        let now = Some((1, 1));
        let files = done().files_to_narrow(now).expect("narrowed");
        assert_eq!(files.len(), 2, "none.md is left out");
        let full = |what: &str, change: fn(&mut SearchModel)| {
            let mut m = done();
            change(&mut m);
            assert!(m.files_to_narrow(now).is_none(), "{what}");
        };
        full("another text", |m| m.query = "beta".into());
        full("a shorter text", |m| m.query = "al".into());
        full("a pattern", |m| m.regex = true);
        full("after a pattern", |m| m.searched.regex = true);
        full("whole words", |m| m.whole_word = true);
        full("after whole words", |m| m.searched.whole_word = true);
        full("case", |m| m.case_sensitive = true);
        full("not finished", |m| m.finished = false);
        full("not all hits", |m| m.max_hits = Some(m.total));
        full("a scan ran", |m| m.after_scan = true);
        full("failed", |m| m.error = Some("x".into()));
        full("a file changed", |m| m.seen = Some((2, 1)));
        full("a note was typed in", |m| m.seen = Some((1, 2)));
        assert!(done().files_to_narrow(None).is_none(), "index is busy");
    }

    #[test]
    fn typing_on_finds_the_same_as_a_new_search() {
        let (_d, state) = crate::test_support::state_with(&[
            ("a.md", "Note ONE\nnote two"),
            ("b.md", "a noTe one"),
            ("c.md", "one only"),
        ]);
        let search = |m: &mut SearchModel, q: &str| {
            m.query = q.into();
            let t = Instant::now();
            m.query_edited(t);
            m.schedule(&state, false, t + DEBOUNCE);
            while !m.status_finished() {
                m.poll(&state.workspace.roots);
                std::thread::sleep(Duration::from_millis(1));
                assert!(t.elapsed() < Duration::from_secs(20));
            }
            let hits = m.groups.iter().map(|g| (g.name.clone(), g.hits.len()));
            hits.collect::<Vec<_>>()
        };
        let mut typed = SearchModel::default();
        assert_eq!(search(&mut typed, "note").len(), 2);
        let narrowed = search(&mut typed, "note one");
        assert_eq!(narrowed, search(&mut SearchModel::default(), "note one"));
        assert_eq!(narrowed.len(), 2);
        assert_eq!(search(&mut typed, "one").len(), 3, "less text: all files");
    }

    #[test]
    #[ignore = "perf measurement"]
    fn typing_on_in_5000_notes() {
        let body = "Some words of an ordinary note about topics.\n".repeat(40);
        let files: Vec<_> = (0..5000)
            .map(|i| {
                let found = if i % 100 == 0 { "a needle here\n" } else { "" };
                (format!("d{:02}/S{i}.md", i % 50), format!("{body}{found}"))
            })
            .collect();
        let files: Vec<_> = files.iter().map(|(a, b)| (&**a, &**b)).collect();
        let (_d, state) = crate::test_support::state_with(&files);
        let step = |m: &mut SearchModel, q: &str| {
            let t = Instant::now();
            m.query = q.into();
            m.query_edited(t);
            m.schedule(&state, false, t + DEBOUNCE);
            while !m.status_finished() {
                m.poll(&state.workspace.roots);
                std::thread::sleep(Duration::from_micros(200));
            }
            t.elapsed().as_secs_f64() * 1e3
        };
        let mut best = [f64::MAX; 3];
        for _ in 0..10 {
            let mut m = SearchModel::default();
            let first = step(&mut m, "needle");
            let on = step(&mut m, "needle h");
            let new = step(&mut SearchModel::default(), "needle h");
            for (b, t) in best.iter_mut().zip([first, on, new]) {
                *b = b.min(t);
            }
        }
        println!(
            "PERF search 5000 notes ms: first {:.1}, typed on {:.1}, same text from scratch {:.1}",
            best[0], best[1], best[2]
        );
    }

    #[test]
    fn selection_skips_headers() {
        let d = vault();
        let mut m = SearchModel {
            query: "alpha".into(),
            ..Default::default()
        };
        run(&mut m, &d);
        assert_eq!(m.enter_row(), Some(1));
        assert_eq!(m.selected(), Some(1), "first hit preselected");
        assert_eq!(m.step_sel(1), Some(2));
        assert_eq!(m.step_sel(1), Some(4));
        assert_eq!(m.step_sel(1), Some(4), "stays on the last hit");
        assert_eq!(m.step_sel(-1), Some(2));
        m.set_selected(Some(3));
        assert_eq!(m.step_sel(1), Some(1), "from a header: first hit");
        m.set_selected(Some(3));
        assert_eq!(m.step_sel(-1), Some(4), "from a header: last hit");
        assert_eq!(m.selected(), Some(4));
    }

    #[test]
    fn regex_search_and_inline_error() {
        let d = vault();
        let mut m = SearchModel {
            query: "^al.*a$".into(),
            regex: true,
            ..Default::default()
        };
        run(&mut m, &d);
        assert_eq!(m.counts(), (1, 1), "only the whole line 'alpha'");
        assert_eq!(m.error(), None);
        let mut m = SearchModel {
            query: "alpha|one".into(),
            regex: true,
            case_sensitive: true,
            ..Default::default()
        };
        run(&mut m, &d);
        assert_eq!(m.counts(), (3, 2));
        let mut m = SearchModel {
            query: "(alpha".into(),
            regex: true,
            ..Default::default()
        };
        run(&mut m, &d);
        assert_eq!(m.counts(), (0, 0));
        let e = m.error().expect("error").to_string();
        assert!(m.status_text().contains(&e), "{}", m.status_text());
        m.regex = false;
        run(&mut m, &d);
        assert_eq!(m.error(), None, "plain text: no error");
    }

    #[test]
    fn no_results_status() {
        let d = vault();
        let mut m = SearchModel {
            query: "zzz".into(),
            ..Default::default()
        };
        run(&mut m, &d);
        assert_eq!(m.status_text(), "No results for 'zzz'");
        assert_eq!(m.selected(), None);
    }

    #[cfg(windows)]
    #[test]
    fn online_only_files_are_named_in_the_status() {
        use std::io::Write;
        use std::os::windows::fs::OpenOptionsExt;
        let d = vault();
        let offline = d.path().join("b.md");
        std::fs::remove_file(&offline).expect("remove");
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .attributes(0x1000)
            .open(&offline)
            .expect("create");
        f.write_all(b"alpha\n").expect("write");
        drop(f);
        let mut m = SearchModel {
            query: "alpha".into(),
            ..Default::default()
        };
        run(&mut m, &d);
        assert_eq!(m.counts(), (1, 1));
        assert_eq!(
            m.status_text(),
            "1 hit in 1 file (1 online-only file not searched)"
        );
        m.query = "zzz".into();
        run(&mut m, &d);
        assert_eq!(
            m.status_text(),
            "No results for 'zzz' (1 online-only file not searched)"
        );
    }

    #[test]
    fn query_edit_debounce_and_status() {
        let mut m = SearchModel::default();
        assert_eq!(m.status_text(), "Type to search all notes");
        m.query = "x".into();
        let t0 = Instant::now();
        m.query_edited(t0);
        assert!(m.is_pending());
        assert_eq!(m.status_text(), "...");
        assert!(!m.status_finished());
        m.query.clear();
        m.query_edited(t0);
        assert!(!m.is_pending());
        assert_eq!(m.counts(), (0, 0));
        assert_eq!(m.status_text(), "Type to search all notes");
    }

    #[test]
    fn hit_text_trims_and_checks_boundaries() {
        let mk = |t: &str, r: std::ops::Range<u32>| SearchHit {
            path: Arc::from(Path::new("")),
            line: 0,
            col: 0,
            line_text: t.into(),
            match_range: r,
        };
        let h = mk("   foo bar", 7..10);
        let t = hit_text(&h);
        assert_eq!(t.text, "foo bar");
        assert_eq!(t.matched, Some((4, 7)));
        let h = mk("\u{e9}x", 1..2);
        assert_eq!(hit_text(&h).matched, None, "inside a multi-byte char");
    }

    #[test]
    fn start_is_non_blocking_and_waits_for_initial_scan() {
        let (d, mut state) = crate::test_support::state_with(&[
            ("a.md", "alpha needle\n"),
            ("b.md", "needle two\n"),
        ]);
        let roots = state.workspace.roots.clone();

        let ix_arc = state.indexer.index();
        let write_guard = ix_arc.write();
        let mut m = SearchModel {
            query: "needle".into(),
            ..Default::default()
        };
        m.start(&state);
        assert_eq!(m.status_text(), "indexing workspace...");
        assert!(!m.status_finished());
        m.poll(&roots);
        assert_eq!(m.status_text(), "indexing workspace...");
        drop(write_guard);

        let t0 = Instant::now();
        while !m.status_finished() && t0.elapsed() < Duration::from_secs(10) {
            m.poll(&roots);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(m.status_finished());
        assert_eq!(m.counts(), (2, 2));

        let big_dir = d.path().join("big_ws");
        std::fs::create_dir_all(&big_dir).expect("mkdir");
        let chunk = format!(
            "# Note\ntarget_token\n{}",
            "alpha [[other]] #tag\n".repeat(40_000)
        );
        for i in 0..4 {
            std::fs::write(big_dir.join(format!("big{i}.md")), &chunk).expect("write");
        }
        state.indexer =
            iron_sheets_core::index::Indexer::spawn(vec![big_dir.clone()], None, Arc::new(|| {}));
        let mut m2 = SearchModel {
            query: "target_token".into(),
            ..Default::default()
        };
        m2.start(&state);
        if m2.pending_after_scan {
            assert_eq!(m2.status_text(), "indexing workspace...");
            assert!(!m2.status_finished());
        }
        let t1 = Instant::now();
        while !m2.status_finished() && t1.elapsed() < Duration::from_secs(15) {
            m2.poll(std::slice::from_ref(&big_dir));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(m2.status_finished());
        assert_eq!(m2.counts(), (4, 4));
    }

    #[test]
    fn rows_never_reorder_while_streaming() {
        let d = tempfile::tempdir().expect("tempdir");
        let mut paths = Vec::new();
        for i in 0..2000 {
            let sub = d.path().join(format!("d{}", i % 7));
            std::fs::create_dir_all(&sub).expect("mkdir");
            let p = sub.join(format!("n{i:04}.md"));
            std::fs::write(&p, format!("line\nneedle {i}\n")).expect("write");
            paths.push(p);
        }
        paths.reverse();
        let mut m = SearchModel {
            query: "needle".into(),
            ..Default::default()
        };
        let t0 = Instant::now();
        m.start_with(paths.into(), Default::default(), Arc::new(|| {}));
        let roots = vec![d.path().to_path_buf()];
        let (mut first_hit, mut reorders) = (None, 0);
        let mut shown: Vec<Arc<Path>> = Vec::new();
        while !m.finished && t0.elapsed() < Duration::from_secs(20) {
            m.poll(&roots);
            if first_hit.is_none() && m.counts().0 > 0 {
                first_hit = Some(t0.elapsed());
            }
            let now: Vec<Arc<Path>> = (0..m.groups.len())
                .map(|g| m.group(g).path.clone())
                .collect();
            let kept: Vec<&Arc<Path>> = now.iter().filter(|p| shown.contains(p)).collect();
            if !kept.iter().copied().eq(shown.iter()) {
                reorders += 1;
            }
            shown = now;
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(m.finished);
        eprintln!("time to first hit {first_hit:?}, polls with reordered rows: {reorders}");
        assert_eq!(m.counts(), (2000, 2000));
        assert_eq!(reorders, 0);
        let keys: Vec<_> = (0..m.groups.len())
            .map(|g| (m.group(g).dir.clone(), m.group(g).name.clone()))
            .collect();
        assert!(
            keys.windows(2).all(|w| w[0] <= w[1]),
            "final order is sorted"
        );
    }

    #[test]
    #[ignore]
    fn bench_start_with_ten_dirty_1mb_notes() {
        let files: Vec<(String, String)> = (0..10)
            .map(|i| (format!("n{i}.md"), String::new()))
            .collect();
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let (_d, mut state) = crate::test_support::state_with(&refs);
        let big = "lorem ipsum dolor sit amet\n".repeat(40_000);
        for (name, _) in &files {
            let p = state.vault_path(name);
            state.docs.open(&p).expect("open");
            assert!(state.docs.get_mut(&p).expect("doc").apply_edit(0..0, &big));
        }
        let mut m = SearchModel {
            query: "needle".into(),
            ..Default::default()
        };
        let mut times = Vec::new();
        for _ in 0..5 {
            let t0 = Instant::now();
            m.start(&state);
            times.push(t0.elapsed().as_secs_f64() * 1e3);
        }
        eprintln!(
            "search start, 10 dirty 1 MB notes: first {:.3} ms, repeats {:?} ms",
            times[0],
            &times[1..]
        );
    }

    #[test]
    fn unsaved_edit_is_found_and_stale_disk_text_is_not() {
        let (_d, mut state) = crate::test_support::state_with(&[
            ("a.md", "old text\nneedle on disk\n"),
            ("b.md", "needle b\n"),
        ]);
        let roots = state.workspace.roots.clone();
        let a = state.vault_path("a.md");
        state.docs.open(&a).expect("open");
        assert!(
            state
                .docs
                .get_mut(&a)
                .expect("doc")
                .apply_edit(0..0, "intro\nneedle fresh\n")
        );
        let mut m = SearchModel {
            query: "needle".into(),
            ..Default::default()
        };
        m.start(&state);
        let t0 = Instant::now();
        while !m.status_finished() && t0.elapsed() < Duration::from_secs(10) {
            m.poll(&roots);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            m.counts(),
            (3, 2),
            "two hits in the buffer of a.md, one in b.md"
        );
        let lines: Vec<u32> = m.group(0).hits.iter().map(|h| h.line).collect();
        assert_eq!(
            lines,
            vec![1, 3],
            "line numbers of the buffer, not of the file"
        );
    }
}
