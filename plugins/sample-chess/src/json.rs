pub fn field(s: &str, key: &str) -> Option<usize> {
    let pat = format!("\"{key}\":");
    s.find(&pat).map(|i| i + pat.len())
}

pub fn str_field(s: &str, key: &str) -> Option<String> {
    Some(string_at(s, field(s, key)?)?.0)
}

pub fn num_at(s: &str, at: usize) -> Option<u64> {
    let digits: String = s
        .get(at..)?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

pub fn string_at(s: &str, at: usize) -> Option<(String, usize)> {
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

pub fn q(s: &str) -> String {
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
        assert_eq!(
            str_field(r#"{"type":"save","path":"x.md"}"#, "path").as_deref(),
            Some("x.md")
        );
        assert_eq!(num_at(r#"{"version":42}"#, 11), Some(42));
    }
}
