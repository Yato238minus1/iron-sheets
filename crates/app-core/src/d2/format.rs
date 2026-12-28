use super::arrange::map_rows;
use super::layouts::OLD_MAP;
use super::rewrite::{LIST, LIST_END, hidden, shown};
use super::tree::{Map, Span, parse};
use crate::i18n::tr;
use d2_rs_core::ast::{Child, Shared};

const WIDE: [std::ops::RangeInclusive<char>; 8] = [
    '\u{1100}'..='\u{115f}',
    '\u{2e80}'..='\u{a4cf}',
    '\u{ac00}'..='\u{d7a3}',
    '\u{f900}'..='\u{faff}',
    '\u{fe30}'..='\u{fe6f}',
    '\u{ff00}'..='\u{ff60}',
    '\u{1f300}'..='\u{1faff}',
    '\u{20000}'..='\u{3fffd}',
];

const NO_TAG: &str = "d2-map-\u{2063}";

fn wide(text: &str) -> usize {
    let one = |c: char| 1 + usize::from(WIDE.iter().any(|r| r.contains(&c)));
    text.chars().map(one).sum()
}

fn in_columns(rows: &[Vec<Option<String>>]) -> Vec<String> {
    let name = |c: &Option<String>| c.as_deref().unwrap_or("_").to_owned();
    let count = rows.first().map_or(0, Vec::len);
    let wides: Vec<usize> = (0..count)
        .map(|i| rows.iter().map(|r| wide(&name(&r[i]))).max().unwrap_or(0))
        .collect();
    let line = |row: &Vec<Option<String>>| {
        let cells = row.iter().zip(&wides).map(|(c, most)| {
            let name = name(c);
            format!("{name}{}", " ".repeat(most - wide(&name) + 2))
        });
        cells.collect::<String>().trim_end().to_owned()
    };
    rows.iter().map(line).collect()
}

fn laid_out(map: &str) -> Option<String> {
    let own: Vec<&str> = map.lines().collect();
    let [first, rows @ .., last] = &own[..] else {
        return None;
    };
    let bars = |l: &str| l.trim().chars().all(|c| c == '|');
    let plain = rows.iter().all(|r| !r.contains(['"', '\'', '#']));
    if !bars(first) || !bars(last) || !plain {
        return None;
    }
    let lines = in_columns(&map_rows(&rows.join("\n")).ok()?).join("\n");
    Some(format!("{}\n{lines}\n{last}", first.trim_end()))
}

fn grid_maps(m: &Map, layout: bool, text: &str, out: &mut Vec<(Span, String)>) {
    for k in m.keys().filter(|k| k.edges.is_empty() && !k.filter) {
        let map =
            k.path.is(&[OLD_MAP]) || k.path.is(&["layout", "map"]) || layout && k.path.is(&["map"]);
        if let Some(v) = k.value.as_ref().filter(|v| map && v.text().is_some()) {
            let span = v.span();
            let own = &text[span.clone()];
            let bars = own.len() - own.trim_start_matches('|').len();
            if bars > 0 && own[bars..].starts_with(char::is_whitespace) {
                let new = laid_out(own).unwrap_or_else(|| own.to_owned());
                out.push((span, format!("{}{NO_TAG}{}", &new[..bars], &new[bars..])));
            }
        }
        if let Some(m) = k.map() {
            grid_maps(m, k.path.is(&["layout"]), text, out);
        }
    }
}

pub fn format(text: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(text.to_string());
    }
    if text.contains(LIST) && text.contains(LIST_END) {
        return Err(tr("the text holds signs that only iron sheets writes").into());
    }
    let (hidden, names) = hidden(text);
    let mut maps = Vec::new();
    grid_maps(&parse(&hidden), false, &hidden, &mut maps);
    let mut hidden = hidden;
    for (span, new) in maps.into_iter().rev() {
        hidden.replace_range(span, &new);
    }
    let parsed = d2_rs_language::parse("", hidden.as_bytes(), None);
    if let Some(e) = parsed.error {
        return Err(e.to_string());
    }
    let out = d2_rs_language::format::format(&Child::Map(Shared::new(parsed.map)));
    let out = String::from_utf8(out).map_err(|e| e.to_string())?;
    let mut out = shown(&out.replace(NO_TAG, ""), &names);
    if text.ends_with('\n') && !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

pub fn follow(old: &str, new: &str, at: usize) -> usize {
    let mark = |c: &char| c.is_alphanumeric();
    let head = old.get(..at).unwrap_or(old);
    let n = head.chars().filter(mark).count();
    let ends = head.chars().next_back().is_none_or(|c| mark(&c));
    let mut seen = 0;
    for (i, c) in new.char_indices() {
        if seen == n && (ends || mark(&c)) {
            return i;
        }
        seen += usize::from(mark(&c));
    }
    new.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_is_set_out_by_the_library() {
        let f = |t: &str| format(t).unwrap();
        assert_eq!(f("a->b:hi\n"), "a -> b: hi\n");
        assert_eq!(f("x:{a;b}\n# c\n"), "x: {a; b}\n# c\n");
        assert_eq!(f(""), "");
        assert!(format("a: {").is_err());
    }

    #[test]
    fn the_map_of_a_grid_stands_in_columns() {
        for (src, want) in [
            (
                "g: {layout: grid {map: |\na b\n\nlong _ \n| ; gap: 5}}\n",
                "g: {\n  layout: grid {\n    map: |\n      a     b\n      long  _\n    |\n    gap: 5\n  }\n}\n",
            ),
            (
                "grid-map: ||\na   b\nc   d\n||\n",
                "grid-map: ||\n  a  b\n  c  d\n||\n",
            ),
            (
                "layout: grid\nlayout.map: |\nünï   ab\n_   日本\n|\n",
                "layout: grid\nlayout.map: |\n  ünï  ab\n  _    日本\n|\n",
            ),
            (
                "layout.map: |\n  \"x y\"   b # no\n|\n",
                "layout.map: |\n  \"x y\"   b # no\n|\n",
            ),
        ] {
            assert_eq!(format(src).unwrap(), want);
            assert_eq!(format(want).unwrap(), want, "and stays so");
        }
    }

    #[test]
    fn lists_of_endpoints_survive() {
        assert_eq!(format("a->[b; c]:hi").unwrap(), "a -> [b; c]: hi\n");
        assert_eq!(format("[a;b]->c\nd").unwrap(), "[a;b] -> c\nd\n");
        assert_eq!(
            format("[\n  a # x\n  b\n]->c").unwrap(),
            "[\n  a # x\n  b\n] -> c\n"
        );
    }

    #[test]
    fn the_caret_stays_at_its_letter() {
        let (old, new) = ("a->b:hi\n  c", "a -> b: hi\nc\n");
        for word in ["b", "hi", "c"] {
            let (o, n) = (old.find(word).unwrap(), new.find(word).unwrap());
            assert_eq!(follow(old, new, o), n, "{word}");
            assert_eq!(follow(old, new, o + word.len()), n + word.len(), "{word}");
        }
    }
}
