use super::super::play::{Act, Plays};
use super::tests::{MS, changed, draw, film, job, save};
use super::*;

const HEAD: &str = "vars: {d2-config: {animate-interval: 1000; animate-duration: 400}}\n";

fn paths(f: &Arc<dyn Film>) -> Vec<&str> {
    f.stops().iter().map(|s| s.path.as_str()).collect()
}

fn round(f: &Arc<dyn Film>, way: &Way, times: usize) -> Vec<usize> {
    let (first, again) = way.parts();
    let parts = first.iter().chain(again.iter().cycle());
    let mut out: Vec<usize> = parts
        .take(first.len() + times * again.len())
        .flat_map(|p| p.clone().step_by(50 * MS as usize))
        .map(|at| f.stop_at(at))
        .collect();
    out.dedup();
    out
}

fn pass(
    (ctx, plays): (&egui::Context, &mut Plays),
    time: f64,
    (width, size): (f32, [f32; 2]),
) -> Duration {
    while plays.busy() {
        plays.poll(ctx);
        std::thread::sleep(Duration::from_millis(1));
    }
    let input = egui::RawInput {
        time: Some(time),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        let window = ui.ctx().viewport_id();
        plays.show((1, 0), (width, size), window, ui.ctx());
    });
    out.textures_delta.clear();
    let delays = out.viewport_output.values().map(|v| v.repaint_delay);
    delays.min().unwrap()
}

#[test]
fn a_link_into_a_layer_plays_its_steps_and_one_back_those_of_the_main_board() {
    let src = format!(
        "{HEAD}a: Aaa {{link: layers.x}}\nb: Bbb {{link: steps.1}}\nc: Ccc {{link: layers.y}}\nlayers: {{\n  x: {{\n    up: Up {{link: _}}\n    steps: {{ 1: {{ c }}; 2: {{ d }} }}\n  }}\n  y: {{ e }}\n  z: {{ f }}\n}}\nsteps: {{ 1: {{ s }}; 2: {{ t }} }}\n"
    );
    let (_, f) = film(&src, false);
    let boards = [
        "",
        "layers.x",
        "layers.x.steps.1",
        "layers.x.steps.2",
        "layers.y",
        "layers.z",
        "steps.1",
        "steps.2",
    ];
    assert_eq!(paths(&f), boards);
    let into = f.open(1, Open::Link(0));
    assert!(into.camera && into.round);
    assert_eq!(round(&f, &into, 2), [1, 2, 3, 1, 2, 3]);
    let late = f.open(1, Open::Link(6));
    assert_eq!(round(&f, &late, 2), [1, 2, 3, 1, 2, 3], "from a later step");
    for from in [1, 3] {
        let back = f.open(0, Open::Link(from));
        assert!(back.camera);
        assert_eq!(round(&f, &back, 2), [0, 5, 6, 7, 0, 5, 6, 7]);
    }
    let stays = f.open(6, Open::Link(0));
    assert!(!stays.camera && !stays.round, "a step is no other layer");
    assert_eq!(round(&f, &f.open(2, Open::Round), 1), [2, 3, 1, 2, 3]);
    let (_, again) = into.parts();
    let all: u64 = again.iter().map(|p| p.end - p.start).sum();
    assert_eq!(all, 3000 * MS, "each has its whole second");
    let camera = f.stops()[3].end - 650 * MS;
    let out = again.iter().all(|p| p.end <= camera || p.start > camera);
    assert!(out, "the way to the next layer stays out");
}

const NESTED: &str = "layers: {\n  a: { x.link: layers.more; layers: { more: { back.link: _ } } }\n  b: { y.link: layers.more; layers: { more: { z } } }\n}\n";

fn nested(duration: u64) -> (Rendered, Arc<dyn Film>) {
    let head = HEAD.replace(
        "animate-duration: 400",
        &format!("animate-duration: {duration}"),
    );
    film(&format!("{head}{NESTED}"), false)
}

#[test]
fn a_loop_shows_every_board_for_its_time_however_long_the_camera_takes() {
    for duration in [0, 400, 900, 1000, 4000] {
        let (_, f) = nested(duration);
        let more = ["layers.a.layers.more", "layers.b.layers.more"];
        assert_eq!(paths(&f), ["layers.a", more[0], "layers.b", more[1]]);
        for (to, how, seen) in [
            (0, Open::Link(1), vec![0, 2, 0, 2]),
            (0, Open::Round, vec![0, 2, 0, 2]),
            (2, Open::Round, vec![2, 0, 2, 0, 2]),
        ] {
            let way = f.open(to, how);
            assert_eq!(round(&f, &way, 2), seen, "{duration} {how:?}");
            let (_, again) = way.parts();
            for board in [0, 2] {
                let times = again.iter().flat_map(|p| p.clone().step_by(MS as usize));
                let shown = times.filter(|at| f.stop_at(*at) == board).count();
                assert_eq!(shown, 1000, "{duration} {how:?} {board}");
            }
            for at in again.iter().flat_map(|p| [p.start, p.end - 1]) {
                assert!(f.next_change(at) > 0, "{duration}: no camera at {at}");
            }
        }
    }
}

#[test]
fn a_loop_goes_on_after_a_camera_that_takes_longer_than_a_board() {
    let ctx = egui::Context::default();
    for (before, after) in [(1000, 1000), (400, 4000)] {
        let mut plays = Plays::default();
        let (r, f) = nested(before);
        let look = (r.image.width() as f32, r.text.size);
        let seen = |plays: &mut Plays, from: usize| {
            let stops = (from..from + 100).map(|i| {
                pass((&ctx, &mut *plays), i as f64 * 0.05, look);
                plays.stop(1).unwrap()
            });
            let mut stops: Vec<usize> = stops.collect();
            stops.dedup();
            stops
        };
        plays.load(1, Some(f), "");
        plays.act(1, Act::Board(1));
        assert_eq!(plays.open(1, 0), Some(true));
        let stops = seen(&mut plays, 0);
        assert!(stops.starts_with(&[0, 2, 0, 2]), "{before}: {stops:?}");
        let here = plays.stop(1);
        plays.load(1, Some(nested(after).1), "");
        assert_eq!(plays.stop(1), here, "an edit keeps the board");
        let stops = seen(&mut plays, 100);
        assert!(stops.len() > 4 && !stops.contains(&1), "{after}: {stops:?}");
    }
}

#[test]
fn a_step_inside_a_layer_is_entered_with_the_camera_too() {
    let src = format!(
        "{HEAD}a: Aaa {{link: layers.x.steps.1}}\nlayers: {{\n  x: {{ b; steps: {{ 1: {{ c }}; 2: {{ d }} }} }}\n}}\n"
    );
    let (r, f) = film(&src, false);
    let way = f.open(2, Open::Link(0));
    assert!(way.camera && way.round);
    assert_eq!(round(&f, &way, 1), [2, 3, 1, 2, 3]);
    let w = r.image.width() as u32;
    let last = f.paint(way.parts().0[0].end - 1, w).unwrap();
    let there = f.paint(f.stops()[2].arrive, w).unwrap();
    assert!(nearer(&last, &there, &r.image));
}

fn found(img: &ColorImage, like: impl Fn(Color32) -> bool) -> Rect {
    let w = img.width();
    let px = img.pixels().iter().enumerate().filter(|(_, p)| like(**p));
    let points = px.map(|(i, _)| pos2((i % w) as f32, (i / w) as f32));
    points.fold(Rect::NOTHING, |r, p| {
        r.union(Rect::from_min_size(p, vec2(1.0, 1.0)))
    })
}

fn distance(a: &ColorImage, b: &ColorImage) -> u64 {
    let far = |a: u8, b: u8| u64::from(a.abs_diff(b));
    let pixels = a.pixels().iter().zip(b.pixels());
    pixels
        .map(|(a, b)| far(a.r(), b.r()) + far(a.g(), b.g()) + far(a.b(), b.b()))
        .sum()
}

fn nearer(img: &ColorImage, to: &ColorImage, than: &ColorImage) -> bool {
    distance(img, to) * 10 < distance(img, than)
}

#[test]
fn a_layer_without_steps_stays_and_its_own_motion_goes_on() {
    let moving = "b -> c: {icon.style.animated: true}";
    for (inside, moves) in [(moving, true), ("b -> c", false)] {
        let src = format!(
            "{HEAD}direction: right\na: Aaa {{link: layers.x}}\nlayers: {{ x: {{ {inside} }}; y: {{ e }} }}\n"
        );
        let (r, f) = film(&src, false);
        let w = r.image.width() as u32;
        let way = f.open(1, Open::Link(0));
        assert!(way.camera && !way.round);
        let hold = way.parts().1[0].start;
        let img = |ms: u64| f.paint(hold + ms * MS, w).unwrap();
        for ms in [0, 700, 3000, 60_000] {
            assert_eq!(f.stop_at(hold + ms * MS), 1);
            let other = changed(&img(ms + 50), &img(ms + 150), r.text.size);
            assert_eq!(other.is_some(), moves, "{ms}");
        }
        let (ctx, mut plays) = (egui::Context::default(), Plays::default());
        plays.load(1, Some(f.clone()), "");
        let look = (w as f32, r.text.size);
        let pass = |plays: &mut Plays, time: f64| pass((&ctx, plays), time, look);
        pass(&mut plays, 0.0);
        assert_eq!(plays.open(1, 1), Some(true));
        let delays: Vec<Duration> = (0..40)
            .map(|i| pass(&mut plays, f64::from(i) * 0.05))
            .collect();
        assert_eq!(plays.stop(1), Some(1));
        let on = plays.bar(1).unwrap().playing;
        assert_eq!(on, Some(moves), "a board that stands still is not playing");
        assert_eq!(delays[39] < Duration::from_secs(1), moves, "{delays:?}");
        plays.act(1, Act::Toggle);
        if moves {
            plays.act(1, Act::Toggle);
        }
        let mut stops: Vec<usize> = (40..100)
            .map(|i| {
                pass(&mut plays, f64::from(i) * 0.05);
                plays.stop(1).unwrap()
            })
            .collect();
        stops.dedup();
        assert_eq!(stops[..3], [1, 2, 0], "the tour goes on from there");
    }
}

#[test]
fn a_link_takes_the_camera_and_the_time_of_the_diagram() {
    let layers = "a: \"\" {style.fill: red; link: layers.x}\nb\nlayers: { x: { c: \"\" {style.fill: blue; width: 300; height: 200} } }\n";
    let own = "vars: {d2-config: {animate-duration: 800}}\n";
    let still = draw(&job(&format!("{own}{layers}"))).extras;
    assert!(still.film.is_none() && still.zoom_ms == 800);
    for ms in [0u64, 900] {
        let head = HEAD.replace("animate-duration: 400", &format!("animate-duration: {ms}"));
        let (r, f) = film(&format!("{head}{layers}"), false);
        let way = f.open(1, Open::Link(0));
        assert_eq!(way.camera, ms > 0);
        if ms == 0 {
            continue;
        }
        let zoom = way.parts().0[0].clone();
        assert_eq!(zoom.end - zoom.start, ms * MS);
        let w = r.image.width() as u32;
        let first = f.paint(zoom.start, w).unwrap();
        assert!(first == f.paint(f.stops()[0].arrive, w).unwrap());
        let at = |ms: u64| {
            let img = f.paint(zoom.start + ms * MS, w).unwrap();
            save(&format!("click-{ms}"), &img);
            let portal = found(&img, |p| p.r() > 200 && p.g() < 130 && p.b() < 130);
            let inside = found(&img, |p| p.r() > 100 && p.g() < 100 && p.b() > 36);
            (portal, inside)
        };
        let middle = r.image.width() as f32 / 2.0;
        let seen = [0, 300, 600, 700, 800].map(at);
        let off = seen.map(|(p, _)| (p.center().x - middle).abs());
        assert!(off[0] > 20.0 && off[1] < off[0] && off[2] < 2.0, "{off:?}");
        let wide = seen.map(|(p, _)| p.width());
        assert!(wide.is_sorted() && wide[4] > wide[0] * 1.4, "{wide:?}");
        let [.., (outer, child), (last, grown)] = seen;
        assert!(outer.contains_rect(child) && last.contains_rect(grown));
        assert!(child.width() > 100.0 && grown.width() > child.width() * 1.3);
        let there = f.paint(f.stops()[1].arrive, w).unwrap();
        assert!(nearer(&f.paint(zoom.end - MS, w).unwrap(), &there, &first));
    }
}

const RED: fn(Color32) -> bool = |p| p.r() > p.g().max(p.b()).saturating_add(60);
const GREEN: fn(Color32) -> bool = |p| p.g() > p.r().max(p.b()).saturating_add(60);
const BLUE: fn(Color32) -> bool = |p| p.b() > p.r().max(p.g()).saturating_add(60);

fn colored(name: &str, color: &str, more: &str) -> String {
    format!(
        "{name}: \"\" {{width: 300; height: 200; style: {{fill: \"{color}\"; stroke: \"{color}\"}}; {more}}}\n"
    )
}

fn widths((r, f): &(Rendered, Arc<dyn Film>), from: u64, times: &[u64]) -> Vec<[f32; 3]> {
    let w = r.image.width() as u32;
    let at = |ms: &u64| {
        let img = f.paint(from + ms * MS, w).unwrap();
        [RED, GREEN, BLUE].map(|c| found(&img, c).width().max(0.0))
    };
    times.iter().map(at).collect()
}

fn falls(v: &[f32]) -> bool {
    v.windows(2).all(|w| w[1] < w[0] && w[1] > 100.0)
}

#[test]
fn the_camera_leaves_two_nested_layers_in_one_go_past_the_one_between() {
    let deep = colored("c", "#0000ff", "link: _._");
    let inner = colored("b", "#00ff00", "link: layers.y");
    let src = format!(
        "{HEAD}{}layers: {{\n  x: {{\n{inner}layers: {{ y: {{ {deep} }} }}\n  }}\n}}\n",
        colored("a", "#ff0000", "link: layers.x")
    );
    let tour = film(&src, false);
    let stops = tour.1.stops().to_vec();
    assert_eq!(paths(&tour.1), ["", "layers.x", "layers.x.layers.y"]);
    let back = tour.1.open(0, Open::Link(2));
    let camera = back.parts().0[0].clone();
    assert_eq!(camera.end - camera.start, 650 * MS);
    for from in [stops[2].end - 650 * MS, camera.start] {
        let seen = widths(&tour, from, &[0, 150, 200, 300, 350, 500, 600]);
        let of = |c: usize| -> Vec<f32> { seen.iter().map(|s| s[c]).collect() };
        let [red, green, blue] = [of(0), of(1), of(2)];
        assert!(falls(&blue[..3]) && blue[3..] == [0.0; 4], "{blue:?}");
        assert!(falls(&green[3..5]), "{green:?}");
        assert_eq!([green[0], green[6]], [0.0; 2], "only on the way");
        assert!(falls(&red[5..]) && red[..5] == [0.0; 5], "{red:?}");
    }
}

#[test]
fn the_camera_goes_from_a_layer_to_the_next_through_their_board() {
    let src = format!(
        "{HEAD}direction: right\n{}{}layers: {{\n  x: {{ {} }}\n  y: {{ {} }}\n}}\n",
        colored("a", "#ff0000", "link: layers.x"),
        colored("b", "#ff0000", "link: layers.y"),
        colored("c", "#00ff00", ""),
        colored("d", "#0000ff", ""),
    );
    let tour = film(&src, false);
    let leave = tour.1.stops()[1].end - 650 * MS;
    let seen = widths(&tour, leave, &[0, 60, 200, 325, 450, 600, 649]);
    let of = |c: usize| -> Vec<f32> { seen.iter().map(|s| s[c]).collect() };
    let [red, green, blue] = [of(0), of(1), of(2)];
    assert!(green[0] > green[1] && green[3..] == [0.0; 4], "{green:?}");
    assert!(red[0] == 0.0 && red[3] > 300.0 && red[6] == 0.0, "{red:?}");
    assert_eq!(red[2], red[3], "their board rests for a moment");
    assert!(blue[..4] == [0.0; 4] && blue[6] > blue[5], "{blue:?}");
}

fn icon_at(img: &ColorImage) -> f32 {
    let w = img.width();
    let mut rows = vec![0; w];
    for (i, _) in img.pixels().iter().enumerate().filter(|(_, p)| RED(**p)) {
        rows[i % w] += 1;
    }
    let most = *rows.iter().max().unwrap();
    let wide = (0..w).filter(|x| rows[*x] + 2 > most);
    let (sum, n) = wide.fold((0, 0), |(s, n), x| (s + x, n + 1));
    sum as f32 / n as f32
}

#[test]
fn a_moving_icon_goes_on_across_the_boards_instead_of_starting_again() {
    let src = "vars: {d2-config: {animate-interval: 1000; layout-engine: tala}}\na: {top: 0; left: 0; style.stroke: black}\nb: {top: 0; left: 500; style.stroke: black}\na -- b: {style.stroke: red; icon.shape: circle; icon.style.animated: 2800ms}\nsteps: {\n  1: { a.style.fill: white }\n  2: { a.style.fill: yellow }\n}\n";
    let (r, f) = film(src, false);
    let w = r.image.width() as u32;
    let x = |ms: u64| icon_at(&f.paint(ms * MS, w).unwrap());
    let speed = (x(900) - x(400)) / 500.0;
    assert!(speed > 0.02, "{speed}");
    for (before, after) in [(900, 1100), (1900, 2100)] {
        let step = x(after) - x(before);
        assert!((step - speed * 200.0).abs() < 3.0, "{step} at {after} ms");
    }
    assert!(x(2900) < x(2700) / 2.0, "the next one starts");
}

#[test]
fn what_is_animated_moves_until_the_end_of_a_board_that_was_reached_by_a_change() {
    for (what, src) in [
        ("line", "a -> b: {style.animated: true}\n"),
        ("shape", "a -> b\nb.style.animated: true\n"),
        (
            "legend",
            "a -> b\nvars: {d2-legend: {x: Xxx {style.animated: true}; y: Yyy}}\n",
        ),
    ] {
        let src =
            format!("{HEAD}{src}a.style.opacity: 1\nsteps: {{ 1: {{ a.style.opacity: 0.4 }} }}\n");
        let (r, f) = film(&src, false);
        let w = r.image.width() as u32;
        let s = f.stops()[1].clone();
        assert_eq!((s.end - s.arrive) / MS, 600, "{what}: a change, its rest");
        for at in [s.arrive, s.arrive + 300 * MS, s.end - 60 * MS] {
            let later = f.paint(at + 50 * MS, w).unwrap();
            assert!(f.paint(at, w).unwrap() != later, "{what} {at}");
        }
        let mut all = (s.arrive..s.end).step_by(20 * MS as usize);
        let rests = all.find(|t| f.next_change(*t) != 0);
        assert_eq!((rests, f.next_change(s.end - 1)), (None, 0), "{what}");
    }
}

#[test]
fn a_board_with_a_gliding_label_is_reached_before_the_camera_leaves_it() {
    let head = HEAD.replace("1000", "500");
    let src = format!(
        "{head}direction: right\na -> b: {{source-arrowhead: 1}}\nsteps: {{\n  1: {{\n    (a -> b)[0]: {{source-arrowhead: null; target-arrowhead: 1}}\n    b.link: layers.x\n    layers: {{ x: {{ c }} }}\n  }}\n}}\n"
    );
    let f = film(&src, false).1;
    assert_eq!(paths(&f), ["", "steps.1", "steps.1.layers.x"]);
    let s = &f.stops()[1];
    assert_eq!((s.end - s.arrive) / MS, 400, "the time of the camera");
}

#[test]
fn a_scenario_follows_the_one_before_it() {
    let head = HEAD.replace("animate-interval", "layout-engine: tala; animate-interval");
    let src = format!(
        "{head}a: \"\" {{width: 100; style.fill: \"#0000ff\"}}\nscenarios: {{\n  1: {{ a.style.fill: \"#ff0000\"; a.width: 200 }}\n  2: {{ a.style.fill: \"#00ff00\"; a.width: 300 }}\n}}\n"
    );
    let (r, f) = film(&src, false);
    let w = r.image.width() as u32;
    let s = f.stops().to_vec();
    let at = |t: u64| {
        let img = f.paint(t, w).unwrap();
        let [w, h] = img.resolution();
        let row = &img.pixels()[h / 2 * w..(h / 2 + 1) * w];
        let wide = row.iter().filter(|p| **p != img.pixels()[0]).count();
        (img.pixels()[h / 2 * w + w / 2], wide)
    };
    for (i, middle, wide) in [(1, [128u8, 0, 128], 150), (2, [128, 128, 0], 250)] {
        let (color, seen) = at(s[i - 1].end + 200 * MS);
        let near = [color.r(), color.g(), color.b()];
        let near = (0..3).all(|c| near[c].abs_diff(middle[c]) < 4);
        assert!(near, "{i}: {color:?}");
        assert!(seen.abs_diff(wide) < 4, "{i}: {seen}");
    }
}

#[test]
fn boards_with_notes_and_captions_stay_until_they_can_be_read() {
    let words = |n: usize| "word ".repeat(n);
    let src = format!(
        "{HEAD}a: Aaa\nsteps: {{\n  1: {{ annotation: {} }}\n  2: {{ annotation: null; a.annotation: {} }}\n  3: {{ a.annotation: null }}\n}}\n",
        words(20),
        words(40)
    );
    let (_, f) = film(&src, false);
    let hold: Vec<u64> = f.stops().iter().map(|s| (s.end - s.arrive) / MS).collect();
    let [none, some, more, last] = hold[..] else {
        panic!("{hold:?}");
    };
    assert_eq!((none, last), (1000, 600));
    assert!(some > 5000 && more > some + 5000, "{hold:?}");
}
