use super::d2_arrange::{self, Fits};
use super::d2_ends::Ends;
use super::d2_ink;
use super::d2_render::{Measurer, Origin, origin};
use super::d2_round;
use super::d2_route::boxed;
use super::d2_sequence::Sequence;
use super::d2_sizes::fitted;
use super::d2_tags::{self, At, Tag, carry};
use d2_rs_core::ir::NodeId as Ir;
use d2_rs_core::{
    CancellationToken, EdgeId, Graph, LabelPosition, LayoutResult, NodeId, Point, Rect, Size,
};
use d2_rs_language::compiler::{self, Compiler, GraphMeasurer};
use d2_rs_render::RenderOptions;
use iron_sheets_app_core::d2::Arrange;
use iron_sheets_app_core::d2::newer::{self, Newer};
use iron_sheets_app_core::i18n::tr;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

const LEAF_RADIUS: i64 = 6;
const BOX_RADIUS: i64 = 10;
const BEND_RADIUS: f64 = 8.0;
const LEAF_STROKE: f64 = 1.5;
const BOX_STROKE: f64 = 1.0;
const BOX_OPACITY: f64 = 0.3;
const WASH_OPACITY: f64 = 0.86;
const FRAME: &str = "edge-group";
const FRAME_RADIUS: i64 = 8;
const TEAM_RADIUS: i64 = 12;
const SPAN_RADIUS: i64 = 2;
const LIFELINE: (f64, f64) = (5.0, 0.7);
const DIVIDER: (f64, f64) = (4.0, 0.65);
const LABEL_FONT: u32 = 13;
const MESSAGE_FONT: u32 = 18;
pub const PILL_PAD: [f64; 2] = [7.0, 2.0];
pub const PILL_GAP: f64 = 5.0;
pub const ARROW_ROOM: f64 = 2.0;
const LABEL_INSET: f64 = 5.0;

pub struct Source<'a> {
    pub compiler: &'a Compiler,
    pub board: Ir,
    pub newer: &'a Newer,
    pub nested: bool,
    pub caps: bool,
    pub words: bool,
    pub cancel: &'a CancellationToken,
}

impl Source<'_> {
    pub fn text(&self, node: Ir, path: &str) -> Option<String> {
        self.newer.text(self.compiler, self.board, node, path)
    }

    pub fn number(&self, node: Ir, path: &str) -> Option<f64> {
        self.text(node, path)?.trim().parse().ok()
    }

    fn yes(&self, node: Ir, path: &str) -> Option<bool> {
        self.text(node, path)?.trim().parse().ok()
    }

    fn ink(&self, node: Ir) -> Result<Option<String>, String> {
        let found = self.text(node, newer::COLOUR);
        let known = |c: &String| Theme::new(0, &NO_OVERRIDES).rgba(c).is_some();
        match found.as_ref().filter(|c| !known(c)) {
            Some(c) => {
                let why = tr("style.fill-pattern.color: {color} is not a colour");
                Err(self.blame(node, &why.replace("{color}", c)))
            }
            None => Ok(found),
        }
    }

    pub fn origin(&self, node: Ir) -> Option<Origin> {
        origin(&newer::range(self.compiler, node)?)
    }

    pub fn blame_at(&self, node: Ir, path: &str, why: &str) -> String {
        let key = newer::field(self.compiler, node, path);
        self.blame(key.unwrap_or(node), why)
    }

    pub fn blame(&self, node: Ir, why: &str) -> String {
        match self.origin(node) {
            Some(o) => format!("{}:{}: {why}", o.line + 1, o.span.start + 1),
            None => why.to_owned(),
        }
    }
}

#[derive(Default)]
struct ShapeLook {
    ink: Option<String>,
    width: Option<f64>,
    stroke: bool,
    radius: bool,
    opacity: bool,
    container: bool,
    old: bool,
    fill: bool,
    color: bool,
    plate: Option<&'static str>,
    shown: Option<String>,
}

pub struct Pill {
    pub text: String,
    pub size: Size,
    font: u32,
    bold: bool,
    italic: bool,
    underline: bool,
    mono: bool,
    color: Option<String>,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub width: Option<f64>,
    pub radius: Option<i64>,
    pub opacity: f64,
}

impl Pill {
    pub fn read(
        s: &Source<'_>,
        node: Ir,
        part: &str,
        text: String,
        font: u32,
        (measurer, mono): (&Measurer, bool),
    ) -> Self {
        let at = |p: &str| format!("{part}style.{p}");
        let get = |p: &str| s.text(node, &at(p));
        let yes = |p: &str| s.yes(node, &at(p)).unwrap_or(false);
        let text = match get("text-transform").as_deref() {
            Some("uppercase") => text.to_uppercase(),
            Some("lowercase") => text.to_lowercase(),
            _ => text,
        };
        let font = s.number(node, &at("font-size")).map_or(font, |f| f as u32);
        let mono = get("font").map_or(mono, |f| f.eq_ignore_ascii_case("mono"));
        let (bold, italic) = (yes("bold"), yes("italic"));
        Self {
            size: measured(measurer, mono, &text, (font, bold, italic)),
            text,
            font,
            bold,
            italic,
            underline: yes("underline"),
            mono,
            color: get("font-color"),
            fill: get("fill"),
            stroke: get("stroke"),
            width: s.number(node, &at("stroke-width")),
            radius: s.number(node, &at("border-radius")).map(|r| r as i64),
            opacity: s.number(node, &at("opacity")).unwrap_or(1.0),
        }
    }

    pub fn tag<'a>(&'a self, base: Tag<'a>) -> Tag<'a> {
        Tag {
            text: &self.text,
            text_size: self.size,
            font: self.font,
            mono: self.mono,
            color: self.color.clone().unwrap_or_else(|| "N1".into()),
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            ..base
        }
    }
}

#[derive(Default)]
struct EdgeLook {
    width: Option<f64>,
    radius: bool,
    message: bool,
    pills: [Option<Pill>; 2],
}

pub struct Look {
    ink: Option<String>,
    shapes: HashMap<String, ShapeLook>,
    edges: HashMap<EdgeId, EdgeLook>,
    fits: Fits,
    sequence: Sequence,
    ends: Ends,
}

impl Look {
    pub fn new(
        s: &Source<'_>,
        graph: &mut Graph,
        labels: &mut BTreeMap<NodeId, String>,
        measurer: &Measurer,
        mono: bool,
    ) -> Result<Self, String> {
        if let Some(e) = s.newer.wrong.first() {
            return Err(e.message.clone());
        }
        let ir = newer::shapes(s.compiler, s.board);
        let parents: HashSet<NodeId> = graph.nodes.iter().filter_map(|n| n.parent).collect();
        let ids: Vec<NodeId> = (0..graph.nodes.len() as u32).map(NodeId).collect();
        let mut shapes = HashMap::new();
        let mut fits = Fits::new();
        for id in ids {
            let sequence = in_sequence(graph, id);
            let old =
                sequence && !graph.is_sequence_diagram(id) && graph.sequence_v2_owner(id).is_none();
            let container = parents.contains(&id);
            let plate = plate(graph, id);
            let n = &mut graph.nodes[id.0 as usize];
            let field = ir.get(&n.external_id).copied();
            let get = |p: &str| field.and_then(|f| s.text(f, p));
            let fit = ["width", "height"].map(|side| get(side).as_deref() == Some(newer::FIT));
            if fit != [false; 2] {
                fits.insert(id, fit);
            }
            let given = [(0, "width"), (1, "height")]
                .map(|(i, side)| get(side).filter(|_| !fit[i])?.trim().parse().ok());
            let named = labels.get(&id).is_some_and(|l| !l.trim().is_empty());
            let extra = [
                get("icon").is_some(),
                get("link").is_some() && get("tooltip").is_some(),
            ];
            if (old || !container && !sequence)
                && named
                && let Some(size) = fitted(n.shape, n.label_size.unwrap_or_default(), given, extra)
            {
                n.size = size;
                n.declared_size = n.declared_size.map(|_| size);
            }
            let look = ShapeLook {
                ink: field.map(|f| s.ink(f)).transpose()?.flatten(),
                width: get("style.stroke-width").and_then(|t| t.parse().ok()),
                stroke: get("style.stroke").is_some(),
                radius: get("style.border-radius").is_some(),
                opacity: get("style.opacity").is_some(),
                container,
                old,
                fill: get("style.fill").is_some(),
                color: get("style.font-color").is_some(),
                plate,
                shown: get(newer::SHOWN),
            };
            let name = n.external_id.clone();
            let width = look.width.unwrap_or(match container {
                true => BOX_STROKE,
                false => LEAF_STROKE,
            });
            if !sequence {
                let whole = width.ceil();
                graph.set_node_shape_stroke(id, whole as i64, width - whole);
            }
            let titled = named && plate.is_some() && !look.fill && get("label.near").is_none();
            let data = graph.sequence_v2.as_mut();
            if let Some(n) = data.and_then(|d| d.nodes.get_mut(&id)).filter(|_| titled)
                && n.shape == FRAME
            {
                n.label_position = Some(LabelPosition::BorderTopCenter);
            }
            shapes.insert(name, look);
        }
        let origins = compiler::graph_edge_origins(s.compiler, s.board);
        let all: Vec<EdgeId> = graph.edges().map(|e| e.0).collect();
        let origins: HashMap<EdgeId, Ir> =
            all.into_iter().zip(origins.iter().map(|o| o.0)).collect();
        let edges = origins
            .iter()
            .map(|(id, ir)| (*id, edge_look(s, graph, *id, *ir, measurer, mono)))
            .collect();
        let measure = |g: &Graph, id: EdgeId, text: &str| {
            let style = g.edge_style(id);
            let mono = style.font.as_deref().map_or(mono, |f| f == "mono");
            let italic = style.italic.as_deref() == Some("true");
            let (font, bold) = (g.edge_font_size(id), g.edge_label_bold(id));
            measured(measurer, mono, text, (font, bold, italic))
        };
        let sequence = Sequence::new(s, graph, &ir, &origins, &measure)?;
        let mut ends = Ends::new(s, graph, &ir, &origins, (measurer, mono));
        if s.words {
            ends.list(graph, labels);
        }
        Ok(Self {
            ink: s.ink(s.board)?,
            shapes,
            edges,
            fits,
            sequence,
            ends,
        })
    }

    pub fn lay_out(
        look: Option<&mut Self>,
        graph: &mut Graph,
        arranged: &[Arrange],
        cancel: &CancellationToken,
        run: &dyn Fn(&Graph) -> Result<LayoutResult, String>,
    ) -> Result<LayoutResult, String> {
        let Some(l) = look else {
            return d2_arrange::lay_out(graph, arranged, &Fits::new(), cancel, run);
        };
        let run = |g: &Graph| {
            let mut r = l.sequence.lay_out(g, run)?;
            l.ends.widen(g, &mut r);
            Ok(r)
        };
        let mut r = d2_arrange::lay_out(graph, arranged, &l.fits, cancel, run)?;
        l.tie(graph, &mut r)?;
        Ok(r)
    }

    pub fn tie(&mut self, graph: &mut Graph, r: &mut LayoutResult) -> Result<(), String> {
        self.ends.tie(graph, r)
    }

    pub fn host(&self, e: EdgeId, end: usize) -> Option<EdgeId> {
        self.ends.host(e, end)
    }

    pub fn rank(&self, e: EdgeId) -> usize {
        self.ends.rank(e)
    }

    pub fn origins(&self) -> impl Iterator<Item = (String, Origin)> + '_ {
        self.ends.origins()
    }

    pub fn plain(&self) -> bool {
        self.fits.is_empty() && self.sequence.still() && self.ends.is_empty()
    }

    pub fn dress(
        &self,
        json: Vec<u8>,
        graph: &Graph,
        result: &LayoutResult,
        options: &RenderOptions,
        (still, sketch): (bool, bool),
    ) -> Result<Vec<u8>, String> {
        let mut v: Value = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
        let theme = Theme::new(options.theme_id.unwrap_or(0), &options.theme_overrides);
        let repeats: HashMap<&str, NodeId> = result
            .sequence_v2
            .values()
            .flat_map(|s| s.repeats.iter().map(|p| (p.id.as_str(), p.actor)))
            .collect();
        for shape in v["shapes"].as_array_mut().into_iter().flatten() {
            d2_tags::take(shape);
            let look = shape["id"].as_str().and_then(|id| {
                let own = || self.shapes.get(&graph.node(*repeats.get(id)?)?.external_id);
                self.shapes.get(id).or_else(own)
            });
            if let Some(look) = look {
                look.dress(shape, &theme);
            }
            d2_round::hold(shape, !still && !sketch);
        }
        theme.tint(&mut v["root"], self.ink.as_deref());
        if let Some(legend) = v.get_mut("legend").filter(|l| l.is_object()) {
            dress_legend(legend, &theme);
        }
        let drawn = graph
            .edges()
            .map(|e| e.0)
            .filter(|id| !result.removed_edges.contains(id));
        let edges = v["connections"].as_array_mut().into_iter().flatten();
        for (c, id) in edges.zip(drawn) {
            d2_tags::take(c);
            if let Some(look) = self.edges.get(&id) {
                look.dress(c, &theme);
                look.pills(c, &theme);
            }
            let wide = self.edges.get(&id).is_some_and(|l| l.width.is_some());
            self.sequence.dress(id, c, &theme, wide);
            self.ends.junctions(id, c);
        }
        for c in v["connections"].as_array_mut().into_iter().flatten() {
            dress_line(c);
        }
        for (owner, at, shape) in self.ends.markers(&v, graph, result) {
            let all = v["shapes"].as_array_mut().into_iter().flatten();
            if let Some(owner) = all.into_iter().find(|s| s["id"] == owner) {
                carry(owner, at, shape);
            }
        }
        if let Some(shapes) = v["shapes"].as_array_mut() {
            let hidden = &self.sequence.hidden;
            shapes.retain(|s| s["id"].as_str().is_none_or(|id| !hidden.contains_key(id)));
        }
        if still {
            d2_tags::hang(&mut v, false);
        }
        serde_json::to_vec(&v).map_err(|e| e.to_string())
    }
}

fn in_sequence(graph: &Graph, id: NodeId) -> bool {
    let mut at = Some(id);
    while let Some(id) = at {
        if graph.is_sequence_diagram(id) {
            return true;
        }
        at = graph.node(id).and_then(|n| n.parent);
    }
    graph.root_sequence_diagram
}

fn plate(graph: &Graph, id: NodeId) -> Option<&'static str> {
    let data = graph.sequence_v2.as_ref()?;
    let is_frame = |id: &NodeId| data.nodes.get(id).is_some_and(|n| n.shape == FRAME);
    let above = std::iter::successors(graph.node(id)?.parent, |p| graph.node(*p)?.parent);
    let above = above.filter(is_frame).count();
    let own = is_frame(&id);
    let depth = if own { above } else { above.checked_sub(1)? };
    Some(if depth % 2 == 0 { "B6" } else { "N5" })
}

fn dress_line(c: &mut Value) {
    let (dash, opacity) = match c["sequenceRole"].as_str() {
        Some("lifeline") if c["stroke"] != "B1" => LIFELINE,
        Some("divider") => DIVIDER,
        _ => return,
    };
    stroke(c, 1.0);
    c["strokeDash"] = json!(dash);
    c["opacity"] = json!(opacity);
}

fn measured(
    measurer: &Measurer,
    mono: bool,
    text: &str,
    (font, bold, italic): (u32, bool, bool),
) -> Size {
    if mono {
        measurer.measure_mono_styled_label_at_size(text, font, bold, italic)
    } else {
        measurer.measure_styled_label_at_size(text, font, bold, italic)
    }
}

fn edge_look(
    s: &Source<'_>,
    graph: &mut Graph,
    id: EdgeId,
    ir: Ir,
    measurer: &Measurer,
    mono: bool,
) -> EdgeLook {
    let mut style = graph.edge_style(id);
    let mono = style.font.as_deref().map_or(mono, |f| f == "mono");
    let message = graph
        .edge(id)
        .is_some_and(|e| graph.sequence_v2_owner(e.source).is_some());
    if !message && style.language.as_deref().unwrap_or_default().is_empty() {
        if s.text(ir, "style.font-size").is_none() {
            graph.set_edge_font_size(id, LABEL_FONT);
        }
        let italic = s.yes(ir, "style.italic").unwrap_or(false);
        style.italic = Some(italic.to_string());
        style.font_color.get_or_insert_with(|| "N2".into());
        graph.set_edge_style(id, style);
        let (font, bold) = (graph.edge_font_size(id), graph.edge_label_bold(id));
        if let Some(l) = graph.edge_label_mut(id) {
            l.size = measured(measurer, mono, &l.text, (font, bold, italic));
        }
    }
    let font = if message { MESSAGE_FONT } else { LABEL_FONT };
    let pill = |end: &str, label: Option<&d2_rs_core::ArrowheadLabel>| {
        let text = label.filter(|_| !s.words).map(|l| l.text.clone())?;
        let fonts = (measurer, mono);
        Some(Pill::read(s, ir, end, text, font, fonts))
    };
    let ends = graph.edge_arrowhead_labels(id);
    EdgeLook {
        width: s.number(ir, "style.stroke-width"),
        radius: s.text(ir, "style.border-radius").is_some(),
        message,
        pills: [
            pill("source-arrowhead.", ends.source.as_ref()),
            pill("target-arrowhead.", ends.target.as_ref()),
        ],
    }
}

pub fn add_class(v: &mut Value, class: String) {
    match v["classes"].as_array_mut() {
        Some(all) => all.push(class.into()),
        None => v["classes"] = json!([class]),
    }
}

pub fn stroke(v: &mut Value, width: f64) {
    let whole = width.ceil();
    v["strokeWidth"] = json!(whole as i64);
    v["strokeWidthOffset"] = json!(width - whole);
}

impl ShapeLook {
    fn dress(&self, v: &mut Value, theme: &Theme<'_>) {
        if let Some(shown) = &self.shown {
            v["type"] = json!(shown);
        }
        let kind = v["type"].as_str().unwrap_or_default().to_owned();
        let role = v["sequenceRole"].as_str().unwrap_or_default().to_owned();
        let table = matches!(kind.as_str(), "class" | "sql_table");
        let bare = matches!(kind.as_str(), "text" | "code" | "image");
        let boxed = matches!(kind.as_str(), "rectangle" | "square" | "hierarchy");
        let free = matches!(role.as_str(), "" | "actor" | "repeat");
        let container = self.container && role.is_empty();
        if let Some(w) = self.width.filter(|w| w.fract() != 0.0) {
            stroke(v, w);
        }
        theme.tint(v, self.ink.as_deref());
        if let Some(class) = d2_ink::fit(v) {
            add_class(v, class);
        }
        if self.old || !free {
            self.part(v, &role, theme);
            return;
        }
        if !self.radius && boxed && !theme.rules.no_corner_radius {
            v["borderRadius"] = json!(if container { BOX_RADIUS } else { LEAF_RADIUS });
        }
        if table || bare {
            return;
        }
        let framed = container && kind != "sequence_diagram";
        if self.width.is_none() && v["strokeWidth"] != json!(0) {
            stroke(v, if framed { BOX_STROKE } else { LEAF_STROKE });
        }
        let plain = theme.rules.c4 || theme.rules.no_corner_radius;
        if framed
            && !plain
            && !self.stroke
            && !self.opacity
            && let Some(faded) = theme.faded(v["stroke"].as_str(), BOX_OPACITY)
        {
            v["stroke"] = faded.into();
        }
    }
}

impl ShapeLook {
    fn part(&self, v: &mut Value, role: &str, theme: &Theme<'_>) {
        let (radius, width) = match role {
            "group" if self.plate.is_some() => (FRAME_RADIUS, None),
            "group" => (TEAM_RADIUS, Some(0.0)),
            "span" => (SPAN_RADIUS, None),
            "branch" => {
                if let Some(fill) = self.plate.filter(|_| !self.fill) {
                    v["labelFill"] = json!(fill);
                }
                return;
            }
            _ => return,
        };
        if !self.radius && !theme.rules.no_corner_radius {
            v["borderRadius"] = json!(radius);
        }
        if let Some(w) = width.filter(|_| self.width.is_none()) {
            stroke(v, w);
        }
        if role == "span" && !self.stroke && !theme.rules.c4 {
            v["stroke"] = json!("B1");
        }
        if let Some(fill) = self.plate.filter(|_| role == "group" && !self.fill) {
            if !theme.rules.c4 {
                v["fill"] = json!(fill);
            }
            if v["labelPosition"] == "BORDER_TOP_CENTER" {
                v["labelFill"] = v["fill"].clone();
                if !self.color {
                    v["color"] = json!("B1");
                }
            }
        }
    }
}

fn dress_legend(legend: &mut Value, theme: &Theme<'_>) {
    let ids: Vec<String> = (legend["shapes"].as_array().into_iter().flatten())
        .filter_map(|s| Some(s["id"].as_str()?.to_owned()))
        .collect();
    let old = |v: &Value| v["strokeWidth"] == json!(2);
    for v in legend["shapes"].as_array_mut().into_iter().flatten() {
        let inside = format!("{}.", v["id"].as_str().unwrap_or_default());
        let look = ShapeLook {
            width: v["strokeWidth"].as_f64().filter(|_| !old(v)),
            stroke: !matches!(v["stroke"].as_str(), Some("B1" | "B2")),
            radius: v["borderRadius"].as_i64().is_some_and(|r| r != 0),
            opacity: v["opacity"].as_f64().is_some_and(|o| o < 1.0),
            container: ids.iter().any(|id| id.starts_with(&inside)),
            ..Default::default()
        };
        look.dress(v, theme);
    }
    for v in legend["connections"].as_array_mut().into_iter().flatten() {
        if old(v) {
            stroke(v, LEAF_STROKE);
        }
    }
}

pub struct Theme<'a> {
    palette: Option<d2_rs_core::theme::Palette>,
    over: &'a BTreeMap<String, String>,
    rules: d2_rs_core::theme::SpecialRules,
}

static NO_OVERRIDES: BTreeMap<String, String> = BTreeMap::new();

impl<'a> Theme<'a> {
    fn new(id: i64, over: &'a BTreeMap<String, String>) -> Self {
        let palette = d2_rs_core::theme::palette(id);
        Self {
            rules: palette.map(|p| p.special_rules).unwrap_or_default(),
            palette,
            over,
        }
    }

    fn rgba(&self, name: &str) -> Option<[u8; 4]> {
        let own = self
            .over
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str());
        let found = own.or_else(|| {
            let p = self.palette?;
            let n = p.neutrals;
            Some(match name {
                "N1" => n.n1,
                "N2" => n.n2,
                "N3" => n.n3,
                "N4" => n.n4,
                "N5" => n.n5,
                "N6" => n.n6,
                "N7" => n.n7,
                "B1" => p.b1,
                "B2" => p.b2,
                "B3" => p.b3,
                "B4" => p.b4,
                "B5" => p.b5,
                "B6" => p.b6,
                "AA2" => p.aa2,
                "AA4" => p.aa4,
                "AA5" => p.aa5,
                "AB4" => p.ab4,
                "AB5" => p.ab5,
                _ => name,
            })
        })?;
        d2_rs_math::svg_color::parse_rgba(found)
    }

    fn tint(&self, v: &mut Value, ink: Option<&str>) {
        let Some(ink) = ink.and_then(|c| self.rgba(c)) else {
            return;
        };
        add_class(v, d2_ink::class(ink));
    }

    pub fn faded(&self, color: Option<&str>, opacity: f64) -> Option<String> {
        let [r, g, b, a] = self.rgba(color?)?;
        let a = (f64::from(a) * opacity).round() as u8;
        Some(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))
    }
}

pub fn title(own: Rect, position: &str, size: Size) -> Rect {
    let words: Vec<&str> = position.split('_').collect();
    let across = matches!(words.get(1), Some(&("LEFT" | "RIGHT")));
    let off = |[low, high]: [&str; 2], outside: bool, own: f64, long: f64| {
        let far = if outside && words[0] == "OUTSIDE" {
            (own + long) / 2.0 + LABEL_INSET
        } else {
            (own - long) / 2.0 - LABEL_INSET
        };
        let sign = |w: &str| f64::from(words.contains(&w));
        far * (sign(high) - sign(low))
    };
    let middle = own.center();
    let middle = Point {
        x: middle.x + off(["LEFT", "RIGHT"], across, own.size.width, size.width),
        y: middle.y + off(["TOP", "BOTTOM"], !across, own.size.height, size.height),
    };
    boxed(middle, [size.width, size.height])
}

impl EdgeLook {
    fn dress(&self, c: &mut Value, theme: &Theme<'_>) {
        if let Some(w) = self
            .width
            .or(Some(LEAF_STROKE))
            .filter(|w| w.fract() != 0.0)
        {
            stroke(c, w);
        }
        let own = |k: &str| c[k].as_str().is_some_and(|t| !t.is_empty());
        if !self.message && own("label") && !own("language") && !own("fill") {
            c["fill"] = theme.faded(Some("N7"), WASH_OPACITY).into();
        }
        if !self.radius && !theme.rules.no_corner_radius {
            c["borderRadius"] = json!(BEND_RADIUS);
        }
    }

    fn pills(&self, c: &mut Value, theme: &Theme<'_>) {
        for (end, pill) in self.pills.iter().enumerate() {
            let Some(p) = pill else { continue };
            let none = |t: &Option<String>| t.as_deref() == Some("transparent");
            let width = p.width.unwrap_or(BOX_STROKE);
            let bare = none(&p.fill) && (p.stroke.is_none() || none(&p.stroke) || width <= 0.0);
            let pad = if bare { [0.0; 2] } else { PILL_PAD };
            let size = [p.size.width + 2.0 * pad[0], p.size.height + 2.0 * pad[1]].map(f64::ceil);
            let round = match theme.rules.no_corner_radius {
                true => 0.0,
                false => size[0].min(size[1]) / 2.0,
            };
            let name = ["src", "dst"][end];
            let tag = p.tag(Tag {
                id: format!("{}:{name}-label", c["id"].as_str().unwrap_or_default()),
                size,
                radius: p
                    .radius
                    .map_or(f64::from(p.font), |r| r as f64)
                    .clamp(0.0, round) as i64,
                fill: p.fill.clone().unwrap_or_else(|| "B5".into()),
                stroke: p.stroke.clone().unwrap_or_else(|| "B2".into()),
                width: if bare { 0.0 } else { width },
                opacity: p.opacity,
                ..Tag::new(c)
            });
            carry(c, At::Label(end), tag.shape());
        }
    }
}
