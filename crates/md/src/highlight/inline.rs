use super::html::{entity, tag_end};
use super::{Hl, SPECIAL, State, Tok, combine, is_alnum_or_high, is_ws};

struct Memo {
    code: [usize; 64],
    emphasis: [bool; 10],
    gt: usize,
}

impl Hl<'_, '_> {
    fn match_bracket(&self, i: usize, e: usize) -> Option<usize> {
        let b = self.b;
        let limit = (i + 512).min(e);
        let mut depth = 0usize;
        let mut k = i;
        while k < limit {
            match b[k] {
                b'\\' => k += 1,
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(k);
                    }
                }
                _ => {}
            }
            k += 1;
        }
        None
    }

    fn match_paren(&self, i: usize, e: usize) -> Option<usize> {
        let b = self.b;
        let limit = (i + 1024).min(e);
        let mut depth = 0usize;
        let mut k = i;
        while k < limit {
            match b[k] {
                b'\\' => k += 1,
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(k);
                    }
                }
                b' ' | b'\t' if depth == 1 => {
                    if let Some(rel) = memchr::memchr(b')', &b[k..limit]) {
                        let inner = &b[k..k + rel];
                        if inner.iter().filter(|&&c| c == b'(').count() == 0 {
                            return Some(k + rel);
                        }
                    }
                    return None;
                }
                _ => {}
            }
            k += 1;
        }
        None
    }

    fn find_closer(
        &self,
        c: u8,
        n: usize,
        from: usize,
        e: usize,
        underscore: bool,
        code: &mut [usize; 64],
    ) -> Option<usize> {
        let b = self.b;
        let mut k = from;
        while let Some(p) = memchr::memchr3(c, b'`', b'$', &b[k..e]) {
            let q = k + p;
            if b[q] == b'$' {
                let escaped = crate::math::escaped(b, from, q);
                let math = (!escaped).then(|| crate::math::inline_end(b, q, e));
                k = math.flatten().map_or(q + 1, |m| m.end);
                continue;
            }
            let mut m = 1;
            while q + m < e && b[q + m] == b[q] {
                m += 1;
            }
            if b[q] == b'`' {
                k = self.code_closer(q + m, m, e, code).map_or(q + m, |r| r + m);
                continue;
            }
            let prev = b[q - 1];
            let ok = m == n
                && !is_ws(prev)
                && prev != b'\\'
                && (!underscore || q + m >= e || !is_alnum_or_high(b[q + m]));
            if ok {
                return Some(q);
            }
            k = q + m;
        }
        None
    }

    fn code_closer(
        &self,
        from: usize,
        n: usize,
        e: usize,
        fail: &mut [usize; 64],
    ) -> Option<usize> {
        if n >= 64 || (fail[n] != 0 && from >= fail[n]) {
            return None;
        }
        let b = self.b;
        let mut k = from;
        while let Some(p) = memchr::memchr(b'`', &b[k..e]) {
            let q = k + p;
            let mut m = 1;
            while q + m < e && b[q + m] == b'`' {
                m += 1;
            }
            if m == n {
                return Some(q);
            }
            k = q + m;
        }
        fail[n] = from;
        None
    }

    pub(super) fn inline(&mut self, s: usize, e: usize, base: Tok, depth: u8) {
        let b = self.b;
        let mut i = s;
        let mut memo = Memo {
            code: [0; 64],
            emphasis: [false; 10],
            gt: 0,
        };
        while i < e {
            while i < e && !SPECIAL[b[i] as usize] {
                i += 1;
            }
            if i >= e {
                break;
            }
            i = match b[i] {
                b'\\' => self.escape(i, e, base),
                b'`' => self.code_span(i, e, base, &mut memo.code),
                b'*' | b'_' | b'~' | b'=' => self.emphasis(i, s, e, base, depth, &mut memo),
                b'[' => self.bracket(i, e, base),
                b'!' => self.image(i, e, base),
                b'<' => self.angle(i, e, base, &mut memo.gt),
                b'$' => self.math(i, e, base),
                b'#' => self.tag(i, s, e, base),
                b'%' => self.percent_comment(i, e, base),
                b'h' => self.bare_url(i, s, e, base),
                b'&' => match entity(b, i, e) {
                    Some(end) => {
                        self.emit(i, base);
                        self.emit(end, Tok::HtmlEntity);
                        end
                    }
                    None => i + 1,
                },
                b'|' => {
                    if self.in_table {
                        self.emit(i, base);
                        self.emit(i + 1, Tok::TableSep);
                    }
                    i + 1
                }
                _ => i + 1,
            };
        }
        self.emit(e, base);
    }

    fn escape(&mut self, i: usize, e: usize, base: Tok) -> usize {
        if i + 1 < e && self.b[i + 1].is_ascii_punctuation() {
            self.emit(i, base);
            self.emit(i + 2, Tok::Escape);
            i + 2
        } else {
            i + 1
        }
    }

    fn code_span(&mut self, i: usize, e: usize, base: Tok, fail: &mut [usize; 64]) -> usize {
        let b = self.b;
        let mut n = 1;
        while i + n < e && b[i + n] == b'`' {
            n += 1;
        }
        match self.code_closer(i + n, n, e, fail) {
            Some(q) => {
                self.emit(i, base);
                self.emit(q + n, combine(base, Tok::Code));
                q + n
            }
            None => i + n,
        }
    }

    fn emphasis(
        &mut self,
        i: usize,
        s: usize,
        e: usize,
        base: Tok,
        depth: u8,
        memo: &mut Memo,
    ) -> usize {
        let b = self.b;
        let c = b[i];
        let mut n = 1;
        while i + n < e && b[i + n] == c {
            n += 1;
        }
        let left = i + n < e && !is_ws(b[i + n]);
        let intraword = c == b'_' && i > s && is_alnum_or_high(b[i - 1]);
        let valid_n = match c {
            b'*' | b'_' => n <= 3,
            b'~' => n <= 2,
            _ => n == 2,
        };
        if !left || intraword || !valid_n || depth >= 6 {
            return i + n;
        }
        let fi = match c {
            b'*' => n - 1,
            b'_' => 3 + n - 1,
            b'~' => 6 + n - 1,
            _ => 8,
        };
        if memo.emphasis[fi] {
            return i + n;
        }
        match self.find_closer(c, n, i + n, e, c == b'_', &mut memo.code) {
            Some(q) => {
                let tok = match (c, n) {
                    (b'*' | b'_', 1) => Tok::Italic,
                    (b'*' | b'_', 2) => Tok::Bold,
                    (b'*' | b'_', _) => Tok::BoldItalic,
                    (b'~', _) => Tok::Strike,
                    _ => Tok::Highlight,
                };
                self.emit(i, base);
                self.emit(i + n, Tok::MarkupPunct);
                self.inline(i + n, q, combine(base, tok), depth + 1);
                self.emit(q + n, Tok::MarkupPunct);
                q + n
            }
            None => {
                memo.emphasis[fi] = true;
                i + n
            }
        }
    }

    fn image(&mut self, i: usize, e: usize, base: Tok) -> usize {
        let b = self.b;
        if i + 1 < e && b[i + 1] == b'[' {
            let end = if i + 2 < e && b[i + 2] == b'[' {
                self.wiki_end(i + 1, e)
            } else {
                self.match_bracket(i + 1, e).and_then(|cj| {
                    if cj + 1 < e && b[cj + 1] == b'(' {
                        self.match_paren(cj + 1, e).map(|p| p + 1)
                    } else {
                        None
                    }
                })
            };
            if let Some(end) = end {
                self.emit(i, base);
                self.emit(end, Tok::Image);
                return end;
            }
        }
        i + 1
    }

    fn angle(&mut self, i: usize, e: usize, base: Tok, next_gt: &mut usize) -> usize {
        let b = self.b;
        if b[i..e].starts_with(b"<!--") {
            self.emit(i, base);
            return match memchr::memmem::find(&b[i + 4..e], b"-->") {
                Some(p) => {
                    self.emit(i + 4 + p + 3, Tok::Comment);
                    i + 4 + p + 3
                }
                None => {
                    self.emit(e, Tok::Comment);
                    if e == self.line_end {
                        self.state = State::HtmlComment;
                    }
                    e
                }
            };
        }
        let nx = b.get(i + 1).copied().unwrap_or(b' ');
        if !(nx.is_ascii_alphabetic() || nx == b'/' || nx == b'!') || *next_gt == usize::MAX {
            return i + 1;
        }
        let limit = (i + 1024).min(e);
        if *next_gt <= i {
            *next_gt = memchr::memchr(b'>', &b[i..e]).map_or(usize::MAX, |p| i + p);
        }
        if *next_gt >= limit {
            if *next_gt == usize::MAX {
                let opens = base == Tok::Text && e == self.line_end && !self.in_table;
                if opens && nx.is_ascii_alphabetic() && self.open_html_tag(i, e) {
                    return e;
                }
            }
            return i + 1;
        }
        let end = *next_gt + 1;
        self.emit(i, base);
        let url = (b[i..end].starts_with(b"<http") || b[i..end].starts_with(b"<mailto:"))
            && !b[i..end].iter().any(|&c| is_ws(c));
        if url || nx == b'!' {
            self.emit(end, if url { Tok::LinkUrl } else { Tok::Html });
            return end;
        }
        let end = tag_end(b, i, limit, None).unwrap_or(end);
        self.html_tag(i, end);
        end
    }

    fn math(&mut self, i: usize, e: usize, base: Tok) -> usize {
        let b = self.b;
        if i + 1 < e && b[i + 1] == b'$' {
            let mut k = i + 2;
            while let Some(p) = memchr::memmem::find(&b[k..e], b"$$") {
                let q = k + p;
                if crate::math::escaped(b, i + 2, q) {
                    k = q + 1;
                    continue;
                }
                self.emit(i, base);
                self.emit(q + 2, Tok::Math);
                return q + 2;
            }
            i + 2
        } else {
            match crate::math::inline_end(b, i, e) {
                Some(m) => {
                    self.emit(i, base);
                    self.emit(m.end, Tok::Math);
                    m.end
                }
                None => i + 1,
            }
        }
    }

    fn tag(&mut self, i: usize, s: usize, e: usize, base: Tok) -> usize {
        let b = self.b;
        let boundary = i == s || is_ws(b[i - 1]);
        let mut j = i + 1;
        let mut non_digit = false;
        while j < e {
            let x = b[j];
            if x.is_ascii_alphabetic() || x >= 0x80 || matches!(x, b'_' | b'-' | b'/') {
                non_digit = true;
            } else if !x.is_ascii_digit() {
                break;
            }
            j += 1;
        }
        if boundary && j > i + 1 && non_digit {
            self.emit(i, base);
            self.emit(j, Tok::Tag);
            j
        } else {
            i + 1
        }
    }

    fn percent_comment(&mut self, i: usize, e: usize, base: Tok) -> usize {
        let b = self.b;
        if !(i + 1 < e && b[i + 1] == b'%') {
            return i + 1;
        }
        self.emit(i, base);
        match memchr::memmem::find(&b[i + 2..e], b"%%") {
            Some(p) => {
                self.emit(i + 2 + p + 2, Tok::Comment);
                i + 2 + p + 2
            }
            None => {
                self.emit(e, Tok::Comment);
                if e == self.line_end {
                    self.state = State::PercentComment;
                }
                e
            }
        }
    }

    fn bare_url(&mut self, i: usize, s: usize, e: usize, base: Tok) -> usize {
        let b = self.b;
        let rest = &b[i..e];
        let scheme = if rest.starts_with(b"http://") {
            7
        } else if rest.starts_with(b"https://") {
            8
        } else {
            0
        };
        if scheme > 0 && (i == s || !b[i - 1].is_ascii_alphanumeric()) && rest.len() > scheme {
            let mut j = i + scheme;
            while j < e && !is_ws(b[j]) && !matches!(b[j], b'<' | b'>' | b'`') {
                j += 1;
            }
            let parens = b[i..j].contains(&b'(');
            while j > i + scheme
                && (matches!(
                    b[j - 1],
                    b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\'' | b'"' | b'*' | b'_' | b'~'
                ) || (b[j - 1] == b')' && !parens))
            {
                j -= 1;
            }
            if j > i + scheme {
                self.emit(i, base);
                self.emit(j, Tok::LinkUrl);
                return j;
            }
        }
        i + 1
    }

    fn wiki_end(&self, i: usize, e: usize) -> Option<usize> {
        let b = self.b;
        let limit = (i + 512).min(e);
        let mut k = i + 2;
        while let Some(p) = memchr::memchr(b']', &b[k..limit]) {
            let q = k + p;
            if q + 1 < e && b[q + 1] == b']' {
                return Some(q + 2);
            }
            k = q + 1;
        }
        None
    }

    fn bracket(&mut self, i: usize, e: usize, base: Tok) -> usize {
        let b = self.b;
        if i + 1 < e && b[i + 1] == b'[' {
            if let Some(end) = self.wiki_end(i, e) {
                self.emit(i, base);
                self.emit(end, Tok::WikiLink);
                return end;
            }
            return i + 1;
        }
        if i + 1 < e && b[i + 1] == b'^' {
            let limit = (i + 66).min(e);
            if let Some(p) = memchr::memchr(b']', &b[i..limit]) {
                let q = i + p;
                if q > i + 2 && !b[i + 2..q].iter().any(|&c| is_ws(c)) {
                    let end = if q + 1 < e && b[q + 1] == b':' {
                        q + 2
                    } else {
                        q + 1
                    };
                    self.emit(i, base);
                    self.emit(end, Tok::Footnote);
                    return end;
                }
            }
            return i + 1;
        }
        let Some(cj) = self.match_bracket(i, e) else {
            return i + 1;
        };
        if cj + 1 >= e {
            return i + 1;
        }
        match b[cj + 1] {
            b'(' => {
                if let Some(pj) = self.match_paren(cj + 1, e) {
                    self.emit(i, base);
                    self.emit(i + 1, Tok::MarkupPunct);
                    self.emit(cj, Tok::LinkText);
                    self.emit(cj + 2, Tok::MarkupPunct);
                    let url_end = crate::spaced::spaced_dest(&self.s[cj + 2..=pj])
                        .or_else(|| b[cj + 2..pj].iter().position(|&c| is_ws(c)))
                        .map_or(pj, |p| cj + 2 + p);
                    self.emit(url_end, Tok::LinkUrl);
                    self.emit(pj, base);
                    self.emit(pj + 1, Tok::MarkupPunct);
                    return pj + 1;
                }
                i + 1
            }
            b'[' => {
                let limit = (cj + 2 + 256).min(e);
                if let Some(p) = memchr::memchr(b']', &b[cj + 2..limit]) {
                    let rj = cj + 2 + p;
                    self.emit(i, base);
                    self.emit(i + 1, Tok::MarkupPunct);
                    self.emit(cj, Tok::LinkText);
                    self.emit(cj + 2, Tok::MarkupPunct);
                    self.emit(rj, Tok::LinkUrl);
                    self.emit(rj + 1, Tok::MarkupPunct);
                    return rj + 1;
                }
                i + 1
            }
            _ => i + 1,
        }
    }
}
