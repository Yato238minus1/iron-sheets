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
        "small" => Style::SMALL,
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

pub(crate) fn css_color(tag: &Tag) -> Option<[u8; 3]> {
    let v = match tag.name.as_str() {
        "font" => tag.attr("color")?,
        _ => tag.attr("style")?.split(';').find_map(|d| {
            let (k, v) = d.split_once(':')?;
            (k.trim().eq_ignore_ascii_case("color")).then_some(v)
        })?,
    };
    parse_color(v)
}

fn parse_color(v: &str) -> Option<[u8; 3]> {
    let v = v
        .trim()
        .trim_end_matches("!important")
        .trim()
        .to_ascii_lowercase();
    if let Some(h) = v.strip_prefix('#') {
        let n = u32::from_str_radix(h, 16).ok()?;
        return match h.len() {
            3 => Some([(n >> 8) & 15, (n >> 4) & 15, n & 15].map(|c| (c * 17) as u8)),
            6 => Some([n >> 16, n >> 8, n].map(|c| (c & 255) as u8)),
            _ => None,
        };
    }
    if let Some(args) = v
        .strip_prefix("rgb(")
        .or_else(|| v.strip_prefix("rgba("))
        .and_then(|a| a.strip_suffix(')'))
    {
        let mut it = args
            .split([',', ' '])
            .filter(|p| !p.is_empty() && *p != "/");
        let mut c = [0u8; 3];
        for x in &mut c {
            *x = it.next()?.trim().parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
        }
        return Some(c);
    }
    const NAMED: [(&str, [u8; 3]); 18] = [
        ("black", [0, 0, 0]),
        ("white", [255, 255, 255]),
        ("gray", [128, 128, 128]),
        ("grey", [128, 128, 128]),
        ("silver", [192, 192, 192]),
        ("red", [255, 0, 0]),
        ("maroon", [128, 0, 0]),
        ("orange", [255, 165, 0]),
        ("yellow", [255, 255, 0]),
        ("olive", [128, 128, 0]),
        ("lime", [0, 255, 0]),
        ("green", [0, 128, 0]),
        ("teal", [0, 128, 128]),
        ("cyan", [0, 255, 255]),
        ("blue", [0, 0, 255]),
        ("navy", [0, 0, 128]),
        ("purple", [128, 0, 128]),
        ("magenta", [255, 0, 255]),
    ];
    NAMED.iter().find(|(n, _)| *n == v).map(|(_, c)| *c)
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
            None | Some(b'<') => return None,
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
        while i < b.len()
            && !b[i].is_ascii_whitespace()
            && !matches!(b[i], b'=' | b'>' | b'/' | b'<')
        {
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
                    while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'>' | b'<')
                    {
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
        let end = memchr::memchr(b';', &rest.as_bytes()[..rest.len().min(41)]);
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEmbed {
    pub tag: String,
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub after: String,
}

pub fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let auth = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    auth.rsplit('@').next().unwrap_or(auth)
}

pub fn remote_embed(html: &str) -> Option<RemoteEmbed> {
    const WRAP: [&str; 4] = ["div", "p", "center", "figure"];
    const EMBED: [&str; 5] = ["iframe", "video", "audio", "embed", "object"];
    let mut rest = html;
    let tag = loop {
        rest = rest.trim_start();
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.split_once("-->").map_or("", |(_, r)| r);
            continue;
        }
        let (t, n) = parse_tag(rest)?;
        rest = &rest[n..];
        if t.closing || !WRAP.contains(&t.name.as_str()) {
            break t;
        }
    };
    if tag.closing || !EMBED.contains(&tag.name.as_str()) {
        return None;
    }
    let src = tag
        .attr("src")
        .or_else(|| tag.attr("data"))
        .map(str::to_owned);
    let src = src.or_else(|| {
        let at = rest.to_ascii_lowercase().find("<source")?;
        parse_tag(&rest[at..])?.0.attr("src").map(str::to_owned)
    })?;
    let src = src.trim();
    let lower = src.to_ascii_lowercase();
    let url = if lower.starts_with("http://") || lower.starts_with("https://") {
        src.to_string()
    } else if src.starts_with("//") {
        format!("https:{src}")
    } else {
        return None;
    };
    let px = |k: &str| {
        let v = tag.attr(k)?.trim();
        let d = v.trim_end_matches("px");
        d.parse::<u32>().ok().filter(|n| *n > 0)
    };
    let mut after = if tag.name == "embed" {
        rest
    } else {
        let close = format!("</{}", tag.name);
        rest.to_ascii_lowercase()
            .find(&close)
            .and_then(|at| rest[at..].find('>').map(|e| &rest[at + e + 1..]))
            .unwrap_or("")
    };
    loop {
        after = after.trim_start();
        match parse_tag(after) {
            Some((t, n)) if t.closing && WRAP.contains(&t.name.as_str()) => after = &after[n..],
            _ => break,
        }
    }
    Some(RemoteEmbed {
        width: px("width"),
        height: px("height"),
        after: after.trim_end().to_string(),
        tag: tag.name,
        url,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn colors_from_font_and_style() {
        let c = |raw: &str| super::css_color(&super::parse_tag(raw).expect("tag").0);
        assert_eq!(c("<font color=\"red\">"), Some([255, 0, 0]));
        assert_eq!(
            c("<span style=\"font-weight:bold; color: #0a0\">"),
            Some([0, 170, 0])
        );
        assert_eq!(
            c("<span style=\"color:#123456\">"),
            Some([0x12, 0x34, 0x56])
        );
        assert_eq!(c("<span style=\"color: rgb(1, 2, 3)\">"), Some([1, 2, 3]));
        assert_eq!(c("<span style=\"background-color:red\">"), None);
        assert_eq!(c("<span style=\"color:var(--x)\">"), None);
        assert_eq!(c("<span>"), None);
    }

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

    #[test]
    fn remote_embeds_are_found_with_their_size() {
        let e = super::remote_embed(
            "<iframe width=\"560\" height=\"315px\" src=\"https://www.youtube.com/embed/x\"></iframe>",
        );
        assert_eq!(
            e,
            Some(super::RemoteEmbed {
                tag: "iframe".into(),
                url: "https://www.youtube.com/embed/x".into(),
                width: Some(560),
                height: Some(315),
                after: String::new(),
            })
        );
        let t = super::remote_embed(
            "<div><iframe src=\"https://x.org\"></IFRAME>\n</div>\n<p>after <b>it</b></p>\n",
        )
        .unwrap();
        assert_eq!(t.after, "<p>after <b>it</b></p>");
        let t = super::remote_embed("<embed src=\"https://x.org/a\"> tail").unwrap();
        assert_eq!(t.after, "tail");
        let v = super::remote_embed(
            "<!-- c -->\n<div><video controls width=\"50%\">\n<source src=\"//cdn.x/v.mp4\"></video></div>",
        )
        .unwrap();
        assert_eq!(
            (v.tag.as_str(), v.url.as_str()),
            ("video", "https://cdn.x/v.mp4")
        );
        assert_eq!((v.width, v.height, v.after.as_str()), (None, None, ""));
        assert_eq!(super::url_host("https://a.org:8080/x?y"), "a.org:8080");
        assert_eq!(super::url_host("https://evil.com\\@good.com/x"), "evil.com");
        assert_eq!(
            super::url_host("https://youtube.com@evil.org/x"),
            "evil.org"
        );
        for no in [
            "<iframe src=\"page.html\"></iframe>",
            "<iframe src=\"javascript:alert(1)\"></iframe>",
            "<div>text</div>",
            "<img src=\"https://x.org/a.png\">",
            "<p>hi <iframe src=\"https://x.org\"></iframe></p>",
        ] {
            assert_eq!(super::remote_embed(no), None, "{no}");
        }
    }
}
