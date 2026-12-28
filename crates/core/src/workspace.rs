use crate::config::ViewMode;
use crate::paths::AppDirs;
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabState {
    #[serde(serialize_with = "lossy")]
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
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub folds: Vec<(u32, u32)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "lossy_list")]
    pub history: Vec<PathBuf>,
    #[serde(skip_serializing_if = "is_zero")]
    pub hist_pos: usize,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub spots: Vec<Option<Spot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_line: Option<f32>,
    pub split_ratio: f32,
    pub split_modes: (ViewMode, ViewMode),
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf: Option<PdfView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Spot {
    pub cursor: usize,
    pub editor: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_line: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_line: Option<f32>,
    pub view: ViewMode,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClosedTab {
    #[serde(serialize_with = "lossy")]
    pub path: PathBuf,
    #[serde(serialize_with = "lossy_list")]
    pub history: Vec<PathBuf>,
    pub spots: Vec<Option<Spot>>,
    pub hist_pos: usize,
}

impl From<PathBuf> for ClosedTab {
    fn from(path: PathBuf) -> ClosedTab {
        ClosedTab {
            history: vec![path.clone()],
            spots: vec![None],
            hist_pos: 0,
            path,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImageView {
    pub zoom: f32,
    pub pan: [f32; 2],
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
            folds: Vec::new(),
            url: None,
            pane: None,
            history: Vec::new(),
            hist_pos: 0,
            spots: Vec::new(),
            preview_line: None,
            split_ratio: 0.5,
            split_modes: (ViewMode::Source, ViewMode::Preview),
            pdf: None,
            image: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<TabState>,
    pub active: Option<usize>,
    #[serde(serialize_with = "lossy_list")]
    pub expanded: Vec<PathBuf>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub dock: Option<DockLayout>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "lossy_list")]
    pub recent: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "lossy_opt")]
    pub focus: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "lossy_list")]
    pub focus_more: Vec<PathBuf>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub closed: Vec<ClosedTab>,
}

fn lossy<S: Serializer>(p: &Path, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&p.to_string_lossy())
}

fn lossy_list<S: Serializer>(v: &[PathBuf], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(v.iter().map(|p| p.to_string_lossy()))
}

fn lossy_map<S: Serializer>(m: &BTreeMap<PathBuf, String>, s: S) -> Result<S::Ok, S::Error> {
    s.collect_map(m.iter().map(|(p, l)| (p.to_string_lossy(), l)))
}

fn lossy_opt<S: Serializer>(p: &Option<PathBuf>, s: S) -> Result<S::Ok, S::Error> {
    p.as_ref().map(|p| p.to_string_lossy()).serialize(s)
}

fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + serde::de::DeserializeOwned,
{
    let v = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(v).unwrap_or_default())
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<DockNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trees: Vec<TreeView>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct TreeView {
    pub id: u64,
    #[serde(serialize_with = "lossy_list")]
    pub expanded: Vec<PathBuf>,
    #[serde(serialize_with = "lossy_list")]
    pub focus: Vec<PathBuf>,
}

pub const DOCK_MAX_DEPTH: usize = 32;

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
        let right = self.right.as_ref().and_then(|n| n.map(&mut f, 0));
        if main.is_none() && windows.is_empty() && sidebar.is_none() && right.is_none() {
            return None;
        }
        let trees = self
            .trees
            .iter()
            .filter(|t| seen.contains(&t.id))
            .cloned()
            .collect();
        Some(DockLayout {
            main: main.unwrap_or(DockNode::Leaf {
                tabs: Vec::new(),
                active: 0,
            }),
            windows,
            geoms,
            sidebar,
            right,
            trees,
        })
    }

    pub fn hash_into(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.main.hash_into(h);
        (
            self.windows.len(),
            self.sidebar.is_some(),
            self.right.is_some(),
        )
            .hash(h);
        for w in &self.windows {
            w.hash_into(h);
        }
        let pt = |v: f32| v.round() as i64;
        for g in &self.geoms {
            (pt(g.width), pt(g.height), g.x.map(pt), g.y.map(pt)).hash(h);
        }
        for s in [&self.sidebar, &self.right].into_iter().flatten() {
            s.hash_into(h);
        }
        self.trees.hash(h);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub name: String,
    #[serde(serialize_with = "lossy_list")]
    pub roots: Vec<PathBuf>,
    #[serde(
        skip_serializing_if = "BTreeMap::is_empty",
        serialize_with = "lossy_map"
    )]
    pub labels: BTreeMap<PathBuf, String>,
    pub session: Session,
    pub tree_sort: crate::tree::TreeSort,
    #[serde(skip_serializing_if = "WorkspaceGit::is_empty")]
    pub git: WorkspaceGit,
    #[serde(
        skip_serializing_if = "serde_json::Map::is_empty",
        deserialize_with = "object_or_empty"
    )]
    pub settings: crate::overrides::Overrides,
}

fn object_or_empty<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<crate::overrides::Overrides, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Object(m) => m,
        _ => Default::default(),
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceGit {
    #[serde(serialize_with = "lossy_list")]
    pub hidden_repos: Vec<PathBuf>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub name: String,
    pub email: String,
}

impl WorkspaceGit {
    pub fn is_empty(&self) -> bool {
        *self == WorkspaceGit::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddRoot {
    Added,
    AlreadyPresent,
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
            labels: BTreeMap::new(),
            session: Session::default(),
            tree_sort: Default::default(),
            git: WorkspaceGit::default(),
            settings: Default::default(),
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
        if self.roots.contains(&abs) {
            return AddRoot::AlreadyPresent;
        }
        self.roots.push(abs);
        AddRoot::Added
    }

    pub fn remove_root(&mut self, idx: usize) -> Option<String> {
        if idx >= self.roots.len() {
            return None;
        }
        let root = self.roots.remove(idx);
        self.labels.remove(&root)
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

    pub fn move_root(&mut self, from: usize, to: usize) -> bool {
        if from >= self.roots.len() || from == to.min(self.roots.len() - 1) {
            return false;
        }
        let p = self.roots.remove(from);
        self.roots.insert(to.min(self.roots.len()), p);
        true
    }

    pub fn set_root_label(&mut self, idx: usize, label: &str) {
        let Some(root) = self.roots.get(idx) else {
            return;
        };
        let label = label.trim();
        if label.is_empty() || label == Self::folder_name(root) {
            self.labels.remove(root);
        } else {
            self.labels.insert(root.clone(), label.to_string());
        }
    }

    pub fn root_of(&self, path: &Path) -> Option<usize> {
        self.roots
            .iter()
            .enumerate()
            .filter(|(_, r)| path.starts_with(r))
            .max_by_key(|(_, r)| r.components().count())
            .map(|(i, _)| i)
    }

    pub fn folder_name(p: &Path) -> String {
        p.file_name().map_or_else(
            || p.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    pub fn root_label(&self, idx: usize) -> String {
        let Some(root) = self.roots.get(idx) else {
            return String::new();
        };
        if let Some(l) = self.labels.get(root) {
            return l.clone();
        }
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
    locks: PathBuf,
    write_lock: PathBuf,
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
            locks: dirs.locks(),
            write_lock: dirs.write_lock(),
        }
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.json", slug(name)))
    }

    pub fn list(&self) -> Vec<String> {
        self.list_checked().unwrap_or_default()
    }

    fn list_checked(&self) -> io::Result<Vec<String>> {
        let mut v: Vec<String> = match std::fs::read_dir(&self.dir) {
            Ok(rd) => rd
                .filter_map(std::result::Result::ok)
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) != Some("json") {
                        return None;
                    }
                    unslug(p.file_stem()?.to_str()?)
                })
                .collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        v.sort_by_cached_key(|s| s.to_lowercase());
        Ok(v)
    }

    pub fn load(&self, name: &str) -> Option<Workspace> {
        self.load_checked(name).ok().flatten()
    }

    pub fn load_checked(&self, name: &str) -> io::Result<Option<Workspace>> {
        let ws: Option<Workspace> = crate::merge::read_stored(&self.file(name), false)?;
        Ok(ws.map(|mut ws| {
            ws.name = name.to_string();
            let roots = &ws.roots;
            ws.labels.retain(|r, _| roots.contains(r));
            ws
        }))
    }

    pub fn reset_broken(&self, name: &str) -> io::Result<()> {
        crate::instance::locked(&self.write_lock, || {
            match crate::merge::read_stored::<Workspace>(&self.file(name), true)? {
                Some(_) => Ok(()),
                None => self.save(&Workspace::new(name)),
            }
        })
    }

    pub fn save(&self, ws: &Workspace) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let json = serde_json::to_vec_pretty(ws).map_err(io::Error::other)?;
        crate::textio::atomic_write(&self.file(&ws.name), &json)
    }

    pub fn save_merged(
        &self,
        ws: &Workspace,
        base: &mut Option<Workspace>,
        owns_session: bool,
    ) -> io::Result<()> {
        let value = |w: &Workspace| serde_json::to_value(w).map_err(io::Error::other);
        crate::instance::locked(&self.write_lock, || {
            let disk: Option<Workspace> =
                crate::merge::read_stored(&self.file(&ws.name), owns_session)?;
            let old = base.as_ref().filter(|b| b.name == ws.name);
            let session = match &disk {
                _ if owns_session => ws.session.clone(),
                Some(d) => d.session.clone(),
                None => Session::default(),
            };
            let bare = |w: &Workspace| Workspace {
                session: Session::default(),
                ..w.clone()
            };
            let mut out = match &disk {
                None => bare(ws),
                Some(d) => {
                    let old = old.map_or(Ok(serde_json::Value::Null), |b| value(&bare(b)))?;
                    let merged = crate::merge::merge(&old, &value(&bare(ws))?, &value(&bare(d))?);
                    serde_json::from_value(merged).unwrap_or_else(|_| bare(ws))
                }
            };
            out.session = session;
            if disk.as_ref() != Some(&out) {
                self.save(&out)?;
            }
            *base = Some(bare(ws));
            Ok(())
        })
    }

    pub fn hold_session(&self, name: &str) -> crate::instance::Hold {
        crate::instance::hold(&self.locks.join(format!("ws-{}", slug(name))))
    }

    fn shown_lock(&self, name: &str) -> PathBuf {
        self.locks.join(format!("show-{}", slug(name)))
    }

    pub fn hold_shown(&self, name: &str) -> Option<crate::instance::Lock> {
        crate::instance::hold_shared(&self.shown_lock(name))
    }

    pub fn shown_elsewhere(&self, name: &str) -> bool {
        matches!(
            crate::instance::hold(&self.shown_lock(name)),
            crate::instance::Hold::Taken
        )
    }

    pub fn untitled_tabs(
        &self,
        untitled: &Path,
    ) -> io::Result<std::collections::HashMap<PathBuf, String>> {
        let mut out = std::collections::HashMap::new();
        for name in self.list_checked()? {
            let ws = self.load_checked(&name)?;
            let tabs = ws.map(|w| w.session.tabs).unwrap_or_default();
            for t in tabs {
                if crate::untitled::number_of(untitled, &t.path).is_some() {
                    out.insert(t.path, name.clone());
                }
            }
        }
        Ok(out)
    }

    pub fn delete(&self, name: &str) -> io::Result<()> {
        match std::fs::remove_file(self.file(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => {
                let _ = std::fs::remove_file(self.index_cache_file(name));
                let _ = std::fs::remove_file(self.tree_cache_file(name));
                let _ = std::fs::remove_file(self.words_file(name));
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
        let (list, moved) = (self.words_file(old), self.words_file(new));
        match std::fs::rename(&list, &moved) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        if let Err(e) = self.save(&ws) {
            let _ = std::fs::rename(&moved, &list);
            return Err(e);
        }
        let _ = std::fs::rename(self.index_cache_file(old), self.index_cache_file(new));
        let _ = std::fs::rename(self.tree_cache_file(old), self.tree_cache_file(new));
        self.delete(old)
    }

    pub fn words_file(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.words.txt", slug(name)))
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
    fn two_programs_on_one_workspace_keep_each_others_folders_and_one_owns_the_session() {
        let t = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::new(&AppDirs::at(t.path()));
        let mut one = Workspace::new("w");
        one.roots = vec!["/a".into()];
        one.session.recent = vec!["/a/one.md".into()];
        store.save(&one).unwrap();
        let mut two = store.load("w").unwrap();
        let (mut base1, mut base2) = (Some(one.clone()), Some(two.clone()));
        let crate::instance::Hold::Mine(_owner) = store.hold_session("w") else {
            panic!("free")
        };
        assert!(matches!(
            store.hold_session("w"),
            crate::instance::Hold::Taken
        ));
        two.roots.push("/two".into());
        two.session.recent = vec!["/two/x.md".into()];
        store.save_merged(&two, &mut base2, false).unwrap();
        one.roots.push("/one".into());
        one.labels.insert("/one".into(), "One".into());
        one.session.recent = vec!["/a/last.md".into()];
        store.save_merged(&one, &mut base1, true).unwrap();
        store.save_merged(&two, &mut base2, false).unwrap();
        let got = store.load("w").unwrap();
        let roots: Vec<PathBuf> = ["/a", "/one", "/two"].map(PathBuf::from).into();
        assert_eq!(got.roots, roots);
        assert_eq!(got.labels.len(), 1);
        assert_eq!(got.session.recent, [PathBuf::from("/a/last.md")]);
    }

    #[cfg(unix)]
    #[test]
    fn a_removed_folder_stays_removed_after_a_failed_save() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::new(&AppDirs::at(t.path()));
        let mut ws = Workspace::new("w");
        ws.roots = vec!["/a".into(), "/b".into()];
        store.save(&ws).unwrap();
        let mut base = Some(ws.clone());
        ws.roots.pop();
        let file = store.file("w");
        let dir = file.parent().unwrap();
        let mode = |m| std::fs::set_permissions(dir, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o555);
        let failed = store.save_merged(&ws, &mut base, true).is_err();
        mode(0o755);
        assert!(failed, "a folder without write permission");
        store.save_merged(&ws, &mut base, true).unwrap();
        assert_eq!(store.load("w").unwrap().roots, [PathBuf::from("/a")]);
    }

    #[cfg(unix)]
    #[test]
    fn a_workspace_folder_that_cannot_be_listed_is_an_error() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::new(&AppDirs::at(t.path()));
        assert!(
            store.untitled_tabs(t.path()).unwrap().is_empty(),
            "none yet"
        );
        store.save(&Workspace::new("w")).unwrap();
        let mode =
            |m| std::fs::set_permissions(&store.dir, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o000);
        let listed = store.untitled_tabs(t.path());
        mode(0o755);
        assert!(listed.is_err());
    }

    #[test]
    fn a_workspace_file_that_cannot_be_read_is_never_replaced() {
        let t = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::new(&AppDirs::at(t.path()));
        let mut ws = Workspace::new("w");
        store.save(&ws).unwrap();
        ws.roots.push("/a".into());
        let file = store.file("w");
        let aside = file.with_extension("json.broken");
        std::fs::write(&file, "{ half a file").unwrap();
        assert!(store.save_merged(&ws, &mut None, false).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ half a file");
        store.save_merged(&ws, &mut None, true).unwrap();
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{ half a file");
        assert_eq!(store.load("w").unwrap().roots, ws.roots);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m));
            mode(0o000).unwrap();
            ws.roots.push("/b".into());
            let failed = store.save_merged(&ws, &mut None, true).is_err();
            mode(0o644).unwrap();
            assert!(failed && store.load("w").unwrap().roots.len() == 1);
        }
    }

    #[test]
    fn unreadable_history_data_never_costs_the_workspace() {
        let t = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::new(&AppDirs::at(t.path()));
        store.save(&Workspace::new("w")).unwrap();
        let text = r#"{"name":"w","session":{"tabs":[{"path":"/a.md","spots":[{"editor":null}]}],"closed":3}}"#;
        std::fs::write(store.file("w"), text).unwrap();
        let s = store.load("w").expect("still loads").session;
        assert_eq!((s.tabs.len(), s.closed.len()), (1, 0));
        assert!(s.tabs[0].spots.is_empty());
    }

    #[test]
    fn settings_overrides_round_trip_and_a_broken_value_loads_as_none() {
        let t = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::new(&AppDirs::at(t.path()));
        let mut ws = Workspace::new("w");
        ws.settings
            .insert("show_line_numbers".into(), serde_json::Value::Bool(true));
        store.save(&ws).unwrap();
        assert_eq!(store.load("w").unwrap().settings, ws.settings);
        std::fs::write(store.file("v"), br#"{"roots": [], "settings": 3}"#).unwrap();
        assert!(store.load("v").unwrap().settings.is_empty());
        store.save(&Workspace::new("u")).unwrap();
        assert!(
            !String::from_utf8(std::fs::read(store.file("u")).unwrap())
                .unwrap()
                .contains("settings")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_does_not_stop_the_session_from_saving() {
        use std::os::unix::ffi::OsStringExt;
        let bad = PathBuf::from(std::ffi::OsString::from_vec(b"/n/caf\xe9.md".to_vec()));
        let mut ws = Workspace::new("w");
        ws.roots = vec![PathBuf::from("/n"), bad.clone()];
        let tab = |path: &PathBuf| TabState {
            path: path.clone(),
            history: vec![bad.clone()],
            ..TabState::default()
        };
        ws.session = Session {
            tabs: vec![tab(&bad), tab(&PathBuf::from("/n/a.md"))],
            expanded: vec![bad.clone()],
            recent: vec![bad.clone()],
            focus: Some(bad.clone()),
            focus_more: vec![bad.clone()],
            ..Session::default()
        };
        let json = serde_json::to_string(&ws).expect("saved");
        let back: Workspace = serde_json::from_str(&json).expect("loads");
        assert_eq!(back.session.tabs[1].path, Path::new("/n/a.md"));
        assert_eq!(back.session.tabs[0].path, Path::new("/n/caf\u{fffd}.md"));
        assert_eq!(back.roots[0], Path::new("/n"));
    }

    #[test]
    fn workspace_git_prefs_default_when_missing_and_round_trip() {
        let old: Workspace = serde_json::from_str(r#"{"name":"w","roots":["/a"]}"#).unwrap();
        assert!(old.git.is_empty());
        assert!(!serde_json::to_string(&old).unwrap().contains("\"git\""));
        let ws = Workspace {
            git: WorkspaceGit {
                hidden_repos: vec!["/a/r".into()],
                include: vec!["notes".into()],
                exclude: vec!["/a/vendor".into()],
                name: "Ann".into(),
                email: "ann@example.com".into(),
            },
            ..old
        };
        let json = serde_json::to_string(&ws).unwrap();
        assert_eq!(serde_json::from_str::<Workspace>(&json).unwrap(), ws);
    }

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
            right: None,
            trees: Vec::new(),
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
            right: Some(leaf(&[7, 6], 1)),
            trees: Vec::new(),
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
        assert_eq!(mapped.right, Some(leaf(&[6], 0)));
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
            focus_more: vec![PathBuf::from("r2")],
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
            right: None,
            trees: Vec::new(),
        };
        assert_eq!(
            l.map(in_range),
            Some(DockLayout {
                main: leaf(&[10, 11], 1),
                windows: vec![],
                geoms: vec![],
                sidebar: None,
                right: None,
                trees: Vec::new(),
            })
        );
        let l = DockLayout {
            main: split(0.5, leaf(&[9], 0), split(2.0, leaf(&[0], 0), leaf(&[1], 0))),
            windows: vec![],
            geoms: vec![],
            sidebar: None,
            right: None,
            trees: Vec::new(),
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
            right: None,
            trees: Vec::new(),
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
            right: None,
            trees: Vec::new(),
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
            right: None,
            trees: Vec::new(),
        };
        assert_eq!(
            l.map(in_range),
            Some(DockLayout {
                main: leaf(&[], 0),
                windows: vec![leaf(&[11], 0)],
                geoms: vec![],
                sidebar: None,
                right: None,
                trees: Vec::new(),
            })
        );
        assert_eq!(
            DockLayout {
                main: leaf(&[5], 0),
                windows: vec![],
                geoms: vec![],
                sidebar: None,
                right: None,
                trees: Vec::new(),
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
            right: None,
            trees: Vec::new(),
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
            right: None,
            trees: Vec::new(),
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
        let ax = d("a/x");
        assert_eq!(ws.insert_root(0, &ax), AddRoot::Added);
        assert_eq!(ws.roots, [ax, a, b, c, e]);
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
        assert_eq!(ws.add_root(&b), AddRoot::Added);
        assert_eq!(ws.add_root(&b.join("sub")), AddRoot::Added);
        assert_eq!(ws.add_root(&t.path().join("b")), AddRoot::Added);
        assert_eq!(ws.roots.len(), 4);
        assert_eq!(ws.root_of(&b.join("sub/x.md")), Some(2));
        assert_eq!(ws.root_of(&b.join("x.md")), Some(1));
        assert_eq!(ws.root_of(&t.path().join("b/x.md")), Some(3));
        ws.roots.truncate(2);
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
        std::fs::write(store.words_file("Gamma"), "word\n").unwrap();
        store.rename("Gamma", "Delta").unwrap();
        assert!(!store.words_file("Gamma").exists());
        assert_eq!(
            std::fs::read_to_string(store.words_file("Delta")).unwrap(),
            "word\n"
        );
        assert!(!store.tree_cache_file("Gamma").exists());
        assert_eq!(
            std::fs::read(store.tree_cache_file("Delta")).unwrap(),
            b"tree-bytes"
        );
        store.delete("Delta").unwrap();
        assert!(!store.words_file("Delta").exists());
        assert!(!store.tree_cache_file("Delta").exists());
    }

    #[test]
    fn a_rename_that_cannot_take_the_word_list_leaves_one_workspace() {
        let t = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::new(&AppDirs::at(t.path()));
        store.save(&Workspace::new("old")).unwrap();
        std::fs::write(store.words_file("old"), "word\n").unwrap();
        std::fs::create_dir_all(store.words_file("new").join("in the way")).unwrap();
        assert!(store.rename("old", "new").is_err());
        assert_eq!(store.list(), ["old"]);
        std::fs::remove_dir_all(store.words_file("new")).unwrap();
        store.rename("old", "new").unwrap();
        assert_eq!(store.list(), ["new"]);
        assert!(store.words_file("new").exists());
    }

    #[test]
    fn root_labels_round_trip_and_old_files_load_unchanged() {
        let old: Workspace =
            serde_json::from_str(r#"{"name":"w","roots":["/a/notes","/b/notes"]}"#).unwrap();
        assert!(old.labels.is_empty());
        assert!(!serde_json::to_string(&old).unwrap().contains("labels"));
        let mut ws = old.clone();
        ws.set_root_label(1, "  Home  ");
        assert_eq!(ws.root_label(1), "Home");
        assert_eq!(ws.root_label(0), "a/notes");
        let json = serde_json::to_string(&ws).unwrap();
        assert!(json.contains(r#""labels":{"/b/notes":"Home"}"#), "{json}");
        assert_eq!(serde_json::from_str::<Workspace>(&json).unwrap(), ws);
        ws.set_root_label(1, "");
        assert_eq!(ws, old);
        ws.set_root_label(0, "notes");
        assert_eq!(ws, old, "the folder name itself is no label");
        ws.set_root_label(7, "x");
        assert_eq!(ws, old);
    }

    #[test]
    fn removing_a_root_takes_its_label_and_load_prunes_stale_ones() {
        let t = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::new(&AppDirs::at(t.path()));
        let mut ws = Workspace::new("w");
        ws.roots = ["/a", "/b"].map(PathBuf::from).to_vec();
        ws.set_root_label(0, "First");
        ws.set_root_label(1, "Second");
        assert_eq!(ws.remove_root(0).as_deref(), Some("First"));
        assert_eq!(ws.remove_root(5), None);
        assert_eq!(ws.labels.len(), 1);
        ws.labels.insert(PathBuf::from("/gone"), "Old".into());
        store.save(&ws).unwrap();
        let back = store.load("w").unwrap();
        assert_eq!(back.labels.keys().collect::<Vec<_>>(), [Path::new("/b")]);
    }

    #[test]
    fn move_root_reorders_and_keeps_labels() {
        let mut ws = Workspace::new("w");
        ws.roots = ["/a", "/b", "/c"].map(PathBuf::from).to_vec();
        ws.set_root_label(0, "First");
        assert!(ws.move_root(0, 2));
        assert_eq!(ws.roots, ["/b", "/c", "/a"].map(PathBuf::from));
        assert_eq!(ws.root_label(2), "First");
        assert!(ws.move_root(2, 1));
        assert_eq!(ws.roots, ["/b", "/a", "/c"].map(PathBuf::from));
        assert!(!ws.move_root(1, 1));
        assert!(!ws.move_root(3, 0));
        assert!(ws.move_root(0, 9));
        assert_eq!(ws.roots, ["/a", "/c", "/b"].map(PathBuf::from));
    }
}
