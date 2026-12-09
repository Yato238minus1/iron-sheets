use std::ops::Range;

use typst_syntax::{
    LinkedNode, Side, Source, SyntaxKind, SyntaxNode, Tag, highlight as tag_of, parse,
};

use crate::TypTok;

fn map(tag: Tag) -> TypTok {
    match tag {
        Tag::Comment => TypTok::Comment,
        Tag::Punctuation => TypTok::Punct,
        Tag::Escape => TypTok::Escape,
        Tag::Strong => TypTok::Strong,
        Tag::Emph => TypTok::Emph,
        Tag::Link => TypTok::Link,
        Tag::Raw => TypTok::Raw,
        Tag::Label => TypTok::Label,
        Tag::Ref => TypTok::Ref,
        Tag::Heading => TypTok::Heading,
        Tag::ListMarker | Tag::ListTerm => TypTok::ListMarker,
        Tag::MathDelimiter | Tag::MathGroupingParens => TypTok::MathDelim,
        Tag::MathOperator => TypTok::MathOp,
        Tag::Keyword => TypTok::Keyword,
        Tag::Operator => TypTok::Operator,
        Tag::Number => TypTok::Number,
        Tag::String => TypTok::String,
        Tag::Function => TypTok::Function,
        Tag::Interpolated => TypTok::Interpolated,
        Tag::Error => TypTok::Error,
    }
}

pub(crate) fn push(out: &mut Vec<(Range<usize>, TypTok)>, range: Range<usize>, tok: TypTok) {
    if range.is_empty() {
        return;
    }
    if let Some((last, last_tok)) = out.last_mut()
        && *last_tok == tok
        && last.end == range.start
    {
        last.end = range.end;
        return;
    }
    out.push((range, tok));
}

pub(crate) fn walk(node: &LinkedNode, inherited: TypTok, out: &mut Vec<(Range<usize>, TypTok)>) {
    let tok = tag_of(node).map(map).unwrap_or(inherited);
    let mut any = false;
    for child in node.children() {
        any = true;
        walk(&child, tok, out);
    }
    if !any {
        push(out, node.range(), tok);
    }
}

pub fn in_math(text: &str, cursor: usize) -> bool {
    in_math_at(&parse(text), cursor.min(text.len()))
}

fn in_math_at(root: &SyntaxNode, cursor: usize) -> bool {
    let mut node = LinkedNode::new(root).leaf_at(cursor, Side::Before);
    while let Some(n) = node {
        match n.kind() {
            SyntaxKind::Equation => {
                let closed = n
                    .children()
                    .next_back()
                    .is_some_and(|c| c.kind() == SyntaxKind::Dollar);
                return n.offset() < cursor && !(closed && cursor >= n.range().end);
            }
            SyntaxKind::Markup | SyntaxKind::Code => return false,
            SyntaxKind::Str | SyntaxKind::LineComment | SyntaxKind::BlockComment
                if cursor < n.range().end =>
            {
                return false;
            }
            _ if cursor < n.range().end
                && n.prev_sibling_with_trivia()
                    .is_some_and(|p| p.kind() == SyntaxKind::Hash) =>
            {
                return false;
            }
            _ => node = n.parent().cloned(),
        }
    }
    false
}

pub fn highlight(text: &str, out: &mut Vec<(Range<usize>, TypTok)>) {
    out.clear();
    if text.is_empty() {
        return;
    }
    let root = parse(text);
    walk(&LinkedNode::new(&root), TypTok::Text, out);
    fill_gaps(text.len(), out);
}

pub(crate) fn fill_gaps(len: usize, out: &mut Vec<(Range<usize>, TypTok)>) {
    let mut pos = 0;
    if out.iter().all(|(r, _)| {
        let ok = r.start == pos;
        pos = r.end;
        ok
    }) && pos == len
    {
        return;
    }
    let mut fixed: Vec<(Range<usize>, TypTok)> = Vec::with_capacity(out.len());
    pos = 0;
    for (range, tok) in out.drain(..) {
        if range.start > pos {
            push(&mut fixed, pos..range.start, TypTok::Text);
        }
        pos = range.end;
        push(&mut fixed, range, tok);
    }
    if pos < len {
        push(&mut fixed, pos..len, TypTok::Text);
    }
    *out = fixed;
}

const MARGIN: usize = 3;

fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    const CHUNK: usize = 4096;
    let n = a.len().min(b.len());
    let mut i = 0;
    while i + CHUNK <= n && a[i..i + CHUNK] == b[i..i + CHUNK] {
        i += CHUNK;
    }
    while i < n && a[i] == b[i] {
        i += 1;
    }
    i
}

fn common_suffix(a: &[u8], b: &[u8], max: usize) -> usize {
    const CHUNK: usize = 4096;
    let (la, lb) = (a.len(), b.len());
    let n = max.min(la).min(lb);
    let mut i = 0;
    while i + CHUNK <= n && a[la - i - CHUNK..la - i] == b[lb - i - CHUNK..lb - i] {
        i += CHUNK;
    }
    while i < n && a[la - 1 - i] == b[lb - 1 - i] {
        i += 1;
    }
    i
}

const CHUNK_BYTES: usize = 2048;

struct Chunk {
    len: usize,
    kids: usize,
    source: Option<Source>,
}

#[derive(Default)]
pub struct IncrementalTypstHighlighter {
    text: String,
    chunks: Vec<Chunk>,
    children: Vec<(u32, u32)>,
    spans: Vec<(u32, TypTok)>,
    redone: usize,
    incremental: u64,
}

fn cut_ok(root: &SyntaxNode, text: &str, first: bool, last: bool) -> bool {
    let b = text.as_bytes();
    !b.is_empty()
        && (first || !b[0].is_ascii_whitespace())
        && (last
            || (b[b.len() - 1] == b'\n'
                && root
                    .children()
                    .last()
                    .is_some_and(|k| k.kind() == SyntaxKind::Parbreak)))
}

fn split(root: &SyntaxNode, text: &str) -> Vec<Chunk> {
    let b = text.as_bytes();
    let n = root.children().len();
    let mut chunks = Vec::new();
    let (mut start, mut first_kid, mut off) = (0, 0, 0);
    let mut prev_break = false;
    if !root.diagnosis().either() {
        for (i, k) in root.children().enumerate() {
            if prev_break
                && off - start >= CHUNK_BYTES
                && b[off - 1] == b'\n'
                && b.get(off).is_some_and(|c| !c.is_ascii_whitespace())
            {
                chunks.push(Chunk {
                    len: off - start,
                    kids: i - first_kid,
                    source: None,
                });
                (start, first_kid) = (off, i);
            }
            prev_break = k.kind() == SyntaxKind::Parbreak;
            off += k.len();
        }
    }
    chunks.push(Chunk {
        len: text.len() - start,
        kids: n - first_kid,
        source: None,
    });
    chunks
}

impl IncrementalTypstHighlighter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn in_math(&self, cursor: usize) -> Option<bool> {
        if self.chunks.is_empty() {
            return None;
        }
        let cursor = cursor.min(self.text.len());
        let (k, start, _) = self.locate(cursor, false);
        let c = &self.chunks[k];
        let at = cursor - start;
        Some(match &c.source {
            Some(src) => in_math_at(src.root(), at),
            None => in_math_at(&parse(&self.text[start..start + c.len]), at),
        })
    }

    pub fn children_redone(&self) -> usize {
        self.redone
    }

    pub fn incremental_updates(&self) -> u64 {
        self.incremental
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    pub fn tokens(&self) -> &[(u32, TypTok)] {
        &self.spans
    }

    pub fn similarity(&self, new: &str) -> usize {
        let (p, s) = self.diff(new);
        p + s
    }

    fn diff(&self, new: &str) -> (usize, usize) {
        let old = self.text();
        let (ob, nb) = (old.as_bytes(), new.as_bytes());
        let mut p = common_prefix(ob, nb);
        while p > 0 && !(new.is_char_boundary(p) && old.is_char_boundary(p)) {
            p -= 1;
        }
        let mut s = common_suffix(ob, nb, ob.len().min(nb.len()) - p);
        while s > 0 && !(new.is_char_boundary(nb.len() - s) && old.is_char_boundary(ob.len() - s)) {
            s -= 1;
        }
        (p, s)
    }

    fn locate(&self, pos: usize, next: bool) -> (usize, usize, usize) {
        let (mut start, mut kid) = (0, 0);
        let last = self.chunks.len().saturating_sub(1);
        for (k, c) in self.chunks.iter().enumerate() {
            if pos < start + c.len || (pos == start + c.len && !next) || k == last {
                return (k, start, kid);
            }
            start += c.len;
            kid += c.kids;
        }
        (0, 0, 0)
    }

    fn walk_children(
        root: &typst_syntax::SyntaxNode,
        text: &str,
        range: std::ops::Range<usize>,
        children: &mut Vec<(u32, u32)>,
        spans: &mut Vec<(u32, TypTok)>,
    ) {
        let node = LinkedNode::new(root);
        let mut tmp: Vec<(Range<usize>, TypTok)> = Vec::new();
        for child in node.children().skip(range.start).take(range.len()) {
            tmp.clear();
            walk(&child, TypTok::Text, &mut tmp);
            let before = spans.len();
            let mut covered = 0usize;
            let base = child.offset();
            for (r, tok) in tmp.iter() {
                let (a, b) = (r.start, r.end);
                debug_assert_eq!(a - base, covered);
                covered = b - base;
                for piece in text[a..b].split_inclusive('\n') {
                    spans.push((piece.len() as u32, *tok));
                }
            }
            if covered != child.len() {
                spans.push(((child.len() - covered) as u32, TypTok::Text));
            }
            children.push((child.len() as u32, (spans.len() - before) as u32));
        }
    }

    fn rebuild(&mut self, new: &str) {
        let source = Source::detached(new);
        let root = source.root();
        let mut children = Vec::new();
        let mut spans = Vec::new();
        let n = root.children().len();
        Self::walk_children(root, new, 0..n, &mut children, &mut spans);
        self.redone = n;
        self.children = children;
        self.spans = spans;
        self.chunks = split(root, new);
        if let [one] = self.chunks.as_mut_slice() {
            one.source = Some(source);
        }
        self.text = new.to_owned();
    }

    pub fn update(&mut self, new: &str) {
        if self.chunks.is_empty() {
            self.rebuild(new);
            return;
        }
        let (p, s) = self.diff(new);
        let old_len = self.text.len();
        if p == old_len && p == new.len() {
            self.redone = 0;
            return;
        }
        let e = old_len - s;
        let with = &new[p..new.len() - s];
        let (k1, start, kid0) = self.locate(p, true);
        let k2 = if e == p { k1 } else { self.locate(e, false).0 };
        let c = &mut self.chunks[k1];
        if k1 == k2 && c.source.is_none() {
            c.source = Some(Source::detached(&self.text[start..start + c.len]));
        }
        self.text.replace_range(p..e, with);
        let last = self.chunks.len() - 1;
        let total: usize = self.chunks[k1..=k2].iter().map(|c| c.len).sum();
        for c in &mut self.chunks[k1..=k2] {
            c.len = 0;
        }
        let c = &mut self.chunks[k1];
        c.len = total + with.len() - (e - p);
        let (mut lo, mut hi) = (k1, k2);
        if k1 == k2
            && let Some(src) = c.source.as_mut()
        {
            let reparsed = src.edit(p - start..e - start, with);
            if src.root().diagnosis().either() {
                return self.rebuild_text();
            }
            if cut_ok(src.root(), src.text(), k1 == 0, k1 == last) {
                return self.splice_window(k1, kid0, reparsed);
            }
            (lo, hi) = (k1.saturating_sub(1), (k1 + 1).min(last));
        }
        for _ in 0..3 {
            match self.reparse_region(lo, hi) {
                Some(true) => return,
                Some(false) => {
                    (lo, hi) = (lo.saturating_sub(1), (hi + 1).min(self.chunks.len() - 1))
                }
                None => break,
            }
        }
        self.rebuild_text();
    }

    fn rebuild_text(&mut self) {
        let text = std::mem::take(&mut self.text);
        self.rebuild(&text);
    }

    fn reparse_region(&mut self, lo: usize, hi: usize) -> Option<bool> {
        let start: usize = self.chunks[..lo].iter().map(|c| c.len).sum();
        let len: usize = self.chunks[lo..=hi].iter().map(|c| c.len).sum();
        let src = Source::detached(&self.text[start..start + len]);
        let root = src.root();
        if root.diagnosis().either() {
            return None;
        }
        if !cut_ok(root, src.text(), lo == 0, hi + 1 == self.chunks.len()) {
            return Some(false);
        }
        let kid_a: usize = self.chunks[..lo].iter().map(|c| c.kids).sum();
        let kid_b = kid_a + self.chunks[lo..=hi].iter().map(|c| c.kids).sum::<usize>();
        let n = root.children().len();
        let mut children = Vec::with_capacity(n);
        let mut spans = Vec::new();
        Self::walk_children(root, src.text(), 0..n, &mut children, &mut spans);
        let sa: usize = self.children[..kid_a].iter().map(|c| c.1 as usize).sum();
        let sb = sa
            + self.children[kid_a..kid_b]
                .iter()
                .map(|c| c.1 as usize)
                .sum::<usize>();
        self.children.splice(kid_a..kid_b, children);
        self.spans.splice(sa..sb, spans);
        let parts = if len > 4 * CHUNK_BYTES {
            split(root, src.text())
        } else {
            vec![Chunk {
                len,
                kids: n,
                source: Some(src),
            }]
        };
        self.chunks.splice(lo..=hi, parts);
        self.redone = n;
        self.incremental += 1;
        Some(true)
    }

    fn splice_window(&mut self, k: usize, kid0: usize, reparsed: Range<usize>) {
        let Some(src) = self.chunks[k].source.as_ref() else {
            return;
        };
        let root = src.root();
        let kids = root.children().as_slice();
        let mut first = kids.len();
        let mut last_excl = kids.len();
        let mut off = 0usize;
        for (i, k) in kids.iter().enumerate() {
            if first == kids.len() && off + k.len() >= reparsed.start {
                first = i;
            }
            if off > reparsed.end {
                last_excl = i;
                break;
            }
            off += k.len();
        }
        let a = first.saturating_sub(MARGIN);
        let b = (last_excl + MARGIN).min(kids.len()).max(a);
        let tail = kids.len() - b;
        let old = &self.children[kid0..kid0 + self.chunks[k].kids];
        let old_n = old.len();
        let consistent = a <= old_n && tail <= old_n - a && {
            let head_bytes: usize = old[..a].iter().map(|c| c.0 as usize).sum();
            let tail_bytes: usize = old[old_n - tail..].iter().map(|c| c.0 as usize).sum();
            let new_head: usize = kids[..a].iter().map(|k| k.len()).sum();
            let new_tail: usize = kids[b..].iter().map(|k| k.len()).sum();
            head_bytes == new_head && tail_bytes == new_tail
        };
        let (a, b, old_b) = if consistent {
            (a, b, old_n - tail)
        } else {
            (0, kids.len(), old_n)
        };
        let mut mid_children = Vec::new();
        let mut mid_spans = Vec::new();
        Self::walk_children(root, src.text(), a..b, &mut mid_children, &mut mid_spans);
        let sa: usize = self.children[..kid0 + a].iter().map(|c| c.1 as usize).sum();
        let sb: usize = sa
            + self.children[kid0 + a..kid0 + old_b]
                .iter()
                .map(|c| c.1 as usize)
                .sum::<usize>();
        self.redone = mid_children.len();
        self.incremental += 1;
        let parts = (self.chunks[k].len > 4 * CHUNK_BYTES).then(|| split(root, src.text()));
        self.chunks[k].kids = kids.len();
        self.children.splice(kid0 + a..kid0 + old_b, mid_children);
        self.spans.splice(sa..sb, mid_spans);
        if let Some(parts) = parts.filter(|p| p.len() > 1) {
            self.chunks.splice(k..=k, parts);
        }
    }

    pub fn spans(&self, out: &mut Vec<(Range<usize>, TypTok)>) {
        out.clear();
        let mut at = 0usize;
        for &(len, tok) in &self.spans {
            push(out, at..at + len as usize, tok);
            at += len as usize;
        }
    }
}
