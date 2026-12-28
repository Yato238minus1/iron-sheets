use rustc_hash::FxHashSet;

pub(crate) const MARK: char = '\u{2}';
const SPACED_DEST_MAX: usize = 1024;
const SPACED_EXTS: &str = "md markdown mdown mkd typ html htm xhtml excalidraw png jpg jpeg gif \
    webp bmp svg pdf avif txt csv json yaml yml toml xml bib doc docx odt rtf xls xlsx ods ppt \
    pptx odp epub zip mp3 wav ogg m4a flac mp4 webm mov mkv";

pub fn spaced_dest(s: &str) -> Option<usize> {
    let b = &s.as_bytes()[..s.len().min(SPACED_DEST_MAX)];
    let (mut end, mut depth, mut spaced) = (0, 0usize, false);
    loop {
        match *b.get(end)? {
            b'\\' => end += 1,
            b'(' => depth += 1,
            b')' if depth == 0 => break,
            b')' => depth -= 1,
            b'<' | b'>' | b'\n' | b'\r' => return None,
            b' ' => spaced = true,
            _ => {}
        }
        end += 1;
    }
    if !spaced {
        return None;
    }
    let mut dest = s[..end].trim_end();
    for (close, open) in [('"', " \""), ('\'', " '")] {
        if let Some(at) = dest.strip_suffix(close).and_then(|d| d.rfind(open)) {
            dest = dest[..at].trim_end();
            break;
        }
    }
    let (_, rest) = dest.split_once(' ')?;
    let rest = rest.trim_start();
    if dest.starts_with(char::is_whitespace)
        || dest.contains('"')
        || dest.contains("://")
        || (rest.starts_with('(') && rest.ends_with(')'))
    {
        return None;
    }
    let path = dest.split(['#', '?']).next().unwrap_or(dest);
    let (stem, ext) = path.rsplit(['/', '\\']).next()?.rsplit_once('.')?;
    (!stem.is_empty() && SPACED_EXTS.split(' ').any(|e| e.eq_ignore_ascii_case(ext)))
        .then_some(dest.len())
}

fn defined_refs(text: &str) -> FxHashSet<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim_start_matches([' ', '\t', '>', '-', '*', '+']);
            let (label, _) = l.strip_prefix('[')?.split_once("]:")?;
            (!label.starts_with('^') && !label.contains(']')).then(|| ref_key(label))
        })
        .collect()
}

fn ref_key(label: &str) -> String {
    let words: Vec<&str> = label.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

pub(crate) fn wrap(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut at = 0;
    let mut refs = None;
    for i in memchr::memmem::find_iter(text.as_bytes(), b"](") {
        let start = i + 2;
        if start < at {
            continue;
        }
        if let Some(len) = spaced_dest(&text[start..]) {
            let label = label_before(&text[..i]);
            if label.starts_with('^')
                || refs
                    .get_or_insert_with(|| defined_refs(text))
                    .contains(&ref_key(label))
            {
                continue;
            }
            out.push_str(&text[at..start]);
            out.push('<');
            out.push(MARK);
            out.push_str(&text[start..start + len]);
            out.push(MARK);
            out.push('>');
            at = start + len;
        }
    }
    (at > 0).then(|| {
        out.push_str(&text[at..]);
        out
    })
}

fn label_before(text: &str) -> &str {
    let b = text.as_bytes();
    let mut depth = 0usize;
    for i in (0..b.len()).rev().take(SPACED_DEST_MAX) {
        if i > 0 && b[i - 1] == b'\\' {
            continue;
        }
        match b[i] {
            b']' => depth += 1,
            b'[' if depth == 0 => return &text[i + 1..],
            b'[' => depth -= 1,
            _ => {}
        }
    }
    ""
}

pub(crate) fn unwrap(s: &str) -> Option<String> {
    memchr::memchr(MARK as u8, s.as_bytes())?;
    Some(
        s.replace("<\u{2}", "")
            .replace("\u{2}>", "")
            .replace(MARK, ""),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dest(s: &str) -> Option<&str> {
        spaced_dest(s).map(|n| &s[..n])
    }

    #[test]
    fn only_a_path_with_an_extension_counts() {
        for (s, want) in [
            ("a b.png)", "a b.png"),
            (
                "./assets/Datenmodell · Entitäten.png) x",
                "./assets/Datenmodell · Entitäten.png",
            ),
            ("a b.png \"t\")", "a b.png"),
            ("a b.png 'my t' )", "a b.png"),
            ("My Note.md#Second Part)", "My Note.md#Second Part"),
            ("copy (1) of x.png)", "copy (1) of x.png"),
            ("Bob's pic.png)", "Bob's pic.png"),
        ] {
            assert_eq!(dest(s), Some(want), "{s}");
        }
        for s in [
            "a.png)",
            "a.png \"t\")",
            "a.png 'a b.png')",
            "a.png (a b.png))",
            "see this)",
            "Smith et al.)",
            "costs 3.50)",
            "https://x.org/a b.png)",
            " a b.png)",
            "<a b.png>)",
            "a b.png",
            "a b\n.png)",
            "a \"b\" c.png)",
            "approx. 3.5mm)",
            "at 1.5GB)",
            "cf. p.12b)",
        ] {
            assert_eq!(dest(s), None, "{s}");
        }
    }

    #[test]
    fn text_that_is_no_link_comes_back_unchanged() {
        for t in [
            "`[a](b c.md)`",
            "x](a b.md)",
            "[a](b c.md) [d](e f.md \"t\")",
        ] {
            let w = wrap(t).expect("wrapped");
            assert_ne!(w, t);
            assert_eq!(unwrap(&w).as_deref(), Some(t));
        }
        assert_eq!(wrap("[a](b.md) (c d.md)"), None);
    }

    #[test]
    fn footnotes_and_defined_references_stay_what_they_are() {
        assert_eq!(wrap("a[^1](see a.txt)\n\n[^1]: note"), None);
        assert_eq!(
            wrap("[Foo\n bar](see also bar.md)\n\n> [foo  Bar]: /x"),
            None
        );
        assert!(wrap("[a [b]](c d.md)\n\n[b]: /x").is_some());
        assert!(wrap("[foo](see also bar.md)\n\ntext [foo]: no").is_some());
    }
}
