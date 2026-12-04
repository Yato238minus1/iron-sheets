use crate::model::Style;
use std::sync::atomic::{AtomicBool, Ordering};

pub fn inline_style(name: &str) -> Option<Style> {
    Some(match name {
        "b" | "strong" | "summary" => Style::BOLD,
        "i" | "em" | "cite" | "dfn" | "var" => Style::ITALIC,
        "s" | "del" | "strike" => Style::STRIKE,
        "u" | "ins" => Style::UNDERLINE,
        "mark" => Style::HIGHLIGHT,
        "kbd" => Style::KBD,
        "code" | "tt" | "samp" => Style::CODE,
        "sub" => Style::SUB,
        "sup" => Style::SUP,
        _ => return None,
    })
}

static INLINE_HTML: AtomicBool = AtomicBool::new(true);

pub fn set_inline_html(on: bool) {
    INLINE_HTML.store(on, Ordering::Relaxed);
}

pub fn inline_html() -> bool {
    INLINE_HTML.load(Ordering::Relaxed)
}

pub(crate) struct Tag {
    pub name: String,
    pub closing: bool,
    pub attrs: Vec<(String, String)>,
}

impl Tag {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

pub(crate) fn parse_tag(s: &str) -> Option<(Tag, usize)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'<') {
        return None;
    }
    let mut i = 1;
    let closing = b.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let name_start = i;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-' || b[i] == b':') {
        i += 1;
    }
    if i == name_start || !b[name_start].is_ascii_alphabetic() {
        return None;
    }
    let name = s[name_start..i].to_ascii_lowercase();
    let mut attrs = Vec::new();
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        match b.get(i) {
            None => return None,
            Some(b'>') => {
                i += 1;
                break;
            }
            Some(b'/') => {
                i += 1;
                continue;
            }
            _ => {}
        }
        let ks = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        if i == ks {
            i += 1;
            continue;
        }
        let key = s[ks..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut val = "";
        if b.get(i) == Some(&b'=') {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            match b.get(i) {
                Some(&q) if q == b'"' || q == b'\'' => {
                    let vs = i + 1;
                    let rel = memchr::memchr(q, &b[vs..])?;
                    val = &s[vs..vs + rel];
                    i = vs + rel + 1;
                }
                Some(_) => {
                    let vs = i;
                    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                        i += 1;
                    }
                    val = &s[vs..i];
                }
                None => return None,
            }
        }
        attrs.push((key, decode_entities(val)));
    }
    Some((
        Tag {
            name,
            closing,
            attrs,
        },
        i,
    ))
}

pub(crate) fn decode_entities(s: &str) -> String {
    use std::sync::OnceLock;
    static NAMED: OnceLock<rustc_hash::FxHashMap<&str, &str>> = OnceLock::new();
    if !s.contains('&') {
        return s.to_owned();
    }
    let named = NAMED.get_or_init(|| {
        entities::ENTITIES
            .iter()
            .filter(|e| e.entity.ends_with(';'))
            .map(|e| (e.entity, e.characters))
            .collect()
    });
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let end = rest.find(';').filter(|&e| e <= 40);
        let decoded = end.and_then(|e| match &rest[1..e] {
            ent if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
                    .map(String::from)
            }
            ent if ent.starts_with('#') => ent[1..]
                .parse()
                .ok()
                .and_then(char::from_u32)
                .map(String::from),
            _ => named.get(&rest[..=e]).map(|c| (*c).to_owned()),
        });
        match (decoded, end) {
            (Some(c), Some(e)) => {
                out.push_str(&c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn entities_decode_by_name_and_number() {
        let d = super::decode_entities;
        assert_eq!(d("a &amp; b &lt;c&gt; &nbsp;"), "a & b <c> \u{a0}");
        assert_eq!(
            d("&rarr; &hellip; &mdash; &copy; &#955; &#x3bb;"),
            "→ … — © λ λ"
        );
        assert_eq!(d("&nosuch; Q&A &"), "&nosuch; Q&A &");
    }
}
