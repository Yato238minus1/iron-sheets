use super::ends::{MARKS, PORT, SIDES};
use super::layouts::{CYCLE, GRID, LAYOUTS, SEQUENCE};
use super::newer::NUMBERS;
use super::rewrite::MAX_NESTED;
use super::tree::{Item as Part, Key, Map, Path, Seg, Span, Val, parse};
use d2_rs_core::ast::keywords::{
    COMPOSITE_RESERVED_KEYWORDS, SIMPLE_RESERVED_KEYWORDS, is_reserved_keyword,
};
use std::collections::{BTreeMap, BTreeSet};

const BOARDS: [&str; 3] = ["layers", "scenarios", "steps"];
const HOLDERS: [&str; 7] = [
    "style",
    "vars",
    "classes",
    "layout",
    "shape",
    "fill-pattern",
    "d2-config",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub insert: String,
    pub detail: String,
}

impl Item {
    fn new(label: &str, detail: &str) -> Self {
        Item {
            label: label.to_string(),
            insert: label.to_string(),
            detail: detail.to_string(),
        }
    }
}

#[derive(Default)]
struct Names {
    shapes: BTreeMap<Vec<String>, BTreeSet<String>>,
    classes: BTreeSet<String>,
    boards: Vec<String>,
    scope: Vec<String>,
}

fn shown(s: &Seg) -> String {
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | ' ');
    if s.text.chars().all(plain) && !is_reserved_keyword(&s.text.to_lowercase()) {
        s.text.clone()
    } else {
        format!("\"{}\"", s.text.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn reserved(s: &Seg) -> bool {
    !s.quoted
        && (is_reserved_keyword(&s.text.to_lowercase()) || s.text.eq_ignore_ascii_case("layout"))
}

impl Names {
    fn path(&mut self, base: &[String], p: &Path) -> Option<Vec<String>> {
        if base.len() + p.segs.len() > MAX_NESTED {
            return None;
        }
        let mut at = base.to_vec();
        for s in &p.segs {
            if s.text == "_" && !s.quoted {
                at.pop();
                continue;
            }
            if reserved(s) || s.text.contains('*') || s.text.is_empty() {
                return None;
            }
            let name = shown(s);
            self.shapes
                .entry(at.clone())
                .or_default()
                .insert(name.clone());
            at.push(name);
        }
        Some(at)
    }

    fn walk(&mut self, m: &Map, base: &[String], caret: usize) {
        for k in m.keys().filter(|k| !k.filter) {
            for e in &k.edges {
                self.path(base, &e.src);
                self.path(base, &e.dst);
            }
            if !k.edges.is_empty() {
                continue;
            }
            if k.is("classes") {
                let names = k.map().into_iter().flat_map(Map::keys);
                self.classes
                    .extend(names.filter_map(|k| k.path.segs.first().map(shown)));
                continue;
            }
            let here = self.path(base, &k.path);
            if let (Some(at), Some(inner)) = (here, k.map()) {
                if inside(inner, caret) {
                    self.scope.clone_from(&at);
                }
                self.walk(inner, &at, caret);
            }
        }
    }
}

fn inside(m: &Map, at: usize) -> bool {
    m.span.start < at && at <= m.span.end
}

fn boards_of(m: &Map) -> impl Iterator<Item = (String, &Key)> {
    let of = |k: &'_ Key| BOARDS.iter().find(|b| k.is(b)).map(|b| (*b).to_string());
    m.keys()
        .filter_map(move |k| Some((of(k)?, k.map()?)))
        .flat_map(|(kind, m)| {
            m.keys()
                .filter_map(move |b| Some((format!("{kind}.{}", shown(b.path.segs.first()?)), b)))
        })
}

fn board_names(m: &Map, before: &str, depth: usize, out: &mut Vec<String>) {
    for (name, k) in boards_of(m) {
        let name = format!("{before}{name}");
        if let (Some(inner), true) = (k.map(), depth < 8) {
            board_names(inner, &format!("{name}."), depth + 1, out);
        }
        out.push(name);
    }
}

fn names(root: &Map, caret: usize) -> Names {
    let mut board = root;
    let mut nested = false;
    while let Some(m) = boards_of(board)
        .filter_map(|(_, k)| k.map())
        .find(|m| inside(m, caret))
    {
        board = m;
        nested = true;
    }
    let mut out = Names::default();
    out.walk(root, &[], usize::MAX);
    if nested {
        out.shapes.clear();
    }
    out.walk(board, &[], caret);
    board_names(board, "", 0, &mut out.boards);
    out.boards.sort();
    if nested {
        out.boards.push("_".into());
    }
    out
}

fn options(holder: &str, kind: Option<&str>) -> Vec<&'static str> {
    let all = [
        ("grid", &GRID[..]),
        ("sequence", &SEQUENCE),
        ("cycle", &CYCLE),
    ];
    match holder {
        "layout" => {
            let own = all.iter().filter(|(k, _)| kind.is_none_or(|w| w == *k));
            own.flat_map(|(_, names)| names.iter().copied()).collect()
        }
        "shape" if kind.is_none_or(|k| k == PORT) => vec!["side", "icon"],
        "fill-pattern" => vec!["color"],
        "d2-config" => vec!["title", "description"],
        _ => Vec::new(),
    }
}

fn values(holder: &str, key: &str) -> Vec<&'static str> {
    match (holder, key) {
        (_, "layout") => LAYOUTS.to_vec(),
        (_, "shape") => vec![PORT],
        (_, "width" | "height") => vec!["fit"],
        ("layout", "flow") => vec!["row", "column"],
        ("layout", "widths" | "heights") => vec!["auto", "equal", "fit"],
        ("layout", "start") => vec!["auto", "top", "right", "bottom", "left"],
        ("layout" | "shape", "numbered") => [&["true", "false"], &NUMBERS[..]].concat(),
        ("layout", "mirrored") => vec!["true", "false"],
        ("shape", "side") => SIDES.to_vec(),
        ("shape", "icon") => MARKS.to_vec(),
        _ => Vec::new(),
    }
}

fn in_text(m: &Map, text: &str, word: usize, at: usize) -> bool {
    fn texts<'v>(v: &'v Val, out: &mut Vec<&'v Span>) {
        match v {
            Val::Scalar(s) => out.push(&s.span),
            Val::Array(_, all) => all.iter().for_each(|v| texts(v, out)),
            Val::Null(s) | Val::Other(s) => out.push(s),
            Val::Map(_) => {}
        }
    }
    let over = |s: &Span| {
        let after = text.get(s.end..at);
        s.start < word && after.is_none_or(|t| t.chars().all(|c| matches!(c, ' ' | '\t')))
    };
    m.items.iter().any(|i| match i {
        Part::Comment(s) => s.start < at && at <= s.end,
        Part::Key(k) => {
            let mut all = Vec::new();
            let values = [&k.primary, &k.value].into_iter().flatten();
            values.clone().for_each(|v| texts(v, &mut all));
            let last = k.value.as_ref().filter(|v| v.text().is_some());
            let last = last.map(|v| v.span().start..k.span.end);
            all.into_iter().chain(&last).any(over)
                || values
                    .filter_map(Val::map)
                    .any(|m| in_text(m, text, word, at))
        }
        _ => false,
    })
}

fn token(head: &str) -> usize {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '"');
    let mut at = head.len();
    for (i, c) in head.char_indices().rev() {
        let arrow = c == '-' && (head[..i].ends_with(['-', '<']) || head[i..].starts_with("->"));
        if !part(c) || arrow {
            break;
        }
        at = i;
    }
    at
}

pub fn complete(text: &str, caret: usize, files: &[String]) -> Option<(usize, Vec<Item>)> {
    let head = text.get(..caret)?;
    let start = token(head);
    let line = head[..start].rfind(['\n', ';']).map_or(0, |i| i + 1);
    let before = head[line..start].trim();
    if before.contains('#') || before.contains('|') {
        return None;
    }
    if before.ends_with('@') {
        let items = files.iter().map(|f| Item::new(f, ""));
        return Some((start, items.collect()));
    }
    let typed = &head[start..];
    let from = start + typed.rfind('.').map_or(0, |i| i + 1);
    let mut out: Vec<Item> = Vec::new();
    let key = before.strip_suffix(':').map(|k| {
        let path = k.rsplit(['{', ' ']).next().unwrap_or(k);
        let (above, last) = path.rsplit_once('.').unwrap_or(("", path));
        let above = above.rsplit('.').next().unwrap_or_default();
        (above.to_lowercase(), last.to_lowercase())
    });
    let clean = format!("{}{}", &text[..from], &text[caret..]);
    let (row, column) = (
        text[..from].matches('\n').count(),
        from - text[..from].rfind('\n').map_or(0, |i| i + 1),
    );
    let known = || {
        d2_rs_editor::completion_items(&clean, row, column, d2_rs_editor::PositionEncoding::Utf8)
            .into_iter()
            .filter(|i| !i.insert_text.is_empty())
            .map(|i| Item {
                label: i.label,
                insert: i.insert_text,
                detail: i.detail,
            })
    };
    let root = parse(&clean);
    if in_text(&root, &clean, start, from) {
        return None;
    }
    let plain = |k: &str| !matches!(k, "link" | "near" | "center" | "class");
    if from > start && key.as_ref().is_some_and(|(_, k)| plain(k)) {
        return None;
    }
    let all = names(&root, from);
    let (holder, kind) = holder(&root, from).unwrap_or_default();
    match key.as_ref().map(|(above, key)| (above, key.as_str())) {
        Some((_, "link")) => {
            let boards = all.boards.iter().filter(|b| b.starts_with(typed));
            out.extend(boards.map(|b| Item::new(b, "")));
            return Some((start, out));
        }
        Some((_, "class")) => out.extend(all.classes.iter().map(|c| Item::new(c, ""))),
        Some((above, k)) => {
            let above = if above.is_empty() { &holder } else { above };
            out.extend(known());
            out.extend(values(above, k).into_iter().map(|v| Item::new(v, "")));
            let names = match (above.as_str(), k) {
                (_, "near") => all.shapes.get(&[][..]),
                ("layout", "center") => all.shapes.get(&all.scope),
                _ => None,
            };
            out.extend(names.into_iter().flatten().map(|s| Item::new(s, "")));
        }
        None => {
            let parts = typed[..from - start].trim_end_matches('.');
            let mut at = all.scope.clone();
            for p in parts.split('.').filter(|p| !p.is_empty()) {
                if p == "_" {
                    at.pop();
                } else {
                    at.push(p.to_string());
                }
            }
            let last = parts.rsplit('.').next().unwrap_or_default().to_lowercase();
            let arrow = before.ends_with(['>', '-', '<']);
            let holds = HOLDERS.contains(&holder.as_str());
            let (dotted, named) = (!last.is_empty(), COMPOSITE_RESERVED_KEYWORDS);
            let closed = holds || named.contains(&last.as_str());
            if dotted || !holds {
                let own = all.shapes.get(&at).into_iter().flatten();
                out.extend(own.map(|s| Item::new(s, "")));
            }
            let options = match dotted {
                true => options(&last, None),
                false => options(&holder, kind.as_deref()),
            };
            out.extend(options.into_iter().map(|o| Item::new(o, "")));
            out.extend(known());
            if !closed && !arrow {
                let words = SIMPLE_RESERVED_KEYWORDS
                    .iter()
                    .chain(COMPOSITE_RESERVED_KEYWORDS)
                    .chain(&["layout"]);
                out.extend(words.map(|w| Item::new(w, "")));
            }
            if arrow && dotted && in_sequence(&root, from) {
                out.extend(["create", "delete"].map(|w| Item::new(w, "")));
            }
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|i| seen.insert(i.label.clone()));
    Some((from, out))
}

fn holder(m: &Map, at: usize) -> Option<(String, Option<String>)> {
    let k = m.keys().find(|k| k.map().is_some_and(|m| inside(m, at)))?;
    let path = if k.edges.is_empty() {
        &k.path
    } else {
        &k.edge_path
    };
    let own = || {
        let kind = k.primary.as_ref().and_then(Val::text);
        let name = path.last().unwrap_or_default();
        (name.to_lowercase(), kind.map(str::to_lowercase))
    };
    k.map().and_then(|m| holder(m, at)).or_else(|| Some(own()))
}

fn in_sequence(m: &Map, at: usize) -> bool {
    let text = |k: &Key| {
        k.text()
            .unwrap_or_default()
            .replace('_', "-")
            .to_lowercase()
    };
    let is = |k: &Key| match k.path.last() {
        Some("layout") => text(k) == "sequence",
        Some("shape") => text(k) == "sequence-diagram",
        _ => false,
    };
    let mut inner = m.keys().filter_map(Key::map).filter(|m| inside(m, at));
    m.keys().any(is) || inner.any(|m| in_sequence(m, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Vec<String> {
        let caret = text.find('¦').unwrap();
        let text = text.replace('¦', "");
        let files = ["lib/x".to_string(), "../y".to_string()];
        let Some((from, items)) = complete(&text, caret, &files) else {
            return vec!["-".into()];
        };
        let typed = text[from..caret].to_lowercase();
        items
            .into_iter()
            .map(|i| i.label)
            .filter(|l| l.to_lowercase().starts_with(&typed))
            .collect()
    }

    #[test]
    fn values_and_styles_come_from_the_library() {
        assert!(at("a: { shape: cyl¦ }").contains(&"cylinder".to_string()));
        assert!(at("a.shape: ¦").contains(&"cloud".to_string()));
        assert!(at("a.style.¦").contains(&"opacity".to_string()));
        assert!(at("a: {\n  style: {\n    st¦\n  }\n}").contains(&"stroke-width".to_string()));
        assert!(at("a.style.animated: ¦").contains(&"true".to_string()));
        assert_eq!(at("x.layout: g¦"), ["grid"]);
    }

    #[test]
    fn names_of_this_file_are_offered_where_they_mean_something() {
        assert_eq!(at("alpha: { beta }\nx -> al¦"), ["alpha"]);
        assert_eq!(at("alpha: { beta }\nx -> alpha.¦"), ["beta"]);
        assert_eq!(at("alpha: { beta; be¦ }\nbetter"), ["beta"]);
        assert_eq!(at("alpha: { beta }\nx: { a -> _.alp¦ }"), ["alpha"]);
        assert_eq!(at("\"a.b\" -> c\nz -> \"¦"), ["\"a.b\""]);
        assert_eq!(
            at("classes: { hot: { style.fill: red } }\na.class: ¦"),
            ["hot"]
        );
        assert!(at("sh¦").contains(&"shape".to_string()));
        assert!(at("alpha\na -> sh¦").is_empty());
    }

    #[test]
    fn newer_words_are_offered_where_they_belong() {
        assert_eq!(at("x.layout: c¦"), ["cycle"]);
        assert_eq!(
            at("x: {\n  layout: cycle {\n    ¦\n  }\n}"),
            ["center", "start"]
        );
        assert_eq!(at("layout: grid { ma¦ }\nmat"), ["map"]);
        assert_eq!(at("layout.fl¦"), ["flow"]);
        assert_eq!(at("x.layout.flow: ¦"), ["row", "column"]);
        assert_eq!(at("layout: cycle {start: to¦}"), ["top"]);
        assert_eq!(at("a; b\nlayout: cycle {center: ¦}"), ["a", "b"]);
        assert_eq!(at("layout: sequence {numbered: t¦}"), ["true", "tinted"]);
        assert_eq!(at("x.p: {shape: po¦}"), ["port"]);
        assert_eq!(at("x.p: {shape: port {¦}}"), ["side", "icon"]);
        assert_eq!(at("x.p.shape.side: l¦"), ["left"]);
        assert_eq!(
            at("x.p: {shape: port {icon: ¦}}"),
            ["square", "tab", "none"]
        );
        assert_eq!(at("a.style.fill-pattern: dots {¦}"), ["color"]);
        assert_eq!(at("layout: grid\na.width: ¦"), ["fit"]);
        assert_eq!(at("layout: sequence\na -> db.¦"), ["create", "delete"]);
        let inner = "x: {shape: sequence-diagram; a -> db.cr¦}";
        assert_eq!(at(inner), ["create"]);
        assert!(at("a -> db.cr¦").is_empty());
        assert_eq!(at("vars: {d2-config: {ti¦}}"), ["title"]);
        assert!(at("a: {shape: image {¦}}").contains(&"fit".to_string()));
        assert_eq!(at("alpha -> b\n(alpha -> b)[0] -> al¦"), ["alpha"]);
        assert_eq!(at("x: {alpha -> b; (alpha -> b)[0] -> c; al¦}"), ["alpha"]);
    }

    #[test]
    fn links_offer_boards_and_imports_offer_files() {
        let boards = "a.link: ¦\nlayers: { one: { b; layers: { two: { c } } } }";
        assert_eq!(at(boards), ["layers.one", "layers.one.layers.two"]);
        assert_eq!(
            at("layers: { one: { b.link: ¦; steps: { s: { c } } } }"),
            ["steps.s", "_"]
        );
        assert_eq!(at("x: @¦"), ["lib/x", "../y"]);
        assert_eq!(at("...@lib/¦"), ["lib/x"]);
    }

    #[test]
    fn comments_and_block_texts_get_nothing() {
        assert_eq!(at("# sh¦"), ["-"]);
        for text in [
            "a: |md sh¦ |",
            "a: |md\n  # Title\n  sh¦\n|\nb",
            "a: |||md\n  sh¦\n|||",
            "x: {a: |md\n  sh¦\n|}",
            "\"\"\"\nsh¦\n\"\"\"\na",
            "a: sign in¦",
            "a: data source¦",
            "database\napi: reads data¦",
            "a -> b: sends data¦\ndatabase",
            "a: Done.¦",
            "x: {a: two wo¦}",
            "title: ${app} in¦",
            "a: Users [new] in¦",
            "a: \"see this; go d¦",
            "a: \"see this; go d¦\"\nb",
            "bob's: sign in¦",
            "it's: sign in¦\nb: {c}",
            "a -> b: it's a st¦",
            "a: [one; two wo¦]",
            "a: two ¦\nb",
        ] {
            assert_eq!(at(text), ["-"], "{text}");
        }
        assert_eq!(at("alpha\n\"b: c\" -> al¦"), ["alpha"]);
        assert_eq!(at("alpha\na: Users; al¦"), ["alpha"]);
        assert_eq!(at("alpha\nbob's -> al¦"), ["alpha"]);
        assert_eq!(at("alpha\na: two words {b -> _.al¦}"), ["alpha"]);
        assert_eq!(at("alpha: \"x\ny\"\nb -> al¦"), ["alpha"]);
        for (i, _) in "ä: {é -> \"b¦".char_indices() {
            let _ = complete("ä: {é -> \"b", i, &[]);
        }
    }
}
