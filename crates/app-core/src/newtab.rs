use crate::i18n::{fill, tr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    pub text: String,
    pub author: Option<String>,
}

pub const BUILTIN_QUOTES: [(&str, &str); 10] = [
    (
        crate::tr_noop!("The only thing we have to fear is fear itself."),
        "Franklin D. Roosevelt",
    ),
    (
        crate::tr_noop!(
            "It is not that we have a short time to live, but that we waste a lot of it."
        ),
        "Seneca",
    ),
    (
        crate::tr_noop!("He who has a why to live can bear almost any how."),
        "Friedrich Nietzsche",
    ),
    (
        crate::tr_noop!("The unexamined life is not worth living."),
        "Socrates",
    ),
    (
        crate::tr_noop!(
            "We are what we repeatedly do. Excellence, then, is not an act, but a habit."
        ),
        "Will Durant",
    ),
    (
        crate::tr_noop!("Simplicity is the ultimate sophistication."),
        "Leonardo da Vinci",
    ),
    (crate::tr_noop!("Well begun is half done."), "Aristotle"),
    (
        crate::tr_noop!("Knowing yourself is the beginning of all wisdom."),
        "Aristotle",
    ),
    (
        crate::tr_noop!("A journey of a thousand miles begins with a single step."),
        "Lao Tzu",
    ),
    (crate::tr_noop!("What we think, we become."), "Buddha"),
];

pub fn parse_quotes(text: &str) -> Vec<Quote> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(
            |l| match l.rsplit_once(" — ").or_else(|| l.rsplit_once(" -- ")) {
                Some((q, a)) if !q.trim().is_empty() && !a.trim().is_empty() => Quote {
                    text: q.trim().into(),
                    author: Some(a.trim().into()),
                },
                _ => Quote {
                    text: l.into(),
                    author: None,
                },
            },
        )
        .collect()
}

pub fn pick(file: &str, seed: u64) -> (Option<Quote>, Option<String>) {
    let mut err = None;
    let mut list = Vec::new();
    if !file.trim().is_empty() {
        match std::fs::read_to_string(file.trim()) {
            Ok(t) => list = parse_quotes(&t),
            Err(e) => {
                err = Some(fill(
                    tr("Quotes file {file}: {error}"),
                    &[("file", file), ("error", &e.to_string())],
                ))
            }
        }
        if list.is_empty() && err.is_none() {
            err = Some(fill(
                tr("Quotes file {file} has no quotes"),
                &[("file", file)],
            ));
        }
    }
    if list.is_empty() {
        list = BUILTIN_QUOTES
            .iter()
            .map(|(q, a)| Quote {
                text: tr(q).into(),
                author: Some((*a).into()),
            })
            .collect();
    }
    let i = (seed % list.len() as u64) as usize;
    (Some(list.swap_remove(i)), err)
}

pub fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64 / 7)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lines_authors_and_skips_junk() {
        let q = parse_quotes("# c\n\nPlain one\nWise words — Someone\n — \nA -- B\n");
        assert_eq!(q.len(), 4);
        assert_eq!(
            parse_quotes("\u{feff}First — A")[0].text,
            "First",
            "a BOM is not part of the quote"
        );
        assert_eq!(
            q[0],
            Quote {
                text: "Plain one".into(),
                author: None
            }
        );
        assert_eq!(
            q[1],
            Quote {
                text: "Wise words".into(),
                author: Some("Someone".into())
            }
        );
        assert_eq!(q[2].author, None, "a lone dash line stays a quote");
        assert_eq!(q[3].author.as_deref(), Some("B"));
    }

    #[test]
    fn pick_uses_file_else_builtins_and_reports_problems() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("q.txt");
        std::fs::write(&f, "Only — Me\n").unwrap();
        let (q, e) = pick(f.to_str().unwrap(), 5);
        assert_eq!((q.unwrap().text, e), ("Only".into(), None));
        let (q, e) = pick("/no/such/file", 3);
        assert!(q.is_some() && e.unwrap().contains("/no/such/file"));
        std::fs::write(&f, "\n#x\n").unwrap();
        assert!(pick(f.to_str().unwrap(), 1).1.is_some());
        assert!(pick("", 99).1.is_none());
    }
}
