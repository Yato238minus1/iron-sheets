use iron_sheets_app_core::services::{CodeClass, CodeHl};
use iron_sheets_md::highlight::Tok;
use std::ops::Range;

pub fn spans(
    text: &str,
    toks: &[(u32, Tok)],
    mut get: impl FnMut(&str, &str) -> CodeHl,
) -> Vec<(usize, usize, Option<CodeClass>)> {
    let mut out = Vec::new();
    let (mut at, mut i) = (0usize, 0usize);
    while i < toks.len() {
        let (start, tok) = (at, toks[i].1);
        at += toks[i].0 as usize;
        i += 1;
        if tok != Tok::CodeFence
            || (start > 0 && text.as_bytes()[start - 1] != b'\n')
            || !text[start..].starts_with(['`', '~'])
        {
            continue;
        }
        let info = text[start..at].trim_start_matches(['`', '~']).trim();
        let body_start = at;
        while i < toks.len() && toks[i].1 == Tok::CodeBlock {
            at += toks[i].0 as usize;
            i += 1;
        }
        let body = &text[body_start..at];
        let closed = i < toks.len() && toks[i].1 == Tok::CodeFence;
        if closed {
            at += toks[i].0 as usize;
            i += 1;
        }
        if !closed && i < toks.len() {
            continue;
        }
        let body = body.strip_suffix('\n').unwrap_or(body);
        if body.is_empty() {
            continue;
        }
        tile(
            body_start,
            body,
            &if info.is_empty() {
                CodeHl::Plain
            } else {
                super::highlight::math_fence(info, body).unwrap_or_else(|| get(info, body))
            },
            &mut out,
        );
    }
    out
}

fn tile(
    body_start: usize,
    body: &str,
    runs: &CodeHl,
    out: &mut Vec<(usize, usize, Option<CodeClass>)>,
) {
    let runs = match runs {
        CodeHl::Runs(r) | CodeHl::Pending(Some(r)) => &r[..],
        _ => &[],
    };
    let mut pos = 0;
    for r in runs {
        let (a, b) = (r.start as usize, (r.end as usize).min(body.len()));
        if a >= pos && a < b && body.is_char_boundary(a) && body.is_char_boundary(b) {
            if a > pos {
                out.push((body_start + pos, body_start + a, None));
            }
            out.push((body_start + a, body_start + b, Some(r.class)));
            pos = b;
        }
    }
    if pos < body.len() {
        out.push((body_start + pos, body_start + body.len(), None));
    }
}

pub fn block_spans(
    text: &str,
    opener: Range<usize>,
    body: Range<usize>,
    get: impl FnOnce(&str, &str) -> CodeHl,
) -> Vec<(usize, usize, Option<CodeClass>)> {
    let info = text[opener].trim_start_matches(['`', '~']).trim();
    let b = &text[body.clone()];
    let b = b.strip_suffix('\n').unwrap_or(b);
    let mut out = Vec::new();
    if !b.is_empty() {
        tile(
            body.start,
            b,
            &if info.is_empty() {
                CodeHl::Plain
            } else {
                super::highlight::math_fence(info, b).unwrap_or_else(|| get(info, b))
            },
            &mut out,
        );
    }
    out
}

const CHUNK_LINES: usize = 300;
const CHUNK_BYTES: usize = 32 * 1024;

pub fn chunk_starts(text: &str) -> Vec<usize> {
    let mut out = vec![0];
    let (mut at, mut lines, mut bytes, mut prev_blank) = (0usize, 0usize, 0usize, false);
    for line in text.split_inclusive('\n') {
        let blank = line.trim().is_empty();
        let top = !blank && !line.starts_with(|c: char| c.is_whitespace() || ")]}".contains(c));
        if lines > 0 && ((prev_blank && top) || lines >= CHUNK_LINES || bytes >= CHUNK_BYTES) {
            out.push(at);
            (lines, bytes) = (0, 0);
        }
        lines += 1;
        bytes += line.len();
        prev_blank = blank;
        at += line.len();
    }
    out
}

pub fn chunk_at(starts: &[usize], len: usize, at: usize) -> Range<usize> {
    let i = starts.partition_point(|&s| s <= at).saturating_sub(1);
    starts.get(i).copied().unwrap_or(0)..starts.get(i + 1).copied().unwrap_or(len)
}

pub fn file_spans(
    text: &str,
    chunk: Range<usize>,
    get: impl FnOnce(&str) -> CodeHl,
) -> Vec<(usize, usize, Option<CodeClass>)> {
    let body = &text[chunk.clone()];
    let mut out = Vec::new();
    if !body.trim().is_empty() {
        tile(chunk.start, body, &get(body), &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_app_core::services::CodeRun;
    use iron_sheets_md::highlight::IncrementalHighlighter;

    fn toks(text: &str) -> Vec<(u32, Tok)> {
        let mut h = IncrementalHighlighter::new();
        h.update(text);
        h.tokens().to_vec()
    }

    fn kw_first_word(_lang: &str, body: &str) -> CodeHl {
        let end = body.find(' ').unwrap_or(body.len()) as u32;
        CodeHl::Runs(
            vec![
                CodeRun {
                    start: 0,
                    end,
                    class: CodeClass::Kw,
                },
                CodeRun {
                    start: end + 1,
                    end: body.len() as u32,
                    class: CodeClass::Str,
                },
            ]
            .into(),
        )
    }

    fn texts<'a>(text: &'a str, sp: &[(usize, usize, Option<CodeClass>)]) -> Vec<&'a str> {
        sp.iter().map(|&(a, b, _)| &text[a..b]).collect()
    }

    #[test]
    fn code_files_split_into_chunks_at_top_level_items() {
        let t = "use a;\n\nfn b() {\n\n    x\n}\n\n// c\nfn d() {}\n";
        let s = chunk_starts(t);
        let parts: Vec<&str> = s
            .iter()
            .map(|&a| &t[chunk_at(&s, t.len(), a)])
            .collect();
        assert_eq!(parts, ["use a;\n\n", "fn b() {\n\n    x\n}\n\n", "// c\nfn d() {}\n"]);
        assert_eq!(chunk_at(&s, t.len(), t.find('x').unwrap()), s[1]..s[2]);
        assert_eq!(chunk_at(&s, t.len(), t.len()), s[2]..t.len());
        let long = "a\n".repeat(CHUNK_LINES * 2 + 1);
        assert_eq!(chunk_starts(&long), [0, CHUNK_LINES * 2, CHUNK_LINES * 4]);
        assert_eq!(chunk_starts(""), [0]);
        let edited = t.replace("x", "x + 1");
        let e = chunk_starts(&edited);
        assert_eq!(&edited[e[2]..], &t[s[2]..], "an edit keeps the other chunks");
    }

    #[test]
    fn file_spans_are_absolute_and_tile_the_chunk() {
        let t = "zz\nfn a\n";
        let sp = file_spans(t, 3..t.len(), |b| kw_first_word("rs", b));
        assert_eq!(texts(t, &sp), ["fn", " ", "a\n"]);
        assert!(file_spans(t, 0..0, |_| unreachable!()).is_empty());
    }

    #[test]
    fn spans_lie_inside_the_fence_body() {
        let t = "# h\n\n```rs\nfn é 1\n```\n\nfn x y\n";
        let sp = spans(t, &toks(t), kw_first_word);
        assert_eq!(texts(t, &sp), ["fn", " ", "é 1"]);
        assert_eq!(sp[1].2, None);
    }

    #[test]
    fn crlf_and_unclosed_and_unusable_fences() {
        let t = "```rs\r\nlet a\r\nb\r\n```\r\n";
        assert_eq!(
            texts(t, &spans(t, &toks(t), kw_first_word)),
            ["let", " ", "a\r\nb\r"]
        );
        let t = "```rs\nlet a";
        assert_eq!(
            texts(t, &spans(t, &toks(t), kw_first_word)),
            ["let", " ", "a"]
        );
        for t in [
            "> ```rs\n> let a\n> ```\n",
            "- x\n  ```rs\n  let a\n  ```\n",
            "```rs\n```\n",
        ] {
            assert!(spans(t, &toks(t), kw_first_word).is_empty(), "{t:?}");
        }
    }

    #[test]
    fn indented_closing_fence_is_not_an_opener() {
        let t = "  ```rs\n  x\n  ```\n```rs\nfn a\n```\n";
        assert_eq!(
            texts(t, &spans(t, &toks(t), kw_first_word)),
            ["fn", " ", "a"]
        );
    }

    #[test]
    fn pending_uses_previous_runs_and_plain_none() {
        let t = "```rs\nab cd\n```\n";
        let runs: std::sync::Arc<[CodeRun]> = vec![CodeRun {
            start: 0,
            end: 2,
            class: CodeClass::Num,
        }]
        .into();
        assert_eq!(
            spans(t, &toks(t), |_, _| CodeHl::Pending(Some(runs.clone()))).len(),
            2
        );
        for hl in [CodeHl::Pending(None), CodeHl::Plain] {
            assert_eq!(spans(t, &toks(t), |_, _| hl.clone()), [(6, 11, None)]);
        }
    }
}
