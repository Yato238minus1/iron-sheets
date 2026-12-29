use super::catalog::{DE_FTL, EN_FTL, Table, english, parse, vars};
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

struct Key {
    text: String,
    one: Option<String>,
    file: String,
    at: String,
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some('\n') => {
                while it.peek().is_some_and(|c| c.is_whitespace()) {
                    it.next();
                }
            }
            Some('u') => {
                let hex: String = it.by_ref().skip(1).take_while(|c| *c != '}').collect();
                if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(c);
                }
            }
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn scan() -> Vec<Key> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir");
    let lit = r#""((?:[^"\\]|\\.)*)""#;
    let one = regex::Regex::new(&format!(r"\btr(?:_noop!)?\(\s*{lit}\s*,?\s*\)")).expect("re");
    let two = regex::Regex::new(&format!(r"\btrn\(\s*{lit}\s*,\s*{lit}")).expect("re");
    let raw = regex::Regex::new(r#"\btrn?(?:_noop!)?\(\s*r#*""#).expect("re");
    let own = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("i18n");
    let mut files = Vec::new();
    for c in std::fs::read_dir(crates).expect("crates dir").flatten() {
        rust_files(&c.path().join("src"), &mut files);
    }
    files.retain(|f| !f.starts_with(&own));
    files.sort();
    let mut keys = Vec::new();
    for f in files {
        let src = std::fs::read_to_string(&f).expect("read source");
        let rel = f.strip_prefix(crates).unwrap_or(&f);
        let file = format!("crates/{}", rel.to_string_lossy().replace('\\', "/"));
        let at = |pos: usize| format!("{file}:{}", src[..pos].matches('\n').count() + 1);
        if let Some(m) = raw.find(&src) {
            panic!(
                "{}: tr/trn/tr_noop! take a plain string literal, not a raw string",
                at(m.start())
            );
        }
        let mut found: Vec<(usize, Key)> = one
            .captures_iter(&src)
            .map(|c| {
                let m = c.get(0).expect("match");
                let k = Key {
                    text: unescape(&c[1]),
                    one: None,
                    file: file.clone(),
                    at: at(m.start()),
                };
                (m.start(), k)
            })
            .collect();
        found.extend(two.captures_iter(&src).map(|c| {
            let m = c.get(0).expect("match");
            let k = Key {
                text: unescape(&c[2]),
                one: Some(unescape(&c[1])),
                file: file.clone(),
                at: at(m.start()),
            };
            (m.start(), k)
        }));
        found.sort_by_key(|(p, _)| *p);
        keys.extend(found.into_iter().map(|(_, k)| k));
    }
    let mut seen = BTreeSet::new();
    keys.retain(|k| seen.insert(k.text.clone()));
    keys
}

fn ftl_text(s: &str) -> String {
    let body = s.trim();
    let lead = &s[..s.len() - s.trim_start().len()];
    let trail = &s[lead.len() + body.len()..];
    let lit = |t: &str| {
        if t.is_empty() {
            String::new()
        } else {
            format!("{{\"{}\"}}", t.replace('\\', "\\\\").replace('"', "\\\""))
        }
    };
    let mut out = lit(lead);
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        if c == '{' {
            if let Some(e) = rest.find('}').filter(|&e| is_ident(&rest[1..e])) {
                out.push_str(&format!("{{ ${} }}", &rest[1..e]));
                rest = &rest[e + 1..];
                continue;
            }
        }
        match c {
            '{' | '}' => out.push_str(&lit(&c.to_string())),
            '[' | '*' | '.' if out.is_empty() => out.push_str(&lit(&c.to_string())),
            '\n' => out.push_str("{\"\\u000A\"}"),
            c => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    out.push_str(&lit(trail));
    out
}

fn is_ident(s: &str) -> bool {
    let mut cs = s.chars();
    cs.next().is_some_and(|c| c.is_ascii_alphabetic())
        && cs.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn slug(s: &str) -> String {
    let words: Vec<String> = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(6)
        .map(str::to_ascii_lowercase)
        .collect();
    let id = words.join("-");
    if id.starts_with(|c: char| c.is_ascii_alphabetic()) {
        id
    } else {
        format!("m-{id}").trim_end_matches('-').to_string()
    }
}

const HEADER: &str = "### English source catalogue, generated from the tr(\"...\"), trn(\"...\", \"...\", n) and tr_noop!(\"...\")\n### calls in crates/*/src by the test i18n::tests::english_catalogue_matches_the_sources. Do not edit:\n### regenerate with  I18N_BLESS=1 cargo test -p iron-sheets-app-core i18n  (docs/translating.md).\n";

fn generate(keys: &[Key]) -> String {
    let en = parse("en", EN_FTL).expect("lang/en.ftl parses");
    let old: HashMap<String, String> = english(&en)
        .expect("lang/en.ftl formats")
        .into_iter()
        .map(|m| (m.key, m.id.to_string()))
        .collect();
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut msgs = Vec::new();
    for k in keys {
        let id = old.get(&k.text).cloned().unwrap_or_else(|| {
            let base = slug(&k.text);
            let mut id = base.clone();
            let mut i = 2;
            while used.contains(&id) || old.values().any(|v| *v == id) {
                id = format!("{base}-{i}");
                i += 1;
            }
            id
        });
        used.insert(id.clone());
        let body = match &k.one {
            None => format!("{id} = {}\n", ftl_text(&k.text)),
            Some(one) => format!(
                "{id} =\n    {{ $n ->\n        [one] {}\n       *[other] {}\n    }}\n",
                ftl_text(one),
                ftl_text(&k.text)
            ),
        };
        msgs.push((k.file.as_str(), id, body));
    }
    msgs.sort();
    let mut out = String::from(HEADER);
    let mut group = "";
    for (file, _, body) in msgs {
        if file != group {
            out.push_str(&format!("\n## {file}\n\n"));
            group = file;
        }
        out.push_str(&body);
    }
    out
}

fn locations() -> HashMap<String, String> {
    scan().into_iter().map(|k| (k.text, k.at)).collect()
}

#[test]
fn english_catalogue_matches_the_sources() {
    let keys = scan();
    let want = generate(&keys);
    if want == EN_FTL.replace("\r\n", "\n") {
        return;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("lang")
        .join("en.ftl");
    if std::env::var_os("I18N_BLESS").is_some() {
        std::fs::write(&path, &want).expect("write lang/en.ftl");
        return;
    }
    let en = parse("en", EN_FTL).expect("lang/en.ftl parses");
    let have: BTreeSet<String> = english(&en)
        .expect("formats")
        .into_iter()
        .map(|m| m.key)
        .collect();
    let mut report = String::new();
    for k in &keys {
        if !have.contains(&k.text) {
            report.push_str(&format!("  new key {:?} ({})\n", k.text, k.at));
        }
    }
    let now: BTreeSet<&str> = keys.iter().map(|k| k.text.as_str()).collect();
    for k in &have {
        if !now.contains(k.as_str()) {
            report.push_str(&format!("  stale key {k:?} (no longer in the sources)\n"));
        }
    }
    panic!(
        "crates/app-core/lang/en.ftl is out of date (a key moved to another file if none is listed):\n{report}\
         Regenerate it: I18N_BLESS=1 cargo test -p iron-sheets-app-core i18n, then translate the new ids in lang/de.ftl"
    );
}

#[test]
fn german_catalogue_has_every_key_and_no_stale_one() {
    let at = locations();
    let en = parse("en", EN_FTL).expect("lang/en.ftl parses");
    let de = parse("de", DE_FTL).expect("lang/de.ftl parses");
    let en_msgs = english(&en).expect("formats");
    let de_ids: BTreeSet<&str> = de
        .entries()
        .filter_map(|e| match e {
            fluent_syntax::ast::Entry::Message(m) => Some(m.id.name),
            _ => None,
        })
        .collect();
    let en_ids: BTreeSet<&str> = en_msgs.iter().map(|m| m.id).collect();
    let mut report = String::new();
    for m in &en_msgs {
        if !de_ids.contains(m.id) {
            let src = at.get(&m.key).map_or("?", String::as_str);
            report.push_str(&format!(
                "  missing in lang/de.ftl: {} (English {:?}, {src})\n",
                m.id, m.key
            ));
        }
    }
    for id in de_ids.difference(&en_ids) {
        report.push_str(&format!(
            "  stale in lang/de.ftl: {id} (not in lang/en.ftl; delete it)\n"
        ));
    }
    assert!(report.is_empty(), "German catalogue:\n{report}");
}

fn placeholders(res: &fluent_bundle::FluentResource) -> BTreeMap<&str, BTreeSet<&str>> {
    res.entries()
        .filter_map(|e| match e {
            fluent_syntax::ast::Entry::Message(m) => {
                Some((m.id.name, m.value.as_ref().map(vars)?.into_iter().collect()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn translations_keep_the_placeholders_of_their_key() {
    let en = parse("en", EN_FTL).expect("lang/en.ftl parses");
    let de = parse("de", DE_FTL).expect("lang/de.ftl parses");
    let de_vars = placeholders(&de);
    for (id, want) in placeholders(&en) {
        if let Some(got) = de_vars.get(id) {
            assert_eq!(
                got, &want,
                "lang/de.ftl {id}: placeholders differ from lang/en.ftl"
            );
        }
    }
}

#[test]
fn german_catalogue_loads_and_every_source_key_resolves() {
    let t = Table::build(EN_FTL, DE_FTL).expect("catalogue builds");
    let t: &'static Table = Box::leak(Box::new(t));
    for k in scan() {
        match &k.one {
            None => assert!(
                t.get(&k.text).is_some(),
                "{:?} ({}) has no German",
                k.text,
                k.at
            ),
            Some(_) => assert!(t.plural(&k.text, 2).is_some(), "{:?} ({})", k.text, k.at),
        }
    }
}

#[test]
fn ftl_escaping_round_trips() {
    let keys = [
        "    Source button",
        "{n} words in {name}",
        "Braces {} and { x } stay",
        "[x] * . first",
        "trailing space ",
        "quote \" and back\\slash",
        "two\nlines",
        "Größe… ✓",
    ];
    let mut src = String::new();
    for (i, k) in keys.iter().enumerate() {
        src.push_str(&format!("m{i} = {}\n", ftl_text(k)));
    }
    let res = parse("en", &src).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let got: Vec<String> = english(&res)
        .expect("formats")
        .into_iter()
        .map(|m| m.key)
        .collect();
    assert_eq!(got, keys, "{src}");
}

#[test]
fn german_lookup_missing_key_and_plural() {
    isolate_thread();
    set_language("de").expect("German loads");
    assert_eq!(current(), Lang::De);
    assert_eq!(tr(crate::tr_noop!("Language")), "Sprache");
    let missing: &'static str = "No such key in any catalogue";
    assert!(
        std::ptr::eq(tr(missing), missing),
        "missing key falls back to the English text"
    );
    let (one, other) = (
        "{n} matching shortcut in Keyboard",
        "{n} matching shortcuts in Keyboard",
    );
    assert_eq!(trn(one, other, 1), "1 passendes Kürzel unter Tastatur");
    assert_eq!(trn(one, other, 3), "3 passende Kürzel unter Tastatur");
    set_language("xx").expect_err("unknown id is reported");
    assert_eq!(current(), Lang::En);
    assert_eq!(tr(crate::tr_noop!("Language")), "Language");
}

#[test]
fn broken_catalogue_is_an_error_not_a_panic() {
    let e = Table::build(EN_FTL, "broken = {\n").err().expect("error");
    assert!(e.contains("lang/de.ftl, line"), "{e}");
}

#[test]
fn auto_language_is_english_unless_the_app_opts_in() {
    isolate_thread();
    set_language("").expect("auto");
    assert_eq!(current(), Lang::En, "tests never read the system locale");
}

#[test]
#[ignore = "timing; run with --release -- --ignored --nocapture"]
fn timing() {
    let t0 = std::time::Instant::now();
    let t = Table::build(EN_FTL, DE_FTL).expect("builds");
    let build = t0.elapsed();
    let t: &'static Table = Box::leak(Box::new(t));
    let keys: Vec<&'static str> = scan()
        .into_iter()
        .filter(|k| k.one.is_none())
        .map(|k| &*Box::leak(k.text.into_boxed_str()))
        .collect();
    isolate_thread();
    set_language("de").expect("de");
    let n = 150 * 2000;
    let t1 = std::time::Instant::now();
    let mut len = 0;
    for i in 0..n {
        len += std::hint::black_box(tr(keys[i % keys.len()])).len();
    }
    let per = t1.elapsed().as_nanos() as f64 / n as f64;
    set_language("en").expect("en");
    let t2 = std::time::Instant::now();
    for i in 0..n {
        len += std::hint::black_box(tr(keys[i % keys.len()])).len();
    }
    let per_en = t2.elapsed().as_nanos() as f64 / n as f64;
    let _ = t.get("x");
    println!(
        "build {:.3} ms ({} keys); tr German {per:.1} ns, x150 {:.2} us; English {per_en:.1} ns ({len})",
        build.as_secs_f64() * 1e3,
        keys.len(),
        per * 150.0 / 1000.0
    );
}
