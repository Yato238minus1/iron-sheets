#![deny(unsafe_code)]

const MAX_NOTES: usize = 200;

iron_sheets_plugin_sdk::export!(handle, "../plugin.toml");

fn handle(ev: &str) -> String {
    match str_field(ev, "type").as_deref() {
        Some("command") if str_field(ev, "cmd").as_deref() == Some("count") => count(ev),
        Some("save") => {
            let path = str_field(ev, "path").unwrap_or_default();
            iron_sheets_plugin_sdk::request(&format!(r#"{{"type":"log","text":{}}}"#, q(&format!("saved {path}"))));
            panel()
        }
        Some("start" | "index_changed") => panel(),
        Some("decorate") => decorate(ev),
        _ => "{}".into(),
    }
}

fn count(ev: &str) -> String {
    let active = field(ev, "active").map(|i| &ev[i..]).filter(|a| !a.starts_with("null"));
    let text = active
        .and_then(|a| str_field(a, "path"))
        .and_then(|p| iron_sheets_plugin_sdk::request(&format!(r#"{{"type":"read_note","path":{}}}"#, q(&p))))
        .and_then(|a| Some(string_at(&a, 0)?.0));
    let toast = match text {
        Some(t) => format!("{} words (saved text)", t.split_whitespace().count()),
        None => "Open a saved note to count its words".into(),
    };
    format!(r#"{{"toast":{}}}"#, q(&toast))
}

fn panel() -> String {
    let mut rows = Vec::new();
    match iron_sheets_plugin_sdk::request(r#"{"type":"list_notes"}"#) {
        None => rows.push(r#"{"text":"The index is not ready yet"}"#.to_string()),
        Some(list) => {
            let mut at = 0;
            for _ in 0..MAX_NOTES {
                let Some((path, i)) = field(&list[at..], "path").and_then(|p| string_at(&list, at + p)) else {
                    break;
                };
                let (title, end) = field(&list[i..], "title")
                    .and_then(|t| string_at(&list, i + t))
                    .unwrap_or((String::new(), i));
                at = end;
                let req = format!(r#"{{"type":"read_note","path":{}}}"#, q(&path));
                let todos = iron_sheets_plugin_sdk::request(&req).and_then(|a| string_at(&a, 0)).map_or(0, |t| t.0.matches("TODO").count());
                if todos > 0 {
                    let text: String = format!("{title} ({todos})").chars().take(200).collect();
                    rows.push(format!(r#"{{"text":{},"path":{}}}"#, q(&text), q(&path)));
                }
            }
        }
    }
    format!(r#"{{"panel":{{"title":"Notes with TODO","rows":[{}]}}}}"#, rows.join(","))
}

fn decorate(ev: &str) -> String {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(k) = field(&ev[at..], "key") {
        let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).collect::<String>();
        let key = digits(&ev[at + k..]);
        let Some((text, i)) = field(&ev[at + k..], "text").and_then(|t| string_at(ev, at + k + t)) else {
            break;
        };
        let end = ev[i..].find("]}").map_or(ev.len(), |e| i + e);
        let nums: Vec<usize> = ev[i..end].split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
        let skip: Vec<&[usize]> = nums.chunks(2).collect();
        let decos: Vec<String> = text
            .match_indices("TODO")
            .map(|(a, _)| (a, a + 4))
            .filter(|&(a, b)| !skip.iter().any(|s| s.len() == 2 && a < s[1] && s[0] < b))
            .map(|(a, b)| format!(r#"{{"range":[{a},{b}],"style":"highlight"}}"#))
            .collect();
        if !decos.is_empty() {
            out.push(format!(r#"{{"key":{key},"decos":[{}]}}"#, decos.join(",")));
        }
        at = end;
    }
    format!(r#"{{"decorations":[{}]}}"#, out.join(","))
}

fn field(s: &str, key: &str) -> Option<usize> {
    let pat = format!("\"{key}\":");
    s.find(&pat).map(|i| i + pat.len())
}

fn str_field(s: &str, key: &str) -> Option<String> {
    Some(string_at(s, field(s, key)?)?.0)
}

fn string_at(s: &str, at: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut chars = s.get(at..)?.strip_prefix('"')?.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, at + 2 + i)),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'u' => {
                    let hex: String = (0..4).filter_map(|_| chars.next().map(|c| c.1)).collect();
                    let code = u32::from_str_radix(&hex, 16).ok()?;
                    out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    None
}

fn q(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_strings_round_trip() {
        let s = "a \"q\" \\ ü\n\u{1}";
        assert_eq!(string_at(&q(s), 0), Some((s.to_string(), q(s).len())));
        assert_eq!(str_field(r#"{"type":"save","path":"x.md"}"#, "path").as_deref(), Some("x.md"));
    }

    #[test]
    fn decorates_todo_outside_skipped_ranges() {
        let ev = r#"{"type":"decorate","items":[{"key":18446744073709551615,"text":"TODO \"x\" TODO","skip":[[0,2]]},{"key":7,"text":"none","skip":[]}]}"#;
        assert_eq!(
            decorate(ev),
            r#"{"decorations":[{"key":18446744073709551615,"decos":[{"range":[9,13],"style":"highlight"}]}]}"#
        );
    }

    #[test]
    fn unknown_events_get_an_empty_reply() {
        assert_eq!(handle(r#"{"type":"panel_row","row":1}"#), "{}");
    }
}
