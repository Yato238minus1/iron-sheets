use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::SystemTime;

use ecow::eco_format;
use parking_lot::Mutex;
use rustc_hash::{FxHashMap, FxHashSet};
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, World};
use typst_ide::IdeWorld;
use typst_kit::datetime::Time;
use typst_kit::files::FsRoot;

use crate::shared::{Fonts, Shared};

pub type Stamp = (SystemTime, u64);

pub fn file_stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok().filter(|m| !m.is_dir())?;
    Some((meta.modified().ok()?, meta.len()))
}

#[derive(Default)]
pub struct DocFiles {
    slots: Mutex<FxHashMap<FileId, Slot>>,
}

struct Slot {
    epoch: u64,
    stamp: Option<Stamp>,
    data: FileResult<Bytes>,
    source: Option<Source>,
    source_fresh: bool,
    immutable: bool,
}

impl Slot {
    fn new() -> Self {
        Slot {
            epoch: 0,
            stamp: None,
            data: Err(FileError::Other(None)),
            source: None,
            source_fresh: false,
            immutable: false,
        }
    }
}

pub struct DocWorld {
    shared: Arc<Shared>,
    fonts: Arc<Fonts>,
    main: FileId,
    main_source: Source,
    overlays: Arc<FxHashMap<FileId, Source>>,
    read: Mutex<FxHashSet<FileId>>,
    root: Option<FsRoot>,
    files: Arc<DocFiles>,
    epoch: u64,
    now: Time,
    html: bool,
}

impl DocWorld {
    pub fn new(
        shared: Arc<Shared>,
        fonts: Arc<Fonts>,
        main_source: Source,
        root: Option<PathBuf>,
        files: Arc<DocFiles>,
        epoch: u64,
    ) -> Self {
        DocWorld {
            shared,
            fonts,
            main: main_source.id(),
            main_source,
            overlays: Arc::default(),
            read: Mutex::default(),
            root: root.map(FsRoot::new),
            files,
            epoch,
            now: Time::system(),
            html: false,
        }
    }

    pub fn for_html(&self, text: String) -> DocWorld {
        DocWorld {
            shared: self.shared.clone(),
            fonts: self.fonts.clone(),
            main: self.main,
            main_source: Source::new(self.main, text),
            overlays: self.overlays.clone(),
            read: Mutex::default(),
            root: self.root.clone(),
            files: self.files.clone(),
            epoch: self.epoch,
            now: Time::system(),
            html: true,
        }
    }

    pub fn main_source(&self) -> &Source {
        &self.main_source
    }

    pub fn with_overlays(mut self, overlays: FxHashMap<FileId, Source>) -> Self {
        self.overlays = Arc::new(overlays);
        self
    }

    pub fn files_read(&self) -> Vec<FileId> {
        std::iter::once(self.main)
            .chain(self.read.lock().iter().copied())
            .filter(|id| matches!(id.root(), VirtualRoot::Project))
            .collect()
    }

    pub fn stamps(&self) -> Vec<(FileId, Option<Stamp>)> {
        let slots = self.files.slots.lock();
        self.files_read()
            .into_iter()
            .filter(|id| *id != self.main && !self.overlays.contains_key(id))
            .map(|id| (id, slots.get(&id).and_then(|s| s.stamp)))
            .collect()
    }

    pub fn display_path(&self, id: FileId) -> PathBuf {
        match id.root() {
            VirtualRoot::Project => match &self.root {
                Some(root) => id
                    .vpath()
                    .realize(root.path())
                    .unwrap_or_else(|_| PathBuf::from(id.vpath().get_without_slash())),
                None => PathBuf::from(id.vpath().get_without_slash()),
            },
            VirtualRoot::Package(spec) => {
                PathBuf::from(format!("{spec}{}", id.vpath().get_with_slash()))
            }
        }
    }

    pub fn target(&self, id: FileId, offset: usize) -> crate::SourceTarget {
        use crate::SourceTarget;
        let Ok(source) = self.source(id) else {
            return SourceTarget::Nothing;
        };
        let Some((line, column)) = source.lines().byte_to_line_column(offset) else {
            return SourceTarget::Nothing;
        };
        let (line, column) = (line as u32, column as u32);
        if id == self.main {
            return SourceTarget::Main { line, column };
        }
        match (id.root(), &self.root) {
            (VirtualRoot::Project, Some(root)) => match id.vpath().realize(root.path()) {
                Ok(path) => SourceTarget::File { path, line, column },
                Err(_) => SourceTarget::Outside(self.display_path(id).display().to_string()),
            },
            _ => SourceTarget::Outside(self.display_path(id).display().to_string()),
        }
    }

    fn refresh(&self, slot: &mut Slot, id: FileId) {
        if slot.epoch == self.epoch {
            return;
        }
        slot.epoch = self.epoch;
        if slot.immutable && slot.data.is_ok() {
            return;
        }
        let (root, immutable) = match id.root() {
            VirtualRoot::Project => match &self.root {
                Some(root) => (root.clone(), false),
                None => {
                    slot.data = Err(FileError::Other(Some(eco_format!(
                        "this document has no project folder, so it cannot read other files"
                    ))));
                    return;
                }
            },
            VirtualRoot::Package(spec) => match self.shared.packages.obtain(spec) {
                Ok(root) => (root, true),
                Err(err) => {
                    slot.data = Err(FileError::Package(err));
                    slot.stamp = None;
                    return;
                }
            },
        };
        let path = match root.resolve(id.vpath()) {
            Ok(path) => path,
            Err(err) => {
                slot.data = Err(err);
                return;
            }
        };
        slot.immutable = immutable;
        let meta = match fs::metadata(&path) {
            Ok(meta) => meta,
            Err(err) => {
                slot.data = Err(FileError::from_io(err, &path));
                slot.stamp = None;
                slot.source_fresh = false;
                return;
            }
        };
        if meta.is_dir() {
            slot.data = Err(FileError::IsDirectory);
            slot.stamp = None;
            slot.source_fresh = false;
            return;
        }
        let stamp = meta.modified().ok().map(|m| (m, meta.len()));
        if slot.data.is_ok() && stamp.is_some() && slot.stamp == stamp {
            return;
        }
        slot.stamp = stamp;
        slot.source_fresh = false;
        slot.data = fs::read(&path)
            .map(Bytes::new)
            .map_err(|err| FileError::from_io(err, &path));
    }
}

impl World for DocWorld {
    fn library(&self) -> &LazyHash<Library> {
        if self.html {
            self.shared.html_library()
        } else {
            &self.shared.library
        }
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main {
            return Ok(self.main_source.clone());
        }
        self.read.lock().insert(id);
        if let Some(f) = self.overlays.get(&id) {
            return Ok(f.clone());
        }
        let mut slots = self.files.slots.lock();
        let slot = slots.entry(id).or_insert_with(Slot::new);
        self.refresh(slot, id);
        let bytes = slot.data.clone()?;
        if !slot.source_fresh {
            const BOM: &[u8] = b"\xef\xbb\xbf";
            let raw: &[u8] = bytes.as_slice();
            let text = std::str::from_utf8(raw.strip_prefix(BOM).unwrap_or(raw))
                .map_err(|_| FileError::InvalidUtf8)?;
            match &mut slot.source {
                Some(source) => {
                    source.replace(text);
                }
                None => slot.source = Some(Source::new(id, text.to_string())),
            }
            slot.source_fresh = true;
        }
        slot.source.clone().ok_or(FileError::Other(None))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.main {
            return Ok(Bytes::from_string(self.main_source.clone()));
        }
        self.read.lock().insert(id);
        if let Some(f) = self.overlays.get(&id) {
            return Ok(Bytes::from_string(f.clone()));
        }
        let mut slots = self.files.slots.lock();
        let slot = slots.entry(id).or_insert_with(Slot::new);
        self.refresh(slot, id);
        slot.data.clone()
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.store.font(index)
    }

    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        self.now.today(offset)
    }
}

const IDE_FILES_MAX: usize = 2000;

impl IdeWorld for DocWorld {
    fn upcast(&self) -> &dyn World {
        self
    }

    fn files(&self) -> Vec<FileId> {
        let Some(root) = &self.root else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let near = root.resolve(self.main.vpath()).ok();
        let near = near.as_deref().and_then(std::path::Path::parent);
        let mut dirs: VecDeque<PathBuf> = near.map(Into::into).into_iter().collect();
        let near = dirs.front().cloned();
        if near.as_deref() != Some(root.path()) {
            dirs.push_back(root.path().to_path_buf());
        }
        while let Some(dir) = dirs.pop_front() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let path = e.path();
                match e.file_type() {
                    Ok(t) if t.is_dir() => {
                        if near.as_ref() != Some(&path) {
                            dirs.push_back(path);
                        }
                    }
                    Ok(t) if t.is_file() => {
                        if let Ok(v) = VirtualPath::virtualize(root.path(), &path) {
                            out.push(FileId::new(RootedPath::new(VirtualRoot::Project, v)));
                        }
                        if out.len() >= IDE_FILES_MAX {
                            return out;
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

static MATH_ID: LazyLock<FileId> = LazyLock::new(|| {
    #[allow(clippy::expect_used)]
    let path = VirtualPath::new("math-snippet.typ").expect("constant path is valid");
    FileId::unique(RootedPath::new(VirtualRoot::Project, path))
});

pub struct MathWorld {
    shared: Arc<Shared>,
    fonts: Arc<Fonts>,
    source: Source,
}

impl MathWorld {
    pub fn new(shared: Arc<Shared>, text: String) -> Self {
        let fonts = shared.fonts();
        MathWorld {
            shared,
            fonts,
            source: Source::new(*MATH_ID, text),
        }
    }
}

impl World for MathWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.shared.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }

    fn main(&self) -> FileId {
        self.source.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.source.id() {
            Ok(self.source.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.source.id() {
            Ok(Bytes::from_string(self.source.clone()))
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.store.font(index)
    }

    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_keeps_its_reads_when_another_one_moves_the_epoch() {
        let dir = std::env::temp_dir().join(format!("is-world-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join("a.typ"), "a").expect("write");
        let id = |name: &str| {
            let path = VirtualPath::virtualize(&dir, &dir.join(name)).expect("path");
            RootedPath::new(VirtualRoot::Project, path).intern()
        };
        let shared = Arc::new(Shared::new());
        let files = Arc::new(DocFiles::default());
        let world = |epoch: u64| {
            let main = Source::new(id("main.typ"), String::new());
            let (shared, fonts) = (shared.clone(), shared.fonts());
            DocWorld::new(shared, fonts, main, Some(dir.clone()), files.clone(), epoch)
        };
        let (first, second) = (world(1), world(2));
        assert!(first.source(id("a.typ")).is_ok());
        assert!(second.source(id("a.typ")).is_ok());
        assert!(first.files_read().contains(&id("a.typ")));
        assert_eq!(
            world(2).files_read(),
            [id("main.typ")],
            "nobody else's reads"
        );
        fs::remove_dir_all(&dir).ok();
    }
}
