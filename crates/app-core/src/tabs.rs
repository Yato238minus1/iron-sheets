use crate::editor::selection::Selections;
use crate::scrollsync::PaneScroll;
use iron_sheets_core::config::ViewMode;
use std::ops::Range;
use std::path::{Path, PathBuf};

#[cfg(feature = "pdf-view")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfTarget {
    pub page: Option<usize>,
    pub selection: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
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
    pub galaxy: bool,
    pub term: Option<PathBuf>,
    pub pane: Option<String>,
    pub split_modes: (ViewMode, ViewMode),
    pub restore: Option<Restore>,
    pub pdf: Option<iron_sheets_core::workspace::PdfView>,
    pub seed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub cursor: usize,
    pub editor: f32,
    pub editor_line: Option<f32>,
    pub preview_line: Option<f32>,
    pub view: ViewMode,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Restore {
    pub editor: Option<f32>,
    pub preview: Option<f32>,
    pub frames: u16,
    pub fresh: bool,
}

pub const RESTORE_FRAMES: u16 = 120;

fn clock() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

pub fn pick(seed: u64, domain: u64, len: usize) -> Option<usize> {
    (len > 0).then(|| (mix(seed ^ domain) % len as u64) as usize)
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
            editor_scroll: PaneScroll::default(),
            preview_scroll: PaneScroll::default(),
            resync: false,
            pending_cursor: None,
            pending_line: None,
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
            galaxy: false,
            term: None,
            pane: None,
            restore: None,
            pdf: None,
            seed: mix(id ^ clock()),
        }
    }

    pub fn pick(&self, domain: u64, len: usize) -> Option<usize> {
        pick(self.seed, domain, len)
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
        self.is_empty()
            && self.web.is_none()
            && !self.galaxy
            && self.term.is_none()
            && self.pane.is_none()
    }

    pub fn reset_panes(&mut self) {
        self.nav_gen += 1;
        self.editor_scroll = PaneScroll::default();
        self.preview_scroll = PaneScroll::default();
        self.pending_cursor = None;
        self.pending_line = None;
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

pub type HistState = Vec<Option<Spot>>;

#[derive(Debug, Clone, PartialEq)]
pub struct ClosedTab {
    pub path: PathBuf,
    pub history: Vec<PathBuf>,
    hist_state: HistState,
    pub hist_pos: usize,
}

impl ClosedTab {
    pub fn into_history(self) -> (Vec<PathBuf>, HistState, usize) {
        (self.history, self.hist_state, self.hist_pos)
    }
}

impl From<PathBuf> for ClosedTab {
    fn from(path: PathBuf) -> ClosedTab {
        ClosedTab {
            history: vec![path.clone()],
            hist_state: vec![None],
            hist_pos: 0,
            path,
        }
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
    pub fn new(untitled_dir: PathBuf) -> Tabs {
        Tabs {
            untitled_dir,
            ..Default::default()
        }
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

    pub fn open_galaxy(&mut self, new_tab: bool) -> usize {
        if !new_tab {
            if let Some(i) = self.tabs.iter().position(|t| t.galaxy) {
                self.active = Some(i);
                return i;
            }
        }
        let i = match self.active.filter(|&a| a < self.tabs.len()) {
            Some(a) if self.tabs[a].is_blank() => a,
            _ => self.push_tab(PathBuf::new(), ViewMode::Split, false),
        };
        self.tabs[i].galaxy = true;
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
                t.history = vec![path.to_path_buf()];
                t.hist_state = vec![None];
                t.hist_pos = 0;
                t.view = view;
                t.galaxy = false;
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
                t.galaxy = false;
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
                    && !self.tabs[a].galaxy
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
                t.galaxy = false;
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

    pub fn close(&mut self, i: usize) -> Option<PathBuf> {
        if i >= self.tabs.len() {
            return None;
        }
        self.remember(i);
        let t = self.tabs.remove(i);
        if !t.is_empty() && !self.is_untitled(&t.path) {
            let c = ClosedTab {
                path: t.path.clone(),
                history: t.history.clone(),
                hist_state: t.hist_state.clone(),
                hist_pos: t.hist_pos,
            };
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

    pub fn forget(&mut self, path: &Path) {
        self.recent.retain(|r| !r.starts_with(path));
        self.closed.retain(|c| !c.path.starts_with(path));
        self.spots.retain(|p, _| !p.starts_with(path));
    }

    pub fn rename_path(&mut self, from: &Path, to: &Path) {
        let moved = |h: &mut PathBuf| {
            if h.starts_with(from) {
                *h = to.join(h.strip_prefix(from).unwrap_or(Path::new("")));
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
            for h in t.history.iter_mut() {
                if h.starts_with(from) {
                    *h = to.join(h.strip_prefix(from).unwrap_or(Path::new("")));
                }
            }
            if t.path.starts_with(from) {
                t.path = to.join(t.path.strip_prefix(from).unwrap_or(Path::new("")));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        t.forget(&p("c"));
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
        t.forget(Path::new("/n/c.md"));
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
        assert_eq!(t.tabs[0].history, vec![p("a")]);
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
        let seeds: std::collections::HashSet<u64> =
            (0..20)
                .map(|_| {
                    let i = t.new_empty();
                    t.tabs[i].seed
                })
                .collect();
        assert!(seeds.len() > 15, "new tabs get different seeds");
        assert_eq!(t.tabs[a].pick(0, 0), None);
        let picks: std::collections::HashSet<usize> = t
            .tabs
            .iter()
            .filter_map(|x| x.pick(1, 10))
            .collect();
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
