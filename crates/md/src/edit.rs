use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditOp {
    pub range: Range<usize>,
    pub insert: String,
    pub select: Range<usize>,
}

impl EditOp {
    pub fn apply(&self, text: &str) -> String {
        let mut s = String::with_capacity(text.len() + self.insert.len());
        s.push_str(&text[..self.range.start]);
        s.push_str(&self.insert);
        s.push_str(&text[self.range.end..]);
        s
    }
}

fn clamp(text: &str, pos: usize) -> usize {
    text.floor_char_boundary(pos)
}

pub fn line_start(text: &str, pos: usize) -> usize {
    text[..pos].rfind('\n').map_or(0, |p| p + 1)
}

pub fn line_end(text: &str, pos: usize) -> usize {
    text[pos..].find('\n').map_or(text.len(), |p| pos + p)
}

fn skip_blank(b: &[u8], mut i: usize, e: usize) -> usize {
    while i < e && matches!(b[i], b' ' | b'\t') {
        i += 1;
    }
    i
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    Bullet(u8),
    Ordered { num: u64, delim: u8 },
}

struct Parsed {
    marker_start: usize,
    quote_end: usize,
    marker: Option<Marker>,
    marker_end: usize,
    content: usize,
    task: bool,
    quoted: bool,
}

fn parse_line(text: &str, ls: usize, le: usize) -> Parsed {
    let b = text.as_bytes();
    let mut p = ls;
    let mut quoted = false;
    let mut quote_end = ls;
    loop {
        let q = skip_blank(b, p, le);
        if q < le && b[q] == b'>' {
            quoted = true;
            p = q + 1;
            if p < le && b[p] == b' ' {
                p += 1;
            }
            quote_end = p;
        } else {
            break;
        }
    }
    let q = skip_blank(b, p, le);
    let mut res = Parsed {
        marker_start: q,
        quote_end,
        marker: None,
        marker_end: q,
        content: q,
        task: false,
        quoted,
    };
    if q >= le {
        return res;
    }
    let (marker, mend) = match b[q] {
        c @ (b'-' | b'*' | b'+') if q + 1 == le || matches!(b[q + 1], b' ' | b'\t') => {
            (Marker::Bullet(c), q + 1)
        }
        b'0'..=b'9' => {
            let mut k = q;
            while k < le && b[k].is_ascii_digit() {
                k += 1;
            }
            if k - q <= 9
                && k < le
                && matches!(b[k], b'.' | b')')
                && (k + 1 == le || matches!(b[k + 1], b' ' | b'\t'))
            {
                let num = text[q..k].parse().unwrap_or(0);
                (Marker::Ordered { num, delim: b[k] }, k + 1)
            } else {
                return res;
            }
        }
        _ => return res,
    };
    res.marker = Some(marker);
    res.marker_end = mend;
    let mut c = skip_blank(b, mend, le);
    if c + 3 <= le
        && b[c] == b'['
        && matches!(b[c + 1], b' ' | b'x' | b'X')
        && b[c + 2] == b']'
        && (c + 3 == le || matches!(b[c + 3], b' ' | b'\t'))
    {
        res.task = true;
        c = skip_blank(b, c + 3, le);
    }
    res.content = c;
    res
}

pub fn on_enter(text: &str, cursor: usize) -> Option<EditOp> {
    let cursor = clamp(text, cursor);
    let ls = line_start(text, cursor);
    let le = line_end(text, cursor);
    let p = parse_line(text, ls, le);
    if p.marker.is_none() && !p.quoted {
        return None;
    }
    let b = text.as_bytes();
    if cursor < p.content.min(le) && p.marker.is_some() {
        return None;
    }
    if p.marker.is_none() && cursor < p.quote_end {
        return None;
    }
    let empty = if p.marker.is_some() {
        p.content >= le || text[p.content..le].trim().is_empty()
    } else {
        text[p.quote_end.min(le)..le].trim().is_empty()
    };
    if empty {
        if cursor < le && !text[cursor..le].trim().is_empty() {
            return None;
        }
        let keep = if p.marker.is_some() && p.quoted {
            text[ls..p.quote_end].to_owned()
        } else {
            String::new()
        };
        let at = ls + keep.len();
        return Some(EditOp {
            range: ls..le,
            insert: keep,
            select: at..at,
        });
    }
    let prefix_end = p.marker_start;
    let mut ins = String::from("\n");
    ins.push_str(&text[ls..prefix_end]);
    match p.marker {
        None => {
            ins.clear();
            ins.push('\n');
            ins.push_str(&text[ls..p.quote_end]);
        }
        Some(m) => {
            match m {
                Marker::Bullet(c) => ins.push(c as char),
                Marker::Ordered { num, delim } => {
                    ins.push_str(&(num.saturating_add(1)).to_string());
                    ins.push(delim as char);
                }
            }
            let sp_end = skip_blank(b, p.marker_end, le);
            let spacing = &text[p.marker_end..sp_end];
            ins.push_str(if spacing.is_empty() { " " } else { spacing });
            if p.task {
                ins.push_str("[ ] ");
            }
        }
    }
    let at = cursor + ins.len();
    Some(EditOp {
        range: cursor..cursor,
        insert: ins,
        select: at..at,
    })
}

pub fn on_tab(text: &str, sel: Range<usize>, outdent: bool) -> Option<EditOp> {
    on_tab_width(text, sel, outdent, 2, true)
}

pub fn on_tab_width(
    text: &str,
    sel: Range<usize>,
    outdent: bool,
    indent: usize,
    spaces: bool,
) -> Option<EditOp> {
    let (mut s, mut e) = (clamp(text, sel.start), clamp(text, sel.end));
    if s > e {
        std::mem::swap(&mut s, &mut e);
    }
    let first = line_start(text, s);
    let last_pos = if e > s && text.as_bytes()[e - 1] == b'\n' {
        e - 1
    } else {
        e
    };
    let last_le = line_end(text, last_pos);
    let region = &text[first..last_le];
    let multi = region.contains('\n');

    struct L {
        old_start: usize,
        old_len: usize,
        add: usize,
        remove: usize,
    }
    let mut lines: Vec<L> = Vec::new();
    let mut out = String::with_capacity(region.len() + 16);
    let mut first_ordered = None;
    let mut ls = first;
    loop {
        let le = line_end(text, ls).min(last_le);
        let line = &text[ls..le];
        let parsed = parse_line(text, ls, le);
        let is_item = parsed.marker.is_some();
        if first_ordered.is_none() && matches!(parsed.marker, Some(Marker::Ordered { .. })) {
            first_ordered = Some(first + out.len());
        }
        let width = if !spaces {
            1
        } else if matches!(parsed.marker, Some(Marker::Ordered { .. })) {
            indent.max(4)
        } else {
            indent
        };
        let (mut add, mut remove) = (0, 0);
        let applies = multi || is_item || (outdent && line.starts_with([' ', '\t']));
        if applies {
            if outdent {
                if line.starts_with('\t') {
                    remove = 1;
                } else {
                    remove = line
                        .bytes()
                        .take(if spaces { width } else { indent })
                        .take_while(|&c| c == b' ')
                        .count();
                }
            } else if !line.trim().is_empty() {
                add = width;
            }
        }
        if add > 0 {
            out.push_str(&(if spaces { " " } else { "\t" }).repeat(add));
        }
        out.push_str(&line[remove..]);
        lines.push(L {
            old_start: ls,
            old_len: le - ls,
            add,
            remove,
        });
        if le >= last_le {
            break;
        }
        out.push('\n');
        ls = le + 1;
    }
    if lines.iter().all(|l| l.add == 0 && l.remove == 0) {
        return None;
    }
    let collapsed = s == e;
    let map = |pos: usize, is_start: bool| -> usize {
        if pos > last_le {
            let delta: isize = lines
                .iter()
                .map(|l| l.add as isize - l.remove as isize)
                .sum();
            return (pos as isize + delta) as usize;
        }
        let mut new_start = first;
        for l in &lines {
            if pos >= l.old_start && pos <= l.old_start + l.old_len {
                let off = pos - l.old_start;
                return if l.add > 0 {
                    if off == 0 && is_start && !collapsed {
                        new_start
                    } else {
                        new_start + l.add + off
                    }
                } else if off <= l.remove {
                    new_start
                } else {
                    new_start + off - l.remove
                };
            }
            new_start += l.old_len + l.add - l.remove + 1;
        }
        pos
    };
    let select = map(s, true)..map(e, false);
    let op = EditOp {
        range: first..last_le,
        insert: out,
        select,
    };
    Some(match first_ordered {
        Some(from) => renumber_op(text, op, from),
        None => op,
    })
}

fn renumber_op(text: &str, op: EditOp, from: usize) -> EditOp {
    let mut start = op.range.start;
    while start > 0 && list_member(text, line_start(text, start - 1), start - 1) {
        start = line_start(text, start - 1);
    }
    let mut end = op.range.end;
    while end < text.len() && list_member(text, end + 1, line_end(text, end + 1)) {
        end = line_end(text, end + 1);
    }
    let old = &text[start..end];
    let new = [
        &text[start..op.range.start],
        &op.insert,
        &text[op.range.end..end],
    ]
    .concat();
    let lines_to = |s: &str, at: usize| s[..at].bytes().filter(|&b| b == b'\n').count();
    let moved = lines_to(old, op.range.start - start)..lines_to(old, op.range.end - start) + 1;
    let was_cont: Vec<bool> = {
        let mut w = Walk::default();
        line_spans(old)
            .map(|(ls, le)| w.step(old, ls, le).is_some_and(|i| i.1.is_some()))
            .collect()
    };
    let from_line = lines_to(&new, from - start);
    let mut w = Walk::default();
    let mut reps: Vec<(Range<usize>, String, usize)> = Vec::new();
    for (i, (ls, le)) in line_spans(&new).enumerate() {
        let Some((p, next)) = w.step(&new, ls, le) else {
            continue;
        };
        let Some(Marker::Ordered { num, .. }) = p.marker else {
            continue;
        };
        let want = match next {
            _ if i < from_line => num,
            Some(n) => n,
            None if moved.contains(&i) || was_cont.get(i) == Some(&true) => 1,
            None => num,
        };
        if want != num {
            reps.push((p.marker_start..p.marker_end - 1, want.to_string(), i));
        }
        w.set_next(want.saturating_add(1));
    }
    let Some(&(_, _, last)) = reps.last() else {
        return op;
    };
    let old_end = if last < moved.end {
        op.range.end
    } else {
        start + line_spans(old).nth(last).map_or(old.len(), |l| l.1)
    };
    let mut out = String::with_capacity(new.len());
    let mut at = 0;
    for (r, num, _) in &reps {
        out.push_str(&new[at..r.start]);
        out.push_str(num);
        at = r.end;
    }
    out.push_str(&new[at..]);
    let shift = |pos: usize| {
        let pos = pos - start;
        start
            + reps.iter().fold(pos, |p, (r, num, _)| {
                if pos >= r.end {
                    p + num.len() - r.len()
                } else if pos > r.start {
                    p - (pos - r.start) + (pos - r.start).min(num.len())
                } else {
                    p
                }
            })
    };
    let new_end = old_end - start + out.len() - old.len();
    EditOp {
        range: op.range.start..old_end,
        insert: out[op.range.start - start..new_end].to_owned(),
        select: shift(op.select.start)..shift(op.select.end),
    }
}

fn line_spans(s: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut ls = 0;
    std::iter::from_fn(move || {
        if ls > s.len() {
            return None;
        }
        let le = line_end(s, ls);
        let span = (ls, le);
        ls = le + 1;
        Some(span)
    })
}

fn list_member(text: &str, ls: usize, le: usize) -> bool {
    let p = parse_line(text, ls, le);
    let rest = &text[p.quote_end.min(le)..le];
    p.marker.is_some() || rest.trim().is_empty() || rest.starts_with([' ', '\t'])
}

#[derive(Default)]
struct Walk {
    stack: Vec<(usize, usize, Option<u8>, u64)>,
    fence: Option<(u8, usize)>,
}

impl Walk {
    fn step(&mut self, text: &str, ls: usize, le: usize) -> Option<(Parsed, Option<u64>)> {
        let p = parse_line(text, ls, le);
        let lead = &text.as_bytes()[p.marker_start..le];
        let run = |c: u8| lead.iter().take_while(|&&b| b == c).count();
        let fence = (*b"`~").into_iter().map(|c| (c, run(c))).find(|f| f.1 >= 3);
        match (self.fence, fence) {
            (Some((c, n)), Some((d, m))) if c == d && m >= n => {
                self.fence = None;
                return None;
            }
            (Some(_), _) => return None,
            (None, Some(f)) => {
                self.fence = Some(f);
                return None;
            }
            (None, None) => {}
        }
        let m = p.marker?;
        let indent = p.marker_start - p.quote_end;
        if indent >= self.stack.last().map_or(0, |t| t.1) + 4 {
            return None;
        }
        while self.stack.last().is_some_and(|t| t.0 > indent) {
            self.stack.pop();
        }
        let delim = match m {
            Marker::Ordered { delim, .. } => Some(delim),
            Marker::Bullet(_) => None,
        };
        let content = p.content - p.quote_end;
        let next = match self.stack.last_mut() {
            Some(t) if t.0 == indent && t.2 == delim => {
                t.1 = content;
                Some(t.3)
            }
            Some(t) if t.0 == indent => {
                self.stack.pop();
                None
            }
            _ => None,
        };
        if next.is_none() {
            self.stack.push((indent, content, delim, 1));
        }
        Some((p, next))
    }

    fn set_next(&mut self, n: u64) {
        if let Some(t) = self.stack.last_mut() {
            t.3 = n;
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn word_bounds(text: &str, pos: usize) -> (usize, usize) {
    let mut s = pos;
    for c in text[..pos].chars().rev() {
        if is_word(c) {
            s -= c.len_utf8();
        } else {
            break;
        }
    }
    let mut e = pos;
    for c in text[pos..].chars() {
        if is_word(c) {
            e += c.len_utf8();
        } else {
            break;
        }
    }
    (s, e)
}

fn run_fwd(s: &str, c: u8) -> usize {
    s.bytes().take_while(|&x| x == c).count()
}

fn run_back(s: &str, c: u8) -> usize {
    s.bytes().rev().take_while(|&x| x == c).count()
}

fn run_matches(marker: &str, r: usize) -> bool {
    let m = marker.len();
    let b = marker.as_bytes();
    if !b.iter().all(|&c| c == b[0]) {
        return r >= m;
    }
    r == m || (b[0] == b'*' && r == 3 && m <= 2)
}

enum Wrapped {
    Added,
    Inner,
    Outer,
}

fn wrap_range(text: &str, s: usize, e: usize, marker: &str) -> (EditOp, Wrapped) {
    let m = marker.len();
    let inner = &text[s..e];
    let uniform = marker.bytes().all(|c| Some(c) == marker.bytes().next());
    let c0 = marker.as_bytes()[0];
    if inner.len() >= 2 * m && inner.starts_with(marker) && inner.ends_with(marker) {
        let ok = if uniform {
            let l = run_fwd(inner, c0).min(inner.len() / 2);
            let r = run_back(inner, c0).min(inner.len() / 2);
            l == r && run_matches(marker, l)
        } else {
            true
        };
        if ok {
            let content = inner[m..inner.len() - m].to_owned();
            let n = content.len();
            return (
                EditOp {
                    range: s..e,
                    insert: content,
                    select: s..s + n,
                },
                Wrapped::Inner,
            );
        }
    }
    let before = &text[..s];
    let after = &text[e..];
    if before.ends_with(marker) && after.starts_with(marker) {
        let ok = if uniform {
            let l = run_back(before, c0);
            let r = run_fwd(after, c0);
            l == r && run_matches(marker, l)
        } else {
            true
        };
        if ok {
            return (
                EditOp {
                    range: s - m..e + m,
                    insert: inner.to_owned(),
                    select: s - m..e - m,
                },
                Wrapped::Outer,
            );
        }
    }
    let mut ins = String::with_capacity(inner.len() + 2 * m);
    ins.push_str(marker);
    ins.push_str(inner);
    ins.push_str(marker);
    (
        EditOp {
            range: s..e,
            insert: ins,
            select: s + m..e + m,
        },
        Wrapped::Added,
    )
}

pub fn duplicate_lines(text: &str, sel: Range<usize>, up: bool) -> EditOp {
    let (a, b) = (clamp(text, sel.start), clamp(text, sel.end.max(sel.start)));
    let start = text[..a].rfind('\n').map_or(0, |i| i + 1);
    let end = text[b..].find('\n').map_or(text.len(), |i| b + i);
    let block = &text[start..end];
    if up {
        EditOp {
            range: start..start,
            insert: format!("{block}\n"),
            select: a..b,
        }
    } else {
        let d = block.len() + 1;
        EditOp {
            range: end..end,
            insert: format!("\n{block}"),
            select: a + d..b + d,
        }
    }
}

pub fn move_lines(text: &str, sel: Range<usize>, up: bool) -> Option<EditOp> {
    let (a, b) = (clamp(text, sel.start), clamp(text, sel.end.max(sel.start)));
    let cur_start = line_start(text, a);
    let cur_end = line_end(text, b);
    if up {
        if cur_start == 0 {
            return None;
        }
        let prev_start = line_start(text, cur_start - 1);
        let prev = &text[prev_start..cur_start - 1];
        let cur = &text[cur_start..cur_end];
        Some(EditOp {
            range: prev_start..cur_end,
            insert: format!("{cur}\n{prev}"),
            select: a - cur_start + prev_start..b - cur_start + prev_start,
        })
    } else {
        if cur_end >= text.len() {
            return None;
        }
        let next_end = line_end(text, cur_end + 1);
        let next = &text[cur_end + 1..next_end];
        let cur = &text[cur_start..cur_end];
        let shift = next.len() + 1;
        Some(EditOp {
            range: cur_start..next_end,
            insert: format!("{next}\n{cur}"),
            select: a + shift..b + shift,
        })
    }
}

pub fn toggle_wrap(text: &str, sel: Range<usize>, marker: &str) -> EditOp {
    let (mut s, mut e) = (clamp(text, sel.start), clamp(text, sel.end));
    if s > e {
        std::mem::swap(&mut s, &mut e);
    }
    if marker.is_empty() {
        return EditOp {
            range: s..e,
            insert: text[s..e].to_owned(),
            select: s..e,
        };
    }
    let m = marker.len();
    if s != e {
        return wrap_range(text, s, e, marker).0;
    }
    let (ws, we) = word_bounds(text, s);
    if ws == we {
        if text[..s].ends_with(marker) && text[s..].starts_with(marker) {
            return EditOp {
                range: s - m..s + m,
                insert: String::new(),
                select: s - m..s - m,
            };
        }
        let ins = format!("{marker}{marker}");
        return EditOp {
            range: s..s,
            insert: ins,
            select: s + m..s + m,
        };
    }
    let (mut op, kind) = wrap_range(text, ws, we, marker);
    let caret = match kind {
        Wrapped::Added => s + m,
        Wrapped::Outer => s - m,
        Wrapped::Inner => s.saturating_sub(m).max(ws),
    };
    op.select = caret..caret;
    op
}

fn block_start(paste: &str) -> bool {
    let first = paste.lines().next().unwrap_or("");
    let hashes = first.len() - first.trim_start_matches('#').len();
    (1..=6).contains(&hashes) && first[hashes..].starts_with(' ')
        || first.starts_with("```")
        || first.starts_with("~~~")
        || table_start(paste)
}

fn table_start(paste: &str) -> bool {
    let mut lines = paste.lines();
    let (Some(a), Some(b)) = (lines.next(), lines.next()) else {
        return false;
    };
    let text = format!("{a}\n{b}");
    crate::table::parse(&text, 0..text.len()).is_some()
}

fn block_end(paste: &str) -> bool {
    let last = paste.lines().last().unwrap_or("").trim();
    !paste.ends_with('\n')
        && (last.starts_with('|')
            && last.ends_with('|')
            && table_start(paste.rsplit("\n\n").next().unwrap_or(paste))
            || block_start(paste) && (last.starts_with("```") || last.starts_with("~~~"))
            || paste.lines().count() == 1 && block_start(paste))
}

pub fn paste_as_text(text: &str, at: usize, table_rows: bool) -> bool {
    let at = clamp(text, at.min(text.len()));
    let start = line_start(text, at);
    let mut fence: Option<&str> = None;
    for l in text[..start].lines() {
        let t = l.trim_start();
        let mark = if t.starts_with("```") {
            "```"
        } else if t.starts_with("~~~") {
            "~~~"
        } else {
            continue;
        };
        match fence {
            Some(f) if f == mark => fence = None,
            None if l.len() - t.len() < 4 => fence = Some(mark),
            _ => {}
        }
    }
    let line = &text[start..line_end(text, at)];
    fence.is_some()
        || text[start..at].matches('`').count() % 2 == 1
        || table_rows && line.trim_start().starts_with('|')
}

pub fn link_paste(text: &str, sel: Range<usize>, paste: &str) -> Option<String> {
    let url = paste.trim();
    let scheme = ["https://", "http://", "mailto:", "ftp://", "file://"]
        .iter()
        .any(|s| {
            url.len() > s.len()
                && url
                    .get(..s.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(s))
        });
    if !scheme || url.contains(char::is_whitespace) || url.contains('>') {
        return None;
    }
    let inner = text.get(sel.clone())?;
    if inner.is_empty() || inner.contains(['\n', '[', ']']) || paste_as_text(text, sel.start, false)
    {
        return None;
    }
    let before = &text[line_start(text, sel.start)..sel.start];
    let in_brackets = before.matches('[').count() > before.matches(']').count();
    let in_url = before
        .rfind("](")
        .is_some_and(|i| !before[i..].contains(')'));
    let open = |c| before.matches(c).count() % 2 == 1;
    if in_brackets || in_url || open('`') || open('$') {
        return None;
    }
    Some(if url.contains(['(', ')', '<']) {
        format!("[{inner}](<{url}>)")
    } else {
        format!("[{inner}]({url})")
    })
}

pub fn paste_in_item(text: &str, sel: Range<usize>, paste: &str) -> Option<String> {
    let (ls, le) = (line_start(text, sel.start), line_end(text, sel.end));
    let item = parse_line(text, ls, le);
    let marker = item.marker?;
    let (head, rest) = match paste.split_once('\n') {
        Some((head, rest)) => (head, Some(rest)),
        None => (paste, None),
    };
    let first = parse_line(head, 0, head.len());
    let (start, from) = match (marker, first.marker?) {
        (Marker::Bullet(_), Marker::Bullet(_)) => (0, 0),
        (Marker::Ordered { num, .. }, Marker::Ordered { num: n, .. }) if n == 1 || n == num => {
            (num, n)
        }
        _ => return None,
    };
    let before = text.get(item.marker_end..sel.start).unwrap_or("");
    let to_end = text.get(sel.end..le)?.trim().is_empty();
    let at_text = !before.is_empty() && sel.start <= item.content;
    if first.quoted || !at_text || !to_end || is_rule(head) {
        return None;
    }
    let head_from = match before.trim() {
        "" => skip_blank(head.as_bytes(), first.marker_end, head.len()),
        b if b.ends_with(']') && !head[..first.content].contains(['x', 'X']) => first.content,
        _ => return None,
    };
    let (own, lead) = (&head[..first.marker_start], &text[ls..item.marker_start]);
    let mut out = head[head_from..].to_owned();
    let mut pad =
        (item.marker_end - item.marker_start).saturating_sub(first.marker_end - first.marker_start);
    let mut nth = Some(1);
    for l in rest.into_iter().flat_map(|r| r.split('\n')) {
        out.push('\n');
        if l.is_empty() {
            out.push_str(lead.trim_end());
            continue;
        }
        out.push_str(lead);
        let l = l.strip_prefix(own).unwrap_or(l);
        if l.starts_with([' ', '\t']) {
            out.extend(std::iter::repeat_n(' ', pad));
            out.push_str(l);
            continue;
        }
        let p = parse_line(l, 0, l.len());
        let new = nth
            .filter(|_| !p.quoted)
            .and_then(|k| match (marker, p.marker?) {
                (Marker::Bullet(c), Marker::Bullet(_)) if !is_rule(l) => {
                    Some((c as char).to_string())
                }
                (Marker::Ordered { delim, .. }, Marker::Ordered { num, .. }) if num == from + k => {
                    Some(format!("{}{}", start.saturating_add(k), delim as char))
                }
                _ => None,
            });
        nth = nth.filter(|_| new.is_some()).map(|k| k + 1);
        let new = new.unwrap_or_else(|| l[..p.marker_end].to_owned());
        pad = new.len().saturating_sub(p.marker_end);
        out.push_str(&new);
        out.push_str(&l[p.marker_end..]);
    }
    Some(out)
}

fn is_rule(line: &str) -> bool {
    let mut marks = line.bytes().filter(|b| !b.is_ascii_whitespace());
    marks.next().is_some_and(|c| {
        matches!(c, b'-' | b'*' | b'_') && marks.clone().count() >= 2 && marks.all(|b| b == c)
    })
}

pub fn paste_on_line(text: &str, sel: Range<usize>, paste: &str) -> Option<String> {
    if !block_start(paste) {
        return None;
    }
    let before = text.get(line_start(text, sel.start)..sel.start)?;
    let after = text.get(sel.end..line_end(text, sel.end))?;
    let lead = !before.trim().is_empty();
    let trail = !after.trim().is_empty() && block_end(paste);
    (lead || trail).then(|| {
        let mut s = String::with_capacity(paste.len() + 2);
        if lead {
            s.push('\n');
        }
        s.push_str(paste);
        if trail {
            s.push('\n');
        }
        s
    })
}

pub fn toggle_task(text: &str, offset: usize) -> Option<EditOp> {
    if offset == 0 || !text.is_char_boundary(offset) {
        return None;
    }
    let c = text[offset..].chars().next()?;
    let b = text.as_bytes();
    if b[offset - 1] != b'[' || b.get(offset + c.len_utf8()) != Some(&b']') {
        return None;
    }
    let new = if c == ' ' { "x" } else { " " };
    let end = offset + c.len_utf8();
    Some(EditOp {
        range: offset..end,
        insert: new.to_owned(),
        select: offset + 1..offset + 1,
    })
}

pub fn toggle_task_line(text: &str, pos: usize) -> EditOp {
    let pos = clamp(text, pos);
    let (ls, le) = (line_start(text, pos), line_end(text, pos));
    let line = parse_line(text, ls, le);
    let checked = if line.task {
        text[line.marker_end..le]
            .find('[')
            .and_then(|i| toggle_task(text, line.marker_end + i + 1))
    } else {
        None
    };
    let (range, insert) = match (checked, line.marker) {
        (Some(op), _) => (op.range, op.insert),
        (None, Some(_)) => (line.marker_end..line.marker_end, " [ ]".to_owned()),
        (None, None) => (line.marker_start..line.marker_start, "- [ ] ".to_owned()),
    };
    let at = if pos < range.start || range.len() == insert.len() {
        pos
    } else {
        pos + insert.len()
    };
    EditOp {
        range,
        insert,
        select: at..at,
    }
}

pub fn insert_link(text: &str, sel: Range<usize>) -> EditOp {
    let (mut s, mut e) = (clamp(text, sel.start), clamp(text, sel.end));
    if s > e {
        std::mem::swap(&mut s, &mut e);
    }
    if s == e {
        return EditOp {
            range: s..s,
            insert: "[]()".to_owned(),
            select: s + 1..s + 1,
        };
    }
    let inner = &text[s..e];
    let at = s + 1 + inner.len() + 2;
    EditOp {
        range: s..e,
        insert: format!("[{inner}]()"),
        select: at..at,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WikiCtx<'a> {
    pub start: usize,
    pub query: &'a str,
}

pub fn wikilink_context(text: &str, cursor: usize) -> Option<WikiCtx<'_>> {
    let cursor = clamp(text, cursor);
    let ls = line_start(text, cursor);
    let seg = &text[ls..cursor];
    let idx = seg.rfind("[[")?;
    let query = &seg[idx + 2..];
    if query.contains(['|', '#', ']', '[']) {
        return None;
    }
    Some(WikiCtx {
        start: ls + idx + 2,
        query,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MdLinkCtx<'a> {
    pub start: usize,
    pub path: &'a str,
    pub heading: Option<(usize, &'a str)>,
    pub angle: bool,
}

pub fn md_link_context(text: &str, cursor: usize) -> Option<MdLinkCtx<'_>> {
    let cursor = clamp(text, cursor);
    let ls = line_start(text, cursor);
    let seg = &text[ls..cursor];
    let idx = seg.rfind("](")?;
    if !seg[..idx].contains('[') {
        return None;
    }
    let mut start = idx + 2;
    let angle = seg[start..].starts_with('<');
    start += usize::from(angle);
    let typed = &seg[start..];
    if typed.contains([')', '<', '>'])
        || (!angle && (typed.contains([' ', '\t']) && typed.contains(['"', '\''])))
        || typed.contains(':')
    {
        return None;
    }
    let (path, heading) = match typed.split_once('#') {
        Some((_, q)) if q.contains('#') => return None,
        Some((p, q)) => (p, Some((ls + start + p.len() + 1, q))),
        None => (typed, None),
    };
    Some(MdLinkCtx {
        start: ls + start,
        path,
        heading,
        angle,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagCtx<'a> {
    pub start: usize,
    pub query: &'a str,
}

pub fn tag_context(text: &str, cursor: usize) -> Option<TagCtx<'_>> {
    tag_context_with(text, cursor, |text, ls, cursor| {
        in_fence(text, ls) || in_math(text, cursor)
    })
}

pub fn tag_context_with(
    text: &str,
    cursor: usize,
    in_block_code: impl FnOnce(&str, usize, usize) -> bool,
) -> Option<TagCtx<'_>> {
    let cursor = clamp(text, cursor);
    let ls = line_start(text, cursor);
    let seg = &text[ls..cursor];
    let q = seg.rfind(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '/')))?;
    if !seg[q..].starts_with('#') || seg[..q].ends_with("](") {
        return None;
    }
    let query = &seg[q + 1..];
    if query.is_empty() || query.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let ok_prev = seg[..q]
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{' | '"' | '\'' | ',' | ';'));
    if !ok_prev || seg.matches('`').count() % 2 == 1 || in_block_code(text, ls, cursor) {
        return None;
    }
    Some(TagCtx {
        start: ls + q + 1,
        query,
    })
}

pub fn in_fence(text: &str, ls: usize) -> bool {
    text[..ls]
        .lines()
        .filter(|l| l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~"))
        .count()
        % 2
        == 1
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

fn opens_inline(b: &[u8], q: usize) -> bool {
    let Some(&n) = b.get(q + 1) else { return false };
    if is_space(n) || n == b'$' {
        return false;
    }
    if !n.is_ascii_digit() {
        return true;
    }
    let le = memchr::memchr(b'\n', &b[q..]).map_or(b.len(), |p| q + p);
    let mut k = q + 1;
    while let Some(p) = memchr::memchr(b'$', &b[k..le]) {
        let c = k + p;
        if c > q + 1
            && !is_space(b[c - 1])
            && !crate::math::escaped(b, q + 1, c)
            && !b.get(c + 1).is_some_and(u8::is_ascii_digit)
        {
            return true;
        }
        k = c + 1;
    }
    false
}

pub fn in_math(text: &str, cursor: usize) -> bool {
    math_open(text, clamp(text, cursor)).is_some()
}

fn math_open(text: &str, cursor: usize) -> Option<(usize, bool)> {
    let b = text.as_bytes();
    let mut st = 0u8;
    let mut i = 0usize;
    let mut last = 0usize;
    let mut open_at = 0usize;
    while i < cursor {
        let Some(p) = memchr::memchr(b'$', &b[i..cursor]) else {
            break;
        };
        let q = i + p;
        let bs = b[..q].iter().rev().take_while(|&&c| c == b'\\').count();
        if bs % 2 == 1 {
            i = q + 1;
            continue;
        }
        if st == 1 && memchr::memchr(b'\n', &b[last..q]).is_some() {
            st = 0;
        }
        last = q;
        let double = b.get(q + 1) == Some(&b'$');
        if double {
            if q + 2 > cursor {
                break;
            }
            st = match st {
                0 => 2,
                _ => 0,
            };
            open_at = q;
            i = q + 2;
        } else {
            match st {
                0 => {
                    if opens_inline(b, q) {
                        st = 1;
                        open_at = q;
                    }
                }
                1 if q > 0
                    && (!matches!(b[q - 1], b' ' | b'\t' | b'\n' | b'\r')
                        || crate::math::inline_end(b, open_at, b.len())
                            .is_some_and(|m| m.end == q + 1)) =>
                {
                    st = 0;
                }
                _ => {}
            }
            i = q + 1;
        }
    }
    if st == 1 && memchr::memchr(b'\n', &b[last..cursor]).is_some() {
        st = 0;
    }
    (st != 0).then_some((open_at, st == 2))
}

pub fn looks_like_latex(src: &str) -> bool {
    let b = src.as_bytes();
    let mut in_str = false;
    b.iter().enumerate().any(|(i, &c)| {
        if c == b'"' && (i == 0 || b[i - 1] != b'\\') {
            in_str = !in_str;
        }
        !in_str
            && match (c, b.get(i + 1)) {
                (b'\\', Some(&n)) => {
                    (n.is_ascii_alphabetic() && !(n == b'u' && b.get(i + 2) == Some(&b'{')))
                        || n == b'\\'
                }
                (b'^' | b'_', Some(&b'{')) => true,
                _ => false,
            }
    })
}

pub fn math_at(text: &str, cursor: usize) -> Option<&str> {
    let cursor = clamp(text, cursor);
    let (open, double) = math_open(text, cursor)?;
    let b = text.as_bytes();
    let unescaped = |q: usize| b[..q].iter().rev().take_while(|&&c| c == b'\\').count() % 2 == 0;
    let (start, end) = if double {
        let start = open + 2;
        let end = (start..b.len().saturating_sub(1))
            .find(|&q| b[q] == b'$' && b[q + 1] == b'$' && unescaped(q))
            .unwrap_or(b.len());
        (start, end)
    } else {
        let end = crate::math::inline_end(b, open, b.len()).map_or_else(
            || {
                (cursor..b.len())
                    .find(|&q| b[q] == b'$' && unescaped(q))
                    .unwrap_or(b.len())
            },
            |m| m.end - 1,
        );
        (open + 1, end)
    };
    Some(&text[start..end.max(start)])
}

fn heading_prefix(text: &str, ls: usize, le: usize) -> Option<(u8, usize, usize)> {
    let b = text.as_bytes();
    let mut i = ls;
    while i < le && i - ls < 3 && b[i] == b' ' {
        i += 1;
    }
    let hs = i;
    while i < le && b[i] == b'#' {
        i += 1;
    }
    let n = i - hs;
    if !(1..=6).contains(&n) || (i < le && !matches!(b[i], b' ' | b'\t')) {
        return None;
    }
    let end = skip_blank(b, i, le);
    Some((n as u8, hs, end))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Heading,
    List,
    Other,
}

pub fn heading_line(text: &str, cursor: usize) -> Option<u8> {
    let cursor = clamp(text, cursor);
    let (ls, le) = (line_start(text, cursor), line_end(text, cursor));
    heading_prefix(text, ls, le).map(|h| h.0)
}

pub fn set_heading(text: &str, cursor: usize, level: u8) -> EditOp {
    let cursor = clamp(text, cursor);
    let (ls, le) = (line_start(text, cursor), line_end(text, cursor));
    let level = level.min(6);
    let cur = heading_prefix(text, ls, le);
    let (rs, re) = match cur {
        Some((_, hs, end)) => (hs, end),
        None => (ls, ls),
    };
    let new = if level == 0 || cur.map(|c| c.0) == Some(level) {
        String::new()
    } else {
        format!("{} ", "#".repeat(level as usize))
    };
    let caret = if cursor < rs {
        cursor
    } else if cursor <= re {
        rs + new.len()
    } else {
        cursor + new.len() - (re - rs)
    };
    EditOp {
        range: rs..re,
        insert: new,
        select: caret..caret,
    }
}

#[cfg(test)]
mod math_auto_tests {
    use super::{looks_like_latex as l, math_at};

    #[test]
    fn detects_latex_only_by_its_own_markers() {
        for s in [
            r"\alpha + 1",
            r"\frac{a}{b}",
            r"x^{2}",
            r"a_{i}",
            r"a \\ b",
            r"1+\sin x",
        ] {
            assert!(l(s), "{s}");
        }
        for s in [
            "",
            "alpha + beta",
            "x^2 + y_1",
            "integral_0^1 x dif x",
            r"\$5",
            r"\# x",
            r"a \ b",
            r"a \",
            r"\u{1F600}",
            r"\1",
            "frac(a, b)",
            r#""a\nb" + x"#,
            r#"op("C:\dir")"#,
        ] {
            assert!(!l(s), "{s}");
        }
    }

    #[test]
    fn math_at_is_bounded_to_the_surrounding_formula() {
        let t = r"a $\alpha$ b $x$ c";
        assert_eq!(math_at(t, 5), Some(r"\alpha"));
        assert_eq!(math_at(t, 14), Some("x"));
        assert_eq!(math_at(t, 0), None);
        assert_eq!(math_at(t, t.len()), None);
        assert_eq!(math_at("$$", 1), None);
    }

    #[test]
    fn math_at_excludes_the_dollars_of_display_math() {
        let t = "a $$x^2$$ b";
        for cursor in 4..=8 {
            assert_eq!(math_at(t, cursor), Some("x^2"), "{cursor}");
        }
        assert_eq!(math_at("$$\n\\frac{a}{b}\n$$", 5), Some("\n\\frac{a}{b}\n"));
        assert_eq!(math_at("$$ a $ b $$", 3), Some(" a $ b "));
        assert_eq!(math_at("$$x", 2), Some("x"));
    }
}

#[cfg(test)]
mod math_auto_bench {
    #[test]
    #[ignore]
    fn detect_cost() {
        let fs = [
            r"\int_0^1 \frac{x}{2} \, dx = \begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            "integral_0^1 x dif x + sum_(i=1)^n i^2 + a_1 b_2",
            "a^2 + b^2 = c^2",
        ];
        let t = std::time::Instant::now();
        let mut n = 0;
        for _ in 0..200_000 {
            for f in &fs {
                n += usize::from(super::looks_like_latex(std::hint::black_box(f)));
            }
        }
        eprintln!(
            "looks_like_latex: {:.1} ns per formula ({n})",
            t.elapsed().as_nanos() as f64 / 600_000.0
        );
    }
}

#[cfg(test)]
mod duplicate_lines_tests {
    use super::duplicate_lines as d;

    fn run(t: &str, sel: std::ops::Range<usize>, up: bool) -> (String, std::ops::Range<usize>) {
        let op = d(t, sel, up);
        (op.apply(t), op.select)
    }

    #[test]
    fn single_line_down_keeps_the_caret_on_the_copy() {
        assert_eq!(
            run("a\nbcd\ne", 3..3, false),
            ("a\nbcd\nbcd\ne".into(), 7..7)
        );
    }

    #[test]
    fn single_line_up_keeps_the_caret_on_the_upper_copy() {
        assert_eq!(
            run("a\nbcd\ne", 3..3, true),
            ("a\nbcd\nbcd\ne".into(), 3..3)
        );
    }

    #[test]
    fn multi_line_selection_copies_whole_lines() {
        let t = "a\nbc\nde\nf";
        assert_eq!(run(t, 3..6, false), ("a\nbc\nde\nbc\nde\nf".into(), 9..12));
        assert_eq!(run(t, 3..6, true), ("a\nbc\nde\nbc\nde\nf".into(), 3..6));
    }

    #[test]
    fn last_line_without_trailing_newline() {
        assert_eq!(run("a\nb", 3..3, false), ("a\nb\nb".into(), 5..5));
        assert_eq!(run("a\nb", 2..2, true), ("a\nb\nb".into(), 2..2));
        assert_eq!(run("", 0..0, false), ("\n".into(), 1..1));
    }
}

#[cfg(test)]
mod move_lines_tests {
    use super::move_lines as m;

    #[test]
    fn swaps_with_the_neighbour_and_keeps_the_selection_on_the_block() {
        let t = "a\nbc\nde\nf";
        let up = m(t, 3..4, true).expect("op");
        assert_eq!((up.apply(t), up.select), ("bc\na\nde\nf".into(), 1..2));
        let down = m(t, 3..6, false).expect("op");
        assert_eq!((down.apply(t), down.select), ("a\nf\nbc\nde".into(), 5..8));
        assert!(
            m(t, 0..0, true).is_none() && m(t, t.len()..t.len(), false).is_none(),
            "no neighbour"
        );
    }
}
