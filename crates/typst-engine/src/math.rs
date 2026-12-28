use std::fmt::Write as _;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use typst::WorldExt;
use typst::diag::{Severity, SourceDiagnostic, Warned};
use typst::layout::{Abs, Frame, FrameItem, Point, Size, Transform};
use typst::syntax::Span;
use typst::text::{Glyph, TextItem};
use typst::utils::Scalar;
use typst_layout::PagedDocument;
use typst_render::RenderOptions;
use unicode_normalization::UnicodeNormalization;

use crate::shared::Shared;
use crate::world::MathWorld;
use crate::{MathGlyph, MathImage, panic_message};

#[derive(Clone, Debug)]
pub struct MathJob {
    pub source: String,
    pub display: bool,
    pub font_size_pt: f32,
    pub color: [u8; 4],
    pub pixels_per_pt: f32,
    pub latex: bool,
}

impl MathJob {
    fn size(&self) -> f32 {
        if self.font_size_pt.is_finite() && self.font_size_pt > 0.0 {
            self.font_size_pt.clamp(1.0, 2000.0)
        } else {
            11.0
        }
    }

    fn ppp(&self) -> f64 {
        if self.pixels_per_pt.is_finite() && self.pixels_per_pt > 0.0 {
            f64::from(self.pixels_per_pt.clamp(0.05, 16.0))
        } else {
            2.0
        }
    }

    fn set_text(&self) -> String {
        let [r, g, b, a] = self.color;
        format!(
            "#set text(size: {}pt, fill: rgb({r}, {g}, {b}, {a}), top-edge: \"bounds\", bottom-edge: \"bounds\")",
            self.size()
        )
    }

    fn pad(&self) -> f32 {
        2.0
    }

    fn paragraph(&self) -> (String, usize) {
        let body = self.source.trim();
        let marker =
            format!("#box(width: 0pt, text(size: {MARKER_PT}pt, fill: rgb(0, 0, 0, 0))[{MARKER}])");
        let (head, tail) = if self.display {
            (
                format!("{marker}#math.equation(block: false, math.display($"),
                "$.body))\n",
            )
        } else {
            (format!("{marker}$"), "$\n")
        };
        (format!("{head}{body}{tail}"), head.len())
    }

    fn page_head(&self, single: bool) -> String {
        let pad = self.pad();
        if single {
            format!(
                "#set page(width: auto, height: auto, margin: {pad}pt, fill: none)\n{}\n",
                self.set_text()
            )
        } else {
            format!(
                "#page(width: auto, height: auto, margin: {pad}pt, fill: none)[{}\n",
                self.set_text()
            )
        }
    }

    fn single_source(&self) -> (String, usize) {
        let head = self.page_head(true);
        let (par, at) = self.paragraph();
        (format!("{head}{par}"), head.len() + at)
    }
}

const MARKER: &str = "x";
const MARKER_PT: f64 = 0.25;

fn describe(errors: &[SourceDiagnostic]) -> String {
    let Some(first) = errors
        .iter()
        .find(|d| d.severity == Severity::Error)
        .or(errors.first())
    else {
        return "unknown error".into();
    };
    let mut out = first.message.to_string();
    for hint in &first.hints {
        out.push_str("\nhint: ");
        out.push_str(&hint.v);
    }
    out
}

fn compile_world(world: &MathWorld) -> Result<PagedDocument, Vec<SourceDiagnostic>> {
    let Warned { output, .. } = typst::compile::<PagedDocument>(world);
    output.map_err(|e| e.into_iter().collect())
}

fn find_marker(frame: &Frame, origin_y: f64) -> Option<f64> {
    for (pos, item) in frame.items() {
        let y = origin_y + pos.y.to_pt();
        match item {
            FrameItem::Group(g) => {
                if let Some(found) = find_marker(&g.frame, y) {
                    return Some(found);
                }
            }
            FrameItem::Text(t) if t.text == MARKER && (t.size.to_pt() - MARKER_PT).abs() < 1e-6 => {
                return Some(y);
            }
            _ => {}
        }
    }
    None
}

fn ink_bounds(data: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..h {
        let row = &data[y * w * 4..(y + 1) * w * 4];
        let mut first = None;
        let mut last = 0;
        for x in 0..w {
            if row[x * 4 + 3] != 0 {
                if first.is_none() {
                    first = Some(x);
                }
                last = x;
            }
        }
        if let Some(first) = first {
            x0 = x0.min(first);
            x1 = x1.max(last + 1);
            y0 = y0.min(y);
            y1 = y1.max(y + 1);
        }
    }
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

fn each_glyph(frame: &Frame, ts: Transform, f: &mut impl FnMut(&TextItem, &Glyph, [f64; 4])) {
    for (pos, item) in frame.items() {
        let ts = ts.pre_concat(Transform::translate(pos.x, pos.y));
        match item {
            FrameItem::Group(g) => each_glyph(&g.frame, ts.pre_concat(g.transform), f),
            FrameItem::Text(t) => text_glyphs(t, ts, f),
            _ => {}
        }
    }
}

fn text_glyphs(t: &TextItem, ts: Transform, f: &mut impl FnMut(&TextItem, &Glyph, [f64; 4])) {
    let s = t.size.to_pt() / t.font.units_per_em();
    let (mut x, mut y) = (Abs::zero(), Abs::zero());
    for g in &t.glyphs {
        let (gx, gy) = (
            (x + g.x_offset.at(t.size)).to_pt(),
            -(y + g.y_offset.at(t.size)).to_pt(),
        );
        if let Some(b) = t.font.ttf().glyph_bounding_box(ttf_parser::GlyphId(g.id)) {
            let (x0, x1) = (gx + f64::from(b.x_min) * s, gx + f64::from(b.x_max) * s);
            let (y0, y1) = (gy - f64::from(b.y_max) * s, gy - f64::from(b.y_min) * s);
            let mut r = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            grow(&mut r, ts, x0, y0, x1, y1);
            f(t, g, r);
        }
        x += g.x_advance.at(t.size);
        y += g.y_advance.at(t.size);
    }
}

fn grow(r: &mut [f64; 4], ts: Transform, x0: f64, y0: f64, x1: f64, y1: f64) {
    for (cx, cy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
        let p = Point::new(Abs::pt(cx), Abs::pt(cy)).transform(ts);
        *r = [
            r[0].min(p.x.to_pt()),
            r[1].min(p.y.to_pt()),
            r[2].max(p.x.to_pt()),
            r[3].max(p.y.to_pt()),
        ];
    }
}

fn ink_extent(frame: &Frame, ts: Transform, r: &mut [f64; 4]) {
    for (pos, item) in frame.items() {
        let ts = ts.pre_concat(Transform::translate(pos.x, pos.y));
        match item {
            FrameItem::Group(g) => {
                let inner = ts.pre_concat(g.transform);
                let mut sub = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                ink_extent(&g.frame, Transform::identity(), &mut sub);
                if let Some(clip) = &g.clip {
                    let c = clip.bbox(None);
                    sub = [
                        sub[0].max(c.min.x.to_pt()),
                        sub[1].max(c.min.y.to_pt()),
                        sub[2].min(c.max.x.to_pt()),
                        sub[3].min(c.max.y.to_pt()),
                    ];
                }
                if sub[0] < sub[2] && sub[1] < sub[3] {
                    grow(r, inner, sub[0], sub[1], sub[2], sub[3]);
                }
            }
            FrameItem::Shape(shape, _) => {
                let b = shape.bbox(true);
                grow(
                    r,
                    ts,
                    b.min.x.to_pt(),
                    b.min.y.to_pt(),
                    b.max.x.to_pt(),
                    b.max.y.to_pt(),
                );
            }
            FrameItem::Image(_, size, _) => grow(r, ts, 0.0, 0.0, size.x.to_pt(), size.y.to_pt()),
            FrameItem::Text(t) => text_glyphs(t, ts, &mut |_, _, g| {
                *r = [
                    r[0].min(g[0]),
                    r[1].min(g[1]),
                    r[2].max(g[2]),
                    r[3].max(g[3]),
                ];
            }),
            FrameItem::Link(..) | FrameItem::Tag(_) => {}
        }
    }
}

fn source_range(
    world: &MathWorld,
    t: &TextItem,
    g: &Glyph,
    body: Range<usize>,
    job: &MathJob,
    prev: &mut (Span, usize),
) -> Range<usize> {
    let Some(r) = world
        .range(g.span.0)
        .filter(|r| body.start <= r.start && r.end <= body.end)
    else {
        return prev.1..prev.1;
    };
    let lead = job.source.len() - job.source.trim_start().len();
    let r = r.start - body.start + lead..r.end - body.start + lead;
    let from = if prev.0 == g.span.0 {
        prev.1.clamp(r.start, r.end)
    } else {
        r.start
    };
    let shown = t
        .text
        .get(usize::from(g.range.start)..usize::from(g.range.end))
        .unwrap_or("");
    let found = (!shown.is_empty())
        .then(|| job.source.get(from..r.end)?.find(shown))
        .flatten();
    let out = found.map_or(r, |i| from + i..from + i + shown.len());
    *prev = (g.span.0, out.end);
    out
}

fn page_glyphs(
    page: &Frame,
    world: &MathWorld,
    job: &MathJob,
    body_at: usize,
    ox: f64,
    oy: f64,
) -> (Vec<MathGlyph>, String) {
    let body = body_at..body_at + job.source.trim().len();
    let mut text = if job.latex {
        String::new()
    } else {
        job.source.clone()
    };
    let mut glyphs = Vec::new();
    let mut prev = (Span::detached(), 0);
    each_glyph(page, Transform::identity(), &mut |t, g, r| {
        if t.text == MARKER && (t.size.to_pt() - MARKER_PT).abs() < 1e-6 {
            return;
        }
        let range = if job.latex {
            let a = text.len();
            text.extend(
                t.text
                    .get(usize::from(g.range.start)..usize::from(g.range.end))
                    .unwrap_or("")
                    .nfkc(),
            );
            a..text.len()
        } else {
            source_range(world, t, g, body.clone(), job, &mut prev)
        };
        let rect = [
            (r[0] - ox) as f32,
            (r[1] - oy) as f32,
            (r[2] - ox) as f32,
            (r[3] - oy) as f32,
        ];
        glyphs.push(MathGlyph { rect, range });
    });
    glyphs.sort_by_key(|g| g.range.start);
    (glyphs, text)
}

const MAX_SIDE_PX: f64 = 4096.0;

fn render_page(
    doc: &PagedDocument,
    index: usize,
    job: &MathJob,
    key: u64,
    world: &MathWorld,
    body_at: usize,
) -> Option<MathImage> {
    let src = doc.pages().get(index)?;
    let logical = src.frame.size();
    let mut ext = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    ink_extent(&src.frame, Transform::identity(), &mut ext);
    let over = |d: f64| if d > 0.0 { d.ceil() + 1.0 } else { 0.0 };
    let (left, top) = (over(-ext[0]), over(-ext[1]));
    let (right, bottom) = (
        over(ext[2] - logical.x.to_pt()),
        over(ext[3] - logical.y.to_pt()),
    );
    let grown;
    let page = if left + top + right + bottom > 0.0 {
        let mut p = src.clone();
        p.frame.translate(Point::new(Abs::pt(left), Abs::pt(top)));
        p.frame.set_size(Size::new(
            logical.x + Abs::pt(left + right),
            logical.y + Abs::pt(top + bottom),
        ));
        grown = p;
        &grown
    } else {
        src
    };
    let size = page.frame.size();
    let ppp = job
        .ppp()
        .min(MAX_SIDE_PX / size.x.to_pt().max(1.0))
        .min(MAX_SIDE_PX / size.y.to_pt().max(1.0));
    let opts = RenderOptions {
        pixel_per_pt: Scalar::new(ppp),
        render_bleed: false,
    };
    let pixmap = typst_render::render(page, &opts);
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let pad = f64::from(job.pad());
    let lx0 = ((pad + left) * ppp).floor().max(0.0) as usize;
    let lx1 = (((logical.x.to_pt() - pad + left) * ppp).ceil().max(0.0) as usize).min(w);
    let ly0 = ((pad + top) * ppp).floor().max(0.0) as usize;
    let ly1 = (((logical.y.to_pt() - pad + top) * ppp).ceil().max(0.0) as usize).min(h);
    let (mut x0, mut y0, mut x1, mut y1) = (
        lx0.min(w),
        ly0.min(h),
        lx1.max(lx0.min(w)),
        ly1.max(ly0.min(h)),
    );
    if let Some((ix0, iy0, ix1, iy1)) = ink_bounds(pixmap.data(), w, h) {
        if x1 == x0 {
            (x0, x1) = (ix0, ix1);
        }
        (x0, y0, x1, y1) = (x0.min(ix0), y0.min(iy0), x1.max(ix1), y1.max(iy1));
        if y1 <= y0 {
            (y0, y1) = (iy0, iy1);
        }
    }
    if x1 <= x0 || y1 <= y0 {
        (x0, y0, x1, y1) = (0, 0, 1.min(w), 1.min(h));
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut rgba = Vec::with_capacity(cw * ch * 4);
    for y in y0..y1 {
        rgba.extend_from_slice(&pixmap.data()[(y * w + x0) * 4..(y * w + x1) * 4]);
    }
    let baseline_abs = find_marker(&page.frame, 0.0).unwrap_or(logical.y.to_pt() - pad + top);
    let (glyphs, glyph_text) = page_glyphs(
        &page.frame,
        world,
        job,
        body_at,
        x0 as f64 / ppp,
        y0 as f64 / ppp,
    );
    Some(MathImage {
        key,
        width: cw as u32,
        height: ch as u32,
        rgba,
        size_pt: [(cw as f64 / ppp) as f32, (ch as f64 / ppp) as f32],
        baseline_pt: (baseline_abs - y0 as f64 / ppp).max(0.0) as f32,
        glyphs,
        glyph_text,
    })
}

impl MathJob {
    fn prepared(&self) -> Result<MathJob, String> {
        if !self.latex {
            return Ok(self.clone());
        }
        let mut source = crate::latex::latex_to_typst(&self.source)?;
        if source.contains("(fill: black") {
            let [r, g, b, a] = self.color;
            let ink = format!("(fill: rgb({r}, {g}, {b}, {a})");
            source = source.replace("(fill: black", &ink);
        }
        Ok(MathJob {
            source,
            ..self.clone()
        })
    }
}

pub fn render_one(shared: &Arc<Shared>, job: &MathJob, key: u64) -> Result<MathImage, String> {
    if job.latex {
        return render_one_typst(shared, &job.prepared()?, key);
    }
    render_one_typst(shared, job, key)
}

fn render_one_typst(shared: &Arc<Shared>, job: &MathJob, key: u64) -> Result<MathImage, String> {
    let (text, body_at) = job.single_source();
    let world = MathWorld::new(shared.clone(), text);
    let result = catch_unwind(AssertUnwindSafe(|| match compile_world(&world) {
        Ok(doc) => render_page(&doc, 0, job, key, &world, body_at)
            .ok_or_else(|| "empty document".to_string()),
        Err(errors) => Err(describe(&errors)),
    }));
    result.unwrap_or_else(|p| Err(format!("internal error: {}", panic_message(&*p))))
}

pub fn check_equations(shared: &Arc<Shared>, eqs: &[&str]) -> Vec<bool> {
    let mut ok: Vec<bool> = eqs
        .iter()
        .map(|e| !typst::syntax::parse(e).diagnosis().errors)
        .collect();
    let mut todo: Vec<usize> = (0..eqs.len()).filter(|&i| ok[i]).collect();
    while !todo.is_empty() {
        let mut text = String::new();
        let mut ranges = Vec::with_capacity(todo.len());
        for &i in &todo {
            let start = text.len();
            text.push_str(eqs[i]);
            ranges.push(start..text.len());
            text.push_str("\n\n");
        }
        let world = MathWorld::new(shared.clone(), text);
        let failed: Vec<usize> = match catch_unwind(AssertUnwindSafe(|| compile_world(&world))) {
            Ok(Ok(_)) => break,
            Ok(Err(errors)) => errors
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .filter_map(|d| world.range(d.span))
                .filter_map(|r| {
                    ranges
                        .iter()
                        .position(|x| x.start <= r.start && r.start < x.end)
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        if failed.is_empty() {
            if todo.len() == 1 {
                ok[todo[0]] = false;
                break;
            }
            for i in std::mem::take(&mut todo) {
                ok[i] = check_equations(shared, &[eqs[i]])[0];
            }
            break;
        }
        for &p in &failed {
            ok[todo[p]] = false;
        }
        todo = todo
            .iter()
            .enumerate()
            .filter(|(p, _)| !failed.contains(p))
            .map(|(_, &i)| i)
            .collect();
    }
    ok
}

pub fn render_batch(
    shared: &Arc<Shared>,
    jobs: &[(MathJob, u64)],
) -> Vec<Result<MathImage, String>> {
    if !jobs.iter().any(|(j, _)| j.latex) {
        return render_batch_typst(shared, jobs);
    }
    let mut out: Vec<Option<Result<MathImage, String>>> = vec![None; jobs.len()];
    let mut ok: Vec<(MathJob, u64)> = Vec::with_capacity(jobs.len());
    let mut idx: Vec<usize> = Vec::with_capacity(jobs.len());
    for (i, (job, key)) in jobs.iter().enumerate() {
        match job.prepared() {
            Ok(j) => {
                ok.push((j, *key));
                idx.push(i);
            }
            Err(e) => out[i] = Some(Err(e)),
        }
    }
    for (i, r) in idx.into_iter().zip(render_batch_typst(shared, &ok)) {
        out[i] = Some(r);
    }
    out.into_iter()
        .map(|r| r.unwrap_or_else(|| Err("not rendered".to_string())))
        .collect()
}

fn render_batch_typst(
    shared: &Arc<Shared>,
    jobs: &[(MathJob, u64)],
) -> Vec<Result<MathImage, String>> {
    let mut results: Vec<Option<Result<MathImage, String>>> = vec![None; jobs.len()];
    let mut todo: Vec<usize> = (0..jobs.len()).collect();
    for _attempt in 0..3 {
        if todo.is_empty() {
            break;
        }
        if todo.len() == 1 {
            let i = todo[0];
            results[i] = Some(render_one_typst(shared, &jobs[i].0, jobs[i].1));
            todo.clear();
            break;
        }
        let mut text = String::new();
        let mut ranges: Vec<Range<usize>> = Vec::with_capacity(todo.len());
        let mut body_at: Vec<usize> = Vec::with_capacity(todo.len());
        for &i in &todo {
            let job = &jobs[i].0;
            let start = text.len();
            let (par, at) = job.paragraph();
            text.push_str(&job.page_head(false));
            body_at.push(text.len() + at);
            let _ = writeln!(text, "{par}]");
            ranges.push(start..text.len());
        }
        let world = MathWorld::new(shared.clone(), text);
        let outcome = catch_unwind(AssertUnwindSafe(|| compile_world(&world)));
        match outcome {
            Ok(Ok(doc)) if doc.pages().len() == todo.len() => {
                for (page, &i) in todo.iter().enumerate() {
                    results[i] = Some(
                        render_page(&doc, page, &jobs[i].0, jobs[i].1, &world, body_at[page])
                            .ok_or_else(|| "empty document".to_string()),
                    );
                }
                todo.clear();
            }
            Ok(Err(errors)) => {
                let mut failed: Vec<(usize, String)> = Vec::new();
                for err in errors.iter().filter(|d| d.severity == Severity::Error) {
                    let Some(range) = world.range(err.span) else {
                        continue;
                    };
                    if let Some(pos) = ranges
                        .iter()
                        .position(|r| r.start <= range.start && range.start < r.end)
                        && !failed.iter().any(|(p, _)| *p == pos)
                    {
                        failed.push((pos, describe(std::slice::from_ref(err))));
                    }
                }
                if failed.is_empty() {
                    for &i in &todo {
                        results[i] = Some(render_one_typst(shared, &jobs[i].0, jobs[i].1));
                    }
                    todo.clear();
                } else {
                    for (pos, message) in &failed {
                        results[todo[*pos]] = Some(Err(message.clone()));
                    }
                    let drop: Vec<usize> = failed.iter().map(|(p, _)| todo[*p]).collect();
                    todo.retain(|i| !drop.contains(i));
                }
            }
            _ => {
                for &i in &todo {
                    results[i] = Some(render_one_typst(shared, &jobs[i].0, jobs[i].1));
                }
                todo.clear();
            }
        }
    }
    for &i in &todo {
        results[i] = Some(render_one_typst(shared, &jobs[i].0, jobs[i].1));
    }
    results
        .into_iter()
        .map(|r| r.unwrap_or_else(|| Err("not rendered".to_string())))
        .collect()
}
