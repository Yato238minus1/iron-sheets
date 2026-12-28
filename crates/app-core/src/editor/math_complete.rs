use iron_sheets_core::config::MathSyntax;
use iron_sheets_md::edit::EditOp;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MathEntry {
    pub label: String,
    pub glyph: Option<char>,
    pub snippet: Option<String>,
}

struct Table {
    entries: Vec<MathEntry>,
    keys: Vec<String>,
}

impl Table {
    fn new(entries: Vec<MathEntry>) -> Table {
        let keys = entries
            .iter()
            .map(|e| e.label.trim_start_matches('\\').to_string())
            .collect();
        Table { entries, keys }
    }
}

#[cfg(feature = "typst")]
fn load(latex: bool) -> Vec<MathEntry> {
    iron_sheets_typst::math_completions(latex)
        .iter()
        .map(|c| MathEntry {
            label: c.label.clone(),
            glyph: c.glyph,
            snippet: c.snippet.clone(),
        })
        .collect()
}

#[cfg(not(feature = "typst"))]
fn load(_latex: bool) -> Vec<MathEntry> {
    Vec::new()
}

fn table(latex: bool) -> &'static Table {
    static TYPST: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    static LATEX: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    let cell = if latex { &LATEX } else { &TYPST };
    cell.get_or_init(|| Table::new(load(latex)))
}

pub fn warm() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("math-complete-warm".into())
            .spawn(|| {
                table(false);
                table(true);
            });
    });
}

const LIMIT: usize = 50;

fn rank(t: &Table, query: &str) -> Vec<usize> {
    let mut out: Vec<usize> = (0..t.keys.len())
        .filter(|&i| t.keys[i].starts_with(query))
        .collect();
    out.sort_by_key(|&i| (t.keys[i].len(), i));
    out.truncate(LIMIT);
    if out.len() < LIMIT && query.len() >= 2 {
        let more = iron_sheets_core::fuzzy::fuzzy_rank(
            query,
            (0..t.keys.len())
                .filter(|i| !t.keys[*i].starts_with(query))
                .map(|i| (i, t.keys[i].as_str())),
            LIMIT - out.len(),
        );
        out.extend(more.into_iter().map(|(i, _)| i));
    }
    out
}

pub fn expand(snippet: &str) -> (String, Vec<usize>) {
    let mut text = String::with_capacity(snippet.len());
    let mut marks: Vec<(u8, usize)> = Vec::new();
    let mut chars = snippet.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek().and_then(|d| d.to_digit(10))) {
            ('$', Some(n)) => {
                chars.next();
                marks.push((if n == 0 { 10 } else { n as u8 }, text.len()));
            }
            _ => text.push(c),
        }
    }
    if !marks.iter().any(|m| m.0 == 10) {
        marks.push((10, text.len()));
    }
    marks.sort_by_key(|m| m.0);
    (text, marks.into_iter().map(|m| m.1).collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Ctx {
    start: usize,
    end: usize,
    latex: bool,
}

fn context(text: &str, cursor: usize, syntax: MathSyntax, manual: bool) -> Option<Ctx> {
    if !text.is_char_boundary(cursor) {
        return None;
    }
    let formula = iron_sheets_md::math_at(text, cursor)?;
    let b = text.as_bytes();
    let mut start = cursor;
    while start > 0 && (b[start - 1].is_ascii_alphabetic() || b[start - 1] == b'.') {
        start -= 1;
    }
    let latex_cmd = start > 0
        && b[start - 1] == b'\\'
        && b[..start - 1]
            .iter()
            .rev()
            .take_while(|&&c| c == b'\\')
            .count()
            % 2
            == 0;
    if latex_cmd {
        return (manual || cursor > start).then_some(Ctx {
            start: start - 1,
            end: cursor,
            latex: true,
        });
    }
    while start < cursor && b[start] == b'.' {
        start += 1;
    }
    let latex = match syntax {
        MathSyntax::Auto => crate::services::math_looks_like_latex(formula),
        s => s == MathSyntax::Latex,
    };
    let before = start.checked_sub(1).map(|i| b[i]);
    let ok = !latex
        && !matches!(before, Some(b'#' | b'"' | b'0'..=b'9'))
        && (manual || cursor - start >= 2);
    ok.then_some(Ctx {
        start,
        end: cursor,
        latex: false,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabStops {
    stops: Vec<Range<usize>>,
    cur: usize,
}

impl TabStops {
    pub fn new(stops: Vec<Range<usize>>) -> Option<TabStops> {
        (stops.len() > 1).then_some(TabStops { stops, cur: 0 })
    }

    pub fn follow(&mut self, doc: &crate::docs::Doc, since: u64) -> bool {
        use super::transaction::{Assoc, map_pos};
        let Some(changes) = doc.changes_since(since) else {
            return false;
        };
        for edits in changes {
            for (k, r) in self.stops.iter_mut().enumerate() {
                let side = |after| if after { Assoc::After } else { Assoc::Before };
                let map = |p, after| map_pos(edits.iter().cloned(), p, side(after));
                *r = map(r.start, k > self.cur)..map(r.end, k >= self.cur);
            }
        }
        true
    }

    pub fn holds(&self, cursor: usize) -> bool {
        let lo = self.stops.iter().map(|r| r.start).min().unwrap_or(0);
        let hi = self.stops.iter().map(|r| r.end).max().unwrap_or(0);
        let last = self.stops.last();
        (lo..=hi).contains(&cursor) && !last.is_some_and(|r| (r.start..=r.end).contains(&cursor))
    }

    pub fn at_first(&self) -> bool {
        self.cur == 0
    }

    pub fn step(&mut self, back: bool) -> (Range<usize>, bool) {
        self.cur = if back {
            self.cur.saturating_sub(1)
        } else {
            (self.cur + 1).min(self.stops.len() - 1)
        };
        (
            self.stops[self.cur].clone(),
            self.cur + 1 >= self.stops.len(),
        )
    }
}

#[derive(Default)]
pub struct MathComplete {
    items: Vec<usize>,
    ctx: Option<Ctx>,
    sel: usize,
    dismissed: Option<usize>,
    session: Option<TabStops>,
    seen: Option<(u64, usize, usize)>,
}

impl MathComplete {
    pub fn active(&self) -> bool {
        self.ctx.is_some() && !self.items.is_empty()
    }

    pub fn in_session(&self) -> bool {
        self.session.is_some()
    }

    pub fn latex(&self) -> bool {
        self.ctx.as_ref().is_some_and(|c| c.latex)
    }

    pub fn items(&self) -> impl ExactSizeIterator<Item = &'static MathEntry> + '_ {
        let t = table(self.latex());
        self.items.iter().map(move |&i| &t.entries[i])
    }

    pub fn item(&self, i: usize) -> Option<&'static MathEntry> {
        let t = table(self.latex());
        self.items.get(i).map(|&k| &t.entries[k])
    }

    pub fn selected(&self) -> usize {
        self.sel
    }

    pub fn move_sel(&mut self, delta: isize) {
        let n = self.items.len();
        if n > 0 {
            self.sel = (self.sel as isize + delta).rem_euclid(n as isize) as usize;
        }
    }

    pub fn dismiss(&mut self) {
        self.dismissed = self.ctx.as_ref().map(|c| c.start);
        self.close();
    }

    pub fn close(&mut self) {
        self.ctx = None;
        self.items.clear();
    }

    pub fn reset(&mut self) {
        self.close();
        self.session = None;
        self.seen = None;
        self.dismissed = None;
    }

    pub fn update(
        &mut self,
        doc: &crate::docs::Doc,
        cursor: usize,
        syntax: MathSyntax,
        manual: bool,
    ) {
        let (text, version) = (doc.text.as_str(), doc.version);
        let edited = self.seen.is_some_and(|(v, _, _)| v != version);
        let moved = self.seen.is_some_and(|(_, _, c)| c != cursor);
        if let Some((v, ..)) = self.seen.filter(|_| edited) {
            self.session = self.session.take_if(|s| s.follow(doc, v));
        }
        self.seen = Some((version, text.len(), cursor));
        self.session = self.session.take_if(|s| s.holds(cursor));
        if !edited && !manual {
            if moved {
                self.close();
            }
            return;
        }
        let Some(ctx) = context(text, cursor, syntax, manual) else {
            self.close();
            return;
        };
        if !manual && self.dismissed == Some(ctx.start) {
            self.close();
            return;
        }
        self.dismissed = None;
        let t = table(ctx.latex);
        let query = text[ctx.start..ctx.end].trim_start_matches('\\');
        let same = self
            .ctx
            .as_ref()
            .is_some_and(|c| c.start == ctx.start && c.latex == ctx.latex);
        let keep = same.then(|| self.items.get(self.sel).copied()).flatten();
        self.items = rank(t, query);
        self.sel = keep
            .and_then(|k| self.items.iter().position(|&i| i == k))
            .unwrap_or(0);
        self.ctx = Some(ctx);
    }

    pub fn accept(&mut self, i: usize) -> Option<EditOp> {
        let ctx = self.ctx.clone()?;
        let e = self.item(i)?;
        self.close();
        let (insert, stops) = match &e.snippet {
            Some(s) => expand(s),
            None => (e.label.clone(), vec![e.label.len()]),
        };
        let stops: Vec<usize> = stops.into_iter().map(|p| ctx.start + p).collect();
        let first = stops[0];
        self.session = TabStops::new(stops.into_iter().map(|p| p..p).collect());
        Some(EditOp {
            range: ctx.start..ctx.end,
            insert,
            select: first..first,
        })
    }

    pub fn applied(&mut self, version: u64, len: usize, cursor: usize) {
        self.seen = Some((version, len, cursor));
    }

    pub fn at_first_stop(&self) -> bool {
        self.session.as_ref().is_some_and(TabStops::at_first)
    }

    pub fn tab(&mut self, back: bool) -> Option<Range<usize>> {
        let (r, last) = self.session.as_mut()?.step(back);
        if last {
            self.session = None;
        }
        Some(r.start..r.start)
    }

    pub fn end_session(&mut self) {
        self.session = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "typst")]
    use crate::docs::Doc;

    #[test]
    fn snippets_expand_to_ordered_tab_stops() {
        assert_eq!(expand("frac($1, $2)$0"), ("frac(, )".into(), vec![5, 7, 8]));
        assert_eq!(
            expand("\\sum_{$2}^{$1}"),
            ("\\sum_{}^{}".into(), vec![9, 6, 10])
        );
        assert_eq!(expand("x"), ("x".into(), vec![1]));
        assert_eq!(expand("cost $ 5"), ("cost $ 5".into(), vec![8]));
    }

    #[test]
    fn the_syntax_of_a_long_formula_comes_from_its_first_part() {
        let mut t = String::from("$$\n");
        t.push_str(&"x + 1\n".repeat(crate::services::MATH_SOURCE_LIMIT / 6 + 1));
        t.push_str("\\frac{a}{b} + alp");
        let c = context(&t, t.len(), MathSyntax::Auto, false).expect("Typst completion");
        assert_eq!((&t[c.start..c.end], c.latex), ("alp", false));
    }

    #[test]
    fn context_needs_math_and_a_prefix() {
        let t = "a $x + alp$ b";
        let at = t.find("alp").unwrap_or(0) + 3;
        let c = context(t, at, MathSyntax::Auto, false).expect("in math");
        assert_eq!((&t[c.start..c.end], c.latex), ("alp", false));
        assert!(context("plain alp text", 9, MathSyntax::Auto, false).is_none());
        let t = "$x + \\al$";
        let c = context(t, 8, MathSyntax::Auto, false).expect("latex command");
        assert_eq!((&t[c.start..c.end], c.latex), ("\\al", true));
        let t = "$\\frac{a}{b} + al$";
        assert!(
            context(t, t.len() - 1, MathSyntax::Auto, false).is_none(),
            "a bare word in a LaTeX formula is no command"
        );
        let t = "$x + a$";
        assert!(
            context(t, 6, MathSyntax::Typst, false).is_none(),
            "one letter waits"
        );
        assert!(
            context(t, 6, MathSyntax::Typst, true).is_some(),
            "unless asked"
        );
        let t = "$arrow.r$";
        let c = context(t, 8, MathSyntax::Typst, false).expect("dotted");
        assert_eq!(&t[c.start..c.end], "arrow.r");
    }

    #[cfg(feature = "typst")]
    #[test]
    fn typing_a_prefix_opens_ranked_items_and_tab_walks_the_snippet() {
        let mut m = MathComplete::default();
        let mut d = Doc::scratch("$ $");
        m.update(&d, 1, MathSyntax::Typst, false);
        d.apply_edit(1..1, "fra");
        m.update(&d, 4, MathSyntax::Typst, false);
        assert!(m.active());
        assert_eq!(m.item(0).map(|e| e.label.as_str()), Some("frac"));
        let op = m.accept(0).expect("op");
        assert_eq!((op.range.clone(), op.insert.as_str()), (1..4, "frac(, )"));
        assert_eq!(op.select, 6..6);
        d.apply_edit(op.range.clone(), &op.insert);
        m.applied(d.version, d.text.len(), 6);
        assert!(m.in_session());
        d.apply_edit(6..6, "a + b");
        m.update(&d, 11, MathSyntax::Typst, false);
        assert!(!m.active(), "a + b offers nothing for one letter");
        assert!(m.in_session());
        assert_eq!(
            m.tab(false),
            Some(13..13),
            "the second stop moved with the typing"
        );
        d.apply_edit(13..13, "2");
        m.update(&d, 14, MathSyntax::Typst, false);
        assert_eq!(m.tab(false), Some(15..15), "the end stop");
        assert!(!m.in_session());
        assert_eq!(d.text, "$frac(a + b, 2) $");
    }

    #[cfg(feature = "typst")]
    #[test]
    fn edits_elsewhere_map_the_stops() {
        let mut m = MathComplete::default();
        let mut d = Doc::scratch("x $ $");
        m.update(&d, 3, MathSyntax::Typst, false);
        d.apply_edit(3..3, "fra");
        m.update(&d, 6, MathSyntax::Typst, false);
        let op = m.accept(0).expect("op");
        d.apply_edit(op.range.clone(), &op.insert);
        m.applied(d.version, d.text.len(), op.select.start);
        assert_eq!(d.text, "x $frac(, ) $");
        let end = d.text.len();
        d.apply_edit(end..end, " other caret");
        m.update(&d, 8, MathSyntax::Typst, false);
        assert!(
            m.in_session(),
            "an edit after the snippet keeps the session"
        );
        d.apply_edit(8..8, "a");
        m.update(&d, 9, MathSyntax::Typst, false);
        assert_eq!(
            m.tab(false),
            Some(11..11),
            "the second stop moved by the typing only"
        );
    }

    #[cfg(feature = "typst")]
    #[test]
    fn typing_past_the_snippet_or_undoing_it_ends_the_session() {
        let accepted = |typed: &str| {
            let mut m = MathComplete::default();
            let mut d = Doc::scratch("ü $ $");
            m.update(&d, 4, MathSyntax::Typst, false);
            d.apply_edit(4..4, typed);
            m.update(&d, 4 + typed.len(), MathSyntax::Typst, false);
            let op = m.accept(0).expect("op");
            d.apply_edit(op.range.clone(), &op.insert);
            m.applied(d.version, d.text.len(), op.select.start);
            assert!(m.in_session());
            (m, d)
        };
        let (mut m, mut d) = accepted("fra");
        assert_eq!(d.text, "ü $frac(, ) $");
        d.apply_edit(9..9, "ä");
        m.update(&d, 11, MathSyntax::Typst, false);
        assert!(m.in_session());
        m.update(&d, 13, MathSyntax::Typst, false);
        assert!(m.in_session(), "at the second stop by the arrow keys");
        m.update(&d, 14, MathSyntax::Typst, false);
        assert!(!m.in_session(), "after the closing bracket");
        let (mut m, mut d) = accepted("fra");
        d.apply_edit(4..12, "fra");
        m.update(&d, 7, MathSyntax::Typst, false);
        assert!(!m.in_session(), "the snippet is gone");
    }

    #[cfg(feature = "typst")]
    #[test]
    fn latex_commands_and_escape() {
        let mut m = MathComplete::default();
        m.update(&Doc::scratch("$\\alp$"), 5, MathSyntax::Auto, true);
        assert_eq!(
            m.item(0).map(|e| (e.label.as_str(), e.glyph)),
            Some(("\\alpha", Some('α')))
        );
        let op = m.accept(0).expect("op");
        assert_eq!((op.insert.as_str(), op.select), ("\\alpha", 7..7));
        assert!(!m.in_session(), "a plain symbol has no stops");
        let mut m = MathComplete::default();
        let mut d = Doc::scratch("$ $");
        m.update(&d, 1, MathSyntax::Auto, false);
        d.apply_edit(1..1, "\\fr");
        m.update(&d, 4, MathSyntax::Auto, false);
        assert!(m.active());
        m.dismiss();
        d.apply_edit(4..4, "a");
        m.update(&d, 5, MathSyntax::Auto, false);
        assert!(!m.active(), "Esc keeps it closed for this word");
    }

    #[cfg(feature = "typst")]
    #[test]
    fn leaving_the_snippet_ends_the_session() {
        let mut m = MathComplete::default();
        let mut d = Doc::scratch("$ $");
        m.update(&d, 1, MathSyntax::Typst, false);
        d.apply_edit(1..1, "sqrt");
        m.update(&d, 5, MathSyntax::Typst, false);
        let i = m.items().position(|e| e.label == "sqrt").unwrap_or(0);
        let op = m.accept(i).expect("op");
        assert!(m.in_session());
        d.apply_edit(op.range.clone(), &op.insert);
        m.applied(d.version, d.text.len(), 6);
        m.update(&d, 0, MathSyntax::Typst, false);
        assert!(!m.in_session());
    }

    #[cfg(feature = "typst")]
    #[test]
    fn tables_build_once_off_the_ui_thread() {
        let t = std::time::Instant::now();
        warm();
        let (a, b) = (table(false).keys.len(), table(true).keys.len());
        eprintln!("tables: {a} Typst + {b} LaTeX names in {:?}", t.elapsed());
        assert!(a > 1000 && b > 500);
    }

    #[cfg(feature = "typst")]
    #[test]
    fn ranking_is_fast() {
        for (latex, q) in [
            (false, "ar"),
            (false, "arrow.r"),
            (true, "le"),
            (false, "xyzq"),
        ] {
            let t = table(latex);
            let n = 200;
            let us = (0..5)
                .map(|_| {
                    let s = std::time::Instant::now();
                    for _ in 0..n {
                        std::hint::black_box(rank(t, std::hint::black_box(q)));
                    }
                    s.elapsed().as_secs_f64() * 1e6 / f64::from(n)
                })
                .fold(f64::MAX, f64::min);
            eprintln!("rank {q:?} over {} names: {us:.1} us", t.keys.len());
            assert!(us < 2000.0, "{us} us");
        }
    }
}
