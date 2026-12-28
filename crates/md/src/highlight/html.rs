use super::{Hl, State, Tok, is_ws};
use memchr::memchr;

const TAG_LINES: u8 = 32;

fn is_name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b':' | b'.' | b'@') || c >= 0x80
}

fn run(b: &[u8], from: usize, to: usize, f: impl Fn(u8) -> bool) -> usize {
    from + b[from..to].iter().take_while(|&&c| f(c)).count()
}

pub(super) fn entity(b: &[u8], i: usize, e: usize) -> Option<usize> {
    let rest = &b[i + 1..(i + 34).min(e)];
    let body = &rest[..memchr(b';', rest)?];
    let ok = match body {
        [b'#', b'x' | b'X', n @ ..] => {
            (1..=6).contains(&n.len()) && n.iter().all(u8::is_ascii_hexdigit)
        }
        [b'#', n @ ..] => (1..=7).contains(&n.len()) && n.iter().all(u8::is_ascii_digit),
        [c, n @ ..] => c.is_ascii_alphabetic() && n.iter().all(u8::is_ascii_alphanumeric),
        [] => false,
    };
    ok.then_some(i + body.len() + 2)
}

pub(super) fn tag_end(b: &[u8], i: usize, e: usize, open: Option<u8>) -> Result<usize, Option<u8>> {
    let (mut k, mut quote, mut value) = (i, open, false);
    while k < e {
        if let Some(q) = quote {
            k += memchr(q, &b[k..e]).ok_or(quote)? + 1;
            (quote, value) = (None, false);
            continue;
        }
        match b[k] {
            b'>' => return Ok(k + 1),
            q @ (b'"' | b'\'') if value => quote = Some(q),
            c => value = c == b'=' || (value && is_ws(c)),
        }
        k += 1;
    }
    Err(quote)
}

fn bare_names(b: &[u8], i: usize, e: usize) -> Option<usize> {
    let mut k = i;
    for bare in 0..2 {
        k = run(b, k, e, is_ws);
        let name = run(b, k, e, is_name);
        if name == k {
            let rest = &b[k..e];
            let ends = rest.is_empty() || rest[0] == b'>' || rest.starts_with(b"/>");
            return ends.then_some(bare);
        }
        if b[name..e].first() == Some(&b'=') && b[name + 1..e].first() != Some(&b'=') {
            return Some(bare);
        }
        k = name;
    }
    None
}

impl Hl<'_, '_> {
    fn value(&mut self, end: usize) {
        while let Some(p) = memchr(b'&', &self.b[self.pos..end]) {
            let i = self.pos + p;
            self.emit(i, Tok::HtmlValue);
            match entity(self.b, i, end) {
                Some(n) => self.emit(n, Tok::HtmlEntity),
                None => self.emit(i + 1, Tok::HtmlValue),
            }
        }
        self.emit(end, Tok::HtmlValue);
    }

    fn attrs(&mut self, e: usize, open: Option<u8>) {
        let b = self.b;
        let closing = |q, from: usize| memchr(q, &b[from..e]).map_or(e, |p| from + p + 1);
        if let Some(q) = open {
            self.value(closing(q, self.pos));
        }
        let mut value = false;
        while self.pos < e {
            let i = self.pos;
            let c = b[i];
            if value && !is_ws(c) && c != b'>' {
                self.value(if matches!(c, b'"' | b'\'') {
                    closing(c, i + 1)
                } else {
                    run(b, i, e, |c| !is_ws(c) && c != b'>')
                });
                value = false;
            } else if is_name(c) {
                self.emit(run(b, i, e, is_name), Tok::HtmlAttr);
            } else {
                self.emit(i + 1, Tok::Html);
                value = c == b'=' || (value && is_ws(c));
            }
        }
    }

    pub(super) fn html_tag(&mut self, i: usize, e: usize) {
        let b = self.b;
        let name = i + 1 + usize::from(b.get(i + 1) == Some(&b'/'));
        self.emit(name, Tok::Html);
        self.emit(run(b, name, e, is_name), Tok::HtmlTag);
        self.attrs(e, None);
    }

    pub(super) fn open_html_tag(&mut self, i: usize, e: usize) -> bool {
        let b = self.b;
        let name = run(b, i + 1, e, |c| c.is_ascii_alphanumeric() || c == b'-');
        let ls = memchr::memrchr(b'\n', &b[..i]).map_or(0, |p| p + 1);
        let first = b[ls..=i].iter().find(|&&c| !is_ws(c));
        let at_start = b[ls..i].iter().all(|&c| is_ws(c));
        if first == Some(&b'>') || (name < e && !is_ws(b[name])) || bare_names(b, name, e).is_none()
        {
            return false;
        }
        let Err(quote) = tag_end(b, name, e, None) else {
            return false;
        };
        let end = memchr(b'\n', &b[e..]).map_or(b.len(), |p| e + p + 1);
        let next = self.after_tag_line(end, TAG_LINES, quote, !at_start);
        if next == State::Normal && !at_start {
            return false;
        }
        self.emit(i, Tok::Text);
        self.html_tag(i, e);
        self.state = next;
        self.in_table = false;
        true
    }

    fn after_tag_line(&self, end: usize, left: u8, quote: Option<u8>, strict: bool) -> State {
        let b = self.b;
        let le = memchr(b'\n', &b[end..]).map_or(b.len(), |p| end + p);
        let line = b[end..le].trim_ascii();
        let quoted = strict && line.len() > 1 && line[0] == b'>' && !line.starts_with(b"></");
        let goes_on = left > 0
            && end < b.len()
            && !quoted
            && match quote {
                Some(q) => !line.is_empty() && (!strict || memchr(q, line).is_some()),
                None if line.is_empty() => !strict,
                None => bare_names(line, 0, line.len()).is_some_and(|n| n <= usize::from(!strict)),
            };
        if goes_on {
            State::HtmlTag { left, quote }
        } else {
            State::Normal
        }
    }

    pub(super) fn html_line(
        &mut self,
        ls: usize,
        le: usize,
        end: usize,
        left: u8,
        quote: Option<u8>,
    ) {
        self.state = State::Normal;
        if self.skip_ws(ls, le) == le {
            self.emit(end, Tok::Text);
            if quote.is_none() {
                self.state = self.after_tag_line(end, left - 1, None, true);
            }
            return;
        }
        match tag_end(self.b, ls, le, quote) {
            Ok(q) => {
                self.attrs(q, quote);
                self.inline(q, le, Tok::Text, 0);
                self.emit_eol(end);
            }
            Err(open) => {
                self.attrs(le, quote);
                self.emit(
                    end,
                    if open.is_some() {
                        Tok::HtmlValue
                    } else {
                        Tok::Html
                    },
                );
                self.state = self.after_tag_line(end, left - 1, open, false);
            }
        }
    }
}
