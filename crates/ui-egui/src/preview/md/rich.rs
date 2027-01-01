use super::layout::{BlockLayout, Body, OBJ, Slot, SlotContent, TextBox, alert_color};
use super::select::{self, Sel, seg_count, seg_range, segs};
use super::{images, mermaid};
use crate::services::{CodeClass, CodeHighlighter, CodeHl, MathRenderer, MathResult};
use iron_sheets_core::FileKind;
use iron_sheets_core::index::Index;
use iron_sheets_md::model::*;
use iron_sheets_md::to_html::{Hooks, Object, Picture, data_url, to_html};
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const MAX_PX: u32 = 1600;
const JPEG_QUALITY: u8 = 85;
const MAX_FILE: u64 = 64 << 20;
const PAGE_W: f32 = 640.0;
const DENSITY: f32 = 2.0;
const MATH_PT: f32 = 12.0;
const GIVE_UP: Duration = Duration::from_secs(10);
const TELL: Duration = Duration::from_millis(150);
const EMBED_IDS: u32 = 1 << 24;

#[derive(Default)]
pub struct Rich {
    pub html: String,
    pub plain: String,
    pub png: Option<Vec<u8>>,
    pub left_out: usize,
}

pub type Current = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Clone)]
pub struct Sink {
    pub room: fn() -> usize,
    pub upgrade: Arc<dyn Fn(Rich, Current) -> Result<bool, String> + Send + Sync>,
}

pub type Remote = Box<dyn Fn(&str) -> Option<PathBuf> + Send>;

pub enum Source {
    Selection {
        doc: Arc<Document>,
        sel: Sel,
        layouts: FxHashMap<usize, Arc<BlockLayout>>,
    },
    Note,
}

pub struct Tools {
    pub note: PathBuf,
    pub index: Arc<parking_lot::RwLock<Index>>,
    pub math: Option<Arc<dyn MathRenderer>>,
    pub hl: Option<Arc<super::codehl::SyntectHighlighter>>,
    pub diagrams: mermaid::Kinds,
    pub remote: Remote,
    pub soft_breaks: bool,
}

struct Running {
    done: crossbeam_channel::Receiver<Result<Option<usize>, String>>,
    text_is_out: Option<crossbeam_channel::Sender<()>>,
    mine: u64,
    since: Instant,
    told: bool,
}

#[derive(Default)]
pub struct RichCopy {
    pub sink: Option<Sink>,
    newest: Arc<AtomicU64>,
    own_text: Arc<AtomicBool>,
    watching: bool,
    running: Option<Running>,
}

struct Wake(egui::Context);

impl Drop for Wake {
    fn drop(&mut self) {
        crate::platform_egui::wake_root(&self.0);
    }
}

impl RichCopy {
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    pub fn cancel(&mut self) {
        self.newest.fetch_add(1, Ordering::SeqCst);
        self.running = None;
    }

    fn watch(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.watching, true) {
            return;
        }
        let (newest, own) = (self.newest.clone(), self.own_text.clone());
        ctx.on_end_pass(
            "rich copy",
            Arc::new(move |ui: &mut egui::Ui| {
                let copies = ui.ctx().output(|o| {
                    let copy = |c: &&egui::OutputCommand| {
                        matches!(
                            c,
                            egui::OutputCommand::CopyText(_) | egui::OutputCommand::CopyImage(_)
                        )
                    };
                    o.commands.iter().filter(copy).count()
                });
                if copies > 0 && (!own.swap(false, Ordering::SeqCst) || copies > 1) {
                    newest.fetch_add(1, Ordering::SeqCst);
                }
            }),
        );
    }

    pub fn start(&mut self, ctx: &egui::Context, source: Source, plain: String, tools: Tools) {
        ctx.copy_text(plain.clone());
        let Some(sink) = self.sink.clone().filter(|_| !plain.is_empty()) else {
            return;
        };
        self.watch(ctx);
        self.own_text.store(true, Ordering::SeqCst);
        let newest = self.newest.clone();
        let mine = newest.fetch_add(1, Ordering::SeqCst) + 1;
        let current: Current = Arc::new(move || newest.load(Ordering::SeqCst) == mine);
        let (tx, done) = crossbeam_channel::bounded(1);
        let (text_is_out, wait) = crossbeam_channel::bounded(1);
        let wake = Wake(ctx.clone());
        let _ = std::thread::Builder::new()
            .name("iron-sheets-rich-copy".into())
            .spawn(move || {
                let _wake = wake;
                let tx = tx;
                let rich = build(&source, plain, tools, (sink.room)(), &*current);
                let left_out = rich.left_out;
                let _ = wait.recv_timeout(GIVE_UP);
                let set = if current() {
                    (sink.upgrade)(rich, current)
                } else {
                    Ok(false)
                };
                let _ = tx.send(set.map(|set| set.then_some(left_out)));
            });
        self.running = Some(Running {
            done,
            text_is_out: Some(text_is_out),
            mine,
            since: Instant::now(),
            told: false,
        });
        crate::platform_egui::wake_root(ctx);
    }

    pub fn poll(&mut self, ctx: &egui::Context, status: &mut iron_sheets_app_core::state::Status) {
        use iron_sheets_app_core::i18n::{fill, tr, trn};
        let Some(r) = &mut self.running else { return };
        if let Some(tx) = r.text_is_out.take() {
            let _ = tx.send(());
        }
        let result = match r.done.try_recv() {
            Err(crossbeam_channel::TryRecvError::Empty) => {
                if !r.told && r.since.elapsed() >= TELL {
                    r.told = true;
                    status.info(tr("Copying with formatting and images…"));
                } else if !r.told {
                    ctx.request_repaint_after(TELL);
                }
                return;
            }
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                Err(tr("the worker stopped").to_owned())
            }
            Ok(result) => result,
        };
        let (mine, told) = (r.mine, r.told);
        self.running = None;
        if self.newest.load(Ordering::SeqCst) != mine {
            return;
        }
        match result {
            Ok(Some(0)) if told => status.info(tr("Copied")),
            Ok(Some(n)) if n > 0 => status.info(trn(
                "Copied, {n} picture left out",
                "Copied, {n} pictures left out",
                n,
            )),
            Ok(_) => {}
            Err(error) => status.error(fill(
                tr("Copied without formatting: {error}"),
                &[("error", &error)],
            )),
        }
    }
}

pub fn layouts(
    doc: &Document,
    sel: &Sel,
    get: impl Fn(usize) -> Option<Arc<BlockLayout>>,
) -> FxHashMap<usize, Arc<BlockLayout>> {
    let (lo, hi) = sel.ordered();
    (lo.blk..=hi.blk)
        .take_while(|i| *i < doc.blocks.len())
        .filter(|i| {
            *i == lo.blk || *i == hi.blk || matches!(doc.blocks[*i].kind, BlockKind::Embed { .. })
        })
        .filter_map(|i| Some((i, get(i)?)))
        .collect()
}

fn each_inlines<'a>(b: &'a Block, f: &mut dyn FnMut(&'a Inlines)) {
    match &b.kind {
        BlockKind::Paragraph(i) | BlockKind::Heading { content: i, .. } => f(i),
        BlockKind::Table { header, rows, .. } => {
            header.iter().chain(rows.iter().flatten()).for_each(f);
        }
        _ => {}
    }
}

pub fn build(
    source: &Source,
    plain: String,
    tools: Tools,
    room: usize,
    current: &dyn Fn() -> bool,
) -> Rich {
    let mut cut = Cut::default();
    let note = Arc::new(tools.note.clone());
    match source {
        Source::Selection { doc, sel, layouts } => cut.selection(doc, &note, sel, layouts),
        Source::Note => {
            cut.blocks = iron_sheets_md::parse(&plain).blocks;
            cut.blocks.retain(|b| match &b.kind {
                BlockKind::FrontMatter { .. } => false,
                BlockKind::Html { text } => !text.trim_start().starts_with("<!--"),
                _ => true,
            });
            cut.notes = vec![note; cut.blocks.len()];
        }
    }
    let mut a = Assets {
        notes: &cut.notes,
        tools,
        left: room,
        full: false,
        left_out: 0,
        until: Instant::now() + GIVE_UP,
        current,
        keep: cut.single_image(),
        png: None,
    };
    a.request_math(&cut.blocks);
    let html = to_html(&cut.blocks, &mut a);
    Rich {
        html,
        plain,
        png: a.png,
        left_out: a.left_out,
    }
}

#[derive(Default)]
struct Cut {
    blocks: Vec<Block>,
    notes: Vec<Arc<PathBuf>>,
    embeds: u32,
}

type Part<'a> = &'a dyn Fn(usize) -> Option<Range<usize>>;

impl Cut {
    fn selection(
        &mut self,
        doc: &Document,
        note: &Arc<PathBuf>,
        sel: &Sel,
        layouts: &FxHashMap<usize, Arc<BlockLayout>>,
    ) {
        let (lo, hi) = sel.ordered();
        let mut partial = false;
        for i in lo.blk..=hi.blk {
            let Some(b) = doc.blocks.get(i) else { break };
            partial = match layouts.get(&i) {
                None => {
                    self.push(b.clone(), note);
                    false
                }
                Some(l) => self.block(b, l, note, &|s| seg_range(lo, hi, i, s)),
            };
        }
        if let ([b], true) = (self.blocks.as_mut_slice(), partial) {
            if let BlockKind::Heading { content, .. } = &mut b.kind {
                b.kind = BlockKind::Paragraph(std::mem::take(content));
            }
            if matches!(b.kind, BlockKind::Paragraph(_)) {
                b.containers.clear();
                b.align = Align::None;
            }
        }
        let mut at = 0;
        while let Some(c) = self.blocks.first().and_then(|b| b.containers.get(at)) {
            let id = c.id;
            let shared = |b: &Block| b.containers.get(at).is_some_and(|c| c.id == id);
            if !self.blocks.iter().all(shared) {
                break;
            }
            match c.kind {
                ContainerKind::Quote | ContainerKind::Alert { .. } => at += 1,
                ContainerKind::ListItem { .. } if !c.first => {
                    for b in &mut self.blocks {
                        b.containers.remove(at);
                    }
                }
                _ => break,
            }
        }
    }

    fn push(&mut self, b: Block, note: &Arc<PathBuf>) {
        self.blocks.push(b);
        self.notes.push(note.clone());
    }

    fn push_text(&mut self, b: &Block, text: String, note: &Arc<PathBuf>) {
        if text.is_empty() {
            return;
        }
        let kind = BlockKind::Paragraph(Inlines {
            text,
            ..Default::default()
        });
        self.push(Block { kind, ..b.clone() }, note);
    }

    fn block(&mut self, b: &Block, l: &BlockLayout, note: &Arc<PathBuf>, part: Part) -> bool {
        if let Some((bm, _)) = select::math_of(l) {
            let Some(r) = part(0) else { return true };
            if r.start == 0 && r.end >= bm.glyphs.len() {
                self.push(b.clone(), note);
                return false;
            }
            let t = select::glyph_text(bm, &r).unwrap_or_default();
            self.push_text(b, t.to_owned(), note);
            return true;
        }
        if let Body::Embed(e) = &l.body
            && !e.items.is_empty()
        {
            return self.embed(b, e, part);
        }
        let segs = segs(l, 0.0, 0.0);
        let len = |k: usize| segs[k].galley.text().chars().count();
        let full =
            |k: usize| part(k).is_some_and(|r| r.start == 0 && r.end >= len(k)) || len(k) == 0;
        if (0..segs.len()).all(full) {
            self.push(b.clone(), note);
            return false;
        }
        match (&b.kind, &l.body) {
            (BlockKind::Paragraph(i), Body::Text { tb, .. }) => {
                if let Some(r) = part(0) {
                    let kind = BlockKind::Paragraph(slice(i, source_range(i, tb, &r)));
                    self.push(Block { kind, ..b.clone() }, note);
                }
            }
            (
                BlockKind::Heading {
                    level,
                    content,
                    slug,
                },
                Body::Text { tb, .. },
            ) => {
                if let Some(r) = part(0) {
                    let kind = BlockKind::Heading {
                        level: *level,
                        content: slice(content, source_range(content, tb, &r)),
                        slug: slug.clone(),
                    };
                    self.push(Block { kind, ..b.clone() }, note);
                }
            }
            (
                BlockKind::Table {
                    aligns,
                    header,
                    rows,
                    spans,
                },
                Body::Table(t),
            ) => {
                let n = t.cols.len();
                let empty = Inlines::default();
                let cell = |k: usize| {
                    let r = part(k)?;
                    let (row, c) = (k / n, k % n);
                    let i = if row == 0 {
                        header.get(c)
                    } else {
                        rows.get(row - 1).map(|r| r.get(c).unwrap_or(&empty))
                    }?;
                    Some(slice(i, source_range(i, &t.cells[k], &r)))
                };
                let picked: Vec<usize> = (0..segs.len())
                    .filter(|k| part(*k).is_some() && !select::seg_hidden(l, *k))
                    .collect();
                let (Some(first), Some(last)) = (picked.first(), picked.last()) else {
                    return true;
                };
                if first == last {
                    if let Some(i) = cell(*first) {
                        let kind = BlockKind::Paragraph(i);
                        self.push(Block { kind, ..b.clone() }, note);
                    }
                    return true;
                }
                let (top, bottom) = (first / n, last / n);
                let row = |r: usize| -> Vec<Inlines> {
                    (0..n)
                        .map(|c| cell(r * n + c).unwrap_or_default())
                        .collect()
                };
                let skip = top.saturating_sub(1) as u32;
                let kind = BlockKind::Table {
                    aligns: aligns.clone(),
                    header: if top == 0 { row(0) } else { Vec::new() },
                    rows: (top.max(1)..=bottom).map(row).collect(),
                    spans: spans
                        .iter()
                        .filter(|s| s.row as usize >= top)
                        .map(|s| CellSpan {
                            row: s.row - skip,
                            ..*s
                        })
                        .collect(),
                };
                self.push(Block { kind, ..b.clone() }, note);
            }
            (BlockKind::Code { lang, .. }, Body::Code { galley, .. }) => {
                if let Some(r) = part(0) {
                    let kind = BlockKind::Code {
                        lang: lang.clone(),
                        text: select::slice_text(galley.text(), &[], &r),
                    };
                    self.push(Block { kind, ..b.clone() }, note);
                }
            }
            _ => {
                for (k, s) in segs.iter().enumerate() {
                    if let Some(r) = part(k) {
                        self.push_text(b, select::slice_text(s.galley.text(), s.slots, &r), note);
                    }
                }
            }
        }
        true
    }

    fn embed(&mut self, b: &Block, e: &super::layout::EmbedLayout, part: Part) -> bool {
        self.embeds += 1;
        let shift = self.embeds.saturating_mul(EMBED_IDS);
        let mut at = 0;
        let items: Vec<_> = e
            .items
            .iter()
            .map(|(k, _, l)| {
                let base = at;
                at += seg_count(l);
                (*k, l, base, (base..at).any(|s| part(s).is_some()))
            })
            .collect();
        let first = items.iter().position(|i| i.3);
        let last = items.iter().rposition(|i| i.3);
        let whole = (0..at).all(|s| part(s).is_some_and(|r| r.start == 0 && r.end == usize::MAX));
        let (a, z) = match (first, last) {
            _ if whole => (0, items.len()),
            (Some(a), Some(z)) => (a, z + 1),
            _ => return true,
        };
        let from = self.blocks.len();
        for (k, l, base, _) in &items[a..z] {
            if let Some(inner) = e.doc.blocks.get(*k) {
                self.block(inner, l, &e.path, &|s| part(base + s));
            }
        }
        for (k, x) in self.blocks[from..].iter_mut().enumerate() {
            let quote = Container {
                id: shift,
                kind: ContainerKind::Quote,
                first: k == 0,
            };
            let inner = x.containers.iter().map(|c| Container {
                id: c.id.wrapping_add(shift + 1),
                ..c.clone()
            });
            x.containers = b
                .containers
                .iter()
                .cloned()
                .chain([quote])
                .chain(inner)
                .collect();
        }
        !whole
    }

    fn single_image(&self) -> bool {
        match self.blocks.as_slice() {
            [
                Block {
                    kind: BlockKind::Image { .. } | BlockKind::Embed { .. },
                    ..
                },
            ] => true,
            [
                Block {
                    kind: BlockKind::Paragraph(i),
                    ..
                },
            ] => {
                i.text.trim() == "\u{FFFC}"
                    && matches!(i.objects.as_slice(), [o] if matches!(o.kind, ObjectKind::Image { .. }))
            }
            _ => false,
        }
    }
}

fn source_range(i: &Inlines, tb: &TextBox, r: &Range<usize>) -> Range<usize> {
    let arrow = |at: usize| -> Option<&Slot> {
        tb.slots
            .iter()
            .find(|s| s.ch == at && matches!(s.content, SlotContent::Text) && s.text != "\n")
    };
    let mut objs = tb.objs.iter();
    let (mut at, mut skip) = (0, 0);
    let (mut start, mut end) = (None, 0);
    for (b, c) in i.text.char_indices() {
        let here = if skip > 0 {
            at - 1..at
        } else if let Some(o) = (c == OBJ).then(|| objs.next()).flatten() {
            o.clone()
        } else {
            if let Some(s) = arrow(at) {
                skip = s.text.chars().count();
            }
            at..at + 1
        };
        skip = skip.saturating_sub(1);
        at = here.end;
        if start.is_none() && here.end > r.start {
            start = Some(b);
        }
        if here.start >= r.end {
            break;
        }
        end = b + c.len_utf8();
    }
    let start = start.unwrap_or(i.text.len());
    start..end.max(start)
}

fn slice(i: &Inlines, r: Range<usize>) -> Inlines {
    let (a, z) = (r.start as u32, r.end as u32);
    Inlines {
        text: i.text.get(r).unwrap_or_default().to_owned(),
        spans: i
            .spans
            .iter()
            .filter(|s| s.range.start < z && s.range.end > a)
            .map(|s| Span {
                range: s.range.start.max(a) - a..s.range.end.min(z) - a,
                ..s.clone()
            })
            .collect(),
        links: i.links.clone(),
        objects: i
            .objects
            .iter()
            .filter(|o| (a..z).contains(&o.at))
            .map(|o| InlineObject {
                at: o.at - a,
                kind: o.kind.clone(),
            })
            .collect(),
    }
}

struct Assets<'a> {
    notes: &'a [Arc<PathBuf>],
    tools: Tools,
    left: usize,
    full: bool,
    left_out: usize,
    until: Instant,
    current: &'a dyn Fn() -> bool,
    keep: bool,
    png: Option<Vec<u8>>,
}

fn rgba(i: &egui::ColorImage) -> Option<image::RgbaImage> {
    let [w, h] = i.resolution();
    let px = i
        .pixels()
        .iter()
        .flat_map(egui::Color32::to_srgba_unmultiplied);
    image::RgbaImage::from_raw(w as u32, h as u32, px.collect())
}

fn png(i: &image::RgbaImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    i.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn jpeg(i: &image::RgbaImage) -> Option<Vec<u8>> {
    let rgb = image::DynamicImage::from(i.clone()).into_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&rgb)
        .ok()?;
    Some(out)
}

impl Assets<'_> {
    fn over(&self) -> bool {
        Instant::now() >= self.until || !(self.current)()
    }

    fn math(&self, source: &str, display: bool) -> MathResult {
        match &self.tools.math {
            None => MathResult::Unavailable,
            Some(m) => m.math(
                source,
                display,
                if display { MATH_PT * 1.2 } else { MATH_PT },
                [0, 0, 0, 255],
                DENSITY * 4.0 / 3.0,
            ),
        }
    }

    fn request_math(&self, blocks: &[Block]) {
        for b in blocks {
            if let BlockKind::Math { source } = &b.kind {
                self.math(source, true);
            }
            each_inlines(b, &mut |i| {
                for o in &i.objects {
                    if let ObjectKind::Math { source } = &o.kind {
                        self.math(source, false);
                    }
                }
            });
        }
    }

    fn take(&mut self, mime: &str, data: &[u8], w: f32, h: f32, drop: f32) -> Option<Picture> {
        let Some(left) = self.left.checked_sub(data.len()) else {
            self.left_out += 1;
            return None;
        };
        self.left = left;
        Some(Picture {
            url: data_url(mime, data),
            width: w.round().max(1.0) as u32,
            height: h.round().max(1.0) as u32,
            drop,
        })
    }

    fn formula(&mut self, source: &str, display: bool) -> Option<Picture> {
        let bm = loop {
            match self.math(source, display) {
                MathResult::Ready(bm) => break bm,
                MathResult::Pending if !self.over() => {
                    std::thread::sleep(Duration::from_millis(3));
                }
                MathResult::Pending => {
                    self.left_out += 1;
                    return None;
                }
                _ => return None,
            }
        };
        let img = egui::ColorImage::from_rgba_premultiplied(
            [bm.width as usize, bm.height as usize],
            &bm.rgba_premul,
        );
        let k = 4.0 / 3.0;
        let drop = ((bm.size_pt[1] - bm.baseline_pt) * k * 10.0).round() / 10.0;
        let data = png(&rgba(&img)?)?;
        let drop = if display { 0.0 } else { drop };
        self.take(
            "image/png",
            &data,
            bm.size_pt[0] * k,
            bm.size_pt[1] * k,
            drop,
        )
    }

    fn diagram(&mut self, block: usize, lang: &str, text: &str) -> Option<Picture> {
        let syntax = self.tools.diagrams.syntax(lang)?;
        if self.over() {
            self.left_out += 1;
            return None;
        }
        let draw = |remote| {
            let context = mermaid::Context {
                note: self
                    .notes
                    .get(block)
                    .map(|n| n.to_path_buf())
                    .unwrap_or_default(),
                index: Some(self.tools.index.clone()),
                remote,
                #[cfg(feature = "d2")]
                defaults: self.tools.diagrams.defaults,
                ..Default::default()
            };
            let scale = (1.0, context);
            let (_, job) = mermaid::job(syntax, (text, ""), false, PAGE_W, DENSITY, scale);
            mermaid::render(&job).ok()
        };
        let mut r = draw(Default::default())?;
        let loaded = |u: &String| Some((u.clone(), (self.tools.remote)(u)?));
        let pictures: std::collections::BTreeMap<_, _> =
            r.extras.remote.iter().filter_map(loaded).collect();
        if !pictures.is_empty() {
            r = draw(pictures)?;
        }
        let size = mermaid::shown_size(r.dims, PAGE_W, 1.0);
        let data = png(&rgba(&r.image)?)?;
        self.take("image/png", &data, size.x, size.y, 0.0)
    }

    fn resolve(&self, block: usize, src: &str, wiki: bool) -> Option<PathBuf> {
        if let Some(p) = (self.tools.remote)(src) {
            return Some(p);
        }
        let note: &Path = self.notes.get(block)?;
        let bare = src.split('#').next().unwrap_or(src);
        let mut found = Vec::new();
        let ix = self.tools.index.read();
        for s in [src, bare] {
            if let Some(p) = super::layout::resolve_image_with(Some(&ix), None, note, s, wiki) {
                let other = super::layout::image_by_name(&ix, note, &p, s);
                found.push(p);
                found.extend(other);
            }
        }
        drop(ix);
        #[cfg(feature = "office")]
        if found
            .first()
            .is_some_and(|p| iron_sheets_core::office::is_inside(p))
        {
            return found.into_iter().next();
        }
        found.into_iter().find(|p| p.is_file())
    }

    fn file(&mut self, p: &Path, want: Option<iron_sheets_md::ImageSize>) -> Option<Picture> {
        let kind = FileKind::from_path(p);
        if !matches!(kind, FileKind::Image | FileKind::Svg | FileKind::Excalidraw) {
            return None;
        }
        if self.full || self.over() || std::fs::metadata(p).is_ok_and(|m| m.len() > MAX_FILE) {
            self.left_out += 1;
            return None;
        }
        let decode = std::panic::AssertUnwindSafe(|| self.decode(p));
        let (img, dims) = std::panic::catch_unwind(decode).ok().flatten()?;
        let size = super::layout::image_size(dims, want, PAGE_W);
        let img = if img.width().max(img.height()) > MAX_PX {
            img.resize(MAX_PX, MAX_PX, image::imageops::FilterType::Triangle)
        } else {
            img
        }
        .into_rgba8();
        let photo = p
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
        let small = if img.pixels().all(|p| p.0[3] == 255) {
            jpeg(&img)
        } else {
            None
        };
        let exact = if self.keep || !photo || small.is_none() {
            png(&img)
        } else {
            None
        };
        if self.keep {
            self.png.clone_from(&exact);
        }
        let shown = match (small, exact) {
            (Some(j), Some(p)) if !photo && p.len() <= j.len() => {
                self.take("image/png", &p, size.x, size.y, 0.0)
            }
            (Some(j), _) => self.take("image/jpeg", &j, size.x, size.y, 0.0),
            (None, p) => self.take("image/png", &p?, size.x, size.y, 0.0),
        };
        self.full = shown.is_none();
        shown
    }

    fn decode(&self, p: &Path) -> Option<(image::DynamicImage, [u32; 2])> {
        Some(match FileKind::from_path(p) {
            #[cfg(feature = "svg")]
            FileKind::Svg => {
                let dims = crate::preview::excalidraw::svg_file_dims(p).ok()?;
                let w = (dims[0] as f32 * DENSITY).min(MAX_PX as f32) as u32;
                let i = crate::preview::excalidraw::svg_file_image(p, Some(w)).ok()?;
                (image::DynamicImage::ImageRgba8(rgba(&i)?), dims)
            }
            #[cfg(feature = "excalidraw")]
            FileKind::Excalidraw => {
                let job = crate::preview::excalidraw::RasterJob {
                    path: p.to_path_buf(),
                    source: None,
                    dark: false,
                    w_pts: PAGE_W,
                    ppp: DENSITY,
                    px_w: None,
                    index: self.tools.index.clone(),
                    svg: false,
                    parsed: std::sync::Arc::default(),
                };
                let r = crate::preview::excalidraw::rasterise_job(&job).ok()?;
                (image::DynamicImage::ImageRgba8(rgba(&r.image)?), r.dims)
            }
            FileKind::Image => {
                let i = images::open(p).ok()?;
                let dims = [i.width(), i.height()];
                (i, dims)
            }
            _ => return None,
        })
    }
}

impl Hooks for Assets<'_> {
    fn picture(&mut self, block: usize, o: &Object<'_>) -> Option<Picture> {
        match *o {
            Object::Math { source, display } => self.formula(source, display),
            Object::Code { lang, text } => self.diagram(block, lang, text),
            Object::Image {
                src, wiki, size, ..
            } => {
                let p = self.resolve(block, src, wiki)?;
                self.file(&p, size)
            }
            Object::Embed(target) => {
                let (name, size) = target.split_once('|').unwrap_or((target, ""));
                let p = self.resolve(block, name, true)?;
                self.file(&p, iron_sheets_md::imgsize::parse(size))
            }
        }
    }

    fn code(&mut self, lang: &str, text: &str) -> Vec<(Range<usize>, [u8; 3])> {
        let Some(hl) = &self.tools.hl else {
            return Vec::new();
        };
        let runs = loop {
            match hl.get(lang, text) {
                CodeHl::Runs(r) => break r,
                CodeHl::Pending(_) if !self.over() => {
                    std::thread::sleep(Duration::from_millis(3));
                }
                _ => return Vec::new(),
            }
        };
        runs.iter()
            .map(|r| {
                let color = match r.class {
                    CodeClass::Comment => [89, 99, 110],
                    CodeClass::Str => [10, 48, 105],
                    CodeClass::Num => [5, 80, 174],
                    CodeClass::Kw => [207, 34, 46],
                    CodeClass::Func => [102, 57, 186],
                    CodeClass::Type => [149, 56, 0],
                };
                (r.start as usize..r.end as usize, color)
            })
            .collect()
    }

    fn alert_color(&self, kind: &AlertKind) -> [u8; 3] {
        let [r, g, b, _] = alert_color(kind, false).to_array();
        [r, g, b]
    }

    fn soft_breaks(&self) -> bool {
        self.tools.soft_breaks
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::tests::laid;
    use super::super::select::Pos;
    use super::*;

    const ROOM: usize = 32 << 20;

    fn tools(math: Option<Arc<dyn MathRenderer>>) -> Tools {
        Tools {
            note: "/home/me/notes/n.md".into(),
            index: Arc::default(),
            math,
            hl: None,
            diagrams: mermaid::Kinds::default(),
            remote: Box::new(|_| None),
            soft_breaks: true,
        }
    }

    fn body(r: &Rich) -> &str {
        r.html
            .strip_prefix(iron_sheets_md::to_html::HTML_HEAD)
            .expect("head")
    }

    fn part(md: &str, a: (usize, usize), z: (usize, usize)) -> Rich {
        let (b, l) = laid(&[md], |_| {}).remove(0);
        let doc = Arc::new(Document {
            blocks: vec![b],
            line_count: 1,
        });
        let pos = |(seg, ch)| Pos { blk: 0, seg, ch };
        let sel = Sel {
            anchor: pos(a),
            cursor: pos(z),
        };
        let layouts: FxHashMap<_, _> = [(0, Arc::new(l))].into_iter().collect();
        let plain = select::selected_text(&doc, &sel, |i| layouts.get(&i).cloned());
        let source = Source::Selection { doc, sel, layouts };
        build(&source, plain, tools(None), ROOM, &|| true)
    }

    #[test]
    fn part_of_a_paragraph_keeps_its_styles_without_a_paragraph() {
        let r = part("- one **two** three", (0, 2), (0, 9));
        assert_eq!(
            (body(&r), &*r.plain),
            ("e <strong>two</strong> t", "e two t")
        );
        let r = part("# Big *head*", (0, 4), (0, 8));
        assert_eq!(body(&r), "<em>head</em>");
        let r = part("# Big *head*", (0, 0), (0, 8));
        assert_eq!(body(&r), "<h1>Big <em>head</em></h1>");
    }

    #[test]
    fn objects_shift_the_text_after_them() {
        let md = "ab $xyz$ cd ![pic](none.png) **ef**";
        let (_, l) = laid(&[md], |_| {}).remove(0);
        let Body::Text { tb, .. } = &l.body else {
            panic!("text")
        };
        let shown = tb.galley.text();
        assert_eq!(shown, "ab xyz cd pic ef");
        let at = |s: &str| shown.find(s).expect("shown");
        let r = part(md, (0, at("cd")), (0, at("ef") + 1));
        assert_eq!(body(&r), "cd pic <strong>e</strong>");
        let r = part(md, (0, at("xyz")), (0, at("cd")));
        assert_eq!(body(&r), "<code>xyz</code> ");
    }

    #[test]
    fn part_of_a_table_is_a_smaller_table() {
        let md = "|a|b|\n|-|-|\n|1|2|\n|3|**4**|\n";
        let r = part(md, (3, 0), (5, 1));
        assert!(!body(&r).contains("<th"), "{}", body(&r));
        assert!(
            body(&r).contains(
                "<tr><td></td><td>2</td></tr><tr><td>3</td><td><strong>4</strong></td></tr>"
            ),
            "{}",
            body(&r)
        );
        let r = part(md, (5, 0), (5, 1));
        assert_eq!(body(&r), "<strong>4</strong>");
        let short = part("|a|b|\n|-|-|\n|1|\n|3|4|\n", (2, 0), (4, 1));
        let row = "<tr><td>1</td><td></td></tr>";
        assert!(body(&short).contains(row), "{}", body(&short));
        let spans =
            "<table><tr><td>x</td><td>y</td></tr><tr><td colspan=\"2\">z</td></tr></table>\n";
        let r = part(spans, (3, 0), (4, 1));
        assert!(
            body(&r).contains("<td colspan=\"2\">z</td>"),
            "{}",
            body(&r)
        );
    }

    #[test]
    fn a_selection_inside_an_item_does_not_bring_the_empty_items_around_it() {
        let whole = |md: &str, from: usize, to: usize| {
            let doc = Arc::new(iron_sheets_md::parse(md));
            let pos = |blk| Pos { blk, seg: 0, ch: 0 };
            let sel = Sel {
                anchor: pos(from),
                cursor: pos(to),
            };
            let layouts = FxHashMap::default();
            let source = Source::Selection { doc, sel, layouts };
            body(&build(&source, String::new(), tools(None), ROOM, &|| true)).to_owned()
        };
        let md = "- [ ] a\n  - b\n  - c\n\n  second\n";
        assert_eq!(whole(md, 1, 2), "<ul><li>b</li><li>c</li></ul>");
        assert_eq!(whole(md, 3, 3), "second");
        assert_eq!(whole("- a\n- b\n", 1, 1), "<ul><li>b</li></ul>");
        let list = "<ul><li>b</li><li>c</li></ul>";
        let quoted = whole("> - a\n>   - b\n>   - c\n", 1, 2);
        assert_eq!(quoted, format!("<blockquote>{list}</blockquote>"));
        let callout = whole("> [!NOTE]\n> - a\n>   - b\n>   - c\n", 1, 2);
        assert!(callout.contains(list), "{callout}");
        assert_eq!(callout.matches("<ul>").count(), 1, "{callout}");
    }

    struct Slow;
    impl MathRenderer for Slow {
        fn math(&self, _: &str, _: bool, _: f32, _: [u8; 4], _: f32) -> MathResult {
            MathResult::Pending
        }
    }

    fn pass(ctx: &egui::Context, f: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
        let mut out = ctx.run_ui(egui::RawInput::default(), f);
        out.textures_delta.clear();
        out
    }

    fn copying(
        f: impl Fn(Rich, Current) -> Result<bool, String> + Send + Sync + 'static,
    ) -> RichCopy {
        RichCopy {
            sink: Some(Sink {
                room: || ROOM,
                upgrade: Arc::new(f),
            }),
            ..Default::default()
        }
    }

    fn texts(out: &egui::FullOutput) -> Vec<&str> {
        let c = out.platform_output.commands.iter();
        c.filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
    }

    fn finish(c: &mut RichCopy, ctx: &egui::Context) -> (Vec<String>, Option<(String, bool)>) {
        let mut status = iron_sheets_app_core::state::Status::default();
        let mut copied = Vec::new();
        let end = Instant::now() + Duration::from_secs(5);
        while c.busy() && Instant::now() < end {
            let out = pass(ctx, |ui| c.poll(ui.ctx(), &mut status));
            copied.extend(texts(&out).into_iter().map(String::from));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!c.busy());
        let told = status.current().map(|m| (m.text.clone(), m.error));
        (copied, told.filter(|t| !t.0.starts_with("Copying ")))
    }

    #[test]
    fn the_text_is_copied_at_once_and_only_then_upgraded() {
        let set = Arc::new(AtomicU64::new(0));
        let seen = set.clone();
        let mut c = copying(move |r, current| {
            assert!(current() && r.plain == "# a" && r.html.contains("<h1>a</h1>"));
            seen.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        });
        let ctx = egui::Context::default();
        let out = pass(&ctx, |ui| {
            c.start(ui.ctx(), Source::Note, "# a".into(), tools(None));
        });
        assert_eq!(texts(&out), ["# a"]);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(
            set.load(Ordering::SeqCst),
            0,
            "egui has not set the text yet"
        );
        assert_eq!(finish(&mut c, &ctx), (vec![], None));
        assert_eq!(set.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn an_empty_text_starts_no_worker() {
        let mut c = copying(|_, _| panic!("must not be set"));
        let ctx = egui::Context::default();
        pass(&ctx, |ui| {
            c.start(ui.ctx(), Source::Note, String::new(), tools(None));
        });
        assert!(!c.busy());
    }

    #[test]
    fn a_newer_copy_wins_over_a_slow_rich_copy() {
        let mut c = copying(|_, _| panic!("must not be set"));
        let ctx = egui::Context::default();
        pass(&ctx, |ui| {
            c.start(
                ui.ctx(),
                Source::Note,
                "$x$".into(),
                tools(Some(Arc::new(Slow))),
            );
        });
        pass(&ctx, |ui| ui.ctx().copy_text("newer".into()));
        assert_eq!(finish(&mut c, &ctx), (vec![], None));
    }

    #[test]
    fn a_failure_is_reported_unless_a_newer_copy_was_made() {
        let ctx = egui::Context::default();
        let start = |c: &mut RichCopy| {
            pass(&ctx, |ui| {
                c.start(ui.ctx(), Source::Note, "# a".into(), tools(None));
            });
        };
        let mut c = copying(|_, _| Err("no display".into()));
        start(&mut c);
        let said = Some(("Copied without formatting: no display".into(), true));
        assert_eq!(finish(&mut c, &ctx), (vec![], said));
        let mut c = copying(|_, _| panic!("crash"));
        start(&mut c);
        let said = Some(("Copied without formatting: the worker stopped".into(), true));
        assert_eq!(finish(&mut c, &ctx), (vec![], said));
        let newest = Arc::new(AtomicU64::new(0));
        let n = newest.clone();
        let mut c = copying(move |_, _| {
            n.fetch_add(1, Ordering::SeqCst);
            Err("late".into())
        });
        c.newest = newest;
        start(&mut c);
        assert_eq!(finish(&mut c, &ctx), (vec![], None));
    }

    #[test]
    fn a_whole_note_leaves_out_its_front_matter_and_comments() {
        let text = "---\na: b\n---\n\n<!-- secret -->\n\nx\n\ny\n";
        let r = build(&Source::Note, text.into(), tools(None), ROOM, &|| true);
        assert_eq!((body(&r), &*r.plain), ("<p>x</p><p>y</p>", text));
    }

    #[cfg(feature = "d2")]
    #[test]
    fn a_loaded_web_picture_is_part_of_a_copied_diagram() {
        let dir = std::env::temp_dir().join(format!("iron-rich-web-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("logo.png");
        let logo = image::RgbaImage::from_pixel(64, 64, image::Rgba([40, 160, 90, 255]));
        logo.save(&file).expect("png");
        let html = |loaded: bool| {
            let mut t = tools(None);
            t.diagrams.d2 = true;
            let file = file.clone();
            t.remote =
                Box::new(move |u| (loaded && u == "https://a.b/logo.png").then(|| file.clone()));
            let md = "```d2\na: {icon: https://a.b/logo.png}\n```\n";
            build(&Source::Note, md.into(), t, ROOM, &|| true).html
        };
        let (without, again, with) = (html(false), html(false), html(true));
        std::fs::remove_dir_all(&dir).expect("clean");
        assert!(without.contains("data:image/png") && without == again);
        assert!(with.contains("data:image/png") && with != without);
    }

    fn noise(alpha: u8) -> image::RgbaImage {
        let mut n = 1u32;
        image::RgbaImage::from_fn(2000, 1000, |_, _| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [_, r, g, b] = n.to_le_bytes();
            image::Rgba([r, g, b, alpha])
        })
    }

    #[test]
    fn opaque_pictures_travel_small_and_the_single_one_after_its_resize() {
        let dir = std::env::temp_dir().join(format!("iron-rich-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        noise(255).save(dir.join("o.png")).expect("png");
        noise(9).save(dir.join("t.png")).expect("png");
        let build = |md: &str, room| {
            let mut t = tools(None);
            t.note = dir.join("n.md");
            build(&Source::Note, md.into(), t, room, &|| true)
        };
        let r = build("![a](o.png)", ROOM);
        assert!(r.html.contains("src=\"data:image/jpeg;"));
        let png = image::load_from_memory(&r.png.expect("png")).expect("read");
        assert_eq!((png.width(), png.height()), (1600, 800));
        assert!(
            build("![a](t.png)", ROOM)
                .html
                .contains("src=\"data:image/png;")
        );
        std::fs::write(dir.join("bad.png"), "never decoded").expect("write");
        std::fs::write(dir.join("x.pdf"), "%PDF").expect("write");
        let md = "![a](t.png)\n\n![b](o.png)\n\n![c](gone.png)\n\n![d](bad.png)\n\n![](x.pdf)\n";
        let r = build(md, 1000);
        std::fs::remove_dir_all(&dir).expect("clean");
        assert_eq!((r.left_out, r.html.contains("data:")), (3, false));
    }

    #[test]
    fn pictures_over_the_budget_leave_their_text() {
        let dir = std::env::temp_dir().join(format!("iron-rich-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 10, 10, 128]));
        img.save(dir.join("p.png")).expect("png");
        let mut t = tools(None);
        t.note = dir.join("n.md");
        let doc = iron_sheets_md::parse("![one](p.png) ![two](p.png)");
        let notes = vec![Arc::new(t.note.clone())];
        let size = png(&img).expect("encoded").len();
        let mut a = Assets {
            notes: &notes,
            tools: t,
            left: size,
            full: false,
            left_out: 0,
            until: Instant::now() + GIVE_UP,
            current: &|| true,
            keep: false,
            png: None,
        };
        let html = to_html(&doc.blocks, &mut a);
        std::fs::remove_dir_all(&dir).expect("clean");
        assert_eq!(html.matches("<img src=\"data:image/png;base64,").count(), 1);
        assert!(
            html.contains("width=\"40\" height=\"20\" alt=\"one\"> two"),
            "{html}"
        );
        assert!(!html.contains("iron-rich"), "{html}");
    }
}
