use super::d2_moving::Budget;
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
const MAX_WITHIN: usize = 4;
const PLACE: &str = "d2-place";
const NOT: i64 = 5;
const IS: i64 = 6;
const MARK: Weight = [0, -1, 0];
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

enum Mark {
    Any(Vec<String>),
    After(String),
    Text(String, char, String),
}

impl Mark {
    fn cost(&self) -> usize {
        match self {
            Self::Any(all) => all.len(),
            _ => 1,
        }
    }
}

type Weight = [i32; 3];

struct Rule<'a> {
    text: String,
    more: Weight,
    body: &'a str,
    ours: bool,
}

#[derive(Default)]
pub struct Flat<'a> {
    rules: Vec<Rule<'a>>,
    frames: Vec<(&'a str, &'a str)>,
    marks: Vec<Mark>,
}

struct Facts<'a> {
    budget: &'a Budget,
    places: Vec<[i64; 5]>,
    marks: Vec<Vec<bool>>,
}

pub struct Sheet<'a> {
    rules: Vec<(Selector<'a>, Rc<Declared<'a>>, bool)>,
    pub frames: BTreeMap<&'a str, Frames<'a>>,
    facts: Facts<'a>,
}

struct Css<'a, 'b, 'i>(Node<'b, 'i>, &'a Facts<'a>);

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
        let id = self.0.id().get_usize();
        if let Some(wanted) = [NOT, IS].iter().position(|k| *k == kind) {
            let mark = usize::try_from(a).ok().and_then(|a| self.1.marks.get(a));
            return mark.and_then(|m| m.get(id)) == Some(&(wanted == 1));
        }
        let own = self.1.places.get(id);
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

fn closed(s: &str, [open, close]: [char; 2]) -> Option<(&str, &str)> {
    let mut depth = 0;
    let end = s.find(|c| {
        depth += i32::from(c == open) - i32::from(c == close);
        c == close && depth == 0
    })?;
    Some((s.get(open.len_utf8()..end)?, &s[end + close.len_utf8()..]))
}

fn siblings(selector: &str) -> Vec<&str> {
    let mut depth = 0;
    let parts = selector.split(|c| {
        depth += i32::from("([".contains(c)) - i32::from(")]".contains(c));
        depth == 0 && c == '~'
    });
    parts.map(str::trim).collect()
}

fn plus(a: Weight, b: Weight) -> Weight {
    std::array::from_fn(|k| a[k] + b[k])
}

fn weight(text: &str, more: Weight) -> Weight {
    let own = Selector::parse(text).map_or([0; 3], |s| s.specificity());
    plus(own.map(i32::from), more)
}

fn known(selector: &str, within: usize, marks: &mut Vec<Mark>) -> Option<(String, Weight)> {
    (within < MAX_WITHIN).then_some(())?;
    let mut parts = siblings(selector).into_iter();
    let (mut out, mut more) = alone(parts.next()?, within, marks)?;
    for part in parts {
        let (next, own) = alone(part, within, marks)?;
        more = plus(plus(weight(&out, more), own), MARK);
        let mut depth = 0;
        let first = next.find(|c: char| {
            depth += i32::from(c == '[') - i32::from(c == ']');
            depth == 0 && (c.is_whitespace() || c == '>' || c == '+')
        });
        let (first, rest) = next.split_at(first.unwrap_or(next.len()));
        marks.push(Mark::After(out));
        out = format!("{first}[{PLACE}='{IS}:{}:0']{rest}", marks.len() - 1);
    }
    Some((out, more))
}

fn alone(selector: &str, within: usize, marks: &mut Vec<Mark>) -> Option<(String, Weight)> {
    let (mut out, mut more) = (String::new(), [0; 3]);
    let mut rest = selector;
    while let Some(at) = rest.find([':', '[']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('[') {
            let (inner, after) = closed(rest, ['[', ']'])?;
            match inner.split_once(['^', '$', '*']) {
                Some((name, value)) if value.starts_with('=') && !name.contains('=') => {
                    let kind = inner[name.len()..].chars().next()?;
                    let value = value[1..].trim().trim_matches(['"', '\'']);
                    marks.push(Mark::Text(name.trim().into(), kind, value.into()));
                    out.push_str(&format!("[{PLACE}='{IS}:{}:0']", marks.len() - 1));
                }
                _ => out.push_str(&format!("[{inner}]")),
            }
            rest = after;
            continue;
        }
        let after = &rest[1..];
        let word = |c: char| c.is_ascii_alphanumeric() || c == '-';
        let end = after.find(|c| !word(c)).unwrap_or(after.len());
        let name;
        (name, rest) = after.split_at(end);
        let mut said = "1";
        if rest.starts_with('(') {
            (said, rest) = closed(rest, ['(', ')'])?;
        }
        let kinds: &[usize] = match name {
            "nth-child" | "first-child" => &[0],
            "nth-last-child" | "last-child" => &[1],
            "nth-of-type" | "first-of-type" => &[2],
            "nth-last-of-type" | "last-of-type" => &[3],
            "only-child" => &[0, 1],
            "only-of-type" => &[2, 3],
            "root" => &[4],
            "not" | "is" | "where" => {
                let all = split(said, |c| c == ',').into_iter();
                let all: Option<Vec<_>> = all.map(|one| known(one, within + 1, marks)).collect();
                let all = all?;
                let heaviest = all.iter().map(|(text, more)| weight(text, *more)).max();
                let heaviest = heaviest.filter(|_| name != "where").unwrap_or_default();
                more = plus(plus(more, heaviest), MARK);
                marks.push(Mark::Any(all.into_iter().map(|one| one.0).collect()));
                let kind = if name == "not" { NOT } else { IS };
                out.push_str(&format!("[{PLACE}='{kind}:{}:0']", marks.len() - 1));
                continue;
            }
            "" if rest.starts_with(':') => {
                rest = rest[1..].trim_start_matches(word);
                out.push_str(":hover");
                continue;
            }
            "hover" | "active" | "focus" | "focus-visible" | "focus-within" | "visited"
            | "target" | "before" | "after" => {
                out.push_str(":hover");
                continue;
            }
            _ => return None,
        };
        let (a, b) = every(said)?;
        more[1] -= i32::from(kinds.len() > 1);
        for kind in kinds {
            out.push_str(&format!("[{PLACE}='{kind}:{a}:{b}']"));
        }
    }
    Some((out + rest, more))
}

fn supported(query: &str) -> bool {
    let mut tight: String = query.split_whitespace().collect();
    if let Some((before, asked)) = tight.split_once("selector")
        && let Some((_, after)) = closed(asked, ['(', ')'])
    {
        tight = format!("{before}(){after}");
    }
    let foreign = ["(-moz-", "(-ms-"].iter().any(|w| tight.contains(w));
    foreign == tight.contains("not(")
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
        let inside = head.strip_prefix("@media").map(wide);
        let inside = inside.or_else(|| head.strip_prefix("@supports").map(supported));
        if let Some(counts) = inside {
            if counts {
                (nested < MAX_NESTED).then_some(())?;
                flat(body, nested + 1, out)?;
            }
        } else if let Some(name) = head.strip_prefix("@keyframes") {
            out.frames
                .push((name.trim().trim_matches(['"', '\'']), body));
        } else if !head.starts_with('@') {
            for one in split(head, |c| c == ',') {
                match known(one, 0, &mut out.marks) {
                    Some((text, more)) => out.rules.push(Rule {
                        more,
                        ours: nested > 0 || text.contains(PLACE),
                        text,
                        body,
                    }),
                    None if ["animation", "transform", "--"]
                        .iter()
                        .any(|w| body.contains(w)) =>
                    {
                        return None;
                    }
                    None => {}
                }
            }
        } else if !head.contains("-keyframes")
            && ["animation", "@keyframes"].iter().any(|w| body.contains(w))
        {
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

fn read(text: &str) -> Result<Option<Selector<'_>>, ()> {
    let Some(selector) = Selector::parse(text) else {
        return Ok(None);
    };
    let shown = selector.to_string();
    let parts = shown.split_whitespace();
    let few = parts.filter(|p| !matches!(*p, ">" | "+")).count() <= MAX_PARTS;
    few.then_some(Some(selector)).ok_or(())
}

impl Facts<'_> {
    fn matching(&self, text: &str, doc: &Document<'_>) -> Option<Vec<bool>> {
        let selector = read(text).ok()?;
        let is = |n: Node<'_, '_>| selector.as_ref().is_some_and(|s| s.matches(&Css(n, self)));
        let all = doc.descendants();
        all.map(|n| self.budget.goes_on().then(|| n.is_element() && is(n)))
            .collect()
    }

    fn mark(&self, mark: &Mark, doc: &Document<'_>) -> Option<Vec<bool>> {
        Some(match mark {
            Mark::Any(all) => {
                let mut out = vec![false; self.places.len()];
                for one in all {
                    let own = self.matching(one, doc)?;
                    out.iter_mut().zip(own).for_each(|(o, n)| *o |= n);
                }
                out
            }
            Mark::After(one) => {
                let own = self.matching(one, doc)?;
                let mut out = vec![false; own.len()];
                for parent in doc.descendants() {
                    let mut seen = false;
                    for id in parent.children().map(|c| c.id().get_usize()) {
                        *out.get_mut(id)? = seen;
                        seen |= own.get(id)?;
                    }
                }
                out
            }
            Mark::Text(name, kind, want) => {
                let fits = |v: &str| match kind {
                    '^' => v.starts_with(want),
                    '$' => v.ends_with(want),
                    _ => v.contains(want),
                };
                let is = |n: Node<'_, '_>| n.attribute(&**name).is_some_and(fits);
                doc.descendants()
                    .map(|n| !want.is_empty() && is(n))
                    .collect()
            }
        })
    }
}

impl<'a> Sheet<'a> {
    pub fn new(all: &'a Flat<'_>, doc: &Document<'_>, budget: &'a Budget) -> Option<Self> {
        let (mut count, mut cost) = (0, 0);
        let mut bodies: HashMap<*const u8, Rc<Declared<'a>>> = HashMap::new();
        let mut rules = Vec::new();
        for Rule {
            text,
            more,
            body,
            ours,
        } in &all.rules
        {
            let body = bodies
                .entry(body.as_ptr())
                .or_insert_with(|| Rc::new(declared(body).collect()));
            let Some(selector) = read(text).ok()? else {
                continue;
            };
            count += body.len();
            let own = selector.specificity().map(i32::from);
            rules.push((plus(own, *more), selector, body.clone(), *ours));
        }
        count += all.marks.iter().map(Mark::cost).sum::<usize>();
        let mut facts = Facts {
            budget,
            places: places(doc),
            marks: Vec::new(),
        };
        (facts.places.len() * count <= MAX_CHECKS).then_some(())?;
        for mark in &all.marks {
            let mark = facts.mark(mark, doc)?;
            facts.marks.push(mark);
        }
        rules.sort_by_key(|r| r.0);
        let rules = rules.into_iter().map(|r| (r.1, r.2, r.3)).collect();
        let frames = all.frames.iter();
        let frames = frames.map(|(name, body)| Some((*name, keyframes(body, &mut cost)?)));
        Some(Self {
            rules,
            frames: frames.collect::<Option<_>>()?,
            facts,
        })
    }

    fn matching(&self, n: Node<'a, '_>) -> impl Iterator<Item = (&Declared<'a>, bool)> {
        let node = Css(n, &self.facts);
        let ruled = self.rules.iter().filter(move |r| r.0.matches(&node));
        ruled.map(|r| (&*r.1, r.2))
    }

    pub fn declared(&self, n: Node<'a, '_>) -> Declared<'a> {
        let ruled = self.matching(n).flat_map(|r| r.0.iter().copied());
        ruled
            .chain(n.attribute("style").into_iter().flat_map(declared))
            .collect()
    }

    pub fn ours(&self, n: Node<'a, '_>) -> bool {
        self.matching(n).any(|r| r.1)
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
