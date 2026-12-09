use hayro::hayro_interpret::font::Glyph;
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache,
    InterpreterSettings, Paint, PathDrawMode, SoftMask, TransformExt, interpret_page,
};
use hayro::hayro_syntax::page::Page;
use hayro::vello_cpu::kurbo::{Affine, BezPath, Point, Rect, Shape};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[derive(Clone, Debug, PartialEq)]
pub struct PageChar {
    pub byte_start: usize,
    pub byte_end: usize,
    pub rect: [f32; 4],
    pub line_idx: usize,
    pub is_newline: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageLine {
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_start: usize,
    pub char_end: usize,
    pub rect: [f32; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    pub page_size_pt: [f32; 2],
    pub text: String,
    pub chars: Vec<PageChar>,
    pub lines: Vec<PageLine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPos {
    pub page_idx: usize,
    pub char_idx: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSelection {
    pub anchor: TextPos,
    pub cursor: TextPos,
}

impl TextSelection {
    pub fn ordered(self) -> (TextPos, TextPos) {
        if self.anchor <= self.cursor {
            (self.anchor, self.cursor)
        } else {
            (self.cursor, self.anchor)
        }
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.cursor
    }

    pub fn page_char_range(self, page_idx: usize, page_chars: usize) -> Option<Range<usize>> {
        if self.is_empty() {
            return None;
        }
        let (a, b) = self.ordered();
        if page_idx < a.page_idx || page_idx > b.page_idx {
            return None;
        }
        let start = if page_idx == a.page_idx {
            a.char_idx.min(page_chars)
        } else {
            0
        };
        let end = if page_idx == b.page_idx {
            b.char_idx.min(page_chars)
        } else {
            page_chars
        };
        (start < end).then_some(start..end)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfSearchMatch {
    pub page_idx: usize,
    pub char_range: Range<usize>,
}

impl PageText {
    pub fn has_text(&self) -> bool {
        self.text.chars().any(|c| !c.is_whitespace())
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn slice_for_char_range(&self, range: Range<usize>) -> &str {
        if self.chars.is_empty() || range.start >= range.end || range.start >= self.chars.len() {
            return "";
        }
        let start = self.chars[range.start].byte_start;
        let end_idx = range.end.min(self.chars.len()) - 1;
        let end = self.chars[end_idx].byte_end;
        self.text.get(start..end).unwrap_or("")
    }

    pub fn rects_for_char_range(&self, range: Range<usize>) -> Vec<[f32; 4]> {
        if self.chars.is_empty() || range.start >= range.end || range.start >= self.chars.len() {
            return Vec::new();
        }
        let end = range.end.min(self.chars.len());
        let mut rects = Vec::new();
        let mut cur_line: Option<usize> = None;
        let mut cur_rect = [0.0f32; 4];
        for c in &self.chars[range.start..end] {
            if c.is_newline {
                continue;
            }
            match cur_line {
                Some(line) if line == c.line_idx => {
                    cur_rect[0] = cur_rect[0].min(c.rect[0]);
                    cur_rect[1] = cur_rect[1].min(c.rect[1]);
                    cur_rect[2] = cur_rect[2].max(c.rect[2]);
                    cur_rect[3] = cur_rect[3].max(c.rect[3]);
                }
                _ => {
                    if cur_line.is_some() {
                        rects.push(cur_rect);
                    }
                    cur_line = Some(c.line_idx);
                    cur_rect = c.rect;
                }
            }
        }
        if cur_line.is_some() {
            rects.push(cur_rect);
        }
        rects
    }

    pub fn hit_test(&self, pt: [f32; 2]) -> Option<usize> {
        if self.lines.is_empty() || self.chars.is_empty() {
            return None;
        }
        let mut best_line = 0usize;
        let mut best_dist = (f32::INFINITY, f32::INFINITY);
        for (idx, line) in self.lines.iter().enumerate() {
            let dy = if pt[1] < line.rect[1] {
                line.rect[1] - pt[1]
            } else if pt[1] > line.rect[3] {
                pt[1] - line.rect[3]
            } else {
                0.0
            };
            let dx = if pt[0] < line.rect[0] {
                line.rect[0] - pt[0]
            } else if pt[0] > line.rect[2] {
                pt[0] - line.rect[2]
            } else {
                0.0
            };
            let key = (dy, dx);
            if key < best_dist {
                best_dist = key;
                best_line = idx;
            }
        }
        let line = &self.lines[best_line];
        let mut end = line.char_end.min(self.chars.len());
        while end > line.char_start && self.chars[end - 1].is_newline {
            end -= 1;
        }
        if end <= line.char_start {
            return Some(line.char_start);
        }
        for (idx, c) in self
            .chars
            .iter()
            .enumerate()
            .take(end)
            .skip(line.char_start)
        {
            let mid = 0.5 * (c.rect[0] + c.rect[2]);
            if pt[0] < mid {
                return Some(idx);
            }
        }
        Some(end)
    }

    pub fn point_on_text(&self, pt: [f32; 2]) -> bool {
        self.lines.iter().any(|l| {
            pt[0] >= l.rect[0] - 2.0
                && pt[0] <= l.rect[2] + 2.0
                && pt[1] >= l.rect[1] - 1.0
                && pt[1] <= l.rect[3] + 1.0
        })
    }

    pub fn word_range_at(&self, char_idx: usize) -> Range<usize> {
        if self.chars.is_empty() {
            return 0..0;
        }
        let mut idx = char_idx.min(self.chars.len() - 1);
        if self.chars[idx].is_newline && idx > 0 {
            idx -= 1;
        }
        let ch = self.char_at(idx);
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        if is_word(ch) {
            let mut start = idx;
            while start > 0 && !self.chars[start - 1].is_newline && is_word(self.char_at(start - 1))
            {
                start -= 1;
            }
            let mut end = idx + 1;
            while end < self.chars.len()
                && !self.chars[end].is_newline
                && is_word(self.char_at(end))
            {
                end += 1;
            }
            start..end
        } else if ch.is_whitespace() && !self.chars[idx].is_newline {
            let mut start = idx;
            while start > 0
                && !self.chars[start - 1].is_newline
                && self.char_at(start - 1).is_whitespace()
            {
                start -= 1;
            }
            let mut end = idx + 1;
            while end < self.chars.len()
                && !self.chars[end].is_newline
                && self.char_at(end).is_whitespace()
            {
                end += 1;
            }
            start..end
        } else {
            idx..(idx + 1).min(self.chars.len())
        }
    }

    pub fn line_range_at(&self, char_idx: usize) -> Range<usize> {
        if self.lines.is_empty() || self.chars.is_empty() {
            return 0..0;
        }
        let clamped = char_idx.min(self.chars.len() - 1);
        let line_idx = self.chars[clamped].line_idx.min(self.lines.len() - 1);
        let line = &self.lines[line_idx];
        let mut end = line.char_end.min(self.chars.len());
        while end > line.char_start && self.chars[end - 1].is_newline {
            end -= 1;
        }
        line.char_start..end
    }

    fn char_at(&self, idx: usize) -> char {
        let c = &self.chars[idx];
        self.text[c.byte_start..c.byte_end]
            .chars()
            .next()
            .unwrap_or('\0')
    }

    pub fn rect_to_screen(
        rect_pt: [f32; 4],
        page_rect: egui::Rect,
        page_size_pt: [f32; 2],
    ) -> egui::Rect {
        let sx = page_rect.width() / page_size_pt[0].max(1.0);
        let sy = page_rect.height() / page_size_pt[1].max(1.0);
        egui::Rect::from_min_max(
            egui::pos2(
                page_rect.left() + rect_pt[0] * sx,
                page_rect.top() + rect_pt[1] * sy,
            ),
            egui::pos2(
                page_rect.left() + rect_pt[2] * sx,
                page_rect.top() + rect_pt[3] * sy,
            ),
        )
    }

    pub fn screen_to_pt(
        pos: egui::Pos2,
        page_rect: egui::Rect,
        page_size_pt: [f32; 2],
    ) -> [f32; 2] {
        let sx = page_size_pt[0].max(1.0) / page_rect.width().max(1.0);
        let sy = page_size_pt[1].max(1.0) / page_rect.height().max(1.0);
        [
            (pos.x - page_rect.left()) * sx,
            (pos.y - page_rect.top()) * sy,
        ]
    }
}

pub fn search_page_text(page: &PageText, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    if query.is_empty() || page.chars.is_empty() {
        return Vec::new();
    }
    if case_sensitive {
        return page
            .text
            .match_indices(query)
            .filter_map(|(b, s)| byte_span_to_char_range(page, b, b + s.len()))
            .collect();
    }
    if page.text.is_ascii() && query.is_ascii() {
        let hay = page.text.to_ascii_lowercase();
        let needle = query.to_ascii_lowercase();
        return hay
            .match_indices(&needle)
            .filter_map(|(b, _)| byte_span_to_char_range(page, b, b + needle.len()))
            .collect();
    }
    let needle = query.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hay = String::with_capacity(page.text.len());
    let mut byte_to_orig_char: Vec<(usize, usize)> = Vec::with_capacity(page.chars.len());
    for (orig_idx, ch) in page.text.chars().enumerate() {
        for lc in ch.to_lowercase() {
            byte_to_orig_char.push((hay.len(), orig_idx));
            hay.push(lc);
        }
    }
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = hay[from..].find(&needle) {
        let start_b = from + rel;
        let end_b = start_b + needle.len();
        let c_start_pos = byte_to_orig_char.partition_point(|&(b, _)| b < start_b);
        let c_end_pos = byte_to_orig_char.partition_point(|&(b, _)| b < end_b);
        if c_start_pos < byte_to_orig_char.len() && c_end_pos > c_start_pos {
            let cs = byte_to_orig_char[c_start_pos].1;
            let ce = byte_to_orig_char[c_end_pos - 1].1 + 1;
            if cs < ce && ce <= page.chars.len() {
                out.push(cs..ce);
            }
        }
        from = end_b.max(start_b + 1);
    }
    out
}

fn byte_span_to_char_range(page: &PageText, start_b: usize, end_b: usize) -> Option<Range<usize>> {
    let cs = page
        .chars
        .binary_search_by_key(&start_b, |c| c.byte_start)
        .ok()?;
    let ce = page.chars.partition_point(|c| c.byte_end <= end_b);
    (cs < ce).then_some(cs..ce)
}

pub fn extract_page_text<'a>(
    page: &'a Page<'a>,
    cache: &InterpreterCache<'a>,
) -> Result<PageText, String> {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let (pw_pt, ph_pt) = page.render_dimensions();
        let page_size_pt = [pw_pt.max(1.0), ph_pt.max(1.0)];
        let initial_transform = page.initial_transform(true).to_kurbo();
        let mut context = Context::new(
            initial_transform,
            Rect::new(0.0, 0.0, page_size_pt[0] as f64, page_size_pt[1] as f64),
            cache,
            page.xref(),
            InterpreterSettings::default(),
        );
        let mut collector = TextCollector {
            page_size_pt,
            raw: Vec::new(),
        };
        interpret_page(page, &mut context, &mut collector);
        build_page_text(page_size_pt, collector.raw)
    }));
    match res {
        Ok(pt) => Ok(pt),
        Err(_) => Err("PDF text extractor failed unexpectedly".into()),
    }
}

struct RawGlyph {
    text: String,
    rect: [f32; 4],
    baseline_y: f32,
    font_size_pt: f32,
    origin: [f32; 2],
}

struct TextCollector {
    page_size_pt: [f32; 2],
    raw: Vec<RawGlyph>,
}

impl Device<'_> for TextCollector {
    fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}

    fn set_blend_mode(&mut self, _: BlendMode) {}

    fn draw_path(&mut self, _: &BezPath, _: Affine, _: &Paint<'_>, _: &PathDrawMode) {}

    fn push_clip_path(&mut self, _: &ClipPath) {}

    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}

    fn draw_image(&mut self, _: Image<'_, '_>, _: Affine) {}

    fn pop_clip_path(&mut self) {}

    fn pop_transparency_group(&mut self) {}

    fn draw_glyph(
        &mut self,
        glyph: &Glyph<'_>,
        transform: Affine,
        glyph_transform: Affine,
        _: &Paint<'_>,
        _: &GlyphDrawMode,
    ) {
        let Some(bf) = glyph.as_unicode() else {
            return;
        };
        let s: String = match bf {
            BfString::Char(c) => {
                if c == '\0' {
                    return;
                }
                c.to_string()
            }
            BfString::String(s) => s.chars().filter(|&c| c != '\0').collect(),
        };
        if s.is_empty() {
            return;
        }
        let total = transform * glyph_transform;
        let origin_pt = total * Point::new(0.0, 0.0);
        let origin = [origin_pt.x as f32, origin_pt.y as f32];
        if let Some(prev) = self.raw.last()
            && prev.text == s
            && (prev.origin[0] - origin[0]).abs() < 0.05
            && (prev.origin[1] - origin[1]).abs() < 0.05
        {
            return;
        }
        let is_ws = s.trim().is_empty();
        let adv = match glyph {
            Glyph::Outline(o) => match o.advance_width() {
                Some(w) if w > 0.0 => w,
                _ if is_ws => 280.0,
                _ => {
                    let bb = o.outline().bounding_box();
                    if bb.width() > 0.0 {
                        bb.x1 as f32
                    } else {
                        500.0
                    }
                }
            },
            Glyph::Type3(_) => {
                if is_ws {
                    280.0
                } else {
                    500.0
                }
            }
        };
        let up = total * Point::new(0.0, 1000.0);
        let font_size_pt = ((up.x - origin_pt.x).hypot(up.y - origin_pt.y) as f32).max(1.0);
        let w_em = adv.max(1.0) as f64;
        let pts = [
            total * Point::new(0.0, -220.0),
            total * Point::new(w_em, -220.0),
            total * Point::new(0.0, 880.0),
            total * Point::new(w_em, 880.0),
        ];
        let x0 = pts.iter().map(|p| p.x).fold(f64::INFINITY, f64::min) as f32;
        let y0 = pts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min) as f32;
        let x1 = pts.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max) as f32;
        let y1 = pts.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max) as f32;
        let x0 = x0.clamp(0.0, self.page_size_pt[0]);
        let y0 = y0.clamp(0.0, self.page_size_pt[1]);
        let x1 = x1.clamp(x0, self.page_size_pt[0]);
        let y1 = y1.clamp(y0, self.page_size_pt[1]);
        self.raw.push(RawGlyph {
            text: s,
            rect: [x0, y0, x1, y1],
            baseline_y: origin[1],
            font_size_pt,
            origin,
        });
    }
}

fn build_page_text(page_size_pt: [f32; 2], raw: Vec<RawGlyph>) -> PageText {
    if raw.is_empty() {
        return PageText {
            page_size_pt,
            ..Default::default()
        };
    }

    let mut grouped: Vec<Vec<RawGlyph>> = Vec::new();
    let mut cur_y = 0.0f32;
    let mut cur_fs = 0.0f32;
    let mut last_x0 = 0.0f32;

    for g in raw {
        let same_line = if let Some(last_line) = grouped.last()
            && !last_line.is_empty()
        {
            let fs = cur_fs.max(g.font_size_pt);
            let tol = (fs * 0.45).max(2.5);
            (g.baseline_y - cur_y).abs() <= tol && g.rect[0] >= last_x0 - fs * 2.0
        } else {
            false
        };
        if same_line {
            cur_fs = cur_fs.max(g.font_size_pt);
            last_x0 = g.rect[0];
            if let Some(line) = grouped.last_mut() {
                line.push(g);
            }
        } else {
            cur_y = g.baseline_y;
            cur_fs = g.font_size_pt;
            last_x0 = g.rect[0];
            grouped.push(vec![g]);
        }
    }

    for line in &mut grouped {
        line.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    }

    let mut text = String::new();
    let mut chars = Vec::new();
    let mut lines = Vec::new();

    for (line_idx, glyphs) in grouped.into_iter().enumerate() {
        let line_byte_start = text.len();
        let line_char_start = chars.len();
        let mut line_rect = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];

        let mut prev_end_x: Option<f32> = None;
        let mut prev_was_space = false;
        let mut prev_fs = 0.0f32;

        for g in glyphs {
            let g_starts_ws = g.text.chars().next().is_some_and(char::is_whitespace);
            if let Some(px) = prev_end_x {
                let gap = g.rect[0] - px;
                let thresh = prev_fs.min(g.font_size_pt).max(4.0) * 0.22;
                if !prev_was_space && !g_starts_ws && gap > thresh {
                    let sx0 = px.min(g.rect[0]);
                    let sx1 = g.rect[0].max(px);
                    let r = [sx0, g.rect[1], sx1, g.rect[3]];
                    push_char(&mut text, &mut chars, ' ', r, line_idx, false);
                    extend_rect(&mut line_rect, r);
                }
            }

            let n_chars = g.text.chars().count().max(1);
            let gw = (g.rect[2] - g.rect[0]) / n_chars as f32;
            for (ci, ch) in g.text.chars().enumerate() {
                let cx0 = g.rect[0] + gw * ci as f32;
                let cx1 = if ci + 1 == n_chars {
                    g.rect[2]
                } else {
                    g.rect[0] + gw * (ci + 1) as f32
                };
                let r = [cx0, g.rect[1], cx1, g.rect[3]];
                push_char(&mut text, &mut chars, ch, r, line_idx, false);
                extend_rect(&mut line_rect, r);
            }

            prev_end_x = Some(g.rect[2]);
            prev_was_space = g.text.chars().last().is_some_and(char::is_whitespace);
            prev_fs = g.font_size_pt;
        }

        if line_rect[0].is_infinite() {
            line_rect = [0.0, 0.0, 0.0, 0.0];
        }

        let nl_rect = [line_rect[2], line_rect[1], line_rect[2], line_rect[3]];
        push_char(&mut text, &mut chars, '\n', nl_rect, line_idx, true);

        lines.push(PageLine {
            byte_start: line_byte_start,
            byte_end: text.len(),
            char_start: line_char_start,
            char_end: chars.len(),
            rect: line_rect,
        });
    }

    if text.ends_with('\n') && chars.last().is_some_and(|c| c.is_newline) {
        text.pop();
        chars.pop();
        if let Some(last) = lines.last_mut() {
            last.byte_end = text.len();
            last.char_end = chars.len();
        }
    }

    PageText {
        page_size_pt,
        text,
        chars,
        lines,
    }
}

fn push_char(
    text: &mut String,
    chars: &mut Vec<PageChar>,
    ch: char,
    rect: [f32; 4],
    line_idx: usize,
    is_newline: bool,
) {
    let byte_start = text.len();
    text.push(ch);
    let byte_end = text.len();
    chars.push(PageChar {
        byte_start,
        byte_end,
        rect,
        line_idx,
        is_newline,
    });
}

fn extend_rect(dst: &mut [f32; 4], src: [f32; 4]) {
    dst[0] = dst[0].min(src[0]);
    dst[1] = dst[1].min(src[1]);
    dst[2] = dst[2].max(src[2]);
    dst[3] = dst[3].max(src[3]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::render::parse_pdf_meta;

    fn multi_line_pdf_bytes() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n");
        let mut offsets = Vec::new();

        offsets.push(out.len());
        out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

        offsets.push(out.len());
        out.extend_from_slice(
            b"2 0 obj\n<< /Type /Pages /Kids [4 0 R 6 0 R] /Count 2 >>\nendobj\n",
        );

        offsets.push(out.len());
        out.extend_from_slice(
            b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
        );

        let pages = [
            "BT /F1 20 Tf 56 700 Td (Alpha Beta) Tj ET \
             BT /F1 14 Tf 56 660 Td [(Hello) -350 (World)] TJ ET",
            "BT /F1 20 Tf 56 700 Td (Second Page) Tj ET \
             BT /F1 14 Tf 56 660 Td (Beta appears again) Tj ET",
        ];

        for (i, stream) in pages.iter().enumerate() {
            let pid = 4 + i * 2;
            let sid = pid + 1;
            offsets.push(out.len());
            out.extend_from_slice(
                format!(
                    "{pid} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {sid} 0 R >>\nendobj\n"
                )
                .as_bytes(),
            );
            offsets.push(out.len());
            out.extend_from_slice(
                format!(
                    "{sid} 0 obj\n<< /Length {} >>\nstream\n{stream}\nendstream\nendobj\n",
                    stream.len()
                )
                .as_bytes(),
            );
        }

        let xref_pos = out.len();
        let count = offsets.len() + 1;
        out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
        for off in offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n")
                .as_bytes(),
        );
        out
    }

    #[test]
    fn extracts_lines_words_synthetic_spaces_and_bounding_boxes() {
        let (pdf, _) = parse_pdf_meta(multi_line_pdf_bytes()).expect("valid pdf");
        let cache = InterpreterCache::new();
        let p0 = extract_page_text(&pdf.pages()[0], &cache).expect("extract p0");
        let p1 = extract_page_text(&pdf.pages()[1], &cache).expect("extract p1");

        assert_eq!(p0.page_size_pt, [612.0, 792.0]);
        assert_eq!(p0.text, "Alpha Beta\nHello World");
        assert_eq!(p0.chars.len(), p0.text.chars().count());
        assert_eq!(p0.lines.len(), 2);

        assert!(p0.lines[0].rect[1] < p0.lines[1].rect[1]);
        assert!(p0.lines[0].rect[0] >= 55.0 && p0.lines[0].rect[0] <= 57.0);
        assert!(p0.lines[0].rect[2] > p0.lines[0].rect[0]);

        assert_eq!(p1.text, "Second Page\nBeta appears again");
        assert_eq!(p1.chars.len(), p1.text.chars().count());

        let m0 = search_page_text(&p0, "beta", false);
        assert_eq!(m0, vec![6..10]);
        assert_eq!(p0.slice_for_char_range(m0[0].clone()), "Beta");

        let m0_cs = search_page_text(&p0, "beta", true);
        assert!(m0_cs.is_empty());

        let m1 = search_page_text(&p1, "beta", false);
        assert_eq!(m1, vec![12..16]);
        assert_eq!(p1.slice_for_char_range(m1[0].clone()), "Beta");

        let rects = p0.rects_for_char_range(0..p0.chars.len());
        assert_eq!(rects.len(), 2);
        assert!(rects[0][1] < rects[1][1]);
    }

    #[test]
    fn hit_test_word_and_line_selection_and_cross_page_ranges() {
        let (pdf, _) = parse_pdf_meta(multi_line_pdf_bytes()).expect("valid pdf");
        let cache = InterpreterCache::new();
        let p0 = extract_page_text(&pdf.pages()[0], &cache).expect("extract p0");

        let first_char = &p0.chars[0];
        let mid_first = [
            0.5 * (first_char.rect[0] + first_char.rect[2]),
            0.5 * (first_char.rect[1] + first_char.rect[3]),
        ];
        let hit = p0.hit_test(mid_first).expect("hit");
        assert!(hit <= 1);
        assert_eq!(p0.slice_for_char_range(p0.word_range_at(2)), "Alpha");
        assert_eq!(p0.slice_for_char_range(p0.line_range_at(2)), "Alpha Beta");
        assert_eq!(p0.slice_for_char_range(p0.line_range_at(12)), "Hello World");

        let sel = TextSelection {
            anchor: TextPos {
                page_idx: 1,
                char_idx: 6,
            },
            cursor: TextPos {
                page_idx: 0,
                char_idx: 6,
            },
        };
        assert_eq!(
            sel.page_char_range(0, p0.chars.len()),
            Some(6..p0.chars.len())
        );
        assert_eq!(sel.page_char_range(1, 30), Some(0..6));
        assert_eq!(sel.page_char_range(2, 30), None);
    }
}
