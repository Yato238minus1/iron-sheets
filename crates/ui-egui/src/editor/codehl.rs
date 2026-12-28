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
        if tok != Tok::CodeFence || !text[start..].starts_with(['`', '~']) {
            continue;
        }
        let body_start = at;
        while i < toks.len() && matches!(toks[i].1, Tok::CodeBlock | Tok::QuoteMark) {
            at += toks[i].0 as usize;
            i += 1;
        }
        let mut body_end = at;
        let closed = i < toks.len() && toks[i].1 == Tok::CodeFence;
        if closed {
            body_end = line_start(text, at).max(body_start);
            at += toks[i].0 as usize;
            i += 1;
        }
        if !closed && i < toks.len() {
            continue;
        }
        let ls = line_start(text, start);
        fenced(
            text,
            ls..body_start,
            body_start..body_end,
            &mut get,
            &mut out,
        );
    }
    out
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |p| p + 1)
}

fn fenced(
    text: &str,
    opener: Range<usize>,
    body: Range<usize>,
    get: impl FnOnce(&str, &str) -> CodeHl,
    out: &mut Vec<(usize, usize, Option<CodeClass>)>,
) {
    let Some((fence, info)) = iron_sheets_md::highlight::fence_info(&text[opener.clone()]) else {
        return;
    };
    let hl = |b: &str| {
        if info.is_empty() {
            CodeHl::Plain
        } else {
            super::highlight::math_fence(info, b).unwrap_or_else(|| get(info, b))
        }
    };
    let prefix = &text[opener.start..opener.start + fence];
    if prefix.is_empty() {
        let b = &text[body.clone()];
        let b = b.strip_suffix('\n').unwrap_or(b);
        if !b.is_empty() {
            tile(body.start, b, &hl(b), out);
        }
        return;
    }
    let quotes = prefix.matches('>').count();
    let tail = prefix.len() - prefix.rfind('>').map_or(0, |p| p + 1);
    let mut stripped = String::new();
    let mut map = Vec::new();
    let mut at = body.start;
    for line in text[body].split_inclusive('\n') {
        let cut = strip_len(line.as_bytes(), quotes, tail);
        map.push((stripped.len(), at + cut));
        stripped.push_str(&line[cut..]);
        at += line.len();
    }
    let b = stripped.strip_suffix('\n').unwrap_or(&stripped);
    if b.is_empty() {
        return;
    }
    let mut rel = Vec::new();
    tile(0, b, &hl(b), &mut rel);
    for (mut a, b, class) in rel {
        while a < b {
            let k = map.partition_point(|m| m.0 <= a) - 1;
            let e = b.min(map.get(k + 1).map_or(b, |m| m.0));
            out.push((map[k].1 + a - map[k].0, map[k].1 + e - map[k].0, class));
            a = e;
        }
    }
}

fn strip_len(line: &[u8], quotes: usize, tail: usize) -> usize {
    let ws = |c: &&u8| matches!(c, b' ' | b'\t');
    let mut i = 0;
    for _ in 0..quotes {
        let j = i + line[i..].iter().take_while(ws).count();
        if line.get(j) != Some(&b'>') {
            break;
        }
        i = j + 1;
    }
    i + line[i..].iter().take(tail).take_while(ws).count()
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
    let mut out = Vec::new();
    fenced(text, opener, body, get, &mut out);
    out
}

const CHUNK_LINES: usize = 300;
const CHUNK_BYTES: usize = 32 * 1024;

const SPANNING: [(&str, &str); 5] = [
    ("/*", "*/"),
    ("\"\"\"", "\"\"\""),
    ("'''", "'''"),
    ("<!--", "-->"),
    ("`", "`"),
];

fn open_after(line: &str, mut open: Option<&'static str>) -> Option<&'static str> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let found = match open {
            Some(close) if c == close.as_bytes()[0] => b[i..]
                .starts_with(close.as_bytes())
                .then_some((close, None)),
            None if matches!(c, b'/' | b'"' | b'\'' | b'<' | b'`') => SPANNING
                .iter()
                .find(|(o, _)| b[i..].starts_with(o.as_bytes()))
                .map(|&(o, close)| (o, Some(close))),
            _ => None,
        };
        if let Some((mark, next)) = found {
            open = next;
            i += mark.len();
        } else {
            i += 1;
        }
    }
    open
}

pub fn chunk_starts(text: &str) -> Vec<usize> {
    let mut open = None;
    let mut out = vec![0];
    let (mut at, mut lines, mut bytes, mut prev_blank) = (0usize, 0usize, 0usize, false);
    for line in text.split_inclusive('\n') {
        let blank = line.trim().is_empty();
        let top = !blank && !line.starts_with(|c: char| c.is_whitespace() || ")]}".contains(c));
        if lines > 0
            && ((prev_blank && top && open.is_none())
                || lines >= CHUNK_LINES
                || bytes >= CHUNK_BYTES)
        {
            out.push(at);
            (lines, bytes) = (0, 0);
            open = None;
        }
        open = open_after(line, open);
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
    fn a_comment_or_string_with_blank_lines_stays_in_one_chunk() {
        fn starts(t: &str) -> Vec<&str> {
            let s = chunk_starts(t).into_iter();
            s.map(|s| t[s..].lines().next().unwrap_or("")).collect()
        }
        let c = "a();\n\n/* ü\n\nstill\n\nend */ b('`');\n\nfn c() {}\n";
        assert_eq!(starts(c), ["a();", "/* ü"]);
        let c = "x = \"\"\"eins\n\nzwei /*\n\"\"\"\n\ny = '''a''' + '''\n\nb'''\n\nz = 1\n";
        assert_eq!(starts(c), ["x = \"\"\"eins", "y = '''a''' + '''", "z = 1"]);
        let c = "`a` + `\n\nb` + `🎉`\n\nc\n\n<!-- é\n\nd --> <\n\ne\n";
        assert_eq!(starts(c), ["`a` + `", "c", "<!-- é", "e"]);
        let many = format!("/* open\n{}", "\nline\n".repeat(400));
        assert!(chunk_starts(&many).len() > 1, "never one endless chunk");
        let stray = format!("g(\"src/*.rs\");\n{}", "\nitem();\n".repeat(300));
        assert_eq!(
            chunk_starts(&stray).len(),
            1 + 151,
            "an opener that never closes costs one forced cut"
        );
    }

    #[test]
    fn code_files_split_into_chunks_at_top_level_items() {
        let t = "use a;\n\nfn b() {\n\n    x\n}\n\n// c\nfn d() {}\n";
        let s = chunk_starts(t);
        let parts: Vec<&str> = s.iter().map(|&a| &t[chunk_at(&s, t.len(), a)]).collect();
        assert_eq!(
            parts,
            [
                "use a;\n\n",
                "fn b() {\n\n    x\n}\n\n",
                "// c\nfn d() {}\n"
            ]
        );
        assert_eq!(chunk_at(&s, t.len(), t.find('x').unwrap()), s[1]..s[2]);
        assert_eq!(chunk_at(&s, t.len(), t.len()), s[2]..t.len());
        let long = "a\n".repeat(CHUNK_LINES * 2 + 1);
        assert_eq!(chunk_starts(&long), [0, CHUNK_LINES * 2, CHUNK_LINES * 4]);
        assert_eq!(chunk_starts(""), [0]);
        let edited = t.replace('x', "x + 1");
        let e = chunk_starts(&edited);
        assert_eq!(
            &edited[e[2]..],
            &t[s[2]..],
            "an edit keeps the other chunks"
        );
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
        let t = "```rs\n```\n";
        assert!(spans(t, &toks(t), kw_first_word).is_empty(), "{t:?}");
    }

    #[test]
    fn fences_in_lists_and_quotes_highlight_without_their_prefix() {
        for t in [
            "> ```rs\n> let a\n>   b c\n> ```\n",
            "- x\n  ```rs\n  let a\n    b c\n  ```\n",
            "* x\n   * y\n     ```rs\n     let a\n       b c\n     ```\n",
            "> [!note]\n> - x\n>   ```rs\n>   let a\n>     b c\n>   ```\n",
        ] {
            let mut seen = Vec::new();
            let sp = spans(t, &toks(t), |_, b| {
                seen.push(b.to_string());
                kw_first_word("rs", b)
            });
            assert_eq!(seen, ["let a\n  b c"], "{t:?}");
            assert_eq!(texts(t, &sp), ["let", " ", "a\n", "  b c"], "{t:?}");
            let op = t.find("```rs").unwrap();
            let ls = t[..op].rfind('\n').map_or(0, |p| p + 1);
            let body = t.find("let").unwrap();
            let end = t.rfind("```").unwrap();
            let end = t[..end].rfind('\n').unwrap() + 1;
            let bs = block_spans(t, ls..body, body..end, |_, b| kw_first_word("rs", b));
            assert_eq!(bs, sp, "{t:?}");
        }
    }

    #[test]
    fn indented_closing_fence_is_not_an_opener() {
        let t = "  ```rs\n  x\n  ```\n```rs\nfn a\n```\n";
        assert_eq!(
            texts(t, &spans(t, &toks(t), kw_first_word)),
            ["x", "fn", " ", "a"]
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
