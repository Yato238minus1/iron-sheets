use super::rewrite::layout_at;
use super::tree::{Key, Map, parse};
use d2_rs_core::ast::keywords::is_reserved_keyword;
use iron_sheets_core::links::Heading;

const MAX_DEPTH: usize = 32;

fn is_board(name: &str) -> bool {
    matches!(name, "layers" | "scenarios" | "steps")
}

pub fn outline(text: &str) -> Vec<Heading> {
    if text.len() > super::MAX_AT_ONCE {
        return Vec::new();
    }
    let lines: Vec<usize> = text.match_indices('\n').map(|(i, _)| i).collect();
    let mut out = Vec::new();
    walk(&parse(text), 1, &lines, &mut out);
    out
}

fn has_shapes(m: &Map) -> bool {
    m.keys().any(|k| {
        !k.filter
            && layout_at(k).is_none()
            && (!k.edges.is_empty()
                || k.path
                    .segs
                    .first()
                    .is_some_and(|s| s.quoted || !is_reserved_keyword(&s.text.to_lowercase())))
    })
}

fn walk(m: &Map, level: usize, lines: &[usize], out: &mut Vec<Heading>) {
    if level > MAX_DEPTH {
        return;
    }
    let add = |k: &Key, at: usize, text: String, out: &mut Vec<Heading>| {
        let line = lines.partition_point(|&n| n < at) as u32;
        out.push(Heading {
            level: level.min(255) as u8,
            text: match k.text().filter(|t| !t.trim().is_empty() && *t != text) {
                Some(label) => format!("{text}: {}", label.lines().next().unwrap_or("")),
                None => text,
            },
            line,
        });
    };
    let shape = |k: &&Key| !k.filter && k.edges.is_empty() && layout_at(k).is_none();
    for k in m.keys().filter(shape) {
        let (Some(map), Some(first)) = (k.map(), k.path.segs.first()) else {
            continue;
        };
        let name = first.text.to_lowercase();
        let path: Vec<&str> = k.path.segs.iter().map(|s| s.text.as_str()).collect();
        if !first.quoted && k.path.segs.len() == 1 && is_board(&name) {
            for b in map.keys().filter(|b| b.edges.is_empty() && !b.filter) {
                let board: Vec<&str> = b.path.segs.iter().map(|s| s.text.as_str()).collect();
                add(b, b.span.start, format!("{name}.{}", board.join(".")), out);
                if let Some(inner) = b.map() {
                    walk(inner, level + 1, lines, out);
                }
            }
        } else if first.quoted || !is_reserved_keyword(&name) {
            if path.iter().any(|p| p.contains('*')) || !has_shapes(map) {
                continue;
            }
            let table = map
                .get("shape")
                .and_then(Key::text)
                .is_some_and(|s| matches!(s, "class" | "sql_table" | "sql-table"));
            add(k, k.span.start, path.join("."), out);
            if !table {
                walk(map, level + 1, lines, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::outline;

    #[test]
    fn containers_and_boards_are_the_outline() {
        let src = "# note\nvars: { d2-config: { pad: 1 } }\na -> b\nnet: Network {\n  web: { shape: circle }\n  \"in ner\": {\n    x -> y\n  }\n  t: { shape: sql_table; id: int }\n}\n**: { style.fill: red }\nlayers: {\n  one: {\n    c: { d }\n  }\n  two.sub: { e }\n}\nsteps: {\n  s1: { f }\n}\n";
        let got: Vec<(u8, String, u32)> = outline(src)
            .into_iter()
            .map(|h| (h.level, h.text, h.line))
            .collect();
        let want = [
            (1, "net: Network", 3),
            (2, "in ner", 5),
            (2, "t", 8),
            (1, "layers.one", 12),
            (2, "c", 13),
            (1, "layers.two.sub", 15),
            (1, "steps.s1", 18),
        ];
        let want: Vec<(u8, String, u32)> =
            want.iter().map(|w| (w.0, w.1.to_string(), w.2)).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn newer_connections_do_not_hide_what_follows() {
        let src = "net: {\n  a -> b\n  (a -> b)[0] -> c: note {style.stroke: red}\n  sub: { x }\n}\n(net.a -> net.b)[0] -> [d; e]\nend: { y }\n";
        let got: Vec<_> = outline(src).into_iter().map(|h| (h.text, h.line)).collect();
        let want = [("net", 0), ("sub", 3), ("end", 6)];
        assert_eq!(got, want.map(|(t, l)| (t.to_owned(), l)));
    }

    #[test]
    fn layouts_are_no_containers() {
        let src = "layout: grid { rows: 2 }\nk: { layout.map: | a | }\nm: { layout: { gap: 1 }; a }\nlayout: { x }\n";
        let got: Vec<_> = outline(src).into_iter().map(|h| (h.text, h.line)).collect();
        assert_eq!(got, [("m".to_owned(), 2)]);
    }

    #[test]
    fn a_broken_file_keeps_what_the_parser_understood() {
        assert_eq!(outline("net: {\n  a -> b\n")[0].text, "net");
        assert!(outline("x: {{{ \u{0} |md").len() < 3);
        assert!(outline("").is_empty());
        let long = |n: usize| format!("net: {{\n  a -> b\n}}\n{}", " ".repeat(n));
        assert_eq!(outline(&long(1000)).len(), 1);
        assert!(outline(&long(super::super::MAX_AT_ONCE)).is_empty());
    }
}
