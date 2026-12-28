use super::d2_values::split;
use resvg::usvg::roxmltree::{Document, Node, ParsingOptions};
use simplecss::{AttributeOperator, PseudoClass, Selector};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

const MAX_CLONES: usize = 4_000_000;
const MAX_CHECKS: usize = 500_000;
const MAX_PARTS: usize = 3;
const MAX_NESTED: usize = 4;
const MAX_FRAMES: usize = 4 << 20;
const PLACE: &str = "d2-place";
const NOT_WIDE: [&str; 9] = [
    "print",
    "speech",
    "max-",
    "motion:reduce)",
    "reduced-motion)",
    "dark",
    "contrast:more",
    "portrait",
    "hover:none",
];

pub type Declared<'a> = Vec<(&'a str, &'a str)>;
pub type Frames<'a> = Vec<(Vec<f64>, Declared<'a>)>;

#[derive(Default)]
pub struct Flat<'a> {
    rules: Vec<(String, &'a str)>,
    frames: Vec<(&'a str, &'a str)>,
}

pub struct Sheet<'a> {
    rules: Vec<(Selector<'a>, Rc<Declared<'a>>)>,
    pub frames: BTreeMap<&'a str, Frames<'a>>,
    places: Vec<[i64; 5]>,
}

struct Css<'a, 'b, 'i>(Node<'b, 'i>, &'a [[i64; 5]]);

impl simplecss::Element for Css<'_, '_, '_> {
    fn parent_element(&self) -> Option<Self> {
        Some(Self(self.0.parent_element()?, self.1))
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        Some(Self(self.0.prev_sibling_element()?, self.1))
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.0.tag_name().name() == name
    }

    fn attribute_matches(&self, name: &str, operator: AttributeOperator<'_>) -> bool {
        let AttributeOperator::Matches(want) = operator else {
            return self.0.attribute(name).is_some_and(|v| operator.matches(v));
        };
        if name != PLACE {
            return self.0.attribute(name) == Some(want);
        }
        let mut parts = want.split(':').map(|p| p.parse::<i32>().map(i64::from));
        let (Some(Ok(kind)), Some(Ok(a)), Some(Ok(b))) = (parts.next(), parts.next(), parts.next())
        else {
            return false;
        };
        let own = self.1.get(self.0.id().get_usize());
        let Some(off) = own.and_then(|p| p.get(kind as usize)).map(|p| p - b) else {
            return false;
        };
        if a == 0 {
            off == 0
        } else {
            off % a == 0 && off / a >= 0
        }
    }

    fn pseudo_class_matches(&self, _: PseudoClass<'_>) -> bool {
        false
    }
}

fn places(doc: &Document<'_>) -> Vec<[i64; 5]> {
    let mut out = vec![[0; 5]; doc.descendants().count()];
    if let Some(root) = out.get_mut(doc.root_element().id().get_usize()) {
        root[4] = 1;
    }
    for parent in doc.descendants() {
        let mut all: Vec<Node<'_, '_>> = parent.children().filter(Node::is_element).collect();
        for back in 0..2 {
            let mut kinds: HashMap<&str, i64> = HashMap::new();
            for (n, i) in all.iter().zip(1..) {
                let same = kinds.entry(n.tag_name().name()).or_default();
                *same += 1;
                if let Some(own) = out.get_mut(n.id().get_usize()) {
                    (own[back], own[2 + back]) = (i, *same);
                }
            }
            all.reverse();
        }
    }
    out
}

fn every(said: &str) -> Option<(i32, i32)> {
    let said: String = said.split_whitespace().collect();
    match (&*said, said.split_once('n')) {
        ("odd", _) => Some((2, 1)),
        ("even", _) => Some((2, 0)),
        (_, None) => Some((0, said.parse().ok()?)),
        (_, Some((a, b))) => {
            let a = match a {
                "" | "+" => 1,
                "-" => -1,
                a => a.parse().ok()?,
            };
            Some((a, if b.is_empty() { 0 } else { b.parse().ok()? }))
        }
    }
}

fn known(selector: &str) -> Option<String> {
    let strange = ["^=", "$=", "*="].iter().any(|s| selector.contains(s));
    if strange || selector.replace("~=", "").contains('~') {
        return None;
    }
    let mut out = String::new();
    let mut rest = selector;
    while let Some((before, after)) = rest.split_once(':') {
        out.push_str(before);
        let word = |c: char| c.is_ascii_alphanumeric() || c == '-';
        let end = after.find(|c| !word(c)).unwrap_or(after.len());
        let name;
        (name, rest) = after.split_at(end);
        let mut said = "1";
        if let Some(inner) = rest.strip_prefix('(') {
            (said, rest) = inner.split_once(')')?;
        }
        let kinds: &[usize] = match name {
            "nth-child" | "first-child" => &[0],
            "nth-last-child" | "last-child" => &[1],
            "nth-of-type" | "first-of-type" => &[2],
            "nth-last-of-type" | "last-of-type" => &[3],
            "only-child" => &[0, 1],
            "only-of-type" => &[2, 3],
            "root" => &[4],
            "hover" | "active" | "focus" | "focus-visible" | "focus-within" | "visited"
            | "target" => {
                out.push_str(":hover");
                continue;
            }
            _ => return None,
        };
        let (a, b) = every(said)?;
        for kind in kinds {
            out.push_str(&format!("[{PLACE}='{kind}:{a}:{b}']"));
        }
    }
    Some(out + rest)
}

fn wide(query: &str) -> bool {
    let query = query.to_ascii_lowercase();
    query.split(',').any(|one| {
        let one = one.trim();
        let plain = one.strip_prefix("not ").unwrap_or(one);
        let tight: String = plain.split_whitespace().collect();
        (plain.len() < one.len()) == NOT_WIDE.iter().any(|w| tight.contains(w))
    })
}

pub fn flat<'a>(css: &'a str, nested: usize, out: &mut Flat<'a>) -> Option<()> {
    let mut rest = css.trim_start();
    while let Some(at) = rest.find(['{', ';']) {
        let (head, tail) = (rest[..at].trim(), &rest[at + 1..]);
        if rest[at..].starts_with(';') {
            rest = tail.trim_start();
            continue;
        }
        let mut open = 1;
        let end = tail.find(|c| {
            open += i32::from(c == '{') - i32::from(c == '}');
            open == 0
        })?;
        let body = &tail[..end];
        (head.matches('"').count() % 2 == 0).then_some(())?;
        rest = tail[end + 1..].trim_start();
        if let Some(query) = head.strip_prefix("@media") {
            if wide(query) {
                (nested < MAX_NESTED).then_some(())?;
                flat(body, nested + 1, out)?;
            }
        } else if let Some(name) = head.strip_prefix("@keyframes") {
            out.frames
                .push((name.trim().trim_matches(['"', '\'']), body));
        } else if !head.starts_with('@') {
            for one in split(head, |c| c == ',') {
                match known(one) {
                    Some(one) => out.rules.push((one, body)),
                    None if ["animation", "transform", "--"]
                        .iter()
                        .any(|w| body.contains(w)) =>
                    {
                        return None;
                    }
                    None => {}
                }
            }
        } else if ["animation", "@keyframes"].iter().any(|w| body.contains(w)) {
            return None;
        }
    }
    Some(())
}

pub fn declared(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let all = split(text, |c| c == ';').into_iter();
    all.filter_map(|d| {
        let (name, value) = d.split_once(':')?;
        let value = value.split_once('!').map_or(value, |v| v.0);
        Some((name.trim(), value.trim()))
    })
}

fn keyframes<'a>(mut rest: &'a str, cost: &mut usize) -> Option<Frames<'a>> {
    let mut out = Frames::new();
    while let Some((at, body)) = rest.split_once('{') {
        let (body, after) = body.split_once('}')?;
        let at = at.split(',').map(|s| match s.trim() {
            "from" => Some(0.0),
            "to" => Some(1.0),
            s => Some(s.strip_suffix('%')?.trim().parse::<f64>().ok()? / 100.0),
        });
        let at: Vec<f64> = at.collect::<Option<_>>()?;
        let body: Declared<'_> = declared(body).collect();
        let long: usize = body.iter().map(|d| d.1.len() + 64).sum();
        *cost += at.len() * long;
        let inside = at.iter().all(|at| (0.0..=1.0).contains(at));
        (inside && *cost <= MAX_FRAMES).then_some(())?;
        out.push((at, body));
        rest = after;
    }
    Some(out)
}

impl<'a> Sheet<'a> {
    pub fn new(all: &'a Flat<'_>, doc: &Document<'_>) -> Option<Self> {
        let (mut count, mut cost) = (0, 0);
        let mut bodies: HashMap<*const u8, Rc<Declared<'a>>> = HashMap::new();
        let mut rules = Vec::new();
        for (text, body) in &all.rules {
            let body = bodies
                .entry(body.as_ptr())
                .or_insert_with(|| Rc::new(declared(body).collect()));
            let Some(selector) = Selector::parse(text) else {
                continue;
            };
            let shown = selector.to_string();
            let parts = shown.split_whitespace();
            count += body.len();
            let few = parts.filter(|p| !matches!(*p, ">" | "+")).count() <= MAX_PARTS;
            few.then_some(())?;
            rules.push((selector, body.clone()));
        }
        let places = places(doc);
        (places.len() * count <= MAX_CHECKS).then_some(())?;
        rules.sort_by_key(|r| r.0.specificity());
        let frames = all.frames.iter();
        let frames = frames.map(|(name, body)| Some((*name, keyframes(body, &mut cost)?)));
        Some(Self {
            rules,
            frames: frames.collect::<Option<_>>()?,
            places,
        })
    }

    pub fn declared(&self, n: Node<'a, '_>) -> Declared<'a> {
        let node = Css(n, &self.places);
        let ruled = self.rules.iter().filter(|r| r.0.matches(&node));
        let ruled = ruled.flat_map(|r| r.1.iter().copied());
        ruled
            .chain(n.attribute("style").into_iter().flat_map(declared))
            .collect()
    }
}

fn uncommented(mut css: &str) -> String {
    let mut out = String::new();
    while let Some((before, rest)) = css.split_once("/*") {
        out.push_str(before);
        css = rest.split_once("*/").map_or("", |r| r.1);
    }
    out + css
}

pub fn sheet(doc: &Document<'_>) -> Option<String> {
    let all = doc.descendants().filter(|n| n.tag_name().name() == "style");
    let all = all.flat_map(|n| n.children().filter_map(|t| t.text()));
    let css = all.collect::<Vec<_>>().join("\n");
    let many = |c: u8| css.bytes().filter(|b| *b == c).count() + 1;
    (many(b',').saturating_mul(many(b';')) <= MAX_CLONES).then(|| uncommented(&css))
}

pub fn crowded(data: &[u8]) -> bool {
    let text = std::str::from_utf8(data).unwrap_or_default();
    let styled = text.contains("</style") || text.contains(":style");
    styled && parsed(text).is_some_and(|doc| sheet(&doc).is_none())
}

pub fn parsed(text: &str) -> Option<Document<'_>> {
    let limits = ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    Document::parse_with_options(text, limits).ok()
}
