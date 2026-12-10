use super::extract::{DrawingFormat, extract_drawing};
use super::{ExcalidrawError, MAX_DECOMPRESSED_UTF16_UNITS, lzstring};

#[derive(Debug, Clone)]
pub struct NewText<'a> {
    pub id: &'a str,
    pub text: &'a str,
    pub x: f64,
    pub y: f64,
    pub font_size: f64,
    pub seed: u64,
    pub updated_ms: u64,
}

pub fn element_json(t: &NewText) -> String {
    let text = serde_json::Value::from(t.text).to_string();
    let id = serde_json::Value::from(t.id).to_string();
    let lines = t.text.lines().count().max(1) as f64;
    let cols = t.text.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64;
    let (w, h) = (cols * t.font_size * 0.6, lines * t.font_size * 1.25);
    let nonce = t.seed.rotate_left(17) ^ 0x5bd1_e995;
    format!(
        r##"{{"id":{id},"type":"text","x":{x},"y":{y},"width":{w},"height":{h},"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"roundness":null,"seed":{seed},"version":1,"versionNonce":{nonce},"isDeleted":false,"boundElements":null,"updated":{upd},"link":null,"locked":false,"text":{text},"fontSize":{fs},"fontFamily":3,"textAlign":"left","verticalAlign":"top","containerId":null,"originalText":{text},"autoResize":true,"lineHeight":1.25}}"##,
        x = num(t.x),
        y = num(t.y),
        w = num(w),
        h = num(h),
        seed = t.seed % 2_147_483_647,
        nonce = nonce % 2_147_483_647,
        upd = t.updated_ms,
        fs = num(t.font_size),
    )
}

fn num(v: f64) -> String {
    if v.is_finite() {
        format!("{}", (v * 100.0).round() / 100.0)
    } else {
        "0".into()
    }
}

fn offset(outer: &str, inner: &str) -> usize {
    inner.as_ptr() as usize - outer.as_ptr() as usize
}

pub fn add_text(source: &str, t: &NewText) -> Result<String, ExcalidrawError> {
    let ex = extract_drawing(source)?;
    let el = element_json(t);
    let (payload, compressed, md) = match ex.format {
        DrawingFormat::RawJson(s) => (s, false, false),
        DrawingFormat::JsonFence(s) => (s, false, true),
        DrawingFormat::CompressedJson(s) => (s, true, true),
    };
    let start = offset(source, payload);
    let end = start + payload.len();
    let new_payload = if compressed {
        let json = lzstring::decompress_from_base64(payload, MAX_DECOMPRESSED_UTF16_UNITS)?;
        let b64 = lzstring::compress_to_base64(&append_element(&json, &el)?);
        if payload.contains("\n\n") {
            chunked(&b64, "\n\n")
        } else if payload.contains('\n') {
            chunked(&b64, "\n")
        } else {
            b64
        }
    } else {
        append_element(payload, &el)?
    };
    let mut prefix = source[..start].to_string();
    if md && let Some(at) = text_elements_end(&prefix) {
        prefix.insert_str(at, &format!("{} ^{}\n\n", t.text.replace('\n', " "), t.id));
    }
    let mut out = String::with_capacity(source.len() + el.len() + 64);
    out.push_str(&prefix);
    out.push_str(&new_payload);
    out.push_str(&source[end..]);
    Ok(out)
}

fn chunked(s: &str, sep: &str) -> String {
    s.as_bytes()
        .chunks(256)
        .filter_map(|c| std::str::from_utf8(c).ok())
        .collect::<Vec<_>>()
        .join(sep)
}

fn text_elements_end(s: &str) -> Option<usize> {
    let mut pos = 0;
    for line in s.split_inclusive('\n') {
        pos += line.len();
        if line.trim() == "## Text Elements" {
            return Some(pos);
        }
    }
    None
}

pub fn new_id(seed: u64) -> String {
    const ABC: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut n = seed;
    let mut id = String::from("math");
    for _ in 0..4 {
        id.push(ABC[(n % 62) as usize] as char);
        n /= 62;
    }
    id
}

fn elements_array(json: &str) -> Option<(usize, usize)> {
    let b = json.as_bytes();
    let (mut depth, mut i) = (0usize, 0usize);
    let mut key: Option<&str> = None;
    let mut open: Option<(usize, usize)> = None;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let st = i + 1;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                if depth == 1 {
                    key = json.get(st..i.min(b.len()));
                }
            }
            b'{' | b'[' => {
                if depth == 1 && b[i] == b'[' && key == Some("elements") && open.is_none() {
                    open = Some((i, depth));
                }
                depth += 1;
            }
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if let Some((o, d)) = open
                    && d == depth
                {
                    return Some((o, i));
                }
            }
            b',' if depth == 1 => key = None,
            _ => {}
        }
        i += 1;
    }
    None
}

fn append_element(json: &str, el: &str) -> Result<String, ExcalidrawError> {
    let (open, close) = elements_array(json).ok_or_else(|| {
        ExcalidrawError::InvalidFormat("the drawing has no \"elements\" list".into())
    })?;
    let inner = &json[open + 1..close];
    let mut out = String::with_capacity(json.len() + el.len() + 8);
    if inner.trim().is_empty() {
        out.push_str(&json[..=open]);
        out.push_str(el);
        out.push_str(&json[open + 1..]);
    } else {
        let last = open + 1 + inner.trim_end().len();
        out.push_str(&json[..last]);
        out.push(',');
        if inner.contains('\n') {
            let indent: String = inner
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.chars().take_while(|c| c.is_whitespace()).collect())
                .unwrap_or_default();
            out.push('\n');
            out.push_str(&indent);
        }
        out.push_str(el);
        out.push_str(&json[last..]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excalidraw::parse_drawing;

    fn t(text: &str) -> NewText<'_> {
        NewText {
            id: "mathAbCd",
            text,
            x: 10.0,
            y: 120.5,
            font_size: 20.0,
            seed: 7,
            updated_ms: 1,
        }
    }

    const RAW: &str = "{\n  \"type\": \"excalidraw\",\n  \"version\": 2,\n  \"elements\": [\n    {\"id\": \"a\", \"type\": \"freedraw\", \"x\": 0, \"y\": 0, \"points\": [[0,0],[5,5]]},\n    {\"id\": \"b\", \"type\": \"text\", \"text\": \"[x]\", \"x\": 1, \"y\": 1}\n  ],\n  \"appState\": {\"viewBackgroundColor\": \"#ffffff\"},\n  \"files\": {}\n}\n";

    #[test]
    fn raw_json_gets_one_element_and_stays_byte_identical_around_it() {
        let out = add_text(RAW, &t("\\frac{a}{b} \"q\"")).unwrap();
        let cut = RAW.find("}\n  ],").unwrap() + 1;
        assert_eq!(&out[..cut], &RAW[..cut]);
        assert!(out.ends_with(&RAW[cut..]));
        let scene = parse_drawing(&out).unwrap().scene;
        assert_eq!(scene.elements.len(), 3);
        let e = &scene.elements[2];
        assert_eq!((e.kind.as_str(), e.text.as_str()), ("text", "\\frac{a}{b} \"q\""));
        assert_eq!((e.x, e.y, e.font_size), (10.0, 120.5, 20.0));
        assert!(out.contains("},\n    {\"id\":\"mathAbCd\""));
    }

    #[test]
    fn empty_elements_and_missing_elements() {
        let out = add_text(r#"{"type":"excalidraw","elements":[]}"#, &t("x")).unwrap();
        assert!(out.starts_with(r#"{"type":"excalidraw","elements":[{"id":"mathAbCd""#));
        assert_eq!(parse_drawing(&out).unwrap().scene.elements.len(), 1);
        assert!(add_text(r#"{"type":"excalidraw"}"#, &t("x")).is_err());
        assert!(add_text("no drawing", &t("x")).is_err());
        let nested = r#"{"appState":{"elements":[1]},"elements":[]}"#;
        let out = add_text(nested, &t("y")).unwrap();
        assert!(out.starts_with(r#"{"appState":{"elements":[1]},"elements":[{"#));
    }

    #[test]
    fn compressed_markdown_drawing_gets_the_element_and_a_text_line() {
        let json = r#"{"type":"excalidraw","elements":[{"id":"t1","type":"text","text":"Hello","x":0,"y":0}]}"#;
        let b64 = chunked(&lzstring::compress_to_base64(json), "\n\n");
        let head = "---\nexcalidraw-plugin: parsed\n---\n# Excalidraw Data\n\n## Text Elements\nHello ^t1\n\n";
        let tail_head = "%%\n## Drawing\n```compressed-json\n";
        let md = format!("{head}{tail_head}{b64}\n```\n%%\n");
        let out = add_text(&md, &t("x^2")).unwrap();
        let head2 = "---\nexcalidraw-plugin: parsed\n---\n# Excalidraw Data\n\n## Text Elements\nx^2 ^mathAbCd\n\nHello ^t1\n\n";
        assert!(out.starts_with(&format!("{head2}{tail_head}")));
        assert!(out.ends_with("\n```\n%%\n"));
        let els = parse_drawing(&out).unwrap().scene.elements;
        assert_eq!(els.len(), 2);
        assert_eq!(els[1].text, "x^2");
    }

    #[test]
    fn json_fence_markdown_drawing() {
        let md = "# Excalidraw Data\n## Text Elements\n%%\n## Drawing\n```json\n{\"type\":\"excalidraw\",\"elements\":[\n  {\"id\":\"a\",\"type\":\"line\",\"points\":[[0,0],[1,1]]}\n]}\n```\n%%\n";
        let out = add_text(md, &t("a")).unwrap();
        assert!(out.starts_with("# Excalidraw Data\n## Text Elements\na ^mathAbCd\n\n%%\n"));
        assert!(out.contains("[1,1]]},\n  {\"id\":\"mathAbCd\""));
        assert_eq!(parse_drawing(&out).unwrap().scene.elements.len(), 2);
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;
    use crate::excalidraw::parse_drawing;

    #[test]
    fn the_text_line_goes_right_under_the_header_not_into_a_multi_line_element() {
        let json = r#"{"type":"excalidraw","elements":[]}"#;
        let md = format!(
            "# Excalidraw Data\n## Text Elements\nfirst line\n# not a heading\n```\ncode\n```\nend ^abcdefgh\n\n%%\n## Drawing\n```json\n{json}\n```\n%%\n"
        );
        let t = NewText {
            id: "mathWxYz",
            text: "x",
            x: 0.0,
            y: 0.0,
            font_size: 20.0,
            seed: 1,
            updated_ms: 1,
        };
        let out = add_text(&md, &t).unwrap();
        assert!(
            out.starts_with("# Excalidraw Data\n## Text Elements\nx ^mathWxYz\n\nfirst line\n# not a heading\n```\ncode\n```\nend ^abcdefgh\n"),
            "{out}"
        );
        assert_eq!(parse_drawing(&out).unwrap().scene.elements.len(), 1);
    }

    #[test]
    fn new_ids_are_eight_characters() {
        for n in [0u64, 1, 61, 62, u64::MAX] {
            let id = new_id(n);
            assert_eq!(id.len(), 8, "{id}");
            assert!(id.starts_with("math") && id.chars().all(|c| c.is_ascii_alphanumeric()));
        }
        assert_ne!(new_id(1), new_id(2));
    }
}
