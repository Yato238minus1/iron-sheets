use super::diagram;
use super::embed::{EmbedCache, Lookup, Mode, Part, local_url, parse_target, slice};
#[cfg(feature = "excalidraw")]
use super::images::ExcalidrawEmbedJob;
use super::images::{ImageCache, ImgInfo, is_network};
use super::mermaid;
use super::remote::RemoteLook;
#[cfg(feature = "pdf-view")]
use crate::pdf::{PdfEmbedStatus, PdfPreview};
use crate::services::{
    CodeHighlighter, CodeHl, CodeRun, MATH_SOURCE_LIMIT, MathBitmap, MathRenderer, MathResult,
};
use crate::theme::{PreviewLigatureMode, PreviewStyle, families};
use egui::emath::GuiRounding as _;
use egui::epaint::text::Galley;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Color32, Context, FontFamily, FontId, Pos2, Rangef, Rect, Stroke, Vec2, pos2, vec2,
};
use iron_sheets_app_core::docs::DocStore;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::FileKind;
use iron_sheets_core::index::Index;
use iron_sheets_md::model::*;
use iron_sheets_md::{ImageSize, Width};
use parking_lot::RwLock;
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

pub const NBSP: char = '\u{A0}';
pub const OBJ: char = '\u{FFFC}';
pub const CODE_PAD: f32 = 8.0;
pub const TABLE_PAD_X: f32 = 8.0;
pub const TABLE_PAD_Y: f32 = 4.0;
const TABLE_COL_CAP: f32 = 320.0;

pub struct Env<'a> {
    pub ctx: &'a Context,
    pub style: &'a PreviewStyle,
    pub math: &'a dyn MathRenderer,
    pub hl: &'a dyn CodeHighlighter,
    pub index: &'a Arc<RwLock<Index>>,
    pub note: &'a Path,
    pub images: &'a mut ImageCache,
    pub mermaid: mermaid::Kinds,
    pub mermaid_hold: bool,
    pub mermaid_ordinal: u32,
    pub block_index: usize,
    pub blocks: &'a [Block],
    pub nbsp_ratio: f32,
    pub ppp: f32,
    pub embeds: &'a mut EmbedCache,
    #[cfg(feature = "pdf-view")]
    pub pdf: &'a mut PdfPreview,
    pub open: &'a DocStore,
    pub stack: Vec<PathBuf>,
    pub budget: &'a mut u32,
    pub vlinks: Option<&'a iron_sheets_app_core::vlinks::Dict>,
    pub cells: &'a mut CellCache,
}

#[derive(Debug, Clone)]
pub enum LinkAction {
    Target(LinkTarget),
    Remote { url: String, look: RemoteLook },
    Tip,
}

#[derive(Debug, Clone)]
pub struct LinkSpan {
    pub chars: Range<usize>,
    pub action: LinkAction,
    pub tip: String,
}

#[derive(Debug, Clone)]
pub struct HeldErr {
    pub line: Arc<Galley>,
    pub full: Arc<str>,
}

#[derive(Debug, Clone)]
pub enum SlotContent {
    Math(Arc<MathBitmap>, Option<Arc<str>>),
    Image(PathBuf),
    #[cfg(feature = "excalidraw")]
    Excalidraw {
        tex_key: PathBuf,
        target: PathBuf,
    },
    Text,
}

#[derive(Debug, Clone)]
pub struct Slot {
    pub ch: usize,
    pub w: f32,
    pub h: f32,
    pub baseline: f32,
    pub row_l: f32,
    pub row_a: f32,
    pub content: SlotContent,
    pub text: String,
}

impl Slot {
    pub(super) fn typed(ch: usize, text: &str) -> Slot {
        Slot {
            ch,
            w: 0.0,
            h: 0.0,
            baseline: 0.0,
            row_l: 0.0,
            row_a: 0.0,
            content: SlotContent::Text,
            text: text.into(),
        }
    }
}

pub fn obj_text(k: &ObjectKind) -> String {
    match k {
        ObjectKind::Math { source } => format!("${source}$"),
        ObjectKind::Image { src, alt, .. } => (if alt.is_empty() { src } else { alt }).clone(),
    }
}

pub struct TextBox {
    pub galley: Arc<Galley>,
    pub links: Vec<LinkSpan>,
    pub slots: Vec<Slot>,
    pub kbds: Vec<Kbd>,
    pub objs: Vec<Range<usize>>,
}

#[derive(Debug, Clone)]
pub struct Kbd {
    pub rect: Rect,
    pub fill: Color32,
    pub border: Color32,
}

const KBD_LEAD: f32 = 6.0;
const KBD_PAD: f32 = 4.0;

pub(crate) fn kbd_boxes(g: &Galley, runs: &[(Range<usize>, Color32, Color32)]) -> Vec<Kbd> {
    let mut out = Vec::new();
    let mut base = 0usize;
    for row in &g.rows {
        for (r, fill, border) in runs {
            let mut rect: Option<Rect> = None;
            for (k, gl) in row.glyphs.iter().enumerate() {
                if !r.contains(&(base + k)) {
                    continue;
                }
                let top = row.pos.y + gl.pos.y - gl.font_ascent - 1.0;
                let b = Rect::from_min_size(
                    pos2(row.pos.x + gl.pos.x, top),
                    vec2(gl.advance_width, gl.font_height + 2.0),
                );
                rect = Some(rect.map_or(b, |u| u.union(b)));
            }
            if let Some(rect) = rect {
                let r = rect.expand2(vec2(KBD_PAD, 0.0));
                let rect =
                    Rect::from_x_y_ranges(r.min.x.max(0.0)..=r.max.x.min(g.size().x), r.y_range());
                out.push(Kbd {
                    rect,
                    fill: *fill,
                    border: *border,
                });
            }
        }
        base += row.char_count_including_newline().0;
    }
    out
}

impl TextBox {
    pub fn size(&self) -> Vec2 {
        self.galley.size()
    }
}

#[derive(Clone)]
pub struct Cell {
    natural: f32,
    width: f32,
    tb: Arc<TextBox>,
}

pub type CellMap = FxHashMap<u64, Cell>;

pub struct CellCache {
    pub state: u64,
    pub theme: u64,
    pub near: Rangef,
    tables: Vec<Weak<CellMap>>,
    codes: Vec<Weak<CodeLines>>,
    code_wip: Vec<CodeWip>,
    table_wip: Vec<(u64, TableWip)>,
}

#[derive(Default)]
struct TableWip {
    keys: Vec<u64>,
    made: CellMap,
    cols: Vec<f32>,
    wide: Vec<(usize, usize, f32)>,
    cells: Vec<Arc<TextBox>>,
    rows_h: Vec<f32>,
    tall: Vec<(usize, usize, f32)>,
    waits: bool,
    shown: bool,
    kept: Vec<Arc<CellMap>>,
}

struct CodeWip {
    key: u64,
    starts: Vec<(usize, usize)>,
    parts: Vec<Arc<Galley>>,
    done: Vec<bool>,
    left: usize,
    lines: FxHashMap<u64, Arc<Galley>>,
    galley: Option<Arc<Galley>>,
    kept: Vec<Arc<CodeLines>>,
}

impl CodeWip {
    fn new(key: u64, job: &LayoutJob, blank: &Galley) -> CodeWip {
        let mut blanks = FxHashMap::default();
        let (mut starts, mut parts) = (Vec::new(), Vec::new());
        let (mut from, mut first) = (0, 0);
        for text in job.text.split('\n') {
            while job
                .sections
                .get(first)
                .is_some_and(|s| s.byte_range.end.0 <= from)
            {
                first += 1;
            }
            starts.push((from, first));
            let n = text.chars().count();
            let g = blanks.entry(n).or_insert_with(|| blank_line(blank, n));
            parts.push(g.clone());
            from += text.len() + 1;
        }
        CodeWip {
            key,
            done: vec![false; parts.len()],
            left: parts.len(),
            starts,
            parts,
            lines: FxHashMap::default(),
            galley: None,
            kept: Vec::new(),
        }
    }
}

pub struct CodeLines {
    key: Option<u64>,
    galley: Arc<Galley>,
    lines: FxHashMap<u64, Arc<Galley>>,
}

impl Default for CellCache {
    fn default() -> Self {
        CellCache {
            state: 0,
            theme: 0,
            near: Rangef::EVERYTHING,
            tables: Vec::new(),
            codes: Vec::new(),
            code_wip: Vec::new(),
            table_wip: Vec::new(),
        }
    }
}

impl CellCache {
    fn recent(&mut self) -> Vec<Arc<CellMap>> {
        self.tables.retain(|t| t.strong_count() > 0);
        let newest = self.tables.iter().rev();
        newest.filter_map(Weak::upgrade).take(4).collect()
    }
}

pub struct TableLayout {
    pub cols: Vec<f32>,
    pub rows_h: Vec<f32>,
    pub cells: Vec<Arc<TextBox>>,
    pub made: Arc<CellMap>,
    pub aligns: Vec<Align>,
    pub total_w: f32,
    pub spans: Vec<(usize, usize)>,
}

impl TableLayout {
    pub fn span(&self, i: usize) -> (usize, usize) {
        self.spans.get(i).copied().unwrap_or((1, 1))
    }

    pub fn cell_size(&self, i: usize) -> Vec2 {
        let n = self.cols.len();
        let (r, c) = (i / n, i % n);
        let (cs, rs) = self.span(i);
        vec2(
            self.cols[c..(c + cs).min(n)].iter().sum(),
            self.rows_h[r..(r + rs).min(self.rows_h.len())].iter().sum(),
        )
    }
}

pub enum Body {
    Text {
        tb: TextBox,
        rule_below: bool,
    },
    Code {
        galley: Arc<Galley>,
        made: Option<Arc<CodeLines>>,
        lang: String,
        text_w: f32,
        literal_lines: Vec<usize>,
    },
    Table(TableLayout),
    Rule,
    Math {
        bm: Arc<MathBitmap>,
        w: f32,
        h: f32,
        err: Option<HeldErr>,
    },
    Image {
        path: PathBuf,
        size: Vec2,
    },
    Diagram(Box<DiagramBody>),
    #[cfg(feature = "excalidraw")]
    Excalidraw(Box<ExcalidrawBody>),
    #[cfg(feature = "pdf-view")]
    Pdf(Box<PdfBody>),
    Embed(Box<EmbedLayout>),
    Remote(Box<RemoteBody>),
    RemoteImage {
        url: String,
        alt: String,
        size: Vec2,
        look: RemoteLook,
    },
}

pub struct RemoteBody {
    pub url: String,
    pub label: Arc<Galley>,
    pub size: Vec2,
    pub after: Option<Arc<Galley>>,
}

#[cfg(feature = "pdf-view")]
pub struct PdfBody {
    pub path: PathBuf,
    pub page_idx: usize,
    pub page_1based: usize,
    pub selection: Option<(usize, usize)>,
    pub zoom_bucket: u16,
    pub invert: bool,
    pub doc_gen: u64,
    pub size: Vec2,
    pub texture: Option<egui::TextureHandle>,
    pub err: Option<Arc<Galley>>,
    pub title: Option<(TextBox, u64)>,
}

#[cfg(feature = "excalidraw")]
pub struct ExcalidrawBody {
    pub target: PathBuf,
    pub path: PathBuf,
    pub slot: u64,
    pub key: PathBuf,
    pub size: Vec2,
    pub err: Option<Arc<Galley>>,
}

pub struct DiagramBody {
    pub path: PathBuf,
    pub slot: u64,
    pub key: PathBuf,
    pub size: Vec2,
    pub texts: Vec<(Vec2, TextBox)>,
    pub nodes: Vec<Option<String>>,
    pub label_edges: Vec<Option<u32>>,
    pub shapes: Vec<(Rect, usize)>,
    pub edges: Vec<DiagramEdge>,
    pub spots: Vec<mermaid::Spot>,
    pub err: Option<Arc<Galley>>,
    pub held: Option<HeldErr>,
    pub asks: Vec<TextBox>,
    pub bar: f32,
    pub dx: f32,
    pub stamp: u64,
}

pub const BOARD_BAR: f32 = 1.8;

pub const ERROR_RED: Color32 = Color32::from_rgb(220, 70, 70);

fn math_slot(env: &Env, nth: usize) -> u64 {
    math_slot_at(env, env.block_index, nth)
}

fn math_slot_at(env: &Env, block: usize, nth: usize) -> u64 {
    use std::hash::BuildHasher;
    rustc_hash::FxBuildHasher.hash_one(("md-math", env.note, env.stack.len(), block, nth))
}

pub struct DiagramEdge {
    pub points: Vec<Pos2>,
    pub line: u32,
    pub span: std::ops::Range<usize>,
}

pub fn mermaid_ordinal(doc: &Document, i: usize) -> u32 {
    let is = |b: &Block| matches!(&b.kind, BlockKind::Code { lang, .. } if mermaid::is_diagram_lang(lang));
    if doc.blocks.get(i).is_some_and(is) {
        doc.blocks[..i].iter().filter(|b| is(b)).count() as u32
    } else {
        0
    }
}

pub const EMBED_PAD: f32 = 8.0;
const EMBED_MAX_BLOCKS: u32 = 64;

pub struct EmbedLayout {
    pub doc: Arc<Document>,
    pub path: Arc<PathBuf>,
    pub title: TextBox,
    pub items: Vec<(usize, f32, BlockLayout)>,
    pub more: Option<TextBox>,
    pub more_y: f32,
    pub toggle: Option<u64>,
    pub open: bool,
}

pub struct BlockLayout {
    pub height: f32,
    pub head_h: f32,
    pub indent: f32,
    pub body_h: f32,
    pub first_line_h: f32,
    pub titles: Vec<(usize, Arc<Galley>, Color32)>,
    pub body: Body,
    pub pending: bool,
}

impl BlockLayout {
    pub fn text_bytes(&self) -> usize {
        let g = |g: &Galley| g.job.text.len();
        let m = |bm: &MathBitmap| bm.rgba_premul.len() / 256;
        let tb = |tb: &TextBox| {
            let math = tb.slots.iter().map(|s| match &s.content {
                SlotContent::Math(bm, _) => m(bm),
                _ => 0,
            });
            g(&tb.galley) + math.sum::<usize>()
        };
        self.titles.iter().map(|t| g(&t.1)).sum::<usize>()
            + match &self.body {
                Body::Text { tb: t, .. } => tb(t),
                Body::Code { galley, .. } => g(galley),
                Body::Table(t) => t.cells.iter().map(|c| tb(c)).sum(),
                Body::Embed(e) => e.items.iter().map(|(_, _, l)| l.text_bytes()).sum(),
                Body::Math { bm, .. } => m(bm),
                _ => 0,
            }
    }

    pub fn diagrams_current(&self, images: &ImageCache) -> bool {
        match &self.body {
            Body::Diagram(d) => {
                images.slot_key(d.slot) == Some(d.key.as_path()) && images.stamp(d.slot) == d.stamp
            }
            #[cfg(feature = "excalidraw")]
            Body::Excalidraw(e) => images.slot_key(e.slot) == Some(e.key.as_path()),
            Body::Embed(e) => e.items.iter().all(|(_, _, l)| l.diagrams_current(images)),
            _ => true,
        }
    }

    #[cfg(feature = "pdf-view")]
    pub fn pdfs_current(&self, pdf: &PdfPreview) -> bool {
        match &self.body {
            Body::Pdf(p) => {
                p.err.is_some()
                    || p.size.y == 0.0
                    || pdf.embed_is_current(&p.path, p.doc_gen, p.page_idx, p.zoom_bucket, p.invert)
            }
            Body::Embed(e) => e.items.iter().all(|(_, _, l)| l.pdfs_current(pdf)),
            _ => true,
        }
    }
}

pub fn cell_dx(t: &TableLayout, i: usize, tb: &TextBox) -> f32 {
    let inner = t.cell_size(i).x - 2.0 * TABLE_PAD_X;
    match t.aligns[i % t.cols.len()] {
        Align::Center => ((inner - tb.size().x) / 2.0).max(0.0),
        Align::Max => (inner - tb.size().x).max(0.0),
        _ => 0.0,
    }
}

pub fn em(size: f32) -> f32 {
    size / 15.0
}

pub fn first_size(b: &Block, body: f32) -> f32 {
    match &b.kind {
        BlockKind::Heading { level, .. } => body * heading_scale(*level),
        _ => body,
    }
}

pub fn container_indent(c: &Container, size: f32) -> f32 {
    em(size)
        * match &c.kind {
            ContainerKind::Quote | ContainerKind::Alert { .. } => 18.0,
            ContainerKind::ListItem {
                ordered: Some(_),
                digits,
                ..
            } => 28.0 + 9.0 * f32::from(digits.saturating_sub(2)),
            ContainerKind::ListItem { .. } => 24.0,
            ContainerKind::Footnote { .. } => 28.0,
        }
}

pub fn total_indent(cs: &[Container], size: f32) -> f32 {
    cs.iter().map(|c| container_indent(c, size)).sum()
}

pub fn alert_color(kind: &AlertKind, dark: bool) -> Color32 {
    let (l, d) = match kind {
        AlertKind::Note => ([9, 105, 218], [88, 166, 255]),
        AlertKind::Tip => ([26, 127, 55], [63, 185, 80]),
        AlertKind::Important => ([130, 80, 223], [188, 140, 255]),
        AlertKind::Warning => ([154, 103, 0], [210, 153, 34]),
        AlertKind::Caution => ([207, 34, 46], [248, 81, 73]),
        AlertKind::Details => ([87, 96, 106], [139, 148, 158]),
        AlertKind::Other(o) => {
            return crate::theme::callout_color(iron_sheets_md::live::callout_group(o));
        }
    };
    let v = if dark { d } else { l };
    Color32::from_rgb(v[0], v[1], v[2])
}

pub fn callout_key(b: &Block) -> u64 {
    b.hash ^ 0x000C_4110_u64.rotate_left(40)
}

pub fn callout_keys(doc: &Document) -> Vec<u64> {
    let folds = |c: &Container| {
        c.first
            && matches!(
                c.kind,
                ContainerKind::Alert {
                    folded: Some(_),
                    ..
                }
            )
    };
    let heads = doc.blocks.iter();
    let heads = heads.filter(|b| b.containers.iter().any(folds));
    heads.map(callout_key).collect()
}

pub fn folds(blocks: &[Block], open: &rustc_hash::FxHashMap<u64, bool>) -> Vec<Option<usize>> {
    let mut heads = rustc_hash::FxHashMap::default();
    blocks
        .iter()
        .map(|b| {
            b.containers.iter().position(|c| {
                let ContainerKind::Alert {
                    folded: Some(init), ..
                } = c.kind
                else {
                    return false;
                };
                if c.first {
                    heads.insert(c.id, callout_key(b));
                }
                heads
                    .get(&c.id)
                    .is_some_and(|h| !open.get(h).copied().unwrap_or(!init))
            })
        })
        .collect()
}

pub fn fold_hidden(b: &Block, fold: Option<usize>) -> bool {
    fold.is_some_and(|k| b.containers.get(k).is_some_and(|c| !c.first))
}

fn heading_scale(level: u8) -> f32 {
    [2.0, 1.6, 1.3, 1.15, 1.0, 0.9][(level.clamp(1, 6) - 1) as usize]
}

pub(crate) fn color_rgba(c: Color32) -> [u8; 4] {
    c.to_srgba_unmultiplied()
}

fn dim(c: Color32, dark: bool) -> Color32 {
    let t = if dark {
        Color32::from_gray(40)
    } else {
        Color32::from_gray(255)
    };
    c.lerp_to_gamma(t, 0.45)
}

pub struct TextOpts {
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub color: Color32,
    pub width: f32,
    pub objects: bool,
    pub line: f32,
    pub first: f32,
}

pub fn line_factor(b: &Block, spacing: [f32; 3]) -> (f32, f32) {
    use iron_sheets_md::LineKind;
    let kind = match &b.kind {
        BlockKind::Heading { .. } => LineKind::Heading,
        BlockKind::Paragraph(_)
            if b.containers
                .iter()
                .any(|c| matches!(c.kind, ContainerKind::ListItem { .. })) =>
        {
            LineKind::List
        }
        BlockKind::Paragraph(_) => LineKind::Other,
        _ => return (1.0, 1.0),
    };
    (
        spacing[0],
        crate::theme::spacing_for(spacing, kind) / spacing[0],
    )
}

fn family(bold: bool, italic: bool) -> FontFamily {
    let f = families();
    match (bold, italic) {
        (false, false) => f.preview,
        (true, false) => f.preview_bold,
        (false, true) => f.preview_italic,
        (true, true) => f.preview_bold_italic,
    }
}

fn mono_family(style: &PreviewStyle, bold: bool, italic: bool) -> FontFamily {
    let f = families();
    match (bold, italic) {
        (false, false) => style.code_family.clone(),
        (true, false) => f.mono_bold,
        (false, true) => f.mono_italic,
        (true, true) => f.mono_bold_italic,
    }
}

fn ligature_family(bold: bool, italic: bool) -> FontFamily {
    let f = families();
    match (bold, italic) {
        (false, false) => f.ligature,
        (true, false) => f.ligature_bold,
        (false, true) => f.ligature_italic,
        (true, true) => f.ligature_bold_italic,
    }
}

pub fn layout_job(ctx: &Context, job: LayoutJob) -> Arc<Galley> {
    ctx.fonts_mut(|f| f.layout_job(job))
}

const ARROWS: [(&str, &str); 8] = [
    ("<=>", "⇔"),
    ("<->", "↔"),
    ("->", "→"),
    ("<-", "←"),
    ("=>", "⇒"),
    ("<=", "≤"),
    (">=", "≥"),
    ("!=", "≠"),
];

const LIGATURE_OPS: [&str; 16] = [
    "<==>", "<-->", "<=>", "<->", "-->", "<--", "==>", "<==", "===", "!==", "->", "<-", "=>", "<=",
    ">=", "!=",
];

pub fn ligature_runs(text: &str) -> Vec<Range<usize>> {
    const OPS: &[u8] = b"-<>=!|~";
    let b = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hit = if OPS.contains(&b[i]) {
            LIGATURE_OPS.iter().find(|p| text[i..].starts_with(**p))
        } else {
            None
        };
        match hit {
            Some(p)
                if (i == 0 || !OPS.contains(&b[i - 1]))
                    && b.get(i + p.len()).is_none_or(|n| !OPS.contains(n)) =>
            {
                out.push(i..i + p.len());
                i += p.len();
            }
            _ => i += 1,
        }
    }
    out
}

pub fn arrows(text: &str) -> Vec<(Range<usize>, &'static str)> {
    const OPS: &[u8] = b"-<>=!|~";
    let b = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hit = if OPS.contains(&b[i]) {
            ARROWS.iter().find(|(p, _)| text[i..].starts_with(p))
        } else {
            None
        };
        match hit {
            Some((p, g))
                if (i == 0 || !OPS.contains(&b[i - 1]))
                    && b.get(i + p.len()).is_none_or(|n| !OPS.contains(n)) =>
            {
                out.push((i..i + p.len(), *g));
                i += p.len();
            }
            _ => i += 1,
        }
    }
    out
}

fn push(job: &mut LayoutJob, text: &str, fmt: TextFormat, chars: &mut usize) {
    if text.is_empty() {
        return;
    }
    *chars += text.chars().count();
    job.append(text, 0.0, fmt);
}

struct Out<'a> {
    job: &'a mut LayoutJob,
    chars: &'a mut usize,
    slots: &'a mut Vec<Slot>,
}

impl Out<'_> {
    fn text(&mut self, text: &str, fmt: &TextFormat) {
        push(self.job, text, fmt.clone(), self.chars);
    }
}

fn push_seg(
    env: &Env,
    out: &mut Out,
    text: &str,
    fmt: &TextFormat,
    sp: &Span,
    o: &TextOpts,
    ligatures: PreviewLigatureMode,
) {
    if sp.style.contains(Style::CODE) || sp.style.contains(Style::KBD) {
        append_code(
            out.job,
            text,
            fmt,
            env.style.split_code && fmt.font_id.family != FontFamily::Monospace,
        );
        *out.chars += text.chars().count();
    } else if sp.link.is_none() && !sp.style.contains(Style::DIM) {
        match ligatures {
            PreviewLigatureMode::Off => {
                if env.style.split_prose {
                    append_code(out.job, text, fmt, true);
                    *out.chars += text.chars().count();
                } else {
                    out.text(text, fmt);
                }
            }
            PreviewLigatureMode::Native => out.text(text, fmt),
            PreviewLigatureMode::LilexRuns => {
                let runs = ligature_runs(text);
                if runs.is_empty() {
                    out.text(text, fmt);
                } else {
                    let bold = o.bold || sp.style.contains(Style::BOLD);
                    let italic = o.italic || sp.style.contains(Style::ITALIC);
                    let mut lig_fmt = fmt.clone();
                    lig_fmt.font_id.family = ligature_family(bold, italic);
                    lig_fmt.italics &= !italic;
                    let mut at = 0;
                    for r in runs {
                        out.text(&text[at..r.start], fmt);
                        out.text(&text[r.clone()], &lig_fmt);
                        at = r.end;
                    }
                    out.text(&text[at..], fmt);
                }
            }
            PreviewLigatureMode::Unicode => {
                let mut at = 0;
                for (r, g) in arrows(text) {
                    out.text(&text[at..r.start], fmt);
                    out.slots.push(Slot::typed(*out.chars, &text[r.clone()]));
                    out.text(g, fmt);
                    at = r.end;
                }
                out.text(&text[at..], fmt);
            }
        }
    } else if env.style.ligatures == PreviewLigatureMode::Native || env.style.split_prose {
        append_code(out.job, text, fmt, true);
        *out.chars += text.chars().count();
    } else {
        out.text(text, fmt);
    }
}

pub(crate) fn append_code(job: &mut LayoutJob, text: &str, fmt: &TextFormat, literal: bool) {
    if !literal {
        return job.append(text, 0.0, fmt.clone());
    }
    let mut at = 0;
    for p in crate::editor::highlight::split_points(text, 0..text.len())
        .into_iter()
        .chain([text.len()])
    {
        let start = job.text.len();
        job.text.push_str(&text[at..p]);
        job.sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            wrap_indent: 0.0,
            byte_range: egui::text::ByteIndex(start)..egui::text::ByteIndex(job.text.len()),
            format: fmt.clone(),
        });
        at = p;
    }
}

fn span_format(env: &Env, style: Style, o: &TextOpts, link: Option<bool>) -> TextFormat {
    let st = env.style;
    let bold = o.bold || style.contains(Style::BOLD);
    let italic = o.italic || style.contains(Style::ITALIC);
    let mut size = o.size;
    let mut color = o.color;
    let mut f = TextFormat {
        font_id: FontId::new(size, family(bold, italic)),
        color,
        valign: Align::Center,
        ..Default::default()
    };
    if style.contains(Style::CODE) {
        size = o.size * 0.9;
        color = if st.dark {
            Color32::from_rgb(235, 150, 165)
        } else {
            Color32::from_rgb(0x8c, 0x38, 0x52)
        };
        f.font_id = FontId::new(size, mono_family(st, bold, italic));
        f.background = st.code_bg;
        f.expand_bg = 1.0;
    }
    if style.contains(Style::KBD) {
        size = o.size * 0.88;
        f.font_id = FontId::new(size, mono_family(st, bold, false));
    }
    if style.contains(Style::HIGHLIGHT) {
        f.background = if st.dark {
            Color32::from_rgb(110, 95, 20)
        } else {
            Color32::from_rgb(246, 234, 178)
        };
    }
    if style.contains(Style::TAG) {
        color = st.link;
        f.background = if st.dark {
            Color32::from_rgb(40, 55, 80)
        } else {
            Color32::from_rgb(225, 235, 250)
        };
    }
    if style.contains(Style::DIM) {
        color = dim(color, st.dark);
    }
    if style.contains(Style::SMALL) {
        size *= 0.85;
        f.font_id = FontId::new(size, f.font_id.family.clone());
    }
    if style.contains(Style::SUP) || style.contains(Style::SUB) {
        size *= 0.75;
        f.font_id = FontId::new(size, f.font_id.family.clone());
        f.valign = if style.contains(Style::SUP) {
            Align::Min
        } else {
            Align::Max
        };
    }
    if style.contains(Style::STRIKE) {
        f.strikethrough = Stroke::new(1.0, color);
    }
    if style.contains(Style::UNDERLINE) {
        f.underline = Stroke::new(1.0, color);
    }
    f.italics = italic && !crate::theme::has_italic_face(style.contains(Style::CODE));
    if let Some(unresolved) = link {
        color = if unresolved {
            missing_color(st)
        } else {
            st.link
        };
        f.underline = Stroke::new(1.0, color);
    }
    f.color = color;
    f
}

fn probe(env: &Env, size: f32) -> (f32, f32) {
    let job = LayoutJob::single_section(
        "x".into(),
        TextFormat::simple(FontId::new(size, family(false, false)), Color32::WHITE),
    );
    let g = layout_job(env.ctx, job);
    match g.rows.first() {
        Some(r) => (
            r.size.y,
            r.glyphs.first().map_or(r.size.y * 0.8, |gl| gl.pos.y),
        ),
        None => (size * 1.2, size),
    }
}

fn push_gap(
    job: &mut LayoutJob,
    env: &Env,
    o: &TextOpts,
    w: f32,
    h: f32,
    b: f32,
    chars: &mut usize,
) -> (f32, f32) {
    let (l, a) = probe(env, o.size);
    let rh = l.max(l + 2.0 * (b - a)).max(2.0 * (h - b) + 2.0 * a - l);
    let ratio = env.nbsp_ratio.max(0.05);
    let fmt = TextFormat {
        font_id: FontId::new((w / ratio).max(0.5), family(false, false)),
        color: Color32::TRANSPARENT,
        line_height: Some(rh),
        valign: Align::Center,
        ..Default::default()
    };
    job.append(&NBSP.to_string(), 0.0, fmt);
    *chars += 1;
    (l, a)
}

fn resolve_image(env: &mut Env, src: &str, wiki: bool, pending: &mut bool) -> Option<PathBuf> {
    let made = env.images.created(src.trim()).filter(|_| wiki);
    let p = resolve_image_with(env.index.try_read().as_deref(), made, env.note, src, wiki)?;
    if wiki {
        return Some(p);
    }
    let other = env
        .index
        .try_read()
        .and_then(|ix| image_by_name(&ix, env.note, &p, src));
    let Some(other) = other else {
        return Some(p);
    };
    match env.embeds.stamp_of(&p, env.open, env.ctx) {
        Some(0) => Some(other),
        Some(_) => Some(p),
        None => {
            *pending = true;
            Some(p)
        }
    }
}

pub(crate) fn image_by_name(ix: &Index, note: &Path, path: &Path, src: &str) -> Option<PathBuf> {
    if ix.has_file(path) {
        return None;
    }
    let dec = percent_decode(src.trim().trim_start_matches('<').trim_end_matches('>'));
    ix.resolve_file(&dec, Some(note)).filter(|p| p != path)
}

pub(crate) fn resolve_image_with(
    ix: Option<&Index>,
    made: Option<&Path>,
    note: &Path,
    src: &str,
    wiki: bool,
) -> Option<PathBuf> {
    let s = src.trim();
    if s.starts_with("http://") || s.starts_with("https://") || s.starts_with("data:") {
        return None;
    }
    if wiki {
        if let Some(p) = ix.and_then(|ix| ix.resolve_file(s, Some(note))) {
            return Some(p);
        }
        if let Some(p) = made {
            return Some(p.to_path_buf());
        }
    }
    let dec = percent_decode(s.trim_start_matches('<').trim_end_matches('>'));
    let base = note.parent().unwrap_or_else(|| Path::new(""));
    Some(iron_sheets_core::index::lexical_join(base, &dec))
}

pub use iron_sheets_md::embed::percent_decode;

fn missing_color(st: &PreviewStyle) -> Color32 {
    st.text.gamma_multiply(0.5)
}

fn file_missing(env: &mut Env, path: &Path, pending: &mut bool) -> bool {
    let foreign = is_network(path) && !is_network(env.note);
    if foreign || !env.embeds.names_known() {
        return false;
    }
    let Some(known) = env.index.try_read().map(|ix| ix.has_file(path)) else {
        *pending = true;
        return false;
    };
    if known {
        return false;
    }
    let stamp = env.embeds.stamp_of(path, env.open, env.ctx);
    *pending |= stamp.is_none();
    stamp == Some(0)
}

fn url_missing(env: &mut Env, url: &str, pending: &mut bool) -> bool {
    let file = percent_decode(url.split('#').next().unwrap_or_default());
    if !local_url(url) || file.is_empty() {
        return false;
    }
    let base = env.note.parent().unwrap_or_else(|| Path::new(""));
    let path = iron_sheets_core::index::lexical_join(base, &file);
    file_missing(env, &path, pending)
        && !wiki_resolved(env, file.strip_suffix(".md").unwrap_or(&file), pending)
}

fn wiki_resolved(env: &Env, note: &str, pending: &mut bool) -> bool {
    if note.is_empty() || !env.embeds.names_known() {
        return true;
    }
    match env.index.try_read() {
        Some(ix) => ix.resolve_file(note, Some(env.note)).is_some(),
        None => {
            *pending = true;
            true
        }
    }
}

pub fn build_text(env: &mut Env, inl: &Inlines, o: &TextOpts, pending: &mut bool) -> TextBox {
    let ligatures = env.style.ligatures;
    build_text_with(env, inl, o, pending, ligatures)
}

fn build_text_with(
    env: &mut Env,
    inl: &Inlines,
    o: &TextOpts,
    pending: &mut bool,
    ligatures: PreviewLigatureMode,
) -> TextBox {
    let real_links = inl.links.len();
    let linked = virtual_links(env, inl);
    let inl = linked.as_ref().unwrap_or(inl);
    let mut job = LayoutJob::default();
    job.wrap.max_width = o.width;
    let mut chars = 0usize;
    let mut links: Vec<LinkSpan> = Vec::new();
    let mut slots: Vec<Slot> = Vec::new();
    let mut kbd_runs: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut objs: Vec<Range<usize>> = Vec::new();
    let end_obj = |objs: &mut Vec<Range<usize>>, at: usize| {
        if let Some(o) = objs.last_mut().filter(|o| o.end == usize::MAX) {
            o.end = at;
        }
    };
    let mut oi = 0usize;
    let text = inl.text.as_str();
    let mut spans: &[Span] = &inl.spans;
    let whole;
    if spans.is_empty() && !text.is_empty() {
        whole = [Span {
            range: 0..text.len() as u32,
            style: Style::EMPTY,
            link: None,
            color: None,
        }];
        spans = &whole;
    }
    for sp in spans {
        let (s, e) = (sp.range.start as usize, sp.range.end as usize);
        if e > text.len() || s > e {
            continue;
        }
        let link = sp.link.and_then(|i| inl.links.get(i as usize));
        let unresolved = match link.map(|l| &l.target) {
            Some(LinkTarget::Wiki { note, .. }) => !wiki_resolved(env, note, pending),
            Some(LinkTarget::Url(u)) => url_missing(env, u, pending),
            _ => false,
        };
        let abbr = link.filter(|l| l.target == LinkTarget::Abbr);
        let mut fmt = span_format(
            env,
            sp.style,
            o,
            link.filter(|_| abbr.is_none()).map(|_| unresolved),
        );
        if let Some([r, g, b]) = sp.color
            && (link.is_none() || abbr.is_some())
        {
            fmt.color = Color32::from_rgb(r, g, b);
        }
        if abbr.is_some() {
            fmt.underline = Stroke::new(1.0, fmt.color.gamma_multiply(0.5));
        }
        if sp.link.is_some_and(|i| i as usize >= real_links) {
            fmt.color = env.style.vlink;
            fmt.underline.color = env.style.vlink;
        }
        let (start_chars, start_bytes) = (chars, job.text.len());
        let mut pos = s;
        while pos < e {
            end_obj(&mut objs, chars);
            while oi < inl.objects.len() && (inl.objects[oi].at as usize) < pos {
                oi += 1;
            }
            let obj = inl
                .objects
                .get(oi)
                .filter(|ob| (ob.at as usize) < e && o.objects);
            let seg_end = obj.map_or(e, |ob| ob.at as usize);
            if seg_end > pos {
                let soft_space = sp.style.contains(Style::SOFT_BREAK) && !env.style.soft_breaks;
                if soft_space {
                    slots.push(Slot::typed(chars, "\n"));
                }
                let seg = if soft_space { " " } else { &text[pos..seg_end] };
                push_seg(
                    env,
                    &mut Out {
                        job: &mut job,
                        chars: &mut chars,
                        slots: &mut slots,
                    },
                    seg,
                    &fmt,
                    sp,
                    o,
                    ligatures,
                );
            }
            let Some(ob) = obj else { break };
            pos = ob.at as usize + OBJ.len_utf8();
            oi += 1;
            objs.push(chars..usize::MAX);
            let mut out = Out {
                job: &mut job,
                chars: &mut chars,
                slots: &mut slots,
            };
            match &ob.kind {
                ObjectKind::Math { source } => push_math(
                    env,
                    &mut out,
                    &mut links,
                    (ob, oi),
                    source,
                    &fmt,
                    o,
                    pending,
                    &|s: &str| {
                        (1..)
                            .zip(&inl.objects)
                            .filter(|&(k, x)| {
                                k != oi
                                    && matches!(&x.kind, ObjectKind::Math { source } if source == s)
                            })
                            .map(|(k, _)| math_slot(env, k))
                            .collect()
                    },
                ),
                ObjectKind::Image {
                    src,
                    alt,
                    wiki,
                    size,
                    ..
                } => {
                    let local = match env.images.remote_look(src, env.note) {
                        Some(RemoteLook::Image(p)) => Some(p),
                        Some(look) => {
                            push_remote(env, &mut out, &mut links, (src, alt), look, &fmt);
                            continue;
                        }
                        None => resolve_image(env, src, *wiki, pending),
                    };
                    #[cfg(feature = "excalidraw")]
                    let is_exc = local.as_ref().is_some_and(|p| {
                        FileKind::from_path(p) == FileKind::Excalidraw
                            && env.embeds.stamp_of(p, env.open, env.ctx) != Some(0)
                    });
                    #[cfg(feature = "excalidraw")]
                    if is_exc && let Some(target_path) = local {
                        push_excalidraw(
                            env,
                            &mut out,
                            &mut links,
                            ob,
                            target_path,
                            src,
                            alt,
                            &fmt,
                            o,
                            pending,
                        );
                        continue;
                    }
                    push_image(
                        env,
                        &mut out,
                        &mut links,
                        ob,
                        (local, *size),
                        src,
                        alt,
                        &fmt,
                        o,
                        pending,
                    );
                }
            }
        }
        end_obj(&mut objs, chars);
        if sp.style.contains(Style::KBD) && chars > start_chars {
            kbd_runs.push((start_bytes..job.text.len(), start_chars..chars));
        }
        if let Some(l) = link {
            if chars > start_chars {
                links.push(match abbr {
                    Some(a) => LinkSpan {
                        chars: start_chars..chars,
                        action: LinkAction::Tip,
                        tip: a.title.clone().unwrap_or_default(),
                    },
                    None => LinkSpan {
                        chars: start_chars..chars,
                        action: LinkAction::Target(l.target.clone()),
                        tip: link_tip(&l.target, unresolved),
                    },
                });
            }
        }
    }
    if job.text.is_empty() {
        job.append(
            " ",
            0.0,
            TextFormat::simple(FontId::new(o.size, family(o.bold, o.italic)), o.color),
        );
    }
    for (b, _) in &kbd_runs {
        for sec in job
            .sections
            .iter_mut()
            .filter(|sec| sec.byte_range.start.0 == b.start || sec.byte_range.start.0 == b.end)
        {
            sec.leading_space = KBD_LEAD;
        }
    }
    let st = env.style;
    let (fill, border) = (
        if st.dark {
            Color32::from_gray(60)
        } else {
            Color32::from_gray(240)
        },
        st.rule,
    );
    let runs: Vec<_> = kbd_runs
        .into_iter()
        .map(|(_, c)| (c, fill, border))
        .collect();
    crate::theme::stretch_rows(env.ctx, &mut job.sections, o.line);
    job.first_row_min_height = crate::theme::first_row_height(env.ctx, &job.sections, o.first);
    let galley = layout_job(env.ctx, job);
    let kbds = kbd_boxes(&galley, &runs);
    TextBox {
        galley,
        links,
        slots,
        kbds,
        objs,
    }
}

fn virtual_links(env: &Env, inl: &Inlines) -> Option<Inlines> {
    let d = env.vlinks?;
    let whole = [Span {
        range: 0..inl.text.len() as u32,
        style: Style::EMPTY,
        link: None,
        color: None,
    }];
    let spans: &[Span] = if inl.spans.is_empty() {
        &whole
    } else {
        &inl.spans
    };
    let skip: Vec<Range<usize>> = spans
        .iter()
        .filter(|sp| {
            sp.link.is_some()
                || [Style::CODE, Style::TAG, Style::KBD]
                    .iter()
                    .any(|k| sp.style.contains(*k))
        })
        .map(|sp| sp.range.start as usize..sp.range.end as usize)
        .collect();
    let mut hits = Vec::new();
    d.find(&inl.text, &skip, env.note, &mut hits);
    let base = inl.links.len();
    hits.truncate((u16::MAX as usize + 1).saturating_sub(base));
    if hits.is_empty() {
        return None;
    }
    let mut links = inl.links.clone();
    for h in &hits {
        let t = d.target(h.target)?;
        links.push(Link {
            target: LinkTarget::Wiki {
                note: t.note.clone(),
                heading: t.heading.clone(),
                block: None,
            },
            title: None,
        });
    }
    let mut out = Vec::with_capacity(spans.len() + hits.len() * 2);
    for sp in spans {
        let (s, e) = (sp.range.start, sp.range.end);
        let mut at = s;
        for (k, h) in hits.iter().enumerate() {
            let (a, b) = ((h.range.start as u32).max(s), (h.range.end as u32).min(e));
            if a >= b {
                continue;
            }
            if a > at {
                out.push(Span {
                    range: at..a,
                    ..sp.clone()
                });
            }
            out.push(Span {
                range: a..b,
                style: sp.style,
                link: Some((base + k) as u16),
                color: sp.color,
            });
            at = b;
        }
        if at < e || s == e {
            out.push(Span {
                range: at..e,
                ..sp.clone()
            });
        }
    }
    Some(Inlines {
        text: inl.text.clone(),
        spans: out,
        links,
        objects: inl.objects.clone(),
    })
}

fn link_tip(target: &LinkTarget, unresolved: bool) -> String {
    match target {
        LinkTarget::Url(u) if unresolved => format!("{u} (not found)"),
        LinkTarget::Url(u) => u.clone(),
        LinkTarget::Wiki { note, .. } => {
            let mut t = note.clone();
            if let Some(h) = target.fragment() {
                t.push('#');
                t.push_str(&h);
            }
            if unresolved {
                format!("{t} (not found)")
            } else {
                t
            }
        }
        LinkTarget::Footnote(f) => fill(tr("Footnote {name}"), &[("name", &f.clone())]),
        LinkTarget::Tag(t) => format!("#{t}"),
        LinkTarget::Abbr => String::new(),
    }
}

fn push_remote(
    env: &Env,
    out: &mut Out,
    links: &mut Vec<LinkSpan>,
    (url, alt): (&str, &str),
    look: RemoteLook,
    fmt: &TextFormat,
) {
    let mut f = fmt.clone();
    f.color = env.style.link;
    f.underline = Stroke::new(1.0, f.color);
    let a = *out.chars;
    push(out.job, &look.inline_text(url, alt), f, out.chars);
    links.push(LinkSpan {
        chars: a..*out.chars,
        tip: look.tip(url),
        action: LinkAction::Remote {
            url: url.to_string(),
            look,
        },
    });
}

fn push_alt_link(
    env: &Env,
    out: &mut Out,
    links: &mut Vec<LinkSpan>,
    (src, missing): (&str, bool),
    alt: &str,
    fmt: &TextFormat,
) {
    let mut f = fmt.clone();
    f.color = if missing {
        missing_color(env.style)
    } else {
        env.style.link
    };
    f.underline = Stroke::new(1.0, f.color);
    let a = *out.chars;
    push(
        out.job,
        if alt.is_empty() { src } else { alt },
        f,
        out.chars,
    );
    links.push(LinkSpan {
        chars: a..*out.chars,
        tip: link_tip(&LinkTarget::Url(src.to_string()), missing),
        action: LinkAction::Target(LinkTarget::Url(src.to_string())),
    });
}

#[allow(clippy::too_many_arguments)]
fn push_math(
    env: &Env,
    out: &mut Out,
    links: &mut Vec<LinkSpan>,
    (ob, nth): (&InlineObject, usize),
    source: &str,
    fmt: &TextFormat,
    o: &TextOpts,
    pending: &mut bool,
    copies: &dyn Fn(&str) -> Vec<u64>,
) {
    let pt = o.size * 0.75;
    let held = env.math.math_in_slot(
        math_slot(env, nth),
        source,
        false,
        pt,
        color_rgba(fmt.color),
        env.ppp * 4.0 / 3.0,
        copies,
    );
    *pending |= held.pending;
    match held.result {
        MathResult::Ready(bm) => {
            let (w, h, b) = (
                bm.size_pt[0] * 4.0 / 3.0,
                bm.size_pt[1] * 4.0 / 3.0,
                bm.baseline_pt * 4.0 / 3.0,
            );
            let at = *out.chars;
            let (l, a) = push_gap(out.job, env, o, w, h, b, out.chars);
            out.slots.push(Slot {
                ch: at,
                w,
                h,
                baseline: b,
                row_l: l,
                row_a: a,
                content: SlotContent::Math(bm, held.error),
                text: obj_text(&ob.kind),
            });
        }
        MathResult::Error(e) => {
            let mut f = fmt.clone();
            f.color = Color32::from_rgb(220, 70, 70);
            let a = *out.chars;
            push(out.job, source, f, out.chars);
            links.push(LinkSpan {
                chars: a..*out.chars,
                action: LinkAction::Tip,
                tip: e.to_string(),
            });
        }
        MathResult::Pending => {
            *pending = true;
            let (w, h) = math_pending_size(source, o.size);
            let at = *out.chars;
            let (l, a) = push_gap(out.job, env, o, w, h, h * 0.8, out.chars);
            out.slots.push(Slot {
                ch: at,
                w,
                h,
                baseline: h * 0.8,
                row_l: l,
                row_a: a,
                content: SlotContent::Image(PathBuf::new()),
                text: obj_text(&ob.kind),
            });
        }
        _ => {
            let mut f = span_format(env, Style::CODE, o, None);
            f.color = env.style.text;
            push(out.job, source, f, out.chars);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_image(
    env: &mut Env,
    out: &mut Out,
    links: &mut Vec<LinkSpan>,
    ob: &InlineObject,
    (local, want): (Option<PathBuf>, Option<ImageSize>),
    src: &str,
    alt: &str,
    fmt: &TextFormat,
    o: &TextOpts,
    pending: &mut bool,
) {
    let info = local.as_ref().map(|p| env.images.info(p));
    let missing = matches!(info, Some(ImgInfo::Failed(_)))
        && local
            .as_ref()
            .is_some_and(|p| file_missing(env, p, pending));
    match (local, info) {
        (Some(p), Some(ImgInfo::Known([iw, ih]))) => {
            let maxw = o.width.clamp(20.0, 900.0);
            let (w, h) = match want {
                Some(_) => image_size([iw, ih], want, maxw).into(),
                None => {
                    let k = (maxw / iw as f32).min(400.0 / ih as f32).min(1.0);
                    (iw as f32 * k, ih as f32 * k)
                }
            };
            let at = *out.chars;
            let (l, a) = probe(env, o.size);
            let b = (h - l) / 2.0 + a;
            push_gap(out.job, env, o, w, h, b, out.chars);
            out.slots.push(Slot {
                ch: at,
                w,
                h,
                baseline: b,
                row_l: l,
                row_a: a,
                content: SlotContent::Image(p),
                text: obj_text(&ob.kind),
            });
        }
        (Some(_), Some(ImgInfo::Unknown)) => {
            *pending = true;
            out.text(if alt.is_empty() { "image" } else { alt }, fmt);
        }
        _ => push_alt_link(env, out, links, (src, missing), alt, fmt),
    }
}

#[cfg(feature = "excalidraw")]
#[allow(clippy::too_many_arguments)]
fn push_excalidraw(
    env: &mut Env,
    out: &mut Out,
    links: &mut Vec<LinkSpan>,
    ob: &InlineObject,
    target_path: PathBuf,
    src: &str,
    alt: &str,
    fmt: &TextFormat,
    o: &TextOpts,
    pending: &mut bool,
) {
    use std::hash::BuildHasher;
    let Some(stamp) = env.embeds.stamp_of(&target_path, env.open, env.ctx) else {
        *pending = true;
        out.text(if alt.is_empty() { "drawing" } else { alt }, fmt);
        return;
    };
    let (dark, ppp, bucket) = (env.style.dark, env.ppp, 320.0_f32);
    let kh = rustc_hash::FxBuildHasher.hash_one((
        &target_path,
        stamp,
        dark,
        bucket as u32,
        ppp.to_bits(),
    ));
    let key = PathBuf::from(format!("excalidraw:{kh:x}"));
    let slot = rustc_hash::FxBuildHasher.hash_one((
        env.note,
        &target_path,
        *out.chars,
        !env.stack.is_empty(),
    ));
    let inline_source = env.open.get(&target_path).map(|d| d.text.clone());
    let m = env
        .images
        .excalidraw(&key, slot, false, || ExcalidrawEmbedJob {
            path: target_path.clone(),
            source: inline_source,
            dark,
            w_pts: bucket,
            ppp,
            px_w: None,
            index: env.index.clone(),
        });
    *pending |= m.pending;
    match m.info {
        ImgInfo::Known([iw, ih]) => {
            let maxw = o.width.clamp(20.0, 900.0);
            let k = (maxw / iw as f32).min(400.0 / ih as f32).min(1.0);
            let (w, h) = (iw as f32 * k, ih as f32 * k);
            let at = *out.chars;
            let (l, a) = probe(env, o.size);
            let b = (h - l) / 2.0 + a;
            push_gap(out.job, env, o, w, h, b, out.chars);
            out.slots.push(Slot {
                ch: at,
                w,
                h,
                baseline: b,
                row_l: l,
                row_a: a,
                content: SlotContent::Excalidraw {
                    tex_key: m.path,
                    target: target_path,
                },
                text: obj_text(&ob.kind),
            });
        }
        ImgInfo::Unknown => {
            *pending = true;
            out.text(if alt.is_empty() { "drawing" } else { alt }, fmt);
        }
        ImgInfo::Failed(_) => push_alt_link(env, out, links, (src, false), alt, fmt),
    }
}

fn code_font(env: &Env, len: usize) -> (FontFamily, bool) {
    (
        env.style.code_family.clone(),
        env.style.split_code && len <= SPLIT_MAX,
    )
}

const SPLIT_MAX: usize = 8 * 1024;

fn mono_galley(env: &Env, text: &str, size: f32, color: Color32, width: f32) -> Arc<Galley> {
    layout_job(env.ctx, mono_job(env, text, size, color, width))
}

fn mono_job(env: &Env, text: &str, size: f32, color: Color32, width: f32) -> LayoutJob {
    let text = if text.is_empty() { " " } else { text };
    let mut job = LayoutJob::default();
    let (family, lit) = code_font(env, text.len());
    append_code(
        &mut job,
        text,
        &TextFormat {
            font_id: FontId::new(size, family),
            color,
            ..Default::default()
        },
        lit,
    );
    job.wrap.max_width = width;
    job
}

fn held_err(env: &Env, full: Arc<str>, w: f32) -> HeldErr {
    let first = full.lines().next().unwrap_or_default();
    let mut job = LayoutJob::simple_singleline(
        format!("! {first}"),
        FontId::new(env.style.body_size * 0.85, families().preview),
        ERROR_RED,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(w);
    let line = layout_job(env.ctx, job);
    HeldErr { line, full }
}

fn plain_text(env: &mut Env, s: &str, o: &TextOpts) -> TextBox {
    let inl = Inlines {
        text: s.to_string(),
        spans: vec![],
        links: vec![],
        objects: vec![],
    };
    let mut p = false;
    build_text(env, &inl, o, &mut p)
}

pub fn layout_block(env: &mut Env, b: &Block, width: f32, fold: Option<usize>) -> BlockLayout {
    let st = env.style;
    let indent = total_indent(&b.containers, st.body_size);
    let w = (width - indent).max(60.0);
    let mut pending = false;
    let mut head_h = 0.0;
    let mut titles = Vec::new();
    if fold_hidden(b, fold) {
        return BlockLayout {
            height: 0.0,
            head_h,
            indent,
            body_h: 0.0,
            first_line_h: 0.0,
            titles,
            body: Body::Rule,
            pending,
        };
    }
    for (k, c) in b
        .containers
        .iter()
        .enumerate()
        .take(fold.map_or(usize::MAX, |f| f + 1))
    {
        if let (
            true,
            ContainerKind::Alert {
                kind,
                title,
                folded,
            },
        ) = (c.first, &c.kind)
        {
            let col = match kind {
                AlertKind::Details => st.text,
                _ => alert_color(kind, st.dark),
            };
            let arrow = match folded {
                None => "",
                Some(_) if fold == Some(k) => "\u{25B8} ",
                Some(_) => "\u{25BE} ",
            };
            let tb = plain_text(
                env,
                &format!(
                    "{arrow}{}",
                    iron_sheets_md::to_html::alert_title(kind, title.as_deref())
                ),
                &TextOpts {
                    size: st.body_size,
                    bold: true,
                    italic: false,
                    color: col,
                    width: w,
                    objects: false,
                    line: 1.0,
                    first: 1.0,
                },
            );
            head_h += tb.galley.size().y + 4.0;
            titles.push((k, tb.galley, col));
        }
    }
    let size = st.body_size;
    let base = TextOpts {
        size,
        bold: false,
        italic: false,
        color: st.text,
        width: w,
        objects: true,
        line: 1.0,
        first: 1.0,
    };
    if fold.is_some() {
        return BlockLayout {
            height: head_h,
            head_h,
            indent,
            body_h: 0.0,
            first_line_h: 0.0,
            titles,
            body: Body::Text {
                tb: plain_text(env, "", &base),
                rule_below: false,
            },
            pending,
        };
    }
    let mut first_line_h = size * 1.3;
    let (body, body_h) = match &b.kind {
        BlockKind::Paragraph(inl) => {
            let o = TextOpts {
                line: line_factor(b, st.spacing).0,
                first: line_factor(b, st.spacing).1,
                ..base
            };
            let tb = build_text(env, inl, &o, &mut pending);
            first_line_h = tb.galley.rows.first().map_or(first_line_h, |r| r.size.y);
            let h = tb.size().y;
            (
                Body::Text {
                    tb,
                    rule_below: false,
                },
                h,
            )
        }
        BlockKind::Heading { level, content, .. } => {
            let o = TextOpts {
                size: size * heading_scale(*level),
                bold: true,
                color: st.heading,
                line: line_factor(b, st.spacing).0,
                first: line_factor(b, st.spacing).1,
                ..base
            };
            let tb = build_text(env, content, &o, &mut pending);
            first_line_h = tb.galley.rows.first().map_or(first_line_h, |r| r.size.y);
            let rule = *level <= 2;
            let h = tb.size().y + if rule { 8.0 } else { 0.0 };
            (
                Body::Text {
                    tb,
                    rule_below: rule,
                },
                h,
            )
        }
        BlockKind::Code { lang, text } if let Some(syntax) = env.mermaid.syntax(lang) => {
            let (body, h, err) = mermaid_body(env, env.note, (syntax, lang), text, w, &mut pending);
            if let Some(e) = err {
                let note = mermaid::failed_msg(syntax, &e);
                let o = TextOpts {
                    size: st.body_size * 0.9,
                    bold: false,
                    italic: false,
                    color: Color32::from_rgb(220, 70, 70),
                    width: w,
                    objects: false,
                    line: 1.0,
                    first: 1.0,
                };
                let g = plain_text(env, &note, &o).galley;
                head_h += g.size().y + 4.0;
                titles.push((usize::MAX, g, o.color));
            }
            (body, h)
        }
        BlockKind::Code { lang, text } => highlighted(env, lang, text, w, &mut pending),
        BlockKind::Typst { source } => highlighted(env, "typst", source, w, &mut pending),
        BlockKind::Html { text } => match iron_sheets_md::remote_embed(text) {
            Some(e) => remote_body(env, &e, w, &base),
            None => code_body(
                env,
                text,
                "html",
                dim(st.text, st.dark),
                w,
                None,
                &mut pending,
            ),
        },
        BlockKind::FrontMatter { text } => code_body(
            env,
            text,
            "front matter",
            dim(st.text, st.dark),
            w,
            None,
            &mut pending,
        ),
        BlockKind::Math { source } => {
            let pt = size * 0.75 * 1.2;
            let held = env.math.math_in_slot(
                math_slot(env, usize::MAX),
                source,
                true,
                pt,
                color_rgba(st.text),
                env.ppp * 4.0 / 3.0,
                &|s: &str| {
                    env.blocks
                        .iter()
                        .enumerate()
                        .filter(|&(j, x)| {
                            j != env.block_index
                                && matches!(&x.kind, BlockKind::Math { source } if source == s)
                        })
                        .map(|(j, _)| math_slot_at(env, j, usize::MAX))
                        .collect()
                },
            );
            pending |= held.pending;
            match held.result {
                MathResult::Ready(bm) => {
                    let (mw, mh) = (bm.size_pt[0] * 4.0 / 3.0, bm.size_pt[1] * 4.0 / 3.0);
                    let err = held.error.map(|full| held_err(env, full, w));
                    (
                        Body::Math {
                            bm,
                            w: mw,
                            h: mh,
                            err,
                        },
                        mh + 8.0,
                    )
                }
                MathResult::Error(e) => {
                    let o = TextOpts {
                        color: Color32::from_rgb(220, 70, 70),
                        ..base
                    };
                    let msg = mermaid::short(&e);
                    let long = source.len() > MATH_SOURCE_LIMIT;
                    let end = if long {
                        source
                            .match_indices('\n')
                            .nth(7)
                            .map_or(MATH_SOURCE_LIMIT, |(i, _)| i.min(MATH_SOURCE_LIMIT))
                    } else {
                        source.len()
                    };
                    let shown = &source[..source.floor_char_boundary(end)];
                    let more = if long { "\n…" } else { "" };
                    let text = format!("{shown}{more}\n{msg}");
                    let cut = (shown.len() + more.len()) as u32 + 1;
                    let spans = vec![
                        Span {
                            range: 0..cut,
                            style: Style::EMPTY,
                            link: None,
                            color: None,
                        },
                        Span {
                            range: cut..text.len() as u32,
                            style: Style::ITALIC,
                            link: None,
                            color: None,
                        },
                    ];
                    let mut p = false;
                    let mut tb = build_text_with(
                        env,
                        &Inlines {
                            text,
                            spans,
                            links: vec![],
                            objects: vec![],
                        },
                        &o,
                        &mut p,
                        PreviewLigatureMode::Off,
                    );
                    tb.links.push(LinkSpan {
                        chars: 0..shown.chars().count(),
                        action: LinkAction::Tip,
                        tip: e.to_string(),
                    });
                    let h = tb.size().y;
                    (
                        Body::Text {
                            tb,
                            rule_below: false,
                        },
                        h,
                    )
                }
                MathResult::Pending => {
                    pending = true;
                    let h = math_pending_height(source, size);
                    (
                        Body::Image {
                            path: PathBuf::new(),
                            size: Vec2::new(w.min(240.0), h),
                        },
                        h + 8.0,
                    )
                }
                _ => code_body(env, source, "math", st.text, w, None, &mut pending),
            }
        }
        BlockKind::Table {
            aligns,
            header,
            rows,
            spans,
        } => table_body(env, (aligns, header, rows, spans), &base, &mut pending),
        BlockKind::Rule => (Body::Rule, 10.0),
        BlockKind::Image {
            src,
            alt,
            wiki,
            size,
            ..
        } => image_block(
            env,
            b,
            ImageRef {
                src,
                alt,
                wiki: *wiki,
                size: *size,
            },
            w,
            &base,
            &mut pending,
        ),
        BlockKind::Embed { target } if is_image_name(target) => image_block(
            env,
            b,
            ImageRef {
                src: target,
                alt: target,
                wiki: true,
                size: None,
            },
            w,
            &base,
            &mut pending,
        ),
        BlockKind::Embed { target } => embed_body(env, b, target, w, &base, &mut pending),
    };
    let mut body = body;
    let k = match b.align {
        iron_sheets_md::Align::Center => 0.5,
        iron_sheets_md::Align::Right => 1.0,
        _ => 0.0,
    };
    if k > 0.0
        && let Body::Text { tb, .. } = &mut body
    {
        align_rows(tb, w, k, env.ppp);
    }
    let body_w = match &body {
        Body::Text { tb, .. } => tb.galley.size().x,
        Body::Image { size, .. } => size.x,
        Body::Math { w, .. } => *w,
        Body::Table(t) => t.total_w,
        Body::Code { text_w, .. } if k > 0.0 => text_w + 2.0 * CODE_PAD,
        _ => w,
    };
    let free = (w - body_w).max(0.0);
    let shift = match (b.align, &body) {
        (iron_sheets_md::Align::Left, _) => 0.0,
        (_, Body::Math { .. }) if k == 0.0 => free / 2.0,
        _ => free * k,
    };
    BlockLayout {
        height: head_h + body_h,
        head_h,
        indent: indent + shift,
        body_h,
        first_line_h,
        titles,
        body,
        pending,
    }
}

fn align_rows(tb: &mut TextBox, w: f32, k: f32, ppp: f32) {
    if !w.is_finite() {
        return;
    }
    let g = Arc::make_mut(&mut tb.galley);
    let mut moved = Vec::with_capacity(g.rows.len());
    for r in &mut g.rows {
        let dx = (((w - r.row.size.x) * k).max(0.0) * ppp).round() / ppp;
        r.pos.x += dx;
        moved.push((r.rect().y_range(), dx));
    }
    let most = moved.iter().map(|m| m.1).fold(0.0, f32::max);
    g.rect.max.x = g.rect.max.x.max(w);
    g.mesh_bounds.max.x += most;
    for kb in &mut tb.kbds {
        let y = kb.rect.center().y;
        if let Some((_, dx)) = moved.iter().find(|(r, _)| r.contains(y)) {
            kb.rect = kb.rect.translate(vec2(*dx, 0.0));
        }
    }
}

pub(crate) fn math_pending_height(source: &str, size: f32) -> f32 {
    const TALL: [&str; 10] = [
        "sum", "int", "frac", "/", "lim", "prod", "mat", "binom", "root", "cases",
    ];
    let lines = source
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count()
        .max(1) as f32;
    let em = if TALL.iter().any(|t| source.contains(t)) {
        3.8
    } else {
        1.8
    };
    lines * em * size
}

fn math_pending_size(source: &str, size: f32) -> (f32, f32) {
    let chars = source.chars().filter(|c| !c.is_whitespace()).count() as f32;
    ((chars * 0.5).max(1.0) * size, size * 1.125)
}

fn mermaid_body(
    env: &mut Env,
    note_path: &Path,
    (syntax, lang): (mermaid::Syntax, &str),
    src: &str,
    w: f32,
    pending: &mut bool,
) -> (Body, f32, Option<String>) {
    use std::hash::BuildHasher;
    let (dark, ppp) = (env.style.dark, env.ppp);
    let scale = mermaid::scale(env.style.body_size);
    let slot =
        rustc_hash::FxBuildHasher.hash_one((note_path, env.mermaid_ordinal, !env.stack.is_empty()));
    let m = env.images.diagram(
        slot,
        env.mermaid_hold,
        (syntax, src),
        (note_path, env.index),
        (dark, w, ppp, scale),
    );
    let bar_state = env.images.bar(slot, &m.path);
    *pending |= m.pending;
    match m.info {
        ImgInfo::Known(dims) => {
            let size = mermaid::shown_size(dims, w, scale);
            let (mut texts, mut shapes, mut h) = (Vec::new(), Vec::new(), size.y);
            let (mut nodes, mut edges, mut label_edges) = (Vec::new(), Vec::new(), Vec::new());
            let mut bar = 0.0;
            let held = m
                .err
                .map(|e| held_err(env, mermaid::failed_msg(syntax, &e).into(), w));
            let mut note = None;
            let (mut spots, mut dx) = (Vec::new(), 0.0);
            if let Some(t) = env.images.slot_texts(slot, &m.path) {
                note = mermaid::incomplete_msg(&t);
                nodes = t.labels.iter().map(|l| l.node.clone()).collect();
                let sc = size.x / t.size[0].max(1.0);
                let lines = match syntax {
                    mermaid::Syntax::D2 => t.edges.iter().map(|e| e.at.clone()).collect(),
                    mermaid::Syntax::Mermaid => {
                        diagram::edge_lines(src, t.edges.iter().map(|e| (&*e.from, &*e.to)))
                    }
                };
                label_edges = t
                    .labels
                    .iter()
                    .map(|l| l.line.or_else(|| Some(lines.get(l.edge?)?.as_ref()?.0)))
                    .collect();
                edges = t
                    .edges
                    .iter()
                    .zip(lines)
                    .filter_map(|(e, l)| {
                        let (line, span) = l?;
                        Some(DiagramEdge {
                            points: e.points.iter().map(|p| pos2(p.x * sc, p.y * sc)).collect(),
                            line,
                            span,
                        })
                    })
                    .collect();
                texts = diagram::label_boxes(env.ctx, &t, sc)
                    .into_iter()
                    .map(|(p, tb)| (p.to_vec2(), tb))
                    .collect();
                shapes = diagram::label_shapes(&t, sc);
                spots = diagram::scaled_spots(&t, sc);
                if t.center {
                    dx = ((w - size.x) / 2.0).max(0.0);
                }
                if bar_state.is_some() {
                    bar = env.style.body_size * BOARD_BAR;
                    let d = vec2(0.0, bar);
                    texts.iter_mut().for_each(|(p, _)| *p += d);
                    shapes.iter_mut().for_each(|(r, _)| *r = r.translate(d));
                    edges
                        .iter_mut()
                        .for_each(|e| e.points.iter_mut().for_each(|p| *p += d));
                    spots.iter_mut().for_each(|s| {
                        s.rect = s.rect.translate(d);
                        s.route.iter_mut().for_each(|p| *p += d);
                    });
                    h += bar;
                }
            }
            let err = note.map(|note| {
                let f = FontId::new(env.style.body_size * 0.9, families().preview);
                let mut job = LayoutJob::single_section(
                    note,
                    TextFormat {
                        font_id: f,
                        color: Color32::from_rgb(220, 70, 70),
                        ..Default::default()
                    },
                );
                job.wrap.max_width = w;
                let g = layout_job(env.ctx, job);
                h += g.size().y + 4.0;
                g
            });
            let missing = env.images.missing(slot, note_path);
            let asks: Vec<TextBox> = missing
                .into_iter()
                .map(|(url, look)| {
                    let tb = remote_line(env, url, look, w);
                    h += tb.size().y + 4.0;
                    tb
                })
                .collect();
            let key = env
                .images
                .slot_key(slot)
                .map(Path::to_path_buf)
                .unwrap_or_default();
            (
                Body::Diagram(Box::new(DiagramBody {
                    path: m.path,
                    slot,
                    key,
                    size,
                    texts,
                    nodes,
                    label_edges,
                    shapes,
                    edges,
                    spots,
                    err,
                    held,
                    asks,
                    bar,
                    dx,
                    stamp: env.images.stamp(slot),
                })),
                h,
                None,
            )
        }
        ImgInfo::Unknown => {
            *pending = true;
            (
                Body::Image {
                    path: m.path,
                    size: Vec2::new(w.min(200.0), 80.0),
                },
                80.0,
                None,
            )
        }
        ImgInfo::Failed(e) => {
            let (body, h) = code_body(env, src, lang, env.style.text, w, None, pending);
            (body, h, Some(e))
        }
    }
}

fn d2_body(
    env: &mut Env,
    b: &Block,
    file: &Path,
    w: f32,
    base: &TextOpts,
    pending: &mut bool,
) -> (Body, f32) {
    use std::hash::BuildHasher;
    if env.stack.is_empty() {
        env.embeds.register(b, Some(file), env.open, env.ctx);
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let link = Some(LinkTarget::Url(file.to_string_lossy().into_owned()));
    let d = match env.embeds.doc(file, env.open, env.ctx) {
        Lookup::Ready(d) => d,
        Lookup::Missing => return embed_row(env, &format!("\u{BB} {name}"), link, base),
        Lookup::Waiting => {
            *pending = true;
            let label = fill(tr("» {target} (loading)"), &[("target", &name)]);
            return embed_row(env, &label, link, base);
        }
    };
    let Some(BlockKind::Code { lang, text }) = d.blocks.first().map(|b| &b.kind) else {
        return embed_row(env, &format!("\u{BB} {name}"), link, base);
    };
    let Some(syntax) = env.mermaid.syntax(lang) else {
        return highlighted(env, lang, text, w, pending);
    };
    let slot = rustc_hash::FxBuildHasher.hash_one((env.note, b.lines.start)) as u32 | 1 << 31;
    let ordinal = std::mem::replace(&mut env.mermaid_ordinal, slot);
    let (mut body, h, err) = mermaid_body(env, file, (syntax, lang), text, w, pending);
    env.mermaid_ordinal = ordinal;
    if let Body::Diagram(d) = &mut body {
        d.edges.clear();
        d.label_edges.fill(None);
        d.spots.iter_mut().for_each(|s| s.line = None);
    }
    match err {
        Some(e) => embed_row(
            env,
            &format!("\u{BB} {name}: {}", mermaid::failed_msg(syntax, &e)),
            link,
            base,
        ),
        None => (body, h),
    }
}

fn remote_line(env: &Env, url: String, look: RemoteLook, w: f32) -> TextBox {
    let mut job = LayoutJob::single_section(
        look.line_text(&url),
        TextFormat {
            font_id: FontId::new(env.style.body_size * 0.9, families().preview),
            color: env.style.link,
            ..Default::default()
        },
    );
    job.wrap.max_width = w;
    let galley = layout_job(env.ctx, job);
    let link = LinkSpan {
        chars: 0..galley.text().chars().count(),
        tip: look.tip(&url),
        action: LinkAction::Remote { url, look },
    };
    TextBox {
        galley,
        links: vec![link],
        slots: vec![],
        kbds: vec![],
        objs: vec![],
    }
}

fn highlighted(env: &mut Env, lang: &str, text: &str, w: f32, pending: &mut bool) -> (Body, f32) {
    let runs = match env.hl.get(lang, text) {
        CodeHl::Runs(r) => Some(r),
        CodeHl::Pending(prev) => {
            *pending = true;
            prev
        }
        CodeHl::Plain => None,
    };
    code_body(env, text, lang, env.style.text, w, runs.as_deref(), pending)
}

pub(crate) fn remote_size(e: &iron_sheets_md::RemoteEmbed, w: f32) -> Vec2 {
    let bw = e
        .width
        .map_or(w, |x| (x as f32).min(w))
        .max(120.0_f32.min(w));
    let h = match (e.width, e.height) {
        _ if e.tag == "audio" => 64.0,
        (Some(ew), Some(eh)) => bw * eh as f32 / ew as f32,
        (None, Some(eh)) => eh as f32,
        _ => bw * 9.0 / 16.0,
    };
    vec2(bw, h.clamp(64.0, 1200.0))
}

fn remote_body(
    env: &mut Env,
    e: &iron_sheets_md::RemoteEmbed,
    w: f32,
    base: &TextOpts,
) -> (Body, f32) {
    let st = env.style;
    let host = iron_sheets_md::url_host(&e.url);
    let size = remote_size(e, w);
    let label = fill(
        tr("{kind} from {host}, not loaded"),
        &[("kind", &e.tag), ("host", host)],
    );
    let o = TextOpts {
        color: dim(st.text, st.dark),
        width: (size.x - 16.0).max(40.0),
        objects: false,
        ..*base
    };
    let label = plain_text(env, &label, &o).galley;
    let after = (!e.after.is_empty()).then(|| {
        let c = dim(st.text, st.dark);
        mono_galley(env, &e.after, st.body_size * 0.9, c, w - 2.0 * CODE_PAD)
    });
    let h = size.y + after.as_ref().map_or(0.0, |g| g.size().y + 8.0);
    (
        Body::Remote(Box::new(RemoteBody {
            url: e.url.clone(),
            label,
            size,
            after,
        })),
        h,
    )
}

fn code_body(
    env: &mut Env,
    text: &str,
    lang: &str,
    color: Color32,
    _w: f32,
    runs: Option<&[CodeRun]>,
    pending: &mut bool,
) -> (Body, f32) {
    let size = env.style.body_size * 0.9;
    let text = text.trim_end_matches('\n');
    let job = match runs.filter(|r| !r.is_empty() && !text.is_empty()) {
        None => mono_job(env, text, size, color, f32::INFINITY),
        Some(runs) => {
            let (family, lit) = code_font(env, text.len());
            let font_id = FontId::new(size, family);
            let mut job = LayoutJob {
                wrap: egui::text::TextWrapping {
                    max_width: f32::INFINITY,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pos = 0;
            for r in runs {
                let (a, b) = (r.start as usize, (r.end as usize).min(text.len()));
                let Some(s) = text.get(a..b).filter(|_| a >= pos) else {
                    continue;
                };
                if let Some(gap) = text.get(pos..a).filter(|g| !g.is_empty()) {
                    append_code(
                        &mut job,
                        gap,
                        &TextFormat {
                            font_id: font_id.clone(),
                            color,
                            ..Default::default()
                        },
                        lit,
                    );
                }
                append_code(
                    &mut job,
                    s,
                    &TextFormat {
                        font_id: font_id.clone(),
                        color: env.style.code_color(r.class),
                        ..Default::default()
                    },
                    lit,
                );
                pos = b;
            }
            if let Some(rest) = text.get(pos..).filter(|g| !g.is_empty()) {
                append_code(
                    &mut job,
                    rest,
                    &TextFormat {
                        font_id,
                        color,
                        ..Default::default()
                    },
                    lit,
                );
            }
            job
        }
    };
    let (g, made) = if job.text.len() > KEEP_LINES_FROM {
        let made = code_lines(env, job, pending);
        (made.galley.clone(), Some(made))
    } else {
        (layout_job(env.ctx, job), None)
    };
    let h = g.size().y + 2.0 * CODE_PAD;
    let text_w = g.size().x;
    let literal_lines = if env.style.split_code && text.len() > SPLIT_MAX {
        std::iter::once(0)
            .chain(g.job.text.match_indices('\n').map(|(i, _)| i + 1))
            .collect()
    } else {
        Vec::new()
    };
    (
        Body::Code {
            galley: g,
            made,
            lang: lang.to_string(),
            text_w,
            literal_lines,
        },
        h,
    )
}

pub const KEEP_LINES_FROM: usize = 4 * 1024;

const LAYOUT_BUDGET: Duration = Duration::from_millis(6);
const WIPS: usize = 4;

fn code_lines(env: &mut Env, job: LayoutJob, pending: &mut bool) -> Arc<CodeLines> {
    let begun = Instant::now();
    let state = (env.cells.theme, env.ppp.to_bits());
    let key = egui::util::hash((state, &job));
    env.cells.codes.retain(|c| c.strong_count() > 0);
    let newest = env.cells.codes.iter().rev();
    let old: Vec<_> = newest.filter_map(Weak::upgrade).collect();
    if let Some(same) = old.iter().find(|c| c.key == Some(key)) {
        return same.clone();
    }
    let format = job.sections.first().map(|s| s.format.clone());
    let blank = LayoutJob::single_section("0".into(), format.unwrap_or_default());
    let blank = layout_job(env.ctx, blank);
    let at = env.cells.code_wip.iter().position(|w| w.key == key);
    let mut wip = match at {
        Some(i) => env.cells.code_wip.remove(i),
        None => CodeWip::new(key, &job, &blank),
    };
    let near = match env.stack.is_empty() {
        true => env.cells.near,
        false => Rangef::EVERYTHING,
    };
    let (n, h) = (wip.parts.len(), blank.size().y);
    let a = ((near.min / h).floor().max(0.0) as usize).min(n);
    let b = ((near.max / h).ceil().max(0.0) as usize).clamp(a, n);
    let outward = (0..n).flat_map(|d| [Some(b + d).filter(|i| *i < n), a.checked_sub(d + 1)]);
    let order = (a..b).chain(outward.flatten());
    let mut laid = Vec::new();
    for i in order.take_while(|_| near != Rangef::NOTHING) {
        if wip.done[i] {
            continue;
        }
        if !(a..b).contains(&i) && !laid.is_empty() && begun.elapsed() > LAYOUT_BUDGET {
            break;
        }
        let line = line_job(&job, wip.starts[i]);
        let k = egui::util::hash((state, &line));
        let kept = wip
            .lines
            .get(&k)
            .or_else(|| old.iter().find_map(|c| c.lines.get(&k)))
            .or_else(|| env.cells.code_wip.iter().find_map(|w| w.lines.get(&k)));
        let g = match kept {
            Some(g) => g.clone(),
            None => layout_job(env.ctx, line),
        };
        wip.lines.insert(k, g.clone());
        wip.parts[i] = g;
        wip.done[i] = true;
        wip.left -= 1;
        laid.push(i);
    }
    if wip.left == 0 {
        let made = Arc::new(CodeLines {
            key: Some(key),
            galley: Arc::new(Galley::concat(Arc::new(job), &wip.parts, env.ppp)),
            lines: wip.lines,
        });
        env.cells.codes.push(Arc::downgrade(&made));
        return made;
    }
    *pending = true;
    if near != Rangef::NOTHING {
        env.ctx.request_repaint();
    }
    let galley = match wip.galley.take() {
        Some(mut galley) => {
            put_lines(Arc::make_mut(&mut galley), &wip.parts, &laid);
            galley
        }
        None => Arc::new(Galley::concat(Arc::new(job), &wip.parts, env.ppp)),
    };
    wip.galley = Some(galley.clone());
    wip.kept = old;
    env.cells.code_wip.push(wip);
    if env.cells.code_wip.len() > WIPS {
        env.cells.code_wip.remove(0);
    }
    Arc::new(CodeLines {
        key: None,
        galley,
        lines: FxHashMap::default(),
    })
}

fn put_lines(whole: &mut Galley, parts: &[Arc<Galley>], laid: &[usize]) {
    for &i in laid {
        let Some((part, line)) = parts.get(i).and_then(|p| Some((p, p.rows.first()?))) else {
            continue;
        };
        let Some(row) = whole.rows.get_mut(i) else {
            continue;
        };
        row.row = line.row.clone();
        let at = row.pos.to_vec2();
        whole.mesh_bounds |= row.row.visuals.mesh_bounds.translate(at);
        whole.rect.max.x = whole.rect.max.x.max(at.x + row.row.size.x);
        whole.num_vertices += part.num_vertices;
        whole.num_indices += part.num_indices;
    }
}

fn line_job(job: &LayoutJob, (from, first): (usize, usize)) -> LayoutJob {
    let rest = job.text.get(from..).unwrap_or_default();
    let text = rest.split('\n').next().unwrap_or_default();
    let end = from + text.len();
    let at = |i: usize| egui::text::ByteIndex(i.clamp(from, end) - from);
    let touching = job.sections[first..]
        .iter()
        .take_while(|s| s.byte_range.start.0 <= end);
    LayoutJob {
        text: text.to_owned(),
        sections: touching
            .map(|s| egui::text::LayoutSection {
                byte_range: at(s.byte_range.start.0)..at(s.byte_range.end.0),
                ..s.clone()
            })
            .collect(),
        wrap: job.wrap,
        ..Default::default()
    }
}

fn blank_line(one: &Galley, chars: usize) -> Arc<Galley> {
    let mut g = one.clone();
    if let Some(placed) = g.rows.first_mut() {
        let row = Arc::make_mut(&mut placed.row);
        row.visuals = Default::default();
        let glyph = row.glyphs.first().copied();
        let step = glyph.map_or(0.0, |g| g.advance_width);
        row.glyphs = (0..chars)
            .filter_map(|i| glyph.map(|g| (i, g)))
            .map(|(i, mut g)| {
                g.pos.x += i as f32 * step;
                g
            })
            .collect();
        row.size.x = (chars as f32 * step).round_ui();
        g.rect.max.x = row.size.x;
    }
    g.mesh_bounds = Rect::NOTHING;
    (g.num_vertices, g.num_indices) = (0, 0);
    Arc::new(g)
}

fn hash_of(v: &impl std::hash::Hash) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    BuildHasherDefault::<DefaultHasher>::default().hash_one(v)
}

type TableRef<'a> = (
    &'a [iron_sheets_md::model::Align],
    &'a [Inlines],
    &'a [Vec<Inlines>],
    &'a [iron_sheets_md::CellSpan],
);

fn hold_table(env: &mut Env, job: u64, wip: TableWip) {
    env.cells.table_wip.push((job, wip));
    if env.cells.table_wip.len() > WIPS {
        env.cells.table_wip.remove(0);
    }
}

fn table_body(
    env: &mut Env,
    (aligns, header, rows, cell_spans): TableRef,
    base: &TextOpts,
    pending: &mut bool,
) -> (Body, f32) {
    let ncols = rows
        .iter()
        .map(std::vec::Vec::len)
        .chain([header.len(), aligns.len()])
        .max()
        .unwrap_or(0)
        .max(1);
    let empty = Inlines::default();
    let all: Vec<(&Inlines, bool)> = (0..=rows.len())
        .flat_map(|r| (0..ncols).map(move |c| (r, c)))
        .map(|(r, c)| {
            if r == 0 {
                (header.get(c).unwrap_or(&empty), true)
            } else {
                (rows[r - 1].get(c).unwrap_or(&empty), false)
            }
        })
        .collect();
    let mut spans = Vec::new();
    if !cell_spans.is_empty() {
        spans = vec![(1, 1); all.len()];
        for s in cell_spans {
            let (r, c) = (s.row as usize, s.col as usize);
            if r > rows.len() || c >= ncols || spans[r * ncols + c] == (0, 0) {
                continue;
            }
            let cs = (s.cols as usize).min(ncols - c);
            let rs = (s.rows as usize).min(rows.len() + 1 - r);
            for rr in r..r + rs {
                spans[rr * ncols + c..rr * ncols + c + cs].fill((0, 0));
            }
            spans[r * ncols + c] = (cs, rs);
        }
    }
    let span = |i: usize| spans.get(i).copied().unwrap_or((1, 1));
    let o_nowrap = |bold| TextOpts {
        width: f32::INFINITY,
        bold,
        size: base.size,
        ..*base
    };
    let state = {
        let first = (env.cells.state, env.note, env.ppp.to_bits(), base.color);
        let sizes = [base.size, base.line, base.first].map(f32::to_bits);
        hash_of(&(first, sizes, base.italic, base.objects))
    };
    let blank = hash_of(&(state, (&empty, false)));
    let block = env.blocks.get(env.block_index).map(|b| b.hash);
    let job = hash_of(&(state, block));
    let at = env.cells.table_wip.iter().position(|w| w.0 == job);
    let mut wip = at.map_or_else(TableWip::default, |i| env.cells.table_wip.remove(i).1);
    wip.cols.resize(ncols, 40.0);
    wip.rows_h.resize(rows.len() + 1, 0.0);
    let may_wait = !wip.shown && env.stack.is_empty() && env.cells.near != Rangef::EVERYTHING;
    let mut spent = Duration::ZERO;
    let old = env.cells.recent();
    for i in wip.keys.len()..all.len() {
        let (inl, bold) = all[i];
        let key = match bold {
            false if std::ptr::eq(inl, &empty) => blank,
            _ => hash_of(&(state, all[i])),
        };
        let (cs, _) = span(i);
        if cs == 0 {
            wip.keys.push(key);
            continue;
        }
        let known = wip.made.get(&key).map(|m| m.natural).or_else(|| {
            let m = old.iter().find_map(|t| t.get(&key))?;
            wip.made.insert(key, m.clone());
            Some(m.natural)
        });
        if known.is_none() && may_wait && spent > LAYOUT_BUDGET {
            break;
        }
        wip.keys.push(key);
        let natural = known.unwrap_or_else(|| {
            let begun = Instant::now();
            let mut waits = false;
            let tb = build_text(env, inl, &o_nowrap(bold), &mut waits);
            let natural = tb.size().x;
            if !waits && inl.objects.is_empty() {
                let (tb, width) = (Arc::new(tb), f32::INFINITY);
                wip.made.insert(key, Cell { natural, width, tb });
            }
            wip.waits |= waits;
            spent += begun.elapsed();
            natural
        });
        let w = natural + 2.0 * TABLE_PAD_X;
        if cs == 1 {
            wip.cols[i % ncols] = wip.cols[i % ncols].max(w);
        } else {
            wip.wide.push((i % ncols, cs, w));
        }
    }
    let mut cols = wip.cols.clone();
    for c in &mut cols {
        *c = c.min(TABLE_COL_CAP + 2.0 * TABLE_PAD_X).ceil();
    }
    for &(c, cs, w) in &wip.wide {
        let have: f32 = cols[c..c + cs].iter().sum();
        let cap = cs as f32 * (TABLE_COL_CAP + 2.0 * TABLE_PAD_X);
        cols[c + cs - 1] += (w.min(cap) - have).max(0.0).ceil();
    }
    if wip.keys.len() == all.len() {
        for i in wip.cells.len()..all.len() {
            let (inl, bold) = all[i];
            let (r, c) = (i / ncols, i % ncols);
            let (cs, rs) = span(i);
            let o = TextOpts {
                width: cols[c..(c + cs.max(1)).min(ncols)].iter().sum::<f32>() - 2.0 * TABLE_PAD_X,
                bold,
                ..*base
            };
            let key = wip.keys[i];
            let kept = wip
                .made
                .get(&key)
                .filter(|m| {
                    m.width == o.width || (m.width == f32::INFINITY && m.natural <= o.width)
                })
                .map(|m| m.tb.clone());
            if kept.is_none() && may_wait && spent > LAYOUT_BUDGET {
                break;
            }
            let tb = kept.unwrap_or_else(|| {
                let begun = Instant::now();
                let tb = Arc::new(build_text(env, inl, &o, &mut wip.waits));
                spent += begun.elapsed();
                if let Some(m) = wip.made.get_mut(&key) {
                    (m.width, m.tb) = (o.width, tb.clone());
                }
                tb
            });
            let h = tb.size().y + 2.0 * TABLE_PAD_Y;
            match rs {
                0 => {}
                1 => wip.rows_h[r] = wip.rows_h[r].max(h),
                _ => wip.tall.push((r, rs, h)),
            }
            wip.cells.push(tb);
        }
    }
    *pending |= wip.waits;
    let al: Vec<Align> = (0..ncols)
        .map(|c| {
            match aligns
                .get(c)
                .copied()
                .unwrap_or(iron_sheets_md::model::Align::None)
            {
                iron_sheets_md::model::Align::Center => Align::Center,
                iron_sheets_md::model::Align::Right => Align::Max,
                _ => Align::Min,
            }
        })
        .collect();
    let total_w: f32 = cols.iter().sum();
    if wip.cells.len() < all.len() {
        *pending = true;
        env.ctx.request_repaint();
        let line = build_text(env, &empty, &o_nowrap(false), pending);
        let mut rows_h = vec![line.size().y + 2.0 * TABLE_PAD_Y; rows.len() + 1];
        if header.is_empty() {
            rows_h[0] = 0.0;
        }
        wip.kept = old;
        hold_table(env, job, wip);
        let h = rows_h.iter().sum();
        let waiting = TableLayout {
            cols,
            rows_h,
            cells: Vec::new(),
            made: Default::default(),
            aligns: al,
            total_w,
            spans,
        };
        return (Body::Table(waiting), h);
    }
    let TableWip {
        made,
        cells,
        mut rows_h,
        tall,
        waits,
        ..
    } = wip;
    if waits && (at.is_some() || spent > LAYOUT_BUDGET / 2) {
        let shown = TableWip {
            shown: true,
            ..Default::default()
        };
        hold_table(env, job, shown);
    }
    if header.is_empty() {
        rows_h[0] = 0.0;
    }
    for (r, rs, h) in tall {
        let have: f32 = rows_h[r..r + rs].iter().sum();
        rows_h[r + rs - 1] += (h - have).max(0.0);
    }
    let h: f32 = rows_h.iter().sum();
    let made = Arc::new(made);
    env.cells.tables.push(Arc::downgrade(&made));
    (
        Body::Table(TableLayout {
            cols,
            rows_h,
            cells,
            made,
            aligns: al,
            total_w,
            spans,
        }),
        h,
    )
}

pub fn estimate(b: &Block, width: f32, size: f32, soft: bool) -> f32 {
    let w = (width - total_indent(&b.containers, size)).max(60.0);
    let text_h = |inl: &Inlines, sz: f32| {
        let per_line = (w / (sz * 0.5)).max(8.0);
        let soft_off = if soft {
            0
        } else {
            inl.spans
                .iter()
                .filter(|s| s.style.contains(Style::SOFT_BREAK))
                .count()
        };
        let lines = inl.text.matches('\n').count().saturating_sub(soft_off) + 1;
        ((inl.text.len() as f32 / per_line).ceil().max(lines as f32)) * sz * 1.25
    };
    let head: f32 = b
        .containers
        .iter()
        .filter(|c| c.first && matches!(c.kind, ContainerKind::Alert { .. }))
        .count() as f32
        * (size * 1.25 + 4.0);
    head + match &b.kind {
        BlockKind::Paragraph(i) => text_h(i, size),
        BlockKind::Heading { level, content, .. } => {
            text_h(content, size * heading_scale(*level)) + if *level <= 2 { 8.0 } else { 0.0 }
        }
        BlockKind::Html { text } if let Some(e) = iron_sheets_md::remote_embed(text) => {
            let after = e.after.lines().count() as f32;
            remote_size(&e, w).y
                + if after > 0.0 {
                    after * size * 0.9 * 1.25 + 8.0
                } else {
                    0.0
                }
        }
        BlockKind::Code { text, .. }
        | BlockKind::Html { text }
        | BlockKind::FrontMatter { text } => {
            (text.matches('\n').count() as f32 + 1.0) * size * 0.9 * 1.25 + 2.0 * CODE_PAD
        }
        BlockKind::Typst { source } | BlockKind::Math { source } => {
            (source.matches('\n').count() as f32 + 1.0) * size * 1.25 + 2.0 * CODE_PAD
        }
        BlockKind::Table { rows, .. } => {
            (rows.len() as f32 + 1.0) * (size * 1.25 + 2.0 * TABLE_PAD_Y)
        }
        BlockKind::Rule => 10.0,
        BlockKind::Image { .. } => 120.0,
        BlockKind::Embed { .. } => size * 3.0,
    }
}

pub fn gap(sp: Spacing, size: f32) -> f32 {
    match sp {
        Spacing::None => 0.0,
        Spacing::Tight => size * 0.2,
        Spacing::Normal => size * 0.7,
        Spacing::Loose => size * 1.1,
    }
}

fn is_image_name(s: &str) -> bool {
    let l = s.split('|').next().unwrap_or(s).to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
        .iter()
        .any(|e| l.ends_with(e))
}

#[cfg(feature = "excalidraw")]
fn excalidraw_body(
    env: &mut Env,
    b: &Block,
    target_path: PathBuf,
    want: Option<ImageSize>,
    w: f32,
    pending: &mut bool,
) -> (Body, f32) {
    use std::hash::BuildHasher;
    if env.stack.is_empty() {
        env.embeds
            .register(b, Some(&target_path), env.open, env.ctx);
    }
    let Some(stamp) = env.embeds.stamp_of(&target_path, env.open, env.ctx) else {
        *pending = true;
        let size = Vec2::new(w.min(320.0), 140.0);
        return (
            Body::Excalidraw(Box::new(ExcalidrawBody {
                target: target_path,
                path: PathBuf::new(),
                slot: 0,
                key: PathBuf::new(),
                size,
                err: None,
            })),
            size.y,
        );
    };
    let (dark, ppp, bucket) = (env.style.dark, env.ppp, mermaid::render_width(w));
    let key = PathBuf::from(format!(
        "excalidraw:{:x}",
        rustc_hash::FxBuildHasher.hash_one((
            &target_path,
            stamp,
            dark,
            bucket as u32,
            ppp.to_bits()
        ))
    ));
    let slot = rustc_hash::FxBuildHasher.hash_one((
        env.note,
        b.lines.start,
        &target_path,
        !env.stack.is_empty(),
    ));
    let inline_source = env.open.get(&target_path).map(|d| d.text.clone());
    let m = env
        .images
        .excalidraw(&key, slot, false, || ExcalidrawEmbedJob {
            path: target_path.clone(),
            source: inline_source,
            dark,
            w_pts: bucket,
            ppp,
            px_w: None,
            index: env.index.clone(),
        });
    *pending |= m.pending;
    let slot_key = env
        .images
        .slot_key(slot)
        .map_or_else(|| key.clone(), Path::to_path_buf);
    let err_galley = |msg: &str| {
        let f = FontId::new(env.style.body_size * 0.9, families().preview);
        let mut job = LayoutJob::single_section(
            fill(
                tr("Excalidraw drawing could not be rendered: {error}"),
                &[("error", &mermaid::short(msg))],
            ),
            TextFormat {
                font_id: f,
                color: Color32::from_rgb(220, 70, 70),
                ..Default::default()
            },
        );
        job.wrap.max_width = w;
        layout_job(env.ctx, job)
    };
    match m.info {
        ImgInfo::Known([iw, ih]) => {
            let size = image_size([iw, ih], want, w).max(Vec2::splat(1.0));
            let mut h = size.y;
            let err = m.err.map(|e| {
                let g = err_galley(&e);
                h += g.size().y + 4.0;
                g
            });
            (
                Body::Excalidraw(Box::new(ExcalidrawBody {
                    target: target_path,
                    path: m.path,
                    slot,
                    key: slot_key,
                    size,
                    err,
                })),
                h,
            )
        }
        ImgInfo::Unknown => {
            *pending = true;
            let size = Vec2::new(w.min(320.0), 140.0);
            (
                Body::Excalidraw(Box::new(ExcalidrawBody {
                    target: target_path,
                    path: m.path,
                    slot,
                    key: slot_key,
                    size,
                    err: None,
                })),
                size.y,
            )
        }
        ImgInfo::Failed(e) => {
            let g = err_galley(&e);
            let h = (g.size().y + 12.0).max(32.0);
            (
                Body::Excalidraw(Box::new(ExcalidrawBody {
                    target: target_path,
                    path: m.path,
                    slot,
                    key: slot_key,
                    size: Vec2::new(w.min(320.0), 0.0),
                    err: Some(g),
                })),
                h,
            )
        }
    }
}

#[cfg(feature = "pdf-view")]
fn pdf_body(
    env: &mut Env,
    b: &Block,
    target_path: PathBuf,
    frag: iron_sheets_core::links::PdfFragment,
    want: Option<ImageSize>,
    w: f32,
    pending: &mut bool,
) -> (Body, f32) {
    use std::hash::BuildHasher;
    let page_1based = frag.page.unwrap_or(1);
    let slot = rustc_hash::FxBuildHasher.hash_one((
        env.note,
        b.lines.start,
        &target_path,
        page_1based,
        !env.stack.is_empty(),
    ));
    let height_opt = frag
        .height
        .or_else(|| want.and_then(|s| s.height).map(|h| h as f32));
    let max_w = match want {
        Some(s) if height_opt.is_none() => width_px(s, w).map_or(w, |tw| w.min(tw)),
        _ => w,
    };
    let invert = env.pdf.embed_invert(&target_path);
    let err_galley = |msg: &str| {
        let f = FontId::new(env.style.body_size * 0.9, families().preview);
        let mut job = LayoutJob::single_section(
            msg.to_string(),
            TextFormat {
                font_id: f,
                color: Color32::from_rgb(220, 70, 70),
                ..Default::default()
            },
        );
        job.wrap.max_width = w;
        layout_job(env.ctx, job)
    };
    match env.pdf.request_embed(
        slot,
        &target_path,
        page_1based,
        height_opt,
        max_w,
        invert,
        env.ctx,
    ) {
        PdfEmbedStatus::Loading => {
            *pending = true;
            let size = crate::pdf::placeholder_size(height_opt, max_w);
            (
                Body::Pdf(Box::new(PdfBody {
                    path: target_path,
                    page_idx: page_1based.saturating_sub(1),
                    page_1based,
                    selection: frag.selection,
                    zoom_bucket: 0,
                    invert,
                    doc_gen: 0,
                    size,
                    texture: None,
                    err: None,
                    title: None,
                })),
                size.y,
            )
        }
        PdfEmbedStatus::Encrypted => {
            let g = err_galley(tr("Encrypted PDF"));
            let h = (g.size().y + 12.0).max(32.0);
            (
                Body::Pdf(Box::new(PdfBody {
                    path: target_path,
                    page_idx: page_1based.saturating_sub(1),
                    page_1based,
                    selection: frag.selection,
                    zoom_bucket: 0,
                    invert,
                    doc_gen: 0,
                    size: Vec2::new(max_w.min(320.0), 0.0),
                    texture: None,
                    err: Some(g),
                    title: None,
                })),
                h,
            )
        }
        PdfEmbedStatus::Failed(msg) => {
            let g = err_galley(&fill(tr("Cannot open PDF: {error}"), &[("error", &msg)]));
            let h = (g.size().y + 12.0).max(32.0);
            (
                Body::Pdf(Box::new(PdfBody {
                    path: target_path,
                    page_idx: page_1based.saturating_sub(1),
                    page_1based,
                    selection: frag.selection,
                    zoom_bucket: 0,
                    invert,
                    doc_gen: 0,
                    size: Vec2::new(max_w.min(320.0), 0.0),
                    texture: None,
                    err: Some(g),
                    title: None,
                })),
                h,
            )
        }
        PdfEmbedStatus::Ready {
            page_idx,
            page_count: _,
            size,
            zoom_bucket,
            invert,
            doc_gen,
            texture,
        } => {
            if texture.is_none() {
                *pending = true;
            }
            (
                Body::Pdf(Box::new(PdfBody {
                    path: target_path,
                    page_idx,
                    page_1based: page_idx + 1,
                    selection: frag.selection,
                    zoom_bucket,
                    invert,
                    doc_gen,
                    size,
                    texture,
                    err: None,
                    title: None,
                })),
                size.y,
            )
        }
    }
}

#[derive(Clone, Copy)]
struct ImageRef<'a> {
    src: &'a str,
    alt: &'a str,
    wiki: bool,
    size: Option<ImageSize>,
}

#[cfg_attr(not(feature = "excalidraw"), allow(unused_variables))]
fn image_block(
    env: &mut Env,
    b: &Block,
    img: ImageRef<'_>,
    w: f32,
    base: &TextOpts,
    pending: &mut bool,
) -> (Body, f32) {
    let (src, alt, wiki, want) = (img.src, img.alt, img.wiki, img.size);
    let st = env.style;
    let (path_src, frag_str) = match src.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (src, None),
    };
    let local = match env.images.remote_look(src, env.note) {
        Some(RemoteLook::Image(p)) => Some(p),
        Some(look) => {
            let size = super::remote::box_size(want, w);
            let (url, alt) = (src.to_string(), alt.to_string());
            return (
                Body::RemoteImage {
                    url,
                    alt,
                    size,
                    look,
                },
                size.y,
            );
        }
        None => resolve_image(env, path_src, wiki, pending)
            .or_else(|| resolve_image(env, src, wiki, pending)),
    };
    #[cfg(feature = "pdf-view")]
    if let Some(p) = local.as_ref().filter(|p| crate::pdf::is_embedded_pdf(p)) {
        let frag = frag_str
            .map(|f| iron_sheets_core::links::parse_pdf_fragment(&percent_decode(f)))
            .unwrap_or_default();
        return pdf_body(env, b, p.clone(), frag, want, w, pending);
    }
    #[cfg(not(feature = "pdf-view"))]
    let _ = frag_str;
    #[cfg(feature = "excalidraw")]
    if let Some(p) = local.as_ref().filter(|p| {
        FileKind::from_path(p) == FileKind::Excalidraw
            && env.embeds.stamp_of(p, env.open, env.ctx) != Some(0)
    }) {
        return excalidraw_body(env, b, p.clone(), want, w, pending);
    }
    if let Some(p) = local
        .as_ref()
        .filter(|p| FileKind::from_path(p) == FileKind::D2)
    {
        return d2_body(env, b, p, w, base, pending);
    }
    match local.as_ref().map(|p| (p, env.images.info(p))) {
        Some((p, ImgInfo::Known(dims))) => {
            let size = image_size(dims, want, w);
            (
                Body::Image {
                    path: p.clone(),
                    size,
                },
                size.y,
            )
        }
        Some((p, ImgInfo::Unknown)) => {
            *pending = true;
            (
                Body::Image {
                    path: p.clone(),
                    size: Vec2::new(w.min(200.0), 80.0),
                },
                80.0,
            )
        }
        found => {
            let missing = found.is_some_and(|(p, _)| file_missing(env, p, pending));
            let label = if alt.is_empty() { src } else { alt };
            let mut tb = plain_text(
                env,
                label,
                &TextOpts {
                    color: if missing { missing_color(st) } else { st.link },
                    ..*base
                },
            );
            tb.links.push(LinkSpan {
                chars: 0..label.chars().count(),
                action: LinkAction::Target(LinkTarget::Url(src.to_string())),
                tip: link_tip(&LinkTarget::Url(src.to_string()), missing),
            });
            let h = tb.size().y;
            (
                Body::Text {
                    tb,
                    rule_below: false,
                },
                h,
            )
        }
    }
}

fn width_px(s: ImageSize, column: f32) -> Option<f32> {
    match s.width {
        Width::Px(w) => Some(w as f32),
        Width::Percent(p) => Some(column * p as f32 / 100.0),
        Width::Auto => None,
    }
}

pub(crate) fn image_size([iw, ih]: [u32; 2], want: Option<ImageSize>, w: f32) -> Vec2 {
    let (iw, ih) = (iw.max(1) as f32, ih as f32);
    let height = want.and_then(|s| s.height).map(|h| h as f32);
    let (mut sw, mut sh) = match (want.and_then(|s| width_px(s, w)), height) {
        (Some(tw), Some(th)) => (tw, th),
        (Some(tw), None) => (tw, ih * tw / iw),
        (None, Some(th)) => (iw * th / ih.max(1.0), th),
        (None, None) => {
            let k = (w / iw).min(1.0);
            (iw * k, ih * k)
        }
    };
    if sw > w {
        sh *= w / sw;
        sw = w;
    }
    Vec2::new(sw, sh)
}

#[cfg(any(feature = "excalidraw", feature = "pdf-view"))]
pub(crate) fn wiki_size(alt: &str) -> Option<ImageSize> {
    iron_sheets_md::imgsize::parse(alt)
}

fn row_tb(env: &mut Env, label: &str, action: Option<LinkTarget>, base: &TextOpts) -> TextBox {
    let color = if action.is_some() {
        env.style.link
    } else {
        dim(env.style.text, env.style.dark)
    };
    let mut tb = plain_text(env, label, &TextOpts { color, ..*base });
    if let Some(a) = action {
        tb.links.push(LinkSpan {
            chars: 2..label.chars().count(),
            tip: label.chars().skip(2).collect(),
            action: LinkAction::Target(a),
        });
    }
    tb
}

fn embed_row(
    env: &mut Env,
    label: &str,
    action: Option<LinkTarget>,
    base: &TextOpts,
) -> (Body, f32) {
    let tb = row_tb(env, label, action, base);
    let h = tb.size().y;
    (
        Body::Text {
            tb,
            rule_below: false,
        },
        h,
    )
}

fn embed_body(
    env: &mut Env,
    b: &Block,
    target: &str,
    w: f32,
    base: &TextOpts,
    pending: &mut bool,
) -> (Body, f32) {
    let t = parse_target(target);
    let wiki = |t: &super::embed::Target| LinkTarget::Wiki {
        note: t.name.clone(),
        heading: if let Part::Heading(h) = &t.part {
            Some(h.clone())
        } else {
            None
        },
        block: if let Part::Block(b) = &t.part {
            Some(b.clone())
        } else {
            None
        },
    };
    let found = env.index.try_read().and_then(|ix| {
        let m = ix
            .resolve(&t.name, Some(env.note))
            .and_then(|id| ix.get(id))?;
        let k = FileKind::from_path(&m.path);
        matches!(k, FileKind::Markdown | FileKind::Excalidraw).then(|| (m.path.clone(), k))
    });
    let found = found.or_else(|| {
        let ix = env.index.try_read()?;
        let p = ix.resolve_file(&t.name, Some(env.note)).or_else(|| {
            ix.resolve(&t.name, Some(env.note))
                .and_then(|id| ix.get(id))
                .map(|m| m.path.clone())
        })?;
        env.embeds.shows_source(&p).then_some((p, FileKind::Typst))
    });
    let (near, waiting) = env.embeds.relative_first(
        env.note,
        &t.name,
        found.as_ref().map(|(p, _)| p.clone()),
        env.open,
        env.ctx,
    );
    *pending |= waiting;
    let found = near.map_or(found, |p| {
        let k = FileKind::from_path(&p);
        let shows =
            matches!(k, FileKind::Markdown | FileKind::Excalidraw) || env.embeds.shows_source(&p);
        shows.then_some((p, k))
    });
    let shown = iron_sheets_md::embed::shown(target);
    if env.stack.is_empty() {
        env.embeds.register(
            b,
            found.as_ref().map(|(p, _)| p.as_path()),
            env.open,
            env.ctx,
        );
        *env.budget = EMBED_MAX_BLOCKS;
    }
    if let Some(p) = env
        .index
        .try_read()
        .filter(|_| found.is_none())
        .and_then(|ix| ix.resolve_file(&t.name, Some(env.note)))
        .filter(|p| FileKind::from_path(p) == FileKind::D2)
    {
        return d2_body(env, b, &p, w, base, pending);
    }
    #[cfg(feature = "excalidraw")]
    if let Some((path, FileKind::Excalidraw)) = found {
        let want = target.split_once('|').and_then(|(_, a)| wiki_size(a));
        return excalidraw_body(env, b, path, want, w, pending);
    }
    #[cfg(feature = "pdf-view")]
    if found.is_none()
        && let Some(path) = env
            .index
            .try_read()
            .and_then(|ix| {
                ix.resolve_file(&t.name, Some(env.note)).or_else(|| {
                    ix.resolve(&t.name, Some(env.note))
                        .and_then(|id| ix.get(id))
                        .map(|m| m.path.clone())
                })
            })
            .filter(|p| crate::pdf::is_embedded_pdf(p))
    {
        let frag = match &t.part {
            Part::Heading(h) => iron_sheets_core::links::parse_pdf_fragment(h),
            Part::Whole | Part::Block(_) => Default::default(),
        };
        let want = target.split_once('|').and_then(|(_, a)| wiki_size(a));
        return page_embed(
            env,
            b,
            (iron_sheets_md::embed::shown(&t.name), path),
            frag,
            want,
            w,
            base,
            pending,
        );
    }
    let Some((path, _)) = found else {
        let file = env
            .index
            .try_read()
            .and_then(|ix| ix.resolve_file(&t.name, Some(env.note)));
        let action = file.map_or_else(
            || wiki(&t),
            |p| LinkTarget::Url(p.to_string_lossy().into_owned()),
        );
        return embed_row(
            env,
            &format!("\u{BB} {}", iron_sheets_md::embed::shown(&t.name)),
            Some(action),
            base,
        );
    };
    if path == env.note || env.stack.contains(&path) {
        return embed_row(env, tr("(embed cycle)"), None, base);
    }
    let link = |env: &mut Env| embed_row(env, &format!("\u{BB} {shown}"), Some(wiki(&t)), base);
    if env.embeds.mode == Mode::Link || env.stack.len() as u32 >= env.embeds.max_depth {
        return link(env);
    }
    let edoc = match env.embeds.doc(&path, env.open, env.ctx) {
        Lookup::Ready(d) => d,
        Lookup::Missing => return link(env),
        Lookup::Waiting => {
            *pending = true;
            let label = fill(tr("» {target} (loading)"), &[("target", shown)]);
            return embed_row(env, &label, Some(wiki(&t)), base);
        }
    };
    let range = if env.embeds.shows_source(&path) {
        0..edoc.blocks.len()
    } else {
        slice(&edoc, &t.part)
    };
    if range.is_empty() {
        return embed_row(
            env,
            &format!("\u{BB} {shown} (not found)"),
            Some(wiki(&t)),
            base,
        );
    }
    let fold = fold_key(env, b);
    let expanded = env.embeds.is_open(fold);
    let inner_w = (w - 2.0 * EMBED_PAD).max(60.0);
    let mut title = plain_text(
        env,
        &format!("{} \u{BB} {shown}", fold_mark(expanded)),
        &TextOpts {
            color: env.style.link,
            width: inner_w,
            ..*base
        },
    );
    title.links.push(LinkSpan {
        chars: 4..shown.chars().count() + 4,
        action: LinkAction::Target(wiki(&t)),
        tip: shown.to_string(),
    });
    let mut items = Vec::new();
    let (mut y, mut more) = (0.0f32, None);
    let mut more_y = 0.0;
    if expanded {
        let max_h = env.embeds.max_rows.max(1) as f32 * env.style.body_size * 1.25;
        let mut sub_stack = env.stack.clone();
        sub_stack.push(env.note.to_path_buf());
        let mut sub = Env {
            ctx: env.ctx,
            style: env.style,
            math: env.math,
            hl: env.hl,
            index: env.index,
            note: &path,
            images: &mut *env.images,
            mermaid: env.mermaid,
            mermaid_hold: env.embeds.on_save
                && env
                    .open
                    .get(&path)
                    .is_some_and(iron_sheets_app_core::docs::Doc::is_dirty),
            mermaid_ordinal: 0,
            block_index: 0,
            blocks: &edoc.blocks,
            nbsp_ratio: env.nbsp_ratio,
            ppp: env.ppp,
            embeds: &mut *env.embeds,
            #[cfg(feature = "pdf-view")]
            pdf: &mut *env.pdf,
            open: env.open,
            stack: sub_stack,
            budget: &mut *env.budget,
            vlinks: env.vlinks,
            cells: &mut *env.cells,
        };
        let folds = folds(&edoc.blocks[range.clone()], &sub.embeds.open);
        let folds = |k: usize| folds[k - range.start];
        for k in range.clone() {
            if fold_hidden(&edoc.blocks[k], folds(k)) {
                continue;
            }
            if y > max_h || *sub.budget == 0 {
                break;
            }
            *sub.budget -= 1;
            if k > range.start {
                y += gap_at(&edoc, k, env.style.body_size, env.ppp);
            }
            sub.mermaid_ordinal = mermaid_ordinal(&edoc, k);
            sub.block_index = k;
            let l = layout_block(&mut sub, &edoc.blocks[k], inner_w, folds(k));
            *pending |= l.pending;
            let h = l.height;
            items.push((k, y, l));
            y += h;
        }
        let last = items.last().map_or(range.start, |(k, ..)| *k + 1);
        if (last..range.end).any(|k| !fold_hidden(&edoc.blocks[k], folds(k))) {
            more_y = y + 4.0;
            let tb = row_tb(env, "\u{BB} Show more in the note", Some(wiki(&t)), base);
            y = more_y + tb.size().y;
            more = Some(tb);
        }
    }
    let title_h = title.size().y;
    let body = if expanded { 4.0 + y } else { 0.0 };
    let height = 2.0 * EMBED_PAD + title_h + body;
    let toggle = Some(fold);
    (
        Body::Embed(Box::new(EmbedLayout {
            doc: edoc,
            path: Arc::new(path),
            title,
            items,
            more,
            more_y,
            toggle,
            open: expanded,
        })),
        height,
    )
}

fn fold_key(env: &Env, b: &Block) -> u64 {
    use std::hash::BuildHasher;
    match env.stack.is_empty() {
        true => env.embeds.slot(b),
        false => {
            env.embeds.slot(b) ^ rustc_hash::FxBuildHasher.hash_one((env.note, env.stack.len()))
        }
    }
}

fn fold_mark(open: bool) -> char {
    if open { '\u{25BE}' } else { '\u{25B8}' }
}

#[cfg(feature = "pdf-view")]
#[allow(clippy::too_many_arguments)]
fn page_embed(
    env: &mut Env,
    b: &Block,
    (name, path): (&str, PathBuf),
    mut frag: iron_sheets_core::links::PdfFragment,
    want: Option<ImageSize>,
    w: f32,
    base: &TextOpts,
    pending: &mut bool,
) -> (Body, f32) {
    let key = fold_key(env, b);
    let open = env.embeds.is_open(key);
    if frag.height.is_none() && want.is_none() && env.embeds.page_h > 0 {
        frag.height = Some(env.embeds.page_h as f32);
    }
    let page_w = w * env.embeds.page_w.clamp(10, 100) as f32 / 100.0;
    let page = frag.page.unwrap_or(1);
    let (body, h) = if open {
        pdf_body(env, b, path.clone(), frag, want, page_w, pending)
    } else {
        (
            Body::Pdf(Box::new(PdfBody {
                path: path.clone(),
                page_idx: page.saturating_sub(1),
                page_1based: page,
                selection: frag.selection,
                zoom_bucket: 0,
                invert: false,
                doc_gen: 0,
                size: Vec2::ZERO,
                texture: None,
                err: None,
                title: None,
            })),
            0.0,
        )
    };
    let Body::Pdf(mut p) = body else {
        return (body, h);
    };
    let label = crate::pdf::page_label(page, env.pdf.embed_page_count(&path));
    let title = plain_text(
        env,
        &format!("{} \u{BB} {name} \u{203A} {label}", fold_mark(open)),
        &TextOpts {
            color: env.style.link,
            width: w,
            ..*base
        },
    );
    let th = title.size().y;
    p.title = Some((title, key));
    (Body::Pdf(p), th + if open { 4.0 + h } else { 0.0 })
}

pub fn gap_at(doc: &Document, i: usize, size: f32, ppp: f32) -> f32 {
    if i == 0 {
        return 0.0;
    }
    let b = &doc.blocks[i];
    let sp = if b.spacing == Spacing::None
        && !b.continues_line_of(&doc.blocks[i - 1])
        && b.containers
            .iter()
            .any(|c| c.first && matches!(c.kind, ContainerKind::ListItem { .. }))
    {
        Spacing::Tight
    } else {
        b.spacing
    };
    let sp = if sp == Spacing::Tight
        && !doc.blocks[i - 1]
            .containers
            .iter()
            .any(|c| matches!(c.kind, ContainerKind::ListItem { .. }))
    {
        Spacing::Normal
    } else {
        sp
    };
    on_pixel(gap(sp, size), ppp)
}

pub fn on_pixel(y: f32, ppp: f32) -> f32 {
    debug_assert!(y >= 0.0);
    (f64::from(y * ppp) + 0.5) as i64 as f32 / ppp
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn laid(texts: &[&str], edit: impl Fn(&mut Block)) -> Vec<(Block, BlockLayout)> {
        laid_with(texts, edit, |_, _, _| {})
    }

    fn laid_with(
        texts: &[&str],
        edit: impl Fn(&mut Block),
        check: impl Fn(&mut Env, &Block, &BlockLayout),
    ) -> Vec<(Block, BlockLayout)> {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx, &crate::theme::FontChoice::default());
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let style = PreviewStyle::from_model(
            &iron_sheets_app_core::theme_model::preview_colors(false, 14.0),
            &iron_sheets_app_core::theme_model::editor_colors(false, 14.0),
        );
        let index = Arc::new(RwLock::new(Index::new()));
        let (mut images, mut embeds, mut budget) =
            (ImageCache::default(), EmbedCache::default(), 0);
        #[cfg(feature = "pdf-view")]
        let mut pdf = PdfPreview::default();
        let docs = DocStore::new(PathBuf::new());
        let mut cells = CellCache::default();
        let mut out = Vec::new();
        for t in texts {
            let mut found = iron_sheets_md::parse(t).blocks;
            let at = found
                .iter()
                .position(|b| matches!(b.kind, BlockKind::Table { .. }));
            let mut b = found.swap_remove(at.unwrap_or(0));
            edit(&mut b);
            let blocks = [b.clone()];
            let mut env = Env {
                ctx: &ctx,
                style: &style,
                math: &crate::services::NoMath,
                hl: &crate::services::NoHighlight,
                index: &index,
                note: Path::new("t.md"),
                images: &mut images,
                mermaid: mermaid::Kinds::default(),
                mermaid_hold: false,
                mermaid_ordinal: 0,
                block_index: 0,
                blocks: &blocks,
                nbsp_ratio: 0.0,
                ppp: 1.0,
                embeds: &mut embeds,
                #[cfg(feature = "pdf-view")]
                pdf: &mut pdf,
                open: &docs,
                stack: Vec::new(),
                budget: &mut budget,
                vlinks: None,
                cells: &mut cells,
            };
            let l = layout_block(&mut env, &b, 800.0, None);
            check(&mut env, &b, &l);
            out.push((b, l));
        }
        out
    }

    fn tables(texts: &[&str], edit: impl Fn(&mut Block)) -> Vec<(Block, TableLayout)> {
        laid(texts, edit)
            .into_iter()
            .map(|(b, l)| match l.body {
                Body::Table(t) => (b, t),
                _ => panic!("not a table body"),
            })
            .collect()
    }

    #[test]
    fn hidden_table_cells_take_no_clicks_and_a_missing_header_copies_nothing() {
        use super::super::select::{Pos, Sel, block_text, seg_hidden, selected_text};
        let html =
            "<table><tr><td rowspan=\"2\">a</td><td>b</td></tr><tr><td>c</td></tr></table>\n";
        let (b, l) = laid(&[html], |_| {}).remove(0);
        assert!(
            seg_hidden(&l, 0) && seg_hidden(&l, 1),
            "the empty header slot"
        );
        assert!(!seg_hidden(&l, 2) && !seg_hidden(&l, 3));
        assert!(seg_hidden(&l, 4), "the cell under the rowspan");
        assert!(!seg_hidden(&l, 5));
        assert_eq!(block_text(&b), "a\tb\n\tc");
        let doc = iron_sheets_md::Document {
            blocks: vec![b],
            line_count: 1,
        };
        let l = Arc::new(l);
        let sel = Sel {
            anchor: Pos {
                blk: 0,
                seg: 0,
                ch: 0,
            },
            cursor: Pos {
                blk: 0,
                seg: 5,
                ch: 1,
            },
        };
        assert_eq!(selected_text(&doc, &sel, |_| Some(l.clone())), "a\tb\n \tc");
    }

    #[test]
    fn the_caret_is_shown_in_an_empty_last_cell() {
        let text = "| a | b |\n|---|---|\n| 1 |   |\n";
        let (b, l) = laid(&[text], |_| {}).remove(0);
        let at = text.rfind("  |").expect("cell") + 1;
        let mark = super::super::caret::locate(text, &b, 0..text.len(), &l, (0.0, 0.0), at);
        let Some(super::super::caret::Mark::Caret(r)) = mark else {
            panic!("{mark:?}");
        };
        let Body::Table(t) = &l.body else {
            panic!("not a table body");
        };
        assert_eq!(r.min.x, t.cols[0] + TABLE_PAD_X);
    }

    #[test]
    fn a_long_table_waits_with_its_final_height_and_ends_like_one_laid_at_once() {
        let mut note = String::from("| id | name |\n|-|-|\n");
        for i in 0..3000 {
            note.push_str(&format!("| {i} | item *{i}* |\n"));
        }
        laid_with(
            &["|x|\n|-|\n"],
            |_| {},
            |env, _, _| {
                let b = iron_sheets_md::parse(&note).blocks.swap_remove(0);
                let shape = |l: &BlockLayout| {
                    let Body::Table(t) = &l.body else {
                        panic!("not a table body")
                    };
                    let cells: Vec<_> = t
                        .cells
                        .iter()
                        .map(|c| (c.galley.text().to_string(), c.size()))
                        .collect();
                    (l.height, t.cols.clone(), t.rows_h.clone(), cells)
                };
                let whole = shape(&layout_block(env, &b, 800.0, None));
                env.cells.state += 1;
                env.cells.near = Rangef::new(0.0, 500.0);
                forget_galleys(env.ctx);

                let mut l = layout_block(env, &b, 800.0, None);
                assert!(l.pending && env.ctx.has_requested_repaint());
                let waiting = shape(&l);
                assert!(waiting.3.is_empty());
                assert_eq!((waiting.0, &waiting.2), (whole.0, &whole.2));
                assert!(super::super::select::segs(&l, 0.0, 0.0).is_empty());
                for _ in 0..6000 {
                    if !l.pending {
                        break;
                    }
                    l = layout_block(env, &b, 800.0, None);
                }
                assert!(!l.pending);
                assert_eq!(shape(&l), whole);

                let edited = note.replace("item *7*", "item *seven*");
                let edited = iron_sheets_md::parse(&edited).blocks.swap_remove(0);
                forget_galleys(env.ctx);
                let again = layout_block(env, &edited, 800.0, None);
                assert!(!again.pending, "kept cells need no waiting");
                assert!(!env.ctx.has_requested_repaint(), "quiet at the end");
            },
        );
    }

    #[test]
    fn a_cell_beyond_the_columns_has_no_caret_in_the_preview() {
        let text = "| a | b |\n|---|---|\n| 1 | 2 | extra |\n| 3 | 4 |\n";
        let (b, l) = laid(&[text], |_| {}).remove(0);
        let at = text.find("extra").expect("cell") + 2;
        let mark = super::super::caret::locate(text, &b, 0..text.len(), &l, (0.0, 0.0), at);
        assert!(mark.is_none(), "{mark:?}");
    }

    #[test]
    fn a_table_laid_out_again_is_the_same_as_a_new_one_and_keeps_its_cells() {
        let long = "words that wrap in a narrow column ".repeat(4);
        let table = |rows: &[&str]| format!("| A | B |\n|-|-|\n{}\n", rows.join("\n"));
        let row = format!("| `x` and **y** | {long} |");
        let first = table(&["| one | [a](https://a.org) |", &row, "| same | same |"]);
        let steps = [
            table(&["| one! | [a](https://a.org) |", &row, "| same | same |"]),
            table(&["| new | row |", "| one! | [a](https://b.org) |", &row]),
            table(&["| *one!* | wide enough to move the column |", &row]),
            table(&["| one | [a](https://a.org) |", &row, "| same | same |"]),
            table(&["| A | B |", &row, "| B | **A** |"]),
        ];
        let texts: Vec<&str> = std::iter::once(&first)
            .chain(&steps)
            .map(String::as_str)
            .collect();
        let direct = |env: &mut Env, b: &Block, l: &BlockLayout| {
            let (Body::Table(t), BlockKind::Table { header, rows, .. }) = (&l.body, &b.kind) else {
                panic!("not a table");
            };
            let cells = std::iter::once(header).chain(rows).flatten();
            for (i, (inl, tb)) in cells.zip(&t.cells).enumerate() {
                let o = TextOpts {
                    size: env.style.body_size,
                    bold: i < t.cols.len(),
                    italic: false,
                    color: env.style.text,
                    width: t.cell_size(i).x - 2.0 * TABLE_PAD_X,
                    objects: true,
                    line: 1.0,
                    first: 1.0,
                };
                let new = build_text(env, inl, &o, &mut false);
                assert_eq!(tb.galley.job.sections, new.galley.job.sections);
                assert_eq!(tb.galley.rows, new.galley.rows, "cell {i}: {}", inl.text);
                assert_eq!(format!("{:?}", tb.links), format!("{:?}", new.links));
            }
        };
        let again: Vec<_> = laid_with(&texts, |_| {}, direct)
            .into_iter()
            .map(|(_, l)| match l.body {
                Body::Table(t) => t,
                _ => panic!("not a table body"),
            })
            .collect();
        for (text, t) in texts.iter().zip(&again) {
            let new = &tables(&[text], |_| {})[0].1;
            assert_eq!((&t.cols, &t.rows_h), (&new.cols, &new.rows_h), "{text}");
        }
        let kept = |a: usize, i: usize, b: usize, k: usize| {
            Arc::ptr_eq(&again[a].cells[i], &again[b].cells[k])
        };
        assert!(!kept(0, 2, 1, 2), "the edited cell is new");
        assert!(kept(0, 3, 1, 3) && kept(0, 4, 1, 4) && kept(0, 5, 1, 5));
        assert!(kept(1, 4, 2, 6), "a row that moved keeps its cells");
        assert!(kept(0, 6, 0, 7), "equal cells share one layout");
    }

    struct Words(u32);
    impl CodeHighlighter for Words {
        fn get(&self, _: &str, text: &str) -> CodeHl {
            use crate::services::CodeClass::*;
            let mut at = 0;
            let mut runs = Vec::new();
            for (i, w) in text.split_inclusive([' ', '=']).enumerate() {
                let class = [Kw, Str, Num][(i + self.0 as usize) % 3];
                let (start, end) = (at as u32, (at + w.len()) as u32);
                runs.extend((i % 4 != 3).then_some(CodeRun { start, end, class }));
                at += w.len();
            }
            CodeHl::Runs(runs.into())
        }
    }

    fn code_of(l: &BlockLayout) -> (&Arc<Galley>, &Arc<CodeLines>) {
        match &l.body {
            Body::Code { galley, made, .. } => (galley, made.as_ref().expect("kept lines")),
            _ => panic!("not a code body"),
        }
    }

    fn forget_galleys(ctx: &Context) {
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
            out.textures_delta.clear();
        }
    }

    fn code_note(edit: &str) -> String {
        let mut s = String::from("```rust\n\n");
        for i in 0..200 {
            s.push_str(&match i % 5 {
                0 => format!("fn part{i}(x: u32) -> u32 {{\n"),
                1 => format!("\tlet y = \"ä 日本 🎉 {i}\"; // != ==> x\r\n"),
                2 => "    }\n".into(),
                3 => "\n".into(),
                _ => format!("{} end {i}\n", "long ".repeat(i)),
            });
        }
        s = s.replacen("fn part100", edit, 1);
        s + "last line\n\n```\n"
    }

    #[test]
    fn a_code_block_laid_out_line_by_line_is_the_same_as_in_one_piece() {
        let note = code_note("fn part100");
        for (runs, split) in [(false, false), (true, false), (true, true), (false, true)] {
            laid_with(
                &["x"],
                |_| {},
                |env, _, _| {
                    let style = PreviewStyle {
                        split_code: split,
                        ..env.style.clone()
                    };
                    let b = iron_sheets_md::parse(&note).blocks.swap_remove(0);
                    let mut env = Env {
                        hl: if runs {
                            &Words(0)
                        } else {
                            &crate::services::NoHighlight
                        },
                        style: &style,
                        ..sub(env)
                    };
                    let l = layout_block(&mut env, &b, 800.0, None);
                    let (g, _) = code_of(&l);
                    let one = layout_job(env.ctx, (*g.job).clone());
                    assert!(!Arc::ptr_eq(g, &one));
                    assert_eq!((g.rect, g.mesh_bounds), (one.rect, one.mesh_bounds));
                    assert_eq!(g.rows, one.rows, "runs {runs} split {split}");
                    assert_eq!(g.job.sections.len() > 100, runs);
                },
            );
        }
    }

    #[test]
    fn a_code_block_laid_out_again_keeps_its_unchanged_lines() {
        laid_with(
            &["x"],
            |_| {},
            |env, _, _| {
                let lay = |env: &mut Env, note: &str| {
                    forget_galleys(env.ctx);
                    let b = iron_sheets_md::parse(note).blocks.swap_remove(0);
                    layout_block(env, &b, 800.0, None)
                };
                let kept = |a: &BlockLayout, b: &BlockLayout| {
                    let (a, b) = (&code_of(a).0.rows, &code_of(b).0.rows);
                    let same = |r: &egui::epaint::text::PlacedRow| {
                        a.iter().any(|x| Arc::ptr_eq(&x.row, &r.row))
                    };
                    (b.iter().filter(|r| same(r)).count(), b.len())
                };
                let note = code_note("fn part100");
                let first = lay(env, &note);
                let others: Vec<_> = (0..6)
                    .map(|i| lay(env, &code_note(&format!("a{i}")).replace("end", "fin")))
                    .collect();
                let edited = lay(env, &code_note("line\nfn partX"));
                let (same, all) = kept(&first, &edited);
                assert_eq!(same + 2, all, "two new lines");
                let again = lay(env, &note);
                assert!(Arc::ptr_eq(code_of(&first).0, code_of(&again).0));
                drop(others);

                let none = |env: &mut Env, what: &str| {
                    assert_eq!(kept(&first, &lay(env, &note)).0, 0, "{what}");
                };
                env.cells.theme += 1;
                none(env, "a new theme or an emptied glyph atlas");
                env.cells.theme -= 1;
                env.ppp = 1.5;
                none(env, "another pixel density");
                env.ppp = 1.0;
                let mut style = env.style.clone();
                style.body_size += 1.0;
                none(
                    &mut Env {
                        style: &style,
                        ..sub(env)
                    },
                    "another size",
                );
                let mut style = env.style.clone();
                style.text = Color32::RED;
                none(
                    &mut Env {
                        style: &style,
                        ..sub(env)
                    },
                    "another colour",
                );
                let coloured = lay(
                    &mut Env {
                        hl: &Words(0),
                        ..sub(env)
                    },
                    &note,
                );
                assert!(kept(&first, &coloured).0 < 90, "only blank lines stay");
                let other = lay(
                    &mut Env {
                        hl: &Words(1),
                        ..sub(env)
                    },
                    &note,
                );
                assert!(kept(&coloured, &other).0 < 90, "other colours");

                drop((first, edited, again, coloured, other));
                assert!(
                    env.cells.codes.iter().all(|c| c.strong_count() == 0),
                    "released"
                );
            },
        );
    }

    #[test]
    fn a_long_code_block_waits_with_lines_of_the_right_size_outside_the_view() {
        let line = "let value = compute(1, \"text\"); // words and more words\n";
        let note = format!(
            "```rust\n{}{}```\n",
            "\n日本 🎉\t\n".repeat(3),
            line.repeat(4000)
        );
        let note = note.lines().enumerate();
        let note: String = note
            .map(|(i, l)| match l.starts_with("let") {
                true => format!("{l}{i}\n"),
                false => format!("{l}\n"),
            })
            .collect();
        laid_with(
            &["x"],
            |_| {},
            |env, _, _| {
                let b = iron_sheets_md::parse(&note).blocks.swap_remove(0);
                env.stack.push(PathBuf::from("host.md"));
                env.cells.near = Rangef::NOTHING;
                let embedded = layout_block(env, &b, 800.0, None);
                assert!(!embedded.pending, "an embed is complete at once");
                let whole = code_of(&embedded).0.clone();
                let height = embedded.height;
                drop(embedded);
                forget_galleys(env.ctx);
                env.stack.clear();

                let same_size = |l: &BlockLayout| {
                    let g = code_of(l).0;
                    assert_eq!((l.height, g.rows.len()), (height, whole.rows.len()));
                    for (a, b) in g.rows.iter().zip(&whole.rows) {
                        assert_eq!((a.pos, a.size.y), (b.pos, b.size.y));
                        assert_eq!(
                            a.char_count_including_newline(),
                            b.char_count_including_newline()
                        );
                    }
                };
                let done = |l: &BlockLayout| {
                    let rows = code_of(l).0.rows.iter().zip(&whole.rows);
                    rows.filter(|(a, b)| a == b).count()
                };
                let far = layout_block(env, &b, 800.0, None);
                assert!(far.pending && done(&far) < 10, "nothing is near");
                assert!(
                    !env.ctx.has_requested_repaint(),
                    "no frames for a far block"
                );
                same_size(&far);
                drop(far);

                let row = whole.rows[1].pos.y;
                env.cells.near = Rangef::new(2000.0 * row, 2100.0 * row);
                let mut last = layout_block(env, &b, 800.0, None);
                assert_eq!(code_of(&last).0.rows[2000..2100], whole.rows[2000..2100]);
                for far in [1, 3999] {
                    let rows = &code_of(&last).0.rows;
                    assert_ne!(rows[far], whole.rows[far], "nearest first");
                }
                for _ in 0..4000 {
                    assert!(last.pending && env.ctx.has_requested_repaint());
                    same_size(&last);
                    let next = layout_block(env, &b, 800.0, None);
                    assert!(done(&next) > done(&last), "goes on");
                    last = next;
                    if !last.pending {
                        break;
                    }
                }
                assert_eq!(code_of(&last).0.rows, whole.rows);

                let lines = note.lines().enumerate();
                let edited: String = lines
                    .map(|(i, l)| match (2101..2601).contains(&i) {
                        true => format!("{l} x\n"),
                        false => format!("{l}\n"),
                    })
                    .collect();
                let edited = iron_sheets_md::parse(&edited).blocks.swap_remove(0);
                let before = code_of(&last).0.clone();
                let mut next = layout_block(env, &edited, 800.0, None);
                assert!(next.pending, "lines outside the view take frames");
                drop(last);
                forget_galleys(env.ctx);
                for _ in 0..4000 {
                    if !next.pending {
                        break;
                    }
                    next = layout_block(env, &edited, 800.0, None);
                }
                let rows = code_of(&next).0.rows.iter().zip(&before.rows);
                let kept = rows.filter(|(a, b)| Arc::ptr_eq(&a.row, &b.row)).count();
                assert_eq!(kept + 500, before.rows.len(), "only new lines are laid");
                let mut last = layout_block(env, &b, 800.0, None);
                for _ in 0..4000 {
                    if !last.pending {
                        break;
                    }
                    last = layout_block(env, &b, 800.0, None);
                }
                forget_galleys(env.ctx);
                let again = layout_block(env, &b, 800.0, None);
                assert!(Arc::ptr_eq(code_of(&last).0, code_of(&again).0));
                assert!(!env.ctx.has_requested_repaint(), "quiet at the end");
            },
        );
    }

    fn sub<'a>(e: &'a mut Env) -> Env<'a> {
        Env {
            ctx: e.ctx,
            style: e.style,
            math: e.math,
            hl: e.hl,
            index: e.index,
            note: e.note,
            images: &mut *e.images,
            mermaid: e.mermaid,
            mermaid_hold: false,
            mermaid_ordinal: 0,
            block_index: 0,
            blocks: e.blocks,
            nbsp_ratio: e.nbsp_ratio,
            ppp: e.ppp,
            embeds: &mut *e.embeds,
            #[cfg(feature = "pdf-view")]
            pdf: &mut *e.pdf,
            open: e.open,
            stack: Vec::new(),
            budget: &mut *e.budget,
            vlinks: e.vlinks,
            cells: &mut *e.cells,
        }
    }

    #[test]
    fn html_table_spans_cover_their_columns_and_rows() {
        let html = "<table><tr><th colspan=\"2\">AB</th><th>C</th></tr><tr><td rowspan=\"2\">x</td><td>a longer cell</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></table>\n";
        let odd = [
            html,
            "<table><tr><td>a</td><td rowspan=\"3\">b</td></tr><tr><td colspan=\"2\">c</td></tr><tr><td>d</td><td>e</td></tr></table>\n",
            "<table><tr><td rowspan=\"50\" colspan=\"9\">a</td></tr><tr><td colspan=\"5\">b</td></tr></table>\n",
        ];
        for (b, t) in tables(&odd, |_| {}) {
            let n = t.cols.len();
            if let BlockKind::Table { header, rows, .. } = &b.kind {
                let cells = std::iter::once(header)
                    .chain(rows)
                    .flat_map(|r| (0..n).map(move |c| r.get(c)));
                for (i, c) in cells.enumerate() {
                    if c.is_some_and(|c| !c.text.is_empty()) {
                        assert_ne!(t.span(i), (0, 0), "cell {i} of {:?}", b.kind);
                    }
                }
            }
        }
        let t = &tables(&[html], |_| {})[0].1;
        let n = t.cols.len();
        assert_eq!(t.span(0), (2, 1));
        assert_eq!(t.cell_size(0).x, t.cols[0] + t.cols[1]);
        assert_eq!(t.span(n), (1, 2));
        assert_eq!(t.cell_size(n).y, t.rows_h[1] + t.rows_h[2]);
        tables(&[html], |b| {
            if let BlockKind::Table { spans, .. } = &mut b.kind {
                spans.push(CellSpan {
                    row: 2,
                    col: 1,
                    rows: 99,
                    cols: 99,
                });
                spans.push(CellSpan {
                    row: 1,
                    col: 1,
                    rows: 2,
                    cols: 2,
                });
                spans.push(CellSpan {
                    row: 40,
                    col: 40,
                    rows: 1,
                    cols: 2,
                });
            }
        });
    }

    #[test]
    fn on_pixel_rounds_like_egui() {
        use egui::emath::GuiRounding as _;
        for ppp in [1.0, 1.25, 1.5, 2.0, 2.75] {
            for i in 0..200_000 {
                let y = i as f32 * 97.37;
                assert_eq!(on_pixel(y, ppp), y.round_to_pixels(ppp), "{y} at {ppp}");
            }
        }
    }

    #[test]
    fn html_items_on_one_line_get_list_spacing() {
        let one = iron_sheets_md::parse("<ul><li>One</li><li>Two</li></ul>\n");
        let md = iron_sheets_md::parse("- One\n- Two\n");
        let gap = |d| gap_at(d, 1, 16.0, 1.0);
        assert_eq!(gap(&one), gap(&md));
        assert!(gap(&one) > 0.0);
    }

    #[test]
    fn estimate_counts_line_breaks() {
        let d = iron_sheets_md::parse("a\nb\nc  \nd\n");
        let row = 10.0 * 1.25;
        assert_eq!(estimate(&d.blocks[0], 600.0, 10.0, true), 4.0 * row);
        assert_eq!(
            estimate(&d.blocks[0], 600.0, 10.0, false),
            2.0 * row,
            "only the hard break"
        );
    }

    fn conv(t: &str) -> String {
        let (mut out, mut at) = (String::new(), 0);
        for (r, g) in arrows(t) {
            out.push_str(&t[at..r.start]);
            out.push_str(g);
            at = r.end;
        }
        out + &t[at..]
    }

    #[test]
    fn arrows_take_the_longest_match_and_leave_the_rest() {
        assert_eq!(
            conv("a -> b <- c => d <=> e <-> f"),
            "a → b ← c ⇒ d ⇔ e ↔ f"
        );
        assert_eq!(conv("a <= b >= c != d"), "a ≤ b ≥ c ≠ d");
        assert_eq!(conv("a == b ... c"), "a == b ... c");
        assert_eq!(conv("x->y"), "x→y");
        assert_eq!(conv("--> ==> !== <-- <!-- -->"), "--> ==> !== <-- <!-- -->");
        assert_eq!(conv("-> ->"), "→ →");
        assert_eq!(conv("héllo → ü->"), "héllo → ü→");
    }

    #[test]
    fn a_substituted_char_gives_its_source_back() {
        let t = "a -> b != c";
        let slots: Vec<Slot> = {
            let (mut n, mut v) = (0, Vec::new());
            for (r, _) in arrows(t) {
                v.push(Slot::typed(t[..r.start].chars().count() - n, &t[r.clone()]));
                n += r.len() - 1;
            }
            v
        };
        let shown = conv(t);
        assert_eq!(shown, "a → b ≠ c");
        assert_eq!(
            super::super::select::slice_text(&shown, &slots, &(0..shown.chars().count())),
            t
        );
        assert_eq!(
            super::super::select::slice_text(&shown, &slots, &(2..5)),
            "-> b"
        );
    }
}
