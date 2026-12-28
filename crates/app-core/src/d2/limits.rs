use crate::i18n::tr;
use d2_rs_core::ast::{self, BlockString, Child, Node as _, Shared};

pub const MAX_DEPTH: usize = 128;
pub const MAX_TEXT: usize = 8 << 10;
pub const MAX_LINES: usize = 1000;
const MAX_CELLS: usize = 20_000;
pub const MAX_LEVELS: usize = 100;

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

pub fn too_deep() -> String {
    tr("the diagram is nested too deeply").into()
}

pub fn too_many_levels() -> String {
    tr("a text in the diagram has too many quotes or lists in each other").into()
}

pub fn plain(text: &[u8]) -> Result<usize, String> {
    let size = size(text)?;
    if text.split(|c| *c == b'\n').any(|l| levels(l) > MAX_LEVELS) {
        return Err(too_many_levels());
    }
    Ok(size)
}

pub fn size(text: &[u8]) -> Result<usize, String> {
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

pub fn levels(line: &[u8]) -> usize {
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

#[cfg(test)]
mod tests {
    use super::*;
    use d2_rs_core::LayoutError;
    use d2_rs_language::compiler;
    use std::cell::Cell;
    use std::rc::Rc;

    const LONG: &str = "a text in the diagram is longer than 8 kB, 1000 lines or 20000 table cells";

    fn read(src: &str) -> ast::Map {
        let parsed = d2_rs_language::parse("", src.as_bytes(), None);
        assert!(parsed.error.is_none(), "{src}");
        parsed.map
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
}
