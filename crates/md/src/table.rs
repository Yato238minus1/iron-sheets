use std::borrow::Cow;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub rows: Vec<Row>,
    pub aligns: Vec<Align>,
    pub delim: usize,
    pub outer_pipes: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: Range<usize>,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub slot: Range<usize>,
    pub content: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edits {
    pub edits: Vec<(Range<usize>, String)>,
    pub caret: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Move {
    Caret(usize),
    Edit(Edits),
}

fn pipes(b: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let mut escaped = false;
    b.iter().enumerate().filter_map(move |(i, &c)| {
        let hit = c == b'|' && !escaped;
        escaped = c == b'\\' && !escaped;
        hit.then_some(i)
    })
}

fn split(line: &str, off: usize) -> Vec<Cell> {
    let b = line.as_bytes();
    let pipes: Vec<usize> = pipes(b).collect();
    let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
    let end = line.trim_end_matches([' ', '\t']).len();
    let opens = pipes.first() == Some(&lead);
    let closes = pipes.last().is_some_and(|&p| p + 1 == end) && !(opens && pipes.len() == 1);
    let inner = &pipes[usize::from(opens)..pipes.len() - usize::from(closes)];
    let starts =
        std::iter::once(if opens { lead + 1 } else { 0 }).chain(inner.iter().map(|p| p + 1));
    let ends =
        inner
            .iter()
            .copied()
            .chain(std::iter::once(if closes { end - 1 } else { line.len() }));
    starts
        .zip(ends)
        .map(|(s, e)| {
            let t = &line[s..e];
            let a = s + (t.len() - t.trim_start_matches([' ', '\t']).len());
            let z = s + t.trim_end_matches([' ', '\t']).len();
            let content = if a < z {
                a..z
            } else {
                (s + usize::from(e > s)).min(e)..(s + usize::from(e > s)).min(e)
            };
            Cell {
                slot: off + s..off + e,
                content: off + content.start..off + content.end,
            }
        })
        .collect()
}

pub fn columns(line: &str) -> usize {
    let b = line.as_bytes();
    let (mut n, mut first, mut last) = (0, 0, 0);
    for i in pipes(b) {
        if n == 0 {
            first = i;
        }
        n += 1;
        last = i;
    }
    if n == 0 {
        return 0;
    }
    let blank = |c: &&u8| matches!(c, b' ' | b'\t');
    let opens = first == b.iter().take_while(blank).count();
    let closes =
        last + 1 == b.len() - b.iter().rev().take_while(blank).count() && !(opens && n == 1);
    n + 1 - usize::from(opens) - usize::from(closes)
}

fn delim_align(c: &str) -> Option<Align> {
    let d = c.trim_start_matches(':').trim_end_matches(':');
    if d.is_empty() || !d.bytes().all(|x| x == b'-') {
        return None;
    }
    Some(
        match (c.starts_with(':'), c.len() > 1 && c.ends_with(':')) {
            (true, true) => Align::Center,
            (true, false) => Align::Left,
            (false, true) => Align::Right,
            (false, false) => Align::None,
        },
    )
}

pub fn parse(text: &str, block: Range<usize>) -> Option<Table> {
    let src = text.get(block.clone())?;
    let mut rows = Vec::new();
    let mut at = block.start;
    for l in src.split('\n') {
        let line = l.strip_suffix('\r').unwrap_or(l);
        rows.push(Row {
            line: at..at + line.len(),
            cells: split(line, at),
        });
        at += l.len() + 1;
    }
    if rows.len() > 2 && rows.last().is_some_and(|r: &Row| r.line.is_empty()) {
        rows.pop();
    }
    let (head, delim) = (rows.first()?, rows.get(1)?);
    let has_pipe = |r: &Row| text[r.line.clone()].contains('|');
    if !has_pipe(head) || !has_pipe(delim) || head.cells.len() != delim.cells.len() {
        return None;
    }
    let aligns = delim
        .cells
        .iter()
        .map(|c| delim_align(&text[c.content.clone()]))
        .collect::<Option<Vec<_>>>()?;
    let outer_pipes = text[head.line.clone()].trim_start().starts_with('|');
    Some(Table {
        rows,
        aligns,
        delim: 1,
        outer_pipes,
    })
}

pub fn cell_at(t: &Table, at: usize) -> Option<(usize, usize)> {
    let r = t
        .rows
        .iter()
        .position(|r| r.line.start <= at && at <= r.line.end)?;
    let cells = &t.rows[r].cells;
    let c = cells
        .iter()
        .position(|c| at <= c.slot.end)
        .unwrap_or(cells.len().saturating_sub(1));
    Some((r, c))
}

pub fn snap(t: &Table, at: usize, forward: bool) -> usize {
    let Some((r, c)) = cell_at(t, at) else {
        return at;
    };
    let cells = &t.rows[r].cells;
    let Some(cell) = cells.get(c) else { return at };
    if cell.content.start <= at && at <= cell.content.end {
        at
    } else if at < cell.content.start {
        if forward || c == 0 {
            cell.content.start
        } else {
            cells[c - 1].content.end
        }
    } else if forward && c + 1 < cells.len() {
        cells[c + 1].content.start
    } else {
        cell.content.end
    }
}

pub fn snap_motion(text: &str, t: &Table, from: usize, to: usize) -> usize {
    let forward = to > from;
    let Some((r, _)) = cell_at(t, to) else {
        return to;
    };
    if r != t.delim {
        let s = snap(t, to, forward);
        if s != from || to == from {
            return s;
        }
    }
    let skip = |i: usize| {
        if i != t.delim {
            i
        } else if forward {
            i + 1
        } else {
            i.wrapping_sub(1)
        }
    };
    let next = if r == t.delim {
        skip(r)
    } else if forward {
        skip(r + 1)
    } else {
        skip(r.wrapping_sub(1))
    };
    match t.rows.get(next) {
        Some(row) if forward => row
            .cells
            .first()
            .map_or(row.line.start, |c| c.content.start),
        Some(row) => row.cells.last().map_or(row.line.end, |c| c.content.end),
        None if forward => {
            let end = t.rows[t.rows.len() - 1].line.end;
            let rest = text.get(end..).unwrap_or("");
            if rest.starts_with("\r\n") {
                end + 2
            } else if rest.starts_with('\n') {
                end + 1
            } else {
                from
            }
        }
        None => t.rows[0].line.start.checked_sub(1).unwrap_or(from),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    InsertRow { below: bool },
    DeleteRow,
    InsertCol { right: bool },
    DeleteCol,
    Align(Align),
    Format,
    ClearRow,
    ClearCol,
    MoveRow { to: usize },
    MoveCol { to: usize },
}

pub fn run(text: &str, t: &Table, at: usize, op: Op) -> Edits {
    match op {
        Op::InsertRow { below } => insert_row(text, t, at, below),
        Op::DeleteRow => delete_row(text, t, at),
        Op::InsertCol { right } => insert_col(text, t, at, right),
        Op::DeleteCol => delete_col(text, t, at),
        Op::Align(a) => set_align(text, t, at, a),
        Op::Format => rebuild(text, t, &grid(text, t), &t.aligns, keep(text, t, at)),
        Op::ClearRow => match cell_at(t, at).map(|p| off_delim(t, p)) {
            Some((r, _)) => clear(text, t, r, r, 0, t.aligns.len() - 1, at),
            None => Edits {
                edits: Vec::new(),
                caret: at,
            },
        },
        Op::MoveRow { to } => move_row(text, t, at, to),
        Op::MoveCol { to } => move_col(text, t, at, to),
        Op::ClearCol => match cell_at(t, at).map(|p| off_delim(t, p)) {
            Some((_, c)) if t.rows.len() > t.delim + 1 => {
                clear(text, t, t.delim + 1, t.rows.len() - 1, c, c, at)
            }
            _ => Edits {
                edits: Vec::new(),
                caret: at,
            },
        },
    }
}

pub fn move_row(text: &str, t: &Table, at: usize, to: usize) -> Edits {
    let Some((r, c)) = cell_at(t, at).filter(|p| p.0 > t.delim) else {
        return Edits {
            edits: Vec::new(),
            caret: at,
        };
    };
    let mut g = grid(text, t);
    let (from, to) = (gi(t, r), (to + 1).min(g.len() - 1));
    if from == to {
        return Edits {
            edits: Vec::new(),
            caret: at,
        };
    }
    let row = g.remove(from);
    g.insert(to, row);
    let off = keep(text, t, at).and_then(|k| k.2);
    rebuild(text, t, &g, &t.aligns, Some((to, c, off)))
}

pub fn move_col(text: &str, t: &Table, at: usize, to: usize) -> Edits {
    let Some((r, c)) = cell_at(t, at).map(|p| off_delim(t, p)) else {
        return Edits {
            edits: Vec::new(),
            caret: at,
        };
    };
    let n = t.aligns.len();
    let to = to.min(n - 1);
    if c >= n || c == to {
        return Edits {
            edits: Vec::new(),
            caret: at,
        };
    }
    let mut g = grid(text, t);
    for row in &mut g {
        row.resize(row.len().max(n), String::new());
        let cell = row.remove(c);
        row.insert(to, cell);
    }
    let mut aligns = t.aligns.clone();
    let a = aligns.remove(c);
    aligns.insert(to, a);
    let off = keep(text, t, at).and_then(|k| k.2);
    rebuild(text, t, &g, &aligns, Some((gi(t, r), to, off)))
}

pub fn clear(
    text: &str,
    t: &Table,
    r0: usize,
    r1: usize,
    c0: usize,
    c1: usize,
    at: usize,
) -> Edits {
    let mut g = grid(text, t);
    for r in (r0..=r1).filter(|&r| r != t.delim && r < t.rows.len()) {
        for cell in g[gi(t, r)].iter_mut().take(c1 + 1).skip(c0) {
            cell.clear();
        }
    }
    let caret = keep(text, t, at).map(|(r, c, off)| {
        (
            r,
            c,
            off.filter(|_| g[r].get(c).is_some_and(|x| !x.is_empty())),
        )
    });
    rebuild(text, t, &g, &t.aligns, caret)
}

pub fn clear_typing(
    text: &str,
    t: &Table,
    (r0, r1, c0, c1): (usize, usize, usize, usize),
    at: usize,
    typed: &str,
) -> Edits {
    let mut g = grid(text, t);
    for r in (r0..=r1).filter(|&r| r != t.delim && r < t.rows.len()) {
        for cell in g[gi(t, r)].iter_mut().take(c1 + 1).skip(c0) {
            cell.clear();
        }
    }
    let Some((r, c)) = cell_at(t, at).map(|p| off_delim(t, p)) else {
        return Edits {
            edits: Vec::new(),
            caret: at,
        };
    };
    let typed = escape(typed);
    let n = typed.len();
    if let Some(cell) = g[gi(t, r)].get_mut(c) {
        *cell = typed;
    }
    rebuild(text, t, &g, &t.aligns, Some((gi(t, r), c, Some(n))))
}

pub fn copy_cells(text: &str, t: &Table, r0: usize, r1: usize, c0: usize, c1: usize) -> String {
    let g = grid(text, t);
    (r0..=r1)
        .filter(|&r| r != t.delim && r < t.rows.len())
        .map(|r| {
            (c0..=c1)
                .map(|c| {
                    g[gi(t, r)]
                        .get(c)
                        .map_or(String::new(), |s| s.replace("\\|", "|"))
                })
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn next_cell(text: &str, t: &Table, at: usize, back: bool) -> Move {
    let Some((r, c)) = cell_at(t, at) else {
        return Move::Caret(at);
    };
    let cells = t.rows[r].cells.len();
    if !back && r != t.delim && c + 1 == cells && cells < t.aligns.len() {
        let next = Some((gi(t, r), cells, None));
        return Move::Edit(rebuild(text, t, &grid(text, t), &t.aligns, next));
    }
    let order: Vec<(usize, usize)> = (0..t.rows.len())
        .filter(|&i| i != t.delim)
        .flat_map(|i| (0..t.rows[i].cells.len()).map(move |k| (i, k)))
        .collect();
    let to = if back {
        order.partition_point(|&p| p < (r, c)).checked_sub(1)
    } else {
        Some(order.partition_point(|&p| p <= (r, c)))
    };
    match to.and_then(|i| order.get(i)) {
        Some(&(i, k)) => Move::Caret(t.rows[i].cells[k].content.end),
        None if back => Move::Caret(at),
        None => Move::Edit(insert_row_at(text, t, t.rows.len() - 1, true, 0)),
    }
}

pub fn enter(text: &str, t: &Table, at: usize) -> Move {
    let Some((r, c)) = cell_at(t, at) else {
        return Move::Caret(at);
    };
    let next = if r + 1 == t.delim { r + 2 } else { r + 1 };
    match t.rows.get(next) {
        Some(row) => Move::Caret(
            row.cells
                .get(c)
                .or(row.cells.last())
                .map_or(row.line.end, |x| x.content.end),
        ),
        None => Move::Edit(insert_row_at(text, t, r, true, c)),
    }
}

pub fn insert_row(text: &str, t: &Table, at: usize, below: bool) -> Edits {
    let (r, c) = cell_at(t, at).unwrap_or((t.rows.len() - 1, 0));
    insert_row_at(text, t, r, below, c)
}

fn insert_row_at(text: &str, t: &Table, r: usize, below: bool, c: usize) -> Edits {
    let mut g = grid(text, t);
    let at = if r <= t.delim {
        1
    } else {
        gi(t, r) + usize::from(below)
    };
    g.insert(at, vec![String::new(); t.aligns.len()]);
    rebuild(
        text,
        t,
        &g,
        &t.aligns,
        Some((at, c.min(t.aligns.len() - 1), None)),
    )
}

pub fn delete_row(text: &str, t: &Table, at: usize) -> Edits {
    let Some((r, c)) = cell_at(t, at).filter(|p| p.0 > t.delim) else {
        return Edits {
            edits: Vec::new(),
            caret: at,
        };
    };
    let mut g = grid(text, t);
    let i = gi(t, r);
    g.remove(i);
    let to = i.min(g.len() - 1);
    rebuild(
        text,
        t,
        &g,
        &t.aligns,
        Some((to, c.min(g[to].len().saturating_sub(1)), None)),
    )
}

pub fn insert_col(text: &str, t: &Table, at: usize, right: bool) -> Edits {
    let (r, c) = cell_at(t, at).map_or((0, 0), |p| off_delim(t, p));
    let c = (c + usize::from(right)).min(t.aligns.len());
    let mut g = grid(text, t);
    for row in &mut g {
        row.insert(c.min(row.len()), String::new());
    }
    let mut aligns = t.aligns.clone();
    aligns.insert(c, Align::None);
    rebuild(text, t, &g, &aligns, Some((gi(t, r), c, None)))
}

pub fn delete_col(text: &str, t: &Table, at: usize) -> Edits {
    let Some((r, c)) = cell_at(t, at)
        .filter(|_| t.aligns.len() > 1)
        .map(|p| off_delim(t, p))
    else {
        return Edits {
            edits: Vec::new(),
            caret: at,
        };
    };
    let c = c.min(t.aligns.len() - 1);
    let mut g = grid(text, t);
    for row in &mut g {
        if c < row.len() {
            row.remove(c);
        }
    }
    let mut aligns = t.aligns.clone();
    aligns.remove(c);
    rebuild(
        text,
        t,
        &g,
        &aligns,
        Some((gi(t, r), c.min(aligns.len() - 1), None)),
    )
}

pub fn set_align(text: &str, t: &Table, at: usize, align: Align) -> Edits {
    let c = cell_at(t, at).map_or(0, |p| p.1);
    let mut aligns = t.aligns.clone();
    if let Some(a) = aligns.get_mut(c) {
        *a = align;
    }
    rebuild(text, t, &grid(text, t), &aligns, keep(text, t, at))
}

pub fn format(text: &str, t: &Table) -> Edits {
    rebuild(text, t, &grid(text, t), &t.aligns, None)
}

fn tsv_rows(clip: &str) -> Vec<Vec<Cow<'_, str>>> {
    let mut rows = vec![Vec::new()];
    let mut rest = clip;
    loop {
        let (cell, end) = quoted_cell(rest).unwrap_or_else(|| {
            let end = rest.find(['\t', '\n']).unwrap_or(rest.len());
            let cell = &rest[..end];
            (Cow::Borrowed(cell.strip_suffix('\r').unwrap_or(cell)), end)
        });
        if let Some(r) = rows.last_mut() {
            r.push(cell);
        }
        match rest.as_bytes().get(end) {
            None => return rows,
            Some(b'\n') => rows.push(Vec::new()),
            Some(_) => {}
        }
        rest = &rest[end + 1..];
    }
}

fn quoted_cell(s: &str) -> Option<(Cow<'_, str>, usize)> {
    let body = s.strip_prefix('"')?;
    let mut from = 0;
    let close = loop {
        let q = from + body[from..].find('"')?;
        if body.as_bytes().get(q + 1) != Some(&b'"') {
            break q;
        }
        from = q + 2;
    };
    let after = &body[close + 1..];
    let cr = usize::from(after.starts_with("\r\n"));
    let cell = &body[..close];
    if !(after.is_empty() || after[cr..].starts_with(['\t', '\n']))
        || !cell.contains(['"', '\n', '\t'])
    {
        return None;
    }
    let cell = cell.replace("\"\"", "\"").replace("\r\n", "\n");
    Some((
        Cow::Owned(cell.trim().replace('\n', "<br>")),
        close + 2 + cr,
    ))
}

pub fn paste(text: &str, t: &Table, at: usize, clip: &str) -> Edits {
    let clip = clip.trim_end_matches(['\n', '\r']);
    if !clip.contains(['\t', '\n']) {
        let s = escape(clip);
        return Edits {
            caret: at + s.len(),
            edits: vec![(at..at, s)],
        };
    }
    let (r, c) = cell_at(t, at).unwrap_or((0, 0));
    let r0 = if r == t.delim { 1 } else { gi(t, r) };
    let mut g = grid(text, t);
    let mut aligns = t.aligns.clone();
    let mut last = (r0, c);
    for (i, l) in tsv_rows(clip).iter().enumerate() {
        for (k, v) in l.iter().enumerate() {
            let (gr, gc) = (r0 + i, c + k);
            while g.len() <= gr {
                g.push(vec![String::new(); aligns.len()]);
            }
            while aligns.len() <= gc {
                aligns.push(Align::None);
            }
            if g[gr].len() <= gc {
                g[gr].resize(gc + 1, String::new());
            }
            g[gr][gc] = escape(v.trim());
            last = (gr, gc);
        }
    }
    for row in &mut g {
        if row.len() < aligns.len() {
            row.resize(aligns.len(), String::new());
        }
    }
    rebuild(
        text,
        t,
        &g,
        &aligns,
        Some((last.0, last.1, Some(usize::MAX))),
    )
}

pub fn tsv_of_gfm(clip: &str) -> Option<String> {
    let clip = clip.trim_matches(['\n', '\r']);
    let t = parse(clip, 0..clip.len())?;
    if t.rows.iter().any(|r| !clip[r.line.clone()].contains('|')) {
        return None;
    }
    let rows: Vec<String> = t
        .rows
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != t.delim)
        .map(|(_, r)| {
            r.cells
                .iter()
                .map(|c| clip[c.content.clone()].replace("\\|", "|"))
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect();
    Some(rows.join("\n"))
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev = '\0';
    for ch in s.chars() {
        if ch == '|' && prev != '\\' {
            out.push('\\');
        }
        out.push(ch);
        prev = ch;
    }
    out
}

fn gi(t: &Table, r: usize) -> usize {
    if r > t.delim { r - 1 } else { r }
}

fn grid(text: &str, t: &Table) -> Vec<Vec<String>> {
    let n = t.aligns.len();
    t.rows
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != t.delim)
        .map(|(_, r)| {
            let mut v: Vec<String> = r
                .cells
                .iter()
                .map(|c| text[c.content.clone()].to_owned())
                .collect();
            if v.len() < n {
                v.resize(n, String::new());
            }
            v
        })
        .collect()
}

fn keep(text: &str, t: &Table, at: usize) -> Option<(usize, usize, Option<usize>)> {
    let (r, c) = cell_at(t, at)?;
    if r == t.delim {
        return Some((0, c, None));
    }
    let off = t.rows[r].cells.get(c).map_or(0, |x| {
        text[x.content.start..at.clamp(x.content.start, x.content.end)].len()
    });
    Some((gi(t, r), c, Some(off)))
}

fn off_delim(t: &Table, (r, c): (usize, usize)) -> (usize, usize) {
    (if r == t.delim { 0 } else { r }, c)
}

fn rebuild(
    text: &str,
    t: &Table,
    g: &[Vec<String>],
    aligns: &[Align],
    caret: Option<(usize, usize, Option<usize>)>,
) -> Edits {
    let n = aligns.len();
    let head = &text[t.rows[0].line.clone()];
    let indent = &head[..head.len() - head.trim_start_matches([' ', '\t']).len()];
    let outer = t.outer_pipes
        || n == 1
        || g.iter().any(|r| {
            r.first().is_none_or(String::is_empty) || r.last().is_none_or(String::is_empty)
        });
    let cols = g.iter().map(Vec::len).max().unwrap_or(0).max(n);
    let mut w = vec![0usize; cols];
    for r in g {
        for (k, s) in r.iter().enumerate() {
            w[k] = w[k].max(s.chars().count());
        }
    }
    for x in w.iter_mut().take(n) {
        *x = (*x).max(3);
    }
    let line = |cells: &mut dyn Iterator<Item = (String, usize, Align)>| {
        let mut s = String::from(indent);
        let mut at = Vec::new();
        if outer {
            s.push_str("| ");
        }
        for (k, (c, wd, a)) in cells.enumerate() {
            if k > 0 {
                s.push_str(" | ");
            }
            let pad = wd.saturating_sub(c.chars().count());
            let left = match a {
                Align::Right => pad,
                Align::Center => pad / 2,
                _ => 0,
            };
            s.extend(std::iter::repeat_n(' ', left));
            at.push(s.len()..s.len() + c.len());
            s.push_str(&c);
            s.extend(std::iter::repeat_n(' ', pad - left));
        }
        if outer {
            s.push_str(" |");
        } else {
            s.truncate(s.trim_end().len().max(indent.len()));
        }
        (s, at)
    };
    let mut lines: Vec<(String, Vec<Range<usize>>)> = Vec::with_capacity(g.len() + 1);
    for (i, r) in g.iter().enumerate() {
        lines.push(line(&mut r.iter().enumerate().map(|(k, c)| {
            (
                c.clone(),
                w[k],
                aligns.get(k).copied().unwrap_or(Align::None),
            )
        })));
        if i + 1 == t.delim {
            lines.push(line(&mut aligns.iter().zip(&w).map(|(a, &wd)| {
                let s = match a {
                    Align::Left => format!(":{}", "-".repeat(wd - 1)),
                    Align::Right => format!("{}:", "-".repeat(wd - 1)),
                    Align::Center => format!(":{}:", "-".repeat(wd - 2)),
                    Align::None => "-".repeat(wd),
                };
                (s, wd, Align::None)
            })));
        }
    }
    let start = t.rows[0].line.start;
    let old_end = t.rows[t.rows.len() - 1].line.end;
    let eol = if text[t.rows[0].line.end..].starts_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let edits: Vec<(Range<usize>, String)> = if lines.len() == t.rows.len() {
        t.rows
            .iter()
            .zip(&lines)
            .filter_map(|(r, (new, _))| {
                minimal(&text[r.line.clone()], new)
                    .map(|(a, b, s)| (r.line.start + a..r.line.start + b, s))
            })
            .collect()
    } else {
        let new: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
        minimal(&text[start..old_end], &new.join(eol))
            .map(|(a, b, s)| (start + a..start + b, s))
            .into_iter()
            .collect()
    };
    let line_start = |i: usize| {
        start
            + lines[..i]
                .iter()
                .map(|l| l.0.len() + eol.len())
                .sum::<usize>()
    };
    let caret = match caret {
        None => line_start(lines.len() - 1) + lines[lines.len() - 1].0.len(),
        Some((gr, c, off)) => {
            let i = gr + usize::from(gr >= t.delim);
            let r = lines[i]
                .1
                .get(c)
                .or(lines[i].1.last())
                .cloned()
                .unwrap_or(0..0);
            line_start(i)
                + lines[i]
                    .0
                    .floor_char_boundary(off.map_or(r.start, |o| r.start + o.min(r.len())))
        }
    };
    Edits { edits, caret }
}

fn minimal(old: &str, new: &str) -> Option<(usize, usize, String)> {
    if old == new {
        return None;
    }
    let (o, n) = (old.as_bytes(), new.as_bytes());
    let p = old.floor_char_boundary(o.iter().zip(n).take_while(|(a, b)| a == b).count());
    let max = o.len().min(n.len()) - p;
    let s = o
        .iter()
        .rev()
        .zip(n.iter().rev())
        .take(max)
        .take_while(|(a, b)| a == b)
        .count();
    let s = o.len() - old.ceil_char_boundary(o.len() - s);
    Some((p, o.len() - s, new[p..n.len() - s].to_owned()))
}
