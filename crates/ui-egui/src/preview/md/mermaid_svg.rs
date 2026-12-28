use iron_sheets_app_core::i18n::{fill, tr};
use merman::{
    MermaidEngine, OperationControl, PrepareSourceRequest, RenderError, RenderOutput, RenderTarget,
    Renderer, SourcePresentationConfig, SvgEnvironment, SvgRequest,
    svg::{SvgOutputProfile, SvgPipeline},
};
use resvg::tiny_skia::Color;
use resvg::usvg::{Options, Tree, fontdb::Database};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Node {
    pub id: String,
    pub label: String,
    pub url: Option<String>,
    pub internal: bool,
    pub rect: [f32; 4],
}

pub struct Edge {
    pub from: String,
    pub to: String,
    pub points: Vec<(f32, f32)>,
    pub label: Option<(f32, f32)>,
}

pub struct Scene {
    pub svg: String,
    pub background: Option<Color>,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub notes: Vec<String>,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const MAX_TEXT: usize = 10_000;

fn text_width(opts: &Options, text: &str, style: &merman::svg::TextStyle) -> Option<f64> {
    let attr = |k: &str, v: &Option<String>| {
        v.as_ref()
            .map(|v| format!(" {k}=\"{}\"", escape(v.trim_end_matches(';'))))
            .unwrap_or_default()
    };
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\"><text xml:space=\"preserve\" y=\"5\" font-size=\"{}\"{}{}{}>{}</text></svg>",
        style.font_size,
        attr("font-family", &style.font_family),
        attr("font-weight", &style.font_weight),
        attr("font-style", &style.font_style),
        escape(text),
    );
    let tree = Tree::from_str(&svg, opts).ok()?;
    let w = f64::from(tree.root().children().first()?.abs_bounding_box().width());
    (w > 0.0).then_some(w)
}

fn letters(escaped: &str) -> usize {
    let entities = escaped.split('&').skip(1).filter_map(|t| t.split_once(';'));
    escaped.chars().count() - entities.map(|(e, _)| e.chars().count() + 1).sum::<usize>()
}

fn longest_text(svg: &str) -> usize {
    svg.split("<text")
        .skip(1)
        .filter_map(|t| t.split("</text>").next())
        .flat_map(|t| t.split('<'))
        .filter_map(|t| t.split_once('>'))
        .map(|(_, text)| letters(text))
        .max()
        .unwrap_or(0)
}

fn environment(fonts: Arc<Database>) -> SvgEnvironment {
    let opts = Options {
        fontdb: fonts,
        ..Default::default()
    };
    let seen: Mutex<HashMap<String, Option<f64>>> = Mutex::default();
    SvgEnvironment::deterministic().with_line_width_measurer(move |text, style| {
        if text.len() > MAX_TEXT {
            return None;
        }
        let key = format!(
            "{text}\0{:?}{:?}{:?}{}",
            style.font_family, style.font_weight, style.font_style, style.font_size
        );
        let mut seen = seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *seen
            .entry(key)
            .or_insert_with(|| text_width(&opts, text, style))
    })
}

const DARK_SCALE: [&str; 12] = [
    "#3a5a8c", "#7a4a2b", "#3d6b45", "#6b3f73", "#7a3b46", "#2f6b70", "#6f6328", "#4a4f8f",
    "#80405f", "#4f6b2e", "#375f7a", "#6a4f3a",
];

fn palette(dark: bool, own: &Value) -> Map<String, Value> {
    let mut vars = Map::new();
    for (i, c) in DARK_SCALE.iter().enumerate() {
        if dark {
            vars.insert(format!("cScale{i}"), json!(c));
        } else {
            vars.insert(format!("cScaleLabel{i}"), json!("#111111"));
        }
    }
    if dark {
        let tree = json!({"labelColor": "#cccccc", "lineColor": "#cccccc"});
        vars.insert("treeView".into(), tree);
    }
    for (from, to) in [
        ("primaryColor", "mainBkg"),
        ("primaryBorderColor", "nodeBorder"),
        ("primaryTextColor", "nodeTextColor"),
    ] {
        if own[from].is_string() {
            vars.insert(to.into(), own[from].clone());
        }
    }
    vars
}

fn site(dark: bool, vars: Map<String, Value>) -> SourcePresentationConfig {
    SourcePresentationConfig::from_value(json!({
        "theme": if dark { "dark" } else { "default" },
        "look": "classic",
        "secure": ["look", "layout"],
        "securityLevel": "loose",
        "flowchart": { "subGraphTitlePosition": "top-center" },
        "themeVariables": vars,
    }))
}

const SPLIT: &str = "$\u{200b}$";

fn plain(source: &str) -> String {
    let mut elk = false;
    let lines = source.split_inclusive('\n').map(|l| {
        if elk || !l.trim_start().starts_with("flowchart-elk") {
            return l.into();
        }
        elk = true;
        l.replacen("-elk", "", 1)
    });
    lines.collect::<String>().replace("$$", SPLIT)
}

fn icon(line: &str) -> Option<&str> {
    line.match_indices(":fa-").find_map(|(i, _)| {
        let start = line[..i].rfind(|c: char| !c.is_ascii_lowercase());
        let start = start.map_or(0, |s| s + 1);
        let name = &line[i + 1..];
        let end = name.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'));
        let end = end.map_or(line.len(), |e| i + 1 + e);
        line[start..i].starts_with("fa").then(|| &line[start..end])
    })
}

fn image(line: &str) -> Option<&str> {
    let tag = &line[line.find("<img")?..];
    Some(&tag[..tag.find('>').map_or(tag.len(), |e| e + 1)])
}

fn declares(line: &str, node: &str) -> bool {
    line.strip_prefix(node).is_some_and(|rest| {
        !rest.starts_with(|c: char| c.is_alphanumeric() || "_-".contains(c))
            && !["--", "==", "-.", "~~"].iter().any(|a| rest.contains(a))
    })
}

fn relation(line: &str) -> Option<(&str, &str)> {
    let (name, args) = line.split_once('(')?;
    if !(name.starts_with("Rel") || name.starts_with("BiRel")) {
        return None;
    }
    let mut args = args
        .split([',', ')'])
        .map(str::trim)
        .skip(usize::from(name.trim() == "RelIndex"));
    Some((args.next()?, args.next()?))
}

fn not_drawn(source: &str, family: &str, semantic: &Value, svg: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in list(&semantic["warningFacts"]) {
        let span = &w["span"];
        if w["ruleId"] == "merman.git_graph.duplicate_commit_id"
            && let (Some(a), Some(b)) = (span["start"].as_u64(), span["end"].as_u64())
        {
            out.extend(source.get(a as usize..b as usize).map(str::to_string));
        }
    }
    let dropped = list(&semantic["other"]["droppedSubGraphMembers"]);
    let dropped: Vec<_> = dropped
        .filter_map(|d| {
            let mut groups = list(&semantic["subgraphs"]);
            let group = groups.find(|g| g["id"] == d["droppedFrom"])?;
            Some((text(d, "node"), text(group, "id"), text(group, "title")))
        })
        .collect();
    let mut groups: Vec<&str> = Vec::new();
    if family != "ArchitectureDiagram" {
        for n in list(&semantic["nodes"]) {
            out.extend(["icon", "img"].map(|k| text(n, k)));
        }
    }
    let classes = semantic["classes"].as_object();
    let classes = classes.filter(|_| family.starts_with("ClassDiagram"));
    for (name, actor) in semantic["actors"].as_object().into_iter().flatten() {
        let links = actor["links"].as_object().into_iter().flatten();
        out.extend(links.map(|(label, _)| format!("{name}: {label}")));
    }
    let mut depth = 0;
    let mut steps: HashMap<(&str, &str), &str> = HashMap::new();
    for l in source.lines().map(str::trim) {
        if l.starts_with("%%") {
            continue;
        }
        let icon = icon(l).filter(|i| !svg.contains(i));
        let image = image(l).filter(|_| !svg.contains("&lt;img"));
        out.extend([icon, image].into_iter().flatten().map(str::to_string));
        if let Some(head) = l.strip_prefix("subgraph ") {
            groups.push(head.trim());
        } else if l == "end" {
            groups.pop();
        } else if let Some(head) = groups.last() {
            let here = dropped.iter().filter(|(node, id, title)| {
                declares(l, node)
                    && (head.trim_matches('"') == title
                        || head
                            .strip_prefix(id.as_str())
                            .is_some_and(|r| r.is_empty() || r.starts_with('[')))
            });
            out.extend(here.map(|(node, _, title)| format!("{node} ({title})")));
        }
        if let Some(classes) = classes {
            let word = !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '_');
            if word && depth == 0 && l != "classDiagram" && !classes.contains_key(l) {
                out.push(l.into());
            }
            depth += l.matches('{').count() as i32 - l.matches('}').count() as i32;
        }
        if semantic["c4Type"].is_string()
            && let Some(ends) = relation(l)
        {
            out.extend(steps.insert(ends, l).map(str::to_string));
        }
    }
    let mut seen = HashSet::new();
    out.retain(|n| !n.is_empty() && seen.insert(n.clone()));
    out
}

fn message(source: &str, e: &RenderError) -> String {
    let RenderError::Parse(d) = e else {
        return e.to_string();
    };
    let msg = d.terminal_safe_message();
    match d.terminal_diagnostic_details().span {
        Some(s) if s.start > 0 => {
            let upto = source.as_bytes().get(..s.start).unwrap_or_default();
            let n = upto.iter().filter(|b| **b == b'\n').count() + 1;
            format!("line {n}: {msg}")
        }
        _ => msg,
    }
}

fn num(v: &Value, k: &str) -> f32 {
    v[k].as_f64().unwrap_or(0.0) as f32
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn single_escaped(svg: &str, titles: &[Option<&str>], all: bool) -> String {
    let bare = |s: &str| unescape(&unescape(s));
    let titles: Vec<String> = titles.iter().flatten().map(|t| bare(t)).collect();
    let runs = svg.split_inclusive('>').map(|part| {
        let run = part.split('<').next().unwrap_or_default();
        if !run.contains("&amp;") || !(all || titles.contains(&bare(run))) {
            return part.to_string();
        }
        let mut once = run.replace("&amp;lt;", "&lt;").replace("&amp;gt;", "&gt;");
        if titles.contains(&bare(run)) {
            once = once
                .replace("&amp;amp;", "&amp;")
                .replace("&amp;quot;", "&quot;");
        }
        once + &part[run.len()..]
    });
    runs.collect()
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn source_id(family: &str, id: String) -> String {
    let own = match family {
        "ErDiagram" => id
            .strip_prefix("entity-")
            .and_then(|r| r.rsplit_once('-'))
            .map(|(name, _)| name),
        "SequenceDiagram" => id
            .strip_prefix("actor-top-")
            .or_else(|| id.strip_prefix("actor-bottom-")),
        _ => None,
    };
    own.map(str::to_string).unwrap_or(id)
}

fn origin(svg: &str) -> (f32, f32) {
    let mut v = svg
        .split_once("viewBox=\"")
        .and_then(|(_, r)| r.split_once('"'))
        .map_or("", |(b, _)| b)
        .split_whitespace()
        .filter_map(|n| n.parse::<f32>().ok());
    (v.next().unwrap_or(0.0), v.next().unwrap_or(0.0))
}

pub fn scene(
    source: &str,
    dark: bool,
    fonts: Arc<Database>,
    limit: Duration,
) -> Result<Scene, String> {
    let control = OperationControl::new().with_deadline(limit);
    let source = &plain(source);
    let fail = |e| message(source, &e);
    let prepare = |vars| {
        let r = Renderer::new()
            .with_presentation_engine(MermaidEngine::new().with_site_config(site(dark, vars)));
        let p = r
            .prepare_source(PrepareSourceRequest::new(source, control.clone()))
            .map_err(fail)?
            .ok_or_else(|| tr("no diagram"))?;
        Ok::<_, String>((r, p))
    };
    let (mut renderer, mut prepared) = prepare(palette(dark, &Value::Null))?;
    let own = prepared.metadata().config.as_value();
    let vars = if own["theme"].is_string() {
        Some(Map::new())
    } else {
        let v = &own["themeVariables"];
        v.is_object().then(|| palette(dark, v))
    };
    if let Some(vars) = vars {
        (renderer, prepared) = prepare(vars)?;
    }
    let request = SvgRequest::default()
        .with_environment(environment(fonts))
        .with_output_profile(SvgOutputProfile::MermaidV12Parity)
        .with_pipeline(SvgPipeline::resvg_safe());
    let run = |t| {
        renderer
            .render_prepared(&prepared, t, control.clone())
            .map_err(fail)
    };
    let RenderOutput::Svg(Some(svg)) = run(RenderTarget::Svg(request.clone()))? else {
        return Err(tr("no diagram").into());
    };
    let RenderOutput::LayoutJson(Some(layout)) = run(RenderTarget::LayoutSnapshot(request))? else {
        return Err(tr("no diagram").into());
    };
    let mut svg = svg.into_parts().0;
    if longest_text(&svg) > MAX_TEXT {
        let n = MAX_TEXT.to_string();
        return Err(fill(
            tr("a line of text in it is longer than {n} characters"),
            &[("n", &n)],
        ));
    }
    if dark {
        svg = svg.replace("mix-blend-mode:multiply", "mix-blend-mode:screen");
    }
    let all = serde_json::to_value(layout.layout()).map_err(|e| e.to_string())?;
    let (ox, oy) = origin(&svg);
    let semantic = &all["semantic"];
    svg = svg.replace(SPLIT, "$$");
    let titles = [
        semantic["title"].as_str(),
        prepared.metadata().title.as_deref(),
    ];
    svg = single_escaped(&svg, &titles, semantic["type"] == "gitGraph");
    let (family, geometry) = all["layout"]
        .as_object()
        .and_then(|o| o.iter().next())
        .map_or(("", &Value::Null), |(k, v)| (k.as_str(), v));
    let centre = if matches!(family, "ArchitectureDiagram" | "RequirementDiagram") {
        0.0
    } else {
        0.5
    };
    let decls: HashMap<&str, &Value> = match semantic["classes"].as_object() {
        Some(classes) => classes.iter().map(|(k, v)| (k.as_str(), v)).collect(),
        None => list(&semantic["nodes"])
            .filter_map(|d| Some((d["id"].as_str()?, d)))
            .collect(),
    };
    let name = |id: String| {
        let shape = decls.get(id.as_str()).map(|d| &d["shape"]);
        if shape.is_some_and(|s| s == "stateStart" || s == "stateEnd") {
            return "[*]".into();
        }
        source_id(family, id)
    };
    let nodes = list(&geometry["nodes"])
        .filter(|n| n["is_cluster"] != true)
        .map(|n| {
            let id = text(n, "id");
            let decl = decls.get(id.as_str()).copied().unwrap_or(&Value::Null);
            let url = [&decl["link"], &semantic["links"][&id]["url"]];
            let (w, h) = (num(n, "width"), num(n, "height"));
            Node {
                label: text(decl, "label").replace(SPLIT, "$$"),
                url: url.iter().find_map(|u| u.as_str()).map(str::to_string),
                internal: list(&decl["classes"]).any(|c| c == "internal-link"),
                rect: [
                    num(n, "x") - w * centre - ox,
                    num(n, "y") - h * centre - oy,
                    w,
                    h,
                ],
                id: name(id),
            }
        })
        .collect();
    let at = |p: &Value| (num(p, "x") - ox, num(p, "y") - oy);
    let edges = list(&geometry["edges"])
        .filter(|e| !text(e, "id").starts_with("lifeline-") && list(&e["points"]).count() > 1)
        .map(|e| Edge {
            from: name(text(e, "from")),
            to: name(text(e, "to")),
            points: list(&e["points"]).map(at).collect(),
            label: e["label"].is_object().then(|| at(&e["label"])),
        })
        .collect();
    let background = text(
        &all["meta"]["effective_config"]["themeVariables"],
        "background",
    );
    Ok(Scene {
        background: merman::theme::parse_css_color(&background).map(|c| {
            let [r, g, b, a] = c.channels();
            Color::from_rgba8(r, g, b, a)
        }),
        notes: not_drawn(source, family, semantic, &svg),
        svg,
        nodes,
        edges,
    })
}

#[cfg(test)]
mod tests {
    use super::super::svgfonts::fonts;
    use super::*;
    use resvg::usvg::{Group, Node as Shape, Paint, Rect};

    fn draw(src: &str, dark: bool) -> Scene {
        scene(src, dark, fonts(), Duration::from_secs(10)).unwrap_or_else(|e| panic!("{src}: {e}"))
    }

    fn texts(g: &Group, out: &mut Vec<(String, Rect)>) {
        for n in g.children() {
            match n {
                Shape::Group(g) => texts(g, out),
                Shape::Text(t) => {
                    let s = t
                        .chunks()
                        .iter()
                        .map(resvg::usvg::TextChunk::text)
                        .collect();
                    out.push((s, t.abs_bounding_box()));
                }
                _ => {}
            }
        }
    }

    fn tree(s: &Scene) -> Tree {
        let opts = Options {
            fontdb: fonts(),
            ..Default::default()
        };
        Tree::from_str(&s.svg, &opts).unwrap()
    }

    fn drawn(s: &Scene) -> Vec<(String, Rect)> {
        let mut v = Vec::new();
        texts(tree(s).root(), &mut v);
        v
    }

    const FLOW: &str = "flowchart TD\n  A[Start here] --> B{Is it a good idea?}\n  B -->|yes| C([Go on])\n  B -->|no| D[(Store)]\n  C --> E((End))\n  D -.-> E\n  subgraph one\n    C\n    D\n  end\n";
    const STATE: &str = "stateDiagram-v2\n  state fork <<fork>>\n  [*] --> fork\n  fork --> Waiting\n  fork --> Running\n  Waiting --> [*]\n";
    const REQ: &str = "requirementDiagram\n  requirement test_req {\n    id: 1\n    text: the test text.\n    risk: high\n    verifymethod: test\n  }\n  element test_entity {\n    type: simulation\n  }\n  test_entity - satisfies -> test_req\n";
    const ARCH: &str = "architecture-beta\n  service db(database)[Database]\n  service server(server)[Server]\n  db:L -- R:server\n";
    const CLASS: &str =
        "classDiagram\n  Animal <|-- Duck\n  Animal : +int age\n  Duck : +swim() void\n";

    #[test]
    fn edges_end_on_the_border_of_their_nodes() {
        for src in [FLOW, STATE, REQ, ARCH, CLASS] {
            let s = draw(src, true);
            assert!(!s.edges.is_empty() && !s.nodes.is_empty(), "{src}");
            for e in &s.edges {
                for (id, p) in [
                    (&e.from, e.points[0]),
                    (&e.to, e.points[e.points.len() - 1]),
                ] {
                    let off = |n: &Node| {
                        let [x, y, w, h] = n.rect;
                        let out = (x - p.0).max(p.0 - x - w).max(y - p.1).max(p.1 - y - h);
                        out.abs()
                    };
                    let same = s.nodes.iter().filter(|n| n.id == *id);
                    let out = same.map(off).fold(f32::INFINITY, f32::min);
                    assert!(
                        out < 8.0,
                        "{src}: {} -> {}: {p:?} is {out} off {id}",
                        e.from,
                        e.to
                    );
                }
            }
        }
    }

    #[test]
    fn ids_are_the_names_in_the_source() {
        let er = draw("erDiagram\n  LINE-ITEM ||--o{ ORDER : in\n", true);
        assert_eq!(
            (er.edges[0].from.as_str(), er.edges[0].to.as_str()),
            ("LINE-ITEM", "ORDER")
        );
        assert!(er.nodes.iter().any(|n| n.id == "LINE-ITEM"));
        let seq = draw("sequenceDiagram\n  A->>B: hi\n", true);
        let ids: Vec<_> = seq.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["A", "B", "A", "B"]);
    }

    #[test]
    fn texts_fit_inside_their_boxes() {
        for src in [FLOW, REQ, CLASS] {
            let s = draw(src, false);
            let texts = drawn(&s);
            for n in &s.nodes {
                let [x, y, w, h] = n.rect;
                let inside = texts.iter().filter(|(_, r)| {
                    let (cx, cy) = (r.x() + r.width() / 2.0, r.y() + r.height() / 2.0);
                    cx > x && cx < x + w && cy > y && cy < y + h
                });
                let mut count = 0;
                for (t, r) in inside {
                    count += 1;
                    assert!(
                        r.x() >= x && r.right() <= x + w,
                        "{t:?} {r:?} in {:?}",
                        n.rect
                    );
                }
                assert!(count > 0, "{} has a text", n.id);
            }
        }
    }

    #[test]
    fn group_titles_are_centred() {
        let s = draw("flowchart TD\n  subgraph one\n    a --> b\n  end\n", true);
        let texts = drawn(&s);
        let mid = |t: &str| {
            let r = texts.iter().find(|(s, _)| s == t).unwrap().1;
            r.x() + r.width() / 2.0
        };
        assert!((mid("one") - mid("a")).abs() < 1.0);
    }

    #[test]
    fn our_palette_gives_way_to_a_theme_in_the_source() {
        let pie = "pie\n  \"Dogs\" : 3\n  \"Cats\" : 1\n";
        let plain = draw(pie, true).svg;
        assert!(plain.contains(DARK_SCALE[1]) && plain.contains(DARK_SCALE[2]));
        let forest = draw(
            &format!("%%{{init: {{\"theme\": \"forest\"}}}}%%\n{pie}"),
            true,
        )
        .svg;
        assert!(!forest.contains(DARK_SCALE[1]) && !forest.contains(DARK_SCALE[2]));
    }

    #[test]
    fn strokes_are_plain_colours() {
        fn walk(g: &Group) {
            for n in g.children() {
                match n {
                    Shape::Group(g) => walk(g),
                    Shape::Path(p) => {
                        let paint = p.stroke().map(resvg::usvg::Stroke::paint);
                        assert!(matches!(paint, None | Some(Paint::Color(_))), "{p:?}");
                    }
                    _ => {}
                }
            }
        }
        for (src, dark) in [(FLOW, true), (FLOW, false), (STATE, true)] {
            walk(tree(&draw(src, dark)).root());
        }
    }

    #[test]
    fn fork_bars_and_grouped_boxes_are_level() {
        for src in [FLOW, STATE] {
            fn walk(g: &Group) {
                for n in g.children() {
                    match n {
                        Shape::Group(g) => walk(g),
                        n if n.abs_bounding_box().width() > 20.0 => {
                            assert_eq!(n.abs_transform().kx, 0.0);
                        }
                        _ => {}
                    }
                }
            }
            walk(tree(&draw(src, true)).root());
        }
    }

    #[test]
    fn titles_and_labels_keep_their_special_characters() {
        let head = "---\ntitle: R&D < x\n---\n";
        let formula = drawn(&draw("flowchart LR\n  A[\"$$x^2$$\"] --> B\n", true));
        assert_eq!(formula[0].0, "$$x^2$$");
        for body in [
            "flowchart LR\n  A[a & b < c] --> B\n",
            "sequenceDiagram\n  A->>B: a & b < c\n",
        ] {
            let texts = drawn(&draw(&format!("{head}{body}"), true));
            for want in ["R&D < x", "a & b < c"] {
                assert!(texts.iter().any(|(t, _)| t == want), "{want} in {texts:?}");
            }
        }
    }

    #[test]
    fn escapes_are_undone_only_where_they_are_doubled() {
        let amp = "pie\n  \"x &amp; y\" : 1\n";
        let texts = drawn(&draw(&format!("---\ntitle: R&D\n---\n{amp}"), true));
        for want in ["R&D", "x &amp; y"] {
            assert!(texts.iter().any(|(t, _)| t == want), "{want} in {texts:?}");
        }
        for src in [
            "pie title R&D < x\n  \"a\" : 1\n",
            "gitGraph\n  commit id: \"R&D < x\"\n",
        ] {
            let texts = drawn(&draw(src, true));
            assert!(texts.iter().any(|(t, _)| t == "R&D < x"), "{texts:?}");
        }
    }

    #[test]
    fn only_the_header_is_rewritten() {
        assert_eq!(
            plain("%% flowchart-elk\n flowchart-elk TD\n A[flowchart-elk]"),
            "%% flowchart-elk\n flowchart TD\n A[flowchart-elk]"
        );
    }

    #[test]
    fn a_note_cannot_change_the_security_level() {
        let src = "%%{init: {\"securityLevel\": \"stricter\", \"secure\": []}}%%\nflowchart LR\n  A --> B\n  click A \"https://a.b/?q=x%26y\"\n";
        let s = draw(src, true);
        assert_eq!(s.nodes[0].url.as_deref(), Some("https://a.b/?q=x%26y"));
    }
}
