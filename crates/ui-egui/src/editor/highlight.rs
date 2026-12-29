use super::live::UnitLook;
use crate::theme::{EditorStyle, families};
use egui::text::{ByteIndex, LayoutJob, LayoutSection, TextFormat};
use egui::{Color32, FontFamily, FontId, Stroke};
use iron_sheets_app_core::modules::{Deco, DecoStyle, Registry};
use iron_sheets_app_core::services::{
    CodeClass, CodeHighlighter, CodeHl, MATH_SOURCE_LIMIT, math_looks_like_latex,
};
use iron_sheets_core::FileKind;
use iron_sheets_md::highlight::{IncrementalHighlighter, Tok, WindowHighlighter};
use iron_sheets_md::live::Mark;
use std::cell::RefCell;
use std::ops::Range;
use std::path::Path;

pub const PLAIN_ABOVE: usize = iron_sheets_app_core::settings_model::DEFAULT_HIGHLIGHT_LIMIT;

pub fn limit() -> usize {
    #[cfg(test)]
    if let Some(l) = TEST_LIMIT.with(std::cell::Cell::get) {
        return l;
    }
    iron_sheets_app_core::settings_model::highlight_limit()
}

#[cfg(test)]
thread_local!(static TEST_LIMIT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) });

const SLOTS: usize = 4;

struct Slot<H> {
    hl: H,
    used: u64,
}

struct Cache<H> {
    slots: Vec<Slot<H>>,
    clock: u64,
}

impl<H: Default> Cache<H> {
    const fn new() -> Self {
        Cache {
            slots: Vec::new(),
            clock: 0,
        }
    }

    fn pick_idx(&mut self, text_len: usize, sim: impl Fn(&H) -> usize) -> (usize, u64, &mut H) {
        self.clock += 1;
        let best = self
            .slots
            .iter()
            .enumerate()
            .map(|(i, s)| (sim(&s.hl), i))
            .max();
        let i = match best {
            Some((score, i)) if score * 2 >= text_len => i,
            _ if self.slots.len() < SLOTS => {
                self.slots.push(Slot {
                    hl: H::default(),
                    used: 0,
                });
                self.slots.len() - 1
            }
            _ => self
                .slots
                .iter()
                .enumerate()
                .min_by_key(|(_, s)| s.used)
                .map_or(0, |(i, _)| i),
        };
        let stamp = self.clock;
        let slot = &mut self.slots[i];
        slot.used = stamp;
        (i, stamp, &mut slot.hl)
    }

    fn pick(&mut self, text_len: usize, sim: impl Fn(&H) -> usize) -> &mut H {
        self.pick_idx(text_len, sim).2
    }
}

#[derive(Default)]
struct MdEntry {
    hl: IncrementalHighlighter,
    lines: Vec<(u32, u32)>,
    fm_end: usize,
}

#[cfg(feature = "typst")]
#[derive(Default)]
struct TypEntry {
    hl: iron_sheets_typst::IncrementalTypstHighlighter,
    lines: Vec<(u32, u32)>,
    hashes: Vec<u64>,
}

thread_local! {
    static FORMATS: RefCell<Option<(EditorStyle, std::rc::Rc<Formats>)>> = const { RefCell::new(None) };
    static MD_CACHE: RefCell<Cache<MdEntry>> = const { RefCell::new(Cache::new()) };
    static MD_LENIENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    #[cfg(feature = "typst")]
    static TYP_CACHE: RefCell<Cache<TypEntry>> = const { RefCell::new(Cache::new()) };
    #[cfg(all(test, feature = "typst"))]
    static MATH_MISSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    #[cfg(feature = "typst")]
    static MATH_TOKS: RefCell<rustc_hash::FxHashMap<u64, MathToks>> = RefCell::default();
    static MATH_SYNTAX: std::cell::Cell<Option<iron_sheets_core::config::MathSyntax>> = const { std::cell::Cell::new(None) };
}

pub fn set_math_syntax(syntax: Option<iron_sheets_core::config::MathSyntax>) {
    MATH_SYNTAX.with(|c| c.set(syntax));
}

pub fn math_epoch() -> u64 {
    MATH_SYNTAX
        .with(std::cell::Cell::get)
        .map_or(0, |s| s as u64 + 1)
        << 56
}

#[cfg(feature = "typst")]
type MathToks = std::rc::Rc<[(u32, F)]>;

#[cfg(feature = "typst")]
fn math_slot(tok: iron_sheets_typst::TypTok) -> F {
    use iron_sheets_typst::TypTok as T;
    match tok {
        T::MathDelim | T::Escape => F::Marker,
        T::MathOp | T::Keyword => F::Keyword,
        T::Function => F::Func,
        T::Interpolated => F::Tag,
        T::Number => F::Number,
        T::String => F::Str,
        T::Comment => F::Comment,
        _ => F::Math,
    }
}

#[cfg(feature = "typst")]
fn math_toks(body: &str, latex: bool) -> MathToks {
    use std::hash::BuildHasher;
    let key = rustc_hash::FxBuildHasher.hash_one((body, latex));
    MATH_TOKS.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(t) = c.get(&key) {
            return t.clone();
        }
        if c.len() >= 4096 {
            c.clear();
        }
        #[cfg(test)]
        MATH_MISSES.with(|m| m.set(m.get() + 1));
        let mut out = Vec::new();
        iron_sheets_typst::math_tokens(body, latex, &mut out);
        let t: MathToks = out
            .into_iter()
            .map(|(r, t)| (r.len() as u32, math_slot(t)))
            .collect();
        c.insert(key, t.clone());
        t
    })
}

fn auto_math() -> bool {
    MATH_SYNTAX.with(std::cell::Cell::get) == Some(iron_sheets_core::config::MathSyntax::Auto)
}

fn math_around(
    text: &str,
    lines: Range<usize>,
    is_math: impl Fn(usize, usize) -> bool,
) -> Range<usize> {
    let mut lo = lines.start;
    while lo > 0 {
        let prev = line_start(text, lo - 1);
        if !is_math(prev, lo) {
            break;
        }
        lo = prev;
    }
    let mut hi = lines.end;
    while hi < text.len() {
        let next = line_end(text, hi);
        if !is_math(hi, next) {
            break;
        }
        hi = next;
    }
    lo..hi
}

fn line_end(text: &str, a: usize) -> usize {
    let b = text.as_bytes();
    b[a..]
        .iter()
        .position(|&c| c == b'\n')
        .map_or(b.len(), |p| a + p + 1)
}

fn line_start(text: &str, at: usize) -> usize {
    text.as_bytes()[..at]
        .iter()
        .rposition(|&c| c == b'\n')
        .map_or(0, |p| p + 1)
}

fn math_block(
    text: &str,
    start: usize,
    is_math: impl Fn(usize, usize) -> bool,
) -> Option<Range<usize>> {
    let a = line_start(text, start);
    let b = line_end(text, a);
    is_math(a, b).then(|| math_around(text, a..b, is_math))
}

fn grow_over(
    text: &str,
    dirty: Range<usize>,
    block: impl Fn(usize) -> Option<Range<usize>>,
) -> Range<usize> {
    if dirty.is_empty() || dirty.end > text.len() {
        return dirty;
    }
    let first = line_start(text, dirty.start);
    let last = line_start(text, dirty.end - 1).max(first);
    let mut out = dirty.clone();
    for b in [block(first), block(last)].into_iter().flatten() {
        if dirty.start < b.start + MATH_SOURCE_LIMIT {
            out = out.start.min(b.start)..out.end.max(b.end);
        }
    }
    out
}

fn grow_over_math(
    text: &str,
    dirty: Range<usize>,
    is_math: impl Fn(usize, usize) -> bool,
) -> Range<usize> {
    grow_over(text, dirty, |l| math_block(text, l, &is_math))
}

pub(super) fn grow_big_math(
    hl: &WindowHighlighter,
    text: &str,
    dirty: Range<usize>,
) -> Range<usize> {
    grow_over(text, dirty, |l| hl.math_block(text, l))
}

fn block_latex(
    memo: &std::cell::Cell<Option<(usize, usize, bool)>>,
    text: &str,
    start: usize,
    block: impl FnOnce() -> Option<Range<usize>>,
) -> Option<bool> {
    if !auto_math() {
        return None;
    }
    if let Some((_, _, latex)) = memo.get().filter(|&(a, b, _)| a <= start && start < b) {
        return Some(latex);
    }
    let r = block()?;
    let latex = math_looks_like_latex(&text[r.clone()]);
    memo.set(Some((r.start, r.end, latex)));
    Some(latex)
}

#[cfg(feature = "typst")]
fn refine_math(text: &str, out: &mut Vec<LayoutSection>, fmts: &Formats, block: Option<bool>) {
    use iron_sheets_core::config::MathSyntax;
    let Some(syntax) = MATH_SYNTAX.with(std::cell::Cell::get) else {
        return;
    };
    if !out
        .iter()
        .any(|s| s.format.expand_bg == MATH_MARK && s.byte_range.start.0 < s.byte_range.end.0)
    {
        return;
    }
    let old = std::mem::take(out);
    for sec in old {
        let (a, b) = (sec.byte_range.start.0, sec.byte_range.end.0);
        let Some(seg) = text
            .get(a..b)
            .filter(|_| sec.format.expand_bg == MATH_MARK && a < b)
        else {
            out.push(sec);
            continue;
        };
        let lead = seg.len() - seg.trim_start_matches('$').len();
        let body_end = seg
            .trim_end_matches(['\n', '\r'])
            .trim_end_matches('$')
            .len()
            .max(lead);
        let body = &seg[lead..body_end];
        let latex = match syntax {
            MathSyntax::Auto => block.unwrap_or_else(|| iron_sheets_md::looks_like_latex(body)),
            s => s == MathSyntax::Latex,
        };
        let mut last = None;
        push_section(out, &mut last, a, a + lead, F::Marker, fmts);
        let mut at = a + lead;
        for &(len, slot) in math_toks(body, latex).iter() {
            push_section(out, &mut last, at, at + len as usize, slot, fmts);
            at += len as usize;
        }
        push_section(out, &mut last, a + body_end, b, F::Marker, fmts);
    }
}

#[cfg(feature = "typst")]
pub(super) fn math_fence(info: &str, body: &str) -> Option<CodeHl> {
    use iron_sheets_app_core::services::CodeRun;
    use iron_sheets_core::config::MathSyntax;
    let syntax = MATH_SYNTAX
        .with(std::cell::Cell::get)
        .filter(|_| info.eq_ignore_ascii_case("math"))?;
    let latex = match syntax {
        MathSyntax::Auto => iron_sheets_md::looks_like_latex(body),
        s => s == MathSyntax::Latex,
    };
    let mut runs = Vec::new();
    let mut at = 0u32;
    for &(len, slot) in math_toks(body, latex).iter() {
        let class = match slot {
            F::Func => Some(CodeClass::Func),
            F::Keyword => Some(CodeClass::Kw),
            F::Tag => Some(CodeClass::Type),
            F::Number => Some(CodeClass::Num),
            F::Str => Some(CodeClass::Str),
            F::Comment => Some(CodeClass::Comment),
            _ => None,
        };
        if let Some(class) = class {
            runs.push(CodeRun {
                start: at,
                end: at + len,
                class,
            });
        }
        at += len;
    }
    Some(CodeHl::Runs(runs.into()))
}

#[cfg(not(feature = "typst"))]
pub(super) fn math_fence(_info: &str, _body: &str) -> Option<CodeHl> {
    None
}

#[cfg(not(feature = "typst"))]
fn refine_math(_text: &str, _out: &mut Vec<LayoutSection>, _fmts: &Formats, _block: Option<bool>) {}

#[derive(Clone, Copy)]
enum F {
    Text,
    Marker,
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
    Bold,
    Italic,
    BoldItalic,
    Strike,
    Code,
    CodeFence,
    Link,
    WikiLink,
    ListMark,
    Quote,
    Comment,
    CommentItalic,
    Math,
    Tag,
    Highlight,
    HighlightCode,
    Keyword,
    Str,
    Number,
    Error,
    Operator,
    Func,
    CodePlain,
    CodeComment,
    CodeStr,
    CodeNum,
    CodeKw,
    CodeFunc,
    CodeType,
    N,
}

fn code_slot(c: CodeClass) -> F {
    match c {
        CodeClass::Comment => F::CodeComment,
        CodeClass::Str => F::CodeStr,
        CodeClass::Num => F::CodeNum,
        CodeClass::Kw => F::CodeKw,
        CodeClass::Func => F::CodeFunc,
        CodeClass::Type => F::CodeType,
    }
}

struct Formats {
    slots: Vec<TextFormat>,
    vlink: Color32,
    active: bool,
    all_literal: bool,
}

const CODE_MARK: f32 = 0.0;
const MATH_MARK: f32 = 0.25;

const LIGA: &[u8] = b"-<>=!:|/*&+.~#?_%^$\\@;()[]{}";

pub(crate) fn split_points(text: &str, range: std::ops::Range<usize>) -> Vec<usize> {
    let b = text.as_bytes();
    (range.start + 1..range.end)
        .filter(|&p| LIGA.contains(&b[p - 1]) && LIGA.contains(&b[p]))
        .collect()
}

impl Formats {
    fn literal(&self, f: &TextFormat) -> bool {
        self.all_literal || f.expand_bg == CODE_MARK
    }
}

fn literalize(text: &str, secs: &mut Vec<LayoutSection>, fmts: &Formats) {
    if !fmts.active {
        return;
    }
    let splits: Vec<(usize, Vec<usize>)> = secs
        .iter()
        .enumerate()
        .filter(|(_, s)| fmts.literal(&s.format))
        .map(|(i, s)| {
            (
                i,
                split_points(text, s.byte_range.start.0..s.byte_range.end.0),
            )
        })
        .filter(|(_, p)| !p.is_empty())
        .collect();
    if splits.is_empty() {
        return;
    }
    let old = std::mem::take(secs);
    secs.reserve(old.len() + splits.iter().map(|(_, p)| p.len()).sum::<usize>());
    let mut next = splits.into_iter().peekable();
    for (i, s) in old.into_iter().enumerate() {
        let Some((_, pts)) = next.next_if(|(k, _)| *k == i) else {
            secs.push(s);
            continue;
        };
        let mut from = s.byte_range.start.0;
        for p in pts.into_iter().chain([s.byte_range.end.0]) {
            secs.push(LayoutSection {
                byte_range: ByteIndex(from)..ByteIndex(p),
                ..s.clone()
            });
            from = p;
        }
    }
}

#[derive(Clone, Copy)]
pub struct Decos<'a> {
    pub reg: &'a Registry,
    pub path: &'a Path,
    pub surface: u8,
}

pub const SQUIGGLE: Color32 = Color32::from_rgb(224, 64, 64);

fn overlay(secs: &mut Vec<LayoutSection>, decos: &mut [Deco], fmts: &Formats) {
    if decos.is_empty() {
        return;
    }
    decos.sort_by_key(|d| d.range.start);
    let link = fmts.slots[F::Link as usize].color;
    let vlink = fmts.vlink;
    let tint = fmts.slots[F::Highlight as usize].background;
    let old = std::mem::take(secs);
    secs.reserve(old.len() + decos.len() * 2);
    let mut di = 0;
    for s in old {
        let (a, b) = (s.byte_range.start.0, s.byte_range.end.0);
        while di < decos.len() && decos[di].range.end <= a {
            di += 1;
        }
        if a == b || di >= decos.len() || decos[di].range.start >= b {
            secs.push(s);
            continue;
        }
        let mut at = a;
        while at < b {
            let mut end = b;
            let mut format = s.format.clone();
            for d in &decos[di..] {
                if d.range.start > at {
                    end = end.min(d.range.start);
                    break;
                }
                if d.range.end > at {
                    end = end.min(d.range.end);
                    match d.style {
                        DecoStyle::Squiggle => format.underline = Stroke::new(0.0, SQUIGGLE),
                        DecoStyle::Underline => format.underline = Stroke::new(1.0, link),
                        DecoStyle::VirtualLink => format.underline = Stroke::new(1.0, vlink),
                        DecoStyle::Highlight => format.background = tint,
                        DecoStyle::Custom => {}
                    }
                    if let Some(ex) = &d.extra {
                        let c32 =
                            |[r, g, b, a]: [u8; 4]| Color32::from_rgba_unmultiplied(r, g, b, a);
                        if let Some(fg) = ex.fg {
                            format.color = c32(fg);
                        }
                        if let Some(bg) = ex.bg {
                            format.background = c32(bg);
                        }
                        if let Some(uc) = ex.underline_color {
                            format.underline = Stroke::new(1.5, c32(uc));
                        }
                        if ex.strikethrough {
                            format.strikethrough = Stroke::new(1.0, format.color);
                        }
                        if ex.italic {
                            format.italics = true;
                        }
                        if ex.bold
                            && matches!(&format.font_id.family, egui::FontFamily::Name(n) if n.as_ref() == "editor")
                        {
                            format.font_id.family = egui::FontFamily::Name("mono-bold".into());
                        }
                    }
                }
            }
            secs.push(LayoutSection {
                leading_space: if at == a { s.leading_space } else { 0.0 },
                wrap_indent: 0.0,
                byte_range: ByteIndex(at)..ByteIndex(end),
                format,
            });
            at = end;
        }
    }
}

fn decorate_para(
    d: Decos,
    text: &str,
    para: Range<usize>,
    skip: &[Range<usize>],
    secs: &mut Vec<LayoutSection>,
    fmts: &Formats,
) -> bool {
    let mut decos = Vec::new();
    let callout = || iron_sheets_md::live::in_quote_callout(text, para.start);
    let pending = d
        .reg
        .decorate_all(d.path, &text[para.clone()], skip, &callout, &mut decos);
    decos.retain(|x| x.shown_on(d.surface));
    overlay(secs, &mut decos, fmts);
    pending
}

fn decorate_job(
    d: Decos,
    text: &str,
    skips: &[Range<usize>],
    secs: &mut Vec<LayoutSection>,
    fmts: &Formats,
) {
    let mut all: Vec<Deco> = Vec::new();
    let (mut at, mut si) = (0usize, 0usize);
    let mut rel: Vec<Range<usize>> = Vec::new();
    for line in text.split('\n') {
        let end = at + line.len();
        while si < skips.len() && skips[si].end <= at {
            si += 1;
        }
        rel.clear();
        let mut k = si;
        while k < skips.len() && skips[k].start < end {
            rel.push(skips[k].start.max(at) - at..skips[k].end.min(end) - at);
            k += 1;
        }
        let from = all.len();
        let callout = || iron_sheets_md::live::in_quote_callout(text, at);
        d.reg.decorate_all(d.path, line, &rel, &callout, &mut all);
        for x in &mut all[from..] {
            x.range = at + x.range.start..at + x.range.end;
        }
        at = end + 1;
    }
    all.retain(|x| x.shown_on(d.surface));
    overlay(secs, &mut all, fmts);
}

fn formats(style: &EditorStyle) -> std::rc::Rc<Formats> {
    FORMATS.with(|c| {
        let mut c = c.borrow_mut();
        match &*c {
            Some((s, f)) if s == style => f.clone(),
            _ => {
                let f = std::rc::Rc::new(Formats::new(style));
                *c = Some((style.clone(), f.clone()));
                f
            }
        }
    })
}

impl Formats {
    fn new(style: &EditorStyle) -> Formats {
        let fam = families();
        let size = style.font_id.size;
        let font = |f: FontFamily| FontId::new(size, f);
        let plain = |color: Color32| TextFormat::simple(style.font_id.clone(), color);
        let with = |f: FontFamily, color: Color32| TextFormat::simple(font(f), color);
        let mut v = vec![plain(style.text); F::N as usize];
        let mut set = |i: F, t: TextFormat| v[i as usize] = t;
        set(F::Marker, plain(style.marker));
        for which in [F::H1, F::H2, F::H3, F::H4, F::H5, F::H6] {
            set(which, with(fam.mono_bold.clone(), style.heading));
        }
        set(F::Bold, with(fam.mono_bold.clone(), style.strong));
        set(F::Italic, with(fam.mono_italic.clone(), style.emphasis));
        set(
            F::BoldItalic,
            with(fam.mono_bold_italic.clone(), style.strong),
        );
        let mut strike = plain(style.marker);
        strike.strikethrough = Stroke::new(1.0, style.marker);
        set(F::Strike, strike);
        let mut code = plain(style.code);
        code.background = style.code_bg;
        code.expand_bg = CODE_MARK;
        set(F::Code, code.clone());
        let mut fence = plain(style.marker);
        fence.background = style.code_bg;
        fence.expand_bg = CODE_MARK;
        set(F::CodeFence, fence);
        set(F::Link, plain(style.link));
        let mut wiki = plain(style.link);
        wiki.underline = Stroke::new(1.0, style.link);
        set(F::WikiLink, wiki);
        set(F::ListMark, with(fam.mono_bold.clone(), style.keyword));
        set(F::Quote, plain(style.quote));
        set(F::Comment, plain(style.comment));
        set(F::CommentItalic, with(fam.mono_italic, style.comment));
        let mut math = plain(style.math);
        math.expand_bg = MATH_MARK;
        set(F::Math, math);
        set(F::Tag, plain(style.tag));
        let mut hl = plain(style.text);
        hl.background = style.selection_bg;
        set(F::Highlight, hl);
        let mut hl_code = code.clone();
        hl_code.background = style.selection_bg;
        set(F::HighlightCode, hl_code);
        set(F::Keyword, plain(style.keyword));
        set(F::Str, plain(style.string));
        set(F::Number, plain(style.number));
        let mut err = plain(Color32::from_rgb(220, 70, 70));
        err.underline = Stroke::new(1.0, Color32::from_rgb(220, 70, 70));
        set(F::Error, err);
        set(F::Operator, plain(style.marker));
        set(F::Func, plain(style.link));
        for (slot, color) in [
            (F::CodePlain, style.text),
            (F::CodeComment, style.comment),
            (F::CodeStr, style.string),
            (F::CodeNum, style.number),
            (F::CodeKw, style.keyword),
            (F::CodeFunc, style.link),
            (F::CodeType, style.tag),
        ] {
            let mut f = code.clone();
            f.color = color;
            set(slot, f);
        }
        Formats {
            slots: v,
            vlink: style.vlink,
            active: style.font_ligates && !(style.ligatures && style.ligatures_in_code),
            all_literal: !style.ligatures,
        }
    }
}

fn md_slot(tok: Tok) -> F {
    match tok {
        Tok::Text => F::Text,
        Tok::HeadingMark => F::Marker,
        Tok::Heading(n) => match n {
            1 => F::H1,
            2 => F::H2,
            3 => F::H3,
            4 => F::H4,
            5 => F::H5,
            _ => F::H6,
        },
        Tok::Bold => F::Bold,
        Tok::Italic => F::Italic,
        Tok::BoldItalic => F::BoldItalic,
        Tok::Strike => F::Strike,
        Tok::Code => F::Code,
        Tok::CodeFence => F::CodeFence,
        Tok::CodeBlock => F::Code,
        Tok::LinkText | Tok::Image | Tok::Footnote => F::Link,
        Tok::LinkUrl => F::Marker,
        Tok::WikiLink => F::WikiLink,
        Tok::ListMark | Tok::TaskMark => F::ListMark,
        Tok::QuoteMark => F::Quote,
        Tok::Rule | Tok::Escape | Tok::TableSep | Tok::MarkupPunct => F::Marker,
        Tok::Html | Tok::FrontMatter => F::Comment,
        Tok::HtmlTag => F::Keyword,
        Tok::HtmlAttr => F::Func,
        Tok::HtmlValue => F::Str,
        Tok::HtmlEntity => F::Number,
        Tok::Comment => F::CommentItalic,
        Tok::Math => F::Math,
        Tok::Tag => F::Tag,
        Tok::Highlight => F::Highlight,
        Tok::HighlightCode => F::HighlightCode,
    }
}

fn with_code(toks: &[(u32, Tok)], spans: &[(usize, usize, Option<CodeClass>)]) -> Vec<(u32, F)> {
    let mut out = Vec::with_capacity(toks.len() + spans.len() * 2);
    let (mut at, mut si) = (0usize, 0usize);
    for &(len, tok) in toks {
        let end = at + len as usize;
        if tok != Tok::CodeBlock {
            out.push((len, md_slot(tok)));
            at = end;
            continue;
        }
        let mut p = at;
        while p < end {
            while si < spans.len() && spans[si].1 <= p {
                si += 1;
            }
            match spans.get(si) {
                Some(&(a, b, class)) if a < end => {
                    if a > p {
                        out.push(((a - p) as u32, F::Code));
                        p = a;
                    }
                    let e = b.min(end);
                    out.push(((e - p) as u32, class.map_or(F::CodePlain, code_slot)));
                    p = e;
                }
                _ => {
                    out.push(((end - p) as u32, F::Code));
                    p = end;
                }
            }
        }
        at = end;
    }
    out
}

fn build_job(
    text: &str,
    wrap_width: f32,
    fmts: &Formats,
    tokens: impl Iterator<Item = (u32, F)>,
    n_tokens: usize,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.text.push_str(text);
    job.sections.reserve(n_tokens);
    let bytes = text.as_bytes();
    let mut at = 0usize;
    let mut last: Option<F> = None;
    for (len, slot) in tokens {
        let end = at + len as usize;
        if len == 0 {
            continue;
        }
        match job.sections.last_mut() {
            Some(sec) if last.is_some_and(|l| l as u8 == slot as u8) && bytes[at - 1] != b'\n' => {
                sec.byte_range.end = ByteIndex(end);
            }
            _ => job.sections.push(LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: ByteIndex(at)..ByteIndex(end),
                format: fmts.slots[slot as usize].clone(),
            }),
        }
        last = Some(slot);
        at = end;
    }
    job
}

fn plain_job(text: &str, style: &EditorStyle, wrap_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let fmt = TextFormat::simple(style.font_id.clone(), style.text);
    if text.len() > limit() {
        job.text.reserve(text.len());
    }
    for line in text.split_inclusive('\n') {
        job.append(line, 0.0, fmt.clone());
    }
    if text.is_empty() {
        job.append("", 0.0, fmt);
    }
    literalize(&job.text, &mut job.sections, &formats(style));
    job
}

pub fn big_partial() -> bool {
    iron_sheets_app_core::docs::highlight_big_partial()
}

pub fn is_big(text_len: usize) -> bool {
    text_len > limit()
}

pub fn big_highlighted(kind: FileKind) -> bool {
    big_partial() && kind == FileKind::Markdown
}

fn common_prefix_boundary(a: &str, b: &str) -> usize {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let n = ab.len().min(bb.len());
    let mut p = 0usize;
    while p + 4096 <= n && ab[p..p + 4096] == bb[p..p + 4096] {
        p += 4096;
    }
    while p + 64 <= n && ab[p..p + 64] == bb[p..p + 64] {
        p += 64;
    }
    while p < n && ab[p] == bb[p] {
        p += 1;
    }
    if p == ab.len() && p == bb.len() {
        return p;
    }
    while p > 0 && !(a.is_char_boundary(p) && b.is_char_boundary(p)) {
        p -= 1;
    }
    p
}

fn callout_kind_at(text: &str, at: usize) -> Option<&str> {
    let at = text.floor_char_boundary(at.min(text.len()));
    let ls = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let le = text[at..].find('\n').map_or(text.len(), |i| at + i);
    iron_sheets_md::live::callout_kind(&text[ls..le])
}

fn leading_fm_end(toks: &[(u32, Tok)]) -> usize {
    let mut end = 0usize;
    for &(len, tok) in toks {
        if tok != Tok::FrontMatter {
            break;
        }
        end += len as usize;
    }
    end
}

impl MdEntry {
    fn rebuild_lines(&mut self, text_len: usize) {
        self.lines.clear();
        let mut sidx = 0u32;
        self.hl.for_each_line(|r, spans| {
            self.lines.push((r.start as u32, sidx));
            sidx += spans.len() as u32;
        });
        self.lines.push((text_len as u32, sidx));
        self.fm_end = leading_fm_end(self.hl.tokens());
    }

    fn update(&mut self, text: &str) -> std::ops::Range<usize> {
        if self.lines.is_empty() {
            self.hl.update(text);
            self.rebuild_lines(text.len());
            return 0..text.len();
        }
        let old = self.hl.text();
        let p = common_prefix_boundary(old, text);
        if p == old.len() && p == text.len() {
            return 0..0;
        }
        let a0 = self.lines[1..].partition_point(|&(end, _)| (end as usize) <= p);
        let old_kind = callout_kind_at(old, p).map(str::to_owned);
        let old_lines = self.lines.len();
        let old_fm = self.fm_end;
        self.hl.update(text);
        let redone = self.hl.lines_redone();
        self.rebuild_lines(text.len());
        if redone == 0 {
            return 0..0;
        }
        let dirty_line = if old_fm != self.fm_end {
            0
        } else {
            a0.saturating_sub(1)
        };
        let last_idx = self.lines.len().saturating_sub(1);
        let mut start_line = dirty_line.min(last_idx);
        let mut end_line = (dirty_line + redone).min(last_idx);
        let spans = self.hl.tokens();
        let line_has = |idx: usize, tok: Tok| -> bool {
            let (a, b) = (self.lines[idx].1 as usize, self.lines[idx + 1].1 as usize);
            spans[a..b].iter().any(|&(_, t)| t == tok)
        };
        if start_line < last_idx && line_has(start_line, Tok::CodeBlock) {
            while start_line > 0 && line_has(start_line - 1, Tok::CodeBlock) {
                start_line -= 1;
            }
            if start_line > 0 && line_has(start_line - 1, Tok::CodeFence) {
                start_line -= 1;
            }
        }
        if end_line > start_line
            && end_line <= last_idx
            && (line_has(end_line - 1, Tok::CodeBlock) || line_has(end_line - 1, Tok::CodeFence))
        {
            while end_line < last_idx && line_has(end_line, Tok::CodeBlock) {
                end_line += 1;
            }
            if end_line < last_idx && line_has(end_line, Tok::CodeFence) {
                end_line += 1;
            }
        }
        let line = |idx: usize| {
            text.get(self.lines[idx].0 as usize..self.lines[idx + 1].0 as usize)
                .unwrap_or("")
                .trim_start()
        };
        let kind_changed = old_kind.as_deref() != callout_kind_at(text, p);
        let joined_or_split = old_lines != self.lines.len()
            && (start_line..end_line).any(|i| matches!(line(i).bytes().next(), None | Some(b'>')));
        if kind_changed || joined_or_split {
            while end_line < last_idx && line(end_line).starts_with('>') {
                end_line += 1;
            }
        }
        let dirty = self.lines[start_line].0 as usize..self.lines[end_line].0 as usize;
        grow_over_math(text, dirty, |a, _| {
            line_slice(&self.lines, a).is_some_and(|(_, _, x, y)| all_math(&spans[x..y]))
        })
    }
}

#[cfg(feature = "typst")]
impl TypEntry {
    fn rebuild_lines(&mut self, text: &str) {
        self.lines.clear();
        self.hashes.clear();
        if text.is_empty() {
            self.lines.push((0, 0));
            return;
        }
        let bytes = text.as_bytes();
        let tokens = self.hl.tokens();
        let mut at = 0usize;
        let mut line_start = 0u32;
        let mut span_start = 0u32;
        let mut h = 0x517cc1b727220a95u64;
        for (i, &(len, tok)) in tokens.iter().enumerate() {
            if len == 0 {
                continue;
            }
            h = h.rotate_left(5) ^ ((u64::from(len) << 8) | (tok as u64));
            h = h.wrapping_mul(0x9e3779b97f4a7c15);
            at += len as usize;
            if bytes[at - 1] == b'\n' {
                self.lines.push((line_start, span_start));
                self.hashes.push(h);
                line_start = at as u32;
                span_start = (i + 1) as u32;
                h = 0x517cc1b727220a95u64;
            }
        }
        if (line_start as usize) < at {
            self.lines.push((line_start, span_start));
            self.hashes.push(h);
        }
        self.lines.push((at as u32, tokens.len() as u32));
    }

    fn update(&mut self, text: &str) -> std::ops::Range<usize> {
        if self.lines.is_empty() {
            self.hl.update(text);
            self.rebuild_lines(text);
            return 0..text.len();
        }
        let old = self.hl.text();
        let (p, s) = iron_sheets_md::diff_texts(old, text);
        if p == old.len() && p == text.len() {
            return 0..0;
        }
        let old_inc = self.hl.incremental_updates();
        let old_hashes = std::mem::take(&mut self.hashes);
        self.hl.update(text);
        self.rebuild_lines(text);
        if self.hl.incremental_updates() == old_inc {
            return 0..text.len();
        }
        let n_old = old_hashes.len();
        let n_new = self.hashes.len();
        if n_old == 0 || n_new == 0 {
            return 0..text.len();
        }
        let max_pfx = self.lines[1..]
            .partition_point(|&(end, _)| (end as usize) <= p)
            .min(n_old)
            .min(n_new);
        let min_sfx_byte = text.len() - s;
        let sfx_line =
            self.lines[..n_new].partition_point(|&(start, _)| (start as usize) < min_sfx_byte);
        let max_sfx = n_new
            .saturating_sub(sfx_line)
            .min(n_old.saturating_sub(max_pfx));
        let pfx = (0..max_pfx)
            .take_while(|&i| old_hashes[i] == self.hashes[i])
            .count();
        let sfx = (0..max_sfx)
            .take_while(|&k| old_hashes[n_old - 1 - k] == self.hashes[n_new - 1 - k])
            .count();
        let start_line = pfx.min(n_new);
        let end_line = (n_new - sfx).max(start_line).min(n_new);
        self.lines[start_line].0 as usize..self.lines[end_line].0 as usize
    }
}

pub struct BigSource<'a> {
    hl: Option<&'a WindowHighlighter>,
    fmts: std::rc::Rc<Formats>,
    plain: TextFormat,
    code: Option<&'a dyn CodeHighlighter>,
    memo: std::cell::RefCell<Option<Memo>>,
    pending: std::cell::Cell<bool>,
    decos: Option<Decos<'a>>,
    spacing: [f32; 3],
    wrap: f32,
    math_memo: std::cell::Cell<Option<(usize, usize, bool)>>,
}

type CodeSpan = (usize, usize, Option<CodeClass>);
type Memo = (std::ops::Range<usize>, Vec<CodeSpan>, bool);

fn block_memo(
    code: &dyn CodeHighlighter,
    text: &str,
    opener: std::ops::Range<usize>,
    body: std::ops::Range<usize>,
) -> Memo {
    let pending = std::cell::Cell::new(false);
    let spans = super::codehl::block_spans(text, opener, body.clone(), |l, b| {
        let r = code.get(l, b);
        pending.set(pending.get() || matches!(r, CodeHl::Pending(_)));
        r
    });
    (body, spans, pending.get())
}

impl BigSource<'_> {
    fn block_latex(&self, text: &str, start: usize) -> Option<bool> {
        let hl = self.hl?;
        block_latex(&self.math_memo, text, start, || {
            hl.math_block(text, line_start(text, start))
        })
    }
}

pub fn big_source<'a>(hl: Option<&'a WindowHighlighter>, style: &EditorStyle) -> BigSource<'a> {
    BigSource {
        hl,
        fmts: formats(style),
        plain: TextFormat::simple(style.font_id.clone(), style.text),
        code: None,
        memo: Default::default(),
        pending: Default::default(),
        decos: None,
        spacing: style.spacing,
        wrap: style.wrap_spacing,
        math_memo: Default::default(),
    }
}

impl<'a> BigSource<'a> {
    pub fn with_code(mut self, code: Option<&'a dyn CodeHighlighter>) -> Self {
        self.code = code;
        self
    }

    pub fn with_decos(mut self, decos: Option<Decos<'a>>) -> Self {
        self.decos = decos.filter(|_| self.hl.is_some());
        self
    }

    fn code_spans(
        &self,
        hl: &WindowHighlighter,
        text: &str,
        ls: usize,
        end: usize,
    ) -> Vec<CodeSpan> {
        let mut memo = self.memo.borrow_mut();
        if !memo.as_ref().is_some_and(|(r, ..)| r.contains(&ls)) {
            *memo = hl
                .fence_block(text, ls)
                .map(|(op, body)| fence_memo(self.code, text, op, body));
        }
        let Some((_, spans, pending)) = memo.as_ref() else {
            return Vec::new();
        };
        self.pending.set(self.pending.get() || *pending);
        let i = spans.partition_point(|s| s.1 <= ls);
        spans[i..]
            .iter()
            .take_while(|s| s.0 < end)
            .map(|&(a, b, c)| (a - ls.min(a), b - ls, c))
            .collect()
    }
}

#[inline]
fn push_section(
    out: &mut Vec<LayoutSection>,
    last: &mut Option<F>,
    a: usize,
    b: usize,
    slot: F,
    fmts: &Formats,
) {
    if a >= b {
        return;
    }
    match out.last_mut() {
        Some(sec) if last.is_some_and(|l| l as u8 == slot as u8) => {
            sec.byte_range.end = ByteIndex(b);
        }
        _ => out.push(LayoutSection {
            leading_space: 0.0,
            wrap_indent: 0.0,
            byte_range: ByteIndex(a)..ByteIndex(b),
            format: fmts.slots[slot as usize].clone(),
        }),
    }
    *last = Some(slot);
}

fn md_line_kind(spans: &[(u32, Tok)]) -> iron_sheets_md::LineKind {
    use iron_sheets_md::LineKind;
    let has = |f: fn(Tok) -> bool| spans.iter().any(|&(_, t)| f(t));
    if has(|t| matches!(t, Tok::CodeBlock | Tok::CodeFence)) {
        LineKind::Other
    } else if has(|t| matches!(t, Tok::Heading(_))) {
        LineKind::Heading
    } else if has(|t| matches!(t, Tok::ListMark | Tok::TaskMark)) {
        LineKind::List
    } else {
        LineKind::Other
    }
}

fn line_slice(lines: &[(u32, u32)], start: usize) -> Option<(usize, usize, usize, usize)> {
    let num_lines = lines.len().saturating_sub(1);
    if num_lines == 0 {
        return None;
    }
    let li = lines[..num_lines]
        .partition_point(|&(ls, _)| (ls as usize) <= start)
        .saturating_sub(1);
    Some((
        li,
        lines[li].0 as usize,
        lines[li].1 as usize,
        lines[li + 1].1 as usize,
    ))
}

fn emit_line_sections<T: Copy>(
    line_start: usize,
    start: usize,
    end: usize,
    spans: &[(u32, T)],
    slot_of: fn(T) -> F,
    fmts: &Formats,
    out: &mut Vec<LayoutSection>,
) {
    let mut at = line_start;
    if start == end {
        for &(len, tok) in spans {
            let span_end = at + len as usize;
            if span_end > start {
                out.push(LayoutSection {
                    leading_space: 0.0,
                    wrap_indent: 0.0,
                    byte_range: ByteIndex(0)..ByteIndex(0),
                    format: fmts.slots[slot_of(tok) as usize].clone(),
                });
                break;
            }
            at = span_end;
        }
        return;
    }
    let mut last: Option<F> = None;
    for &(len, tok) in spans {
        if len == 0 {
            continue;
        }
        let span_end = at + len as usize;
        if span_end <= start {
            at = span_end;
            continue;
        }
        if at >= end {
            break;
        }
        let a = at.max(start) - start;
        let b = span_end.min(end) - start;
        push_section(out, &mut last, a, b, slot_of(tok), fmts);
        at = span_end;
    }
}

fn emit_code_sections(
    start: usize,
    end: usize,
    code_spans: &[CodeSpan],
    fmts: &Formats,
    out: &mut Vec<LayoutSection>,
) {
    emit_spans(
        start,
        end,
        code_spans,
        (F::Code, F::CodePlain, code_slot),
        fmts,
        out,
    );
}

fn emit_spans(
    start: usize,
    end: usize,
    code_spans: &[CodeSpan],
    (gap, plain, slot_of): (F, F, fn(CodeClass) -> F),
    fmts: &Formats,
    out: &mut Vec<LayoutSection>,
) {
    if start == end {
        let idx = code_spans.partition_point(|s| s.1 <= start);
        let slot = match code_spans.get(idx) {
            Some(&(a, b, class)) if a <= start && start < b => class.map_or(plain, slot_of),
            _ => gap,
        };
        out.push(LayoutSection {
            leading_space: 0.0,
            wrap_indent: 0.0,
            byte_range: ByteIndex(0)..ByteIndex(0),
            format: fmts.slots[slot as usize].clone(),
        });
        return;
    }
    let mut p = start;
    let mut si = code_spans.partition_point(|s| s.1 <= p);
    let mut last: Option<F> = None;
    while p < end {
        match code_spans.get(si) {
            Some(&(a, b, class)) if a < end => {
                if a > p {
                    push_section(out, &mut last, p - start, a - start, gap, fmts);
                    p = a;
                }
                let e = b.min(end);
                push_section(
                    out,
                    &mut last,
                    p - start,
                    e - start,
                    class.map_or(plain, slot_of),
                    fmts,
                );
                p = e;
                if b <= end {
                    si += 1;
                }
            }
            _ => {
                push_section(out, &mut last, p - start, end - start, gap, fmts);
                p = end;
            }
        }
    }
}

fn all_math(toks: &[(u32, Tok)]) -> bool {
    !toks.is_empty() && toks.iter().all(|&(l, t)| t == Tok::Math || l == 0)
}

fn fence_memo(
    code: Option<&dyn CodeHighlighter>,
    text: &str,
    op: Range<usize>,
    body: Range<usize>,
) -> Memo {
    let math = iron_sheets_md::highlight::fence_info(&text[op.clone()])
        .is_some_and(|(_, info)| info.eq_ignore_ascii_case("math"));
    match code {
        Some(c) => block_memo(c, text, op, body),
        None if math && cfg!(feature = "typst") => {
            block_memo(&iron_sheets_app_core::services::NoHighlight, text, op, body)
        }
        None => (body, Vec::new(), false),
    }
}

fn md_fence_block(
    text: &str,
    lines: &[(u32, u32)],
    spans: &[(u32, Tok)],
    li: usize,
) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let is_plain_code_line = |idx: usize| -> bool {
        let (a, b) = (lines[idx].1 as usize, lines[idx + 1].1 as usize);
        let line = &spans[a..b];
        line.iter().any(|t| t.1 == Tok::CodeBlock)
            && line
                .iter()
                .all(|t| matches!(t.1, Tok::CodeBlock | Tok::QuoteMark))
    };
    if !is_plain_code_line(li) {
        return None;
    }
    let mut lo = li;
    while lo > 0 && is_plain_code_line(lo - 1) {
        lo -= 1;
    }
    if lo == 0 {
        return None;
    }
    let op_idx = lo - 1;
    let (op_a, op_b) = (lines[op_idx].1 as usize, lines[op_idx + 1].1 as usize);
    let opener_start = lines[op_idx].0 as usize;
    let opener_end = lines[lo].0 as usize;
    if !matches!(spans[op_a..op_b].last(), Some((_, Tok::CodeFence)))
        || iron_sheets_md::highlight::fence_info(&text[opener_start..opener_end]).is_none()
    {
        return None;
    }
    let num_lines = lines.len().saturating_sub(1);
    let mut hi = li + 1;
    while hi < num_lines && is_plain_code_line(hi) {
        hi += 1;
    }
    Some((opener_start..opener_end, opener_end..lines[hi].0 as usize))
}

#[cfg(feature = "plugins")]
pub(crate) fn fence_opener_above(
    text: &str,
    big: Option<&iron_sheets_md::WindowHighlighter>,
    at: usize,
) -> Option<Range<usize>> {
    let prev = text[..at.checked_sub(1)?].rfind('\n').map_or(0, |i| i + 1);
    if is_big(text.len()) {
        let big = big?;
        let block = big
            .fence_block(text, at)
            .or_else(|| big.fence_block(text, prev));
        return block.map(|b| b.0);
    }
    with_md_slot(text, &std::cell::Cell::new(None), |e| {
        [at, prev].into_iter().find_map(|ls| {
            let (li, ..) = line_slice(&e.lines, ls)?;
            md_fence_block(text, &e.lines, e.hl.tokens(), li).map(|b| b.0)
        })
    })
}

pub(super) struct IncrementalSource<'a> {
    kind: FileKind,
    fmts: std::rc::Rc<Formats>,
    plain: TextFormat,
    code: Option<&'a dyn CodeHighlighter>,
    memo: std::cell::RefCell<Option<Memo>>,
    pending: std::cell::Cell<bool>,
    slot: std::cell::Cell<Option<(usize, u64)>>,
    decos: Option<Decos<'a>>,
    live: Option<&'a super::live::Live>,
    glyphs: RefCell<Vec<(Range<usize>, char)>>,
    lang: Option<&'a str>,
    known: Option<&'a (usize, Vec<usize>)>,
    chunks: RefCell<Option<Vec<usize>>>,
    spacing: [f32; 3],
    wrap: f32,
    math_memo: std::cell::Cell<Option<(usize, usize, bool)>>,
}

impl IncrementalSource<'_> {
    fn block_latex(&self, text: &str, start: usize) -> Option<bool> {
        block_latex(&self.math_memo, text, start, || {
            math_block(text, start, |a, _| {
                with_md_slot(text, &self.slot, |e| {
                    line_slice(&e.lines, a)
                        .is_some_and(|(_, _, x, y)| all_math(&e.hl.tokens()[x..y]))
                })
            })
        })
    }
}

pub(super) fn incremental_source<'a>(
    text: &str,
    kind: FileKind,
    style: &EditorStyle,
    code: Option<&'a dyn CodeHighlighter>,
) -> (IncrementalSource<'a>, std::ops::Range<usize>) {
    let src = incremental_source_lazy(kind, style, code);
    let dirty = match kind {
        FileKind::Markdown => MD_CACHE.with(|cell| {
            md_rule_check();
            let mut cache = cell.borrow_mut();
            let (idx, stamp, entry) = cache.pick_idx(text.len(), |e| e.hl.similarity(text));
            let dirty = entry.update(text);
            src.slot.set(Some((idx, stamp)));
            dirty
        }),
        #[cfg(feature = "typst")]
        FileKind::Typst => TYP_CACHE.with(|cell| {
            let mut cache = cell.borrow_mut();
            let (idx, stamp, entry) = cache.pick_idx(text.len(), |e| e.hl.similarity(text));
            let dirty = entry.update(text);
            src.slot.set(Some((idx, stamp)));
            dirty
        }),
        _ => 0..0,
    };
    (src, dirty)
}

pub(super) fn incremental_source_lazy<'a>(
    kind: FileKind,
    style: &EditorStyle,
    code: Option<&'a dyn CodeHighlighter>,
) -> IncrementalSource<'a> {
    IncrementalSource {
        kind,
        fmts: formats(style),
        plain: TextFormat::simple(style.font_id.clone(), style.text),
        code: code.filter(|_| matches!(kind, FileKind::Markdown | FileKind::Other)),
        memo: Default::default(),
        pending: Default::default(),
        slot: std::cell::Cell::new(None),
        decos: None,
        live: None,
        glyphs: RefCell::default(),
        lang: None,
        known: None,
        chunks: RefCell::default(),
        spacing: style.spacing,
        wrap: style.wrap_spacing,
        math_memo: Default::default(),
    }
}

fn md_rule_check() {
    let now = iron_sheets_md::math::lenient();
    if MD_LENIENT.with(|c| c.replace(now)) != now {
        MD_CACHE.with(|cell| cell.borrow_mut().slots.clear());
    }
}

fn with_md_slot<R>(
    text: &str,
    slot_cell: &std::cell::Cell<Option<(usize, u64)>>,
    f: impl FnOnce(&MdEntry) -> R,
) -> R {
    md_rule_check();
    MD_CACHE.with(|cell| {
        if let Some((idx, stamp)) = slot_cell.get() {
            let cache = cell.borrow();
            if let Some(s) = cache.slots.get(idx)
                && s.used == stamp
                && !s.hl.lines.is_empty()
                && s.hl.hl.text().len() == text.len()
            {
                return f(&s.hl);
            }
        }
        let mut cache = cell.borrow_mut();
        let (idx, stamp, entry) = cache.pick_idx(text.len(), |e| e.hl.similarity(text));
        entry.update(text);
        slot_cell.set(Some((idx, stamp)));
        f(entry)
    })
}

#[cfg(feature = "typst")]
pub fn typst_in_math(text: &str, cursor: usize) -> bool {
    TYP_CACHE
        .with(|cell| {
            let cache = cell.try_borrow().ok()?;
            let slot = cache.slots.iter().find(|s| s.hl.hl.text() == text)?;
            slot.hl.hl.in_math(cursor)
        })
        .unwrap_or_else(|| iron_sheets_typst::in_math(text, cursor))
}

#[cfg(any(feature = "spell", feature = "plugins"))]
pub(crate) fn skip_ranges_at(
    text: &str,
    big: Option<&iron_sheets_md::WindowHighlighter>,
    start: usize,
    end: usize,
) -> Option<Vec<Range<usize>>> {
    use iron_sheets_app_core::modules::skip_ranges;
    let mut out = Vec::new();
    if is_big(text.len()) {
        let mut toks = Vec::new();
        big?.tokens(text, start, end, &mut toks);
        skip_ranges(&toks, start, start, end, &mut out);
    } else {
        with_md_slot(text, &std::cell::Cell::new(None), |e| {
            let last = end.saturating_sub(1).max(start);
            if let (Some((_, ls, a, _)), Some((_, _, _, b))) =
                (line_slice(&e.lines, start), line_slice(&e.lines, last))
            {
                skip_ranges(&e.hl.tokens()[a..b], ls, start, end, &mut out);
            }
        });
    }
    Some(out)
}

#[cfg(feature = "typst")]
fn with_typ_slot<R>(
    text: &str,
    slot_cell: &std::cell::Cell<Option<(usize, u64)>>,
    f: impl FnOnce(&TypEntry) -> R,
) -> R {
    TYP_CACHE.with(|cell| {
        if let Some((idx, stamp)) = slot_cell.get() {
            let cache = cell.borrow();
            if let Some(s) = cache.slots.get(idx)
                && s.used == stamp
                && !s.hl.lines.is_empty()
                && s.hl.hl.text().len() == text.len()
            {
                return f(&s.hl);
            }
        }
        let mut cache = cell.borrow_mut();
        let (idx, stamp, entry) = cache.pick_idx(text.len(), |e| e.hl.similarity(text));
        entry.update(text);
        slot_cell.set(Some((idx, stamp)));
        f(entry)
    })
}

pub(super) fn task_box_at(text: &str, at: usize) -> Option<usize> {
    with_md_slot(text, &std::cell::Cell::new(None), |entry| {
        let (li, line_start, sp0, sp1) = line_slice(&entry.lines, at)?;
        let line_end = entry.lines[li + 1].0 as usize;
        let mut marks = Vec::new();
        iron_sheets_md::live::marks(
            &text[line_start..line_end],
            &entry.hl.tokens()[sp0..sp1],
            &mut marks,
        );
        marks
            .iter()
            .find(|(r, m)| {
                matches!(m, Mark::Glyph('☐' | '☑'))
                    && (line_start + r.start..=line_start + r.start + 3).contains(&at)
            })
            .map(|(r, _)| line_start + r.start)
    })
}

impl<'a> IncrementalSource<'a> {
    pub(super) fn with_decos(mut self, decos: Option<Decos<'a>>) -> Self {
        self.decos = decos.filter(|_| self.kind == FileKind::Markdown);
        self
    }

    pub(super) fn with_lang(
        mut self,
        lang: Option<&'a str>,
        known: Option<&'a (usize, Vec<usize>)>,
    ) -> Self {
        self.lang = lang.filter(|_| self.kind == FileKind::Other);
        self.known = known;
        self
    }

    pub(super) fn with_live(mut self, live: Option<&'a super::live::Live>) -> Self {
        self.live = live.filter(|_| self.kind == FileKind::Markdown);
        self
    }

    pub(super) fn cells(
        &self,
        text: &str,
        line: Range<usize>,
        cells: impl Iterator<Item = Range<usize>>,
        source: Option<usize>,
    ) -> Vec<(String, Vec<LayoutSection>)> {
        let (mut out, mut marks) = (Vec::new(), Vec::new());
        self.raw_sections(text, line.start, line.end, &mut out, None, Some(&mut marks));
        let l = &text[line.clone()];
        literalize(l, &mut out, &self.fmts);
        let raw = source.map(|_| out.clone());
        marks.retain(|m| m.1 == Mark::Hide);
        marks.extend(l.match_indices("\\|").map(|(i, _)| (i..i + 1, Mark::Hide)));
        live_style(&marks, false, &self.fmts, &mut out, &mut Vec::new());
        cells
            .enumerate()
            .map(|(k, c)| {
                let out = raw.as_ref().filter(|_| source == Some(k)).unwrap_or(&out);
                let (a, z) = (c.start - line.start, c.end - line.start);
                let mut secs: Vec<LayoutSection> = out
                    .iter()
                    .filter(|s| s.byte_range.end.0 > a && s.byte_range.start.0 < z)
                    .map(|s| LayoutSection {
                        leading_space: 0.0,
                        wrap_indent: 0.0,
                        byte_range: ByteIndex(s.byte_range.start.0.max(a) - a)
                            ..ByteIndex(s.byte_range.end.0.min(z) - a),
                        format: s.format.clone(),
                    })
                    .collect();
                if secs.is_empty() {
                    secs.push(LayoutSection {
                        leading_space: 0.0,
                        wrap_indent: 0.0,
                        byte_range: ByteIndex(0)..ByteIndex(z - a),
                        format: self.plain.clone(),
                    });
                }
                (text[c].to_owned(), secs)
            })
            .collect()
    }

    pub(super) fn find_blocks(&self, text: &str, live: &mut super::live::Live, row_h: f32) {
        if self.kind == FileKind::Markdown {
            with_md_slot(text, &self.slot, |e| live.set_blocks(&e.hl, row_h));
        }
    }
}

pub(super) const HEADING_SCALE: [f32; 6] = [1.5, 1.3, 1.15, 1.0, 1.0, 1.0];
const HIDDEN_SIZE: f32 = 0.05;

fn conceal(f: &mut TextFormat) {
    f.font_id.size = HIDDEN_SIZE;
    f.color = Color32::TRANSPARENT;
    f.background = Color32::TRANSPARENT;
    f.underline = Stroke::NONE;
    f.strikethrough = Stroke::NONE;
}

fn restyle_range(secs: &mut Vec<LayoutSection>, r: &Range<usize>, f: impl Fn(&mut TextFormat)) {
    let old = std::mem::take(secs);
    for s in old {
        let (a, b) = (s.byte_range.start.0, s.byte_range.end.0);
        if b <= r.start || a >= r.end {
            secs.push(s);
            continue;
        }
        let (x, y) = (a.max(r.start), b.min(r.end));
        if a < x {
            secs.push(LayoutSection {
                byte_range: ByteIndex(a)..ByteIndex(x),
                ..s.clone()
            });
        }
        let mut mid = LayoutSection {
            leading_space: if a < x { 0.0 } else { s.leading_space },
            wrap_indent: 0.0,
            byte_range: ByteIndex(x)..ByteIndex(y),
            format: s.format.clone(),
        };
        f(&mut mid.format);
        secs.push(mid);
        if y < b {
            secs.push(LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: ByteIndex(y)..ByteIndex(b),
                format: s.format,
            });
        }
    }
}

fn live_style(
    marks: &[(Range<usize>, Mark)],
    revealed: bool,
    fmts: &Formats,
    secs: &mut Vec<LayoutSection>,
    glyphs: &mut Vec<(Range<usize>, char)>,
) {
    for (r, m) in marks {
        match *m {
            Mark::Heading(n) => restyle_range(secs, r, |f| {
                f.font_id.size *= HEADING_SCALE[(n.clamp(1, 6) - 1) as usize];
            }),
            _ if revealed => {}
            Mark::Hide => restyle_range(secs, r, conceal),
            Mark::Glyph(c) => glyphs.push((r.clone(), c)),
            Mark::Callout(g) => {
                restyle_range(secs, r, |f| f.color = crate::theme::callout_color(g));
            }
            Mark::Html(st) => restyle_range(secs, r, |f| html_format(f, st, fmts)),
        }
    }
}

fn html_format(f: &mut TextFormat, st: iron_sheets_md::Style, fmts: &Formats) {
    use iron_sheets_md::Style as S;
    let slot = |k: F| &fmts.slots[k as usize];
    match (st.contains(S::BOLD), st.contains(S::ITALIC)) {
        (true, true) => f.font_id.family = slot(F::BoldItalic).font_id.family.clone(),
        (true, false) => f.font_id.family = slot(F::Bold).font_id.family.clone(),
        (false, true) => f.font_id.family = slot(F::Italic).font_id.family.clone(),
        _ => {}
    }
    if st.contains(S::CODE) || st.contains(S::KBD) {
        (f.color, f.background, f.expand_bg) = (
            slot(F::Code).color,
            slot(F::Code).background,
            slot(F::Code).expand_bg,
        );
    }
    if st.contains(S::HIGHLIGHT) {
        f.background = slot(F::Highlight).background;
    }
    if st.contains(S::STRIKE) {
        f.strikethrough = Stroke::new(1.0, f.color);
    }
    if st.contains(S::UNDERLINE) {
        f.underline = Stroke::new(1.0, f.color);
    }
    if st.contains(S::SUP) || st.contains(S::SUB) {
        f.font_id.size *= 0.75;
        f.valign = if st.contains(S::SUP) {
            egui::Align::TOP
        } else {
            egui::Align::BOTTOM
        };
    }
}

fn inline_math_style(
    live: &super::live::Live,
    start: usize,
    end: usize,
    secs: &mut Vec<LayoutSection>,
    glyphs: &mut Vec<(Range<usize>, char)>,
) {
    let mut tall = false;
    for (r, look, k) in live.inline_looks(start, end) {
        match (look, live.metrics) {
            (super::live::Look::Math(bm, s, ..), Some((l, a, nbsp))) => {
                let (l, a, b) = (l * k, a * k, bm.baseline_pt * 4.0 / 3.0);
                let rh = l.max(l + 2.0 * (b - a)).max(2.0 * (s.y - b) + 2.0 * a - l);
                restyle_range(secs, &r, conceal);
                restyle_range(secs, &(r.start..r.start + 1), |f| {
                    f.font_id.size = (s.x / nbsp).max(HIDDEN_SIZE);
                    f.line_height = Some(rh);
                });
                glyphs.push((r.start..r.start + 1, '\u{a0}'));
                tall = true;
            }
            (super::live::Look::Failed(_), _) => {
                restyle_range(secs, &r, |f| f.color = Color32::from_rgb(220, 70, 70));
            }
            _ => {}
        }
    }
    if tall {
        secs.iter_mut()
            .for_each(|s| s.format.valign = egui::Align::Center);
        glyphs.sort_by_key(|g| g.0.start);
    }
}

fn substitute_glyphs(
    unit: &str,
    glyphs: &[(Range<usize>, char)],
    secs: &mut [LayoutSection],
) -> String {
    let mut out = String::with_capacity(unit.len() + 2 * glyphs.len());
    let mut moved: Vec<(usize, isize)> = Vec::new();
    let mut gi = 0;
    for (i, c) in unit.char_indices() {
        while gi < glyphs.len() && glyphs[gi].0.end <= i {
            gi += 1;
        }
        match glyphs.get(gi).filter(|g| g.0.start <= i) {
            Some(&(_, g)) => {
                out.push(g);
                let grown =
                    moved.last().map_or(0, |m| m.1) + g.len_utf8() as isize - c.len_utf8() as isize;
                moved.push((i + c.len_utf8(), grown));
            }
            None => out.push(c),
        }
    }
    let at = |b: usize| {
        (b as isize
            + moved[..moved.partition_point(|m| m.0 <= b)]
                .last()
                .map_or(0, |m| m.1)) as usize
    };
    for s in secs {
        s.byte_range = ByteIndex(at(s.byte_range.start.0))..ByteIndex(at(s.byte_range.end.0));
    }
    out
}

impl super::paragraphs::Sections for IncrementalSource<'_> {
    fn base_format(&self) -> TextFormat {
        self.plain.clone()
    }

    fn wrap_factor(&self) -> f32 {
        self.wrap
    }

    fn line_factor(&self, text: &str, start: usize) -> f32 {
        if self.kind != FileKind::Markdown || self.spacing[1..] == [1.0, 1.0] || text.is_empty() {
            return self.spacing[0];
        }
        let kind = with_md_slot(text, &self.slot, |entry| {
            line_slice(&entry.lines, start)
                .map(|(_, _, a, b)| md_line_kind(&entry.hl.tokens()[a..b]))
        });
        crate::theme::spacing_for(
            self.spacing,
            kind.unwrap_or(iron_sheets_md::LineKind::Other),
        )
    }

    fn pending(&self) -> bool {
        self.pending.get()
    }

    fn sections(&self, text: &str, start: usize, end: usize, out: &mut Vec<LayoutSection>) {
        self.pending.set(false);
        let mut skip = Vec::new();
        let mut marks = Vec::new();
        self.raw_sections(
            text,
            start,
            end,
            out,
            self.decos.is_some().then_some(&mut skip),
            self.live
                .as_ref()
                .is_some_and(|l| !l.source)
                .then_some(&mut marks),
        );
        if self.kind == FileKind::Markdown {
            let block = self.block_latex(text, start);
            refine_math(&text[start..end], out, &self.fmts, block);
        }
        literalize(&text[start..end], out, &self.fmts);
        if let Some(d) = self.decos.filter(|_| start < end) {
            if decorate_para(d, text, start..end, &skip, out, &self.fmts) {
                self.pending.set(true);
            }
        }
        if let Some(live) = self.live {
            let mut glyphs = self.glyphs.borrow_mut();
            glyphs.clear();
            let content = 0..text[start..end].trim_end_matches(['\n', '\r']).len();
            match live.unit(start, end) {
                UnitLook::Text { revealed } => {
                    live_style(&marks, revealed, &self.fmts, out, &mut glyphs);
                    inline_math_style(live, start, end, out, &mut glyphs);
                }
                UnitLook::Failed => {
                    restyle_range(out, &content, |f| f.color = Color32::from_rgb(220, 70, 70));
                }
                UnitLook::Source => {}
                UnitLook::Props => {
                    if let Some((_, v)) = iron_sheets_md::live::property(&text[start..end]) {
                        restyle_range(out, &v, |f| f.color = self.plain.color);
                    }
                }
                UnitLook::Boxed(_) => out
                    .iter_mut()
                    .for_each(|s| s.format.valign = egui::Align::TOP),
                UnitLook::Hidden(_) if content.end == end - start => {
                    if out.is_empty() {
                        out.push(LayoutSection {
                            leading_space: 0.0,
                            wrap_indent: 0.0,
                            byte_range: ByteIndex(0)..ByteIndex(0),
                            format: self.plain.clone(),
                        });
                    }
                    out.iter_mut().for_each(|s| conceal(&mut s.format));
                }
                UnitLook::Hidden(_) => restyle_range(out, &content, conceal),
            }
        }
    }

    fn substitute(&self, unit: &str, secs: &mut Vec<LayoutSection>) -> Option<String> {
        let glyphs = std::mem::take(&mut *self.glyphs.borrow_mut());
        (!glyphs.is_empty()).then(|| substitute_glyphs(unit, &glyphs, secs))
    }

    fn state(&self, start: usize, end: usize) -> u64 {
        self.live.map_or(0, |l| l.state(start, end))
            ^ self.decos.map_or(0, |d| u64::from(d.surface) << 56)
    }

    fn context(&self, text: &str, start: usize, _end: usize) -> u64 {
        if self.kind != FileKind::Markdown || text.is_empty() {
            return 0;
        }
        let block = self.block_latex(text, start);
        with_md_slot(text, &self.slot, |entry| {
            line_slice(&entry.lines, start).map_or(0, |(_, _, a, b)| {
                std::hash::BuildHasher::hash_one(
                    &rustc_hash::FxBuildHasher,
                    (&entry.hl.tokens()[a..b], block),
                )
            })
        })
    }

    fn replaced(&self, start: usize, end: usize) -> Option<f32> {
        match self.live?.unit(start, end) {
            UnitLook::Hidden(h) | UnitLook::Boxed(h) => Some(h),
            _ => None,
        }
    }
}

impl IncrementalSource<'_> {
    fn raw_sections(
        &self,
        text: &str,
        start: usize,
        end: usize,
        out: &mut Vec<LayoutSection>,
        skip: Option<&mut Vec<Range<usize>>>,
        marks: Option<&mut Vec<(Range<usize>, Mark)>>,
    ) {
        out.clear();
        if text.is_empty() {
            return;
        }
        match self.kind {
            FileKind::Markdown => with_md_slot(text, &self.slot, |entry| {
                let Some((li, line_start, sp0, sp1)) = line_slice(&entry.lines, start) else {
                    return;
                };
                let spans = entry.hl.tokens();
                let line_spans = &spans[sp0..sp1];
                if let Some(skip) = skip {
                    iron_sheets_app_core::modules::skip_ranges(
                        line_spans, line_start, start, end, skip,
                    );
                }
                if let Some(marks) = marks {
                    let mut line = Vec::new();
                    let line_end = entry.lines[li + 1].0 as usize;
                    iron_sheets_md::live::marks(&text[line_start..line_end], line_spans, &mut line);
                    let (a, b) = (start - line_start, end - line_start);
                    marks.extend(
                        line.into_iter()
                            .filter(|(r, _)| r.end > a && r.start < b)
                            .map(|(r, m)| (r.start.max(a) - a..r.end.min(b) - a, m)),
                    );
                }
                if line_spans.iter().any(|&(_, t)| t == Tok::CodeBlock) {
                    let mut memo = self.memo.borrow_mut();
                    if !memo.as_ref().is_some_and(|(r, ..)| r.contains(&line_start)) {
                        *memo = md_fence_block(text, &entry.lines, spans, li)
                            .map(|(op, body)| fence_memo(self.code, text, op, body));
                    }
                    if let Some((_, code_spans, pending)) =
                        memo.as_ref().filter(|(_, s, _)| !s.is_empty())
                    {
                        self.pending.set(self.pending.get() || *pending);
                        if line_spans.iter().any(|t| t.1 == Tok::QuoteMark) {
                            let line_end = entry.lines[li + 1].0 as usize;
                            let rel: Vec<CodeSpan> = code_spans
                                .iter()
                                .filter(|s| s.1 > line_start && s.0 < line_end)
                                .map(|&(a, b, c)| {
                                    (a.max(line_start) - line_start, b - line_start, c)
                                })
                                .collect();
                            let slots = with_code(line_spans, &rel);
                            emit_line_sections(
                                line_start,
                                start,
                                end,
                                &slots,
                                |f| f,
                                &self.fmts,
                                out,
                            );
                        } else {
                            emit_code_sections(start, end, code_spans, &self.fmts, out);
                        }
                        return;
                    }
                }
                emit_line_sections(line_start, start, end, line_spans, md_slot, &self.fmts, out);
            }),
            #[cfg(feature = "typst")]
            FileKind::Typst => with_typ_slot(text, &self.slot, |entry| {
                let Some((_, line_start, sp0, sp1)) = line_slice(&entry.lines, start) else {
                    return;
                };
                let line_spans = &entry.hl.tokens()[sp0..sp1];
                emit_line_sections(
                    line_start, start, end, line_spans, typ_slot, &self.fmts, out,
                );
            }),
            FileKind::Other if self.code.is_some() && self.lang.is_some() => {
                self.file_sections(text, start, end, out);
            }
            _ => out.push(LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: ByteIndex(0)..ByteIndex(end - start),
                format: self.plain.clone(),
            }),
        }
    }

    fn file_sections(&self, text: &str, start: usize, end: usize, out: &mut Vec<LayoutSection>) {
        let (Some(code), Some(lang)) = (self.code, self.lang) else {
            return;
        };
        let mut memo = self.memo.borrow_mut();
        if !memo.as_ref().is_some_and(|(r, ..)| r.contains(&start)) {
            let mut chunks = self.chunks.borrow_mut();
            let starts = match self.known.filter(|k| k.0 == text.len()) {
                Some(k) => &k.1,
                None => chunks.get_or_insert_with(|| super::codehl::chunk_starts(text)),
            };
            let chunk = super::codehl::chunk_at(starts, text.len(), start);
            let pending = std::cell::Cell::new(false);
            let spans = super::codehl::file_spans(text, chunk.clone(), |body| {
                let r = code.get(lang, body);
                pending.set(matches!(r, CodeHl::Pending(_)));
                r
            });
            *memo = Some((chunk, spans, pending.get()));
        }
        let Some((_, spans, pending)) = memo.as_ref() else {
            return;
        };
        self.pending.set(self.pending.get() || *pending);
        emit_spans(
            start,
            end,
            spans,
            (F::Text, F::Text, file_slot),
            &self.fmts,
            out,
        );
    }
}

fn file_slot(c: CodeClass) -> F {
    match c {
        CodeClass::Comment => F::Comment,
        CodeClass::Str => F::Str,
        CodeClass::Num => F::Number,
        CodeClass::Kw => F::Keyword,
        CodeClass::Func => F::Func,
        CodeClass::Type => F::Tag,
    }
}

impl super::paragraphs::Sections for BigSource<'_> {
    fn base_format(&self) -> TextFormat {
        self.plain.clone()
    }

    fn wrap_factor(&self) -> f32 {
        self.wrap
    }

    fn line_factor(&self, text: &str, start: usize) -> f32 {
        let Some(hl) = self
            .hl
            .filter(|_| self.spacing[1..] != [1.0, 1.0] && !text.is_empty())
        else {
            return self.spacing[0];
        };
        let end = text[start..].find('\n').map_or(text.len(), |p| start + p);
        let mut toks = Vec::new();
        hl.tokens(text, start, end, &mut toks);
        crate::theme::spacing_for(self.spacing, md_line_kind(&toks))
    }

    fn context(&self, text: &str, start: usize, end: usize) -> u64 {
        let mut toks = Vec::new();
        if let Some(hl) = self.hl {
            hl.tokens(text, start, end, &mut toks);
        }
        let block = all_math(&toks)
            .then(|| self.block_latex(text, start))
            .flatten();
        std::hash::BuildHasher::hash_one(&rustc_hash::FxBuildHasher, (&toks, block))
    }

    fn pending(&self) -> bool {
        self.pending.get()
    }

    fn sections(&self, text: &str, start: usize, end: usize, out: &mut Vec<LayoutSection>) {
        self.pending.set(false);
        let toks = self.raw_sections(text, start, end, out);
        let block = self.block_latex(text, start);
        refine_math(&text[start..end], out, &self.fmts, block);
        literalize(&text[start..end], out, &self.fmts);
        if let Some(d) = self.decos.filter(|_| start < end) {
            let mut skip = Vec::new();
            iron_sheets_app_core::modules::skip_ranges(&toks, start, start, end, &mut skip);
            if decorate_para(d, text, start..end, &skip, out, &self.fmts) {
                self.pending.set(true);
            }
        }
    }
}

impl BigSource<'_> {
    fn raw_sections(
        &self,
        text: &str,
        start: usize,
        end: usize,
        out: &mut Vec<LayoutSection>,
    ) -> Vec<(u32, Tok)> {
        out.clear();
        let Some(hl) = self.hl else {
            out.push(LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: ByteIndex(0)..ByteIndex(end - start),
                format: self.plain.clone(),
            });
            return Vec::new();
        };
        let mut toks = Vec::new();
        hl.tokens(text, start, end, &mut toks);
        let mut at = start;
        let mut last: Option<F> = None;
        if start == end {
            if let Some(&(_, tok)) = toks.first() {
                out.push(LayoutSection {
                    leading_space: 0.0,
                    wrap_indent: 0.0,
                    byte_range: ByteIndex(0)..ByteIndex(0),
                    format: self.fmts.slots[md_slot(tok) as usize].clone(),
                });
            }
            return toks;
        }
        let slots: Vec<(u32, F)> = if toks.iter().any(|t| t.1 == Tok::CodeBlock) {
            with_code(&toks, &self.code_spans(hl, text, start, end))
        } else {
            toks.iter().map(|&(l, t)| (l, md_slot(t))).collect()
        };
        for (len, slot) in slots {
            if at >= end {
                break;
            }
            let e = (at + len as usize).min(end);
            match out.last_mut() {
                Some(sec) if last.is_some_and(|l| l as u8 == slot as u8) => {
                    sec.byte_range.end = ByteIndex(e - start);
                }
                _ => out.push(LayoutSection {
                    leading_space: 0.0,
                    wrap_indent: 0.0,
                    byte_range: ByteIndex(at - start)..ByteIndex(e - start),
                    format: self.fmts.slots[slot as usize].clone(),
                }),
            }
            last = Some(slot);
            at += len as usize;
        }
        toks
    }
}

pub fn layout(text: &str, kind: FileKind, style: &EditorStyle, wrap_width: f32) -> LayoutJob {
    layout_with(text, kind, style, wrap_width, None)
}

pub fn layout_with(
    text: &str,
    kind: FileKind,
    style: &EditorStyle,
    wrap_width: f32,
    code: Option<&dyn CodeHighlighter>,
) -> LayoutJob {
    layout_decorated(text, kind, style, wrap_width, code, None)
}

pub fn layout_decorated(
    text: &str,
    kind: FileKind,
    style: &EditorStyle,
    wrap_width: f32,
    code: Option<&dyn CodeHighlighter>,
    decos: Option<Decos>,
) -> LayoutJob {
    if text.len() > limit() || text.is_empty() {
        return plain_job(text, style, wrap_width);
    }
    let mut skips = Vec::new();
    let job = match kind {
        FileKind::Markdown => MD_CACHE.with(|cell| {
            md_rule_check();
            let mut cache = cell.borrow_mut();
            let slot = cache.pick(text.len(), |e| e.hl.similarity(text));
            let old_len = slot.hl.text().len();
            slot.hl.update(text);
            if slot.hl.lines_redone() > 0 || slot.hl.text().len() != old_len {
                slot.lines.clear();
            }
            let toks = slot.hl.tokens();
            if decos.is_some() {
                iron_sheets_app_core::modules::skip_ranges(toks, 0, 0, text.len(), &mut skips);
            }
            let spans = code
                .map(|c| super::codehl::spans(text, toks, |lang, body| c.get(lang, body)))
                .unwrap_or_default();
            if spans.is_empty() {
                build_job(
                    text,
                    wrap_width,
                    &formats(style),
                    toks.iter().map(|&(l, t)| (l, md_slot(t))),
                    toks.len(),
                )
            } else {
                let toks = with_code(toks, &spans);
                build_job(
                    text,
                    wrap_width,
                    &formats(style),
                    toks.iter().copied(),
                    toks.len(),
                )
            }
        }),
        #[cfg(feature = "typst")]
        FileKind::Typst => TYP_CACHE.with(|cell| {
            let mut cache = cell.borrow_mut();
            let slot = cache.pick(text.len(), |e| e.hl.similarity(text));
            let old_len = slot.hl.text().len();
            let old_inc = slot.hl.incremental_updates();
            slot.hl.update(text);
            if slot.hl.children_redone() > 0
                || slot.hl.incremental_updates() != old_inc
                || slot.hl.text().len() != old_len
            {
                slot.lines.clear();
                slot.hashes.clear();
            }
            let toks = slot.hl.tokens();
            build_job(
                text,
                wrap_width,
                &formats(style),
                toks.iter().map(|&(l, t)| (l, typ_slot(t))),
                toks.len(),
            )
        }),
        _ => return plain_job(text, style, wrap_width),
    };
    if job.sections.is_empty() {
        return plain_job(text, style, wrap_width);
    }
    let mut job = job;
    if kind == FileKind::Markdown {
        refine_math(&job.text, &mut job.sections, &formats(style), None);
    }
    literalize(&job.text, &mut job.sections, &formats(style));
    if let Some(d) = decos.filter(|_| kind == FileKind::Markdown) {
        decorate_job(d, &job.text, &skips, &mut job.sections, &formats(style));
    }
    job
}

#[cfg(feature = "typst")]
fn typ_slot(tok: iron_sheets_typst::TypTok) -> F {
    use iron_sheets_typst::TypTok as T;
    match tok {
        T::Text => F::Text,
        T::Comment => F::Comment,
        T::Punct | T::Escape => F::Marker,
        T::Strong => F::Bold,
        T::Emph => F::Italic,
        T::Link => F::WikiLink,
        T::Raw => F::Code,
        T::Label | T::Ref => F::Tag,
        T::Heading => F::H1,
        T::ListMarker => F::ListMark,
        T::MathDelim | T::MathOp | T::Interpolated => F::Math,
        T::Keyword => F::Keyword,
        T::Operator => F::Operator,
        T::Number => F::Number,
        T::String => F::Str,
        T::Function => F::Func,
        T::Error => F::Error,
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;
    use iron_sheets_app_core::theme_model::editor_colors;

    fn style() -> EditorStyle {
        EditorStyle::from_model(&editor_colors(false, 14.0))
    }

    fn per_byte(job: &LayoutJob) -> Vec<TextFormat> {
        let mut v = Vec::with_capacity(job.text.len());
        for s in &job.sections {
            for _ in s.byte_range.start.0..s.byte_range.end.0 {
                v.push(s.format.clone());
            }
        }
        v
    }

    fn check_job(job: &LayoutJob, text: &str) {
        assert_eq!(job.text, text);
        let mut at = 0;
        for s in &job.sections {
            assert_eq!(s.byte_range.start.0, at, "sections tile the text");
            assert!(s.byte_range.end.0 > at);
            let piece = &text.as_bytes()[at..s.byte_range.end.0];
            assert!(
                !piece[..piece.len() - 1].contains(&b'\n'),
                "a section spans a line break: {piece:?}"
            );
            at = s.byte_range.end.0;
        }
        assert_eq!(at, text.len());
    }

    fn rich() -> String {
        let mut t = String::new();
        for i in 0..40 {
            t.push_str(&format!("# H{i}\n\nText *b* `c` [[w]] $x$\n\n```rs\nlet a = 1;\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n- [ ] t\n> q\n\n"));
        }
        t
    }

    #[test]
    fn markdown_incremental_layout_equals_fresh() {
        let st = style();
        let mut text = rich();
        let mut seed = 12345u64;
        for i in 0..120 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let mut at = (seed >> 33) as usize % (text.len() + 1);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            text.insert_str(
                at,
                ["a", "\n", "```\n", "$$", "---\n", "|", "*"][(seed >> 20) as usize % 7],
            );
            let job = layout(&text, FileKind::Markdown, &st, 500.0);
            check_job(&job, &text);
            let mut spans = Vec::new();
            iron_sheets_md::highlight(&text, &mut spans);
            let fm = Formats::new(&st);
            let mut want: Vec<TextFormat> = Vec::new();
            for sp in &spans {
                for _ in sp.range.clone() {
                    want.push(fm.slots[md_slot(sp.tok) as usize].clone());
                }
            }
            assert!(per_byte(&job) == want, "edit {i}");
        }
    }

    fn whole(
        ui: &egui::Ui,
        c: &super::super::paragraphs::LineCache,
        wrap: f32,
    ) -> std::sync::Arc<egui::Galley> {
        let units: Vec<_> = (0..c.len())
            .filter_map(|i| c.paragraph(i).map(|(_, g)| g.clone()))
            .collect();
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = wrap;
        std::sync::Arc::new(egui::Galley::concat(
            std::sync::Arc::new(job),
            &units,
            ui.pixels_per_point(),
        ))
    }

    fn same_galley(a: &egui::Galley, b: &egui::Galley, ctx: &str) {
        assert_eq!(a.rows.len(), b.rows.len(), "{ctx}: row count");
        assert_eq!(a.rect, b.rect, "{ctx}: rect");
        for (i, (x, y)) in a.rows.iter().zip(&b.rows).enumerate() {
            assert_eq!(x.pos, y.pos, "{ctx}: row {i} pos");
            assert_eq!(x.ends_with_newline, y.ends_with_newline, "{ctx}: row {i}");
            assert_eq!(
                x.row.glyphs.len(),
                y.row.glyphs.len(),
                "{ctx}: row {i} glyphs"
            );
            let col = |r: &egui::epaint::text::PlacedRow| {
                r.row
                    .visuals
                    .mesh
                    .vertices
                    .iter()
                    .map(|v| (v.pos, v.color))
                    .collect::<Vec<_>>()
            };
            assert!(col(x) == col(y), "{ctx}: row {i} colours differ");
        }
    }

    #[cfg(feature = "typst")]
    fn colour_at(job: &LayoutJob, text: &str, needle: &str) -> Color32 {
        let at = text.find(needle).expect("needle");
        per_byte(job)[at].color
    }

    #[cfg(feature = "typst")]
    #[test]
    fn math_is_highlighted_by_its_syntax() {
        use iron_sheets_core::config::MathSyntax;
        let st = style();
        let text = "A $frac(a, 2) + alpha_i$ b\n\n$$\n\\sum_{k} \\frac{x}{2}\n$$\n";
        set_math_syntax(Some(MathSyntax::Auto));
        let job = layout(text, FileKind::Markdown, &st, 500.0);
        check_job(&job, text);
        assert_eq!(colour_at(&job, text, "$frac"), st.marker, "delimiter");
        assert_eq!(colour_at(&job, text, "frac"), st.link, "Typst function");
        assert_eq!(colour_at(&job, text, "alpha"), st.tag, "Typst symbol");
        assert_eq!(colour_at(&job, text, "_i"), st.keyword, "attachment");
        assert_eq!(colour_at(&job, text, "\\frac"), st.link, "LaTeX command");
        assert_eq!(colour_at(&job, text, "{k}"), st.marker, "LaTeX group");
        let fence = "```math\n\\frac{a}{2}\n```\n";
        let spans = super::super::codehl::spans(
            fence,
            &{
                let mut v = Vec::new();
                iron_sheets_md::highlight(fence, &mut v);
                v.iter()
                    .map(|s| (s.range.len() as u32, s.tok))
                    .collect::<Vec<_>>()
            },
            |_, _| CodeHl::Plain,
        );
        assert!(
            spans
                .iter()
                .any(|&(a, b, c)| &fence[a..b] == "\\frac" && c == Some(CodeClass::Func)),
            "a math fence is highlighted as math: {spans:?}"
        );
        set_math_syntax(Some(MathSyntax::Typst));
        let job = layout(text, FileKind::Markdown, &st, 500.0);
        assert_ne!(
            colour_at(&job, text, "\\frac"),
            st.link,
            "forced Typst: no LaTeX command"
        );
        set_math_syntax(None);
        let job = layout(text, FileKind::Markdown, &st, 500.0);
        assert_eq!(
            colour_at(&job, text, "frac"),
            st.math,
            "math off: one colour"
        );
    }

    #[test]
    fn math_growth_takes_ranges_inside_a_character() {
        let text = "$$\nab\u{1F600}c\nx\n$$\n";
        let all = |_: usize, _: usize| true;
        assert_eq!(grow_over_math(text, 3..8, all), 0..text.len());
        assert_eq!(math_block(text, 7, all), Some(0..text.len()));
    }

    #[test]
    fn an_edit_in_a_display_block_restyles_the_whole_block() {
        use super::super::paragraphs::Sections;
        let st = style();
        let a = "intro\n\n$$\nsin alpha\ny\nx\n$$\n\nend\n";
        let b = "intro\n\n$$\nsin alpha\ny\n\\frac{a}{2}\n$$\n\nend\n";
        set_math_syntax(Some(iron_sheets_core::config::MathSyntax::Auto));
        incremental_source(a, FileKind::Markdown, &st, None);
        let line2 = a.find("sin").expect("line 2");
        let ctx_a = incremental_source(a, FileKind::Markdown, &st, None)
            .0
            .context(a, line2, line2 + 10);
        let (src, dirty) = incremental_source(b, FileKind::Markdown, &st, None);
        assert!(
            dirty.start <= line2,
            "the line above the edit changes syntax too: dirty {dirty:?}"
        );
        assert!(
            !b[dirty.end..].contains("$$"),
            "dirty reaches the closing $$: {dirty:?}"
        );
        assert!(
            !b[..dirty.start].contains("$$"),
            "and the opening one: {dirty:?}"
        );
        assert_ne!(
            src.context(b, line2, line2 + 10),
            ctx_a,
            "the minimap row of line 2 is redrawn"
        );
        let mut hl = WindowHighlighter::new();
        hl.update(None, a);
        let d = hl.update(Some(a), b);
        let d = grow_big_math(&hl, b, d);
        assert!(d.start <= line2, "big notes too: {d:?}");
        set_math_syntax(None);
    }

    #[cfg(feature = "typst")]
    #[test]
    fn a_display_block_has_one_syntax_and_a_math_fence_needs_no_code_highlighter() {
        use super::super::paragraphs::Sections;
        use iron_sheets_core::config::MathSyntax;
        let st = style();
        let text = "$$\n\\frac{a}{2}\nsin alpha\n$$\n\n```math\n\\frac{a}{2}\n```\n";
        set_math_syntax(Some(MathSyntax::Auto));
        let colour = |needle: &str, from: usize| {
            let (src, _) = incremental_source(text, FileKind::Markdown, &st, None);
            let at = from + text[from..].find(needle).expect("needle");
            let line = text[..at].rfind('\n').map_or(0, |p| p + 1);
            let end = line + text[line..].find('\n').map_or(text.len() - line, |p| p + 1);
            let mut out = Vec::new();
            src.sections(text, line, end, &mut out);
            out.iter()
                .find(|s| s.byte_range.start.0 <= at - line && at - line < s.byte_range.end.0)
                .map(|s| s.format.color)
        };
        assert_ne!(
            colour("alpha", 0),
            Some(st.tag),
            "the LaTeX block keeps alpha plain"
        );
        let fence = text.find("```math").expect("fence");
        assert_eq!(
            colour("\\frac", fence),
            colour("\\frac", 0),
            "math fence as math"
        );
        set_math_syntax(None);
    }

    #[cfg(feature = "typst")]
    #[test]
    fn a_long_display_block_has_one_syntax_and_a_flip_restyles_all_of_it() {
        use super::super::paragraphs::Sections;
        use iron_sheets_core::config::MathSyntax;
        let st = style();
        let mut typ = String::from("intro\n\n$$\nx + 1\n");
        for _ in 0..300 {
            typ.push_str("sin alpha\n");
        }
        typ.push_str("$$\n\nend\n");
        let latex = typ.replacen("x + 1", "\\frac{a}{2}", 1);
        let colour = |src: &dyn Sections, text: &str| {
            let at = text.rfind("alpha").expect("alpha");
            let line = text[..at].rfind('\n').map_or(0, |p| p + 1);
            let end = line + text[line..].find('\n').map_or(text.len() - line, |p| p + 1);
            let mut out = Vec::new();
            src.sections(text, line, end, &mut out);
            out.iter()
                .find(|s| s.byte_range.start.0 <= at - line && at - line < s.byte_range.end.0)
                .map(|s| s.format.color)
        };
        set_math_syntax(Some(MathSyntax::Auto));
        let last = latex.rfind("alpha").expect("alpha");
        let (src, _) = incremental_source(&typ, FileKind::Markdown, &st, None);
        let typst_colour = colour(&src, &typ);
        let (src, dirty) = incremental_source(&latex, FileKind::Markdown, &st, None);
        let latex_colour = colour(&src, &latex);
        assert_ne!(
            latex_colour, typst_colour,
            "300 lines below, the block is still LaTeX"
        );
        assert!(
            dirty.end > last,
            "the flip restyles the whole block: {dirty:?}"
        );
        let mut hl = WindowHighlighter::new();
        hl.update(None, &typ);
        let d = hl.update(Some(&typ), &latex);
        let d = grow_big_math(&hl, &latex, d);
        assert!(d.end > last, "big notes too: {d:?}");
        assert_eq!(colour(&big_source(Some(&hl), &st), &latex), latex_colour);
        set_math_syntax(None);
    }

    #[test]
    fn a_paste_ending_in_the_head_of_another_block_grows_to_its_end() {
        let mut text = String::from("$$\na\n$$\n\n$$\nb\n");
        text.push_str(&"c\n".repeat(300));
        text.push_str("$$\n");
        let mut hl = WindowHighlighter::new();
        hl.update(None, &text);
        let dirty = text.find('a').expect("a")..text.find('b').expect("b") + 1;
        assert_eq!(grow_big_math(&hl, &text, dirty.clone()).end, text.len());
        let all_math = |a: usize, _: usize| !text[a..].starts_with('\n');
        assert_eq!(grow_over_math(&text, dirty, all_math).end, text.len());
    }

    #[cfg(feature = "typst")]
    #[test]
    fn math_tokens_are_cached_per_formula() {
        use iron_sheets_core::config::MathSyntax;
        let st = style();
        set_math_syntax(Some(MathSyntax::Typst));
        let misses = || MATH_MISSES.with(std::cell::Cell::get);
        let mut text = String::from("x $a + b$ y $c + d$ z\n");
        layout(&text, FileKind::Markdown, &st, 500.0);
        let before = misses();
        text.insert_str(text.find("d$").expect("d"), "e + ");
        layout(&text, FileKind::Markdown, &st, 500.0);
        assert_eq!(
            misses() - before,
            1,
            "only the edited formula is tokenized again"
        );
        text.insert(0, 'w');
        layout(&text, FileKind::Markdown, &st, 500.0);
        assert_eq!(
            misses() - before,
            1,
            "typing outside formulas tokenizes nothing"
        );
        set_math_syntax(None);
    }

    #[test]
    fn glyph_substitution_moves_the_sections_with_the_text() {
        let f = TextFormat::default();
        let sec = |a: usize, b: usize| LayoutSection {
            leading_space: 0.0,
            wrap_indent: 0.0,
            byte_range: ByteIndex(a)..ByteIndex(b),
            format: f.clone(),
        };
        let mut secs = vec![sec(0, 1), sec(1, 2), sec(2, 5), sec(5, 8)];
        let shown = substitute_glyphs("- [ ] a\n", &[(0..1, '•'), (2..3, '☐')], &mut secs);
        assert_eq!(shown, "• ☐ ] a\n");
        assert_eq!(
            shown.chars().count(),
            "- [ ] a\n".chars().count(),
            "carets map by char index"
        );
        let ranges: Vec<_> = secs
            .iter()
            .map(|s| (s.byte_range.start.0, s.byte_range.end.0))
            .collect();
        assert_eq!(ranges, [(0, 3), (3, 4), (4, 9), (9, 12)]);
        use super::super::live::revealed;
        assert!(
            revealed(&[3..3], 0, 3)
                && revealed(&[3..3], 3, 6)
                && !revealed(&[3..3], 4, 6)
                && !revealed(&[], 0, 9)
        );
    }

    #[test]
    fn live_lines_of_markers_only_keep_their_height() {
        use super::super::paragraphs::{LineCache, View};
        let st = style();
        let text = "#\n# \n- \n> \nx\ny\n";
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600.0, 500.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let view = View::all();
            let mut cache = LineCache::default();
            let caret = super::super::live::Live::new(vec![text.len() - 2..text.len() - 2]);
            let (src, dirty) = incremental_source(text, FileKind::Markdown, &st, None);
            cache.layout_big(ui, text, 500.0, &src.with_live(Some(&caret)), dirty, &view);
            let h = |i: usize| cache.paragraph(i).map_or(0.0, |(_, g)| g.rect.height());
            let row = h(4);
            for i in 0..4 {
                assert!(
                    h(i) >= row * 0.9,
                    "line {i} keeps its height: {} vs {row}",
                    h(i)
                );
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn live_preview_conceals_outside_the_caret_line_and_restates_two_units() {
        use super::super::paragraphs::{LineCache, View};
        let st = style();
        let text = "# Title\n**b** x\n- item\n";
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600.0, 500.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let view = View::all();
            let mut cache = LineCache::default();
            let shown = |c: &LineCache, i: usize| {
                c.paragraph(i)
                    .map(|(_, g)| (g.job.text.clone(), g.rect.width()))
                    .unwrap_or_default()
            };
            let at_top = super::super::live::Live::new(vec![0..0]);
            let (src, dirty) = incremental_source(text, FileKind::Markdown, &st, None);
            let src = src.with_live(Some(&at_top));
            cache.layout_big(ui, text, 500.0, &src, dirty, &view);
            let (t0, w0) = shown(&cache, 0);
            assert!(
                t0.starts_with("# Title"),
                "the caret line is source: {t0:?}"
            );
            let w1 = shown(&cache, 1).1;
            assert!(
                w1 < w0 * 0.6,
                "`**` hidden: the line is narrower than `**b** x` would be"
            );
            assert!(
                shown(&cache, 2).0.starts_with("• item"),
                "a bullet: {:?}",
                shown(&cache, 2).0
            );
            let mid = cache.paragraph(1).map(|(_, g)| g.clone());
            let below = super::super::live::Live::new(vec![
                text.find("- item").unwrap_or(0)..text.find("- item").unwrap_or(0),
            ]);
            let (src, _) = incremental_source(text, FileKind::Markdown, &st, None);
            assert!(
                cache
                    .restate(ui, &view, &src.with_live(Some(&below)))
                    .is_some()
            );
            assert!(
                shown(&cache, 0).1 < w0,
                "the heading conceals its `# ` once the caret left"
            );
            assert!(shown(&cache, 2).0.starts_with("- item"));
            assert!(
                mid.zip(cache.paragraph(1))
                    .is_some_and(|(a, (_, b))| std::sync::Arc::ptr_eq(&a, b)),
                "the line in between is kept"
            );
            let (src, _) = incremental_source(text, FileKind::Markdown, &st, None);
            assert!(
                cache
                    .restate(ui, &view, &src.with_live(Some(&below)))
                    .is_none(),
                "nothing changed: nothing to do"
            );
            let (src, _) = incremental_source(text, FileKind::Markdown, &st, None);
            assert!(cache.restate(ui, &view, &src).is_some(), "back to Source");
            assert!(
                shown(&cache, 2).0.starts_with("- item") && shown(&cache, 1).1 > w1 * 2.0,
                "`**b** x` in full again"
            );
        });
        out.textures_delta.clear();
    }

    #[test]
    fn big_path_equals_whole_note_layout() {
        use super::super::paragraphs::View;
        let st = style();
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600.0, 500.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            for seed0 in [777u64, 4242, 99] {
                let mut text = rich();
                let mut hl = WindowHighlighter::new();
                let mut big = super::super::paragraphs::LineCache::default();
                let mut seed = seed0;
                for i in 0..150 {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let mut at = (seed >> 33) as usize % (text.len() + 1);
                    while !text.is_char_boundary(at) {
                        at -= 1;
                    }
                    match (seed >> 12) % 5 {
                        0 => {
                            let mut end = (at + (seed >> 40) as usize % 200).min(text.len());
                            while !text.is_char_boundary(end) {
                                end += 1;
                            }
                            text.replace_range(at..end, "");
                        }
                        _ => text.insert_str(
                            at,
                            [
                                "a", "\n", "```\n", "$$", "---\n", "|", "*", "<!--", "-->\n",
                                "\n\n",
                            ][(seed >> 20) as usize % 10],
                        ),
                    }
                    let wrap = if i % 40 == 39 { 300.0 } else { 500.0 };
                    let dirty = hl.update(big.text(), &text);
                    let src = big_source(Some(&hl), &st);
                    let view = View {
                        y: ((seed >> 5) % 4000) as f32,
                        h: 500.0,
                        carets: [Some(at.min(text.len())), None],
                        target: None,
                    };
                    big.layout_big(ui, &text, wrap, &src, dirty, &view);
                    let bad = big.unit_stats().overlapping;
                    assert_eq!(
                        bad, 0,
                        "seed {seed0} edit {i}: partial layout has a gap or overlap: {bad} units"
                    );
                    if big.refocus_with(ui, &View::all(), Some(&src)).is_none() {
                        big.layout_big(ui, &text, wrap, &src, 0..0, &View::all());
                    }
                    let mine = whole(ui, &big, wrap);
                    let job = layout(&text, FileKind::Markdown, &st, wrap);
                    let want = ui.fonts_mut(|f| f.layout_job(job));
                    same_galley(&mine, &want, &format!("seed {seed0} edit {i}"));
                }
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    #[ignore]
    fn big_layout_bench() {
        use super::super::paragraphs::{LineCache, View};
        use iron_sheets_app_core::platform::Waker;
        struct NoWake;
        impl Waker for NoWake {
            fn wake(&self) {}
        }
        let shared = crate::preview::markdown::codehl::SyntectHighlighter::shared(
            &(std::sync::Arc::new(NoWake) as std::sync::Arc<dyn Waker>),
        );
        let st = style();
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 700.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            for mb in [1usize, 5] {
              for on in [false, true] {
                let code: Option<&dyn CodeHighlighter> = on.then_some(&*shared as &dyn CodeHighlighter);
                let mut text = String::new();
                while text.len() < mb << 20 {
                    text.push_str(&rich());
                }
                let mut hl = WindowHighlighter::new();
                let mut big = LineCache::default();
                let t = std::time::Instant::now();
                let dirty = hl.update(None, &text);
                let t_hl = t.elapsed();
                let src = big_source(Some(&hl), &st).with_code(code);
                let view = View { y: 100_000.0, h: 700.0, carets: [Some(text.len() / 2), None], target: None };
                let t = std::time::Instant::now();
                big.layout_big(ui, &text, 800.0, &src, dirty, &view);
                let t_open = t.elapsed();
                let mut times = Vec::new();
                let mut at = text.len() / 2;
                while !text.is_char_boundary(at) || text.as_bytes()[at] != b' ' {
                    at += 1;
                }
                for _ in 0..30 {
                    text.insert(at, 'a');
                    let t = std::time::Instant::now();
                    let dirty = hl.update(big.text(), &text);
                    let src = big_source(Some(&hl), &st).with_code(code);
                    big.layout_big(ui, &text, 800.0, &src, dirty, &view);
                    times.push(t.elapsed());
                }
                times.sort();
                let mut scroll = Vec::new();
                for k in 0..30 {
                    let v = View { y: 120_000.0 + k as f32 * 2100.0, h: 700.0, carets: [None, None], target: None };
                    let src = big_source(Some(&hl), &st).with_code(code);
                    let t = std::time::Instant::now();
                    big.refocus_with(ui, &v, Some(&src));
                    scroll.push(t.elapsed());
                }
                scroll.sort();
                eprintln!(
                    "BIGLAYOUT {mb} MB code {on}: highlighter cold {:.1} ms, first layout {:.1} ms, keystroke (update + layout) median {:.2} ms, scroll step median {:.2} ms",
                    t_hl.as_secs_f64() * 1e3,
                    t_open.as_secs_f64() * 1e3,
                    times[15].as_secs_f64() * 1e3,
                    scroll[15].as_secs_f64() * 1e3
                );
              }
            }
        });
        out.textures_delta.clear();
    }

    #[cfg(feature = "typst")]
    #[test]
    fn typst_layout_equals_reference() {
        let st = style();
        let mut text = String::new();
        for i in 0..40 {
            text.push_str(&format!("= H{i}\n\nSome *strong* #f(1)[x] $a^2$\n\n```rust\nfn x() {{}}\n```\n\n#let y = {{\n  1 + 2\n}}\n\n"));
        }
        let mut seed = 99u64;
        for i in 0..60 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let mut at = (seed >> 33) as usize % (text.len() + 1);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            text.insert_str(
                at,
                ["a", "\n", "#", "(", " ", "*"][(seed >> 20) as usize % 6],
            );
            let job = layout(&text, FileKind::Typst, &st, 500.0);
            check_job(&job, &text);
            let mut spans = Vec::new();
            iron_sheets_typst::highlight(&text, &mut spans);
            let fm = Formats::new(&st);
            let mut want: Vec<TextFormat> = Vec::new();
            for (r, tok) in &spans {
                for _ in r.clone() {
                    want.push(fm.slots[typ_slot(*tok) as usize].clone());
                }
            }
            assert!(per_byte(&job) == want, "edit {i}");
        }
    }

    #[test]
    fn code_blocks_get_their_class_colours_and_sections_still_tile() {
        use iron_sheets_app_core::services::{CodeHl, CodeRun, NoHighlight};
        struct Fake;
        impl CodeHighlighter for Fake {
            fn get(&self, _: &str, body: &str) -> CodeHl {
                let end = body.find(' ').unwrap_or(body.len()) as u32;
                CodeHl::Runs(
                    vec![CodeRun {
                        start: 0,
                        end,
                        class: CodeClass::Kw,
                    }]
                    .into(),
                )
            }
        }
        let st = style();
        let text = "a\n```rs\nfn\né x\n```\n";
        let job = layout_with(text, FileKind::Markdown, &st, 500.0, Some(&Fake));
        check_job(&job, text);
        let at = |b: usize| {
            job.sections
                .iter()
                .find(|s| s.byte_range.contains(&ByteIndex(b)))
                .map(|s| s.format.color)
                .unwrap_or_default()
        };
        let (fn_at, x_at) = (text.find("fn").unwrap_or(0), text.find("x\n").unwrap_or(0));
        assert_eq!(at(fn_at), st.keyword);
        assert_eq!(
            at(x_at),
            st.text,
            "gaps between runs use the plain text colour"
        );
        let t2 = "```rs\nplain\n```\n```zz\nplain\n```\n";
        let j2 = layout_with(t2, FileKind::Markdown, &st, 500.0, Some(&NoHighlight));
        assert!(
            j2.sections
                .iter()
                .filter(|s| s.format.background != egui::Color32::TRANSPARENT)
                .all(|s| s.format.expand_bg == 0.0)
        );
        let at2 = |b: usize| {
            j2.sections
                .iter()
                .find(|s| s.byte_range.contains(&ByteIndex(b)))
                .map(|s| s.format.color)
                .unwrap_or_default()
        };
        assert_eq!(
            at2(7),
            st.text,
            "block without runs uses the plain text colour"
        );
        assert_eq!(at(0), st.text);
        assert!(per_byte(&layout(text, FileKind::Markdown, &st, 500.0)) != per_byte(&job));
        let t3 = "> ```rs\n> fn x\n> ```\n\n- a\n  ```rs\n  fn y\n  ```\n";
        let j3 = layout_with(t3, FileKind::Markdown, &st, 500.0, Some(&Fake));
        check_job(&j3, t3);
        let col = |b: usize| per_byte(&j3)[b].color;
        assert_eq!(
            col(t3.find("fn x").unwrap_or(0)),
            st.keyword,
            "quoted fence"
        );
        assert_eq!(
            col(t3.find("> fn").unwrap_or(0)),
            st.quote,
            "quote mark stays"
        );
        assert_eq!(
            col(t3.find("fn y").unwrap_or(0)),
            st.keyword,
            "fence in a list"
        );
    }

    #[test]
    fn two_texts_keep_their_own_cache_and_limit_still_applies() {
        let st = style();
        let a = rich();
        let b = "# other\n\ntext\n".repeat(50);
        for _ in 0..3 {
            check_job(&layout(&a, FileKind::Markdown, &st, 400.0), &a);
            check_job(&layout(&b, FileKind::Markdown, &st, 400.0), &b);
        }
        TEST_LIMIT.with(|c| c.set(Some(10)));
        let j = layout(&a, FileKind::Markdown, &st, 400.0);
        TEST_LIMIT.with(|c| c.set(None));
        assert!(j.sections.iter().all(|s| s.format.color == st.text));
    }

    fn para_ranges(text: &str) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut start = 0;
        while start < text.len() {
            let mut end = text[start..].find('\n').map_or(text.len(), |i| start + i);
            if end == text.len() - 1 && text.ends_with('\n') {
                end += 1;
            }
            out.push((start, end));
            start = end + 1;
        }
        out
    }

    fn job_line_sections(
        job: &LayoutJob,
        start: usize,
        end: usize,
    ) -> Vec<(std::ops::Range<usize>, TextFormat)> {
        if start == end {
            for s in &job.sections {
                if s.byte_range.start.0 <= start && start < s.byte_range.end.0 {
                    return vec![(0..0, s.format.clone())];
                }
            }
            return Vec::new();
        }
        let mut out = Vec::new();
        for s in &job.sections {
            if s.byte_range.end.0 <= start || s.byte_range.start.0 >= end {
                continue;
            }
            let a = s.byte_range.start.0.max(start) - start;
            let b = s.byte_range.end.0.min(end) - start;
            if a < b {
                out.push((a..b, s.format.clone()));
            }
        }
        out
    }

    fn assert_sections_match_layout_with(
        text: &str,
        kind: FileKind,
        st: &EditorStyle,
        code: Option<&dyn CodeHighlighter>,
        ctx: &str,
    ) {
        use super::super::paragraphs::Sections;
        let want_job = layout_with(text, kind, st, 500.0, code);
        let (eager, _) = incremental_source(text, kind, st, code);
        let lazy = incremental_source_lazy(kind, st, code);
        let mut out = Vec::new();
        for (i, (start, end)) in para_ranges(text).into_iter().enumerate() {
            let want = job_line_sections(&want_job, start, end);
            for (mode, src) in [("eager", &eager), ("lazy", &lazy)] {
                src.sections(text, start, end, &mut out);
                let got: Vec<_> = out
                    .iter()
                    .map(|s| (s.byte_range.start.0..s.byte_range.end.0, s.format.clone()))
                    .collect();
                assert_eq!(got, want, "{ctx} ({mode}) line {i} ({start}..{end})");
            }
        }
    }

    #[test]
    fn overlay_splits_sections_at_the_borders_of_decorations() {
        let fm = Formats::new(&style());
        let f = TextFormat::simple(FontId::monospace(12.0), Color32::WHITE);
        let sec = |a: usize, b: usize| LayoutSection {
            leading_space: 0.0,
            wrap_indent: 0.0,
            byte_range: ByteIndex(a)..ByteIndex(b),
            format: f.clone(),
        };
        let deco = |a: usize, b: usize| Deco::new(a..b, DecoStyle::Squiggle);
        let mut secs = vec![sec(0, 5), sec(5, 9), sec(9, 9), sec(9, 12), sec(12, 14)];
        overlay(&mut secs, &mut [], &fm);
        assert_eq!(secs.len(), 5, "no decorations: untouched");
        overlay(&mut secs, &mut [deco(10, 11), deco(3, 7)], &fm);
        let got: Vec<_> = secs
            .iter()
            .map(|s| {
                (
                    s.byte_range.start.0,
                    s.byte_range.end.0,
                    s.format.underline != Stroke::NONE,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (0, 3, false),
                (3, 5, true),
                (5, 7, true),
                (7, 9, false),
                (9, 9, false),
                (9, 10, false),
                (10, 11, true),
                (11, 12, false),
                (12, 14, false)
            ]
        );
    }

    #[test]
    fn virtual_links_underline_in_their_own_colour() {
        let mut st = style();
        st.vlink = Color32::from_rgb(1, 2, 3);
        let fm = Formats::new(&st);
        let f = TextFormat::simple(FontId::monospace(12.0), Color32::WHITE);
        let mut secs = vec![LayoutSection {
            leading_space: 0.0,
            wrap_indent: 0.0,
            byte_range: ByteIndex(0)..ByteIndex(4),
            format: f,
        }];
        let d = |a: usize, b: usize, style| Deco::new(a..b, style);
        overlay(
            &mut secs,
            &mut [
                d(0, 2, DecoStyle::VirtualLink),
                d(2, 4, DecoStyle::Underline),
            ],
            &fm,
        );
        let got: Vec<_> = secs.iter().map(|s| s.format.underline.color).collect();
        assert_eq!(got, [st.vlink, fm.slots[F::Link as usize].color]);
    }

    #[test]
    fn overlay_paints_each_style_and_overlaps_from_several_modules() {
        let fm = Formats::new(&style());
        let f = TextFormat::simple(FontId::monospace(12.0), Color32::WHITE);
        let mut secs = vec![LayoutSection {
            leading_space: 0.0,
            wrap_indent: 0.0,
            byte_range: ByteIndex(0)..ByteIndex(10),
            format: f,
        }];
        let d = |a: usize, b: usize, style| Deco::new(a..b, style);
        overlay(
            &mut secs,
            &mut [
                d(8, 9, DecoStyle::Underline),
                d(2, 6, DecoStyle::Highlight),
                d(0, 4, DecoStyle::Squiggle),
            ],
            &fm,
        );
        let link = fm.slots[F::Link as usize].color;
        let tint = fm.slots[F::Highlight as usize].background;
        assert_ne!(tint, Color32::TRANSPARENT);
        let got: Vec<_> = secs
            .iter()
            .map(|s| {
                (
                    s.byte_range.start.0..s.byte_range.end.0,
                    s.format.underline.color,
                    s.format.background,
                )
            })
            .collect();
        let none = Color32::TRANSPARENT;
        assert_eq!(
            got,
            [
                (0..2, SQUIGGLE, none),
                (2..4, SQUIGGLE, tint),
                (4..6, none, tint),
                (6..8, none, none),
                (8..9, link, none),
                (9..10, none, none),
            ]
        );
    }

    #[test]
    fn decorations_merge_alike_in_the_whole_note_and_the_incremental_layout_and_skip_code() {
        use super::super::paragraphs::Sections;
        use iron_sheets_app_core::modules::{DecoStyle, Module, ModuleCx};
        use iron_sheets_app_core::platform::Waker;
        struct NoWake;
        impl Waker for NoWake {
            fn wake(&self) {}
        }
        struct Bad;
        impl Module for Bad {
            fn id(&self) -> &'static str {
                "bad"
            }
            fn decorate(
                &self,
                _: &Path,
                text: &str,
                skip: &[Range<usize>],
                out: &mut Vec<Deco>,
            ) -> bool {
                out.extend(
                    text.match_indices("bad")
                        .filter(|(i, _)| !skip.iter().any(|s| s.contains(i)))
                        .map(|(i, _)| Deco::new(i..i + 3, DecoStyle::Squiggle)),
                );
                false
            }
        }
        let waker: std::sync::Arc<dyn Waker> = std::sync::Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut reg = Registry::default();
        reg.enable(
            Box::new(Bad),
            &mut ModuleCx {
                waker: &waker,
                commands: &mut cmds,
            },
        );
        let text =
            "# bad title\n\nsome bad `bad` words\n\n```\nbad\n```\n\n> bad [[bad]] <b>bad</b>\n\n";
        let st = style();
        let d = Some(Decos {
            reg: &reg,
            path: Path::new("a.md"),
            surface: iron_sheets_app_core::modules::SURFACE_SOURCE,
        });
        let job = layout_decorated(text, FileKind::Markdown, &st, 500.0, None, d);
        let under: Vec<&str> = job
            .sections
            .iter()
            .filter(|s| s.format.underline.color == SQUIGGLE)
            .map(|s| &text[s.byte_range.start.0..s.byte_range.end.0])
            .collect();
        assert_eq!(
            under, ["bad"; 4],
            "title, plain word, quote, text between html tags; not code span, fence, wiki link"
        );
        let lazy = incremental_source_lazy(FileKind::Markdown, &st, None).with_decos(d);
        let mut out = Vec::new();
        for (i, (start, end)) in para_ranges(text).into_iter().enumerate() {
            lazy.sections(text, start, end, &mut out);
            let got: Vec<_> = out
                .iter()
                .map(|s| (s.byte_range.start.0..s.byte_range.end.0, s.format.clone()))
                .collect();
            assert_eq!(got, job_line_sections(&job, start, end), "line {i}");
        }
        let plain = layout_with(text, FileKind::Markdown, &st, 500.0, None);
        assert!(
            plain
                .sections
                .iter()
                .all(|s| s.format.underline.color != SQUIGGLE)
        );
    }

    #[test]
    fn a_decoration_for_other_surfaces_is_left_out() {
        use iron_sheets_app_core::modules::{
            DecoExtra, DecoStyle, Module, ModuleCx, SURFACE_LIVE, SURFACE_PREVIEW, SURFACE_SOURCE,
        };
        use iron_sheets_app_core::platform::Waker;
        struct NoWake;
        impl Waker for NoWake {
            fn wake(&self) {}
        }
        struct LiveOnly;
        impl Module for LiveOnly {
            fn id(&self) -> &'static str {
                "live-only"
            }
            fn decorate(&self, _: &Path, _: &str, _: &[Range<usize>], out: &mut Vec<Deco>) -> bool {
                out.push(Deco {
                    range: 0..4,
                    style: DecoStyle::Squiggle,
                    extra: Some(Box::new(DecoExtra {
                        surfaces: SURFACE_LIVE | SURFACE_PREVIEW,
                        ..DecoExtra::default()
                    })),
                });
                false
            }
        }
        let waker: std::sync::Arc<dyn Waker> = std::sync::Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut reg = Registry::default();
        reg.enable(
            Box::new(LiveOnly),
            &mut ModuleCx {
                waker: &waker,
                commands: &mut cmds,
            },
        );
        let st = style();
        let squiggles = |surface| {
            let d = Some(Decos {
                reg: &reg,
                path: Path::new("a.md"),
                surface,
            });
            layout_decorated("some words\n", FileKind::Markdown, &st, 500.0, None, d)
                .sections
                .iter()
                .filter(|s| s.format.underline.color == SQUIGGLE)
                .count()
        };
        assert_eq!(squiggles(SURFACE_SOURCE), 0);
        assert_eq!(squiggles(SURFACE_LIVE), 1);
    }

    #[test]
    fn incremental_source_sections_match_layout_with() {
        use iron_sheets_app_core::services::{CodeHl, CodeRun, NoHighlight};
        struct MultiLineCode;
        impl CodeHighlighter for MultiLineCode {
            fn get(&self, lang: &str, body: &str) -> CodeHl {
                if lang == "plain" {
                    return CodeHl::Plain;
                }
                let mid = body.len() / 2;
                let mid = (mid..=body.len())
                    .find(|&i| body.is_char_boundary(i))
                    .unwrap_or(body.len());
                CodeHl::Runs(
                    vec![
                        CodeRun {
                            start: 0,
                            end: mid as u32,
                            class: CodeClass::Kw,
                        },
                        CodeRun {
                            start: mid as u32,
                            end: body.len() as u32,
                            class: CodeClass::Comment,
                        },
                    ]
                    .into(),
                )
            }
        }
        let st = style();
        let md_cases = [
            "---\ntitle: Demo\n---\n\n# H1\n\n**b** *i* ~~s~~ `c` [[Wiki|a]] $x^2$\n\n```rs\nfn a() {}\n\nfn b() {}\n```\n\n> ```rs\n> quoted\n> ```\n\n  ```rs\n  indented\n  ```\n\n```plain\nplain\n```\n\n```rs\n```\n\n<!--\nmulti\n-->\n\n%%\nhidden\n%%\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n",
            "a\r\n```rs\r\nlet x = 1;\r\n\r\n```\r\ntail without nl",
            "```rs\nunclosed at eof\nline 2\n",
            "a\n\n",
        ];
        for (i, md) in md_cases.iter().enumerate() {
            assert_sections_match_layout_with(
                md,
                FileKind::Markdown,
                &st,
                None,
                &format!("md plain {i}"),
            );
            assert_sections_match_layout_with(
                md,
                FileKind::Markdown,
                &st,
                Some(&MultiLineCode),
                &format!("md codehl {i}"),
            );
            assert_sections_match_layout_with(
                md,
                FileKind::Markdown,
                &st,
                Some(&NoHighlight),
                &format!("md nohl {i}"),
            );
        }

        #[cfg(feature = "typst")]
        {
            let typ_cases = [
                "= Heading\n\nSome *strong* and _emph_, `raw`, $a^2 + b^2$.\n\n#let f(x) = {\n  /* multi\n\n  comment */\n  x + 1\n}\n\n```rust\nfn main() {}\n```\n\n@ref <lab>\n\n",
                "// single\n#let unclosed = (\n  1 + 2\n",
                "a\n\n",
            ];
            for (i, typ) in typ_cases.iter().enumerate() {
                assert_sections_match_layout_with(
                    typ,
                    FileKind::Typst,
                    &st,
                    None,
                    &format!("typ {i}"),
                );
            }
        }
    }

    #[test]
    fn incremental_source_layout_big_equals_whole_note_across_edits() {
        use super::super::paragraphs::{LineCache, View};
        use iron_sheets_app_core::services::{CodeHl, CodeRun};
        struct Fake;
        impl CodeHighlighter for Fake {
            fn get(&self, _: &str, body: &str) -> CodeHl {
                let end = body.find(' ').unwrap_or(body.len()) as u32;
                CodeHl::Runs(
                    vec![CodeRun {
                        start: 0,
                        end,
                        class: CodeClass::Kw,
                    }]
                    .into(),
                )
            }
        }
        let st = style();
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600.0, 500.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            for (use_code, seed0) in [(false, 777u64), (true, 4242u64)] {
                let code: Option<&dyn CodeHighlighter> =
                    use_code.then_some(&Fake as &dyn CodeHighlighter);
                let mut text = format!("---\ntitle: Test\n---\n\n{}", rich());
                let mut cache = LineCache::default();
                let mut seed = seed0;
                for i in 0..120 {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let mut at = (seed >> 33) as usize % (text.len() + 1);
                    while !text.is_char_boundary(at) {
                        at -= 1;
                    }
                    match (seed >> 12) % 5 {
                        0 => {
                            let mut end = (at + (seed >> 40) as usize % 200).min(text.len());
                            while !text.is_char_boundary(end) {
                                end += 1;
                            }
                            text.replace_range(at..end, "");
                        }
                        _ => text.insert_str(
                            at,
                            [
                                "a", "\n", "```\n", "$$", "---\n", "|", "*", "<!--", "-->\n",
                                "\n\n",
                            ][(seed >> 20) as usize % 10],
                        ),
                    }
                    let wrap = if i % 40 == 39 { 300.0 } else { 500.0 };
                    let (src, dirty) = incremental_source(&text, FileKind::Markdown, &st, code);
                    let view = View {
                        y: ((seed >> 5) % 4000) as f32,
                        h: 500.0,
                        carets: [Some(at.min(text.len())), None],
                        target: None,
                    };
                    cache.layout_big(ui, &text, wrap, &src, dirty, &view);
                    let bad = cache.unit_stats().overlapping;
                    assert_eq!(
                        bad, 0,
                        "code={use_code} seed={seed0} edit={i}: partial layout overlap: {bad} units"
                    );
                    let lazy = incremental_source_lazy(FileKind::Markdown, &st, code);
                    if cache.refocus_with(ui, &View::all(), Some(&lazy)).is_none() {
                        cache.layout_big(ui, &text, wrap, &lazy, 0..0, &View::all());
                    }
                    let mine = whole(ui, &cache, wrap);
                    let job = layout_with(&text, FileKind::Markdown, &st, wrap, code);
                    let want = ui.fonts_mut(|f| f.layout_job(job));
                    same_galley(
                        &mine,
                        &want,
                        &format!("md incremental code={use_code} seed={seed0} edit={i}"),
                    );
                }
            }
        });
        out.textures_delta.clear();
    }

    #[cfg(feature = "typst")]
    #[test]
    fn incremental_source_typst_layout_big_equals_whole_note_across_edits() {
        use super::super::paragraphs::{LineCache, View};
        let st = style();
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600.0, 500.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let mut text = String::new();
            for i in 0..40 {
                text.push_str(&format!("= H{i}\n\nSome *strong* #f(1)[x] $a^2$\n\n```rust\nfn x() {{}}\n```\n\n#let y = {{\n  /* c */\n  1 + 2\n}}\n\n"));
            }
            let mut cache = LineCache::default();
            let mut seed = 1337u64;
            for i in 0..60 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let mut at = (seed >> 33) as usize % (text.len() + 1);
                while !text.is_char_boundary(at) {
                    at -= 1;
                }
                match (seed >> 12) % 5 {
                    0 => {
                        let mut end = (at + (seed >> 40) as usize % 80).min(text.len());
                        while !text.is_char_boundary(end) {
                            end += 1;
                        }
                        text.replace_range(at..end, "");
                    }
                    _ => text.insert_str(at, ["a", "\n", "#", "(", "/*", "*/", "```\n", "*"][(seed >> 20) as usize % 8]),
                }
                let wrap = if i % 25 == 24 { 320.0 } else { 500.0 };
                let (src, dirty) = incremental_source(&text, FileKind::Typst, &st, None);
                let view = View { y: ((seed >> 5) % 3000) as f32, h: 500.0, carets: [Some(at.min(text.len())), None], target: None };
                cache.layout_big(ui, &text, wrap, &src, dirty, &view);
                let bad = cache.unit_stats().overlapping;
                assert_eq!(bad, 0, "typst edit={i}: partial layout overlap: {bad} units");
                let lazy = incremental_source_lazy(FileKind::Typst, &st, None);
                if cache.refocus_with(ui, &View::all(), Some(&lazy)).is_none() {
                    cache.layout_big(ui, &text, wrap, &lazy, 0..0, &View::all());
                }
                let mine = whole(ui, &cache, wrap);
                let job = layout(&text, FileKind::Typst, &st, wrap);
                let want = ui.fonts_mut(|f| f.layout_job(job));
                same_galley(&mine, &want, &format!("typ incremental edit={i}"));
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn split_points_only_between_ligature_characters() {
        assert_eq!(split_points("a -> b", 0..6), vec![3]);
        assert_eq!(split_points("a<=>b", 0..5), vec![2, 3]);
        assert!(
            split_points("a - b >", 0..7).is_empty(),
            "single characters stay"
        );
        assert_eq!(
            split_points("->=", 1..3),
            vec![2],
            "range ends are not split"
        );
        assert_eq!(
            split_points("é->", 0..4),
            vec![3],
            "non-ASCII neighbours are fine"
        );
        assert!(split_points("", 0..0).is_empty());
    }

    fn sections_of(text: &str, st: &EditorStyle) -> Vec<(String, bool)> {
        let job = layout(text, FileKind::Markdown, st, 800.0);
        check_job(&job, text);
        job.sections
            .iter()
            .map(|s| {
                (
                    text[s.byte_range.start.0..s.byte_range.end.0].to_string(),
                    s.format.background != Color32::TRANSPARENT,
                )
            })
            .collect()
    }

    #[test]
    fn literal_code_splits_only_code_and_never_merges_back() {
        let mut st = style();
        st.font_ligates = true;
        let text = "a -> b `x->y` \n\n```\n=>\n```\n";
        let has = |v: &[(String, bool)], piece: &str| v.iter().any(|(t, _)| t == piece);
        let v = sections_of(text, &st);
        assert!(has(&v, "a -> b "), "{v:?}");
        assert!(
            has(&v, "`x-") && has(&v, ">y`") && has(&v, "=") && has(&v, ">\n"),
            "{v:?}"
        );
        st.ligatures_in_code = true;
        let v = sections_of(text, &st);
        assert!(has(&v, "`x->y`") && has(&v, "=>\n"), "{v:?}");
        st.ligatures = false;
        st.ligatures_in_code = true;
        let v = sections_of(text, &st);
        assert!(has(&v, "a -") && has(&v, "> b "), "{v:?}");
        assert!(v.len() > 8);
        let mut st = style();
        st.font_ligates = true;
        st.code_bg = Color32::TRANSPARENT;
        let v = sections_of(text, &st);
        assert!(
            has(&v, "a -> b ") && has(&v, "`x-") && has(&v, ">y`"),
            "{v:?}"
        );
    }

    #[test]
    fn fonts_without_ligatures_are_never_split() {
        let mut st = style();
        assert!(!st.font_ligates);
        let text = "a -> b `x->y` <=>\n\n```\n=>\n```\n";
        let base = sections_of(text, &st);
        st.ligatures = false;
        assert_eq!(sections_of(text, &st), base);
    }

    #[test]
    fn a_tab_is_as_wide_as_the_tab_width_setting() {
        let ctx = egui::Context::default();
        let width = |w: u8| {
            let choice = crate::theme::FontChoice {
                tab_width: w,
                ..Default::default()
            };
            crate::theme::install_fonts(&ctx, &choice);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 200.0),
                )),
                ..Default::default()
            };
            let mut out = (0.0, 0.0);
            let mut o = ctx.run_ui(input, |ui| {
                let fmt = TextFormat::simple(
                    FontId::new(20.0, FontFamily::Name("editor".into())),
                    Color32::WHITE,
                );
                let g = ui.fonts_mut(|f| {
                    f.layout_job(LayoutJob::single_section("\tx".into(), fmt.clone()))
                });
                let sp =
                    ui.fonts_mut(|f| f.layout_job(LayoutJob::single_section(" x".into(), fmt)));
                out = (g.rows[0].glyphs[1].pos.x, sp.rows[0].glyphs[1].pos.x);
            });
            o.textures_delta.clear();
            out
        };
        let (tab2, space) = width(2);
        let (tab6, _) = width(6);
        assert!(
            (tab2 - 2.0 * space).abs() < 0.5 && (tab6 - 6.0 * space).abs() < 0.5,
            "{tab2} {tab6} {space}"
        );
    }

    #[test]
    #[cfg(feature = "font-lilex")]
    fn lilex_arrow_is_a_ligature_unless_split() {
        let ctx = egui::Context::default();
        let choice = crate::theme::FontChoice {
            editor: "lilex".into(),
            ..Default::default()
        };
        assert!(crate::theme::install_fonts(&ctx, &choice).is_empty());
        let fam = FontFamily::Name("editor".into());
        let fmt = TextFormat::simple(FontId::new(40.0, fam), Color32::WHITE);
        let text = "a -> b";
        let one = LayoutJob::single_section(text.into(), fmt.clone());
        let mut split = LayoutJob {
            text: text.into(),
            ..Default::default()
        };
        for (a, b) in [(0, 3), (3, 4), (4, 6)] {
            split.sections.push(LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: ByteIndex(a)..ByteIndex(b),
                format: fmt.clone(),
            });
        }
        assert_eq!(split.sections.len(), 3);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600.0, 200.0),
            )),
            ..Default::default()
        };
        let lay = |ui: &mut egui::Ui| {
            let (g1, g2) =
                ui.fonts_mut(|f| (f.layout_job(one.clone()), f.layout_job(split.clone())));
            let a = &g1.rows[0].glyphs;
            let b = &g2.rows[0].glyphs;
            assert_eq!(a.len(), text.chars().count(), "one glyph per char");
            assert_eq!(b.len(), a.len());
            let xs: Vec<f32> = a.iter().map(|g| g.pos.x).collect();
            assert!(
                xs.windows(2).all(|w| w[0] < w[1]),
                "caret positions grow: {xs:?}"
            );
            let (l, r) = (&a[2..4], &b[2..4]);
            assert_ne!(
                [l[0].uv_rect.size, l[1].uv_rect.size],
                [r[0].uv_rect.size, r[1].uv_rect.size],
                "the ligature draws other shapes"
            );
            assert_eq!(a[0].uv_rect.size, b[0].uv_rect.size, "`a` is the same");
        };
        ctx.run_ui(input.clone(), |_| {}).textures_delta.clear();
        ctx.run_ui(input, lay).textures_delta.clear();
    }
}

#[cfg(test)]
mod bench {
    use super::*;
    use iron_sheets_app_core::theme_model::editor_colors;
    use std::sync::Arc;
    use std::time::Instant;

    fn md_note() -> String {
        let mut s = String::new();
        let mut i = 0;
        while s.len() < 100 * 1024 {
            s.push_str(&format!("## Section {i}\n\nParagraph {i}: Lorem ipsum dolor sit amet, **consectetur** adipiscing elit, sed do eiusmod tempor [[Ideas]] and `code`, with inline math $x^{i} + y$ and a [link](https://example.org).\n\n- item one {i}\n- [ ] task {i}\n\n> quote {i} with a little more text in it\n\n```rust\nfn f{i}() {{ let a = {i}; }}\n```\n\n"));
            i += 1;
        }
        s
    }

    #[cfg(feature = "typst")]
    fn typ_note() -> String {
        let mut s = String::new();
        let mut i = 0;
        while s.len() < 100 * 1024 {
            s.push_str(&format!("= Heading {i}\n\nSome *strong* and _emph_ text with `raw` and a #link(\"https://x.org\")[link], a label <lab-{i}> and a ref @lab-{i}.\n\n- item one\n- item two with $a^2 + b^2 = c^2$\n\n#let f(x, y: 2) = {{\n  let z = x + y * 3\n  if z > 4 {{ [big #z] }} else {{ [small] }}\n}}\n\n#f(3, y: 5)\n\nPlain paragraph text, long enough to be realistic: lorem ipsum dolor sit amet {i}.\n\n"));
            i += 1;
        }
        s
    }

    fn med(mut v: Vec<f64>) -> f64 {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    }

    #[test]
    fn ligature_split_cost() {
        let text = md_note()
            .replace("`code`,", "`a->b => c`, | --- | -->")
            .replace("quote", "quote ->");
        let para = "Paragraph: a -> b => c != d with `x->y` and [[Ideas]] https://example.org/a-b, again -> and => here.";
        let ctx = egui::Context::default();
        let choice = crate::theme::FontChoice {
            editor: "lilex".into(),
            ..Default::default()
        };
        crate::theme::install_fonts(&ctx, &choice);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 400.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input.clone(), |_| {}).textures_delta.clear();
        let mut shaped = [0.0f64; 3];
        let modes = [
            ("all ligatures", true, true),
            ("default (not in code)", true, false),
            ("off", false, false),
        ];
        for (k, (label, lig, code)) in modes.into_iter().enumerate() {
            let mut st = EditorStyle::from_model(&editor_colors(false, 14.0));
            (st.ligatures, st.ligatures_in_code, st.font_ligates) = (lig, code, true);
            st.font_id.family = FontFamily::Name("editor".into());
            let mut v = Vec::new();
            let mut n = 0;
            for _ in 0..30 {
                let t = Instant::now();
                let j = layout(&text, FileKind::Markdown, &st, 800.0);
                v.push(t.elapsed().as_secs_f64() * 1e3);
                n = j.sections.len();
            }
            let mut sh = Vec::new();
            ctx.run_ui(input.clone(), |ui| {
                for i in 0..200 {
                    let job = layout(&format!("{para} {i}"), FileKind::Markdown, &st, 800.0);
                    let t = Instant::now();
                    std::hint::black_box(ui.fonts_mut(|f| f.layout_job(job)));
                    sh.push(t.elapsed().as_secs_f64() * 1e3);
                }
            })
            .textures_delta
            .clear();
            shaped[k] = med(sh);
            eprintln!(
                "LIG {label}: {n} sections, job build median {:.3} ms, shaped paragraph median {:.4} ms",
                med(v),
                shaped[k]
            );
        }
    }

    fn run(label: &str, kind: FileKind, mut text: String, anchor: &str) {
        let st = EditorStyle::from_model(&editor_colors(false, 14.0));
        let t = Instant::now();
        let job = layout(&text, kind, &st, 800.0);
        let open = t.elapsed().as_secs_f64() * 1e3;
        let sections = job.sections.len();
        let mut v = Vec::new();
        let mut seed = 0x9E3779B97F4A7C15u64;
        for _ in 0..300 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let occ: Vec<usize> = text
                .match_indices(anchor)
                .map(|(k, m)| k + m.len())
                .collect();
            let at = occ[(seed >> 8) as usize % occ.len()];
            text.insert(at, 'x');
            let t = Instant::now();
            let j = layout(&text, kind, &st, 800.0);
            v.push(t.elapsed().as_secs_f64() * 1e3);
            std::hint::black_box(j);
        }
        eprintln!(
            "HLBENCH {label}: {} bytes, {sections} sections; first layout {open:.3} ms; per keystroke layout median {:.3} ms",
            text.len(),
            med(v)
        );
    }

    #[test]
    #[ignore]
    fn layout_bench() {
        run(
            "markdown",
            FileKind::Markdown,
            md_note(),
            "Lorem ipsum dolor sit amet, ",
        );
        #[cfg(feature = "typst")]
        run(
            "typst",
            FileKind::Typst,
            typ_note(),
            "lorem ipsum dolor sit amet",
        );
    }

    #[test]
    #[ignore]
    fn codehl_bench() {
        use iron_sheets_app_core::platform::Waker;
        use iron_sheets_app_core::services::CodeHighlighter;
        struct NoWake;
        impl Waker for NoWake {
            fn wake(&self) {}
        }
        let note = {
            let mut s = md_note();
            for i in 0..20 {
                let at = s.len() / 21 * (i + 1);
                let at = s[at..].find("\n\n").map_or(s.len(), |k| at + k + 2);
                s.insert_str(at, "```rust\nfn main() {\n    let s = \"hi\"; // c\n    println!(\"{}\", 42);\n}\n```\n\n");
            }
            s
        };
        let hl = crate::preview::markdown::codehl::SyntectHighlighter::shared(
            &(Arc::new(NoWake) as Arc<dyn Waker>),
        );
        let st = EditorStyle::from_model(&editor_colors(false, 14.0));
        let _ = layout_with(&note, FileKind::Markdown, &st, 800.0, Some(&*hl));
        std::thread::sleep(std::time::Duration::from_millis(1500));
        for (label, code) in [("off", None), ("on", Some(&*hl as &dyn CodeHighlighter))] {
            let mut text = note.clone();
            let mut v = Vec::new();
            for _ in 0..300 {
                let at = text.find("Lorem ipsum").map_or(0, |k| k + 5);
                text.insert(at, 'x');
                let t = Instant::now();
                std::hint::black_box(layout_with(&text, FileKind::Markdown, &st, 800.0, code));
                v.push(t.elapsed().as_secs_f64() * 1e3);
            }
            eprintln!("CODEHL keystroke layout {label}: median {:.3} ms", med(v));
        }
    }
}
