use d2_rs_core::CancellationToken;
use d2_rs_core::ast::{self, BlockString, Child, Node as _, Shared};
use d2_rs_core::ir::{Arena, Node, NodeId};
use d2_rs_language::compiler::{self, Compiler};
use d2_rs_target::Diagram;
use d2_rs_text::code::{CodeBudget, CodeWorkError, tokenize_bounded};
use d2_rs_text::markdown::{html::render_markdown_html, html_tree};
use iron_sheets_app_core::i18n::tr;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

const MAX_DEPTH: usize = 128;
const MAX_TEXT: usize = 8 << 10;
const MAX_LINES: usize = 1000;
const MAX_CELLS: usize = 20_000;
const MAX_TEXTS: usize = 32 << 10;
const MAX_NAMES: usize = 2 << 20;
const MAX_CODE_TIME: Duration = Duration::from_secs(1);
const TOO_LONG: Duration = Duration::MAX;
const NO_LANGUAGE: &str = "no-language";
const MAX_LEVELS: usize = 100;
const MAX_TABLES: usize = 3;
const MAX_FORMULA_WORK: u64 = 200_000;

#[derive(Default)]
pub struct Reread {
    shared: Vec<(Shared<BlockString>, usize)>,
    filled: bool,
    into_vars: bool,
}

impl Reread {
    pub fn for_imports(&self) -> Self {
        Self {
            into_vars: self.into_vars,
            ..Self::default()
        }
    }

    pub fn import(&mut self, part: &Self) -> Result<(), String> {
        if !part.shared.is_empty() {
            return Err(tr(
                "a text with variables in an imported file cannot belong to several shapes or connections",
            )
            .into());
        }
        self.filled |= part.filled;
        self.into_vars |= part.into_vars;
        if self.filled && self.into_vars {
            return Err(in_a_variable());
        }
        Ok(())
    }

    pub fn check(&mut self) -> Result<(), String> {
        for (block, known) in &mut self.shared {
            let block = block.read();
            let text = block.value.as_bytes();
            let at = text.as_ptr() as usize;
            if std::mem::replace(known, at) != at {
                plain(text)?;
            }
        }
        Ok(())
    }
}

pub fn source(map: &ast::Map) -> Result<Reread, String> {
    let mut reread = Reread::default();
    nested(map.children(), 0, (false, false), &mut reread)?;
    Ok(reread)
}

fn nested(
    children: Vec<Child>,
    mut depth: usize,
    (many, vars): (bool, bool),
    reread: &mut Reread,
) -> Result<(), String> {
    for c in children {
        let (mut many, mut vars) = (many, vars);
        match &c {
            Child::Key(k) => {
                let k = k.read();
                many |= of_many(&k);
                vars |= [&k.key, &k.edge_key].into_iter().flatten().any(of_vars);
                let edges = k.edges.iter().flat_map(ast::SharedSlice::iter);
                vars |= edges.filter_map(|e| e.read().clone()).any(|e| {
                    let e = e.read();
                    [&e.src, &e.dst].into_iter().flatten().any(of_vars)
                });
            }
            Child::Import(_) => reread.into_vars |= vars,
            Child::Block(b) => {
                let block = b.read();
                let text = block.value.as_bytes();
                if text.windows(2).any(|w| w == b"${") {
                    if vars {
                        return Err(in_a_variable());
                    }
                    plain(text)?;
                    reread.filled = true;
                    if many {
                        reread.shared.push((b.clone(), 0));
                    }
                }
            }
            Child::KeyPath(p) => {
                let p = p.read();
                depth += p.path.as_ref().map_or(0, ast::SharedSlice::len);
            }
            _ => {}
        }
        if depth > MAX_DEPTH {
            return Err(too_deep());
        }
        nested(c.children(), depth, (many, vars), reread)?;
    }
    Ok(())
}

fn of_many(key: &ast::Key) -> bool {
    key.has_glob() || key.edges.as_ref().is_some_and(|e| e.len() > 1)
}

fn of_vars(path: &Shared<ast::KeyPath>) -> bool {
    let path = path.read();
    let parts = path.path.iter().flat_map(ast::SharedSlice::iter);
    parts
        .filter_map(|p| Some(p.read().as_ref()?.read().scalar_string()))
        .any(|name| name.eq_ignore_ascii_case("vars"))
}

fn in_a_variable() -> String {
    tr("a text with variables cannot itself stand in a variable").into()
}

pub struct Texts {
    left: Cell<usize>,
    work: Cell<u64>,
    read: RefCell<HashSet<Vec<u8>>>,
    code: RefCell<HashSet<Vec<u8>>>,
    formulas: RefCell<HashSet<Vec<u8>>>,
    cancel: CancellationToken,
}

impl Texts {
    pub fn new(cancel: &CancellationToken) -> Self {
        Self {
            left: MAX_TEXTS.into(),
            work: Cell::default(),
            read: RefCell::default(),
            code: RefCell::default(),
            formulas: RefCell::default(),
            cancel: cancel.clone(),
        }
    }

    pub fn next_picture(&self) {
        self.left.set(MAX_TEXTS);
        self.work.set(0);
    }

    pub fn check(&self, compiler: &Compiler, root: NodeId) -> Result<(), String> {
        let boards = compiler::board_targets(compiler, root);
        let tweens = boards.iter().filter_map(|(_, b)| compiler.step_tween(*b));
        let mut starts = std::iter::once(&root).chain(tweens.flat_map(|t| &t.frames));
        starts.try_for_each(|n| self.below(&compiler.arena, *n))
    }

    fn go_on(&self) -> Result<(), String> {
        self.cancel.error().map_or(Ok(()), |e| Err(e.to_string()))
    }

    fn below(&self, arena: &Arena, start: NodeId) -> Result<(), String> {
        self.go_on()?;
        self.next_picture();
        let mut todo = vec![(start, 0, 0, false)];
        let mut names = 0;
        while let Some((id, mut depth, mut name, mut always)) = todo.pop() {
            match arena.node(id) {
                Node::Scalar(s) => {
                    let text = s.value.scalar_bytes();
                    let tag = s.value.block_string.as_ref().map(|b| b.read().tag.clone());
                    match tag.as_deref() {
                        _ if always => self.markdown(&text)?,
                        None if is_address(&text) => {}
                        None | Some("md" | "markdown") => self.markdown(&text)?,
                        Some("latex" | "tex") => {}
                        Some(_) => self.code(&text)?,
                    }
                    if matches!(tag.as_deref(), None | Some("latex" | "tex")) {
                        self.formula(&text)?;
                    }
                }
                Node::Field(f) => {
                    depth += 1;
                    let own = f.name.scalar_string().to_ascii_lowercase();
                    always = matches!(own.as_str(), "tooltip" | "annotation");
                    name += own.len() + 1;
                    names += name;
                }
                Node::Edge(_) => names += name,
                Node::Map(_) | Node::Array(_) => {}
            }
            if depth > 2 * MAX_DEPTH {
                return Err(too_deep());
            }
            if names > MAX_NAMES {
                return Err(tr("the diagram has too many or too long names").into());
            }
            let children = arena.children(id).into_iter();
            todo.extend(children.map(|c| (c, depth, name, always)));
        }
        Ok(())
    }

    pub fn markdown(&self, text: &[u8]) -> Result<(), String> {
        let harmless = text.len() <= MAX_LEVELS && !text.contains(&b'<');
        if harmless || self.read.borrow().contains(text) {
            return Ok(());
        }
        self.go_on()?;
        self.admit(plain(text)?)?;
        let (dom, body) = html_tree::parse_document(&render_markdown_html(text));
        let mut todo = vec![(body, 0, 0)];
        while let Some((id, depth, tables)) = todo.pop() {
            let tables = tables + usize::from(dom.is_element(id, "table"));
            if depth > 2 * MAX_LEVELS || tables > MAX_TABLES {
                return Err(too_many_levels());
            }
            todo.extend(dom.children(id).map(|c| (c, depth + 1, tables)));
        }
        self.read.borrow_mut().insert(text.to_vec());
        Ok(())
    }

    fn code(&self, text: &[u8]) -> Result<(), String> {
        if self.code.borrow_mut().insert(text.to_vec()) {
            self.admit(size(text)?)?;
        }
        Ok(())
    }

    fn admit(&self, size: usize) -> Result<(), String> {
        let left = self.left.get().checked_sub(size);
        let all = || tr("the texts and tables in the diagram are longer than 32 kB in all");
        self.left.set(left.ok_or_else(all)?);
        Ok(())
    }

    fn formula(&self, text: &[u8]) -> Result<(), String> {
        if self.formulas.borrow().contains(text) {
            return Ok(());
        }
        let work = self.work.get().saturating_add(formula(text));
        if work > MAX_FORMULA_WORK {
            return Err(tr("a formula in the diagram is nested too deeply").into());
        }
        self.work.set(work);
        self.formulas.borrow_mut().insert(text.to_vec());
        Ok(())
    }
}

fn too_deep() -> String {
    tr("the diagram is nested too deeply").into()
}

fn too_many_levels() -> String {
    tr("a text in the diagram has too many quotes or lists in each other").into()
}

fn is_address(text: &[u8]) -> bool {
    text.starts_with(b"data:") && !text.iter().any(|c| *c <= b' ' || b"<>|`".contains(c))
}

fn plain(text: &[u8]) -> Result<usize, String> {
    let size = size(text)?;
    if text.split(|c| *c == b'\n').any(|l| levels(l) > MAX_LEVELS) {
        return Err(too_many_levels());
    }
    Ok(size)
}

fn size(text: &[u8]) -> Result<usize, String> {
    let (mut lines, mut bars) = (0, 0);
    for line in text.split(|c| *c == b'\n').take(MAX_LINES + 1) {
        lines += 1;
        bars = bars.max(line.iter().filter(|c| **c == b'|').count());
    }
    if text.len() > MAX_TEXT || lines > MAX_LINES || lines * bars > MAX_CELLS {
        return Err(tr(
            "a text in the diagram is longer than 8 kB, 1000 lines or 20000 table cells",
        )
        .into());
    }
    Ok(text.len().max(lines * bars))
}

fn levels(line: &[u8]) -> usize {
    let ends = |i: usize| line.get(i).is_none_or(|c| *c <= b' ');
    let (mut i, mut marks, mut blank) = (0, 0, 0usize);
    while let Some(c) = line.get(i) {
        let digits = line[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        match c {
            b'\t' => blank += 4,
            0..=b' ' => blank += 1,
            b'>' => marks += 1,
            b'-' | b'+' | b'*' if ends(i + 1) => marks += 1,
            b'0'..=b'9'
                if matches!(line.get(i + digits), Some(b'.' | b')')) && ends(i + digits + 1) =>
            {
                i += digits;
                marks += 1;
            }
            _ => break,
        }
        i += 1;
    }
    marks + blank.saturating_sub(marks) / 2
}

type Label = (String, String);

pub struct Code {
    took: HashMap<Label, Duration>,
    tries: Duration,
    cancel: CancellationToken,
}

impl Code {
    pub fn new<'a>(boards: impl Iterator<Item = &'a Diagram>, cancel: &CancellationToken) -> Self {
        let mut code = Self {
            took: HashMap::new(),
            tries: MAX_CODE_TIME,
            cancel: cancel.clone(),
        };
        boards.for_each(|b| code.time(b, true));
        code
    }

    pub fn prepare(&mut self, picture: &mut Diagram) -> Result<(), String> {
        self.time(picture, false);
        self.cancel.error().map_or(Ok(()), |e| Err(e.to_string()))?;
        let lines = picture.connections.iter_mut().flatten();
        let shapes = picture.shapes.iter_mut().flatten().map(|s| &mut s.text);
        for t in shapes.chain(lines.map(|c| &mut c.text)) {
            let label = (t.language.clone(), t.label.clone());
            if self.took.get(&label) == Some(&TOO_LONG) {
                t.language = NO_LANGUAGE.into();
            }
        }
        Ok(())
    }

    fn time(&mut self, picture: &Diagram, board: bool) {
        let lines = picture.connections().iter().map(|c| &c.text);
        let texts = picture.shapes().iter().map(|s| &s.text).chain(lines);
        let mut labels: BTreeMap<Label, u32> = BTreeMap::new();
        for t in texts.filter(|t| !matches!(t.language.as_str(), "" | "markdown" | "latex")) {
            *labels
                .entry((t.language.clone(), t.label.clone()))
                .or_default() += 1;
        }
        let mut left = MAX_CODE_TIME;
        for (label, times) in labels {
            let took = match self.took.get(&label) {
                Some(&TOO_LONG) => continue,
                Some(_) if !board => continue,
                Some(took) => *took,
                None => self.colour(&label, left / times),
            };
            let rest = left.checked_sub(took.saturating_mul(times));
            left = rest.unwrap_or(left);
            self.took.insert(label, rest.map_or(TOO_LONG, |_| took));
        }
    }

    fn colour(&mut self, (language, text): &Label, left: Duration) -> Duration {
        let most = left.min(self.tries);
        if most.is_zero() {
            return TOO_LONG;
        }
        let began = Instant::now();
        let stop = self.cancel.child();
        let (end, ended) = channel::<()>();
        let late = stop.clone();
        std::thread::spawn(move || {
            if ended.recv_timeout(most) == Err(RecvTimeoutError::Timeout) {
                late.expire();
            }
        });
        let mut budget = CodeBudget::default();
        let read = tokenize_bounded(language, text, &mut budget, Some(&stop));
        drop(end);
        match read {
            Err(CodeWorkError::Cancelled | CodeWorkError::DeadlineExceeded) => {
                self.tries = self.tries.saturating_sub(began.elapsed());
                TOO_LONG
            }
            _ => began.elapsed(),
        }
    }
}

struct Open {
    kind: u8,
    factor: u64,
    inside: u64,
    base: u64,
}

fn formula(text: &[u8]) -> u64 {
    let start = |kind, factor| Open {
        kind,
        factor,
        inside: 1,
        base: 0,
    };
    let mut open = vec![start(0, 1)];
    let (mut i, mut factor) = (0, 1);
    while let Some(&c) = text.get(i) {
        i += 1;
        let mut end = None;
        match c {
            b'\\' => {
                let n = text[i..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .count();
                let name = &text[i..i + n];
                i += n.max(1);
                factor = 1;
                match name {
                    b"left" => open.push(start(b'l', 2)),
                    b"begin" => open.push(start(b'b', 1)),
                    b"right" => end = Some(b'l'),
                    b"end" => end = Some(b'b'),
                    b"middle" => open.iter_mut().rev().take(1).for_each(|o| o.factor += 1),
                    b"" | b"frac" | b"dfrac" | b"tfrac" | b"cfrac" | b"sqrt" | b"text" => {}
                    _ => factor = 4,
                }
            }
            b'{' | b'(' | b'[' => {
                open.push(start(c, factor));
                factor = 1;
            }
            b'}' => end = Some(b'{'),
            b')' if open.last().is_some_and(|o| o.kind == b'(') => end = Some(b'('),
            b']' if open.last().is_some_and(|o| o.kind == b'[') => end = Some(b'['),
            b'^' | b'_' | b'\'' => {
                if let Some(o) = open.last_mut() {
                    o.inside = o.inside.saturating_add(o.base.saturating_mul(2));
                    o.base = 0;
                }
                factor = 3;
            }
            0..=b' ' | b'|' | b'*' => {}
            _ => factor = 1,
        }
        if let Some(at) = end.and_then(|k| open.iter().rposition(|o| o.kind == k)) {
            factor = close(&mut open, at);
        }
    }
    close(&mut open, 1);
    open.first().map_or(0, |o| o.inside)
}

fn close(open: &mut Vec<Open>, at: usize) -> u64 {
    let mut factor = 1;
    while open.len() > at
        && let Some(o) = open.pop()
    {
        let work = o.inside.saturating_mul(o.factor);
        if let Some(p) = open.last_mut() {
            p.inside = p.inside.saturating_add(work);
            p.base = p.base.saturating_add(work);
        }
        factor = o.factor;
    }
    factor
}

#[cfg(test)]
mod tests {
    use super::*;
    use d2_rs_core::LayoutError;
    use std::rc::Rc;

    const LONG: &str = "a text in the diagram is longer than 8 kB, 1000 lines or 20000 table cells";

    fn texts() -> Texts {
        Texts::new(&CancellationToken::default())
    }

    fn read(src: &str) -> ast::Map {
        let parsed = d2_rs_language::parse("", src.as_bytes(), None);
        assert!(parsed.error.is_none(), "{src}");
        parsed.map
    }

    #[test]
    fn a_level_is_a_mark_or_two_columns_of_indentation() {
        for (line, n) in [
            ("a > b - c", 0),
            ("> > a", 2),
            (">>> a", 3),
            ("- + * a", 3),
            ("1. 2) a", 2),
            ("1.5 a", 0),
            ("-a", 0),
            ("    - a", 3),
            ("> - 1. a", 3),
            ("\t- a", 3),
        ] {
            assert_eq!(levels(line.as_bytes()), n, "{line:?}");
        }
    }

    #[test]
    fn everyday_texts_and_formulas_are_let_through() {
        let list: String = (0..12)
            .map(|i| format!("{}- step {i}\n", "  ".repeat(i)))
            .collect();
        let prose = "**Long** text with [a link](https://example.com) and `code`.\n\n".repeat(130);
        let table = "| a | b |\n|-|-|\n".to_string() + &"| 1 | 2 |\n".repeat(700);
        for text in [list, prose, table, format!("{} deep", "> ".repeat(90))] {
            let got = texts().markdown(text.as_bytes());
            assert_eq!(got, Ok(()), "{}", &text[..40]);
        }
        for tex in [
            r"\frac{1}{\sigma\sqrt{2\pi}} e^{-\frac{1}{2}\left(\frac{x-\mu}{\sigma}\right)^2}",
            r"\left[\left(\sum_{i=1}^{n} \left|x_i^{p}\right|\right)^{\frac{1}{p}}\right]_{0}^{\infty}",
            r"\cfrac{1^2}{2+\cfrac{3^2}{2+\cfrac{5^2}{2+\cfrac{7^2}{2+\cfrac{9^2}{2+\cfrac{11^2}{2}}}}}}",
            r"\begin{pmatrix} a_{11} & \hat{b}^2 \\ \mathbf{c}^{T} & \vec{d}_{x_{0}} \end{pmatrix}^{-1}",
            r"a_{b_{c_{d_{e}}}}",
        ] {
            assert!(formula(tex.as_bytes()) < MAX_FORMULA_WORK / 20, "{tex}");
        }
    }

    #[test]
    fn a_text_has_a_length_a_number_of_lines_and_of_cells() {
        let bars = "|".repeat(400);
        let empty = |lines: usize| "\n".repeat(lines);
        for (text, fits) in [
            ("a".repeat(MAX_TEXT), true),
            ("a".repeat(MAX_TEXT + 1), false),
            (empty(MAX_LINES - 1), true),
            (empty(MAX_LINES), false),
            (bars.clone() + &empty(49), true),
            (bars.clone() + &empty(50), false),
            (empty(50) + &bars, false),
        ] {
            let want = if fits { Ok(()) } else { Err(LONG.into()) };
            assert_eq!(
                plain(text.as_bytes()).map(drop),
                want,
                "{} bytes",
                text.len()
            );
        }
    }

    #[test]
    fn a_text_counts_once_and_all_of_them_have_a_limit() {
        let all = "the texts and tables in the diagram are longer than 32 kB in all";
        let text = |i: usize| format!("{i:04}{}", "a".repeat(MAX_TEXT - 4)).into_bytes();
        let table = |i: usize| format!("{i:03}{}{}", "|".repeat(20), "\n".repeat(818)).into_bytes();
        for (what, text, most) in [
            ("bytes", &text as &dyn Fn(usize) -> Vec<u8>, 4),
            ("cells", &table, 2),
        ] {
            for code in [false, true] {
                let texts = texts();
                let read = |i| {
                    if code {
                        texts.code(&text(i))
                    } else {
                        texts.markdown(&text(i))
                    }
                };
                for i in 0..most {
                    assert_eq!(read(i), Ok(()), "{what} {i}");
                }
                assert_eq!(read(0), Ok(()), "{what}: known");
                assert_eq!(texts.markdown(b"a short label"), Ok(()));
                assert_eq!(read(most), Err(all.into()), "{what}");
            }
        }
    }

    #[test]
    fn code_is_not_read_as_markdown_until_it_is_one() {
        let texts = texts();
        let deep = "    ".repeat(60) + "code";
        assert_eq!(texts.code(deep.as_bytes()), Ok(()));
        let got = texts.markdown(deep.as_bytes());
        assert_eq!(got, Err(too_many_levels()));
    }

    #[test]
    fn code_that_is_too_slow_loses_its_colours_on_every_board() {
        let board = |labels: &[(&str, usize)]| -> Diagram {
            let shapes = labels.iter().flat_map(|(label, n)| {
                let shape = serde_json::json!({"language": "go", "label": label});
                std::iter::repeat_n(shape, *n)
            });
            let shapes: Vec<_> = shapes.collect();
            serde_json::from_value(serde_json::json!({ "shapes": shapes })).unwrap()
        };
        let timed = |known: &[(&str, u64)], boards: &[Diagram]| {
            let mut code = Code::new(std::iter::empty(), &CancellationToken::default());
            for (label, ms) in known {
                let label = ("go".to_string(), (*label).to_string());
                code.took.insert(label, Duration::from_millis(*ms));
            }
            boards.iter().for_each(|b| code.time(b, true));
            code
        };
        let colours = |code: &mut Code, labels: &[(&str, usize)]| -> Vec<bool> {
            let mut picture = board(labels);
            code.prepare(&mut picture).unwrap();
            let texts = picture.shapes().iter().map(|s| &s.text);
            texts.map(|t| t.language == "go").collect()
        };
        let boards = [board(&[("b", 1)]), board(&[("a", 1), ("b", 1)])];
        let mut code = timed(&[("a", 600), ("b", 600)], &boards);
        assert_eq!(colours(&mut code, &[("b", 1)]), [false]);
        assert_eq!(colours(&mut code, &[("a", 1), ("b", 1)]), [true, false]);
        let mut code = timed(&[("a", 30)], &[board(&[("a", 40)])]);
        assert_eq!(colours(&mut code, &[("a", 1)]), [false], "40 x 30 ms");
        let mut code = timed(&[("a", 600), ("b", 600)], &[]);
        let both = colours(&mut code, &[("a", 1), ("b", 1)]);
        assert_eq!(both, [true, true], "a pose holds what its boards hold");
        assert!(!d2_rs_text::code::registered(NO_LANGUAGE));
    }

    #[test]
    fn a_cancelled_check_ends_before_the_next_text() {
        let cancel = CancellationToken::default();
        let texts = Texts::new(&cancel);
        let (one, two) = ("a ".repeat(100), "b ".repeat(100));
        assert_eq!(texts.markdown(one.as_bytes()), Ok(()));
        cancel.cancel();
        assert!(texts.markdown(two.as_bytes()).is_err());
    }

    #[test]
    fn only_one_whole_address_is_no_text() {
        for (text, address) in [
            ("data:image/png;base64,iVBORw0KGgo=", true),
            ("data:image/svg+xml,%3Csvg%3E%3C/svg%3E", true),
            ("Data:image/png;base64,AAAA", false),
            (" data:image/png;base64,AAAA", false),
            ("data:image/png;base64,AAAA\n", false),
            ("data:a b", false),
            ("data:<table>", false),
            ("data:>", false),
            ("data:a|b", false),
            ("data:`a`", false),
            ("https://example.com/data:", false),
        ] {
            assert_eq!(is_address(text.as_bytes()), address, "{text}");
        }
    }

    #[test]
    fn a_text_of_many_shapes_is_looked_at_again_when_variables_are_in_it() {
        let n = |src| source(&read(src)).map(|a| a.shared.len());
        for (src, blocks) in [
            ("x: |md ${a} |", 0),
            ("x -> y: |md ${a} |", 0),
            ("x -> y -> z: |md no variable |", 0),
            ("x -> y -> z: |md ${a} |", 1),
            ("x -> y -> z: {tooltip: |md ${a} |}", 1),
            ("(x -> y)[0]: |md ${a} |", 0),
            ("(x -> y)[*]: |md ${a} |", 1),
            ("(x -> *)[0]: |md ${a} |", 1),
            ("*.tooltip: |md ${a} |", 1),
            ("layers.*: {x: |md ${a} |; y: {z: |go ${a} |}}", 2),
            ("x: {**: {b: {c: |md ${a} |}}; d: |md ${a} |}", 1),
        ] {
            assert_eq!(n(src), Ok(blocks), "{src}");
        }
        let long = format!("x: |md ${{a}} {} |", "a".repeat(MAX_TEXT));
        assert_eq!(n(&long), Err(LONG.into()));
    }

    #[test]
    fn the_library_writes_into_the_text_of_many_shapes_and_asks_afterwards() {
        for shapes in ["x -> y -> z", "x; y; *.label", "x; y; *.tooltip"] {
            for (word, stops) in [("a", false), ("a ", true)] {
                let map = read(&format!(
                    "vars: {{big: \"{}\"; b: 1}}\n{shapes}: |md ${{big}} `${{b}}` |",
                    word.repeat(MAX_TEXT / 2)
                ));
                let mut reread = source(&map).unwrap();
                let stopped = Rc::new(Cell::new(false));
                let seen = stopped.clone();
                let context = move || {
                    let e = reread.check().err()?;
                    seen.set(true);
                    Some(LayoutError::D2GraphValidation(e))
                };
                let (compiler, _) = compiler::compile_ir_with_context(
                    Shared::new(map),
                    Default::default(),
                    Default::default(),
                    Some(Box::new(context)),
                )
                .unwrap_or_else(|e| panic!("{shapes}: {e}"));
                assert_eq!(stopped.get(), stops, "{shapes}");
                let error = compiler.errors.first().map(ToString::to_string);
                assert_eq!(error, stops.then(|| LONG.into()), "{shapes}");
            }
        }
    }

    #[test]
    fn formulas_whose_layout_would_never_end_are_seen() {
        for (a, z) in [
            ("{", "}^2"),
            ("x^{", "}"),
            ("x_{", "}"),
            ("{", "}'"),
            (r"\left(", r"\right)"),
            (r"\left(", r"\middle|x\right)^2"),
            (r"\bra{", "}"),
            (r"\abs(", ")"),
            (r"\qty|{", "}|"),
            (r"\sqrt{", "}^2"),
            (r"\frac{", "}{2}^2"),
            (r"\begin{pmatrix}", r"\end{pmatrix}^2"),
            (r"\mathop{", r"}\limits^2"),
            ("{]", "}^2"),
            ("({)", "}^2"),
        ] {
            let deep = format!("{}x{}", a.repeat(30), z.repeat(30));
            assert!(formula(deep.as_bytes()) > MAX_FORMULA_WORK, "{a} {z}");
        }
        let wide = r"\braket{\braket{\braket{x}^2}^2}^2".repeat(120);
        assert!(formula(wide.as_bytes()) > MAX_FORMULA_WORK);
        for odd in [
            "", "\\", "}}}", "\\right", "^", "{{{", "\\left", "é^{ü}", ")]}",
        ] {
            assert!(formula(odd.as_bytes()) < 100, "{odd}");
        }
    }
}
