use crate::ImageSize;
use crate::inline::is_image_target;

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut v = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (
                b.get(i + 1).and_then(|&c| hex(c)),
                b.get(i + 2).and_then(|&c| hex(c)),
            )
        {
            v.push((h * 16 + l) as u8);
            i += 3;
        } else {
            v.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(v).unwrap_or_else(|_| s.to_owned())
}

pub fn shown(target: &str) -> &str {
    target.strip_prefix("./").unwrap_or(target)
}

pub(crate) fn relative(path: &str) -> String {
    let dots = path.trim_start_matches('.');
    let up = path.len() - dots.len() <= 2 && dots.starts_with(['/', '\\']);
    if up || path.contains(':') {
        path.to_owned()
    } else {
        format!("./{path}")
    }
}

pub fn note_path(path: &str) -> Option<String> {
    let path = path.trim_start_matches('<').trim_end_matches('>');
    if path.is_empty()
        || path.ends_with(['/', '\\'])
        || path.starts_with(['/', '\\'])
        || path.contains(':')
    {
        return None;
    }
    let path = percent_decode(path);
    (!path.contains(['#', '|']) && !is_image_target(&path)).then(|| relative(&path))
}

pub(crate) fn target(url: &str, alt: &str, size: Option<ImageSize>) -> Option<String> {
    let (path, frag) = url.split_once('#').unwrap_or((url, ""));
    let mut out = note_path(path)?;
    if !frag.is_empty() {
        let frag = percent_decode(frag);
        if frag.contains('|') {
            return None;
        }
        out.push('#');
        out.push_str(&frag);
    }
    if let Some(size) = size.and_then(|s| s.text()) {
        out.push('|');
        out.push_str(&size);
    } else if !alt.is_empty() && crate::imgsize::parse(alt).is_none() {
        out.push('|');
        out.push_str(alt);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dot_folder_beside_the_note_is_relative_too() {
        for (path, want) in [
            (".assets/Doc.pdf", "./.assets/Doc.pdf"),
            ("..a/Doc.pdf", "./..a/Doc.pdf"),
            ("./a.pdf", "./a.pdf"),
            ("../a.pdf", "../a.pdf"),
            ("..\\a.pdf", "..\\a.pdf"),
            ("/a.pdf", "/a.pdf"),
            ("a.pdf", "./a.pdf"),
        ] {
            assert_eq!(relative(path), want);
        }
    }
}
