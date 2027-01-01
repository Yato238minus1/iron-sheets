use crate::editor::selection::Selections;
use crate::scrollsync::PaneScroll;
use iron_sheets_core::config::ViewMode;
pub use iron_sheets_core::workspace::{ClosedTab, Spot};
use std::ops::Range;
use std::path::{Path, PathBuf};

#[cfg(feature = "pdf-view")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfTarget {
    pub page: Option<usize>,
    pub selection: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Web {
    pub url: String,
    pub title: String,
}

#[derive(Debug)]
pub struct Tab {
    pub id: u64,
    pub path: PathBuf,
    pub view: ViewMode,
    pub history: Vec<PathBuf>,
    hist_state: HistState,
    pub hist_pos: usize,
    pub nav_gen: u64,
    pub split_ratio: f32,
    pub editor_scroll: PaneScroll,
    pub preview_scroll: PaneScroll,
    pub resync: bool,
    pub pending_cursor: Option<Range<usize>>,
    pub pending_line: Option<u32>,
    pub pending_hit: Option<(u32, String)>,
    pub pending_block: Option<String>,
    pub hit: Option<HitMark>,
    #[cfg(feature = "pdf-view")]
    pub pending_pdf: Option<PdfTarget>,
    pub replaced: Option<(PathBuf, ViewMode)>,
    pub replaced_hist: Option<(usize, PathBuf, ViewMode)>,
    pub load_error: Option<String>,
    pub cursor: Option<Range<usize>>,
    pub sel: Selections,
    pub composition: Option<crate::editor::ime::Composition>,
    pub sel_version: u64,
    pub web: Option<Web>,
    pub term: Option<PathBuf>,
    pub pane: Option<String>,
    pub split_modes: (ViewMode, ViewMode),
    pub split_lines: (Option<f32>, Option<f32>),
    pub split_shown: (bool, bool),
    pub restore: Option<Restore>,
    pub pdf: Option<iron_sheets_core::workspace::PdfView>,
    pub image: Option<iron_sheets_core::workspace::ImageView>,
    pub seed: u64,
    pub heading_jump: Option<(u64, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Restore {
    pub editor: Option<f32>,
    pub preview: Option<f32>,
    pub frames: u16,
    pub fresh: bool,
}

pub const RESTORE_FRAMES: u16 = 120;

#[derive(Debug, Clone, PartialEq)]
pub struct HitMark {
    pub range: Range<usize>,
    pub caret: Range<usize>,
    pub version: u64,
    pub since: Option<f64>,
}

pub fn hit_range(text: &str, line: u32, col: u32, want: &str) -> Range<usize> {
    let ls = crate::command::nth_line_start(text, line);
    let le = text[ls..].find('\n').map_or(text.len(), |i| ls + i);
    let s = text[ls..le]
        .char_indices()
        .nth(col as usize)
        .map_or(le, |(i, _)| ls + i);
    let r = s..crate::editor::floor_boundary(text, (s + want.len()).min(le));
    if text[r.clone()] == *want {
        return r;
    }
    nearest(text, line, col, want).map_or(r, |s| s..s + want.len())
}

fn nearest(text: &str, line: u32, col: u32, want: &str) -> Option<usize> {
    let (mut from, mut l, mut c) = (0, 0u32, 0u32);
    text.match_indices(want)
        .map(|(at, _)| {
            for ch in text[from..at].chars() {
                (l, c) = if ch == '\n' { (l + 1, 0) } else { (l, c + 1) };
            }
            from = at;
            ((l != line && c != col, l.abs_diff(line)), at)
        })
        .min()
        .map(|(_, at)| at)
}

fn seed_for(id: u64) -> u64 {
    static SALT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let salt = SALT.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64)
    });
    mix(id ^ salt)
}

pub fn pick(seed: u64, domain: u64, len: usize) -> Option<usize> {
    (len > 0).then(|| (mix(seed ^ domain) % len as u64) as usize)
}

pub fn choose<T>(list: &[T], fixed: impl Fn(&T) -> bool, seed: u64, domain: u64) -> Option<usize> {
    list.iter()
        .position(fixed)
        .or_else(|| pick(seed, domain, list.len()))
}

fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl Tab {
    pub fn new(id: u64, path: PathBuf) -> Tab {
        Tab {
            id,
            history: if path.as_os_str().is_empty() {
                Vec::new()
            } else {
                vec![path.clone()]
            },
            hist_state: if path.as_os_str().is_empty() {
                Vec::new()
            } else {
                vec![None]
            },
            path,
            view: ViewMode::Split,
            hist_pos: 0,
            nav_gen: 0,
            split_ratio: 0.5,
            split_modes: (ViewMode::Source, ViewMode::Preview),
            split_lines: (None, None),
            split_shown: (true, true),
            editor_scroll: PaneScroll::default(),
            preview_scroll: PaneScroll::default(),
            resync: false,
            pending_cursor: None,
            pending_line: None,
            pending_hit: None,
            pending_block: None,
            hit: None,
            #[cfg(feature = "pdf-view")]
            pending_pdf: None,
            replaced: None,
            replaced_hist: None,
            load_error: None,
            cursor: None,
            sel: Selections::caret(0),
            composition: None,
            sel_version: 0,
            web: None,
            term: None,
            pane: None,
            restore: None,
            pdf: None,
            image: None,
            seed: seed_for(id),
            heading_jump: None,
        }
    }

    pub fn record_heading_jump(&mut self, line: usize) {
        static NEXT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let seq = NEXT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.heading_jump = Some((seq, line));
    }

    pub fn pick(&self, domain: u64, len: usize) -> Option<usize> {
        pick(self.seed, domain, len)
    }

    pub fn live_hit(&mut self, version: u64) -> Option<&mut HitMark> {
        let keep = self.hit.as_ref().is_some_and(|h| {
            h.version == version
                && match &self.pending_cursor {
                    Some(p) => *p == h.caret,
                    None => self.sel.primary_range() == h.caret,
                }
        });
        if !keep {
            self.hit = None;
        }
        self.hit.as_mut()
    }

    pub fn set_sel(&mut self, sel: Selections) {
        self.cursor = Some(sel.primary_range());
        self.sel = sel;
    }

    pub fn follow(&mut self, doc: &crate::docs::Doc) {
        if self.sel_version == doc.version
            || self
                .cursor
                .as_ref()
                .is_some_and(|c| *c != self.sel.primary_range())
        {
            return;
        }
        if self.sel_version != 0 {
            let clamp = |b: usize| crate::editor::floor_boundary(&doc.text, b).min(doc.text.len());
            let sel = doc
                .map_selections(self.sel_version, &self.sel)
                .unwrap_or_else(|| {
                    Selections::new(
                        self.sel
                            .ranges()
                            .iter()
                            .map(|s| {
                                crate::editor::selection::Sel::new(clamp(s.anchor), clamp(s.head))
                            })
                            .collect(),
                        self.sel.primary_index(),
                    )
                });
            if let Some(c) = self.composition.as_mut() {
                c.at = doc
                    .map_selections(self.sel_version, &Selections::caret(c.at))
                    .map_or_else(|| clamp(c.at), |s| s.primary().head);
            }
            self.set_sel(sel);
        }
        self.sel_version = doc.version;
    }

    pub fn is_empty(&self) -> bool {
        self.path.as_os_str().is_empty()
    }

    pub fn is_blank(&self) -> bool {
        self.is_empty() && self.web.is_none() && self.term.is_none() && self.pane.is_none()
    }

    pub fn reset_panes(&mut self) {
        self.nav_gen += 1;
        self.editor_scroll = PaneScroll::default();
        self.preview_scroll = PaneScroll::default();
        self.split_lines = (None, None);
        self.pending_cursor = None;
        self.pending_line = None;
        self.pending_hit = None;
        self.hit = None;
        #[cfg(feature = "pdf-view")]
        {
            self.pending_pdf = None;
        }
        self.replaced = None;
        self.replaced_hist = None;
        self.load_error = None;
        self.cursor = None;
        self.sel = Selections::caret(0);
        self.composition = None;
        self.restore = None;
        self.pdf = None;
        self.image = None;
    }

    pub fn spot(&self) -> Spot {
        let line = |p: &PaneScroll| {
            let y = p.force.unwrap_or(p.offset);
            (!p.map.is_empty()).then(|| p.map.line_for_y(y))
        };
        Spot {
            cursor: self
                .cursor
                .as_ref()
                .or(self.pending_cursor.as_ref())
                .map_or(0, |c| c.start),
            editor: self
                .editor_scroll
                .force
                .filter(|_| self.editor_scroll.offset == 0.0)
                .unwrap_or(self.editor_scroll.offset),
            editor_line: line(&self.editor_scroll).or(self.restore.and_then(|r| r.editor)),
            preview_line: line(&self.preview_scroll).or(self.restore.and_then(|r| r.preview)),
            view: self.view,
        }
    }

    pub fn apply_spot(&mut self, s: Spot) {
        self.pending_cursor = Some(s.cursor..s.cursor);
        self.editor_scroll.force = Some(s.editor);
        self.restore = Some(Restore {
            editor: s.editor_line,
            preview: s.preview_line,
            frames: RESTORE_FRAMES,
            fresh: true,
        });
    }

    pub fn drop_restore(&mut self) {
        self.restore = None;
        self.editor_scroll.force = None;
        self.preview_scroll.force = None;
    }

    pub fn record_current_history_state(&mut self) -> Option<Spot> {
        if self.history.is_empty() || self.is_empty() {
            return None;
        }
        if self.hist_state.len() < self.history.len() {
            self.hist_state.resize(self.history.len(), None);
        }
        let spot = self.spot();
        if let Some(e) = self.hist_state.get_mut(self.hist_pos) {
            *e = Some(spot);
        }
        Some(spot)
    }

    pub fn set_history(&mut self, history: Vec<PathBuf>, mut hist_state: HistState, pos: usize) {
        if history.get(pos) != Some(&self.path) {
            return;
        }
        hist_state.resize(history.len(), None);
        hist_state[pos] = self
            .hist_state
            .first()
            .copied()
            .flatten()
            .or(hist_state[pos]);
        (self.history, self.hist_state, self.hist_pos) = (history, hist_state, pos);
    }

    pub fn stored_history(&self) -> (Vec<PathBuf>, HistState, usize) {
        if self.history.len() < 2 {
            return Default::default();
        }
        stored_history(&self.history, &self.hist_state, self.hist_pos)
    }

    pub fn restore_history_entry(&mut self, pos: usize, path: PathBuf, view: ViewMode) {
        self.hist_pos = pos.min(self.history.len().saturating_sub(1));
        self.path = path;
        self.view = view;
        self.reset_panes();
        if let Some(s) = self.hist_state.get(self.hist_pos).copied().flatten() {
            self.apply_spot(s);
        }
    }

    pub fn pop_replaced_history(&mut self) {
        self.history.pop();
        self.hist_state.truncate(self.history.len());
        self.hist_pos = self.history.len().saturating_sub(1);
    }

    pub fn can_back(&self) -> bool {
        self.hist_pos > 0
    }

    pub fn can_forward(&self) -> bool {
        self.hist_pos + 1 < self.history.len()
    }
}

pub const RECENT_MAX: usize = 50;
pub const SPOTS_MAX: usize = 2000;
const STORED_HISTORY: usize = 30;

pub type HistState = Vec<Option<Spot>>;

fn stored_history(
    history: &[PathBuf],
    spots: &[Option<Spot>],
    pos: usize,
) -> (Vec<PathBuf>, HistState, usize) {
    let end = history.len().min(pos + STORED_HISTORY / 2 + 1);
    let from = end.saturating_sub(STORED_HISTORY);
    let spots = spots.iter().take(end).skip(from).copied().collect();
    (history[from..end].to_vec(), spots, pos.saturating_sub(from))
}

pub fn stored_closed(c: &ClosedTab) -> ClosedTab {
    let (history, spots, hist_pos) = stored_history(&c.history, &c.spots, c.hist_pos);
    ClosedTab {
        path: c.path.clone(),
        history,
        spots,
        hist_pos,
    }
}

#[derive(Default)]
pub struct Tabs {
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    pub closed: Vec<ClosedTab>,
    pub recent: Vec<PathBuf>,
    pub untitled_dir: PathBuf,
    pub spots: rustc_hash::FxHashMap<PathBuf, Spot>,
    next_id: u64,
}

pub struct Opened {
    pub index: usize,
    pub released: Option<PathBuf>,
    pub created: bool,
}

impl Tabs {
    pub fn mark_hit(&mut self, i: usize, range: Range<usize>, caret: Range<usize>, version: u64) {
        for t in &mut self.tabs {
            t.hit = None;
            t.pending_hit = None;
        }
        if let Some(t) = self.tabs.get_mut(i) {
            t.pending_cursor = Some(caret.clone());
            t.hit = Some(HitMark {
                range,
                caret,
                version,
                since: None,
            });
        }
    }

    pub fn new(untitled_dir: PathBuf) -> Tabs {
        Tabs {
            untitled_dir,
            ..Default::default()
        }
    }

    pub(crate) fn emptied(&self) -> Tabs {
        Tabs {
            next_id: self.next_id,
            ..Tabs::new(self.untitled_dir.clone())
        }
    }

    pub fn visits(&self, path: &Path) -> bool {
        self.tabs
            .iter()
            .any(|t| t.path == path || t.history.iter().any(|h| h == path))
    }

    pub fn is_untitled(&self, path: &Path) -> bool {
        iron_sheets_core::untitled::number_of(&self.untitled_dir, path).is_some()
    }

    pub fn remember(&mut self, i: usize) -> Option<Spot> {
        let t = self.tabs.get_mut(i)?;
        let spot = t.record_current_history_state()?;
        if self.spots.len() >= SPOTS_MAX && !self.spots.contains_key(&t.path) {
            self.spots.clear();
        }
        self.spots.insert(t.path.clone(), spot);
        Some(spot)
    }

    pub fn recall(&mut self, i: usize) {
        if let Some(t) = self.tabs.get_mut(i)
            && let Some(s) = self.spots.get(&t.path)
        {
            t.apply_spot(*s);
        }
    }

    pub fn find(&self, path: &Path) -> Option<usize> {
        self.tabs.iter().position(|t| t.path == path)
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|i| self.tabs.get(i))
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.active.and_then(|i| self.tabs.get_mut(i))
    }

    pub fn active_path(&self) -> Option<&Path> {
        self.active_tab()
            .filter(|t| !t.is_empty())
            .map(|t| t.path.as_path())
    }

    pub fn new_empty(&mut self) -> usize {
        let i = self.push_tab(PathBuf::new(), ViewMode::Split, false);
        self.active = Some(i);
        i
    }

    pub fn blank(&mut self, i: usize) {
        if let Some(t) = self.tabs.get_mut(i) {
            *t = Tab::new(t.id, PathBuf::new());
        }
    }

    pub fn ensure_one(&mut self) -> bool {
        if self.tabs.is_empty() {
            self.new_empty();
            true
        } else {
            false
        }
    }

    pub fn active_is_empty(&self) -> bool {
        self.active_tab().is_some_and(Tab::is_blank)
    }

    pub fn open_web(&mut self, url: &str, new_tab: bool) -> usize {
        let i = match self.active.filter(|&a| a < self.tabs.len()) {
            Some(a) if self.tabs[a].is_blank() || (!new_tab && self.tabs[a].web.is_some()) => a,
            _ => self.push_tab(PathBuf::new(), ViewMode::Split, false),
        };
        self.tabs[i].web.get_or_insert_with(Web::default).url = url.to_string();
        self.active = Some(i);
        i
    }

    pub fn new_untitled(&mut self, path: PathBuf, view: ViewMode) -> usize {
        let i = self.push_tab(path, view, false);
        self.active = Some(i);
        i
    }

    pub fn is_open(&self, path: &Path) -> bool {
        self.tabs.iter().any(|t| t.path == path)
    }

    pub fn next_seed(&self) -> u64 {
        seed_for(self.next_id + 1)
    }

    pub fn push_tab(&mut self, path: PathBuf, view: ViewMode, at_end: bool) -> usize {
        self.next_id += 1;
        let mut t = Tab::new(self.next_id, path);
        t.view = view;
        let at = match self.active {
            Some(a) if !at_end && a < self.tabs.len() => a + 1,
            _ => self.tabs.len(),
        };
        self.tabs.insert(at, t);
        if let Some(a) = self.active.as_mut() {
            if *a >= at {
                *a += 1;
            }
        }
        at
    }

    pub fn open(
        &mut self,
        path: &Path,
        new_tab: bool,
        can_replace: bool,
        view: ViewMode,
    ) -> Opened {
        self.open_ex(path, new_tab, can_replace, view, false)
    }

    pub fn open_ex(
        &mut self,
        path: &Path,
        new_tab: bool,
        can_replace: bool,
        view: ViewMode,
        take_over: bool,
    ) -> Opened {
        if let Some(i) = self.find(path) {
            self.active = Some(i);
            return Opened {
                index: i,
                released: None,
                created: false,
            };
        }
        match self.active {
            Some(a) if a < self.tabs.len() && self.tabs[a].is_blank() => {
                let t = &mut self.tabs[a];
                t.path = path.to_path_buf();
                if t.history.is_empty() {
                    t.history.push(PathBuf::new());
                }
                t.history.truncate(t.hist_pos + 1);
                t.hist_state.resize(t.hist_pos + 1, None);
                t.history.push(path.to_path_buf());
                t.hist_state.push(None);
                t.hist_pos = t.history.len() - 1;
                t.view = view;
                t.reset_panes();
                self.recall(a);
                Opened {
                    index: a,
                    released: None,
                    created: false,
                }
            }
            Some(a) if take_over && a < self.tabs.len() => {
                let t = &mut self.tabs[a];
                let old = std::mem::replace(&mut t.path, path.to_path_buf());
                t.history = vec![path.to_path_buf()];
                t.hist_state = vec![None];
                t.hist_pos = 0;
                t.view = view;
                t.reset_panes();
                self.recall(a);
                Opened {
                    index: a,
                    released: Some(old),
                    created: false,
                }
            }
            Some(a)
                if !new_tab
                    && can_replace
                    && a < self.tabs.len()
                    && self.tabs[a].web.is_none()
                    && self.tabs[a].term.is_none()
                    && self.tabs[a].pane.is_none() =>
            {
                self.remember(a);
                let t = &mut self.tabs[a];
                let old = std::mem::replace(&mut t.path, path.to_path_buf());
                t.history.truncate(t.hist_pos + 1);
                t.hist_state.truncate(t.hist_pos + 1);
                t.history.push(path.to_path_buf());
                t.hist_state.push(None);
                t.hist_pos = t.history.len() - 1;
                t.view = view;
                t.reset_panes();
                self.recall(a);
                Opened {
                    index: a,
                    released: Some(old),
                    created: false,
                }
            }
            _ => {
                let i = self.push_tab(path.to_path_buf(), view, false);
                self.active = Some(i);
                self.recall(i);
                Opened {
                    index: i,
                    released: None,
                    created: true,
                }
            }
        }
    }

    pub fn go_history(&mut self, back: bool) -> Option<(usize, PathBuf, PathBuf)> {
        let a = self.active?;
        let t = self.tabs.get(a)?;
        let pos = if back {
            t.hist_pos.checked_sub(1)?
        } else {
            (t.hist_pos + 1 < t.history.len()).then_some(t.hist_pos + 1)?
        };
        self.remember(a);
        let t = &mut self.tabs[a];
        t.hist_pos = pos;
        let new = t.history[pos].clone();
        let old = std::mem::replace(&mut t.path, new.clone());
        t.reset_panes();
        match t.hist_state.get(pos).copied().flatten() {
            Some(s) => {
                t.apply_spot(s);
                t.view = s.view;
            }
            None => self.recall(a),
        }
        Some((a, old, new))
    }

    pub(crate) fn as_closed(&mut self, i: usize) -> ClosedTab {
        self.remember(i);
        let t = &self.tabs[i];
        ClosedTab {
            path: t.path.clone(),
            history: t.history.clone(),
            spots: t.hist_state.clone(),
            hist_pos: t.hist_pos,
        }
    }

    pub(crate) fn put_back(&mut self, id: u64, at: usize, view: ViewMode, c: ClosedTab) {
        let only = self.tabs.len() == 1;
        let free = |t: &Tab| t.is_blank() && (only || t.id == id);
        let i = self.tabs.iter().position(free).unwrap_or_else(|| {
            let end = self.push_tab(PathBuf::new(), view, true);
            self.move_tab(end, at.min(end));
            at.min(end)
        });
        let mut t = Tab::new(self.tabs[i].id, c.path.clone());
        t.set_history(c.history, c.spots, c.hist_pos);
        t.restore_history_entry(t.hist_pos, c.path, view);
        self.tabs[i] = t;
    }

    pub fn close(&mut self, i: usize) -> Option<PathBuf> {
        if i >= self.tabs.len() {
            return None;
        }
        let c = self.as_closed(i);
        let t = self.tabs.remove(i);
        if !t.is_empty() && !self.is_untitled(&t.path) {
            self.closed.push(c);
            if self.closed.len() > 30 {
                self.closed.remove(0);
            }
        }
        self.active = match self.active {
            _ if self.tabs.is_empty() => None,
            Some(a) if a > i => Some(a - 1),
            Some(a) if a == i => Some(i.min(self.tabs.len() - 1)),
            other => other,
        };
        Some(t.path)
    }

    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let active_id = self.active_tab().map(|t| t.id);
        let t = self.tabs.remove(from);
        self.tabs.insert(to, t);
        if let Some(id) = active_id {
            self.active = self.tabs.iter().position(|t| t.id == id);
        }
    }

    pub fn touch_recent(&mut self) {
        let Some(p) = self.active_path().filter(|p| !p.as_os_str().is_empty()) else {
            return;
        };
        if self.recent.first().map(PathBuf::as_path) == Some(p) || self.is_untitled(p) {
            return;
        }
        let p = p.to_path_buf();
        self.recent.retain(|r| *r != p);
        self.recent.insert(0, p);
        self.recent.truncate(RECENT_MAX);
    }

    pub fn remembered(&self) -> impl Iterator<Item = &PathBuf> {
        let closed = self.closed.iter().map(|c| &c.path);
        self.recent.iter().chain(closed).chain(self.spots.keys())
    }

    pub fn forget(&mut self, gone: impl Fn(&Path) -> bool) {
        self.recent.retain(|p| !gone(p));
        self.closed.retain(|c| !gone(&c.path));
        self.spots.retain(|p, _| !gone(p));
    }

    pub fn rename_path(&mut self, from: &Path, to: &Path) {
        let moved = |h: &mut PathBuf| {
            if let Ok(rest) = h.strip_prefix(from) {
                *h = if rest.as_os_str().is_empty() {
                    to.to_path_buf()
                } else {
                    to.join(rest)
                };
            }
        };
        self.recent.iter_mut().for_each(moved);
        self.spots = std::mem::take(&mut self.spots)
            .into_iter()
            .map(|(mut p, s)| {
                moved(&mut p);
                (p, s)
            })
            .collect();
        self.closed.iter_mut().for_each(|c| {
            moved(&mut c.path);
            c.history.iter_mut().for_each(moved);
        });
        for t in &mut self.tabs {
            t.history.iter_mut().for_each(moved);
            moved(&mut t.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_entry_wins_over_the_random_pick() {
        let list = ["a", "b", "c"];
        let is = |f: &'static str| move |s: &&str| *s == f;
        let random = choose(&list, |_| false, 7, 1);
        assert_eq!(random, pick(7, 1, 3));
        assert_eq!(choose(&list, is("c"), 7, 1), Some(2));
        assert_eq!(
            choose(&list, is("gone"), 7, 1),
            random,
            "a stale choice falls back"
        );
        assert_eq!(choose::<&str>(&[], is("a"), 7, 1), None);
    }

    #[test]
    fn recent_notes_follow_the_active_tab_and_renames() {
        let mut t = Tabs::default();
        for n in ["a", "b", "a"] {
            t.open(&p(n), false, true, ViewMode::Source);
            t.touch_recent();
        }
        assert_eq!(
            t.recent,
            vec![p("a"), p("b")],
            "most recent first, no duplicates"
        );
        t.rename_path(&p("b"), &p("c"));
        assert_eq!(t.recent, vec![p("a"), p("c")]);
        t.forget(|q| q == p("c"));
        assert_eq!(t.recent, vec![p("a")], "a deleted note leaves the list");
        t.recent.push(p("c"));
        for i in 0..RECENT_MAX + 5 {
            t.open(&p(&format!("n{i}")), false, true, ViewMode::Source);
            t.touch_recent();
        }
        assert_eq!(t.recent.len(), RECENT_MAX);
    }

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn a_renamed_file_keeps_no_trailing_separator() {
        let mut t = Tabs::default();
        t.open(Path::new("/n/a.md"), false, true, ViewMode::Source);
        t.touch_recent();
        t.rename_path(Path::new("/n/a.md"), Path::new("/n/b.md"));
        assert_eq!(t.tabs[0].path.as_os_str(), "/n/b.md");
        assert_eq!(t.tabs[0].history[0].as_os_str(), "/n/b.md");
        assert_eq!(t.recent[0].as_os_str(), "/n/b.md");
    }

    #[test]
    fn spots_follow_renames_and_go_with_deletes() {
        let mut t = Tabs::new(PathBuf::from("/u"));
        let spot = Spot {
            cursor: 3,
            editor: 10.0,
            editor_line: Some(2.0),
            preview_line: None,
            view: ViewMode::Split,
        };
        t.spots.insert(PathBuf::from("/n/a.md"), spot);
        t.spots.insert(PathBuf::from("/n/c.md"), spot);
        t.rename_path(Path::new("/n/a.md"), Path::new("/n/b.md"));
        assert!(
            t.spots.contains_key(Path::new("/n/b.md"))
                && !t.spots.contains_key(Path::new("/n/a.md"))
        );
        t.forget(|p| p == Path::new("/n/c.md"));
        assert_eq!(t.spots.len(), 1);
    }

    #[test]
    fn replace_new_focus_history() {
        let mut t = Tabs::default();
        let o = t.open(&p("a"), false, true, ViewMode::Split);
        assert!(o.created);
        let o = t.open(&p("b"), false, true, ViewMode::Split);
        assert_eq!(o.released, Some(p("a")));
        assert_eq!(t.tabs.len(), 1);
        let o = t.open(&p("c"), true, true, ViewMode::Split);
        assert!(o.created);
        assert_eq!(t.tabs.len(), 2);
        assert_eq!(t.open(&p("b"), false, true, ViewMode::Split).index, 0);
        assert_eq!(t.active, Some(0));
        let (_, old, new) = t.go_history(true).unwrap();
        assert_eq!((old, new), (p("b"), p("a")));
        assert!(t.go_history(true).is_none());
        assert!(t.go_history(false).is_some());
    }

    #[test]
    fn untitled_tabs_are_taken_over_on_request_and_never_remembered() {
        let dir = p("/data/untitled");
        let mut t = Tabs::new(dir.clone());
        let u1 = dir.join("Untitled-1.md");
        assert!(t.is_untitled(&u1) && !t.is_untitled(&p("/x/Untitled-1.md")));
        t.open(&p("a"), false, true, ViewMode::Split);
        let i = t.new_untitled(u1.clone(), ViewMode::Split);
        assert_eq!((i, t.tabs.len(), t.active), (1, 2, Some(1)));
        let o = t.open_ex(&p("b"), true, false, ViewMode::Source, true);
        assert_eq!(
            (o.index, o.created, o.released),
            (1, false, Some(u1.clone()))
        );
        assert_eq!(t.tabs.len(), 2);
        assert_eq!(t.tabs[1].history, vec![p("b")]);
        t.new_untitled(u1, ViewMode::Split);
        let o = t.open_ex(&p("c"), false, false, ViewMode::Source, false);
        assert!(o.created);
        let before = t.closed.len();
        t.close(2);
        assert_eq!(t.closed.len(), before);
        t.close(1);
        assert_eq!(t.closed.len(), before + 1);
    }

    #[test]
    fn empty_tabs_are_taken_over_and_never_remembered() {
        let mut t = Tabs::default();
        assert!(t.ensure_one() && !t.ensure_one());
        assert!(t.active_is_empty() && t.active_path().is_none() && t.tabs[0].history.is_empty());
        let o = t.open(&p("a"), true, false, ViewMode::Source);
        assert_eq!((o.index, o.created, t.tabs.len()), (0, false, 1));
        assert_eq!(t.tabs[0].history, vec![p(""), p("a")]);
        assert_eq!(t.go_history(true).map(|(_, _, new)| new), Some(p("")));
        assert!(t.active_is_empty() && t.tabs[0].can_forward());
        t.open(&p("a"), true, false, ViewMode::Source);
        t.open(&p("b"), true, true, ViewMode::Split);
        t.active = Some(0);
        assert_eq!(t.new_empty(), 1);
        assert_eq!((t.active, t.tabs.len()), (Some(1), 3));
        let before = t.closed.len();
        t.close(1);
        assert_eq!(t.closed.len(), before);
        t.close(0);
        t.close(0);
        assert!(t.tabs.is_empty() && t.active.is_none());
        assert!(t.ensure_one());
    }

    #[test]
    #[allow(clippy::reversed_empty_ranges)]
    fn own_selection_is_mirrored_into_cursor_and_reset_with_the_panes() {
        let mut t = Tab::new(1, p("a"));
        assert_eq!(
            (t.cursor.clone(), t.sel.clone()),
            (None, Selections::caret(0)),
            "nothing selected before the editor ran"
        );
        t.set_sel(Selections::single(9..3));
        assert_eq!(t.cursor, Some(3..9), "sorted primary range");
        assert_eq!(
            t.sel.primary().head,
            3,
            "the direction is kept for the view"
        );
        t.reset_panes();
        assert_eq!(
            (t.cursor.clone(), t.sel.clone()),
            (None, Selections::caret(0))
        );
    }

    #[test]
    fn browser_tabs_take_over_only_the_empty_tab_and_are_never_taken_over() {
        let mut t = Tabs::default();
        t.ensure_one();
        assert_eq!(
            t.open_web("", false),
            0,
            "the empty tab becomes the browser tab"
        );
        assert!(
            t.tabs[0].is_empty()
                && !t.tabs[0].is_blank()
                && !t.active_is_empty()
                && t.active_path().is_none()
        );
        assert_eq!(
            t.open_web("https://a", false),
            0,
            "the active browser tab shows the new page"
        );
        assert_eq!(
            t.tabs[0].web.as_ref().map(|w| w.url.as_str()),
            Some("https://a")
        );
        assert_eq!((t.open_web("https://b", true), t.tabs.len()), (1, 2));
        let o = t.open(&p("n"), false, true, ViewMode::Split);
        assert!(o.created && t.tabs.len() == 3 && t.tabs[1].web.is_some());
        t.close(0);
        assert!(t.closed.is_empty());
        assert_eq!((t.open_web("https://c", false), t.tabs.len()), (2, 3));
    }

    #[test]
    fn every_tab_gets_its_own_lasting_pick_seed() {
        let mut t = Tabs::default();
        let a = t.new_empty();
        let seed = t.tabs[a].seed;
        t.open(&p("x"), false, true, ViewMode::Split);
        t.open(&p("y"), false, true, ViewMode::Split);
        let a = t.tabs.iter().position(|x| x.path == p("y")).unwrap();
        assert_eq!(t.tabs[a].seed, seed, "navigating keeps the tab's seed");
        let seeds: std::collections::HashSet<u64> = (0..20)
            .map(|_| {
                let i = t.new_empty();
                t.tabs[i].seed
            })
            .collect();
        assert!(seeds.len() > 15, "new tabs get different seeds");
        let next = t.next_seed();
        let i = t.new_empty();
        assert_eq!(t.tabs[i].seed, next, "the next tab's seed is known ahead");
        assert_eq!(t.tabs[a].pick(0, 0), None);
        let picks: std::collections::HashSet<usize> =
            t.tabs.iter().filter_map(|x| x.pick(1, 10)).collect();
        assert!(picks.len() > 3 && picks.iter().all(|&i| i < 10));
        assert_eq!(t.tabs[a].pick(1, 10), t.tabs[a].pick(1, 10));
    }

    #[test]
    fn close_activates_neighbour() {
        let mut t = Tabs::default();
        for n in ["a", "b", "c"] {
            t.open(&p(n), true, true, ViewMode::Split);
        }
        t.active = Some(1);
        t.close(1);
        assert_eq!(t.active, Some(1));
        t.close(1);
        assert_eq!(t.active, Some(0));
        t.close(0);
        assert_eq!(t.active, None);
        assert_eq!(t.closed.len(), 3);
    }
}
