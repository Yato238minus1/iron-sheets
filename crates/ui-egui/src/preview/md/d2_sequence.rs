use super::d2_arrange::{depth, parent};
use super::d2_newer::{Source, Theme, stroke};
use super::d2_route::{Line, grown, hits};
use super::d2_tags::{At, Tag, carry};
use super::d2_tie::{label_at, pieces_of};
use d2_rs_core::ir::NodeId as Ir;
use d2_rs_core::{
    EdgeId, EdgeLabel, Graph, LabelPosition, LayoutResult, NodeId, Point, Rect, SequenceV2,
    SequenceV2Line, Size,
};
use iron_sheets_app_core::d2::newer;
use serde_json::{Value, json};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};

const CAPTION_ROOM: f64 = 4.0;
const CROSS: f64 = 16.0;
const CROSS_ROOM: f64 = 8.0;
const CROSS_STROKE: &str = "B1";
const CROSS_WIDTH: i32 = 2;
const CROSS_LAYER: i32 = 6;
const LABEL_PADDING: f64 = 5.0;
const SPAN_PADDING: f64 = 10.0;
const LEAST_SPAN: f64 = 32.0;
const TINT: f64 = 0.18;
const LANE_ROOM: f64 = 14.0;
const HEAD_ROOM: f64 = 18.0;
const PILL_ROOM: f64 = 14.0;
const WAIT_LINE: [f64; 2] = [1.0, 2.0];
const WAIT_FONT: u32 = 16;
const WAIT_ROOM: [f64; 2] = [37.5, 45.5];
const BRANCH_AT: [f64; 2] = [8.0, 3.0];
const BRANCH_ROOM: f64 = 4.0;
const IN_FLIGHT: &str =
    "sequence item overlaps a message in flight. Use separate lanes or wait for its arrival";
const SAME_ROW: &str = "sequence timeline items overlap on a shared row; give them separate rows or use disjoint participants";
const OUTLINE: f64 = 12.0;
const BASELINE: f64 = 0.17;
const TEXT_HEIGHT: f64 = 1.35;
const SPACE: char = '\u{a0}';
const MAX_SPACES: usize = 64;
const OUTER_RUNS: usize = 3;

type Lay<'a> = &'a dyn Fn(&Graph) -> Result<LayoutResult, String>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Paired,
    Filled,
    Tinted,
}

struct Badge {
    text: String,
    style: Style,
    outlined: bool,
    size: [f64; 2],
    font: u32,
    em: f64,
    first: f64,
}

#[derive(Default)]
pub struct Sequence {
    scopes: Vec<Scope>,
    lost: HashMap<EdgeId, [f64; 2]>,
    badges: HashMap<EdgeId, Badge>,
    waits: HashSet<EdgeId>,
    spoken: HashSet<EdgeId>,
    replies: HashMap<EdgeId, [bool; 3]>,
    pub hidden: HashMap<String, String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum What {
    Message(EdgeId),
    Object(NodeId),
}

struct Item {
    what: What,
    frame: Option<NodeId>,
    height: f64,
    back: f64,
    told: bool,
    flip: bool,
    wait: bool,
}

struct Scope {
    id: NodeId,
    items: Vec<Item>,
    spans: Vec<NodeId>,
    groups: Vec<NodeId>,
    branches: Vec<NodeId>,
    outer: Vec<NodeId>,
    actors: Vec<NodeId>,
    born: HashMap<NodeId, EdgeId>,
    gone: HashMap<NodeId, EdgeId>,
    timed: bool,
}

impl Item {
    fn end(&self, second: bool) -> usize {
        usize::from(second != self.flip)
    }
}

struct Slot {
    time: [f64; 2],
    across: [i64; 2],
    ends: Option<[i64; 2]>,
}

impl Slot {
    fn clash(&self, old: &Slot) -> Option<&'static str> {
        let ([from, _], [began, arrival]) = (self.time, old.time);
        let apart = self.across[0] > old.across[1] || old.across[0] > self.across[1];
        let behind = from > began && self.ends.is_some() && self.ends == old.ends;
        if apart {
            None
        } else if arrival > from {
            (!behind).then_some(IN_FLIGHT)
        } else {
            (from == began).then_some(SAME_ROW)
        }
    }
}

struct Row {
    old: [f64; 2],
    new: [f64; 2],
    room: [f64; 2],
}

fn within(g: &Graph, id: NodeId, above: NodeId) -> bool {
    std::iter::successors(Some(id), |p| parent(g, *p)).any(|p| p == above)
}

fn kind(data: &SequenceV2, id: NodeId) -> &str {
    data.nodes.get(&id).map_or("", |n| n.shape.as_str())
}

fn is_branch(g: &Graph, data: &SequenceV2, id: NodeId) -> bool {
    parent(g, id).is_some_and(|p| {
        kind(data, p) == "edge-group" && data.nodes.get(&p).is_some_and(|n| n.branched)
    })
}

fn is_actor(g: &Graph, data: &SequenceV2, scope: NodeId, id: NodeId) -> bool {
    let above = parent(g, id);
    let top = above == (scope != NodeId::ROOT).then_some(scope);
    (top || above.is_some_and(|p| kind(data, p) == "actor-group"))
        && !matches!(
            kind(data, id),
            "edge-group" | "actor-group" | "sequence-diagram-checkpoint"
        )
}

fn frame(g: &Graph, data: &SequenceV2, scope: NodeId, from: Option<NodeId>) -> Option<NodeId> {
    std::iter::successors(from, |p| parent(g, *p))
        .take_while(|id| *id != scope)
        .find(|id| kind(data, *id) == "edge-group" || is_branch(g, data, *id))
}

fn actor(g: &Graph, data: &SequenceV2, scope: NodeId, id: NodeId) -> Option<NodeId> {
    std::iter::successors(Some(id), |p| parent(g, *p)).find(|p| is_actor(g, data, scope, *p))
}

fn endpoint(g: &Graph, id: EdgeId, second: bool) -> Option<NodeId> {
    g.edge(id).map(|e| if second { e.target } else { e.source })
}

fn between(g: &Graph, data: &SequenceV2, scope: NodeId, id: EdgeId) -> [Option<NodeId>; 2] {
    [false, true].map(|end| actor(g, data, scope, endpoint(g, id, end)?))
}

type Measure<'a> = &'a dyn Fn(&Graph, EdgeId, &str) -> Size;

impl Sequence {
    pub fn new(
        s: &Source<'_>,
        g: &mut Graph,
        shapes: &HashMap<String, Ir>,
        edges: &HashMap<EdgeId, Ir>,
        measure: Measure<'_>,
    ) -> Result<Self, String> {
        let mut out = Self::default();
        out.pauses(s, g, edges, measure);
        if let Some(data) = &g.sequence_v2 {
            out.fill(s, g, data, edges, shapes)?;
            out.number(s, g, shapes, measure);
        }
        for (id, [_, least]) in &mut out.lost {
            let heads = g.edge_arrowhead_labels(*id);
            let pills = [heads.source, heads.target].into_iter().flatten();
            let pills = pills.map(|l| measure(g, *id, &l.text).width + PILL_ROOM);
            let caption = g.edge_label(*id).map_or(0.0, |l| l.size.width);
            *least += caption.max(pills.sum());
        }
        Ok(out)
    }

    fn pauses(
        &mut self,
        s: &Source<'_>,
        g: &mut Graph,
        edges: &HashMap<EdgeId, Ir>,
        measure: Measure<'_>,
    ) {
        let Some(data) = &g.sequence_v2 else { return };
        let waits = data.edges.keys().filter(|id| {
            let arrows = g.edge_arrows(**id);
            let owner = endpoint(g, **id, false).and_then(|n| g.sequence_v2_owner(n));
            let [from, to] = owner.map_or([None; 2], |scope| between(g, data, scope, **id));
            from.is_some() && to.is_some() && !arrows.source && !arrows.target
        });
        self.waits = waits.copied().collect();
        for id in data.edges.keys().filter(|id| !self.waits.contains(id)) {
            let own = |ir: &Ir| s.text(*ir, "style.font-color").is_some();
            if !edges.get(id).is_some_and(own) {
                self.spoken.insert(*id);
            }
        }
        for id in &self.waits {
            let get = |p: &str| edges.get(id).and_then(|ir| s.text(*ir, p));
            if get("style.font-size").is_none() {
                g.set_edge_font_size(*id, WAIT_FONT);
            }
            g.set_edge_label_bold(*id, get("style.bold").is_none_or(|b| b == "true"));
            let mut style = g.edge_style(*id);
            style.font_color.get_or_insert_with(|| "N2".into());
            g.set_edge_style(*id, style);
            if let Some(mut label) = g.edge_label(*id).cloned() {
                label.size = measure(g, *id, &label.text);
                g.set_edge_label(*id, Some(label));
            }
            if let Some(m) = g.sequence_v2.as_mut().and_then(|d| d.edges.get_mut(id)) {
                m.label_near = Some(LabelPosition::InsideMiddleCenter.d2_name().to_owned());
                m.number = 0;
            }
        }
    }

    fn fill(
        &mut self,
        s: &Source<'_>,
        g: &Graph,
        data: &SequenceV2,
        edges: &HashMap<EdgeId, Ir>,
        shapes: &HashMap<String, Ir>,
    ) -> Result<(), String> {
        for scope in data.scopes.keys().copied() {
            let mut one = Scope::new(g, data, scope);
            for i in 0..one.items.len() {
                let What::Message(id) = one.items[i].what else {
                    continue;
                };
                let Some(ir) = edges.get(&id).copied() else {
                    continue;
                };
                let [from, to] = between(g, data, scope, id);
                let arrows = g.edge_arrows(id);
                let one_way = arrows.source != arrows.target;
                let travels = one_way && from != to;
                let height = s.text(ir, "height").unwrap_or_default();
                let mut tall = height.trim().parse().unwrap_or(0.0);
                if tall < 0.0 {
                    let why = "sequence message height must be a non-negative integer";
                    return Err(s.blame_at(ir, "height", &format!("{why}: \"{height}\"")));
                }
                if !travels {
                    tall = 0.0;
                }
                let back = s.number(ir, newer::AFTER).filter(|n| *n < 0.0);
                if let Some(back) = back {
                    let next = one.items.get(i + 1).map(|n| n.frame);
                    let why = if tall <= 0.0 {
                        "negative vertical-gap requires a one-way sequence message between different actors with positive height".to_owned()
                    } else if -back > tall {
                        format!(
                            "vertical-gap cannot start the next item before dispatch. Use at least -{tall} for this height"
                        )
                    } else if next != Some(one.items[i].frame) {
                        "negative vertical-gap needs a following item in the same sequence frame or branch".to_owned()
                    } else {
                        String::new()
                    };
                    if !why.is_empty() {
                        return Err(s.blame_at(ir, newer::AFTER, &why));
                    }
                }
                let item = &mut one.items[i];
                item.height = tall;
                item.back = back.unwrap_or(0.0);
                item.flip = travels && arrows.source;
                item.wait = self.waits.contains(&id);
                one.timed |= tall > 0.0 || item.wait;
                let style = g.edge_style(id);
                let heads = g.edge_arrowheads(id);
                if one_way && dashed(style.stroke_dash.as_deref()) {
                    let bare = [
                        arrows.source && heads.source.is_none(),
                        arrows.target && heads.target.is_none(),
                    ];
                    let color = s.text(ir, "style.font-color").is_none();
                    self.replies.insert(id, [bare[0], bare[1], color]);
                }
                let head = if arrows.source {
                    heads.source
                } else {
                    heads.target
                };
                if travels
                    && head.as_deref() == Some("cross")
                    && let Some(w) = s.number(ir, "width").filter(|w| *w > 0.0)
                {
                    let line = s.number(ir, "style.stroke-width").unwrap_or(0.0).max(2.0);
                    self.lost
                        .insert(id, [w, HEAD_ROOM + 2.0 * (2.5 * line).floor()]);
                }
            }
            self.lives(s, g, data, (shapes, edges), &mut one)?;
            one.overlaps(g, data, &|what, why| {
                let ir = match what {
                    What::Message(id) => edges.get(&id),
                    What::Object(id) => g.node(id).and_then(|n| shapes.get(&n.external_id)),
                };
                ir.map_or_else(|| why.to_owned(), |ir| s.blame(*ir, why))
            })?;
            self.scopes.push(one);
        }
        Ok(())
    }

    fn lives(
        &mut self,
        s: &Source<'_>,
        g: &Graph,
        data: &SequenceV2,
        (shapes, edges): (&HashMap<String, Ir>, &HashMap<EdgeId, Ir>),
        scope: &mut Scope,
    ) -> Result<(), String> {
        let named = |id: NodeId| shapes.get(&g.node(id)?.external_id).copied();
        let mut lives: HashMap<NodeId, (NodeId, bool)> = HashMap::new();
        for id in scope.spans.iter().copied() {
            let (Some(own), Some(ir)) = (parent(g, id), named(id)) else {
                continue;
            };
            let starts = match newer::plain_name(s.compiler, ir).as_deref() {
                Some("create") => true,
                Some("delete") => false,
                _ => continue,
            };
            let mut ends = g.edges().filter(|(_, e)| e.source == id || e.target == id);
            let arrives = ends.all(|(edge, e)| {
                let arrows = g.edge_arrows(edge);
                e.source != e.target
                    && arrows.source == (e.source == id)
                    && arrows.target == (e.target == id)
            });
            if scope.actors.contains(&own)
                && arrives
                && !g.nodes().any(|(_, n)| n.parent == Some(id))
                && newer::only_in_connections(s.compiler, ir)
            {
                lives.insert(id, (own, starts));
            }
        }
        if lives.is_empty() {
            return Ok(());
        }
        let on = |e: EdgeId| {
            let ends = [false, true].map(|end| endpoint(g, e, end));
            ends.into_iter()
                .flatten()
                .find_map(|n| lives.get(&n).copied())
        };
        let starting: HashSet<NodeId> = lives.values().filter(|l| l.1).map(|l| l.0).collect();
        for item in &scope.items {
            let (life, both, ir) = match item.what {
                What::Message(e) => (on(e), between(g, data, scope.id, e), edges.get(&e).copied()),
                What::Object(n) => (None, [actor(g, data, scope.id, n), None], named(n)),
            };
            let blame = |a: NodeId, why: &str| {
                let name = g.node(a).map_or("", |n| &n.external_id);
                let why = why.replace("{name}", name);
                Err(ir.map_or_else(|| why.clone(), |ir| s.blame(ir, &why)))
            };
            if let (Some((own, true)), What::Message(e)) = (life, item.what) {
                if both == [Some(own); 2] {
                    return blame(own, "actor {name} cannot create itself");
                }
                if scope.born.contains_key(&own) {
                    return blame(
                        own,
                        "actor {name} can only be created once. Use {name}.\"create\" for an ordinary span",
                    );
                }
                scope.born.insert(own, e);
            }
            if let Some((own, false)) = life
                && scope.gone.contains_key(&own)
            {
                return blame(
                    own,
                    "actor {name} can only be deleted once. Use {name}.\"delete\" for an ordinary span",
                );
            }
            for a in both.into_iter().flatten() {
                if starting.contains(&a) && !scope.born.contains_key(&a) {
                    return blame(
                        a,
                        "actor {name} is used before creation. Move this item after {name}.create or use {name}.\"create\" for an ordinary span",
                    );
                }
                if scope.gone.contains_key(&a) {
                    return blame(
                        a,
                        "actor {name} is used after deletion. Move this item before {name}.delete or use {name}.\"delete\" for an ordinary span",
                    );
                }
            }
            if let (Some((own, false)), What::Message(e)) = (life, item.what) {
                scope.gone.insert(own, e);
            }
        }
        for (id, (own, _)) in lives {
            if let (Some(n), Some(own)) = (g.node(id), g.node(own)) {
                self.hidden
                    .insert(n.external_id.clone(), own.external_id.clone());
            }
        }
        scope.timed = true;
        Ok(())
    }

    fn number(
        &mut self,
        s: &Source<'_>,
        g: &mut Graph,
        shapes: &HashMap<String, Ir>,
        measure: Measure<'_>,
    ) {
        for scope in &self.scopes {
            let Some(data) = g.sequence_v2.as_ref() else {
                return;
            };
            let told = |id: NodeId| {
                let ir = match id {
                    NodeId::ROOT => s.board,
                    id => *shapes.get(&g.node(id)?.external_id)?,
                };
                s.text(ir, newer::NUMBERED)
            };
            if told(scope.id).as_deref() == Some("false") {
                continue;
            }
            let style = if s.words {
                Some("inline".to_owned())
            } else {
                told(scope.id)
            };
            let numbered = |id: NodeId| told(id).as_deref() == Some("true");
            let names = scope.numbers(g, data, &self.waits, &numbered);
            if let Some(own) = g
                .sequence_v2
                .as_mut()
                .and_then(|d| d.scopes.get_mut(&scope.id))
            {
                own.numbered = true;
            }
            for (id, text) in names {
                let rich = g.edge_style(id).language.is_some_and(|l| !l.is_empty());
                let number = g.sequence_v2.as_mut().and_then(|d| d.edges.get_mut(&id));
                let Some(number) = number else { continue };
                if rich {
                    let digits = text.trim_end_matches(|c: char| !c.is_ascii_digit());
                    number.number = digits.parse().unwrap_or(number.number);
                    continue;
                }
                number.number = 0;
                let mut label = g.edge_label(id).cloned().unwrap_or(EdgeLabel {
                    text: String::new(),
                    size: Size::default(),
                    position: LabelPosition::Unset,
                    percentage: 0.0,
                });
                let look = match style.as_deref() {
                    Some("inline") => None,
                    Some("filled") => Some(Style::Filled),
                    Some("tinted") => Some(Style::Tinted),
                    _ => Some(Style::Paired),
                };
                let Some(look) = look else {
                    label.text = match label.text.as_str() {
                        "" => text,
                        old => format!("{text}. {old}"),
                    };
                    label.size = measure(g, id, &label.text);
                    g.set_edge_label(id, Some(label));
                    continue;
                };
                let mut badge = Badge::new(
                    text,
                    look,
                    self.replies.contains_key(&id),
                    f64::from(g.edge_font_size(id)),
                );
                let blank = |n: usize| {
                    let text = format!("x{}x", String::from(SPACE).repeat(n));
                    measure(g, id, &text).width
                };
                let step = ((blank(MAX_SPACES) - blank(0)) / MAX_SPACES as f64).max(1.0);
                let bare = label.text.is_empty();
                let need = badge.size[0] + if bare { 0.0 } else { badge.gap() };
                let spaces = (need / step).ceil().min(MAX_SPACES as f64);
                let pad = String::from(SPACE).repeat(spaces as usize);
                let first = label.text.lines().next().unwrap_or_default();
                badge.first = measure(g, id, first).width + spaces * step;
                label.size = measure(g, id, if bare { "0" } else { &label.text });
                label.size.width = match bare {
                    true => spaces * step,
                    false => label.size.width + spaces * step,
                };
                label.text = format!("{pad}{}", label.text.replace('\n', &format!("\n{pad}")));
                g.set_edge_label(id, Some(label));
                self.badges.insert(id, badge);
            }
        }
    }

    pub fn dress(&self, id: EdgeId, c: &mut Value, theme: &Theme<'_>, wide: bool) {
        for end in ["src", "dst"] {
            if let Some(own) = c[end].as_str().and_then(|d| self.hidden.get(d)) {
                c[end] = json!(own);
            }
        }
        if let Some([from, to, color]) = self.replies.get(&id) {
            for (end, bare) in [("srcArrow", from), ("dstArrow", to)] {
                if *bare {
                    c[end] = json!("line");
                }
            }
            if *color {
                c["color"] = json!("N2");
            }
        } else if self.spoken.contains(&id) {
            c["color"] = json!("N1");
        }
        if self.waits.contains(&id) {
            if !wide {
                stroke(c, WAIT_LINE[0]);
            }
            if c["strokeDash"].as_f64().unwrap_or(0.0) == 0.0 {
                c["strokeDash"] = json!(WAIT_LINE[1]);
            }
            if c["stroke"] == "B1" {
                c["stroke"] = json!("B2");
            }
            if c["fill"].as_str().is_none_or(str::is_empty) {
                c["fill"] = json!("N7");
            }
        }
        if let Some((at, shape)) = self.badges.get(&id).and_then(|b| b.shape(c, theme)) {
            carry(c, at, shape);
        }
    }

    pub fn still(&self) -> bool {
        let still = |s: &Scope| !s.timed && s.groups.is_empty() && s.branches.is_empty();
        self.lost.is_empty() && self.scopes.iter().all(still)
    }

    pub fn lay_out(&self, g: &Graph, run: Lay<'_>) -> Result<LayoutResult, String> {
        let mut r = run(g)?;
        let Some(data) = g.sequence_v2.as_ref() else {
            return Ok(r);
        };
        if !self.still() {
            r = self.moved(g, data, r, run)?;
        }
        for s in &self.scopes {
            if s.timed || s.items.iter().any(|i| i.told) {
                s.part_captions(g, data, &mut r);
            }
        }
        Ok(r)
    }

    fn moved(
        &self,
        g: &Graph,
        data: &SequenceV2,
        mut r: LayoutResult,
        run: Lay<'_>,
    ) -> Result<LayoutResult, String> {
        let mut grown = Vec::new();
        for s in &self.scopes {
            if s.timed {
                let by = s.retime(g, data, &mut r);
                if by > 0.5 && s.id != NodeId::ROOT {
                    grown.push((s, by));
                }
            }
        }
        for (id, [told, least]) in &self.lost {
            if let Some([a, .., b]) = r.routes.get_mut(id).map(Vec::as_mut_slice) {
                let long = b.x - a.x;
                let travel = told.min(long.abs() - LANE_ROOM).max(*least) * long.signum();
                if g.edge_arrows(*id).source {
                    a.x = b.x - travel;
                } else {
                    b.x = a.x + travel;
                }
            }
        }
        if !grown.is_empty() {
            r = self.outer(g, r, &grown, run)?;
        }
        for s in &self.scopes {
            s.titles(g, data, &mut r);
        }
        Ok(r)
    }

    fn outer(
        &self,
        g: &Graph,
        inner: LayoutResult,
        grown: &[(&Scope, f64)],
        run: Lay<'_>,
    ) -> Result<LayoutResult, String> {
        let mut bigger = g.clone();
        let mut add: Vec<f64> = grown.iter().map(|g| g.1).collect();
        let size = |id: NodeId| g.node(id).map_or(0.0, |n| n.size.height);
        let tallest = |s: &Scope| {
            let all = s.actors.iter().copied();
            all.max_by(|a, b| size(*a).total_cmp(&size(*b)))
        };
        let height =
            |r: &LayoutResult, s: &Scope| r.boxes.get(&s.id).map_or(0.0, |b| b.size.height);
        let mut left = OUTER_RUNS;
        let mut out = loop {
            for ((s, _), add) in grown.iter().zip(&add) {
                if let Some(id) = tallest(s)
                    && let Some(n) = bigger.node_mut(id)
                {
                    n.size.height = size(id) + add;
                }
            }
            let r = run(&bigger)?;
            left -= 1;
            let mut fits = true;
            for ((s, by), add) in grown.iter().zip(&mut add) {
                let got = height(&r, s) - (height(&inner, s) - by);
                if (got - by).abs() > 1.0 && got > 0.0 {
                    *add *= by / got;
                    fits = false;
                }
            }
            if fits || left == 0 {
                break r;
            }
        };
        for s in self.scopes.iter().filter(|s| s.id != NodeId::ROOT) {
            s.carry(g, &inner, &mut out);
        }
        Ok(out)
    }
}

fn letters(i: usize) -> String {
    let letter = char::from(b'a' + (i % 26) as u8);
    String::from(letter).repeat(i / 26 + 1)
}

impl Badge {
    fn new(text: String, style: Style, outlined: bool, em: f64) -> Self {
        let mut n = text.chars().count();
        if text.ends_with(|c: char| c.is_ascii_alphabetic()) {
            n = n.max(3);
        }
        let share = if text.len() == 1 { 0.76 } else { 0.69 };
        Self {
            size: [(em * (0.30 + 0.42 * n as f64)).ceil().max(em), em],
            font: (em * share).round().max(1.0) as u32,
            text,
            style,
            outlined,
            em,
            first: 0.0,
        }
    }

    fn gap(&self) -> f64 {
        ((self.em + 1.0) / 3.0).floor()
    }

    fn shape(&self, c: &Value, theme: &Theme<'_>) -> Option<(At, Value)> {
        let [width, height] = self.size;
        let mut x = (c["labelWidth"].as_f64().unwrap_or(0.0) - self.first) / 2.0;
        if self.first < width + self.gap() {
            x += (self.first - width) / 2.0;
        }
        let at = At::Caption([x + width / 2.0, BASELINE * self.em + height / 2.0]);
        let outlined = self.style == Style::Paired && self.outlined;
        let border = if outlined { self.em / OUTLINE } else { 0.0 };
        let fill = match self.style {
            Style::Tinted => theme.faded(Some("B1"), TINT)?,
            _ if outlined => "N7".to_owned(),
            _ => "B1".to_owned(),
        };
        let dark = outlined || self.style == Style::Tinted;
        let tag = Tag {
            id: format!("{}:number", c["id"].as_str().unwrap_or_default()),
            size: self.size.map(|s| s - border),
            radius: (height / 2.0) as i64,
            fill,
            stroke: "B1".to_owned(),
            width: border,
            opacity: 1.0,
            text: &self.text,
            text_size: Size {
                width,
                height: TEXT_HEIGHT * f64::from(self.font),
            },
            font: self.font,
            color: if dark { "B1" } else { "N7" }.to_owned(),
            bold: true,
            ..Tag::new(c)
        };
        Some((at, tag.shape()))
    }
}

fn dashed(dash: Option<&str>) -> bool {
    dash.and_then(|d| d.trim().parse::<f64>().ok())
        .is_some_and(|d| d != 0.0)
}

fn label_room(g: &Graph, data: &SequenceV2, id: EdgeId) -> [f64; 2] {
    let Some(l) = g.edge_label(id).filter(|l| !l.text.is_empty()) else {
        return [0.0; 2];
    };
    let near = data.edges.get(&id).and_then(|m| m.label_near.as_deref());
    let near = near.map_or(LabelPosition::OutsideTopCenter, LabelPosition::from_d2_name);
    let full = l.size.height + LABEL_PADDING + 1.0;
    match near {
        LabelPosition::OutsideBottomLeft
        | LabelPosition::OutsideBottomCenter
        | LabelPosition::OutsideBottomRight => [0.0, full],
        p if p.is_outside() => [full, 0.0],
        _ => [l.size.height / 2.0; 2],
    }
}

fn wait_width(g: &Graph, id: EdgeId) -> f64 {
    let label = g.edge_label(id).filter(|l| !l.text.is_empty());
    label.map_or(WAIT_ROOM[1], |l| l.size.width + WAIT_ROOM[0])
}

fn bottom(b: &Rect) -> f64 {
    b.origin.y + b.size.height
}

fn stretched(b: &Rect, ends: &[[f64; 2]], least: f64) -> Rect {
    let span = |k: usize| {
        let all = ends.iter().map(|e| e[k]);
        all.fold([f64::MAX, f64::MIN], |[a, b], y| [a.min(y), b.max(y)])
    };
    let ([low, high], [new_low, new_high]) = (span(0), span(1));
    if ends.is_empty() {
        return *b;
    }
    let top = b.origin.y + new_low - low;
    let pad = if b.size.height > least {
        bottom(b) - high
    } else {
        SPAN_PADDING
    };
    let mut out = *b;
    out.origin.y = top;
    out.size.height = (new_high + pad - top).max(least.min(b.size.height));
    out
}

impl Scope {
    fn new(g: &Graph, data: &SequenceV2, id: NodeId) -> Self {
        let mut out = Self {
            id,
            items: Vec::new(),
            spans: Vec::new(),
            groups: Vec::new(),
            branches: Vec::new(),
            outer: Vec::new(),
            actors: Vec::new(),
            born: HashMap::new(),
            gone: HashMap::new(),
            timed: false,
        };
        let mut items: Vec<(&[u64], Item)> = Vec::new();
        for (e, m) in &data.edges {
            if endpoint(g, *e, false).and_then(|n| g.sequence_v2_owner(n)) == Some(id) {
                items.push((
                    &m.order,
                    Item {
                        what: What::Message(*e),
                        frame: frame(g, data, id, m.declaration_scope),
                        height: 0.0,
                        back: 0.0,
                        told: m.vertical_gap.is_some(),
                        flip: false,
                        wait: false,
                    },
                ));
            }
        }
        let object = |n: NodeId, told: bool| Item {
            what: What::Object(n),
            frame: frame(g, data, id, parent(g, n)).or_else(|| {
                let scope = data.nodes.get(&n).and_then(|n| n.declaration_scope);
                frame(g, data, id, scope)
            }),
            height: 0.0,
            back: 0.0,
            told,
            flip: false,
            wait: false,
        };
        let mut own: Vec<(NodeId, &[u64])> = data
            .nodes
            .iter()
            .filter(|(n, _)| g.sequence_v2_owner(**n) == Some(id))
            .map(|(n, o)| (*n, o.order.as_slice()))
            .collect();
        own.sort_by_key(|(n, _)| std::cmp::Reverse(depth(g, *n)));
        let mut hollow = Vec::new();
        for (n, order) in own {
            let above = actor(g, data, id, n);
            match kind(data, n) {
                "edge-group" => out.groups.push(n),
                _ if is_branch(g, data, n) => out.branches.push(n),
                "actor-group" => {
                    out.outer.push(n);
                    continue;
                }
                "sequence-diagram-checkpoint" => {
                    let told = g.grid_spacing(n).vertical_gap.is_some();
                    items.push((order, object(n, told)));
                    continue;
                }
                _ if above == Some(n) => {
                    out.actors.push(n);
                    continue;
                }
                _ if above.is_none() => continue,
                "" => out.spans.push(n),
                _ => {
                    let told = g.grid_spacing(n).vertical_gap.is_some();
                    items.push((order, object(n, told)));
                    continue;
                }
            }
            hollow.push((n, order));
        }
        for (n, order) in hollow {
            let filled = items.iter().any(|(_, i)| match i.what {
                What::Message(e) => {
                    let ends = [false, true].map(|end| endpoint(g, e, end));
                    ends.iter().flatten().any(|e| within(g, *e, n))
                        || i.frame.is_some_and(|f| within(g, f, n))
                }
                What::Object(o) => within(g, o, n) || i.frame.is_some_and(|f| within(g, f, n)),
            });
            if !filled {
                items.push((order, object(n, false)));
            }
        }
        items.sort_by(|a, b| a.0.cmp(b.0));
        out.items = items.into_iter().map(|i| i.1).collect();
        out
    }

    fn overlaps(
        &self,
        g: &Graph,
        data: &SequenceV2,
        blame: &dyn Fn(What, &str) -> String,
    ) -> Result<(), String> {
        if !self.items.iter().any(|i| i.told) {
            return Ok(());
        }
        let place = |id: NodeId| {
            let up = std::iter::successors(Some(id), |p| parent(g, *p));
            let up = up.take_while(|p| *p != self.id);
            let mut path: Vec<&[u64]> = up
                .filter_map(|p| Some(data.nodes.get(&p)?.order.as_slice()))
                .collect();
            path.reverse();
            path
        };
        let mut lanes = self.actors.clone();
        lanes.sort_by_cached_key(|id| place(*id));
        let lane = |id: Option<NodeId>| {
            let at = lanes.iter().position(|a| Some(*a) == id);
            at.map_or(0, |at| 2 * at as i64)
        };
        let mut before: Vec<Slot> = Vec::new();
        let (mut start, mut latest) = (0.0_f64, 0.0_f64);
        let mut frame = None;
        for item in &self.items {
            if frame != Some(item.frame) {
                start = start.max(latest + 1.0);
            }
            frame = Some(item.frame);
            let mut ends = None;
            let across = match item.what {
                What::Message(e) => {
                    let mut both = between(g, data, self.id, e).map(lane);
                    if item.flip {
                        both.reverse();
                    }
                    let [a, b] = both;
                    if a != b {
                        ends = Some(both);
                        [a.min(b) + 1, a.max(b) - 1]
                    } else if item.wait {
                        [a - 1, a + 1]
                    } else {
                        [a + 1; 2]
                    }
                }
                What::Object(o) => match actor(g, data, self.id, o) {
                    Some(a) => [lane(Some(a)) - 1, lane(Some(a)) + 1],
                    None => [i64::MIN, i64::MAX],
                },
            };
            let slot = Slot {
                time: [start, start + item.height],
                across,
                ends,
            };
            for old in &before {
                if let Some(why) = slot.clash(old) {
                    return Err(blame(item.what, why));
                }
            }
            let end = slot.time[1];
            latest = latest.max(end);
            start = match item.told {
                true => end + self.gap(g, data, item),
                false => latest + 1.0,
            };
            before.retain(|b| b.time[1] >= start);
            before.push(slot);
        }
        Ok(())
    }

    fn gap(&self, g: &Graph, data: &SequenceV2, item: &Item) -> f64 {
        match item.what {
            _ if item.back < 0.0 => Some(item.back),
            What::Message(e) => data.edges.get(&e).and_then(|m| m.vertical_gap),
            What::Object(o) => g.grid_spacing(o).vertical_gap,
        }
        .unwrap_or(0.0)
    }

    fn titles(&self, g: &Graph, data: &SequenceV2, r: &mut LayoutResult) {
        for id in &self.groups {
            let on = data.nodes.get(id).and_then(|n| n.label_position);
            if on == Some(LabelPosition::BorderTopCenter)
                && let Some(b) = r.boxes.get_mut(id)
                && let Some(label) = g.node(*id).and_then(|n| n.label_size)
            {
                let by = (label.height / 2.0).floor();
                b.origin.y += by;
                b.size.height -= by;
            }
        }
        for id in &self.branches {
            let Some(own) = parent(g, *id).and_then(|p| r.boxes.get(&p)).copied() else {
                continue;
            };
            let first = self.actors.iter().filter_map(|a| r.boxes.get(a));
            let first = first.map(|b| b.center().x).filter(|x| *x > own.origin.x);
            let first = first.fold(f64::MAX, f64::min);
            if let Some(b) = r.boxes.get_mut(id)
                && let Some(label) = g.node(*id).and_then(|n| n.label_size)
                && first < own.origin.x + own.size.width
            {
                b.origin.x = first.floor() + BRANCH_AT[0];
                b.origin.y += BRANCH_AT[1];
                b.size = Size {
                    width: label.width + BRANCH_ROOM,
                    height: label.height + BRANCH_ROOM,
                };
            }
        }
    }

    fn numbers(
        &self,
        g: &Graph,
        data: &SequenceV2,
        waits: &HashSet<EdgeId>,
        numbered: &dyn Fn(NodeId) -> bool,
    ) -> Vec<(EdgeId, String)> {
        let mut count: HashMap<Option<NodeId>, i32> = HashMap::new();
        let mut first: HashMap<NodeId, (i32, usize)> = HashMap::new();
        let mut suffix: HashMap<NodeId, String> = HashMap::new();
        let mut out = Vec::new();
        for item in &self.items {
            let What::Message(id) = item.what else {
                continue;
            };
            if waits.contains(&id) {
                continue;
            }
            let up = std::iter::successors(item.frame, |p| parent(g, *p));
            let mut path: Vec<(NodeId, NodeId)> = up
                .take_while(|n| *n != self.id)
                .filter(|n| is_branch(g, data, *n))
                .filter_map(|n| Some((n, parent(g, n).filter(|p| numbered(*p))?)))
                .collect();
            path.reverse();
            let mut open = vec![None];
            for (branch, group) in path {
                let at = open.last().copied().flatten();
                let before = count.get(&at).copied().unwrap_or(0);
                let (start, seen) = first.entry(group).or_insert((before, 0));
                if let Entry::Vacant(new) = count.entry(Some(branch)) {
                    new.insert(*start);
                    let above = at.and_then(|b| suffix.get(&b)).cloned().unwrap_or_default();
                    suffix.insert(branch, above + &letters(*seen));
                    *seen += 1;
                }
                open.push(Some(branch));
            }
            let at = open.last().copied().flatten();
            let n = count.get(&at).copied().unwrap_or(0) + 1;
            for c in &open {
                let old = count.entry(*c).or_default();
                *old = n.max(*old);
            }
            let end = at.and_then(|b| suffix.get(&b)).map_or("", String::as_str);
            out.push((id, format!("{n}{end}")));
        }
        out
    }

    fn part_captions(&self, g: &Graph, data: &SequenceV2, r: &mut LayoutResult) {
        let messages = || {
            self.items.iter().filter_map(|i| match i.what {
                What::Message(id) => Some(id),
                What::Object(_) => None,
            })
        };
        let lines: Vec<(EdgeId, Line)> = messages()
            .flat_map(|e| {
                pieces_of(r, [&e].into_iter())
                    .into_iter()
                    .map(move |l| (e, l))
            })
            .collect();
        let mut captions: Vec<Rect> = Vec::new();
        for id in messages() {
            let own = lines.iter().filter(|l| l.0 == id);
            let flat = own.clone().count() == 1 && own.clone().all(|l| l.1[0].y == l.1[1].y);
            let free = data.edges.get(&id).is_none_or(|m| m.label_near.is_none());
            let others = || lines.iter().filter(|l| l.0 != id);
            let clear = |r: &Rect| {
                let r = grown(*r, CAPTION_ROOM);
                !captions.iter().any(|c| c.overlaps(r))
                    && !others().any(|l| hits(l.1[0], l.1[1], &r))
            };
            if flat && free && label_at(g, r, id).is_some_and(|c| !clear(&c)) {
                let below = match r.edge_labels.get(&id).map(|l| l.position) {
                    Some(LabelPosition::OutsideTopCenter) => LabelPosition::OutsideBottomCenter,
                    _ => LabelPosition::OutsideTopCenter,
                };
                for to in [below, LabelPosition::InsideMiddleCenter] {
                    if let Some(l) = r.edge_labels.get_mut(&id) {
                        l.position = to;
                    }
                    if label_at(g, r, id).is_some_and(|c| clear(&c)) {
                        break;
                    }
                }
            }
            captions.extend(label_at(g, r, id));
        }
    }

    fn at(r: &LayoutResult, what: What) -> [f64; 2] {
        match what {
            What::Message(id) => match r.routes.get(&id).map(Vec::as_slice) {
                Some([a, .., b]) => [a.y, b.y],
                _ => [0.0; 2],
            },
            What::Object(id) => [r.boxes.get(&id).map_or(0.0, |b| b.origin.y); 2],
        }
    }

    fn rows(&self, g: &Graph, data: &SequenceV2, r: &LayoutResult) -> Vec<Row> {
        let room = |what: What| -> [f64; 2] {
            let What::Message(id) = what else {
                return [0.0; 2];
            };
            let own = |lives: &HashMap<NodeId, EdgeId>| {
                lives.iter().find(|(_, e)| **e == id).map(|(a, _)| *a)
            };
            let half = match (own(&self.born), own(&self.gone)) {
                (Some(a), _) => r.boxes.get(&a).map_or(0.0, |b| b.size.height / 2.0),
                (None, Some(_)) => CROSS / 2.0 + CROSS_ROOM,
                _ => return [0.0; 2],
            };
            label_room(g, data, id).map(|have| (half - have).max(0.0))
        };
        let mut out: Vec<Row> = Vec::with_capacity(self.items.len());
        let (mut shift, mut latest) = (0.0, f64::MIN);
        for item in &self.items {
            let old = Self::at(r, item.what);
            let room = room(item.what);
            let start = old[0] + shift + room[0];
            let own = if item.wait { 0.0 } else { old[1] - old[0] };
            let end = start + own + item.height;
            latest = end.max(latest);
            out.push(Row {
                old,
                new: [start, end],
                room,
            });
            let from = if item.told { end + item.back } else { latest };
            shift = from + room[1] - old[1];
        }
        out
    }

    fn lowest(
        &self,
        (g, data): (&Graph, &SequenceV2),
        boxes: &BTreeMap<NodeId, Rect>,
        ends: impl Iterator<Item = f64>,
    ) -> f64 {
        let lives = |id: &&NodeId| {
            let own = parent(g, **id);
            let of = |l: &HashMap<NodeId, EdgeId>| {
                let e = own.and_then(|a| l.get(&a));
                e.is_some_and(|e| {
                    [false, true]
                        .map(|k| endpoint(g, *e, k))
                        .contains(&Some(**id))
                })
            };
            !of(&self.born) && !of(&self.gone)
        };
        let objects = self.items.iter().filter_map(|i| match &i.what {
            What::Object(id) => Some(id),
            What::Message(_) => None,
        });
        let all = self.spans.iter().filter(lives).chain(&self.groups);
        let all = all.chain(&self.actors).chain(objects);
        let low = all.filter_map(|id| boxes.get(id)).map(bottom);
        let rows = self.items.iter().zip(ends).map(|(i, y)| match i.what {
            What::Message(id) => y + label_room(g, data, id)[1],
            What::Object(_) => y,
        });
        low.chain(rows).fold(f64::MIN, f64::max)
    }

    fn retime(&self, g: &Graph, data: &SequenceV2, r: &mut LayoutResult) -> f64 {
        let rows = self.rows(g, data, r);
        let old = r.boxes.clone();
        let both = || self.items.iter().zip(&rows);
        let moved: HashMap<NodeId, f64> = both()
            .filter_map(|(i, row)| match i.what {
                What::Object(id) => Some((id, row.new[0] - row.old[0])),
                What::Message(_) => None,
            })
            .collect();
        for (item, row) in both() {
            match item.what {
                What::Message(id) => {
                    let Some(route) = r.routes.get_mut(&id) else {
                        continue;
                    };
                    let n = route.len();
                    let [from, to] = between(g, data, self.id, id);
                    if item.wait && from == to && n > 1 {
                        let half = wait_width(g, id) / 2.0;
                        let (x, y) = (route[0].x, row.new[0]);
                        *route = [x - half, x + half].map(|x| Point { x, y }).to_vec();
                        continue;
                    }
                    for (i, p) in route.iter_mut().enumerate() {
                        let end = item.end(2 * i >= n);
                        p.y += row.new[end] - row.old[end];
                    }
                }
                What::Object(id) => {
                    if let Some(b) = r.boxes.get_mut(&id) {
                        b.origin.y += moved[&id];
                    }
                }
            }
        }
        for id in self.spans.iter().filter(|id| !moved.contains_key(id)) {
            let Some(b) = old.get(id) else { continue };
            let mut ends = Vec::new();
            for (item, row) in both() {
                if let What::Message(e) = item.what {
                    for second in [false, true] {
                        if endpoint(g, e, second).is_some_and(|n| within(g, n, *id)) {
                            let end = item.end(second);
                            ends.push([row.old[end], row.new[end]]);
                        }
                    }
                }
            }
            for (child, n) in g.nodes() {
                if n.parent == Some(*id)
                    && let (Some(a), Some(b)) = (old.get(&child), r.boxes.get(&child))
                {
                    ends.push([a.origin.y, b.origin.y]);
                    ends.push([bottom(a), bottom(b)]);
                }
            }
            let own = data.nodes.get(id).and_then(|n| n.height);
            let new = stretched(b, &ends, own.unwrap_or(0.0).max(LEAST_SPAN));
            r.boxes.insert(*id, new);
        }
        let inside =
            |id: NodeId| both().filter(move |(i, _)| i.frame.is_some_and(|f| within(g, f, id)));
        for id in self.groups.iter().filter(|id| !moved.contains_key(id)) {
            let Some(b) = old.get(id) else { continue };
            let mut ends = Vec::new();
            for (_, row) in inside(*id) {
                ends.push([row.old[0], row.new[0] - row.room[0]]);
                ends.push([row.old[1], row.new[1] + row.room[1]]);
            }
            for other in self
                .groups
                .iter()
                .filter(|o| *o != id && within(g, **o, *id))
            {
                if let (Some(a), Some(b)) = (old.get(other), r.boxes.get(other)) {
                    ends.push([a.origin.y, b.origin.y]);
                    ends.push([bottom(a), bottom(b)]);
                }
            }
            r.boxes.insert(*id, stretched(b, &ends, 0.0));
        }
        for id in self.branches.iter().filter(|id| !moved.contains_key(id)) {
            if let Some((_, row)) = inside(*id).next()
                && let Some(b) = r.boxes.get_mut(id)
            {
                b.origin.y += row.new[0] - row.room[0] - row.old[0];
            }
        }
        let arrival = |id: EdgeId| {
            let row = both().find(|(i, _)| i.what == What::Message(id));
            row.map_or(0.0, |(_, row)| row.new[1])
        };
        for (a, id) in &self.born {
            if let Some(b) = r.boxes.get_mut(a) {
                b.origin.y = arrival(*id) - b.size.height / 2.0;
            }
        }
        for (lives, half) in [(&self.born, None), (&self.gone, Some(CROSS / 2.0))] {
            for (a, id) in lives {
                if let Some(b) = r.boxes.get(a)
                    && let Some([first, .., last]) = r.routes.get_mut(id).map(Vec::as_mut_slice)
                {
                    let (from, to) = match g.edge_arrows(*id).source {
                        true => (last, first),
                        false => (first, last),
                    };
                    let half = half.unwrap_or(b.size.width / 2.0);
                    let x = b.origin.x + b.size.width / 2.0;
                    to.x = if from.x < x { x - half } else { x + half };
                }
            }
        }
        let was = self.lowest((g, data), &old, rows.iter().map(|r| r.old[1]));
        let now = self.lowest((g, data), &r.boxes, rows.iter().map(|r| r.new[1]));
        let by = match self.id {
            NodeId::ROOT => now - was,
            _ => (now - was).max(0.0),
        };
        self.redraw(g, data, r, (&old, &moved, by), &arrival);
        for id in &self.outer {
            if let Some(b) = r.boxes.get_mut(id) {
                b.size.height += by;
            }
        }
        if let Some(b) = r.boxes.get_mut(&self.id) {
            b.size.height += by;
        } else if let Some(root) = &mut r.synthetic_root {
            root.size.height += by;
        }
        by
    }

    fn redraw(
        &self,
        g: &Graph,
        data: &SequenceV2,
        r: &mut LayoutResult,
        (old, moved, by): (&BTreeMap<NodeId, Rect>, &HashMap<NodeId, f64>, f64),
        arrival: &dyn Fn(EdgeId) -> f64,
    ) {
        let Some(shown) = r.sequence_v2.get_mut(&self.id) else {
            return;
        };
        let place = |a: NodeId| Some((*old.get(&a)?, *r.boxes.get(&a)?));
        let mut events: Vec<(NodeId, Rect, f64)> = Vec::new();
        for (id, by) in moved {
            if let (Some(a), Some(b)) = (actor(g, data, self.id, *id), old.get(id))
                && !self.spans.contains(id)
            {
                events.push((a, *b, *by));
            }
        }
        for p in &mut shown.repeats {
            let Some((was, now)) = place(p.actor) else {
                continue;
            };
            let mut b = p.rect;
            b.origin.x += was.origin.x;
            b.origin.y += was.origin.y;
            let mid = b.origin.y + b.size.height / 2.0;
            let own = moved.iter().find(|(id, _)| {
                let same = g.node(**id).is_some_and(|n| n.external_id == p.id);
                let holds = |b: &Rect| b.origin.y <= mid && mid <= bottom(b);
                let mark = kind(data, **id) == "sequence-diagram-checkpoint";
                same || (mark && p.generated && old.get(id).is_some_and(holds))
            });
            let shift = own.map_or(by, |(_, by)| *by);
            events.push((p.actor, b, shift));
            p.rect.origin.y = b.origin.y + shift - now.origin.y;
        }
        shown.repeats.retain(|p| {
            let Some((_, now)) = place(p.actor) else {
                return true;
            };
            let top = now.origin.y + p.rect.origin.y;
            let gone = self.gone.get(&p.actor).map(|e| arrival(*e));
            let alive = gone.is_none_or(|y| top < y);
            alive && (!self.born.contains_key(&p.actor) || top > now.origin.y)
        });
        shown.lines.retain_mut(|line| {
            let Some((was, now)) = place(line.source).filter(|_| line.target.is_none()) else {
                return true;
            };
            let [from, to] = &mut line.route[..] else {
                return true;
            };
            let x = was.origin.x + from.x;
            let across = |b: &Rect| b.origin.x <= x && x <= b.origin.x + b.size.width;
            let (top, end) = (was.origin.y + from.y, was.origin.y + to.y);
            let own = || {
                let own = events.iter().filter(|(a, ..)| *a == line.source);
                own.filter(|(_, b, _)| across(b))
            };
            let above = own()
                .filter(|(_, b, _)| bottom(b) <= top + 0.5)
                .max_by(|a, b| bottom(&a.1).total_cmp(&bottom(&b.1)));
            let below = own()
                .filter(|(_, b, _)| b.origin.y >= end - 0.5)
                .min_by(|a, b| a.1.origin.y.total_cmp(&b.1.origin.y));
            let head = now.origin.y - was.origin.y;
            let mut top = top + above.map_or(head, |e| e.2);
            let mut end = end + below.map_or(by, |e| e.2);
            if self.born.contains_key(&line.source) {
                top = top.max(bottom(&now));
            }
            if let Some(e) = self.gone.get(&line.source) {
                end = end.min(arrival(*e));
            }
            (from.y, to.y) = (top - now.origin.y, end - now.origin.y);
            end > top
        });
        for (a, id) in &self.gone {
            let Some((_, now)) = place(*a) else { continue };
            let lines = shown.lines.iter().filter(|l| l.source == *a);
            let next = lines.clone().map(|l| l.index + 1).max().unwrap_or(0);
            let name = lines.clone().next().map(|l| l.lifeline_id.clone());
            let mid = [now.size.width / 2.0, arrival(*id) - now.origin.y];
            let half = (CROSS - f64::from(CROSS_WIDTH)) / 2.0;
            for (i, [x, y]) in [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]]
                .into_iter()
                .enumerate()
            {
                let point = |far: f64| Point {
                    x: mid[0] + far * x * half,
                    y: mid[1] + far * y * half,
                };
                shown.lines.push(SequenceV2Line {
                    source: *a,
                    target: None,
                    lifeline_id: name.clone().unwrap_or_default(),
                    index: next + i,
                    route: vec![point(0.0), point(1.0)],
                    z: CROSS_LAYER,
                    stroke: Some(CROSS_STROKE.to_owned()),
                    stroke_width: Some(CROSS_WIDTH),
                    stroke_dash: Some("0".to_owned()),
                });
            }
        }
    }

    fn carry(&self, g: &Graph, inner: &LayoutResult, out: &mut LayoutResult) {
        let (Some(a), Some(b)) = (inner.boxes.get(&self.id), out.boxes.get(&self.id)) else {
            return;
        };
        let by = [b.origin.x - a.origin.x, b.origin.y - a.origin.y];
        let add = |p: &Point| Point {
            x: p.x + by[0],
            y: p.y + by[1],
        };
        let own = |id: NodeId| id != self.id && within(g, id, self.id);
        for (id, b) in inner.boxes.iter().filter(|(id, _)| own(**id)) {
            let origin = add(&b.origin);
            out.boxes.insert(*id, Rect { origin, ..*b });
        }
        let edges = g.edges().filter(|(_, e)| own(e.source) && own(e.target));
        for id in edges.map(|e| e.0) {
            if let Some(route) = inner.routes.get(&id) {
                out.routes.insert(id, route.iter().map(add).collect());
            }
            if let Some(l) = inner.edge_labels.get(&id) {
                out.edge_labels.insert(id, l.clone());
            }
        }
        if let Some(shown) = inner.sequence_v2.get(&self.id) {
            out.sequence_v2.insert(self.id, shown.clone());
        }
    }
}
