use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use comemo::Track;
use typst::World;
use typst::WorldExt;
use typst::diag::{SourceDiagnostic, Warned};
use typst::layout::{Abs, Frame, FrameItem, Point, Transform};
use typst::model::{Document, LateLinkResolver};
use typst::syntax::FileId;
use typst_html::{HtmlDocument, HtmlElement, HtmlFrame, HtmlNode, attr};
use typst_layout::PagedDocument;

use crate::doc::Good;
use crate::world::DocWorld;
use crate::{ExportError, ExportFormat, Inner, PdfStandardChoice, WriteFile};

const MAX_PNG_PIXELS: f64 = 256.0e6;

pub(crate) struct Job<'a> {
    inner: &'a Inner,
    write: WriteFile,
    stops: usize,
    written: usize,
    files: usize,
}

impl<'a> Job<'a> {
    pub(crate) fn new(inner: &'a Inner, write: WriteFile, stops: usize) -> Self {
        Job {
            inner,
            write,
            stops,
            written: 0,
            files: 1,
        }
    }

    fn stopped(&self) -> bool {
        self.inner.export_stops.load(Ordering::SeqCst) != self.stops
    }

    fn go_on(&self) -> Result<(), String> {
        if self.stopped() {
            return Err("cancelled".to_string());
        }
        Ok(())
    }

    pub(crate) fn error(&self, reason: String) -> ExportError {
        ExportError {
            reason: (!self.stopped()).then_some(reason),
            written: self.written,
            files: self.files,
        }
    }

    fn save(&mut self, files: &[(PathBuf, Vec<u8>)]) -> Result<(), String> {
        let _writing = self.inner.writing.lock();
        self.go_on()?;
        for (path, bytes) in files {
            (self.write)(path, bytes).map_err(|e| at(&e, path))?;
            self.written += 1;
        }
        Ok(())
    }

    fn save_one(&mut self, out: &Path, bytes: Vec<u8>) -> Result<PathBuf, String> {
        self.save(&[(out.to_path_buf(), bytes)])?;
        Ok(out.to_path_buf())
    }
}

fn at(e: &std::io::Error, path: &Path) -> String {
    format!("{e}: {}", path.display())
}

pub(crate) fn export(
    job: &mut Job,
    good: &Good,
    out: &Path,
    format: &ExportFormat,
) -> Result<PathBuf, String> {
    job.go_on()?;
    match format {
        ExportFormat::Pdf { standard, pages } => {
            let bytes = pdf_bytes(good, *standard, *pages)?;
            job.save_one(out, bytes)
        }
        ExportFormat::Png { ppi, pages } => {
            if !(ppi.is_finite() && *ppi > 0.0) {
                return Err(format!("invalid resolution: {ppi} ppi"));
            }
            let ppp = f64::from(*ppi) / 72.0;
            let opts = typst_render::RenderOptions {
                pixel_per_pt: typst::utils::Scalar::new(ppp),
                render_bleed: false,
            };
            write_pages(job, out, &selected(&good.doc, *pages)?, |i| {
                let page = &good.doc.pages()[i];
                let size = page.frame.size();
                if size.x.to_pt() * size.y.to_pt() * ppp * ppp > MAX_PNG_PIXELS {
                    return Err(format!("page {} is too large at {ppi} ppi", i + 1));
                }
                typst_render::render(page, &opts)
                    .encode_png()
                    .map_err(|e| format!("cannot encode PNG: {e}"))
            })
        }
        ExportFormat::Svg { merged, pages } => {
            let opts = typst_svg::SvgOptions::default();
            let pages = selected(&good.doc, *pages)?;
            if *merged {
                let all = pages.len() == good.doc.pages().len();
                let svg = if all {
                    typst_svg::svg_merged(&good.doc, &opts, Abs::zero())
                } else {
                    let subset = pages.iter().map(|&i| good.doc.pages()[i].clone());
                    let doc = PagedDocument::new(subset.collect(), good.doc.info().clone());
                    typst_svg::svg_merged(&doc, &opts, Abs::zero())
                };
                job.save_one(out, svg.into_bytes())
            } else {
                write_pages(job, out, &pages, |i| {
                    Ok(typst_svg::svg(&good.doc.pages()[i], &opts).into_bytes())
                })
            }
        }
        ExportFormat::Html => {
            let (doc, _) = html_document(job.inner, good, false)?;
            let html = typst_html::html(&doc, &typst_html::HtmlOptions::default())
                .map_err(|e| first_error(&e))?;
            job.save_one(out, html.into_bytes())
        }
        ExportFormat::Markdown => {
            let (doc, world) = html_document(job.inner, good, true)?;
            let stem = out.file_stem().unwrap_or_default().to_string_lossy();
            let assets = format!("{stem}-assets");
            let mut md = Markdown {
                doc: &doc,
                world: &world,
                job,
                dir: out.with_file_name(&assets),
                rel: assets,
                files: Vec::new(),
            };
            let body = body(doc.root()).unwrap_or(doc.root());
            let mut text = md.blocks(&body.children, "\n\n")?;
            text.push('\n');
            let (dir, mut files) = (md.dir, md.files);
            if !files.is_empty() {
                std::fs::create_dir_all(&dir).map_err(|e| at(&e, &dir))?;
            }
            files.push((out.to_path_buf(), text.into_bytes()));
            job.files = files.len();
            job.save(&files)?;
            Ok(out.to_path_buf())
        }
        ExportFormat::Text => job.save_one(out, plain_text(&good.doc).into_bytes()),
    }
}

#[cfg(feature = "pdf")]
pub(crate) fn preview_pdf(good: &Good) -> Result<Vec<u8>, String> {
    let options = typst_pdf::PdfOptions {
        tagged: false,
        ..Default::default()
    };
    typst_pdf::pdf(&good.doc, &options).map_err(|e| first_error(&e))
}

#[cfg(not(feature = "pdf"))]
pub(crate) fn preview_pdf(good: &Good) -> Result<Vec<u8>, String> {
    pdf_bytes(good, None, None)
}

#[cfg(feature = "pdf")]
pub(crate) fn pdf_bytes(
    good: &Good,
    standard: Option<PdfStandardChoice>,
    pages: Option<(u32, u32)>,
) -> Result<Vec<u8>, String> {
    use std::num::NonZeroUsize;
    use typst_pdf::PdfStandard as S;
    let mut options = typst_pdf::PdfOptions::default();
    if let Some(standard) = standard {
        let s = match standard {
            PdfStandardChoice::A1b => S::A_1b,
            PdfStandardChoice::A2b => S::A_2b,
            PdfStandardChoice::A2u => S::A_2u,
            PdfStandardChoice::A3b => S::A_3b,
            PdfStandardChoice::A3u => S::A_3u,
            PdfStandardChoice::A4 => S::A_4,
            PdfStandardChoice::Ua1 => S::Ua_1,
        };
        options.standards =
            typst_pdf::PdfStandards::new(&[s]).map_err(|e| e.message().to_string())?;
        options.timestamp = now_utc().map(typst_pdf::Timestamp::new_utc);
    }
    if pages.is_some() {
        let range = selected(&good.doc, pages)?;
        let (a, b) = (range[0] + 1, range[range.len() - 1] + 1);
        options.tagged = false;
        options.page_ranges = Some(typst::layout::PageRanges::new(vec![
            NonZeroUsize::new(a)..=NonZeroUsize::new(b),
        ]));
    }
    typst_pdf::pdf(&good.doc, &options).map_err(|e| first_error(&e))
}

#[cfg(feature = "pdf")]
fn now_utc() -> Option<typst::foundations::Datetime> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    typst::foundations::Datetime::from_ymd_hms(
        i32::try_from(year).ok()?,
        month as u8,
        day as u8,
        (rem / 3600) as u8,
        (rem / 60 % 60) as u8,
        (rem % 60) as u8,
    )
}

#[cfg(not(feature = "pdf"))]
pub(crate) fn pdf_bytes(
    _: &Good,
    _: Option<PdfStandardChoice>,
    _: Option<(u32, u32)>,
) -> Result<Vec<u8>, String> {
    Err("PDF export is not compiled in (enable the `pdf` feature)".to_string())
}

fn first_error(errors: &[SourceDiagnostic]) -> String {
    errors
        .first()
        .map_or_else(|| "export failed".to_string(), |e| e.message.to_string())
}

fn selected(doc: &PagedDocument, pages: Option<(u32, u32)>) -> Result<Vec<usize>, String> {
    let n = doc.pages().len();
    let (a, b) = pages.unwrap_or((1, n as u32));
    let list: Vec<usize> = (a.max(1)..=b.min(n as u32))
        .map(|p| p as usize - 1)
        .collect();
    if list.is_empty() {
        Err(format!("pages {a}–{b} are not in the document ({n} pages)"))
    } else {
        Ok(list)
    }
}

fn write_pages(
    job: &mut Job,
    out: &Path,
    pages: &[usize],
    mut bytes: impl FnMut(usize) -> Result<Vec<u8>, String>,
) -> Result<PathBuf, String> {
    if let [one] = pages {
        return job.save_one(out, bytes(*one)?);
    }
    job.files = pages.len();
    let mut first = None;
    for &i in pages {
        job.go_on()?;
        let mut name = OsString::from(out.file_stem().unwrap_or_default());
        name.push(format!("-{}", i + 1));
        if let Some(ext) = out.extension() {
            name.push(".");
            name.push(ext);
        }
        let path = job.save_one(&out.with_file_name(name), bytes(i)?)?;
        first.get_or_insert(path);
    }
    first.ok_or_else(|| "no pages to export".to_string())
}

fn html_document(
    inner: &Inner,
    good: &Good,
    frames: bool,
) -> Result<(HtmlDocument, DocWorld), String> {
    inner.html_compiles.fetch_add(1, Ordering::Relaxed);
    let text = good.world.main_source().text();
    let text = if frames {
        format!(
            "#show math.equation: it => if it.block {{ html.frame(it) }} else {{ box(html.frame(it)) }}\n{text}"
        )
    } else {
        text.to_string()
    };
    let world = good.world.for_html(text);
    let Warned { output, .. } = typst::compile::<HtmlDocument>(&world);
    let doc = output.map_err(|e| format!("HTML compile failed: {}", first_error(&e)))?;
    Ok((doc, world))
}

fn body(root: &HtmlElement) -> Option<&HtmlElement> {
    root.children.iter().find_map(|n| match n {
        HtmlNode::Element(e) if e.tag.resolve().as_str() == "body" => Some(e),
        _ => None,
    })
}

fn tag(e: &HtmlElement) -> String {
    e.tag.resolve().as_str().to_string()
}

fn has_role(e: &HtmlElement, role: &str) -> bool {
    e.attrs.get(attr::role).is_some_and(|r| r == role)
}

fn is_block(e: &HtmlElement) -> bool {
    matches!(
        tag(e).as_str(),
        "p" | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "pre"
            | "table"
            | "blockquote"
            | "hr"
            | "div"
            | "section"
            | "figure"
            | "figcaption"
            | "dl"
            | "dt"
            | "dd"
            | "nav"
            | "article"
            | "main"
            | "header"
            | "footer"
            | "aside"
    )
}

fn text_of(nodes: &[HtmlNode], out: &mut String) {
    for node in nodes {
        match node {
            HtmlNode::Text(t, _) => out.push_str(t),
            HtmlNode::Element(e) if tag(e) == "br" => out.push('\n'),
            HtmlNode::Element(e) => text_of(&e.children, out),
            HtmlNode::Tag(_) | HtmlNode::Frame(_) => {}
        }
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn escape_starts(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 1);
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let at = line.len() - line.trim_start().len();
        let start = line.split_whitespace().next().unwrap_or_default();
        let number = start.strip_suffix(['.', ')']).unwrap_or_default();
        let mark = if matches!(start, "-" | "+")
            || (1..7).contains(&start.len()) && start.bytes().all(|b| b == b'#')
        {
            Some(at)
        } else if (1..10).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit()) {
            Some(at + number.len())
        } else {
            None
        };
        let (a, b) = line.split_at(mark.unwrap_or(0));
        out.push_str(a);
        if mark.is_some() {
            out.push('\\');
        }
        out.push_str(b);
    }
    out
}

fn fence(code: &str, min: usize) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in code.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    "`".repeat((longest + 1).max(min))
}

fn url(href: &str) -> String {
    if href.contains([' ', '(', ')', '<', '>']) {
        format!("<{}>", href.replace('<', "%3C").replace('>', "%3E"))
    } else {
        href.to_string()
    }
}

fn indent(text: &str, first: &str, rest: &str) -> String {
    let mut out = String::new();
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if !line.is_empty() {
            out.push_str(if i == 0 { first } else { rest });
        } else if i == 0 {
            out.push_str(first.trim_end());
        }
        out.push_str(line);
    }
    out
}

struct Markdown<'a> {
    job: &'a Job<'a>,
    doc: &'a HtmlDocument,
    world: &'a DocWorld,
    dir: PathBuf,
    rel: String,
    files: Vec<(PathBuf, Vec<u8>)>,
}

impl Markdown<'_> {
    fn blocks(&mut self, nodes: &[HtmlNode], sep: &str) -> Result<String, String> {
        let mut parts = Vec::new();
        let mut run = Vec::new();
        for node in nodes {
            match node {
                HtmlNode::Element(e) if is_block(e) => {
                    parts.push(escape_starts(self.inline(&run)?.trim()));
                    run.clear();
                    parts.push(self.block(e)?);
                }
                _ => run.push(node.clone()),
            }
        }
        parts.push(escape_starts(self.inline(&run)?.trim()));
        parts.retain(|p| !p.is_empty());
        Ok(parts.join(sep))
    }

    fn block(&mut self, e: &HtmlElement) -> Result<String, String> {
        let t = tag(e);
        Ok(match t.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = t[1..]
                    .parse::<usize>()
                    .unwrap_or(1)
                    .saturating_sub(1)
                    .max(1);
                format!("{} {}", "#".repeat(level), self.inline(&e.children)?.trim())
            }
            "hr" => "---".to_string(),
            "pre" => {
                let mut code = String::new();
                text_of(&e.children, &mut code);
                let lang = e
                    .children
                    .iter()
                    .find_map(|n| match n {
                        HtmlNode::Element(c) => c
                            .attrs
                            .get(typst_html::HtmlAttr::constant("data-lang"))
                            .cloned(),
                        _ => None,
                    })
                    .unwrap_or_default();
                let f = fence(&code, 3);
                format!("{f}{lang}\n{}\n{f}", code.trim_end_matches('\n'))
            }
            "ul" | "ol" => self.list(e, t == "ol")?,
            "table" => self.table(e)?,
            "blockquote" => {
                let inner = self.blocks(&e.children, "\n\n")?;
                indent(&inner, "> ", "> ")
                    .lines()
                    .map(|l| if l.is_empty() { ">" } else { l })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            "section" if has_role(e, "doc-endnotes") => self.endnotes(e)?,
            "dt" => format!("**{}**", self.inline(&e.children)?.trim()),
            _ => self.blocks(&e.children, "\n\n")?,
        })
    }

    fn list(&mut self, e: &HtmlElement, ordered: bool) -> Result<String, String> {
        let mut n: i64 = e
            .attrs
            .get(attr::start)
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let mut items = Vec::new();
        for node in &e.children {
            let HtmlNode::Element(li) = node else {
                continue;
            };
            if tag(li) != "li" {
                continue;
            }
            if let Some(v) = li.attrs.get(attr::value).and_then(|s| s.parse().ok()) {
                n = v;
            }
            let marker = if ordered {
                format!("{n}. ")
            } else {
                "- ".to_string()
            };
            n += 1;
            let body = self.blocks(&li.children, "\n")?;
            items.push(indent(&body, &marker, &" ".repeat(marker.len())));
        }
        Ok(items.join("\n"))
    }

    fn table(&mut self, e: &HtmlElement) -> Result<String, String> {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut stack = vec![e];
        let mut order = Vec::new();
        while let Some(el) = stack.pop() {
            for node in el.children.iter().rev() {
                if let HtmlNode::Element(c) = node {
                    match tag(c).as_str() {
                        "thead" | "tbody" | "tfoot" => stack.push(c),
                        "tr" => order.push(c),
                        _ => {}
                    }
                }
            }
        }
        order.reverse();
        for tr in order {
            let mut row = Vec::new();
            for node in &tr.children {
                if let HtmlNode::Element(cell) = node
                    && matches!(tag(cell).as_str(), "td" | "th")
                {
                    row.push(self.blocks(&cell.children, "<br>")?.replace('\n', " "));
                }
            }
            rows.push(row);
        }
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return Ok(String::new());
        }
        let line = |row: &[String]| {
            let mut s = String::from("|");
            for i in 0..cols {
                let _ = write!(s, " {} |", row.get(i).map_or("", String::as_str));
            }
            s
        };
        let mut out = vec![line(&rows[0]), line(&vec!["---".to_string(); cols])];
        out.extend(rows[1..].iter().map(|r| line(r)));
        Ok(out.join("\n"))
    }

    fn endnotes(&mut self, e: &HtmlElement) -> Result<String, String> {
        let mut items = Vec::new();
        let mut stack = vec![e];
        while let Some(el) = stack.pop() {
            for node in el.children.iter().rev() {
                let HtmlNode::Element(c) = node else { continue };
                if tag(c) == "li" {
                    let label = backlink(c).unwrap_or_else(|| (items.len() + 1).to_string());
                    let body = self.blocks(&c.children, "\n\n")?;
                    items.push((label, body));
                } else {
                    stack.push(c);
                }
            }
        }
        items.reverse();
        Ok(items
            .into_iter()
            .map(|(label, body)| indent(&body, &format!("[^{label}]: "), "    "))
            .collect::<Vec<_>>()
            .join("\n"))
    }

    fn inline(&mut self, nodes: &[HtmlNode]) -> Result<String, String> {
        let mut out = String::new();
        for node in nodes {
            match node {
                HtmlNode::Tag(_) => {}
                HtmlNode::Text(t, _) => out.push_str(&escape(t)),
                HtmlNode::Frame(frame) => out.push_str(&self.frame(frame)?),
                HtmlNode::Element(e) => out.push_str(&self.inline_element(e)?),
            }
        }
        Ok(out)
    }

    fn inline_element(&mut self, e: &HtmlElement) -> Result<String, String> {
        let wrap = |this: &mut Self, mark: &str| -> Result<String, String> {
            let inner = this.inline(&e.children)?;
            Ok(format!("{mark}{inner}{mark}"))
        };
        if has_role(e, "doc-noteref") {
            let mut label = String::new();
            text_of(&e.children, &mut label);
            return Ok(format!("[^{}]", label.trim()));
        }
        if has_role(e, "doc-backlink") {
            return Ok(String::new());
        }
        Ok(match tag(e).as_str() {
            "strong" | "b" => wrap(self, "**")?,
            "em" | "i" => wrap(self, "*")?,
            "s" | "del" => wrap(self, "~~")?,
            "br" => "\\\n".to_string(),
            "code" => {
                let mut code = String::new();
                text_of(&e.children, &mut code);
                let f = fence(&code, 1);
                let pad = if code.starts_with('`') || code.ends_with('`') {
                    " "
                } else {
                    ""
                };
                format!("{f}{pad}{code}{pad}{f}")
            }
            "a" => {
                let text = self.inline(&e.children)?;
                match e.attrs.get(attr::href) {
                    Some(href) => format!("[{text}]({})", url(href)),
                    None => text,
                }
            }
            "img" => {
                let alt = e.attrs.get(attr::alt).map_or("", |a| a.as_str());
                let src = e.attrs.get(attr::src).map_or("", |s| s.as_str());
                format!("![{}]({})", escape(alt), url(src))
            }
            "sup" => format!("<sup>{}</sup>", self.inline(&e.children)?),
            "sub" => format!("<sub>{}</sub>", self.inline(&e.children)?),
            _ if is_block(e) => self.block(e)?,
            _ => self.inline(&e.children)?,
        })
    }

    fn frame(&mut self, frame: &HtmlFrame) -> Result<String, String> {
        self.job.go_on()?;
        let resolver = LateLinkResolver::new(None, self.doc.introspector().as_ref());
        let svg = typst_svg::svg_in_html(
            &frame.inner,
            frame.text_size,
            false,
            None,
            "",
            &[],
            resolver.track(),
        );
        let name = format!("eq-{}.svg", self.files.len() + 1);
        self.files.push((self.dir.join(&name), svg.into_bytes()));
        let alt = frame_source(self.world, &frame.inner).unwrap_or_default();
        Ok(format!(
            "![{}]({})",
            escape(&alt),
            url(&format!("{}/{name}", self.rel))
        ))
    }
}

fn backlink(e: &HtmlElement) -> Option<String> {
    for node in &e.children {
        let HtmlNode::Element(c) = node else { continue };
        if has_role(c, "doc-backlink") {
            let mut s = String::new();
            text_of(&c.children, &mut s);
            return Some(s.trim().to_string());
        }
        if let Some(found) = backlink(c) {
            return Some(found);
        }
    }
    None
}

fn frame_source(world: &DocWorld, frame: &Frame) -> Option<String> {
    let mut found: Option<(FileId, std::ops::Range<usize>)> = None;
    each_text(frame, Transform::identity(), &mut |_, text| {
        for glyph in &text.glyphs {
            let Some(id) = glyph.span.0.id() else {
                continue;
            };
            if found.as_ref().is_some_and(|f| f.0 != id) {
                continue;
            }
            if let Some(r) = world.range(glyph.span.0) {
                found = Some(match found.take() {
                    Some((_, old)) => (id, old.start.min(r.start)..old.end.max(r.end)),
                    None => (id, r),
                });
            }
        }
    });
    let (id, range) = found?;
    let source = world.source(id).ok()?;
    let text = source.text().get(range)?;
    Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn each_text(frame: &Frame, ts: Transform, f: &mut impl FnMut(Point, &typst::text::TextItem)) {
    for (pos, item) in frame.items() {
        match item {
            FrameItem::Group(group) => {
                let inner =
                    ts.pre_concat(Transform::translate(pos.x, pos.y).pre_concat(group.transform));
                each_text(&group.frame, inner, f);
            }
            FrameItem::Text(text) => f(pos.transform(ts), text),
            _ => {}
        }
    }
}

fn plain_text(doc: &PagedDocument) -> String {
    let mut out = String::new();
    for (i, page) in doc.pages().iter().enumerate() {
        if i > 0 {
            out.push_str("\n\n");
        }
        let mut last: Option<(f64, f64, f64)> = None;
        each_text(&page.frame, Transform::identity(), &mut |pos, text| {
            let (x, y) = (pos.x.to_pt(), pos.y.to_pt());
            let size = text.size.to_pt();
            match last {
                Some((_, ly, ls)) if (y - ly).abs() > size.max(ls) => out.push('\n'),
                Some((lx, _, _)) if x - lx > size * 0.1 && !out.ends_with(' ') => out.push(' '),
                _ => {}
            }
            out.push_str(&text.text);
            last = Some((x + text.width().to_pt(), y, size));
        });
    }
    out.push('\n');
    out
}

#[cfg(all(test, feature = "pdf"))]
mod tests {
    #[test]
    fn now_utc_is_a_plausible_datetime() {
        let now = super::now_utc().expect("system clock after 1970");
        assert!(now.year().is_some_and(|y| y >= 2025));
        assert!(now.month().is_some_and(|m| (1..=12).contains(&m)));
        assert!(now.hour().is_some_and(|h| h < 24));
    }
}
