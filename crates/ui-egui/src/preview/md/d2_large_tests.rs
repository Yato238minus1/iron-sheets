use super::super::d2_images;
use super::super::d2_scene::LIMIT;
use super::super::svgfonts;
use super::motion::rests_as_still;
use super::tests::{MS, TOUR, draw, film as played, job, still};
use super::*;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};

const EMOJI_FONT: usize = 4_991_984;

fn steps(n: usize, step: impl Fn(usize) -> String) -> String {
    let mut out = String::from("steps: {\n");
    for i in 1..=n {
        let _ = writeln!(out, "  {i}: {{ {} }}", step(i));
    }
    out + "}\n"
}

fn no_files() -> Arc<dyn Files> {
    Arc::new(NoteFiles::new(&Default::default()))
}

fn view(poses: Option<u32>) -> View<'static> {
    View {
        moving: true,
        boards: Boards::Auto,
        poses,
        ..Default::default()
    }
}

fn player(src: &str, poses: Option<u32>) -> Player {
    let stop = CancellationToken::default();
    shoot(src, view(poses), &no_files(), &stop).unwrap().1
}

#[test]
fn a_tour_carries_a_font_once_and_counts_it() {
    let weight = |label: &str| {
        let src = format!(
            "{TOUR}a: {label}\na -> b\n{}",
            steps(10, |i| format!("s{i}"))
        );
        let p = player(&src, None);
        assert_eq!(p.stops.len(), 11);
        p.weight()
    };
    let (plain, emoji) = (weight("x rocket"), weight("🚀 rocket"));
    let more = emoji.saturating_sub(plain);
    assert!(
        more > EMOJI_FONT && more < EMOJI_FONT + (2 << 20),
        "{plain} {emoji}"
    );
}

fn has_chinese() -> bool {
    let db = svgfonts::fonts();
    db.faces()
        .any(|f| f.post_script_name.starts_with("NotoSansCJK"))
}

#[test]
fn a_tour_in_chinese_plays() {
    if !has_chinese() {
        return;
    }
    for ms in [0, 400] {
        let src = format!(
            "vars: {{d2-config: {{animate-interval: 1000; animate-duration: {ms}}}}}\na: 网关\na -> b: 请求\n{}",
            steps(3, |i| format!("s{i}: 数据"))
        );
        let (r, f) = played(&src, false);
        assert_eq!(f.stops().len(), 4);
        assert_eq!(r.text.note, None);
        assert!(f.weight() < 8 << 20, "{}", f.weight());
        rests_as_still(&format!("chinese-{ms}"), &src);
    }
}

fn drawing(elements: usize, color: &str) -> String {
    let mut svg = String::from("<svg xmlns='http://www.w3.org/2000/svg' width='64' height='64'>");
    for i in 0..elements {
        let (x, y) = (i % 64, i / 64);
        let _ = write!(
            svg,
            "<rect x='{x}' y='{y}' width='1' height='1' fill='{color}'/>"
        );
    }
    svg + "</svg>"
}

pub(super) fn files_in(dir: &std::path::Path) -> Arc<NoteFiles> {
    let context = super::super::mermaid::Context {
        note: dir.join("n.md"),
        ..Default::default()
    };
    let roots = vec![dir.to_path_buf()];
    Arc::new(super::super::d2_files::with_roots(&context, roots))
}

fn drawn_in(dir: &std::path::Path, src: &str) -> Rendered {
    let stop = CancellationToken::default();
    super::draw(&job(src), &files_in(dir), (&stop, &stop), |_| 1.0).unwrap()
}

fn count(i: &ColorImage, like: impl Fn(Color32) -> bool) -> usize {
    i.pixels().iter().filter(|p| like(**p)).count()
}

#[test]
fn a_picture_the_library_refuses_is_redrawn_or_left_out() {
    let t = tempfile::tempdir().unwrap();
    let write = |name: &str, data: &[u8]| std::fs::write(t.path().join(name), data).unwrap();
    let svg = |root: &str, extra: &str| {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='40' {root}>{extra}<rect width='40' height='40' fill='#ff0000'/></svg>"
        )
    };
    let marker = "<defs><marker id='m' markerWidth='4' markerHeight='4'><path d='M0 0L4 2L0 4'/></marker></defs>";
    let editor = "xmlns:i='http://www.inkscape.org/namespaces/inkscape' i:deskcolor='#d1d1d1'";
    let deep = format!("{}{}", "<g>".repeat(600), "</g>".repeat(600));
    let deepest = format!("{}{}", "<g>".repeat(60_000), "</g>".repeat(60_000));
    write("marker.svg", svg("", marker).as_bytes());
    write("editor.svg", svg(editor, "").as_bytes());
    write("deep.svg", svg("", &deep).as_bytes());
    write("deepest.svg", svg("", &deepest).as_bytes());
    write(
        "huge.svg",
        svg("", &format!("<!--{}-->", "x".repeat(300 << 10))).as_bytes(),
    );
    let kind = "<!DOCTYPE svg PUBLIC '-//W3C//DTD SVG 1.1//EN' 'http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd'>";
    write("doctype.svg", format!("{kind}{}", svg("", "")).as_bytes());
    write("text.svg", b"<svg>");
    write("note.png", b"no picture");
    let red = image::RgbImage::from_pixel(400, 300, image::Rgb([255, 0, 0]));
    let encoded = |f: image::ImageFormat| {
        let mut out = std::io::Cursor::new(Vec::new());
        red.write_to(&mut out, f).unwrap();
        out.into_inner()
    };
    let (jpg, png) = (
        encoded(image::ImageFormat::Jpeg),
        encoded(image::ImageFormat::Png),
    );
    write("cut.jpg", &jpg[..jpg.len() * 3 / 4]);
    write("cut.png", &png[..png.len() / 2]);
    write("head.jpg", &jpg[..200]);
    for (name, drawn) in [
        ("marker.svg", Some(true)),
        ("editor.svg", Some(true)),
        ("deep.svg", Some(true)),
        ("deepest.svg", Some(false)),
        ("huge.svg", Some(true)),
        ("doctype.svg", Some(true)),
        ("text.svg", Some(false)),
        ("note.png", Some(false)),
        ("missing.png", Some(false)),
        ("head.jpg", Some(false)),
        ("cut.jpg", None),
        ("cut.png", None),
    ] {
        let src = format!("a: Aaa {{shape: image; icon: ./{name}}}\na -> b: {{icon: ./{name}}}\n");
        let r = drawn_in(t.path(), &src);
        let texts: Vec<&str> = r.text.labels.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["Aaa", "b"], "{name}");
        let red = count(&r.image, |p| p.r() > 200 && p.g() < 60 && p.b() < 60);
        if let Some(drawn) = drawn {
            assert_eq!(red > 128 * 128 / 2, drawn, "{name}: {red}");
        }
    }
}

#[test]
fn a_large_photo_is_drawn_small_in_every_picture() {
    let t = tempfile::tempdir().unwrap();
    let mut photo = image::RgbImage::from_pixel(4000, 3000, image::Rgb([0, 0, 255]));
    for y in 0..3000 {
        for x in 0..2000 {
            photo.put_pixel(x, y, image::Rgb([255, 0, 0]));
        }
    }
    photo.save(t.path().join("photo.png")).unwrap();
    let src = format!(
        "{TOUR}a: {{shape: image; icon: ./photo.png; width: 400; height: 300}}\n{}",
        steps(2, |i| format!("s{i}"))
    );
    let r = drawn_in(t.path(), &src);
    assert_eq!(r.text.note, None);
    let f = r.extras.film.unwrap();
    assert!(f.weight() < 24 << 20, "{}", f.weight());
    let i = f
        .paint(f.stops()[2].arrive, r.image.width() as u32)
        .unwrap();
    let red = count(&i, |p| p == Color32::RED);
    let blue = count(&i, |p| p == Color32::BLUE);
    assert!(red > 55_000 && blue > 55_000, "{red} {blue}");
}

struct Endless(Vec<u8>, AtomicUsize);

impl Files for Endless {
    fn import(&self, path: &str) -> Result<Vec<u8>, String> {
        Err(path.into())
    }
    fn picture(&self, _: &str) -> Option<Vec<u8>> {
        self.1.fetch_add(1, Ordering::Relaxed);
        Some(self.0.clone())
    }
}

#[test]
fn a_diagram_has_at_most_256_pictures() {
    let wanted = |n: usize| (0..n).map(|i| (format!("p{i}.svg"), 64.0)).collect();
    let files = Endless(drawing(3, "red").into_bytes(), AtomicUsize::new(0));
    let some = d2_images::load(
        &wanted(200),
        &files,
        None,
        Some(&CancellationToken::default()),
    )
    .unwrap();
    assert_eq!(some.len(), 200);
    let most = d2_images::load(
        &wanted(400),
        &files,
        None,
        Some(&CancellationToken::default()),
    )
    .unwrap();
    assert_eq!(most.len(), 256);
    assert_eq!(
        files.1.load(Ordering::Relaxed),
        200 + 256,
        "and no more are read"
    );
}

#[test]
fn the_size_of_a_picture_counts_in_bytes() {
    let kept = |w, h| {
        let mut png = std::io::Cursor::new(Vec::new());
        let img = image::DynamicImage::new_luma16(w, h);
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let files = Endless(png.into_inner(), AtomicUsize::new(0));
        let wanted = [("p.png".to_owned(), 64.0)].into();
        d2_images::load(&wanted, &files, None, Some(&CancellationToken::default()))
            .unwrap()
            .len()
    };
    assert_eq!(kept(100, 100), 1);
    assert_eq!(kept(8192, 4097), 0, "the library takes 8 bytes a pixel");
}

#[test]
fn a_slideshow_of_too_many_boards_shows_one_and_says_so() {
    let boards = |n: usize| {
        let all: String = (0..n).map(|i| format!("b{i}: {{x}}; ")).collect();
        format!("vars: {{d2-config: {{animate-interval: 1000}}}}\na\nlayers: {{ {all} }}\n")
    };
    let r = draw(&job(&boards(100)));
    assert_eq!(r.extras.film.as_ref().unwrap().stops().len(), 101);
    let j = job(&boards(4500));
    let files = Arc::new(NoteFiles::new(&j.context));
    let (cancel, tour) = (CancellationToken::default(), CancellationToken::default());
    let late = tour.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(7));
        late.expire();
    });
    let r = super::draw(&j, &files, (&cancel, &tour), |_| 1.0).unwrap();
    assert!(r.extras.film.is_none());
    let note = r.text.note.clone().unwrap_or_default();
    assert!(note.contains("Only one board"), "{note}");
    assert_eq!(r.text.boards.len(), 4501);
}

#[test]
fn a_photo_taken_sideways_stands_upright() {
    let t = tempfile::tempdir().unwrap();
    let half = |x: u32| if x < 200 { [255, 0, 0] } else { [0, 0, 255] };
    let photo = image::RgbImage::from_fn(400, 300, |x, _| image::Rgb(half(x)));
    let mut jpg = std::io::Cursor::new(Vec::new());
    photo.write_to(&mut jpg, image::ImageFormat::Jpeg).unwrap();
    let turned =
        b"\xff\xe1\0\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    let jpg = [&jpg.get_ref()[..2], turned, &jpg.get_ref()[2..]].concat();
    std::fs::write(t.path().join("p.jpg"), jpg).unwrap();
    for more in ["", "; style.animated: true", "; label.near: center-center"] {
        let r = drawn_in(
            t.path(),
            &format!("a: Aaa {{shape: image; icon: ./p.jpg; width: 200; height: 200{more}}}\n"),
        );
        let [w, _] = r.image.resolution();
        let rows = |like: fn(Color32) -> bool| -> Vec<usize> {
            let px = r.image.pixels().iter().enumerate();
            px.filter(|(_, p)| like(**p)).map(|(i, _)| i / w).collect()
        };
        let red = rows(|p| p.r() > 200 && p.b() < 60);
        let blue = rows(|p| p.b() > 200 && p.r() < 60);
        assert!(red.len() > 9_000 && blue.len() > 9_000, "{more}");
        assert!(red.iter().max() < blue.iter().min(), "{more}: red is above");
    }
}

pub(super) fn waves(w: u32, h: u32) -> image::RgbaImage {
    image::RgbaImage::from_fn(w, h, |x, y| {
        let (x, y) = (x as f32 / w as f32, y as f32 / h as f32);
        let wave = |v: f32| (127.0 + 120.0 * (v * 9.0).sin()) as u8;
        let seen = if x + y > 1.7 { 0 } else { 255 };
        image::Rgba([wave(x), wave(y), wave(x + y), seen])
    })
}

#[test]
fn photos_are_drawn_like_the_library_does_under_what_lies_on_them() {
    let t = tempfile::tempdir().unwrap();
    waves(1200, 900).save(t.path().join("p.png")).unwrap();
    waves(80, 300).save(t.path().join("q.png")).unwrap();
    let photo = "shape: image; icon: ./p.png; width: 320; height: 240";
    let boards = [
        (
            "alone",
            format!("a: Aaa {{{photo}}}\na -> b: {{style.animated: true}}\n"),
        ),
        (
            "covered",
            format!(
                "a: Aaa {{{photo}; label.near: center-center}}\nb: Bbb {{icon: ./q.png}}\na -> b: {{icon: ./q.png; icon.style.animated: true}}\n"
            ),
        ),
        (
            "faded",
            format!(
                "a: Aaa {{{photo}; style.opacity: 0.5; style.animated: true}}\nc: Ccc {{icon: ./p.png; d}}\n"
            ),
        ),
        (
            "layers",
            format!(
                "{TOUR}a: Aaa {{{photo}; link: layers.x}}\na -> b\nlayers: {{\n  x: {{ c: Ccc {{{photo}}} }}\n}}\n"
            ),
        ),
    ];
    let files: Arc<dyn Files> = files_in(t.path());
    let stop = CancellationToken::default();
    for (name, src) in boards {
        let mut d = d2_render::compile(&src, view(None), &files, &stop).unwrap();
        let ours = Player::new(&d, &stop).unwrap();
        assert!(!d.pictures.is_empty(), "{name}");
        for p in d.pictures.values_mut() {
            *p = Arc::new(d2_images::Picture {
                resource: p.resource.clone(),
                stand_in: p.stand_in.clone(),
                id: p.id.clone(),
                asset: p.asset.clone(),
                levels: None,
                moving: None,
            });
        }
        let theirs = Player::new(&d, &stop).unwrap();
        let own = ours.weight() > theirs.weight() + (8 << 20);
        assert_eq!(own, name != "faded", "{name}");
        let w = ours.size()[0] as u32;
        for at in [0, 100, 730, 850, 990, 1100, 1700, 1850, 1950] {
            let (a, b) = (
                ours.paint(at * MS, w).unwrap(),
                theirs.paint(at * MS, w).unwrap(),
            );
            assert_eq!(a.size, b.size);
            let off = a
                .rgba
                .iter()
                .zip(&b.rgba)
                .map(|(a, b)| u64::from(a.abs_diff(*b)));
            let mean = off.clone().sum::<u64>() as f64 / a.rgba.len() as f64;
            let far = off.filter(|d| *d > 40).count() as f64 / a.rgba.len() as f64;
            assert!(mean < 0.5 && far < 0.001, "{name} {at}: {mean} {far}");
        }
    }
}

#[test]
fn a_tour_with_large_drawings_as_pictures_plays() {
    let t = tempfile::tempdir().unwrap();
    for (name, color) in [("a", "#ff0000"), ("b", "#00ff00"), ("c", "#0000ff")] {
        std::fs::write(t.path().join(format!("{name}.svg")), drawing(800, color)).unwrap();
    }
    let shape = |n: &str| format!("{n}: {{shape: image; icon: ./{n}.svg}}\n");
    let src = format!(
        "{TOUR}{}{}{}{}",
        shape("a"),
        shape("b"),
        shape("c"),
        steps(4, |i| format!("s{i}"))
    );
    let r = drawn_in(t.path(), &src);
    assert_eq!(r.text.note, None);
    let f = r.extras.film.unwrap();
    let last = f
        .paint(f.stops()[4].arrive, r.image.width() as u32)
        .unwrap();
    for c in [Color32::RED, Color32::GREEN, Color32::BLUE] {
        let n = last.pixels().iter().filter(|p| **p == c).count();
        assert!(n > 500, "{c:?}: {n}");
    }
}

#[test]
fn a_still_picture_may_be_larger_than_4k() {
    let mut j = still("direction: right\na -> b\nb -> c\na.down -> c.down\n");
    j.px_w = Some(8000.0);
    let [w, h] = draw(&j).image.resolution();
    assert!(w * h > 4096 * 2160, "{w} x {h}");
}

#[test]
fn a_stopped_film_ends_at_the_next_picture() {
    let src = format!("{TOUR}a\n{}", steps(3, |i| format!("s{i}")));
    let stop = CancellationToken::default();
    let d = d2_render::compile(&src, view(None), &no_files(), &stop).unwrap();
    assert!(Player::new(&d, &stop).is_ok());
    stop.cancel();
    assert!(Player::new(&d, &stop).is_err());
}

#[test]
fn what_is_too_large_loses_its_transitions_first_and_its_boards_last() {
    let src = format!("{TOUR}a -> b\n{}", steps(3, |i| format!("s{i}")));
    let stop = CancellationToken::default();
    let weigh = |boards, poses| {
        let view = View {
            boards,
            ..view(poses)
        };
        let d = d2_render::compile(&src, view, &no_files(), &stop).unwrap();
        Player::new(&d, &stop).unwrap().checked_weight()
    };
    let one = weigh(Boards::One, None);
    let holds = weigh(Boards::Auto, Some(0));
    let glides = weigh(Boards::Auto, None);
    assert!(one < holds && holds < glides);
    let mut j = job(&src);
    j.board = "steps.2".into();
    let files = Arc::new(NoteFiles::new(&j.context));
    let seen = |limit: usize| {
        LIMIT.set(limit);
        let r = super::draw(&j, &files, (&stop, &stop), |_| 1.0).unwrap();
        let stops = r.extras.film.as_ref().map(|f| f.stops().to_vec());
        let note = r.text.note.clone().unwrap_or_default();
        (r, stops, note)
    };
    let (_, stops, note) = seen(glides + 1000);
    assert_eq!((stops.unwrap().len(), &*note), (4, ""));
    let (_, stops, note) = seen(glides - 1000);
    let stops = stops.unwrap();
    assert!(
        stops.len() == 4 && stops.iter().all(|s| s.end - s.arrive == 1000 * MS),
        "{:?}",
        stops.iter().map(|s| (s.arrive, s.end)).collect::<Vec<_>>()
    );
    assert!(note.contains("without a transition"), "{note}");
    let (r, stops, note) = seen(holds - 1000);
    assert!(stops.is_none());
    assert!(note.contains("Only one board"), "{note}");
    assert!(r.text.labels.iter().any(|l| l.text == "s2"));
    assert!(!r.text.labels.iter().any(|l| l.text == "s3"));
}

#[test]
fn a_tour_that_takes_too_long_keeps_its_boards() {
    let src = format!("{TOUR}a -> b\n{}", steps(3, |i| format!("s{i}")));
    let (cancel, tour) = (CancellationToken::default(), CancellationToken::default());
    tour.expire();
    let j = job(&src);
    let files = Arc::new(NoteFiles::new(&j.context));
    let r = super::draw(&j, &files, (&cancel, &tour), |_| 1.0).unwrap();
    assert!(r.extras.film.is_none());
    let note = r.text.note.clone().unwrap();
    assert!(note.ends_with("drawing it takes too long"), "{note}");
    cancel.expire();
    assert!(super::draw(&j, &files, (&cancel, &tour), |_| 1.0).is_err());
}

#[test]
fn fewer_poses_end_on_the_same_boards() {
    let elk = TOUR.replace("; layout-engine: tala", "");
    for src in [
        format!(
            "{TOUR}a -> b\n{}",
            steps(2, |i| format!("b -> s{i}; a.width: {i}00"))
        ),
        format!(
            "{TOUR}a -> b\n{}",
            steps(2, |i| format!("a.annotation: Look {i}"))
        ),
        format!(
            "{elk}a -> b\n{}",
            steps(2, |i| format!("b -> s{i}; a.width: {i}00"))
        ),
        format!(
            "{elk}g: {{grid-columns: 2; x; y}}\n{}",
            steps(2, |i| format!("g.s{i}"))
        ),
    ] {
        let (all, few) = (player(&src, None), player(&src, Some(5)));
        assert!(few.weight() < all.weight(), "{src}");
        assert_eq!(all.stops, few.stops, "{src}");
        for i in 0..all.stops.len() {
            let drawn = |p: &Player| {
                p.with_board(i, |doc, _| {
                    doc.root.as_ref().unwrap().children()[1..].to_vec()
                })
            };
            assert!(drawn(&all) == drawn(&few), "{src}");
        }
    }
}

#[test]
fn a_number_of_poses_is_kept_by_the_library() {
    for n in 1..=288 {
        assert_eq!(d2_tree::all_poses(i64::from(n) * 1000 / 60), n);
    }
}

#[test]
fn a_board_that_is_emptied_keeps_the_names_and_texts_of_the_others() {
    let head = TOUR.replace("; layout-engine: tala", "");
    let boards = "a: Aaa\nb: Bbb\nsteps: {\n  1: { a: null; b: null }\n  2: { c: Ccc }\n}\n";
    let mut j = job(&format!("{head}{boards}"));
    for (board, start) in [("", 0), ("steps.1", 1), ("steps.2", 2)] {
        j.board = board.into();
        let r = draw(&j);
        let f = r.extras.film.unwrap();
        let paths: Vec<&str> = f.stops().iter().map(|s| s.path.as_str()).collect();
        assert_eq!(paths, ["", "steps.1", "steps.2"]);
        let texts = |i: usize| -> Vec<String> {
            let t = f.text(i);
            t.labels.iter().map(|l| l.text.clone()).collect()
        };
        assert_eq!(texts(0), ["Aaa", "Bbb"]);
        assert!(texts(1).is_empty() && f.text(1).spots.is_empty());
        assert_eq!(texts(2), ["Ccc"]);
        let shown: Vec<String> = r.text.labels.iter().map(|l| l.text.clone()).collect();
        assert_eq!(shown, texts(start), "{board}");
        let w = r.image.width() as u32;
        assert!(
            r.image == f.paint(f.stops()[start].arrive, w).unwrap(),
            "{board}"
        );
    }
}
