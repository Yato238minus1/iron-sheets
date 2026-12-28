use crate::inline::{self, Mark};
use crate::model::*;
use comrak::Arena;
use comrak::nodes::NodeValue;
use std::ops::Range;

pub fn shown_sources(src: &str, shown: &Inlines, cell: bool) -> Option<Vec<Range<usize>>> {
    let as_is = Clean::new(src, false, cell);
    find(&as_is, shown).or_else(|| {
        let bare = Clean::new(src, true, cell);
        find(&bare, shown).or_else(|| find(&bare.with_definitions(), shown))
    })
}

#[derive(Clone)]
struct Clean {
    text: String,
    cuts: Vec<(usize, usize)>,
}

impl Clean {
    fn new(src: &str, bare: bool, cell: bool) -> Clean {
        let mut c = Clean {
            text: String::with_capacity(src.len()),
            cuts: Vec::new(),
        };
        let mut quotes = usize::MAX;
        let mut at = 0;
        for line in src.split_inclusive('\n') {
            let mut keep = 0;
            if bare {
                let first = quotes == usize::MAX;
                let mut seen = 0;
                for (i, ch) in line.char_indices() {
                    match ch {
                        '>' if seen < quotes => (seen, keep) = (seen + 1, i + 1),
                        ' ' | '\t' => {}
                        _ => {
                            keep = if first { i } else { keep };
                            break;
                        }
                    }
                }
                if first {
                    quotes = seen;
                }
            }
            c.push(&line[keep..], at + keep);
            at += line.len();
        }
        if cell && c.text.contains("\\|") {
            let (text, cuts) = (std::mem::take(&mut c.text), std::mem::take(&mut c.cuts));
            debug_assert!(cuts.len() <= 1);
            let mut at = 0;
            for (i, _) in text.match_indices("\\|") {
                c.push(&text[at..i], at);
                at = i + 1;
            }
            c.push(&text[at..], at);
        }
        c
    }

    fn push(&mut self, piece: &str, at: usize) {
        self.cuts.push((self.text.len(), at));
        self.text.push_str(piece);
    }

    fn with_definitions(mut self) -> Clean {
        let mut defs = String::new();
        for (i, _) in self.text.match_indices('[') {
            let rest = &self.text[i + 1..];
            if let Some(n) = rest.find(['[', ']']).filter(|&n| n > 0)
                && rest[n..].starts_with(']')
                && !rest[..n].contains('\n')
            {
                defs.push_str(&format!("\n\n[{}]: x", &rest[..n]));
            }
        }
        self.text.push_str(&defs);
        self
    }

    fn source(&self, r: Range<usize>) -> Range<usize> {
        let at = |x: usize| {
            let k = self.cuts.partition_point(|c| c.0 <= x).saturating_sub(1);
            self.cuts.get(k).map_or(x, |&(from, to)| to + x - from)
        };
        at(r.start)..at(r.end.saturating_sub(1).max(r.start)) + usize::from(r.end > r.start)
    }
}

fn find(clean: &Clean, shown: &Inlines) -> Option<Vec<Range<usize>>> {
    let masked = crate::math::mask_relaxed(&clean.text);
    let plain = masked.as_deref().unwrap_or(&clean.text);
    let wrapped = crate::spaced::wrap(plain);
    let text = wrapped.as_deref().unwrap_or(plain);
    let extra: Vec<usize> = match &wrapped {
        Some(w) => w.match_indices(crate::spaced::MARK).map(|m| m.0).collect(),
        None => Vec::new(),
    };
    let unwrapped = |x: usize| x - 2 * extra.partition_point(|&p| p < x);
    std::panic::catch_unwind(|| {
        let arena = Arena::new();
        let root = comrak::parse_document(&arena, text, &crate::parse::options());
        root.descendants().find_map(|n| {
            let leaf = matches!(n.data().value, NodeValue::Paragraph | NodeValue::Heading(_));
            let (inl, _, marks) = leaf.then(|| inline::build_lines(n.children()))?;
            let same = pair(&inl, shown)?;
            let all = ranges(text, &inl, &marks)?;
            let mut out = Vec::new();
            for (mine, theirs) in same {
                let k = inl.text[..mine.start].chars().count();
                let own = inl.text[mine].chars().count();
                let n = shown.text[theirs].chars().count();
                if own == n {
                    out.extend(all[k..k + n].iter().cloned());
                } else {
                    let whole = all[k].start..all[k + own - 1].end;
                    out.extend(std::iter::repeat_n(whole, n));
                }
            }
            out.iter_mut().for_each(|r| {
                *r = clean.source(unwrapped(r.start)..unwrapped(r.end).max(unwrapped(r.start)));
            });
            Some(out)
        })
    })
    .ok()
    .flatten()
}

type Pair = (Range<usize>, Range<usize>);

fn pair(a: &Inlines, b: &Inlines) -> Option<Vec<Pair>> {
    let notes = |i: &Inlines| -> Vec<Range<usize>> {
        i.spans
            .iter()
            .filter(|s| {
                s.link
                    .and_then(|l| i.links.get(l as usize))
                    .is_some_and(|l| matches!(l.target, LinkTarget::Footnote(_)))
            })
            .map(|s| s.range.start as usize..s.range.end as usize)
            .collect()
    };
    let (na, nb) = (notes(a), notes(b));
    if na.len() != nb.len() {
        return None;
    }
    let (mut ia, mut ib, mut out) = (0, 0, Vec::new());
    for (ra, rb) in na.into_iter().zip(nb) {
        out.push((ia..ra.start, ib..rb.start));
        (ia, ib) = (ra.end, rb.end);
        out.push((ra, rb));
    }
    out.push((ia..a.text.len(), ib..b.text.len()));
    let same = out
        .iter()
        .step_by(2)
        .all(|(x, y)| a.text.get(x.clone()) == b.text.get(y.clone()));
    same.then_some(out)
}

fn ranges(text: &str, inl: &Inlines, marks: &[Mark]) -> Option<Vec<Range<usize>>> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(memchr::memchr_iter(b'\n', text.as_bytes()).map(|p| p + 1))
        .collect();
    let at = |line: u32, col: u32| {
        let p = starts.get(line as usize)? + col as usize;
        text.is_char_boundary(p).then_some(p)
    };
    let mut out = Vec::with_capacity(inl.text.len());
    for (j, m) in marks.iter().enumerate() {
        let end = marks.get(j + 1).map_or(inl.text.len(), |n| n.at as usize);
        let lit = inl.text.get(m.at as usize..end)?;
        if lit.is_empty() {
            continue;
        }
        let s = at(m.line, m.col)?;
        let e = at(m.end.0, m.end.1).filter(|&e| e >= s)?;
        let code = m.skip as usize;
        if code > 0 {
            let inner = s + code..e.saturating_sub(code).max(s + code);
            run(lit, text.get(inner.clone())?, inner.start, false, &mut out);
        } else if m.len > 0 {
            run(lit, &text[s..e], s, true, &mut out);
        } else if let Some(k) = text[s..e].rfind(lit).filter(|_| lit != "\n") {
            out.extend(lit.char_indices().map(|(i, c)| {
                let p = s + k + i;
                p..p + c.len_utf8()
            }));
        } else if let (Some((note, _)), Some(k)) = (lit.split_once(" > "), text[s..e].find('#')) {
            run(note, &text[s..s + k], s, false, &mut out);
            out.extend(std::iter::repeat_n(s + k..s + k + 1, 3));
            let rest = &lit[note.len() + 3..];
            run(rest, &text[s + k + 1..e], s + k + 1, false, &mut out);
        } else {
            out.extend(lit.chars().map(|_| s..e.max(s)));
        }
    }
    (out.len() == inl.text.chars().count()).then_some(out)
}

fn run(lit: &str, src: &str, base: usize, escapes: bool, out: &mut Vec<Range<usize>>) {
    let (l, s) = (lit.as_bytes(), src.as_bytes());
    let (mut li, mut si) = (0, 0);
    while li < lit.len() {
        let width = |i: usize| lit[i..].chars().next().map_or(1, char::len_utf8);
        let step = if !escapes || lit.len() == src.len() {
            let same = match (l.get(li), s.get(si)) {
                (Some(a), Some(b)) => {
                    a == b || (a.is_ascii_whitespace() && b.is_ascii_whitespace())
                }
                _ => false,
            };
            same.then(|| (li + width(li), si + width(li)))
        } else {
            match crate::parse::step(l, s, li, si) {
                Some((a, b)) if a == li + 1 && b == si + 1 => {
                    Some((li + width(li), si + width(li)))
                }
                r => r,
            }
        };
        match step {
            Some((a, b)) if lit.is_char_boundary(a) && src.is_char_boundary(b) => {
                let r = base + si..base + b;
                out.extend(lit[li..a].chars().map(|_| r.clone()));
                (li, si) = (a, b);
            }
            _ => match src[si..].chars().next() {
                Some(c) if src[si..].contains(&lit[li..li + width(li)]) => si += c.len_utf8(),
                _ => {
                    out.push(base + si..base + si);
                    li += width(li);
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(b: &Block) -> &Inlines {
        match &b.kind {
            BlockKind::Paragraph(i) | BlockKind::Heading { content: i, .. } => i,
            k => panic!("{k:?}"),
        }
    }

    fn check(note: &str, block: usize) -> Vec<(char, String)> {
        let doc = crate::parse(note);
        let b = &doc.blocks[block];
        let starts: Vec<usize> = std::iter::once(0)
            .chain(note.match_indices('\n').map(|m| m.0 + 1))
            .chain([note.len()])
            .collect();
        let end = starts[(b.lines.end as usize).min(starts.len() - 1)];
        let src = &note[starts[b.lines.start as usize]..end];
        let inl = text_of(b);
        let r = shown_sources(src, inl, false).unwrap_or_else(|| panic!("no map: {src:?} {inl:?}"));
        assert_eq!(r.len(), inl.text.chars().count(), "{src:?}");
        assert!(r.windows(2).all(|w| w[0].start <= w[1].start), "{r:?}");
        inl.text
            .chars()
            .zip(r.into_iter().map(|r| src[r].to_owned()))
            .collect()
    }

    fn plain_chars_map_to_themselves(note: &str, block: usize) {
        for (c, s) in check(note, block) {
            if c != '\u{FFFC}' && c != '\n' {
                assert_eq!(s, c.to_string(), "{note:?}");
            }
        }
    }

    #[test]
    fn every_shown_char_knows_its_source() {
        for (note, block) in [
            ("[a](a b) b", 0),
            ("see [x y](https://y.z/x) y z 🎉 ü", 0),
            ("**bo🎉ld** and `co de` *it* ~~s~~ ==h==", 0),
            ("# Head *it* 🎉", 0),
            ("- a\n\n    para [b](c d.md) d", 1),
            ("- a\n    - b [c](d) d\n      e d", 1),
            ("> q [a](b)\n> b ü", 0),
            ("> - x\n>     - y [a](b)\n>       b", 1),
            ("[a][ref] ref\n\n[ref]: http://x.y", 0),
            ("[[b c|c]] c", 0),
            ("[[Note]] e", 0),
            ("- [ ] task [a](b) b", 0),
            ("[my](a b.png) b [n](c d.png) d", 0),
            ("https://ex.org/a a <https://b.org> b", 0),
            ("a <b>b</b> c", 0),
            ("a\r\nb", 0),
        ] {
            plain_chars_map_to_themselves(note, block);
        }
    }

    #[test]
    fn a_hidden_url_does_not_take_the_text_after_the_link() {
        let src = "[a](b/c) b c";
        let inl = crate::parse(src);
        let r = shown_sources(src, text_of(&inl.blocks[0]), false).expect("map");
        assert_eq!(r, [1..2, 8..9, 9..10, 10..11, 11..12]);
    }

    #[test]
    fn objects_escapes_entities_and_footnotes_cover_their_whole_source() {
        let of = |note: &str| {
            check(note, 0)
                .into_iter()
                .map(|(_, s)| s)
                .collect::<Vec<_>>()
        };
        assert_eq!(of("a $x$ ü"), ["a", " ", "$x$", " ", "ü"]);
        assert_eq!(of("🎉 ![a](b.png) c")[2], "![a](b.png)");
        assert_eq!(of("a\\*b &amp; c")[1], "\\*");
        assert_eq!(of("a\\*b &amp; c")[4], "&amp;");
        assert_eq!(of(":tada: a")[0], ":tada:");
        let note = "y[^b] x[^a] z\n\n[^a]: one\n\n[^b]: two";
        assert_eq!(of(note).last().map(String::as_str), Some("z"));
        assert!(of(note).contains(&"[^a]".to_owned()));
        let head = of("[[Note#Part]] e");
        assert_eq!(head.concat(), "Note###Part e");
    }

    #[test]
    fn a_table_cell_keeps_its_escaped_pipes() {
        let note = "|h|\n|-|\n|`a\\|b` [[x\\|y]] y|";
        let doc = crate::parse(note);
        let BlockKind::Table { rows, .. } = &doc.blocks[0].kind else {
            panic!()
        };
        let src = "`a\\|b` [[x\\|y]] y";
        let r = shown_sources(src, &rows[0][0], true).expect("map");
        let got: String = r.into_iter().map(|r| &src[r]).collect();
        assert_eq!(got, "a|b y y");
    }

    #[test]
    fn no_map_when_the_text_is_not_from_that_source() {
        let doc = crate::parse("abc");
        assert_eq!(shown_sources("abd", text_of(&doc.blocks[0]), false), None);
        assert_eq!(shown_sources("", text_of(&doc.blocks[0]), false), None);
    }
}
