use super::*;
use serde_json::{Value, json};

fn board_of(src: &str) -> Value {
    let files: Arc<dyn Files> = Arc::new(NoteFiles::new(&Context::default()));
    let d = d2_render::compile(src, View::default(), &files, &Default::default());
    serde_json::to_value(d.unwrap().tree).unwrap()
}

fn find<'a>(board: &'a Value, list: &str, id: &str) -> &'a Value {
    let mut all = board[list].as_array().unwrap().iter();
    all.find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("{id}: {board}"))
}

#[test]
fn the_default_look_is_that_of_0_11() {
    let look = |v: &Value| {
        let number = |k: &str| v[k].as_f64().unwrap_or_default();
        let width = number("strokeWidth") + number("strokeWidthOffset");
        [number("borderRadius"), width]
    };
    let src = "a: Abc\nbox: {b}\nt: {shape: sql_table; id: int}\na -> box.b: go\nown: {style: {border-radius: 2; stroke-width: 4}}\n";
    let board = board_of(src);
    let of = |id: &str| look(find(&board, "shapes", id));
    assert_eq!([of("a"), of("box")], [[6.0, 1.5], [10.0, 1.0]]);
    assert_eq!((of("t")[0], of("own")), (0.0, [2.0, 4.0]));
    let line = find(&board, "connections", "(a -> box.b)[0]");
    assert_eq!((look(line)[0], &line["fontSize"]), (8.0, &json!(13)));
    for theme in ["Terminal", "terminal-grayscale", "ORIGAMI"] {
        let board = board_of(&format!("vars: {{d2-config: {{theme: {theme}}}}}\n{src}"));
        let radius = |list, id| look(find(&board, list, id))[0];
        let line = radius("connections", "(a -> box.b)[0]");
        assert_eq!(
            [radius("shapes", "a"), radius("shapes", "box"), line],
            [0.0; 3]
        );
    }
}

#[test]
fn boxes_washes_and_old_sequences_look_like_the_original() {
    let board = board_of(
        "a: {style.fill: transparent; x}\nb: {style.stroke: red; x}\nc: {style.opacity: 0.5; x}\na.x -> b.x: go\na.x -> c.x: own {style.fill: yellow}\nw: {width: 200}\n",
    );
    let stroke = |id: &str| find(&board, "shapes", id)["stroke"].clone();
    assert_eq!(
        ["a", "b", "c", "a.x"].map(stroke),
        ["#0d32b24d", "red", "B1", "B1"]
    );
    let lines = board["connections"].as_array().unwrap().iter();
    let fills: Vec<_> = lines.map(|c| c["fill"].clone()).collect();
    assert_eq!(fills, ["#ffffffdb", "yellow"]);
    let size = |v: &Value| [v["width"].clone(), v["height"].clone()];
    assert_eq!(size(find(&board, "shapes", "w")), [json!(200), json!(39)]);
    let board = board_of("shape: sequence_diagram\na -> b: hello\na -> b.t: work\n");
    for id in ["a", "b"] {
        let v = find(&board, "shapes", id);
        assert_eq!(
            (size(v), &v["strokeWidth"]),
            ([json!(100), json!(44)], &json!(2))
        );
        assert_eq!(
            (&v["stroke"], v["borderRadius"].as_i64()),
            (&json!("B1"), Some(0))
        );
    }
}

#[test]
fn one_of_several_equal_connections_is_named_by_its_place() {
    let left = |then: &str| {
        let board = board_of(&format!(
            "a -> b: one\na -> b: two\na -> b: three\n{then}\n"
        ));
        let all = board["connections"].as_array().unwrap().iter();
        let label = |c: &Value| (c["label"].clone(), c["stroke"].clone());
        all.map(label).collect::<Vec<_>>()
    };
    let names = |then: &str| left(then).into_iter().map(|l| l.0).collect::<Vec<_>>();
    assert_eq!(names("(a -> b)[1]: null"), ["one", "three"]);
    assert_eq!(names("(a -> b)[0]: suspend"), ["two", "three"]);
    assert_eq!(
        names("(a -> b)[*]: suspend\n(a -> b)[2]: unsuspend"),
        ["three"]
    );
    assert!(names("(a -> b)[*]: null").is_empty());
    let red = left("(a -> b)[*].style.stroke: red");
    assert!(red.iter().all(|l| l.1 == "red"), "{red:?}");
}

#[test]
fn cycles_are_laid_out_by_us() {
    let r = draw(&still(
        "x: Year { layout: cycle { center: sun; start: top }; spring -> summer -> autumn -> winter -> spring; sun -> summer; sun: {shape: circle} }\ny -> x.winter: snow\nz -> x.spring\n",
    ));
    save("cycle", &r.image);
    let at = |t: &str| {
        let l = r.text.labels.iter().find(|l| l.text == t);
        l.unwrap_or_else(|| panic!("{t}: {:?}", texts(&r.text)))
            .rect
            .center()
    };
    assert!(at("spring").y < at("sun").y && at("sun").y < at("autumn").y);
    assert!(at("winter").x < at("sun").x && at("sun").x < at("summer").x);
    assert!((at("spring").x - at("sun").x).abs() < 3.0);
    let src = "layout: cycle {start: right}\na -> b -> c -> a\nlayers: {l: {layout: cycle; k -> m; m -> k; n: {layout: cycle; o -> p -> o}}}";
    save("cycle-root", &draw(&still(src)).image);
    let mut j = still(src);
    j.board = "layers.l".into();
    save("cycle-nested", &draw(&j).image);
    let e = mermaid_render::render(&still("layout: cycle {center: zz}\na -> b"));
    assert!(
        e.err()
            .unwrap()
            .msg
            .contains("center \"zz\" must name a direct child")
    );
}

fn points(r: &Rendered, edge: usize) -> Vec<[f32; 2]> {
    let all = r.text.edges[edge].points.iter();
    all.map(|p| [p.x, p.y]).collect()
}

#[test]
fn shapes_outside_a_cycle_are_ranked_by_their_lines_into_it() {
    let src = "s: \"\" {layout: cycle; a -> b -> c -> d -> a}\nx -> s.a\ns.b -> y";
    let r = draw(&still(src));
    save("cycle-outside", &r.image);
    let (x, y) = (label(&r, "x"), label(&r, "y"));
    for own in ["a", "b", "c", "d"] {
        let own = label(&r, own);
        assert!(x.bottom() < own.top() && own.bottom() < y.top(), "{own}");
    }
    for line in [route(&r, 1), route(&r, 2)] {
        for w in line.windows(2) {
            let off = (w[0].x - w[1].x).abs().min((w[0].y - w[1].y).abs());
            assert!(off < 1.0, "{line:?}");
        }
    }
}

#[test]
fn lines_in_cycles_and_maps_go_like_in_the_original() {
    let r = draw(&still("layout: cycle\nx; y; z\nx -> z\nx -> x: me\n"));
    save("cycle-lines", &r.image);
    let bent = |all: &[[f32; 2]]| {
        let (a, b, m) = (all[0], all[all.len() - 1], all[all.len() / 2]);
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        ((b[0] - a[0]) * (m[1] - a[1]) - (b[1] - a[1]) * (m[0] - a[0])).abs() / long.max(1.0)
    };
    assert!(bent(&points(&r, 0)) > 5.0, "an arc against the direction");
    let own = points(&r, 1);
    let top = own.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    assert!(top < r.text.spots[0].rect.top() - 40.0, "above its shape");
    let r = draw(&still(
        "layout: grid {map: |\n  a b c d\n|}\na -> c; b -> d; b -> b: again\n",
    ));
    save("map-lines", &r.image);
    let spot = |id: usize| r.text.spots[id].rect;
    let (over, under) = (points(&r, 0), points(&r, 1));
    let high = |all: &[[f32; 2]]| all.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    let low = |all: &[[f32; 2]]| all.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
    assert!((spot(0).top() - high(&over) - 32.0).abs() < 1.5, "{over:?}");
    assert!(
        (low(&under) - spot(0).bottom() - 32.0).abs() < 1.5,
        "{under:?}"
    );
    let own = points(&r, 2);
    let right = own.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
    assert!((right - own[0][0] - 24.0).abs() < 1.5, "{own:?}");
    assert!(label(&r, "b").right() < own[0][0] && own[0][0] < label(&r, "c").left());
}

#[test]
fn a_cycle_needs_one_engine_for_the_whole_file() {
    let src = "vars.d2-config.layout-engine: elk\nx: {layout: Cycle; a -> b -> a}\n";
    let e = mermaid_render::render(&still(src)).err().unwrap().msg;
    let why = "layout: cycle requires TALA, but \"elk\" was selected. Remove the engine setting or use tala";
    assert!(e.ends_with(why), "{e}");
}

#[test]
fn a_shape_with_its_own_layout_keeps_its_outline() {
    for kind in ["hierarchical", "sequence"] {
        let src = |shape: &str| format!("x: {{{shape}layout: {kind}; a -> b}}\n");
        let cloud = draw(&still(&src("shape: cloud; ")));
        save(&format!("cloud-{kind}"), &cloud.image);
        assert_ne!(cloud.image, draw(&still(&src(""))).image, "{kind}");
    }
}

#[test]
fn grids_with_a_map_shares_and_fitted_cells_are_laid_out_by_us() {
    let r = draw(&still(
        "layout: grid {\n  map: |\n    head head head\n    nav  main main\n    nav  foot _\n  |\n  gap: 20\n}\nhead; nav; main: { p -> q }; foot: {width: fit}\nnav -> main\n",
    ));
    save("map", &r.image);
    let spot = |id: usize| r.text.spots[id].rect;
    assert!(spot(0).width() > spot(1).width() + spot(2).width());
    assert!(spot(1).height() > spot(3).height() + 20.0);
    assert!(spot(3).width() < spot(2).width() / 2.0);
    let r = draw(&still(
        "layout: grid {\n  widths: fit 2 1\n  columns: 3\n}\na; b: a much longer name; c\nd; e: {height: fit}; f: two\\nlines\n",
    ));
    save("shares", &r.image);
    let spot = |id: usize| r.text.spots[id].rect;
    assert!((spot(1).width() - 2.0 * spot(2).width()).abs() < 2.0);
    assert!(spot(0).width() < spot(2).width());
    assert!(spot(4).height() < spot(5).height());
    let r = draw(&still(
        "grid-rows: 1\na: {width: fit}\nb: {height: 200; width: 90}\nc: {height: fit}\n",
    ));
    save("fit", &r.image);
    let spot = |id: usize| r.text.spots[id].rect;
    assert!(spot(2).height() < spot(1).height() / 2.0);
    assert!((spot(2).center().y - spot(1).center().y).abs() < 2.0);
}

#[test]
fn numbered_messages_carry_badges() {
    let source = |style: &str| {
        format!(
            "x: Order {{ shape: sequence-diagram {{ numbered: {style} }}; a -> b: hello; b -- b: wait; b -> a: two\\nlines; a -> b; b -> a: ok {{ style.stroke-dash: 4 }} }}"
        )
    };
    for style in ["paired", "filled", "tinted", "inline"] {
        let r = draw(&still(&source(style)));
        save(&format!("numbers-{style}"), &r.image);
        let shown = texts(&r.text);
        let has = |t: &str| shown.contains(&t);
        if style == "inline" {
            assert!(has("1. hello") && has("4. ok"), "{shown:?}");
        } else {
            assert!(
                ["1", "2", "3", "4", "hello"].iter().all(|t| has(t)),
                "{shown:?}"
            );
        }
        assert!(!has("5"), "{shown:?}");
    }
    let r = draw(&still(
        "layout: sequence {numbered: true}\na; b\na -> b: start\ng: \"\" {shape: edge-group {branched: true; numbered: true}; yes: {a -> b: one; b -> a: two}; no: {a -> b: other}}\nb -> a: end\n",
    ));
    save("numbers-branches", &r.image);
    let shown = texts(&r.text);
    for t in ["1", "2a", "3a", "2b", "4"] {
        assert!(shown.contains(&t), "{t}: {shown:?}");
    }
}

#[test]
fn messages_take_time_and_participants_come_and_go() {
    let r = draw(&still(
        "layout: sequence\nclient -> server: slow {height: 80}\nserver -> db.create: open\ndb -> server: ready\nserver -> db.delete: close\nserver -> client: done\nclient -> server: gone {target-arrowhead.shape: cross; width: 100}\nclient -- client: wait\n",
    ));
    save("sequence-time", &r.image);
    let edge = |i: usize| &r.text.edges[i].points;
    assert!((edge(0)[1].y - edge(0)[0].y - 80.0).abs() < 1.0);
    assert!(edge(1)[0].y > edge(0)[1].y);
    let db = r
        .text
        .spots
        .iter()
        .find(|s| s.rect.contains(edge(1)[1] + vec2(2.0, 0.0)));
    assert!(
        db.is_some_and(|d| d.rect.height() > 30.0),
        "the header stands in the row"
    );
    let lost = edge(5);
    assert!((lost[1].x - lost[0].x - 100.0).abs() < 1.0, "{lost:?}");
    let r = draw(&still(
        "out: { in: Nested {layout: sequence; a -> b: one {height: 100}; g: Group {shape: edge-group; b -> a: two {height: 60}; a -> b: three}} }\nz -> out.in\n",
    ));
    save("sequence-nested", &r.image);
    let r = draw(&still(
        "layout: sequence {mirrored: true; numbered: true}\nteam: Team {shape: actor-group; a: Anna; b: Ben}\nc: Cloud\nteam.a -> team.b.job: start {height: 50}\nteam.b.job -> c.run: ask {height: 40}\nteam.b.job.note: thinks {shape: page}\nmid: Later {shape: sequence-diagram-checkpoint}\nc.run -> team.b.job: answer {height: 30}\nd: Disk\nteam.b.job -> d.create: make\nretry: Retry {shape: edge-group; team.b.job -> d: write {height: 30}; d -> team.b.job: ok}\nteam.b.job -> d.delete: drop\nteam.b.job -> team.a: done {height: 20}\nc -> team.b: lost {source-arrowhead.shape: cross}\n",
    ));
    save("sequence-all", &r.image);
}

fn refused(src: &str) -> String {
    let e = mermaid_render::render(&still(&format!("layout: sequence\n{src}")));
    e.err().unwrap_or_else(|| panic!("{src}")).msg
}

#[test]
fn messages_are_refused_with_the_words_of_the_original() {
    const FLIGHT: &str =
        "sequence item overlaps a message in flight. Use separate lanes or wait for its arrival";
    const ROW: &str = "sequence timeline items overlap on a shared row; give them separate rows or use disjoint participants";
    const FOLLOW: &str =
        "negative vertical-gap needs a following item in the same sequence frame or branch";
    const ONE_WAY: &str = "negative vertical-gap requires a one-way sequence message between different actors with positive height";
    let life = |word: &str, end: &str, move_it: &str| {
        format!(
            "actor b is used {word}. Move this item {move_it} b.{end} or use b.\"{end}\" for an ordinary span"
        )
    };
    let early = life("before creation", "create", "after");
    let late = life("after deletion", "delete", "before");
    let tall = "a; b; c; d\na -> b: x {height: 60; vertical-gap: -50}\n";
    let wide = "a; b; c\na -> c: x {height: 60; vertical-gap: -50}\n";
    let flat = "a; b; c; d\na -> b: x {vertical-gap: 0}\n";
    for (src, at, why) in [
        (
            "a -> b: x {height: -30}",
            "2:12",
            "sequence message height must be a non-negative integer: \"-30\"",
        ),
        ("a -> b: x {height: 40; vertical-gap: -30}", "2:24", FOLLOW),
        (
            "a -> b: x {height: 20; vertical-gap: -30}\nb -> a",
            "2:24",
            "vertical-gap cannot start the next item before dispatch. Use at least -20 for this height",
        ),
        ("a -> b: x {vertical-gap: -30}\nb -> a", "2:12", ONE_WAY),
        (
            "a <-> b: x {height: 40; vertical-gap: -30}\nb -> a",
            "2:25",
            ONE_WAY,
        ),
        ("a -> a.create: x", "2:1", "actor a cannot create itself"),
        (
            "a -> b.create: x\na -> b.create: y",
            "3:1",
            "actor b can only be created once. Use b.\"create\" for an ordinary span",
        ),
        (
            "a -> b.delete: x\nc -> b.delete: y",
            "3:1",
            "actor b can only be deleted once. Use b.\"delete\" for an ordinary span",
        ),
        ("a -> b: x\na -> b.create: y", "2:1", &early),
        ("a -> b.delete: x\na -> b.create: y", "2:1", &early),
        ("a -> b.delete: x\nb.n: hi {shape: page}", "3:1", &late),
        (&format!("{wide}a -> b: y"), "4:1", FLIGHT),
        (&format!("{wide}b -> b: y"), "4:1", FLIGHT),
        (&format!("{tall}a -> a: y"), "4:1", FLIGHT),
        (&format!("{tall}b.n: y {{shape: page}}"), "4:1", FLIGHT),
        (&format!("{tall}b -- b: y"), "4:1", FLIGHT),
        (
            &format!("{tall}m: y {{shape: sequence-diagram-checkpoint}}"),
            "4:1",
            FLIGHT,
        ),
        (&format!("{flat}b -> a: y"), "4:1", ROW),
        (&format!("{flat}a -> b: y"), "4:1", ROW),
        (&format!("{flat}b.n: y {{shape: page}}"), "4:1", ROW),
    ] {
        assert_eq!(refused(src), format!("{at}: {why}"), "{src}");
    }
    for src in [
        "a -> a: x {height: 30}".to_owned(),
        "a -> b.create: y {style.stroke: red}".to_owned(),
        "a -> b: x\na -> b.\"create\": y".to_owned(),
        "a -> b: x\na -> b.create: y\nb.create.style.fill: red".to_owned(),
        "a -> b: x\na <-> b.create: y".to_owned(),
        "a -> b: x\nb.create -> a: y".to_owned(),
        format!("{tall}b -> c: y"),
        format!("{tall}b -> b: y"),
        format!("{tall}a -> b: y"),
        format!("{tall}b <- a: y"),
        format!("{tall}c.n: y {{shape: page}}"),
        format!("{flat}b -> c: y"),
        format!("{flat}c -> d: y"),
    ] {
        let r = mermaid_render::render(&still(&format!("layout: sequence\n{src}\n")));
        assert!(r.is_ok(), "{src}: {:?}", r.err().map(|e| e.msg));
    }
    let outside = "a -> b: x {height: 30}\nb -> c: {vertical-gap: 30}\n";
    assert!(mermaid_render::render(&still(outside)).is_ok());
}

#[test]
fn sequences_look_like_the_original() {
    let src = "layout: sequence\na; b\na -> b: go\na -- a: later\nb -> a: ok {style.stroke-dash: 3}\ng: Retry {shape: edge-group; a -> b: again}\nh: Alt {shape: edge-group {branched: true}; \"[yes]\": {a -> b: one}; \"[no]\": {b -> a: two}}\na -> b: x {target-arrowhead.shape: cross; width: 100}\na -> b: gone {target-arrowhead.shape: cross; width: 500}\na -> b: x {target-arrowhead.shape: cross; width: 1}\n";
    let r = draw(&still(src));
    save("sequence-look", &r.image);
    let shown = texts(&r.text);
    for t in ["1", "2", "later", "Retry", "[yes]", "[no]"] {
        assert!(shown.contains(&t), "{t}: {shown:?}");
    }
    let line = |i: usize| &r.text.edges[i].points;
    let long = |i: usize| (line(i)[1].x - line(i)[0].x).abs();
    let lane = long(0);
    let pause = line(1);
    assert!(pause.len() == 2 && pause[0].y == pause[1].y, "{pause:?}");
    assert!(pause[0].x < line(0)[0].x && line(0)[0].x < pause[1].x);
    let at = |t: &str| label(&r, t);
    assert!((long(1) - at("later").width() - 37.5).abs() < 3.0);
    let sent = (0..r.text.edges.len()).map(long).filter(|l| *l > 1.0);
    let sent: Vec<f32> = sent.collect();
    let [short, whole, least, _divider] = sent[sent.len() - 4..] else {
        panic!("{sent:?}");
    };
    assert!((short - 100.0).abs() < 1.0, "{sent:?}");
    assert!((lane - whole - 14.0).abs() < 1.0, "{whole}");
    assert!(least > 60.0 && least < lane - 14.0, "{least}");
    let (yes, no) = (at("[yes]"), at("[no]"));
    assert!((yes.min.x - no.min.x).abs() < 1.0 && yes.min.x > line(0)[0].x);
    assert!((at("Retry").center().x - at("Alt").center().x).abs() < 1.0);
    let bare = draw(&still(
        "layout: sequence\na -> b: go\na -- b: rest\nb -> a: ok",
    ));
    assert_eq!(texts(&bare.text), ["a", "b", "go", "1", "rest", "ok", "2"]);
    let rest = &bare.text.edges[1].points;
    let on_line = label(&bare, "rest").center().y - rest[0].y;
    assert!(on_line.abs() < 2.0, "{on_line}");
    let off = still("layout: sequence {numbered: false}\na -> b: go\n");
    assert_eq!(texts(&draw(&off).text), ["a", "b", "go"]);
}

#[test]
fn mirrored_participants_look_like_their_headers() {
    let r = draw(&still(
        "layout: sequence {mirrored: true}\nAnn -> Bob: hello\n",
    ));
    save("sequence-mirrored", &r.image);
    let ann = r.text.labels.iter().filter(|l| l.text == "Ann");
    let ann: Vec<Rect> = ann.map(|l| l.rect).collect();
    let [top, bottom] = ann[..] else {
        panic!("{:?}", texts(&r.text))
    };
    let head = spot(&r, 1).expand(3.0);
    let pixel = |x: usize, y: f32| r.image[(head.min.x as usize + x, y.round() as usize)];
    for y in 0..head.height() as usize {
        for x in 0..14 {
            let y = head.min.y + y as f32;
            let copy = pixel(x, y + bottom.min.y - top.min.y);
            assert_eq!(pixel(x, y), copy, "{x} {y}");
        }
    }
}

#[test]
fn labels_at_the_ends_are_pills_beside_the_line() {
    let r = draw(&still(
        "direction: right\na -> b: {source-arrowhead: 1; target-arrowhead: 0..n {shape: cf-many}}\ns: {layout: sequence; c -> d: owns {label.near: outside-bottom-center; source-arrowhead: from; target-arrowhead: to {style: {fill: honeydew; stroke: green; font-color: green; stroke-width: 2; border-radius: 3}}}; d -> c: back {source-arrowhead: left}}\nf: {h -> g: bare {source-arrowhead: bare {style.fill: transparent}; target-arrowhead: many {style.bold: true}}}\n",
    ));
    save("pills", &r.image);
    let line = |i: usize| r.text.edges[i].points[0].y;
    let at = |t: &str| {
        let l = r.text.labels.iter().find(|l| l.text == t);
        l.unwrap_or_else(|| panic!("{t}: {:?}", texts(&r.text)))
            .rect
    };
    assert!(at("0..n").min.y > line(0), "below a level line");
    assert!(at("owns").min.y > line(1));
    assert!(
        at("to").max.y < line(1),
        "on the side the caption leaves free"
    );
    assert!(at("back").max.y < line(2) && at("left").min.y > line(2));
}

#[test]
fn patterns_take_a_colour_of_their_own() {
    let src = "a: \"\" {width: 80; height: 80; style.fill-pattern: dots {color: \"#ff0000\"}}\nb: \"\" {width: 80; height: 80; style: {fill-pattern: lines; fill-pattern.color: B1}}\nc: \"\" {width: 80; height: 80; style.fill-pattern: dots}\n";
    let r = draw(&still(src));
    save("patterns", &r.image);
    let count = |rgb: [u8; 3]| {
        let near = |c: &Color32| {
            let c = [c.r(), c.g(), c.b()];
            c.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) < 60)
        };
        r.image.pixels().iter().filter(|c| near(c)).count()
    };
    assert!(count([255, 0, 0]) > 100, "{}", count([255, 0, 0]));
    save(
        "patterns-board",
        &draw(&still("style.fill-pattern: dots {color: green}\na\n")).image,
    );
    let e = mermaid_render::render(&still("x\na.style.fill-pattern: dots {color: nocolour}\n"));
    let e = e.err().unwrap().msg;
    assert!(e.starts_with("2:1: ") && e.contains("nocolour"), "{e}");
}

#[test]
fn an_orthogonal_layout_comes_from_tala() {
    let src = "web -> api -> db\napi -> cache\nweb -> cdn\n";
    let r = draw(&still(&format!("layout: orthogonal\n{src}")));
    save("layout-orthogonal", &r.image);
    assert_eq!(r.image, engine("tala", src).image);
    assert_ne!(r.image, draw(&still(src)).image);
}

const ENGINES: [&str; 3] = ["elk", "dagre", "tala"];

fn engine(name: &str, src: &str) -> Rendered {
    let config = format!("vars: {{d2-config: {{layout-engine: {name}}}}}\n");
    draw(&still(&format!("{config}{src}")))
}

fn spot(r: &Rendered, line: u32) -> Rect {
    let s = r.text.spots.iter().find(|s| s.line == Some(line));
    s.unwrap_or_else(|| panic!("line {line}: {:?}", r.text.spots))
        .rect
}

fn route(r: &Rendered, line: u32) -> &[Pos2] {
    let on = |e: &&Edge| e.at.as_ref().is_some_and(|a| a.0 == line);
    let e = r.text.edges.iter().find(on);
    &e.unwrap_or_else(|| panic!("line {line}: {:?}", r.text.edges))
        .points
}

fn label(r: &Rendered, text: &str) -> Rect {
    let l = r.text.labels.iter().find(|l| l.text == text);
    l.unwrap_or_else(|| panic!("{text}: {:?}", texts(&r.text)))
        .rect
}

fn crosses(w: &[Pos2], r: Rect) -> bool {
    let steps = (w[0].distance(w[1]) as usize).max(1);
    (0..=steps).any(|i| r.contains(w[0].lerp(w[1], i as f32 / steps as f32)))
}

fn off_line(route: &[Pos2], p: Pos2) -> f32 {
    let near = route.windows(2).map(|w| {
        let along = w[1] - w[0];
        let t = (p - w[0]).dot(along) / along.length_sq().max(1e-6);
        p.distance(w[0] + along * t.clamp(0.0, 1.0))
    });
    near.fold(f32::INFINITY, f32::min)
}

fn tidy(name: &str, r: &Rendered) {
    let all: Vec<Rect> = r
        .text
        .spots
        .iter()
        .filter(|s| s.route.is_empty())
        .map(|s| s.rect)
        .collect();
    let holds = |o: &Rect| {
        all.iter()
            .any(|i| i != o && i.width() > 26.0 && o.contains_rect(*i))
    };
    let leaves = all.iter().filter(|r| r.width() > 26.0 && !holds(r));
    for leaf in leaves.filter(|_| name != "shapes") {
        for e in &r.text.edges {
            let through = e.points.windows(2).any(|w| crosses(w, leaf.shrink(3.0)));
            assert!(
                !through,
                "{name}: {} -> {} runs through {leaf:?}",
                e.from, e.to
            );
        }
    }
}

#[test]
fn ports_sit_on_the_border_and_their_lines_end_there() {
    let src = "store: Store\norders: Orders {\n  place: {shape: port; shape.side: left}\n  done: {shape: port; shape.side: right}\n  check: Check\n  place -> check\n  check -> done\n}\nmail: Mail\nstore -> orders.place: buy\norders.done -> mail\n";
    for name in ENGINES {
        let r = engine(name, src);
        save(&format!("ports-{name}"), &r.image);
        let (own, inner) = (spot(&r, 2), spot(&r, 5));
        assert!(own.contains_rect(inner), "{name}: {inner:?} in {own:?}");
        for (line, x) in [(3, own.left()), (4, own.right())] {
            let mark = spot(&r, line);
            assert!(
                (mark.center().x - x).abs() < 1.0,
                "{name}: {mark:?} {own:?}"
            );
            assert!(
                (mark.size() - vec2(10.0, 10.0)).length() < 1.0,
                "{name}: {mark:?}"
            );
            assert!(own.y_range().contains(mark.center().y), "{name}");
        }
        let (place, done) = (spot(&r, 3), spot(&r, 4));
        let buy = route(&r, 10);
        for (at, mark) in [
            (*buy.last().unwrap(), place),
            (route(&r, 6)[0], place),
            (*route(&r, 7).last().unwrap(), done),
            (route(&r, 11)[0], done),
        ] {
            assert!(
                (at.y - mark.center().y).abs() < 1.0,
                "{name}: {at} {mark:?}"
            );
            assert!(mark.expand(3.0).contains(at), "{name}: {at} {mark:?}");
        }
        assert!(buy[buy.len() - 2].x < place.left(), "{name}: from outside");
        assert!(route(&r, 6)[1].x > place.right(), "{name}: to the inside");
        assert!(!label(&r, "place").intersects(label(&r, "buy")), "{name}");
        tidy(name, &r);
    }
}

#[test]
fn a_port_without_a_side_follows_the_direction_and_its_lines() {
    for (direction, src, far) in [
        ("right", "a.o -> b.i", [vec2(1.0, 0.0), vec2(-1.0, 0.0)]),
        ("left", "a.o -> b.i", [vec2(-1.0, 0.0), vec2(1.0, 0.0)]),
        ("down", "a.o -> b.i", [vec2(0.0, 1.0), vec2(0.0, -1.0)]),
        ("up", "a.o -> b.i", [vec2(0.0, -1.0), vec2(0.0, 1.0)]),
        ("right", "a.o <- b.i", [vec2(-1.0, 0.0), vec2(1.0, 0.0)]),
        (
            "right",
            "a.o -> b.c; b.i -> b.c",
            [vec2(1.0, 0.0), vec2(-1.0, 0.0)],
        ),
        (
            "right",
            "a.o -> b.c; b.c -> b.i",
            [vec2(1.0, 0.0), vec2(1.0, 0.0)],
        ),
        ("right", "a.o -- b.i", [vec2(1.0, 0.0), vec2(-1.0, 0.0)]),
        ("right", "a -> b", [vec2(1.0, 0.0), vec2(1.0, 0.0)]),
    ] {
        let r = engine(
            "elk",
            &format!(
                "direction: {direction}\na: {{\n  o: {{shape: port}}\n}}\nb: {{\n  i: {{shape: port}}\n}}\n{src}\n"
            ),
        );
        for (own, port, way) in [(2, 3, far[0]), (5, 6, far[1])] {
            let (own, mark) = (spot(&r, own), spot(&r, port));
            let on = own.center() + way * own.size() / 2.0;
            let off = (mark.center() - on) * way.abs();
            assert!(
                off.length() < 1.0,
                "{direction}: {src}: {mark:?} on {own:?}"
            );
        }
    }
}

#[test]
fn a_marker_is_a_square_a_tab_or_nothing() {
    let r = engine(
        "elk",
        "direction: right\na: Service {\n  q: plain {shape: port; tooltip: \"More, here\"; link: https://example.com}\n  t: a tab {shape: port {side: right; icon: tab}}\n  n: none {shape: port; shape.side: bottom; shape.icon: none}\n  w: wide {shape: port; shape.side: top; style: {fill: \"#ff0000\"; border-radius: 4}}\n}\na.q -> b\na.t -> b\nc -> a.n\nd -> a.w\n",
    );
    save("ports-marks", &r.image);
    let own = spot(&r, 2);
    let (tab, text) = (spot(&r, 4), label(&r, "a tab"));
    assert!(
        (tab.width() - text.width() - 24.0).abs() < 2.0,
        "{tab:?} {text:?}"
    );
    assert!(
        (tab.center() - text.center()).length() < 1.5,
        "{tab:?} {text:?}"
    );
    assert!((tab.center().x - own.right()).abs() < 1.0);
    assert_eq!(spot(&r, 5), label(&r, "none"), "only its label is there");
    let up = route(&r, 10).last().unwrap();
    assert!((up.y - own.bottom()).abs() < 3.0, "{up} {own:?}");
    let wide = spot(&r, 6);
    assert!((wide.size() - vec2(10.0, 10.0)).length() < 1.0, "{wide:?}");
    let red = r.image.pixels().iter();
    assert!(red.filter(|c| c.r() > 200 && c.g() < 60).count() > 40);
    for name in ["plain", "none", "wide"] {
        assert!(own.contains_rect(label(&r, name)), "{name} stands inside");
    }
    let q = r.text.spots.iter().find(|s| s.line == Some(3)).unwrap();
    assert_eq!(q.tip, "More, here");
    assert_eq!(q.link, Some(Link::Url("https://example.com".into())));
}

#[test]
fn a_shape_grows_until_its_ports_have_room() {
    let ports: String = (1..=5)
        .map(|i| format!("  p{i}: number {i} {{shape: port; shape.side: left}}\n"))
        .collect();
    for name in ENGINES {
        for inner in ["", "  c: Child\n  p1 -> c\n  p5 -> c\n"] {
            let src = format!("a: A {{\n{ports}{inner}}}\nx -> a.p1; x -> a.p5\n");
            let r = engine(name, &src);
            let kind = if inner.is_empty() {
                "leaf"
            } else {
                "container"
            };
            save(&format!("ports-room-{kind}-{name}"), &r.image);
            let own = spot(&r, 1);
            let marks: Vec<Rect> = (2..7).map(|l| spot(&r, l)).collect();
            for w in marks.windows(2) {
                let gap = w[1].center().y - w[0].center().y;
                assert!(gap >= 45.0, "{name} {kind}: {gap}");
            }
            assert!(marks[0].top() > own.top() + 10.0, "{name} {kind}");
            if !inner.is_empty() {
                let child = spot(&r, 7);
                assert!(own.contains_rect(child), "{name}: {child:?} in {own:?}");
                assert!(
                    child.left() - marks[0].right() > 30.0,
                    "{name}: room for the lines"
                );
            }
            tidy(&format!("{name} {kind}"), &r);
        }
    }
}

#[test]
fn shapes_with_ports_have_the_sizes_of_the_original() {
    let port = |side: &str, n: usize| -> String {
        let one = |i| format!("{side}{i}: in {{shape: port; shape.side: {side}}}; ");
        (0..n).map(one).collect()
    };
    let four = |n: [usize; 4]| {
        let all = ["left", "right", "top", "bottom"].into_iter().zip(n);
        all.map(|(side, n)| port(side, n)).collect::<String>()
    };
    for (n, more, want) in [
        ([1, 0, 0, 0], "", [144.0, 95.0]),
        ([1, 1, 0, 0], "", [144.0, 95.0]),
        ([3, 0, 0, 0], "", [144.0, 187.0]),
        ([0, 0, 0, 1], "", [144.0, 113.0]),
        ([0, 0, 1, 1], "", [144.0, 137.0]),
        ([1, 0, 0, 1], "", [144.0, 149.0]),
        ([3, 0, 0, 1], "", [144.0, 241.0]),
        ([1, 0, 1, 0], "", [144.0, 113.0]),
        ([3, 0, 1, 0], "", [144.0, 204.0]),
        ([3, 0, 1, 1], "", [144.0, 230.0]),
        ([0, 1, 0, 0], "width: 300; height: 200", [300.0, 200.0]),
        ([0, 1, 0, 0], "width: 90; height: 40", [144.0, 95.0]),
        ([1, 0, 0, 0], "a: {width: 100; height: 100}", [240.0, 192.0]),
        ([0, 0, 1, 0], "a: {width: 100; height: 100}", [247.0, 252.0]),
        ([1, 1, 1, 1], "a: {width: 100; height: 100}", [367.0, 312.0]),
    ] {
        let name = if more.starts_with('a') { "Box" } else { "Host" };
        let r = engine("elk", &format!("h: {name} {{{}{more}}}", four(n)));
        let own = spot(&r, 1).size();
        let most = if name == "Box" { 31.0 } else { 2.0 };
        let off = own - vec2(want[0], want[1]);
        assert!(off.max_elem() <= most, "{n:?} {more}: {own} {want:?}");
        assert!(off.min_elem() >= -2.0, "{n:?} {more}: {own} {want:?}");
    }
}

#[test]
fn a_shape_with_one_line_to_a_port_stands_beside_it() {
    let host = |side: &str| format!("h: Host {{o: {{shape: port; shape.side: {side}}}}}\n");
    for name in ENGINES {
        for (side, way, far) in [
            ("right", vec2(1.0, 0.0), 101.0),
            ("left", vec2(-1.0, 0.0), 101.0),
            ("bottom", vec2(0.0, 1.0), 81.0),
            ("top", vec2(0.0, -1.0), 81.0),
        ] {
            let r = engine(name, &format!("{}h.o -> a\nh.o -> b\n", host(side)));
            save(&format!("beside-{side}-{name}"), &r.image);
            let mark = r.text.spots.iter().find(|s| s.rect.width() < 12.0);
            let at = mark.unwrap().rect.center();
            let [a, b] = [3, 4].map(|i| *route(&r, i - 1).last().unwrap());
            for p in [a, b] {
                let off = (p - at).dot(way);
                assert!((off - far).abs() < 5.0, "{name} {side}: {off}");
            }
            let across = vec2(way.y, way.x).abs();
            assert!((((a + b.to_vec2()) / 2.0 - at).dot(across)).abs() < 2.0);
            assert_eq!(route(&r, 2)[..2], route(&r, 3)[..2], "one trunk");
        }
        for (what, src) in [
            ("two lines", "h.o -> a\na -> b"),
            ("in a box", "h.o -> s.a"),
            ("its own port", "h.o -> a.p\na.p.shape: port"),
        ] {
            if name == "tala" {
                continue;
            }
            let r = engine(name, &format!("{}{src}\n", host("right")));
            let end = *route(&r, 2).last().unwrap();
            assert!(end.y > spot(&r, 1).bottom(), "{name}: {what}");
        }
    }
}

#[test]
fn a_line_may_end_on_a_line() {
    let src = "a: A\nb: B\nc: C\nd: D\na -> b: one\nc -> d: two\n(a -> b)[0] -> c: on\n(a -> b)[0] -> (c -> d)[0]\nd -- (a -> b)[0]: {style.stroke: \"#ff0000\"; style.stroke-width: 4}\n(c -> d)[0] -> e: next\n";
    for name in ENGINES {
        let r = engine(name, src);
        save(&format!("line-ends-{name}"), &r.image);
        let (one, two, on) = (route(&r, 5), route(&r, 6), route(&r, 7));
        let both = route(&r, 8);
        let red = *route(&r, 9).last().unwrap();
        for (what, host, at, most) in [
            ("start", one, on[0], 0.7),
            ("both, start", one, both[0], 0.7),
            ("both, tip", two, *both.last().unwrap(), 6.0),
            ("last end", one, red, 0.7),
            ("on the second", two, route(&r, 10)[0], 0.7),
        ] {
            let off = off_line(host, at);
            assert!(off <= most, "{name}: {what}: {at} is {off} off {host:?}");
        }
        for (p, q) in [(on[0], both[0]), (on[0], red), (both[0], red)] {
            assert!(p.distance(q) > 7.0, "{name}: two ends on one spot: {p} {q}");
        }
        let k = r.image.width() as f32 / r.text.size[0];
        let near = r.image.pixels().iter().enumerate().filter(|(i, c)| {
            let p = pos2((i % r.image.width()) as f32, (i / r.image.width()) as f32) / k;
            p.distance(red) < 7.0 && c.r() > 200 && c.g() < 80
        });
        assert!(
            near.count() > 100,
            "{name}: a dot in the colour of the line"
        );
        for t in ["one", "two", "on", "next"] {
            let own = label(&r, t).shrink(1.0);
            for p in [on[0], both[0], red] {
                assert!(!own.contains(p), "{name}: an end below {t}");
            }
        }
        tidy(name, &r);
    }
}

#[test]
fn ends_on_curves_bends_and_nested_lines_hold() {
    let r = draw(&still(
        "layout: cycle\na -> b -> c -> d -> a\n(a -> b)[0] -> d: skip\nc: {\n  p: {shape: port}\n}\nc.p -> (d -> a)[0]\n",
    ));
    save("line-ends-cycle", &r.image);
    let arc = |from: &str| {
        let e = r
            .text
            .edges
            .iter()
            .find(|e| e.from == from && e.at.as_ref().unwrap().0 == 1);
        &e.unwrap().points
    };
    assert!(off_line(arc("a"), route(&r, 2)[0]) < 1.0);
    assert!(off_line(arc("d"), *route(&r, 6).last().unwrap()) < 7.0);
    let r = draw(&still(
        "direction: right\nshop: Shop {\n  web -> pay: buy\n}\nbank: Bank\nshop.(web -> pay)[0] -> bank: tell\nrules -> shop.(web -> pay)[0]: {target-arrowhead: {shape: circle}}\n",
    ));
    save("line-ends-nested", &r.image);
    let host = route(&r, 2);
    assert!(off_line(host, route(&r, 5)[0]) < 0.7);
    assert!(off_line(host, *route(&r, 6).last().unwrap()) < 0.7);
    tidy("nested", &r);
}

#[test]
fn ports_work_in_grids_cycles_and_other_shapes() {
    for (name, src) in [
        (
            "cells",
            "grid-rows: 1\nx: Service {\n  in: {shape: port; shape.side: left}\n  out: {shape: port; shape.side: right}\n  a: parse; b: work\n  in -> a -> b -> out\n}\ny: Store {i: {shape: port; shape.side: left}}\nx.out -> y.i\n",
        ),
        (
            "grid",
            "x: Grid {\n  grid-columns: 2\n  in: {shape: port; shape.side: top}\n  a; b; c; d\n  in -> a\n  in -> d: far\n}\nu -> x.in\n",
        ),
        (
            "cycle",
            "layout: cycle\nx: Hub {\n  in: {shape: port; shape.side: left}\n  a; b\n  in -> a -> b\n}\ny; z\ny -> x.in\nx -> z -> y\n",
        ),
        (
            "shapes",
            "direction: right\nu: |go x := 1 | {p: {shape: port}}\nk: {shape: diamond; p: {shape: port; shape.side: left}; q: {shape: port; shape.side: left}; o: {shape: port}}\nu.p -> k.p\nw -> k.q\nk.o -> z -> y\n",
        ),
    ] {
        let r = draw(&still(src));
        save(&format!("ports-{name}"), &r.image);
        tidy(name, &r);
        for e in &r.text.edges {
            assert!(e.points.len() > 1, "{name}: {} -> {}", e.from, e.to);
        }
    }
}

const BANDS: &str = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI2MCIgaGVpZ2h0PSIzMCI+PHBhdGggZmlsbD0iI2YwMCIgZD0iTTAgMGgxMHYzMEgweiIvPjxwYXRoIGZpbGw9IiMwZjAiIGQ9Ik0xMCAwaDQwdjMwSDEweiIvPjxwYXRoIGZpbGw9IiMwMGYiIGQ9Ik01MCAwaDEwdjMwSDUweiIvPjwvc3ZnPg==";

#[test]
fn a_picture_fits_into_its_shape_as_written() {
    let places = [
        vec2(0.04, 0.04),
        vec2(0.04, 0.5),
        vec2(0.5, 0.5),
        vec2(0.96, 0.96),
    ];
    for (options, want) in [
        ("", "-rg-"),
        ("fit: contain", "-rg-"),
        ("fit: cover", "gggg"),
        ("fit: cover; position: center-left", "rrgg"),
        ("fit: fill", "rrgb"),
        ("fit: none; position: bottom-right", "---b"),
        ("fit: scale-down; position: top-left", "r---"),
    ] {
        let r = draw(&still(&format!(
            "a: {{shape: image {{src: \"{BANDS}\"; {options}}}; width: 120; height: 120}}\n"
        )));
        save(
            &format!("fit-{}", options.replace([':', ';', ' '], "")),
            &r.image,
        );
        let k = r.image.width() as f32 / r.text.size[0];
        let b = r.text.spots[0].rect;
        let got = places.map(|p| {
            let p = (b.min + p * b.size()) * k;
            match r.image[(p.x as usize, p.y as usize)].to_array() {
                [255, 0, 0, 255] => 'r',
                [0, 255, 0, 255] => 'g',
                [0, 0, 255, 255] => 'b',
                _ => '-',
            }
        });
        assert_eq!(got.iter().collect::<String>(), want, "{options}");
    }
}

#[test]
fn an_arranged_container_is_no_larger_than_its_cells_need() {
    for (options, count, want) in [
        ("grid {rows: 1; padding: 3; gap: 5}", 4, [1, 4]),
        ("grid {columns: 1; padding: 3; gap: 5}", 4, [4, 1]),
        ("grid {map: | _ a |; padding: 3; gap: 5}", 1, [1, 1]),
    ] {
        let names: Vec<String> = ('a'..='z').take(count).map(String::from).collect();
        let r = draw(&still(&format!(
            "x: {{\nlayout: {options}\n{}\n}}\n",
            names.join("\n")
        )));
        let cells: Vec<Rect> = (2..2 + count as u32).map(|l| spot(&r, l)).collect();
        let all = cells.iter().fold(Rect::NOTHING, |a, c| a.union(*c));
        let [rows, columns] = want.map(|n| n as f32);
        assert!(
            cells.iter().all(|c| c.height() < 60.0),
            "{options}: {cells:?}"
        );
        assert!(all.height() <= rows * 60.0, "{options}: {all:?}");
        let outer = spot(&r, 0);
        assert!(
            outer.max.y - all.max.y < 5.0,
            "{options}: {outer:?} {all:?}"
        );
        if columns > 1.0 {
            assert!(
                outer.max.x - all.max.x < 5.0,
                "{options}: {outer:?} {all:?}"
            );
        }
    }
}

#[test]
fn steps_draw_new_lines_with_their_badges_and_end_labels() {
    let config = "vars: {d2-config: {animate-interval: 1000; animate-duration: 400}}\n";
    let tala = config.replace("400", "400; layout-engine: tala");
    let numbers = "layout: sequence {numbered: true}\na -> b: one\nsteps: {1: {b -> a: two}; 2: {a -> b: three {target-arrowhead.shape: cross}}}\n";
    let ends = "a -> b: {target-arrowhead: x}\nsteps: {1: {b -> c: {target-arrowhead: y; source-arrowhead: z}}}\n";
    for (name, src) in [
        ("numbers", format!("{tala}{numbers}")),
        ("ends", format!("{tala}{ends}")),
        ("ends-elk", format!("{config}{ends}")),
    ] {
        let (r, f) = film(&src, false);
        let w = r.image.width() as u32;
        let stops = f.stops().to_vec();
        for (i, s) in stops.iter().enumerate().skip(1) {
            let before = f.paint(stops[i - 1].end - MS, w).unwrap();
            let half = f.paint(s.arrive - 100 * MS, w).unwrap();
            let now = f.paint(s.arrive, w).unwrap();
            save(&format!("steps-{name}-{i}-half"), &half);
            save(&format!("steps-{name}-{i}"), &now);
            assert!(half != before && half != now, "{name}: {}", s.path);
        }
    }
}

fn frames_of(src: &str) -> Vec<Value> {
    let none = NoteFiles::new(&Context::default());
    let files: Arc<dyn Files> = Arc::new(none);
    let view = View {
        boards: Boards::Auto,
        moving: true,
        ..View::default()
    };
    let d = d2_render::compile(src, view, &files, &Default::default()).unwrap();
    let step = d.tree.steps().next().unwrap();
    let all = step.tween_samples().chain([step]);
    all.map(|f| serde_json::to_value(f).unwrap()).collect()
}

fn spot_of(v: &Value) -> Pos2 {
    let number = |k: &str| v[k].as_f64().unwrap() as f32;
    pos2(number("x"), number("y"))
}

fn frame(shape: &Value) -> Rect {
    let number = |k: &str| shape[k].as_f64().unwrap() as f32;
    let size = vec2(number("width"), number("height"));
    let by = shape.get("motionOffset").map_or(Pos2::ZERO, spot_of);
    Rect::from_min_size(spot_of(&shape["pos"]) + by.to_vec2(), size)
}

#[test]
fn what_we_draw_stays_with_its_line_and_shape_in_every_frame() {
    let src = "vars: {d2-config: {animate-interval: 1000; animate-duration: 400}}\nlayout: grid {rows: 1; gap: 60}\na -> b: {target-arrowhead: x}\nb: {width: 60}\nc: {p: in {shape: port; shape.side: right}}\nd\nc -> d\n(a -> b)[0] -> c\nsteps: {1: {layout.rows: 2; c.width: 200}}\n";
    let frames = frames_of(src);
    assert!(frames.len() > 10, "{}", frames.len());
    let mut seen = std::collections::HashSet::new();
    for (i, f) in frames.iter().enumerate() {
        let shapes = f["shapes"].as_array().unwrap();
        let find = |id: &str| shapes.iter().find(|s| s["id"] == id);
        for c in f["connections"].as_array().unwrap() {
            let id = c["id"].as_str().unwrap();
            let route = c["route"].as_array().unwrap();
            for (k, end) in [("src", &route[0]), ("dst", &route[route.len() - 1])] {
                let end = spot_of(end);
                for (what, most) in [("dot", 0.6), ("label", 40.0)] {
                    if let Some(s) = find(&format!("{id}:{k}-{what}")) {
                        let off = frame(s).center().distance(end);
                        assert!(off <= most, "frame {i}: {id} {k}-{what} is {off} away");
                        seen.insert(what);
                    }
                }
            }
            assert!(c.get("classes").is_none(), "frame {i}: {c}");
        }
        let (owner, port) = (frame(find("c").unwrap()), frame(find("c.p").unwrap()));
        assert!((port.center().x - owner.right()).abs() <= 1.0, "frame {i}");
        let words = frame(find("c.p:label").unwrap());
        assert!(words.right() <= port.left() + 1.0, "frame {i}");
    }
    assert_eq!(seen.len(), 2, "{seen:?}");
}

#[test]
fn ports_and_line_ends_hold_while_the_layout_turns() {
    for name in ENGINES {
        let src = format!(
            "vars: {{d2-config: {{animate-interval: 1000; animate-duration: 400; layout-engine: {name}}}}}\ndirection: right\na: Aaa {{width: 90; o: {{shape: port}}}}\nb\na.o -> b: go\n(a.o -> b)[0] -> c\nsteps: {{1: {{direction: down; a.width: 200}}}}\n"
        );
        let mut far = 0.0f32;
        let frames = frames_of(&src);
        for (i, f) in frames.iter().enumerate() {
            let find = |list: &str, id: &str| {
                let all = f[list].as_array().unwrap();
                let found = all.iter().find(|s| s["id"] == id);
                let ids = || all.iter().map(|s| &s["id"]).collect::<Vec<_>>();
                let found = found.unwrap_or_else(|| panic!("{name} {i}: {id} {:?}", ids()));
                found.clone()
            };
            let line = |id: &str| -> Vec<Pos2> {
                let points = find("connections", id)["route"].as_array().unwrap().clone();
                points.iter().map(spot_of).collect()
            };
            let (host, tied) = (line("(a -> b)[0]"), line("(a -> c)[0]"));
            assert!(
                off_line(&host, tied[0]) < 2.0,
                "{name} {i}: {host:?} {tied:?}"
            );
            let (owner, port) = (frame(&find("shapes", "a")), frame(&find("shapes", "a.o")));
            let edge = owner.shrink(1.5);
            assert!(
                !edge.contains(port.center()),
                "{name} {i}: {owner:?} {port:?}"
            );
            let gap = port.expand(2.0).distance_to_pos(host[0]);
            assert!(gap < 1.0, "{name} {i}: {gap} {port:?} {:?}", host[0]);
            far = far.max(host[host.len() - 1].distance(host[0]));
        }
        assert!(frames.len() > 10 && far > 20.0, "{name}: {}", frames.len());
        let (r, f) = film(&src, false);
        let s = f.stops().to_vec();
        for k in 0..=4 {
            let at = f.paint(s[1].arrive - k * 80 * MS, r.image.width() as u32);
            save(&format!("turn-{name}-{}", 4 - k), &at.unwrap());
        }
    }
}

#[test]
fn cells_glide_when_their_layout_changes() {
    let map = |rows: &str| format!("map: |\n{rows}\n|");
    let grid = format!(
        "layout: grid {{gap: 10; {}}}\na; b; c; d\nsteps: {{\n1: {{layout.{}}}\n2: {{c: null; layout.{}}}\n3: {{c; layout.{}}}\n}}\n",
        map("a a b\nc d b"),
        map("a b b\nc d d"),
        map("a b b\na d d"),
        map("c b b\na d d"),
    );
    let ring = "layout: cycle\na -> b -> c -> a\nsteps: {1: {layout.start: right}; 2: {c -> d}}\n";
    let rows = "layout: grid {rows: 1; gap: 20}\na; b; c; d\nsteps: {1: {layout.rows: 2}; 2: {layout: grid {columns: 1}}}\n";
    for (name, src) in [("map", grid.as_str()), ("cycle", ring), ("rows", rows)] {
        let src = format!(
            "vars: {{d2-config: {{animate-interval: 1000; animate-duration: 400}}}}\n{src}"
        );
        let (r, f) = film(&src, false);
        let w = r.image.width() as u32;
        let stops = f.stops().to_vec();
        assert!(stops.len() > 2, "{name}");
        for (i, s) in stops.iter().enumerate().skip(1) {
            let before = f.paint(stops[i - 1].end - MS, w).unwrap();
            let half = f.paint(s.arrive - 200 * MS, w).unwrap();
            let now = f.paint(s.arrive, w).unwrap();
            save(&format!("cells-{name}-{i}-half"), &half);
            save(&format!("cells-{name}-{i}"), &now);
            assert!(half != before && half != now, "{name}: {}", s.path);
        }
        if name == "map" {
            let own = |i: usize| {
                let text = f.text(i);
                let all = &text.spots;
                let all: Vec<Rect> = all
                    .iter()
                    .filter(|s| s.route.is_empty())
                    .map(|s| s.rect)
                    .collect();
                all.iter().fold(Rect::NOTHING, |a, r| a.union(*r)).size()
            };
            assert!(
                own(1).x < 100.0,
                "the gap of the first board stays: {}",
                own(1)
            );
        }
    }
}

#[test]
fn ports_and_line_ends_are_not_for_sequences() {
    for (src, want) in [
        (
            "shape: sequence_diagram\na -> b\n(a -> b)[0] -> c\n",
            "3:1: connection endpoints are not supported in sequence diagrams",
        ),
        (
            "shape: sequence_diagram\na: {p: {shape: port}}\na -> b\n",
            "2:9: ports are not supported inside sequence diagrams",
        ),
    ] {
        let e = mermaid_render::render(&still(src)).err().unwrap().msg;
        assert!(e.starts_with(want), "{e}");
    }
}

#[test]
fn ports_and_line_ends_move_between_boards() {
    for name in ENGINES {
        let src = format!(
            "vars: {{d2-config: {{animate-interval: 1000; animate-duration: 400; layout-engine: {name}}}}}\na: Aaa {{\n  width: 80\n  o: {{shape: port; style.fill: white}}\n}}\nb: Bbb {{\n  i: {{shape: port}}\n}}\na.o -> b.i: go\n(a.o -> b.i)[0] -> log: note {{style.stroke: blue}}\nsteps: {{\n  1: {{ a.width: 240 }}\n  2: {{ a.o.style.fill: orange; ((a.o -> b.i)[0] -> log)[0].style.stroke: red }}\n  3: {{ c: Ccc {{i: {{shape: port}}}}; a.o -> c.i: more }}\n  4: {{ ((a.o -> b.i)[0] -> log)[0]: null; (a.o -> b.i)[0]: null }}\n}}\n"
        );
        let (r, f) = film(&src, false);
        let stops = f.stops().to_vec();
        assert_eq!(stops.len(), 5, "{name}");
        let w = r.image.width() as u32;
        for (i, s) in stops.iter().enumerate() {
            let mut j = still(&src);
            j.board.clone_from(&s.path);
            let one = draw(&j);
            let rest = f.text(i);
            let sorted = |t: &DiagramText| {
                let mut all: Vec<String> = texts(t).into_iter().map(String::from).collect();
                all.sort();
                all
            };
            assert_eq!(sorted(&rest), sorted(&one.text), "{name}: {}", s.path);
            assert_eq!(rest.edges.len(), one.text.edges.len(), "{name}: {}", s.path);
            let now = f.paint(s.arrive, w).unwrap();
            save(&format!("ports-film-{name}-{i}"), &now);
            if i == 0 {
                continue;
            }
            let before = f.paint(stops[i - 1].end - MS, w).unwrap();
            let half = f.paint(s.arrive - 200 * MS, w).unwrap();
            save(&format!("ports-film-{name}-{i}-half"), &half);
            let glides = half != before && half != now;
            assert_eq!(glides, i < 3, "{name}: {}: only given values glide", s.path);
        }
        assert!(!texts(&f.text(4)).contains(&"note"), "{name}");
    }
}

#[test]
fn large_numbers_end_in_a_picture_or_a_message() {
    let sequence = "shape: sequence-diagram\na -> b: one";
    for v in [
        "1000000",
        "1000000000",
        "9223372036854775807",
        "-9223372036854775808",
    ] {
        for src in [
            format!("{sequence} {{height: {v}}}\nb -> a: two"),
            format!("{sequence} {{height: 40; vertical-gap: {v}}}\nb -> a: two"),
            format!("{sequence} {{height: {v}; vertical-gap: -40}}\nb -> a: two"),
            format!("{sequence} {{target-arrowhead: {{shape: cross; width: {v}}}}}"),
            format!("layout: sequence {{gap: {v}}}\na -> b"),
            format!("layout: grid {{padding: {v}}}\na; b"),
            format!("layout: cycle\na -> b -> c -> a\na.width: {v}"),
            format!("layout: grid {{columns: 2; widths: 4294967295 1}}\na.width: {v}\nb"),
            format!("a.p: {{shape: port; width: {v}}}\nb -> a.p"),
        ] {
            let t = std::time::Instant::now();
            let got = mermaid_render::render(&still(&src));
            let told = got.err().is_none_or(|e| !e.msg.is_empty());
            assert!(
                told && t.elapsed().as_secs() < 20,
                "{src}: {:?}",
                t.elapsed()
            );
        }
    }
}

#[test]
#[ignore = "perf: cargo test --profile perf --features d2 d2_port_times -- --ignored --nocapture"]
fn d2_port_times() {
    for (shapes, lines) in [(30usize, 50usize), (100, 170), (300, 500)] {
        for ports in [false, true] {
            let end = |i: usize| match ports {
                true => format!("n{i}.p{}", i % 2),
                false => format!("n{i}"),
            };
            let mut src = String::new();
            for i in 0..shapes {
                src += &match ports {
                    true => format!("n{i}: {{p0: {{shape: port}}; p1: {{shape: port}}}}\n"),
                    false => format!("n{i}\n"),
                };
            }
            for i in 0..lines {
                let (a, b) = (i % shapes, (i * 7 + 1) % shapes);
                if a != b {
                    src += &format!("{} -> {}\n", end(a), end(b));
                }
            }
            let t = std::time::Instant::now();
            draw(&still(&src));
            let ms = t.elapsed().as_secs_f64() * 1e3;
            eprintln!("d2 {shapes} shapes, {lines} lines, ports {ports}: {ms:.0} ms");
        }
    }
}

#[test]
fn lines_between_the_same_shapes_of_a_grid_all_touch_both() {
    let mut wrong = Vec::new();
    for (way, map) in [("across", "| a b |"), ("down", "|\n  a\n  b\n|")] {
        for n in 2..=5 {
            for (text, label) in [("", ""), ("-words", ": some words")] {
                let lines = format!("a -> b{label}\n").repeat(n);
                let name = format!("newer-parallel-{way}-{n}{text}");
                let r = draw(&job(&format!("layout: grid {{map: {map}}}\n{lines}")));
                save(&name, &r.image);
                let board = board_of(&format!("layout: grid {{map: {map}}}\n{lines}"));
                let boxes = ["a", "b"].map(|id| frame(find(&board, "shapes", id)).expand(0.6));
                for c in board["connections"].as_array().unwrap() {
                    let route = c["route"].as_array().unwrap();
                    let at = |v: &Value, k: &str| v[k].as_f64().unwrap() as f32;
                    let ends = [route.first().unwrap(), route.last().unwrap()]
                        .map(|p| pos2(at(p, "x"), at(p, "y")));
                    for (b, p) in boxes.into_iter().zip(ends) {
                        if !b.contains(p) || b.shrink(6.0).contains(p) {
                            wrong.push(format!("{name}: {p:?} is not on {b:?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn messages_close_to_each_other_keep_their_captions_apart() {
    let head = "layout: sequence\na; b; c\n";
    let two = |gap: u32| format!("a -> b: xxx {{vertical-gap: {gap}}}\nb -> a: yyy\n");
    let three = "a -> b: xxx {vertical-gap: 15}\nb -> a: yyy {vertical-gap: 15}\na -> b: zzz\n";
    let aside = "a -> b: xxx {vertical-gap: 5}\nb -> c: yyy\n";
    let across = "a -> b: xxx {vertical-gap: 5}\na -> c: yyy\n";
    let sides = |above: &[bool]| above.to_vec();
    for (name, src, want) in [
        ("5", two(5), sides(&[true, false])),
        ("30", two(30), sides(&[true, false])),
        ("40", two(40), sides(&[true, true])),
        ("three", three.into(), sides(&[true, false, false])),
        ("aside", aside.into(), sides(&[true, true])),
        ("across", across.into(), sides(&[true, false])),
    ] {
        let r = engine("elk", &format!("{head}{src}"));
        save(&format!("newer-captions-{name}"), &r.image);
        let at = |text: &str| {
            r.text
                .labels
                .iter()
                .find(|l| l.text == text)
                .map(|l| l.rect)
        };
        let all: Vec<Rect> = ["xxx", "yyy", "zzz"].into_iter().filter_map(at).collect();
        assert_eq!(all.len(), want.len(), "{name}");
        for (i, (a, above)) in all.iter().zip(want).enumerate() {
            let line = route(&r, 3 + i as u32)[0].y;
            assert_eq!(a.center().y < line - 4.0, above, "{name} {i}: {a:?} {line}");
            for b in &all[i + 1..] {
                assert!(!a.intersects(*b), "{name}: {a:?} {b:?}");
            }
        }
    }
}
