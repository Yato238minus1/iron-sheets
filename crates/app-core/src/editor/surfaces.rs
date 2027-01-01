use super::wiki_model::Item;
use crate::i18n::tr;
use crate::tr_noop;
use iron_sheets_core::fuzzy::fuzzy_rank_scores;
use iron_sheets_core::links::Heading;
use iron_sheets_md::edit::line_start;

pub(super) const CALLOUT: &str = "#callout";
pub(super) const KEY: &str = "#key";
pub(super) const BOOL: &str = "#bool";
pub(super) const BOARD: &str = "#board";
pub(super) const EMOJI: &str = "#emoji";
pub(super) const SNIPPET: &str = "#snippet";
pub(super) const FOOTNOTE: &str = "#footnote";
pub(super) const HERE: &str = "";

const CALLOUTS: &[&str] = &[
    "note",
    "tip",
    "important",
    "warning",
    "caution",
    "info",
    "todo",
    "abstract",
    "summary",
    "tldr",
    "hint",
    "success",
    "check",
    "done",
    "question",
    "help",
    "faq",
    "attention",
    "failure",
    "fail",
    "missing",
    "danger",
    "error",
    "bug",
    "example",
    "quote",
    "cite",
];

const KEYS: &[&str] = &[
    "tags",
    "aliases",
    "title",
    "date",
    "author",
    "description",
    "cssclasses",
    "publish",
    "kanban-plugin",
];

const SNIPPETS: &[(&str, &str, &str)] = &[
    (
        "table",
        tr_noop!("Table"),
        "| $0 |  |\n| --- | --- |\n|  |  |",
    ),
    ("code", tr_noop!("Code block"), "```$0\n\n```"),
    ("math", tr_noop!("Formula block"), "$$\n$0\n$$"),
    ("task", tr_noop!("Task"), "- [ ] $0"),
    ("callout", tr_noop!("Callout"), "> [!note]\n> $0"),
    (
        "details",
        tr_noop!("Foldable section"),
        "<details>\n<summary>$0</summary>\n\n\n\n</details>",
    ),
    (
        "mermaid",
        tr_noop!("Mermaid diagram"),
        "```mermaid\nflowchart LR\n  $0\n```",
    ),
    (
        "frontmatter",
        tr_noop!("Front matter"),
        "---\ntags: $0\n---\n",
    ),
];

pub(super) struct Found<'a> {
    pub start: usize,
    pub end: usize,
    pub list: &'static str,
    pub query: &'a str,
    pub suffix: &'static str,
    pub soft: bool,
}

fn front_matter(text: &str, ls: usize) -> Option<bool> {
    let body = text.strip_prefix("---\n").map(|_| 4)?;
    if ls < body {
        return None;
    }
    let ends = |l: &str| matches!(l.trim_end(), "---" | "...");
    let above = &text[body..ls];
    if above.lines().any(ends) {
        return None;
    }
    let closed = text[ls..]
        .lines()
        .skip(1)
        .take_while(|l| {
            l.is_empty() || l.starts_with([' ', '\t', '-', '.', '#']) || l.contains(':')
        })
        .any(ends);
    let inner = |l: &str| l.starts_with([' ', '\t', '-']) && !l.trim().is_empty();
    let yaml = |l: &str| inner(l) || (l.contains(':') && !l.starts_with('#'));
    let open = !above.lines().next().is_some_and(inner) && above.lines().all(yaml);
    (closed || open).then_some(closed)
}

fn values_of(key: &str) -> Option<&'static str> {
    match key.trim().to_ascii_lowercase().as_str() {
        "tags" | "tag" => Some(super::wiki_model::TAG_KEY),
        "publish" => Some(BOOL),
        "kanban-plugin" => Some(BOARD),
        _ => None,
    }
}

fn property(text: &str, ls: usize, cursor: usize, closed: bool) -> Option<Found<'_>> {
    let seg = &text[ls..cursor];
    let word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '/');
    if text[cursor..].starts_with(word) {
        return None;
    }
    if !seg.is_empty() && seg.chars().all(word) {
        let colon = text[cursor..].starts_with(':');
        return Some(Found {
            start: ls,
            end: cursor,
            list: KEY,
            query: seg,
            suffix: if colon { "" } else { ": " },
            soft: !closed,
        });
    }
    let (key, value) = if seg.trim_start().starts_with("- ") {
        let key = text[..ls]
            .lines()
            .rev()
            .find(|l| !l.trim_start().starts_with('-'))?;
        (key.strip_suffix(':')?, seg)
    } else {
        let (key, value) = seg.split_once(':')?;
        (key, value.starts_with(' ').then_some(value)?)
    };
    let list = values_of(key)?;
    let query = &value[value.trim_end_matches(word).len()..];
    if query.is_empty() && list == super::wiki_model::TAG_KEY {
        return None;
    }
    Some(Found {
        start: cursor - query.len(),
        end: cursor,
        list,
        query,
        suffix: "",
        soft: true,
    })
}

fn callout(text: &str, ls: usize, cursor: usize) -> Option<Found<'_>> {
    let (quote, query) = text[ls..cursor].rsplit_once("[!")?;
    let quoted = quote.contains('>') && quote.chars().all(|c| matches!(c, '>' | ' ' | '\t'));
    if !quoted || !query.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
        return None;
    }
    let rest = &text[cursor..];
    let after = rest.trim_start_matches(|c: char| c.is_alphanumeric() || c == '-');
    let closes = after.starts_with(']');
    if !closes && after.len() < rest.len() {
        return None;
    }
    Some(Found {
        start: cursor - query.len(),
        end: text.len() - after.len() + usize::from(closes),
        list: CALLOUT,
        query,
        suffix: "]",
        soft: false,
    })
}

fn footnote(text: &str, ls: usize, cursor: usize) -> Option<Found<'_>> {
    let (_, query) = text[ls..cursor].rsplit_once("[^")?;
    let label = |c: char| !c.is_whitespace() && !matches!(c, '[' | ']');
    if !query.chars().all(label) {
        return None;
    }
    let rest = &text[cursor..];
    let after = rest.trim_start_matches(label);
    let closes = after.starts_with(']');
    if after.starts_with("]:") || !closes && after.len() < rest.len() {
        return None;
    }
    Some(Found {
        start: cursor - query.len(),
        end: text.len() - after.len() + usize::from(closes),
        list: FOOTNOTE,
        query,
        suffix: "]",
        soft: false,
    })
}

pub(super) fn in_note(
    list: &str,
    above: &str,
    text: &str,
    query: &str,
    md: bool,
    limit: usize,
) -> Option<Vec<Item>> {
    let short = |s: &str| s.chars().take(60).collect::<String>();
    let all: Vec<Item> = match list {
        FOOTNOTE => iron_sheets_md::model::footnote_defs(text)
            .into_iter()
            .map(|d| Item::fixed(d.label.into(), short(d.body), d.label.into()))
            .collect(),
        HERE if above.is_empty() && query.starts_with('^') => {
            iron_sheets_md::model::block_ids(text)
                .into_iter()
                .map(|(id, body)| Item::fixed(format!("^{id}"), short(body), format!("^{id}")))
                .collect()
        }
        HERE => {
            return Some(headings(
                &crate::fold::titles(text),
                above,
                query,
                md,
                limit,
            ));
        }
        _ => return None,
    };
    let ranked = fuzzy_rank_scores(query, all.iter().map(|i| (i, i.label.as_str())), limit);
    Some(ranked.into_iter().map(|(i, _)| i.clone()).collect())
}

pub(super) fn headings(
    all: &[Heading],
    above: &str,
    query: &str,
    md: bool,
    limit: usize,
) -> Vec<Item> {
    let mut section = all;
    if !above.is_empty() {
        let titles: Vec<&str> = all.iter().map(|h| h.text.as_str()).collect();
        let Some(i) = iron_sheets_md::model::heading_index(&titles, above) else {
            return Vec::new();
        };
        let below = &all[i + 1..];
        let end = below.iter().position(|h| h.level <= all[i].level);
        section = &below[..end.unwrap_or(below.len())];
    }
    let ranked = section.iter().enumerate().map(|h| (h, h.1.text.as_str()));
    fuzzy_rank_scores(query, ranked, limit)
        .into_iter()
        .map(|((i, h), _)| {
            let insert = match md {
                true => iron_sheets_md::github::heading_anchor(&h.text),
                false => heading_link(section, i),
            };
            Item::fixed(h.text.clone(), format!("H{}", h.level), insert)
        })
        .collect()
}

pub(super) fn heading_link(section: &[Heading], i: usize) -> String {
    let lands = |parts: &[&str]| {
        let end = parts.iter().try_fold(0, |from, part| {
            let part = part.to_lowercase();
            let at = section[from..]
                .iter()
                .position(|h| h.text.to_lowercase() == part)?;
            Some(from + at + 1)
        });
        end == Some(i + 1)
    };
    let mut parts = vec![section[i].text.as_str()];
    let (mut at, mut level) = (i, section[i].level);
    while !lands(&parts) {
        let Some(up) = section[..at].iter().rposition(|h| h.level < level) else {
            break;
        };
        (at, level) = (up, section[up].level);
        parts.insert(0, &section[up].text);
    }
    parts.join("#")
}

fn snippet(text: &str, ls: usize, cursor: usize) -> Option<Found<'_>> {
    let query = text[ls..cursor].strip_prefix('/')?;
    let rest = &text[cursor..];
    if !query.chars().all(|c| c.is_ascii_lowercase())
        || !(rest.is_empty() || rest.starts_with('\n'))
    {
        return None;
    }
    Some(Found {
        start: ls,
        end: cursor,
        list: SNIPPET,
        query,
        suffix: "",
        soft: query.len() < 2,
    })
}

fn emoji(text: &str, ls: usize, cursor: usize) -> Option<Found<'_>> {
    let (before, query) = text[ls..cursor].rsplit_once(':')?;
    let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-');
    let opens = before
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '*' | '"'));
    if !opens
        || query.len() < 2
        || !query.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '+')
        || !query.chars().all(name)
        || query.bytes().all(|c| c.is_ascii_digit())
        || text[cursor..].starts_with(char::is_alphanumeric)
    {
        return None;
    }
    Some(Found {
        start: ls + before.len(),
        end: cursor + usize::from(text[cursor..].starts_with(':')),
        list: EMOJI,
        query,
        suffix: "",
        soft: false,
    })
}

pub(super) fn find(
    text: &str,
    cursor: usize,
    in_code: impl FnOnce(&str, usize) -> bool,
) -> Option<Found<'_>> {
    let ls = line_start(text, cursor);
    if let Some(closed) = front_matter(text, ls) {
        let found = property(text, ls, cursor, closed);
        if closed || found.is_some() {
            return found;
        }
    }
    callout(text, ls, cursor)
        .or_else(|| footnote(text, ls, cursor))
        .or_else(|| snippet(text, ls, cursor))
        .or_else(|| emoji(text, ls, cursor))
        .filter(|_| !in_code(text, cursor))
}

pub(super) fn items(list: &str, query: &str, at: usize, limit: usize) -> Vec<Item> {
    let named = |all: &[&str], exact: bool| {
        let open = all
            .iter()
            .filter(|k| exact || !k.eq_ignore_ascii_case(query));
        fuzzy_rank_scores(query, open.map(|k| (*k, *k)), limit)
            .into_iter()
            .map(|(k, _)| Item::fixed(k.to_string(), String::new(), k.to_string()))
            .collect()
    };
    match list {
        CALLOUT => named(CALLOUTS, true),
        KEY => named(KEYS, false),
        BOOL => named(&["true", "false"], false),
        BOARD => named(&["board", "basic"], false),
        SNIPPET => SNIPPETS
            .iter()
            .filter(|(name, ..)| name.starts_with(query) && (*name != "frontmatter" || at == 0))
            .map(|(name, title, body)| {
                Item::fixed(format!("/{name}"), tr(title).to_string(), body.to_string())
            })
            .collect(),
        _ => {
            let q = query.to_ascii_lowercase();
            let mut hits: Vec<_> = iron_sheets_md::emoji_shortcodes()
                .filter(|(c, _)| c.contains(&*q))
                .collect();
            hits.sort_by_key(|(c, _)| (!c.starts_with(&*q), c.len()));
            hits.truncate(limit);
            hits.into_iter()
                .map(|(c, e)| Item::fixed(format!("{e} :{c}:"), String::new(), format!(":{c}:")))
                .collect()
        }
    }
}
