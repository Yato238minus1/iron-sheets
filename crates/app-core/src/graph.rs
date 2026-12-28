use crate::platform::Waker;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use iron_sheets_core::graph::{Layout, NO_GROUP, Params, mix, seed_pos};
use iron_sheets_core::index::{Index, fold};
use parking_lot::{Mutex, RwLock};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Note,
    Attachment,
    Unresolved,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub path: PathBuf,
    pub label: String,
    pub kind: NodeKind,
    pub tags: Vec<String>,
    pub folder: String,
    pub color: Option<[u8; 3]>,
    pub group: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<(u32, u32)>,
    pub center: Option<u32>,
    pub total_notes: usize,
}

impl Graph {
    pub fn neighbors(&self) -> Vec<Vec<u32>> {
        let mut adj = vec![Vec::new(); self.nodes.len()];
        for &(a, b) in &self.edges {
            adj[a as usize].push(b);
            adj[b as usize].push(a);
        }
        adj
    }

    fn same_shape(&self, o: &Graph) -> bool {
        self.edges == o.edges
            && self.nodes.len() == o.nodes.len()
            && self
                .nodes
                .iter()
                .zip(&o.nodes)
                .all(|(a, b)| a.path == b.path && a.group == b.group)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opts {
    pub local: Option<(PathBuf, u8)>,
    pub filter: String,
    pub orphans: bool,
    pub attachments: bool,
    pub tag_colors: bool,
    pub tag_gravity: bool,
    pub groups: Vec<String>,
    pub animate: bool,
}

pub const PALETTE: [[u8; 3]; 10] = [
    [0x4e, 0x79, 0xa7],
    [0xf2, 0x8e, 0x2b],
    [0xe1, 0x57, 0x59],
    [0x76, 0xb7, 0xb2],
    [0x59, 0xa1, 0x4f],
    [0xed, 0xc9, 0x48],
    [0xb0, 0x7a, 0xa1],
    [0xff, 0x9d, 0xa7],
    [0x9c, 0x75, 0x5f],
    [0x8c, 0xd1, 0x7d],
];

pub fn tag_color(tag: &str) -> [u8; 3] {
    let mut h = rustc_hash::FxHasher::default();
    fold(tag).hash(&mut h);
    PALETTE[(mix(h.finish()) % PALETTE.len() as u64) as usize]
}

pub struct Group {
    query: String,
    pub color: [u8; 3],
}

pub fn parse_group(line: &str) -> Option<Group> {
    let (q, c) = line.trim().rsplit_once(char::is_whitespace)?;
    let color = crate::settings_model::parse_rgb(c)?;
    let query = q.trim();
    (!query.is_empty()).then(|| Group {
        query: query.to_string(),
        color,
    })
}

fn matches(n: &Node, query: &str) -> bool {
    query.split_whitespace().all(|term| {
        let t = fold(term);
        if let Some(tag) = t.strip_prefix("tag:").or_else(|| t.strip_prefix('#')) {
            let tag = tag.trim_start_matches('#');
            n.tags.iter().any(|x| {
                let x = fold(x);
                x == tag || x.starts_with(&format!("{tag}/"))
            })
        } else if let Some(p) = t
            .strip_prefix("path:")
            .or_else(|| t.strip_prefix("folder:"))
        {
            fold(&n.folder).contains(p)
        } else {
            fold(&n.label).contains(&t)
        }
    })
}

fn folder_of(root: Option<&PathBuf>, rel: &str) -> String {
    let root = root
        .and_then(|r| r.file_name())
        .map(|n| n.to_string_lossy());
    let dir = Path::new(rel)
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"));
    match (root, dir.filter(|d| !d.is_empty())) {
        (Some(r), Some(d)) => format!("{r}/{d}"),
        (Some(r), None) => r.into_owned(),
        (None, d) => d.unwrap_or_default(),
    }
}

pub fn build(index: &Index, opts: &Opts) -> Graph {
    let mut nodes: Vec<Node> = Vec::new();
    let mut by_path: FxHashMap<PathBuf, u32> = FxHashMap::default();
    let mut by_id: FxHashMap<u32, u32> = FxHashMap::default();
    let mut total_notes = 0;
    for m in index.notes() {
        total_notes += 1;
        by_id.insert(m.id, nodes.len() as u32);
        by_path.insert(m.path.clone(), nodes.len() as u32);
        nodes.push(Node {
            path: m.path.clone(),
            label: m.stem.clone(),
            kind: NodeKind::Note,
            tags: m.tags.clone(),
            folder: folder_of(index.roots().get(m.root as usize), &m.rel),
            color: None,
            group: NO_GROUP,
        });
    }
    let mut edges: FxHashSet<(u32, u32)> = FxHashSet::default();
    for m in index.notes() {
        let Some(&a) = by_id.get(&m.id) else { continue };
        for l in &m.links {
            let b = if let Some(b) = index
                .resolve(&l.target, Some(&m.path))
                .and_then(|t| by_id.get(&t))
            {
                *b
            } else if !opts.attachments {
                continue;
            } else {
                let (path, kind, label, folder) = match index.resolve_file(&l.target, Some(&m.path))
                {
                    Some(p) => {
                        let label = p
                            .file_name()
                            .map(|f| f.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let root = index
                            .roots()
                            .iter()
                            .filter(|r| p.starts_with(r))
                            .max_by_key(|r| r.components().count());
                        let rel = root
                            .and_then(|r| p.strip_prefix(r).ok())
                            .map(|r| r.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let folder = folder_of(root, &rel);
                        (p, NodeKind::Attachment, label, folder)
                    }
                    None => (
                        PathBuf::from(l.target.trim()),
                        NodeKind::Unresolved,
                        l.target.trim().to_string(),
                        String::new(),
                    ),
                };
                *by_path.entry(path.clone()).or_insert_with(|| {
                    nodes.push(Node {
                        path,
                        label,
                        kind,
                        tags: Vec::new(),
                        folder,
                        color: None,
                        group: NO_GROUP,
                    });
                    nodes.len() as u32 - 1
                })
            };
            if a != b {
                edges.insert((a.min(b), a.max(b)));
            }
        }
    }
    let mut edges: Vec<(u32, u32)> = edges.into_iter().collect();
    edges.sort_unstable();
    let mut keep: Vec<bool> = vec![true; nodes.len()];
    let center = opts
        .local
        .as_ref()
        .and_then(|(p, _)| by_path.get(p).copied());
    if let Some((_, depth)) = &opts.local {
        keep = local(nodes.len(), &edges, center, *depth);
    }
    let query = opts.filter.trim();
    if !query.is_empty() {
        for (k, n) in keep.iter_mut().zip(&nodes) {
            *k &= matches(n, query);
        }
    }
    let mut deg = vec![0u32; nodes.len()];
    for &(a, b) in &edges {
        if keep[a as usize] && keep[b as usize] {
            deg[a as usize] += 1;
            deg[b as usize] += 1;
        }
    }
    if !opts.orphans {
        for (i, k) in keep.iter_mut().enumerate() {
            *k &= deg[i] > 0 || center == Some(i as u32);
        }
    }
    let groups: Vec<Group> = opts.groups.iter().filter_map(|l| parse_group(l)).collect();
    let mut tag_ids: FxHashMap<String, u32> = FxHashMap::default();
    let mut remap = vec![u32::MAX; nodes.len()];
    let mut out = Vec::new();
    for (i, mut n) in nodes.into_iter().enumerate() {
        if !keep[i] {
            continue;
        }
        remap[i] = out.len() as u32;
        if let Some((gi, g)) = groups
            .iter()
            .enumerate()
            .find(|(_, g)| matches(&n, &g.query))
        {
            n.color = Some(g.color);
            n.group = gi as u32;
        } else if let Some(t) = n.tags.first() {
            if opts.tag_colors {
                n.color = Some(tag_color(t));
            }
            let next = groups.len() as u32 + tag_ids.len() as u32;
            n.group = *tag_ids.entry(fold(t)).or_insert(next);
        }
        out.push(n);
    }
    let edges = edges
        .into_iter()
        .filter_map(|(a, b)| {
            let (a, b) = (remap[a as usize], remap[b as usize]);
            (a != u32::MAX && b != u32::MAX).then_some((a, b))
        })
        .collect();
    Graph {
        center: center.map(|c| remap[c as usize]).filter(|&c| c != u32::MAX),
        nodes: out,
        edges,
        total_notes,
    }
}

fn local(n: usize, edges: &[(u32, u32)], center: Option<u32>, depth: u8) -> Vec<bool> {
    let mut keep = vec![false; n];
    let Some(c) = center else { return keep };
    let mut adj = vec![Vec::new(); n];
    for &(a, b) in edges {
        adj[a as usize].push(b);
        adj[b as usize].push(a);
    }
    keep[c as usize] = true;
    let mut q = VecDeque::from([(c, 0u8)]);
    while let Some((v, d)) = q.pop_front() {
        if d >= depth {
            continue;
        }
        for &w in &adj[v as usize] {
            if !keep[w as usize] {
                keep[w as usize] = true;
                q.push_back((w, d + 1));
            }
        }
    }
    keep
}

#[derive(Clone)]
pub struct Snapshot {
    pub graph: Arc<Graph>,
    pub pos: Arc<[[f32; 2]]>,
    pub pinned: Arc<[bool]>,
    pub settled: bool,
}

pub enum Msg {
    Build(Opts),
    Pin(PathBuf, [f32; 2]),
    Unpin(PathBuf),
    Wake,
}

struct Shared {
    slot: Mutex<Option<Snapshot>>,
    epoch: Instant,
    shown_ms: AtomicU64,
}

impl Shared {
    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }
}

pub struct Worker {
    tx: Sender<Msg>,
    shared: Arc<Shared>,
    pub latest: Option<Snapshot>,
    pub pending: bool,
}

const SEND_EVERY: Duration = Duration::from_millis(33);
const FRAME: Duration = Duration::from_millis(16);
const SLICE: Duration = Duration::from_millis(12);
const SHOWN_FOR: u64 = 500;
const SEED: u64 = 0x1505;

fn pool() -> Option<rayon::ThreadPool> {
    let n = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .div_ceil(2)
        .clamp(1, 4);
    rayon::ThreadPoolBuilder::new()
        .num_threads(n)
        .thread_name(|i| format!("graph-layout-{i}"))
        .build()
        .ok()
}

impl Worker {
    pub fn spawn(index: Arc<RwLock<Index>>, waker: Arc<dyn Waker>) -> std::io::Result<Worker> {
        let (tx, mrx) = crossbeam_channel::unbounded();
        let shared = Arc::new(Shared {
            slot: Mutex::new(None),
            epoch: Instant::now(),
            shown_ms: AtomicU64::new(0),
        });
        let sh = shared.clone();
        std::thread::Builder::new()
            .name("graph-layout".into())
            .spawn(move || {
                let pool = pool();
                let job = || run(&index, &mrx, &sh, &*waker);
                match pool {
                    Some(p) => p.install(job),
                    None => job(),
                }
            })?;
        Ok(Worker {
            tx,
            shared,
            latest: None,
            pending: false,
        })
    }

    pub fn shown(&self) {
        let now = self.shared.now_ms();
        let last = self.shared.shown_ms.swap(now, Ordering::Relaxed);
        if now.saturating_sub(last) > SHOWN_FOR {
            let _ = self.tx.send(Msg::Wake);
        }
    }

    pub fn send(&mut self, m: Msg) {
        self.shown();
        self.pending = true;
        let _ = self.tx.send(m);
    }

    pub fn poll(&mut self) -> bool {
        match self.shared.slot.lock().take() {
            Some(s) => {
                self.latest = Some(s);
                self.pending = false;
                true
            }
            None => false,
        }
    }

    pub fn busy(&self) -> bool {
        self.pending || self.latest.as_ref().is_some_and(|s| !s.settled)
    }
}

fn params(tag_gravity: bool) -> Params {
    Params {
        group_gravity: if tag_gravity { 0.08 } else { 0.0 },
        ..Params::default()
    }
}

type Known = FxHashMap<PathBuf, ([f32; 2], bool)>;

fn remember(known: &mut Known, g: &Graph, l: &Layout) {
    for (i, n) in g.nodes.iter().enumerate() {
        if let (Some(&p), Some(&pin)) = (l.pos.get(i), l.pinned.get(i)) {
            match known.get_mut(&n.path) {
                Some(k) => *k = (p, pin),
                None => {
                    known.insert(n.path.clone(), (p, pin));
                }
            }
        }
    }
}

fn relayout(known: &Known, g: &Graph, tag_gravity: bool) -> Layout {
    let adj = g.neighbors();
    let mut pos: Vec<Option<[f32; 2]>> = g
        .nodes
        .iter()
        .map(|n| known.get(&n.path).map(|k| k.0))
        .collect();
    let fresh = pos.iter().all(Option::is_none);
    for i in 0..pos.len() {
        if pos[i].is_some() {
            continue;
        }
        let near: Vec<[f32; 2]> = adj[i].iter().filter_map(|&j| pos[j as usize]).collect();
        let s = seed_pos(SEED, i);
        pos[i] = Some(if fresh || near.is_empty() {
            s
        } else {
            let k = near.len() as f32;
            let c = near
                .iter()
                .fold([0.0, 0.0], |a, p| [a[0] + p[0] / k, a[1] + p[1] / k]);
            [c[0] + s[0] * 0.2, c[1] + s[1] * 0.2]
        });
    }
    let groups = g.nodes.iter().map(|n| n.group).collect();
    let mut l = Layout::new(
        pos.into_iter().map(Option::unwrap_or_default).collect(),
        &g.edges,
        groups,
        params(tag_gravity),
    );
    for (i, n) in g.nodes.iter().enumerate() {
        l.pinned[i] = known.get(&n.path).is_some_and(|k| k.1);
    }
    l.alpha = if fresh { 1.0 } else { 0.3 };
    l
}

fn run(index: &RwLock<Index>, rx: &Receiver<Msg>, sh: &Shared, waker: &dyn Waker) {
    let mut graph = Arc::new(Graph::default());
    let mut layout: Option<Layout> = None;
    let mut known = Known::default();
    let mut sent = Instant::now();
    let mut animate = false;
    loop {
        let idle = layout.as_ref().is_none_or(Layout::settled);
        let shown = sh
            .now_ms()
            .saturating_sub(sh.shown_ms.load(Ordering::Relaxed))
            <= SHOWN_FOR;
        let wander = idle && animate && layout.is_some();
        let first = if wander && shown {
            match rx.recv_timeout(FRAME) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else if idle {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            }
        } else {
            match rx.try_recv() {
                Ok(m) => Some(m),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        };
        let (mut build_opts, mut pins) = (None, Vec::new());
        for m in first
            .into_iter()
            .chain(std::iter::from_fn(|| rx.try_recv().ok()))
        {
            match m {
                Msg::Build(o) => build_opts = Some(o),
                Msg::Pin(p, at) => pins.push((p, Some(at))),
                Msg::Unpin(p) => pins.push((p, None)),
                Msg::Wake => {}
            }
        }
        let force_send = build_opts.is_some() || !pins.is_empty();
        if let Some(opts) = build_opts {
            animate = opts.animate;
            let g = build(&index.read(), &opts);
            if let Some(l) = layout.as_ref() {
                remember(&mut known, &graph, l);
            }
            let was = layout.as_ref().map(|l| l.params.group_gravity > 0.0);
            if was.is_none() || !graph.same_shape(&g) {
                layout = Some(relayout(&known, &g, opts.tag_gravity));
            }
            if let Some(l) = layout.as_mut() {
                l.params = params(opts.tag_gravity);
                if was.is_some_and(|w| w != opts.tag_gravity) {
                    l.heat(0.3);
                }
            }
            if *graph != g {
                graph = Arc::new(g);
            }
        }
        if let Some(l) = layout.as_mut() {
            for (path, at) in pins {
                let Some(i) = graph.nodes.iter().position(|n| n.path == path) else {
                    continue;
                };
                match at {
                    Some(p) => l.pin(i, p),
                    None => l.unpin(i),
                }
                l.heat(0.1);
            }
        }
        let snap = match layout.as_mut() {
            Some(l) => {
                if wander && l.settled() {
                    l.drift(sh.epoch.elapsed().as_secs_f32());
                }
                let t = Instant::now();
                while !l.settled() && t.elapsed() < SLICE {
                    l.step();
                }
                (force_send || l.settled() || sent.elapsed() >= SEND_EVERY).then(|| Snapshot {
                    graph: graph.clone(),
                    pos: Arc::from(l.pos.as_slice()),
                    pinned: Arc::from(l.pinned.as_slice()),
                    settled: l.settled(),
                })
            }
            None => force_send.then(|| Snapshot {
                graph: graph.clone(),
                pos: Arc::from([]),
                pinned: Arc::from([]),
                settled: true,
            }),
        };
        if let Some(snap) = snap {
            sent = Instant::now();
            *sh.slot.lock() = Some(snap);
            if sh
                .now_ms()
                .saturating_sub(sh.shown_ms.load(Ordering::Relaxed))
                <= SHOWN_FOR
            {
                waker.wake();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_core::index::Indexer;

    struct Ix {
        _dir: tempfile::TempDir,
        indexer: Indexer,
    }

    fn index(files: &[(&str, &str)]) -> Ix {
        let dir = tempfile::tempdir().expect("tempdir");
        for (rel, text) in files {
            let p = dir.path().join(rel);
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d).expect("mkdir");
            }
            std::fs::write(&p, text).expect("write");
        }
        let indexer = Indexer::spawn(vec![dir.path().to_path_buf()], None, Arc::new(|| {}));
        assert!(indexer.wait_idle(Duration::from_secs(10)));
        Ix { _dir: dir, indexer }
    }

    fn labels(g: &Graph) -> Vec<&str> {
        let mut v: Vec<&str> = g.nodes.iter().map(|n| n.label.as_str()).collect();
        v.sort_unstable();
        v
    }

    fn edge_labels(g: &Graph) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = g
            .edges
            .iter()
            .map(|&(a, b)| {
                let (x, y) = (&g.nodes[a as usize].label, &g.nodes[b as usize].label);
                (x.min(y).clone(), x.max(y).clone())
            })
            .collect();
        v.sort();
        v
    }

    const FILES: &[(&str, &str)] = &[
        (
            "A.md",
            "#project\n[[B]] and [[C]] and [[Ghost]] and ![[pic.png]]\n",
        ),
        ("B.md", "#project #work\n[link](sub/C.md)\n"),
        ("sub/C.md", "#idea\n[[D]]\n"),
        ("D.md", "end\n"),
        ("Lonely.md", "#idea\nno links\n"),
        ("pic.png", ""),
    ];

    fn opts() -> Opts {
        Opts {
            orphans: true,
            ..Opts::default()
        }
    }

    #[test]
    fn builds_notes_and_resolved_wiki_and_markdown_links() {
        let ix = index(FILES);
        let ix = ix.indexer.index();
        let ix = &*ix.read();
        let g = build(ix, &opts());
        assert_eq!(labels(&g), ["A", "B", "C", "D", "Lonely"]);
        let e = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            edge_labels(&g),
            [e("A", "B"), e("A", "C"), e("B", "C"), e("C", "D")]
        );
        assert_eq!(g.total_notes, 5);
        let c = g.nodes.iter().find(|n| n.label == "C").expect("C");
        assert!(c.folder.ends_with("/sub"), "{}", c.folder);
        assert_eq!(c.tags, ["idea"]);
    }

    #[test]
    fn attachments_and_unresolved_links_are_optional_nodes() {
        let ix = index(FILES);
        let ix = ix.indexer.index();
        let ix = &*ix.read();
        let g = build(
            ix,
            &Opts {
                attachments: true,
                ..opts()
            },
        );
        let kind = |l: &str| g.nodes.iter().find(|n| n.label == l).map(|n| n.kind);
        assert_eq!(kind("Ghost"), Some(NodeKind::Unresolved));
        assert_eq!(kind("pic.png"), Some(NodeKind::Attachment));
        let folder = |l: &str| {
            g.nodes
                .iter()
                .find(|n| n.label == l)
                .map(|n| n.folder.clone())
        };
        assert_eq!(
            folder("pic.png"),
            folder("A"),
            "same root-name form as notes"
        );
        assert_eq!(g.edges.len(), 6);
    }

    #[test]
    fn orphans_filter_and_local_depth() {
        let ix = index(FILES);
        let ix = ix.indexer.index();
        let ix = &*ix.read();
        assert!(!labels(&build(ix, &Opts::default())).contains(&"Lonely"));
        let only = |f: &str| {
            labels(&build(
                ix,
                &Opts {
                    filter: f.into(),
                    ..opts()
                },
            ))
            .join(",")
        };
        assert_eq!(only("tag:idea"), "C,Lonely");
        assert_eq!(only("#work"), "B");
        assert_eq!(only("path:/sub"), "C");
        assert_eq!(only("lon"), "Lonely");
        let a = ix
            .notes()
            .find(|n| n.stem == "A")
            .map(|n| n.path.clone())
            .expect("A");
        let local = |d: u8| {
            build(
                ix,
                &Opts {
                    local: Some((a.clone(), d)),
                    ..opts()
                },
            )
        };
        assert_eq!(labels(&local(1)), ["A", "B", "C"]);
        assert_eq!(labels(&local(2)), ["A", "B", "C", "D"]);
        let g = local(1);
        assert_eq!(
            g.center.map(|c| g.nodes[c as usize].label.as_str()),
            Some("A")
        );
    }

    #[test]
    fn colour_groups_first_match_wins_then_tag_colours() {
        let ix = index(FILES);
        let ix = ix.indexer.index();
        let ix = &*ix.read();
        let g = build(
            ix,
            &Opts {
                tag_colors: true,
                groups: vec![
                    "tag:work #ff0000".into(),
                    "tag:project #00ff00".into(),
                    "bad line".into(),
                ],
                ..opts()
            },
        );
        let col = |l: &str| g.nodes.iter().find(|n| n.label == l).and_then(|n| n.color);
        assert_eq!(col("B"), Some([255, 0, 0]));
        assert_eq!(col("A"), Some([0, 255, 0]));
        assert_eq!(col("C"), Some(tag_color("idea")));
        assert_eq!(col("Lonely"), col("C"));
        assert_eq!(col("D"), None);
        let off = build(ix, &opts());
        assert!(off.nodes.iter().all(|n| n.color.is_none()));
        assert_eq!(tag_color("Idea"), tag_color("idea"));
        assert!(parse_group("#abc").is_none());
    }

    #[test]
    fn worker_lays_out_settles_and_keeps_positions_on_rebuild() {
        struct Nop;
        impl Waker for Nop {
            fn wake(&self) {}
        }
        let ix = index(FILES);
        let mut w = Worker::spawn(ix.indexer.index(), Arc::new(Nop)).expect("thread");
        let wait = |w: &mut Worker, nodes: usize| {
            let t = Instant::now();
            loop {
                w.poll();
                let built = w
                    .latest
                    .as_ref()
                    .is_some_and(|s| s.graph.nodes.len() == nodes);
                if built && !w.busy() {
                    break;
                }
                assert!(t.elapsed() < Duration::from_secs(10), "settles");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        w.send(Msg::Build(opts()));
        assert!(w.busy());
        wait(&mut w, 5);
        let s = w.latest.as_ref().expect("snapshot");
        assert_eq!(s.pos.len(), 5);
        let before = s.pos.to_vec();
        w.send(Msg::Build(opts()));
        wait(&mut w, 5);
        assert_eq!(
            w.latest.as_ref().expect("snapshot").pos.to_vec(),
            before,
            "same graph, same place"
        );
        let d = {
            let g = &w.latest.as_ref().expect("snapshot").graph;
            g.nodes
                .iter()
                .find(|n| n.label == "D")
                .expect("D")
                .path
                .clone()
        };
        w.send(Msg::Pin(d.clone(), [500.0, 500.0]));
        w.send(Msg::Build(Opts {
            filter: "D".into(),
            ..opts()
        }));
        wait(&mut w, 1);
        let s = w.latest.as_ref().expect("snapshot");
        assert_eq!(s.graph.nodes.len(), 1, "the graph shrank under the pin");
        assert_eq!(
            (s.pos[0], s.pinned[0]),
            ([500.0, 500.0], true),
            "the pin hit D by path"
        );
        w.send(Msg::Unpin(d));
        w.send(Msg::Build(opts()));
        wait(&mut w, 5);
        let s = w.latest.as_ref().expect("snapshot");
        assert_eq!(s.graph.nodes.len(), 5);
        assert!(s.pinned.iter().all(|p| !p), "released");
    }

    #[test]
    fn an_animated_graph_keeps_moving_while_shown_and_rests_when_hidden() {
        struct Nop;
        impl Waker for Nop {
            fn wake(&self) {}
        }
        let ix = index(FILES);
        let mut w = Worker::spawn(ix.indexer.index(), Arc::new(Nop)).expect("thread");
        w.send(Msg::Build(Opts {
            animate: true,
            ..opts()
        }));
        let t = Instant::now();
        let mut seen = Vec::new();
        while seen.len() < 3 {
            w.shown();
            if w.poll() && !w.busy() {
                let pos = w.latest.as_ref().expect("snapshot").pos.to_vec();
                if seen.last() != Some(&pos) {
                    seen.push(pos);
                }
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "keeps moving after settling"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let slack = SHOWN_FOR + 2 * SEND_EVERY.as_millis() as u64 + 200;
        std::thread::sleep(Duration::from_millis(slack));
        w.poll();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!w.poll(), "no layout work while hidden");
        assert!(!w.busy());
        let rest = w.latest.as_ref().expect("snapshot").pos.to_vec();
        w.shown();
        let t = Instant::now();
        while !w.poll() || w.latest.as_ref().expect("snapshot").pos.to_vec() == rest {
            w.shown();
            assert!(
                t.elapsed() < Duration::from_secs(2),
                "drifts again once shown"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn positions_survive_a_filter_that_hid_the_node() {
        let g = |labels: &[&str]| Graph {
            nodes: labels
                .iter()
                .map(|l| Node {
                    path: PathBuf::from(l),
                    label: l.to_string(),
                    kind: NodeKind::Note,
                    tags: Vec::new(),
                    folder: String::new(),
                    color: None,
                    group: NO_GROUP,
                })
                .collect(),
            ..Graph::default()
        };
        let all = g(&["a", "b", "c"]);
        let mut l = relayout(&Known::default(), &all, false);
        l.pin(2, [7.0, 8.0]);
        let mut known = Known::default();
        remember(&mut known, &all, &l);
        let only_a = g(&["a"]);
        let la = relayout(&known, &only_a, false);
        remember(&mut known, &only_a, &la);
        let back = relayout(&known, &all, false);
        assert_eq!(back.pos, l.pos, "b and c come back where they were");
        assert_eq!(back.pinned, [false, false, true]);
        assert!(back.alpha < 1.0, "no fresh layout");
    }
}
