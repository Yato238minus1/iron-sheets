use super::super::d2_motion::Motion;
use super::super::d2_sheet::{Flat, Sheet, flat as rules};
use super::super::d2_values::{Ease, Value, clock, transform, worked_out};
use super::*;
use d2_rs_core::CancellationToken;
use image::RgbaImage;
use std::time::Duration;

const MS: u64 = 1_000_000;

fn page(body: &str) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'>{body}</svg>")
}

fn made(svg: &str) -> Option<Moving> {
    let mut budget = Budget::new(&CancellationToken::default());
    budget.until += Duration::from_secs(60);
    film(svg.as_bytes(), 100.0, &budget)
}

fn made_in_time(svg: &str) -> Option<Moving> {
    let mut budget = Budget::new(&CancellationToken::default());
    budget.until = Instant::now() + Duration::from_secs(2);
    film(svg.as_bytes(), 100.0, &budget)
}

fn play(name: &str, body: &str) -> Moving {
    let m = made(&page(body)).unwrap_or_else(|| panic!("{name} stands still"));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots");
    std::fs::create_dir_all(&dir).unwrap();
    for ms in [100, 350, 700] {
        let to = dir.join(format!("svg-film-{name}-{ms}.png"));
        std::fs::write(to, &m.frames[m.at(ms * MS).0]).unwrap();
    }
    m
}

fn shot(m: &Moving, ms: u64) -> RgbaImage {
    let png = &m.frames[m.at((ms * MS).max(1)).0];
    image::load_from_memory(png).unwrap().into_rgba8()
}

fn middle(img: &RgbaImage) -> [f64; 2] {
    let sum = img
        .enumerate_pixels()
        .fold([0.0; 3], |[x, y, all], (px, py, c)| {
            let a = f64::from(c[3]);
            [
                x + (f64::from(px) + 0.5) * a,
                y + (f64::from(py) + 0.5) * a,
                all + a,
            ]
        });
    [sum[0] / sum[2], sum[1] / sum[2]]
}

fn near(m: &Moving, ms: u64, want: [f64; 2]) {
    let got = middle(&shot(m, ms));
    let off = (got[0] - want[0]).hypot(got[1] - want[1]);
    assert!(off < 5.5, "{ms} ms: {got:?}, not {want:?}");
}

fn alpha(m: &Moving, ms: u64, x: u32) -> f64 {
    f64::from(shot(m, ms).get_pixel(x, 50)[3]) / 255.0
}

fn close(got: f64, want: f64, slack: f64) {
    assert!((got - want).abs() < slack, "{got}, not {want}");
}

fn dot(x: u32, values: &str, rest: &str) -> String {
    format!(
        "<circle cx='{x}' cy='50' r='10'><animate attributeName='opacity' values='{values}' {rest} repeatCount='indefinite'/></circle>"
    )
}

#[test]
fn a_turning_arc_goes_round_once_in_its_time() {
    let m = play(
        "arc",
        "<path d='M50 10A40 40 0 0 1 90 50' fill='none' stroke='red' stroke-width='8'><animateTransform attributeName='transform' type='rotate' from='0 50 50' to='360 50 50' dur='1s' repeatCount='indefinite'/></path>",
    );
    assert_eq!((m.lead, m.turn()), (0, 1000 * MS));
    let far = 40.0 * 2.0 / std::f64::consts::PI;
    near(&m, 0, [50.0 + far, 50.0 - far]);
    near(&m, 250, [50.0 + far, 50.0 + far]);
    near(&m, 500, [50.0 - far, 50.0 + far]);
    near(&m, 7750, [50.0 - far, 50.0 - far]);
}

#[test]
fn dots_that_begin_one_after_the_other_keep_their_distance() {
    let one = |x, begin: &str| dot(x, "1;0;1", &format!("dur='1s' begin='{begin}'"));
    let m = play(
        "dots",
        &(one(20, "0") + &one(50, "0.25s") + &one(80, "500ms")),
    );
    assert_eq!((m.lead, m.turn()), (500 * MS, 1500 * MS));
    close(alpha(&m, 100, 80), 1.0, 0.01);
    for turn in [0, 1000, 5000] {
        close(alpha(&m, 750 + turn, 20), 0.5, 0.1);
        close(alpha(&m, 750 + turn, 50), 0.0, 0.1);
        close(alpha(&m, 750 + turn, 80), 0.5, 0.1);
    }
}

#[test]
fn a_line_is_drawn_once_and_stays() {
    let m = play(
        "dash",
        "<path d='M0 50H100' stroke='red' stroke-width='20' stroke-dasharray='100'><animate attributeName='stroke-dashoffset' from='100' to='0' dur='1s' fill='freeze'/></path>",
    );
    let long = |ms| {
        let img = shot(&m, ms);
        (0..100).filter(|x| img.get_pixel(*x, 50)[3] > 128).count() as f64
    };
    close(long(250), 25.0, 4.0);
    close(long(750), 75.0, 4.0);
    close(long(1100), 100.0, 1.0);
    assert_eq!(m.at(9000 * MS), (m.ends.len() - 1, None));
}

#[test]
fn css_turns_a_shape_about_its_own_edge_and_fades_there_and_back() {
    let m = play(
        "css",
        "<style>/* } */ @keyframes turn { to { transform: rotate(1turn) } }
        .a { transform-box: fill-box; transform-origin: left center; animation: turn 1s linear infinite }</style>
        <rect class='a' x='50' y='45' width='30' height='10'/>",
    );
    near(&m, 0, [65.0, 50.0]);
    near(&m, 250, [50.0, 65.0]);
    near(&m, 500, [35.0, 50.0]);
    let m = play(
        "fade",
        "<style>@keyframes fade { from { opacity: 1 } 100% { opacity: 0 } }
        g > .b { animation-name: fade; animation-duration: .5s; animation-delay: -250ms; animation-iteration-count: infinite; animation-direction: alternate; animation-timing-function: linear }</style>
        <g><rect class='b' width='100' height='100'/></g>",
    );
    assert_eq!(m.turn(), 1000 * MS);
    close(alpha(&m, 0, 50), 0.5, 0.08);
    close(alpha(&m, 250, 50), 0.0, 0.08);
    close(alpha(&m, 500, 50), 0.5, 0.08);
    close(alpha(&m, 750, 50), 1.0, 0.08);
}

#[test]
fn a_colour_runs_through_what_lies_between() {
    let m = play(
        "colour",
        "<rect width='100' height='100' style='fill:green'><animate attributeName='fill' values='red;#00f;red' dur='2s' repeatCount='indefinite'/></rect>",
    );
    let c = shot(&m, 500).get_pixel(50, 50).0;
    let off = [127, 0, 127, 255]
        .iter()
        .zip(c)
        .map(|(a, b)| b.abs_diff(*a));
    assert!(off.max() < Some(6), "{c:?}");
}

#[test]
fn begins_that_wait_for_each_other_go_round() {
    let m = play(
        "chain",
        "<circle cy='50' cx='10' r='8'><animate id='a' attributeName='cx' begin='0;b.end+0.2s' from='10' to='90' dur='0.4s' fill='freeze'/><animate id='b' attributeName='cx' begin='a.end' from='90' to='10' dur='0.4s' fill='freeze'/></circle>",
    );
    assert_eq!((m.lead, m.turn()), (1000 * MS, 2000 * MS));
    for turn in [0, 1000, 3000] {
        near(&m, 200 + turn, [50.0, 50.0]);
        near(&m, 390 + turn, [88.0, 50.0]);
        near(&m, 600 + turn, [50.0, 50.0]);
        near(&m, 900 + turn, [10.0, 50.0]);
    }
}

#[test]
fn sums_steps_and_splines_are_worked_out() {
    let m = play(
        "sum",
        "<rect x='0' y='45' width='10' height='10' transform='translate(20 0)'><animateTransform attributeName='transform' type='translate' values='0;40' additive='sum' dur='1s' repeatCount='indefinite'/><animate attributeName='y' by='40' dur='1s' repeatCount='indefinite'/></rect>",
    );
    near(&m, 500, [45.0, 70.0]);
    let m = play(
        "steps",
        "<rect y='45' width='10' height='10'><animate attributeName='x' values='0;30;60' calcMode='discrete' keyTimes='0;0.5;0.8' dur='1s' repeatCount='indefinite'/><set attributeName='y' to='0' begin='1s'/></rect>",
    );
    near(&m, 450, [5.0, 50.0]);
    near(&m, 700, [35.0, 50.0]);
    near(&m, 1900, [65.0, 5.0]);
    close(Ease::new("ease").unwrap().at(0.5), 0.8024, 1e-3);
    assert_eq!(Ease::new("steps(4, start)").unwrap().at(0.3), 0.5);
    assert_eq!(clock("250ms"), clock(".25s"));
    let css = "translate(50%, 10px) rotate(0.5turn) scaleX(2)";
    let svg = transform(css, Some([40.0, 20.0]));
    assert_eq!(svg.unwrap(), "translate(20 10) rotate(180 0 0) scale(2 1)");
    let half = Value::new("0,0").mix(&Value::new("10 20"), 0.5);
    assert_eq!(half.to_string(), "5 10");
    assert_eq!(Value::new("M0-1.5.5e1z").to_string(), "M0 -1.5 5z");
}

#[test]
fn turns_without_a_common_length_are_stretched_a_little() {
    let one = |x, dur: &str| dot(x, "1;0", &format!("dur='{dur}'"));
    let m = play("exact", &(one(20, "2s") + &one(80, "3s")));
    assert_eq!(m.turn(), 6000 * MS);
    let odd = ["1.037s", "1.213s", "1.391s"];
    let m = play(
        "near",
        &(one(20, odd[0]) + &one(50, odd[1]) + &one(80, odd[2])),
    );
    assert!(m.turn() <= 20_000 * MS);
    let whole = m.turn() / MS;
    for x in [20, 50, 80] {
        close(alpha(&m, whole - 5, x), 0.0, 0.1);
        close(alpha(&m, whole + 5, x), 1.0, 0.1);
    }
}

#[test]
fn what_cannot_be_played_stands_still() {
    let rect = |inside: &str| {
        page(&format!(
            "<rect id='r' width='9' height='9'>{inside}</rect>"
        ))
    };
    let go = "attributeName='x' from='0' to='9' dur='1s'";
    let begins = |b: &str| rect(&format!("<animate id='a' {go} begin='{b}'/>"));
    let all = [
        ("nothing", rect("")),
        ("click", begins("click")),
        ("over", begins("r.mouseover+1s")),
        ("never", begins("indefinite")),
        ("missing id", begins("gone.end")),
        ("itself", begins("a.end")),
        (
            "a circle",
            rect(&format!(
                "<animate id='a' {go} begin='b.end'/><animate id='b' {go} begin='a.end'/>"
            )),
        ),
        (
            "no time",
            rect("<animate attributeName='x' from='0' to='9' dur='0s'/>"),
        ),
        (
            "no values",
            rect("<animate attributeName='x' values='' dur='1s'/>"),
        ),
        (
            "bad times",
            rect("<animate attributeName='x' values='1;2;3' keyTimes='0;1' dur='1s'/>"),
        ),
        (
            "a day",
            rect("<animate attributeName='x' from='0' to='9' dur='24h' repeatCount='indefinite'/>"),
        ),
        (
            "hover",
            page(
                "<style>@keyframes k{to{opacity:0}} rect:hover{animation:k 1s}</style><rect width='9' height='9'/>",
            ),
        ),
        (
            "cut",
            "<svg xmlns='http://www.w3.org/2000/svg'><animate".to_owned(),
        ),
        (
            "variable",
            page(
                "<style>@keyframes k{to{fill:var(--c)}} rect{animation:k 1s}</style><rect width='9' height='9'/>",
            ),
        ),
        ("css cut", page("<style>@keyframes k{to{opacity</style>")),
    ];
    for (name, svg) in all {
        assert!(made(&svg).is_none(), "{name}");
    }
    let mixed = begins("click").replace("</rect>", &format!("<animate {go}/></rect>"));
    assert!(made(&mixed).is_some());
}

#[test]
fn hostile_drawings_end_quickly() {
    let go = "attributeName='x' from='0' to='9'";
    let rect = "<rect width='9' height='9'";
    let own = |inside: &str| format!("{rect}>{inside}</rect>");
    let chain = |n: usize, dur: &str| {
        let one = |i: usize| {
            let first = if i == 0 { "0;" } else { "" };
            format!(
                "<animate id='a{i}' {go} dur='{dur}' begin='{first}a{}.end'/>",
                (i + n - 1) % n
            )
        };
        own(&(0..n).map(one).collect::<String>())
    };
    let frames: String = (0..1500)
        .map(|i| format!("{}%{{opacity:{i}}}", f64::from(i) / 15.0))
        .collect();
    let fade = "@keyframes k{to{opacity:0}}";
    let deep = |inside: &str, n: usize| "<g>".repeat(n) + inside + &"</g>".repeat(n);
    let all = [
        ("fast circle", chain(2, "0.001s")),
        ("no time", chain(3, "0s")),
        ("long chain", chain(900, "1s")),
        (
            "doubling",
            own(&format!(
                "<animate id='a' {go} dur='1s' begin='0;a.begin+0.01s;a.begin+0.011s'/>"
            )),
        ),
        (
            "begins",
            own(&format!(
                "<animate id='a' {go} dur='1s' begin='0{}'/>",
                ";a.end".repeat(70_000)
            )),
        ),
        (
            "many",
            own(&format!("<animate {go} dur='1s'/>").repeat(5000)),
        ),
        (
            "keyframes",
            format!(
                "<style>@keyframes k{{{frames}}} rect{{animation:k 1s infinite}}</style>{}",
                format!("{rect}/>").repeat(500)
            ),
        ),
        (
            "rules",
            format!(
                "<style>{fade}{}</style>{}",
                "rect{animation:k 1s}".repeat(1200),
                format!("{rect}/>").repeat(3000)
            ),
        ),
        (
            "selector",
            format!(
                "<style>{fade} {} rect{{animation:k 1s}}</style>{}",
                "g ".repeat(30),
                deep(&format!("{rect}/>"), 50)
            ),
        ),
        (
            "deep",
            deep(&own(&format!("<animate {go} dur='1s'/>")), 900),
        ),
        (
            "large",
            own(&format!(
                "<animate {go} dur='1s'/><!--{}-->",
                "x".repeat(600_000)
            )),
        ),
        (
            "numbers",
            own(
                "<animate attributeName='x' values='1e999;-1e999;nan' dur='1e300s' repeatCount='1e300'/>",
            ),
        ),
    ];
    for (name, body) in all {
        let began = Instant::now();
        let m = made_in_time(&page(&body));
        let took = began.elapsed();
        eprintln!("{name}: {took:?}");
        assert!(m.is_none(), "{name}");
        assert!(took < Duration::from_secs(4), "{name}: {took:?}");
    }
    let stop = CancellationToken::default();
    stop.cancel();
    let svg = page(&own(&format!("<animate {go} dur='1s'/>")));
    assert!(film(svg.as_bytes(), 100.0, &Budget::new(&stop)).is_none());
}

fn refused(name: &str, body: &str) {
    let began = Instant::now();
    let m = made_in_time(&page(body));
    let took = began.elapsed();
    eprintln!("{name}: {took:?}");
    assert!(m.is_none(), "{name}");
    assert!(took < Duration::from_secs(4), "{name}: {took:?}");
}

const R: &str = "<rect width='9' height='9'";

#[test]
fn a_loop_of_a_nanosecond_does_not_divide_by_zero() {
    let svg = page(&format!(
        "{R}><animate attributeName='x' from='0' to='9' dur='1.2e-9s' fill='freeze'/><animate attributeName='opacity' values='1;0' dur='3e-10s' repeatCount='indefinite'/></rect>"
    ));
    if let Some(m) = made(&svg) {
        m.at(5);
    }
    assert!(made(&svg).is_none());
    let m = Moving {
        frames: vec![Vec::new()],
        size: [1; 2],
        ends: vec![0],
        turns: None,
        lead: 0,
        still: None,
    };
    assert_eq!([0, 1, 5 * MS].map(|t| m.at(t).0), [0; 3]);
}

#[test]
fn many_stops_with_a_long_value_are_refused_before_they_are_copied() {
    let (stops, value) = ("0%,".repeat(5000), "1 ".repeat(6000));
    refused(
        "stops",
        &format!(
            "<style>@keyframes k {{ {stops}1% {{ stroke-dasharray: {value} }} }} rect {{ animation: k 1s }}</style>{R}/>"
        ),
    );
}

#[test]
fn a_style_of_the_largest_size_is_read_in_time() {
    let numbers = "1 ".repeat(16_000);
    let began = Instant::now();
    let css = format!(
        "<style>@keyframes k{{to{{stroke-dasharray:{numbers}}}}} rect{{animation:k 1s}}</style>"
    );
    let _ = made_in_time(&page(&format!("{css}{R}/>")));
    refused(
        "own style",
        &format!("{R} style='x:{}'><set/></rect>", "1 ".repeat(200_000)),
    );
    eprintln!("sheet of 32 KB: {:?}", began.elapsed());
    assert!(began.elapsed() < Duration::from_secs(8));
}

#[test]
fn long_values_are_read_in_one_go() {
    let points = "12.5 7 ".repeat(100_000 / 7);
    let began = Instant::now();
    assert!(Value::new(&format!("M{points}z")).weight() > 100_000);
    let honest = began.elapsed();
    let digits = "7".repeat(500_000);
    assert_eq!(Value::new(&digits).to_string(), digits);
    assert_eq!(Value::new("url(#a1) 2").to_string(), "url(#a1) 2");
    eprintln!("100 KB path: {honest:?}, both: {:?}", began.elapsed());
    assert!(began.elapsed() < Duration::from_secs(2));
    let path = format!("M0 0 {}", "1 ".repeat(250_000));
    let began = Instant::now();
    let _ = made_in_time(&page(&format!(
        "<path><animate attributeName='d' values='{path}' dur='1s'/></path>"
    )));
    assert!(began.elapsed() < Duration::from_secs(8));
}

#[test]
fn a_long_list_of_names_does_not_repeat_the_work() {
    let frames = "0%{opacity:0.5}".repeat(800);
    refused(
        "names",
        &format!(
            "<style>@keyframes k{{{frames}}} rect{{animation-name:{}k}}</style>{R}/>",
            "k,".repeat(9000)
        ),
    );
}

#[test]
fn large_rules_are_refused_before_they_are_read() {
    let sum = format!(
        "{R}><animate attributeName='opacity' values='0;1' additive='sum' dur='1s'/></rect>"
    )
    .repeat(900);
    let rule = |names: usize, all: usize| {
        format!(
            "<style>{}rect{{{}}}</style>",
            "rect,".repeat(names),
            "a:b;".repeat(all)
        )
    };
    refused("sums", &(rule(30, 4000) + &sum));
}

#[test]
fn many_names_times_many_declarations_are_refused_before_they_are_read() {
    let bomb = format!(
        "<style>{}g{{{}}}</style>{R}/>",
        "g,".repeat(80_000),
        "a:b;".repeat(60_000)
    );
    refused("selectors", &(bomb.clone() + "<set/>"));
    let began = Instant::now();
    assert!(at_rest(&page(&bomb), 64.0).is_none());
    assert!(began.elapsed() < Duration::from_secs(4));
}

#[test]
fn what_hides_from_a_limit_is_refused() {
    let fade = "@keyframes k{to{opacity:0}}";
    for hidden in ["a[x=\")\"]", "a[x=\"{\"]"] {
        refused(
            hidden,
            &format!(
                "<style>{fade} {hidden} g g g g {{color:red}} rect{{animation:k 1s}}</style>{R}/>"
            ),
        );
    }
    let go = "from='0' to='9' dur='1s'";
    refused(
        "markup",
        &format!("{R}><animate attributeName='x=\"1\"/&gt;&lt;g y' {go}/></rect>"),
    );
    let body = format!("{R}><animate attributeName='x' {go}/></rect>");
    assert!(made(&page(&body)).is_some());
    let entity = format!("<!DOCTYPE svg [<!ENTITY a \"b\">]>{}", page(&body));
    assert!(made(&entity).is_none());
}

fn at(m: &Moving, ms: u64, want: [f64; 2]) {
    let img = shot(m, ms);
    let got = middle(&img);
    let off = (got[0] - want[0]).hypot(got[1] - want[1]);
    assert!(off < 0.8, "{ms} ms: {got:?}, not {want:?}");
}

fn long(m: &Moving, ms: u64, y: u32) -> f64 {
    let img = shot(m, ms);
    let row = (0..img.width()).map(|x| f64::from(img.get_pixel(x, y)[3]) / 255.0);
    row.sum()
}

const TURN: &str = "@keyframes t{to{transform:rotate(360deg)}}";

#[test]
fn numbers_with_and_without_px_mix() {
    let m = play(
        "no-x",
        "<style>@keyframes k{to{x:80px}} rect{animation:k 1s linear infinite}</style><rect y='45' width='10' height='10'/>",
    );
    at(&m, 500, [45.0, 50.0]);
    let m = play(
        "px",
        "<style>@keyframes k{0%{stroke-dashoffset:0}100%{stroke-dashoffset:-60px}} path{animation:k 1s linear infinite}</style><path d='M0 50H100' stroke='red' stroke-width='20' stroke-dasharray='20 200'/>",
    );
    at(&m, 500, [40.0, 50.0]);
    let m = play(
        "radius",
        "<style>@keyframes k{to{r:30px}} circle{animation:k 1s linear infinite}</style><circle cx='50' cy='50' r='10'/>",
    );
    close(long(&m, 500, 50), 40.0, 1.0);
}

#[test]
fn the_outer_svg_turns_about_its_middle() {
    let svg = |head: &str, rect: &str| {
        let head = format!("<svg xmlns='http://www.w3.org/2000/svg' {head}><style>{TURN}</style>");
        made(&format!("{head}<rect {rect}/></svg>")).unwrap()
    };
    let m = svg(
        "viewBox='0 0 100 100' style='animation:t 1s linear infinite'",
        "x='70' y='45' width='20' height='10'",
    );
    at(&m, 500, [20.0, 50.0]);
    at(
        &m,
        200,
        [
            50.0 + 30.0 * 72f64.to_radians().cos(),
            50.0 + 30.0 * 72f64.to_radians().sin(),
        ],
    );
    let m = svg(
        "viewBox='25 25 50 50' style='animation:t 1s linear infinite;transform-origin:center'",
        "x='60' y='48' width='8' height='4'",
    );
    at(&m, 500, [22.0, 50.0]);
}

#[test]
fn what_an_element_inherits_is_where_it_starts() {
    let m = play(
        "inherit",
        "<style>@keyframes k{50%{fill:#93c5fd}} .a{animation:k 1s linear infinite}</style><g fill='#3b82f6'><rect class='a' width='100' height='100'/></g>",
    );
    assert_eq!(shot(&m, 0).get_pixel(50, 50).0, [0x3b, 0x82, 0xf6, 255]);
    let m = play(
        "current",
        "<style>g{color:#0000ff} @keyframes k{to{fill:#ff0000}} .a{animation:k 1s linear infinite}</style><g><rect class='a' width='100' height='100' fill='currentColor'/></g>",
    );
    assert_eq!(shot(&m, 0).get_pixel(50, 50).0, [0, 0, 255, 255]);
}

#[test]
fn what_plays_once_beside_a_chain_comes_to_its_end() {
    let spin = "<circle cx='50' cy='80' r='10'><animate id='a' attributeName='opacity' values='1;0' begin='0;a.end+0.2s' dur='0.8s'/></circle>";
    let m = play(
        "beside",
        &format!(
            "{spin}<path d='M0 20H100' stroke='red' stroke-width='10' stroke-dasharray='100'><animate attributeName='stroke-dashoffset' from='100' to='0' dur='5s' fill='freeze'/></path>"
        ),
    );
    assert_eq!((m.lead, m.turn()), (5000 * MS, 6000 * MS));
    for (ms, want) in [
        (1000, 20.0),
        (2500, 50.0),
        (4000, 80.0),
        (5500, 100.0),
        (60_500, 100.0),
    ] {
        close(long(&m, ms, 20), want, 1.0);
    }
    let m = play(
        "late",
        &format!(
            "{spin}<rect y='15' width='10' height='10' opacity='0'><set attributeName='opacity' to='1' begin='a.begin+1.5s' dur='0.4s'/></rect>"
        ),
    );
    for (ms, want) in [
        (600, 0.0),
        (1600, 10.0),
        (2100, 0.0),
        (2600, 10.0),
        (3100, 0.0),
        (9600, 10.0),
    ] {
        close(long(&m, ms, 20), want, 0.1);
    }
}

#[test]
fn a_way_to_a_value_starts_where_the_last_one_ended() {
    let m = play(
        "to",
        "<circle cx='10' cy='50' r='8'><animate id='a' attributeName='cx' to='90' dur='0.5s' fill='freeze'/><animate attributeName='cx' to='50' begin='a.end' dur='0.5s' fill='freeze'/></circle>",
    );
    at(&m, 500, [90.0, 50.0]);
    at(&m, 800, [66.0, 50.0]);
    at(&m, 1500, [50.0, 50.0]);
    let m = play(
        "to-sum",
        "<circle cx='10' cy='50' r='8'><animate attributeName='cx' to='50' additive='sum' dur='1s' repeatCount='indefinite'/></circle>",
    );
    at(&m, 500, [30.0, 50.0]);
}

#[test]
fn curves_run_as_written() {
    let m = play(
        "spline",
        "<rect y='45' width='10' height='10'><animate attributeName='x' values='0;80' calcMode='spline' keyTimes='0;1' keySplines='0.5 0 1 1' dur='1s' repeatCount='indefinite'/></rect>",
    );
    at(&m, 500, [27.2, 50.0]);
    let m = play(
        "own-curve",
        "<style>@keyframes k{0%{transform:translate(0);animation-timing-function:cubic-bezier(0.5,0,1,1)}to{transform:translate(80px)}} rect{animation:k 1s infinite}</style><rect y='45' width='10' height='10'/>",
    );
    at(&m, 500, [27.2, 50.0]);
    let m = play(
        "stairs",
        "<style>@keyframes k{to{transform:translate(80px)}} rect{animation:k 1s steps(4) infinite}</style><rect y='45' width='10' height='10'/>",
    );
    at(&m, 400, [25.0, 50.0]);
}

#[test]
fn several_movements_of_one_shape_come_together() {
    let m = play(
        "two",
        "<rect x='35' y='-5' width='10' height='10'><animateTransform attributeName='transform' type='translate' values='0;40' dur='1s' repeatCount='indefinite'/><animateTransform attributeName='transform' type='rotate' values='0;90' additive='sum' dur='1s' repeatCount='indefinite'/></rect>",
    );
    at(&m, 500, [20.0 + 800f64.sqrt(), 800f64.sqrt()]);
    let m = play(
        "both",
        "<style>@keyframes go{to{transform:translate(40px)}} @keyframes fade{to{opacity:0}} rect{animation:go 1s linear infinite, fade 2s linear infinite}</style><rect x='10' y='45' width='10' height='10'/>",
    );
    at(&m, 500, [35.0, 50.0]);
    close(alpha(&m, 500, 35), 0.75, 0.01);
    let m = play(
        "longer",
        "<style>@keyframes k{0%{transform:translate(0)}to{transform:translate(40px) scale(2)}} rect{animation:k 1s linear infinite}</style><rect x='15' y='25' width='10' height='10'/>",
    );
    at(&m, 500, [50.0, 45.0]);
    let m = play(
        "morph",
        "<path d='M0 0'><animate attributeName='d' values='M 0 0 H 20 V 20 H 0 z;M40 0H60V20H40z' dur='1s' repeatCount='indefinite'/></path>",
    );
    at(&m, 500, [30.0, 10.0]);
}

#[test]
fn a_colour_fades_without_getting_dark() {
    let m = play(
        "clear",
        "<style>@keyframes k{to{fill:transparent}} rect{animation:k 1s linear infinite}</style><rect width='100' height='100' fill='red'/>",
    );
    let c = shot(&m, 500).get_pixel(50, 50).0;
    assert!(c[0] > 250 && c[1] == 0 && c[3].abs_diff(127) < 3, "{c:?}");
}

#[test]
fn poses_are_held_for_the_same_time() {
    let values: String = (0..12).map(|i| format!("{} 50 50;", i * 30)).collect();
    let m = play(
        "poses",
        &format!(
            "<rect x='45' width='10' height='20'><animateTransform attributeName='transform' type='rotate' calcMode='discrete' values='{values}' dur='1s' repeatCount='indefinite'/></rect>"
        ),
    );
    assert_eq!(m.ends.len(), 12);
    let held = std::iter::once(&0)
        .chain(&m.ends)
        .zip(&m.ends)
        .map(|(a, b)| (b - a) / 100_000);
    assert!(
        held.clone().all(|h| h == 833),
        "{:?}",
        held.collect::<Vec<_>>()
    );
}

#[test]
fn prefixes_and_empty_begins_do_not_disturb() {
    let m = play(
        "prefix",
        "<style>@-webkit-keyframes t{to{x:1}} @keyframes t{to{-webkit-transform:rotate(360deg);transform:rotate(360deg)}} rect{transform-origin:50px 50px;-webkit-animation:t 9s;animation:t 1s linear infinite}</style><rect x='70' y='45' width='20' height='10'/>",
    );
    at(&m, 500, [20.0, 50.0]);
    let m = play(
        "empty",
        "<rect y='45' width='10' height='10'><animate id='a' attributeName='y' to='45' dur='1s'/><animate attributeName='x' from='50' to='90' begin='a.end;' dur='1s' fill='freeze'/></rect>",
    );
    at(&m, 500, [5.0, 50.0]);
    at(&m, 1500, [75.0, 50.0]);
}

#[test]
fn rules_count_as_on_a_wide_screen() {
    let body = "<rect x='70' y='45' width='20' height='10'/>";
    let go = "rect{transform-origin:50px 50px;animation:t 1s linear infinite}";
    for css in [
        format!(
            "@import url(x.css); {TURN} @media (prefers-reduced-motion: no-preference) {{ {go} }}"
        ),
        format!(
            "{TURN} {go} @media (prefers-reduced-motion:reduce) {{ rect{{animation:none}} @keyframes t{{to{{opacity:0}}}} }}"
        ),
        format!(
            "{TURN} {go} @media screen and (max-width:1px) {{ rect{{animation:none}} }} @media print{{rect{{animation:none}}}}"
        ),
        format!("@media not print {{ @media screen and (min-width:10px) {{ {TURN} {go} }} }}"),
    ] {
        at(
            &play("media", &format!("<style>{css}</style>{body}")),
            500,
            [20.0, 50.0],
        );
    }
}

#[test]
fn places_among_the_others_are_counted() {
    let shown = |rule: &str| -> Vec<usize> {
        let dots: String = (0..5)
            .map(|i| {
                let (kind, size) = if i == 2 {
                    ("ellipse", "rx='5' ry='5'")
                } else {
                    ("circle", "r='5'")
                };
                format!("<{kind} class='d' cx='{}' cy='50' {size}/>", 10 + 20 * i)
            })
            .collect();
        let css = format!(
            "@keyframes k{{from,to{{opacity:0}}}} @keyframes z{{to{{x:9px}}}} {rule}{{animation:k 1s infinite}} .z{{animation:z 1s infinite}}"
        );
        let m = play(
            "nth",
            &format!("<style>{css}</style><g>{dots}</g><rect class='z' width='1' height='1'/>"),
        );
        (0..5)
            .filter(|i| alpha(&m, 500, 10 + 20 * *i as u32) < 0.5)
            .collect()
    };
    for (rule, want) in [
        (".d:nth-child(2n+1)", vec![0, 2, 4]),
        (".d:nth-child( even )", vec![1, 3]),
        (".d:nth-child(-n+2)", vec![0, 1]),
        (".d:nth-child(4)", vec![3]),
        ("circle:nth-of-type(3)", vec![3]),
        (".d:first-child, .d:last-child", vec![0, 4]),
        (".d:nth-last-child(2)", vec![3]),
        ("circle:last-of-type", vec![4]),
        ("g > :nth-child(n+4)", vec![3, 4]),
        (".d:only-child", vec![]),
    ] {
        assert_eq!(shown(rule), want, "{rule}");
    }
    let late = play(
        "last",
        "<style>@keyframes k{to{opacity:0}} .d{animation:k 1s linear infinite} .d:last-child{animation-delay:-.5s}</style><g><circle class='d' cx='20' cy='50' r='9'/><circle class='d' cx='80' cy='50' r='9'/></g>",
    );
    close(alpha(&late, 200, 20), 0.8, 0.01);
    close(alpha(&late, 200, 80), 0.3, 0.01);
}

#[test]
fn a_shape_follows_a_path() {
    let shape = "<rect x='-10' y='-3' width='20' height='6'";
    let go = "dur='2s' repeatCount='indefinite'";
    let m = play(
        "path",
        &format!("{shape}><animateMotion path='M10 10H90V90' rotate='auto' {go}/></rect>"),
    );
    at(&m, 500, [50.0, 10.0]);
    close(long(&m, 500, 10), 20.0, 0.1);
    at(&m, 1500, [90.0, 50.0]);
    close(long(&m, 1500, 50), 6.0, 0.1);
    let m = play(
        "there-and-back",
        &format!(
            "{shape} transform='translate(0 20)'><animateMotion path='M10 10H90' keyPoints='0;1;0' keyTimes='0;0.5;1' calcMode='linear' {go}/></rect>"
        ),
    );
    at(&m, 500, [50.0, 30.0]);
    at(&m, 1500, [50.0, 30.0]);
    let m = play(
        "mpath",
        &format!(
            "<path id='p' fill='none' d='M10 10C10 10 90 10 90 10'/>{shape}><animateMotion {go} rotate='90'><mpath href='#p'/></animateMotion></rect>"
        ),
    );
    at(&m, 1000, [50.0, 10.0]);
    close(long(&m, 1000, 10), 6.0, 0.1);
    let m = play(
        "points",
        &format!(
            "{shape}><animateMotion values='10,10;30,10;90,10' calcMode='linear' {go}/></rect>"
        ),
    );
    at(&m, 1000, [30.0, 10.0]);
    let m = play(
        "paced",
        &format!("{shape}><animateMotion values='10,10;30,10;90,10' {go}/></rect>"),
    );
    at(&m, 1000, [50.0, 10.0]);
    let m = play(
        "by",
        &format!("{shape} transform='translate(20 20)'><animateMotion by='40 40' {go}/></rect>"),
    );
    at(&m, 1000, [40.0, 40.0]);
}

#[test]
fn variables_are_put_in() {
    let m = play(
        "var",
        "<style>:root{--far:80px} @keyframes k{to{transform:translate(var(--far))}} rect{animation:k 1s linear infinite;animation-delay:var(--late, 0s)}</style><rect y='15' width='10' height='10'/><g style='--late:-.5s;'><rect y='75' width='10' height='10' style='--other:1;fill:red'/></g>",
    );
    close(long(&m, 200, 20), 10.0, 0.2);
    let img = shot(&m, 200);
    assert!(img.get_pixel(21, 20)[3] == 255 && img.get_pixel(61, 80)[0] == 255);
}

#[test]
fn vs_codes_spinner_and_other_real_shapes_play() {
    let dots: String = (0..8)
        .map(|i| format!("<circle cx='{}' cy='5' r='1' style='opacity:0.3'/>", i + 1))
        .collect();
    let late: String = (2..9)
        .map(|i| {
            format!(
                "circle:nth-child({i}) {{ animation-delay: {}s; }}",
                0.075 * f64::from(i - 1)
            )
        })
        .collect();
    let m = made(&format!("<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><style>circle {{ animation: ball 0.6s linear infinite; }} {late} @keyframes ball {{ from {{ opacity: 1; }} to {{ opacity: 0.3; }} }}</style><g>{dots}</g></svg>")).unwrap();
    assert_eq!(m.turn() / MS - m.lead / MS, 600);
    assert!((525..560).contains(&(m.lead / MS)));
}

#[test]
fn new_ways_to_be_hostile_end_quickly() {
    let k = "@keyframes k{to{opacity:0}}";
    let go = "dur='1s' repeatCount='indefinite'";
    for (name, body) in [
        (
            "var circle",
            format!(
                "<style>{k} rect{{--a:var(--b);--b:var(--a);animation:k var(--a)}}</style>{R}/>"
            ),
        ),
        (
            "var bomb",
            format!(
                "<style>{k} rect{{{}--z:1s;animation:k var(--a0)}}</style>{R}/>",
                (0..90)
                    .map(|i| format!("--a{i}:var(--a{0}) var(--a{0});", i + 1))
                    .collect::<String>()
            ),
        ),
        (
            "var in all stops",
            format!(
                "<style>@keyframes k{{{}}} rect{{--z:{};--a:var(--z);animation:k 1s}}</style>{}",
                "0%{fill:var(--a)}".repeat(900),
                "x".repeat(900),
                format!("{R}/>").repeat(900)
            ),
        ),
        (
            "missing var",
            format!("<style>{k} rect{{animation:k var(--a)}}</style>{R}/>"),
        ),
        (
            "media",
            format!(
                "<style>{}{k}{}</style>{R}/>",
                "@media screen{".repeat(900),
                "}".repeat(900)
            ),
        ),
        (
            "no path",
            format!("{R}><animateMotion {go}><mpath href='#gone'/></animateMotion></rect>"),
        ),
        (
            "a point",
            format!("{R}><animateMotion path='M5 5' {go}/></rect>"),
        ),
        (
            "long paths",
            format!(
                "<path id='p' d='M0 0{}'/>{}",
                "L9 9L0 0".repeat(30_000),
                format!("{R}><animateMotion {go}><mpath href='#p'/></animateMotion></rect>")
                    .repeat(900)
            ),
        ),
        (
            "half paths",
            format!(
                "<path id='p' d='M0 0{}'/>{}",
                "L9 9L0 0".repeat(4000),
                format!("{R}><animateMotion {go}><mpath href='#p'/></animateMotion></rect>")
                    .repeat(900)
            ),
        ),
    ] {
        refused(name, &body);
    }
    let many = format!(
        "<style>{k} {}</style>{}",
        "rect:nth-child(2n+1){color:red} ".repeat(50),
        format!("{R}/>").repeat(9000)
    );
    let began = Instant::now();
    let _ = made_in_time(&page(&many));
    eprintln!("many brothers: {:?}", began.elapsed());
    assert!(began.elapsed() < Duration::from_secs(4));
}

#[test]
fn colours_that_cannot_be_read_do_not_break_the_diagram() {
    for (name, values) in [
        ("flood-color", "rgba(1,2,3);rgba(2,3,4)"),
        ("fill", "rgba(1);rgba(2)"),
    ] {
        let _ = made(&page(&format!(
            "{R}><animate attributeName='{name}' values='{values}' dur='1s'/></rect>"
        )));
    }
}

#[test]
fn a_short_variable_with_a_long_value_counts_in_full() {
    let (stops, long) = ("0%,".repeat(5000), "scale(1)".repeat(120));
    let many = "transform:var(--a);".repeat(11);
    let began = Instant::now();
    refused(
        "variables",
        &format!(
            "<style>:root{{--a:{long}}} @keyframes k{{{stops}1%{{{many}}}}} rect{{animation:k 1s}}</style>{R}/>"
        ),
    );
    assert!(
        began.elapsed() < Duration::from_millis(300),
        "{:?}",
        began.elapsed()
    );
}

#[test]
fn a_bar_grows_from_nothing_to_all() {
    let m = play(
        "bar",
        "<style>@keyframes w{from{width:0}to{width:100%}} rect{animation:w 1s linear infinite}</style><rect y='45' height='10'/>",
    );
    close(long(&m, 500, 50), 50.0, 4.0);
}

#[test]
fn what_blinks_is_hidden_only_at_the_end() {
    let m = play(
        "blink",
        "<style>@keyframes v{to{visibility:hidden}} rect{animation:v 1s steps(5,start) infinite}</style><rect width='100' height='100'/>",
    );
    let seen = [100, 300, 500, 700, 900].map(|ms| alpha(&m, ms, 50));
    assert_eq!(seen, [1.0, 1.0, 1.0, 1.0, 0.0]);
}

const GO: &str = "dur='1s' repeatCount='indefinite'";
const BAR: &str = "<rect y='45' width='10' height='10'";

#[test]
fn turns_add_up() {
    let m = play(
        "adds",
        &format!(
            "{BAR}><animate attributeName='x' from='0' to='20' dur='.5s' accumulate='sum' repeatCount='3' fill='freeze'/></rect>"
        ),
    );
    for (ms, x) in [(250, 15.0), (750, 35.0), (1250, 55.0), (5000, 65.0)] {
        at(&m, ms, [x, 50.0]);
    }
    let m = play(
        "adds-steps",
        &format!(
            "{BAR}><animate attributeName='x' values='0;10;20' calcMode='discrete' dur='.6s' accumulate='sum' repeatCount='2'/></rect>"
        ),
    );
    at(&m, 300, [15.0, 50.0]);
    at(&m, 900, [35.0, 50.0]);
    let m = play(
        "adds-turns",
        "<g transform='translate(50 50)'><rect x='20' y='-5' width='20' height='10'><animateTransform attributeName='transform' type='rotate' from='0' to='90' dur='.5s' accumulate='sum' repeatCount='indefinite'/></rect></g>",
    );
    assert_eq!(m.turn(), 2000 * MS);
    at(&m, 500, [50.0, 80.0]);
    at(&m, 1000, [20.0, 50.0]);
    at(&m, 3500, [50.0, 20.0]);
}

#[test]
fn an_end_a_limit_and_a_rule_for_new_starts_count() {
    let run = |name: &str, rest: &str| {
        play(
            name,
            &format!("{BAR}><animate attributeName='x' from='0' to='80' {rest}/></rect>"),
        )
    };
    let m = run("end", "dur='1s' end='0.5s' fill='freeze'");
    near(&m, 250, [25.0, 50.0]);
    near(&m, 3000, [45.0, 50.0]);
    let m = run(
        "end-back",
        "dur='1s' repeatCount='indefinite' end='click;1.5s'",
    );
    near(&m, 1250, [25.0, 50.0]);
    near(&m, 1600, [5.0, 50.0]);
    let m = run("max", "dur='1s' max='0.5s' fill='freeze'");
    near(&m, 3000, [45.0, 50.0]);
    let m = run("min", "dur='1s' min='0.5s' fill='freeze'");
    near(&m, 3000, [85.0, 50.0]);
    for (rule, x, late) in [
        ("always", 25.0, 85.0),
        ("whenNotActive", 75.0, 45.0),
        ("never", 75.0, 85.0),
    ] {
        let m = run(
            "restart",
            &format!("dur='1s' begin='0;0.625s;1.5s' restart='{rule}' fill='freeze'"),
        );
        near(&m, 875, [x, 50.0]);
        if rule != "always" {
            near(&m, 2000, [late, 50.0]);
        }
    }
    let grows = format!("{BAR}><animate attributeName='x' by='9' accumulate='sum' {GO}/></rect>");
    assert!(made(&page(&grows)).is_none());
    let waits = format!("{BAR}><animate attributeName='x' to='9' end='a.end' {GO}/></rect>");
    assert!(made(&page(&waits)).is_none());
}

#[test]
fn an_even_pace_needs_no_times() {
    let m = play(
        "even",
        &format!(
            "{BAR}><animate attributeName='x' values='0;20;80' keyTimes='0;.9;1' calcMode='paced' {GO}/></rect>"
        ),
    );
    at(&m, 100, [13.0, 50.0]);
    at(&m, 500, [45.0, 50.0]);
}

#[test]
fn a_path_may_have_several_pieces() {
    let m = play(
        "pieces",
        &format!(
            "<rect x='-5' y='-2' width='10' height='4'><animateMotion path='M10 10H50M50 90V50' rotate='auto' {GO}/></rect>"
        ),
    );
    at(&m, 200, [26.0, 10.0]);
    close(long(&m, 200, 10), 10.0, 0.1);
    at(&m, 700, [50.0, 74.0]);
    close(long(&m, 700, 74), 4.0, 0.1);
}

#[test]
fn a_turn_along_a_path_keeps_to_it_with_an_origin_of_its_own() {
    for origin in ["", "transform-origin:50px 50px", "transform-origin:center"] {
        let m = play(
            "origin",
            &format!(
                "<rect x='-10' y='-3' width='20' height='6' style='{origin}'><animateMotion path='M10 10H90V90' dur='2s' rotate='auto' repeatCount='indefinite'/></rect>"
            ),
        );
        at(&m, 500, [50.0, 10.0]);
        at(&m, 1500, [90.0, 50.0]);
        close(long(&m, 1500, 50), 6.0, 0.1);
    }
}

#[test]
fn sums_in_css_are_worked_out() {
    let m = play(
        "calc",
        &format!(
            "<style>@keyframes k{{to{{transform:translateX(calc(var(--far) * 2 + (10px - 5px) * 4))}}}} rect{{--far:30px;animation:k calc(500ms + .5s) linear infinite;animation-delay:calc(var(--i) * -0.25s)}}</style>{BAR} style='--i:1'/>"
        ),
    );
    at(&m, 300, [49.0, 50.0]);
}

#[test]
fn rules_find_their_shapes_like_a_browser() {
    let shown = |rule: &str| -> Vec<usize> {
        let ids = ["one", "two", "two-b", "last"];
        let dots = ids.iter().enumerate().map(|(i, id)| {
            let class = if i % 2 == 0 { "d even" } else { "d" };
            let x = 10 + 20 * i;
            format!("<circle id='{id}' class='{class}' cx='{x}' cy='50' r='5'/>")
        });
        let dots: String = dots.collect();
        let css = format!(
            "@keyframes k{{from,to{{opacity:0}}}} @keyframes z{{to{{x:9px}}}} {rule}{{animation:k 1s infinite}} .z{{animation:z 1s infinite}}"
        );
        let m = play(
            "rules",
            &format!("<style>{css}</style><g>{dots}</g><rect class='z' width='1' height='1'/>"),
        );
        let hidden = |i: &usize| alpha(&m, 500, 10 + 20 * *i as u32) < 0.5;
        (0..4).filter(hidden).collect()
    };
    for (rule, want) in [
        (".d:not(.even)", vec![1, 3]),
        (".d:not(.even):not(#last)", vec![1]),
        (".d:not(:first-child, .even)", vec![1, 3]),
        ("g > :is(#one, #last)", vec![0, 3]),
        (":where(svg g) .even", vec![0, 2]),
        ("#two ~ .d", vec![2, 3]),
        ("#one ~ .even ~ circle", vec![3]),
        ("svg #one ~ .d:not(.even)", vec![1, 3]),
        ("[id^='two']", vec![1, 2]),
        ("[id$=b]", vec![2]),
        ("[id*=\"o\"]", vec![0, 1, 2]),
        ("[class~=even]", vec![0, 2]),
        ("#one, .d::before, .d:after", vec![0]),
    ] {
        assert_eq!(shown(rule), want, "{rule}");
    }
}

#[test]
fn what_is_paused_keeps_its_pose_while_the_rest_plays() {
    let m = play(
        "paused",
        &format!(
            "<style>@keyframes k{{to{{transform:translate(80px)}}}} rect{{animation:k 1s linear infinite}} .p{{animation-delay:-.5s;animation-play-state:paused}}</style><rect y='15' width='10' height='10'/><g transform='translate(0 30)'>{BAR} class='p'/></g>"
        ),
    );
    for ms in [100, 600] {
        let img = shot(&m, ms);
        assert!(img.get_pixel(45, 80)[3] == 255 && img.get_pixel(5, 80)[3] == 0);
    }
    close(long(&m, 500, 20), 10.0, 0.2);
    let all = format!("<style>{TURN} rect{{animation:t 1s infinite paused}}</style>{R}/>");
    assert!(made(&page(&all)).is_none());
}

#[test]
fn what_a_browser_supports_counts() {
    let go = "rect{transform-origin:50px 50px;animation:t 1s linear infinite}";
    let off = "rect{animation:none}";
    for css in [
        format!("@supports (transform: rotate(1deg)) {{ {TURN} {go} }}"),
        format!("{TURN} {go} @supports not (display: grid) {{ {off} }}"),
        format!("{TURN} {go} @supports (-moz-appearance: none) {{ {off} }}"),
        format!("@supports (x:y) and (not (-ms-high-contrast:none)) {{ {TURN} {go} }}"),
    ] {
        let m = play(
            "supports",
            &format!("<style>{css}</style><rect x='70' y='45' width='20' height='10'/>"),
        );
        at(&m, 500, [20.0, 50.0]);
    }
}

#[test]
fn css_changes_the_form_of_a_path() {
    let m = play(
        "css-d",
        "<style>@keyframes k{to{d:path('M40 0H60V20H40z')}} path{animation:k 1s linear infinite}</style><path d='M 0 0 H 20 V 20 H 0 z'/>",
    );
    at(&m, 500, [30.0, 10.0]);
}

#[test]
fn css_filters_run_through_what_lies_between() {
    let m = play(
        "filter",
        "<style>@keyframes k{to{filter:blur(8px)}} rect{animation:k 1s linear infinite}</style><rect x='30' y='30' width='40' height='40'/>",
    );
    let soft = [50, 500, 950].map(|ms| alpha(&m, ms, 26));
    assert!(
        soft[0] < 0.05 && soft[0] < soft[1] && soft[1] < soft[2],
        "{soft:?}"
    );
    let m = play(
        "glow",
        "<style>@keyframes k{50%{filter:drop-shadow(0 0 6px #ff0000) brightness(1)}} rect{animation:k 1s linear infinite}</style><rect x='30' y='30' width='40' height='40'/>",
    );
    let glow = [10, 250, 500].map(|ms| shot(&m, ms).get_pixel(27, 50).0);
    assert!(glow[0][3] < 10 && glow[1][3] > 20, "{glow:?}");
    assert!(glow[2][0] > 250 && glow[2][3] > glow[1][3], "{glow:?}");
}

#[test]
fn a_property_we_cannot_draw_does_not_stop_the_others() {
    let m = play(
        "others",
        &format!(
            "<style>@keyframes k{{from{{clip-path:inset(0 100% 0 0);transform:translate(0)}}to{{clip-path:inset(0);transform:translate(80px)}}}} @keyframes b{{to{{box-shadow:0 0 2px red}}}} rect{{animation:k 1s linear infinite}} g{{animation:b 3s infinite}}</style><g>{BAR}/></g>"
        ),
    );
    assert_eq!(m.turn(), 1000 * MS);
    at(&m, 500, [45.0, 50.0]);
    let bad = [
        "attributeName='opacity' values='1;0;1' keyTimes='0;1'",
        "attributeName='xlink:href' values='#a;#b'",
        "attributeName='y' to='9' keySplines='x' calcMode='spline'",
        "values='1;0'",
    ];
    for bad in bad {
        let m = play(
            "broken-one",
            &format!(
                "{BAR}><animate {bad} {GO}/><animate attributeName='x' values='0;80' {GO}/></rect>"
            ),
        );
        at(&m, 500, [45.0, 50.0]);
        let waits = format!(
            "{BAR}><animate id='a' {bad} {GO}/><animate attributeName='x' values='0;80' begin='a.begin' {GO}/></rect>"
        );
        assert!(made(&page(&waits)).is_none(), "{bad}");
    }
}

#[test]
fn single_transform_properties_and_flips_play() {
    let shape = "<rect x='50' y='45' width='30' height='10'/>";
    let run = |name: &str, frames: &str| {
        play(
            name,
            &format!(
                "<style>@keyframes k{{{frames}}} rect{{transform-origin:50px 50px;animation:k 1s linear infinite}}</style>{shape}"
            ),
        )
    };
    let m = run("rotate", "to{rotate:360deg}");
    at(&m, 500, [35.0, 50.0]);
    let m = run("move", "to{translate:20px 40px}");
    at(&m, 500, [75.0, 70.0]);
    let m = run("scale", "to{scale:2;opacity:1}");
    close(long(&m, 500, 50), 45.0, 0.2);
    let m = run(
        "scale-turn",
        "from{rotate:180deg;scale:1}to{rotate:180deg;scale:1.6}",
    );
    at(&m, 500, [30.5, 50.0]);
    let m = run(
        "flip",
        "from{transform:perspective(400px) rotateY(0)}to{transform:perspective(400px) rotateY(360deg)}",
    );
    close(long(&m, 167, 50), 15.0, 1.0);
    at(&m, 500, [35.0, 50.0]);
    let m = run("flat", "to{transform:translateZ(0) rotateZ(360deg)}");
    at(&m, 500, [35.0, 50.0]);
}

#[test]
fn css_moves_a_shape_along_a_path() {
    let m = play(
        "offset",
        "<style>@keyframes k{0%{offset-distance:0%}100%{offset-distance:100%}} rect{offset-path:path('M10 10H90V90');animation:k 2s linear infinite} .r{offset-rotate:0deg}</style><g><rect x='-10' y='-3' width='20' height='6'/></g>",
    );
    at(&m, 500, [50.0, 10.0]);
    at(&m, 1500, [90.0, 50.0]);
    close(long(&m, 1500, 50), 6.0, 0.1);
    let m = play(
        "offset-flat",
        "<style>@keyframes k{to{offset-distance:100%}}</style><rect x='-10' y='-3' width='20' height='6' style=\"offset-path:path('M10 10H90V90');offset-rotate:0deg;animation:k 2s linear infinite\"/>",
    );
    at(&m, 1500, [90.0, 50.0]);
    close(long(&m, 1500, 50), 20.0, 0.1);
}

#[test]
fn a_line_with_a_length_of_its_own_is_drawn_whole() {
    let draw = |shape: &str| {
        play(
            "path-length",
            &format!(
                "<style>@keyframes k{{to{{stroke-dashoffset:0}}}} .l{{fill:none;stroke:red;stroke-width:8;stroke-dasharray:1;stroke-dashoffset:1;animation:k 1s linear forwards}}</style>{shape}"
            ),
        )
    };
    let m = draw("<path class='l' pathLength='1' d='M0 50C20 50 80 50 100 50'/>");
    for (ms, want) in [(250, 25.0), (500, 50.0), (3000, 100.0)] {
        close(long(&m, ms, 50), want, 4.0);
    }
    let m = draw("<g><circle class='l' pathLength='1' cx='50' cy='50' r='40'/></g>");
    let ink = |ms| {
        let img = shot(&m, ms);
        img.pixels().map(|p| f64::from(p[3]) / 255.0).sum::<f64>()
    };
    close(ink(500) / ink(3000), 0.5, 0.05);
    let round = 2.0 * std::f64::consts::PI * 40.0 * 8.0;
    close(ink(3000) / round, 1.0, 0.01);
}

#[test]
fn what_stands_still_beside_a_motion_has_its_own_look() {
    let m = play(
        "look",
        "<style>:root{--ink:#00ff00} @keyframes k{to{opacity:.5}} .z{animation:k 1s infinite} .a{fill:var(--ink)} rect:not(.a):not(.z){fill:#0000ff}</style><rect class='a' width='50' height='100'/><rect x='50' width='50' height='100'/><rect class='z' width='1' height='1'/>",
    );
    let img = shot(&m, 500);
    assert_eq!(img.get_pixel(25, 50).0, [0, 255, 0, 255]);
    assert_eq!(img.get_pixel(75, 50).0, [0, 0, 255, 255]);
}

#[test]
fn springs_written_as_a_list_of_points_play() {
    let m = play(
        "points-ease",
        &format!(
            "<style>@keyframes k{{to{{transform:translate(80px)}}}} rect{{animation:k 1s linear(0, 0.75 25%, 1) infinite}}</style>{BAR}/>"
        ),
    );
    at(&m, 100, [29.0, 50.0]);
    at(&m, 800, [79.7, 50.0]);
}

fn in_one_piece(svg: &str, kind: &str) -> Option<Option<Smil>> {
    let doc = parsed(svg).unwrap();
    let n = doc.descendants().find(|n| n.tag_name().name() == kind)?;
    Smil::new(n, n.id(), None, &|_| None)
}

fn ruled(css: &str, body: &str, budget: &Budget) -> bool {
    let svg = page(body);
    let mut all = Flat::default();
    rules(css, 0, &mut all).is_some() && Sheet::new(&all, &parsed(&svg).unwrap(), budget).is_some()
}

#[test]
fn turns_that_add_up_are_weighed_before_they_are_copied() {
    let adds = |numbers: usize, turns: usize| {
        let v = "1 ".repeat(numbers);
        let svg = page(&format!(
            "<animate attributeName='stroke-dasharray' values='{v};{v}' dur='1s' repeatCount='{turns}' accumulate='sum'/>"
        ));
        in_one_piece(&svg, "animate").unwrap().is_some()
    };
    assert!(adds(1000, 10) && adds(1, 200));
    assert!(!adds(1000, 200) && !adds(1, 60_000));
}

#[test]
fn the_values_of_all_animations_are_weighed_together() {
    let many = |n: usize| {
        let one = format!(
            "{R}><animate attributeName='x' values='0;1' dur='.05s' accumulate='sum' repeatCount='100'/></rect>"
        );
        made(&page(&one.repeat(n))).is_some()
    };
    assert!(many(20));
    assert!(!many(400));
}

#[test]
fn a_long_value_is_not_copied_to_every_key_or_shape() {
    let names = |n: usize| (0..n).map(|_| "1%,").collect::<String>();
    let turn = |n: usize| {
        format!(
            "<style>@keyframes k{{{}2%{{transform:none}}to{{transform:{}}}}} rect{{animation:k 1s}}</style>{R}/>",
            names(n),
            "scaleX(1)".repeat(1000)
        )
    };
    assert!(made(&page(&turn(3))).is_some());
    assert!(made(&page(&turn(1500))).is_none());
    let k = "@keyframes k{to{opacity:0}} .k{animation:k .1s}";
    let go = "<rect class='k' width='9' height='9'/>";
    let long = |n: usize| "1 ".repeat(n);
    let fixed = |n: usize| {
        let all = "<rect width='9' height='9'/>".repeat(9000);
        let css = format!("{k} rect:not(b){{stroke-dasharray:{}}}", long(n));
        page(&format!("<style>{css}</style>{go}{all}"))
    };
    assert!(made(&fixed(10)).is_some() && made(&fixed(300)).is_none());
    let dashed = |n: usize| {
        let all = "<path pathLength='1' d='M0 0H9'/>".repeat(9000);
        let line = format!("<g stroke-dasharray='{}'>{all}</g>", long(n));
        page(&format!("<style>{k}</style>{go}{line}"))
    };
    assert!(made(&dashed(10)).is_some() && made(&dashed(300)).is_none());
}

#[test]
fn every_limit_of_a_style_sheet_holds() {
    let calm = Budget::new(&CancellationToken::default());
    let k = "@keyframes k{to{opacity:0}}";
    let nested = |n: usize| {
        format!(
            "rect{}a{}{{animation:k 1s}}",
            ":not(".repeat(n),
            ")".repeat(n)
        )
    };
    let inside = |n: usize| {
        format!(
            "{}rect{{animation:k 1s}}{}",
            "@supports (x:y){".repeat(n),
            "}".repeat(n)
        )
    };
    let parts = |n: usize| format!("{}rect{{animation:k 1s}}", "g ".repeat(n - 1));
    let shapes = |n: usize| format!("{R}/>").repeat(n);
    let listed = |n: usize| format!("rect:not({}b){{animation:k 1s}}", "b,".repeat(n - 1));
    let ok = |css: String, body: &str| ruled(&(k.to_owned() + &css), body, &calm);
    assert!(ok(nested(3), "") && !ok(nested(4), ""));
    assert!(ok(inside(4), "") && !ok(inside(5), ""));
    assert!(ok(parts(3), "") && !ok(parts(4), ""));
    assert!(ok(listed(4), &shapes(200)) && !ok(listed(4000), &shapes(200)));
}

#[test]
fn every_limit_of_a_value_holds() {
    let sum = |n: usize| worked_out(&format!("calc({}1s{})", "(".repeat(n), ")".repeat(n)));
    assert!(sum(30).is_some() && sum(40).is_none());
    let sums = |n: usize| worked_out(&"calc(1px) ".repeat(n));
    assert!(sums(30).is_some() && sums(40).is_none());
    let points = |n: usize| Ease::new(&format!("linear({}1)", "0.5,".repeat(n - 1)));
    assert!(points(200).is_some() && points(300).is_none());
    let path = |n: usize| "M0 0".to_owned() + &"L9 9L0 0".repeat(n);
    assert!(Motion::along(&path(7000), "0").is_some() && Motion::along(&path(9000), "0").is_none());
    let length = |n: usize| {
        let svg = page(&format!("<path d='{}'/>", path(n)));
        measured(parsed(&svg).unwrap().root_element().first_child().unwrap())
    };
    assert!(length(7000).is_some() && length(9000).is_none());
}

#[test]
fn slow_rules_and_flips_stop_in_time() {
    let stop = CancellationToken::default();
    stop.cancel();
    let one = "rect:not(g){animation:k 1s}";
    assert!(!ruled(one, &format!("{R}/>"), &Budget::new(&stop)));
    let deep = "<g>".repeat(60) + &format!("{R}/>").repeat(9000) + &"</g>".repeat(60);
    let slow = ":not(y * *){fill:red}".repeat(25);
    refused(
        "slow not",
        &format!(
            "<style>@keyframes k{{to{{opacity:0}}}} rect{{animation:k 1s}} {slow}</style>{deep}"
        ),
    );
    let began = Instant::now();
    let flips = flattened(&"rotateY(60) x rotate(1) ".repeat(20_000));
    assert!(
        flips.starts_with("scale(0.5 1) x rotate(1) scale(0.5 1)"),
        "{}",
        &flips[..50]
    );
    assert!(
        began.elapsed() < Duration::from_secs(1),
        "{:?}",
        began.elapsed()
    );
    let kind = |k: &str| {
        let svg = page(&format!(
            "<animateTransform attributeName='transform' type='{k}' values='1;2' dur='1s'/>"
        ));
        in_one_piece(&svg, "animateTransform").is_some()
    };
    assert!(kind("scale") && !kind("rotateY(1) rotate"));
}

#[test]
fn odd_rules_and_times_do_not_break_the_reading() {
    let k = "@keyframes k{to{opacity:0}} rect{animation:k 1s infinite}";
    for body in [
        format!(
            "<style>{k} rect[{{x:1}} rect:is(({{x:1}} ~{{x:1}} :{{x:1}} [^=]{{x:1}} é~é:not(){{x:1}}</style>{R}/>"
        ),
        format!(
            "<style>@keyframes k{{to{{filter:drop-shadow( é;rotate:x;scale:;translate:none;offset-distance:é%;d:path(;transform:rotateY(1e999deg) rotate3d()}}}} rect{{animation:k 1s infinite}}</style>{R}/>"
        ),
        format!("{R}><animate attributeName='x' to='9' dur='1s' begin='-1e300s' end='1s'/></rect>"),
        format!(
            "{R}><animate attributeName='x' to='9' dur='1s' begin='-1e300s;0s;a.end' id='a'/></rect>"
        ),
    ] {
        let _ = made_in_time(&page(&body));
    }
}

const SWAP: &str = "@keyframes out{to{opacity:0}} @keyframes in{to{opacity:1}} .o{animation:out 1s forwards} .i{opacity:0}";
const PAIR: &str = "<rect class='o' y='40' width='20' height='20'/><rect class='i' x='60' y='40' width='20' height='20'/>";

#[test]
fn an_animation_that_cannot_be_read_never_empties_the_picture() {
    let steps = |s: &str, p: f64| Ease::new(s).unwrap().at(p);
    close(steps("steps(4, jump-none)", 0.3), 1.0 / 3.0, 1e-9);
    close(steps("steps(4, jump-both)", 0.3), 0.4, 1e-9);
    assert!(Ease::new("steps(1, jump-none)").is_none());
    for ease in [
        "steps(4,jump-none)",
        "steps(4,jump-both)",
        "steps(4,sideways)",
    ] {
        let m = play(
            "swap",
            &format!("<style>{SWAP} .i{{animation:in 1s {ease} forwards}}</style>{PAIR}"),
        );
        assert!(
            alpha(&m, 1000, 70) > 0.9 && alpha(&m, 1000, 10) < 0.1,
            "{ease}"
        );
    }
    for unread in [
        "animation:in calc(1s + 1px) forwards",
        "animation:in 1s forwards;animation-timeline:view()",
        "animation:own 1s forwards",
        "animation:far 1s forwards",
        "animation:way 1s forwards",
        "opacity:var(--o);animation:var 1s forwards",
    ] {
        let more = "@keyframes own{to{opacity:calc(1px + 1%)}} @keyframes far{from{transform:matrix3d(1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1)}} @keyframes var{to{--o:1}} @keyframes way{to{offset-path:path('M0 0H9')}}";
        let svg = page(&format!(
            "<style>{SWAP} {more} .i{{{unread}}}</style>{PAIR}"
        ));
        assert!(made(&svg).is_none(), "{unread}");
    }
}

#[test]
fn a_smil_element_that_is_not_whole_never_empties_the_picture() {
    let out = "<animate attributeName='opacity' to='0' dur='1s' fill='freeze'/>";
    let body = |inner: &str| {
        format!(
            "<rect y='40' width='20' height='20'>{out}</rect><rect x='60' y='40' width='20' height='20' opacity='0'>{inner}</rect>"
        )
    };
    for inner in [
        "<animate attributeName='opacity' values='1;1'/>",
        "<animate attributeName='opacity' values='1;1' dur='soon'/>",
        "<animate attributeName='opacity' values='1;1' dur='1s' repeatCount='x' fill='freeze'/>",
    ] {
        let m = play("not-whole", &body(inner));
        assert!(
            alpha(&m, 1000, 70) > 0.9 && alpha(&m, 1000, 10) < 0.1,
            "{inner}"
        );
    }
    for inner in [
        "<animateTransform attributeName='transform' by='9' dur='1s'/>",
        "<set attributeName='opacity' to='1' repeatDur='2s'/>",
    ] {
        assert!(made(&page(&body(inner))).is_none(), "{inner}");
    }
}

#[test]
fn a_share_of_a_scale_is_a_factor() {
    let area = Some([100.0, 200.0]);
    assert_eq!(transform("scale(50%)", area).unwrap(), "scale(0.5 0.5)");
    assert_eq!(transform("scaleY(50%)", area).unwrap(), "scale(1 0.5)");
    assert_eq!(
        transform("translate(50%, 50%)", area).unwrap(),
        "translate(50 100)"
    );
}

#[test]
fn the_weight_of_a_rule_is_that_of_a_browser() {
    let shape =
        "<circle r='1'/><g/><rect id='i' class='a b' x='20' y='20' width='60' height='60'/>";
    for (first, second, wins) in [
        (":where(.a)", "rect", 2),
        (":not(circle)", "rect", 2),
        ("g ~ rect", "svg > rect", 2),
        (":is(#i)", ".a", 1),
        ("rect:not(#x)", "rect.a", 1),
        (":is(.a.b)", ".a", 1),
        (":is(circle, .a.b)", ".a", 1),
        ("circle ~ g ~ rect", "svg > rect", 1),
        (":not(:is(#x))", ".a.b", 1),
    ] {
        let css = format!("{first}{{fill:#ff0000}} {second}{{fill:#0000ff}}");
        let m = play(
            "weight",
            &format!(
                "<style>@keyframes k{{to{{opacity:.5}}}} rect{{animation:k 1s infinite}} {css}</style>{shape}"
            ),
        );
        let px = shot(&m, 0).get_pixel(50, 50).0;
        assert_eq!(px[0] > px[2], wins == 1, "{first} {second}: {px:?}");
    }
}

#[test]
fn a_way_along_a_path_is_read_in_every_form() {
    let run = |frames: &str, more: &str| {
        play(
            "way",
            &format!(
                "<style>@keyframes k{{{frames}}} rect{{offset-path:path('M10 50H90');animation:k 1s linear infinite;{more}}}</style><rect x='-10' y='-2' width='20' height='4'/>"
            ),
        )
    };
    for frames in [
        "from{offset-distance:0}to{offset-distance:100%}",
        "from{offset-distance:0px}to{offset-distance:80px}",
    ] {
        at(&run(frames, ""), 500, [50.0, 50.0]);
    }
    let all = "to{offset-distance:100%}";
    for (turn, high) in [
        ("auto 90deg", 20.0),
        ("reverse", 4.0),
        ("0.25turn", 20.0),
        ("90deg auto", 20.0),
    ] {
        let m = run(all, &format!("offset-rotate:{turn}"));
        let img = shot(&m, 500);
        let column = (0..100).map(|y| f64::from(img.get_pixel(50, y)[3]) / 255.0);
        close(column.sum(), high, 0.5);
    }
}

#[test]
fn single_properties_that_do_not_move_count_beside_one_that_does() {
    let run = |own: &str, frames: &str| {
        play(
            "own-singles",
            &format!(
                "<style>@keyframes k{{to{{{frames}}}}} rect{{{own};animation:k 1s linear infinite}}</style><rect width='10' height='10'/>"
            ),
        )
    };
    at(
        &run("translate:40px 40px", "rotate:360deg"),
        500,
        [35.0, 35.0],
    );
    let m = run("scale:2", "translate:40px 0");
    at(&m, 500, [30.0, 10.0]);
    close(long(&m, 500, 10), 20.0, 0.2);
    at(
        &run(
            "translate:40px 40px;transform:translate(10px)",
            "opacity:.5",
        ),
        500,
        [55.0, 45.0],
    );
}

#[test]
fn a_shadow_takes_the_colour_of_its_shape() {
    for ink in ["currentColor", ""] {
        let m = play(
            "ink",
            &format!(
                "<style>@keyframes k{{from,to{{filter:drop-shadow(20px 0 0 {ink})}}50%{{opacity:.9}}}} rect{{color:#00ff00;animation:k 1s infinite}}</style><rect x='30' y='30' width='20' height='40'/>"
            ),
        );
        let px = shot(&m, 0).get_pixel(55, 50).0;
        assert!(px[1] > 200 && px[0] < 50, "{ink}: {px:?}");
    }
}

#[test]
fn a_question_about_a_selector_is_not_a_no() {
    let turn = "@keyframes t{to{transform:translate(80px)}} rect{animation:t 1s linear infinite}";
    let ask = "@supports selector(:not(a))";
    let m = play("ask", &format!("<style>{ask} {{ {turn} }}</style>{BAR}/>"));
    at(&m, 500, [45.0, 50.0]);
}

#[test]
fn a_turning_point_in_the_keyframes_counts_only_when_it_is_the_own_one() {
    let turns = |own: &str, there: &str| {
        let css = format!(
            "@keyframes k{{from{{transform-origin:{there}}}to{{transform-origin:{there};transform:rotate(360deg)}}}} .k{{transform-origin:{own};animation:k 1s}}"
        );
        page(&format!(
            "<style>{css}</style><rect class='k' x='45' y='65' width='10' height='10'/>"
        ))
    };
    assert!(made(&turns("50px 50px", "50px 50px")).is_some());
    assert!(made(&turns("0 0", "50px 50px")).is_none());
}

#[test]
fn what_changes_nothing_does_not_stop_a_picture() {
    for css in [
        "@keyframes k{to{--a:1;opacity:.2}}",
        "@keyframes k{from{transform:initial}to{transform:scale(2)}}",
        "@keyframes k{from{transform:unset}to{transform:scale(2)}}",
        "@-webkit-keyframes k{to{opacity:.2;-webkit-animation-timing-function:ease}} @keyframes k{to{opacity:.2}}",
    ] {
        let svg = |more: &str| {
            page(&format!(
                "<style>{css} .k{{animation:k 1s{more}}}</style><rect class='k' width='9' height='9'/>"
            ))
        };
        assert!(made(&svg("")).is_some(), "{css}");
        if css.contains("--a") {
            assert!(made(&svg(";fill-opacity:var( --a, 1)")).is_none(), "{css}");
        }
    }
}

#[test]
fn what_is_added_to_a_long_list_is_weighed() {
    let added = |numbers: usize| {
        let one = "<rect width='9' height='9'><animate attributeName='stroke-dasharray' additive='sum' values='a(1);a(2)' dur='.1s'/></rect>";
        page(&format!(
            "<g stroke-dasharray='{}'>{}</g>",
            "1 ".repeat(numbers),
            one.repeat(10)
        ))
    };
    assert!(made(&added(10)).is_some());
    let mut budget = Budget::new(&CancellationToken::default());
    budget.until += Duration::from_secs(10);
    assert!(film(added(80_000).as_bytes(), 100.0, &budget).is_none());
    assert!(budget.goes_on(), "refused by its weight, not by the clock");
}
