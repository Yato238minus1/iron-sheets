use super::super::d2_tags::{caption, line_width, points};
use super::super::diagram::{path_at, spot_tip};
use super::super::mermaid::{Context, Syntax};
use super::super::mermaid_render;
use super::motion::rests_as_still;
use super::*;
use egui::Vec2;
use iron_sheets_core::index::Index;
use parking_lot::RwLock;
use std::collections::BTreeMap;

#[path = "d2_newer_tests.rs"]
mod newer;

pub(super) fn job(src: &str) -> Job {
    Job {
        syntax: Syntax::D2,
        source: src.into(),
        dark: false,
        w_pts: 4096.0,
        ppp: 1.0,
        px_w: None,
        board: String::new(),
        context: Context {
            motion: true,
            ..Default::default()
        },
    }
}

pub(super) fn still(src: &str) -> Job {
    let mut j = job(src);
    j.context.motion = false;
    j
}

pub(super) fn draw(j: &Job) -> Rendered {
    match mermaid_render::render(j) {
        Ok(r) => r,
        Err(e) => panic!("{}\n{}", e.msg, j.source),
    }
}

#[test]
fn labels_are_in_reading_order_on_every_board_of_a_film() {
    let src = "vars: {d2-config: {animate-interval: 500}}\ndirection: up\na: First\nb: Second\na -> b\nsteps: {1: {c: Third; b -> c}}";
    assert_eq!(texts(&draw(&still(src)).text), ["Second", "First"]);
    let r = draw(&job(src));
    assert_eq!(texts(&r.text), ["Second", "First"]);
    let film = r.extras.film.unwrap();
    assert_eq!(texts(&film.text(1)), ["Third", "Second", "First"]);
}

#[test]
fn only_a_link_to_a_board_that_exists_is_a_board_link() {
    let links = |src: &str| {
        let t = draw(&still(src)).text;
        t.spots.iter().map(|s| s.link.clone()).collect::<Vec<_>>()
    };
    let file = |f: &str| Some(Link::Url(f.into()));
    assert_eq!(links("a.link: root.md"), [file("root.md")]);
    assert_eq!(
        links("a.link: root.md\nb.link: layers.x\nc.link: root.layers.no\nlayers: {x: {d}}"),
        [file("root.md"), Some(Link::Board("layers.x".into())), None]
    );
}

pub(super) fn save(name: &str, img: &ColorImage) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots");
    let _ = std::fs::create_dir_all(&dir);
    let [w, h] = img.resolution();
    let px: Vec<u8> = img.pixels().iter().flat_map(Color32::to_array).collect();
    let img = image::RgbaImage::from_raw(w as u32, h as u32, px).unwrap();
    img.save(dir.join(format!("d2-{name}.png"))).unwrap();
}

pub(super) fn texts(t: &DiagramText) -> Vec<&str> {
    t.labels.iter().map(|l| l.text.as_str()).collect()
}

pub(super) fn ink(img: &ColorImage, size: [f32; 2], r: Rect) -> usize {
    let [w, h] = img.resolution();
    let (sx, sy) = (w as f32 / size[0], h as f32 / size[1]);
    let at = |x: f32, y: f32| {
        let (x, y) = ((x * sx) as usize, (y * sy) as usize);
        img.pixels()[y.min(h - 1) * w + x.min(w - 1)]
    };
    let bg = at(r.min.x - 1.0, r.min.y - 1.0);
    let step = |a: f32, b: f32| (0..=((b - a) as usize)).map(move |i| a + i as f32);
    step(r.min.y, r.max.y)
        .flat_map(|y| step(r.min.x, r.max.x).map(move |x| (x, y)))
        .filter(|&(x, y)| at(x, y) != bg)
        .count()
}

pub(super) fn changed(a: &ColorImage, b: &ColorImage, size: [f32; 2]) -> Option<Rect> {
    assert_eq!(a.resolution(), b.resolution());
    let [w, h] = a.resolution();
    let k = vec2(size[0] / w as f32, size[1] / h as f32);
    let mut r = Rect::NOTHING;
    for (i, (p, q)) in a.pixels().iter().zip(b.pixels()).enumerate() {
        if p != q {
            let at = pos2((i % w) as f32 * k.x, (i / w) as f32 * k.y);
            r = r.union(Rect::from_min_size(at, k));
        }
    }
    r.is_positive().then_some(r)
}

pub(super) const PIXEL: &str = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI4IiBoZWlnaHQ9IjgiPjxjaXJjbGUgY3g9IjQiIGN5PSI0IiByPSI0IiBmaWxsPSIjZDAyMDYwIi8+PC9zdmc+";

const GALLERY: &[(&str, &str, &[&str])] = &[
    (
        "shapes",
        "a: Rect {shape: rectangle}\nb: Square {shape: square}\nc: Page {shape: page}\nd: Para {shape: parallelogram}\ne: Doc {shape: document}\nf: Cyl {shape: cylinder}\ng: Queue {shape: queue}\nh: Pack {shape: package}\ni: Step {shape: step}\nj: Call {shape: callout}\nk: Stored {shape: stored_data}\nl: Person {shape: person}\nm: Dia {shape: diamond}\nn: Oval {shape: oval}\no: Circle {shape: circle}\np: Hex {shape: hexagon}\nq: Cloud {shape: cloud}\nr: C4 {shape: c4-person}\n",
        &["Rect", "Para", "Person", "C4", "Cloud", "Stored"],
    ),
    (
        "tables",
        "users: {\n  shape: sql_table\n  id: int {constraint: primary_key}\n  name: string\n}\nposts: {\n  shape: sql_table\n  id: int\n  owner: int {constraint: foreign_key}\n}\nposts.owner -> users.id\nC: {\n  shape: class\n  +name: string\n  -run(a int): bool\n}\n",
        &["users", "owner", "C", "PK"],
    ),
    (
        "sequence",
        "shape: sequence_diagram\nalice: Alice\nbob: Bob\nalice -> bob: hello\nbob -> alice: hi {style.stroke-dash: 5}\ngroup: Chat {\n  alice -> bob.t: work\n  bob.t: note here\n}\n",
        &["Alice", "Bob", "hello", "Chat"],
    ),
    (
        "grid",
        "g: Grid {\n  grid-rows: 2\n  grid-gap: 10\n  one; two; three; four\n}\n",
        &["Grid", "one", "four"],
    ),
    (
        "text",
        "md: |md\n  # Title\n  Some **bold** words and `code`\n|\ntex: |latex \\frac{a}{b} |\ncode: |go\n  func main() {}\n|\n",
        &["Title"],
    ),
    (
        "styles",
        "a: A {style: {fill: \"#fde\"; stroke: red; stroke-width: 4; border-radius: 8; shadow: true; opacity: 0.6}}\nb: B {style.3d: true}\nc: C {style.multiple: true}\nd: D {style.double-border: true}\ne: E {style.fill-pattern: dots}\nf: F {style.fill: \"linear-gradient(#f69d3c, #3f87a6)\"}\ng: G {style: {font: mono; bold: false; italic: true; underline: true; text-transform: uppercase; font-size: 28}}\na -> b: x {source-arrowhead: 1 {shape: diamond}; target-arrowhead: * {shape: cf-many}}\n",
        &["A", "F", "x", "1", "*"],
    ),
    (
        "sketch",
        "vars: {d2-config: {sketch: true}}\na: Hand {style.fill-pattern: lines}\na -> b: drawn\n",
        &["Hand", "drawn"],
    ),
    (
        "terminal",
        "vars: {d2-config: {theme-id: 300}}\nx: Hello\nx -> y: there\n",
        &["HELLO", "THERE"],
    ),
    (
        "overrides",
        "vars: {d2-config: {theme-overrides: {B1: \"#2E7D32\"; B6: \"#C8E6C9\"}; pad: 60}}\nx -> y\n",
        &["x", "y"],
    ),
    (
        "near",
        "title: Big Title {near: top-center; shape: text; style.font-size: 30}\nx -> y\nx.note: Side {near: y}\n",
        &["Big Title", "x"],
    ),
    (
        "tala",
        "vars: {d2-config: {layout-engine: tala}}\na -> b -> c\na -> c: direct\n",
        &["a", "c", "direct"],
    ),
    (
        "dagre",
        "vars: {d2-config: {layout-engine: dagre}}\na -> b -> c\na -> c: direct\n",
        &["a", "c", "direct"],
    ),
    (
        "notes",
        "a: Aaa {annotation: Look {shape: circle}}\na -> b: go {annotation: slow {shape: trace}}\nannotation: A caption with [the last](b)\n",
        &["Aaa", "Look", "slow", "A caption with"],
    ),
    (
        "legend",
        "vars: {\n  d2-legend: {\n    a: Service {shape: hexagon}\n    a -> b: Calls {style.stroke: red}\n  }\n}\nx: X\nx -> y\n",
        &["X", "Service", "Calls"],
    ),
];

#[test]
fn everything_in_the_tour_is_drawn_like_the_librarys_own_png() {
    let mut gallery: Vec<(&str, String, &[&str])> = GALLERY
        .iter()
        .map(|(n, s, t)| (*n, (*s).to_string(), *t))
        .collect();
    gallery.push((
        "icons",
        format!("a: With {{icon: \"{PIXEL}\"}}\nb: Pic {{shape: image; icon: \"{PIXEL}\"}}\na -> b: {{icon: \"{PIXEL}\"}}\nc: Cont {{icon: \"{PIXEL}\"; icon.near: bottom-right; x}}\n"),
        &["With", "Pic", "Cont"],
    ));
    for (name, src, want) in gallery {
        for dark in [false, true] {
            let mut j = still(&src);
            j.dark = dark;
            let r = draw(&j);
            save(
                &format!("{name}-{}", if dark { "dark" } else { "light" }),
                &r.image,
            );
            let t = texts(&r.text);
            for w in want {
                assert!(t.iter().any(|t| t.contains(w)), "{name}: {w} in {t:?}");
            }
            for l in &r.text.labels {
                let n = ink(&r.image, r.text.size, l.rect);
                assert!(
                    n > 3,
                    "{name}: {:?} is not under its box {:?}",
                    l.text,
                    l.rect
                );
            }
        }
        for dark in [false, true] {
            let none = NoteFiles::new(&Context::default());
            let files: Arc<dyn Files> = Arc::new(none);
            let view = View {
                dark,
                ..Default::default()
            };
            d2_render::REFERENCE.set(true);
            let d = d2_render::compile_undressed(&src, view, &files).unwrap();
            let png = d.reference.as_deref().expect("the library's own picture");
            let want = image::load_from_memory(png).unwrap().into_rgba8();
            let player = Player::new(&d, &Default::default()).unwrap();
            let got = player.paint(0, want.width()).unwrap();
            assert_eq!(got.size, [want.width() as usize, want.height() as usize]);
            let off = got
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(want.as_raw().as_chunks::<4>().0)
                .filter(|(a, b)| a.iter().zip(b.iter()).any(|(a, b)| a.abs_diff(*b) > 2))
                .count();
            let share = off as f64 / f64::from(want.width() * want.height());
            assert!(share < 0.001, "{name}: {off} pixels differ ({share:.4})");
        }
    }
}

#[test]
fn a_plain_diagram_has_the_sizes_places_and_colours_d2_documents() {
    for (engine, places) in [
        ("dagre", [(0.0, 0.0), (0.0, 144.0)]),
        ("elk", [(12.0, 12.0), (12.0, 126.0)]),
    ] {
        let src = format!("vars: {{d2-config: {{layout-engine: {engine}}}}}\na -> b\n");
        for (dark, fill, line, paper) in [
            (false, "#F7F8FE", "#0D32B2", "#FFFFFF"),
            (true, "#313244", "#CBA6F7", "#1E1E2E"),
        ] {
            let mut j = still(&src);
            j.dark = dark;
            let r = draw(&j);
            let [a, b] = [r.text.spots[0].rect, r.text.spots[1].rect];
            assert_eq!([a.size(), b.size()], [vec2(39.0, 44.0); 2], "{engine}");
            let [from, to] = places;
            assert_eq!(
                b.min - a.min,
                vec2(to.0 - from.0, to.1 - from.1),
                "{engine}"
            );
            let at = |p: Pos2| {
                let [x, y] = [p.x as usize, p.y as usize];
                r.image.pixels()[y * r.image.width() + x]
            };
            let color = |c: &str| Color32::from_hex(c).unwrap();
            assert_eq!(at(a.min + vec2(8.0, 8.0)), color(fill), "{engine} {dark}");
            let (seen, line) = (at(a.left_center()), color(line));
            let off = (0..3).map(|i| seen[i].abs_diff(line[i])).max();
            assert!(off < Some(70), "{engine} {dark}: {seen:?}");
            assert_eq!(at(pos2(1.0, 1.0)), color(paper), "{engine} {dark}");
        }
    }
}

#[test]
fn a_board_by_hand_is_laid_out_alone_except_with_tala() {
    let layouts = |engine: &str, board, boards| {
        let src = format!(
            "vars: {{d2-config: {{layout-engine: {engine}}}}}\na\nsteps: {{1: {{b}}; 2: {{c}}; 3: {{d}}}}\n"
        );
        let files: Arc<dyn Files> = Arc::new(NoteFiles::new(&Context::default()));
        let view = View {
            board,
            boards,
            ..Default::default()
        };
        d2_render::LAYOUTS.set(0);
        d2_render::compile(&src, view, &files, &CancellationToken::default()).unwrap();
        d2_render::LAYOUTS.get()
    };
    for engine in ["elk", "dagre"] {
        assert_eq!(layouts(engine, "steps.3", Boards::One), 1, "{engine}");
        assert_eq!(layouts(engine, "", Boards::All), 4, "{engine}");
    }
    assert_eq!(layouts("tala", "steps.3", Boards::One), 4, "it moves on");
}

#[test]
fn a_diagram_can_set_its_scale_and_stand_in_the_middle() {
    let plain = draw(&still("a -> b\n"));
    let own = draw(&still(
        "vars: {d2-config: {scale: 2; center: true}}\na -> b\n",
    ));
    let twice = [plain.text.size[0] * 2.0, plain.text.size[1] * 2.0];
    assert_eq!((own.text.size, own.text.center), (twice, true));
    let wide = |r: &Rendered| r.text.spots[0].rect.width();
    assert_eq!(wide(&own), wide(&plain) * 2.0);
    assert!(!plain.text.center);
}

pub(super) fn film(src: &str, play: bool) -> (Rendered, Arc<dyn Film>) {
    let mut j = job(src);
    j.context.play = play;
    let r = draw(&j);
    let f = r
        .extras
        .film
        .clone()
        .unwrap_or_else(|| panic!("moves: {src}"));
    (r, f)
}

pub(super) const MS: u64 = 1_000_000;

fn moves(name: &str, src: &str, [a, b]: [u64; 2]) -> (Rendered, Rect, ColorImage) {
    let (r, f) = film(src, false);
    let w = r.image.width() as u32;
    assert_eq!(f.next_change(a * MS), 0, "{name} is moving");
    let (a, b) = (f.paint(a * MS, w).unwrap(), f.paint(b * MS, w).unwrap());
    let area = changed(&a, &b, r.text.size).unwrap_or_else(|| panic!("{name} stands still"));
    (r, area, a)
}

#[test]
fn every_single_board_animation_moves_where_it_is_drawn_and_only_there() {
    let icon = format!("icon: \"{PIXEL}\"; ");
    let edges = [
        ("dashes", "style.animated: true".to_string()),
        ("dots", "icon.style.animated: true".into()),
        ("time", "icon.style.animated: 1200ms".into()),
        ("rate", "icon.style.animated: 2/s".into()),
        ("slow rate", "icon.style.animated: 0.5/s".into()),
        (
            "circle",
            "icon.shape: circle; icon.style.animated: true".into(),
        ),
        (
            "square",
            "icon.shape: square; icon.style.animated: true".into(),
        ),
        (
            "triangle",
            "icon.shape: triangle; icon.style.animated: true".into(),
        ),
        (
            "shape",
            "icon.shape: diamond; icon.style.animated: true".into(),
        ),
        ("picture", format!("{icon}icon.style.animated: true")),
    ];
    for sketch in [false, true] {
        let mut icons = BTreeMap::new();
        for (name, style) in &edges {
            let cfg = format!("vars: {{d2-config: {{sketch: {sketch}}}}}\n");
            let src = format!(
                "{cfg}direction: right\na: Aaa\nb: Bbb\nc: Ccc\na -> b: {{{style}}}\nb -> c\n"
            );
            let (r, area, image) = moves(name, &src, [100, 220]);
            let edge = r.text.edges.iter().find(|e| e.from == "a").unwrap();
            let near = Rect::from_points(&edge.points).expand(16.0);
            assert!(
                near.contains_rect(area),
                "{name}: {area:?} outside {near:?}"
            );
            let pink = |p: &Color32| p.r() > p.g().max(p.b()).saturating_add(60);
            assert_eq!(image.pixels().iter().any(pink), *name == "picture");
            icons.insert(*name, (image, r.text.size));
        }
        let shapes = ["dots", "circle", "square", "triangle", "shape", "picture"];
        for (i, a) in shapes.iter().enumerate() {
            for b in &shapes[i + 1..] {
                let ((a_img, size), (b_img, _)) = (&icons[a], &icons[b]);
                let apart = changed(a_img, b_img, *size);
                assert_eq!(apart.is_none(), (*a, *b) == ("dots", "circle"), "{a} {b}");
                let small = apart.is_none_or(|r| r.width() < 34.0 && r.height() < 34.0);
                assert!(small, "{a} {b}: {apart:?}");
            }
        }
    }

    let j = job("a -> b: {icon.style.animated: false}\n");
    assert!(draw(&j).extras.film.is_none(), "false stands still");
    let j = job("a -> b: {icon.style.animated: 0/s}\n");
    assert!(
        draw(&j).extras.film.is_none(),
        "a rate of zero stands still"
    );
    assert!(draw(&job("a -> b\n")).extras.film.is_none());
    assert!(
        draw(&still("a -> b: {style.animated: true}\n"))
            .extras
            .film
            .is_none()
    );
}

#[test]
fn dashes_run_towards_the_arrowheads() {
    for (edge, left, right) in [
        ("a -> b", 1, 1),
        ("a <- b", -1, -1),
        ("a <-> b", -1, 1),
        ("a -- b", -1, 1),
    ] {
        let src = format!("direction: right\na\nb\n{edge}: {{style.animated: true}}\n");
        let (r, f) = film(&src, false);
        let e = &r.text.edges[0].points;
        let line = Rect::from_points(e).shrink2(vec2(14.0, 0.0));
        let ink = |t: u64| {
            let img = f.paint(t * MS, r.image.width() as u32).unwrap();
            let y = line.center().y as usize;
            let row = &img.pixels()[y * img.width()..][..img.width()];
            let row = &row[line.min.x as usize..line.max.x as usize];
            row.iter().map(|p| f32::from(p.r())).collect::<Vec<f32>>()
        };
        let (a, b) = (ink(400), ink(440));
        let half = a.len() / 2;
        let by = |part: std::ops::Range<usize>| {
            let off = |s: i32| {
                let inner = part.start + 5..part.end - 5;
                let far = inner.map(|i| (b[i] - a[(i as i32 - s) as usize]).abs());
                far.sum::<f32>()
            };
            let best = (-4..=4i32).min_by(|s, t| off(*s).total_cmp(&off(*t)));
            best.unwrap().signum()
        };
        let seen = (by(0..half), by(half..a.len()));
        assert_eq!(seen, (left, right), "{edge}: {a:?} {b:?}");
    }
}

#[test]
fn the_themes_of_the_settings_count_only_where_the_diagram_names_none() {
    let files: Arc<dyn Files> = Arc::new(NoteFiles::new(&Context::default()));
    let theme = |src: &str, dark, light_id, dark_id| {
        let view = View {
            dark,
            defaults: iron_sheets_app_core::d2::own::Defaults {
                theme: light_id,
                dark_theme: dark_id,
                ..Default::default()
            },
            ..View::default()
        };
        let d = d2_render::compile(src, view, &files, &CancellationToken::default()).unwrap();
        d.options.theme_id
    };
    let own = "vars: {d2-config: {theme-id: 4}}\na";
    assert_eq!(theme("a", false, Some(300), Some(201)), Some(300));
    assert_eq!(theme("a", true, Some(300), Some(201)), Some(201));
    assert_eq!(theme("a", true, Some(300), None), Some(200));
    assert_eq!(theme("a", false, Some(999), None), None, "no such theme");
    assert_eq!(theme("a", true, None, Some(-1)), Some(200));
    assert_eq!(theme(own, false, Some(300), Some(201)), Some(4));
    assert_eq!(theme(own, true, Some(300), Some(201)), Some(4));
}

#[test]
fn all_motion_in_a_diagram_follows_one_clock() {
    let both = "{style.animated: true; icon.style.animated: true}";
    for sketch in [false, true] {
        let src = format!(
            "vars: {{d2-config: {{sketch: {sketch}}}}}\na: Aaa {{style.animated: true}}\nc: Aaa {{style.animated: true}}\na -> b: {both}\nc -> d: {both}\nb: Bbb\nd: Bbb\n"
        );
        let (r, f) = film(&src, false);
        let parts = |t: u64| {
            let img = f.paint(t * MS, r.image.width() as u32).unwrap();
            let part = |n: usize| {
                let e = Rect::from_points(&r.text.edges[n].points);
                let area = e.expand2(vec2(12.0, 40.0)).round();
                let (x, y) = (area.min.x as usize, area.min.y as usize);
                let rows = y..y + area.height() as usize;
                rows.flat_map(|y| &img.pixels()[y * img.width() + x..][..area.width() as usize])
                    .copied()
                    .collect::<Vec<Color32>>()
            };
            [part(0), part(1)]
        };
        let mut before = Vec::new();
        for t in [0, 130, 777, 61_234] {
            let [one, two] = parts(t);
            let far = |(a, b): (&Color32, &Color32)| {
                a.r().abs_diff(b.r()).max(a.g().abs_diff(b.g())) > 60
            };
            let off = one.iter().zip(&two).filter(|p| far(*p)).count();
            let limit = if sketch { one.len() / 12 } else { 0 };
            assert!(off <= limit, "{sketch} {t}: {off} of {}", one.len());
            assert!(one != before, "{sketch} {t} moves");
            before = one;
        }
    }
}

#[test]
fn every_shape_every_route_and_the_legend_can_move() {
    for sketch in [false, true] {
        let cfg = format!("vars: {{d2-config: {{sketch: {sketch}}}}}\n");
        every_shape_and_route_moves(&cfg);
    }
    for (name, entries) in [
        ("legend shape", "x: Xxx {style.animated: true}; y: Yyy"),
        (
            "legend connection",
            "x: Xxx; y: Yyy; x -> y: Flow {style.animated: true}",
        ),
    ] {
        let src = format!("vars: {{d2-legend: {{{entries}}}}}\na -> b\n");
        let (r, area, _) = moves(name, &src, [100, 220]);
        let edge = Rect::from_points(&r.text.edges[0].points);
        let drawn = r.text.spots.iter().fold(edge, |a, s| a.union(s.rect));
        assert!(area.min.x > drawn.max.x, "{name}: {area:?} in {drawn:?}");
    }
}

fn every_shape_and_route_moves(cfg: &str) {
    for shape in [
        "rectangle",
        "circle",
        "cylinder",
        "hexagon",
        "cloud",
        "square",
        "page",
        "parallelogram",
        "document",
        "queue",
        "package",
        "step",
        "callout",
        "stored_data",
        "person",
        "diamond",
        "oval",
        "c4-person",
        "text",
        "code",
        "class",
        "sql_table",
        "image",
        "sequence_diagram",
        "hierarchy",
    ] {
        let icon = if shape == "image" {
            format!("icon: \"{PIXEL}\"; ")
        } else {
            String::new()
        };
        let src = format!("{cfg}a: Aaa {{{icon}shape: {shape}; style.animated: true}}\nb\n");
        let (r, area, _) = moves(shape, &src, [100, 220]);
        let a = r.text.spots[0].rect.expand(48.0);
        assert!(a.contains_rect(area), "{shape}: {area:?} outside {a:?}");
    }
    let engine = |name: &str| format!("vars.d2-config.layout-engine: {name}\n");
    let both = "{style.animated: true; icon.style.animated: true}";
    for (name, src) in [
        ("both ways", format!("a <-> b: {both}\n")),
        ("no heads", format!("a -- b: {both}\n")),
        ("to itself", format!("a -> a: {both}\n")),
        ("dagre", format!("{}a -> b: {both}\n", engine("dagre"))),
        ("tala", format!("{}a -> b: {both}\n", engine("tala"))),
        (
            "message",
            format!("shape: sequence_diagram\na -> b: go {both}\n"),
        ),
        (
            "table rows",
            format!(
                "a: {{shape: sql_table; id: int}}\nb: {{shape: sql_table; ref: int}}\na.id -> b.ref: {both}\n"
            ),
        ),
        (
            "from a class",
            format!("classes: {{hot: {both}}}\na -> b: {{class: hot}}\n"),
        ),
        ("from a glob", format!("a -> b\n(* -> *)[*]: {both}\n")),
    ] {
        let (r, area, _) = moves(name, &format!("{cfg}{src}"), [100, 220]);
        let near = Rect::from_points(&r.text.edges[0].points).expand(16.0);
        assert!(
            near.contains_rect(area),
            "{name}: {area:?} outside {near:?}"
        );
    }
}

pub(super) const TOUR: &str =
    "vars: {d2-config: {animate-interval: 1000; animate-duration: 400; layout-engine: tala}}\n";

#[test]
fn a_resting_board_of_a_tour_is_the_same_picture_as_the_still_board() {
    let src =
        format!("{TOUR}a: Aaa\na -> b\nsteps: {{\n  1: {{ b -> c }}\n  2: {{ c -> d: new }}\n}}\n");
    rests_as_still("tour", &src);
}

#[test]
fn scenarios_and_layers_play_too_and_layers_zoom() {
    let src = format!(
        "{TOUR}a: Aaa {{link: layers.in}}\na -> b\nlayers: {{\n  in: {{ x: Xxx; x -> y }}\n}}\nscenarios: {{\n  s: {{ a.style.fill: red }}\n}}\n"
    );
    let (r, f) = film(&src, false);
    let paths: Vec<&str> = f.stops().iter().map(|s| s.path.as_str()).collect();
    assert_eq!(paths, ["", "layers.in", "scenarios.s"]);
    let w = r.image.width() as u32;
    let leave = f.stops()[0].end;
    let zoom = f.paint(leave - 200 * MS, w).unwrap();
    save("layer-zoom", &zoom);
    assert!(zoom != f.paint(0, w).unwrap());
    assert!(zoom != f.paint(f.stops()[1].arrive, w).unwrap());
    let [ink, track] = f.line().expect("a progress line");
    assert_ne!(ink, track);
    let own = src.replace(
        "animate-interval",
        "animate-progress-color: \"#ff0000\"; animate-interval",
    );
    assert_eq!(
        film(&own, false).1.line().unwrap()[0],
        Color32::from_rgb(255, 0, 0)
    );
    let off = src.replace(
        "animate-interval",
        "animate-progress: false; animate-interval",
    );
    assert!(film(&off, false).1.line().is_none());
}

#[test]
fn boards_without_an_interval_play_only_when_asked() {
    let src = "a -> b\nlayers: {\n  detail: {\n    x -> y -> z\n  }\n}\nsteps: {\n  one: { s1 }\n  two: { s2 }\n}\n";
    let root = draw(&job(src));
    assert!(root.extras.film.is_none());
    assert_eq!(
        *root.text.boards,
        ["", "layers.detail", "steps.one", "steps.two"]
    );
    let board = |b: &str| {
        let mut j = job(src);
        j.board = b.into();
        draw(&j)
    };
    let detail = board("layers.detail");
    assert_eq!(texts(&detail.text), ["x", "y", "z"]);
    assert!(
        texts(&board("steps.two").text).contains(&"s1"),
        "steps inherit"
    );
    assert_eq!(texts(&board("layers.gone").text), texts(&root.text));
    let (_, f) = film(src, true);
    let ends: Vec<u64> = f.stops().iter().map(|s| s.end / MS).collect();
    assert_eq!(ends, [1000, 2000, 3000, 4000]);
}

#[test]
fn a_single_extra_board_keeps_the_interval_and_the_line() {
    let src = "vars: {d2-config: {animate-interval: 3000}}\na\nsteps: {\n  1: { b }\n}\n";
    let (_, f) = film(src, false);
    let ends: Vec<u64> = f.stops().iter().map(|s| s.end / MS).collect();
    assert_eq!(ends, [3000, 6000]);
    assert!(f.line().is_some());
}

#[test]
fn a_note_link_is_read_as_in_the_text_of_a_note() {
    for (link, note, heading, tip) in [
        ("[[Note]]", "Note", None, "Note"),
        ("[[Note#Heading]]", "Note", Some("Heading"), "Note#Heading"),
        (
            "[[Note#Heading|shown]]",
            "Note",
            Some("Heading"),
            "Note#Heading",
        ),
        ("[[Note|shown]]", "Note", None, "Note"),
        ("[[Note#^block]]", "Note", None, "Note"),
    ] {
        let t = draw(&still(&format!("a.link: \"{link}\"\n"))).text;
        let to = Link::Note(note.into(), heading.map(Into::into));
        assert_eq!(t.spots[0].link, Some(to), "{link}");
        assert_eq!(spot_tip(&t.spots[0]).as_deref(), Some(tip));
    }
}

#[test]
fn links_tooltips_and_lines_are_known_for_shapes_and_connections() {
    let src = "a: Web {link: https://example.com; tooltip: \"More, here\"}\nb: Note {link: \"[[My Note]]\"}\nc: File {link: ./other.md}\nd: Deep {link: layers.x}\ne: Plain\nbox: Box {\n  in: Inner\n}\na -> b: go {tooltip: why; link: https://b.c}\n\nbox.in -> c\nlayers: {\n  x: {\n    up: Up {link: _}\n  }\n}\n";
    let r = draw(&still(src));
    let spot = |line: u32| {
        let s = r.text.spots.iter().find(|s| s.line == Some(line));
        s.unwrap_or_else(|| panic!("line {line}: {:?}", r.text.spots))
    };
    assert_eq!(spot(0).link, Some(Link::Url("https://example.com".into())));
    assert_eq!(spot(0).tip, "More, here");
    assert_eq!(spot(1).link, Some(Link::Note("My Note".into(), None)));
    assert_eq!(spot(2).link, Some(Link::Url("./other.md".into())));
    assert_eq!(spot(3).link, Some(Link::Board("layers.x".into())));
    assert_eq!(spot(4).link, None);
    assert!(spot(6).rect.width() < spot(5).rect.width());
    assert_eq!(
        (spot(8).tip.as_str(), spot(8).route.len() > 1),
        ("why", true)
    );
    assert_eq!(spot(8).link, Some(Link::Url("https://b.c".into())));
    let lines: Vec<_> = r.text.edges.iter().map(|e| e.at.clone().unwrap()).collect();
    assert_eq!(lines, [(8, 0..6), (10, 0..11)]);
    let mut j = still(src);
    j.board = "layers.x".into();
    let up = draw(&j);
    assert_eq!(up.text.spots[0].link, Some(Link::Board(String::new())));
}

#[test]
fn imports_and_pictures_come_from_the_workspace_and_missing_ones_keep_their_place() {
    let t = tempfile::tempdir().unwrap();
    let svg = |c: &str| {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\"><rect width=\"8\" height=\"8\" fill=\"{c}\"/></svg>"
        )
    };
    std::fs::write(t.path().join("part.d2"), "inside: Imported\n").unwrap();
    std::fs::write(t.path().join("my pic.svg"), svg("#ff0000")).unwrap();
    std::fs::write(t.path().join("far.svg"), svg("#00ff00")).unwrap();
    let ix = Arc::new(RwLock::new(Index::new()));
    let mut j = still(
        "x: @part\np: Pic {shape: image; icon: \"./my pic.svg\"}\nq: Far {shape: image; icon: https://a.b/far.svg}\n",
    );
    j.context.note = t.path().join("n.md");
    j.context.index = Some(ix);
    let e = mermaid_render::render(&j).unwrap_err();
    assert!(e.msg.contains("workspace"), "{}", e.msg);
    assert!(e.files.contains(&t.path().join("part.d2")));
    let roots = super::super::d2_files::with_roots(&j.context, vec![t.path().to_path_buf()]);
    let files = Arc::new(roots);
    let has = |r: &Rendered, c: [u8; 3]| {
        let c = Color32::from_rgb(c[0], c[1], c[2]);
        r.image.pixels().contains(&c)
    };
    let stop = CancellationToken::default();
    let r = super::draw(&j, &files, (&stop, &stop), |_| 1.0).unwrap();
    assert!(texts(&r.text).contains(&"Imported"));
    assert!(has(&r, [255, 0, 0]) && !has(&r, [0, 255, 0]));
    assert_eq!(r.extras.remote, ["https://a.b/far.svg"]);
    assert!(r.extras.files.contains(&t.path().join("my pic.svg")));
    let remote = [("https://a.b/far.svg".to_string(), t.path().join("far.svg"))];
    j.context.remote = remote.into_iter().collect();
    let roots = super::super::d2_files::with_roots(&j.context, vec![t.path().to_path_buf()]);
    let r = super::draw(&j, &Arc::new(roots), (&stop, &stop), |_| 1.0).unwrap();
    assert!(has(&r, [0, 255, 0]), "the loaded picture is drawn");
}

#[test]
fn layout_engines_errors_and_hostile_sources_end_in_a_message() {
    let fails = |src: &str| match mermaid_render::render(&job(src)) {
        Ok(_) => panic!("{src} is drawn"),
        Err(e) => e.msg,
    };
    assert!(fails("vars: {d2-config: {layout-engine: nope}}\na -> b\n").contains("nope"));
    assert!(!fails("x: {\n").is_empty());
    assert!(fails("vars: {d2-config: {theme-id: 4711}}\na\n").contains("4711"));
    let deep = format!("{}{}", "a: {".repeat(3000), "}".repeat(3000));
    assert!(!fails(&deep).is_empty());
}

#[test]
fn a_cancelled_layout_stops_soon() {
    let n = 1000;
    let edges: String = (0..n)
        .map(|i| {
            let (a, b) = ((i * 7 + 1) % n, (i * 13 + 5) % n);
            format!("n{i} -> n{a}\nn{i} -> n{b}\n")
        })
        .collect();
    let src = format!(
        "vars: {{d2-config: {{layout-engine: tala}}}}\na\nlayers: {{\n  x: {{\n{edges}}}\n}}\n"
    );
    let cancel = CancellationToken::default();
    let start = |board: &str| {
        let (mut j, stop) = (still(&src), cancel.clone());
        j.board = board.into();
        let work = move || super::render(&j, (&stop, &stop), |_| 1.0).is_ok();
        let thread = std::thread::Builder::new().stack_size(16 << 20);
        (Instant::now(), thread.spawn(work).unwrap())
    };
    let (t, small) = start("");
    assert!(small.join().unwrap());
    let reading = t.elapsed();
    let (_, large) = start("layers.x");
    std::thread::sleep(2 * reading);
    assert!(
        !large.is_finished(),
        "read after {reading:?}, then laid out"
    );
    cancel.expire();
    let t = Instant::now();
    assert!(!large.join().unwrap());
    assert!(t.elapsed() < 10 * reading, "{:?} {reading:?}", t.elapsed());
}

#[test]
#[ignore = "perf: cargo test --profile perf --features d2 d2_times -- --ignored --nocapture"]
fn d2_times() {
    for n in [3usize, 50, 300] {
        let src: String = (0..n)
            .map(|i| {
                format!(
                    "n{i} -> n{}: e{i} {{style.animated: true}}\n",
                    (i * 7 + 1) % n
                )
            })
            .collect();
        let mut j = job(&src);
        (j.w_pts, j.ppp) = (1024.0, 2.0);
        let best = |f: &dyn Fn()| {
            (0..5)
                .map(|_| {
                    let t = std::time::Instant::now();
                    f();
                    t.elapsed().as_secs_f64() * 1e3
                })
                .fold(f64::MAX, f64::min)
        };
        let all = best(&|| drop(draw(&j)));
        let r = draw(&j);
        let f = r.extras.film.clone().unwrap();
        let [w, h] = r.image.resolution();
        let playing = (2_097_152.0 * w as f64 / h as f64).sqrt();
        for w in [w as u32, playing.min(w as f64) as u32] {
            let frame = best(&|| drop(f.paint(7 * MS, w).unwrap()));
            eprintln!("d2 elk {n} nodes: picture {all:.1} ms, frame {frame:.1} ms at {w} px");
        }
    }
}

#[test]
fn a_zoom_goes_into_the_layer_and_back_out_of_it() {
    let src = format!(
        "{TOUR}a: Aaa {{link: layers.in}}\na -> b\nlayers: {{\n  in: {{ x: Xxx; x -> y }}\n}}\n"
    );
    let (r, f) = film(&src, false);
    let w = r.image.width() as u32;
    for stop in f.stops() {
        let rest = f.paint(stop.arrive, w).unwrap();
        let early = f.paint(stop.end - 300 * MS, w).unwrap();
        let late = f.paint(stop.end - 100 * MS, w).unwrap();
        save(&format!("zoom-{}", stop.path), &late);
        assert!(early != rest && late != rest && early != late, "{stop:?}");
    }
}

#[test]
fn a_duration_of_zero_cuts_from_board_to_board() {
    let head = TOUR.replace("animate-duration: 400", "animate-duration: 0");
    assert_ne!(head, TOUR);
    let src = format!("{head}a -> b\nsteps: {{\n  1: {{ b -> c; a.style.fill: red }}\n}}\n");
    let (r, f) = film(&src, false);
    let w = r.image.width() as u32;
    let s = f.stops().to_vec();
    assert_eq!(s[1].arrive, s[0].end);
    assert!(f.paint(s[0].end, w).unwrap() == f.paint(s[1].end - MS, w).unwrap());
}

fn trips(animated: &str) -> Vec<[f64; 4]> {
    fn walk(n: &Node, out: &mut Vec<[f64; 4]>) {
        if n.id.contains(":icon:") {
            let track = &n.animations.as_ref().unwrap()[0];
            let keys = track.keyframes.as_ref().unwrap();
            let step = |k: &[d2_rs_scene::Keyframe]| {
                let [a, b] = [k[0].value.transform, k[1].value.transform];
                (b.e - a.e).hypot(b.f - a.f)
            };
            let turn = track.duration as f64 / 1e9;
            out.push([
                keys.windows(2).map(step).sum(),
                turn * keys[keys.len() - 1].offset,
                turn,
                track.phase as f64 / 1e9,
            ]);
        }
        for c in n.children.iter().flatten() {
            walk(c, out);
        }
    }
    let src = format!("direction: right\na -> b: {{icon.style.animated: {animated}}}\n");
    let files: Arc<dyn Files> = Arc::new(NoteFiles::new(&Context::default()));
    let view = View {
        boards: Boards::Auto,
        moving: true,
        ..View::default()
    };
    let d = d2_render::compile(&src, view, &files, &CancellationToken::default()).unwrap();
    let mut out = Vec::new();
    let player = Player::new(&d, &Default::default()).unwrap();
    player.with_board(0, |doc, _| walk(doc.root.as_deref().unwrap(), &mut out));
    out
}

#[test]
fn moving_icons_have_the_speed_and_the_launches_of_d2() {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let [[length, trip, turn, _]] = trips("true")[..] else {
        panic!("one icon");
    };
    assert!(
        length > 40.0 && near(trip, length / 180.0),
        "{length} {trip}"
    );
    assert!(near(turn, trip), "the next one starts when this one lands");
    let own = trips("1200ms");
    assert!(own.len() == 1 && near(own[0][1], 1.2) && near(own[0][2], 1.2));
    let rare = trips("0.5/s");
    assert!(rare.len() == 1 && near(rare[0][1], trip) && near(rare[0][2], 2.0));
    let many = trips("20/s");
    assert_eq!(many.len(), (trip * 20.0).ceil() as usize);
    for (i, t) in many.iter().enumerate() {
        assert!(near(t[1], trip) && near(t[3], i as f64 / 20.0), "{t:?}");
    }
    let crowd = trips("1000/s");
    assert_eq!(crowd.len(), 64);
    assert!(near(crowd[1][3], trip / 64.0), "{:?}", crowd[1]);
    assert!(trips("0/s").is_empty() && trips("false").is_empty());

    let (r, f) = film(
        "direction: right\na -> b: {icon.style.animated: 0.5/s}\n",
        false,
    );
    let w = r.image.width() as u32 * 2;
    let empty = f.paint(1000 * MS, w).unwrap();
    let x = |ms: u64| {
        let img = f.paint(ms * MS, w).unwrap();
        changed(&empty, &img, r.text.size).unwrap().center().x
    };
    let speed = (x(200) - x(50)) / 0.15;
    assert!(
        (speed - 180.0).abs() < 5.0,
        "painted at {speed} units a second"
    );
}

#[test]
fn changes_between_boards_follow_the_curve_of_d2() {
    let dark = |start: &str, end: &str| {
        let src = format!(
            "{TOUR}a: \"\" {{height: 60; style: {{fill: black; stroke: black}}; {start}}}\nsteps: {{\n  1: {{ {end} }}\n}}\n"
        );
        let (r, f) = film(&src, false);
        let w = r.image.width() as u32;
        let from = f.stops()[0].end;
        [0, 100, 200, 300, 400].map(|ms| {
            let img = f.paint(from + ms * MS, w).unwrap();
            let [w, h] = img.resolution();
            let row = &img.pixels()[h / 2 * w..(h / 2 + 1) * w];
            let shade = row.iter().map(|p| 1.0 - f32::from(p.r()) / 255.0);
            let (sum, max) = shade.fold((0.0, 0.0f32), |(s, m), v| (s + v, m.max(v)));
            (sum * r.text.size[0] / w as f32, max)
        })
    };
    let same = |name: &str, got: [f32; 5], want: [f32; 5], slack: f32| {
        let ok = got.iter().zip(want).all(|(g, w)| (g - w).abs() <= slack);
        assert!(ok, "{name}: {got:?}, not {want:?}");
    };
    let cubic = [0.0, 0.0625, 0.5, 0.9375, 1.0];
    let wide = dark("width: 100", "a.width: 300").map(|v| v.0);
    let part = wide.map(|v| (v - wide[0]) / 200.0);
    same("size", part, cubic, 0.01);
    let shown = dark("style.opacity: 0", "a.style.opacity: 1").map(|v| v.1);
    same("appearing", shown, cubic, 0.01);
    let paler = dark("style.opacity: 0.2", "a.style.opacity: 1").map(|v| v.1);
    same("paler", paler, [0.2, 0.4, 0.6, 0.8, 1.0], 0.01);
}

#[test]
fn times_are_milliseconds_and_the_line_needs_an_interval() {
    let src = |config: &str| {
        format!(
            "vars: {{d2-config: {{{config}}}}}\na: {{width: 100}}\nsteps: {{\n  1: {{ a.width: 200 }}\n}}\n"
        )
    };
    let ends = |config: &str| {
        let (_, f) = film(&src(config), false);
        let ends: Vec<u64> = f.stops().iter().map(|s| s.end / MS).collect();
        (ends, f.line().is_some())
    };
    for same in ["1500", "1500ms", "1.5s"] {
        let config = format!("animate-interval: {same}");
        assert_eq!(ends(&config), (vec![1500, 3000], true), "{same}");
    }
    for long in ["600s", "10m", "600000"] {
        let config = format!("animate-interval: 1000; animate-duration: {long}");
        assert_eq!(ends(&config).0, [1000, 601_000], "{long}");
    }
    for wrong in [
        "animate-interval: 1000; animate-duration: 601s",
        "animate-interval: 1000; animate-duration: -1",
        "animate-interval: 1.5",
        "animate-interval: -1000",
    ] {
        assert!(
            mermaid_render::render(&job(&src(wrong))).is_err(),
            "{wrong}"
        );
    }
    assert!(
        draw(&job(&src("animate-interval: 0")))
            .extras
            .film
            .is_none()
    );
    for none in ["animate-interval: 0", "animate-progress: true"] {
        let (_, f) = film(&src(none), true);
        assert_eq!(f.stops()[0].end, 1000 * MS);
        assert!(f.line().is_none(), "{none}");
    }
}

fn poses(src: &str) -> Vec<serde_json::Value> {
    let files: Arc<dyn Files> = Arc::new(NoteFiles::new(&job(src).context));
    let view = View {
        moving: true,
        boards: Boards::Auto,
        ..Default::default()
    };
    let d = d2_render::compile(src, view, &files, &CancellationToken::default()).unwrap();
    let step = d.tree.steps().next().unwrap();
    let poses = std::iter::once(&d.tree).chain(step.tween_samples());
    let poses = poses.chain([step]).map(serde_json::to_value);
    poses.collect::<Result<_, _>>().unwrap()
}

fn at(p: &serde_json::Value) -> Pos2 {
    pos2(
        p["x"].as_f64().unwrap() as f32,
        p["y"].as_f64().unwrap() as f32,
    )
}

fn frame(s: &serde_json::Value) -> Rect {
    let [w, h] = ["width", "height"].map(|k| s[k].as_f64().unwrap() as f32);
    let off = s.get("motionOffset").filter(|o| o.is_object());
    let off = off.map_or(Vec2::ZERO, |o| at(o).to_vec2());
    Rect::from_min_size(at(&s["pos"]) + off, vec2(w, h))
}

fn outlines(src: &str) -> Vec<BTreeMap<String, Vec<Pos2>>> {
    let read = |board: serde_json::Value| {
        let mut out = BTreeMap::new();
        for s in board["shapes"].as_array().unwrap() {
            let r = frame(s);
            out.insert(s["id"].to_string(), vec![r.min, r.max]);
            if s["labelPosition"]
                .as_str()
                .is_some_and(|p| p.contains("BOTTOM"))
            {
                out.insert(format!("{} title below", s["id"]), Vec::new());
            }
        }
        let eye = out["\"a\""][0] + (out["\"a\""][1] - out["\"a\""][0]) / 2.0;
        for c in board["connections"].as_array().unwrap() {
            let route: Vec<Pos2> = c["route"].as_array().unwrap().iter().map(at).collect();
            let long: f32 = route.windows(2).map(|w| w[0].distance(w[1])).sum();
            let along = (0..=16).map(|i| path_at(&route, long * i as f32 / 16.0).unwrap());
            out.insert(c["id"].to_string(), along.collect());
            if let Some(r) = caption(c, &points(c), line_width(c)) {
                let corner = pos2(r.origin.x as f32, r.origin.y as f32);
                let size = vec2(r.size.width as f32, r.size.height as f32);
                out.insert(format!("{} label", c["id"]), vec![corner, corner + size]);
            }
        }
        for p in out.values_mut().flatten() {
            *p -= eye.to_vec2();
        }
        out
    };
    poses(src).into_iter().map(read).collect()
}

fn far(a: &[Pos2], b: &[Pos2]) -> f32 {
    let apart = a.iter().zip(b).map(|(a, b)| a.distance(*b));
    apart.fold(0.0, f32::max)
}

fn assert_steady(changes: &[(&str, &str)]) {
    let mut jumps = Vec::new();
    for (first, then) in changes {
        for engine in ["tala", "elk", "dagre"] {
            let src = format!(
                "{}{first}\nsteps: {{\n1: {{\n{then}\n}}\n}}\n",
                TOUR.replace("tala", engine)
            );
            let poses = outlines(&src);
            assert!(poses.len() > 20, "{then}: {}", poses.len());
            let same = |a: &BTreeMap<String, _>, b: &BTreeMap<String, _>| a.keys().eq(b.keys());
            let flips = poses.windows(2).filter(|w| !same(&w[0], &w[1])).count();
            if flips > 1 {
                jumps.push(format!("{engine} {then}: a title jumps {flips} times"));
            }
            for id in poses[0].keys() {
                let steps = poses
                    .windows(2)
                    .map(|w| match (w[0].get(id), w[1].get(id)) {
                        (Some(a), Some(b)) => far(a, b),
                        _ => 0.0,
                    });
                let (way, step) = steps.fold((0.0, 0.0f32), |(way, max), s| (way + s, max.max(s)));
                if step > 0.2 * way + 10.0 {
                    jumps.push(format!("{engine} {then}: {id} {step:.0} of {way:.0}"));
                }
            }
            if engine != "tala" {
                continue;
            }
            rests_as_still("steady", &src);
            let (tour, mut still) = (film(&src, false).1.text(1), still(&src));
            still.board = "steps.1".to_owned();
            let places = |t: &DiagramText| -> Vec<Vec2> {
                let first = t.spots[0].rect.min;
                let all = t.spots.iter();
                all.map(|s| (s.rect.min - first).round()).collect()
            };
            assert_eq!(places(&tour), places(&draw(&still).text), "{then}");
        }
    }
    assert!(jumps.is_empty(), "{jumps:#?}");
}

#[test]
fn shapes_and_lines_do_not_jump_while_something_grows_or_moves() {
    assert_steady(&[
        (
            "a: {top: 0; left: 0}\nb: {top: 0; left: 200}\na -> b: go",
            "b.top: 200",
        ),
        (
            "d: {top: 0; left: 0}\na: {top: 300; left: 0}\nb: {top: 300; left: 600}\nc: {top: 0; left: 300}\na -> b: go",
            "c.top: 600",
        ),
        (
            "g: Title {x: {width: 60; height: 60}; y}\na -> g\na -> b\nb -> g.y",
            "g.x.width: 300; g.x.height: 200",
        ),
        (
            "a: {width: 80}\na -> b\na -> c\nb -> d\nc -> d",
            "a.width: 400",
        ),
        (
            "a: {height: 80}\na -> b\na -> c\nb -> d\nc -> d\na -> d",
            "a.height: 300",
        ),
        (
            "b: {width: 60}\na -> b -> c\na -> c\nd -> b",
            "b.width: 300",
        ),
        (
            "a: Aaa {style.font-size: 12}\na -> b\na -> c\nc -> b",
            "a.style.font-size: 60",
        ),
        (
            "a -> b: hi {style.font-size: 12}\na -> c\nc -> b",
            "(a -> b)[0].style.font-size: 50",
        ),
        (
            "a: {b: {width: 60}; b -> c}\nd -> a.b\nd -> a.c -> e",
            "a.b.width: 300",
        ),
        (
            "a: {shape: circle; width: 60}\na -> b -> c -> a\na -> a",
            "a.width: 260",
        ),
        (
            "a: {width: 60}\na -> b: one\na -> b: two\nb -> a: three",
            "a.width: 400",
        ),
        (
            "a: {width: 60}\ng: {x -> y: in}\na -> g.x: one\na -> g.y: two\ng -> a: three",
            "a.width: 400",
        ),
    ]);
}

#[test]
fn a_sequence_diagram_holds_together_in_every_pose() {
    let (mut wrong, mut lower) = (Vec::new(), 0);
    for (first, then) in [
        (
            "shape: sequence_diagram\na: Order service {style.font-size: 12}\na.s -> b: hi",
            "a.style.font-size: 70",
        ),
        (
            "a: {width: 60}\na -> s\ns: {\nlayout: sequence {mirrored: true}\ny: {width: 100}\nx -> y.job: hi {height: 40}\ny -> z: yo\nn: Later {shape: sequence-diagram-checkpoint}\n}\ns -> e",
            "s.y.width: 317; a.width: 211",
        ),
    ] {
        let src = format!("{TOUR}{first}\nsteps: {{\n1: {{\n{then}\n}}\n}}\n");
        let all = poses(&src);
        assert!(all.len() > 20);
        for (i, pose) in all.iter().enumerate() {
            let shapes = pose["shapes"].as_array().unwrap();
            let own = |id: &str| frame(shapes.iter().find(|s| s["id"] == *id).unwrap());
            for s in shapes {
                let r = frame(s);
                let text = s["labelWidth"].as_f64().unwrap() as f32;
                if s["id"] == "a" && text > r.width() + 1.0 {
                    wrong.push(format!("{i}: text {text} in {}", r.width()));
                }
                let actor = ["s.x", "s.y", "s.z"]
                    .into_iter()
                    .find(|a| s["label"] == own_label(shapes, a));
                if s["sequenceRole"] == "repeat"
                    && let Some(a) = actor
                {
                    lower += 1;
                    let off = r.center().x - own(a).center().x;
                    if off.abs() > 0.6 {
                        wrong.push(format!("{i}: the lower {a} is {off} beside"));
                    }
                }
            }
            for c in pose["connections"].as_array().unwrap() {
                let route = c["route"].as_array().unwrap();
                let (from, to) = (at(&route[0]), at(&route[route.len() - 1]));
                let [src, dst] = ["src", "dst"].map(|k| c[k].as_str().unwrap());
                if c["label"] == "yo" {
                    let off = [from.x - own(src).center().x, to.x - own(dst).center().x];
                    if off.iter().any(|o| o.abs() > 0.3) || (from.y - to.y).abs() > 0.05 {
                        wrong.push(format!("{i}: message off by {off:?} {}", from.y - to.y));
                    }
                }
            }
        }
    }
    assert!(lower > 60, "{lower}");
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn own_label(shapes: &[serde_json::Value], id: &str) -> serde_json::Value {
    let own = shapes.iter().find(|s| s["id"] == *id);
    own.map_or(serde_json::Value::Null, |s| s["label"].clone())
}

#[test]
fn a_sequence_diagram_does_not_jump_while_something_grows() {
    assert_steady(&[
        (
            "shape: sequence_diagram\nb: {width: 100}\na -> b: hi\nb -> c: yo\nc -> c: self\nc -> a: back",
            "b.width: 400",
        ),
        (
            "shape: sequence_diagram\na -> b: hi {style.font-size: 12}\nb -> c: yo\nc -> a: back",
            "(a -> b)[0].style.font-size: 60",
        ),
        (
            "shape: sequence_diagram\nb: {height: 60}\nc: {width: 100}\na -> b.s: hi\nb.s.t -> c: yo\nc -> b.s: ok\nb.\"a note\"\ng: Group {\na -> c: in\nc -> a: out\n}",
            "b.height: 200; c.width: 300",
        ),
        (
            "shape: sequence_diagram\na: Aaa {style.font-size: 12}\na -> b: hi\nb -> a: yo",
            "a.style.font-size: 70",
        ),
        (
            "shape: sequence_diagram\na: Order service {style.font-size: 12}\na.s -> b: hi",
            "a.style.font-size: 70",
        ),
        (
            "a: {width: 60}\na -> s\ns: {\nshape: sequence_diagram\ny: {width: 100}\nx -> y: hi\ny -> z: yo\ng: {z -> x: back}\n}\ns -> e",
            "s.y.width: 300; a.width: 200",
        ),
        (
            "a: {width: 60}\na -> s\ns: {\nlayout: sequence {mirrored: true}\ny: {width: 100}\nx -> y.job: hi {height: 40}\ny.job -> z: yo\nn: Later {shape: sequence-diagram-checkpoint}\ng: Group {shape: edge-group; z -> x: back}\n}\ns -> e",
            "s.y.width: 300; a.width: 200",
        ),
    ]);
}
