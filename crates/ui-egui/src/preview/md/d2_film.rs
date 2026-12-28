use super::d2_images::{at_rest, drawn, png};
use super::d2_motion::Motion;
use super::d2_moving::{Budget, Moving};
use super::d2_sheet::{Declared, Flat, Sheet, declared, flat, parsed, sheet};
use super::d2_smil::{Smil, resolve};
use super::d2_values::{Ease, Value, clock, filled, split, transform};
use super::mermaid_render::usvg_options;
use super::svgfonts;
use resvg::usvg::{self, roxmltree};
use roxmltree::{Document, Node, NodeId};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

const MAX_SOURCE: usize = 512 << 10;
const MAX_NODES: usize = 10_000;
const MAX_DEPTH: usize = 64;
const MAX_SHEET: usize = 32 << 10;
const MAX_NAMES: usize = 64;
const MAX_VARS: usize = 32;
const MAX_VAR: usize = 1024;
const MAX_TRACKS: usize = 1000;
const MAX_WEIGHT: usize = 4 << 20;
const MAX_SAMPLES: f64 = 600.0;
const RATE: f64 = 30.0;
const POSES: f64 = 60.0;
const SLOWEST: f64 = 8.0;
const USUAL_TURN: f64 = 20_000.0;
const LONGEST: f64 = 60_000.0;
const OFF: f64 = 0.1;
pub const HORIZON: f64 = 30_000.0;
const NS_PER_MS: f64 = 1e6;
const XLINK: &str = "http://www.w3.org/1999/xlink";
const MARKS: [&str; 3] = ["<animate", "<set", "@keyframes"];
const COLORS: [&str; 4] = ["fill", "stroke", "stop-color", "color"];
const STYLES: [(&str, &str, bool); 15] = [
    ("color", "black", true),
    ("display", "inline", false),
    ("fill", "black", true),
    ("fill-opacity", "1", true),
    ("opacity", "1", false),
    ("stop-color", "black", false),
    ("stop-opacity", "1", false),
    ("stroke", "none", true),
    ("stroke-dasharray", "none", true),
    ("stroke-dashoffset", "0", true),
    ("stroke-opacity", "1", true),
    ("stroke-width", "1", true),
    ("transform", "none", false),
    ("transform-origin", "0 0", false),
    ("visibility", "visible", true),
];
const SHAPES: [&str; 9] = ["cx", "cy", "height", "r", "rx", "ry", "width", "x", "y"];
const PARTS: [(&str, &str); 8] = [
    ("-name", "none"),
    ("-duration", "0s"),
    ("-delay", "0s"),
    ("-timing-function", "ease"),
    ("-iteration-count", "1"),
    ("-direction", "normal"),
    ("-fill-mode", "none"),
    ("-play-state", "running"),
];

type Edits = BTreeMap<usize, BTreeMap<String, String>>;

pub struct Key {
    pub at: f64,
    pub value: Value,
    pub ease: Ease,
}

pub struct Track {
    pub node: NodeId,
    pub name: String,
    pub keys: Vec<Key>,
    pub css: bool,
    pub sum: bool,
    pub on: bool,
    pub motion: Option<Motion>,
    pub span: f64,
    pub count: f64,
    pub back: [bool; 2],
    pub fill: [bool; 2],
    pub starts: Vec<f64>,
    pub speed: f64,
}

impl Track {
    fn period(&self) -> Option<f64> {
        let turn = self.span * if self.back[1] { 2.0 } else { 1.0 };
        (self.count.is_infinite() && turn.is_finite() && !self.starts.is_empty()).then_some(turn)
    }

    fn at(&self, t: f64) -> Option<(f64, f64)> {
        let begun = self.starts.partition_point(|s| *s <= t + 1e-6);
        let from = self.starts.get(begun.saturating_sub(1))?;
        let gone = (t - from) * self.speed / self.span + 1e-9;
        let (turn, part) = if begun == 0 {
            self.fill[0].then_some((0.0, 0.0))?
        } else if gone < self.count {
            (gone.floor(), gone.fract())
        } else if self.count.fract() == 0.0 {
            self.fill[1].then_some((self.count - 1.0, 1.0))?
        } else {
            self.fill[1].then_some((self.count.floor(), self.count.fract()))?
        };
        let back = self.back[0] != (self.back[1] && turn % 2.0 == 1.0);
        let part = if back { 1.0 - part } else { part };
        Some((if self.css { f64::INFINITY } else { *from }, part))
    }

    fn value(&self, part: f64, below: Option<&Value>) -> Option<Value> {
        let next = self.keys.partition_point(|k| k.at <= part);
        let a = self.keys.get(next.saturating_sub(1))?;
        let from = below.filter(|_| next == 1).unwrap_or(&a.value);
        Some(match self.keys.get(next) {
            Some(b) => {
                let along = ((part - a.at) / (b.at - a.at)).clamp(0.0, 1.0);
                let p = a.ease.at(along);
                if self.css && self.name == "visibility" && 0.0 < p && p < 1.0 {
                    let shown = Value::new("visible");
                    let near = [from, &b.value].into_iter().find(|v| **v == shown);
                    near.unwrap_or(from).clone()
                } else {
                    from.mix(&b.value, p)
                }
            }
            None => a.value.clone(),
        })
    }

    fn steps(&self) -> bool {
        let mut moves = self.keys.windows(2);
        moves.all(|w| matches!(w[0].ease, Ease::Steps(..)))
    }
}

pub fn read(name: &str, text: &str) -> Value {
    let color = || d2_rs_math::svg_color::parse_rgba(text.trim());
    if let Some(c) = COLORS.contains(&name).then(color).flatten() {
        Value::color(c)
    } else if name == "d" && text.contains(['a', 'A']) {
        Value::plain(text)
    } else {
        Value::new(text.trim())
    }
}

fn shorthand(one: &str) -> [String; 8] {
    let mut out = PARTS.map(|p| p.1.to_owned());
    let mut times = 0;
    for word in split(one, char::is_whitespace) {
        let k = match word {
            "normal" | "reverse" | "alternate" | "alternate-reverse" => 5,
            "none" | "forwards" | "backwards" | "both" => 6,
            "running" | "paused" => 7,
            w if w == "infinite" || w.parse::<f64>().is_ok() => 4,
            w if clock(w).is_some() => {
                times += 1;
                times.min(2)
            }
            w if w.contains('(') || Ease::new(w).is_some() => 3,
            _ => 0,
        };
        word.clone_into(&mut out[k]);
    }
    out
}

struct Reader<'a, 'i> {
    text: &'a str,
    doc: &'a Document<'i>,
    sheet: &'a Sheet<'a>,
    known: RefCell<BTreeMap<usize, Rc<Declared<'a>>>>,
    options: usvg::Options<'static>,
    budget: &'a Budget,
    tracks: Vec<Track>,
    weight: usize,
}

impl<'a, 'i> Reader<'a, 'i> {
    fn declared(&self, n: Node<'a, 'i>) -> Rc<Declared<'a>> {
        let mut known = self.known.borrow_mut();
        let own = known.entry(n.id().get_usize());
        let read = || match self.budget.goes_on() {
            true => Rc::new(self.sheet.declared(n)),
            false => Rc::default(),
        };
        own.or_insert_with(read).clone()
    }

    fn said(&self, n: Node<'a, 'i>, name: &str) -> Option<String> {
        let all = self.declared(n);
        let styled = all.iter().rfind(|d| d.0 == name);
        let styled = styled.and_then(|d| self.resolved(n, d.1));
        styled.or_else(|| Some(n.attribute(name)?.to_owned()))
    }

    fn resolved(&self, n: Node<'a, 'i>, said: &str) -> Option<String> {
        let mut said = said.to_owned();
        for _ in 0..MAX_VARS {
            let Some(at) = said.rfind("var(") else {
                return Some(said);
            };
            self.budget.goes_on().then_some(())?;
            let mut open = 0;
            let end = said[at..].find(|c| {
                open += i32::from(c == '(') - i32::from(c == ')');
                c == ')' && open == 0
            })?;
            let (name, or) = said[at + 4..at + end]
                .split_once(',')
                .map_or((&said[at + 4..at + end], None), |(n, or)| (n, Some(or)));
            let own = |a: Node<'a, 'i>| {
                let all = self.declared(a);
                let found = all.iter().rfind(|d| d.0 == name.trim())?;
                Some(found.1)
            };
            let found = n.ancestors().find_map(own).or(or)?.trim();
            said = format!("{}{found}{}", &said[..at], &said[at + end + 1..]);
            (said.len() <= MAX_VAR).then_some(())?;
        }
        None
    }

    fn base(&self, n: Node<'a, 'i>, name: &str) -> Option<String> {
        let Some((_, usual, inherited)) = STYLES.iter().find(|s| s.0 == name) else {
            let usual = SHAPES.contains(&name).then_some("0");
            return n.attribute(name).or(usual).map(str::to_owned);
        };
        let far = if *inherited { usize::MAX } else { 1 };
        let mut near = n.ancestors().take(far);
        let found = near.find_map(|a| self.said(a, name).filter(|v| v != "inherit"));
        if name != "color"
            && found
                .as_ref()
                .is_some_and(|v| v.eq_ignore_ascii_case("currentcolor"))
        {
            return self.base(n, "color");
        }
        found.or(Some((*usual).to_owned()))
    }

    fn push(&mut self, mut track: Track) -> Option<()> {
        if track.count > 0.0 && track.span > 0.0 {
            let mut units = track.keys.iter().filter_map(|k| k.value.unit());
            if let Some(unit) = units.find(|u| !u.is_empty()).map(str::to_owned) {
                track.keys.iter_mut().for_each(|k| k.value.in_unit(&unit));
            }
            let weight = track.keys.iter().map(|k| k.value.weight());
            self.weight += weight.sum::<usize>();
            self.tracks.push(track);
        }
        (self.tracks.len() <= MAX_TRACKS && self.weight <= MAX_WEIGHT).then_some(())
    }

    fn view_box(&self) -> Option<[f64; 4]> {
        let root = self.doc.root_element();
        let side = |k| root.attribute(k)?.trim_end_matches("px").parse().ok();
        let Some(v) = root.attribute("viewBox") else {
            return Some([0.0, 0.0, side("width")?, side("height")?]);
        };
        let all = v.split([' ', ',']).filter(|s| !s.is_empty());
        let all: Option<Vec<f64>> = all.map(|s| s.parse().ok()).collect();
        all?.try_into().ok()
    }

    fn fill_box(&self, n: Node<'a, 'i>) -> Option<[f64; 4]> {
        self.budget.goes_on().then_some(())?;
        let id = n.attribute("id").unwrap_or("d2-film-box");
        let still = [("id", id), ("transform", "translate(0)"), ("opacity", "1")];
        let still = still.map(|(k, v)| (k.to_owned(), v.to_owned()));
        let text = rewritten(
            self.text,
            self.doc,
            &[(n.id().get_usize(), still.into())].into(),
        )?;
        let tree = usvg::Tree::from_str(&text, &self.options).ok()?;
        let b = tree.node_by_id(id)?.bounding_box();
        Some([b.x(), b.y(), b.width(), b.height()].map(f64::from))
    }

    fn animations(&mut self, n: Node<'a, 'i>) -> Option<()> {
        let own = self.declared(n);
        let mut lists = PARTS.map(|p| vec![p.1.to_owned()]);
        for (name, value) in own.iter() {
            let Some(name) = name.strip_prefix("animation") else {
                continue;
            };
            let value = self.resolved(n, value)?;
            let parts = split(&value, |c| c == ',');
            if name.is_empty() {
                let all: Vec<_> = parts.into_iter().map(shorthand).collect();
                lists = std::array::from_fn(|k| all.iter().map(|a| a[k].clone()).collect());
            } else {
                let k = PARTS.iter().position(|p| p.0 == name)?;
                lists[k] = parts.into_iter().map(str::to_owned).collect();
            }
        }
        (lists[0].len() <= MAX_NAMES).then_some(())?;
        for (i, name) in lists[0].iter().enumerate() {
            if self.sheet.frames.contains_key(&**name) {
                let part = |l: &'_ Vec<String>| Some(l.get(i % l.len().max(1))?.clone());
                let parts: Option<Vec<String>> = lists.iter().map(part).collect();
                self.animation(n, &parts?)?;
            }
        }
        Some(())
    }

    fn animation(&mut self, n: Node<'a, 'i>, parts: &[String]) -> Option<()> {
        self.budget.goes_on().then_some(())?;
        let usual = Ease::new(&parts[3])?;
        let mut cost = 0;
        let mut found: BTreeMap<String, Vec<(f64, String, Ease)>> = BTreeMap::new();
        for (at, declared) in self.sheet.frames.get(&*parts[0])? {
            let ease = declared
                .iter()
                .rfind(|d| d.0 == "animation-timing-function");
            let ease = ease.map_or(Some(usual), |d| Ease::new(d.1))?;
            let plain = |d: &&(&str, &str)| !d.0.starts_with("animation") && !d.0.starts_with('-');
            for (name, value) in declared.iter().filter(plain) {
                let known = STYLES.iter().any(|s| s.0 == *name) || SHAPES.contains(name);
                let value = self.resolved(n, value).filter(|v| !v.contains("calc("))?;
                (known && *name != "transform-origin" && parts[7] == "running").then_some(())?;
                cost += at.len() * (value.len() + 64);
                (cost <= MAX_WEIGHT).then_some(())?;
                let keys = found.entry((*name).to_owned()).or_default();
                keys.extend(at.iter().map(|at| (*at, value.clone(), ease)));
            }
        }
        if let Some(keys) = found.get_mut("transform") {
            let root = n == self.doc.root_element();
            let area = match self.said(n, "transform-box").as_deref() {
                _ if root => self.view_box(),
                Some("fill-box" | "content-box") => Some(self.fill_box(n)?),
                None | Some("view-box" | "border-box") => {
                    self.view_box().map(|[_, _, w, h]| [0.0, 0.0, w, h])
                }
                _ => return None,
            };
            let said = self.said(n, "transform-origin");
            let usual_origin = if root { "center" } else { "0 0" };
            let [x, y] = origin(said.as_deref().unwrap_or(usual_origin), area)?;
            for at in [0.0, 1.0] {
                if !keys.iter().any(|k| k.0 == at) {
                    keys.push((at, self.base(n, "transform")?, usual));
                }
            }
            for k in keys.iter_mut() {
                k.1 = transform(&k.1, area.map(|a| [a[2], a[3]]))?;
            }
            let longest = keys.iter().map(|k| split(&k.1, char::is_whitespace));
            let longest = longest.max_by_key(Vec::len).unwrap_or_default().join(" ");
            for (_, v, _) in keys {
                let turned = filled(v, &longest);
                *v = format!("translate({x} {y}) {turned} translate({} {})", -x, -y);
            }
            let fixed = [0.0, 1.0].map(|at| (at, "0 0".into(), usual));
            found.insert("transform-origin".into(), fixed.into());
        }
        let count = match &*parts[4] {
            "infinite" => f64::INFINITY,
            c => c.parse().ok()?,
        };
        for (name, mut raw) in found {
            for at in [0.0, 1.0] {
                if !raw.iter().any(|k| k.0 == at) {
                    raw.push((at, self.base(n, &name)?, usual));
                }
            }
            raw.sort_by(|a, b| a.0.total_cmp(&b.0));
            let keys = raw.into_iter().map(|(at, v, ease)| Key {
                at,
                value: read(&name, &v),
                ease,
            });
            self.push(Track {
                node: n.id(),
                keys: keys.collect(),
                name,
                css: true,
                sum: false,
                on: false,
                motion: None,
                span: clock(&parts[1])?,
                count,
                back: [
                    parts[5].ends_with("reverse"),
                    parts[5].starts_with("alternate"),
                ],
                fill: ["backwards", "forwards"].map(|f| parts[6] == f || parts[6] == "both"),
                starts: vec![clock(&parts[2])?],
                speed: 1.0,
            })?;
        }
        Some(())
    }

    fn smil(&mut self) -> Option<Option<f64>> {
        let ids = self.doc.descendants().rev();
        let ids: BTreeMap<&str, Node<'a, 'i>> =
            ids.filter_map(|n| Some((n.attribute("id")?, n))).collect();
        let mut found = Vec::new();
        for n in self.doc.descendants().filter(Node::is_element) {
            let kind = n.tag_name().name();
            if kind != "set" && !kind.starts_with("animate") {
                continue;
            }
            (found.len() < MAX_TRACKS && self.budget.goes_on()).then_some(())?;
            let linked = |n: Node<'a, 'i>| {
                let link = n.attribute("href").or(n.attribute((XLINK, "href")))?;
                Some(ids.get(link.trim().trim_start_matches('#')).copied())
            };
            let path = n.children().find(|c| c.tag_name().name() == "mpath");
            let path = path.map(|p| linked(p).flatten());
            if let Some(target) = linked(n).unwrap_or_else(|| n.parent_element()) {
                let base = |name: &str| self.base(target, name);
                let one = Smil::new(n, target.id(), path, &base)?;
                let motion = one.as_ref().and_then(|s| s.track.motion.as_ref());
                let turned = motion.is_some_and(Motion::turns);
                (!turned || self.said(target, "transform-origin").is_none()).then_some(())?;
                self.weight += motion.map_or(0, Motion::weight);
                (self.weight <= MAX_WEIGHT).then_some(())?;
                found.extend(one);
            }
        }
        let cycle = resolve(&mut found)?;
        found.into_iter().try_for_each(|s| self.push(s.track))?;
        Some(cycle)
    }

    fn edits(&self, t: f64) -> Option<Edits> {
        let now = self.tracks.iter().filter_map(|k| Some((k.at(t)?, k)));
        let mut now: Vec<((f64, f64), &Track)> = now.collect();
        now.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
        let mut mixed: BTreeMap<(usize, &str), Value> = BTreeMap::new();
        for ((_, part), track) in now {
            self.budget.goes_on().then_some(())?;
            let key = (track.node.get_usize(), track.name.as_str());
            let mut below = None;
            if track.sum || track.on {
                let turned = track.name.to_ascii_lowercase().ends_with("transform");
                below = Some(match mixed.remove(&key) {
                    Some(v) => v,
                    None => match self.base(self.doc.get_node(track.node)?, &track.name) {
                        Some(b) if turned => read(&track.name, &transform(&b, None)?),
                        b => read(&track.name, &b.unwrap_or_default()),
                    },
                });
            }
            let mut v = track.value(part, below.as_ref().filter(|_| track.on))?;
            if let Some(motion) = &track.motion {
                v = motion.at(&v)?;
            }
            if let Some(below) = below.filter(|_| track.sum) {
                v = below.plus(&v);
            }
            mixed.insert(key, v);
        }
        let mut out = Edits::new();
        for ((node, name), v) in mixed {
            let edits = out.entry(node).or_default();
            edits.insert(name.to_owned(), v.to_string());
        }
        for (node, edits) in &mut out {
            if let Some(moved) = edits.remove("motion") {
                let own = match edits.remove("transform") {
                    Some(own) => own,
                    None => {
                        let n = self.doc.get_node(NodeId::from(*node))?;
                        transform(&self.base(n, "transform")?, None)?
                    }
                };
                edits.insert("transform".into(), format!("{moved} {own}"));
            }
        }
        Some(out)
    }
}

fn origin(said: &str, area: Option<[f64; 4]>) -> Option<[f64; 2]> {
    let mut words = split(said, char::is_whitespace);
    words.resize(words.len().max(2), "center");
    if matches!(words[0], "top" | "bottom") || matches!(words[1], "left" | "right") {
        words.swap(0, 1);
    }
    let place = |k: usize| {
        let share = match words[k] {
            "left" | "top" => 0.0,
            "center" => 50.0,
            "right" | "bottom" => 100.0,
            w => match w.strip_suffix('%') {
                Some(p) => p.parse::<f64>().ok()?,
                None => {
                    let px = w.trim_end_matches("px").parse::<f64>().ok()?;
                    return Some(area.map_or(0.0, |a| a[k]) + px);
                }
            },
        };
        let a = area?;
        Some(a[k] + a[k + 2] * share / 100.0)
    };
    Some([place(0)?, place(1)?])
}

fn rewritten(text: &str, doc: &Document<'_>, edits: &Edits) -> Option<String> {
    let quoted = |v: &str| {
        let v = v.replace('&', "&amp;").replace('<', "&lt;");
        v.replace('"', "&quot;")
    };
    let styled = |name: &str| STYLES.iter().any(|s| s.0 == name);
    let mut out = String::with_capacity(text.len() + 256);
    let mut done = 0;
    for (id, edits) in edits {
        let n = doc.get_node(NodeId::from(*id))?;
        let start = n.range().start + 1;
        let ends = |c: char| c.is_whitespace() || c == '/' || c == '>';
        let start = start + text.get(start..)?.find(ends)?;
        out.push_str(text.get(done..start)?);
        done = start;
        let own = declared(n.attribute("style").unwrap_or_default());
        let own = own.filter(|(name, _)| !name.starts_with("--"));
        let mut style: String = own.map(|(k, v)| format!("{k}:{v};")).collect();
        for (name, v) in edits {
            if styled(name) {
                style.push_str(&format!("{name}:{v};"));
            } else {
                out.push_str(&format!(" {name}=\"{}\"", quoted(v)));
            }
        }
        out.push_str(&format!(" style=\"{}\"", quoted(&style)));
        for a in n.attributes().filter(|a| a.namespace().is_none()) {
            let name = a.name();
            if name == "style" || (edits.contains_key(name) && !styled(name)) {
                out.push_str(text.get(done..a.range().start)?);
                done = a.range().end;
            }
        }
    }
    out.push_str(text.get(done..)?);
    Some(out)
}

struct Plan {
    lead: f64,
    turn: Option<f64>,
}

fn plan(tracks: &mut [Track], cycle: Option<f64>) -> Option<Plan> {
    let mut lead = cycle.unwrap_or(0.0);
    for t in tracks.iter() {
        let Some(last) = t.starts.last() else {
            continue;
        };
        let ends = last + t.span * t.count;
        lead = lead.max(match cycle {
            Some(c) if last + c > HORIZON => t.starts[0],
            _ if ends.is_finite() => ends,
            _ => *last,
        });
    }
    let periods: Vec<f64> = tracks.iter().filter_map(Track::period).collect();
    let mut turn = cycle.or(periods.iter().copied().reduce(f64::max));
    if let Some(unit) = turn {
        let off = |turn: f64| {
            let off = periods.iter().map(|p| {
                let times = (turn / p).round().max(1.0);
                (turn / p / times - 1.0).abs()
            });
            off.fold(0.0, f64::max)
        };
        let mut best = unit;
        for i in 2..=(USUAL_TURN / unit).min(MAX_SAMPLES) as u32 {
            if off(best) < 1e-3 {
                break;
            }
            let longer = unit * f64::from(i);
            if off(longer) < off(best) {
                best = longer;
            }
        }
        (off(best) <= OFF).then_some(())?;
        for t in tracks {
            if let Some(p) = t.period() {
                t.speed = (best / p).round().max(1.0) * p / best;
            }
        }
        turn = Some(best);
    }
    let known = cycle.is_none() || lead + turn.unwrap_or(0.0) <= HORIZON;
    known.then_some(Plan { lead, turn })
}

pub fn film(data: &[u8], side: f64, budget: &Budget) -> Option<Moving> {
    if data.len() > MAX_SOURCE {
        return None;
    }
    let text = std::str::from_utf8(data).ok()?;
    if text.contains("<!ENTITY") || !MARKS.iter().any(|m| text.contains(m)) {
        return None;
    }
    let doc = parsed(text)?;
    let tagged = |name: &str| doc.descendants().any(|n| n.tag_name().name() == name);
    let css = sheet(&doc)?;
    let own = doc.descendants().filter_map(|n| n.attribute("style"));
    let work = own.chain([&*css]).map(|s| s.len() * s.len()).sum::<usize>();
    let nodes = doc.descendants().count();
    let deep = doc
        .descendants()
        .any(|n| n.ancestors().nth(MAX_DEPTH).is_some());
    if work > MAX_SHEET * MAX_SHEET || deep || nodes > MAX_NODES {
        return None;
    }
    let mut rules = Flat::default();
    flat(&css, 0, &mut rules)?;
    let sheet = Sheet::new(&rules, &doc)?;
    let fonts = if tagged("text") {
        svgfonts::fonts()
    } else {
        Arc::default()
    };
    let mut reader = Reader {
        text,
        doc: &doc,
        sheet: &sheet,
        known: RefCell::default(),
        options: usvg_options(fonts),
        budget,
        tracks: Vec::new(),
        weight: 0,
    };
    let cycle = reader.smil()?;
    if !sheet.frames.is_empty() {
        for n in doc.descendants().filter(Node::is_element) {
            budget.goes_on().then_some(())?;
            reader.animations(n)?;
        }
    }
    let plan = plan(&mut reader.tracks, cycle)?;
    shot(&reader, &plan, side)
}

fn shot(reader: &Reader<'_, '_>, plan: &Plan, side: f64) -> Option<Moving> {
    let budget = reader.budget;
    let page = |t: f64| rewritten(reader.text, reader.doc, &reader.edits(t)?);
    let paint = |page: &str| {
        let tree = usvg::Tree::from_str(page, &reader.options).ok()?;
        let img = drawn(&tree, side)?;
        Some(([img.width(), img.height()], png(&img.into())?))
    };
    let whole = plan.lead + plan.turn.unwrap_or(0.0);
    let slow = plan.turn.is_none_or(|t| t >= 1.0);
    (slow && 0.0 < whole && whole <= LONGEST).then_some(())?;
    let cost = |t: f64| {
        budget.goes_on().then_some(())?;
        let began = Instant::now();
        paint(&page(t)?)?;
        Some(began.elapsed().as_secs_f64())
    };
    let cost = cost(0.0)?.max(cost(whole * 0.4)?).max(1e-6);
    let room = budget.left().as_secs_f64() / 2.0 / cost;
    let poses = reader.tracks.iter().all(Track::steps);
    let rate = (room.min(MAX_SAMPLES) / whole * 1000.0).min(if poses { POSES } else { RATE });
    (rate >= SLOWEST).then_some(())?;
    let step = match plan.turn {
        Some(t) => t / (t * rate / 1000.0).ceil(),
        None => 1000.0 / rate,
    };
    let lead = (plan.lead / step - 1e-6).ceil();
    let last = lead + plan.turn.map_or(1.0, |t| (t / step).round());
    let ns = |steps: f64| (steps * step * NS_PER_MS) as u64;
    let mut out = Moving {
        frames: Vec::new(),
        size: [0; 2],
        ends: Vec::new(),
        turns: plan.turn.is_none().then_some(1),
        still: Some(at_rest(reader.text, side)?),
        lead: plan.turn.map_or(0, |_| ns(lead)),
    };
    let (mut shown, mut bytes) = (String::new(), 0);
    for i in 0..last as u32 {
        budget.goes_on().then_some(())?;
        let (end, page) = (ns(f64::from(i) + 1.0), page(f64::from(i) * step)?);
        if page == shown
            && let Some(last) = out.ends.last_mut()
        {
            *last = end;
            continue;
        }
        let (size, data) = paint(&page)?;
        bytes += data.len();
        (bytes <= budget.bytes && (i == 0 || size == out.size)).then_some(())?;
        out.size = size;
        out.frames.push(data);
        out.ends.push(end);
        shown = page;
    }
    (out.ends.len() > 1).then_some(out)
}

#[cfg(test)]
#[path = "d2_film_tests.rs"]
mod tests;
