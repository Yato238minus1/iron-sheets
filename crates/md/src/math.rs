use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};

static LENIENT: AtomicBool = AtomicBool::new(false);

pub fn set_lenient(on: bool) {
    LENIENT.store(on, Ordering::Relaxed);
}

pub fn lenient() -> bool {
    LENIENT.load(Ordering::Relaxed)
}

pub(crate) const MASK: u8 = 0x01;

#[inline]
fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

#[inline]
fn is_blank(c: u8) -> bool {
    matches!(c, b' ' | b'\t')
}

#[inline]
fn is_wordy(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c >= 0x80
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineMath {
    pub end: usize,
    pub open_blank: Option<usize>,
    pub close_blank: Option<usize>,
}

impl InlineMath {
    pub fn is_relaxed(&self) -> bool {
        self.open_blank.is_some() || self.close_blank.is_some()
    }
}

fn has_blank_line(b: &[u8]) -> bool {
    for p in memchr::memchr_iter(b'\n', b) {
        let mut k = p + 1;
        while k < b.len() && is_blank(b[k]) {
            k += 1;
        }
        if k < b.len() && matches!(b[k], b'\n' | b'\r') {
            return true;
        }
    }
    false
}

pub fn inline_end(b: &[u8], i: usize, limit: usize) -> Option<InlineMath> {
    inline_end_with(b, i, limit, lenient())
}

fn inline_end_with(b: &[u8], i: usize, limit: usize, lenient: bool) -> Option<InlineMath> {
    let limit = limit.min(b.len());
    if i >= limit || b[i] != b'$' {
        return None;
    }
    let j = i + 1;
    if j >= limit || b[j] == b'$' {
        return None;
    }
    let mut k = j;
    let mut open_blank = None;
    if is_blank(b[j]) {
        open_blank = Some(j);
        while k < limit && is_blank(b[k]) {
            k += 1;
        }
    }
    if k >= limit || is_space(b[k]) || b[k] == b'$' {
        return None;
    }
    let digit_open = open_blank.is_none() && b[k].is_ascii_digit();

    let mut from = k + 1;
    loop {
        let q = from + memchr::memchr(b'$', &b[from..limit])?;
        if has_blank_line(&b[from..q]) {
            return None;
        }
        let prev = b[q - 1];
        if escaped(b, j, q) {
            from = q + 1;
            continue;
        }
        let next = b.get(q + 1).copied().filter(|_| q + 1 < limit);
        if next.is_some_and(|c| c.is_ascii_digit()) {
            return None;
        }
        let before_ws = is_space(prev);
        if open_blank.is_none() && !before_ws {
            return Some(InlineMath {
                end: q + 1,
                open_blank: None,
                close_blank: None,
            });
        }
        if before_ws {
            if !is_blank(prev) || digit_open {
                return None;
            }
            if next.is_some_and(|c| is_wordy(c) || c == b'$') {
                return None;
            }
            let mut a = q + 1;
            while a < limit && is_blank(b[a]) {
                a += 1;
            }
            if a < limit && b[a].is_ascii_digit() {
                return None;
            }
        }
        let mut ce = q;
        while ce > k && is_space(b[ce - 1]) {
            ce -= 1;
        }
        if !word_or_symbolic(&b[k..ce]) && !lenient {
            return None;
        }
        return Some(InlineMath {
            end: q + 1,
            open_blank,
            close_blank: before_ws.then_some(q - 1),
        });
    }
}

pub fn escaped(b: &[u8], from: usize, q: usize) -> bool {
    b[from..q].iter().rev().take_while(|&&c| c == b'\\').count() % 2 == 1
}

fn word_or_symbolic(content: &[u8]) -> bool {
    let mut spaced = false;
    for &c in content {
        if is_space(c) {
            spaced = true;
        } else if !is_wordy(c) {
            return true;
        }
    }
    !spaced
}

pub fn mask_relaxed(text: &str) -> Option<String> {
    let b = text.as_bytes();
    memchr::memchr(b'$', b)?;
    if !maybe_relaxed(b) {
        return None;
    }
    let mut positions: Vec<usize> = Vec::new();
    let mut i = 0usize;
    while let Some(p) = memchr::memchr3(b'$', b'`', b'\\', &b[i..]) {
        let q = i + p;
        match b[q] {
            b'\\' => i = q + 2,
            b'`' => {
                let run = b[q..].iter().take_while(|&&c| c == b'`').count();
                i = skip_code(b, q + run, run).unwrap_or(q + run);
            }
            _ => {
                let run = b[q..].iter().take_while(|&&c| c == b'$').count();
                if run >= 2 {
                    i = skip_display(b, q + run, run).map_or(q + run, |e| e.max(q + run));
                } else if b.get(q + 1) == Some(&b'`') {
                    i = memchr::memmem::find(&b[q + 2..], b"`$").map_or(q + 1, |e| q + 2 + e + 2);
                } else if let Some(m) = inline_end(b, q, b.len()) {
                    positions.extend(m.open_blank);
                    positions.extend(m.close_blank);
                    i = m.end;
                } else {
                    i = q + 1;
                }
            }
        }
        if i >= b.len() {
            break;
        }
    }
    if positions.is_empty() {
        return None;
    }
    let mut out = b.to_vec();
    for p in positions {
        out[p] = MASK;
    }
    String::from_utf8(out).ok()
}

fn maybe_relaxed(b: &[u8]) -> bool {
    let mut i = 0usize;
    while let Some(p) = b.get(i..).and_then(|r| memchr::memchr2(b'$', b'\\', r)) {
        let q = i + p;
        if b[q] == b'\\' {
            i = q + 2;
            continue;
        }
        if b.get(q + 1) == Some(&b'$') {
            i = q + b[q..].iter().take_while(|&&c| c == b'$').count();
            continue;
        }
        match inline_end(b, q, b.len()) {
            Some(m) if m.is_relaxed() => return true,
            Some(m) => i = m.end,
            None => i = q + 1,
        }
    }
    false
}

fn skip_code(b: &[u8], from: usize, run: usize) -> Option<usize> {
    let mut k = from;
    while let Some(p) = memchr::memchr(b'`', &b[k..]) {
        let s = k + p;
        let n = b[s..].iter().take_while(|&&c| c == b'`').count();
        if n == run {
            return Some(s + n);
        }
        k = s + n;
    }
    None
}

fn skip_display(b: &[u8], from: usize, run: usize) -> Option<usize> {
    if run != 2 {
        return None;
    }
    let (mut k, mut checked) = (from, from);
    while let Some(p) = memchr::memchr(b'$', &b[k..]) {
        let s = k + p;
        if escaped(b, from, s) {
            k = s + 1;
            continue;
        }
        let n = b[s..].iter().take_while(|&&c| c == b'$').count();
        if has_blank_line(&b[checked..s]) {
            return None;
        }
        checked = s + n;
        if n >= 2 {
            return Some(s + 2);
        }
        k = s + n;
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DisplayBlock {
    pub lines: std::ops::Range<u32>,
    pub bytes: std::ops::Range<usize>,
    pub indent: usize,
    pub source: String,
}

pub(crate) fn display_blocks(text: &str) -> Vec<DisplayBlock> {
    let mut out = Vec::new();
    if memchr::memmem::find(text.as_bytes(), b"$$").is_none() {
        return out;
    }
    let mut fence: Option<(u8, usize, usize)> = None;
    let mut open: Option<(u32, usize, usize, usize)> = None;
    let mut ls = 0usize;
    for (n, raw) in text.split('\n').enumerate() {
        let (start, n) = (ls, n as u32);
        ls += raw.len() + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some((line0, s, indent, from)) = open {
            if let Some(p) = memchr::memmem::find(line.as_bytes(), b"$$") {
                open = None;
                if line[p + 2..].trim().is_empty() {
                    let lines: Vec<&str> = text[from..start + p]
                        .split('\n')
                        .map(str::trim_end)
                        .filter(|l| !l.trim().is_empty())
                        .collect();
                    out.push(DisplayBlock {
                        lines: line0..n + 1,
                        bytes: s..start + line.len(),
                        indent,
                        source: lines.join("\n").trim().to_owned(),
                    });
                }
            }
            continue;
        }
        let t = line.trim_start();
        let indent = line.len() - t.len();
        let run = |c: u8| t.bytes().take_while(|&b| b == c).count();
        if fence.is_some_and(|f| !t.is_empty() && columns(&line[..indent]) < f.2) {
            fence = None;
        }
        if let Some((c, len, _)) = fence {
            if run(c) >= len && t[run(c)..].trim().is_empty() {
                fence = None;
            }
        } else if let Some((c, len, at)) = fence_open(t) {
            let content = if at == 0 {
                0
            } else {
                columns(&line[..indent + at])
            };
            fence = Some((c, len, content));
        } else if t.starts_with("$$") && !t[2..].contains("$$") {
            open = Some((n, start, indent, start + indent + 2));
        }
    }
    out
}

fn columns(s: &str) -> usize {
    s.bytes()
        .fold(0, |n, b| if b == b'\t' { n / 4 * 4 + 4 } else { n + 1 })
}

fn fence_open(line: &str) -> Option<(u8, usize, usize)> {
    let mut t = line;
    loop {
        let digits = t.bytes().take_while(u8::is_ascii_digit).count();
        let marker = match t.as_bytes().get(digits)? {
            b'-' | b'*' | b'+' if digits == 0 => 1,
            b'.' | b')' if (1..10).contains(&digits) => digits + 1,
            _ => break,
        };
        let rest = &t[marker..];
        if !rest.starts_with([' ', '\t']) {
            break;
        }
        t = rest.trim_start();
    }
    let c = *t.as_bytes().first().filter(|c| b"`~".contains(c))?;
    let len = t.bytes().take_while(|&b| b == c).count();
    (len >= 3 && (c == b'~' || !t[len..].contains('`'))).then_some((c, len, line.len() - t.len()))
}

pub(crate) fn unmask(s: &str) -> Cow<'_, str> {
    if let Some(s) = crate::spaced::unwrap(s) {
        return Cow::Owned(s.replace(MASK as char, " "));
    }
    if memchr::memchr(MASK, s.as_bytes()).is_some() {
        Cow::Owned(s.replace(MASK as char, " "))
    } else {
        Cow::Borrowed(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(s: &str) -> Option<&str> {
        let b = s.as_bytes();
        let q = memchr::memchr(b'$', b)?;
        inline_end(b, q, b.len()).map(|m| &s[q..m.end])
    }

    fn masked(s: &str) -> String {
        mask_relaxed(s)
            .unwrap_or_else(|| s.to_owned())
            .replace(MASK as char, "_")
    }

    #[test]
    fn a_fence_opened_on_a_list_marker_line_hides_its_dollars() {
        let found =
            |s: &str| -> Vec<String> { display_blocks(s).into_iter().map(|b| b.source).collect() };
        let after = "\n\n$$\nx\n$$\n";
        for open in ["- ```sh", "1. ~~~", "* - ```"] {
            let s = format!(
                "{open}\n    $$\n    echo\n    {}{after}",
                open[open.len() - 3..].replace("`sh", "```")
            );
            assert_eq!(found(&s), ["x"], "{s:?}");
        }
        assert_eq!(found("- ```a``` b\n$$\nw\n$$\n"), ["w"], "inline code");
        assert_eq!(found("- item\n  $$\n  y\n  $$\n"), ["y"]);
        assert_eq!(
            found("-```\n$$\nz\n$$\n"),
            ["z"],
            "no marker without a blank"
        );
    }

    #[test]
    fn an_unclosed_fence_on_a_list_line_ends_with_its_item() {
        let found =
            |s: &str| -> Vec<String> { display_blocks(s).into_iter().map(|b| b.source).collect() };
        for s in [
            "- ```sh\n  $$\n\n  echo\nback\n\n$$\nx\n$$\n",
            "- ```sh\n  echo\n$$\nx\n$$\n",
            "10. ~~~\n    $$\n- next\n\n$$\nx\n$$\n",
        ] {
            assert_eq!(found(s), ["x"], "{s:?}");
        }
        assert_eq!(
            found("-\t```\n\t$$\n\ta\n\t$$\n\t```\n$$\nx\n$$\n"),
            ["x"],
            "a tab reaches the content"
        );
        assert!(found("```\n$$\nx\n$$\n").is_empty(), "a plain one runs on");
    }

    #[test]
    fn strict_cases_are_left_to_comrak() {
        assert_eq!(first("a $x+y$ b"), Some("$x+y$"));
        assert!(mask_relaxed("a $x+y$ b").is_none());
        assert!(!inline_end(b"$x$", 0, 3).unwrap().is_relaxed());
    }

    #[test]
    fn space_before_closing() {
        assert_eq!(masked("a $x + y $ b"), "a $x + y_$ b");
        assert_eq!(masked("$x + y $."), "$x + y_$.");
        assert_eq!(masked("$x\t$"), "$x_$");
    }

    #[test]
    fn spaces_on_both_sides() {
        assert_eq!(masked("so $ x + y $ done"), "so $_x + y_$ done");
        assert_eq!(masked("$ x $"), "$_x_$");
        assert_eq!(masked("$  x$"), "$_ x$");
    }

    #[test]
    fn space_after_opening_only() {
        assert_eq!(masked("$ x+y$"), "$_x+y$");
    }

    #[test]
    fn currency_stays_text() {
        for s in [
            "costs $5 and $10",
            "$5 – $10",
            "$ 5",
            "a lone $",
            "$",
            "$ 5 and $ 10",
            "$5 and $ later",
            "pay $ 5 or $6",
        ] {
            assert!(mask_relaxed(s).is_none(), "{s:?}");
            assert!(
                first(s).is_none() || !first(s).unwrap().contains(' ') || s == "$5 – $10",
                "{s:?}"
            );
        }
        assert!(first("costs $5 and $10").is_none());
        assert!(first("$ 5").is_none());
    }

    #[test]
    fn shell_variables_stay_text() {
        assert!(mask_relaxed("echo $HOME and $PATH").is_none());
        assert!(mask_relaxed("$PATH are $ important").is_none());
        assert!(mask_relaxed("use $a and $b").is_none());
    }

    #[test]
    fn newline_next_to_delimiters() {
        assert!(mask_relaxed("$\nx$").is_none());
        assert!(mask_relaxed("$ \nx$").is_none());
        assert!(mask_relaxed("$x +\n$").is_none());
        assert_eq!(masked("$x +\ny $"), "$x +\ny_$");
        assert!(mask_relaxed("$x +\n\ny $").is_none());
    }

    #[test]
    fn escaped_dollar() {
        assert!(mask_relaxed("\\$x + y \\$").is_none());
        assert_eq!(masked("$a \\$ b $"), "$a \\$ b_$");
    }

    #[test]
    fn code_is_skipped() {
        assert!(mask_relaxed("`$x + y $`").is_none());
        assert!(mask_relaxed("```\n$x + y $\n```\n").is_none());
        assert!(mask_relaxed("``a ` $x + y $``").is_none());
        assert_eq!(masked("`c` $x + y $"), "`c` $x + y_$");
    }

    #[test]
    fn display_is_not_touched() {
        assert!(mask_relaxed("$$ x + y $$").is_none());
        assert!(mask_relaxed("$$\nx + y\n$$\n").is_none());
        assert!(mask_relaxed("$$ a $ b $ c $$").is_none());
    }

    #[test]
    fn word_only_content() {
        assert_eq!(masked("$ n $"), "$_n_$");
        assert!(mask_relaxed("$a b $").is_none());
        assert_eq!(masked("$a_b $"), "$a_b_$");
    }

    #[test]
    fn several_formulas_and_text_after() {
        assert_eq!(
            masked("$a + b $ and $ c + d $ end"),
            "$a + b_$ and $_c + d_$ end"
        );
        assert_eq!(masked("$5 and $ x + y $"), "$5 and $_x + y_$");
    }

    #[test]
    fn closer_followed_by_digit_or_letter() {
        assert!(mask_relaxed("$x + y $5").is_none());
        assert!(mask_relaxed("$x + y $z").is_none());
        assert!(mask_relaxed("$x + y $ 5").is_none());
    }

    #[test]
    fn lenient_rule_pairs_plain_word_formulas() {
        let s = r"$NN dot $ test $\mathbb{R}$";
        let b = s.as_bytes();
        let third = s.rfind("$\\").unwrap();
        assert_eq!(inline_end_with(b, 0, b.len(), false), None);
        let second = s.find(" $ ").unwrap() + 1;
        assert_eq!(
            inline_end_with(b, second, b.len(), false).map(|m| m.end),
            Some(third + 1)
        );
        assert_eq!(
            inline_end_with(b, 0, b.len(), true).map(|m| m.end),
            Some(second + 1)
        );
        assert_eq!(
            inline_end_with(b, third, b.len(), true).map(|m| m.end),
            Some(s.len())
        );
        for t in ["$5 and $ more", "$HOME and $PATH"] {
            assert_eq!(inline_end_with(t.as_bytes(), 0, t.len(), true), None, "{t}");
        }
    }

    #[test]
    fn unmask_roundtrip() {
        let m = mask_relaxed("$ x + y $ é").unwrap();
        assert_eq!(unmask(&m), "$ x + y $ é");
        assert!(matches!(unmask("plain"), Cow::Borrowed(_)));
    }

    #[test]
    fn linear_on_pathological_input() {
        let fast = |s: &str| {
            (0..5).any(|_| {
                let t = std::time::Instant::now();
                std::hint::black_box(mask_relaxed(s));
                t.elapsed().as_millis() < 500
            })
        };
        let s = "$ a ".repeat(200_000);
        assert!(fast(&s), "over 500 ms in every attempt");
        let s = "$x ".repeat(200_000);
        assert!(fast(&s), "over 500 ms in every attempt");
    }
}
