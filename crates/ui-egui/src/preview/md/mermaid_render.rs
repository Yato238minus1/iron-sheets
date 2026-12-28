use super::mermaid::{
    DiagramText, Edge, Fail, Flow, Job, Label, Link, Motion, Rendered, Syntax, fail,
};
use super::mermaid_svg::Node;
use super::svgfonts::fonts;
use egui::ColorImage;
use resvg::tiny_skia::{Color, Pixmap, Transform};
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PIXELS: f32 = 8.0 * 1024.0 * 1024.0;
const ZOOM_SIDE: f32 = crate::tiles::ZOOM_SIDE as f32;
const ZOOM_PIXELS: f32 = crate::tiles::ZOOM_PIXELS;
const MAX_LABELS: usize = 600;
const STACK: usize = 16 << 20;
const MAX_STUCK: isize = 2;
const MAX_BYTES: usize = 64 * 1024;
const MAX_LINES: usize = 2000;

static STUCK: AtomicIsize = AtomicIsize::new(0);
#[cfg(feature = "d2")]
type Cancel = d2_rs_core::CancellationToken;
#[cfg(not(feature = "d2"))]
#[derive(Clone)]
struct Cancel;
#[cfg(not(feature = "d2"))]
impl Cancel {
    fn expire(&self) {}
}

fn new_cancel() -> Cancel {
    #[cfg(feature = "d2")]
    {
        Cancel::default()
    }
    #[cfg(not(feature = "d2"))]
    {
        Cancel
    }
}
const RUNNING: u8 = 0;
const ENDED: u8 = 1;
const TIMED_OUT: u8 = 2;

fn usvg_options(fonts: Arc<resvg::usvg::fontdb::Database>) -> resvg::usvg::Options<'static> {
    let href = resvg::usvg::ImageHrefResolver {
        resolve_data: Box::new(|_, _, _| None),
        resolve_string: Box::new(|_, _| None),
    };
    resvg::usvg::Options {
        fontdb: fonts,
        image_href_resolver: href,
        ..Default::default()
    }
}

fn norm(s: &str) -> String {
    let s = s
        .replace("<br/>", " ")
        .replace("<br />", " ")
        .replace("<br>", " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn safe_url(u: &str) -> bool {
    let u = u.trim();
    match u.split_once(':') {
        Some((scheme, _))
            if scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
                && !scheme.is_empty() =>
        {
            matches!(
                scheme.to_ascii_lowercase().as_str(),
                "http" | "https" | "mailto"
            )
        }
        _ => !u.is_empty(),
    }
}

struct NodeBox {
    id: String,
    label: String,
    link: Option<Link>,
    rect: egui::Rect,
}

fn node_boxes(nodes: Vec<Node>) -> Vec<NodeBox> {
    nodes
        .into_iter()
        .map(|n| {
            let label = norm(&n.label);
            let link = match n.url {
                Some(u) => safe_url(&u).then(|| Link::Url(u.trim().to_string())),
                None => (n.internal && !label.is_empty()).then(|| Link::Note(label.clone())),
            };
            let [x, y, w, h] = n.rect;
            NodeBox {
                id: n.id,
                label,
                link,
                rect: egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h)),
            }
        })
        .collect()
}

fn collect_labels(
    g: &resvg::usvg::Group,
    (nodes, anchors): (&[NodeBox], &[Option<egui::Pos2>]),
    out: &mut Vec<Label>,
) {
    for n in g.children() {
        match n {
            resvg::usvg::Node::Group(g) => collect_labels(g, (nodes, anchors), out),
            resvg::usvg::Node::Text(t) if out.len() < MAX_LABELS => {
                let lines: Vec<&str> = t
                    .chunks()
                    .iter()
                    .map(resvg::usvg::TextChunk::text)
                    .collect();
                let text = lines.join("\n");
                let size = t
                    .chunks()
                    .first()
                    .and_then(|c| c.spans().first())
                    .map_or(12.0, |s| s.font_size().get());
                let b = t.abs_bounding_box();
                if text.trim().is_empty() || !(b.width() > 0.0 && b.height() > 0.0) {
                    continue;
                }
                let rect = egui::Rect::from_min_size(
                    egui::pos2(b.x(), b.y()),
                    egui::vec2(b.width(), b.height()),
                );
                let inside = nodes
                    .iter()
                    .filter(|n| n.rect.expand(1.0).contains_rect(rect))
                    .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()));
                let node = inside.or_else(|| {
                    let t = norm(&text);
                    nodes
                        .iter()
                        .find(|n| n.label == t && n.rect.intersects(rect))
                });
                let edge = node.is_none().then(|| {
                    anchors
                        .iter()
                        .enumerate()
                        .filter_map(|(k, a)| Some((k, (*a)?.distance(rect.center()))))
                        .filter(|(_, d)| *d < rect.height().max(rect.width()))
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(k, _)| k)
                });
                out.push(Label {
                    rect,
                    text,
                    size,
                    link: node.and_then(|n| n.link.clone()),
                    shape: inside.filter(|n| n.link.is_some()).map(|n| n.rect),
                    node: node.map(|n| n.id.clone()),
                    edge: edge.flatten(),
                });
            }
            _ => {}
        }
    }
}

fn labels(
    tree: &resvg::usvg::Tree,
    nodes: &[NodeBox],
    anchors: &[Option<egui::Pos2>],
) -> Vec<Label> {
    let mut v = Vec::new();
    collect_labels(tree.root(), (nodes, anchors), &mut v);
    let row = |l: &Label| {
        (
            (l.rect.center().y / (l.size * 1.2).max(1.0)).round() as i64,
            l.rect.min.x,
        )
    };
    v.sort_by(|a, b| {
        let (ra, rb) = (row(a), row(b));
        ra.0.cmp(&rb.0).then(ra.1.total_cmp(&rb.1))
    });
    v
}

fn content_bounds(tree: &resvg::usvg::Tree) -> Option<resvg::usvg::Rect> {
    let (w, h) = (tree.size().width(), tree.size().height());
    let fills_canvas = |b: resvg::usvg::Rect| {
        b.x() <= 0.5 && b.y() <= 0.5 && b.right() >= w - 0.5 && b.bottom() >= h - 0.5
    };
    let mut it = tree
        .root()
        .children()
        .iter()
        .map(resvg::usvg::Node::abs_stroke_bounding_box)
        .filter(|b| !fills_canvas(*b));
    let first = it.next()?;
    Some(it.fold(first, |a, b| {
        resvg::usvg::Rect::from_ltrb(
            a.left().min(b.left()),
            a.top().min(b.top()),
            a.right().max(b.right()),
            a.bottom().max(b.bottom()),
        )
        .unwrap_or(a)
    }))
}

type Edges = (Vec<Edge>, Vec<Option<egui::Pos2>>);

fn edges(v: Vec<super::mermaid_svg::Edge>) -> Edges {
    let pos = |(x, y)| egui::pos2(x, y);
    v.into_iter()
        .map(|e| {
            let points = e.points.into_iter().map(pos).collect();
            let (from, to) = (e.from, e.to);
            (Edge { from, to, points }, e.label.map(pos))
        })
        .unzip()
}

fn flatten(path: &resvg::tiny_skia::Path, ts: Transform) -> Vec<Vec<egui::Pos2>> {
    use resvg::tiny_skia::{PathSegment, Point};
    const STEPS: usize = 8;
    let curve = |c: &[Point]| -> Vec<Point> {
        (1..=STEPS)
            .map(|i| {
                let t = i as f32 / STEPS as f32;
                let mut v = c.to_vec();
                while v.len() > 1 {
                    v = v
                        .windows(2)
                        .map(|w| {
                            Point::from_xy(
                                w[0].x + (w[1].x - w[0].x) * t,
                                w[0].y + (w[1].y - w[0].y) * t,
                            )
                        })
                        .collect();
                }
                v[0]
            })
            .collect()
    };
    let mut subs: Vec<Vec<Point>> = Vec::new();
    for seg in path.segments() {
        let last = subs
            .last()
            .and_then(|s| s.last().copied())
            .unwrap_or(Point::zero());
        let pts = match seg {
            PathSegment::MoveTo(p) => {
                subs.push(Vec::new());
                vec![p]
            }
            PathSegment::LineTo(p) => vec![p],
            PathSegment::QuadTo(c, p) => curve(&[last, c, p]),
            PathSegment::CubicTo(c1, c2, p) => curve(&[last, c1, c2, p]),
            PathSegment::Close => subs
                .last()
                .and_then(|s| s.first().copied())
                .into_iter()
                .collect(),
        };
        match subs.last_mut() {
            Some(s) => s.extend(pts),
            None => subs.push(pts),
        }
    }
    subs.into_iter()
        .filter(|s| s.len() >= 2)
        .map(|mut s| {
            ts.map_points(&mut s);
            s.iter().map(|p| egui::pos2(p.x, p.y)).collect()
        })
        .collect()
}

fn flows(tree: &resvg::usvg::Tree, speeds: &[f32]) -> Vec<Flow> {
    use resvg::usvg::{Group, Node, Paint};
    fn walk(g: &Group, speeds: &[f32], (k, alpha): (Option<usize>, f32), out: &mut Vec<Flow>) {
        let id = |s: &str| s.strip_prefix("iron-flow-")?.parse::<usize>().ok();
        for n in g.children() {
            match n {
                Node::Group(c) => walk(
                    c,
                    speeds,
                    (id(c.id()).or(k), alpha * c.opacity().get()),
                    out,
                ),
                Node::Path(p) => {
                    let (Some(k), Some(st)) = (id(p.id()).or(k), p.stroke()) else {
                        continue;
                    };
                    let Some(&[dash, gap, ..]) = st.dasharray() else {
                        continue;
                    };
                    let ts = p.abs_transform();
                    let sc = (ts.sx * ts.sy - ts.kx * ts.ky).abs().sqrt();
                    let color = match st.paint() {
                        Paint::Color(c) => egui::Color32::from_rgb(c.red, c.green, c.blue),
                        _ => egui::Color32::GRAY,
                    }
                    .gamma_multiply(alpha);
                    for points in flatten(p.data(), ts) {
                        out.push(Flow {
                            points,
                            color,
                            width: st.width().get() * sc,
                            dash: [dash * sc, gap * sc],
                            speed: speeds.get(k).copied().unwrap_or(0.0) * sc,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    if !speeds.is_empty() {
        walk(tree.root(), speeds, (None, 1.0), &mut out);
    }
    out
}

fn motions(tree: &resvg::usvg::Tree, icons: &[[f32; 2]]) -> Vec<Motion> {
    use resvg::usvg::{Group, Node, Paint};
    type Parts = Vec<(
        Option<Vec<egui::Pos2>>,
        Vec<egui::Pos2>,
        Option<egui::Color32>,
    )>;
    fn walk(g: &Group, icon: Option<usize>, out: &mut Parts) {
        let id = |s: &str, pre: &str| s.strip_prefix(pre)?.parse::<usize>().ok();
        for n in g.children() {
            match n {
                Node::Group(c) => walk(c, id(c.id(), "iron-icon-").or(icon), out),
                Node::Path(p) => {
                    let ts = p.abs_transform();
                    if let Some(k) = id(p.id(), "iron-route-").filter(|k| *k < out.len()) {
                        out[k].0 = flatten(p.data(), ts).into_iter().next();
                    }
                    let (Some(k), Some(fill)) = (icon.filter(|k| *k < out.len()), p.fill()) else {
                        continue;
                    };
                    let o = egui::pos2(ts.tx, ts.ty).to_vec2();
                    out[k].1 = flatten(p.data(), ts)
                        .concat()
                        .into_iter()
                        .map(|q| q - o)
                        .collect();
                    if let Paint::Color(c) = fill.paint() {
                        out[k].2 = Some(egui::Color32::from_rgb(c.red, c.green, c.blue));
                    }
                }
                _ => {}
            }
        }
    }
    let mut parts: Parts = vec![(None, vec![], None); icons.len()];
    if !icons.is_empty() {
        walk(tree.root(), None, &mut parts);
    }
    parts
        .into_iter()
        .zip(icons)
        .filter_map(|((route, shape, color), &[travel, period])| {
            Some(Motion {
                route: route.filter(|r| r.len() >= 2)?,
                shape: (shape.len() >= 3).then_some(shape)?,
                color: color.unwrap_or(egui::Color32::GRAY),
                travel,
                period,
            })
        })
        .collect()
}

fn rasterise(
    svg: &str,
    fonts: Arc<resvg::usvg::fontdb::Database>,
    (job, background): (&Job, Option<Color>),
    (nodes, (mut edges, anchors)): (&[NodeBox], Edges),
    (speeds, icons, [boards, notes]): (&[f32], &[[f32; 2]], [Vec<String>; 2]),
) -> Result<Rendered, String> {
    let opts = usvg_options(fonts);
    let tree = resvg::usvg::Tree::from_str(svg, &opts).map_err(|e| e.to_string())?;
    let (ox, oy, nw, nh) = match content_bounds(&tree).filter(|_| background.is_none()) {
        Some(b) => {
            let pad = b.x().min(b.y()).max(0.0);
            (
                b.x() - pad,
                b.y() - pad,
                (b.width() + 2.0 * pad).max(1.0),
                (b.height() + 2.0 * pad).max(1.0),
            )
        }
        None => (
            0.0,
            0.0,
            tree.size().width().max(1.0),
            tree.size().height().max(1.0),
        ),
    };
    let scale = match job.px_w {
        Some(px) => (px / nw)
            .min(ZOOM_SIDE / nw)
            .min(ZOOM_SIDE / nh)
            .min((ZOOM_PIXELS / (nw * nh)).sqrt()),
        None => ((job.w_pts / nw).min(1.0) * job.ppp)
            .min(ZOOM_SIDE / nw)
            .min(ZOOM_SIDE / nh)
            .min((MAX_PIXELS / (nw * nh)).sqrt()),
    };
    let (pw, ph) = ((nw * scale).ceil() as u32, (nh * scale).ceil() as u32);
    let mut pm = Pixmap::new(pw.max(1), ph.max(1)).ok_or("diagram too large")?;
    if let Some(c) = background {
        pm.fill(c);
    }
    resvg::render(
        &tree,
        Transform::from_translate(-ox, -oy).post_scale(scale, scale),
        &mut pm.as_mut(),
    );
    let image =
        ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
    let d = egui::vec2(-ox, -oy);
    let mut labels = labels(&tree, nodes, &anchors);
    for l in &mut labels {
        l.rect = l.rect.translate(d);
        l.shape = l.shape.map(|r| r.translate(d));
    }
    for e in &mut edges {
        e.points.iter_mut().for_each(|p| *p += d);
    }
    let mut flows = flows(&tree, speeds);
    for f in &mut flows {
        f.points.iter_mut().for_each(|p| *p += d);
    }
    let mut motions = motions(&tree, icons);
    for m in &mut motions {
        m.route.iter_mut().for_each(|p| *p += d);
    }
    let text = Arc::new(DiagramText {
        size: [nw, nh],
        labels,
        edges,
        flows,
        motions,
        boards,
        notes,
    });
    Ok(Rendered {
        dims: [nw.ceil() as u32, nh.ceil() as u32],
        image,
        text,
    })
}

fn render_now(job: &Job, fonts: Arc<resvg::usvg::fontdb::Database>) -> Result<Rendered, String> {
    let s = super::mermaid_svg::scene(&job.source, job.dark, fonts.clone(), TIMEOUT)?;
    rasterise(
        &s.svg,
        fonts,
        (job, s.background),
        (&node_boxes(s.nodes), edges(s.edges)),
        (&[], &[], [vec![], s.notes]),
    )
}

#[cfg(feature = "d2")]
fn render_d2(
    job: &Job,
    fonts: Arc<resvg::usvg::fontdb::Database>,
    cancel: &Cancel,
) -> Result<Rendered, String> {
    let d = super::d2_render::svg(job, cancel)?;
    rasterise(
        &d.svg,
        fonts,
        (job, None),
        (&[], (vec![], vec![])),
        (&d.speeds, &d.icons, [d.boards, vec![]]),
    )
}

#[cfg(not(feature = "d2"))]
fn render_d2(
    _: &Job,
    _: Arc<resvg::usvg::fontdb::Database>,
    _: &Cancel,
) -> Result<Rendered, String> {
    Err(iron_sheets_app_core::i18n::tr("D2 is not built in (cargo feature `d2`)").into())
}

fn render_any(
    job: &Job,
    fonts: Arc<resvg::usvg::fontdb::Database>,
    cancel: &Cancel,
) -> Result<Rendered, String> {
    match job.syntax {
        Syntax::D2 => render_d2(job, fonts, cancel),
        Syntax::Mermaid => render_now(job, fonts),
    }
}

pub fn render(job: &Job) -> Result<Rendered, Fail> {
    if job.source.len() > MAX_BYTES || job.source.lines().count() > MAX_LINES {
        return Err(fail(format!(
            "source too large (limit {} kB, {MAX_LINES} lines)",
            MAX_BYTES / 1024
        )));
    }
    if let Some(r) = super::mermaid_cache::load(job) {
        return Ok(r);
    }
    let transient = |msg: &str| Fail {
        msg: msg.into(),
        transient: true,
    };
    let fonts = fonts();
    if STUCK.load(Ordering::SeqCst) >= MAX_STUCK {
        return Err(transient("too many diagrams still rendering"));
    }
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(AtomicU8::new(RUNNING));
    let cancel = new_cancel();
    let (owned, st, stop) = (job.clone(), state.clone(), cancel.clone());
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-mermaid".into())
        .stack_size(STACK)
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                render_any(&owned, fonts, &stop)
            }))
            .unwrap_or_else(|_| {
                Err(match owned.syntax {
                    Syntax::D2 => "the renderer crashed (restart iron sheets if this repeats)",
                    Syntax::Mermaid => "the renderer crashed",
                }
                .into())
            });
            let _ = tx.send(r);
            if st.swap(ENDED, Ordering::SeqCst) == TIMED_OUT {
                STUCK.fetch_sub(1, Ordering::SeqCst);
            }
        });
    if spawned.is_err() {
        return Err(transient("could not start the render thread"));
    }
    match rx.recv_timeout(TIMEOUT) {
        Ok(r) => {
            if let Ok(r) = &r {
                super::mermaid_cache::store(job, r);
            }
            r.map_err(fail)
        }
        Err(_) => {
            cancel.expire();
            if state
                .compare_exchange(RUNNING, TIMED_OUT, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                STUCK.fetch_add(1, Ordering::SeqCst);
            }
            Err(fail("timed out"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(s: &str) -> Job {
        Job {
            syntax: Syntax::Mermaid,
            source: s.into(),
            dark: true,
            w_pts: 600.0,
            ppp: 2.0,
            px_w: None,
            board: String::new(),
        }
    }

    #[test]
    fn flowchart_renders_and_scales() {
        let r = render(&job("flowchart LR\n A-->B")).unwrap();
        assert!(r.dims[0] > 20 && r.image.resolution()[0] as u32 >= r.dims[0]);
    }

    #[test]
    fn wide_diagram_shrinks_to_column() {
        let mut j = job("flowchart LR\n A-->B-->C-->D-->E-->F-->G-->H-->I-->J");
        j.w_pts = 100.0;
        j.ppp = 1.0;
        let r = render(&j).unwrap();
        assert!(r.dims[0] > 100 && r.image.resolution()[0] <= 101);
    }

    #[test]
    fn text_is_extracted_in_reading_order_with_links() {
        let src = "flowchart TD\n  A[Start] --> B[Docs]\n  B --> C[My Note]\n  click B \"https://example.com\"\n  class C internal-link;\n";
        let t = render(&job(src)).unwrap().text;
        let texts: Vec<&str> = t.labels.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["Start", "Docs", "My Note"], "{texts:?}");
        assert!(t.labels[0].link.is_none());
        assert_eq!(
            t.labels[1].link,
            Some(Link::Url("https://example.com".into()))
        );
        assert_eq!(t.labels[2].link, Some(Link::Note("My Note".into())));
        let shape = t.labels[1].shape.expect("node shape");
        assert!(
            shape.contains_rect(t.labels[1].rect) && shape.width() > t.labels[1].rect.width() + 4.0,
            "{shape:?}"
        );
        assert!(t.labels[0].shape.is_none());
        assert!(
            t.labels
                .iter()
                .all(|l| l.rect.width() > 0.0 && l.rect.max.x <= t.size[0] + 1.0)
        );
    }

    #[test]
    fn edges_carry_their_ends_and_a_path_inside_the_diagram() {
        let src = "flowchart TD\n  A[Start] --> B[Docs]\n  B -->|yes| C[End]\n";
        let t = render(&job(src)).unwrap().text;
        let ends: Vec<_> = t
            .edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str()))
            .collect();
        assert_eq!(ends, [("A", "B"), ("B", "C")]);
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(t.size[0], t.size[1]));
        for e in &t.edges {
            assert!(
                e.points.iter().all(|p| area.expand(1.0).contains(*p)),
                "{e:?} in {area:?}"
            );
        }
        let at = |name: &str| {
            t.labels
                .iter()
                .find(|l| l.text == name)
                .unwrap()
                .rect
                .center()
        };
        let first = &t.edges[0].points;
        let (top, bottom) = (first[0], first[first.len() - 1]);
        assert!(
            top.distance(at("Start")) < bottom.distance(at("Start"))
                && bottom.distance(at("Docs")) < top.distance(at("Docs")),
            "A -> B runs from Start to Docs: {first:?}"
        );
    }

    #[test]
    fn labels_with_the_same_text_keep_their_own_node_and_link() {
        let src = "flowchart LR\n  A[Go] --> B[Go]\n  click A \"One.md\"\n  click B \"Two.md\"\n";
        let t = render(&job(src)).unwrap().text;
        let got: Vec<_> = t
            .labels
            .iter()
            .map(|l| (l.text.as_str(), l.node.as_deref(), l.link.clone()))
            .collect();
        assert_eq!(
            got,
            [
                ("Go", Some("A"), Some(Link::Url("One.md".into()))),
                ("Go", Some("B"), Some(Link::Url("Two.md".into())))
            ]
        );
        assert!(t.labels.iter().all(|l| l.shape.is_some()));
    }

    #[test]
    fn only_safe_link_targets_are_followed() {
        assert!(
            safe_url("https://a.b")
                && safe_url("mailto:a@b")
                && safe_url("Notes/Plan.md")
                && safe_url("#head")
        );
        assert!(
            !safe_url("javascript:alert(1)") && !safe_url("file:///etc/passwd") && !safe_url("")
        );
        let src = "flowchart TD\n  A[Evil]\n  click A \"javascript:alert(1)\"\n";
        assert!(
            render(&job(src))
                .unwrap()
                .text
                .labels
                .iter()
                .all(|l| l.link.is_none())
        );
    }

    #[test]
    fn zoomed_raster_is_sharper_and_capped() {
        let mut j = job("flowchart LR\n A-->B");
        let base = render(&j).unwrap();
        j.px_w = Some(base.image.resolution()[0] as f32 * 3.0);
        let z = render(&j).unwrap();
        assert!(z.image.resolution()[0] > base.image.resolution()[0] * 2 && z.dims == base.dims);
        j.px_w = Some(1e6);
        let big = render(&j).unwrap();
        let [w, h] = big.image.resolution();
        assert!(w as f32 <= ZOOM_SIDE && h as f32 <= ZOOM_SIDE);
        assert!(w * h <= ZOOM_PIXELS as usize + w + h, "{w}x{h}");
    }

    #[test]
    fn picture_is_centred_with_even_margins() {
        for src in [
            "flowchart TB\n    A-->B",
            "flowchart LR\n A-->B",
            "flowchart TD\n  A[Start] --> B[Docs]",
        ] {
            let img = render(&job(src)).unwrap().image;
            let [w, h] = img.resolution();
            let bg = img.pixels()[0];
            let used = |x: usize| (0..h).any(|y| img.pixels()[y * w + x] != bg);
            let left = (0..w).find(|&x| used(x)).unwrap();
            let right = w - 1 - (0..w).rev().find(|&x| used(x)).unwrap();
            let rows = |y: usize| (0..w).any(|x| img.pixels()[y * w + x] != bg);
            let top = (0..h).find(|&y| rows(y)).unwrap();
            let bottom = h - 1 - (0..h).rev().find(|&y| rows(y)).unwrap();
            assert!(
                left.abs_diff(right) <= 2 && top.abs_diff(bottom) <= 2,
                "{src:?}: l={left} r={right} t={top} b={bottom}"
            );
        }
    }

    #[test]
    fn tall_diagrams_stay_sharp_at_their_shown_size() {
        let chain: String = (0..30)
            .map(|i| format!("  N{i} --> N{}\n", i + 1))
            .collect();
        let r = render(&job(&format!("flowchart TD\n{chain}"))).unwrap();
        let [w, h] = r.image.resolution();
        assert!(
            r.dims[1] > 2048 / 2,
            "the test needs a tall diagram: {:?}",
            r.dims
        );
        assert!(
            h as f32 >= r.dims[1] as f32 * 2.0 * 0.99 && w as f32 >= r.dims[0] as f32 * 1.98,
            "{w}x{h} for {:?} at 2 px per point",
            r.dims
        );
    }

    #[test]
    fn front_matter_title_and_theme_are_honoured() {
        let src = "---\ntitle: Order flow\nconfig:\n  theme: forest\n---\nflowchart LR\n  A[Cart] --> B[Pay]\n";
        let r = render(&job(src)).unwrap();
        let title = r
            .text
            .labels
            .iter()
            .find(|l| l.text == "Order flow")
            .expect("title");
        let cart = r
            .text
            .labels
            .iter()
            .find(|l| l.text == "Cart")
            .expect("node");
        assert!(
            title.rect.max.y < cart.rect.min.y && title.rect.min.y > 1.0,
            "{title:?}"
        );
        let plain = render(&job("flowchart LR\n  A[Cart] --> B[Pay]\n")).unwrap();
        assert_ne!(
            r.image.pixels()[r.image.width() * 30 + 3],
            plain.image.pixels()[0],
            "forest is a light theme"
        );
        let odd = "---\ntitle: a < b & \"c\"\nconfig:\n  themeVariables:\n    fontFamily: 'x\" onload=\"y'\n---\nflowchart LR\n  A --> B\n";
        let r = render(&job(odd)).expect("odd theme values still render");
        assert!(r.text.labels.iter().any(|l| l.text == "a < b & \"c\""));
    }

    #[test]
    fn dotted_edges_rank_their_target_below_the_source() {
        let src = "flowchart TD\n  A[Top] --> B[Mid]\n  B --> C[Low]\n  C -.-> D[Side]\n";
        let t = render(&job(src)).unwrap().text;
        let y = |s: &str| t.labels.iter().find(|l| l.text == s).unwrap().rect.min.y;
        assert!(y("Side") > y("Low"), "Side {} Low {}", y("Side"), y("Low"));
    }

    #[test]
    fn forward_edges_never_run_backwards() {
        let src = "flowchart TD\n  A[Christmas] -->|Get money| B(Go shopping)\n  B --> C{Let me think}\n  C -->|One| D[Laptop]\n  C -->|Two| E[iPhone]\n  C -->|Three| F[fa:fa-car Car]\n  D --> G[Store]\n  E --> G\n  F --> G\n";
        let t = render(&job(src)).unwrap().text;
        for e in &t.edges {
            assert!(
                e.points.windows(2).all(|w| w[1].y >= w[0].y - 1.0),
                "{} -> {}: {:?}",
                e.from,
                e.to,
                e.points
            );
        }
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(!render(&job("not a diagram at all")).unwrap_err().transient);
    }

    #[test]
    fn oversized_source_is_refused() {
        let e = render(&job(&"A-->B\n".repeat(MAX_LINES + 1))).unwrap_err();
        assert!(e.msg.contains("too large") && !e.transient);
    }

    #[test]
    fn diagram_cannot_read_files() {
        let dir = std::env::temp_dir().join(format!("iron-sheets-mermaid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("p.png");
        Pixmap::new(4, 4).unwrap().save_png(&png).unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><image href="{}" width="4" height="4"/></svg>"#,
            png.display()
        );
        let default = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
        assert!(
            !default.root().children().is_empty(),
            "control: the default resolver loads the file"
        );
        assert!(
            resvg::usvg::Tree::from_str(&svg, &usvg_options(fonts()))
                .unwrap()
                .root()
                .children()
                .is_empty()
        );
        assert!(
            rasterise(
                &svg,
                fonts(),
                (&job(""), None),
                (&[], (vec![], vec![])),
                (&[], &[], [vec![], vec![]])
            )
            .is_ok()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn label_boxes_lie_on_the_drawn_text() {
        for src in [
            "graph TD\n A-->B\n",
            "graph LR\n A-->B\n",
            "sequenceDiagram\n Alice->>Bob: Hi\n",
        ] {
            let mut j = job(src);
            j.ppp = 1.0;
            let r = render(&j).unwrap();
            let (sx, sy) = (
                r.image.resolution()[0] as f32 / r.text.size[0],
                r.image.resolution()[1] as f32 / r.text.size[1],
            );
            assert!(!r.text.labels.is_empty());
            for l in &r.text.labels {
                let (mut n, mut cx, mut cy) = (0.0, 0.0, 0.0);
                for y in (l.rect.min.y * sy) as usize
                    ..=((l.rect.max.y * sy) as usize).min(r.image.resolution()[1] - 1)
                {
                    for x in (l.rect.min.x * sx) as usize
                        ..=((l.rect.max.x * sx) as usize).min(r.image.resolution()[0] - 1)
                    {
                        let c = r.image.pixels()[y * r.image.resolution()[0] + x];
                        if c.r() > 180 && c.g() > 180 {
                            (n, cx, cy) = (n + 1.0, cx + x as f32, cy + y as f32);
                        }
                    }
                }
                assert!(n > 5.0, "{src:?}: no text pixels in {:?}", l.rect);
                let (dx, dy) = (
                    (cx / n / sx - l.rect.center().x).abs(),
                    (cy / n / sy - l.rect.center().y).abs(),
                );
                assert!(
                    dx < 5.0 && dy < 5.0,
                    "{src:?} {:?}: ink off the box by ({dx}, {dy})",
                    l.text
                );
            }
        }
    }

    #[cfg(feature = "d2")]
    fn d2(s: &str) -> Job {
        Job {
            syntax: Syntax::D2,
            ..job(s)
        }
    }

    #[cfg(feature = "d2")]
    fn ink(r: &Rendered, l: &Label) -> usize {
        let [w, h] = r.image.resolution();
        let (sx, sy) = (w as f32 / r.text.size[0], h as f32 / r.text.size[1]);
        let bg = r.image.pixels()[0];
        let (x0, x1) = (
            (l.rect.min.x * sx) as usize,
            ((l.rect.max.x * sx) as usize).min(w - 1),
        );
        let (y0, y1) = (
            (l.rect.min.y * sy) as usize,
            ((l.rect.max.y * sy) as usize).min(h - 1),
        );
        (y0..=y1)
            .flat_map(|y| (x0..=x1).map(move |x| y * w + x))
            .filter(|&i| r.image.pixels()[i] != bg)
            .count()
    }

    #[cfg(feature = "d2")]
    #[test]
    fn d2_renders_with_its_labels_drawn_as_text() {
        for dark in [true, false] {
            let mut j =
                d2("server: Web Server\ndb: Database {shape: cylinder}\nserver -> db: queries\n");
            j.dark = dark;
            let r = render(&j).unwrap();
            let texts: Vec<&str> = r.text.labels.iter().map(|l| l.text.as_str()).collect();
            for want in ["Web Server", "Database", "queries"] {
                assert!(texts.contains(&want), "{want} in {texts:?}");
            }
            for l in &r.text.labels {
                assert!(ink(&r, l) > 20, "{:?} is drawn (dark {dark})", l.text);
            }
            let server = r
                .text
                .labels
                .iter()
                .find(|l| l.text == "Web Server")
                .unwrap();
            let want = super::super::d2_render::bold_width("Web Server");
            assert!(
                (server.rect.width() - want).abs() < want * 0.03,
                "drawn in the font d2 measured with: {} vs {want}",
                server.rect.width()
            );
        }
    }

    #[test]
    fn paths_flatten_with_their_curves_and_transform() {
        let mut pb = resvg::tiny_skia::PathBuilder::new();
        pb.move_to(0.0, 0.0);
        pb.line_to(10.0, 0.0);
        pb.cubic_to(10.0, 5.0, 15.0, 10.0, 20.0, 10.0);
        pb.move_to(0.0, 20.0);
        pb.quad_to(5.0, 20.0, 5.0, 25.0);
        let path = pb.finish().unwrap();
        let subs = flatten(&path, Transform::from_translate(1.0, 2.0));
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[0].len(), 10);
        assert_eq!(subs[0][..2], [egui::pos2(1.0, 2.0), egui::pos2(11.0, 2.0)]);
        assert_eq!(subs[0][9], egui::pos2(21.0, 12.0));
        assert_eq!((subs[1].len(), subs[1][8]), (9, egui::pos2(6.0, 27.0)));
    }

    #[cfg(feature = "d2")]
    #[test]
    fn d2_animated_edges_become_flows_on_their_hidden_shaft() {
        let src = "a -> b: {style.animated: true}\nb -> c\nc <-> a: {style.animated: true}\n";
        for dark in [true, false] {
            let mut j = d2(src);
            j.dark = dark;
            let r = render(&j).unwrap();
            let solid = render(&Job {
                source: "a -> b\nb -> c\nc <-> a\n".into(),
                ..j
            })
            .unwrap();
            let f = &r.text.flows;
            assert_eq!(
                f.len(),
                3,
                "one forward, two halves of the two-way edge: {f:?}"
            );
            let [w, h] = r.image.resolution();
            let sx = w as f32 / r.text.size[0];
            let bg = r.image.pixels()[0];
            for fl in f {
                assert!(
                    fl.width > 0.5 && fl.dash[0] > 0.0 && fl.dash[1] > 0.0,
                    "{fl:?}"
                );
                assert_ne!(fl.color, bg, "{fl:?}");
                assert!(fl.speed != 0.0, "{fl:?}");
                assert!(
                    fl.points.iter().all(|p| p.x >= 0.0
                        && p.y >= 0.0
                        && p.x <= r.text.size[0]
                        && p.y <= r.text.size[1]),
                    "{fl:?}"
                );
                let mid = super::super::diagram::path_middle(&fl.points).unwrap();
                let i = (mid.y * sx) as usize * w + (mid.x * sx) as usize;
                assert!(
                    i < w * h && r.image.pixels()[i] == bg,
                    "shaft hidden at {mid:?}"
                );
                let near = (0..9).any(|k| {
                    let j = i + (k / 3) * w + k % 3 - w - 1;
                    solid.image.pixels().get(j).is_some_and(|p| *p != bg)
                });
                assert!(near, "the flow lies on the solid edge at {mid:?}");
            }
            assert!(f[1].speed * f[2].speed < 0.0, "the halves run apart: {f:?}");
            let fwd = f
                .iter()
                .find(|fl| fl.points[0].y < fl.points[fl.points.len() - 1].y - 20.0)
                .expect("a -> b runs down");
            let start = |t| {
                let d = super::super::diagram::flow_dashes(fwd, (egui::Pos2::ZERO, 1.0), t, &[]);
                d[1][0].distance(fwd.points[0])
            };
            let step = (fwd.dash[0] + fwd.dash[1]) * 0.2 / fwd.speed.abs();
            assert!(
                start(f64::from(step)) > start(0.0) + 0.1,
                "the dashes of a -> b move toward b: {} -> {}",
                start(0.0),
                start(f64::from(step))
            );
        }
        let sketch = "vars: {d2-config: {sketch: true}}\na -> b: {style.animated: true}\n";
        assert!(
            !render(&d2(sketch)).unwrap().text.flows.is_empty(),
            "sketch mode animates too"
        );
        assert!(render(&d2("a -> b\n")).unwrap().text.flows.is_empty());
    }

    #[cfg(feature = "d2")]
    #[test]
    fn d2_moving_icons_follow_their_connection_and_nothing_stays_at_the_origin() {
        let nodes = "direction: right\napi: Pricing API\ncache: \"Price cache\\n200 ms\" {width: 120}\ndb: \"Catalog DB\\n1200 ms\" {width: 120}\n";
        let r = render(&d2(&format!(
            "{nodes}api -> db: {{icon.style.animated: 1200ms}}\napi -> cache: {{icon.style.animated: 200ms}}\n"
        )))
        .unwrap();
        let plain = render(&d2(&format!("{nodes}api -> db\napi -> cache\n"))).unwrap();
        let mut times: Vec<[f32; 2]> = r
            .text
            .motions
            .iter()
            .map(|m| [m.travel, m.period])
            .collect();
        times.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(times, [[0.2, 0.2], [1.2, 1.2]], "{:?}", r.text.motions);
        for m in &r.text.motions {
            let (a, b) = (m.route[0], m.route[m.route.len() - 1]);
            assert!(
                b.x > a.x + 20.0,
                "the route runs right, api to the target: {m:?}"
            );
            assert!(
                m.route.iter().all(|p| p.x >= 0.0
                    && p.y >= 0.0
                    && p.x <= r.text.size[0]
                    && p.y <= r.text.size[1]),
                "{m:?}"
            );
            let c = m
                .shape
                .iter()
                .fold(egui::Vec2::ZERO, |s, p| s + p.to_vec2())
                / m.shape.len() as f32;
            assert!(
                m.shape.len() >= 3 && c.length() < 0.5,
                "the dot is centred on its spot: {m:?}"
            );
            assert_eq!(m.color.a(), 255, "{m:?}");
        }
        assert_eq!(
            r.text.size, plain.text.size,
            "no icon at the origin widens the diagram"
        );
        assert!(
            r.image.pixels() == plain.image.pixels(),
            "no static icon in the raster"
        );
        let rate = render(&d2("x -> y: {icon.style.animated: 2/s}\n")).unwrap();
        let [m] = rate.text.motions.as_slice() else {
            panic!("{:?}", rate.text.motions)
        };
        let len: f32 = m.route.windows(2).map(|w| w[0].distance(w[1])).sum();
        assert_eq!(m.period, 0.5);
        assert!((m.travel - len / 180.0).abs() < 0.01, "{m:?} over {len}");
        let stopped = render(&d2("x -> y: {icon.style.animated: 0/s}\n")).unwrap();
        let plain = render(&d2("x -> y\n")).unwrap();
        assert!(stopped.text.motions.is_empty());
        assert_eq!(stopped.text.size, plain.text.size);
        assert!(stopped.image.pixels() == plain.image.pixels());
    }

    #[cfg(feature = "d2")]
    #[test]
    fn d2_flows_leave_out_the_dashes_under_their_label() {
        let r = render(&d2("x -> y: a long label here {style.animated: true}\n")).unwrap();
        let f = &r.text.flows[0];
        let l = r
            .text
            .labels
            .iter()
            .find(|l| l.text == "a long label here")
            .expect("edge label");
        let hole = l.rect.expand(2.0);
        let mid_in = |d: &Vec<egui::Pos2>| {
            super::super::diagram::path_middle(d).is_some_and(|m| hole.contains(m))
        };
        let all = super::super::diagram::flow_dashes(f, (egui::Pos2::ZERO, 1.0), 0.0, &[]);
        assert!(all.iter().any(mid_in), "the label sits on the edge");
        let kept = super::super::diagram::flow_dashes(f, (egui::Pos2::ZERO, 1.0), 0.0, &[hole]);
        assert!(!kept.is_empty() && !kept.iter().any(mid_in));
    }

    #[cfg(feature = "d2")]
    #[test]
    fn d2_boards_are_listed_and_rendered_on_request() {
        let src = "a -> b\nlayers: {\n  detail: {\n    x -> y -> z\n  }\n}\nsteps: {\n  one: { s1 }\n  two: { s2 }\n}\n";
        let root = render(&d2(src)).unwrap();
        assert_eq!(
            root.text.boards,
            ["layers.detail", "steps.one", "steps.two"]
        );
        let texts = |r: &Rendered| {
            r.text
                .labels
                .iter()
                .map(|l| l.text.clone())
                .collect::<Vec<_>>()
        };
        assert!(
            texts(&root).contains(&"a".to_string()),
            "{:?}",
            texts(&root)
        );
        let mut j = d2(src);
        j.board = "layers.detail".into();
        let detail = render(&j).unwrap();
        assert!(
            texts(&detail).contains(&"z".to_string()),
            "{:?}",
            texts(&detail)
        );
        assert!(!texts(&detail).contains(&"a".to_string()));
        assert_eq!(detail.text.boards, root.text.boards);
        j.board = "steps.two".into();
        let two = texts(&render(&j).unwrap());
        assert!(
            two.contains(&"s1".to_string()) && two.contains(&"s2".to_string()),
            "steps inherit: {two:?}"
        );
        j.board = "layers.gone".into();
        assert_eq!(
            texts(&render(&j).unwrap()),
            texts(&root),
            "an unknown board shows the root"
        );
    }

    #[cfg(feature = "d2")]
    #[test]
    fn d2_layout_engines_and_errors() {
        for engine in ["dagre", "elk", "tala"] {
            let src = format!("vars: {{d2-config: {{layout-engine: {engine}}}}}\na -> b -> c\n");
            assert!(render(&d2(&src)).is_ok(), "{engine}");
        }
        let e = render(&d2("vars: {d2-config: {layout-engine: nope}}\na -> b\n")).unwrap_err();
        assert!(!e.transient && e.msg.contains("nope"), "{}", e.msg);
        let e = render(&d2("x: {\n")).unwrap_err();
        assert!(!e.transient && !e.msg.is_empty());
    }

    #[cfg(feature = "d2")]
    #[test]
    fn a_cancelled_d2_layout_stops_soon() {
        let src: String = (0..300)
            .map(|i| {
                format!(
                    "n{i} -> n{}\nn{i} -> n{}\n",
                    (i * 7 + 1) % 300,
                    (i * 13 + 5) % 300
                )
            })
            .collect();
        let src = format!("vars: {{d2-config: {{layout-engine: tala}}}}\n{src}");
        let cancel = Cancel::new();
        let stop = cancel.clone();
        let t = std::time::Instant::now();
        let worker = std::thread::Builder::new()
            .stack_size(STACK)
            .spawn(move || super::super::d2_render::svg(&d2(&src), &stop).err())
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        cancel.expire();
        let e = worker.join().unwrap();
        eprintln!("cancelled after {:?}: {e:?}", t.elapsed());
        assert!(e.is_some(), "a cancelled layout is an error");
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "stopped after {:?}",
            t.elapsed()
        );
    }

    #[cfg(feature = "d2")]
    #[test]
    #[ignore = "perf: cargo test --profile perf --features d2 d2_render_times -- --ignored --nocapture"]
    fn d2_render_times() {
        for n in [3usize, 50, 300] {
            let src: String = (0..n)
                .map(|i| format!("n{i} -> n{}: e{i}\n", (i * 7 + 1) % n))
                .collect();
            let j = d2(&src);
            let mut best = (f64::MAX, f64::MAX);
            for _ in 0..5 {
                let t = std::time::Instant::now();
                let d = super::super::d2_render::svg(&j, &Cancel::new()).unwrap();
                let a = t.elapsed().as_secs_f64() * 1e3;
                let t = std::time::Instant::now();
                rasterise(
                    &d.svg,
                    fonts(),
                    (&j, None),
                    (&[], (vec![], vec![])),
                    (&d.speeds, &d.icons, [d.boards, vec![]]),
                )
                .unwrap();
                let b = t.elapsed().as_secs_f64() * 1e3;
                best = (best.0.min(a), best.1.min(b));
            }
            eprintln!(
                "d2 elk {n} nodes: svg {:.1} ms + raster {:.1} ms",
                best.0, best.1
            );
        }
    }

    #[test]
    fn a_missing_trailing_newline_changes_nothing() {
        let texts = |s: &str| {
            render(&job(s))
                .unwrap()
                .text
                .labels
                .iter()
                .map(|l| l.text.clone())
                .collect::<Vec<_>>()
        };
        for b in [
            "graph TD\n A[Start]-->B[End]",
            "flowchart LR\n A-->B\n B-->C[Done]",
        ] {
            assert_eq!(texts(b), texts(&format!("{b}\n")), "{b:?}");
        }
    }

    fn label(t: &DiagramText, s: &str) -> egui::Rect {
        let l = t.labels.iter().find(|l| l.text == s);
        l.unwrap_or_else(|| panic!("{s:?} in {:?}", t.labels)).rect
    }

    #[test]
    fn every_message_of_a_sequence_diagram_is_drawn() {
        let src = "sequenceDiagram\n  A->>B: solid\n  B-->>A: dotted\n  A-)B: async\n  B--)A: late\n  A-xB: lost\n  A<<->>B: both\n";
        let t = render(&job(src)).unwrap().text;
        let mut y = 0.0;
        for m in ["solid", "dotted", "async", "late", "lost", "both"] {
            let r = label(&t, m);
            assert!(r.min.y > y, "{m} is below the message before it");
            y = r.min.y;
        }
        let ends: Vec<_> = t
            .edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str()))
            .collect();
        let (ab, ba) = (("A", "B"), ("B", "A"));
        assert_eq!(ends, [ab, ba, ab, ba, ab, ab]);
        for e in &t.edges {
            let right = e.points[e.points.len() - 1].x > e.points[0].x;
            assert_eq!(right, e.from == "A", "{e:?} runs to its receiver");
        }
    }

    #[test]
    fn common_syntax_is_not_rejected() {
        for (src, want) in [
            ("sequenceDiagram\n  A->>+B: go\n  B-->>-A: done\n", "done"),
            (
                "sequenceDiagram\n  A->>B: hi\n  create participant C\n  B->>C: new\n",
                "new",
            ),
            (
                "classDiagram\n  class Shape {\n    <<interface>>\n    +draw() void\n  }\n",
                "Shape",
            ),
            (
                "flowchart LR\n  A@{ shape: diam, label: \"Pick\" } --> B\n",
                "Pick",
            ),
            (
                "---\nconfig:\n  look: handDrawn\n---\nflowchart LR\n  A[Sketch] --> B\n",
                "Sketch",
            ),
            (
                "---\nconfig:\n  layout: elk\n---\nflowchart LR\n  A[Elk] --> B\n",
                "Elk",
            ),
            ("flowchart-elk LR\n  A[Old elk] --> B\n", "Old elk"),
        ] {
            let t = render(&job(src)).unwrap_or_else(|e| panic!("{src}: {}", e.msg));
            label(&t.text, want);
        }
    }

    #[test]
    fn what_is_not_drawn_is_named() {
        let mut wrong = Vec::new();
        for (src, want) in [
            (
                "flowchart TD\n  B[fa:fa-car Car] --> C\n",
                &["fa:fa-car"][..],
            ),
            (
                "flowchart TD\n  A@{ img: \"https://a.b/c.png\", label: \"P\" } --> C\n",
                &["https://a.b/c.png"],
            ),
            (
                "flowchart TD\n  A@{ icon: \"fa:user\", label: \"P\" } --> C\n",
                &["fa:user"],
            ),
            (
                "flowchart TD\n  A[\"<img src='x.png' /> hi\"] --> C\n",
                &["<img src='x.png' />"],
            ),
            (
                "mindmap\n  root((m))\n    X\n    ::icon(fa fa-book)\n",
                &["fa fa-book"],
            ),
            (
                "---\ntitle: T\n---\ngitGraph\n  commit id: \"1\"\n  commit id: \"1\"\n",
                &["commit id: \"1\""],
            ),
            (
                "flowchart LR\n  subgraph one\n    a\n  end\n  subgraph two\n    a\n    b\n  end\n",
                &["a (two)"],
            ),
            (
                "classDiagram\n  class Dog {\n    name\n  }\n  Animal <|-- Dog\n  Dog\n  Duck\n",
                &["Duck"],
            ),
            (
                "C4Dynamic\n  Person(a, \"A\")\n  System(b, \"B\")\n  Rel(a, b, \"first\")\n  Rel(a, b, \"second\")\n",
                &["Rel(a, b, \"first\")"],
            ),
            (
                "sequenceDiagram\n  participant A\n  link A: Docs @ https://a.b/c\n  A->>A: self\n",
                &["A: Docs"],
            ),
            (
                "flowchart\n  %% fa:fa-car\n  A --> B\n  style Q fill:#f00\n",
                &[],
            ),
            ("sequenceDiagram\n  A->>B: use fa:fa-car\n", &[]),
            (
                "C4Dynamic\n  Person(a, \"A\")\n  System(b, \"B\")\n  Rel(a, b, \"first\")\n  Rel(b, a, \"back\")\n",
                &[],
            ),
            ("architecture-beta\n  service db(database)[Database]\n", &[]),
            (
                "sequenceDiagram\n  participant A\n  Link A: Docs @ https://a.b/c\n  A->>A: self\n",
                &["A: Docs"],
            ),
            (
                "sequenceDiagram\n  link ->> B: hi\n  links ->> B: hi\n",
                &[],
            ),
            (
                "C4Context\n  Person(a, \"A\")\n  System(b, \"B\")\n  Rel(a, b, \"first\")\n  Rel_Back(a, b, \"second\")\n",
                &["Rel(a, b, \"first\")"],
            ),
            (
                "flowchart LR\n  subgraph one\n    a\n  end\n  subgraph two\n    b --> a\n    a --> b\n    b --> a[Text]\n  end\n",
                &[],
            ),
            (
                "flowchart LR\n  subgraph one\n    a\n  end\n  subgraph My group\n    a:::hot\n    b\n  end\n  subgraph x[Third one]\n    a[Text]\n  end\n",
                &["a (My group)", "a (Third one)"],
            ),
            (
                "sequenceDiagram\n  A->>B: <img src='x.png' /> hi\n  Note over A: <img src='y.png'>\n",
                &[],
            ),
            ("pie\n  \"<img src='x.png' /> hi\" : 1\n", &[]),
            (
                "classDiagram\n  A --> B : <img src='x.png' /> hi\n",
                &["<img src='x.png' />"],
            ),
            (
                "stateDiagram-v2\n  A --> B : <img src='x.png' /> hi\n",
                &["<img src='x.png' />"],
            ),
        ] {
            let got = &render(&job(src)).unwrap().text.notes;
            if got != want {
                wrong.push(format!("{src}{got:?} instead of {want:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    }

    #[test]
    fn links_open_the_address_as_written() {
        let link = |src: &str| {
            let t = render(&job(src)).unwrap().text;
            t.labels
                .iter()
                .find(|l| l.text == "Go")
                .unwrap()
                .link
                .clone()
        };
        for u in [
            "https://a.b/?q=x%26y",
            "https://a.b/C%23?next=https%3A%2F%2Fc.d%3Fe%3D1%26f",
            "C%23.md",
            "Notes\\new.md",
        ] {
            for src in [
                format!("flowchart LR\n  Go --> B\n  click Go \"{u}\"\n"),
                format!("classDiagram\n  class Go\n  link Go \"{u}\"\n"),
                format!("stateDiagram-v2\n  Go --> B\n  click Go href \"{u}\"\n"),
            ] {
                assert_eq!(link(&src), Some(Link::Url(u.into())), "{src}");
            }
        }
        for u in [
            "javascript:alert(1)",
            " JavaScript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,x",
        ] {
            assert_eq!(
                link(&format!("flowchart LR\n  Go --> B\n  click Go \"{u}\"\n")),
                None,
                "{u}"
            );
        }
    }

    #[test]
    fn a_transparent_background_stays_transparent_and_uncropped() {
        let pixel = |c: &str| {
            let r = render(&job(&format!(
                "%%{{init: {{\"themeVariables\": {{\"background\": \"{c}\"}}}}}}%%\nflowchart LR\n  A --> B\n"
            )))
            .unwrap();
            (r.image.pixels()[0].to_array(), r.dims)
        };
        let opaque = pixel("#102030");
        assert_eq!(opaque.0, [0x10, 0x20, 0x30, 255]);
        assert_eq!(pixel("transparent"), ([0, 0, 0, 0], opaque.1));
        assert_eq!(pixel("#ff000080").0, [128, 0, 0, 128]);
    }

    #[test]
    fn a_formula_in_a_note_link_keeps_its_name() {
        let t = render(&job(
            "flowchart LR\n  A[\"My $$x$$\"] --> B\n  class A internal-link\n",
        ))
        .unwrap()
        .text;
        assert_eq!(t.labels[0].link, Some(Link::Note("My $$x$$".into())));
    }

    #[test]
    fn start_and_end_arrows_of_a_state_diagram_find_their_lines() {
        let src = "stateDiagram-v2\n  my_start --> B: to C\n  [*] --> my_start\n  B --> [*]\n  my_start --> C\n  state D {\n    [*] --> d\n  }\n";
        let t = render(&job(src)).unwrap().text;
        let ends: Vec<_> = t.edges.iter().map(|e| (&*e.from, &*e.to)).collect();
        let lines = super::super::diagram::edge_lines(src, ends.iter().copied());
        let mut got: Vec<_> = lines
            .into_iter()
            .zip(ends)
            .map(|(l, (from, to))| (l.map(|l| l.0), from, to))
            .collect();
        got.sort();
        let want = [
            (Some(1), "my_start", "B"),
            (Some(2), "[*]", "my_start"),
            (Some(3), "B", "[*]"),
            (Some(4), "my_start", "C"),
            (Some(6), "[*]", "d"),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn class_and_state_links_are_followed() {
        for (src, name) in [
            (
                "classDiagram\n  class Shape\n  link Shape \"https://a.b/c\"\n",
                "Shape",
            ),
            (
                "stateDiagram-v2\n  Idle --> Run\n  click Idle href \"https://a.b/c\"\n",
                "Idle",
            ),
        ] {
            let t = render(&job(src)).unwrap().text;
            let l = t.labels.iter().find(|l| l.text == name).unwrap();
            assert_eq!(l.link, Some(Link::Url("https://a.b/c".into())), "{src}");
        }
    }

    #[test]
    fn a_longer_edge_pushes_its_target_further() {
        let t = render(&job("flowchart TD\n  A --> B\n  A ----> C\n"))
            .unwrap()
            .text;
        let (b, c) = (label(&t, "B"), label(&t, "C"));
        assert!(c.min.y > b.max.y + 20.0, "B {b:?} C {c:?}");
    }

    #[test]
    fn a_syntax_error_names_its_line() {
        let e = render(&job("flowchart TD\n  A --> B\n  B --> [[\n")).unwrap_err();
        assert!(e.msg.starts_with("line 3: "), "{}", e.msg);
        let e = render(&job(
            "---\ntitle: x\n---\nsequenceDiagram\n  A->>B: hi\n  ???\n",
        ));
        let e = e.unwrap_err();
        assert!(e.msg.starts_with("line 6: "), "{}", e.msg);
    }

    #[test]
    fn theme_variables_and_spacing_are_honoured() {
        let color = |src: &str, c: [u8; 3]| {
            let img = render(&job(src)).unwrap().image;
            img.pixels()
                .iter()
                .filter(|p| p.to_array()[..3] == c)
                .count()
                > 200
        };
        let body = "flowchart LR\n  A[One] --> B[Two]\n";
        let front = "---\nconfig:\n  themeVariables:\n    mainBkg: '#12ab34'\n---\n";
        let init = "%%{init: {\"themeVariables\": {\"mainBkg\": \"#12ab34\"}}}%%\n";
        let primary = front.replace("mainBkg", "primaryColor");
        for head in [front, init, &primary] {
            assert!(
                color(&format!("{head}{body}"), [0x12, 0xab, 0x34]),
                "{head}"
            );
        }
        let gap = |n: u32| {
            let src = format!("---\nconfig:\n  flowchart:\n    rankSpacing: {n}\n---\n{body}");
            let t = render(&job(&src)).unwrap().text;
            label(&t, "Two").min.x - label(&t, "One").max.x
        };
        assert!(gap(160) > gap(40) + 60.0, "{} {}", gap(160), gap(40));
    }

    #[test]
    fn hostile_diagrams_end_in_time_without_a_crash() {
        let dense: String = (0..1900)
            .map(|i| format!("  n{} --> n{}\n", i * 7 % 400, i * 13 % 397))
            .collect();
        let nested = format!(
            "flowchart TD\n{}{}",
            "subgraph\n".repeat(900),
            "end\n".repeat(900)
        );
        let deep: String = (1..300)
            .map(|i| format!("{}n{i}\n", " ".repeat(i)))
            .collect();
        for (name, src, want) in [
            (
                "dense",
                format!("flowchart TD\n{dense}"),
                "max_layout_work_units",
            ),
            ("nested", nested, "max_model_nesting_depth"),
            (
                "brackets",
                format!("flowchart TD\n A{}", "[".repeat(50_000)),
                "line 2: ",
            ),
            (
                "long label",
                format!("flowchart TD\n A[{}]", "x".repeat(60_000)),
                "drawn",
            ),
            (
                "mindmap",
                format!("mindmap\n{deep}"),
                "max_model_nesting_depth",
            ),
            (
                "binary",
                "flowchart TD\n A\u{0}\u{202e}\u{fffd}-->\u{1f600}".into(),
                "line 2: ",
            ),
            (
                "wide gantt",
                "gantt\n dateFormat YYYY\n a :0001, 9999\n".into(),
                "drawn",
            ),
        ] {
            let t = std::time::Instant::now();
            let r = render(&job(&src));
            let what = r.map_or_else(|e| e.msg, |r| format!("drawn {:?}", r.dims));
            eprintln!(
                "{name}: {:?} {}",
                t.elapsed(),
                what.lines().next().unwrap_or_default()
            );
            assert!(t.elapsed() < TIMEOUT + Duration::from_secs(2), "{name}");
            assert!(what.contains(want), "{name}: {what}");
        }
    }
}
