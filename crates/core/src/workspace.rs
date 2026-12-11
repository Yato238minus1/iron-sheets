use crate::config::ViewMode;
use crate::paths::AppDirs;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabState {
    pub path: PathBuf,
    pub view: ViewMode,
    pub cursor: u32,
    pub scroll: f32,
    #[serde(skip_serializing_if = "is_zero_f32")]
    pub scroll_x: f32,
    #[serde(skip_serializing_if = "is_zero_f32")]
    pub preview_x: f32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks_x: Vec<(u32, f32)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub galaxy: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<PathBuf>,
    #[serde(skip_serializing_if = "is_zero")]
    pub hist_pos: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_line: Option<f32>,
    pub split_ratio: f32,
    pub split_modes: (ViewMode, ViewMode),
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf: Option<PdfView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfZoom {
    #[default]
    FitWidth,
    FitHeight,
    Scale(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PdfView {
    pub zoom: PdfZoom,
    pub page: f32,
    pub invert: bool,
    pub x: f32,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_zero_f32(n: &f32) -> bool {
    *n == 0.0
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_false(b: &bool) -> bool {
    !*b
}

impl Default for TabState {
    fn default() -> Self {
        TabState {
            path: PathBuf::new(),
            view: ViewMode::Split,
            cursor: 0,
            scroll: 0.0,
            scroll_x: 0.0,
            preview_x: 0.0,
            blocks_x: Vec::new(),
            url: None,
            galaxy: false,
            pane: None,
            history: Vec::new(),
            hist_pos: 0,
            preview_line: None,
            split_ratio: 0.5,
            split_modes: (ViewMode::Source, ViewMode::Preview),
            pdf: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<TabState>,
    pub active: Option<usize>,
    pub expanded: Vec<PathBuf>,
    #[serde(
        deserialize_with = "lenient_dock",
        skip_serializing_if = "Option::is_none"
    )]
    pub dock: Option<DockLayout>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<PathBuf>,
}

fn lenient_dock<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<DockLayout>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).ok())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockNode {
    Leaf {
        tabs: Vec<u64>,
        active: usize,
    },
    Split {
        vertical: bool,
        fraction: f32,
        a: Box<DockNode>,
        b: Box<DockNode>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockLayout {
    pub main: DockNode,
    #[serde(default)]
    pub windows: Vec<DockNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub geoms: Vec<crate::config::AuxWindowGeom>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<DockNode>,
}

pub const DOCK_MAX_DEPTH: usize = 8;

impl DockNode {
    fn map(&self, f: &mut impl FnMut(u64) -> Option<u64>, depth: usize) -> Option<DockNode> {
        match self {
            DockNode::Leaf { tabs, active } => {
                let shown = tabs.get(*active).and_then(|t| f(*t));
                let tabs: Vec<u64> = tabs
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| if i == *active { shown } else { f(*t) })
                    .collect();
                let active = shown
                    .and_then(|s| tabs.iter().position(|t| *t == s))
                    .unwrap_or(0);
                (!tabs.is_empty()).then_some(DockNode::Leaf { tabs, active })
            }
            DockNode::Split {
                vertical,
                fraction,
                a,
                b,
            } => {
                if depth >= DOCK_MAX_DEPTH {
                    return None;
                }
                match (a.map(f, depth + 1), b.map(f, depth + 1)) {
                    (Some(a), Some(b)) => {
                        let fraction = if fraction.is_finite() {
                            fraction.clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        Some(DockNode::Split {
                            vertical: *vertical,
                            fraction,
                            a: Box::new(a),
                            b: Box::new(b),
                        })
                    }
                    (one, None) | (None, one) => one,
                }
            }
        }
    }

    fn hash_into(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        match self {
            DockNode::Leaf { tabs, active } => (tabs, active).hash(h),
            DockNode::Split {
                vertical,
                fraction,
                a,
                b,
            } => {
                (vertical, fraction.to_bits()).hash(h);
                a.hash_into(h);
                b.hash_into(h);
            }
        }
    }
}

impl DockLayout {
    pub fn map(&self, mut f: impl FnMut(u64) -> Option<u64>) -> Option<DockLayout> {
        let mut seen = std::collections::HashSet::new();
        let mut f = |t| f(t).filter(|n| seen.insert(*n));
        let main = self.main.map(&mut f, 0);
        let (mut windows, mut geoms) = (Vec::new(), Vec::new());
        for (i, w) in self.windows.iter().enumerate() {
            if let Some(w) = w.map(&mut f, 0) {
                windows.push(w);
                geoms.extend(self.geoms.get(i).copied());
            }
        }
        let sidebar = self.sidebar.as_ref().and_then(|n| n.map(&mut f, 0));
        if main.is_none() && windows.is_empty() && sidebar.is_none() {
            return None;
        }
        Some(DockLayout {
            main: main.unwrap_or(DockNode::Leaf {
                tabs: Vec::new(),
                active: 0,
            }),
            windows,
            geoms,
            sidebar,
        })
    }

    pub fn hash_into(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.main.hash_into(h);
        (self.windows.len(), self.sidebar.is_some()).hash(h);
        for w in &self.windows {
            w.hash_into(h);
        }
        let pt = |v: f32| v.round() as i64;
        for g in &self.geoms {
            (pt(g.width), pt(g.height), g.x.map(pt), g.y.map(pt)).hash(h);
        }
        if let Some(s) = &self.sidebar {
            s.hash_into(h);
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub name: String,
    pub roots: Vec<PathBuf>,
    pub session: Session,
    pub tree_sort: crate::tree::TreeSort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddRoot {
    Added,
    AlreadyPresent,
    Nested,
    NotADirectory,
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

impl Workspace {
    pub fn new(name: impl Into<String>) -> Self {
        Workspace {
            name: name.into(),
            roots: Vec::new(),
            session: Session::default(),
            tree_sort: Default::default(),
        }
    }

    pub fn add_root(&mut self, path: &Path) -> AddRoot {
        let Ok(abs) = std::path::absolute(path) else {
            return AddRoot::NotADirectory;
        };
        let abs = normalize(&abs);
        if !abs.is_dir() {
            return AddRoot::NotADirectory;
        }
        for r in &self.roots {
            if *r == abs {
                return AddRoot::AlreadyPresent;
            }
            if abs.starts_with(r) || r.starts_with(&abs) {
                return AddRoot::Nested;
            }
        }
        self.roots.push(abs);
        AddRoot::Added
    }

    pub fn remove_root(&mut self, idx: usize) {
        if idx < self.roots.len() {
            self.roots.remove(idx);
        }
    }

    pub fn insert_root(&mut self, idx: usize, path: &Path) -> AddRoot {
        let r = self.add_root(path);
        if r == AddRoot::Added {
            if let Some(p) = self.roots.pop() {
                self.roots.insert(idx.min(self.roots.len()), p);
            }
        }
        r
    }

    pub fn root_of(&self, path: &Path) -> Option<usize> {
        self.roots
            .iter()
            .enumerate()
            .filter(|(_, r)| path.starts_with(r))
            .max_by_key(|(_, r)| r.components().count())
            .map(|(i, _)| i)
    }

    fn folder_name(p: &Path) -> String {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string())
    }

    pub fn root_label(&self, idx: usize) -> String {
        let Some(root) = self.roots.get(idx) else {
            return String::new();
        };
        let name = Self::folder_name(root);
        let clash = self
            .roots
            .iter()
            .enumerate()
            .any(|(i, r)| i != idx && Self::folder_name(r) == name);
        if clash {
            if let Some(parent) = root.parent().and_then(|p| p.file_name()) {
                return format!("{}/{}", parent.to_string_lossy(), name);
            }
        }
        name
    }

    pub fn display_path(&self, path: &Path) -> String {
        let Some(i) = self.root_of(path) else {
            return path.display().to_string();
        };
        let mut s = self.root_label(i);
        if let Ok(rel) = path.strip_prefix(&self.roots[i]) {
            for c in rel.components() {
                s.push('/');
                s.push_str(&c.as_os_str().to_string_lossy());
            }
        }
        s
    }
}

#[derive(Debug, Clone)]
pub struct WorkspaceStore {
    dir: PathBuf,
    cache: PathBuf,
}

fn slug(name: &str) -> String {
    if name.is_empty() {
        return "_empty".into();
    }
    let mut s = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' {
            s.push(b as char);
        } else {
            let _ = write!(s, "%{b:02X}");
        }
    }
    s
}

fn unslug(s: &str) -> Option<String> {
    if s == "_empty" {
        return Some(String::new());
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

impl WorkspaceStore {
    pub fn new(dirs: &AppDirs) -> Self {
        WorkspaceStore {
            dir: dirs.config.join("workspaces"),
            cache: dirs.cache.clone(),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.json", slug(name)))
    }

    pub fn list(&self) -> Vec<String> {
        let mut v: Vec<String> = match std::fs::read_dir(&self.dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) != Some("json") {
                        return None;
                    }
                    unslug(p.file_stem()?.to_str()?)
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        v.sort_by_cached_key(|s| s.to_lowercase());
        v
    }

    pub fn load(&self, name: &str) -> Option<Workspace> {
        let bytes = std::fs::read(self.file(name)).ok()?;
        let mut ws: Workspace = serde_json::from_slice(&bytes).ok()?;
        ws.name = name.to_string();
        Some(ws)
    }

    pub fn save(&self, ws: &Workspace) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let json = serde_json::to_vec_pretty(ws).map_err(io::Error::other)?;
        crate::textio::atomic_write(&self.file(&ws.name), &json)
    }

    pub fn delete(&self, name: &str) -> io::Result<()> {
        match std::fs::remove_file(self.file(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => {
                let _ = std::fs::remove_file(self.index_cache_file(name));
                let _ = std::fs::remove_file(self.tree_cache_file(name));
                Ok(())
            }
        }
    }

    pub fn rename(&self, old: &str, new: &str) -> io::Result<()> {
        if old == new {
            return Ok(());
        }
        if self.file(new).exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "workspace exists",
            ));
        }
        let mut ws = self.load(old).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "workspace missing or corrupt")
        })?;
        ws.name = new.to_string();
        self.save(&ws)?;
        let _ = std::fs::rename(self.index_cache_file(old), self.index_cache_file(new));
        let _ = std::fs::rename(self.tree_cache_file(old), self.tree_cache_file(new));
        self.delete(old)
    }

    pub fn index_cache_file(&self, name: &str) -> PathBuf {
        self.cache.join(format!("index-{}.bin", slug(name)))
    }

    pub fn tree_cache_file(&self, name: &str) -> PathBuf {
        self.cache.join(format!("tree-{}.bin", slug(name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_state_without_url_loads_and_browser_tabs_round_trip() {
        let old: TabState =
            serde_json::from_str(r#"{"path":"a.md","view":"Preview","cursor":3,"scroll":1.0}"#)
                .unwrap();
        assert_eq!((old.path, old.url), (PathBuf::from("a.md"), None));
        let web = TabState {
            url: Some("https://x.org/".into()),
            ..TabState::default()
        };
        let json = serde_json::to_string(&web).unwrap();
        assert_eq!(serde_json::from_str::<TabState>(&json).unwrap(), web);
        let pane = TabState {
            pane: Some("chess/board".into()),
            ..TabState::default()
        };
        let json = serde_json::to_string(&pane).unwrap();
        assert_eq!(serde_json::from_str::<TabState>(&json).unwrap(), pane);
        assert_eq!(old.pane, None);
        assert!(
            !serde_json::to_string(&TabState::default())
                .unwrap()
                .contains("url")
                && !serde_json::to_string(&TabState::default())
                    .unwrap()
                    .contains("pane"),
            "a note's tab writes no url and no pane"
        );
    }

    #[test]
    fn pdf_and_pane_state_round_trip_and_old_tabs_get_defaults() {
        let old: TabState = serde_json::from_str(r#"{"path":"a.pdf"}"#).unwrap();
        assert_eq!(
            (old.pdf, old.preview_line, old.split_ratio),
            (None, None, 0.5)
        );
        assert_eq!(
            (old.scroll_x, old.preview_x, old.blocks_x.len()),
            (0.0, 0.0, 0)
        );
        let json = serde_json::to_string(&old).unwrap();
        assert!(
            !json.contains("_x"),
            "no sideways scroll, nothing written: {json}"
        );
        for zoom in [PdfZoom::FitWidth, PdfZoom::FitHeight, PdfZoom::Scale(1.5)] {
            let t = TabState {
                pdf: Some(PdfView {
                    zoom,
                    page: 3.25,
                    invert: true,
                    x: 40.5,
                }),
                preview_line: Some(12.5),
                scroll_x: 7.5,
                preview_x: 9.0,
                blocks_x: vec![(2, 30.0)],
                split_ratio: 0.3,
                split_modes: (ViewMode::Preview, ViewMode::Source),
                ..TabState::default()
            };
            let json = serde_json::to_string(&t).unwrap();
            assert_eq!(serde_json::from_str::<TabState>(&json).unwrap(), t);
        }
        let partial: TabState =
            serde_json::from_str(r#"{"path":"a.pdf","pdf":{"invert":true}}"#).unwrap();
        assert_eq!(
            partial.pdf,
            Some(PdfView {
                invert: true,
                ..PdfView::default()
            })
        );
    }

    fn leaf(tabs: &[u64], active: usize) -> DockNode {
        DockNode::Leaf {
            tabs: tabs.to_vec(),
            active,
        }
    }

    fn split(fraction: f32, a: DockNode, b: DockNode) -> DockNode {
        DockNode::Split {
            vertical: false,
            fraction,
            a: Box::new(a),
            b: Box::new(b),
        }
    }

    #[test]
    fn dock_layout_round_trips_and_old_or_broken_sessions_load() {
        let mut ws = Workspace::new("w");
        ws.session.tabs = vec![TabState::default(), TabState::default()];
        ws.session.dock = Some(DockLayout {
            main: split(0.3, leaf(&[0], 0), leaf(&[1], 0)),
            windows: vec![leaf(&[2], 0)],
            geoms: vec![],
            sidebar: None,
        });
        let json = serde_json::to_string(&ws).unwrap();
        assert_eq!(serde_json::from_str::<Workspace>(&json).unwrap(), ws);
        let old = r#"{"name":"w","roots":[],"session":{"tabs":[{"path":"a.md"}],"active":0,"expanded":[]}}"#;
        assert_eq!(
            serde_json::from_str::<Workspace>(old).unwrap().session.dock,
            None
        );
        let bad = r#"{"name":"w","session":{"tabs":[{"path":"a.md"}],"dock":{"main":{"tree":7}}}}"#;
        let ws = serde_json::from_str::<Workspace>(bad).unwrap();
        assert_eq!((ws.session.tabs.len(), ws.session.dock), (1, None));
        assert!(
            !serde_json::to_string(&Session::default())
                .unwrap()
                .contains("dock"),
            "no layout, no key"
        );
    }

    #[test]
    fn sidebar_layout_round_trips_maps_and_old_layouts_load_without_it() {
        let l = DockLayout {
            main: leaf(&[0, 9], 0),
            windows: vec![],
            geoms: vec![],
            sidebar: Some(split(0.5, leaf(&[9, 8], 1), leaf(&[7], 0))),
        };
        let json = serde_json::to_string(&l).unwrap();
        assert_eq!(serde_json::from_str::<DockLayout>(&json).unwrap(), l);
        let old = r#"{"main":{"leaf":{"tabs":[0],"active":0}}}"#;
        assert_eq!(
            serde_json::from_str::<DockLayout>(old).unwrap().sidebar,
            None
        );
        let mapped = l.map(Some).unwrap();
        assert_eq!(
            mapped.sidebar,
            Some(split(0.5, leaf(&[8], 0), leaf(&[7], 0))),
            "a view docked twice stays where the main area has it"
        );
        let only_side = DockLayout {
            main: leaf(&[], 0),
            sidebar: Some(leaf(&[7], 0)),
            ..l
        };
        assert_eq!(
            only_side.map(Some).and_then(|m| m.sidebar),
            Some(leaf(&[7], 0))
        );
    }

    #[test]
    fn session_focus_roundtrips_and_old_sessions_load() {
        let old = r#"{"tabs":[],"active":null,"expanded":[]}"#;
        assert_eq!(serde_json::from_str::<Session>(old).unwrap().focus, None);
        let s = Session {
            focus: Some(PathBuf::from("r/a")),
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Session>(&json).unwrap(), s);
        assert!(
            !serde_json::to_string(&Session::default())
                .unwrap()
                .contains("focus")
        );
    }

    #[test]
    fn dock_layout_map_drops_bad_tabs_and_prunes() {
        let in_range = |n: u64| (n < 3).then_some(n + 10);
        let l = DockLayout {
            main: leaf(&[0, 7, 1, 0], 2),
            windows: vec![],
            geoms: vec![],
            sidebar: None,
        };
        assert_eq!(
            l.map(in_range),
            Some(DockLayout {
                main: leaf(&[10, 11], 1),
                windows: vec![],
                geoms: vec![],
                sidebar: None,
            })
        );
        let l = DockLayout {
            main: split(0.5, leaf(&[9], 0), split(2.0, leaf(&[0], 0), leaf(&[1], 0))),
            windows: vec![],
            geoms: vec![],
            sidebar: None,
        };
        assert_eq!(
            l.map(in_range).unwrap().main,
            split(1.0, leaf(&[10], 0), leaf(&[11], 0))
        );
        let l = DockLayout {
            main: split(f32::NAN, leaf(&[0], 5), leaf(&[1], 0)),
            windows: vec![],
            geoms: vec![],
            sidebar: None,
        };
        assert_eq!(
            l.map(in_range).unwrap().main,
            split(0.5, leaf(&[10], 0), leaf(&[11], 0)),
            "bad active falls back to the first tab"
        );
        let l = DockLayout {
            main: leaf(&[0], 0),
            windows: vec![leaf(&[8], 0), leaf(&[0, 2], 0)],
            geoms: vec![],
            sidebar: None,
        };
        assert_eq!(
            l.map(in_range).unwrap().windows,
            vec![leaf(&[12], 0)],
            "0 is in the main area already"
        );
        let l = DockLayout {
            main: leaf(&[5], 0),
            windows: vec![leaf(&[1], 0)],
            geoms: vec![],
            sidebar: None,
        };
        assert_eq!(
            l.map(in_range),
            Some(DockLayout {
                main: leaf(&[], 0),
                windows: vec![leaf(&[11], 0)],
                geoms: vec![],
                sidebar: None,
            })
        );
        assert_eq!(
            DockLayout {
                main: leaf(&[5], 0),
                windows: vec![],
                geoms: vec![],
                sidebar: None,
            }
            .map(in_range),
            None
        );
        let mut deep = leaf(&[0], 0);
        for i in 1..DOCK_MAX_DEPTH as u64 + 3 {
            deep = split(0.5, deep, leaf(&[i], 0));
        }
        let mapped = DockLayout {
            main: deep,
            windows: vec![],
            geoms: vec![],
            sidebar: None,
        }
        .map(Some)
        .unwrap();
        fn depth(n: &DockNode) -> usize {
            match n {
                DockNode::Leaf { .. } => 0,
                DockNode::Split { a, b, .. } => 1 + depth(a).max(depth(b)),
            }
        }
        assert!(depth(&mapped.main) <= DOCK_MAX_DEPTH);
    }

    #[test]
    fn dock_window_geometry_loads_from_old_sessions_stays_aligned_and_hashes_in_points() {
        use crate::config::AuxWindowGeom;
        let old = r#"{"main":{"leaf":{"tabs":[0],"active":0}},"windows":[{"leaf":{"tabs":[1],"active":0}}]}"#;
        assert!(
            serde_json::from_str::<DockLayout>(old)
                .unwrap()
                .geoms
                .is_empty(),
            "a session from before geoms loads"
        );
        let g = |w: f32| AuxWindowGeom {
            width: w,
            height: 300.0,
            x: Some(10.0),
            y: None,
            open: false,
        };
        let l = DockLayout {
            main: leaf(&[0], 0),
            windows: vec![leaf(&[8], 0), leaf(&[1], 0), leaf(&[2], 0)],
            geoms: vec![g(400.0), g(500.0), g(600.0)],
            sidebar: None,
        };
        let json = serde_json::to_string(&l).unwrap();
        assert_eq!(serde_json::from_str::<DockLayout>(&json).unwrap(), l);
        let in_range = |n: u64| (n < 3).then_some(n);
        assert_eq!(
            l.map(in_range).unwrap().geoms,
            vec![g(500.0), g(600.0)],
            "the dropped window's geometry goes with it"
        );
        let short = DockLayout {
            geoms: vec![g(400.0), g(500.0)],
            ..l.clone()
        };
        assert_eq!(short.map(in_range).unwrap().geoms, vec![g(500.0)]);
        let hash = |l: &DockLayout| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            l.hash_into(&mut h);
            std::hash::Hasher::finish(&h)
        };
        let moved = |w: f32| DockLayout {
            geoms: vec![g(w), g(500.0), g(600.0)],
            ..l.clone()
        };
        assert_eq!(
            hash(&l),
            hash(&moved(400.2)),
            "jitter does not mark the session dirty"
        );
        assert_ne!(hash(&l), hash(&moved(420.0)), "a resize does");
    }

    #[test]
    fn insert_root_restores_position() {
        let t = tempfile::tempdir().unwrap();
        let d = |n: &str| {
            let p = normalize(&std::path::absolute(t.path().join(n)).unwrap());
            std::fs::create_dir_all(&p).unwrap();
            p
        };
        let (a, b, c, e) = (d("a"), d("b"), d("c"), d("e"));
        let mut ws = Workspace::new("w");
        ws.roots = vec![a.clone(), c.clone()];
        assert_eq!(ws.insert_root(1, &b), AddRoot::Added);
        assert_eq!(ws.insert_root(0, &b), AddRoot::AlreadyPresent);
        assert_eq!(ws.insert_root(0, &b.join("sub")), AddRoot::NotADirectory);
        assert_eq!(ws.insert_root(99, &e), AddRoot::Added);
        assert_eq!(ws.insert_root(0, &d("a/x")), AddRoot::Nested);
        assert_eq!(ws.roots, [a, b, c, e]);
    }

    #[test]
    fn roots_nested_and_labels() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a/notes");
        let b = t.path().join("b/notes");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(b.join("sub")).unwrap();
        std::fs::write(t.path().join("file"), "").unwrap();
        let mut ws = Workspace::new("w");
        assert_eq!(ws.add_root(&a), AddRoot::Added);
        assert_eq!(ws.add_root(&a), AddRoot::AlreadyPresent);
        assert_eq!(
            ws.add_root(&a.join("..").join("notes")),
            AddRoot::AlreadyPresent
        );
        assert_eq!(ws.add_root(&t.path().join("file")), AddRoot::NotADirectory);
        assert_eq!(ws.add_root(&t.path().join("nope")), AddRoot::NotADirectory);
        assert_eq!(ws.add_root(&t.path().join("a")), AddRoot::Nested);
        std::fs::create_dir_all(a.join("inner")).unwrap();
        assert_eq!(ws.add_root(&a.join("inner")), AddRoot::Nested);
        assert_eq!(ws.add_root(&b), AddRoot::Added);
        assert_eq!(ws.add_root(&b.join("sub")), AddRoot::Nested);
        assert_eq!(ws.roots.len(), 2);
        assert_eq!(ws.root_of(&b.join("sub/x.md")), Some(1));
        assert_eq!(ws.root_of(&t.path().join("zzz")), None);
        assert_eq!(ws.root_label(0), "a/notes");
        assert_eq!(ws.root_label(1), "b/notes");
        assert_eq!(
            ws.display_path(&b.join("sub").join("x.md")),
            "b/notes/sub/x.md"
        );
        ws.remove_root(0);
        assert_eq!(ws.root_label(0), "notes");
        ws.remove_root(9);
    }

    #[test]
    fn store_roundtrip_corrupt_rename() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        let store = WorkspaceStore::new(&dirs);
        assert!(store.list().is_empty());
        assert!(store.load("x").is_none());
        let mut ws = Workspace::new("My Notes/ü");
        ws.roots.push(t.path().to_path_buf());
        ws.session.tabs.push(TabState {
            path: t.path().join("a.md"),
            view: ViewMode::Preview,
            cursor: 5,
            scroll: 2.5,
            ..Default::default()
        });
        ws.session.tabs.push(TabState {
            url: Some("https://example.org/".into()),
            ..TabState::default()
        });
        ws.session.active = Some(0);
        store.save(&ws).unwrap();
        store.save(&Workspace::new("alpha")).unwrap();
        assert_eq!(
            store.list(),
            vec!["alpha".to_string(), "My Notes/ü".to_string()]
        );
        assert_eq!(store.load("My Notes/ü").unwrap(), ws);
        std::fs::write(store.file("alpha"), "garbage{").unwrap();
        assert!(store.load("alpha").is_none());
        store.rename("My Notes/ü", "Beta").unwrap();
        assert!(store.load("My Notes/ü").is_none());
        assert_eq!(store.load("Beta").unwrap().name, "Beta");
        assert!(store.rename("Beta", "alpha").is_err());
        store.delete("Beta").unwrap();
        store.delete("Beta").unwrap();
        assert_eq!(store.list(), vec!["alpha".to_string()]);
        assert!(store.index_cache_file("alpha").starts_with(&dirs.cache));
        assert!(store.tree_cache_file("alpha").starts_with(&dirs.cache));

        store.save(&Workspace::new("Gamma")).unwrap();
        std::fs::create_dir_all(&dirs.cache).unwrap();
        std::fs::write(store.tree_cache_file("Gamma"), b"tree-bytes").unwrap();
        store.rename("Gamma", "Delta").unwrap();
        assert!(!store.tree_cache_file("Gamma").exists());
        assert_eq!(
            std::fs::read(store.tree_cache_file("Delta")).unwrap(),
            b"tree-bytes"
        );
        store.delete("Delta").unwrap();
        assert!(!store.tree_cache_file("Delta").exists());
    }
}
