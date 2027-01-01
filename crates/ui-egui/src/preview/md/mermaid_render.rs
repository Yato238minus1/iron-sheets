use super::mermaid::{DiagramText, Edge, Fail, Job, Label, Link, Rendered, Syntax, fail};
use super::mermaid_svg::Node;
use super::svgfonts::fonts;
use egui::ColorImage;
use resvg::tiny_skia::{Color, Pixmap, Transform};
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(10);
const TOUR_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 100 } else { 7 });
const AFTER_TOUR: Duration = Duration::from_secs(3);
const MAX_PIXELS: f32 = 8.0 * 1024.0 * 1024.0;
const ZOOM_SIDE: f32 = crate::tiles::ZOOM_SIDE as f32;
const ZOOM_PIXELS: f32 = crate::tiles::ZOOM_PIXELS;
const MAX_LABELS: usize = 600;
const STACK: usize = 16 << 20;
const D2_STACK: usize = 64 << 20;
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
    fn child(&self) -> Self {
        Self
    }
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

pub(super) fn usvg_options(
    fonts: Arc<resvg::usvg::fontdb::Database>,
) -> resvg::usvg::Options<'static> {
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

pub(super) fn safe_url(u: &str) -> bool {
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
                None => (n.internal && !label.is_empty()).then(|| Link::Note(label.clone(), None)),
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
                    line: None,
                });
            }
            _ => {}
        }
    }
}

pub(super) fn in_reading_order(v: &mut [Label]) {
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
}

fn labels(
    tree: &resvg::usvg::Tree,
    nodes: &[NodeBox],
    anchors: &[Option<egui::Pos2>],
) -> Vec<Label> {
    let mut v = Vec::new();
    collect_labels(tree.root(), (nodes, anchors), &mut v);
    in_reading_order(&mut v);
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
            (
                Edge {
                    from,
                    to,
                    points,
                    at: None,
                },
                e.label.map(pos),
            )
        })
        .unzip()
}

fn raster_scale(job: &Job, nw: f32, nh: f32) -> f32 {
    match job.px_w {
        Some(px) => (px / nw)
            .min(ZOOM_SIDE / nw)
            .min(ZOOM_SIDE / nh)
            .min((ZOOM_PIXELS / (nw * nh)).sqrt()),
        None => ((job.w_pts / nw).min(1.0) * job.ppp)
            .min(ZOOM_SIDE / nw)
            .min(ZOOM_SIDE / nh)
            .min((MAX_PIXELS / (nw * nh)).sqrt()),
    }
}

fn rasterise(
    svg: &str,
    fonts: Arc<resvg::usvg::fontdb::Database>,
    (job, background): (&Job, Option<Color>),
    (nodes, (mut edges, anchors)): (&[NodeBox], Edges),
    notes: Vec<String>,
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
    let scale = raster_scale(job, nw, nh);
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
    let text = Arc::new(DiagramText {
        size: [nw, nh],
        labels,
        edges,
        notes,
        ..Default::default()
    });
    Ok(Rendered {
        dims: [nw.ceil() as u32, nh.ceil() as u32],
        image,
        text,
        extras: Default::default(),
    })
}

fn render_now(job: &Job, fonts: Arc<resvg::usvg::fontdb::Database>) -> Result<Rendered, String> {
    let s = super::mermaid_svg::scene(&job.source, job.dark, fonts.clone(), TIMEOUT)?;
    rasterise(
        &s.svg,
        fonts,
        (job, s.background),
        (&node_boxes(s.nodes), edges(s.edges)),
        s.notes,
    )
}

#[cfg(feature = "d2")]
fn render_d2(job: &Job, cancel: (&Cancel, &Cancel)) -> Result<Rendered, Fail> {
    super::d2_picture::render(job, cancel, |[w, h]| raster_scale(job, w, h))
}

#[cfg(not(feature = "d2"))]
fn render_d2(_: &Job, _: (&Cancel, &Cancel)) -> Result<Rendered, Fail> {
    Err(fail(iron_sheets_app_core::i18n::tr(
        "D2 is not built in (cargo feature `d2`)",
    )))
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
        files: Vec::new(),
    };
    let fonts = (job.syntax == Syntax::Mermaid).then(fonts);
    if STUCK.load(Ordering::SeqCst) >= MAX_STUCK {
        return Err(transient("too many diagrams still rendering"));
    }
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(AtomicU8::new(RUNNING));
    let cancel = new_cancel();
    let tour = cancel.child();
    let (owned, st) = (job.clone(), state.clone());
    let stop = (cancel.clone(), tour.clone());
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-mermaid".into())
        .stack_size(match job.syntax {
            Syntax::D2 => D2_STACK,
            Syntax::Mermaid => STACK,
        })
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match fonts {
                Some(fonts) => render_now(&owned, fonts).map_err(fail),
                None => render_d2(&owned, (&stop.0, &stop.1)),
            }))
            .unwrap_or_else(|_| {
                Err(fail(match owned.syntax {
                    Syntax::D2 => "the renderer crashed (restart iron sheets if this repeats)",
                    Syntax::Mermaid => "the renderer crashed",
                }))
            });
            let _ = tx.send(r);
            if st.swap(ENDED, Ordering::SeqCst) == TIMED_OUT {
                STUCK.fetch_sub(1, Ordering::SeqCst);
            }
        });
    if spawned.is_err() {
        return Err(transient("could not start the render thread"));
    }
    let reply = rx.recv_timeout(TOUR_TIMEOUT).or_else(|_| {
        tour.expire();
        rx.recv_timeout(AFTER_TOUR)
    });
    match reply {
        Ok(r) => {
            if let Ok(r) = &r {
                super::mermaid_cache::store(job, r);
            }
            r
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
            context: Default::default(),
        }
    }

    #[test]
    fn flowchart_renders_and_scales() {
        let r = render(&job("flowchart LR\n A-->B")).unwrap();
        assert!(r.dims[0] > 20 && r.image.resolution()[0] as u32 >= r.dims[0]);
    }

    #[test]
    fn a_mermaid_diagram_gets_its_fonts_before_its_time_starts() {
        use super::super::svgfonts::ASKED;
        ASKED.set(0);
        render(&job("flowchart LR\n Fonts-->First")).unwrap();
        assert_eq!(ASKED.get(), 1, "asked for on this thread, not on its own");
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
        assert_eq!(t.labels[2].link, Some(Link::Note("My Note".into(), None)));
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
                vec![]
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
        assert_eq!(t.labels[0].link, Some(Link::Note("My $$x$$".into(), None)));
    }

    #[test]
    fn a_note_with_a_hash_in_its_name_is_linked_by_its_whole_name() {
        use super::super::diagram::link_span;
        use super::super::layout::LinkAction;
        use iron_sheets_md::model::LinkTarget;
        let src = "flowchart LR\n  A[\"C#\"] --> B[\"Issue #12\"]\n  class A,B internal-link\n";
        let t = render(&job(src)).unwrap().text;
        assert_eq!(t.labels.len(), 2);
        for (l, name) in t.labels.iter().zip(["C#", "Issue #12"]) {
            let span = link_span(l.link.as_ref().unwrap()).unwrap();
            assert_eq!(span.tip, name);
            let whole = LinkTarget::Wiki {
                note: name.into(),
                heading: None,
                block: None,
            };
            assert!(matches!(span.action, LinkAction::Target(t) if t == whole));
        }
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
                "longer than 10000",
            ),
            (
                "longest label",
                format!("flowchart TD\n A[{}]", "x".repeat(10_000)),
                "drawn",
            ),
            (
                "many entities",
                format!("flowchart TD\n A[{}]", "&".repeat(3_000)),
                "drawn",
            ),
            (
                "long wrapped label",
                format!("flowchart TD\n A[{}]", "word ".repeat(10_000)),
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
