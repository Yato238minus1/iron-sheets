use super::*;

struct None_;

impl Files for None_ {
    fn import(&self, path: &str) -> Result<Vec<u8>, String> {
        Err(format!("{path}: missing"))
    }

    fn picture(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
}

const ONE: &str = "a -> b: {style.animated: true}\na.link: https://example.com\n";
const TOUR: &str = "vars: {d2-config: {data: {}}}\na -> b\na.link: layers.deep\nlayers: {deep: {x -> y -> z; layers: {\"in/ner\": {k}}}}\n";

fn moving(src: &str) -> String {
    src.replace("data: {}", "animate-interval: 700; animate-duration: 200")
}

fn request(dir: &Path, source: &str, format: Format) -> Request {
    Request {
        source: source.into(),
        files: Arc::new(None_),
        format,
        defaults: Default::default(),
        out: dir.join(format!("pic.{}", format.extension())),
        ffmpeg: iron_sheets_app_core::child::find("ffmpeg"),
        cancel: CancellationToken::default(),
    }
}

fn made(source: &str, format: Format) -> Vec<(String, Vec<u8>)> {
    let dir = tempfile::tempdir().unwrap();
    let paths = export(&request(dir.path(), source, format)).unwrap().files;
    let left = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(left, paths.len(), "nothing else stays behind");
    let keep = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots");
    let _ = std::fs::create_dir_all(&keep);
    paths
        .iter()
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(p).unwrap();
            let kind = if source.contains("interval") {
                "tour"
            } else {
                "still"
            };
            let _ = std::fs::write(keep.join(format!("d2-export-{kind}-{name}")), &bytes);
            (name, bytes)
        })
        .collect()
}

fn names(files: &[(String, Vec<u8>)]) -> Vec<&str> {
    files.iter().map(|f| f.0.as_str()).collect()
}

#[test]
fn every_board_becomes_a_file_and_links_lead_to_it() {
    let svgs = made(TOUR, Format::Svg);
    assert_eq!(
        names(&svgs),
        [
            "pic.svg",
            "pic-2-layers.deep.svg",
            "pic-3-layers.deep.layers.in_ner.svg"
        ]
    );
    let first = String::from_utf8_lossy(&svgs[0].1);
    assert!(first.contains("href=\"pic-2-layers.deep.svg\""), "{first}");
    assert_eq!(made(TOUR, Format::Png).len(), 3);
}

#[test]
fn boards_with_any_name_are_linked_and_fit_a_file_name() {
    let src = "a.link: layers.\"a&b<\"\nlayers: {\"a&b<\": {x}}\n";
    let svgs = made(src, Format::Svg);
    let first = String::from_utf8_lossy(&svgs[0].1);
    assert!(
        first.contains(&format!("href=\"{}\"", svgs[1].0)),
        "{first}"
    );
    let long = format!("a\nlayers: {{{}: {{x}}}}\n", "\u{6f22}".repeat(100));
    let svgs = made(&long, Format::Svg);
    assert!(svgs[1].0.len() < 100, "{}", svgs[1].0);
}

#[test]
fn a_file_keeps_its_own_colours_and_takes_any_title() {
    let src = "vars: {d2-config: {title: \"a\u{1}b\"}}\nx: {style.fill: \"#f0f0f1\"; a -> b: says}\nx.b.style.fill: \"#F0F0F2\"";
    let svg = String::from_utf8(made(src, Format::Svg)[0].1.clone()).unwrap();
    let low = svg.to_lowercase();
    assert!(
        low.contains("fill=\"#f0f0f1\"") && low.contains("fill=\"#f0f0f2\""),
        "{svg}"
    );
    assert!(!low.contains("#f0f0f3"), "{svg}");
    assert!(!svg.contains('\u{1}') && svg.contains("a\u{fffd}b"));
}

#[test]
fn the_only_other_board_is_exported_too() {
    let two = "a\nlayers: {x: {b}}\n";
    let files = made(two, Format::Png);
    assert_eq!(names(&files), ["pic.png", "pic-2-layers.x.png"]);
    let pdf = String::from_utf8_lossy(&made(two, Format::Pdf)[0].1).into_owned();
    let page = |end: &str| pdf.matches(&format!("/Type /Page{end}")).count();
    assert_eq!(page("\n").max(page(" ")), 2);
    let gif = made("a\nsteps: {1: {b}}\n", Format::Gif);
    let frames = gif[0].1.windows(3).filter(|w| *w == [0x21, 0xF9, 4]);
    assert_eq!(frames.count(), 2);
}

#[test]
fn a_file_keeps_the_clear_borders_and_label_grounds() {
    let src = "box: {a -> b: says}\nbox -> c\n";
    let svg = String::from_utf8(made(src, Format::Svg)[0].1.clone()).unwrap();
    for part in ["stroke-opacity=\"0.302\"", "fill-opacity=\"0.859\""] {
        assert!(svg.contains(part), "{part}");
    }
    assert!(!svg.contains("#f0f0f"), "{svg}");
    assert!(svg.contains("<svg xml:space=\"preserve\""));
}

#[test]
fn an_svg_moves_when_d2_would_move_it() {
    let one = made(ONE, Format::Svg);
    let one = String::from_utf8_lossy(&one[0].1).into_owned();
    assert!(one.contains("animated-connection"), "the dashes run");
    let all = made(&moving(TOUR), Format::Svg);
    assert_eq!(names(&all), ["pic.svg"]);
    let all = String::from_utf8_lossy(&all[0].1).into_owned();
    assert!(all.contains("@keyframes"), "one file plays every board");
}

#[test]
fn an_svg_names_itself_and_keeps_the_colours_of_patterns() {
    let src = "vars: {who: Ann; d2-config: {title: \"Plan <1> of ${who}\"; description: Two parts}}\na: \"\" {width: 90; height: 60; style.fill-pattern: dots {color: red}}\nb: \"\" {width: 90; height: 60; style.fill-pattern: lines}\n";
    let files = made(src, Format::Svg);
    let svg = String::from_utf8(files[0].1.clone()).unwrap();
    std::fs::write("../../target/ui-shots/d2-export.svg", &svg).unwrap();
    for part in [
        " role=\"img\" aria-labelledby=\"d2-title d2-desc\"",
        "><title id=\"d2-title\">Plan &lt;1&gt; of Ann</title><desc id=\"d2-desc\">Two parts</desc>",
        " pattern-ink-ff0000ff\"",
        ".pattern-ink-ff0000ff .dots-overlay{fill:url(#dots-pattern-ink-ff0000ff)",
        "fill=\"#ff0000\"",
    ] {
        assert!(svg.contains(part), "{part}\n{svg}");
    }
    let plain = String::from_utf8(made("a", Format::Svg)[0].1.clone()).unwrap();
    assert!(!plain.contains("role=") && !plain.contains("pattern-ink"));
    let board = "style.fill-pattern: lines {color: blue}\na\n";
    let one = String::from_utf8(made(board, Format::Svg)[0].1.clone()).unwrap();
    assert!(one.contains(".d2-svg>.lines-overlay{"), "{one}");
    let film =
        format!("vars: {{d2-config: {{animate-interval: 700}}}}\n{board}steps: {{1: {{b}}}}\n");
    let film = String::from_utf8(made(&film, Format::Svg)[0].1.clone()).unwrap();
    assert!(
        film.contains(".d2-svg>g:nth-of-type(2)>.lines-overlay{"),
        "{film}"
    );
}

#[test]
fn a_picture_lists_its_tooltips_and_links_below_as_d2_does() {
    let plain = "a: Web\nb: {p: {shape: port}}\na -> b.p: go\n";
    let told = "a: Web {tooltip: \"More, here\"; link: https://example.com}\nb: {p: {shape: port; tooltip: the port}}\na -> b.p: go {tooltip: why}\n";
    let size = |src: &str, format: Format| {
        let files = made(src, format);
        let img = image::load_from_memory(&files[0].1).unwrap();
        [img.width(), img.height()]
    };
    let (small, large) = (size(plain, Format::Png), size(told, Format::Png));
    assert!(large[1] > small[1] + 2 * 4 * 32, "{small:?} {large:?}");
    let film = |src: &str| {
        size(
            &format!("{src}c -> d: {{style.animated: true}}\n"),
            Format::Gif,
        )
    };
    assert!(film(told)[1] > film(plain)[1] + 4 * 32);
    let mut own = request(Path::new(""), told, Format::Mp4);
    assert!(
        !drawing(&own, "", true, Boards::Auto)
            .unwrap()
            .options
            .force_appendix
    );
    own.source = format!("vars: {{d2-config: {{force-appendix: true}}}}\n{told}");
    assert!(
        drawing(&own, "", true, Boards::Auto)
            .unwrap()
            .options
            .force_appendix
    );
}

#[test]
fn a_gif_plays_edges_and_boards() {
    for src in [ONE.to_string(), TOUR.to_string(), moving(TOUR)] {
        let g = made(&src, Format::Gif);
        assert!(g[0].1.starts_with(b"GIF89a"));
        let frames = g[0].1.windows(3).filter(|w| *w == [0x21, 0xF9, 4]);
        assert!(frames.count() >= 3);
    }
}

#[test]
fn a_gif_shows_what_the_preview_shows() {
    let green = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI2MCIgaGVpZ2h0PSIzMCI+PHBhdGggZmlsbD0iIzBmMCIgZD0iTTEwIDBoNDB2MzBIMTB6Ii8+PC9zdmc+";
    let src = format!(
        "a: {{shape: image {{src: \"{green}\"; fit: cover}}; width: 120; height: 120}}\nb: {{style.fill-pattern: lines {{color: red}}; width: 200; height: 200}}\na -> b\n"
    );
    let share = |files: &[(String, Vec<u8>)], ink: [u8; 3]| {
        let img = image::load_from_memory(&files[0].1).unwrap().into_rgba8();
        let near = |p: &image::Rgba<u8>| (0..3).all(|i| p.0[i].abs_diff(ink[i]) < 12);
        let hits = img.pixels().filter(|p| near(p)).count();
        hits as f32 / img.pixels().count() as f32
    };
    let still = made(&src, Format::Png);
    for film in [
        format!("{src}b -> c: {{style.animated: true}}\n"),
        format!("{src}b -> c\nsteps: {{1: {{b.label: two}}}}\n"),
        moving(&format!(
            "vars: {{d2-config: {{data: {{}}}}}}\n{src}b -> c\nsteps: {{1: {{b.label: two}}}}\n"
        )),
    ] {
        let film = made(&film, Format::Gif);
        for ink in [[0, 255, 0], [255, 0, 0]] {
            let (a, b) = (share(&still, ink), share(&film, ink));
            assert!(a > 0.02 && b > a * 0.6, "{ink:?}: {a} {b}");
        }
    }
}

#[test]
fn a_loop_ends_where_it_starts() {
    for (src, longest) in [
        ("a -> b: {style.animated: true}", 1.0),
        ("a -> b: {icon: {shape: square; style.animated: 2/s}}", 2.0),
    ] {
        let r = request(Path::new(""), src, Format::Gif);
        let reel = Reel::new(&film(&r).unwrap().0, &r.cancel, 1.0, 4000, None).unwrap();
        let seconds = reel.length as f64 / SECOND as f64;
        assert!(seconds <= longest, "{src}: {seconds}");
        let paint = |at: u64| reel.player.paint(at, reel.width).unwrap().rgba;
        let far = |a: &[u8], b: &[u8]| {
            let off = a
                .iter()
                .zip(b)
                .filter(|(a, b)| a.abs_diff(**b) > 60)
                .count();
            off as f64 / a.len() as f64
        };
        let start = 3 * SECOND;
        let first = paint(start);
        let seam = far(&first, &paint(start + reel.length));
        let step = far(&first, &paint(start + SECOND / FPS));
        assert!(step > 0.0 && seam < step, "{src}: {seconds}s {seam} {step}");
    }
}

#[test]
fn documents_hold_one_page_for_each_board() {
    let pdf = made(TOUR, Format::Pdf);
    let text = String::from_utf8_lossy(&pdf[0].1).into_owned();
    assert!(text.starts_with("%PDF-"));
    assert_eq!(
        text.matches("/Type /Page\n")
            .count()
            .max(text.matches("/Type /Page ").count()),
        3
    );
    let one = made(ONE, Format::Pdf);
    assert!(String::from_utf8_lossy(&one[0].1).contains("https://example.com"));
    let pptx = made(TOUR, Format::Pptx);
    assert!(pptx[0].1.starts_with(b"PK"));
    let list = String::from_utf8_lossy(&pptx[0].1).into_owned();
    assert!(list.contains("ppt/slides/slide3.xml") && !list.contains("ppt/slides/slide4.xml"));
}

#[test]
fn text_is_a_drawing_in_characters() {
    let t = made(ONE, Format::Text);
    let t = String::from_utf8_lossy(&t[0].1).into_owned();
    assert!(t.contains('a') && t.contains('┌'), "{t}");
}

#[test]
fn text_keeps_the_names_of_ports_labels_and_numbers() {
    let src = "shop: Web shop {out: {shape: port; shape.side: right}}\nbank: Bank {in: {shape: port; shape.side: left; shape.icon: tab}}\nshop.out -> bank.in: pays {target-arrowhead: many}\ndb\nlayers: {talk: {layout: sequence {numbered: filled}; a -> b: order}}\n";
    let files = made(src, Format::Text);
    let text = |i: usize| String::from_utf8_lossy(&files[i].1).into_owned();
    for word in ["Web shop [out]", "Bank [in]", "many", "pays", "db"] {
        assert!(text(0).contains(word), "{word}\n{}", text(0));
    }
    assert!(text(1).contains("1. order"), "{}", text(1));
    let dir = tempfile::tempdir().unwrap();
    let short = "shop: Web shop {out: {shape: port; shape.side: right}}\nbank: Bank {in: {shape: port; shape.side: left; shape.icon: tab}}\nshop.out -> bank.in: pays\n(shop.out -> bank.in)[0] -> db: logs\n";
    let told = export(&request(dir.path(), short, Format::Text)).unwrap();
    let text = std::fs::read_to_string(&told.files[0]).unwrap();
    let names = told.note.is_some_and(|n| n.contains("shop -> db"));
    assert!(names != text.contains("logs"), "{names}\n{text}");
    let told = export(&request(dir.path(), "a -> b", Format::Text)).unwrap();
    assert_eq!(told.note, None);
}

#[test]
fn text_is_the_drawing_of_the_library_where_that_has_room() {
    for src in [
        "a -> b: hello\nb -> c\na -> c: {source-arrowhead: 1 {shape: arrow}}",
        "out: Outer {in: {x -> y}; z}\nout.in.y -> far: \"a longer label\"",
        "shape: sequence_diagram\na -> b: ask\nb -> c: {style.stroke-dash: 3}\nc -> a: done\na.\"a note\"",
        "t: {shape: sql_table; id: int {constraint: primary_key}; name: text}\nu: {shape: class; +run(): void}\nt.id -> u",
        "grid-rows: 2\na; b; c; d: {shape: cylinder}",
    ] {
        let r = request(Path::new(""), src, Format::Text);
        let d = drawing(&r, "", false, Boards::One).unwrap();
        let theirs = d2_rs_export::ascii_target::render(&d.tree, "extended", None).unwrap();
        let (ours, short) = in_words(&d).unwrap();
        assert!(short.is_empty(), "{short:?}");
        assert_eq!(ours, theirs, "{src}\n{ours}\n{theirs}");
    }
}

#[test]
fn a_text_that_needs_too_much_memory_is_refused() {
    let long = "word ".repeat(1200);
    for src in ["a: {width: 60000; height: 60000}", &format!("a: {long}")] {
        let r = request(Path::new(""), src, Format::Text);
        let e = in_words(&drawing(&r, "", false, Boards::One).unwrap());
        assert!(e.is_err_and(|e| e.contains("Too large")), "{src:.30}");
    }
}

#[test]
fn no_file_of_a_further_board_replaces_another_file() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("pic-2-layers.x.svg");
    std::fs::write(&old, "old").unwrap();
    let r = request(dir.path(), "a\nlayers: {x: {b}}\n", Format::Svg);
    let files = export(&r).unwrap().files;
    let want = ["pic 1.svg", "pic 1-2-layers.x.svg"].map(|n| dir.path().join(n));
    assert_eq!(files, want);
    assert_eq!(std::fs::read_to_string(old).unwrap(), "old");
}

#[test]
fn files_have_the_margin_of_the_original() {
    for (src, want) in [
        ("a -> b", 100.0),
        ("layout: sequence\na -> b", 24.0),
        ("shape: sequence_diagram\na -> b", 100.0),
        ("layout: sequence\na -> b\nlayers: {x: {c}}", 100.0),
        ("vars.d2-config.pad: 7\na", 7.0),
    ] {
        let r = request(Path::new(""), src, Format::Svg);
        let d = drawing(&r, "", false, Boards::One).unwrap();
        assert_eq!(d.options.pad, want, "{src}");
    }
}

#[test]
fn errors_are_named_and_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let e = export(&request(dir.path(), "a -> ", Format::Png)).unwrap_err();
    assert!(e.starts_with("1:"), "{e}");
    let r = request(dir.path(), ONE, Format::Png);
    r.cancel.cancel();
    assert!(export(&r).is_err());
    let mut r = request(dir.path(), ONE, Format::Mp4);
    r.ffmpeg = None;
    assert!(export(&r).unwrap_err().contains("ffmpeg"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn a_video_is_written_when_ffmpeg_is_there() {
    if iron_sheets_app_core::child::find("ffmpeg").is_none() {
        return;
    }
    let mp4 = made(&moving(TOUR), Format::Mp4);
    assert_eq!(&mp4[0].1[4..8], b"ftyp");
    let webm = made(ONE, Format::Webm);
    assert!(webm[0].1.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]));
}

#[cfg(unix)]
#[test]
fn a_failing_ffmpeg_leaves_no_file() {
    use std::os::unix::fs::PermissionsExt;
    let tools = tempfile::tempdir().unwrap();
    let fake = tools.path().join("ffmpeg");
    let script = "#!/bin/sh\nfor o; do :; done\necho part > \"$o\"\necho no codec >&2\nexit 1\n";
    std::fs::write(&fake, script).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut r = request(dir.path(), ONE, Format::Mp4);
    r.ffmpeg = Some(fake);
    let e = export(&r).unwrap_err();
    assert!(e.contains("no codec"), "{e}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn a_film_of_a_transparent_board_has_a_light_ground() {
    let src = "style.fill: transparent\na -> b: {style.animated: true}\n";
    let film = made(src, Format::Gif);
    let img = image::load_from_memory(&film[0].1).unwrap().into_rgba8();
    assert_eq!(img.get_pixel(2, 2).0, [255; 4]);
}

#[test]
fn a_board_too_large_for_a_film_is_made_smaller() {
    let src = "a: {width: 4000; height: 3000}\nsteps: {1: {a.label: two}}\n";
    let film = made(src, Format::Gif);
    let img = image::load_from_memory(&film[0].1).unwrap();
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    assert!(
        w > 3000.0 && (w / h - 4200.0 / 3200.0).abs() < 0.02,
        "{w}x{h}"
    );
}

struct Everyday {
    src: &'static str,
    boxes: &'static [&'static str],
    texts: &'static [&'static str],
    lines: &'static [&'static str],
}

const EVERYDAY: [Everyday; 11] = [
    Everyday {
        src: "vars: {d2-config: {layout-engine: dagre}}\nouter: Outer {\n  mid: Middle {\n    inner: Inner {a -> b: one}\n    c\n  }\n  d\n  mid.inner.a -> d: two\n}\nx -> outer.mid.c: three\nouter -> y",
        boxes: &[
            "10 43 415 402 #E3E9FD",
            "465 150 39 44 #F7F8FE",
            "40 605 40 44 #F7F8FE",
            "126 84 269 331 #EDF0FD",
            "40 311 40 44 #EDF0FD",
            "156 120 120 265 #F7F8FE",
            "326 311 39 44 #F7F8FE",
            "186 150 39 44 #FFFFFF",
            "207 311 39 44 #FFFFFF",
        ],
        texts: &[
            "218 30 Outer",
            "484 178 x",
            "60 632 y",
            "260 72 Middle",
            "60 338 d",
            "216 109 Inner",
            "346 338 c",
            "206 178 a",
            "226 338 b",
            "224 256 one",
            "158 275 two",
            "382 236 three",
        ],
        lines: &[
            "211 195 226 308",
            "200 195 83 319",
            "463 184 345 308",
            "60 446 60 602",
        ],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: elk}}\ndirection: right\na: A longer name\na -> b -> c -> a: back\nb -> d: {style.animated: true}\nd.x -> d.y",
        boxes: &[
            "12 112 133 44 #F7F8FE",
            "321 31 39 80 #F7F8FE",
            "769 105 39 44 #F7F8FE",
            "440 50 249 144 #E3E9FD",
            "490 100 39 44 #EDF0FD",
            "599 100 40 44 #EDF0FD",
        ],
        texts: &[
            "78 140 A longer name",
            "340 76 b",
            "788 132 c",
            "564 83 d",
            "510 128 x",
            "619 128 y",
            "205 76 back",
            "596 26 back",
            "460 239 back",
        ],
        lines: &[
            "146 127 318 72",
            "362 58 766 120",
            "768 135 148 142",
            "362 85 437 85",
            "530 122 596 122",
        ],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: dagre}}\ndirection: right\na: A longer name\na -> b -> c -> a: back\nb -> d: {style.animated: true}\nd.x -> d.y",
        boxes: &[
            "0 109 133 44 #F7F8FE",
            "259 144 39 44 #F7F8FE",
            "474 1 39 44 #F7F8FE",
            "444 155 239 104 #E3E9FD",
            "474 185 39 44 #EDF0FD",
            "613 185 40 44 #EDF0FD",
        ],
        texts: &[
            "66 136 A longer name",
            "278 172 b",
            "494 28 c",
            "564 142 d",
            "494 212 x",
            "633 212 y",
            "195 169 back",
            "369 75 back",
            "271 17 back",
        ],
        lines: &[
            "134 149 256 166",
            "299 150 471 34",
            "473 18 106 107",
            "299 177 441 207",
            "514 207 610 207",
        ],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: elk}}\ng: Grid {\n  grid-rows: 2\n  grid-gap: 10\n  a; b; c: \"wide cell here\"; d: {e -> f}\n}\nh: {grid-columns: 3; vertical-gap: 30; horizontal-gap: 5; 1; 2; 3; 4}\ng -> h",
        boxes: &[
            "12 12 247 368 #E3E9FD",
            "66 450 138 194 #E3E9FD",
            "22 58 39 44 #EDF0FD",
            "71 58 39 44 #EDF0FD",
            "120 58 129 44 #EDF0FD",
            "22 112 227 258 #EDF0FD",
            "71 496 39 44 #EDF0FD",
            "71 570 39 44 #EDF0FD",
            "115 496 39 118 #EDF0FD",
            "159 496 40 118 #EDF0FD",
            "72 162 39 44 #F7F8FE",
            "73 276 37 44 #F7F8FE",
        ],
        texts: &[
            "136 45 Grid",
            "135 483 h",
            "42 86 a",
            "90 86 b",
            "184 86 wide cell here",
            "136 141 d",
            "90 524 1",
            "90 598 2",
            "134 560 3",
            "179 560 4",
            "92 190 e",
            "92 304 f",
        ],
        lines: &["92 208 92 273", "136 381 136 447"],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: elk}}\nvars: {d2-legend: {a: Service {style.fill: lavender}; a -> b: calls {style.stroke-dash: 3}; b: {style.opacity: 0}}}\nx -> y: go\nx.tooltip: hello; y.link: https://d2lang.com",
        boxes: &[
            "12 12 39 44 #F7F8FE",
            "12 213 40 44 #F7F8FE",
            "80 108 127 150 #ffffff",
            "0 0 120 120 lavender",
        ],
        texts: &[
            "32 40 x",
            "32 240 y",
            "32 139 go",
            "100 142 Legend",
            "144 179 Service",
            "144 238 calls",
        ],
        lines: &["32 58 32 210", "1 0 46 0"],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: dagre}}\ntitle: |md # A title | {near: top-center}\nnote: legend {near: bottom-right; shape: text}\na -> b: x\nb: {label.near: bottom-center; icon: \"data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0MCIgaGVpZ2h0PSI0MCI+PHJlY3Qgd2lkdGg9IjQwIiBoZWlnaHQ9IjQwIiBmaWxsPSIjMGE4Ii8+PC9zdmc+\"}\nc: {width: 200; height: 120; label.near: outside-top-left; icon: \"data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0MCIgaGVpZ2h0PSI0MCI+PHJlY3Qgd2lkdGg9IjQwIiBoZWlnaHQ9IjQwIiBmaWxsPSIjMGE4Ii8+PC9zdmc+\"; icon.near: top-right}\na.style.fill: honeydew\na -> c\ni: {shape: image; icon: \"data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0MCIgaGVpZ2h0PSI0MCI+PHJlY3Qgd2lkdGg9IjQwIiBoZWlnaHQ9IjQwIiBmaWxsPSIjMGE4Ii8+PC9zdmc+\"}\nc -> i",
        boxes: &[
            "177 0 39 44 honeydew",
            "260 186 65 70 #F7F8FE",
            "0 161 200 120 #F7F8FE",
        ],
        texts: &[
            "0 31 A title",
            "367 571 legend",
            "196 28 a",
            "292 246 b",
            "-1 151 c",
            "100 530 i",
            "282 103 x",
        ],
        lines: &["217 40 292 184", "176 39 100 158", "100 282 100 378"],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: elk}}\nshape: sequence_diagram\nalice: Alice; bob: Bob\nalice -> bob: What does it mean?\nbob -> alice: The ability {style.stroke-dash: 5}\nalice.\"a note\"\nalice.t -> bob.t: span\nbob.t -> bob.t: self\ngroup: Later {\n  alice -> bob: again\n  bob -> alice: \"a longer answer here\"\n}",
        boxes: &[
            "12 52 100 44 #EDF0FD",
            "185 52 100 44 #EDF0FD",
            "56 450 12 30 #E3E9FD",
            "229 450 12 143 #E3E9FD",
            "22 640 253 158 #DEE1EB",
        ],
        texts: &[
            "62 80 Alice",
            "235 80 Bob",
            "44 661 Later",
            "149 179 What does it mean?",
            "148 265 The ability",
            "148 465 span",
            "316 565 self",
            "149 697 again",
            "148 783 a longer answer here",
            "52 368 a note",
        ],
        lines: &[
            "62 98 62 847",
            "235 98 235 847",
            "64 174 232 174",
            "233 260 65 260",
            "70 460 226 460",
            "243 538 244 583",
            "64 692 232 692",
            "233 778 65 778",
        ],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: elk}}\na: {style: {fill: \"#ffe0e0\"; stroke: red; stroke-width: 4; border-radius: 12; font-size: 24; bold: false; italic: true}}\nb: {style: {shadow: true; opacity: 0.6; underline: true}}\nc: {style: {3d: true}}\nd: {style: {multiple: true}}\ne: {shape: oval; style: {double-border: true; fill-pattern: dots}}\nf: {style: {fill-pattern: lines; text-transform: uppercase; font: mono; font-color: \"#208020\"}}\ng: {shape: hexagon; style.3d: true}\na -> b: thick {style: {stroke-width: 6; stroke: \"#208020\"; font-size: 20}}\nb -> c: dash {style.stroke-dash: 5}\nc -> d {source-arrowhead: 1 {shape: diamond; style.filled: true}; target-arrowhead: * {shape: cf-many}}\nd <-> e: both\ne -- f\nf -> g: curve",
        boxes: &[
            "20 12 44 54 #ffe0e0",
            "22 232 39 44 #F7F8FE",
            "15 448 39 44 #F7F8FE",
            "27 562 40 44 #F7F8FE",
            "17 572 40 44 #F7F8FE",
            "22 916 39 44 #F7F8FE",
            "22 916 39 44 ",
            "53 497 19 21 #EDF0FD",
            "53 536 19 21 #EDF0FD",
        ],
        texts: &[
            "42 48 a",
            "42 260 b",
            "34 476 c",
            "37 600 d",
            "42 815 e",
            "42 944 F",
            "34 1160 g",
            "42 156 thick",
            "42 359 dash",
            "62 512 1",
            "62 551 *",
            "42 699 both",
            "42 1043 curve",
        ],
        lines: &[
            "42 71 42 222",
            "42 278 42 430",
            "42 494 42 559",
            "42 619 42 770",
            "42 848 42 914",
            "42 962 42 1114",
        ],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: dagre}}\nusers: {shape: sql_table; id: int {constraint: primary_key}; name: varchar(40); org: int {constraint: [foreign_key; unique]}}\norgs: {shape: sql_table; id: int {constraint: primary_key}; title: text}\nusers.org -> orgs.id\nCls: {shape: class; +open(path string): \"(File, error)\"; -count: int; \"#mode\": u8; size(): int}",
        boxes: &[
            "0 66 281 144 #FFFFFF",
            "61 376 160 108 #FFFFFF",
            "341 0 455 276 #FFFFFF",
        ],
        texts: &[
            "10 92 users",
            "10 125 id",
            "77 125 int",
            "271 125 PK",
            "10 161 name",
            "77 161 varchar(40)",
            "10 197 org",
            "77 197 int",
            "271 197 FK, UNQ",
            "71 402 orgs",
            "71 435 id",
            "125 435 int",
            "211 435 PK",
            "71 471 title",
            "125 471 text",
            "568 50 Cls",
            "351 120 -",
            "371 120 count",
            "776 120 int",
            "351 166 #",
            "371 166 mode",
            "776 166 u8",
            "351 212 +",
            "371 212 open(path string)",
            "776 212 (File, error)",
            "351 258 +",
            "371 258 size()",
            "776 258 int",
        ],
        lines: &["140 212 140 373"],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: elk}}\nusers: {shape: sql_table; id: int {constraint: primary_key}; name: varchar(40); org: int {constraint: [foreign_key; unique]}}\norgs: {shape: sql_table; id: int {constraint: primary_key}; title: text}\nusers.org -> orgs.id\nCls: {shape: class; +open(path string): \"(File, error)\"; -count: int; \"#mode\": u8; size(): int}",
        boxes: &[
            "12 78 281 144 #FFFFFF",
            "373 358 160 108 #FFFFFF",
            "363 12 455 276 #FFFFFF",
        ],
        texts: &[
            "22 104 users",
            "22 137 id",
            "89 137 int",
            "283 137 PK",
            "22 173 name",
            "89 173 varchar(40)",
            "22 209 org",
            "89 209 int",
            "283 209 FK, UNQ",
            "383 384 orgs",
            "383 417 id",
            "437 417 int",
            "523 417 PK",
            "383 453 title",
            "437 453 text",
            "590 62 Cls",
            "373 132 -",
            "393 132 count",
            "798 132 int",
            "373 178 #",
            "393 178 mode",
            "798 178 u8",
            "373 224 +",
            "393 224 open(path string)",
            "798 224 (File, error)",
            "373 270 +",
            "393 270 size()",
            "798 270 int",
        ],
        lines: &["294 204 370 412"],
    },
    Everyday {
        src: "vars: {d2-config: {layout-engine: elk}}\na -> b\nlayers: {one: {x -> y}; two: {p -> q -> r}}\nscenarios: {hot: {a.style.fill: red}}\nb.link: layers.one",
        boxes: &["12 12 39 44 #F7F8FE", "12 126 39 44 #F7F8FE"],
        texts: &["32 40 a", "32 154 b"],
        lines: &["32 58 32 123"],
    },
];

fn attribute<'a>(tag: &'a str, name: &str) -> &'a str {
    let value = tag.split(&format!(" {name}=\"")).nth(1);
    value.and_then(|v| v.split('"').next()).unwrap_or_default()
}

fn plain_text(inner: &str) -> String {
    let text = inner
        .split('<')
        .map(|t| t.split_once('>').map_or(t, |t| t.1));
    let text: String = text.collect();
    let signs = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&#34;", "\""),
        ("&#39;", "'"),
    ];
    let signs = signs.into_iter().chain([("&amp;", "&")]);
    signs.fold(text, |t, (from, to)| t.replace(from, to))
}

fn drawn(svg: &str, what: &str) -> Vec<(Vec<f64>, String)> {
    let numbers = |t: &str| -> Vec<f64> {
        let signs = |c: char| !c.is_ascii_digit() && !"-.".contains(c);
        t.split(signs).filter_map(|n| n.parse().ok()).collect()
    };
    let all = |t: &str, names: &[&str]| -> Vec<f64> {
        let one = |n: &&str| attribute(t, n).parse().ok();
        names.iter().filter_map(one).collect()
    };
    let start = format!("<{what} ");
    let tags = svg.split(start.as_str()).skip(1);
    tags.filter_map(|t| {
        let (tag, rest) = t.split_once('>')?;
        let tag = format!(" {tag}");
        Some(match what {
            "rect" => {
                let place = all(&tag, &["x", "y", "width", "height"]);
                (place, attribute(&tag, "fill").to_owned())
            }
            "text" => {
                let text = rest.split("</text>").next()?;
                (all(&tag, &["x", "y"]), plain_text(text))
            }
            _ if !attribute(&tag, "class").starts_with("connection") => return None,
            _ => {
                let at = numbers(attribute(&tag, "d"));
                let ends = [at.get(..2)?, at.get(at.len() - 2..)?].concat();
                (ends, String::new())
            }
        })
    })
    .collect()
}

#[test]
fn everyday_diagrams_stand_where_the_original_puts_them() {
    let mut wrong = Vec::new();
    for e in EVERYDAY {
        let svg = String::from_utf8(made(e.src, Format::Svg)[0].1.clone()).unwrap();
        for (what, n, want) in [
            ("rect", 4, e.boxes),
            ("text", 2, e.texts),
            ("path", 4, e.lines),
        ] {
            let drawn = drawn(&svg, what);
            for w in want {
                let mut parts = w.splitn(n + 1, ' ');
                let place = parts.by_ref().take(n).map(|p| p.parse::<f64>().unwrap());
                let place: Vec<f64> = place.collect();
                let text = parts.next().unwrap_or_default();
                let near = |(p, t): &(Vec<f64>, String)| {
                    let off = p.iter().zip(&place).all(|(a, b)| (a - b).abs() <= 2.0);
                    p.len() == n && off && t.eq_ignore_ascii_case(text)
                };
                if !drawn.iter().any(near) {
                    wrong.push(format!("{what} {w} of {}", e.src));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
