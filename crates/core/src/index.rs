use crate::glob::ExcludeSet;
use crate::kind::FileKind;
use crate::links::{Heading, NoteScan, OutLink, scan_markdown, scan_typst};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded, unbounded};
use parking_lot::{Mutex, RwLock};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};
use unicode_normalization::UnicodeNormalization;

pub type NoteId = u32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteMeta {
    pub id: NoteId,
    pub path: PathBuf,
    pub root: u16,
    pub rel: String,
    pub stem: String,
    pub kind: FileKind,
    pub mtime_ms: u64,
    pub size: u64,
    pub title: Option<String>,
    pub headings: Vec<Heading>,
    pub links: Vec<OutLink>,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub file_args: Vec<crate::typst_paths::FileArg>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backlink {
    pub from: NoteId,
    pub line: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct FileRef<'a> {
    pub path: &'a Path,
    pub root: u16,
    pub rel: &'a str,
}

struct Slot {
    meta: NoteMeta,
    rel_lc: Arc<str>,
    rel_lc_noext: String,
}

struct FileSlot {
    root: u16,
    rel: Arc<str>,
    rel_lc: Arc<str>,
    note: Option<NoteId>,
}

pub(crate) struct Prepared {
    path: Arc<Path>,
    fname: String,
    fname_bucket: Vec<Arc<Path>>,
    file: FileSlot,
    note: Option<PreparedNote>,
}

struct PreparedNote {
    slot: Slot,
    stem_lc: String,
    stem_bucket: Vec<NoteId>,
    aliases_lc: Vec<String>,
}

impl Prepared {
    pub(crate) fn new(
        path: PathBuf,
        root: u16,
        rel: String,
        kind: FileKind,
        note: Option<NoteData>,
    ) -> Prepared {
        let rel_lc: Arc<str> = fold(&rel).into();
        let key: Arc<Path> = path.as_path().into();
        let fname = rel_lc.rsplit('/').next().unwrap_or("").to_string();
        let note = note.map(|nd| {
            let stem = FileKind::note_stem(&path).unwrap_or_default().into_owned();
            let stem_lc = fold(stem.trim());
            let noext = strip_note_ext(&rel_lc).0;
            let rel_lc_noext = match noext.rsplit_once('/') {
                Some((dir, name)) => format!("{dir}/{}", name.trim()),
                None => noext.trim().to_string(),
            };
            let NoteScan {
                title,
                headings,
                links,
                tags,
                aliases,
                file_args,
                ..
            } = nd.scan;
            let aliases_lc = aliases.iter().map(|a| fold(a)).collect();
            let meta = NoteMeta {
                id: 0,
                path,
                root,
                rel: rel.clone(),
                stem,
                kind,
                mtime_ms: nd.mtime_ms,
                size: nd.size,
                title,
                headings,
                links,
                tags,
                aliases,
                file_args,
            };
            PreparedNote {
                slot: Slot {
                    meta,
                    rel_lc: rel_lc.clone(),
                    rel_lc_noext,
                },
                stem_lc,
                stem_bucket: Vec::with_capacity(1),
                aliases_lc,
            }
        });
        Prepared {
            fname_bucket: vec![key.clone()],
            path: key,
            fname,
            file: FileSlot {
                root,
                rel: rel.into(),
                rel_lc,
                note: None,
            },
            note,
        }
    }
}

type BacklinkMap = FxHashMap<NoteId, Vec<Backlink>>;
type TagList = Arc<[(String, u32)]>;

fn same_scan(m: &NoteMeta, s: &NoteScan) -> bool {
    m.headings == s.headings && m.links == s.links && same_but_lines(m, s)
}

fn same_but_lines(m: &NoteMeta, s: &NoteScan) -> bool {
    m.title == s.title
        && (m.headings.iter().map(|h| (h.level, &h.text)))
            .eq(s.headings.iter().map(|h| (h.level, &h.text)))
        && (m.links.iter().map(|l| (l.embed, &l.target)))
            .eq(s.links.iter().map(|l| (l.embed, &l.target)))
        && m.tags == s.tags
        && m.aliases == s.aliases
        && m.file_args == s.file_args
}

#[derive(Default)]
pub struct Index {
    roots: Vec<PathBuf>,
    slots: Vec<Option<Slot>>,
    free: Vec<NoteId>,
    by_stem: FxHashMap<String, Vec<NoteId>>,
    by_alias: FxHashMap<String, Vec<NoteId>>,
    files: FxHashMap<Arc<Path>, FileSlot>,
    by_fname: FxHashMap<String, Vec<Arc<Path>>>,
    n_notes: usize,
    generation: u64,
    link_generation: u64,
    name_generation: u64,
    changes: u64,
    backlink_cache: Mutex<Option<(u64, Arc<BacklinkMap>)>>,
    tag_cache: Mutex<Option<(u64, TagList)>>,
    path_cache: Mutex<Option<(u64, Arc<[PathBuf]>)>>,
}

pub(crate) struct NoteData {
    pub mtime_ms: u64,
    pub size: u64,
    pub scan: NoteScan,
}

fn strip_target_prefixes(t: &str) -> &str {
    let mut s = t.trim();
    loop {
        if let Some(r) = s.strip_prefix("./").or_else(|| s.strip_prefix(".\\")) {
            s = r;
        } else if let Some(r) = s.strip_prefix('/').or_else(|| s.strip_prefix('\\')) {
            s = r;
        } else {
            break;
        }
    }
    s
}

#[inline]
fn with_norm_target<R>(target: &str, f: impl FnOnce(&str) -> R) -> R {
    let s = strip_target_prefixes(target);
    let mut needs_norm = false;
    let mut is_ascii = true;
    for &b in s.as_bytes() {
        if b >= 0x80 {
            is_ascii = false;
            break;
        }
        needs_norm |= b.is_ascii_uppercase() | (b == b'\\');
    }
    let mut buf: [u8; 256];
    let owned: String;
    let norm: &str = if is_ascii && !needs_norm {
        s
    } else if is_ascii && s.len() <= 256 {
        buf = [0u8; 256];
        for (dst, &b) in buf.iter_mut().zip(s.as_bytes()) {
            *dst = if b == b'\\' {
                b'/'
            } else {
                b.to_ascii_lowercase()
            };
        }
        if let Ok(norm) = std::str::from_utf8(&buf[..s.len()]) {
            norm
        } else {
            owned = s.replace('\\', "/").to_lowercase();
            &owned
        }
    } else {
        owned = if s.as_bytes().contains(&b'\\') {
            fold(&s.replace('\\', "/"))
        } else {
            fold(s)
        };
        &owned
    };
    f(norm)
}

pub fn fold(s: &str) -> String {
    if s.is_ascii() {
        s.to_ascii_lowercase()
    } else if unicode_normalization::is_nfc_quick(s.chars())
        == unicode_normalization::IsNormalized::Yes
    {
        s.to_lowercase()
    } else {
        s.nfc().collect::<String>().to_lowercase()
    }
}

fn ends_with_component(hay: &str, needle: &str) -> bool {
    hay.ends_with(needle)
        && (hay.len() == needle.len() || hay.as_bytes()[hay.len() - needle.len() - 1] == b'/')
}

fn strip_note_ext(name: &str) -> (&str, bool) {
    const EXCALIDRAW_MD: &str = ".excalidraw.md";
    if cfg!(feature = "excalidraw")
        && crate::kind::is_on(crate::kind::EXCALIDRAW)
        && name.len() > EXCALIDRAW_MD.len()
        && name.as_bytes()[name.len() - EXCALIDRAW_MD.len()..]
            .eq_ignore_ascii_case(EXCALIDRAW_MD.as_bytes())
    {
        let stem = &name[..name.len() - EXCALIDRAW_MD.len()];
        if !stem.ends_with('/') && !stem.ends_with('\\') {
            return (stem, true);
        }
    }
    if let Some((stem, ext)) = name.rsplit_once('.') {
        if !stem.is_empty()
            && !stem.ends_with('/')
            && !stem.ends_with('\\')
            && FileKind::from_ext(ext).is_note()
        {
            return (stem, true);
        }
    }
    (name, false)
}

pub fn lexical_join(base: &Path, rel: &str) -> PathBuf {
    push_lexical(base.to_path_buf(), Path::new(rel))
}

pub fn lexical(path: &Path) -> PathBuf {
    push_lexical(PathBuf::new(), path)
}

fn push_lexical(mut out: PathBuf, rel: &Path) -> PathBuf {
    for c in rel.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

impl Index {
    pub fn new() -> Index {
        Index::default()
    }

    pub fn len(&self) -> usize {
        self.n_notes
    }

    pub fn is_empty(&self) -> bool {
        self.n_notes == 0
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn link_generation(&self) -> u64 {
        self.link_generation
    }

    pub fn name_generation(&self) -> u64 {
        self.name_generation
    }

    #[doc(hidden)]
    pub fn insert_plain_file(&mut self, path: PathBuf, root: u16, rel: String) {
        let kind = FileKind::from_path(&path);
        if kind.is_note() {
            return;
        }
        self.insert(path, root, rel, kind, None);
        self.bump();
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub fn notes(&self) -> impl Iterator<Item = &NoteMeta> {
        self.slots
            .iter()
            .filter_map(|s| s.as_ref().map(|s| &s.meta))
    }

    pub fn get(&self, id: NoteId) -> Option<&NoteMeta> {
        self.slots.get(id as usize)?.as_ref().map(|s| &s.meta)
    }

    pub fn folder_note(&self, dir: &Path) -> Option<&Path> {
        let name = dir.file_name()?.to_string_lossy();
        let mut found = None;
        for m in self
            .by_stem
            .get(&fold(name.trim()))?
            .iter()
            .filter_map(|&id| self.get(id))
            .filter(|m| m.stem == name && m.path.parent() == Some(dir))
        {
            match m.kind {
                FileKind::Markdown => return Some(&m.path),
                FileKind::Typst => found = Some(m.path.as_path()),
                _ => {}
            }
        }
        found
    }

    pub fn has_file(&self, path: &Path) -> bool {
        self.files.contains_key(path)
    }

    pub fn by_path(&self, path: &Path) -> Option<NoteId> {
        self.files.get(path)?.note
    }

    pub fn file_rels(&self) -> impl Iterator<Item = (Arc<str>, u16)> + '_ {
        self.files.values().map(|f| (f.rel.clone(), f.root))
    }

    pub fn files(&self) -> impl Iterator<Item = FileRef<'_>> {
        self.files.iter().map(|(p, f)| FileRef {
            path: p,
            root: f.root,
            rel: &f.rel,
        })
    }

    pub(crate) fn with_capacity(roots: Vec<PathBuf>, cap: usize) -> Index {
        let mut ix = Index {
            roots,
            ..Index::default()
        };
        ix.reserve(cap);
        ix
    }

    pub(crate) fn reserve(&mut self, cap: usize) {
        self.slots.reserve(cap);
        self.files.reserve(cap);
        self.by_stem.reserve(cap);
        self.by_fname.reserve(cap);
    }

    fn reorder_roots(&mut self, roots: &[PathBuf]) -> bool {
        let Some(map) = permutation(&self.roots, roots) else {
            return false;
        };
        for s in self.slots.iter_mut().flatten() {
            s.meta.root = map[s.meta.root as usize];
        }
        for f in self.files.values_mut() {
            f.root = map[f.root as usize];
        }
        self.roots = roots.to_vec();
        self.bump();
        true
    }

    #[cfg(test)]
    pub(crate) fn set_roots(&mut self, roots: Vec<PathBuf>) {
        self.roots = roots;
    }

    pub(crate) fn bump(&mut self) {
        self.generation += 1;
        self.changes += 1;
    }

    fn restamp(&mut self, path: &Path, mtime_ms: u64, size: u64) {
        if let Some(id) = self.by_path(path)
            && let Some(Some(slot)) = self.slots.get_mut(id as usize)
        {
            slot.meta.mtime_ms = mtime_ms;
            slot.meta.size = size;
            self.changes += 1;
        }
    }

    fn move_lines(&mut self, path: &Path, scan: NoteScan, mtime_ms: u64, size: u64) {
        if let Some(id) = self.by_path(path)
            && let Some(Some(slot)) = self.slots.get_mut(id as usize)
        {
            self.link_generation += u64::from(slot.meta.links != scan.links);
            slot.meta.headings = scan.headings;
            slot.meta.links = scan.links;
            self.restamp(path, mtime_ms, size);
        }
    }

    pub(crate) fn insert(
        &mut self,
        path: PathBuf,
        root: u16,
        rel: String,
        kind: FileKind,
        note: Option<NoteData>,
    ) {
        self.insert_prepared(Prepared::new(path, root, rel, kind, note));
    }

    pub(crate) fn insert_prepared(&mut self, p: Prepared) {
        use std::collections::hash_map::Entry;
        let Prepared {
            path,
            fname,
            fname_bucket,
            mut file,
            note,
        } = p;
        let old = self.by_path(&path);
        file.note = old;
        if let Some(n) = note {
            let same_links = old
                .and_then(|id| self.get(id))
                .is_some_and(|m| m.links == n.slot.meta.links && m.aliases == n.slot.meta.aliases);
            self.link_generation += u64::from(!same_links);
            let same_names = old
                .and_then(|id| self.get(id))
                .is_some_and(|m| m.aliases == n.slot.meta.aliases);
            self.name_generation += u64::from(!same_names);
            if let Some(id) = old {
                self.unlink_names(id);
                self.n_notes -= 1;
            }
            let id = old.or_else(|| self.free.pop()).unwrap_or_else(|| {
                self.slots.push(None);
                (self.slots.len() - 1) as NoteId
            });
            file.note = Some(id);
            let mut slot = n.slot;
            slot.meta.id = id;
            let mut bucket = n.stem_bucket;
            bucket.push(id);
            match self.by_stem.entry(n.stem_lc) {
                Entry::Vacant(b) => {
                    b.insert(bucket);
                }
                Entry::Occupied(mut b) => b.get_mut().push(id),
            }
            for a in n.aliases_lc {
                self.by_alias.entry(a).or_default().push(id);
            }
            self.slots[id as usize] = Some(slot);
            self.n_notes += 1;
        }
        if self.files.insert(path, file).is_none() {
            self.name_generation += 1;
            match self.by_fname.entry(fname) {
                Entry::Vacant(b) => {
                    b.insert(fname_bucket);
                }
                Entry::Occupied(mut b) => b.get_mut().extend(fname_bucket),
            }
        }
    }

    fn unlink_names(&mut self, id: NoteId) {
        let Some(slot) = self.slots[id as usize].as_ref() else {
            return;
        };
        let stem = fold(slot.meta.stem.trim());
        let aliases: Vec<String> = slot.meta.aliases.iter().map(|a| fold(a)).collect();
        if let Some(v) = self.by_stem.get_mut(&stem) {
            v.retain(|&x| x != id);
            if v.is_empty() {
                self.by_stem.remove(&stem);
            }
        }
        for a in aliases {
            if let Some(v) = self.by_alias.get_mut(&a) {
                v.retain(|&x| x != id);
                if v.is_empty() {
                    self.by_alias.remove(&a);
                }
            }
        }
    }

    pub(crate) fn remove(&mut self, path: &Path) -> bool {
        let Some(f) = self.files.remove(path) else {
            return false;
        };
        self.name_generation += 1;
        let fname = f.rel_lc.rsplit('/').next().unwrap_or("").to_string();
        if let Some(v) = self.by_fname.get_mut(&fname) {
            v.retain(|p| **p != *path);
            if v.is_empty() {
                self.by_fname.remove(&fname);
            }
        }
        if let Some(id) = f.note {
            self.link_generation += 1;
            self.unlink_names(id);
            self.slots[id as usize] = None;
            self.free.push(id);
            self.n_notes -= 1;
        }
        true
    }

    pub(crate) fn paths_under(&self, dir: &Path) -> Vec<Arc<Path>> {
        let d = dir.as_os_str().as_encoded_bytes();
        let sep = |c: u8| c == std::path::MAIN_SEPARATOR as u8 || (cfg!(windows) && c == b'/');
        let d = match d.split_last() {
            Some((&c, rest)) if sep(c) && !rest.is_empty() => rest,
            _ => d,
        };
        self.files
            .keys()
            .filter(|p| {
                let b = p.as_os_str().as_encoded_bytes();
                b.starts_with(d)
                    && (b.len() == d.len() || sep(b[d.len()]) || d.last().is_some_and(|&c| sep(c)))
            })
            .cloned()
            .collect()
    }

    fn root_of(&self, path: &Path) -> Option<u16> {
        if let Some(f) = self.files.get(path) {
            return Some(f.root);
        }
        self.roots
            .iter()
            .enumerate()
            .filter(|(_, r)| path.starts_with(r))
            .max_by_key(|(_, r)| r.components().count())
            .map(|(i, _)| i as u16)
    }

    fn resolve_relative(&self, target: &str, from: Option<&Path>) -> Option<NoteId> {
        let trimmed = target.trim();
        if !(trimmed.starts_with("../")
            || trimmed.starts_with("./")
            || trimmed.starts_with("..\\")
            || trimmed.starts_with(".\\"))
        {
            return None;
        }
        let base = from?.parent()?;
        let t: Cow<'_, str> = if trimmed.contains('\\') {
            Cow::Owned(trimmed.replace('\\', "/"))
        } else {
            Cow::Borrowed(trimmed)
        };
        let p = lexical_join(base, &t);
        if let Some(id) = self.by_path(&p) {
            return Some(id);
        }
        for ext in [".md", ".typ", ".excalidraw", ".excalidraw.md"] {
            let mut s = p.clone().into_os_string();
            s.push(ext);
            if let Some(id) = self.by_path(Path::new(&s)) {
                return Some(id);
            }
        }
        None
    }

    fn pick_best_note<'a>(
        &'a self,
        ids: &[NoteId],
        from: Option<&Path>,
        mut pred: impl FnMut(&Slot) -> bool,
    ) -> Option<NoteId> {
        if ids.len() == 1 {
            let id = ids[0];
            let slot = self.slots[id as usize].as_ref()?;
            return pred(slot).then_some(id);
        }
        let mut first: Option<(NoteId, &'a Slot)> = None;
        let mut best: Option<(TieCtx<'_>, TieKey<'a>, NoteId)> = None;
        for &id in ids {
            let Some(slot) = self.slots[id as usize].as_ref() else {
                continue;
            };
            if !pred(slot) {
                continue;
            }
            if let Some((ctx, best_key, best_id)) = &mut best {
                let key = ctx.key(&slot.meta.path, slot.meta.root, &slot.rel_lc);
                if key < *best_key {
                    *best_key = key;
                    *best_id = id;
                }
            } else if let Some((id0, slot0)) = first {
                let ctx = TieCtx::new(self, from);
                let k0 = ctx.key(&slot0.meta.path, slot0.meta.root, &slot0.rel_lc);
                let k1 = ctx.key(&slot.meta.path, slot.meta.root, &slot.rel_lc);
                best = Some(if k1 < k0 {
                    (ctx, k1, id)
                } else {
                    (ctx, k0, id0)
                });
            } else {
                first = Some((id, slot));
            }
        }
        best.map(|(_, _, id)| id)
            .or_else(|| first.map(|(id, _)| id))
    }

    fn resolve_norm(&self, mut t: &str, from: Option<&Path>) -> Option<NoteId> {
        while let Some(r) = t.strip_prefix("../") {
            t = r;
        }
        if t.is_empty() {
            return None;
        }
        let last = t.rsplit_once('/').map_or(t, |(_, r)| r);
        let (stem_key, has_ext) = strip_note_ext(last);
        let stem_key = stem_key.trim();
        let t_noext = match t.rsplit_once('/') {
            Some((dir, _)) if stem_key.len() != last.len() && !has_ext => {
                Cow::Owned(format!("{dir}/{stem_key}"))
            }
            _ => Cow::Borrowed(t),
        };
        if let Some(ids) = self.by_stem.get(stem_key) {
            if let Some(id) = self.pick_best_note(ids, from, |slot| {
                let (rel, t) = if has_ext {
                    (&*slot.rel_lc, t)
                } else {
                    (slot.rel_lc_noext.as_str(), &*t_noext)
                };
                ends_with_component(rel, t) || self.outer_rel_ends_with(slot.meta.root, rel, t)
            }) {
                return Some(id);
            }
            if has_ext && t.ends_with(".excalidraw") {
                if let Some(id) = self.pick_best_note(ids, from, |slot| {
                    slot.meta.kind == FileKind::Excalidraw
                        && ends_with_component(
                            slot.rel_lc.strip_suffix(".md").unwrap_or(&slot.rel_lc),
                            t,
                        )
                }) {
                    return Some(id);
                }
            }
            if stem_key.len() != t.len() {
                if let Some(id) = self.pick_best_note(ids, from, |_| true) {
                    return Some(id);
                }
            }
        }
        if let Some(ids) = self.by_alias.get(t) {
            return self.pick_best_note(ids, from, |_| true);
        }
        None
    }

    fn outer_rel_ends_with(&self, root: u16, rel_lc: &str, t: &str) -> bool {
        let Some(r) = self.roots.get(root as usize).filter(|_| t.contains('/')) else {
            return false;
        };
        self.roots.iter().any(|o| {
            o != r
                && r.strip_prefix(o).is_ok_and(|pre| {
                    let mut s = String::new();
                    for c in pre.components() {
                        s.push_str(&fold(&c.as_os_str().to_string_lossy()));
                        s.push('/');
                    }
                    s.push_str(rel_lc);
                    ends_with_component(&s, t)
                })
        })
    }

    pub fn resolve(&self, target: &str, from: Option<&Path>) -> Option<NoteId> {
        if let Some(id) = self.resolve_relative(target, from) {
            return Some(id);
        }
        with_norm_target(target, |t| self.resolve_norm(t, from))
    }

    fn resolve_file_norm(&self, mut t: &str, from: Option<&Path>) -> Option<PathBuf> {
        while let Some(r) = t.strip_prefix("../") {
            t = r;
        }
        if t.is_empty() {
            return None;
        }
        let last = t.rsplit_once('/').map_or(t, |(_, r)| r);
        let paths = self.by_fname.get(last)?;
        let mut first: Option<(&Path, &FileSlot)> = None;
        let mut best: Option<(TieCtx<'_>, TieKey<'_>, &Path)> = None;
        for p in paths.iter().map(|p| &**p) {
            let Some(f) = self.files.get(p) else { continue };
            if !ends_with_component(&f.rel_lc, t) && !self.outer_rel_ends_with(f.root, &f.rel_lc, t)
            {
                continue;
            }
            if let Some((ctx, best_key, best_p)) = &mut best {
                let key = ctx.key(p, f.root, &f.rel_lc);
                if key < *best_key {
                    *best_key = key;
                    *best_p = p;
                }
            } else if let Some((p0, f0)) = first {
                let ctx = TieCtx::new(self, from);
                let k0 = ctx.key(p0, f0.root, &f0.rel_lc);
                let k1 = ctx.key(p, f.root, &f.rel_lc);
                best = Some(if k1 < k0 { (ctx, k1, p) } else { (ctx, k0, p0) });
            } else {
                first = Some((p, f));
            }
        }
        best.map(|(_, _, p)| p.to_path_buf())
            .or_else(|| first.map(|(p, _)| p.to_path_buf()))
    }

    pub fn resolve_file(&self, target: &str, from: Option<&Path>) -> Option<PathBuf> {
        let trimmed = target.trim();
        if (trimmed.starts_with("../")
            || trimmed.starts_with("./")
            || trimmed.starts_with("..\\")
            || trimmed.starts_with(".\\"))
            && from.is_some()
        {
            if let Some(base) = from.and_then(|f| f.parent()) {
                let tt: Cow<'_, str> = if trimmed.contains('\\') {
                    Cow::Owned(trimmed.replace('\\', "/"))
                } else {
                    Cow::Borrowed(trimmed)
                };
                let p = lexical_join(base, &tt);
                if self.files.contains_key(p.as_path()) {
                    return Some(p);
                }
            }
        }
        if let Some(p) = with_norm_target(target, |t| self.resolve_file_norm(t, from)) {
            return Some(p);
        }
        self.resolve(target, from)
            .and_then(|id| self.get(id))
            .map(|m| m.path.clone())
    }

    pub fn name_taken(&self, path: &Path, except: &rustc_hash::FxHashSet<PathBuf>) -> bool {
        let lc =
            |o: Option<&std::ffi::OsStr>| o.map(|s| fold(&s.to_string_lossy())).unwrap_or_default();
        if FileKind::from_path(path).is_note() {
            let stem = FileKind::note_stem(path)
                .map(|s| fold(s.trim()))
                .unwrap_or_default();
            let ids = self.by_stem.get(&stem);
            ids.is_some_and(|v| {
                v.iter()
                    .filter_map(|&i| self.slots[i as usize].as_ref())
                    .any(|s| !except.contains(&s.meta.path))
            })
        } else {
            self.by_fname
                .get(&lc(path.file_name()))
                .is_some_and(|v| v.iter().any(|p| !except.contains(&**p)))
        }
    }

    pub fn wiki_target(&self, path: &Path) -> String {
        let note = FileKind::from_path(path).is_note();
        let short = if note {
            FileKind::note_stem(path).map(std::borrow::Cow::into_owned)
        } else {
            path.file_name().map(|n| n.to_string_lossy().into_owned())
        }
        .unwrap_or_default();
        let except: rustc_hash::FxHashSet<PathBuf> = std::iter::once(path.to_path_buf()).collect();
        if !self.name_taken(path, &except) {
            return short;
        }
        let indexed = self.files.get(path).map(|f| f.rel.replace('\\', "/"));
        let unindexed = || {
            let root = self.roots.iter().filter(|r| path.starts_with(r));
            let root = root.max_by_key(|r| r.components().count())?;
            let rel = path.strip_prefix(root).ok()?.to_string_lossy();
            Some(rel.replace('\\', "/"))
        };
        let Some(rel) = indexed.or_else(unindexed) else {
            return short;
        };
        if note {
            let p = Path::new(&rel);
            if FileKind::is_excalidraw_md(p) && rel.len() > 14 {
                return rel[..rel.len() - 14].replace('\\', "/");
            }
            p.with_extension("").to_string_lossy().replace('\\', "/")
        } else {
            rel
        }
    }

    fn backlink_map(&self) -> Arc<BacklinkMap> {
        let mut cache = self.backlink_cache.lock();
        if let Some((g, m)) = cache.as_ref() {
            if *g == self.link_generation {
                return m.clone();
            }
        }
        let mut map: BacklinkMap = FxHashMap::default();
        for n in self.notes() {
            for l in &n.links {
                if let Some(to) = self.resolve(&l.target, Some(&n.path)) {
                    if to != n.id {
                        map.entry(to).or_default().push(Backlink {
                            from: n.id,
                            line: l.line,
                        });
                    }
                }
            }
        }
        for v in map.values_mut() {
            v.sort_by_key(|b| (b.from, b.line));
        }
        let m = Arc::new(map);
        *cache = Some((self.link_generation, m.clone()));
        m
    }

    pub fn backlinks(&self, id: NoteId) -> Vec<Backlink> {
        self.backlink_map().get(&id).cloned().unwrap_or_default()
    }

    pub fn searchable_paths(&self) -> Arc<[PathBuf]> {
        let mut cache = self.path_cache.lock();
        if let Some((g, paths)) = cache.as_ref()
            && *g == self.generation
        {
            return paths.clone();
        }
        let paths: Arc<[PathBuf]> = self
            .notes()
            .filter(|n| n.kind != FileKind::Excalidraw || FileKind::is_excalidraw_md(&n.path))
            .map(|n| n.path.clone())
            .collect();
        *cache = Some((self.generation, paths.clone()));
        paths
    }

    pub fn all_tags(&self) -> Arc<[(String, u32)]> {
        let mut cache = self.tag_cache.lock();
        if let Some((g, tags)) = cache.as_ref()
            && *g == self.generation
        {
            return tags.clone();
        }
        let mut m: FxHashMap<&str, u32> = FxHashMap::default();
        for n in self.notes() {
            for t in &n.tags {
                *m.entry(t.as_str()).or_default() += 1;
            }
        }
        let mut v: Vec<(String, u32)> = m.into_iter().map(|(k, c)| (k.to_string(), c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let tags: Arc<[(String, u32)]> = Arc::from(v);
        *cache = Some((self.generation, tags.clone()));
        tags
    }
}

type TieKey<'a> = (bool, bool, usize, &'a str);

struct TieCtx<'a> {
    from_dir: Option<&'a Path>,
    from_root: Option<u16>,
}

impl<'a> TieCtx<'a> {
    fn new(ix: &Index, from: Option<&'a Path>) -> Self {
        TieCtx {
            from_dir: from.and_then(|f| f.parent()),
            from_root: from.and_then(|f| ix.root_of(f)),
        }
    }

    fn key<'b>(&self, path: &Path, root: u16, rel_lc: &'b str) -> TieKey<'b> {
        let same_dir = self.from_dir.is_some_and(|d| path.parent() == Some(d));
        let same_root = self.from_root == Some(root);
        (!same_dir, !same_root, rel_lc.matches('/').count(), rel_lc)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct IndexStatus {
    pub scanning: bool,
    pub files: u32,
    pub notes: u32,
    pub last_scan_ms: f32,
    pub failed: bool,
}

fn permutation(old: &[PathBuf], new: &[PathBuf]) -> Option<Vec<u16>> {
    if old.len() != new.len() {
        return None;
    }
    old.iter()
        .map(|r| new.iter().position(|n| n == r).map(|i| i as u16))
        .collect()
}

enum Cmd {
    Rescan,
    SetRoots(Vec<PathBuf>),
    Reorder(Vec<PathBuf>),
    FileChanged(PathBuf),
    UpdateText(PathBuf, Arc<str>),
}

struct Shared {
    index: Arc<RwLock<Index>>,
    status: Mutex<IndexStatus>,
    reads: AtomicUsize,
    pending: AtomicUsize,
    scans_pending: AtomicUsize,
    partial: AtomicBool,
    began: AtomicBool,
}

impl Shared {
    fn status(&self) -> IndexStatus {
        let mut s = *self.status.lock();
        s.scanning = self.scans_pending.load(Ordering::SeqCst) > 0;
        s
    }

    fn fail_start(&self) {
        {
            let mut s = self.status.lock();
            s.scanning = false;
            s.failed = true;
        }
        self.pending.fetch_sub(1, Ordering::SeqCst);
        self.scans_pending.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Clone)]
pub struct IndexHandle {
    shared: Arc<Shared>,
}

impl IndexHandle {
    pub fn index(&self) -> &Arc<RwLock<Index>> {
        &self.shared.index
    }

    pub fn status(&self) -> IndexStatus {
        self.shared.status()
    }

    pub fn partial(&self) -> bool {
        self.shared.partial.load(Ordering::SeqCst)
    }
}

pub struct Indexer {
    shared: Arc<Shared>,
    tx: Sender<Cmd>,
    start: Sender<()>,
}

impl Indexer {
    pub fn spawn(
        roots: Vec<PathBuf>,
        cache_file: Option<PathBuf>,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> Indexer {
        Self::spawn_with(roots, cache_file, notify, ExcludeSet::default())
    }

    pub fn spawn_with(
        roots: Vec<PathBuf>,
        cache_file: Option<PathBuf>,
        notify: Arc<dyn Fn() + Send + Sync>,
        excludes: ExcludeSet,
    ) -> Indexer {
        Self::spawn_after(roots, cache_file, notify, excludes, Duration::ZERO)
    }

    pub fn spawn_after(
        roots: Vec<PathBuf>,
        cache_file: Option<PathBuf>,
        notify: Arc<dyn Fn() + Send + Sync>,
        excludes: ExcludeSet,
        max_wait: Duration,
    ) -> Indexer {
        Self::spawn_inner(roots, cache_file, notify, excludes, max_wait, build_pool)
    }

    fn spawn_inner(
        mut roots: Vec<PathBuf>,
        cache_file: Option<PathBuf>,
        notify: Arc<dyn Fn() + Send + Sync>,
        excludes: ExcludeSet,
        max_wait: Duration,
        build: impl Fn() -> Option<rayon::ThreadPool> + Send + 'static,
    ) -> Indexer {
        let shared = Arc::new(Shared {
            index: Arc::new(RwLock::new(Index::new())),
            status: Mutex::new(IndexStatus {
                scanning: true,
                ..Default::default()
            }),
            reads: AtomicUsize::new(0),
            pending: AtomicUsize::new(1),
            scans_pending: AtomicUsize::new(1),
            partial: AtomicBool::new(false),
            began: AtomicBool::new(false),
        });
        let (tx, rx) = unbounded();
        let (start, start_rx) = bounded(1);
        let worker_shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-index".into())
            .spawn(move || {
                if !max_wait.is_zero()
                    && start_rx.recv_timeout(max_wait) == Err(RecvTimeoutError::Disconnected)
                {
                    return;
                }
                let mut held = Vec::new();
                let pool = loop {
                    if let Some(pool) = build() {
                        break pool;
                    }
                    worker_shared.fail_start();
                    notify();
                    loop {
                        match rx.recv() {
                            Ok(Cmd::Rescan) => break,
                            Ok(Cmd::SetRoots(r)) => {
                                roots = r;
                                break;
                            }
                            Ok(Cmd::Reorder(r)) => {
                                worker_shared.pending.fetch_sub(1, Ordering::SeqCst);
                                roots = r;
                            }
                            Ok(c @ (Cmd::UpdateText(..) | Cmd::FileChanged(_))) => {
                                worker_shared.pending.fetch_sub(1, Ordering::SeqCst);
                                held.push(c);
                            }
                            Err(_) => return,
                        }
                    }
                    worker_shared.status.lock().failed = false;
                };
                worker_shared
                    .pending
                    .fetch_add(held.len(), Ordering::SeqCst);
                let worker = Worker {
                    shared: worker_shared,
                    rx,
                    roots,
                    excludes,
                    pool: Arc::new(pool),
                    disk_cache: None,
                    cache_file,
                    overrides: FxHashSet::default(),
                    notify,
                    last_notify: Instant::now()
                        .checked_sub(NOTIFY_INTERVAL)
                        .unwrap_or_else(Instant::now),
                    pending_notify: false,
                };
                worker.run(held);
            });
        if spawned.is_err() {
            shared.pending.store(0, Ordering::SeqCst);
            shared.scans_pending.store(0, Ordering::SeqCst);
        }
        Indexer { shared, tx, start }
    }

    pub fn start_now(&self) {
        let _ = self.start.try_send(());
    }

    fn send(&self, c: Cmd, full: bool) {
        self.shared.pending.fetch_add(1, Ordering::SeqCst);
        if full {
            self.shared.scans_pending.fetch_add(1, Ordering::SeqCst);
        }
        if self.tx.send(c).is_err() {
            self.shared.pending.fetch_sub(1, Ordering::SeqCst);
            if full {
                self.shared.scans_pending.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }

    pub fn index(&self) -> Arc<RwLock<Index>> {
        self.shared.index.clone()
    }

    pub fn handle(&self) -> IndexHandle {
        IndexHandle {
            shared: self.shared.clone(),
        }
    }

    pub fn status(&self) -> IndexStatus {
        self.shared.status()
    }

    pub fn partial(&self) -> bool {
        self.shared.partial.load(Ordering::SeqCst)
    }

    pub fn set_roots(&self, roots: Vec<PathBuf>) {
        self.send(Cmd::SetRoots(roots), true);
    }

    pub fn reorder_roots(&self, roots: Vec<PathBuf>) {
        self.send(Cmd::Reorder(roots), false);
    }

    pub fn rescan(&self) {
        self.send(Cmd::Rescan, true);
    }

    pub fn rescan_if_begun(&self) {
        if self.shared.began.load(Ordering::SeqCst) {
            self.rescan();
        }
    }

    pub fn file_changed(&self, path: PathBuf) {
        self.send(Cmd::FileChanged(path), false);
    }

    pub fn update_from_text(&self, path: &Path, text: impl Into<Arc<str>>) {
        self.send(Cmd::UpdateText(path.to_path_buf(), text.into()), false);
    }

    pub fn read_count(&self) -> usize {
        self.shared.reads.load(Ordering::Relaxed)
    }

    pub fn idle(&self) -> bool {
        self.shared.pending.load(Ordering::SeqCst) == 0
    }

    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            if self.idle() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }
}

fn build_pool() -> Option<rayon::ThreadPool> {
    let n = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .saturating_sub(2)
        .max(2);
    let build = |n| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .thread_name(|i| format!("iron-sheets-index-{i}"))
            .build()
            .ok()
    };
    build(n).or_else(|| build(2)).or_else(|| build(1))
}

const CACHE_MAGIC: &[u8; 8] = b"MDXIDX\0\x01";
const CACHE_VERSION: u32 = 5;
pub const MAX_NOTE_BYTES: u64 = 16 * 1024 * 1024;
const NOTIFY_INTERVAL: Duration = Duration::from_millis(50);
const SECTION: usize = 1024;
const FIRST_SECTION: usize = 256;

#[derive(Serialize, Deserialize)]
struct DiskNote {
    mtime_ms: u64,
    size: u64,
    scan: NoteScan,
}

#[derive(Serialize, Deserialize)]
struct DiskItem {
    root: u16,
    rel: String,
    note: Option<DiskNote>,
}

#[derive(Serialize)]
struct ScanRef<'a> {
    title: &'a Option<String>,
    headings: &'a [Heading],
    links: &'a [OutLink],
    tags: &'a [String],
    aliases: &'a [String],
    file_args: &'a [crate::typst_paths::FileArg],
}

#[derive(Serialize)]
struct NoteRef<'a> {
    mtime_ms: u64,
    size: u64,
    scan: ScanRef<'a>,
}

#[derive(Serialize)]
struct ItemRef<'a> {
    root: u16,
    rel: &'a str,
    note: Option<NoteRef<'a>>,
}

struct RawCache {
    bytes: Vec<u8>,
    roots: Vec<String>,
    chunks: Vec<std::ops::Range<usize>>,
    items: usize,
}

fn read_u32(b: &[u8], pos: &mut usize) -> Option<usize> {
    let v = u32::from_le_bytes(b.get(*pos..pos.checked_add(4)?)?.try_into().ok()?);
    *pos += 4;
    Some(v as usize)
}

fn load_raw_cache(file: &Path) -> Option<RawCache> {
    let bytes = std::fs::read(file).ok()?;
    bytes.strip_prefix(CACHE_MAGIC.as_slice())?;
    let mut pos = CACHE_MAGIC.len();
    if read_u32(&bytes, &mut pos)? != CACHE_VERSION as usize {
        return None;
    }
    let n = read_u32(&bytes, &mut pos)?;
    let items = read_u32(&bytes, &mut pos)?;
    if items > bytes.len() {
        return None;
    }
    let roots_len = read_u32(&bytes, &mut pos)?;
    let roots: Vec<String> =
        postcard::from_bytes(bytes.get(pos..pos.checked_add(roots_len)?)?).ok()?;
    pos += roots_len;
    let mut chunks = Vec::with_capacity(n.min(1 << 16));
    for _ in 0..n {
        let len = read_u32(&bytes, &mut pos)?;
        let end = pos.checked_add(len)?;
        if end > bytes.len() {
            return None;
        }
        chunks.push(pos..end);
        pos = end;
    }
    Some(RawCache {
        bytes,
        roots,
        chunks,
        items,
    })
}

fn growing_ranges(n: usize) -> Vec<std::ops::Range<usize>> {
    let (mut out, mut start, mut size) = (Vec::new(), 0, FIRST_SECTION);
    while start < n {
        let end = (start + size).min(n);
        out.push(start..end);
        start = end;
        size = (size * 2).min(SECTION);
    }
    out
}

fn split_growing<T>(items: Vec<T>) -> Vec<Vec<T>> {
    let mut it = items.into_iter();
    growing_ranges(it.len())
        .into_iter()
        .map(|r| it.by_ref().take(r.len()).collect())
        .collect()
}

fn persist_disk_cache(
    pool: &rayon::ThreadPool,
    file: &Path,
    index: &RwLock<Index>,
) -> std::io::Result<()> {
    let ix = index.read();
    let mut items: Vec<ItemRef<'_>> = Vec::with_capacity(ix.files.len());
    for n in ix.notes() {
        let scan = ScanRef {
            title: &n.title,
            headings: &n.headings,
            links: &n.links,
            tags: &n.tags,
            aliases: &n.aliases,
            file_args: &n.file_args,
        };
        items.push(ItemRef {
            root: n.root,
            rel: &n.rel,
            note: Some(NoteRef {
                mtime_ms: n.mtime_ms,
                size: n.size,
                scan,
            }),
        });
    }
    for f in ix.files.values() {
        if !FileKind::from_path(Path::new(&*f.rel)).is_note() {
            items.push(ItemRef {
                root: f.root,
                rel: &f.rel,
                note: None,
            });
        }
    }
    let n_items = items.len();
    let chunks = pool
        .install(|| {
            growing_ranges(items.len())
                .into_par_iter()
                .map(|r| postcard::to_stdvec(&items[r]))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(std::io::Error::other)?;
    let roots: Vec<String> = ix
        .roots()
        .iter()
        .map(|r| r.to_string_lossy().into_owned())
        .collect();
    drop(items);
    drop(ix);
    let roots = postcard::to_stdvec(&roots).map_err(std::io::Error::other)?;
    let mut bytes =
        Vec::with_capacity(chunks.iter().map(|c| c.len() + 4).sum::<usize>() + roots.len() + 20);
    bytes.extend_from_slice(CACHE_MAGIC);
    bytes.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&(n_items as u32).to_le_bytes());
    bytes.extend_from_slice(&(roots.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&roots);
    for c in &chunks {
        bytes.extend_from_slice(&(c.len() as u32).to_le_bytes());
        bytes.extend_from_slice(c);
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::textio::atomic_write(file, &bytes)
}

#[cfg(test)]
fn load_disk_cache(file: &Path) -> Option<FxHashMap<PathBuf, DiskItem>> {
    let raw = load_raw_cache(file)?;
    let mut out = FxHashMap::default();
    for r in &raw.chunks {
        let items: Vec<DiskItem> = postcard::from_bytes(&raw.bytes[r.clone()]).ok()?;
        for it in items.into_iter().filter(|i| i.note.is_some()) {
            out.insert(
                join_rel(Path::new(raw.roots.get(it.root as usize)?), &it.rel),
                it,
            );
        }
    }
    Some(out)
}

fn join_rel(root: &Path, rel: &str) -> PathBuf {
    use std::ffi::OsString;
    let mut s = OsString::with_capacity(root.as_os_str().len() + rel.len() + 1);
    s.push(root);
    for c in rel.split('/') {
        let ends_with_sep = s
            .as_encoded_bytes()
            .last()
            .is_some_and(|&b| b == b'/' || (cfg!(windows) && b == b'\\'));
        if !ends_with_sep {
            s.push(std::path::MAIN_SEPARATOR_STR);
        }
        s.push(c);
    }
    PathBuf::from(s)
}

fn plausible_rel(rel: &str) -> bool {
    let bad_char = |c: &str| cfg!(windows) && (c.contains('\\') || c.contains(':'));
    !rel.is_empty()
        && !Path::new(rel).has_root()
        && rel
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != ".." && !bad_char(c))
}

fn pipeline<I: Send, T: Send>(
    pool: &rayon::ThreadPool,
    inputs: Vec<I>,
    prep: impl Fn(I) -> T + Sync + Send,
    mut sink: impl FnMut(T, bool),
) {
    let n = inputs.len();
    let (tx, rx) = unbounded::<(usize, T)>();
    pool.in_place_scope(|s| {
        s.spawn(move |_| {
            inputs
                .into_par_iter()
                .enumerate()
                .for_each_with(tx, |tx, (i, x)| {
                    let _ = tx.send((i, prep(x)));
                });
        });
        let (mut next, mut ready) = (0, std::collections::BTreeMap::new());
        while next < n {
            let Ok((i, v)) = rx.recv() else { break };
            ready.insert(i, v);
            while let Some(v) = ready.remove(&next) {
                next += 1;
                sink(v, ready.contains_key(&next));
            }
        }
    });
}

struct Item {
    path: PathBuf,
    root: u16,
    rel: String,
    kind: FileKind,
    listed: Option<(u64, u64, bool)>,
}

struct Entry {
    item: Item,
    note: Option<NoteData>,
}

pub fn mtime_ms_of(md: &std::fs::Metadata) -> u64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

struct Progress<'a> {
    shared: &'a Shared,
    notify: &'a (dyn Fn() + Send + Sync),
    start: Instant,
    files_seen: AtomicUsize,
    floor: AtomicUsize,
    next_notify_ms: AtomicU64,
}

impl<'a> Progress<'a> {
    #[cfg(test)]
    fn new(shared: &'a Shared, notify: &'a (dyn Fn() + Send + Sync), start: Instant) -> Self {
        Self::with_floor(shared, notify, start, 0)
    }

    fn with_floor(
        shared: &'a Shared,
        notify: &'a (dyn Fn() + Send + Sync),
        start: Instant,
        floor: usize,
    ) -> Self {
        Self {
            shared,
            notify,
            start,
            files_seen: AtomicUsize::new(0),
            floor: AtomicUsize::new(floor),
            next_notify_ms: AtomicU64::new(NOTIFY_INTERVAL.as_millis() as u64),
        }
    }

    fn set_floor(&self, n: usize) {
        self.floor.store(n, Ordering::Relaxed);
    }

    fn add_files(&self, n: usize) {
        if n > 0 {
            self.files_seen.fetch_add(n, Ordering::Relaxed);
        }
        self.maybe_notify();
    }

    fn maybe_notify(&self) {
        let elapsed_ms = self.start.elapsed().as_millis() as u64;
        let next = self.next_notify_ms.load(Ordering::Relaxed);
        if elapsed_ms >= next
            && self
                .next_notify_ms
                .compare_exchange(
                    next,
                    elapsed_ms + NOTIFY_INTERVAL.as_millis() as u64,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                )
                .is_ok()
        {
            self.shared.status.lock().files =
                self.files_seen
                    .load(Ordering::Relaxed)
                    .max(self.floor.load(Ordering::Relaxed)) as u32;
            (self.notify)();
        }
    }
}

type DirJob = (PathBuf, u16, String);

fn walk(
    start: Vec<DirJob>,
    skip: &[PathBuf],
    excludes: &ExcludeSet,
    progress: Option<&Progress<'_>>,
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut frontier = start;
    while !frontier.is_empty() {
        let results: Vec<(Vec<Item>, Vec<DirJob>)> = frontier
            .par_iter()
            .map(|(dir, root, rel)| {
                let mut files = Vec::new();
                let mut dirs = Vec::new();
                let mut batch = 0usize;
                let Ok(rd) = std::fs::read_dir(dir) else {
                    return (files, dirs);
                };
                for e in rd.flatten() {
                    let name = e.file_name();
                    let name = name.to_string_lossy();
                    if name.starts_with('.') || crate::tree::os_hidden_entry(&e) {
                        continue;
                    }
                    let Ok(ft) = e.file_type() else { continue };
                    let path = e.path();
                    let child_rel = if rel.is_empty() {
                        name.to_string()
                    } else {
                        format!("{rel}/{name}")
                    };
                    if !excludes.is_empty() && excludes.matches(&child_rel, &name) {
                        continue;
                    }
                    if ft.is_dir() {
                        if !skip.contains(&path) {
                            dirs.push((path, *root, child_rel));
                        }
                    } else if ft.is_file()
                        || (ft.is_symlink() && std::fs::metadata(&path).is_ok_and(|m| m.is_file()))
                    {
                        let kind = FileKind::from_path(&path);
                        let listed = (cfg!(windows) && ft.is_file() && kind.is_note())
                            .then(|| e.metadata().ok())
                            .flatten()
                            .map(|m| (mtime_ms_of(&m), m.len(), crate::tree::online_only(&m)));
                        files.push(Item {
                            path,
                            root: *root,
                            rel: child_rel,
                            kind,
                            listed,
                        });
                        batch += 1;
                        if batch >= 64 {
                            if let Some(p) = progress {
                                p.add_files(batch);
                            }
                            batch = 0;
                        }
                    }
                }
                if let Some(p) = progress {
                    p.add_files(batch);
                }
                (files, dirs)
            })
            .collect();
        frontier = Vec::new();
        for (f, d) in results {
            items.extend(f);
            frontier.extend(d);
        }
    }
    items
}

#[cfg(test)]
const PANIC_MARK: &str = "%%scanner panics here%%";

fn scan_text(kind: FileKind, path: &Path, text: &str) -> NoteScan {
    std::panic::catch_unwind(|| {
        #[cfg(test)]
        assert!(!text.contains(PANIC_MARK));
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        match kind {
            FileKind::Typst => scan_typst(text),
            FileKind::Excalidraw if !FileKind::is_excalidraw_md(path) => NoteScan::default(),
            _ => scan_markdown(text),
        }
    })
    .unwrap_or_default()
}

fn data_from_meta(m: &NoteMeta) -> NoteData {
    NoteData {
        mtime_ms: m.mtime_ms,
        size: m.size,
        scan: NoteScan {
            title: m.title.clone(),
            headings: m.headings.clone(),
            links: m.links.clone(),
            tags: m.tags.clone(),
            aliases: m.aliases.clone(),
            file_args: m.file_args.clone(),
            ..Default::default()
        },
    }
}

#[allow(clippy::large_enum_variant)]
enum Op {
    Remove(Arc<Path>),
    Insert(Prepared),
    Restamp(PathBuf, u64, u64),
    MoveLines(PathBuf, NoteData),
}

enum Found {
    Dir(PathBuf),
    File(Item),
    Gone(PathBuf),
}

struct ComputeStats {
    read_any: bool,
    missed_or_new: bool,
    reused_notes: usize,
    all_notes_unchanged: bool,
}

pub(crate) fn nested_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots
        .iter()
        .filter(|a| roots.iter().any(|b| *a != b && a.starts_with(b)))
        .cloned()
        .collect()
}

struct HydrateInfo {
    raw_notes: usize,
    raw_files: usize,
    corrupt: bool,
}

struct Hydrated {
    prepared: Vec<Prepared>,
    raw_notes: usize,
    raw_files: usize,
    corrupt: bool,
}

struct ClearPartial(Arc<Shared>);

impl Drop for ClearPartial {
    fn drop(&mut self) {
        self.0.partial.store(false, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct PubState {
    last_bump: Option<Instant>,
    dirty: bool,
    sections: usize,
}

fn read_scan(
    shared: &Shared,
    kind: FileKind,
    path: &Path,
    size: u64,
    online_only: bool,
    read_any: &AtomicBool,
) -> Option<NoteScan> {
    if online_only
        || size > MAX_NOTE_BYTES
        || (kind == FileKind::Excalidraw && !FileKind::is_excalidraw_md(path))
    {
        return Some(NoteScan::default());
    }
    shared.reads.fetch_add(1, Ordering::Relaxed);
    read_any.store(true, Ordering::Relaxed);
    let bytes = std::fs::read(path).ok()?;
    Some(scan_text(kind, path, &String::from_utf8_lossy(&bytes)))
}

fn load_item(shared: &Shared, item: Item, read_any: &AtomicBool) -> Option<Prepared> {
    let note = if item.kind.is_note() {
        let md = std::fs::metadata(&item.path).ok()?;
        let size = md.len();
        let online = crate::tree::online_only(&md);
        let scan = read_scan(shared, item.kind, &item.path, size, online, read_any)?;
        Some(NoteData {
            mtime_ms: if online { 0 } else { mtime_ms_of(&md) },
            size,
            scan,
        })
    } else {
        None
    };
    Some(Prepared::new(
        item.path, item.root, item.rel, item.kind, note,
    ))
}

struct Worker {
    shared: Arc<Shared>,
    rx: Receiver<Cmd>,
    roots: Vec<PathBuf>,
    excludes: ExcludeSet,
    pool: Arc<rayon::ThreadPool>,
    disk_cache: Option<RawCache>,
    cache_file: Option<PathBuf>,
    overrides: FxHashSet<PathBuf>,
    notify: Arc<dyn Fn() + Send + Sync>,
    last_notify: Instant,
    pending_notify: bool,
}

impl Worker {
    fn run(mut self, held: Vec<Cmd>) {
        let mut cache_loaded = false;
        if let Some(f) = &self.cache_file {
            if let Some(c) = load_raw_cache(f) {
                self.disk_cache = Some(c);
                cache_loaded = true;
            }
        }
        let to_persist = self.full_scan(!cache_loaded);
        self.shared.scans_pending.fetch_sub(1, Ordering::SeqCst);
        self.fire();
        if let Some(f) = to_persist {
            let _ = persist_disk_cache(&self.pool, &f, &self.shared.index);
        }
        self.shared.pending.fetch_sub(1, Ordering::SeqCst);
        self.disk_cache = None;
        if !held.is_empty() {
            self.handle_batch(held);
        }
        loop {
            let first = if self.pending_notify {
                let wait = NOTIFY_INTERVAL.saturating_sub(self.last_notify.elapsed());
                match self.rx.recv_timeout(wait) {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Timeout) => {
                        self.fire();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match self.rx.recv() {
                    Ok(c) => c,
                    Err(_) => break,
                }
            };
            let mut batch = vec![first];
            batch.extend(self.rx.try_iter());
            self.handle_batch(batch);
        }
    }

    fn fire(&mut self) {
        self.pending_notify = false;
        self.last_notify = Instant::now();
        (self.notify)();
    }

    fn mark_changed(&mut self) {
        if self.last_notify.elapsed() >= NOTIFY_INTERVAL {
            self.fire();
        } else {
            self.pending_notify = true;
        }
    }

    fn handle_batch(&mut self, batch: Vec<Cmd>) {
        let n = batch.len();
        let last_full = batch
            .iter()
            .rposition(|c| matches!(c, Cmd::Rescan | Cmd::SetRoots(_)));
        let n_full = batch
            .iter()
            .filter(|c| matches!(c, Cmd::Rescan | Cmd::SetRoots(_)))
            .count();
        let mut changed = false;
        let mut files = Vec::new();
        let mut to_persist = None;
        for (i, c) in batch.into_iter().enumerate() {
            match c {
                Cmd::SetRoots(r) => self.roots = r,
                Cmd::Reorder(r) => {
                    if permutation(&self.roots, &r).is_some() {
                        self.shared.index.write().reorder_roots(&r);
                        self.roots = r;
                        changed = true;
                    } else {
                        self.roots = r;
                        to_persist = self.full_scan(false);
                        self.fire();
                    }
                }
                Cmd::Rescan => {}
                Cmd::FileChanged(p) => {
                    if last_full.is_none_or(|l| i > l) {
                        files.push(p);
                    } else {
                        self.overrides.remove(&p);
                    }
                }
                Cmd::UpdateText(p, t) => {
                    changed |= self.files_changed(std::mem::take(&mut files));
                    changed |= self.update_text(&p, &t);
                }
            }
            if last_full == Some(i) {
                to_persist = self.full_scan(false);
                changed = false;
            }
        }
        changed |= self.files_changed(files);
        if changed {
            self.update_counts(None);
        }
        if n_full > 0 {
            self.shared
                .scans_pending
                .fetch_sub(n_full, Ordering::SeqCst);
        }
        if last_full.is_some() {
            self.fire();
        } else if changed {
            self.mark_changed();
        }
        if let Some(f) = to_persist {
            let _ = persist_disk_cache(&self.pool, &f, &self.shared.index);
        }
        self.shared.pending.fetch_sub(n, Ordering::SeqCst);
    }

    fn update_counts(&self, scan_ms: Option<f32>) {
        let (files, notes) = {
            let ix = self.shared.index.read();
            (ix.file_count() as u32, ix.len() as u32)
        };
        let mut s = self.shared.status.lock();
        s.files = files;
        s.notes = notes;
        if let Some(ms) = scan_ms {
            s.last_scan_ms = ms;
        }
    }

    fn hydrate_from_disk_cache(&mut self, progress: &Progress<'_>) -> Option<HydrateInfo> {
        let raw = self.disk_cache.take()?;
        let _partial = ClearPartial(self.shared.clone());
        let root_map: Vec<Option<u16>> = raw
            .roots
            .iter()
            .map(|r| {
                self.roots
                    .iter()
                    .position(|c| c.to_string_lossy() == r.as_str())
                    .map(|i| i as u16)
            })
            .collect();
        let (roots, excludes, pool) =
            (self.roots.clone(), self.excludes.clone(), self.pool.clone());
        let decode = |range: std::ops::Range<usize>| -> Hydrated {
            let mut h = Hydrated {
                prepared: Vec::new(),
                raw_notes: 0,
                raw_files: 0,
                corrupt: false,
            };
            let Ok(items) = postcard::from_bytes::<Vec<DiskItem>>(&raw.bytes[range]) else {
                h.corrupt = true;
                return h;
            };
            h.prepared.reserve(items.len());
            for it in items {
                if !plausible_rel(&it.rel) {
                    h.corrupt = true;
                    continue;
                }
                let kind = FileKind::from_path(Path::new(&it.rel));
                let note = match (kind.is_note(), it.note) {
                    (true, Some(n)) => {
                        h.raw_notes += 1;
                        Some(NoteData {
                            mtime_ms: n.mtime_ms,
                            size: n.size,
                            scan: n.scan,
                        })
                    }
                    (false, None) => {
                        h.raw_files += 1;
                        None
                    }
                    _ => {
                        h.corrupt = true;
                        continue;
                    }
                };
                let Some(Some(root)) = root_map.get(it.root as usize).copied() else {
                    continue;
                };
                if excludes.matches_within(&it.rel) {
                    continue;
                }
                h.prepared.push(Prepared::new(
                    join_rel(&roots[root as usize], &it.rel),
                    root,
                    it.rel,
                    kind,
                    note,
                ));
            }
            h
        };
        let mut info = HydrateInfo {
            raw_notes: 0,
            raw_files: 0,
            corrupt: false,
        };
        let mut st = PubState::default();
        pipeline(&pool, raw.chunks.clone(), decode, |h, backlog| {
            info.raw_notes += h.raw_notes;
            info.raw_files += h.raw_files;
            info.corrupt |= h.corrupt;
            if !h.prepared.is_empty() {
                self.publish_section(h.prepared, raw.items, backlog, &mut st, progress);
            }
        });
        self.finish_publish(&st);
        Some(info)
    }

    fn publish_section(
        &mut self,
        items: Vec<Prepared>,
        expect: usize,
        backlog: bool,
        st: &mut PubState,
        progress: &Progress<'_>,
    ) {
        self.shared.partial.store(true, Ordering::SeqCst);
        let th = Instant::now();
        let (files, notes, bumped) = {
            let mut g = self.shared.index.write();
            if st.sections == 0 {
                g.roots = self.roots.clone();
                g.reserve(expect);
            }
            for p in items {
                g.insert_prepared(p);
            }
            let bumped = st.last_bump.is_none_or(|t| t.elapsed() >= NOTIFY_INTERVAL);
            if bumped {
                g.bump();
            }
            (g.file_count() as u32, g.len() as u32, bumped)
        };
        let hold = th.elapsed();
        st.sections += 1;
        st.dirty = !bumped;
        if bumped {
            st.last_bump = Some(Instant::now());
        }
        {
            let mut s = self.shared.status.lock();
            s.scanning = true;
            s.files = files;
            s.notes = notes;
        }
        progress.set_floor(files as usize);
        if bumped {
            self.fire();
        }
        if backlog {
            std::thread::sleep(hold / 2);
        }
    }

    fn finish_publish(&mut self, st: &PubState) {
        if st.dirty {
            self.shared.index.write().bump();
            self.fire();
        }
    }

    fn scan_progressive(&mut self, items: Vec<Item>, progress: &Progress<'_>) -> ComputeStats {
        let (shared, pool) = (self.shared.clone(), self.pool.clone());
        let _partial = ClearPartial(self.shared.clone());
        let read_any = AtomicBool::new(false);
        let mut st = PubState::default();
        let mut any_note = false;
        let expect = items.len();
        pipeline(
            &pool,
            split_growing(items),
            |chunk| {
                chunk
                    .into_iter()
                    .filter_map(|item| load_item(&shared, item, &read_any))
                    .collect::<Vec<Prepared>>()
            },
            |prepared, backlog| {
                any_note |= prepared.iter().any(|p| p.note.is_some());
                if !prepared.is_empty() {
                    self.publish_section(prepared, expect, backlog, &mut st, progress);
                }
            },
        );
        if st.sections == 0 {
            let mut g = self.shared.index.write();
            g.roots = self.roots.clone();
            g.bump();
        } else {
            self.finish_publish(&st);
        }
        ComputeStats {
            read_any: read_any.load(Ordering::Relaxed),
            missed_or_new: any_note,
            reused_notes: 0,
            all_notes_unchanged: false,
        }
    }

    fn compute(
        &self,
        items: Vec<Item>,
        forced: &FxHashSet<PathBuf>,
        progress: Option<&Progress<'_>>,
        materialize_reused: bool,
    ) -> (Vec<Entry>, ComputeStats) {
        let read_any = AtomicBool::new(false);
        let missed_or_new = AtomicBool::new(false);
        let reused_notes = AtomicUsize::new(0);
        let mut entries: Vec<Entry> = {
            let guard = self.shared.index.read();
            let ix: &Index = &guard;
            let known = |p: &Path| {
                ix.by_path(p)
                    .and_then(|id| ix.get(id))
                    .map(|m| (m.mtime_ms, m.size))
            };
            self.pool.install(|| {
                items
                    .into_par_iter()
                    .filter_map(|item| {
                        if !item.kind.is_note() {
                            return Some(Entry { item, note: None });
                        }
                        let forced = forced.contains(&item.path);
                        if !forced
                            && self.overrides.contains(&item.path)
                            && known(&item.path).is_some()
                        {
                            reused_notes.fetch_add(1, Ordering::Relaxed);
                            return Some(Entry { item, note: None });
                        }
                        let old = known(&item.path);
                        let (mtime_ms, size, online) = match item.listed.filter(|_| !forced) {
                            Some((m, s, o)) if old == Some((m, s)) => (m, s, o),
                            Some((_, s, true)) if old == Some((0, s)) => (0, s, true),
                            _ => {
                                let md = std::fs::metadata(&item.path).ok()?;
                                let online = crate::tree::online_only(&md);
                                (mtime_ms_of(&md), md.len(), online)
                            }
                        };
                        let stamp = if online { 0 } else { mtime_ms };
                        if !forced && (old == Some((mtime_ms, size)) || old == Some((stamp, size)))
                        {
                            reused_notes.fetch_add(1, Ordering::Relaxed);
                            if let Some(p) = progress {
                                p.maybe_notify();
                            }
                            return Some(Entry { item, note: None });
                        }
                        missed_or_new.store(true, Ordering::Relaxed);
                        let scan = read_scan(
                            &self.shared,
                            item.kind,
                            &item.path,
                            size,
                            online,
                            &read_any,
                        )?;
                        if let Some(p) = progress {
                            p.maybe_notify();
                        }
                        Some(Entry {
                            item,
                            note: Some(NoteData {
                                mtime_ms: stamp,
                                size,
                                scan,
                            }),
                        })
                    })
                    .collect()
            })
        };

        let read_any = read_any.load(Ordering::Relaxed);
        let missed_or_new = missed_or_new.load(Ordering::Relaxed);
        let reused_notes = reused_notes.load(Ordering::Relaxed);
        let mut all_notes_unchanged = false;

        let check_skip = !materialize_reused && !read_any && !missed_or_new;
        if reused_notes > 0 || check_skip {
            let index = self.shared.index.read();
            let same_roots = index.roots() == self.roots.as_slice();
            if check_skip && reused_notes == index.len() && same_roots {
                all_notes_unchanged = true;
            } else if reused_notes > 0 && (materialize_reused || !same_roots) {
                entries.retain_mut(|e| {
                    if e.item.kind.is_note() && e.note.is_none() {
                        if let Some(m) = index.by_path(&e.item.path).and_then(|id| index.get(id)) {
                            e.note = Some(data_from_meta(m));
                            return true;
                        }
                        return false;
                    }
                    true
                });
            }
        }

        (
            entries,
            ComputeStats {
                read_any,
                missed_or_new,
                reused_notes,
                all_notes_unchanged,
            },
        )
    }

    fn sync_non_notes(&self, entries: Vec<Entry>) -> (usize, bool) {
        let (need_sync, notes_len) = {
            let ix = self.shared.index.read();
            let existing_non_notes = ix.file_count().saturating_sub(ix.len());
            let ix_ref: &Index = &ix;
            let (walked_non_notes, all_match) = self.pool.install(|| {
                entries
                    .par_iter()
                    .filter(|e| !e.item.kind.is_note())
                    .map(|e| {
                        (
                            1usize,
                            ix_ref
                                .files
                                .get(e.item.path.as_path())
                                .is_some_and(|f| f.root == e.item.root && *f.rel == *e.item.rel),
                        )
                    })
                    .reduce(|| (0, true), |a, b| (a.0 + b.0, a.1 && b.1))
            });
            (
                !(all_match && walked_non_notes == existing_non_notes),
                ix.len(),
            )
        };
        if !need_sync {
            self.pool.spawn(move || drop(entries));
            return (notes_len, false);
        }
        let mut ops = Vec::new();
        {
            let ix = self.shared.index.read();
            if ix.file_count() > ix.len() {
                let keep: FxHashSet<&Path> = entries
                    .iter()
                    .filter(|e| !e.item.kind.is_note())
                    .map(|e| e.item.path.as_path())
                    .collect();
                ops.extend(
                    ix.files
                        .iter()
                        .filter(|(p, f)| f.note.is_none() && !keep.contains(&***p))
                        .map(|(p, _)| Op::Remove(p.clone())),
                );
            }
        }
        ops.extend(
            self.changes(
                entries
                    .into_iter()
                    .filter(|e| !e.item.kind.is_note())
                    .collect(),
            ),
        );
        (notes_len, self.apply(ops))
    }

    fn changes(&self, entries: Vec<Entry>) -> Vec<Op> {
        let guard = self.shared.index.read();
        let ix: &Index = &guard;
        let change = |Entry { item, mut note }: Entry| {
            let known = ix
                .files
                .get(item.path.as_path())
                .filter(|f| f.root == item.root && *f.rel == *item.rel);
            if let Some(f) = known {
                let Some(nd) = &note else {
                    return None;
                };
                if let Some(m) = f.note.and_then(|id| ix.get(id))
                    && same_scan(m, &nd.scan)
                {
                    return ((m.mtime_ms, m.size) != (nd.mtime_ms, nd.size))
                        .then_some(Op::Restamp(item.path, nd.mtime_ms, nd.size));
                }
                if let Some(m) = f.note.and_then(|id| ix.get(id))
                    && let Some(nd) = note.take_if(|nd| same_but_lines(m, &nd.scan))
                {
                    return Some(Op::MoveLines(item.path, nd));
                }
            }
            Some(Op::Insert(Prepared::new(
                item.path, item.root, item.rel, item.kind, note,
            )))
        };
        self.pool
            .install(|| entries.into_par_iter().filter_map(change).collect())
    }

    fn apply(&self, ops: Vec<Op>) -> bool {
        let mut changed = false;
        let mut ops = ops.into_iter();
        while ops.len() > 0 {
            let th = Instant::now();
            let mut section_changed = false;
            let mut g = self.shared.index.write();
            for op in ops.by_ref().take(SECTION) {
                section_changed |= match op {
                    Op::Remove(p) => g.remove(&p),
                    Op::Insert(p) => {
                        g.insert_prepared(p);
                        true
                    }
                    Op::Restamp(p, mtime_ms, size) => {
                        g.restamp(&p, mtime_ms, size);
                        false
                    }
                    Op::MoveLines(p, nd) => {
                        g.move_lines(&p, nd.scan, nd.mtime_ms, nd.size);
                        changed = true;
                        false
                    }
                };
            }
            if section_changed {
                g.bump();
            }
            drop(g);
            changed |= section_changed;
            if ops.len() > 0 {
                std::thread::sleep(th.elapsed() / 2);
            }
        }
        changed
    }

    fn full_scan(&mut self, force_persist: bool) -> Option<PathBuf> {
        self.shared.began.store(true, Ordering::SeqCst);
        let t0 = Instant::now();
        let (pool, shared, notify, excludes) = (
            self.pool.clone(),
            self.shared.clone(),
            self.notify.clone(),
            self.excludes.clone(),
        );
        let start: Vec<DirJob> = self
            .roots
            .iter()
            .enumerate()
            .map(|(i, r)| (r.clone(), i as u16, String::new()))
            .collect();
        let files_before = shared.index.read().file_count();
        {
            let mut s = shared.status.lock();
            s.scanning = true;
            s.files = if files_before == 0 {
                0
            } else {
                s.files.max(files_before as u32)
            };
        }
        let progress = Progress::with_floor(&shared, &*notify, t0, files_before);
        let skip = nested_roots(&self.roots);
        let (info, items) = std::thread::scope(|sc| {
            let walk_all =
                || pool.install(|| walk(start.clone(), &skip, &excludes, Some(&progress)));
            let walker = std::thread::Builder::new()
                .name("iron-sheets-walk".into())
                .spawn_scoped(sc, walk_all);
            let info = self.hydrate_from_disk_cache(&progress);
            let items = match walker {
                Ok(h) => h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
                Err(_) => walk_all(),
            };
            (info, items)
        });

        let progressive = self.overrides.is_empty() && self.shared.index.read().file_count() == 0;
        let mut files_changed = false;
        let (stats, notes_changed, final_notes_len) = if progressive {
            let stats = self.scan_progressive(items, &progress);
            let n = self.shared.index.read().len();
            (stats, true, n)
        } else {
            let (entries, stats) =
                self.compute(items, &FxHashSet::default(), Some(&progress), false);
            if stats.all_notes_unchanged {
                let (len, changed) = self.sync_non_notes(entries);
                files_changed = changed;
                (stats, false, len)
            } else if self.shared.index.read().roots() == self.roots.as_slice() {
                let changed = stats.read_any || stats.missed_or_new;
                let mut ops: Vec<Op> = {
                    let keep: FxHashSet<&Path> =
                        entries.iter().map(|e| e.item.path.as_path()).collect();
                    let ix = self.shared.index.read();
                    ix.files
                        .keys()
                        .filter(|p| !keep.contains(&***p))
                        .map(|p| Op::Remove(p.clone()))
                        .collect()
                };
                ops.extend(self.changes(entries));
                files_changed = self.apply(ops);
                if stats.read_any && !files_changed {
                    self.shared.index.write().bump();
                }
                let ix = self.shared.index.read();
                self.overrides
                    .retain(|p| ix.files.contains_key(p.as_path()));
                (stats, changed, ix.len())
            } else {
                let mut fresh = Index::with_capacity(self.roots.clone(), entries.len());
                pipeline(
                    &pool,
                    split_growing(entries),
                    |chunk| {
                        chunk
                            .into_iter()
                            .map(|e| {
                                Prepared::new(
                                    e.item.path,
                                    e.item.root,
                                    e.item.rel,
                                    e.item.kind,
                                    e.note,
                                )
                            })
                            .collect::<Vec<_>>()
                    },
                    |prepared, _| {
                        for p in prepared {
                            fresh.insert_prepared(p);
                        }
                    },
                );
                if !self.overrides.is_empty() {
                    self.overrides
                        .retain(|p| fresh.files.contains_key(p.as_path()));
                }
                let fresh_len = fresh.len();
                let (notes_changed, old) = {
                    let mut guard = self.shared.index.write();
                    let notes_changed = stats.read_any
                        || stats.missed_or_new
                        || guard.len() != fresh.len()
                        || guard.roots() != fresh.roots();
                    fresh.generation = guard.generation + 1;
                    fresh.link_generation = guard.link_generation + 1;
                    fresh.name_generation = guard.name_generation + 1;
                    fresh.changes = guard.changes + 1;
                    (notes_changed, std::mem::replace(&mut *guard, fresh))
                };
                self.pool.spawn(move || drop(old));
                (stats, notes_changed, fresh_len)
            }
        };

        self.update_counts(Some(t0.elapsed().as_secs_f32() * 1000.0));
        self.shared.status.lock().scanning = false;
        let final_files = self.shared.index.read().file_count();
        self.cache_file.clone().filter(|_| match &info {
            Some(d) => {
                force_persist
                    || d.corrupt
                    || stats.read_any
                    || stats.missed_or_new
                    || stats.reused_notes != d.raw_notes
                    || final_notes_len != d.raw_notes
                    || files_changed
                    || final_files != d.raw_notes + d.raw_files
            }
            None => force_persist || notes_changed || files_changed || final_files != files_before,
        })
    }

    fn locate(&self, path: &Path) -> Option<(u16, String)> {
        let (i, root) = if self.roots.len() == 1 {
            let r = &self.roots[0];
            if !path.starts_with(r) {
                return None;
            }
            (0, r)
        } else {
            self.roots
                .iter()
                .enumerate()
                .filter(|(_, r)| path.starts_with(r))
                .max_by_key(|(_, r)| r.components().count())?
        };
        let rel = path.strip_prefix(root).ok()?;
        let mut s = String::with_capacity(rel.as_os_str().len());
        for c in rel.components() {
            let Component::Normal(n) = c else { return None };
            let n = n.to_string_lossy();
            if n.starts_with('.') {
                return None;
            }
            if !s.is_empty() {
                s.push('/');
            }
            s.push_str(&n);
            if !self.excludes.is_empty() && self.excludes.matches(&s, &n) {
                return None;
            }
        }
        if s.is_empty() {
            return None;
        }
        Some((i as u16, s))
    }

    fn find(&self, path: PathBuf) -> Option<Found> {
        let is_root = self.roots.contains(&path);
        let located = self.locate(&path);
        if !is_root && located.is_none() {
            return None;
        }
        let md = std::fs::symlink_metadata(&path);
        let hidden = !is_root && md.as_ref().is_ok_and(crate::tree::os_hidden);
        if !hidden && md.as_ref().is_ok_and(std::fs::Metadata::is_dir) {
            return Some(Found::Dir(path));
        }
        let is_file = !hidden
            && md.is_ok_and(|m| {
                m.is_file()
                    || m.file_type().is_symlink()
                        && std::fs::metadata(&path).is_ok_and(|m| m.is_file())
            });
        if !is_file {
            return Some(Found::Gone(path));
        }
        let (root, rel) = located.filter(|_| !is_root)?;
        Some(Found::File(Item {
            kind: FileKind::from_path(&path),
            path,
            root,
            rel,
            listed: None,
        }))
    }

    fn files_changed(&mut self, mut paths: Vec<PathBuf>) -> bool {
        if paths.is_empty() {
            return false;
        }
        paths.sort_unstable();
        paths.dedup();
        let forced: FxHashSet<PathBuf> = paths
            .iter()
            .filter(|p| self.overrides.remove(*p))
            .cloned()
            .collect();
        let found: Vec<Found> = self
            .pool
            .install(|| paths.into_par_iter().filter_map(|p| self.find(p)).collect());
        let (mut dirs, mut items, mut ops) = (Vec::new(), Vec::new(), Vec::new());
        {
            let ix = self.shared.index.read();
            for f in found {
                match f {
                    Found::Dir(p) => dirs.push(p),
                    Found::File(item) => items.push(item),
                    Found::Gone(p) if ix.files.contains_key(p.as_path()) => {
                        ops.push(Op::Remove(p.into()));
                    }
                    Found::Gone(p) => ops.extend(ix.paths_under(&p).into_iter().map(Op::Remove)),
                }
            }
        }
        let (entries, _) = self.compute(items, &forced, None, true);
        ops.extend(self.changes(entries));
        let mut changed = self.apply(ops);
        for d in dirs {
            changed |= self.rescan_subtree(&d);
        }
        changed
    }

    fn rescan_subtree(&mut self, dir: &Path) -> bool {
        let Some((root, rel)) = self
            .roots
            .iter()
            .position(|r| r == dir)
            .map(|i| (i as u16, String::new()))
            .or_else(|| self.locate(dir))
        else {
            return false;
        };
        let mut start = vec![(dir.to_path_buf(), root, rel)];
        start.extend(
            self.roots
                .iter()
                .enumerate()
                .filter(|(_, r)| *r != dir && r.starts_with(dir))
                .map(|(i, r)| (r.clone(), i as u16, String::new())),
        );
        let skip = nested_roots(&self.roots);
        let items = self
            .pool
            .install(|| walk(start, &skip, &self.excludes, None));
        let (entries, _) = self.compute(items, &FxHashSet::default(), None, true);
        let mut ops: Vec<Op> = {
            let keep: FxHashSet<&Path> = entries.iter().map(|e| e.item.path.as_path()).collect();
            let under = self.shared.index.read().paths_under(dir);
            under
                .into_iter()
                .filter(|p| !keep.contains(&**p))
                .map(Op::Remove)
                .collect()
        };
        ops.extend(self.changes(entries));
        self.apply(ops)
    }

    fn update_text(&mut self, path: &Path, text: &str) -> bool {
        let kind = FileKind::from_path(path);
        if !kind.is_note() {
            return false;
        }
        let Some((root, rel)) = self.locate(path) else {
            return false;
        };
        let scan = scan_text(kind, path, text);
        let (same, moved) = {
            let ix = self.shared.index.read();
            ix.by_path(path)
                .and_then(|id| ix.get(id))
                .map_or((false, false), |m| {
                    (same_scan(m, &scan), same_but_lines(m, &scan))
                })
        };
        if same {
            return false;
        }
        let mut ix = self.shared.index.write();
        let mtime_ms = ix
            .by_path(path)
            .and_then(|id| ix.get(id))
            .map_or(0, |m| m.mtime_ms);
        if moved {
            ix.move_lines(path, scan, mtime_ms, text.len() as u64);
            drop(ix);
            self.overrides.insert(path.to_path_buf());
            return true;
        }
        ix.insert(
            path.to_path_buf(),
            root,
            rel,
            kind,
            Some(NoteData {
                mtime_ms,
                size: text.len() as u64,
                scan,
            }),
        );
        ix.bump();
        drop(ix);
        self.overrides.insert(path.to_path_buf());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nd(scan: NoteScan) -> Option<NoteData> {
        Some(NoteData {
            mtime_ms: 1,
            size: 1,
            scan,
        })
    }

    fn add(ix: &mut Index, root: &str, rel: &str, scan: NoteScan) -> NoteId {
        let roots = ix.roots.clone();
        let ri = roots.iter().position(|r| r == Path::new(root)).unwrap() as u16;
        let path = Path::new(root).join(rel);
        ix.insert(
            path.clone(),
            ri,
            rel.to_string(),
            FileKind::from_path(&path),
            nd(scan),
        );
        ix.by_path(&path).unwrap()
    }

    fn sample() -> Index {
        let mut ix = Index::new();
        ix.set_roots(vec![PathBuf::from("/r1"), PathBuf::from("/r2")]);
        ix
    }

    fn mk() -> NoteScan {
        NoteScan::default()
    }

    #[test]
    fn a_taken_name_not_indexed_yet_is_targeted_with_its_folder() {
        let mut ix = sample();
        add(&mut ix, "/r1", "sub/Moved.md", mk());
        let new = Path::new("/r1").join("dir").join("Moved.md");
        assert_eq!(ix.wiki_target(&new), "dir/Moved");
        let free = Path::new("/r1").join("dir").join("Free.md");
        assert_eq!(ix.wiki_target(&free), "Free");
    }

    #[test]
    fn resolve_basic_and_ext() {
        let mut ix = sample();
        let a = add(&mut ix, "/r1", "dir/Alpha.md", mk());
        let t = add(&mut ix, "/r1", "dir/Alpha.typ", mk());
        let b = add(
            &mut ix,
            "/r1",
            "Beta Note.md",
            NoteScan {
                aliases: vec!["Bee".into()],
                ..mk()
            },
        );
        let v2 = add(&mut ix, "/r1", "x/Note.v2.md", mk());
        assert_eq!(ix.resolve("alpha", None), Some(a));
        assert_eq!(ix.resolve("Alpha.md", None), Some(a));
        assert_eq!(ix.resolve("Alpha.typ", None), Some(t));
        assert_eq!(ix.resolve("dir/alpha", None), Some(a));
        assert_eq!(ix.resolve("other/dir/alpha", None), Some(a));
        assert_eq!(ix.resolve("beta note", None), Some(b));
        assert_eq!(ix.resolve("BEE", None), Some(b));
        assert_eq!(ix.resolve("Note.v2", None), Some(v2));
        assert_eq!(ix.resolve("nothing", None), None);
        assert_eq!(ix.resolve("", None), None);
        assert_eq!(ix.resolve("ir/alpha", None), Some(a));
    }

    #[test]
    fn resolve_names_with_spaces_digits_and_symbols() {
        let mut ix = sample();
        let names = [
            "My Note 2.md",
            "v1.2 notes.md",
            "2024-01-01.md",
            "Q&A (1).md",
            "it's + more, ok.md",
            "100%20 done.md",
            "My Folder/Sub Note 3.md",
            "Upper.MD",
        ];
        let ids: Vec<NoteId> = names.iter().map(|n| add(&mut ix, "/r1", n, mk())).collect();
        for (n, id) in names.iter().zip(&ids) {
            let stem = strip_note_ext(n).0;
            assert_eq!(ix.resolve(stem, None), Some(*id), "{stem}");
            assert_eq!(ix.resolve(n, None), Some(*id), "{n}");
            let last = stem.rsplit('/').next().unwrap_or(stem);
            assert_eq!(ix.resolve(last, None), Some(*id), "{last}");
        }
        assert_eq!(ix.resolve("my folder/sub note 3", None), Some(ids[6]));
        assert_eq!(
            ix.resolve("../My Folder/Sub Note 3.md", Some(Path::new("/r1/x/a.md"))),
            Some(ids[6])
        );
        ix.insert(
            PathBuf::from("/r1/My Pics/img 1.png"),
            0,
            "My Pics/img 1.png".into(),
            FileKind::Image,
            None,
        );
        assert_eq!(
            ix.resolve_file("My Pics/img 1.png", None),
            Some(PathBuf::from("/r1/My Pics/img 1.png"))
        );
        assert_eq!(
            ix.resolve_file("img 1.png", None),
            Some(PathBuf::from("/r1/My Pics/img 1.png"))
        );
    }

    #[test]
    fn resolve_stems_with_outer_spaces() {
        let mut ix = sample();
        let trail = add(&mut ix, "/r1", "Trail .md", mk());
        let lead = add(&mut ix, "/r1", "d/ Lead.md", mk());
        assert_eq!(ix.resolve("Trail", None), Some(trail));
        assert_eq!(ix.resolve("Trail .md", None), Some(trail));
        assert_eq!(ix.resolve("Lead", None), Some(lead));
        assert_eq!(ix.resolve("d/Lead", None), Some(lead));
        let root_lead = add(&mut ix, "/r1", "Lead.md", mk());
        assert_eq!(ix.resolve("d/ Lead", None), Some(lead));
        assert_eq!(ix.resolve("Lead", None), Some(root_lead));
        assert!(ix.remove(Path::new("/r1/Trail .md")));
        assert_eq!(ix.resolve("Trail", None), None);
        assert!(!ix.by_stem.contains_key("trail"));
    }

    #[test]
    fn resolve_ignores_unicode_normalization_form() {
        let mut ix = sample();
        let nfd = add(&mut ix, "/r1", "U\u{308}bung/Gru\u{308}n.md", mk());
        let nfc = add(&mut ix, "/r1", "Sch\u{f6}n.md", mk());
        ix.insert(
            PathBuf::from("/r1/Ka\u{308}se.png"),
            0,
            "Ka\u{308}se.png".into(),
            FileKind::Image,
            None,
        );
        assert_eq!(ix.resolve("Gr\u{fc}n", None), Some(nfd));
        assert_eq!(ix.resolve("\u{dc}bung/Gr\u{fc}n", None), Some(nfd));
        assert_eq!(ix.resolve("Scho\u{308}n", None), Some(nfc));
        assert_eq!(
            ix.resolve_file("K\u{e4}se.png", None),
            Some(PathBuf::from("/r1/Ka\u{308}se.png"))
        );
        let none = rustc_hash::FxHashSet::default();
        assert!(ix.name_taken(Path::new("/r2/Gr\u{fc}n.md"), &none));
        assert!(ix.name_taken(Path::new("/r2/K\u{e4}se.png"), &none));
        assert!(ix.remove(Path::new("/r1/U\u{308}bung/Gru\u{308}n.md")));
        assert_eq!(ix.resolve("Gr\u{fc}n", None), None);
    }

    #[test]
    fn resolve_tie_breaks() {
        let mut ix = sample();
        let far = add(&mut ix, "/r1", "a/b/c/Note.md", mk());
        let root_note = add(&mut ix, "/r1", "Note.md", mk());
        let other_root = add(&mut ix, "/r2", "Note.md", mk());
        let sib = add(&mut ix, "/r1", "x/Note.md", mk());
        assert_eq!(ix.resolve("note", None), Some(root_note));
        assert_eq!(
            ix.resolve("note", Some(Path::new("/r1/x/other.md"))),
            Some(sib)
        );
        assert_eq!(
            ix.resolve("note", Some(Path::new("/r1/a/b/c/z.md"))),
            Some(far)
        );
        assert_eq!(
            ix.resolve("note", Some(Path::new("/r2/q/other.md"))),
            Some(other_root)
        );
        assert_eq!(
            ix.resolve("note", Some(Path::new("/r1/q/other.md"))),
            Some(root_note)
        );
        assert_eq!(ix.resolve("c/note", None), Some(far));
        assert_eq!(
            ix.resolve("../Note", Some(Path::new("/r1/x/other.md"))),
            Some(root_note)
        );
        assert_eq!(
            ix.resolve("./Note.md", Some(Path::new("/r1/x/other.md"))),
            Some(sib)
        );
    }

    #[test]
    fn resolve_file_and_remove() {
        let mut ix = sample();
        let n = add(&mut ix, "/r1", "n.md", mk());
        ix.insert(
            PathBuf::from("/r1/img/Pic.PNG"),
            0,
            "img/Pic.PNG".into(),
            FileKind::Image,
            None,
        );
        ix.insert(
            PathBuf::from("/r2/Pic.png"),
            1,
            "Pic.png".into(),
            FileKind::Image,
            None,
        );
        ix.insert(
            PathBuf::from("/r1/doc.pdf"),
            0,
            "doc.pdf".into(),
            FileKind::Other,
            None,
        );
        assert_eq!(
            ix.resolve_file("pic.png", Some(Path::new("/r1/n.md"))),
            Some(PathBuf::from("/r1/img/Pic.PNG"))
        );
        assert_eq!(
            ix.resolve_file("pic.png", Some(Path::new("/r2/n.md"))),
            Some(PathBuf::from("/r2/Pic.png"))
        );
        assert_eq!(
            ix.resolve_file("img/pic.png", None),
            Some(PathBuf::from("/r1/img/Pic.PNG"))
        );
        assert_eq!(
            ix.resolve_file("doc.pdf", None),
            Some(PathBuf::from("/r1/doc.pdf"))
        );
        assert_eq!(ix.resolve_file("n", None), Some(PathBuf::from("/r1/n.md")));
        assert_eq!(
            ix.resolve_file("../doc.pdf", Some(Path::new("/r1/sub/n.md"))),
            Some(PathBuf::from("/r1/doc.pdf"))
        );
        assert_eq!(ix.file_count(), 4);
        assert!(ix.remove(Path::new("/r1/n.md")));
        assert_eq!(ix.resolve("n", None), None);
        assert!(ix.get(n).is_none());
        assert_eq!(ix.len(), 0);
        assert!(!ix.remove(Path::new("/nope")));
    }

    #[test]
    fn backlinks_and_tags() {
        let mut ix = sample();
        let link = |t: &str, l: u32| OutLink {
            target: t.into(),
            line: l,
            embed: false,
        };
        let a = add(
            &mut ix,
            "/r1",
            "a.md",
            NoteScan {
                links: vec![link("b", 3), link("a", 4), link("zzz", 5)],
                tags: vec!["x".into(), "y".into()],
                ..mk()
            },
        );
        let b = add(
            &mut ix,
            "/r1",
            "b.md",
            NoteScan {
                links: vec![link("a.md", 1), link("b", 2)],
                tags: vec!["x".into()],
                ..mk()
            },
        );
        let c = add(
            &mut ix,
            "/r1",
            "sub/c.md",
            NoteScan {
                links: vec![link("b", 7), link("b", 9)],
                ..mk()
            },
        );
        ix.bump();
        assert_eq!(
            ix.backlinks(b),
            vec![
                Backlink { from: a, line: 3 },
                Backlink { from: c, line: 7 },
                Backlink { from: c, line: 9 }
            ]
        );
        assert_eq!(ix.backlinks(a), vec![Backlink { from: b, line: 1 }]);
        assert!(ix.backlinks(c).is_empty());
        assert_eq!(
            ix.all_tags().as_ref(),
            [("x".to_string(), 2), ("y".to_string(), 1)].as_slice()
        );
        let tags = ix.all_tags();
        assert!(
            Arc::ptr_eq(&tags, &ix.all_tags()),
            "built once per generation"
        );
        ix.remove(Path::new("/r1/sub/c.md"));
        ix.bump();
        assert_eq!(ix.backlinks(b).len(), 1);
        assert!(
            !Arc::ptr_eq(&tags, &ix.all_tags()),
            "a new generation builds them again"
        );
    }

    fn write_notes(dir: &Path, n: usize) {
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for i in 0..n {
            let d = if i % 2 == 0 {
                dir.to_path_buf()
            } else {
                dir.join("sub")
            };
            std::fs::write(
                d.join(format!("note{i}.md")),
                format!("# Note {i}\n[[note{}]] #tag{}\n", (i + 1) % n, i % 3),
            )
            .unwrap();
        }
        std::fs::write(dir.join("pic.png"), b"x").unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(dir.join(".hidden/secret.md"), "x").unwrap();
    }

    fn noop() -> Arc<dyn Fn() + Send + Sync> {
        Arc::new(|| {})
    }

    #[test]
    fn indexer_reorder_roots_remaps_without_a_rescan() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a");
        let b = t.path().join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("x.md"), "# X\n").unwrap();
        std::fs::write(b.join("y.md"), "# Y\n").unwrap();
        let ix = Indexer::spawn(vec![a.clone(), b.clone()], None, noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let g0 = ix.index().read().generation();
        std::fs::remove_file(a.join("x.md")).unwrap();
        ix.reorder_roots(vec![b.clone(), a.clone()]);
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let index = ix.index();
        let g = index.read();
        assert_eq!(g.roots(), [b.clone(), a.clone()]);
        assert!(g.generation() > g0);
        let x = g.by_path(&a.join("x.md")).expect("no rescan dropped x.md");
        assert_eq!(g.get(x).unwrap().root, 1);
        let y = g.by_path(&b.join("y.md")).unwrap();
        assert_eq!(g.get(y).unwrap().root, 0);
        assert!(
            g.files()
                .all(|f| f.path.starts_with(&g.roots()[f.root as usize]))
        );
        drop(g);
        ix.reorder_roots(vec![a.clone()]);
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(index.read().roots(), std::slice::from_ref(&a));
        assert!(
            index.read().by_path(&a.join("x.md")).is_none(),
            "not a reorder: full scan"
        );
    }

    #[test]
    fn indexer_keeps_the_generation_when_nothing_linkable_changed() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        std::fs::create_dir_all(&root).unwrap();
        let a = root.join("a.md");
        let b = root.join("b.md");
        std::fs::write(&a, "# Title\n\n[[b]] prose one\n").unwrap();
        std::fs::write(&b, "# B\n").unwrap();
        let ix = Indexer::spawn(vec![root.clone()], None, noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let index = ix.index();
        let generation = || index.read().generation();
        let stamp = |p: &Path| {
            let g = index.read();
            let m = g.get(g.by_path(p).unwrap()).unwrap();
            (m.mtime_ms, m.size)
        };
        let g0 = generation();

        ix.update_from_text(&a, "# Title\n\n[[b]] prose one and more words");
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(
            generation(),
            g0,
            "prose typing must not invalidate the index caches"
        );

        let links = || index.read().link_generation();
        let line = || {
            let g = index.read();
            let m = g.get(g.by_path(&a).unwrap()).unwrap();
            (m.headings[0].line, m.links[0].line)
        };
        let l0 = links();
        ix.update_from_text(&a, "\n\n# Title\n\n\n[[b]] prose one\n");
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(generation(), g0, "a shift of lines must not either");
        assert_eq!(line(), (2, 5));
        assert!(links() > l0, "backlinks show the new line");

        ix.update_from_text(&a, "# Title\n\n[[b]] [[c]]\n");
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert!(generation() > g0, "a new link does");
        let g1 = generation();

        std::fs::write(&a, "# Title\n\n[[b]] [[c]]\n").unwrap();
        ix.file_changed(a.clone());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(
            generation(),
            g1,
            "saving the indexed text must not invalidate the index caches"
        );
        let md = std::fs::metadata(&a).unwrap();
        assert_eq!(stamp(&a), (mtime_ms_of(&md), md.len()));
        let reads = ix.read_count();
        ix.rescan();
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.read_count(), reads, "the saved note is not read again");

        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&b, "# B\n").unwrap();
        ix.file_changed(b.clone());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(
            generation(),
            g1,
            "an identical rewrite must not invalidate the index caches"
        );

        let pic = root.join("pic.png");
        std::fs::write(&pic, b"not really a png").unwrap();
        ix.file_changed(pic.clone());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert!(generation() > g1, "a new plain file does");
        let g2 = generation();
        ix.file_changed(pic);
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(generation(), g2, "an unchanged plain file does not");

        std::fs::write(&b, "# Other\n\n[[a]]\n").unwrap();
        ix.file_changed(b.clone());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert!(generation() > g2, "a changed link does");
        {
            let g = index.read();
            let m = g.get(g.by_path(&b).unwrap()).unwrap();
            assert_eq!(m.title.as_deref(), Some("Other"));
            assert_eq!(m.links.len(), 1);
        }
    }

    #[test]
    fn a_big_subtree_is_published_in_sections_and_an_unchanged_one_not_at_all() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("vault");
        write_notes(&root, 3);
        let ix = Indexer::spawn(vec![root.clone()], None, noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let generation = || ix.index().read().generation();
        let change = |p: &Path| {
            let before = generation();
            ix.file_changed(p.to_path_buf());
            assert!(ix.wait_idle(Duration::from_secs(10)));
            generation() - before
        };
        let sub = root.join("big");
        write_notes(&sub, 2 * SECTION + 10);
        assert_eq!(change(&sub), 3, "one bump per section");
        assert_eq!(ix.index().read().len(), 2 * SECTION + 13);
        assert_eq!(change(&sub), 0, "nothing changed");
        std::fs::remove_dir_all(&sub).unwrap();
        assert_eq!(change(&sub), 3);
        assert_eq!(ix.index().read().len(), 3);
    }

    #[test]
    fn a_file_under_nested_roots_is_indexed_once_under_the_innermost_root() {
        let t = tempfile::tempdir().unwrap();
        let outer = t.path().join("outer");
        let inner = outer.join("inner");
        std::fs::create_dir_all(inner.join("sub")).unwrap();
        std::fs::write(outer.join("a.md"), "# A\n").unwrap();
        std::fs::write(inner.join("b.md"), "# B\n").unwrap();
        std::fs::write(inner.join("sub/c.md"), "# C\n").unwrap();
        let b = inner.join("b.md");
        let cache = t.path().join("cache/idx.bin");
        let roots = vec![outer.clone(), inner.clone()];
        let ix = Indexer::spawn(roots.clone(), Some(cache.clone()), noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.read_count(), 3, "every note read once");
        assert_eq!(ix.index().read().len(), 3);
        assert_eq!(ix.index().read().file_count(), 3);
        assert_eq!(ix.index().read().root_of(&b), Some(1));
        assert_eq!(ix.index().read().searchable_paths().len(), 3);
        for dir in [outer.clone(), inner.clone(), inner.join("sub")] {
            ix.file_changed(dir);
            assert!(ix.wait_idle(Duration::from_secs(10)));
            assert_eq!(ix.index().read().len(), 3);
            assert_eq!(ix.index().read().root_of(&b), Some(1));
        }
        drop(ix);

        let ix = Indexer::spawn(roots, Some(cache), noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.read_count(), 0, "warm start reads nothing");
        assert_eq!(ix.index().read().len(), 3);

        ix.set_roots(vec![outer]);
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.index().read().len(), 3);
        assert_eq!(ix.index().read().root_of(&b), Some(0));
        ix.set_roots(vec![inner]);
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.index().read().len(), 2);
        assert_eq!(ix.index().read().root_of(&b), Some(0));
    }

    #[test]
    fn a_path_link_from_the_outer_root_still_resolves_into_an_inner_root() {
        let t = tempfile::tempdir().unwrap();
        let outer = t.path().join("outer");
        let inner = outer.join("Projects");
        std::fs::create_dir_all(inner.join("img")).unwrap();
        std::fs::create_dir_all(outer.join("Other/img")).unwrap();
        std::fs::write(outer.join("Other/Tasks.md"), "# O\n").unwrap();
        std::fs::write(outer.join("Other/img/p.png"), "y").unwrap();
        std::fs::write(outer.join("a.md"), "[[Projects/Tasks]]\n").unwrap();
        std::fs::write(inner.join("Tasks.md"), "# T\n").unwrap();
        std::fs::write(inner.join("img/p.png"), "x").unwrap();
        let ix = Indexer::spawn(vec![outer.clone(), inner.clone()], None, noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let shared = ix.index();
        let g = shared.read();
        let tasks = g.by_path(&inner.join("Tasks.md"));
        assert!(tasks.is_some());
        assert_eq!(g.resolve("Projects/Tasks", None), tasks);
        assert_eq!(
            g.resolve("Other/Tasks", None),
            g.by_path(&outer.join("Other/Tasks.md"))
        );
        assert_eq!(
            g.resolve_file("Projects/img/p.png", None),
            Some(inner.join("img/p.png"))
        );
    }

    #[test]
    fn a_burst_of_mixed_file_events_is_applied_as_one_batch() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().to_path_buf();
        write_notes(&root, 6);
        std::fs::write(root.join("old.png"), b"x").unwrap();
        let ix = Indexer::spawn(vec![root.clone()], None, noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let note = |i: usize| root.join(["", "sub"][i % 2]).join(format!("note{i}.md"));
        ix.update_from_text(&note(0), "# Typed\n");
        ix.update_from_text(&note(1), "# Typed\n");
        assert!(ix.wait_idle(Duration::from_secs(10)));
        std::fs::write(note(2), "# Changed outside\n").unwrap();
        std::fs::remove_file(note(3)).unwrap();
        std::fs::remove_file(root.join("old.png")).unwrap();
        std::fs::write(root.join("new.png"), b"x").unwrap();
        std::fs::create_dir(root.join("dir")).unwrap();
        std::fs::write(root.join("dir/inner.md"), "# Inner\n").unwrap();
        let held = ix.index();
        let held = held.read();
        ix.file_changed(note(5));
        for p in [
            note(0),
            note(2),
            note(2),
            note(3),
            root.join("old.png"),
            root.join("new.png"),
            root.join("dir"),
            root.join("never.md"),
        ] {
            ix.file_changed(p);
        }
        ix.update_from_text(&note(2), "# Typed after the event\n");
        drop(held);
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let g = ix.index();
        let g = g.read();
        let title = |p: &Path| g.by_path(p).and_then(|id| g.get(id)?.title.clone());
        assert_ne!(
            title(&note(0)).as_deref(),
            Some("Typed"),
            "the file event undoes the buffer text"
        );
        assert_eq!(title(&note(1)).as_deref(), Some("Typed"), "no event for it");
        assert_eq!(title(&note(2)).as_deref(), Some("Typed after the event"));
        assert_eq!(g.by_path(&note(3)), None);
        assert_eq!(title(&root.join("dir/inner.md")).as_deref(), Some("Inner"));
        assert!(g.resolve_file("new.png", None).is_some());
        assert!(g.resolve_file("old.png", None).is_none());
        assert_eq!((g.len(), g.file_count()), (6, 8));
    }

    #[test]
    fn indexer_scan_cache_reuse_and_changes() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        write_notes(&root, 20);
        let cache = t.path().join("cache/idx.bin");
        let notified = Arc::new(AtomicUsize::new(0));
        let n2 = notified.clone();
        let ix = Indexer::spawn(
            vec![root.clone()],
            Some(cache.clone()),
            Arc::new(move || {
                n2.fetch_add(1, Ordering::Relaxed);
            }),
        );
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.read_count(), 20);
        let st = ix.status();
        assert!(!st.scanning);
        assert_eq!((st.notes, st.files), (20, 21));
        assert!(notified.load(Ordering::Relaxed) >= 1);
        {
            let idx = ix.index();
            let g = idx.read();
            assert_eq!(g.len(), 20);
            assert!(g.resolve_file("pic.png", None).is_some());
            assert!(g.resolve("secret", None).is_none());
            let id = g.resolve("note5", None).unwrap();
            assert_eq!(g.get(id).unwrap().title.as_deref(), Some("Note 5"));
            assert_eq!(g.backlinks(id).len(), 1);
            assert_eq!(g.all_tags().len(), 3);
        }
        assert!(cache.exists());

        ix.rescan();
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.read_count(), 20);

        let ix2 = Indexer::spawn(vec![root.clone()], Some(cache), noop());
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix2.read_count(), 0);
        assert_eq!(ix2.index().read().len(), 20);

        std::fs::write(root.join("note0.md"), "# Changed title\n[[note3]] extra\n").unwrap();
        ix2.rescan();
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix2.read_count(), 1);
        {
            let idx2 = ix2.index();
            let g = idx2.read();
            let id = g.by_path(&root.join("note0.md")).unwrap();
            assert_eq!(g.get(id).unwrap().title.as_deref(), Some("Changed title"));
        }

        let new = root.join("sub/fresh.md");
        std::fs::write(&new, "# Fresh\n[[note0]]\n").unwrap();
        let gen0 = ix2.index().read().generation();
        ix2.file_changed(new.clone());
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix2.index().read().len(), 21);
        assert!(ix2.index().read().generation() > gen0);
        ix2.update_from_text(&new, "# Typing\n[[note1]]\n");
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        {
            let idx2 = ix2.index();
            let g = idx2.read();
            assert_eq!(
                g.get(g.by_path(&new).unwrap()).unwrap().title.as_deref(),
                Some("Typing")
            );
        }
        ix2.rescan();
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        {
            let idx2 = ix2.index();
            let g = idx2.read();
            assert_eq!(
                g.get(g.by_path(&new).unwrap()).unwrap().title.as_deref(),
                Some("Typing")
            );
        }
        ix2.file_changed(new.clone());
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        {
            let idx2 = ix2.index();
            let g = idx2.read();
            assert_eq!(
                g.get(g.by_path(&new).unwrap()).unwrap().title.as_deref(),
                Some("Fresh")
            );
        }
        std::fs::remove_file(&new).unwrap();
        ix2.file_changed(new);
        std::fs::remove_dir_all(root.join("sub")).unwrap();
        ix2.file_changed(root.join("sub"));
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix2.index().read().len(), 10);

        let other = t.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("o.typ"), "= Typst Title\n== Sec\n").unwrap();
        ix2.set_roots(vec![other]);
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        let idx2 = ix2.index();
        let g = idx2.read();
        assert_eq!(g.len(), 1);
        assert_eq!(g.notes().next().unwrap().headings.len(), 2);
    }

    #[test]
    fn corrupt_or_stale_cache_is_ignored() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        write_notes(&root, 4);
        let cache = t.path().join("idx.bin");
        for junk in [
            b"".as_slice(),
            b"garbage",
            b"MDXIDX\0\x01\x07\0\0\0zzzz",
            b"MDXIDX\0\x01\x01\0\0\0\xff\xff\xff",
        ] {
            std::fs::write(&cache, junk).unwrap();
            let ix = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
            assert!(ix.wait_idle(Duration::from_secs(10)));
            assert_eq!(ix.read_count(), 4);
            assert!(load_disk_cache(&cache).is_some(), "cache rewritten");
        }
        let ix = Indexer::spawn(vec![t.path().join("missing")], None, noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.index().read().len(), 0);
    }

    #[test]
    fn disk_cache_skips_unchanged_rewrite_and_detects_deletions() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        std::fs::create_dir_all(&root).unwrap();
        for i in 0..5 {
            std::fs::write(root.join(format!("note{i}.md")), format!("# Note {i}\n")).unwrap();
        }
        let cache = t.path().join("cache/idx.bin");

        let ix1 = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(ix1.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix1.read_count(), 5);
        assert_eq!(ix1.index().read().len(), 5);
        assert_eq!(load_disk_cache(&cache).unwrap().len(), 5);
        drop(ix1);

        let past = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&cache)
            .unwrap()
            .set_modified(past)
            .unwrap();
        assert_eq!(std::fs::metadata(&cache).unwrap().modified().unwrap(), past);

        let ix2 = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix2.read_count(), 0);
        assert_eq!(ix2.index().read().len(), 5);
        assert_eq!(
            std::fs::metadata(&cache).unwrap().modified().unwrap(),
            past,
            "unchanged warm cache must not rewrite idx.bin"
        );
        ix2.rescan();
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(
            std::fs::metadata(&cache).unwrap().modified().unwrap(),
            past,
            "unchanged rescan must not rewrite idx.bin"
        );
        drop(ix2);

        std::fs::remove_file(root.join("note4.md")).unwrap();
        let ix3 = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(ix3.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix3.read_count(), 0);
        assert_eq!(ix3.index().read().len(), 4);
        assert_ne!(
            std::fs::metadata(&cache).unwrap().modified().unwrap(),
            past,
            "deletion must update idx.bin"
        );
        assert_eq!(load_disk_cache(&cache).unwrap().len(), 4);
        drop(ix3);

        std::fs::OpenOptions::new()
            .write(true)
            .open(&cache)
            .unwrap()
            .set_modified(past)
            .unwrap();
        let ix4 = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(ix4.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix4.read_count(), 0);
        assert_eq!(ix4.index().read().len(), 4);
        assert_eq!(std::fs::metadata(&cache).unwrap().modified().unwrap(), past);
        drop(ix4);

        std::fs::remove_file(root.join("note3.md")).unwrap();
        std::fs::write(root.join("note5.md"), "# Note 5\n").unwrap();
        let ix5 = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(ix5.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix5.read_count(), 1);
        assert_eq!(ix5.index().read().len(), 4);
        assert_ne!(std::fs::metadata(&cache).unwrap().modified().unwrap(), past);
        let cached = load_disk_cache(&cache).unwrap();
        assert_eq!(cached.len(), 4);
        assert!(cached.contains_key(&root.join("note5.md")));
        assert!(!cached.contains_key(&root.join("note3.md")));
    }

    #[test]
    fn resolve_normalization_and_edge_cases() {
        let mut ix = sample();
        let alpha = add(&mut ix, "/r1", "dir/Alpha.md", mk());
        let root_note = add(&mut ix, "/r1", "Note.md", mk());
        let sub_note = add(&mut ix, "/r1", "x/Note.md", mk());
        let v2 = add(&mut ix, "/r1", "x/Note.v2.md", mk());
        let deep_lc_rel = format!("{}/longtarget.md", "a".repeat(270));
        let deep_lc = add(&mut ix, "/r1", &deep_lc_rel, mk());
        let deep_mix_rel = format!("MixDir/{}/LongMix.md", "B".repeat(270));
        let deep_mix = add(&mut ix, "/r1", &deep_mix_rel, mk());
        let umlaut = add(&mut ix, "/r1", "café/Äpfel.md", mk());
        let turkish = add(&mut ix, "/r1", "tr/İ.md", mk());
        let cjk = add(&mut ix, "/r1", "jp/ノート.md", mk());
        ix.insert(
            PathBuf::from("/r1/img/Pic.PNG"),
            0,
            "img/Pic.PNG".into(),
            FileKind::Image,
            None,
        );
        ix.insert(
            PathBuf::from("/r1/doc.pdf"),
            0,
            "doc.pdf".into(),
            FileKind::Other,
            None,
        );
        ix.insert(
            PathBuf::from("/r1/café/Bild.PNG"),
            0,
            "café/Bild.PNG".into(),
            FileKind::Image,
            None,
        );

        assert_eq!(ix.resolve("x/Note", None), Some(sub_note));
        assert_eq!(
            ix.resolve("Note", Some(Path::new("/r1/x/other.md"))),
            Some(sub_note)
        );
        assert_eq!(ix.resolve("Note", None), Some(root_note));

        assert_eq!(ix.resolve("ALPHA", None), Some(alpha));
        assert_eq!(ix.resolve("Dir\\Alpha", None), Some(alpha));
        assert_eq!(ix.resolve("dIr\\AlPhA.MD", None), Some(alpha));
        assert_eq!(ix.resolve("\\dir\\Alpha", None), Some(alpha));
        assert_eq!(ix.resolve("Note.V2", None), Some(v2));

        let from_x = Path::new("/r1/x/other.md");
        assert_eq!(ix.resolve("..\\Note", Some(from_x)), Some(root_note));
        assert_eq!(ix.resolve(".\\Note.md", Some(from_x)), Some(sub_note));
        assert_eq!(ix.resolve("./../Note", Some(from_x)), Some(root_note));
        assert_eq!(ix.resolve(".././Note", Some(from_x)), Some(root_note));
        assert_eq!(ix.resolve("./../dir/Alpha", Some(from_x)), Some(alpha));
        assert_eq!(ix.resolve("../dir\\Alpha", None), Some(alpha));
        assert_eq!(ix.resolve("./dir/Alpha", None), Some(alpha));
        assert_eq!(
            ix.resolve_file("..\\doc.pdf", Some(from_x)),
            Some(PathBuf::from("/r1/doc.pdf"))
        );
        assert_eq!(
            ix.resolve_file(".\\Pic.PNG", Some(Path::new("/r1/img/a.md"))),
            Some(PathBuf::from("/r1/img/Pic.PNG"))
        );

        for empty in ["", "   ", "/", "\\", "./", ".\\", "../", "..\\", "/./\\"] {
            assert_eq!(ix.resolve(empty, Some(from_x)), None, "target={empty:?}");
            assert_eq!(
                ix.resolve_file(empty, Some(from_x)),
                None,
                "file target={empty:?}"
            );
        }

        let deep_lc_target = format!("{}/longtarget", "a".repeat(270));
        assert!(deep_lc_target.len() > 256);
        assert_eq!(ix.resolve(&deep_lc_target, None), Some(deep_lc));
        let deep_mix_target = format!("MixDir\\{}\\LongMix.MD", "B".repeat(270));
        assert!(deep_mix_target.len() > 256);
        assert_eq!(ix.resolve(&deep_mix_target, None), Some(deep_mix));

        assert_eq!(ix.resolve("äpfel", None), Some(umlaut));
        assert_eq!(ix.resolve("ÄPFEL", None), Some(umlaut));
        assert_eq!(ix.resolve("CAFÉ\\äpfel.md", None), Some(umlaut));
        assert_eq!(ix.resolve("İ", None), Some(turkish));
        assert_eq!(ix.resolve("tr\\İ.MD", None), Some(turkish));
        assert_eq!(ix.resolve("ノート", None), Some(cjk));
        assert_eq!(
            ix.resolve_file("CAFÉ\\bild.png", None),
            Some(PathBuf::from("/r1/café/Bild.PNG"))
        );
    }

    #[test]
    fn file_changed_ignores_excluded_and_outside_paths_and_reverts_same_len_override() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        let outside = t.path().join("outside");
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let note = root.join("note.md");
        std::fs::write(&note, "# Fresh\n[[a]]\n").unwrap();
        std::fs::write(root.join("target/junk.md"), "# Ignored\n").unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref\n").unwrap();
        std::fs::write(outside.join("ext.md"), "# Outside\n").unwrap();

        let excludes = ExcludeSet::new(&["target", "*.tmp"]);
        let ix = Indexer::spawn_with(vec![root.clone()], None, noop(), excludes);
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let gen0 = ix.index().read().generation();
        let reads0 = ix.read_count();

        ix.file_changed(root.join("target/junk.md"));
        ix.file_changed(root.join("target/deleted.tmp"));
        ix.file_changed(root.join("missing.tmp"));
        ix.file_changed(root.join(".git/HEAD"));
        ix.file_changed(outside.join("ext.md"));
        ix.file_changed(root.join("never_existed.md"));
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.index().read().generation(), gen0);
        assert_eq!(ix.read_count(), reads0);

        ix.update_from_text(&note, "# Typin\n[[b]]\n");
        assert!(ix.wait_idle(Duration::from_secs(10)));
        {
            let idx = ix.index();
            let g = idx.read();
            let id = g.by_path(&note).unwrap();
            assert_eq!(g.get(id).unwrap().title.as_deref(), Some("Typin"));
        }
        ix.file_changed(note.clone());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        {
            let idx = ix.index();
            let g = idx.read();
            let id = g.by_path(&note).unwrap();
            assert_eq!(g.get(id).unwrap().title.as_deref(), Some("Fresh"));
        }
    }

    #[test]
    fn start_waits_for_the_signal_or_the_timeout() {
        let t = tempfile::tempdir().unwrap();
        write_notes(t.path(), 2);
        let spawn = |wait| {
            Indexer::spawn_after(
                vec![t.path().to_path_buf()],
                None,
                Arc::new(|| {}),
                ExcludeSet::default(),
                wait,
            )
        };
        let gated = spawn(Duration::from_secs(60));
        assert!(!gated.wait_idle(Duration::from_millis(100)));
        assert_eq!(gated.index().read().file_count(), 0);
        gated.start_now();
        assert!(gated.wait_idle(Duration::from_secs(10)));
        assert_eq!(gated.index().read().len(), 2);

        let timed = spawn(Duration::from_millis(20));
        assert!(timed.wait_idle(Duration::from_secs(10)));
        assert_eq!(timed.index().read().len(), 2);
    }

    #[test]
    fn a_failed_pool_reports_and_a_rescan_retries() {
        let t = tempfile::tempdir().unwrap();
        write_notes(t.path(), 2);
        let tries = Arc::new(AtomicUsize::new(0));
        let tr = tries.clone();
        let ix = Indexer::spawn_inner(
            vec![t.path().to_path_buf()],
            None,
            Arc::new(|| {}),
            ExcludeSet::default(),
            Duration::ZERO,
            move || {
                (tr.fetch_add(1, Ordering::SeqCst) > 1)
                    .then(build_pool)
                    .flatten()
            },
        );
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let st = ix.status();
        assert!(st.failed && !st.scanning, "{st:?}");
        ix.file_changed(t.path().join("note0.md"));
        ix.rescan();
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert!(ix.status().failed, "second try fails too");
        ix.update_from_text(&t.path().join("note0.md"), "# Edited\n");
        ix.rescan();
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let st = ix.status();
        assert!(!st.failed && !st.scanning, "{st:?}");
        assert_eq!(
            (ix.index().read().len(), tries.load(Ordering::SeqCst)),
            (2, 3)
        );
        let index = ix.index();
        let g = index.read();
        let id = g.by_path(&t.path().join("note0.md")).unwrap();
        assert_eq!(
            g.get(id).unwrap().title.as_deref(),
            Some("Edited"),
            "held edit applied"
        );
    }

    #[test]
    fn a_held_edit_of_a_file_deleted_meanwhile_leaves_no_ghost() {
        let t = tempfile::tempdir().unwrap();
        write_notes(t.path(), 2);
        let tries = AtomicUsize::new(0);
        let ix = Indexer::spawn_inner(
            vec![t.path().to_path_buf()],
            None,
            Arc::new(|| {}),
            ExcludeSet::default(),
            Duration::ZERO,
            move || {
                (tries.fetch_add(1, Ordering::SeqCst) > 0)
                    .then(build_pool)
                    .flatten()
            },
        );
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert!(ix.status().failed);
        let p = t.path().join("note0.md");
        ix.update_from_text(&p, "# Edited\n");
        std::fs::remove_file(&p).unwrap();
        ix.file_changed(p.clone());
        ix.rescan();
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let index = ix.index();
        assert!(index.read().by_path(&p).is_none());
        assert_eq!(index.read().len(), 1);
    }

    #[test]
    fn folder_note_comes_from_the_index() {
        let r = Path::new("/r");
        let mut ix = Index::new();
        for rel in [
            "Foo/Foo.typ",
            "Foo/Foo.md",
            "Bar/Bar.typ",
            "Baz/baz.md",
            "Foo.md",
        ] {
            ix.insert(
                r.join(rel),
                0,
                rel.into(),
                FileKind::from_path(Path::new(rel)),
                Some(NoteData {
                    mtime_ms: 0,
                    size: 0,
                    scan: NoteScan::default(),
                }),
            );
        }
        assert_eq!(
            ix.folder_note(&r.join("Foo")),
            Some(r.join("Foo/Foo.md").as_path())
        );
        assert_eq!(
            ix.folder_note(&r.join("Bar")),
            Some(r.join("Bar/Bar.typ").as_path())
        );
        assert_eq!(ix.folder_note(&r.join("Baz")), None);
        assert_eq!(ix.folder_note(&r.join("Qux")), None);
    }

    #[test]
    fn progress_updates_files_and_throttles_notifications() {
        let shared = Arc::new(Shared {
            index: Arc::new(RwLock::new(Index::new())),
            status: Mutex::new(IndexStatus {
                scanning: true,
                ..Default::default()
            }),
            reads: AtomicUsize::new(0),
            pending: AtomicUsize::new(0),
            scans_pending: AtomicUsize::new(1),
            partial: AtomicBool::new(false),
            began: AtomicBool::new(false),
        });
        let hits = AtomicUsize::new(0);
        let notify = || {
            hits.fetch_add(1, Ordering::Relaxed);
        };
        let p = Progress::new(&shared, &notify, Instant::now() - Duration::from_millis(60));
        p.add_files(25);
        assert_eq!(hits.load(Ordering::Relaxed), 1);
        assert_eq!(shared.status().files, 25);

        p.add_files(10);
        assert_eq!(hits.load(Ordering::Relaxed), 1);

        let shared2 = Arc::new(Shared {
            index: Arc::new(RwLock::new(Index::new())),
            status: Mutex::new(IndexStatus {
                scanning: true,
                files: 500,
                notes: 500,
                ..Default::default()
            }),
            reads: AtomicUsize::new(0),
            pending: AtomicUsize::new(0),
            scans_pending: AtomicUsize::new(1),
            partial: AtomicBool::new(false),
            began: AtomicBool::new(false),
        });
        let p2 = Progress::with_floor(
            &shared2,
            &notify,
            Instant::now() - Duration::from_millis(60),
            500,
        );
        p2.add_files(64);
        assert_eq!(
            shared2.status().files,
            500,
            "files count must not dip below hydrated floor"
        );
        p2.next_notify_ms.store(0, Ordering::Relaxed);
        p2.add_files(500);
        assert_eq!(
            shared2.status().files,
            564,
            "files count advances once files_seen exceeds floor"
        );
    }

    #[test]
    fn handle_observes_status_without_blocking_worker_shutdown() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        write_notes(&root, 3);
        let ix = Indexer::spawn(vec![root], None, noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let handle = ix.handle();
        assert!(!handle.status().scanning);
        assert_eq!(handle.index().read().len(), 3);
        drop(ix);
        assert_eq!(handle.index().read().len(), 3);
    }

    struct Snap {
        status: IndexStatus,
        notes: usize,
        files: usize,
        generation: u64,
        paths: FxHashSet<PathBuf>,
        titles: FxHashMap<PathBuf, Option<String>>,
        resolved_note1: bool,
        backlinks_note1: usize,
    }

    fn spawn_recording(
        roots: Vec<PathBuf>,
        cache_file: Option<PathBuf>,
        excludes: ExcludeSet,
    ) -> (Indexer, Arc<std::sync::Mutex<Vec<Snap>>>) {
        let gate = Arc::new((
            std::sync::Mutex::new(None::<IndexHandle>),
            std::sync::Condvar::new(),
        ));
        let snaps = Arc::new(std::sync::Mutex::new(Vec::new()));
        let g2 = gate.clone();
        let s2 = snaps.clone();
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let handle = {
                let mut guard = g2.0.lock().unwrap();
                while guard.is_none() {
                    guard = g2.1.wait(guard).unwrap();
                }
                guard.clone().unwrap()
            };
            let status = handle.status();
            let ix = handle.index().read();
            let paths = ix.notes().map(|n| n.path.clone()).collect();
            let titles = ix
                .notes()
                .map(|n| (n.path.clone(), n.title.clone()))
                .collect();
            let resolved_note1 = ix.resolve("note1", None);
            let backlinks_note1 = resolved_note1.map_or(0, |id| ix.backlinks(id).len());
            s2.lock().unwrap().push(Snap {
                status,
                notes: ix.len(),
                files: ix.file_count(),
                generation: ix.generation(),
                paths,
                titles,
                resolved_note1: resolved_note1.is_some(),
                backlinks_note1,
            });
        });
        let ix = Indexer::spawn_with(roots, cache_file, notify, excludes);
        {
            let mut guard = gate.0.lock().unwrap();
            *guard = Some(ix.handle());
            gate.1.notify_all();
        }
        (ix, snaps)
    }

    #[test]
    fn instant_hydration_before_walk_and_no_redundant_bump_when_unchanged() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        std::fs::create_dir_all(&root).unwrap();
        for i in 0..5 {
            let body = if i == 0 {
                format!("# Note {i}\n[[note1]]\n")
            } else {
                format!("# Note {i}\n")
            };
            std::fs::write(root.join(format!("note{i}.md")), body).unwrap();
        }
        let cache = t.path().join("cache/idx.bin");

        let ix1 = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(ix1.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix1.read_count(), 5);
        drop(ix1);

        let past = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&cache)
            .unwrap()
            .set_modified(past)
            .unwrap();

        let (ix2, snaps2) = spawn_recording(
            vec![root.clone()],
            Some(cache.clone()),
            ExcludeSet::default(),
        );
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix2.read_count(), 0);
        assert_eq!(std::fs::metadata(&cache).unwrap().modified().unwrap(), past);
        {
            let s = snaps2.lock().unwrap();
            assert!(
                s.len() >= 2,
                "expected hydration notify + completion notify, got {}",
                s.len()
            );
            let first = &s[0];
            assert!(first.status.scanning);
            assert_eq!((first.status.files, first.status.notes), (5, 5));
            assert_eq!((first.notes, first.files, first.generation), (5, 5, 1));
            assert!(first.resolved_note1);
            assert_eq!(first.backlinks_note1, 1);

            let last = s.last().unwrap();
            assert!(!last.status.scanning);
            assert_eq!((last.status.files, last.status.notes), (5, 5));
            assert_eq!(
                last.generation, 1,
                "unchanged workspace must not bump generation again"
            );
        }
        drop(ix2);

        std::fs::write(root.join("pic.png"), b"png").unwrap();
        let (ix3, snaps3) = spawn_recording(
            vec![root.clone()],
            Some(cache.clone()),
            ExcludeSet::default(),
        );
        assert!(ix3.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix3.read_count(), 0);
        assert_ne!(
            std::fs::metadata(&cache).unwrap().modified().unwrap(),
            past,
            "a new non-note must update idx.bin"
        );
        {
            let s = snaps3.lock().unwrap();
            assert!(s[0].status.scanning);
            assert_eq!(s[0].notes, 5);
            let last = s.last().unwrap();
            assert!(!last.status.scanning);
            assert_eq!((last.notes, last.files), (5, 6));
            assert_eq!(last.generation, 2);
        }
        assert!(ix3.index().read().resolve_file("pic.png", None).is_some());
        drop(ix3);

        std::fs::OpenOptions::new()
            .write(true)
            .open(&cache)
            .unwrap()
            .set_modified(past)
            .unwrap();
        let (ix4, snaps4) = spawn_recording(vec![root], Some(cache.clone()), ExcludeSet::default());
        assert!(ix4.wait_idle(Duration::from_secs(10)));
        assert_eq!(std::fs::metadata(&cache).unwrap().modified().unwrap(), past);
        let s = snaps4.lock().unwrap();
        assert_eq!(
            (s[0].notes, s[0].files),
            (5, 6),
            "images are queryable right after hydration"
        );
        assert_eq!(
            s.last().unwrap().generation,
            1,
            "an unchanged tree, images included, is not touched again"
        );
    }

    #[test]
    fn hydrated_index_equals_the_scanned_one() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        write_notes(&root, 3 * SECTION + 7);
        std::fs::write(
            root.join("sub/aliased.md"),
            "---\naliases: [Other Name]\n---\n# A\n[[note3]] [[pic.png]]\n",
        )
        .unwrap();
        let cache = t.path().join("idx.bin");
        let snapshot = |ix: &Indexer| {
            let idx = ix.index();
            let g = idx.read();
            let notes: Vec<NoteMeta> = g.notes().cloned().collect();
            let mut files: Vec<(PathBuf, u16, String)> = g
                .files()
                .map(|f| (f.path.to_path_buf(), f.root, f.rel.to_string()))
                .collect();
            files.sort();
            let backlinks: Vec<Vec<Backlink>> = notes.iter().map(|n| g.backlinks(n.id)).collect();
            (
                notes,
                files,
                backlinks,
                g.all_tags(),
                g.resolve("other name", None),
                g.resolve_file("pic.png", None),
            )
        };
        let cold = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(cold.wait_idle(Duration::from_secs(30)));
        let a = snapshot(&cold);
        drop(cold);
        let warm = Indexer::spawn(vec![root], Some(cache), noop());
        assert!(warm.wait_idle(Duration::from_secs(30)));
        assert_eq!(warm.read_count(), 0);
        let b = snapshot(&warm);
        assert!(a.0.len() > 3 * SECTION && a.4.is_some() && a.5.is_some());
        assert!(
            a == b,
            "a warm start must rebuild exactly what the cold scan built"
        );
    }

    #[test]
    fn cache_of_another_version_falls_back_to_a_cold_scan() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        write_notes(&root, 6);
        let cache = t.path().join("idx.bin");
        let ix1 = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(ix1.wait_idle(Duration::from_secs(10)));
        drop(ix1);
        let mut bytes = std::fs::read(&cache).unwrap();
        bytes[CACHE_MAGIC.len()] = (CACHE_VERSION - 1) as u8;
        std::fs::write(&cache, &bytes).unwrap();
        let ix2 = Indexer::spawn(vec![root], Some(cache.clone()), noop());
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(
            ix2.read_count(),
            6,
            "an old cache is ignored, every note is read"
        );
        assert_eq!(ix2.index().read().len(), 6);
        assert!(
            load_raw_cache(&cache).is_some(),
            "rewritten in the current version"
        );
    }

    #[test]
    fn garbage_headers_and_escaping_paths_fall_back_to_a_cold_scan() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        write_notes(&root, 6);
        let cache = t.path().join("idx.bin");
        let ix1 = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(ix1.wait_idle(Duration::from_secs(10)));
        drop(ix1);
        let good = std::fs::read(&cache).unwrap();
        let mut huge = good;
        huge[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&cache, &huge).unwrap();
        let ix2 = Indexer::spawn(vec![root], Some(cache), noop());
        assert!(
            ix2.wait_idle(Duration::from_secs(10)),
            "worker must survive a garbage header"
        );
        assert_eq!(
            (ix2.read_count(), ix2.index().read().len(), ix2.partial()),
            (6, 6, false)
        );
        drop(ix2);
        assert!(
            plausible_rel("a/b.md")
                && !plausible_rel("../x.md")
                && !plausible_rel("a//b.md")
                && !plausible_rel("/etc/x.md")
                && !plausible_rel("")
        );
        assert_eq!(plausible_rel("Meeting 10:30.md"), !cfg!(windows));
    }

    #[test]
    fn pipeline_hands_results_over_in_input_order() {
        let pool = build_pool().unwrap();
        let mut out = Vec::new();
        pipeline(
            &pool,
            (0..64u64).collect(),
            |i| {
                std::thread::sleep(Duration::from_micros((64 - i) * 50));
                i
            },
            |i, _| out.push(i),
        );
        assert_eq!(out, (0..64).collect::<Vec<_>>());
    }

    #[test]
    fn cold_scan_publishes_sections_before_it_finishes() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        write_notes(&root, 3 * SECTION);
        let (ix, snaps) = spawn_recording(vec![root], None, ExcludeSet::default());
        assert!(ix.wait_idle(Duration::from_secs(30)));
        let s = snaps.lock().unwrap();
        let first = s.iter().find(|s| s.notes > 0).unwrap();
        assert!(
            first.status.scanning && first.notes < 3 * SECTION,
            "first publish with notes holds {} of {} notes",
            first.notes,
            3 * SECTION
        );
        assert_eq!(s.last().unwrap().notes, 3 * SECTION);
        assert!(!s.last().unwrap().status.scanning);
        assert!(
            s.last().unwrap().generation > first.generation,
            "the final state is announced under a newer generation"
        );
    }

    #[test]
    fn hydration_reconciles_offline_additions_modifications_and_deletions() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        std::fs::create_dir_all(&root).unwrap();
        for i in 0..4 {
            std::fs::write(root.join(format!("n{i}.md")), format!("# Note {i}\n")).unwrap();
        }
        let cache = t.path().join("cache/idx.bin");
        let ix1 = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
        assert!(ix1.wait_idle(Duration::from_secs(10)));
        drop(ix1);

        std::fs::write(root.join("n0.md"), "# Updated 0\nextra content\n").unwrap();
        std::fs::remove_file(root.join("n3.md")).unwrap();
        std::fs::write(root.join("n4.md"), "# Added 4\n").unwrap();

        let (ix2, snaps) = spawn_recording(
            vec![root.clone()],
            Some(cache.clone()),
            ExcludeSet::default(),
        );
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix2.read_count(), 2);

        {
            let s = snaps.lock().unwrap();
            let first = &s[0];
            assert!(first.status.scanning);
            assert_eq!(first.notes, 4);
            assert_eq!(first.generation, 1);
            assert_eq!(
                first
                    .titles
                    .get(&root.join("n0.md"))
                    .and_then(|t| t.as_deref()),
                Some("Note 0")
            );
            assert!(first.paths.contains(&root.join("n3.md")));

            let last = s.last().unwrap();
            assert!(!last.status.scanning);
            assert_eq!(last.notes, 4);
            assert_eq!(last.generation, 2);
            assert_eq!(
                last.titles
                    .get(&root.join("n0.md"))
                    .and_then(|t| t.as_deref()),
                Some("Updated 0")
            );
            assert!(!last.paths.contains(&root.join("n3.md")));
            assert_eq!(
                last.titles
                    .get(&root.join("n4.md"))
                    .and_then(|t| t.as_deref()),
                Some("Added 4")
            );
        }

        let cached = load_disk_cache(&cache).unwrap();
        assert_eq!(cached.len(), 4);
        assert!(!cached.contains_key(&root.join("n3.md")));
        assert!(cached.contains_key(&root.join("n4.md")));
    }

    #[test]
    fn a_note_that_breaks_the_scanner_leaves_the_others_indexed() {
        let t = tempfile::tempdir().unwrap();
        let bad = t.path().join("bad.md");
        let good = t.path().join("good.md");
        std::fs::write(&bad, format!("# Bad\n{PANIC_MARK}\n")).unwrap();
        std::fs::write(&good, "# Good\n").unwrap();
        let ix = Indexer::spawn(vec![t.path().to_path_buf()], None, noop());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        ix.update_from_text(&bad, format!("# Worse\n{PANIC_MARK}\n"));
        ix.update_from_text(&good, "# Better\n");
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let index = ix.index();
        let g = index.read();
        let title = |p: &Path| {
            g.by_path(p)
                .and_then(|id| g.get(id))
                .map(|m| m.title.clone())
        };
        assert_eq!(title(&bad), Some(None));
        assert_eq!(title(&good), Some(Some("Better".into())));
    }

    #[test]
    fn hydration_filters_changed_excludes_and_roots() {
        let t = tempfile::tempdir().unwrap();
        let r1 = t.path().join("r1");
        let r2 = t.path().join("r2");
        std::fs::create_dir_all(r1.join("drafts")).unwrap();
        std::fs::create_dir_all(&r2).unwrap();
        let keep = r1.join("keep.md");
        let draft = r1.join("drafts/wip.md");
        let bak = r1.join("temp.bak.md");
        let other = r2.join("other.md");
        std::fs::write(&keep, "# Keep\n").unwrap();
        std::fs::write(&draft, "# Draft\n").unwrap();
        std::fs::write(&bak, "# Bak\n").unwrap();
        std::fs::write(&other, "# Other\n").unwrap();

        let cache = t.path().join("cache/idx.bin");
        let ix1 = Indexer::spawn(vec![r1.clone(), r2], Some(cache.clone()), noop());
        assert!(ix1.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix1.index().read().len(), 4);
        drop(ix1);

        let excludes = ExcludeSet::new(&["drafts", "*.bak.md"]);
        let (ix2, snaps) = spawn_recording(vec![r1.clone()], Some(cache.clone()), excludes.clone());
        assert!(ix2.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix2.read_count(), 0);
        {
            let s = snaps.lock().unwrap();
            let first = &s[0];
            assert!(first.status.scanning);
            assert_eq!((first.notes, first.files, first.generation), (1, 1, 1));
            assert!(first.paths.contains(&keep));
            assert!(!first.paths.contains(&draft));
            assert!(!first.paths.contains(&bak));
            assert!(!first.paths.contains(&other));

            let last = s.last().unwrap();
            assert!(!last.status.scanning);
            assert_eq!((last.notes, last.generation), (1, 1));
        }
        assert_eq!(load_disk_cache(&cache).unwrap().len(), 1);
        drop(ix2);

        let past = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&cache)
            .unwrap()
            .set_modified(past)
            .unwrap();
        let ix3 = Indexer::spawn_with(vec![r1.clone()], Some(cache.clone()), noop(), excludes);
        assert!(ix3.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix3.read_count(), 0);
        assert_eq!(std::fs::metadata(&cache).unwrap().modified().unwrap(), past);
        drop(ix3);

        let all_excluded = ExcludeSet::new(&["*.md"]);
        let (ix4, snaps4) = spawn_recording(vec![r1], Some(cache.clone()), all_excluded);
        assert!(ix4.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix4.read_count(), 0);
        assert_eq!(ix4.index().read().len(), 0);
        {
            let s = snaps4.lock().unwrap();
            assert!(!s.last().unwrap().status.scanning);
            assert!(s.iter().all(|x| x.notes == 0));
        }
        assert!(load_disk_cache(&cache).unwrap().is_empty());
    }

    #[test]
    fn paths_under_matches_whole_components_only() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        for d in ["a/sub", "ab"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in ["a/x.md", "a/sub/y.md", "ab/z.md", "a.md"] {
            std::fs::write(root.join(f), "# t\n").unwrap();
        }
        let ix = Indexer::spawn_with(vec![root.clone()], None, noop(), ExcludeSet::default());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        let idx = ix.index();
        let g = idx.read();
        let mut got = g.paths_under(&root.join("a"));
        got.sort();
        let got: Vec<&Path> = got.iter().map(|p| &**p).collect();
        assert_eq!(got, [root.join("a/sub/y.md"), root.join("a/x.md")]);
        assert_eq!(g.paths_under(&root).len(), 4);
        assert_eq!(g.paths_under(&root.join("a/")).len(), 2);
        assert!(g.paths_under(&root.join("nope")).is_empty());
    }

    #[cfg(feature = "excalidraw")]
    #[test]
    fn excalidraw_index_resolution_and_scan_skip() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let raw_path = root.join("sub/Shape.excalidraw");
        let md_path = root.join("Diagram.excalidraw.md");
        std::fs::write(&raw_path, r##"{"type":"excalidraw","elements":[{"strokeColor":"#1e1e1e","points":[[0,0],[10,10]]}]}"##).unwrap();
        std::fs::write(&md_path, "---\nexcalidraw-plugin: parsed\n---\n# Excalidraw Data\n## Text Elements\nHello #arch [[Shape]]\n").unwrap();

        let ix = Indexer::spawn_with(vec![root.clone()], None, noop(), ExcludeSet::default());
        assert!(ix.wait_idle(Duration::from_secs(10)));
        assert_eq!(ix.read_count(), 1);

        let idx = ix.index();
        let g = idx.read();
        let raw_id = g
            .by_path(&raw_path)
            .expect("raw excalidraw indexed as note");
        let md_id = g.by_path(&md_path).expect("excalidraw.md indexed as note");
        assert_eq!(g.get(raw_id).unwrap().stem, "Shape");
        assert_eq!(g.get(md_id).unwrap().stem, "Diagram");
        assert!(g.get(raw_id).unwrap().tags.is_empty());
        assert!(g.get(raw_id).unwrap().links.is_empty());
        assert_eq!(g.get(md_id).unwrap().tags, vec!["arch"]);

        assert_eq!(g.resolve("Diagram", None), Some(md_id));
        assert_eq!(g.resolve("diagram.excalidraw", None), Some(md_id));
        assert_eq!(g.resolve("diagram.excalidraw.md", None), Some(md_id));
        assert_eq!(g.resolve("Shape", None), Some(raw_id));
        assert_eq!(g.resolve("shape.excalidraw", None), Some(raw_id));
        assert_eq!(g.resolve("./sub/Shape", Some(&md_path)), Some(raw_id));
        assert_eq!(
            g.resolve("./Diagram", Some(&root.join("note.md"))),
            Some(md_id)
        );
        assert!(g.name_taken(
            &root.join("other/Diagram.excalidraw.md"),
            &FxHashSet::default()
        ));
    }

    #[cfg(windows)]
    #[test]
    fn an_online_only_note_is_listed_but_read_only_once_it_is_local() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("ws");
        std::fs::create_dir_all(&root).unwrap();
        let (a, b) = (root.join("a.md"), root.join("b.md"));
        std::fs::write(&a, "# A\n[[b]] #far\n").unwrap();
        std::fs::write(&b, "# B\n").unwrap();
        crate::tree::set_offline(&a, true);
        let cache = t.path().join("cache.bin");
        let spawn = || {
            let ix = Indexer::spawn(vec![root.clone()], Some(cache.clone()), noop());
            assert!(ix.wait_idle(Duration::from_secs(10)));
            ix
        };
        let links = |ix: &Indexer, p: &Path| {
            let index = ix.index();
            let g = index.read();
            let id = g.by_path(p).expect("listed");
            assert_eq!(g.resolve("a", None), g.by_path(&a), "a link target by name");
            g.get(id).unwrap().links.len()
        };
        let settle = |ix: &Indexer| assert!(ix.wait_idle(Duration::from_secs(10)));

        let ix = spawn();
        assert_eq!((ix.read_count(), links(&ix, &a)), (1, 0));
        ix.rescan();
        settle(&ix);
        ix.file_changed(a.clone());
        settle(&ix);
        assert_eq!((ix.read_count(), links(&ix, &a)), (1, 0));
        drop(ix);

        let ix = spawn();
        assert_eq!((ix.read_count(), links(&ix, &a)), (0, 0), "from the cache");
        crate::tree::set_offline(&a, false);
        ix.file_changed(a.clone());
        settle(&ix);
        assert_eq!((ix.read_count(), links(&ix, &a)), (1, 1), "downloaded");

        crate::tree::set_offline(&a, true);
        ix.rescan();
        settle(&ix);
        ix.file_changed(a.clone());
        settle(&ix);
        assert_eq!((ix.read_count(), links(&ix, &a)), (1, 1), "freed up, kept");
        drop(ix);

        std::fs::remove_file(&cache).unwrap();
        let ix = spawn();
        assert_eq!(links(&ix, &a), 0);
        drop(ix);
        crate::tree::set_offline(&a, false);
        let ix = spawn();
        assert_eq!((ix.read_count(), links(&ix, &a)), (1, 1), "after a restart");
    }
}
