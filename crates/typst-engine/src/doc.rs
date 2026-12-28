use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use rustc_hash::FxHashMap;
use typst::World;
use typst::WorldExt;
use typst::diag::{Severity, SourceDiagnostic, Warned};
use typst::layout::{Frame, FrameItem, Point, Transform};
use typst::syntax::{DiagSpan, DiagSpanKind, FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst_layout::PagedDocument;

use crate::shared::Shared;
use crate::world::{DocFiles, DocWorld, Stamp, file_stamp};
use crate::{Anchor, Diagnostic};

pub struct Input {
    pub path: Option<PathBuf>,
    pub root: Option<PathBuf>,
    pub text: Option<String>,
    pub version: u64,
    pub files: Vec<(PathBuf, String)>,
}

pub type FileAnchors = FxHashMap<PathBuf, Vec<Anchor>>;
pub type Stamps = FxHashMap<PathBuf, Option<Stamp>>;

pub struct Good {
    pub version: u64,
    pub generation: u64,
    pub doc: Arc<PagedDocument>,
    pub world: Arc<DocWorld>,
    pub pages: Vec<[f32; 2]>,
}

pub type GoodParts = (Arc<PagedDocument>, Arc<DocWorld>, Vec<[f32; 2]>);

pub struct Outcome {
    pub ok: bool,
    pub diagnostics: Vec<Diagnostic>,
    pub anchors: Vec<Anchor>,
    pub files: FileAnchors,
    pub stamps: Stamps,
    pub no_main: bool,
    pub good: Option<GoodParts>,
}

const MAX_DIAGNOSTICS: usize = 200;

static UNTITLED: LazyLock<FileId> = LazyLock::new(|| {
    #[allow(clippy::expect_used)]
    let path = VirtualPath::new("untitled.typ").expect("constant path is valid");
    FileId::unique(RootedPath::new(VirtualRoot::Project, path))
});

pub(crate) fn main_id(path: &Option<PathBuf>, root: &Option<PathBuf>) -> (FileId, Option<PathBuf>) {
    let Some(path) = path else {
        return (*UNTITLED, root.clone());
    };
    let effective = root
        .clone()
        .or_else(|| path.parent().map(Path::to_path_buf));
    if let Some(root) = &effective
        && let Ok(vpath) = VirtualPath::virtualize(root, path)
    {
        return (
            RootedPath::new(VirtualRoot::Project, vpath).intern(),
            effective,
        );
    }
    let parent = path.parent().map(Path::to_path_buf);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("untitled.typ");
    match VirtualPath::new(name) {
        Ok(vpath) => (
            RootedPath::new(VirtualRoot::Project, vpath).intern(),
            parent,
        ),
        Err(_) => (*UNTITLED, parent),
    }
}

fn reuse(old: &mut FxHashMap<FileId, Source>, id: FileId, text: &str) -> Source {
    match old.remove(&id) {
        Some(mut source) => {
            source.replace(text);
            source
        }
        None => Source::new(id, text.to_string()),
    }
}

fn read_main(path: Option<&Path>) -> Result<String, String> {
    let bytes = std::fs::read(path.unwrap_or(Path::new(""))).map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    Ok(text
        .strip_prefix('\u{feff}')
        .map(str::to_string)
        .unwrap_or(text))
}

pub fn compile(
    shared: &Arc<Shared>,
    input: &Input,
    files: Arc<DocFiles>,
    sources: &mut FxHashMap<FileId, Source>,
    epoch: u64,
) -> Outcome {
    let (id, root) = main_id(&input.path, &input.root);
    let read;
    let mut main_stamp = None;
    let text = match &input.text {
        Some(text) => text,
        None => {
            main_stamp = input.path.as_deref().map(file_stamp);
            match read_main(input.path.as_deref()) {
                Ok(text) => {
                    read = text;
                    &read
                }
                Err(message) => {
                    return Outcome {
                        ok: false,
                        diagnostics: vec![Diagnostic::plain(message)],
                        anchors: Vec::new(),
                        files: FileAnchors::default(),
                        stamps: Stamps::default(),
                        no_main: true,
                        good: None,
                    };
                }
            }
        }
    };
    let source = reuse(sources, id, text);
    let overlays: FxHashMap<FileId, Source> = input
        .files
        .iter()
        .filter_map(|(path, text)| {
            let vpath = VirtualPath::virtualize(root.as_deref()?, path).ok()?;
            let id = RootedPath::new(VirtualRoot::Project, vpath).intern();
            (id != source.id()).then(|| (id, reuse(sources, id, text)))
        })
        .collect();
    *sources = overlays.clone();
    sources.insert(id, source.clone());
    let fonts = shared.fonts();
    let world = Arc::new(
        DocWorld::new(shared.clone(), fonts, source, root, files, epoch).with_overlays(overlays),
    );

    let Warned { output, warnings } = typst::compile::<PagedDocument>(&*world);
    let mut diagnostics = Vec::new();
    let ok;
    let mut good = None;
    let mut anchors = FxHashMap::default();
    match output {
        Ok(doc) => {
            ok = true;
            let pages = doc
                .pages()
                .iter()
                .map(|p| {
                    let s = p.frame.size();
                    [s.x.to_pt() as f32, s.y.to_pt() as f32]
                })
                .collect();
            anchors = build_anchors(&doc, &world);
            good = Some((Arc::new(doc), world.clone(), pages));
        }
        Err(errors) => {
            ok = false;
            for d in errors.iter().take(MAX_DIAGNOSTICS) {
                diagnostics.push(convert(&world, d));
            }
        }
    }
    for d in &warnings {
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            break;
        }
        diagnostics.push(convert(&world, d));
    }
    let files = world
        .files_read()
        .into_iter()
        .map(|f| {
            (
                world.display_path(f),
                anchors.get(&f).cloned().unwrap_or_default(),
            )
        })
        .collect();
    let mut stamps: Stamps = (world.stamps().into_iter())
        .map(|(f, s)| (world.display_path(f), s))
        .collect();
    if let Some(s) = main_stamp {
        stamps.insert(world.display_path(id), s);
    }
    Outcome {
        ok,
        diagnostics,
        stamps,
        anchors: anchors.remove(&id).unwrap_or_default(),
        files,
        no_main: false,
        good,
    }
}

fn convert(world: &DocWorld, d: &SourceDiagnostic) -> Diagnostic {
    let mut file = None;
    let (mut line, mut column) = (0, 0);
    if let Some(id) = d.span.id() {
        if let Some(range) = world.range(d.span)
            && let Ok(source) = world.source(id)
            && let Some((l, c)) = source.lines().byte_to_line_column(range.start)
        {
            line = l as u32;
            column = c as u32;
        }
        if id != world.main() {
            file = Some(world.display_path(id));
        }
    }
    Diagnostic {
        error: d.severity == Severity::Error,
        message: d.message.to_string(),
        hints: d.hints.iter().map(|h| h.v.to_string()).collect(),
        file,
        line,
        column,
    }
}

struct Collector<'a> {
    world: &'a DocWorld,
    page: u32,
    files: FxHashMap<FileId, Lines>,
}

struct Lines {
    source: Option<Source>,
    best: FxHashMap<u32, (u32, f32)>,
}

impl Collector<'_> {
    fn walk(&mut self, frame: &Frame, ts: Transform) {
        for (pos, item) in frame.items() {
            match item {
                FrameItem::Group(group) => {
                    let inner = ts
                        .pre_concat(Transform::translate(pos.x, pos.y).pre_concat(group.transform));
                    self.walk(&group.frame, inner);
                }
                FrameItem::Text(text) => {
                    let origin =
                        Point::zero().transform(ts.pre_concat(Transform::translate(pos.x, pos.y)));
                    let ascent = text.font.metrics().ascender.at(text.size);
                    let y = (origin.y - ascent).to_pt().max(0.0) as f32;
                    let mut last = None;
                    for glyph in &text.glyphs {
                        let span = glyph.span.0;
                        if last == Some(span) {
                            continue;
                        }
                        last = Some(span);
                        let DiagSpanKind::Number { id, num, .. } =
                            DiagSpan::from_span(span, None).get()
                        else {
                            continue;
                        };
                        let lines = self.files.entry(id).or_insert_with(|| Lines {
                            source: matches!(id.root(), VirtualRoot::Project)
                                .then(|| self.world.source(id).ok())
                                .flatten(),
                            best: FxHashMap::default(),
                        });
                        let Some(source) = &lines.source else {
                            continue;
                        };
                        let Some(range) = source.range(num, None) else {
                            continue;
                        };
                        let Some(line) = source.lines().byte_to_line(range.start) else {
                            continue;
                        };
                        let key = (self.page, y);
                        let entry = lines.best.entry(line as u32).or_insert(key);
                        if key.0 < entry.0 || (key.0 == entry.0 && key.1 < entry.1) {
                            *entry = key;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn build_anchors(doc: &PagedDocument, world: &DocWorld) -> FxHashMap<FileId, Vec<Anchor>> {
    let mut collector = Collector {
        world,
        page: 0,
        files: FxHashMap::default(),
    };
    for (index, page) in doc.pages().iter().enumerate() {
        collector.page = index as u32;
        collector.walk(&page.frame, Transform::identity());
    }
    collector
        .files
        .into_iter()
        .map(|(id, lines)| {
            let mut all: Vec<Anchor> = lines
                .best
                .into_iter()
                .map(|(line, (page, y_pt))| Anchor { line, page, y_pt })
                .collect();
            all.sort_by_key(|a| a.line);
            (id, longest_non_decreasing(all))
        })
        .collect()
}

fn key(a: &Anchor) -> f64 {
    f64::from(a.page) * 1.0e6 + f64::from(a.y_pt)
}

fn longest_non_decreasing(items: Vec<Anchor>) -> Vec<Anchor> {
    if items.is_empty() {
        return items;
    }
    let mut tails: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; items.len()];
    for i in 0..items.len() {
        let k = key(&items[i]);
        let pos = tails.partition_point(|&t| key(&items[t]) <= k);
        if pos > 0 {
            prev[i] = Some(tails[pos - 1]);
        }
        if pos == tails.len() {
            tails.push(i);
        } else {
            tails[pos] = i;
        }
    }
    let mut out = Vec::with_capacity(tails.len());
    let mut cur = tails.last().copied();
    while let Some(i) = cur {
        out.push(items[i].clone());
        cur = prev[i];
    }
    out.reverse();
    out
}
