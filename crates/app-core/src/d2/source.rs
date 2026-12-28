use super::tree::Span;
use iron_sheets_core::FileKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub text: String,
    pub body: Span,
    pub prefix: String,
    lines: Vec<(usize, usize)>,
}

impl Source {
    pub fn whole(text: &str) -> Self {
        Source {
            text: text.to_string(),
            body: 0..text.len(),
            prefix: String::new(),
            lines: vec![(0, 0)],
        }
    }

    pub fn in_note(&self, at: usize) -> usize {
        let i = self.lines.partition_point(|l| l.0 <= at).saturating_sub(1);
        let (own, note) = self.lines.get(i).copied().unwrap_or_default();
        (note + at.saturating_sub(own)).min(self.body.end)
    }

    pub fn from_note(&self, at: usize) -> usize {
        let i = self.lines.partition_point(|l| l.1 <= at).saturating_sub(1);
        let (own, note) = self.lines.get(i).copied().unwrap_or_default();
        let end = self.lines.get(i + 1).map_or(self.text.len(), |l| l.0);
        (own + at.saturating_sub(note)).min(end)
    }

    pub fn put_back(&self, text: &str) -> String {
        if self.prefix.is_empty() {
            return text.to_string();
        }
        text.split_inclusive('\n')
            .map(|l| format!("{}{l}", self.prefix))
            .collect()
    }
}

fn run(line: &str) -> Option<(char, usize)> {
    let c = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = line.len() - line.trim_start_matches(c).len();
    (n >= 3).then_some((c, n))
}

pub fn fences(note: &str) -> Vec<Source> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut open: Option<(char, usize, bool, Source)> = None;
    for line in note.split_inclusive('\n') {
        let start = at;
        at += line.len();
        match &mut open {
            None => {
                let Some((cut, info)) = iron_sheets_md::highlight::fence_info(line) else {
                    continue;
                };
                let Some((c, n)) = run(&line[cut..]) else {
                    continue;
                };
                let lang = info.split_whitespace().next().unwrap_or_default();
                let prefix = line[..cut]
                    .chars()
                    .map(|c| if c == '>' || c == '\t' { c } else { ' ' })
                    .collect();
                let source = Source {
                    text: String::new(),
                    body: at..at,
                    prefix,
                    lines: Vec::new(),
                };
                open = Some((c, n, lang.eq_ignore_ascii_case("d2"), source));
            }
            Some((c, n, d2, source)) => {
                let same = line
                    .bytes()
                    .zip(source.prefix.bytes())
                    .take_while(|(a, b)| {
                        a == b || (a.is_ascii_whitespace() && *a != b'\n' && *b == b' ')
                    })
                    .count();
                let own = &line[same..];
                let quote = source.prefix.contains('>') && !line.trim_start().starts_with('>');
                let shut = run(own.trim_start())
                    .is_some_and(|(k, m)| k == *c && m >= *n && own.trim().len() == m);
                if shut || quote {
                    if let Some((_, _, true, s)) = open.take() {
                        out.push(s);
                    }
                    continue;
                }
                if *d2 {
                    source.lines.push((source.text.len(), start + same));
                    source.text.push_str(own);
                }
                source.body.end = at;
            }
        }
    }
    if let Some((_, _, true, s)) = open {
        out.push(s);
    }
    out
}

pub fn source_at(text: &str, kind: FileKind, caret: usize) -> Option<Source> {
    match kind {
        FileKind::D2 => Some(Source::whole(text)),
        FileKind::Markdown => fences(text)
            .into_iter()
            .find(|s| (s.body.start..=s.body.end).contains(&caret)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d2_fences_are_found_with_their_place_in_the_note() {
        let note = "# x\n```d2\na -> b\nc\n```\n~~~js\n```d2\n~~~\n> ````D2 title\n> p\n> ```\n> q\n> ````\n- ```d2\n  l\n  ```\n```d2\nopen";
        let f = fences(note);
        let texts: Vec<_> = f.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["a -> b\nc\n", "p\n```\nq\n", "l\n", "open"]);
        for s in &f {
            for (i, c) in s.text.char_indices() {
                assert!(note[s.in_note(i)..].starts_with(c));
                assert_eq!(s.from_note(s.in_note(i)), i);
            }
        }
        assert_eq!(&note[f[0].body.clone()], "a -> b\nc\n");
        assert_eq!(f[1].put_back("x\ny\n"), "> x\n> y\n");
        assert_eq!(f[2].put_back("x\n"), "  x\n");
        assert!(fences("```d2").first().is_some_and(|s| s.text.is_empty()));
    }
}
