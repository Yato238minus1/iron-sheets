use crate::command::{Command, all_commands};
use crate::i18n::{Lang, fill, tr, trn};
use crate::keymap::{EDITOR_KEYS, Keymap, changes_text, command_of, id_and_title};
use crate::latest::Latest;
use crate::platform::Waker;
use crate::sidebar::search_model::{SearchModel, SearchRow, hit_text};
use crate::state::AppState;
use crate::tabs::Tabs;
use iron_sheets_core::FileKind;
use iron_sheets_core::fuzzy::{fuzzy_rank, fuzzy_rank_words, joined_words, query_words};
use iron_sheets_core::glob::ExcludeSet;
use iron_sheets_core::index::{Index, Indexer};
use iron_sheets_core::tree::TreeModel;
use iron_sheets_core::workspace::Workspace;
use parking_lot::RwLock;
use std::hash::{BuildHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;

pub const LIMIT: usize = 100;
const MAX_UNINDEXED: usize = 5_000;
const SYNC_MAX: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteMode {
    #[default]
    Files,
    Commands,
    Search,
    Workspaces {
        new_window: bool,
    },
    Templates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effective {
    Files,
    Commands,
    Tags,
    Workspaces,
    Templates,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RowKind {
    File(PathBuf),
    Folder(PathBuf),
    Create(String),
    Cmd(usize),
    Setting(usize),
    #[cfg(feature = "plugins")]
    PluginCmd(Arc<str>),
    Tag(String),
    Workspace(String),
    Template(PathBuf),
    Search(String),
    Hit {
        path: PathBuf,
        line: u32,
        col: u32,
        text: String,
    },
}

pub fn unavailable(kind: &RowKind, tabs: &Tabs) -> bool {
    matches!(kind, RowKind::Cmd(c) if command_of(*c, tabs).is_none())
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

struct RawCand {
    path: PathBuf,
    rel: String,
    stem: String,
    note: bool,
}

impl From<RawCand> for Cand {
    fn from(raw: RawCand) -> Cand {
        let RawCand {
            path,
            rel,
            stem,
            note,
        } = raw;
        Cand {
            path,
            name_off: name_off(&rel),
            note,
            stem_words: joined_words(&stem),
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

fn root_prefixes(roots: &[PathBuf], labels: &[(PathBuf, String)]) -> Vec<String> {
    if roots.len() < 2 {
        return vec![String::new(); roots.len()];
    }
    roots
        .iter()
        .map(|r| match labels.iter().find(|(p, _)| p == r) {
            Some((_, l)) => format!("{l}/"),
            None => r
                .file_name()
                .map(|n| format!("{}/", n.to_string_lossy()))
                .unwrap_or_default(),
        })
        .collect()
}

#[derive(Clone, PartialEq, Default)]
struct CandOpts {
    hide: Vec<String>,
    folders: bool,
    other: bool,
    labels: Vec<(PathBuf, String)>,
}

impl CandOpts {
    fn new(config: &iron_sheets_core::config::AppConfig, ws: &Workspace) -> CandOpts {
        CandOpts {
            hide: config.tree_hide_globs.clone(),
            folders: config.quick_open_folders,
            other: config.show_other_files,
            labels: ws
                .roots
                .iter()
                .enumerate()
                .filter(|_| ws.roots.len() > 1)
                .map(|(i, r)| (r.clone(), ws.root_label(i)))
                .collect(),
        }
    }

    fn sig(&self) -> u64 {
        let mut h = rustc_hash::FxHasher::default();
        self.hide.hash(&mut h);
        self.folders.hash(&mut h);
        self.other.hash(&mut h);
        self.labels.hash(&mut h);
        h.finish()
    }
}

struct RawAlias {
    path: PathBuf,
    rel: String,
    alias: String,
}

fn snapshot(ix: &Index, opts: &CandOpts) -> (Vec<RawCand>, Vec<RawAlias>) {
    let hidden = ExcludeSet::new(&opts.hide);
    let prefix = root_prefixes(ix.roots(), &opts.labels);
    let with_root = |root: u16, rel: &str| match prefix.get(root as usize) {
        Some(p) if !p.is_empty() => format!("{p}{rel}"),
        _ => rel.to_string(),
    };
    let mut cands = Vec::with_capacity(ix.len());
    cands.extend(
        ix.notes()
            .filter(|n| !hidden.matches_within(&n.rel))
            .map(|n| RawCand {
                path: n.path.clone(),
                rel: with_root(n.root, &n.rel),
                stem: n.stem.clone(),
                note: true,
            }),
    );
    cands.extend(ix.files().filter_map(|f| {
        let viewed = match FileKind::from_path(f.path) {
            k if k.is_viewed() || matches!(k, FileKind::Svg | FileKind::D2) => true,
            FileKind::Other | FileKind::Html if opts.other => false,
            _ => return None,
        };
        let stem = f.path.file_stem().filter(|_| !viewed);
        (!hidden.matches_within(f.rel)).then(|| RawCand {
            path: f.path.to_path_buf(),
            rel: with_root(f.root, f.rel),
            stem: stem.map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
            note: true,
        })
    }));
    if opts.folders {
        let mut seen = rustc_hash::FxHashSet::default();
        for f in ix.files().filter(|f| !hidden.matches_within(f.rel)) {
            let (mut rel, mut dir) = (f.rel, f.path.parent());
            while let (Some((d_rel, _)), Some(d)) = (rel.rsplit_once('/'), dir) {
                if !seen.insert((f.root, d_rel)) {
                    break;
                }
                let name = d_rel.rsplit('/').next().unwrap_or(d_rel);
                cands.push(RawCand {
                    path: d.to_path_buf(),
                    rel: with_root(f.root, d_rel),
                    stem: name.to_string(),
                    note: false,
                });
                (rel, dir) = (d_rel, d.parent());
            }
        }
    }
    let aliases = ix
        .notes()
        .filter(|n| !n.aliases.is_empty() && !hidden.matches_within(&n.rel))
        .flat_map(|n| {
            let rel = with_root(n.root, &n.rel);
            n.aliases.iter().map(move |a| RawAlias {
                path: n.path.clone(),
                rel: rel.clone(),
                alias: a.clone(),
            })
        })
        .collect();
    (cands, aliases)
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

fn open_rows(ix: Option<&Index>, opts: &CandOpts, tabs: &Tabs) -> Vec<Row> {
    let mut rows = Vec::new();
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
    let hidden = ExcludeSet::new(&opts.hide);
    for n in ix.into_iter().flat_map(Index::notes) {
        if rows.len() >= LIMIT {
            break;
        }
        if !hidden.matches_within(&n.rel) && seen.insert(n.path.clone()) {
            rows.push(row_for_path(ix, &n.path, "", false));
        }
    }
    rows
}

fn outside_rows(roots: &[PathBuf], tabs: &Tabs) -> Vec<Row> {
    let mut seen = rustc_hash::FxHashSet::default();
    let open = tabs.tabs.iter().filter(|t| !t.is_empty());
    open.map(|t| (&t.path, tr("open")))
        .chain(tabs.recent.iter().map(|p| (p, tr("recent"))))
        .chain(tabs.closed.iter().rev().map(|c| (&c.path, tr("closed"))))
        .filter(|(p, _)| !roots.iter().any(|r| p.starts_with(r)) && seen.insert(*p))
        .map(|(p, hint)| row_for_path(None, p, hint, tabs.is_untitled(p)))
        .collect()
}

type RankKey = (Effective, String, u64, u64, bool, Lang);

const REBUILD_EVERY: std::time::Duration = std::time::Duration::from_millis(150);

const RECENT_COMMANDS: usize = 5;

const MAX_HIT_ROWS: usize = 500;

const HIT_LEAD: usize = 24;

fn hit_rows(content: &SearchModel) -> Vec<Row> {
    content
        .rows()
        .iter()
        .filter_map(|r| match *r {
            SearchRow::Hit(g, h) => Some((content.group(g), h)),
            SearchRow::File(_) => None,
        })
        .map(|(grp, h)| {
            let hit = &grp.hits[h];
            let t = hit_text(hit);
            let (s, e) = t.matched.unwrap_or((0, 0));
            let lead = t.text[..s].chars().count();
            let cut = if lead > HIT_LEAD { lead - 8 } else { 0 };
            let dir = if cut > 0 {
                std::iter::once('…')
                    .chain(t.text.chars().skip(cut))
                    .collect()
            } else {
                t.text.to_string()
            };
            let from = lead - cut + usize::from(cut > 0);
            let n = t.text[s..e].chars().count();
            Row {
                kind: RowKind::Hit {
                    path: grp.path.to_path_buf(),
                    line: hit.line,
                    col: hit.col,
                    text: hit.matched().to_string(),
                },
                name: format!("{}:{}", grp.name, hit.line + 1),
                dir,
                name_pos: Vec::new(),
                dir_pos: (from..from + n).map(|p| p as u32).collect(),
                hint: grp.dir.clone(),
            }
        })
        .collect()
}

type Loaded = (u64, Arc<[PathBuf]>);

#[derive(Clone)]
struct Job {
    query: String,
    key: u64,
    opts: CandOpts,
    roots: Vec<PathBuf>,
    loaded: Option<Loaded>,
    outside: Vec<Row>,
}

#[derive(Default)]
struct Ranker {
    cands: Vec<Cand>,
    alias_notes: Vec<String>,
    key: Option<u64>,
    pool: Vec<u32>,
    pool_q: Vec<char>,
    unindexed: Vec<(PathBuf, String, String)>,
    unindexed_key: Option<(Option<u64>, u64)>,
}

impl Ranker {
    fn load(&mut self, (raw, aliases): (Vec<RawCand>, Vec<RawAlias>), key: u64) {
        self.cands = raw.into_iter().map(Cand::from).collect();
        self.alias_notes = aliases
            .into_iter()
            .map(|a| {
                self.cands.push(Cand::from(RawCand {
                    path: a.path,
                    stem: a.alias.clone(),
                    rel: a.alias,
                    note: true,
                }));
                let last = self.cands.len() - 1;
                self.cands[last].name_off = 0;
                a.rel
            })
            .collect();
        self.key = Some(key);
        self.pool_q.clear();
    }

    fn sync_unindexed(&mut self, job: &Job) {
        let key = job.loaded.as_ref().map(|l| (self.key, l.0));
        if self.unindexed_key == key {
            return;
        }
        self.unindexed_key = key;
        let files = job.loaded.as_ref().map_or(&[][..], |l| &*l.1);
        let prefixes = root_prefixes(&job.roots, &job.opts.labels);
        let known: rustc_hash::FxHashSet<u64> = if files.is_empty() {
            Default::default()
        } else {
            self.cands.iter().map(|c| path_key(&c.path)).collect()
        };
        self.unindexed = files
            .iter()
            .filter(|p| !known.contains(&path_key(p)))
            .filter_map(|p| {
                let rel = rel_in(&job.roots, &prefixes, p)?;
                let stem = p.file_stem().map(|s| s.to_string_lossy());
                let words = joined_words(stem.as_deref().unwrap_or(""));
                Some((p.clone(), rel, words))
            })
            .take(MAX_UNINDEXED)
            .collect();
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

    fn rank(&mut self, job: &Job, resolves: impl FnOnce(&str) -> bool) -> Vec<Row> {
        let qt = job.query.as_str();
        self.update_pool(qt);
        self.sync_unindexed(job);
        let mut rows = Vec::new();
        let mut scores = Vec::new();
        let nq = NameQuery::new(qt);
        let alias_from = self.cands.len() - self.alias_notes.len();
        let aliased = !self.alias_notes.is_empty();
        let mut listed = rustc_hash::FxHashSet::default();
        for (i, m) in fuzzy_rank_words(
            qt,
            self.pool.iter().map(|&i| {
                let c = &self.cands[i as usize];
                let mut bonus = nq.bonus(&c.stem_words);
                if i as usize >= alias_from {
                    bonus = (bonus - 500).max(0);
                }
                (i as usize, c.rel.as_str(), bonus)
            }),
            if aliased { 2 * LIMIT } else { LIMIT },
        ) {
            let c = &self.cands[i];
            if aliased && !listed.insert(c.path.as_path()) {
                continue;
            }
            rows.push(if let Some(a) = i.checked_sub(alias_from) {
                let note = &self.alias_notes[a];
                let kind = RowKind::File(c.path.clone());
                match_row(kind, note, name_off(note), &[], &c.rel)
            } else {
                let (kind, hint) = if c.note {
                    (RowKind::File(c.path.clone()), "")
                } else {
                    (RowKind::Folder(c.path.clone()), tr("Folder"))
                };
                match_row(kind, &c.rel, c.name_off, &m.positions, hint)
            });
            scores.push(m.score);
        }
        let outside: Vec<(&Row, String)> = job
            .outside
            .iter()
            .map(|r| {
                let stem = Path::new(&r.name).file_stem().map(|s| s.to_string_lossy());
                (r, joined_words(stem.as_deref().unwrap_or("")))
            })
            .collect();
        let found = outside
            .iter()
            .map(|(r, words)| (*r, r.name.as_str(), nq.bonus(words)));
        for (r, m) in fuzzy_rank_words(qt, found, LIMIT) {
            let at = scores.partition_point(|s| *s > m.score);
            let name_pos = m.positions.to_vec();
            scores.insert(at, m.score);
            rows.insert(
                at,
                Row {
                    name_pos,
                    ..r.clone()
                },
            );
        }
        rows.truncate(LIMIT);
        if job.loaded.is_some() && rows.len() < LIMIT {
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
        if job.loaded.is_none()
            && !self.pool.iter().any(|&i| exists(&self.cands[i as usize]))
            && !resolves(qt)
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
}

struct Request {
    seq: u64,
    job: Job,
    index: Arc<RwLock<Index>>,
}

type Worker = Latest<Request, (u64, Vec<Row>)>;

fn spawn_worker() -> Option<Worker> {
    let mut ranker = Ranker::default();
    Latest::spawn("quick-open", move |req: Request| {
        let job = req.job;
        if ranker.key != Some(job.key) {
            let raw = snapshot(&req.index.read(), &job.opts);
            ranker.load(raw, job.key);
        }
        if job.query.is_empty() {
            return (req.seq, Vec::new());
        }
        let rows = ranker.rank(&job, |q| req.index.read().resolve(q, None).is_some());
        (req.seq, rows)
    })
}

#[derive(Default)]
pub struct PaletteModel {
    pub open: bool,
    pub create_hint: String,
    pub mode: PaletteMode,
    pub query: String,
    pub open_seq: u32,
    sel: usize,
    ranker: Ranker,
    worker: Option<Worker>,
    seq: u64,
    pub(crate) pending: Option<(u64, String)>,
    large: bool,
    index_key: Option<u64>,
    index_key_at: Option<std::time::Instant>,
    opts: CandOpts,
    throttled: bool,
    indexing: Option<u32>,
    loaded: Option<Loaded>,
    rows: Vec<Row>,
    shown: Option<(Effective, String)>,
    enter: Option<bool>,
    last: Option<RankKey>,
    pub rebind: Option<usize>,
    note: Option<String>,
    content: SearchModel,
    hits: Vec<Row>,
    hits_rev: u64,
    name_n: usize,
    wake: Option<std::time::Duration>,
    workspaces: (Vec<String>, String),
    templates: (PathBuf, String, Option<u64>),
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
        self.pending = None;
        self.shown = None;
        self.enter = None;
        self.rebind = None;
        self.note = None;
        self.reset_search();
    }

    pub fn begin_workspaces(&mut self, names: Vec<String>, current: String, new_window: bool) {
        self.begin(PaletteMode::Workspaces { new_window });
        self.sel = names
            .iter()
            .position(|n| !new_window && *n != current)
            .unwrap_or(0);
        self.workspaces = (names, current);
    }

    pub fn begin_templates(&mut self, dir: PathBuf, label: String) {
        self.begin(PaletteMode::Templates);
        self.templates = (dir, label, None);
        self.rows.clear();
    }

    fn refresh_templates(&mut self, indexer: &Indexer) {
        let st = indexer.status();
        let ix = indexer.index();
        let Some(ix) = ix.try_read() else { return };
        self.indexing = st.scanning.then_some(st.notes);
        let shown = Some((Effective::Templates, self.query.clone()));
        let generation = Some(ix.generation());
        if self.shown == shown && self.templates.2 == generation {
            return;
        }
        let dir = &self.templates.0;
        let mut found: Vec<(&str, &Path)> = ix
            .notes()
            .filter(|n| n.kind == FileKind::Markdown && n.path.parent() == Some(dir))
            .map(|n| (n.stem.as_str(), n.path.as_path()))
            .collect();
        found.sort_unstable();
        let named = found.iter().map(|&(name, path)| ((name, path), name));
        self.rows = fuzzy_rank(self.query.trim(), named, LIMIT)
            .into_iter()
            .map(|((name, path), m)| Row {
                kind: RowKind::Template(path.to_path_buf()),
                name: name.to_string(),
                dir: String::new(),
                name_pos: m.positions.to_vec(),
                dir_pos: Vec::new(),
                hint: String::new(),
            })
            .collect();
        self.shown = shown;
        self.templates.2 = generation;
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
    }

    fn refresh_workspaces(&mut self) {
        let shown = Some((Effective::Workspaces, self.query.clone()));
        if self.shown == shown {
            return;
        }
        let (names, current) = &self.workspaces;
        let ranked = fuzzy_rank(
            self.query.trim(),
            names.iter().map(|n| (n, n.as_str())),
            names.len(),
        );
        self.rows = ranked
            .into_iter()
            .map(|(n, m)| Row {
                kind: RowKind::Workspace(n.clone()),
                name: n.clone(),
                dir: String::new(),
                name_pos: m.positions.to_vec(),
                dir_pos: Vec::new(),
                hint: if n == current {
                    tr("current").into()
                } else {
                    String::new()
                },
            })
            .collect();
        self.shown = shown;
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
    }

    pub fn close(&mut self) {
        self.open = false;
        self.enter = None;
        self.reset_search();
    }

    fn reset_search(&mut self) {
        self.content = SearchModel::default();
        self.content.max_hits = Some(MAX_HIT_ROWS);
        self.hits.clear();
        self.hits_rev = 0;
        self.name_n = 0;
        self.wake = None;
    }

    pub fn repaint_after(&self) -> Option<std::time::Duration> {
        self.wake
    }

    pub fn effective(&self) -> Effective {
        self.eff().0
    }

    fn eff(&self) -> (Effective, &str) {
        let q = self.query.as_str();
        match self.mode {
            PaletteMode::Commands => (Effective::Commands, q.strip_prefix('>').unwrap_or(q)),
            PaletteMode::Search => (Effective::Files, q),
            PaletteMode::Workspaces { .. } => (Effective::Workspaces, q),
            PaletteMode::Templates => (Effective::Templates, q),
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
        if self.mode == PaletteMode::Search {
            return tr("Search file names and note contents");
        }
        if self.mode == (PaletteMode::Workspaces { new_window: true }) {
            return tr("Open a workspace in a new window...");
        }
        match self.eff().0 {
            Effective::Commands => tr("Run a command..."),
            Effective::Tags => tr("Search a tag..."),
            Effective::Workspaces => tr("Switch to a workspace..."),
            Effective::Templates => tr("Insert a template..."),
            Effective::Files => tr("Open note (type > for commands, # for tags)"),
        }
    }

    pub fn footer(&self) -> &'static str {
        match self.eff().0 {
            Effective::Commands => {
                tr("Enter run  |  Alt+Enter set shortcut  |  right-click more  |  Esc close")
            }
            Effective::Tags => tr("Enter search  |  Esc close"),
            Effective::Workspaces
                if self.mode == (PaletteMode::Workspaces { new_window: true }) =>
            {
                tr("Enter open  |  Esc close")
            }
            Effective::Workspaces => tr("Enter switch  |  Ctrl+Enter new window  |  Esc close"),
            Effective::Files => tr("Enter open  |  Ctrl+Enter new tab  |  Esc close"),
            Effective::Templates => tr("Enter insert  |  Esc close"),
        }
    }

    pub fn status(&self) -> Option<String> {
        if let Some(c) = self.rebind {
            return Some(fill(
                tr("Press the new shortcut for {command} (Esc cancels)"),
                &[("command", tr(id_and_title(c).1))],
            ));
        }
        let none = self.mode == PaletteMode::Templates
            && self.rows.is_empty()
            && self.query.is_empty()
            && self.shown.is_some()
            && self.indexing.is_none();
        self.note
            .clone()
            .or_else(|| {
                none.then(|| {
                    fill(
                        tr("No Markdown notes in the template folder {folder}"),
                        &[("folder", &self.templates.1)],
                    )
                })
            })
            .or_else(|| {
                self.indexing
                    .map(|n| trn("Indexing... {n} note", "Indexing... {n} notes", n as usize))
            })
            .or_else(|| {
                (self.mode == PaletteMode::Search && !self.content.query.is_empty())
                    .then(|| self.content.status_text())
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
        self.note = Some(fill(text, &[("command", tr(id_and_title(cmd).1))]));
        self.last = None;
    }

    pub fn throttled(&self) -> bool {
        self.throttled
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn press_enter(&mut self, new_tab: bool) {
        self.enter = Some(new_tab);
    }

    pub fn take_enter(&mut self) -> Option<bool> {
        let (eff, q) = self.eff();
        let settled = self
            .shown
            .as_ref()
            .is_some_and(|(e, shown)| *e == eff && shown == q);
        let hits_due = self.mode == PaletteMode::Search
            && self.rows.is_empty()
            && !self.content.query.is_empty()
            && !self.content.status_finished();
        let notes_due = matches!(eff, Effective::Files | Effective::Templates)
            && self.rows.is_empty()
            && (self.indexing.is_some() || self.throttled);
        if settled && !hits_due && !notes_due {
            self.enter.take()
        } else {
            None
        }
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
        self.enter = None;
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
        if matches!(self.mode, PaletteMode::Workspaces { .. }) {
            return self.refresh_workspaces();
        }
        if self.mode == PaletteMode::Templates {
            return self.refresh_templates(&state.indexer);
        }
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
        let st = state.indexer.status();
        let first = self.shown.is_none();
        self.refresh_with_parts(
            (&state.indexer, &state.waker),
            &state.tabs,
            &state.keymap,
            &state.config,
            (&state.tree, &state.workspace),
            st.scanning.then_some(st.notes),
        );
        if first {
            self.create_hint = crate::command::new_link_dir(
                &state.workspace,
                (state.tabs.active_path()).filter(|p| !state.tabs.is_untitled(p)),
            )
            .map(|(l, _)| fill(tr("in {folder}"), &[("folder", &l)]))
            .unwrap_or_default();
        }
        if first
            && self.sel == 0
            && self.mode == PaletteMode::Files
            && self.query.trim().is_empty()
            && self.rows.len() > 1
            && matches!(&self.rows[0].kind, RowKind::File(p) if Some(p.as_path()) == state.tabs.active_path())
        {
            self.sel = 1;
        }
        self.search_content(state);
    }

    fn search_content<U>(&mut self, state: &AppState<U>) {
        if self.mode != PaletteMode::Search {
            return;
        }
        let now = std::time::Instant::now();
        let q = self.query.trim();
        if self.content.query != q {
            self.content.query = q.to_string();
            self.content.query_edited(now);
            self.hits.clear();
            self.hits_rev = self.content.rev();
            self.rows.truncate(self.name_n);
            self.sel = self.sel.min(self.rows.len().saturating_sub(1));
        }
        self.wake = self.content.schedule(state, false, now);
        self.content.poll(&state.workspace.roots);
        if self.content.rev() == self.hits_rev {
            return;
        }
        self.hits_rev = self.content.rev();
        self.hits = hit_rows(&self.content);
        let keep = self
            .rows
            .get(self.sel)
            .filter(|_| self.sel >= self.name_n)
            .map(|r| r.kind.clone());
        self.rows.truncate(self.name_n);
        self.rows.extend(self.hits.iter().cloned());
        if let Some(i) = keep.and_then(|k| self.rows.iter().position(|r| r.kind == k)) {
            self.sel = i;
        }
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
    }

    #[cfg(test)]
    fn refresh_with<U>(&mut self, state: &AppState<U>, scanning: Option<u32>) {
        self.refresh_with_parts(
            (&state.indexer, &state.waker),
            &state.tabs,
            &state.keymap,
            &state.config,
            (&state.tree, &state.workspace),
            scanning,
        );
        self.search_content(state);
    }

    fn refresh_with_parts(
        &mut self,
        (indexer, waker): (&Indexer, &Arc<dyn Waker>),
        tabs: &Tabs,
        keymap: &Keymap,
        config: &iron_sheets_core::config::AppConfig,
        (tree, ws): (&TreeModel, &Workspace),
        scanning: Option<u32>,
    ) {
        let roots = &ws.roots;
        self.poll_worker();
        let recent = &config.palette_recent;
        let (eff, q) = self.eff();
        let q = q.to_string();
        let ix_arc = indexer.index();
        let ix = ix_arc.try_read();
        let scanning = scanning.or((ix.is_none() && self.index_key.is_none()).then_some(0));
        self.indexing = scanning.map(|n| n.max(ix.as_ref().map_or(0, |ix| ix.len() as u32)));
        if eff == Effective::Files && self.pending.as_ref().is_some_and(|p| p.1 == q) {
            return;
        }
        let gen_ = match (&ix, self.index_key) {
            (Some(ix), known) => {
                self.large = ix.file_count() > SYNC_MAX;
                let opts = CandOpts::new(config, ws);
                let key = ix.generation() ^ opts.sig().rotate_left(17);
                self.throttled = known != Some(key)
                    && self.opts == opts
                    && self
                        .index_key_at
                        .is_some_and(|t| t.elapsed() < REBUILD_EVERY);
                let same_query = self.last.as_ref().is_some_and(|l| l.0 == eff && l.1 == q);
                match known {
                    Some(_) if self.throttled && same_query => return,
                    Some(old) if self.throttled && self.large && indexer.partial() => old,
                    _ => {
                        self.throttled = false;
                        if known != Some(key) {
                            self.index_key = Some(key);
                            self.index_key_at = Some(std::time::Instant::now());
                            self.opts = opts;
                        }
                        key
                    }
                }
            }
            (None, known) => {
                if eff == Effective::Tags
                    || (known.is_some()
                        && eff == Effective::Files
                        && (q.trim().is_empty() || (!self.large && self.ranker.key != known)))
                {
                    self.throttled = true;
                    return;
                }
                known.unwrap_or(0)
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
        } else if eff == Effective::Commands {
            let mut h = rustc_hash::FxHasher::default();
            if q.trim().is_empty() {
                recent.hash(&mut h);
            }
            keymap.off.hash(&mut h);
            (config.module_pdf, config.render_mermaid).hash(&mut h);
            #[cfg(feature = "plugins")]
            self.plugin_gen.hash(&mut h);
            h.finish()
        } else if eff == Effective::Files && self.indexing.is_some() {
            tree.rows_gen()
        } else {
            0
        };
        let lang = crate::i18n::current();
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
        self.pending = None;
        let rows = match eff {
            Effective::Files => {
                let empty = q.trim().is_empty();
                if self.indexing.is_none() || empty {
                    self.loaded = None;
                } else if self.loaded.as_ref().is_none_or(|l| l.0 != sig) {
                    let notes = tree.loaded_files().filter(|e| e.kind.is_note());
                    self.loaded = Some((sig, notes.map(|e| e.path.clone()).collect()));
                }
                let job = Job {
                    query: q.trim().to_string(),
                    key: gen_,
                    opts: self.opts.clone(),
                    roots: roots.clone(),
                    loaded: self.loaded.clone(),
                    outside: outside_rows(roots, tabs),
                };
                if empty {
                    if self.large && ix.is_some() && !indexer.partial() {
                        self.request(job, &ix_arc, waker);
                    }
                    open_rows(ix.as_deref(), &self.opts, tabs)
                } else if self.large && self.request(job.clone(), &ix_arc, waker) {
                    self.pending = Some((self.seq, q));
                    return;
                } else {
                    if self.ranker.key != Some(gen_)
                        && let Some(ix) = &ix
                    {
                        self.ranker.load(snapshot(ix, &self.opts), gen_);
                    }
                    self.ranker.rank(&job, |q| {
                        ix.as_ref().is_some_and(|ix| ix.resolve(q, None).is_some())
                    })
                }
            }
            Effective::Commands => {
                let cmds = all_commands();
                let sets = crate::setting_cmds::setting_cmds();
                let set_titles: Vec<String> = sets
                    .iter()
                    .map(crate::setting_cmds::SettingCmd::title)
                    .collect();
                let mut cfg = config.clone();
                let mut mk = |kind: RowKind, pos: Vec<u32>| {
                    let mut dir = String::new();
                    let (name, hint) = match &kind {
                        RowKind::Setting(i) => {
                            dir = tr(sets[*i].section().title()).to_string();
                            (
                                set_titles[*i].clone(),
                                sets[*i].state_hint(&mut cfg).to_string(),
                            )
                        }
                        #[cfg(feature = "plugins")]
                        RowKind::PluginCmd(id) => self
                            .plugin_cmds
                            .iter()
                            .find(|c| c.id == *id)
                            .map(|c| (c.title.clone(), c.plugin.clone()))
                            .unwrap_or_default(),
                        RowKind::Cmd(i) => (
                            tr(id_and_title(*i).1).to_string(),
                            keymap.hint(*i).to_string(),
                        ),
                        _ => Default::default(),
                    };
                    Row {
                        kind,
                        name,
                        dir,
                        name_pos: pos,
                        dir_pos: Vec::new(),
                        hint,
                    }
                };
                let aliases = crate::command::TITLE_ALIASES
                    .iter()
                    .filter_map(|(id, old)| {
                        cmds.iter()
                            .position(|c| c.id == *id && !crate::command::hidden(config, c.id))
                            .map(|i| ((RowKind::Cmd(i), true), tr(old)))
                    });
                let editor = EDITOR_KEYS
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| changes_text(e.id))
                    .map(|(i, e)| (cmds.len() + i, e.title));
                let titles = cmds
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| !crate::command::hidden(config, c.id))
                    .map(|(i, c)| (i, c.title))
                    .chain(editor);
                let shown = titles
                    .clone()
                    .map(|(i, t)| ((RowKind::Cmd(i), false), tr(t)))
                    .chain(
                        set_titles
                            .iter()
                            .enumerate()
                            .filter(|&(i, _)| sets[i].offered(config))
                            .map(|(i, t)| ((RowKind::Setting(i), false), t.as_str())),
                    );
                #[cfg(feature = "plugins")]
                let shown = shown.chain(
                    self.plugin_cmds
                        .iter()
                        .map(|c| ((RowKind::PluginCmd(c.id.clone()), false), c.title.as_str())),
                );
                let english = titles
                    .filter(|_| crate::i18n::current() != crate::i18n::Lang::En)
                    .map(|(i, t)| ((RowKind::Cmd(i), true), t));
                let shown = shown.chain(aliases.chain(english).filter(|_| !q.trim().is_empty()));
                let mut seen = rustc_hash::FxHashSet::default();
                let ranked: Vec<(RowKind, Vec<u32>)> = fuzzy_rank(&q, shown, LIMIT)
                    .into_iter()
                    .filter(|((k, _), _)| seen.insert(k.clone()))
                    .map(|((k, alias), m)| {
                        (
                            k,
                            if alias {
                                Vec::new()
                            } else {
                                m.positions.to_vec()
                            },
                        )
                    })
                    .collect();
                if q.trim().is_empty() {
                    let top: Vec<RowKind> = recent
                        .iter()
                        .filter_map(|id| {
                            let found = keymap.index_of(id).map(RowKind::Cmd).or_else(|| {
                                sets.iter()
                                    .position(|c| c.id == *id && c.offered(config))
                                    .map(RowKind::Setting)
                            });
                            #[cfg(feature = "plugins")]
                            let found = found.or_else(|| {
                                self.plugin_cmds
                                    .iter()
                                    .find(|c| *c.id == *id)
                                    .map(|c| RowKind::PluginCmd(c.id.clone()))
                            });
                            found
                        })
                        .collect();
                    let mut rows: Vec<Row> = top
                        .iter()
                        .map(|k| {
                            let r = mk(k.clone(), Vec::new());
                            Row {
                                dir: if r.dir.is_empty() {
                                    tr("recent").into()
                                } else {
                                    format!("{} · {}", tr("recent"), r.dir)
                                },
                                ..r
                            }
                        })
                        .collect();
                    rows.extend(
                        ranked
                            .into_iter()
                            .filter(|(k, _)| !top.contains(k))
                            .map(|(k, pos)| mk(k, pos)),
                    );
                    rows.truncate(LIMIT);
                    rows
                } else if ranked.is_empty() {
                    let q = q.trim().to_string();
                    vec![Row {
                        name: fill(tr("Search notes for '{text}'"), &[("text", &q)]),
                        kind: RowKind::Search(q),
                        dir: String::new(),
                        name_pos: Vec::new(),
                        dir_pos: Vec::new(),
                        hint: String::new(),
                    }]
                } else {
                    ranked.into_iter().map(|(k, pos)| mk(k, pos)).collect()
                }
            }
            Effective::Workspaces | Effective::Templates => return,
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
        self.set_rows(rows, eff, q);
    }

    fn set_rows(&mut self, mut rows: Vec<Row>, eff: Effective, q: String) {
        let mut keep = None;
        if self.mode == PaletteMode::Search {
            let words: Vec<String> = query_words(&q)
                .into_iter()
                .map(|w| w.into_iter().collect())
                .collect();
            rows.retain(|r| match r.kind {
                RowKind::File(_) | RowKind::Folder(_) => {
                    let hay = query_words(&format!("{}/{}", r.dir, r.name))
                        .into_iter()
                        .map(|w| w.into_iter().collect::<String>())
                        .collect::<Vec<_>>()
                        .join(" ");
                    words.iter().all(|w| hay.contains(w.as_str()))
                }
                RowKind::Create(_) => false,
                _ => true,
            });
            self.name_n = rows.len();
            rows.extend(self.hits.iter().cloned());
            keep = (self.shown.as_ref() == Some(&(eff, q.clone())))
                .then(|| self.rows.get(self.sel).map(|r| r.kind.clone()))
                .flatten();
        }
        self.rows = rows;
        self.shown = Some((eff, q));
        if let Some(i) = keep.and_then(|k| self.rows.iter().position(|r| r.kind == k)) {
            self.sel = i;
        }
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
    }

    fn request(&mut self, job: Job, index: &Arc<RwLock<Index>>, waker: &Arc<dyn Waker>) -> bool {
        if self.worker.is_none() {
            self.worker = spawn_worker();
        }
        let Some(w) = &self.worker else {
            return false;
        };
        self.seq += 1;
        let wake = (!job.query.is_empty()).then(|| waker.clone());
        let req = Request {
            seq: self.seq,
            job,
            index: index.clone(),
        };
        w.request(req, wake);
        true
    }

    fn poll_worker(&mut self) {
        while let Some(answer) = self.worker.as_ref().map(Latest::try_recv) {
            match answer {
                Ok((seq, rows)) => {
                    if let Some((_, q)) = self.pending.take_if(|p| p.0 == seq) {
                        self.set_rows(rows, Effective::Files, q);
                    }
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    if self.pending.take().is_some() {
                        self.note = Some(tr("The search stopped. Type to try again.").into());
                    }
                }
            }
        }
    }

    pub fn activate<U>(&mut self, i: usize, new_tab: bool, state: &mut AppState<U>) {
        if let Some(RowKind::Cmd(c)) = self.rows.get(i).map(|r| &r.kind)
            && command_of(*c, &state.tabs).is_none()
        {
            state.status.info(fill(
                tr("{command} is not available here"),
                &[("command", tr(id_and_title(*c).1))],
            ));
            self.close();
            return;
        }
        let id = match self.rows.get(i).map(|r| &r.kind) {
            Some(RowKind::Cmd(c)) => Some(id_and_title(*c).0),
            Some(RowKind::Setting(c)) => Some(crate::setting_cmds::setting_cmds()[*c].id.as_str()),
            #[cfg(feature = "plugins")]
            Some(RowKind::PluginCmd(id)) => Some(id.as_ref()),
            _ => None,
        };
        if let Some(id) = id {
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
            RowKind::Folder(p) => {
                commands.push(Command::RevealInTree(p.clone()));
                let name = p.file_name().unwrap_or_default();
                if let Some(note) = [".md", ".typ"]
                    .iter()
                    .map(|e| {
                        let mut n = name.to_os_string();
                        n.push(e);
                        p.join(n)
                    })
                    .find(|n| n.is_file())
                {
                    commands.push(Command::OpenPath {
                        path: note,
                        new_tab,
                        line: None,
                    });
                }
            }
            RowKind::Create(name) => {
                commands.push(Command::CreateLinkedNote {
                    note: name.clone(),
                    from: tabs.active_path().map(Path::to_path_buf),
                    new_tab,
                });
            }
            RowKind::Cmd(c) => {
                if let Some(cmd) = command_of(*c, tabs) {
                    commands.push(cmd);
                }
            }
            RowKind::Setting(i) => {
                if let Some(c) = crate::setting_cmds::setting_cmds().get(*i) {
                    commands.push(c.command());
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
            RowKind::Workspace(n) => {
                let new_window = self.mode == (PaletteMode::Workspaces { new_window: true });
                commands.push(if new_window || new_tab {
                    Command::OpenWorkspaceWindow(n.clone())
                } else {
                    Command::SwitchWorkspace(n.clone())
                });
            }
            #[cfg(feature = "calendar")]
            RowKind::Template(p) => commands.push(Command::InsertTemplateFile(p.clone())),
            #[cfg(not(feature = "calendar"))]
            RowKind::Template(_) => {}
            RowKind::Search(q) => commands.push(Command::GlobalSearch {
                query: Some(q.clone()),
            }),
            RowKind::Hit {
                path,
                line,
                col,
                text,
            } => commands.push(Command::OpenHit {
                path: path.clone(),
                new_tab,
                line: *line,
                col: *col,
                text: text.clone(),
            }),
        }
        self.close();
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
    fn a_command_that_cannot_run_now_is_marked_and_says_so_on_enter() {
        let (_d, mut state) = state_with(&[]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        m.query = "reopen closed tab".into();
        m.refresh(&state);
        let c = cmd_index("tab.reopen");
        let i = m
            .rows()
            .iter()
            .position(|r| r.kind == RowKind::Cmd(c))
            .expect("row");
        assert!(unavailable(&m.rows()[i].kind, &state.tabs));
        m.activate(i, false, &mut state);
        assert!(state.commands.is_empty());
        assert!(
            state
                .status
                .msgs
                .iter()
                .any(|s| s.text.contains("not available")),
            "{:?}",
            state
                .status
                .msgs
                .iter()
                .map(|s| &s.text)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn editor_actions_are_listed_with_their_key_and_run_only_where_they_fit() {
        use crate::keymap::editor_index;
        use iron_sheets_core::config::ViewMode;
        let (_d, mut state) = state_with(&[("a.md", ""), ("b.typ", "")]);
        let mut m = PaletteModel::default();
        let mut row = |state: &AppState, query: &str| {
            m.begin(PaletteMode::Commands);
            m.query = query.into();
            m.refresh(state);
            m.rows()[0].clone()
        };
        activate_tab(&mut state, "a.md");
        let bold = row(&state, "bold");
        let entry = all_commands().len() + editor_index("editor.bold").expect("key");
        assert_eq!(bold.kind, RowKind::Cmd(entry));
        assert_eq!((&*bold.name, &*bold.hint), ("Editor: bold", "Ctrl+Shift+B"));
        assert!(!unavailable(&bold.kind, &state.tabs));
        assert_eq!(row(&state, "checkbox").name, "Editor: toggle checkbox");
        let down = row(&state, "editor move line down").kind;
        activate_tab(&mut state, "b.typ");
        assert!(unavailable(&bold.kind, &state.tabs), "no bold in Typst");
        assert!(!unavailable(&down, &state.tabs));
        state.tabs.active_tab_mut().expect("tab").view = ViewMode::Preview;
        assert!(unavailable(&down, &state.tabs), "no editor in Preview");
        for e in EDITOR_KEYS.iter().filter(|e| !changes_text(e.id)) {
            assert_ne!(row(&state, e.title).name, e.title);
        }
        m.start_rebind(entry, &mut state);
        assert!(m.status().is_some_and(|s| s.contains("Editor: bold")));
    }

    #[test]
    fn no_matching_command_offers_a_search_for_the_text() {
        let (_d, mut state) = state_with(&[]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        m.query = "qqqzzzxx".into();
        m.refresh(&state);
        assert_eq!(m.rows().len(), 1);
        assert!(m.rows()[0].name.contains("qqqzzzxx"));
        m.activate(0, false, &mut state);
        assert!(matches!(
            &state.commands[..],
            [Command::GlobalSearch { query: Some(q) }] if q == "qqqzzzxx"
        ));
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

    fn settle(m: &mut PaletteModel, state: &AppState, scanning: Option<u32>) {
        let t = std::time::Instant::now();
        m.refresh_with(state, scanning);
        while m.pending.is_some() || m.throttled {
            assert!(t.elapsed() < Duration::from_secs(30), "no answer");
            std::thread::sleep(Duration::from_micros(50));
            m.refresh_with(state, scanning);
        }
    }

    fn timed(m: &mut PaletteModel, state: &AppState, scanning: Option<u32>) -> (f64, f64) {
        let t = std::time::Instant::now();
        m.refresh_with(state, scanning);
        let ui = t.elapsed().as_secs_f64() * 1000.0;
        settle(m, state, scanning);
        (ui, t.elapsed().as_secs_f64() * 1000.0)
    }

    #[test]
    #[ignore = "perf measurement"]
    fn command_rows_rebuild_time_per_keystroke() {
        let (_d, state) = state_with(&[]);
        let mut best = [f64::MAX; 4];
        for _ in 0..20 {
            let mut m = PaletteModel::default();
            m.begin(PaletteMode::Commands);
            for (i, q) in ["", "s", "show", "show line numbers"].iter().enumerate() {
                m.query = (*q).into();
                let t = std::time::Instant::now();
                m.refresh(&state);
                best[i] = best[i].min(t.elapsed().as_secs_f64() * 1000.0);
            }
        }
        eprintln!("command rows rebuild ms (\"\", s, show, show line numbers): {best:.3?}");
    }

    #[test]
    #[ignore = "perf measurement"]
    fn palette_rebuild_time_at_50k_notes() {
        let (_d, mut state) = state_with_many(50_000);
        for folders in [true, false] {
            state.config.quick_open_folders = folders;
            let mut best = (f64::MAX, f64::MAX);
            for _ in 0..5 {
                let mut m = PaletteModel::default();
                m.begin(PaletteMode::Files);
                m.query = "n".into();
                let (ui, rows) = timed(&mut m, &state, None);
                best = (best.0.min(ui), best.1.min(rows));
            }
            println!(
                "PERF palette first query 50k notes, folders {folders}: best of 5 UI thread {:.2} ms, rows after {:.1} ms",
                best.0, best.1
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
            let open = timed(&mut m, &state, scanning);
            let keys = ["n", "no", "not", "note", "note 1", "note 12", "note 123"].map(|q| {
                m.query = q.into();
                timed(&mut m, &state, scanning)
            });
            println!(
                "PERF quick open, 50k notes, 50k loaded tree files, scanning {scanning:?}: open {:.2} ms, UI thread per keystroke {:.2?} ms, rows after {:.1?} ms",
                open.0,
                keys.map(|k| k.0),
                keys.map(|k| k.1)
            );
        }
    }

    #[test]
    fn a_big_workspace_ranks_on_the_worker_and_enter_waits_for_the_answer() {
        let (_d, mut state) = state_with_many(SYNC_MAX + 1);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.refresh(&state);
        assert_eq!(m.rows().len(), LIMIT, "the empty list needs no worker");
        assert!(m.pending.is_none());
        let shown = names(&m);

        let index = state.indexer.index();
        let held = index.write();
        m.query = "note 01234".into();
        m.refresh(&state);
        m.query = "note 01999".into();
        m.refresh(&state);
        assert!(m.pending.is_some());
        assert_eq!(names(&m), shown, "the old rows stay meanwhile");
        m.press_enter(true);
        assert_eq!(m.take_enter(), None, "no row for the typed text yet");
        drop(held);

        settle(&mut m, &state, None);
        assert_eq!(names(&m)[0], "Note Ünï 01999.md", "only the last query");
        assert_eq!(m.take_enter(), Some(true));
        assert_eq!(m.take_enter(), None, "once");

        m.query = "no such note at all".into();
        settle(&mut m, &state, None);
        assert_eq!(names(&m), ["Create note 'no such note at all'"]);

        m.query = "note 00042".into();
        m.refresh(&state);
        m.query = ">save".into();
        m.refresh(&state);
        std::thread::sleep(Duration::from_millis(50));
        m.refresh(&state);
        assert!(
            m.rows()
                .iter()
                .all(|r| matches!(r.kind, RowKind::Cmd(_) | RowKind::Setting(_))),
            "a late answer does not replace the commands"
        );

        m.press_enter(false);
        m.close();
        m.begin(PaletteMode::Files);
        m.refresh(&state);
        assert_eq!(m.take_enter(), None, "a closed palette forgets Enter");

        let p = state.vault_path("f000/Fresh.md");
        std::fs::write(&p, "# Fresh\n").expect("write");
        state.indexer.file_changed(p.clone());
        assert!(state.indexer.wait_idle(Duration::from_secs(10)));
        m.query = "fresh".into();
        settle(&mut m, &state, None);
        assert_eq!(first_file(&m), Some(p));
        m.activate(0, false, &mut state);
        assert!(matches!(
            state.commands.pop(),
            Some(Command::OpenPath { .. })
        ));
    }

    #[test]
    fn enter_waits_for_the_index_while_nothing_matches_yet() {
        let (_d, state) = state_with(&[("Ideas.md", "")]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "not there yet".into();
        settle(&mut m, &state, Some(0));
        assert!(m.rows().is_empty());
        m.press_enter(false);
        assert_eq!(m.take_enter(), None, "nothing to open yet");
        m.query = "Ideas".into();
        m.query_changed();
        settle(&mut m, &state, Some(0));
        m.press_enter(false);
        (m.rows, m.last) = (Vec::new(), None);
        (m.indexing, m.throttled) = (None, true);
        assert_eq!(m.take_enter(), None, "the list is not rebuilt yet");
        settle(&mut m, &state, None);
        assert_eq!(names(&m)[0], "Ideas.md");
        assert_eq!(m.take_enter(), Some(false), "opened when it is found");
    }

    #[test]
    fn a_held_enter_is_dropped_when_the_text_changes() {
        let (_d, state) = state_with_many(SYNC_MAX + 1);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.query = "plan".into();
        m.query_changed();
        m.press_enter(false);
        assert_eq!(m.take_enter(), None);
        m.query = "planHello".into();
        m.query_changed();
        settle(&mut m, &state, None);
        assert_eq!(m.take_enter(), None, "pressed for another text");
        m.press_enter(false);
        m.close();
        assert_eq!(m.take_enter(), None, "closing forgets it");
    }

    #[test]
    fn an_answer_lands_although_the_index_moved_on() {
        let (_d, state) = state_with_many(SYNC_MAX + 1);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        let (go, gate) = std::sync::mpsc::channel::<()>();
        m.worker = Latest::spawn("gated", move |r: Request| {
            let _ = gate.recv();
            (r.seq, Vec::new())
        });
        m.query = "plan".into();
        m.refresh_with(&state, Some(1));
        assert!(m.pending.is_some() && m.shown.is_none());
        let p = state.vault_path("new.md");
        std::fs::write(&p, "# New\n").expect("write");
        state.indexer.file_changed(p);
        assert!(state.indexer.wait_idle(Duration::from_secs(10)));
        m.index_key_at = None;
        m.refresh_with(&state, Some(1));
        go.send(()).expect("send");
        let t = std::time::Instant::now();
        while m.shown.is_none() {
            assert!(t.elapsed() < Duration::from_secs(5), "never shown");
            std::thread::sleep(Duration::from_millis(1));
            m.refresh_with(&state, Some(1));
        }
        assert!(m.pending.is_some(), "and the new index is asked for next");
    }

    #[test]
    fn a_busy_index_does_not_hide_notes_behind_a_create_row() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        m.refresh(&state);
        let shown = names(&m);
        let index = state.indexer.index();
        let held = index.write();
        m.query = "tasks".into();
        m.refresh(&state);
        assert_eq!(names(&m), shown, "the old rows stay");
        assert!(m.throttled(), "asks for another frame");
        drop(held);
        m.refresh(&state);
        assert_eq!(names(&m)[0], "Tasks.md");
        assert!(!m.throttled());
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
        assert_eq!(m.selected(), 1, "the note already shown is not preselected");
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
    #[cfg(feature = "i18n")]
    fn commands_are_found_by_their_english_title_in_german() {
        crate::i18n::isolate_thread();
        let (_d, state) = state_with(VAULT);
        crate::i18n::set_language("de").expect("German loads");
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        let rows = |m: &mut PaletteModel, q: &str| {
            m.query = q.into();
            m.refresh(&state);
            names(m).iter().filter(|n| *n == "Speichern").count()
        };
        assert_eq!(rows(&mut m, "speichern"), 1);
        assert_eq!(rows(&mut m, "save"), 1, "listed once, by its German title");
        crate::i18n::set_language("en").expect("English loads");
        assert_eq!(rows(&mut m, "speichern"), 0);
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
        assert_eq!(m.rows()[0].name, "Sidebar", "the old title still finds it");
        m.activate(0, false, &mut state);
        assert_eq!(
            state.config.palette_recent,
            vec!["view.sidebar".to_string()]
        );
        m.begin(PaletteMode::Commands);
        m.refresh(&state);
        assert_eq!(m.rows()[0].name, "Sidebar");
        assert_eq!(m.rows()[0].dir, "recent");
        assert_ne!(m.rows()[1].dir, "recent");
        assert_eq!(
            m.rows().iter().filter(|r| r.name == "Sidebar").count(),
            1,
            "listed once"
        );
        assert!(m.rows().iter().any(|r| r.name == first) || first == "Sidebar");
        m.query = "quick open".into();
        m.refresh(&state);
        assert_eq!(m.rows()[0].name, "Open note...");
        assert_eq!(
            m.rows().iter().filter(|r| r.name == "Open note...").count(),
            1,
            "an alias hit is not listed twice"
        );
        m.query = "save".into();
        m.refresh(&state);
        assert!(m.rows()[0].name.to_lowercase().contains("save"));
    }

    #[test]
    fn everyday_words_find_their_command_first() {
        let (_d, state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        for (word, name) in [
            ("side by side", "Split right"),
            ("backlinks", "Show links"),
            #[cfg(feature = "calendar")]
            ("daily", "Open today's daily note"),
        ] {
            m.query = word.into();
            m.refresh(&state);
            assert_eq!(m.rows()[0].name, name, "{word}");
        }
    }

    #[test]
    fn a_setting_row_run_from_the_palette_comes_first_next_time() {
        let (_d, mut state) = state_with(VAULT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        m.query = "show line numbers".into();
        m.refresh(&state);
        assert!(matches!(m.rows()[0].kind, RowKind::Setting(_)));
        m.activate(0, false, &mut state);
        assert_eq!(state.config.palette_recent, ["setting:Show line numbers"]);
        m.begin(PaletteMode::Commands);
        m.refresh(&state);
        assert_eq!(m.rows()[0].name, "Show line numbers");
        assert_eq!(m.rows()[0].dir, "recent · Editor");
        assert_eq!(
            m.rows()
                .iter()
                .filter(|r| r.name == "Show line numbers")
                .count(),
            1
        );
    }

    #[cfg(feature = "plugins")]
    #[test]
    fn a_plugin_command_run_from_the_palette_comes_first_next_time() {
        let (_d, mut state) = state_with(VAULT);
        let mut m = PaletteModel {
            plugin_cmds: vec![crate::plugins::PluginCmd {
                id: "larp/toggle-typewriter".into(),
                title: "Larp: Typewriter Focus Mode".into(),
                plugin: "Larp".into(),
            }],
            plugin_gen: 1,
            ..Default::default()
        };
        m.begin(PaletteMode::Commands);
        m.query = "typewriter focus".into();
        m.refresh_with(&state, None);
        assert!(matches!(m.rows()[0].kind, RowKind::PluginCmd(_)));
        m.activate(0, false, &mut state);
        assert_eq!(state.config.palette_recent, ["larp/toggle-typewriter"]);
        m.begin(PaletteMode::Commands);
        m.refresh_with(&state, None);
        assert_eq!(m.rows()[0].name, "Larp: Typewriter Focus Mode");
        assert_eq!(m.rows()[0].dir, "recent");
        assert_eq!(
            m.rows()
                .iter()
                .filter(|r| r.name == "Larp: Typewriter Focus Mode")
                .count(),
            1
        );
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
    fn an_open_or_recent_note_outside_the_folders_is_found_by_its_name() {
        let (d, mut state) = state_with(VAULT);
        let (open, recent) = (d.path().join("Shopping.md"), d.path().join("Trips.md"));
        state
            .tabs
            .tabs
            .push(crate::tabs::Tab::new(77, open.clone()));
        state.tabs.recent.push(recent.clone());
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        for (q, path) in [("shopping", open), ("trips", recent)] {
            m.query = q.into();
            m.refresh(&state);
            assert_eq!(m.rows()[0].kind, RowKind::File(path));
            assert!(!m.rows()[0].name_pos.is_empty(), "the match is marked");
            assert!(
                m.rows()
                    .iter()
                    .any(|r| matches!(r.kind, RowKind::Create(_))),
                "a note of that name can still be created in the workspace"
            );
        }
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
        m.index_key_at = Some(std::time::Instant::now());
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
    fn a_note_is_found_by_its_alias_and_listed_once() {
        let (_d, mut state) = state_with(&[
            (
                "sub/Real.md",
                "---\naliases: [Nick Name, Real notes, Zeta]\n---\n",
            ),
            ("Zeta.md", "x\n"),
        ]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "nick name");
        assert_eq!(first_file(&m), Some(state.vault_path("sub/Real.md")));
        let row = &m.rows()[0];
        assert_eq!(
            (&*row.name, &*row.dir, &*row.hint),
            ("Real.md", "sub", "Nick Name")
        );
        assert_eq!(m.rows().len(), 1, "no Create row");
        query(&mut m, &state, "real");
        assert_eq!(names(&m), ["Real.md"], "name and alias match: one row");
        query(&mut m, &state, "zeta");
        assert_eq!(names(&m), ["Zeta.md", "Real.md"], "the name ranks first");
        query(&mut m, &state, "nick name");
        m.activate(0, false, &mut state);
        assert!(
            state.commands.iter().any(
                |c| matches!(c, Command::OpenPath { path, .. } if *path == state.vault_path("sub/Real.md"))
            ),
            "{:?}",
            state.commands
        );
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
        let (_d, mut state) = state_with(&[("src/main.rs", "fn main() {}\n"), ("Notes.md", "x\n")]);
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
    fn viewed_files_are_found_behind_notes() {
        let (_d, mut state) = state_with(&[
            ("assets/Plan.png", "x"),
            ("assets/Plan.pdf", "x"),
            ("assets/Plan.docx", "x"),
            ("assets/Plan.xlsx", "x"),
            ("Plan notes.md", "x\n"),
        ]);
        state.config.show_other_files = false;
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "plan");
        assert_eq!(first_file(&m), Some(state.vault_path("Plan notes.md")));
        let office = cfg!(feature = "office");
        for (name, offered) in [
            ("assets/Plan.png", true),
            ("assets/Plan.pdf", true),
            ("assets/Plan.docx", office),
            ("assets/Plan.xlsx", office),
        ] {
            let p = state.vault_path(name);
            let rows = m.rows();
            let found = rows
                .iter()
                .any(|r| matches!(&r.kind, RowKind::File(f) if *f == p));
            assert_eq!(found, offered, "{name}");
        }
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
    fn a_renamed_root_shows_and_matches_its_label() {
        let (_d, mut state) = crate::test_support::state_with_roots(
            &["work", "home"],
            &[("work/Plan.md", "x\n"), ("home/Plan.md", "x\n")],
        );
        state.workspace.set_root_label(1, "Private");
        let home = state.workspace.roots[1].join("Plan.md");
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "private plan");
        assert_eq!(first_file(&m), Some(home));
        assert_eq!(m.rows()[0].dir, "Private");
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
    fn a_folder_with_a_note_of_its_name_opens_that_note() {
        let mut files = VAULT.to_vec();
        files.push(("Gar.den/Gar.den.md", "# Garden\n"));
        files.push(("Gar.den/Rose.md", "x\n"));
        let (_d, mut state) = state_with(&files);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Files);
        query(&mut m, &state, "garden");
        let i = m
            .rows()
            .iter()
            .position(|r| matches!(r.kind, RowKind::Folder(_)))
            .expect("folder row");
        m.activate(i, false, &mut state);
        let note = state.vault_path("Gar.den/Gar.den.md");
        assert!(
            matches!(state.commands.as_slice(), [Command::RevealInTree(_), Command::OpenPath { path, .. }] if *path == note),
            "{:?}",
            state.commands
        );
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

    fn search(m: &mut PaletteModel, state: &AppState, q: &str) {
        m.query = q.into();
        m.query_changed();
        let t = std::time::Instant::now();
        m.refresh(state);
        while m.pending.is_some() || !m.content.status_finished() {
            assert!(t.elapsed() < Duration::from_secs(20), "no answer");
            std::thread::sleep(Duration::from_millis(5));
            m.refresh(state);
        }
    }

    const CONTENT: &[(&str, &str)] = &[
        (
            "Plan.md",
            "# Plan\n\nfirst line\nthe zebracorn lives here\n",
        ),
        ("Zebra notes.md", "# Zebra\n\nnothing\n"),
        ("Other.md", "  indented ZEBRACORN too\n"),
    ];

    #[test]
    fn search_mode_lists_file_names_first_then_content_lines() {
        let (_d, state) = state_with(CONTENT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Search);
        assert_eq!(m.effective(), Effective::Files);
        search(&mut m, &state, "zebra");
        let rows = m.rows();
        assert_eq!(
            rows[0].kind,
            RowKind::File(state.vault_path("Zebra notes.md"))
        );
        let hits: Vec<_> = rows
            .iter()
            .filter(|r| matches!(r.kind, RowKind::Hit { .. }))
            .collect();
        let first_hit = rows
            .iter()
            .position(|r| matches!(r.kind, RowKind::Hit { .. }))
            .expect("content rows");
        assert!(
            rows[first_hit..]
                .iter()
                .all(|r| matches!(r.kind, RowKind::Hit { .. })),
            "file rows come first: {:?}",
            names(&m)
        );
        assert!(!rows.iter().any(|r| matches!(r.kind, RowKind::Create(_))));
        let plan = hits
            .iter()
            .find(|r| r.name == "Plan.md:4")
            .expect("plan hit");
        assert_eq!(plan.dir, "the zebracorn lives here");
        assert_eq!(plan.dir_pos, vec![4, 5, 6, 7, 8]);
        assert_eq!(
            plan.kind,
            RowKind::Hit {
                path: state.vault_path("Plan.md"),
                line: 3,
                col: 4,
                text: "zebra".into()
            }
        );
        let other = hits
            .iter()
            .find(|r| r.name == "Other.md:1")
            .expect("case-insensitive hit");
        assert_eq!(other.dir, "indented ZEBRACORN too");
        assert_eq!(other.dir_pos, vec![9, 10, 11, 12, 13]);
        assert_eq!(m.selected(), 0);
    }

    #[test]
    fn a_word_only_inside_a_note_is_preselected_and_enter_opens_the_line() {
        let (_d, mut state) = state_with(CONTENT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Search);
        m.query = "zebracorn".into();
        m.query_changed();
        m.press_enter(false);
        m.refresh(&state);
        assert_eq!(m.take_enter(), None, "Enter waits for the content hits");
        m.press_enter(false);
        search(&mut m, &state, "zebracorn");
        m.press_enter(false);
        assert_eq!(m.selected(), 0);
        assert!(matches!(m.rows()[0].kind, RowKind::Hit { .. }));
        assert_eq!(m.take_enter(), Some(false));
        m.activate(0, false, &mut state);
        assert!(!m.open);
        assert!(matches!(
            state.commands.pop(),
            Some(Command::OpenHit { path, line: 0, col: 11, text, new_tab: false })
                if path == state.vault_path("Other.md") && text == "ZEBRACORN"
        ));
    }

    #[test]
    fn search_mode_states_say_what_happens() {
        let (_d, state) = state_with(CONTENT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Search);
        m.query = "qqqxxyy".into();
        m.query_changed();
        m.refresh(&state);
        assert_eq!(m.status().as_deref(), Some("..."));
        assert!(m.repaint_after().is_some(), "the debounce wakes the UI");
        search(&mut m, &state, "qqqxxyy");
        assert!(m.rows().is_empty());
        assert_eq!(m.status().as_deref(), Some("No results for 'qqqxxyy'"));
        m.close();
        assert!(m.content.query.is_empty(), "closing drops the search");
    }

    #[test]
    fn a_path_that_only_holds_the_letters_in_order_does_not_beat_a_content_hit() {
        let (_d, mut state) = state_with(&[
            ("Zeb rac orn.md", "# x\n"),
            ("Zoo.md", "a zebracorn here\n"),
            ("Zebra/Plan.md", "# y\n"),
        ]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Search);
        search(&mut m, &state, "zebracorn");
        assert!(
            matches!(m.rows()[0].kind, RowKind::Hit { .. }),
            "{:?}",
            names(&m)
        );
        search(&mut m, &state, "zebra plan");
        assert_eq!(
            m.rows()[0].kind,
            RowKind::File(state.vault_path("Zebra/Plan.md"))
        );
        search(&mut m, &state, "zebracorn");
        m.press_enter(false);
        assert_eq!(m.take_enter(), Some(false));
        m.activate(0, false, &mut state);
        assert!(matches!(
            state.commands.pop(),
            Some(Command::OpenHit { path, .. }) if path == state.vault_path("Zoo.md")
        ));
    }

    #[test]
    fn enter_right_after_typing_never_opens_a_hit_of_the_old_query() {
        let (_d, state) = state_with(CONTENT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Search);
        search(&mut m, &state, "zeb");
        assert!(
            m.rows()
                .iter()
                .any(|r| matches!(r.kind, RowKind::Hit { .. }))
        );
        m.query = "zebu".into();
        m.query_changed();
        m.press_enter(false);
        m.refresh(&state);
        assert!(
            !m.rows()
                .iter()
                .any(|r| matches!(r.kind, RowKind::Hit { .. })),
            "{:?}",
            names(&m)
        );
        assert_eq!(m.take_enter(), None);
    }

    #[test]
    fn a_rebuilt_name_list_keeps_the_selected_row() {
        let (_d, state) = state_with(CONTENT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Search);
        search(&mut m, &state, "zebra");
        m.nav(Nav::Down);
        let kind = m.rows()[m.selected()].kind.clone();
        let (eff, q) = m.shown.clone().expect("shown");
        let mut rows: Vec<Row> = m.rows()[..m.name_n].to_vec();
        rows.insert(
            0,
            row_for_path(None, &state.vault_path("New.md"), "", false),
        );
        m.set_rows(rows, eff, q);
        assert_eq!(m.rows()[m.selected()].kind, kind);
    }

    #[test]
    fn a_hit_far_into_a_long_line_is_shown_with_its_match() {
        let line = format!("{} needle end", "word ".repeat(12));
        let (_d, state) = state_with(&[("Long.md", line.as_str())]);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Search);
        search(&mut m, &state, "needle");
        let row = &m.rows()[0];
        assert_eq!(row.dir, "…d word  needle end");
        let shown: String = row
            .dir
            .chars()
            .skip(row.dir_pos[0] as usize)
            .take(6)
            .collect();
        assert_eq!(shown, "needle");
    }

    #[test]
    fn selection_stays_on_its_hit_while_more_hits_stream_in() {
        let (_d, state) = state_with(CONTENT);
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Search);
        search(&mut m, &state, "zebracorn");
        m.nav(Nav::End);
        let kind = m.rows()[m.selected()].kind.clone();
        m.hits.clear();
        m.hits_rev = u64::MAX;
        m.refresh(&state);
        assert_eq!(m.rows()[m.selected()].kind, kind);
    }

    #[test]
    #[ignore = "perf measurement"]
    fn search_mode_keystroke_cost_at_5k_notes() {
        let files: Vec<(String, String)> = (0..5_000)
            .map(|i| {
                (
                    format!("f{:02}/Note {i:05}.md", i % 50),
                    format!("# N{i}\n\nsome text about topic {i}\nmore words here\n"),
                )
            })
            .collect();
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let (_d, state) = state_with(&refs);
        for mode in [PaletteMode::Files, PaletteMode::Search] {
            let mut m = PaletteModel::default();
            m.begin(mode);
            let mut ui = Vec::new();
            let mut content = Vec::new();
            for q in ["t", "to", "top", "topi", "topic", "topic 4", "topic 42"] {
                m.query = q.into();
                m.query_changed();
                let t = std::time::Instant::now();
                m.refresh(&state);
                ui.push(t.elapsed().as_secs_f64() * 1000.0);
                let mut worst = 0.0f64;
                while m.pending.is_some()
                    || (mode == PaletteMode::Search && !m.content.status_finished())
                {
                    std::thread::sleep(Duration::from_micros(200));
                    let f = std::time::Instant::now();
                    m.refresh(&state);
                    worst = worst.max(f.elapsed().as_secs_f64() * 1000.0);
                }
                content.push((t.elapsed().as_secs_f64() * 1000.0, worst, m.rows().len()));
            }
            eprintln!("{mode:?} keystroke refresh ms: {ui:.3?}");
            eprintln!("{mode:?} (until settled ms, worst refresh ms, rows): {content:.3?}");
        }
    }
}
