use crate::command::{Command, all_commands};
use crate::i18n::{Lang, fill, tr, trn};
use crate::keymap::Keymap;
use crate::state::AppState;
use crate::tabs::Tabs;
use iron_sheets_core::fuzzy::{fuzzy_rank, fuzzy_rank_words, joined_words, query_words};
use iron_sheets_core::glob::ExcludeSet;
use iron_sheets_core::FileKind;
use iron_sheets_core::index::{Index, Indexer};
use iron_sheets_core::tree::TreeModel;
use std::hash::{BuildHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

pub const LIMIT: usize = 100;
const MAX_UNINDEXED: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteMode {
    #[default]
    Files,
    Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effective {
    Files,
    Commands,
    Tags,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowKind {
    File(PathBuf),
    Folder(PathBuf),
    Create(String),
    Cmd(usize),
    #[cfg(feature = "plugins")]
    PluginCmd(std::sync::Arc<str>),
    Tag(String),
}

#[derive(Debug, Clone)]
pub struct Row {
    pub kind: RowKind,
    pub name: String,
    pub dir: String,
    pub name_pos: Vec<u32>,
    pub dir_pos: Vec<u32>,
    pub hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Down,
    Up,
    PageDown,
    PageUp,
    Home,
    End,
}

struct Cand {
    path: PathBuf,
    rel: String,
    name_off: u32,
    note: bool,
    stem_words: String,
    rel_lc: Vec<char>,
}

impl Cand {
    fn new(path: PathBuf, rel: String, stem: &str, note: bool) -> Cand {
        Cand {
            path,
            name_off: name_off(&rel),
            note,
            stem_words: joined_words(stem),
            rel_lc: rel.chars().map(fold).collect(),
            rel,
        }
    }
}

pub(crate) use iron_sheets_core::fuzzy::fold;

struct NameQuery {
    joined: String,
    words: Vec<String>,
}

impl NameQuery {
    fn new(q: &str) -> NameQuery {
        let joined = joined_words(q);
        NameQuery {
            words: joined.split(' ').map(str::to_string).collect(),
            joined,
        }
    }

    fn bonus(&self, stem_words: &str) -> i32 {
        if self.joined.is_empty() {
            0
        } else if stem_words == self.joined {
            3000
        } else if stem_words.starts_with(&self.joined) {
            2000
        } else if self.words.iter().all(|w| stem_words.contains(w.as_str())) {
            1000
        } else {
            0
        }
    }
}

fn root_prefixes(roots: &[PathBuf]) -> Vec<String> {
    if roots.len() < 2 {
        return vec![String::new(); roots.len()];
    }
    roots
        .iter()
        .map(|r| {
            r.file_name()
                .map(|n| format!("{}/", n.to_string_lossy()))
                .unwrap_or_default()
        })
        .collect()
}

fn opts_sig(config: &iron_sheets_core::config::AppConfig) -> u64 {
    let mut h = rustc_hash::FxHasher::default();
    config.tree_hide_globs.hash(&mut h);
    config.quick_open_folders.hash(&mut h);
    config.show_other_files.hash(&mut h);
    h.finish()
}

fn build_cands(ix: &Index, hidden: &ExcludeSet, folders: bool, other: bool) -> Vec<Cand> {
    let prefix = root_prefixes(ix.roots());
    let with_root = |root: u16, rel: &str| match prefix.get(root as usize) {
        Some(p) if !p.is_empty() => format!("{p}{rel}"),
        _ => rel.to_string(),
    };
    let mut cands = Vec::with_capacity(ix.len());
    cands.extend(
        ix.notes()
            .filter(|n| !hidden.matches_within(&n.rel))
            .map(|n| Cand::new(n.path.clone(), with_root(n.root, &n.rel), &n.stem, true)),
    );
    if other {
        cands.extend(
            ix.files()
                .filter(|f| {
                    FileKind::from_path(f.path) == FileKind::Other && !hidden.matches_within(f.rel)
                })
                .map(|f| {
                    let stem = f.path.file_stem().map(|s| s.to_string_lossy());
                    Cand::new(
                        f.path.to_path_buf(),
                        with_root(f.root, f.rel),
                        stem.as_deref().unwrap_or(""),
                        true,
                    )
                }),
        );
    }
    if folders {
        let mut seen = rustc_hash::FxHashSet::default();
        for f in ix.files().filter(|f| !hidden.matches_within(f.rel)) {
            let (mut rel, mut dir) = (f.rel, f.path.parent());
            while let (Some((d_rel, _)), Some(d)) = (rel.rsplit_once('/'), dir) {
                if !seen.insert((f.root, d_rel)) {
                    break;
                }
                let name = d_rel.rsplit('/').next().unwrap_or(d_rel);
                cands.push(Cand::new(
                    d.to_path_buf(),
                    with_root(f.root, d_rel),
                    name,
                    false,
                ));
                (rel, dir) = (d_rel, d.parent());
            }
        }
    }
    cands
}

fn subseq(q: &[char], hay: &[char]) -> bool {
    let mut it = hay.iter();
    q.iter().all(|c| it.any(|h| h == c))
}

fn split_rel(rel: &str) -> (String, String) {
    match rel.rsplit_once('/') {
        Some((d, n)) => (n.to_string(), d.to_string()),
        None => (rel.to_string(), String::new()),
    }
}

fn rel_in(roots: &[PathBuf], prefixes: &[String], path: &Path) -> Option<String> {
    let (i, root) = roots
        .iter()
        .enumerate()
        .filter(|(_, r)| path.starts_with(r))
        .max_by_key(|(_, r)| r.as_os_str().len())?;
    let parts: Vec<_> = path
        .strip_prefix(root)
        .ok()?
        .iter()
        .map(|c| c.to_string_lossy())
        .collect();
    (!parts.is_empty() && !parts.iter().any(|c| c.starts_with('.')))
        .then(|| format!("{}{}", prefixes[i], parts.join("/")))
}

fn path_key(path: &Path) -> u64 {
    rustc_hash::FxBuildHasher.hash_one(path.as_os_str())
}

fn name_off(rel: &str) -> u32 {
    rel.rfind('/')
        .map_or(0, |i| rel[..=i].chars().count() as u32)
}

fn match_row(kind: RowKind, rel: &str, name_off: u32, positions: &[u32], hint: &str) -> Row {
    let (name, dir) = split_rel(rel);
    Row {
        kind,
        name,
        dir,
        name_pos: positions
            .iter()
            .filter(|&&p| p >= name_off)
            .map(|p| p - name_off)
            .collect(),
        dir_pos: positions
            .iter()
            .filter(|&&p| p < name_off)
            .copied()
            .collect(),
        hint: hint.to_string(),
    }
}

fn row_for_path(ix: Option<&Index>, path: &Path, hint: &str, untitled: bool) -> Row {
    let (name, dir) = if untitled {
        (
            crate::command::untitled_title(path),
            tr("not saved to a folder").to_string(),
        )
    } else {
        match ix.and_then(|ix| ix.by_path(path).and_then(|id| ix.get(id))) {
            Some(m) => split_rel(&m.rel),
            None => (
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                path.parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
        }
    };
    Row {
        kind: RowKind::File(path.to_path_buf()),
        name,
        dir,
        name_pos: Vec::new(),
        dir_pos: Vec::new(),
        hint: hint.to_string(),
    }
}

type RankKey = (Effective, String, u64, u64, bool, Lang);

const REBUILD_EVERY: std::time::Duration = std::time::Duration::from_millis(150);

const RECENT_COMMANDS: usize = 5;

#[derive(Default)]
pub struct PaletteModel {
    pub open: bool,
    pub mode: PaletteMode,
    pub query: String,
    pub open_seq: u32,
    sel: usize,
    cands: Vec<Cand>,
    cands_gen: Option<u64>,
    cands_sig: u64,
    pool: Vec<u32>,
    pool_q: Vec<char>,
    cands_at: Option<std::time::Instant>,
    throttled: bool,
    indexing: Option<u32>,
    unindexed: Vec<(PathBuf, String, String)>,
    unindexed_key: Option<(Option<u64>, u64)>,
    rows: Vec<Row>,
    last: Option<RankKey>,
    pub rebind: Option<usize>,
    note: Option<String>,
    #[cfg(feature = "plugins")]
    plugin_cmds: Vec<crate::plugins::PluginCmd>,
    #[cfg(feature = "plugins")]
    plugin_gen: u64,
}

impl PaletteModel {
    pub fn begin(&mut self, mode: PaletteMode) {
        self.open = true;
        self.open_seq = self.open_seq.wrapping_add(1);
        self.mode = mode;
        self.query.clear();
        self.sel = 0;
        self.last = None;
        self.rebind = None;
        self.note = None;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn effective(&self) -> Effective {
        self.eff().0
    }

    fn eff(&self) -> (Effective, &str) {
        let q = self.query.as_str();
        match self.mode {
            PaletteMode::Commands => (Effective::Commands, q.strip_prefix('>').unwrap_or(q)),
            PaletteMode::Files => {
                if let Some(r) = q.strip_prefix('>') {
                    (Effective::Commands, r)
                } else if let Some(r) = q.strip_prefix('#') {
                    (Effective::Tags, r)
                } else {
                    (Effective::Files, q)
                }
            }
        }
    }

    pub fn placeholder(&self) -> &'static str {
        match self.eff().0 {
            Effective::Commands => tr("Run a command..."),
            Effective::Tags => tr("Search a tag..."),
            Effective::Files => tr("Open note (type > for commands, # for tags)"),
        }
    }

    pub fn footer(&self) -> &'static str {
        match self.eff().0 {
            Effective::Commands => {
                tr("Enter run  |  Alt+Enter set shortcut  |  right-click more  |  Esc close")
            }
            Effective::Tags => tr("Enter search  |  Esc close"),
            Effective::Files => tr("Enter open  |  Ctrl+Enter new tab  |  Esc close"),
        }
    }

    pub fn status(&self) -> Option<String> {
        if let Some(c) = self.rebind {
            return Some(fill(
                tr("Press the new shortcut for {command} (Esc cancels)"),
                &[("command", tr(all_commands()[c].title))],
            ));
        }
        self.note.clone().or_else(|| {
            self.indexing
                .map(|n| trn("Indexing... {n} note", "Indexing... {n} notes", n as usize))
        })
    }

    pub fn selected_cmd(&self) -> Option<usize> {
        match self.rows.get(self.sel).map(|r| &r.kind) {
            Some(RowKind::Cmd(c)) => Some(*c),
            _ => None,
        }
    }

    pub fn start_rebind<U>(&mut self, cmd: usize, state: &mut AppState<U>) {
        state.settings.recording = Some(cmd);
        state.settings.record_replaces = true;
        state.settings.note.clear();
        self.rebind = Some(cmd);
        self.note = None;
    }

    pub fn poll_rebind<U>(&mut self, state: &AppState<U>) {
        if self.rebind.is_some() && state.settings.recording != self.rebind {
            self.rebind = None;
            self.note = Some(state.settings.note.clone()).filter(|n| !n.is_empty());
            self.last = None;
        }
    }

    pub fn clear_shortcuts<U>(&mut self, cmd: usize, state: &mut AppState<U>) {
        crate::settings_model::set_bindings(state, cmd, &[]);
        self.done(cmd, tr("Shortcuts of {command} removed"));
    }

    pub fn reset_shortcuts<U>(&mut self, cmd: usize, state: &mut AppState<U>) {
        crate::settings_model::reset_binding(state, cmd);
        self.done(cmd, tr("{command} uses its default shortcut again"));
    }

    fn done(&mut self, cmd: usize, text: &str) {
        self.note = Some(fill(text, &[("command", tr(all_commands()[cmd].title))]));
        self.last = None;
    }

    pub fn throttled(&self) -> bool {
        self.throttled
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn selected(&self) -> usize {
        self.sel
    }

    pub fn selected_file(&self) -> Option<&std::path::Path> {
        match self.rows.get(self.sel).map(|r| &r.kind) {
            Some(RowKind::File(p)) => Some(p.as_path()),
            _ => None,
        }
    }

    pub fn query_changed(&mut self) {
        self.sel = 0;
        self.note = None;
    }

    pub fn nav(&mut self, nav: Nav) -> bool {
        let n = self.rows.len();
        let old = self.sel;
        self.sel = match nav {
            Nav::Down => {
                if n == 0 {
                    0
                } else {
                    (self.sel + 1) % n
                }
            }
            Nav::Up => {
                if n == 0 {
                    0
                } else {
                    (self.sel + n - 1) % n
                }
            }
            Nav::PageDown => (self.sel + 10).min(n.saturating_sub(1)),
            Nav::PageUp => self.sel.saturating_sub(10),
            Nav::Home => 0,
            Nav::End => n.saturating_sub(1),
        };
        self.sel != old
    }

    pub fn refresh<U>(&mut self, state: &AppState<U>) {
        #[cfg(feature = "plugins")]
        {
            let cmds = state
                .modules
                .get::<crate::plugins::PluginHost>(crate::modules::PLUGINS)
                .map_or(&[][..], |h| h.commands());
            if cmds != self.plugin_cmds.as_slice() {
                self.plugin_cmds = cmds.to_vec();
                self.plugin_gen += 1;
            }
        }
        let scanning = if self.effective() == Effective::Commands {
            None
        } else {
            let st = state.indexer.status();
            st.scanning.then_some(st.notes)
        };
        self.refresh_with_parts(
            &state.indexer,
            &state.tabs,
            &state.keymap,
            &state.config,
            (&state.tree, &state.workspace.roots),
            scanning,
        );
    }

    #[cfg(test)]
    fn refresh_with<U>(&mut self, state: &AppState<U>, scanning: Option<u32>) {
        self.refresh_with_parts(
            &state.indexer,
            &state.tabs,
            &state.keymap,
            &state.config,
            (&state.tree, &state.workspace.roots),
            scanning,
        );
    }

    fn refresh_with_parts(
        &mut self,
        indexer: &Indexer,
        tabs: &Tabs,
        keymap: &Keymap,
        config: &iron_sheets_core::config::AppConfig,
        (tree, roots): (&TreeModel, &[PathBuf]),
        scanning: Option<u32>,
    ) {
        let recent = &config.palette_recent;
        let (eff, q) = self.eff();
        let q = q.to_string();
        let lang = crate::i18n::current();
        if eff == Effective::Commands {
            self.indexing = None;
            self.throttled = false;
            let mut h = rustc_hash::FxHasher::default();
            if q.trim().is_empty() {
                recent.hash(&mut h);
            }
            config.module_live.hash(&mut h);
            config.module_plugins.hash(&mut h);
            config.module_vlinks.hash(&mut h);
            config.galaxy_active().hash(&mut h);
            config.larp_active().hash(&mut h);
            config.newtab_random_note.hash(&mut h);
            #[cfg(feature = "plugins")]
            self.plugin_gen.hash(&mut h);
            let sig = h.finish();
            if self.last.as_ref().is_some_and(|l| {
                l.0 == eff && l.1 == q && l.2 == 0 && l.3 == sig && !l.4 && l.5 == lang
            }) {
                return;
            }
            self.last = Some((eff, q.clone(), 0, sig, false, lang));
            let cmds = all_commands();
            let mk = |kind: RowKind, pos: Vec<u32>| {
                let (name, hint) = match &kind {
                    #[cfg(feature = "plugins")]
                    RowKind::PluginCmd(id) => self
                        .plugin_cmds
                        .iter()
                        .find(|c| c.id == *id)
                        .map(|c| (c.title.clone(), c.plugin.clone()))
                        .unwrap_or_default(),
                    RowKind::Cmd(i) => (tr(cmds[*i].title).to_string(), keymap.hint(*i).to_string()),
                    _ => Default::default(),
                };
                Row {
                    kind,
                    name,
                    dir: String::new(),
                    name_pos: pos,
                    dir_pos: Vec::new(),
                    hint,
                }
            };
            let shown = cmds
                .iter()
                .enumerate()
                .filter(|(_, c)| !crate::command::hidden(config, c.id))
                .map(|(i, c)| (RowKind::Cmd(i), tr(c.title)));
            #[cfg(feature = "plugins")]
            let shown = shown.chain(
                self.plugin_cmds
                    .iter()
                    .map(|c| (RowKind::PluginCmd(c.id.clone()), c.title.as_str())),
            );
            let ranked = fuzzy_rank(&q, shown, LIMIT)
                .into_iter()
                .map(|(k, m)| mk(k, m.positions.to_vec()));
            self.rows = if q.trim().is_empty() {
                let top: Vec<usize> = recent
                    .iter()
                    .filter_map(|id| cmds.iter().position(|c| c.id == id))
                    .collect();
                top.iter()
                    .map(|&i| mk(RowKind::Cmd(i), Vec::new()))
                    .chain(
                        ranked
                            .filter(|r| !matches!(r.kind, RowKind::Cmd(i) if top.contains(&i))),
                    )
                    .take(LIMIT)
                    .collect()
            } else {
                ranked.collect()
            };
            if self.sel >= self.rows.len() {
                self.sel = self.rows.len().saturating_sub(1);
            }
            return;
        }

        let need_cands = eff == Effective::Files && !q.trim().is_empty();
        let ix_arc = indexer.index();
        let ix = ix_arc.try_read();
        let scanning = scanning.or((ix.is_none() && self.cands_gen.is_none()).then_some(0));
        self.indexing = scanning.map(|n| n.max(self.cands.len() as u32));
        let gen_ = match (&ix, self.cands_gen) {
            (Some(ix), _) => {
                let sig = opts_sig(config);
                let g = ix.generation() ^ sig.rotate_left(17);
                if need_cands && self.cands_gen != Some(g) {
                    let same_query = self.last.as_ref().is_some_and(|l| l.0 == eff && l.1 == q)
                        && self.cands_sig == sig;
                    if same_query && self.cands_at.is_some_and(|t| t.elapsed() < REBUILD_EVERY) {
                        self.throttled = true;
                        return;
                    }
                    self.cands_gen = Some(g);
                    self.cands_sig = sig;
                    self.cands_at = Some(std::time::Instant::now());
                    self.pool_q.clear();
                    self.cands = build_cands(
                        ix,
                        &ExcludeSet::new(&config.tree_hide_globs),
                        config.quick_open_folders,
                        config.show_other_files,
                    );
                }
                self.throttled = false;
                g
            }
            (None, Some(g)) => {
                if eff == Effective::Tags || (eff == Effective::Files && q.trim().is_empty()) {
                    return;
                }
                g
            }
            (None, None) => {
                if eff == Effective::Tags {
                    return;
                }
                0
            }
        };
        let sig = if q.trim().is_empty() && eff == Effective::Files {
            let mut h = rustc_hash::FxHasher::default();
            for t in &tabs.tabs {
                t.path.hash(&mut h);
            }
            tabs.closed.iter().for_each(|c| c.path.hash(&mut h));
            tabs.recent.hash(&mut h);
            h.finish()
        } else if eff == Effective::Files && self.indexing.is_some() {
            tree.rows_gen()
        } else {
            0
        };
        if self.last.as_ref().is_some_and(|l| {
            l.0 == eff
                && l.1 == q
                && l.2 == gen_
                && l.3 == sig
                && l.4 == self.indexing.is_some()
                && l.5 == lang
        }) {
            return;
        }
        self.last = Some((eff, q.clone(), gen_, sig, self.indexing.is_some(), lang));
        self.rows = match eff {
            Effective::Files => {
                if !q.trim().is_empty() {
                    self.update_pool(&q);
                    let key = Some((self.cands_gen, tree.rows_gen()));
                    if self.indexing.is_some() && self.unindexed_key != key {
                        self.unindexed_key = key;
                        let prefixes = root_prefixes(roots);
                        let known: rustc_hash::FxHashSet<u64> =
                            self.cands.iter().map(|c| path_key(&c.path)).collect();
                        self.unindexed = tree
                            .loaded_files()
                            .filter(|e| e.kind.is_note() && !known.contains(&path_key(&e.path)))
                            .filter_map(|e| {
                                let rel = rel_in(roots, &prefixes, &e.path)?;
                                let stem = e.path.file_stem().map(|s| s.to_string_lossy());
                                let words = joined_words(stem.as_deref().unwrap_or(""));
                                Some((e.path.clone(), rel, words))
                            })
                            .take(MAX_UNINDEXED)
                            .collect();
                    } else if self.indexing.is_none() && self.unindexed_key.is_some() {
                        self.unindexed_key = None;
                        self.unindexed = Vec::new();
                    }
                }
                self.file_rows_parts(ix.as_deref(), tabs, config, gen_, &q)
            }
            Effective::Commands => Vec::new(),
            Effective::Tags => ix
                .as_deref()
                .map(|ix| {
                    let tags = ix.all_tags();
                    let named = tags.iter().map(|(t, n)| {
                        let t = t.trim_start_matches('#');
                        ((t, *n), t)
                    });
                    fuzzy_rank(&q, named, LIMIT)
                        .into_iter()
                        .map(|((t, n), m)| Row {
                            name: format!("#{t}"),
                            name_pos: m.positions.iter().map(|p| p + 1).collect(),
                            dir: trn("{n} note", "{n} notes", n as usize),
                            dir_pos: Vec::new(),
                            hint: String::new(),
                            kind: RowKind::Tag(t.to_string()),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        };
        if self.sel >= self.rows.len() {
            self.sel = self.rows.len().saturating_sub(1);
        }
    }

    fn update_pool(&mut self, q: &str) {
        let ql: Vec<char> = q
            .chars()
            .map(|c| if c.is_whitespace() { ' ' } else { fold(c) })
            .collect();
        let words = query_words(q);
        let hit = |c: &Cand| words.iter().all(|w| subseq(w, &c.rel_lc));
        if !self.pool_q.is_empty() && ql.starts_with(&self.pool_q) {
            self.pool.retain(|&i| hit(&self.cands[i as usize]));
        } else {
            self.pool = (0..self.cands.len() as u32)
                .filter(|&i| hit(&self.cands[i as usize]))
                .collect();
        }
        self.pool_q = ql;
    }

    fn file_rows_parts(
        &self,
        ix: Option<&Index>,
        tabs: &Tabs,
        config: &iron_sheets_core::config::AppConfig,
        gen_: u64,
        q: &str,
    ) -> Vec<Row> {
        let mut rows = Vec::new();
        let qt = q.trim();
        if qt.is_empty() {
            let mut seen = rustc_hash::FxHashSet::default();
            for t in &tabs.tabs {
                if !t.is_empty() && seen.insert(t.path.clone()) {
                    rows.push(row_for_path(
                        ix,
                        &t.path,
                        tr("open"),
                        tabs.is_untitled(&t.path),
                    ));
                }
            }
            for (p, hint) in tabs
                .recent
                .iter()
                .map(|p| (p, tr("recent")))
                .chain(tabs.closed.iter().rev().map(|c| (&c.path, tr("closed"))))
            {
                if rows.len() >= LIMIT {
                    break;
                }
                if seen.insert(p.clone()) {
                    rows.push(row_for_path(ix, p, hint, false));
                }
            }
            if rows.len() < LIMIT {
                if self.cands_gen == Some(gen_) {
                    for c in self
                        .cands
                        .iter()
                        .filter(|c| c.note && FileKind::from_path(&c.path) != FileKind::Other)
                    {
                        if rows.len() >= LIMIT {
                            break;
                        }
                        if seen.insert(c.path.clone()) {
                            rows.push(row_for_path(ix, &c.path, "", false));
                        }
                    }
                } else if let Some(ix) = ix {
                    let hidden = ExcludeSet::new(&config.tree_hide_globs);
                    for n in ix.notes().filter(|n| {
                        !hidden.matches_within(&n.rel)
                            && FileKind::from_path(&n.path) != FileKind::Other
                    }) {
                        if rows.len() >= LIMIT {
                            break;
                        }
                        if seen.insert(n.path.clone()) {
                            rows.push(row_for_path(Some(ix), &n.path, "", false));
                        }
                    }
                }
            }
            return rows;
        }
        let nq = NameQuery::new(qt);
        for (c, m) in fuzzy_rank_words(
            qt,
            self.pool
                .iter()
                .map(|&i| &self.cands[i as usize])
                .map(|c| (c, c.rel.as_str(), nq.bonus(&c.stem_words))),
            LIMIT,
        ) {
            let (kind, hint) = if c.note {
                (RowKind::File(c.path.clone()), "")
            } else {
                (RowKind::Folder(c.path.clone()), tr("Folder"))
            };
            rows.push(match_row(kind, &c.rel, c.name_off, &m.positions, hint));
        }
        if self.indexing.is_some() && rows.len() < LIMIT {
            let hint = tr("not indexed");
            for ((p, rel), m) in fuzzy_rank_words(
                qt,
                self.unindexed
                    .iter()
                    .map(|(p, r, w)| ((p.as_path(), r.as_str()), r.as_str(), nq.bonus(w))),
                LIMIT - rows.len(),
            ) {
                let kind = RowKind::File(p.to_path_buf());
                rows.push(match_row(kind, rel, name_off(rel), &m.positions, hint));
            }
        }
        let key = iron_sheets_core::index::fold(qt);
        let exists = |c: &Cand| {
            c.note
                && FileKind::from_path(&c.path).is_note()
                && c.stem_words == nq.joined
                && FileKind::note_stem(&c.path)
                    .is_some_and(|s| iron_sheets_core::index::fold(s.trim()) == key)
        };
        let resolves = ix.is_some_and(|ix| ix.resolve(qt, None).is_some());
        if self.indexing.is_none()
            && !resolves
            && !self.pool.iter().any(|&i| exists(&self.cands[i as usize]))
        {
            rows.push(Row {
                kind: RowKind::Create(qt.to_string()),
                name: fill(tr("Create note '{name}'"), &[("name", qt)]),
                dir: String::new(),
                name_pos: Vec::new(),
                dir_pos: Vec::new(),
                hint: String::new(),
            });
        }
        rows
    }

    pub fn activate<U>(&mut self, i: usize, new_tab: bool, state: &mut AppState<U>) {
        if let Some(RowKind::Cmd(c)) = self.rows.get(i).map(|r| &r.kind) {
            let id = all_commands()[*c].id;
            let r = &mut state.config.palette_recent;
            r.retain(|x| x != id);
            r.insert(0, id.to_string());
            r.truncate(RECENT_COMMANDS);
            state.touch_config();
        }
        self.activate_parts(i, new_tab, &state.tabs, &mut state.commands);
    }

    fn activate_parts(
        &mut self,
        i: usize,
        new_tab: bool,
        tabs: &Tabs,
        commands: &mut Vec<Command>,
    ) {
        let Some(row) = self.rows.get(i) else { return };
        match &row.kind {
            RowKind::File(p) => commands.push(Command::OpenPath {
                path: p.clone(),
                new_tab,
                line: None,
            }),
            RowKind::Folder(p) => commands.push(Command::RevealInTree(p.clone())),
            RowKind::Create(name) => {
                commands.push(Command::CreateLinkedNote {
                    note: name.clone(),
                    from: tabs.active_path().map(Path::to_path_buf),
                    new_tab,
                });
            }
            RowKind::Cmd(c) => {
                if let Some(cmd) = (all_commands()[*c].make)(tabs) {
                    commands.push(cmd);
                }
            }
            #[cfg(feature = "plugins")]
            RowKind::PluginCmd(id) => commands.push(Command::Plugin {
                id: id.clone(),
                arg: String::new(),
            }),
            RowKind::Tag(t) => commands.push(Command::GlobalSearch {
                query: Some(format!("#{t}")),
            }),
        }
        self.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::tr;
    use crate::test_support::{activate_tab, state_with, state_with_many};
    use std::time::Duration;

    fn cmd_index(id: &str) -> usize {
        all_commands()
            .iter()
            .position(|c| c.id == id)
            .expect("command")
    }

    #[test]
    fn a_command_row_is_rebound_from_the_palette() {
        use crate::keymap::Captured;
        use crate::keys::parse_shortcut;
        let (_d, mut state) = state_with(&[]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        let c = cmd_index("view.cycle");
        m.start_rebind(c, &mut state);
        assert_eq!(state.settings.recording, Some(c));
        assert!(
            m.status().is_some_and(|s| s.contains("Esc")),
            "{:?}",
            m.status()
        );
        let sc = parse_shortcut("Ctrl+J").expect("shortcut");
        crate::settings_model::handle_captured(&mut state, Captured::Key(sc));
        m.poll_rebind(&state);
        assert_eq!(m.rebind, None);
        assert!(
            m.status().is_some_and(|s| s.contains("Ctrl+J")),
            "{:?}",
            m.status()
        );
        assert!(state.keymap.bindings[c].contains(&sc));
        assert!(
            state.config.keybindings.contains_key("view.cycle"),
            "persisted"
        );
        m.query = ">cycle".into();
        m.refresh(&state);
        let row = m
            .rows()
            .iter()
            .find(|r| r.kind == RowKind::Cmd(c))
            .expect("row");
        assert!(row.hint.contains("Ctrl+J"), "{:?}", row.hint);
    }

    #[test]
    fn a_shortcut_taken_by_another_command_is_reported() {
        use crate::keymap::Captured;
        let (_d, mut state) = state_with(&[]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        let c = cmd_index("view.sync");
        let taken = state.keymap.bindings[cmd_index("view.cycle")][0];
        m.start_rebind(c, &mut state);
        crate::settings_model::handle_captured(&mut state, Captured::Key(taken));
        m.poll_rebind(&state);
        assert!(
            m.status().is_some_and(|s| s.starts_with("Conflict")),
            "{:?}",
            m.status()
        );
        m.start_rebind(c, &mut state);
        crate::settings_model::handle_captured(&mut state, Captured::Cancelled);
        m.poll_rebind(&state);
        assert!(
            m.status().is_some_and(|s| s.contains("cancelled")),
            "{:?}",
            m.status()
        );
    }

    #[test]
    fn shortcuts_are_cleared_and_reset_from_the_palette() {
        let (_d, mut state) = state_with(&[]);
        let mut m = PaletteModel::default();
        let c = cmd_index("view.cycle");
        assert!(!state.keymap.bindings[c].is_empty());
        m.clear_shortcuts(c, &mut state);
        assert!(state.keymap.bindings[c].is_empty());
        assert_eq!(state.config.keybindings["view.cycle"], Vec::<String>::new());
        assert!(m.status().is_some());
        m.reset_shortcuts(c, &mut state);
        assert!(state.keymap.is_default(c));
        assert!(!state.config.keybindings.contains_key("view.cycle"));
    }

    #[test]
    #[ignore = "perf measurement"]
    fn palette_rebuild_time_at_50k_notes() {
        let (_d, mut state) = state_with_many(50_000);
        for folders in [true, false] {
            state.config.quick_open_folders = folders;
            let mut best = f64::MAX;
            for _ in 0..5 {
                let mut m = PaletteModel::default();
                m.begin(PaletteMode::Files);
                m.query = "a".into();
                let t = std::time::Instant::now();
                m.refresh(&state);
                best = best.min(t.elapsed().as_secs_f64() * 1000.0);
                assert_eq!(m.cands.len(), if folders { 50_500 } else { 50_000 });
            }
            println!(
                "PERF palette cand build 50k notes, folders {folders}: best of 5 {best:.1} ms"
            );
        }
    }

    #[test]
    #[ignore = "perf measurement"]
    fn quick_open_while_scanning_with_50k_loaded_tree_files() {
        let (_d, mut state) = state_with_many(50_000);
        for i in 0..500 {
            let dir = state.vault_path(&format!("f{i:03}"));
            state.tree.set_expanded(&dir, true);
        }
        state.tree.wait_idle();
        assert_eq!(state.tree.loaded_files().count(), 50_000);
        for scanning in [None, Some(1)] {
            let mut m = PaletteModel::default();
            m.begin(PaletteMode::Files);
            m.query = "n".into();
            let t = std::time::Instant::now();
            m.refresh_with(&state, scanning);
            let first = t.elapsed().as_secs_f64() * 1000.0;
            let mut keys = Vec::new();
            for q in ["no", "not", "note", "note 1", "note 12", "note 123"] {
                m.query = q.into();
                let t = std::time::Instant::now();
                m.refresh_with(&state, scanning);
                keys.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            println!(
                "PERF quick open, 50k notes, 50k loaded tree files, scanning {scanning:?}: first query {first:.1} ms, keystrokes {keys:.1?} ms"
            );
        }
    }

    const VAULT: &[(&str, &str)] = &[
        ("Welcome.md", "# Welcome\n\n#intro #shared\n"),
        ("Ideas.md", "# Ideas\n\n#shared\n"),
        ("Projects/Plan.md", "# Plan\n"),
        ("Projects/Tasks.md", "# Tasks\n"),
        ("Archive/Plan.md", "# Old plan\n"),
    ];

    fn names(m: &PaletteModel) -> Vec<String> {
        m.rows().iter().map(|r| r.name.clone()).collect()
    }

    #[test]
    fn file_query_ranks_and_offers_create() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "tasks".into();
        m.refresh(&state);
        let rows = m.rows();
        assert_eq!(rows[0].name, "Tasks.md");
        assert_eq!(rows[0].dir, "Projects");
        assert!(
            matches!(&rows[0].kind, RowKind::File(p) if *p == state.vault_path("Projects/Tasks.md"))
        );
        assert_eq!(rows[0].name_pos, vec![0, 1, 2, 3, 4]);
        assert!(rows[0].dir_pos.is_empty());
        assert!(!rows.iter().any(|r| matches!(r.kind, RowKind::Create(_))));
        m.query = "zzq".into();
        m.refresh(&state);
        assert_eq!(names(&m), vec!["Create note 'zzq'"]);
    }

    #[test]
    fn exact_stem_and_offsets_with_case_and_non_ascii() {
        let (_d, state) = state_with(&[
            ("Über/Café.md", "# Café\n"),
            ("Projects/Tasks.md", "# Tasks\n"),
        ]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "TASKS".into();
        m.refresh(&state);
        assert!(
            !m.rows()
                .iter()
                .any(|r| matches!(r.kind, RowKind::Create(_)))
        );
        m.query = "überCAFÉ".into();
        m.refresh(&state);
        let r = &m.rows()[0];
        assert_eq!((r.name.as_str(), r.dir.as_str()), ("Café.md", "Über"));
        assert_eq!(r.dir_pos, vec![0, 1, 2, 3]);
        assert_eq!(r.name_pos, vec![0, 1, 2, 3]);
        m.query = "café".into();
        m.refresh(&state);
        assert!(
            !m.rows()
                .iter()
                .any(|r| matches!(r.kind, RowKind::Create(_)))
        );
    }

    #[test]
    fn path_match_splits_between_dir_and_name() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "projplan".into();
        m.refresh(&state);
        let r = &m.rows()[0];
        assert_eq!((r.name.as_str(), r.dir.as_str()), ("Plan.md", "Projects"));
        assert!(!r.dir_pos.is_empty() && !r.name_pos.is_empty());
        assert!(r.dir_pos.iter().all(|&p| p < "Projects/".len() as u32));
    }

    #[test]
    fn empty_query_lists_open_then_closed_then_rest() {
        let (_d, mut state) = state_with(VAULT);
        activate_tab(&mut state, "Ideas.md");
        state
            .tabs
            .closed
            .push(state.vault_path("Welcome.md").into());
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.refresh(&state);
        let rows = m.rows();
        assert_eq!(
            (rows[0].name.as_str(), rows[0].hint.as_str()),
            ("Ideas.md", "open")
        );
        assert_eq!(
            (rows[1].name.as_str(), rows[1].hint.as_str()),
            ("Welcome.md", "closed")
        );
        assert_eq!(rows.len(), 5, "all notes once");
        activate_tab(&mut state, "Projects/Tasks.md");
        m.refresh(&state);
        assert_eq!(m.rows().iter().filter(|r| r.hint == "open").count(), 2);
    }

    #[test]
    fn rows_are_cached_until_the_inputs_change() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "plan".into();
        m.refresh(&state);
        let p = m.rows().as_ptr();
        m.refresh(&state);
        assert_eq!(p, m.rows().as_ptr(), "same inputs: rows untouched");
        m.query = "plans".into();
        m.refresh(&state);
        assert_ne!(
            names(&m),
            vec!["Plan.md".to_string(), "Plan.md".to_string()]
        );
    }

    #[test]
    fn prefixes_switch_to_commands_and_tags() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = ">save".into();
        m.refresh(&state);
        assert_eq!(m.effective(), Effective::Commands);
        assert_eq!(m.placeholder(), "Run a command...");
        assert!(
            m.rows()
                .iter()
                .any(|r| r.name == "Save" && matches!(r.kind, RowKind::Cmd(_)))
        );
        m.query = "#sha".into();
        m.refresh(&state);
        assert_eq!(m.effective(), Effective::Tags);
        assert_eq!(m.rows().len(), 1);
        let r = &m.rows()[0];
        assert_eq!((r.name.as_str(), r.dir.as_str()), ("#shared", "2 notes"));
        assert_eq!(
            r.name_pos,
            vec![1, 2, 3],
            "positions are shifted past the #"
        );
        m.begin(PaletteMode::Commands);
        m.query = "save".into();
        m.refresh(&state);
        assert_eq!(m.effective(), Effective::Commands);
        assert!(m.rows()[0].name.to_lowercase().contains("save"));
    }

    #[test]
    fn tag_rows_are_ranked_by_match_not_by_use_count() {
        let mut files: Vec<(String, String)> = (0..120)
            .flat_map(|i| {
                let note = format!("# Note {i}\n\n#nxeexd{i:03}\n");
                [
                    (format!("a{i:03}.md"), note.clone()),
                    (format!("b{i:03}.md"), note),
                ]
            })
            .collect();
        files.push(("hit.md".into(), "# Hit\n\n#needle\n".into()));
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let (_d, state) = state_with(&refs);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "#need".into();
        m.refresh(&state);
        assert_eq!(m.effective(), Effective::Tags);
        assert!(m.rows().len() <= LIMIT);
        let names: Vec<&str> = m.rows().iter().map(|r| r.name.as_str()).collect();
        assert!(
            names.contains(&"#needle"),
            "an exact match used once is not crowded out by weaker ones: {} rows",
            names.len()
        );
        assert_eq!(names[0], "#needle", "the best match comes first");
    }

    #[test]
    fn recent_commands_come_first() {
        let (_d, mut state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        m.refresh(&state);
        let first = m.rows()[0].name.clone();
        m.query = "toggle sidebar".into();
        m.refresh(&state);
        assert_eq!(m.rows()[0].name, "Toggle sidebar");
        m.activate(0, false, &mut state);
        assert_eq!(
            state.config.palette_recent,
            vec!["view.sidebar".to_string()]
        );
        m.begin(PaletteMode::Commands);
        m.refresh(&state);
        assert_eq!(m.rows()[0].name, "Toggle sidebar");
        assert_eq!(
            m.rows()
                .iter()
                .filter(|r| r.name == "Toggle sidebar")
                .count(),
            1,
            "listed once"
        );
        assert!(m.rows().iter().any(|r| r.name == first) || first == "Toggle sidebar");
        m.query = "save".into();
        m.refresh(&state);
        assert!(m.rows()[0].name.to_lowercase().contains("save"));
    }

    #[test]
    fn navigation_wraps_and_pages() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.refresh(&state);
        assert_eq!(m.rows().len(), 5);
        assert_eq!(m.selected(), 0);
        assert!(!m.nav(Nav::Home));
        assert!(m.nav(Nav::Up));
        assert_eq!(m.selected(), 4, "up from the top wraps");
        assert!(m.nav(Nav::Down));
        assert_eq!(m.selected(), 0);
        assert!(m.nav(Nav::PageDown));
        assert_eq!(m.selected(), 4, "page down clamps");
        assert!(m.nav(Nav::PageUp));
        assert_eq!(m.selected(), 0);
        assert!(m.nav(Nav::End));
        assert_eq!(m.selected(), 4);
        m.query_changed();
        assert_eq!(m.selected(), 0);
        m.nav(Nav::End);
        m.query = "zzq".into();
        m.refresh(&state);
        assert_eq!(m.selected(), 0);
    }

    #[test]
    fn activation_queues_commands_and_closes() {
        let (_d, mut state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "welcome".into();
        m.refresh(&state);
        m.activate(0, true, &mut state);
        assert!(!m.open);
        assert!(matches!(
            state.commands.pop(),
            Some(Command::OpenPath {
                new_tab: true,
                line: None,
                ..
            })
        ));
        m.begin(PaletteMode::Files);
        m.query = "brand new".into();
        m.refresh(&state);
        let last = m.rows().len() - 1;
        m.activate(last, false, &mut state);
        assert!(
            matches!(state.commands.pop(), Some(Command::CreateLinkedNote { note, .. }) if note == "brand new")
        );
        m.begin(PaletteMode::Files);
        m.query = "#intro".into();
        m.refresh(&state);
        m.activate(0, false, &mut state);
        assert!(
            matches!(state.commands.pop(), Some(Command::GlobalSearch { query: Some(q) }) if q == "#intro")
        );
        m.begin(PaletteMode::Files);
        m.activate(99, false, &mut state);
        assert!(m.open && state.commands.is_empty());
    }

    #[test]
    fn refresh_is_non_blocking_when_index_write_locked() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "tasks".into();
        m.refresh(&state);
        assert_eq!(m.rows()[0].name, "Tasks.md");

        let ix_arc = state.indexer.index();
        let _write_guard = ix_arc.write();

        m.query = "plan".into();
        m.refresh(&state);
        assert!(m.rows().iter().any(|r| r.name == "Plan.md"));

        m.query = ">save".into();
        m.refresh(&state);
        assert_eq!(m.effective(), Effective::Commands);
        assert!(m.rows().iter().any(|r| r.name == "Save"));

        m.query = "".into();
        let prev_len = m.rows().len();
        m.refresh(&state);
        assert_eq!(m.rows().len(), prev_len);

        let mut fresh = PaletteModel::default();
        fresh.begin(PaletteMode::Files);
        fresh.refresh(&state);
        assert!(fresh.rows().is_empty());
        drop(_write_guard);

        fresh.refresh(&state);
        assert_eq!(fresh.rows().len(), 5);
    }

    #[test]
    fn shows_an_indexing_status_and_the_open_tabs_while_the_first_scan_holds_the_lock() {
        let (_d, mut state) = state_with(VAULT);
        activate_tab(&mut state, "Ideas.md");
        let idx = state.indexer.index();
        let _held = idx.write();
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.refresh_with(&state, Some(7));
        assert_eq!(m.status().as_deref(), Some("Indexing... 7 notes"));
        assert_eq!(
            names(&m),
            vec!["Ideas.md"],
            "the open tabs are listed without the index"
        );
        m.query = "zzq".into();
        m.refresh_with(&state, Some(7));
        assert!(names(&m).is_empty());
        drop(_held);
        m.refresh_with(&state, None);
        assert_eq!(m.status(), None);
        assert_eq!(names(&m), vec!["Create note 'zzq'"]);
    }

    #[test]
    fn while_indexing_a_query_also_matches_the_notes_the_tree_has_loaded() {
        let (_d, mut state) = state_with(VAULT);
        for f in ["Fresh idea.md", "Planets.md", "photo.png"] {
            std::fs::write(state.vault_path(f), "x\n").expect("write");
        }
        let root = state.workspace.roots[0].clone();
        state.tree.invalidate(&root);
        state.tree.wait_idle();
        let not_indexed = tr("not indexed");
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "fresh".into();
        m.refresh_with(&state, Some(5));
        assert_eq!(names(&m), vec!["Fresh idea.md"]);
        assert_eq!(m.rows()[0].hint, not_indexed);
        assert_eq!(m.rows()[0].name_pos, vec![0, 1, 2, 3, 4]);
        assert_eq!(
            m.selected_file(),
            Some(state.vault_path("Fresh idea.md").as_path())
        );
        m.query = "plan".into();
        m.refresh_with(&state, Some(5));
        assert_eq!(names(&m), vec!["Plan.md", "Plan.md", "Planets.md"]);
        assert_eq!(
            m.rows().iter().map(|r| r.hint.as_str()).collect::<Vec<_>>(),
            vec!["", "", not_indexed],
            "indexed notes first, each note once"
        );
        m.query = "photo".into();
        m.refresh_with(&state, Some(5));
        assert!(names(&m).is_empty(), "only notes");
        m.query = "plan".into();
        m.refresh_with(&state, Some(5));
        assert_eq!(names(&m).len(), 3);
        std::fs::rename(state.vault_path("Planets.md"), state.vault_path("Moons.md")).expect("mv");
        state.tree.invalidate(&root);
        state.tree.wait_idle();
        m.refresh_with(&state, Some(5));
        assert_eq!(
            names(&m),
            vec!["Plan.md", "Plan.md"],
            "a reloaded folder shows without a new keystroke"
        );
        let idx = state.indexer.index();
        let held = idx.write();
        let mut fresh = PaletteModel::default();
        fresh.begin(PaletteMode::Files);
        fresh.query = "fresh".into();
        fresh.refresh_with(&state, Some(0));
        assert_eq!(names(&fresh), vec!["Fresh idea.md"], "no index lock needed");
        drop(held);
        m.query = "fresh".into();
        m.refresh_with(&state, None);
        assert_eq!(
            names(&m),
            vec!["Create note 'fresh'"],
            "after the scan: index only"
        );
    }

    #[test]
    fn candidates_are_rebuilt_at_most_every_150ms_unless_the_query_changed() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "plan".into();
        m.refresh(&state);
        assert_eq!(m.rows().len(), 2, "two plans");
        let p = state.vault_path("Projects/Plan B.md");
        std::fs::write(&p, "# Plan B\n").expect("write");
        state.indexer.file_changed(p);
        assert!(state.indexer.wait_idle(Duration::from_secs(10)));
        m.refresh(&state);
        assert!(m.throttled());
        assert_eq!(m.rows().len(), 2, "not rebuilt yet");
        m.query = "plan b".into();
        m.refresh(&state);
        assert!(m.rows().iter().any(|r| r.name == "Plan B.md"));
        m.query = "plan".into();
        m.refresh(&state);
        std::thread::sleep(Duration::from_millis(170));
        m.refresh(&state);
        assert!(!m.throttled());
        assert!(m.rows().iter().any(|r| r.name == "Plan B.md"));
    }

    fn first_file(m: &PaletteModel) -> Option<PathBuf> {
        m.rows().iter().find_map(|r| match &r.kind {
            RowKind::File(p) => Some(p.clone()),
            _ => None,
        })
    }

    fn offers_create(m: &PaletteModel) -> bool {
        m.rows()
            .iter()
            .any(|r| matches!(r.kind, RowKind::Create(_)))
    }

    fn query(m: &mut PaletteModel, state: &AppState, q: &str) {
        m.query = q.into();
        m.refresh(state);
    }

    #[test]
    fn decomposed_names_match_composed_queries_and_back() {
        let nfd = "U\u{308}bersicht/Cafe\u{301} Notizen.md";
        let (_d, state) = state_with(&[(nfd, "x\n"), ("Grüße.md", "x\n"), ("Other.md", "x\n")]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "übersicht café");
        assert_eq!(first_file(&m), Some(state.vault_path(nfd)));
        query(&mut m, &state, "Café Notizen");
        assert_eq!(first_file(&m), Some(state.vault_path(nfd)));
        assert!(!offers_create(&m), "the note exists");
        query(&mut m, &state, "gru\u{308}ße");
        assert_eq!(first_file(&m), Some(state.vault_path("Grüße.md")));
        assert!(!offers_create(&m));
    }

    #[test]
    fn words_match_in_any_order_and_dashes_match_spaces() {
        let mut files = VAULT.to_vec();
        files.push(("Inbox/Sub Note.md", "x\n"));
        let (_d, state) = state_with(&files);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "plan archive");
        assert_eq!(first_file(&m), Some(state.vault_path("Archive/Plan.md")));
        query(&mut m, &state, "sub-note");
        assert_eq!(first_file(&m), Some(state.vault_path("Inbox/Sub Note.md")));
        query(&mut m, &state, "note inbox");
        assert_eq!(first_file(&m), Some(state.vault_path("Inbox/Sub Note.md")));
    }

    #[test]
    fn an_exact_name_deep_in_the_tree_is_not_crowded_out() {
        let mut files: Vec<(String, String)> = (0..150)
            .map(|i| {
                (
                    format!("Plan {:02}-{:02}.md", i / 28 + 1, i % 28 + 1),
                    "x\n".into(),
                )
            })
            .collect();
        files.push((
            "Clients/Acme Corp/Meetings/2023/Q4/plan.md".into(),
            "x\n".into(),
        ));
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let (_d, state) = state_with(&refs);
        let deep = state.vault_path("Clients/Acme Corp/Meetings/2023/Q4/plan.md");
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "plan");
        assert_eq!(first_file(&m), Some(deep.clone()), "the exact name first");
        query(&mut m, &state, "acme plan");
        assert_eq!(first_file(&m), Some(deep));
    }

    #[test]
    fn code_files_are_found_when_the_tree_shows_other_files() {
        let (_d, mut state) = state_with(&[
            ("src/main.rs", "fn main() {}\n"),
            ("Notes.md", "x\n"),
        ]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "main");
        assert_eq!(first_file(&m), Some(state.vault_path("src/main.rs")));
        assert!(offers_create(&m), "main.rs is no note named main");
        query(&mut m, &state, "");
        assert!(
            m.rows()
                .iter()
                .all(|r| !matches!(&r.kind, RowKind::File(p) if p.ends_with("main.rs"))),
            "the empty list shows notes only"
        );
        state.config.show_other_files = false;
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "main");
        assert_eq!(first_file(&m), None);
    }

    #[test]
    fn a_long_path_is_found_by_its_name() {
        let deep = format!("{}Needle.md", "A rather long folder name/".repeat(24));
        let (_d, state) = state_with(&[(deep.as_str(), "x\n"), ("Other.md", "x\n")]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "needle");
        assert_eq!(first_file(&m), Some(state.vault_path(&deep)));
        assert!(m.rows()[0].name_pos == vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn several_roots_can_be_told_apart_by_root_name() {
        let (_d, state) = crate::test_support::state_with_roots(
            &["work", "home"],
            &[("work/Plan.md", "x\n"), ("home/Plan.md", "x\n")],
        );
        let work = state.workspace.roots[0].join("Plan.md");
        let home = state.workspace.roots[1].join("Plan.md");
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "work plan");
        assert_eq!(first_file(&m), Some(work));
        assert_eq!(m.rows()[0].dir, "work");
        query(&mut m, &state, "plan home");
        assert_eq!(first_file(&m), Some(home));
    }

    #[test]
    fn no_create_row_for_a_name_that_exists_in_a_hidden_folder() {
        let mut files = VAULT.to_vec();
        files.push(("assets/Diagram.md", "x\n"));
        let (_d, mut state) = state_with(&files);
        state.config.tree_hide_globs = vec!["assets".into()];
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "diagram");
        assert_eq!(first_file(&m), None);
        assert!(!offers_create(&m), "[[Diagram]] already resolves");
        query(&mut m, &state, "diagrams");
        assert!(offers_create(&m));
    }

    #[test]
    fn several_roots_and_a_long_path_keep_the_root_name() {
        let deep = format!("work/{}Needle.md", "A rather long folder name/".repeat(24));
        let (_d, state) = crate::test_support::state_with_roots(
            &["work", "home"],
            &[(deep.as_str(), "x\n"), ("home/Other.md", "x\n")],
        );
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "work needle");
        assert_eq!(
            first_file(&m),
            Some(state.workspace.roots[0].join(deep.trim_start_matches("work/")))
        );
    }

    #[test]
    fn folders_are_results_that_reveal_in_the_tree() {
        let (_d, mut state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "projects");
        let r = &m.rows()[0];
        assert_eq!(r.kind, RowKind::Folder(state.vault_path("Projects")));
        assert_eq!((r.name.as_str(), r.dir.as_str()), ("Projects", ""));
        assert_eq!(r.hint, tr("Folder"));
        m.activate(0, false, &mut state);
        assert!(
            matches!(state.commands.pop(), Some(Command::RevealInTree(p)) if p == state.vault_path("Projects"))
        );
        m.begin(PaletteMode::Files);
        m.refresh(&state);
        assert!(
            !m.rows()
                .iter()
                .any(|r| matches!(r.kind, RowKind::Folder(_))),
            "an empty query lists notes only"
        );
        state.config.quick_open_folders = false;
        query(&mut m, &state, "projects");
        assert!(
            !m.rows()
                .iter()
                .any(|r| matches!(r.kind, RowKind::Folder(_)))
        );
        assert!(!m.rows().is_empty(), "the notes inside still match");
    }

    #[test]
    fn hidden_folders_are_not_offered_but_stay_linkable() {
        let mut files = VAULT.to_vec();
        files.push(("assets/Diagram.md", "x\n"));
        files.push(("Projects/assets/Logo.md", "x\n"));
        let (_d, mut state) = state_with(&files);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "diagram");
        assert_eq!(first_file(&m), Some(state.vault_path("assets/Diagram.md")));
        state.config.tree_hide_globs = vec!["assets".into()];
        query(&mut m, &state, "diagram");
        assert_eq!(first_file(&m), None);
        query(&mut m, &state, "logo");
        assert_eq!(first_file(&m), None);
        query(&mut m, &state, "assets");
        assert!(
            !m.rows()
                .iter()
                .any(|r| matches!(r.kind, RowKind::Folder(_)))
        );
        let ix = state.indexer.index();
        let ix = ix.read();
        assert!(ix.resolve("Diagram", None).is_some(), "still indexed");
    }

    #[test]
    fn command_palette_does_not_build_file_candidates_or_wait_on_index() {
        let (_d, state) = state_with(VAULT);
        let ix_arc = state.indexer.index();
        let _held = ix_arc.write();

        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        m.refresh(&state);
        assert!(m.cands.is_empty());
        assert!(m.cands_gen.is_none());
        assert!(!m.rows().is_empty());
        assert_eq!(m.status(), None);
    }

    #[test]
    fn quick_open_empty_query_defers_full_candidate_build() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.refresh(&state);
        assert!(!m.rows().is_empty());
        assert!(m.cands.is_empty());
        assert!(m.cands_gen.is_none());

        m.query = "plan".into();
        m.refresh(&state);
        assert!(!m.cands.is_empty());
        assert!(m.cands_gen.is_some());
    }
}
