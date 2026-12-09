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
        && b[..start - 1].iter().rev().take_while(|&&c| c == b'\\').count() % 2 == 0;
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
        MathSyntax::Auto => iron_sheets_md::looks_like_latex(formula),
        s => s == MathSyntax::Latex,
    };
    let before = start.checked_sub(1).map(|i| b[i]);
    let ok = !latex
        && !matches!(before, Some(b'#' | b'"') | Some(b'0'..=b'9'))
        && (manual || cursor - start >= 2);
    ok.then_some(Ctx {
        start,
        end: cursor,
        latex: false,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Session {
    stops: Vec<usize>,
    cur: usize,
}

#[derive(Default)]
pub struct MathComplete {
    items: Vec<usize>,
    ctx: Option<Ctx>,
    sel: usize,
    dismissed: Option<usize>,
    session: Option<Session>,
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
        text: &str,
        cursor: usize,
        version: u64,
        syntax: MathSyntax,
        manual: bool,
    ) {
        let edited = self.seen.is_some_and(|(v, _, _)| v != version);
        let delta = self
            .seen
            .map_or(0, |(_, len, _)| text.len() as isize - len as isize);
        let moved = self.seen.is_some_and(|(_, _, c)| c != cursor);
        self.seen = Some((version, text.len(), cursor));
        self.track(cursor, if edited { delta } else { 0 });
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
        let same = self.ctx.as_ref().is_some_and(|c| c.start == ctx.start && c.latex == ctx.latex);
        let keep = same.then(|| self.items.get(self.sel).copied()).flatten();
        self.items = rank(t, query);
        self.sel = keep
            .and_then(|k| self.items.iter().position(|&i| i == k))
            .unwrap_or(0);
        self.ctx = Some(ctx);
    }

    fn track(&mut self, cursor: usize, delta: isize) {
        let Some(s) = &mut self.session else {
            return;
        };
        let here = s.stops[s.cur];
        if delta != 0 {
            let next = s.stops.get(s.cur + 1).map(|&n| n as isize + delta);
            let inside = cursor >= here && next.is_none_or(|n| cursor as isize <= n);
            if !inside {
                self.session = None;
                return;
            }
            for p in &mut s.stops[s.cur + 1..] {
                *p = (*p as isize + delta).max(0) as usize;
            }
        } else if cursor < s.stops[0] || cursor > *s.stops.last().unwrap_or(&here) {
            self.session = None;
        }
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
        self.session = (stops.len() > 1).then_some(Session { stops, cur: 0 });
        Some(EditOp {
            range: ctx.start..ctx.end,
            insert,
            select: first..first,
        })
    }

    pub fn applied(&mut self, version: u64, len: usize, cursor: usize) {
        self.seen = Some((version, len, cursor));
    }

    pub fn tab(&mut self, back: bool) -> Option<Range<usize>> {
        let s = self.session.as_mut()?;
        if back {
            s.cur = s.cur.saturating_sub(1);
        } else {
            s.cur += 1;
        }
        let at = s.stops[s.cur.min(s.stops.len() - 1)];
        if s.cur + 1 >= s.stops.len() {
            self.session = None;
        }
        Some(at..at)
    }

    pub fn end_session(&mut self) {
        self.session = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_expand_to_ordered_tab_stops() {
        assert_eq!(expand("frac($1, $2)$0"), ("frac(, )".into(), vec![5, 7, 8]));
        assert_eq!(expand("\\sum_{$2}^{$1}"), ("\\sum_{}^{}".into(), vec![9, 6, 10]));
        assert_eq!(expand("x"), ("x".into(), vec![1]));
        assert_eq!(expand("cost $ 5"), ("cost $ 5".into(), vec![8]));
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
        assert!(context(t, 6, MathSyntax::Typst, false).is_none(), "one letter waits");
        assert!(context(t, 6, MathSyntax::Typst, true).is_some(), "unless asked");
        let t = "$arrow.r$";
        let c = context(t, 8, MathSyntax::Typst, false).expect("dotted");
        assert_eq!(&t[c.start..c.end], "arrow.r");
    }

    #[cfg(feature = "typst")]
    #[test]
    fn typing_a_prefix_opens_ranked_items_and_tab_walks_the_snippet() {
        let mut m = MathComplete::default();
        let mut text = String::from("$ $");
        m.update(&text, 1, 1, MathSyntax::Typst, false);
        text.insert_str(1, "fra");
        m.update(&text, 4, 2, MathSyntax::Typst, false);
        assert!(m.active());
        assert_eq!(m.item(0).map(|e| e.label.as_str()), Some("frac"));
        let op = m.accept(0).expect("op");
        assert_eq!((op.range.clone(), op.insert.as_str()), (1..4, "frac(, )"));
        assert_eq!(op.select, 6..6);
        text.replace_range(op.range.clone(), &op.insert);
        m.applied(3, text.len(), 6);
        assert!(m.in_session());
        text.insert_str(6, "a + b");
        m.update(&text, 11, 4, MathSyntax::Typst, false);
        assert!(!m.active(), "a + b offers nothing for one letter");
        assert!(m.in_session());
        assert_eq!(m.tab(false), Some(13..13), "the second stop moved with the typing");
        text.insert(13, '2');
        m.update(&text, 14, 5, MathSyntax::Typst, false);
        assert_eq!(m.tab(false), Some(15..15), "the end stop");
        assert!(!m.in_session());
        assert_eq!(text, "$frac(a + b, 2) $");
    }

    #[cfg(feature = "typst")]
    #[test]
    fn latex_commands_and_escape() {
        let mut m = MathComplete::default();
        let text = "$\\alp$";
        m.update(text, 5, 1, MathSyntax::Auto, true);
        assert_eq!(m.item(0).map(|e| (e.label.as_str(), e.glyph)), Some(("\\alpha", Some('α'))));
        let op = m.accept(0).expect("op");
        assert_eq!((op.insert.as_str(), op.select), ("\\alpha", 7..7));
        assert!(!m.in_session(), "a plain symbol has no stops");
        let mut m = MathComplete::default();
        m.update("$ $", 1, 1, MathSyntax::Auto, false);
        m.update("$\\fr $", 4, 2, MathSyntax::Auto, false);
        assert!(m.active());
        m.dismiss();
        m.update("$\\fra $", 5, 3, MathSyntax::Auto, false);
        assert!(!m.active(), "Esc keeps it closed for this word");
    }

    #[cfg(feature = "typst")]
    #[test]
    fn leaving_the_snippet_ends_the_session() {
        let mut m = MathComplete::default();
        m.update("$ $", 1, 1, MathSyntax::Typst, false);
        m.update("$sqrt $", 5, 2, MathSyntax::Typst, false);
        let i = m.items().position(|e| e.label == "sqrt").unwrap_or(0);
        let op = m.accept(i);
        assert!(op.is_some() && m.in_session());
        m.applied(3, "$sqrt() $".len(), 6);
        m.update("$sqrt() $", 0, 3, MathSyntax::Typst, false);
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
        for (latex, q) in [(false, "ar"), (false, "arrow.r"), (true, "le"), (false, "xyzq")] {
            let t = table(latex);
            let n = 200;
            let s = std::time::Instant::now();
            for _ in 0..n {
                std::hint::black_box(rank(t, std::hint::black_box(q)));
            }
            let us = s.elapsed().as_secs_f64() * 1e6 / n as f64;
            eprintln!("rank {q:?} over {} names: {us:.1} us", t.keys.len());
            assert!(us < 2000.0, "{us} us");
        }
    }
}
